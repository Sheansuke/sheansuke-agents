//! Team migration over the inbound MCP, milestone M1: PREVIEW ONLY.
//!
//! `migration_guide` explains the manifest and the design criteria; `migration_preview` validates a manifest, plans it against the
//! app's current state (migration_plan.rs) and stores the result as a pending preview that the user reviews in the app
//! (Review migration, also available in Settings > MCPs). Nothing about the configuration is written here: no department, agent, Skill or flow is
//! created, and there is no apply tool. The only write is the preview record itself (`migration_previews`).
use rusqlite::{Connection, OptionalExtension, params};
use super::{chat_storage, config_batch};
use serde_json::{Value, json};
use std::{io, path::Path};
use super::inbound_store::Principal;
use super::{migration_manifest as manifest, migration_plan as planner};

/// Pending previews one token may hold (older ones must be dismissed in the app).
pub(super) const MAX_PENDING_PER_TOKEN: i64 = 20;

const DDL: &str = "CREATE TABLE IF NOT EXISTS migration_previews (
    id TEXT PRIMARY KEY, token_id TEXT NOT NULL, token_name TEXT NOT NULL, department_id TEXT, department_name TEXT NOT NULL,
    idempotency_key TEXT NOT NULL, plan_hash TEXT NOT NULL, plan_json TEXT NOT NULL, status TEXT NOT NULL DEFAULT 'pending', created_at INTEGER NOT NULL,
    UNIQUE(token_id, plan_hash));
    CREATE INDEX IF NOT EXISTS migration_previews_status ON migration_previews(status, created_at);";

pub(super) fn ensure(db: &Connection) -> io::Result<()> {
    db.execute_batch(DDL).map_err(io::Error::other)?;
    // Apply (M2b): the manifest the preview came from, the batch that applies it, the department it created and the stored result.
    // Guarded columns on the same table, no schema version.
    for column in ["manifest_json", "batch_id", "created_department_id", "result_json", "department_intent", "closed"] {
        let has: bool = db.query_row("SELECT EXISTS(SELECT 1 FROM pragma_table_info('migration_previews') WHERE name=?1)", [column], |r| r.get(0)).map_err(io::Error::other)?;
        if !has { db.execute_batch(&format!("ALTER TABLE migration_previews ADD COLUMN {column} TEXT;")).map_err(io::Error::other)?; }
    }
    Ok(())
}

const NOT_CLAIMED: [&str; 6] = ["Skill resource files and scripts", "guardrails and permissions", "working folders", "MCP servers and their credentials", "provider sign-in", "that the team runs well (no task was run)"];

/// `migration_verify {previewId}`: reads the real state again and says what is there. Read only. Only previews of the same token.
/// The verdict never says `operational` while a criterion fails, the batch is not applied, or anything changed afterwards.
pub(super) fn verify(db: &Connection, root: &Path, who: &Principal, args: &Value) -> Result<String, String> {
    let id = args.get("previewId").and_then(Value::as_str).ok_or("inbound.invalidRequest: previewId is required")?;
    ensure(db).map_err(|e| e.to_string())?;
    reconcile_in(db).map_err(|e| e.to_string())?;
    let row: Option<(String, Option<String>, Option<String>, String)> = db.query_row("SELECT status, batch_id, result_json, token_id FROM migration_previews WHERE id=?1", [id],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))).optional().map_err(|e| e.to_string())?;
    let Some((status, batch, result, token)) = row.filter(|r| r.3 == who.token_id) else { return Err("inbound.notFound".into()) };
    let base = json!({"previewId": id, "notClaimed": NOT_CLAIMED});
    let with = |verdict: &str, extra: Value| { let mut v = base.clone(); v["verdict"] = json!(verdict); if let (Some(o), Some(e)) = (v.as_object_mut(), extra.as_object()) { for (k, x) in e { o.insert(k.clone(), x.clone()); } } serde_json::to_string_pretty(&v).unwrap_or_default() };
    let _ = token;
    match status.as_str() {
        "applying" => return Ok(with("incomplete", json!({"reason": "The application was interrupted and waits for the user's decision in the app."}))),
        "applied" => {}
        _ => return Ok(with("not_applied", json!({"reason": "Nothing was applied for this preview; the user has not applied it, or undid it."}))),
    }
    let (Some(batch), Some(res)) = (batch, result.and_then(|r| serde_json::from_str::<Value>(&r).ok())) else { return Ok(with("incomplete", json!({"reason": "The result of this migration is missing; ask the user to check it in the app."}))) };
    let items = config_batch::verify_changes_in(db, root, &batch).map_err(|e| e.to_string())?;
    let drifted: Vec<&Value> = items.iter().filter(|i| i["result"] == "drift").collect();
    let unapplied = items.iter().any(|i| i["result"] == "not_applied");
    // The team as it is now, not as it was left.
    let department = res["departmentId"].as_str().unwrap_or_default();
    let mut missing: Vec<&str> = vec![];
    let coordinator = super::plan_store::coordinator_in(db, department).map_err(|e| e.to_string())?;
    if coordinator.is_none() { missing.push("coordinator"); }
    else if !super::plan_store::coordinator_enabled_in(db, department).map_err(|e| e.to_string())? { missing.push("planningOff"); }
    let active = super::flow_store::active_in(db, department).map_err(|e| e.to_string())?;
    if active.is_empty() { missing.push("flow"); }
    let enabled = config_batch::migration_provider_ids(db).map_err(|e| e.to_string())?;
    for e in &active { if let Ok(a) = chat_storage::find_agent(db, &e.agent_id) { if !enabled.contains(&a.provider) { missing.push("providerDisabled"); break; } } }
    let (gaps, manual) = (res["gaps"].as_array().map_or(0, Vec::len), res["manual"].as_array().map_or(0, Vec::len));
    let blocking = res["gaps"].as_array().is_some_and(|g| g.iter().any(|x| x["severity"] == "blocking")) || res["manual"].as_array().is_some_and(|g| g.iter().any(|x| x["blocking"] == true));
    let verdict = if unapplied { "incomplete" } else if !drifted.is_empty() { "drifted" } else if !missing.is_empty() || blocking { "not_operational" }
        else if gaps > 0 { "operational_with_gaps" } else if manual > 0 { "operational_with_manual_items" } else { "operational" };
    Ok(with(verdict, json!({"departmentId": department, "items": items, "drift": drifted.len(), "missing": missing, "skippedByUser": res["skipped"],
        "gaps": res["gaps"], "manualRemaining": res["manual"], "assumptions": res["assumptions"], "agentsInFlow": active.len(),
        "note": "This is what the app can check: it was saved and matches what was applied. It does not mean the team was run or works."})))
}

/// What `migration_guide` returns: the criteria, the manifest contract and a small valid example.
pub(super) fn guide() -> String {
    let doc = json!({
        "status": "migration_preview checks and plans a migration; the USER reviews it in the app and applies it with one click (there is no apply tool). After the user says it was applied, call migration_verify and report ITS verdict, never your own. Saved is not the same as working: nothing has been run.",
        "steps": [
            "1. Read the source workflow where the user granted access. This MCP cannot read it for you.",
            "2a. `provider` is optional. Set `provider.preferred` only when the SOURCE names a provider or model (call list_providers to see which are enabled). When the source does not say, LEAVE `provider` OUT: the app picks the first enabled one (claude, codex, antigravity), shows it to the user as an assumption and never invents one for you.",
            "2. If the department exists, call list_departments / list_agents / get_flow / get_coordinator first and reuse what is there (reuse.match = agent id or exact name).",
            "3. Build ONE manifest (schema sheansuke.migration/2) and call migration_preview. Fix every issue it reports and call again.",
            "4. Tell the user to review the card in the app (Review migration, also available in Settings > MCPs) and apply it there. Report blocking gaps and manual items exactly as the preview lists them.",
            "5. When the user says it was applied, call migration_verify with the previewId and report its verdict, drift, skipped items and notClaimed list. Do not say the team is ready or working beyond that verdict."
        ],
        "criteria": [
            "One agent per distinct responsibility of the source; do not add agents for style or to look complete, and no artificial roles.",
            "Prefer a Skill over a new agent for a capability several agents reuse.",
            "Never invent instructions or Skills the source cannot support: every Skill needs evidence (a ref and a short quote). Mark anything inferred as an assumption.",
            "Report missing information as gaps (severity blocking when the team cannot work without it) and anything the MCP cannot transfer (folders, guardrails, secrets, connectors, scripts) as manual items.",
            "Stages: agents of one stage run at the same time, so put two agents in one stage only when neither needs the other's output.",
            "Reuse existing agents; changing one that already has instructions is an explicit onExisting choice and stays unselected until the user ticks it.",
            "Never put secrets, tokens or credentials in the manifest: they are refused."
        ],
        "requiredRules": {
            "provider": "Optional on the coordinator and on every agent: {\"preferred\": \"<provider id>\", \"fallback\": [optional ids]}. Leave it out when the source does not say; do not guess.",
            "manualKinds": manifest::MANUAL_KINDS,
            "manualItem": "{agentRef?, kind (one of manualKinds), blocking: true|false, note}",
            "skill": "{name, description, body, evidence:[{ref, quote}]}: a Skill without evidence is refused.",
        },
        "limits": {"manifestBytes": 64 * 1024, "changes": planner::MAX_MIGRATION_CHANGES, "textChars": planner::MAX_MIGRATION_TEXT, "note": "A manifest over the 64 KiB request limit goes in parts: migration_begin, migration_put_part (whole agents or Skills per part, at most 48,000 bytes each), migration_commit (at most 512 KiB and 40 parts). Over that, split the source by department; never shorten texts silently."},
        "exampleManifest": manifest::example(),
    });
    serde_json::to_string_pretty(&doc).unwrap_or_default()
}

fn department_ref(value: &Value) -> (Option<&str>, bool) {
    let d = &value["department"];
    (d.get("id").and_then(Value::as_str), d.get("create").is_some())
}

/// The compact answer of a preview (the full plan stays in the app).
fn answer(id: &str, status: &str, plan: &Value, existing: bool) -> Value {
    let items: Vec<Value> = plan["items"].as_array().cloned().unwrap_or_default().into_iter().map(|i| json!({
        "id": i["id"], "section": i["section"], "kind": i["kind"], "action": i["action"], "title": i["title"], "problems": i["problems"],
        "flags": i["flags"], "inferred": i["inferred"], "selectable": i["selectable"], "defaultSelected": i["defaultSelected"]})).collect();
    json!({
        "previewId": id, "status": status, "alreadySubmitted": existing, "planHash": plan["planHash"],
        "department": {"id": plan["departmentId"], "name": plan["departmentName"], "willCreate": plan["willCreateDepartment"]},
        "readiness": plan["readiness"], "wouldBeNoop": plan["wouldBeNoop"],
        "warnings": plan["warnings"], "gaps": plan["gaps"], "manual": plan["manual"], "limits": plan["limits"], "items": items,
        "note": "Nothing was written to the configuration. The user reviews this preview in the app (Review migration, also available in Settings > MCPs). Only the user applies it, in the app: do not say the team was migrated until migration_verify says so. If readiness.verdict is blocked or incomplete, fix the problems and call migration_preview again."
    })
}

/// `migration_preview {manifest}`: validate, plan and store. Same (token, planHash) returns the stored preview.
pub(super) fn preview(db: &Connection, root: &Path, who: &Principal, args: &Value, now: i64) -> Result<String, String> {
    let m = args.get("manifest").filter(|m| m.is_object()).ok_or("inbound.invalidRequest: manifest is required (an object)")?;
    let (dept_id, creates) = department_ref(m);
    if let Some(own) = who.own_department() {
        if creates { return Err("inbound.departmentNotAllowed: a token limited to one department cannot create a department".into()); }
        if dept_id != Some(own) { return Err("inbound.departmentNotAllowed".into()); }
    }
    ensure(db).map_err(|e| e.to_string())?;
    let plan = planner::preview_in(db, root, m)?;
    let hash = plan.plan_hash.clone();
    let plan_value = serde_json::to_value(&plan).map_err(|e| e.to_string())?;
    let key = m.get("idempotencyKey").and_then(Value::as_str).unwrap_or_default().to_owned();
    if let Some((id, status)) = db.query_row("SELECT id, status FROM migration_previews WHERE token_id=?1 AND plan_hash=?2", params![who.token_id, hash], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))).optional().map_err(|e| e.to_string())? {
        return Ok(serde_json::to_string_pretty(&answer(&id, &status, &plan_value, true)).unwrap_or_default());
    }
    let pending: i64 = db.query_row("SELECT COUNT(*) FROM migration_previews WHERE token_id=?1 AND status='pending'", [&who.token_id], |r| r.get(0)).map_err(|e| e.to_string())?;
    if pending >= MAX_PENDING_PER_TOKEN { return Err(format!("inbound.tooManyPending: {pending} migration previews are waiting; ask the user to dismiss some in the app")); }
    // The id is global (primary key) while the dedup is per token, so it is derived from the token AND the plan: two tokens that send the
    // same manifest get different previews.
    let id = format!("mig-{}", &super::config_batch::sha256_hex(&format!("{}|{}", who.token_id, hash))[..16]);
    // The same idempotency key with different content is NOT merged: it is a different plan (a different hash) and gets its own preview.
    // The caller is told which earlier previews of this token carry the same key, so it can tell the user which one to trust.
    let same_key: Vec<String> = { let mut st = db.prepare("SELECT id FROM migration_previews WHERE token_id=?1 AND idempotency_key=?2 AND status='pending'").map_err(|e| e.to_string())?;
        st.query_map(params![who.token_id, key], |r| r.get::<_, String>(0)).map_err(|e| e.to_string())?.filter_map(Result::ok).collect() };
    db.execute("INSERT INTO migration_previews(id, token_id, token_name, department_id, department_name, idempotency_key, plan_hash, plan_json, status, created_at, manifest_json) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,'pending',?9,?10)",
        params![id, who.token_id, who.name, plan.department_id, plan.department_name, key, hash, plan_value.to_string(), now, m.to_string()]).map_err(|e| e.to_string())?;
    let mut out = answer(&id, "pending", &plan_value, false);
    if !same_key.is_empty() { out["sameKeyOtherContent"] = json!({"previewIds": same_key, "note": "These pending previews use the same idempotencyKey but different content. Each is a separate preview; tell the user which one is current, or use a new key for a new migration."}); }
    Ok(serde_json::to_string_pretty(&out).unwrap_or_default())
}

/// A preview that is being applied follows its batch: applied there means applied here, a batch that was undone or dropped puts the
/// preview back to pending (it can be reviewed and applied again), an interrupted one keeps waiting for the user's decision.
fn reconcile_in(db: &Connection) -> io::Result<()> {
    let mut q = db.prepare("SELECT id, batch_id FROM migration_previews WHERE status='applying'").map_err(io::Error::other)?;
    let rows: Vec<(String, Option<String>)> = q.query_map([], |r| Ok((r.get(0)?, r.get(1)?))).map_err(io::Error::other)?.collect::<rusqlite::Result<_>>().map_err(io::Error::other)?;
    for (id, batch) in rows {
        let state = match &batch { Some(b) => config_batch::batch_state_in(db, b)?, None => None };
        if matches!(&state, Some((status, _, _)) if status == "applied") {
            // The batch finished but the result may not have been saved (the app stopped in between): rebuild it from the draft written
            // before the batch ran (gaps, manual items, assumptions, readiness) and from what the batch's journal says was applied.
            let draft: Option<String> = db.query_row("SELECT result_json FROM migration_previews WHERE id=?1", [&id], |r| r.get(0)).map_err(io::Error::other)?;
            if let (Some(d), Some(b)) = (draft, &batch) {
                if let Ok(mut v) = serde_json::from_str::<Value>(&d) {
                    if v["applied"].is_null() {
                        let n: i64 = db.query_row("SELECT COUNT(*) FROM config_changes WHERE batch_id=?1 AND applied=1", [b], |r| r.get(0)).map_err(io::Error::other)?;
                        v["applied"] = json!(n);
                        v["recovered"] = json!(true);
                        db.execute("UPDATE migration_previews SET result_json=?2 WHERE id=?1", params![id, v.to_string()]).map_err(io::Error::other)?;
                    }
                }
            }
        }
        let next = match state { Some((status, _, _)) if status == "applied" => "applied", Some((status, applying, interrupted)) if status == "pending" && (applying || interrupted) => continue, _ => "pending" };
        db.execute("UPDATE migration_previews SET status=?2 WHERE id=?1", params![id, next]).map_err(io::Error::other)?;
    }
    Ok(())
}

/// UI: the previews that are waiting, being applied, or applied and not closed yet (full plans).
pub(super) fn list_in(db: &Connection) -> io::Result<Vec<Value>> {
    ensure(db)?;
    reconcile_in(db)?;
    let mut st = db.prepare("SELECT id, token_name, department_id, department_name, plan_hash, plan_json, created_at, status, batch_id, created_department_id, result_json FROM migration_previews WHERE status IN ('pending','applying','applied') AND closed IS NULL ORDER BY created_at DESC LIMIT 50").map_err(io::Error::other)?;
    let rows: Vec<(String, String, Option<String>, String, String, String, i64, String, Option<String>, Option<String>, Option<String>)> = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?, r.get(7)?, r.get(8)?, r.get(9)?, r.get(10)?))).map_err(io::Error::other)?.collect::<rusqlite::Result<_>>().map_err(io::Error::other)?;
    let mut out = vec![];
    for (id, token, dept, name, hash, plan, at, status, batch, created, result) in rows {
        let interrupted = batch.as_deref().and_then(|b| config_batch::batch_state_in(db, b).ok().flatten()).is_some_and(|(s, _, i)| s == "pending" && i);
        let department = created.clone().or(dept.clone());
        out.push(json!({"id": id, "tokenName": token, "departmentId": department, "departmentName": name, "planHash": hash, "createdAt": at, "status": status, "interrupted": interrupted,
            "createdDepartment": created.is_some(), "result": result.and_then(|r| serde_json::from_str::<Value>(&r).ok()), "plan": serde_json::from_str::<Value>(&plan).unwrap_or(Value::Null)}));
    }
    Ok(out)
}

// ---------------------------------------------------------------------------------------------------------------
// Apply (milestone M2b): the user's single click

fn row_of(db: &Connection, id: &str) -> io::Result<(String, String, Option<String>, Option<String>, Option<String>, String, Option<String>)> {
    db.query_row("SELECT status, plan_json, manifest_json, batch_id, created_department_id, department_name, result_json FROM migration_previews WHERE id=?1", [id],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?))).optional().map_err(io::Error::other)?.ok_or_else(|| io::Error::other("inbound.notFound"))
}

/// What the user's Apply does, in order, and what it leaves behind when it stops:
/// 1. checks the ticked rows (known, selectable, no problem, dependencies, confirmations; a set without coordinator, agents or flow only
///    with `accept_incomplete`) and that the team still looks as it did when the user reviewed it (`migration.planChanged` otherwise;
///    the stored preview is refreshed and nothing is written);
/// 2. creates the department when it does not exist (the only write outside the batch; an empty, visible department stays if a later
///    step stops, and a retry reuses it);
/// 3. proposes ONE batch with source `migration` and applies it at once through the journaled pipeline of config_batch.rs (atomic claim,
///    per-step journal, rollback, recovery after a kill).
/// Applying again after success returns the stored result without writing anything.
pub(super) fn apply_in(db: &mut Connection, root: &Path, id: &str, selected: &[String], confirmed: &[String], accept_incomplete: bool, now: i64) -> Result<Value, String> {
    ensure(db).map_err(|e| e.to_string())?;
    reconcile_in(db).map_err(|e| e.to_string())?;
    let (status, plan_json, manifest_json, _batch, mut created, _name, result) = row_of(db, id).map_err(|e| e.to_string())?;
    // An earlier attempt may have stopped after creating the department and before recording it: the id it chose beforehand is on the row.
    if status == "pending" && created.is_none() {
        let intent: Option<String> = db.query_row("SELECT department_intent FROM migration_previews WHERE id=?1", [id], |r| r.get(0)).map_err(|e| e.to_string())?;
        if let Some(i) = intent {
            let exists: bool = db.query_row("SELECT EXISTS(SELECT 1 FROM departments WHERE id=?1)", [&i], |r| r.get(0)).map_err(|e| e.to_string())?;
            if exists { db.execute("UPDATE migration_previews SET created_department_id=?2 WHERE id=?1", params![id, i]).map_err(|e| e.to_string())?; chat_storage::finish_department_created_in(db, root, &i); created = Some(i); }
        }
    }
    match status.as_str() {
        "applied" => return Ok(result.and_then(|r| serde_json::from_str(&r).ok()).unwrap_or_else(|| json!({"alreadyApplied": true}))),
        "applying" => return Err("migration.interrupted: this migration is waiting for a decision in the department's settings".into()),
        "pending" => {}
        _ => return Err("inbound.notFound".into()),
    }
    let mut value: Value = serde_json::from_str(&manifest_json.ok_or("migration.noManifest")?).map_err(|e| e.to_string())?;
    // A department an earlier attempt already created is reused: the manifest now points at it.
    if let Some(dep) = &created { value["department"] = json!({"id": dep}); }
    let plan = planner::preview_in(db, root, &value)?;
    if created.is_none() {
        let stored: Value = serde_json::from_str(&plan_json).unwrap_or(Value::Null);
        let reviewed = stored["items"].clone();
        if serde_json::to_value(&plan.items).map_err(|e| e.to_string())? != reviewed || stored["willCreateDepartment"] != json!(plan.will_create_department) || stored["departmentId"] != json!(plan.department_id) {
            let fresh = serde_json::to_value(&plan).map_err(|e| e.to_string())?;
            db.execute("UPDATE migration_previews SET plan_json=?2, plan_hash=?3 WHERE id=?1", params![id, fresh.to_string(), plan.plan_hash]).map_err(|e| e.to_string())?;
            return Err("migration.planChanged: the team changed since you reviewed this preview; review it again".into());
        }
    }
    planner::check_selection(&plan, selected, confirmed, accept_incomplete)?;
    let m = manifest::parse(&value).map_err(|e| e[0].to_string())?;
    // The department
    let (department, newly_created) = match (&plan.department_id, &created) {
        (Some(d), _) => (d.clone(), false),
        (None, Some(d)) => (d.clone(), false),
        (None, None) => {
            // The id is written BEFORE the department exists, so a stop between the two writes is recognised by the next attempt.
            let new_id = uuid::Uuid::new_v4().to_string();
            db.execute("UPDATE migration_previews SET department_intent=?2 WHERE id=?1", params![id, new_id]).map_err(|e| e.to_string())?;
            #[cfg(test)]
            if take_hook(&DEPT_CRASH) { let _ = chat_storage::create_department_with_id_in(db, &new_id, &plan.department_name); return Err("test.crash".into()); }
            let made = chat_storage::create_department_with_id_in(db, &new_id, &plan.department_name).map_err(|e| format!("migration.departmentFailed: {e}"))?;
            db.execute("UPDATE migration_previews SET created_department_id=?2 WHERE id=?1", params![id, made.id]).map_err(|e| e.to_string())?;
            chat_storage::finish_department_created_in(db, root, &made.id);
            (made.id, true)
        }
    };
    // With the department there, plan again against it (the rows keep their ids) and build the changes of the ticked rows.
    let plan = if newly_created { value["department"] = json!({"id": department}); planner::preview_in(db, root, &value)? } else { plan };
    if let Err(e) = planner::check_selection(&plan, selected, confirmed, accept_incomplete) { return Err(e); }
    let built = planner::changes_for(db, root, &m, &plan, selected)?;
    let batch = config_batch::propose_in(db, root, &department, config_batch::MIGRATION_SOURCE, &built.changes, now).map_err(|e| config_batch::explain(&e.to_string()))?;
    // The result, minus the count of applied changes, is saved together with the claim: if the app stops after the batch finishes, it is rebuilt from this.
    let draft = json!({"batchId": batch, "departmentId": department, "applied": Value::Null, "readiness": planner::readiness(&plan, selected), "savedNotVerified": true,
        "gaps": plan.gaps, "manual": plan.manual, "assumptions": plan.assumptions,
        "skipped": plan.items.iter().filter(|i| i.selectable && !selected.contains(&i.id)).map(|i| i.id.clone()).collect::<Vec<_>>()});
    db.execute("UPDATE migration_previews SET status='applying', batch_id=?2, result_json=?3 WHERE id=?1", params![id, batch, draft.to_string()]).map_err(|e| e.to_string())?;
    let change_ids = config_batch::change_ids_in(db, &batch).map_err(|e| e.to_string())?;
    match config_batch::apply_checked_in(db, root, &department, &batch, &change_ids, &change_ids, now) {
        Ok(done) => {
            #[cfg(test)]
            if take_hook(&RESULT_CRASH) { return Err("test.crash".into()); }
            let mut out = draft.clone();
            out["applied"] = done["applied"].clone();
            db.execute("UPDATE migration_previews SET status='applied', result_json=?2 WHERE id=?1", params![id, out.to_string()]).map_err(|e| e.to_string())?;
            Ok(out)
        }
        Err(e) => {
            // Still claimed (the engine stopped inside it) or marked interrupted: the batch's journal decides, never a guess here.
            let unfinished = config_batch::batch_state_in(db, &batch).ok().flatten().is_some_and(|(s, applying, i)| s == "pending" && (applying || i));
            if unfinished { return Err(format!("migration.interrupted: {}", config_batch::explain(&e.to_string()))); }
            // A clean failure: nothing was applied, the draft is dropped and the preview can be applied again.
            let _ = config_batch::discard_pending_in(db, &batch);
            db.execute("UPDATE migration_previews SET status='pending', batch_id=NULL WHERE id=?1", [id]).map_err(|e| e.to_string())?;
            Err(config_batch::explain(&e.to_string()))
        }
    }
}

#[cfg(test)]
thread_local! { static DEPT_CRASH: std::cell::Cell<bool> = const { std::cell::Cell::new(false) }; static RESULT_CRASH: std::cell::Cell<bool> = const { std::cell::Cell::new(false) }; }
#[cfg(test)]
fn take_hook(h: &'static std::thread::LocalKey<std::cell::Cell<bool>>) -> bool { h.with(|c| c.replace(false)) }

/// UI: dismisses a pending preview. It stays recorded as dismissed, so the same plan is not resurrected by a retry. An applied one is only
/// closed (hidden from the review list); `migration_verify` still finds it.
pub(super) fn dismiss_in(db: &Connection, id: &str) -> io::Result<()> {
    ensure(db)?;
    let n = db.execute("UPDATE migration_previews SET status='dismissed' WHERE id=?1 AND status='pending'", [id]).map_err(io::Error::other)?;
    if n == 0 {
        let m = db.execute("UPDATE migration_previews SET closed='1' WHERE id=?1 AND status='applied'", [id]).map_err(io::Error::other)?;
        if m == 0 { return Err(io::Error::other("inbound.notFound")); }
    }
    Ok(())
}

/// UI: removes the department an earlier attempt of this migration created and nothing came of. Only when the preview is still pending
/// (never applied, or undone) and the department is really empty: no agent, no flow, no message, no applied configuration. Never
/// automatic, never recursive: folders are removed only if their subfolders are empty. An applied migration is undone first.
pub(super) fn discard_in(db: &mut Connection, root: &Path, id: &str) -> Result<Value, String> {
    ensure(db).map_err(|e| e.to_string())?;
    let (status, _, _, _, created, _, _) = row_of(db, id).map_err(|e| e.to_string())?;
    let Some(department) = created else { return Err("migration.noDepartmentToDiscard".into()) };
    if status != "pending" { return Err("migration.departmentInUse".into()); }
    let count = |sql: &str| -> Result<i64, String> { db.query_row(sql, [&department], |r| r.get(0)).map_err(|e| e.to_string()) };
    let busy = count("SELECT COUNT(*) FROM agents WHERE department_id=?1")? + count("SELECT COUNT(*) FROM messages WHERE conversation_id IN (SELECT id FROM conversations WHERE department_id=?1)")?
        + count("SELECT COUNT(*) FROM config_batches WHERE department_id=?1 AND status NOT IN ('dismissed')")?;
    if busy > 0 { return Err("migration.departmentNotEmpty".into()); }
    let tx = db.transaction().map_err(|e| e.to_string())?;
    tx.execute("DELETE FROM conversations WHERE department_id=?1", [&department]).map_err(|e| e.to_string())?;
    tx.execute("DELETE FROM departments WHERE id=?1", [&department]).map_err(|e| format!("migration.departmentNotEmpty: {e}"))?;
    tx.execute("UPDATE migration_previews SET status='dismissed', created_department_id=NULL WHERE id=?1", [id]).map_err(|e| e.to_string())?;
    tx.commit().map_err(|e| e.to_string())?;
    // The folder: only what is empty goes; anything the user put there stays.
    if let Ok(folder) = chat_storage::department_folder_in(root, &department) {
        for sub in ["resources", "outputs", ".agents/skills", ".agents"] { let _ = std::fs::remove_dir(folder.join(sub)); }
        let _ = std::fs::remove_dir(&folder);
    }
    chat_storage::finish_agent_changed(db);
    Ok(json!({"discarded": department}))
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::inbound_store::{Config, Limits, Scope};

    fn db() -> Connection { let db = Connection::open_in_memory().unwrap(); db.execute_batch("PRAGMA foreign_keys=OFF;").unwrap(); db }
    fn who(scope: Scope) -> Principal { Principal { token_id: "t1".into(), name: "claude".into(), scope, config: Config::Read, limits: Limits::default(), auto: None } }

    #[test]
    fn the_guide_carries_a_valid_example_and_says_only_the_user_applies() {
        let g: Value = serde_json::from_str(&guide()).unwrap();
        assert!(g["status"].as_str().unwrap().contains("there is no apply tool") && g["status"].as_str().unwrap().contains("migration_verify"));
        let parsed = manifest::parse(&g["exampleManifest"]).unwrap();
        assert!(manifest::validate(&parsed).is_ok());
    }

    #[test]
    fn a_department_token_cannot_create_or_target_another_department() {
        let d = db();
        let mut m = manifest::example();
        let err = preview(&d, Path::new("."), &who(Scope::Department("d1".into())), &json!({"manifest": m.clone()}), 1).unwrap_err();
        assert!(err.starts_with("inbound.departmentNotAllowed"), "{err}");
        m["department"] = json!({"id": "other"});
        let err = preview(&d, Path::new("."), &who(Scope::Department("d1".into())), &json!({"manifest": m}), 1).unwrap_err();
        assert!(err.starts_with("inbound.departmentNotAllowed"), "{err}");
    }

    #[test]
    fn a_missing_manifest_is_refused() {
        let d = db();
        assert!(preview(&d, Path::new("."), &who(Scope::All), &json!({}), 1).unwrap_err().starts_with("inbound.invalidRequest"));
    }

    #[test]
    fn list_and_dismiss_round_trip() {
        let d = db(); ensure(&d).unwrap();
        d.execute("INSERT INTO migration_previews(id, token_id, token_name, department_id, department_name, idempotency_key, plan_hash, plan_json, status, created_at) VALUES ('mig-1','t1','claude',NULL,'X','k','sha256:aa','{}','pending',1)", []).unwrap();
        assert_eq!(list_in(&d).unwrap().len(), 1);
        dismiss_in(&d, "mig-1").unwrap();
        assert!(list_in(&d).unwrap().is_empty());
        assert!(dismiss_in(&d, "mig-1").is_err());
    }

    // A real (in-memory) database: previews are planned against it.
    fn app_db() -> Connection {
        let mut db = Connection::open_in_memory().unwrap();
        super::super::chat_storage::prepare(&mut db).unwrap();
        db.execute_batch("UPDATE providers SET enabled=0; UPDATE providers SET enabled=1 WHERE id IN ('claude','codex');").unwrap();
        db
    }
    fn root() -> std::path::PathBuf { let p = std::env::temp_dir().join(format!("migprev-{}", uuid::Uuid::new_v4())); std::fs::create_dir_all(&p).unwrap(); p }
    fn token(id: &str) -> Principal { Principal { token_id: id.into(), name: format!("tool-{id}"), scope: Scope::All, config: Config::Read, limits: Limits::default(), auto: None } }
    fn rows(db: &Connection) -> i64 { db.query_row("SELECT COUNT(*) FROM migration_previews", [], |r| r.get(0)).unwrap() }

    #[test]
    fn the_same_manifest_from_two_tokens_gives_two_previews_and_a_retry_gives_the_same_one() {
        let d = app_db();
        let args = json!({"manifest": manifest::example()});
        let first: Value = serde_json::from_str(&preview(&d, &root(), &token("t1"), &args, 1).unwrap()).unwrap();
        let other: Value = serde_json::from_str(&preview(&d, &root(), &token("t2"), &args, 2).unwrap()).unwrap();
        assert_ne!(first["previewId"], other["previewId"], "ids are global, so they must differ between tokens");
        assert_eq!(rows(&d), 2);
        let retry: Value = serde_json::from_str(&preview(&d, &root(), &token("t1"), &args, 3).unwrap()).unwrap();
        assert_eq!((retry["previewId"].clone(), retry["alreadySubmitted"].clone()), (first["previewId"].clone(), json!(true)));
        assert_eq!(rows(&d), 2);
        assert_eq!(list_in(&d).unwrap().len(), 2);
    }

    #[test]
    fn the_same_key_with_different_content_is_a_separate_preview_and_says_so() {
        let d = app_db();
        let t = token("t1");
        let a: Value = serde_json::from_str(&preview(&d, &root(), &t, &json!({"manifest": manifest::example()}), 1).unwrap()).unwrap();
        assert!(a.get("sameKeyOtherContent").is_none());
        let mut changed = manifest::example();
        changed["objective"] = json!("A different objective, same idempotencyKey.");
        let b: Value = serde_json::from_str(&preview(&d, &root(), &t, &json!({"manifest": changed}), 2).unwrap()).unwrap();
        assert_ne!(a["previewId"], b["previewId"]);
        assert_ne!(a["planHash"], b["planHash"]);
        assert_eq!(b["sameKeyOtherContent"]["previewIds"], json!([a["previewId"]]));
        assert_eq!(rows(&d), 2);
    }

    #[test]
    fn a_dismissed_preview_is_not_resurrected_by_a_retry() {
        let d = app_db();
        let args = json!({"manifest": manifest::example()});
        let a: Value = serde_json::from_str(&preview(&d, &root(), &token("t1"), &args, 1).unwrap()).unwrap();
        dismiss_in(&d, a["previewId"].as_str().unwrap()).unwrap();
        let again: Value = serde_json::from_str(&preview(&d, &root(), &token("t1"), &args, 2).unwrap()).unwrap();
        assert_eq!((again["status"].clone(), again["previewId"].clone()), (json!("dismissed"), a["previewId"].clone()));
        assert!(list_in(&d).unwrap().is_empty());
    }

    // ----- Apply (M2b) -----
    fn previewed(d: &Connection, r: &Path, m: Value) -> String {
        let out: Value = serde_json::from_str(&preview(d, r, &token("t1"), &json!({"manifest": m}), 1).unwrap()).unwrap();
        out["previewId"].as_str().unwrap().to_owned()
    }
    fn ids_of(plan: &Value) -> Vec<String> { plan["items"].as_array().unwrap().iter().filter(|i| i["selectable"] == true && i["defaultSelected"] == true && i["problems"].as_array().unwrap().is_empty()).map(|i| i["id"].as_str().unwrap().to_owned()).collect() }
    fn default_selection(d: &Connection, id: &str) -> Vec<String> { ids_of(&list_in(d).unwrap().into_iter().find(|p| p["id"] == id).unwrap()["plan"]) }
    fn agents_in(d: &Connection, dept: &str) -> Vec<(String, bool, String)> {
        let mut q = d.prepare("SELECT name, is_coordinator, provider FROM agents WHERE department_id=?1 ORDER BY name").unwrap();
        q.query_map([dept], |r| Ok((r.get(0)?, r.get::<_, i64>(1)? == 1, r.get(2)?))).unwrap().map(Result::unwrap).collect()
    }
    fn department_named(d: &Connection, name: &str) -> Option<String> { d.query_row("SELECT id FROM departments WHERE name=?1", [name], |r| r.get(0)).optional().unwrap() }

    #[test]
    fn one_apply_creates_the_department_coordinator_agents_skills_and_stages_and_a_retry_changes_nothing() {
        let (mut d, r) = (app_db(), root());
        let id = previewed(&d, &r, manifest::example());
        assert!(department_named(&d, "Content Lab").is_none(), "previewing writes nothing");
        let selected = default_selection(&d, &id);
        let done = apply_in(&mut d, &r, &id, &selected, &[], false, 5).unwrap();
        let dept = department_named(&d, "Content Lab").expect("the department was created");
        assert_eq!(done["departmentId"], json!(dept));
        assert_eq!(agents_in(&d, &dept).iter().map(|(n, c, p)| (n.as_str(), *c, p.as_str())).collect::<Vec<_>>(), vec![("Lead", true, "claude"), ("Reviewer", false, "codex"), ("Writer", false, "claude")]);
        let planning: i64 = d.query_row("SELECT coordinator_enabled FROM departments WHERE id=?1", [&dept], |r| r.get(0)).unwrap();
        assert_eq!(planning, 1, "planning is on with the coordinator");
        let writer: String = d.query_row("SELECT id FROM agents WHERE name='Writer'", [], |r| r.get(0)).unwrap();
        assert!(config_batch::read_own_skill(&r, &writer, "newsletter-tone").unwrap().is_some(), "the Skill was written");
        let instructions: String = d.query_row("SELECT instructions FROM agents WHERE name='Reviewer'", [], |r| r.get(0)).unwrap();
        assert!(instructions.contains("consistency and style"));
        let stages = super::super::flow_store::active_in(&d, &dept).unwrap();
        assert_eq!(stages.iter().map(|e| (e.agent_id == writer, e.stage)).collect::<Vec<_>>().len(), 2, "two agents in the flow, the coordinator is not one of them");
        assert_eq!(done["readiness"]["verdict"], json!("operational_with_gaps"), "saved is not the same as working: the source's gap and manual item are still there");
        assert_eq!(done["manual"].as_array().unwrap().len(), 1);
        assert_eq!(done["savedNotVerified"], json!(true));
        let again = apply_in(&mut d, &r, &id, &selected, &[], false, 6).unwrap();
        assert_eq!(again, done, "the stored answer comes back");
        assert_eq!(agents_in(&d, &dept).len(), 3, "no duplicates after the retry");
        assert_eq!(d.query_row::<i64, _, _>("SELECT COUNT(*) FROM departments WHERE name='Content Lab'", [], |r| r.get(0)).unwrap(), 1);
        assert_eq!(list_in(&d).unwrap()[0]["status"], json!("applied"));
    }

    #[test]
    fn apply_refuses_what_the_card_should_not_have_allowed_and_writes_nothing() {
        let (mut d, r) = (app_db(), root());
        let id = previewed(&d, &r, manifest::example());
        let all = default_selection(&d, &id);
        let only = |keep: &[&str]| -> Vec<String> { all.iter().filter(|i| keep.iter().any(|k| i.starts_with(k))).cloned().collect() };
        assert!(apply_in(&mut d, &r, &id, &[], &[], false, 5).unwrap_err().starts_with("migration.nothingSelected"));
        assert!(apply_in(&mut d, &r, &id, &["nope".into()], &[], false, 5).unwrap_err().starts_with("migration.invalidSelection"));
        assert!(apply_in(&mut d, &r, &id, &["department".into()], &[], false, 5).unwrap_err().starts_with("migration.invalidSelection"), "the department row is information, not a choice");
        assert!(apply_in(&mut d, &r, &id, &only(&["flow"]), &[], false, 5).unwrap_err().starts_with("migration.dependency"), "the flow needs its agents");
        assert!(apply_in(&mut d, &r, &id, &only(&["agent:"]), &[], false, 5).unwrap_err().starts_with("migration.incomplete"), "agents alone leave no coordinator and no flow");
        assert!(department_named(&d, "Content Lab").is_none(), "nothing was created by any refusal");
        assert_eq!(d.query_row::<i64, _, _>("SELECT COUNT(*) FROM config_batches", [], |r| r.get(0)).unwrap(), 0);
        // Only with the user's explicit confirmation does an incomplete set go through, and it is reported as incomplete.
        let done = apply_in(&mut d, &r, &id, &only(&["agent:", "instructions:"]), &[], true, 6).unwrap();
        assert_eq!(done["readiness"]["verdict"], json!("incomplete"));
    }

    #[test]
    fn a_team_that_changed_since_the_review_is_not_applied_and_the_preview_is_refreshed() {
        let (mut d, r) = (app_db(), root());
        let id = previewed(&d, &r, manifest::example());
        let selected = default_selection(&d, &id);
        // Somebody creates a department with the same name between the review and the click.
        d.execute("INSERT INTO departments(id, name) VALUES('x','Content Lab')", []).unwrap();
        let err = apply_in(&mut d, &r, &id, &selected, &[], false, 5).unwrap_err();
        assert!(err.starts_with("migration.planChanged"), "{err}");
        assert_eq!(d.query_row::<i64, _, _>("SELECT COUNT(*) FROM departments WHERE name='Content Lab'", [], |r| r.get(0)).unwrap(), 1, "no second department");
        let plan = &list_in(&d).unwrap()[0]["plan"];
        let department = plan["items"].as_array().unwrap().iter().find(|i| i["id"] == "department").unwrap();
        assert_eq!(department["problems"], json!(["departmentExists"]), "the card now shows the new fact");
    }

    #[test]
    fn a_kill_in_the_middle_leaves_the_department_visible_and_waiting_and_resume_finishes_it() {
        let (mut d, r) = (app_db(), root());
        let id = previewed(&d, &r, manifest::example());
        let selected = default_selection(&d, &id);
        config_batch::crash_at(1, "done");
        assert!(apply_in(&mut d, &r, &id, &selected, &[], false, 5).unwrap_err().starts_with("migration.interrupted"));
        let dept = department_named(&d, "Content Lab").expect("the department stays, visible");
        assert_eq!(config_batch::recover_in(&mut d, &r, 6).unwrap(), 1);
        let listed = list_in(&d).unwrap();
        assert_eq!((listed[0]["status"].clone(), listed[0]["interrupted"].clone(), listed[0]["departmentId"].clone()), (json!("applying"), json!(true), json!(dept)));
        let again = apply_in(&mut d, &r, &id, &selected, &[], false, 7).unwrap_err();
        assert!(again.starts_with("migration.interrupted"), "no second attempt while the first waits: {again}");
        let batch: String = d.query_row("SELECT batch_id FROM migration_previews", [], |r| r.get(0)).unwrap();
        config_batch::resume_in(&mut d, &r, &dept, &batch, 8).unwrap();
        assert_eq!(agents_in(&d, &dept).len(), 3, "no duplicates after resuming");
        assert_eq!(list_in(&d).unwrap()[0]["status"], json!("applied"));
    }

    #[test]
    fn an_existing_team_is_extended_and_never_overwritten() {
        let (mut d, r) = (app_db(), root());
        d.execute_batch("INSERT INTO departments(id,name) VALUES('d1','Content Lab');
            INSERT INTO conversations(id,department_id,kind,agent_id,title) VALUES('g1','d1','general',NULL,'General');
            INSERT INTO agents(id,department_id,name,provider,default_model,instructions,flow_position,flow_stage) VALUES('w','d1','Writer','claude','m1','My own writer text.',1,1);").unwrap();
        let mut m = manifest::example();
        m["department"] = json!({"id": "d1"});
        let id = previewed(&d, &r, m);
        let selected = default_selection(&d, &id);
        assert!(!selected.iter().any(|i| i == "instructions:writer"), "a conflicting text is never ticked by default");
        apply_in(&mut d, &r, &id, &selected, &[], false, 5).unwrap();
        let writer: String = d.query_row("SELECT instructions FROM agents WHERE id='w'", [], |r| r.get(0)).unwrap();
        assert_eq!(writer, "My own writer text.", "the existing agent keeps its instructions");
        assert_eq!(agents_in(&d, "d1").len(), 3);
    }

    #[test]
    fn a_stop_between_creating_the_department_and_recording_its_id_is_recognised_and_not_duplicated() {
        let (mut d, r) = (app_db(), root());
        let id = previewed(&d, &r, manifest::example());
        let selected = default_selection(&d, &id);
        DEPT_CRASH.with(|c| c.set(true));
        assert_eq!(apply_in(&mut d, &r, &id, &selected, &[], false, 5).unwrap_err(), "test.crash");
        let dept = department_named(&d, "Content Lab").expect("the department was committed before the stop");
        let recorded: Option<String> = d.query_row("SELECT created_department_id FROM migration_previews", [], |r| r.get(0)).unwrap();
        assert!(recorded.is_none(), "the stop happened before the id was recorded");
        // The preview still lists as pending, and applying again adopts the department instead of failing or creating a second one.
        assert_eq!(list_in(&d).unwrap()[0]["status"], json!("pending"));
        let out = apply_in(&mut d, &r, &id, &selected, &[], false, 6).unwrap();
        assert_eq!(out["departmentId"], json!(dept));
        assert_eq!(d.query_row::<i64, _, _>("SELECT COUNT(*) FROM departments WHERE name='Content Lab'", [], |r| r.get(0)).unwrap(), 1);
        assert_eq!(agents_in(&d, &dept).len(), 3);
        let listed = list_in(&d).unwrap();
        assert_eq!((listed[0]["status"].clone(), listed[0]["createdDepartment"].clone()), (json!("applied"), json!(true)));
        // The stopped attempt never reached the folder step; adopting the department completes it.
        let folder = chat_storage::department_folder_in(&r, &dept).unwrap();
        assert!(folder.is_dir(), "department folder exists after recovery: {folder:?}");
        assert!(folder.join("outputs").is_dir() || std::fs::read_dir(&folder).unwrap().next().is_some(), "its subfolders were created");
    }

    #[test]
    fn a_stop_between_finishing_the_batch_and_saving_the_result_rebuilds_the_result_with_the_manual_items() {
        let (mut d, r) = (app_db(), root());
        let id = previewed(&d, &r, manifest::example());
        let selected = default_selection(&d, &id);
        let before = list_in(&d).unwrap()[0]["plan"].clone();
        RESULT_CRASH.with(|c| c.set(true));
        assert_eq!(apply_in(&mut d, &r, &id, &selected, &[], false, 5).unwrap_err(), "test.crash");
        let dept = department_named(&d, "Content Lab").unwrap();
        assert_eq!(agents_in(&d, &dept).len(), 3, "the batch did finish");
        // Nothing was saved by the stopped call, yet the next read follows the batch and rebuilds the result.
        let listed = list_in(&d).unwrap();
        assert_eq!(listed[0]["status"], json!("applied"));
        let result = &listed[0]["result"];
        assert_eq!(result["recovered"], json!(true));
        assert_eq!(result["savedNotVerified"], json!(true));
        assert!(result["applied"].as_i64().unwrap() >= 5, "{result}");
        assert_eq!(result["manual"], before["manual"], "manual items survive");
        assert!(!result["manual"].as_array().unwrap().is_empty(), "the example has manual items");
        assert_eq!(result["gaps"], before["gaps"]);
        assert!(result["readiness"].to_string().contains("operational_with_gaps") || result["readiness"].to_string().contains("operational"), "{}", result["readiness"]);
        // Applying again returns that same result and writes nothing.
        let again = apply_in(&mut d, &r, &id, &selected, &[], false, 6).unwrap();
        assert_eq!(&again, result);
        assert_eq!(agents_in(&d, &dept).len(), 3);
    }

    fn verify_of(d: &Connection, r: &Path, tok: &Principal, id: &str) -> Value { serde_json::from_str(&verify(d, r, tok, &json!({"previewId": id})).unwrap()).unwrap() }

    #[test]
    fn verify_reports_what_is_really_there_and_never_more() {
        let (mut d, r) = (app_db(), root());
        let tok = token("t1");
        let id = previewed(&d, &r, manifest::example());
        assert_eq!(verify_of(&d, &r, &tok, &id)["verdict"], json!("not_applied"), "a preview is not an applied migration");
        let mut selected = default_selection(&d, &id);
        selected.retain(|i| !i.starts_with("skill:"));
        apply_in(&mut d, &r, &id, &selected, &[], false, 5).unwrap();
        let v = verify_of(&d, &r, &tok, &id);
        assert_eq!(v["verdict"], json!("operational_with_gaps"), "{v}");
        assert_eq!(v["drift"], json!(0));
        assert!(v["items"].as_array().unwrap().iter().all(|i| i["result"] == "match"));
        assert!(!v["notClaimed"].as_array().unwrap().is_empty());
        assert!(v["notClaimed"].to_string().contains("no task was run"));
        assert!(!v["skippedByUser"].as_array().unwrap().is_empty(), "what the user left out is reported as skipped, not as failure");
        assert!(!v["gaps"].as_array().unwrap().is_empty() || !v["manualRemaining"].as_array().unwrap().is_empty());
        // Another token cannot read it.
        let other = Principal { token_id: "t2".into(), ..token("t1") };
        assert_eq!(verify(&d, &r, &other, &json!({"previewId": id})).unwrap_err(), "inbound.notFound");
        // The user changes an agent afterwards: drift, never "operational".
        let dept = department_named(&d, "Content Lab").unwrap();
        d.execute("UPDATE agents SET instructions='Changed by the user.' WHERE department_id=?1 AND is_coordinator=0 AND instructions<>''", [&dept]).unwrap();
        let v = verify_of(&d, &r, &tok, &id);
        assert_eq!(v["verdict"], json!("drifted"), "{v}");
        assert!(v["drift"].as_i64().unwrap() >= 1);
    }

    #[test]
    fn verify_finds_a_team_that_stopped_being_operational() {
        let (mut d, r) = (app_db(), root());
        let tok = token("t1");
        let id = previewed(&d, &r, manifest::example());
        let selected = default_selection(&d, &id);
        apply_in(&mut d, &r, &id, &selected, &[], false, 5).unwrap();
        let dept = department_named(&d, "Content Lab").unwrap();
        d.execute("UPDATE agents SET is_coordinator=0 WHERE department_id=?1", [&dept]).unwrap();
        let v = verify_of(&d, &r, &tok, &id);
        assert_ne!(v["verdict"], json!("operational"));
        assert!(v["missing"].to_string().contains("coordinator") || v["verdict"] == json!("drifted"), "{v}");
    }

    #[test]
    fn an_empty_department_left_by_a_stopped_migration_can_be_discarded_and_a_used_one_cannot() {
        let (mut d, r) = (app_db(), root());
        let id = previewed(&d, &r, manifest::example());
        let selected = default_selection(&d, &id);
        DEPT_CRASH.with(|c| c.set(true));
        assert_eq!(apply_in(&mut d, &r, &id, &selected, &[], false, 5).unwrap_err(), "test.crash");
        // The attempt left the department; the next read adopts nothing yet, so record it as the card would see it after a retry attempt stopped.
        let dept = department_named(&d, "Content Lab").unwrap();
        d.execute("UPDATE migration_previews SET created_department_id=?2 WHERE id=?1", params![id, dept]).unwrap();
        let folder = chat_storage::department_folder_in(&r, &dept).unwrap();
        std::fs::create_dir_all(folder.join("resources")).unwrap();
        let listed = list_in(&d).unwrap();
        assert_eq!(listed[0]["createdDepartment"], json!(true));
        assert_eq!(discard_in(&mut d, &r, &id).unwrap()["discarded"], json!(dept));
        assert!(department_named(&d, "Content Lab").is_none());
        assert!(!folder.exists(), "the empty folder went with it");
        assert_eq!(list_in(&d).unwrap().len(), 0, "the preview is dismissed");
        // A department with an agent, or a migration that was applied, is never discarded.
        let mut m2 = manifest::example();
        m2["department"] = json!({"create": {"name": "Content Lab Two"}});
        let id2 = previewed(&d, &r, m2);
        let sel2 = default_selection(&d, &id2);
        apply_in(&mut d, &r, &id2, &sel2, &[], false, 6).unwrap();
        assert_eq!(discard_in(&mut d, &r, &id2).unwrap_err(), "migration.departmentInUse");
        assert!(department_named(&d, "Content Lab Two").is_some());
        // Closing an applied result hides it from the review list but verify still finds it.
        dismiss_in(&d, &id2).unwrap();
        assert!(list_in(&d).unwrap().is_empty());
        assert_ne!(verify_of(&d, &r, &token("t1"), &id2)["verdict"], json!("not_applied"));
    }

    #[test]
    fn a_department_that_has_agents_is_not_discarded_even_if_the_preview_is_pending() {
        let (mut d, r) = (app_db(), root());
        let id = previewed(&d, &r, manifest::example());
        let selected = default_selection(&d, &id);
        DEPT_CRASH.with(|c| c.set(true));
        let _ = apply_in(&mut d, &r, &id, &selected, &[], false, 5);
        let dept = department_named(&d, "Content Lab").unwrap();
        d.execute("UPDATE migration_previews SET created_department_id=?2 WHERE id=?1", params![id, dept]).unwrap();
        d.execute("INSERT INTO agents(id,department_id,name,provider,default_model,instructions,flow_position,flow_stage) VALUES('x',?1,'Mine','claude','m','',1,1)", [&dept]).unwrap();
        assert_eq!(discard_in(&mut d, &r, &id).unwrap_err(), "migration.departmentNotEmpty");
        assert!(department_named(&d, "Content Lab").is_some());
    }

    #[test]
    fn the_guide_states_the_rules_models_tripped_over_in_the_live_check() {
        let g: Value = serde_json::from_str(&guide()).unwrap();
        let text = g.to_string();
        for kind in manifest::MANUAL_KINDS { assert!(text.contains(kind), "{kind}"); }
        assert!(text.contains("list_providers") && text.contains("provider.preferred") && text.contains("LEAVE `provider` OUT"));
    }

    #[test]
    fn a_source_that_names_no_provider_gets_the_apps_choice_as_a_visible_assumption_and_applies() {
        let (mut d, r) = (app_db(), root());
        let mut m = manifest::example();
        m["coordinator"].as_object_mut().unwrap().remove("provider");
        for a in m["agents"].as_array_mut().unwrap() { a.as_object_mut().unwrap().remove("provider"); }
        let id = previewed(&d, &r, m);
        let plan = list_in(&d).unwrap().remove(0)["plan"].clone();
        let assumed = plan["assumptions"].to_string();
        assert!(assumed.contains("does not name a provider"), "{assumed}");
        assert_eq!(plan["items"].as_array().unwrap().iter().filter(|i| i["meta"]["providerAssumed"] == true).count(), 3, "coordinator and both agents");
        let selected = default_selection(&d, &id);
        let out = apply_in(&mut d, &r, &id, &selected, &[], false, 5).unwrap();
        assert!(out["assumptions"].to_string().contains("does not name a provider"), "the result keeps the assumption");
        let dept = department_named(&d, "Content Lab").unwrap();
        assert!(agents_in(&d, &dept).iter().all(|a| a.2 == "claude"), "first enabled in the app's own order: {:?}", agents_in(&d, &dept));
    }
}
