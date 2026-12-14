//! The `agent.settings` change kind of the configuration batches (section 10 of docs/design/coordinator-config-writes.md, third PR).
//!
//! It changes the provider, model and/or thinking level (`effort`) of an EXISTING agent of the department, only when the user asked
//! for it in the coordinator chat (like the Skill kinds: inbound MCP and other turns that did not start from the user's own message
//! cannot propose it). The coordinator only suggests; the card shows "from X to Y" for every field, the user can change the values
//! with the same dropdowns as a new agent (only providers they enabled and models they selected), and nothing changes until Apply.
//!
//! Payload: `agent` (name), and any of `provider`, `model`, `effort` (a string, or null for "the client default"), plus an optional
//! one-line `reason`. A field that is left out keeps the agent's current value, except that a model belongs to its provider: a new
//! provider does not inherit the old model or level, and a model reset to default takes the level with it. The proposal freezes the
//! whole target in the payload (`full`), so a dropdown set to "Default" in the card means default, not "keep".
//!
//! Risks shown on the row (warnings, the user still decides): the next direct-chat reply of the agent starts a NEW session (the
//! saved Codex and Antigravity sessions of the agent are dropped at Apply and at Undo, so a later switch back never resumes a session
//! that missed what the agent said meanwhile; Claude turns are never resumed); a provider switch changes tools, file behaviour,
//! approvals and cost; a higher thinking level costs more and is slower; the target provider's quota (advisory, from the app's last
//! reading) is low or used up. Not touched: login or auth files, Ollama (local model) agents, the coordinator agent, agents that a
//! change of the same batch creates (`agent.create` already sets those). Undo writes the previous values back.
use super::*;

pub(super) const AGENT_SETTINGS: &str = "agent.settings";

fn text_of<'a>(payload: &'a Value, key: &str) -> Option<&'a str> { payload.get(key).and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()) }

/// A field of the payload: `None` = not given (keep, or default in a frozen payload), `Some(None)` = null or empty (default).
fn field(payload: &Value, key: &str) -> Option<Option<String>> {
    match payload.get(key)? {
        Value::Null => Some(None),
        Value::String(s) if s.trim().is_empty() => Some(None),
        Value::String(s) => Some(Some(s.trim().to_owned())),
        _ => None,
    }
}

fn agent_of(payload: &Value) -> io::Result<String> {
    let name = chat_storage::clean_agent_name(text_of(payload, "agent").ok_or_else(|| code("invalidChange"))?);
    if name.is_empty() { Err(code("invalidChange")) } else { Ok(name) }
}

/// The present agent of the department (never the coordinator) with that name.
fn find(db: &Connection, department: &str, wanted: &str) -> io::Result<Option<chat_storage::DepartmentAgent>> {
    match flow_store::order_in(db, department)?.into_iter().find(|e| handle(&e.name) == handle(wanted)) {
        Some(e) => chat_storage::find_agent(db, &e.agent_id).map(Some),
        None => Ok(None),
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Setup { pub provider: String, pub model: Option<String>, pub effort: Option<String> }
impl Setup {
    fn of(a: &chat_storage::DepartmentAgent) -> Self { Setup { provider: a.provider.clone(), model: a.default_model.clone(), effort: a.default_effort.clone() } }
    fn json(&self) -> Value { json!({"provider": self.provider, "model": self.model, "effort": self.effort}) }
    fn text(&self) -> String { format!("Provider: {}\nModel: {}\nThinking level: {}", self.provider, self.model.as_deref().unwrap_or("default"), self.effort.as_deref().unwrap_or("default")) }
}

/// What the agent would have after the change (see the module doc for the rules of fields that are left out).
fn target(current: &Setup, payload: &Value) -> Setup {
    let full = payload.get("full").and_then(Value::as_bool) == Some(true);
    let provider = field(payload, "provider").flatten().unwrap_or_else(|| current.provider.clone());
    let same = provider == current.provider;
    let given_model = field(payload, "model");
    let model = match &given_model { Some(m) => m.clone(), None if full || !same => None, None => current.model.clone() };
    let effort = match field(payload, "effort") {
        Some(e) => e,
        None if full || !same || model.is_none() => None,
        None => current.effort.clone(),
    };
    Setup { provider, model, effort }
}

/// The agent, its setup now and the setup the change would leave.
fn parts(db: &Connection, department: &str, payload: &Value) -> io::Result<(chat_storage::DepartmentAgent, Setup, Setup)> {
    let name = agent_of(payload)?;
    let agent = find(db, department, &name)?.ok_or_else(|| missing_agent(db, department, &name))?;
    let current = Setup::of(&agent);
    let to = target(&current, payload);
    Ok((agent, current, to))
}

/// Order of the thinking levels, to tell whether a change raises cost (unknown levels are not compared).
fn effort_rank(e: &str) -> Option<usize> { kinds::EFFORTS.iter().position(|x| *x == e) }

/// The warnings of the row: what changes besides the values themselves.
fn risks(from: &Setup, to: &Setup, quota: &Value) -> Vec<&'static str> {
    let mut out = vec!["newSession"];
    if from.provider != to.provider { out.push("providerSwitch"); }
    let higher = match (from.effort.as_deref().and_then(effort_rank), to.effort.as_deref().and_then(effort_rank)) {
        (Some(a), Some(b)) => b > a,
        // From the client default to one of the top levels: very likely more expensive.
        (None, Some(b)) => b >= effort_rank("xhigh").unwrap_or(usize::MAX),
        _ => false,
    };
    if higher { out.push("effortUp"); }
    match quota["status"].as_str() { Some("exhausted") => out.push("quotaExhausted"), Some("low") => out.push("quotaLow"), _ => {} }
    out
}

/// Drops the agent's saved sessions so its next reply starts fresh with the new setup (Codex and Antigravity keep sessions per chat).
fn reset_sessions(agent: &str) {
    codex_sessions::forget_agent(agent);
    agy_acp::forget_agent(agent);
    codex_server::drop_agent(agent);
}

fn write(db: &Connection, agent: &str, s: &Setup) -> io::Result<()> {
    let n = db.execute("UPDATE agents SET provider=?2, default_model=?3, default_effort=?4, updated_at=CURRENT_TIMESTAMP WHERE id=?1", params![agent, s.provider, s.model, s.effort]).map_err(db_err)?;
    if n != 1 { return Err(code("unknownAgent")); }
    reset_sessions(agent);
    Ok(())
}

pub(super) struct AgentSettings;

impl Executor for AgentSettings {
    fn validate(&self, db: &Connection, _: &Path, department: &str, payload: &Value) -> io::Result<()> {
        for key in ["provider", "model", "effort", "reason"] {
            if payload.get(key).is_some_and(|v| !v.is_string() && !v.is_null()) { return Err(code("invalidChange")); }
        }
        if ["provider", "model", "effort"].iter().all(|k| payload.get(*k).is_none()) { return Err(code("invalidChange")); }
        if payload.get("provider").is_some_and(Value::is_null) { return Err(code("invalidChange")); }
        if text_of(payload, "model").is_some_and(|m| !valid_model(m)) { return Err(code("invalidChange")); }
        if text_of(payload, "reason").is_some_and(|r| r.chars().count() > kinds::MAX_REASON_CHARS || r.contains('\n')) { return Err(code("invalidChange")); }
        let (agent, from, to) = parts(db, department, payload)?;
        // A local-model agent keeps its Ollama model and platform; Settings changes those (with the model list of Ollama).
        if agent.runtime.is_some() { return Err(code("localAgent")); }
        if from == to { return Err(code("noChange")); }
        Ok(())
    }
    /// The whole target is written into the saved payload, so the card's "Default" means default and Apply does what the card showed.
    fn normalize(&self, db: &Connection, department: &str, payload: &Value) -> Value {
        let Ok((_, _, to)) = parts(db, department, payload) else { return payload.clone() };
        let mut out = payload.clone();
        if let Some(o) = out.as_object_mut() {
            o.insert("provider".into(), json!(to.provider));
            for (key, value) in [("model", &to.model), ("effort", &to.effort)] {
                match value { Some(v) => { o.insert(key.into(), json!(v)); } None => { o.remove(key); } }
            }
            o.insert("full".into(), Value::Bool(true));
        }
        out
    }
    fn targets(&self, payload: &Value) -> Vec<String> { agent_of(payload).map(|a| vec![format!("agent:{}", handle(&a))]).unwrap_or_default() }
    fn references(&self, _payload: &Value) -> Vec<String> { Vec::new() }
    /// The agent's provider, model, level and runtime: a change by hand in Settings makes the draft stale, and after Apply refuses Undo.
    fn state_hash(&self, db: &Connection, _: &Path, department: &str, payload: &Value) -> io::Result<String> {
        let state = match find(db, department, &agent_of(payload)?)? {
            Some(a) => format!("agent:{}|{}|{:?}|{:?}|{:?}", a.id, a.provider, a.default_model, a.default_effort, a.runtime),
            None => "agentGone".into(),
        };
        Ok(sha256_hex(&state))
    }
    fn problems(&self, db: &Connection, _: &Path, department: &str, payload: &Value) -> Vec<String> {
        let Ok((agent, _, to)) = parts(db, department, payload) else { return vec!["agentGone".into()] };
        let mut out = Vec::new();
        if agent_deletion::in_turn(&agent.id) { out.push("agentBusy".to_owned()); }
        out.extend(kinds::setup_problems(db, &to.provider, to.model.as_deref(), to.effort.as_deref()));
        out
    }
    fn editable(&self) -> &'static [&'static str] { &["provider", "model", "effort"] }
    fn describe(&self, db: &Connection, _: &Path, department: &str, payload: &Value) -> io::Result<Preview> {
        let name = agent_of(payload)?;
        let available = kinds::providers_offered(db)?;
        let reason = text_of(payload, "reason");
        let Some(agent) = find(db, department, &name)? else {
            return Ok(Preview { text: String::new(), before: None, meta: json!({"agent": name, "gone": true, "available": available, "reason": reason}) });
        };
        let from = Setup::of(&agent);
        let to = target(&from, payload);
        let quota = quota_view(&to.provider, usage_now());
        let changed: Vec<&str> = [("provider", from.provider != to.provider), ("model", from.model != to.model), ("effort", from.effort != to.effort)]
            .into_iter().filter(|(_, c)| *c).map(|(k, _)| k).collect();
        let why = reason.map(|r| format!("\nWhy: {r}")).unwrap_or_default();
        Ok(Preview { text: format!("{}{why}", to.text()), before: Some(from.text()), meta: json!({"agent": agent.name, "from": from.json(), "to": to.json(), "changed": changed,
            "risks": risks(&from, &to, &quota), "quota": quota, "reason": reason, "available": available, "inFlow": agent.flow_position.is_some()}) })
    }
    fn apply(&self, db: &mut Connection, _: &Path, department: &str, payload: &Value) -> io::Result<Applied> {
        let (agent, from, to) = parts(db, department, payload)?;
        if agent.runtime.is_some() { return Err(code("localAgent")); }
        if agent_deletion::in_turn(&agent.id) { return Err(code("agentBusy")); }
        write(db, &agent.id, &to)?;
        Ok(Applied { before: from.json(), after: to.json(), undo: json!({"agentId": agent.id, "previous": from.json()}) })
    }
    fn undo(&self, db: &mut Connection, _: &Path, _: &str, applied: &Applied) -> io::Result<()> {
        let id = applied.undo["agentId"].as_str().ok_or_else(|| code("invalidChange"))?;
        let p = &applied.undo["previous"];
        let previous = Setup { provider: p["provider"].as_str().ok_or_else(|| code("invalidChange"))?.to_owned(),
            model: p["model"].as_str().map(str::to_owned), effort: p["effort"].as_str().map(str::to_owned) };
        if agent_deletion::in_turn(id) { return Err(code("agentBusy")); }
        write(db, id, &previous)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::{ProposedChange, apply_checked_in, apply_in, edit_in, explain, propose_in, set_config_writes_in, state_with, undo_in};

    fn database() -> Connection {
        let mut db = Connection::open_in_memory().unwrap();
        chat_storage::prepare(&mut db).unwrap();
        db.execute_batch("PRAGMA foreign_keys=ON;
            INSERT INTO departments(id,name) VALUES('d1','Uno');
            INSERT INTO agents(id,department_id,name,provider,default_model,default_effort,instructions,flow_position,flow_stage) VALUES
              ('sa','d1','ana','claude','m1','high','Investiga.',1,1),('sb','d1','beto','codex',NULL,NULL,'Escribe.',2,2),('sz','d1','zoe','claude','m1',NULL,'Prueba.',NULL,NULL),
              ('sk','d1','coord','claude','m1',NULL,'Planifica.',NULL,NULL);
            UPDATE agents SET is_coordinator=1 WHERE id='sk';
            UPDATE departments SET coordinator_enabled=1 WHERE id='d1';
            UPDATE providers SET enabled=1 WHERE id IN ('claude','codex');
            UPDATE providers SET selected_models='[\"m1\",\"m2\"]' WHERE id='claude';").unwrap();
        set_config_writes_in(&db, "d1", true).unwrap();
        db
    }
    fn root() -> std::path::PathBuf { let p = std::env::temp_dir().join(format!("settings-{}", uuid::Uuid::new_v4())); std::fs::create_dir_all(&p).unwrap(); p }
    fn settings(payload: Value) -> ProposedChange { ProposedChange { kind: AGENT_SETTINGS.into(), label: "settings".into(), payload, depends_on: vec![] } }
    fn err<T>(r: io::Result<T>) -> String { r.err().expect("an error").to_string() }
    fn setup(db: &Connection, id: &str) -> (String, Option<String>, Option<String>) { let a = chat_storage::find_agent(db, id).unwrap(); (a.provider, a.default_model, a.default_effort) }
    fn ids(s: &Value) -> Vec<String> { s["pending"]["changes"].as_array().unwrap().iter().map(|c| c["id"].as_str().unwrap().to_owned()).collect() }
    fn s3(p: &str, m: Option<&str>, e: Option<&str>) -> (String, Option<String>, Option<String>) { (p.into(), m.map(Into::into), e.map(Into::into)) }

    #[test]
    fn only_the_thinking_level_changes_keeps_the_model_and_shows_from_and_to() {
        // "change ana's default model to medium level": medium is a thinking level, the model stays.
        let mut db = database();
        let r = root();
        let b = propose_in(&mut db, &r, "d1", "t", &[settings(json!({"agent": "Ana", "effort": "medium", "reason": "medium is a thinking level"}))], 1).unwrap();
        let s = state_with(&db, &r, "d1").unwrap();
        let c = &s["pending"]["changes"][0];
        assert_eq!(c["meta"]["from"], json!({"provider": "claude", "model": "m1", "effort": "high"}));
        assert_eq!(c["meta"]["to"], json!({"provider": "claude", "model": "m1", "effort": "medium"}));
        assert_eq!(c["meta"]["changed"], json!(["effort"]));
        assert_eq!(c["meta"]["risks"], json!(["newSession"]), "lower level: no cost warning");
        assert_eq!(c["problems"], json!([]));
        assert_eq!(c["editable"], json!(["provider", "model", "effort"]));
        assert!(c["before"].as_str().unwrap().contains("Thinking level: high") && c["text"].as_str().unwrap().contains("Thinking level: medium"));
        apply_in(&mut db, &r, "d1", &b, &ids(&s), 2).unwrap();
        assert_eq!(setup(&db, "sa"), s3("claude", Some("m1"), Some("medium")));
        undo_in(&mut db, &r, &b, 3).unwrap();
        assert_eq!(setup(&db, "sa"), s3("claude", Some("m1"), Some("high")), "Undo writes the previous values back");
    }

    #[test]
    fn a_provider_switch_drops_the_old_model_and_level_and_is_flagged_as_risky() {
        let mut db = database();
        let r = root();
        propose_in(&mut db, &r, "d1", "t", &[settings(json!({"agent": "ana", "provider": "codex"}))], 1).unwrap();
        let s = state_with(&db, &r, "d1").unwrap();
        let c = &s["pending"]["changes"][0];
        assert_eq!(c["meta"]["to"], json!({"provider": "codex", "model": null, "effort": null}), "a model belongs to its provider");
        let risks = c["meta"]["risks"].as_array().unwrap();
        assert!(risks.contains(&json!("providerSwitch")) && risks.contains(&json!("newSession")));
        assert!(c["meta"]["available"].as_array().unwrap().iter().all(|p| p["id"] != "antigravity"), "only enabled providers");
    }

    #[test]
    fn an_unavailable_choice_blocks_apply_and_the_user_fixes_it_in_the_card_where_default_means_default() {
        let mut db = database();
        let r = root();
        let b = propose_in(&mut db, &r, "d1", "t", &[settings(json!({"agent": "ana", "model": "m9"}))], 1).unwrap();
        let s = state_with(&db, &r, "d1").unwrap();
        assert_eq!(s["pending"]["changes"][0]["problems"], json!(["modelUnavailable"]), "flagged, not rejected");
        let id = ids(&s);
        assert_eq!(err(apply_in(&mut db, &r, "d1", &b, &id, 2)), "config.hasProblems");
        assert_eq!(err(edit_in(&mut db, &r, "d1", &b, &id[0], &json!({"agent": "beto"}))), "config.notEditable");
        edit_in(&mut db, &r, "d1", &b, &id[0], &json!({"model": "m2"})).unwrap();
        // The dropdown "Default" for the level removes the field: in the frozen payload that is the default, not "keep high".
        edit_in(&mut db, &r, "d1", &b, &id[0], &json!({"effort": null})).unwrap();
        let s = state_with(&db, &r, "d1").unwrap();
        assert_eq!(s["pending"]["changes"][0]["meta"]["to"], json!({"provider": "claude", "model": "m2", "effort": null}));
        assert_eq!(s["pending"]["stale"], false);
        apply_in(&mut db, &r, "d1", &b, &id, 3).unwrap();
        assert_eq!(setup(&db, "sa"), s3("claude", Some("m2"), None));
    }

    #[test]
    fn a_level_needs_a_model_and_a_raise_warns_about_cost() {
        let mut db = database();
        let r = root();
        // beto (codex) has no model: a level alone is a problem the user fixes by choosing a model.
        propose_in(&mut db, &r, "d1", "t", &[settings(json!({"agent": "beto", "effort": "max"}))], 1).unwrap();
        let s = state_with(&db, &r, "d1").unwrap();
        let c = &s["pending"]["changes"][0];
        assert_eq!(c["problems"], json!(["effortNeedsModel"]));
        assert!(c["meta"]["risks"].as_array().unwrap().contains(&json!("effortUp")));
        super::super::dismiss_in(&db, "d1", s["pending"]["id"].as_str().unwrap()).unwrap();
        propose_in(&mut db, &r, "d1", "t", &[settings(json!({"agent": "ana", "effort": "max"}))], 2).unwrap();
        let s = state_with(&db, &r, "d1").unwrap();
        assert!(s["pending"]["changes"][0]["meta"]["risks"].as_array().unwrap().contains(&json!("effortUp")), "high -> max costs more");
    }

    #[test]
    fn bad_targets_and_no_op_changes_are_rejected_with_clear_sentences() {
        let mut db = database();
        let r = root();
        let reject = |db: &mut Connection, p: Value| err(propose_in(db, &r, "d1", "t", &[settings(p)], 1));
        assert_eq!(reject(&mut db, json!({"agent": "ana", "effort": "high"})), "config.noChange");
        assert_eq!(reject(&mut db, json!({"agent": "nadie", "effort": "low"})), "config.unknownAgent");
        assert_eq!(reject(&mut db, json!({"agent": "coord", "effort": "low"})), "config.coordinatorSelf", "the coordinator never changes itself");
        assert_eq!(reject(&mut db, json!({"agent": "COORD", "provider": "codex"})), "config.coordinatorSelf");
        assert_eq!(reject(&mut db, json!({"agent": "ana"})), "config.invalidChange", "something must change");
        assert_eq!(reject(&mut db, json!({"agent": "ana", "model": "bad model"})), "config.invalidChange");
        assert_eq!(reject(&mut db, json!({"agent": "ana", "effort": 3})), "config.invalidChange");
        let two = [settings(json!({"agent": "ana", "effort": "low"})), settings(json!({"agent": "ANA", "model": "m2"}))];
        assert_eq!(err(propose_in(&mut db, &r, "d1", "t", &two, 1)), "config.duplicateTarget");
        db.execute("UPDATE agents SET runtime='ollama' WHERE id='sb'", []).unwrap();
        assert_eq!(reject(&mut db, json!({"agent": "beto", "model": "m1"})), "config.localAgent");
        for code in ["config.noChange", "config.localAgent", "config.unknownAgent", "config.duplicateTarget", "config.coordinatorSelf"] {
            assert!(!explain(code).starts_with("config."), "{code} has a sentence for the coordinator");
        }
        assert!(explain("config.localAgent").contains("Ollama"));
    }

    #[test]
    fn a_hand_edit_in_settings_makes_the_draft_stale_and_refuses_undo_after_apply() {
        let mut db = database();
        let r = root();
        let b = propose_in(&mut db, &r, "d1", "t", &[settings(json!({"agent": "ana", "effort": "low"}))], 1).unwrap();
        let id = ids(&state_with(&db, &r, "d1").unwrap());
        db.execute("UPDATE agents SET default_effort='medium' WHERE id='sa'", []).unwrap();
        assert_eq!(err(apply_in(&mut db, &r, "d1", &b, &id, 2)), "config.stale");
        super::super::dismiss_in(&db, "d1", &b).unwrap();
        let b = propose_in(&mut db, &r, "d1", "t", &[settings(json!({"agent": "ana", "effort": "low"}))], 3).unwrap();
        let id = ids(&state_with(&db, &r, "d1").unwrap());
        apply_checked_in(&mut db, &r, "d1", &b, &id, &[], 4).unwrap();
        db.execute("UPDATE agents SET default_model='m2' WHERE id='sa'", []).unwrap();
        assert_eq!(err(undo_in(&mut db, &r, &b, 5)), "config.undoChanged", "the user's later change is not overwritten");
        let s = state_with(&db, &r, "d1").unwrap();
        assert_eq!(s["applied"][0]["undoable"], false);
        assert_eq!(s["applied"][0]["restorable"], false, "settings have no restore proposal: the user sets them in Settings");
    }

    #[test]
    fn apply_and_undo_drop_the_agents_saved_chat_sessions() {
        // Own agents and chats: the session map is process-global and other tests apply changes to ana and beto in parallel.
        let mut db = database();
        let r = root();
        db.execute("INSERT INTO agents(id,department_id,name,provider,instructions) VALUES('ss','d1','sol','codex','')", []).unwrap();
        let b = propose_in(&mut db, &r, "d1", "t", &[settings(json!({"agent": "sol", "model": "gpt-x"}))], 1).unwrap();
        let id = ids(&state_with(&db, &r, "d1").unwrap());
        codex_sessions::test_remember("ss-chat", "ss");
        codex_sessions::test_remember("ss-chat", "ss-other");
        apply_in(&mut db, &r, "d1", &b, &id, 2).unwrap();
        assert!(!codex_sessions::test_has("ss-chat", "ss"), "sol's next reply starts a new session");
        assert!(codex_sessions::test_has("ss-chat", "ss-other"), "other agents keep theirs");
        codex_sessions::test_remember("ss-chat", "ss");
        undo_in(&mut db, &r, &b, 3).unwrap();
        assert!(!codex_sessions::test_has("ss-chat", "ss"));
        assert_eq!(setup(&db, "ss"), s3("codex", None, None));
    }

    #[test]
    fn a_busy_agent_blocks_apply_of_its_row() {
        // Its own agent id: the busy guard is global and other tests use theirs.
        let mut db = database();
        let r = root();
        let b = propose_in(&mut db, &r, "d1", "t", &[settings(json!({"agent": "zoe", "effort": "low"}))], 1).unwrap();
        let id = ids(&state_with(&db, &r, "d1").unwrap());
        let guard = agent_deletion::enter_turn("sz").unwrap();
        assert_eq!(state_with(&db, &r, "d1").unwrap()["pending"]["changes"][0]["problems"], json!(["agentBusy"]));
        assert_eq!(err(apply_in(&mut db, &r, "d1", &b, &id, 2)), "config.hasProblems");
        drop(guard);
        apply_in(&mut db, &r, "d1", &b, &id, 3).unwrap();
        assert_eq!(setup(&db, "sz"), s3("claude", Some("m1"), Some("low")));
    }
}
