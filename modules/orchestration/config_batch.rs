//! Batches of configuration changes proposed to the user (phase 1 of docs/design/coordinator-config-writes.md).
//!
//! This is the BASE, with no model involved. A batch is a draft list of typed changes. The user sees every change with the full
//! text that would be written, ticks the ones to keep and presses Apply once: the ticked changes run together (all or nothing,
//! the earlier ones are compensated if a later one fails), ONE entry goes to the Output panel and the whole before/after is kept
//! in `config_changes`. Undo works per batch and is refused when anything it touched changed after Apply (hash guard).
//!
//! What a change does lives in an [`Executor`]; this file knows nothing about agents, flows or Skills. Phase 2 (flow layout, new
//! agents) and phase 3 (Skills) add an executor each and register it in [`executor`]; the pipeline does not change. Phase 2 registers `flow.layout` and
//! `agent.create` (config_kinds.rs); the demo kind is compiled in tests and debug builds only. The batch tables, the second switch (`departments.config_writes`) and the actions exist and are
//! tested, and a dev-only action creates a demo batch so the card can be seen.
//!
//! Rules (from the design): never deletes (no executor may remove user data; undo of a CREATION sends it to a trash), never
//! automatic (Apply, Undo and Dismiss are user clicks that no auto mode or inbound MCP can reach), at most [`MAX_CHANGES`] changes
//! and one pending batch per department, nothing while a flow of the department is unfinished, and the second switch is off by
//! default and only exists under the coordinator switch.
// Release builds have no producer of drafts until phase 2 plugs the coordinator's tool into `propose_in`; the pipeline is complete and tested.
#![cfg_attr(not(debug_assertions), allow(dead_code))]
use super::*;
use rusqlite::{Connection, OptionalExtension, params};
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::io;
use std::path::Path;

pub(super) fn code(c: &str) -> io::Error { io::Error::other(format!("config.{c}")) }
fn db_err(e: rusqlite::Error) -> io::Error { io::Error::other(e) }

/// Most changes one batch may hold.
pub(super) const MAX_CHANGES: usize = 10;
/// Longest JSON payload of one change (bytes). The design's largest text is a Skill body of 12,000 characters.
const MAX_PAYLOAD_BYTES: usize = 60_000;
const MAX_LABEL_CHARS: usize = 120;
/// Most characters of text (instructions, Skill text) one batch may write, so one card stays readable (design 10.3.3).
pub(super) const MAX_BATCH_TEXT: usize = 40_000;
/// The source of a batch a team migration applies (see inbound-mcp/migration.rs).
pub(super) const MIGRATION_SOURCE: &str = "migration";
/// Kinds that change existing agents (their Skills, their instructions, their provider/model/thinking level): only a planning turn that
/// started from the user's own message may propose them.
pub(super) const USER_ASKED_KINDS: [&str; 4] = [skill_kinds::SKILL_CREATE, skill_kinds::SKILL_EDIT, settings_kinds::AGENT_SETTINGS, instructions_kinds::AGENT_INSTRUCTIONS];

/// The detector of Skills and agent instructions (links, commands, credential files, injection phrases, keys) applied to a whole new text:
/// (flags, looks_like_a_secret). Shared with the coordinator policy's free text.
pub(super) fn scan_text(text: &str) -> (Vec<String>, bool) {
    let lines: Vec<(skill_kinds::Op, String)> = text.lines().map(|l| (skill_kinds::Op::Add, l.to_owned())).collect();
    let scan = skill_kinds::scan_added(&lines);
    (scan.flags, scan.secret)
}

/// Plain tables and one guarded column, NOT a schema version (an older build opens the database and never reads them).
pub(super) fn ensure_config_batches(db: &Connection) -> io::Result<()> {
    let has: bool = db.query_row("SELECT EXISTS(SELECT 1 FROM pragma_table_info('departments') WHERE name='config_writes')", [], |r| r.get(0)).map_err(db_err)?;
    if !has { db.execute_batch("ALTER TABLE departments ADD COLUMN config_writes INTEGER NOT NULL DEFAULT 0 CHECK(config_writes IN (0,1));").map_err(db_err)?; }
    db.execute_batch("CREATE TABLE IF NOT EXISTS config_batches (
            id TEXT PRIMARY KEY,
            department_id TEXT NOT NULL REFERENCES departments(id) ON DELETE CASCADE,
            status TEXT NOT NULL CHECK(status IN ('pending','applied','undone','dismissed')),
            source TEXT NOT NULL DEFAULT '',
            revision TEXT NOT NULL,
            created_at INTEGER NOT NULL,
            applied_at INTEGER,
            undone_at INTEGER
        );
        CREATE UNIQUE INDEX IF NOT EXISTS config_batches_one_pending ON config_batches(department_id) WHERE status='pending';
        CREATE INDEX IF NOT EXISTS config_batches_by_department ON config_batches(department_id, created_at);
        CREATE TABLE IF NOT EXISTS config_changes (
            id TEXT PRIMARY KEY,
            batch_id TEXT NOT NULL REFERENCES config_batches(id) ON DELETE CASCADE,
            idx INTEGER NOT NULL,
            kind TEXT NOT NULL,
            label TEXT NOT NULL,
            payload TEXT NOT NULL,
            depends_on TEXT NOT NULL DEFAULT '[]',
            state_hash TEXT NOT NULL,
            applied INTEGER NOT NULL DEFAULT 0 CHECK(applied IN (0,1)),
            before TEXT,
            after TEXT,
            after_hash TEXT,
            undo TEXT,
            UNIQUE(batch_id, idx)
        );").map_err(db_err)?;
    // Accept ("keep it"): the user confirmed an applied batch; its card goes away and Undo ends. A guarded column, like config_writes.
    let accepted: bool = db.query_row("SELECT EXISTS(SELECT 1 FROM pragma_table_info('config_batches') WHERE name='accepted_at')", [], |r| r.get(0)).map_err(db_err)?;
    if !accepted { db.execute_batch("ALTER TABLE config_batches ADD COLUMN accepted_at INTEGER;").map_err(db_err)?; }
    // The write-ahead journal of Apply (see "Apply" below). `applying_at`: Apply claimed the batch; `interrupted_at`: the app closed or a
    // rollback failed half way, so only the user may decide (resume, undo what was applied, or leave it). `started`/`picked` are per change.
    for (table, column, ddl) in [("config_batches", "applying_at", "INTEGER"), ("config_batches", "interrupted_at", "INTEGER"),
        ("config_changes", "started", "INTEGER NOT NULL DEFAULT 0"), ("config_changes", "picked", "INTEGER NOT NULL DEFAULT 0")] {
        let has: bool = db.query_row(&format!("SELECT EXISTS(SELECT 1 FROM pragma_table_info('{table}') WHERE name='{column}')"), [], |r| r.get(0)).map_err(db_err)?;
        if !has { db.execute_batch(&format!("ALTER TABLE {table} ADD COLUMN {column} {ddl};")).map_err(db_err)?; }
    }
    Ok(())
}

// ---------------------------------------------------------------------------------------------------------------
// The second switch: `departments.config_writes`

/// Whether the coordinator may leave configuration batches in this department. Off by default; only meaningful with planning on.
pub(super) fn config_writes_in(db: &Connection, department: &str) -> bool {
    let on: i64 = db.query_row("SELECT config_writes FROM departments WHERE id=?1", [department], |r| r.get(0)).optional().ok().flatten().unwrap_or(0);
    on == 1 && plan_store::coordinator_enabled_in(db, department).unwrap_or(false) && plan_store::coordinator_in(db, department).ok().flatten().is_some()
}

/// Turns the switch on or off. Needs planning on to switch it on ("plan.noCoordinator"). Not locked by a running flow: it only
/// decides whether later proposals are accepted; applying anything is what the flow lock guards.
pub(super) fn set_config_writes_in(db: &Connection, department: &str, enabled: bool) -> io::Result<()> {
    let exists: bool = db.query_row("SELECT EXISTS(SELECT 1 FROM departments WHERE id=?1)", [department], |r| r.get(0)).map_err(db_err)?;
    if !exists { return Err(io::Error::other("plan.departmentNotFound")); }
    if enabled && !(plan_store::coordinator_enabled_in(db, department)? && plan_store::coordinator_in(db, department)?.is_some()) { return Err(io::Error::other("plan.noCoordinator")); }
    db.execute("UPDATE departments SET config_writes=?2 WHERE id=?1", params![department, enabled as i64]).map_err(db_err)?;
    if !enabled {
        // A draft nobody can apply any more is dropped, like a dismissed one (nothing was written).
        db.execute("UPDATE config_batches SET status='dismissed' WHERE department_id=?1 AND status='pending' AND applying_at IS NULL AND interrupted_at IS NULL", [department]).map_err(db_err)?;
    }
    Ok(())
}

// ---------------------------------------------------------------------------------------------------------------
// Kinds of change

/// What the user reads for one change: the FULL text that would be written (never truncated) and, when it replaces something,
/// the text it replaces (the UI shows a before/after).
pub(super) struct Preview { pub text: String, pub before: Option<String>,
    /// Extra data for the card (for example the choices of a dropdown). Null when the kind has none.
    pub meta: Value }
/// The result of applying one change: what it replaced, what it left, and what its own Undo needs.
pub(super) struct Applied { pub before: Value, pub after: Value, pub undo: Value }

/// One kind of change. Every method is a pure function of the database, the app folder and the payload, so the pipeline can
/// check, preview, apply and undo any kind the same way. An executor never deletes user data: undoing a creation moves it to a
/// trash, undoing an edit puts the previous content back.
pub(super) trait Executor: Sync {
    /// Rejects an unusable payload with a `config.*` code (the proposal fails and nothing is saved).
    fn validate(&self, db: &Connection, root: &Path, department: &str, payload: &Value) -> io::Result<()>;
    /// A hash of the current state of everything this change touches (agents, stages, Skill files). It is saved when the batch is
    /// proposed (Apply is refused as stale if it changed) and after Apply (Undo is refused if it changed).
    fn state_hash(&self, db: &Connection, root: &Path, department: &str, payload: &Value) -> io::Result<String>;
    fn describe(&self, db: &Connection, root: &Path, department: &str, payload: &Value) -> io::Result<Preview>;
    fn apply(&self, db: &mut Connection, root: &Path, department: &str, payload: &Value) -> io::Result<Applied>;
    fn undo(&self, db: &mut Connection, root: &Path, department: &str, applied: &Applied) -> io::Result<()>;
    /// Names of the agents this change would create (so a later change of the same batch may refer to them).
    fn creates(&self, _payload: &Value) -> Vec<String> { Vec::new() }
    /// Names of agents this change refers to; one an earlier change creates becomes a dependency automatically.
    fn references(&self, _payload: &Value) -> Vec<String> { Vec::new() }
    /// `validate` for a change that may refer to agents created earlier in the same batch (`planned`, by name).
    fn validate_planned(&self, db: &Connection, root: &Path, department: &str, payload: &Value, _planned: &[String]) -> io::Result<()> { self.validate(db, root, department, payload) }
    /// Problems the user must fix before Apply (an unavailable provider or model). Unlike `validate` they do not reject the
    /// proposal: the card shows them and Apply is refused (`config.hasProblems`) until none is left.
    fn problems(&self, _db: &Connection, _root: &Path, _department: &str, _payload: &Value) -> Vec<String> { Vec::new() }
    /// Payload fields the user may change in the card before Apply (nothing else can be edited).
    fn editable(&self) -> &'static [&'static str] { &[] }
    /// The payload as it is SAVED: a kind may freeze a decision that depends on the team at proposal time (for example that an
    /// agent is made from scratch), so Apply does what the card showed even after earlier changes of the batch ran.
    fn normalize(&self, _db: &Connection, _department: &str, payload: &Value) -> Value { payload.clone() }
    /// `describe` for a change that may build on agents created earlier in the same batch (`earlier`: their payloads, in order).
    fn describe_planned(&self, db: &Connection, root: &Path, department: &str, payload: &Value, _earlier: &[&Value]) -> io::Result<Preview> { self.describe(db, root, department, payload) }
    /// `problems` for a change that may build on agents created earlier in the same batch.
    fn problems_planned(&self, db: &Connection, root: &Path, department: &str, payload: &Value, _earlier: &[&Value]) -> Vec<String> { self.problems(db, root, department, payload) }
    /// What this change writes, as one key per target (an agent's Skill...): two changes of one batch may not share a target.
    fn targets(&self, _payload: &Value) -> Vec<String> { Vec::new() }
    /// Characters of text this change writes (instructions, Skill text), for the per-batch cap [`MAX_BATCH_TEXT`].
    fn text_chars(&self, _payload: &Value) -> usize { 0 }
    /// Warnings of the detector (URLs, commands, credential files, injection phrases, encoded blobs in ADDED text). A flagged change
    /// is applied only when the user confirmed it a second time ("I read the flagged lines").
    fn flags(&self, _db: &Connection, _root: &Path, _department: &str, _payload: &Value) -> Vec<String> { Vec::new() }
}

/// Payloads of the agent-creating changes among the earlier ones of a batch (the agents a later change may copy), in order.
fn earlier_creates<'a>(items: impl Iterator<Item = (&'a str, &'a Value)>) -> Vec<&'a Value> {
    items.filter(|(kind, payload)| executor(kind).is_some_and(|e| !e.creates(payload).is_empty())).map(|(_, payload)| payload).collect()
}

/// Handle of a name, to compare agent names the way @mentions do.
fn handle(name: &str) -> String { chat_storage::agent_handle(name) }

/// The error for a change that names an agent: `coordinatorSelf` when the name is the department's coordinator (it never changes
/// its own Skills, instructions or settings; only the user does, in Settings), `unknownAgent` otherwise.
pub(super) fn missing_agent(db: &Connection, department: &str, wanted: &str) -> io::Error {
    let coordinator: Option<String> = db.query_row("SELECT name FROM agents WHERE department_id=?1 AND is_coordinator=1", [department], |r| r.get(0)).optional().ok().flatten();
    if coordinator.is_some_and(|n| handle(&n) == handle(wanted)) { code("coordinatorSelf") } else { code("unknownAgent") }
}

/// Names created by the changes before index `i`.
fn planned_before<'a>(items: impl Iterator<Item = (&'a str, &'a Value)>) -> Vec<String> {
    items.filter_map(|(kind, payload)| executor(kind).map(|e| e.creates(payload))).flatten().collect()
}

/// The kinds the batches support: `flow.layout` and `agent.create` (phase 2), `skill.create` and `skill.edit` (agents' own Skills,
/// config_skills.rs), `agent.settings` (provider, model and thinking level of an existing agent, config_settings.rs) and
/// `agent.instructions` (the instructions of an existing agent, config_instructions.rs). The demo kind exists only in tests and debug
/// builds. Nothing else can be expressed: no delete, no rename, no move, nothing about the coordinator itself.
fn executor(kind: &str) -> Option<&'static dyn Executor> {
    match kind {
        #[cfg(any(test, debug_assertions))]
        demo::KIND => Some(&demo::DemoSetting),
        kinds::LAYOUT => Some(&kinds::FlowLayout),
        kinds::AGENT_CREATE => Some(&kinds::AgentCreate),
        skill_kinds::SKILL_CREATE => Some(&skill_kinds::SkillCreate),
        skill_kinds::SKILL_EDIT => Some(&skill_kinds::SkillEdit),
        settings_kinds::AGENT_SETTINGS => Some(&settings_kinds::AgentSettings),
        instructions_kinds::AGENT_INSTRUCTIONS => Some(&instructions_kinds::AgentInstructions),
        migration_kinds::COORDINATOR_SET => Some(&migration_kinds::CoordinatorSet),
        _ => None,
    }
}

/// The enabled providers in the order the app offers them (for the migration preview, which only reads).
pub(super) fn migration_provider_ids(db: &Connection) -> io::Result<Vec<String>> {
    Ok(kinds::providers_offered(db)?.iter().filter_map(|p| p["id"].as_str().map(str::to_owned)).collect())
}
/// What keeps a provider, model and thinking level from being applied (same rules as `agent.create`), for the migration preview.
pub(super) fn migration_setup_problems(db: &Connection, provider: &str, model: Option<&str>, effort: Option<&str>) -> Vec<String> { kinds::setup_problems(db, provider, model, effort) }

pub(super) fn sha256_hex(text: &str) -> String {
    let mut h = Sha256::new();
    h.update(text.as_bytes());
    h.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

// ---------------------------------------------------------------------------------------------------------------
// Proposing (the source of the draft is outside this file: a test, the dev action and, later, the coordinator's tool)

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct ProposedChange {
    pub kind: String,
    /// One line for the row title (control characters are dropped).
    pub label: String,
    pub payload: Value,
    /// Indexes (into the same list) of earlier changes this one belongs to: it cannot be applied without them.
    #[serde(default)]
    pub depends_on: Vec<usize>,
}

/// The stages of the flow as one string: a draft is stale when the flow changed, whatever its kinds touch.
fn layout_signature(db: &Connection, department: &str) -> io::Result<String> {
    Ok(flow_store::active_in(db, department)?.iter().map(|e| format!("{}:{}", e.agent_id, e.stage.unwrap_or(0))).collect::<Vec<_>>().join("|"))
}

/// The revision of a batch: the flow plus the state hash of each change, in order.
fn revision_of(layout: &str, hashes: &[String]) -> String { sha256_hex(&format!("{layout}\u{1f}{}", hashes.join("\u{1f}"))) }

/// Saves a draft batch. Applies nothing. Refused when the switch is off, when the batch is empty or too large, when one is
/// already pending, and when a change is unknown, malformed or points at a later change.
pub(super) fn propose_in(db: &mut Connection, root: &Path, department: &str, source: &str, changes: &[ProposedChange], now: i64) -> io::Result<String> {
    // A migration is the user's own single Apply of a reviewed preview: it has its own larger caps and does not need the coordinator's
    // switch (the department may not even exist yet, so it has no coordinator). Every other source keeps the original rules.
    let migration = source == MIGRATION_SOURCE;
    let (max_changes, max_text) = if migration { (super::migration_plan::MAX_MIGRATION_CHANGES, super::migration_plan::MAX_MIGRATION_TEXT) } else { (MAX_CHANGES, MAX_BATCH_TEXT) };
    if !migration && !config_writes_in(db, department) { return Err(code("disabled")); }
    if changes.is_empty() { return Err(code("empty")); }
    if changes.len() > max_changes { return Err(code("tooMany")); }
    let pending: bool = db.query_row("SELECT EXISTS(SELECT 1 FROM config_batches WHERE department_id=?1 AND status='pending')", [department], |r| r.get(0)).map_err(db_err)?;
    if pending { return Err(code("pending")); }
    let mut rows = Vec::new();
    let mut deps: Vec<Vec<usize>> = Vec::new();
    let mut payloads: Vec<Value> = Vec::new();
    let (mut targets, mut text) = (Vec::<String>::new(), 0usize);
    for (i, c) in changes.iter().enumerate() {
        let exec = executor(&c.kind).ok_or_else(|| code("unsupportedKind"))?;
        if !migration && c.kind == migration_kinds::COORDINATOR_SET { return Err(code("unsupportedKind")); }
        if c.payload.to_string().len() > MAX_PAYLOAD_BYTES { return Err(code("tooLarge")); }
        // One change per target: two edits of the same Skill in one batch would hide one behind the other.
        for t in exec.targets(&c.payload) { if targets.contains(&t) { return Err(code("duplicateTarget")); } targets.push(t); }
        text += exec.text_chars(&c.payload);
        if text > max_text { return Err(code("tooMuchText")); }
        if c.depends_on.iter().any(|&d| d >= i) { return Err(code("invalidDependency")); }
        let planned = planned_before(changes[..i].iter().map(|p| (p.kind.as_str(), &p.payload)));
        exec.validate_planned(db, root, department, &c.payload, &planned)?;
        // A change that refers to an agent an earlier change creates belongs to it, whatever the proposal said.
        let mut dep = c.depends_on.clone();
        for wanted in exec.references(&c.payload) {
            if let Some(j) = (0..i).find(|&j| executor(&changes[j].kind).is_some_and(|e| e.creates(&changes[j].payload).iter().any(|n| handle(n) == handle(&wanted)))) {
                if !dep.contains(&j) { dep.push(j); }
            }
        }
        deps.push(dep);
        let label: String = c.label.chars().filter(|ch| !ch.is_control()).take(MAX_LABEL_CHARS).collect();
        let payload = exec.normalize(db, department, &c.payload);
        rows.push((exec.state_hash(db, root, department, &payload)?, label));
        payloads.push(payload);
    }
    let hashes: Vec<String> = rows.iter().map(|r| r.0.clone()).collect();
    let revision = revision_of(&layout_signature(db, department)?, &hashes);
    let batch = uuid::Uuid::new_v4().to_string();
    let tx = db.transaction().map_err(db_err)?;
    tx.execute("INSERT INTO config_batches(id, department_id, status, source, revision, created_at) VALUES(?1,?2,'pending',?3,?4,?5)", params![batch, department, source, revision, now]).map_err(db_err)?;
    for (i, (((c, payload), dep), (hash, label))) in changes.iter().zip(payloads).zip(deps).zip(rows).enumerate() {
        tx.execute("INSERT INTO config_changes(id, batch_id, idx, kind, label, payload, depends_on, state_hash) VALUES(?1,?2,?3,?4,?5,?6,?7,?8)",
            params![uuid::Uuid::new_v4().to_string(), batch, i as i64, c.kind, label, payload.to_string(), json!(dep).to_string(), hash]).map_err(db_err)?;
    }
    tx.commit().map_err(db_err)?;
    Ok(batch)
}

// ---------------------------------------------------------------------------------------------------------------
// Reading

struct Change { id: String, idx: i64, kind: String, label: String, payload: Value, depends_on: Vec<usize>, state_hash: String, applied: bool,
    before: Option<Value>, after: Option<Value>, after_hash: Option<String>, undo: Option<Value> }
struct Batch { id: String, source: String, department: String, status: String, revision: String, created_at: i64, applied_at: Option<i64>, changes: Vec<Change> }

fn load_in(db: &Connection, batch: &str) -> io::Result<Batch> {
    let mut b = db.query_row("SELECT id, department_id, status, revision, created_at, applied_at, source FROM config_batches WHERE id=?1", [batch],
        |r| Ok(Batch { id: r.get(0)?, department: r.get(1)?, status: r.get(2)?, revision: r.get(3)?, created_at: r.get(4)?, applied_at: r.get(5)?, source: r.get(6)?, changes: Vec::new() }))
        .optional().map_err(db_err)?.ok_or_else(|| code("batchNotFound"))?;
    let json_of = |s: Option<String>| s.and_then(|s| serde_json::from_str::<Value>(&s).ok());
    let mut q = db.prepare("SELECT id, idx, kind, label, payload, depends_on, state_hash, applied, before, after, after_hash, undo FROM config_changes WHERE batch_id=?1 ORDER BY idx").map_err(db_err)?;
    b.changes = q.query_map([batch], |r| Ok(Change {
        id: r.get(0)?, idx: r.get(1)?, kind: r.get(2)?, label: r.get(3)?,
        payload: serde_json::from_str(&r.get::<_, String>(4)?).unwrap_or(Value::Null),
        depends_on: serde_json::from_str(&r.get::<_, String>(5)?).unwrap_or_default(),
        state_hash: r.get(6)?, applied: r.get::<_, i64>(7)? == 1, before: json_of(r.get(8)?), after: json_of(r.get(9)?), after_hash: r.get(10)?, undo: json_of(r.get(11)?),
    })).map_err(db_err)?.collect::<rusqlite::Result<_>>().map_err(db_err)?;
    Ok(b)
}

fn pending_id(db: &Connection, department: &str) -> io::Result<Option<String>> {
    db.query_row("SELECT id FROM config_batches WHERE department_id=?1 AND status='pending' AND interrupted_at IS NULL", [department], |r| r.get(0)).optional().map_err(db_err)
}
/// The batch whose Apply was interrupted (the app closed, or a rollback failed) and waits for the user's decision, if any. While there is
/// one the department's team is locked like during an unfinished flow: no flow starts and no other draft can be saved.
pub(super) fn interrupted_in(db: &Connection, department: &str) -> io::Result<Option<String>> {
    // Older databases (and the unit tests of other modules) may not have the batch tables yet.
    let has: bool = db.query_row("SELECT EXISTS(SELECT 1 FROM pragma_table_info('config_batches') WHERE name='interrupted_at')", [], |r| r.get(0)).map_err(db_err)?;
    if !has { return Ok(None); }
    db.query_row("SELECT id FROM config_batches WHERE department_id=?1 AND status='pending' AND interrupted_at IS NOT NULL", [department], |r| r.get(0)).optional().map_err(db_err)
}

/// Whether the team is not what the draft was written against any more.
fn is_stale(db: &Connection, root: &Path, b: &Batch) -> io::Result<bool> {
    let mut hashes = Vec::new();
    for c in &b.changes {
        let Some(exec) = executor(&c.kind) else { return Ok(true) };
        hashes.push(exec.state_hash(db, root, &b.department, &c.payload)?);
    }
    Ok(revision_of(&layout_signature(db, &b.department)?, &hashes) != b.revision)
}

/// What the UI needs: the pending draft with every change in full, and the batches the user can still undo (newest first, at most
/// three; an accepted batch is no longer listed). Null when the department has no coordinator switch on; the draft only shows while the second switch is on.
pub(super) fn state_in(db: &Connection, department: &str) -> io::Result<Value> { state_with(db, &chat_storage::app_root()?, department) }
/// `state_in` against an app folder (tests use a temporary one: Skill kinds read files there).
pub(super) fn state_with(db: &Connection, root: &Path, department: &str) -> io::Result<Value> {
    let enabled = config_writes_in(db, department);
    let root = root.to_path_buf();
    let locked = flow_store::unfinished_in(db, department)?.is_some();
    let pending = match (enabled, pending_id(db, department)?) {
        (true, Some(id)) => {
            let b = load_in(db, &id)?;
            let stale = is_stale(db, &root, &b)?;
            let mut changes = Vec::new();
            for c in &b.changes {
                let exec = executor(&c.kind);
                let earlier = earlier_creates(b.changes.iter().take(c.idx as usize).map(|p| (p.kind.as_str(), &p.payload)));
                let preview = exec.map(|e| e.describe_planned(db, &root, department, &c.payload, &earlier)).transpose()?;
                let problems = exec.map(|e| e.problems_planned(db, &root, department, &c.payload, &earlier)).unwrap_or_default();
                let flags = exec.map(|e| e.flags(db, &root, department, &c.payload)).unwrap_or_default();
                changes.push(json!({"id": c.id, "index": c.idx, "kind": c.kind, "label": c.label, "dependsOn": c.depends_on, "flags": flags,
                    "text": preview.as_ref().map(|p| p.text.clone()), "meta": preview.as_ref().map(|p| p.meta.clone()).unwrap_or(Value::Null),
                    "problems": problems, "editable": exec.map(|e| e.editable()).unwrap_or(&[]), "before": preview.and_then(|p| p.before)}));
            }
            let applying: bool = db.query_row("SELECT applying_at IS NOT NULL FROM config_batches WHERE id=?1", [&b.id], |r| r.get(0)).map_err(db_err)?;
            json!({"id": b.id, "createdAt": b.created_at, "stale": stale, "applying": applying, "changes": changes})
        }
        _ => Value::Null,
    };
    let interrupted = match interrupted_in(db, department)? { Some(id) => interrupted_view(db, &root, &id)?, None => Value::Null };
    let mut q = db.prepare("SELECT id FROM config_batches WHERE department_id=?1 AND status='applied' AND accepted_at IS NULL ORDER BY applied_at DESC, rowid DESC LIMIT 3").map_err(db_err)?;
    let ids: Vec<String> = q.query_map([department], |r| r.get(0)).map_err(db_err)?.collect::<rusqlite::Result<_>>().map_err(db_err)?;
    let mut applied = Vec::new();
    for id in ids {
        let b = load_in(db, &id)?;
        // Undo is refused when a target changed after Apply; then "Restore previous version" may still propose the old text back.
        let undoable = undo_blocker(db, &root, &b)?.is_none();
        let restorable = !undoable && !restore_changes(db, &root, &b).is_empty();
        applied.push(json!({"id": b.id, "appliedAt": b.applied_at, "labels": b.changes.iter().filter(|c| c.applied).map(|c| c.label.clone()).collect::<Vec<_>>(), "undoable": undoable, "restorable": restorable}));
    }
    Ok(json!({"enabled": enabled, "pending": pending, "applied": applied, "locked": locked, "interrupted": interrupted}))
}

// ---------------------------------------------------------------------------------------------------------------
// Apply, Undo, Dismiss (only the user's clicks reach these; see coordinator.rs)

/// The selection with everything the ticked changes depend on checked: a ticked change whose parent is not ticked is refused.
fn selection_in(b: &Batch, selected: &[String]) -> io::Result<Vec<usize>> {
    let mut picked: Vec<usize> = Vec::new();
    for id in selected {
        let c = b.changes.iter().find(|c| &c.id == id).ok_or_else(|| code("invalidSelection"))?;
        if !picked.contains(&(c.idx as usize)) { picked.push(c.idx as usize); }
    }
    if picked.is_empty() { return Err(code("nothingSelected")); }
    picked.sort_unstable();
    for &i in &picked {
        let c = b.changes.iter().find(|c| c.idx as usize == i).ok_or_else(|| code("invalidSelection"))?;
        if c.depends_on.iter().any(|d| !picked.contains(d)) { return Err(code("dependency")); }
    }
    Ok(picked)
}

/// Applies the ticked changes of a pending batch, all or nothing. Refused while a flow is unfinished (`flow.locked`), when the
/// switch is off, and when the team changed since the draft was written (`config.stale`; nothing is applied from an old proposal).
/// If a change fails, the ones already applied are undone in reverse order and the batch stays pending.
/// `confirmed`: the changes whose detector warnings the user confirmed a second time; a ticked, flagged change that is not in it is
/// refused (`config.needsConfirmation`).
pub(super) fn apply_checked_in(db: &mut Connection, root: &Path, department: &str, batch: &str, selected: &[String], confirmed: &[String], now: i64) -> io::Result<Value> {
    let b = load_in(db, batch)?;
    if b.department != department { return Err(code("batchNotFound")); }
    if b.status != "pending" { return Err(code("notPending")); }
    if db.query_row("SELECT applying_at IS NOT NULL OR interrupted_at IS NOT NULL FROM config_batches WHERE id=?1", [batch], |r| r.get::<_, bool>(0)).map_err(db_err)? { return Err(code("alreadyApplying")); }
    if b.source != MIGRATION_SOURCE && !config_writes_in(db, department) { return Err(code("disabled")); }
    if flow_store::unfinished_in(db, department)?.is_some() { return Err(io::Error::other("flow.locked")); }
    let picked = selection_in(&b, selected)?;
    if is_stale(db, root, &b)? { return Err(code("stale")); }
    let mut planned: Vec<String> = Vec::new();
    let mut earlier: Vec<&Value> = Vec::new();
    for &i in &picked {
        let c = &b.changes[i];
        let exec = executor(&c.kind).ok_or_else(|| code("unsupportedKind"))?;
        exec.validate_planned(db, root, department, &c.payload, &planned)?;
        if !exec.problems_planned(db, root, department, &c.payload, &earlier).is_empty() { return Err(code("hasProblems")); }
        if !exec.flags(db, root, department, &c.payload).is_empty() && !confirmed.contains(&c.id) { return Err(code("needsConfirmation")); }
        let made = exec.creates(&c.payload);
        if !made.is_empty() { earlier.push(&c.payload); }
        planned.extend(made);
    }
    // The atomic claim: only one Apply can win, and from here on the journal says what happened, so a closing app leaves a record.
    let claimed = db.execute("UPDATE config_batches SET applying_at=?2 WHERE id=?1 AND status='pending' AND applying_at IS NULL AND interrupted_at IS NULL", params![batch, now]).map_err(db_err)?;
    if claimed == 0 { return Err(code("alreadyApplying")); }
    for &i in &picked { db.execute("UPDATE config_changes SET picked=1 WHERE id=?1", [&b.changes[i].id]).map_err(db_err)?; }
    run_steps(db, root, department, &b, &picked, true, now)
}

// Where a test may "kill the app": after the step's `started` mark (`"started"`) or after its result was saved (`"done"`). Tests only.
#[cfg(test)]
thread_local! { static CRASH: std::cell::Cell<Option<(usize, &'static str)>> = const { std::cell::Cell::new(None) }; }
#[cfg(test)]
pub(super) fn crash_at(step: usize, phase: &'static str) { CRASH.with(|c| c.set(Some((step, phase)))); }
#[cfg(test)]
fn crash_now(step: usize, phase: &str) -> bool { CRASH.with(|c| if c.get().is_some_and(|(s, p)| s == step && p == phase) { c.set(None); true } else { false }) }
#[cfg(not(test))]
fn crash_now(_: usize, _: &str) -> bool { false }

/// Runs the given steps one by one, writing each step's mark BEFORE it runs and its result (before/after/undo) right AFTER, each in its
/// own commit, so what a killed app leaves can be told apart (see `recover_in`). `fresh`: the first run of an Apply; a failure then undoes
/// this run's steps and puts the batch back to pending. A resumed run keeps what was applied and stays interrupted when it fails.
fn run_steps(db: &mut Connection, root: &Path, department: &str, b: &Batch, steps: &[usize], fresh: bool, now: i64) -> io::Result<Value> {
    let mut done: Vec<(usize, Applied)> = Vec::new();
    for &i in steps {
        let c = &b.changes[i];
        let exec = executor(&c.kind).ok_or_else(|| code("unsupportedKind"))?;
        db.execute("UPDATE config_changes SET started=1 WHERE id=?1", [&c.id]).map_err(db_err)?;
        if crash_now(i, "started") { return Err(io::Error::other("test.crash")); }
        let result = exec.apply(db, root, department, &c.payload).and_then(|a| {
            if crash_now(i, "applied") { return Err(io::Error::other("test.crash")); }
            if crash_now(i, "fail") { return Err(io::Error::other("test.fail")); }
            let hash = exec.state_hash(db, root, department, &c.payload).unwrap_or_default();
            db.execute("UPDATE config_changes SET applied=1, before=?2, after=?3, after_hash=?4, undo=?5 WHERE id=?1",
                params![c.id, a.before.to_string(), a.after.to_string(), hash, a.undo.to_string()]).map_err(db_err)?;
            Ok(a)
        });
        match result {
            Ok(a) => { done.push((i, a)); if crash_now(i, "done") { return Err(io::Error::other("test.crash")); } }
            Err(e) if e.to_string() == "test.crash" => return Err(e),
            Err(e) => {
                if !fresh { db.execute("UPDATE config_batches SET interrupted_at=?2 WHERE id=?1", params![b.id, now]).map_err(db_err)?; return Err(e); }
                // Put the earlier steps back, recording each one as soon as it is undone, so a kill half way through the rollback
                // leaves a journal that says exactly which steps are still applied (recover_in also reconciles the one in between).
                let mut clean = true;
                for (j, a) in done.iter().rev() {
                    let ok = executor(&b.changes[*j].kind).map(|x| x.undo(db, root, department, a).is_ok()).unwrap_or(false);
                    if ok {
                        if crash_now(*j, "undone") { return Err(io::Error::other("test.crash")); }
                        db.execute("UPDATE config_changes SET applied=0 WHERE id=?1", [&b.changes[*j].id]).map_err(db_err)?;
                    }
                    clean &= ok;
                }
                // The step that failed may have written something before it failed: only a target that is still as proposed counts as clean.
                let partial = !untouched(db, root, department, c);
                if clean && !partial { reset_batch(db, &b.id)?; return Err(e); }
                // Something could not be put back, or the failed step left a trace: nothing more happens by itself; the user decides.
                db.execute("UPDATE config_batches SET interrupted_at=?2 WHERE id=?1", params![b.id, now]).map_err(db_err)?;
                return Err(code(if clean { "partialStep" } else { "rollbackIncomplete" }));
            }
        }
    }
    finish_in(db, root, &b.id, now)
}

/// The ids of every change of a batch, in order (what a migration ticks when it applies the whole batch it just proposed).
pub(super) fn change_ids_in(db: &Connection, batch: &str) -> io::Result<Vec<String>> { Ok(load_in(db, batch)?.changes.into_iter().map(|c| c.id).collect()) }
/// What a batch is now: (status, applying, interrupted). `None` when it does not exist.
pub(super) fn batch_state_in(db: &Connection, batch: &str) -> io::Result<Option<(String, bool, bool)>> {
    db.query_row("SELECT status, applying_at IS NOT NULL, interrupted_at IS NOT NULL FROM config_batches WHERE id=?1", [batch], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).optional().map_err(db_err)
}
/// Re-reads what each change of a batch touched and compares it with the state hash recorded right after it was applied. Read only.
/// `match`: unchanged since Apply; `drift`: somebody changed it afterwards (the user, or another batch); `not_applied`: this change never ran.
/// Only kinds, labels and a short hash prefix leave: never the texts.
pub(super) fn verify_changes_in(db: &Connection, root: &Path, batch: &str) -> io::Result<Vec<Value>> {
    let b = load_in(db, batch)?;
    let mut out = Vec::new();
    for c in &b.changes {
        let (result, hash) = match (c.applied, &c.after_hash) {
            (true, Some(expected)) => {
                let now = executor(&c.kind).map(|e| e.state_hash(db, root, &b.department, &c.payload)).transpose()?.unwrap_or_default();
                (if &now == expected { "match" } else { "drift" }, expected.chars().take(12).collect::<String>())
            }
            _ => ("not_applied", String::new()),
        };
        out.push(json!({"kind": c.kind, "label": c.label, "result": result, "evidence": {"stateHash": hash}}));
    }
    Ok(out)
}
/// Drops a draft nobody applied (a migration whose Apply failed cleanly): nothing was written for it.
pub(super) fn discard_pending_in(db: &Connection, batch: &str) -> io::Result<()> {
    db.execute("UPDATE config_batches SET status='dismissed' WHERE id=?1 AND status='pending' AND applying_at IS NULL AND interrupted_at IS NULL", [batch]).map_err(db_err)?;
    Ok(())
}

/// Back to a clean pending draft: nothing is applied, no mark is left.
fn reset_batch(db: &Connection, batch: &str) -> io::Result<()> {
    db.execute("UPDATE config_changes SET started=0, picked=0, applied=0, before=NULL, after=NULL, after_hash=NULL, undo=NULL WHERE batch_id=?1", [batch]).map_err(db_err)?;
    db.execute("UPDATE config_batches SET applying_at=NULL, interrupted_at=NULL WHERE id=?1", [batch]).map_err(db_err)?;
    Ok(())
}

/// Every picked change is applied: record the final state of each (after all of them ran) and close the batch, in one transaction.
fn finish_in(db: &mut Connection, root: &Path, batch: &str, now: i64) -> io::Result<Value> {
    let b = load_in(db, batch)?;
    let tx = db.transaction().map_err(db_err)?;
    let mut applied = 0;
    for c in b.changes.iter().filter(|c| c.applied) {
        let after_hash = executor(&c.kind).map(|e| e.state_hash(&tx, root, &b.department, &c.payload)).transpose()?.unwrap_or_default();
        tx.execute("UPDATE config_changes SET after_hash=?2 WHERE id=?1", params![c.id, after_hash]).map_err(db_err)?;
        applied += 1;
    }
    tx.execute("UPDATE config_batches SET status='applied', applied_at=?2, applying_at=NULL, interrupted_at=NULL WHERE id=?1", params![batch, now]).map_err(db_err)?;
    tx.commit().map_err(db_err)?;
    Ok(json!({"batchId": batch, "applied": applied, "skipped": b.changes.len() - applied}))
}

// ---------------------------------------------------------------------------------------------------------------
// Recovery of an interrupted Apply (the app was closed or killed half way). Nothing here continues by itself.

/// Run when the engine starts. For every batch an Apply claimed but did not finish: a step that was started but has no saved result is
/// "not applied" when what it touches is still as it was proposed, otherwise "uncertain" (it may have happened); if every picked step is
/// applied the batch is simply closed, if none ran it goes back to pending, otherwise it becomes interrupted for the user to decide.
/// Returns how many batches ended up interrupted.
pub(super) fn recover_in(db: &mut Connection, root: &Path, now: i64) -> io::Result<usize> {
    let has: bool = db.query_row("SELECT EXISTS(SELECT 1 FROM pragma_table_info('config_batches') WHERE name='applying_at')", [], |r| r.get(0)).map_err(db_err)?;
    if !has { return Ok(0); }
    let ids: Vec<String> = {
        let mut q = db.prepare("SELECT id FROM config_batches WHERE status='pending' AND applying_at IS NOT NULL AND interrupted_at IS NULL").map_err(db_err)?;
        q.query_map([], |r| r.get(0)).map_err(db_err)?.collect::<rusqlite::Result<_>>().map_err(db_err)?
    };
    let mut interrupted = 0;
    for id in ids {
        // A kill between a rollback's undo and the line that records it leaves a step marked applied whose target is back to what was
        // proposed (and is not what Apply left): it was undone, so it is recorded as not applied.
        for c in load_in(db, &id)?.changes.iter().filter(|c| c.applied) {
            if untouched(db, root, &load_in(db, &id)?.department, c) && !c.after_hash.as_deref().is_some_and(|h| h == c.state_hash) {
                db.execute("UPDATE config_changes SET applied=0, started=0 WHERE id=?1", [&c.id]).map_err(db_err)?;
            }
        }
        let b = load_in(db, &id)?;
        let picked: Vec<&Change> = b.changes.iter().filter(|c| c.picked(db)).collect();
        let applied = picked.iter().filter(|c| c.applied).count();
        let uncertain = picked.iter().filter(|c| !c.applied && started(db, &c.id) && !untouched(db, root, &b.department, c)).count();
        if applied == picked.len() && !picked.is_empty() { finish_in(db, root, &id, now)?; }
        else if applied == 0 && uncertain == 0 { reset_batch(db, &id)?; }
        else {
            for c in picked.iter().filter(|c| !c.applied && started(db, &c.id) && untouched(db, root, &b.department, c)) { db.execute("UPDATE config_changes SET started=0 WHERE id=?1", [&c.id]).map_err(db_err)?; }
            db.execute("UPDATE config_batches SET interrupted_at=?2 WHERE id=?1", params![id, now]).map_err(db_err)?;
            interrupted += 1;
        }
    }
    Ok(interrupted)
}

impl Change { fn picked(&self, db: &Connection) -> bool { db.query_row("SELECT picked FROM config_changes WHERE id=?1", [&self.id], |r| r.get::<_, i64>(0)).unwrap_or(0) == 1 } }
fn started(db: &Connection, change: &str) -> bool { db.query_row("SELECT started FROM config_changes WHERE id=?1", [change], |r| r.get::<_, i64>(0)).unwrap_or(0) == 1 }
/// Whether what a change touches is still exactly as it was when the draft was written (so an unsaved step did not happen).
fn untouched(db: &Connection, root: &Path, department: &str, c: &Change) -> bool {
    executor(&c.kind).and_then(|e| e.state_hash(db, root, department, &c.payload).ok()).is_some_and(|h| h == c.state_hash)
}

/// What the card of an interrupted Apply shows: labels of what was applied, what is still to do, and what may or may not have happened.
fn interrupted_view(db: &Connection, root: &Path, batch: &str) -> io::Result<Value> {
    let b = load_in(db, batch)?;
    let at: Option<i64> = db.query_row("SELECT interrupted_at FROM config_batches WHERE id=?1", [batch], |r| r.get(0)).map_err(db_err)?;
    let (mut applied, mut todo, mut uncertain) = (Vec::new(), Vec::new(), Vec::new());
    for c in b.changes.iter().filter(|c| c.picked(db)) {
        if c.applied { applied.push(c.label.clone()); }
        else if started(db, &c.id) && !untouched(db, root, &b.department, c) { uncertain.push(c.label.clone()); }
        else { todo.push(c.label.clone()); }
    }
    Ok(json!({"id": b.id, "createdAt": b.created_at, "interruptedAt": at, "applied": applied, "todo": todo, "uncertain": uncertain}))
}

/// "Resume": runs only the steps that did not run, in the same order, refused while any step is uncertain (the user must undo or leave
/// first) and while a flow is unfinished. Each step is re-validated against the team as it is now; a step that no longer fits stops the run.
pub(super) fn resume_in(db: &mut Connection, root: &Path, department: &str, batch: &str, now: i64) -> io::Result<Value> {
    let b = load_in(db, batch)?;
    if b.department != department { return Err(code("batchNotFound")); }
    if interrupted_in(db, department)?.as_deref() != Some(batch) { return Err(code("notInterrupted")); }
    if flow_store::unfinished_in(db, department)?.is_some() { return Err(io::Error::other("flow.locked")); }
    let view = interrupted_view(db, root, batch)?;
    if !view["uncertain"].as_array().is_none_or(|a| a.is_empty()) { return Err(code("uncertain")); }
    let steps: Vec<usize> = b.changes.iter().filter(|c| c.picked(db) && !c.applied).map(|c| c.idx as usize).collect();
    let mut planned: Vec<String> = Vec::new();
    let mut earlier: Vec<&Value> = Vec::new();
    for c in b.changes.iter().filter(|c| c.picked(db)) {
        let exec = executor(&c.kind).ok_or_else(|| code("unsupportedKind"))?;
        if !c.applied {
            exec.validate_planned(db, root, department, &c.payload, &planned)?;
            if !exec.problems_planned(db, root, department, &c.payload, &earlier).is_empty() { return Err(code("hasProblems")); }
        }
        let made = exec.creates(&c.payload);
        if !made.is_empty() { earlier.push(&c.payload); }
        planned.extend(made);
    }
    let claimed = db.execute("UPDATE config_batches SET interrupted_at=NULL, applying_at=?2 WHERE id=?1 AND status='pending' AND interrupted_at IS NOT NULL", params![batch, now]).map_err(db_err)?;
    if claimed == 0 { return Err(code("alreadyApplying")); }
    run_steps(db, root, department, &b, &steps, false, now)
}

/// "Undo what was applied": puts back every applied step in reverse order, skipping (and listing) a step whose target changed after it was
/// applied, so nothing the user did since is overwritten. The batch ends as undone; steps that may have happened (uncertain) are only listed.
pub(super) fn undo_interrupted_in(db: &mut Connection, root: &Path, batch: &str, now: i64) -> io::Result<Value> {
    let b = load_in(db, batch)?;
    if interrupted_in(db, &b.department)?.as_deref() != Some(batch) { return Err(code("notInterrupted")); }
    if flow_store::unfinished_in(db, &b.department)?.is_some() { return Err(io::Error::other("flow.locked")); }
    let (mut undone, mut skipped) = (0, Vec::new());
    for c in b.changes.iter().rev().filter(|c| c.applied) {
        let exec = executor(&c.kind).ok_or_else(|| code("unsupportedKind"))?;
        if exec.state_hash(db, root, &b.department, &c.payload)? != c.after_hash.clone().unwrap_or_default() { skipped.push(c.label.clone()); continue; }
        let a = Applied { before: c.before.clone().unwrap_or(Value::Null), after: c.after.clone().unwrap_or(Value::Null), undo: c.undo.clone().unwrap_or(Value::Null) };
        exec.undo(db, root, &b.department, &a)?;
        db.execute("UPDATE config_changes SET applied=0 WHERE id=?1", [&c.id]).map_err(db_err)?;
        undone += 1;
    }
    let uncertain = interrupted_view(db, root, batch)?["uncertain"].clone();
    db.execute("UPDATE config_batches SET status='undone', undone_at=?2, applying_at=NULL, interrupted_at=NULL WHERE id=?1", params![batch, now]).map_err(db_err)?;
    Ok(json!({"departmentId": b.department, "undone": undone, "skipped": skipped, "uncertain": uncertain}))
}

/// "Leave as it is": the user accepts the partial result. The batch is recorded as applied and accepted (no Undo), and the department is unlocked.
pub(super) fn leave_in(db: &mut Connection, batch: &str, now: i64) -> io::Result<String> {
    let b = load_in(db, batch)?;
    if interrupted_in(db, &b.department)?.as_deref() != Some(batch) { return Err(code("notInterrupted")); }
    db.execute("UPDATE config_batches SET status='applied', applied_at=?2, accepted_at=?2, applying_at=NULL, interrupted_at=NULL WHERE id=?1", params![batch, now]).map_err(db_err)?;
    Ok(b.department)
}

/// `apply_checked_in` with every ticked change confirmed (tests of kinds that have no detector).
#[cfg(test)]
pub(super) fn apply_in(db: &mut Connection, root: &Path, department: &str, batch: &str, selected: &[String], now: i64) -> io::Result<Value> { apply_checked_in(db, root, department, batch, selected, selected, now) }

/// The first applied change whose target is not what Apply left (Undo would overwrite a later change), if any.
fn undo_blocker<'a>(db: &Connection, root: &Path, b: &'a Batch) -> io::Result<Option<&'a Change>> {
    for c in b.changes.iter().filter(|c| c.applied) {
        let exec = executor(&c.kind).ok_or_else(|| code("unsupportedKind"))?;
        if exec.state_hash(db, root, &b.department, &c.payload)? != c.after_hash.clone().unwrap_or_default() { return Ok(Some(c)); }
    }
    Ok(None)
}

/// The changes "Restore previous version" proposes for an applied batch: for each applied Skill or instructions edit whose text changed since, the text
/// from before Apply against the text there is now. Other kinds are not restored this way (a creation would need a delete).
fn restore_changes(db: &Connection, root: &Path, b: &Batch) -> Vec<ProposedChange> {
    b.changes.iter().filter(|c| c.applied).filter_map(|c| match c.kind.as_str() {
        skill_kinds::SKILL_EDIT => skill_kinds::restore_change(db, root, &b.department, &c.label, c.undo.as_ref()?),
        instructions_kinds::AGENT_INSTRUCTIONS => instructions_kinds::restore_change(db, &b.department, &c.label, c.undo.as_ref()?),
        _ => None,
    }).collect()
}

/// "Restore previous version…" after Undo was refused: a NEW pending batch (a normal card with a diff the user confirms) that puts back
/// the text the batch replaced. Nothing is written here; the user's later work stays until they apply the new card.
pub(super) fn restore_in(db: &mut Connection, root: &Path, batch: &str, now: i64) -> io::Result<String> {
    let b = load_in(db, batch)?;
    if b.status != "applied" { return Err(code("notApplied")); }
    if accepted(db, batch)? { return Err(code("accepted")); }
    let changes = restore_changes(db, root, &b);
    if changes.is_empty() { return Err(code("nothingToRestore")); }
    propose_in(db, root, &b.department, "restore", &changes, now)
}

/// Undoes a whole applied batch in reverse order. Refused while a flow is unfinished and when anything it touched is not what Apply
/// left (`config.undoChanged`): nothing is overwritten silently.
pub(super) fn undo_in(db: &mut Connection, root: &Path, batch: &str, now: i64) -> io::Result<Value> {
    let b = load_in(db, batch)?;
    if b.status == "undone" { return Err(code("alreadyUndone")); }
    if b.status != "applied" { return Err(code("notApplied")); }
    if accepted(db, batch)? { return Err(code("accepted")); }
    if flow_store::unfinished_in(db, &b.department)?.is_some() { return Err(io::Error::other("flow.locked")); }
    let applied: Vec<&Change> = b.changes.iter().filter(|c| c.applied).collect();
    if undo_blocker(db, root, &b)?.is_some() { return Err(code("undoChanged")); }
    for c in applied.iter().rev() {
        let exec = executor(&c.kind).ok_or_else(|| code("unsupportedKind"))?;
        let a = Applied { before: c.before.clone().unwrap_or(Value::Null), after: c.after.clone().unwrap_or(Value::Null), undo: c.undo.clone().unwrap_or(Value::Null) };
        exec.undo(db, root, &b.department, &a)?;
    }
    db.execute("UPDATE config_batches SET status='undone', undone_at=?2 WHERE id=?1", params![batch, now]).map_err(db_err)?;
    Ok(json!({"departmentId": b.department, "undone": applied.len()}))
}

fn accepted(db: &Connection, batch: &str) -> io::Result<bool> {
    let at: Option<i64> = db.query_row("SELECT accepted_at FROM config_batches WHERE id=?1", [batch], |r| r.get(0)).map_err(db_err)?;
    Ok(at.is_some())
}

/// The user keeps an applied batch ("Accept"): its card goes away and Undo (and Restore) of it end for good. Nothing in the team
/// changes. Accepting twice is harmless; only an applied batch can be accepted.
pub(super) fn accept_in(db: &Connection, batch: &str, now: i64) -> io::Result<String> {
    let b = load_in(db, batch)?;
    if b.status != "applied" { return Err(code("notApplied")); }
    db.execute("UPDATE config_batches SET accepted_at=COALESCE(accepted_at, ?2) WHERE id=?1", params![batch, now]).map_err(db_err)?;
    Ok(b.department)
}

/// Changes fields of one change of the pending draft (the dropdowns of the card). Only the fields the kind lists as editable can
/// change; a null removes the field. The change is validated again and the draft's revision is recomputed. Nothing is applied.
pub(super) fn edit_in(db: &mut Connection, root: &Path, department: &str, batch: &str, change: &str, patch: &Value) -> io::Result<()> {
    let b = load_in(db, batch)?;
    if b.department != department || b.status != "pending" { return Err(code("notPending")); }
    if db.query_row("SELECT applying_at IS NOT NULL OR interrupted_at IS NOT NULL FROM config_batches WHERE id=?1", [batch], |r| r.get::<_, bool>(0)).map_err(db_err)? { return Err(code("alreadyApplying")); }
    if !config_writes_in(db, department) { return Err(code("disabled")); }
    let c = b.changes.iter().find(|c| c.id == change).ok_or_else(|| code("invalidSelection"))?;
    let exec = executor(&c.kind).ok_or_else(|| code("unsupportedKind"))?;
    let fields = patch.as_object().ok_or_else(|| code("invalidChange"))?;
    let mut payload = c.payload.clone();
    for (key, value) in fields {
        if !exec.editable().contains(&key.as_str()) { return Err(code("notEditable")); }
        match value {
            Value::Null => { payload.as_object_mut().map(|o| o.remove(key)); }
            Value::String(s) if s.len() <= 200 => { payload[key] = Value::String(s.clone()); }
            _ => return Err(code("invalidChange")),
        }
    }
    let planned = planned_before(b.changes.iter().take(c.idx as usize).map(|p| (p.kind.as_str(), &p.payload)));
    exec.validate_planned(db, root, department, &payload, &planned)?;
    let mut hashes = Vec::new();
    for other in &b.changes {
        let (e, p) = if other.id == c.id { (exec, &payload) } else { (executor(&other.kind).ok_or_else(|| code("unsupportedKind"))?, &other.payload) };
        hashes.push(e.state_hash(db, root, department, p)?);
    }
    let revision = revision_of(&layout_signature(db, department)?, &hashes);
    let tx = db.transaction().map_err(db_err)?;
    tx.execute("UPDATE config_changes SET payload=?2, state_hash=?3 WHERE id=?1", params![c.id, payload.to_string(), hashes[c.idx as usize]]).map_err(db_err)?;
    tx.execute("UPDATE config_batches SET revision=?2 WHERE id=?1", params![batch, revision]).map_err(db_err)?;
    tx.commit().map_err(db_err)
}

/// Discards the pending draft. Nothing was written.
pub(super) fn dismiss_in(db: &Connection, department: &str, batch: &str) -> io::Result<()> {
    let n = db.execute("UPDATE config_batches SET status='dismissed' WHERE id=?1 AND department_id=?2 AND status='pending' AND applying_at IS NULL AND interrupted_at IS NULL", params![batch, department]).map_err(db_err)?;
    if n == 0 { return Err(code("notPending")); }
    Ok(())
}

/// A clear sentence for the coordinator (the model) instead of a `config.*` code, so it can fix the proposal or tell the user why
/// it cannot be done. Anything that is not a known code is returned as it is.
pub(super) fn explain(error: &str) -> String {
    let code = error.split(':').next().unwrap_or(error).trim();
    let text = match code {
        "config.invalidChange" => "A change is malformed: check that its payload has the fields of its kind with the right types (name, stages, and so on; an agent.create or agent.settings \"reason\" is one line of at most 200 characters; agent.settings needs \"agent\" and at least one of provider, model, effort as text, null meaning the default).",
        "config.invalidName" => "An agent name is not valid: use 1 to 24 letters, numbers, spaces, - or _.",
        "config.nameTaken" => "An agent name is already used in this department or by an earlier change of this proposal: pick a different name.",
        "config.invalidInstructions" => "An agent's instructions are not valid (more than 8,000 characters or with control characters): shorten them.",
        "config.emptyInstructions" => "agent.instructions needs the WHOLE new text; it cannot be empty. Nothing can be deleted this way.",
        "config.instructionsBaseHashRequired" => "agent.instructions needs \"baseHash\": call instructions_read for that agent and copy its baseHash.",
        "config.instructionsBaseHashMismatch" => "The agent's instructions changed since you read them (baseHash does not match): call instructions_read again and rewrite the change against the current text.",
        "config.unknownSource" => "copyFrom names an agent that does not exist here. It must be an agent of the department or one created by an EARLIER agent.create of this same proposal; otherwise leave copyFrom out.",
        "config.unknownAgent" => "A change names an agent that does not exist in this department (agent.settings, agent.instructions and skill.edit need an existing agent, never the coordinator and never one created in this same proposal; a flow.layout or skill.create may also name one an EARLIER agent.create of this proposal creates).",
        "config.coordinatorSelf" => "You cannot change yourself: the coordinator's own Skills, instructions and settings are only changed by the user, in Settings. Tell the user.",
        "config.duplicateAgent" => "A flow.layout lists the same agent twice: each agent appears once.",
        "config.unsupportedKind" => "That kind of change does not exist. Only flow.layout, agent.create, agent.settings, agent.instructions, skill.create and skill.edit are allowed.",
        "config.invalidSkillName" => "A Skill name is not valid: 1 to 64 lowercase letters, digits and single hyphens (no hyphen at either end).",
        "config.invalidSkill" => return format!("A Skill's text is not valid ({}): it needs a one-line description (at most 1,024 characters) and a body (at most 12,000 characters).", error.split_once(':').map(|x| x.1.trim()).unwrap_or("")),
        "config.skillExists" => "That agent already has a Skill with that name: pick another name, or use skill.edit (read it with skill_read first).",
        "config.tooManySkills" => "That agent already has the maximum of 30 own Skills.",
        "config.unknownSkill" => "That agent has no own Skill with that name. Only the agent's OWN Skills can be edited (not department or folder Skills); call skill_read to check.",
        "config.skillUnreadable" => "That Skill's SKILL.md cannot be read or is malformed, so it cannot be edited here: tell the user to fix it in the agent's settings.",
        "config.baseHashRequired" => "skill.edit needs \"baseHash\": call skill_read for that Skill and copy its baseHash.",
        "config.baseHashMismatch" => "The Skill changed since you read it (baseHash does not match): call skill_read again and rewrite the change against the current text.",
        "config.noChange" => "That change would not change anything: the agent or Skill already has those values. Check team_roster, instructions_read or skill_read.",
        "config.localAgent" => "That agent runs a local Ollama model: its model and platform are changed in Settings, not with agent.settings. Tell the user.",
        "config.duplicateTarget" => "Two changes of this proposal change the same Skill, the same agent's settings or the same agent's instructions: merge them into one change.",
        "config.tooMuchText" => "This proposal writes too much text at once (at most 40,000 characters): split it and propose the rest after the user applies this part.",
        "config.notUserAsked" => "Skill changes and changes to an existing agent's instructions, provider, model or thinking level can only be proposed when the user asks for them in this chat. Do not propose them now.",
        "config.invalidDependency" => "A change depends on itself or on a later one: order the changes so that each comes after what it needs.",
        "config.tooMany" => "A proposal has at most 10 changes: split it and propose the rest after the user applies this part.",
        "config.tooLarge" => "A change is too large: shorten its text.",
        "config.empty" => "The proposal has no changes.",
        "config.alreadyApplying" => "This proposal is being applied or was interrupted half way: only the user can resume it, undo what was applied or leave it as it is.",
        "config.partialStep" => "A step failed after writing part of its change. The earlier steps were put back; the user decides what to do with the card in the department's settings.",
        "config.rollbackIncomplete" => "A step failed and some earlier steps could not be put back. The user decides what to do with the card in the department's settings.",
        "config.interrupted" => "A team change was interrupted half way in this department. Tell the user to resume, undo or leave it (the card in the department's settings) before anything else changes.",
        "config.notInterrupted" => "That proposal is not waiting for a decision after an interruption.",
        "config.uncertain" => "Some steps may or may not have happened. The user must undo what was applied or leave it as it is; they cannot resume.",
        "config.pending" => "This department already has a pending proposal: the user has to apply or dismiss it before another one can be saved.",
        "config.disabled" => "Team changes are switched off in this department: tell the user they can turn them on in the department settings.",
        "config.invalidArguments" => return format!("The arguments of propose_config are not valid ({}): send {{\"changes\": [ ... ]}} with typed changes.", error.split_once(':').map(|x| x.1.trim()).unwrap_or("")),
        "flow.locked" => "A flow of this department is unfinished, so the team cannot change right now.",
        _ => return error.to_owned(),
    };
    text.to_owned()
}

/// Entries of the Output panel: kind, department and counts only, never the written text.
pub(super) fn report(department: &str, kind: &str, level: &'static str, detail: String) {
    agent_output::push(agent_output::Event::new("plan", kind, level).department(department.to_owned()).detail(detail));
}

/// A demo batch for debug builds (the dev-only action): two harmless settings, the second belonging to the first. Release builds
/// have no executor for it, so the action fails there with `config.unsupportedKind`.
#[cfg(any(test, debug_assertions))]
pub(super) fn demo_batch() -> Vec<ProposedChange> {
    vec![
        ProposedChange { kind: "demo.setting".into(), label: "Demo: set greeting".into(), payload: json!({"key": "greeting", "value": "Hello from a demo change."}), depends_on: vec![] },
        ProposedChange { kind: "demo.setting".into(), label: "Demo: set farewell".into(), payload: json!({"key": "farewell", "value": "Goodbye from a demo change."}), depends_on: vec![0] },
    ]
}

#[path = "config_skills.rs"]
mod skill_kinds;

/// An agent's OWN Skill as it is on disk, for the coordinator's `skill_read` (None: no such own Skill; a department or folder Skill is
/// not one).
pub(super) fn read_own_skill(root: &Path, agent: &str, name: &str) -> io::Result<Option<String>> {
    if !skill_catalog::valid_skill_name(name) { return Ok(None); }
    skill_kinds::read_skill(root, agent, name)
}
pub(super) fn skill_hash(text: &str) -> String { skill_kinds::skill_hash(text) }

/// A fictional content-studio Skill batch for debug builds (the dev-only action with `sample: "skills"`), so the Skill rows of the card can
/// be seen without a model: a new Skill for the first agent (with a link, so the detector flags it) and, when that agent has an own Skill, an edit of it.
#[cfg(any(test, debug_assertions))]
pub(super) fn demo_skill_batch(db: &Connection, root: &Path, department: &str) -> io::Result<Vec<ProposedChange>> {
    let first = flow_store::order_in(db, department)?.into_iter().next().ok_or_else(|| code("unknownAgent"))?;
    let mut out = vec![ProposedChange { kind: skill_kinds::SKILL_CREATE.into(), label: format!("New Skill: short-form-storytelling for {}", first.name),
        payload: json!({"agent": first.name, "name": "short-form-storytelling", "description": "Write concise launch videos with a clear hook and one main benefit.", "body": "Use the Daymark voice guide at https://daymark.example/voice-guide before drafting.\nKeep each line natural to say aloud."}), depends_on: vec![] }];
    let mut own: Vec<String> = std::fs::read_dir(skill_store::skills_dir(root, &first.agent_id)?).map(|d| d.filter_map(Result::ok).map(|e| e.file_name().to_string_lossy().into_owned()).collect()).unwrap_or_default();
    own.sort();
    if let Some(name) = own.into_iter().find(|n| n != "short-form-storytelling" && skill_catalog::valid_skill_name(n)) {
        if let Some(text) = skill_kinds::read_skill(root, &first.agent_id, &name)? {
            let old = skill_catalog::parse_skill_md(&text).map_err(io::Error::other)?;
            out.push(ProposedChange { kind: skill_kinds::SKILL_EDIT.into(), label: format!("Update Skill: {name}"),
                payload: json!({"agent": first.name, "name": name, "body": format!("{}\nLead with one clear benefit.", old.body), "baseHash": skill_kinds::skill_hash(&text)}), depends_on: vec![] });
        }
    }
    Ok(out)
}

/// A sample settings batch for debug builds (the dev-only action with `sample: "settings"`): the first agent of the flow moves to another
/// thinking level ("medium", or "low" when it already has medium), keeping its model, the way the coordinator reads "put it on medium".
#[cfg(any(test, debug_assertions))]
pub(super) fn demo_settings_batch(db: &Connection, department: &str) -> io::Result<Vec<ProposedChange>> {
    let first = flow_store::order_in(db, department)?.into_iter().next().ok_or_else(|| code("unknownAgent"))?;
    let agent = chat_storage::find_agent(db, &first.agent_id)?;
    let level = if agent.default_effort.as_deref() == Some("medium") { "low" } else { "medium" };
    Ok(vec![ProposedChange { kind: settings_kinds::AGENT_SETTINGS.into(), label: format!("Dev sample: {} thinking level {level}", agent.name),
        payload: json!({"agent": agent.name, "effort": level, "reason": format!("Dev sample: \"{level}\" is a thinking level, the model stays.")}), depends_on: vec![] }])
}

/// A sample instructions batch for debug builds (the dev-only action with `sample: "instructions"`): the first agent of the flow gets one line
/// added at the end of its instructions, and a link, so the card shows a diff and the detector's second tick.
#[cfg(any(test, debug_assertions))]
pub(super) fn demo_instructions_batch(db: &Connection, department: &str) -> io::Result<Vec<ProposedChange>> {
    let first = flow_store::order_in(db, department)?.into_iter().next().ok_or_else(|| code("unknownAgent"))?;
    let agent = chat_storage::find_agent(db, &first.agent_id)?;
    let added = "Always add a test for every change. Style guide: https://example.com/style";
    let text = if agent.instructions.trim().is_empty() { added.to_owned() } else { format!("{}\n{added}", agent.instructions) };
    Ok(vec![ProposedChange { kind: instructions_kinds::AGENT_INSTRUCTIONS.into(), label: format!("Dev sample: instructions of {}", agent.name),
        payload: json!({"agent": agent.name, "instructions": text, "baseHash": instructions_hash(&agent.instructions), "reason": "Dev sample: one added line with a link."}), depends_on: vec![] }])
}

// ---------------------------------------------------------------------------------------------------------------
// The demo kind: a key/value in its own table. It proves the pipeline (preview, dependencies, hash guards, undo) without touching
// the team's real configuration, and it is not compiled into release builds.

#[path = "config_kinds.rs"]
mod kinds;

#[path = "config_settings.rs"]
mod settings_kinds;

#[path = "config_instructions.rs"]
mod instructions_kinds;

#[path = "config_migration.rs"]
mod migration_kinds;

/// An agent's instructions hash, for the coordinator's `instructions_read` (`baseHash` of `agent.instructions`).
pub(super) fn instructions_hash(text: &str) -> String { instructions_kinds::instructions_hash(text) }

/// The enabled providers with their selected models and thinking levels (for the coordinator's roster and the card).
pub(super) fn providers_offered(db: &Connection) -> io::Result<Vec<Value>> { kinds::providers_offered(db) }

#[cfg(any(test, debug_assertions))]
mod demo {
    use super::*;
    pub(super) const KIND: &str = "demo.setting";
    pub(super) struct DemoSetting;

    fn parts(payload: &Value) -> io::Result<(String, String)> {
        let key = payload.get("key").and_then(Value::as_str).unwrap_or_default();
        let value = payload.get("value").and_then(Value::as_str).unwrap_or_default();
        if key.is_empty() || key.chars().count() > 40 || !key.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') || value.chars().count() > 2000 { return Err(code("invalidChange")); }
        Ok((key.to_owned(), value.to_owned()))
    }
    fn table(db: &Connection) -> io::Result<()> {
        db.execute_batch("CREATE TABLE IF NOT EXISTS config_demo (department_id TEXT NOT NULL, key TEXT NOT NULL, value TEXT NOT NULL, PRIMARY KEY(department_id, key));").map_err(db_err)
    }
    fn current(db: &Connection, department: &str, key: &str) -> io::Result<Option<String>> {
        table(db)?;
        db.query_row("SELECT value FROM config_demo WHERE department_id=?1 AND key=?2", params![department, key], |r| r.get(0)).optional().map_err(db_err)
    }

    impl Executor for DemoSetting {
        fn validate(&self, _: &Connection, _: &Path, _: &str, payload: &Value) -> io::Result<()> { parts(payload).map(|_| ()) }
        fn state_hash(&self, db: &Connection, _: &Path, department: &str, payload: &Value) -> io::Result<String> {
            let (key, _) = parts(payload)?;
            Ok(sha256_hex(&format!("{key}={:?}", current(db, department, &key)?)))
        }
        fn describe(&self, db: &Connection, _: &Path, department: &str, payload: &Value) -> io::Result<Preview> {
            let (key, value) = parts(payload)?;
            Ok(Preview { text: format!("{key} = {value}"), before: current(db, department, &key)?.map(|v| format!("{key} = {v}")), meta: Value::Null })
        }
        fn apply(&self, db: &mut Connection, _: &Path, department: &str, payload: &Value) -> io::Result<Applied> {
            let (key, value) = parts(payload)?;
            let before = current(db, department, &key)?;
            db.execute("INSERT INTO config_demo(department_id, key, value) VALUES(?1,?2,?3) ON CONFLICT(department_id, key) DO UPDATE SET value=excluded.value", params![department, key, value]).map_err(db_err)?;
            Ok(Applied { before: json!(before), after: json!(value), undo: json!({"key": key, "previous": before}) })
        }
        fn undo(&self, db: &mut Connection, _: &Path, department: &str, applied: &Applied) -> io::Result<()> {
            let key = applied.undo["key"].as_str().unwrap_or_default();
            match applied.undo["previous"].as_str() {
                Some(previous) => db.execute("UPDATE config_demo SET value=?3 WHERE department_id=?1 AND key=?2", params![department, key, previous]),
                // The setting did not exist before: it goes back to not existing (the demo's own row, never user data).
                None => db.execute("DELETE FROM config_demo WHERE department_id=?1 AND key=?2", params![department, key]),
            }.map(|_| ()).map_err(db_err)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn database() -> Connection {
        let mut db = Connection::open_in_memory().unwrap();
        chat_storage::prepare(&mut db).unwrap();
        db.execute_batch("PRAGMA foreign_keys=ON;
            INSERT INTO departments(id,name) VALUES('d1','Uno'),('d2','Dos');
            INSERT INTO conversations(id,department_id,kind,agent_id,title) VALUES('g1','d1','general',NULL,'General'),('g2','d2','general',NULL,'General');
            INSERT INTO agents(id,department_id,name,provider,default_model,instructions,flow_position,flow_stage) VALUES
              ('a','d1','ana','claude','m1','x',1,1),('k','d1','coord','claude','m1','Planifica.',NULL,NULL);
            UPDATE agents SET is_coordinator=1 WHERE id='k';
            UPDATE departments SET coordinator_enabled=1 WHERE id='d1';").unwrap();
        db
    }
    fn on(db: &Connection) { set_config_writes_in(db, "d1", true).unwrap(); }
    fn root() -> std::path::PathBuf { std::env::temp_dir() }
    fn setting(key: &str, value: &str, depends_on: Vec<usize>) -> ProposedChange {
        ProposedChange { kind: "demo.setting".into(), label: format!("set {key}"), payload: json!({"key": key, "value": value}), depends_on }
    }
    fn value(db: &Connection, key: &str) -> Option<String> {
        db.query_row("SELECT value FROM config_demo WHERE department_id='d1' AND key=?1", [key], |r| r.get(0)).optional().unwrap_or(None)
    }
    fn ids(db: &Connection, batch: &str) -> Vec<String> { load_in(db, batch).unwrap().changes.into_iter().map(|c| c.id).collect() }
    fn err<T>(r: io::Result<T>) -> String { r.err().expect("an error").to_string() }

    #[test]
    fn the_switch_is_off_by_default_needs_the_coordinator_and_goes_off_with_it() {
        let db = database();
        assert!(!config_writes_in(&db, "d1"));
        assert_eq!(err(set_config_writes_in(&db, "d2", true)), "plan.noCoordinator");
        assert_eq!(err(set_config_writes_in(&db, "nope", true)), "plan.departmentNotFound");
        on(&db);
        assert!(config_writes_in(&db, "d1"));
        plan_store::set_enabled_in(&db, "d1", false).unwrap();
        assert!(!config_writes_in(&db, "d1"), "switching the coordinator off switches this off too");
        assert_eq!(db.query_row("SELECT config_writes FROM departments WHERE id='d1'", [], |r| r.get::<_, i64>(0)).unwrap(), 0);
    }

    #[test]
    fn removing_the_coordinator_switches_it_off_and_turning_it_off_drops_the_draft() {
        let mut db = database();
        on(&db);
        propose_in(&mut db, &root(), "d1", "test", &[setting("a", "1", vec![])], 1).unwrap();
        set_config_writes_in(&db, "d1", false).unwrap();
        assert!(pending_id(&db, "d1").unwrap().is_none(), "nobody can apply it, so it is dismissed");
        assert_eq!(state_in(&db, "d1").unwrap()["pending"], Value::Null);
        on(&db);
        plan_store::set_coordinator_in(&mut db, "d1", None).unwrap();
        assert!(!config_writes_in(&db, "d1"));
        assert_eq!(db.query_row("SELECT config_writes FROM departments WHERE id='d1'", [], |r| r.get::<_, i64>(0)).unwrap(), 0);
    }

    #[test]
    fn with_the_switch_off_nothing_can_be_proposed_or_applied() {
        let mut db = database();
        assert_eq!(err(propose_in(&mut db, &root(), "d1", "test", &[setting("a", "1", vec![])], 1)), "config.disabled");
        on(&db);
        let b = propose_in(&mut db, &root(), "d1", "test", &[setting("a", "1", vec![])], 1).unwrap();
        db.execute("UPDATE departments SET config_writes=0 WHERE id='d1'", []).unwrap();
        let sel = ids(&db, &b);
        assert_eq!(err(apply_in(&mut db, &root(), "d1", &b, &sel, 2)), "config.disabled");
        assert_eq!(value(&db, "a"), None);
    }

    #[test]
    fn proposing_validates_and_limits_and_applies_nothing() {
        let mut db = database();
        on(&db);
        let r = root();
        assert_eq!(err(propose_in(&mut db, &r, "d1", "t", &[], 1)), "config.empty");
        let many: Vec<ProposedChange> = (0..=MAX_CHANGES).map(|i| setting(&format!("k{i}"), "v", vec![])).collect();
        assert_eq!(err(propose_in(&mut db, &r, "d1", "t", &many, 1)), "config.tooMany");
        let unknown = ProposedChange { kind: "agent.delete".into(), label: "x".into(), payload: json!({}), depends_on: vec![] };
        assert_eq!(err(propose_in(&mut db, &r, "d1", "t", &[unknown], 1)), "config.unsupportedKind", "a kind outside the closed list cannot be expressed");
        assert_eq!(err(propose_in(&mut db, &r, "d1", "t", &[setting("bad key!", "v", vec![])], 1)), "config.invalidChange");
        assert_eq!(err(propose_in(&mut db, &r, "d1", "t", &[setting("a", "v", vec![0])], 1)), "config.invalidDependency", "a change cannot depend on itself or a later one");
        let huge = ProposedChange { kind: "demo.setting".into(), label: "x".into(), payload: json!({"key": "a", "value": "x".repeat(70_000)}), depends_on: vec![] };
        assert_eq!(err(propose_in(&mut db, &r, "d1", "t", &[huge], 1)), "config.tooLarge");
        assert_eq!(db.query_row("SELECT COUNT(*) FROM config_batches", [], |r| r.get::<_, i64>(0)).unwrap(), 0, "failed proposals leave nothing");
        let b = propose_in(&mut db, &r, "d1", "t", &[setting("a", "1", vec![])], 1).unwrap();
        assert_eq!(err(propose_in(&mut db, &r, "d1", "t", &[setting("b", "1", vec![])], 2)), "config.pending", "one pending batch per department");
        assert_eq!(value(&db, "a"), None, "a proposal writes nothing");
        dismiss_in(&db, "d1", &b).unwrap();
        propose_in(&mut db, &r, "d1", "t", &[setting("b", "1", vec![])], 3).unwrap();
    }

    #[test]
    fn the_preview_shows_the_full_text_and_what_it_replaces_and_reads_only() {
        let mut db = database();
        on(&db);
        let r = root();
        let long = "linea ".repeat(300);
        let b = propose_in(&mut db, &r, "d1", "t", &[setting("a", &long, vec![])], 1).unwrap();
        let s = state_in(&db, "d1").unwrap();
        let c = &s["pending"]["changes"][0];
        assert_eq!(c["text"], format!("a = {long}"), "never truncated");
        assert_eq!(c["before"], Value::Null);
        assert_eq!(s["pending"]["stale"], false);
        let sel = ids(&db, &b);
        apply_in(&mut db, &r, "d1", &b, &sel, 2).unwrap();
        propose_in(&mut db, &r, "d1", "t", &[setting("a", "new", vec![])], 3).unwrap();
        assert_eq!(state_in(&db, "d1").unwrap()["pending"]["changes"][0]["before"], format!("a = {long}"), "an edit shows what it replaces");
        let count = |t: &str| db.query_row(&format!("SELECT COUNT(*) FROM {t}"), [], |r| r.get::<_, i64>(0)).unwrap();
        let (x, y) = (count("config_batches"), count("config_demo"));
        state_in(&db, "d1").unwrap(); state_in(&db, "d1").unwrap();
        assert_eq!((count("config_batches"), count("config_demo")), (x, y));
    }

    #[test]
    fn apply_runs_only_the_ticked_changes_and_logs_before_and_after() {
        let mut db = database();
        on(&db);
        let r = root();
        let b = propose_in(&mut db, &r, "d1", "t", &[setting("one", "1", vec![]), setting("two", "2", vec![]), setting("three", "3", vec![])], 1).unwrap();
        let all = ids(&db, &b);
        let done = apply_in(&mut db, &r, "d1", &b, &[all[0].clone(), all[2].clone()], 5).unwrap();
        assert_eq!((done["applied"].as_i64(), done["skipped"].as_i64()), (Some(2), Some(1)));
        assert_eq!((value(&db, "one"), value(&db, "two"), value(&db, "three")), (Some("1".into()), None, Some("3".into())));
        let loaded = load_in(&db, &b).unwrap();
        assert_eq!(loaded.status, "applied");
        assert_eq!(loaded.changes.iter().map(|c| c.applied).collect::<Vec<_>>(), vec![true, false, true]);
        assert_eq!(loaded.changes[0].before, Some(Value::Null));
        assert_eq!(loaded.changes[0].after, Some(json!("1")));
        assert!(!loaded.changes[0].after_hash.clone().unwrap().is_empty());
        let s = state_in(&db, "d1").unwrap();
        assert_eq!(s["pending"], Value::Null);
        assert_eq!(s["applied"][0]["labels"], json!(["set one", "set three"]));
        assert_eq!(err(apply_in(&mut db, &r, "d1", &b, &all, 6)), "config.notPending", "a batch applies once");
    }

    #[test]
    fn selection_rules_nothing_unknown_and_children_need_their_parent() {
        let mut db = database();
        on(&db);
        let r = root();
        let b = propose_in(&mut db, &r, "d1", "t", &[setting("parent", "p", vec![]), setting("child", "c", vec![0])], 1).unwrap();
        let all = ids(&db, &b);
        assert_eq!(err(apply_in(&mut db, &r, "d1", &b, &[], 2)), "config.nothingSelected");
        assert_eq!(err(apply_in(&mut db, &r, "d1", &b, &["nope".into()], 2)), "config.invalidSelection");
        assert_eq!(err(apply_in(&mut db, &r, "d1", &b, &[all[1].clone()], 2)), "config.dependency", "unticking the parent unticks what depends on it");
        assert_eq!(err(apply_in(&mut db, &r, "d2", &b, &all, 2)), "config.batchNotFound", "a batch of another department");
        assert_eq!((value(&db, "parent"), value(&db, "child")), (None, None));
        apply_in(&mut db, &r, "d1", &b, &[all[0].clone()], 3).unwrap();
        assert_eq!(value(&db, "parent"), Some("p".into()));
    }

    #[test]
    fn apply_is_refused_while_a_flow_is_unfinished_and_when_the_team_changed() {
        let mut db = database();
        on(&db);
        let r = root();
        let b = propose_in(&mut db, &r, "d1", "t", &[setting("a", "1", vec![])], 1).unwrap();
        let sel = ids(&db, &b);
        db.execute("INSERT INTO flows(id,department_id,conversation_id,mode,language,request,status) VALUES('f','d1','g1','simulated','es','x','running')", []).unwrap();
        assert_eq!(err(apply_in(&mut db, &r, "d1", &b, &sel, 2)), "flow.locked");
        db.execute("UPDATE flows SET status='done'", []).unwrap();
        // The flow changed after the draft was written: the draft is stale and nothing is applied from it.
        db.execute("INSERT INTO agents(id,department_id,name,provider,default_model,flow_position,flow_stage) VALUES('e','d1','eva','claude','m1',2,2)", []).unwrap();
        assert_eq!(state_in(&db, "d1").unwrap()["pending"]["stale"], true);
        assert_eq!(err(apply_in(&mut db, &r, "d1", &b, &sel, 3)), "config.stale");
        assert_eq!(value(&db, "a"), None);
    }

    #[test]
    fn a_draft_is_stale_when_what_a_change_touches_changed() {
        let mut db = database();
        on(&db);
        let r = root();
        let b = propose_in(&mut db, &r, "d1", "t", &[setting("a", "1", vec![])], 1).unwrap();
        // Something else wrote the same setting after the draft.
        let other = propose_in(&mut db, &r, "d2", "t", &[setting("a", "x", vec![])], 1);
        assert_eq!(err(other), "config.disabled", "other departments are separate");
        db.execute("INSERT INTO config_demo(department_id,key,value) VALUES('d1','a','manual')", []).unwrap();
        let sel = ids(&db, &b);
        assert_eq!(err(apply_in(&mut db, &r, "d1", &b, &sel, 2)), "config.stale");
        assert_eq!(value(&db, "a"), Some("manual".into()), "the user's value is untouched");
    }

    #[test]
    fn a_failing_change_compensates_the_earlier_ones_and_the_batch_stays_pending() {
        let mut db = database();
        on(&db);
        let r = root();
        let b = propose_in(&mut db, &r, "d1", "t", &[setting("one", "1", vec![]), setting("two", "2", vec![])], 1).unwrap();
        let sel = ids(&db, &b);
        // The second write fails at the database (as a failing step would): the first must not stay applied.
        db.execute_batch("DROP TABLE config_demo; CREATE TABLE config_demo (department_id TEXT NOT NULL, key TEXT NOT NULL, value TEXT NOT NULL CHECK(key<>'two'), PRIMARY KEY(department_id, key));").unwrap();
        // The draft is "stale" only through hashes; rebuild the stored hashes against the new table so the failure is the write itself.
        let loaded = load_in(&db, &b).unwrap();
        let hashes: Vec<String> = loaded.changes.iter().map(|c| executor(&c.kind).unwrap().state_hash(&db, &r, "d1", &c.payload).unwrap()).collect();
        for (c, h) in loaded.changes.iter().zip(&hashes) { db.execute("UPDATE config_changes SET state_hash=?2 WHERE id=?1", params![c.id, h]).unwrap(); }
        db.execute("UPDATE config_batches SET revision=?2 WHERE id=?1", params![b, revision_of(&layout_signature(&db, "d1").unwrap(), &hashes)]).unwrap();
        assert!(apply_in(&mut db, &r, "d1", &b, &sel, 2).is_err());
        assert_eq!((value(&db, "one"), value(&db, "two")), (None, None), "all or nothing");
        assert_eq!(load_in(&db, &b).unwrap().status, "pending");
    }

    #[test]
    fn undo_restores_every_applied_change_and_keeps_the_log() {
        let mut db = database();
        on(&db);
        let r = root();
        let first = propose_in(&mut db, &r, "d1", "t", &[setting("keep", "old", vec![])], 1).unwrap();
        let sel = ids(&db, &first);
        apply_in(&mut db, &r, "d1", &first, &sel, 2).unwrap();
        let b = propose_in(&mut db, &r, "d1", "t", &[setting("keep", "new", vec![]), setting("fresh", "f", vec![])], 3).unwrap();
        let sel = ids(&db, &b);
        apply_in(&mut db, &r, "d1", &b, &sel, 4).unwrap();
        assert_eq!((value(&db, "keep"), value(&db, "fresh")), (Some("new".into()), Some("f".into())));
        let out = undo_in(&mut db, &r, &b, 5).unwrap();
        assert_eq!(out["undone"], 2);
        assert_eq!((value(&db, "keep"), value(&db, "fresh")), (Some("old".into()), None));
        assert_eq!(load_in(&db, &b).unwrap().status, "undone");
        assert_eq!(db.query_row("SELECT COUNT(*) FROM config_changes WHERE batch_id=?1 AND before IS NOT NULL AND after IS NOT NULL", [&b], |r| r.get::<_, i64>(0)).unwrap(), 2, "the log is kept after Undo");
        assert_eq!(err(undo_in(&mut db, &r, &b, 6)), "config.alreadyUndone");
        assert_eq!(state_in(&db, "d1").unwrap()["applied"].as_array().unwrap().len(), 1, "only the batch still applied can be undone");
    }

    #[test]
    fn accepting_an_applied_batch_hides_its_card_ends_undo_and_changes_nothing() {
        let mut db = database();
        on(&db);
        let r = root();
        let b = propose_in(&mut db, &r, "d1", "t", &[setting("k", "v", vec![])], 1).unwrap();
        assert_eq!(err(accept_in(&db, &b, 2)), "config.notApplied", "a draft is applied or dismissed, not accepted");
        let sel = ids(&db, &b);
        apply_in(&mut db, &r, "d1", &b, &sel, 2).unwrap();
        assert_eq!(state_in(&db, "d1").unwrap()["applied"].as_array().unwrap().len(), 1);
        assert_eq!(accept_in(&db, &b, 3).unwrap(), "d1");
        accept_in(&db, &b, 4).unwrap();
        assert_eq!(db.query_row("SELECT accepted_at FROM config_batches WHERE id=?1", [&b], |r| r.get::<_, i64>(0)).unwrap(), 3, "accepting twice keeps the first time");
        assert!(state_in(&db, "d1").unwrap()["applied"].as_array().unwrap().is_empty(), "the card goes away");
        assert_eq!(err(undo_in(&mut db, &r, &b, 5)), "config.accepted");
        assert_eq!(err(restore_in(&mut db, &r, &b, 5)), "config.accepted");
        assert_eq!(value(&db, "k"), Some("v".into()), "accepting changes nothing");
        ensure_config_batches(&db).unwrap();
    }

    #[test]
    fn undo_is_refused_when_the_config_changed_after_apply_and_while_a_flow_is_unfinished() {
        let mut db = database();
        on(&db);
        let r = root();
        let b = propose_in(&mut db, &r, "d1", "t", &[setting("a", "1", vec![]), setting("b", "2", vec![])], 1).unwrap();
        let sel = ids(&db, &b);
        apply_in(&mut db, &r, "d1", &b, &sel, 2).unwrap();
        db.execute("UPDATE config_demo SET value='edited by the user' WHERE key='b'", []).unwrap();
        assert_eq!(err(undo_in(&mut db, &r, &b, 3)), "config.undoChanged");
        assert_eq!((value(&db, "a"), value(&db, "b")), (Some("1".into()), Some("edited by the user".into())), "nothing was overwritten, not even the untouched half");
        db.execute("UPDATE config_demo SET value='2' WHERE key='b'", []).unwrap();
        db.execute("INSERT INTO flows(id,department_id,conversation_id,mode,language,request,status) VALUES('f','d1','g1','simulated','es','x','running')", []).unwrap();
        assert_eq!(err(undo_in(&mut db, &r, &b, 4)), "flow.locked");
        db.execute("UPDATE flows SET status='done'", []).unwrap();
        undo_in(&mut db, &r, &b, 5).unwrap();
        assert_eq!((value(&db, "a"), value(&db, "b")), (None, None));
    }

    #[test]
    fn dismiss_discards_the_draft_once_and_only_a_pending_one() {
        let mut db = database();
        on(&db);
        let r = root();
        let b = propose_in(&mut db, &r, "d1", "t", &[setting("a", "1", vec![])], 1).unwrap();
        assert_eq!(err(dismiss_in(&db, "d2", &b)), "config.notPending", "another department cannot dismiss it");
        dismiss_in(&db, "d1", &b).unwrap();
        assert_eq!(err(dismiss_in(&db, "d1", &b)), "config.notPending");
        let sel = ids(&db, &b);
        assert_eq!(err(apply_in(&mut db, &r, "d1", &b, &sel, 2)), "config.notPending");
        assert_eq!(value(&db, "a"), None);
        assert_eq!(err(undo_in(&mut db, &r, &b, 3)), "config.notApplied");
    }

    #[test]
    fn the_registry_has_only_the_built_kinds_and_the_tables_are_created_twice_safely() {
        let db = database();
        ensure_config_batches(&db).unwrap();
        ensure_config_batches(&db).unwrap();
        assert!(executor("demo.setting").is_some(), "test builds only");
        for kind in ["agent.delete", "agent.edit", "agent.rename", "agent.move", "coordinator.instructions", "skill.delete", "guardrail.set", "switch.set"] {
            assert!(executor(kind).is_none(), "{kind} is forbidden or not built yet");
        }
        assert!(executor("flow.layout").is_some() && executor("agent.create").is_some() && executor("skill.create").is_some() && executor("skill.edit").is_some() && executor("agent.settings").is_some() && executor("agent.instructions").is_some());
    }

    // ----- The journal: what a closing app leaves, and what the user can do about it -----
    fn three(db: &mut Connection, r: &Path) -> (String, Vec<String>) {
        on(db);
        let b = propose_in(db, r, "d1", "t", &[setting("one", "1", vec![]), setting("two", "2", vec![]), setting("three", "3", vec![])], 1).unwrap();
        let sel = ids(db, &b);
        (b, sel)
    }
    fn killed(db: &mut Connection, r: &Path, step: usize, phase: &'static str) -> String {
        let (b, sel) = three(db, r);
        crash_at(step, phase);
        assert_eq!(err(apply_in(db, r, "d1", &b, &sel, 2)), "test.crash");
        b
    }
    fn view(db: &Connection, r: &Path, b: &str) -> Value { interrupted_view(db, r, b).unwrap() }

    #[test]
    fn a_kill_between_steps_is_recovered_as_interrupted_and_resume_finishes_without_duplicates() {
        let (mut db, r) = (database(), root());
        let b = killed(&mut db, &r, 0, "done");
        assert_eq!(recover_in(&mut db, &r, 3).unwrap(), 1);
        let v = view(&db, &r, &b);
        assert_eq!((v["applied"].clone(), v["todo"].clone(), v["uncertain"].clone()), (json!(["set one"]), json!(["set two", "set three"]), json!([])));
        assert_eq!(interrupted_in(&db, "d1").unwrap().as_deref(), Some(b.as_str()));
        assert_eq!(recover_in(&mut db, &r, 4).unwrap(), 0, "recovering twice changes nothing");
        let done = resume_in(&mut db, &r, "d1", &b, 5).unwrap();
        assert_eq!(done["applied"], 3);
        assert_eq!((value(&db, "one"), value(&db, "two"), value(&db, "three")), (Some("1".into()), Some("2".into()), Some("3".into())));
        assert_eq!(load_in(&db, &b).unwrap().status, "applied");
        assert!(interrupted_in(&db, "d1").unwrap().is_none());
    }

    #[test]
    fn a_kill_before_a_step_ran_leaves_it_to_do_and_a_kill_before_anything_ran_restores_the_draft() {
        let (mut db, r) = (database(), root());
        let b = killed(&mut db, &r, 1, "started");
        recover_in(&mut db, &r, 3).unwrap();
        let v = view(&db, &r, &b);
        assert_eq!((v["applied"].clone(), v["uncertain"].clone()), (json!(["set one"]), json!([])), "step two was marked but its target is untouched");
        assert_eq!(resume_in(&mut db, &r, "d1", &b, 4).unwrap()["applied"], 3);
        let (mut db2, r2) = (database(), root());
        let b2 = killed(&mut db2, &r2, 0, "started");
        assert_eq!(recover_in(&mut db2, &r2, 3).unwrap(), 0);
        let loaded = load_in(&db2, &b2).unwrap();
        assert_eq!(loaded.status, "pending");
        assert!(interrupted_in(&db2, "d1").unwrap().is_none());
        let sel = ids(&db2, &b2);
        assert_eq!(apply_in(&mut db2, &r2, "d1", &b2, &sel, 5).unwrap()["applied"], 3, "the draft can be applied again");
    }

    #[test]
    fn a_kill_after_the_last_step_just_closes_the_batch() {
        let (mut db, r) = (database(), root());
        let b = killed(&mut db, &r, 2, "done");
        assert_eq!(recover_in(&mut db, &r, 3).unwrap(), 0);
        let loaded = load_in(&db, &b).unwrap();
        assert_eq!((loaded.status.as_str(), loaded.applied_at), ("applied", Some(3)));
        assert!(loaded.changes.iter().all(|c| c.applied && c.after_hash.is_some()));
        assert!(undo_in(&mut db, &r, &b, 4).is_ok(), "the closed batch can be undone like any other");
    }

    #[test]
    fn a_step_that_happened_but_was_not_recorded_is_uncertain_and_blocks_resume_but_not_undo() {
        let (mut db, r) = (database(), root());
        let b = killed(&mut db, &r, 1, "applied");
        recover_in(&mut db, &r, 3).unwrap();
        let v = view(&db, &r, &b);
        assert_eq!((v["applied"].clone(), v["uncertain"].clone()), (json!(["set one"]), json!(["set two"])));
        assert_eq!(err(resume_in(&mut db, &r, "d1", &b, 4)), "config.uncertain");
        let out = undo_interrupted_in(&mut db, &r, &b, 5).unwrap();
        assert_eq!((out["undone"].clone(), out["uncertain"].clone()), (json!(1), json!(["set two"])));
        assert_eq!((value(&db, "one"), value(&db, "two")), (None, Some("2".into())), "the uncertain step is reported, never guessed at or deleted");
        assert_eq!(load_in(&db, &b).unwrap().status, "undone");
        assert!(interrupted_in(&db, "d1").unwrap().is_none());
    }

    #[test]
    fn undoing_a_partial_apply_skips_what_the_user_changed_since() {
        let (mut db, r) = (database(), root());
        let b = killed(&mut db, &r, 1, "done");
        recover_in(&mut db, &r, 3).unwrap();
        db.execute("UPDATE config_demo SET value='mine' WHERE key='one'", []).unwrap();
        let out = undo_interrupted_in(&mut db, &r, &b, 4).unwrap();
        assert_eq!((out["undone"].clone(), out["skipped"].clone()), (json!(1), json!(["set one"])));
        assert_eq!((value(&db, "one"), value(&db, "two")), (Some("mine".into()), None));
    }

    #[test]
    fn an_interrupted_batch_locks_the_department_until_the_user_decides() {
        let (mut db, r) = (database(), root());
        let b = killed(&mut db, &r, 0, "done");
        recover_in(&mut db, &r, 3).unwrap();
        assert_eq!(err(propose_in(&mut db, &r, "d1", "t", &[setting("x", "1", vec![])], 4)), "config.pending");
        assert_eq!(err(dismiss_in(&db, "d1", &b)), "config.notPending");
        let sel = ids(&db, &b);
        assert_eq!(err(apply_in(&mut db, &r, "d1", &b, &sel, 4)), "config.alreadyApplying");
        set_config_writes_in(&db, "d1", false).unwrap();
        assert_eq!(interrupted_in(&db, "d1").unwrap().as_deref(), Some(b.as_str()), "switching the coordinator's writes off does not drop it");
        let state = state_with(&db, &r, "d1").unwrap();
        assert!(state["pending"].is_null());
        set_config_writes_in(&db, "d1", true).unwrap();
        assert_eq!(state_with(&db, &r, "d1").unwrap()["interrupted"]["applied"], json!(["set one"]));
        assert_eq!(leave_in(&mut db, &b, 5).unwrap(), "d1");
        let loaded = load_in(&db, &b).unwrap();
        assert_eq!(loaded.status, "applied");
        assert!(accepted(&db, &b).unwrap(), "no Undo after leaving it");
        assert!(interrupted_in(&db, "d1").unwrap().is_none());
    }

    #[test]
    fn only_one_apply_can_claim_a_batch() {
        let (mut db, r) = (database(), root());
        let (b, sel) = three(&mut db, &r);
        db.execute("UPDATE config_batches SET applying_at=2 WHERE id=?1", [&b]).unwrap();
        assert_eq!(err(apply_in(&mut db, &r, "d1", &b, &sel, 3)), "config.alreadyApplying");
        assert_eq!((value(&db, "one"), load_in(&db, &b).unwrap().status.as_str().to_owned()), (None, "pending".to_owned()));
    }

    #[test]
    fn a_failed_resume_keeps_what_was_applied_and_stays_interrupted() {
        let (mut db, r) = (database(), root());
        let b = killed(&mut db, &r, 0, "done");
        recover_in(&mut db, &r, 3).unwrap();
        db.execute_batch("DROP TABLE config_demo; CREATE TABLE config_demo (department_id TEXT NOT NULL, key TEXT NOT NULL, value TEXT NOT NULL CHECK(key<>'three'), PRIMARY KEY(department_id, key)); INSERT INTO config_demo VALUES('d1','one','1');").unwrap();
        assert!(resume_in(&mut db, &r, "d1", &b, 4).is_err());
        assert_eq!((value(&db, "one"), value(&db, "two")), (Some("1".into()), Some("2".into())));
        assert_eq!(interrupted_in(&db, "d1").unwrap().as_deref(), Some(b.as_str()));
        assert_eq!(view(&db, &r, &b)["applied"], json!(["set one", "set two"]));
    }

    #[test]
    fn a_kill_during_the_rollback_reconciles_the_steps_already_undone() {
        let (mut db, r) = (database(), root());
        let (b, sel) = three(&mut db, &r);
        // The third write fails at the database, so the first two are being put back...
        db.execute_batch("DROP TABLE config_demo; CREATE TABLE config_demo (department_id TEXT NOT NULL, key TEXT NOT NULL, value TEXT NOT NULL CHECK(key<>'three'), PRIMARY KEY(department_id, key));").unwrap();
        let loaded = load_in(&db, &b).unwrap();
        let hashes: Vec<String> = loaded.changes.iter().map(|c| executor(&c.kind).unwrap().state_hash(&db, &r, "d1", &c.payload).unwrap()).collect();
        for (c, h) in loaded.changes.iter().zip(&hashes) { db.execute("UPDATE config_changes SET state_hash=?2 WHERE id=?1", params![c.id, h]).unwrap(); }
        db.execute("UPDATE config_batches SET revision=?2 WHERE id=?1", params![b, revision_of(&layout_signature(&db, "d1").unwrap(), &hashes)]).unwrap();
        // ...and the app is killed after step two was undone but before the journal recorded it.
        crash_at(1, "undone");
        assert_eq!(err(apply_in(&mut db, &r, "d1", &b, &sel, 2)), "test.crash");
        assert_eq!((value(&db, "one"), value(&db, "two")), (Some("1".into()), None), "step two is really undone, the journal still says applied");
        assert_eq!(recover_in(&mut db, &r, 3).unwrap(), 1);
        let v = view(&db, &r, &b);
        assert_eq!((v["applied"].clone(), v["uncertain"].clone()), (json!(["set one"]), json!([])), "only what is really applied is reported");
        assert_eq!(v["todo"], json!(["set two", "set three"]));
        let out = undo_interrupted_in(&mut db, &r, &b, 4).unwrap();
        assert_eq!((out["undone"].clone(), out["skipped"].clone()), (json!(1), json!([])), "undo does not touch the step that was already undone");
        assert_eq!((value(&db, "one"), value(&db, "two")), (None, None));
    }

    #[test]
    fn a_kill_after_the_last_undo_of_a_rollback_puts_the_draft_back() {
        let (mut db, r) = (database(), root());
        on(&db);
        let b = propose_in(&mut db, &r, "d1", "t", &[setting("one", "1", vec![]), setting("two", "2", vec![])], 1).unwrap();
        let sel = ids(&db, &b);
        db.execute_batch("DROP TABLE config_demo; CREATE TABLE config_demo (department_id TEXT NOT NULL, key TEXT NOT NULL, value TEXT NOT NULL CHECK(key<>'two'), PRIMARY KEY(department_id, key));").unwrap();
        let loaded = load_in(&db, &b).unwrap();
        let hashes: Vec<String> = loaded.changes.iter().map(|c| executor(&c.kind).unwrap().state_hash(&db, &r, "d1", &c.payload).unwrap()).collect();
        for (c, h) in loaded.changes.iter().zip(&hashes) { db.execute("UPDATE config_changes SET state_hash=?2 WHERE id=?1", params![c.id, h]).unwrap(); }
        db.execute("UPDATE config_batches SET revision=?2 WHERE id=?1", params![b, revision_of(&layout_signature(&db, "d1").unwrap(), &hashes)]).unwrap();
        crash_at(0, "undone");
        assert_eq!(err(apply_in(&mut db, &r, "d1", &b, &sel, 2)), "test.crash");
        assert_eq!(recover_in(&mut db, &r, 3).unwrap(), 0);
        assert_eq!((load_in(&db, &b).unwrap().status.as_str().to_owned(), value(&db, "one")), ("pending".to_owned(), None));
        assert!(interrupted_in(&db, "d1").unwrap().is_none());
    }

    #[test]
    fn a_step_that_fails_after_writing_part_of_its_change_is_not_treated_as_clean() {
        let (mut db, r) = (database(), root());
        let (b, sel) = three(&mut db, &r);
        crash_at(2, "fail");
        // The third step writes its value and then fails: the first two are put back, but the failed one left a trace.
        assert_eq!(err(apply_in(&mut db, &r, "d1", &b, &sel, 2)), "config.partialStep");
        assert_eq!((value(&db, "one"), value(&db, "two"), value(&db, "three")), (None, None, Some("3".into())));
        assert_eq!(interrupted_in(&db, "d1").unwrap().as_deref(), Some(b.as_str()), "not a clean pending draft");
        let v = view(&db, &r, &b);
        assert_eq!((v["applied"].clone(), v["uncertain"].clone()), (json!([]), json!(["set three"])));
        assert_eq!(err(resume_in(&mut db, &r, "d1", &b, 3)), "config.uncertain");
        leave_in(&mut db, &b, 4).unwrap();
    }
}
