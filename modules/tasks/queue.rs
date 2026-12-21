//! The task queue: one persistent, sequential queue per department, run by the existing coordinator and flow engine.
//!
//! Nothing here is a second orchestrator. The queue only decides WHEN the next request is handed to the coordinator, through the same
//! `planMessage` path the chat and the inbound Inbox use. Planning, the plan card (the person's approval), permissions, file and command
//! approvals, worktrees and delivery stay exactly as they were. Queueing grants no permission and turns on no auto-run.
//!
//! What moves the queue (all decided in `reconcile_in`, one department at a time, behind a lock):
//! - a pending entry is CLAIMED (pending -> active, one transaction; a partial unique index allows one active entry per department) only when
//!   the queue is not paused and the department is idle: no planning turn, no unfinished flow, no plan draft or approved plan waiting.
//!   Manual work in the department therefore always goes first and the queue waits for it.
//! - the claimed entry's request is sent to the coordinator with a fixed message id (`queue-<entry>`), so a repeat can never write the chat
//!   message twice. The plan the coordinator drafts is found by its exact request text and linked to the entry.
//! - the entry ends when its flow ends: `done` -> the next one may start (policy `finish`), or only after every criterion has the person's
//!   verdict (policy `review`); a stopped flow or a discarded/replaced plan cancels it. A failed flow keeps the entry active.
//! - EVERY failure pauses the queue (failed or stopped flow, discarded plan, a coordinator turn that ended without a plan, a refused
//!   start, a criterion judged not met) with a reason the person sees. Nothing advances silently: the person resumes.
//!
//! Frozen content. Queueing copies the draft's title, description, criteria and references into the entry (`content_revision`). Editing the
//! draft afterwards does NOT change what the queue will run; the entry shows `changed` and the person chooses to refresh the pending entry
//! (`refresh_in`) or leave it. A running entry always keeps the content it started with.
//!
//! Restart. Everything is in SQLite. After a restart an active entry is reconciled against the plan and flow tables BEFORE anything is sent:
//! a request whose chat message exists is never sent again (the flow, if it started, is the engine's to resume); a claim whose message was
//! never written goes back to pending. The same function runs on a timer, so a missed notification only delays the queue by seconds.
//!
//! Errors carry a stable `queue.*` (or `backlog.*`) code.
use super::{backlog, chat_storage, coordinator, flow_store, plan_store, task_acceptance};
use rusqlite::{Connection, OptionalExtension, params};
use serde::Serialize;
use serde_json::{json, Value};
use std::{io, path::Path, sync::OnceLock};

/// Entries one department's queue may hold waiting.
pub(super) const MAX_PENDING: i64 = 50;
/// Finished entries the queue view lists and the database keeps per department.
const RECENT: i64 = 10;
const KEEP_FINISHED: i64 = 100;
const KEEP_EVENTS: i64 = 200;
/// How long a claim may exist without its chat message before a timer pass gives it back (a restart gives it back at once).
const CLAIM_GRACE_SECS: i64 = 30;
/// How often the timer looks at every queue.
const TICK_SECS: u64 = 4;

fn db_err(e: rusqlite::Error) -> io::Error { io::Error::other(e) }
fn code(c: &str) -> io::Error { io::Error::other(format!("queue.{c}")) }

pub(super) fn ensure(db: &Connection) -> io::Result<()> {
    db.execute_batch("CREATE TABLE IF NOT EXISTS task_queue (
            id TEXT PRIMARY KEY,
            department_id TEXT NOT NULL REFERENCES departments(id) ON DELETE CASCADE,
            backlog_id TEXT NOT NULL REFERENCES backlog_tasks(id) ON DELETE CASCADE,
            state TEXT NOT NULL CHECK(state IN ('pending','active','done','failed','cancelled','removed')),
            position INTEGER NOT NULL DEFAULT 0,
            title TEXT NOT NULL,
            description TEXT NOT NULL DEFAULT '',
            criteria TEXT NOT NULL DEFAULT '[]',
            refs TEXT NOT NULL DEFAULT '[]',
            request TEXT NOT NULL DEFAULT '',
            content_revision INTEGER NOT NULL DEFAULT 1,
            mode TEXT NOT NULL DEFAULT 'simulated' CHECK(mode IN ('simulated','live')),
            language TEXT NOT NULL DEFAULT 'es' CHECK(language IN ('es','en')),
            origin TEXT NOT NULL DEFAULT 'app',
            token_name TEXT,
            enqueue_key TEXT,
            conversation_id TEXT,
            plan_id TEXT,
            flow_id TEXT,
            reason TEXT,
            criteria_applied INTEGER NOT NULL DEFAULT 0,
            started_unix INTEGER,
            created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
            updated_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
            finished_at TEXT
        );
        CREATE UNIQUE INDEX IF NOT EXISTS one_active_entry_per_department ON task_queue(department_id) WHERE state='active';
        CREATE UNIQUE INDEX IF NOT EXISTS one_live_entry_per_draft ON task_queue(backlog_id) WHERE state IN ('pending','active');
        CREATE UNIQUE INDEX IF NOT EXISTS queue_by_enqueue_key ON task_queue(department_id, enqueue_key) WHERE enqueue_key IS NOT NULL;
        CREATE INDEX IF NOT EXISTS queue_by_department ON task_queue(department_id, state, position);
        CREATE TABLE IF NOT EXISTS task_queue_control (
            department_id TEXT PRIMARY KEY REFERENCES departments(id) ON DELETE CASCADE,
            paused INTEGER NOT NULL DEFAULT 0 CHECK(paused IN (0,1)),
            reason TEXT,
            policy TEXT NOT NULL DEFAULT 'finish' CHECK(policy IN ('finish','review')),
            updated_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
        );
        CREATE TABLE IF NOT EXISTS task_queue_events (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            department_id TEXT NOT NULL,
            entry_id TEXT,
            event TEXT NOT NULL,
            detail TEXT NOT NULL DEFAULT '',
            created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
        );
        CREATE INDEX IF NOT EXISTS queue_events_by_department ON task_queue_events(department_id, id);").map_err(db_err)
}

pub(super) fn unix_now() -> i64 { std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0) }

fn event_in(db: &Connection, department: &str, entry: Option<&str>, event: &str, detail: &str) {
    let _ = db.execute("INSERT INTO task_queue_events(department_id, entry_id, event, detail) VALUES(?1,?2,?3,?4)", params![department, entry, event, detail.chars().take(160).collect::<String>()]);
    let _ = db.execute("DELETE FROM task_queue_events WHERE department_id=?1 AND id <= (SELECT COALESCE(MAX(id),0) FROM task_queue_events WHERE department_id=?1) - ?2", params![department, KEEP_EVENTS]);
}

// ---------------------------------------------------------------------------------------------------------------
// Entries

#[derive(Debug, Clone)]
pub(super) struct Entry {
    pub id: String, pub department_id: String, pub backlog_id: String, pub state: String, pub position: i64,
    pub title: String, pub description: String, pub criteria: Vec<String>, pub refs: Vec<String>, pub request: String, pub content_revision: i64,
    pub mode: String, pub language: String, pub origin: String, pub token_name: Option<String>,
    pub conversation_id: Option<String>, pub plan_id: Option<String>, pub flow_id: Option<String>, pub reason: Option<String>,
    pub criteria_applied: bool, pub started_unix: Option<i64>, pub created_at: String, pub updated_at: String, pub finished_at: Option<String>,
}
const COLUMNS: &str = "id, department_id, backlog_id, state, position, title, description, criteria, refs, request, content_revision, mode, language, origin, token_name, conversation_id, plan_id, flow_id, reason, criteria_applied, started_unix, created_at, updated_at, finished_at";
fn list_of(text: String) -> Vec<String> { serde_json::from_str(&text).unwrap_or_default() }
fn entry_row(r: &rusqlite::Row) -> rusqlite::Result<Entry> {
    Ok(Entry { id: r.get(0)?, department_id: r.get(1)?, backlog_id: r.get(2)?, state: r.get(3)?, position: r.get(4)?, title: r.get(5)?, description: r.get(6)?, criteria: list_of(r.get(7)?), refs: list_of(r.get(8)?),
        request: r.get(9)?, content_revision: r.get(10)?, mode: r.get(11)?, language: r.get(12)?, origin: r.get(13)?, token_name: r.get(14)?, conversation_id: r.get(15)?, plan_id: r.get(16)?, flow_id: r.get(17)?,
        reason: r.get(18)?, criteria_applied: r.get::<_, i64>(19)? != 0, started_unix: r.get(20)?, created_at: r.get(21)?, updated_at: r.get(22)?, finished_at: r.get(23)? })
}
pub(super) fn entry_in(db: &Connection, department: &str, id: &str) -> io::Result<Entry> {
    db.query_row(&format!("SELECT {COLUMNS} FROM task_queue WHERE id=?1 AND department_id=?2"), params![id, department], entry_row).optional().map_err(db_err)?.ok_or_else(|| code("notFound"))
}
fn active_in(db: &Connection, department: &str) -> io::Result<Option<Entry>> {
    db.query_row(&format!("SELECT {COLUMNS} FROM task_queue WHERE department_id=?1 AND state='active'"), [department], entry_row).optional().map_err(db_err)
}
fn pending_in(db: &Connection, department: &str) -> io::Result<Vec<Entry>> {
    let mut q = db.prepare(&format!("SELECT {COLUMNS} FROM task_queue WHERE department_id=?1 AND state='pending' ORDER BY position, rowid")).map_err(db_err)?;
    let rows = q.query_map([department], entry_row).map_err(db_err)?;
    rows.collect::<rusqlite::Result<_>>().map_err(db_err)
}
fn renumber_in(db: &Connection, department: &str) -> io::Result<()> {
    for (n, e) in pending_in(db, department)?.iter().enumerate() { db.execute("UPDATE task_queue SET position=?2 WHERE id=?1", params![e.id, n as i64 + 1]).map_err(db_err)?; }
    Ok(())
}
/// The entry a draft has in the queue now (waiting or running), if any.
pub(super) fn live_entry_of_in(db: &Connection, backlog_id: &str) -> io::Result<Option<Entry>> {
    db.query_row(&format!("SELECT {COLUMNS} FROM task_queue WHERE backlog_id=?1 AND state IN ('pending','active')"), [backlog_id], entry_row).optional().map_err(db_err)
}

// ---------------------------------------------------------------------------------------------------------------
// Control (pause, resume, policy)

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub(super) struct Control { pub paused: bool, pub reason: Option<String>, pub policy: String }
pub(super) fn control_in(db: &Connection, department: &str) -> io::Result<Control> {
    let row: Option<(i64, Option<String>, String)> = db.query_row("SELECT paused, reason, policy FROM task_queue_control WHERE department_id=?1", [department], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).optional().map_err(db_err)?;
    Ok(row.map(|(p, reason, policy)| Control { paused: p != 0, reason, policy }).unwrap_or(Control { paused: false, reason: None, policy: "finish".into() }))
}
fn set_control_in(db: &Connection, department: &str, paused: bool, reason: Option<&str>) -> io::Result<()> {
    db.execute("INSERT INTO task_queue_control(department_id, paused, reason) VALUES(?1,?2,?3) ON CONFLICT(department_id) DO UPDATE SET paused=?2, reason=?3, updated_at=CURRENT_TIMESTAMP", params![department, paused as i64, reason]).map_err(db_err)?;
    Ok(())
}
/// Pauses and remembers why. The FIRST reason stays when the queue is already paused, so a second problem does not hide the first.
fn pause_in(db: &Connection, department: &str, reason: &str) -> io::Result<()> {
    let current = control_in(db, department)?;
    if current.paused { return Ok(()); }
    set_control_in(db, department, true, Some(reason))?;
    event_in(db, department, None, "paused", reason);
    Ok(())
}
pub(super) fn pause_by_user_in(db: &Connection, department: &str) -> io::Result<Control> {
    if !control_in(db, department)?.paused { set_control_in(db, department, true, Some("user"))?; event_in(db, department, None, "paused", "user"); }
    control_in(db, department)
}
pub(super) fn resume_in(db: &Connection, department: &str) -> io::Result<Control> {
    if control_in(db, department)?.paused { set_control_in(db, department, false, None)?; event_in(db, department, None, "resumed", ""); }
    control_in(db, department)
}
pub(super) fn set_policy_in(db: &Connection, department: &str, policy: &str) -> io::Result<Control> {
    if !matches!(policy, "finish" | "review") { return Err(code("invalidRequest")); }
    db.execute("INSERT INTO task_queue_control(department_id, policy) VALUES(?1,?2) ON CONFLICT(department_id) DO UPDATE SET policy=?2, updated_at=CURRENT_TIMESTAMP", params![department, policy]).map_err(db_err)?;
    event_in(db, department, None, "policy", policy);
    control_in(db, department)
}

// ---------------------------------------------------------------------------------------------------------------
// Queueing, ordering, taking out

pub(super) struct Enqueue<'a> { pub mode: &'a str, pub language: &'a str, pub key: Option<&'a str>, pub origin: &'a str, pub token_name: Option<&'a str>, pub coordinator_ready: bool }

fn frozen_text(entry_id: &str, d: &backlog::Draft) -> io::Result<String> {
    let text = backlog::compose_request(entry_id, &d.title, &d.description, &d.criteria);
    if text.len() > backlog::MAX_REQUEST_BYTES { return Err(backlog::code("requestTooLong")); }
    Ok(text)
}

/// Sends a draft to the department's queue, at the end. Explicit and idempotent: the same `key` (or a draft that is already waiting or
/// running) returns the entry that exists (`true` = it already existed) and never creates a second one, so two clients, a retry or a double
/// click end with exactly one entry. Enqueueing does not start anything by itself: the queue decides when. "queue.coordinatorOff",
/// "queue.full", "backlog.notFound", "queue.alreadyDone".
pub(super) fn enqueue_in(db: &mut Connection, department: &str, backlog_id: &str, how: &Enqueue) -> io::Result<(Entry, bool)> {
    if !matches!(how.mode, "simulated" | "live") || !matches!(how.language, "es" | "en") { return Err(code("invalidRequest")); }
    let key = match how.key.map(str::trim).filter(|k| !k.is_empty()) {
        Some(k) if k.chars().count() <= 80 && k.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | ':')) => Some(k.to_owned()),
        Some(_) => return Err(code("invalidKey")),
        None => None,
    };
    let tx = db.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate).map_err(db_err)?;
    if let Some(key) = &key {
        let existing: Option<Entry> = tx.query_row(&format!("SELECT {COLUMNS} FROM task_queue WHERE department_id=?1 AND enqueue_key=?2"), params![department, key], entry_row).optional().map_err(db_err)?;
        if let Some(entry) = existing { if entry.backlog_id == backlog_id { tx.commit().map_err(db_err)?; return Ok((entry, true)); } return Err(code("keyInUse")); }
    }
    let draft = backlog::get_in(&tx, department, backlog_id)?;
    if let Some(live) = live_entry_of_in(&tx, backlog_id)? { tx.commit().map_err(db_err)?; return Ok((live, true)); }
    if draft.status == "completed" { return Err(code("alreadyDone")); }
    if !how.coordinator_ready { return Err(code("coordinatorOff")); }
    let pending: i64 = tx.query_row("SELECT COUNT(*) FROM task_queue WHERE department_id=?1 AND state='pending'", [department], |r| r.get(0)).map_err(db_err)?;
    if pending >= MAX_PENDING { return Err(code("full")); }
    let id = uuid::Uuid::new_v4().to_string();
    let request = frozen_text(&id, &draft)?;
    let position: i64 = tx.query_row("SELECT COALESCE(MAX(position),0)+1 FROM task_queue WHERE department_id=?1 AND state='pending'", [department], |r| r.get(0)).map_err(db_err)?;
    tx.execute("INSERT INTO task_queue(id, department_id, backlog_id, state, position, title, description, criteria, refs, request, content_revision, mode, language, origin, token_name, enqueue_key) VALUES(?1,?2,?3,'pending',?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15)",
        params![id, department, backlog_id, position, draft.title, draft.description, serde_json::to_string(&draft.criteria).unwrap_or_else(|_| "[]".into()), serde_json::to_string(&draft.refs).unwrap_or_else(|_| "[]".into()), request, draft.revision, how.mode, how.language, if draft.origin == "mcp" { "mcp" } else { how.origin }, how.token_name.or(draft.token_name.as_deref()), key]).map_err(db_err)?;
    backlog::set_status_in(&tx, backlog_id, "queued")?;
    event_in(&tx, department, Some(&id), "enqueued", how.origin);
    let entry = entry_in(&tx, department, &id)?;
    tx.commit().map_err(db_err)?;
    Ok((entry, false))
}

/// Moves a waiting entry to `to` (0 = first of the waiting ones; clamped). The running entry never moves and nothing jumps ahead of it.
pub(super) fn move_in(db: &mut Connection, department: &str, entry_id: &str, to: usize) -> io::Result<()> {
    let tx = db.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate).map_err(db_err)?;
    let entry = entry_in(&tx, department, entry_id)?;
    if entry.state != "pending" { return Err(code("notPending")); }
    let mut ids: Vec<String> = pending_in(&tx, department)?.into_iter().map(|e| e.id).collect();
    ids.retain(|i| *i != entry.id);
    ids.insert(to.min(ids.len()), entry.id.clone());
    for (n, id) in ids.iter().enumerate() { tx.execute("UPDATE task_queue SET position=?2 WHERE id=?1", params![id, n as i64 + 1]).map_err(db_err)?; }
    event_in(&tx, department, Some(entry_id), "moved", &(to + 1).to_string());
    tx.commit().map_err(db_err)
}

/// Takes a WAITING entry out of the queue; its draft stays and goes back to draft. A second call changes nothing. "queue.notPending" for a
/// running or finished entry (stop its flow instead).
pub(super) fn remove_in(db: &mut Connection, department: &str, entry_id: &str) -> io::Result<Entry> {
    let tx = db.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate).map_err(db_err)?;
    let entry = entry_in(&tx, department, entry_id)?;
    if entry.state == "removed" { tx.commit().map_err(db_err)?; return Ok(entry); }
    if entry.state != "pending" { return Err(code("notPending")); }
    tx.execute("UPDATE task_queue SET state='removed', finished_at=CURRENT_TIMESTAMP, updated_at=CURRENT_TIMESTAMP, position=0 WHERE id=?1 AND state='pending'", [entry_id]).map_err(db_err)?;
    backlog::set_status_in(&tx, &entry.backlog_id, "draft")?;
    renumber_in(&tx, department)?;
    event_in(&tx, department, Some(entry_id), "removed", "");
    let entry = entry_in(&tx, department, entry_id)?;
    tx.commit().map_err(db_err)?;
    Ok(entry)
}

/// Copies the draft's CURRENT content into a waiting entry (the person saw it changed and wants the new version). Never touches a running one.
pub(super) fn refresh_in(db: &mut Connection, department: &str, entry_id: &str) -> io::Result<Entry> {
    let tx = db.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate).map_err(db_err)?;
    let entry = entry_in(&tx, department, entry_id)?;
    if entry.state != "pending" { return Err(code("notPending")); }
    let draft = backlog::get_in(&tx, department, &entry.backlog_id)?;
    let request = frozen_text(&entry.id, &draft)?;
    if draft.origin == "mcp" { tx.execute("UPDATE task_queue SET origin='mcp', token_name=COALESCE(token_name, ?2) WHERE id=?1", params![entry.id, draft.token_name]).map_err(db_err)?; }
    tx.execute("UPDATE task_queue SET title=?2, description=?3, criteria=?4, refs=?5, request=?6, content_revision=?7, updated_at=CURRENT_TIMESTAMP WHERE id=?1 AND state='pending'",
        params![entry.id, draft.title, draft.description, serde_json::to_string(&draft.criteria).unwrap_or_else(|_| "[]".into()), serde_json::to_string(&draft.refs).unwrap_or_else(|_| "[]".into()), request, draft.revision]).map_err(db_err)?;
    event_in(&tx, department, Some(entry_id), "refreshed", &draft.revision.to_string());
    let entry = entry_in(&tx, department, entry_id)?;
    tx.commit().map_err(db_err)?;
    Ok(entry)
}

// ---------------------------------------------------------------------------------------------------------------
// Reconciling (the one place that advances the queue)

/// What the engine knows that SQLite does not: the planning turn runs in memory.
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct Env { pub planning_busy: bool, pub now: i64, pub recovering: bool }

/// What the caller must do after a reconcile.
#[derive(Debug)]
pub(super) enum Next { Nothing, Start(Entry) }

fn finish_in(db: &Connection, department: &str, entry: &Entry, state: &str, reason: Option<&str>) -> io::Result<()> {
    db.execute("UPDATE task_queue SET state=?2, reason=?3, finished_at=CURRENT_TIMESTAMP, updated_at=CURRENT_TIMESTAMP, position=0 WHERE id=?1 AND state='active'", params![entry.id, state, reason]).map_err(db_err)?;
    backlog::set_status_in(db, &entry.backlog_id, if state == "done" { "completed" } else { "draft" })?;
    event_in(db, department, Some(&entry.id), state, reason.unwrap_or_default());
    // Keep the finished history bounded.
    db.execute("DELETE FROM task_queue WHERE department_id=?1 AND state IN ('done','failed','cancelled','removed') AND rowid NOT IN (SELECT rowid FROM task_queue WHERE department_id=?1 AND state IN ('done','failed','cancelled','removed') ORDER BY rowid DESC LIMIT ?2)", params![department, KEEP_FINISHED]).map_err(db_err)?;
    Ok(())
}

/// Criteria of the plan without the person's verdict on their current wording, and criteria judged not met.
fn review_counts_in(db: &Connection, plan: &str) -> io::Result<(i64, i64)> {
    db.query_row("SELECT COALESCE(SUM(r.criterion_id IS NULL),0), COALESCE(SUM(r.verdict='notMet'),0)
        FROM acceptance_criteria c LEFT JOIN acceptance_reviews r ON r.criterion_id=c.id AND r.criterion_version=c.version WHERE c.plan_id=?1", [plan], |r| Ok((r.get(0)?, r.get(1)?))).map_err(db_err)
}

/// Brings the active entry in line with the plan and flow tables, and claims the next waiting entry when the department is free.
/// Safe to call any number of times, at any moment, from any entry point.
pub(super) fn reconcile_in(db: &mut Connection, department: &str, env: &Env) -> io::Result<Next> {
    if let Some(entry) = active_in(db, department)? {
        // 1. The plan the coordinator drafted for this request: linked by the engine, by id, when the planning turn ended (`link_plan_in`).
        let Some(mut plan_id) = entry.plan_id.clone() else {
            // No plan yet. Was the request ever written to the chat?
            let delivered: bool = db.query_row("SELECT EXISTS(SELECT 1 FROM messages WHERE id=?1)", [message_id(&entry.id)], |r| r.get(0)).map_err(db_err)?;
            if env.planning_busy { return Ok(Next::Nothing); }
            if !delivered {
                // Claimed but never sent (a restart in between, or the process died): give it back; nothing reached the coordinator.
                let old = env.recovering || env.now - entry.started_unix.unwrap_or(0) >= CLAIM_GRACE_SECS;
                if old {
                    db.execute("UPDATE task_queue SET state='pending', started_unix=NULL, conversation_id=NULL, updated_at=CURRENT_TIMESTAMP WHERE id=?1 AND state='active'", [&entry.id]).map_err(db_err)?;
                    renumber_front_in(db, department, &entry.id)?;
                    event_in(db, department, Some(&entry.id), "released", "notSent");
                }
                return Ok(Next::Nothing);
            }
            // The request is in the chat and no turn is running: the coordinator answered without a plan (or the turn was lost by a restart).
            let reason = if env.recovering { "interrupted" } else { "noPlan" };
            finish_in(db, department, &entry, "failed", Some(reason))?;
            pause_in(db, department, reason)?;
            return Ok(Next::Nothing);
        };
        let plan: Option<(String, Option<String>)> = db.query_row("SELECT status, flow_id FROM plans WHERE id=?1", [&plan_id], |r| Ok((r.get(0)?, r.get(1)?))).optional().map_err(db_err)?;
        let Some((mut plan_status, mut flow_id)) = plan else {
            finish_in(db, department, &entry, "cancelled", Some("planDiscarded"))?;
            pause_in(db, department, "planDiscarded")?;
            return Ok(Next::Nothing);
        };
        // The person asked the coordinator for changes: its new draft replaced this one. The entry follows the plan that took its place.
        if plan_status == "superseded" {
            let newer: Option<(String, String, Option<String>)> = db.query_row("SELECT id, status, flow_id FROM plans WHERE department_id=?1 AND conversation_id=?2 AND rowid > (SELECT rowid FROM plans WHERE id=?3) AND status IN ('draft','approved','running','done') ORDER BY rowid DESC LIMIT 1",
                params![department, entry.conversation_id, plan_id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).optional().map_err(db_err)?;
            if let Some((id, status, flow)) = newer {
                db.execute("UPDATE task_queue SET plan_id=?2, updated_at=CURRENT_TIMESTAMP WHERE id=?1", params![entry.id, id]).map_err(db_err)?;
                event_in(db, department, Some(&entry.id), "replanned", "");
                plan_id = id; plan_status = status; flow_id = flow;
            }
        }
        match plan_status.as_str() {
            "draft" => {
                // The person's criteria replace the ones the coordinator proposed, once; they can still edit the draft.
                if !entry.criteria_applied && !entry.criteria.is_empty() {
                    let items: Vec<task_acceptance::CriterionEdit> = entry.criteria.iter().map(|text| task_acceptance::CriterionEdit { id: None, text: text.clone() }).collect();
                    if task_acceptance::edit_in(db, &plan_id, &items).is_ok() { db.execute("UPDATE task_queue SET criteria_applied=1 WHERE id=?1", [&entry.id]).map_err(db_err)?; }
                }
                return Ok(Next::Nothing);
            }
            "discarded" | "superseded" => {
                let why = if plan_status == "discarded" { "planDiscarded" } else { "planReplaced" };
                finish_in(db, department, &entry, "cancelled", Some(why))?;
                pause_in(db, department, why)?;
                return Ok(Next::Nothing);
            }
            _ => {}
        }
        let flow_id = flow_id.or(entry.flow_id.clone());
        if let Some(flow) = &flow_id {
            if entry.flow_id.as_deref() != Some(flow) { db.execute("UPDATE task_queue SET flow_id=?2, updated_at=CURRENT_TIMESTAMP WHERE id=?1", params![entry.id, flow]).map_err(db_err)?; event_in(db, department, Some(&entry.id), "started", ""); }
            let status: Option<String> = db.query_row("SELECT status FROM flows WHERE id=?1", [flow], |r| r.get(0)).optional().map_err(db_err)?;
            match status.as_deref() {
                Some("done") => {
                    let policy = control_in(db, department)?.policy;
                    let (open, not_met) = review_counts_in(db, &plan_id)?;
                    if policy == "review" && not_met > 0 { finish_in(db, department, &entry, "failed", Some("criteriaNotMet"))?; pause_in(db, department, "criteriaNotMet")?; }
                    else if policy == "review" && open > 0 { /* waits for the person's verdicts (stage "acceptance") */ }
                    else { finish_in(db, department, &entry, "done", None)?; let root = chat_storage::app_root()?; let _ = backlog::trim_completed_in(db, &root, department); }
                    if active_in(db, department)?.is_some() { return Ok(Next::Nothing); }
                }
                Some("stopped") => { finish_in(db, department, &entry, "cancelled", Some("flowStopped"))?; pause_in(db, department, "flowStopped")?; return Ok(Next::Nothing); }
                Some("failed") => { pause_in(db, department, "flowFailed")?; return Ok(Next::Nothing); }
                Some(_) => return Ok(Next::Nothing),
                None => { finish_in(db, department, &entry, "cancelled", Some("flowGone"))?; pause_in(db, department, "flowGone")?; return Ok(Next::Nothing); }
            }
        } else { return Ok(Next::Nothing); }
    }
    // 2. Claim the next waiting entry.
    if control_in(db, department)?.paused || env.planning_busy || !plan_store::db_idle_in(db, department)? { return Ok(Next::Nothing); }
    let tx = db.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate).map_err(db_err)?;
    if active_in(&tx, department)?.is_some() { return Ok(Next::Nothing); }
    let Some(next) = pending_in(&tx, department)?.into_iter().next() else { return Ok(Next::Nothing) };
    let conversation: Option<String> = tx.query_row("SELECT id FROM conversations WHERE department_id=?1 AND kind='general' AND deleted_at IS NULL ORDER BY created_at, rowid LIMIT 1", [department], |r| r.get(0)).optional().map_err(db_err)?;
    let Some(conversation) = conversation else {
        pause_in(&tx, department, "noChat")?;
        tx.commit().map_err(db_err)?;
        return Ok(Next::Nothing);
    };
    let claimed = tx.execute("UPDATE task_queue SET state='active', position=0, conversation_id=?2, started_unix=?3, reason=NULL, plan_id=NULL, flow_id=NULL, criteria_applied=0, updated_at=CURRENT_TIMESTAMP WHERE id=?1 AND state='pending'", params![next.id, conversation, env.now]);
    match claimed {
        Ok(1) => {}
        Ok(_) => return Ok(Next::Nothing),
        // The partial unique index: another caller claimed first.
        Err(rusqlite::Error::SqliteFailure(e, _)) if e.code == rusqlite::ErrorCode::ConstraintViolation => return Ok(Next::Nothing),
        Err(e) => return Err(db_err(e)),
    }
    renumber_in(&tx, department)?;
    event_in(&tx, department, Some(&next.id), "claimed", "");
    let entry = entry_in(&tx, department, &next.id)?;
    tx.commit().map_err(db_err)?;
    Ok(Next::Start(entry))
}
/// The planning turn of a claimed entry left this draft: the entry follows it from now on. Only the first link counts.
pub(super) fn link_plan_in(db: &Connection, entry: &str, plan: &str) -> io::Result<()> {
    let department: Option<String> = db.query_row("SELECT department_id FROM task_queue WHERE id=?1 AND state='active' AND plan_id IS NULL", [entry], |r| r.get(0)).optional().map_err(db_err)?;
    if let Some(department) = department {
        db.execute("UPDATE task_queue SET plan_id=?2, updated_at=CURRENT_TIMESTAMP WHERE id=?1 AND plan_id IS NULL", params![entry, plan]).map_err(db_err)?;
        event_in(db, &department, Some(entry), "planned", "");
    }
    Ok(())
}
/// A released claim keeps its turn: it goes back to the front of the waiting ones.
fn renumber_front_in(db: &Connection, department: &str, entry: &str) -> io::Result<()> {
    db.execute("UPDATE task_queue SET position=0 WHERE id=?1", [entry]).map_err(db_err)?;
    renumber_in(db, department)
}
pub(super) fn message_id(entry: &str) -> String { format!("queue-{entry}") }

/// The start of the claimed entry did not happen. A transient refusal (the coordinator was busy a moment) gives the claim back and the next
/// pass tries again; anything else gives it back too but PAUSES the queue with the reason, so it does not retry in a loop.
pub(super) fn release_in(db: &Connection, entry: &Entry, reason: &str, pause: bool) -> io::Result<()> {
    let delivered: bool = db.query_row("SELECT EXISTS(SELECT 1 FROM messages WHERE id=?1)", [message_id(&entry.id)], |r| r.get(0)).map_err(db_err)?;
    if delivered { return Ok(()); }
    db.execute("UPDATE task_queue SET state='pending', started_unix=NULL, conversation_id=NULL, updated_at=CURRENT_TIMESTAMP WHERE id=?1 AND state='active'", [&entry.id]).map_err(db_err)?;
    renumber_front_in(db, &entry.department_id, &entry.id)?;
    event_in(db, &entry.department_id, Some(&entry.id), "released", reason);
    if pause { pause_in(db, &entry.department_id, reason)?; }
    Ok(())
}

// ---------------------------------------------------------------------------------------------------------------
// The view

/// What the entry is doing now, for the screen. Derived (never stored): "waiting", "planning", "planDraft", "running", "approval",
/// "needsYou" (a failed flow), "acceptance" (finished, waiting for the person's verdicts), or the final state.
fn stage_of(db: &Connection, entry: &Entry, waiting_approval: bool, env: &Env) -> io::Result<&'static str> {
    Ok(match entry.state.as_str() {
        "pending" => "waiting",
        "active" => {
            let Some(plan) = &entry.plan_id else { return Ok("planning") };
            let plan_status: Option<String> = db.query_row("SELECT status FROM plans WHERE id=?1", [plan], |r| r.get(0)).optional().map_err(db_err)?;
            match plan_status.as_deref() {
                Some("draft") => "planDraft",
                Some("approved") => "running",
                _ => {
                    let flow = entry.flow_id.as_deref().map(|f| db.query_row("SELECT status FROM flows WHERE id=?1", [f], |r| r.get::<_, String>(0)).optional().map_err(db_err)).transpose()?.flatten();
                    match flow.as_deref() {
                        Some("failed") => "needsYou",
                        Some("done") => "acceptance",
                        Some("interrupted") => "interrupted",
                        _ if waiting_approval => "approval",
                        _ => { let _ = env; "running" }
                    }
                }
            }
        }
        "done" => "done", "failed" => "failed", "cancelled" => "cancelled", _ => "removed",
    })
}

fn entry_view(db: &Connection, entry: &Entry, waiting_approval: bool, env: &Env) -> io::Result<Value> {
    let current: Option<i64> = db.query_row("SELECT revision FROM backlog_tasks WHERE id=?1", [&entry.backlog_id], |r| r.get(0)).optional().map_err(db_err)?;
    let changed = matches!(entry.state.as_str(), "pending" | "active") && current.is_some_and(|c| c != entry.content_revision);
    let task_id = entry.plan_id.clone().or(entry.flow_id.clone());
    Ok(json!({"id": entry.id, "backlogId": entry.backlog_id, "state": entry.state, "stage": stage_of(db, entry, waiting_approval, env)?, "position": entry.position, "title": entry.title,
        "criteriaCount": entry.criteria.len(), "mode": entry.mode, "language": entry.language, "origin": entry.origin, "tokenName": entry.token_name,
        "contentRevision": entry.content_revision, "currentRevision": current, "changed": changed, "reason": entry.reason, "taskId": task_id, "planId": entry.plan_id, "flowId": entry.flow_id,
        "createdAt": entry.created_at, "updatedAt": entry.updated_at, "finishedAt": entry.finished_at}))
}

/// The queue of one department: its control, the running entry, the waiting ones in order, the latest finished ones and the latest transitions.
pub(super) fn view_in(db: &Connection, department: &str, waiting_approval: bool, env: &Env) -> io::Result<Value> {
    let control = control_in(db, department)?;
    let active = active_in(db, department)?.map(|e| entry_view(db, &e, waiting_approval, env)).transpose()?;
    let pending: Vec<Value> = pending_in(db, department)?.iter().map(|e| entry_view(db, e, false, env)).collect::<io::Result<_>>()?;
    let recent: Vec<Value> = {
        let mut q = db.prepare(&format!("SELECT {COLUMNS} FROM task_queue WHERE department_id=?1 AND state IN ('done','failed','cancelled','removed') ORDER BY rowid DESC LIMIT ?2")).map_err(db_err)?;
        let rows: Vec<Entry> = q.query_map(params![department, RECENT], entry_row).map_err(db_err)?.collect::<rusqlite::Result<_>>().map_err(db_err)?;
        rows.iter().map(|e| entry_view(db, e, false, env)).collect::<io::Result<_>>()?
    };
    let events: Vec<Value> = {
        let mut q = db.prepare("SELECT entry_id, event, detail, created_at FROM task_queue_events WHERE department_id=?1 ORDER BY id DESC LIMIT 15").map_err(db_err)?;
        let rows = q.query_map([department], |r| Ok(json!({"entryId": r.get::<_, Option<String>>(0)?, "event": r.get::<_, String>(1)?, "detail": r.get::<_, String>(2)?, "at": r.get::<_, String>(3)?}))).map_err(db_err)?;
        rows.collect::<rusqlite::Result<_>>().map_err(db_err)?
    };
    Ok(json!({"departmentId": department, "paused": control.paused, "pauseReason": control.reason, "policy": control.policy, "running": active, "pending": pending, "recent": recent, "events": events,
        "counts": {"pending": pending.len(), "running": active.is_some() as i64}, "planning": env.planning_busy}))
}

/// The queue entry of a draft, for the draft's own view.
pub(super) fn link_of_in(db: &Connection, draft: &backlog::Draft, env: &Env) -> io::Result<Value> {
    match live_entry_of_in(db, &draft.id)? {
        Some(e) => entry_view(db, &e, false, env),
        None => Ok(Value::Null),
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Engine entry points (async): the timer, the kicks and the actions

fn advance_lock() -> &'static tokio::sync::Mutex<()> { static L: OnceLock<tokio::sync::Mutex<()>> = OnceLock::new(); L.get_or_init(Default::default) }

async fn blocking<T: Send + 'static>(f: impl FnOnce() -> io::Result<T> + Send + 'static) -> io::Result<T> { tokio::task::spawn_blocking(f).await.map_err(io::Error::other)? }

/// Looks at one department's queue and, when it is free, hands the next entry to the coordinator. One at a time across the app.
pub(super) async fn advance(department: &str, recovering: bool) {
    let _guard = advance_lock().lock().await;
    let (d, busy) = (department.to_owned(), coordinator::planning_busy(department));
    let next = blocking(move || { let mut db = flow_store::db()?; reconcile_in(&mut db, &d, &Env { planning_busy: busy, now: unix_now(), recovering }) }).await;
    let entry = match next {
        Ok(Next::Start(entry)) => entry,
        Ok(Next::Nothing) => return,
        Err(e) => { eprintln!("[sheansuke] La cola de {department} no pudo avanzar: {e}"); return; }
    };
    let body = json!({"departmentId": entry.department_id, "conversationId": entry.conversation_id, "text": entry.request, "references": entry.refs, "mode": entry.mode, "language": entry.language,
        "origin": if entry.origin == "app" { "user" } else { "inbound" }});
    // An entry an outside tool queued never auto-approves its plan: the person still presses Approve (see Turn::hold_plan).
    let started = coordinator::start_queued(body, message_id(&entry.id), entry.id.clone(), entry.origin != "app").await;
    if let Err((_, message)) = started {
        let code = message.split(':').next().unwrap_or_default().to_owned();
        let transient = matches!(code.as_str(), "plan.busy");
        let e = entry.clone();
        let reason = if transient { "busy".to_owned() } else { code.replace('.', "_") };
        let _ = blocking(move || release_in(&flow_store::db()?, &e, &reason, !transient)).await;
    }
}

/// Something that may free or change a queue happened (a flow ended, a turn ended, an action was taken): look again soon.
pub(super) fn kick(department: &str) {
    let Ok(handle) = tokio::runtime::Handle::try_current() else { return };
    let department = department.to_owned();
    handle.spawn(async move { advance(&department, false).await; });
}

/// Once at startup, before the timer: claims that never reached the chat go back, requests whose turn the closing lost are reported.
pub(super) async fn recover() {
    let departments = blocking(|| { let db = flow_store::db()?; departments_with_work_in(&db) }).await.unwrap_or_default();
    for department in departments { advance(&department, true).await; }
}
fn departments_with_work_in(db: &Connection) -> io::Result<Vec<String>> {
    let mut q = db.prepare("SELECT DISTINCT department_id FROM task_queue WHERE state IN ('pending','active')").map_err(db_err)?;
    let rows = q.query_map([], |r| r.get(0)).map_err(db_err)?;
    rows.collect::<rusqlite::Result<_>>().map_err(db_err)
}

/// The timer: every few seconds each department that has work is reconciled. It is what notices an approved plan, a finished flow or a failed
/// one, so no notification has to be perfect.
pub(super) async fn run() {
    recover().await;
    loop {
        tokio::time::sleep(std::time::Duration::from_secs(TICK_SECS)).await;
        let departments = blocking(|| { let db = flow_store::db()?; departments_with_work_in(&db) }).await.unwrap_or_default();
        for department in departments { advance(&department, false).await; }
    }
}

fn env_now(department: &str) -> Env { Env { planning_busy: coordinator::planning_busy(department), now: unix_now(), recovering: false } }
fn fail(e: io::Error) -> (axum::http::StatusCode, String) {
    let text = e.to_string();
    let known = text.starts_with("queue.") || text.starts_with("backlog.") || text.starts_with("artifact.") || text.starts_with("refs.") || text.starts_with("plan.");
    let status = match text.as_str() {
        "backlog.notFound" | "queue.notFound" => axum::http::StatusCode::NOT_FOUND,
        "backlog.stale" | "backlog.queued" | "queue.notPending" | "queue.keyInUse" | "queue.alreadyDone" => axum::http::StatusCode::CONFLICT,
        _ if known => axum::http::StatusCode::BAD_REQUEST,
        _ => axum::http::StatusCode::INTERNAL_SERVER_ERROR,
    };
    (status, if known { text } else { "queue.disk".to_owned() })
}
fn str_of<'a>(body: &'a Value, key: &str) -> io::Result<&'a str> { body.get(key).and_then(Value::as_str).ok_or_else(|| code("invalidRequest")) }
fn strings_of(body: &Value, key: &str) -> io::Result<Vec<String>> {
    match body.get(key) { None | Some(Value::Null) => Ok(vec![]), Some(v) => serde_json::from_value(v.clone()).map_err(|_| code("invalidRequest")) }
}
/// The department has a coordinator agent and planning is on: the same condition the Inbox needs before it accepts anything.
fn coordinator_ready_in(db: &Connection, department: &str) -> bool {
    let has: bool = db.query_row("SELECT EXISTS(SELECT 1 FROM agents WHERE department_id=?1 AND is_coordinator=1 AND enabled=1)", [department], |r| r.get(0)).unwrap_or(false);
    has && plan_store::coordinator_enabled_in(db, department).unwrap_or(false)
}

/// The department path references of a draft are checked against the department's folders where they are saved (never trusted later).
pub(super) fn check_refs(department: &str, refs: &[String]) -> io::Result<()> {
    let refs = backlog::clean_refs(refs)?;
    if refs.is_empty() { return Ok(()); }
    let roots = super::chat_refs::department_roots(department).map_err(|_| io::Error::other("refs.departmentNotFound"))?;
    super::chat_refs::attach(&roots, &refs).map_err(|c| io::Error::other(c.to_string()))?;
    // The chat leaves a reference that does not resolve as plain text; a draft is stricter: every reference must be a real file or folder inside
    // the department's own roots (`resolve` never leaves them), so a path of someone else's choosing cannot be kept in a draft.
    if refs.iter().any(|r| !matches!(super::chat_refs::resolve(&roots, r).status, super::chat_refs::Status::File | super::chat_refs::Status::Dir)) { return Err(io::Error::other("refs.invalid")); }
    Ok(())
}

/// The flow actions of the backlog and the queue (both transports reach them through `flow_action`). Every one answers with the data its
/// screen needs; none of them starts a model by itself: only the queue, when the department is free, hands a queued entry to the coordinator.
/// - "backlogList" {departmentId, status?, offset?, limit?}, "backlogGet" {departmentId, id}, "backlogCounts" {departmentId}
/// - "backlogSave" {departmentId, id?, title, description, criteria, refs, expected?, clientRef?}, "backlogDelete" {departmentId, id}
/// - "backlogImageAdd" {departmentId, id, name, data (base64)}, "backlogImageRemove" {…, imageId}, "backlogImageContent" {…, imageId, variant}
/// - "queueState" {departmentId}, "queueEnqueue" {departmentId, backlogId, mode, language, key?}, "queueMove" {departmentId, entryId, to}
///   "queueRemove", "queueRefresh" {departmentId, entryId}, "queuePause", "queueResume", "queuePolicy" {departmentId, policy}
pub(super) async fn action(action: &str, body: Value) -> Result<Value, (axum::http::StatusCode, String)> {
    let action = action.to_owned();
    let department = str_of(&body, "departmentId").map_err(fail)?.to_owned();
    let result = run_action(&action, &department, body).await.map_err(fail)?;
    if matches!(action.as_str(), "queueEnqueue" | "queueRemove" | "queueResume" | "queueRefresh" | "queueMove" | "queuePolicy") { kick(&department); }
    Ok(result)
}

async fn run_action(action: &str, department: &str, body: Value) -> io::Result<Value> {
    let d = department.to_owned();
    let env = env_now(department);
    let waiting = !super::orchestration::waiting_approvals(department).is_empty();
    match action {
        "backlogCounts" => blocking(move || { let db = flow_store::db()?; let drafts = backlog::counts_in(&db, &d)?; let queue = view_in(&db, &d, false, &env)?; Ok(json!({"backlog": drafts, "queue": queue["counts"], "paused": queue["paused"]})) }).await,
        "backlogList" => {
            let status = body.get("status").and_then(Value::as_str).unwrap_or_default().to_owned();
            let offset = body.get("offset").and_then(Value::as_u64).unwrap_or(0) as usize;
            let limit = body.get("limit").and_then(Value::as_u64).unwrap_or(50) as usize;
            blocking(move || {
                let db = flow_store::db()?;
                let (items, total) = backlog::list_in(&db, &d, &status, None, offset, limit)?;
                let views: Vec<Value> = items.iter().map(|i| Ok(draft_view(&db, i, &env)?)).collect::<io::Result<_>>()?;
                Ok(json!({"items": views, "total": total, "counts": backlog::counts_in(&db, &d)?, "hasMore": (offset + views.len()) as i64 > 0 && ((offset + views.len()) as i64) < total}))
            }).await
        }
        "backlogGet" => { let id = str_of(&body, "id")?.to_owned(); blocking(move || { let db = flow_store::db()?; let draft = backlog::get_in(&db, &d, &id)?; draft_view(&db, &draft, &env) }).await }
        "backlogSave" => {
            let title = str_of(&body, "title")?.to_owned();
            let description = body.get("description").and_then(Value::as_str).unwrap_or_default().to_owned();
            let criteria = strings_of(&body, "criteria")?;
            let refs = strings_of(&body, "refs")?;
            let id = body.get("id").and_then(Value::as_str).map(str::to_owned);
            let expected = body.get("expected").and_then(Value::as_i64);
            let key = body.get("clientRef").and_then(Value::as_str).map(str::to_owned);
            let (d2, r2) = (d.clone(), refs.clone());
            blocking(move || check_refs(&d2, &r2)).await?;
            blocking(move || {
                let mut db = flow_store::db()?;
                let fields = backlog::Fields { title: &title, description: &description, criteria: &criteria, refs: &refs };
                let (draft, duplicate) = match &id {
                    Some(id) => (backlog::update_in(&mut db, &d, id, &fields, expected)?, false),
                    None => backlog::create_in(&mut db, &d, &backlog::Author::app(), &fields, key.as_deref())?,
                };
                let mut view = draft_view(&db, &draft, &env)?;
                view["duplicate"] = json!(duplicate);
                Ok(view)
            }).await
        }
        "backlogDelete" => { let id = str_of(&body, "id")?.to_owned(); blocking(move || { let mut db = flow_store::db()?; backlog::delete_in(&mut db, &chat_storage::app_root()?, &d, &id)?; Ok(json!({"deleted": true})) }).await }
        "backlogImageAdd" => {
            let id = str_of(&body, "id")?.to_owned();
            let name = body.get("name").and_then(Value::as_str).unwrap_or_default().to_owned();
            let bytes = super::task_artifacts::decode(str_of(&body, "data")?)?;
            blocking(move || { let mut db = flow_store::db()?; backlog::add_image_in(&mut db, &chat_storage::app_root()?, &d, &id, &name, &bytes)?; let draft = backlog::get_in(&db, &d, &id)?; draft_view(&db, &draft, &env) }).await
        }
        "backlogImageRemove" => { let (id, image) = (str_of(&body, "id")?.to_owned(), str_of(&body, "imageId")?.to_owned()); blocking(move || { let mut db = flow_store::db()?; backlog::remove_image_in(&mut db, &chat_storage::app_root()?, &d, &id, &image)?; let draft = backlog::get_in(&db, &d, &id)?; draft_view(&db, &draft, &env) }).await }
        "backlogImageContent" => {
            let (id, image) = (str_of(&body, "id")?.to_owned(), str_of(&body, "imageId")?.to_owned());
            let thumb = body.get("variant").and_then(Value::as_str) != Some("full");
            blocking(move || backlog::image_content_in(&flow_store::db()?, &chat_storage::app_root()?, &d, &id, &image, thumb)).await
        }
        "queueState" => blocking(move || view_in(&flow_store::db()?, &d, waiting, &env)).await,
        "queueEnqueue" => {
            let backlog_id = str_of(&body, "backlogId")?.to_owned();
            let (mode, language) = (str_of(&body, "mode")?.to_owned(), body.get("language").and_then(Value::as_str).unwrap_or("es").to_owned());
            let key = body.get("key").and_then(Value::as_str).map(str::to_owned);
            blocking(move || {
                let mut db = flow_store::db()?;
                let ready = coordinator_ready_in(&db, &d);
                let (entry, duplicate) = enqueue_in(&mut db, &d, &backlog_id, &Enqueue { mode: &mode, language: &language, key: key.as_deref(), origin: "app", token_name: None, coordinator_ready: ready })?;
                let mut view = entry_view(&db, &entry, false, &env)?;
                view["duplicate"] = json!(duplicate);
                Ok(view)
            }).await
        }
        "queueMove" => { let (entry, to) = (str_of(&body, "entryId")?.to_owned(), body.get("to").and_then(Value::as_u64).ok_or_else(|| code("invalidRequest"))? as usize); blocking(move || { let mut db = flow_store::db()?; move_in(&mut db, &d, &entry, to)?; view_in(&db, &d, false, &env) }).await }
        "queueRemove" => { let entry = str_of(&body, "entryId")?.to_owned(); blocking(move || { let mut db = flow_store::db()?; remove_in(&mut db, &d, &entry)?; view_in(&db, &d, false, &env) }).await }
        "queueRefresh" => { let entry = str_of(&body, "entryId")?.to_owned(); blocking(move || { let mut db = flow_store::db()?; refresh_in(&mut db, &d, &entry)?; view_in(&db, &d, false, &env) }).await }
        "queuePause" => blocking(move || { let db = flow_store::db()?; pause_by_user_in(&db, &d)?; view_in(&db, &d, false, &env) }).await,
        "queueResume" => blocking(move || { let db = flow_store::db()?; resume_in(&db, &d)?; view_in(&db, &d, false, &env) }).await,
        "queuePolicy" => { let policy = str_of(&body, "policy")?.to_owned(); blocking(move || { let db = flow_store::db()?; set_policy_in(&db, &d, &policy)?; view_in(&db, &d, false, &env) }).await }
        _ => Err(code("unknownAction")),
    }
}

/// A draft as the screens and MCP read it: its content, its image metadata, and the queue entry it has (with whether the draft changed since).
pub(super) fn draft_view(db: &Connection, draft: &backlog::Draft, env: &Env) -> io::Result<Value> {
    let mut view = serde_json::to_value(draft).map_err(io::Error::other)?;
    view["queue"] = link_of_in(db, draft, env)?;
    Ok(view)
}

/// The same action layer for an MCP caller: the department is already resolved from the token, which decides what it may do.
pub(super) fn mcp_enqueue_in(db: &mut Connection, department: &str, backlog_id: &str, key: &str, mode: &str, language: &str, token: &str) -> io::Result<(Entry, bool)> {
    let ready = coordinator_ready_in(db, department);
    enqueue_in(db, department, backlog_id, &Enqueue { mode, language, key: Some(key), origin: "mcp", token_name: Some(token), coordinator_ready: ready })
}
pub(super) fn mcp_status_in(db: &Connection, department: &str) -> io::Result<Value> { view_in(db, department, false, &env_now(department)) }
pub(super) fn app_root_for_mcp() -> io::Result<std::path::PathBuf> { chat_storage::app_root() }
#[allow(dead_code)]
fn _unused(_: &Path) {}

#[cfg(test)]
mod tests {
    use super::*;
    use super::backlog::{Author, Fields};

    fn database() -> Connection {
        let db = Connection::open_in_memory().unwrap();
        db.execute_batch("PRAGMA foreign_keys=ON;
            CREATE TABLE departments(id TEXT PRIMARY KEY, name TEXT); INSERT INTO departments VALUES('d1','One'),('d2','Two');
            CREATE TABLE conversations(id TEXT PRIMARY KEY, department_id TEXT, kind TEXT, deleted_at TEXT, created_at TEXT DEFAULT CURRENT_TIMESTAMP);
            INSERT INTO conversations(id, department_id, kind) VALUES('c1','d1','general'),('c2','d2','general');
            CREATE TABLE messages(id TEXT PRIMARY KEY, conversation_id TEXT, body TEXT);
            CREATE TABLE plans(id TEXT PRIMARY KEY, department_id TEXT, conversation_id TEXT, status TEXT, request TEXT, flow_id TEXT, created_at TEXT DEFAULT CURRENT_TIMESTAMP);
            CREATE TABLE flows(id TEXT PRIMARY KEY, department_id TEXT, status TEXT, plan_id TEXT);").unwrap();
        backlog::ensure(&db).unwrap();
        task_acceptance::ensure(&db).unwrap();
        db
    }
    fn draft(db: &mut Connection, department: &str, title: &str, criteria: &[&str]) -> backlog::Draft {
        let criteria: Vec<String> = criteria.iter().map(|c| (*c).to_owned()).collect();
        backlog::create_in(db, department, &Author::app(), &Fields { title, description: "details", criteria: &criteria, refs: &[] }, None).unwrap().0
    }
    fn how() -> Enqueue<'static> { Enqueue { mode: "simulated", language: "en", key: None, origin: "app", token_name: None, coordinator_ready: true } }
    fn idle(now: i64) -> Env { Env { planning_busy: false, now, recovering: false } }
    fn err<T>(r: io::Result<T>) -> String { r.err().map(|e| e.to_string()).unwrap_or_default() }
    fn state_of(db: &Connection, id: &str) -> String { db.query_row("SELECT state FROM task_queue WHERE id=?1", [id], |r| r.get(0)).unwrap() }
    fn started(next: Next) -> Entry { match next { Next::Start(e) => e, Next::Nothing => panic!("expected the queue to start an entry") } }
    /// The coordinator part, simulated: the chat message is written and the plan is drafted for the entry's exact request.
    fn drafted(db: &Connection, entry: &Entry, plan: &str) {
        db.execute("INSERT INTO messages(id, conversation_id, body) VALUES(?1,?2,?3)", params![message_id(&entry.id), entry.conversation_id, entry.request]).unwrap();
        db.execute("INSERT INTO plans(id, department_id, conversation_id, status, request) VALUES(?1,?2,?3,'draft',?4)", params![plan, entry.department_id, entry.conversation_id, "the model may reword the request"]).unwrap();
        link_plan_in(db, &entry.id, plan).unwrap();
    }
    fn approve(db: &Connection, plan: &str, flow: &str) {
        db.execute("INSERT INTO flows(id, department_id, status, plan_id) SELECT ?2, department_id, 'running', id FROM plans WHERE id=?1", params![plan, flow]).unwrap();
        db.execute("UPDATE plans SET status='running', flow_id=?2 WHERE id=?1", params![plan, flow]).unwrap();
    }
    fn end_flow(db: &Connection, flow: &str, status: &str) { db.execute("UPDATE flows SET status=?2 WHERE id=?1", params![flow, status]).unwrap(); if status == "done" { db.execute("UPDATE plans SET status='done' WHERE flow_id=?1", [flow]).unwrap(); } }

    #[test]
    fn saving_a_draft_never_reaches_the_queue_and_queueing_makes_exactly_one_entry() {
        let mut db = database();
        let a = draft(&mut db, "d1", "Add spawning", &["works"]);
        assert_eq!(db.query_row::<i64, _, _>("SELECT COUNT(*) FROM task_queue", [], |r| r.get(0)).unwrap(), 0);
        assert!(matches!(reconcile_in(&mut db, "d1", &idle(100)).unwrap(), Next::Nothing), "a draft is not work");
        let (entry, duplicate) = enqueue_in(&mut db, "d1", &a.id, &how()).unwrap();
        assert!(!duplicate);
        assert_eq!((entry.state.as_str(), entry.position), ("pending", 1));
        assert!(entry.request.starts_with("[queue ") && entry.request.contains("Acceptance criteria:\n1. works"));
        assert_eq!(backlog::get_in(&db, "d1", &a.id).unwrap().status, "queued");
        // A second click, a second client, a retry: the same entry comes back.
        let (again, duplicate) = enqueue_in(&mut db, "d1", &a.id, &how()).unwrap();
        assert!(duplicate && again.id == entry.id);
        assert_eq!(db.query_row::<i64, _, _>("SELECT COUNT(*) FROM task_queue", [], |r| r.get(0)).unwrap(), 1);
    }

    #[test]
    fn outside_authored_content_keeps_its_origin_when_the_person_queues_it() {
        let mut db = database();
        let d = draft(&mut db, "d1", "Edited by a tool", &[]);
        backlog::mark_outside_edit_in(&db, &d.id, "codex").unwrap();
        let (entry, _) = enqueue_in(&mut db, "d1", &d.id, &how()).unwrap();
        assert_eq!((entry.origin.as_str(), entry.token_name.as_deref()), ("mcp", Some("codex")), "queued by the person, but the text is a tool's: no auto-approval");
        let own = draft(&mut db, "d1", "Mine", &[]);
        assert_eq!(enqueue_in(&mut db, "d1", &own.id, &how()).unwrap().0.origin, "app");
    }

    #[test]
    fn the_same_key_returns_the_original_entry_and_a_key_cannot_move_to_another_draft() {
        let mut db = database();
        let (a, b) = (draft(&mut db, "d1", "A", &[]), draft(&mut db, "d1", "B", &[]));
        let keyed = Enqueue { key: Some("req-7"), ..how() };
        let (first, _) = enqueue_in(&mut db, "d1", &a.id, &keyed).unwrap();
        let (again, duplicate) = enqueue_in(&mut db, "d1", &a.id, &keyed).unwrap();
        assert!(duplicate && again.id == first.id);
        assert_eq!(err(enqueue_in(&mut db, "d1", &b.id, &keyed)), "queue.keyInUse");
        // Even after the entry was taken out, the key still answers with the original operation.
        remove_in(&mut db, "d1", &first.id).unwrap();
        assert!(enqueue_in(&mut db, "d1", &a.id, &keyed).unwrap().1);
    }

    #[test]
    fn enqueueing_needs_a_ready_coordinator_a_draft_of_this_department_and_room() {
        let mut db = database();
        let a = draft(&mut db, "d1", "A", &[]);
        assert_eq!(err(enqueue_in(&mut db, "d1", &a.id, &Enqueue { coordinator_ready: false, ..how() })), "queue.coordinatorOff");
        assert_eq!(err(enqueue_in(&mut db, "d2", &a.id, &how())), "backlog.notFound", "another department cannot queue this draft");
        assert_eq!(err(enqueue_in(&mut db, "d1", &a.id, &Enqueue { mode: "turbo", ..how() })), "queue.invalidRequest");
        for n in 0..MAX_PENDING { let d = draft(&mut db, "d1", &format!("T{n}"), &[]); enqueue_in(&mut db, "d1", &d.id, &how()).unwrap(); }
        assert_eq!(err(enqueue_in(&mut db, "d1", &a.id, &how())), "queue.full");
    }

    #[test]
    fn entries_run_one_at_a_time_in_order_and_only_after_the_previous_one_succeeds() {
        let mut db = database();
        let ids: Vec<_> = ["First", "Second", "Third"].iter().map(|t| { let d = draft(&mut db, "d1", t, &[]); enqueue_in(&mut db, "d1", &d.id, &how()).unwrap().0 }).collect();
        let first = started(reconcile_in(&mut db, "d1", &idle(100)).unwrap());
        assert_eq!(first.id, ids[0].id);
        // While it is claimed, running or waiting for approval, nothing else starts.
        assert!(matches!(reconcile_in(&mut db, "d1", &idle(101)).unwrap(), Next::Nothing));
        drafted(&db, &first, "p1");
        assert!(matches!(reconcile_in(&mut db, "d1", &idle(102)).unwrap(), Next::Nothing), "waiting for the person to approve the plan");
        // The plan draft itself blocks every start in the department, queued or not.
        assert_eq!(state_of(&db, &first.id), "active");
        approve(&db, "p1", "f1");
        assert!(matches!(reconcile_in(&mut db, "d1", &idle(103)).unwrap(), Next::Nothing), "its flow is running");
        end_flow(&db, "f1", "done");
        let second = started(reconcile_in(&mut db, "d1", &idle(104)).unwrap());
        assert_eq!((state_of(&db, &first.id).as_str(), second.id.as_str()), ("done", ids[1].id.as_str()));
        assert_eq!(backlog::get_in(&db, "d1", &first.backlog_id).unwrap().status, "completed");
        // Queues are per department: d2 is untouched.
        assert!(matches!(reconcile_in(&mut db, "d2", &idle(105)).unwrap(), Next::Nothing));
    }

    #[test]
    fn at_most_one_entry_is_claimed_even_when_two_callers_race() {
        let mut db = database();
        for t in ["A", "B"] { let d = draft(&mut db, "d1", t, &[]); enqueue_in(&mut db, "d1", &d.id, &how()).unwrap(); }
        let first = started(reconcile_in(&mut db, "d1", &idle(1)).unwrap());
        // A second pass (another timer, another window) sees the department busy and the index forbids a second active entry.
        assert!(matches!(reconcile_in(&mut db, "d1", &idle(1)).unwrap(), Next::Nothing));
        let second = db.query_row::<i64, _, _>("SELECT COUNT(*) FROM task_queue WHERE state='active'", [], |r| r.get(0)).unwrap();
        assert_eq!(second, 1);
        let forced = db.execute("UPDATE task_queue SET state='active' WHERE state='pending'", []);
        assert!(forced.is_err(), "the database itself refuses a second active entry");
        assert_eq!(state_of(&db, &first.id), "active");
    }

    #[test]
    fn manual_work_in_the_department_goes_first_and_the_queue_waits() {
        let mut db = database();
        let d = draft(&mut db, "d1", "Queued", &[]);
        let (entry, _) = enqueue_in(&mut db, "d1", &d.id, &how()).unwrap();
        // A plan the person asked for by hand is waiting for approval.
        db.execute("INSERT INTO plans(id, department_id, conversation_id, status, request) VALUES('manual','d1','c1','draft','by hand')", []).unwrap();
        assert!(matches!(reconcile_in(&mut db, "d1", &idle(1)).unwrap(), Next::Nothing));
        assert_eq!(state_of(&db, &entry.id), "pending");
        db.execute("UPDATE plans SET status='discarded' WHERE id='manual'", []).unwrap();
        // A manual flow still running blocks too.
        db.execute("INSERT INTO flows(id, department_id, status) VALUES('mf','d1','running')", []).unwrap();
        assert!(matches!(reconcile_in(&mut db, "d1", &idle(2)).unwrap(), Next::Nothing));
        db.execute("UPDATE flows SET status='done' WHERE id='mf'", []).unwrap();
        // A planning turn in memory blocks as well.
        assert!(matches!(reconcile_in(&mut db, "d1", &Env { planning_busy: true, ..idle(3) }).unwrap(), Next::Nothing));
        assert_eq!(started(reconcile_in(&mut db, "d1", &idle(4)).unwrap()).id, entry.id);
    }

    #[test]
    fn a_failed_stopped_or_discarded_task_pauses_the_queue_and_nothing_advances_until_the_person_resumes() {
        let mut db = database();
        let ids: Vec<_> = ["One", "Two", "Three"].iter().map(|t| { let d = draft(&mut db, "d1", t, &[]); enqueue_in(&mut db, "d1", &d.id, &how()).unwrap().0 }).collect();
        // A failed flow: the entry stays active (the person may retry), the queue is paused.
        let one = started(reconcile_in(&mut db, "d1", &idle(1)).unwrap());
        drafted(&db, &one, "p1"); approve(&db, "p1", "f1"); end_flow(&db, "f1", "failed");
        assert!(matches!(reconcile_in(&mut db, "d1", &idle(2)).unwrap(), Next::Nothing));
        let control = control_in(&db, "d1").unwrap();
        assert_eq!((control.paused, control.reason.as_deref()), (true, Some("flowFailed")));
        assert_eq!(state_of(&db, &one.id), "active");
        // The person retries and the flow finishes: the entry is done, but the queue stays paused until they resume it.
        end_flow(&db, "f1", "done");
        assert!(matches!(reconcile_in(&mut db, "d1", &idle(3)).unwrap(), Next::Nothing));
        assert_eq!((state_of(&db, &one.id).as_str(), state_of(&db, &ids[1].id).as_str()), ("done", "pending"));
        assert!(control_in(&db, "d1").unwrap().paused);
        resume_in(&db, "d1").unwrap();
        let two = started(reconcile_in(&mut db, "d1", &idle(4)).unwrap());
        // A stopped flow cancels the entry and pauses; its draft is a draft again.
        drafted(&db, &two, "p2"); approve(&db, "p2", "f2"); end_flow(&db, "f2", "stopped");
        assert!(matches!(reconcile_in(&mut db, "d1", &idle(5)).unwrap(), Next::Nothing));
        assert_eq!((state_of(&db, &two.id).as_str(), control_in(&db, "d1").unwrap().reason.as_deref()), ("cancelled", Some("flowStopped")));
        assert_eq!(backlog::get_in(&db, "d1", &two.backlog_id).unwrap().status, "draft");
        assert_eq!(state_of(&db, &ids[2].id), "pending", "the third one did not start by itself");
        // A discarded plan does the same.
        resume_in(&db, "d1").unwrap();
        let three = started(reconcile_in(&mut db, "d1", &idle(6)).unwrap());
        drafted(&db, &three, "p3");
        db.execute("UPDATE plans SET status='discarded' WHERE id='p3'", []).unwrap();
        reconcile_in(&mut db, "d1", &idle(7)).unwrap();
        assert_eq!((state_of(&db, &three.id).as_str(), control_in(&db, "d1").unwrap().reason.as_deref()), ("cancelled", Some("planDiscarded")));
    }

    #[test]
    fn the_first_pause_reason_is_kept_and_a_manual_pause_stops_new_starts_only() {
        let mut db = database();
        let d = draft(&mut db, "d1", "A", &[]);
        let (entry, _) = enqueue_in(&mut db, "d1", &d.id, &how()).unwrap();
        pause_by_user_in(&db, "d1").unwrap();
        assert!(matches!(reconcile_in(&mut db, "d1", &idle(1)).unwrap(), Next::Nothing));
        assert_eq!(state_of(&db, &entry.id), "pending");
        pause_in(&db, "d1", "flowFailed").unwrap();
        assert_eq!(control_in(&db, "d1").unwrap().reason.as_deref(), Some("user"));
        resume_in(&db, "d1").unwrap();
        assert!(!control_in(&db, "d1").unwrap().paused);
        assert!(matches!(reconcile_in(&mut db, "d1", &idle(2)).unwrap(), Next::Start(_)));
    }

    #[test]
    fn waiting_entries_can_be_reordered_and_taken_out_without_losing_their_drafts() {
        let mut db = database();
        let entries: Vec<_> = ["A", "B", "C", "D"].iter().map(|t| { let d = draft(&mut db, "d1", t, &[]); enqueue_in(&mut db, "d1", &d.id, &how()).unwrap().0 }).collect();
        let order = |db: &Connection| pending_in(db, "d1").unwrap().into_iter().map(|e| e.title).collect::<Vec<_>>().join("");
        assert_eq!(order(&db), "ABCD");
        move_in(&mut db, "d1", &entries[3].id, 0).unwrap();
        assert_eq!(order(&db), "DABC");
        move_in(&mut db, "d1", &entries[3].id, 99).unwrap();
        assert_eq!(order(&db), "ABCD", "clamped to the end");
        let removed = remove_in(&mut db, "d1", &entries[1].id).unwrap();
        assert_eq!(removed.state, "removed");
        assert_eq!(order(&db), "ACD");
        assert_eq!(pending_in(&db, "d1").unwrap().iter().map(|e| e.position).collect::<Vec<_>>(), vec![1, 2, 3]);
        assert_eq!(backlog::get_in(&db, "d1", &entries[1].backlog_id).unwrap().status, "draft", "the draft stays");
        assert_eq!(remove_in(&mut db, "d1", &entries[1].id).unwrap().state, "removed", "repeating it changes nothing");
        // A running entry cannot be moved or taken out; another department cannot touch it.
        let running = started(reconcile_in(&mut db, "d1", &idle(1)).unwrap());
        assert_eq!(running.title, "A");
        assert_eq!(err(move_in(&mut db, "d1", &running.id, 0)), "queue.notPending");
        assert_eq!(err(remove_in(&mut db, "d1", &running.id)), "queue.notPending");
        assert_eq!(err(remove_in(&mut db, "d2", &entries[2].id)), "queue.notFound");
        // Taken out and queued again: a fresh entry at the end.
        let (again, duplicate) = enqueue_in(&mut db, "d1", &entries[1].backlog_id, &how()).unwrap();
        assert!(!duplicate);
        assert_eq!(again.position, 3);
    }

    #[test]
    fn the_queue_runs_the_frozen_content_and_says_when_the_draft_changed() {
        let mut db = database();
        let d = draft(&mut db, "d1", "Original title", &["first"]);
        let (entry, _) = enqueue_in(&mut db, "d1", &d.id, &how()).unwrap();
        backlog::update_in(&mut db, "d1", &d.id, &Fields { title: "Edited title", description: "new", criteria: &["second".to_owned()], refs: &[] }, None).unwrap();
        let view = view_in(&db, "d1", false, &idle(1)).unwrap();
        assert_eq!((view["pending"][0]["changed"].as_bool(), view["pending"][0]["title"].as_str()), (Some(true), Some("Original title")));
        let refreshed = refresh_in(&mut db, "d1", &entry.id).unwrap();
        assert_eq!((refreshed.title.as_str(), refreshed.criteria.clone()), ("Edited title", vec!["second".to_owned()]));
        assert!(refreshed.request.contains("Edited title") && refreshed.request.contains("second"));
        assert_eq!(view_in(&db, "d1", false, &idle(1)).unwrap()["pending"][0]["changed"], false);
        // Once running, the content it started with stays and a refresh is refused.
        let running = started(reconcile_in(&mut db, "d1", &idle(2)).unwrap());
        backlog::update_in(&mut db, "d1", &d.id, &Fields { title: "Edited again", description: "", criteria: &[], refs: &[] }, None).unwrap();
        assert_eq!(err(refresh_in(&mut db, "d1", &running.id)), "queue.notPending");
        assert_eq!(entry_in(&db, "d1", &running.id).unwrap().title, "Edited title");
        assert_eq!(view_in(&db, "d1", false, &idle(3)).unwrap()["running"]["changed"], true);
    }

    #[test]
    fn restart_between_claiming_and_sending_gives_the_claim_back_without_duplicating_anything() {
        let mut db = database();
        let d = draft(&mut db, "d1", "A", &[]);
        enqueue_in(&mut db, "d1", &d.id, &how()).unwrap();
        let claimed = started(reconcile_in(&mut db, "d1", &idle(100)).unwrap());
        // A timer pass right after the claim does not give it back (the send may be in flight)…
        reconcile_in(&mut db, "d1", &idle(105)).unwrap();
        assert_eq!(state_of(&db, &claimed.id), "active");
        // …but after a restart nothing was sent (no chat message exists), so it goes back to the front and is claimed again.
        assert!(matches!(reconcile_in(&mut db, "d1", &Env { recovering: true, ..idle(200) }).unwrap(), Next::Nothing));
        assert_eq!(state_of(&db, &claimed.id), "pending");
        assert_eq!(started(reconcile_in(&mut db, "d1", &idle(201)).unwrap()).id, claimed.id, "the same entry is claimed again, not a copy");
        assert_eq!(db.query_row::<i64, _, _>("SELECT COUNT(*) FROM task_queue", [], |r| r.get(0)).unwrap(), 1);
        // A claim older than the grace period is given back by the timer too.
        assert!(matches!(reconcile_in(&mut db, "d1", &idle(201 + CLAIM_GRACE_SECS + 1)).unwrap(), Next::Nothing));
        assert_eq!(state_of(&db, &claimed.id), "pending");
    }

    #[test]
    fn restart_with_the_request_already_in_the_chat_never_sends_it_again() {
        let mut db = database();
        let d = draft(&mut db, "d1", "A", &[]);
        enqueue_in(&mut db, "d1", &d.id, &how()).unwrap();
        let claimed = started(reconcile_in(&mut db, "d1", &idle(1)).unwrap());
        db.execute("INSERT INTO messages(id, conversation_id, body) VALUES(?1,'c1','x')", [message_id(&claimed.id)]).unwrap();
        // The turn was lost by the restart and no plan exists: the entry is reported, the queue pauses, nothing is sent again.
        let next = reconcile_in(&mut db, "d1", &Env { recovering: true, ..idle(2) }).unwrap();
        assert!(matches!(next, Next::Nothing));
        assert_eq!((state_of(&db, &claimed.id).as_str(), control_in(&db, "d1").unwrap().reason.as_deref()), ("failed", Some("interrupted")));
        assert_eq!(backlog::get_in(&db, "d1", &claimed.backlog_id).unwrap().status, "draft");
    }

    #[test]
    fn restart_with_a_running_flow_keeps_the_entry_and_finishes_it_when_the_flow_ends() {
        let mut db = database();
        let ids: Vec<_> = ["A", "B"].iter().map(|t| { let d = draft(&mut db, "d1", t, &[]); enqueue_in(&mut db, "d1", &d.id, &how()).unwrap().0 }).collect();
        let a = started(reconcile_in(&mut db, "d1", &idle(1)).unwrap());
        drafted(&db, &a, "p1"); approve(&db, "p1", "f1");
        db.execute("UPDATE flows SET status='interrupted' WHERE id='f1'", []).unwrap();
        // After the restart the engine resumes the flow by itself; the queue neither restarts it nor starts the next entry.
        assert!(matches!(reconcile_in(&mut db, "d1", &Env { recovering: true, ..idle(2) }).unwrap(), Next::Nothing));
        assert_eq!((state_of(&db, &a.id).as_str(), state_of(&db, &ids[1].id).as_str(), control_in(&db, "d1").unwrap().paused), ("active", "pending", false));
        end_flow(&db, "f1", "done");
        assert!(matches!(reconcile_in(&mut db, "d1", &idle(3)).unwrap(), Next::Start(e) if e.id == ids[1].id));
    }

    #[test]
    fn a_turn_that_ends_without_a_plan_pauses_with_a_reason_and_a_busy_turn_waits() {
        let mut db = database();
        let d = draft(&mut db, "d1", "A", &[]);
        enqueue_in(&mut db, "d1", &d.id, &how()).unwrap();
        let claimed = started(reconcile_in(&mut db, "d1", &idle(1)).unwrap());
        db.execute("INSERT INTO messages(id, conversation_id, body) VALUES(?1,'c1','x')", [message_id(&claimed.id)]).unwrap();
        reconcile_in(&mut db, "d1", &Env { planning_busy: true, ..idle(2) }).unwrap();
        assert_eq!(state_of(&db, &claimed.id), "active", "still planning");
        reconcile_in(&mut db, "d1", &idle(3)).unwrap();
        assert_eq!((state_of(&db, &claimed.id).as_str(), control_in(&db, "d1").unwrap().reason.as_deref()), ("failed", Some("noPlan")));
    }

    #[test]
    fn a_refused_start_goes_back_and_a_permanent_one_pauses_instead_of_looping() {
        let mut db = database();
        let d = draft(&mut db, "d1", "A", &[]);
        enqueue_in(&mut db, "d1", &d.id, &how()).unwrap();
        let first = started(reconcile_in(&mut db, "d1", &idle(1)).unwrap());
        release_in(&db, &first, "busy", false).unwrap();
        assert_eq!((state_of(&db, &first.id).as_str(), control_in(&db, "d1").unwrap().paused), ("pending", false));
        let again = started(reconcile_in(&mut db, "d1", &idle(2)).unwrap());
        release_in(&db, &again, "refs_missing", true).unwrap();
        assert_eq!((state_of(&db, &again.id).as_str(), control_in(&db, "d1").unwrap().reason.as_deref()), ("pending", Some("refs_missing")));
        assert!(matches!(reconcile_in(&mut db, "d1", &idle(3)).unwrap(), Next::Nothing), "paused: no retry loop");
        // A start that DID write the chat message is never given back.
        resume_in(&db, "d1").unwrap();
        let third = started(reconcile_in(&mut db, "d1", &idle(4)).unwrap());
        db.execute("INSERT INTO messages(id, conversation_id, body) VALUES(?1,'c1','x')", [message_id(&third.id)]).unwrap();
        release_in(&db, &third, "busy", false).unwrap();
        assert_eq!(state_of(&db, &third.id), "active");
    }

    #[test]
    fn the_entry_follows_the_plan_that_replaces_its_draft_and_a_plan_nobody_replaced_cancels_it() {
        let mut db = database();
        let d = draft(&mut db, "d1", "A", &[]);
        enqueue_in(&mut db, "d1", &d.id, &how()).unwrap();
        let entry = started(reconcile_in(&mut db, "d1", &idle(1)).unwrap());
        drafted(&db, &entry, "p1");
        // The person asked the coordinator for changes: p1 is superseded by p2 (the model rewrote the request, so the text never matches).
        db.execute("UPDATE plans SET status='superseded' WHERE id='p1'", []).unwrap();
        db.execute("INSERT INTO plans(id, department_id, conversation_id, status, request) VALUES('p2','d1','c1','draft','rewritten again')", []).unwrap();
        reconcile_in(&mut db, "d1", &idle(2)).unwrap();
        assert_eq!(entry_in(&db, "d1", &entry.id).unwrap().plan_id.as_deref(), Some("p2"));
        assert_eq!(state_of(&db, &entry.id), "active");
        approve(&db, "p2", "f1"); end_flow(&db, "f1", "done");
        reconcile_in(&mut db, "d1", &idle(3)).unwrap();
        assert_eq!(state_of(&db, &entry.id), "done");
        // A plan that was superseded with nothing after it ends the entry and pauses.
        let e = draft(&mut db, "d1", "B", &[]);
        enqueue_in(&mut db, "d1", &e.id, &how()).unwrap();
        let second = started(reconcile_in(&mut db, "d1", &idle(4)).unwrap());
        drafted(&db, &second, "p3");
        db.execute("UPDATE plans SET status='superseded' WHERE id='p3'", []).unwrap();
        reconcile_in(&mut db, "d1", &idle(5)).unwrap();
        assert_eq!((state_of(&db, &second.id).as_str(), control_in(&db, "d1").unwrap().reason.as_deref()), ("cancelled", Some("planReplaced")));
    }

    #[test]
    fn a_link_is_made_once_and_only_for_an_active_entry() {
        let mut db = database();
        let d = draft(&mut db, "d1", "A", &[]);
        let (entry, _) = enqueue_in(&mut db, "d1", &d.id, &how()).unwrap();
        link_plan_in(&db, &entry.id, "early").unwrap();
        assert!(entry_in(&db, "d1", &entry.id).unwrap().plan_id.is_none(), "a waiting entry has no plan to link");
        let claimed = started(reconcile_in(&mut db, "d1", &idle(1)).unwrap());
        link_plan_in(&db, &claimed.id, "first").unwrap();
        link_plan_in(&db, &claimed.id, "second").unwrap();
        assert_eq!(entry_in(&db, "d1", &claimed.id).unwrap().plan_id.as_deref(), Some("first"));
    }

    #[test]
    fn the_persons_criteria_replace_the_coordinators_in_the_plan_draft_once() {
        let mut db = database();
        let d = draft(&mut db, "d1", "A", &["mine one", "mine two"]);
        enqueue_in(&mut db, "d1", &d.id, &how()).unwrap();
        let entry = started(reconcile_in(&mut db, "d1", &idle(1)).unwrap());
        drafted(&db, &entry, "p1");
        db.execute("INSERT INTO acceptance_criteria(id, plan_id, position, text) VALUES('x','p1',1,'coordinator guess')", []).unwrap();
        reconcile_in(&mut db, "d1", &idle(2)).unwrap();
        let texts = |db: &Connection| -> Vec<String> { let mut q = db.prepare("SELECT text FROM acceptance_criteria WHERE plan_id='p1' ORDER BY position").unwrap(); q.query_map([], |r| r.get(0)).unwrap().map(|r| r.unwrap()).collect() };
        assert_eq!(texts(&db), vec!["mine one", "mine two"]);
        // The person edits the draft afterwards; the queue does not overwrite that.
        db.execute("UPDATE acceptance_criteria SET text='edited' WHERE plan_id='p1' AND position=1", []).unwrap();
        reconcile_in(&mut db, "d1", &idle(3)).unwrap();
        assert_eq!(texts(&db)[0], "edited");
    }

    #[test]
    fn the_review_policy_waits_for_the_persons_verdicts_and_a_not_met_one_pauses() {
        let mut db = database();
        set_policy_in(&db, "d1", "review").unwrap();
        let ids: Vec<_> = ["A", "B"].iter().map(|t| { let d = draft(&mut db, "d1", t, &["c1", "c2"]); enqueue_in(&mut db, "d1", &d.id, &how()).unwrap().0 }).collect();
        let a = started(reconcile_in(&mut db, "d1", &idle(1)).unwrap());
        drafted(&db, &a, "p1"); reconcile_in(&mut db, "d1", &idle(2)).unwrap();
        approve(&db, "p1", "f1"); end_flow(&db, "f1", "done");
        let criteria: Vec<(String, i64)> = { let mut q = db.prepare("SELECT id, version FROM acceptance_criteria WHERE plan_id='p1' ORDER BY position").unwrap(); q.query_map([], |r| Ok((r.get(0)?, r.get(1)?))).unwrap().map(|r| r.unwrap()).collect() };
        assert_eq!(criteria.len(), 2);
        // Done, but the person has not judged the criteria: the entry waits and the next one does not start.
        assert!(matches!(reconcile_in(&mut db, "d1", &idle(3)).unwrap(), Next::Nothing));
        assert_eq!(state_of(&db, &a.id), "active");
        assert_eq!(view_in(&db, "d1", false, &idle(3)).unwrap()["running"]["stage"], "acceptance");
        let review = |db: &Connection, n: usize, verdict: &str| db.execute("INSERT OR REPLACE INTO acceptance_reviews(criterion_id, verdict, criterion_version) VALUES(?1,?2,?3)", params![criteria[n].0, verdict, criteria[n].1]).unwrap();
        review(&db, 0, "met");
        assert!(matches!(reconcile_in(&mut db, "d1", &idle(4)).unwrap(), Next::Nothing));
        review(&db, 1, "met");
        assert!(matches!(reconcile_in(&mut db, "d1", &idle(5)).unwrap(), Next::Start(e) if e.id == ids[1].id));
        assert_eq!(state_of(&db, &a.id), "done");
        // A criterion judged not met ends the entry as failed and pauses.
        let b = entry_in(&db, "d1", &ids[1].id).unwrap();
        drafted(&db, &b, "p2"); reconcile_in(&mut db, "d1", &idle(6)).unwrap();
        approve(&db, "p2", "f2"); end_flow(&db, "f2", "done");
        let c: Vec<(String, i64)> = { let mut q = db.prepare("SELECT id, version FROM acceptance_criteria WHERE plan_id='p2' ORDER BY position").unwrap(); q.query_map([], |r| Ok((r.get(0)?, r.get(1)?))).unwrap().map(|r| r.unwrap()).collect() };
        for (id, version) in &c { db.execute("INSERT INTO acceptance_reviews(criterion_id, verdict, criterion_version) VALUES(?1,'notMet',?2)", params![id, version]).unwrap(); }
        reconcile_in(&mut db, "d1", &idle(7)).unwrap();
        assert_eq!((state_of(&db, &b.id).as_str(), control_in(&db, "d1").unwrap().reason.as_deref()), ("failed", Some("criteriaNotMet")));
    }

    #[test]
    fn the_default_policy_does_not_wait_for_reviews() {
        let mut db = database();
        let ids: Vec<_> = ["A", "B"].iter().map(|t| { let d = draft(&mut db, "d1", t, &["c1"]); enqueue_in(&mut db, "d1", &d.id, &how()).unwrap().0 }).collect();
        let a = started(reconcile_in(&mut db, "d1", &idle(1)).unwrap());
        drafted(&db, &a, "p1"); reconcile_in(&mut db, "d1", &idle(2)).unwrap(); approve(&db, "p1", "f1"); end_flow(&db, "f1", "done");
        assert!(matches!(reconcile_in(&mut db, "d1", &idle(3)).unwrap(), Next::Start(e) if e.id == ids[1].id));
        assert_eq!(err(set_policy_in(&db, "d1", "whenever")), "queue.invalidRequest");
    }

    #[test]
    fn transitions_are_journalled_and_the_journal_is_bounded() {
        let mut db = database();
        let d = draft(&mut db, "d1", "A", &[]);
        let (entry, _) = enqueue_in(&mut db, "d1", &d.id, &how()).unwrap();
        pause_by_user_in(&db, "d1").unwrap(); resume_in(&db, "d1").unwrap();
        remove_in(&mut db, "d1", &entry.id).unwrap();
        let events: Vec<String> = { let mut q = db.prepare("SELECT event FROM task_queue_events WHERE department_id='d1' ORDER BY id").unwrap(); q.query_map([], |r| r.get(0)).unwrap().map(|r| r.unwrap()).collect() };
        assert_eq!(events, vec!["enqueued", "paused", "resumed", "removed"]);
        for n in 0..(KEEP_EVENTS + 20) { event_in(&db, "d1", None, "noise", &n.to_string()); }
        let count: i64 = db.query_row("SELECT COUNT(*) FROM task_queue_events WHERE department_id='d1'", [], |r| r.get(0)).unwrap();
        assert!(count <= KEEP_EVENTS + 1, "{count}");
    }

    #[test]
    fn the_queue_view_separates_running_waiting_and_finished_and_scopes_to_the_department() {
        let mut db = database();
        for t in ["Now", "Next", "Later"] { let d = draft(&mut db, "d1", t, &[]); enqueue_in(&mut db, "d1", &d.id, &how()).unwrap(); }
        let other = draft(&mut db, "d2", "Elsewhere", &[]);
        enqueue_in(&mut db, "d2", &other.id, &how()).unwrap();
        started(reconcile_in(&mut db, "d1", &idle(1)).unwrap());
        let view = view_in(&db, "d1", false, &idle(2)).unwrap();
        assert_eq!(view["running"]["title"], "Now");
        assert_eq!(view["running"]["stage"], "planning");
        assert_eq!(view["pending"].as_array().unwrap().iter().map(|e| e["title"].as_str().unwrap()).collect::<Vec<_>>(), vec!["Next", "Later"]);
        assert_eq!(view["counts"], json!({"pending": 2, "running": 1}));
        let serialized = view.to_string();
        assert!(!serialized.contains("Elsewhere") && !serialized.contains("\"request\""), "no other department, no raw request text in the list");
    }
}
