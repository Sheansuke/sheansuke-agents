// Department removal. Only app-owned folders are moved to trash. Linked folders are never removed.
use std::{io, path::{Path, PathBuf}};
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use serde::Serialize;

fn error(code:&str) -> io::Error { io::Error::other(format!("departmentDelete.{code}")) }
fn db_error(e:rusqlite::Error) -> io::Error { io::Error::other(e) }

#[derive(Serialize)]
#[serde(rename_all="camelCase")]
pub(super) struct Preview {
    pub id:String, pub name:String, pub agents:usize, pub conversations:usize,
    pub last_department:bool, pub busy:bool, pub lobby_conflicts:Vec<String>,
}
fn agent_ids(db:&Connection,id:&str) -> io::Result<Vec<(String,String)>> {
    let mut q=db.prepare("SELECT id,name FROM agents WHERE department_id=?1 ORDER BY rowid").map_err(db_error)?;
    let rows=q.query_map([id],|r| Ok((r.get(0)?,r.get(1)?))).map_err(db_error)?;
    rows.collect::<rusqlite::Result<_>>().map_err(db_error)
}
pub(super) fn preview_in(db:&Connection,id:&str) -> io::Result<Preview> {
    let name:String=db.query_row("SELECT name FROM departments WHERE id=?1",[id],|r|r.get(0)).optional().map_err(db_error)?.ok_or_else(||error("notFound"))?;
    let agents=agent_ids(db,id)?;
    let count:i64=db.query_row("SELECT COUNT(*) FROM conversations WHERE department_id=?1",[id],|r|r.get(0)).map_err(db_error)?;
    let departments:i64=db.query_row("SELECT COUNT(*) FROM departments",[],|r|r.get(0)).map_err(db_error)?;
    let mut conflicts=Vec::new();
    for (_,name) in &agents {
        let exists=super::chat_storage::name_taken(db,None,name)?;
        if exists { conflicts.push(name.clone()); }
    }
    let busy=super::flow_store::unfinished_in(db,id)?.is_some()
        || super::coordinator::planning_busy(id)
        || super::command_runner::list(id).iter().any(|r| r.status=="running")
        || !super::file_gate::pending(id).is_empty()
        || agents.iter().any(|(a,_)|super::agent_deletion::in_turn(a));
    Ok(Preview{id:id.into(),name,agents:agents.len(),conversations:count as usize,last_department:departments<=1,busy,lobby_conflicts:conflicts})
}
pub(super) fn preview(id:&str) -> io::Result<Preview> { preview_in(&super::chat_storage::open()?,id) }

fn stage(from:PathBuf,to:PathBuf,moves:&mut Vec<(PathBuf,PathBuf)>) -> io::Result<()> {
    match std::fs::symlink_metadata(&from) {
        Err(e) if e.kind()==io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e),
        Ok(_) => ()
    }
    if let Some(parent)=to.parent() { std::fs::create_dir_all(parent)?; }
    std::fs::rename(&from,&to)?;
    moves.push((from,to));
    Ok(())
}
pub(super) fn delete_in(db:&mut Connection,root:&Path,id:&str,mode:&str) -> io::Result<String> {
    if !matches!(mode,"lobby"|"delete") { return Err(error("invalidMode")); }
    let tx=db.transaction_with_behavior(TransactionBehavior::Immediate).map_err(db_error)?;
    let preview=preview_in(&tx,id)?;
    if preview.last_department { return Err(error("lastDepartment")); }
    if preview.busy { return Err(error("busy")); }
    if mode=="lobby" && !preview.lobby_conflicts.is_empty() { return Err(error("lobbyConflict")); }
    let agents=agent_ids(&tx,id)?;
    let mut marks=Vec::new();
    for (agent,_) in &agents { marks.push(super::agent_deletion::mark_deleting(agent).ok_or_else(||error("busy"))?); }
    let fallback:String=tx.query_row("SELECT id FROM departments WHERE id<>?1 ORDER BY id<>'default',rowid LIMIT 1",[id],|r|r.get(0)).map_err(db_error)?;
    // Preserve private chats for surviving agents, including agents already in the lobby.
    tx.execute("UPDATE conversations SET department_id=?1 WHERE department_id=?2 AND kind='private' AND (?3='lobby' OR agent_id NOT IN (SELECT id FROM agents WHERE department_id=?2))",params![fallback,id,mode]).map_err(db_error)?;
    if mode=="lobby" {
        tx.execute("UPDATE agents SET department_id=NULL,enabled=1,flow_position=NULL,flow_stage=NULL,is_coordinator=0,updated_at=CURRENT_TIMESTAMP WHERE department_id=?1",[id]).map_err(db_error)?;
    }
    if mode=="delete" {
        for (agent,_) in &agents {
            super::guardrail_store::delete_owner_in(&tx,super::guardrail_store::Scope::Agent(agent))?;
            tx.execute("DELETE FROM messages WHERE conversation_id IN (SELECT id FROM conversations WHERE kind='private' AND agent_id=?1)",[agent]).map_err(db_error)?;
            tx.execute("DELETE FROM conversations WHERE kind='private' AND agent_id=?1",[agent]).map_err(db_error)?;
            tx.execute("DELETE FROM agents WHERE id=?1",[agent]).map_err(db_error)?;
        }
    }
    super::guardrail_store::delete_owner_in(&tx,super::guardrail_store::Scope::Department(id))?;
    tx.execute("DELETE FROM flows WHERE department_id=?1",[id]).map_err(db_error)?;
    tx.execute("DELETE FROM messages WHERE conversation_id IN (SELECT id FROM conversations WHERE department_id=?1)",[id]).map_err(db_error)?;
    tx.execute("DELETE FROM conversations WHERE department_id=?1",[id]).map_err(db_error)?;
    tx.execute("DELETE FROM inbound_budget WHERE token_id IN (SELECT id FROM inbound_tokens WHERE department_id=?1)",[id]).map_err(db_error)?;
    tx.execute("DELETE FROM inbound_created WHERE department_id=?1 OR token_id IN (SELECT id FROM inbound_tokens WHERE department_id=?1)",[id]).map_err(db_error)?;
    for table in ["task_queue_events","command_rules","command_runs","command_audit","autonomous_log","inbound_log","inbound_events"] {
        tx.execute(&format!("DELETE FROM {table} WHERE department_id=?1"),[id]).map_err(db_error)?;
    }
    tx.execute("DELETE FROM departments WHERE id=?1",[id]).map_err(db_error)?;
    tx.execute("UPDATE app_state SET value=?1 WHERE key='active_department' AND value=?2",params![fallback,id]).map_err(db_error)?;
    let trash=root.join("trash").join("deleted-departments").join(uuid::Uuid::new_v4().to_string());
    let mut moves=Vec::new();
    let result=(|| -> io::Result<()> {
        stage(super::chat_storage::department_folder_in(root,id)?,trash.join("department"),&mut moves)?;
        if mode=="delete" {
            for (agent,_) in &agents {
                stage(super::skill_store::agent_folder_in(root,agent)?,trash.join("agents").join(agent),&mut moves)?;
            }
        }
        tx.commit().map_err(db_error)
    })();
    if let Err(e)=result {
        for (from,to) in moves.iter().rev() {
            if let Err(restore)=std::fs::rename(to,from) { eprintln!("[sheansuke] Cannot restore {}: {restore}",from.display()); }
        }
        return Err(e);
    }
    Ok(fallback)
}
pub(super) fn delete(id:&str,mode:&str) -> io::Result<String> {
    let mut db=super::chat_storage::open()?;
    let root=super::chat_storage::app_root()?;
    let fallback=delete_in(&mut db,&root,id,mode)?;
    super::chat_storage::refresh_folder_labels_in(&db,&root);
    Ok(fallback)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fixture() -> (Connection,PathBuf,String) {
        let mut db=Connection::open_in_memory().unwrap();
        db.execute_batch("PRAGMA foreign_keys=ON;").unwrap();
        super::super::chat_storage::prepare(&mut db).unwrap();
        let agent=uuid::Uuid::new_v4().to_string();
        db.execute_batch("INSERT INTO departments(id,name) VALUES('lab','Lab');
            INSERT INTO app_state(key,value) VALUES('active_department','lab') ON CONFLICT(key) DO UPDATE SET value='lab';").unwrap();
        db.execute("INSERT INTO agents(id,department_id,name,provider) VALUES(?1,'lab','Alice','codex')",[&agent]).unwrap();
        db.execute("INSERT INTO conversations(id,department_id,kind,agent_id,title) VALUES
            ('g','lab','general',NULL,'General'),('p','lab','private',?1,'Private')",[&agent]).unwrap();
        let root=std::env::temp_dir().join(format!("department-delete-test-{}",uuid::Uuid::new_v4()));
        std::fs::create_dir_all(root.join("departments/lab")).unwrap();
        std::fs::create_dir_all(root.join("agents").join(&agent)).unwrap();
        (db,root,agent)
    }
    #[test]
    fn lobby_preserves_agent_and_private_chat() {
        let (mut db,root,agent)=fixture();
        assert_eq!(delete_in(&mut db,&root,"lab","lobby").unwrap(),"default");
        let department:Option<String>=db.query_row("SELECT department_id FROM agents WHERE id=?1",[&agent],|r|r.get(0)).unwrap();
        assert!(department.is_none());
        let chat:String=db.query_row("SELECT department_id FROM conversations WHERE id='p'",[],|r|r.get(0)).unwrap();
        assert_eq!(chat,"default");
        assert!(root.join("agents").join(&agent).exists());
        assert!(!root.join("departments/lab").exists());
        std::fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn delete_removes_agents_and_department_data() {
        let (mut db,root,agent)=fixture();
        delete_in(&mut db,&root,"lab","delete").unwrap();
        let count:i64=db.query_row("SELECT COUNT(*) FROM agents WHERE id=?1",[&agent],|r|r.get(0)).unwrap();
        assert_eq!(count,0);
        assert!(!root.join("agents").join(&agent).exists());
        assert!(delete_in(&mut db,&root,"default","delete").is_err());
        std::fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn conflict_leaves_everything_unchanged() {
        let (mut db,root,_agent)=fixture();
        db.execute("INSERT INTO agents(id,department_id,name,provider) VALUES('b',NULL,'Alice','codex')",[]).unwrap();
        assert!(delete_in(&mut db,&root,"lab","lobby").is_err());
        assert!(root.join("departments/lab").exists());
        assert!(preview_in(&db,"lab").is_ok());
        std::fs::remove_dir_all(root).unwrap();
    }
}
