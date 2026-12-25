//! The inbound "coordinator MCP", storage side (phase 1): tokens, the Inbox and the audit log.
//!
//! An outside tool (Codex, Claude Code, a bot) can reach a department's coordinator through the MCP server of server.rs. This file
//! holds what the engine remembers about that:
//! - `inbound_settings`: the switch (off by default) and the port.
//! - `inbound_tokens`: one token per caller. Its scope is `department` (tied to ONE department; the only kind that existed before
//!   schema 15, and what every old token migrated to) or `all` (an explicit, opt-in "all departments" token that may list departments
//!   and choose the target of a submission). Only the SHA-256 of the token is stored; the token itself is shown once, when it is
//!   created. A revoked token never works again.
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
/// Hard ceiling of calls (submissions and proposals) one token can make per `RATE_WINDOW`. Not editable: it only stops a client stuck in a
/// loop. The user's own per-token limit (off by default) can be lower, never higher.
pub(super) const HARD_CALLS_PER_MIN: usize = 300;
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

/// Schema 15: tokens get a scope. SQLite cannot relax `department_id NOT NULL`, so the table is rebuilt once; every existing token
/// becomes a `department` token with the same department, name, hash and dates (so none gains reach). Nothing references this table.
pub(super) fn migrate_scope(db: &mut Connection) -> io::Result<()> {
    let version: i64 = db.pragma_query_value(None, "user_version", |r| r.get(0)).map_err(db_err)?;
    if version >= 15 { return Ok(()); }
    let tx = db.transaction().map_err(db_err)?;
    tx.execute_batch("
        CREATE TABLE inbound_tokens_v15 (
            id TEXT PRIMARY KEY,
            scope TEXT NOT NULL DEFAULT 'department' CHECK(scope IN ('department','all')),
            department_id TEXT REFERENCES departments(id) ON DELETE CASCADE,
            name TEXT NOT NULL,
            token_hash TEXT NOT NULL UNIQUE,
            created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
            last_used_at TEXT,
            revoked_at TEXT,
            CHECK((scope='all' AND department_id IS NULL) OR (scope='department' AND department_id IS NOT NULL))
        );
        INSERT INTO inbound_tokens_v15(id, scope, department_id, name, token_hash, created_at, last_used_at, revoked_at)
            SELECT id, 'department', department_id, name, token_hash, created_at, last_used_at, revoked_at FROM inbound_tokens;
        DROP TABLE inbound_tokens;
        ALTER TABLE inbound_tokens_v15 RENAME TO inbound_tokens;
        PRAGMA user_version=15;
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

/// What a token may reach: one department, or (opt-in, chosen when the token is created) every department.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Scope { Department(String), All }

/// What the UI and the caller's checks know about a token. Never the token itself or its hash.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub(super) struct TokenView {
    pub id: String,
    /// "department" or "all".
    pub scope: String,
    /// None for an all-departments token.
    pub department_id: Option<String>,
    pub department_name: Option<String>,
    pub name: String,
    pub created_at: String,
    pub last_used_at: Option<String>,
    pub revoked_at: Option<String>,
    /// "none" (tasks only), "read" or "write" (see `Config`).
    pub config: String,
    pub cooldown_secs: i64,
    pub burst_departments: i64,
    pub burst_agents: i64,
    /// The user's own limits of this token; 0 = off (only the hard ceilings apply).
    pub calls_per_min: i64,
    pub max_proposals: i64,
    /// Autonomous mode 1 (off by default): what this tool sends is accepted/applied on arrival. `auto_mode` ("simulated" | "live") and
    /// `auto_language` are what an automatic accept uses where the user's Inbox card would ask.
    pub auto_accept: bool,
    pub auto_mode: String,
    pub auto_language: String,
}
/// Who a request came from once its token was accepted.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Principal { pub token_id: String, pub name: String, pub scope: Scope, pub config: Config, pub limits: Limits, pub auto: Option<Auto> }
/// The autonomous-accept choice of a token that has it on.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Auto { pub mode: String, pub language: String }
impl Principal {
    /// A token with no configuration access (what every token was before schema 16).
    #[allow(dead_code)]
    pub(super) fn tasks_only(token_id: String, name: String, scope: Scope) -> Self { Self { token_id, name, scope, config: Config::None, limits: Limits::default(), auto: None } }
    /// The one department of a single-department token; None for an all-departments token.
    pub(super) fn own_department(&self) -> Option<&str> { match &self.scope { Scope::Department(d) => Some(d), Scope::All => None } }
    /// What the audit log writes as the department: its id, or "*" for an all-departments token.
    pub(super) fn department_label(&self) -> &str { self.own_department().unwrap_or("*") }
}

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

const TOKEN_COLUMNS: &str = "t.id, t.scope, t.department_id, d.name, t.name, t.created_at, t.last_used_at, t.revoked_at, t.config, t.cooldown_secs, t.burst_departments, t.burst_agents, t.auto_accept, t.auto_mode, t.auto_language, t.calls_per_min, t.max_proposals";
const TOKEN_FROM: &str = "inbound_tokens t LEFT JOIN departments d ON d.id=t.department_id";
fn token_row(r: &rusqlite::Row) -> rusqlite::Result<TokenView> {
    Ok(TokenView { id: r.get(0)?, scope: r.get(1)?, department_id: r.get(2)?, department_name: r.get(3)?, name: r.get(4)?, created_at: r.get(5)?, last_used_at: r.get(6)?, revoked_at: r.get(7)?, config: r.get(8)?, cooldown_secs: r.get(9)?, burst_departments: r.get(10)?, burst_agents: r.get(11)?, auto_accept: r.get::<_, i64>(12)? == 1, auto_mode: r.get(13)?, auto_language: r.get(14)?, calls_per_min: r.get(15)?, max_proposals: r.get(16)? })
}

/// Creates a token for one department. Returns its view and the token text, which is not stored and cannot be shown again.
pub(super) fn create_token_in(db: &Connection, department: &str, name: &str) -> io::Result<(TokenView, String)> {
    insert_token(db, &Scope::Department(department.to_owned()), name)
}
/// Creates an ALL-DEPARTMENTS token (the user's explicit choice): it may list every department and choose the target of a submission.
pub(super) fn create_all_token_in(db: &Connection, name: &str) -> io::Result<(TokenView, String)> { insert_token(db, &Scope::All, name) }
fn insert_token(db: &Connection, scope: &Scope, name: &str) -> io::Result<(TokenView, String)> {
    let name = clean_name(name)?;
    if let Scope::Department(department) = scope {
        let known: bool = db.query_row("SELECT EXISTS(SELECT 1 FROM departments WHERE id=?1)", [department], |r| r.get(0)).map_err(db_err)?;
        if !known { return Err(code("departmentNotFound")); }
    }
    let active: i64 = db.query_row("SELECT COUNT(*) FROM inbound_tokens WHERE revoked_at IS NULL", [], |r| r.get(0)).map_err(db_err)?;
    if active >= MAX_ACTIVE_TOKENS { return Err(code("tooManyTokens")); }
    let taken: bool = db.query_row("SELECT EXISTS(SELECT 1 FROM inbound_tokens WHERE revoked_at IS NULL AND lower(name)=lower(?1))", [&name], |r| r.get(0)).map_err(db_err)?;
    if taken { return Err(code("nameTaken")); }
    let (id, secret) = (uuid::Uuid::new_v4().to_string(), new_token());
    let (kind, department) = match scope { Scope::Department(d) => ("department", Some(d.as_str())), Scope::All => ("all", None) };
    db.execute("INSERT INTO inbound_tokens(id, scope, department_id, name, token_hash) VALUES(?1,?2,?3,?4,?5)", params![id, kind, department, name, hash_token(&secret)]).map_err(db_err)?;
    Ok((token_in(db, &id)?, secret))
}
fn token_in(db: &Connection, id: &str) -> io::Result<TokenView> {
    db.query_row(&format!("SELECT {TOKEN_COLUMNS} FROM {TOKEN_FROM} WHERE t.id=?1"), [id], token_row).optional().map_err(db_err)?.ok_or_else(|| code("tokenNotFound"))
}
/// Every token, the newest first (revoked ones too, marked).
pub(super) fn list_tokens_in(db: &Connection) -> io::Result<Vec<TokenView>> {
    let mut q = db.prepare(&format!("SELECT {TOKEN_COLUMNS} FROM {TOKEN_FROM} ORDER BY t.created_at DESC, t.rowid DESC")).map_err(db_err)?;
    let rows = q.query_map([], token_row).map_err(db_err)?;
    rows.collect::<rusqlite::Result<_>>().map_err(db_err)
}
/// From now on the token is refused. Idempotent.
pub(super) fn revoke_token_in(db: &Connection, id: &str) -> io::Result<TokenView> {
    token_in(db, id)?;
    db.execute("UPDATE inbound_tokens SET revoked_at=CURRENT_TIMESTAMP WHERE id=?1 AND revoked_at IS NULL", [id]).map_err(db_err)?;
    token_in(db, id)
}
/// Revokes the token and creates another one with the same name and scope, in one step.
pub(super) fn rotate_token_in(db: &mut Connection, id: &str) -> io::Result<(TokenView, String)> {
    let old = token_in(db, id)?;
    if old.revoked_at.is_some() { return Err(code("tokenRevoked")); }
    let tx = db.transaction().map_err(db_err)?;
    revoke_token_in(&tx, id)?;
    let scope = match old.department_id { Some(d) if old.scope == "department" => Scope::Department(d), _ => Scope::All };
    let made = insert_token(&tx, &scope, &old.name)?;
    tx.commit().map_err(db_err)?;
    Ok(made)
}
/// Finds the token's owner. Every active token is compared (none stops the search early), and a revoked token never matches.
pub(super) fn authenticate_in(db: &Connection, presented: &str) -> io::Result<Option<Principal>> {
    if presented.is_empty() || presented.len() > 200 { return Ok(None); }
    let wanted = hash_token(presented);
    let mut q = db.prepare("SELECT id, name, scope, department_id, token_hash, config, cooldown_secs, burst_departments, burst_agents, auto_accept, auto_mode, auto_language, calls_per_min, max_proposals FROM inbound_tokens WHERE revoked_at IS NULL").map_err(db_err)?;
    let rows: Vec<(String, String, String, Option<String>, String, String, i64, i64, i64, i64, String, String, i64, i64)> = q.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?, r.get(7)?, r.get(8)?, r.get(9)?, r.get(10)?, r.get(11)?, r.get(12)?, r.get(13)?))).map_err(db_err)?.collect::<rusqlite::Result<_>>().map_err(db_err)?;
    let mut found = None;
    for (token_id, name, scope, department, hash, config, cooldown_secs, burst_departments, burst_agents, auto_accept, auto_mode, auto_language, calls_per_min, max_proposals) in rows {
        if !constant_time_eq(hash.as_bytes(), wanted.as_bytes()) { continue; }
        // Only a row that says "all" gets every department; a damaged row is refused instead of guessed at.
        let scope = match (scope.as_str(), department) { ("all", None) => Scope::All, ("department", Some(d)) => Scope::Department(d), _ => continue };
        found = Some(Principal { token_id, name, scope, config: Config::parse(&config).unwrap_or(Config::None), limits: Limits { cooldown_secs, burst_departments, burst_agents, calls_per_min, max_proposals }, auto: (auto_accept == 1).then_some(Auto { mode: auto_mode, language: auto_language }) });
    }
    if let Some(p) = &found { db.execute("UPDATE inbound_tokens SET last_used_at=CURRENT_TIMESTAMP WHERE id=?1", [&p.token_id]).map_err(db_err)?; }
    Ok(found)
}

// ---------------------------------------------------------------------------------------------------------------
// Departments a token may see and target

/// A department as an outside tool may see it: its id and name, nothing else.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub(super) struct DepartmentRef { pub id: String, pub name: String }

fn all_departments_in(db: &Connection) -> io::Result<Vec<DepartmentRef>> {
    let mut q = db.prepare("SELECT id, name FROM departments ORDER BY id<>'default', rowid").map_err(db_err)?;
    let rows = q.query_map([], |r| Ok(DepartmentRef { id: r.get(0)?, name: r.get(1)? })).map_err(db_err)?;
    rows.collect::<rusqlite::Result<_>>().map_err(db_err)
}
/// The departments a token may know about: a single-department token only its own; an all-departments token every one.
pub(super) fn visible_departments_in(db: &Connection, who: &Principal) -> io::Result<Vec<DepartmentRef>> {
    let all = all_departments_in(db)?;
    Ok(match who.own_department() { Some(own) => all.into_iter().filter(|d| d.id == own).collect(), None => all })
}
/// The department a submission goes to. A single-department token may omit the target or name its own department (id or exact name);
/// anything else is refused with the SAME answer whether or not that department exists, so it cannot be used to probe for names. An
/// all-departments token must name one (id or exact name) unless there is exactly one department.
pub(super) fn resolve_target_in(db: &Connection, who: &Principal, target: Option<&str>) -> io::Result<String> {
    let target = target.map(str::trim).filter(|t| !t.is_empty());
    let visible = visible_departments_in(db, who)?;
    match (who.own_department(), target) {
        (Some(own), None) => Ok(own.to_owned()),
        (Some(_), Some(t)) => visible.iter().find(|d| d.id == t || d.name == t).map(|d| d.id.clone()).ok_or_else(|| code("departmentNotAllowed")),
        (None, Some(t)) => visible.iter().find(|d| d.id == t).or_else(|| visible.iter().find(|d| d.name == t)).map(|d| d.id.clone()).ok_or_else(|| code("unknownDepartment")),
        (None, None) => match visible.as_slice() { [only] => Ok(only.id.clone()), [] => Err(code("unknownDepartment")), _ => Err(code("targetRequired")) },
    }
}
/// The department of an Inbox item (by its id) or of the plan an item led to (by plan id) that THIS token submitted. An all-departments
/// token can follow only its own work, so a task id it did not submit is "not found" for it.
pub(super) fn own_work_department_in(db: &Connection, who: &Principal, id: &str) -> io::Result<Option<String>> {
    db.query_row("SELECT department_id FROM inbound_items WHERE token_id=?1 AND (id=?2 OR plan_id=?2) LIMIT 1", params![who.token_id, id], |r| r.get(0)).optional().map_err(db_err)
}

// ---------------------------------------------------------------------------------------------------------------
// Rate limit (memory only)

/// Sliding window of one token's submission times.
pub(super) struct Limiter { seen: HashMap<String, VecDeque<Instant>> }
impl Limiter {
    pub(super) fn new() -> Self { Self { seen: HashMap::new() } }
    /// Whether the token may submit now; counts the attempt when it may.
    /// `own_limit` is the user's per-minute limit for the token (0 = off); the hard ceiling always applies.
    pub(super) fn allow(&mut self, token: &str, now: Instant, own_limit: i64) -> bool {
        let limit = if own_limit > 0 { (own_limit as usize).min(HARD_CALLS_PER_MIN) } else { HARD_CALLS_PER_MIN };
        let times = self.seen.entry(token.to_owned()).or_default();
        while times.front().is_some_and(|t| now.duration_since(*t) >= RATE_WINDOW) { times.pop_front(); }
        if times.len() >= limit { return false; }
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
    /// "task" (submit_task) or "followup" (send_followup: a message about an existing task that only the user's Accept delivers).
    pub kind: String,
    /// For a follow-up: the Inbox item of the same token it was sent about (None when it names a task of the department).
    pub parent_id: Option<String>,
    /// For a follow-up: where it would go, as seen when it was sent (followup.rs: `Target`).
    pub target: Option<serde_json::Value>,
    /// The coordinator's last text answer to this item (bounded; written by the engine after the planning turn).
    pub reply: Option<String>,
    pub reply_at: Option<String>,
    /// For a follow-up: what happened when the user decided (applied to a step, sent to the coordinator, or refused as stale).
    pub outcome: Option<serde_json::Value>,
}
const ITEM_COLUMNS: &str = "id, department_id, token_id, token_name, title, text, references_json, status, created_at, decided_at, plan_id, conversation_id, kind, parent_id, target, reply, reply_at, outcome";
fn item_row(r: &rusqlite::Row) -> rusqlite::Result<Item> {
    let refs: String = r.get(6)?;
    Ok(Item { id: r.get(0)?, department_id: r.get(1)?, token_id: r.get(2)?, token_name: r.get(3)?, title: r.get(4)?, text: r.get(5)?,
        references: serde_json::from_str(&refs).unwrap_or_default(), status: r.get(7)?, created_at: r.get(8)?, decided_at: r.get(9)?, plan_id: r.get(10)?, conversation_id: r.get(11)?,
        kind: r.get(12)?, parent_id: r.get(13)?, target: r.get::<_, Option<String>>(14)?.and_then(|t| serde_json::from_str(&t).ok()), reply: r.get(15)?, reply_at: r.get(16)?,
        outcome: r.get::<_, Option<String>>(17)?.and_then(|t| serde_json::from_str(&t).ok()) })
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

/// A caller's submission to `department` (already resolved with `resolve_target_in`): PENDING, nothing starts. Refused (with a code) when the coordinator is off, the text is empty or too long, the
/// references are wrong or the department already holds `MAX_PENDING` pending items.
pub(super) fn submit_in(db: &Connection, who: &Principal, department: &str, title: Option<&str>, text: &str, references: &[String]) -> io::Result<Item> {
    let text = clean_text(text, MAX_TEXT_CHARS, "emptyText")?;
    let title = match title.map(str::trim).filter(|t| !t.is_empty()) { Some(t) => clean_text(t, MAX_TITLE_CHARS, "emptyText")?.replace('\n', " "), None => String::new() };
    if references.len() > super::chat_refs::MAX_CHECKS || references.iter().any(|r| r.is_empty() || r.chars().count() > super::chat_refs::MAX_REF_CHARS || r.chars().any(char::is_control)) { return Err(code("invalidReferences")); }
    require_coordinator_on(db, department)?;
    expire_in(db)?;
    let pending: i64 = db.query_row("SELECT COUNT(*) FROM inbound_items WHERE department_id=?1 AND status='pending'", [department], |r| r.get(0)).map_err(db_err)?;
    if pending >= MAX_PENDING { return Err(code("inboxFull")); }
    let id = uuid::Uuid::new_v4().to_string();
    db.execute("INSERT INTO inbound_items(id, department_id, token_id, token_name, title, text, references_json) VALUES(?1,?2,?3,?4,?5,?6,?7)",
        params![id, department, who.token_id, who.name, title, text, serde_json::to_string(references).unwrap_or_else(|_| "[]".into())]).map_err(db_err)?;
    item_in(db, &id)
}
/// An item of THIS token named by its id or by its plan id (for the coordinator's reply).
pub(super) fn own_item_by_ref_in(db: &Connection, token: &str, reference: &str) -> io::Result<Option<Item>> {
    db.query_row(&format!("SELECT {ITEM_COLUMNS} FROM inbound_items WHERE token_id=?1 AND (id=?2 OR plan_id=?2) ORDER BY (id=?2) DESC, rowid DESC LIMIT 1"), params![token, reference], item_row).optional().map_err(db_err)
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
/// Every item one token submitted (any department), newest first; only an all-departments token needs this.
pub(super) fn items_of_token_in(db: &Connection, token: &str) -> io::Result<Vec<Item>> {
    expire_in(db)?;
    let mut q = db.prepare(&format!("SELECT {ITEM_COLUMNS} FROM inbound_items WHERE token_id=?1 ORDER BY (status='pending') DESC, created_at DESC, rowid DESC LIMIT {MAX_LISTED}")).map_err(db_err)?;
    let rows = q.query_map([token], item_row).map_err(db_err)?;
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
    if item.kind != "task" { return Err(code("notATask")); }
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
pub(super) struct LogRow { pub id: i64, pub at: String, pub token_name: String, pub department_id: String, pub tool: String, pub outcome: String, pub detail: String }

/// One line per tool call (and per refused one): who (the token's name), where, what and how it ended. Never a token or message text.
pub(super) fn log_in(db: &Connection, who: &Principal, tool: &str, outcome: &str, detail: &str) {
    let detail: String = detail.chars().filter(|c| !c.is_control()).take(200).collect();
    let _ = db.execute("INSERT INTO inbound_log(token_id, token_name, department_id, tool, outcome, detail) VALUES(?1,?2,?3,?4,?5,?6)", params![who.token_id, who.name, who.department_label(), tool, outcome, detail]);
    let _ = db.execute("DELETE FROM inbound_log WHERE id <= (SELECT MAX(id) FROM inbound_log) - ?1", [LOG_KEEP]);
}
pub(super) fn log_list_in(db: &Connection, limit: i64) -> io::Result<Vec<LogRow>> {
    let mut q = db.prepare("SELECT id, at, token_name, department_id, tool, outcome, detail FROM inbound_log ORDER BY id DESC LIMIT ?1").map_err(db_err)?;
    let rows = q.query_map([limit], |r| Ok(LogRow { id: r.get(0)?, at: r.get(1)?, token_name: r.get(2)?, department_id: r.get(3)?, tool: r.get(4)?, outcome: r.get(5)?, detail: r.get(6)? })).map_err(db_err)?;
    rows.collect::<rusqlite::Result<_>>().map_err(db_err)
}

/// Marker in `inbound_log.detail` of a successful call made by a token with automatic accepting on.
pub(super) const AUTO_DETAIL: &str = "auto";

/// One state-changing call that succeeded, for the "another tool is commanding the app" notices.
#[derive(Debug, Clone, PartialEq)]
pub struct Activity { pub id: i64, pub token_name: String, pub tool: String }

/// Newest log id (0 when empty): the starting point of a watcher. A failed read is None, never 0: a watcher that started from
/// a wrong 0 would announce the whole old log.
pub fn try_log_max_id_in(db: &Connection) -> Option<i64> { db.query_row("SELECT COALESCE(MAX(id), 0) FROM inbound_log", [], |r| r.get(0)).ok() }

/// Requests another tool filed in the Inbox after log id `after`: every successful follow-up, and every successful task of a token
/// WITHOUT automatic accepting (those with it are told by the activity notice, and by the start notice when the plan runs).
/// This is the record of "the server accepted the call", so it does not depend on how many items wait or whether the user
/// decided one before the next look. Errors are an Err (the caller keeps its place and reads again).
pub fn received_since_in(db: &Connection, after: i64) -> rusqlite::Result<Vec<i64>> {
    let mut q = db.prepare("SELECT id FROM inbound_log WHERE id > ?1 AND outcome = 'ok' AND (tool = 'send_followup' OR (tool = 'submit_task' AND detail <> ?2)) ORDER BY id LIMIT 200")?;
    q.query_map(params![after, AUTO_DETAIL], |r| r.get(0))?.collect()
}

/// Successful state-changing calls after `after`. Creating a department or an agent always counts. A task or a proposal counts only
/// when the token has automatic accepting on, because otherwise it waits in the user's Inbox, which already has its own notice.
/// Reads, refused calls and calls that only wait for the user never appear. Errors read as none.
pub fn activity_since_in(db: &Connection, after: i64) -> Vec<Activity> {
    let sql = format!("SELECT id, token_name, tool FROM inbound_log WHERE id > ?1 AND outcome = 'ok' AND (tool IN ('create_department','create_agent') \
        OR (detail = ?2 AND tool IN ('submit_task',{}))) ORDER BY id LIMIT 200", super::inbound_config::PROPOSE_TOOLS.iter().map(|t| format!("'{t}'")).collect::<Vec<_>>().join(","));
    let Ok(mut q) = db.prepare(&sql) else { return Vec::new() };
    let Ok(rows) = q.query_map(params![after, AUTO_DETAIL], |r| Ok(Activity { id: r.get(0)?, token_name: r.get(1)?, tool: r.get(2)? })) else { return Vec::new() };
    rows.flatten().collect()
}

// ---------------------------------------------------------------------------------------------------------------
// Schema 16: configuration access (read agents and flows, create departments and agents, propose changes)

/// Hard ceiling of pending proposals one token can hold (the user's own limit, off by default, can be lower). Not editable.
pub(super) const HARD_PENDING_PROPOSALS: i64 = 500;
/// Agents one department, and departments in total, may hold that outside tools created. Always on, not editable: they only stop a loop.
pub(super) const MAX_OUTSIDE_AGENTS: i64 = 100;
pub(super) const MAX_OUTSIDE_DEPARTMENTS: i64 = 100;
/// New tokens have no cooldown (and so no burst); the user can turn them on per token.
pub(super) const DEFAULT_COOLDOWN_SECS: i64 = 0;
pub(super) const DEFAULT_BURST_DEPARTMENTS: i64 = 10;
pub(super) const DEFAULT_BURST_AGENTS: i64 = 30;
pub(super) const MAX_COOLDOWN_SECS: i64 = 86_400;
pub(super) const MAX_BURST: i64 = 500;
/// A proposal nobody decided expires like an Inbox item.
pub(super) const PROPOSAL_KINDS: [&str; 6] = ["instructions", "skill", "flow", "move", "coordinator", "setup"];

/// What a token may do with the configuration. `None` (tasks only) is what every token had before schema 16.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Config { None, Read, Write }
impl Config {
    pub(super) fn parse(s: &str) -> Option<Self> { match s { "none" => Some(Self::None), "read" => Some(Self::Read), "write" => Some(Self::Write), _ => None } }
    pub(super) fn as_str(self) -> &'static str { match self { Self::None => "none", Self::Read => "read", Self::Write => "write" } }
    pub(super) fn can_read(self) -> bool { self != Self::None }
    pub(super) fn can_write(self) -> bool { self == Self::Write }
}
/// Creation limits of one token: the cooldown (0 = off) and how many departments / agents may be created back to back.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Limits { pub cooldown_secs: i64, pub burst_departments: i64, pub burst_agents: i64, pub calls_per_min: i64, pub max_proposals: i64 }
impl Default for Limits {
    fn default() -> Self { Self { cooldown_secs: DEFAULT_COOLDOWN_SECS, burst_departments: DEFAULT_BURST_DEPARTMENTS, burst_agents: DEFAULT_BURST_AGENTS, calls_per_min: 0, max_proposals: 0 } }
}

/// Autonomous mode 1 columns of a token: plain added columns guarded by their own existence, NOT a schema version. Off by default; a token
/// that existed before has them off.
pub(super) fn ensure_auto(db: &Connection) -> io::Result<()> {
    let have: Vec<String> = { let mut q = db.prepare("SELECT name FROM pragma_table_info('inbound_tokens')").map_err(db_err)?; let rows = q.query_map([], |r| r.get(0)).map_err(db_err)?; rows.collect::<rusqlite::Result<_>>().map_err(db_err)? };
    for (name, definition) in [("auto_accept", "INTEGER NOT NULL DEFAULT 0 CHECK(auto_accept IN (0,1))"), ("auto_mode", "TEXT NOT NULL DEFAULT 'simulated' CHECK(auto_mode IN ('simulated','live'))"), ("auto_language", "TEXT NOT NULL DEFAULT 'es' CHECK(auto_language IN ('es','en'))")] {
        if !have.iter().any(|h| h == name) { db.execute_batch(&format!("ALTER TABLE inbound_tokens ADD COLUMN {name} {definition};")).map_err(db_err)?; }
    }
    Ok(())
}
/// Turns autonomous accepting on or off for a token (takes effect on the next request). Anything already pending stays pending.
pub(super) fn set_token_auto_in(db: &Connection, id: &str, enabled: bool, mode: &str, language: &str) -> io::Result<TokenView> {
    if !matches!(mode, "simulated" | "live") || !matches!(language, "es" | "en") { return Err(code("invalidRequest")); }
    if token_in(db, id)?.revoked_at.is_some() { return Err(code("tokenRevoked")); }
    db.execute("UPDATE inbound_tokens SET auto_accept=?2, auto_mode=?3, auto_language=?4 WHERE id=?1", params![id, enabled as i64, mode, language]).map_err(db_err)?;
    token_in(db, id)
}
/// What an automatic accept of an item of this token may use: the token must still be active and have the mode on.
pub(super) fn token_auto_in(db: &Connection, token_id: &str) -> Option<Auto> {
    db.query_row("SELECT auto_mode, auto_language FROM inbound_tokens WHERE id=?1 AND revoked_at IS NULL AND auto_accept=1", [token_id], |r| Ok(Auto { mode: r.get(0)?, language: r.get(1)? })).optional().ok().flatten()
}

/// The oldest pending Inbox item of the department that arrived while its token had autonomous accepting on (it left an
/// `inbound.autoQueued` line then), whose token still has it on and active, and that no automatic attempt refused before.
pub(super) fn next_auto_item_in(db: &Connection, department: &str) -> io::Result<Option<(String, Auto, String)>> {
    expire_in(db)?;
    let row: Option<(String, String, String)> = db.query_row("SELECT i.id, i.token_id, i.token_name FROM inbound_items i JOIN inbound_tokens t ON t.id=i.token_id
        WHERE i.department_id=?1 AND i.status='pending' AND t.revoked_at IS NULL AND t.auto_accept=1
          AND EXISTS(SELECT 1 FROM autonomous_log l WHERE l.ref_id=i.id AND l.kind='inbound.autoQueued')
          AND NOT EXISTS(SELECT 1 FROM autonomous_log l WHERE l.ref_id=i.id AND l.kind='inbound.autoRefused')
        ORDER BY i.created_at, i.rowid LIMIT 1", [department], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).optional().map_err(db_err)?;
    Ok(row.and_then(|(id, token, name)| token_auto_in(db, &token).map(|a| (id, a, name))))
}

pub(super) fn migrate_config(db: &mut Connection) -> io::Result<()> {
    let version: i64 = db.pragma_query_value(None, "user_version", |r| r.get(0)).map_err(db_err)?;
    if version >= 17 { ensure_auto(db)?; ensure_limits(db)?; ensure_setup_kind(db)?; return ensure_followups(db); }
    let tx = db.transaction().map_err(db_err)?;
    let have: Vec<String> = { let mut q = tx.prepare("SELECT name FROM pragma_table_info('inbound_tokens')").map_err(db_err)?; let rows = q.query_map([], |r| r.get(0)).map_err(db_err)?; rows.collect::<rusqlite::Result<_>>().map_err(db_err)? };
    for (name, definition) in [
        ("config", format!("TEXT NOT NULL DEFAULT 'none' CHECK(config IN ('none','read','write'))")),
        ("cooldown_secs", format!("INTEGER NOT NULL DEFAULT {DEFAULT_COOLDOWN_SECS}")),
        ("burst_departments", format!("INTEGER NOT NULL DEFAULT {DEFAULT_BURST_DEPARTMENTS}")),
        ("burst_agents", format!("INTEGER NOT NULL DEFAULT {DEFAULT_BURST_AGENTS}")),
    ] {
        if !have.iter().any(|h| h == name) { tx.execute_batch(&format!("ALTER TABLE inbound_tokens ADD COLUMN {name} {definition};")).map_err(db_err)?; }
    }
    tx.execute_batch(&format!("
        CREATE TABLE IF NOT EXISTS inbound_budget (token_id TEXT NOT NULL, kind TEXT NOT NULL, used INTEGER NOT NULL, last_at INTEGER NOT NULL, PRIMARY KEY(token_id, kind));
        CREATE TABLE IF NOT EXISTS inbound_created (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            token_id TEXT NOT NULL,
            token_name TEXT NOT NULL,
            kind TEXT NOT NULL CHECK(kind IN ('department','agent')),
            object_id TEXT NOT NULL,
            department_id TEXT,
            created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
        );
        {PROPOSALS_DDL}
        CREATE INDEX IF NOT EXISTS inbound_proposals_by_department ON inbound_proposals(department_id, status, created_at);
        PRAGMA user_version=17;
    ")).map_err(db_err)?;
    // Version 16 databases were made before the 'coordinator' kind existed: rebuild the table with the wider CHECK.
    let sql: String = tx.query_row("SELECT sql FROM sqlite_master WHERE name='inbound_proposals'", [], |r| r.get(0)).map_err(db_err)?;
    if !sql.contains("'coordinator'") {
        tx.execute_batch(&format!("ALTER TABLE inbound_proposals RENAME TO inbound_proposals_old; DROP INDEX IF EXISTS inbound_proposals_by_department;
            {}
            INSERT INTO inbound_proposals SELECT * FROM inbound_proposals_old; DROP TABLE inbound_proposals_old;
            CREATE INDEX IF NOT EXISTS inbound_proposals_by_department ON inbound_proposals(department_id, status, created_at);", PROPOSALS_DDL.replace("IF NOT EXISTS ", ""))).map_err(db_err)?;
    }
    tx.commit().map_err(db_err)?;
    ensure_auto(db)?;
    ensure_limits(db)?;
    ensure_setup_kind(db)?;
    ensure_followups(db)
}
/// The `setup` proposal kind (model and thinking level of an existing agent) is wider than the CHECK of older tables: rebuild the table once, keeping every row.
pub(super) fn ensure_setup_kind(db: &mut Connection) -> io::Result<()> {
    let sql: Option<String> = db.query_row("SELECT sql FROM sqlite_master WHERE name='inbound_proposals'", [], |r| r.get(0)).optional().map_err(db_err)?;
    let Some(sql) = sql else { return Ok(()) };
    if sql.contains("'setup'") { return Ok(()); }
    let tx = db.transaction().map_err(db_err)?;
    tx.execute_batch(&format!("ALTER TABLE inbound_proposals RENAME TO inbound_proposals_old; DROP INDEX IF EXISTS inbound_proposals_by_department;
        {}
        INSERT INTO inbound_proposals SELECT * FROM inbound_proposals_old; DROP TABLE inbound_proposals_old;
        CREATE INDEX IF NOT EXISTS inbound_proposals_by_department ON inbound_proposals(department_id, status, created_at);", PROPOSALS_DDL.replace("IF NOT EXISTS ", ""))).map_err(db_err)?;
    tx.commit().map_err(db_err)
}
/// Follow-ups (send_followup) and the coordinator's reply (get_coordinator_reply): plain added columns of `inbound_items`, guarded by their existence
/// (no schema version). An older build never reads them; items made before are tasks with no reply.
pub(super) fn ensure_followups(db: &Connection) -> io::Result<()> {
    let have: Vec<String> = { let mut q = db.prepare("SELECT name FROM pragma_table_info('inbound_items')").map_err(db_err)?; let rows = q.query_map([], |r| r.get(0)).map_err(db_err)?; rows.collect::<rusqlite::Result<_>>().map_err(db_err)? };
    if have.is_empty() { return Ok(()); }
    for (name, definition) in [("kind", "TEXT NOT NULL DEFAULT 'task'"), ("parent_id", "TEXT"), ("target", "TEXT"), ("reply", "TEXT"), ("reply_at", "TEXT"), ("outcome", "TEXT")] {
        if have.iter().any(|h| h == name) { continue; }
        db.execute_batch(&format!("ALTER TABLE inbound_items ADD COLUMN {name} {definition};")).map_err(db_err)?;
    }
    Ok(())
}
/// Longest coordinator answer kept for an item (characters).
pub(super) const MAX_REPLY_CHARS: usize = 4000;
/// B1: the plan a planning turn drafted for an accepted item (set once, by the engine, from the turn itself; never from text matching). Only the plan
/// that followed the answer to a coordinator's question takes the place of the draft that question voided.
pub(super) fn set_plan_in(db: &Connection, item: &str, department: &str, plan: &str) -> io::Result<()> {
    db.execute("UPDATE inbound_items SET plan_id=?3 WHERE id=?1 AND department_id=?2 AND kind='task' AND status='accepted' AND (plan_id IS NULL OR (plan_id IN (SELECT id FROM plans WHERE status='superseded') AND EXISTS(SELECT 1 FROM plan_blockers WHERE plan_id=?3 AND status='resolved')))", params![item, department, plan]).map(|_| ()).map_err(db_err)
}
/// B3: the coordinator's text answer to an accepted item, bounded and without control characters. The latest one wins.
pub(super) fn set_reply_in(db: &Connection, item: &str, department: &str, text: &str) -> io::Result<()> {
    let clean: String = text.chars().filter(|c| !c.is_control() || matches!(c, '\n' | '\t')).take(MAX_REPLY_CHARS).collect();
    db.execute("UPDATE inbound_items SET reply=?3, reply_at=CURRENT_TIMESTAMP WHERE id=?1 AND department_id=?2 AND status='accepted'", params![item, department, clean]).map(|_| ()).map_err(db_err)
}
/// The per-token call rate and pending-proposal limits (0 = off): plain added columns guarded by their existence. A token that existed
/// before keeps what it had (10 calls a minute, 20 pending proposals); new tokens start with both off.
pub(super) fn ensure_limits(db: &Connection) -> io::Result<()> {
    let have: Vec<String> = { let mut q = db.prepare("SELECT name FROM pragma_table_info('inbound_tokens')").map_err(db_err)?; let rows = q.query_map([], |r| r.get(0)).map_err(db_err)?; rows.collect::<rusqlite::Result<_>>().map_err(db_err)? };
    for (name, previous) in [("calls_per_min", 10), ("max_proposals", 20)] {
        if have.iter().any(|h| h == name) { continue; }
        db.execute_batch(&format!("ALTER TABLE inbound_tokens ADD COLUMN {name} INTEGER NOT NULL DEFAULT 0; UPDATE inbound_tokens SET {name}={previous};")).map_err(db_err)?;
    }
    Ok(())
}
const PROPOSALS_DDL: &str = "CREATE TABLE IF NOT EXISTS inbound_proposals (
            id TEXT PRIMARY KEY,
            department_id TEXT NOT NULL REFERENCES departments(id) ON DELETE CASCADE,
            token_id TEXT NOT NULL,
            token_name TEXT NOT NULL,
            kind TEXT NOT NULL CHECK(kind IN ('instructions','skill','flow','move','coordinator','setup')),
            target_id TEXT,
            summary TEXT NOT NULL DEFAULT '',
            payload_json TEXT NOT NULL,
            before_json TEXT NOT NULL DEFAULT 'null',
            base_hash TEXT NOT NULL DEFAULT '',
            status TEXT NOT NULL DEFAULT 'pending' CHECK(status IN ('pending','applying','applied','rejected','expired','stale','failed')),
            error TEXT,
            created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
            decided_at TEXT
        );";

pub(super) fn validate_limits(l: &Limits) -> io::Result<()> {
    if !(0..=MAX_COOLDOWN_SECS).contains(&l.cooldown_secs) || !(1..=MAX_BURST).contains(&l.burst_departments) || !(1..=MAX_BURST).contains(&l.burst_agents)
        || !(0..=HARD_CALLS_PER_MIN as i64).contains(&l.calls_per_min) || !(0..=HARD_PENDING_PROPOSALS).contains(&l.max_proposals) { return Err(code("invalidLimits")); }
    Ok(())
}
/// Sets what a token may do with the configuration and its creation limits (any time; takes effect on the next request).
pub(super) fn set_token_config_in(db: &Connection, id: &str, config: Config, limits: Limits) -> io::Result<TokenView> {
    validate_limits(&limits)?;
    if token_in(db, id)?.revoked_at.is_some() { return Err(code("tokenRevoked")); }
    db.execute("UPDATE inbound_tokens SET config=?2, cooldown_secs=?3, burst_departments=?4, burst_agents=?5, calls_per_min=?6, max_proposals=?7 WHERE id=?1", params![id, config.as_str(), limits.cooldown_secs, limits.burst_departments, limits.burst_agents, limits.calls_per_min, limits.max_proposals]).map_err(db_err)?;
    token_in(db, id)
}
pub(super) fn unix_now() -> i64 { std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0) }

/// Whether the token may create one more `kind` ("department" or "agent") now. "inbound.agentCeiling" / "inbound.departmentCeiling" when the
/// department already holds `MAX_OUTSIDE_AGENTS` outside-created agents (or `MAX_OUTSIDE_DEPARTMENTS` departments exist): always on.
/// "inbound.cooldown: <seconds>" when the token's own cooldown is on, the burst is spent and the cooldown has not passed. Does not change
/// anything: call `record_creation_in` after the creation worked.
pub(super) fn check_creation_in(db: &Connection, who: &Principal, kind: &str, department: Option<&str>, now: i64) -> io::Result<()> {
    if kind == "agent" {
        if let Some(department) = department {
            let n: i64 = db.query_row("SELECT COUNT(*) FROM inbound_created c JOIN agents a ON a.id=c.object_id WHERE c.kind='agent' AND a.department_id=?1", [department], |r| r.get(0)).map_err(db_err)?;
            if n >= MAX_OUTSIDE_AGENTS { return Err(code("agentCeiling")); }
        }
    } else {
        let n: i64 = db.query_row("SELECT COUNT(*) FROM inbound_created c JOIN departments d ON d.id=c.object_id WHERE c.kind='department'", [], |r| r.get(0)).map_err(db_err)?;
        if n >= MAX_OUTSIDE_DEPARTMENTS { return Err(code("departmentCeiling")); }
    }
    let cooldown = who.limits.cooldown_secs;
    if cooldown <= 0 { return Ok(()); }
    let burst = if kind == "department" { who.limits.burst_departments } else { who.limits.burst_agents };
    let row: Option<(i64, i64)> = db.query_row("SELECT used, last_at FROM inbound_budget WHERE token_id=?1 AND kind=?2", params![who.token_id, kind], |r| Ok((r.get(0)?, r.get(1)?))).optional().map_err(db_err)?;
    let (used, last) = match row { Some((used, last)) if now - last < cooldown => (used, last), _ => (0, now) };
    if used >= burst { return Err(io::Error::other(format!("inbound.cooldown: {}", (cooldown - (now - last)).max(1)))); }
    Ok(())
}
/// Remembers a creation: spends one of the burst and keeps who made it (the label "created by <token>").
pub(super) fn record_creation_in(db: &Connection, who: &Principal, kind: &str, object_id: &str, department: Option<&str>, now: i64) -> io::Result<()> {
    if who.limits.cooldown_secs > 0 {
        let row: Option<(i64, i64)> = db.query_row("SELECT used, last_at FROM inbound_budget WHERE token_id=?1 AND kind=?2", params![who.token_id, kind], |r| Ok((r.get(0)?, r.get(1)?))).optional().map_err(db_err)?;
        let used = match row { Some((used, last)) if now - last < who.limits.cooldown_secs => used, _ => 0 };
        db.execute("INSERT INTO inbound_budget(token_id, kind, used, last_at) VALUES(?1,?2,?3,?4) ON CONFLICT(token_id, kind) DO UPDATE SET used=excluded.used, last_at=excluded.last_at", params![who.token_id, kind, used + 1, now]).map_err(db_err)?;
    }
    db.execute("INSERT INTO inbound_created(token_id, token_name, kind, object_id, department_id) VALUES(?1,?2,?3,?4,?5)", params![who.token_id, who.name, kind, object_id, department]).map(|_| ()).map_err(db_err)
}
/// Changes whenever an outside tool created something or the user applied a proposal: lets the UI reload agents and departments by itself.
pub(super) fn config_revision_in(db: &Connection) -> io::Result<i64> {
    db.query_row("SELECT (SELECT COUNT(*) FROM inbound_created) + (SELECT COUNT(*) FROM inbound_proposals WHERE status='applied')", [], |r| r.get(0)).map_err(db_err)
}
/// One short text that changes whenever any agent or department changes in any way the lists show (created, renamed, moved, enabled,
/// instructions, model, flow order, coordinator), whoever made the change: an outside tool, the user in another window, or the engine.
/// The UI watches it with the overview it already polls and reloads its lists when it changes, so nothing needs a manual refresh.
pub(super) fn data_fingerprint_in(db: &Connection) -> io::Result<String> {
    let agents: Option<String> = db.query_row("SELECT group_concat(id||'|'||name||'|'||COALESCE(department_id,'')||'|'||enabled||'|'||COALESCE(flow_position,'')||'|'||COALESCE(flow_stage,'')||'|'||length(instructions)||'|'||COALESCE(default_model,'')||'|'||COALESCE(default_effort,'')||'|'||is_coordinator, ';') FROM (SELECT * FROM agents ORDER BY id)", [], |r| r.get(0)).map_err(db_err)?;
    let departments: Option<String> = db.query_row("SELECT group_concat(id||'|'||name||'|'||coordinator_enabled, ';') FROM (SELECT * FROM departments ORDER BY id)", [], |r| r.get(0)).map_err(db_err)?;
    let revision = config_revision_in(db)?;
    Ok(hash_token(&format!("{}#{}#{revision}", agents.unwrap_or_default(), departments.unwrap_or_default())).chars().take(16).collect())
}
/// What outside tools created in a department (and departments themselves when `department` is None), newest first.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub(super) struct Created { pub token_name: String, pub kind: String, pub object_id: String, pub name: String, pub created_at: String }
pub(super) fn created_in(db: &Connection, department: &str) -> io::Result<Vec<Created>> {
    let mut q = db.prepare("SELECT c.token_name, c.kind, c.object_id, COALESCE(a.name, d.name, ''), c.created_at FROM inbound_created c
        LEFT JOIN agents a ON c.kind='agent' AND a.id=c.object_id LEFT JOIN departments d ON c.kind='department' AND d.id=c.object_id
        WHERE (c.kind='agent' AND a.department_id=?1) OR (c.kind='department' AND c.object_id=?1) ORDER BY c.id DESC LIMIT 50").map_err(db_err)?;
    let rows = q.query_map([department], |r| Ok(Created { token_name: r.get(0)?, kind: r.get(1)?, object_id: r.get(2)?, name: r.get(3)?, created_at: r.get(4)? })).map_err(db_err)?;
    rows.collect::<rusqlite::Result<_>>().map_err(db_err)
}

// ---------------------------------------------------------------------------------------------------------------
// Proposals: changes an outside tool asks for that wait for the user's Apply

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub(super) struct Proposal {
    pub id: String,
    pub department_id: String,
    pub token_id: String,
    pub token_name: String,
    /// instructions, skill, flow or move.
    pub kind: String,
    pub target_id: Option<String>,
    pub summary: String,
    /// What would be written (untrusted text; shown as plain text).
    pub payload: serde_json::Value,
    /// What is there now, kept so the user can compare (and, for instructions, revert).
    pub before: serde_json::Value,
    #[serde(skip)]
    pub base_hash: String,
    /// pending, applying, applied, rejected, expired, stale or failed.
    pub status: String,
    pub error: Option<String>,
    pub created_at: String,
    pub decided_at: Option<String>,
}
const PROPOSAL_COLUMNS: &str = "id, department_id, token_id, token_name, kind, target_id, summary, payload_json, before_json, base_hash, status, error, created_at, decided_at";
fn proposal_row(r: &rusqlite::Row) -> rusqlite::Result<Proposal> {
    let (payload, before): (String, String) = (r.get(7)?, r.get(8)?);
    Ok(Proposal { id: r.get(0)?, department_id: r.get(1)?, token_id: r.get(2)?, token_name: r.get(3)?, kind: r.get(4)?, target_id: r.get(5)?, summary: r.get(6)?,
        payload: serde_json::from_str(&payload).unwrap_or_default(), before: serde_json::from_str(&before).unwrap_or_default(), base_hash: r.get(9)?, status: r.get(10)?, error: r.get(11)?, created_at: r.get(12)?, decided_at: r.get(13)? })
}
pub(super) fn hash_text(text: &str) -> String { hash_token(text) }

pub(super) fn expire_proposals_in(db: &Connection) -> io::Result<usize> {
    db.execute(&format!("UPDATE inbound_proposals SET status='expired', decided_at=CURRENT_TIMESTAMP WHERE status='pending' AND created_at < datetime('now','-{EXPIRE_DAYS} days')"), []).map_err(db_err)
}
/// Stores a PENDING proposal. Refused ("inbound.proposalsFull") when the token already has the token's limit of pending ones (its own, or the hard ceiling).
pub(super) fn insert_proposal_in(db: &Connection, who: &Principal, department: &str, kind: &str, target: Option<&str>, summary: &str, payload: &serde_json::Value, before: &serde_json::Value, base_hash: &str) -> io::Result<Proposal> {
    debug_assert!(PROPOSAL_KINDS.contains(&kind));
    expire_proposals_in(db)?;
    let pending: i64 = db.query_row("SELECT COUNT(*) FROM inbound_proposals WHERE token_id=?1 AND status='pending'", [&who.token_id], |r| r.get(0)).map_err(db_err)?;
    let limit = if who.limits.max_proposals > 0 { who.limits.max_proposals.min(HARD_PENDING_PROPOSALS) } else { HARD_PENDING_PROPOSALS };
    if pending >= limit { return Err(code("proposalsFull")); }
    let id = uuid::Uuid::new_v4().to_string();
    let summary: String = summary.chars().filter(|c| !c.is_control()).take(200).collect();
    db.execute("INSERT INTO inbound_proposals(id, department_id, token_id, token_name, kind, target_id, summary, payload_json, before_json, base_hash) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10)",
        params![id, department, who.token_id, who.name, kind, target, summary, payload.to_string(), before.to_string(), base_hash]).map_err(db_err)?;
    proposal_in(db, &id)
}
pub(super) fn proposal_in(db: &Connection, id: &str) -> io::Result<Proposal> {
    db.query_row(&format!("SELECT {PROPOSAL_COLUMNS} FROM inbound_proposals WHERE id=?1"), [id], proposal_row).optional().map_err(db_err)?.ok_or_else(|| code("notFound"))
}
/// The department's proposals, pending first then the newest decided ones; `token` limits them to one caller's own.
pub(super) fn proposals_in(db: &Connection, department: &str, token: Option<&str>) -> io::Result<Vec<Proposal>> {
    expire_proposals_in(db)?;
    let mut q = db.prepare(&format!("SELECT {PROPOSAL_COLUMNS} FROM inbound_proposals WHERE department_id=?1 AND (?2 IS NULL OR token_id=?2) ORDER BY (status='pending') DESC, created_at DESC, rowid DESC LIMIT {MAX_LISTED}")).map_err(db_err)?;
    let rows = q.query_map(params![department, token], proposal_row).map_err(db_err)?;
    rows.collect::<rusqlite::Result<_>>().map_err(db_err)
}
/// A proposal that THIS token made (so a token never reads another caller's proposals).
pub(super) fn own_proposal_in(db: &Connection, who: &Principal, id: &str) -> io::Result<Proposal> {
    let p = proposal_in(db, id).map_err(|_| code("notFound"))?;
    if p.token_id != who.token_id { return Err(code("notFound")); }
    Ok(p)
}
/// Read-only tray poll. Leave expiration writes and caller details to the Inbox.
pub(super) fn pending_proposal_count_in(db: &Connection) -> rusqlite::Result<usize> {
    let count: i64 = db.query_row(&format!("SELECT COUNT(*) FROM inbound_proposals WHERE status='pending' AND created_at >= datetime('now','-{EXPIRE_DAYS} days')"), [], |row| row.get(0))?;
    usize::try_from(count).map_err(|error| rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Integer, Box::new(error)))
}

/// Pending proposals per department with the callers' names, for the badge and the notification.
pub(super) fn pending_proposals_in(db: &Connection) -> io::Result<Vec<(String, i64, Vec<String>)>> {
    expire_proposals_in(db)?;
    let mut q = db.prepare("SELECT department_id, token_name FROM inbound_proposals WHERE status='pending' ORDER BY created_at, rowid").map_err(db_err)?;
    let rows: Vec<(String, String)> = q.query_map([], |r| Ok((r.get(0)?, r.get(1)?))).map_err(db_err)?.collect::<rusqlite::Result<_>>().map_err(db_err)?;
    let mut out: Vec<(String, i64, Vec<String>)> = Vec::new();
    for (department, name) in rows {
        match out.iter_mut().find(|e| e.0 == department) { Some(e) => { e.1 += 1; if !e.2.contains(&name) { e.2.push(name); } } None => out.push((department, 1, vec![name])) }
    }
    Ok(out)
}
/// First half of applying: pending -> applying, so a second Apply is refused ("inbound.alreadyDecided").
pub(super) fn claim_proposal_in(db: &Connection, id: &str) -> io::Result<Proposal> {
    expire_proposals_in(db)?;
    let p = proposal_in(db, id)?;
    let n = db.execute("UPDATE inbound_proposals SET status='applying' WHERE id=?1 AND status='pending'", [id]).map_err(db_err)?;
    if n != 1 { return Err(code("alreadyDecided")); }
    Ok(Proposal { status: "applying".into(), ..p })
}
/// A claim that could not be applied (the automatic path refused it): back to pending, untouched.
pub(super) fn release_proposal_in(db: &Connection, id: &str) { let _ = db.execute("UPDATE inbound_proposals SET status='pending' WHERE id=?1 AND status='applying'", [id]); }
/// Final state of a claimed or pending proposal: applied, rejected, stale or failed (with the reason).
pub(super) fn finish_proposal_in(db: &Connection, id: &str, status: &str, error: Option<&str>) -> io::Result<Proposal> {
    debug_assert!(matches!(status, "applied" | "rejected" | "stale" | "failed"));
    db.execute("UPDATE inbound_proposals SET status=?2, error=?3, decided_at=CURRENT_TIMESTAMP WHERE id=?1 AND status IN ('pending','applying')", params![id, status, error]).map_err(db_err)?;
    proposal_in(db, id)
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
    fn principal_of(view: &TokenView) -> Principal {
        Principal::tasks_only(view.id.clone(), view.name.clone(), match &view.department_id { Some(d) => Scope::Department(d.clone()), None => Scope::All })
    }
    fn who(db: &Connection, department: &str, name: &str) -> (Principal, String) {
        let (view, secret) = create_token_in(db, department, name).unwrap();
        (principal_of(&view), secret)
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
        assert_eq!(authenticate_in(&db, &secret).unwrap().unwrap().own_department(), Some("d1"));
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
        let item = submit_in(&db, &ana, "d1", Some(" Informe "), "haz el informe\r\ncon cifras", &["resources/a.md".into()]).unwrap();
        assert_eq!((item.status.as_str(), item.title.as_str(), item.text.as_str(), item.token_name.as_str()), ("pending", "Informe", "haz el informe\ncon cifras", "ana-bot"));
        assert_eq!(item.references, ["resources/a.md"]);
        // Nothing started: no plan, no flow, no chat message.
        assert_eq!(db.query_row::<i64, _, _>("SELECT (SELECT COUNT(*) FROM plans)+(SELECT COUNT(*) FROM flows)+(SELECT COUNT(*) FROM messages)", [], |r| r.get(0)).unwrap(), 0);
        // d2 has no coordinator: refused.
        let (zoe, _) = who(&db, "d2", "zoe-bot");
        assert_eq!(err(submit_in(&db, &zoe, "d2", None, "hola", &[])), "inbound.coordinatorOff");
        // A coordinator that is switched off refuses too.
        db.execute("UPDATE departments SET coordinator_enabled=0 WHERE id='d1'", []).unwrap();
        assert_eq!(err(submit_in(&db, &ana, "d1", None, "hola", &[])), "inbound.coordinatorOff");
    }

    #[test]
    fn submissions_are_limited_in_size_content_and_number() {
        let db = database();
        let (ana, _) = who(&db, "d1", "ana-bot");
        assert_eq!(err(submit_in(&db, &ana, "d1", None, "   ", &[])), "inbound.emptyText");
        assert_eq!(err(submit_in(&db, &ana, "d1", None, &"x".repeat(MAX_TEXT_CHARS + 1), &[])), "inbound.tooLong");
        submit_in(&db, &ana, "d1", None, &"x".repeat(MAX_TEXT_CHARS), &[]).unwrap();
        assert_eq!(err(submit_in(&db, &ana, "d1", None, "a\u{0}b", &[])), "inbound.invalidText");
        assert_eq!(err(submit_in(&db, &ana, "d1", None, "ok", &["".into()])), "inbound.invalidReferences");
        assert_eq!(err(submit_in(&db, &ana, "d1", None, "ok", &vec!["a".to_owned(); super::super::chat_refs::MAX_CHECKS + 1])), "inbound.invalidReferences");
        for i in 1..MAX_PENDING { submit_in(&db, &ana, "d1", None, &format!("tarea {i}"), &[]).unwrap(); }
        assert_eq!(err(submit_in(&db, &ana, "d1", None, "una más", &[])), "inbound.inboxFull", "50 pending at most");
        // Decided items do not count.
        let first = items_in(&db, "d1", None).unwrap().remove(0);
        reject_in(&db, &first.id).unwrap();
        submit_in(&db, &ana, "d1", None, "ahora sí", &[]).unwrap();
    }

    #[test]
    fn the_rate_limit_is_per_token_and_slides() {
        let mut limiter = Limiter::new();
        let start = Instant::now();
        for _ in 0..10 { assert!(limiter.allow("a", start, 10)); }
        assert!(!limiter.allow("a", start, 10), "the eleventh in a minute is refused by the token's own limit");
        assert!(limiter.allow("b", start, 10), "another token has its own count");
        assert!(limiter.allow("a", start + RATE_WINDOW, 10), "a minute later it may submit again");
        // Off (0): only the hard ceiling applies, and the user's value can never raise it.
        for _ in 0..HARD_CALLS_PER_MIN { assert!(limiter.allow("c", start, 0)); }
        assert!(!limiter.allow("c", start, 0), "the hard ceiling stops a loop");
        for _ in 0..HARD_CALLS_PER_MIN { assert!(limiter.allow("d", start, 100_000)); }
        assert!(!limiter.allow("d", start, 100_000));
    }

    #[test]
    fn pending_items_expire_after_seven_days() {
        let db = database();
        let (ana, _) = who(&db, "d1", "ana-bot");
        let old = submit_in(&db, &ana, "d1", None, "vieja", &[]).unwrap();
        let fresh = submit_in(&db, &ana, "d1", None, "nueva", &[]).unwrap();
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
        let item = submit_in(&db, &ana, "d1", Some("Informe"), "haz el informe", &[]).unwrap();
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
        let item = submit_in(&db, &ana, "d1", None, "haz el informe", &[]).unwrap();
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
        let x = submit_in(&db, &a, "d1", None, "de uno", &[]).unwrap();
        submit_in(&db, &b, "d1", None, "de dos", &[]).unwrap();
        submit_in(&db, &c, "d2", None, "de tres", &[]).unwrap();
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

    #[test]
    fn existing_tokens_keep_their_old_call_and_proposal_limits_while_new_ones_start_with_them_off() {
        let mut db = database();
        let (old, _) = create_token_in(&db, "d1", "old").unwrap();
        // A database made before the limits were settings: the columns do not exist yet.
        db.execute_batch("ALTER TABLE inbound_tokens DROP COLUMN calls_per_min; ALTER TABLE inbound_tokens DROP COLUMN max_proposals;").unwrap();
        migrate_config(&mut db).unwrap();
        migrate_config(&mut db).unwrap();
        let (new, _) = create_token_in(&db, "d1", "new").unwrap();
        let tokens = list_tokens_in(&db).unwrap();
        let of = |id: &str| { let t = tokens.iter().find(|t| t.id == id).unwrap(); (t.calls_per_min, t.max_proposals) };
        assert_eq!((of(&old.id), of(&new.id)), ((10, 20), (0, 0)));
        let bad = Limits { calls_per_min: 301, ..Limits::default() };
        assert_eq!(set_token_config_in(&db, &new.id, Config::None, bad).unwrap_err().to_string(), "inbound.invalidLimits");
        assert!(set_token_config_in(&db, &new.id, Config::None, Limits { calls_per_min: 300, max_proposals: 500, ..Limits::default() }).is_ok());
    }

    #[test]
    fn old_tokens_migrate_as_single_department_tokens() {
        // A database as schema 14 left it: the tokens table without a scope.
        let mut db = Connection::open_in_memory().unwrap();
        db.execute_batch("PRAGMA foreign_keys=ON; CREATE TABLE departments(id TEXT PRIMARY KEY, name TEXT NOT NULL);
            INSERT INTO departments VALUES('d1','Uno'),('d2','Dos');
            CREATE TABLE inbound_tokens (id TEXT PRIMARY KEY, department_id TEXT NOT NULL REFERENCES departments(id) ON DELETE CASCADE, name TEXT NOT NULL, token_hash TEXT NOT NULL UNIQUE,
                created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP, last_used_at TEXT, revoked_at TEXT);
            INSERT INTO inbound_tokens(id, department_id, name, token_hash, last_used_at) VALUES('t1','d2','old-bot','HASH-PLACEHOLDER','2026-01-01 00:00:00');
            PRAGMA user_version=14;").unwrap();
        let hash = hash_token("shg_fake_placeholder_for_tests");
        db.execute("UPDATE inbound_tokens SET token_hash=?1", [&hash]).unwrap();
        migrate_scope(&mut db).unwrap();
        migrate_scope(&mut db).unwrap();
        let version: i64 = db.pragma_query_value(None, "user_version", |r| r.get(0)).unwrap();
        assert_eq!(version, 15);
        migrate_config(&mut db).unwrap();
        migrate_config(&mut db).unwrap();
        assert_eq!(list_tokens_in(&db).unwrap()[0].config, "none", "an old token gains no configuration access");
        let views = list_tokens_in(&db).unwrap();
        assert_eq!((views[0].scope.as_str(), views[0].department_id.as_deref(), views[0].department_name.as_deref(), views[0].last_used_at.as_deref()), ("department", Some("d2"), Some("Dos"), Some("2026-01-01 00:00:00")));
        let who = authenticate_in(&db, "shg_fake_placeholder_for_tests").unwrap().unwrap();
        assert_eq!(who.scope, Scope::Department("d2".into()), "an old token keeps its one department and gains no reach");
        // Deleting the department still removes its token, as before.
        db.execute("DELETE FROM departments WHERE id='d2'", []).unwrap();
        assert!(list_tokens_in(&db).unwrap().is_empty());
    }

    #[test]
    fn an_all_departments_token_is_its_own_scope_and_rotation_keeps_it() {
        let mut db = database();
        let (view, secret) = create_all_token_in(&db, "everywhere").unwrap();
        assert_eq!((view.scope.as_str(), view.department_id.clone(), view.department_name.clone()), ("all", None, None));
        assert_eq!(authenticate_in(&db, &secret).unwrap().unwrap().scope, Scope::All);
        let (rotated, new_secret) = rotate_token_in(&mut db, &view.id).unwrap();
        assert_eq!(rotated.scope, "all", "rotating never narrows or widens a token");
        assert_eq!(authenticate_in(&db, &new_secret).unwrap().unwrap().scope, Scope::All);
        let (single, single_secret) = create_token_in(&db, "d1", "just-one").unwrap();
        let (rotated, _) = rotate_token_in(&mut db, &single.id).unwrap();
        assert_eq!((rotated.scope.as_str(), rotated.department_id.as_deref()), ("department", Some("d1")));
        assert!(authenticate_in(&db, &single_secret).unwrap().is_none());
        // The database refuses a token that is both.
        assert!(db.execute("INSERT INTO inbound_tokens(id, scope, department_id, name, token_hash) VALUES('x','all','d1','n','h')", []).is_err());
        assert!(db.execute("INSERT INTO inbound_tokens(id, scope, department_id, name, token_hash) VALUES('y','department',NULL,'n','h2')", []).is_err());
    }

    #[test]
    fn a_single_department_token_sees_and_targets_only_its_own_department() {
        let db = database();
        let (ana, _) = who(&db, "d1", "ana-bot");
        assert_eq!(visible_departments_in(&db, &ana).unwrap(), [DepartmentRef { id: "d1".into(), name: "Uno".into() }], "its own department and no other name");
        assert_eq!(resolve_target_in(&db, &ana, None).unwrap(), "d1");
        assert_eq!(resolve_target_in(&db, &ana, Some("")).unwrap(), "d1", "an empty target counts as none");
        assert_eq!(resolve_target_in(&db, &ana, Some("d1")).unwrap(), "d1");
        assert_eq!(resolve_target_in(&db, &ana, Some("Uno")).unwrap(), "d1");
        // Another department, by id or by name, and one that does not exist: the very same refusal, so names cannot be probed.
        for other in ["d2", "Dos", "nope", "uno"] { assert_eq!(err(resolve_target_in(&db, &ana, Some(other))), "inbound.departmentNotAllowed", "{other}"); }
    }

    #[test]
    fn a_version_16_database_gets_the_coordinator_kind_and_keeps_its_proposals() {
        let mut db = Connection::open_in_memory().unwrap();
        db.execute_batch("PRAGMA foreign_keys=ON; CREATE TABLE departments(id TEXT PRIMARY KEY, name TEXT); INSERT INTO departments VALUES('d1','Uno');
            CREATE TABLE inbound_tokens (id TEXT PRIMARY KEY, name TEXT);
            CREATE TABLE inbound_proposals (id TEXT PRIMARY KEY, department_id TEXT NOT NULL REFERENCES departments(id) ON DELETE CASCADE, token_id TEXT NOT NULL, token_name TEXT NOT NULL,
              kind TEXT NOT NULL CHECK(kind IN ('instructions','skill','flow','move')), target_id TEXT, summary TEXT NOT NULL DEFAULT '', payload_json TEXT NOT NULL, before_json TEXT NOT NULL DEFAULT 'null',
              base_hash TEXT NOT NULL DEFAULT '', status TEXT NOT NULL DEFAULT 'pending' CHECK(status IN ('pending','applying','applied','rejected','expired','stale','failed')), error TEXT,
              created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP, decided_at TEXT);
            INSERT INTO inbound_proposals(id,department_id,token_id,token_name,kind,payload_json) VALUES('p1','d1','t','bot','move','{}');
            PRAGMA user_version=16;").unwrap();
        db.execute_batch("ALTER TABLE inbound_tokens ADD COLUMN config TEXT NOT NULL DEFAULT 'none'; ALTER TABLE inbound_tokens ADD COLUMN cooldown_secs INTEGER NOT NULL DEFAULT 0; ALTER TABLE inbound_tokens ADD COLUMN burst_departments INTEGER NOT NULL DEFAULT 1; ALTER TABLE inbound_tokens ADD COLUMN burst_agents INTEGER NOT NULL DEFAULT 1;").unwrap();
        migrate_config(&mut db).unwrap();
        migrate_config(&mut db).unwrap();
        assert_eq!(db.query_row::<i64,_,_>("SELECT COUNT(*) FROM inbound_proposals WHERE id='p1'", [], |r| r.get(0)).unwrap(), 1);
        db.execute("INSERT INTO inbound_proposals(id,department_id,token_id,token_name,kind,payload_json) VALUES('p2','d1','t','bot','coordinator','{}')", []).unwrap();
        assert_eq!(db.pragma_query_value::<i64,_>(None, "user_version", |r| r.get(0)).unwrap(), 17);
    }

    #[test]
    fn an_all_departments_token_lists_every_department_and_must_choose_one() {
        let db = database();
        let (view, _) = create_all_token_in(&db, "everywhere").unwrap();
        let all = Principal::tasks_only(view.id, view.name, Scope::All);
        assert_eq!(visible_departments_in(&db, &all).unwrap().iter().map(|d| (d.id.as_str(), d.name.as_str())).collect::<Vec<_>>(), [("default", "Default department"), ("d1", "Uno"), ("d2", "Dos")]);
        assert_eq!(resolve_target_in(&db, &all, Some("d2")).unwrap(), "d2");
        assert_eq!(resolve_target_in(&db, &all, Some("Dos")).unwrap(), "d2");
        assert_eq!(err(resolve_target_in(&db, &all, None)), "inbound.targetRequired", "with several departments the target is required");
        assert_eq!(err(resolve_target_in(&db, &all, Some("Tres"))), "inbound.unknownDepartment");
        assert_eq!(err(resolve_target_in(&db, &all, Some("dos"))), "inbound.unknownDepartment", "names must match exactly");
        // It submits where it chooses; the item records that department.
        db.execute_batch("UPDATE agents SET is_coordinator=1 WHERE id='z'; UPDATE departments SET coordinator_enabled=1 WHERE id='d2';").unwrap();
        let item = submit_in(&db, &all, "d2", None, "para dos", &[]).unwrap();
        assert_eq!(item.department_id, "d2");
        assert_eq!(own_work_department_in(&db, &all, &item.id).unwrap().as_deref(), Some("d2"));
        let other = Principal::tasks_only("someone-else".into(), "x".into(), Scope::All);
        assert_eq!(own_work_department_in(&db, &other, &item.id).unwrap(), None, "another token cannot follow this item");
        // With exactly one department there is nothing to choose.
        db.execute_batch("PRAGMA foreign_keys=OFF; DELETE FROM departments WHERE id IN ('d2','default');").unwrap();
        assert_eq!(resolve_target_in(&db, &all, None).unwrap(), "d1");
    }
}
