//! Mid-turn steering and stop for the direct (private) chat.
//!
//! While an agent answers a private chat, the user can send more messages. Each running direct turn registers here
//! under (conversation, agent):
//! - `steer`: a Claude turn keeps its process open (`--input-format stream-json`) and takes each new message as another
//!   user message; Claude reads it between its tool calls, in the same turn, and ends with ONE result (phase 0 spike,
//!   Claude Code 2.1.337). Providers that cannot steer answer `Unsupported` and the UI queues the message for the next
//!   turn; a turn that already ended answers `Idle` and the UI sends it as a normal next turn.
//! - `stop`: the turn's future is dropped; every child process is `kill_on_drop`, so the CLI dies with it.
//!
//! The registry never holds engine-owned state beyond "a turn is running": the answer, approvals and usage stay with
//! the turn itself (backend.rs). Flows and the planning coordinator never register.
use super::*;
use std::{sync::{LazyLock, Mutex as StdMutex}, time::Instant};
use tokio::sync::{mpsc, Notify};

/// Error text of a turn the user stopped; the UI recognises it and shows no failure.
pub(super) const STOPPED: &str = "chat.stopped";
/// How long a message written to Claude right before its result is waited for (it then starts a turn of its own).
const GRACE_AFTER_RESULT: Duration = Duration::from_secs(30);
/// Time given to a Claude process to exit once its input is closed.
const EXIT_WAIT: Duration = Duration::from_secs(10);

struct Entry { department:Option<String>,steer: Option<mpsc::UnboundedSender<String>>, accepting: Arc<std::sync::atomic::AtomicBool>, stop: Arc<Notify>, token: u64 }
static ACTIVE: LazyLock<StdMutex<HashMap<(String, String), Entry>>> = LazyLock::new(StdMutex::default);
static TOKENS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
static WORKTREE_CONTEXT: LazyLock<StdMutex<()>> = LazyLock::new(StdMutex::default);
fn active() -> std::sync::MutexGuard<'static, HashMap<(String, String), Entry>> { ACTIVE.lock().unwrap_or_else(|e| e.into_inner()) }
/// Serializes starting an agent turn or flow with changing its department's active worktree.
pub(super) fn worktree_context_guard()->std::sync::MutexGuard<'static,()> { WORKTREE_CONTEXT.lock().unwrap_or_else(|e|e.into_inner()) }

/// Receiving side of the steering messages of one turn (cloneable: the retry of a turn without tools reuses it).
#[derive(Clone)]
pub(super) struct SteerInbox(Arc<Mutex<mpsc::UnboundedReceiver<String>>>, Arc<std::sync::atomic::AtomicBool>);
impl SteerInbox {
    pub(super) async fn recv(&self) -> Option<String> { self.0.lock().await.recv().await }
    /// A message already waiting, if any (never blocks).
    pub(super) fn try_recv(&self) -> Option<String> { self.0.try_lock().ok()?.try_recv().ok() }
    /// This turn turned out not to take messages (its app-server could not start): later messages are told to queue.
    pub(super) fn refuse(&self) { self.1.store(false, std::sync::atomic::Ordering::SeqCst); }
}

/// A registered running turn; dropping it (the turn ended or was cancelled) unregisters it.
pub(super) struct TurnHandle { key: Option<(String, String)>, token: u64, stop: Arc<Notify>, inbox: Option<SteerInbox> }
impl TurnHandle {
    pub(super) fn inbox(&self) -> Option<SteerInbox> { self.inbox.clone() }
    /// Completes when the user asks to stop this turn (never completes for an unregistered turn).
    pub(super) async fn stopped(&self) { if self.key.is_some() { self.stop.notified().await } else { std::future::pending::<()>().await } }
}
impl Drop for TurnHandle {
    fn drop(&mut self) {
        if let Some(key) = &self.key {
            let mut map = active();
            if map.get(key).is_some_and(|e| e.token == self.token) { map.remove(key); }
        }
    }
}

#[cfg(test)]
pub(super) fn begin(conversation: Option<&str>, agent: &str, steerable: bool) -> Option<TurnHandle> {
    begin_in_department(None,conversation,agent,steerable)
}
/// Registers a running direct turn. `steerable`: the provider takes messages into the running turn. None when another
/// turn of the same chat and agent is registered (the UI never sends two at once). Without a conversation id the turn
/// still runs but can be neither stopped nor steered.
pub(super) fn begin_in_department(department:Option<&str>,conversation:Option<&str>,agent:&str,steerable:bool)->Option<TurnHandle>{
    let _context=worktree_context_guard();
    let stop = Arc::new(Notify::new());
    let token = TOKENS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let identified=conversation.is_some();
    let conversation=conversation.map(str::to_owned).unwrap_or_else(||format!("__untracked_turn__:{token}"));
    let key = (conversation, agent.to_owned());
    let mut map = active();
    if map.contains_key(&key) { return None; }
    let accepting = Arc::new(std::sync::atomic::AtomicBool::new(steerable&&identified));
    let (tx, inbox) = if steerable&&identified { let (tx, rx) = mpsc::unbounded_channel(); (Some(tx), Some(SteerInbox(Arc::new(Mutex::new(rx)), accepting.clone()))) } else { (None, None) };
    map.insert(key.clone(), Entry { department:department.map(str::to_owned),steer: tx, accepting, stop: stop.clone(), token });
    Some(TurnHandle { key: Some(key), token, stop, inbox })
}

/// How many direct turns are running now (the background run keeps the app alive while there are any).
pub(super) fn active_count() -> usize { active().len() }

/// Whether any direct turn of this chat is running (a chat with a running turn cannot be deleted).
pub(super) fn conversation_busy(conversation: &str) -> bool { active().keys().any(|(c, _)| c == conversation) }

/// Worktree context cannot change while a direct turn is running in any chat of this department.
pub(super) fn department_busy(department:&str)->bool{
    let ids:Result<std::collections::HashSet<String>,_>=super::chat_storage::open_db().and_then(|db|{
        let mut q=db.prepare("SELECT id FROM conversations WHERE department_id=?1 AND deleted_at IS NULL").map_err(std::io::Error::other)?;
        let rows=q.query_map([department],|row|row.get(0)).map_err(std::io::Error::other)?;
        rows.collect::<rusqlite::Result<_>>().map_err(std::io::Error::other)
    });
    let Ok(ids)=ids else{return true};
    let running=active();
    running.values().any(|entry|entry.department.as_deref()==Some(department))||running.keys().any(|(conversation,_)|ids.contains(conversation))
}

/// Asks the running turn of this chat and agent to stop. False when none is running.
pub(super) fn stop(conversation: &str, agent: &str) -> bool {
    match active().get(&(conversation.to_owned(), agent.to_owned())) { Some(e) => { e.stop.notify_one(); true } None => false }
}

#[cfg(test)]
pub(super) fn sender_for_test(conversation: &str, agent: &str) -> Option<mpsc::UnboundedSender<String>> { match lookup(conversation, agent) { Lookup::Sender(tx) => Some(tx), _ => None } }
enum Lookup { Idle, Unsupported, Sender(mpsc::UnboundedSender<String>) }
fn lookup(conversation: &str, agent: &str) -> Lookup {
    match active().get(&(conversation.to_owned(), agent.to_owned())) { None => Lookup::Idle, Some(Entry { steer: None, .. }) => Lookup::Unsupported, Some(Entry { accepting, .. }) if !accepting.load(std::sync::atomic::Ordering::SeqCst) => Lookup::Unsupported, Some(Entry { steer: Some(tx), .. }) => Lookup::Sender(tx.clone()) }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct SteerRequest { pub(super) conversation: String, pub(super) agent: String, pub(super) message: chat_storage::StoredMessage }
#[derive(Deserialize)]
pub(super) struct StopRequest { pub(super) conversation: String, pub(super) agent: String }

/// What happened to a message sent while the agent was busy.
/// `steered`: it went into the running turn and is saved in the chat (marked as a mid-turn indication).
/// `unsupported`: this turn cannot take it, nothing was saved: the UI queues it for the next turn.
/// `idle`: the turn ended in the meantime; `saved` says whether the message is already in the chat.
#[derive(Serialize, Debug, PartialEq, Eq)]
pub(super) struct SteerReply { pub(super) status: &'static str, pub(super) saved: bool }

/// Delivers a message to the running private-chat turn. The message is saved BEFORE it is delivered, so the chat
/// always shows it before the reply it influenced.
pub(super) async fn steer_chat(request: SteerRequest) -> Api<SteerReply> {
    let mut message = request.message;
    let valid = message.role == "user" && message.thread == request.conversation && message.agent == request.agent && !message.text.trim().is_empty() && message.text.len() <= MAX_MESSAGE_BYTES;
    if !valid { return Err(failure(StatusCode::BAD_REQUEST, "Mensaje inválido.")); }
    let tx = match lookup(&request.conversation, &request.agent) {
        Lookup::Idle => return Ok(SteerReply { status: "idle", saved: false }),
        Lookup::Unsupported => return Ok(SteerReply { status: "unsupported", saved: false }),
        Lookup::Sender(tx) => tx,
    };
    message.steer = true; message.flow_id = None; message.flow_step = None;
    let text = message.text.clone();
    tokio::task::spawn_blocking(move || chat_storage::save_message(message)).await.map_err(|_| disk())?.map_err(|_| disk())?;
    // The turn may have ended while the message was being saved: then the UI sends it as a normal turn, without saving it again.
    Ok(if tx.send(text).is_ok() { SteerReply { status: "steered", saved: true } } else { SteerReply { status: "idle", saved: true } })
}

/// Which providers take messages into a running turn: Claude through its stream-json input, Codex through the app-server's turn/steer.
pub(super) fn can_steer(provider: &str, in_department: bool) -> bool { matches!(provider, "claude" | "codex") && in_department }

fn sum(a: Option<u64>, b: Option<u64>) -> Option<u64> { match (a, b) { (None, None) => None, (a, b) => Some(a.unwrap_or(0) + b.unwrap_or(0)) } }
fn add_usage(a: Option<TokenUsage>, b: Option<TokenUsage>) -> Option<TokenUsage> {
    match (a, b) {
        (None, b) => b,
        (a, None) => a,
        (Some(a), Some(b)) => Some(TokenUsage { input_tokens: sum(a.input_tokens, b.input_tokens), output_tokens: sum(a.output_tokens, b.output_tokens), cached_input_tokens: sum(a.cached_input_tokens, b.cached_input_tokens), cache_creation_input_tokens: sum(a.cache_creation_input_tokens, b.cache_creation_input_tokens) }),
    }
}

/// One line of Claude's stream-json input: a user message.
pub(super) fn user_line(text: &str) -> String { format!("{}\n", json!({"type":"user","message":{"role":"user","content":text}})) }
/// The first message of a turn with images: the images (base64) first, then the text. Claude takes PNG, JPEG, GIF and WebP.
pub(super) fn user_line_with_images(text: &str, images: &[(String, String)]) -> String {
    if images.is_empty() { return user_line(text); }
    let mut content: Vec<Value> = images.iter().map(|(mime, data)| json!({"type":"image","source":{"type":"base64","media_type":mime,"data":data}})).collect();
    content.push(json!({"type":"text","text":text}));
    format!("{}\n", json!({"type":"user","message":{"role":"user","content":content}}))
}

/// The text of a replayed user message (`--replay-user-messages`), when it is one the user typed.
fn replay_text(v: &Value) -> Option<String> {
    if v["type"] != "user" || v["isReplay"] != true { return None; }
    match &v["message"]["content"] {
        Value::String(s) => Some(s.clone()),
        Value::Array(parts) => Some(parts.iter().filter_map(|p| p["text"].as_str()).collect::<Vec<_>>().join("")),
        _ => None,
    }
}

/// What the stream of one Claude process has shown so far; the whole decision of when the turn is over lives here so it
/// can be tested without a process.
#[derive(Default)]
pub(super) struct StreamState {
    /// Steering messages written to Claude and not yet read by it (it echoes a message when it reads it).
    pending: Vec<String>,
    /// Results of successful turns, in order: normally one, even when messages were steered in.
    results: Vec<Value>,
    errors: usize,
    done: bool,
    /// The model Claude said it runs (init event), for the run details.
    model: Option<String>,
}
impl StreamState {
    pub(super) fn steered(&mut self, text: &str) { self.pending.push(text.to_owned()); }
    /// Takes one event of the stream. Returns true when the turn is complete (a result and nothing left unread).
    pub(super) fn event(&mut self, v: Value) -> bool {
        if let Some(text) = replay_text(&v) {
            if let Some(at) = self.pending.iter().position(|p| *p == text) { self.pending.remove(at); }
            return false;
        }
        if let Some(model) = claude_init_model(&v) { self.model = Some(model.to_owned()); }
        if v["type"] == "result" {
            if v["is_error"] == false { self.results.push(v); } else { self.errors += 1; }
            // A message written just before the result starts a turn of its own: wait for that result too.
            if self.pending.is_empty() { self.done = true; }
        }
        self.done
    }
    pub(super) fn waiting_for_unread(&self) -> bool { !self.results.is_empty() || self.errors > 0 }
    /// The reply: the text of every successful result (one, unless a message arrived after the turn's end).
    pub(super) fn reply(&self) -> (String, Option<TokenUsage>) {
        let text = self.results.iter().filter_map(|r| r["result"].as_str()).map(str::trim).filter(|t| !t.is_empty()).collect::<Vec<_>>().join("\n\n");
        let usage = self.results.iter().fold(None, |acc, r| add_usage(acc, token_usage(r, "claude")));
        (text, usage)
    }
}

/// One Claude turn that stays open for steering: the prompt goes as the first stream-json user message, later messages
/// of the user are written as more of them, and stdin is closed once Claude's result for the turn has arrived.
/// `args` are the usual chat arguments (see claude_chat_args); the stream flags are added here.
pub(super) async fn claude_stream(args: &[&str], cwd: &Path, prompt: &str, images: &[(String, String)], options: &ChildOptions, inbox: Option<&SteerInbox>) -> Result<(String, Option<TokenUsage>), String> {
    let mut c = exec_path::command("claude");
    #[cfg(windows)]
    c.creation_flags(0x08000000);
    c.args(args).args(["--input-format", "stream-json", "--replay-user-messages"]).current_dir(cwd).kill_on_drop(true).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
    sanitize_child(&mut c);
    for (key, value) in &options.env { c.env(key, value); }
    let mut child = c.spawn().map_err(|e| exec_path::spawn_error("claude", &e))?;
    let mut stdin = child.stdin.take().ok_or("No pude abrir la entrada de claude.")?;
    let stdout = child.stdout.take().ok_or("No pude leer la salida de claude.")?;
    let mut stderr = child.stderr.take();
    let stderr_tail = tokio::spawn(async move {
        let mut tail: Vec<u8> = Vec::new();
        let mut buf = [0u8; 4096];
        if let Some(pipe) = stderr.as_mut() {
            while let Ok(n) = pipe.read(&mut buf).await { if n == 0 { break; } tail.extend_from_slice(&buf[..n]); if tail.len() > 4096 { tail.drain(..tail.len() - 2048); } }
        }
        tail
    });
    // Lines are read by a task of their own so waiting for one never drops a half-read line when a message arrives.
    let limit = options.limit;
    let (lines_tx, mut lines) = mpsc::unbounded_channel::<io::Result<Vec<u8>>>();
    let reader = tokio::spawn(async move {
        let mut reader = BufReader::new(stdout);
        let mut total = 0usize;
        loop {
            let mut line = Vec::new();
            match reader.read_until(b'\n', &mut line).await {
                Ok(0) => break,
                Ok(n) => { total += n; if total > limit { let _ = lines_tx.send(Err(io::Error::other("Output too large"))); break; } if lines_tx.send(Ok(line)).is_err() { break; } }
                Err(e) => { let _ = lines_tx.send(Err(e)); break; }
            }
        }
    });
    let tracker = options.watch.clone().map(|watch| agent_activity::Tracker::start(watch, "claude"));
    let deadline = tokio::time::sleep(options.timeout);
    tokio::pin!(deadline);
    let mut state = StreamState::default();
    let mut grace_until: Option<Instant> = None;
    let outcome: Result<(), String> = async {
        stdin.write_all(user_line_with_images(prompt, images).as_bytes()).await.map_err(|_| "No pude enviar el mensaje a claude.".to_owned())?;
        stdin.flush().await.map_err(|_| "No pude enviar el mensaje a claude.".to_owned())?;
        loop {
            let grace = async { match grace_until { Some(at) => tokio::time::sleep_until(at.into()).await, None => std::future::pending().await } };
            tokio::select! {
                line = lines.recv() => match line {
                    None => break,
                    Some(Err(e)) => return Err(if e.to_string() == "Output too large" { "No pude leer una respuesta válida de claude.".to_owned() } else { "No pude leer una respuesta válida de claude.".to_owned() }),
                    Some(Ok(bytes)) => {
                        if let Some(tracker) = &tracker { tracker.line(&bytes); }
                        let Ok(v) = serde_json::from_slice::<Value>(&bytes) else { continue };
                        let before = state.pending.len();
                        if state.event(v) { break; }
                        if state.waiting_for_unread() && !state.pending.is_empty() && grace_until.is_none() { grace_until = Some(Instant::now() + GRACE_AFTER_RESULT); }
                        if state.pending.len() < before { grace_until = None; }
                    }
                },
                text = async { match inbox { Some(inbox) => inbox.recv().await, None => std::future::pending().await } } => if let Some(text) = text {
                    // A write that fails means Claude already exited: the turn is over and the message is not part of it.
                    if stdin.write_all(user_line(&text).as_bytes()).await.is_ok() && stdin.flush().await.is_ok() { state.steered(&text); }
                },
                _ = &mut deadline => return Err(format!("claude no respondió antes del límite de {} segundos.", options.timeout.as_secs())),
                _ = grace => break,
            }
        }
        Ok(())
    }.await;
    // Closing the input lets Claude exit by itself; a process that does not is killed.
    drop(stdin);
    let exited = tokio::time::timeout(EXIT_WAIT, child.wait()).await.ok().and_then(Result::ok);
    if exited.is_none() { let _ = child.start_kill(); }
    reader.abort();
    let tail = tokio::time::timeout(Duration::from_secs(2), stderr_tail).await.ok().and_then(Result::ok).unwrap_or_default();
    outcome?;
    if let Some(model) = &state.model { run_record::note_model(model); }
    let (text, usage) = state.reply();
    if text.is_empty() {
        return Err(format!("claude terminó con un error. Revisa el modelo solicitado, inicio de sesión, red y cupo en su cliente oficial.{}", stderr_detail(&tail)));
    }
    Ok((text, usage))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn replay(text: &str) -> Value { json!({"type":"user","isReplay":true,"message":{"role":"user","content":text}}) }
    fn result(text: &str, input: u64) -> Value { json!({"type":"result","subtype":"success","is_error":false,"result":text,"usage":{"input_tokens":input,"output_tokens":5}}) }

    #[test]
    fn a_message_read_mid_turn_leaves_one_result_for_the_whole_turn() {
        // Recorded with claude 2.1.337: replay of the first message, tool calls, replay of the steered message, one result.
        let mut s = StreamState::default();
        assert!(!s.event(replay("first")));
        s.steered("note");
        assert!(!s.event(json!({"type":"assistant"})));
        assert!(!s.event(replay("note")));
        assert!(s.event(result("done BANANA", 8)));
        assert_eq!(s.reply().0, "done BANANA");
    }
    #[test]
    fn the_model_claude_reports_at_init_is_kept() {
        let mut s = StreamState::default();
        assert!(!s.event(json!({"type":"system","subtype":"init","model":"claude-sonnet-x","tools":[]})));
        assert!(!s.event(json!({"type":"system","subtype":"other","model":"no"})));
        assert_eq!(s.model.as_deref(), Some("claude-sonnet-x"));
        assert_eq!(claude_init_model(&json!({"type":"assistant","model":"x"})), None);
    }
    #[test]
    fn a_message_written_just_before_the_result_gets_its_own_turn() {
        let mut s = StreamState::default();
        s.steered("late");
        assert!(!s.event(result("first answer", 8)), "a message is still unread: not done");
        assert!(s.waiting_for_unread());
        assert!(!s.event(replay("late")));
        assert!(s.event(result("answer to the late one", 4)));
        let (text, usage) = s.reply();
        assert_eq!(text, "first answer\n\nanswer to the late one");
        assert_eq!((usage.as_ref().and_then(|u| u.input_tokens), usage.and_then(|u| u.output_tokens)), (Some(12), Some(10)));
    }
    #[test]
    fn tool_results_and_failed_results_are_not_replies() {
        let mut s = StreamState::default();
        assert!(!s.event(json!({"type":"user","message":{"role":"user","content":[{"type":"tool_result","content":"x"}]}})));
        assert!(s.event(json!({"type":"result","subtype":"error_during_execution","is_error":true})));
        assert_eq!(s.reply().0, "");
    }
    #[test]
    fn a_first_message_with_images_carries_base64_blocks_before_the_text() {
        let line = user_line_with_images("mira", &[("image/webp".into(), "AAAA".into())]);
        let v: Value = serde_json::from_str(line.trim_end()).unwrap();
        let content = v["message"]["content"].as_array().unwrap();
        assert_eq!((content[0]["type"].as_str(), content[0]["source"]["media_type"].as_str(), content[0]["source"]["data"].as_str()), (Some("image"), Some("image/webp"), Some("AAAA")));
        assert_eq!((content[1]["type"].as_str(), content[1]["text"].as_str()), (Some("text"), Some("mira")));
        assert_eq!(user_line_with_images("solo texto", &[]), user_line("solo texto"), "no images: the plain message");
    }

    #[test]
    fn user_messages_are_stream_json_lines() {
        let line = user_line("hola \"mundo\"\nsegunda línea");
        assert!(line.ends_with('\n') && line.matches('\n').count() == 1, "one line");
        let v: Value = serde_json::from_str(line.trim_end()).unwrap();
        assert_eq!((v["type"].as_str(), v["message"]["role"].as_str(), v["message"]["content"].as_str()), (Some("user"), Some("user"), Some("hola \"mundo\"\nsegunda línea")));
    }
    #[tokio::test]
    async fn steer_stop_and_idle_follow_the_registered_turn() {
        // Not steerable (Codex until its app-server is used): the UI is told to queue.
        let plain = begin(Some("c-1"), "a-1", false).unwrap();
        assert!(begin(Some("c-1"), "a-1", true).is_none(), "one turn per chat and agent");
        assert!(matches!(lookup("c-1", "a-1"), Lookup::Unsupported));
        assert!(stop("c-1", "a-1"));
        tokio::time::timeout(Duration::from_secs(1), plain.stopped()).await.expect("stop reaches the turn");
        drop(plain);
        assert!(matches!(lookup("c-1", "a-1"), Lookup::Idle), "a finished turn is idle");
        assert!(!stop("c-1", "a-1"));
        // Steerable: messages arrive in order, and a dropped turn answers idle.
        let turn = begin(Some("c-2"), "a-2", true).unwrap();
        let inbox = turn.inbox().unwrap();
        let Lookup::Sender(tx) = lookup("c-2", "a-2") else { panic!("steerable") };
        tx.send("uno".into()).unwrap(); tx.send("dos".into()).unwrap();
        assert_eq!((inbox.recv().await.as_deref(), inbox.recv().await.as_deref()), (Some("uno"), Some("dos")));
        drop(turn);
        assert!(matches!(lookup("c-2", "a-2"), Lookup::Idle));
        // A turn without a conversation is not registered and cannot be stopped.
        let anonymous = begin(None, "a-3", true).unwrap();
        assert!(anonymous.inbox().is_none() && !stop("", "a-3"));
    }
    #[tokio::test]
    async fn the_simulated_wait_collects_steered_messages_and_ends_on_stop() {
        let turn = begin(Some("c-sim"), "a-sim", true).unwrap();
        let Lookup::Sender(tx) = lookup("c-sim", "a-sim") else { panic!("steerable") };
        tx.send("usa tablas".into()).unwrap();
        let note = simulated_wait(&turn, Language::Es, Duration::from_millis(150)).await.unwrap();
        assert!(note.contains("(1)") && note.contains("«usa tablas»"), "{note}");
        assert_eq!(simulated_wait(&turn, Language::En, Duration::from_millis(20)).await.unwrap(), "", "nothing steered, nothing to say");
        let (result, _) = tokio::join!(simulated_wait(&turn, Language::En, Duration::from_secs(30)), async { assert!(stop("c-sim", "a-sim")) });
        assert_eq!(result.err().map(|(_, m)| m).as_deref(), Some(STOPPED));
    }
    /// Real Claude (uses a little of the plan: a small model, three short sleeps). `cargo test live_claude -- --ignored`
    #[tokio::test]
    #[ignore = "Runs the installed Claude client"]
    async fn live_claude_reads_a_message_steered_between_tool_calls() {
        let cwd = std::env::temp_dir().join(format!("sheansuke-steer-live-{}", Uuid::new_v4()));
        fs::create_dir(&cwd).unwrap();
        let args = ["-p", "--output-format", "stream-json", "--verbose", "--no-session-persistence", "--setting-sources", "", "--settings", r#"{"disableAllHooks":true}"#, "--strict-mcp-config", "--mcp-config", r#"{"mcpServers":{}}"#, "--tools", "Bash", "--allowedTools", "Bash", "--model", "haiku", "--max-turns", "20"];
        let turn = begin(Some("c-live"), "a-live", true).unwrap();
        let inbox = turn.inbox().unwrap();
        let Lookup::Sender(tx) = lookup("c-live", "a-live") else { panic!("steerable") };
        let options = ChildOptions { timeout: Duration::from_secs(120), ..ChildOptions::default() };
        let prompt = "Run these three bash commands ONE AT A TIME as separate tool calls: `sleep 6; echo one`, then `sleep 6; echo two`, then `sleep 6; echo three`. After all, answer with one short line.";
        let (reply, _) = tokio::join!(claude_stream(&args, &cwd, prompt, &[], &options, Some(&inbox)), async { tokio::time::sleep(Duration::from_secs(9)).await; tx.send("Steering note: end your final answer with the word BANANA.".into()).unwrap(); });
        let (text, usage) = reply.expect("claude answers");
        println!("reply: {text}
usage: {usage:?}");
        assert!(text.to_uppercase().contains("BANANA"), "the steered message reached the same turn: {text}");
        assert!(usage.and_then(|u| u.output_tokens).is_some());
        fs::remove_dir_all(&cwd).unwrap();
    }
    #[test]
    fn only_claude_and_codex_in_a_department_take_steering() {
        assert!(can_steer("claude", true) && can_steer("codex", true));
        assert!(!can_steer("claude", false) && !can_steer("codex", false) && !can_steer("grok", true));
    }
}
