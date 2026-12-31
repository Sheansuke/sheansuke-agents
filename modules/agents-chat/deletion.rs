//! Permanent deletion of agents (phase E), with a safety copy in the app's trash and a manual restore.
//!
//! What goes: the agent row (settings, instructions, flow position), its private chats with their messages, and its
//! own folder (agents\<id>: own skills with their resources, skill switches, agent.json). The folder is MOVED to
//! %APP%\trash\deleted-agents\<id>-<ms>\agent together with deleted.json (settings and instructions), so nothing is
//! lost silently; "Restore" in Settings brings the agent back to the lobby. What stays: the department's skills and
//! folders, files the agent wrote there, the file activity log, and its messages in the general chats and flow
//! history, which already carry a snapshot of the name (messages.agent_name; flow_steps.agent_name + provider). The UI
//! labels those as "deleted agent" because the id no longer matches any agent. No schema change (still v10).
//!
//! Refused while the agent works: a direct chat turn in progress (registry below), a step in an unfinished flow of
//! its department, or a file approval waiting for the user. The database change and the folder move are one unit: the
//! folder is moved before the commit and moved back if the commit fails; if the move fails nothing is deleted.

use std::{collections::HashMap, io, path::{Path, PathBuf}, sync::Mutex};
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use serde::{Deserialize, Serialize};

fn code(c: &str) -> io::Error { io::Error::other(format!("agentDelete.{c}")) }
fn db_err(e: rusqlite::Error) -> io::Error { io::Error::other(e) }

// ---------------------------------------------------------------------------------------------------------------
// Agents busy in a direct chat turn. The chat registers the agent for the whole turn; a deletion marks the agent while
// it runs so no new turn starts meanwhile.

const DELETING: usize = usize::MAX;
static TURNS: Mutex<Option<HashMap<String, usize>>> = Mutex::new(None);

/// Held by a direct chat turn. None when the agent is being deleted (the chat then refuses the message).
pub(super) struct TurnGuard(String);
impl Drop for TurnGuard {
    fn drop(&mut self) {
        let mut map = TURNS.lock().unwrap_or_else(|e| e.into_inner());
        let map = map.get_or_insert_with(HashMap::new);
        if let Some(n) = map.get_mut(&self.0) { if *n != DELETING { *n -= 1; if *n == 0 { map.remove(&self.0); } } }
    }
}
pub(super) fn enter_turn(agent: &str) -> Option<TurnGuard> {
    let mut map = TURNS.lock().unwrap_or_else(|e| e.into_inner());
    let n = map.get_or_insert_with(HashMap::new).entry(agent.to_owned()).or_insert(0);
    if *n == DELETING { return None; }
    *n += 1;
    Some(TurnGuard(agent.to_owned()))
}
/// Whether the agent is in a direct chat turn now (the coordinator's batches do not change its Skills meanwhile).
pub(super) fn in_turn(agent: &str) -> bool { chatting(agent) }
fn chatting(agent: &str) -> bool { TURNS.lock().unwrap_or_else(|e| e.into_inner()).as_ref().and_then(|m| m.get(agent)).is_some_and(|n| *n > 0) }
/// Marks the agent as being deleted; None if a chat turn runs (or another deletion does).
pub(super) struct DeletingMark(String);
impl Drop for DeletingMark { fn drop(&mut self) { if let Some(m) = TURNS.lock().unwrap_or_else(|e| e.into_inner()).as_mut() { m.remove(&self.0); } } }
pub(super) fn mark_deleting(agent: &str) -> Option<DeletingMark> {
    let mut map = TURNS.lock().unwrap_or_else(|e| e.into_inner());
    let map = map.get_or_insert_with(HashMap::new);
    if map.get(agent).is_some_and(|n| *n > 0) { return None; }
    map.insert(agent.to_owned(), DELETING);
    Some(DeletingMark(agent.to_owned()))
}

// ---------------------------------------------------------------------------------------------------------------
// Preview: what the confirmation shows.

#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub(super) struct DeletePreview {
    pub id: String,
    pub name: String,
    pub provider: String,
    pub department_id: Option<String>,
    pub department_name: Option<String>,
    pub enabled: bool,
    pub has_instructions: bool,
    pub own_skills: usize,
    pub private_chats: usize,
    pub private_messages: usize,
    /// Messages of the agent (or to it) in the department's general chats: they stay, labelled "deleted agent".
    pub shared_messages: usize,
    pub flow_position: Option<i64>,
    /// Why it cannot be deleted now: "chatting", "inFlow" or "approvals"; None when it can.
    pub busy: Option<String>,
    pub folder: String,
    pub trash_folder: String,
}

fn count(db: &Connection, sql: &str, id: &str) -> io::Result<usize> { db.query_row(sql, [id], |r| r.get::<_, i64>(0)).map(|n| n as usize).map_err(db_err) }
fn count_skills(folder: &Path) -> usize {
    std::fs::read_dir(folder.join("skills")).map(|it| it.filter_map(Result::ok).filter(|e| e.file_type().is_ok_and(|t| t.is_dir()) && e.path().join("SKILL.md").is_file()).count()).unwrap_or(0)
}
fn trash_root(root: &Path) -> PathBuf { root.join("trash").join("deleted-agents") }

fn busy_reason(db: &Connection, id: &str, approvals: usize) -> io::Result<Option<String>> {
    if chatting(id) { return Ok(Some("chatting".into())); }
    if super::flow_store::agent_in_unfinished_flow_in(db, id)? { return Ok(Some("inFlow".into())); }
    if approvals > 0 { return Ok(Some("approvals".into())); }
    Ok(None)
}

pub(super) fn preview_in(db: &Connection, root: &Path, id: &str, approvals: usize) -> io::Result<DeletePreview> {
    let agent = super::chat_storage::find_agent(db, id).map_err(|_| code("notFound"))?;
    let department_name: Option<String> = match &agent.department_id { Some(d) => db.query_row("SELECT name FROM departments WHERE id=?1", [d], |r| r.get(0)).optional().map_err(db_err)?, None => None };
    let folder = super::skill_store::agent_folder_in(root, id)?;
    Ok(DeletePreview {
        own_skills: count_skills(&folder),
        private_chats: count(db, "SELECT COUNT(*) FROM conversations WHERE kind='private' AND agent_id=?1", id)?,
        private_messages: count(db, "SELECT COUNT(*) FROM messages m JOIN conversations c ON c.id=m.conversation_id WHERE c.kind='private' AND c.agent_id=?1", id)?,
        shared_messages: count(db, "SELECT COUNT(*) FROM messages m JOIN conversations c ON c.id=m.conversation_id WHERE c.kind='general' AND m.agent_id=?1", id)?,
        busy: busy_reason(db, id, approvals)?,
        folder: folder.to_string_lossy().into_owned(),
        trash_folder: trash_root(root).to_string_lossy().into_owned(),
        has_instructions: !agent.instructions.trim().is_empty(),
        flow_position: if agent.enabled { agent.flow_position } else { None },
        id: agent.id, name: agent.name, provider: agent.provider, department_id: agent.department_id, department_name, enabled: agent.enabled,
    })
}

// ---------------------------------------------------------------------------------------------------------------
// Deletion

/// deleted.json: everything needed to put the agent back (its folder sits next to it in "agent").
#[derive(Serialize, Deserialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub(super) struct DeletedRecord {
    pub format: u32,
    pub id: String,
    pub name: String,
    pub provider: String,
    pub department_id: Option<String>,
    pub department_name: Option<String>,
    pub enabled: bool,
    pub default_model: Option<String>,
    pub default_effort: Option<String>,
    pub instructions: String,
    pub flow_position: Option<i64>,
    /// The agent's guardrails (text, enabled), in order, so restoring the agent brings them back. Older records have none.
    #[serde(default)]
    pub guardrails: Vec<(String, bool)>,
    /// Milliseconds since 1970 (UTC).
    pub deleted_at: u64,
    pub deleted_by: String,
    pub private_chats: usize,
    pub private_messages: usize,
    pub had_folder: bool,
    pub note: String,
}

#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub(super) struct Deleted { pub id: String, pub name: String, pub trash_id: String, pub trash_folder: String }

fn renumber_flow(db: &Connection, department: &str) -> io::Result<()> {
    let ids: Vec<String> = {
        let mut q = db.prepare("SELECT id FROM agents WHERE department_id=?1 AND flow_position IS NOT NULL ORDER BY flow_position, rowid").map_err(db_err)?;
        let rows = q.query_map([department], |r| r.get(0)).map_err(db_err)?;
        rows.collect::<rusqlite::Result<_>>().map_err(db_err)?
    };
    for (i, id) in ids.iter().enumerate() { db.execute("UPDATE agents SET flow_position=?1 WHERE id=?2", params![i as i64 + 1, id]).map_err(db_err)?; }
    Ok(())
}

/// Moves a folder, or puts it back. A failure leaves everything where it was (rename is all or nothing).
fn move_folder(from: &Path, to: &Path) -> io::Result<()> {
    if let Some(parent) = to.parent() { std::fs::create_dir_all(parent)?; }
    std::fs::rename(from, to)
}

/// Test hook: makes the commit fail after the folder moved (checks that the folder comes back).
#[cfg(test)]
static FAIL_COMMIT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub(super) fn delete_in(db: &mut Connection, root: &Path, id: &str, approvals: usize) -> io::Result<Deleted> {
    let _mark = mark_deleting(id).ok_or_else(|| code("chatting"))?;
    // IMMEDIATE: the write lock is taken now, so no flow can start for this agent between the check and the delete.
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate).map_err(db_err)?;
    let agent = super::chat_storage::find_agent(&tx, id).map_err(|_| code("notFound"))?;
    if super::flow_store::agent_in_unfinished_flow_in(&tx, id)? { return Err(code("inFlow")); }
    if approvals > 0 { return Err(code("approvals")); }
    let department_name: Option<String> = match &agent.department_id { Some(d) => tx.query_row("SELECT name FROM departments WHERE id=?1", [d], |r| r.get(0)).optional().map_err(db_err)?, None => None };
    let private_chats = count(&tx, "SELECT COUNT(*) FROM conversations WHERE kind='private' AND agent_id=?1", id)?;
    let private_messages = count(&tx, "SELECT COUNT(*) FROM messages m JOIN conversations c ON c.id=m.conversation_id WHERE c.kind='private' AND c.agent_id=?1", id)?;

    let guardrails: Vec<(String, bool)> = super::guardrail_store::list_in(&tx, super::guardrail_store::Scope::Agent(id))?.into_iter().map(|r| (r.text, r.enabled)).collect();
    super::guardrail_store::delete_owner_in(&tx, super::guardrail_store::Scope::Agent(id))?;
    tx.execute("DELETE FROM messages WHERE conversation_id IN (SELECT id FROM conversations WHERE kind='private' AND agent_id=?1)", [id]).map_err(db_err)?;
    tx.execute("DELETE FROM conversations WHERE kind='private' AND agent_id=?1", [id]).map_err(db_err)?;
    if tx.execute("DELETE FROM agents WHERE id=?1", [id]).map_err(db_err)? != 1 { return Err(code("notFound")); }
    if let Some(department) = &agent.department_id { renumber_flow(&tx, department)?; }

    // The safety copy: folder moved (not copied) to the trash with the record next to it.
    let deleted_at = super::file_access::now_ms();
    let trash_id = format!("{id}-{deleted_at}");
    let trash_dir = trash_root(root).join(&trash_id);
    let folder = super::skill_store::agent_folder_in(root, id)?;
    let had_folder = std::fs::symlink_metadata(&folder).is_ok_and(|m| m.is_dir());
    let record = DeletedRecord {
        format: 1, id: agent.id.clone(), name: agent.name.clone(), provider: agent.provider.clone(), department_id: agent.department_id.clone(), department_name,
        enabled: agent.enabled, default_model: agent.default_model.clone(), default_effort: agent.default_effort.clone(), instructions: agent.instructions.clone(),
        flow_position: agent.flow_position, guardrails, deleted_at, deleted_by: "user".into(), private_chats, private_messages, had_folder,
        note: "Sheansuke Agents: deleted agent. Restore it from Settings > Agents > Deleted agents, or by hand: move the \"agent\" folder back to agents\\<id> and create an agent with these settings.".into(),
    };
    let staged = (|| -> io::Result<()> {
        std::fs::create_dir_all(&trash_dir)?;
        std::fs::write(trash_dir.join("deleted.json"), serde_json::to_string_pretty(&record).map_err(io::Error::other)? + "\n")?;
        if had_folder { move_folder(&folder, &trash_dir.join("agent"))?; }
        Ok(())
    })();
    if let Err(e) = staged {
        // Nothing was deleted: the transaction is dropped (rolled back) and the half-made trash entry removed.
        if had_folder && !folder.exists() && trash_dir.join("agent").exists() { let _ = std::fs::rename(trash_dir.join("agent"), &folder); }
        let _ = std::fs::remove_dir_all(&trash_dir);
        eprintln!("[sheansuke] No se pudo mover la carpeta del agente {} a la papelera: {e}", agent.name);
        return Err(code("trashFailed"));
    }
    #[cfg(test)]
    let commit = if FAIL_COMMIT.load(std::sync::atomic::Ordering::SeqCst) { drop(tx); Err(io::Error::other("test")) } else { tx.commit().map_err(db_err) };
    #[cfg(not(test))]
    let commit = tx.commit().map_err(db_err);
    if let Err(e) = commit {
        if had_folder { let _ = std::fs::rename(trash_dir.join("agent"), &folder); }
        let _ = std::fs::remove_dir_all(&trash_dir);
        eprintln!("[sheansuke] No se pudo eliminar el agente {}: {e}", agent.name);
        return Err(code("failed"));
    }
    log(root, &record, super::file_access::Op::AgentDelete, &trash_id);
    Ok(Deleted { id: agent.id, name: agent.name, trash_id, trash_folder: trash_dir.to_string_lossy().into_owned() })
}

/// One line in the department's file activity (shown in the scene's activity list) and in logs\agents.jsonl.
fn log(root: &Path, record: &DeletedRecord, op: super::file_access::Op, trash_id: &str) {
    let entry = super::file_access::LogEntry {
        id: uuid::Uuid::new_v4().to_string(), time: super::file_access::now_ms(), department_id: record.department_id.clone().unwrap_or_default(),
        agent_id: "user".into(), agent_name: String::new(), op, path: format!("{} ({})", record.name, record.provider), to: None,
        outcome: super::file_access::Outcome::Done, approval: super::file_access::Approval::User, reasons: Vec::new(), bytes: None, trash_id: None, error: None, restorable: false, meta: Default::default(),
    };
    if let Some(department) = &record.department_id { super::file_access::append_log_file(&root.join("logs").join("file-activity").join(format!("{department}.jsonl")), &entry); }
    let line = serde_json::json!({"time": entry.time, "action": if op == super::file_access::Op::AgentDelete { "deleted" } else { "restored" }, "by": "user", "agentId": record.id, "name": record.name, "provider": record.provider, "departmentId": record.department_id, "departmentName": record.department_name, "trashId": trash_id});
    super::file_access::append_log_line(&root.join("logs").join("agents.jsonl"), &line.to_string());
}

// ---------------------------------------------------------------------------------------------------------------
// The trash of deleted agents: list and restore.

#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub(super) struct TrashedAgent {
    pub trash_id: String,
    pub id: String,
    pub name: String,
    pub provider: String,
    pub department_id: Option<String>,
    pub department_name: Option<String>,
    pub deleted_at: u64,
    pub has_instructions: bool,
    pub own_skills: usize,
    pub bytes: u64,
}
#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub(super) struct DeletedAgents { pub folder: String, pub total_bytes: u64, pub items: Vec<TrashedAgent> }

fn size_of(path: &Path) -> u64 {
    let Ok(meta) = std::fs::symlink_metadata(path) else { return 0 };
    if !meta.is_dir() { return meta.len(); }
    std::fs::read_dir(path).map(|it| it.filter_map(Result::ok).map(|e| size_of(&e.path())).sum()).unwrap_or(0)
}
fn valid_trash_id(id: &str) -> bool { !id.is_empty() && id.len() <= 100 && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') }
fn read_record(dir: &Path) -> Option<DeletedRecord> { std::fs::read(dir.join("deleted.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()) }

pub(super) fn list_in(root: &Path) -> DeletedAgents {
    let folder = trash_root(root);
    let mut items: Vec<TrashedAgent> = std::fs::read_dir(&folder).map(|it| it.filter_map(Result::ok).filter_map(|e| {
        let name = e.file_name().to_string_lossy().into_owned();
        if !valid_trash_id(&name) || !e.file_type().ok()?.is_dir() { return None; }
        let record = read_record(&e.path())?;
        Some(TrashedAgent { own_skills: count_skills(&e.path().join("agent")), bytes: size_of(&e.path()), trash_id: name, id: record.id, name: record.name, provider: record.provider, department_id: record.department_id, department_name: record.department_name, deleted_at: record.deleted_at, has_instructions: !record.instructions.trim().is_empty() })
    }).collect()).unwrap_or_default();
    items.sort_by(|a, b| b.deleted_at.cmp(&a.deleted_at));
    DeletedAgents { total_bytes: size_of(&folder), folder: folder.to_string_lossy().into_owned(), items }
}

/// A free name in the lobby: the original one, otherwise name_2, name_3… ("name 2" when the name has spaces; agent names are at most 24 characters).
fn free_lobby_name(db: &Connection, name: &str) -> io::Result<String> {
    for n in 1..1000 {
        let candidate = if n == 1 { name.to_owned() } else { let suffix = if name.contains(' ') { format!(" {n}") } else { format!("_{n}") }; format!("{}{suffix}", name.chars().take(24 - suffix.len()).collect::<String>().trim_end()) };
        if !super::chat_storage::name_taken(db, None, &candidate)? { return Ok(candidate); }
    }
    Err(code("nameTaken"))
}

/// Puts a deleted agent back, in the lobby (its department may be gone or have reused the name), with its settings,
/// instructions, skills and folder. Its private chats are not brought back (they were deleted). The trash entry is
/// removed afterwards.
pub(super) fn restore_in(db: &mut Connection, root: &Path, trash_id: &str) -> io::Result<super::chat_storage::DepartmentAgent> {
    if !valid_trash_id(trash_id) { return Err(code("trashNotFound")); }
    let dir = trash_root(root).join(trash_id);
    let record = read_record(&dir).ok_or_else(|| code("trashNotFound"))?;
    let folder = super::skill_store::agent_folder_in(root, &record.id)?;
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate).map_err(db_err)?;
    let exists: bool = tx.query_row("SELECT EXISTS(SELECT 1 FROM agents WHERE id=?1)", [&record.id], |r| r.get(0)).map_err(db_err)?;
    if exists || std::fs::symlink_metadata(&folder).is_ok() { return Err(code("alreadyExists")); }
    let name = free_lobby_name(&tx, &record.name)?;
    tx.execute("INSERT INTO agents(id,department_id,name,provider,enabled,default_model,default_effort,instructions) VALUES(?1,NULL,?2,?3,1,?4,?5,?6)",
        params![record.id, name, record.provider, record.default_model, record.default_effort, record.instructions]).map_err(|_| code("invalidRecord"))?;
    super::guardrail_store::restore_agent_in(&tx, &record.id, &record.guardrails)?;
    let moved = dir.join("agent").is_dir();
    if moved && move_folder(&dir.join("agent"), &folder).is_err() { return Err(code("trashFailed")); }
    if let Err(e) = tx.commit() {
        if moved { let _ = std::fs::rename(&folder, dir.join("agent")); }
        eprintln!("[sheansuke] No se pudo restaurar el agente {}: {e}", record.name);
        return Err(code("failed"));
    }
    if let Err(e) = std::fs::remove_dir_all(&dir) { eprintln!("[sheansuke] El agente {} se restauró, pero su entrada de la papelera no se pudo borrar: {e}", record.name); }
    log(root, &record, super::file_access::Op::AgentRestore, trash_id);
    super::chat_storage::find_agent(db, &record.id)
}

// ---------------------------------------------------------------------------------------------------------------
// Entry points used by the HTTP API and the desktop commands.

fn approvals_for(agent: &super::chat_storage::DepartmentAgent) -> usize {
    agent.department_id.as_deref().map(|d| super::file_gate::pending(d).iter().filter(|p| p.agent_id == agent.id).count()).unwrap_or(0)
}
pub(super) fn preview(id: &str) -> io::Result<DeletePreview> {
    let db = super::chat_storage::open_db()?;
    let agent = super::chat_storage::find_agent(&db, id).map_err(|_| code("notFound"))?;
    preview_in(&db, &super::chat_storage::app_root()?, id, approvals_for(&agent))
}
pub(super) fn delete(id: &str) -> io::Result<Deleted> {
    let mut db = super::chat_storage::open_db()?;
    let agent = super::chat_storage::find_agent(&db, id).map_err(|_| code("notFound"))?;
    let root = super::chat_storage::app_root()?;
    let done = delete_in(&mut db, &root, id, approvals_for(&agent))?;
    super::chat_storage::refresh_folder_labels_in(&db, &root);
    Ok(done)
}
pub(super) fn list() -> io::Result<DeletedAgents> { Ok(list_in(&super::chat_storage::app_root()?)) }
pub(super) fn restore(trash_id: &str) -> io::Result<super::chat_storage::DepartmentAgent> {
    let mut db = super::chat_storage::open_db()?;
    let root = super::chat_storage::app_root()?;
    let agent = restore_in(&mut db, &root, trash_id)?;
    super::chat_storage::refresh_folder_labels_in(&db, &root);
    Ok(agent)
}
pub(super) fn open_trash() -> io::Result<()> {
    let folder = trash_root(&super::chat_storage::app_root()?);
    std::fs::create_dir_all(&folder)?;
    super::chat_storage::reveal_in_explorer(&folder, false)
}

#[cfg(test)]
mod tests {
    use super::*;

    // The busy registry and the commit hook are global: these tests run one at a time.
    static SERIAL: Mutex<()> = Mutex::new(());
    struct Fx { base: PathBuf, db: Connection, _serial: std::sync::MutexGuard<'static, ()> }
    impl Drop for Fx { fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.base); } }
    fn fx() -> Fx {
        let serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        let base = std::env::temp_dir().join(format!("sheansuke-del-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&base).unwrap();
        let mut db = Connection::open_in_memory().unwrap();
        db.execute_batch("PRAGMA foreign_keys=ON;").unwrap();
        super::super::chat_storage::prepare(&mut db).unwrap();
        db.execute_batch("INSERT INTO departments(id,name) VALUES('d1','Dept uno');
            INSERT INTO agents(id,department_id,name,provider,instructions,flow_position) VALUES('a','d1','ana','claude','Sé breve.',1),('b','d1','beto','codex','',2),('c','d1','caro','codex','',3),('h','d1','jean','codex','',NULL);
            UPDATE agents SET enabled=0 WHERE id='h';
            INSERT INTO conversations(id,department_id,kind,agent_id,title) VALUES('g','d1','general',NULL,'General'),('pa','d1','private','a','Principal'),('pb','d1','private','b','Principal');
            INSERT INTO messages(id,conversation_id,role,agent_id,agent_name,body,mode) VALUES('m1','g','user','a','ana','hola','simulated'),('m2','g','assistant','a','ana','hola!','simulated'),('m3','pa','user','a','ana','secreto','simulated'),('m4','pa','assistant','a','ana','ok','simulated'),('m5','pb','user','b','beto','x','simulated');").unwrap();
        let skill = base.join("agents").join("a").join("skills").join("review");
        std::fs::create_dir_all(skill.join("scripts")).unwrap();
        std::fs::write(skill.join("SKILL.md"), "---\nname: review\ndescription: d\n---\nbody").unwrap();
        std::fs::write(skill.join("scripts").join("x.py"), "print(1)").unwrap();
        Fx { base, db, _serial: serial }
    }
    fn one(db: &Connection, sql: &str) -> i64 { db.query_row(sql, [], |r| r.get(0)).unwrap() }
    fn err(r: io::Result<Deleted>) -> String { r.unwrap_err().to_string() }

    #[test]
    fn preview_lists_what_is_lost_and_kept() {
        let f = fx();
        let p = preview_in(&f.db, &f.base, "a", 0).unwrap();
        assert_eq!((p.name.as_str(), p.own_skills, p.private_chats, p.private_messages, p.shared_messages, p.flow_position, p.busy.as_deref(), p.has_instructions), ("ana", 1, 1, 2, 2, Some(1), None, true));
        assert_eq!(p.department_name.as_deref(), Some("Dept uno"));
        assert_eq!(preview_in(&f.db, &f.base, "a", 1).unwrap().busy.as_deref(), Some("approvals"));
        assert_eq!(preview_in(&f.db, &f.base, "zz", 0).unwrap_err().to_string(), "agentDelete.notFound");
    }

    #[test]
    fn deleting_removes_row_private_chat_and_moves_folder_to_trash_keeping_shared_messages() {
        let mut f = fx();
        let done = delete_in(&mut f.db, &f.base.clone(), "a", 0).unwrap();
        assert_eq!(one(&f.db, "SELECT COUNT(*) FROM agents WHERE id='a'"), 0);
        assert_eq!(one(&f.db, "SELECT COUNT(*) FROM conversations WHERE agent_id='a'"), 0, "private chat deleted");
        assert_eq!(one(&f.db, "SELECT COUNT(*) FROM messages WHERE conversation_id='pa'"), 0, "private messages deleted");
        assert_eq!(one(&f.db, "SELECT COUNT(*) FROM messages WHERE conversation_id='g' AND agent_id='a' AND agent_name='ana'"), 2, "general chat keeps the messages with the name snapshot");
        assert_eq!(one(&f.db, "SELECT COUNT(*) FROM messages WHERE conversation_id='pb'"), 1, "other agents untouched");
        // Flow renumbered: beto 1, caro 2.
        assert_eq!(one(&f.db, "SELECT flow_position FROM agents WHERE id='b'"), 1);
        assert_eq!(one(&f.db, "SELECT flow_position FROM agents WHERE id='c'"), 2);
        // Folder in the trash with its resources and the record.
        assert!(!f.base.join("agents").join("a").exists());
        let trash = f.base.join("trash").join("deleted-agents").join(&done.trash_id);
        assert!(trash.join("agent").join("skills").join("review").join("scripts").join("x.py").is_file());
        let record: DeletedRecord = serde_json::from_slice(&std::fs::read(trash.join("deleted.json")).unwrap()).unwrap();
        assert_eq!((record.name.as_str(), record.instructions.as_str(), record.private_messages, record.flow_position), ("ana", "Sé breve.", 2, Some(1)));
        // Logged.
        let log = std::fs::read_to_string(f.base.join("logs").join("file-activity").join("d1.jsonl")).unwrap();
        assert!(log.contains("\"op\":\"agentDelete\"") && log.contains("ana (claude)"));
        assert!(std::fs::read_to_string(f.base.join("logs").join("agents.jsonl")).unwrap().contains("\"deleted\""));
        // Listed in the trash with its size.
        let list = list_in(&f.base);
        assert_eq!(list.items.len(), 1);
        assert!(list.items[0].bytes > 0 && list.total_bytes >= list.items[0].bytes && list.items[0].own_skills == 1);
    }

    #[test]
    fn the_name_is_free_again_and_duplicating_a_deleted_agent_fails() {
        let mut f = fx();
        delete_in(&mut f.db, &f.base.clone(), "a", 0).unwrap();
        f.db.execute("INSERT INTO agents(id,department_id,name,provider) VALUES('a2','d1','ANA','codex')", []).unwrap();
        assert!(super::super::chat_storage::find_agent(&f.db, "a").is_err(), "a copy has nothing to start from");
    }

    #[test]
    fn hidden_agents_can_be_deleted_too() {
        let mut f = fx();
        delete_in(&mut f.db, &f.base.clone(), "h", 0).unwrap();
        assert_eq!(one(&f.db, "SELECT COUNT(*) FROM agents WHERE id='h'"), 0);
        // jean had no folder: the trash still has the record.
        assert_eq!(list_in(&f.base).items[0].name, "jean");
    }

    #[test]
    fn busy_agents_are_refused_and_nothing_changes() {
        let mut f = fx();
        f.db.execute_batch("INSERT INTO flows(id,department_id,conversation_id,mode,language,request,status) VALUES('f1','d1','g','simulated','es','x','failed');
            INSERT INTO flow_steps(flow_id,position,agent_id,agent_name,provider,status) VALUES('f1',1,'b','beto','codex','failed');").unwrap();
        assert_eq!(err(delete_in(&mut f.db, &f.base.clone(), "b", 0)), "agentDelete.inFlow");
        assert_eq!(preview_in(&f.db, &f.base, "b", 0).unwrap().busy.as_deref(), Some("inFlow"));
        assert_eq!(err(delete_in(&mut f.db, &f.base.clone(), "a", 2)), "agentDelete.approvals");
        {
            let _turn = enter_turn("c").unwrap();
            assert_eq!(err(delete_in(&mut f.db, &f.base.clone(), "c", 0)), "agentDelete.chatting");
            assert_eq!(preview_in(&f.db, &f.base, "c", 0).unwrap().busy.as_deref(), Some("chatting"));
        }
        assert_eq!(one(&f.db, "SELECT COUNT(*) FROM agents"), 4, "nothing deleted");
        assert!(f.base.join("agents").join("a").join("skills").is_dir());
        // Once the turn ended the agent can go; a finished flow does not block (its history keeps the step).
        f.db.execute("UPDATE flows SET status='done'", []).unwrap();
        delete_in(&mut f.db, &f.base.clone(), "b", 0).unwrap();
        delete_in(&mut f.db, &f.base.clone(), "c", 0).unwrap();
        assert_eq!(one(&f.db, "SELECT COUNT(*) FROM flow_steps WHERE agent_id='b' AND agent_name='beto' AND provider='codex'"), 1, "flow history kept");
    }

    #[test]
    fn a_turn_cannot_start_while_the_agent_is_being_deleted() {
        let _f = fx();
        let mark = mark_deleting("x").unwrap();
        assert!(enter_turn("x").is_none());
        drop(mark);
        assert!(enter_turn("x").is_some());
    }

    #[test]
    fn if_the_folder_cannot_move_nothing_is_deleted() {
        let mut f = fx();
        // The trash folder is a file: creating the entry fails.
        std::fs::create_dir_all(f.base.join("trash")).unwrap();
        std::fs::write(f.base.join("trash").join("deleted-agents"), "not a folder").unwrap();
        assert_eq!(err(delete_in(&mut f.db, &f.base.clone(), "a", 0)), "agentDelete.trashFailed");
        assert_eq!(one(&f.db, "SELECT COUNT(*) FROM agents WHERE id='a'"), 1);
        assert_eq!(one(&f.db, "SELECT COUNT(*) FROM messages WHERE conversation_id='pa'"), 2);
        assert_eq!(one(&f.db, "SELECT flow_position FROM agents WHERE id='b'"), 2);
        assert!(f.base.join("agents").join("a").join("skills").join("review").join("SKILL.md").is_file());
    }

    #[test]
    fn if_the_commit_fails_the_folder_comes_back() {
        let mut f = fx();
        FAIL_COMMIT.store(true, std::sync::atomic::Ordering::SeqCst);
        let r = delete_in(&mut f.db, &f.base.clone(), "a", 0);
        FAIL_COMMIT.store(false, std::sync::atomic::Ordering::SeqCst);
        assert_eq!(err(r), "agentDelete.failed");
        assert_eq!(one(&f.db, "SELECT COUNT(*) FROM agents WHERE id='a'"), 1);
        assert!(f.base.join("agents").join("a").join("skills").join("review").join("SKILL.md").is_file());
        assert!(list_in(&f.base).items.is_empty(), "no trash entry left behind");
    }

    #[test]
    fn restore_brings_the_agent_back_to_the_lobby_with_its_folder() {
        let mut f = fx();
        let done = delete_in(&mut f.db, &f.base.clone(), "a", 0).unwrap();
        let agent = restore_in(&mut f.db, &f.base.clone(), &done.trash_id).unwrap();
        assert_eq!((agent.name.as_str(), agent.department_id.as_deref(), agent.instructions.as_str(), agent.flow_position), ("ana", None, "Sé breve.", None));
        assert!(f.base.join("agents").join("a").join("skills").join("review").join("scripts").join("x.py").is_file());
        assert!(list_in(&f.base).items.is_empty());
        assert_eq!(one(&f.db, "SELECT COUNT(*) FROM messages WHERE conversation_id='g' AND agent_id='a'"), 2, "general chat messages belong to it again");
        assert!(restore_in(&mut f.db, &f.base.clone(), &done.trash_id).is_err(), "only once");
        assert_eq!(restore_in(&mut f.db, &f.base.clone(), "../x").unwrap_err().to_string(), "agentDelete.trashNotFound");
    }

    #[test]
    fn deleting_an_agent_removes_its_guardrails_and_restoring_it_brings_them_back() {
        use super::super::guardrail_store::{set_in, list_in, RuleInput, Scope};
        let mut f = fx();
        set_in(&mut f.db, Scope::Agent("a"), &[RuleInput { text: "always use typescript".into(), enabled: true }, RuleInput { text: "off".into(), enabled: false }]).unwrap();
        set_in(&mut f.db, Scope::Agent("b"), &[RuleInput { text: "beto's".into(), enabled: true }]).unwrap();
        let done = delete_in(&mut f.db, &f.base.clone(), "a", 0).unwrap();
        assert!(list_in(&f.db, Scope::Agent("a")).unwrap().is_empty(), "no orphan rows");
        assert_eq!(list_in(&f.db, Scope::Agent("b")).unwrap().len(), 1, "other agents keep theirs");
        let agent = restore_in(&mut f.db, &f.base.clone(), &done.trash_id).unwrap();
        assert_eq!(list_in(&f.db, Scope::Agent(&agent.id)).unwrap().iter().map(|r| (r.text.as_str(), r.enabled)).collect::<Vec<_>>(), [("always use typescript", true), ("off", false)]);
    }

    #[test]
    fn restore_picks_a_free_name_in_the_lobby() {
        let mut f = fx();
        f.db.execute("UPDATE agents SET department_id=NULL WHERE id='a'", []).unwrap();
        let done = delete_in(&mut f.db, &f.base.clone(), "a", 0).unwrap();
        f.db.execute("INSERT INTO agents(id,department_id,name,provider) VALUES('n','d1','x','codex'),('l',NULL,'ana','codex')", []).unwrap();
        assert_eq!(restore_in(&mut f.db, &f.base.clone(), &done.trash_id).unwrap().name, "ana_2");
    }
}
