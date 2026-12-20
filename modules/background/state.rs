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

/// app_state key of the "desktop notifications" switch of the page (the window sends it; the engine has no other copy).
pub const NOTIFY_KEY: &str = "background_notify";
pub const SOUND_KEY: &str = "background_sound";
/// app_state key of the language of the tray and the toasts (the window sends it; the engine has no other copy).
pub const LANGUAGE_KEY: &str = "background_language";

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

/// Whether closing the window hides it. Background mode is always on: the only reason not to hide is a missing tray,
/// since without one there is no way back to the window (Linux, or when the tray failed to start).
pub fn should_hide(tray_ok: bool) -> bool { tray_ok }

/// The toast shown every time the window hides: the app keeps running (flows continue) and how to quit for good.
pub fn hidden_notice(status: &Status, es: bool) -> (&'static str, String) {
    let working = status.working();
    match (es, working) {
        (true, true) => ("Sigue trabajando en segundo plano", "La app sigue en ejecución y tus flujos continúan. Para cerrarla por completo usa el icono de la bandeja > Salir por completo.".into()),
        (true, false) => ("Sigue en segundo plano", "La app sigue en ejecución en la bandeja. Para cerrarla por completo usa el icono de la bandeja > Salir por completo.".into()),
        (false, true) => ("Still working in the background", "The app keeps running and your flows continue. To quit completely use the tray icon > Quit completely.".into()),
        (false, false) => ("Still running in the background", "The app keeps running in the tray. To quit completely use the tray icon > Quit completely.".into()),
    }
}

/// The confirmation before "Quit completely" stops running work.
pub fn quit_confirmation_text(status: &Status, es: bool) -> String {
    if es { format!("Hay trabajo en curso ({}). Si sales, se detiene: los flujos y comandos quedan marcados como interrumpidos y las aprobaciones pendientes se pierden.", status_line(status, true)) }
    else { format!("Work is in progress ({}). Quitting stops it: flows and commands are marked as interrupted and waiting approvals are lost.", status_line(status, false)) }
}

/// "Quit completely" asks first when this would stop something running or lose an approval.
pub fn quit_needs_confirmation(status: &Status) -> bool { status.working() || status.approvals_pending > 0 }

/// What the engine can see between two looks.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Snapshot {
    pub proposals_pending: usize,
    pub approval_ids: BTreeSet<String>,
    pub inbox_pending: usize,
    /// Latest flow of each department: flow id → status.
    pub flows: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoticeKind { Approval, Inbox, Proposals, FlowDone, FlowFailed }
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Notice { pub kind: NoticeKind, pub count: usize }

/// Compares looks and says what to tell the user while the window is hidden and the desktop-notifications switch is
/// on. It consumes events also while the window is visible or the switch is off (the page notifies those itself, or
/// the user wants none), so nothing old is announced when the window hides or the switch turns on later.
#[derive(Default)]
pub struct Watcher { prev: Option<Snapshot> }
impl Watcher {
    /// The first look only sets the starting point: what was already waiting is not announced.
    pub fn observe(&mut self, now: Snapshot, window_hidden: bool, notifications_on: bool) -> Vec<Notice> {
        let Some(prev) = self.prev.replace(now.clone()) else { return Vec::new() };
        if !window_hidden || !notifications_on { return Vec::new(); }
        let mut out = Vec::new();
        let approvals = now.approval_ids.difference(&prev.approval_ids).count();
        if approvals > 0 { out.push(Notice { kind: NoticeKind::Approval, count: approvals }); }
        if now.inbox_pending > prev.inbox_pending { out.push(Notice { kind: NoticeKind::Inbox, count: now.inbox_pending - prev.inbox_pending }); }
        if now.proposals_pending > prev.proposals_pending { out.push(Notice { kind: NoticeKind::Proposals, count: now.proposals_pending - prev.proposals_pending }); }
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
        (NoticeKind::Proposals, true) => ("Cambios pendientes de aprobación", format!("Revisa las propuestas nuevas en Tareas → Cambios propuestos ({n}).")),
        (NoticeKind::Proposals, false) => ("Changes waiting for your approval", format!("Review new proposals in Tasks → Proposed changes ({n}).")),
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

/// The language of the tray and the toasts; Spanish only when the window said so.
pub fn language_is_es() -> bool { super::chat_storage::app_value(LANGUAGE_KEY).ok().flatten().as_deref() == Some("es") }
pub fn set_language(language: &str) -> Result<(), String> {
    if !matches!(language, "es" | "en") { return Err("background.invalid".into()); }
    super::chat_storage::set_app_value(LANGUAGE_KEY, language).map_err(|e| e.to_string())
}

/// Whether desktop notifications are on. The desktop app starts with them on: only an explicit "off" the window
/// mirrored from the user's settings turns them off (nothing saved yet means the default, on).
pub fn notify_enabled() -> bool { notify_value_enabled(super::chat_storage::app_value(NOTIFY_KEY).ok().flatten().as_deref()) }
pub fn notify_value_enabled(saved: Option<&str>) -> bool { saved != Some("off") }
/// Whether the notification sound is on (same default rule as the switch).
pub fn sound_enabled() -> bool { notify_value_enabled(super::chat_storage::app_value(SOUND_KEY).ok().flatten().as_deref()) }
pub fn set_sound(enabled: bool) -> Result<(), String> { super::chat_storage::set_app_value(SOUND_KEY, if enabled { "on" } else { "off" }).map_err(|e| e.to_string()) }

/// The system sound of a toast the engine sends while the window is in the tray: a distinct one for a finished flow, a
/// failure and an approval (Inbox requests count as approvals). `os` is std::env::consts::OS. None: no sound is requested.
pub fn notice_sound(kind: NoticeKind, os: &str) -> &'static str {
    match (os, kind) {
        ("windows", NoticeKind::FlowDone) => "Mail",
        ("windows", NoticeKind::FlowFailed) => "SMS",
        ("windows", _) => "Reminder",
        ("macos", NoticeKind::FlowDone) => "Glass",
        ("macos", NoticeKind::FlowFailed) => "Basso",
        ("macos", _) => "Ping",
        (_, NoticeKind::FlowDone) => "complete",
        (_, NoticeKind::FlowFailed) => "dialog-error",
        (_, _) => "message-new-instant",
    }
}
pub fn set_notify(enabled: bool) -> Result<(), String> { super::chat_storage::set_app_value(NOTIFY_KEY, if enabled { "on" } else { "off" }).map_err(|e| e.to_string()) }

// ---------------------------------------------------------------------------------------------------------------
// Start notice: a request that came in through the inbound MCP and began running with nobody approving it

/// Longest department name shown in a toast.
const NAME_MAX: usize = 60;

/// Running plans (id → department name) that began with no approval at all: the token auto-accepted the request
/// (`inbound.autoAccepted` of its Inbox item) AND the department auto-approved the plan (`plan.autoApproved`).
/// A manual accept or a manual plan approval leaves one of the two marks out, so they never match. Errors read as none.
pub fn auto_starts_in(db: &rusqlite::Connection) -> BTreeMap<String, String> {
    let sql = "SELECT p.id, d.name FROM plans p JOIN departments d ON d.id = p.department_id WHERE p.status = 'running' \
        AND EXISTS(SELECT 1 FROM autonomous_log l WHERE l.ref_id = p.id AND l.kind = 'plan.autoApproved') \
        AND EXISTS(SELECT 1 FROM inbound_items i JOIN autonomous_log a ON a.ref_id = i.id AND a.kind = 'inbound.autoAccepted' WHERE i.plan_id = p.id)";
    let Ok(mut q) = db.prepare(sql) else { return BTreeMap::new() };
    let Ok(rows) = q.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))) else { return BTreeMap::new() };
    rows.flatten().collect()
}
pub fn read_auto_starts() -> BTreeMap<String, String> { super::chat_storage::open_db().map(|db| auto_starts_in(&db)).unwrap_or_default() }

/// Looks at `auto_starts_in` between two reads and says which departments to tell about, one entry per request.
/// Like `Watcher`, it consumes what it sees also while the window is visible or the switch is off, so nothing old is
/// announced later; the first look is only the starting point.
#[derive(Default)]
pub struct StartWatcher { seen: Option<BTreeSet<String>> }
impl StartWatcher {
    pub fn observe(&mut self, now: &BTreeMap<String, String>, window_hidden: bool, notifications_on: bool) -> Vec<String> {
        let ids: BTreeSet<String> = now.keys().cloned().collect();
        let Some(prev) = self.seen.replace(ids) else { return Vec::new() };
        if !window_hidden || !notifications_on { return Vec::new(); }
        now.iter().filter(|(id, _)| !prev.contains(*id)).map(|(_, name)| name.clone()).collect()
    }
}

/// The toast: the department's name only. Never the request, the token's name or any path.
pub fn start_text(department: &str, es: bool) -> (&'static str, String) {
    let name: String = department.chars().take(NAME_MAX).collect();
    if es { ("Trabajando en tu solicitud", format!("El departamento {name} está trabajando en tu solicitud.")) }
    else { ("Working on your request", format!("The {name} department is working on your request.")) }
}

// ---------------------------------------------------------------------------------------------------------------
// Activity notice: another tool (an inbound MCP token) changed things in the app

/// What one token did between two looks (the token's name is the label the user chose, never its secret).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Activity { pub token: String, pub created: usize, pub tasks: usize, pub changes: usize }

/// Watches the inbound log. Like `Watcher`, it consumes what it sees also while the window is visible or the switch is
/// off, so nothing old is announced later. One entry per token per look, so a burst of calls is one toast.
#[derive(Default)]
pub struct ActivityWatcher { last: Option<i64> }
impl ActivityWatcher {
    pub fn observe(&mut self, db: &rusqlite::Connection, window_hidden: bool, notifications_on: bool) -> Vec<Activity> {
        let Some(after) = self.last else { self.last = Some(super::inbound_store::log_max_id_in(db)); return Vec::new() };
        let rows = super::inbound_store::activity_since_in(db, after);
        self.last = Some(rows.last().map_or(after, |r| r.id).max(after));
        if !window_hidden || !notifications_on { return Vec::new(); }
        group_activity(rows.iter().map(|r| (r.token_name.as_str(), r.tool.as_str())))
    }
}
/// Groups calls by token (first seen first): created departments/agents, tasks sent and changes proposed.
pub fn group_activity<'a>(calls: impl Iterator<Item = (&'a str, &'a str)>) -> Vec<Activity> {
    let mut out: Vec<Activity> = Vec::new();
    for (token, tool) in calls {
        let at = match out.iter().position(|a| a.token == token) { Some(i) => i, None => { out.push(Activity { token: token.to_owned(), ..Default::default() }); out.len() - 1 } };
        match tool { "create_department" | "create_agent" => out[at].created += 1, "submit_task" => out[at].tasks += 1, _ => out[at].changes += 1 }
    }
    out
}
pub fn read_activity_db() -> Option<rusqlite::Connection> { super::chat_storage::open_db().ok() }

/// The toast: the token's name and what it did, in counts. No agent names, paths or message text.
pub fn activity_text(a: &Activity, es: bool) -> (String, String) {
    let name: String = a.token.chars().take(NAME_MAX).collect();
    let mut parts: Vec<String> = Vec::new();
    let plural = |n: usize, one: &str, many: &str| if n == 1 { format!("{n} {one}") } else { format!("{n} {many}") };
    if a.created > 0 { parts.push(if es { plural(a.created, "departamento o agente creado", "departamentos o agentes creados") } else { plural(a.created, "department or agent created", "departments or agents created") }); }
    if a.tasks > 0 { parts.push(if es { plural(a.tasks, "tarea enviada", "tareas enviadas") } else { plural(a.tasks, "task sent", "tasks sent") }); }
    if a.changes > 0 { parts.push(if es { plural(a.changes, "cambio propuesto", "cambios propuestos") } else { plural(a.changes, "change proposed", "changes proposed") }); }
    let title = if es { format!("Otra herramienta dio órdenes · {name}") } else { format!("Another tool sent commands · {name}") };
    (title, parts.join(" · "))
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
    let proposals_pending = db.as_ref().and_then(|db| super::inbound_store::pending_proposal_count_in(db).ok()).unwrap_or(0);
    // Guarded columns (they exist once those features ran): a missing one reads as off.
    let auto_modes = db.as_ref().is_some_and(|db| {
        let one = |sql: &str| db.query_row(sql, [], |r| r.get::<_, i64>(0)).unwrap_or(0) == 1;
        one("SELECT EXISTS(SELECT 1 FROM inbound_tokens WHERE revoked_at IS NULL AND auto_accept=1)") || one("SELECT EXISTS(SELECT 1 FROM departments WHERE auto_run=1)")
    });
    let snapshot = Snapshot { approval_ids, inbox_pending, proposals_pending, flows };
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
        Snapshot { proposals_pending: 0, approval_ids: approvals.iter().map(|s| s.to_string()).collect(), inbox_pending: inbox, flows: flows.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect() }
    }

    #[test]
    fn notifications_and_sound_default_on_until_the_user_turns_them_off() {
        assert!(notify_value_enabled(None));
        assert!(notify_value_enabled(Some("on")));
        assert!(!notify_value_enabled(Some("off")));
    }

    #[test]
    fn each_kind_of_notice_has_its_own_sound_on_every_os() {
        for os in ["windows", "macos", "linux"] {
            let done = notice_sound(NoticeKind::FlowDone, os);
            let failed = notice_sound(NoticeKind::FlowFailed, os);
            let approval = notice_sound(NoticeKind::Approval, os);
            assert!(done != failed && failed != approval && done != approval, "{os}");
            assert_eq!(notice_sound(NoticeKind::Inbox, os), approval, "{os}");
        }
    }

    #[test]
    fn background_is_always_on_unless_there_is_no_tray() {
        // Whatever the engine is doing (or not), closing hides when a tray exists.
        assert!(should_hide(true));
        // Without a tray there is no way back to the window, so it never hides.
        assert!(!should_hide(false));
    }

    #[test]
    fn the_close_notice_says_it_keeps_running_and_how_to_quit() {
        for es in [true, false] {
            for status in [Status::default(), busy()] {
                let (title, body) = hidden_notice(&status, es);
                assert!(!title.is_empty());
                assert!(body.contains(if es { "Salir por completo" } else { "Quit completely" }));
                assert!(body.contains(if es { "bandeja" } else { "tray" }));
            }
        }
        assert!(hidden_notice(&busy(), false).1.contains("flows continue"));
        assert!(hidden_notice(&busy(), true).1.contains("flujos continúan"));
    }

    #[test]
    fn the_quit_confirmation_mentions_interrupted_work() {
        assert!(quit_confirmation_text(&busy(), false).contains("interrupted"));
        assert!(quit_confirmation_text(&busy(), true).contains("interrumpidos"));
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
        assert!(w.observe(snap(&["a1"], 2, &[("f1", "running")]), true, true).is_empty());
    }

    #[test]
    fn hidden_window_announces_new_approvals_once() {
        let mut w = Watcher::default();
        w.observe(snap(&["old"], 0, &[]), true, true);
        assert!(w.observe(snap(&["old"], 0, &[]), true, true).is_empty(), "the one already waiting is not announced again");
        let n = w.observe(snap(&["old", "a", "b"], 0, &[]), true, true);
        assert_eq!(n, vec![Notice { kind: NoticeKind::Approval, count: 2 }]);
        assert!(w.observe(snap(&["old", "a", "b"], 0, &[]), true, true).is_empty(), "not repeated on the next look");
        assert!(w.observe(snap(&[], 0, &[]), true, true).is_empty(), "an answered or expired approval says nothing");
    }

    #[test]
    fn visible_window_leaves_the_notices_to_the_page_and_does_not_replay_them_later() {
        let mut w = Watcher::default();
        w.observe(snap(&[], 0, &[("f", "running")]), false, true);
        assert!(w.observe(snap(&["a"], 1, &[("f", "done")]), false, true).is_empty(), "the visible page notifies these itself");
        // The window hides afterwards: the old events are not announced now.
        assert!(w.observe(snap(&["a"], 1, &[("f", "done")]), true, true).is_empty());
    }

    #[test]
    fn every_background_notice_respects_the_notifications_switch() {
        let mut w = Watcher::default();
        w.observe(snap(&[], 0, &[("f1", "running"), ("f2", "running")]), true, false);
        // Switch off: approval, Inbox request, flow done and flow failed all stay silent.
        assert!(w.observe(snap(&["a"], 1, &[("f1", "done"), ("f2", "failed")]), true, false).is_empty());
        // Turning it on later does not replay what happened while it was off.
        assert!(w.observe(snap(&["a"], 1, &[("f1", "done"), ("f2", "failed")]), true, true).is_empty());
        // And new events are announced again once it is on.
        assert_eq!(w.observe(snap(&["a", "b"], 1, &[("f1", "done"), ("f2", "failed")]), true, true), vec![Notice { kind: NoticeKind::Approval, count: 1 }]);
    }

    #[test]
    fn flow_end_is_announced_only_when_it_was_running() {
        let mut w = Watcher::default();
        w.observe(snap(&[], 0, &[("f1", "running"), ("f2", "running"), ("f3", "done")]), true, true);
        let n = w.observe(snap(&[], 0, &[("f1", "done"), ("f2", "failed"), ("f3", "done")]), true, true);
        assert_eq!(n, vec![Notice { kind: NoticeKind::FlowDone, count: 1 }, Notice { kind: NoticeKind::FlowFailed, count: 1 }]);
        // A flow the user stopped, or one cut by a restart, is not an event worth a toast.
        let mut w = Watcher::default();
        w.observe(snap(&[], 0, &[("f", "running")]), true, true);
        assert!(w.observe(snap(&[], 0, &[("f", "stopped")]), true, true).is_empty());
    }

    #[test]
    fn a_new_flow_that_finished_between_looks_is_not_guessed() {
        let mut w = Watcher::default();
        w.observe(snap(&[], 0, &[]), true, true);
        // Never seen running: no notice (the engine cannot know it was not an old one).
        assert!(w.observe(snap(&[], 0, &[("f", "done")]), true, true).is_empty());
    }

    #[test]
    fn inbox_requests_are_announced_when_they_grow() {
        let mut w = Watcher::default();
        w.observe(snap(&[], 1, &[]), true, true);
        assert_eq!(w.observe(snap(&[], 3, &[]), true, true), vec![Notice { kind: NoticeKind::Inbox, count: 2 }]);
        assert!(w.observe(snap(&[], 2, &[]), true, true).is_empty());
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

    fn start_db() -> rusqlite::Connection {
        let db = rusqlite::Connection::open_in_memory().unwrap();
        db.execute_batch("CREATE TABLE departments(id TEXT PRIMARY KEY, name TEXT NOT NULL);
            CREATE TABLE plans(id TEXT PRIMARY KEY, department_id TEXT NOT NULL, status TEXT NOT NULL);
            CREATE TABLE inbound_items(id TEXT PRIMARY KEY, plan_id TEXT);
            CREATE TABLE autonomous_log(id INTEGER PRIMARY KEY AUTOINCREMENT, kind TEXT NOT NULL, ref_id TEXT NOT NULL DEFAULT '');
            INSERT INTO departments VALUES('d1','Marketing');").unwrap();
        db
    }
    /// A plan `p` of item `i`, with the marks the given automatic steps leave.
    fn plan_of_item(db: &rusqlite::Connection, p: &str, i: &str, status: &str, item_auto: bool, plan_auto: bool) {
        db.execute("INSERT INTO plans VALUES(?1,'d1',?2)", [p, status]).unwrap();
        db.execute("INSERT INTO inbound_items VALUES(?1,?2)", [i, p]).unwrap();
        if item_auto { db.execute("INSERT INTO autonomous_log(kind, ref_id) VALUES('inbound.autoAccepted', ?1)", [i]).unwrap(); }
        if plan_auto { db.execute("INSERT INTO autonomous_log(kind, ref_id) VALUES('plan.autoApproved', ?1)", [p]).unwrap(); }
    }

    #[test]
    fn the_automatic_path_gives_exactly_one_start_notice_per_request() {
        let db = start_db();
        let mut w = StartWatcher::default();
        assert!(w.observe(&auto_starts_in(&db), true, true).is_empty(), "the first look is only the starting point");
        plan_of_item(&db, "p1", "i1", "running", true, true);
        assert_eq!(w.observe(&auto_starts_in(&db), true, true), vec!["Marketing".to_owned()]);
        for _ in 0..3 { assert!(w.observe(&auto_starts_in(&db), true, true).is_empty(), "not once per step or per look"); }
        plan_of_item(&db, "p2", "i2", "running", true, true);
        assert_eq!(w.observe(&auto_starts_in(&db), true, true).len(), 1, "a second request is a second notice");
    }

    #[test]
    fn manual_approval_gives_no_start_notice() {
        let db = start_db();
        let mut w = StartWatcher::default();
        w.observe(&auto_starts_in(&db), true, true);
        // The token auto-accepted but the plan waited for the user's click.
        plan_of_item(&db, "p1", "i1", "running", true, false);
        // The user accepted the Inbox item by hand and the plan started by itself.
        plan_of_item(&db, "p2", "i2", "running", false, true);
        // A plan with no Inbox item at all (a message typed in the app) started by itself.
        db.execute("INSERT INTO plans VALUES('p3','d1','running')", []).unwrap();
        db.execute("INSERT INTO autonomous_log(kind, ref_id) VALUES('plan.autoApproved','p3')", []).unwrap();
        // Waiting for approval (not running yet) says nothing either.
        plan_of_item(&db, "p4", "i4", "draft", true, false);
        assert!(auto_starts_in(&db).is_empty());
        assert!(w.observe(&auto_starts_in(&db), true, true).is_empty());
    }

    #[test]
    fn the_start_notice_respects_the_window_and_the_switch_and_is_not_replayed() {
        let db = start_db();
        let mut w = StartWatcher::default();
        w.observe(&auto_starts_in(&db), true, true);
        plan_of_item(&db, "p1", "i1", "running", true, true);
        assert!(w.observe(&auto_starts_in(&db), false, true).is_empty(), "the window is visible: the user already sees it");
        assert!(w.observe(&auto_starts_in(&db), true, true).is_empty(), "and it is not announced when the window hides later");
        plan_of_item(&db, "p2", "i2", "running", true, true);
        assert!(w.observe(&auto_starts_in(&db), true, false).is_empty(), "notifications off in the settings");
        assert!(w.observe(&auto_starts_in(&db), true, true).is_empty(), "nor when they are turned on later");
    }

    #[test]
    fn the_start_notice_names_only_the_department() {
        for es in [true, false] {
            let (title, body) = start_text("Marketing", es);
            assert!(body.contains("Marketing") && !title.is_empty());
        }
        assert_eq!(start_text("Marketing", true).1, "El departamento Marketing está trabajando en tu solicitud.");
        let db = start_db();
        plan_of_item(&db, "p1", "i1", "running", true, true);
        db.execute("UPDATE plans SET status='running'", []).unwrap();
        // The only things the reading carries are a plan id and the department's name: the request text is not even read.
        let read = auto_starts_in(&db);
        assert_eq!(read.values().collect::<Vec<_>>(), vec!["Marketing"]);
        assert!(start_text(&"x".repeat(500), false).1.len() < 140, "a very long name is cut");
    }

    #[test]
    fn hidden_proposals_notify_once_even_when_inbox_shrinks() {
        let mut watcher = Watcher::default();
        assert!(watcher.observe(snap(&[], 1, &[]), true, true).is_empty());
        let next = || Snapshot { proposals_pending: 1, ..snap(&[], 0, &[]) };
        assert_eq!(watcher.observe(next(), true, true), vec![Notice { kind: NoticeKind::Proposals, count: 1 }]);
        assert!(watcher.observe(next(), true, true).is_empty());
    }

    #[test]
    fn activity_groups_by_token_and_counts_what_it_did() {
        let a = group_activity([("claude", "create_agent"), ("claude", "create_agent"), ("bot", "submit_task"), ("claude", "propose_add_skill")].into_iter());
        assert_eq!(a, vec![Activity { token: "claude".into(), created: 2, tasks: 0, changes: 1 }, Activity { token: "bot".into(), created: 0, tasks: 1, changes: 0 }]);
        let (title, body) = activity_text(&a[0], false);
        assert_eq!((title.as_str(), body.as_str()), ("Another tool sent commands · claude", "2 departments or agents created · 1 change proposed"));
        assert!(activity_text(&a[1], true).1.contains("tarea enviada"));
    }

    #[test]
    fn activity_watcher_skips_old_rows_reads_and_waiting_items() {
        let db = rusqlite::Connection::open_in_memory().unwrap();
        db.execute_batch("CREATE TABLE inbound_log(id INTEGER PRIMARY KEY AUTOINCREMENT, at TEXT, token_id TEXT, token_name TEXT, department_id TEXT, tool TEXT, outcome TEXT, detail TEXT NOT NULL DEFAULT '');").unwrap();
        let add = |tool: &str, outcome: &str, detail: &str| db.execute("INSERT INTO inbound_log(token_name, tool, outcome, detail) VALUES('claude', ?1, ?2, ?3)", [tool, outcome, detail]).unwrap();
        add("create_agent", "ok", "");
        let mut w = ActivityWatcher::default();
        assert!(w.observe(&db, true, true).is_empty(), "the first look is only the starting point");
        add("list_agents", "ok", ""); add("create_agent", "refused", "inbound.cooldown"); add("submit_task", "ok", ""); add("propose_set_flow", "ok", "");
        assert!(w.observe(&db, true, true).is_empty(), "reads, refusals and items waiting in the Inbox are not announced");
        add("create_agent", "ok", ""); add("create_agent", "ok", ""); add("submit_task", "ok", "auto");
        assert!(w.observe(&db, false, true).is_empty(), "consumed while the window is visible");
        add("create_agent", "ok", ""); add("create_agent", "ok", ""); add("submit_task", "ok", "auto");
        assert_eq!(w.observe(&db, true, false), vec![], "and while the switch is off");
        add("create_agent", "ok", ""); add("create_agent", "ok", ""); add("submit_task", "ok", "auto"); add("propose_add_skill", "ok", "auto");
        assert_eq!(w.observe(&db, true, true), vec![Activity { token: "claude".into(), created: 2, tasks: 1, changes: 1 }], "a burst is one entry");
        assert!(w.observe(&db, true, true).is_empty());
    }
}
