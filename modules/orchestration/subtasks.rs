//! Subtasks of a plan step: the checklist the coordinator wrote, the user reviewed before approving, and what the agent REPORTED.
//!
//! The checklist is `Task.subtasks` of the plan (plan_store.rs). When the plan is approved each step keeps it in its own task JSON
//! (`flow_steps.task.subtasks`: `[{"id": 1, "text": "…"}]`), so it is frozen: nothing edits it while the flow runs. The agent reports
//! each item with the `report_subtask` tool of the file gate (gate.rs); the report is a row of `subtask_reports` for the step's
//! CURRENT attempt, so a retry starts with a clean checklist. Nothing is ever inferred: an item the agent did not report stays
//! "pending" while its step works and becomes "notReported" when the step ends, never "done".
//!
//! Errors the agent sees carry a stable `subtask.*` code and an English message.
use super::flow_store::{self, Flow, Step};
use rusqlite::{Connection, params};
use serde_json::{json, Value};
use std::{collections::HashMap, io};

/// Longest note an agent can attach to a report (characters).
pub(super) const MAX_NOTE_CHARS: usize = 300;

fn db_err(e: rusqlite::Error) -> io::Error { io::Error::other(e) }
fn agent_err(code: &str, why: &str) -> io::Error { io::Error::other(format!("subtask.{code}: {why}")) }

/// The checklist of a step's task: (id, text) in order. Empty when the task has none (or the flow has no plan).
pub(super) fn items_of(task: Option<&Value>) -> Vec<(i64, String)> {
    task.and_then(|t| t["subtasks"].as_array()).map(|list| list.iter().filter_map(|s| Some((s["id"].as_i64()?, s["text"].as_str()?.to_owned()))).collect()).unwrap_or_default()
}

/// An agent reports one item of its own step's checklist. Only a step that is running can report ("subtask.notRunning"), only an item
/// of this step ("subtask.unknown") and only "done" or "failed" ("subtask.invalidStatus"). Reporting again replaces the earlier report
/// of the same attempt. Returns the line the agent reads.
pub(super) fn report_in(db: &Connection, flow: &str, position: i64, subtask: i64, status: &str, note: &str) -> io::Result<String> {
    if !matches!(status, "done" | "failed") { return Err(agent_err("invalidStatus", "\"status\" is \"done\" or \"failed\"")); }
    let (step_status, attempts, task): (String, i64, Option<String>) = db.query_row("SELECT status, attempts, task FROM flow_steps WHERE flow_id=?1 AND position=?2", params![flow, position], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
        .map_err(|_| agent_err("notFound", "this step does not exist"))?;
    if step_status != "running" { return Err(agent_err("notRunning", "your step is not running, so nothing can be reported now")); }
    let task: Option<Value> = task.and_then(|t| serde_json::from_str(&t).ok());
    let items = items_of(task.as_ref());
    if items.is_empty() { return Err(agent_err("none", "your task has no subtasks to report")); }
    if !items.iter().any(|(id, _)| *id == subtask) { return Err(agent_err("unknown", &format!("there is no subtask {subtask} in your task (valid ids: {})", items.iter().map(|(id, _)| id.to_string()).collect::<Vec<_>>().join(", ")))); }
    let note: String = note.chars().filter(|c| !c.is_control() || *c == '\n').collect::<String>().trim().chars().take(MAX_NOTE_CHARS).collect();
    db.execute("INSERT INTO subtask_reports(flow_id, position, attempt, subtask, status, note) VALUES(?1,?2,?3,?4,?5,?6)
        ON CONFLICT(flow_id, position, attempt, subtask) DO UPDATE SET status=excluded.status, note=excluded.note, reported_at=CURRENT_TIMESTAMP",
        params![flow, position, attempts, subtask, status, Some(note).filter(|n| !n.is_empty())]).map_err(db_err)?;
    let reported: i64 = db.query_row("SELECT COUNT(*) FROM subtask_reports WHERE flow_id=?1 AND position=?2 AND attempt=?3", params![flow, position, attempts], |r| r.get(0)).map_err(db_err)?;
    flow_store::touch(db, flow)?;
    Ok(format!("Recorded: subtask {subtask} is {status}. {reported} of {} subtasks reported.", items.len()))
}
pub(super) fn report(flow: &str, position: i64, subtask: i64, status: &str, note: &str) -> io::Result<String> { report_in(&flow_store::db()?, flow, position, subtask, status, note) }

/// What the user sees for the checklist of one step: every item with its state. `pending`: the step has not ended and the item is not
/// reported; `notReported`: the step ended (or never ran) without a report for it; `done` / `failed`: the agent said so.
pub(super) fn views(step: &Step, reports: &HashMap<i64, (String, Option<String>, String)>) -> Vec<Value> {
    let ended = matches!(step.status.as_str(), "done" | "failed" | "skipped" | "stopped");
    items_of(step.task.as_ref()).into_iter().map(|(id, text)| match reports.get(&id) {
        Some((state, note, at)) => json!({"id": id, "text": text, "state": state, "note": note, "reportedAt": at}),
        None => json!({"id": id, "text": text, "state": if ended { "notReported" } else { "pending" }, "note": null, "reportedAt": null}),
    }).collect()
}

/// The reports of the current attempt of every step of a flow: position → subtask → (status, note, time).
pub(super) fn reports_in(db: &Connection, flow: &Flow) -> io::Result<HashMap<i64, HashMap<i64, (String, Option<String>, String)>>> {
    let mut out: HashMap<i64, HashMap<i64, (String, Option<String>, String)>> = HashMap::new();
    let mut q = db.prepare("SELECT r.position, r.subtask, r.status, r.note, r.reported_at FROM subtask_reports r JOIN flow_steps s ON s.flow_id=r.flow_id AND s.position=r.position AND s.attempts=r.attempt WHERE r.flow_id=?1").map_err(db_err)?;
    let rows = q.query_map([&flow.id], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?, r.get::<_, String>(2)?, r.get::<_, Option<String>>(3)?, r.get::<_, String>(4)?))).map_err(db_err)?;
    for row in rows { let (position, subtask, status, note, at) = row.map_err(db_err)?; out.entry(position).or_default().insert(subtask, (status, note, at)); }
    Ok(out)
}

/// The checklist block of a step's instruction (empty when the task has none).
pub(super) fn instruction(items: &[(i64, String)], es: bool) -> String {
    if items.is_empty() { return String::new(); }
    let list = items.iter().map(|(id, text)| format!("{id}. {text}")).collect::<Vec<_>>().join("\n");
    if es { format!("\n\nSubtareas de tu tarea (checklist aprobado por el usuario; no la cambies):\n{list}\nDespués de terminar o abandonar CADA subtarea, llama a la herramienta report_subtask con su número y status \"done\" o \"failed\" (con una nota breve si falló). Informa solo lo que de verdad hiciste: una subtarea sin informar se muestra como «sin informar», que es mejor que un «hecha» falso.") }
    else { format!("\n\nSubtasks of your task (checklist approved by the user; do not change it):\n{list}\nAfter you finish or give up EACH subtask, call the tool report_subtask with its number and status \"done\" or \"failed\" (with a short note if it failed). Report only what you really did: a subtask you do not report shows as \"not reported\", which is better than a false \"done\".") }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn db_with_step(task: Option<Value>, status: &str, attempts: i64) -> Connection {
        let db = Connection::open_in_memory().unwrap();
        db.execute_batch("CREATE TABLE flows(id TEXT PRIMARY KEY, revision INTEGER NOT NULL DEFAULT 1, updated_at TEXT);
            CREATE TABLE flow_steps(flow_id TEXT, position INTEGER, status TEXT, attempts INTEGER, task TEXT, PRIMARY KEY(flow_id, position));
            CREATE TABLE subtask_reports (flow_id TEXT NOT NULL, position INTEGER NOT NULL, attempt INTEGER NOT NULL, subtask INTEGER NOT NULL, status TEXT NOT NULL CHECK(status IN ('done','failed')), note TEXT, reported_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP, PRIMARY KEY(flow_id, position, attempt, subtask));
            INSERT INTO flows(id) VALUES('f');").unwrap();
        db.execute("INSERT INTO flow_steps VALUES('f',1,?1,?2,?3)", params![status, attempts, task.map(|t| t.to_string())]).unwrap();
        db
    }
    fn task() -> Value { json!({"task": "t", "subtasks": [{"id": 1, "text": "uno"}, {"id": 2, "text": "dos"}]}) }

    #[test]
    fn an_agent_reports_only_items_of_its_own_running_step() {
        let db = db_with_step(Some(task()), "running", 1);
        assert!(report_in(&db, "f", 1, 1, "done", "listo").unwrap().contains("1 of 2"));
        assert!(report_in(&db, "f", 1, 1, "failed", "").is_ok(), "reporting again replaces the report");
        assert_eq!(db.query_row("SELECT status FROM subtask_reports WHERE subtask=1", [], |r| r.get::<_, String>(0)).unwrap(), "failed");
        for (id, status, code) in [(3, "done", "subtask.unknown"), (1, "maybe", "subtask.invalidStatus")] {
            assert!(report_in(&db, "f", 1, id, status, "").unwrap_err().to_string().contains(code), "{code}");
        }
        assert!(report_in(&db, "f", 9, 1, "done", "").unwrap_err().to_string().contains("subtask.notFound"));
        let ended = db_with_step(Some(task()), "done", 1);
        assert!(report_in(&ended, "f", 1, 1, "done", "").unwrap_err().to_string().contains("subtask.notRunning"));
        let none = db_with_step(Some(json!({"task": "t"})), "running", 1);
        assert!(report_in(&none, "f", 1, 1, "done", "").unwrap_err().to_string().contains("subtask.none"));
    }

    #[test]
    fn a_retry_starts_with_a_clean_checklist_and_unreported_items_are_never_done() {
        let db = db_with_step(Some(task()), "running", 1);
        report_in(&db, "f", 1, 1, "done", "").unwrap();
        db.execute("UPDATE flow_steps SET attempts=2 WHERE position=1", []).unwrap();
        let counted: i64 = db.query_row("SELECT COUNT(*) FROM subtask_reports r JOIN flow_steps s ON s.flow_id=r.flow_id AND s.position=r.position AND s.attempts=r.attempt", [], |r| r.get(0)).unwrap();
        assert_eq!(counted, 0, "the first attempt's report no longer counts");
        let step = |status: &str| Step { position: 1, stage: 1, agent_id: "a".into(), agent_name: "a".into(), provider: "claude".into(), runtime: None, status: status.into(), result: None, summary: None, error: None, snapshot: None, steering: String::new(), task: Some(task()), attempts: 1, started_at: None, finished_at: None };
        let reports = HashMap::from([(1, ("done".to_owned(), None, "t".to_owned()))]);
        let state = |v: &[Value], i: usize| v[i]["state"].as_str().unwrap().to_owned();
        let working = views(&step("running"), &reports);
        assert_eq!((state(&working, 0), state(&working, 1)), ("done".into(), "pending".into()));
        let ended = views(&step("done"), &reports);
        assert_eq!((state(&ended, 0), state(&ended, 1)), ("done".into(), "notReported".into()), "ending without a report never marks it done");
    }

    #[test]
    fn the_instruction_lists_the_items_by_number() {
        assert_eq!(instruction(&[], false), "");
        let text = instruction(&[(1, "uno".into()), (2, "dos".into())], false);
        assert!(text.contains("1. uno\n2. dos") && text.contains("report_subtask") && instruction(&[(1, "uno".into())], true).contains("sin informar"));
    }
}
