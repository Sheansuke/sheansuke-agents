//! Background run of the desktop app (the window closes, the engine keeps working from the tray).
//!
//! Only the rules and the readings live here, with no Tauri types, so they run in the engine tests. The tray, the
//! close handler and the toasts are in src-tauri/src/background.rs. The web server never uses this: closing a tab
//! already leaves the engine running.
//!
//! What it never does: start flows, approve anything, change the 10 minutes an approval waits (gate.rs), or touch the
//! rules for deletes and for files outside the department folders. It only decides whether the window hides, and tells
//! the user when something needs them or ends.

use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};

/// app_state key of the "when I close the window" setting.
pub const CLOSE_KEY: &str = "background_close";
/// app_state key of the language of the tray and the toasts (the window sends it; the engine has no other copy).
pub const LANGUAGE_KEY: &str = "background_language";

/// What closing the window does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CloseSetting {
    /// Closing the window exits the app (how it worked before).
    Quit,
    /// Hide to the tray only while something needs the engine alive (default).
    Smart,
    /// Always hide to the tray; "Quit completely" is in the tray menu.
    Always,
}
impl CloseSetting {
    pub fn parse(value: Option<&str>) -> Self {
        match value { Some("quit") => Self::Quit, Some("always") => Self::Always, _ => Self::Smart }
    }
    pub fn as_str(self) -> &'static str {
        match self { Self::Quit => "quit", Self::Smart => "smart", Self::Always => "always" }
    }
}

/// What the engine is doing now. Counts only, never names or contents.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    pub flows_running: usize,
    /// Direct replies and coordinator planning turns.
    pub replies_running: usize,
    pub commands_running: usize,
    /// Approvals waiting for the user (they live in memory: quitting loses them).
    pub approvals_pending: usize,
    /// Requests from other tools waiting in the Inbox (kept in the database).
    pub inbox_pending: usize,
    /// The inbound MCP server is listening.
    pub mcp_on: bool,
    /// Some autonomous mode is on: an MCP token that auto-accepts, or a department that runs its plan.
    pub auto_modes: bool,
}
impl Status {
    /// Agents are working now.
    pub fn working(&self) -> bool { self.flows_running + self.replies_running + self.commands_running > 0 }
    /// Something only this process holds, or that must keep answering: work, approvals in memory, the MCP server.
    pub fn needs_engine(&self) -> bool { self.working() || self.approvals_pending > 0 || self.mcp_on }
}

/// Whether closing the window hides it. Without a tray there is no way back, so it never hides (Linux until a tray
/// is confirmed, or when the tray failed to start).
pub fn should_hide(setting: CloseSetting, status: &Status, tray_ok: bool) -> bool {
    tray_ok && match setting { CloseSetting::Quit => false, CloseSetting::Smart => status.needs_engine(), CloseSetting::Always => true }
}

/// "Quit completely" asks first when this would stop something running or lose an approval.
pub fn quit_needs_confirmation(status: &Status) -> bool { status.working() || status.approvals_pending > 0 }

/// What the engine can see between two looks.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Snapshot {
    pub approval_ids: BTreeSet<String>,
    pub inbox_pending: usize,
    /// Latest flow of each department: flow id → status.
    pub flows: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoticeKind { Approval, Inbox, FlowDone, FlowFailed }
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Notice { pub kind: NoticeKind, pub count: usize }

/// Compares looks and says what to tell the user while the window is hidden. It consumes events also while the
/// window is visible (the page notifies those itself), so nothing is repeated when the window hides later.
#[derive(Default)]
pub struct Watcher { prev: Option<Snapshot> }
impl Watcher {
    /// The first look only sets the starting point: what was already waiting is not announced.
    pub fn observe(&mut self, now: Snapshot, window_hidden: bool) -> Vec<Notice> {
        let Some(prev) = self.prev.replace(now.clone()) else { return Vec::new() };
        if !window_hidden { return Vec::new(); }
        let mut out = Vec::new();
        let approvals = now.approval_ids.difference(&prev.approval_ids).count();
        if approvals > 0 { out.push(Notice { kind: NoticeKind::Approval, count: approvals }); }
        if now.inbox_pending > prev.inbox_pending { out.push(Notice { kind: NoticeKind::Inbox, count: now.inbox_pending - prev.inbox_pending }); }
        let ended = |to: &str| now.flows.iter().filter(|(id, status)| status.as_str() == to && prev.flows.get(*id).is_some_and(|s| s == "running")).count();
        let (done, failed) = (ended("done"), ended("failed"));
        if done > 0 { out.push(Notice { kind: NoticeKind::FlowDone, count: done }); }
        if failed > 0 { out.push(Notice { kind: NoticeKind::FlowFailed, count: failed }); }
        out
    }
}

/// The toast: title and body in the user's language. No names, paths or reply text: the screen may be locked.
pub fn notice_text(notice: Notice, es: bool) -> (&'static str, String) {
    let n = notice.count;
    match (notice.kind, es) {
        (NoticeKind::Approval, true) => ("Necesita tu aprobación", if n == 1 { "Un agente espera tu respuesta. Si no contestas en 10 minutos se rechaza.".into() } else { format!("{n} agentes esperan tu respuesta. Si no contestas en 10 minutos se rechazan.") }),
        (NoticeKind::Approval, false) => ("Needs your approval", if n == 1 { "An agent is waiting for your answer. With no answer in 10 minutes it is refused.".into() } else { format!("{n} agents are waiting for your answer. With no answer in 10 minutes they are refused.") }),
        (NoticeKind::Inbox, true) => ("Petición en la bandeja de entrada", if n == 1 { "Otra herramienta dejó una petición que espera tu aprobación.".into() } else { format!("Otras herramientas dejaron {n} peticiones que esperan tu aprobación.") }),
        (NoticeKind::Inbox, false) => ("Request in the Inbox", if n == 1 { "Another tool left a request waiting for your approval.".into() } else { format!("Other tools left {n} requests waiting for your approval.") }),
        (NoticeKind::FlowDone, true) => ("Flujo terminado", if n == 1 { "Un flujo terminó y entregó su resultado.".into() } else { format!("{n} flujos terminaron.") }),
        (NoticeKind::FlowDone, false) => ("Flow finished", if n == 1 { "A flow finished and delivered its result.".into() } else { format!("{n} flows finished.") }),
        (NoticeKind::FlowFailed, true) => ("Un flujo se detuvo", if n == 1 { "Un flujo se detuvo por un fallo y espera tu decisión.".into() } else { format!("{n} flujos se detuvieron por un fallo.") }),
        (NoticeKind::FlowFailed, false) => ("A flow stopped", if n == 1 { "A flow stopped on a failure and waits for your decision.".into() } else { format!("{n} flows stopped on a failure.") }),
    }
}

/// The status line of the tray menu.
pub fn status_line(status: &Status, es: bool) -> String {
    let mut parts: Vec<String> = Vec::new();
    let plural = |n: usize, one: &str, many: &str| if n == 1 { format!("{n} {one}") } else { format!("{n} {many}") };
    if status.flows_running > 0 { parts.push(if es { plural(status.flows_running, "flujo corriendo", "flujos corriendo") } else { plural(status.flows_running, "flow running", "flows running") }); }
    if status.replies_running + status.commands_running > 0 { parts.push(if es { plural(status.replies_running + status.commands_running, "tarea en curso", "tareas en curso") } else { plural(status.replies_running + status.commands_running, "task running", "tasks running") }); }
    if status.approvals_pending > 0 { parts.push(if es { plural(status.approvals_pending, "aprobación pendiente", "aprobaciones pendientes") } else { plural(status.approvals_pending, "approval pending", "approvals pending") }); }
    if status.mcp_on { parts.push(if es { "MCP entrante activo".into() } else { "inbound MCP on".into() }); }
    let mut line = if parts.is_empty() { (if es { "Inactivo" } else { "Idle" }).to_owned() } else { parts.join(" · ") };
    if status.auto_modes { line.push_str(if es { " · modo automático activo" } else { " · automatic mode on" }); }
    line
}

// ---------------------------------------------------------------------------------------------------------------
// Saved settings (app_state: no schema change)

pub fn close_setting() -> CloseSetting { CloseSetting::parse(super::chat_storage::app_value(CLOSE_KEY).ok().flatten().as_deref()) }
/// "background.invalid" for anything but quit | smart | always.
pub fn set_close_setting(value: &str) -> Result<CloseSetting, String> {
    if !matches!(value, "quit" | "smart" | "always") { return Err("background.invalid".into()); }
    super::chat_storage::set_app_value(CLOSE_KEY, value).map_err(|e| e.to_string())?;
    Ok(CloseSetting::parse(Some(value)))
}
/// The language of the tray and the toasts; Spanish only when the window said so.
pub fn language_is_es() -> bool { super::chat_storage::app_value(LANGUAGE_KEY).ok().flatten().as_deref() == Some("es") }
pub fn set_language(language: &str) -> Result<(), String> {
    if !matches!(language, "es" | "en") { return Err("background.invalid".into()); }
    super::chat_storage::set_app_value(LANGUAGE_KEY, language).map_err(|e| e.to_string())
}

// ---------------------------------------------------------------------------------------------------------------
// Readings from the engine

fn count_flows(snapshot: &Snapshot) -> usize { snapshot.flows.values().filter(|s| s.as_str() == "running").count() }

/// One look: the counts and the snapshot. Errors reading the database count as nothing found (the window then
/// stays visible only through the other signals; it never hides because of a failed read).
pub fn read() -> (Status, Snapshot) {
    let flows: BTreeMap<String, String> = super::flow_store::latest_of_all().unwrap_or_default().into_iter().filter_map(|(_, f)| f).map(|f| (f.id, f.status)).collect();
    let approval_ids: BTreeSet<String> = super::file_gate::pending_ids().into_iter().collect();
    let db = super::chat_storage::open_db().ok();
    let inbox_pending = db.as_ref().and_then(|db| super::inbound_store::pending_in(db).ok()).map(|all| all.iter().map(|e| e.1.max(0) as usize).sum()).unwrap_or(0);
    // Guarded columns (they exist once those features ran): a missing one reads as off.
    let auto_modes = db.as_ref().is_some_and(|db| {
        let one = |sql: &str| db.query_row(sql, [], |r| r.get::<_, i64>(0)).unwrap_or(0) == 1;
        one("SELECT EXISTS(SELECT 1 FROM inbound_tokens WHERE revoked_at IS NULL AND auto_accept=1)") || one("SELECT EXISTS(SELECT 1 FROM departments WHERE auto_run=1)")
    });
    let snapshot = Snapshot { approval_ids, inbox_pending, flows };
    let status = Status {
        flows_running: count_flows(&snapshot),
        replies_running: super::chat_steering::active_count() + super::coordinator::planning_count(),
        commands_running: super::command_runner::running_count(),
        approvals_pending: snapshot.approval_ids.len(),
        inbox_pending,
        mcp_on: super::inbound_mcp::is_running(),
        auto_modes,
    };
    (status, snapshot)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn busy() -> Status { Status { flows_running: 1, ..Default::default() } }
    fn snap(approvals: &[&str], inbox: usize, flows: &[(&str, &str)]) -> Snapshot {
        Snapshot { approval_ids: approvals.iter().map(|s| s.to_string()).collect(), inbox_pending: inbox, flows: flows.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect() }
    }

    #[test]
    fn setting_parses_with_smart_as_the_default() {
        assert_eq!(CloseSetting::parse(None), CloseSetting::Smart);
        assert_eq!(CloseSetting::parse(Some("garbage")), CloseSetting::Smart);
        for s in [CloseSetting::Quit, CloseSetting::Smart, CloseSetting::Always] { assert_eq!(CloseSetting::parse(Some(s.as_str())), s); }
    }

    #[test]
    fn close_rule_follows_the_setting_and_the_state() {
        let idle = Status::default();
        // Quit: never hides, whatever is running.
        assert!(!should_hide(CloseSetting::Quit, &busy(), true));
        // Smart: hides only while the engine is needed.
        assert!(!should_hide(CloseSetting::Smart, &idle, true));
        assert!(should_hide(CloseSetting::Smart, &busy(), true));
        assert!(should_hide(CloseSetting::Smart, &Status { approvals_pending: 1, ..Default::default() }, true));
        assert!(should_hide(CloseSetting::Smart, &Status { mcp_on: true, ..Default::default() }, true));
        assert!(should_hide(CloseSetting::Smart, &Status { replies_running: 1, ..Default::default() }, true));
        assert!(should_hide(CloseSetting::Smart, &Status { commands_running: 1, ..Default::default() }, true));
        // An Inbox item alone is in the database: nothing to keep alive.
        assert!(!should_hide(CloseSetting::Smart, &Status { inbox_pending: 3, ..Default::default() }, true));
        // Always: hides even when idle.
        assert!(should_hide(CloseSetting::Always, &idle, true));
    }

    #[test]
    fn without_a_tray_the_window_never_hides() {
        for s in [CloseSetting::Quit, CloseSetting::Smart, CloseSetting::Always] { assert!(!should_hide(s, &busy(), false)); }
    }

    #[test]
    fn quitting_asks_only_when_something_would_be_lost() {
        assert!(!quit_needs_confirmation(&Status::default()));
        assert!(!quit_needs_confirmation(&Status { mcp_on: true, inbox_pending: 2, ..Default::default() }));
        assert!(quit_needs_confirmation(&busy()));
        assert!(quit_needs_confirmation(&Status { approvals_pending: 1, ..Default::default() }));
    }

    #[test]
    fn first_look_announces_nothing() {
        let mut w = Watcher::default();
        assert!(w.observe(snap(&["a1"], 2, &[("f1", "running")]), true).is_empty());
    }

    #[test]
    fn hidden_window_announces_new_approvals_once() {
        let mut w = Watcher::default();
        w.observe(snap(&["old"], 0, &[]), true);
        assert!(w.observe(snap(&["old"], 0, &[]), true).is_empty(), "the one already waiting is not announced again");
        let n = w.observe(snap(&["old", "a", "b"], 0, &[]), true);
        assert_eq!(n, vec![Notice { kind: NoticeKind::Approval, count: 2 }]);
        assert!(w.observe(snap(&["old", "a", "b"], 0, &[]), true).is_empty(), "not repeated on the next look");
        assert!(w.observe(snap(&[], 0, &[]), true).is_empty(), "an answered or expired approval says nothing");
    }

    #[test]
    fn visible_window_leaves_the_notices_to_the_page_and_does_not_replay_them_later() {
        let mut w = Watcher::default();
        w.observe(snap(&[], 0, &[("f", "running")]), false);
        assert!(w.observe(snap(&["a"], 1, &[("f", "done")]), false).is_empty(), "the visible page notifies these itself");
        // The window hides afterwards: the old events are not announced now.
        assert!(w.observe(snap(&["a"], 1, &[("f", "done")]), true).is_empty());
    }

    #[test]
    fn flow_end_is_announced_only_when_it_was_running() {
        let mut w = Watcher::default();
        w.observe(snap(&[], 0, &[("f1", "running"), ("f2", "running"), ("f3", "done")]), true);
        let n = w.observe(snap(&[], 0, &[("f1", "done"), ("f2", "failed"), ("f3", "done")]), true);
        assert_eq!(n, vec![Notice { kind: NoticeKind::FlowDone, count: 1 }, Notice { kind: NoticeKind::FlowFailed, count: 1 }]);
        // A flow the user stopped, or one cut by a restart, is not an event worth a toast.
        let mut w = Watcher::default();
        w.observe(snap(&[], 0, &[("f", "running")]), true);
        assert!(w.observe(snap(&[], 0, &[("f", "stopped")]), true).is_empty());
    }

    #[test]
    fn a_new_flow_that_finished_between_looks_is_not_guessed() {
        let mut w = Watcher::default();
        w.observe(snap(&[], 0, &[]), true);
        // Never seen running: no notice (the engine cannot know it was not an old one).
        assert!(w.observe(snap(&[], 0, &[("f", "done")]), true).is_empty());
    }

    #[test]
    fn inbox_requests_are_announced_when_they_grow() {
        let mut w = Watcher::default();
        w.observe(snap(&[], 1, &[]), true);
        assert_eq!(w.observe(snap(&[], 3, &[]), true), vec![Notice { kind: NoticeKind::Inbox, count: 2 }]);
        assert!(w.observe(snap(&[], 2, &[]), true).is_empty());
    }

    #[test]
    fn toasts_carry_no_names_or_contents_and_state_the_ten_minutes() {
        let (title, body) = notice_text(Notice { kind: NoticeKind::Approval, count: 1 }, false);
        assert_eq!(title, "Needs your approval");
        assert!(body.contains("10 minutes"));
        let (_, es) = notice_text(Notice { kind: NoticeKind::Approval, count: 2 }, true);
        assert!(es.contains("2 agentes") && es.contains("10 minutos"));
    }

    #[test]
    fn status_line_says_when_an_automatic_mode_is_on() {
        assert_eq!(status_line(&Status::default(), false), "Idle");
        let s = Status { flows_running: 2, approvals_pending: 1, mcp_on: true, auto_modes: true, ..Default::default() };
        assert_eq!(status_line(&s, false), "2 flows running · 1 approval pending · inbound MCP on · automatic mode on");
        assert_eq!(status_line(&Status { auto_modes: true, ..Default::default() }, true), "Inactivo · modo automático activo");
    }
}
