//! Codex chat sessions: one saved Codex session per (conversation, agent) in the direct chat.
//!
//! Before, every message started a new `codex exec --ephemeral` and replayed the recent history in the prompt, so
//! the provider's prompt cache (keyed by Codex to the session) never applied: ~20k uncached input tokens per "hi".
//! Now the first message starts a session and the next ones resume it, adding only what happened in the chat since
//! this agent's last turn: the user's messages and the other agents' replies (any provider), labelled by speaker as
//! the history was before. The shared chat keeps its shared context and most of each turn's input is cached.
//!
//! A session starts over (fresh session with the recent history, as before) when the agent's setup changes
//! (instructions, skills, file roots, MCP servers, model, effort, the Codex provider setting), after an hour
//! without use (the cache is gone by then and a long session would cost more than a fresh one), when a turn's
//! input grew past `MAX_TURN_INPUT_TOKENS`, when too many messages arrived since its last turn, or after a failure.
//! Sessions live in memory: after a restart the first message of each chat starts a new one. Flow steps never use
//! them (each step builds its own handoff).
use super::*;
use std::{collections::hash_map::DefaultHasher, hash::{Hash, Hasher}, sync::{LazyLock, Mutex as StdMutex}, time::Instant};

/// Idle time after which a session is not resumed.
pub(super) const IDLE: Duration = Duration::from_secs(60 * 60);
/// A session whose last turn used more input tokens than this is not resumed.
pub(super) const MAX_TURN_INPUT_TOKENS: u64 = 60_000;
/// Most messages read since the agent's last turn; with more, the session starts over with the recent history.
const MAX_DELTA_MESSAGES: usize = 40;

struct Session { thread_id: String, fingerprint: u64, last_rowid: i64, cwd: PathBuf, used: Instant, totals: TokenUsage, too_big: bool }
static SESSIONS: LazyLock<StdMutex<HashMap<(String, String), Session>>> = LazyLock::new(StdMutex::default);
fn sessions() -> std::sync::MutexGuard<'static, HashMap<(String, String), Session>> { SESSIONS.lock().unwrap_or_else(|e| e.into_inner()) }

/// The session side of one direct-chat turn of a Codex agent.
pub(super) struct ChatSession {
    pub(super) key: (String, String),
    /// The user's new message (rowid): the session has seen everything up to it once the turn succeeds.
    start_rowid: i64,
    /// The messages since this agent's last turn (JSON, like the full history), when the saved session can take them.
    pub(super) delta: Option<String>,
}

/// Prepares the session side of a live direct-chat turn. None (the turn runs as before, without a session) when the
/// conversation cannot be read or its newest message is not the user's new message to this agent.
pub(super) fn plan(conversation: &str, agent: &chat_storage::DepartmentAgent, new_text: &str, attachments: &[chat_refs::Attachment], language: Language) -> Option<ChatSession> {
    let key = (conversation.to_owned(), agent.id.clone());
    let known = sessions().get(&key).map(|s| s.last_rowid);
    let (kind, list) = chat_storage::conversation_after(conversation, "live", known.unwrap_or(0), MAX_DELTA_MESSAGES + 1).ok()?;
    let last = list.last()?;
    if last.role != "user" || last.agent_id != agent.id || last.text != new_text { return None; }
    let start_rowid = last.rowid;
    let delta = known.filter(|_| list.len() <= MAX_DELTA_MESSAGES).and_then(|_| delta_json(&kind, &agent.id, &list, attachments, language));
    Some(ChatSession { key, start_rowid, delta })
}

/// The messages the session has not seen, labelled like the full history; the agent's own direct replies are in
/// the session already (its flow results are not, so they stay).
pub(super) fn delta_json(kind: &str, agent: &str, list: &[chat_storage::ChatDeltaMessage], attachments: &[chat_refs::Attachment], language: Language) -> Option<String> {
    let general = kind == "general";
    let turns: Vec<ChatTurn> = list.iter().filter(|m| !(m.role == "assistant" && m.agent_id == agent && !m.flow)).map(|m| {
        let text = match (general, m.role.as_str()) {
            (true, "user") => format!("You → @{}: {}", m.agent_name, m.text),
            (true, _) => format!("@{}: {}", m.agent_name, m.text),
            _ => m.text.clone(),
        };
        ChatTurn { role: if m.role == "user" { "user".into() } else { "assistant".into() }, text }
    }).collect();
    // The new message goes as typed (without the label), like in the full history.
    let mut turns = turns;
    if let (Some(last), Some(own)) = (turns.last_mut(), list.last()) { last.text = own.text.clone(); }
    let fitted = fit_context(turns, language).ok()?;
    let last = fitted.turns.len() - 1;
    serde_json::to_string(&fitted.turns.iter().enumerate().map(|(i, turn)| if i == last && !attachments.is_empty() { json!({"role":turn.role,"text":turn.text,"references":attachments}) } else { json!({"role":turn.role,"text":turn.text}) }).collect::<Vec<_>>()).ok()
}

/// Everything that must be equal for a turn to continue a session: a change starts a new one.
pub(super) fn fingerprint(profile: &AgentProfile, setup_notes: &str, model: Option<&str>, effort: Option<&str>, files: bool) -> u64 {
    let mut h = DefaultHasher::new();
    (instructions_text(Some(profile)), setup_notes, model, effort, files, codex_home::personal_config()).hash(&mut h);
    h.finish()
}

pub(super) fn resumable(key: &(String, String), fingerprint: u64) -> Option<(String, PathBuf, TokenUsage)> {
    let list = sessions();
    let s = list.get(key)?;
    (s.fingerprint == fingerprint && !s.too_big && s.used.elapsed() < IDLE).then(|| (s.thread_id.clone(), s.cwd.clone(), s.totals.clone()))
}

pub(super) fn minus(a: Option<u64>, b: Option<u64>) -> Option<u64> { a.map(|a| a.saturating_sub(b.unwrap_or(0))) }
/// Codex reports a resumed session's usage as the total of the whole session: this turn is the difference.
pub(super) fn turn_usage(total: &TokenUsage, before: &TokenUsage) -> TokenUsage {
    run_record::note_derived();
    TokenUsage { input_tokens: minus(total.input_tokens, before.input_tokens), output_tokens: minus(total.output_tokens, before.output_tokens),
        cached_input_tokens: minus(total.cached_input_tokens, before.cached_input_tokens), cache_creation_input_tokens: minus(total.cache_creation_input_tokens, before.cache_creation_input_tokens) }
}

/// One Codex chat turn with its session. `full` is the prompt with the whole recent history (new session) and
/// `resumed` the prompt with only the new messages (when the session can be continued).
#[allow(clippy::too_many_arguments)]
pub(super) async fn turn(session: &ChatSession, cwd: &Path, fingerprint: u64, full: &str, resumed: Option<&str>, model: Option<&str>, effort: Option<&str>, profile: &AgentProfile, files: Option<&str>, servers: &[String], watch: Option<agent_activity::Watch>, images: &[chat_refs::ImageFile]) -> Result<(String, Option<TokenUsage>), String> {
    let saved = resumed.and_then(|_| resumable(&session.key, fingerprint));
    if let (Some((id, saved_cwd, before)), Some(prompt)) = (&saved, resumed) {
        // The session's first folder, so Codex finds the same workspace it started in.
        let at = if saved_cwd.is_dir() { saved_cwd.as_path() } else { cwd };
        match codex_reply_thread(at, prompt, model, effort, Some(profile), files, servers, watch.clone(), CodexThread::Resume(id), images).await {
            Ok(reply) => {
                let usage = reply.usage.as_ref().map(|total| turn_usage(total, before));
                remember(session, id.clone(), fingerprint, at, reply.usage.clone().unwrap_or_default(), usage.as_ref());
                return Ok((reply.text, usage));
            }
            // The saved session is gone (nothing ran): a new one takes this turn.
            Err(error) if codex_session_missing(&error) => { eprintln!("[sheansuke] Codex: la sesión guardada no existe; empiezo una nueva."); forget(&session.key); }
            Err(error) => { forget(&session.key); return Err(error); }
        }
    }
    match codex_reply_thread(cwd, full, model, effort, Some(profile), files, servers, watch, CodexThread::New, images).await {
        Ok(reply) => {
            match &reply.thread_id { Some(id) => remember(session, id.clone(), fingerprint, cwd, reply.usage.clone().unwrap_or_default(), reply.usage.as_ref()), None => forget(&session.key) }
            Ok((reply.text, reply.usage))
        }
        Err(error) => { forget(&session.key); Err(error) }
    }
}

pub(super) fn remember(session: &ChatSession, thread_id: String, fingerprint: u64, cwd: &Path, totals: TokenUsage, turn: Option<&TokenUsage>) {
    let too_big = turn.and_then(|u| u.input_tokens).is_some_and(|n| n > MAX_TURN_INPUT_TOKENS);
    sessions().insert(session.key.clone(), Session { thread_id, fingerprint, last_rowid: session.start_rowid, cwd: cwd.to_path_buf(), used: Instant::now(), totals, too_big });
}
pub(super) fn forget(key: &(String, String)) { sessions().remove(key); }
/// Drops the saved session of this chat and agent (a turn the user stopped is not resumed).
pub(super) fn discard(conversation: &str, agent: &str) { forget(&(conversation.to_owned(), agent.to_owned())); }
/// Drops every saved session of an agent, in all chats (its provider, model or thinking level was changed by a configuration batch:
/// even a later switch back must not resume a session that missed what it said under the other setup).
pub(crate) fn forget_agent(agent: &str) { sessions().retain(|(_, a), _| a != agent); }
#[cfg(test)]
pub(crate) fn test_remember(conversation: &str, agent: &str) {
    sessions().insert((conversation.to_owned(), agent.to_owned()), Session { thread_id: "t".into(), fingerprint: 0, last_rowid: 0, cwd: PathBuf::new(), used: Instant::now(), totals: TokenUsage::default(), too_big: false });
}
#[cfg(test)]
pub(crate) fn test_has(conversation: &str, agent: &str) -> bool { sessions().contains_key(&(conversation.to_owned(), agent.to_owned())) }
/// Forgets every agent's session of a chat (the chat went to the trash: a restored chat starts fresh sessions).
pub(super) fn discard_conversation(conversation: &str) { sessions().retain(|(c, _), _| c != conversation); }

#[cfg(test)]
mod tests {
    use super::*;
    fn m(rowid: i64, role: &str, agent: &str, text: &str, flow: bool) -> chat_storage::ChatDeltaMessage {
        chat_storage::ChatDeltaMessage { rowid, role: role.into(), agent_id: agent.into(), agent_name: agent.into(), text: text.into(), flow }
    }
    #[test]
    fn the_delta_keeps_other_agents_and_flow_results_but_not_the_agents_own_replies() {
        let list = vec![m(1, "assistant", "ana", "mi respuesta", false), m(2, "user", "beto", "hola beto", false), m(3, "assistant", "beto", "hola", false),
            m(4, "assistant", "ana", "resultado del flujo", true), m(5, "user", "ana", "y tú?", false)];
        let json: Value = serde_json::from_str(&delta_json("general", "ana", &list, &[], Language::Es).unwrap()).unwrap();
        let texts: Vec<&str> = json.as_array().unwrap().iter().map(|t| t["text"].as_str().unwrap()).collect();
        assert_eq!(texts, ["You → @beto: hola beto", "@beto: hola", "@ana: resultado del flujo", "y tú?"]);
        let private: Value = serde_json::from_str(&delta_json("private", "ana", &list[4..], &[], Language::Es).unwrap()).unwrap();
        assert_eq!(private[0]["text"], "y tú?");
    }
    #[test]
    fn resumed_usage_is_the_difference_of_the_session_totals() {
        let total = TokenUsage { input_tokens: Some(39_669), cached_input_tokens: Some(19_584), output_tokens: Some(27), cache_creation_input_tokens: None };
        let before = TokenUsage { input_tokens: Some(19_824), cached_input_tokens: Some(0), output_tokens: Some(13), cache_creation_input_tokens: None };
        let turn = turn_usage(&total, &before);
        assert_eq!((turn.input_tokens, turn.cached_input_tokens, turn.output_tokens), (Some(19_845), Some(19_584), Some(14)));
    }
    #[test]
    fn a_session_is_resumed_only_with_the_same_setup_recent_and_not_too_big() {
        let key = ("c-test".to_owned(), "a-test".to_owned());
        let plan = ChatSession { key: key.clone(), start_rowid: 7, delta: None };
        remember(&plan, "t1".into(), 42, Path::new("."), TokenUsage::default(), Some(&TokenUsage { input_tokens: Some(1000), ..Default::default() }));
        assert!(resumable(&key, 42).is_some());
        assert!(resumable(&key, 43).is_none(), "another setup starts over");
        remember(&plan, "t1".into(), 42, Path::new("."), TokenUsage::default(), Some(&TokenUsage { input_tokens: Some(MAX_TURN_INPUT_TOKENS + 1), ..Default::default() }));
        assert!(resumable(&key, 42).is_none(), "too big");
        forget(&key);
    }
}
