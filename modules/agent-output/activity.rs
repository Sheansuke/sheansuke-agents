//! Live activity of a Codex or Claude run for the Output log (bottom panel): each line the CLI prints (Codex
//! `exec --json` events, Claude `stream-json` messages) becomes at most a few short entries: thinking, a tool call,
//! a plan update, an intermediate message, a retry or an error. While a run shows nothing for IDLE_WARN, an
//! "activity.idle" warning says so (the run is not stopped: long reasoning and approvals also look idle).
//! Details are short excerpts kept in memory only, like the rest of the log.

use super::agent_output::{Event, push};
use serde_json::Value;
use std::{sync::{Arc, atomic::{AtomicU64, Ordering}}, time::Duration};

/// Without any output for this long, the Output log warns (again at every multiple while it lasts).
pub(super) const IDLE_WARN: Duration = Duration::from_secs(3 * 60);
const CHECK_EVERY: Duration = Duration::from_secs(15);
const EXCERPT: usize = 220;

/// Who a run works for, so its entries land in that department and agent.
#[derive(Debug, Clone, Default)]
pub(super) struct Watch { pub department: String, pub agent_id: String, pub agent_name: String }

/// One summarized entry: kind code (the UI translates it), level and detail.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Item { pub kind: &'static str, pub level: &'static str, pub detail: String }
fn item(kind: &'static str, level: &'static str, detail: impl Into<String>) -> Item { Item { kind, level, detail: detail.into() } }

fn excerpt(text: &str) -> String {
    let flat: String = text.replace("**", "").split_whitespace().collect::<Vec<_>>().join(" ");
    if flat.chars().count() <= EXCERPT { flat } else { format!("{}…", flat.chars().take(EXCERPT - 1).collect::<String>().trim_end()) }
}

/// "tool · argument" for a tool call: the main argument (path, step, action, query) when there is one; other servers
/// than the app's file tools are named ("server › tool").
fn tool_label(server: Option<&str>, tool: &str, args: Option<&Value>) -> String {
    let name = match server { Some(s) if s != super::file_gate::SERVER_NAME => format!("{s} › {tool}"), _ => tool.to_owned() };
    let args = args.and_then(|a| if let Some(s) = a.as_str() { serde_json::from_str::<Value>(s).ok() } else { Some(a.clone()) });
    let main = args.as_ref().and_then(|a| {
        if let (Some(from), Some(to)) = (a.get("from").and_then(Value::as_str), a.get("to").and_then(Value::as_str)) { return Some(format!("{from} → {to}")); }
        ["path", "file_path", "step", "action", "query", "pattern", "command", "url"].iter().find_map(|k| a.get(*k).map(|v| v.as_str().map(str::to_owned).unwrap_or_else(|| v.to_string())))
    });
    match main { Some(m) if !m.is_empty() => format!("{name} · {}", excerpt(&m)), _ => name }
}

/// Claude names MCP tools "mcp__<server>__<tool>".
fn claude_tool(name: &str) -> (Option<&str>, &str) {
    name.strip_prefix("mcp__").and_then(|rest| rest.split_once("__")).map_or((None, name), |(s, t)| (Some(s), t))
}

/// The entries for one output line of `provider` ("codex" or "claude"); none for lines that say nothing new.
pub(super) fn summarize(provider: &str, line: &str) -> Vec<Item> {
    let Ok(v) = serde_json::from_str::<Value>(line.trim()) else { return Vec::new() };
    let kind = v["type"].as_str().unwrap_or_default();
    if provider == "codex" {
        let it = &v["item"];
        let it_type = it["type"].as_str().unwrap_or_default();
        return match (kind, it_type) {
            ("turn.started", _) => vec![item("activity.started", "info", "")],
            ("item.started", "mcp_tool_call") => vec![item("activity.tool", "info", tool_label(it["server"].as_str(), it["tool"].as_str().unwrap_or("?"), it.get("arguments")))],
            ("item.started", "command_execution") => vec![item("activity.tool", "info", excerpt(it["command"].as_str().unwrap_or("command")))],
            ("item.started", "web_search") => vec![item("activity.tool", "info", format!("web search · {}", excerpt(it["query"].as_str().unwrap_or(""))))],
            ("item.completed", "mcp_tool_call") if it["status"] == "failed" => {
                let label = tool_label(it["server"].as_str(), it["tool"].as_str().unwrap_or("?"), None);
                vec![item("activity.toolFailed", "warning", match it["error"]["message"].as_str() { Some(m) => format!("{label}: {}", excerpt(m)), None => label })]
            }
            ("item.completed", "reasoning") => it["text"].as_str().map(excerpt).filter(|t| !t.is_empty()).map(|t| item("activity.thinking", "info", t)).into_iter().collect(),
            ("item.completed", "agent_message") => it["text"].as_str().map(excerpt).filter(|t| !t.is_empty()).map(|t| item("activity.message", "info", t)).into_iter().collect(),
            ("item.started" | "item.updated" | "item.completed", "todo_list") => {
                let Some(list) = it["items"].as_array() else { return Vec::new() };
                let done = list.iter().filter(|i| i["completed"] == true).count();
                let next = list.iter().find(|i| i["completed"] != true).and_then(|i| i["text"].as_str()).map(excerpt).unwrap_or_default();
                vec![item("activity.plan", "info", if next.is_empty() { format!("{done}/{}", list.len()) } else { format!("{done}/{} · {next}", list.len()) })]
            }
            ("item.completed", "error") => vec![item("activity.warning", "warning", excerpt(it["message"].as_str().unwrap_or("")))],
            ("error", _) => vec![item("activity.warning", "warning", excerpt(v["message"].as_str().unwrap_or("")))],
            ("turn.failed", _) => vec![item("activity.error", "error", excerpt(v["error"]["message"].as_str().unwrap_or("")))],
            _ => Vec::new(),
        };
    }
    match kind {
        "system" if v["subtype"] == "init" => vec![item("activity.started", "info", "")],
        "system" if v["subtype"] == "api_retry" => vec![item("activity.warning", "warning", excerpt(&format!("retry {}", v["attempt"])))],
        "assistant" => v["message"]["content"].as_array().map(|blocks| blocks.iter().filter_map(|b| match b["type"].as_str() {
            Some("thinking") => b["thinking"].as_str().map(excerpt).filter(|t| !t.is_empty()).map(|t| item("activity.thinking", "info", t)),
            Some("text") => b["text"].as_str().map(excerpt).filter(|t| !t.is_empty()).map(|t| item("activity.message", "info", t)),
            Some("tool_use") => { let (server, tool) = claude_tool(b["name"].as_str().unwrap_or("?")); Some(item("activity.tool", "info", tool_label(server, tool, b.get("input")))) }
            _ => None,
        }).collect()).unwrap_or_default(),
        "user" => v["message"]["content"].as_array().map(|blocks| blocks.iter().filter(|b| b["type"] == "tool_result" && b["is_error"] == true)
            .map(|b| item("activity.toolFailed", "warning", excerpt(&tool_result_text(b)))).collect()).unwrap_or_default(),
        _ => Vec::new(),
    }
}
fn tool_result_text(block: &Value) -> String {
    match &block["content"] { Value::String(s) => s.clone(), Value::Array(parts) => parts.iter().filter_map(|p| p["text"].as_str()).collect::<Vec<_>>().join(" "), _ => String::new() }
}

fn now_ms() -> u64 { std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0) }

/// Follows one run: `line` reports each output line; dropping it ends the idle checks.
pub(super) struct Tracker { watch: Watch, provider: String, last: Arc<AtomicU64>, idle: tokio::task::AbortHandle }
impl Tracker {
    pub(super) fn start(watch: Watch, provider: &str) -> Self {
        let last = Arc::new(AtomicU64::new(now_ms()));
        let (seen, who) = (last.clone(), watch.clone());
        let idle = tokio::spawn(async move {
            let mut warned = 0u64;
            loop {
                tokio::time::sleep(CHECK_EVERY).await;
                let quiet = now_ms().saturating_sub(seen.load(Ordering::Relaxed));
                let periods = quiet / IDLE_WARN.as_millis() as u64;
                if periods == 0 { warned = 0; continue; }
                if periods <= warned { continue; }
                warned = periods;
                // Waiting for the user's approval is not a stall: the approval card already says so.
                if super::file_gate::pending(&who.department).iter().any(|p| p.agent_id == who.agent_id) { continue; }
                push(event(&who, "activity.idle", "warning", (quiet / 60_000).to_string()));
            }
        }).abort_handle();
        Self { watch, provider: provider.to_owned(), last, idle }
    }
    /// Counts as activity without a line to summarize (the app-server path writes its own entries).
    pub(super) fn touch(&self) { self.last.store(now_ms(), Ordering::Relaxed); }
    pub(super) fn line(&self, line: &[u8]) {
        self.last.store(now_ms(), Ordering::Relaxed);
        let Ok(text) = std::str::from_utf8(line) else { return };
        for it in summarize(&self.provider, text) { push(event(&self.watch, it.kind, it.level, it.detail)); }
    }
}
impl Drop for Tracker { fn drop(&mut self) { self.idle.abort(); } }

fn event(watch: &Watch, kind: &'static str, level: &'static str, detail: impl AsRef<str>) -> Event {
    Event::new("activity", kind, level).department(watch.department.clone()).agent(watch.agent_id.clone(), watch.agent_name.clone()).detail(detail)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    fn one(provider: &str, v: Value) -> Vec<Item> { summarize(provider, &v.to_string()) }

    #[test]
    fn codex_events_become_short_entries() {
        assert_eq!(one("codex", json!({"type":"turn.started"})), vec![item("activity.started", "info", "")]);
        assert_eq!(one("codex", json!({"type":"item.started","item":{"type":"mcp_tool_call","server":"files","tool":"read","arguments":{"path":"prueba.md"},"status":"in_progress"}})),
            vec![item("activity.tool", "info", "read · prueba.md")]);
        assert_eq!(one("codex", json!({"type":"item.started","item":{"type":"mcp_tool_call","server":"github","tool":"search","arguments":"{\"query\":\"x\"}"}})),
            vec![item("activity.tool", "info", "github › search · x")]);
        assert_eq!(one("codex", json!({"type":"item.completed","item":{"type":"mcp_tool_call","server":"files","tool":"write","status":"failed"}}))[0].kind, "activity.toolFailed");
        assert_eq!(one("codex", json!({"type":"item.completed","item":{"type":"reasoning","text":"**Checking the file**\n\nI will read it."}})),
            vec![item("activity.thinking", "info", "Checking the file I will read it.")]);
        assert_eq!(one("codex", json!({"type":"item.updated","item":{"type":"todo_list","items":[{"text":"a","completed":true},{"text":"b","completed":false}]}})),
            vec![item("activity.plan", "info", "1/2 · b")]);
        assert_eq!(one("codex", json!({"type":"error","message":"Reconnecting... 2/5"})), vec![item("activity.warning", "warning", "Reconnecting... 2/5")]);
        assert_eq!(one("codex", json!({"type":"turn.failed","error":{"message":"quota"}}))[0].level, "error");
        assert!(one("codex", json!({"type":"item.completed","item":{"type":"mcp_tool_call","status":"completed"}})).is_empty(), "the start was already shown");
        assert!(summarize("codex", "not json").is_empty());
        assert!(one("codex", json!({"type":"turn.completed","usage":{}})).is_empty());
    }

    #[test]
    fn claude_messages_become_short_entries() {
        assert_eq!(one("claude", json!({"type":"system","subtype":"init"})), vec![item("activity.started", "info", "")]);
        let msg = json!({"type":"assistant","message":{"content":[{"type":"thinking","thinking":"Plan the file"},{"type":"tool_use","name":"mcp__files__write","input":{"path":"a.md","content":"x"}},{"type":"text","text":"Done."}]}});
        assert_eq!(one("claude", msg), vec![item("activity.thinking", "info", "Plan the file"), item("activity.tool", "info", "write · a.md"), item("activity.message", "info", "Done.")]);
        assert_eq!(one("claude", json!({"type":"assistant","message":{"content":[{"type":"tool_use","name":"mcp__notion__search","input":{"query":"q"}}]}})), vec![item("activity.tool", "info", "notion › search · q")]);
        assert_eq!(one("claude", json!({"type":"user","message":{"content":[{"type":"tool_result","is_error":true,"content":[{"type":"text","text":"denied"}]}]}})), vec![item("activity.toolFailed", "warning", "denied")]);
        assert!(one("claude", json!({"type":"user","message":{"content":[{"type":"tool_result","content":"ok"}]}})).is_empty());
        assert!(one("claude", json!({"type":"result","is_error":false,"result":"x"})).is_empty());
    }

    #[test]
    fn excerpts_are_short_and_flat() {
        let long = "word ".repeat(200);
        let e = excerpt(&long);
        assert!(e.chars().count() <= EXCERPT && e.ends_with('…'));
        assert_eq!(tool_label(Some("files"), "move", Some(&json!({"from":"a","to":"b"}))), "move · a → b");
        assert_eq!(tool_label(None, "flow_results", Some(&json!({}))), "flow_results");
    }

    #[tokio::test]
    async fn a_tracked_run_reports_its_lines_in_the_output_log() {
        let tag = uuid::Uuid::new_v4().to_string();
        let before = super::super::agent_output::since(0, None).last;
        let t = Tracker::start(Watch { department: "dep-act".into(), agent_id: tag.clone(), agent_name: "yon".into() }, "codex");
        t.line(br#"{"type":"item.completed","item":{"type":"reasoning","text":"thinking hard"}}"#);
        drop(t);
        let page = super::super::agent_output::since(before, Some("dep-act"));
        let mine: Vec<_> = page.entries.into_iter().filter(|e| e.agent_id.as_deref() == Some(tag.as_str())).collect();
        assert_eq!(mine.len(), 1);
        assert_eq!((mine[0].source, mine[0].kind.as_str(), mine[0].detail.as_deref()), ("activity", "activity.thinking", Some("thinking hard")));
    }
}
