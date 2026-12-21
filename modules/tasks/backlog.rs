//! The task backlog: drafts a person prepares ahead of time (title, description, optional acceptance criteria, optional reference files and
//! images). A draft is only data. Saving, editing or deleting one never starts a flow, never calls a model and never spends quota: the only
//! way work leaves the backlog is `task_queue::enqueue_in`, an explicit act (see queue.rs).
//!
//! Input references are kept apart from the evidence of a task's Acceptance. A draft holds two kinds, both optional:
//! - `refs`: paths inside the department's own folders (the same "#" references the chat uses). The engine checks them where the draft is
//!   saved from the app or MCP (`chat_refs::attach`) and again when the work starts; a path never leaves the department's roots.
//! - reference images: small PNG/JPEG/GIF/WebP files, checked by the same engine code as visual evidence (`task_artifacts::check`: real format
//!   from the bytes, size and pixel limits, SHA-256) and kept as files in the app's folder (`<app>/backlog/<department>/<id>.<ext>` plus a
//!   thumbnail), never as BLOBs. Lists only carry metadata; the picture is read on demand, and a changed file is refused.
//!
//! Identity and retries. Every draft has a stable id. A caller may send a `client_ref` (its own idempotency key): the same key from the same
//! caller in the same department returns the draft the first call made (`duplicate`), whatever the later text says. Edits carry the revision
//! they were made against (`expected`): a stale edit is refused (`backlog.stale`) instead of overwriting a newer one.
//!
//! The tables are created on demand (`ensure`, no schema version) like the acceptance and delivery tables, so an older build ignores them.
//! Errors carry a stable `backlog.*` code.
use super::task_artifacts as artifacts;
use rusqlite::{Connection, OptionalExtension, params};
use serde::Serialize;
use serde_json::{json, Value};
use std::{fs, io, path::{Path, PathBuf}, sync::Mutex};

pub(super) const MAX_TITLE_CHARS: usize = 120;
pub(super) const MAX_DESCRIPTION_CHARS: usize = 3000;
/// The most bytes the coordinator accepts in one request (flow_store::MAX_REQUEST_BYTES): the queued text is the title, the description and the
/// criteria together, so a draft whose composed text is longer is refused when it is saved, not when it is queued.
pub(super) const MAX_REQUEST_BYTES: usize = super::flow_store::MAX_REQUEST_BYTES;
pub(super) const MAX_CRITERIA: usize = 8;
pub(super) const MAX_CRITERION_CHARS: usize = 240;
pub(super) const MAX_REFS: usize = 10;
/// Reference images of one draft, and the biggest an MCP call may carry inline (its request body is capped at 64 KiB in total).
pub(super) const MAX_IMAGES: i64 = 10;
pub(super) const MAX_MCP_IMAGE_BYTES: usize = 36 * 1024;
/// Drafts a department can hold (drafts and queued ones; finished ones are archived automatically past `KEEP_COMPLETED`).
pub(super) const MAX_DRAFTS: i64 = 200;
/// Finished drafts kept per department; the oldest are removed past this (their files too).
const KEEP_COMPLETED: i64 = 50;
pub(super) const MAX_LISTED: usize = 100;

static LOCK: Mutex<()> = Mutex::new(());
fn lock() -> std::sync::MutexGuard<'static, ()> { LOCK.lock().unwrap_or_else(|e| e.into_inner()) }
fn db_err(e: rusqlite::Error) -> io::Error { io::Error::other(e) }
pub(super) fn code(c: &str) -> io::Error { io::Error::other(format!("backlog.{c}")) }

/// The tables (safe to call on every start). `task_queue` rows point at `backlog_tasks`, so they are made right after.
pub(super) fn ensure(db: &Connection) -> io::Result<()> {
    db.execute_batch("CREATE TABLE IF NOT EXISTS backlog_tasks (
            id TEXT PRIMARY KEY,
            department_id TEXT NOT NULL REFERENCES departments(id) ON DELETE CASCADE,
            title TEXT NOT NULL,
            description TEXT NOT NULL DEFAULT '',
            criteria TEXT NOT NULL DEFAULT '[]',
            refs TEXT NOT NULL DEFAULT '[]',
            status TEXT NOT NULL DEFAULT 'draft' CHECK(status IN ('draft','queued','completed')),
            revision INTEGER NOT NULL DEFAULT 1,
            origin TEXT NOT NULL DEFAULT 'app' CHECK(origin IN ('app','mcp')),
            token_id TEXT,
            token_name TEXT,
            client_ref TEXT,
            created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
            updated_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
        );
        CREATE INDEX IF NOT EXISTS backlog_by_department ON backlog_tasks(department_id, status, created_at);
        CREATE UNIQUE INDEX IF NOT EXISTS backlog_by_client_ref ON backlog_tasks(department_id, token_id, client_ref) WHERE client_ref IS NOT NULL;
        CREATE TABLE IF NOT EXISTS backlog_images (
            id TEXT PRIMARY KEY,
            backlog_id TEXT NOT NULL REFERENCES backlog_tasks(id) ON DELETE CASCADE,
            department_id TEXT NOT NULL,
            display_name TEXT NOT NULL,
            format TEXT NOT NULL CHECK(format IN ('png','jpeg','webp','gif')),
            sha256 TEXT NOT NULL,
            bytes INTEGER NOT NULL,
            width INTEGER NOT NULL,
            height INTEGER NOT NULL,
            added_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
        );
        CREATE INDEX IF NOT EXISTS backlog_images_by_draft ON backlog_images(backlog_id);").map_err(db_err)?;
    super::task_queue::ensure(db)
}

// ---------------------------------------------------------------------------------------------------------------
// Text

fn clean_block(raw: &str) -> String { raw.replace("\r\n", "\n").replace('\r', "\n").trim().to_owned() }
fn has_bad_control(text: &str) -> bool { text.chars().any(|c| c.is_control() && !matches!(c, '\n' | '\t')) }

/// A title, one line, at most `MAX_TITLE_CHARS`. "backlog.emptyTitle", "backlog.titleTooLong", "backlog.invalidCharacters".
pub(super) fn clean_title(raw: &str) -> io::Result<String> {
    let title = clean_block(raw).replace('\n', " ");
    if title.is_empty() { return Err(code("emptyTitle")); }
    if title.chars().count() > MAX_TITLE_CHARS { return Err(code("titleTooLong")); }
    if has_bad_control(&title) { return Err(code("invalidCharacters")); }
    Ok(title)
}
pub(super) fn clean_description(raw: &str) -> io::Result<String> {
    let text = clean_block(raw);
    if text.chars().count() > MAX_DESCRIPTION_CHARS { return Err(code("textTooLong")); }
    if has_bad_control(&text) { return Err(code("invalidCharacters")); }
    Ok(text)
}
/// Criteria: at most `MAX_CRITERIA`, each one line of at most `MAX_CRITERION_CHARS`; empty lines are dropped, repeats are kept once.
pub(super) fn clean_criteria(raw: &[String]) -> io::Result<Vec<String>> {
    let mut out: Vec<String> = Vec::new();
    for item in raw {
        let text = clean_block(item).replace('\n', " ");
        if text.is_empty() { continue; }
        if text.chars().count() > MAX_CRITERION_CHARS { return Err(code("criterionTooLong")); }
        if has_bad_control(&text) { return Err(code("invalidCharacters")); }
        if !out.contains(&text) { out.push(text); }
    }
    if out.len() > MAX_CRITERIA { return Err(code("tooManyCriteria")); }
    Ok(out)
}
/// Shape check of department path references (the engine resolves them against the department's folders where the work is saved and started).
pub(super) fn clean_refs(raw: &[String]) -> io::Result<Vec<String>> {
    let mut out: Vec<String> = Vec::new();
    for item in raw {
        let text = item.trim().to_owned();
        if text.is_empty() || text.chars().count() > super::chat_refs::MAX_REF_CHARS || text.chars().any(char::is_control) { return Err(code("invalidReferences")); }
        if !out.contains(&text) { out.push(text); }
    }
    if out.len() > MAX_REFS.min(super::chat_refs::MAX_CHECKS) { return Err(code("invalidReferences")); }
    Ok(out)
}

/// The text the coordinator receives for a queued draft: a short tag that ties the plan to its queue entry, the title, the description and the
/// acceptance criteria. Nothing else is added; the references travel as the request's own `references`.
pub(super) fn compose_request(entry: &str, title: &str, description: &str, criteria: &[String]) -> String {
    let mut text = format!("[queue {}] {title}", &entry.chars().filter(|c| c.is_ascii_alphanumeric()).take(8).collect::<String>());
    if !description.is_empty() { text.push_str("\n\n"); text.push_str(description); }
    if !criteria.is_empty() {
        text.push_str("\n\nAcceptance criteria:");
        for (n, c) in criteria.iter().enumerate() { text.push_str(&format!("\n{}. {c}", n + 1)); }
    }
    text
}
fn check_size(title: &str, description: &str, criteria: &[String]) -> io::Result<()> {
    if compose_request("00000000", title, description, criteria).len() > MAX_REQUEST_BYTES { return Err(code("requestTooLong")); }
    Ok(())
}

// ---------------------------------------------------------------------------------------------------------------
// Drafts

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub(super) struct Image { pub id: String, pub name: String, pub format: String, pub mime: String, pub sha256: String, pub bytes: i64, pub width: i64, pub height: i64, pub added_at: String }

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub(super) struct Draft {
    pub id: String, pub department_id: String, pub title: String, pub description: String, pub criteria: Vec<String>, pub refs: Vec<String>,
    pub status: String, pub revision: i64, pub origin: String, pub token_name: Option<String>, pub created_at: String, pub updated_at: String,
    pub images: Vec<Image>,
}

const COLUMNS: &str = "id, department_id, title, description, criteria, refs, status, revision, origin, token_name, created_at, updated_at";
fn list_of(text: String) -> Vec<String> { serde_json::from_str(&text).unwrap_or_default() }
fn draft_row(r: &rusqlite::Row) -> rusqlite::Result<Draft> {
    Ok(Draft { id: r.get(0)?, department_id: r.get(1)?, title: r.get(2)?, description: r.get(3)?, criteria: list_of(r.get(4)?), refs: list_of(r.get(5)?),
        status: r.get(6)?, revision: r.get(7)?, origin: r.get(8)?, token_name: r.get(9)?, created_at: r.get(10)?, updated_at: r.get(11)?, images: Vec::new() })
}
fn images_of(db: &Connection, id: &str) -> io::Result<Vec<Image>> {
    let mut q = db.prepare("SELECT id, display_name, format, sha256, bytes, width, height, added_at FROM backlog_images WHERE backlog_id=?1 ORDER BY added_at, rowid").map_err(db_err)?;
    let rows = q.query_map([id], |r| { let format: String = r.get(2)?; Ok(Image { id: r.get(0)?, name: r.get(1)?, mime: artifacts::mime(&format).to_owned(), format, sha256: r.get(3)?, bytes: r.get(4)?, width: r.get(5)?, height: r.get(6)?, added_at: r.get(7)? }) }).map_err(db_err)?;
    rows.collect::<rusqlite::Result<_>>().map_err(db_err)
}
/// One draft of the department with its images' metadata. "backlog.notFound" for an unknown id or one of another department.
pub(super) fn get_in(db: &Connection, department: &str, id: &str) -> io::Result<Draft> {
    let mut draft = db.query_row(&format!("SELECT {COLUMNS} FROM backlog_tasks WHERE id=?1 AND department_id=?2"), params![id, department], draft_row).optional().map_err(db_err)?.ok_or_else(|| code("notFound"))?;
    draft.images = images_of(db, id)?;
    Ok(draft)
}

/// Who wrote a draft: the token id, or "app". None when the draft does not exist.
pub(super) fn token_of_in(db: &Connection, department: &str, id: &str) -> io::Result<Option<String>> {
    db.query_row("SELECT COALESCE(token_id,'app') FROM backlog_tasks WHERE id=?1 AND department_id=?2", params![id, department], |r| r.get(0)).optional().map_err(db_err)
}

/// Counts for the tab badges: drafts waiting to be queued, queued ones, finished ones.
pub(super) fn counts_in(db: &Connection, department: &str) -> io::Result<Value> {
    let (draft, queued, completed): (i64, i64, i64) = db.query_row("SELECT COALESCE(SUM(status='draft'),0), COALESCE(SUM(status='queued'),0), COALESCE(SUM(status='completed'),0) FROM backlog_tasks WHERE department_id=?1", [department], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).map_err(db_err)?;
    Ok(json!({"draft": draft, "queued": queued, "completed": completed}))
}

/// A page of drafts, newest first. `status` is "draft", "queued", "completed" or empty for every one. Images are metadata only.
/// `token`: only the drafts that caller wrote (an all-departments MCP token reads no one else's); None for the person in the app.
pub(super) fn list_in(db: &Connection, department: &str, status: &str, token: Option<&str>, offset: usize, limit: usize) -> io::Result<(Vec<Draft>, i64)> {
    if !matches!(status, "" | "draft" | "queued" | "completed") { return Err(code("invalidRequest")); }
    let limit = limit.clamp(1, MAX_LISTED) as i64;
    let total: i64 = db.query_row("SELECT COUNT(*) FROM backlog_tasks WHERE department_id=?1 AND (?2='' OR status=?2) AND (?3 IS NULL OR token_id=?3)", params![department, status, token], |r| r.get(0)).map_err(db_err)?;
    let mut q = db.prepare(&format!("SELECT {COLUMNS} FROM backlog_tasks WHERE department_id=?1 AND (?2='' OR status=?2) AND (?5 IS NULL OR token_id=?5) ORDER BY created_at DESC, rowid DESC LIMIT ?3 OFFSET ?4")).map_err(db_err)?;
    let rows = q.query_map(params![department, status, limit, offset as i64, token], draft_row).map_err(db_err)?;
    let mut drafts: Vec<Draft> = rows.collect::<rusqlite::Result<_>>().map_err(db_err)?;
    for d in &mut drafts { d.images = images_of(db, &d.id)?; }
    Ok((drafts, total))
}

/// Who writes: the person in the app, or one MCP token (`id` is the token's id, `name` its name).
#[derive(Debug, Clone)]
pub(super) struct Author { pub origin: &'static str, pub token_id: String, pub token_name: Option<String> }
impl Author { pub(super) fn app() -> Self { Self { origin: "app", token_id: "app".into(), token_name: None } } }

pub(super) struct Fields<'a> { pub title: &'a str, pub description: &'a str, pub criteria: &'a [String], pub refs: &'a [String] }

/// Creates a draft in `department`. With a `client_ref` the same caller sending the same key again gets the first draft back (`true` = it
/// already existed). Nothing starts. "backlog.full" past `MAX_DRAFTS`.
pub(super) fn create_in(db: &mut Connection, department: &str, author: &Author, fields: &Fields, client_ref: Option<&str>) -> io::Result<(Draft, bool)> {
    let title = clean_title(fields.title)?;
    let description = clean_description(fields.description)?;
    let criteria = clean_criteria(fields.criteria)?;
    let refs = clean_refs(fields.refs)?;
    check_size(&title, &description, &criteria)?;
    let key = match client_ref.map(str::trim).filter(|k| !k.is_empty()) {
        Some(k) if k.chars().count() <= 80 && k.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | ':')) => Some(k.to_owned()),
        Some(_) => return Err(code("invalidClientRef")),
        None => None,
    };
    let _guard = lock();
    let tx = db.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate).map_err(db_err)?;
    if let Some(key) = &key {
        let existing: Option<String> = tx.query_row("SELECT id FROM backlog_tasks WHERE department_id=?1 AND token_id=?2 AND client_ref=?3", params![department, author.token_id, key], |r| r.get(0)).optional().map_err(db_err)?;
        if let Some(id) = existing { tx.commit().map_err(db_err)?; return Ok((get_in(db, department, &id)?, true)); }
    }
    let held: i64 = tx.query_row("SELECT COUNT(*) FROM backlog_tasks WHERE department_id=?1 AND status<>'completed'", [department], |r| r.get(0)).map_err(db_err)?;
    if held >= MAX_DRAFTS { return Err(code("full")); }
    let id = uuid::Uuid::new_v4().to_string();
    tx.execute("INSERT INTO backlog_tasks(id, department_id, title, description, criteria, refs, origin, token_id, token_name, client_ref) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10)",
        params![id, department, title, description, serde_json::to_string(&criteria).unwrap_or_else(|_| "[]".into()), serde_json::to_string(&refs).unwrap_or_else(|_| "[]".into()), author.origin, author.token_id, author.token_name, key]).map_err(db_err)?;
    tx.commit().map_err(db_err)?;
    Ok((get_in(db, department, &id)?, false))
}

/// Replaces the text fields of a draft (title, description, criteria, references), raising its revision. `expected` is the revision the caller
/// saw: a different current one is refused ("backlog.stale") so an old screen or client cannot overwrite a newer edit. Allowed while the draft
/// is queued: the queue keeps the frozen copy it took (see queue.rs) and tells the person the draft changed. Never starts anything.
pub(super) fn update_in(db: &mut Connection, department: &str, id: &str, fields: &Fields, expected: Option<i64>) -> io::Result<Draft> {
    let title = clean_title(fields.title)?;
    let description = clean_description(fields.description)?;
    let criteria = clean_criteria(fields.criteria)?;
    let refs = clean_refs(fields.refs)?;
    check_size(&title, &description, &criteria)?;
    let _guard = lock();
    let tx = db.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate).map_err(db_err)?;
    let current = get_in(&tx, department, id)?;
    if current.status == "completed" { return Err(code("completed")); }
    if expected.is_some_and(|e| e != current.revision) { return Err(code("stale")); }
    let same = current.title == title && current.description == description && current.criteria == criteria && current.refs == refs;
    if !same {
        tx.execute("UPDATE backlog_tasks SET title=?3, description=?4, criteria=?5, refs=?6, revision=revision+1, updated_at=CURRENT_TIMESTAMP WHERE id=?1 AND department_id=?2",
            params![id, department, title, description, serde_json::to_string(&criteria).unwrap_or_else(|_| "[]".into()), serde_json::to_string(&refs).unwrap_or_else(|_| "[]".into())]).map_err(db_err)?;
    }
    tx.commit().map_err(db_err)?;
    get_in(db, department, id)
}

/// An outside tool changed this draft: from now on its content counts as outside-authored (shown as such, and a queue entry made from it never
/// auto-approves its plan), whoever wrote it first. Ownership (`token_id`) is not changed.
pub(super) fn mark_outside_edit_in(db: &Connection, id: &str, token_name: &str) -> io::Result<()> {
    db.execute("UPDATE backlog_tasks SET origin='mcp', token_name=?2 WHERE id=?1", params![id, token_name]).map_err(db_err)?;
    // A waiting or running entry of this draft carries the mark too, so an entry made before the edit cannot auto-approve either.
    db.execute("UPDATE task_queue SET origin='mcp', token_name=COALESCE(token_name, ?2) WHERE backlog_id=?1 AND state IN ('pending','active')", params![id, token_name]).map_err(db_err)?;
    Ok(())
}

/// Deletes a draft that is not in the queue (its images' files too). "backlog.queued": take it out of the queue first.
pub(super) fn delete_in(db: &mut Connection, root: &Path, department: &str, id: &str) -> io::Result<()> {
    let _guard = lock();
    let tx = db.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate).map_err(db_err)?;
    let draft = get_in(&tx, department, id)?;
    let live: bool = tx.query_row("SELECT EXISTS(SELECT 1 FROM task_queue WHERE backlog_id=?1 AND state IN ('pending','active'))", [id], |r| r.get(0)).map_err(db_err)?;
    if live || draft.status == "queued" { return Err(code("queued")); }
    tx.execute("DELETE FROM backlog_tasks WHERE id=?1 AND department_id=?2", params![id, department]).map_err(db_err)?;
    tx.commit().map_err(db_err)?;
    remove_files(root, department, &draft.images);
    Ok(())
}

/// The queue moves a draft between its states (queued while it waits or runs; completed when its task finished; back to draft otherwise).
pub(super) fn set_status_in(db: &Connection, id: &str, status: &str) -> io::Result<()> {
    db.execute("UPDATE backlog_tasks SET status=?2, updated_at=CURRENT_TIMESTAMP WHERE id=?1", params![id, status]).map_err(db_err)?;
    Ok(())
}

/// Removes the oldest finished drafts past `KEEP_COMPLETED`, with their files. Called after a task finishes.
pub(super) fn trim_completed_in(db: &Connection, root: &Path, department: &str) -> io::Result<()> {
    let old: Vec<String> = {
        let mut q = db.prepare("SELECT id FROM backlog_tasks WHERE department_id=?1 AND status='completed' ORDER BY updated_at DESC, rowid DESC LIMIT -1 OFFSET ?2").map_err(db_err)?;
        let rows = q.query_map(params![department, KEEP_COMPLETED], |r| r.get(0)).map_err(db_err)?;
        rows.collect::<rusqlite::Result<_>>().map_err(db_err)?
    };
    for id in old {
        let images = images_of(db, &id)?;
        if db.execute("DELETE FROM backlog_tasks WHERE id=?1 AND status='completed'", [&id]).map_err(db_err)? == 1 { remove_files(root, department, &images); }
    }
    Ok(())
}

// ---------------------------------------------------------------------------------------------------------------
// Reference images

fn dir_of(root: &Path, department: &str) -> io::Result<PathBuf> {
    if !artifacts::safe_component(department) { return Err(code("notFound")); }
    Ok(root.join("backlog").join(department))
}
fn remove_files(root: &Path, department: &str, images: &[Image]) {
    let Ok(dir) = dir_of(root, department) else { return };
    for image in images { for name in [format!("{}.{}", image.id, artifacts::extension(&image.format)), format!("{}.thumb.png", image.id)] { let _ = fs::remove_file(dir.join(name)); } }
}

/// Adds a reference image to a draft. The same bytes already on the draft are not stored twice (the existing image is returned). Refused:
/// "artifact.*" codes for an empty, too large, unsupported or invalid image, "backlog.imageLimit" past `MAX_IMAGES`. Nothing is left behind
/// when a step fails. The draft's revision is raised: references are part of what is queued.
pub(super) fn add_image_in(db: &mut Connection, root: &Path, department: &str, id: &str, name: &str, bytes: &[u8]) -> io::Result<Image> {
    let checked = artifacts::check(bytes)?;
    let sha = artifacts::sha256(bytes);
    let _guard = lock();
    let draft = get_in(db, department, id)?;
    if draft.status == "completed" { return Err(code("completed")); }
    if let Some(existing) = draft.images.iter().find(|i| i.sha256 == sha) { return Ok(existing.clone()); }
    if draft.images.len() as i64 >= MAX_IMAGES { return Err(code("imageLimit")); }
    let image_id = uuid::Uuid::new_v4().to_string();
    let dir = dir_of(root, department)?;
    let file = format!("{image_id}.{}", artifacts::extension(checked.format));
    let thumb = format!("{image_id}.thumb.png");
    artifacts::write_atomic(&dir, &file, bytes)?;
    if let Err(e) = artifacts::write_atomic(&dir, &thumb, &checked.thumb) { let _ = fs::remove_file(dir.join(&file)); return Err(e); }
    let stored = (|| -> rusqlite::Result<()> {
        let tx = db.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        tx.execute("INSERT INTO backlog_images(id, backlog_id, department_id, display_name, format, sha256, bytes, width, height) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9)",
            params![image_id, id, department, artifacts::display_name(name), checked.format, sha, bytes.len() as i64, checked.width, checked.height])?;
        tx.execute("UPDATE backlog_tasks SET revision=revision+1, updated_at=CURRENT_TIMESTAMP WHERE id=?1", [id])?;
        tx.commit()
    })();
    if let Err(e) = stored { let _ = fs::remove_file(dir.join(&file)); let _ = fs::remove_file(dir.join(&thumb)); return Err(db_err(e)); }
    images_of(db, id)?.into_iter().find(|i| i.id == image_id).ok_or_else(|| code("notFound"))
}

pub(super) fn remove_image_in(db: &mut Connection, root: &Path, department: &str, id: &str, image: &str) -> io::Result<()> {
    let _guard = lock();
    let draft = get_in(db, department, id)?;
    let Some(found) = draft.images.iter().find(|i| i.id == image).cloned() else { return Ok(()) };
    let tx = db.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate).map_err(db_err)?;
    tx.execute("DELETE FROM backlog_images WHERE id=?1 AND backlog_id=?2", params![image, id]).map_err(db_err)?;
    tx.execute("UPDATE backlog_tasks SET revision=revision+1, updated_at=CURRENT_TIMESTAMP WHERE id=?1", [id]).map_err(db_err)?;
    tx.commit().map_err(db_err)?;
    remove_files(root, department, &[found]);
    Ok(())
}

/// The verified bytes of one reference image (re-hashed; a file changed on disk is refused with "artifact.altered").
pub(super) fn image_bytes_in(db: &Connection, root: &Path, department: &str, id: &str, image: &str) -> io::Result<(Image, Vec<u8>)> {
    let draft = get_in(db, department, id)?;
    let found = draft.images.iter().find(|i| i.id == image).cloned().ok_or_else(|| code("notFound"))?;
    let path = dir_of(root, department)?.join(format!("{}.{}", found.id, artifacts::extension(&found.format)));
    let bytes = artifacts::read_limited(&path, found.bytes as u64).map_err(|_| io::Error::other("artifact.unavailable"))?;
    if artifacts::sha256(&bytes) != found.sha256 { return Err(io::Error::other("artifact.altered")); }
    Ok((found, bytes))
}

/// The picture (or its thumbnail) as a data URL. The full image is re-hashed on every read; a changed file is refused ("artifact.altered").
pub(super) fn image_content_in(db: &Connection, root: &Path, department: &str, id: &str, image: &str, thumbnail: bool) -> io::Result<Value> {
    let draft = get_in(db, department, id)?;
    let found = draft.images.iter().find(|i| i.id == image).ok_or_else(|| code("notFound"))?;
    let dir = dir_of(root, department)?;
    let original = dir.join(format!("{}.{}", found.id, artifacts::extension(&found.format)));
    let unavailable = || io::Error::other("artifact.unavailable");
    let (bytes, kind) = if thumbnail {
        match artifacts::read_limited(&dir.join(format!("{}.thumb.png", found.id)), artifacts::MAX_THUMB_BYTES) {
            Ok(bytes) if artifacts::sniff(&bytes) == Some("png") => (bytes, "image/png".to_owned()),
            _ => {
                let full = artifacts::read_limited(&original, found.bytes as u64).map_err(|_| unavailable())?;
                if artifacts::sha256(&full) != found.sha256 { return Err(io::Error::other("artifact.altered")); }
                let rebuilt = artifacts::check(&full)?.thumb;
                let _ = fs::remove_file(dir.join(format!("{}.thumb.png", found.id)));
                let _ = artifacts::write_atomic(&dir, &format!("{}.thumb.png", found.id), &rebuilt);
                (rebuilt, "image/png".to_owned())
            }
        }
    } else {
        let full = artifacts::read_limited(&original, found.bytes as u64).map_err(|_| unavailable())?;
        if artifacts::sha256(&full) != found.sha256 { return Err(io::Error::other("artifact.altered")); }
        (full, found.mime.clone())
    };
    Ok(json!({"id": found.id, "mime": kind, "bytes": bytes.len(), "dataUrl": format!("data:{kind};base64,{}", artifacts::encode(&bytes))}))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    pub(crate) fn database() -> Connection {
        let db = Connection::open_in_memory().unwrap();
        db.execute_batch("PRAGMA foreign_keys=ON; CREATE TABLE departments(id TEXT PRIMARY KEY, name TEXT); INSERT INTO departments VALUES('d1','One'),('d2','Two');").unwrap();
        ensure(&db).unwrap();
        db
    }
    fn png(shade: u8) -> Vec<u8> {
        let img = image::RgbImage::from_fn(12, 12, |x, y| image::Rgb([shade, x as u8, y as u8]));
        let mut out = Cursor::new(Vec::new());
        image::DynamicImage::ImageRgb8(img).write_to(&mut out, image::ImageFormat::Png).unwrap();
        out.into_inner()
    }
    fn temp(name: &str) -> PathBuf { let dir = std::env::temp_dir().join(format!("sheansuke-backlog-{name}-{}", uuid::Uuid::new_v4())); fs::create_dir_all(&dir).unwrap(); dir }
    fn fields<'a>(title: &'a str, criteria: &'a [String]) -> Fields<'a> { Fields { title, description: "do it", criteria, refs: &[] } }
    fn err<T>(r: io::Result<T>) -> String { r.err().map(|e| e.to_string()).unwrap_or_default() }

    #[test]
    fn saving_a_draft_only_stores_it() {
        let mut db = database();
        let crit = vec!["works".to_owned(), "  ".into(), "works".into(), "tested".into()];
        let (draft, duplicate) = create_in(&mut db, "d1", &Author::app(), &fields("  Add spawning ", &crit), None).unwrap();
        assert!(!duplicate);
        assert_eq!((draft.title.as_str(), draft.status.as_str(), draft.revision, draft.criteria.len()), ("Add spawning", "draft", 1, 2), "blank and repeated criteria are dropped");
        // Nothing but the draft exists: no flow, no plan, no queue entry.
        let queue: i64 = db.query_row("SELECT COUNT(*) FROM task_queue", [], |r| r.get(0)).unwrap();
        assert_eq!(queue, 0);
    }

    #[test]
    fn text_limits_and_codes() {
        let mut db = database();
        assert_eq!(err(create_in(&mut db, "d1", &Author::app(), &fields("   ", &[]), None)), "backlog.emptyTitle");
        assert_eq!(err(create_in(&mut db, "d1", &Author::app(), &fields(&"x".repeat(121), &[]), None)), "backlog.titleTooLong");
        let long = "y".repeat(MAX_DESCRIPTION_CHARS + 1);
        assert_eq!(err(create_in(&mut db, "d1", &Author::app(), &Fields { title: "t", description: &long, criteria: &[], refs: &[] }, None)), "backlog.textTooLong");
        let many: Vec<String> = (0..9).map(|n| format!("c{n}")).collect();
        assert_eq!(err(create_in(&mut db, "d1", &Author::app(), &fields("t", &many), None)), "backlog.tooManyCriteria");
        assert_eq!(err(create_in(&mut db, "d1", &Author::app(), &fields("t", &["z".repeat(241)]), None)), "backlog.criterionTooLong");
        assert_eq!(err(create_in(&mut db, "d1", &Author::app(), &fields("a\u{0007}b", &[]), None)), "backlog.invalidCharacters");
        assert_eq!(err(create_in(&mut db, "d1", &Author::app(), &Fields { title: "t", description: "", criteria: &[], refs: &["".into()] }, None)), "backlog.invalidReferences");
    }

    #[test]
    fn the_same_client_key_returns_the_first_draft_and_keys_are_per_caller_and_department() {
        let mut db = database();
        let a = Author { origin: "mcp", token_id: "t1".into(), token_name: Some("codex".into()) };
        let b = Author { origin: "mcp", token_id: "t2".into(), token_name: Some("claude".into()) };
        let (first, dup1) = create_in(&mut db, "d1", &a, &fields("First", &[]), Some("req-1")).unwrap();
        let (again, dup2) = create_in(&mut db, "d1", &a, &fields("Changed text", &[]), Some("req-1")).unwrap();
        assert!(!dup1 && dup2);
        assert_eq!((again.id.as_str(), again.title.as_str()), (first.id.as_str(), "First"));
        assert!(!create_in(&mut db, "d1", &b, &fields("Other caller", &[]), Some("req-1")).unwrap().1);
        assert!(!create_in(&mut db, "d2", &a, &fields("Other department", &[]), Some("req-1")).unwrap().1);
        assert_eq!(err(create_in(&mut db, "d1", &a, &fields("t", &[]), Some("bad key!"))), "backlog.invalidClientRef");
        let total: i64 = db.query_row("SELECT COUNT(*) FROM backlog_tasks", [], |r| r.get(0)).unwrap();
        assert_eq!(total, 3);
    }

    #[test]
    fn edits_check_the_revision_and_other_departments_cannot_reach_a_draft() {
        let mut db = database();
        let (draft, _) = create_in(&mut db, "d1", &Author::app(), &fields("One", &[]), None).unwrap();
        let edited = update_in(&mut db, "d1", &draft.id, &fields("One v2", &[]), Some(1)).unwrap();
        assert_eq!(edited.revision, 2);
        assert_eq!(update_in(&mut db, "d1", &draft.id, &fields("One v2", &[]), None).unwrap().revision, 2, "no change, no new revision");
        assert_eq!(err(update_in(&mut db, "d1", &draft.id, &fields("Old screen", &[]), Some(1))), "backlog.stale");
        assert_eq!(err(update_in(&mut db, "d2", &draft.id, &fields("Hijack", &[]), None)), "backlog.notFound");
        assert_eq!(err(get_in(&db, "d2", &draft.id)), "backlog.notFound");
        assert_eq!(err(delete_in(&mut db, &temp("x"), "d2", &draft.id)), "backlog.notFound");
        assert_eq!(list_in(&db, "d2", "", None, 0, 10).unwrap().1, 0);
    }

    #[test]
    fn a_queued_draft_cannot_be_deleted_and_a_free_one_can() {
        let mut db = database();
        let root = temp("delete");
        let (draft, _) = create_in(&mut db, "d1", &Author::app(), &fields("Gone", &[]), None).unwrap();
        db.execute("INSERT INTO task_queue(id, department_id, backlog_id, state, position, title, request) VALUES('q1','d1',?1,'pending',1,'Gone','x')", [&draft.id]).unwrap();
        set_status_in(&db, &draft.id, "queued").unwrap();
        assert_eq!(err(delete_in(&mut db, &root, "d1", &draft.id)), "backlog.queued");
        db.execute("UPDATE task_queue SET state='removed'", []).unwrap();
        set_status_in(&db, &draft.id, "draft").unwrap();
        delete_in(&mut db, &root, "d1", &draft.id).unwrap();
        assert_eq!(err(get_in(&db, "d1", &draft.id)), "backlog.notFound");
    }

    #[test]
    fn images_are_checked_stored_once_listed_without_data_and_removed_with_their_files() {
        let mut db = database();
        let root = temp("images");
        let (draft, _) = create_in(&mut db, "d1", &Author::app(), &fields("With pictures", &[]), None).unwrap();
        let image = add_image_in(&mut db, &root, "d1", &draft.id, r"C:\fake\dir\mockup.png", &png(10)).unwrap();
        assert_eq!((image.name.as_str(), image.format.as_str(), image.width), ("mockup.png", "png", 12), "only the leaf of the name is kept");
        assert_eq!(add_image_in(&mut db, &root, "d1", &draft.id, "same.png", &png(10)).unwrap().id, image.id, "the same bytes are not stored twice");
        let listed = list_in(&db, "d1", "", None, 0, 10).unwrap().0;
        assert_eq!(listed[0].images.len(), 1);
        assert!(!serde_json::to_string(&listed[0]).unwrap().contains("dataUrl"), "lists carry metadata only");
        assert_eq!(get_in(&db, "d1", &draft.id).unwrap().revision, 2, "references are part of what is queued");
        let thumb = image_content_in(&db, &root, "d1", &draft.id, &image.id, true).unwrap();
        assert!(thumb["dataUrl"].as_str().unwrap().starts_with("data:image/png;base64,"));
        // A file changed on disk is refused.
        let path = dir_of(&root, "d1").unwrap().join(format!("{}.png", image.id));
        fs::write(&path, png(99)).unwrap();
        assert_eq!(err(image_content_in(&db, &root, "d1", &draft.id, &image.id, false)), "artifact.altered");
        // Other departments and unknown images cannot read it.
        assert_eq!(err(image_content_in(&db, &root, "d2", &draft.id, &image.id, true)), "backlog.notFound");
        remove_image_in(&mut db, &root, "d1", &draft.id, &image.id).unwrap();
        assert!(!path.exists());
        assert_eq!(get_in(&db, "d1", &draft.id).unwrap().images.len(), 0);
    }

    #[test]
    fn invalid_or_oversized_images_are_refused_and_leave_nothing_behind() {
        let mut db = database();
        let root = temp("bad-images");
        let (draft, _) = create_in(&mut db, "d1", &Author::app(), &fields("Bad pictures", &[]), None).unwrap();
        assert_eq!(err(add_image_in(&mut db, &root, "d1", &draft.id, "empty.png", &[])), "artifact.empty");
        assert_eq!(err(add_image_in(&mut db, &root, "d1", &draft.id, "notes.txt", b"just text")), "artifact.unsupportedFormat");
        let mut fake = png(1); fake.truncate(40);
        assert_eq!(err(add_image_in(&mut db, &root, "d1", &draft.id, "cut.png", &fake)), "artifact.invalidImage");
        let big = vec![0x89; artifacts::MAX_BYTES + 1];
        assert_eq!(err(add_image_in(&mut db, &root, "d1", &draft.id, "huge.png", &big)), "artifact.tooLarge");
        assert_eq!(get_in(&db, "d1", &draft.id).unwrap().images.len(), 0);
        assert!(!dir_of(&root, "d1").unwrap().exists() || fs::read_dir(dir_of(&root, "d1").unwrap()).unwrap().count() == 0);
        for n in 0..MAX_IMAGES { add_image_in(&mut db, &root, "d1", &draft.id, "n.png", &png(n as u8 + 20)).unwrap(); }
        assert_eq!(err(add_image_in(&mut db, &root, "d1", &draft.id, "one-more.png", &png(250))), "backlog.imageLimit");
    }

    #[test]
    fn finished_drafts_are_trimmed_with_their_files() {
        let mut db = database();
        let root = temp("trim");
        let mut ids = Vec::new();
        for n in 0..(KEEP_COMPLETED + 2) {
            let (d, _) = create_in(&mut db, "d1", &Author::app(), &fields(&format!("t{n}"), &[]), None).unwrap();
            set_status_in(&db, &d.id, "completed").unwrap();
            db.execute("UPDATE backlog_tasks SET updated_at=?2 WHERE id=?1", params![d.id, format!("2026-01-01 00:{:02}:{:02}", n / 60, n % 60)]).unwrap();
            ids.push(d.id);
        }
        trim_completed_in(&db, &root, "d1").unwrap();
        let left: i64 = db.query_row("SELECT COUNT(*) FROM backlog_tasks", [], |r| r.get(0)).unwrap();
        assert_eq!(left, KEEP_COMPLETED);
        assert_eq!(err(get_in(&db, "d1", &ids[0])), "backlog.notFound", "the oldest went first");
    }
}
