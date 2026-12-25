//! Task history (phase 1 of the department Tasks view): a READ-ONLY view over what already exists.
//!
//! A task is not a new object and nothing here writes. It is
//! - a plan (`plans` row, made by the planning coordinator) together with the flow it started, or
//! - a flow (`flows` row) whose `plan_id` is NULL (the user's message started it directly), or
//! - the request that waits for an answer to the coordinator's question (`plan_blockers`, only while it is pending).
//!
//! The task id of phase 1 is `plan.id` or `flow.id` (`source` says which). A later queue can add a `tasks` table and only change where
//! the id comes from. The status is DERIVED from plan + flow + steps (`derive`), always with the reason and the actions that
//! already exist (`flow/retry|skip|accept|stop`, the plan card, the approval card, Undo). There is no "paused by the user": the
//! engine has no pause command, only Stop, so that state is never shown.
//!
//! Lists carry no step results (up to 16 KB each): only counts and the few columns a row needs. `detail_in` loads the results of one
//! task. Direct chats with one agent (`@agent`) are not flows and do not appear here.
//!
//! Errors the UI shows carry a stable `task.*` code.
use super::flow_store::{self, NO_FILES};
use super::plan_store;
use super::subtasks;
use rusqlite::{Connection, OptionalExtension};
use serde::Serialize;
use serde_json::{json, Value};
use std::{collections::HashMap, io};

pub(super) const DEFAULT_LIMIT: usize = 50;
pub(super) const MAX_LIMIT: usize = 200;
/// Longest title in a list row (characters).
const MAX_TITLE_CHARS: usize = 100;
/// Longest error text kept in a list row.
const MAX_ERROR_CHARS: usize = 400;

fn code(c: &str) -> io::Error { io::Error::other(format!("task.{c}")) }
fn db_err(e: rusqlite::Error) -> io::Error { io::Error::other(e) }

/// An approval a step of this department waits for (in memory, see file_gate::pending): it is live status, not history.
#[derive(Debug, Clone)]
pub(super) struct Waiting { pub flow_id: String, pub agent_id: String, pub agent_name: String, pub op: String, pub path: String, pub command: Option<String> }

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub(super) struct WaitingView { pub agent_name: String, pub op: String, pub path: String, #[serde(skip_serializing_if = "Option::is_none")] pub command: Option<String> }

/// A step that waits for the user's decision (failed, ended without files, or interrupted by a restart).
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub(super) struct PausedStep {
    pub position: i64,
    pub stage: i64,
    pub agent_name: String,
    /// "error", "noFiles" (ended without the files its task asked for) or "interrupted" (the app was closed while it ran).
    pub kind: &'static str,
    pub error: Option<String>,
    /// What continues it, per step: retry and pass on, or retry and continue anyway. "Retry" runs the step again with the original
    /// task and the earlier results; it is never "resume" (the agent's own conversation is not continued).
    pub actions: Vec<&'static str>,
}
fn paused_kind(error: Option<&str>) -> &'static str {
    match error { Some("flow.interrupted") => "interrupted", Some(e) if e == NO_FILES => "noFiles", _ => "error" }
}
fn paused_actions(kind: &str) -> Vec<&'static str> { if kind == "noFiles" { vec!["retry", "accept"] } else { vec!["retry", "skip"] } }

/// The derived state of a task: `status` is the family (pending, running, paused, done, stopped, notRun), `pause` says which
/// pause, `reason` is a stable code the UI words, and `actions` are the existing actions that continue it.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub(super) struct Status { pub status: &'static str, pub pause: Option<&'static str>, pub reason: &'static str, pub actions: Vec<&'static str> }
fn status(status: &'static str, pause: Option<&'static str>, reason: &'static str, actions: &[&'static str]) -> Status { Status { status, pause, reason, actions: actions.to_vec() } }

/// Status of a task from its plan status, its flow status, the steps waiting for a decision and the approvals being waited for.
/// Pure: the table of the design (section 3) lives here and nowhere else.
pub(super) fn derive(plan: Option<&str>, flow: Option<&str>, paused: &[PausedStep], waiting: &[WaitingView]) -> Status {
    match flow {
        Some("running") if !waiting.is_empty() => status("paused", Some("approval"), "approval", &["openApproval"]),
        Some("running") => status("running", None, "running", &["stop"]),
        Some(state @ ("failed" | "interrupted")) => {
            // The first step waiting for a decision (by stage and position) names the pause; every step keeps its own actions.
            let kind = paused.first().map(|p| p.kind).unwrap_or(if state == "interrupted" { "interrupted" } else { "error" });
            let mut actions: Vec<&'static str> = Vec::new();
            for name in ["retry", "skip", "accept"] {
                if paused.iter().any(|p| p.actions.contains(&name)) || (paused.is_empty() && paused_actions(kind).contains(&name)) { actions.push(name); }
            }
            actions.push("stop");
            Status { status: "paused", pause: Some(kind), reason: kind, actions }
        }
        Some("done") => status("done", None, "done", &["viewResult", "undo"]),
        Some("stopped") => status("stopped", None, "stopped", &[]),
        _ => match plan {
            Some("draft") => status("pending", None, "planDraft", &["openPlan"]),
            Some("discarded") => status("notRun", None, "discarded", &[]),
            Some("superseded") => status("notRun", None, "superseded", &[]),
            // Approved, but the flow never appeared (the app closed in between): nothing to continue from here.
            Some("approved" | "running") => status("pending", None, "starting", &[]),
            Some("done") => status("done", None, "done", &[]),
            _ => status("notRun", None, "unknown", &[]),
        },
    }
}
/// A request the coordinator cannot plan until the user answers: nothing ran, so it is neither an approval nor a failure.
fn waiting_answer() -> Status { status("paused", Some("needsAnswer"), "needsAnswer", &["openQuestion"]) }
/// Whether the user should look at the task now: a pause, or a plan waiting for approval.
fn needs_attention(s: &Status) -> bool { s.status == "paused" || s.reason == "planDraft" }

/// One row of the list (and the head of the detail).
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Item {
    /// `plan.id` when the coordinator made a plan, `flow.id` without one, or the blocker's id (`source` "blocker").
    pub id: String,
    pub source: &'static str,
    pub department_id: String,
    pub title: String,
    pub mode: String,
    /// A one-line plan (trivial request): it looks like a normal task, not like a plan card.
    pub direct: bool,
    #[serde(flatten)] pub state: Status,
    pub attention: bool,
    /// Raw error text of the first step waiting for a decision (the UI words known `flow.*` codes).
    pub detail: Option<String>,
    /// What the coordinator asked, for a request that waits for the answer.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub question: Option<String>,
    pub plan_id: Option<String>,
    pub plan_status: Option<String>,
    pub flow_id: Option<String>,
    pub flow_status: Option<String>,
    pub steps_total: i64,
    pub steps_done: i64,
    /// Subtasks of the whole task: how many the plan gave its steps and how many the agents REPORTED done or failed (current attempts only).
    pub subtasks_total: i64,
    pub subtasks_done: i64,
    pub subtasks_failed: i64,
    pub stages: i64,
    pub current_stage: Option<i64>,
    /// Agents working now.
    pub working: Vec<String>,
    pub paused: Vec<PausedStep>,
    pub waiting: Vec<WaitingView>,
    /// Other departments that run a flow now over a folder this department also uses (a warning, never a block).
    pub also_running_in: Vec<String>,
    pub created_at: String,
    pub updated_at: String,
    /// When the flow ended (done or stopped); None while it runs or is paused.
    pub finished_at: Option<String>,
    /// Board only (empty in the list): one light entry per step, so a card can show who works on it and how far it is.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub lanes: Vec<Lane>,
    /// Board only: the outside tool (inbound MCP token name) that sent the request this task answers.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub via: Option<String>,
    /// Board only: the department's display name (the board shows every department).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub department_name: Option<String>,
}

/// One step of a task as a board card shows it: no instruction, no result, no error text.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub(super) struct Lane { pub position: i64, pub stage: i64, pub agent_name: String, pub provider: String, #[serde(skip_serializing_if = "Option::is_none")] pub runtime: Option<String>, pub model: Option<String>, pub status: String }

struct PlanRow { id: String, status: String, goal: String, mode: String, direct: bool, flow_id: Option<String>, created_at: String, updated_at: String, order: i64 }
struct FlowRow { id: String, plan_id: Option<String>, status: String, error: Option<String>, mode: String, request: String, created_at: String, updated_at: String, finished_at: Option<String>, order: i64 }
#[derive(Default)]
struct StepAgg { total: i64, done: i64, stages: i64, current_stage: Option<i64> }

/// The detail keeps the full first non-empty line, including long identifiers.
fn full_title(text: &str) -> String {
    text.lines().map(|l| l.split_whitespace().collect::<Vec<_>>().join(" ")).find(|l| !l.is_empty()).unwrap_or_default()
}
fn title_of(text: &str) -> String {
    let line = full_title(text);
    if line.chars().count() <= MAX_TITLE_CHARS { line } else { format!("{}…", line.chars().take(MAX_TITLE_CHARS - 1).collect::<String>().trim_end()) }
}
fn cut(text: String, max: usize) -> String { if text.chars().count() <= max { text } else { format!("{}…", text.chars().take(max).collect::<String>()) } }

pub(super) fn department_exists(db: &Connection, department: &str) -> io::Result<bool> {
    db.query_row("SELECT EXISTS(SELECT 1 FROM departments WHERE id=?1)", [department], |r| r.get(0)).map_err(db_err)
}

/// Other departments that run a flow right now over a folder this department also has assigned (same folder or one inside the
/// other). Names are returned so the UI can say where.
pub(super) fn also_running_in(db: &Connection, department: &str) -> io::Result<Vec<String>> {
    let folders = |id: &str| -> io::Result<Vec<std::path::PathBuf>> {
        let mut q = db.prepare("SELECT path FROM department_folders WHERE department_id=?1").map_err(db_err)?;
        let rows = q.query_map([id], |r| r.get::<_, String>(0)).map_err(db_err)?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>().map_err(db_err)?.into_iter().map(std::path::PathBuf::from).collect())
    };
    let mine = folders(department)?;
    if mine.is_empty() { return Ok(Vec::new()); }
    let mut q = db.prepare("SELECT d.id, d.name FROM departments d WHERE d.id<>?1 AND EXISTS(SELECT 1 FROM flows f WHERE f.department_id=d.id AND f.status='running') ORDER BY d.rowid").map_err(db_err)?;
    let others: Vec<(String, String)> = q.query_map([department], |r| Ok((r.get(0)?, r.get(1)?))).map_err(db_err)?.collect::<rusqlite::Result<_>>().map_err(db_err)?;
    let mut out = Vec::new();
    for (id, name) in others {
        let theirs = folders(&id)?;
        if mine.iter().any(|a| theirs.iter().any(|b| super::chat_refs::within(a, b) || super::chat_refs::within(b, a))) { out.push(name); }
    }
    Ok(out)
}

/// Every task of a department, newest first. Reads only light columns (no step results).
fn items_in(db: &Connection, department: &str, waiting: &[Waiting], shared: &[String]) -> io::Result<Vec<Item>> {
    let plans: Vec<PlanRow> = {
        let mut q = db.prepare("SELECT id, status, goal, mode, direct, flow_id, created_at, updated_at, rowid FROM plans WHERE department_id=?1").map_err(db_err)?;
        let rows = q.query_map([department], |r| Ok(PlanRow { id: r.get(0)?, status: r.get(1)?, goal: r.get(2)?, mode: r.get(3)?, direct: r.get::<_, i64>(4)? == 1, flow_id: r.get(5)?, created_at: r.get(6)?, updated_at: r.get(7)?, order: r.get(8)? })).map_err(db_err)?;
        rows.collect::<rusqlite::Result<_>>().map_err(db_err)?
    };
    let flows: Vec<FlowRow> = {
        let mut q = db.prepare("SELECT id, plan_id, status, error, mode, substr(request, 1, 400), created_at, updated_at, finished_at, rowid FROM flows WHERE department_id=?1").map_err(db_err)?;
        let rows = q.query_map([department], |r| Ok(FlowRow { id: r.get(0)?, plan_id: r.get(1)?, status: r.get(2)?, error: r.get(3)?, mode: r.get(4)?, request: r.get(5)?, created_at: r.get(6)?, updated_at: r.get(7)?, finished_at: r.get(8)?, order: r.get(9)? })).map_err(db_err)?;
        rows.collect::<rusqlite::Result<_>>().map_err(db_err)?
    };
    let mut aggregates: HashMap<String, StepAgg> = HashMap::new();
    {
        let mut q = db.prepare("SELECT s.flow_id, COUNT(*), COALESCE(SUM(s.status='done'),0), COALESCE(MAX(s.stage),0), MIN(CASE WHEN s.status IN ('pending','running','failed') THEN s.stage END)
            FROM flow_steps s JOIN flows f ON f.id=s.flow_id WHERE f.department_id=?1 GROUP BY s.flow_id").map_err(db_err)?;
        let rows = q.query_map([department], |r| Ok((r.get::<_, String>(0)?, StepAgg { total: r.get(1)?, done: r.get(2)?, stages: r.get(3)?, current_stage: r.get(4)? }))).map_err(db_err)?;
        for row in rows { let (id, agg) = row.map_err(db_err)?; aggregates.insert(id, agg); }
    }
    // Subtask counts per flow: (planned, reported done, reported failed). Only reports of each step's CURRENT attempt count.
    let mut subtask_counts: HashMap<String, (i64, i64, i64)> = HashMap::new();
    {
        let mut q = db.prepare("SELECT s.flow_id, s.task FROM flow_steps s JOIN flows f ON f.id=s.flow_id WHERE f.department_id=?1 AND s.task LIKE '%\"subtasks\":[{%'").map_err(db_err)?;
        let rows = q.query_map([department], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))).map_err(db_err)?;
        for row in rows { let (flow, task) = row.map_err(db_err)?; let task: Option<Value> = serde_json::from_str(&task).ok(); subtask_counts.entry(flow).or_default().0 += subtasks::items_of(task.as_ref()).len() as i64; }
        let mut q = db.prepare("SELECT r.flow_id, COALESCE(SUM(r.status='done'),0), COALESCE(SUM(r.status='failed'),0) FROM subtask_reports r JOIN flow_steps s ON s.flow_id=r.flow_id AND s.position=r.position AND s.attempts=r.attempt JOIN flows f ON f.id=r.flow_id WHERE f.department_id=?1 GROUP BY r.flow_id").map_err(db_err)?;
        let rows = q.query_map([department], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?, r.get::<_, i64>(2)?))).map_err(db_err)?;
        for row in rows { let (flow, done, failed) = row.map_err(db_err)?; let e = subtask_counts.entry(flow).or_default(); e.1 = done; e.2 = failed; }
    }
    let mut paused: HashMap<String, Vec<PausedStep>> = HashMap::new();
    {
        let mut q = db.prepare("SELECT s.flow_id, s.position, s.stage, s.agent_name, substr(s.error, 1, 600) FROM flow_steps s JOIN flows f ON f.id=s.flow_id
            WHERE f.department_id=?1 AND s.status='failed' ORDER BY s.flow_id, s.stage, s.position").map_err(db_err)?;
        let rows = q.query_map([department], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?, r.get::<_, i64>(2)?, r.get::<_, String>(3)?, r.get::<_, Option<String>>(4)?))).map_err(db_err)?;
        for row in rows {
            let (flow, position, stage, agent_name, error) = row.map_err(db_err)?;
            let kind = paused_kind(error.as_deref());
            paused.entry(flow).or_default().push(PausedStep { position, stage, agent_name, kind, error: error.map(|e| cut(e, MAX_ERROR_CHARS)), actions: paused_actions(kind) });
        }
    }
    let mut working: HashMap<String, Vec<String>> = HashMap::new();
    {
        let mut q = db.prepare("SELECT s.flow_id, s.agent_name FROM flow_steps s JOIN flows f ON f.id=s.flow_id WHERE f.department_id=?1 AND s.status='running' ORDER BY s.flow_id, s.stage, s.position").map_err(db_err)?;
        let rows = q.query_map([department], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))).map_err(db_err)?;
        for row in rows { let (flow, name) = row.map_err(db_err)?; working.entry(flow).or_default().push(name); }
    }
    {
        let mut q = db.prepare("SELECT c.flow_id, c.coordinator_name FROM flow_consolidations c JOIN flows f ON f.id=c.flow_id WHERE f.department_id=?1 AND f.status='running' AND c.status='running'").map_err(db_err)?;
        let rows = q.query_map([department], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))).map_err(db_err)?;
        for row in rows { let (flow, name) = row.map_err(db_err)?; working.entry(flow).or_default().push(name); }
    }
    let by_plan: HashMap<&str, &FlowRow> = flows.iter().filter_map(|f| f.plan_id.as_deref().map(|p| (p, f))).collect();
    let by_id: HashMap<&str, &FlowRow> = flows.iter().map(|f| (f.id.as_str(), f)).collect();

    // (created_at, rowid, tie) orders the list; the two tables' rowids only break ties inside one second.
    let mut out: Vec<((String, i64, u8), Item)> = Vec::new();
    let build = |source: &'static str, id: &str, title: String, mode: &str, direct: bool, plan: Option<(&str, &str)>, flow: Option<&FlowRow>, created_at: &str, updated_at: &str| -> Item {
        let flow_id = flow.map(|f| f.id.clone());
        let steps = flow_id.as_deref().and_then(|f| aggregates.get(f));
        let subs = flow_id.as_deref().and_then(|f| subtask_counts.get(f));
        let waits: Vec<WaitingView> = flow_id.as_deref().map(|f| waiting.iter().filter(|w| w.flow_id == f).map(|w| WaitingView { agent_name: w.agent_name.clone(), op: w.op.clone(), path: w.path.clone(), command: w.command.clone() }).collect()).unwrap_or_default();
        let flow_status = flow.map(|f| f.status.as_str());
        let paused_steps = if matches!(flow_status, Some("failed" | "interrupted")) { flow_id.as_deref().and_then(|f| paused.get(f)).cloned().unwrap_or_default() } else { Vec::new() };
        let state = derive(plan.map(|p| p.1), flow_status, &paused_steps, &waits);
        let is_running = flow_status == Some("running");
        Item { id: id.to_owned(), source, department_id: department.to_owned(), title, mode: mode.to_owned(), direct, attention: needs_attention(&state), detail: paused_steps.first().and_then(|p| p.error.clone()).or_else(|| flow.filter(|f| matches!(f.status.as_str(), "failed" | "interrupted")).and_then(|f| f.error.clone())), question: None, state,
            plan_id: plan.map(|p| p.0.to_owned()), plan_status: plan.map(|p| p.1.to_owned()), flow_id: flow_id.clone(), flow_status: flow_status.map(str::to_owned),
            steps_total: steps.map_or(0, |s| s.total), steps_done: steps.map_or(0, |s| s.done), subtasks_total: subs.map_or(0, |s| s.0), subtasks_done: subs.map_or(0, |s| s.1), subtasks_failed: subs.map_or(0, |s| s.2), stages: steps.map_or(0, |s| s.stages), current_stage: steps.and_then(|s| s.current_stage),
            working: if is_running { flow_id.as_deref().and_then(|f| working.get(f)).cloned().unwrap_or_default() } else { Vec::new() },
            paused: paused_steps, waiting: waits, also_running_in: if is_running { shared.to_vec() } else { Vec::new() },
            created_at: created_at.to_owned(), updated_at: flow.map(|f| f.updated_at.clone()).unwrap_or_else(|| updated_at.to_owned()), finished_at: flow.and_then(|f| f.finished_at.clone()).filter(|_| matches!(flow_status, Some("done" | "stopped"))), lanes: Vec::new(), via: None, department_name: None }
    };
    for plan in &plans {
        let flow = by_plan.get(plan.id.as_str()).copied().or_else(|| plan.flow_id.as_deref().and_then(|f| by_id.get(f).copied()));
        let item = build("plan", &plan.id, title_of(&plan.goal), &plan.mode, plan.direct, Some((&plan.id, &plan.status)), flow, &plan.created_at, &plan.updated_at);
        out.push(((plan.created_at.clone(), plan.order, 1), item));
    }
    let plan_ids: Vec<&str> = plans.iter().map(|p| p.id.as_str()).collect();
    for flow in flows.iter().filter(|f| f.plan_id.as_deref().is_none_or(|p| !plan_ids.contains(&p))) {
        let item = build("flow", &flow.id, title_of(&flow.request), &flow.mode, false, None, Some(flow), &flow.created_at, &flow.updated_at);
        out.push(((flow.created_at.clone(), flow.order, 0), item));
    }
    for b in super::blocker_store::pending_in(db, department)? {
        let mut item = build("blocker", &b.id, title_of(&b.request), &b.mode, false, None, None, &b.created_at, &b.updated_at);
        item.state = waiting_answer();
        item.attention = needs_attention(&item.state);
        item.question = Some(b.question);
        out.push(((b.created_at, i64::MAX, 2), item));
    }
    out.sort_by(|a, b| b.0.cmp(&a.0));
    Ok(out.into_iter().map(|(_, item)| item).collect())
}

/// What the list asks for: "all" (default), "attention", "running" or "done"; a page of `limit` after `offset` tasks.
#[derive(Debug, Clone, Default)]
pub(super) struct Query { pub filter: String, pub limit: Option<usize>, pub offset: usize }

fn matches_filter(item: &Item, filter: &str) -> bool {
    match filter { "attention" => item.attention, "pending" => item.state.status == "pending", "running" => item.state.status == "running", "done" => item.state.status == "done", _ => true }
}

/// The department's tasks, newest first, one page: `{items, total, offset, limit, hasMore}`. "task.departmentNotFound" for an unknown
/// department, "task.invalidRequest" for an unknown filter.
pub(super) fn list_in(db: &Connection, department: &str, query: &Query, waiting: &[Waiting], shared: &[String]) -> io::Result<Value> {
    if !department_exists(db, department)? { return Err(code("departmentNotFound")); }
    let filter = if query.filter.is_empty() { "all" } else { query.filter.as_str() };
    if !matches!(filter, "all" | "attention" | "running" | "pending" | "done") { return Err(code("invalidRequest")); }
    let limit = query.limit.unwrap_or(DEFAULT_LIMIT).clamp(1, MAX_LIMIT);
    let items: Vec<Item> = items_in(db, department, waiting, shared)?.into_iter().filter(|i| matches_filter(i, filter)).collect();
    let total = items.len();
    let page: Vec<Item> = items.into_iter().skip(query.offset).take(limit).collect();
    Ok(json!({"items": page, "total": total, "offset": query.offset, "limit": limit, "hasMore": query.offset + page.len() < total}))
}

/// The tasks (as in a list) whose plan id or flow id is one of `ids`: one pass over the department, no page limit, so a task is never left out
/// because newer ones exist.
pub(super) fn items_by_ids_in(db: &Connection, department: &str, ids: &[String], waiting: &[Waiting]) -> io::Result<Vec<Value>> {
    if !department_exists(db, department)? { return Err(code("departmentNotFound")); }
    Ok(items_in(db, department, waiting, &[])?.into_iter()
        .filter(|i| ids.iter().any(|id| *id == i.id || i.plan_id.as_deref() == Some(id.as_str()) || i.flow_id.as_deref() == Some(id.as_str())))
        .filter_map(|i| serde_json::to_value(i).ok()).collect())
}

/// The columns of the board (Kanban view), in order. A column is only a grouping of the DERIVED status (`derive`): nothing is stored
/// and a card can never be moved by hand. "approve" = a plan waiting for approval (pending), "attention" = any pause, "closed" =
/// stopped or not run.
pub(super) const BOARD_COLUMNS: [&str; 5] = ["approve", "running", "attention", "done", "closed"];
pub(super) const BOARD_DEFAULT_PER_COLUMN: usize = 20;
pub(super) const BOARD_MAX_PER_COLUMN: usize = 200;
pub(super) fn column_of(state: &Status) -> &'static str {
    match state.status { "pending" => "approve", "running" => "running", "paused" => "attention", "done" => "done", _ => "closed" }
}

/// One department as the board reads it; its live approvals (memory) and the shared-folder warning come from the caller.
pub(super) struct BoardDepartment { pub id: String, pub name: String, pub waiting: Vec<Waiting>, pub shared: Vec<String> }

/// The steps of a flow as cards show them; a working step whose agent waits for an approval is "waitingApproval".
fn lanes_in(db: &Connection, flow: &str, waiting: &[Waiting]) -> io::Result<Vec<Lane>> {
    let mut q = db.prepare_cached("SELECT position, stage, agent_id, agent_name, provider, snapshot, status, (SELECT runtime FROM agents WHERE agents.id=flow_steps.agent_id) FROM flow_steps WHERE flow_id=?1 ORDER BY stage, position").map_err(db_err)?;
    let rows = q.query_map([flow], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?, r.get::<_, String>(2)?, r.get::<_, String>(3)?, r.get::<_, String>(4)?, r.get::<_, Option<String>>(5)?, r.get::<_, String>(6)?, r.get::<_, Option<String>>(7)?))).map_err(db_err)?;
    let mut out = Vec::new();
    for row in rows {
        let (position, stage, agent_id, agent_name, provider, snapshot, status, runtime) = row.map_err(db_err)?;
        let model = snapshot.and_then(|s| serde_json::from_str::<Value>(&s).ok()).and_then(|v| v["model"].as_str().map(str::to_owned)).filter(|m| !m.is_empty());
        let waits = status == "running" && waiting.iter().any(|w| w.flow_id == flow && w.agent_id == agent_id);
        out.push(Lane { position, stage, agent_name, provider, runtime, model, status: if waits { "waitingApproval".into() } else { status } });
    }
    Ok(out)
}

/// The tasks of every given department grouped by column: `{columns: [{id, total, items}], departments}`. The columns that can only
/// hold a few cards (one draft plan and one unfinished flow per department) show `per_column`; Done and Closed show the newest
/// `done_limit` (the UI's "Load more" raises it). Cards carry the department, their steps (`lanes`) and the outside tool that sent
/// them (`via`). Read only, like the list.
pub(super) fn board_in(db: &Connection, departments: &[BoardDepartment], per_column: usize, done_limit: usize) -> io::Result<Value> {
    let per_column = per_column.clamp(1, BOARD_MAX_PER_COLUMN);
    let done_limit = done_limit.clamp(1, BOARD_MAX_PER_COLUMN);
    let mut via: HashMap<String, String> = HashMap::new();
    {
        let mut q = db.prepare("SELECT plan_id, token_name FROM inbound_items WHERE plan_id IS NOT NULL").map_err(db_err)?;
        let rows = q.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))).map_err(db_err)?;
        for row in rows { let (plan, name) = row.map_err(db_err)?; via.insert(plan, name); }
    }
    let mut columns: HashMap<&'static str, Vec<(String, String, Item)>> = HashMap::new();
    let mut waiting_of: HashMap<&str, &[Waiting]> = HashMap::new();
    for department in departments {
        waiting_of.insert(department.id.as_str(), &department.waiting);
        for mut item in items_in(db, &department.id, &department.waiting, &department.shared)? {
            item.department_name = Some(department.name.clone());
            item.via = item.plan_id.as_ref().and_then(|p| via.get(p).cloned());
            let column = column_of(&item.state);
            // Live columns: what changed last goes first. Done and Closed: what ended last.
            let key = if matches!(column, "done" | "closed") { item.finished_at.clone().unwrap_or_else(|| item.updated_at.clone()) } else { item.updated_at.clone() };
            columns.entry(column).or_default().push((key, item.created_at.clone(), item));
        }
    }
    let mut out = Vec::new();
    for column in BOARD_COLUMNS {
        let mut items = columns.remove(column).unwrap_or_default();
        items.sort_by(|a, b| (&b.0, &b.1).cmp(&(&a.0, &a.1)));
        let total = items.len();
        let limit = if matches!(column, "done" | "closed") { done_limit } else { per_column };
        let mut page: Vec<Item> = items.into_iter().take(limit).map(|(_, _, item)| item).collect();
        for item in &mut page {
            if let Some(flow) = item.flow_id.clone() { item.lanes = lanes_in(db, &flow, waiting_of.get(item.department_id.as_str()).copied().unwrap_or(&[]))?; }
        }
        out.push(json!({"id": column, "total": total, "items": page, "hasMore": total > limit}));
    }
    Ok(json!({"columns": out, "departments": departments.len()}))
}

/// Run details of each step of a flow that has them (latest attempt), by position.
fn step_runs_in(db: &Connection, flow: &str) -> io::Result<HashMap<i64, super::run_record::RunRecord>> {
    let mut q = db.prepare("SELECT position, run FROM flow_steps WHERE flow_id=?1 AND run IS NOT NULL").map_err(db_err)?;
    let rows = q.query_map([flow], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?))).map_err(db_err)?;
    let mut out = HashMap::new();
    for row in rows { let (position, run) = row.map_err(db_err)?; if let Some(run) = super::run_record::from_json(Some(&run)) { out.insert(position, run); } }
    Ok(out)
}

/// One task with its steps in full (results, instructions, attempts) and, for a plan, the plan. Looked up inside the department only:
/// another department's id is "task.notFound", the same as an unknown one. A flow of a plan resolves to the plan's task.
pub(super) fn detail_in(db: &Connection, department: &str, id: &str, waiting: &[Waiting], shared: &[String]) -> io::Result<Value> {
    if !department_exists(db, department)? { return Err(code("departmentNotFound")); }
    let items = items_in(db, department, waiting, shared)?;
    let mut item = items.iter().find(|i| i.id == id).or_else(|| items.iter().find(|i| i.flow_id.as_deref() == Some(id))).cloned().ok_or_else(|| code("notFound"))?;
    let plan = match &item.plan_id { Some(p) => Some(plan_store::load_in(db, p)?), None => None };
    let flow = match &item.flow_id { Some(f) => Some(flow_store::load_in(db, f)?), None => None };
    let reports = match &flow { Some(f) => subtasks::reports_in(db, f)?, None => HashMap::new() };
    let runs = match &flow { Some(f) => step_runs_in(db, &f.id)?, None => HashMap::new() };
    let steps: Vec<Value> = flow.as_ref().map(|f| f.steps.iter().map(|s| {
        // The engine's view marks a working step whose agent waits for an approval.
        let waits = s.status == "running" && waiting.iter().any(|w| flow.as_ref().is_some_and(|f| w.flow_id == f.id) && w.agent_id == s.agent_id);
        json!({"position": s.position, "stage": s.stage, "agentId": s.agent_id, "agentName": s.agent_name, "provider": s.provider, "runtime": s.runtime, "status": if waits { "waitingApproval" } else { s.status.as_str() },
            "summary": s.summary, "error": s.error, "attempts": s.attempts, "startedAt": s.started_at, "finishedAt": s.finished_at,
            "model": s.snapshot.as_ref().and_then(|x| x["model"].as_str()), "effort": s.snapshot.as_ref().and_then(|x| x["effort"].as_str()),
            "task": s.task, "steering": s.steering, "result": s.result, "run": runs.get(&s.position), "subtasks": subtasks::views(s, reports.get(&s.position).unwrap_or(&HashMap::new()))})
    }).collect()).unwrap_or_default();
    let blocker = if item.source == "blocker" { super::blocker_store::pending_in(db, department)?.into_iter().find(|b| b.id == item.id) } else { None };
    let request = plan.as_ref().map(|p| p.request.clone()).or_else(|| flow.as_ref().map(|f| f.request.clone())).or_else(|| blocker.as_ref().map(|b| b.request.clone())).unwrap_or_default();
    item.title = full_title(plan.as_ref().map(|p| p.goal.as_str()).unwrap_or(&request));
    let message: Option<String> = match &item.flow_id {
        Some(f) => db.query_row("SELECT id FROM messages WHERE flow_id=?1 AND role='user' ORDER BY rowid LIMIT 1", [f], |r| r.get(0)).optional().map_err(db_err)?,
        None => None,
    };
    let git_context = match &item.flow_id {
        Some(f) => flow_store::git_context_in(db, f)?,
        None => None,
    };
    Ok(json!({"task": item, "request": request, "references": flow.as_ref().map(|f| f.references.clone()).or_else(|| plan.as_ref().map(|p| p.references.clone())).or_else(|| blocker.as_ref().map(|b| b.references.clone())).unwrap_or_default(),
        "conversationId": flow.as_ref().map(|f| f.conversation_id.clone()).or_else(|| plan.as_ref().map(|p| p.conversation_id.clone())).or_else(|| blocker.as_ref().map(|b| b.conversation_id.clone())), "startMessageId": message, "blocker": blocker.as_ref().map(|b| b.view()),
        "plan": plan.as_ref().map(|p| json!({"id": p.id, "goal": p.goal, "summary": p.summary, "revision": p.revision, "status": p.status, "file": p.file, "direct": p.direct, "layout": p.layout,
            "tasks": p.tasks, "assumptions": p.assumptions, "risks": p.risks, "suggestions": p.suggestions, "criteria": p.criteria})),
        "steps": steps, "gitContext": git_context, "language": flow.as_ref().map(|f| f.language.clone()).or_else(|| plan.as_ref().map(|p| p.language.clone())).or_else(|| blocker.as_ref().map(|b| b.language.clone()))}))
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::plan_store::{Draft, Proposal, RawTask};
    use serde_json::json;

    fn database() -> Connection {
        let mut db = Connection::open_in_memory().unwrap();
        super::super::chat_storage::prepare(&mut db).unwrap();
        db.execute_batch("PRAGMA foreign_keys=ON;
            INSERT INTO departments(id,name) VALUES('d1','Uno'),('d2','Dos');
            INSERT INTO conversations(id,department_id,kind,agent_id,title) VALUES('g1','d1','general',NULL,'General'),('g2','d2','general',NULL,'General');
            INSERT INTO agents(id,department_id,name,provider) VALUES('a','d1','ana','claude'),('b','d1','beto','codex'),('c','d1','caro','claude'),('z','d2','zoe','codex');").unwrap();
        db
    }
    fn stages(xs: &[&[&str]]) -> Vec<Vec<String>> { xs.iter().map(|s| s.iter().map(|x| x.to_string()).collect()).collect() }
    fn new<'a>(department: &'a str, conversation: &'a str, request: &'a str) -> flow_store::NewFlow<'a> { flow_store::NewFlow { department, conversation, mode: "simulated", language: "es", request, references: &[], plan: None } }
    fn raw(agent: &str) -> RawTask { RawTask { agent: agent.into(), task: format!("tarea de {agent}"), expected_output: "algo".into(), produces_files: Some(false), ..Default::default() } }
    fn draft_plan(db: &mut Connection, goal: &str, agents: &[&str]) -> plan_store::Plan {
        let p = Proposal { goal: goal.into(), summary: "resumen".into(), tasks: agents.iter().map(|a| raw(a)).collect(), ..Default::default() };
        plan_store::propose_in(db, &Draft { department: "d1", conversation: "g1", request: "haz el informe", mode: "simulated", language: "es", references: &[], proposal: &p }).unwrap()
    }
    /// Approves a plan, starts its flow and links them, like coordinator.rs does.
    fn run_plan(db: &mut Connection, plan: &plan_store::Plan) -> flow_store::Flow {
        let (approved, start) = plan_store::approve_in(db, &plan.id).unwrap();
        let flow = flow_store::create_in(db, &flow_store::NewFlow { plan: Some(&start), request: &approved.request, ..new("d1", "g1", "") }).unwrap();
        plan_store::running_in(db, &plan.id, &flow.id).unwrap();
        flow
    }
    fn item<'a>(items: &'a [Item], id: &str) -> &'a Item { items.iter().find(|i| i.id == id).unwrap_or_else(|| panic!("no task {id}")) }
    fn all(db: &Connection) -> Vec<Item> { items_in(db, "d1", &[], &[]).unwrap() }

    fn paused(kind: &'static str) -> PausedStep { PausedStep { position: 1, stage: 1, agent_name: "ana".into(), kind, error: None, actions: paused_actions(kind) } }
    fn waiting_view() -> Vec<WaitingView> { vec![WaitingView { agent_name: "ana".into(), op: "delete".into(), path: "x.md".into(), command: None }] }

    #[test]
    fn a_request_that_waits_for_an_answer_is_a_task_that_needs_attention_until_it_is_closed() {
        use super::super::blocker_store::{self, Ask, Declare, TurnRef};
        let mut db = database();
        db.execute("INSERT INTO agents(id,department_id,name,provider) VALUES('k','d1','coord','claude')", []).unwrap();
        plan_store::set_coordinator_in(&mut db, "d1", Some("k")).unwrap();
        let ask = Ask { reason: "falta".into(), question: "¿Qué carpeta?".into(), needed: "la carpeta".into(), request: "Mejora el juego".into(), ..Default::default() };
        let turn = TurnRef { id: "t".into(), ..Default::default() };
        let blocker = blocker_store::declare_in(&mut db, &Declare { department: "d1", conversation: "g1", request: "x", mode: "simulated", language: "es", references: &[], turn: &turn, ask: &ask }).unwrap().0;
        let items = all(&db);
        let waiting = item(&items, &blocker.id);
        assert_eq!((waiting.source, waiting.state.status, waiting.state.reason, waiting.attention, column_of(&waiting.state)), ("blocker", "paused", "needsAnswer", true, "attention"));
        assert_eq!((waiting.title.as_str(), waiting.question.as_deref()), ("Mejora el juego", Some("¿Qué carpeta?")));
        let detail = detail_in(&db, "d1", &blocker.id, &[], &[]).unwrap();
        assert_eq!((detail["request"].as_str(), detail["conversationId"].as_str(), detail["blocker"]["needed"].as_str()), (Some("Mejora el juego"), Some("g1"), Some("la carpeta")));
        blocker_store::cancel_in(&mut db, "d1", &blocker.id).unwrap();
        assert!(all(&db).is_empty());
    }

    #[test]
    fn only_what_agents_reported_counts_as_subtask_progress_and_a_retry_starts_clean() {
        let mut db = database();
        flow_store::set_stages_in(&mut db, "d1", &stages(&[&["a"], &["b"]])).unwrap();
        let p = Proposal { goal: "meta".into(), summary: "s".into(), tasks: vec![RawTask { subtasks: vec!["uno".into(), "dos".into(), "tres".into()], ..raw("a") }, raw("b")], ..Default::default() };
        let plan = plan_store::propose_in(&mut db, &Draft { department: "d1", conversation: "g1", request: "haz el informe", mode: "simulated", language: "es", references: &[], proposal: &p }).unwrap();
        let flow = run_plan(&mut db, &plan);
        let counts = |db: &Connection| { let t = all(db); let i = item(&t, &plan.id); (i.subtasks_total, i.subtasks_done, i.subtasks_failed) };
        let states = |db: &Connection| -> Vec<String> { let d = detail_in(db, "d1", &plan.id, &[], &[]).unwrap(); d["steps"][0]["subtasks"].as_array().unwrap().iter().map(|s| s["state"].as_str().unwrap().to_owned()).collect() };
        assert_eq!(counts(&db), (3, 0, 0));
        assert_eq!(states(&db), ["pending", "pending", "pending"], "nothing is reported before the agent says so");
        flow_store::step_started_in(&db, &flow.id, 1, &json!({})).unwrap();
        subtasks::report_in(&db, &flow.id, 1, 1, "done", "hecho").unwrap();
        subtasks::report_in(&db, &flow.id, 1, 2, "failed", "no pude").unwrap();
        assert_eq!((counts(&db), states(&db)), ((3, 1, 1), vec!["done".to_owned(), "failed".into(), "pending".into()]));
        // The step ends without reporting the third item: "not reported", never done.
        flow_store::step_done_in(&mut db, &flow.id, 1, "R", None).unwrap();
        assert_eq!(states(&db), ["done", "failed", "notReported"]);
        let detail = detail_in(&db, "d1", &plan.id, &[], &[]).unwrap();
        assert_eq!(detail["steps"][0]["subtasks"][1]["note"], "no pude");
        assert_eq!(detail["steps"][1]["subtasks"].as_array().unwrap().len(), 0, "a task without a checklist has none");
        // A retry is a new attempt: the old reports no longer count.
        flow_store::step_started_in(&db, &flow.id, 1, &json!({})).unwrap();
        assert_eq!((counts(&db), states(&db)), ((3, 0, 0), vec!["pending".to_owned(), "pending".into(), "pending".into()]));
    }

    #[test]
    fn every_row_of_the_status_table_has_its_reason_and_the_action_that_continues_it() {
        let table = |plan: Option<&str>, flow: Option<&str>, p: &[PausedStep], w: &[WaitingView]| derive(plan, flow, p, w);
        let s = table(Some("draft"), None, &[], &[]);
        assert_eq!((s.status, s.reason, s.actions.as_slice()), ("pending", "planDraft", &["openPlan"][..]), "waiting for the plan's approval");
        let s = table(None, Some("running"), &[], &[]);
        assert_eq!((s.status, s.pause, s.actions.as_slice()), ("running", None, &["stop"][..]));
        let s = table(None, Some("running"), &[], &waiting_view());
        assert_eq!((s.status, s.pause, s.actions.as_slice()), ("paused", Some("approval"), &["openApproval"][..]), "an agent waits for a decision");
        let s = table(None, Some("failed"), &[paused("error")], &[]);
        assert_eq!((s.status, s.pause, s.reason, s.actions.as_slice()), ("paused", Some("error"), "error", &["retry", "skip", "stop"][..]));
        let s = table(None, Some("failed"), &[paused("noFiles")], &[]);
        assert_eq!((s.pause, s.actions.as_slice()), (Some("noFiles"), &["retry", "accept", "stop"][..]), "continue anyway, not skip");
        let s = table(None, Some("interrupted"), &[paused("interrupted")], &[]);
        assert_eq!((s.pause, s.reason, s.actions.as_slice()), (Some("interrupted"), "interrupted", &["retry", "skip", "stop"][..]));
        let s = table(None, Some("done"), &[], &[]);
        assert_eq!((s.status, s.actions.as_slice()), ("done", &["viewResult", "undo"][..]));
        let s = table(Some("done"), Some("stopped"), &[], &[]);
        assert_eq!((s.status, s.actions.len()), ("stopped", 0), "read only, and a plan that ended by Stop is stopped, not done");
        assert_eq!(table(Some("discarded"), None, &[], &[]).status, "notRun");
        assert_eq!(table(Some("superseded"), None, &[], &[]).reason, "superseded");
        // Every pause has a reason and an action to continue; there is no pause "by the user" and nothing is called resume.
        for p in [Some("approval"), Some("error"), Some("noFiles"), Some("interrupted")] {
            let s = match p { Some("approval") => table(None, Some("running"), &[], &waiting_view()), Some(k) => table(None, Some("failed"), &[paused(match k { "noFiles" => "noFiles", "interrupted" => "interrupted", _ => "error" })], &[]), None => unreachable!() };
            assert!(!s.reason.is_empty() && !s.actions.is_empty() && s.actions.iter().all(|a| *a != "resume" && *a != "pause"), "{p:?}: {s:?}");
        }
    }

    fn board_department(id: &str, name: &str, waiting: Vec<Waiting>) -> BoardDepartment { BoardDepartment { id: id.into(), name: name.into(), waiting, shared: Vec::new() } }
    fn column<'a>(board: &'a Value, id: &str) -> &'a Value { board["columns"].as_array().unwrap().iter().find(|c| c["id"] == id).unwrap_or_else(|| panic!("no column {id}")) }
    fn ids(column: &Value) -> Vec<String> { column["items"].as_array().unwrap().iter().map(|i| i["id"].as_str().unwrap().to_owned()).collect() }

    #[test]
    fn the_board_groups_every_departments_tasks_by_their_derived_status_and_stores_nothing() {
        let mut db = database();
        flow_store::set_stages_in(&mut db, "d1", &stages(&[&["a", "b"]])).unwrap();
        flow_store::set_stages_in(&mut db, "d2", &stages(&[&["z"]])).unwrap();
        // d1: an old flow that finished, a stopped one, then a plan waiting for approval (one draft per department).
        let old = flow_store::create_in(&mut db, &new("d1", "g1", "viejo")).unwrap();
        for p in [1, 2] { flow_store::step_started_in(&db, &old.id, p, &json!({"model": "m-old"})).unwrap(); flow_store::step_done_in(&mut db, &old.id, p, "R", None).unwrap(); }
        flow_store::finish_in(&db, &old.id).unwrap();
        let stopped = flow_store::create_in(&mut db, &new("d1", "g1", "parado")).unwrap();
        flow_store::stop_in(&db, &stopped.id).unwrap();
        let plan = draft_plan(&mut db, "Plan por aprobar", &["a", "b"]);
        // An outside tool sent the request the plan answers.
        db.execute("INSERT INTO inbound_items(id,department_id,token_id,token_name,text,status,plan_id) VALUES('in1','d1','t1','codex-laptop','hola','accepted',?1)", [&plan.id]).unwrap();
        // d2: a running flow whose agent waits for an approval.
        let running = flow_store::create_in(&mut db, &new("d2", "g2", "en marcha")).unwrap();
        flow_store::step_started_in(&db, &running.id, 1, &json!({"model": "gpt-x", "effort": "high"})).unwrap();
        let waits = vec![Waiting { flow_id: running.id.clone(), agent_id: "z".into(), agent_name: "zoe".into(), op: "delete".into(), path: "x.md".into(), command: None }];
        let before: i64 = db.query_row("SELECT total_changes()", [], |r| r.get(0)).unwrap();

        let board = board_in(&db, &[board_department("d1", "Uno", Vec::new()), board_department("d2", "Dos", waits.clone())], 20, 20).unwrap();
        let order: Vec<&str> = board["columns"].as_array().unwrap().iter().map(|c| c["id"].as_str().unwrap()).collect();
        assert_eq!(order, BOARD_COLUMNS);
        assert_eq!(ids(column(&board, "approve")), vec![plan.id.clone()]);
        assert_eq!(ids(column(&board, "attention")), vec![running.id.clone()], "an approval wait is a pause: it needs the user");
        assert!(ids(column(&board, "running")).is_empty());
        assert_eq!(ids(column(&board, "done")), vec![old.id.clone()]);
        assert_eq!(ids(column(&board, "closed")), vec![stopped.id.clone()]);
        let card = &column(&board, "attention")["items"][0];
        assert_eq!((card["departmentId"].as_str(), card["departmentName"].as_str()), (Some("d2"), Some("Dos")));
        assert_eq!(card["lanes"], json!([{"position": 1, "stage": 1, "agentName": "zoe", "provider": "codex", "model": "gpt-x", "status": "waitingApproval"}]));
        assert_eq!(column(&board, "approve")["items"][0]["via"].as_str(), Some("codex-laptop"));
        assert!(column(&board, "approve")["items"][0].get("lanes").is_none(), "a plan without a flow has no steps yet");
        assert_eq!(column(&board, "done")["items"][0]["lanes"].as_array().unwrap().len(), 2);
        assert!(card.get("result").is_none() && card["lanes"][0].get("result").is_none(), "no step results on the board");
        // The same approval wait, once answered, puts the card back in Running.
        let board = board_in(&db, &[board_department("d1", "Uno", Vec::new()), board_department("d2", "Dos", Vec::new())], 20, 20).unwrap();
        assert_eq!(ids(column(&board, "running")), vec![running.id.clone()]);
        assert_eq!(column(&board, "running")["items"][0]["lanes"][0]["status"], "running");
        // Reading the board never writes.
        let after: i64 = db.query_row("SELECT total_changes()", [], |r| r.get(0)).unwrap();
        assert_eq!(before, after);
        // The list endpoint keeps its old shape: no board-only fields.
        let list = list_in(&db, "d1", &Query::default(), &[], &[]).unwrap();
        assert!(list["items"].as_array().unwrap().iter().all(|i| i.get("lanes").is_none() && i.get("via").is_none() && i.get("departmentName").is_none()));
    }

    #[test]
    fn the_board_shows_the_newest_finished_tasks_first_and_says_when_there_are_more() {
        let mut db = database();
        flow_store::set_stages_in(&mut db, "d1", &stages(&[&["a"]])).unwrap();
        let mut finished = Vec::new();
        for n in 0..3 {
            let flow = flow_store::create_in(&mut db, &new("d1", "g1", &format!("tarea {n}"))).unwrap();
            flow_store::step_started_in(&db, &flow.id, 1, &json!({})).unwrap();
            flow_store::step_done_in(&mut db, &flow.id, 1, "R", None).unwrap();
            flow_store::finish_in(&db, &flow.id).unwrap();
            // Distinct finish times (SQLite times have one-second resolution).
            db.execute("UPDATE flows SET finished_at=?2 WHERE id=?1", rusqlite::params![flow.id, format!("2026-12-0{} 10:00:00", n + 1)]).unwrap();
            finished.push(flow.id);
        }
        let board = board_in(&db, &[board_department("d1", "Uno", Vec::new())], 20, 2).unwrap();
        let done = column(&board, "done");
        assert_eq!(ids(done), vec![finished[2].clone(), finished[1].clone()]);
        assert_eq!((done["total"].as_u64(), done["hasMore"].as_bool()), (Some(3), Some(true)));
        assert_eq!(column(&board, "running")["hasMore"].as_bool(), Some(false));
    }

    #[test]
    fn a_parallel_stage_with_a_failed_and_a_running_step_is_a_paused_task_that_still_shows_who_works() {
        let mut db = database();
        flow_store::set_stages_in(&mut db, "d1", &stages(&[&["a", "b"], &["c"]])).unwrap();
        let flow = flow_store::create_in(&mut db, &new("d1", "g1", "paralelo")).unwrap();
        flow_store::step_started_in(&db, &flow.id, 1, &json!({})).unwrap();
        flow_store::step_started_in(&db, &flow.id, 2, &json!({})).unwrap();
        flow_store::step_failed_in(&db, &flow.id, 1, "boom: la herramienta tardó demasiado").unwrap();
        let waits = vec![Waiting { flow_id: flow.id.clone(), agent_id: "b".into(), agent_name: "beto".into(), op: "delete".into(), path: "x.md".into(), command: None }];
        let items = items_in(&db, "d1", &waits, &[]).unwrap();
        let task = item(&items, &flow.id);
        assert_eq!((task.state.status, task.state.pause, task.attention), ("paused", Some("error"), true));
        assert_eq!(task.detail.as_deref(), Some("boom: la herramienta tardó demasiado"), "the step's own error text is the reason");
        assert_eq!(task.paused.iter().map(|p| (p.position, p.agent_name.as_str(), p.actions.clone())).collect::<Vec<_>>(), vec![(1, "ana", vec!["retry", "skip"])]);
        assert!(task.working.is_empty(), "working agents are only listed while the flow is running");
        assert_eq!(task.waiting.len(), 1, "the sibling's approval is still shown");
        assert_eq!((task.steps_total, task.steps_done, task.stages, task.current_stage), (3, 0, 2, Some(1)));
        // Retry the failed step: the flow runs again and shows both agents working.
        flow_store::resume_in(&db, &flow.id, Some(1), false).unwrap();
        flow_store::step_started_in(&db, &flow.id, 1, &json!({})).unwrap();
        let running = all(&db);
        assert_eq!((item(&running, &flow.id).state.status, item(&running, &flow.id).working.clone()), ("running", vec!["ana".to_string(), "beto".to_string()]));
        // A running flow with an approval waiting is paused for that approval.
        let items = items_in(&db, "d1", &waits, &[]).unwrap();
        assert_eq!((item(&items, &flow.id).state.pause, item(&items, &flow.id).waiting[0].path.as_str()), (Some("approval"), "x.md"));
    }

    #[test]
    fn task_history_shows_the_coordinator_as_working_and_offers_retry_when_synthesis_fails() {
        let mut db = database();
        plan_store::set_coordinator_in(&mut db, "d1", Some("a")).unwrap();
        plan_store::set_enabled_in(&mut db, "d1", true).unwrap();
        flow_store::set_stages_in(&mut db, "d1", &stages(&[&["b", "c"]])).unwrap();
        let flow = flow_store::create_in(&mut db, &new("d1", "g1", "compara los resultados")).unwrap();
        for position in 1..=2 { flow_store::step_done_in(&mut db, &flow.id, position, "entrega", None).unwrap(); }
        flow_store::consolidation_started_in(&db, &flow.id).unwrap();
        let working = item(&all(&db), &flow.id).clone();
        assert_eq!(working.working, ["ana"]);
        flow_store::consolidation_failed_in(&db, &flow.id, "provider error").unwrap();
        let paused = item(&all(&db), &flow.id).clone();
        assert_eq!(paused.detail.as_deref(), Some("flow.consolidationFailed"));
        assert_eq!(paused.state.status, "paused");
        assert!(paused.state.actions.contains(&"retry") && paused.state.actions.contains(&"skip"));
    }

    #[test]
    fn a_step_without_files_and_a_restart_are_their_own_pauses_with_their_own_actions() {
        let mut db = database();
        flow_store::set_stages_in(&mut db, "d1", &stages(&[&["a"], &["b"]])).unwrap();
        let flow = flow_store::create_in(&mut db, &new("d1", "g1", "sin archivos")).unwrap();
        flow_store::step_started_in(&db, &flow.id, 1, &json!({})).unwrap();
        flow_store::step_no_files_in(&mut db, &flow.id, 1, "pegué el código aquí", Some("sin archivos")).unwrap();
        let items = all(&db);
        let task = item(&items, &flow.id);
        assert_eq!((task.state.pause, task.state.actions.clone()), (Some("noFiles"), vec!["retry", "accept", "stop"]));
        assert_eq!(task.paused[0].actions, vec!["retry", "accept"]);
        // The app is closed while the second step runs: after recover_in it is the interrupted pause, never a pending approval.
        flow_store::accept_in(&db, &flow.id, None).unwrap();
        flow_store::step_started_in(&db, &flow.id, 2, &json!({})).unwrap();
        assert_eq!(flow_store::recover_in(&db).unwrap(), 1);
        let items = all(&db);
        let task = item(&items, &flow.id);
        assert_eq!((task.state.status, task.state.pause, task.state.reason), ("paused", Some("interrupted"), "interrupted"));
        assert_eq!(task.detail.as_deref(), Some("flow.interrupted"));
        assert!(task.waiting.is_empty());
        assert_eq!(task.state.actions, vec!["retry", "skip", "stop"]);
    }

    #[test]
    fn plans_and_flows_become_tasks_and_a_plan_that_never_ran_is_kept_as_history() {
        let mut db = database();
        flow_store::set_stages_in(&mut db, "d1", &stages(&[&["a"], &["b"]])).unwrap();
        // 1. A plan still waiting for approval (the older drafts it replaced are "not run").
        let first = draft_plan(&mut db, "Primer intento", &["a", "b"]);
        let second = draft_plan(&mut db, "Informe de ventas", &["a", "b"]);
        let items = all(&db);
        assert_eq!(item(&items, &first.id).state.reason, "superseded");
        let draft = item(&items, &second.id);
        assert_eq!((draft.source, draft.title.as_str(), draft.state.status, draft.state.reason, draft.attention, draft.flow_id.is_none()), ("plan", "Informe de ventas", "pending", "planDraft", true, true));
        // 2. Discarded: not run, read only.
        plan_store::discard_in(&db, &second.id).unwrap();
        let items = all(&db);
        assert_eq!((item(&items, &second.id).state.status, item(&items, &second.id).state.reason, item(&items, &second.id).attention), ("notRun", "discarded", false));
        // 3. An approved plan runs its flow: one task (the plan's), not two.
        let plan = draft_plan(&mut db, "Hacer el informe", &["a", "b"]);
        let flow = run_plan(&mut db, &plan);
        let items = all(&db);
        assert_eq!(items.iter().filter(|i| i.flow_id.as_deref() == Some(flow.id.as_str())).count(), 1, "a plan with its flow is one task");
        let task = item(&items, &plan.id);
        assert_eq!((task.source, task.state.status, task.flow_id.as_deref(), task.steps_total), ("plan", "running", Some(flow.id.as_str()), 2));
        flow_store::step_started_in(&db, &flow.id, 1, &json!({})).unwrap();
        flow_store::step_done_in(&mut db, &flow.id, 1, "R1", None).unwrap();
        flow_store::step_started_in(&db, &flow.id, 2, &json!({})).unwrap();
        assert_eq!(item(&all(&db), &plan.id).working, vec!["beto".to_string()]);
        flow_store::step_done_in(&mut db, &flow.id, 2, "R2", None).unwrap();
        flow_store::finish_in(&db, &flow.id).unwrap();
        plan_store::flow_ended_in(&db, &flow_store::load_in(&db, &flow.id).unwrap());
        let done = all(&db);
        let task = item(&done, &plan.id);
        assert_eq!((task.state.status, task.steps_done, task.steps_total, task.state.actions.clone()), ("done", 2, 2, vec!["viewResult", "undo"]));
        assert!(task.finished_at.is_some(), "a finished flow says when it finished");
        // 4. A flow the user's message started without a coordinator: the request is the title.
        let direct = flow_store::create_in(&mut db, &new("d1", "g1", "Arregla el botón\ndetalle largo")).unwrap();
        let items = all(&db);
        let task = item(&items, &direct.id);
        assert_eq!((task.source, task.title.as_str(), task.plan_id.is_none(), task.state.status), ("flow", "Arregla el botón", true, "running"));
        assert!(task.finished_at.is_none());
        flow_store::stop_in(&db, &direct.id).unwrap();
        let items = all(&db);
        let task = item(&items, &direct.id);
        assert_eq!((task.state.status, task.state.reason, task.state.actions.len(), task.attention), ("stopped", "stopped", 0, false));
        assert!(task.finished_at.is_some());
        // 5. A plan whose flow was stopped is shown as stopped even though plan_store marks the plan done.
        let again = draft_plan(&mut db, "Otro", &["a", "b"]);
        let flow2 = run_plan(&mut db, &again);
        flow_store::stop_in(&db, &flow2.id).unwrap();
        plan_store::flow_ended_in(&db, &flow_store::load_in(&db, &flow2.id).unwrap());
        assert_eq!(plan_store::load_in(&db, &again.id).unwrap().status, "done");
        assert_eq!(item(&all(&db), &again.id).state.status, "stopped");
        // Other departments' tasks never appear.
        assert!(items_in(&db, "d2", &[], &[]).unwrap().is_empty());
    }

    #[test]
    fn the_list_is_newest_first_in_pages_filters_and_never_carries_step_results() {
        let mut db = database();
        flow_store::set_stages_in(&mut db, "d1", &stages(&[&["a"]])).unwrap();
        let mut ids = Vec::new();
        for n in 1..=5 {
            let flow = flow_store::create_in(&mut db, &new("d1", "g1", &format!("pedido {n}"))).unwrap();
            // Same second for every row: order falls back to the insertion order.
            db.execute("UPDATE flows SET created_at='2026-01-01 10:00:00' WHERE id=?1", [&flow.id]).unwrap();
            flow_store::step_started_in(&db, &flow.id, 1, &json!({})).unwrap();
            flow_store::step_done_in(&mut db, &flow.id, 1, &format!("RESULTADO-SECRETO-{n} {}", "x".repeat(16_000)), Some("corto")).unwrap();
            if n != 5 { flow_store::finish_in(&db, &flow.id).unwrap(); }
            ids.push(flow.id);
        }
        db.execute("UPDATE flows SET created_at='2025-12-31 09:00:00' WHERE id=?1", [&ids[0]]).unwrap();
        let page = list_in(&db, "d1", &Query { limit: Some(2), ..Default::default() }, &[], &[]).unwrap();
        let titles = |v: &Value| v["items"].as_array().unwrap().iter().map(|i| i["title"].as_str().unwrap().to_owned()).collect::<Vec<_>>();
        assert_eq!(titles(&page), vec!["pedido 5", "pedido 4"], "newest first");
        assert_eq!((page["total"].as_u64(), page["hasMore"].as_bool()), (Some(5), Some(true)));
        let next = list_in(&db, "d1", &Query { limit: Some(2), offset: 2, ..Default::default() }, &[], &[]).unwrap();
        assert_eq!(titles(&next), vec!["pedido 3", "pedido 2"]);
        let last = list_in(&db, "d1", &Query { limit: Some(2), offset: 4, ..Default::default() }, &[], &[]).unwrap();
        assert_eq!((titles(&last), last["hasMore"].as_bool()), (vec!["pedido 1".to_string()], Some(false)), "the older day is last");
        assert!(!page.to_string().contains("RESULTADO-SECRETO") && !next.to_string().contains("RESULTADO-SECRETO"), "a list never carries step results");
        let running = list_in(&db, "d1", &Query { filter: "running".into(), ..Default::default() }, &[], &[]).unwrap();
        assert_eq!(titles(&running), vec!["pedido 5"]);
        let done = list_in(&db, "d1", &Query { filter: "done".into(), ..Default::default() }, &[], &[]).unwrap();
        assert_eq!(done["total"], 4);
        assert_eq!(list_in(&db, "d1", &Query { filter: "attention".into(), ..Default::default() }, &[], &[]).unwrap()["total"], 0);
        assert_eq!(list_in(&db, "d1", &Query { filter: "nope".into(), ..Default::default() }, &[], &[]).unwrap_err().to_string(), "task.invalidRequest");
        assert_eq!(list_in(&db, "d1", &Query { limit: Some(0), ..Default::default() }, &[], &[]).unwrap()["limit"], 1, "a page is at least one task");
        assert_eq!(list_in(&db, "d1", &Query { limit: Some(10_000), ..Default::default() }, &[], &[]).unwrap()["limit"], MAX_LIMIT as u64);
    }

    #[test]
    fn the_detail_carries_the_results_and_never_another_departments_task() {
        let mut db = database();
        flow_store::set_stages_in(&mut db, "d1", &stages(&[&["a"], &["b"]])).unwrap();
        flow_store::set_stages_in(&mut db, "d2", &stages(&[&["z"]])).unwrap();
        let plan = draft_plan(&mut db, "Hacer el informe", &["a", "b"]);
        let flow = run_plan(&mut db, &plan);
        flow_store::step_started_in(&db, &flow.id, 1, &json!({"model": "m1", "effort": "high"})).unwrap();
        flow_store::step_run_in(&db, &flow.id, 1, r#"{"provider":"claude","elapsedMs":900,"reportedModel":"claude-x"}"#).unwrap();
        flow_store::step_done_in(&mut db, &flow.id, 1, "resultado completo", Some("hizo uno")).unwrap();
        flow_store::step_started_in(&db, &flow.id, 2, &json!({})).unwrap();
        flow_store::step_run_in(&db, &flow.id, 2, r#"{"provider":"codex","elapsedMs":5}"#).unwrap();
        flow_store::step_failed_in(&db, &flow.id, 2, "boom").unwrap();
        flow_store::resume_in(&db, &flow.id, None, false).unwrap();
        flow_store::step_started_in(&db, &flow.id, 2, &json!({})).unwrap();
        let waits = vec![Waiting { flow_id: flow.id.clone(), agent_id: "b".into(), agent_name: "beto".into(), op: "delete".into(), path: "x.md".into(), command: None }];
        let detail = detail_in(&db, "d1", &plan.id, &waits, &[]).unwrap();
        assert_eq!(detail["task"]["id"], plan.id.as_str());
        assert_eq!((detail["task"]["status"].as_str(), detail["task"]["pause"].as_str()), (Some("paused"), Some("approval")));
        assert_eq!(detail["request"], "haz el informe");
        assert_eq!(detail["plan"]["goal"], "Hacer el informe");
        let steps = detail["steps"].as_array().unwrap();
        assert_eq!((steps[0]["run"]["elapsedMs"].as_u64(), steps[0]["run"]["reportedModel"].as_str()), (Some(900), Some("claude-x")), "the step's run details");
        assert!(steps[1]["run"].is_null(), "a new attempt starts without the previous attempt's details");
        assert_eq!((steps[0]["result"].as_str(), steps[0]["model"].as_str(), steps[0]["effort"].as_str(), steps[0]["summary"].as_str()), (Some("resultado completo"), Some("m1"), Some("high"), Some("hizo uno")));
        assert_eq!((steps[1]["status"].as_str(), steps[1]["attempts"].as_i64(), steps[1]["task"]["task"].as_str()), (Some("waitingApproval"), Some(2), Some("tarea de b")), "the retried step says how many attempts and what it was asked");
        assert!(detail["startMessageId"].is_string() && detail["conversationId"] == "g1");
        // The flow's id finds the plan's task too; another department's id and unknown ids are the same "not found".
        assert_eq!(detail_in(&db, "d1", &flow.id, &[], &[]).unwrap()["task"]["id"], plan.id.as_str());
        let other = flow_store::create_in(&mut db, &new("d2", "g2", "de dos")).unwrap();
        for id in [other.id.as_str(), "nope", ""] { assert_eq!(detail_in(&db, "d1", id, &[], &[]).unwrap_err().to_string(), "task.notFound", "{id:?}"); }
        assert_eq!(detail_in(&db, "d1", &plan.id, &[], &[]).unwrap()["task"]["pause"], Value::Null);
        assert_eq!(detail_in(&db, "d2", &plan.id, &[], &[]).unwrap_err().to_string(), "task.notFound", "the plan of department 1 is not visible from 2");
        assert_eq!(detail_in(&db, "ghost", &plan.id, &[], &[]).unwrap_err().to_string(), "task.departmentNotFound");
        assert_eq!(list_in(&db, "ghost", &Query::default(), &[], &[]).unwrap_err().to_string(), "task.departmentNotFound");
        // A flow without a plan has no plan block and uses its own request.
        let plain = detail_in(&db, "d2", &other.id, &[], &[]).unwrap();
        assert_eq!((plain["plan"].is_null(), plain["request"].as_str(), plain["task"]["source"].as_str()), (true, Some("de dos"), Some("flow")));
    }

    #[test]
    fn a_database_without_the_finished_column_still_opens_and_lists_its_flows() {
        let mut db = database();
        flow_store::set_stages_in(&mut db, "d1", &stages(&[&["a"]])).unwrap();
        let ended = flow_store::create_in(&mut db, &new("d1", "g1", "viejo")).unwrap();
        flow_store::step_done_in(&mut db, &ended.id, 1, "R", None).unwrap();
        flow_store::finish_in(&db, &ended.id).unwrap();
        let plan = draft_plan(&mut db, "Plan viejo", &["a"]);
        // Back to a database written by the build before this column: no finished_at, same schema version.
        db.execute_batch("ALTER TABLE flows DROP COLUMN finished_at;").unwrap();
        let version: i64 = db.pragma_query_value(None, "user_version", |r| r.get(0)).unwrap();
        assert_eq!(version, 20, "the additive column does not increment the latest schema version");
        super::super::chat_storage::prepare(&mut db).unwrap();
        super::super::chat_storage::prepare(&mut db).unwrap();
        let version: i64 = db.pragma_query_value(None, "user_version", |r| r.get(0)).unwrap();
        assert_eq!(version, 20);
        let items = all(&db);
        assert_eq!(items.len(), 2, "existing flows and plans are listed");
        let old = item(&items, &ended.id);
        assert_eq!((old.state.status, old.finished_at.is_some()), ("done", true), "a flow that had ended gets its last update as the finish time");
        assert_eq!(item(&items, &plan.id).state.reason, "planDraft");
        // The new column is written when a flow ends later.
        let next = flow_store::create_in(&mut db, &new("d1", "g1", "nuevo")).unwrap();
        let before: Option<String> = db.query_row("SELECT finished_at FROM flows WHERE id=?1", [&next.id], |r| r.get(0)).unwrap();
        assert!(before.is_none());
        flow_store::stop_in(&db, &next.id).unwrap();
        let after: Option<String> = db.query_row("SELECT finished_at FROM flows WHERE id=?1", [&next.id], |r| r.get(0)).unwrap();
        assert!(after.is_some());
        // Steering touches the flow but is not a finish.
        let third = flow_store::create_in(&mut db, &new("d1", "g1", "otro")).unwrap();
        flow_store::add_steering_in(&db, &third.id, 1, "hazlo corto").unwrap();
        let steered: Option<String> = db.query_row("SELECT finished_at FROM flows WHERE id=?1", [&third.id], |r| r.get(0)).unwrap();
        assert!(steered.is_none());
    }

    #[test]
    fn two_running_departments_over_the_same_folder_warn_each_other() {
        let mut db = database();
        flow_store::set_stages_in(&mut db, "d1", &stages(&[&["a"]])).unwrap();
        flow_store::set_stages_in(&mut db, "d2", &stages(&[&["z"]])).unwrap();
        db.execute_batch("INSERT INTO department_folders(id,department_id,path) VALUES('f1','d1','D:/work/app'),('f2','d2','D:/work/app/src'),('f3','d1','D:/other');").unwrap();
        assert!(also_running_in(&db, "d1").unwrap().is_empty(), "nobody runs yet");
        let theirs = flow_store::create_in(&mut db, &new("d2", "g2", "en dos")).unwrap();
        assert_eq!(also_running_in(&db, "d1").unwrap(), vec!["Dos".to_string()], "a folder inside the other's counts");
        assert!(also_running_in(&db, "d2").unwrap().is_empty(), "only a department that runs warns the other: Uno does not run yet");
        flow_store::stop_in(&db, &theirs.id).unwrap();
        assert!(also_running_in(&db, "d1").unwrap().is_empty(), "a flow that is not running does not warn");
        let mine = flow_store::create_in(&mut db, &new("d1", "g1", "en uno")).unwrap();
        db.execute("DELETE FROM department_folders WHERE id='f2'", []).unwrap();
        let _ = flow_store::create_in(&mut db, &new("d2", "g2", "otra")).unwrap();
        assert!(also_running_in(&db, "d1").unwrap().is_empty(), "no shared folder, no warning");
        db.execute("INSERT INTO department_folders(id,department_id,path) VALUES('f4','d2','D:/other')", []).unwrap();
        let shared = also_running_in(&db, "d1").unwrap();
        assert_eq!(shared, vec!["Dos".to_string()]);
        let items = items_in(&db, "d1", &[], &shared).unwrap();
        assert_eq!(item(&items, &mine.id).also_running_in, shared, "only a running task carries the warning");
        flow_store::stop_in(&db, &mine.id).unwrap();
        assert!(item(&items_in(&db, "d1", &[], &shared).unwrap(), &mine.id).also_running_in.is_empty());
    }

    #[test]
    fn detail_keeps_the_full_title_while_cards_stay_short() {
        let mut db = database();
        let goal = format!("{}final", "revisión ".repeat(14));
        flow_store::set_stages_in(&mut db, "d1", &stages(&[&["a"]])).unwrap();
        let plan = draft_plan(&mut db, &goal, &["a"]);
        let items = items_in(&db, "d1", &[], &[]).unwrap();
        assert!(items[0].title.ends_with('…'));
        assert_eq!(detail_in(&db, "d1", &plan.id, &[], &[]).unwrap()["task"]["title"], goal);
    }

    #[test]
    fn titles_are_one_short_line() {
        assert_eq!(title_of("  Arregla   el botón\nsegunda línea"), "Arregla el botón");
        assert_eq!(title_of("\n\n  útil  "), "útil");
        let long = title_of(&"palabra ".repeat(40));
        assert!(long.chars().count() <= MAX_TITLE_CHARS && long.ends_with('…'));
        assert_eq!(title_of(""), "");
    }
}
