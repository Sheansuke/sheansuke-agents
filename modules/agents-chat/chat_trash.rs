//! Chat trash: deleting a conversation moves it to the trash, and "Deleted chats" in Settings brings it back.
//!
//! A deleted chat is NOT copied or removed: `conversations.deleted_at` marks it (see `chat_storage::prepare`) and every
//! query that shows or uses chats skips marked ones. So its messages (with their `steer` marks, models and timing), its
//! rowid order and its flow and plan links stay exactly as they were, and restoring is clearing the mark. Nothing is
//! purged automatically; chats stay in the trash until restored (or until their agent is deleted for good, which
//! removes that agent's private chats, trashed or not: see deletion.rs).
//!
//! Refused while the chat is in use: a direct turn of an agent in it is running, its department is planning in it, a
//! flow started from it is unfinished (running, failed or interrupted), or - for a private chat - its agent has a file
//! approval waiting. The UI also refuses while a message of that chat is queued (that queue lives in the UI only).
//!
//! History limits are untouched: the context sent to an agent is cut when it is built (backend.rs), never in storage,
//! so a restored chat gives the same context as before. The file activity log has no reference to chats or turns (only
//! department, agent and path), so its old entries keep working; the deletion and the restore each add one line to it
//! and to logs\chats.jsonl. Codex sessions of the chat (memory only) are dropped on delete, so a restored chat that
//! used Codex starts a fresh session (the history is replayed); Claude replays the history every turn anyway.

use std::{io, path::Path};
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use serde::Serialize;

fn code(c: &str) -> io::Error { io::Error::other(format!("chatDelete.{c}")) }
fn db_err(e: rusqlite::Error) -> io::Error { io::Error::other(e) }

#[derive(Serialize, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub(super) struct Deleted { pub id: String, pub title: String, pub department_id: String, pub deleted_at: u64 }

#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub(super) struct TrashedChat {
    pub id: String,
    pub title: String,
    /// "general" or "private".
    pub kind: String,
    pub agent_id: Option<String>,
    pub agent_name: Option<String>,
    pub department_id: String,
    pub department_name: String,
    pub messages: usize,
    /// Milliseconds since 1970 (UTC).
    pub deleted_at: u64,
    /// A private chat whose agent is not in the chat's department now (in the lobby, say): it comes back, but is not shown until the agent returns.
    pub agent_away: bool,
}
#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub(super) struct DeletedChats { pub items: Vec<TrashedChat> }

#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub(super) struct Restored {
    pub id: String,
    pub title: String,
    pub department_id: String,
    pub agent_away: bool,
    /// The chat held live Codex messages: its Codex session does not come back, the next message starts a fresh one with the history.
    pub fresh_session: bool,
}

struct Row { department: String, kind: String, agent: Option<String>, title: String }
fn row(db: &Connection, id: &str, deleted: bool) -> io::Result<Row> {
    db.query_row("SELECT department_id, kind, agent_id, title FROM conversations WHERE id=?1 AND (deleted_at IS NOT NULL)=?2", params![id, deleted], |r| Ok(Row { department: r.get(0)?, kind: r.get(1)?, agent: r.get(2)?, title: r.get(3)? }))
        .optional().map_err(db_err)?.ok_or_else(|| code("notFound"))
}

/// Why this chat cannot be deleted now: "turn", "planning", "flow" or "approvals".
fn busy(db: &Connection, id: &str, row: &Row, approvals: usize) -> io::Result<Option<&'static str>> {
    if super::chat_steering::conversation_busy(id) { return Ok(Some("turn")); }
    if row.kind == "general" {
        if super::coordinator::planning_busy(&row.department) { return Ok(Some("planning")); }
        let flow: bool = db.query_row(&format!("SELECT EXISTS(SELECT 1 FROM flows WHERE conversation_id=?1 AND status IN {})", super::flow_store::UNFINISHED), [id], |r| r.get(0)).map_err(db_err)?;
        if flow { return Ok(Some("flow")); }
    } else if approvals > 0 { return Ok(Some("approvals")); }
    Ok(None)
}

pub(super) fn delete_in(db: &mut Connection, id: &str, approvals: usize) -> io::Result<Deleted> {
    // IMMEDIATE: the write lock is taken now, so no flow starts in this chat between the check and the mark.
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate).map_err(db_err)?;
    let found = row(&tx, id, false)?;
    if let Some(reason) = busy(&tx, id, &found, approvals)? { return Err(code(reason)); }
    let deleted_at = super::file_access::now_ms();
    if tx.execute("UPDATE conversations SET deleted_at=?2 WHERE id=?1 AND deleted_at IS NULL", params![id, deleted_at as i64]).map_err(db_err)? != 1 { return Err(code("notFound")); }
    tx.commit().map_err(db_err)?;
    Ok(Deleted { id: id.to_owned(), title: found.title, department_id: found.department, deleted_at })
}

pub(super) fn list_in(db: &Connection) -> io::Result<DeletedChats> {
    let mut q = db.prepare("SELECT c.id, c.title, c.kind, c.agent_id, a.name, c.department_id, COALESCE(d.name, c.department_id), (SELECT COUNT(*) FROM messages m WHERE m.conversation_id=c.id), c.deleted_at,
            c.kind='private' AND COALESCE(a.department_id <> c.department_id OR a.department_id IS NULL, 1)
        FROM conversations c LEFT JOIN agents a ON a.id=c.agent_id LEFT JOIN departments d ON d.id=c.department_id WHERE c.deleted_at IS NOT NULL ORDER BY c.deleted_at DESC, c.rowid DESC").map_err(db_err)?;
    let rows = q.query_map([], |r| Ok(TrashedChat { id: r.get(0)?, title: r.get(1)?, kind: r.get(2)?, agent_id: r.get(3)?, agent_name: r.get(4)?, department_id: r.get(5)?, department_name: r.get(6)?, messages: r.get::<_, i64>(7)? as usize, deleted_at: r.get::<_, i64>(8)? as u64, agent_away: r.get(9)? })).map_err(db_err)?;
    Ok(DeletedChats { items: rows.collect::<rusqlite::Result<_>>().map_err(db_err)? })
}

pub(super) fn restore_in(db: &mut Connection, id: &str) -> io::Result<Restored> {
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate).map_err(db_err)?;
    let found = row(&tx, id, true)?;
    let agent_away = match (&found.kind[..], &found.agent) {
        ("private", Some(agent)) => {
            let department: Option<Option<String>> = tx.query_row("SELECT department_id FROM agents WHERE id=?1", [agent], |r| r.get(0)).optional().map_err(db_err)?;
            match department { None => return Err(code("agentGone")), Some(d) => d.as_deref() != Some(found.department.as_str()) }
        }
        _ => false,
    };
    let fresh_session: bool = tx.query_row("SELECT EXISTS(SELECT 1 FROM messages m JOIN agents a ON a.id=m.agent_id WHERE m.conversation_id=?1 AND m.mode='live' AND a.provider='codex')", [id], |r| r.get(0)).map_err(db_err)?;
    if tx.execute("UPDATE conversations SET deleted_at=NULL WHERE id=?1 AND deleted_at IS NOT NULL", [id]).map_err(db_err)? != 1 { return Err(code("notFound")); }
    tx.commit().map_err(db_err)?;
    Ok(Restored { id: id.to_owned(), title: found.title, department_id: found.department, agent_away, fresh_session })
}

// ---------------------------------------------------------------------------------------------------------------
// Entry points used by the HTTP API and the desktop commands.

fn approvals_for(db: &Connection, id: &str) -> usize {
    let Ok(Row { department, kind, agent: Some(agent), .. }) = row(db, id, false) else { return 0 };
    if kind != "private" { return 0; }
    super::file_gate::pending(&department).iter().filter(|p| p.agent_id == agent).count()
}

/// One line in the department's file activity (the scene's activity list) and in logs\chats.jsonl. Titles are the user's own words; no message text is logged.
fn log(root: &Path, department: &str, id: &str, title: &str, op: super::file_access::Op) {
    let entry = super::file_access::LogEntry {
        id: uuid::Uuid::new_v4().to_string(), time: super::file_access::now_ms(), department_id: department.to_owned(),
        agent_id: "user".into(), agent_name: String::new(), op, path: title.to_owned(), to: None,
        outcome: super::file_access::Outcome::Done, approval: super::file_access::Approval::User, reasons: Vec::new(), bytes: None, trash_id: None, error: None, restorable: false, meta: Default::default(),
    };
    super::file_access::append_log_file(&root.join("logs").join("file-activity").join(format!("{department}.jsonl")), &entry);
    let line = serde_json::json!({"time": entry.time, "action": if op == super::file_access::Op::ChatDelete { "deleted" } else { "restored" }, "by": "user", "conversationId": id, "title": title, "departmentId": department});
    super::file_access::append_log_line(&root.join("logs").join("chats.jsonl"), &line.to_string());
}

pub(super) fn delete(id: &str) -> io::Result<Deleted> {
    let mut db = super::chat_storage::open_db()?;
    let approvals = approvals_for(&db, id);
    let done = delete_in(&mut db, id, approvals)?;
    super::codex_sessions::discard_conversation(id);
    super::agy_acp::discard_conversation(id);
    super::codex_server::drop_conversation(id);
    if let Ok(root) = super::chat_storage::app_root() { log(&root, &done.department_id, id, &done.title, super::file_access::Op::ChatDelete); }
    Ok(done)
}
pub(super) fn list() -> io::Result<DeletedChats> { list_in(&super::chat_storage::open_db()?) }
pub(super) fn restore(id: &str) -> io::Result<Restored> {
    let mut db = super::chat_storage::open_db()?;
    let done = restore_in(&mut db, id)?;
    if let Ok(root) = super::chat_storage::app_root() { log(&root, &done.department_id, id, &done.title, super::file_access::Op::ChatRestore); }
    Ok(done)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn db() -> Connection {
        let mut db = Connection::open_in_memory().unwrap();
        db.execute_batch("PRAGMA foreign_keys=ON;").unwrap();
        super::super::chat_storage::prepare(&mut db).unwrap();
        db.execute_batch("INSERT INTO departments(id,name) VALUES('d1','Uno'),('d2','Dos');
            INSERT INTO agents(id,department_id,name,provider,flow_position) VALUES('a','d1','ana','claude',1),('b','d1','beto','codex',2);
            INSERT INTO conversations(id,department_id,kind,agent_id,title) VALUES('g','d1','general',NULL,'General'),('g2','d1','general',NULL,'Otro'),('pa','d1','private','a','Principal'),('pb','d1','private','b','Principal'),('x','d2','general',NULL,'General');
            INSERT INTO messages(id,conversation_id,role,agent_id,agent_name,body,mode,steer) VALUES('m1','pa','user','a','ana','hola','simulated',0),('m2','pa','assistant','a','ana','buenas','simulated',0),('m3','pa','user','a','ana','y además','simulated',1),('m4','g','user','b','beto','live','live',0);").unwrap();
        db
    }
    fn alive(db: &mut Connection) -> Vec<String> { super::super::chat_storage::list_conversations_in(db).unwrap().into_iter().map(|c| c.id).collect() }
    fn n(db: &Connection, sql: &str) -> i64 { db.query_row(sql, [], |r| r.get(0)).unwrap() }
    fn err<T>(r: io::Result<T>) -> String { r.err().expect("an error").to_string() }

    #[test]
    fn a_deleted_chat_leaves_every_list_and_comes_back_with_its_messages_in_order() {
        let mut db = db();
        let before: Vec<(String, String, i64)> = db.prepare("SELECT conversation_id, body, steer FROM messages ORDER BY rowid").unwrap().query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).unwrap().map(Result::unwrap).collect();
        let done = delete_in(&mut db, "pa", 0).unwrap();
        assert_eq!((done.id.as_str(), done.title.as_str(), done.department_id.as_str()), ("pa", "Principal", "d1"));
        assert!(done.deleted_at > 0);
        // Hidden from the chat list and from renaming...
        assert!(!alive(&mut db).contains(&"pa".to_owned()));
        assert_eq!(super::super::chat_storage::rename_conversation_in(&db, "pa", "Nuevo").unwrap_err().to_string(), "conversation.notFound", "a trashed chat cannot be renamed");
        // ...but nothing was removed: messages, steer marks and order are intact.
        assert_eq!(n(&db, "SELECT COUNT(*) FROM messages WHERE conversation_id='pa'"), 3);
        let listed = list_in(&db).unwrap();
        assert_eq!(listed.items.len(), 1);
        let item = &listed.items[0];
        assert_eq!((item.id.as_str(), item.kind.as_str(), item.agent_name.as_deref(), item.department_name.as_str(), item.messages, item.agent_away), ("pa", "private", Some("ana"), "Uno", 3, false));
        let restored = restore_in(&mut db, "pa").unwrap();
        assert_eq!((restored.id.as_str(), restored.agent_away, restored.fresh_session), ("pa", false, false), "a Claude chat has no session to lose");
        let after: Vec<(String, String, i64)> = db.prepare("SELECT conversation_id, body, steer FROM messages ORDER BY rowid").unwrap().query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).unwrap().map(Result::unwrap).collect();
        assert_eq!(before, after, "messages, steering marks and order are exactly as they were");
        assert!(list_in(&db).unwrap().items.is_empty());
        assert_eq!(err(restore_in(&mut db, "pa")), "chatDelete.notFound", "restoring twice");
        assert_eq!(err(delete_in(&mut db, "nope", 0)), "chatDelete.notFound");
    }

    #[test]
    fn the_chat_is_hidden_from_lists_history_and_writes_while_trashed() {
        let mut db = db();
        db.execute("INSERT OR REPLACE INTO app_state(key,value) VALUES('active_department','d1')", []).unwrap();
        delete_in(&mut db, "g2", 0).unwrap();
        let ids = alive(&mut db);
        assert!(ids.contains(&"g".to_owned()) && !ids.contains(&"g2".to_owned()), "{ids:?}");
        delete_in(&mut db, "pa", 0).unwrap();
        let ids = alive(&mut db);
        assert!(!ids.contains(&"pa".to_owned()), "{ids:?}");
        // The agent still has a private chat: a fresh default one appears (it never stays without a chat).
        assert_eq!(n(&db, "SELECT COUNT(*) FROM conversations WHERE kind='private' AND agent_id='a' AND deleted_at IS NULL"), 1);
        assert_eq!(n(&db, "SELECT COUNT(*) FROM conversations WHERE kind='private' AND agent_id='a'"), 2, "the trashed one is kept next to it");
        // Restoring the old chat leaves both.
        restore_in(&mut db, "pa").unwrap();
        assert_eq!(n(&db, "SELECT COUNT(*) FROM conversations WHERE kind='private' AND agent_id='a' AND deleted_at IS NULL"), 2);
    }

    #[test]
    fn deleting_the_only_general_chat_gives_the_department_a_fresh_one() {
        let mut db = db();
        delete_in(&mut db, "x", 0).unwrap();
        db.execute("INSERT OR REPLACE INTO app_state(key,value) VALUES('active_department','d2')", []).unwrap();
        let ids = alive(&mut db);
        assert_eq!(ids.len(), 1, "{ids:?}");
        assert_ne!(ids[0], "x");
    }

    #[test]
    fn running_work_blocks_the_deletion_and_a_failed_attempt_changes_nothing() {
        let mut db = db();
        // Pending approval of the chat's agent.
        assert_eq!(err(delete_in(&mut db, "pa", 1)), "chatDelete.approvals");
        // Approvals of another agent do not block a general chat.
        assert!(delete_in(&mut db, "g2", 1).is_ok());
        // A running direct turn in the chat.
        let handle = super::super::chat_steering::begin(Some("pb"), "b", false).unwrap();
        assert_eq!(err(delete_in(&mut db, "pb", 0)), "chatDelete.turn");
        drop(handle);
        assert!(delete_in(&mut db, "pb", 0).is_ok(), "free again when the turn ends");
        // An unfinished flow started from the general chat (running, failed or interrupted), not a finished one.
        db.execute_batch("INSERT INTO flows(id,department_id,conversation_id,mode,language,request,refs,status) VALUES('f1','d1','g','simulated','es','haz algo','[]','failed');").unwrap();
        assert_eq!(err(delete_in(&mut db, "g", 0)), "chatDelete.flow");
        db.execute("UPDATE flows SET status='done' WHERE id='f1'", []).unwrap();
        assert!(delete_in(&mut db, "g", 0).is_ok());
        assert_eq!(n(&db, "SELECT COUNT(*) FROM conversations WHERE deleted_at IS NOT NULL"), 3, "only the allowed ones were marked");
    }

    #[test]
    fn nothing_new_can_start_in_a_trashed_chat() {
        let mut db = db();
        delete_in(&mut db, "pa", 0).unwrap();
        // The chat's own checks (flows and plans need a live general chat; messages need a live chat).
        fn general(db: &Connection, c: &str) -> bool { db.query_row("SELECT EXISTS(SELECT 1 FROM conversations WHERE id=?1 AND department_id='d1' AND kind='general' AND deleted_at IS NULL)", [c], |r| r.get(0)).unwrap() }
        assert!(general(&db, "g"));
        delete_in(&mut db, "g2", 0).unwrap();
        assert!(!general(&db, "g2"));
        let valid: bool = db.query_row("SELECT EXISTS(SELECT 1 FROM conversations c JOIN agents a ON a.id='a' AND a.department_id=c.department_id AND a.enabled=1 WHERE c.id='pa' AND c.deleted_at IS NULL AND (c.kind='general' OR c.agent_id=a.id))", [], |r| r.get(0)).unwrap();
        assert!(!valid);
    }

    #[test]
    fn restoring_reports_what_cannot_come_back() {
        let mut db = db();
        // A private chat whose agent went to the lobby while it was in the trash: it is restored but not shown.
        delete_in(&mut db, "pb", 0).unwrap();
        db.execute("UPDATE agents SET department_id=NULL WHERE id='b'", []).unwrap();
        assert!(list_in(&db).unwrap().items[0].agent_away);
        let restored = restore_in(&mut db, "pb").unwrap();
        assert!(restored.agent_away && !restored.fresh_session);
        // A chat with live Codex messages says its Codex session starts fresh.
        db.execute("UPDATE agents SET department_id='d1' WHERE id='b'", []).unwrap();
        delete_in(&mut db, "g", 0).unwrap();
        let restored = restore_in(&mut db, "g").unwrap();
        assert!(restored.fresh_session && !restored.agent_away, "m4 is a live message to the Codex agent beto");
        // The agent's deletion for good removes its chats, trashed or not; a restore of a chat without agent is refused.
        delete_in(&mut db, "pa", 0).unwrap();
        db.execute_batch("PRAGMA foreign_keys=OFF; DELETE FROM agents WHERE id='a';").unwrap();
        assert_eq!(err(restore_in(&mut db, "pa")), "chatDelete.agentGone");
    }
}
