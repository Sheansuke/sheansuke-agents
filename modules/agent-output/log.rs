//! The general activity log shown in the bottom panel's "Output" tab: what the agents are doing across every department
//! (chat turns, flow steps, file tools, MCP calls, approvals). It lives in memory only, since the app started, and keeps
//! the newest MAX_ENTRIES. Entries carry codes and names; only the live activity of a run ("activity" source, see
//! activity.rs) carries short excerpts of what the model shows (thinking, plan, messages). The UI writes the text.

use serde::Serialize;
use std::{collections::VecDeque, sync::Mutex};

pub(super) const MAX_ENTRIES: usize = 2000;
/// At most this many entries per request, so a client far behind catches up in a few calls.
pub(super) const PAGE: usize = 500;
const MAX_TEXT: usize = 300;

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub(super) struct Entry {
    /// Increases by one per entry; clients ask for the entries after the last one they have.
    pub seq: u64,
    pub time: u64,
    /// "chat", "flow", "file", "approval".
    pub source: &'static str,
    /// What happened, as a code the UI translates (chat.started, flow.stepDone, file.write, approval.requested…).
    pub kind: String,
    /// "info", "success", "warning" or "error"; the UI also shows an icon and the kind's text.
    pub level: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")] pub department_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")] pub agent_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")] pub agent_name: Option<String>,
    /// A path, "server › tool", a step number or an error code: short and never a message body.
    #[serde(skip_serializing_if = "Option::is_none")] pub detail: Option<String>,
}

/// What a caller reports; seq and time are filled in here.
#[derive(Debug, Default, Clone)]
pub(super) struct Event {
    pub source: &'static str,
    pub kind: String,
    pub level: &'static str,
    pub department_id: Option<String>,
    pub agent_id: Option<String>,
    pub agent_name: Option<String>,
    pub detail: Option<String>,
}
impl Event {
    pub(super) fn new(source: &'static str, kind: impl Into<String>, level: &'static str) -> Self { Self { source, kind: kind.into(), level, ..Default::default() } }
    pub(super) fn department(mut self, id: impl Into<String>) -> Self { self.department_id = Some(id.into()).filter(|d: &String| !d.is_empty()); self }
    pub(super) fn agent(mut self, id: impl Into<String>, name: impl Into<String>) -> Self {
        self.agent_id = Some(id.into()).filter(|a: &String| !a.is_empty());
        self.agent_name = Some(name.into()).filter(|a: &String| !a.is_empty());
        self
    }
    pub(super) fn detail(mut self, text: impl AsRef<str>) -> Self {
        let clean: String = text.as_ref().chars().map(|c| if c.is_control() { ' ' } else { c }).take(MAX_TEXT).collect();
        self.detail = Some(clean).filter(|d| !d.trim().is_empty());
        self
    }
}

struct Log { next: u64, entries: VecDeque<Entry> }
static LOG: Mutex<Log> = Mutex::new(Log { next: 1, entries: VecDeque::new() });

fn now_ms() -> u64 { std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0) }

/// Adds an entry. Never fails and never blocks for long: callers are engine paths that must not depend on the log.
pub(super) fn push(event: Event) {
    let mut log = LOG.lock().unwrap_or_else(|e| e.into_inner());
    let seq = log.next;
    log.next += 1;
    log.entries.push_back(Entry { seq, time: now_ms(), source: event.source, kind: event.kind, level: event.level,
        department_id: event.department_id, agent_id: event.agent_id, agent_name: event.agent_name, detail: event.detail });
    while log.entries.len() > MAX_ENTRIES { log.entries.pop_front(); }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Page {
    pub entries: Vec<Entry>,
    /// The newest seq that exists (0 when empty): the client asks for after=last next time.
    pub last: u64,
    /// True when entries after `after` were dropped because the log was full (the client shows a note).
    pub truncated: bool,
    /// More entries than PAGE are waiting after this page.
    pub more: bool,
}

/// Entries after `after`, oldest first, optionally of one department (entries without a department are always included).
pub(super) fn since(after: u64, department: Option<&str>) -> Page {
    let log = LOG.lock().unwrap_or_else(|e| e.into_inner());
    let last = log.next - 1;
    let oldest = log.entries.front().map(|e| e.seq).unwrap_or(log.next);
    let matching = log.entries.iter().filter(|e| e.seq > after).filter(|e| department.is_none_or(|d| e.department_id.as_deref().is_none_or(|own| own == d)));
    let mut entries: Vec<Entry> = matching.take(PAGE + 1).cloned().collect();
    let more = entries.len() > PAGE;
    entries.truncate(PAGE);
    let page_last = if more { entries.last().map(|e| e.seq).unwrap_or(last) } else { last };
    Page { entries, last: page_last, truncated: after > 0 && after + 1 < oldest, more }
}

#[cfg(test)]
mod tests {
    use super::*;
    // The log is process-wide; these tests only look at entries they added (by a unique detail).
    #[test]
    fn entries_are_ordered_filtered_by_department_and_clean() {
        let tag = uuid::Uuid::new_v4().to_string();
        let before = since(0, None).last;
        push(Event::new("chat", "chat.started", "info").department("dep-a").agent("a1", "Ana").detail(format!("{tag}\nline")));
        push(Event::new("flow", "flow.finished", "success").department("dep-b").detail(&tag));
        push(Event::new("file", "file.read", "info").detail(&tag));
        let mine = |p: Page| p.entries.into_iter().filter(|e| e.detail.as_deref().is_some_and(|d| d.contains(&tag))).collect::<Vec<_>>();
        let all = mine(since(before, None));
        assert_eq!(all.len(), 3);
        assert!(all.windows(2).all(|w| w[0].seq < w[1].seq));
        assert!(!all[0].detail.as_deref().unwrap().contains('\n'));
        let only_a = mine(since(before, Some("dep-a")));
        assert_eq!(only_a.iter().map(|e| e.kind.as_str()).collect::<Vec<_>>(), vec!["chat.started", "file.read"]);
        assert!(since(u64::MAX - 1, None).entries.is_empty());
    }
    #[test]
    fn long_details_are_cut() {
        let event = Event::new("file", "file.write", "info").detail("x".repeat(1000));
        assert_eq!(event.detail.unwrap().chars().count(), MAX_TEXT);
        assert!(Event::new("file", "file.write", "info").detail("   ").detail.is_none());
    }
}
