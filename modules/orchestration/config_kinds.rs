//! The real change kinds of the configuration batches (phase 2 of docs/design/coordinator-config-writes.md).
//!
//! - `flow.layout`: which agents are active, in which order and which of them work in parallel (the stages), within ONE department.
//! - `agent.create`: a new agent that is a COPY of an existing agent of the department (provider, model, effort, guardrails and the
//!   source's own skills come from it); the source may be an agent that an EARLIER change of the same batch creates. ONLY a department
//!   with no agents at all has nothing to copy: there EVERY agent without `copyFrom` is created from scratch, so one batch can create
//!   a whole team (each with its own name, role and instructions; the provider defaults to the first enabled one; the decision is
//!   frozen in the payload as `scratch`). Optionally the provider, model and thinking level are chosen; the coordinator only suggests
//!   them, the user edits them in the card, and only providers the user enabled (and models they selected) are accepted. A
//!   suggestion that is not available is a PROBLEM: it is shown and blocks Apply, it does not reject the proposal.
//!
//! Neither kind deletes anything or touches an existing agent's instructions: undoing a creation sends the agent to the restorable
//! trash (phase E) and undoing a layout puts the previous stages back.
use super::*;

pub(super) const LAYOUT: &str = "flow.layout";
pub(super) const AGENT_CREATE: &str = "agent.create";
const MAX_STAGES: usize = 12;
const MAX_AGENTS: usize = 30;

fn text_of<'a>(payload: &'a Value, key: &str) -> Option<&'a str> { payload.get(key).and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()) }

// ---------------------------------------------------------------------------------------------------------------
// flow.layout

pub(super) struct FlowLayout;

/// The stages of the payload as names: `{"stages": [["ana"], ["beto", "caro"]]}`.
fn stage_names(payload: &Value) -> io::Result<Vec<Vec<String>>> {
    let stages = payload.get("stages").and_then(Value::as_array).ok_or_else(|| code("invalidChange"))?;
    let mut out = Vec::new();
    for stage in stages {
        let names: Vec<String> = stage.as_array().ok_or_else(|| code("invalidChange"))?.iter()
            .map(|n| n.as_str().map(chat_storage::clean_agent_name).filter(|n| !n.is_empty()).ok_or_else(|| code("invalidChange"))).collect::<io::Result<_>>()?;
        if names.is_empty() { return Err(code("invalidChange")); }
        out.push(names);
    }
    Ok(out)
}

/// The active agents as stages of ids, in order.
fn current_stages(db: &Connection, department: &str) -> io::Result<Vec<Vec<String>>> {
    let mut out: Vec<Vec<String>> = Vec::new();
    let mut last = None;
    for e in flow_store::active_in(db, department)? {
        if last != e.stage { out.push(Vec::new()); last = e.stage; }
        out.last_mut().expect("just pushed").push(e.agent_id);
    }
    Ok(out)
}

/// The present agents of the department (never the coordinator) as (id, name), active or not.
fn agents_of(db: &Connection, department: &str) -> io::Result<Vec<(String, String)>> {
    Ok(flow_store::order_in(db, department)?.into_iter().map(|e| (e.agent_id, e.name)).collect())
}

fn show(stages: &[Vec<String>], all: &[String], is_new: impl Fn(&str) -> bool) -> String {
    let mut lines: Vec<String> = stages.iter().enumerate().map(|(i, s)| {
        let names: Vec<String> = s.iter().map(|n| if is_new(n) { format!("{n} (new)") } else { n.clone() }).collect();
        format!("{}. {}{}", i + 1, names.join(" + "), if s.len() > 1 { "  (in parallel)" } else { "" })
    }).collect();
    let inactive: Vec<&String> = all.iter().filter(|n| !stages.iter().flatten().any(|s| handle(s) == handle(n))).collect();
    if !inactive.is_empty() { lines.push(format!("Not in the flow: {}", inactive.iter().map(|n| n.as_str()).collect::<Vec<_>>().join(", "))); }
    lines.join("\n")
}

impl Executor for FlowLayout {
    fn validate(&self, db: &Connection, root: &Path, department: &str, payload: &Value) -> io::Result<()> { self.validate_planned(db, root, department, payload, &[]) }
    fn validate_planned(&self, db: &Connection, _: &Path, department: &str, payload: &Value, planned: &[String]) -> io::Result<()> {
        let stages = stage_names(payload)?;
        if stages.is_empty() || stages.len() > MAX_STAGES || stages.iter().map(Vec::len).sum::<usize>() > MAX_AGENTS { return Err(code("invalidChange")); }
        let present = agents_of(db, department)?;
        let mut seen: Vec<String> = Vec::new();
        for name in stages.iter().flatten() {
            let h = handle(name);
            if seen.contains(&h) { return Err(code("duplicateAgent")); }
            seen.push(h.clone());
            if !present.iter().any(|(_, n)| handle(n) == h) && !planned.iter().any(|n| handle(n) == h) { return Err(code("unknownAgent")); }
        }
        Ok(())
    }
    fn references(&self, payload: &Value) -> Vec<String> { stage_names(payload).map(|s| s.into_iter().flatten().collect()).unwrap_or_default() }
    /// The whole flow: a layout is stale when anything about the active agents changed.
    fn state_hash(&self, db: &Connection, _: &Path, department: &str, _: &Value) -> io::Result<String> { Ok(sha256_hex(&layout_signature(db, department)?)) }
    fn describe(&self, db: &Connection, _: &Path, department: &str, payload: &Value) -> io::Result<Preview> {
        let stages = stage_names(payload)?;
        let present = agents_of(db, department)?;
        let all: Vec<String> = present.iter().map(|(_, n)| n.clone()).collect();
        let is_new = |n: &str| !all.iter().any(|a| handle(a) == handle(n));
        let name_of = |id: &String| present.iter().find(|(i, _)| i == id).map(|(_, n)| n.clone()).unwrap_or_default();
        let before: Vec<Vec<String>> = current_stages(db, department)?.iter().map(|s| s.iter().map(name_of).collect()).collect();
        Ok(Preview { text: show(&stages, &all, is_new), before: Some(show(&before, &all, |_| false)), meta: json!({"stages": stages, "stagesBefore": before}) })
    }
    fn apply(&self, db: &mut Connection, _: &Path, department: &str, payload: &Value) -> io::Result<Applied> {
        let present = agents_of(db, department)?;
        let ids: Vec<Vec<String>> = stage_names(payload)?.into_iter().map(|s| s.iter()
            .map(|n| present.iter().find(|(_, p)| handle(p) == handle(n)).map(|(i, _)| i.clone()).ok_or_else(|| code("unknownAgent"))).collect::<io::Result<Vec<_>>>()).collect::<io::Result<_>>()?;
        let before = current_stages(db, department)?;
        flow_store::set_stages_in(db, department, &ids)?;
        Ok(Applied { before: json!(before), after: json!(ids), undo: json!({"stages": before}) })
    }
    fn undo(&self, db: &mut Connection, _: &Path, department: &str, applied: &Applied) -> io::Result<()> {
        let stages: Vec<Vec<String>> = serde_json::from_value(applied.undo["stages"].clone()).map_err(io::Error::other)?;
        flow_store::set_stages_in(db, department, &stages).map(|_| ())
    }
}

// ---------------------------------------------------------------------------------------------------------------
// agent.create

pub(super) struct AgentCreate;

/// Where a new agent gets its setup: an agent of the department, or one an EARLIER change of the same batch creates (`id` is
/// then `None`: it does not exist yet, so the card shows what it WILL have).
struct Source { id: Option<String>, name: String, provider: String, model: Option<String>, effort: Option<String>, instructions: String }
struct Resolved { source: Option<Source>, provider: String, model: Option<String>, effort: Option<String> }

fn name_of(payload: &Value) -> io::Result<String> {
    let name = chat_storage::clean_agent_name(text_of(payload, "name").ok_or_else(|| code("invalidChange"))?);
    let valid = (1..=24).contains(&name.chars().count()) && name.chars().all(|c| c.is_alphanumeric() || c == ' ' || c == '_' || c == '-');
    if valid { Ok(name) } else { Err(code("invalidName")) }
}

fn db_source(db: &Connection, id: &str) -> io::Result<Source> {
    let a = chat_storage::find_agent(db, id)?;
    Ok(Source { id: Some(a.id), name: a.name, provider: a.provider, model: a.default_model, effort: a.default_effort, instructions: a.instructions })
}

/// The agent to copy: the one named in `copyFrom` (an agent of the department or one created earlier in the batch, `earlier` being
/// the payloads of those), or the first agent of the department. `None` (create from scratch) when the payload says so
/// (`scratch`, frozen when the batch was proposed) or when the department has no agents at all and no source was asked for.
fn source_of(db: &Connection, department: &str, payload: &Value, earlier: &[&Value]) -> io::Result<Option<Source>> {
    let present = agents_of(db, department)?;
    match text_of(payload, "copyFrom") {
        Some(wanted) => {
            if let Some((id, _)) = present.iter().find(|(_, n)| handle(n) == handle(wanted)) { return db_source(db, id).map(Some); }
            let j = earlier.iter().position(|p| name_of(p).is_ok_and(|n| handle(&n) == handle(wanted))).ok_or_else(|| code("unknownSource"))?;
            let r = resolve(db, department, earlier[j], &earlier[..j])?;
            let given = earlier[j].get("instructions").and_then(Value::as_str).and_then(|t| chat_storage::clean_instructions(t).ok());
            let instructions = given.or_else(|| r.source.as_ref().map(|s| s.instructions.clone())).unwrap_or_default();
            Ok(Some(Source { id: None, name: name_of(earlier[j])?, provider: r.provider, model: r.model, effort: r.effort, instructions }))
        }
        None if payload.get("scratch").and_then(Value::as_bool) == Some(true) => Ok(None),
        None => match present.first() { Some(first) => db_source(db, &first.0).map(Some), None => Ok(None) },
    }
}

/// What the new agent would have: the source's configuration, with the provider, model and thinking level the payload sets. A
/// model is only meaningful for its provider, so choosing another provider does not carry the source's model or level over. From
/// scratch the provider is the payload's or the first enabled one; the model and level stay unset until the user picks them.
fn resolve(db: &Connection, department: &str, payload: &Value, earlier: &[&Value]) -> io::Result<Resolved> {
    let source = source_of(db, department, payload, earlier)?;
    let default_provider = match &source { Some(s) => s.provider.clone(), None => available(db)?.into_iter().next().map(|(id, _)| id).unwrap_or_else(|| "claude".into()) };
    let provider = text_of(payload, "provider").map(str::to_owned).unwrap_or(default_provider);
    let same = source.as_ref().is_some_and(|s| s.provider == provider);
    let model = text_of(payload, "model").map(str::to_owned).or_else(|| source.as_ref().filter(|_| same).and_then(|s| s.model.clone()));
    let effort = text_of(payload, "effort").map(str::to_owned).or_else(|| if text_of(payload, "model").is_none() { source.as_ref().filter(|_| same).and_then(|s| s.effort.clone()) } else { None });
    Ok(Resolved { source, provider, model, effort })
}

/// Order in which enabled providers are offered, and so the default of an agent created from scratch without a suggestion. It
/// used to be the alphabetical order of the ids, which made "antigravity" the default of every new team by accident.
const PROVIDER_ORDER: [&str; 5] = ["claude", "codex", "antigravity", "grok", "cursor"];
fn provider_rank(id: &str) -> usize { PROVIDER_ORDER.iter().position(|p| *p == id).unwrap_or(PROVIDER_ORDER.len()) }

/// The providers the user enabled, with the models they selected (`None`: no list, any valid model id), in `PROVIDER_ORDER`.
fn available(db: &Connection) -> io::Result<Vec<(String, Option<Vec<String>>)>> {
    let mut q = db.prepare("SELECT id, selected_models FROM providers WHERE enabled=1 ORDER BY id").map_err(db_err)?;
    let rows = q.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, Option<String>>(1)?))).map_err(db_err)?;
    let mut out: Vec<(String, Option<Vec<String>>)> = rows.collect::<rusqlite::Result<Vec<_>>>().map_err(db_err)?.into_iter().map(|(id, m)| (id, m.and_then(|m| serde_json::from_str(&m).ok()))).collect();
    out.sort_by_key(|(id, _)| provider_rank(id));
    Ok(out)
}

/// The enabled providers as the card and the coordinator's roster show them: id, the models the user selected (null: no list, the
/// model is left to the client default) and the thinking levels the provider accepts.
pub(super) fn providers_offered(db: &Connection) -> io::Result<Vec<Value>> {
    Ok(available(db)?.into_iter().map(|(id, models)| json!({"id": id, "models": models,
        "efforts": EFFORTS.iter().filter(|e| valid_effort(&id, e)).collect::<Vec<_>>()})).collect())
}

/// What keeps a provider/model/thinking level from being applied: a provider the user did not enable, a model they did not select
/// for it, a level without a model or one the provider does not have. Shared by `agent.create` and `agent.settings`.
pub(super) fn setup_problems(db: &Connection, provider: &str, model: Option<&str>, effort: Option<&str>) -> Vec<String> {
    let Ok(av) = available(db) else { return vec!["providerUnavailable".into()] };
    let mut out = Vec::new();
    match av.iter().find(|(id, _)| id == provider) {
        None => out.push("providerUnavailable".to_owned()),
        Some((_, models)) => {
            if let (Some(model), Some(list)) = (model, models) { if !list.iter().any(|m| m == model) { out.push("modelUnavailable".into()); } }
        }
    }
    if let Some(effort) = effort {
        if model.is_none() { out.push("effortNeedsModel".into()); }
        else if !valid_effort(provider, effort) { out.push("effortInvalid".into()); }
    }
    out
}

/// Longest "reason" (why this provider/model fits the role) the coordinator may give for a new agent.
pub(super) const MAX_REASON_CHARS: usize = 200;

pub(super) const EFFORTS: [&str; 8] = ["none", "minimal", "low", "medium", "high", "xhigh", "max", "ultra"];

impl Executor for AgentCreate {
    fn validate(&self, db: &Connection, root: &Path, department: &str, payload: &Value) -> io::Result<()> { self.validate_planned(db, root, department, payload, &[]) }
    /// `planned`: the agents earlier changes of the batch create. A new agent may copy one of them, but two may not share a name.
    fn validate_planned(&self, db: &Connection, _: &Path, department: &str, payload: &Value, planned: &[String]) -> io::Result<()> {
        let name = name_of(payload)?;
        if chat_storage::name_taken(db, Some(department), &name)? || planned.iter().any(|n| handle(n) == handle(&name)) { return Err(code("nameTaken")); }
        if let Some(text) = payload.get("instructions").and_then(Value::as_str) { chat_storage::clean_instructions(text).map_err(|_| code("invalidInstructions"))?; }
        for key in ["provider", "model", "effort", "reason"] {
            if payload.get(key).is_some_and(|v| !v.is_string()) { return Err(code("invalidChange")); }
        }
        if text_of(payload, "model").is_some_and(|m| !valid_model(m)) { return Err(code("invalidChange")); }
        if text_of(payload, "reason").is_some_and(|r| r.chars().count() > MAX_REASON_CHARS || r.contains('\n')) { return Err(code("invalidChange")); }
        match text_of(payload, "copyFrom") {
            Some(wanted) if !agents_of(db, department)?.iter().any(|(_, n)| handle(n) == handle(wanted)) && !planned.iter().any(|n| handle(n) == handle(wanted)) => Err(code("unknownSource")),
            Some(wanted) if handle(wanted) == handle(&name) => Err(code("unknownSource")),
            _ => Ok(()),
        }
    }
    /// An agent without a source in a department that has no agents is made from scratch, as many as the batch needs. That
    /// decision is frozen in the payload (`scratch`): once the first one exists, a later one would otherwise copy it when applied.
    fn normalize(&self, db: &Connection, department: &str, payload: &Value) -> Value {
        let mut out = payload.clone();
        if text_of(payload, "copyFrom").is_none() && agents_of(db, department).is_ok_and(|a| a.is_empty()) { out["scratch"] = Value::Bool(true); }
        out
    }
    fn references(&self, payload: &Value) -> Vec<String> { text_of(payload, "copyFrom").map(|n| vec![n.to_owned()]).unwrap_or_default() }
    fn creates(&self, payload: &Value) -> Vec<String> { name_of(payload).map(|n| vec![n]).unwrap_or_default() }
    /// Everything this change reads or writes: the source's configuration and the new agent, if it exists. Instructions of the new
    /// agent are included so Undo notices an edit; its place in the flow is not (a layout change owns that).
    fn state_hash(&self, db: &Connection, _: &Path, department: &str, payload: &Value) -> io::Result<String> {
        let name = name_of(payload)?;
        // A source that an earlier change of the batch creates does not exist yet: it is hashed by its name.
        let source = match source_of(db, department, payload, &[]) {
            Ok(Some(s)) => format!("{}|{}|{:?}|{:?}", s.id.unwrap_or_default(), s.provider, s.model, s.effort),
            Ok(None) => "scratch".into(),
            Err(_) => format!("planned:{}", text_of(payload, "copyFrom").map(handle).unwrap_or_default()),
        };
        let created = agents_of(db, department)?.into_iter().find(|(_, n)| handle(n) == handle(&name))
            .map(|(id, _)| chat_storage::find_agent(db, &id)).transpose()?
            .map(|a| format!("{}|{}|{:?}|{:?}|{}", a.id, a.provider, a.default_model, a.default_effort, sha256_hex(&a.instructions)));
        Ok(sha256_hex(&format!("{source}\u{1f}{created:?}")))
    }
    fn problems(&self, db: &Connection, root: &Path, department: &str, payload: &Value) -> Vec<String> { self.problems_planned(db, root, department, payload, &[]) }
    fn problems_planned(&self, db: &Connection, _: &Path, department: &str, payload: &Value, earlier: &[&Value]) -> Vec<String> {
        let Ok(r) = resolve(db, department, payload, earlier) else { return vec!["providerUnavailable".into()] };
        setup_problems(db, &r.provider, r.model.as_deref(), r.effort.as_deref())
    }
    fn editable(&self) -> &'static [&'static str] { &["provider", "model", "effort"] }
    fn describe(&self, db: &Connection, root: &Path, department: &str, payload: &Value) -> io::Result<Preview> { self.describe_planned(db, root, department, payload, &[]) }
    fn describe_planned(&self, db: &Connection, _: &Path, department: &str, payload: &Value, earlier: &[&Value]) -> io::Result<Preview> {
        let name = name_of(payload)?;
        let r = resolve(db, department, payload, earlier)?;
        let given = payload.get("instructions").and_then(Value::as_str).map(|t| chat_storage::clean_instructions(t).unwrap_or_default());
        let (origin, instructions) = match (&r.source, given) {
            (Some(src), Some(text)) => (copies_line(src), format!("Instructions (its own instructions):\n{text}")),
            (Some(src), None) => (copies_line(src), format!("Instructions (the instructions of the agent it copies):\n{}", src.instructions)),
            (None, text) => ("From scratch: there is no agent to copy".to_owned(), format!("Instructions:\n{}", text.filter(|t| !t.is_empty()).unwrap_or_else(|| "(none)".into()))),
        };
        let reason = text_of(payload, "reason");
        let why = reason.map(|r| format!("Why: {r}\n")).unwrap_or_default();
        let text = format!("New agent: {name}\n{origin}\nProvider: {}\nModel: {}\nThinking level: {}\n{why}{instructions}",
            r.provider, r.model.as_deref().unwrap_or("default"), r.effort.as_deref().unwrap_or("default"));
        let providers = providers_offered(db)?;
        Ok(Preview { text, before: None, meta: json!({"name": name, "copiesFrom": r.source.as_ref().map(|s| s.name.clone()), "copiesFromNew": r.source.as_ref().is_some_and(|s| s.id.is_none()),
            "provider": r.provider, "model": r.model, "effort": r.effort, "reason": reason,
            "suggested": {"provider": text_of(payload, "provider"), "model": text_of(payload, "model"), "effort": text_of(payload, "effort")}, "available": providers}) })
    }
    fn apply(&self, db: &mut Connection, root: &Path, department: &str, payload: &Value) -> io::Result<Applied> {
        let name = name_of(payload)?;
        // An earlier agent of the batch is already created when this one runs, so its source is looked up in the database.
        let r = resolve(db, department, payload, &[])?;
        let created = match &r.source {
            Some(source) => chat_storage::duplicate_agent_with_skills_in(db, Some(root), source.id.as_deref().ok_or_else(|| code("unknownSource"))?, Some(department), Some(&name)),
            None => chat_storage::add_agent_in(db, &name, &r.provider, Some(department)),
        }.map_err(|e| match e.to_string().as_str() {
            "Agent name already exists there" => code("nameTaken"), "Invalid agent name" | "Invalid agent name or provider" => code("invalidName"), _ => e })?;
        let finish = (|| -> io::Result<()> {
            if let Some(text) = payload.get("instructions").and_then(Value::as_str) { chat_storage::set_agent_instructions_in(db, &created.id, text)?; }
            // The copy already has the source's values; only a choice that differs is written.
            db.execute("UPDATE agents SET provider=?2, default_model=?3, default_effort=?4, updated_at=CURRENT_TIMESTAMP WHERE id=?1", params![created.id, r.provider, r.model, r.effort]).map_err(db_err)?;
            Ok(())
        })();
        if let Err(e) = finish { let _ = agent_deletion::delete_in(db, root, &created.id, 0); return Err(e); }
        Ok(Applied { before: Value::Null, after: json!({"agentId": created.id, "name": created.name, "provider": r.provider, "model": r.model, "effort": r.effort}), undo: json!({"agentId": created.id}) })
    }
    fn undo(&self, db: &mut Connection, root: &Path, _: &str, applied: &Applied) -> io::Result<()> {
        // Never deleted for good: the agent goes to the restorable trash of phase E.
        let id = applied.undo["agentId"].as_str().ok_or_else(|| code("invalidChange"))?;
        agent_deletion::delete_in(db, root, id, 0).map(|_| ())
    }
}

fn copies_line(src: &Source) -> String {
    if src.id.is_none() { format!("Copies: {} (a new agent of this same proposal)", src.name) } else { format!("Copies: {} (guardrails and its own skills too)", src.name) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::{ProposedChange, apply_in, edit_in, propose_in, set_config_writes_in, state_in, undo_in};

    fn database() -> Connection {
        let mut db = Connection::open_in_memory().unwrap();
        chat_storage::prepare(&mut db).unwrap();
        db.execute_batch("PRAGMA foreign_keys=ON;
            INSERT INTO departments(id,name) VALUES('d1','Uno');
            INSERT INTO conversations(id,department_id,kind,agent_id,title) VALUES('g1','d1','general',NULL,'General');
            INSERT INTO agents(id,department_id,name,provider,default_model,default_effort,instructions,flow_position,flow_stage) VALUES
              ('a','d1','ana','claude','m1','high','Investiga.',1,1),('b','d1','beto','claude','m1',NULL,'Escribe.',2,2),('c','d1','caro','claude','m1',NULL,'Revisa.',NULL,NULL),
              ('k','d1','coord','claude','m1',NULL,'Planifica.',NULL,NULL);
            UPDATE agents SET is_coordinator=1 WHERE id='k';
            UPDATE departments SET coordinator_enabled=1 WHERE id='d1';
            UPDATE providers SET enabled=1 WHERE id IN ('claude','codex');").unwrap();
        set_config_writes_in(&db, "d1", true).unwrap();
        db
    }
    fn root() -> std::path::PathBuf { let p = std::env::temp_dir().join(format!("kinds-{}", uuid::Uuid::new_v4())); std::fs::create_dir_all(&p).unwrap(); p }
    fn change(kind: &str, payload: Value) -> ProposedChange { ProposedChange { kind: kind.into(), label: kind.into(), payload, depends_on: vec![] } }
    fn layout(stages: Value) -> ProposedChange { change(LAYOUT, json!({"stages": stages})) }
    fn create(payload: Value) -> ProposedChange { change(AGENT_CREATE, payload) }
    fn err<T>(r: io::Result<T>) -> String { r.err().expect("an error").to_string() }
    fn all(db: &Connection, state: &Value) -> Vec<String> { let _ = db; state["pending"]["changes"].as_array().unwrap().iter().map(|c| c["id"].as_str().unwrap().to_owned()).collect() }
    fn names(db: &Connection) -> Vec<Vec<String>> {
        let n = |id: &String| chat_storage::find_agent(db, id).unwrap().name;
        current_stages(db, "d1").unwrap().iter().map(|s| s.iter().map(n).collect()).collect()
    }
    fn pick(db: &Connection) -> Vec<String> { all(db, &state_in(db, "d1").unwrap()) }

    #[test]
    fn a_layout_reorders_activates_and_sets_parallel_stages_and_undo_restores_it() {
        let mut db = database();
        let r = root();
        let b = propose_in(&mut db, &r, "d1", "t", &[layout(json!([["caro"], ["beto", "ana"]]))], 1).unwrap();
        let s = state_in(&db, "d1").unwrap();
        assert_eq!(s["pending"]["changes"][0]["text"], "1. caro\n2. beto + ana  (in parallel)");
        assert_eq!(s["pending"]["changes"][0]["before"], "1. ana\n2. beto\nNot in the flow: caro");
        assert_eq!(names(&db), vec![vec!["ana"], vec!["beto"]], "a proposal writes nothing");
        { let sel = pick(&db); apply_in(&mut db, &r, "d1", &b, &sel, 2) }.unwrap();
        assert_eq!(names(&db), vec![vec!["caro"], vec!["beto", "ana"]]);
        undo_in(&mut db, &r, &b, 3).unwrap();
        assert_eq!(names(&db), vec![vec!["ana"], vec!["beto"]]);
    }

    #[test]
    fn a_layout_leaving_an_agent_out_deactivates_it_and_bad_layouts_are_rejected() {
        let mut db = database();
        let r = root();
        let b = propose_in(&mut db, &r, "d1", "t", &[layout(json!([["beto"]]))], 1).unwrap();
        { let sel = pick(&db); apply_in(&mut db, &r, "d1", &b, &sel, 2) }.unwrap();
        assert_eq!(names(&db), vec![vec!["beto"]]);
        assert_eq!(db.query_row("SELECT enabled FROM agents WHERE id='a'", [], |r| r.get::<_, i64>(0)).unwrap(), 1, "inactive, never deleted");
        for (stages, code) in [(json!([]), "invalidChange"), (json!([[]]), "invalidChange"), (json!([["beto", "Beto"]]), "duplicateAgent"), (json!([["coord"]]), "unknownAgent"), (json!([["nadie"]]), "unknownAgent"), (json!("x"), "invalidChange")] {
            assert_eq!(err(propose_in(&mut db, &r, "d1", "t", &[layout(stages)], 3)), format!("config.{code}"));
        }
    }

    #[test]
    fn a_new_agent_copies_the_source_and_undo_sends_it_to_the_trash() {
        let mut db = database();
        let r = root();
        let b = propose_in(&mut db, &r, "d1", "t", &[create(json!({"name": "Dani", "copyFrom": "ana", "instructions": "Revisas el codigo."}))], 1).unwrap();
        let s = state_in(&db, "d1").unwrap();
        let text = s["pending"]["changes"][0]["text"].as_str().unwrap();
        assert!(text.contains("New agent: Dani") && text.contains("Copies: ana") && text.contains("Revisas el codigo."), "{text}");
        assert!(chat_storage::name_taken(&db, Some("d1"), "Dani").unwrap() == false, "a proposal creates nothing");
        { let sel = pick(&db); apply_in(&mut db, &r, "d1", &b, &sel, 2) }.unwrap();
        let created = agents_of(&db, "d1").unwrap().into_iter().find(|(_, n)| n == "Dani").expect("created").0;
        let a = chat_storage::find_agent(&db, &created).unwrap();
        assert_eq!((a.provider.as_str(), a.default_model.as_deref(), a.default_effort.as_deref(), a.instructions.as_str()), ("claude", Some("m1"), Some("high"), "Revisas el codigo."));
        assert_eq!(names(&db), vec![vec!["ana"], vec!["beto"]], "a new agent is inactive until a layout places it");
        undo_in(&mut db, &r, &b, 3).unwrap();
        assert!(!agents_of(&db, "d1").unwrap().iter().any(|(_, n)| n == "Dani"), "the agent left the department (restorable trash)");
    }

    #[test]
    fn an_agent_and_a_layout_that_uses_it_form_one_batch_with_an_automatic_dependency() {
        let mut db = database();
        let r = root();
        let b = propose_in(&mut db, &r, "d1", "t", &[create(json!({"name": "Dani"})), layout(json!([["ana"], ["Dani"]]))], 1).unwrap();
        let s = state_in(&db, "d1").unwrap();
        assert_eq!(s["pending"]["changes"][1]["dependsOn"], json!([0]), "the layout belongs to the agent it places");
        assert!(s["pending"]["changes"][1]["text"].as_str().unwrap().contains("Dani (new)"));
        let ids = pick(&db);
        assert_eq!(err(apply_in(&mut db, &r, "d1", &b, &[ids[1].clone()], 2)), "config.dependency");
        apply_in(&mut db, &r, "d1", &b, &ids, 3).unwrap();
        assert_eq!(names(&db), vec![vec!["ana"], vec!["Dani"]]);
        undo_in(&mut db, &r, &b, 4).unwrap();
        assert_eq!(names(&db), vec![vec!["ana"], vec!["beto"]]);
        assert!(!agents_of(&db, "d1").unwrap().iter().any(|(_, n)| n == "Dani"));
    }

    #[test]
    fn the_layout_may_not_name_an_agent_nobody_creates() {
        let mut db = database();
        assert_eq!(err(propose_in(&mut db, &root(), "d1", "t", &[layout(json!([["Dani"]]))], 1)), "config.unknownAgent");
    }

    #[test]
    fn invalid_new_agents_are_rejected_and_the_default_source_is_the_first_agent() {
        let mut db = database();
        let r = root();
        for (payload, code) in [(json!({"name": "ana"}), "nameTaken"), (json!({"name": ""}), "invalidChange"), (json!({"name": "x".repeat(25)}), "invalidName"), (json!({"name": "Dani", "copyFrom": "nadie"}), "unknownSource"),
            (json!({"name": "Dani", "instructions": "a".repeat(9000)}), "invalidInstructions"), (json!({"name": "Dani", "model": "bad model!"}), "invalidChange"), (json!({"name": "Dani", "provider": 3}), "invalidChange")] {
            assert_eq!(err(propose_in(&mut db, &r, "d1", "t", &[create(payload)], 1)), format!("config.{code}"));
        }
        let b = propose_in(&mut db, &r, "d1", "t", &[create(json!({"name": "Dani"}))], 1).unwrap();
        let s = state_in(&db, "d1").unwrap();
        assert_eq!(s["pending"]["changes"][0]["meta"]["copiesFrom"], "ana");
        dismiss(&db, &b);
    }
    fn dismiss(db: &Connection, b: &str) { super::super::dismiss_in(db, "d1", b).unwrap(); }

    #[test]
    fn an_unavailable_provider_or_model_is_flagged_blocks_apply_and_the_user_can_fix_it() {
        let mut db = database();
        let r = root();
        db.execute("UPDATE providers SET selected_models='[\"m1\",\"m2\"]' WHERE id='claude'", []).unwrap();
        let b = propose_in(&mut db, &r, "d1", "t", &[create(json!({"name": "Dani", "provider": "antigravity", "model": "gemini-x"}))], 1).unwrap();
        let c = state_in(&db, "d1").unwrap()["pending"]["changes"][0].clone();
        assert_eq!(c["problems"], json!(["providerUnavailable"]), "flagged, not rejected");
        assert_eq!(c["editable"], json!(["provider", "model", "effort"]));
        assert_eq!(c["meta"]["suggested"]["provider"], "antigravity");
        assert!(c["meta"]["available"].as_array().unwrap().iter().all(|p| p["id"] != "antigravity"), "only enabled providers are offered");
        let ids = pick(&db);
        assert_eq!(err(apply_in(&mut db, &r, "d1", &b, &ids, 2)), "config.hasProblems");
        assert_eq!(err(edit_in(&mut db, &r, "d1", &b, &ids[0], &json!({"name": "Otro"}))), "config.notEditable", "only the dropdown fields can change");
        edit_in(&mut db, &r, "d1", &b, &ids[0], &json!({"provider": "claude", "model": "m9"})).unwrap();
        assert_eq!(state_in(&db, "d1").unwrap()["pending"]["changes"][0]["problems"], json!(["modelUnavailable"]));
        edit_in(&mut db, &r, "d1", &b, &ids[0], &json!({"model": "m2", "effort": "low"})).unwrap();
        let s = state_in(&db, "d1").unwrap();
        assert_eq!(s["pending"]["changes"][0]["problems"], json!([]));
        assert_eq!(s["pending"]["stale"], false, "editing keeps the draft current");
        { let sel = pick(&db); apply_in(&mut db, &r, "d1", &b, &sel, 3) }.unwrap();
        let id = agents_of(&db, "d1").unwrap().into_iter().find(|(_, n)| n == "Dani").unwrap().0;
        let a = chat_storage::find_agent(&db, &id).unwrap();
        assert_eq!((a.provider.as_str(), a.default_model.as_deref(), a.default_effort.as_deref()), ("claude", Some("m2"), Some("low")));
    }

    #[test]
    fn another_provider_does_not_inherit_the_source_model_and_an_effort_needs_a_model() {
        let mut db = database();
        let r = root();
        propose_in(&mut db, &r, "d1", "t", &[create(json!({"name": "Dani", "provider": "codex"}))], 1).unwrap();
        let c = state_in(&db, "d1").unwrap()["pending"]["changes"][0].clone();
        assert_eq!((c["meta"]["provider"].clone(), c["meta"]["model"].clone(), c["meta"]["effort"].clone(), c["problems"].clone()), (json!("codex"), Value::Null, Value::Null, json!([])));
        let b = state_in(&db, "d1").unwrap()["pending"]["id"].as_str().unwrap().to_owned();
        let id = pick(&db)[0].clone();
        edit_in(&mut db, &r, "d1", &b, &id, &json!({"effort": "high"})).unwrap();
        assert_eq!(state_in(&db, "d1").unwrap()["pending"]["changes"][0]["problems"], json!(["effortNeedsModel"]));
        edit_in(&mut db, &r, "d1", &b, &id, &json!({"effort": "bogus", "model": "gpt-x"})).unwrap();
        assert_eq!(state_in(&db, "d1").unwrap()["pending"]["changes"][0]["problems"], json!(["effortInvalid"]));
    }

    /// A department with only its coordinator: nothing to copy.
    fn empty_department() -> Connection {
        let db = database();
        db.execute_batch("DELETE FROM agents WHERE id IN ('a','b','c');").unwrap();
        db
    }

    #[test]
    fn the_first_agent_of_an_empty_department_is_created_from_scratch_and_the_user_picks_the_setup() {
        let mut db = empty_department();
        let r = root();
        assert!(agents_of(&db, "d1").unwrap().is_empty());
        let b = propose_in(&mut db, &r, "d1", "t", &[create(json!({"name": "Dani", "instructions": "Escribes los informes."}))], 1).unwrap();
        let c = state_in(&db, "d1").unwrap()["pending"]["changes"][0].clone();
        assert_eq!(c["meta"]["copiesFrom"], Value::Null);
        assert_eq!((c["meta"]["provider"].clone(), c["meta"]["model"].clone(), c["meta"]["effort"].clone(), c["problems"].clone()), (json!("claude"), Value::Null, Value::Null, json!([])), "the provider defaults to the first enabled one");
        let text = c["text"].as_str().unwrap();
        assert!(text.contains("New agent: Dani") && text.contains("From scratch") && text.contains("Escribes los informes.") && !text.contains("Copies:"), "{text}");
        assert!(c["meta"]["available"].as_array().unwrap().iter().all(|p| p["id"] == "claude" || p["id"] == "codex"), "only enabled providers are offered");
        assert!(!agents_of(&db, "d1").unwrap().iter().any(|(_, n)| n == "Dani"), "a proposal creates nothing");
        let id = pick(&db)[0].clone();
        edit_in(&mut db, &r, "d1", &b, &id, &json!({"provider": "codex", "model": "gpt-x", "effort": "low"})).unwrap();
        { let sel = pick(&db); apply_in(&mut db, &r, "d1", &b, &sel, 2) }.unwrap();
        let created = agents_of(&db, "d1").unwrap().into_iter().find(|(_, n)| n == "Dani").expect("created").0;
        let a = chat_storage::find_agent(&db, &created).unwrap();
        assert_eq!((a.provider.as_str(), a.default_model.as_deref(), a.default_effort.as_deref(), a.instructions.as_str(), a.department_id.as_deref()), ("codex", Some("gpt-x"), Some("low"), "Escribes los informes.", Some("d1")));
        assert!(!a.is_coordinator && a.flow_position.is_none(), "a new agent starts outside the flow");
        undo_in(&mut db, &r, &b, 3).unwrap();
        assert!(agents_of(&db, "d1").unwrap().is_empty(), "Undo sends it to the restorable trash");
    }

    #[test]
    fn a_new_agent_defaults_to_claude_not_to_the_alphabetical_first_and_shows_the_reason() {
        let mut db = empty_department();
        let r = root();
        db.execute("UPDATE providers SET enabled=1 WHERE id IN ('antigravity','claude','codex')", []).unwrap();
        let offered: Vec<Value> = providers_offered(&db).unwrap().iter().map(|p| p["id"].clone()).collect();
        assert_eq!(offered, vec![json!("claude"), json!("codex"), json!("antigravity")], "antigravity used to come first by its id");
        propose_in(&mut db, &r, "d1", "t", &[create(json!({"name": "Dani"})),
            create(json!({"name": "Rev", "provider": "codex", "reason": "A different provider than the author reviews with fresh eyes."}))], 1).unwrap();
        let s = state_in(&db, "d1").unwrap();
        let (a, b) = (&s["pending"]["changes"][0], &s["pending"]["changes"][1]);
        assert_eq!((a["meta"]["provider"].clone(), a["meta"]["reason"].clone()), (json!("claude"), Value::Null));
        assert_eq!(b["meta"]["provider"], "codex");
        assert_eq!(b["meta"]["reason"], "A different provider than the author reviews with fresh eyes.");
        assert!(b["text"].as_str().unwrap().contains("Why: A different provider"), "{}", b["text"]);
        for reason in [json!("x".repeat(201)), json!("two\nlines"), json!(7)] {
            assert_eq!(err(AgentCreate.validate(&db, &r, "d1", &json!({"name": "Eva", "reason": reason}))), "config.invalidChange");
        }
    }

    #[test]
    fn an_empty_department_without_an_enabled_provider_flags_it_and_blocks_apply() {
        let mut db = empty_department();
        let r = root();
        db.execute("UPDATE providers SET enabled=0", []).unwrap();
        let b = propose_in(&mut db, &r, "d1", "t", &[create(json!({"name": "Dani"}))], 1).unwrap();
        assert_eq!(state_in(&db, "d1").unwrap()["pending"]["changes"][0]["problems"], json!(["providerUnavailable"]));
        assert_eq!(err({ let sel = pick(&db); apply_in(&mut db, &r, "d1", &b, &sel, 2) }), "config.hasProblems");
    }

    #[test]
    fn from_scratch_creation_is_only_for_an_empty_department() {
        let mut db = empty_department();
        let r = root();
        assert_eq!(err(propose_in(&mut db, &r, "d1", "t", &[create(json!({"name": "Dani", "copyFrom": "nadie"}))], 1)), "config.unknownSource", "nothing to copy from");
        assert_eq!(err(propose_in(&mut db, &r, "d1", "t", &[create(json!({"name": "Dani", "copyFrom": "Dani"}))], 1)), "config.unknownSource", "an agent cannot copy itself");
        // With agents, an agent without copyFrom is a COPY of the first one, never a from-scratch agent.
        let mut db = database();
        let b = propose_in(&mut db, &r, "d1", "t", &[create(json!({"name": "Dani"}))], 1).unwrap();
        let c = state_in(&db, "d1").unwrap()["pending"]["changes"][0].clone();
        assert_eq!((c["meta"]["copiesFrom"].clone(), c["meta"]["provider"].clone(), c["meta"]["model"].clone()), (json!("ana"), json!("claude"), json!("m1")));
        assert!(c["text"].as_str().unwrap().contains("Copies: ana"));
        dismiss(&db, &b);
    }

    fn agent(db: &Connection, name: &str) -> chat_storage::DepartmentAgent {
        let id = agents_of(db, "d1").unwrap().into_iter().find(|(_, n)| n == name).unwrap_or_else(|| panic!("{name} exists")).0;
        chat_storage::find_agent(db, &id).unwrap()
    }

    #[test]
    fn one_batch_creates_a_whole_team_from_scratch_in_an_empty_department() {
        let mut db = empty_department();
        let r = root();
        let team = [create(json!({"name": "Disenador", "instructions": "Disenas las mecanicas y los niveles del juego en Godot."})),
            create(json!({"name": "Programador", "instructions": "Escribes GDScript limpio para el juego."})),
            create(json!({"name": "Artista", "instructions": "Creas el arte y los sonidos."})),
            layout(json!([["Disenador"], ["Programador", "Artista"]]))];
        let b = propose_in(&mut db, &r, "d1", "t", &team, 1).unwrap();
        let s = state_in(&db, "d1").unwrap();
        let changes = s["pending"]["changes"].as_array().unwrap();
        for (i, name) in ["Disenador", "Programador", "Artista"].iter().enumerate() {
            let text = changes[i]["text"].as_str().unwrap();
            assert!(text.contains(&format!("New agent: {name}")) && text.contains("From scratch") && !text.contains("Copies:"), "{text}");
            assert_eq!(changes[i]["meta"]["copiesFrom"], Value::Null, "every agent of an empty department is made from scratch");
        }
        assert!(changes[1]["text"].as_str().unwrap().contains("Escribes GDScript"), "the card shows each agent's instructions in full");
        assert_eq!(changes[3]["dependsOn"], json!([0, 1, 2]), "the layout belongs to the three agents it places");
        assert!(agents_of(&db, "d1").unwrap().is_empty(), "a proposal creates nothing");
        { let sel = pick(&db); apply_in(&mut db, &r, "d1", &b, &sel, 2) }.unwrap();
        for (name, text) in [("Disenador", "mecanicas"), ("Programador", "GDScript"), ("Artista", "arte")] {
            let a = agent(&db, name);
            assert!(a.instructions.contains(text) && !a.is_coordinator, "{name} has its own instructions, not another agent's");
        }
        assert_eq!(names(&db), vec![vec!["Disenador"], vec!["Programador", "Artista"]]);
        undo_in(&mut db, &r, &b, 3).unwrap();
        assert!(agents_of(&db, "d1").unwrap().is_empty(), "Undo takes the whole team back out");
    }

    #[test]
    fn an_agent_of_the_batch_can_be_copied_by_a_later_one_and_inherits_the_setup_the_user_picked() {
        let mut db = empty_department();
        let r = root();
        let b = propose_in(&mut db, &r, "d1", "t", &[create(json!({"name": "Base", "instructions": "Eres la base."})),
            create(json!({"name": "Hijo", "copyFrom": "base", "instructions": "Eres el hijo."}))], 1).unwrap();
        let s = state_in(&db, "d1").unwrap();
        let child = s["pending"]["changes"][1].clone();
        assert_eq!(child["dependsOn"], json!([0]), "copying an agent of the batch makes it depend on it");
        assert_eq!((child["meta"]["copiesFrom"].clone(), child["meta"]["copiesFromNew"].clone()), (json!("Base"), json!(true)));
        assert!(child["text"].as_str().unwrap().contains("Copies: Base (a new agent of this same proposal)") && child["text"].as_str().unwrap().contains("Eres el hijo."));
        let ids = pick(&db);
        assert_eq!(err(apply_in(&mut db, &r, "d1", &b, &[ids[1].clone()], 2)), "config.dependency", "unticking the source unticks its copy");
        // The user changes the source's setup in its card: the copy follows it.
        edit_in(&mut db, &r, "d1", &b, &ids[0], &json!({"provider": "codex", "model": "gpt-x", "effort": "low"})).unwrap();
        let child = state_in(&db, "d1").unwrap()["pending"]["changes"][1].clone();
        assert_eq!((child["meta"]["provider"].clone(), child["meta"]["model"].clone(), child["meta"]["effort"].clone()), (json!("codex"), json!("gpt-x"), json!("low")));
        apply_in(&mut db, &r, "d1", &b, &ids, 3).unwrap();
        let (base, hijo) = (agent(&db, "Base"), agent(&db, "Hijo"));
        assert_eq!((hijo.provider.as_str(), hijo.default_model.as_deref(), hijo.default_effort.as_deref(), hijo.instructions.as_str()), ("codex", Some("gpt-x"), Some("low"), "Eres el hijo."));
        assert_eq!(base.instructions, "Eres la base.");
        undo_in(&mut db, &r, &b, 4).unwrap();
        assert!(agents_of(&db, "d1").unwrap().is_empty());
    }

    #[test]
    fn copying_an_agent_of_the_batch_that_comes_later_or_repeating_a_name_is_rejected() {
        let mut db = empty_department();
        let r = root();
        assert_eq!(err(propose_in(&mut db, &r, "d1", "t", &[create(json!({"name": "Hijo", "copyFrom": "Base"})), create(json!({"name": "Base"}))], 1)), "config.unknownSource", "the source must come first");
        assert_eq!(err(propose_in(&mut db, &r, "d1", "t", &[create(json!({"name": "Base"})), create(json!({"name": "base"}))], 1)), "config.nameTaken", "two agents of a batch cannot share a name");
    }

    #[test]
    fn a_team_added_to_a_department_with_agents_copies_unless_it_names_a_batch_agent() {
        let mut db = database();
        let r = root();
        let b = propose_in(&mut db, &r, "d1", "t", &[create(json!({"name": "Uno", "copyFrom": "ana"})), create(json!({"name": "Dos", "copyFrom": "Uno", "instructions": "Eres dos."})), create(json!({"name": "Tres"}))], 1).unwrap();
        let s = state_in(&db, "d1").unwrap();
        let metas: Vec<Value> = s["pending"]["changes"].as_array().unwrap().iter().map(|c| c["meta"]["copiesFrom"].clone()).collect();
        assert_eq!(metas, vec![json!("ana"), json!("Uno"), json!("ana")]);
        { let sel = pick(&db); apply_in(&mut db, &r, "d1", &b, &sel, 2) }.unwrap();
        assert_eq!((agent(&db, "Dos").default_effort, agent(&db, "Dos").instructions), (Some("high".to_owned()), "Eres dos.".to_owned()), "a copy of a copy keeps the original's setup");
    }

    #[test]
    fn errors_reach_the_coordinator_as_clear_sentences_not_codes() {
        for code in ["config.invalidChange", "config.invalidName", "config.nameTaken", "config.invalidInstructions", "config.unknownSource", "config.unknownAgent", "config.duplicateAgent",
            "config.unsupportedKind", "config.invalidDependency", "config.tooMany", "config.tooLarge", "config.empty", "config.pending", "config.disabled", "flow.locked"] {
            let text = super::super::explain(code);
            assert!(text.len() > 20 && !text.contains("config.") && !text.contains("noSource"), "{code} -> {text}");
        }
        assert!(super::super::explain("config.unknownSource").contains("EARLIER agent.create"));
        assert!(super::super::explain("config.invalidArguments: missing field `kind`").contains("missing field `kind`"));
        assert_eq!(super::super::explain("something else"), "something else", "unknown messages pass through");
    }

    #[test]
    fn nothing_is_applied_while_a_flow_runs_or_when_the_team_changed() {
        let mut db = database();
        let r = root();
        let b = propose_in(&mut db, &r, "d1", "t", &[layout(json!([["beto"], ["ana"]]))], 1).unwrap();
        db.execute("INSERT INTO flows(id,department_id,conversation_id,mode,language,request,status) VALUES('f','d1','g1','simulated','es','x','running')", []).unwrap();
        assert_eq!(err({ let sel = pick(&db); apply_in(&mut db, &r, "d1", &b, &sel, 2) }), "flow.locked");
        db.execute("UPDATE flows SET status='done'", []).unwrap();
        flow_store::set_stages_in(&mut db, "d1", &[vec!["a".into(), "b".into()]]).unwrap();
        assert_eq!(err({ let sel = pick(&db); apply_in(&mut db, &r, "d1", &b, &sel, 3) }), "config.stale");
    }

    #[test]
    fn undo_is_refused_when_the_flow_changed_after_apply() {
        let mut db = database();
        let r = root();
        let b = propose_in(&mut db, &r, "d1", "t", &[layout(json!([["beto"], ["ana"]]))], 1).unwrap();
        { let sel = pick(&db); apply_in(&mut db, &r, "d1", &b, &sel, 2) }.unwrap();
        flow_store::set_stages_in(&mut db, "d1", &[vec!["a".into()]]).unwrap();
        assert_eq!(err(undo_in(&mut db, &r, &b, 3)), "config.undoChanged");
        assert_eq!(names(&db), vec![vec!["ana"]], "the user's later change is untouched");
    }
}
