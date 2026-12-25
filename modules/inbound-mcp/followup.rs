//! Follow-ups (`send_followup`): a message from an outside tool ABOUT an existing task.
//!
//! A follow-up never acts by itself. It is an Inbox item (`kind='followup'`) that waits for the user's Accept, like a new request. What it
//! would do is decided from the task's CURRENT state and told to the client explicitly, both when it is sent (a preview) and when the user
//! decides (the outcome):
//! * `to: "step"`: the text is added to the indications of one step of the unfinished flow (`flow_store::add_steering_in`). `when` says what
//!   really happens: `now` (the step is working: it restarts at once with the indication; files it changed stay), `whenStepStarts` (the step has
//!   not started) or `onRetry` (the step failed and waits for the user's Retry).
//! * `to: "coordinator"`: the text goes to the coordinator as a message (`planMessage`) while the plan is still a draft, or when the accepted
//!   request got no plan yet. A new plan revision, if any, needs the user's approval again.
//! The target is recomputed inside one IMMEDIATE transaction when the user accepts. If the task finished, the plan was replaced or discarded,
//! the plan revision or flow is not the one seen, or the step already finished, the follow-up is REFUSED as stale (status `rejected`, outcome with
//! the reason) and nothing is applied. Accepting twice cannot apply twice (only one pending -> accepted claim wins). No automatic mode.
use super::inbound_store::{self as store, Item, Principal};
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::io;

fn db_err(e: rusqlite::Error) -> io::Error { io::Error::other(e) }
fn code(c: &str) -> io::Error { io::Error::other(format!("inbound.{c}")) }
fn stale(why: &str) -> io::Error { io::Error::other(format!("inbound.staleTarget: {why}")) }

/// Where a follow-up would go, as seen at one moment.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Target {
    /// "step" or "coordinator".
    pub route: String,
    /// The plan (= the task id) when there is one.
    pub plan_id: Option<String>,
    pub plan_revision: Option<i64>,
    pub flow_id: Option<String>,
    pub step: Option<i64>,
    pub agent: Option<String>,
    /// Status of the step when seen (running, pending, failed).
    pub step_status: Option<String>,
    /// The chat of the accepted request, for the coordinator route.
    pub conversation: Option<String>,
}

/// What the client is told: where it goes and WHEN it really takes effect.
pub(super) fn applies(t: &Target, preview: bool) -> Value {
    let (when, effect) = match (t.route.as_str(), t.step_status.as_deref()) {
        ("step", Some("running")) => ("now", "The step is working now: it restarts at once with your instruction added; files it already changed stay."),
        ("step", Some("failed")) => ("onRetry", "The step failed and waits for the user: your instruction goes with its next attempt, when the user retries it."),
        ("step", _) => ("whenStepStarts", "The step has not started: your instruction is saved and goes with it when it starts."),
        _ => ("now", "The coordinator reads it as a message. If it changes the plan, the new draft needs the user's approval again."),
    };
    json!({"to": t.route, "taskId": t.plan_id, "planRevision": t.plan_revision, "step": t.step, "agent": t.agent, "when": when, "effect": effect, "preview": preview,
        "note": if preview { "This is where it would go if the user accepted it now. It is only applied when the user accepts it in the app, and the target is checked again then." } else { "Applied." }})
}

/// The destination of a follow-up about `plan` (or, with no plan, about an accepted request still with the coordinator), from the CURRENT state.
/// `step`: the position the client chose (or the one seen earlier, when revalidating). Errors: `inbound.staleTarget: <why>` for a task that no longer
/// takes it, `inbound.ambiguousStep` / `inbound.invalidStep` when the step must be chosen.
pub(super) fn route_now(db: &Connection, plan_id: Option<&str>, conversation: Option<&str>, step: Option<i64>) -> io::Result<Target> {
    let Some(plan_id) = plan_id else {
        return Ok(Target { route: "coordinator".into(), plan_id: None, plan_revision: None, flow_id: None, step: None, agent: None, step_status: None, conversation: conversation.map(str::to_owned) });
    };
    let plan = super::plan_store::load_in(db, plan_id).map_err(|_| stale("planGone"))?;
    match plan.status.as_str() {
        "draft" => Ok(Target { route: "coordinator".into(), plan_id: Some(plan.id), plan_revision: Some(plan.revision), flow_id: None, step: None, agent: None, step_status: None, conversation: Some(plan.conversation_id) }),
        "discarded" | "superseded" => Err(stale("planClosed")),
        "approved" | "running" | "done" => {
            let Some(flow_id) = plan.flow_id.clone() else { return Err(stale("planChanged")) };
            let flow = super::flow_store::load_in(db, &flow_id).map_err(|_| stale("planChanged"))?;
            if !matches!(flow.status.as_str(), "running" | "failed" | "interrupted") { return Err(stale("taskFinished")); }
            let open: Vec<_> = flow.steps.iter().filter(|s| matches!(s.status.as_str(), "running" | "failed" | "pending")).collect();
            let chosen = match step {
                Some(p) => *open.iter().find(|s| s.position == p).ok_or_else(|| if flow.steps.iter().any(|s| s.position == p) { stale("stepChanged") } else { code("invalidStep") })?,
                None => {
                    let active: Vec<_> = open.iter().filter(|s| matches!(s.status.as_str(), "running" | "failed")).copied().collect();
                    let pool: Vec<_> = if active.is_empty() { let first = open.iter().map(|s| s.stage).min(); open.iter().filter(|s| Some(s.stage) == first).copied().collect() } else { active };
                    match pool.as_slice() {
                        [one] => *one,
                        [] => return Err(stale("taskFinished")),
                        many => return Err(io::Error::other(format!("inbound.ambiguousStep: several steps could take it ({}); choose one with \"step\"", many.iter().map(|s| format!("{} = {}", s.position, s.agent_name)).collect::<Vec<_>>().join(", ")))),
                    }
                }
            };
            Ok(Target { route: "step".into(), plan_id: Some(plan.id), plan_revision: Some(plan.revision), flow_id: Some(flow_id), step: Some(chosen.position), agent: Some(chosen.agent_name.clone()), step_status: Some(chosen.status.clone()), conversation: None })
        }
        _ => Err(stale("planChanged")),
    }
}

/// Sends a follow-up: resolves what `id` names (an accepted Inbox item of THIS token, or the plan the engine linked to it), previews where it would go
/// and files it as a PENDING item. The same text sent again while it is pending returns the same item (`duplicate: true`); a different text while one
/// is pending for the same task is refused ("inbound.followupPending").
pub(super) fn send_in(db: &Connection, who: &Principal, department: &str, id: &str, text: &str, step: Option<i64>) -> io::Result<Value> {
    let text = store::clean_text(text, store::MAX_TEXT_CHARS, "emptyText")?;
    store::require_coordinator_on(db, department)?;
    store::expire_in(db)?;
    // Only what THIS token asked for: its own accepted request, named by its inboxId or by the plan the engine linked to it. Anything else
    // (another token's item or task, a task nobody sent through this token, an unknown id) gets the same answer, so nothing is revealed.
    let mut item = match store::own_item_by_ref_in(db, &who.token_id, id)? { Some(i) if i.department_id == department => i, _ => return Err(io::Error::other("task.notFound")) };
    if item.kind != "task" { return Err(code("invalidTarget")); }
    if item.status != "accepted" { return Err(code("notAccepted")); }
    store::link_plan_in(db, &mut item)?;
    let (parent, plan_id, conversation, title) = (Some(item.id.clone()), item.plan_id.clone(), item.conversation_id.clone(), if item.title.is_empty() { item.text.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(60).collect() } else { item.title.clone() });
    let target = route_now(db, plan_id.as_deref(), conversation.as_deref(), step)?;
    // Duplicates: one pending follow-up per token and task.
    let key = target.plan_id.clone().or_else(|| parent.clone()).unwrap_or_default();
    let mut q = db.prepare("SELECT id, text, target FROM inbound_items WHERE token_id=?1 AND kind='followup' AND status='pending' AND department_id=?2").map_err(db_err)?;
    let pending: Vec<(String, String, Option<String>)> = q.query_map(params![who.token_id, department], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).map_err(db_err)?.collect::<rusqlite::Result<_>>().map_err(db_err)?;
    for (other, other_text, other_target) in pending {
        let same_task = other_target.and_then(|t| serde_json::from_str::<Target>(&t).ok()).is_some_and(|t| t.plan_id.clone().or_else(|| parent.clone()).unwrap_or_default() == key);
        if !same_task { continue; }
        if other_text == text { return Ok(answer(&store::item_in(db, &other)?, &target, true)); }
        return Err(code("followupPending"));
    }
    let pending_all: i64 = db.query_row("SELECT COUNT(*) FROM inbound_items WHERE department_id=?1 AND status='pending'", [department], |r| r.get(0)).map_err(db_err)?;
    if pending_all >= store::MAX_PENDING { return Err(code("inboxFull")); }
    let new_id = uuid::Uuid::new_v4().to_string();
    let title = title.strip_prefix("[via ").and_then(|t| t.split_once("] ")).map(|(_, rest)| rest.to_owned()).unwrap_or(title);
    let title: String = format!("Follow-up: {}", if title.is_empty() { "task" } else { title.as_str() }).chars().take(store::MAX_TITLE_CHARS).collect();
    db.execute("INSERT INTO inbound_items(id, department_id, token_id, token_name, title, text, kind, parent_id, target, conversation_id) VALUES(?1,?2,?3,?4,?5,?6,'followup',?7,?8,?9)",
        params![new_id, department, who.token_id, who.name, title, text, parent, serde_json::to_string(&target).unwrap_or_default(), target.conversation]).map_err(db_err)?;
    Ok(answer(&store::item_in(db, &new_id)?, &target, false))
}
fn answer(item: &Item, target: &Target, duplicate: bool) -> Value {
    json!({"inboxId": item.id, "kind": "followup", "status": item.status, "duplicate": duplicate, "departmentId": item.department_id, "parentId": item.parent_id, "applies": applies(target, true),
        "note": "Waiting in the user's Inbox. Nothing is delivered until the user accepts it in the app; the target is checked again then and a stale one is refused. Follow it with get_task_status using the inboxId (its `outcome` says what happened)."})
}

/// What accepting did, for the caller to finish (wake a restarted step, or send the message to the coordinator).
#[derive(Debug)]
pub(super) enum Applied { Step { flow: String, position: i64, restart: bool }, Coordinator { conversation: String } }

/// The user's Accept of a follow-up: claims it and revalidates the target in ONE immediate transaction. Stale -> the item becomes `rejected` with the
/// reason and the error `inbound.staleTarget: <why>` comes back; nothing was applied. A step route adds the indication here; a coordinator route only
/// claims (the caller then starts the coordinator turn and calls `give_back_in` if that fails).
pub(super) fn accept_in(db: &mut Connection, id: &str) -> io::Result<Applied> {
    store::expire_in(db)?;
    let tx = db.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate).map_err(db_err)?;
    let item = store::item_in(&tx, id)?;
    if item.kind != "followup" { return Err(code("notAFollowup")); }
    if item.status != "pending" { return Err(code("alreadyDecided")); }
    let seen: Target = item.target.clone().and_then(|t| serde_json::from_value(t).ok()).ok_or_else(|| code("invalidTarget"))?;
    let refuse = |tx: &Connection, why: &str| -> io::Result<()> {
        tx.execute("UPDATE inbound_items SET status='rejected', decided_at=CURRENT_TIMESTAMP, outcome=?2 WHERE id=?1 AND status='pending'", params![id, json!({"result": "refused", "reason": "staleTarget", "why": why}).to_string()]).map(|_| ()).map_err(db_err)
    };
    let now = match route_now(&tx, seen.plan_id.as_deref(), seen.conversation.as_deref(), seen.step) {
        Ok(t) => t,
        Err(e) if e.to_string().starts_with("inbound.staleTarget") => { let why = e.to_string().split(": ").nth(1).unwrap_or("changed").to_owned(); refuse(&tx, &why)?; tx.commit().map_err(db_err)?; return Err(e); }
        Err(e) => { let why = "stepChanged"; if e.to_string().starts_with("inbound.invalidStep") { refuse(&tx, why)?; tx.commit().map_err(db_err)?; return Err(stale(why)); } return Err(e); }
    };
    let changed = now.route != seen.route || now.plan_revision != seen.plan_revision || now.flow_id != seen.flow_id || now.step != seen.step;
    if changed {
        let why = if now.plan_revision != seen.plan_revision { "planChanged" } else if now.flow_id != seen.flow_id { "planChanged" } else { "stepChanged" };
        refuse(&tx, why)?; tx.commit().map_err(db_err)?; return Err(stale(why));
    }
    let when = applies(&now, false)["when"].clone();
    let outcome = |extra: Value| { let mut o = json!({"result": "applied", "to": now.route, "taskId": now.plan_id, "step": now.step, "agent": now.agent, "when": when}); if let (Some(o), Some(e)) = (o.as_object_mut(), extra.as_object()) { o.extend(e.clone()); } o.to_string() };
    match now.route.as_str() {
        "step" => {
            let (flow, position) = (now.flow_id.clone().unwrap_or_default(), now.step.unwrap_or_default());
            let text = format!("[via {}] {}", item.token_name, item.text);
            super::flow_store::add_steering_in(&tx, &flow, position, &text).map_err(|e| if e.to_string() == "flow.steeringTooLong" { code("steeringTooLong") } else { e })?;
            super::task_interventions::record_in(&tx, &flow, "externalFollowup", "human", Some(position), None, Some(&format!("inbound:{id}")));
            tx.execute("UPDATE inbound_items SET status='accepted', decided_at=CURRENT_TIMESTAMP, outcome=?2 WHERE id=?1 AND status='pending'", params![id, outcome(json!({"restart": if now.step_status.as_deref() == Some("running") { "pending" } else { "none" }}))]).map_err(db_err)?;
            tx.commit().map_err(db_err)?;
            Ok(Applied::Step { flow, position, restart: now.step_status.as_deref() == Some("running") })
        }
        _ => {
            let conversation: String = match now.conversation.clone() { Some(c) => c, None => return Err(code("invalidTarget")) };
            tx.execute("UPDATE inbound_items SET status='accepted', decided_at=CURRENT_TIMESTAMP, outcome=?2, conversation_id=?3 WHERE id=?1 AND status='pending'", params![id, outcome(json!({"result": "delivering"})), conversation]).map_err(db_err)?;
            tx.commit().map_err(db_err)?;
            Ok(Applied::Coordinator { conversation })
        }
    }
}
/// The step restart was requested (the indication itself was saved with the claim).
pub(super) fn mark_restarted_in(db: &Connection, id: &str) {
    let _ = db.execute("UPDATE inbound_items SET outcome=json_set(outcome,'$.restart','requested') WHERE id=?1 AND kind='followup' AND status='accepted'", [id]);
}
/// The coordinator turn started: the message was delivered.
pub(super) fn mark_sent_in(db: &Connection, id: &str) {
    let _ = db.execute("UPDATE inbound_items SET outcome=json_set(outcome,'$.result','sent') WHERE id=?1 AND kind='followup' AND status='accepted'", [id]);
}
/// Stable id of the coordinator's user message. Its presence proves the chat
/// received the request, even if the process stopped before spawning the turn.
pub(super) fn delivery_message_id(id: &str) -> String {
    format!("inbound-followup:{id}")
}
pub(super) fn mark_unconfirmed_in(db: &Connection, id: &str) {
    let _ = db.execute("UPDATE inbound_items SET outcome=json_set(outcome,'$.result','deliveryUnconfirmed') WHERE id=?1 AND kind='followup' AND status='accepted'", [id]);
}
/// After a restart, a coordinator follow-up with no saved chat message is pending again.
/// If the message exists, delivery is unconfirmed and must not be repeated. A step follow-up keeps its indication
/// (saved in the same transaction as the claim, so it is neither lost nor repeated), but if its immediate restart was never done (`restart: pending`)
/// the outcome now says it goes with the retry of the interrupted step. Returns how many items changed.
pub(super) fn recover_in(db: &Connection) -> io::Result<usize> {
    let has: bool = db.query_row("SELECT EXISTS(SELECT 1 FROM pragma_table_info('inbound_items') WHERE name='outcome')", [], |r| r.get(0)).map_err(db_err)?;
    if !has { return Ok(0); }
    // A saved chat message may already have started a turn. Never put it
    // back in the Inbox for a second delivery. The user can inspect the chat
    // and explicitly send a new request if the turn did not finish.
    let saved = db.execute("UPDATE inbound_items SET outcome=json_set(outcome,'$.result','deliveryUnconfirmed') WHERE kind='followup' AND status='accepted' AND json_extract(outcome,'$.result')='delivering' AND EXISTS(SELECT 1 FROM messages WHERE id='inbound-followup:' || inbound_items.id)", []).map_err(db_err)?;
    let a = db.execute("UPDATE inbound_items SET status='pending', decided_at=NULL, outcome=NULL WHERE kind='followup' AND status='accepted' AND json_extract(outcome,'$.result')='delivering'", []).map_err(db_err)?;
    let b = db.execute("UPDATE inbound_items SET outcome=json_set(outcome,'$.restart','lost','$.when','onRetry') WHERE kind='followup' AND status='accepted' AND json_extract(outcome,'$.restart')='pending'", []).map_err(db_err)?;
    Ok(saved + a + b)
}
/// The coordinator turn could not start: the follow-up is pending again.
pub(super) fn give_back_in(db: &Connection, id: &str) {
    let _ = db.execute("UPDATE inbound_items SET status='pending', decided_at=NULL, outcome=NULL WHERE id=?1 AND kind='followup' AND status='accepted'", [id]);
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::flow_store;
    use super::super::plan_store::{self, Draft, Proposal, RawTask};

    fn database() -> Connection {
        let mut db = Connection::open_in_memory().unwrap();
        prepare(&mut db);
        db
    }
    fn prepare(db: &mut Connection) {
        super::super::chat_storage::prepare(db).unwrap();
        db.execute_batch("PRAGMA foreign_keys=ON;
            INSERT INTO departments(id,name) VALUES('d1','Uno'),('d2','Dos');
            INSERT INTO conversations(id,department_id,kind,agent_id,title) VALUES('g1','d1','general',NULL,'General'),('g2','d2','general',NULL,'General');
            INSERT INTO agents(id,department_id,name,provider) VALUES('a','d1','ana','claude'),('b','d1','beto','codex'),('k','d1','coord','claude'),('z','d2','zoe','codex');").unwrap();
        flow_store::set_stages_in(db, "d1", &[vec!["a".to_owned()], vec!["b".to_owned()]]).unwrap();
        plan_store::set_coordinator_in(db, "d1", Some("k")).unwrap();
        plan_store::set_enabled_in(db, "d1", true).unwrap();
    }
    fn who(db: &Connection, name: &str) -> Principal {
        let (_, secret) = store::create_token_in(db, "d1", name).unwrap();
        store::authenticate_in(db, &secret).unwrap().unwrap()
    }
    /// An accepted Inbox item of `who` (the coordinator has not drafted anything yet).
    fn accepted(db: &Connection, who: &Principal) -> Item {
        let item = store::submit_in(db, who, "d1", Some("Informe"), "haz el informe", &[]).unwrap();
        store::claim_in(db, &item.id).unwrap();
        store::item_in(db, &item.id).unwrap()
    }
    fn raw(agent: &str) -> RawTask { RawTask { agent: agent.into(), task: format!("tarea de {agent}"), expected_output: "algo".into(), produces_files: Some(false), ..Default::default() } }
    fn draft(db: &mut Connection) -> plan_store::Plan {
        let p = Proposal { goal: "Informe".into(), summary: "r".into(), tasks: vec![raw("a"), raw("b")], ..Default::default() };
        plan_store::propose_in(db, &Draft { department: "d1", conversation: "g1", request: "haz el informe", mode: "simulated", language: "es", references: &[], proposal: &p }).unwrap()
    }
    fn run(db: &mut Connection, plan: &plan_store::Plan) -> flow_store::Flow {
        let (approved, start) = plan_store::approve_in(db, &plan.id).unwrap();
        let flow = flow_store::create_in(db, &flow_store::NewFlow { department: "d1", conversation: "g1", mode: "simulated", language: "es", request: &approved.request, references: &[], plan: Some(&start) }).unwrap();
        plan_store::running_in(db, &plan.id, &flow.id).unwrap();
        flow
    }
    fn err(r: io::Result<impl std::fmt::Debug>) -> String { r.unwrap_err().to_string() }
    fn send(db: &Connection, who: &Principal, id: &str, text: &str) -> io::Result<Value> { send_in(db, who, "d1", id, text, None) }
    fn steering(db: &Connection, flow: &str, position: i64) -> String { db.query_row("SELECT steering FROM flow_steps WHERE flow_id=?1 AND position=?2", params![flow, position], |r| r.get(0)).unwrap() }
    fn item_status(db: &Connection, id: &str) -> (String, Option<Value>) { let i = store::item_in(db, id).unwrap(); (i.status, i.outcome) }

    #[test]
    fn the_engine_links_the_draft_by_id_and_keeps_a_bounded_reply_only_for_accepted_items_of_that_department() {
        let mut db = database();
        let (ana, bob) = (who(&db, "ana"), who(&db, "bob"));
        let item = accepted(&db, &ana);
        let plan = draft(&mut db);
        store::set_reply_in(&db, &item.id, "d2", "otro departamento").unwrap();
        store::set_plan_in(&db, &item.id, "d2", &plan.id).unwrap();
        let untouched = store::item_in(&db, &item.id).unwrap();
        assert!(untouched.reply.is_none() && untouched.plan_id.is_none(), "another department's id changes nothing");
        store::set_reply_in(&db, &item.id, "d1", &format!("hola\u{7}{}", "x".repeat(5000))).unwrap();
        store::set_plan_in(&db, &item.id, "d1", &plan.id).unwrap();
        let linked = store::item_in(&db, &item.id).unwrap();
        assert_eq!(linked.plan_id.as_deref(), Some(plan.id.as_str()), "linked by id even though the plan's request text differs from the item's text");
        assert_ne!(plan.request, store::chat_text(&linked));
        let reply = linked.reply.unwrap();
        assert!(reply.starts_with("hola") && !reply.contains('\u{7}') && reply.chars().count() == store::MAX_REPLY_CHARS, "bounded and without control characters");
        // A second draft never re-links; a pending item (never accepted) takes neither.
        let second = draft(&mut db);
        store::set_plan_in(&db, &item.id, "d1", &second.id).unwrap();
        assert_eq!(store::item_in(&db, &item.id).unwrap().plan_id.as_deref(), Some(plan.id.as_str()));
        // Except the plan that followed the answer to a question of the coordinator: the question had voided the first draft.
        let asked = accepted(&db, &ana);
        store::set_plan_in(&db, &asked.id, "d1", &plan.id).unwrap();
        db.execute("INSERT INTO plan_blockers(id, department_id, conversation_id, status, reason, question, needed, request, mode, language, refs, agent_id, agent_name, turn_id, asked_after, inbound_item, plan_id)
            VALUES('q','d1','g1','resolved','x','x','x','x','simulated','es','[]','k','coord','t',0,?1,?2)", params![asked.id, second.id]).unwrap();
        store::set_plan_in(&db, &asked.id, "d1", &second.id).unwrap();
        assert_eq!(store::item_in(&db, &asked.id).unwrap().plan_id.as_deref(), Some(second.id.as_str()));
        let pending = store::submit_in(&db, &ana, "d1", None, "otra", &[]).unwrap();
        store::set_reply_in(&db, &pending.id, "d1", "no debe guardarse").unwrap();
        assert!(store::item_in(&db, &pending.id).unwrap().reply.is_none());
        // Token isolation: only the owner finds it, by item id or plan id.
        assert!(store::own_item_by_ref_in(&db, &ana.token_id, &item.id).unwrap().is_some() && store::own_item_by_ref_in(&db, &ana.token_id, &plan.id).unwrap().is_some());
        assert!(store::own_item_by_ref_in(&db, &bob.token_id, &item.id).unwrap().is_none() && store::own_item_by_ref_in(&db, &bob.token_id, &plan.id).unwrap().is_none());
    }

    #[test]
    fn a_question_raised_by_a_followup_holds_the_whole_request_and_a_cancelled_one_only_comes_back_by_hand() {
        use super::super::blocker_store::{self, Ask, Declare, TurnRef};
        let mut db = database();
        let ana = who(&db, "ana");
        let item = accepted(&db, &ana);
        let followup = |db: &Connection, text: &str| {
            let id = send(db, &ana, &item.id, text).unwrap()["inboxId"].as_str().unwrap().to_owned();
            db.execute("UPDATE inbound_items SET status='accepted' WHERE id=?1", [&id]).unwrap();
            TurnRef { id: format!("turn-{id}"), inbound_item: Some(id), ..Default::default() }
        };
        let propose = |db: &mut Connection, turn: &TurnRef| {
            let p = Proposal { goal: "Informe".into(), summary: "r".into(), tasks: vec![raw("a"), raw("b")], ..Default::default() };
            plan_store::propose_turn_in(db, &Draft { department: "d1", conversation: "g1", request: "haz el informe", mode: "simulated", language: "es", references: &[], proposal: &p }, turn, "sigue", false)
        };
        let first = followup(&db, "añade gráficos");
        let ask = Ask { reason: "falta".into(), question: "¿Qué datos?".into(), needed: "los datos".into(), ..Default::default() };
        let (asked, _) = blocker_store::declare_in(&mut db, &Declare { department: "d1", conversation: "g1", request: "añade gráficos", mode: "simulated", language: "es", references: &[], turn: &first, ask: &ask }).unwrap();
        assert_eq!(asked.inbound_item.as_deref(), Some(item.id.as_str()), "linked to the original request");
        let second = followup(&db, "date prisa");
        assert!(blocker_store::holds_origin_in(&db, "d1", &second).unwrap());
        assert_eq!(err(propose(&mut db, &second)), "plan.blocked");
        blocker_store::cancel_in(&mut db, "d1", &asked.id).unwrap();
        // The user accepted a new follow-up of the request they had cancelled: it can be planned, and only their click starts it.
        let third = followup(&db, "inténtalo otra vez");
        let plan = propose(&mut db, &third).unwrap();
        assert_eq!(blocker_store::manual_in(&db, &plan.id).unwrap().as_deref(), Some("reopened"));
        // A new request has nothing to do with it.
        let other = accepted(&db, &ana);
        let plan = propose(&mut db, &TurnRef { id: "other".into(), inbound_item: Some(other.id), ..Default::default() }).unwrap();
        assert_eq!(blocker_store::manual_in(&db, &plan.id).unwrap(), None);
    }

    #[test]
    fn a_question_raised_by_a_followup_only_withdraws_a_draft_of_its_own_request() {
        use super::super::blocker_store::{self, Ask, Declare, TurnRef};
        let mut db = database();
        let ana = who(&db, "ana");
        let (mine, other) = (accepted(&db, &ana), accepted(&db, &ana));
        let id = send(&db, &ana, &mine.id, "añade gráficos").unwrap()["inboxId"].as_str().unwrap().to_owned();
        db.execute("UPDATE inbound_items SET status='accepted' WHERE id=?1", [&id]).unwrap();
        let plan = draft(&mut db);
        let ask = |db: &mut Connection, turn: &str| {
            let turn = TurnRef { id: turn.into(), inbound_item: Some(id.clone()), before: Some((plan.id.clone(), plan.revision)), ..Default::default() };
            // The coordinator says the waiting draft is about this same request.
            let ask = Ask { reason: "falta".into(), question: "¿Qué datos?".into(), needed: "los datos".into(), about_draft: Some(true), ..Default::default() };
            blocker_store::declare_in(db, &Declare { department: "d1", conversation: "g1", request: "añade gráficos", mode: "simulated", language: "es", references: &[], turn: &turn, ask: &ask }).unwrap()
        };
        // A draft of nobody's Inbox item, then one of another item: both stay, and the question belongs to the request the follow-up follows.
        for (turn, owner) in [("t1", None), ("t2", Some(&other.id))] {
            if let Some(owner) = owner { store::set_plan_in(&db, owner, "d1", &plan.id).unwrap(); }
            let (asked, dropped) = ask(&mut db, turn);
            assert!(dropped.is_empty() && plan_store::load_in(&db, &plan.id).unwrap().status == "draft");
            assert_eq!(asked.inbound_item.as_deref(), Some(mine.id.as_str()));
            blocker_store::cancel_in(&mut db, "d1", &asked.id).unwrap();
        }
        // Its own draft, made by an earlier follow-up of the same request, is withdrawn.
        db.execute("UPDATE inbound_items SET plan_id=NULL WHERE id=?1", [&other.id]).unwrap();
        db.execute("UPDATE inbound_items SET plan_id=?2 WHERE id=?1", params![id, plan.id]).unwrap();
        let (asked, dropped) = ask(&mut db, "t3");
        assert_eq!((dropped, asked.inbound_item.as_deref()), (vec![plan.id.clone()], Some(mine.id.as_str())));
    }

    #[test]
    fn a_followup_waits_for_the_user_is_deduplicated_and_only_about_accepted_requests_of_its_own_token() {
        let mut db = database();
        let (ana, bob) = (who(&db, "ana"), who(&db, "bob"));
        let pending = store::submit_in(&db, &ana, "d1", None, "haz el informe", &[]).unwrap();
        assert_eq!(err(send(&db, &ana, &pending.id, "hola")), "inbound.notAccepted");
        let item = accepted(&db, &ana);
        // No plan yet: it goes to the coordinator. Nothing is delivered and the item is pending.
        let first = send(&db, &ana, &item.id, "¿cómo vas?").unwrap();
        assert_eq!((first["status"].as_str(), first["duplicate"].as_bool(), first["applies"]["to"].as_str(), first["applies"]["when"].as_str(), first["applies"]["preview"].as_bool()), (Some("pending"), Some(false), Some("coordinator"), Some("now"), Some(true)));
        let id = first["inboxId"].as_str().unwrap().to_owned();
        assert_eq!(store::item_in(&db, &id).unwrap().kind, "followup");
        // The same text again: the same item. A different text for the same task: refused until the first is decided.
        let again = send(&db, &ana, &item.id, "¿cómo vas?").unwrap();
        assert_eq!((again["inboxId"].as_str(), again["duplicate"].as_bool()), (Some(id.as_str()), Some(true)));
        assert_eq!(err(send(&db, &ana, &item.id, "otra cosa")), "inbound.followupPending");
        assert_eq!(db.query_row::<i64, _, _>("SELECT COUNT(*) FROM inbound_items WHERE kind='followup'", [], |r| r.get(0)).unwrap(), 1, "no duplicate rows");
        // Another token cannot follow up someone else's request (the id is not a task either), nor reach into another department.
        assert_eq!(err(send(&db, &bob, &item.id, "yo también")), "task.notFound");
        assert_eq!(err(send_in(&db, &bob, "d2", &item.id, "x", None)), "inbound.coordinatorOff");
        // A follow-up is not a target (for its own token it is refused as such; for any other token it simply does not exist).
        assert_eq!(err(send(&db, &ana, &id, "sobre el seguimiento")), "inbound.invalidTarget");
        assert_eq!(err(send(&db, &bob, &id, "sobre el seguimiento")), "task.notFound");
        assert_eq!(store::claim_in(&db, &id).unwrap_err().to_string(), "inbound.notATask", "the generic accept path cannot start a follow-up as a task");
        // Empty and over-long text are refused.
        let other = { plan_store::set_enabled_in(&db, "d1", true).unwrap(); accepted(&db, &ana) };
        assert_eq!(err(send(&db, &ana, &other.id, "  ")), "inbound.emptyText");
        assert_eq!(err(send(&db, &ana, &other.id, &"x".repeat(store::MAX_TEXT_CHARS + 1))), "inbound.tooLong");
        let _ = &mut db;
    }

    #[test]
    fn accepting_a_followup_for_a_draft_goes_to_the_coordinator_once_and_a_replaced_draft_makes_it_stale() {
        let mut db = database();
        let ana = who(&db, "ana");
        let item = accepted(&db, &ana);
        let plan = draft(&mut db);
        store::set_plan_in(&db, &item.id, "d1", &plan.id).unwrap();
        let sent = send(&db, &ana, &item.id, "añade una sección de riesgos").unwrap();
        assert_eq!((sent["applies"]["to"].as_str(), sent["applies"]["planRevision"].as_i64()), (Some("coordinator"), Some(1)));
        let id = sent["inboxId"].as_str().unwrap().to_owned();
        // Accept: claimed once (a second accept is refused), the engine says it goes to the coordinator now.
        match accept_in(&mut db, &id).unwrap() { Applied::Coordinator { conversation } => assert_eq!(conversation, "g1"), other => panic!("{other:?}") }
        assert_eq!(err(accept_in(&mut db, &id)), "inbound.alreadyDecided");
        let (status, outcome) = item_status(&db, &id);
        assert_eq!((status.as_str(), outcome.as_ref().unwrap()["to"].as_str(), outcome.as_ref().unwrap()["when"].as_str()), ("accepted", Some("coordinator"), Some("now")));
        // The coordinator turn could not start: the follow-up is pending again.
        give_back_in(&db, &id);
        assert_eq!(item_status(&db, &id).0, "pending");
        // The coordinator re-planned meanwhile (a new revision replaced the draft): the follow-up was about another plan.
        draft(&mut db);
        assert_eq!(err(accept_in(&mut db, &id)), "inbound.staleTarget: planClosed");
        let (status, outcome) = item_status(&db, &id);
        assert_eq!((status.as_str(), outcome.unwrap()["why"].as_str().map(str::to_owned)), ("rejected", Some("planClosed".to_owned())));
        assert_eq!(err(send(&db, &ana, &plan.id, "tarde")), "inbound.staleTarget: planClosed", "a replaced plan is not a target any more");
    }

    #[test]
    fn a_running_task_takes_the_followup_on_the_step_and_says_when_it_applies() {
        let mut db = database();
        let ana = who(&db, "ana");
        let item = accepted(&db, &ana);
        let plan = draft(&mut db);
        store::set_plan_in(&db, &item.id, "d1", &plan.id).unwrap();
        let flow = run(&mut db, &plan);
        // Step 1 has not started: it is saved and goes with the step.
        let first = send(&db, &ana, &item.id, "usa tablas").unwrap();
        assert_eq!((first["applies"]["to"].as_str(), first["applies"]["step"].as_i64(), first["applies"]["when"].as_str(), first["applies"]["agent"].as_str()), (Some("step"), Some(1), Some("whenStepStarts"), Some("ana")));
        match accept_in(&mut db, first["inboxId"].as_str().unwrap()).unwrap() { Applied::Step { position, restart, .. } => assert_eq!((position, restart), (1, false)), other => panic!("{other:?}") }
        assert_eq!(steering(&db, &flow.id, 1), "[via ana] usa tablas");
        let (_, outcome) = item_status(&db, first["inboxId"].as_str().unwrap());
        assert_eq!((outcome.as_ref().unwrap()["when"].as_str(), outcome.as_ref().unwrap()["step"].as_i64()), (Some("whenStepStarts"), Some(1)));
        // The step works now: the answer says it restarts at once.
        flow_store::step_started_in(&db, &flow.id, 1, &json!({})).unwrap();
        let second = send(&db, &ana, &plan.id, "y sé breve").unwrap();
        assert_eq!((second["applies"]["when"].as_str(), second["applies"]["step"].as_i64()), (Some("now"), Some(1)));
        match accept_in(&mut db, second["inboxId"].as_str().unwrap()).unwrap() { Applied::Step { restart, .. } => assert!(restart, "a working step is restarted with it"), other => panic!("{other:?}") }
        assert_eq!(steering(&db, &flow.id, 1), "[via ana] usa tablas\n\n[via ana] y sé breve");
        // The step failed: it goes with the retry, which only the user starts.
        flow_store::step_failed_in(&db, &flow.id, 1, "boom").unwrap();
        let third = send(&db, &ana, &item.id, "con fuentes").unwrap();
        assert_eq!((third["applies"]["when"].as_str(), third["applies"]["step"].as_i64()), (Some("onRetry"), Some(1)));
        match accept_in(&mut db, third["inboxId"].as_str().unwrap()).unwrap() { Applied::Step { restart, .. } => assert!(!restart), other => panic!("{other:?}") }
        // Nothing was approved or started by any of this: step 2 is still pending, the flow keeps its status.
        let flow = flow_store::load_in(&db, &flow.id).unwrap();
        assert_eq!((flow.steps[1].status.as_str(), flow.status.as_str()), ("pending", "failed"));
    }

    #[test]
    fn a_followup_is_refused_as_stale_when_the_task_finished_or_the_step_moved_on_before_the_user_accepted() {
        let mut db = database();
        let ana = who(&db, "ana");
        let item = accepted(&db, &ana);
        let plan = draft(&mut db);
        store::set_plan_in(&db, &item.id, "d1", &plan.id).unwrap();
        let flow = run(&mut db, &plan);
        flow_store::step_started_in(&db, &flow.id, 1, &json!({})).unwrap();
        let waiting = send(&db, &ana, &item.id, "cambia el título").unwrap()["inboxId"].as_str().unwrap().to_owned();
        // Step 1 finishes and step 2 starts before the user accepts: the follow-up was about step 1.
        flow_store::step_done_in(&mut db, &flow.id, 1, "uno", None).unwrap();
        flow_store::step_started_in(&db, &flow.id, 2, &json!({})).unwrap();
        assert_eq!(err(accept_in(&mut db, &waiting)), "inbound.staleTarget: stepChanged");
        assert_eq!(steering(&db, &flow.id, 1), "", "nothing was applied");
        let (status, outcome) = item_status(&db, &waiting);
        assert_eq!((status.as_str(), outcome.as_ref().unwrap()["reason"].as_str(), outcome.as_ref().unwrap()["why"].as_str()), ("rejected", Some("staleTarget"), Some("stepChanged")));
        // A new follow-up now targets step 2 (no longer pending a decision), and the task then finishes before it is accepted.
        let current = send(&db, &ana, &item.id, "ahora el paso dos").unwrap();
        assert_eq!(current["applies"]["step"].as_i64(), Some(2));
        let id = current["inboxId"].as_str().unwrap().to_owned();
        flow_store::step_done_in(&mut db, &flow.id, 2, "dos", None).unwrap();
        flow_store::finish_in(&db, &flow.id).unwrap();
        let done = flow_store::load_in(&db, &flow.id).unwrap();
        plan_store::flow_ended_in(&db, &done);
        assert_eq!(err(accept_in(&mut db, &id)), "inbound.staleTarget: taskFinished");
        assert_eq!(steering(&db, &flow.id, 2), "");
        // And a finished task takes no new follow-up at all.
        assert_eq!(err(send(&db, &ana, &item.id, "tarde")), "inbound.staleTarget: taskFinished");
        assert_eq!(err(send(&db, &ana, &plan.id, "tarde")), "inbound.staleTarget: taskFinished");
        assert_eq!(db.query_row::<i64, _, _>("SELECT COUNT(*) FROM inbound_items WHERE kind='followup' AND status='accepted'", [], |r| r.get(0)).unwrap(), 0);
    }

    #[test]
    fn several_possible_steps_need_a_choice_and_an_invalid_choice_is_refused() {
        let mut db = database();
        flow_store::set_stages_in(&mut db, "d1", &[vec!["a".to_owned(), "b".to_owned()]]).unwrap();
        let ana = who(&db, "ana");
        let item = accepted(&db, &ana);
        let plan = draft(&mut db);
        store::set_plan_in(&db, &item.id, "d1", &plan.id).unwrap();
        let flow = run(&mut db, &plan);
        flow_store::step_started_in(&db, &flow.id, 1, &json!({})).unwrap();
        flow_store::step_started_in(&db, &flow.id, 2, &json!({})).unwrap();
        let ambiguous = err(send(&db, &ana, &item.id, "uno"));
        assert!(ambiguous.starts_with("inbound.ambiguousStep") && ambiguous.contains("1 = ana") && ambiguous.contains("2 = beto"), "{ambiguous}");
        assert_eq!(err(send_in(&db, &ana, "d1", &item.id, "uno", Some(9))), "inbound.invalidStep");
        let chosen = send_in(&db, &ana, "d1", &item.id, "uno", Some(2)).unwrap();
        assert_eq!((chosen["applies"]["step"].as_i64(), chosen["applies"]["agent"].as_str()), (Some(2), Some("beto")));
    }

    #[test]
    fn two_accepts_at_the_same_time_apply_the_followup_once_and_a_followup_never_starts_by_itself() {
        let dir = std::env::temp_dir().join(format!("sheansuke-followup-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("db.sqlite");
        let (flow_id, item_id) = {
            let mut db = Connection::open(&path).unwrap();
            prepare(&mut db);
            let ana = who(&db, "ana");
            let item = accepted(&db, &ana);
            let plan = draft(&mut db);
            store::set_plan_in(&db, &item.id, "d1", &plan.id).unwrap();
            let flow = run(&mut db, &plan);
            let sent = send(&db, &ana, &item.id, "hazlo corto").unwrap();
            (flow.id, sent["inboxId"].as_str().unwrap().to_owned())
        };
        let results: Vec<String> = (0..4).map(|_| { let (path, id) = (path.clone(), item_id.clone());
            std::thread::spawn(move || { let mut db = Connection::open(&path).unwrap(); db.busy_timeout(std::time::Duration::from_secs(10)).unwrap(); match accept_in(&mut db, &id) { Ok(_) => "applied".to_owned(), Err(e) => e.to_string() } }) })
            .collect::<Vec<_>>().into_iter().map(|h| h.join().unwrap()).collect();
        assert_eq!(results.iter().filter(|r| *r == "applied").count(), 1, "{results:?}");
        assert!(results.iter().filter(|r| *r != "applied").all(|r| r == "inbound.alreadyDecided"), "{results:?}");
        let db = Connection::open(&path).unwrap();
        assert_eq!(steering(&db, &flow_id, 1).matches("hazlo corto").count(), 1, "applied exactly once");
        assert_eq!(flow_store::load_in(&db, &flow_id).unwrap().steps[0].status, "pending", "accepting a follow-up starts nothing");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn only_the_token_that_asked_for_a_task_can_follow_it_up_and_everything_else_answers_the_same() {
        let mut db = database();
        let (ana, bob) = (who(&db, "ana"), who(&db, "bob"));
        let item = accepted(&db, &ana);
        let plan = draft(&mut db);
        store::set_plan_in(&db, &item.id, "d1", &plan.id).unwrap();
        // The owner: by inboxId and by the plan id of its own request.
        assert!(send(&db, &ana, &item.id, "uno").is_ok());
        assert_eq!(send(&db, &ana, &plan.id, "uno").unwrap()["duplicate"], true);
        // Another token of the same department: the item, the plan and an unknown id all get the same answer; nothing is created.
        let same = ["task.notFound"; 3];
        assert_eq!([err(send(&db, &bob, &item.id, "yo")), err(send(&db, &bob, &plan.id, "yo")), err(send(&db, &bob, "no-existe", "yo"))], same);
        // A task of the department that nobody asked for through this token (a plan made in the app) is not followable either.
        let own_plan = draft(&mut db);
        assert_eq!(err(send(&db, &ana, &own_plan.id, "x")), "task.notFound");
        assert_eq!(db.query_row::<i64, _, _>("SELECT COUNT(*) FROM inbound_items WHERE kind='followup' AND token_id=?1", [&bob.token_id], |r| r.get(0)).unwrap(), 0);
    }

    #[test]
    fn a_crash_after_accepting_a_step_followup_neither_loses_it_nor_applies_it_twice() {
        let dir = std::env::temp_dir().join(format!("sheansuke-followup-crash-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("db.sqlite");
        let (flow_id, id) = {
            let mut db = Connection::open(&path).unwrap();
            prepare(&mut db);
            let ana = who(&db, "ana");
            let item = accepted(&db, &ana);
            let plan = draft(&mut db);
            store::set_plan_in(&db, &item.id, "d1", &plan.id).unwrap();
            let flow = run(&mut db, &plan);
            flow_store::step_started_in(&db, &flow.id, 1, &json!({})).unwrap();
            let id = send(&db, &ana, &item.id, "hazlo corto").unwrap()["inboxId"].as_str().unwrap().to_owned();
            // The user accepts: the claim and the indication are ONE transaction. The engine dies right here, before it wakes the step.
            assert!(matches!(accept_in(&mut db, &id).unwrap(), Applied::Step { restart: true, .. }));
            (flow.id, id)
        };
        // The engine starts again (the same recovery storage.rs runs on every start).
        let mut db = Connection::open(&path).unwrap();
        assert_eq!(flow_store::recover_in(&db).unwrap(), 1);
        assert_eq!(recover_in(&db).unwrap(), 1);
        assert_eq!(recover_in(&db).unwrap(), 0, "recovering twice changes nothing");
        let (status, outcome) = item_status(&db, &id);
        let outcome = outcome.unwrap();
        assert_eq!((status.as_str(), outcome["result"].as_str(), outcome["restart"].as_str(), outcome["when"].as_str()), ("accepted", Some("applied"), Some("lost"), Some("onRetry")), "not 'accepted without applied', and honest about the restart that never happened: {outcome}");
        assert_eq!(steering(&db, &flow_id, 1), "[via ana] hazlo corto", "the indication survived the restart, once");
        let flow = flow_store::load_in(&db, &flow_id).unwrap();
        assert_eq!((flow.status.as_str(), flow.steps[0].status.as_str()), ("interrupted", "failed"), "the user retries the interrupted step and the indication goes with it");
        assert_eq!(err(accept_in(&mut db, &id)), "inbound.alreadyDecided", "accepting again cannot apply it twice");
        assert_eq!(steering(&db, &flow_id, 1).matches("hazlo corto").count(), 1);
        // A restart that happened normally keeps its outcome: mark it requested and a later recovery leaves it alone.
        mark_restarted_in(&db, &id);
        assert_eq!(item_status(&db, &id).1.unwrap()["restart"], "requested");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_crash_after_claiming_a_coordinator_followup_puts_it_back_in_the_inbox_and_the_target_is_checked_again() {
        let dir = std::env::temp_dir().join(format!("sheansuke-followup-crash2-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("db.sqlite");
        let (id, plan_id) = {
            let mut db = Connection::open(&path).unwrap();
            prepare(&mut db);
            let ana = who(&db, "ana");
            let item = accepted(&db, &ana);
            let plan = draft(&mut db);
            store::set_plan_in(&db, &item.id, "d1", &plan.id).unwrap();
            let id = send(&db, &ana, &item.id, "añade riesgos").unwrap()["inboxId"].as_str().unwrap().to_owned();
            assert!(matches!(accept_in(&mut db, &id).unwrap(), Applied::Coordinator { .. }));
            // Claimed, "delivering": the engine dies before the coordinator receives the message.
            assert_eq!(item_status(&db, &id).1.unwrap()["result"], "delivering");
            (id, plan.id)
        };
        let mut db = Connection::open(&path).unwrap();
        assert_eq!(recover_in(&db).unwrap(), 1);
        let (status, outcome) = item_status(&db, &id);
        assert_eq!((status.as_str(), outcome.is_none()), ("pending", true), "the message was never delivered, so it is waiting for the user again");
        // Accept again: valid while nothing changed, and it is marked as sent once the coordinator turn started.
        assert!(matches!(accept_in(&mut db, &id).unwrap(), Applied::Coordinator { .. }));
        mark_sent_in(&db, &id);
        assert_eq!(item_status(&db, &id).1.unwrap()["result"], "sent");
        assert_eq!(recover_in(&db).unwrap(), 0, "a delivered follow-up is never put back");
        // And if the plan changed while the engine was down, the recovered item is refused as stale instead of delivered.
        db.execute("UPDATE inbound_items SET status='accepted', outcome='{\"result\":\"delivering\"}' WHERE id=?1", [&id]).unwrap();
        recover_in(&db).unwrap();
        db.execute("UPDATE plans SET status='superseded' WHERE id=?1", [&plan_id]).unwrap();
        assert_eq!(err(accept_in(&mut db, &id)), "inbound.staleTarget: planClosed");
        assert_eq!(item_status(&db, &id).0, "rejected");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_saved_coordinator_message_is_never_queued_for_delivery_again() {
        let mut db = database();
        let ana = who(&db, "ana");
        let item = accepted(&db, &ana);
        let plan = draft(&mut db);
        store::set_plan_in(&db, &item.id, "d1", &plan.id).unwrap();
        let id = send(&db, &ana, &item.id, "añade riesgos").unwrap()["inboxId"].as_str().unwrap().to_owned();
        assert!(matches!(accept_in(&mut db, &id).unwrap(), Applied::Coordinator { .. }));
        // Simulate the crash after the chat INSERT and before mark_sent.
        db.execute("INSERT INTO messages(id,conversation_id,role,agent_id,agent_name,body,mode) VALUES(?1,'g1','user','k','coord','añade riesgos','simulated')", [delivery_message_id(&id)]).unwrap();
        assert_eq!(recover_in(&db).unwrap(), 1);
        assert_eq!(recover_in(&db).unwrap(), 0);
        let (status, outcome) = item_status(&db, &id);
        assert_eq!(status, "accepted");
        assert_eq!(outcome.unwrap()["result"], "deliveryUnconfirmed");
        assert_eq!(err(accept_in(&mut db, &id)), "inbound.alreadyDecided");
    }
}
