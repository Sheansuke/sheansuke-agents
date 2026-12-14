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

pub(super) fn activity_in(db: &Connection) -> io::Result<Value> {
    let mut rows: Vec<Value> = Vec::new();
    let mut truncated = false;
    {
        let mut q = db.prepare("SELECT m.created_at, c.department_id, d.name, m.agent_id, m.agent_name, m.run, c.kind = 'private', a.id IS NULL FROM messages m JOIN conversations c ON c.id = m.conversation_id LEFT JOIN departments d ON d.id = c.department_id LEFT JOIN agents a ON a.id = m.agent_id WHERE m.role = 'assistant' AND m.flow_id IS NULL AND m.run IS NOT NULL ORDER BY m.rowid DESC LIMIT ?1").map_err(db_err)?;
        let found = q.query_map([MAX_ROWS], |r| Ok((r.get::<_, String>(0)?, r.get::<_, Option<String>>(1)?, r.get::<_, Option<String>>(2)?, r.get::<_, String>(3)?, r.get::<_, String>(4)?, r.get::<_, String>(5)?, r.get::<_, Option<bool>>(6)?.unwrap_or(false), r.get::<_, bool>(7)?))).map_err(db_err)?;
        let mut count = 0;
        for item in found {
            let (at, dept, dept_name, agent, name, run, private, deleted) = item.map_err(db_err)?;
            count += 1;
            let place = Place { department_id: dept, department_name: dept_name, department_from: if private { "current" } else { "ran" } };
            if let Some(record) = run_record::from_json(Some(&run)) { rows.push(row("chat", &at, place, agent, name, deleted, &record)); }
        }
        truncated |= count >= MAX_ROWS;
    }
    {
        let mut q = db.prepare("SELECT COALESCE(s.finished_at, s.started_at, f.updated_at), f.department_id, d.name, s.agent_id, s.agent_name, s.run, a.id IS NULL FROM flow_steps s JOIN flows f ON f.id = s.flow_id LEFT JOIN departments d ON d.id = f.department_id LEFT JOIN agents a ON a.id = s.agent_id WHERE s.run IS NOT NULL ORDER BY COALESCE(s.finished_at, s.started_at, f.updated_at) DESC LIMIT ?1").map_err(db_err)?;
        let found = q.query_map([MAX_ROWS], |r| Ok((r.get::<_, String>(0)?, r.get::<_, Option<String>>(1)?, r.get::<_, Option<String>>(2)?, r.get::<_, String>(3)?, r.get::<_, String>(4)?, r.get::<_, String>(5)?, r.get::<_, bool>(6)?))).map_err(db_err)?;
        let mut count = 0;
        for item in found {
            let (at, dept, dept_name, agent, name, run, deleted) = item.map_err(db_err)?;
            count += 1;
            let place = Place { department_id: dept, department_name: dept_name, department_from: "ran" };
            if let Some(record) = run_record::from_json(Some(&run)) { rows.push(row("flow", &at, place, agent, name, deleted, &record)); }
        }
        truncated |= count >= MAX_ROWS;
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
}
