//! Team migration over the inbound MCP, milestone M1: PREVIEW ONLY.
//!
//! `migration_guide` explains the manifest and the design criteria; `migration_preview` validates a manifest, plans it against the
//! app's current state (migration_plan.rs) and stores the result as a pending preview that the user reviews in the app
//! (Review migration, also available in Settings > MCPs). Nothing about the configuration is written here: no department, agent, Skill or flow is
//! created, and there is no apply tool. The only write is the preview record itself (`migration_previews`).
use rusqlite::{Connection, OptionalExtension, params};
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

pub(super) fn ensure(db: &Connection) -> io::Result<()> { db.execute_batch(DDL).map_err(io::Error::other) }

/// What `migration_guide` returns: the criteria, the manifest contract and a small valid example.
pub(super) fn guide() -> String {
    let doc = json!({
        "status": "Preview only. migration_preview checks and plans a migration; the user reviews it in the app. Applying is not available yet, so never claim that a migration was applied.",
        "steps": [
            "1. Read the source workflow where the user granted access. This MCP cannot read it for you.",
            "2. If the department exists, call list_departments / list_agents / get_flow / get_coordinator first and reuse what is there (reuse.match = agent id or exact name).",
            "3. Build ONE manifest (schema sheansuke.migration/2) and call migration_preview. Fix every issue it reports and call again.",
            "4. Tell the user to review the card in the app (Review migration, also available in Settings > MCPs). Report blocking gaps and manual items exactly as the preview lists them."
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
        "limits": {"manifestBytes": 64 * 1024, "changes": planner::MAX_MIGRATION_CHANGES, "textChars": planner::MAX_MIGRATION_TEXT, "note": "A manifest over the 64 KiB request limit cannot be sent yet; split the source by department or shorten Skill bodies."},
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
        "note": "Nothing was written to the configuration. The user reviews this preview in the app (Review migration, also available in Settings > MCPs). Applying is not available yet: do not say the team was migrated. If readiness.verdict is blocked or incomplete, fix the problems and call migration_preview again."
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
    db.execute("INSERT INTO migration_previews(id, token_id, token_name, department_id, department_name, idempotency_key, plan_hash, plan_json, status, created_at) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,'pending',?9)",
        params![id, who.token_id, who.name, plan.department_id, plan.department_name, key, hash, plan_value.to_string(), now]).map_err(|e| e.to_string())?;
    let mut out = answer(&id, "pending", &plan_value, false);
    if !same_key.is_empty() { out["sameKeyOtherContent"] = json!({"previewIds": same_key, "note": "These pending previews use the same idempotencyKey but different content. Each is a separate preview; tell the user which one is current, or use a new key for a new migration."}); }
    Ok(serde_json::to_string_pretty(&out).unwrap_or_default())
}

/// UI: the pending previews (full plans).
pub(super) fn list_in(db: &Connection) -> io::Result<Vec<Value>> {
    ensure(db)?;
    let mut st = db.prepare("SELECT id, token_name, department_id, department_name, plan_hash, plan_json, created_at FROM migration_previews WHERE status='pending' ORDER BY created_at DESC LIMIT 50").map_err(io::Error::other)?;
    let rows = st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, Option<String>>(2)?, r.get::<_, String>(3)?, r.get::<_, String>(4)?, r.get::<_, String>(5)?, r.get::<_, i64>(6)?))).map_err(io::Error::other)?;
    let mut out = vec![];
    for row in rows { let (id, token, dept, name, hash, plan, at) = row.map_err(io::Error::other)?;
        out.push(json!({"id": id, "tokenName": token, "departmentId": dept, "departmentName": name, "planHash": hash, "createdAt": at, "plan": serde_json::from_str::<Value>(&plan).unwrap_or(Value::Null)}));
    }
    Ok(out)
}

/// UI: dismisses a pending preview. It stays recorded as dismissed, so the same plan is not resurrected by a retry.
pub(super) fn dismiss_in(db: &Connection, id: &str) -> io::Result<()> {
    ensure(db)?;
    let n = db.execute("UPDATE migration_previews SET status='dismissed' WHERE id=?1 AND status='pending'", [id]).map_err(io::Error::other)?;
    if n == 0 { return Err(io::Error::other("inbound.notFound")); }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::inbound_store::{Config, Limits, Scope};

    fn db() -> Connection { let db = Connection::open_in_memory().unwrap(); db.execute_batch("PRAGMA foreign_keys=OFF;").unwrap(); db }
    fn who(scope: Scope) -> Principal { Principal { token_id: "t1".into(), name: "claude".into(), scope, config: Config::Read, limits: Limits::default(), auto: None } }

    #[test]
    fn the_guide_carries_a_valid_example_and_says_apply_is_not_available() {
        let g: Value = serde_json::from_str(&guide()).unwrap();
        assert!(g["status"].as_str().unwrap().contains("Applying is not available") || g["status"].as_str().unwrap().contains("Preview only"));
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
}
