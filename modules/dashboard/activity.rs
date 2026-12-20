//! Dashboard activity (read only): the run details the app already keeps, listed so the UI can total them by period,
//! provider, model, agent and department. Nothing new is stored and nothing is estimated.
//!
//! What exists, and so what this can and cannot say:
//! - `messages.run`: a direct-chat reply that was saved (successful live replies only; a failed direct turn leaves no row).
//! - `flow_steps.run`: the LATEST attempt of a flow step, success or failure (a retry replaces the earlier attempt).
//! - Replies from before run details existed, simulated turns and anything deleted with its chat or agent are absent.
//! The counts of what is missing (`coverage`) travel with the rows so the screen can say so instead of implying a complete history.
use std::io;
use rusqlite::Connection;
use serde_json::{json, Value};

use super::run_record::{self, RunRecord};

/// Rows kept per source, newest first. `truncated` tells the UI the history is longer than this.
const MAX_ROWS: i64 = 5000;

/// Flow steps with run details, newest first. A step is dated by when it ended, else when it started, else (rows that
/// never got either, which only very old data can be) by the flow's last update. The first form of that date is an
/// expression of the step's own columns, so a partial expression index can serve the sort; the third belongs to another
/// table and would force sorting every step. The two cases are therefore two bounded branches (each at most `?1` rows)
/// whose union is cut to the newest `?1`. Ties on the date keep the later-written step first: each branch carries the step's rowid (column 7, not read by Rust) and the outer ORDER BY repeats the tie-break, so it also holds between the two branches.
/// Each WHERE repeats its index's condition exactly (`flow_steps_run_recent` / `flow_steps_run_undated`) so the planner can
/// use it; without the index (a bare test schema, a database not yet prepared) the same query still runs, just slower.
const FLOW_ROWS: &str = "SELECT * FROM (
        SELECT COALESCE(s.finished_at, s.started_at) AS at, f.department_id, d.name, s.agent_id, s.agent_name, s.run, a.id IS NULL, s.rowid AS rid
        FROM flow_steps s JOIN flows f ON f.id = s.flow_id LEFT JOIN departments d ON d.id = f.department_id LEFT JOIN agents a ON a.id = s.agent_id
        WHERE s.run IS NOT NULL AND COALESCE(s.finished_at, s.started_at) IS NOT NULL
        ORDER BY COALESCE(s.finished_at, s.started_at) DESC, s.rowid DESC LIMIT ?1)
    UNION ALL SELECT * FROM (
        SELECT f.updated_at AS at, f.department_id, d.name, s.agent_id, s.agent_name, s.run, a.id IS NULL, s.rowid AS rid
        FROM flow_steps s JOIN flows f ON f.id = s.flow_id LEFT JOIN departments d ON d.id = f.department_id LEFT JOIN agents a ON a.id = s.agent_id
        WHERE s.run IS NOT NULL AND s.finished_at IS NULL AND s.started_at IS NULL
        ORDER BY f.updated_at DESC, s.rowid DESC LIMIT ?1)
    ORDER BY at DESC, rid DESC LIMIT ?1";

/// Indexes that keep this screen fast on a long history. All partial, so they only hold the rows the screen reads, and all
/// created with `IF NOT EXISTS` (no schema version: an older build opens the database and ignores them). The two
/// "without details" ones hold only rows from before run details existed (and simulated or interrupted ones), so they stay
/// small as new work always carries details.
const INDEXES: [&str; 5] = [
    // Newest flow steps with details: serves `FLOW_ROWS`'s ORDER BY without sorting every step.
    "CREATE INDEX IF NOT EXISTS flow_steps_run_recent ON flow_steps(COALESCE(finished_at, started_at)) WHERE run IS NOT NULL AND COALESCE(finished_at, started_at) IS NOT NULL",
    // Steps with details and no date at all: the rare branch that is dated by its flow.
    "CREATE INDEX IF NOT EXISTS flow_steps_run_undated ON flow_steps(flow_id) WHERE run IS NOT NULL AND finished_at IS NULL AND started_at IS NULL",
    // Newest direct-chat replies with details, read in write order without walking the user and flow messages between them.
    "CREATE INDEX IF NOT EXISTS messages_direct_runs ON messages(role) WHERE role = 'assistant' AND flow_id IS NULL AND run IS NOT NULL",
    // Coverage counts. Their WHERE is repeated word for word in the two COUNT queries of `activity_limited`.
    "CREATE INDEX IF NOT EXISTS messages_live_without_run ON messages(created_at) WHERE role = 'assistant' AND mode = 'live' AND flow_id IS NULL AND run IS NULL",
    "CREATE INDEX IF NOT EXISTS flow_steps_ended_without_run ON flow_steps(flow_id) WHERE status IN ('done','failed') AND run IS NULL",
];

/// Creates the activity indexes. Safe on new, old and already prepared databases, and on every start. The columns they use
/// (`run`, `started_at`, `finished_at`, `flow_id`) must exist, so this runs after the run columns are added.
pub(super) fn ensure_indexes(db: &Connection) -> io::Result<()> {
    for sql in INDEXES { db.execute_batch(sql).map_err(db_err)?; }
    Ok(())
}

fn db_err(e: rusqlite::Error) -> io::Error { io::Error::other(e) }
/// SQLite's "YYYY-MM-DD HH:MM:SS" (UTC) as an ISO instant the browser parses the same everywhere.
fn iso(at: &str) -> String { format!("{}Z", at.trim().replacen(' ', "T", 1)) }

/// Where a row's department comes from. `ran`: the flow or department chat it ran in (stored). `current`: a private chat, which
/// moves with its agent, so the reply counts under the agent's current department, not necessarily where it ran.
struct Place { department_id: Option<String>, department_name: Option<String>, department_from: &'static str }

fn row(source: &str, at: &str, place: Place, agent_id: String, agent_name: String, agent_deleted: bool, record: &RunRecord) -> Value {
    let usage = record.usage.as_ref().map(|u| json!({"input": u.input, "output": u.output, "cacheRead": u.cache_read, "cacheWrite": u.cache_write, "derived": u.derived}));
    json!({
        "source": source, "at": iso(at), "departmentId": place.department_id, "departmentName": place.department_name, "departmentFrom": place.department_from,
        "agentId": agent_id, "agentName": agent_name, "agentDeleted": agent_deleted,
        "provider": record.provider, "runtime": record.runtime, "model": record.reported_model.clone().or_else(|| record.requested_model.clone()),
        "ok": record.ok, "elapsedMs": record.elapsed_ms, "usage": usage,
    })
}

pub(super) fn activity_in(db: &Connection) -> io::Result<Value> { activity_limited(db, MAX_ROWS) }

fn activity_limited(db: &Connection, max_rows: i64) -> io::Result<Value> {
    let mut rows: Vec<Value> = Vec::new();
    let mut truncated = false;
    {
        let mut q = db.prepare("SELECT m.created_at, c.department_id, d.name, m.agent_id, m.agent_name, m.run, c.kind = 'private', a.id IS NULL FROM messages m JOIN conversations c ON c.id = m.conversation_id LEFT JOIN departments d ON d.id = c.department_id LEFT JOIN agents a ON a.id = m.agent_id WHERE m.role = 'assistant' AND m.flow_id IS NULL AND m.run IS NOT NULL ORDER BY m.rowid DESC LIMIT ?1").map_err(db_err)?;
        let found = q.query_map([max_rows], |r| Ok((r.get::<_, String>(0)?, r.get::<_, Option<String>>(1)?, r.get::<_, Option<String>>(2)?, r.get::<_, String>(3)?, r.get::<_, String>(4)?, r.get::<_, String>(5)?, r.get::<_, Option<bool>>(6)?.unwrap_or(false), r.get::<_, bool>(7)?))).map_err(db_err)?;
        let mut count = 0;
        for item in found {
            let (at, dept, dept_name, agent, name, run, private, deleted) = item.map_err(db_err)?;
            count += 1;
            let place = Place { department_id: dept, department_name: dept_name, department_from: if private { "current" } else { "ran" } };
            if let Some(record) = run_record::from_json(Some(&run)) { rows.push(row("chat", &at, place, agent, name, deleted, &record)); }
        }
        truncated |= count >= max_rows;
    }
    {
        let mut q = db.prepare(FLOW_ROWS).map_err(db_err)?;
        let found = q.query_map([max_rows], |r| Ok((r.get::<_, String>(0)?, r.get::<_, Option<String>>(1)?, r.get::<_, Option<String>>(2)?, r.get::<_, String>(3)?, r.get::<_, String>(4)?, r.get::<_, String>(5)?, r.get::<_, bool>(6)?))).map_err(db_err)?;
        let mut count = 0;
        for item in found {
            let (at, dept, dept_name, agent, name, run, deleted) = item.map_err(db_err)?;
            count += 1;
            let place = Place { department_id: dept, department_name: dept_name, department_from: "ran" };
            if let Some(record) = run_record::from_json(Some(&run)) { rows.push(row("flow", &at, place, agent, name, deleted, &record)); }
        }
        truncated |= count >= max_rows;
    }
    let chat_without: i64 = db.query_row("SELECT COUNT(*) FROM messages WHERE role = 'assistant' AND mode = 'live' AND flow_id IS NULL AND run IS NULL", [], |r| r.get(0)).map_err(db_err)?;
    let steps_without: i64 = db.query_row("SELECT COUNT(*) FROM flow_steps WHERE status IN ('done','failed') AND run IS NULL", [], |r| r.get(0)).map_err(db_err)?;
    rows.sort_by(|a, b| b["at"].as_str().cmp(&a["at"].as_str()));
    Ok(json!({"rows": rows, "coverage": {"chatRepliesWithoutDetails": chat_without, "flowStepsWithoutDetails": steps_without, "truncated": truncated}}))
}

pub(super) fn activity() -> io::Result<Value> { activity_in(&super::chat_storage::open()?) }

#[cfg(test)]
mod tests {
    use super::*;

    fn db() -> Connection {
        let db = Connection::open_in_memory().unwrap();
        db.execute_batch("CREATE TABLE departments(id TEXT PRIMARY KEY, name TEXT);
            CREATE TABLE agents(id TEXT PRIMARY KEY, name TEXT);
            CREATE TABLE conversations(id TEXT PRIMARY KEY, department_id TEXT, kind TEXT);
            CREATE TABLE messages(id TEXT PRIMARY KEY, conversation_id TEXT, role TEXT, agent_id TEXT, agent_name TEXT, mode TEXT, flow_id TEXT, created_at TEXT, run TEXT);
            CREATE TABLE flows(id TEXT PRIMARY KEY, department_id TEXT, updated_at TEXT);
            CREATE TABLE flow_steps(flow_id TEXT, position INTEGER, agent_id TEXT, agent_name TEXT, status TEXT, started_at TEXT, finished_at TEXT, run TEXT);
            INSERT INTO departments VALUES('d','Dev'); INSERT INTO agents VALUES('a','Ana'); INSERT INTO conversations VALUES('c','d','general'); INSERT INTO flows VALUES('f','d','2026-01-03 10:00:00');").unwrap();
        db
    }
    const OK: &str = r#"{"provider":"claude","ok":true,"elapsedMs":900,"reportedModel":"claude-x","usage":{"input":10,"output":5,"derived":false}}"#;
    const FAILED: &str = r#"{"provider":"codex","ok":false,"elapsedMs":50,"requestedModel":"gpt-x"}"#;

    #[test]
    fn lists_saved_runs_with_their_gaps_and_never_invents_usage() {
        let db = db();
        db.execute("INSERT INTO messages VALUES('m1','c','assistant','a','Ana','live',NULL,'2026-01-01 08:00:00',?1)", [OK]).unwrap();
        db.execute("INSERT INTO messages VALUES('m2','c','assistant','a','Ana','live',NULL,'2026-01-01 09:00:00',NULL)", []).unwrap();
        db.execute("INSERT INTO messages VALUES('m3','c','assistant','a','Ana','simulated',NULL,'2026-01-01 09:30:00',NULL)", []).unwrap();
        db.execute("INSERT INTO flow_steps VALUES('f',1,'b','Beto','failed','2026-01-03 09:00:00','2026-01-03 09:05:00',?1)", [FAILED]).unwrap();
        db.execute("INSERT INTO flow_steps VALUES('f',2,'b','Beto','done','2026-01-03 09:06:00','2026-01-03 09:07:00',NULL)", []).unwrap();
        let out = activity_in(&db).unwrap();
        let rows = out["rows"].as_array().unwrap();
        assert_eq!(rows.len(), 2, "only turns with details are listed");
        assert_eq!((rows[0]["source"].as_str(), rows[0]["ok"].as_bool(), rows[0]["model"].as_str()), (Some("flow"), Some(false), Some("gpt-x")), "newest first, a failed step counts as failed");
        assert!(rows[0]["usage"].is_null(), "no reported usage stays null");
        assert_eq!((rows[1]["at"].as_str(), rows[1]["departmentName"].as_str(), rows[1]["usage"]["output"].as_u64()), (Some("2026-01-01T08:00:00Z"), Some("Dev"), Some(5)));
        assert_eq!((rows[0]["agentDeleted"].as_bool(), rows[0]["departmentFrom"].as_str()), (Some(true), Some("ran")), "Beto has no agent row: deleted");
        assert_eq!((rows[1]["agentDeleted"].as_bool(), rows[1]["departmentFrom"].as_str()), (Some(false), Some("ran")));
        assert_eq!((out["coverage"]["chatRepliesWithoutDetails"].as_i64(), out["coverage"]["flowStepsWithoutDetails"].as_i64(), out["coverage"]["truncated"].as_bool()), (Some(1), Some(1), Some(false)), "simulated replies are not counted as missing");
    }

    #[test]
    fn a_private_chat_counts_under_the_agents_current_department() {
        let db = db();
        db.execute_batch("INSERT INTO departments VALUES('o','Ops'); INSERT INTO conversations VALUES('p','o','private');").unwrap();
        db.execute("INSERT INTO messages VALUES('m1','p','assistant','a','Ana','live',NULL,'2026-01-01 08:00:00',?1)", [OK]).unwrap();
        let out = activity_in(&db).unwrap();
        let row = &out["rows"][0];
        assert_eq!((row["departmentId"].as_str(), row["departmentFrom"].as_str(), row["agentDeleted"].as_bool()), (Some("o"), Some("current"), Some(false)));
    }
    // ---- Real schema: the sorted-flow query and the indexes behind this screen ----

    /// What the screen ran before `FLOW_ROWS`, kept to prove the new query returns the same rows.
    const PREVIOUS_FLOW_ROWS: &str = "SELECT COALESCE(s.finished_at, s.started_at, f.updated_at), f.department_id, d.name, s.agent_id, s.agent_name, s.run, a.id IS NULL FROM flow_steps s JOIN flows f ON f.id = s.flow_id LEFT JOIN departments d ON d.id = f.department_id LEFT JOIN agents a ON a.id = s.agent_id WHERE s.run IS NOT NULL ORDER BY COALESCE(s.finished_at, s.started_at, f.updated_at) DESC LIMIT ?1";

    fn real_db() -> Connection {
        let mut db = Connection::open_in_memory().unwrap();
        db.execute_batch("PRAGMA foreign_keys=ON;").unwrap();
        super::super::chat_storage::prepare(&mut db).unwrap();
        db.execute_batch("INSERT INTO conversations(id,department_id,kind,agent_id,title) VALUES('c','default','general',NULL,'c');").unwrap();
        db
    }
    fn flow(db: &Connection, id: &str, updated_at: &str) {
        db.execute("INSERT INTO flows(id,department_id,conversation_id,mode,language,request,status,updated_at) VALUES(?1,'default','c','live','en','r','done',?2)", [id, updated_at]).unwrap();
    }
    fn step(db: &Connection, flow: &str, position: i64, started: Option<&str>, finished: Option<&str>, run: Option<&str>) {
        db.execute("INSERT INTO flow_steps(flow_id,position,agent_id,agent_name,provider,status,started_at,finished_at,run) VALUES(?1,?2,'ghost','Ghost','codex','done',?3,?4,?5)", rusqlite::params![flow, position, started, finished, run]).unwrap();
    }
    fn previous(db: &Connection, limit: i64) -> Vec<(String, String)> {
        let mut q = db.prepare(PREVIOUS_FLOW_ROWS).unwrap();
        q.query_map([limit], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(5)?))).unwrap().map(|x| x.unwrap()).collect()
    }
    fn current(db: &Connection, limit: i64) -> Vec<(String, String)> {
        let mut q = db.prepare(FLOW_ROWS).unwrap();
        q.query_map([limit], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(5)?))).unwrap().map(|x| x.unwrap()).collect()
    }
    fn mark(n: u32) -> String { format!(r#"{{"provider":"codex","ok":true,"elapsedMs":{n}}}"#) }

    #[test]
    fn flow_rows_match_the_previous_query_with_missing_dates_ties_and_old_rows() {
        let db = real_db();
        flow(&db, "f1", "2026-02-01 12:00:00");
        flow(&db, "f2", "2026-02-02 12:00:00");
        // Finished, only started, undated (dated by its flow), no details (never listed), and a pair of equal dates.
        step(&db, "f1", 1, Some("2026-02-01 09:00:00"), Some("2026-02-01 09:05:00"), Some(&mark(1)));
        step(&db, "f1", 2, Some("2026-02-01 10:00:00"), None, Some(&mark(2)));
        step(&db, "f1", 3, None, None, Some(&mark(3)));
        step(&db, "f1", 4, Some("2026-02-01 11:00:00"), Some("2026-02-01 11:30:00"), None);
        step(&db, "f2", 1, Some("2026-02-01 08:00:00"), Some("2026-02-01 09:05:00"), Some(&mark(4)));
        step(&db, "f2", 2, None, Some("2026-02-01 10:00:00"), Some(&mark(5)));
        step(&db, "f2", 3, None, None, Some(&mark(6)));
        let key = |mut v: Vec<(String, String)>| { v.sort(); v };
        assert_eq!(key(current(&db, 5000)), key(previous(&db, 5000)), "the same rows with the same dates");
        let dates: Vec<String> = current(&db, 5000).into_iter().map(|(at, _)| at).collect();
        assert_eq!(dates, previous(&db, 5000).into_iter().map(|(at, _)| at).collect::<Vec<_>>(), "the same chronological order");
        assert!(dates.windows(2).all(|w| w[0] >= w[1]), "newest first");
        assert_eq!(dates.len(), 6, "a step without details is not a row");
        assert!(dates.contains(&"2026-02-01 12:00:00".to_string()) && dates.contains(&"2026-02-02 12:00:00".to_string()), "undated steps use their flow's date");
        // The limit keeps the newest rows from both branches, whichever branch they come from.
        assert_eq!(current(&db, 3).into_iter().map(|(at, _)| at).collect::<Vec<_>>(), previous(&db, 3).into_iter().map(|(at, _)| at).collect::<Vec<_>>());
    }

    #[test]
    fn flow_rows_keep_the_newest_across_both_branches_and_break_date_ties_by_write_order() {
        let db = real_db();
        flow(&db, "f1", "2026-03-01 00:00:00");
        for p in 1..=4 { step(&db, "f1", p, None, Some("2026-03-01 10:00:00"), Some(&mark(p as u32))); }
        step(&db, "f1", 5, None, None, Some(&mark(50)));
        let top = current(&db, 2);
        assert_eq!(top[0].0, "2026-03-01 10:00:00", "the undated step is dated by its flow: 00:00 is older than the ties");
        let runs: Vec<_> = current(&db, 4).into_iter().map(|(_, run)| run).collect();
        assert_eq!(runs, vec![mark(4), mark(3), mark(2), mark(1)], "equal dates: the step written last first, every time");
        assert_eq!(top.iter().map(|(_, run)| run.clone()).collect::<Vec<_>>(), vec![mark(4), mark(3)]);
        let out = activity_limited(&db, 2).unwrap();
        assert_eq!((out["rows"].as_array().unwrap().len(), out["coverage"]["truncated"].as_bool()), (2, Some(true)), "a longer history is reported as truncated");
    }

    #[test]
    fn a_date_tie_between_the_two_branches_keeps_the_step_written_last_first_and_the_limit_cuts_it() {
        let db = real_db();
        flow(&db, "f1", "2026-04-01 10:00:00");
        // Same effective date from two branches: a dated step, then (written later) a step dated by its flow.
        step(&db, "f1", 1, None, Some("2026-04-01 10:00:00"), Some(&mark(1)));
        step(&db, "f1", 2, None, None, Some(&mark(2)));
        assert_eq!(current(&db, 5000).into_iter().map(|(_, run)| run).collect::<Vec<_>>(), vec![mark(2), mark(1)], "the later write wins the tie");
        assert_eq!(current(&db, 1), vec![("2026-04-01 10:00:00".to_string(), mark(2))], "a limit that cuts the tie keeps the later write");
        // And the other way round: the undated step written first, the dated one later.
        flow(&db, "f2", "2026-04-02 10:00:00");
        step(&db, "f2", 1, None, None, Some(&mark(3)));
        step(&db, "f2", 2, None, Some("2026-04-02 10:00:00"), Some(&mark(4)));
        assert_eq!(current(&db, 2).into_iter().map(|(_, run)| run).collect::<Vec<_>>(), vec![mark(4), mark(3)]);
        assert_eq!(current(&db, 1).into_iter().map(|(_, run)| run).collect::<Vec<_>>(), vec![mark(4)]);
    }

    #[test]
    fn the_flow_query_also_runs_on_a_database_without_the_indexes() {
        let db = real_db();
        for name in ["flow_steps_run_recent", "flow_steps_run_undated", "messages_direct_runs", "messages_live_without_run", "flow_steps_ended_without_run"] { db.execute_batch(&format!("DROP INDEX {name}")).unwrap(); }
        flow(&db, "f1", "2026-02-01 12:00:00");
        step(&db, "f1", 1, Some("2026-02-01 09:00:00"), Some("2026-02-01 09:05:00"), Some(&mark(1)));
        step(&db, "f1", 2, None, None, Some(&mark(2)));
        assert_eq!(current(&db, 5000).len(), 2);
        assert_eq!(activity_in(&db).unwrap()["rows"].as_array().unwrap().len(), 2);
    }

    #[test]
    fn indexes_are_created_once_on_new_old_and_restarted_databases() {
        let mut db = real_db();
        let count = |db: &Connection| -> i64 { db.query_row("SELECT COUNT(*) FROM sqlite_master WHERE type='index' AND name IN ('flow_steps_run_recent','flow_steps_run_undated','messages_direct_runs','messages_live_without_run','flow_steps_ended_without_run')", [], |r| r.get(0)).unwrap() };
        assert_eq!(count(&db), 5, "a new database has them");
        let version = |db: &Connection| -> i64 { db.pragma_query_value(None, "user_version", |r| r.get(0)).unwrap() };
        let before = version(&db);
        super::super::chat_storage::prepare(&mut db).unwrap();
        super::super::chat_storage::prepare(&mut db).unwrap();
        assert_eq!((count(&db), version(&db)), (5, before), "starting again changes nothing, and no schema version is used");
        // A database made by an earlier build has the tables and the data but not the indexes: they are added with its rows kept.
        flow(&db, "f1", "2026-02-01 12:00:00");
        step(&db, "f1", 1, Some("2026-02-01 09:00:00"), Some("2026-02-01 09:05:00"), Some(&mark(1)));
        for name in ["flow_steps_run_recent", "flow_steps_run_undated", "messages_direct_runs", "messages_live_without_run", "flow_steps_ended_without_run"] { db.execute_batch(&format!("DROP INDEX {name}")).unwrap(); }
        super::super::chat_storage::prepare(&mut db).unwrap();
        assert_eq!(count(&db), 5);
        assert_eq!(current(&db, 5000).len(), 1, "the existing rows are indexed and still read");
    }

    #[test]
    fn the_planner_uses_the_indexes_on_the_screens_queries() {
        let db = real_db();
        let plan = |sql: &str| -> String { let mut q = db.prepare(&format!("EXPLAIN QUERY PLAN {sql}")).unwrap(); q.query_map(rusqlite::params_from_iter(if sql.contains("?1") { vec![5000] } else { vec![] }), |r| r.get::<_, String>(3)).unwrap().map(|x| x.unwrap()).collect::<Vec<_>>().join(" | ") };
        let flows = plan(FLOW_ROWS);
        assert!(flows.contains("flow_steps_run_recent") && flows.contains("flow_steps_run_undated"), "{flows}");
        let steps = plan("SELECT COUNT(*) FROM flow_steps WHERE status IN ('done','failed') AND run IS NULL");
        assert!(steps.contains("flow_steps_ended_without_run"), "{steps}");
        let chat = plan("SELECT COUNT(*) FROM messages WHERE role = 'assistant' AND mode = 'live' AND flow_id IS NULL AND run IS NULL");
        assert!(chat.contains("messages_live_without_run"), "{chat}");
    }

    #[test]
    fn coverage_counts_distinguish_missing_details_from_zero() {
        let db = real_db();
        let empty = activity_in(&db).unwrap();
        assert_eq!((empty["coverage"]["chatRepliesWithoutDetails"].as_i64(), empty["coverage"]["flowStepsWithoutDetails"].as_i64(), empty["rows"].as_array().unwrap().len()), (Some(0), Some(0), 0));
        db.execute_batch("INSERT INTO messages(id,conversation_id,role,agent_id,agent_name,body,mode) VALUES('a','c','assistant','x','X','b','live'),('b','c','assistant','x','X','b','simulated'),('u','c','user','x','X','b','live');").unwrap();
        flow(&db, "f1", "2026-02-01 12:00:00");
        step(&db, "f1", 1, Some("2026-02-01 09:00:00"), Some("2026-02-01 09:05:00"), None);
        db.execute("INSERT INTO flow_steps(flow_id,position,agent_id,agent_name,provider,status) VALUES('f1',2,'x','X','codex','pending')", []).unwrap();
        let out = activity_in(&db).unwrap();
        assert_eq!((out["coverage"]["chatRepliesWithoutDetails"].as_i64(), out["coverage"]["flowStepsWithoutDetails"].as_i64()), (Some(1), Some(1)), "only a finished step or a live reply counts as missing; pending, simulated and user messages do not");
    }
}
