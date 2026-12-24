//! `get_office_events`: what changed in the office since the caller's last query, as a pull (nothing is pushed).
//!
//! # Design, and why this much new storage
//! The facts already live in the engine's own tables (requests in `inbound_items`, plans, flows, proposals, agents, departments). What
//! was missing is ONE thing no existing record gives: a single ordered, durable sequence a client can resume from. The audit log
//! (`inbound_log`) records tool calls of tokens only, `agent_output` is an in-memory ring that forgets on restart and carries free text,
//! and each table only holds the CURRENT state. So the smallest honest design is one append-only journal, `inbound_events`, written by
//! SQLite triggers on those existing tables:
//! - the journal is written in the SAME transaction as the change it describes (a rolled-back change leaves no event, a committed one
//!   always leaves one), whichever code path made it (the app's buttons, the engine, an MCP tool): no second system to keep in step and no
//!   hook to forget in the Rust code;
//! - `seq` is an AUTOINCREMENT key, so the order is the commit order and a number is never reused, also after a restart;
//! - a few events that exist only in memory (a pending approval) are added by the engine with a dedupe key.
//!
//! A row holds only identity, type, time and a reference (no request text, no plan text, no agent output, no paths). What a token may
//! see is decided when it READS, from its current scope and configuration access, with the same rules as the tools that already show
//! the same facts (see `visible`). A revoked token cannot call at all; a cursor is bound to its token (another token's cursor is refused) and
//! to this database (a restored or recreated database invalidates old cursors).
//!
//! Retention: the newest 5,000 events and at most 30 days. A cursor older than what is kept answers `inbound.cursorExpired` (call
//! get_office_status, then start again without a cursor).
use rusqlite::{Connection, OptionalExtension, params};
use serde_json::{Value, json};
use std::io;
use super::inbound_store::{self as store, Principal};

pub(super) const MAX_EVENTS: i64 = 5_000;
pub(super) const MAX_AGE_DAYS: i64 = 30;
const DEFAULT_LIMIT: usize = 50;
const MAX_LIMIT: usize = 100;
/// Event types a caller may filter by (also the full list of what this journal can say).
pub(super) const KINDS: [&str; 26] = [
    "request.received", "request.accepted", "request.rejected", "request.expired", "request.returned", "coordinator.replied",
    "plan.proposed", "plan.approved", "plan.discarded", "plan.superseded", "plan.returned",
    "flow.started", "flow.failed", "flow.interrupted", "flow.resumed", "flow.finished", "flow.stopped", "approval.pending",
    "config.created", "config.changed", "config.moved", "config.removed",
    "proposal.proposed", "proposal.applied", "proposal.rejected", "proposal.failed",
];

fn code(c: &str) -> String { format!("inbound.{c}") }
fn db_err(e: rusqlite::Error) -> io::Error { io::Error::other(e) }
fn io_text(e: io::Error) -> String { e.to_string() }

const TABLE: &str = "CREATE TABLE IF NOT EXISTS inbound_events (
    seq INTEGER PRIMARY KEY AUTOINCREMENT,
    at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
    department_id TEXT NOT NULL,
    kind TEXT NOT NULL,
    ref_type TEXT NOT NULL,
    ref_id TEXT NOT NULL,
    task_id TEXT,
    token_id TEXT,
    detail TEXT NOT NULL DEFAULT '{}',
    dedupe TEXT UNIQUE
);
CREATE INDEX IF NOT EXISTS inbound_events_by_department ON inbound_events(department_id, seq);";

/// `INSERT` prefix of every trigger: a duplicate (same dedupe key) is ignored, never an error for the statement that fired it.
const PUT: &str = "INSERT OR IGNORE INTO inbound_events(department_id, kind, ref_type, ref_id, task_id, token_id, detail, dedupe)";

fn table_exists(db: &Connection, name: &str) -> bool { db.query_row("SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name=?1)", [name], |r| r.get(0)).unwrap_or(false) }
fn has_column(db: &Connection, table: &str, column: &str) -> bool { db.query_row("SELECT EXISTS(SELECT 1 FROM pragma_table_info(?1) WHERE name=?2)", [table, column], |r| r.get(0)).unwrap_or(false) }

const TRIGGERS: [&str; 15] = ["item_new", "item_status", "item_reply", "plan_new", "plan_status", "flow_new", "flow_status", "proposal_new", "proposal_status", "agent_new", "agent_changed", "agent_moved", "agent_gone", "department_new", "department_planning"];
/// Removes the journal's triggers. Schema preparation does it FIRST and `ensure` puts them back LAST, so no migration (which may rebuild a table or drop
/// a column the triggers name) ever runs with them in place; tests that simulate an older schema call it too.
pub(super) fn drop_triggers(db: &Connection) -> io::Result<()> {
    for name in TRIGGERS { db.execute_batch(&format!("DROP TRIGGER IF EXISTS inbound_events_{name};")).map_err(db_err)?; }
    Ok(())
}

/// Creates the journal, its triggers and this database's epoch (idempotent; runs at the end of every schema preparation, so a rebuilt table
/// gets its triggers back). A source table that does not exist (a trimmed test database) is skipped.
pub(super) fn ensure(db: &Connection) -> io::Result<()> {
    db.execute_batch(TABLE).map_err(db_err)?;
    if table_exists(db, "inbound_settings") {
        db.execute("INSERT OR IGNORE INTO inbound_settings(key, value) VALUES('events_epoch', ?1)", [uuid::Uuid::new_v4().to_string()]).map_err(db_err)?;
    }
    if table_exists(db, "inbound_items") && has_column(db, "inbound_items", "outcome") {
        db.execute_batch(&format!("
            CREATE TRIGGER IF NOT EXISTS inbound_events_item_new AFTER INSERT ON inbound_items BEGIN
              {PUT} VALUES(NEW.department_id, 'request.received', 'inbox', NEW.id, NULL, NEW.token_id, json_object('itemKind', NEW.kind), 'request.received:' || NEW.id);
            END;
            CREATE TRIGGER IF NOT EXISTS inbound_events_item_status AFTER UPDATE OF status ON inbound_items
              WHEN NEW.status <> OLD.status AND NEW.status IN ('accepted', 'rejected', 'expired', 'pending') BEGIN
              {PUT} VALUES(NEW.department_id,
                CASE NEW.status WHEN 'accepted' THEN 'request.accepted' WHEN 'rejected' THEN 'request.rejected' WHEN 'expired' THEN 'request.expired' ELSE 'request.returned' END,
                'inbox', NEW.id, NEW.plan_id, NEW.token_id,
                json_object('itemKind', NEW.kind, 'why', CASE WHEN json_valid(NEW.outcome) THEN json_extract(NEW.outcome, '$.why') END), NULL);
            END;
            CREATE TRIGGER IF NOT EXISTS inbound_events_item_reply AFTER UPDATE OF reply ON inbound_items
              WHEN NEW.reply IS NOT NULL AND NEW.reply IS NOT OLD.reply BEGIN
              {PUT} VALUES(NEW.department_id, 'coordinator.replied', 'inbox', NEW.id, NEW.plan_id, NEW.token_id, json_object('itemKind', NEW.kind), NULL);
            END;")).map_err(db_err)?;
    }
    if table_exists(db, "plans") {
        db.execute_batch(&format!("
            CREATE TRIGGER IF NOT EXISTS inbound_events_plan_new AFTER INSERT ON plans BEGIN
              {PUT} VALUES(NEW.department_id, 'plan.proposed', 'task', NEW.id, NEW.id, NULL, json_object('revision', NEW.revision, 'direct', NEW.direct), 'plan.proposed:' || NEW.id);
            END;
            CREATE TRIGGER IF NOT EXISTS inbound_events_plan_status AFTER UPDATE OF status ON plans
              WHEN NEW.status <> OLD.status AND (NEW.status IN ('approved', 'discarded', 'superseded') OR (NEW.status = 'draft' AND OLD.status = 'approved')) BEGIN
              {PUT} VALUES(NEW.department_id,
                CASE NEW.status WHEN 'approved' THEN 'plan.approved' WHEN 'discarded' THEN 'plan.discarded' WHEN 'superseded' THEN 'plan.superseded' ELSE 'plan.returned' END,
                'task', NEW.id, NEW.id, NULL, json_object('revision', NEW.revision), NULL);
            END;")).map_err(db_err)?;
    }
    if table_exists(db, "flows") && has_column(db, "flows", "plan_id") {
        db.execute_batch(&format!("
            CREATE TRIGGER IF NOT EXISTS inbound_events_flow_new AFTER INSERT ON flows BEGIN
              {PUT} VALUES(NEW.department_id, 'flow.started', 'task', COALESCE(NEW.plan_id, NEW.id), COALESCE(NEW.plan_id, NEW.id), NULL, json_object('flowId', NEW.id, 'mode', NEW.mode), 'flow.started:' || NEW.id);
            END;
            CREATE TRIGGER IF NOT EXISTS inbound_events_flow_status AFTER UPDATE OF status ON flows
              WHEN NEW.status <> OLD.status AND NEW.status IN ('failed', 'interrupted', 'done', 'stopped', 'running') BEGIN
              {PUT} VALUES(NEW.department_id,
                CASE NEW.status WHEN 'failed' THEN 'flow.failed' WHEN 'interrupted' THEN 'flow.interrupted' WHEN 'done' THEN 'flow.finished' WHEN 'stopped' THEN 'flow.stopped' ELSE 'flow.resumed' END,
                'task', COALESCE(NEW.plan_id, NEW.id), COALESCE(NEW.plan_id, NEW.id), NULL,
                json_object('flowId', NEW.id, 'reasonCode', CASE WHEN NEW.error LIKE 'flow.%' AND length(NEW.error) <= 60 AND NEW.error NOT LIKE '% %' THEN NEW.error END), NULL);
            END;")).map_err(db_err)?;
    }
    if table_exists(db, "inbound_proposals") {
        db.execute_batch(&format!("
            CREATE TRIGGER IF NOT EXISTS inbound_events_proposal_new AFTER INSERT ON inbound_proposals BEGIN
              {PUT} VALUES(NEW.department_id, 'proposal.proposed', 'proposal', NEW.id, NULL, NEW.token_id, json_object('kind', NEW.kind, 'agentId', NEW.target_id), 'proposal.proposed:' || NEW.id);
            END;
            CREATE TRIGGER IF NOT EXISTS inbound_events_proposal_status AFTER UPDATE OF status ON inbound_proposals
              WHEN NEW.status <> OLD.status AND NEW.status IN ('applied', 'rejected', 'stale', 'failed', 'expired') BEGIN
              {PUT} VALUES(NEW.department_id,
                CASE NEW.status WHEN 'applied' THEN 'proposal.applied' WHEN 'rejected' THEN 'proposal.rejected' ELSE 'proposal.failed' END,
                'proposal', NEW.id, NULL, NEW.token_id, json_object('kind', NEW.kind, 'agentId', NEW.target_id, 'outcome', NEW.status), NULL);
            END;")).map_err(db_err)?;
    }
    if table_exists(db, "agents") && has_column(db, "agents", "flow_stage") {
        db.execute_batch(&format!("
            CREATE TRIGGER IF NOT EXISTS inbound_events_agent_new AFTER INSERT ON agents WHEN NEW.department_id IS NOT NULL BEGIN
              {PUT} VALUES(NEW.department_id, 'config.created', 'agent', NEW.id, NULL, NULL, json_object('provider', NEW.provider), NULL);
            END;
            CREATE TRIGGER IF NOT EXISTS inbound_events_agent_changed AFTER UPDATE ON agents
              WHEN NEW.department_id IS NOT NULL AND NEW.department_id IS OLD.department_id AND (OLD.default_model IS NOT NEW.default_model OR OLD.default_effort IS NOT NEW.default_effort
                OR OLD.instructions IS NOT NEW.instructions OR OLD.enabled IS NOT NEW.enabled OR OLD.is_coordinator IS NOT NEW.is_coordinator OR OLD.name IS NOT NEW.name
                OR OLD.flow_position IS NOT NEW.flow_position OR OLD.flow_stage IS NOT NEW.flow_stage OR OLD.provider IS NOT NEW.provider) BEGIN
              {PUT} VALUES(NEW.department_id, 'config.changed', 'agent', NEW.id, NULL, NULL, json_object('fields', json_array(
                CASE WHEN OLD.default_model IS NOT NEW.default_model THEN 'model' END, CASE WHEN OLD.default_effort IS NOT NEW.default_effort THEN 'effort' END,
                CASE WHEN OLD.instructions IS NOT NEW.instructions THEN 'instructions' END, CASE WHEN OLD.enabled IS NOT NEW.enabled THEN 'enabled' END,
                CASE WHEN OLD.is_coordinator IS NOT NEW.is_coordinator THEN 'coordinator' END, CASE WHEN OLD.name IS NOT NEW.name THEN 'name' END,
                CASE WHEN OLD.flow_position IS NOT NEW.flow_position OR OLD.flow_stage IS NOT NEW.flow_stage THEN 'flow' END, CASE WHEN OLD.provider IS NOT NEW.provider THEN 'provider' END)), NULL);
            END;
            CREATE TRIGGER IF NOT EXISTS inbound_events_agent_moved AFTER UPDATE OF department_id ON agents WHEN NEW.department_id IS NOT OLD.department_id BEGIN
              {PUT} SELECT OLD.department_id, 'config.moved', 'agent', NEW.id, NULL, NULL, json_object('direction', 'out'), NULL WHERE OLD.department_id IS NOT NULL;
              {PUT} SELECT NEW.department_id, 'config.moved', 'agent', NEW.id, NULL, NULL, json_object('direction', 'in'), NULL WHERE NEW.department_id IS NOT NULL;
            END;
            CREATE TRIGGER IF NOT EXISTS inbound_events_agent_gone AFTER DELETE ON agents WHEN OLD.department_id IS NOT NULL BEGIN
              {PUT} VALUES(OLD.department_id, 'config.removed', 'agent', OLD.id, NULL, NULL, '{{}}', NULL);
            END;")).map_err(db_err)?;
    }
    if table_exists(db, "departments") && has_column(db, "departments", "coordinator_enabled") {
        db.execute_batch(&format!("
            CREATE TRIGGER IF NOT EXISTS inbound_events_department_new AFTER INSERT ON departments BEGIN
              {PUT} VALUES(NEW.id, 'config.created', 'department', NEW.id, NULL, NULL, '{{}}', 'config.created:' || NEW.id);
            END;
            CREATE TRIGGER IF NOT EXISTS inbound_events_department_planning AFTER UPDATE OF coordinator_enabled ON departments WHEN NEW.coordinator_enabled IS NOT OLD.coordinator_enabled BEGIN
              {PUT} VALUES(NEW.id, 'config.changed', 'department', NEW.id, NULL, NULL, json_object('fields', json_array('planning'), 'planning', NEW.coordinator_enabled = 1), NULL);
            END;")).map_err(db_err)?;
    }
    prune(db)?;
    Ok(())
}

// ---------------------------------------------------------------------------------------------------------------
// Events the engine only holds in memory

/// A file, command or request approval that now waits for the user (kept in memory by the file gate, so no table trigger can see it).
/// Best effort and never in tests: the journal must not slow down or break an agent that asks for an approval.
#[cfg(not(test))]
pub(super) fn approval_pending(approval: &str, department: &str, flow: Option<&str>, agent: &str, op: &str) {
    let (approval, department, flow, agent, op) = (approval.to_owned(), department.to_owned(), flow.map(str::to_owned), agent.to_owned(), op.to_owned());
    std::thread::spawn(move || {
        let Ok(db) = super::chat_storage::open_db() else { return };
        let _ = record_approval_in(&db, &approval, &department, flow.as_deref(), &agent, &op);
    });
}
#[cfg(test)]
pub(super) fn approval_pending(_: &str, _: &str, _: Option<&str>, _: &str, _: &str) {}

pub(super) fn record_approval_in(db: &Connection, approval: &str, department: &str, flow: Option<&str>, agent: &str, op: &str) -> io::Result<()> {
    if !table_exists(db, "inbound_events") { return Ok(()); }
    // The task the approval belongs to: the plan of its flow, or the flow itself.
    let task: Option<String> = match flow {
        Some(f) => db.query_row("SELECT COALESCE(plan_id, id) FROM flows WHERE id=?1", [f], |r| r.get(0)).optional().map_err(db_err)?,
        None => None,
    };
    db.execute("INSERT OR IGNORE INTO inbound_events(department_id, kind, ref_type, ref_id, task_id, token_id, detail, dedupe) VALUES(?1, 'approval.pending', ?2, ?3, ?4, NULL, ?5, ?6)",
        params![department, if task.is_some() { "task" } else { "department" }, task.clone().unwrap_or_else(|| department.to_owned()), task, json!({"agentName": agent.chars().take(80).collect::<String>(), "action": op.chars().take(40).collect::<String>()}).to_string(), format!("approval.pending:{approval}")]).map_err(db_err)?;
    Ok(())
}

// ---------------------------------------------------------------------------------------------------------------
// Retention

fn setting(db: &Connection, key: &str) -> Option<String> { db.query_row("SELECT value FROM inbound_settings WHERE key=?1", [key], |r| r.get(0)).optional().ok().flatten() }
fn put_setting(db: &Connection, key: &str, value: &str) -> io::Result<()> { db.execute("INSERT OR REPLACE INTO inbound_settings(key, value) VALUES(?1, ?2)", params![key, value]).map(|_| ()).map_err(db_err) }

/// Keeps the newest `MAX_EVENTS` and at most `MAX_AGE_DAYS`; remembers the highest number removed (`events_floor`) so an older cursor is told it expired.
pub(super) fn prune(db: &Connection) -> io::Result<()> {
    let head: i64 = db.query_row("SELECT COALESCE(MAX(seq), 0) FROM inbound_events", [], |r| r.get(0)).map_err(db_err)?;
    let removed: Option<i64> = db.query_row("SELECT MAX(seq) FROM inbound_events WHERE seq <= ?1 OR at < datetime('now', ?2)", params![head - MAX_EVENTS, format!("-{MAX_AGE_DAYS} days")], |r| r.get(0)).optional().map_err(db_err)?.flatten();
    let Some(removed) = removed else { return Ok(()) };
    db.execute("DELETE FROM inbound_events WHERE seq <= ?1 OR at < datetime('now', ?2)", params![head - MAX_EVENTS, format!("-{MAX_AGE_DAYS} days")]).map_err(db_err)?;
    let floor: i64 = setting(db, "events_floor").and_then(|v| v.parse().ok()).unwrap_or(0);
    put_setting(db, "events_floor", &removed.max(floor).to_string())
}

/// How often the engine's own timer may prune (seconds): the journal is trimmed even if nobody ever asks for events.
const PRUNE_EVERY_SECS: i64 = 600;
static LAST_PRUNE: std::sync::atomic::AtomicI64 = std::sync::atomic::AtomicI64::new(0);
/// Called by the engine's existing always-on timer (the queue's); it only does work when `PRUNE_EVERY_SECS` passed since the last time.
pub(super) fn prune_if_due(db: &Connection) -> io::Result<()> { prune_if_due_at(db, store::unix_now(), &LAST_PRUNE) }
fn prune_if_due_at(db: &Connection, now: i64, last: &std::sync::atomic::AtomicI64) -> io::Result<()> {
    use std::sync::atomic::Ordering::SeqCst;
    let before = last.load(SeqCst);
    if now - before < PRUNE_EVERY_SECS || last.compare_exchange(before, now, SeqCst, SeqCst).is_err() { return Ok(()); }
    if !table_exists(db, "inbound_events") { return Ok(()); }
    prune(db)
}

// ---------------------------------------------------------------------------------------------------------------
// Cursors: opaque, bound to this database and to the token that received them

fn mask(epoch: &str, token: &str) -> u64 { u64::from_str_radix(&store::hash_text(&format!("mask|{epoch}|{token}"))[..16], 16).unwrap_or(0) }
fn tag(epoch: &str, token: &str, seq: i64) -> String { store::hash_text(&format!("tag|{epoch}|{token}|{seq}"))[..10].to_owned() }
fn encode(epoch: &str, token: &str, seq: i64) -> String { format!("ev1.{:016x}.{}", (seq as u64) ^ mask(epoch, token), tag(epoch, token, seq)) }
fn decode(epoch: &str, token: &str, cursor: &str) -> Option<i64> {
    let mut parts = cursor.split('.');
    let (version, value, check) = (parts.next()?, parts.next()?, parts.next()?);
    if version != "ev1" || parts.next().is_some() || value.len() != 16 { return None; }
    let seq = (u64::from_str_radix(value, 16).ok()? ^ mask(epoch, token)) as i64;
    (seq >= 0 && tag(epoch, token, seq) == check).then_some(seq)
}
fn event_id(epoch: &str, seq: i64) -> String { format!("evt_{}", &store::hash_text(&format!("id|{epoch}|{seq}"))[..16]) }

// ---------------------------------------------------------------------------------------------------------------
// The query

/// What a token may read, decided now (not when the event was written):
/// - its own requests, the coordinator's replies to them and its own proposals: only that token;
/// - plans, flows and approvals of a task: a token tied to one department reads its department's (like list_tasks); an all-departments token only
///   those of tasks its own requests led to;
/// - configuration changes (agents, planning): only a token with configuration access, in its department (all of them for an all-departments token).
const VISIBLE: &str = "(:department IS NULL OR department_id = :department) AND (
      ((kind LIKE 'request.%' OR kind = 'coordinator.replied' OR kind LIKE 'proposal.%') AND token_id = :token)
   OR ((kind LIKE 'plan.%' OR kind LIKE 'flow.%' OR kind = 'approval.pending') AND (:own_department = 1 OR task_id IN (SELECT plan_id FROM inbound_items WHERE token_id = :token AND plan_id IS NOT NULL)))
   OR (kind LIKE 'config.%' AND :config = 1))";

struct Row { seq: i64, at: String, department: String, kind: String, ref_type: String, ref_id: String, task: Option<String>, token: Option<String>, detail: Value }

fn view(row: &Row, epoch: &str, who: &Principal) -> Value {
    let mut detail = row.detail.clone();
    if let Some(fields) = detail.get_mut("fields").and_then(Value::as_array_mut) { fields.retain(|f| !f.is_null()); }
    // Another request's or proposal's id is the token's own business: it appears only in the owner's events (they are filtered to the owner already).
    let mut v = json!({"id": event_id(epoch, row.seq), "type": row.kind, "at": row.at, "departmentId": row.department,
        "resource": {"type": row.ref_type, "id": row.ref_id}, "detail": detail});
    if let Some(task) = &row.task { v["taskId"] = json!(task); }
    if row.token.as_deref().is_some_and(|t| t != who.token_id) { v["detail"] = json!({}); }
    v
}

pub(super) fn get_office_events(db: &Connection, who: &Principal, args: &Value) -> Result<String, String> {
    let limit = match args.get("limit") { None | Some(Value::Null) => DEFAULT_LIMIT, Some(v) => v.as_u64().filter(|n| (1..=MAX_LIMIT as u64).contains(n)).ok_or_else(|| code("invalidArguments"))? as usize };
    let cursor = match args.get("cursor") { None | Some(Value::Null) => None, Some(Value::String(c)) if c.len() <= 80 => Some(c.as_str()), _ => return Err(code("invalidArguments")) };
    let types: Option<Vec<&str>> = match args.get("types") {
        None | Some(Value::Null) => None,
        Some(Value::Array(list)) if !list.is_empty() && list.len() <= KINDS.len() => Some(list.iter().map(|t| t.as_str().filter(|t| KINDS.contains(t)).ok_or_else(|| code("invalidArguments"))).collect::<Result<_, _>>()?),
        _ => return Err(code("invalidArguments")),
    };
    let department = match args.get("department") {
        None | Some(Value::Null) => who.own_department().map(str::to_owned),
        Some(Value::String(d)) if d.chars().count() <= 200 => Some(store::resolve_target_in(db, who, Some(d)).map_err(io_text)?),
        _ => return Err(code("invalidArguments")),
    };
    if !table_exists(db, "inbound_events") { return Err(code("eventsUnavailable")); }
    if !store::limiter().lock().unwrap_or_else(|e| e.into_inner()).allow(&who.token_id, std::time::Instant::now(), who.limits.calls_per_min) { return Err(code("rateLimited")); }
    prune(db).map_err(io_text)?;
    let epoch = setting(db, "events_epoch").unwrap_or_default();
    let floor: i64 = setting(db, "events_floor").and_then(|v| v.parse().ok()).unwrap_or(0);
    // One snapshot for the head number and the page, so an event written meanwhile is never skipped.
    let tx = db.unchecked_transaction().map_err(|e| e.to_string())?;
    let head: i64 = tx.query_row("SELECT COALESCE(MAX(seq), 0) FROM inbound_events", [], |r| r.get(0)).map_err(|e| e.to_string())?;
    let after = match cursor {
        Some(c) => {
            let seq = decode(&epoch, &who.token_id, c).ok_or_else(|| code("cursorInvalid"))?;
            if seq > head { return Err(code("cursorInvalid")); }
            if seq < floor { return Err(code("cursorExpired")); }
            Some(seq)
        }
        None => None,
    };
    let kind_filter = types.as_ref().map(|t| format!(" AND kind IN ({})", t.iter().map(|k| format!("'{k}'")).collect::<Vec<_>>().join(","))).unwrap_or_default();
    let direction = if after.is_some() { "ASC" } else { "DESC" };
    let sql = format!("SELECT seq, at, department_id, kind, ref_type, ref_id, task_id, token_id, detail FROM inbound_events WHERE seq > :after AND seq <= :head AND {VISIBLE}{kind_filter} ORDER BY seq {direction} LIMIT :n");
    let mut q = tx.prepare(&sql).map_err(|e| e.to_string())?;
    let own_department = who.own_department().is_some() as i64;
    let mut rows: Vec<Row> = q.query_map(rusqlite::named_params! {":after": after.unwrap_or(0), ":head": head, ":department": department, ":token": who.token_id, ":own_department": own_department, ":config": who.config.can_read() as i64, ":n": (limit + 1) as i64}, |r| {
        let detail: String = r.get(8)?;
        Ok(Row { seq: r.get(0)?, at: r.get(1)?, department: r.get(2)?, kind: r.get(3)?, ref_type: r.get(4)?, ref_id: r.get(5)?, task: r.get(6)?, token: r.get(7)?, detail: serde_json::from_str(&detail).unwrap_or(Value::Null) })
    }).map_err(|e| e.to_string())?.collect::<rusqlite::Result<_>>().map_err(|e| e.to_string())?;
    drop(q);
    let has_more = after.is_some() && rows.len() > limit;
    let baseline = after.is_none();
    if baseline { rows.truncate(limit); rows.reverse(); } else { rows.truncate(limit); }
    // Where the next query resumes: after the last event handed out when there is more, otherwise at the head of this snapshot (events that
    // are not visible to this token are skipped, never rescanned).
    let next = if has_more { rows.last().map(|r| r.seq).unwrap_or(head) } else { head };
    let events: Vec<Value> = rows.iter().map(|r| view(r, &epoch, who)).collect();
    tx.commit().map_err(|e| e.to_string())?;
    Ok(serde_json::to_string_pretty(&json!({"cursor": encode(&epoch, &who.token_id, next), "events": events, "hasMore": has_more, "baseline": baseline, "timeZone": "UTC",
        "delivery": "pull: nothing is pushed to you; call again with the returned cursor to read what changed since",
        "retention": {"maxEvents": MAX_EVENTS, "maxAgeDays": MAX_AGE_DAYS},
        "note": if baseline { "No cursor was given: these are the most recent events you may see, and `cursor` marks now. Use get_office_status for the current state." } else { "Events after your cursor, oldest first. Ids are stable: skip any you already handled. What you may see is decided when you ask." },
        "dataNote": "Events carry identities, types and times only; ask the tools named in `resource.type` (task: get_task_status, inbox: get_task_status, agent: get_agent, proposal: get_proposal_status) for details."})).unwrap_or_default())
}

#[cfg(test)]
mod tests {
    use super::*;
    use store::{Config, Limits, Scope};

    fn database() -> Connection {
        let mut db = Connection::open_in_memory().unwrap();
        super::super::chat_storage::prepare(&mut db).unwrap();
        db.execute_batch("PRAGMA foreign_keys=ON;
            INSERT INTO departments(id,name) VALUES('d1','Uno'),('d2','Dos');
            INSERT INTO conversations(id,department_id,kind,agent_id,title) VALUES('g1','d1','general',NULL,'General'),('g2','d2','general',NULL,'General');
            INSERT INTO agents(id,department_id,name,provider) VALUES('a','d1','ana','claude'),('z','d2','zoe','codex');
            UPDATE agents SET is_coordinator=1 WHERE id IN ('a','z');
            UPDATE departments SET coordinator_enabled=1 WHERE id IN ('d1','d2');
            UPDATE providers SET enabled=1;").unwrap();
        db
    }
    fn who(db: &Connection, scope: &str, config: Config) -> Principal {
        static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let name = format!("ev-{}", N.fetch_add(1, std::sync::atomic::Ordering::SeqCst));
        let (view, _) = if scope == "*" { store::create_all_token_in(db, &name).unwrap() } else { store::create_token_in(db, scope, &name).unwrap() };
        let view = store::set_token_config_in(db, &view.id, config, Limits::default()).unwrap();
        Principal { token_id: view.id, name: view.name, scope: if scope == "*" { Scope::All } else { Scope::Department(scope.into()) }, config, limits: Limits::default(), auto: None }
    }
    fn ask(db: &Connection, who: &Principal, args: Value) -> Value { serde_json::from_str(&get_office_events(db, who, &args).unwrap()).unwrap() }
    fn kinds(v: &Value) -> Vec<String> { v["events"].as_array().unwrap().iter().map(|e| e["type"].as_str().unwrap().to_owned()).collect() }
    fn flow(db: &Connection, id: &str, department: &str, plan: Option<&str>) {
        db.execute("INSERT INTO flows(id,department_id,conversation_id,mode,language,request,status,plan_id) VALUES(?1,?2,?3,'simulated','es','secret request text','running',?4)", params![id, department, if department == "d1" { "g1" } else { "g2" }, plan]).unwrap();
    }
    fn plan(db: &Connection, id: &str, department: &str) {
        db.execute("INSERT INTO plans(id,department_id,conversation_id,status,request,goal,mode,language) VALUES(?1,?2,?3,'draft','secret request text','secret goal','simulated','es')", params![id, department, if department == "d1" { "g1" } else { "g2" }]).unwrap();
    }

    #[test]
    fn the_journal_records_each_state_change_once_in_commit_order_and_never_the_text_of_the_work() {
        let db = database();
        let me = who(&db, "d1", Config::Read);
        let first = ask(&db, &me, json!({}));
        assert!(first["baseline"].as_bool().unwrap() && first["events"].as_array().unwrap().iter().all(|e| e["type"] == "config.created" || e["type"] == "config.changed"), "{first}");
        let cursor = first["cursor"].as_str().unwrap().to_owned();
        plan(&db, "p1", "d1");
        db.execute("UPDATE plans SET status='approved' WHERE id='p1'", []).unwrap();
        flow(&db, "f1", "d1", Some("p1"));
        db.execute("UPDATE flows SET status='failed', error='flow.stepFailed' WHERE id='f1'", []).unwrap();
        db.execute("UPDATE flows SET status='running', error=NULL WHERE id='f1'", []).unwrap();
        db.execute("UPDATE flows SET status='done' WHERE id='f1'", []).unwrap();
        db.execute("UPDATE flows SET revision=revision+1 WHERE id='f1'", []).unwrap();
        let next = ask(&db, &me, json!({"cursor": cursor}));
        assert_eq!(kinds(&next), ["plan.proposed", "plan.approved", "flow.started", "flow.failed", "flow.resumed", "flow.finished"], "a change that is not a status change leaves nothing");
        let events = next["events"].as_array().unwrap();
        assert!(events.iter().all(|e| e["resource"] == json!({"type": "task", "id": "p1"}) && e["taskId"] == "p1"), "a flow of a plan is the plan's task");
        assert_eq!(events[3]["detail"]["reasonCode"], "flow.stepFailed");
        let text = next.to_string();
        assert!(!text.contains("secret"), "no request or plan text in an event: {text}");
        // Stable identity and no repeats.
        let again = ask(&db, &me, json!({"cursor": cursor}));
        assert_eq!(again["events"], next["events"], "the same cursor gives the same events with the same ids");
        let nothing = ask(&db, &me, json!({"cursor": next["cursor"]}));
        assert_eq!(nothing["events"].as_array().unwrap().len(), 0);
        assert_eq!(nothing["cursor"], next["cursor"], "nothing new: the cursor does not move");
    }

    #[test]
    fn pages_are_ordered_bounded_and_resume_exactly_where_they_stopped() {
        let db = database();
        let me = who(&db, "d1", Config::None);
        let start = ask(&db, &me, json!({}))["cursor"].as_str().unwrap().to_owned();
        for n in 0..7 { plan(&db, &format!("p{n}"), "d1"); }
        let mut cursor = start.clone();
        let mut seen = Vec::new();
        for _ in 0..10 {
            let page = ask(&db, &me, json!({"cursor": cursor, "limit": 3}));
            assert!(page["events"].as_array().unwrap().len() <= 3);
            seen.extend(page["events"].as_array().unwrap().iter().map(|e| e["resource"]["id"].as_str().unwrap().to_owned()));
            cursor = page["cursor"].as_str().unwrap().to_owned();
            if !page["hasMore"].as_bool().unwrap() { break; }
        }
        assert_eq!(seen, ["p0", "p1", "p2", "p3", "p4", "p5", "p6"], "every event once, in order, across pages");
        let none = ask(&db, &me, json!({"cursor": cursor}));
        assert_eq!(none["events"].as_array().unwrap().len(), 0);
        // The baseline returns the newest ones, oldest first, and marks now.
        let baseline = ask(&db, &me, json!({"limit": 2}));
        assert_eq!(baseline["events"].as_array().unwrap().iter().map(|e| e["resource"]["id"].as_str().unwrap()).collect::<Vec<_>>(), ["p5", "p6"]);
        assert_eq!(get_office_events(&db, &me, &json!({"limit": 0})).unwrap_err(), "inbound.invalidArguments");
        assert_eq!(get_office_events(&db, &me, &json!({"limit": 101})).unwrap_err(), "inbound.invalidArguments");
        assert_eq!(get_office_events(&db, &me, &json!({"types": ["nope"]})).unwrap_err(), "inbound.invalidArguments");
        let only = ask(&db, &me, json!({"cursor": start, "types": ["plan.proposed"], "limit": 100}));
        assert_eq!(only["events"].as_array().unwrap().len(), 7);
    }

    #[test]
    fn a_token_never_sees_another_tokens_requests_or_another_departments_work_and_a_cursor_is_not_transferable() {
        let db = database();
        let a = who(&db, "d1", Config::Read);
        let b = who(&db, "d1", Config::Read);
        let other = who(&db, "d2", Config::Read);
        let wide = who(&db, "*", Config::Read);
        let start = |p: &Principal| ask(&db, p, json!({}))["cursor"].as_str().unwrap().to_owned();
        let (ca, cb, co, cw) = (start(&a), start(&b), start(&other), start(&wide));
        let item = store::submit_in(&db, &a, "d1", Some("t"), "hola", &[]).unwrap();
        plan(&db, "p1", "d1");
        db.execute("UPDATE inbound_items SET status='accepted', plan_id='p1' WHERE id=?1", [&item.id]).unwrap();
        db.execute("UPDATE inbound_items SET reply='Hecho.' WHERE id=?1", [&item.id]).unwrap();
        plan(&db, "p2", "d2");
        let mine = ask(&db, &a, json!({"cursor": ca}));
        assert!(kinds(&mine).contains(&"request.received".to_owned()) && kinds(&mine).contains(&"coordinator.replied".to_owned()), "{:?}", kinds(&mine));
        assert!(!mine.to_string().contains("p2"), "another department's plan stays hidden");
        let theirs = ask(&db, &b, json!({"cursor": cb}));
        assert!(kinds(&theirs).iter().all(|k| !k.starts_with("request.") && k != "coordinator.replied"), "a second token of the same department sees the department's work but not this token's requests: {:?}", kinds(&theirs));
        assert!(kinds(&theirs).contains(&"plan.proposed".to_owned()));
        let elsewhere = ask(&db, &other, json!({"cursor": co}));
        assert_eq!(elsewhere["events"].as_array().unwrap().iter().map(|e| e["resource"]["id"].as_str().unwrap()).collect::<Vec<_>>(), ["p2"]);
        // An all-departments token reads only the work its own requests led to: here nothing (it submitted nothing).
        assert!(ask(&db, &wide, json!({"cursor": cw}))["events"].as_array().unwrap().iter().all(|e| e["type"].as_str().unwrap().starts_with("config.")), "no task of anyone else");
        let wide_item = store::submit_in(&db, &wide, "d1", None, "otra", &[]).unwrap();
        plan(&db, "p3", "d1");
        db.execute("UPDATE inbound_items SET status='accepted', plan_id='p3' WHERE id=?1", [&wide_item.id]).unwrap();
        db.execute("UPDATE plans SET status='approved' WHERE id IN ('p1','p3')", []).unwrap();
        let wide_events = ask(&db, &wide, json!({"cursor": cw}));
        let ids: Vec<&str> = wide_events["events"].as_array().unwrap().iter().filter(|e| e["type"].as_str().unwrap().starts_with("plan.")).map(|e| e["resource"]["id"].as_str().unwrap()).collect();
        assert!(ids.contains(&"p3") && !ids.contains(&"p1") && !ids.contains(&"p2"), "{ids:?}");
        // A cursor belongs to its token (and to this database).
        assert_eq!(get_office_events(&db, &b, &json!({"cursor": ca})).unwrap_err(), "inbound.cursorInvalid");
        assert_eq!(get_office_events(&db, &a, &json!({"cursor": "ev1.0000000000000000.aaaaaaaaaa"})).unwrap_err(), "inbound.cursorInvalid");
        assert_eq!(get_office_events(&db, &a, &json!({"cursor": "garbage"})).unwrap_err(), "inbound.cursorInvalid");
    }

    #[test]
    fn config_events_need_configuration_access_now_and_never_carry_the_text_of_an_agent() {
        let mut db = database();
        let reader = who(&db, "d1", Config::Read);
        let tasks_only = who(&db, "d1", Config::None);
        let (cr, ct) = (ask(&db, &reader, json!({}))["cursor"].as_str().unwrap().to_owned(), ask(&db, &tasks_only, json!({}))["cursor"].as_str().unwrap().to_owned());
        db.execute("UPDATE agents SET default_model='m1', default_effort='high', instructions='SECRET instructions' WHERE id='a'", []).unwrap();
        db.execute("INSERT INTO agents(id,department_id,name,provider) VALUES('n','d1','nuevo','codex')", []).unwrap();
        super::super::plan_store::set_enabled_in(&db, "d1", false).unwrap();
        db.execute("DELETE FROM agents WHERE id='n'", []).unwrap();
        let _ = &mut db;
        let seen = ask(&db, &reader, json!({"cursor": cr}));
        assert_eq!(kinds(&seen), ["config.changed", "config.created", "config.changed", "config.removed"]);
        assert_eq!(seen["events"][0]["detail"]["fields"], json!(["model", "effort", "instructions"]), "the fields that changed, never their content");
        assert_eq!(seen["events"][2]["resource"], json!({"type": "department", "id": "d1"}));
        assert!(!seen.to_string().contains("SECRET"));
        assert_eq!(ask(&db, &tasks_only, json!({"cursor": ct}))["events"].as_array().unwrap().len(), 0, "no configuration access: no configuration events");
        // Access is checked when it asks: a token that loses it stops seeing them, a cursor stays valid.
        store::set_token_config_in(&db, &reader.token_id, Config::None, Limits::default()).unwrap();
        let demoted = Principal { config: Config::None, ..reader.clone() };
        assert_eq!(ask(&db, &demoted, json!({"cursor": cr}))["events"].as_array().unwrap().len(), 0);
    }

    #[test]
    fn proposals_are_private_to_their_token_and_a_moved_agent_is_reported_in_both_departments() {
        let mut db = database();
        let me = who(&db, "d1", Config::Write);
        let peer = who(&db, "d1", Config::Write);
        let wide = who(&db, "*", Config::Write);
        let (cm, cp) = (ask(&db, &me, json!({}))["cursor"].as_str().unwrap().to_owned(), ask(&db, &peer, json!({}))["cursor"].as_str().unwrap().to_owned());
        let (proposal, _) = super::super::inbound_config::propose_set_instructions(&db, &me, &json!({"agentId": "a", "instructions": "x"})).unwrap();
        let id = serde_json::from_str::<Value>(&proposal).unwrap()["proposalId"].as_str().unwrap().to_owned();
        super::super::inbound_config::apply_proposal(&mut db, std::path::Path::new("/nonexistent"), &id).unwrap();
        assert_eq!(kinds(&ask(&db, &me, json!({"cursor": cm}))), ["proposal.proposed", "config.changed", "proposal.applied"]);
        assert_eq!(kinds(&ask(&db, &peer, json!({"cursor": cp}))), ["config.changed"], "another token sees that the agent changed, not who proposed it");
        let cw = ask(&db, &wide, json!({}))["cursor"].as_str().unwrap().to_owned();
        db.execute("UPDATE agents SET department_id='d2', flow_position=NULL, flow_stage=NULL, is_coordinator=0 WHERE id='a'", []).unwrap();
        let moved = ask(&db, &wide, json!({"cursor": cw}));
        let moves: Vec<(&str, &str)> = moved["events"].as_array().unwrap().iter().filter(|e| e["type"] == "config.moved").map(|e| (e["departmentId"].as_str().unwrap(), e["detail"]["direction"].as_str().unwrap())).collect();
        assert_eq!(moves, [("d1", "out"), ("d2", "in")]);
    }

    #[test]
    fn restarts_old_cursors_and_retention_are_handled_and_a_pending_approval_is_recorded_once() {
        let db = database();
        let me = who(&db, "d1", Config::None);
        let old = ask(&db, &me, json!({}))["cursor"].as_str().unwrap().to_owned();
        // A restart is a new connection and a repeated preparation: the journal, its numbers and the epoch stay.
        ensure(&db).unwrap();
        ensure(&db).unwrap();
        let triggers = |db: &Connection| db.query_row("SELECT COUNT(*) FROM sqlite_master WHERE type='trigger' AND name LIKE 'inbound_events_%'", [], |r| r.get::<_, i64>(0)).unwrap();
        assert_eq!(triggers(&db) as usize, TRIGGERS.len(), "every trigger exists exactly once");
        drop_triggers(&db).unwrap();
        assert_eq!(triggers(&db), 0, "a schema migration runs without them");
        ensure(&db).unwrap();
        assert_eq!(triggers(&db) as usize, TRIGGERS.len());
        plan(&db, "p1", "d1");
        flow(&db, "f1", "d1", Some("p1"));
        record_approval_in(&db, "ap1", "d1", Some("f1"), "ana", "write").unwrap();
        record_approval_in(&db, "ap1", "d1", Some("f1"), "ana", "write").unwrap();
        let after = ask(&db, &me, json!({"cursor": old}));
        assert_eq!(kinds(&after).iter().filter(|k| *k == "approval.pending").count(), 1, "the same approval is one event");
        let approval = after["events"].as_array().unwrap().iter().find(|e| e["type"] == "approval.pending").unwrap();
        assert_eq!((approval["taskId"].as_str(), approval["detail"]["agentName"].as_str(), approval["detail"]["action"].as_str()), (Some("p1"), Some("ana"), Some("write")));
        // Retention by count: old events go, the floor remembers it, and a cursor from before it is told so.
        let live = after["cursor"].as_str().unwrap().to_owned();
        db.execute("UPDATE sqlite_sequence SET seq = seq + ?1 WHERE name='inbound_events'", [MAX_EVENTS + 10]).unwrap();
        plan(&db, "p-new", "d1");
        assert_eq!(get_office_events(&db, &me, &json!({"cursor": old})).unwrap_err(), "inbound.cursorExpired");
        let resumed = ask(&db, &me, json!({"cursor": live}));
        assert_eq!(resumed["events"].as_array().unwrap().iter().map(|e| e["resource"]["id"].as_str().unwrap()).collect::<Vec<_>>(), ["p-new"], "a cursor at the newest event removed so far lost nothing: it still works");
        let fresh = ask(&db, &me, json!({}));
        assert!(fresh["events"].as_array().unwrap().iter().any(|e| e["resource"]["id"] == "p-new"), "starting again works");
        let current = ask(&db, &me, json!({"cursor": fresh["cursor"]}));
        assert_eq!(current["events"].as_array().unwrap().len(), 0);
        // Retention by age.
        db.execute("INSERT INTO inbound_events(at, department_id, kind, ref_type, ref_id) VALUES(datetime('now','-40 days'), 'd1', 'plan.proposed', 'task', 'ancient')", []).unwrap();
        let seq: i64 = db.query_row("SELECT MAX(seq) FROM inbound_events", [], |r| r.get(0)).unwrap();
        prune(&db).unwrap();
        assert_eq!(db.query_row("SELECT COUNT(*) FROM inbound_events WHERE ref_id='ancient'", [], |r| r.get::<_, i64>(0)).unwrap(), 0);
        assert!(setting(&db, "events_floor").unwrap().parse::<i64>().unwrap() >= seq);
        // A database that was recreated has another epoch: an old cursor is refused instead of being misread.
        db.execute("UPDATE inbound_settings SET value='another' WHERE key='events_epoch'", []).unwrap();
        assert_eq!(get_office_events(&db, &me, &json!({"cursor": fresh["cursor"]})).unwrap_err(), "inbound.cursorInvalid");
    }

    #[test]
    fn the_journal_is_trimmed_by_the_engines_timer_even_if_nobody_asks_and_live_cursors_keep_working() {
        let db = database();
        let me = who(&db, "d1", Config::None);
        let live = ask(&db, &me, json!({}))["cursor"].as_str().unwrap().to_owned();
        // 6,000 more events pile up and no client ever calls get_office_events.
        db.execute("UPDATE sqlite_sequence SET seq = seq + 6000 WHERE name='inbound_events'", []).unwrap();
        db.execute("INSERT INTO inbound_events(at, department_id, kind, ref_type, ref_id) VALUES(datetime('now','-40 days'), 'd1', 'plan.proposed', 'task', 'old-one')", []).unwrap();
        plan(&db, "p-after", "d1");
        let count = |db: &Connection| db.query_row("SELECT COUNT(*) FROM inbound_events", [], |r| r.get::<_, i64>(0)).unwrap();
        let before = count(&db);
        let last = std::sync::atomic::AtomicI64::new(0);
        prune_if_due_at(&db, 1_000, &last).unwrap();
        assert!(count(&db) < before, "the timer trimmed it");
        assert_eq!(db.query_row("SELECT COUNT(*) FROM inbound_events WHERE ref_id='old-one'", [], |r| r.get::<_, i64>(0)).unwrap(), 0);
        // Throttled: a second tick right after does nothing, a later one runs again.
        db.execute("INSERT INTO inbound_events(at, department_id, kind, ref_type, ref_id) VALUES(datetime('now','-40 days'), 'd1', 'plan.proposed', 'task', 'old-two')", []).unwrap();
        prune_if_due_at(&db, 1_100, &last).unwrap();
        assert_eq!(db.query_row("SELECT COUNT(*) FROM inbound_events WHERE ref_id='old-two'", [], |r| r.get::<_, i64>(0)).unwrap(), 1, "not due yet");
        prune_if_due_at(&db, 1_000 + PRUNE_EVERY_SECS, &last).unwrap();
        assert_eq!(db.query_row("SELECT COUNT(*) FROM inbound_events WHERE ref_id='old-two'", [], |r| r.get::<_, i64>(0)).unwrap(), 0);
        // The documented behaviour is all that changed for clients: a cursor older than what was removed is expired, the new events are still read.
        let expired = get_office_events(&db, &me, &json!({"cursor": live})).unwrap_err();
        assert_eq!(expired, "inbound.cursorExpired");
        assert!(ask(&db, &me, json!({}))["events"].as_array().unwrap().iter().any(|e| e["resource"]["id"] == "p-after"), "starting again works");
        // (The test removes the NEWEST row by age, which never happens for real: age follows the sequence.)
        plan(&db, "p-newer", "d1");
        let fresh = ask(&db, &me, json!({}));
        plan(&db, "p-next", "d1");
        let next = ask(&db, &me, json!({"cursor": fresh["cursor"]}));
        assert_eq!(next["events"].as_array().unwrap().len(), 1, "a cursor taken after the trim keeps working");
    }

    #[test]
    fn many_writers_at_once_leave_a_gapless_ordered_journal_and_two_readers_see_the_same_ids() {
        let path = std::env::temp_dir().join(format!("sheansuke-events-{}.db", uuid::Uuid::new_v4()));
        {
            let mut db = Connection::open(&path).unwrap();
            super::super::chat_storage::prepare(&mut db).unwrap();
            db.execute_batch("INSERT INTO departments(id,name) VALUES('d1','Uno'); INSERT INTO conversations(id,department_id,kind,agent_id,title) VALUES('g1','d1','general',NULL,'General');").unwrap();
        }
        let writers: Vec<_> = (0..4).map(|w| { let path = path.clone(); std::thread::spawn(move || {
            let db = Connection::open(&path).unwrap();
            db.execute_batch("PRAGMA busy_timeout=10000;").unwrap();
            // SQLite may answer BUSY without waiting when two connections both try to take the write lock at once (a deadlock it cannot resolve):
            // a real writer retries, and so does this one. What matters is that every committed row got its event, in commit order.
            for n in 0..25 {
                let mut tries = 0;
                loop {
                    match db.execute("INSERT INTO plans(id,department_id,conversation_id,status,request,goal,mode,language) VALUES(?1,'d1','g1','draft','x','y','simulated','es')", [format!("w{w}-{n}")]) {
                        Ok(_) => break,
                        Err(rusqlite::Error::SqliteFailure(e, _)) if e.code == rusqlite::ErrorCode::DatabaseBusy && tries < 5_000 => { tries += 1; std::thread::sleep(std::time::Duration::from_millis(2)); }
                        Err(e) => panic!("{e}"),
                    }
                }
            }
        }) }).collect();
        for w in writers { w.join().unwrap(); }
        let db = Connection::open(&path).unwrap();
        let me = who(&db, "d1", Config::None);
        let mut cursor = None::<String>;
        let mut seen = Vec::new();
        let first = ask(&db, &me, json!({"limit": 100}));
        let all_baseline: Vec<String> = first["events"].as_array().unwrap().iter().map(|e| e["id"].as_str().unwrap().to_owned()).collect();
        assert_eq!(all_baseline.len(), 100, "100 plan events, newest, bounded by the limit");
        let _ = cursor.take();
        let seqs: Vec<i64> = { let mut q = db.prepare("SELECT seq FROM inbound_events WHERE kind='plan.proposed' ORDER BY seq").unwrap(); q.query_map([], |r| r.get(0)).unwrap().map(Result::unwrap).collect() };
        assert_eq!(seqs.len(), 100);
        assert!(seqs.windows(2).all(|w| w[1] > w[0]), "strictly increasing");
        // Reading page by page from the very beginning gives each event exactly once.
        let mut db_cursor = encode(&setting(&db, "events_epoch").unwrap(), &me.token_id, 0);
        loop {
            let page = ask(&db, &me, json!({"cursor": db_cursor, "limit": 30}));
            seen.extend(page["events"].as_array().unwrap().iter().map(|e| e["id"].as_str().unwrap().to_owned()));
            db_cursor = page["cursor"].as_str().unwrap().to_owned();
            if !page["hasMore"].as_bool().unwrap() { break; }
        }
        let mut unique = seen.clone(); unique.sort(); unique.dedup();
        assert_eq!((seen.len(), unique.len()), (100, 100));
        let reader2 = who(&db, "d1", Config::None);
        let again = ask(&db, &reader2, json!({"limit": 100}));
        assert_eq!(again["events"].as_array().unwrap().iter().map(|e| e["id"].as_str().unwrap().to_owned()).collect::<Vec<_>>(), all_baseline, "an event has the same id for every reader");
        drop(db);
        let _ = std::fs::remove_file(&path);
    }
}
