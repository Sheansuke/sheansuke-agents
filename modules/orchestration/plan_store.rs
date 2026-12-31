//! Plans of the planning coordinator: persistence, validation, the Markdown file and the coordinator role.
//!
//! A department can have one coordinator (an ordinary agent marked with `agents.is_coordinator`, never with a turn in the
//! flow) and a switch (`departments.coordinator_enabled`). With the switch on, the user's message in the shared chat opens
//! a read-only planning conversation with the coordinator (coordinator.rs). The coordinator can only leave a DRAFT plan
//! (`propose_plan`); nothing starts until the user approves it. The plan lives in the `plans` table (source of truth) and as
//! Markdown in `<department folder>/plans/`, rewritten at every change and extended with a "Result" section when the flow
//! ends. Every check below runs in the engine: the coordinator's output is never trusted.
//!
//! Errors the UI shows carry a stable `plan.*` code (or `flow.*` for the flow rules they share).
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::io;

/// Longest text the coordinator can put in each field (characters).
pub(super) const MAX_GOAL_CHARS: usize = 600;
pub(super) const MAX_SUMMARY_CHARS: usize = 3000;
pub(super) const MAX_TASK_CHARS: usize = 3000;
pub(super) const MAX_OUTPUT_CHARS: usize = 800;
pub(super) const MAX_NOTE_CHARS: usize = 400;
pub(super) const MAX_NOTES: usize = 12;
pub(super) const MAX_USES: usize = 12;
/// Subtasks of one agent's task: a short checklist, not a second plan. The agent reports each one (see subtasks.rs).
pub(super) const MAX_SUBTASKS: usize = 8;
pub(super) const MAX_SUBTASK_CHARS: usize = 200;
/// Longest part of the final delivery copied into the plan file.
const MAX_RESULT_CHARS: usize = 6000;

fn code(c: &str) -> io::Error { io::Error::other(format!("plan.{c}")) }
fn db_err(e: rusqlite::Error) -> io::Error { io::Error::other(e) }
fn invalid(why: impl AsRef<str>) -> io::Error { io::Error::other(format!("plan.invalid: {}", why.as_ref())) }

/// One agent of the layout the plan was made for.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct LayoutAgent { pub agent_id: String, pub name: String }
/// The department's stages when the plan was made (agents of one stage work at the same time).
pub(super) type Layout = Vec<Vec<LayoutAgent>>;

/// A short requirement with a plan-local identifier. IDs survive draft edits.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Spec { pub id: String, pub text: String }

fn clean_specs(items: &[Spec]) -> Result<Vec<Spec>, String> {
    if items.len() > 12 { return Err("at most 12 specs".into()); }
    let mut ids = std::collections::HashSet::new();
    items.iter().map(|s| {
        let id = s.id.trim();
        let n = id.strip_prefix('S').and_then(|n| n.parse::<u32>().ok()).filter(|n| *n > 0);
        if n.is_none_or(|n| format!("S{n}") != id) || !ids.insert(id.to_owned()) { return Err("spec IDs must be unique S1, S2, ...".into()); }
        let text = clean(&s.text);
        if text.is_empty() || too_long(&text, 240) { return Err("each spec needs 1–240 characters".into()); }
        Ok(Spec { id: id.to_owned(), text })
    }).collect()
}
fn check_spec_refs(tasks: &[Task], specs: &[Spec]) -> Result<(), String> {
    for t in tasks {
        let mut seen = std::collections::HashSet::new();
        if t.spec_ids.iter().any(|id| !seen.insert(id) || !specs.iter().any(|s| &s.id == id)) {
            return Err(format!("unknown or duplicate spec reference for {}", t.agent_name));
        }
    }
    Ok(())
}

/// What one agent does in the plan.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Task {
    #[serde(default)] pub isolate: bool,
    #[serde(default, skip_serializing_if="Option::is_none")] pub stage: Option<usize>,
    pub agent_id: String,
    pub agent_name: String,
    pub task: String,
    #[serde(default)] pub expected_output: String,
    /// "#" references or notes of what the agent should use.
    #[serde(default)] pub uses: Vec<String>,
    #[serde(default)] pub skip: bool,
    #[serde(default)] pub skip_reason: Option<String>,
    /// The coordinator marked this task as one that must create or change files: the flow pauses when the step ends
    /// without any write (see core.rs, `flow.noFiles`). Plans saved before this field read as false: no pause.
    #[serde(default)] pub produces_files: bool,
    /// The checklist of this task, in order (numbered from 1 when the flow starts). Plans saved before this field have none.
    #[serde(default)] pub subtasks: Vec<String>,
    #[serde(default)] pub spec_ids: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Plan {
    pub id: String,
    pub department_id: String,
    pub conversation_id: String,
    /// draft, approved, running, done, discarded, superseded.
    pub status: String,
    pub revision: i64,
    /// The user's message the plan answers (it stays the "original request" of every agent).
    pub request: String,
    /// User-provided request before coordinator rewriting. Older plans fall back to request.
    pub source_request: String,
    pub goal: String,
    pub summary: String,
    pub layout: Layout,
    pub tasks: Vec<Task>,
    pub specs: Vec<Spec>,
    pub assumptions: Vec<String>,
    pub risks: Vec<String>,
    pub suggestions: Vec<String>,
    /// A trivial request: the plan is one line and approval is one click.
    pub direct: bool,
    pub mode: String,
    pub language: String,
    pub references: Vec<String>,
    /// Acceptance criteria the user approves with the plan (modules/tasks/acceptance.rs). Plans saved before this feature have none.
    pub criteria: Vec<super::task_acceptance::Criterion>,
    pub flow_id: Option<String>,
    /// File name inside the department's plans folder.
    pub file: Option<String>,
    pub created_at: String,
    pub updated_at: String,
    /// Ids of the drafts a new proposal replaced (set by `propose_in` only; their files need rewriting).
    #[serde(skip)] pub replaced: Vec<String>,
}
impl Plan { pub(super) fn es(&self) -> bool { self.language != "en" } }

// ---------------------------------------------------------------------------------------------------------------
// The coordinator role and the switch

/// The department's coordinator: its enabled agent with the role.
pub(super) fn coordinator_in(db: &Connection, department: &str) -> io::Result<Option<super::chat_storage::DepartmentAgent>> {
    let id: Option<String> = db.query_row("SELECT id FROM agents WHERE department_id=?1 AND is_coordinator=1 AND enabled=1", [department], |r| r.get(0)).optional().map_err(db_err)?;
    id.map(|id| super::chat_storage::find_agent(db, &id)).transpose()
}
pub(super) fn coordinator_enabled_in(db: &Connection, department: &str) -> io::Result<bool> {
    Ok(db.query_row("SELECT coordinator_enabled FROM departments WHERE id=?1", [department], |r| r.get::<_, i64>(0)).optional().map_err(db_err)?.unwrap_or(0) == 1)
}

/// Designates the department's coordinator (None removes the role and switches planning off). The agent must be a
/// present agent of the department with a provider that has verified tool isolation; it leaves the flow (its turn is
/// dropped and the others keep their order) and the previous coordinator stays in the department without a turn.
/// Refused while the department has an unfinished flow ("flow.locked").
pub(super) fn set_coordinator_in(db: &mut Connection, department: &str, agent: Option<&str>) -> io::Result<()> { set_coordinator_checked_in(db, department, agent, &|_| Ok(())) }
/// Like `set_coordinator_in`, with `check` run INSIDE the write transaction before anything is written (the lock is held from the check to the commit).
pub(super) fn set_coordinator_checked_in(db: &mut Connection, department: &str, agent: Option<&str>, check: &dyn Fn(&Connection) -> io::Result<()>) -> io::Result<()> {
    let tx = db.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate).map_err(db_err)?;
    check(&tx)?;
    let exists: bool = tx.query_row("SELECT EXISTS(SELECT 1 FROM departments WHERE id=?1)", [department], |r| r.get(0)).map_err(db_err)?;
    if !exists { return Err(code("departmentNotFound")); }
    if super::flow_store::unfinished_in(&tx, department)?.is_some() { return Err(io::Error::other("flow.locked")); }
    if let Some(id) = agent {
        let provider: Option<String> = tx.query_row("SELECT provider FROM agents WHERE id=?1 AND department_id=?2 AND enabled=1", params![id, department], |r| r.get(0)).optional().map_err(db_err)?;
        let Some(provider) = provider else { return Err(code("agentNotInDepartment")) };
        if !matches!(provider.as_str(), "claude" | "codex" | "antigravity") { return Err(code("providerNotSupported")); }
    }
    tx.execute("UPDATE agents SET is_coordinator=0 WHERE department_id=?1", [department]).map_err(db_err)?;
    match agent {
        Some(id) => { tx.execute("UPDATE agents SET is_coordinator=1, flow_position=NULL, flow_stage=NULL WHERE id=?1", [id]).map_err(db_err)?; }
        None => { tx.execute("UPDATE departments SET coordinator_enabled=0 WHERE id=?1", [department]).map_err(db_err)?; let _ = tx.execute("UPDATE departments SET auto_run=0 WHERE id=?1", [department]); let _ = tx.execute("UPDATE departments SET config_writes=0 WHERE id=?1", [department]); let _ = tx.execute("UPDATE config_batches SET status='dismissed' WHERE department_id=?1 AND status='pending'", [department]); }
    }
    tx.commit().map_err(db_err)
}
pub(super) fn set_coordinator(department: &str, agent: Option<&str>) -> io::Result<()> { set_coordinator_in(&mut super::chat_storage::open_db()?, department, agent) }

/// Switches planning on or off for the department. Needs a coordinator to switch it on ("plan.noCoordinator") and no
/// unfinished flow ("flow.locked"), like the flow modes.
pub(super) fn set_enabled_in(db: &Connection, department: &str, enabled: bool) -> io::Result<()> {
    let exists: bool = db.query_row("SELECT EXISTS(SELECT 1 FROM departments WHERE id=?1)", [department], |r| r.get(0)).map_err(db_err)?;
    if !exists { return Err(code("departmentNotFound")); }
    if super::flow_store::unfinished_in(db, department)?.is_some() { return Err(io::Error::other("flow.locked")); }
    if enabled && coordinator_in(db, department)?.is_none() { return Err(code("noCoordinator")); }
    db.execute("UPDATE departments SET coordinator_enabled=?2 WHERE id=?1", params![department, enabled as i64]).map_err(db_err)?;
    if !enabled {
        let _ = db.execute("UPDATE departments SET auto_run=0 WHERE id=?1", [department]);
        // The second switch (config_writes) sits under this one: it goes off too, and a draft nobody can apply any more is dropped.
        let _ = db.execute("UPDATE departments SET config_writes=0 WHERE id=?1", [department]);
        let _ = db.execute("UPDATE config_batches SET status='dismissed' WHERE department_id=?1 AND status='pending'", [department]);
    }
    Ok(())
}
pub(super) fn set_enabled(department: &str, enabled: bool) -> io::Result<()> { set_enabled_in(&super::chat_storage::open_db()?, department, enabled) }

// ---------------------------------------------------------------------------------------------------------------
// Autonomous modes (off by default): `departments.auto_run` lets the coordinator's draft start without the user's click, and the
// audit table records every action the app took by itself (also the ones refused). Plain added column and table guarded by their own
// existence, NOT a schema version (an older build opens the database and never reads them).

/// At most this many flows may start by themselves in a department per hour; past it, drafts wait for a click.
pub(super) const AUTO_FLOWS_PER_HOUR: i64 = 5;

pub(super) fn ensure_autonomy(db: &Connection) -> io::Result<()> {
    let source: bool = db.query_row("SELECT EXISTS(SELECT 1 FROM pragma_table_info('plans') WHERE name='source_request')", [], |r| r.get(0)).map_err(db_err)?;
    if !source { db.execute_batch("ALTER TABLE plans ADD COLUMN source_request TEXT NOT NULL DEFAULT ''").map_err(db_err)?; }
    let specs: bool = db.query_row("SELECT EXISTS(SELECT 1 FROM pragma_table_info('plans') WHERE name='specs')", [], |r| r.get(0)).map_err(db_err)?;
    if !specs { db.execute_batch("ALTER TABLE plans ADD COLUMN specs TEXT NOT NULL DEFAULT '[]'").map_err(db_err)?; }
    let has: bool = db.query_row("SELECT EXISTS(SELECT 1 FROM pragma_table_info('departments') WHERE name='auto_run')", [], |r| r.get(0)).map_err(db_err)?;
    if !has { db.execute_batch("ALTER TABLE departments ADD COLUMN auto_run INTEGER NOT NULL DEFAULT 0 CHECK(auto_run IN (0,1));").map_err(db_err)?; }
    db.execute_batch("CREATE TABLE IF NOT EXISTS autonomous_log (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            at INTEGER NOT NULL,
            kind TEXT NOT NULL,
            department_id TEXT NOT NULL,
            ref_id TEXT NOT NULL DEFAULT '',
            actor TEXT NOT NULL DEFAULT '',
            detail TEXT NOT NULL DEFAULT ''
        );
        CREATE INDEX IF NOT EXISTS autonomous_log_by_ref ON autonomous_log(ref_id, kind);
        CREATE INDEX IF NOT EXISTS autonomous_log_by_department ON autonomous_log(department_id, kind, at);").map_err(db_err)
}
pub(super) fn unix_now() -> i64 { std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0) }
/// Records an automatic action (`plan.autoApproved`, `plan.autoRefused`, `inbound.autoAccepted`, `inbound.autoApplied`,
/// `inbound.autoRefused`). The detail is a code or a name, never the user's text.
pub(super) fn log_auto_in(db: &Connection, kind: &str, department: &str, reference: &str, actor: &str, detail: &str) {
    let detail: String = detail.chars().filter(|c| !c.is_control()).take(200).collect();
    let _ = db.execute("INSERT INTO autonomous_log(at, kind, department_id, ref_id, actor, detail) VALUES(?1,?2,?3,?4,?5,?6)", params![unix_now(), kind, department, reference, actor, detail]);
    let _ = db.execute("DELETE FROM autonomous_log WHERE id <= (SELECT MAX(id) FROM autonomous_log) - 2000", []);
}
/// Ids among `ids` that the app handled by itself (for the "automatic" tag of plans, Inbox items and proposals).
pub(super) fn auto_refs_in(db: &Connection, ids: &[String]) -> io::Result<Vec<String>> {
    let mut out = Vec::new();
    for id in ids {
        let hit: bool = db.query_row("SELECT EXISTS(SELECT 1 FROM autonomous_log WHERE ref_id=?1 AND kind IN ('plan.autoApproved','inbound.autoAccepted','inbound.autoApplied'))", [id], |r| r.get(0)).map_err(db_err)?;
        if hit { out.push(id.clone()); }
    }
    Ok(out)
}
/// Why the last automatic attempt on this item/plan/proposal did not happen, if it did not.
pub(super) fn auto_refusal_in(db: &Connection, reference: &str) -> Option<String> {
    db.query_row("SELECT detail FROM autonomous_log WHERE ref_id=?1 AND kind IN ('plan.autoRefused','inbound.autoRefused') ORDER BY id DESC LIMIT 1", [reference], |r| r.get(0)).optional().ok().flatten()
}
pub(super) fn auto_run_in(db: &Connection, department: &str) -> bool {
    db.query_row("SELECT auto_run FROM departments WHERE id=?1", [department], |r| r.get::<_, i64>(0)).optional().ok().flatten().unwrap_or(0) == 1
}
/// Turns "run the coordinator's plan without approval" on or off for the department. Needs planning on to switch it on; switching
/// planning off (or removing the coordinator) switches it off too. Not locked by a running flow: it only affects drafts made later.
pub(super) fn set_auto_run_in(db: &Connection, department: &str, enabled: bool) -> io::Result<()> {
    let exists: bool = db.query_row("SELECT EXISTS(SELECT 1 FROM departments WHERE id=?1)", [department], |r| r.get(0)).map_err(db_err)?;
    if !exists { return Err(code("departmentNotFound")); }
    if enabled && !(coordinator_enabled_in(db, department)? && coordinator_in(db, department)?.is_some()) { return Err(code("noCoordinator")); }
    db.execute("UPDATE departments SET auto_run=?2 WHERE id=?1", params![department, enabled as i64]).map_err(db_err)?;
    Ok(())
}
/// Flows started by themselves in the last hour (the hourly cap counts approved plans, whatever happened to them afterwards).
pub(super) fn auto_started_since_in(db: &Connection, department: &str, since: i64) -> i64 {
    db.query_row("SELECT COUNT(*) FROM autonomous_log WHERE department_id=?1 AND kind='plan.autoApproved' AND at>=?2", params![department, since], |r| r.get(0)).unwrap_or(0)
}
/// Nothing is planning, drafted or running in the department's side of the database (the planning turn itself is memory-only: coordinator.rs).
pub(super) fn db_idle_in(db: &Connection, department: &str) -> io::Result<bool> {
    if super::flow_store::unfinished_in(db, department)?.is_some() { return Ok(false); }
    // The questions that wait for the user do not count, however many there are: each holds only its own request.
    let waiting: bool = db.query_row("SELECT EXISTS(SELECT 1 FROM plans WHERE department_id=?1 AND status IN ('draft','approved'))", [department], |r| r.get(0)).map_err(db_err)?;
    Ok(!waiting)
}

// ---------------------------------------------------------------------------------------------------------------
// Layout

/// The stages of the active agents, as the plan sees them.
pub(super) fn layout_in(db: &Connection, department: &str) -> io::Result<Layout> {
    let mut stages: Layout = Vec::new();
    let mut last = None;
    for e in super::flow_store::active_in(db, department)? {
        if last != Some(e.stage) { stages.push(Vec::new()); last = Some(e.stage); }
        if let Some(stage) = stages.last_mut() { stage.push(LayoutAgent { agent_id: e.agent_id, name: e.name }); }
    }
    Ok(stages)
}
fn same_layout(a: &Layout, b: &Layout) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(x, y)| x.len() == y.len() && x.iter().zip(y).all(|(p, q)| p.agent_id == q.agent_id))
}

// ---------------------------------------------------------------------------------------------------------------
// Proposal (what the coordinator sends) and validation

/// A task as the coordinator writes it: the agent by name (or id).
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub(super) struct RawTask {
    pub isolate: bool,
    pub stage: Option<usize>,
    pub agent: String,
    pub task: String,
    #[serde(alias = "expectedOutput")] pub expected_output: String,
    pub uses: Vec<String>,
    pub skip: bool,
    #[serde(alias = "skipReason")] pub skip_reason: String,
    /// Required for every task that takes part: true when the task creates or changes files, false when its answer is text.
    #[serde(alias = "producesFiles")] pub produces_files: Option<bool>,
    /// Optional short checklist for the agent (at most MAX_SUBTASKS items).
    #[serde(alias = "specIds")] pub spec_ids: Vec<String>,
    pub subtasks: Vec<String>,
}
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub(super) struct Proposal {
    /// The user's whole request as agreed in the conversation: what every agent receives as the original request.
    /// Empty: the user's last message is used.
    pub request: String,
    pub goal: String,
    pub summary: String,
    pub tasks: Vec<RawTask>,
    pub specs: Vec<Spec>,
    pub assumptions: Vec<String>,
    pub risks: Vec<String>,
    pub suggestions: Vec<String>,
    pub direct: bool,
    /// Optional: clear, verifiable statements of what makes the result acceptable (at most 8). The user edits and approves them with the plan.
    #[serde(alias = "acceptanceCriteria")] pub acceptance_criteria: Vec<String>,
}

fn clean(text: &str) -> String { text.chars().filter(|c| !c.is_control() || matches!(c, '\n' | '\t')).collect::<String>().trim().to_owned() }
fn too_long(text: &str, max: usize) -> bool { text.chars().count() > max }
fn clean_notes(label: &str, items: &[String]) -> Result<Vec<String>, String> {
    let items: Vec<String> = items.iter().map(|i| clean(i)).filter(|i| !i.is_empty()).collect();
    if items.len() > MAX_NOTES { return Err(format!("\"{label}\" has more than {MAX_NOTES} items")); }
    if items.iter().any(|i| too_long(i, MAX_NOTE_CHARS)) { return Err(format!("an item of \"{label}\" is longer than {MAX_NOTE_CHARS} characters")); }
    Ok(items)
}
/// Trims the subtasks of one agent, drops blank ones and checks the limits (the message goes back to the coordinator).
fn clean_subtasks(agent: &str, items: &[String]) -> Result<Vec<String>, String> {
    let items: Vec<String> = items.iter().map(|i| clean(i)).filter(|i| !i.is_empty()).collect();
    if items.len() > MAX_SUBTASKS { return Err(format!("\"subtasks\" of \"{agent}\" has more than {MAX_SUBTASKS} items")); }
    if items.iter().any(|i| too_long(i, MAX_SUBTASK_CHARS)) { return Err(format!("a subtask of \"{agent}\" is longer than {MAX_SUBTASK_CHARS} characters")); }
    Ok(items)
}
fn handle(name: &str) -> String { name.split_whitespace().collect::<Vec<_>>().join("_").to_lowercase() }

/// Checks a proposal against the layout and builds the tasks in layout order: every active agent exactly once (a task, or
/// a skip with its reason), known names, bounded sizes, and at least one agent that works. The message goes back to the
/// coordinator as the tool's error so it can correct the plan.
pub(super) fn validate(p: &Proposal, layout: &Layout) -> Result<Vec<Task>, String> {
    let agents: Vec<&LayoutAgent> = layout.iter().flatten().collect();
    if agents.is_empty() { return Err("the department has no active agents in its flow: ask the user to activate them first".into()); }
    let names = agents.iter().map(|a| a.name.as_str()).collect::<Vec<_>>().join(", ");
    if clean(&p.goal).is_empty() || too_long(&p.goal, MAX_GOAL_CHARS) { return Err(format!("\"goal\" is required and at most {MAX_GOAL_CHARS} characters")); }
    if too_long(&p.summary, MAX_SUMMARY_CHARS) { return Err(format!("\"summary\" is at most {MAX_SUMMARY_CHARS} characters")); }
    let mut tasks: Vec<Option<Task>> = vec![None; agents.len()];
    for raw in &p.tasks {
        let wanted = raw.agent.trim();
        let Some(at) = agents.iter().position(|a| a.agent_id == wanted || handle(&a.name) == handle(wanted)) else {
            return Err(format!("unknown agent \"{wanted}\"; the agents of the flow are: {names}"));
        };
        if tasks[at].is_some() { return Err(format!("agent \"{}\" appears more than once; each agent gets exactly one task", agents[at].name)); }
        let (task, output, reason) = (clean(&raw.task), clean(&raw.expected_output), clean(&raw.skip_reason));
        if raw.skip {
            if reason.is_empty() { return Err(format!("agent \"{}\" is skipped: give \"skip_reason\"", agents[at].name)); }
        } else if task.is_empty() { return Err(format!("agent \"{}\" has no \"task\" (give it a task or skip it with a reason)", agents[at].name)); }
        if too_long(&task, MAX_TASK_CHARS) { return Err(format!("the task of \"{}\" is longer than {MAX_TASK_CHARS} characters", agents[at].name)); }
        if too_long(&output, MAX_OUTPUT_CHARS) { return Err(format!("\"expected_output\" of \"{}\" is longer than {MAX_OUTPUT_CHARS} characters", agents[at].name)); }
        if !raw.skip && raw.produces_files.is_none() { return Err(format!("agent \"{}\": set \"produces_files\" explicitly (true when its task creates or changes files, false when its answer is text only)", agents[at].name)); }
        let subtasks = if raw.skip { Vec::new() } else { clean_subtasks(&agents[at].name, &raw.subtasks)? };
        let uses = clean_notes("uses", &raw.uses)?;
        if uses.len() > MAX_USES { return Err(format!("\"uses\" of \"{}\" has more than {MAX_USES} items", agents[at].name)); }
        if raw.stage.is_some_and(|n| n == 0 || n > agents.len()) { return Err("stage must be between 1 and the team size".into()); }
        tasks[at] = Some(Task { isolate: raw.isolate && !raw.skip, stage: raw.stage, agent_id: agents[at].agent_id.clone(), agent_name: agents[at].name.clone(), task, expected_output: output, uses, skip: raw.skip, skip_reason: raw.skip.then_some(reason), produces_files: raw.produces_files.unwrap_or(false) && !raw.skip, subtasks, spec_ids: if raw.skip { Vec::new() } else { raw.spec_ids.clone() } });
    }
    let missing: Vec<&str> = agents.iter().zip(&tasks).filter(|(_, t)| t.is_none()).map(|(a, _)| a.name.as_str()).collect();
    if !missing.is_empty() { return Err(format!("missing tasks for: {}; every active agent needs a task or a skip with a reason", missing.join(", "))); }
    let tasks: Vec<Task> = tasks.into_iter().flatten().collect();
    if tasks.iter().all(|t| t.skip) { return Err("every agent is skipped: at least one agent has to work".into()); }
    let specs = clean_specs(&p.specs)?;
    check_spec_refs(&tasks, &specs)?;
    clean_notes("assumptions", &p.assumptions)?; clean_notes("risks", &p.risks)?; clean_notes("suggestions", &p.suggestions)?;
    Ok(tasks)
}

// ---------------------------------------------------------------------------------------------------------------
// Storage

const PLAN_COLUMNS: &str = "id, department_id, conversation_id, status, revision, request, goal, summary, layout, tasks, assumptions, risks, suggestions, direct, mode, language, refs, flow_id, file, created_at, updated_at";
fn plan_row(r: &rusqlite::Row) -> rusqlite::Result<Plan> {
    fn json<T: for<'de> Deserialize<'de> + Default>(r: &rusqlite::Row, i: usize) -> rusqlite::Result<T> { let text: String = r.get(i)?; Ok(serde_json::from_str(&text).unwrap_or_default()) }
    Ok(Plan { id: r.get(0)?, department_id: r.get(1)?, conversation_id: r.get(2)?, status: r.get(3)?, revision: r.get(4)?, request: r.get(5)?, source_request: String::new(), goal: r.get(6)?, summary: r.get(7)?,
        layout: json(r, 8)?, tasks: json(r, 9)?, specs: Vec::new(), assumptions: json(r, 10)?, risks: json(r, 11)?, suggestions: json(r, 12)?, direct: r.get::<_, i64>(13)? == 1, mode: r.get(14)?, language: r.get(15)?,
        references: json(r, 16)?, criteria: Vec::new(), flow_id: r.get(17)?, file: r.get(18)?, created_at: r.get(19)?, updated_at: r.get(20)?, replaced: Vec::new() })
}
pub(super) fn load_in(db: &Connection, id: &str) -> io::Result<Plan> {
    let plan = db.query_row(&format!("SELECT {PLAN_COLUMNS} FROM plans WHERE id=?1"), [id], plan_row).optional().map_err(db_err)?.ok_or_else(|| code("notFound"))?;
    with_criteria(db, plan)
}
fn with_criteria(db: &Connection, mut plan: Plan) -> io::Result<Plan> {
    plan.source_request = db.query_row("SELECT source_request FROM plans WHERE id=?1", [&plan.id], |r| r.get(0)).map_err(db_err)?;
    if plan.source_request.is_empty() { plan.source_request = plan.request.clone(); }
    let raw: String = db.query_row("SELECT specs FROM plans WHERE id=?1", [&plan.id], |r| r.get(0)).map_err(db_err)?;
    plan.specs = serde_json::from_str(&raw).map_err(io::Error::other)?;
    plan.criteria = super::task_acceptance::criteria_in(db, &plan.id)?; Ok(plan) }

/// The plan the department shows: the draft waiting for the user, else the plan whose flow runs, else the latest one that
/// ended (superseded and discarded plans are not shown).
pub(super) fn current_in(db: &Connection, department: &str) -> io::Result<Option<Plan>> {
    let plan = db.query_row(&format!("SELECT {PLAN_COLUMNS} FROM plans WHERE department_id=?1 AND status IN ('draft','approved','running','done') ORDER BY (status='draft') DESC, (status IN ('approved','running')) DESC, rowid DESC LIMIT 1"), [department], plan_row).optional().map_err(db_err)?;
    plan.map(|p| with_criteria(db, p)).transpose()
}
/// Departments with a draft waiting for the user (for the status of all departments).
pub(super) fn departments_with_draft_in(db: &Connection) -> io::Result<Vec<String>> {
    let mut q = db.prepare("SELECT DISTINCT department_id FROM plans WHERE status='draft'").map_err(db_err)?;
    let rows = q.query_map([], |r| r.get(0)).map_err(db_err)?;
    rows.collect::<rusqlite::Result<_>>().map_err(db_err)
}

fn json_text<T: Serialize>(value: &T) -> String { serde_json::to_string(value).unwrap_or_else(|_| "[]".into()) }

/// What a new draft needs besides the proposal.
pub(super) struct Draft<'a> { pub department: &'a str, pub conversation: &'a str, pub request: &'a str, pub mode: &'a str, pub language: &'a str, pub references: &'a [String], pub proposal: &'a Proposal }

/// Saves the coordinator's proposal as the department's draft; a draft that was waiting becomes `superseded` and the new
/// one is its next revision. Refused when the proposal is invalid ("plan.invalid: …", worded for the coordinator).
///
/// Every plan passes the barrier of the questions that wait for the user (`blocker_store::admit_in`): "plan.blocked" for one of a request that waits.
/// `turn`, `message`, `independent`: the planning turn, what the user wrote in it and whether the coordinator called it an independent request.
pub(super) fn propose_turn_in(db: &mut Connection, d: &Draft, turn: &super::blocker_store::TurnRef, message: &str, independent: bool) -> io::Result<Plan> {
    use super::blocker_store::{self, Admission};
    if !matches!(d.mode, "simulated" | "live") || !matches!(d.language, "es" | "en") || d.request.trim().is_empty() { return Err(code("invalidRequest")); }
    let request = if clean(&d.proposal.request).is_empty() { d.request.trim().to_owned() } else { clean(&d.proposal.request) };
    if request.len() > super::flow_store::MAX_REQUEST_BYTES { return Err(invalid(format!("\"request\" is longer than {} bytes", super::flow_store::MAX_REQUEST_BYTES))); }
    let tx = db.transaction().map_err(db_err)?;
    let general: bool = tx.query_row("SELECT EXISTS(SELECT 1 FROM conversations WHERE id=?1 AND department_id=?2 AND kind='general' AND deleted_at IS NULL)", params![d.conversation, d.department], |r| r.get(0)).map_err(db_err)?;
    if !general { return Err(io::Error::other("flow.invalidConversation")); }
    let admission = blocker_store::admit_in(&tx, d.department, turn, message, independent)?;
    let layout = layout_in(&tx, d.department)?;
    let tasks = validate(d.proposal, &layout).map_err(invalid)?;
    let specs = clean_specs(&d.proposal.specs).map_err(invalid)?;
    let notes = |label: &str, items: &[String]| clean_notes(label, items).map_err(invalid);
    let (assumptions, risks, suggestions) = (notes("assumptions", &d.proposal.assumptions)?, notes("risks", &d.proposal.risks)?, notes("suggestions", &d.proposal.suggestions)?);
    let criteria = super::task_acceptance::clean_texts(&d.proposal.acceptance_criteria).map_err(invalid)?;
    let previous: i64 = tx.query_row("SELECT COALESCE(MAX(revision),0) FROM plans WHERE department_id=?1 AND status='draft'", [d.department], |r| r.get(0)).map_err(db_err)?;
    let replaced: Vec<String> = { let mut q = tx.prepare("SELECT id FROM plans WHERE department_id=?1 AND status='draft'").map_err(db_err)?; let rows = q.query_map([d.department], |r| r.get(0)).map_err(db_err)?; rows.collect::<rusqlite::Result<_>>().map_err(db_err)? };
    tx.execute("UPDATE plans SET status='superseded', updated_at=CURRENT_TIMESTAMP WHERE department_id=?1 AND status='draft'", [d.department]).map_err(db_err)?;
    let id = uuid::Uuid::new_v4().to_string();
    tx.execute(&format!("INSERT INTO plans(id, department_id, conversation_id, status, revision, request, goal, summary, layout, tasks, assumptions, risks, suggestions, direct, mode, language, refs) VALUES(?1,?2,?3,'draft',?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16)"),
        params![id, d.department, d.conversation, previous + 1, request, clean(&d.proposal.goal), clean(&d.proposal.summary), json_text(&layout), json_text(&tasks), json_text(&assumptions), json_text(&risks), json_text(&suggestions),
            d.proposal.direct as i64, d.mode, d.language, json_text(&d.references)]).map_err(db_err)?;
    tx.execute("UPDATE plans SET source_request=?2 WHERE id=?1", params![id, d.request]).map_err(db_err)?;
    tx.execute("UPDATE plans SET specs=?2 WHERE id=?1", params![id, json_text(&specs)]).map_err(db_err)?;
    super::task_acceptance::create_in(&tx, &id, &criteria)?;
    // The plan of an answered request, and one of a request called independent, wait for the user's click whatever Auto-start says; so does the
    // revision of such a plan.
    let mut manual = match &admission {
        Admission::Resumes(blocker) => { blocker_store::close_in(&tx, blocker, &id)?; Some("clarified".to_owned()) }
        Admission::Independent => Some("independent".to_owned()),
        Admission::Reopened => Some("reopened".to_owned()),
        Admission::Free => None,
    };
    if manual.is_none() && !blocker_store::separate_in(&tx, turn)? { for old in &replaced { manual = manual.or(blocker_store::manual_in(&tx, old)?); } }
    if let Some(reason) = &manual { blocker_store::set_manual_in(&tx, &id, reason)?; }
    let plan = Plan { replaced, ..load_in(&tx, &id)? };
    tx.commit().map_err(db_err)?;
    Ok(plan)
}

/// The same outside a planning turn.
#[cfg(test)]
pub(super) fn propose_in(db: &mut Connection, d: &Draft) -> io::Result<Plan> { propose_turn_in(db, d, &Default::default(), d.request, false) }

/// A change the user makes to a task of a draft ("Edit tasks").
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct TaskEdit { pub stage: Option<usize>, pub agent_id: String, #[serde(default)] pub task: Option<String>, #[serde(default)] pub expected_output: Option<String>, #[serde(default)] pub skip: Option<bool>, #[serde(default)] pub skip_reason: Option<String>,
    /// The whole new checklist of the task, in order (replaces the old one; an empty list removes them all).
    #[serde(default)] pub subtasks: Option<Vec<String>>, #[serde(default)] pub spec_ids: Option<Vec<String>> }

/// Applies the user's edits to a draft. The same rules as a proposal apply, so a draft is always runnable.
/// "plan.notDraft" when it is no longer a draft.
pub(super) fn edit_in(db: &mut Connection, id: &str, edits: &[TaskEdit]) -> io::Result<Plan> {
    edit_specs_in(db, id, edits, None)
}
pub(super) fn edit_specs_in(db: &mut Connection, id: &str, edits: &[TaskEdit], specs: Option<&[Spec]>) -> io::Result<Plan> {
    let tx = db.transaction().map_err(db_err)?;
    let mut plan = load_in(&tx, id)?;
    if plan.status != "draft" { return Err(code("notDraft")); }
    for e in edits {
        let task = plan.tasks.iter_mut().find(|t| t.agent_id == e.agent_id).ok_or_else(|| code("agentNotInPlan"))?;
        if let Some(stage) = e.stage { task.stage = Some(stage); }
        if let Some(text) = &e.task { task.task = clean(text); }
        if let Some(text) = &e.expected_output { task.expected_output = clean(text); }
        if let Some(list) = &e.subtasks { task.subtasks = list.clone(); }
        if let Some(ids) = &e.spec_ids { task.spec_ids = ids.clone(); }
        if let Some(skip) = e.skip { task.skip = skip; if !skip { task.skip_reason = None; } }
        if task.skip { task.skip_reason = Some(clean(e.skip_reason.as_deref().or(task.skip_reason.as_deref()).unwrap_or(""))); }
    }
    // Validate through the same path as a proposal.
    let specs = clean_specs(specs.unwrap_or(&plan.specs)).map_err(invalid)?;
    let proposal = Proposal { specs: specs.clone(), request: plan.request.clone(), goal: plan.goal.clone(), summary: plan.summary.clone(), tasks: plan.tasks.iter().map(|t| RawTask { isolate: t.isolate, stage: t.stage, agent: t.agent_id.clone(), task: t.task.clone(), expected_output: t.expected_output.clone(), uses: t.uses.clone(), skip: t.skip, skip_reason: t.skip_reason.clone().unwrap_or_default(), produces_files: Some(t.produces_files), spec_ids: t.spec_ids.clone(), subtasks: t.subtasks.clone() }).collect(), ..Default::default() };
    let tasks = validate(&proposal, &plan.layout).map_err(invalid)?;
    tx.execute("UPDATE plans SET tasks=?2, specs=?3, updated_at=CURRENT_TIMESTAMP WHERE id=?1", params![id, json_text(&tasks), json_text(&specs)]).map_err(db_err)?;
    let plan = load_in(&tx, id)?;
    tx.commit().map_err(db_err)?;
    Ok(plan)
}

/// The user discards a draft.
pub(super) fn discard_in(db: &Connection, id: &str) -> io::Result<Plan> {
    let changed = db.execute("UPDATE plans SET status='discarded', updated_at=CURRENT_TIMESTAMP WHERE id=?1 AND status='draft'", [id]).map_err(db_err)?;
    if changed == 0 { load_in(db, id)?; return Err(code("notDraft")); }
    load_in(db, id)
}

/// Approval, part one: the draft becomes `approved` (only one click can win) after checking that the department's stages are
/// still the ones the plan was made for ("plan.layoutChanged"). Returns what the flow needs. `give_back` undoes it when the flow could not start.
/// A draft is never of a request that waits for an answer: asking voids it (blocker_store.rs).
pub(super) fn approve_in(db: &Connection, id: &str) -> io::Result<(Plan, super::flow_store::PlanStart)> {
    let plan = load_in(db, id)?;
    if plan.status != "draft" { return Err(code("notDraft")); }
    if !same_layout(&layout_in(db, &plan.department_id)?, &plan.layout) { return Err(code("layoutChanged")); }
    let changed = db.execute("UPDATE plans SET status='approved', updated_at=CURRENT_TIMESTAMP WHERE id=?1 AND status='draft'", [id]).map_err(db_err)?;
    if changed == 0 { return Err(code("notDraft")); }
    // The criteria the user approved travel in every step's task (frozen, numbered 1…): the agents can report against them (report_criterion).
    let tasks = plan.tasks.iter().filter(|t| !t.skip).map(|t| {
        let mut task = json!({"task": t.task, "expectedOutput": t.expected_output, "uses": t.uses, "producesFiles": t.produces_files, "subtasks": t.subtasks.iter().enumerate().map(|(i, text)| json!({"id": i + 1, "text": text})).collect::<Vec<_>>()});
        if let Some(stage) = t.stage { task["stage"] = json!(stage); }
        if !t.spec_ids.is_empty() { task["specIds"] = json!(t.spec_ids); }
        if !plan.criteria.is_empty() { task["acceptance"] = super::task_acceptance::frozen(&plan.criteria); }
        (t.agent_id.clone(), task)
    }).collect();
    let message = if plan.es() { format!("Plan aprobado: {}", plan.goal) } else { format!("Plan approved: {}", plan.goal) };
    Ok((plan.clone(), super::flow_store::PlanStart { checkout: None, plan_id: plan.id, tasks, message }))
}
pub(super) fn give_back_in(db: &Connection, id: &str) { let _ = db.execute("UPDATE plans SET status='draft', updated_at=CURRENT_TIMESTAMP WHERE id=?1 AND status='approved'", [id]); }
/// Approval, part two: the flow exists, the plan runs it.
pub(super) fn running_in(db: &Connection, id: &str, flow: &str) -> io::Result<Plan> {
    db.execute("UPDATE plans SET status='running', flow_id=?2, updated_at=CURRENT_TIMESTAMP WHERE id=?1 AND status='approved'", params![id, flow]).map_err(db_err)?;
    load_in(db, id)
}
/// The flow of a plan ended (done or stopped): the plan is done and its file gets the "Result" section. Does nothing for a
/// flow without a plan or a plan that is not running, so calling it twice is harmless.
pub(super) fn flow_ended_in(db: &Connection, flow: &super::flow_store::Flow) {
    let Some(id) = &flow.plan_id else { return };
    match db.execute("UPDATE plans SET status='done', updated_at=CURRENT_TIMESTAMP WHERE id=?1 AND status='running'", [id]) {
        Ok(0) | Err(_) => return,
        Ok(_) => {}
    }
    if let Ok(plan) = load_in(db, id) { write_file(db, &plan, Some(flow)); }
}

// ---------------------------------------------------------------------------------------------------------------
// The Markdown file

fn slug(text: &str) -> String {
    let mut out = String::new();
    for c in text.chars() {
        let c = match c { 'á' | 'à' | 'ä' | 'â' | 'Á' => 'a', 'é' | 'è' | 'ë' | 'ê' | 'É' => 'e', 'í' | 'ì' | 'ï' | 'î' | 'Í' => 'i', 'ó' | 'ò' | 'ö' | 'ô' | 'Ó' => 'o', 'ú' | 'ù' | 'ü' | 'û' | 'Ú' => 'u', 'ñ' | 'Ñ' => 'n', c => c };
        if c.is_ascii_alphanumeric() { out.push(c.to_ascii_lowercase()); } else if !out.ends_with('-') && !out.is_empty() { out.push('-'); }
    }
    let out: String = out.trim_end_matches('-').chars().take(40).collect();
    if out.is_empty() { "plan".into() } else { out.trim_end_matches('-').to_owned() }
}
/// Text on one line for a table-like list (a task on several lines stays readable as an indented block).
fn block(text: &str) -> String { text.trim().lines().collect::<Vec<_>>().join("\n  ") }

/// The plan as Markdown: what the user approves, and (when the flow ended) what came out of it.
pub(super) fn render_markdown(plan: &Plan, flow: Option<&super::flow_store::Flow>) -> String {
    let es = plan.es();
    let l = |a: &'static str, b: &'static str| if es { a } else { b };
    let status = match (plan.status.as_str(), es) {
        ("draft", true) => "borrador", ("approved", true) => "aprobado", ("running", true) => "en curso", ("done", true) => "terminado", ("discarded", true) => "descartado", ("superseded", true) => "reemplazado",
        (s, _) => s,
    };
    let mut out = format!("# {}: {}\n\n", l("Plan", "Plan"), plan.goal);
    out.push_str(&format!("- {}: {status}\n- {}: {}\n- {}: {}\n- {}: {}\n\n", l("Estado", "Status"), l("Revisión", "Revision"), plan.revision, l("Modo", "Mode"), if plan.mode == "live" { l("real", "live") } else { l("simulado", "simulated") }, l("Creado", "Created"), plan.created_at));
    out.push_str(&format!("## {}\n\n{}\n\n", l("Petición original", "Original request"), plan.source_request.lines().map(|x| format!("> {x}")).collect::<Vec<_>>().join("\n")));
    if plan.request.trim() != plan.source_request.trim() {
        out.push_str(&format!("## {}\n\n{}\n\n", l("Petición acordada", "Agreed request"), plan.request.trim()));
    }
    if !plan.summary.trim().is_empty() { out.push_str(&format!("## {}\n\n{}\n\n", l("Resumen", "Summary"), plan.summary.trim())); }
    if !plan.specs.is_empty() {
        out.push_str(&format!("## {}\n\n", l("Especificaciones", "Specs")));
        for spec in &plan.specs { out.push_str(&format!("- {} · {}\n", spec.id, block(&spec.text))); }
        out.push('\n');
    }
    out.push_str(&format!("## {}\n\n", l("Etapas y tareas", "Stages and tasks")));
    let mut groups = std::collections::BTreeMap::new();
    for (i, stage) in plan.layout.iter().enumerate() {
        for agent in stage {
            let n = plan.tasks.iter().find(|t| t.agent_id == agent.agent_id).and_then(|t| t.stage).unwrap_or(i+1);
            groups.entry(n).or_insert_with(Vec::new).push(agent);
        }
    }
    for (i, stage) in groups.into_values().enumerate() {
        out.push_str(&format!("### {} {}{}\n\n", l("Etapa", "Stage"), i + 1, if stage.len() > 1 { l(" (a la vez)", " (at the same time)") } else { "" }));
        for agent in stage {
            let Some(task) = plan.tasks.iter().find(|t| t.agent_id == agent.agent_id) else { continue };
            if task.skip { out.push_str(&format!("- **{}** — {} {}\n", task.agent_name, l("no participa:", "skipped:"), task.skip_reason.as_deref().unwrap_or(""))); continue; }
            out.push_str(&format!("- **{}**: {}\n", task.agent_name, block(&task.task)));
            if !task.expected_output.is_empty() { out.push_str(&format!("  - {}: {}\n", l("Resultado esperado", "Expected output"), block(&task.expected_output))); }
            if !task.subtasks.is_empty() {
                out.push_str(&format!("  - {}:
", l("Subtareas", "Subtasks")));
                for (i, text) in task.subtasks.iter().enumerate() { out.push_str(&format!("    {}. {}
", i + 1, block(text))); }
            }
            if !task.spec_ids.is_empty() { out.push_str(&format!("  - Specs: {}\n", task.spec_ids.join(", "))); }
            if !task.uses.is_empty() { out.push_str(&format!("  - {}: {}\n", l("Usa", "Uses"), task.uses.join(", "))); }
        }
        out.push('\n');
    }
    if !plan.criteria.is_empty() {
        out.push_str(&format!("## {}\n\n", l("Criterios de aceptación", "Acceptance criteria")));
        for (i, c) in plan.criteria.iter().enumerate() { out.push_str(&format!("{}. {}\n", i + 1, block(&c.text))); }
        out.push('\n');
    }
    for (title_es, title_en, items) in [("Supuestos", "Assumptions", &plan.assumptions), ("Riesgos", "Risks", &plan.risks), ("Sugerencias", "Suggestions", &plan.suggestions)] {
        if items.is_empty() { continue; }
        out.push_str(&format!("## {}\n\n", l(title_es, title_en)));
        for item in items { out.push_str(&format!("- {item}\n")); }
        out.push('\n');
    }
    if let Some(flow) = flow {
        out.push_str(&format!("## {}\n\n- {}: {}\n", l("Resultado", "Result"), l("Estado del flujo", "Flow status"), match (flow.status.as_str(), es) { ("done", true) => "terminado", ("stopped", true) => "detenido", ("failed", true) => "detenido por un fallo", (s, _) => s }));
        for s in &flow.steps {
            let state = match (s.status.as_str(), es) { ("done", true) => "hecho", ("failed", true) => "falló", ("skipped", true) => "saltado", ("stopped", true) => "detenido", ("pending", true) => "sin empezar", (s, _) => s };
            out.push_str(&format!("- **{}** ({} {}): {state}{}{}\n", s.agent_name, l("etapa", "stage"), s.stage, s.summary.as_deref().filter(|x| !x.is_empty()).map(|x| format!(" — {x}")).unwrap_or_default(), if s.attempts > 1 { format!(" ({} {})", s.attempts, l("intentos", "attempts")) } else { String::new() }));
            if let Some(error) = s.error.as_deref().filter(|_| s.status == "failed") { out.push_str(&format!("  - {}: {error}\n", l("Error", "Error"))); }
        }
        if let Some(consolidation) = &flow.consolidation {
            let final_stage = flow.stages();
            out.push_str(&format!("\n## {}\n\n", l("Entregas de la etapa final", "Final-stage deliveries")));
            for step in flow.stage_steps(final_stage) {
                let state = match (step.status.as_str(), es) { ("done", true) => "hecho", ("failed", true) => "falló", ("skipped", true) => "saltado", ("done", false) => "done", ("failed", false) => "failed", ("skipped", false) => "skipped", (s, _) => s };
                out.push_str(&format!("### {} — {state}\n\n", step.agent_name));
                if let Some(text) = step.result.as_deref() {
                    let shown: String = text.chars().take(MAX_RESULT_CHARS).collect();
                    out.push_str(&format!("{}{}\n\n", shown, if text.chars().count() > MAX_RESULT_CHARS { l("\n\n[…recortado]", "\n\n[…truncated]") } else { "" }));
                }
                if let Some(error) = step.error.as_deref() { out.push_str(&format!("- {}: {error}\n\n", l("Error", "Error"))); }
            }
            out.push_str(&format!("\n### {} ({})\n\n- {}: {}\n", l("Consolidación del coordinador", "Coordinator consolidation"), consolidation.coordinator_name, l("Estado", "Status"), match (consolidation.status.as_str(), es) { ("done", true) => "hecha", ("failed", true) => "falló", ("skipped", true) => "omitida", ("stopped", true) => "detenida", (s, _) => s }));
            if let Some(error) = consolidation.error.as_deref() { out.push_str(&format!("- {}: {error}\n", l("Error", "Error"))); }
            if let Some(text) = consolidation.result.as_deref() {
                let shown: String = text.chars().take(MAX_RESULT_CHARS).collect();
                out.push_str(&format!("\n{}{}\n", shown, if text.chars().count() > MAX_RESULT_CHARS { l("\n\n[…recortado]", "\n\n[…truncated]") } else { "" }));
            }
        } else if let Some(last) = flow.steps.iter().rev().find(|s| s.status == "done") {
            let text = last.result.as_deref().unwrap_or("").trim();
            let shown: String = text.chars().take(MAX_RESULT_CHARS).collect();
            out.push_str(&format!("\n### {} ({})\n\n{}{}\n", l("Entrega final", "Final delivery"), last.agent_name, shown, if text.chars().count() > MAX_RESULT_CHARS { l("\n\n[…recortado]", "\n\n[…truncated]") } else { "" }));
        }
    }
    out
}

/// Writes the file of a plan just proposed and rewrites those of the drafts it replaced (they now say "replaced").
pub(super) fn write_files_of_proposal(db: &Connection, plan: &Plan) {
    write_file(db, plan, None);
    for id in &plan.replaced { if let Ok(old) = load_in(db, id) { write_file(db, &old, None); } }
}

/// `<department folder>/plans`.
fn plans_dir(department: &str) -> io::Result<std::path::PathBuf> { Ok(super::chat_storage::department_folder(department)?.join("plans")) }

/// The plan's Markdown file as the app last wrote it: its path and text. Read only; None when it was never written or cannot be read.
pub(super) fn read_file(plan: &Plan) -> Option<(std::path::PathBuf, String)> {
    let path = plans_dir(&plan.department_id).ok()?.join(plan.file.as_ref()?);
    std::fs::read_to_string(&path).ok().map(|text| (path, text))
}

/// Writes (or rewrites) the plan's file and remembers its name. A disk problem is only logged: the plan in the database is
/// what counts, the file is its readable copy.
pub(super) fn write_file(db: &Connection, plan: &Plan, flow: Option<&super::flow_store::Flow>) {
    let result = (|| -> io::Result<()> {
        let dir = plans_dir(&plan.department_id)?;
        std::fs::create_dir_all(&dir)?;
        let name = match &plan.file {
            Some(name) => name.clone(),
            None => {
                let date: String = db.query_row("SELECT strftime('%Y-%m-%d','now')", [], |r| r.get(0)).map_err(db_err)?;
                let short: String = plan.id.chars().filter(|c| c.is_ascii_alphanumeric()).take(8).collect();
                let name = format!("{date}-{}-{short}.md", slug(&plan.goal));
                db.execute("UPDATE plans SET file=?2 WHERE id=?1", params![plan.id, name]).map_err(db_err)?;
                name
            }
        };
        std::fs::write(dir.join(name), render_markdown(plan, flow))
    })();
    if let Err(e) = result { eprintln!("[sheansuke] No se pudo escribir el archivo del plan {}: {e}", plan.id); }
}

// ---------------------------------------------------------------------------------------------------------------
// Tests

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::flow_store;

    fn database() -> Connection {
        let mut db = Connection::open_in_memory().unwrap();
        super::super::chat_storage::prepare(&mut db).unwrap();
        db.execute_batch("PRAGMA foreign_keys=ON;
            INSERT INTO departments(id,name) VALUES('d1','Uno'),('d2','Dos');
            INSERT INTO conversations(id,department_id,kind,agent_id,title) VALUES('g1','d1','general',NULL,'General'),('g2','d2','general',NULL,'General');
            INSERT INTO agents(id,department_id,name,provider) VALUES('a','d1','ana','claude'),('b','d1','beto','codex'),('c','d1','Caro Ruiz','claude'),('k','d1','coord','claude'),('z','d2','zoe','codex'),('l',NULL,'lobby','claude'),('g','d1','grok','grok');").unwrap();
        db
    }
    fn ids(xs: &[&[&str]]) -> Vec<Vec<String>> { xs.iter().map(|s| s.iter().map(|x| x.to_string()).collect()).collect() }
    fn task(agent: &str, text: &str) -> RawTask { RawTask { agent: agent.into(), task: text.into(), expected_output: "un archivo".into(), produces_files: Some(false), ..Default::default() } }
    fn proposal(tasks: Vec<RawTask>) -> Proposal { Proposal { goal: "Hacer el informe".into(), summary: "Dos pasos".into(), tasks, ..Default::default() } }
    fn draft<'a>(p: &'a Proposal) -> Draft<'a> { Draft { department: "d1", conversation: "g1", request: "haz el informe", mode: "simulated", language: "es", references: &[], proposal: p } }

    #[test]
    fn the_coordinator_is_one_agent_without_a_turn_and_the_switch_needs_it() {
        let mut db = database();
        flow_store::set_stages_in(&mut db, "d1", &ids(&[&["a"], &["b", "c"]])).unwrap();
        assert_eq!(set_enabled_in(&db, "d1", true).unwrap_err().to_string(), "plan.noCoordinator");
        set_coordinator_in(&mut db, "d1", Some("a")).unwrap();
        assert_eq!(coordinator_in(&db, "d1").unwrap().map(|a| a.name), Some("ana".into()));
        // A designated agent leaves the flow and the order does not count it any more.
        let order = flow_store::order_in(&db, "d1").unwrap();
        assert!(order.iter().all(|e| e.agent_id != "a"), "the coordinator is not an agent of the flow");
        assert_eq!(flow_store::active_in(&db, "d1").unwrap().iter().map(|e| (e.agent_id.as_str(), e.position, e.stage)).collect::<Vec<_>>(), vec![("b", Some(1), Some(1)), ("c", Some(2), Some(1))]);
        assert_eq!(flow_store::set_stages_in(&mut db, "d1", &ids(&[&["a"]])).unwrap_err().to_string(), "flow.coordinatorNoTurn");
        // Only a present claude/codex agent of that department can be it.
        assert_eq!(set_coordinator_in(&mut db, "d1", Some("z")).unwrap_err().to_string(), "plan.agentNotInDepartment");
        assert_eq!(set_coordinator_in(&mut db, "d1", Some("l")).unwrap_err().to_string(), "plan.agentNotInDepartment", "lobby agents have no file session");
        assert_eq!(set_coordinator_in(&mut db, "d1", Some("g")).unwrap_err().to_string(), "plan.providerNotSupported");
        // Choosing another one moves the role; the first stays in the department without a turn.
        set_coordinator_in(&mut db, "d1", Some("k")).unwrap();
        assert_eq!(coordinator_in(&db, "d1").unwrap().map(|a| a.id), Some("k".into()));
        assert!(!super::super::chat_storage::find_agent(&db, "a").unwrap().is_coordinator);
        set_enabled_in(&db, "d1", true).unwrap();
        assert!(coordinator_enabled_in(&db, "d1").unwrap());
        // The switch is locked while a flow is unfinished; removing the coordinator switches planning off.
        let flow = flow_store::create_in(&mut db, &flow_store::NewFlow { department: "d1", conversation: "g1", mode: "simulated", language: "es", request: "x", references: &[], plan: None }).unwrap();
        assert_eq!(set_enabled_in(&db, "d1", false).unwrap_err().to_string(), "flow.locked");
        assert_eq!(set_coordinator_in(&mut db, "d1", None).unwrap_err().to_string(), "flow.locked");
        flow_store::stop_in(&db, &flow.id).unwrap();
        set_coordinator_in(&mut db, "d1", None).unwrap();
        assert!(coordinator_in(&db, "d1").unwrap().is_none() && !coordinator_enabled_in(&db, "d1").unwrap());
    }

    #[test]
    fn a_proposal_must_cover_every_active_agent_once_and_stay_within_limits() {
        let mut db = database();
        flow_store::set_stages_in(&mut db, "d1", &ids(&[&["a"], &["b", "c"]])).unwrap();
        let layout = layout_in(&db, "d1").unwrap();
        assert_eq!(layout.iter().map(|s| s.len()).collect::<Vec<_>>(), vec![1, 2]);
        let ok = proposal(vec![task("ana", "Investiga"), task("BETO", "Escribe"), task("caro_ruiz", "Revisa")]);
        let tasks = validate(&ok, &layout).unwrap();
        assert_eq!(tasks.iter().map(|t| t.agent_name.as_str()).collect::<Vec<_>>(), vec!["ana", "beto", "Caro Ruiz"], "tasks come back in layout order with the real names");
        assert!(validate(&proposal(vec![task("ana", "x"), task("beto", "y")]), &layout).unwrap_err().contains("missing tasks for: Caro Ruiz"));
        assert!(validate(&proposal(vec![task("ana", "x"), task("ana", "y"), task("beto", "z"), task("caro", "w")]), &layout).unwrap_err().contains("more than once"));
        assert!(validate(&proposal(vec![task("ana", "x"), task("beto", "y"), task("nadie", "w")]), &layout).unwrap_err().contains("unknown agent \"nadie\"") );
        assert!(validate(&proposal(vec![task("ana", ""), task("beto", "y"), task("caro_ruiz", "w")]), &layout).unwrap_err().contains("has no \"task\""));
        // A skip needs its reason, and somebody has to work.
        let mut undeclared = task("ana", "x"); undeclared.produces_files = None;
        assert!(validate(&proposal(vec![undeclared, task("beto", "y"), task("caro_ruiz", "w")]), &layout).unwrap_err().contains("set \"produces_files\" explicitly"), "every working task declares whether it makes files");
        let mut skipped = vec![task("ana", "x"), task("beto", "y"), RawTask { agent: "caro_ruiz".into(), skip: true, ..Default::default() }];
        assert!(validate(&proposal(skipped.clone()), &layout).unwrap_err().contains("skip_reason"));
        skipped[2].skip_reason = "no hace falta".into();
        let tasks = validate(&proposal(skipped), &layout).unwrap();
        assert!(tasks[2].skip && tasks[2].skip_reason.as_deref() == Some("no hace falta"));
        let all: Vec<RawTask> = ["ana", "beto", "caro_ruiz"].iter().map(|n| RawTask { agent: (*n).into(), skip: true, skip_reason: "no".into(), ..Default::default() }).collect();
        assert!(validate(&proposal(all), &layout).unwrap_err().contains("at least one agent has to work"));
        let mut long = proposal(vec![task("ana", &"x".repeat(MAX_TASK_CHARS + 1)), task("beto", "y"), task("caro_ruiz", "w")]);
        assert!(validate(&long, &layout).unwrap_err().contains("longer than"));
        long.tasks[0].task = "x".into(); long.goal = "g".repeat(MAX_GOAL_CHARS + 1);
        assert!(validate(&long, &layout).unwrap_err().contains("goal"));
        assert!(validate(&ok, &Vec::new()).unwrap_err().contains("no active agents"));
    }

    #[test]
    fn original_request_is_preserved_when_the_coordinator_rephrases_it() {
        let mut db = database();
        flow_store::set_stages_in(&mut db, "d1", &ids(&[&["a"]])).unwrap();
        let mut p = proposal(vec![task("ana", "Investiga")]);
        p.request = "Crear un minijuego Godot cenital".into();
        let plan = propose_in(&mut db, &draft(&p)).unwrap();
        let markdown = render_markdown(&load_in(&db, &plan.id).unwrap(), None);
        assert!(markdown.contains("## Petición original\n\n> haz el informe"));
        assert!(markdown.contains("## Petición acordada\n\nCrear un minijuego Godot cenital"));
    }

    #[test]
    fn drafts_replace_each_other_are_editable_and_discardable() {
        let mut db = database();
        flow_store::set_stages_in(&mut db, "d1", &ids(&[&["a"], &["b"]])).unwrap();
        let p = proposal(vec![task("ana", "Investiga"), task("beto", "Escribe")]);
        assert_eq!(propose_in(&mut db, &Draft { conversation: "g2", ..draft(&p) }).unwrap_err().to_string(), "flow.invalidConversation", "another department's chat");
        assert!(propose_in(&mut db, &draft(&proposal(vec![task("ana", "solo yo")]))).unwrap_err().to_string().starts_with("plan.invalid: missing tasks"));
        let first = propose_in(&mut db, &draft(&p)).unwrap();
        assert_eq!((first.status.as_str(), first.revision), ("draft", 1));
        let second = propose_in(&mut db, &draft(&p)).unwrap();
        assert_eq!((second.revision, load_in(&db, &first.id).unwrap().status.as_str()), (2, "superseded"));
        assert_eq!(second.replaced, vec![first.id.clone()], "the files of replaced drafts are rewritten too");
        assert!(render_markdown(&load_in(&db, &first.id).unwrap(), None).contains("- Estado: reemplazado"));
        assert_eq!(current_in(&db, "d1").unwrap().map(|x| x.id), Some(second.id.clone()));
        assert_eq!(departments_with_draft_in(&db).unwrap(), vec!["d1".to_string()]);
        // The user edits a task and skips an agent; an edit that leaves nobody working is refused.
        let edited = edit_in(&mut db, &second.id, &[TaskEdit { spec_ids: None, stage: None, agent_id: "a".into(), task: Some("  Investiga a fondo ".into()), expected_output: None, skip: None, skip_reason: None, subtasks: None }]).unwrap();
        assert_eq!(edited.tasks[0].task, "Investiga a fondo");
        let skip = |agent: &str| TaskEdit { spec_ids: None, stage: None, agent_id: agent.into(), task: None, expected_output: None, skip: Some(true), skip_reason: Some("ya está".into()), subtasks: None };
        assert!(edit_in(&mut db, &second.id, &[skip("a")]).is_ok());
        assert!(edit_in(&mut db, &second.id, &[skip("b")]).unwrap_err().to_string().contains("at least one agent has to work"));
        assert_eq!(load_in(&db, &second.id).unwrap().tasks[1].skip, false, "a refused edit changes nothing");
        assert_eq!(edit_in(&mut db, &second.id, &[TaskEdit { spec_ids: None, stage: None, agent_id: "z".into(), task: None, expected_output: None, skip: None, skip_reason: None, subtasks: None }]).unwrap_err().to_string(), "plan.agentNotInPlan");
        assert_eq!(discard_in(&db, &second.id).unwrap().status, "discarded");
        assert_eq!(discard_in(&db, &second.id).unwrap_err().to_string(), "plan.notDraft");
        assert_eq!(edit_in(&mut db, &second.id, &[]).unwrap_err().to_string(), "plan.notDraft");
        assert!(current_in(&db, "d1").unwrap().is_none(), "a discarded plan is not shown");
    }

    #[test]
    fn recovery_returns_an_unstarted_approval_to_review() {
        let mut db = database();
        flow_store::set_stages_in(&mut db, "d1", &ids(&[&["a"]])).unwrap();
        let plan = propose_in(&mut db, &draft(&proposal(vec![task("ana","Write")]))).unwrap();
        approve_in(&db,&plan.id).unwrap();
        flow_store::recover_in(&db).unwrap();
        assert_eq!(load_in(&db,&plan.id).unwrap().status,"draft");
    }

    #[test]
    fn mixed_plan_is_editable_and_does_not_reorder_the_department() {
        let mut db = database();
        flow_store::set_stages_in(&mut db, "d1", &ids(&[&["a"], &["b"], &["c"]])).unwrap();
        let mut p = proposal(vec![task("ana","Combine"),task("beto","Write"),task("caro_ruiz","Draw")]);
        p.tasks[0].stage = Some(0);
        assert!(propose_in(&mut db, &draft(&p)).is_err());
        p.tasks[0].stage = Some(2);
        p.tasks[1].stage = Some(1);
        let plan = propose_in(&mut db, &draft(&p)).unwrap();
        edit_in(&mut db,&plan.id,&[serde_json::from_value(json!({"agentId":"c","stage":1})).unwrap()]).unwrap();
        let (_,start) = approve_in(&db,&plan.id).unwrap();
        let flow = flow_store::create_in(&mut db, &flow_store::NewFlow { department:"d1",conversation:"g1",mode:"simulated",language:"es",request:&plan.request,references:&[],plan:Some(&start) }).unwrap();
        assert_eq!(flow.steps.iter().map(|s| (s.agent_id.as_str(),s.stage)).collect::<Vec<_>>(),vec![("b",1),("c",1),("a",2)]);
        assert!(same_layout(&layout_in(&db,"d1").unwrap(),&plan.layout));
    }

    #[test]
    fn approval_checks_the_layout_and_starts_a_flow_with_one_task_per_agent() {
        let mut db = database();
        flow_store::set_stages_in(&mut db, "d1", &ids(&[&["a"], &["b", "c"]])).unwrap();
        let mut p = proposal(vec![task("ana", "Investiga"), RawTask { produces_files: Some(true), ..task("beto", "Escribe") }, RawTask { agent: "caro_ruiz".into(), skip: true, skip_reason: "no hace falta".into(), produces_files: Some(true), ..Default::default() }]);
        p.direct = false;
        let plan = propose_in(&mut db, &draft(&p)).unwrap();
        // The layout changed after the plan was made: refused, still a draft.
        flow_store::set_stages_in(&mut db, "d1", &ids(&[&["b"], &["a"], &["c"]])).unwrap();
        assert_eq!(approve_in(&db, &plan.id).unwrap_err().to_string(), "plan.layoutChanged");
        assert_eq!(load_in(&db, &plan.id).unwrap().status, "draft");
        flow_store::set_stages_in(&mut db, "d1", &ids(&[&["a"], &["b", "c"]])).unwrap();
        let (approved, start) = approve_in(&db, &plan.id).unwrap();
        assert_eq!(load_in(&db, &plan.id).unwrap().status, "approved");
        assert_eq!(approve_in(&db, &plan.id).unwrap_err().to_string(), "plan.notDraft", "only one approval wins");
        assert_eq!(start.tasks.iter().map(|(a, _)| a.as_str()).collect::<Vec<_>>(), vec!["a", "b"], "a skipped agent gets no step");
        let flow = flow_store::create_in(&mut db, &flow_store::NewFlow { department: "d1", conversation: "g1", mode: "simulated", language: "es", request: &approved.request, references: &[], plan: Some(&start) }).unwrap();
        assert_eq!(flow.steps.iter().map(|s| (s.position, s.stage, s.agent_name.as_str())).collect::<Vec<_>>(), vec![(1, 1, "ana"), (2, 2, "beto")], "stages are renumbered without the skipped agent");
        assert_eq!(flow.steps[1].task.as_ref().unwrap()["task"], "Escribe");
        // The coordinator's "produces_files" flag travels with each task into the step (a skipped task never carries it; plans without it read as false).
        assert_eq!((flow.steps[0].task.as_ref().unwrap()["producesFiles"].as_bool(), flow.steps[1].task.as_ref().unwrap()["producesFiles"].as_bool()), (Some(false), Some(true)));
        assert!(!serde_json::from_str::<Task>(r#"{"agentId":"a","agentName":"ana","task":"t"}"#).unwrap().produces_files);
        assert_eq!(flow.request, "haz el informe", "the original request stays the request");
        assert_eq!(flow.plan.as_ref().unwrap()["goal"], "Hacer el informe");
        let announced: String = db.query_row("SELECT body FROM messages WHERE flow_id=?1 AND role='user'", [&flow.id], |r| r.get(0)).unwrap();
        assert_eq!(announced, "Plan aprobado: Hacer el informe");
        running_in(&db, &plan.id, &flow.id).unwrap();
        // The flow ends: the plan is done (twice is harmless).
        flow_store::step_started_in(&db, &flow.id, 1, &json!({})).unwrap();
        flow_store::step_done_in(&mut db, &flow.id, 1, "uno", Some("hizo uno")).unwrap();
        flow_store::step_started_in(&db, &flow.id, 2, &json!({})).unwrap();
        flow_store::step_done_in(&mut db, &flow.id, 2, "final", None).unwrap();
        flow_store::finish_in(&db, &flow.id).unwrap();
        let done = flow_store::load_in(&db, &flow.id).unwrap();
        flow_ended_in(&db, &done);
        flow_ended_in(&db, &done);
        let finished = load_in(&db, &plan.id).unwrap();
        assert_eq!((finished.status.as_str(), finished.flow_id.as_deref()), ("done", Some(flow.id.as_str())));
        assert_eq!(current_in(&db, "d1").unwrap().map(|x| x.status), Some("done".into()));
        // A failed start gives the draft back.
        let again = propose_in(&mut db, &draft(&p)).unwrap();
        approve_in(&db, &again.id).unwrap();
        give_back_in(&db, &again.id);
        assert_eq!(load_in(&db, &again.id).unwrap().status, "draft");
    }

    #[test]
    fn subtasks_are_checked_edited_only_in_a_draft_and_frozen_into_the_steps_when_approved() {
        let mut db = database();
        flow_store::set_stages_in(&mut db, "d1", &ids(&[&["a"], &["b"]])).unwrap();
        let long = "x".repeat(MAX_SUBTASK_CHARS + 1);
        let invalid = |subtasks: Vec<String>| {
            let mut other = database();
            flow_store::set_stages_in(&mut other, "d1", &ids(&[&["a"], &["b"]])).unwrap();
            let p = proposal(vec![RawTask { subtasks, ..task("ana", "t") }, task("beto", "u")]);
            propose_in(&mut other, &draft(&p)).unwrap_err().to_string()
        };
        assert!(invalid(vec!["a".into(); MAX_SUBTASKS + 1]).contains("more than 8"));
        assert!(invalid(vec![long]).contains("longer than 200"));
        // Blank items are dropped and the text is trimmed; a skipped agent keeps none.
        let p = proposal(vec![RawTask { subtasks: vec!["  uno ".into(), "  ".into(), "dos".into()], ..task("ana", "t") }, RawTask { agent: "beto".into(), skip: true, skip_reason: "no".into(), subtasks: vec!["x".into()], produces_files: Some(false), ..Default::default() }]);
        let plan = propose_in(&mut db, &draft(&p)).unwrap();
        assert_eq!((plan.tasks[0].subtasks.clone(), plan.tasks[1].subtasks.len()), (vec!["uno".to_owned(), "dos".to_owned()], 0));
        // The user edits the whole list (add, remove, reorder, edit); None leaves it alone; an empty list removes them all.
        let edit = |subtasks: Option<Vec<String>>| TaskEdit { spec_ids: None, stage: None, agent_id: "a".into(), task: None, expected_output: None, skip: None, skip_reason: None, subtasks };
        let edited = edit_in(&mut db, &plan.id, &[edit(Some(vec!["dos".into(), "tres".into(), "uno!".into()]))]).unwrap();
        assert_eq!(edited.tasks[0].subtasks, vec!["dos", "tres", "uno!"]);
        assert_eq!(edit_in(&mut db, &plan.id, &[edit(None)]).unwrap().tasks[0].subtasks.len(), 3);
        assert!(edit_in(&mut db, &plan.id, &[edit(Some(vec!["a".into(); 9]))]).unwrap_err().to_string().starts_with("plan.invalid"), "the same limits as a proposal");
        assert!(render_markdown(&load_in(&db, &plan.id).unwrap(), None).contains("  - Subtareas:
    1. dos
    2. tres
    3. uno!"));
        let (_, start) = approve_in(&db, &plan.id).unwrap();
        let flow = flow_store::create_in(&mut db, &flow_store::NewFlow { department: "d1", conversation: "g1", mode: "simulated", language: "es", request: &plan.request, references: &[], plan: Some(&start) }).unwrap();
        assert_eq!(flow.steps[0].task.as_ref().unwrap()["subtasks"], json!([{"id": 1, "text": "dos"}, {"id": 2, "text": "tres"}, {"id": 3, "text": "uno!"}]));
        assert_eq!(edit_in(&mut db, &plan.id, &[edit(Some(vec![]))]).unwrap_err().to_string(), "plan.notDraft", "no edits after approval");
        assert!(serde_json::from_str::<Task>(r#"{"agentId":"a","agentName":"ana","task":"t"}"#).unwrap().subtasks.is_empty(), "plans saved before have none");
    }

    #[test]
    fn specs_are_reviewable_and_references_survive_approval() {
        let mut db = database();
        flow_store::set_stages_in(&mut db, "d1", &ids(&[&["a"], &["b"]])).unwrap();
        let mut p = proposal(vec![task("ana", "Crear movimiento"), task("beto", "Validar")]);
        p.specs = vec![Spec { id: "S1".into(), text: "  Salto variable  ".into() }];
        p.tasks[0].spec_ids = vec!["S1".into()];
        p.tasks[1].spec_ids = vec!["S9".into()];
        assert!(propose_in(&mut db, &draft(&p)).is_err(), "unknown references are refused");
        p.tasks[1].spec_ids.clear();
        let plan = propose_in(&mut db, &draft(&p)).unwrap();
        assert_eq!(plan.specs[0].text, "Salto variable");
        assert!(render_markdown(&plan, None).contains("S1 · Salto variable"));
        assert!(edit_specs_in(&mut db, &plan.id, &[], Some(&[])).is_err(), "cannot remove a referenced spec");
        assert_eq!(load_in(&db, &plan.id).unwrap().specs, plan.specs, "failed edit is atomic");
        let changed = vec![Spec { id: "S1".into(), text: "Salto con teclado".into() }];
        let edited = edit_specs_in(&mut db, &plan.id, &[], Some(&changed)).unwrap();
        let (_, start) = approve_in(&db, &edited.id).unwrap();
        assert_eq!(start.tasks[0].1["specIds"], serde_json::json!(["S1"]));
        assert!(edit_specs_in(&mut db, &plan.id, &[], Some(&changed)).is_err(), "approved plans cannot be edited as drafts");
    }

    #[test]
    fn acceptance_criteria_travel_with_the_plan_are_validated_edited_in_the_draft_and_frozen_when_approved() {
        let mut db = database();
        flow_store::set_stages_in(&mut db, "d1", &ids(&[&["a"], &["b"]])).unwrap();
        let mut p = proposal(vec![task("ana", "Investiga"), task("beto", "Escribe")]);
        p.acceptance_criteria = vec!["  El informe responde la pregunta ".into(), "".into(), "Hay fuentes citadas".into()];
        let plan = propose_in(&mut db, &draft(&p)).unwrap();
        assert_eq!(plan.criteria.iter().map(|c| c.text.as_str()).collect::<Vec<_>>(), vec!["El informe responde la pregunta", "Hay fuentes citadas"], "trimmed, blanks dropped, stable ids");
        assert_eq!(load_in(&db, &plan.id).unwrap().criteria, plan.criteria, "persisted with the plan");
        assert_eq!(current_in(&db, "d1").unwrap().unwrap().criteria.len(), 2);
        assert!(serde_json::to_value(&plan).unwrap()["criteria"][0]["id"].is_string());
        // Invalid proposals are refused with the coordinator's message and leave no draft behind.
        let mut bad = p.clone(); bad.acceptance_criteria = (0..9).map(|i| format!("c{i}")).collect();
        assert!(propose_in(&mut db, &draft(&bad)).unwrap_err().to_string().starts_with("plan.invalid: \"acceptance_criteria\" has more than 8"));
        bad.acceptance_criteria = vec!["x".repeat(241)];
        assert!(propose_in(&mut db, &draft(&bad)).unwrap_err().to_string().contains("longer than 240"));
        assert_eq!(load_in(&db, &plan.id).unwrap().status, "draft", "a refused proposal does not supersede the draft");
        // The Markdown copy lists them; a plan without any prints no section.
        assert!(render_markdown(&plan, None).contains("## Criterios de aceptación\n\n1. El informe responde la pregunta\n2. Hay fuentes citadas"));
        let plain = propose_in(&mut db, &draft(&proposal(vec![task("ana", "Investiga"), task("beto", "Escribe")]))).unwrap();
        assert!(plain.criteria.is_empty() && !render_markdown(&plain, None).contains("Criterios"), "a plan without criteria is the old plan");
        assert!(serde_json::from_str::<Proposal>(r#"{"goal":"g"}"#).unwrap().acceptance_criteria.is_empty() && serde_json::from_str::<Proposal>(r#"{"acceptanceCriteria":["a"]}"#).unwrap().acceptance_criteria == vec!["a".to_owned()]);
        // The approved criteria are frozen, numbered, into every step's task; the plan without criteria adds no key.
        let with = propose_in(&mut db, &draft(&p)).unwrap();
        let (_, start) = approve_in(&db, &with.id).unwrap();
        assert!(start.tasks.iter().all(|(_, t)| t["acceptance"] == json!([{"number": 1, "text": "El informe responde la pregunta"}, {"number": 2, "text": "Hay fuentes citadas"}])));
        let flow = flow_store::create_in(&mut db, &flow_store::NewFlow { department: "d1", conversation: "g1", mode: "simulated", language: "es", request: &with.request, references: &[], plan: Some(&start) }).unwrap();
        assert_eq!(super::super::task_acceptance::items_of(flow.steps[0].task.as_ref()).len(), 2);
        running_in(&db, &with.id, &flow.id).unwrap();
        // The engine accepts an agent's claim for the running step of THIS flow and the user's review on the plan; the criteria of the old draft stay out.
        flow_store::step_started_in(&db, &flow.id, 1, &json!({})).unwrap();
        super::super::task_acceptance::claim_in(&mut db, &flow.id, 1, 1, "met", "listo", &[], &[], &Default::default()).unwrap();
        let none = super::super::task_acceptance::Observed::default();
        let fp = super::super::task_acceptance::fingerprint_in(&db, &with.id, &with.criteria[0].id, &none).unwrap();
        super::super::task_acceptance::review_in(&mut db, &with.id, &with.criteria[0].id, "met", "", Some(&fp), &none).unwrap();
        assert_eq!(super::super::task_acceptance::review_in(&mut db, &with.id, &plan.criteria[0].id, "met", "", Some(&fp), &none).unwrap_err().to_string(), "acceptance.unknownCriterion", "a criterion of the replaced draft is not this plan's");
        // Editing criteria with the plan edit rules: a draft changes freely, the approved plan only rewords.
        assert_eq!(edit_in(&mut db, &with.id, &[]).unwrap_err().to_string(), "plan.notDraft");
    }

    #[test]
    fn the_markdown_lists_the_plan_and_gets_a_result_section_when_the_flow_ends() {
        let mut db = database();
        flow_store::set_stages_in(&mut db, "d1", &ids(&[&["a"], &["b"]])).unwrap();
        let mut p = proposal(vec![task("ana", "Investiga\nlas fuentes"), task("beto", "Escribe")]);
        p.assumptions = vec!["Hay internet".into()]; p.suggestions = vec!["Añadir QA".into()];
        let plan = propose_in(&mut db, &draft(&p)).unwrap();
        let md = render_markdown(&plan, None);
        for expected in ["# Plan: Hacer el informe", "- Estado: borrador", "> haz el informe", "### Etapa 1", "- **ana**: Investiga\n  las fuentes", "  - Resultado esperado: un archivo", "## Supuestos", "- Hay internet", "## Sugerencias", "- Añadir QA"] {
            assert!(md.contains(expected), "{expected}\n{md}");
        }
        assert!(!md.contains("## Resultado"), "no result before the flow ends");
        let (_, start) = approve_in(&db, &plan.id).unwrap();
        let flow = flow_store::create_in(&mut db, &flow_store::NewFlow { department: "d1", conversation: "g1", mode: "simulated", language: "es", request: &plan.request, references: &[], plan: Some(&start) }).unwrap();
        running_in(&db, &plan.id, &flow.id).unwrap();
        flow_store::step_done_in(&mut db, &flow.id, 1, "R1", Some("hizo 1")).unwrap();
        flow_store::step_done_in(&mut db, &flow.id, 2, "R2 final", None).unwrap();
        flow_store::finish_in(&db, &flow.id).unwrap();
        let ended = flow_store::load_in(&db, &flow.id).unwrap();
        flow_ended_in(&db, &ended);
        let md = render_markdown(&load_in(&db, &plan.id).unwrap(), Some(&ended));
        assert!(md.contains("- Estado: terminado") && md.contains("## Resultado") && md.contains("**ana** (etapa 1): hecho — hizo 1") && md.contains("### Entrega final (beto)

R2 final"), "{md}");
        let mut consolidated = ended.clone();
        consolidated.consolidation = Some(flow_store::Consolidation { coordinator_id: "k".into(), coordinator_name: "coord".into(), status: "done".into(), result: Some("Las entregas coinciden; no se integraron archivos.".into()), error: None, attempts: 1 });
        let consolidated_md = render_markdown(&load_in(&db, &plan.id).unwrap(), Some(&consolidated));
        assert!(consolidated_md.contains("### Consolidación del coordinador (coord)") && consolidated_md.contains("no se integraron archivos") && !consolidated_md.contains("### Entrega final (beto)"), "{consolidated_md}");
        assert_eq!(slug("Informe ñandú: ¡ya!"), "informe-nandu-ya");
        assert_eq!(slug("???"), "plan");
    }

    #[test]
    fn auto_run_is_off_by_default_needs_planning_and_goes_off_with_it() {
        let mut db = database();
        assert!(!auto_run_in(&db, "d1"));
        assert_eq!(set_auto_run_in(&db, "d1", true).unwrap_err().to_string(), "plan.noCoordinator", "planning must be on first");
        assert_eq!(set_auto_run_in(&db, "nope", true).unwrap_err().to_string(), "plan.departmentNotFound");
        set_coordinator_in(&mut db, "d1", Some("k")).unwrap();
        set_enabled_in(&db, "d1", true).unwrap();
        set_auto_run_in(&db, "d1", true).unwrap();
        assert!(auto_run_in(&db, "d1"));
        set_enabled_in(&db, "d1", false).unwrap();
        assert!(!auto_run_in(&db, "d1"), "switching planning off switches the autonomous run off too");
        set_enabled_in(&db, "d1", true).unwrap();
        set_auto_run_in(&db, "d1", true).unwrap();
        set_coordinator_in(&mut db, "d1", None).unwrap();
        assert!(!auto_run_in(&db, "d1"), "removing the coordinator too");
    }

    #[test]
    fn the_audit_log_marks_automatic_actions_counts_the_hourly_cap_and_keeps_refusals() {
        let db = database();
        ensure_autonomy(&db).unwrap();
        ensure_autonomy(&db).unwrap();
        let now = unix_now();
        log_auto_in(&db, "plan.autoApproved", "d1", "p1", "", "");
        log_auto_in(&db, "plan.autoRefused", "d1", "p2", "", "plan.autoCap");
        log_auto_in(&db, "inbound.autoQueued", "d1", "i1", "bot", "");
        assert_eq!(auto_refs_in(&db, &["p1".into(), "p2".into(), "i1".into(), "zz".into()]).unwrap(), vec!["p1".to_owned()], "only what really ran is tagged automatic");
        assert_eq!(auto_refusal_in(&db, "p2").as_deref(), Some("plan.autoCap"));
        assert_eq!(auto_started_since_in(&db, "d1", now - 3600), 1);
        assert_eq!(auto_started_since_in(&db, "d1", now + 10), 0, "older than the hour does not count");
        assert_eq!(auto_started_since_in(&db, "d2", now - 3600), 0);
    }
}
