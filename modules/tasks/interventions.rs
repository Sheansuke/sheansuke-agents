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
use std::io;

pub(super) const SINCE_KEY: &str = "task_interventions_since";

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
        INSERT OR IGNORE INTO app_state(key, value) VALUES('task_interventions_since', strftime('%Y-%m-%d %H:%M:%S','now'));").map_err(db_err)
}

/// When the journal started (SQLite UTC text), or None on a database that never had it.
pub(super) fn since_in(db: &Connection) -> Option<String> {
    db.query_row("SELECT value FROM app_state WHERE key=?1", [SINCE_KEY], |r| r.get(0)).optional().ok().flatten()
}

/// Records one event of a flow. `step` is the step's position when the event is about one; its current attempt is read from the step.
/// Returns whether a row was added (false for a repeated `dedupe` key). Callers ignore the result: the user's action comes first.
pub(super) fn record_in(db: &Connection, flow: &str, kind: &str, origin: &str, step: Option<i64>, dedupe: Option<&str>) -> bool {
    db.execute("INSERT OR IGNORE INTO task_interventions(id, flow_id, kind, origin, step, attempt, dedupe_key, created_at)
        VALUES(?1,?2,?3,?4,?5,(SELECT attempts FROM flow_steps WHERE flow_id=?2 AND position=?5),?6,strftime('%Y-%m-%d %H:%M:%S','now'))",
        params![uuid::Uuid::new_v4().to_string(), flow, kind, origin, step, dedupe]).map(|n| n > 0).unwrap_or(false)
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
            INSERT INTO flows VALUES('f'); INSERT INTO flow_steps VALUES('f',1,2);").unwrap();
        ensure(&db).unwrap();
        db
    }

    #[test]
    fn starting_again_keeps_the_first_start_time_and_the_rows() {
        let db = db();
        let first = since_in(&db).unwrap();
        db.execute("UPDATE app_state SET value='2020-01-01 00:00:00' WHERE key=?1", [SINCE_KEY]).unwrap();
        assert!(record_in(&db, "f", "steering", "human", Some(1), None));
        ensure(&db).unwrap();
        ensure(&db).unwrap();
        assert_eq!(since_in(&db).as_deref(), Some("2020-01-01 00:00:00"), "a restart never moves the start (it would claim a complete history that does not exist)");
        assert_eq!(db.query_row("SELECT COUNT(*) FROM task_interventions", [], |r| r.get::<_, i64>(0)).unwrap(), 1);
        assert_eq!(first.len(), 19);
    }

    #[test]
    fn an_event_carries_its_step_and_attempt_and_a_repeated_key_is_one_event() {
        let db = db();
        assert!(record_in(&db, "f", "steering", "human", Some(1), None));
        assert!(record_in(&db, "f", "steering", "human", Some(1), None), "two indications are two events");
        assert!(record_in(&db, "f", "planApproval", "human", None, Some("plan:p1")));
        assert!(!record_in(&db, "f", "planApproval", "human", None, Some("plan:p1")), "the same fact reported twice is stored once");
        let (step, attempt): (Option<i64>, Option<i64>) = db.query_row("SELECT step, attempt FROM task_interventions WHERE kind='steering' LIMIT 1", [], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
        assert_eq!((step, attempt), (Some(1), Some(2)));
        let (step, attempt): (Option<i64>, Option<i64>) = db.query_row("SELECT step, attempt FROM task_interventions WHERE kind='planApproval'", [], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
        assert_eq!((step, attempt), (None, None), "an event about the whole task has no step");
    }

    #[test]
    fn recording_never_fails_the_caller_and_deleting_the_flow_removes_its_events() {
        let db = db();
        assert!(!record_in(&db, "missing", "steering", "human", None, None), "an unknown flow is refused quietly");
        assert!(!record_in(&db, "f", "steering", "robot", None, None), "an unknown origin is refused quietly");
        record_in(&db, "f", "stop", "human", None, None);
        db.execute("DELETE FROM flows WHERE id='f'", []).unwrap();
        assert_eq!(db.query_row("SELECT COUNT(*) FROM task_interventions", [], |r| r.get::<_, i64>(0)).unwrap(), 0);
    }
}
