//! Guardrails (v1, GUIDANCE ONLY): short "always / never" rules the user keeps as a checklist, at two levels:
//! the department (applies to every agent in it) and the agent. They are written in the app only (no inbound MCP
//! tool can create or change them) and travel to the model at the END of the system text of every turn (see
//! `orchestration/data.rs::agent_text`), after the instructions and skills, so they are never cut by the skills
//! budget. They are labelled as guidance: the app does not enforce them. Enforced controls would be a later `kind`.
//!
//! Table `guardrails` (schema v18): one row per rule, `scope` 'department'|'agent', `owner_id` the department or
//! agent id (no foreign key: the owner is of either kind; deleting an agent copies its rules into the trash record
//! and restoring puts them back, see `agents-chat/deletion.rs`). The UI always saves the whole list of an owner.
//! Errors the UI translates are `guardrail.*` codes.
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use std::io;

/// Longest rule, in characters (Unicode scalar values, as the UI counts them).
pub(super) const MAX_RULE_CHARS: usize = 200;
/// Most rules at one level (department or agent), enabled or not.
pub(super) const MAX_RULES: usize = 20;
/// The only kind in v1. Stored so that enforced controls can be added later without another migration.
pub(super) const KIND_GUIDANCE: &str = "guidance";

fn db_err(e: rusqlite::Error) -> io::Error { io::Error::other(e) }
pub(super) fn err(code: &str) -> io::Error { io::Error::other(format!("guardrail.{code}")) }

/// Who owns a list of rules.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Scope<'a> { Department(&'a str), Agent(&'a str) }
impl Scope<'_> {
    fn parts(&self) -> (&'static str, &str) { match *self { Self::Department(id) => ("department", id), Self::Agent(id) => ("agent", id) } }
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub(super) struct Rule { pub id: String, pub kind: String, pub text: String, pub enabled: bool }

/// A rule as the UI sends it (the order of the list is the order of the rules).
#[derive(Debug, Clone, Deserialize)]
pub(super) struct RuleInput { pub text: String, #[serde(default = "yes")] pub enabled: bool }
fn yes() -> bool { true }

/// Body of a save: the whole list.
#[derive(Debug, Clone, Deserialize)]
pub(super) struct RulesInput { pub rules: Vec<RuleInput> }

/// The rules of an owner for the UI. For an agent, `department_rules` are its department's (read-only there).
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Guardrails {
    pub rules: Vec<Rule>,
    pub department_rules: Vec<Rule>,
    /// Enabled rules that go with every turn of this owner (the department's too, for an agent).
    pub active_rules: usize,
    /// Characters those rules add to every turn, header included (exactly what `prompt_block` produces).
    pub chars: usize,
}

/// Version 18: the guardrails table.
pub(super) fn migrate(db: &mut Connection) -> io::Result<()> {
    let version: i64 = db.pragma_query_value(None, "user_version", |r| r.get(0)).map_err(db_err)?;
    if version >= 18 { return Ok(()); }
    let tx = db.transaction().map_err(db_err)?;
    tx.execute_batch(&format!("
        CREATE TABLE IF NOT EXISTS guardrails (
            id TEXT PRIMARY KEY,
            scope TEXT NOT NULL CHECK(scope IN ('department','agent')),
            owner_id TEXT NOT NULL,
            position INTEGER NOT NULL CHECK(position >= 0),
            kind TEXT NOT NULL DEFAULT '{KIND_GUIDANCE}' CHECK(kind IN ('{KIND_GUIDANCE}')),
            text TEXT NOT NULL CHECK(length(text) BETWEEN 1 AND {MAX_RULE_CHARS}),
            enabled INTEGER NOT NULL DEFAULT 1 CHECK(enabled IN (0,1)),
            created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
            UNIQUE(scope, owner_id, position)
        );
        PRAGMA user_version=18;
    ")).map_err(db_err)?;
    tx.commit().map_err(db_err)
}

/// Cleans one rule: surrounding blank space is dropped; empty, over the limit or with any control character
/// (a rule is one line, so line breaks are refused too) is rejected. The text is data for the model, never run.
pub(super) fn clean_rule(raw: &str) -> io::Result<String> {
    let text = raw.trim();
    if text.is_empty() { return Err(err("empty")); }
    if text.chars().any(char::is_control) { return Err(err("invalid")); }
    if text.chars().count() > MAX_RULE_CHARS { return Err(err("tooLong")); }
    Ok(text.to_owned())
}

pub(super) fn list_in(db: &Connection, scope: Scope) -> io::Result<Vec<Rule>> {
    let (kind, owner) = scope.parts();
    let mut q = db.prepare("SELECT id,kind,text,enabled FROM guardrails WHERE scope=?1 AND owner_id=?2 ORDER BY position").map_err(db_err)?;
    let rows = q.query_map(params![kind, owner], |r| Ok(Rule { id: r.get(0)?, kind: r.get(1)?, text: r.get(2)?, enabled: r.get(3)? })).map_err(db_err)?;
    rows.collect::<rusqlite::Result<_>>().map_err(db_err)
}

/// Replaces the whole list of an owner (order, texts and switches) in one transaction. Nothing changes when any rule is invalid.
/// The owner must exist. Errors: `guardrail.empty|invalid|tooLong|tooMany|ownerNotFound`.
pub(super) fn set_in(db: &mut Connection, scope: Scope, rules: &[RuleInput]) -> io::Result<Vec<Rule>> {
    if rules.len() > MAX_RULES { return Err(err("tooMany")); }
    let cleaned: Vec<(String, bool)> = rules.iter().map(|r| clean_rule(&r.text).map(|t| (t, r.enabled))).collect::<io::Result<_>>()?;
    let (kind, owner) = scope.parts();
    let tx = db.transaction().map_err(db_err)?;
    let exists: bool = match scope {
        Scope::Department(id) => tx.query_row("SELECT EXISTS(SELECT 1 FROM departments WHERE id=?1)", [id], |r| r.get(0)),
        Scope::Agent(id) => tx.query_row("SELECT EXISTS(SELECT 1 FROM agents WHERE id=?1)", [id], |r| r.get(0)),
    }.map_err(db_err)?;
    if !exists { return Err(err("ownerNotFound")); }
    tx.execute("DELETE FROM guardrails WHERE scope=?1 AND owner_id=?2", params![kind, owner]).map_err(db_err)?;
    insert_all(&tx, scope, &cleaned)?;
    tx.commit().map_err(db_err)?;
    list_in(db, scope)
}

fn insert_all(db: &Connection, scope: Scope, rules: &[(String, bool)]) -> io::Result<()> {
    let (kind, owner) = scope.parts();
    for (position, (text, enabled)) in rules.iter().enumerate() {
        db.execute("INSERT INTO guardrails(id,scope,owner_id,position,kind,text,enabled) VALUES(?1,?2,?3,?4,?5,?6,?7)",
            params![uuid::Uuid::new_v4().to_string(), kind, owner, position as i64, KIND_GUIDANCE, text, enabled]).map_err(db_err)?;
    }
    Ok(())
}

/// Puts back the rules kept in a deleted agent's trash record (inside the caller's transaction). The record is a file
/// the user could have edited, so each rule is cleaned again and the ones that no longer fit the limits are dropped.
pub(super) fn restore_agent_in(db: &Connection, agent: &str, rules: &[(String, bool)]) -> io::Result<()> {
    let valid: Vec<(String, bool)> = rules.iter().filter_map(|(t, e)| clean_rule(t).ok().map(|t| (t, *e))).take(MAX_RULES).collect();
    insert_all(db, Scope::Agent(agent), &valid)
}

/// The texts of the enabled rules, in order.
pub(super) fn active_in(db: &Connection, scope: Scope) -> io::Result<Vec<String>> {
    Ok(list_in(db, scope)?.into_iter().filter(|r| r.enabled).map(|r| r.text).collect())
}

/// The rules a department's agent receives each turn: (department's, agent's), enabled only.
pub(super) fn active_for_agent_in(db: &Connection, agent: &str, department: Option<&str>) -> io::Result<(Vec<String>, Vec<String>)> {
    let department_rules = match department { Some(d) => active_in(db, Scope::Department(d))?, None => Vec::new() };
    Ok((department_rules, active_in(db, Scope::Agent(agent))?))
}
/// Same, opening the app database. A read failure never stops a turn: it is reported and the turn goes without rules.
pub(super) fn active_for_agent(agent: &str, department: Option<&str>) -> (Vec<String>, Vec<String>) {
    super::chat_storage::open_db().and_then(|db| active_for_agent_in(&db, agent, department)).unwrap_or_else(|e| {
        eprintln!("[sheansuke] No se pudieron leer las guardrails: {e}");
        (Vec::new(), Vec::new())
    })
}

/// Copies the rules of one agent to another (a duplicated agent keeps them, as independent rows).
pub(super) fn copy_agent_in(db: &Connection, from: &str, to: &str) -> io::Result<()> {
    for (position, rule) in list_in(db, Scope::Agent(from))?.iter().enumerate() {
        db.execute("INSERT INTO guardrails(id,scope,owner_id,position,kind,text,enabled) VALUES(?1,'agent',?2,?3,?4,?5,?6)",
            params![uuid::Uuid::new_v4().to_string(), to, position as i64, rule.kind, rule.text, rule.enabled]).map_err(db_err)?;
    }
    Ok(())
}

/// Removes every rule of an owner (the agent was deleted; a department that goes away would use this too).
pub(super) fn delete_owner_in(db: &Connection, scope: Scope) -> io::Result<()> {
    let (kind, owner) = scope.parts();
    db.execute("DELETE FROM guardrails WHERE scope=?1 AND owner_id=?2", params![kind, owner]).map_err(db_err)?;
    Ok(())
}

/// The heading of the block. Fixed text, so the counter can state exactly what a turn gains.
const INTRO: &str = "# Guardrails\nShort always/never rules written by the user. They are guidance for you, not controls enforced by the app: follow them in every turn unless they contradict the constraints of the current task (for example: tools are disabled or files must not be modified).";
const DEPARTMENT_HEADING: &str = "## Department rules (these take priority over agent rules on conflict)";
const AGENT_HEADING: &str = "## Agent rules";

fn plain(text: &str) -> String { text.chars().filter(|c| !c.is_control()).collect::<String>().trim().to_owned() }

/// The final block of the agent's system text, or None when there are no enabled rules. Pure text, no I/O.
pub(super) fn prompt_block(department_rules: &[String], agent_rules: &[String]) -> Option<String> {
    let list = |rules: &[String]| rules.iter().map(|r| plain(r)).filter(|r| !r.is_empty()).map(|r| format!("- {r}")).collect::<Vec<_>>().join("\n");
    let (department, agent) = (list(department_rules), list(agent_rules));
    if department.is_empty() && agent.is_empty() { return None; }
    let mut out = String::from(INTRO);
    if !department.is_empty() { out.push_str(&format!("\n\n{DEPARTMENT_HEADING}\n{department}")); }
    if !agent.is_empty() { out.push_str(&format!("\n\n{AGENT_HEADING}\n{agent}")); }
    Some(out)
}

/// What the UI shows for an owner. `chars` is the real size of the block (plus the "\n\n" that joins it to the rest).
pub(super) fn view_in(db: &Connection, scope: Scope) -> io::Result<Guardrails> {
    let rules = list_in(db, scope)?;
    let (department_rules, department_active, agent_active) = match scope {
        Scope::Department(id) => (Vec::new(), active_in(db, Scope::Department(id))?, Vec::new()),
        Scope::Agent(id) => {
            let department: Option<String> = db.query_row("SELECT department_id FROM agents WHERE id=?1", [id], |r| r.get(0)).map_err(|_| err("ownerNotFound"))?;
            match department { Some(d) => (list_in(db, Scope::Department(&d))?, active_in(db, Scope::Department(&d))?, active_in(db, Scope::Agent(id))?), None => (Vec::new(), Vec::new(), active_in(db, Scope::Agent(id))?) }
        }
    };
    let block = prompt_block(&department_active, &agent_active);
    Ok(Guardrails { rules, department_rules, active_rules: department_active.len() + agent_active.len(), chars: block.map_or(0, |b| b.chars().count() + 2) })
}

/// What the UI shows for an owner, from the app database.
pub(super) fn view(scope: Scope) -> io::Result<Guardrails> { view_in(&super::chat_storage::open_db()?, scope) }
/// Saves the whole list of an owner (the only way the rules change) and returns the new view.
pub(super) fn save(scope: Scope, rules: &[RuleInput]) -> io::Result<Guardrails> {
    let mut db = super::chat_storage::open_db()?;
    set_in(&mut db, scope, rules)?;
    view_in(&db, scope)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn database() -> Connection {
        let mut db = Connection::open_in_memory().unwrap();
        super::super::chat_storage::prepare(&mut db).unwrap();
        db.execute_batch("INSERT INTO departments(id,name) VALUES('d1','Uno'),('d2','Dos');
            INSERT INTO agents(id,department_id,name,provider) VALUES('a','d1','ana','claude'),('b','d1','beto','codex'),('l',NULL,'lobby','claude');").unwrap();
        db
    }
    fn inputs(texts: &[(&str, bool)]) -> Vec<RuleInput> { texts.iter().map(|(t, e)| RuleInput { text: (*t).into(), enabled: *e }).collect() }

    #[test]
    fn rules_are_saved_in_order_and_replaced_whole() {
        let mut db = database();
        let saved = set_in(&mut db, Scope::Agent("a"), &inputs(&[("  always use typescript ", true), ("always use phaser js", false)])).unwrap();
        assert_eq!(saved.iter().map(|r| (r.text.as_str(), r.enabled, r.kind.as_str())).collect::<Vec<_>>(), [("always use typescript", true, "guidance"), ("always use phaser js", false, "guidance")]);
        assert_eq!(active_in(&db, Scope::Agent("a")).unwrap(), ["always use typescript"], "disabled rules are kept but not delivered");
        // Reordering is just saving the list in another order.
        let reordered = set_in(&mut db, Scope::Agent("a"), &inputs(&[("always use phaser js", true), ("always use typescript", true)])).unwrap();
        assert_eq!(reordered.iter().map(|r| r.text.as_str()).collect::<Vec<_>>(), ["always use phaser js", "always use typescript"]);
        assert!(set_in(&mut db, Scope::Agent("a"), &[]).unwrap().is_empty(), "an empty list clears the rules");
        // Other owners are untouched.
        set_in(&mut db, Scope::Department("d1"), &inputs(&[("don't touch tests", true)])).unwrap();
        set_in(&mut db, Scope::Agent("a"), &inputs(&[("x", true)])).unwrap();
        assert_eq!(list_in(&db, Scope::Department("d1")).unwrap().len(), 1);
        assert!(list_in(&db, Scope::Agent("b")).unwrap().is_empty());
    }

    #[test]
    fn limits_and_invalid_rules_change_nothing() {
        let mut db = database();
        set_in(&mut db, Scope::Department("d1"), &inputs(&[("keep me", true)])).unwrap();
        let code = |r: io::Result<Vec<Rule>>| r.unwrap_err().to_string();
        assert_eq!(code(set_in(&mut db, Scope::Department("d1"), &inputs(&[("fine", true), ("   ", true)]))), "guardrail.empty");
        assert_eq!(code(set_in(&mut db, Scope::Department("d1"), &inputs(&[("two\nlines", true)]))), "guardrail.invalid", "a rule is one line");
        assert_eq!(code(set_in(&mut db, Scope::Department("d1"), &inputs(&[("esc\u{1b}[31m", true)]))), "guardrail.invalid");
        assert_eq!(code(set_in(&mut db, Scope::Department("d1"), &inputs(&[("tab\tinside", true)]))), "guardrail.invalid");
        let at_limit = "ñ".repeat(MAX_RULE_CHARS);
        assert_eq!(set_in(&mut db, Scope::Department("d1"), &inputs(&[(&at_limit, true)])).unwrap()[0].text.chars().count(), MAX_RULE_CHARS, "characters are counted, not bytes");
        assert_eq!(code(set_in(&mut db, Scope::Department("d1"), &inputs(&[(&"x".repeat(MAX_RULE_CHARS + 1), true)]))), "guardrail.tooLong");
        let many: Vec<RuleInput> = (0..MAX_RULES).map(|n| RuleInput { text: format!("rule {n}"), enabled: true }).collect();
        assert_eq!(set_in(&mut db, Scope::Agent("a"), &many).unwrap().len(), MAX_RULES);
        let too_many: Vec<RuleInput> = (0..=MAX_RULES).map(|n| RuleInput { text: format!("rule {n}"), enabled: true }).collect();
        assert_eq!(code(set_in(&mut db, Scope::Agent("a"), &too_many)), "guardrail.tooMany");
        assert_eq!(list_in(&db, Scope::Agent("a")).unwrap().len(), MAX_RULES, "a rejected save leaves the old list");
        assert_eq!(code(set_in(&mut db, Scope::Agent("ghost"), &inputs(&[("x", true)]))), "guardrail.ownerNotFound");
        assert_eq!(code(set_in(&mut db, Scope::Department("ghost"), &inputs(&[("x", true)]))), "guardrail.ownerNotFound");
        assert_eq!(list_in(&db, Scope::Department("d1")).unwrap()[0].text, at_limit);
    }

    #[test]
    fn a_restored_agent_gets_its_valid_rules_back() {
        let db = database();
        restore_agent_in(&db, "a", &[("keep".into(), true), ("bad\nline".into(), true), ("off".into(), false)]).unwrap();
        assert_eq!(list_in(&db, Scope::Agent("a")).unwrap().iter().map(|r| (r.text.as_str(), r.enabled)).collect::<Vec<_>>(), [("keep", true), ("off", false)]);
    }

    #[test]
    fn duplicated_agents_keep_their_rules_and_deleted_owners_lose_them() {
        let mut db = database();
        set_in(&mut db, Scope::Agent("a"), &inputs(&[("one", true), ("two", false)])).unwrap();
        copy_agent_in(&db, "a", "b").unwrap();
        let copy = list_in(&db, Scope::Agent("b")).unwrap();
        assert_eq!(copy.iter().map(|r| (r.text.as_str(), r.enabled)).collect::<Vec<_>>(), [("one", true), ("two", false)]);
        let original = list_in(&db, Scope::Agent("a")).unwrap();
        assert!(copy.iter().all(|c| original.iter().all(|o| o.id != c.id)), "independent rows");
        set_in(&mut db, Scope::Agent("b"), &inputs(&[("only copy", true)])).unwrap();
        assert_eq!(list_in(&db, Scope::Agent("a")).unwrap().len(), 2, "editing the copy does not touch the source");
        delete_owner_in(&db, Scope::Agent("a")).unwrap();
        assert!(list_in(&db, Scope::Agent("a")).unwrap().is_empty());
        assert_eq!(list_in(&db, Scope::Agent("b")).unwrap().len(), 1);
    }

    #[test]
    fn the_block_orders_department_before_agent_and_skips_empty_levels() {
        assert_eq!(prompt_block(&[], &[]), None);
        let both = prompt_block(&["don't touch tests".into()], &["always use typescript".into()]).unwrap();
        let (d, a) = (both.find("don't touch tests").unwrap(), both.find("always use typescript").unwrap());
        assert!(both.starts_with("# Guardrails") && d < a);
        assert!(both.contains("Department rules (these take priority over agent rules on conflict)\n- don't touch tests"));
        assert!(both.contains("## Agent rules\n- always use typescript"));
        assert!(both.contains("guidance for you, not controls enforced by the app"), "labelled as guidance");
        let only_agent = prompt_block(&[], &["x".into()]).unwrap();
        assert!(!only_agent.contains("Department rules") && only_agent.contains("## Agent rules"));
        let only_department = prompt_block(&["y".into()], &[]).unwrap();
        assert!(only_department.contains("Department rules") && !only_department.contains("## Agent rules"));
        assert!(!prompt_block(&["a\u{1b}b".into()], &[]).unwrap().contains('\u{1b}'), "control characters never reach the model");
    }

    #[test]
    fn the_counter_matches_what_a_turn_receives() {
        let mut db = database();
        set_in(&mut db, Scope::Department("d1"), &inputs(&[("don't touch tests", true), ("off", false)])).unwrap();
        set_in(&mut db, Scope::Agent("a"), &inputs(&[("always use typescript", true)])).unwrap();
        let view = view_in(&db, Scope::Agent("a")).unwrap();
        assert_eq!((view.active_rules, view.rules.len(), view.department_rules.len()), (2, 1, 2));
        let (d, a) = active_for_agent_in(&db, "a", Some("d1")).unwrap();
        assert_eq!(view.chars, prompt_block(&d, &a).unwrap().chars().count() + 2);
        assert_eq!(view_in(&db, Scope::Department("d1")).unwrap().active_rules, 1);
        assert_eq!(view_in(&db, Scope::Agent("b")).unwrap().active_rules, 1, "an agent without rules still gets the department's");
        assert_eq!(view_in(&db, Scope::Agent("l")).unwrap().active_rules, 0, "a lobby agent has no department rules");
        assert_eq!(view_in(&db, Scope::Department("d2")).unwrap().chars, 0);
        assert_eq!(view_in(&db, Scope::Agent("ghost")).unwrap_err().to_string(), "guardrail.ownerNotFound");
    }

    #[test]
    fn a_version_17_database_gains_the_table_and_keeps_its_data() {
        let mut db = database();
        db.execute_batch("DROP TABLE command_runs; DROP TABLE command_rules; DROP TABLE guardrails; PRAGMA user_version=17;").unwrap();
        super::super::chat_storage::prepare(&mut db).unwrap();
        super::super::chat_storage::prepare(&mut db).unwrap();
        assert_eq!(db.pragma_query_value::<i64, _>(None, "user_version", |r| r.get(0)).unwrap(), 20);
        assert_eq!(list_in(&db, Scope::Agent("a")).unwrap().len(), 0);
        let agents: i64 = db.query_row("SELECT count(*) FROM agents", [], |r| r.get(0)).unwrap();
        assert_eq!(agents, 3);
        assert!(db.execute("INSERT INTO guardrails(id,scope,owner_id,position,kind,text) VALUES('x','agent','a',0,'control','t')", []).is_err(), "only the guidance kind exists in v1");
    }
}
