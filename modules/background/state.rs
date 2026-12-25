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
/// app_state key of the notice kinds the user left on (the window mirrors its per-event switches; unset means all on).
pub const EVENTS_KEY: &str = "background_events";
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
    /// Latest flow of each department: flow id → status.
    pub flows: BTreeMap<String, String>,
    /// Plans of the coordinator waiting for the user's review: "plan id:revision" → the chat that holds it. A revised plan is a new key.
    /// None when the read failed: the watcher then keeps what it knew, so a plan is neither announced twice nor lost.
    pub drafts: Option<BTreeMap<String, String>>,
    /// Questions of the coordinator that wait for the user: "blocker id:revision" → the chat that holds it. Same rules as `drafts`.
    pub questions: Option<BTreeMap<String, String>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoticeKind { Approval, Inbox, Proposals, FlowDone, FlowFailed, PlanReady, NeedsAnswer, Reply, CoordinatorReply, ChatFailed }
impl NoticeKind {
    /// The switch of the page's "Desktop notifications" settings that governs this kind (same names as modules/notifications/ui/prefs.ts).
    pub fn event(self) -> &'static str {
        match self {
            NoticeKind::Approval | NoticeKind::Inbox | NoticeKind::Proposals | NoticeKind::PlanReady | NoticeKind::NeedsAnswer => "approval",
            NoticeKind::FlowDone => "flowDone",
            NoticeKind::FlowFailed | NoticeKind::ChatFailed => "flowFailed",
            NoticeKind::Reply | NoticeKind::CoordinatorReply => "reply",
        }
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Notice { pub kind: NoticeKind, pub count: usize }

/// Compares looks and says what to tell the user while the window is hidden and the desktop-notifications switch is
/// on. It consumes events also while the window is visible or the switch is off (the page notifies those itself, or
/// the user wants none), so nothing old is announced when the window hides or the switch turns on later.
#[derive(Default)]
pub struct Watcher { prev: Option<Snapshot>, look: u64, drafted: Vec<(String, u64)> }
impl Watcher {
    /// The first look only sets the starting point: what was already waiting is not announced.
    pub fn observe(&mut self, now: Snapshot, window_hidden: bool, notifications_on: bool) -> Vec<Notice> {
        self.look += 1;
        let mut now = now;
        if now.drafts.is_none() { now.drafts = self.prev.as_ref().and_then(|p| p.drafts.clone()); }
        if now.questions.is_none() { now.questions = self.prev.as_ref().and_then(|p| p.questions.clone()); }
        let Some(prev) = self.prev.replace(now.clone()) else { return Vec::new() };
        let (now_drafts, prev_drafts) = (now.drafts.clone().unwrap_or_default(), prev.drafts.clone().unwrap_or_default());
        // Which chats just got a plan: remembered also when nothing is announced, so the coordinator's answer that
        // came with the plan is not announced a second time (see `recent_plan_chats`).
        let new_drafts: Vec<&String> = now_drafts.iter().filter(|(key, _)| !prev_drafts.contains_key(*key)).map(|(_, chat)| chat).collect();
        for chat in &new_drafts { self.drafted.push(((*chat).clone(), self.look)); }
        // A question comes with the coordinator's answer too: one notice for both.
        let (now_questions, prev_questions) = (now.questions.clone().unwrap_or_default(), prev.questions.clone().unwrap_or_default());
        let new_questions: Vec<&String> = now_questions.iter().filter(|(key, _)| !prev_questions.contains_key(*key)).map(|(_, chat)| chat).collect();
        for chat in &new_questions { self.drafted.push(((*chat).clone(), self.look)); }
        let keep_from = self.look.saturating_sub(2);
        self.drafted.retain(|(_, at)| *at >= keep_from);
        if !window_hidden || !notifications_on { return Vec::new(); }
        let mut out = Vec::new();
        let approvals = now.approval_ids.difference(&prev.approval_ids).count();
        if approvals > 0 { out.push(Notice { kind: NoticeKind::Approval, count: approvals }); }
        if !new_drafts.is_empty() { out.push(Notice { kind: NoticeKind::PlanReady, count: new_drafts.len() }); }
        if !new_questions.is_empty() { out.push(Notice { kind: NoticeKind::NeedsAnswer, count: new_questions.len() }); }
        if now.proposals_pending > prev.proposals_pending { out.push(Notice { kind: NoticeKind::Proposals, count: now.proposals_pending - prev.proposals_pending }); }
        let ended = |to: &str| now.flows.iter().filter(|(id, status)| status.as_str() == to && prev.flows.get(*id).is_some_and(|s| s == "running")).count();
        let (done, failed) = (ended("done"), ended("failed"));
        if done > 0 { out.push(Notice { kind: NoticeKind::FlowDone, count: done }); }
        if failed > 0 { out.push(Notice { kind: NoticeKind::FlowFailed, count: failed }); }
        out
    }
    /// Chats that got a plan or a question in this look or the one before. The coordinator saves its answer right after proposing the
    /// plan, so the two can land in different looks: the plan notice already says it.
    pub fn recent_plan_chats(&self) -> BTreeSet<String> {
        let from = self.look.saturating_sub(1);
        self.drafted.iter().filter(|(_, at)| *at >= from).map(|(chat, _)| chat.clone()).collect()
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
        (NoticeKind::PlanReady, true) => ("Plan listo para revisar", if n == 1 { "El coordinador dejó un plan: apruébalo, edítalo o pide cambios en la app.".into() } else { format!("El coordinador dejó {n} planes para revisar en la app.") }),
        (NoticeKind::PlanReady, false) => ("Plan ready to review", if n == 1 { "The coordinator left a plan: approve it, edit it or ask for changes in the app.".into() } else { format!("The coordinator left {n} plans to review in the app.") }),
        (NoticeKind::NeedsAnswer, true) => ("El coordinador necesita una respuesta", if n == 1 { "Falta información indispensable. Esa solicitud no empezará hasta que respondas en el chat.".into() } else { format!("{n} peticiones esperan tu respuesta en el chat. No empezarán hasta entonces.") }),
        (NoticeKind::NeedsAnswer, false) => ("The coordinator needs an answer", if n == 1 { "Indispensable information is missing. That request will not start until you answer in the chat.".into() } else { format!("{n} requests wait for your answer in the chat. They will not start until then.") }),
        (NoticeKind::Reply, true) => ("Un agente respondió", if n == 1 { "Su respuesta está en el chat.".into() } else { format!("{n} agentes respondieron en el chat.") }),
        (NoticeKind::Reply, false) => ("An agent replied", if n == 1 { "The reply is in the chat.".into() } else { format!("{n} agents replied in the chat.") }),
        (NoticeKind::CoordinatorReply, true) => ("El coordinador respondió", if n == 1 { "Puede que te haga una pregunta: míralo en el chat.".into() } else { format!("El coordinador dejó {n} respuestas en el chat.") }),
        (NoticeKind::CoordinatorReply, false) => ("The coordinator replied", if n == 1 { "It may be asking you something: see the chat.".into() } else { format!("The coordinator left {n} replies in the chat.") }),
        (NoticeKind::ChatFailed, true) => ("Un agente no pudo responder", if n == 1 { "Una respuesta falló. Abre el chat para reintentarla.".into() } else { format!("{n} respuestas fallaron. Abre el chat para reintentarlas.") }),
        (NoticeKind::ChatFailed, false) => ("An agent could not reply", if n == 1 { "A reply failed. Open the chat to retry it.".into() } else { format!("{n} replies failed. Open the chat to retry them.") }),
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
    // Replies are silent in the page too: the sound is for the end of a flow, a failure and something that needs approval.
    let kind = if matches!(kind, NoticeKind::PlanReady | NoticeKind::NeedsAnswer) { NoticeKind::Approval } else { kind };
    match (os, kind) {
        ("windows", NoticeKind::FlowDone) => "Mail",
        ("windows", NoticeKind::FlowFailed | NoticeKind::ChatFailed) => "SMS",
        ("windows", _) => "Reminder",
        ("macos", NoticeKind::FlowDone) => "Glass",
        ("macos", NoticeKind::FlowFailed | NoticeKind::ChatFailed) => "Basso",
        ("macos", _) => "Ping",
        (_, NoticeKind::FlowDone) => "complete",
        (_, NoticeKind::FlowFailed | NoticeKind::ChatFailed) => "dialog-error",
        (_, _) => "message-new-instant",
    }
}
/// Whether the toast of this kind has a sound at all (replies are silent, like in the page).
pub fn notice_has_sound(kind: NoticeKind) -> bool { !matches!(kind, NoticeKind::Reply | NoticeKind::CoordinatorReply) }
/// The notice kinds of the page's settings, as the page names them (modules/notifications/ui/prefs.ts).
pub const EVENT_NAMES: [&str; 5] = ["reply", "flowDone", "flowFailed", "approval", "inbound"];
/// Whether a kind of notice is on given what the window saved: nothing saved yet means all on, like the page's default.
pub fn events_value_enabled(saved: Option<&str>, event: &str) -> bool { saved.is_none_or(|list| list.split(',').any(|e| e == event)) }
pub fn event_enabled(event: &str) -> bool { events_value_enabled(super::chat_storage::app_value(EVENTS_KEY).ok().flatten().as_deref(), event) }
/// The window sends the kinds it has on. Unknown names are refused rather than saved.
pub fn set_events(events: &[String]) -> Result<(), String> {
    if events.iter().any(|e| !EVENT_NAMES.contains(&e.as_str())) { return Err("background.invalid".into()); }
    let mut kept: Vec<&str> = EVENT_NAMES.iter().copied().filter(|n| events.iter().any(|e| e == n)).collect();
    kept.dedup();
    super::chat_storage::set_app_value(EVENTS_KEY, &kept.join(",")).map_err(|e| e.to_string())
}

/// What the page says about itself: hidden (minimized, behind the tray, or in a hidden tab). The page stands down for
/// every notice while it is hidden and the engine takes over, so both read this same fact and none is lost or doubled.
static PAGE_HIDDEN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
pub fn set_page_hidden(hidden: bool) { PAGE_HIDDEN.store(hidden, std::sync::atomic::Ordering::SeqCst); }
/// The engine notifies when the window is not shown by the shell OR the page itself reports hidden.
pub fn out_of_sight(window_not_shown: bool) -> bool { window_not_shown || PAGE_HIDDEN.load(std::sync::atomic::Ordering::SeqCst) }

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
// Received notice: another tool filed a request in the Inbox (read from the inbound log, not from the count of waiting items)

/// Watches the inbound log for requests that arrived. A request that is accepted, rejected or expired before the next look still counts,
/// and one arriving while another is decided does not hide it (a count of waiting items does both). Like `Watcher`, it consumes
/// what it sees also while the window is visible or the switch is off; the first look is only the starting point, and a failed
/// read keeps the place so the next look reads the same rows again.
#[derive(Default)]
pub struct ReceivedWatcher { last: Option<i64> }
impl ReceivedWatcher {
    pub fn observe(&mut self, db: &rusqlite::Connection, window_hidden: bool, notifications_on: bool) -> Option<Notice> {
        let Some(after) = self.last else { self.last = super::inbound_store::try_log_max_id_in(db); return None };
        let ids = super::inbound_store::received_since_in(db, after).ok()?;
        self.last = Some(ids.last().copied().unwrap_or(after).max(after));
        (window_hidden && notifications_on && !ids.is_empty()).then(|| Notice { kind: NoticeKind::Inbox, count: ids.len() })
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Reply notice: an agent or the coordinator answered in a chat (read from the saved messages)

/// One answer saved in a chat: the row, its chat and whether the speaker is the department's coordinator.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reply { pub row: i64, pub chat: String, pub coordinator: bool }

/// Complete answers saved after row `after`. The saved message is the record that the answer ended (text still streaming is not
/// in the table), and both a direct agent and the coordinator's planning turn save theirs there. Flow step results (they carry a
/// flow id; the flow end has its own notice), the user's messages and answers in a deleted chat never count.
pub fn replies_since_in(db: &rusqlite::Connection, after: i64) -> rusqlite::Result<Vec<Reply>> {
    let mut q = db.prepare("SELECT m.rowid, m.conversation_id, COALESCE(a.is_coordinator, 0) FROM messages m \
        JOIN conversations c ON c.id = m.conversation_id AND c.deleted_at IS NULL LEFT JOIN agents a ON a.id = m.agent_id \
        WHERE m.rowid > ?1 AND m.role = 'assistant' AND m.flow_id IS NULL ORDER BY m.rowid LIMIT 500")?;
    q.query_map([after], |r| Ok(Reply { row: r.get(0)?, chat: r.get(1)?, coordinator: r.get::<_, i64>(2)? == 1 })).and_then(|rows| rows.collect())
}
fn newest_message_row(db: &rusqlite::Connection) -> Option<i64> { db.query_row("SELECT COALESCE(MAX(rowid), 0) FROM messages", [], |r| r.get(0)).ok() }

#[derive(Default)]
pub struct ReplyWatcher { last: Option<i64> }
impl ReplyWatcher {
    /// `plan_chats`: chats whose coordinator answer came with a plan (the plan notice already told the user).
    pub fn observe(&mut self, db: &rusqlite::Connection, window_hidden: bool, notifications_on: bool, plan_chats: &BTreeSet<String>) -> Vec<Notice> {
        let Some(after) = self.last else { self.last = newest_message_row(db); return Vec::new() };
        let Ok(rows) = replies_since_in(db, after) else { return Vec::new() };
        self.last = Some(rows.last().map_or(after, |r| r.row).max(after));
        if !window_hidden || !notifications_on { return Vec::new(); }
        let coordinator = rows.iter().filter(|r| r.coordinator && !plan_chats.contains(&r.chat)).count();
        let direct = rows.iter().filter(|r| !r.coordinator).count();
        let mut out = Vec::new();
        if direct > 0 { out.push(Notice { kind: NoticeKind::Reply, count: direct }); }
        if coordinator > 0 { out.push(Notice { kind: NoticeKind::CoordinatorReply, count: coordinator }); }
        out
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Failure notice: a direct agent or the coordinator could not answer (read from the engine's own output log)

/// Watches the engine's output log (`agent_output`, in memory, numbered) for chat turns that ended in an error. A direct agent and the
/// coordinator's planning turn both report `chat.failed` there; neither saves a message when it fails, so the saved messages
/// cannot tell. A stop (`chat.stopped`) is the user's own Stop button, so it needs no attention and is not announced; a refusal
/// before the turn starts answers the user's own action on screen. Like the other watchers it consumes while the window is
/// visible or the switch is off, and the first look is only the starting point (the log lives in memory: a restart empties it).
#[derive(Default)]
pub struct FailureWatcher { last: Option<u64> }
impl FailureWatcher {
    pub fn observe(&mut self, window_hidden: bool, notifications_on: bool) -> Option<Notice> {
        self.observe_with(window_hidden, notifications_on, |after| {
            let page = super::agent_output::since(after, None);
            (page.last, page.entries.iter().filter(|e| e.source == "chat" && e.kind == "chat.failed").count())
        })
    }
    /// `read(after)` gives the newest number read and how many failures were after `after`; `u64::MAX - 1` asks for the newest number only.
    pub fn observe_with(&mut self, window_hidden: bool, notifications_on: bool, read: impl Fn(u64) -> (u64, usize)) -> Option<Notice> {
        let Some(after) = self.last else { self.last = Some(read(u64::MAX - 1).0); return None };
        let (newest, failed) = read(after);
        self.last = Some(newest.max(after));
        (window_hidden && notifications_on && failed > 0).then_some(Notice { kind: NoticeKind::ChatFailed, count: failed })
    }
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
        let Some(after) = self.last else { self.last = super::inbound_store::try_log_max_id_in(db); return Vec::new() };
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

/// Plans waiting for the user's review; None when they could not be read.
pub fn drafts_in(db: &rusqlite::Connection) -> Option<BTreeMap<String, String>> {
    let mut q = db.prepare("SELECT id, revision, conversation_id FROM plans WHERE status = 'draft'").ok()?;
    let rows = q.query_map([], |r| Ok((format!("{}:{}", r.get::<_, String>(0)?, r.get::<_, i64>(1)?), r.get::<_, String>(2)?))).ok()?;
    rows.collect::<rusqlite::Result<_>>().ok()
}

/// Questions of the coordinator waiting for the user; None when they could not be read.
pub fn questions_in(db: &rusqlite::Connection) -> Option<BTreeMap<String, String>> {
    super::blocker_store::all_pending_in(db).ok().map(|all| all.into_iter().map(|b| (format!("{}:{}", b.id, b.revision), b.conversation_id)).collect())
}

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
    let drafts = db.as_ref().and_then(drafts_in);
    let questions = db.as_ref().and_then(questions_in);
    let snapshot = Snapshot { approval_ids, proposals_pending, flows, drafts, questions };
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
    /// The Inbox count is no longer part of what the watcher compares (see `ReceivedWatcher`), so the middle argument is unused.
    fn snap(approvals: &[&str], _inbox: usize, flows: &[(&str, &str)]) -> Snapshot {
        Snapshot { proposals_pending: 0, approval_ids: approvals.iter().map(|s| s.to_string()).collect(), flows: flows.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect(), drafts: Some(BTreeMap::new()), questions: Some(BTreeMap::new()) }
    }
    fn with_drafts(mut s: Snapshot, drafts: &[(&str, &str)]) -> Snapshot { s.drafts = Some(drafts.iter().map(|(k, c)| (k.to_string(), c.to_string())).collect()); s }

    #[test]
    fn a_question_is_announced_once_and_not_again_when_the_window_comes_back() {
        let with = |keys: &[&str]| { let mut s = snap(&[], 0, &[]); s.questions = Some(keys.iter().map(|k| (k.to_string(), "g1".to_owned())).collect()); s };
        let mut w = Watcher::default();
        assert!(w.observe(with(&[]), true, true).is_empty());
        assert_eq!(w.observe(with(&["b:1"]), true, true), vec![Notice { kind: NoticeKind::NeedsAnswer, count: 1 }]);
        assert!(w.recent_plan_chats().contains("g1"), "the coordinator's own reply is not a second notice");
        assert!(w.observe(with(&["b:1"]), false, true).is_empty() && w.observe(with(&["b:1"]), true, true).is_empty());
        let mut unread = snap(&[], 0, &[]); unread.questions = None;
        assert!(w.observe(unread, true, true).is_empty() && w.observe(with(&["b:1"]), true, true).is_empty(), "a failed read neither repeats nor loses it");
        assert_eq!(w.observe(with(&["b:2"]), true, true).len(), 1, "a different question is new");
        for es in [true, false] { assert!(!notice_text(Notice { kind: NoticeKind::NeedsAnswer, count: 1 }, es).1.is_empty()); }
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
    // ---- Received (inbound MCP) ---------------------------------------------------------------------------------

    fn log_db() -> rusqlite::Connection {
        let db = rusqlite::Connection::open_in_memory().unwrap();
        db.execute_batch("CREATE TABLE inbound_log(id INTEGER PRIMARY KEY AUTOINCREMENT, at TEXT, token_id TEXT, token_name TEXT, department_id TEXT, tool TEXT, outcome TEXT, detail TEXT NOT NULL DEFAULT '');").unwrap();
        db
    }
    fn call(db: &rusqlite::Connection, tool: &str, outcome: &str, detail: &str) { db.execute("INSERT INTO inbound_log(token_name, tool, outcome, detail) VALUES('codex', ?1, ?2, ?3)", [tool, outcome, detail]).unwrap(); }

    #[test]
    fn a_request_accepted_by_the_user_between_two_looks_is_still_announced() {
        // The old reading compared the number of waiting items: one arrived and one was decided in the same 4 seconds, so the count
        // stayed at 1 and nothing was said. The log of accepted calls does not care what the user did with the item afterwards.
        let mut old = Watcher::default();
        old.observe(snap(&[], 1, &[]), true, true);
        assert!(old.observe(snap(&[], 1, &[]), true, true).is_empty(), "the count cannot tell: this is the gap");
        let db = log_db();
        let mut w = ReceivedWatcher::default();
        assert_eq!(w.observe(&db, true, true), None, "the first look is only the starting point");
        call(&db, "submit_task", "ok", "");
        assert_eq!(w.observe(&db, true, true), Some(Notice { kind: NoticeKind::Inbox, count: 1 }));
        assert_eq!(w.observe(&db, true, true), None, "not repeated on the next look");
    }

    #[test]
    fn received_covers_tasks_and_follow_ups_but_not_reads_refusals_or_automatic_tasks() {
        let db = log_db();
        let mut w = ReceivedWatcher::default();
        w.observe(&db, true, true);
        call(&db, "list_tasks", "ok", ""); call(&db, "submit_task", "refused", "inbound.full"); call(&db, "submit_task", "ok", "auto");
        assert_eq!(w.observe(&db, true, true), None, "reads, refusals and automatic tasks (told by the activity and start notices) are not 'received'");
        // A follow-up is never accepted by itself, even for a token with automatic accepting: it waits for the user.
        call(&db, "send_followup", "ok", "auto"); call(&db, "submit_task", "ok", ""); call(&db, "submit_task", "ok", "");
        assert_eq!(w.observe(&db, true, true), Some(Notice { kind: NoticeKind::Inbox, count: 3 }), "one toast for a burst");
    }

    #[test]
    fn received_respects_the_window_and_the_switch_and_is_not_replayed() {
        let db = log_db();
        call(&db, "submit_task", "ok", "");
        let mut w = ReceivedWatcher::default();
        assert_eq!(w.observe(&db, true, true), None, "what was there at start (a restart) is not announced");
        call(&db, "submit_task", "ok", "");
        assert_eq!(w.observe(&db, false, true), None, "window visible: the page tells it, and the window restoring later does not replay it");
        assert_eq!(w.observe(&db, true, true), None);
        call(&db, "submit_task", "ok", "");
        assert_eq!(w.observe(&db, true, false), None, "notifications off");
        assert_eq!(w.observe(&db, true, true), None, "and not replayed when turned on");
    }

    #[test]
    fn a_failed_read_does_not_make_the_old_log_look_new() {
        // The table is unreadable at the first look: the starting point must not become 0 (which would announce every old row later).
        let db = rusqlite::Connection::open_in_memory().unwrap();
        let mut received = ReceivedWatcher::default();
        let mut activity = ActivityWatcher::default();
        assert_eq!(received.observe(&db, true, true), None);
        assert!(activity.observe(&db, true, true).is_empty());
        db.execute_batch("CREATE TABLE inbound_log(id INTEGER PRIMARY KEY AUTOINCREMENT, at TEXT, token_id TEXT, token_name TEXT, department_id TEXT, tool TEXT, outcome TEXT, detail TEXT NOT NULL DEFAULT '');").unwrap();
        call(&db, "submit_task", "ok", ""); call(&db, "create_agent", "ok", "");
        // Still the starting point: these two existed when the table became readable, so they are the baseline, not news.
        assert_eq!(received.observe(&db, true, true), None);
        assert!(activity.observe(&db, true, true).is_empty());
        call(&db, "submit_task", "ok", "");
        assert_eq!(received.observe(&db, true, true), Some(Notice { kind: NoticeKind::Inbox, count: 1 }));
        // A read that fails later keeps the place: the row is announced by the next good look.
        let mut w = ReceivedWatcher::default();
        w.observe(&db, true, true);
        call(&db, "submit_task", "ok", "");
        db.execute_batch("ALTER TABLE inbound_log RENAME TO moved;").unwrap();
        assert_eq!(w.observe(&db, true, true), None);
        db.execute_batch("ALTER TABLE moved RENAME TO inbound_log;").unwrap();
        assert_eq!(w.observe(&db, true, true), Some(Notice { kind: NoticeKind::Inbox, count: 1 }));
    }

    // ---- Plan ready --------------------------------------------------------------------------------------------

    #[test]
    fn a_plan_waiting_for_review_is_announced_once_while_hidden() {
        let mut w = Watcher::default();
        w.observe(with_drafts(snap(&[], 0, &[]), &[("old:1", "c0")]), true, true);
        assert!(w.observe(with_drafts(snap(&[], 0, &[]), &[("old:1", "c0")]), true, true).is_empty(), "a plan that was already waiting is not news");
        let now = with_drafts(snap(&[], 0, &[]), &[("old:1", "c0"), ("p:1", "c1")]);
        assert_eq!(w.observe(now.clone(), true, true), vec![Notice { kind: NoticeKind::PlanReady, count: 1 }]);
        assert!(w.observe(now, true, true).is_empty());
        // The coordinator revised it: a new revision is news again.
        assert_eq!(w.observe(with_drafts(snap(&[], 0, &[]), &[("old:1", "c0"), ("p:2", "c1")]), true, true), vec![Notice { kind: NoticeKind::PlanReady, count: 1 }]);
    }

    #[test]
    fn a_failed_plan_read_neither_replays_nor_loses_plans() {
        let mut w = Watcher::default();
        w.observe(with_drafts(snap(&[], 0, &[]), &[("p:1", "c1")]), true, true);
        let mut failed = snap(&[], 0, &[]); failed.drafts = None;
        assert!(w.observe(failed, true, true).is_empty());
        assert!(w.observe(with_drafts(snap(&[], 0, &[]), &[("p:1", "c1")]), true, true).is_empty(), "the plan known before the failed read is not announced again");
    }

    #[test]
    fn plans_follow_the_window_and_the_switch() {
        let mut w = Watcher::default();
        w.observe(snap(&[], 0, &[]), true, true);
        assert!(w.observe(with_drafts(snap(&[], 0, &[]), &[("a:1", "c")]), false, true).is_empty(), "visible window: the page tells it");
        assert!(w.observe(with_drafts(snap(&[], 0, &[]), &[("a:1", "c"), ("b:1", "d")]), true, false).is_empty(), "switch off");
        assert!(w.observe(with_drafts(snap(&[], 0, &[]), &[("a:1", "c"), ("b:1", "d")]), true, true).is_empty(), "not replayed on restore or when turned on");
    }

    // ---- Replies -----------------------------------------------------------------------------------------------

    fn chat_db() -> rusqlite::Connection {
        let db = rusqlite::Connection::open_in_memory().unwrap();
        db.execute_batch("CREATE TABLE conversations(id TEXT PRIMARY KEY, department_id TEXT, deleted_at INTEGER);
            CREATE TABLE agents(id TEXT PRIMARY KEY, is_coordinator INTEGER NOT NULL DEFAULT 0);
            CREATE TABLE messages(id TEXT PRIMARY KEY, conversation_id TEXT, role TEXT, agent_id TEXT, body TEXT, flow_id TEXT);
            INSERT INTO conversations VALUES('g','d1',NULL),('p','d1',NULL),('gone','d1',1);
            INSERT INTO agents VALUES('ana',0),('coord',1);").unwrap();
        db
    }
    fn say(db: &rusqlite::Connection, chat: &str, role: &str, agent: &str, flow: Option<&str>) {
        db.execute("INSERT INTO messages(id, conversation_id, role, agent_id, body, flow_id) VALUES(lower(hex(randomblob(8))), ?1, ?2, ?3, 'secret text', ?4)", rusqlite::params![chat, role, agent, flow]).unwrap();
    }
    const NO_PLANS: BTreeSet<String> = BTreeSet::new();

    #[test]
    fn a_direct_agent_reply_is_announced_while_hidden_and_never_shows_its_text() {
        let db = chat_db();
        say(&db, "p", "assistant", "ana", None);
        let mut w = ReplyWatcher::default();
        assert!(w.observe(&db, true, true, &NO_PLANS).is_empty(), "history at start is not announced");
        say(&db, "p", "user", "ana", None);
        assert!(w.observe(&db, true, true, &NO_PLANS).is_empty(), "the user's own message is not a reply");
        say(&db, "p", "assistant", "ana", None);
        let n = w.observe(&db, true, true, &NO_PLANS);
        assert_eq!(n, vec![Notice { kind: NoticeKind::Reply, count: 1 }]);
        for es in [true, false] { let (t, b) = notice_text(n[0], es); assert!(!t.contains("secret") && !b.contains("secret")); }
        assert!(w.observe(&db, true, true, &NO_PLANS).is_empty(), "not repeated");
    }

    #[test]
    fn the_coordinator_answering_or_asking_is_announced_apart_from_agents() {
        let db = chat_db();
        let mut w = ReplyWatcher::default();
        w.observe(&db, true, true, &NO_PLANS);
        say(&db, "g", "assistant", "coord", None); say(&db, "p", "assistant", "ana", None); say(&db, "p", "assistant", "ana", None);
        assert_eq!(w.observe(&db, true, true, &NO_PLANS), vec![Notice { kind: NoticeKind::Reply, count: 2 }, Notice { kind: NoticeKind::CoordinatorReply, count: 1 }]);
        assert_eq!(notice_has_sound(NoticeKind::CoordinatorReply), false, "replies are silent, like in the page");
    }

    #[test]
    fn the_answer_that_comes_with_a_plan_does_not_double_the_plan_notice() {
        let db = chat_db();
        let mut w = ReplyWatcher::default();
        w.observe(&db, true, true, &NO_PLANS);
        say(&db, "g", "assistant", "coord", None);
        let plan_chats: BTreeSet<String> = ["g".to_owned()].into();
        assert!(w.observe(&db, true, true, &plan_chats).is_empty());
        // The same chat later asks a question with no new plan: that one is announced.
        say(&db, "g", "assistant", "coord", None);
        assert_eq!(w.observe(&db, true, true, &NO_PLANS), vec![Notice { kind: NoticeKind::CoordinatorReply, count: 1 }]);
    }

    #[test]
    fn recent_plan_chats_cover_this_look_and_the_one_before_only() {
        let mut w = Watcher::default();
        w.observe(snap(&[], 0, &[]), true, true);
        w.observe(with_drafts(snap(&[], 0, &[]), &[("a:1", "c")]), false, true);
        assert!(w.recent_plan_chats().contains("c"));
        w.observe(with_drafts(snap(&[], 0, &[]), &[("a:1", "c")]), true, true);
        assert!(w.recent_plan_chats().contains("c"), "the answer may be saved one look after the plan");
        w.observe(with_drafts(snap(&[], 0, &[]), &[("a:1", "c")]), true, true);
        assert!(w.recent_plan_chats().is_empty());
    }

    #[test]
    fn flow_results_deleted_chats_visible_window_and_the_switch_stay_silent_and_nothing_replays() {
        let db = chat_db();
        let mut w = ReplyWatcher::default();
        w.observe(&db, true, true, &NO_PLANS);
        say(&db, "p", "assistant", "ana", Some("f1"));
        say(&db, "gone", "assistant", "ana", None);
        assert!(w.observe(&db, true, true, &NO_PLANS).is_empty(), "a flow step has its own notice at the end of the flow; a deleted chat says nothing");
        say(&db, "p", "assistant", "ana", None);
        assert!(w.observe(&db, false, true, &NO_PLANS).is_empty(), "visible window: the page tells it");
        assert!(w.observe(&db, true, true, &NO_PLANS).is_empty(), "restoring the window does not replay it");
        say(&db, "p", "assistant", "ana", None);
        assert!(w.observe(&db, true, false, &NO_PLANS).is_empty(), "notifications off");
        assert!(w.observe(&db, true, true, &NO_PLANS).is_empty(), "nor when they are turned on");
    }

    #[test]
    fn a_restart_starts_from_the_newest_message_and_a_failed_read_keeps_its_place() {
        let db = chat_db();
        say(&db, "p", "assistant", "ana", None); say(&db, "p", "assistant", "ana", None);
        let mut after_restart = ReplyWatcher::default();
        assert!(after_restart.observe(&db, true, true, &NO_PLANS).is_empty());
        assert!(after_restart.observe(&db, true, true, &NO_PLANS).is_empty(), "the old replies are not announced after a restart");
        say(&db, "p", "assistant", "ana", None);
        db.execute_batch("ALTER TABLE agents RENAME TO moved;").unwrap();
        assert!(after_restart.observe(&db, true, true, &NO_PLANS).is_empty(), "the read failed");
        db.execute_batch("ALTER TABLE moved RENAME TO agents;").unwrap();
        assert_eq!(after_restart.observe(&db, true, true, &NO_PLANS), vec![Notice { kind: NoticeKind::Reply, count: 1 }], "and the reply is announced by the next good look");
    }

    // ---- Preferences and who notifies --------------------------------------------------------------------------

    #[test]
    fn each_notice_follows_the_event_switch_of_the_page() {
        assert_eq!(NoticeKind::Reply.event(), "reply");
        assert_eq!(NoticeKind::CoordinatorReply.event(), "reply");
        assert_eq!(NoticeKind::FlowDone.event(), "flowDone");
        assert_eq!(NoticeKind::FlowFailed.event(), "flowFailed");
        for kind in [NoticeKind::Approval, NoticeKind::Inbox, NoticeKind::Proposals, NoticeKind::PlanReady] { assert_eq!(kind.event(), "approval"); }
        assert!(EVENT_NAMES.contains(&"inbound"), "start and activity notices follow the 'another tool' switch");
        assert!(events_value_enabled(None, "reply"), "nothing saved: all on, like the page");
        assert!(events_value_enabled(Some("reply,approval"), "reply"));
        assert!(!events_value_enabled(Some("approval"), "reply"));
        assert!(!events_value_enabled(Some(""), "approval"), "the user turned every kind off");
    }

    #[test]
    fn the_engine_notifies_when_the_page_says_it_is_hidden_even_if_the_shell_shows_the_window() {
        // The page stands down whenever the document is hidden (including a window covered by others); the engine reads the same fact.
        set_page_hidden(false);
        assert!(!out_of_sight(false));
        assert!(out_of_sight(true));
        set_page_hidden(true);
        assert!(out_of_sight(false), "no gap: the page is silent, so the engine speaks");
        set_page_hidden(false);
    }

    #[test]
    fn new_toasts_are_generic_in_both_languages() {
        for es in [true, false] {
            for kind in [NoticeKind::PlanReady, NoticeKind::Reply, NoticeKind::CoordinatorReply] {
                for count in [1, 3] {
                    let (title, body) = notice_text(Notice { kind, count }, es);
                    assert!(!title.is_empty() && !body.is_empty());
                    assert!(!body.contains('/') && !body.contains('\\'), "no paths");
                }
            }
        }
        assert_eq!(notice_sound(NoticeKind::PlanReady, "windows"), notice_sound(NoticeKind::Approval, "windows"), "a plan to review sounds like an approval");
    }
    // ---- Against the real schema --------------------------------------------------------------------------------

    #[test]
    fn the_readings_work_on_the_real_database_schema() {
        let dir = std::env::temp_dir().join(format!("sheansuke-bg-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut db = super::super::database::open_at(&dir.join("t.db")).unwrap();
        super::super::chat_storage::prepare(&mut db).unwrap();
        db.execute_batch("INSERT OR IGNORE INTO departments(id,name) VALUES('d1','Uno');
            INSERT INTO agents(id,department_id,name,provider,instructions,is_coordinator) VALUES('k','d1','coord','claude','',1),('a','d1','ana','claude','',0);
            INSERT INTO conversations(id,department_id,kind,agent_id,title) VALUES('g','d1','general',NULL,'General');").unwrap();
        // Replies: the direct agent, the coordinator, a flow step and the user.
        let say = |role: &str, agent: &str, flow: Option<&str>| db.execute("INSERT INTO messages(id,conversation_id,role,agent_id,agent_name,body,mode,flow_id) VALUES(lower(hex(randomblob(8))),'g',?1,?2,?2,'texto','simulated',?3)", rusqlite::params![role, agent, flow]).unwrap();
        let mut replies = ReplyWatcher::default();
        assert!(replies.observe(&db, true, true, &BTreeSet::new()).is_empty());
        say("assistant", "a", None); say("assistant", "k", None); say("assistant", "a", Some("flow")); say("user", "a", None);
        assert_eq!(replies.observe(&db, true, true, &BTreeSet::new()), vec![Notice { kind: NoticeKind::Reply, count: 1 }, Notice { kind: NoticeKind::CoordinatorReply, count: 1 }]);
        // Plans waiting for review.
        assert_eq!(drafts_in(&db), Some(BTreeMap::new()));
        db.execute("INSERT INTO plans(id,department_id,conversation_id,status,request,goal,mode,language) VALUES('p1','d1','g','draft','r','g','simulated','es')", []).unwrap();
        let drafts = drafts_in(&db).unwrap();
        assert_eq!(drafts.values().collect::<Vec<_>>(), vec!["g"]);
        assert!(drafts.keys().next().unwrap().starts_with("p1:"));
        // The Inbox log.
        let mut received = ReceivedWatcher::default();
        received.observe(&db, true, true);
        db.execute("INSERT INTO inbound_log(token_id,token_name,department_id,tool,outcome,detail) VALUES('t','codex','d1','submit_task','ok','')", []).unwrap();
        assert_eq!(received.observe(&db, true, true), Some(Notice { kind: NoticeKind::Inbox, count: 1 }));
        let _ = std::fs::remove_dir_all(&dir);
    }
    // ---- Failures ---------------------------------------------------------------------------------------------

    /// A fake output log: (seq, source, kind).
    fn fake_log<'a>(rows: &'a [(u64, &'static str, &'static str)]) -> impl Fn(u64) -> (u64, usize) + 'a {
        move |after| (rows.last().map_or(0, |r| r.0), rows.iter().filter(|r| r.0 > after && r.1 == "chat" && r.2 == "chat.failed").count())
    }

    #[test]
    fn a_failed_direct_or_coordinator_turn_is_announced_once_while_hidden() {
        let mut w = FailureWatcher::default();
        let mut rows = vec![(1, "chat", "chat.failed")];
        assert_eq!(w.observe_with(true, true, fake_log(&rows)), None, "an old failure is the starting point (a restart)");
        rows.extend([(2, "chat", "chat.started"), (3, "chat", "chat.failed"), (4, "chat", "chat.failed")]);
        assert_eq!(w.observe_with(true, true, fake_log(&rows)), Some(Notice { kind: NoticeKind::ChatFailed, count: 2 }));
        assert_eq!(w.observe_with(true, true, fake_log(&rows)), None, "not repeated");
    }

    #[test]
    fn stops_successes_and_other_sources_are_not_failures() {
        let mut w = FailureWatcher::default();
        let mut rows = vec![(1, "chat", "chat.done")];
        w.observe_with(true, true, fake_log(&rows));
        rows.extend([(2, "chat", "chat.stopped"), (3, "chat", "chat.done"), (4, "flow", "chat.failed"), (5, "file", "file.write")]);
        assert_eq!(w.observe_with(true, true, fake_log(&rows)), None, "the user's own Stop needs no attention");
    }

    #[test]
    fn failures_follow_the_window_the_switch_and_never_replay() {
        let mut w = FailureWatcher::default();
        let mut rows = vec![(1, "chat", "chat.done")];
        w.observe_with(true, true, fake_log(&rows));
        rows.push((2, "chat", "chat.failed"));
        assert_eq!(w.observe_with(false, true, fake_log(&rows)), None, "visible window: the page shows it in the chat");
        assert_eq!(w.observe_with(true, true, fake_log(&rows)), None, "restoring or hiding the window does not replay it");
        rows.push((3, "chat", "chat.failed"));
        assert_eq!(w.observe_with(true, false, fake_log(&rows)), None, "notifications off");
        assert_eq!(w.observe_with(true, true, fake_log(&rows)), None, "nor when turned on");
        rows.push((4, "chat", "chat.failed"));
        assert_eq!(w.observe_with(true, true, fake_log(&rows)), Some(Notice { kind: NoticeKind::ChatFailed, count: 1 }));
    }

    #[test]
    fn the_real_output_log_feeds_the_failure_watcher_and_the_notice_is_generic() {
        let tag = uuid::Uuid::new_v4().to_string();
        let mut w = FailureWatcher::default();
        w.observe(true, true);
        super::super::agent_output::push(super::super::agent_output::Event::new("chat", "chat.failed", "error").department("d").agent("a", "ana").detail(format!("secret {tag}")));
        super::super::agent_output::push(super::super::agent_output::Event::new("chat", "chat.stopped", "info"));
        let n = w.observe(true, true).expect("announced");
        assert_eq!(n.kind, NoticeKind::ChatFailed);
        assert!(n.count >= 1);
        for es in [true, false] { let (t, b) = notice_text(Notice { kind: NoticeKind::ChatFailed, count: 1 }, es); assert!(!t.contains(&tag) && !b.contains("secret") && !b.contains("ana")); }
        assert_eq!(NoticeKind::ChatFailed.event(), "flowFailed", "follows the failure switch, like the page's own failed-reply notice");
        assert!(notice_has_sound(NoticeKind::ChatFailed));
        for os in ["windows", "macos", "linux"] { assert_eq!(notice_sound(NoticeKind::ChatFailed, os), notice_sound(NoticeKind::FlowFailed, os), "{os}"); }
    }
}
