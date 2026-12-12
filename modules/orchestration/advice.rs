//! Advice of the planning coordinator about redundant agents (rules R2 and R3 of the research in the project notes).
//!
//! ADVISORY ONLY. The app, not a model, finds a *group*: two or more active agents of a department with the same provider,
//! model, effort and guardrails that never work in the same stage (the same stage is real parallel work, a legitimate
//! reason) and that therefore differ, at most, in their instructions. The user sees a notice in the plan card, labelled as
//! a judgment (no source measures this case), and decides:
//!  - "Don't warn about this" keeps the group's signature in `coordinator_advice`; the notice comes back only when the group
//!    changes (an agent joins or leaves, or provider, model, effort or guardrails change), never for edited instructions.
//!  - Apply (only after the user confirms a preview) creates ONE agent that keeps the group's configuration and skills,
//!    turns each old agent's instructions into a skill of the new agent, and takes the old agents out of the flow (they stay
//!    in the department, inactive, with their chats and folders). Nothing is ever deleted.
//!  - Undo restores the previous stages and sends the created agent to the restorable trash of phase E.
//! Nothing here runs by itself: detection only reads, and Apply, Undo and Dismiss are explicit user actions that no
//! automatic mode (auto plan, inbound MCP) can reach. Every change is logged in the Output panel and in `advice_changes`.
use super::*;
use rusqlite::{Connection, OptionalExtension, params};
use serde::Serialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::io;
use std::path::Path;

fn code(c: &str) -> io::Error { io::Error::other(format!("advice.{c}")) }
fn db_err(e: rusqlite::Error) -> io::Error { io::Error::other(e) }

/// Source shown with the notice (Anthropic's article about Agent Skills).
const SOURCE_URL: &str = "https://www.anthropic.com/engineering/equipping-agents-for-the-real-world-with-agent-skills";
/// Longest description of a skill made from an old agent's instructions.
const ROLE_DESCRIPTION_CHARS: usize = 200;

/// Plain tables guarded by their own existence, NOT a schema version (an older build opens the database and never reads them).
pub(super) fn ensure_advice(db: &Connection) -> io::Result<()> {
    db.execute_batch("CREATE TABLE IF NOT EXISTS coordinator_advice (
            department_id TEXT NOT NULL REFERENCES departments(id) ON DELETE CASCADE,
            signature TEXT NOT NULL,
            rule TEXT NOT NULL,
            created_at INTEGER NOT NULL,
            PRIMARY KEY(department_id, signature)
        );
        CREATE TABLE IF NOT EXISTS advice_changes (
            id TEXT PRIMARY KEY,
            department_id TEXT NOT NULL,
            signature TEXT NOT NULL,
            created_at INTEGER NOT NULL,
            undone_at INTEGER,
            before TEXT NOT NULL,
            after TEXT NOT NULL
        );
        CREATE INDEX IF NOT EXISTS advice_changes_by_department ON advice_changes(department_id, created_at);").map_err(db_err)
}

// ---------------------------------------------------------------------------------------------------------------
// Detection (pure reads)

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub(super) struct Member { pub id: String, pub name: String, pub stage: i64 }
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Group {
    pub rule: &'static str,
    /// Always "judgment": no published source measures this case.
    pub label: &'static str,
    pub signature: String,
    pub provider: String,
    pub model: Option<String>,
    pub effort: Option<String>,
    pub members: Vec<Member>,
    pub source: &'static str,
}

type ConfigKey = (String, String, String, Vec<String>);

fn hash_signature(ids: &[String], key: &ConfigKey) -> String {
    let mut ids = ids.to_vec();
    ids.sort();
    let mut h = Sha256::new();
    h.update(format!("R3|{}|{}|{}|{}|{}", ids.join(","), key.0, key.1, key.2, key.3.join("\u{1f}")));
    h.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

fn dismissed_in(db: &Connection, department: &str) -> io::Result<Vec<String>> {
    let mut q = db.prepare("SELECT signature FROM coordinator_advice WHERE department_id=?1").map_err(db_err)?;
    let rows = q.query_map([department], |r| r.get::<_, String>(0)).map_err(db_err)?;
    rows.collect::<rusqlite::Result<Vec<_>>>().map_err(db_err)
}

/// Groups of redundant agents among the ACTIVE agents of the department (never the coordinator), without the groups
/// the user chose to keep. R2: agents that differ in provider, model, effort or guardrails never end up together.
pub(super) fn detect_in(db: &Connection, department: &str) -> io::Result<Vec<Group>> {
    let mut buckets: Vec<(ConfigKey, Vec<Member>)> = Vec::new();
    for e in flow_store::active_in(db, department)? {
        let agent = chat_storage::find_agent(db, &e.agent_id)?;
        let mut rules = guardrail_store::active_in(db, guardrail_store::Scope::Agent(&agent.id))?;
        rules.sort();
        let key = (agent.provider.clone(), agent.default_model.clone().unwrap_or_default(), agent.default_effort.clone().unwrap_or_default(), rules);
        let member = Member { id: e.agent_id, name: e.name, stage: e.stage.unwrap_or(0) };
        match buckets.iter_mut().find(|(k, _)| *k == key) { Some((_, v)) => v.push(member), None => buckets.push((key, vec![member])) }
    }
    let dismissed = dismissed_in(db, department)?;
    let mut out = Vec::new();
    for (key, members) in buckets {
        // Agents that share a stage with another agent of the same configuration work at the same time: not redundant.
        let apart: Vec<Member> = members.iter().filter(|m| members.iter().filter(|o| o.stage == m.stage).count() == 1).cloned().collect();
        if apart.len() < 2 { continue; }
        let signature = hash_signature(&apart.iter().map(|m| m.id.clone()).collect::<Vec<_>>(), &key);
        if dismissed.contains(&signature) { continue; }
        out.push(Group { rule: "R3", label: "judgment", signature, provider: key.0.clone(),
            model: Some(key.1.clone()).filter(|m| !m.is_empty()), effort: Some(key.2.clone()).filter(|m| !m.is_empty()), members: apart, source: SOURCE_URL });
    }
    Ok(out)
}

/// Records that the user wants to keep this group as it is ("Don't warn about this").
pub(super) fn dismiss_in(db: &Connection, department: &str, signature: &str, now: i64) -> io::Result<()> {
    if signature.len() != 64 || !signature.bytes().all(|b| b.is_ascii_hexdigit()) { return Err(code("invalidRequest")); }
    let exists: bool = db.query_row("SELECT EXISTS(SELECT 1 FROM departments WHERE id=?1)", [department], |r| r.get(0)).map_err(db_err)?;
    if !exists { return Err(code("departmentNotFound")); }
    db.execute("INSERT OR IGNORE INTO coordinator_advice(department_id, signature, rule, created_at) VALUES(?1,?2,'R3',?3)", params![department, signature, now]).map_err(db_err)?;
    Ok(())
}

/// What the UI needs: the notices and the changes the user can still undo (newest first, at most three).
pub(super) fn state_in(db: &Connection, department: &str) -> io::Result<Value> {
    let locked = flow_store::unfinished_in(db, department)?.is_some();
    let mut q = db.prepare("SELECT id, created_at, after FROM advice_changes WHERE department_id=?1 AND undone_at IS NULL ORDER BY created_at DESC, rowid DESC LIMIT 3").map_err(db_err)?;
    let changes: Vec<Value> = q.query_map([department], |r| {
        let after: String = r.get(2)?;
        let after: Value = serde_json::from_str(&after).unwrap_or(Value::Null);
        Ok(json!({"id": r.get::<_, String>(0)?, "createdAt": r.get::<_, i64>(1)?, "agentName": after["agentName"], "deactivated": after["deactivated"]}))
    }).map_err(db_err)?.collect::<rusqlite::Result<_>>().map_err(db_err)?;
    Ok(json!({"groups": detect_in(db, department)?, "changes": changes, "locked": locked}))
}

// ---------------------------------------------------------------------------------------------------------------
// Preview and Apply

/// The stages of the department's flow as agent ids.
fn stages_of(db: &Connection, department: &str) -> io::Result<Vec<Vec<String>>> {
    let mut out: Vec<Vec<String>> = Vec::new();
    let mut last = None;
    for e in flow_store::active_in(db, department)? {
        if last != e.stage { out.push(Vec::new()); last = e.stage; }
        out.last_mut().expect("just pushed").push(e.agent_id);
    }
    Ok(out)
}

/// A skill name for an old agent's role: lowercase ASCII letters, digits and single hyphens (accents are dropped).
fn role_skill_name(agent_name: &str, taken: &[String]) -> String {
    let mut base = String::new();
    for c in agent_name.to_lowercase().chars() {
        if c.is_ascii_alphanumeric() { base.push(c); } else if !base.ends_with('-') { base.push('-'); }
    }
    let base = base.trim_matches('-').chars().take(40).collect::<String>();
    let base = base.trim_matches('-').to_owned();
    let base = if base.is_empty() { "role".to_owned() } else { base };
    let mut name = base.clone();
    let mut n = 2;
    while taken.contains(&name) { name = format!("{base}-{n}"); n += 1; }
    name
}

fn first_line(text: &str) -> String {
    text.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("").chars().take(ROLE_DESCRIPTION_CHARS).collect()
}

/// The consolidated agent's own instructions: short, pointing to the skills that hold each former role.
fn consolidated_instructions(names: &[String], skills: &[String], language: &str) -> String {
    let (n, s) = (names.join(", "), skills.join(", "));
    if language == "en" { format!("You combine the roles of {n}. The instructions of each former role are in a skill of yours ({s}): use the skill that matches the task and follow it.") }
    else { format!("Reúnes los roles de {n}. Las instrucciones de cada rol anterior están en una skill tuya ({s}): usa la skill que corresponda a la tarea y síguela.") }
}

/// The skills the agent has now (default budget; only names and origin are read).
fn own_skills(root: &Path, agent: &str) -> io::Result<skill_store::AgentSkills> {
    skill_store::agent_skills_planned(root, agent, &skill_store::SkillContext::default(), skill_catalog::SkillsBudget::default())
}

struct Role { agent: chat_storage::DepartmentAgent, skill: Option<(String, String, String)> }

/// One skill per old agent that has instructions; names are unique and never clash with the skills the new agent inherits.
fn roles_in(db: &Connection, root: &Path, group: &Group) -> io::Result<(Vec<Role>, Vec<(String, String)>)> {
    let first = &group.members[0].id;
    let mut taken: Vec<String> = own_skills(root, first)?.skills.iter().map(|s| s.name.clone()).collect();
    let mut own: Vec<(String, String)> = Vec::new(); // (from agent, skill) inherited from the others, best effort
    let mut roles = Vec::new();
    for (i, m) in group.members.iter().enumerate() {
        let agent = chat_storage::find_agent(db, &m.id)?;
        if i > 0 {
            for s in own_skills(root, &agent.id)?.skills.into_iter().filter(|s| matches!(s.origin, skill_catalog::SkillOrigin::Agent)) {
                if !taken.contains(&s.name) { taken.push(s.name.clone()); own.push((agent.name.clone(), s.name)); }
            }
        }
        let body = agent.instructions.trim().to_owned();
        let skill = if body.is_empty() { None } else { let name = role_skill_name(&agent.name, &taken); taken.push(name.clone()); Some((name, first_line(&body), body)) };
        roles.push(Role { agent, skill });
    }
    Ok((roles, own))
}

fn suggested_name(db: &Connection, department: &str, group: &Group) -> io::Result<String> {
    let base: String = group.members.iter().map(|m| m.name.as_str()).collect::<Vec<_>>().join("-").chars().take(21).collect();
    let base = base.trim_matches([' ', '-', '_']).to_owned();
    let mut name = base.clone();
    let mut n = 2;
    while chat_storage::name_taken(db, Some(department), &name)? { name = format!("{base}-{n}"); n += 1; }
    Ok(name)
}

fn group_of(db: &Connection, department: &str, signature: &str) -> io::Result<Group> {
    detect_in(db, department)?.into_iter().find(|g| g.signature == signature).ok_or_else(|| code("stale"))
}

/// What Apply would do, for the user to read before confirming. Changes nothing.
pub(super) fn preview_in(db: &Connection, root: &Path, department: &str, signature: &str, language: &str) -> io::Result<Value> {
    let group = group_of(db, department, signature)?;
    let (roles, own) = roles_in(db, root, &group)?;
    let name = suggested_name(db, department, &group)?;
    let skill_names: Vec<String> = roles.iter().filter_map(|r| r.skill.as_ref().map(|s| s.0.clone())).collect();
    let names: Vec<String> = roles.iter().map(|r| r.agent.name.clone()).collect();
    let before = stages_of(db, department)?;
    let label = |id: &str| group.members.iter().find(|m| m.id == id).map(|m| m.name.clone()).or_else(|| chat_storage::find_agent(db, id).ok().map(|a| a.name)).unwrap_or_default();
    let after = new_stages(&before, &group, "\u{0}new");
    let show = |stages: &[Vec<String>], new_name: &str| -> Vec<Vec<String>> { stages.iter().map(|s| s.iter().map(|id| if id == "\u{0}new" { new_name.to_owned() } else { label(id) }).collect()).collect() };
    Ok(json!({"signature": signature, "name": name, "provider": group.provider, "model": group.model, "effort": group.effort,
        "instructions": consolidated_instructions(&names, &skill_names, language),
        "roleSkills": roles.iter().filter_map(|r| r.skill.as_ref().map(|s| json!({"from": r.agent.name, "name": s.0, "description": s.1, "chars": s.2.chars().count()}))).collect::<Vec<_>>(),
        "inheritedSkills": own.iter().map(|(from, name)| json!({"from": from, "name": name})).collect::<Vec<_>>(),
        "deactivate": names, "stagesBefore": show(&before, ""), "stagesAfter": show(&after, &name),
        "locked": flow_store::unfinished_in(db, department)?.is_some()}))
}

/// The stages with the first member's place taken by the new agent and the other members out.
fn new_stages(stages: &[Vec<String>], group: &Group, new_id: &str) -> Vec<Vec<String>> {
    let ids: Vec<&str> = group.members.iter().map(|m| m.id.as_str()).collect();
    let mut placed = false;
    stages.iter().map(|s| s.iter().filter_map(|id| {
        if !ids.contains(&id.as_str()) { return Some(id.clone()); }
        if placed { None } else { placed = true; Some(new_id.to_owned()) }
    }).collect::<Vec<_>>()).filter(|s: &Vec<String>| !s.is_empty()).collect()
}

/// Puts the created agent in the restorable trash (phase E). Used to undo and to roll back a failed Apply.
fn trash_agent(db: &mut Connection, root: &Path, id: &str) -> io::Result<()> { agent_deletion::delete_in(db, root, id, 0).map(|_| ()) }

/// Applies the advice after the user confirmed the preview: creates the consolidated agent, then moves the flow to it. If a step
/// fails the created agent goes to the trash and the flow is as it was.
pub(super) fn apply_in(db: &mut Connection, root: &Path, department: &str, signature: &str, name: &str, language: &str, now: i64) -> io::Result<Value> {
    if flow_store::unfinished_in(db, department)?.is_some() { return Err(io::Error::other("flow.locked")); }
    let group = group_of(db, department, signature)?;
    let (roles, own) = roles_in(db, root, &group)?;
    let name = chat_storage::clean_agent_name(name);
    let before = stages_of(db, department)?;
    let first = &group.members[0].id;
    // The copy keeps provider, model, effort, guardrails and the first agent's own skills; the name is checked there.
    let created = chat_storage::duplicate_agent_with_skills_in(db, Some(root), first, Some(department), Some(&name)).map_err(|e| match e.to_string().as_str() {
        "Agent name already exists there" => code("nameTaken"), "Invalid agent name" => code("invalidName"), _ => e })?;
    let result = (|| -> io::Result<Vec<String>> {
        let skill_names: Vec<String> = roles.iter().filter_map(|r| r.skill.as_ref().map(|s| s.0.clone())).collect();
        let names: Vec<String> = roles.iter().map(|r| r.agent.name.clone()).collect();
        chat_storage::set_agent_instructions_in(db, &created.id, &consolidated_instructions(&names, &skill_names, language))?;
        let mut skipped = Vec::new();
        for (from, skill) in &own {
            let from_id = &roles.iter().find(|r| &r.agent.name == from).ok_or_else(|| code("stale"))?.agent.id;
            if skill_store::copy_between_in(root, skill_store::Owner::Agent(from_id), skill, skill_store::Owner::Agent(&created.id)).is_err() { skipped.push(skill.clone()); }
        }
        for r in &roles {
            if let Some((skill, description, body)) = &r.skill {
                skill_store::create_in(root, skill_store::Owner::Agent(&created.id), &skill_store::SkillInput { name: skill.clone(), description: description.clone(), body: body.clone() })?;
            }
        }
        flow_store::set_stages_in(db, department, &new_stages(&before, &group, &created.id))?;
        Ok(skipped)
    })();
    let skipped = match result {
        Ok(s) => s,
        Err(e) => { let _ = trash_agent(db, root, &created.id); return Err(e); }
    };
    let after = stages_of(db, department)?;
    let id = uuid::Uuid::new_v4().to_string();
    let deactivated: Vec<Value> = group.members.iter().map(|m| json!({"id": m.id, "name": m.name})).collect();
    db.execute("INSERT INTO advice_changes(id, department_id, signature, created_at, before, after) VALUES(?1,?2,?3,?4,?5,?6)",
        params![id, department, signature, now, json!({"stages": before}).to_string(), json!({"stages": after, "agentId": created.id, "agentName": created.name, "deactivated": deactivated}).to_string()]).map_err(db_err)?;
    Ok(json!({"changeId": id, "agentId": created.id, "agentName": created.name, "skippedSkills": skipped}))
}

/// Undoes a change: the stages go back to what they were and the created agent goes to the trash (restorable). Refused
/// while a flow is unfinished and when the user changed the flow since (nothing is overwritten silently).
pub(super) fn undo_in(db: &mut Connection, root: &Path, change: &str, now: i64) -> io::Result<Value> {
    let (department, undone, before, after): (String, Option<i64>, String, String) = db.query_row("SELECT department_id, undone_at, before, after FROM advice_changes WHERE id=?1", [change], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
        .optional().map_err(db_err)?.ok_or_else(|| code("changeNotFound"))?;
    if undone.is_some() { return Err(code("alreadyUndone")); }
    if flow_store::unfinished_in(db, &department)?.is_some() { return Err(io::Error::other("flow.locked")); }
    let (before, after): (Value, Value) = (serde_json::from_str(&before).map_err(io::Error::other)?, serde_json::from_str(&after).map_err(io::Error::other)?);
    let stages = |v: &Value| -> Vec<Vec<String>> { serde_json::from_value(v["stages"].clone()).unwrap_or_default() };
    if stages_of(db, &department)? != stages(&after) { return Err(code("undoChanged")); }
    flow_store::set_stages_in(db, &department, &stages(&before))?;
    // The old agents are back. The created agent is trashed (if that fails it stays in the department, inactive).
    let agent = after["agentId"].as_str().unwrap_or_default().to_owned();
    let trashed = trash_agent(db, root, &agent).is_ok();
    db.execute("UPDATE advice_changes SET undone_at=?2 WHERE id=?1", params![change, now]).map_err(db_err)?;
    Ok(json!({"departmentId": department, "agentTrashed": trashed}))
}

/// Entries of the Output panel (no instructions or names of files, only what happened).
pub(super) fn report(department: &str, kind: &str, level: &'static str, detail: String) {
    agent_output::push(agent_output::Event::new("plan", kind, level).department(department.to_owned()).detail(detail));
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
              ('a','d1','ana','claude','m1','Eres la investigadora.\nBusca fuentes.',1,1),
              ('b','d1','beto','claude','m1','Escribes el informe.',2,2),
              ('c','d1','caro','codex',NULL,'Revisas.',3,3),
              ('k','d1','coord','claude','m1','Planifica.',NULL,NULL);
            UPDATE agents SET is_coordinator=1 WHERE id='k';").unwrap();
        db
    }
    fn tmp() -> std::path::PathBuf { let p = std::env::temp_dir().join(format!("advice-{}", uuid::Uuid::new_v4())); std::fs::create_dir_all(&p).unwrap(); p }
    fn ids(g: &Group) -> Vec<String> { g.members.iter().map(|m| m.id.clone()).collect() }

    #[test]
    fn two_agents_with_the_same_configuration_in_different_stages_are_a_group_labelled_as_judgment() {
        let db = database();
        let groups = detect_in(&db, "d1").unwrap();
        assert_eq!(groups.len(), 1);
        assert_eq!((ids(&groups[0]), groups[0].rule, groups[0].label), (vec!["a".to_owned(), "b".to_owned()], "R3", "judgment"));
        assert_eq!(groups[0].signature.len(), 64);
    }

    #[test]
    fn a_different_provider_model_effort_or_guardrails_never_makes_a_group() {
        let db = database();
        db.execute("UPDATE agents SET default_model='m2' WHERE id='b'", []).unwrap();
        assert!(detect_in(&db, "d1").unwrap().is_empty(), "model");
        db.execute("UPDATE agents SET default_model='m1', provider='codex' WHERE id='b'", []).unwrap();
        assert!(detect_in(&db, "d1").unwrap().is_empty(), "provider");
        db.execute("UPDATE agents SET provider='claude', default_effort='high' WHERE id='b'", []).unwrap();
        assert!(detect_in(&db, "d1").unwrap().is_empty(), "effort");
        db.execute("UPDATE agents SET default_effort=NULL WHERE id='b'", []).unwrap();
        assert_eq!(detect_in(&db, "d1").unwrap().len(), 1);
        let mut db = db;
        guardrail_store::set_in(&mut db, guardrail_store::Scope::Agent("a"), &[guardrail_store::RuleInput { text: "Nunca borres".into(), enabled: true }]).unwrap();
        assert!(detect_in(&db, "d1").unwrap().is_empty(), "guardrails");
        guardrail_store::set_in(&mut db, guardrail_store::Scope::Agent("b"), &[guardrail_store::RuleInput { text: "Nunca borres".into(), enabled: true }]).unwrap();
        assert_eq!(detect_in(&db, "d1").unwrap().len(), 1, "same guardrails again");
    }

    #[test]
    fn agents_in_the_same_stage_work_in_parallel_and_are_not_flagged_and_inactive_ones_or_the_coordinator_never_count() {
        let mut db = database();
        db.execute("UPDATE agents SET flow_stage=1 WHERE id='b'", []).unwrap();
        assert!(detect_in(&db, "d1").unwrap().is_empty());
        db.execute("UPDATE agents SET flow_stage=2, flow_position=NULL WHERE id='b'", []).unwrap();
        assert!(detect_in(&db, "d1").unwrap().is_empty(), "inactive");
        flow_store::set_stages_in(&mut db, "d1", &[vec!["a".into()], vec!["b".into()]]).unwrap();
        assert_eq!(detect_in(&db, "d1").unwrap().len(), 1, "the coordinator (same configuration) is never part of a group");
        assert!(!ids(&detect_in(&db, "d1").unwrap()[0]).contains(&"k".to_owned()));
    }

    #[test]
    fn dismissing_hides_the_group_until_it_changes_and_edited_instructions_do_not_change_it() {
        let db = database();
        let g = detect_in(&db, "d1").unwrap().remove(0);
        dismiss_in(&db, "d1", &g.signature, 1).unwrap();
        assert!(detect_in(&db, "d1").unwrap().is_empty());
        db.execute("UPDATE agents SET instructions='Otra cosa' WHERE id='a'", []).unwrap();
        assert!(detect_in(&db, "d1").unwrap().is_empty(), "text edits are not a notable change");
        db.execute("INSERT INTO agents(id,department_id,name,provider,default_model,flow_position,flow_stage) VALUES('e','d1','eva','claude','m1',4,4)", []).unwrap();
        let again = detect_in(&db, "d1").unwrap();
        assert_eq!(again.len(), 1, "a third agent joined: the group changed");
        assert_ne!(again[0].signature, g.signature);
        assert_eq!(dismiss_in(&db, "d1", "xyz", 1).unwrap_err().to_string(), "advice.invalidRequest");
    }

    #[test]
    fn the_preview_changes_nothing_and_names_what_would_happen() {
        let db = database();
        let g = detect_in(&db, "d1").unwrap().remove(0);
        let p = preview_in(&db, &tmp(), "d1", &g.signature, "en").unwrap();
        assert_eq!(p["name"], "ana-beto");
        assert_eq!(p["roleSkills"].as_array().unwrap().len(), 2);
        assert_eq!(p["roleSkills"][0]["name"], "ana");
        assert_eq!(p["roleSkills"][0]["description"], "Eres la investigadora.");
        assert_eq!(p["deactivate"], json!(["ana", "beto"]));
        assert_eq!(p["stagesAfter"], json!([["ana-beto"], ["caro"]]));
        assert_eq!(db.query_row("SELECT COUNT(*) FROM agents", [], |r| r.get::<_, i64>(0)).unwrap(), 4);
        assert_eq!(preview_in(&db, &tmp(), "d1", &"0".repeat(64), "en").unwrap_err().to_string(), "advice.stale");
    }

    #[test]
    fn apply_creates_one_agent_with_skills_takes_the_old_ones_out_of_the_flow_and_deletes_nothing() {
        let mut db = database();
        let root = tmp();
        let g = detect_in(&db, "d1").unwrap().remove(0);
        let done = apply_in(&mut db, &root, "d1", &g.signature, "equipo", "es", 5).unwrap();
        let new_id = done["agentId"].as_str().unwrap().to_owned();
        let agent = chat_storage::find_agent(&db, &new_id).unwrap();
        assert_eq!((agent.provider.as_str(), agent.default_model.as_deref(), agent.department_id.as_deref()), ("claude", Some("m1"), Some("d1")));
        assert!(agent.instructions.contains("ana, beto") && agent.instructions.contains("Reúnes"));
        let skills: Vec<String> = own_skills(&root, &new_id).unwrap().skills.into_iter().map(|s| s.name).collect();
        assert!(skills.contains(&"ana".to_owned()) && skills.contains(&"beto".to_owned()), "{skills:?}");
        assert_eq!(stages_of(&db, "d1").unwrap(), vec![vec![new_id.clone()], vec!["c".to_owned()]]);
        for old in ["a", "b"] {
            let a = chat_storage::find_agent(&db, old).unwrap();
            assert_eq!((a.flow_position, a.department_id.as_deref(), a.enabled), (None, Some("d1"), true), "{old} stays in the department, inactive");
        }
        assert!(detect_in(&db, "d1").unwrap().is_empty(), "the group is gone");
        assert_eq!(state_in(&db, "d1").unwrap()["changes"].as_array().unwrap().len(), 1);
    }

    #[test]
    fn apply_is_refused_while_a_flow_is_unfinished_and_when_the_group_changed_and_never_leaves_the_flow_empty() {
        let mut db = database();
        let root = tmp();
        let g = detect_in(&db, "d1").unwrap().remove(0);
        db.execute("INSERT INTO flows(id,department_id,conversation_id,mode,language,request,status) VALUES('f','d1','g1','simulated','es','x','running')", []).unwrap();
        assert_eq!(apply_in(&mut db, &root, "d1", &g.signature, "equipo", "es", 1).unwrap_err().to_string(), "flow.locked");
        db.execute("UPDATE flows SET status='done'", []).unwrap();
        assert_eq!(apply_in(&mut db, &root, "d1", &"1".repeat(64), "equipo", "es", 1).unwrap_err().to_string(), "advice.stale");
        // Only the group in the flow: after Apply the flow has exactly the new agent.
        db.execute("UPDATE agents SET flow_position=NULL, flow_stage=NULL WHERE id='c'", []).unwrap();
        let g = detect_in(&db, "d1").unwrap().remove(0);
        let done = apply_in(&mut db, &root, "d1", &g.signature, "solo", "en", 2).unwrap();
        assert_eq!(stages_of(&db, "d1").unwrap(), vec![vec![done["agentId"].as_str().unwrap().to_owned()]]);
        // A name that is taken fails before anything changes.
        let before = db.query_row("SELECT COUNT(*) FROM agents", [], |r| r.get::<_, i64>(0)).unwrap();
        flow_store::set_stages_in(&mut db, "d1", &[vec!["a".into()], vec!["b".into()]]).unwrap();
        let g = detect_in(&db, "d1").unwrap().remove(0);
        assert_eq!(apply_in(&mut db, &root, "d1", &g.signature, "caro", "en", 3).unwrap_err().to_string(), "advice.nameTaken");
        assert_eq!(db.query_row("SELECT COUNT(*) FROM agents", [], |r| r.get::<_, i64>(0)).unwrap(), before);
    }

    #[test]
    fn undo_restores_the_stages_and_trashes_the_created_agent_and_refuses_when_the_flow_changed() {
        let mut db = database();
        let root = tmp();
        let before = stages_of(&db, "d1").unwrap();
        let g = detect_in(&db, "d1").unwrap().remove(0);
        let done = apply_in(&mut db, &root, "d1", &g.signature, "equipo", "es", 5).unwrap();
        let change = done["changeId"].as_str().unwrap().to_owned();
        // The user changed the flow after Apply: nothing is overwritten.
        let new_id = done["agentId"].as_str().unwrap().to_owned();
        flow_store::set_stages_in(&mut db, "d1", &[vec![new_id.clone()]]).unwrap();
        assert_eq!(undo_in(&mut db, &root, &change, 6).unwrap_err().to_string(), "advice.undoChanged");
        flow_store::set_stages_in(&mut db, "d1", &[vec![new_id.clone()], vec!["c".into()]]).unwrap();
        let out = undo_in(&mut db, &root, &change, 7).unwrap();
        assert_eq!(out["agentTrashed"], true);
        assert_eq!(stages_of(&db, "d1").unwrap(), before);
        assert!(chat_storage::find_agent(&db, &new_id).is_err(), "the created agent is in the restorable trash");
        assert_eq!(undo_in(&mut db, &root, &change, 8).unwrap_err().to_string(), "advice.alreadyUndone");
        assert!(state_in(&db, "d1").unwrap()["changes"].as_array().unwrap().is_empty());
    }

    #[test]
    fn detection_and_state_only_read() {
        let db = database();
        let count = |t: &str| db.query_row(&format!("SELECT COUNT(*) FROM {t}"), [], |r| r.get::<_, i64>(0)).unwrap();
        let (a, c) = (count("agents"), count("coordinator_advice"));
        state_in(&db, "d1").unwrap(); state_in(&db, "d1").unwrap();
        assert_eq!((count("agents"), count("coordinator_advice"), count("advice_changes")), (a, c, 0));
    }

    #[test]
    fn skill_names_are_plain_ascii_and_unique() {
        assert_eq!(role_skill_name("Investigadora Ñu", &[]), "investigadora-u");
        assert_eq!(role_skill_name("ana", &["ana".to_owned()]), "ana-2");
        assert_eq!(role_skill_name("¡¡", &[]), "role");
    }
}
