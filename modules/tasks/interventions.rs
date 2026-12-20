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
use std::{collections::HashSet, io, sync::{Mutex, OnceLock}};

pub(super) const SINCE_KEY: &str = "task_interventions_since";
/// Flows whose lost event could not even be marked in the database (see `Recorded::Failed`). Kept for this run of the app only.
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
    /// The write failed. A human decision may be missing, so the task is marked as having an incomplete history (`task_intervention_gaps`).
    Failed,
}

fn memory() -> &'static Mutex<HashSet<String>> {
    static GAPS: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();
    GAPS.get_or_init(Default::default)
}

/// Remembers that a human decision of this flow may be missing. Two layers, both conservative:
/// 1. a row in `task_intervention_gaps` (survives a restart);
/// 2. if that write fails too, the flow id in memory, which the dashboard reads in this run and which is written to the database at the
///    next successful write. The remaining limit: if BOTH writes fail and the app exits before any later write succeeds, the gap is
///    lost and the task would read as complete. The user's action never waits on it.
fn note_gap(db: &Connection, flow: &str) {
    let saved = db.execute("INSERT INTO task_intervention_gaps(flow_id, lost, first_at) VALUES(?1, 1, strftime('%Y-%m-%d %H:%M:%S','now')) ON CONFLICT(flow_id) DO UPDATE SET lost = lost + 1", [flow]).is_ok();
    if !saved {
        let mut set = memory().lock().unwrap_or_else(|e| e.into_inner());
        if set.len() < MEMORY_LIMIT { set.insert(flow.to_owned()); }
    }
}

/// Writes the gaps kept in memory to the database; the ones that still fail stay in memory.
pub(super) fn flush_memory(db: &Connection) {
    let pending: Vec<String> = memory().lock().unwrap_or_else(|e| e.into_inner()).iter().cloned().collect();
    for flow in pending {
        if db.execute("INSERT INTO task_intervention_gaps(flow_id, lost, first_at) VALUES(?1, 1, strftime('%Y-%m-%d %H:%M:%S','now')) ON CONFLICT(flow_id) DO UPDATE SET lost = lost + 1", [&flow]).is_ok() {
            memory().lock().unwrap_or_else(|e| e.into_inner()).remove(&flow);
        }
    }
}

/// Flows (among those asked) whose history is known to be missing a decision: marked in the database or, if that could not be written, in memory.
pub(super) fn gaps_in(db: &Connection) -> HashSet<String> {
    flush_memory(db);
    let mut out: HashSet<String> = memory().lock().unwrap_or_else(|e| e.into_inner()).clone();
    if let Ok(mut q) = db.prepare("SELECT flow_id FROM task_intervention_gaps") {
        if let Ok(rows) = q.query_map([], |r| r.get::<_, String>(0)) { out.extend(rows.flatten()); }
    }
    out
}

/// Records one event of a flow. `step` is the step's position when the event is about one. `attempt` is the attempt the decision was
/// taken on, captured by the caller BEFORE the action that may start the next one; None with a step reads the step's current attempt.
/// A failure never reaches the user's action: it only marks the task as incomplete (human events only; an engine note that is lost
/// changes no count). Call it before waking the driver, so the next attempt cannot be confused with the decision.
pub(super) fn record_in(db: &Connection, flow: &str, kind: &str, origin: &str, step: Option<i64>, attempt: Option<i64>, dedupe: Option<&str>) -> Recorded {
    flush_memory(db);
    let result = db.execute("INSERT INTO task_interventions(id, flow_id, kind, origin, step, attempt, dedupe_key, created_at)
        VALUES(?1,?2,?3,?4,?5,COALESCE(?6,(SELECT attempts FROM flow_steps WHERE flow_id=?2 AND position=?5)),?7,strftime('%Y-%m-%d %H:%M:%S','now')) ON CONFLICT DO NOTHING",
        params![uuid::Uuid::new_v4().to_string(), flow, kind, origin, step, attempt, dedupe]);
    match result {
        Ok(0) => Recorded::Duplicate,
        Ok(_) => Recorded::Added,
        Err(_) => { if origin == "human" { note_gap(db, flow); } Recorded::Failed }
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
        assert!(gaps_in(&db).contains("f") && !gaps_in(&db).contains("g"));
        assert_eq!(record_in(&db, "g", "steering", "automatic", Some(1), None, None), Recorded::Failed);
        assert_eq!(gap_rows(&db, "g"), 0, "an engine note that is lost changes no count, so it does not mark the task");
    }

    #[test]
    fn when_even_the_mark_cannot_be_written_the_gap_is_kept_in_memory_and_saved_later() {
        let db = db();
        db.execute("INSERT INTO flows VALUES('mem')", []).unwrap();
        db.execute_batch("CREATE TRIGGER no_journal BEFORE INSERT ON task_interventions BEGIN SELECT RAISE(ABORT, 'disk full'); END;
            CREATE TRIGGER no_gaps BEFORE INSERT ON task_intervention_gaps BEGIN SELECT RAISE(ABORT, 'disk full'); END;").unwrap();
        assert_eq!(record_in(&db, "mem", "retry", "human", Some(1), None, None), Recorded::Failed);
        assert_eq!(gap_rows(&db, "mem"), 0, "nothing could be written");
        assert!(gaps_in(&db).contains("mem"), "the dashboard still sees the loss in this run: unknown, not complete");
        db.execute_batch("DROP TRIGGER no_gaps; DROP TRIGGER no_journal;").unwrap();
        assert_eq!(record_in(&db, "mem", "steering", "human", Some(1), None, None), Recorded::Added);
        assert_eq!(gap_rows(&db, "mem"), 1, "the next successful write saves the pending mark");
        assert!(memory().lock().unwrap().is_empty() || !memory().lock().unwrap().contains("mem"));
    }

    #[test]
    fn an_unknown_flow_or_origin_fails_quietly_and_deleting_a_flow_removes_its_events_and_marks() {
        let db = db();
        assert_eq!(record_in(&db, "missing", "steering", "robot", None, None, None), Recorded::Failed);
        assert_eq!(record_in(&db, "f", "stop", "human", None, None, None), Recorded::Added);
        db.execute("INSERT INTO task_intervention_gaps(flow_id) VALUES('f')", []).unwrap();
        db.execute("DELETE FROM flows WHERE id='f'", []).unwrap();
        assert_eq!((rows(&db), gap_rows(&db, "f")), (0, 0));
        memory().lock().unwrap().remove("missing");
    }
}
