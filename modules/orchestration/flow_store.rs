//! Persistence of the ordered flows (phase D.1): which agents of a department take part and in what order, and every
//! flow with its steps, results and the configuration each step used. Everything lives in the app database (schema
//! version 10, see chat_storage::migrate_flows), so a restart leaves each flow in a coherent state.
//!
//! Since version 11 the order is made of STAGES: the agents of one stage work at the same time and the next stage
//! starts when all of them ended. A chain is one agent per stage (the behaviour before), "all at once" is a single
//! stage, and any mix is allowed. `position` stays the unique number of a step (1..n, in stage order) and `stage`
//! groups them (1..k).
//!
//! Errors that the UI shows carry a stable `flow.*` code (translated in modules/agent-flow/ui).
use rusqlite::{Connection, OptionalExtension, params};
use serde::Serialize;
use std::io;

/// Flow states. `running`: a step is working (or will start). `failed`: a step failed and the flow waits for the user
/// (retry, pass on or stop). `interrupted`: the engine stopped while it ran (same choices). `done` and `stopped` end it.
pub(super) const UNFINISHED: &str = "('running','failed','interrupted')";
/// Longest request kept for a flow (same limit as a chat message).
pub(super) const MAX_REQUEST_BYTES: usize = 4000;
/// Longest steering text gathered for one step.
pub(super) const MAX_STEERING_CHARS: usize = 8000;

fn code(c: &str) -> io::Error { io::Error::other(format!("flow.{c}")) }
fn db_err(e: rusqlite::Error) -> io::Error { io::Error::other(e) }

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct OrderEntry { pub agent_id: String, pub name: String, pub provider: String, #[serde(skip_serializing_if = "Option::is_none")] pub runtime: Option<String>, pub position: Option<i64>,
    /// Stage of an active agent (1..k; agents with the same stage work at the same time). None when inactive.
    pub stage: Option<i64> }

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Step {
    pub position: i64,
    /// Stage of the step (1..k): steps of the same stage run at the same time.
    pub stage: i64,
    pub agent_id: String,
    pub agent_name: String,
    pub provider: String,
    /// "ollama" when the agent runs a local model through `provider`'s CLI (read from the agent, not stored with the step).
    #[serde(skip_serializing_if = "Option::is_none")] pub runtime: Option<String>,
    /// pending, running, done, failed, skipped, stopped. "waitingApproval" is added by the engine view while the
    /// step's agent waits for an approval (that state lives in memory with the approval itself).
    pub status: String,
    pub result: Option<String>,
    /// Very short summary the agent reported for the overall state (the details went to the next stage).
    pub summary: Option<String>,
    pub error: Option<String>,
    /// Configuration the last attempt used (JSON: name, provider, model, effort, instructions, skills).
    pub snapshot: Option<serde_json::Value>,
    pub steering: String,
    /// The task the approved plan gave this agent (JSON: task, expectedOutput, uses); None in a flow without a plan.
    pub task: Option<serde_json::Value>,
    pub attempts: i64,
    pub started_at: Option<String>,
    pub finished_at: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Flow {
    pub id: String,
    pub department_id: String,
    pub conversation_id: String,
    pub mode: String,
    pub language: String,
    pub request: String,
    pub references: Vec<String>,
    pub status: String,
    pub error: Option<String>,
    pub revision: i64,
    pub created_at: String,
    pub updated_at: String,
    /// The approved plan this flow runs (see plan_store.rs) and its goal and summary; None when the user's message started it directly.
    pub plan_id: Option<String>,
    pub plan: Option<serde_json::Value>,
    /// Optional text-only coordinator pass after a parallel final stage.
    pub consolidation: Option<Consolidation>,
    pub steps: Vec<Step>,
}
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Consolidation {
    pub coordinator_id: String,
    pub coordinator_name: String,
    /// pending, running, done, failed, stopped.
    pub status: String,
    pub result: Option<String>,
    pub error: Option<String>,
    pub attempts: i64,
}
impl Flow {
    pub(super) fn unfinished(&self) -> bool { matches!(self.status.as_str(), "running" | "failed" | "interrupted") }
    pub(super) fn step(&self, position: i64) -> Option<&Step> { self.steps.iter().find(|s| s.position == position) }
    /// Number of stages (the last stage number).
    pub(super) fn stages(&self) -> i64 { self.steps.iter().map(|s| s.stage).max().unwrap_or(0) }
    /// Steps of one stage, in order.
    pub(super) fn stage_steps(&self, stage: i64) -> impl Iterator<Item = &Step> { self.steps.iter().filter(move |s| s.stage == stage) }
    /// The stage the flow is at: the first one with a step not ended yet (pending, running or failed). None when every
    /// step ended (done, skipped or stopped).
    pub(super) fn current_stage(&self) -> Option<i64> { self.steps.iter().filter(|s| matches!(s.status.as_str(), "pending" | "running" | "failed")).map(|s| s.stage).min() }
}

// ---------------------------------------------------------------------------------------------------------------
// Activation and order

/// The present agents of a department: the active ones first in their order (1, 2, 3…), then the inactive ones.
pub(super) fn order_in(db: &Connection, department: &str) -> io::Result<Vec<OrderEntry>> {
    let mut q = db.prepare("SELECT id, name, provider, flow_position, flow_stage, runtime FROM agents WHERE department_id=?1 AND enabled=1 AND is_coordinator=0 ORDER BY flow_position IS NULL, rowid").map_err(db_err)?;
    let rows = q.query_map([department], |r| Ok(OrderEntry { agent_id: r.get(0)?, name: r.get(1)?, provider: r.get(2)?, position: r.get(3)?, stage: r.get(4)?, runtime: r.get(5)? })).map_err(db_err)?;
    let mut out = rows.collect::<rusqlite::Result<Vec<_>>>().map_err(db_err)?;
    // Active agents by stage, then by position; an active agent without a stage (older data) is its own stage after them.
    let key = |e: &OrderEntry| match e.position { None => (2, 0, 0), Some(p) => match e.stage { Some(st) => (0, st, p), None => (1, p, 0) } };
    out.sort_by_key(key);
    // Numbers shown are always 1..n (positions) and 1..k (stages), even if a hidden agent kept old ones.
    let (mut n, mut k, mut last) = (0, 0, None);
    for entry in out.iter_mut() {
        if entry.position.is_none() { entry.stage = None; continue; }
        let group = match entry.stage { Some(st) => (0, st), None => (1, entry.position.unwrap_or_default()) };
        if last != Some(group) { k += 1; last = Some(group); }
        n += 1;
        entry.position = Some(n);
        entry.stage = Some(k);
    }
    Ok(out)
}

/// Active agents in order (the steps a new flow would have).
pub(super) fn active_in(db: &Connection, department: &str) -> io::Result<Vec<OrderEntry>> { Ok(order_in(db, department)?.into_iter().filter(|e| e.position.is_some()).collect()) }

/// Sets which agents are active, their stages and their order: `stages` in order, each with its agents (empty stages are
/// left out); every other agent of the department becomes inactive. A chain is one agent per stage. Refused while the
/// department has an unfinished flow ("flow.locked"), with an unknown, hidden or foreign agent
/// ("flow.agentNotInDepartment") or a repeated one ("flow.duplicateAgent").
pub(super) fn set_stages_in(db: &mut Connection, department: &str, stages: &[Vec<String>]) -> io::Result<Vec<OrderEntry>> { set_stages_checked_in(db, department, stages, &|_| Ok(())) }
/// Like `set_stages_in`, with `check` run INSIDE the write transaction before anything is written (a stale base is then refused at the write).
pub(super) fn set_stages_checked_in(db: &mut Connection, department: &str, stages: &[Vec<String>], check: &dyn Fn(&Connection) -> io::Result<()>) -> io::Result<Vec<OrderEntry>> {
    let stages: Vec<&Vec<String>> = stages.iter().filter(|s| !s.is_empty()).collect();
    let agent_ids: Vec<String> = stages.iter().flat_map(|s| s.iter().cloned()).collect();
    let tx = db.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate).map_err(db_err)?;
    let exists: bool = tx.query_row("SELECT EXISTS(SELECT 1 FROM departments WHERE id=?1)", [department], |r| r.get(0)).map_err(db_err)?;
    if !exists { return Err(code("departmentNotFound")); }
    check(&tx)?;
    if unfinished_in(&tx, department)?.is_some() { return Err(code("locked")); }
    for (i, id) in agent_ids.iter().enumerate() {
        if agent_ids[..i].contains(id) { return Err(code("duplicateAgent")); }
        let coordinator: bool = tx.query_row("SELECT EXISTS(SELECT 1 FROM agents WHERE id=?1 AND department_id=?2 AND is_coordinator=1)", params![id, department], |r| r.get(0)).map_err(db_err)?;
        if coordinator { return Err(code("coordinatorNoTurn")); }
        let present: bool = tx.query_row("SELECT EXISTS(SELECT 1 FROM agents WHERE id=?1 AND department_id=?2 AND enabled=1)", params![id, department], |r| r.get(0)).map_err(db_err)?;
        if !present { return Err(code("agentNotInDepartment")); }
    }
    tx.execute("UPDATE agents SET flow_position=NULL, flow_stage=NULL WHERE department_id=?1", [department]).map_err(db_err)?;
    let mut position = 0;
    for (k, stage) in stages.iter().enumerate() {
        for id in stage.iter() {
            position += 1;
            tx.execute("UPDATE agents SET flow_position=?1, flow_stage=?2 WHERE id=?3", params![position, k as i64 + 1, id]).map_err(db_err)?;
        }
    }
    let out = order_in(&tx, department)?;
    tx.commit().map_err(db_err)?;
    Ok(out)
}
/// A chain: one agent per stage, in this order (the order of phase D.1).
#[allow(dead_code)]
pub(super) fn set_order_in(db: &mut Connection, department: &str, agent_ids: &[String]) -> io::Result<Vec<OrderEntry>> {
    set_stages_in(db, department, &agent_ids.iter().map(|id| vec![id.clone()]).collect::<Vec<_>>())
}
pub(super) fn set_stages(department: &str, stages: &[Vec<String>]) -> io::Result<Vec<OrderEntry>> { set_stages_in(&mut super::chat_storage::open_db()?, department, stages) }

// ---------------------------------------------------------------------------------------------------------------
// Flows

const FLOW_COLUMNS: &str = "id, department_id, conversation_id, mode, language, request, refs, status, error, revision, created_at, updated_at, plan_id";
fn flow_row(r: &rusqlite::Row) -> rusqlite::Result<Flow> {
    let refs: String = r.get(6)?;
    Ok(Flow { id: r.get(0)?, department_id: r.get(1)?, conversation_id: r.get(2)?, mode: r.get(3)?, language: r.get(4)?, request: r.get(5)?, references: serde_json::from_str(&refs).unwrap_or_default(),
        status: r.get(7)?, error: r.get(8)?, revision: r.get(9)?, created_at: r.get(10)?, updated_at: r.get(11)?, plan_id: r.get(12)?, plan: None, consolidation: None, steps: Vec::new() })
}
fn steps_in(db: &Connection, flow: &str) -> io::Result<Vec<Step>> {
    let mut q = db.prepare("SELECT position, agent_id, agent_name, provider, status, result, error, snapshot, steering, attempts, started_at, finished_at, stage, summary, task, (SELECT runtime FROM agents WHERE agents.id=flow_steps.agent_id) FROM flow_steps WHERE flow_id=?1 ORDER BY stage, position").map_err(db_err)?;
    let rows = q.query_map([flow], |r| {
        let snapshot: Option<String> = r.get(7)?;
        let task: Option<String> = r.get(14)?;
        Ok(Step { position: r.get(0)?, agent_id: r.get(1)?, agent_name: r.get(2)?, provider: r.get(3)?, status: r.get(4)?, result: r.get(5)?, error: r.get(6)?,
            snapshot: snapshot.and_then(|s| serde_json::from_str(&s).ok()), steering: r.get(8)?, attempts: r.get(9)?, started_at: r.get(10)?, finished_at: r.get(11)?, stage: r.get(12)?, summary: r.get(13)?, task: task.and_then(|t| serde_json::from_str(&t).ok()), runtime: r.get(15)? })
    }).map_err(db_err)?;
    rows.collect::<rusqlite::Result<Vec<_>>>().map_err(db_err)
}
pub(super) fn load_in(db: &Connection, id: &str) -> io::Result<Flow> {
    let mut flow = db.query_row(&format!("SELECT {FLOW_COLUMNS} FROM flows WHERE id=?1"), [id], flow_row).optional().map_err(db_err)?.ok_or_else(|| code("notFound"))?;
    flow.steps = steps_in(db, id)?;
    flow.consolidation = db.query_row("SELECT coordinator_id, coordinator_name, status, result, error, attempts FROM flow_consolidations WHERE flow_id=?1", [id], |r| Ok(Consolidation { coordinator_id: r.get(0)?, coordinator_name: r.get(1)?, status: r.get(2)?, result: r.get(3)?, error: r.get(4)?, attempts: r.get(5)? })).optional().map_err(db_err)?;
    if let Some(plan) = &flow.plan_id {
        flow.plan = db.query_row("SELECT goal, summary, revision FROM plans WHERE id=?1", [plan], |r| Ok(serde_json::json!({"goal": r.get::<_, String>(0)?, "summary": r.get::<_, String>(1)?, "revision": r.get::<_, i64>(2)?}))).optional().map_err(db_err)?;
        if let Some(view) = flow.plan.as_mut() {
            let raw: String = db.query_row("SELECT specs FROM plans WHERE id=?1", [plan], |r| r.get(0)).map_err(db_err)?;
            view["specs"] = serde_json::from_str(&raw).map_err(io::Error::other)?;
        }
    }
    Ok(flow)
}
pub(super) fn load(id: &str) -> io::Result<Flow> { load_in(&super::chat_storage::open_db()?, id) }

pub(super) fn unfinished_in(db: &Connection, department: &str) -> io::Result<Option<String>> {
    db.query_row(&format!("SELECT id FROM flows WHERE department_id=?1 AND status IN {UNFINISHED} ORDER BY rowid DESC LIMIT 1"), [department], |r| r.get(0)).optional().map_err(db_err)
}
/// The flow to show for a department: the unfinished one, otherwise the most recent one.
pub(super) fn latest_in(db: &Connection, department: &str) -> io::Result<Option<Flow>> {
    let id: Option<String> = match unfinished_in(db, department)? {
        Some(id) => Some(id),
        None => db.query_row("SELECT id FROM flows WHERE department_id=?1 ORDER BY rowid DESC LIMIT 1", [department], |r| r.get(0)).optional().map_err(db_err)?,
    };
    id.map(|id| load_in(db, &id)).transpose()
}
/// Every department with its latest flow (the unfinished one, otherwise the most recent), for the status of all
/// departments shown in the switcher and the scene. One connection for the whole read.
pub(super) fn latest_of_all() -> io::Result<Vec<(String, Option<Flow>)>> {
    let db = super::chat_storage::open_db()?;
    let ids: Vec<String> = {
        let mut q = db.prepare("SELECT id FROM departments ORDER BY rowid").map_err(db_err)?;
        let rows = q.query_map([], |r| r.get(0)).map_err(db_err)?;
        rows.collect::<rusqlite::Result<_>>().map_err(db_err)?
    };
    ids.into_iter().map(|id| { let flow = latest_in(&db, &id)?; Ok((id, flow)) }).collect()
}

pub(super) struct NewFlow<'a> { pub department: &'a str, pub conversation: &'a str, pub mode: &'a str, pub language: &'a str, pub request: &'a str, pub references: &'a [String],
    /// A flow started by an approved plan (see plan_store.rs); None for a flow started by the user's message.
    pub plan: Option<&'a PlanStart> }
/// What an approved plan gives its flow: the plan, the one task of each agent that takes part (an agent without a task
/// is left out and the stages are renumbered), and the line the chat shows for the approval.
#[derive(Debug)]
pub(super) struct PlanStart { pub checkout: Option<GitContext>, pub plan_id: String, pub tasks: Vec<(String, serde_json::Value)>, pub message: String }

/// Immutable context at the start of a flow. Older flows have no snapshot.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct GitContext {
    pub project_id: Option<String>,
    pub worktree_id: Option<String>,
    pub status: String,
    pub location: Option<super::git_review::TaskLocation>,
}

pub(super) fn ensure_git_context(db: &Connection) -> io::Result<()> {
    db.execute_batch("CREATE TABLE IF NOT EXISTS flow_git_context (
        flow_id TEXT PRIMARY KEY REFERENCES flows(id) ON DELETE CASCADE,
        snapshot TEXT NOT NULL
    );").map_err(db_err)
}

fn capture_git_context(db: &Connection, department: &str) -> io::Result<GitContext> {
    let project_id = super::chat_storage::active_project_id_in(db, department)?;
    let worktree_id = super::chat_storage::active_worktree_id_in(db, department)?;
    let location = project_id.as_deref().and_then(|project| {
        let roots = super::chat_refs::department_roots(department).ok()?;
        super::git_review::task_location(&roots, project, worktree_id.as_deref()).ok()
    });
    let status = if location.is_some() { "selected" } else if project_id.is_some() || worktree_id.is_some() { "unavailable" } else { "unselected" };
    Ok(GitContext { project_id, worktree_id, status: status.into(), location })
}

pub(super) fn git_context_in(db: &Connection, flow: &str) -> io::Result<Option<GitContext>> {
    let snapshot: Option<String> = db.query_row("SELECT snapshot FROM flow_git_context WHERE flow_id=?1", [flow], |r| r.get(0)).optional().map_err(db_err)?;
    snapshot.map(|s| serde_json::from_str(&s).map_err(io::Error::other)).transpose()
}

/// Creates a flow with one pending step per active agent, in order and with its stage, and saves the user's request in the shared chat,
/// all in one transaction. Refused when the department already has an unfinished flow ("flow.busy"), has no active
/// agent ("flow.noAgents"), or the chat is not the department's shared chat ("flow.invalidConversation").
pub(super) fn create_in(db: &mut Connection, new: &NewFlow) -> io::Result<Flow> { create_direct_in(db, new, &[]) }
/// `separate_from`: for a flow without a plan, the pending questions the user declared it separate from (`blocker_store::direct_guard_in`).
pub(super) fn create_direct_in(db: &mut Connection, new: &NewFlow, separate_from: &[String]) -> io::Result<Flow> {
    if new.request.trim().is_empty() || new.request.len() > MAX_REQUEST_BYTES || !matches!(new.mode, "simulated" | "live") || !matches!(new.language, "es" | "en") { return Err(code("invalidRequest")); }
    let checkout = new.plan.and_then(|p| p.checkout.as_ref());
    let git_context = match checkout {
        Some(selected) => selected.clone(),
        None => capture_git_context(db, new.department)?,
    };
    let tx = db.transaction().map_err(db_err)?;
    let general: bool = tx.query_row("SELECT EXISTS(SELECT 1 FROM conversations WHERE id=?1 AND department_id=?2 AND kind='general' AND deleted_at IS NULL)", params![new.conversation, new.department], |r| r.get(0)).map_err(db_err)?;
    if !general { return Err(code("invalidConversation")); }
    if unfinished_in(&tx, new.department)?.is_some() { return Err(code("busy")); }
    // A plan passed the barrier of the pending questions when it was saved (blocker_store.rs); a flow without one meets it here.
    if new.plan.is_none() { super::blocker_store::direct_guard_in(&tx, new.department, new.request, separate_from)?; }
    // A team change that was interrupted half way locks the department like an unfinished flow until the user decides.
    if super::config_batch::interrupted_in(&tx, new.department)?.is_some() { return Err(io::Error::other("config.interrupted")); }
    if let Some(selected) = checkout {
        super::chat_storage::set_work_scope_in(&tx, new.department, selected.project_id.as_deref(), selected.worktree_id.as_deref())?;
    }
    let mut steps = active_in(&tx, new.department)?;
    // A plan only runs the agents it gave a task; the stages (and positions) are renumbered without the others.
    if let Some(plan) = new.plan {
        steps.retain(|s| plan.tasks.iter().any(|(agent, _)| *agent == s.agent_id));
        if steps.len() != plan.tasks.len() { return Err(io::Error::other("plan.layoutChanged")); }
        for step in &mut steps {
            if let Some(n) = plan.tasks.iter().find(|(id,_)| id == &step.agent_id).and_then(|(_,t)| t["stage"].as_i64()) {
                step.stage = Some(n);
            }
        }
        steps.sort_by_key(|s| s.stage);
        let (mut position, mut stage, mut last) = (0, 0, None);
        for s in steps.iter_mut() {
            if last != Some(s.stage) { stage += 1; last = Some(s.stage); }
            position += 1;
            s.position = Some(position);
            s.stage = Some(stage);
        }
    }
    if steps.is_empty() { return Err(code("noAgents")); }
    let id = uuid::Uuid::new_v4().to_string();
    let refs = serde_json::to_string(new.references).map_err(io::Error::other)?;
    tx.execute("INSERT INTO flows(id, department_id, conversation_id, mode, language, request, refs, status, plan_id) VALUES(?1,?2,?3,?4,?5,?6,?7,'running',?8)",
        params![id, new.department, new.conversation, new.mode, new.language, new.request.trim(), refs, new.plan.map(|p| p.plan_id.as_str())]).map_err(db_err)?;
    tx.execute("INSERT INTO flow_git_context(flow_id,snapshot) VALUES(?1,?2)",
        params![id, serde_json::to_string(&git_context).map_err(io::Error::other)?]).map_err(db_err)?;
    for s in &steps {
        let task = new.plan.and_then(|p| p.tasks.iter().find(|(agent, _)| *agent == s.agent_id)).map(|(_, task)| task.to_string());
        tx.execute("INSERT INTO flow_steps(flow_id, position, stage, agent_id, agent_name, provider, status, task) VALUES(?1,?2,?3,?4,?5,?6,'pending',?7)", params![id, s.position, s.stage.unwrap_or(s.position.unwrap_or(1)), s.agent_id, s.name, s.provider, task]).map_err(db_err)?;
    }
    let last_stage = steps.iter().filter_map(|s| s.stage).max().unwrap_or(0);
    let parallel_final = steps.iter().filter(|s| s.stage == Some(last_stage)).count() > 1;
    if parallel_final && super::plan_store::coordinator_enabled_in(&tx, new.department)? {
        if let Some(coordinator) = super::plan_store::coordinator_in(&tx, new.department)? {
            tx.execute("INSERT INTO flow_consolidations(flow_id, coordinator_id, coordinator_name, status) VALUES(?1,?2,?3,'pending')", params![id, coordinator.id, coordinator.name]).map_err(db_err)?;
        }
    }
    // The user's request (or, for a plan, the line that says it was approved), addressed to the flow. agent_id/agent_name are the first step's agent (columns are required).
    let line = new.plan.map(|p| p.message.as_str()).unwrap_or(new.request).trim();
    tx.execute("INSERT INTO messages(id, conversation_id, role, agent_id, agent_name, body, mode, flow_id) VALUES(?1,?2,'user',?3,?4,?5,?6,?7)",
        params![uuid::Uuid::new_v4().to_string(), new.conversation, steps[0].agent_id, steps[0].name, line, new.mode, id]).map_err(db_err)?;
    if let Some(plan) = new.plan {
        super::plan_store::running_in(&tx, &plan.plan_id, &id)?;
    }
    let flow = load_in(&tx, &id)?;
    tx.commit().map_err(db_err)?;
    Ok(flow)
}
pub(super) fn create(new: &NewFlow, separate_from: &[String]) -> io::Result<Flow> { create_direct_in(&mut super::chat_storage::open_db()?, new, separate_from) }

pub(super) fn touch(db: &Connection, flow: &str) -> io::Result<()> {
    db.execute("UPDATE flows SET revision=revision+1, updated_at=CURRENT_TIMESTAMP WHERE id=?1", [flow]).map_err(db_err)?;
    Ok(())
}

/// A step starts (or starts again): running, one more attempt, with the configuration it uses.
pub(super) fn step_started_in(db: &Connection, flow: &str, position: i64, snapshot: &serde_json::Value) -> io::Result<()> {
    db.execute("UPDATE flow_steps SET status='running', attempts=attempts+1, snapshot=?3, run=NULL, error=NULL, started_at=CURRENT_TIMESTAMP, finished_at=NULL WHERE flow_id=?1 AND position=?2",
        params![flow, position, snapshot.to_string()]).map_err(db_err)?;
    touch(db, flow)
}
/// Run details of the step's latest attempt (see run_record.rs).
pub(super) fn step_run_in(db: &Connection, flow: &str, position: i64, run: &str) -> io::Result<()> {
    db.execute("UPDATE flow_steps SET run=?3 WHERE flow_id=?1 AND position=?2", params![flow, position, run]).map_err(db_err)?;
    Ok(())
}
/// A step finished: its result (and the agent's short summary) is kept and the result is posted in the shared chat
/// under the agent's name.
pub(super) fn step_done_in(db: &mut Connection, flow: &str, position: i64, text: &str, summary: Option<&str>) -> io::Result<()> {
    let tx = db.transaction().map_err(db_err)?;
    let f = load_in(&tx, flow)?;
    let step = f.step(position).ok_or_else(|| code("notFound"))?.clone();
    tx.execute("UPDATE flow_steps SET status='done', result=?3, summary=?4, error=NULL, finished_at=CURRENT_TIMESTAMP WHERE flow_id=?1 AND position=?2", params![flow, position, text, summary]).map_err(db_err)?;
    let model = step.snapshot.as_ref().and_then(|s| s["model"].as_str().map(str::to_owned));
    let effort = step.snapshot.as_ref().and_then(|s| s["effort"].as_str().map(str::to_owned));
    tx.execute("INSERT INTO messages(id, conversation_id, role, agent_id, agent_name, body, mode, model, effort, flow_id, flow_step) VALUES(?1,?2,'assistant',?3,?4,?5,?6,?7,?8,?9,?10)",
        params![uuid::Uuid::new_v4().to_string(), f.conversation_id, step.agent_id, step.agent_name, text, f.mode, model, effort, flow, position]).map_err(db_err)?;
    touch(&tx, flow)?;
    tx.commit().map_err(db_err)
}
/// A step failed: the flow waits for the user at that step (the other agents of its stage keep working, and the next
/// stage does not start until the user retries, passes on or stops).
pub(super) fn step_failed_in(db: &Connection, flow: &str, position: i64, error: &str) -> io::Result<()> {
    db.execute("UPDATE flow_steps SET status='failed', error=?3, finished_at=CURRENT_TIMESTAMP WHERE flow_id=?1 AND position=?2", params![flow, position, error]).map_err(db_err)?;
    db.execute("UPDATE flows SET status='failed', error=?2 WHERE id=?1 AND status='running'", params![flow, error]).map_err(db_err)?;
    touch(db, flow)
}
/// Error code of a step that ended without the files its plan task asked for (`producesFiles`).
pub(super) const NO_FILES: &str = "flow.noFiles";
/// A step that was meant to produce files ended without writing any: its reply is kept and posted in the chat, but the step
/// waits for the user like a failed one (retry, continue anyway, stop). Only this step pauses; its stage-mates keep working.
pub(super) fn step_no_files_in(db: &mut Connection, flow: &str, position: i64, text: &str, summary: Option<&str>) -> io::Result<()> {
    let tx = db.transaction().map_err(db_err)?;
    let f = load_in(&tx, flow)?;
    let step = f.step(position).ok_or_else(|| code("notFound"))?.clone();
    tx.execute("UPDATE flow_steps SET status='failed', result=?3, summary=?4, error=?5, finished_at=CURRENT_TIMESTAMP WHERE flow_id=?1 AND position=?2", params![flow, position, text, summary, NO_FILES]).map_err(db_err)?;
    tx.execute("UPDATE flows SET status='failed', error=?2 WHERE id=?1 AND status='running'", params![flow, NO_FILES]).map_err(db_err)?;
    let model = step.snapshot.as_ref().and_then(|s| s["model"].as_str().map(str::to_owned));
    let effort = step.snapshot.as_ref().and_then(|s| s["effort"].as_str().map(str::to_owned));
    tx.execute("INSERT INTO messages(id, conversation_id, role, agent_id, agent_name, body, mode, model, effort, flow_id, flow_step) VALUES(?1,?2,'assistant',?3,?4,?5,?6,?7,?8,?9,?10)",
        params![uuid::Uuid::new_v4().to_string(), f.conversation_id, step.agent_id, step.agent_name, text, f.mode, model, effort, flow, position]).map_err(db_err)?;
    touch(&tx, flow)?;
    tx.commit().map_err(db_err)
}
/// "Continue anyway": the steps that ended without files (`position` picks one, None every one) count as done, keeping their
/// result for the next stage and a trace of the warning (`error` stays `flow.noFiles` on a done step). The flow runs again
/// once no failed step is left. Refused ("flow.notPaused") when no such step waits.
pub(super) fn accept_in(db: &Connection, flow: &str, position: Option<i64>) -> io::Result<Flow> {
    let f = load_in(db, flow)?;
    if !matches!(f.status.as_str(), "failed" | "interrupted") { return Err(code("notPaused")); }
    let chosen: Vec<i64> = f.steps.iter().filter(|s| s.status == "failed" && s.error.as_deref() == Some(NO_FILES) && s.result.is_some() && position.is_none_or(|p| p == s.position)).map(|s| s.position).collect();
    if chosen.is_empty() { return Err(code("notPaused")); }
    for p in &chosen { db.execute("UPDATE flow_steps SET status='done' WHERE flow_id=?1 AND position=?2", params![flow, p]).map_err(db_err)?; }
    let still_failed: bool = db.query_row("SELECT EXISTS(SELECT 1 FROM flow_steps WHERE flow_id=?1 AND status='failed')", [flow], |r| r.get(0)).map_err(db_err)?;
    if !still_failed { db.execute("UPDATE flows SET status='running', error=NULL WHERE id=?1", [flow]).map_err(db_err)?; }
    touch(db, flow)?;
    load_in(db, flow)
}
/// The user's indication to a step, journalled BEFORE `wake` runs: `wake` is what makes a working step restart with it (the next attempt),
/// so the event is always stored while the step still has the attempt it was given on.
pub(super) fn steer_in(db: &Connection, flow: &str, position: i64, text: &str, wake: impl FnOnce()) -> io::Result<()> {
    add_steering_in(db, flow, position, text)?;
    super::task_interventions::record_in(db, flow, "steering", "human", Some(position), None, None);
    wake();
    Ok(())
}
/// What a human decision on a paused flow was taken on: the steps it applies to with the attempt each had, read BEFORE the action.
/// One decision is ONE journal event, however many parallel steps it covers: `step` and `attempt` are set only when exactly one step is
/// concerned, and the dedupe key lists every `position.attempt`, so a repeated request for the same decision is a duplicate and the same
/// decision on a later attempt is a new event.
fn decision_identity(targets: &[(i64, i64)]) -> (Option<i64>, Option<i64>, String) {
    let key = targets.iter().map(|(p, a)| format!("{p}.{a}")).collect::<Vec<_>>().join(",");
    match targets { [(p, a)] => (Some(*p), Some(*a), key), _ => (None, None, key) }
}
/// The user's choice on a paused flow (`action`: "retry", "skip" or "accept" = continue anyway). The identity of what is decided is captured
/// first, the action is applied, and the decision is journalled BEFORE this returns, so the caller wakes the driver only afterwards and the
/// next attempt (which raises `attempts`) can never be mistaken for the one decided on. Errors of the action itself are returned untouched
/// and record nothing; a failure to journal never fails the action (it marks the task's history incomplete, see task_interventions.rs).
pub(super) fn decide_in(db: &Connection, flow: &str, action: &str, position: Option<i64>) -> io::Result<Flow> {
    let before = load_in(db, flow)?;
    let targets: Vec<(i64, i64)> = before.steps.iter().filter(|s| s.status == "failed" && position.is_none_or(|p| p == s.position)).map(|s| (s.position, s.attempts)).collect();
    let after = match action { "accept" => accept_in(db, flow, position)?, "skip" => resume_in(db, flow, position, true)?, _ => resume_in(db, flow, position, false)? };
    let (step, attempt, ids) = decision_identity(&targets);
    let kind = match action { "accept" => "continue", "skip" => "skip", _ => "retry" };
    let key = if targets.is_empty() { None } else { Some(format!("{kind}:{ids}")) };
    super::task_interventions::record_in(db, flow, kind, "human", step, attempt, key.as_deref());
    Ok(after)
}
/// The user's decision to stop, journalled before the stop takes effect (the working steps and their attempts are read first).
pub(super) fn decide_stop_in(db: &Connection, flow: &str) -> io::Result<()> {
    let current = load_in(db, flow).inspect_err(|_| super::task_interventions::note_lost(flow))?;
    let targets: Vec<(i64, i64)> = current.steps.iter().filter(|s| matches!(s.status.as_str(), "running" | "failed")).map(|s| (s.position, s.attempts)).collect();
    let (step, attempt, _) = decision_identity(&targets);
    super::task_interventions::record_in(db, flow, "stop", "human", step, attempt, Some("stop"));
    Ok(())
}
/// The user stopped the flow: the working (or failed) step is marked stopped, the remaining ones skipped.
pub(super) fn stop_in(db: &Connection, flow: &str) -> io::Result<()> {
    db.execute("UPDATE flow_steps SET status='stopped', finished_at=CURRENT_TIMESTAMP WHERE flow_id=?1 AND status='running'", [flow]).map_err(db_err)?;
    db.execute("UPDATE flow_steps SET status='skipped' WHERE flow_id=?1 AND status='pending'", [flow]).map_err(db_err)?;
    db.execute(&format!("UPDATE flows SET status='stopped', finished_at=CURRENT_TIMESTAMP WHERE id=?1 AND status IN {UNFINISHED}"), [flow]).map_err(db_err)?;
    db.execute("UPDATE flow_consolidations SET status='stopped', updated_at=CURRENT_TIMESTAMP WHERE flow_id=?1 AND status IN ('pending','running','failed')", [flow]).map_err(db_err)?;
    touch(db, flow)
}
/// No pending step is left: the flow is done.
pub(super) fn finish_in(db: &Connection, flow: &str) -> io::Result<()> {
    let waiting: bool = db.query_row("SELECT EXISTS(SELECT 1 FROM flow_consolidations WHERE flow_id=?1 AND status IN ('pending','running','failed') )", [flow], |r| r.get(0)).map_err(db_err)?;
    if waiting { return Err(code("consolidation.notDone")); }
    db.execute("UPDATE flows SET status='done', error=NULL, finished_at=CURRENT_TIMESTAMP WHERE id=?1 AND status='running'", [flow]).map_err(db_err)?;
    touch(db, flow)
}
pub(super) fn consolidation_started_in(db: &Connection, flow: &str) -> io::Result<()> {
    let changed = db.execute("UPDATE flow_consolidations SET status='running', attempts=attempts+1, error=NULL, updated_at=CURRENT_TIMESTAMP WHERE flow_id=?1 AND status='pending'", [flow]).map_err(db_err)?;
    if changed == 0 { return Err(code("consolidation.notPending")); }
    touch(db, flow)
}
pub(super) fn consolidation_done_in(db: &mut Connection, flow: &str, result: &str) -> io::Result<()> {
    let tx = db.transaction().map_err(db_err)?;
    let f = load_in(&tx, flow)?;
    let c = f.consolidation.as_ref().ok_or_else(|| code("consolidation.notFound"))?;
    tx.execute("UPDATE flow_consolidations SET status='done', result=?2, error=NULL, updated_at=CURRENT_TIMESTAMP WHERE flow_id=?1 AND status='running'", params![flow, result]).map_err(db_err)?;
    tx.execute("INSERT INTO messages(id, conversation_id, role, agent_id, agent_name, body, mode, flow_id) VALUES(?1,?2,'assistant',?3,?4,?5,?6,?7)",
        params![uuid::Uuid::new_v4().to_string(), f.conversation_id, c.coordinator_id, c.coordinator_name, result, f.mode, flow]).map_err(db_err)?;
    touch(&tx, flow)?;
    tx.commit().map_err(db_err)
}
pub(super) fn consolidation_failed_in(db: &Connection, flow: &str, error: &str) -> io::Result<()> {
    db.execute("UPDATE flow_consolidations SET status='failed', error=?2, updated_at=CURRENT_TIMESTAMP WHERE flow_id=?1 AND status='running'", params![flow, error]).map_err(db_err)?;
    db.execute("UPDATE flows SET status='failed', error='flow.consolidationFailed' WHERE id=?1 AND status='running'", [flow]).map_err(db_err)?;
    touch(db, flow)
}
/// A failed or interrupted step goes again (`skip` false), or is passed over so the next stage continues with what
/// there is (`skip` true). `position` picks one step; None applies to every failed step. The flow runs again once no
/// failed step is left. Refused when the flow is not waiting for that choice ("flow.notPaused").
pub(super) fn resume_in(db: &Connection, flow: &str, position: Option<i64>, skip: bool) -> io::Result<Flow> {
    let f = load_in(db, flow)?;
    if !matches!(f.status.as_str(), "failed" | "interrupted") { return Err(code("notPaused")); }
    if position.is_none() && f.steps.iter().all(|s| s.status != "failed") && f.consolidation.as_ref().is_some_and(|c| matches!(c.status.as_str(), "failed" | "running")) {
        db.execute("UPDATE flow_consolidations SET status=?2, error=NULL, updated_at=CURRENT_TIMESTAMP WHERE flow_id=?1", params![flow, if skip { "skipped" } else { "pending" }]).map_err(db_err)?;
        db.execute("UPDATE flows SET status='running', error=NULL WHERE id=?1", [flow]).map_err(db_err)?;
        touch(db, flow)?;
        return load_in(db, flow);
    }
    let chosen: Vec<i64> = f.steps.iter().filter(|s| s.status == "failed" && position.is_none_or(|p| p == s.position)).map(|s| s.position).collect();
    if chosen.is_empty() { return Err(code("notPaused")); }
    for p in &chosen {
        db.execute("UPDATE flow_steps SET status=?3 WHERE flow_id=?1 AND position=?2", params![flow, p, if skip { "skipped" } else { "pending" }]).map_err(db_err)?;
    }
    let still_failed: bool = db.query_row("SELECT EXISTS(SELECT 1 FROM flow_steps WHERE flow_id=?1 AND status='failed')", [flow], |r| r.get(0)).map_err(db_err)?;
    if !still_failed { db.execute("UPDATE flows SET status='running', error=NULL WHERE id=?1", [flow]).map_err(db_err)?; }
    // Other steps still wait for a choice: the flow stays paused, but the chosen ones run meanwhile.
    else { db.execute("UPDATE flows SET status='failed' WHERE id=?1 AND status='interrupted'", [flow]).map_err(db_err)?; }
    touch(db, flow)?;
    load_in(db, flow)
}
/// Adds the user's indications ("steering") to a step; they go with its next (or current, restarted) attempt.
pub(super) fn add_steering_in(db: &Connection, flow: &str, position: i64, text: &str) -> io::Result<()> {
    let current: String = db.query_row("SELECT steering FROM flow_steps WHERE flow_id=?1 AND position=?2", params![flow, position], |r| r.get(0)).map_err(db_err)?;
    let next = if current.is_empty() { text.trim().to_owned() } else { format!("{current}\n\n{}", text.trim()) };
    if next.chars().count() > MAX_STEERING_CHARS { return Err(code("steeringTooLong")); }
    db.execute("UPDATE flow_steps SET steering=?3 WHERE flow_id=?1 AND position=?2", params![flow, position, next]).map_err(db_err)?;
    touch(db, flow)
}
/// The unfinished flow in which this agent is working now or still has to work (for "@agent" steering). A flow paused
/// by another agent's failure still takes steering for the agents of its stage that keep working.
pub(super) fn busy_step_in(db: &Connection, agent: &str) -> io::Result<Option<(String, i64, String)>> {
    db.query_row("SELECT s.flow_id, s.position, s.status FROM flow_steps s JOIN flows f ON f.id=s.flow_id WHERE (f.status='running' OR (f.status='failed' AND s.status='running')) AND s.agent_id=?1 AND s.status IN ('pending','running') ORDER BY f.rowid DESC LIMIT 1",
        [agent], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).optional().map_err(db_err)
}
/// Whether an agent takes part in an unfinished flow (it cannot be moved out of its department meanwhile).
pub(super) fn agent_in_unfinished_flow_in(db: &Connection, agent: &str) -> io::Result<bool> {
    db.query_row(&format!("SELECT EXISTS(SELECT 1 FROM flow_steps s JOIN flows f ON f.id=s.flow_id WHERE s.agent_id=?1 AND f.status IN {UNFINISHED}) OR EXISTS(SELECT 1 FROM flow_consolidations c JOIN flows f ON f.id=c.flow_id WHERE c.coordinator_id=?1 AND c.status IN ('pending','running','failed') AND f.status IN {UNFINISHED})"), [agent], |r| r.get(0)).map_err(db_err)
}
pub(super) fn agent_in_unfinished_flow(agent: &str) -> io::Result<bool> { agent_in_unfinished_flow_in(&super::chat_storage::open_db()?, agent) }

/// After a restart nothing is running any more: running flows become interrupted and their working step failed with
/// "flow.interrupted", so the user can retry it, pass on or stop. Returns how many flows were interrupted.
pub(super) fn recover_in(db: &Connection) -> io::Result<usize> {
    // A database that has not reached version 10 yet has no flows.
    let has: bool = db.query_row("SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='flows')", [], |r| r.get(0)).map_err(db_err)?;
    if !has { return Ok(0); }
    // Approval may have stopped between the Git operation and the flow transaction.
    if db.query_row("SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='plans')", [], |r| r.get::<_,bool>(0)).map_err(db_err)? {
        db.execute("UPDATE plans SET status='draft' WHERE status='approved' AND NOT EXISTS
            (SELECT 1 FROM flows WHERE flows.plan_id=plans.id)", []).map_err(db_err)?;
    }
    let ids: Vec<String> = {
        let mut q = db.prepare("SELECT id FROM flows WHERE status='running'").map_err(db_err)?;
        let rows = q.query_map([], |r| r.get(0)).map_err(db_err)?;
        rows.collect::<rusqlite::Result<_>>().map_err(db_err)?
    };
    for id in &ids {
        // The stage the flow was at: every step of it that was working or about to start is marked failed so it can
        // be retried (between two stages, that is the whole next stage). Steps already done keep their result.
        let stage: Option<i64> = db.query_row("SELECT MIN(stage) FROM flow_steps WHERE flow_id=?1 AND status IN ('pending','running','failed')", [id], |r| r.get(0)).map_err(db_err)?;
        match stage {
            Some(st) => {
                db.execute("UPDATE flow_steps SET status='failed', error='flow.interrupted', finished_at=CURRENT_TIMESTAMP WHERE flow_id=?1 AND stage=?2 AND status IN ('pending','running')", params![id, st]).map_err(db_err)?;
                db.execute("UPDATE flows SET status='interrupted', error='flow.interrupted' WHERE id=?1", [id]).map_err(db_err)?;
            }
            None => {
                let consolidation_open: bool = db.query_row("SELECT EXISTS(SELECT 1 FROM flow_consolidations WHERE flow_id=?1 AND status IN ('pending','running') )", [id], |r| r.get(0)).map_err(db_err)?;
                if consolidation_open {
                    db.execute("UPDATE flow_consolidations SET status='failed', error='flow.interrupted', updated_at=CURRENT_TIMESTAMP WHERE flow_id=?1 AND status IN ('pending','running')", [id]).map_err(db_err)?;
                    db.execute("UPDATE flows SET status='interrupted', error='flow.consolidationInterrupted' WHERE id=?1", [id]).map_err(db_err)?;
                } else {
                    db.execute("UPDATE flows SET status='done', finished_at=CURRENT_TIMESTAMP WHERE id=?1", [id]).map_err(db_err)?;
                }
            }
        }
        touch(db, id)?;
    }
    // A flow paused by a failure while other agents of its stage still worked: those are interrupted too.
    db.execute("UPDATE flow_steps SET status='failed', error='flow.interrupted', finished_at=CURRENT_TIMESTAMP WHERE status='running' AND flow_id IN (SELECT id FROM flows WHERE status='failed')", []).map_err(db_err)?;
    Ok(ids.len())
}

/// A step that the app's closing interrupted is resumed on its own at most this many times (a step that keeps killing
/// the app, or that the user keeps closing it on, then waits for a click like before).
pub(super) const MAX_AUTO_ATTEMPTS: i64 = 3;

/// What the app does on its own after a restart for one interrupted flow: `resume` are the steps it takes up again,
/// `held` the interrupted steps that wait for the user instead (they ran a terminal command, or were already tried
/// too many times). `consolidation` is true when the coordinator's final pass was the interrupted part.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ResumePlan { pub flow_id: String, pub language: String, pub resume: Vec<i64>, pub held: Vec<i64>, pub consolidation: bool }

/// Whether the step's agent started a terminal command in this flow during the step's latest attempt that did not end
/// (the engine closed in the middle of it): running it again could repeat its effects, so the user decides.
/// Approvals do not count: they live in memory, nothing was done before the user answered, and the resumed step asks again.
fn ran_commands_in(db: &Connection, flow: &str, step: &Step) -> bool {
    let Some(started) = step.started_at.as_deref() else { return false };
    db.query_row("SELECT EXISTS(SELECT 1 FROM command_runs WHERE status IN ('running','interrupted') AND json_extract(payload,'$.flowId')=?1 AND json_extract(payload,'$.agentId')=?2 AND created_at >= CAST(strftime('%s', ?3) AS INTEGER) - 2)", params![flow, step.agent_id, started], |r| r.get(0))
        // Not knowing is not a reason to repeat a command.
        .unwrap_or(true)
}

/// Looks at the flows `recover_in` just interrupted and says which steps can continue by themselves.
pub(super) fn resumable_in(db: &Connection) -> io::Result<Vec<ResumePlan>> {
    let has: bool = db.query_row("SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='flows')", [], |r| r.get(0)).map_err(db_err)?;
    if !has { return Ok(Vec::new()); }
    let ids: Vec<String> = {
        let mut q = db.prepare("SELECT id FROM flows WHERE status IN ('interrupted','failed') AND (error IN ('flow.interrupted','flow.consolidationInterrupted') OR EXISTS(SELECT 1 FROM flow_steps s WHERE s.flow_id=flows.id AND s.status='failed' AND s.error='flow.interrupted')) ORDER BY rowid").map_err(db_err)?;
        let rows = q.query_map([], |r| r.get(0)).map_err(db_err)?;
        rows.collect::<rusqlite::Result<_>>().map_err(db_err)?
    };
    let mut plans = Vec::new();
    for id in ids {
        let flow = load_in(db, &id)?;
        let interrupted: Vec<&Step> = flow.steps.iter().filter(|s| s.status == "failed" && s.error.as_deref() == Some("flow.interrupted")).collect();
        let consolidation = interrupted.is_empty() && flow.error.as_deref() == Some("flow.consolidationInterrupted") && flow.consolidation.as_ref().is_some_and(|c| c.status == "failed");
        if interrupted.is_empty() && !consolidation { continue; }
        let (mut resume, mut held) = (Vec::new(), Vec::new());
        for step in interrupted {
            // A step that never started (it was only waiting for its stage) has nothing to repeat.
            if step.attempts == 0 || step.started_at.is_none() { resume.push(step.position); }
            else if step.attempts >= MAX_AUTO_ATTEMPTS || ran_commands_in(db, &id, step) { held.push(step.position); }
            else { resume.push(step.position); }
        }
        if resume.is_empty() && !consolidation { continue; }
        plans.push(ResumePlan { flow_id: id, language: flow.language, resume, held, consolidation });
    }
    Ok(plans)
}

/// The indication the resumed step receives (as steering): it is not starting fresh.
pub(super) fn resume_note(language: &str) -> &'static str {
    if language == "en" { "AUTOMATIC NOTE: the app was closed while you were working on this step, so it starts again. Before redoing anything, check what you already wrote or changed in your folders (list and read them) and continue from there instead of repeating or overwriting finished work." }
    else { "NOTA AUTOMÁTICA: la app se cerró mientras trabajabas en este paso, así que empieza de nuevo. Antes de rehacer algo, revisa lo que ya escribiste o cambiaste en tus carpetas (lístalas y léelas) y continúa desde ahí en vez de repetir o sobrescribir trabajo terminado." }
}

/// Takes up the planned steps again (the same as the user pressing Retry on them, with the note above). Steps of the
/// plan that are no longer waiting (the user decided first) are left alone. Returns how many were resumed.
pub(super) fn auto_resume_in(db: &Connection, plan: &ResumePlan) -> io::Result<usize> {
    let mut resumed = 0;
    if plan.consolidation {
        if resume_in(db, &plan.flow_id, None, false).is_ok() { resumed += 1; }
        return Ok(resumed);
    }
    for position in &plan.resume {
        let Some(step) = load_in(db, &plan.flow_id)?.step(*position).cloned() else { continue };
        if step.status != "failed" || step.error.as_deref() != Some("flow.interrupted") { continue; }
        if step.attempts > 0 && add_steering_in(db, &plan.flow_id, *position, resume_note(&plan.language)).is_ok() { super::task_interventions::record_in(db, &plan.flow_id, "steering", "automatic", Some(*position), None, None); }
        if resume_in(db, &plan.flow_id, Some(*position), false).is_ok() { resumed += 1; }
    }
    Ok(resumed)
}

/// Results of the steps of the stages before the one of `position` (for the agents' flow_results tool): done steps
/// with their result, skipped or failed ones with their state. Agents of the same stage never read each other.
pub(super) fn previous_results(flow: &str, position: i64) -> io::Result<Vec<Step>> { previous_results_in(&super::chat_storage::open_db()?, flow, position) }
pub(super) fn previous_results_in(db: &Connection, flow: &str, position: i64) -> io::Result<Vec<Step>> {
    let f = load_in(db, flow)?;
    let stage = f.step(position).map(|s| s.stage).unwrap_or(position);
    Ok(f.steps.into_iter().filter(|s| s.stage < stage).collect())
}

/// Opens the database for a write done by the engine (same connection settings as every other caller).
pub(super) fn db() -> io::Result<Connection> { super::chat_storage::open_db() }

#[cfg(test)]
mod tests {
    use super::*;
    fn database() -> Connection {
        let mut db = Connection::open_in_memory().unwrap();
        super::super::chat_storage::prepare(&mut db).unwrap();
        db.execute_batch("PRAGMA foreign_keys=ON;
            INSERT INTO departments(id,name) VALUES('d1','Uno'),('d2','Dos');
            INSERT INTO conversations(id,department_id,kind,agent_id,title) VALUES('g1','d1','general',NULL,'General'),('g2','d2','general',NULL,'General');
            INSERT INTO agents(id,department_id,name,provider) VALUES('a','d1','ana','claude'),('b','d1','beto','codex'),('c','d1','caro','claude'),('z','d2','zoe','codex'),('l',NULL,'lobby','claude');").unwrap();
        db
    }
    fn ids(xs: &[&str]) -> Vec<String> { xs.iter().map(|s| s.to_string()).collect() }
    fn new<'a>(department: &'a str, conversation: &'a str, request: &'a str) -> NewFlow<'a> { NewFlow { department, conversation, mode: "simulated", language: "es", request, references: &[], plan: None } }

    fn journal(db: &Connection, flow: &str) -> Vec<(String, Option<i64>, Option<i64>)> {
        let mut q = db.prepare("SELECT kind, step, attempt FROM task_interventions WHERE flow_id=?1 AND origin='human' ORDER BY rowid").unwrap();
        q.query_map([flow], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).unwrap().map(|x| x.unwrap()).collect()
    }
    /// A flow of two steps in the same stage, both failed on their first attempt.
    fn paused_flow(db: &mut Connection) -> Flow {
        set_order_in(db, "d1", &ids(&["a", "b"])).unwrap();
        let flow = create_in(db, &new("d1", "g1", "hola")).unwrap();
        db.execute("UPDATE flow_steps SET stage=1 WHERE flow_id=?1", [&flow.id]).unwrap();
        for p in [1, 2] { step_started_in(db, &flow.id, p, &serde_json::json!({})).unwrap(); step_failed_in(db, &flow.id, p, "boom").unwrap(); }
        load_in(db, &flow.id).unwrap()
    }

    #[test]
    fn a_retry_is_journalled_with_the_attempt_it_decided_on_before_the_next_attempt_can_start() {
        let mut db = database();
        let flow = paused_flow(&mut db);
        decide_in(&db, &flow.id, "retry", Some(1)).unwrap();
        // The interval the driver opens: the next attempt starts right after the decision (the old order journalled AFTER this point).
        step_started_in(&db, &flow.id, 1, &serde_json::json!({})).unwrap();
        assert_eq!(load_in(&db, &flow.id).unwrap().steps[0].attempts, 2);
        assert_eq!(journal(&db, &flow.id), vec![("retry".to_string(), Some(1), Some(1))], "the decision names attempt 1, not the attempt it caused");
        // What reading the attempt late would have said, to show the difference the capture makes.
        assert_eq!(super::super::task_interventions::record_in(&db, &flow.id, "retry", "human", Some(1), None, None), super::super::task_interventions::Recorded::Added);
        assert_eq!(journal(&db, &flow.id).last().unwrap().2, Some(2));
        // The same decision again is refused by the action itself and adds nothing; on a later failed attempt it is a new decision.
        let before = journal(&db, &flow.id).len();
        assert_eq!(decide_in(&db, &flow.id, "retry", Some(1)).unwrap_err().to_string(), "flow.notPaused");
        assert_eq!(journal(&db, &flow.id).len(), before);
        step_failed_in(&db, &flow.id, 1, "boom again").unwrap();
        decide_in(&db, &flow.id, "retry", Some(1)).unwrap();
        assert_eq!(journal(&db, &flow.id).last().unwrap(), &("retry".to_string(), Some(1), Some(2)));
    }

    #[test]
    fn one_decision_over_parallel_failed_steps_is_one_event_and_a_repeat_of_it_is_a_duplicate() {
        let mut db = database();
        let flow = paused_flow(&mut db);
        decide_in(&db, &flow.id, "skip", None).unwrap();
        assert_eq!(journal(&db, &flow.id), vec![("skip".to_string(), None, None)], "one human decision, not one per step");
        let key: String = db.query_row("SELECT dedupe_key FROM task_interventions WHERE flow_id=?1", [&flow.id], |r| r.get(0)).unwrap();
        assert_eq!(key, "skip:1.1,2.1");
        // The same request repeated for the same attempts (a retried call) is a duplicate, not a second decision.
        assert_eq!(super::super::task_interventions::record_in(&db, &flow.id, "skip", "human", None, None, Some(&key)), super::super::task_interventions::Recorded::Duplicate);
        assert_eq!(journal(&db, &flow.id).len(), 1);
    }

    #[test]
    fn a_failing_journal_never_stops_the_users_decision_and_leaves_the_task_marked_incomplete() {
        let mut db = database();
        let flow = paused_flow(&mut db);
        db.execute_batch("CREATE TRIGGER no_journal BEFORE INSERT ON task_interventions BEGIN SELECT RAISE(ABORT, 'disk full'); END;").unwrap();
        let after = decide_in(&db, &flow.id, "retry", Some(2)).unwrap();
        assert_eq!(after.steps[1].status, "pending", "the retry happened");
        assert!(journal(&db, &flow.id).is_empty());
        assert!(super::super::task_interventions::gaps_in(&db).unwrap().contains(&flow.id));
    }

    #[test]
    fn an_indication_is_journalled_before_the_step_is_woken_to_restart_with_it() {
        let mut db = database();
        let flow = paused_flow(&mut db);
        let mut seen_at_wake = None;
        steer_in(&db, &flow.id, 1, "usa tablas", || {
            // The moment the driver would restart the step: the event must already be stored, with the attempt it was given on.
            seen_at_wake = Some(journal(&db, &flow.id));
            step_started_in(&db, &flow.id, 1, &serde_json::json!({})).unwrap();
        }).unwrap();
        assert_eq!(seen_at_wake.unwrap(), vec![("steering".to_string(), Some(1), Some(1))]);
        assert_eq!(journal(&db, &flow.id), vec![("steering".to_string(), Some(1), Some(1))], "and it still names attempt 1 once attempt 2 runs");
        assert_eq!(load_in(&db, &flow.id).unwrap().steps[0].steering, "usa tablas");
        // A refused indication (too long) records nothing and never wakes.
        let mut woke = false;
        assert!(steer_in(&db, &flow.id, 1, &"x".repeat(MAX_STEERING_CHARS + 1), || woke = true).is_err());
        assert!(!woke && journal(&db, &flow.id).len() == 1);
    }

    #[test]
    fn stopping_is_journalled_before_it_takes_effect_with_the_working_step() {
        let mut db = database();
        set_order_in(&mut db, "d1", &ids(&["a"])).unwrap();
        let flow = create_in(&mut db, &new("d1", "g1", "hola")).unwrap();
        step_started_in(&db, &flow.id, 1, &serde_json::json!({})).unwrap();
        decide_stop_in(&db, &flow.id).unwrap();
        stop_in(&db, &flow.id).unwrap();
        decide_stop_in(&db, &flow.id).unwrap();
        assert_eq!(journal(&db, &flow.id), vec![("stop".to_string(), Some(1), Some(1))], "the second request for the same stop is a duplicate");
    }

    #[test]
    fn git_context_is_saved_with_the_flow_and_never_recomputed_for_history() {
        let mut db=database();
        set_order_in(&mut db,"d1",&ids(&["a"])).unwrap();
        let flow=create_in(&mut db,&new("d1","g1","hola")).unwrap();
        let context=git_context_in(&db,&flow.id).unwrap().unwrap();
        assert_eq!(context.status,"unselected");
        assert!(context.location.is_none());
        db.execute("INSERT INTO app_state(key,value) VALUES('active_project:d1','folder:later')",[]).unwrap();
        assert_eq!(git_context_in(&db,&flow.id).unwrap().unwrap().status,"unselected");
        db.execute("DELETE FROM flow_git_context WHERE flow_id=?1",[&flow.id]).unwrap();
        assert!(git_context_in(&db,&flow.id).unwrap().is_none(),"older flows have no inferred snapshot");
    }

    #[test]
    fn a_local_agents_steps_and_order_entry_say_so_for_the_labels() {
        let mut db = database();
        db.execute("UPDATE agents SET runtime='ollama' WHERE id='b'", []).unwrap();
        let order = set_order_in(&mut db, "d1", &ids(&["a", "b"])).unwrap();
        assert_eq!(order.iter().map(|e| (e.agent_id.as_str(), e.runtime.as_deref())).collect::<Vec<_>>(), vec![("a", None), ("b", Some("ollama")), ("c", None)]);
        let flow = create_in(&mut db, &new("d1", "g1", "hola")).unwrap();
        let steps = steps_in(&db, &flow.id).unwrap();
        assert_eq!(steps.iter().map(|s| (s.agent_id.as_str(), s.runtime.as_deref())).collect::<Vec<_>>(), vec![("a", None), ("b", Some("ollama"))]);
    }

    #[test]
    fn order_is_saved_per_department_and_validated() {
        let mut db = database();
        assert!(order_in(&db, "d1").unwrap().iter().all(|e| e.position.is_none()), "nobody is active after the migration");
        let order = set_order_in(&mut db, "d1", &ids(&["c", "a"])).unwrap();
        assert_eq!(order.iter().map(|e| (e.agent_id.as_str(), e.position)).collect::<Vec<_>>(), vec![("c", Some(1)), ("a", Some(2)), ("b", None)]);
        assert_eq!(set_order_in(&mut db, "d1", &ids(&["a", "a"])).unwrap_err().to_string(), "flow.duplicateAgent");
        assert_eq!(set_order_in(&mut db, "d1", &ids(&["z"])).unwrap_err().to_string(), "flow.agentNotInDepartment", "another department's agent");
        assert_eq!(set_order_in(&mut db, "d1", &ids(&["l"])).unwrap_err().to_string(), "flow.agentNotInDepartment", "lobby agents never take part");
        assert!(order_in(&db, "d2").unwrap().iter().all(|e| e.position.is_none()), "departments are independent");
        // A hidden agent keeps its number but is left out, and the shown numbers stay 1..n.
        db.execute("UPDATE agents SET enabled=0 WHERE id='c'", []).unwrap();
        assert_eq!(active_in(&db, "d1").unwrap().iter().map(|e| (e.agent_id.as_str(), e.position)).collect::<Vec<_>>(), vec![("a", Some(1))]);
    }

    #[test]
    fn a_team_change_interrupted_half_way_blocks_new_flows_until_the_user_decides() {
        let mut db = database();
        set_order_in(&mut db, "d1", &ids(&["b", "a"])).unwrap();
        db.execute_batch("INSERT INTO config_batches(id, department_id, status, revision, created_at, applying_at, interrupted_at) VALUES('x','d1','pending','r',1,2,3);").unwrap();
        assert_eq!(create_in(&mut db, &new("d1", "g1", "hola")).unwrap_err().to_string(), "config.interrupted");
        db.execute("UPDATE config_batches SET status='applied', interrupted_at=NULL", []).unwrap();
        create_in(&mut db, &new("d1", "g1", "hola")).unwrap();
    }

    #[test]
    fn a_flow_follows_the_order_and_locks_changes_until_it_ends() {
        let mut db = database();
        assert_eq!(create_in(&mut db, &new("d1", "g1", "hola")).unwrap_err().to_string(), "flow.noAgents");
        set_order_in(&mut db, "d1", &ids(&["b", "a"])).unwrap();
        assert_eq!(create_in(&mut db, &new("d1", "g2", "hola")).unwrap_err().to_string(), "flow.invalidConversation", "another department's chat");
        let flow = create_in(&mut db, &new("d1", "g1", "haz el informe")).unwrap();
        assert_eq!(flow.steps.iter().map(|s| (s.position, s.agent_name.as_str(), s.status.as_str())).collect::<Vec<_>>(), vec![(1, "beto", "pending"), (2, "ana", "pending")]);
        assert_eq!(create_in(&mut db, &new("d1", "g1", "otra")).unwrap_err().to_string(), "flow.busy");
        assert_eq!(set_order_in(&mut db, "d1", &ids(&["a"])).unwrap_err().to_string(), "flow.locked");
        assert!(agent_in_unfinished_flow_in(&db, "a").unwrap() && !agent_in_unfinished_flow_in(&db, "c").unwrap());
        // Another department is not affected.
        set_order_in(&mut db, "d2", &ids(&["z"])).unwrap();
        create_in(&mut db, &new("d2", "g2", "x")).unwrap();
        // Steps: the first finishes and its result goes to the chat; the second fails; retry; done.
        step_started_in(&db, &flow.id, 1, &serde_json::json!({"model": "m1"})).unwrap();
        assert_eq!(busy_step_in(&db, "b").unwrap().map(|x| x.2), Some("running".into()));
        assert_eq!(busy_step_in(&db, "a").unwrap().map(|x| x.2), Some("pending".into()));
        step_done_in(&mut db, &flow.id, 1, "resultado uno", None).unwrap();
        step_started_in(&db, &flow.id, 2, &serde_json::json!({})).unwrap();
        step_failed_in(&db, &flow.id, 2, "boom").unwrap();
        let failed = load_in(&db, &flow.id).unwrap();
        assert_eq!((failed.status.as_str(), failed.steps[1].status.as_str()), ("failed", "failed"));
        assert!(busy_step_in(&db, "a").unwrap().is_none(), "a paused flow takes no steering");
        assert_eq!(resume_in(&db, &flow.id, None, false).unwrap().steps[1].status, "pending");
        assert_eq!(resume_in(&db, &flow.id, None, false).unwrap_err().to_string(), "flow.notPaused");
        step_started_in(&db, &flow.id, 2, &serde_json::json!({})).unwrap();
        step_done_in(&mut db, &flow.id, 2, "final", None).unwrap();
        finish_in(&db, &flow.id).unwrap();
        let done = load_in(&db, &flow.id).unwrap();
        assert_eq!((done.status.as_str(), done.steps[1].attempts), ("done", 2));
        set_order_in(&mut db, "d1", &ids(&["a"])).unwrap();
        let messages: Vec<(String, String, Option<i64>)> = db.prepare("SELECT role, body, flow_step FROM messages WHERE flow_id=?1 ORDER BY rowid").unwrap().query_map([&flow.id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).unwrap().map(Result::unwrap).collect();
        assert_eq!(messages, vec![("user".into(), "haz el informe".into(), None), ("assistant".into(), "resultado uno".into(), Some(1)), ("assistant".into(), "final".into(), Some(2))]);
        let model: Option<String> = db.query_row("SELECT model FROM messages WHERE flow_id=?1 AND flow_step=1", [&flow.id], |r| r.get(0)).unwrap();
        assert_eq!(model.as_deref(), Some("m1"), "the message says which model the step used");
    }

    #[test]
    fn skipping_stopping_steering_and_restart_recovery() {
        let mut db = database();
        set_order_in(&mut db, "d1", &ids(&["a", "b", "c"])).unwrap();
        let flow = create_in(&mut db, &new("d1", "g1", "pedido")).unwrap();
        add_steering_in(&db, &flow.id, 2, "usa tablas").unwrap();
        add_steering_in(&db, &flow.id, 2, "y sé breve").unwrap();
        assert_eq!(load_in(&db, &flow.id).unwrap().steps[1].steering, "usa tablas\n\ny sé breve");
        step_started_in(&db, &flow.id, 1, &serde_json::json!({})).unwrap();
        // Restart in the middle of step 1.
        assert_eq!(recover_in(&db).unwrap(), 1);
        let interrupted = load_in(&db, &flow.id).unwrap();
        assert_eq!((interrupted.status.as_str(), interrupted.steps[0].status.as_str(), interrupted.steps[0].error.as_deref()), ("interrupted", "failed", Some("flow.interrupted")));
        assert_eq!(recover_in(&db).unwrap(), 0, "nothing left running");
        // Pass on: step 1 skipped, the flow runs again from step 2.
        let resumed = resume_in(&db, &flow.id, None, true).unwrap();
        assert_eq!((resumed.status.as_str(), resumed.steps[0].status.as_str(), resumed.steps[1].status.as_str()), ("running", "skipped", "pending"));
        step_started_in(&db, &flow.id, 2, &serde_json::json!({})).unwrap();
        stop_in(&db, &flow.id).unwrap();
        let stopped = load_in(&db, &flow.id).unwrap();
        assert_eq!(stopped.steps.iter().map(|s| s.status.as_str()).collect::<Vec<_>>(), vec!["skipped", "stopped", "skipped"]);
        assert_eq!(stopped.status, "stopped");
        assert_eq!(latest_in(&db, "d1").unwrap().unwrap().id, flow.id, "the last flow is still shown");
        // Restart between two steps: the next pending step is the one marked to retry.
        let next = create_in(&mut db, &new("d1", "g1", "otro")).unwrap();
        step_started_in(&db, &next.id, 1, &serde_json::json!({})).unwrap();
        step_done_in(&mut db, &next.id, 1, "uno", None).unwrap();
        recover_in(&db).unwrap();
        let between = load_in(&db, &next.id).unwrap();
        assert_eq!((between.status.as_str(), between.steps[1].status.as_str()), ("interrupted", "failed"));
    }

    #[test]
    fn migration_keeps_existing_agents_messages_and_runs_untouched() {
        let db = database();
        let version: i64 = db.pragma_query_value(None, "user_version", |r| r.get(0)).unwrap();
        assert_eq!(version, 20);
        let (agents, positions): (i64, i64) = db.query_row("SELECT COUNT(*), COUNT(flow_position) + COUNT(flow_stage) FROM agents", [], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
        assert_eq!((agents, positions), (5, 0));
    }

    fn stages(xs: &[&[&str]]) -> Vec<Vec<String>> { xs.iter().map(|s| ids(s)).collect() }

    #[test]
    fn stages_are_saved_numbered_and_copied_into_new_flows() {
        let mut db = database();
        let order = set_stages_in(&mut db, "d1", &stages(&[&["c"], &[], &["a", "b"]])).unwrap();
        assert_eq!(order.iter().map(|e| (e.agent_id.as_str(), e.position, e.stage)).collect::<Vec<_>>(), vec![("c", Some(1), Some(1)), ("a", Some(2), Some(2)), ("b", Some(3), Some(2))], "empty stages are left out and numbers stay 1..k");
        assert_eq!(set_stages_in(&mut db, "d1", &stages(&[&["a"], &["a"]])).unwrap_err().to_string(), "flow.duplicateAgent", "each agent once per flow, also across stages");
        // A chain (the older API) is one agent per stage.
        let chain = set_order_in(&mut db, "d1", &ids(&["b", "a"])).unwrap();
        assert_eq!(chain.iter().map(|e| e.stage).collect::<Vec<_>>(), vec![Some(1), Some(2), None]);
        // All at once: a single stage.
        set_stages_in(&mut db, "d1", &stages(&[&["a", "b", "c"]])).unwrap();
        let flow = create_in(&mut db, &new("d1", "g1", "todos")).unwrap();
        assert_eq!(flow.steps.iter().map(|s| (s.position, s.stage)).collect::<Vec<_>>(), vec![(1, 1), (2, 1), (3, 1)]);
        assert_eq!((flow.stages(), flow.current_stage()), (1, Some(1)));
        // A hidden agent keeps its stage, the others are renumbered around it.
        stop_in(&db, &flow.id).unwrap();
        set_stages_in(&mut db, "d1", &stages(&[&["a"], &["b"], &["c"]])).unwrap();
        db.execute("UPDATE agents SET enabled=0 WHERE id='b'", []).unwrap();
        assert_eq!(active_in(&db, "d1").unwrap().iter().map(|e| (e.agent_id.as_str(), e.stage)).collect::<Vec<_>>(), vec![("a", Some(1)), ("c", Some(2))]);
    }

    #[test]
    fn a_step_without_the_files_it_was_planned_to_make_pauses_and_can_retry_continue_or_stop() {
        let mut db = database();
        set_stages_in(&mut db, "d1", &stages(&[&["a", "b"], &["c"]])).unwrap();
        let flow = create_in(&mut db, &new("d1", "g1", "paralelo")).unwrap();
        step_started_in(&db, &flow.id, 1, &serde_json::json!({})).unwrap();
        step_started_in(&db, &flow.id, 2, &serde_json::json!({})).unwrap();
        // a ends without files: it waits like a failed step, keeping its reply (also posted in the chat); b is not touched.
        step_no_files_in(&mut db, &flow.id, 1, "pegué el código aquí", Some("sin archivos")).unwrap();
        let paused = load_in(&db, &flow.id).unwrap();
        assert_eq!((paused.status.as_str(), paused.steps[0].status.as_str(), paused.steps[0].error.as_deref(), paused.steps[0].result.as_deref()), ("failed", "failed", Some(NO_FILES), Some("pegué el código aquí")));
        assert_eq!(paused.steps[1].status, "running", "a stage-mate keeps working");
        assert_eq!(paused.current_stage(), Some(1), "the next stage does not start");
        // Only a no-files step can be accepted: an ordinary failure cannot.
        step_failed_in(&db, &flow.id, 2, "boom").unwrap();
        assert_eq!(accept_in(&db, &flow.id, Some(2)).unwrap_err().to_string(), "flow.notPaused");
        // Continue anyway on a: it counts as done with its result, the warning stays on it; b still waits for its own decision.
        let accepted = accept_in(&db, &flow.id, Some(1)).unwrap();
        assert_eq!((accepted.status.as_str(), accepted.steps[0].status.as_str(), accepted.steps[0].error.as_deref()), ("failed", "done", Some(NO_FILES)));
        resume_in(&db, &flow.id, Some(2), true).unwrap();
        let next = load_in(&db, &flow.id).unwrap();
        assert_eq!((next.status.as_str(), next.current_stage()), ("running", Some(2)));
        assert_eq!(previous_results_in(&db, &flow.id, 3).unwrap().iter().find(|s| s.position == 1).and_then(|s| s.result.clone()).as_deref(), Some("pegué el código aquí"), "the next stage reads the accepted result");
        // Retry runs the step again; stop ends the flow.
        let mut db2 = database();
        set_order_in(&mut db2, "d1", &ids(&["a", "b"])).unwrap();
        let f2 = create_in(&mut db2, &new("d1", "g1", "cadena")).unwrap();
        step_started_in(&db2, &f2.id, 1, &serde_json::json!({})).unwrap();
        step_no_files_in(&mut db2, &f2.id, 1, "texto", None).unwrap();
        assert_eq!(load_in(&db2, &f2.id).unwrap().status, "failed");
        let retried = resume_in(&db2, &f2.id, None, false).unwrap();
        assert_eq!((retried.status.as_str(), retried.steps[0].status.as_str()), ("running", "pending"));
        step_started_in(&db2, &f2.id, 1, &serde_json::json!({})).unwrap();
        step_no_files_in(&mut db2, &f2.id, 1, "otra vez texto", None).unwrap();
        stop_in(&db2, &f2.id).unwrap();
        let stopped = load_in(&db2, &f2.id).unwrap();
        assert_eq!((stopped.status.as_str(), stopped.steps[1].status.as_str()), ("stopped", "skipped"));
    }

    #[test]
    fn a_parallel_stage_pauses_on_one_failure_and_resumes_per_step() {
        let mut db = database();
        set_stages_in(&mut db, "d1", &stages(&[&["a", "b"], &["c"]])).unwrap();
        let flow = create_in(&mut db, &new("d1", "g1", "paralelo")).unwrap();
        step_started_in(&db, &flow.id, 1, &serde_json::json!({})).unwrap();
        step_started_in(&db, &flow.id, 2, &serde_json::json!({})).unwrap();
        step_failed_in(&db, &flow.id, 1, "boom").unwrap();
        // b still works in the paused flow and still takes steering.
        assert_eq!(busy_step_in(&db, "b").unwrap().map(|x| x.1), Some(2));
        assert!(busy_step_in(&db, "c").unwrap().is_none(), "the next stage takes no steering while the flow is paused");
        step_done_in(&mut db, &flow.id, 2, "B", Some("hizo B")).unwrap();
        let paused = load_in(&db, &flow.id).unwrap();
        assert_eq!((paused.status.as_str(), paused.current_stage()), ("failed", Some(1)), "the stage is not over while a step failed");
        assert_eq!(paused.steps[1].summary.as_deref(), Some("hizo B"));
        assert_eq!(resume_in(&db, &flow.id, Some(3), false).unwrap_err().to_string(), "flow.notPaused", "only a failed step can be chosen");
        let resumed = resume_in(&db, &flow.id, Some(1), true).unwrap();
        assert_eq!((resumed.status.as_str(), resumed.current_stage()), ("running", Some(2)));
        assert_eq!(previous_results_in(&db, &flow.id, 3).unwrap().len(), 2, "the next stage reads the whole previous stage");
        assert!(previous_results_in(&db, &flow.id, 2).unwrap().is_empty(), "agents of the same stage never read each other");
        // Two failures: resuming one keeps the flow paused until the other is decided.
        let mut db2 = database();
        set_stages_in(&mut db2, "d1", &stages(&[&["a", "b"]])).unwrap();
        let f2 = create_in(&mut db2, &new("d1", "g1", "dos fallos")).unwrap();
        step_failed_in(&db2, &f2.id, 1, "x").unwrap();
        step_failed_in(&db2, &f2.id, 2, "y").unwrap();
        assert_eq!(resume_in(&db2, &f2.id, Some(2), false).unwrap().status, "failed");
        assert_eq!(resume_in(&db2, &f2.id, None, false).unwrap().status, "running");
    }

    #[test]
    fn a_parallel_final_stage_persists_coordinator_consolidation_and_can_retry_it() {
        let mut db = database();
        super::super::plan_store::set_coordinator_in(&mut db, "d1", Some("a")).unwrap();
        super::super::plan_store::set_enabled_in(&mut db, "d1", true).unwrap();
        set_stages_in(&mut db, "d1", &[ids(&["b", "c"])]).unwrap();
        let f = create_in(&mut db, &new("d1", "g1", "Haz un informe")).unwrap();
        let c = f.consolidation.unwrap();
        assert_eq!((c.coordinator_id.as_str(), c.coordinator_name.as_str(), c.status.as_str()), ("a", "ana", "pending"));
        assert!(agent_in_unfinished_flow_in(&db, "a").unwrap(), "the coordinator cannot be moved or deleted while its synthesis is pending");

        for p in [1, 2] { step_started_in(&db, &f.id, p, &serde_json::json!({})).unwrap(); step_done_in(&mut db, &f.id, p, &format!("result {p}"), None).unwrap(); }
        consolidation_started_in(&db, &f.id).unwrap();
        consolidation_failed_in(&db, &f.id, "provider unavailable").unwrap();
        let paused = load_in(&db, &f.id).unwrap();
        assert_eq!((paused.status.as_str(), paused.consolidation.as_ref().unwrap().status.as_str()), ("failed", "failed"));

        let resumed = resume_in(&db, &f.id, None, false).unwrap();
        assert_eq!((resumed.status.as_str(), resumed.consolidation.as_ref().unwrap().status.as_str()), ("running", "pending"));
        consolidation_started_in(&db, &f.id).unwrap();
        consolidation_done_in(&mut db, &f.id, "Síntesis sin integrar archivos").unwrap();
        assert_eq!(load_in(&db, &f.id).unwrap().consolidation.unwrap().result.as_deref(), Some("Síntesis sin integrar archivos"));
        finish_in(&db, &f.id).unwrap();
        assert_eq!(load_in(&db, &f.id).unwrap().status, "done");
        assert!(!agent_in_unfinished_flow_in(&db, "a").unwrap(), "the coordinator unlocks when the flow ends");
        let messages: i64 = db.query_row("SELECT COUNT(*) FROM messages WHERE flow_id=?1 AND role='assistant' AND agent_id='a'", [&f.id], |r| r.get(0)).unwrap();
        assert_eq!(messages, 1, "the coordinator delivery is persisted in the shared chat");

        let mut restarted = database();
        super::super::plan_store::set_coordinator_in(&mut restarted, "d1", Some("a")).unwrap();
        super::super::plan_store::set_enabled_in(&mut restarted, "d1", true).unwrap();
        set_stages_in(&mut restarted, "d1", &[ids(&["b", "c"])]).unwrap();
        let interrupted = create_in(&mut restarted, &new("d1", "g1", "Otro informe")).unwrap();
        restarted.execute("UPDATE flow_steps SET status='done' WHERE flow_id=?1", [&interrupted.id]).unwrap();
        consolidation_started_in(&restarted, &interrupted.id).unwrap();
        recover_in(&restarted).unwrap();
        let recovered = load_in(&restarted, &interrupted.id).unwrap();
        assert_eq!((recovered.status.as_str(), recovered.consolidation.as_ref().unwrap().status.as_str()), ("interrupted", "failed"));
        let retried = resume_in(&restarted, &interrupted.id, None, false).unwrap();
        assert_eq!((retried.status.as_str(), retried.consolidation.as_ref().unwrap().status.as_str()), ("running", "pending"));
    }

    #[test]
    fn a_restart_interrupts_the_whole_current_stage() {
        let mut db = database();
        set_stages_in(&mut db, "d1", &stages(&[&["a"], &["b", "c"]])).unwrap();
        let flow = create_in(&mut db, &new("d1", "g1", "x")).unwrap();
        step_started_in(&db, &flow.id, 1, &serde_json::json!({})).unwrap();
        step_done_in(&mut db, &flow.id, 1, "A", None).unwrap();
        // Between stages: both steps of stage 2 are marked to retry.
        recover_in(&db).unwrap();
        let f = load_in(&db, &flow.id).unwrap();
        assert_eq!(f.steps.iter().map(|s| s.status.as_str()).collect::<Vec<_>>(), vec!["done", "failed", "failed"]);
        assert_eq!(resume_in(&db, &flow.id, None, false).unwrap().steps.iter().filter(|s| s.status == "pending").count(), 2);
    }

    #[test]
    fn after_a_restart_interrupted_steps_resume_on_their_own_unless_they_ran_commands_or_were_tried_too_often() {
        let mut db = database();
        set_order_in(&mut db, "d1", &ids(&["a", "b", "c"])).unwrap();
        let flow = create_in(&mut db, &new("d1", "g1", "pedido")).unwrap();
        step_started_in(&db, &flow.id, 1, &serde_json::json!({})).unwrap();
        step_done_in(&mut db, &flow.id, 1, "uno", None).unwrap();
        step_started_in(&db, &flow.id, 2, &serde_json::json!({})).unwrap();
        recover_in(&db).unwrap();
        let plans = resumable_in(&db).unwrap();
        assert_eq!(plans.len(), 1);
        assert_eq!((plans[0].resume.clone(), plans[0].held.clone()), (vec![2], vec![]));
        // Taking it up again is a Retry with the note; the step before it keeps its result.
        assert_eq!(auto_resume_in(&db, &plans[0]).unwrap(), 1);
        let after = load_in(&db, &flow.id).unwrap();
        assert_eq!((after.status.as_str(), after.steps[0].status.as_str(), after.steps[1].status.as_str()), ("running", "done", "pending"));
        assert!(after.steps[1].steering.starts_with("NOTA AUTOMÁTICA"));
        // Nothing left to do a second time (the user may have decided first).
        assert_eq!(auto_resume_in(&db, &plans[0]).unwrap(), 0);

        // A step that started a command that never ended waits for the user.
        step_started_in(&db, &flow.id, 2, &serde_json::json!({})).unwrap();
        db.execute("INSERT INTO command_runs(id,department_id,status,payload) VALUES('r1','d1','running',?1)", [serde_json::json!({"flowId": flow.id, "agentId": "b"}).to_string()]).unwrap();
        recover_in(&db).unwrap();
        assert!(resumable_in(&db).unwrap().is_empty(), "held steps are not resumed");
        let held = load_in(&db, &flow.id).unwrap();
        assert_eq!((held.status.as_str(), held.steps[1].status.as_str()), ("interrupted", "failed"));
        // A command of another agent does not hold it.
        db.execute("UPDATE command_runs SET payload=?1", [serde_json::json!({"flowId": flow.id, "agentId": "c"}).to_string()]).unwrap();
        assert_eq!(resumable_in(&db).unwrap()[0].resume, vec![2]);

        // Too many attempts: back to a click.
        db.execute("UPDATE flow_steps SET attempts=?2 WHERE flow_id=?1 AND position=2", params![flow.id, MAX_AUTO_ATTEMPTS]).unwrap();
        assert!(resumable_in(&db).unwrap().is_empty());
    }
}
