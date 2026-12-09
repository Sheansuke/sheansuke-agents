//! The inbound "coordinator MCP", storage side (phase 1): tokens, the Inbox and the audit log.
//!
//! An outside tool (Codex, Claude Code, a bot) can reach ONE department's coordinator through the MCP server of server.rs. This file
//! holds what the engine remembers about that:
//! - `inbound_settings`: the switch (off by default) and the port.
//! - `inbound_tokens`: one token per caller, tied to ONE department. Only the SHA-256 of the token is stored; the token itself is
//!   shown once, when it is created. A revoked token never works again.
//! - `inbound_items`: the Inbox. A submission is PENDING and never runs by itself. Accepting only sends its text to the department's
//!   general chat as if the user had typed it, so the coordinator's plan card (the user's approval of the plan) stays a second gate.
//! - `inbound_log`: every tool call with the token's NAME (never its value). The newest `LOG_KEEP` rows are kept.
//!
//! Submitted text is untrusted data: it is stored and shown as plain text and never interpreted here.
//! Errors the UI and the callers see carry a stable `inbound.*` code (see `server.rs` for the wording given to callers).
use rusqlite::{Connection, OptionalExtension, params};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::{collections::{HashMap, VecDeque}, io, sync::Mutex, time::{Duration, Instant}};

/// Port of the server unless the user changes it. Fixed (not random) because outside tools store the address.
pub(super) const DEFAULT_PORT: u16 = 4391;
/// Longest submitted text, in characters.
pub(super) const MAX_TEXT_CHARS: usize = 8000;
pub(super) const MAX_TITLE_CHARS: usize = 120;
/// Pending items a department can hold at once.
pub(super) const MAX_PENDING: i64 = 50;
/// Submissions one token can make per `RATE_WINDOW`.
pub(super) const RATE_LIMIT: usize = 10;
pub(super) const RATE_WINDOW: Duration = Duration::from_secs(60);
/// A pending item nobody decided expires after this many days.
const EXPIRE_DAYS: i64 = 7;
pub(super) const MAX_NAME_CHARS: usize = 40;
const MAX_ACTIVE_TOKENS: i64 = 20;
/// Rows of the audit log that are kept.
const LOG_KEEP: i64 = 300;
/// Items the Inbox lists at most.
const MAX_LISTED: i64 = 100;

fn code(c: &str) -> io::Error { io::Error::other(format!("inbound.{c}")) }
fn db_err(e: rusqlite::Error) -> io::Error { io::Error::other(e) }

pub(super) fn migrate(db: &mut Connection) -> io::Result<()> {
    let tx = db.transaction().map_err(db_err)?;
    tx.execute_batch("
        CREATE TABLE IF NOT EXISTS inbound_settings (key TEXT PRIMARY KEY, value TEXT NOT NULL);
        CREATE TABLE IF NOT EXISTS inbound_tokens (
            id TEXT PRIMARY KEY,
            department_id TEXT NOT NULL REFERENCES departments(id) ON DELETE CASCADE,
            name TEXT NOT NULL,
            token_hash TEXT NOT NULL UNIQUE,
            created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
            last_used_at TEXT,
            revoked_at TEXT
        );
        CREATE TABLE IF NOT EXISTS inbound_items (
            id TEXT PRIMARY KEY,
            department_id TEXT NOT NULL REFERENCES departments(id) ON DELETE CASCADE,
            token_id TEXT NOT NULL,
            token_name TEXT NOT NULL,
            title TEXT NOT NULL DEFAULT '',
            text TEXT NOT NULL,
            references_json TEXT NOT NULL DEFAULT '[]',
            status TEXT NOT NULL DEFAULT 'pending' CHECK(status IN ('pending','accepted','rejected','expired')),
            created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
            decided_at TEXT,
            plan_id TEXT,
            conversation_id TEXT
        );
        CREATE INDEX IF NOT EXISTS inbound_items_by_department ON inbound_items(department_id, status, created_at);
        CREATE TABLE IF NOT EXISTS inbound_log (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
            token_id TEXT NOT NULL,
            token_name TEXT NOT NULL,
            department_id TEXT NOT NULL,
            tool TEXT NOT NULL,
            outcome TEXT NOT NULL,
            detail TEXT NOT NULL DEFAULT ''
        );
        PRAGMA user_version=14;
    ").map_err(db_err)?;
    tx.commit().map_err(db_err)
}

// ---------------------------------------------------------------------------------------------------------------
// Settings

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Settings { pub enabled: bool, pub port: u16 }

fn setting(db: &Connection, key: &str) -> io::Result<Option<String>> {
    db.query_row("SELECT value FROM inbound_settings WHERE key=?1", [key], |r| r.get(0)).optional().map_err(db_err)
}
fn put_setting(db: &Connection, key: &str, value: &str) -> io::Result<()> {
    db.execute("INSERT INTO inbound_settings(key,value) VALUES(?1,?2) ON CONFLICT(key) DO UPDATE SET value=excluded.value", params![key, value]).map(|_| ()).map_err(db_err)
}
/// Off and on the default port until the user changes it.
pub(super) fn settings_in(db: &Connection) -> io::Result<Settings> {
    let enabled = setting(db, "enabled")?.as_deref() == Some("1");
    let port = setting(db, "port")?.and_then(|p| p.parse::<u16>().ok()).filter(|p| valid_port(*p)).unwrap_or(DEFAULT_PORT);
    Ok(Settings { enabled, port })
}
pub(super) fn valid_port(port: u16) -> bool { port >= 1024 }
pub(super) fn set_enabled_in(db: &Connection, enabled: bool) -> io::Result<()> { put_setting(db, "enabled", if enabled { "1" } else { "0" }) }
pub(super) fn set_port_in(db: &Connection, port: u16) -> io::Result<()> {
    if !valid_port(port) { return Err(code("invalidPort")); }
    put_setting(db, "port", &port.to_string())
}

// ---------------------------------------------------------------------------------------------------------------
// Tokens

/// What the UI and the caller's checks know about a token. Never the token itself or its hash.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub(super) struct TokenView {
    pub id: String,
    pub department_id: String,
    pub department_name: String,
    pub name: String,
    pub created_at: String,
    pub last_used_at: Option<String>,
    pub revoked_at: Option<String>,
}
/// Who a request came from once its token was accepted.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Principal { pub token_id: String, pub name: String, pub department_id: String }

pub(super) fn hash_token(token: &str) -> String {
    Sha256::digest(token.as_bytes()).iter().map(|b| format!("{b:02x}")).collect()
}
/// Compares two byte strings without stopping at the first difference.
pub(super) fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    let mut diff = a.len() ^ b.len();
    for i in 0..a.len().max(b.len()) { diff |= (*a.get(i).unwrap_or(&0) ^ *b.get(i).unwrap_or(&0)) as usize; }
    diff == 0
}
fn new_token() -> String { format!("shg_{}{}", uuid::Uuid::new_v4().simple(), uuid::Uuid::new_v4().simple()) }

/// A name the user gives a caller ("codex-laptop"): letters, digits, spaces and . _ - only, so it can be shown anywhere as plain text.
pub(super) fn clean_name(raw: &str) -> io::Result<String> {
    let name = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    if name.is_empty() || name.chars().count() > MAX_NAME_CHARS || !name.chars().all(|c| c.is_alphanumeric() || matches!(c, ' ' | '.' | '_' | '-')) { return Err(code("invalidName")); }
    Ok(name)
}

const TOKEN_COLUMNS: &str = "t.id, t.department_id, d.name, t.name, t.created_at, t.last_used_at, t.revoked_at";
fn token_row(r: &rusqlite::Row) -> rusqlite::Result<TokenView> {
    Ok(TokenView { id: r.get(0)?, department_id: r.get(1)?, department_name: r.get(2)?, name: r.get(3)?, created_at: r.get(4)?, last_used_at: r.get(5)?, revoked_at: r.get(6)? })
}

/// Creates a token for one department. Returns its view and the token text, which is not stored and cannot be shown again.
pub(super) fn create_token_in(db: &Connection, department: &str, name: &str) -> io::Result<(TokenView, String)> {
    let name = clean_name(name)?;
    let known: bool = db.query_row("SELECT EXISTS(SELECT 1 FROM departments WHERE id=?1)", [department], |r| r.get(0)).map_err(db_err)?;
    if !known { return Err(code("departmentNotFound")); }
    let active: i64 = db.query_row("SELECT COUNT(*) FROM inbound_tokens WHERE revoked_at IS NULL", [], |r| r.get(0)).map_err(db_err)?;
    if active >= MAX_ACTIVE_TOKENS { return Err(code("tooManyTokens")); }
    let taken: bool = db.query_row("SELECT EXISTS(SELECT 1 FROM inbound_tokens WHERE revoked_at IS NULL AND lower(name)=lower(?1))", [&name], |r| r.get(0)).map_err(db_err)?;
    if taken { return Err(code("nameTaken")); }
    let (id, secret) = (uuid::Uuid::new_v4().to_string(), new_token());
    db.execute("INSERT INTO inbound_tokens(id, department_id, name, token_hash) VALUES(?1,?2,?3,?4)", params![id, department, name, hash_token(&secret)]).map_err(db_err)?;
    Ok((token_in(db, &id)?, secret))
}
fn token_in(db: &Connection, id: &str) -> io::Result<TokenView> {
    db.query_row(&format!("SELECT {TOKEN_COLUMNS} FROM inbound_tokens t JOIN departments d ON d.id=t.department_id WHERE t.id=?1"), [id], token_row).optional().map_err(db_err)?.ok_or_else(|| code("tokenNotFound"))
}
/// Every token, the newest first (revoked ones too, marked).
pub(super) fn list_tokens_in(db: &Connection) -> io::Result<Vec<TokenView>> {
    let mut q = db.prepare(&format!("SELECT {TOKEN_COLUMNS} FROM inbound_tokens t JOIN departments d ON d.id=t.department_id ORDER BY t.created_at DESC, t.rowid DESC")).map_err(db_err)?;
    let rows = q.query_map([], token_row).map_err(db_err)?;
    rows.collect::<rusqlite::Result<_>>().map_err(db_err)
}
/// From now on the token is refused. Idempotent.
pub(super) fn revoke_token_in(db: &Connection, id: &str) -> io::Result<TokenView> {
    token_in(db, id)?;
    db.execute("UPDATE inbound_tokens SET revoked_at=CURRENT_TIMESTAMP WHERE id=?1 AND revoked_at IS NULL", [id]).map_err(db_err)?;
    token_in(db, id)
}
/// Revokes the token and creates another one with the same name and department, in one step.
pub(super) fn rotate_token_in(db: &mut Connection, id: &str) -> io::Result<(TokenView, String)> {
    let old = token_in(db, id)?;
    if old.revoked_at.is_some() { return Err(code("tokenRevoked")); }
    let tx = db.transaction().map_err(db_err)?;
    revoke_token_in(&tx, id)?;
    let made = create_token_in(&tx, &old.department_id, &old.name)?;
    tx.commit().map_err(db_err)?;
    Ok(made)
}
/// Finds the token's owner. Every active token is compared (none stops the search early), and a revoked token never matches.
pub(super) fn authenticate_in(db: &Connection, presented: &str) -> io::Result<Option<Principal>> {
    if presented.is_empty() || presented.len() > 200 { return Ok(None); }
    let wanted = hash_token(presented);
    let mut q = db.prepare("SELECT id, name, department_id, token_hash FROM inbound_tokens WHERE revoked_at IS NULL").map_err(db_err)?;
    let rows: Vec<(Principal, String)> = q.query_map([], |r| Ok((Principal { token_id: r.get(0)?, name: r.get(1)?, department_id: r.get(2)? }, r.get(3)?))).map_err(db_err)?.collect::<rusqlite::Result<_>>().map_err(db_err)?;
    let mut found = None;
    for (principal, hash) in rows { if constant_time_eq(hash.as_bytes(), wanted.as_bytes()) { found = Some(principal); } }
    if let Some(p) = &found { db.execute("UPDATE inbound_tokens SET last_used_at=CURRENT_TIMESTAMP WHERE id=?1", [&p.token_id]).map_err(db_err)?; }
    Ok(found)
}

// ---------------------------------------------------------------------------------------------------------------
// Rate limit (memory only)

/// Sliding window of one token's submission times.
pub(super) struct Limiter { seen: HashMap<String, VecDeque<Instant>> }
impl Limiter {
    pub(super) fn new() -> Self { Self { seen: HashMap::new() } }
    /// Whether the token may submit now; counts the attempt when it may.
    pub(super) fn allow(&mut self, token: &str, now: Instant) -> bool {
        let times = self.seen.entry(token.to_owned()).or_default();
        while times.front().is_some_and(|t| now.duration_since(*t) >= RATE_WINDOW) { times.pop_front(); }
        if times.len() >= RATE_LIMIT { return false; }
        times.push_back(now);
        true
    }
}
pub(super) fn limiter() -> &'static Mutex<Limiter> {
    static LIMITER: std::sync::OnceLock<Mutex<Limiter>> = std::sync::OnceLock::new();
    LIMITER.get_or_init(|| Mutex::new(Limiter::new()))
}

// ---------------------------------------------------------------------------------------------------------------
// The Inbox

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub(super) struct Item {
    pub id: String,
    pub department_id: String,
    pub token_id: String,
    /// The caller's name when it was submitted (it stays when the token is revoked).
    pub token_name: String,
    pub title: String,
    pub text: String,
    pub references: Vec<String>,
    /// pending, accepted, rejected or expired.
    pub status: String,
    pub created_at: String,
    pub decided_at: Option<String>,
    pub plan_id: Option<String>,
    pub conversation_id: Option<String>,
}
const ITEM_COLUMNS: &str = "id, department_id, token_id, token_name, title, text, references_json, status, created_at, decided_at, plan_id, conversation_id";
fn item_row(r: &rusqlite::Row) -> rusqlite::Result<Item> {
    let refs: String = r.get(6)?;
    Ok(Item { id: r.get(0)?, department_id: r.get(1)?, token_id: r.get(2)?, token_name: r.get(3)?, title: r.get(4)?, text: r.get(5)?,
        references: serde_json::from_str(&refs).unwrap_or_default(), status: r.get(7)?, created_at: r.get(8)?, decided_at: r.get(9)?, plan_id: r.get(10)?, conversation_id: r.get(11)? })
}

/// Cleans submitted text: Windows line ends become \n and the ends are trimmed. Rejects empty text, text over the limit and control
/// characters other than line breaks and tabs.
pub(super) fn clean_text(raw: &str, max: usize, empty_code: &str) -> io::Result<String> {
    let text = raw.replace("\r\n", "\n").replace('\r', "\n");
    let text = text.trim();
    if text.is_empty() { return Err(code(empty_code)); }
    if text.chars().count() > max { return Err(code("tooLong")); }
    if text.chars().any(|c| c.is_control() && c != '\n' && c != '\t') { return Err(code("invalidText")); }
    Ok(text.to_owned())
}

/// Pending items nobody decided for `EXPIRE_DAYS` days become "expired".
pub(super) fn expire_in(db: &Connection) -> io::Result<usize> {
    db.execute(&format!("UPDATE inbound_items SET status='expired', decided_at=CURRENT_TIMESTAMP WHERE status='pending' AND created_at < datetime('now','-{EXPIRE_DAYS} days')"), []).map_err(db_err)
}

/// The department's coordinator must exist and planning must be on: otherwise accepting would start a flow with no plan card at all.
pub(super) fn require_coordinator_on(db: &Connection, department: &str) -> io::Result<()> {
    let on = super::plan_store::coordinator_in(db, department)?.is_some() && super::plan_store::coordinator_enabled_in(db, department)?;
    if on { Ok(()) } else { Err(code("coordinatorOff")) }
}

/// A caller's submission: PENDING, nothing starts. Refused (with a code) when the coordinator is off, the text is empty or too long, the
/// references are wrong or the department already holds `MAX_PENDING` pending items.
pub(super) fn submit_in(db: &Connection, who: &Principal, title: Option<&str>, text: &str, references: &[String]) -> io::Result<Item> {
    let text = clean_text(text, MAX_TEXT_CHARS, "emptyText")?;
    let title = match title.map(str::trim).filter(|t| !t.is_empty()) { Some(t) => clean_text(t, MAX_TITLE_CHARS, "emptyText")?.replace('\n', " "), None => String::new() };
    if references.len() > super::chat_refs::MAX_CHECKS || references.iter().any(|r| r.is_empty() || r.chars().count() > super::chat_refs::MAX_REF_CHARS || r.chars().any(char::is_control)) { return Err(code("invalidReferences")); }
    require_coordinator_on(db, &who.department_id)?;
    expire_in(db)?;
    let pending: i64 = db.query_row("SELECT COUNT(*) FROM inbound_items WHERE department_id=?1 AND status='pending'", [&who.department_id], |r| r.get(0)).map_err(db_err)?;
    if pending >= MAX_PENDING { return Err(code("inboxFull")); }
    let id = uuid::Uuid::new_v4().to_string();
    db.execute("INSERT INTO inbound_items(id, department_id, token_id, token_name, title, text, references_json) VALUES(?1,?2,?3,?4,?5,?6,?7)",
        params![id, who.department_id, who.token_id, who.name, title, text, serde_json::to_string(references).unwrap_or_else(|_| "[]".into())]).map_err(db_err)?;
    item_in(db, &id)
}
pub(super) fn item_in(db: &Connection, id: &str) -> io::Result<Item> {
    db.query_row(&format!("SELECT {ITEM_COLUMNS} FROM inbound_items WHERE id=?1"), [id], item_row).optional().map_err(db_err)?.ok_or_else(|| code("notFound"))
}
/// The department's items (pending first, then the newest decided ones); `token` limits them to one caller's own. The plan an accepted
/// item led to is looked up and remembered here.
pub(super) fn items_in(db: &Connection, department: &str, token: Option<&str>) -> io::Result<Vec<Item>> {
    expire_in(db)?;
    let mut q = db.prepare(&format!("SELECT {ITEM_COLUMNS} FROM inbound_items WHERE department_id=?1 AND (?2 IS NULL OR token_id=?2) ORDER BY (status='pending') DESC, created_at DESC, rowid DESC LIMIT {MAX_LISTED}")).map_err(db_err)?;
    let rows = q.query_map(params![department, token], item_row).map_err(db_err)?;
    let mut items: Vec<Item> = rows.collect::<rusqlite::Result<_>>().map_err(db_err)?;
    for item in &mut items { link_plan_in(db, item)?; }
    Ok(items)
}
/// An accepted item whose coordinator already proposed a plan gets that plan's id: the plan answers the exact text that was sent.
pub(super) fn link_plan_in(db: &Connection, item: &mut Item) -> io::Result<()> {
    if item.status != "accepted" || item.plan_id.is_some() { return Ok(()); }
    let Some(conversation) = item.conversation_id.as_deref() else { return Ok(()) };
    let plan: Option<String> = db.query_row("SELECT id FROM plans WHERE department_id=?1 AND conversation_id=?2 AND request=?3 ORDER BY created_at DESC, rowid DESC LIMIT 1", params![item.department_id, conversation, chat_text(item)], |r| r.get(0)).optional().map_err(db_err)?;
    if let Some(plan) = plan {
        db.execute("UPDATE inbound_items SET plan_id=?2 WHERE id=?1", params![item.id, plan]).map_err(db_err)?;
        item.plan_id = Some(plan);
    }
    Ok(())
}
/// Pending items per department with the callers' names, for the badge and the notification.
pub(super) fn pending_in(db: &Connection) -> io::Result<Vec<(String, i64, Vec<String>)>> {
    expire_in(db)?;
    let mut q = db.prepare("SELECT department_id, token_name FROM inbound_items WHERE status='pending' ORDER BY created_at, rowid").map_err(db_err)?;
    let rows: Vec<(String, String)> = q.query_map([], |r| Ok((r.get(0)?, r.get(1)?))).map_err(db_err)?.collect::<rusqlite::Result<_>>().map_err(db_err)?;
    let mut out: Vec<(String, i64, Vec<String>)> = Vec::new();
    for (department, name) in rows {
        match out.iter_mut().find(|e| e.0 == department) {
            Some(e) => { e.1 += 1; if !e.2.contains(&name) { e.2.push(name); } }
            None => out.push((department, 1, vec![name])),
        }
    }
    Ok(out)
}

/// The text the coordinator receives and the chat shows when an item is accepted: what the caller wrote, labelled with the caller's
/// name ("via codex-laptop"). Nothing else is added.
pub(super) fn chat_text(item: &Item) -> String {
    let body = if item.title.is_empty() { item.text.clone() } else { format!("{}\n\n{}", item.title, item.text) };
    format!("[via {}] {body}", item.token_name)
}

/// What accepting needs: the item, the department's general chat and the text to send.
#[derive(Debug, Clone)]
pub(super) struct Accepted { pub item: Item, pub conversation: String, pub text: String }

/// First half of accepting: checks and CLAIMS the item (pending -> accepted) so a second accept is refused ("inbound.alreadyDecided").
/// The caller then starts the planning; if that fails it gives the claim back with `give_back_in`.
pub(super) fn claim_in(db: &Connection, id: &str) -> io::Result<Accepted> {
    expire_in(db)?;
    let item = item_in(db, id)?;
    if item.status != "pending" { return Err(code("alreadyDecided")); }
    require_coordinator_on(db, &item.department_id)?;
    let conversation: String = db.query_row("SELECT id FROM conversations WHERE department_id=?1 AND kind='general' AND deleted_at IS NULL ORDER BY created_at, rowid LIMIT 1", [&item.department_id], |r| r.get(0)).optional().map_err(db_err)?.ok_or_else(|| code("noChat"))?;
    let claimed = db.execute("UPDATE inbound_items SET status='accepted', decided_at=CURRENT_TIMESTAMP, conversation_id=?2 WHERE id=?1 AND status='pending'", params![id, conversation]).map_err(db_err)?;
    if claimed != 1 { return Err(code("alreadyDecided")); }
    let item = item_in(db, id)?;
    let text = chat_text(&item);
    Ok(Accepted { item, conversation, text })
}
/// The planning could not start: the item is pending again.
pub(super) fn give_back_in(db: &Connection, id: &str) {
    let _ = db.execute("UPDATE inbound_items SET status='pending', decided_at=NULL, conversation_id=NULL WHERE id=?1 AND status='accepted' AND plan_id IS NULL", [id]);
}
pub(super) fn reject_in(db: &Connection, id: &str) -> io::Result<Item> {
    expire_in(db)?;
    let changed = db.execute("UPDATE inbound_items SET status='rejected', decided_at=CURRENT_TIMESTAMP WHERE id=?1 AND status='pending'", [id]).map_err(db_err)?;
    let item = item_in(db, id)?;
    if changed != 1 { return Err(code("alreadyDecided")); }
    Ok(item)
}

// ---------------------------------------------------------------------------------------------------------------
// Audit log

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub(super) struct LogRow { pub at: String, pub token_name: String, pub department_id: String, pub tool: String, pub outcome: String, pub detail: String }

/// One line per tool call (and per refused one): who (the token's name), where, what and how it ended. Never a token or message text.
pub(super) fn log_in(db: &Connection, who: &Principal, tool: &str, outcome: &str, detail: &str) {
    let detail: String = detail.chars().filter(|c| !c.is_control()).take(200).collect();
    let _ = db.execute("INSERT INTO inbound_log(token_id, token_name, department_id, tool, outcome, detail) VALUES(?1,?2,?3,?4,?5,?6)", params![who.token_id, who.name, who.department_id, tool, outcome, detail]);
    let _ = db.execute("DELETE FROM inbound_log WHERE id <= (SELECT MAX(id) FROM inbound_log) - ?1", [LOG_KEEP]);
}
pub(super) fn log_list_in(db: &Connection, limit: i64) -> io::Result<Vec<LogRow>> {
    let mut q = db.prepare("SELECT at, token_name, department_id, tool, outcome, detail FROM inbound_log ORDER BY id DESC LIMIT ?1").map_err(db_err)?;
    let rows = q.query_map([limit], |r| Ok(LogRow { at: r.get(0)?, token_name: r.get(1)?, department_id: r.get(2)?, tool: r.get(3)?, outcome: r.get(4)?, detail: r.get(5)? })).map_err(db_err)?;
    rows.collect::<rusqlite::Result<_>>().map_err(db_err)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A database with two departments; d1 has an enabled coordinator with planning on, d2 has none.
    pub(super) fn database() -> Connection {
        let mut db = Connection::open_in_memory().unwrap();
        super::super::chat_storage::prepare(&mut db).unwrap();
        db.execute_batch("PRAGMA foreign_keys=ON;
            INSERT INTO departments(id,name) VALUES('d1','Uno'),('d2','Dos');
            INSERT INTO conversations(id,department_id,kind,agent_id,title) VALUES('g1','d1','general',NULL,'General'),('g2','d2','general',NULL,'General');
            INSERT INTO agents(id,department_id,name,provider) VALUES('a','d1','ana','claude'),('z','d2','zoe','codex');
            UPDATE agents SET is_coordinator=1 WHERE id='a';
            UPDATE departments SET coordinator_enabled=1 WHERE id='d1';").unwrap();
        db
    }
    fn who(db: &Connection, department: &str, name: &str) -> (Principal, String) {
        let (view, secret) = create_token_in(db, department, name).unwrap();
        (Principal { token_id: view.id, name: view.name, department_id: view.department_id }, secret)
    }
    fn err(r: io::Result<impl std::fmt::Debug>) -> String { r.unwrap_err().to_string() }

    #[test]
    fn the_migration_is_part_of_the_schema_and_defaults_are_off() {
        let db = database();
        let version: i64 = db.pragma_query_value(None, "user_version", |r| r.get(0)).unwrap();
        assert!(version >= 14);
        assert_eq!(settings_in(&db).unwrap(), Settings { enabled: false, port: DEFAULT_PORT }, "off by default");
        set_enabled_in(&db, true).unwrap();
        set_port_in(&db, 4555).unwrap();
        assert_eq!(settings_in(&db).unwrap(), Settings { enabled: true, port: 4555 });
        assert_eq!(err(set_port_in(&db, 80)), "inbound.invalidPort", "no privileged ports");
    }

    #[test]
    fn a_token_is_shown_once_stored_hashed_and_revocable() {
        let mut db = database();
        let (view, secret) = create_token_in(&db, "d1", "codex-laptop").unwrap();
        assert!(secret.starts_with("shg_") && secret.len() > 60);
        let stored: String = db.query_row("SELECT token_hash FROM inbound_tokens WHERE id=?1", [&view.id], |r| r.get(0)).unwrap();
        assert_eq!(stored, hash_token(&secret));
        assert!(!stored.contains(&secret) && stored.len() == 64, "only the SHA-256 is stored");
        assert!(!serde_json::to_string(&list_tokens_in(&db).unwrap()).unwrap().contains(&secret), "listing never carries the token");
        assert_eq!(authenticate_in(&db, &secret).unwrap().unwrap().department_id, "d1");
        assert!(authenticate_in(&db, "shg_wrong").unwrap().is_none());
        assert!(authenticate_in(&db, "").unwrap().is_none());
        assert!(list_tokens_in(&db).unwrap()[0].last_used_at.is_some(), "last use is recorded");
        // Rotating revokes the old token and gives a new one with the same name and department.
        let (new_view, new_secret) = rotate_token_in(&mut db, &view.id).unwrap();
        assert_ne!(secret, new_secret);
        assert!(authenticate_in(&db, &secret).unwrap().is_none(), "the old token is dead");
        assert_eq!(authenticate_in(&db, &new_secret).unwrap().unwrap().token_id, new_view.id);
        revoke_token_in(&db, &new_view.id).unwrap();
        assert!(authenticate_in(&db, &new_secret).unwrap().is_none(), "a revoked token is refused");
        assert_eq!(err(rotate_token_in(&mut db, &new_view.id)), "inbound.tokenRevoked");
        revoke_token_in(&db, &new_view.id).unwrap();
    }

    #[test]
    fn names_are_plain_and_unique_among_active_tokens() {
        let db = database();
        for bad in ["", "   ", "a<b>", "x\u{7}y", &"n".repeat(MAX_NAME_CHARS + 1), "rm -rf /;"] { assert_eq!(err(create_token_in(&db, "d1", bad)), "inbound.invalidName", "{bad:?}"); }
        assert_eq!(clean_name("  codex   laptop ").unwrap(), "codex laptop");
        let (view, _) = create_token_in(&db, "d1", "Codex").unwrap();
        assert_eq!(err(create_token_in(&db, "d1", "codex")), "inbound.nameTaken");
        revoke_token_in(&db, &view.id).unwrap();
        create_token_in(&db, "d1", "codex").unwrap();
        assert_eq!(err(create_token_in(&db, "nope", "x")), "inbound.departmentNotFound");
    }

    #[test]
    fn the_comparison_looks_at_every_byte() {
        assert!(constant_time_eq(b"abc", b"abc"));
        assert!(!constant_time_eq(b"abc", b"abd") && !constant_time_eq(b"abc", b"ab") && !constant_time_eq(b"", b"a"));
    }

    #[test]
    fn a_submission_is_pending_and_needs_the_coordinator_on() {
        let db = database();
        let (ana, _) = who(&db, "d1", "ana-bot");
        let item = submit_in(&db, &ana, Some(" Informe "), "haz el informe\r\ncon cifras", &["resources/a.md".into()]).unwrap();
        assert_eq!((item.status.as_str(), item.title.as_str(), item.text.as_str(), item.token_name.as_str()), ("pending", "Informe", "haz el informe\ncon cifras", "ana-bot"));
        assert_eq!(item.references, ["resources/a.md"]);
        // Nothing started: no plan, no flow, no chat message.
        assert_eq!(db.query_row::<i64, _, _>("SELECT (SELECT COUNT(*) FROM plans)+(SELECT COUNT(*) FROM flows)+(SELECT COUNT(*) FROM messages)", [], |r| r.get(0)).unwrap(), 0);
        // d2 has no coordinator: refused.
        let (zoe, _) = who(&db, "d2", "zoe-bot");
        assert_eq!(err(submit_in(&db, &zoe, None, "hola", &[])), "inbound.coordinatorOff");
        // A coordinator that is switched off refuses too.
        db.execute("UPDATE departments SET coordinator_enabled=0 WHERE id='d1'", []).unwrap();
        assert_eq!(err(submit_in(&db, &ana, None, "hola", &[])), "inbound.coordinatorOff");
    }

    #[test]
    fn submissions_are_limited_in_size_content_and_number() {
        let db = database();
        let (ana, _) = who(&db, "d1", "ana-bot");
        assert_eq!(err(submit_in(&db, &ana, None, "   ", &[])), "inbound.emptyText");
        assert_eq!(err(submit_in(&db, &ana, None, &"x".repeat(MAX_TEXT_CHARS + 1), &[])), "inbound.tooLong");
        submit_in(&db, &ana, None, &"x".repeat(MAX_TEXT_CHARS), &[]).unwrap();
        assert_eq!(err(submit_in(&db, &ana, None, "a\u{0}b", &[])), "inbound.invalidText");
        assert_eq!(err(submit_in(&db, &ana, None, "ok", &["".into()])), "inbound.invalidReferences");
        assert_eq!(err(submit_in(&db, &ana, None, "ok", &vec!["a".to_owned(); super::super::chat_refs::MAX_CHECKS + 1])), "inbound.invalidReferences");
        for i in 1..MAX_PENDING { submit_in(&db, &ana, None, &format!("tarea {i}"), &[]).unwrap(); }
        assert_eq!(err(submit_in(&db, &ana, None, "una más", &[])), "inbound.inboxFull", "50 pending at most");
        // Decided items do not count.
        let first = items_in(&db, "d1", None).unwrap().remove(0);
        reject_in(&db, &first.id).unwrap();
        submit_in(&db, &ana, None, "ahora sí", &[]).unwrap();
    }

    #[test]
    fn the_rate_limit_is_per_token_and_slides() {
        let mut limiter = Limiter::new();
        let start = Instant::now();
        for _ in 0..RATE_LIMIT { assert!(limiter.allow("a", start)); }
        assert!(!limiter.allow("a", start), "the eleventh in a minute is refused");
        assert!(limiter.allow("b", start), "another token has its own count");
        assert!(limiter.allow("a", start + RATE_WINDOW), "a minute later it may submit again");
    }

    #[test]
    fn pending_items_expire_after_seven_days() {
        let db = database();
        let (ana, _) = who(&db, "d1", "ana-bot");
        let old = submit_in(&db, &ana, None, "vieja", &[]).unwrap();
        let fresh = submit_in(&db, &ana, None, "nueva", &[]).unwrap();
        db.execute("UPDATE inbound_items SET created_at=datetime('now','-8 days') WHERE id=?1", [&old.id]).unwrap();
        assert_eq!(expire_in(&db).unwrap(), 1);
        assert_eq!(item_in(&db, &old.id).unwrap().status, "expired");
        assert_eq!(item_in(&db, &fresh.id).unwrap().status, "pending");
        assert_eq!(err(claim_in(&db, &old.id)), "inbound.alreadyDecided", "an expired item cannot be accepted");
    }

    #[test]
    fn accepting_claims_the_item_once_and_labels_the_text_with_the_caller() {
        let db = database();
        let (ana, _) = who(&db, "d1", "codex-laptop");
        let item = submit_in(&db, &ana, Some("Informe"), "haz el informe", &[]).unwrap();
        let accepted = claim_in(&db, &item.id).unwrap();
        assert_eq!(accepted.conversation, "g1");
        assert_eq!(accepted.text, "[via codex-laptop] Informe\n\nhaz el informe", "the caller's name travels with the text");
        assert_eq!(item_in(&db, &item.id).unwrap().status, "accepted");
        assert_eq!(err(claim_in(&db, &item.id)), "inbound.alreadyDecided", "a second accept is refused");
        assert_eq!(err(reject_in(&db, &item.id)), "inbound.alreadyDecided");
        // If the planning could not start, the item is pending again.
        give_back_in(&db, &item.id);
        assert_eq!(item_in(&db, &item.id).unwrap().status, "pending");
        // The coordinator turned off after the submission: accepting is refused with the same code.
        db.execute("UPDATE departments SET coordinator_enabled=0 WHERE id='d1'", []).unwrap();
        assert_eq!(err(claim_in(&db, &item.id)), "inbound.coordinatorOff");
        assert_eq!(item_in(&db, &item.id).unwrap().status, "pending");
        assert_eq!(err(claim_in(&db, "missing")), "inbound.notFound");
    }

    #[test]
    fn an_accepted_item_finds_the_plan_made_for_its_text() {
        let mut db = database();
        let (ana, _) = who(&db, "d1", "codex-laptop");
        let item = submit_in(&db, &ana, None, "haz el informe", &[]).unwrap();
        let accepted = claim_in(&db, &item.id).unwrap();
        assert!(items_in(&db, "d1", None).unwrap()[0].plan_id.is_none(), "no plan yet");
        let proposal = super::super::plan_store::Proposal { goal: "Informe".into(), summary: "x".into(), tasks: vec![super::super::plan_store::RawTask { agent: "ana".into(), task: "t".into(), expected_output: "o".into(), produces_files: Some(false), ..Default::default() }], ..Default::default() };
        let plan = super::super::plan_store::propose_in(&mut db, &super::super::plan_store::Draft { department: "d1", conversation: "g1", request: &accepted.text, mode: "simulated", language: "es", references: &[], proposal: &proposal });
        // The coordinator itself is not part of the flow, so a plan with only it may be refused: the link logic only needs a plan row.
        let plan_id = match plan { Ok(p) => p.id, Err(_) => { db.execute("INSERT INTO plans(id,department_id,conversation_id,status,request,goal,mode,language) VALUES('p1','d1','g1','draft',?1,'Informe','simulated','es')", [&accepted.text]).unwrap(); "p1".into() } };
        assert_eq!(items_in(&db, "d1", None).unwrap()[0].plan_id.as_deref(), Some(plan_id.as_str()));
    }

    #[test]
    fn the_inbox_is_scoped_by_department_and_caller() {
        let db = database();
        db.execute_batch("UPDATE agents SET is_coordinator=1 WHERE id='z'; UPDATE departments SET coordinator_enabled=1 WHERE id='d2';").unwrap();
        let (a, _) = who(&db, "d1", "one");
        let (b, _) = who(&db, "d1", "two");
        let (c, _) = who(&db, "d2", "three");
        let x = submit_in(&db, &a, None, "de uno", &[]).unwrap();
        submit_in(&db, &b, None, "de dos", &[]).unwrap();
        submit_in(&db, &c, None, "de tres", &[]).unwrap();
        assert_eq!(items_in(&db, "d1", None).unwrap().len(), 2);
        assert_eq!(items_in(&db, "d1", Some(&a.token_id)).unwrap().iter().map(|i| i.id.clone()).collect::<Vec<_>>(), [x.id]);
        assert_eq!(items_in(&db, "d2", Some(&a.token_id)).unwrap().len(), 0);
        let pending = pending_in(&db).unwrap();
        assert_eq!(pending.iter().map(|p| (p.0.as_str(), p.1)).collect::<Vec<_>>(), [("d1", 2), ("d2", 1)]);
        assert_eq!(pending[0].2, ["one", "two"]);
    }

    #[test]
    fn the_log_names_the_token_and_keeps_only_the_newest_rows() {
        let db = database();
        let (ana, secret) = who(&db, "d1", "codex-laptop");
        for i in 0..(LOG_KEEP + 20) { log_in(&db, &ana, "submit_task", "ok", &format!("n{i}")); }
        let rows = log_list_in(&db, 1000).unwrap();
        assert_eq!(rows.len() as i64, LOG_KEEP);
        assert_eq!((rows[0].token_name.as_str(), rows[0].tool.as_str(), rows[0].detail.as_str()), ("codex-laptop", "submit_task", &format!("n{}", LOG_KEEP + 19)[..]));
        assert!(!serde_json::to_string(&rows).unwrap().contains(&secret), "never a token value");
    }
}
