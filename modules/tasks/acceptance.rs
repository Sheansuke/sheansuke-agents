//! Acceptance criteria of a task: what the user approved as "done", the evidence linked to each one and the user's own review.
//!
//! The coordinator may propose criteria with the plan (`propose_plan.acceptance_criteria`); the user edits them in the draft and approves
//! them with the plan. They live in `acceptance_criteria` with a stable id, a position (1, 2, … the number agents use) and a version that
//! grows whenever the text changes. Tables are created on demand (`ensure`, no schema version): plans and tasks made before this feature
//! simply have no criteria.
//!
//! Three kinds of statement are kept apart and NEVER mixed:
//! * **agent claim** (`kind='agentClaim'`): the agent said, with the `report_criterion` tool during its own running step, that a criterion is
//!   met or not met. It is a statement, not a result.
//! * **automatic** (`kind='automatic'`): a fact the engine itself recorded (a file change of the file log, a command run) that an agent claim
//!   named EXPLICITLY. The engine checks the named file or command belongs to this task's flow before linking it; nothing is ever linked by
//!   guessing, and a successful command on its own proves nothing about a criterion.
//! * **human review** (`acceptance_reviews`): the user's verdict (met / not met / pending). It is the only thing that makes a criterion
//!   "met" or "not met"; without it the criterion is "pending". Execution status of the task is a different thing and is not touched here.
//!
//! Evidence tied to an older version of the criterion, to an earlier attempt of the step, to a file change the user undid or to a command
//! run that is no longer recorded is returned flagged `stale` and is not counted. A review of an older version of the criterion is stale too.
//!
//! Errors carry a stable `acceptance.*` code (agent-facing ones add an English reason).
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{collections::HashMap, io};

pub(super) const MAX_CRITERIA: usize = 8;
pub(super) const MAX_CRITERION_CHARS: usize = 240;
pub(super) const MAX_NOTE_CHARS: usize = 400;
/// Files and commands one claim may name.
pub(super) const MAX_REFS: usize = 6;

fn db_err(e: rusqlite::Error) -> io::Error { io::Error::other(e) }
fn code(c: &str) -> io::Error { io::Error::other(format!("acceptance.{c}")) }
fn agent_err(c: &str, why: &str) -> io::Error { io::Error::other(format!("acceptance.{c}: {why}")) }
fn clean(text: &str) -> String { text.chars().filter(|c| !c.is_control() || matches!(c, '\n' | '\t')).collect::<String>().trim().to_owned() }
fn one_line(text: &str, max: usize) -> String { clean(text).chars().map(|c| if c.is_control() { ' ' } else { c }).take(max).collect() }

/// Creates the tables when missing (safe to call on every start; an older build never reads them).
pub(super) fn ensure(db: &Connection) -> io::Result<()> {
    db.execute_batch("CREATE TABLE IF NOT EXISTS acceptance_criteria (
            id TEXT PRIMARY KEY,
            plan_id TEXT NOT NULL REFERENCES plans(id) ON DELETE CASCADE,
            position INTEGER NOT NULL,
            text TEXT NOT NULL,
            version INTEGER NOT NULL DEFAULT 1
        );
        CREATE INDEX IF NOT EXISTS acceptance_criteria_by_plan ON acceptance_criteria(plan_id, position);
        CREATE TABLE IF NOT EXISTS acceptance_evidence (
            id TEXT PRIMARY KEY,
            criterion_id TEXT NOT NULL REFERENCES acceptance_criteria(id) ON DELETE CASCADE,
            flow_id TEXT NOT NULL,
            step INTEGER NOT NULL,
            attempt INTEGER NOT NULL,
            criterion_version INTEGER NOT NULL,
            kind TEXT NOT NULL CHECK(kind IN ('agentClaim','automatic')),
            claim_id TEXT,
            claim TEXT CHECK(claim IN ('met','notMet')),
            ref_type TEXT CHECK(ref_type IN ('file','command')),
            ref_id TEXT,
            subject TEXT,
            facts TEXT NOT NULL DEFAULT '{}',
            note TEXT,
            created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
        );
        CREATE INDEX IF NOT EXISTS acceptance_evidence_by_criterion ON acceptance_evidence(criterion_id);
        CREATE TABLE IF NOT EXISTS acceptance_reviews (
            criterion_id TEXT PRIMARY KEY REFERENCES acceptance_criteria(id) ON DELETE CASCADE,
            verdict TEXT NOT NULL CHECK(verdict IN ('met','notMet')),
            note TEXT,
            criterion_version INTEGER NOT NULL,
            evidence_fingerprint TEXT NOT NULL DEFAULT '',
            reviewed_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
        );
        CREATE TABLE IF NOT EXISTS acceptance_review_history (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            criterion_id TEXT NOT NULL REFERENCES acceptance_criteria(id) ON DELETE CASCADE,
            verdict TEXT NOT NULL CHECK(verdict IN ('met','notMet')),
            note TEXT,
            criterion_version INTEGER NOT NULL,
            evidence_fingerprint TEXT NOT NULL DEFAULT '',
            reviewed_at TEXT NOT NULL,
            ended_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
            ended_reason TEXT NOT NULL CHECK(ended_reason IN ('replaced','reset','criterionChanged','evidenceChanged'))
        );
        CREATE INDEX IF NOT EXISTS acceptance_review_history_by_criterion ON acceptance_review_history(criterion_id, id);").map_err(db_err)?;
    // A table made by an earlier build of this feature has no fingerprint column.
    let has: bool = db.query_row("SELECT EXISTS(SELECT 1 FROM pragma_table_info('acceptance_reviews') WHERE name='evidence_fingerprint')", [], |r| r.get(0)).map_err(db_err)?;
    if !has { db.execute_batch("ALTER TABLE acceptance_reviews ADD COLUMN evidence_fingerprint TEXT NOT NULL DEFAULT '';").map_err(db_err)?; }
    super::task_artifacts::ensure(db)?;
    Ok(())
}

/// A criterion as the plan card and the agents see it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Criterion { pub id: String, pub text: String, pub version: i64 }

pub(super) fn criteria_in(db: &Connection, plan: &str) -> io::Result<Vec<Criterion>> {
    let mut q = db.prepare("SELECT id, text, version FROM acceptance_criteria WHERE plan_id=?1 ORDER BY position").map_err(db_err)?;
    let rows = q.query_map([plan], |r| Ok(Criterion { id: r.get(0)?, text: r.get(1)?, version: r.get(2)? })).map_err(db_err)?;
    rows.collect::<rusqlite::Result<_>>().map_err(db_err)
}

/// Checks the texts of a proposal or an edit: blanks and exact repeats dropped, bounded count and size. The message goes back to the
/// coordinator (as part of "plan.invalid") or to the editor.
pub(super) fn clean_texts(items: &[String]) -> Result<Vec<String>, String> {
    let mut out: Vec<String> = Vec::new();
    for item in items { let t = clean(item); if !t.is_empty() && !out.contains(&t) { out.push(t); } }
    if out.len() > MAX_CRITERIA { return Err(format!("\"acceptance_criteria\" has more than {MAX_CRITERIA} items")); }
    if out.iter().any(|t| t.chars().count() > MAX_CRITERION_CHARS) { return Err(format!("a criterion of \"acceptance_criteria\" is longer than {MAX_CRITERION_CHARS} characters")); }
    Ok(out)
}

/// Saves the criteria of a NEW plan (texts already checked with `clean_texts`).
pub(super) fn create_in(db: &Connection, plan: &str, texts: &[String]) -> io::Result<()> {
    for (i, text) in texts.iter().enumerate() {
        db.execute("INSERT INTO acceptance_criteria(id, plan_id, position, text) VALUES(?1,?2,?3,?4)", params![uuid::Uuid::new_v4().to_string(), plan, i as i64 + 1, text]).map_err(db_err)?;
    }
    Ok(())
}

/// One entry of the user's edit: an existing criterion (`id`) with its text, or a new one (no id).
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct CriterionEdit { #[serde(default)] pub id: Option<String>, pub text: String }

/// The user's whole new list of criteria. In a DRAFT anything may change (add, remove, reorder, reword). After approval only the wording of
/// the existing ones may change (same ids, same count): the change raises the version, so reviews and evidence of the old wording turn stale.
/// "acceptance.planNotFound", "acceptance.planClosed" (discarded or replaced), "acceptance.locked", "acceptance.unknownCriterion",
/// "acceptance.invalid: …".
pub(super) fn edit_in(db: &mut Connection, plan: &str, items: &[CriterionEdit]) -> io::Result<Vec<Criterion>> {
    let tx = db.transaction().map_err(db_err)?;
    let status: Option<String> = tx.query_row("SELECT status FROM plans WHERE id=?1", [plan], |r| r.get(0)).optional().map_err(db_err)?;
    let status = status.ok_or_else(|| code("planNotFound"))?;
    if matches!(status.as_str(), "discarded" | "superseded") { return Err(code("planClosed")); }
    let draft = status == "draft";
    let existing = criteria_in(&tx, plan)?;
    let mut texts = Vec::new();
    for item in items {
        let t = clean(&item.text);
        if t.is_empty() { return Err(io::Error::other("acceptance.invalid: a criterion has no text")); }
        if t.chars().count() > MAX_CRITERION_CHARS { return Err(io::Error::other(format!("acceptance.invalid: a criterion is longer than {MAX_CRITERION_CHARS} characters"))); }
        texts.push(t);
    }
    if items.len() > MAX_CRITERIA { return Err(io::Error::other(format!("acceptance.invalid: more than {MAX_CRITERIA} criteria"))); }
    let mut seen_ids: Vec<&str> = Vec::new();
    for item in items {
        if let Some(id) = item.id.as_deref() {
            if !existing.iter().any(|c| c.id == id) { return Err(code("unknownCriterion")); }
            if seen_ids.contains(&id) { return Err(io::Error::other("acceptance.invalid: a criterion appears twice")); }
            seen_ids.push(id);
        }
    }
    if !draft && (items.len() != existing.len() || items.iter().any(|i| i.id.is_none()) || seen_ids.len() != existing.len()) { return Err(code("locked")); }
    for c in &existing { if !seen_ids.contains(&c.id.as_str()) { tx.execute("DELETE FROM acceptance_criteria WHERE id=?1", [&c.id]).map_err(db_err)?; } }
    for (i, (item, text)) in items.iter().zip(&texts).enumerate() {
        let position = i as i64 + 1;
        match item.id.as_deref() {
            Some(id) => {
                let old = existing.iter().find(|c| c.id == id).map(|c| c.text.as_str()).unwrap_or_default();
                tx.execute("UPDATE acceptance_criteria SET position=?2, text=?3, version=version+?4 WHERE id=?1", params![id, position, text, (old != text.as_str()) as i64]).map_err(db_err)?;
            }
            None => { tx.execute("INSERT INTO acceptance_criteria(id, plan_id, position, text) VALUES(?1,?2,?3,?4)", params![uuid::Uuid::new_v4().to_string(), plan, position, text]).map_err(db_err)?; }
        }
    }
    let out = criteria_in(&tx, plan)?;
    tx.commit().map_err(db_err)?;
    Ok(out)
}

// ---------------------------------------------------------------------------------------------------------------
// What the engine observed (loaded by the caller from the file log and the command history of the task's flow)

#[derive(Debug, Clone)]
pub(super) struct ObservedFile { pub entry_id: String, pub step: Option<i64>, pub path: String, pub kind: String, pub undone: bool }
#[derive(Debug, Clone)]
pub(super) struct ObservedCommand { pub id: String, pub command: String, pub status: String, pub exit_code: Option<i64>, pub agent_name: String }
#[derive(Debug, Clone, Default)]
pub(super) struct Observed { pub files: Vec<ObservedFile>, pub commands: Vec<ObservedCommand> }

/// The file changes and command runs recorded for a flow of the department, from the same logs the Changes and Execution tabs read.
pub(super) fn observed(department: &str, flow: &str) -> Observed {
    let files = super::file_gate::department_scope(department).ok().map(|scope| super::file_undo::flow_changes_in(&scope, flow)).unwrap_or_default().into_iter()
        .filter(|c| c.kind != "folder").map(|c| ObservedFile { entry_id: c.entry_id, step: c.step, path: c.to.unwrap_or(c.path), kind: c.kind.to_owned(), undone: c.undone }).collect();
    let commands = super::command_runner::persisted_list(department).unwrap_or_default().into_iter().filter(|r| r.flow_id.as_deref() == Some(flow))
        .map(|r| ObservedCommand { id: r.id, command: r.command, status: r.status, exit_code: r.result.as_ref().and_then(|x| x.exit_code).map(i64::from), agent_name: r.agent_name }).collect();
    Observed { files, commands }
}

fn slashes(path: &str) -> String { path.replace('\\', "/").trim_start_matches("./").trim_start_matches("\\\\?\\").to_owned() }
/// A path the agent wrote matches a recorded change when it is the same file, or the agent's relative path is the end of the recorded one.
fn same_file(recorded: &str, wanted: &str) -> bool {
    let (a, b) = (slashes(recorded).to_lowercase(), slashes(wanted).to_lowercase());
    !b.is_empty() && !b.ends_with('/') && (a == b || a.ends_with(&format!("/{}", b.trim_start_matches('/'))))
}

// ---------------------------------------------------------------------------------------------------------------
// Agent claims

/// An agent states, during its running step, that criterion number `number` is met or not met, optionally naming the files it changed and
/// the commands it ran (exact text) as support. Every named file or command must be a recorded fact of THIS task's flow ("acceptance.unknownFile",
/// "acceptance.unknownCommand"); a file whose change was undone is refused. The claim replaces the earlier one of the same step and attempt.
/// Returns the line the agent reads. Nothing here decides whether the criterion is met: that is the user's review.
pub(super) fn claim_in(db: &mut Connection, flow: &str, position: i64, number: i64, status: &str, note: &str, files: &[String], commands: &[String], seen: &Observed) -> io::Result<String> {
    let claim = match status { "met" => "met", "not_met" | "notMet" => "notMet", _ => return Err(agent_err("invalidStatus", "\"status\" is \"met\" or \"not_met\"")) };
    let tx = db.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate).map_err(db_err)?;
    let step: Option<(String, i64)> = tx.query_row("SELECT status, attempts FROM flow_steps WHERE flow_id=?1 AND position=?2", params![flow, position], |r| Ok((r.get(0)?, r.get(1)?))).optional().map_err(db_err)?;
    let (step_status, attempt) = step.ok_or_else(|| agent_err("notFound", "this step does not exist"))?;
    if step_status != "running" { return Err(agent_err("notRunning", "your step is not running, so nothing can be reported now")); }
    let plan: Option<String> = tx.query_row("SELECT plan_id FROM flows WHERE id=?1", [flow], |r| r.get(0)).optional().map_err(db_err)?.flatten();
    let criteria = match &plan { Some(p) => criteria_in(&tx, p)?, None => Vec::new() };
    if criteria.is_empty() { return Err(agent_err("none", "this task has no acceptance criteria to report")); }
    let criterion = usize::try_from(number - 1).ok().and_then(|i| criteria.get(i)).ok_or_else(|| agent_err("unknown", &format!("there is no criterion {number} (valid numbers: 1 to {})", criteria.len())))?;
    if files.len() + commands.len() > MAX_REFS { return Err(agent_err("tooManyRefs", &format!("name at most {MAX_REFS} files and commands per report"))); }
    let note = one_line(note, MAX_NOTE_CHARS);
    let mut automatic: Vec<(&'static str, String, String, Value)> = Vec::new();
    for wanted in files {
        let hit = seen.files.iter().rev().find(|f| !f.undone && same_file(&f.path, wanted));
        let Some(f) = hit else { return Err(agent_err("unknownFile", &format!("no file change of this task matches \"{}\" (name a file you wrote or edited in this task; undone changes do not count)", one_line(wanted, 120)))) };
        automatic.push(("file", f.entry_id.clone(), f.path.clone(), json!({"change": f.kind, "step": f.step})));
    }
    for wanted in commands {
        let wanted = wanted.trim();
        let hit = seen.commands.iter().find(|c| c.command.trim() == wanted);
        let Some(c) = hit else { return Err(agent_err("unknownCommand", &format!("no command run of this task has exactly this text: \"{}\" (copy the command as you ran it)", one_line(wanted, 120)))) };
        automatic.push(("command", c.id.clone(), c.command.clone(), json!({"status": c.status, "exitCode": c.exit_code, "agent": c.agent_name})));
    }
    // The newest statement of a step's attempt replaces the older one, with its linked facts.
    tx.execute("DELETE FROM acceptance_evidence WHERE criterion_id=?1 AND flow_id=?2 AND step=?3 AND attempt=?4", params![criterion.id, flow, position, attempt]).map_err(db_err)?;
    let claim_id = uuid::Uuid::new_v4().to_string();
    tx.execute("INSERT INTO acceptance_evidence(id, criterion_id, flow_id, step, attempt, criterion_version, kind, claim, note) VALUES(?1,?2,?3,?4,?5,?6,'agentClaim',?7,?8)",
        params![claim_id, criterion.id, flow, position, attempt, criterion.version, claim, Some(note).filter(|n| !n.is_empty())]).map_err(db_err)?;
    for (kind, id, subject, facts) in &automatic {
        tx.execute("INSERT INTO acceptance_evidence(id, criterion_id, flow_id, step, attempt, criterion_version, kind, claim_id, ref_type, ref_id, subject, facts) VALUES(?1,?2,?3,?4,?5,?6,'automatic',?7,?8,?9,?10,?11)",
            params![uuid::Uuid::new_v4().to_string(), criterion.id, flow, position, attempt, criterion.version, claim_id, kind, id, subject, facts.to_string()]).map_err(db_err)?;
    }
    tx.commit().map_err(db_err)?;
    Ok(format!("Recorded: criterion {number} reported as {} with {} linked file(s) or command(s). This is your statement; the user decides whether the criterion is met.", if claim == "met" { "met" } else { "not met" }, automatic.len()))
}
pub(super) fn claim(department: &str, flow: &str, position: i64, number: i64, status: &str, note: &str, files: &[String], commands: &[String]) -> io::Result<String> {
    let seen = observed(department, flow);
    claim_in(&mut super::flow_store::db()?, flow, position, number, status, note, files, commands, &seen)
}

/// The block of the step's instruction that lists the criteria (empty without any). `items` are (number, text).
pub(super) fn instruction(items: &[(i64, String)], es: bool) -> String {
    if items.is_empty() { return String::new(); }
    let list = items.iter().map(|(n, t)| format!("{n}. {t}")).collect::<Vec<_>>().join("\n");
    if es { format!("\n\nCriterios de aceptación de la tarea (aprobados por el usuario; los revisa él, no tú):\n{list}\nSi tu parte contribuye a alguno, llama a la herramienta report_criterion con su número y status \"met\" o \"not_met\", y nombra en \"files\" los archivos que escribiste y en \"commands\" el texto exacto de los comandos que ejecutaste como respaldo. Es solo tu afirmación: el usuario decide si se cumple. No informes un criterio que no comprobaste.") }
    else { format!("\n\nAcceptance criteria of the task (approved by the user; the user reviews them, not you):\n{list}\nIf your part contributes to one, call the tool report_criterion with its number and status \"met\" or \"not_met\", naming in \"files\" the files you wrote and in \"commands\" the exact text of the commands you ran as support. It is only your statement: the user decides whether it is met. Do not report a criterion you did not check.") }
}
/// (number, text) of the criteria frozen into a step's task when the plan was approved.
pub(super) fn items_of(task: Option<&Value>) -> Vec<(i64, String)> {
    task.and_then(|t| t["acceptance"].as_array()).map(|list| list.iter().filter_map(|c| Some((c["number"].as_i64()?, c["text"].as_str()?.to_owned()))).collect()).unwrap_or_default()
}
/// The criteria as the approval freezes them into each step's task.
pub(super) fn frozen(criteria: &[Criterion]) -> Value {
    Value::Array(criteria.iter().enumerate().map(|(i, c)| json!({"number": i + 1, "text": c.text})).collect())
}

// ---------------------------------------------------------------------------------------------------------------
// Evidence state, the user's review and when it stops counting
//
// RULE. A review is current only while BOTH hold: the criterion has the version the user reviewed, and the set of CURRENT evidence of THAT
// criterion (agent statements and linked facts that are not stale) is the one that existed when the user reviewed. The set is summarised in a
// fingerprint (SHA-256 over the criterion version and the ids of its current statements and facts). So a retry that discards the statements,
// an undone file change, a command run that is no longer recorded or a new statement all make the review stale ("evidenceChanged"), and
// rewording the criterion makes it stale ("criterionChanged"). Changes to OTHER criteria, to steps that never touched this one, or to things
// that were already stale do not change its fingerprint, so they never invalidate it. A stale review is shown as such (never as the current
// status), the criterion is pending again, and the old verdict is kept in the history with the reason it ended.
//
// CONCURRENCY. The user's review carries the fingerprint the screen showed. The engine recomputes it inside the same IMMEDIATE transaction
// that stores the review (claims also write in an IMMEDIATE transaction), and refuses with "acceptance.evidenceChanged" when it differs, so a
// verdict is never stored for evidence the user did not see.

struct Evidence { claims: Vec<Value>, artifacts: Vec<Value>, valid_facts: i64, latest_claim: Option<String>, fingerprint: String }

/// The attempts of the steps of the plan's flow, by position (read inside the caller's transaction).
fn attempts_in(db: &Connection, plan: &str) -> io::Result<HashMap<i64, i64>> {
    let mut q = db.prepare("SELECT s.position, s.attempts FROM flow_steps s JOIN plans p ON p.flow_id=s.flow_id WHERE p.id=?1").map_err(db_err)?;
    let rows = q.query_map([plan], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?))).map_err(db_err)?;
    rows.collect::<rusqlite::Result<_>>().map_err(db_err)
}

fn evidence_in(db: &Connection, c: &Criterion, seen: &Observed, attempts: &HashMap<i64, i64>, agents: &HashMap<i64, String>) -> io::Result<Evidence> {
    type Row = (String, i64, i64, i64, String, Option<String>, Option<String>, Option<String>, Option<String>, Option<String>, String, Option<String>, String);
    let mut q = db.prepare("SELECT id, step, attempt, criterion_version, kind, claim_id, claim, ref_type, ref_id, subject, facts, note, created_at FROM acceptance_evidence WHERE criterion_id=?1 ORDER BY rowid").map_err(db_err)?;
    let all: Vec<Row> = q.query_map([&c.id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?, r.get(7)?, r.get(8)?, r.get(9)?, r.get(10)?, r.get(11)?, r.get(12)?))).map_err(db_err)?.collect::<rusqlite::Result<_>>().map_err(db_err)?;
    let claim_stale = |version: i64, step: i64, attempt: i64| if version != c.version { Some("criterionChanged") } else if attempts.get(&step).is_some_and(|a| *a != attempt) { Some("retried") } else { None };
    let (mut claims, mut parts, mut valid_facts, mut latest_claim) = (Vec::new(), vec![format!("v{}", c.version)], 0, None);
    for (id, step, attempt, version, _, _, claim, _, _, _, _, note, at) in all.iter().filter(|r| r.4 == "agentClaim") {
        let claim_reason = claim_stale(*version, *step, *attempt);
        let mut evidence = Vec::new();
        for (eid, _, _, _, _, _, _, ref_type, ref_id, subject, facts, _, _) in all.iter().filter(|r| r.4 == "automatic" && r.5.as_deref() == Some(id.as_str())) {
            let own = match (ref_type.as_deref(), ref_id.as_deref()) {
                (Some("file"), Some(entry)) => match seen.files.iter().find(|f| f.entry_id == entry) { Some(f) if f.undone => Some("fileUndone"), Some(_) => None, None => Some("fileGone") },
                (Some("command"), Some(run)) => if seen.commands.iter().any(|x| x.id == run) { None } else { Some("commandGone") },
                _ => Some("fileGone"),
            };
            let reason = claim_reason.or(own);
            if reason.is_none() { valid_facts += 1; parts.push(format!("f:{eid}")); }
            evidence.push(json!({"id": eid, "kind": "automatic", "type": ref_type, "subject": subject, "facts": serde_json::from_str::<Value>(facts).unwrap_or(Value::Null), "stale": reason.is_some(), "staleReason": reason}));
        }
        if claim_reason.is_none() { latest_claim = claim.clone(); parts.push(format!("c:{id}:{}", claim.as_deref().unwrap_or(""))); }
        claims.push(json!({"id": id, "kind": "agentClaim", "step": step, "agent": agents.get(step), "claim": claim, "note": note, "createdAt": at, "stale": claim_reason.is_some(), "staleReason": claim_reason, "evidence": evidence}));
    }
    // Images the user linked to this criterion (task_artifacts.rs): the current ones are evidence like a fact, so linking, unlinking,
    // removing or replacing one changes the fingerprint. Without links nothing is added and the fingerprint is what it always was.
    let (artifacts, artifact_parts) = super::task_artifacts::linked_in(db, &c.id, c.version, seen, attempts)?;
    // Linked, non-stale screenshots count as recorded evidence. They still
    // require a human verdict and do not establish that the criterion is met.
    valid_facts += artifacts.iter().filter(|a| a["validity"] == "unknown").count() as i64;
    parts.extend(artifact_parts);
    parts.sort();
    let digest = Sha256::digest(parts.join("|").as_bytes());
    Ok(Evidence { claims, artifacts, valid_facts, latest_claim, fingerprint: format!("{digest:x}") })
}

/// The fingerprint of a criterion's current evidence (what the screen sends back with a review).
#[cfg(test)]
pub(super) fn fingerprint_in(db: &Connection, plan: &str, criterion: &str, seen: &Observed) -> io::Result<String> {
    let c = criteria_in(db, plan)?.into_iter().find(|c| c.id == criterion).ok_or_else(|| code("unknownCriterion"))?;
    Ok(evidence_in(db, &c, seen, &attempts_in(db, plan)?, &HashMap::new())?.fingerprint)
}

/// How many criteria of the plan have no CURRENT review (never reviewed, or a review whose wording or evidence fingerprint is stale, exactly as the
/// Acceptance tab judges it) and how many are currently judged not met. The task queue uses this before it moves on.
pub(super) fn review_counts_in(db: &Connection, plan: &str, seen: &Observed) -> io::Result<(i64, i64)> {
    let view = view_in(db, plan, seen, &attempts_in(db, plan)?, &HashMap::new())?;
    let criteria = view["criteria"].as_array().cloned().unwrap_or_default();
    let status = |c: &Value| c["status"].as_str().unwrap_or("pending").to_owned();
    Ok((criteria.iter().filter(|c| !matches!(status(c).as_str(), "met" | "notMet")).count() as i64, criteria.iter().filter(|c| status(c) == "notMet").count() as i64))
}

fn review_stale(version_then: i64, version_now: i64, fingerprint_then: &str, fingerprint_now: &str) -> Option<&'static str> {
    if version_then != version_now { Some("criterionChanged") } else if fingerprint_then != fingerprint_now { Some("evidenceChanged") } else { None }
}

/// The user marks a criterion of the task's plan as met, not met, or pending again (which removes the review). `expected` is the fingerprint of
/// the evidence the user saw: required for met / not met, refused when the evidence changed meanwhile ("acceptance.evidenceChanged"). The plan
/// must have started ("acceptance.notStarted"); the criterion must belong to THIS plan ("acceptance.unknownCriterion", the same answer for one
/// of another task). The previous review, if any, moves to the history with the reason it ended (replaced, reset, criterionChanged, evidenceChanged).
pub(super) fn review_in(db: &mut Connection, plan: &str, criterion: &str, verdict: &str, note: &str, expected: Option<&str>, seen: &Observed) -> io::Result<()> {
    let verdict = match verdict { "met" => "met", "not_met" | "notMet" => "notMet", "pending" => "pending", _ => return Err(code("invalidVerdict")) };
    let note = one_line(note, MAX_NOTE_CHARS + 1);
    if note.chars().count() > MAX_NOTE_CHARS { return Err(code("invalidNote")); }
    let tx = db.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate).map_err(db_err)?;
    let started: Option<(String, Option<String>)> = tx.query_row("SELECT status, flow_id FROM plans WHERE id=?1", [plan], |r| Ok((r.get(0)?, r.get(1)?))).optional().map_err(db_err)?;
    let (status, flow) = started.ok_or_else(|| code("planNotFound"))?;
    if flow.is_none() || !matches!(status.as_str(), "approved" | "running" | "done") { return Err(code("notStarted")); }
    let c = criteria_in(&tx, plan)?.into_iter().find(|c| c.id == criterion).ok_or_else(|| code("unknownCriterion"))?;
    let ev = evidence_in(&tx, &c, seen, &attempts_in(&tx, plan)?, &HashMap::new())?;
    if verdict != "pending" {
        match expected { None => return Err(code("fingerprintRequired")), Some(e) if e != ev.fingerprint => return Err(code("evidenceChanged")), _ => {} }
    }
    let old: Option<(String, Option<String>, i64, String, String)> = tx.query_row("SELECT verdict, note, criterion_version, evidence_fingerprint, reviewed_at FROM acceptance_reviews WHERE criterion_id=?1", [criterion], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))).optional().map_err(db_err)?;
    if let Some((v, n, version, fp, at)) = old {
        let reason = review_stale(version, c.version, &fp, &ev.fingerprint).unwrap_or(if verdict == "pending" { "reset" } else { "replaced" });
        tx.execute("INSERT INTO acceptance_review_history(criterion_id, verdict, note, criterion_version, evidence_fingerprint, reviewed_at, ended_reason) VALUES(?1,?2,?3,?4,?5,?6,?7)", params![criterion, v, n, version, fp, at, reason]).map_err(db_err)?;
        tx.execute("DELETE FROM acceptance_reviews WHERE criterion_id=?1", [criterion]).map_err(db_err)?;
    }
    if verdict != "pending" {
        tx.execute("INSERT INTO acceptance_reviews(criterion_id, verdict, note, criterion_version, evidence_fingerprint) VALUES(?1,?2,?3,?4,?5)", params![criterion, verdict, Some(note).filter(|n| !n.is_empty()), c.version, ev.fingerprint]).map_err(db_err)?;
    }
    tx.commit().map_err(db_err)
}

// ---------------------------------------------------------------------------------------------------------------
// The view

/// What the Acceptance tab shows: every criterion with its acceptance status (`pending` unless a CURRENT human review says otherwise), what
/// the agents claimed and the facts linked to each claim (stale ones flagged), the fingerprint to send back with a review, and the history of
/// earlier verdicts. `attempts` and `agents` come from the flow's steps (by position).
pub(super) fn view_in(db: &Connection, plan: &str, seen: &Observed, attempts: &HashMap<i64, i64>, agents: &HashMap<i64, String>) -> io::Result<Value> {
    let criteria = criteria_in(db, plan)?;
    let mut rows = Vec::new();
    let (mut met, mut not_met, mut without) = (0, 0, 0);
    for (i, c) in criteria.iter().enumerate() {
        let ev = evidence_in(db, c, seen, attempts, agents)?;
        let review: Option<(String, Option<String>, i64, String, String)> = db.query_row("SELECT verdict, note, criterion_version, evidence_fingerprint, reviewed_at FROM acceptance_reviews WHERE criterion_id=?1", [&c.id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))).optional().map_err(db_err)?;
        let stale = review.as_ref().and_then(|r| review_stale(r.2, c.version, &r.3, &ev.fingerprint));
        let status = match &review { Some((verdict, ..)) if stale.is_none() => verdict.as_str(), _ => "pending" };
        let mut q = db.prepare("SELECT verdict, note, reviewed_at, ended_at, ended_reason FROM acceptance_review_history WHERE criterion_id=?1 ORDER BY id DESC LIMIT 5").map_err(db_err)?;
        let history: Vec<Value> = q.query_map([&c.id], |r| Ok(json!({"verdict": r.get::<_, String>(0)?, "note": r.get::<_, Option<String>>(1)?, "reviewedAt": r.get::<_, String>(2)?, "endedAt": r.get::<_, String>(3)?, "endedReason": r.get::<_, String>(4)?}))).map_err(db_err)?.collect::<rusqlite::Result<_>>().map_err(db_err)?;
        match status { "met" => met += 1, "notMet" => not_met += 1, _ => {} }
        if ev.valid_facts == 0 { without += 1; }
        rows.push(json!({"id": c.id, "number": i + 1, "text": c.text, "version": c.version, "status": status,
            "review": review.as_ref().map(|(verdict, note, _, _, at)| json!({"verdict": verdict, "note": note, "reviewedAt": at, "stale": stale.is_some(), "staleReason": stale})),
            "history": history, "evidenceFingerprint": ev.fingerprint,
            "agentClaim": ev.latest_claim, "evidenceCount": ev.valid_facts, "claims": ev.claims, "artifacts": ev.artifacts}));
    }
    Ok(json!({"criteria": rows, "summary": {"total": criteria.len(), "met": met, "notMet": not_met, "pending": criteria.len() - met - not_met, "withoutEvidence": without}}))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The tables the module reads, without the rest of the app's schema.
    fn database() -> Connection {
        let db = Connection::open_in_memory().unwrap();
        db.execute_batch("PRAGMA foreign_keys=ON;
            CREATE TABLE plans(id TEXT PRIMARY KEY, status TEXT NOT NULL, flow_id TEXT);
            CREATE TABLE flows(id TEXT PRIMARY KEY, plan_id TEXT);
            CREATE TABLE flow_steps(flow_id TEXT, position INTEGER, status TEXT, attempts INTEGER, PRIMARY KEY(flow_id, position));
            INSERT INTO plans VALUES('p1','running','f1'),('p2','draft',NULL),('p3','running','f3');
            INSERT INTO flows VALUES('f1','p1'),('f3','p3'),('fx',NULL);
            INSERT INTO flow_steps VALUES('f1',1,'running',1),('f1',2,'done',1),('f3',1,'running',1),('fx',1,'running',1);").unwrap();
        ensure(&db).unwrap();
        ensure(&db).unwrap();
        db
    }
    /// A review as the screen sends it: with the fingerprint of the evidence it showed.
    fn rv(db: &mut Connection, plan: &str, id: &str, verdict: &str, note: &str) -> io::Result<()> { let fp = fingerprint_in(db, plan, id, &seen()).ok(); review_in(db, plan, id, verdict, note, fp.as_deref(), &seen()) }
    fn texts(xs: &[&str]) -> Vec<String> { xs.iter().map(|x| x.to_string()).collect() }
    fn with_criteria(db: &Connection, plan: &str, xs: &[&str]) -> Vec<Criterion> { create_in(db, plan, &clean_texts(&texts(xs)).unwrap()).unwrap(); criteria_in(db, plan).unwrap() }
    fn seen() -> Observed {
        Observed {
            files: vec![ObservedFile { entry_id: "e1".into(), step: Some(1), path: "C:/dept/outputs/report.md".into(), kind: "created".into(), undone: false },
                ObservedFile { entry_id: "e2".into(), step: Some(1), path: "C:/dept/outputs/old.md".into(), kind: "edited".into(), undone: true }],
            commands: vec![ObservedCommand { id: "c1".into(), command: "npm test".into(), status: "completed".into(), exit_code: Some(0), agent_name: "ana".into() }],
        }
    }
    fn view(db: &Connection, plan: &str, seen: &Observed) -> Value { view_in(db, plan, seen, &HashMap::from([(1, 1), (2, 1)]), &HashMap::from([(1, "ana".to_owned())])).unwrap() }

    #[test]
    fn criteria_are_checked_stored_in_order_with_stable_ids_and_an_old_plan_has_none() {
        let db = database();
        assert!(criteria_in(&db, "p1").unwrap().is_empty(), "a plan made before this feature has no criteria");
        assert_eq!(view(&db, "p1", &Observed::default())["summary"]["total"], 0);
        assert_eq!(clean_texts(&texts(&["  uno ", "", "uno", "dos"])).unwrap(), vec!["uno", "dos"], "blanks and repeats are dropped");
        assert!(clean_texts(&vec!["x".to_owned(); 9].iter().enumerate().map(|(i, _)| format!("c{i}")).collect::<Vec<_>>()).unwrap_err().contains("more than 8"));
        assert!(clean_texts(&texts(&[&"x".repeat(MAX_CRITERION_CHARS + 1)])).unwrap_err().contains("longer than 240"));
        let made = with_criteria(&db, "p1", &["La página abre", "Hay una prueba"]);
        assert_eq!(made.iter().map(|c| (c.text.as_str(), c.version)).collect::<Vec<_>>(), vec![("La página abre", 1), ("Hay una prueba", 1)]);
        assert_eq!(criteria_in(&db, "p1").unwrap(), made, "persisted: a second read (a restart) gives the same ids");
        assert!(criteria_in(&db, "p3").unwrap().is_empty(), "another plan's list is its own");
    }

    #[test]
    fn a_draft_edit_adds_removes_and_rewords_keeping_ids_and_an_approved_plan_only_rewords() {
        let mut db = database();
        let made = with_criteria(&db, "p2", &["a", "b"]);
        let edit = |id: Option<&str>, text: &str| CriterionEdit { id: id.map(str::to_owned), text: text.into() };
        let out = edit_in(&mut db, "p2", &[edit(Some(&made[1].id), "b2"), edit(None, "nuevo")]).unwrap();
        assert_eq!(out.iter().map(|c| c.text.as_str()).collect::<Vec<_>>(), vec!["b2", "nuevo"], "reordered, one removed, one added");
        assert_eq!((out[0].id.as_str(), out[0].version), (made[1].id.as_str(), 2), "the id is stable and rewording raises the version");
        assert_eq!(edit_in(&mut db, "p2", &[edit(Some(&made[1].id), "b2")]).unwrap()[0].version, 2, "same text: same version");
        assert_eq!(edit_in(&mut db, "p2", &[edit(Some("nope"), "x")]).unwrap_err().to_string(), "acceptance.unknownCriterion");
        assert!(edit_in(&mut db, "p2", &[edit(None, "  ")]).unwrap_err().to_string().starts_with("acceptance.invalid"));
        assert_eq!(edit_in(&mut db, "nope", &[]).unwrap_err().to_string(), "acceptance.planNotFound");
        assert!(edit_in(&mut db, "p2", &[]).unwrap().is_empty(), "the user may remove them all");
        // Approved plan: same ids and count, wording only.
        let run = with_criteria(&db, "p1", &["a", "b"]);
        assert_eq!(edit_in(&mut db, "p1", &[edit(Some(&run[0].id), "a")]).unwrap_err().to_string(), "acceptance.locked");
        assert_eq!(edit_in(&mut db, "p1", &[edit(Some(&run[0].id), "a"), edit(None, "c")]).unwrap_err().to_string(), "acceptance.locked");
        let reworded = edit_in(&mut db, "p1", &[edit(Some(&run[0].id), "a mejor"), edit(Some(&run[1].id), "b")]).unwrap();
        assert_eq!(reworded.iter().map(|c| c.version).collect::<Vec<_>>(), vec![2, 1]);
        db.execute("UPDATE plans SET status='discarded' WHERE id='p2'", []).unwrap();
        assert_eq!(edit_in(&mut db, "p2", &[]).unwrap_err().to_string(), "acceptance.planClosed");
    }

    #[test]
    fn without_a_review_every_criterion_is_pending_even_with_a_successful_command_and_an_agent_claim() {
        let mut db = database();
        with_criteria(&db, "p1", &["La página abre", "Hay una prueba", "Sin evidencia"]);
        let v = view(&db, "p1", &seen());
        assert!(v["criteria"].as_array().unwrap().iter().all(|c| c["status"] == "pending" && c["evidenceCount"] == 0 && c["claims"].as_array().unwrap().is_empty()), "nothing is linked unless somebody named it: {v}");
        assert_eq!((v["summary"]["pending"].as_i64(), v["summary"]["withoutEvidence"].as_i64()), (Some(3), Some(3)));
        let line = claim_in(&mut db, "f1", 1, 2, "met", "pasa", &texts(&["outputs/report.md"]), &texts(&["npm test"]), &seen()).unwrap();
        assert!(line.contains("2 linked") && line.contains("user decides"));
        let v = view(&db, "p1", &seen());
        let second = &v["criteria"][1];
        assert_eq!((second["status"].as_str(), second["agentClaim"].as_str(), second["evidenceCount"].as_i64()), (Some("pending"), Some("met"), Some(2)), "a claim plus a green command still leaves the criterion pending: {second}");
        assert_eq!(second["claims"][0]["kind"], "agentClaim");
        assert_eq!(second["claims"][0]["evidence"][0], json!({"id": second["claims"][0]["evidence"][0]["id"], "kind": "automatic", "type": "file", "subject": "C:/dept/outputs/report.md", "facts": {"change": "created", "step": 1}, "stale": false, "staleReason": null}));
        assert_eq!(second["claims"][0]["evidence"][1]["facts"]["exitCode"], 0);
        assert_eq!(v["criteria"][0]["evidenceCount"], 0, "the other criteria stay without evidence");
        assert_eq!(v["summary"]["withoutEvidence"], 2);
    }

    #[test]
    fn invalid_claims_are_refused_by_the_engine_and_leave_nothing_behind() {
        let mut db = database();
        with_criteria(&db, "p1", &["uno"]);
        with_criteria(&db, "p3", &["otro"]);
        let try_claim = |db: &mut Connection, flow: &str, step: i64, number: i64, status: &str, files: &[&str], commands: &[&str]| claim_in(db, flow, step, number, status, "", &texts(files), &texts(commands), &seen()).unwrap_err().to_string();
        assert!(try_claim(&mut db, "f1", 1, 1, "maybe", &[], &[]).starts_with("acceptance.invalidStatus"));
        assert!(try_claim(&mut db, "f1", 9, 1, "met", &[], &[]).starts_with("acceptance.notFound"));
        assert!(try_claim(&mut db, "f1", 2, 1, "met", &[], &[]).starts_with("acceptance.notRunning"), "only a running step reports");
        assert!(try_claim(&mut db, "fx", 1, 1, "met", &[], &[]).starts_with("acceptance.none"), "a flow without a plan has no criteria");
        assert!(try_claim(&mut db, "f1", 1, 2, "met", &[], &[]).starts_with("acceptance.unknown:"), "criterion number out of range");
        assert!(try_claim(&mut db, "f1", 1, 0, "met", &[], &[]).starts_with("acceptance.unknown:"));
        assert!(try_claim(&mut db, "f1", 1, 1, "met", &["outputs/nothing.md"], &[]).starts_with("acceptance.unknownFile"), "a file nobody recorded");
        assert!(try_claim(&mut db, "f1", 1, 1, "met", &["outputs/old.md"], &[]).starts_with("acceptance.unknownFile"), "an undone change is not evidence");
        assert!(try_claim(&mut db, "f1", 1, 1, "met", &["report.md/../../secret"], &[]).starts_with("acceptance.unknownFile"));
        assert!(try_claim(&mut db, "f1", 1, 1, "met", &[""], &[]).starts_with("acceptance.unknownFile"), "an empty path matches nothing");
        assert!(try_claim(&mut db, "f1", 1, 1, "met", &[], &["rm -rf /"]).starts_with("acceptance.unknownCommand"), "a command nobody ran in this task");
        assert!(try_claim(&mut db, "f1", 1, 1, "met", &["a", "b", "c"], &["d", "e", "f", "g"]).starts_with("acceptance.tooManyRefs"));
        // Evidence of ANOTHER task never links: its flow's facts are not in `seen` and its criterion is not this plan's.
        let other = Observed::default();
        assert!(claim_in(&mut db, "f3", 1, 1, "met", "", &texts(&["outputs/report.md"]), &[], &other).unwrap_err().to_string().starts_with("acceptance.unknownFile"));
        let count: i64 = db.query_row("SELECT COUNT(*) FROM acceptance_evidence", [], |r| r.get(0)).unwrap();
        assert_eq!(count, 0, "every refusal left the database untouched");
        assert_eq!(view(&db, "p1", &seen())["criteria"][0]["claims"].as_array().unwrap().len(), 0);
    }

    #[test]
    fn a_newer_claim_replaces_the_older_one_of_the_same_attempt_and_a_retry_makes_it_stale() {
        let mut db = database();
        with_criteria(&db, "p1", &["uno"]);
        claim_in(&mut db, "f1", 1, 1, "met", "primero", &texts(&["report.md"]), &[], &seen()).unwrap();
        claim_in(&mut db, "f1", 1, 1, "not_met", "me equivoqué", &[], &[], &seen()).unwrap();
        let v = view(&db, "p1", &seen());
        let claims = v["criteria"][0]["claims"].as_array().unwrap();
        assert_eq!((claims.len(), claims[0]["claim"].as_str(), claims[0]["evidence"].as_array().unwrap().len()), (1, Some("notMet"), 0), "the replaced claim took its linked facts with it");
        // The step is retried: attempt 2. The first attempt's statement is stale and not counted; the criterion goes back to "no claim".
        db.execute("UPDATE flow_steps SET attempts=2 WHERE flow_id='f1' AND position=1", []).unwrap();
        let attempts = HashMap::from([(1, 2), (2, 1)]);
        let v = view_in(&db, "p1", &seen(), &attempts, &HashMap::new()).unwrap();
        assert_eq!((v["criteria"][0]["claims"][0]["stale"].as_bool(), v["criteria"][0]["claims"][0]["staleReason"].as_str(), v["criteria"][0]["agentClaim"].is_null()), (Some(true), Some("retried"), true));
        claim_in(&mut db, "f1", 1, 1, "met", "", &texts(&["report.md"]), &[], &seen()).unwrap();
        let v = view_in(&db, "p1", &seen(), &attempts, &HashMap::new()).unwrap();
        assert_eq!(v["criteria"][0]["claims"].as_array().unwrap().len(), 2, "history stays, flagged");
        assert_eq!((v["criteria"][0]["agentClaim"].as_str(), v["criteria"][0]["evidenceCount"].as_i64()), (Some("met"), Some(1)));
    }

    #[test]
    fn evidence_goes_stale_when_the_file_is_undone_the_command_is_gone_or_the_criterion_changes() {
        let mut db = database();
        let made = with_criteria(&db, "p1", &["uno"]);
        claim_in(&mut db, "f1", 1, 1, "met", "", &texts(&["report.md"]), &texts(&["npm test"]), &seen()).unwrap();
        let reasons = |v: &Value| v["criteria"][0]["claims"][0]["evidence"].as_array().unwrap().iter().map(|e| e["staleReason"].as_str().map(str::to_owned)).collect::<Vec<_>>();
        assert_eq!(reasons(&view(&db, "p1", &seen())), vec![None, None]);
        let mut later = seen();
        later.files[0].undone = true; later.commands.clear();
        let v = view(&db, "p1", &later);
        assert_eq!(reasons(&v), vec![Some("fileUndone".to_owned()), Some("commandGone".to_owned())]);
        assert_eq!(v["criteria"][0]["evidenceCount"], 0, "stale facts are not counted");
        let mut gone = seen(); gone.files.clear();
        assert_eq!(reasons(&view(&db, "p1", &gone))[0].as_deref(), Some("fileGone"));
        // Rewording the criterion (allowed after approval) makes the claim and everything linked to it stale, and the human review too.
        rv(&mut db, "p1", &made[0].id, "met", "ok").unwrap();
        assert_eq!(view(&db, "p1", &seen())["criteria"][0]["status"], "met");
        edit_in(&mut db, "p1", &[CriterionEdit { id: Some(made[0].id.clone()), text: "uno, más estricto".into() }]).unwrap();
        let v = view(&db, "p1", &seen());
        let c = &v["criteria"][0];
        assert_eq!((c["claims"][0]["staleReason"].as_str(), c["evidenceCount"].as_i64(), c["status"].as_str()), (Some("criterionChanged"), Some(0), Some("pending")), "{c}");
        assert_eq!((c["review"]["stale"].as_bool(), c["review"]["verdict"].as_str()), (Some(true), Some("met")), "the old verdict is shown as stale, never as current");
        assert_eq!(v["summary"]["met"], 0);
        // Reviewing again confirms the new wording.
        rv(&mut db, "p1", &made[0].id, "met", "").unwrap();
        assert_eq!(view(&db, "p1", &seen())["criteria"][0]["status"], "met");
    }

    #[test]
    fn only_the_users_review_decides_and_it_is_checked_against_the_task() {
        let mut db = database();
        let one = with_criteria(&db, "p1", &["uno", "dos"]);
        let other = with_criteria(&db, "p3", &["ajeno"]);
        with_criteria(&db, "p2", &["borrador"]);
        let draft = criteria_in(&db, "p2").unwrap();
        assert_eq!(rv(&mut db, "p2", &draft[0].id, "met", "").unwrap_err().to_string(), "acceptance.notStarted", "a plan that has not run cannot be reviewed");
        assert_eq!(rv(&mut db, "p1", &other[0].id, "met", "").unwrap_err().to_string(), "acceptance.unknownCriterion", "a criterion of another task");
        assert_eq!(rv(&mut db, "p1", "nope", "met", "").unwrap_err().to_string(), "acceptance.unknownCriterion");
        assert_eq!(rv(&mut db, "nope", &one[0].id, "met", "").unwrap_err().to_string(), "acceptance.planNotFound");
        assert_eq!(rv(&mut db, "p1", &one[0].id, "done", "").unwrap_err().to_string(), "acceptance.invalidVerdict");
        assert_eq!(rv(&mut db, "p1", &one[0].id, "met", &"x".repeat(MAX_NOTE_CHARS + 1)).unwrap_err().to_string(), "acceptance.invalidNote");
        rv(&mut db, "p1", &one[0].id, "met", "revisado\ncon cuidado").unwrap();
        rv(&mut db, "p1", &one[1].id, "not_met", "falta la prueba").unwrap();
        let v = view(&db, "p1", &Observed::default());
        assert_eq!((v["criteria"][0]["status"].as_str(), v["criteria"][1]["status"].as_str()), (Some("met"), Some("notMet")));
        assert_eq!(v["criteria"][0]["review"]["note"], "revisado con cuidado");
        assert_eq!((v["summary"]["met"].as_i64(), v["summary"]["notMet"].as_i64(), v["summary"]["pending"].as_i64()), (Some(1), Some(1), Some(0)));
        assert_eq!(v["criteria"][0]["evidenceCount"], 0, "a review needs no evidence, and does not invent any");
        // Back to pending removes the verdict; the other task's criterion stays untouched.
        rv(&mut db, "p1", &one[0].id, "pending", "").unwrap();
        let v = view(&db, "p1", &Observed::default());
        assert_eq!((v["criteria"][0]["status"].as_str(), v["criteria"][0]["review"].is_null()), (Some("pending"), true));
        assert_eq!(view(&db, "p3", &Observed::default())["criteria"][0]["status"], "pending");
    }

    #[test]
    fn deleting_a_plan_deletes_its_criteria_reviews_and_evidence_and_the_instruction_lists_numbers() {
        let mut db = database();
        let made = with_criteria(&db, "p1", &["uno"]);
        claim_in(&mut db, "f1", 1, 1, "met", "", &[], &[], &seen()).unwrap();
        rv(&mut db, "p1", &made[0].id, "met", "").unwrap();
        db.execute("DELETE FROM plans WHERE id='p1'", []).unwrap();
        for table in ["acceptance_criteria", "acceptance_evidence", "acceptance_reviews"] {
            assert_eq!(db.query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |r| r.get::<_, i64>(0)).unwrap(), 0, "{table}");
        }
        assert_eq!(instruction(&[], false), "");
        let task = json!({"task": "t", "acceptance": frozen(&[Criterion { id: "a".into(), text: "uno".into(), version: 1 }, Criterion { id: "b".into(), text: "dos".into(), version: 1 }])});
        assert_eq!(items_of(Some(&task)), vec![(1, "uno".to_owned()), (2, "dos".to_owned())]);
        assert!(items_of(Some(&json!({"task": "t"}))).is_empty(), "tasks frozen before this feature have none");
        let text = instruction(&items_of(Some(&task)), false);
        assert!(text.contains("1. uno\n2. dos") && text.contains("report_criterion") && text.contains("only your statement") && instruction(&[(1, "uno".into())], true).contains("solo tu afirmación"));
    }

    fn view2(db: &Connection, seen: &Observed, step1_attempt: i64) -> Value { view_in(db, "p1", seen, &HashMap::from([(1, step1_attempt), (2, 1)]), &HashMap::new()).unwrap() }
    fn retry(db: &Connection) { db.execute("UPDATE flow_steps SET attempts=2 WHERE flow_id='f1' AND position=1", []).unwrap(); }

    #[test]
    fn a_met_review_does_not_survive_a_retry_that_invalidates_the_evidence_it_was_given_on() {
        let mut db = database();
        let made = with_criteria(&db, "p1", &["uno"]);
        claim_in(&mut db, "f1", 1, 1, "met", "", &texts(&["report.md"]), &[], &seen()).unwrap();
        rv(&mut db, "p1", &made[0].id, "met", "revisado").unwrap();
        assert_eq!(view2(&db, &seen(), 1)["criteria"][0]["status"], "met");
        // The step is retried: the statement and the file it named belong to a discarded attempt.
        retry(&db);
        let v = view2(&db, &seen(), 2);
        let c = &v["criteria"][0];
        assert_eq!((c["status"].as_str(), c["review"]["stale"].as_bool(), c["review"]["staleReason"].as_str(), c["review"]["verdict"].as_str()), (Some("pending"), Some(true), Some("evidenceChanged"), Some("met")), "{c}");
        assert_eq!(v["summary"]["met"], 0);
        // A new review on the new evidence is current again, and the earlier verdict is kept with the reason it ended.
        claim_in(&mut db, "f1", 1, 1, "met", "otra vez", &texts(&["report.md"]), &[], &seen()).unwrap();
        let mut attempts = HashMap::from([(1, 2), (2, 1)]);
        let fp = fingerprint_in(&db, "p1", &made[0].id, &seen()).unwrap();
        assert_ne!(fp, c["evidenceFingerprint"].as_str().unwrap());
        review_in(&mut db, "p1", &made[0].id, "met", "de nuevo", Some(&fp), &seen()).unwrap();
        attempts.insert(2, 1);
        let v = view_in(&db, "p1", &seen(), &attempts, &HashMap::new()).unwrap();
        assert_eq!(v["criteria"][0]["status"], "met");
        assert_eq!(v["criteria"][0]["history"].as_array().unwrap().len(), 1);
        assert_eq!((v["criteria"][0]["history"][0]["verdict"].as_str(), v["criteria"][0]["history"][0]["note"].as_str(), v["criteria"][0]["history"][0]["endedReason"].as_str()), (Some("met"), Some("revisado"), Some("evidenceChanged")));
    }

    #[test]
    fn deleted_evidence_and_new_evidence_invalidate_a_review_but_changes_of_other_criteria_do_not() {
        let mut db = database();
        let made = with_criteria(&db, "p1", &["uno", "dos"]);
        claim_in(&mut db, "f1", 1, 1, "met", "", &texts(&["report.md"]), &texts(&["npm test"]), &seen()).unwrap();
        rv(&mut db, "p1", &made[0].id, "met", "").unwrap();
        rv(&mut db, "p1", &made[1].id, "not_met", "").unwrap();
        let status = |v: &Value, i: usize| v["criteria"][i]["status"].as_str().unwrap().to_owned();
        // Evidence of ANOTHER criterion changes: this review stays current.
        claim_in(&mut db, "f1", 1, 2, "met", "ahora sí", &[], &[], &seen()).unwrap();
        let v = view2(&db, &seen(), 1);
        assert_eq!((status(&v, 0), status(&v, 1)), ("met".into(), "pending".into()), "criterion 2 got a new statement after its review; criterion 1 is untouched");
        assert_eq!(v["criteria"][1]["review"]["staleReason"], "evidenceChanged");
        // The command run is no longer recorded: a deleted fact invalidates criterion 1.
        let mut gone = seen(); gone.commands.clear();
        assert_eq!(status(&view2(&db, &gone, 1), 0), "pending");
        // The file change is undone: same.
        let mut undone = seen(); undone.files[0].undone = true;
        let v = view2(&db, &undone, 1);
        assert_eq!((status(&v, 0), v["criteria"][0]["review"]["staleReason"].as_str()), ("pending".into(), Some("evidenceChanged")));
        // Retrying a step that never touched a criterion (no statement of it) changes nothing for it.
        let mut db2 = database();
        let m2 = with_criteria(&db2, "p1", &["solo"]);
        rv(&mut db2, "p1", &m2[0].id, "met", "sin evidencia").unwrap();
        retry(&db2);
        assert_eq!(view2(&db2, &seen(), 2)["criteria"][0]["status"], "met", "no statement, no fact: the retry is unrelated to this criterion");
        // Evidence that was already stale going away is not a change either.
        let mut db3 = database();
        let m3 = with_criteria(&db3, "p1", &["tres"]);
        claim_in(&mut db3, "f1", 1, 1, "met", "", &texts(&["report.md"]), &[], &seen()).unwrap();
        retry(&db3);
        rv(&mut db3, "p1", &m3[0].id, "met", "").unwrap();
        let before = view2(&db3, &seen(), 2)["criteria"][0]["status"].as_str().unwrap().to_owned();
        let mut undone = seen(); undone.files[0].undone = true;
        assert_eq!((before.as_str(), view2(&db3, &undone, 2)["criteria"][0]["status"].as_str().unwrap()), ("met", "met"));
    }

    #[test]
    fn a_review_made_on_evidence_that_changed_meanwhile_is_refused_and_stores_nothing() {
        let mut db = database();
        let made = with_criteria(&db, "p1", &["uno"]);
        claim_in(&mut db, "f1", 1, 1, "met", "", &texts(&["report.md"]), &[], &seen()).unwrap();
        // The user's screen shows this evidence...
        let shown = fingerprint_in(&db, "p1", &made[0].id, &seen()).unwrap();
        // ...and before the click the agent states something else (or the step is retried).
        claim_in(&mut db, "f1", 1, 1, "not_met", "cambié de idea", &[], &[], &seen()).unwrap();
        assert_eq!(review_in(&mut db, "p1", &made[0].id, "met", "", Some(&shown), &seen()).unwrap_err().to_string(), "acceptance.evidenceChanged");
        let rows: i64 = db.query_row("SELECT (SELECT COUNT(*) FROM acceptance_reviews) + (SELECT COUNT(*) FROM acceptance_review_history)", [], |r| r.get(0)).unwrap();
        assert_eq!(rows, 0, "nothing was stored");
        // Same when the file change was undone after the screen was drawn.
        claim_in(&mut db, "f1", 1, 1, "met", "con archivo", &texts(&["report.md"]), &[], &seen()).unwrap();
        let mut undone = seen(); undone.files[0].undone = true;
        let fresh = fingerprint_in(&db, "p1", &made[0].id, &seen()).unwrap();
        assert_eq!(review_in(&mut db, "p1", &made[0].id, "met", "", Some(&fresh), &undone).unwrap_err().to_string(), "acceptance.evidenceChanged");
        assert_eq!(review_in(&mut db, "p1", &made[0].id, "met", "", None, &seen()).unwrap_err().to_string(), "acceptance.fingerprintRequired");
        // Resetting to pending never needs the fingerprint, and the history says why each verdict ended.
        review_in(&mut db, "p1", &made[0].id, "met", "a", Some(&fresh), &seen()).unwrap();
        review_in(&mut db, "p1", &made[0].id, "not_met", "b", Some(&fresh), &seen()).unwrap();
        review_in(&mut db, "p1", &made[0].id, "pending", "", None, &seen()).unwrap();
        let v = view2(&db, &seen(), 1);
        let h = v["criteria"][0]["history"].as_array().unwrap();
        assert_eq!(h.iter().map(|x| (x["verdict"].as_str().unwrap(), x["endedReason"].as_str().unwrap())).collect::<Vec<_>>(), vec![("notMet", "reset"), ("met", "replaced")], "newest first");
        assert!(v["criteria"][0]["review"].is_null());
        // The cascade removes the history too.
        db.execute("DELETE FROM plans WHERE id='p1'", []).unwrap();
        assert_eq!(db.query_row("SELECT COUNT(*) FROM acceptance_review_history", [], |r| r.get::<_, i64>(0)).unwrap(), 0);
    }
}
