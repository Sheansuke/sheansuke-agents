//! Run details ("execution transparency"): what one agent turn actually used and reported, kept with the reply or the
//! flow step so it can be shown later. Every value says where it comes from:
//! - measured by the app: time, instructions length, skills delivery plan and budget;
//! - reported by the provider: tokens and, when the client says it, the model that ran;
//! - derived: Codex reports a continued session's usage as a running total, so the turn's share is a difference;
//! - requested: the model and thinking level the app asked for.
//!
//! Nothing here is estimated: a value the provider did not give stays None and the UI shows it as not available.
//!
//! While a turn runs, the provider clients note what they learn (reported model, derived usage) through a task-local
//! scope opened by `agent_turn`, so no client signature changes. The finished record waits here, keyed by turn id, until
//! the reply is saved (direct chat) or the step is recorded (flow); only a few are kept, the oldest are dropped.
use std::{collections::VecDeque, future::Future, sync::{Arc, Mutex}};
use serde::{Deserialize, Serialize};

use super::agent_clients::{AgentProfile, TokenUsage};
use super::skill_catalog::{self, Delivery, SkillStatus};

/// Most finished records waiting to be saved. A record is taken when its reply is saved, so this only bounds the leftovers
/// of replies that were never saved (closed window, failed save).
const MAX_PENDING: usize = 64;
/// Longest reported model id kept.
const MAX_MODEL_CHARS: usize = 120;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub(super) struct RunRecord {
    pub provider: String,
    /// "ollama" when the turn ran a local model through `provider`'s CLI (then `provider` is the platform).
    #[serde(skip_serializing_if = "Option::is_none")] pub runtime: Option<String>,
    /// Requested by the app (None: the client's default).
    pub requested_model: Option<String>,
    pub requested_effort: Option<String>,
    /// Reported by the provider's client for this turn, when it says it.
    pub reported_model: Option<String>,
    /// Measured: wall time of the turn, from start to reply or error.
    pub elapsed_ms: u64,
    pub ok: bool,
    /// A clear rate/quota signal in a failed client's error. None also covers errors without a recognizable signal.
    #[serde(skip_serializing_if = "Option::is_none")] pub limit_kind: Option<String>,
    /// Reported (or derived, see `UsageRecord::derived`). None: the provider reported no usage.
    pub usage: Option<UsageRecord>,
    /// Measured: characters of the agent's own instructions sent with the turn.
    pub instructions_chars: usize,
    /// The skills budget in characters (None: unlimited).
    pub skills_budget: Option<usize>,
    /// Each active skill and how it travelled.
    pub skills: Vec<SkillRecord>,
    /// Measured: enabled guardrails (guidance) of the department and of the agent that were added to the turn, and the
    /// characters they add together. Zero for records made before guardrails existed.
    pub guardrails_department: usize,
    pub guardrails_agent: usize,
    pub guardrails_chars: usize,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub(super) struct UsageRecord {
    pub input: Option<u64>,
    pub output: Option<u64>,
    pub cache_read: Option<u64>,
    pub cache_write: Option<u64>,
    /// The app computed these from the provider's running total (Codex continued sessions).
    #[serde(default)]
    pub derived: bool,
    /// How the provider counts input: "excludesCache" (Claude) or "includesCache" (Codex), None when unknown.
    pub input_counts: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct SkillRecord {
    pub name: String,
    /// "agent", "department" or "folder".
    pub origin: String,
    /// "full", "catalogOnly", "onDemand" (listed with its path, read by the agent when needed) or "omitted" (over budget
    /// or not reachable with the turn's file tools).
    pub delivery: String,
}

/// What the provider clients learn while the turn runs.
#[derive(Debug, Default)]
struct Facts { reported_model: Option<String>, derived: bool, skills: Option<Vec<SkillRecord>> }

tokio::task_local! { static FACTS: Arc<Mutex<Facts>>; }

fn with_facts(f: impl FnOnce(&mut Facts)) {
    let _ = FACTS.try_with(|facts| f(&mut facts.lock().unwrap_or_else(|e| e.into_inner())));
}

/// The model the provider's client said it runs for this turn. Ignored outside a turn and for empty or odd ids.
pub(super) fn note_model(model: &str) {
    let model = model.trim();
    if model.is_empty() || model.chars().count() > MAX_MODEL_CHARS || model.chars().any(char::is_control) { return; }
    with_facts(|f| f.reported_model = Some(model.to_owned()));
}
/// The turn's usage was computed from a running total.
pub(super) fn note_derived() { with_facts(|f| f.derived = true); }
/// The skills exactly as this profile sends them (the last call of the turn wins: a retry without file tools sends them
/// pasted instead of on demand).
pub(super) fn note_skills(profile: &AgentProfile) { let skills = skills_of(profile); with_facts(|f| f.skills = Some(skills)); }

/// Runs `turn` with a scope where the clients can note facts, and builds its record.
pub(super) async fn record<T, F: Future<Output = Result<(T, Option<TokenUsage>), String>>>(provider: &str, model: Option<&str>, effort: Option<&str>, profile: &AgentProfile, turn: F) -> (Result<(T, Option<TokenUsage>), String>, RunRecord) {
    let facts = Arc::new(Mutex::new(Facts::default()));
    let started = std::time::Instant::now();
    let result = FACTS.scope(facts.clone(), turn).await;
    let elapsed_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
    let facts = std::mem::take(&mut *facts.lock().unwrap_or_else(|e| e.into_inner()));
    let usage = result.as_ref().ok().and_then(|(_, u)| u.as_ref()).map(|u| usage_record(provider, u, facts.derived));
    let record = RunRecord {
        provider: provider.to_owned(), runtime: super::ollama::active().map(|_| "ollama".to_owned()),
        // A local model is shown under the name the user picked, not the app's 32k copy of it.
        requested_model: model.map(|m| super::ollama::display_model(m).to_owned()), requested_effort: effort.map(str::to_owned),
        reported_model: facts.reported_model.map(|m| super::ollama::display_model(&m).to_owned()), elapsed_ms, ok: result.is_ok(), usage,
        limit_kind: result.as_ref().err().and_then(|e| limit_signal(e)).map(str::to_owned),
        instructions_chars: profile.instructions.chars().count(), skills_budget: profile.skills_budget.chars(),
        skills: facts.skills.unwrap_or_else(|| skills_of(profile)),
        guardrails_department: profile.department_guardrails.len(), guardrails_agent: profile.agent_guardrails.len(), guardrails_chars: profile.guardrails_chars(),
    };
    (result, record)
}

/// Only explicit client signals count. Generic advice mentioning quota is not evidence of a limit.
fn limit_signal(error: &str) -> Option<&'static str> {
    let e=error.to_ascii_lowercase();
    if ["insufficient_quota", "quota exceeded", "usage limit reached", "hit your usage limit"].iter().any(|s|e.contains(s)) { Some("quota") }
    else if ["rate_limit_error", "rate limit exceeded", "too many requests", "http 429", "status 429"].iter().any(|s|e.contains(s)) { Some("rate") }
    else { None }
}

fn usage_record(provider: &str, u: &TokenUsage, derived: bool) -> UsageRecord {
    let input_counts = match provider { "claude" => Some("excludesCache"), "codex" => Some("includesCache"), _ => None };
    UsageRecord { input: u.input_tokens, output: u.output_tokens, cache_read: u.cached_input_tokens, cache_write: u.cache_creation_input_tokens, derived, input_counts: input_counts.map(str::to_owned) }
}

/// How each active skill of `profile` travels: on demand when the turn has file tools (`skill_paths`), otherwise by the
/// delivery plan within the budget. Mirrors `skills_prompt_on_demand` and `plan_delivery`.
pub(super) fn skills_of(profile: &AgentProfile) -> Vec<SkillRecord> {
    let origin = |key: &str| key.split(':').next().unwrap_or(key).to_owned();
    let budget = profile.skills_budget.limit();
    match &profile.skill_paths {
        Some(paths) => {
            let active: Vec<&_> = profile.skills.iter().filter(|e| e.status == SkillStatus::Active).collect();
            let lines = skill_catalog::on_demand_lines(&profile.skills, skill_catalog::on_demand_budget(budget), |e| paths.get(&format!("{}/{}", e.origin_key, e.name)).cloned());
            active.iter().zip(lines).map(|(e, line)| SkillRecord { name: e.name.clone(), origin: origin(&e.origin_key), delivery: if line.is_some() { "onDemand" } else { "omitted" }.into() }).collect()
        }
        None => {
            let mut entries = profile.skills.clone();
            skill_catalog::plan_delivery(&mut entries, budget);
            entries.iter().filter(|e| e.status == SkillStatus::Active).map(|e| SkillRecord { name: e.name.clone(), origin: origin(&e.origin_key), delivery: match e.delivery {
                Some(Delivery::Full) => "full", Some(Delivery::CatalogOnly) => "catalogOnly", _ => "omitted" }.into() }).collect()
        }
    }
}

fn pending() -> &'static Mutex<VecDeque<(String, String, RunRecord)>> {
    static PENDING: std::sync::OnceLock<Mutex<VecDeque<(String, String, RunRecord)>>> = std::sync::OnceLock::new();
    PENDING.get_or_init(|| Mutex::new(VecDeque::new()))
}
/// Keeps a finished turn's record (of `agent`) until its reply is saved.
pub(super) fn finish(turn_id: &str, agent: &str, record: RunRecord) {
    let mut q = pending().lock().unwrap_or_else(|e| e.into_inner());
    q.retain(|(id, _, _)| id != turn_id);
    q.push_back((turn_id.to_owned(), agent.to_owned(), record));
    while q.len() > MAX_PENDING { q.pop_front(); }
}
/// The record of a turn, once (None: unknown turn, already taken, or dropped).
pub(super) fn take(turn_id: &str) -> Option<RunRecord> {
    let mut q = pending().lock().unwrap_or_else(|e| e.into_inner());
    let at = q.iter().position(|(id, _, _)| id == turn_id)?;
    q.remove(at).map(|(_, _, r)| r)
}
/// A copy of a turn's record, left waiting for its reply to be saved.
pub(super) fn peek(turn_id: &str) -> Option<RunRecord> {
    pending().lock().unwrap_or_else(|e| e.into_inner()).iter().find(|(id, _, _)| id == turn_id).map(|(_, _, r)| r.clone())
}
/// The record of a turn only if `agent` ran it (a reply saved under another agent gets none and leaves it waiting).
pub(super) fn take_for(turn_id: &str, agent: &str) -> Option<RunRecord> {
    let mut q = pending().lock().unwrap_or_else(|e| e.into_inner());
    let at = q.iter().position(|(id, owner, _)| id == turn_id && owner == agent)?;
    q.remove(at).map(|(_, _, r)| r)
}
/// Stored form (JSON), or None when it cannot be written.
pub(super) fn to_json(record: &RunRecord) -> Option<String> { serde_json::to_string(record).ok() }
/// Read back a stored record; anything unreadable is treated as no record.
pub(super) fn from_json(text: Option<&str>) -> Option<RunRecord> { text.and_then(|t| serde_json::from_str(t).ok()) }

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_explicit_client_limit_errors_are_counted() {
        assert_eq!(limit_signal("CLI: usage limit reached"),Some("quota"));
        assert_eq!(limit_signal("HTTP 429: too many requests"),Some("rate"));
        assert_eq!(limit_signal("Revisa el modelo, la red y el cupo"),None);
    }

    #[tokio::test]
    async fn a_turn_records_time_reported_model_and_usage_without_inventing_values() {
        let profile = AgentProfile { instructions: "be brief".into(), ..Default::default() };
        let (result, record) = record("claude", Some("sonnet"), None, &profile, async {
            note_model("claude-sonnet-x");
            Ok::<_, String>(("hi", Some(TokenUsage { input_tokens: Some(10), output_tokens: Some(5), cached_input_tokens: None, cache_creation_input_tokens: None })))
        }).await;
        assert!(result.is_ok());
        assert_eq!((record.reported_model.as_deref(), record.requested_model.as_deref(), record.instructions_chars, record.ok), (Some("claude-sonnet-x"), Some("sonnet"), 8, true));
        let usage = record.usage.unwrap();
        assert_eq!((usage.input, usage.output, usage.cache_read, usage.cache_write, usage.derived), (Some(10), Some(5), None, None, false), "missing values stay missing");
        assert_eq!(usage.input_counts.as_deref(), Some("excludesCache"));
    }

    #[tokio::test]
    async fn a_failed_turn_or_one_without_usage_has_no_usage() {
        let profile = AgentProfile::default();
        let (_, failed) = record("codex", None, None, &profile, async { Err::<(String, Option<TokenUsage>), _>("boom".to_string()) }).await;
        assert!(!failed.ok && failed.usage.is_none() && failed.reported_model.is_none());
        let (_, silent) = record("antigravity", None, None, &profile, async { Ok::<_, String>(("x", None)) }).await;
        assert!(silent.ok && silent.usage.is_none());
    }

    #[tokio::test]
    async fn derived_usage_is_marked_and_notes_outside_a_turn_are_ignored() {
        note_model("outside"); note_derived();
        let (_, record) = record("codex", None, None, &AgentProfile::default(), async {
            note_derived();
            Ok::<_, String>(("x", Some(TokenUsage { input_tokens: Some(1), ..Default::default() })))
        }).await;
        assert!(record.usage.as_ref().unwrap().derived);
        assert_eq!(record.reported_model, None);
        assert_eq!(record.usage.unwrap().input_counts.as_deref(), Some("includesCache"));
    }

    #[test]
    fn odd_model_ids_are_not_kept() {
        let facts = Arc::new(Mutex::new(Facts::default()));
        let rt = tokio::runtime::Builder::new_current_thread().build().unwrap();
        rt.block_on(FACTS.scope(facts.clone(), async { note_model("  "); note_model(&"x".repeat(500)); note_model("a\nb"); }));
        assert!(facts.lock().unwrap().reported_model.is_none());
    }

    #[test]
    fn pending_records_are_taken_once_and_bounded() {
        let id = format!("t-{}", uuid::Uuid::new_v4());
        finish(&id, "ana", RunRecord { provider: "claude".into(), ..Default::default() });
        assert!(take_for(&id, "beto").is_none(), "only the agent that ran the turn");
        assert_eq!(take_for(&id, "ana").map(|r| r.provider), Some("claude".into()));
        assert!(take(&id).is_none());
        for i in 0..MAX_PENDING + 5 { finish(&format!("{id}-{i}"), "ana", RunRecord::default()); }
        assert!(take(&format!("{id}-0")).is_none(), "the oldest leftovers are dropped");
        assert!(take(&format!("{id}-{}", MAX_PENDING + 4)).is_some());
    }

    #[tokio::test]
    async fn a_run_on_a_local_model_records_ollama_and_the_users_model_name() {
        let profile = AgentProfile::default();
        let turn = || async { Ok::<_, String>(((), None)) };
        let (_, plain) = record("claude", Some("sonnet"), None, &profile, turn()).await;
        assert_eq!(plain.runtime, None);
        assert!(!to_json(&plain).unwrap().contains("runtime"), "records of other providers keep their shape");
        let local = super::super::ollama::Active { base: "http://127.0.0.1:11434".into(), model: "gemma4:e4b-ctx32k".into() };
        let (_, rec) = super::super::ollama::scope(Some(local), record("claude", Some("gemma4:e4b-ctx32k"), None, &profile, turn())).await;
        assert_eq!((rec.provider.as_str(), rec.runtime.as_deref()), ("claude", Some("ollama")), "the platform stays the provider, the runtime says Ollama");
        assert_eq!(rec.requested_model.as_deref(), Some("gemma4:e4b"));
    }

    #[test]
    fn stored_records_round_trip_and_bad_json_is_no_record() {
        let r = RunRecord { provider: "codex".into(), elapsed_ms: 42, usage: Some(UsageRecord { input: Some(3), ..Default::default() }), ..Default::default() };
        assert_eq!(from_json(to_json(&r).as_deref()), Some(r));
        assert_eq!(from_json(Some("{not json")), None);
        assert_eq!(from_json(None), None);
    }
}
