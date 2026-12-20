//! Journal of the decisions on a task that nothing else records with a time, an actor and a step: the user's indications
//! to a working agent, their choice on a paused step (retry, pass on, continue anyway, stop) and their approval of a plan.
//! It exists only so the dashboard can count human interventions per task; it stores no text (the indication itself stays
//! in `flow_steps.steering`, the chat keeps the conversation).
//!
//! Decisions that ARE already recorded stay where they are and are read from there: command approvals and rejections
//! (`command_audit`), delivery actions (`task_delivery_events`) and the user's verdicts on criteria
//! (`acceptance_reviews`, `acceptance_review_history`). Nothing is copied here.
//!
//! Rules:
//! * One row per event, with a stable id. `dedupe_key` makes a repeated report of the same fact (a plan is approved once) a no-op.
//! * `origin` is `human` only for what the user did through the app's own actions. Automatic notes the engine added itself
//!   (the retry nudge, the resume note after a restart) are recorded as `automatic` so they can be shown as excluded, never counted.
//! * Recording is best effort: it never makes the user's action fail.
//! * No history is invented. `task_interventions_since` (in `app_state`) is the moment this journal started; a task created
//!   before it has an incomplete history and the dashboard says so.
//! * Plain table and index guarded by `IF NOT EXISTS`, no schema version: an older build opens the database and ignores it.
use rusqlite::{params, Connection, OptionalExtension};
use std::{collections::HashSet, io, sync::{atomic::{AtomicBool, Ordering}, Mutex, OnceLock}};

pub(super) const SINCE_KEY: &str = "task_interventions_since";
/// Flows whose lost event could not even be marked in the database that the process keeps in memory. Past it the process remembers only that
/// "some gap is unknown" (`overflow`), which makes every task unverifiable until the app restarts: the conservative end of the guarantee.
const MEMORY_LIMIT: usize = 1000;

fn db_err(e: rusqlite::Error) -> io::Error { io::Error::other(e) }

/// Creates the journal when missing and remembers when it started. Safe on new, old and already prepared databases, on every start.
pub(super) fn ensure(db: &Connection) -> io::Result<()> {
    db.execute_batch("CREATE TABLE IF NOT EXISTS task_interventions (
            id TEXT PRIMARY KEY,
            flow_id TEXT NOT NULL REFERENCES flows(id) ON DELETE CASCADE,
            kind TEXT NOT NULL,
            origin TEXT NOT NULL CHECK(origin IN ('human','automatic')),
            step INTEGER,
            attempt INTEGER,
            dedupe_key TEXT,
            created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
        );
        CREATE INDEX IF NOT EXISTS task_interventions_by_flow ON task_interventions(flow_id);
        CREATE UNIQUE INDEX IF NOT EXISTS task_interventions_dedupe ON task_interventions(flow_id, dedupe_key) WHERE dedupe_key IS NOT NULL;
        CREATE TABLE IF NOT EXISTS task_intervention_gaps (
            flow_id TEXT PRIMARY KEY REFERENCES flows(id) ON DELETE CASCADE,
            lost INTEGER NOT NULL DEFAULT 1,
            first_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
        );
        INSERT OR IGNORE INTO app_state(key, value) VALUES('task_interventions_since', strftime('%Y-%m-%d %H:%M:%S','now'));").map_err(db_err)
}

/// When the journal started (SQLite UTC text), or None on a database that never had it.
pub(super) fn since_in(db: &Connection) -> Option<String> {
    db.query_row("SELECT value FROM app_state WHERE key=?1", [SINCE_KEY], |r| r.get(0)).optional().ok().flatten()
}

/// What happened to one `record_in`. A repeated fact is NOT a failure and a failure is NOT a repeated fact.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Recorded {
    /// The event is stored.
    Added,
    /// The same fact (same `dedupe` key) was already stored: nothing is missing.
    Duplicate,
    /// The write failed. A human decision may be missing, so the task is marked as having an incomplete history.
    Failed,
}

/// Losses that could not be written to the database. One per process; tests use their own.
#[derive(Default)]
pub(super) struct Pending { flows: Mutex<HashSet<String>>, overflow: AtomicBool }
impl Pending {
    fn note(&self, flow: &str) {
        let mut set = self.flows.lock().unwrap_or_else(|e| e.into_inner());
        if set.contains(flow) { return; }
        if set.len() >= MEMORY_LIMIT { self.overflow.store(true, Ordering::SeqCst); } else { set.insert(flow.to_owned()); }
    }
    fn snapshot(&self) -> HashSet<String> { self.flows.lock().unwrap_or_else(|e| e.into_inner()).clone() }
}
fn global() -> &'static Pending { static P: OnceLock<Pending> = OnceLock::new(); P.get_or_init(Default::default) }

const MARK: &str = "INSERT INTO task_intervention_gaps(flow_id, lost, first_at) VALUES(?1, 1, strftime('%Y-%m-%d %H:%M:%S','now')) ON CONFLICT(flow_id) DO UPDATE SET lost = lost + 1";

/// Remembers that a human decision of this flow may be missing. Two layers, both conservative:
/// 1. a row in `task_intervention_gaps` (survives a restart);
/// 2. if that write fails too (or the database cannot even be opened), the flow id in memory, which the dashboard reads in this run and
///    which is written to the database at the next successful write. Past `MEMORY_LIMIT` flows only an "unknown gap" flag is kept.
/// The remaining limit: if BOTH writes fail and the app exits before any later write succeeds, the loss is not known after the restart.
/// The user's action never waits on any of this.
fn note_gap(db: &Connection, pending: &Pending, flow: &str) {
    if db.execute(MARK, [flow]).is_err() { pending.note(flow); }
}
/// A decision of this flow that could not be journalled because the database could not be opened at all.
pub(super) fn note_lost(flow: &str) { global().note(flow); }

fn flush(db: &Connection, pending: &Pending) {
    for flow in pending.snapshot() {
        if db.execute(MARK, [&flow]).is_ok() { pending.flows.lock().unwrap_or_else(|e| e.into_inner()).remove(&flow); }
    }
}

/// Flows known to be missing a decision, or None when that cannot be known: the marks could not be read, or too many were lost for the
/// process to remember. None must be read as "every history is unverified", never as "no gaps".
pub(super) fn gaps_in(db: &Connection) -> Option<HashSet<String>> { gaps_with(db, global()) }
fn gaps_with(db: &Connection, pending: &Pending) -> Option<HashSet<String>> {
    flush(db, pending);
    if pending.overflow.load(Ordering::SeqCst) { return None; }
    let mut out = pending.snapshot();
    let mut q = db.prepare("SELECT flow_id FROM task_intervention_gaps").ok()?;
    for row in q.query_map([], |r| r.get::<_, String>(0)).ok()? { out.insert(row.ok()?); }
    Some(out)
}

/// Records one event of a flow. `step` is the step's position when the event is about one. `attempt` is the attempt the decision was
/// taken on, captured by the caller BEFORE the action that may start the next one; None with a step reads the step's current attempt.
/// A failure never reaches the user's action: it only marks the task as incomplete (human events only; an engine note that is lost
/// changes no count). Call it before waking the driver, so the next attempt cannot be confused with the decision.
pub(super) fn record_in(db: &Connection, flow: &str, kind: &str, origin: &str, step: Option<i64>, attempt: Option<i64>, dedupe: Option<&str>) -> Recorded {
    record_with(global(), db, flow, kind, origin, step, attempt, dedupe)
}
fn record_with(pending: &Pending, db: &Connection, flow: &str, kind: &str, origin: &str, step: Option<i64>, attempt: Option<i64>, dedupe: Option<&str>) -> Recorded {
    flush(db, pending);
    let result = db.execute("INSERT INTO task_interventions(id, flow_id, kind, origin, step, attempt, dedupe_key, created_at)
        VALUES(?1,?2,?3,?4,?5,COALESCE(?6,(SELECT attempts FROM flow_steps WHERE flow_id=?2 AND position=?5)),?7,strftime('%Y-%m-%d %H:%M:%S','now')) ON CONFLICT DO NOTHING",
        params![uuid::Uuid::new_v4().to_string(), flow, kind, origin, step, attempt, dedupe]);
    match result {
        Ok(0) => Recorded::Duplicate,
        Ok(_) => Recorded::Added,
        Err(_) => { if origin == "human" { note_gap(db, pending, flow); } Recorded::Failed }
    }
}
/// Like `record_in`, for a caller that has not opened the database yet: if it cannot be opened the decision is still not silently lost.
pub(super) fn record(open: impl FnOnce() -> io::Result<Connection>, flow: &str, kind: &str, origin: &str, step: Option<i64>, attempt: Option<i64>, dedupe: Option<&str>) -> Recorded {
    record_opening(global(), open, flow, kind, origin, step, attempt, dedupe)
}
fn record_opening(pending: &Pending, open: impl FnOnce() -> io::Result<Connection>, flow: &str, kind: &str, origin: &str, step: Option<i64>, attempt: Option<i64>, dedupe: Option<&str>) -> Recorded {
    match open() {
        Ok(db) => record_with(pending, &db, flow, kind, origin, step, attempt, dedupe),
        Err(_) => { if origin == "human" { pending.note(flow); } Recorded::Failed }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn db() -> Connection {
        let db = Connection::open_in_memory().unwrap();
        db.execute_batch("PRAGMA foreign_keys=ON;
            CREATE TABLE app_state(key TEXT PRIMARY KEY, value TEXT NOT NULL);
            CREATE TABLE flows(id TEXT PRIMARY KEY);
            CREATE TABLE flow_steps(flow_id TEXT, position INTEGER, attempts INTEGER, PRIMARY KEY(flow_id, position));
            INSERT INTO flows VALUES('f'),('g'); INSERT INTO flow_steps VALUES('f',1,2);").unwrap();
        ensure(&db).unwrap();
        db
    }
    fn rows(db: &Connection) -> i64 { db.query_row("SELECT COUNT(*) FROM task_interventions", [], |r| r.get(0)).unwrap() }
    fn gap_rows(db: &Connection, flow: &str) -> i64 { db.query_row("SELECT COALESCE(SUM(lost),0) FROM task_intervention_gaps WHERE flow_id=?1", [flow], |r| r.get(0)).unwrap() }

    #[test]
    fn starting_again_keeps_the_first_start_time_and_the_rows() {
        let db = db();
        let first = since_in(&db).unwrap();
        db.execute("UPDATE app_state SET value='2020-01-01 00:00:00' WHERE key=?1", [SINCE_KEY]).unwrap();
        assert_eq!(record_in(&db, "f", "steering", "human", Some(1), None, None), Recorded::Added);
        ensure(&db).unwrap();
        ensure(&db).unwrap();
        assert_eq!(since_in(&db).as_deref(), Some("2020-01-01 00:00:00"), "a restart never moves the start (it would claim a complete history that does not exist)");
        assert_eq!(rows(&db), 1);
        assert_eq!(first.len(), 19);
    }

    #[test]
    fn an_event_carries_its_step_and_the_attempt_given_and_a_repeated_key_is_a_duplicate_not_a_failure() {
        let db = db();
        assert_eq!(record_in(&db, "f", "steering", "human", Some(1), None, None), Recorded::Added);
        assert_eq!(record_in(&db, "f", "steering", "human", Some(1), None, None), Recorded::Added, "two indications are two events");
        assert_eq!(record_in(&db, "f", "retry", "human", Some(1), Some(1), Some("retry:1.1")), Recorded::Added);
        assert_eq!(record_in(&db, "f", "retry", "human", Some(1), Some(1), Some("retry:1.1")), Recorded::Duplicate, "the same decision reported twice");
        let attempts: Vec<Option<i64>> = db.prepare("SELECT attempt FROM task_interventions ORDER BY rowid").unwrap().query_map([], |r| r.get(0)).unwrap().map(|x| x.unwrap()).collect();
        assert_eq!(attempts, vec![Some(2), Some(2), Some(1)], "an explicit attempt wins over the step's current one");
        assert_eq!(gap_rows(&db, "f"), 0, "a duplicate is nothing missing, so it marks nothing");
        assert_eq!(record_in(&db, "f", "planApproval", "human", None, None, None), Recorded::Added);
        assert_eq!(db.query_row("SELECT step, attempt FROM task_interventions WHERE kind='planApproval'", [], |r| Ok((r.get::<_, Option<i64>>(0)?, r.get::<_, Option<i64>>(1)?))).unwrap(), (None, None));
    }

    #[test]
    fn a_failed_write_is_reported_marks_the_task_incomplete_and_never_panics() {
        let db = db();
        db.execute_batch("CREATE TRIGGER no_journal BEFORE INSERT ON task_interventions BEGIN SELECT RAISE(ABORT, 'disk full'); END;").unwrap();
        assert_eq!(record_in(&db, "f", "steering", "human", Some(1), None, None), Recorded::Failed);
        assert_eq!(record_in(&db, "f", "stop", "human", None, None, Some("stop")), Recorded::Failed, "a keyed event that fails is a failure too, not a duplicate");
        assert_eq!((rows(&db), gap_rows(&db, "f"), gap_rows(&db, "g")), (0, 2, 0), "the loss is counted on that task only");
        let gaps = gaps_in(&db).unwrap();
        assert!(gaps.contains("f") && !gaps.contains("g"));
        assert_eq!(record_in(&db, "g", "steering", "automatic", Some(1), None, None), Recorded::Failed);
        assert_eq!(gap_rows(&db, "g"), 0, "an engine note that is lost changes no count, so it does not mark the task");
    }

    #[test]
    fn when_even_the_mark_cannot_be_written_the_gap_is_kept_in_memory_and_saved_later() {
        let db = db();
        let pending = Pending::default();
        db.execute("INSERT INTO flows VALUES('mem')", []).unwrap();
        db.execute_batch("CREATE TRIGGER no_journal BEFORE INSERT ON task_interventions BEGIN SELECT RAISE(ABORT, 'disk full'); END;
            CREATE TRIGGER no_gaps BEFORE INSERT ON task_intervention_gaps BEGIN SELECT RAISE(ABORT, 'disk full'); END;").unwrap();
        assert_eq!(record_with(&pending, &db, "mem", "retry", "human", Some(1), None, None), Recorded::Failed);
        assert_eq!(gap_rows(&db, "mem"), 0, "nothing could be written");
        assert!(gaps_with(&db, &pending).unwrap().contains("mem"), "the dashboard still sees the loss in this run: unknown, not complete");
        db.execute_batch("DROP TRIGGER no_gaps; DROP TRIGGER no_journal;").unwrap();
        assert_eq!(record_with(&pending, &db, "mem", "steering", "human", Some(1), None, None), Recorded::Added);
        assert_eq!(gap_rows(&db, "mem"), 1, "the next successful write saves the pending mark");
        assert!(pending.snapshot().is_empty());
    }

    #[test]
    fn a_database_that_cannot_be_opened_still_marks_the_decision_as_lost() {
        let pending = Pending::default();
        let failed = record_opening(&pending, || Err(io::Error::other("cannot open")), "f", "planApproval", "human", None, None, Some("plan:p"));
        assert_eq!(failed, Recorded::Failed);
        assert!(pending.snapshot().contains("f"), "the loss is not discarded with the error");
        let quiet = record_opening(&pending, || Err(io::Error::other("cannot open")), "g", "steering", "automatic", None, None, None);
        assert_eq!((quiet, pending.snapshot().contains("g")), (Recorded::Failed, false), "an engine note changes no count");
        let db = db();
        assert!(gaps_with(&db, &pending).unwrap().contains("f"), "and the dashboard sees it");
    }

    #[test]
    fn too_many_unwritten_losses_make_every_history_unknown_instead_of_dropping_marks() {
        let pending = Pending::default();
        for k in 0..MEMORY_LIMIT { pending.note(&format!("f{k}")); }
        assert!(!pending.overflow.load(Ordering::SeqCst));
        pending.note("f0");
        assert!(!pending.overflow.load(Ordering::SeqCst), "a flow already remembered is not a new one");
        pending.note("one-more");
        assert!(pending.overflow.load(Ordering::SeqCst));
        assert!(gaps_with(&db(), &pending).is_none(), "unknown, never 'no gaps'");
    }

    #[test]
    fn unreadable_marks_are_unknown_not_empty() {
        let db = db();
        let pending = Pending::default();
        assert_eq!(gaps_with(&db, &pending), Some(HashSet::new()));
        db.execute_batch("DROP TABLE task_intervention_gaps;").unwrap();
        assert!(gaps_with(&db, &pending).is_none(), "a failed read is not the answer \"none\"");
    }

    #[test]
    fn an_unknown_flow_or_origin_fails_quietly_and_deleting_a_flow_removes_its_events_and_marks() {
        let db = db();
        assert_eq!(record_in(&db, "missing", "steering", "robot", None, None, None), Recorded::Failed);
        assert_eq!(record_in(&db, "f", "stop", "human", None, None, None), Recorded::Added);
        db.execute("INSERT INTO task_intervention_gaps(flow_id) VALUES('f')", []).unwrap();
        db.execute("DELETE FROM flows WHERE id='f'", []).unwrap();
        assert_eq!((rows(&db), gap_rows(&db, "f")), (0, 0));
    }
}
