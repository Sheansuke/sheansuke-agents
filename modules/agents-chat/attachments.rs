//! Files attached to a chat message: the app copies each one into the department's `resources/` folder (never over an
//! existing file) and the message carries it as a "#" reference, so the existing reference rules apply to it: text is
//! attached, images go to the agent as images where the provider takes them, anything else travels as a path the agent
//! opens with its file tools, and sensitive names still need the user's approval. There is no limit by type or size here
//! (only the HTTP body limit of the route protects the engine's memory).
use super::*;
use std::{collections::HashMap, sync::{LazyLock, Mutex as StdMutex}};

const MAX_NAME_CHARS: usize = 100;

/// The biggest chunk of a file the engine takes in one request (the UI sends 8 MB at a time, so memory never holds a whole file).
pub(super) const MAX_CHUNK_BYTES: usize = 16 * 1024 * 1024;

/// Where the attachment ended up: the reference to insert (relative to the department folder), the name it was saved
/// under and its size.
#[derive(Debug, Serialize)]
pub(super) struct SavedAttachment { #[serde(rename = "ref")] pub reference: String, pub name: String, pub size: u64 }

/// A single safe file name from what the browser sent: no folders, no characters Windows refuses, no reserved device
/// names, not hidden-only and not longer than `MAX_NAME_CHARS` (the extension is kept).
pub(super) fn safe_name(raw: &str) -> String {
    let leaf = raw.rsplit(['/', '\\']).next().unwrap_or_default();
    let cleaned: String = leaf.chars().map(|c| if c.is_control() || "<>:\"|?*#".contains(c) { '_' } else { c }).collect();
    let cleaned = cleaned.trim().trim_matches('.').trim().to_owned();
    let (stem, ext) = match cleaned.rfind('.') { Some(at) if at > 0 && cleaned.len() - at <= 16 => (cleaned[..at].to_owned(), cleaned[at..].to_owned()), _ => (cleaned.clone(), String::new()) };
    let stem: String = stem.trim_end().chars().take(MAX_NAME_CHARS.saturating_sub(ext.chars().count()).max(1)).collect();
    let reserved = ["con", "prn", "aux", "nul", "com1", "com2", "com3", "com4", "com5", "com6", "com7", "com8", "com9", "lpt1", "lpt2", "lpt3", "lpt4", "lpt5", "lpt6", "lpt7", "lpt8", "lpt9"];
    let stem = if stem.is_empty() { "archivo".to_owned() } else if reserved.contains(&stem.to_ascii_lowercase().as_str()) { format!("_{stem}") } else { stem };
    format!("{stem}{ext}")
}

/// One file being copied in chunks: where its partial copy is and which chunk is expected next.
struct Upload { department: String, part: PathBuf, next: u64, name: String }
static UPLOADS: LazyLock<StdMutex<HashMap<String, Upload>>> = LazyLock::new(StdMutex::default);
fn uploads() -> std::sync::MutexGuard<'static, HashMap<String, Upload>> { UPLOADS.lock().unwrap_or_else(|e| e.into_inner()) }
/// Partial copies older than this are removed the next time an upload starts (an interrupted copy leaves one behind).
const STALE_PART: Duration = Duration::from_secs(24 * 60 * 60);

/// What one chunk request answers: not finished yet, or the saved file.
#[derive(Debug, Serialize)]
#[serde(untagged)]
pub(super) enum ChunkReply { Saved(SavedAttachment), More { more: bool } }

/// Receives chunk `index` (0, 1, 2…) of the file `name` that the upload `upload_id` is copying into the department's
/// `resources/` folder. Chunks are appended to a partial copy; `last` closes it and gives it its final name:
/// `name`, `name (2)`, `name (3)`… when taken, never over an existing file. There is no limit by type or size.
pub(super) fn save_chunk(department_id: &str, upload_id: &str, name: &str, index: u64, last: bool, bytes: &[u8]) -> Result<ChunkReply, String> {
    let folder = chat_storage::department_folder(department_id).map_err(|_| "refs.departmentNotFound".to_owned())?;
    save_chunk_in(&folder.join("resources"), department_id, upload_id, name, index, last, bytes)
}

fn save_chunk_in(dir: &Path, department: &str, upload_id: &str, name: &str, index: u64, last: bool, bytes: &[u8]) -> Result<ChunkReply, String> {
    use std::io::Write;
    if upload_id.is_empty() || upload_id.len() > 64 || !upload_id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') || bytes.len() > MAX_CHUNK_BYTES { return Err("attachment.invalid".into()); }
    let part = if index == 0 {
        std::fs::create_dir_all(dir).map_err(|_| "attachment.disk".to_owned())?;
        remove_stale_parts(dir);
        let part = dir.join(format!(".upload-{upload_id}.part"));
        std::fs::OpenOptions::new().write(true).create_new(true).open(&part).map_err(|_| "attachment.disk".to_owned())?;
        uploads().insert(upload_id.to_owned(), Upload { department: department.to_owned(), part: part.clone(), next: 0, name: safe_name(name) });
        part
    } else {
        let list = uploads();
        let upload = list.get(upload_id).filter(|u| u.department == department && u.next == index).ok_or_else(|| "attachment.invalid".to_owned())?;
        upload.part.clone()
    };
    let written = std::fs::OpenOptions::new().append(true).open(&part).and_then(|mut file| { file.write_all(bytes)?; file.flush() });
    if written.is_err() { cancel(upload_id); return Err("attachment.disk".into()); }
    if let Some(upload) = uploads().get_mut(upload_id) { upload.next = index + 1; }
    if !last { return Ok(ChunkReply::More { more: true }); }
    let upload = uploads().remove(upload_id).ok_or_else(|| "attachment.invalid".to_owned())?;
    finish(dir, &upload).map(ChunkReply::Saved)
}

/// Gives the finished partial copy its final, free name (a placeholder is created first so two copies never share a name).
fn finish(dir: &Path, upload: &Upload) -> Result<SavedAttachment, String> {
    let name = &upload.name;
    let (stem, ext) = match name.rfind('.') { Some(at) if at > 0 => (name[..at].to_owned(), name[at..].to_owned()), _ => (name.clone(), String::new()) };
    for attempt in 1..=1000u32 {
        let candidate = if attempt == 1 { name.clone() } else { format!("{stem} ({attempt}){ext}") };
        match std::fs::OpenOptions::new().write(true).create_new(true).open(dir.join(&candidate)) {
            Ok(placeholder) => {
                drop(placeholder);
                let size = std::fs::metadata(&upload.part).map(|m| m.len()).unwrap_or(0);
                if std::fs::rename(&upload.part, dir.join(&candidate)).is_err() { let _ = std::fs::remove_file(dir.join(&candidate)); let _ = std::fs::remove_file(&upload.part); return Err("attachment.disk".into()); }
                return Ok(SavedAttachment { reference: format!("resources/{candidate}"), name: candidate, size });
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(_) => break,
        }
    }
    let _ = std::fs::remove_file(&upload.part);
    Err("attachment.disk".into())
}

/// Drops an upload that was cancelled or failed: its partial copy is deleted.
pub(super) fn cancel(upload_id: &str) {
    if let Some(upload) = uploads().remove(upload_id) { let _ = std::fs::remove_file(&upload.part); }
}

fn remove_stale_parts(dir: &Path) {
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if !(name.starts_with(".upload-") && name.ends_with(".part")) { continue; }
        let old = entry.metadata().and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).is_some_and(|age| age > STALE_PART);
        if old { let _ = std::fs::remove_file(entry.path()); }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn upload(dir: &Path, id: &str, name: &str, parts: &[&[u8]]) -> SavedAttachment {
        let mut saved = None;
        for (i, part) in parts.iter().enumerate() {
            if let ChunkReply::Saved(done) = save_chunk_in(dir, "d", id, name, i as u64, i + 1 == parts.len(), part).unwrap() { saved = Some(done); }
        }
        saved.expect("the last chunk finishes the file")
    }

    #[test]
    fn a_file_arrives_in_chunks_and_a_taken_name_gets_a_suffix() {
        let dir = std::env::temp_dir().join(format!("attach-{}", uuid::Uuid::new_v4()));
        let first = upload(&dir, "u1", "notes.md", &[b"on", b"e"]);
        let second = upload(&dir, "u2", "notes.md", &[b"two"]);
        let third = upload(&dir, "u3", "../notes.md", &[b"three"]);
        assert_eq!((first.reference.as_str(), second.reference.as_str(), third.reference.as_str()), ("resources/notes.md", "resources/notes (2).md", "resources/notes (3).md"));
        assert_eq!((std::fs::read(dir.join("notes.md")).unwrap(), first.size), (b"one".to_vec(), 3));
        assert_eq!(std::fs::read(dir.join("notes (2).md")).unwrap(), b"two");
        let leftovers = std::fs::read_dir(&dir).unwrap().flatten().filter(|e| e.file_name().to_string_lossy().starts_with(".upload-")).count();
        assert_eq!(leftovers, 0, "no partial copy is left behind");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn chunks_must_come_in_order_and_a_cancelled_copy_leaves_nothing() {
        let dir = std::env::temp_dir().join(format!("attach-{}", uuid::Uuid::new_v4()));
        assert!(matches!(save_chunk_in(&dir, "d", "u9", "big.bin", 0, false, b"aa").unwrap(), ChunkReply::More { .. }));
        assert_eq!(save_chunk_in(&dir, "d", "u9", "big.bin", 2, false, b"cc").unwrap_err(), "attachment.invalid", "a skipped chunk is refused");
        assert_eq!(save_chunk_in(&dir, "other", "u9", "big.bin", 1, false, b"bb").unwrap_err(), "attachment.invalid", "another department cannot continue it");
        cancel("u9");
        assert_eq!(std::fs::read_dir(&dir).unwrap().flatten().count(), 0);
        assert_eq!(save_chunk_in(&dir, "d", "u9", "big.bin", 1, true, b"bb").unwrap_err(), "attachment.invalid", "a cancelled upload cannot continue");
        assert_eq!(save_chunk_in(&dir, "d", "bad id!", "x", 0, true, b"").unwrap_err(), "attachment.invalid");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn names_become_one_safe_leaf_that_keeps_its_extension() {
        assert_eq!(safe_name("..\\..\\Windows\\evil.exe"), "evil.exe");
        assert_eq!(safe_name("a/b/c.png"), "c.png");
        assert_eq!(safe_name("re:port?*.pdf"), "re_port__.pdf");
        assert_eq!(safe_name("con.txt"), "_con.txt");
        assert_eq!(safe_name("NUL"), "_NUL");
        assert_eq!(safe_name(""), "archivo");
        assert_eq!(safe_name("..."), "archivo");
        assert_eq!(safe_name("  mi archivo  .md "), "mi archivo.md");
        assert_eq!(safe_name("#tag.md"), "_tag.md");
        let long = format!("{}.txt", "x".repeat(300));
        let name = safe_name(&long);
        assert!(name.ends_with(".txt") && name.chars().count() <= MAX_NAME_CHARS + 4, "{name}");
    }
}
