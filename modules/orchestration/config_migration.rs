//! The `coordinator.set` change kind, used ONLY by team migrations (source `migration`; any other source is refused at proposal).
//!
//! It creates the department's coordinator in one step: a new agent (an `agent.create` payload: name, provider, model, thinking level,
//! instructions) that is made the coordinator, with planning switched on. It refuses a department that already has a coordinator (the
//! migration keeps an existing one and never replaces it) and a provider that cannot coordinate. Undo puts planning back to what it was
//! and sends the agent to the restorable trash, like any created agent.
use super::*;
use kinds::AgentCreate;

pub(super) const COORDINATOR_SET: &str = "coordinator.set";
const COORDINATOR_PROVIDERS: [&str; 3] = ["claude", "codex", "antigravity"];
pub(super) struct CoordinatorSet;

fn provider_of(payload: &Value) -> io::Result<&str> {
    let p = payload.get("provider").and_then(Value::as_str).map(str::trim).filter(|p| !p.is_empty()).ok_or_else(|| code("invalidChange"))?;
    if COORDINATOR_PROVIDERS.contains(&p) { Ok(p) } else { Err(code("providerNotSupported")) }
}

impl Executor for CoordinatorSet {
    fn validate(&self, db: &Connection, root: &Path, department: &str, payload: &Value) -> io::Result<()> { self.validate_planned(db, root, department, payload, &[]) }
    fn validate_planned(&self, db: &Connection, root: &Path, department: &str, payload: &Value, planned: &[String]) -> io::Result<()> {
        provider_of(payload)?;
        if plan_store::coordinator_in(db, department)?.is_some() { return Err(code("coordinatorExists")); }
        AgentCreate.validate_planned(db, root, department, payload, planned)
    }
    fn state_hash(&self, db: &Connection, root: &Path, department: &str, payload: &Value) -> io::Result<String> {
        let current = plan_store::coordinator_in(db, department)?.map(|a| a.id);
        Ok(sha256_hex(&format!("{}|{:?}|{}", AgentCreate.state_hash(db, root, department, payload)?, current, plan_store::coordinator_enabled_in(db, department)?)))
    }
    fn describe(&self, db: &Connection, root: &Path, department: &str, payload: &Value) -> io::Result<Preview> {
        let mut p = AgentCreate.describe(db, root, department, payload)?;
        p.text = format!("Coordinator (plans the work, never writes files; planning is switched on)\n{}", p.text);
        Ok(p)
    }
    fn apply(&self, db: &mut Connection, root: &Path, department: &str, payload: &Value) -> io::Result<Applied> {
        provider_of(payload)?;
        if plan_store::coordinator_in(db, department)?.is_some() { return Err(code("coordinatorExists")); }
        let was_enabled = plan_store::coordinator_enabled_in(db, department)?;
        let created = AgentCreate.apply(db, root, department, payload)?;
        let id = created.undo["agentId"].as_str().unwrap_or_default().to_owned();
        let made = plan_store::set_coordinator_in(db, department, Some(&id)).and_then(|_| plan_store::set_enabled_in(db, department, true));
        if let Err(e) = made {
            let _ = db.execute("UPDATE agents SET is_coordinator=0 WHERE id=?1", [&id]);
            let _ = AgentCreate.undo(db, root, department, &created);
            return Err(e);
        }
        Ok(Applied { before: json!({"coordinatorEnabled": was_enabled}), after: created.after, undo: json!({"agentId": id, "previousEnabled": was_enabled}) })
    }
    fn undo(&self, db: &mut Connection, root: &Path, department: &str, applied: &Applied) -> io::Result<()> {
        let id = applied.undo["agentId"].as_str().ok_or_else(|| code("invalidChange"))?;
        let previous = applied.undo["previousEnabled"].as_bool().unwrap_or(false);
        db.execute("UPDATE agents SET is_coordinator=0 WHERE id=?1", [id]).map_err(db_err)?;
        db.execute("UPDATE departments SET coordinator_enabled=?2 WHERE id=?1", params![department, previous as i64]).map_err(db_err)?;
        AgentCreate.undo(db, root, department, &Applied { before: Value::Null, after: Value::Null, undo: json!({"agentId": id}) })
    }
    fn creates(&self, payload: &Value) -> Vec<String> { AgentCreate.creates(payload) }
    fn references(&self, payload: &Value) -> Vec<String> { AgentCreate.references(payload) }
    fn normalize(&self, db: &Connection, department: &str, payload: &Value) -> Value { AgentCreate.normalize(db, department, payload) }
    fn text_chars(&self, payload: &Value) -> usize { AgentCreate.text_chars(payload) }
}
