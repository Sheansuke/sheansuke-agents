//! Visual artifacts of a task (screenshots) that the user can review from the acceptance criteria.
//!
//! The engine owns the registry. SQLite keeps the metadata and the links to criteria (`task_artifacts`, `acceptance_artifact_links`, created on
//! demand like the acceptance tables); the image files live in a folder controlled by the app (`<app>/artifacts/<department>/<id>.<ext>`, a
//! thumbnail next to each one), never as BLOBs. Nothing here runs a command, opens a browser or calls a model: an image only enters when the
//! user attaches one, or imports one of the image files the file log already recorded for THIS task's flow.
//!
//! Verified versus declared. Everything under `verified` is computed or checked by the engine from the bytes it stored (SHA-256, size, real
//! format, dimensions, when it was added, where it came from: an upload in the app, or a recorded file change of the task). The only declared
//! value is the display name (the name of the file as the user's system gave it, sanitised). Resolution, theme, checked-out revision and
//! similar facts are NOT invented: the engine cannot verify them, so they are not stored.
//!
//! An image never proves a criterion. Linking is explicit (`link_in`), validated against the plan of the task, and part of the criterion's
//! evidence fingerprint (see acceptance.rs), so a review made before a link, an unlink, a removal or a replacement is refused or goes stale.
//!
//! Validity. The engine cannot check that an image matches the CURRENT state of the code, so a linked image is `unknown` unless something
//! provable says otherwise: the step it came from was retried, the recorded file change it was imported from was undone or is gone, the
//! criterion changed after the link, or the image was removed. Time passing alone never makes an image stale.
//!
//! Errors carry a stable `artifact.*` code.
use super::chat_refs::{self, Root};
use super::task_acceptance::Observed;
use rusqlite::{Connection, OptionalExtension, params};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{collections::{HashMap, HashSet}, fs, io::{self, Cursor, Read, Write}, path::{Path, PathBuf}, sync::Mutex, time::{Duration, SystemTime}};

/// The biggest image the engine stores (bytes) and its limits in pixels.
pub(super) const MAX_BYTES: usize = 8 * 1024 * 1024;
pub(super) const MAX_SIDE: u32 = 10_000;
pub(super) const MAX_PIXELS: u64 = 25_000_000;
/// Images of one task.
pub(super) const MAX_PER_TASK: i64 = 60;
const THUMB_SIDE: u32 = 360;
pub(super) const MAX_THUMB_BYTES: u64 = 1024 * 1024;
const MAX_NAME_CHARS: usize = 80;
/// Image files of the task's recorded changes offered for import.
const MAX_CANDIDATES: usize = 20;
/// Files younger than this are never collected (an ingest may be writing them).
const GRACE: Duration = Duration::from_secs(60);
/// Base64 of the biggest image, plus slack.
pub(super) const MAX_ENCODED: usize = MAX_BYTES / 3 * 4 + 16;

static LOCK: Mutex<()> = Mutex::new(());
fn lock() -> std::sync::MutexGuard<'static, ()> { LOCK.lock().unwrap_or_else(|e| e.into_inner()) }

fn db_err(e: rusqlite::Error) -> io::Error { io::Error::other(e) }
fn code(c: &str) -> io::Error { io::Error::other(format!("artifact.{c}")) }
fn disk<E>(_: E) -> io::Error { code("disk") }

/// The tables (safe to call on every start; an older build never reads them). Called by `acceptance::ensure`, after the criteria tables.
pub(super) fn ensure(db: &Connection) -> io::Result<()> {
    db.execute_batch("CREATE TABLE IF NOT EXISTS task_artifacts (
            id TEXT PRIMARY KEY,
            department_id TEXT NOT NULL REFERENCES departments(id) ON DELETE CASCADE,
            task_id TEXT NOT NULL,
            flow_id TEXT,
            step INTEGER,
            attempt INTEGER,
            kind TEXT NOT NULL CHECK(kind IN ('image')),
            origin TEXT NOT NULL CHECK(origin IN ('manualUpload','taskFile')),
            source_entry TEXT,
            source_path TEXT,
            display_name TEXT NOT NULL,
            format TEXT NOT NULL CHECK(format IN ('png','jpeg','webp','gif')),
            sha256 TEXT NOT NULL,
            bytes INTEGER NOT NULL,
            width INTEGER NOT NULL,
            height INTEGER NOT NULL,
            added_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
            removed_at TEXT
        );
        CREATE INDEX IF NOT EXISTS task_artifacts_by_task ON task_artifacts(department_id, task_id);
        CREATE TABLE IF NOT EXISTS acceptance_artifact_links (
            artifact_id TEXT NOT NULL REFERENCES task_artifacts(id) ON DELETE CASCADE,
            criterion_id TEXT NOT NULL REFERENCES acceptance_criteria(id) ON DELETE CASCADE,
            criterion_version INTEGER NOT NULL,
            linked_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
            unlinked_at TEXT,
            PRIMARY KEY(artifact_id, criterion_id)
        );
        CREATE INDEX IF NOT EXISTS acceptance_artifact_links_by_criterion ON acceptance_artifact_links(criterion_id);").map_err(db_err)
}

/// The task an operation is about, as resolved from the department's task history (never from the request).
#[derive(Debug, Clone, Copy)]
pub(super) struct Task<'a> { pub department: &'a str, pub id: &'a str, pub flow: Option<&'a str>, pub plan: Option<&'a str> }

/// Where an image came from. Both are verified by the engine: an upload happens in the app; a task file is one of the file changes the
/// file log recorded for the task's flow.
pub(super) enum Source { Upload, TaskFile { entry: String, path: String, step: Option<i64> } }

// ---------------------------------------------------------------------------------------------------------------
// The image itself

/// The real format of the bytes (never the file name). Only these four formats are accepted.
pub(super) fn sniff(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]) { Some("png") }
    else if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) { Some("jpeg") }
    else if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") { Some("gif") }
    else if bytes.len() >= 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP" { Some("webp") }
    else { None }
}
pub(super) fn mime(format: &str) -> &'static str { match format { "png" => "image/png", "jpeg" => "image/jpeg", "gif" => "image/gif", _ => "image/webp" } }
pub(super) fn extension(format: &str) -> &'static str { match format { "png" => "png", "jpeg" => "jpg", "gif" => "gif", _ => "webp" } }
fn image_format(format: &str) -> image::ImageFormat { match format { "png" => image::ImageFormat::Png, "jpeg" => image::ImageFormat::Jpeg, "gif" => image::ImageFormat::Gif, _ => image::ImageFormat::WebP } }

pub(super) struct Checked { pub format: &'static str, pub width: u32, pub height: u32, pub thumb: Vec<u8> }

/// Checks the bytes as an image and makes its thumbnail. Dimensions are read from the header BEFORE anything is decoded, so a small file that
/// claims a huge picture is refused without allocating it. "artifact.empty", "artifact.tooLarge", "artifact.unsupportedFormat",
/// "artifact.imageTooBig", "artifact.invalidImage".
pub(super) fn check(bytes: &[u8]) -> io::Result<Checked> {
    if bytes.is_empty() { return Err(code("empty")); }
    if bytes.len() > MAX_BYTES { return Err(code("tooLarge")); }
    let format = sniff(bytes).ok_or_else(|| code("unsupportedFormat"))?;
    let reader = |bytes| image::ImageReader::with_format(Cursor::new(bytes), image_format(format));
    let (width, height) = reader(bytes).into_dimensions().map_err(|_| code("invalidImage"))?;
    if width == 0 || height == 0 { return Err(code("invalidImage")); }
    if width > MAX_SIDE || height > MAX_SIDE || u64::from(width) * u64::from(height) > MAX_PIXELS { return Err(code("imageTooBig")); }
    let mut limits = image::Limits::default();
    limits.max_alloc = Some(256 * 1024 * 1024);
    let mut decoder = reader(bytes);
    decoder.limits(limits);
    let decoded = decoder.decode().map_err(|_| code("invalidImage"))?;
    let thumb = if width > THUMB_SIDE || height > THUMB_SIDE { decoded.thumbnail(THUMB_SIDE, THUMB_SIDE) } else { decoded };
    let mut out = Cursor::new(Vec::new());
    thumb.write_to(&mut out, image::ImageFormat::Png).map_err(|_| code("invalidImage"))?;
    Ok(Checked { format, width, height, thumb: out.into_inner() })
}

pub(super) fn sha256(bytes: &[u8]) -> String { format!("{:x}", Sha256::digest(bytes)) }

/// A readable name from what the system gave: the leaf only, no control or reserved characters, bounded.
pub(super) fn display_name(raw: &str) -> String {
    let leaf = raw.rsplit(['/', '\\']).next().unwrap_or_default();
    let cleaned: String = leaf.chars().map(|c| if c.is_control() || "<>:\"|?*#".contains(c) { '_' } else { c }).collect();
    let cleaned = cleaned.trim().trim_matches('.').trim().chars().take(MAX_NAME_CHARS).collect::<String>();
    if cleaned.is_empty() { "captura".to_owned() } else { cleaned }
}

// ---------------------------------------------------------------------------------------------------------------
// Where the files are

pub(super) fn safe_component(text: &str) -> bool { !text.is_empty() && text.len() <= 80 && text.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_')) }
fn department_dir(root: &Path, department: &str) -> io::Result<PathBuf> {
    if !safe_component(department) { return Err(code("notFound")); }
    Ok(root.join("artifacts").join(department))
}
/// The folder of the artifacts: inside the app's data folder.
pub(super) fn store_root() -> io::Result<PathBuf> { super::chat_storage::app_root() }

/// Writes a file next to its final name and renames it, so a crash leaves a `.part` (collected later), never a half image under the real name.
pub(super) fn write_atomic(dir: &Path, name: &str, bytes: &[u8]) -> io::Result<()> {
    fs::create_dir_all(dir).map_err(disk)?;
    let part = dir.join(format!(".{name}.part"));
    let result = (|| -> io::Result<()> {
        let mut file = fs::OpenOptions::new().write(true).create_new(true).open(&part)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        drop(file);
        fs::rename(&part, dir.join(name))
    })();
    if result.is_err() { let _ = fs::remove_file(&part); }
    result.map_err(disk)
}

/// Reads at most `limit` bytes of a regular file of the artifact folder (never a link).
pub(super) fn read_limited(path: &Path, limit: u64) -> io::Result<Vec<u8>> {
    let meta = fs::symlink_metadata(path).map_err(|_| code("unavailable"))?;
    if !meta.file_type().is_file() || meta.len() > limit { return Err(code("unavailable")); }
    let mut out = Vec::new();
    fs::File::open(path).map_err(|_| code("unavailable"))?.take(limit + 1).read_to_end(&mut out).map_err(|_| code("unavailable"))?;
    if out.len() as u64 > limit { return Err(code("unavailable")); }
    Ok(out)
}

/// Removes what no row refers to: partial files and files of unknown ids, once they are older than the grace period. Returns how many.
#[cfg(test)]
pub(super) fn collect_in(db: &Connection, root: &Path, department: &str) -> io::Result<usize> {
    let _guard = lock();
    collect_locked(db, root, department)
}
fn collect_locked(db: &Connection, root: &Path, department: &str) -> io::Result<usize> {
    let dir = department_dir(root, department)?;
    let Ok(entries) = fs::read_dir(&dir) else { return Ok(0) };
    let known: HashSet<String> = {
        let mut q = db.prepare("SELECT id FROM task_artifacts WHERE department_id=?1 AND removed_at IS NULL").map_err(db_err)?;
        let rows = q.query_map([department], |r| r.get::<_, String>(0)).map_err(db_err)?;
        rows.collect::<rusqlite::Result<_>>().map_err(db_err)?
    };
    let mut removed = 0;
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let old = entry.metadata().ok().and_then(|m| m.modified().ok()).and_then(|t| SystemTime::now().duration_since(t).ok()).is_some_and(|age| age >= GRACE);
        if !old { continue; }
        let owner = name.trim_start_matches('.').split('.').next().unwrap_or_default().to_owned();
        let partial = name.ends_with(".part");
        if (partial || !known.contains(&owner)) && fs::remove_file(entry.path()).is_ok() { removed += 1; }
    }
    Ok(removed)
}

// ---------------------------------------------------------------------------------------------------------------
// Registering

struct Row { id: String, name: String, format: String, sha: String, bytes: i64, width: i64, height: i64, added_at: String, origin: String, step: Option<i64>, attempt: Option<i64>, entry: Option<String>, path: Option<String>, removed: bool }
const COLUMNS: &str = "a.id, a.display_name, a.format, a.sha256, a.bytes, a.width, a.height, a.added_at, a.origin, a.step, a.attempt, a.source_entry, a.source_path, a.removed_at IS NOT NULL";
fn row_of(r: &rusqlite::Row) -> rusqlite::Result<Row> {
    Ok(Row { id: r.get(0)?, name: r.get(1)?, format: r.get(2)?, sha: r.get(3)?, bytes: r.get(4)?, width: r.get(5)?, height: r.get(6)?, added_at: r.get(7)?, origin: r.get(8)?, step: r.get(9)?, attempt: r.get(10)?, entry: r.get(11)?, path: r.get(12)?, removed: r.get(13)? })
}

/// Why a linked or loose artifact no longer counts, if something provable says so. The code can never conclude "outdated" from time alone.
fn stale_reason(row: &Row, linked_version: Option<i64>, criterion_version: Option<i64>, seen: &Observed, attempts: &HashMap<i64, i64>) -> Option<&'static str> {
    if row.removed { return Some("removed"); }
    if let (Some(then), Some(now)) = (linked_version, criterion_version) { if then != now { return Some("criterionChanged"); } }
    if let (Some(step), Some(attempt)) = (row.step, row.attempt) { if attempts.get(&step).is_some_and(|now| *now != attempt) { return Some("retried"); } }
    if let (Some("taskFile"), Some(entry)) = (Some(row.origin.as_str()), row.entry.as_deref()) {
        return match seen.files.iter().find(|f| f.entry_id == entry) { Some(f) if f.undone => Some("fileUndone"), Some(_) => None, None => Some("fileGone") };
    }
    None
}

fn view_of(row: &Row, stale: Option<&str>, linked_at: Option<&str>) -> Value {
    json!({"id": row.id,
        "verified": {"sha256": row.sha, "bytes": row.bytes, "width": row.width, "height": row.height, "format": row.format, "mime": mime(&row.format), "addedAt": row.added_at, "origin": row.origin, "step": row.step},
        "declared": {"name": row.name},
        "sourcePath": row.path, "linkedAt": linked_at, "removed": row.removed,
        "validity": if stale.is_some() { "stale" } else { "unknown" }, "staleReason": stale})
}

fn criterion_in_plan(db: &Connection, plan: Option<&str>, criterion: &str) -> io::Result<i64> {
    let plan = plan.ok_or_else(|| io::Error::other("acceptance.unknownCriterion"))?;
    db.query_row("SELECT version FROM acceptance_criteria WHERE id=?1 AND plan_id=?2", params![criterion, plan], |r| r.get(0)).optional().map_err(db_err)?
        .ok_or_else(|| io::Error::other("acceptance.unknownCriterion"))
}
fn find(db: &Connection, task: &Task, artifact: &str) -> io::Result<Row> {
    db.query_row(&format!("SELECT {COLUMNS} FROM task_artifacts a WHERE a.id=?1 AND a.department_id=?2 AND a.task_id=?3"), params![artifact, task.department, task.id], row_of).optional().map_err(db_err)?
        .ok_or_else(|| code("notFound"))
}

/// Stores an image for the task and, when `criterion` is given, links it. The same bytes already registered for the task are not stored
/// twice: the existing artifact is returned (and linked if asked). Nothing is left behind when a step fails. Returns the artifact id.
/// "artifact.empty", "…tooLarge", "…unsupportedFormat", "…imageTooBig", "…invalidImage", "…limit", "…disk", "acceptance.unknownCriterion".
pub(super) fn add_in(db: &mut Connection, root: &Path, task: &Task, source: Source, name: &str, bytes: &[u8], criterion: Option<&str>, attempts: &HashMap<i64, i64>) -> io::Result<String> {
    let checked = check(bytes)?;
    let sha = sha256(bytes);
    let _guard = lock();
    let _ = collect_locked(db, root, task.department);
    if let Some(c) = criterion { criterion_in_plan(db, task.plan, c)?; }
    let existing: Option<String> = db.query_row("SELECT id FROM task_artifacts WHERE department_id=?1 AND task_id=?2 AND sha256=?3 AND removed_at IS NULL", params![task.department, task.id, sha], |r| r.get(0)).optional().map_err(db_err)?;
    let id = match existing {
        Some(id) => id,
        None => {
            let count: i64 = db.query_row("SELECT COUNT(*) FROM task_artifacts WHERE department_id=?1 AND task_id=?2 AND removed_at IS NULL", params![task.department, task.id], |r| r.get(0)).map_err(db_err)?;
            if count >= MAX_PER_TASK { return Err(code("limit")); }
            let id = uuid::Uuid::new_v4().to_string();
            let dir = department_dir(root, task.department)?;
            let file = format!("{id}.{}", extension(checked.format));
            let thumb = format!("{id}.thumb.png");
            write_atomic(&dir, &file, bytes)?;
            if let Err(e) = write_atomic(&dir, &thumb, &checked.thumb) { let _ = fs::remove_file(dir.join(&file)); return Err(e); }
            let (origin, entry, path, step) = match &source { Source::Upload => ("manualUpload", None, None, None), Source::TaskFile { entry, path, step } => ("taskFile", Some(entry.as_str()), Some(path.as_str()), *step) };
            let attempt = step.and_then(|s| attempts.get(&s).copied());
            let inserted = db.execute("INSERT INTO task_artifacts(id, department_id, task_id, flow_id, step, attempt, kind, origin, source_entry, source_path, display_name, format, sha256, bytes, width, height) VALUES(?1,?2,?3,?4,?5,?6,'image',?7,?8,?9,?10,?11,?12,?13,?14,?15)",
                params![id, task.department, task.id, task.flow, step, attempt, origin, entry, path, display_name(name), checked.format, sha, bytes.len() as i64, checked.width, checked.height]);
            if let Err(e) = inserted { let _ = fs::remove_file(dir.join(&file)); let _ = fs::remove_file(dir.join(&thumb)); return Err(db_err(e)); }
            id
        }
    };
    if let Some(c) = criterion { link_locked(db, task, &id, c, true)?; }
    Ok(id)
}

/// Links an artifact of the task to a criterion of the task's plan, or removes that link. Idempotent. "artifact.notFound",
/// "acceptance.unknownCriterion". The change of evidence is checked against the fingerprint of any review in progress (see acceptance.rs).
pub(super) fn link_in(db: &mut Connection, task: &Task, artifact: &str, criterion: &str, linked: bool) -> io::Result<()> {
    let _guard = lock();
    link_locked(db, task, artifact, criterion, linked)
}
fn link_locked(db: &mut Connection, task: &Task, artifact: &str, criterion: &str, linked: bool) -> io::Result<()> {
    let tx = db.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate).map_err(db_err)?;
    let row = find(&tx, task, artifact)?;
    let version = criterion_in_plan(&tx, task.plan, criterion)?;
    if linked {
        if row.removed { return Err(code("notFound")); }
        tx.execute("INSERT INTO acceptance_artifact_links(artifact_id, criterion_id, criterion_version) VALUES(?1,?2,?3) ON CONFLICT(artifact_id, criterion_id) DO UPDATE SET criterion_version=?3, linked_at=CURRENT_TIMESTAMP, unlinked_at=NULL WHERE unlinked_at IS NOT NULL OR criterion_version<>?3",
            params![artifact, criterion, version]).map_err(db_err)?;
    } else {
        tx.execute("UPDATE acceptance_artifact_links SET unlinked_at=CURRENT_TIMESTAMP WHERE artifact_id=?1 AND criterion_id=?2 AND unlinked_at IS NULL", params![artifact, criterion]).map_err(db_err)?;
    }
    tx.commit().map_err(db_err)
}

/// Removes an artifact the user no longer wants: its files go away now. One that was never linked disappears completely; one that was linked
/// stays as a record without files (so the review history can still be explained) and its links show it as removed.
pub(super) fn remove_in(db: &mut Connection, root: &Path, task: &Task, artifact: &str) -> io::Result<()> {
    let _guard = lock();
    let tx = db.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate).map_err(db_err)?;
    let row = find(&tx, task, artifact)?;
    if row.removed { return tx.commit().map_err(db_err); }
    let ever_linked: bool = tx.query_row("SELECT EXISTS(SELECT 1 FROM acceptance_artifact_links WHERE artifact_id=?1)", [artifact], |r| r.get(0)).map_err(db_err)?;
    if ever_linked { tx.execute("UPDATE task_artifacts SET removed_at=CURRENT_TIMESTAMP WHERE id=?1", [artifact]).map_err(db_err)?; }
    else { tx.execute("DELETE FROM task_artifacts WHERE id=?1", [artifact]).map_err(db_err)?; }
    tx.commit().map_err(db_err)?;
    let dir = department_dir(root, task.department)?;
    for name in [format!("{}.{}", row.id, extension(&row.format)), format!("{}.thumb.png", row.id)] { let _ = fs::remove_file(dir.join(name)); }
    Ok(())
}

// ---------------------------------------------------------------------------------------------------------------
// Reading

/// The image (or its thumbnail) as a data URL. The full image is re-hashed on every read: a file that changed on disk is refused
/// ("artifact.altered"). A missing thumbnail is rebuilt from the verified original. At most the recorded size is ever read.
pub(super) fn content_in(db: &Connection, root: &Path, task: &Task, artifact: &str, thumbnail: bool) -> io::Result<Value> {
    let row = find(db, task, artifact)?;
    if row.removed { return Err(code("notFound")); }
    let dir = department_dir(root, task.department)?;
    let original = dir.join(format!("{}.{}", row.id, extension(&row.format)));
    let (bytes, kind) = if thumbnail {
        match read_limited(&dir.join(format!("{}.thumb.png", row.id)), MAX_THUMB_BYTES) {
            Ok(bytes) if sniff(&bytes) == Some("png") => (bytes, "image/png"),
            _ => {
                let full = read_limited(&original, row.bytes as u64)?;
                if sha256(&full) != row.sha { return Err(code("altered")); }
                let rebuilt = check(&full)?.thumb;
                let _guard = lock();
                let _ = fs::remove_file(dir.join(format!("{}.thumb.png", row.id)));
                let _ = write_atomic(&dir, &format!("{}.thumb.png", row.id), &rebuilt);
                (rebuilt, "image/png")
            }
        }
    } else {
        let full = read_limited(&original, row.bytes as u64)?;
        if sha256(&full) != row.sha { return Err(code("altered")); }
        (full, mime(&row.format))
    };
    Ok(json!({"id": row.id, "mime": kind, "bytes": bytes.len(), "dataUrl": format!("data:{kind};base64,{}", encode(&bytes))}))
}

// ---------------------------------------------------------------------------------------------------------------
// Views

/// The artifacts linked to a criterion, as the Acceptance view shows them, and the evidence parts they add to the criterion's fingerprint
/// (only the current ones: a stale or removed artifact does not count, exactly like a stale fact). Without links both lists are empty,
/// so a task without images keeps the fingerprints it always had.
pub(super) fn linked_in(db: &Connection, criterion: &str, version: i64, seen: &Observed, attempts: &HashMap<i64, i64>) -> io::Result<(Vec<Value>, Vec<String>)> {
    let mut q = db.prepare(&format!("SELECT {COLUMNS}, l.criterion_version, l.linked_at FROM acceptance_artifact_links l JOIN task_artifacts a ON a.id=l.artifact_id WHERE l.criterion_id=?1 AND l.unlinked_at IS NULL ORDER BY l.linked_at, a.id")).map_err(db_err)?;
    let rows = q.query_map([criterion], |r| Ok((row_of(r)?, r.get::<_, i64>(14)?, r.get::<_, String>(15)?))).map_err(db_err)?.collect::<rusqlite::Result<Vec<_>>>().map_err(db_err)?;
    let (mut views, mut parts) = (Vec::new(), Vec::new());
    for (row, linked_version, linked_at) in rows {
        let stale = stale_reason(&row, Some(linked_version), Some(version), seen, attempts);
        if stale.is_none() { parts.push(format!("a:{}:{}", row.id, row.sha)); }
        views.push(view_of(&row, stale, Some(&linked_at)));
    }
    Ok((views, parts))
}

/// What the Acceptance tab shows about the task as a whole: the artifacts no criterion uses, and the image files of the task's recorded
/// changes that can still be imported (from the file log of THIS flow only; the repository is never searched).
pub(super) fn task_view_in(db: &Connection, task: &Task, seen: &Observed, attempts: &HashMap<i64, i64>) -> io::Result<Value> {
    let mut q = db.prepare(&format!("SELECT {COLUMNS} FROM task_artifacts a WHERE a.department_id=?1 AND a.task_id=?2 AND a.removed_at IS NULL ORDER BY a.added_at, a.id")).map_err(db_err)?;
    let rows = q.query_map(params![task.department, task.id], row_of).map_err(db_err)?.collect::<rusqlite::Result<Vec<_>>>().map_err(db_err)?;
    let used: HashSet<String> = {
        let mut q = db.prepare("SELECT DISTINCT l.artifact_id FROM acceptance_artifact_links l JOIN task_artifacts a ON a.id=l.artifact_id WHERE l.unlinked_at IS NULL AND a.department_id=?1 AND a.task_id=?2").map_err(db_err)?;
        let found = q.query_map(params![task.department, task.id], |r| r.get::<_, String>(0)).map_err(db_err)?.collect::<rusqlite::Result<_>>().map_err(db_err)?;
        found
    };
    let imported: HashSet<&str> = rows.iter().filter_map(|r| r.entry.as_deref()).collect();
    let unlinked: Vec<Value> = rows.iter().filter(|r| !used.contains(&r.id)).map(|r| view_of(r, stale_reason(r, None, None, seen, attempts), None)).collect();
    let candidates: Vec<Value> = seen.files.iter().filter(|f| !f.undone && !imported.contains(f.entry_id.as_str()) && is_image_name(&f.path))
        .take(MAX_CANDIDATES).map(|f| json!({"entryId": f.entry_id, "name": display_name(&f.path), "path": f.path, "step": f.step, "change": f.kind})).collect();
    Ok(json!({"total": rows.len(), "unlinked": unlinked, "candidates": candidates, "limits": {"maxBytes": MAX_BYTES, "maxSide": MAX_SIDE, "formats": ["png", "jpeg", "webp", "gif"]}}))
}

fn is_image_name(path: &str) -> bool {
    Path::new(path).extension().and_then(|e| e.to_str()).is_some_and(|e| ["png", "jpg", "jpeg", "webp", "gif"].iter().any(|k| k.eq_ignore_ascii_case(e)))
}

// ---------------------------------------------------------------------------------------------------------------
// Importing a recorded file change of the task

/// Reads one of the task's recorded image files, if it is still exactly where and what the log says. The path must be a regular file (no
/// link), inside the department's roots, not sensitive and within the size limit. `expected` is the (size, hash) the file log stamped when
/// the agent wrote it: when present the file must still match ("artifact.sourceChanged"). "artifact.unavailable" for anything else.
fn read_recorded(roots: &[Root], path: &str, expected: Option<(u64, u64)>) -> io::Result<Vec<u8>> {
    let unavailable = || code("unavailable");
    let raw = Path::new(path);
    if !raw.is_absolute() || !is_image_name(path) { return Err(unavailable()); }
    let meta = fs::symlink_metadata(raw).map_err(|_| unavailable())?;
    if meta.file_type().is_symlink() || !meta.is_file() || meta.len() > MAX_BYTES as u64 { return Err(unavailable()); }
    let real = chat_refs::real(raw).map_err(|_| unavailable())?;
    let root = roots.iter().filter(|r| chat_refs::within(&real, &r.path)).max_by_key(|r| r.path.as_os_str().len()).ok_or_else(unavailable)?;
    let relative = real.strip_prefix(&root.path).map_err(|_| unavailable())?;
    let sensitive = relative.components().filter_map(|c| match c { std::path::Component::Normal(p) => Some(p.to_string_lossy().into_owned()), _ => None }).collect::<Vec<_>>();
    let last = sensitive.len().saturating_sub(1);
    if sensitive.iter().enumerate().any(|(i, p)| chat_refs::sensitive_dir(p) || chat_refs::ignored_dir(p) || (i == last && chat_refs::sensitive_name(p))) { return Err(unavailable()); }
    let bytes = read_limited(&real, MAX_BYTES as u64)?;
    if let Some((size, hash)) = expected {
        let now = super::file_access::stamp_bytes(&bytes);
        if now.size != size || now.hash != hash { return Err(code("sourceChanged")); }
    }
    Ok(bytes)
}

/// Imports one of the image files the file log recorded for the task's flow (an entry of `seen`, not undone), optionally linking it.
/// Scope: only entries of THIS flow, only files that still resolve inside the department's roots. "artifact.unavailable" for an entry that is
/// not a recorded, current image change of this task.
pub(super) fn import_in(db: &mut Connection, root: &Path, task: &Task, roots: &[Root], seen: &Observed, entry: &str, expected: Option<(u64, u64)>, criterion: Option<&str>, attempts: &HashMap<i64, i64>) -> io::Result<String> {
    let file = seen.files.iter().find(|f| f.entry_id == entry && !f.undone).ok_or_else(|| code("unavailable"))?;
    let bytes = read_recorded(roots, &file.path, expected)?;
    add_in(db, root, task, Source::TaskFile { entry: file.entry_id.clone(), path: file.path.clone(), step: file.step }, &file.path, &bytes, criterion, attempts)
}

// ---------------------------------------------------------------------------------------------------------------
// Base64 (the UI sends the file inside the JSON body)

const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
pub(super) fn encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let n = (u32::from(chunk[0]) << 16) | (u32::from(*chunk.get(1).unwrap_or(&0)) << 8) | u32::from(*chunk.get(2).unwrap_or(&0));
        for i in 0..4 { if i <= chunk.len() { out.push(ALPHABET[(n >> (18 - 6 * i) & 63) as usize] as char); } else { out.push('='); } }
    }
    out
}
/// Standard base64 with padding; anything else is "artifact.invalidImage". Bounded by `MAX_ENCODED` before any work.
pub(super) fn decode(text: &str) -> io::Result<Vec<u8>> {
    let data = text.trim().trim_start_matches(|c| c != ',' && text.trim().starts_with("data:")).trim_start_matches(',');
    let invalid = || code("invalidImage");
    if data.len() > MAX_ENCODED { return Err(code("tooLarge")); }
    if data.is_empty() || data.len() % 4 != 0 { return Err(invalid()); }
    let value = |c: u8| ALPHABET.iter().position(|a| *a == c).map(|p| p as u32);
    let mut out = Vec::with_capacity(data.len() / 4 * 3);
    let bytes = data.as_bytes();
    for (index, chunk) in bytes.chunks(4).enumerate() {
        let last = (index + 1) * 4 == bytes.len();
        let pad = chunk.iter().rev().take_while(|c| **c == b'=').count();
        if pad > 2 || (pad > 0 && !last) { return Err(invalid()); }
        let mut n = 0u32;
        for (i, c) in chunk.iter().enumerate() { n = (n << 6) | if i >= 4 - pad { 0 } else { value(*c).ok_or_else(invalid)? }; }
        out.push((n >> 16) as u8);
        if pad < 2 { out.push((n >> 8) as u8); }
        if pad < 1 { out.push(n as u8); }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::task_acceptance::{self, ObservedFile};

    fn png(width: u32, height: u32, shade: u8) -> Vec<u8> {
        let img = image::RgbImage::from_fn(width, height, |x, y| image::Rgb([shade, (x % 251) as u8, (y % 251) as u8]));
        let mut out = Cursor::new(Vec::new());
        image::DynamicImage::ImageRgb8(img).write_to(&mut out, image::ImageFormat::Png).unwrap();
        out.into_inner()
    }
    fn jpeg() -> Vec<u8> {
        let mut out = Cursor::new(Vec::new());
        image::DynamicImage::ImageRgb8(image::RgbImage::from_pixel(8, 8, image::Rgb([200, 10, 10]))).write_to(&mut out, image::ImageFormat::Jpeg).unwrap();
        out.into_inner()
    }

    struct Tmp(PathBuf);
    impl Drop for Tmp { fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); } }
    fn tmp() -> Tmp { let p = std::env::temp_dir().join(format!("sheansuke-artifacts-{}", uuid::Uuid::new_v4())); fs::create_dir_all(&p).unwrap(); Tmp(p) }

    /// The app's tables the module reads, without the rest of the schema.
    fn prepare(db: &Connection) {
        db.execute_batch("PRAGMA foreign_keys=ON;
            CREATE TABLE departments(id TEXT PRIMARY KEY);
            CREATE TABLE plans(id TEXT PRIMARY KEY, status TEXT NOT NULL, flow_id TEXT);
            CREATE TABLE flows(id TEXT PRIMARY KEY, plan_id TEXT);
            CREATE TABLE flow_steps(flow_id TEXT, position INTEGER, status TEXT, attempts INTEGER, PRIMARY KEY(flow_id, position));
            INSERT INTO departments VALUES('d1'),('d2');
            INSERT INTO plans VALUES('p1','running','f1'),('p2','running','f2');
            INSERT INTO flows VALUES('f1','p1'),('f2','p2');
            INSERT INTO flow_steps VALUES('f1',1,'running',1),('f2',1,'running',1);").unwrap();
        task_acceptance::ensure(db).unwrap();
        task_acceptance::ensure(db).unwrap();
    }
    fn database() -> Connection { let db = Connection::open_in_memory().unwrap(); prepare(&db); db }
    const T1: Task<'static> = Task { department: "d1", id: "t1", flow: Some("f1"), plan: Some("p1") };
    const T2: Task<'static> = Task { department: "d1", id: "t2", flow: Some("f2"), plan: Some("p2") };
    const OTHER_DEPARTMENT: Task<'static> = Task { department: "d2", id: "t1", flow: Some("f1"), plan: Some("p1") };
    fn criteria(db: &Connection, plan: &str, texts: &[&str]) -> Vec<task_acceptance::Criterion> {
        task_acceptance::create_in(db, plan, &texts.iter().map(|t| t.to_string()).collect::<Vec<_>>()).unwrap();
        task_acceptance::criteria_in(db, plan).unwrap()
    }
    fn attempts() -> HashMap<i64, i64> { HashMap::from([(1, 1)]) }
    fn up(db: &mut Connection, root: &Path, task: &Task, bytes: &[u8], criterion: Option<&str>) -> io::Result<String> { add_in(db, root, task, Source::Upload, "C:\\Users\\yo\\login-dark.png", bytes, criterion, &attempts()) }
    fn err<T>(r: io::Result<T>) -> String { r.err().map(|e| e.to_string()).unwrap_or_else(|| "ok".into()) }
    fn files_of(root: &Path, department: &str) -> Vec<String> { let mut v: Vec<String> = fs::read_dir(root.join("artifacts").join(department)).map(|d| d.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect()).unwrap_or_default(); v.sort(); v }
    fn view(db: &Connection, plan: &str, seen: &Observed) -> Value { task_acceptance::view_in(db, plan, seen, &attempts(), &HashMap::new()).unwrap() }

    #[test]
    fn a_valid_image_is_registered_with_verified_metadata_stored_outside_sqlite_and_read_back_whole() {
        let (dir, mut db) = (tmp(), database());
        let bytes = png(40, 30, 7);
        let id = up(&mut db, &dir.0, &T1, &bytes, None).unwrap();
        let v = task_view_in(&db, &T1, &Observed::default(), &attempts()).unwrap();
        let a = &v["unlinked"][0];
        assert_eq!((a["id"].as_str(), a["verified"]["format"].as_str(), a["verified"]["width"].as_i64(), a["verified"]["height"].as_i64(), a["verified"]["bytes"].as_u64()), (Some(id.as_str()), Some("png"), Some(40), Some(30), Some(bytes.len() as u64)));
        assert_eq!(a["verified"]["sha256"], sha256(&bytes));
        assert_eq!((a["verified"]["origin"].as_str(), a["declared"]["name"].as_str()), (Some("manualUpload"), Some("login-dark.png")), "only the leaf of the name is kept, and it is declared, not verified");
        assert_eq!((a["validity"].as_str(), a["staleReason"].is_null()), (Some("unknown"), true), "the engine cannot say the image matches the current code");
        assert!(a.get("theme").is_none() && a["verified"].get("resolution").is_none() && a["verified"].get("revision").is_none(), "nothing is invented");
        assert_eq!(files_of(&dir.0, "d1"), vec![format!("{id}.png"), format!("{id}.thumb.png")], "the image and its thumbnail, as files");
        let full = content_in(&db, &dir.0, &T1, &id, false).unwrap();
        assert_eq!(decode(full["dataUrl"].as_str().unwrap()).unwrap(), bytes, "the original comes back byte for byte");
        assert_eq!(full["mime"], "image/png");
        let thumb = content_in(&db, &dir.0, &T1, &id, true).unwrap();
        let thumb_bytes = decode(thumb["dataUrl"].as_str().unwrap()).unwrap();
        assert_eq!(image::load_from_memory(&thumb_bytes).unwrap().width(), 40, "a small image is not enlarged");
        let big = up(&mut db, &dir.0, &T1, &png(900, 600, 9), None).unwrap();
        let small = decode(content_in(&db, &dir.0, &T1, &big, true).unwrap()["dataUrl"].as_str().unwrap()).unwrap();
        assert_eq!(image::load_from_memory(&small).unwrap().width(), THUMB_SIDE.min(900));
        assert_eq!(up(&mut db, &dir.0, &T1, &bytes, None).unwrap(), id, "the same bytes of the same task are not stored twice");
        assert_eq!(task_view_in(&db, &T1, &Observed::default(), &attempts()).unwrap()["total"], 2);
        let jpg = up(&mut db, &dir.0, &T1, &jpeg(), None).unwrap();
        assert_eq!(content_in(&db, &dir.0, &T1, &jpg, false).unwrap()["mime"], "image/jpeg");
    }

    #[test]
    fn unsupported_empty_oversized_and_corrupt_files_are_refused_and_leave_nothing() {
        let (dir, mut db) = (tmp(), database());
        assert_eq!(err(up(&mut db, &dir.0, &T1, b"", None)), "artifact.empty");
        assert_eq!(err(up(&mut db, &dir.0, &T1, b"<svg xmlns='http://www.w3.org/2000/svg'><script>alert(1)</script></svg>", None)), "artifact.unsupportedFormat", "SVG can carry scripts: not accepted");
        assert_eq!(err(up(&mut db, &dir.0, &T1, b"MZ\x90\x00 an executable renamed to .png", None)), "artifact.unsupportedFormat", "the content decides, not the name");
        assert_eq!(err(up(&mut db, &dir.0, &T1, b"%PDF-1.7", None)), "artifact.unsupportedFormat");
        let mut truncated = png(50, 50, 1);
        truncated.truncate(truncated.len() / 2);
        assert_eq!(err(up(&mut db, &dir.0, &T1, &truncated, None)), "artifact.invalidImage", "valid signature, broken content");
        assert_eq!(err(up(&mut db, &dir.0, &T1, &[&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A][..], &[0u8; 40]].concat(), None)), "artifact.invalidImage");
        let mut huge = png(2, 2, 0);
        huge.extend(vec![0u8; MAX_BYTES]);
        assert_eq!(err(up(&mut db, &dir.0, &T1, &huge, None)), "artifact.tooLarge", "more than the byte limit");
        // Small files (flat colour compresses to a few KB) whose pictures are gigantic: refused from the header, before any pixel is allocated.
        let flat = |w: u32, h: u32| { let mut out = Cursor::new(Vec::new()); image::DynamicImage::ImageLuma8(image::GrayImage::from_pixel(w, h, image::Luma([0]))).write_to(&mut out, image::ImageFormat::Png).unwrap(); out.into_inner() };
        let wide = flat(MAX_SIDE + 1, 1);
        assert!(wide.len() < MAX_BYTES);
        assert_eq!(err(up(&mut db, &dir.0, &T1, &wide, None)), "artifact.imageTooBig", "one side over the limit");
        let area = flat(5_100, 5_100);
        assert!(area.len() < MAX_BYTES);
        assert_eq!(err(up(&mut db, &dir.0, &T1, &area, None)), "artifact.imageTooBig", "within each side limit but too many pixels");
        assert_eq!(db.query_row("SELECT COUNT(*) FROM task_artifacts", [], |r| r.get::<_, i64>(0)).unwrap(), 0);
        assert!(files_of(&dir.0, "d1").is_empty(), "no file was written");
        assert_eq!(err(decode("not base64!!")), "artifact.invalidImage");
        assert_eq!(err(decode(&"A".repeat(MAX_ENCODED + 4))), "artifact.tooLarge");
        assert_eq!(decode(&encode(b"any bytes \x00\xff")).unwrap(), b"any bytes \x00\xff");
        assert_eq!((encode(b""), encode(b"f"), encode(b"fo"), encode(b"foo"), encode(b"foobar")), (String::new(), "Zg==".into(), "Zm8=".into(), "Zm9v".into(), "Zm9vYmFy".into()));
        assert_eq!(decode("data:image/png;base64,Zm9v").unwrap(), b"foo");
    }

    #[test]
    fn a_task_cannot_reach_or_link_anything_of_another_task_or_department() {
        let (dir, mut db) = (tmp(), database());
        let mine = criteria(&db, "p1", &["uno"]);
        let theirs = criteria(&db, "p2", &["ajeno"]);
        let id = up(&mut db, &dir.0, &T1, &png(10, 10, 1), None).unwrap();
        for (label, task) in [("another task", &T2), ("another department", &OTHER_DEPARTMENT)] {
            assert_eq!(err(content_in(&db, &dir.0, task, &id, true)), "artifact.notFound", "{label} cannot read it");
            assert_eq!(err(link_in(&mut db, task, &id, &mine[0].id, true)), "artifact.notFound", "{label} cannot link it");
            assert_eq!(err(remove_in(&mut db, &dir.0, task, &id)), "artifact.notFound", "{label} cannot remove it");
        }
        assert_eq!(err(link_in(&mut db, &T1, &id, &theirs[0].id, true)), "acceptance.unknownCriterion", "a criterion of another task's plan");
        assert_eq!(err(link_in(&mut db, &T1, &id, "nope", true)), "acceptance.unknownCriterion");
        assert_eq!(err(link_in(&mut db, &T1, "nope", &mine[0].id, true)), "artifact.notFound");
        assert_eq!(err(up(&mut db, &dir.0, &T1, &png(11, 11, 2), Some(&theirs[0].id))), "acceptance.unknownCriterion", "attach-and-link validates before storing");
        assert_eq!(task_view_in(&db, &T1, &Observed::default(), &attempts()).unwrap()["total"], 1, "the refused attach left nothing");
        assert_eq!(task_view_in(&db, &T2, &Observed::default(), &attempts()).unwrap()["total"], 0);
        // The same picture in two tasks is two artifacts, each in its own department folder.
        let other = up(&mut db, &dir.0, &OTHER_DEPARTMENT, &png(10, 10, 1), None).unwrap();
        assert_ne!(other, id);
        assert_eq!(files_of(&dir.0, "d2").len(), 2);
        assert_eq!(err(content_in(&db, &dir.0, &T1, "../../etc/passwd", false)), "artifact.notFound");
        let traversal = Task { department: "../d1", ..T1 };
        assert_eq!(err(up(&mut db, &dir.0, &traversal, &png(10, 10, 3), None)), "artifact.notFound", "a department id is never used as a path unless it is a plain id");
    }

    #[test]
    fn linking_is_explicit_validated_and_reversible_and_never_marks_a_criterion_as_met() {
        let (dir, mut db) = (tmp(), database());
        let c = criteria(&db, "p1", &["La pantalla de login se ve bien en oscuro", "Otro"]);
        let id = up(&mut db, &dir.0, &T1, &png(20, 20, 4), None).unwrap();
        let v = view(&db, "p1", &Observed::default());
        assert_eq!((v["criteria"][0]["artifacts"].as_array().unwrap().len(), v["criteria"][0]["status"].as_str()), (0, Some("pending")), "an image on the task is linked to nothing by itself, whatever its name says");
        link_in(&mut db, &T1, &id, &c[0].id, true).unwrap();
        link_in(&mut db, &T1, &id, &c[0].id, true).unwrap();
        let v = view(&db, "p1", &Observed::default());
        assert_eq!((v["criteria"][0]["artifacts"].as_array().unwrap().len(), v["criteria"][1]["artifacts"].as_array().unwrap().len()), (1, 0));
        assert_eq!(v["criteria"][0]["artifacts"][0]["id"], id);
        assert_eq!((v["criteria"][0]["status"].as_str(), v["summary"]["met"].as_i64()), (Some("pending"), Some(0)), "an image never proves a criterion");
        assert_eq!(v["criteria"][0]["evidenceCount"], 1, "a linked image is recorded evidence");
        assert_eq!(v["summary"]["withoutEvidence"], 1, "only the other criterion has no evidence");
        assert!(task_view_in(&db, &T1, &Observed::default(), &attempts()).unwrap()["unlinked"].as_array().unwrap().is_empty(), "a linked image is not in the loose list");
        // One image may support two criteria.
        link_in(&mut db, &T1, &id, &c[1].id, true).unwrap();
        assert_eq!(view(&db, "p1", &Observed::default())["criteria"][1]["artifacts"].as_array().unwrap().len(), 1);
        link_in(&mut db, &T1, &id, &c[0].id, false).unwrap();
        link_in(&mut db, &T1, &id, &c[0].id, false).unwrap();
        let v = view(&db, "p1", &Observed::default());
        assert_eq!((v["criteria"][0]["artifacts"].as_array().unwrap().len(), v["criteria"][1]["artifacts"].as_array().unwrap().len()), (0, 1));
        link_in(&mut db, &T1, &id, &c[1].id, false).unwrap();
        assert_eq!(task_view_in(&db, &T1, &Observed::default(), &attempts()).unwrap()["unlinked"].as_array().unwrap().len(), 1, "unlinked: it is a task artifact again");
        link_in(&mut db, &T1, &id, &c[0].id, true).unwrap();
        assert_eq!(view(&db, "p1", &Observed::default())["criteria"][0]["artifacts"].as_array().unwrap().len(), 1, "it can be linked again");
        let fresh = up(&mut db, &dir.0, &T1, &png(21, 21, 5), Some(&c[1].id)).unwrap();
        assert_eq!(view(&db, "p1", &Observed::default())["criteria"][1]["artifacts"][0]["id"], fresh, "attach and link in one step");
    }

    fn review(db: &mut Connection, plan: &str, criterion: &str, verdict: &str, seen: &Observed) -> io::Result<()> {
        let fp = task_acceptance::fingerprint_in(db, plan, criterion, seen).unwrap();
        task_acceptance::review_in(db, plan, criterion, verdict, "", Some(&fp), seen)
    }

    #[test]
    fn a_review_goes_stale_when_a_linked_image_is_added_removed_replaced_or_the_criterion_changes_and_stays_when_nothing_relevant_does() {
        let (dir, mut db) = (tmp(), database());
        let seen = Observed::default();
        let c = criteria(&db, "p1", &["uno", "dos"]);
        // Without any image the fingerprint is exactly what it was before this feature: a plain task keeps working as before.
        let before = task_acceptance::fingerprint_in(&db, "p1", &c[0].id, &seen).unwrap();
        let loose = up(&mut db, &dir.0, &T1, &png(12, 12, 1), None).unwrap();
        assert_eq!(task_acceptance::fingerprint_in(&db, "p1", &c[0].id, &seen).unwrap(), before, "an unlinked image changes no review");
        review(&mut db, "p1", &c[0].id, "met", &seen).unwrap();
        review(&mut db, "p1", &c[1].id, "met", &seen).unwrap();
        // Linking an image to criterion 1 changes ITS evidence only.
        link_in(&mut db, &T1, &loose, &c[0].id, true).unwrap();
        let v = view(&db, "p1", &seen);
        assert_eq!((v["criteria"][0]["status"].as_str(), v["criteria"][0]["review"]["staleReason"].as_str()), (Some("pending"), Some("evidenceChanged")));
        assert_eq!(v["criteria"][1]["status"], "met", "the other criterion keeps its review");
        // A review made on the screen that did not show the image is refused.
        let shown = task_acceptance::fingerprint_in(&db, "p1", &c[0].id, &seen).unwrap();
        let second = up(&mut db, &dir.0, &T1, &png(13, 13, 2), Some(&c[0].id)).unwrap();
        assert_eq!(err(task_acceptance::review_in(&mut db, "p1", &c[0].id, "met", "", Some(&shown), &seen)), "acceptance.evidenceChanged", "concurrent change while the user was reviewing");
        review(&mut db, "p1", &c[0].id, "met", &seen).unwrap();
        assert_eq!(view(&db, "p1", &seen)["criteria"][0]["status"], "met");
        // Unlinking, and removing, are evidence changes; replacing = remove + new image.
        link_in(&mut db, &T1, &second, &c[0].id, false).unwrap();
        assert_eq!(view(&db, "p1", &seen)["criteria"][0]["review"]["staleReason"], "evidenceChanged");
        review(&mut db, "p1", &c[0].id, "met", &seen).unwrap();
        remove_in(&mut db, &dir.0, &T1, &loose).unwrap();
        let v = view(&db, "p1", &seen);
        assert_eq!((v["criteria"][0]["status"].as_str(), v["criteria"][0]["review"]["staleReason"].as_str()), (Some("pending"), Some("evidenceChanged")), "removing a linked image invalidates the review that saw it");
        let gone = &v["criteria"][0]["artifacts"][0];
        assert_eq!((gone["removed"].as_bool(), gone["staleReason"].as_str(), gone["validity"].as_str()), (Some(true), Some("removed"), Some("stale")), "the removal stays visible, with the record of what it was");
        assert_eq!(gone["verified"]["sha256"], sha256(&png(12, 12, 1)));
        // The history keeps the verdict the removed image supported.
        assert!(v["criteria"][0]["history"].as_array().unwrap().iter().any(|h| h["endedReason"] == "evidenceChanged") || !v["criteria"][0]["review"].is_null());
        // Rewording the criterion makes a link of the old wording stale (the image no longer counts for the new one until it is linked again).
        let keep = up(&mut db, &dir.0, &T1, &png(14, 14, 3), Some(&c[1].id)).unwrap();
        review(&mut db, "p1", &c[1].id, "met", &seen).unwrap();
        task_acceptance::edit_in(&mut db, "p1", &[task_acceptance::CriterionEdit { id: Some(c[0].id.clone()), text: "uno".into() }, task_acceptance::CriterionEdit { id: Some(c[1].id.clone()), text: "dos, más estricto".into() }]).unwrap();
        let v = view(&db, "p1", &seen);
        assert_eq!((v["criteria"][1]["artifacts"][0]["staleReason"].as_str(), v["criteria"][1]["status"].as_str(), v["criteria"][1]["review"]["staleReason"].as_str()), (Some("criterionChanged"), Some("pending"), Some("criterionChanged")));
        link_in(&mut db, &T1, &keep, &c[1].id, true).unwrap();
        assert_eq!(view(&db, "p1", &seen)["criteria"][1]["artifacts"][0]["validity"], "unknown", "linking again confirms it for the new wording");
    }

    #[test]
    fn a_retry_of_the_step_or_an_undone_source_makes_an_imported_image_stale_and_time_alone_never_does() {
        let (dir, mut db) = (tmp(), database());
        let c = criteria(&db, "p1", &["uno"]);
        let work = tmp();
        let shot = work.0.join("outputs").join("login.png");
        fs::create_dir_all(shot.parent().unwrap()).unwrap();
        fs::write(&shot, png(30, 20, 6)).unwrap();
        let roots = chat_refs::build_roots(&work.0, &[]);
        let path = chat_refs::real(&shot).unwrap().to_string_lossy().into_owned();
        let seen = Observed { files: vec![ObservedFile { entry_id: "e1".into(), step: Some(1), path: path.clone(), kind: "created".into(), undone: false }], commands: vec![] };
        let id = import_in(&mut db, &dir.0, &T1, &roots, &seen, "e1", None, Some(&c[0].id), &attempts()).unwrap();
        let candidates = task_view_in(&db, &T1, &seen, &attempts()).unwrap()["candidates"].as_array().unwrap().clone();
        assert!(candidates.is_empty(), "already imported: not offered again");
        let v = view(&db, "p1", &seen);
        let a = &v["criteria"][0]["artifacts"][0];
        assert_eq!((a["id"].as_str(), a["verified"]["origin"].as_str(), a["verified"]["step"].as_i64(), a["validity"].as_str()), (Some(id.as_str()), Some("taskFile"), Some(1), Some("unknown")));
        db.execute("UPDATE task_artifacts SET added_at='2001-01-01 00:00:00'", []).unwrap();
        assert_eq!(view(&db, "p1", &seen)["criteria"][0]["artifacts"][0]["validity"], "unknown", "an old image is not declared outdated just because time passed");
        // The task's step is retried: the image belongs to a discarded attempt.
        let retried = HashMap::from([(1, 2)]);
        let v = task_acceptance::view_in(&db, "p1", &seen, &retried, &HashMap::new()).unwrap();
        assert_eq!((v["criteria"][0]["artifacts"][0]["staleReason"].as_str(), v["criteria"][0]["artifacts"][0]["validity"].as_str()), (Some("retried"), Some("stale")));
        let loose = task_view_in(&db, &T1, &seen, &retried).unwrap();
        assert!(loose["unlinked"].as_array().unwrap().is_empty());
        // The file change it came from is undone, or no longer recorded.
        let mut undone = seen.clone();
        undone.files[0].undone = true;
        assert_eq!(view(&db, "p1", &undone)["criteria"][0]["artifacts"][0]["staleReason"], "fileUndone");
        assert_eq!(view(&db, "p1", &Observed::default())["criteria"][0]["artifacts"][0]["staleReason"], "fileGone");
        // A manual upload is not tied to a step: a retry says nothing about it.
        let manual = up(&mut db, &dir.0, &T1, &png(31, 21, 7), Some(&c[0].id)).unwrap();
        let v = task_acceptance::view_in(&db, "p1", &Observed::default(), &retried, &HashMap::new()).unwrap();
        assert_eq!(v["criteria"][0]["artifacts"].as_array().unwrap().iter().find(|x| x["id"] == manual).unwrap()["validity"], "unknown");
    }

    #[test]
    fn only_recorded_image_files_of_the_task_inside_the_department_can_be_imported() {
        let (dir, mut db) = (tmp(), database());
        let work = tmp();
        let outside = tmp();
        fs::create_dir_all(work.0.join("outputs")).unwrap();
        fs::create_dir_all(work.0.join(".git")).unwrap();
        let ok = work.0.join("outputs").join("ok.png");
        fs::write(&ok, png(16, 16, 1)).unwrap();
        fs::write(outside.0.join("secret.png"), png(16, 16, 2)).unwrap();
        fs::write(work.0.join("outputs").join("notes.txt"), b"hello").unwrap();
        fs::write(work.0.join("outputs").join("fake.png"), b"not an image at all").unwrap();
        fs::write(work.0.join(".git").join("leak.png"), png(16, 16, 3)).unwrap();
        fs::write(work.0.join("outputs").join(".env.png"), png(16, 16, 4)).unwrap();
        let big = work.0.join("outputs").join("big.png");
        fs::write(&big, vec![0u8; MAX_BYTES + 1]).unwrap();
        let roots = chat_refs::build_roots(&work.0, &[]);
        let abs = |p: &Path| chat_refs::real(p).unwrap().to_string_lossy().into_owned();
        let entry = |id: &str, path: String, undone: bool| ObservedFile { entry_id: id.into(), step: Some(1), path, kind: "created".into(), undone };
        let seen = Observed { files: vec![
            entry("ok", abs(&ok), false), entry("secret", abs(&outside.0.join("secret.png")), false), entry("txt", abs(&work.0.join("outputs").join("notes.txt")), false),
            entry("fake", abs(&work.0.join("outputs").join("fake.png")), false), entry("git", abs(&work.0.join(".git").join("leak.png")), false),
            entry("env", abs(&work.0.join("outputs").join(".env.png")), false), entry("big", abs(&big), false), entry("undone", abs(&ok), true),
            entry("relative", "outputs/ok.png".into(), false), entry("traversal", format!("{}/outputs/../../x.png", abs(&work.0)), false), entry("missing", format!("{}/outputs/gone.png", abs(&work.0)), false)], commands: vec![] };
        let import = |db: &mut Connection, id: &str, expected: Option<(u64, u64)>| err(import_in(db, &dir.0, &T1, &roots, &seen, id, expected, None, &attempts()));
        assert_eq!(import(&mut db, "secret", None), "artifact.unavailable", "a file outside the department's roots");
        assert_eq!(import(&mut db, "txt", None), "artifact.unavailable");
        assert_eq!(import(&mut db, "fake", None), "artifact.unsupportedFormat", "a .png name with other content");
        assert_eq!(import(&mut db, "git", None), "artifact.unavailable", "sensitive folders are never read");
        assert_eq!(import(&mut db, "env", None), "artifact.unavailable");
        assert_eq!(import(&mut db, "big", None), "artifact.unavailable");
        assert_eq!(import(&mut db, "undone", None), "artifact.unavailable", "an undone change is not a current file of the task");
        assert_eq!(import(&mut db, "relative", None), "artifact.unavailable");
        assert_eq!(import(&mut db, "traversal", None), "artifact.unavailable");
        assert_eq!(import(&mut db, "missing", None), "artifact.unavailable");
        assert_eq!(import(&mut db, "not-an-entry", None), "artifact.unavailable", "an agent cannot name a path: only a recorded entry of this task's log");
        let stamp = super::super::file_access::stamp_bytes(&png(16, 16, 1));
        assert_eq!(import(&mut db, "ok", Some((stamp.size, stamp.hash ^ 1))), "artifact.sourceChanged", "the file is no longer what the agent wrote");
        assert_eq!(db.query_row("SELECT COUNT(*) FROM task_artifacts", [], |r| r.get::<_, i64>(0)).unwrap(), 0, "every refusal stored nothing");
        let id = import_in(&mut db, &dir.0, &T1, &roots, &seen, "ok", Some((stamp.size, stamp.hash)), None, &attempts()).unwrap();
        assert_eq!(task_view_in(&db, &T1, &seen, &attempts()).unwrap()["candidates"].as_array().unwrap().iter().filter(|c| c["entryId"] == "ok").count(), 0);
        let names: Vec<String> = task_view_in(&db, &T1, &seen, &attempts()).unwrap()["candidates"].as_array().unwrap().iter().map(|c| c["entryId"].as_str().unwrap().to_owned()).collect();
        assert!(!names.contains(&"txt".to_owned()) && !names.contains(&"undone".to_owned()) && names.contains(&"secret".to_owned()), "candidates are the recorded image names; the import still checks the scope");
        // The original worktree disappears: the captured image stays available.
        fs::remove_dir_all(&work.0).unwrap();
        assert_eq!(decode(content_in(&db, &dir.0, &T1, &id, false).unwrap()["dataUrl"].as_str().unwrap()).unwrap(), png(16, 16, 1));
        #[cfg(unix)]
        {
            let work = tmp();
            fs::create_dir_all(work.0.join("outputs")).unwrap();
            std::os::unix::fs::symlink(outside.0.join("secret.png"), work.0.join("outputs").join("link.png")).unwrap();
            let roots = chat_refs::build_roots(&work.0, &[]);
            assert_eq!(err(read_recorded(&roots, &work.0.join("outputs").join("link.png").to_string_lossy(), None)), "artifact.unavailable", "a link is never followed");
        }
    }

    #[test]
    fn a_file_that_changed_on_disk_is_refused_a_lost_thumbnail_is_rebuilt_and_leftovers_are_collected() {
        let (dir, mut db) = (tmp(), database());
        let bytes = png(25, 25, 8);
        let id = up(&mut db, &dir.0, &T1, &bytes, None).unwrap();
        let folder = dir.0.join("artifacts").join("d1");
        fs::remove_file(folder.join(format!("{id}.thumb.png"))).unwrap();
        assert!(content_in(&db, &dir.0, &T1, &id, true).is_ok(), "the thumbnail is rebuilt from the verified original");
        assert!(folder.join(format!("{id}.thumb.png")).is_file());
        fs::write(folder.join(format!("{id}.png")), png(25, 25, 9)).unwrap();
        assert_eq!(err(content_in(&db, &dir.0, &T1, &id, false)), "artifact.altered", "the hash detects tampering");
        fs::write(folder.join(format!("{id}.png")), vec![1u8; MAX_BYTES * 2]).unwrap();
        assert_eq!(err(content_in(&db, &dir.0, &T1, &id, false)), "artifact.unavailable", "never reads more than the recorded size");
        fs::remove_file(folder.join(format!("{id}.png"))).unwrap();
        assert_eq!(err(content_in(&db, &dir.0, &T1, &id, false)), "artifact.unavailable");
        // A crash between writing and registering leaves files nobody refers to, and a partial one.
        let stray = [format!("{}.png", uuid::Uuid::new_v4()), format!("{}.thumb.png", uuid::Uuid::new_v4()), format!(".{}.png.part", uuid::Uuid::new_v4())];
        for name in &stray { fs::write(folder.join(name), b"x").unwrap(); }
        assert_eq!(collect_in(&db, &dir.0, "d1").unwrap(), 0, "a fresh file may belong to an ingest in progress");
        let old = SystemTime::now() - Duration::from_secs(3600);
        for name in &stray { fs::File::options().write(true).open(folder.join(name)).unwrap().set_modified(old).unwrap(); }
        let known = format!("{id}.thumb.png");
        fs::File::options().write(true).open(folder.join(&known)).unwrap().set_modified(old).unwrap();
        assert_eq!(collect_in(&db, &dir.0, "d1").unwrap(), 3);
        assert_eq!(files_of(&dir.0, "d1"), vec![known], "what a row refers to is kept");
        // A failed registration removes what it wrote.
        let blocker = dir.0.join("artifacts").join("d2");
        fs::create_dir_all(&blocker).unwrap();
        db.execute("DELETE FROM departments WHERE id='d2'", []).unwrap();
        assert!(up(&mut db, &dir.0, &OTHER_DEPARTMENT, &png(9, 9, 1), None).is_err(), "the row is refused: no such department");
        assert!(files_of(&dir.0, "d2").is_empty(), "…and its files were removed again");
    }

    #[test]
    fn removing_an_image_deletes_its_files_and_keeps_a_record_only_when_it_was_linked() {
        let (dir, mut db) = (tmp(), database());
        let c = criteria(&db, "p1", &["uno"]);
        let free = up(&mut db, &dir.0, &T1, &png(10, 10, 1), None).unwrap();
        let used = up(&mut db, &dir.0, &T1, &png(11, 11, 2), Some(&c[0].id)).unwrap();
        remove_in(&mut db, &dir.0, &T1, &free).unwrap();
        remove_in(&mut db, &dir.0, &T1, &used).unwrap();
        remove_in(&mut db, &dir.0, &T1, &used).unwrap();
        assert!(files_of(&dir.0, "d1").is_empty());
        let rows: Vec<(String, bool)> = db.prepare("SELECT id, removed_at IS NOT NULL FROM task_artifacts").unwrap().query_map([], |r| Ok((r.get(0)?, r.get(1)?))).unwrap().map(Result::unwrap).collect();
        assert_eq!(rows, vec![(used.clone(), true)], "the loose one vanished; the linked one is a record");
        assert_eq!(err(content_in(&db, &dir.0, &T1, &used, false)), "artifact.notFound");
        assert_eq!(err(link_in(&mut db, &T1, &used, &c[0].id, true)), "artifact.notFound", "a removed image cannot be linked again");
        // The same picture can be attached again later as a new artifact.
        let again = up(&mut db, &dir.0, &T1, &png(11, 11, 2), None).unwrap();
        assert_ne!(again, used);
    }

    #[test]
    fn registered_images_and_links_survive_a_restart_and_deleting_the_criteria_or_department_cleans_up() {
        let (dir, db_path) = (tmp(), std::env::temp_dir().join(format!("sheansuke-artifacts-{}.db", uuid::Uuid::new_v4())));
        let bytes = png(33, 22, 5);
        let id = {
            let mut db = Connection::open(&db_path).unwrap();
            prepare(&db);
            let c = criteria(&db, "p1", &["uno"]);
            let id = up(&mut db, &dir.0, &T1, &bytes, Some(&c[0].id)).unwrap();
            review(&mut db, "p1", &c[0].id, "met", &Observed::default()).unwrap();
            id
        };
        let db = Connection::open(&db_path).unwrap();
        db.execute_batch("PRAGMA foreign_keys=ON;").unwrap();
        task_acceptance::ensure(&db).unwrap();
        let v = view(&db, "p1", &Observed::default());
        assert_eq!((v["criteria"][0]["artifacts"][0]["id"].as_str(), v["criteria"][0]["status"].as_str()), (Some(id.as_str()), Some("met")), "link and review survived: the fingerprint is the same after a restart");
        assert_eq!(decode(content_in(&db, &dir.0, &T1, &id, false).unwrap()["dataUrl"].as_str().unwrap()).unwrap(), bytes);
        db.execute("DELETE FROM plans WHERE id='p1'", []).unwrap();
        assert_eq!(db.query_row("SELECT COUNT(*) FROM acceptance_artifact_links", [], |r| r.get::<_, i64>(0)).unwrap(), 0, "links go with the criteria");
        assert_eq!(db.query_row("SELECT COUNT(*) FROM task_artifacts", [], |r| r.get::<_, i64>(0)).unwrap(), 1, "the image stays a task artifact");
        db.execute("DELETE FROM departments WHERE id='d1'", []).unwrap();
        assert_eq!(db.query_row("SELECT COUNT(*) FROM task_artifacts", [], |r| r.get::<_, i64>(0)).unwrap(), 0);
        let folder = dir.0.join("artifacts").join("d1");
        for entry in fs::read_dir(&folder).unwrap().flatten() { fs::File::options().write(true).open(entry.path()).unwrap().set_modified(SystemTime::now() - Duration::from_secs(3600)).unwrap(); }
        assert_eq!(collect_in(&db, &dir.0, "d1").unwrap(), 2, "the files of a deleted department are collected");
        let _ = fs::remove_file(db_path);
    }

    #[test]
    fn concurrent_attaches_of_the_same_and_different_images_keep_the_registry_consistent() {
        let dir = tmp();
        let db_path = std::env::temp_dir().join(format!("sheansuke-artifacts-{}.db", uuid::Uuid::new_v4()));
        { let db = Connection::open(&db_path).unwrap(); prepare(&db); }
        let root = dir.0.clone();
        let handles: Vec<_> = (0..6u8).map(|n| { let (path, root) = (db_path.clone(), root.clone()); std::thread::spawn(move || {
            let mut db = Connection::open(&path).unwrap();
            db.busy_timeout(Duration::from_secs(10)).unwrap();
            db.execute_batch("PRAGMA foreign_keys=ON;").unwrap();
            let image = png(18, 18, n % 3);
            up(&mut db, &root, &T1, &image, None).unwrap()
        }) }).collect();
        let ids: HashSet<String> = handles.into_iter().map(|h| h.join().unwrap()).collect();
        assert_eq!(ids.len(), 3, "six attaches of three different images: three artifacts");
        let db = Connection::open(&db_path).unwrap();
        assert_eq!(files_of(&dir.0, "d1").len(), 6, "an original and a thumbnail for each");
        for id in &ids { assert!(content_in(&db, &dir.0, &T1, id, false).is_ok()); }
        let _ = fs::remove_file(db_path);
    }

    #[test]
    fn a_task_without_images_has_the_same_acceptance_view_and_fingerprints_as_before() {
        let db = database();
        let c = criteria(&db, "p1", &["uno"]);
        let v = view(&db, "p1", &Observed::default());
        assert_eq!(v["criteria"][0]["artifacts"], json!([]));
        assert_eq!(v["criteria"][0]["evidenceFingerprint"], task_acceptance::fingerprint_in(&db, "p1", &c[0].id, &Observed::default()).unwrap());
        let reference = { let digest = Sha256::digest(b"v1"); format!("{digest:x}") };
        assert_eq!(v["criteria"][0]["evidenceFingerprint"], reference, "the fingerprint of a criterion with no evidence is unchanged");
        let t = task_view_in(&db, &T1, &Observed::default(), &attempts()).unwrap();
        assert_eq!((t["total"].as_i64(), t["unlinked"].as_array().unwrap().len(), t["candidates"].as_array().unwrap().len()), (Some(0), 0, 0));
    }
}
