//! Persisted command approvals. These rules are only for an exact command in one flow or an explicitly approved department folder, never an executable wildcard.
//! This store is not exposed to agents: only a user's explicit approval may create a rule.
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
use std::io;

// Reserved scope values cannot collide with generated agent/flow UUIDs.
pub(super) const DEPARTMENT: &str = "@department";
pub(super) fn department_rule<'a>(scope: &Scope<'a>) -> Scope<'a> {
    Scope { flow_id: DEPARTMENT, agent_id: DEPARTMENT, ..*scope }
}

fn db_err(error: rusqlite::Error) -> io::Error { io::Error::other(error) }

#[derive(Clone, Copy, Debug, Default, PartialEq, serde::Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) enum Mode {
    #[default]
    Ask,
    Remember,
    Auto,
}

pub(super) fn ensure_modes(db: &Connection) -> io::Result<()> {
    db.execute_batch("CREATE TABLE IF NOT EXISTS command_modes (
        department_id TEXT PRIMARY KEY REFERENCES departments(id) ON DELETE CASCADE,
        mode TEXT NOT NULL CHECK(mode IN ('ask','remember','auto')));
        CREATE TABLE IF NOT EXISTS command_audit (
        id TEXT PRIMARY KEY, department_id TEXT NOT NULL, flow_id TEXT,
        source TEXT NOT NULL, decision TEXT, status TEXT NOT NULL,
        wait_ms INTEGER, execution_ms INTEGER, created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP);
        CREATE INDEX IF NOT EXISTS command_audit_flow ON command_audit(department_id,flow_id);
        UPDATE command_audit SET status='interrupted' WHERE status IN ('waiting','running');").map_err(db_err)
}

/// One record per request. Only an actual user response is a human decision.
pub(super) fn audit_start(db:&Connection, department:&str, flow:Option<&str>, source:&str)->io::Result<String> {
    let id=uuid::Uuid::new_v4().to_string();
    db.execute("INSERT INTO command_audit(id,department_id,flow_id,source,status) VALUES(?1,?2,?3,?4,?5)",
        params![id,department,flow,source,if source=="human" {"waiting"} else {"authorized"}]).map_err(db_err)?;
    Ok(id)
}
pub(super) fn audit_decision(db:&Connection,id:&str,decision:&str,wait_ms:i64)->io::Result<()> {
    db.execute("UPDATE command_audit SET decision=?2,wait_ms=?3,status=?4 WHERE id=?1 AND status='waiting'",
        params![id,decision,wait_ms,if decision=="approved" {"authorized"} else {"closed"}]).map_err(db_err)?;
    Ok(())
}
pub(super) fn audit_execution(db:&Connection,id:&str,status:&str,ms:Option<i64>)->io::Result<()> {
    db.execute("UPDATE command_audit SET status=?2,execution_ms=?3 WHERE id=?1",params![id,status,ms]).map_err(db_err)?;
    Ok(())
}
pub(super) fn audit_metrics(db:&Connection,department:&str,flow:&str)->io::Result<serde_json::Value> {
    let values:(i64,i64,i64,i64,i64,i64,i64)=db.query_row("SELECT
        coalesce(sum(decision='approved'),0),coalesce(sum(decision='rejected'),0),
        coalesce(sum(source='automatic' AND status IN ('running','done','failed','timedOut','cancelled','interrupted')),0),coalesce(sum(status IN ('failed','timedOut','interrupted')),0),
        coalesce(sum(execution_ms),0),coalesce(sum(wait_ms),0),coalesce(sum(decision='expired'),0)
        FROM command_audit WHERE department_id=?1 AND flow_id=?2",params![department,flow],
        |r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?,r.get(5)?,r.get(6)?))).map_err(db_err)?;
    Ok(serde_json::json!({"approvals":values.0,"rejections":values.1,"automaticQueries":values.2,
        "commandErrors":values.3,"executionMs":values.4,"waitMs":values.5,"expired":values.6}))
}

pub(super) fn mode_in(db: &Connection, department: &str) -> io::Result<Mode> {
    let saved: Option<String> = db.query_row("SELECT mode FROM command_modes WHERE department_id=?1",
        [department], |row| row.get(0)).optional().map_err(db_err)?;
    Ok(match saved.as_deref() {
        Some("remember") => Mode::Remember,
        Some("auto") => Mode::Auto,
        _ => Mode::Ask,
    })
}

pub(super) fn mode(department: &str, update: Option<Mode>) -> io::Result<Mode> {
    let db = super::chat_storage::open()?;
    if let Some(value) = update {
        let name = match value { Mode::Ask => "ask", Mode::Remember => "remember", Mode::Auto => "auto" };
        db.execute("INSERT INTO command_modes(department_id,mode) VALUES(?1,?2)
            ON CONFLICT(department_id) DO UPDATE SET mode=excluded.mode", params![department,name]).map_err(db_err)?;
    }
    mode_in(&db, department)
}

/// Version 19. The version and table are committed together so a failed migration leaves the old database intact.
pub(super) fn migrate(db: &mut Connection) -> io::Result<()> {
    let version: i64 = db.pragma_query_value(None, "user_version", |r| r.get(0)).map_err(db_err)?;
    if version >= 19 { return Ok(()); }
    let tx = db.transaction().map_err(db_err)?;
    tx.execute_batch("CREATE TABLE command_rules (
        id TEXT PRIMARY KEY,
        department_id TEXT NOT NULL,
        flow_id TEXT NOT NULL,
        agent_id TEXT NOT NULL,
        cwd TEXT NOT NULL,
        command TEXT NOT NULL,
        os TEXT NOT NULL,
        shell TEXT NOT NULL,
        created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
        UNIQUE(department_id, flow_id, agent_id, cwd, command, os, shell)
    );
    PRAGMA user_version=19;").map_err(db_err)?;
    tx.commit().map_err(db_err)
}

/// Persist bounded command history separately from remembered permissions.
pub(super) fn migrate_runs(db: &mut Connection) -> io::Result<()> {
    let version: i64 = db.pragma_query_value(None, "user_version", |r| r.get(0)).map_err(db_err)?;
    if version >= 20 { return Ok(()); }
    let tx = db.transaction().map_err(db_err)?;
    tx.execute_batch("CREATE TABLE command_runs (
        id TEXT PRIMARY KEY, department_id TEXT NOT NULL,
        status TEXT NOT NULL, payload TEXT NOT NULL CHECK(json_valid(payload)),
        created_at INTEGER NOT NULL DEFAULT (unixepoch())
    );
    CREATE INDEX command_runs_by_department ON command_runs(department_id, created_at DESC);
    PRAGMA user_version=20;").map_err(db_err)?;
    tx.commit().map_err(db_err)
}

/// Save a complete view atomically; retaining only the newest 100 completed entries per department bounds storage.
pub(super) fn save_run_in(db: &mut Connection, id: &str, department: &str, status: &str, payload: &str) -> io::Result<()> {
    let tx = db.transaction().map_err(db_err)?;
    tx.execute("INSERT INTO command_runs(id,department_id,status,payload) VALUES(?1,?2,?3,?4) ON CONFLICT(id) DO UPDATE SET status=excluded.status,payload=excluded.payload WHERE command_runs.department_id=excluded.department_id", params![id,department,status,payload]).map_err(db_err)?;
    tx.execute("DELETE FROM command_runs WHERE department_id=?1 AND status!='running' AND id NOT IN (SELECT id FROM command_runs WHERE department_id=?1 AND status!='running' ORDER BY created_at DESC,rowid DESC LIMIT 100)", [department]).map_err(db_err)?;
    tx.commit().map_err(db_err)
}

pub(super) fn recover_runs_in(db: &Connection) -> io::Result<usize> {
    db.execute("UPDATE command_runs SET status='interrupted',payload=json_set(payload,'$.status','interrupted') WHERE status='running'", []).map_err(db_err)
}

pub(super) fn run_payloads_in(db: &Connection, department: &str) -> io::Result<Vec<String>> {
    let mut query = db.prepare("SELECT payload FROM command_runs WHERE department_id=?1 ORDER BY created_at DESC,rowid DESC LIMIT 104").map_err(db_err)?;
    let rows = query.query_map([department], |row| row.get(0)).map_err(db_err)?;
    rows.collect::<rusqlite::Result<_>>().map_err(db_err)
}

/// All fields are compared exactly. `flow_id` is mandatory: direct chats cannot create unbounded remembered rules.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub(super) struct Rule {
    pub id: String,
    pub department_id: String,
    pub flow_id: String,
    pub agent_id: String,
    pub agent_name: String,
    pub task_label: String,
    pub cwd: String,
    pub command: String,
    pub os: String,
    pub shell: String,
    pub created_at: String,
}

#[derive(Debug)]
pub(super) struct Scope<'a> {
    pub department_id: &'a str,
    pub flow_id: &'a str,
    pub agent_id: &'a str,
    pub cwd: &'a str,
    pub command: &'a str,
    pub os: &'a str,
    pub shell: &'a str,
}

fn valid(scope: &Scope<'_>) -> bool {
    [scope.department_id, scope.flow_id, scope.agent_id, scope.cwd, scope.command, scope.os, scope.shell]
        .iter().all(|v| !v.is_empty() && !v.contains('\0'))
}

pub(super) fn matches_in(db: &Connection, scope: &Scope<'_>) -> io::Result<bool> {
    if !valid(scope) { return Ok(false); }
    db.query_row("SELECT 1 FROM command_rules WHERE department_id=?1 AND flow_id=?2 AND agent_id=?3 AND cwd=?4 AND command=?5 AND os=?6 AND shell=?7",
        params![scope.department_id, scope.flow_id, scope.agent_id, scope.cwd, scope.command, scope.os, scope.shell], |_| Ok(()))
        .optional().map(|r| r.is_some()).map_err(db_err)
}

/// The caller must have obtained a user decision for precisely this scope before calling this function.
pub(super) fn remember_in(db: &Connection, scope: &Scope<'_>) -> io::Result<()> {
    if !valid(scope) { return Err(io::Error::other("commands.invalidScope")); }
    db.execute("INSERT INTO command_rules(id,department_id,flow_id,agent_id,cwd,command,os,shell) VALUES(?1,?2,?3,?4,?5,?6,?7,?8) ON CONFLICT(department_id,flow_id,agent_id,cwd,command,os,shell) DO NOTHING",
        params![uuid::Uuid::new_v4().to_string(), scope.department_id, scope.flow_id, scope.agent_id, scope.cwd, scope.command, scope.os, scope.shell]).map_err(db_err)?;
    Ok(())
}

pub(super) fn list_in(db: &Connection, department: &str) -> io::Result<Vec<Rule>> {
    let mut q = db.prepare("SELECT r.id,r.department_id,r.flow_id,r.agent_id,COALESCE(a.name,r.agent_id),COALESCE(NULLIF(p.goal,''),NULLIF(f.request,''),'Task'),r.cwd,r.command,r.os,r.shell,r.created_at FROM command_rules r LEFT JOIN agents a ON a.id=r.agent_id LEFT JOIN flows f ON f.id=r.flow_id LEFT JOIN plans p ON p.id=f.plan_id WHERE r.department_id=?1 ORDER BY COALESCE(a.name,r.agent_id) COLLATE NOCASE,r.created_at DESC,r.id").map_err(db_err)?;
    let rows = q.query_map([department], |r| Ok(Rule { id:r.get(0)?, department_id:r.get(1)?, flow_id:r.get(2)?, agent_id:r.get(3)?, agent_name:r.get(4)?, task_label:r.get(5)?, cwd:r.get(6)?, command:r.get(7)?, os:r.get(8)?, shell:r.get(9)?, created_at:r.get(10)? })).map_err(db_err)?;
    rows.collect::<rusqlite::Result<_>>().map_err(db_err)
}

pub(super) fn revoke_in(db: &Connection, department: &str, id: &str) -> io::Result<bool> {
    db.execute("DELETE FROM command_rules WHERE department_id=?1 AND id=?2", params![department,id]).map(|n| n == 1).map_err(db_err)
}

pub(super) fn list(department: &str) -> io::Result<Vec<Rule>> { list_in(&super::chat_storage::open()?, department) }
pub(super) fn revoke(department: &str, id: &str) -> io::Result<bool> { revoke_in(&super::chat_storage::open()?, department, id) }

#[cfg(test)]
mod tests {
    use super::*;
    fn scope<'a>(command: &'a str) -> Scope<'a> { Scope { department_id:"d", flow_id:"f", agent_id:"a", cwd:"C:/work", command, os:"windows", shell:"cmd" } }
    #[test]
    fn audit_separates_human_decisions_from_queries_and_execution() {
        let db=Connection::open_in_memory().unwrap();
        ensure_modes(&db).unwrap();
        let auto=audit_start(&db,"d",Some("f"),"automatic").unwrap();
        audit_execution(&db,&auto,"running",None).unwrap();
        audit_execution(&db,&auto,"done",Some(12)).unwrap();
        let rejected=audit_start(&db,"d",Some("f"),"human").unwrap();
        audit_decision(&db,&rejected,"rejected",20).unwrap();
        let approved=audit_start(&db,"d",Some("f"),"human").unwrap();
        audit_decision(&db,&approved,"approved",30).unwrap();
        audit_execution(&db,&approved,"failed",Some(40)).unwrap();
        audit_start(&db,"other",Some("f"),"human").unwrap();
        assert_eq!(audit_metrics(&db,"d","f").unwrap(),serde_json::json!({"approvals":1,"rejections":1,"automaticQueries":1,"commandErrors":1,"executionMs":52,"waitMs":50,"expired":0}));
    }
    #[test]
    fn project_rule_matches_only_the_authorized_execution_context() {
        let mut db=Connection::open_in_memory().unwrap();
        migrate(&mut db).unwrap();
        let grant=Scope {flow_id:"@project:folder:1\nC:/work",agent_id:DEPARTMENT,..scope("npm test")};
        remember_in(&db,&grant).unwrap();
        assert!(matches_in(&db,&grant).unwrap());
        for changed in [Scope {flow_id:"@project:folder:2\nC:/work",..grant},
            Scope {department_id:"other",..grant},Scope {command:"npm test --watch",..grant},
            Scope {cwd:"C:/work/sub",..grant},Scope {shell:"other",..grant}] {
            assert!(!matches_in(&db,&changed).unwrap());
        }
    }
    #[test]
    fn department_command_is_exact_and_revocable() {
        let mut db = Connection::open_in_memory().unwrap();
        migrate(&mut db).unwrap();
        let original = scope("npm test");
        remember_in(&db, &department_rule(&original)).unwrap();
        let other = Scope { agent_id:"b", flow_id:"another", ..original };
        assert!(matches_in(&db, &department_rule(&other)).unwrap());
        for changed in [Scope {cwd:"elsewhere", ..other}, Scope {department_id:"other", ..other}, scope("npm test && other")] {
            assert!(!matches_in(&db, &department_rule(&changed)).unwrap());
        }
        let id:String = db.query_row("SELECT id FROM command_rules", [], |r| r.get(0)).unwrap();
        assert!(revoke_in(&db,"d",&id).unwrap());
        assert!(!matches_in(&db, &department_rule(&other)).unwrap());
    }
    #[test]
    fn rules_match_every_field_and_can_be_reviewed_and_revoked() {
        let mut db = Connection::open_in_memory().unwrap();
        migrate(&mut db).unwrap();
        let original = scope("npm run test");
        assert!(!matches_in(&db, &original).unwrap());
        remember_in(&db, &original).unwrap();
        remember_in(&db, &original).unwrap();
        assert!(matches_in(&db, &original).unwrap());
        assert!(!matches_in(&db, &scope("npm run test && other")).unwrap());
        assert!(!matches_in(&db, &Scope { flow_id:"other", ..scope("npm run test") }).unwrap());
        assert!(!matches_in(&db, &Scope { agent_id:"other", ..scope("npm run test") }).unwrap());
        assert!(!matches_in(&db, &Scope { cwd:"C:/other", ..scope("npm run test") }).unwrap());
        assert!(!matches_in(&db, &Scope { shell:"powershell", ..scope("npm run test") }).unwrap());
        assert!(!matches_in(&db, &Scope { os:"macos", ..scope("npm run test") }).unwrap());
        assert!(!matches_in(&db, &Scope { department_id:"other", ..scope("npm run test") }).unwrap());
        assert!(remember_in(&db, &Scope { flow_id:"", ..scope("npm run test") }).is_err());
        db.execute_batch("CREATE TABLE agents(id TEXT PRIMARY KEY,name TEXT); CREATE TABLE flows(id TEXT PRIMARY KEY,request TEXT,plan_id TEXT); CREATE TABLE plans(id TEXT PRIMARY KEY,goal TEXT); INSERT INTO agents VALUES('a','Developer'); INSERT INTO flows VALUES('f','fallback request',NULL);").unwrap();
        let rules = list_in(&db, "d").unwrap();
        assert_eq!(rules.len(), 1);
        assert_eq!((rules[0].agent_name.as_str(),rules[0].task_label.as_str()),("Developer","fallback request"));
        assert!(!revoke_in(&db, "other", &rules[0].id).unwrap());
        assert!(revoke_in(&db, "d", &rules[0].id).unwrap());
        assert!(!matches_in(&db, &original).unwrap());
    }

    #[test]
    fn migration_is_atomic_and_does_not_change_existing_data_on_failure() {
        let mut db = Connection::open_in_memory().unwrap();
        db.execute_batch("CREATE TABLE existing(value TEXT); INSERT INTO existing VALUES('preserved'); CREATE TABLE command_rules(unexpected TEXT); PRAGMA user_version=18;").unwrap();
        assert!(migrate(&mut db).is_err());
        let version: i64 = db.pragma_query_value(None, "user_version", |r| r.get(0)).unwrap();
        let value: String = db.query_row("SELECT value FROM existing", [], |r| r.get(0)).unwrap();
        assert_eq!(version, 18);
        assert_eq!(value, "preserved");
    }

    #[test]
    fn command_history_recovers_running_entries_without_changing_completed_results() {
        let mut db = Connection::open_in_memory().unwrap();
        migrate(&mut db).unwrap();
        migrate_runs(&mut db).unwrap();
        save_run_in(&mut db, "running", "d", "running", r#"{"id":"running","status":"running","result":null}"#).unwrap();
        save_run_in(&mut db, "done", "d", "done", r#"{"id":"done","status":"done","result":{"stdout":"ok"}}"#).unwrap();
        save_run_in(&mut db, "other", "other", "done", r#"{"id":"other","status":"done"}"#).unwrap();
        assert_eq!(recover_runs_in(&db).unwrap(), 1);
        let rows: Vec<serde_json::Value> = run_payloads_in(&db, "d").unwrap().iter().map(|s| serde_json::from_str(s).unwrap()).collect();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows.iter().find(|r| r["id"] == "running").unwrap()["status"], "interrupted");
        assert_eq!(rows.iter().find(|r| r["id"] == "done").unwrap()["result"]["stdout"], "ok");
    }

    #[test]
    fn shared_engine_lock_prevents_two_live_instances() {
        let root = std::env::temp_dir().join(format!("sheansuke-engine-lock-{}", uuid::Uuid::new_v4()));
        let first = super::super::chat_storage::lock_engine_in(&root).unwrap();
        assert!(super::super::chat_storage::lock_engine_in(&root).is_err());
        drop(first);
        let next = super::super::chat_storage::lock_engine_in(&root).unwrap();
        drop(next);
        std::fs::remove_dir_all(root).unwrap();
    }
}
