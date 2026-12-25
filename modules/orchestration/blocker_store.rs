//! Blockers of the planning coordinator: a request that cannot be planned yet because something INDISPENSABLE is missing.
//!
//! The coordinator declares one from its own planning turn with a structured tool (`declare_blocker`); no text is ever searched for
//! keywords and no extra model call is made.
//!
//! It holds ITS request and nothing else: a department can have several, one per request, and other requests go on. A blocked request has no
//! plan at all (asking voids the draft it had), so there is nothing of it to approve or start. A new plan passes through `admit_in`, which
//! decides whose it is:
//! - a turn that comes from a queue entry or an Inbox item works for that one: it is held only by a question about the same entry or item;
//! - a turn the user typed belongs to the pending requests ("plan.blocked") unless the coordinator says, with a field of its tool, that the
//!   message is an independent request. That is the model's word, so such a plan always waits for the user's click;
//! - the turn that recorded the answer plans the request that waited, and that plan always waits for the user's click too (`manual_in`).
//! A flow without a plan (planning off) has no coordinator to tell whose it is, and comparing words cannot: while questions wait, the user says
//! it is a separate request, naming the questions they saw ("plan.needsChoice" otherwise, `direct_guard_in`). Answering is for the coordinator.
//! There is no limit of pending questions: one would stop requests that have nothing to do with them. Screens and prompts shorten the list.
//!
//! It is NOT an approval (nothing to approve yet), NOT a warning (those go in the plan's assumptions and risks) and NOT a failure of a
//! run (nothing ran). It ends in one of two ways, and the first one wins:
//! - `resolved`: a LATER planning turn the user started calls `resolve_blocker` with the user's own words. The engine checks the words
//!   were really written after the question and are more than "go ahead" or a question; what they mean is the coordinator's judgement. The
//!   answer is only recorded then: the question closes in the transaction that saves the plan, so a turn that ends (or dies) in between
//!   leaves the request waiting, never loose;
//! - `cancelled`: the user pressed "Cancel request". It never starts anything, and the turn that was running cannot propose any more.
//!
//! The table is guarded by its own existence (`ensure`), NOT a schema version: an older build opens the database and never reads it.
//! Errors the UI shows carry a stable `plan.*` code.
use rusqlite::{Connection, OptionalExtension, params};
use serde::Deserialize;
use serde_json::{Value, json};
use std::io;

/// Longest text of each field (characters).
pub(super) const MAX_TEXT_CHARS: usize = 600;
/// Longest resolution and quote kept (characters).
const MAX_RESOLUTION_CHARS: usize = 1200;

fn code(c: &str) -> io::Error { io::Error::other(format!("plan.{c}")) }
fn db_err(e: rusqlite::Error) -> io::Error { io::Error::other(e) }
fn invalid(why: impl AsRef<str>) -> io::Error { io::Error::other(format!("plan.invalidBlocker: {}", why.as_ref())) }

/// What the engine knows about the planning turn that uses the tools (never written by the model).
#[derive(Debug, Clone, Default)]
pub(super) struct TurnRef {
    pub id: String,
    /// The questions that were pending when the turn started.
    pub blockers: Vec<String>,
    /// The plan the department showed before the turn (id, revision): a draft that is not this one was made by the turn.
    pub before: Option<(String, i64)>,
    /// Where the request came from, so the answer can be linked back to it: its task-queue entry or its Inbox item, and whether its plan
    /// has to wait for the person even with Auto-start on because an outside tool queued it.
    pub queue_entry: Option<String>,
    pub inbound_item: Option<String>,
    pub hold_plan: bool,
}
impl TurnRef {
    /// It works for a queue entry or an Inbox item, not for a message typed in the chat.
    pub(super) fn own_origin(&self) -> bool { self.queue_entry.is_some() || self.inbound_item.is_some() }
}

#[derive(Debug, Clone, PartialEq)]
pub(super) struct Blocker {
    pub id: String,
    pub department_id: String,
    pub conversation_id: String,
    /// pending, resolved, cancelled.
    pub status: String,
    /// Goes up when the coordinator asks something different while it is still pending.
    pub revision: i64,
    pub reason: String,
    pub question: String,
    pub needed: String,
    /// The request that waits.
    pub request: String,
    pub mode: String,
    pub language: String,
    pub references: Vec<String>,
    pub agent_id: String,
    pub agent_name: String,
    /// The last turn that asked, and the newest chat message at that moment (the answer has to come after it).
    pub turn_id: String,
    pub asked_after: i64,
    /// The turn that recorded the user's answer and the answer. While it is still `pending` no plan has followed it yet.
    pub resolved_turn: Option<String>,
    pub resolution: Option<String>,
    pub queue_entry: Option<String>,
    pub inbound_item: Option<String>,
    /// The plan that followed the answer (`resolved` only).
    pub plan_id: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}
impl Blocker {
    /// What the UI (and the coordinator's prompt) gets.
    pub(super) fn view(&self) -> Value {
        json!({"id": self.id, "status": self.status, "revision": self.revision, "conversationId": self.conversation_id, "reason": self.reason, "question": self.question, "needed": self.needed,
            "request": self.request, "mode": self.mode, "agentName": self.agent_name, "answered": self.resolution.is_some(), "createdAt": self.created_at, "updatedAt": self.updated_at})
    }
}

pub(super) fn ensure(db: &Connection) -> io::Result<()> {
    db.execute_batch("CREATE TABLE IF NOT EXISTS plan_blockers (
            id TEXT PRIMARY KEY,
            department_id TEXT NOT NULL REFERENCES departments(id) ON DELETE CASCADE,
            conversation_id TEXT NOT NULL,
            status TEXT NOT NULL CHECK(status IN ('pending','resolved','cancelled')),
            revision INTEGER NOT NULL DEFAULT 1,
            reason TEXT NOT NULL,
            question TEXT NOT NULL,
            needed TEXT NOT NULL,
            request TEXT NOT NULL,
            mode TEXT NOT NULL,
            language TEXT NOT NULL,
            refs TEXT NOT NULL DEFAULT '[]',
            agent_id TEXT NOT NULL,
            agent_name TEXT NOT NULL,
            turn_id TEXT NOT NULL,
            asked_after INTEGER NOT NULL DEFAULT 0,
            resolved_turn TEXT,
            resolution TEXT,
            quote TEXT,
            queue_entry TEXT,
            inbound_item TEXT,
            plan_id TEXT,
            created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
            updated_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
        );
        CREATE INDEX IF NOT EXISTS plan_blockers_by_department ON plan_blockers(department_id, status);
        -- Plans that wait for the user's click even with Auto-start on, and why ('clarified', 'independent').
        CREATE TABLE IF NOT EXISTS plan_manual (plan_id TEXT PRIMARY KEY, reason TEXT NOT NULL);
        -- An earlier build of this feature allowed one question per department.
        DROP INDEX IF EXISTS plan_blockers_one_pending;").map_err(db_err)?;
    let has: bool = db.query_row("SELECT EXISTS(SELECT 1 FROM pragma_table_info('plan_blockers') WHERE name='plan_id')", [], |r| r.get(0)).map_err(db_err)?;
    if !has { db.execute_batch("ALTER TABLE plan_blockers ADD COLUMN plan_id TEXT;").map_err(db_err)?; }
    Ok(())
}
/// A database that never had the table has no blockers (the stores' own small test databases, for example).
fn exists(db: &Connection) -> io::Result<bool> { has_table(db, "plan_blockers") }
fn has_table(db: &Connection, name: &str) -> io::Result<bool> {
    db.query_row("SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name=?1)", [name], |r| r.get(0)).map_err(db_err)
}

const COLUMNS: &str = "b.id, b.department_id, b.conversation_id, b.status, b.revision, b.reason, b.question, b.needed, b.request, b.mode, b.language, b.refs, b.agent_id, b.agent_name, b.turn_id, b.asked_after, b.resolution, b.queue_entry, b.inbound_item, b.plan_id, b.created_at, b.updated_at, b.resolved_turn";
/// A blocker whose chat is in the trash blocks nothing (the user could neither read nor answer it there).
const VISIBLE: &str = "EXISTS(SELECT 1 FROM conversations c WHERE c.id=b.conversation_id AND c.deleted_at IS NULL)";
fn row(r: &rusqlite::Row) -> rusqlite::Result<Blocker> {
    Ok(Blocker { id: r.get(0)?, department_id: r.get(1)?, conversation_id: r.get(2)?, status: r.get(3)?, revision: r.get(4)?, reason: r.get(5)?, question: r.get(6)?, needed: r.get(7)?, request: r.get(8)?, mode: r.get(9)?, language: r.get(10)?,
        references: serde_json::from_str(&r.get::<_, String>(11)?).unwrap_or_default(), agent_id: r.get(12)?, agent_name: r.get(13)?, turn_id: r.get(14)?, asked_after: r.get(15)?, resolution: r.get(16)?,
        queue_entry: r.get(17)?, inbound_item: r.get(18)?, plan_id: r.get(19)?, created_at: r.get(20)?, updated_at: r.get(21)?, resolved_turn: r.get(22)? })
}
fn find(db: &Connection, filter: &str, args: impl rusqlite::Params) -> io::Result<Option<Blocker>> {
    if !exists(db)? { return Ok(None); }
    db.query_row(&format!("SELECT {COLUMNS} FROM plan_blockers b WHERE {filter} ORDER BY b.rowid DESC LIMIT 1"), args, row).optional().map_err(db_err)
}

/// The questions the department's coordinator is waiting an answer for, oldest first.
pub(super) fn pending_in(db: &Connection, department: &str) -> io::Result<Vec<Blocker>> { Ok(all_pending_in(db)?.into_iter().filter(|b| b.department_id == department).collect()) }
/// Those of every department (status of all departments, desktop notices).
pub(super) fn all_pending_in(db: &Connection) -> io::Result<Vec<Blocker>> {
    if !exists(db)? { return Ok(Vec::new()); }
    let mut q = db.prepare(&format!("SELECT {COLUMNS} FROM plan_blockers b WHERE b.status='pending' AND {VISIBLE} ORDER BY b.rowid")).map_err(db_err)?;
    let rows = q.query_map([], row).map_err(db_err)?;
    rows.collect::<rusqlite::Result<_>>().map_err(db_err)
}
/// The latest blocker of an Inbox item (for the tool that sent it) or of a task-queue entry (also one whose chat is in the trash: the entry
/// keeps waiting, it is never sent again).
pub(super) fn of_item_in(db: &Connection, item: &str) -> io::Result<Option<Blocker>> { find(db, &format!("b.inbound_item=?1 AND {VISIBLE}"), [item]) }
pub(super) fn of_entry_in(db: &Connection, entry: &str) -> io::Result<Option<Blocker>> { find(db, "b.queue_entry=?1", [entry]) }
/// The question this turn recorded the answer of (`pending`: its plan does not exist yet; `resolved`: this turn's plan closed it).
pub(super) fn answered_by_in(db: &Connection, turn: &str) -> io::Result<Option<Blocker>> { if turn.is_empty() { Ok(None) } else { find(db, "b.resolved_turn=?1 AND b.status IN ('pending','resolved')", [turn]) } }
/// Whether the user cancelled, while this turn ran, the request it asked about or was resuming: nothing it proposes afterwards may be kept or started.
pub(super) fn cancelled_during_in(db: &Connection, turn: &TurnRef) -> io::Result<bool> {
    if turn.id.is_empty() { return Ok(false); }
    Ok(find(db, "b.status='cancelled' AND (b.resolved_turn=?1 OR b.turn_id=?1)", [&turn.id])?.is_some())
}

// ---------------------------------------------------------------------------------------------------------------
// Whose plan it is

/// The request an outside tool's follow-up follows; None when the turn is not one.
fn followed_in(db: &Connection, turn: &TurnRef) -> io::Result<Option<String>> {
    match &turn.inbound_item {
        Some(item) if has_table(db, "inbound_items")? => Ok(db.query_row("SELECT parent_id FROM inbound_items WHERE id=?1 AND kind='followup'", [item], |r| r.get::<_, Option<String>>(0)).optional().map_err(db_err)?.map(Option::unwrap_or_default)),
        _ => Ok(None),
    }
}
/// The turn is a request of its own: a queue entry or a new Inbox item. A follow-up is about a request that already exists, like a typed message may be.
pub(super) fn separate_in(db: &Connection, turn: &TurnRef) -> io::Result<bool> { Ok(turn.own_origin() && followed_in(db, turn)?.is_none()) }
/// The Inbox item whose request the turn works for: for a follow-up, the one it follows, so every question about a request is linked to the same item.
fn root_item_in(db: &Connection, turn: &TurnRef) -> io::Result<Option<String>> {
    Ok(followed_in(db, turn)?.filter(|parent| !parent.is_empty()).or_else(|| turn.inbound_item.clone()))
}
/// The question about the entry or item a turn works for, or about the request its follow-up follows.
fn of_origin_in(db: &Connection, turn: &TurnRef, pending: &[Blocker]) -> io::Result<Option<Blocker>> {
    let root = root_item_in(db, turn)?;
    let same = |mine: &Option<String>, its: &Option<String>| mine.is_some() && mine == its;
    Ok(pending.iter().find(|b| same(&turn.queue_entry, &b.queue_entry) || same(&root, &b.inbound_item)).cloned())
}
/// An outside tool's follow-up of a request whose last question the user cancelled instead of answering.
fn reopens_in(db: &Connection, turn: &TurnRef) -> io::Result<bool> {
    if followed_in(db, turn)?.is_none() { return Ok(false); }
    let Some(root) = root_item_in(db, turn)? else { return Ok(false) };
    Ok(find(db, "b.inbound_item=?1", [&root])?.is_some_and(|b| b.status == "cancelled"))
}
/// The queue entry or Inbox item of this turn is itself waiting for the user's answer.
pub(super) fn holds_origin_in(db: &Connection, department: &str, turn: &TurnRef) -> io::Result<bool> { Ok(of_origin_in(db, turn, &pending_in(db, department)?)?.is_some()) }
/// The user dropped, while this turn ran, one of the requests that waited when it started.
fn dropped_since_in(db: &Connection, turn: &TurnRef) -> io::Result<bool> {
    for id in &turn.blockers { if find(db, "b.id=?1 AND b.status='cancelled'", [id])?.is_some() { return Ok(true); } }
    Ok(false)
}

/// Whose request a new plan is for.
#[derive(Debug, PartialEq)]
pub(super) enum Admission {
    /// Nothing holds it: the ordinary approval or Auto-start.
    Free,
    /// The request of this question, with the answer the turn recorded.
    Resumes(String),
    /// Another request, on the coordinator's word.
    Independent,
    /// A request the user had cancelled, brought back by an outside tool's follow-up.
    Reopened,
}
/// The barrier of a plan. `message`: what the user wrote in this turn; `independent`: the coordinator says it is not about the requests that wait.
/// "plan.blocked" when the plan would be of a request that waits, "plan.blockerCancelled" when it would be of one the user dropped.
pub(super) fn admit_in(db: &Connection, department: &str, turn: &TurnRef, message: &str, independent: bool) -> io::Result<Admission> {
    if cancelled_during_in(db, turn)? { return Err(code("blockerCancelled")); }
    let pending = pending_in(db, department)?;
    if !turn.id.is_empty() {
        if let Some(b) = pending.iter().find(|b| b.resolved_turn.as_deref() == Some(turn.id.as_str())) { return Ok(Admission::Resumes(b.id.clone())); }
        if pending.iter().any(|b| b.turn_id == turn.id) { return Err(code("blocked")); }
    }
    if turn.own_origin() { return if of_origin_in(db, turn, &pending)?.is_some() { Err(code("blocked")) } else if reopens_in(db, turn)? { Ok(Admission::Reopened) } else { Ok(Admission::Free) }; }
    // A plan that is not declared independent could be the one of a request just dropped.
    let dropped = dropped_since_in(db, turn)?;
    if pending.is_empty() && !dropped { return Ok(Admission::Free); }
    if independent && !only_go_ahead(&typed(message)) { return Ok(Admission::Independent); }
    Err(code(if pending.is_empty() { "blockerCancelled" } else { "blocked" }))
}
/// The plan of an answered request exists: the question closes with it, in the same transaction.
pub(super) fn close_in(db: &Connection, id: &str, plan: &str) -> io::Result<()> {
    let changed = db.execute("UPDATE plan_blockers SET status='resolved', plan_id=?2, updated_at=CURRENT_TIMESTAMP WHERE id=?1 AND status='pending'", [id, plan]).map_err(db_err)?;
    if changed == 1 { Ok(()) } else { Err(code("blockerClosed")) }
}
/// Marks a plan that only the user's click may start, and why.
pub(super) fn set_manual_in(db: &Connection, plan: &str, reason: &str) -> io::Result<()> {
    db.execute("INSERT OR REPLACE INTO plan_manual(plan_id, reason) VALUES(?1,?2)", [plan, reason]).map_err(db_err)?;
    Ok(())
}
/// Why the plan waits for the user's click even with Auto-start on, if it does.
pub(super) fn manual_in(db: &Connection, plan: &str) -> io::Result<Option<String>> {
    if !has_table(db, "plan_manual")? { return Ok(None); }
    db.query_row("SELECT reason FROM plan_manual WHERE plan_id=?1", [plan], |r| r.get(0)).optional().map_err(db_err)
}
/// The barrier of a flow without a plan: the message goes straight to the agents and nobody judges what it means. `separate_from`: the questions
/// the user saw when they said this is a separate request. One that is not there (nothing was said, or it was asked meanwhile) gives
/// "plan.needsChoice". A bare "go ahead" or the very request that waits cannot be a separate one ("plan.blocked").
pub(super) fn direct_guard_in(db: &Connection, department: &str, request: &str, separate_from: &[String]) -> io::Result<()> {
    let pending = pending_in(db, department)?;
    if pending.iter().any(|b| !separate_from.contains(&b.id)) { return Err(code("needsChoice")); }
    if !pending.is_empty() && (only_go_ahead(&typed(request)) || pending.iter().any(|b| normal(&typed(&b.request)) == normal(&typed(request)))) { return Err(code("blocked")); }
    Ok(())
}
/// The user took the queue entry out: its question goes with it.
pub(super) fn drop_entry_in(db: &Connection, entry: &str) -> io::Result<()> {
    if exists(db)? { db.execute("UPDATE plan_blockers SET status='cancelled', updated_at=CURRENT_TIMESTAMP WHERE queue_entry=?1 AND status='pending'", [entry]).map_err(db_err)?; }
    Ok(())
}

fn clean(text: &str) -> String { text.chars().filter(|c| !c.is_control() || matches!(c, '\n' | '\t')).collect::<String>().trim().to_owned() }
fn field(label: &str, text: &str, max: usize) -> io::Result<String> {
    let text = clean(text);
    if text.is_empty() { return Err(invalid(format!("\"{label}\" is required"))); }
    if text.chars().count() > max { return Err(invalid(format!("\"{label}\" is longer than {max} characters"))); }
    Ok(text)
}
fn union(a: &[String], b: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for r in a.iter().chain(b) { if !out.contains(r) && out.len() < super::chat_refs::MAX_CHECKS { out.push(r.clone()); } }
    out
}

/// What the coordinator writes in `declare_blocker`.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub(super) struct Ask {
    pub reason: String,
    pub question: String,
    pub needed: String,
    /// The user's whole request as agreed so far; empty: the message this turn answers.
    pub request: String,
    /// With other questions pending, in a turn the user typed: the one this changes, or that this is about another request.
    #[serde(alias = "blockerId")] pub blocker_id: String,
    #[serde(alias = "independentRequest")] pub independent_request: bool,
    /// With a draft waiting for the user: whether the question is about that same request (the draft is void then).
    #[serde(alias = "aboutDraft")] pub about_draft: Option<bool>,
}
/// The turn that asks.
pub(super) struct Declare<'a> { pub department: &'a str, pub conversation: &'a str, pub request: &'a str, pub mode: &'a str, pub language: &'a str, pub references: &'a [String], pub turn: &'a TurnRef, pub ask: &'a Ask }

/// The pending question this declaration changes; None: it is about another request.
fn target_in(db: &Connection, pending: Vec<Blocker>, d: &Declare) -> io::Result<Option<Blocker>> {
    if let Some(at) = pending.iter().position(|b| b.turn_id == d.turn.id || b.resolved_turn.as_deref() == Some(d.turn.id.as_str())) { return Ok(pending.into_iter().nth(at)); }
    if d.turn.own_origin() { return of_origin_in(db, d.turn, &pending); }
    let id = d.ask.blocker_id.trim();
    if !id.is_empty() { return pending.into_iter().find(|b| b.id == id).map(Some).ok_or_else(|| code("blockerNotFound")); }
    if d.ask.independent_request { return Ok(None); }
    if dropped_since_in(db, d.turn)? { return Err(code("blockerCancelled")); }
    if pending.is_empty() { return Ok(None); }
    Err(invalid("another request already waits for an answer: give its \"blocker_id\" to change that question, or set \"independent_request\" to true when this is about a different request"))
}
/// The queue entry and the Inbox item a draft was made for, so a question about it can be linked back to them.
fn origin_of_plan(db: &Connection, plan: &str) -> io::Result<(Option<String>, Option<String>)> {
    let one = |table: &str, sql: &str| -> io::Result<Option<String>> { if has_table(db, table)? { db.query_row(sql, [plan], |r| r.get(0)).optional().map_err(db_err) } else { Ok(None) } };
    Ok((one("task_queue", "SELECT id FROM task_queue WHERE plan_id=?1 AND state IN ('pending','active') LIMIT 1")?, one("inbound_items", "SELECT id FROM inbound_items WHERE plan_id=?1 ORDER BY rowid DESC LIMIT 1")?))
}

/// Saves the question, which holds its request. Asking again about the same request updates the question (one per request). The blocked request
/// is left without a plan: a draft THIS turn made before asking, and the draft that waited when the question is about it, become `superseded`;
/// their ids are returned (their files are rewritten). Any other draft stays as it is. Refused when the user cancelled the request meanwhile.
/// The original Inbox item a plan belongs to, also when a follow-up of it drafted the plan.
fn root_of_plan_in(db: &Connection, plan: &str) -> io::Result<Option<String>> {
    match origin_of_plan(db, plan)?.1 { Some(item) => root_item_in(db, &TurnRef { inbound_item: Some(item), ..Default::default() }), None => Ok(None) }
}
pub(super) fn declare_in(db: &mut Connection, d: &Declare) -> io::Result<(Blocker, Vec<String>)> {
    let (reason, question, needed) = (field("reason", &d.ask.reason, MAX_TEXT_CHARS)?, field("question", &d.ask.question, MAX_TEXT_CHARS)?, field("needed", &d.ask.needed, MAX_TEXT_CHARS)?);
    if d.turn.id.is_empty() || !matches!(d.mode, "simulated" | "live") || !matches!(d.language, "es" | "en") { return Err(code("invalidRequest")); }
    let own = clean(&d.ask.request);
    let fits = |text: String| if text.is_empty() || text.len() > super::flow_store::MAX_REQUEST_BYTES { Err(invalid(format!("\"request\" is at most {} bytes", super::flow_store::MAX_REQUEST_BYTES))) } else { Ok(text) };
    let tx = db.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate).map_err(db_err)?;
    let general: bool = tx.query_row("SELECT EXISTS(SELECT 1 FROM conversations WHERE id=?1 AND department_id=?2 AND kind='general' AND deleted_at IS NULL)", params![d.conversation, d.department], |r| r.get(0)).map_err(db_err)?;
    if !general { return Err(io::Error::other("flow.invalidConversation")); }
    let agent = super::plan_store::coordinator_in(&tx, d.department)?.ok_or_else(|| code("noCoordinator"))?;
    if cancelled_during_in(&tx, d.turn)? { return Err(code("blockerCancelled")); }
    // The newest message now: only what the user writes after this question can answer it.
    let asked_after: i64 = tx.query_row("SELECT COALESCE(MAX(rowid),0) FROM messages", [], |r| r.get(0)).map_err(db_err)?;
    let drafts: Vec<(String, i64, String)> = {
        let mut q = tx.prepare("SELECT id, revision, request FROM plans WHERE department_id=?1 AND status='draft'").map_err(db_err)?;
        let rows = q.query_map([d.department], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).map_err(db_err)?;
        rows.collect::<rusqlite::Result<_>>().map_err(db_err)?
    };
    let (earlier, made): (Vec<_>, Vec<_>) = drafts.into_iter().partition(|p| d.turn.before.as_ref().is_some_and(|b| b.0 == p.0 && b.1 == p.1));
    let mut dropped: Vec<String> = made.into_iter().map(|p| p.0).collect();
    let pending = pending_in(&tx, d.department)?;
    let id = match target_in(&tx, pending, d)? {
        Some(old) => {
            let changed = old.question != question || old.needed != needed || old.reason != reason;
            // The turn recorded an answer and found that something else is missing: the request goes on waiting, now with that answer in it.
            let answered = old.resolved_turn.as_deref() == Some(d.turn.id.as_str());
            let request = if !own.is_empty() && answered { fits(own)? } else if answered { combined(&old, d.request).unwrap_or(old.request.clone()) } else { old.request.clone() };
            tx.execute("UPDATE plan_blockers SET reason=?2, question=?3, needed=?4, revision=revision+?5, turn_id=?6, asked_after=?7, refs=?8, request=?9, resolved_turn=NULL, resolution=NULL, quote=NULL, updated_at=CURRENT_TIMESTAMP WHERE id=?1 AND status='pending'",
                params![old.id, reason, question, needed, changed as i64, d.turn.id, asked_after, json!(union(&old.references, d.references)).to_string(), request]).map_err(db_err)?;
            old.id
        }
        None => {
            // A queue entry or an Inbox item is a request of its own, and a follow-up may only withdraw a draft of the request it follows, whatever the
            // coordinator says: its text comes from an outside tool. For a typed message only the coordinator can tell whose the draft is.
            let foreign = match earlier.first() {
                Some(draft) if followed_in(&tx, d.turn)?.is_some() => { let owner = root_of_plan_in(&tx, &draft.0)?; owner.is_none() || owner != root_item_in(&tx, d.turn)? },
                _ => false,
            };
            let separate = separate_in(&tx, d.turn)? || foreign;
            let about = match earlier.first() {
                None => None,
                Some(_) if separate => None,
                Some(draft) => match d.ask.about_draft {
                    Some(true) => Some(draft),
                    Some(false) => None,
                    None => return Err(invalid("a draft plan is waiting for the user: set \"about_draft\" to true when the question is about that same request (the draft is withdrawn and a new plan follows the answer) or to false when it is about a different one (the draft stays)")),
                },
            };
            let (queue_entry, inbound_item) = match about { Some(draft) => { (origin_of_plan(&tx, &draft.0)?.0, root_of_plan_in(&tx, &draft.0)?.or(root_item_in(&tx, d.turn)?)) } None => (d.turn.queue_entry.clone(), root_item_in(&tx, d.turn)?) };
            let request = fits(match about {
                _ if !own.is_empty() => own,
                Some(draft) => format!("{}\n\n{}", draft.2, clean(d.request)),
                None => clean(d.request),
            })?;
            if let Some(draft) = about { dropped.push(draft.0.clone()); }
            let id = uuid::Uuid::new_v4().to_string();
            tx.execute("INSERT INTO plan_blockers(id, department_id, conversation_id, status, reason, question, needed, request, mode, language, refs, agent_id, agent_name, turn_id, asked_after, queue_entry, inbound_item)
                VALUES(?1,?2,?3,'pending',?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16)",
                params![id, d.department, d.conversation, reason, question, needed, request, d.mode, d.language, json!(d.references).to_string(), agent.id, agent.name, d.turn.id, asked_after, queue_entry, inbound_item]).map_err(db_err)?;
            id
        }
    };
    for plan in &dropped { tx.execute("UPDATE plans SET status='superseded', updated_at=CURRENT_TIMESTAMP WHERE id=?1 AND status='draft'", [plan]).map_err(db_err)?; }
    let blocker = find(&tx, "b.id=?1", [&id])?.ok_or_else(|| code("blockerNotFound"))?;
    tx.commit().map_err(db_err)?;
    Ok((blocker, dropped))
}

/// The original request together with the answer, when it fits what a plan may carry.
pub(super) fn combined(blocker: &Blocker, answer: &str) -> Option<String> {
    let label = if blocker.language == "en" { "Clarification from the user" } else { "Aclaración del usuario" };
    Some(format!("{}\n\n{label}: {}", blocker.request, answer.trim())).filter(|t| t.len() <= super::flow_store::MAX_REQUEST_BYTES)
}

// ---------------------------------------------------------------------------------------------------------------
// The answer

/// Words that only tell the coordinator to go on: alone they carry no information and decide nothing. "Yes" and "no" are not here because a
/// question may really be answered with them.
const GO_AHEAD: &[&str] = &["dale", "ok", "okay", "oki", "vale", "adelante", "sigue", "seguir", "continua", "continúa", "continuar", "hazlo", "procede", "empieza", "ejecuta", "ejecútalo", "ejecutalo", "listo", "bueno", "bien", "perfecto", "porfa", "por", "favor", "pues", "ya",
    "go", "ahead", "proceed", "continue", "do", "it", "start", "run", "please", "sure", "fine", "great", "just", "now", "then"];
fn normal(text: &str) -> String { text.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase() }
/// The words the user wrote, without the lines that quote somebody else ("> …"): the answer button puts the coordinator's own question there.
pub(super) fn typed(message: &str) -> String { message.lines().filter(|l| !l.trim_start().starts_with('>')).collect::<Vec<_>>().join("\n") }
/// Nothing but "go ahead" (or no words at all).
pub(super) fn only_go_ahead(text: &str) -> bool {
    text.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).all(|w| GO_AHEAD.contains(&w))
}
/// The sentences of a message that say something: neither a question nor a bare "go ahead".
fn statements(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    for line in text.lines() {
        let mut sentence = String::new();
        let mut chars = line.chars().peekable();
        while let Some(c) = chars.next() {
            sentence.push(c);
            // A dot inside "res/game.tscn" or "3.5" does not end a sentence.
            if matches!(c, '.' | '!' | '?' | ';') && chars.peek().is_none_or(|n| n.is_whitespace()) { out.push(std::mem::take(&mut sentence)); }
        }
        out.push(sentence);
    }
    out.into_iter().map(|s| normal(&s)).filter(|s| !s.ends_with('?') && !only_go_ahead(s)).collect()
}
/// `needle` appears in `text` as whole words.
fn has_words(text: &str, needle: &str) -> bool {
    !needle.is_empty() && text.match_indices(needle).any(|(at, _)| {
        let (before, after) = (text[..at].chars().next_back(), text[at + needle.len()..].chars().next());
        let edge = |outer: Option<char>, inner: Option<char>| !(outer.is_some_and(char::is_alphanumeric) && inner.is_some_and(char::is_alphanumeric));
        edge(before, needle.chars().next()) && edge(after, needle.chars().next_back())
    })
}
/// Whether `quote` is something the user really stated in `message`: their words, and not just a question or a "go ahead".
pub(super) fn states(message: &str, quote: &str) -> bool {
    let message = typed(message);
    if !has_words(&normal(&message), &normal(quote)) { return false; }
    let said = statements(&message);
    statements(quote).iter().any(|q| said.iter().any(|s| has_words(s, q) || has_words(q, s)))
}

/// What the coordinator writes in `resolve_blocker` (its `paths` are checked before, against the folders of the department).
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub(super) struct Answer {
    #[serde(alias = "blockerId")] pub blocker_id: String,
    pub resolution: String,
    pub quote: String,
    pub paths: Vec<String>,
}

/// Records the user's answer to a pending question; the question closes when the plan that follows is saved. `conversation` is the shared chat the user
/// answered in (a department may have several). Refused unless the turn was started by the user, AFTER the question
/// ("plan.blockerNoAnswer" when the quoted words are not a statement the user wrote to the coordinator since then). One per turn, and not while
/// another plan waits for the user ("plan.draftWaiting": a department shows one draft, and the plan that follows would replace it).
/// It starts nothing: what follows is a proposal that waits for the user's click.
pub(super) fn resolve_in(db: &mut Connection, department: &str, conversation: &str, turn: &TurnRef, user_asked: bool, answer: &Answer) -> io::Result<Blocker> {
    let (resolution, quote) = (field("resolution", &answer.resolution, MAX_RESOLUTION_CHARS)?, field("quote", &answer.quote, MAX_RESOLUTION_CHARS)?);
    let tx = db.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate).map_err(db_err)?;
    let id = answer.blocker_id.trim();
    let blocker = find(&tx, &format!("b.id=?1 AND b.department_id=?2 AND {VISIBLE}"), [id, department])?.ok_or_else(|| code("blockerNotFound"))?;
    match blocker.status.as_str() { "pending" => {} "cancelled" => return Err(code("blockerCancelled")), _ => return Err(code("blockerClosed")) }
    if turn.id.is_empty() || !user_asked || turn.own_origin() || blocker.turn_id == turn.id { return Err(code("blockerNoAnswer")); }
    if answered_by_in(&tx, &turn.id)?.is_some_and(|b| b.id != blocker.id) { return Err(invalid("one answer per turn: finish the request you already resolved; the other question stays pending and the user's words will still count in the next turn")); }
    let draft: bool = tx.query_row("SELECT EXISTS(SELECT 1 FROM plans WHERE department_id=?1 AND status='draft')", [department], |r| r.get(0)).map_err(db_err)?;
    if draft { return Err(code("draftWaiting")); }
    let current = super::plan_store::coordinator_in(&tx, department)?.map(|a| a.id).unwrap_or_default();
    // Only what the user typed: not the text of a queue entry, of an Inbox item or of the app's own notice (coordinator.rs names those messages so).
    let messages: Vec<String> = {
        let mut q = tx.prepare("SELECT body FROM messages WHERE conversation_id=?1 AND role='user' AND flow_id IS NULL AND rowid>?2 AND agent_id IN (?3, ?4) AND id NOT LIKE 'queue-%' AND id NOT LIKE 'inbound-%' AND id NOT LIKE 'notice-%' ORDER BY rowid DESC LIMIT 50").map_err(db_err)?;
        let rows = q.query_map(params![conversation, blocker.asked_after, current, blocker.agent_id], |r| r.get(0)).map_err(db_err)?;
        rows.collect::<rusqlite::Result<_>>().map_err(db_err)?
    };
    if !messages.iter().any(|m| states(m, &quote)) { return Err(code("blockerNoAnswer")); }
    tx.execute("UPDATE plan_blockers SET resolved_turn=?2, resolution=?3, quote=?4, refs=?5, updated_at=CURRENT_TIMESTAMP WHERE id=?1 AND status='pending'",
        params![blocker.id, turn.id, resolution, quote, json!(union(&blocker.references, &answer.paths)).to_string()]).map_err(db_err)?;
    let blocker = find(&tx, "b.id=?1", [&blocker.id])?.ok_or_else(|| code("blockerNotFound"))?;
    tx.commit().map_err(db_err)?;
    Ok(blocker)
}

/// The user drops the request that waits. Only the first decision counts ("plan.blockerClosed" once a plan followed the answer; cancelling twice is
/// harmless). A line in the chat tells it, so the coordinator reads it in its next turn. Nothing starts.
pub(super) fn cancel_in(db: &mut Connection, department: &str, id: &str) -> io::Result<Blocker> {
    let tx = db.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate).map_err(db_err)?;
    let blocker = find(&tx, "b.id=?1 AND b.department_id=?2", [id, department])?.ok_or_else(|| code("blockerNotFound"))?;
    match blocker.status.as_str() { "pending" => {} "cancelled" => return Ok(blocker), _ => return Err(code("blockerClosed")) }
    tx.execute("UPDATE plan_blockers SET status='cancelled', updated_at=CURRENT_TIMESTAMP WHERE id=?1 AND status='pending'", [id]).map_err(db_err)?;
    let title: String = blocker.request.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or_default().chars().take(200).collect();
    let body = if blocker.language == "en" { format!("Request cancelled: {title}") } else { format!("Solicitud cancelada: {title}") };
    tx.execute("INSERT INTO messages(id, conversation_id, role, agent_id, agent_name, body, mode) VALUES(?1,?2,'user',?3,?4,?5,?6)",
        params![format!("notice-{}", uuid::Uuid::new_v4()), blocker.conversation_id, blocker.agent_id, blocker.agent_name, body, blocker.mode]).map_err(db_err)?;
    let blocker = find(&tx, "b.id=?1", [id])?.ok_or_else(|| code("blockerNotFound"))?;
    tx.commit().map_err(db_err)?;
    Ok(blocker)
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::{flow_store, plan_store};

    fn database() -> Connection {
        let mut db = Connection::open_in_memory().unwrap();
        super::super::chat_storage::prepare(&mut db).unwrap();
        db.execute_batch("PRAGMA foreign_keys=ON;
            INSERT INTO departments(id,name) VALUES('d1','Uno'),('d2','Dos');
            INSERT INTO conversations(id,department_id,kind,agent_id,title) VALUES('g1','d1','general',NULL,'General'),('g2','d2','general',NULL,'General');
            INSERT INTO agents(id,department_id,name,provider) VALUES('a','d1','ana','claude'),('k','d1','coord','claude'),('z','d2','zoe','claude');").unwrap();
        flow_store::set_stages_in(&mut db, "d1", &[vec!["a".to_owned()]]).unwrap();
        plan_store::set_coordinator_in(&mut db, "d1", Some("k")).unwrap();
        db
    }
    fn turn(id: &str) -> TurnRef { TurnRef { id: id.into(), ..Default::default() } }
    fn ask(question: &str) -> Ask { Ask { reason: "No hay proyecto".into(), question: question.into(), needed: "La carpeta".into(), ..Default::default() } }
    fn declare(db: &mut Connection, t: &TurnRef, question: &str) -> io::Result<(Blocker, Vec<String>)> {
        declare_in(db, &Declare { department: "d1", conversation: "g1", request: "Mejora mi juego", mode: "simulated", language: "es", references: &["notas.md".to_owned()], turn: t, ask: &ask(question) })
    }
    fn say(db: &Connection, agent: &str, text: &str) { db.execute("INSERT INTO messages(id,conversation_id,role,agent_id,agent_name,body,mode) VALUES(?1,'g1','user',?2,'x',?3,'simulated')", params![uuid::Uuid::new_v4().to_string(), agent, text]).unwrap(); }
    fn answer(id: &str, quote: &str) -> Answer { Answer { blocker_id: id.into(), resolution: "Usar esa carpeta".into(), quote: quote.into(), paths: vec!["juego".into()] } }
    fn resolve(db: &mut Connection, t: &str, id: &str, quote: &str) -> io::Result<Blocker> { resolve_in(db, "d1", "g1", &turn(t), true, &answer(id, quote)) }
    fn proposal() -> plan_store::Proposal { plan_store::Proposal { goal: "Mejorar".into(), tasks: vec![plan_store::RawTask { agent: "ana".into(), task: "x".into(), produces_files: Some(false), ..Default::default() }], ..Default::default() } }
    fn propose(db: &mut Connection) -> io::Result<plan_store::Plan> { let p = proposal(); plan_store::propose_in(db, &plan_store::Draft { department: "d1", conversation: "g1", request: "Mejora mi juego", mode: "simulated", language: "es", references: &[], proposal: &p }) }
    fn propose_as(db: &mut Connection, t: &TurnRef, message: &str, independent: bool) -> io::Result<plan_store::Plan> { let p = proposal(); plan_store::propose_turn_in(db, &plan_store::Draft { department: "d1", conversation: "g1", request: message, mode: "simulated", language: "es", references: &[], proposal: &p }, t, message, independent) }
    fn err<T>(r: io::Result<T>) -> String { r.err().map(|e| e.to_string()).unwrap_or_default() }
    fn start(db: &mut Connection, request: &str, separate_from: &[String]) -> io::Result<flow_store::Flow> { flow_store::create_direct_in(db, &flow_store::NewFlow { department: "d1", conversation: "g1", mode: "simulated", language: "es", request, references: &[], plan: None }, separate_from) }

    #[test]
    fn a_question_holds_its_own_request_and_nothing_else() {
        let mut db = database();
        let id = declare(&mut db, &turn("t1"), "¿En qué carpeta está?").unwrap().0.id;
        assert!(plan_store::db_idle_in(&db, "d1").unwrap(), "the queue and the automatic accepting go on");
        // What the user types belongs to the request that waits unless the coordinator says otherwise, and a "go ahead" never does.
        assert_eq!(err(propose_as(&mut db, &turn("t1"), "Mejora mi juego", true)), "plan.blocked", "the turn that asked cannot call itself independent");
        assert_eq!(err(propose_as(&mut db, &turn("t2"), "escribe un poema", false)), "plan.blocked");
        assert_eq!(err(propose_as(&mut db, &turn("t2"), "dale", true)), "plan.blocked");
        let other = propose_as(&mut db, &turn("t2"), "escribe un poema", true).unwrap();
        assert_eq!(manual_in(&db, &other.id).unwrap().as_deref(), Some("independent"), "on the coordinator's word: it waits for the click");
        plan_store::discard_in(&db, &other.id).unwrap();
        // A queue entry and an Inbox item are requests of their own: the ordinary rules.
        for t in [TurnRef { queue_entry: Some("e1".into()), ..turn("t3") }, TurnRef { inbound_item: Some("i1".into()), ..turn("t4") }] {
            let plan = propose_as(&mut db, &t, "otra tarea", false).unwrap();
            assert_eq!(manual_in(&db, &plan.id).unwrap(), None);
            assert!(plan_store::approve_in(&db, &plan.id).is_ok(), "it can be approved while the question waits");
            db.execute("UPDATE plans SET status='discarded'", []).unwrap();
        }
        // Without planning the message goes straight to the agents, so the user says it is a separate request, whatever its words are.
        for text in ["ok, adelante", "mejora mi juego", "haz que mi juego sea mejor", "escribe un poema"] { assert_eq!(err(start(&mut db, text, &[])), "plan.needsChoice", "{text}"); }
        let seen = [id.clone()];
        assert_eq!(err(start(&mut db, "ok, adelante", &seen)), "plan.blocked");
        assert_eq!(err(start(&mut db, " mejora  mi JUEGO", &seen)), "plan.blocked", "the very request that waits");
        assert_eq!(err(start(&mut db, "> Leo preguntó:\n> Falta la carpeta.\n\ndale", &seen)), "plan.blocked", "a go-ahead under a quote");
        assert_eq!(err(propose_as(&mut db, &turn("t2"), "> Leo preguntó:\n> Falta la carpeta.\n\ndale", true)), "plan.blocked");
        let unseen = declare(&mut db, &TurnRef { queue_entry: Some("e2".into()), ..turn("t5") }, "¿Cuál?").unwrap().0.id;
        assert_eq!(err(start(&mut db, "escribe un poema", &seen)), "plan.needsChoice", "a question asked after the user chose");
        cancel_in(&mut db, "d1", &unseen).unwrap();
        assert!(start(&mut db, "escribe un poema", &seen).is_ok());
        assert_eq!(pending_in(&db, "d1").unwrap().iter().map(|b| b.id.clone()).collect::<Vec<_>>(), vec![id], "and the question is still there");
    }

    #[test]
    fn each_request_has_its_own_question_and_no_number_of_them_stops_the_others() {
        let mut db = database();
        let of = |n: usize| TurnRef { queue_entry: Some(format!("e{n}")), ..turn(&format!("t{n}")) };
        let first = declare(&mut db, &of(0), "¿Dónde?").unwrap().0;
        assert_eq!(err(propose_as(&mut db, &TurnRef { queue_entry: Some("e0".into()), ..turn("again") }, "x", false)), "plan.blocked", "the same entry");
        for n in 1..12 { declare(&mut db, &of(n), "¿Dónde?").unwrap(); }
        assert_eq!(pending_in(&db, "d1").unwrap().len(), 12);
        assert!(plan_store::db_idle_in(&db, "d1").unwrap(), "the queue and the automatic accepting go on");
        let free = propose_as(&mut db, &of(20), "otra tarea", false).unwrap();
        assert_eq!(manual_in(&db, &free.id).unwrap(), None);
        plan_store::discard_in(&db, &free.id).unwrap();
        // In a typed turn the coordinator says which request it asks about.
        assert!(err(declare(&mut db, &turn("typed"), "¿Qué versión?")).starts_with("plan.invalidBlocker"));
        let by_id = Ask { blocker_id: first.id.clone(), ..ask("¿Qué versión?") };
        let changed = declare_in(&mut db, &Declare { department: "d1", conversation: "g1", request: "x", mode: "simulated", language: "es", references: &[], turn: &turn("typed"), ask: &by_id }).unwrap().0;
        assert_eq!((changed.id, changed.revision, changed.queue_entry.as_deref()), (first.id, 2, Some("e0")));
    }

    #[test]
    fn an_earlier_card_of_the_blocked_request_is_withdrawn_and_one_of_another_request_stays() {
        let mut db = database();
        let old = propose(&mut db).unwrap();
        let t = TurnRef { before: Some((old.id.clone(), old.revision)), ..turn("t1") };
        let with = |db: &mut Connection, about: Option<bool>| declare_in(db, &Declare { department: "d1", conversation: "g1", request: "¿y los datos?", mode: "simulated", language: "es", references: &[], turn: &t, ask: &Ask { about_draft: about, ..ask("¿Dónde?") } });
        assert!(err(with(&mut db, None)).contains("about_draft"));
        let (other, dropped) = with(&mut db, Some(false)).unwrap();
        assert!(dropped.is_empty() && plan_store::load_in(&db, &old.id).unwrap().status == "draft");
        cancel_in(&mut db, "d1", &other.id).unwrap();
        let t = TurnRef { id: "t2".into(), ..t.clone() };
        let (own, dropped) = declare_in(&mut db, &Declare { department: "d1", conversation: "g1", request: "¿y los datos?", mode: "simulated", language: "es", references: &[], turn: &t, ask: &Ask { about_draft: Some(true), ..ask("¿Dónde?") } }).unwrap();
        assert_eq!(dropped, vec![old.id.clone()]);
        assert!(own.request.contains("Mejora mi juego"));
        assert_eq!(err(plan_store::approve_in(&db, &old.id)), "plan.notDraft", "its old card starts nothing");
    }

    #[test]
    fn the_plan_after_an_answer_closes_the_question_and_waits_for_the_user() {
        let mut db = database();
        let id = declare(&mut db, &TurnRef { inbound_item: Some("i1".into()), ..turn("t1") }, "¿Dónde?").unwrap().0.id;
        say(&db, "k", "En la carpeta juego");
        // Answered, but the turn ended without a plan (a failure, a restart): the request still waits and nobody can go around it.
        resolve(&mut db, "t2", &id, "en la carpeta juego").unwrap();
        assert_eq!(pending_in(&db, "d1").unwrap()[0].resolution.as_deref(), Some("Usar esa carpeta"));
        assert_eq!(err(propose_as(&mut db, &turn("t3"), "dale", false)), "plan.blocked");
        // A later turn takes the same words again and plans.
        resolve(&mut db, "t4", &id, "en la carpeta juego").unwrap();
        let plan = propose_as(&mut db, &turn("t4"), "sigue", false).unwrap();
        let done = answered_by_in(&db, "t4").unwrap().unwrap();
        assert_eq!((done.status.as_str(), done.plan_id.as_deref(), done.inbound_item.as_deref()), ("resolved", Some(plan.id.as_str()), Some("i1")));
        assert_eq!(manual_in(&db, &plan.id).unwrap().as_deref(), Some("clarified"));
        assert!(pending_in(&db, "d1").unwrap().is_empty());
        assert_eq!(err(resolve(&mut db, "t6", &id, "en la carpeta juego")), "plan.blockerClosed");
        assert_eq!(err(cancel_in(&mut db, "d1", &id)), "plan.blockerClosed");
        // Asking for changes does not turn it into an automatic one; the plan of a queue entry is another matter.
        let revised = propose_as(&mut db, &turn("t7"), "añade sonido", false).unwrap();
        assert_eq!(manual_in(&db, &revised.id).unwrap().as_deref(), Some("clarified"));
        let queued = propose_as(&mut db, &TurnRef { queue_entry: Some("e1".into()), ..turn("t8") }, "otra", false).unwrap();
        assert_eq!(manual_in(&db, &queued.id).unwrap(), None);
    }

    #[test]
    fn an_answer_waits_while_another_plan_is_undecided_and_only_typed_words_count() {
        let mut db = database();
        let id = declare(&mut db, &turn("t1"), "¿Dónde?").unwrap().0.id;
        for outside in ["queue-e1", "inbound-1"] { db.execute("INSERT INTO messages(id,conversation_id,role,agent_id,agent_name,body,mode) VALUES(?1,'g1','user','k','x','En la carpeta otra','simulated')", [outside]).unwrap(); }
        assert_eq!(err(resolve(&mut db, "t2", &id, "en la carpeta otra")), "plan.blockerNoAnswer");
        say(&db, "k", "En la carpeta juego");
        let queue = TurnRef { queue_entry: Some("e1".into()), ..turn("t3") };
        assert_eq!(err(resolve_in(&mut db, "d1", "g1", &queue, true, &answer(&id, "en la carpeta juego"))), "plan.blockerNoAnswer");
        let other = propose_as(&mut db, &queue, "otra", false).unwrap();
        assert_eq!(err(resolve(&mut db, "t4", &id, "en la carpeta juego")), "plan.draftWaiting");
        plan_store::discard_in(&db, &other.id).unwrap();
        assert!(resolve(&mut db, "t5", &id, "en la carpeta juego").is_ok(), "the user does not have to say it again");
    }

    #[test]
    fn asking_after_proposing_in_the_same_turn_leaves_only_the_question() {
        let mut db = database();
        let mine = propose(&mut db).unwrap();
        let (_, dropped) = declare(&mut db, &turn("t1"), "¿Dónde?").unwrap();
        assert_eq!(dropped, vec![mine.id.clone()]);
        assert_eq!(plan_store::load_in(&db, &mine.id).unwrap().status, "superseded");
        assert_eq!(plan_store::approve_in(&db, &mine.id).unwrap_err().to_string(), "plan.notDraft");
    }

    #[test]
    fn asking_again_keeps_one_question_and_its_revision_follows_the_text() {
        let mut db = database();
        let first = declare(&mut db, &turn("t1"), "¿Dónde?").unwrap().0;
        let ask_again = |db: &mut Connection, t: &str, id: &str, question: &str| declare_in(db, &Declare { department: "d1", conversation: "g1", request: "x", mode: "simulated", language: "es", references: &[], turn: &turn(t), ask: &Ask { blocker_id: id.into(), ..ask(question) } }).unwrap().0;
        let same = ask_again(&mut db, "t2", &first.id, "¿Dónde?");
        assert_eq!((same.id.as_str(), same.revision), (first.id.as_str(), 1), "the same question is not a new one (no second notice)");
        let other = ask_again(&mut db, "t3", &first.id, "¿Qué versión?");
        assert_eq!((other.id.as_str(), other.revision), (first.id.as_str(), 2));
        assert_eq!(all_pending_in(&db).unwrap().len(), 1);
        assert!(declare(&mut db, &turn("t4"), "  ").unwrap_err().to_string().starts_with("plan.invalidBlocker"));
    }

    #[test]
    fn only_a_later_statement_of_the_user_resolves_it() {
        let mut db = database();
        say(&db, "k", "Está en la carpeta juego");
        let id = declare(&mut db, &turn("t1"), "¿En qué carpeta está?").unwrap().0.id;
        let no = |db: &mut Connection, t: &str, quote: &str| assert_eq!(resolve(db, t, &id, quote).unwrap_err().to_string(), "plan.blockerNoAnswer", "{quote}");
        no(&mut db, "t2", "Está en la carpeta juego"); // written before the question
        say(&db, "k", "dale");
        no(&mut db, "t2", "dale");
        say(&db, "k", "¿Qué carpeta necesitas?");
        no(&mut db, "t3", "carpeta");
        say(&db, "a", "usa la carpeta demo");
        no(&mut db, "t4", "usa la carpeta demo"); // told to another agent
        say(&db, "k", "Usa la carpeta  Juego, por favor");
        no(&mut db, "t1", "usa la carpeta juego"); // the turn that asked cannot answer itself
        assert_eq!(resolve_in(&mut db, "d1", "g1", &turn("t5"), false, &answer(&id, "usa la carpeta juego")).unwrap_err().to_string(), "plan.blockerNoAnswer", "nor an outside tool");
        no(&mut db, "t5", "usa la carpeta inventada");
        let done = resolve(&mut db, "t5", &id, "usa la carpeta juego").unwrap();
        assert_eq!((done.resolved_turn.as_deref(), done.references.clone()), (Some("t5"), vec!["notas.md".to_owned(), "juego".to_owned()]));
        assert_eq!(answered_by_in(&db, "t5").unwrap().map(|b| b.id), Some(id.clone()));
        assert!(propose_as(&mut db, &turn("t5"), "usa la carpeta juego", false).is_ok(), "planning goes on");
    }

    #[test]
    fn the_answer_may_be_written_in_another_shared_chat_of_the_department() {
        let mut db = database();
        db.execute("INSERT INTO conversations(id,department_id,kind,agent_id,title) VALUES('g3','d1','general',NULL,'Otra')", []).unwrap();
        let id = declare(&mut db, &turn("t1"), "¿En qué carpeta está?").unwrap().0.id;
        db.execute("INSERT INTO messages(id,conversation_id,role,agent_id,agent_name,body,mode) VALUES('m3','g3','user','k','x','Usa la carpeta juego','simulated')", []).unwrap();
        assert_eq!(resolve(&mut db, "t2", &id, "usa la carpeta juego").unwrap_err().to_string(), "plan.blockerNoAnswer", "only the chat of the turn is read");
        assert_eq!(resolve_in(&mut db, "d1", "g3", &turn("t2"), true, &answer(&id, "usa la carpeta juego")).unwrap().resolved_turn.as_deref(), Some("t2"));
    }

    #[test]
    fn a_quote_has_to_be_the_users_words_and_say_something() {
        for go in ["dale", "Ok, adelante", "go ahead!", "", "..."] { assert!(only_go_ahead(go), "{go}"); }
        for real in ["sí", "la B", "empieza desde cero", "no"] { assert!(!only_go_ahead(real), "{real}"); }
        assert!(states("Vale. Usa res/juego.tscn por ahora", "usa res/juego.tscn"));
        assert!(states("La segunda opción", "segunda opción"));
        assert!(!states("¿puedo usar la carpeta demo?", "la carpeta demo"));
        assert!(!states("No importa. ¿Qué proyecto?", "proyecto"));
        assert!(!states("Usa la carpeta", "a"), "a letter inside a word is not a quote");
        assert!(!states("dale", "dale"));
        // The quoted question is the coordinator's text, not the user's.
        let quoted = "> Leo preguntó:\n> El juego está en dos carpetas. ¿Cuál uso?\n\n";
        assert!(!states(&format!("{quoted}dale"), "El juego está en dos carpetas."));
        assert!(!states(&format!("{quoted}dale"), "dale") && only_go_ahead(&typed(&format!("{quoted}dale"))));
        assert!(states(&format!("{quoted}La carpeta demo"), "La carpeta demo"));
    }

    #[test]
    fn cancelling_starts_nothing_and_stops_the_turn_that_was_running() {
        let mut db = database();
        let id = declare(&mut db, &turn("t1"), "¿Dónde?").unwrap().0.id;
        let answering = TurnRef { blockers: vec![id.clone()], ..turn("t2") };
        say(&db, "k", "En la carpeta juego");
        assert!(!cancelled_during_in(&db, &answering).unwrap());
        assert_eq!(cancel_in(&mut db, "d2", &id).unwrap_err().to_string(), "plan.blockerNotFound", "another department cannot");
        assert_eq!(cancel_in(&mut db, "d1", &id).unwrap().status, "cancelled");
        assert_eq!(cancel_in(&mut db, "d1", &id).unwrap().status, "cancelled", "twice is harmless");
        let lines: i64 = db.query_row("SELECT COUNT(*) FROM messages WHERE body='Solicitud cancelada: Mejora mi juego'", [], |r| r.get(0)).unwrap();
        assert_eq!(lines, 1);
        assert!(cancelled_during_in(&db, &turn("t1")).unwrap() && !cancelled_during_in(&db, &turn("t3")).unwrap());
        assert_eq!(err(propose_as(&mut db, &answering, "En la carpeta juego", false)), "plan.blockerCancelled");
        assert!(propose_as(&mut db, &answering, "escribe un poema", true).is_ok(), "another request goes on");
        db.execute("UPDATE plans SET status='discarded'", []).unwrap();
        assert_eq!(declare(&mut db, &answering, "¿Otra?").unwrap_err().to_string(), "plan.blockerCancelled");
        assert_eq!(resolve(&mut db, "t2", &id, "x").unwrap_err().to_string(), "plan.blockerCancelled");
        assert!(flow_store::latest_in(&db, "d1").unwrap().is_none());
        assert!(start(&mut db, "Mejora mi juego", &[]).is_ok(), "a new request works again");
    }

    #[test]
    fn a_question_in_a_deleted_chat_blocks_nothing_and_a_second_question_of_the_same_turn_keeps_the_origin() {
        let mut db = database();
        let from_queue = TurnRef { queue_entry: Some("e1".into()), ..turn("t1") };
        let id = declare(&mut db, &from_queue, "¿Dónde?").unwrap().0.id;
        say(&db, "k", "En la carpeta juego");
        resolve(&mut db, "t2", &id, "en la carpeta juego").unwrap();
        let second = declare(&mut db, &turn("t2"), "¿Qué versión de datos se conserva?").unwrap().0;
        assert_eq!((second.queue_entry.as_deref(), second.revision, second.resolved_turn.is_none(), second.id == id), (Some("e1"), 2, true, true));
        assert!(second.request.contains("Mejora mi juego") && second.request.contains("Aclaración"));
        db.execute("UPDATE conversations SET deleted_at=CURRENT_TIMESTAMP WHERE id='g1'", []).unwrap();
        assert!(pending_in(&db, "d1").unwrap().is_empty() && all_pending_in(&db).unwrap().is_empty());
        // A database without the table (an older one) has none.
        assert!(pending_in(&Connection::open_in_memory().unwrap(), "d1").unwrap().is_empty());
    }
}
