//! "#" references in chat: files and folders of a department that the user points at so the agent gets them as context.
//!
//! Only two kinds of places can be referenced (the "roots"): the department's own folder
//! (`departments\<id>\`, with resources, outputs and .agents) and the extra folders assigned to the department.
//! A reference is a relative path written with "/" (`resources/brief.md`). Paths inside an extra folder start with
//! that folder's alias (its name, `informes/2026.xlsx`); anything else is inside the department folder.
//! Every path is resolved here, never trusted from the UI: no absolute paths, no `..`, no links leading outside a root.
use serde::Serialize;
use std::{
    fs,
    io::{self, Read},
    path::{Component, Path, PathBuf},
    time::{Duration, Instant},
};

/// Most references attached to one message.
pub(super) const MAX_REFERENCES: usize = 10;
/// Most characters of one file sent to the agent; longer files are cut with a clear note.
pub(super) const MAX_FILE_CHARS: usize = 20_000;
/// Most file characters attached to one message in total; files beyond that travel as path only.
pub(super) const MAX_TOTAL_CHARS: usize = 60_000;
/// Files bigger than this are never read: they travel as path and size.
pub(super) const MAX_READ_BYTES: u64 = 256 * 1024;
/// Images up to this size go to the agent as real images (the first `MAX_IMAGES` of a message); the rest travel as a path.
pub(super) const MAX_IMAGE_BYTES: u64 = 4 * 1024 * 1024;
pub(super) const MAX_IMAGES: usize = 4;
/// The mime type of a file the providers take as an image (PNG, JPEG, GIF, WebP), by its extension.
pub(super) fn image_mime(path: &str) -> Option<&'static str> {
    match Path::new(path).extension()?.to_str()?.to_ascii_lowercase().as_str() { "png" => Some("image/png"), "jpg" | "jpeg" => Some("image/jpeg"), "gif" => Some("image/gif"), "webp" => Some("image/webp"), _ => None }
}
/// Most entries listed for a referenced folder.
pub(super) const MAX_FOLDER_ENTRIES: usize = 100;
/// Most suggestions returned while typing after "#".
pub(super) const MAX_RESULTS: usize = 40;
/// Deepest folder level searched by name (a root is level 0).
pub(super) const MAX_DEPTH: usize = 8;
/// Most entries looked at during one search, so huge folders never hang the chat.
pub(super) const MAX_VISITED: usize = 20_000;
/// Time budget of one search.
pub(super) const SEARCH_TIME: Duration = Duration::from_millis(1500);
/// Longest reference accepted, in characters.
pub(super) const MAX_REF_CHARS: usize = 300;
/// Most references checked in one request (composer + visible history).
pub(super) const MAX_CHECKS: usize = 100;

/// Subfolders of the department folder: an extra folder never takes one of these names as alias.
const DEPARTMENT_ENTRIES: [&str; 3] = ["resources", "outputs", ".agents"];
/// Heavy or generated folders: not listed nor searched (they can still be referenced by typing their path).
const IGNORED_DIRS: [&str; 18] = [".git", ".hg", ".svn", "node_modules", "target", "dist", "build", "__pycache__", ".venv", "venv", ".next", ".nuxt", ".cache", ".idea", ".vs", ".vscode", ".gradle", ".pytest_cache"];
/// Folders that hold credentials: never listed, and nothing inside them is ever sent.
const SENSITIVE_DIRS: [&str; 6] = [".ssh", ".aws", ".gnupg", ".azure", ".kube", ".docker"];
/// Exact file names that hold secrets.
const SENSITIVE_NAMES: [&str; 14] = [".npmrc", ".pypirc", ".netrc", "_netrc", ".git-credentials", ".htpasswd", "credentials", "credentials.json", "credentials.xml", "secrets.json", "secrets.yaml", "secrets.yml", "known_hosts", "authorized_keys"];
/// File extensions of keys, certificates with keys and password stores.
const SENSITIVE_EXTENSIONS: [&str; 11] = ["pem", "key", "p12", "pfx", "jks", "keystore", "kdbx", "ppk", "asc", "gpg", "ovpn"];

/// A place references can point into. `alias` is "" for the department folder.
#[derive(Debug, Clone)]
pub(super) struct Root { pub alias: String, pub path: PathBuf, pub origin: String }

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) enum Status { File, Dir, Missing, Outside, Invalid }

/// What a reference points at right now.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Resolved {
    #[serde(rename = "ref")] pub reference: String,
    pub status: Status,
    /// Absolute path (empty unless file or dir).
    pub path: String,
    /// "department" or "folder:<id>".
    pub origin: String,
    pub size: Option<u64>,
    /// A key, a credentials file or something inside a credentials folder: its content is never sent.
    pub sensitive: bool,
    /// True when the agent would only get the path (binary, too big or sensitive file).
    pub path_only: bool,
}

/// A suggestion while typing after "#".
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Entry {
    #[serde(rename = "ref")] pub reference: String,
    pub name: String,
    pub kind: &'static str,
    pub origin: String,
    /// Folder the entry comes from (absolute path of its root).
    pub root: String,
    pub path: String,
    pub size: Option<u64>,
}

/// Windows paths are compared without case.
fn key(path: &Path) -> String {
    let text = path.to_string_lossy().replace('\\', "/");
    if cfg!(windows) { text.to_lowercase() } else { text }
}
pub(super) fn within(inner: &Path, outer: &Path) -> bool {
    let (inner, outer) = (key(inner), key(outer));
    let outer = outer.trim_end_matches('/');
    inner == outer || inner.starts_with(&format!("{outer}/"))
}
/// Removes the `\\?\` prefix that `canonicalize` adds on Windows.
fn plain(path: PathBuf) -> PathBuf {
    let text = path.to_string_lossy();
    if let Some(rest) = text.strip_prefix(r"\\?\UNC\") { return PathBuf::from(format!(r"\\{rest}")); }
    if let Some(rest) = text.strip_prefix(r"\\?\") { return PathBuf::from(rest); }
    path
}
pub(super) fn real(path: &Path) -> io::Result<PathBuf> { fs::canonicalize(path).map(plain) }
fn same(a: &str, b: &str) -> bool { a.to_lowercase() == b.to_lowercase() }

/// Builds the roots of a department: its own folder first, then the extra folders in assignment order.
/// Missing folders are left out. Each extra folder is named by its folder name; repeated names, or names of the
/// department's own subfolders, get "~2", "~3"… so every alias is unique.
pub(super) fn build_roots(department_folder: &Path, extra: &[(String, PathBuf)]) -> Vec<Root> {
    let mut roots = Vec::new();
    if let Ok(path) = real(department_folder) { if path.is_dir() { roots.push(Root { alias: String::new(), path, origin: "department".into() }); } }
    let mut taken: Vec<String> = DEPARTMENT_ENTRIES.iter().map(|s| s.to_string()).collect();
    for (id, folder) in extra {
        let Ok(path) = real(folder) else { continue };
        if !path.is_dir() { continue; }
        let base: String = path.file_name().map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| path.to_string_lossy().chars().filter(|c| c.is_alphanumeric()).collect::<String>())
            .chars().map(|c| if matches!(c, '/' | '\\' | ':' | '"' | '#' | '@') || c.is_control() { '_' } else { c }).collect();
        let base = if base.is_empty() { "carpeta".to_owned() } else { base };
        let mut alias = base.clone();
        let mut n = 2;
        while taken.iter().any(|t| same(t, &alias)) { alias = format!("{base}~{n}"); n += 1; }
        taken.push(alias.clone());
        roots.push(Root { alias, path, origin: format!("folder:{id}") });
    }
    roots
}

const RESERVED: [&str; 22] = ["con", "prn", "aux", "nul", "com1", "com2", "com3", "com4", "com5", "com6", "com7", "com8", "com9", "lpt1", "lpt2", "lpt3", "lpt4", "lpt5", "lpt6", "lpt7", "lpt8", "lpt9"];

/// Splits a reference into safe path components, or None when it is not a plain relative path.
/// Refused: empty, too long, absolute or drive paths, `.`/`..`, empty parts, `:` (drives and alternate streams),
/// quotes, control characters, Windows device names and names ending in a dot or a space (Windows would alias them).
pub(super) fn components(reference: &str) -> Option<Vec<String>> {
    let text = reference.trim().replace('\\', "/");
    let text = text.strip_suffix('/').unwrap_or(&text);
    if text.is_empty() || text.chars().count() > MAX_REF_CHARS || text.starts_with('/') { return None; }
    let mut parts = Vec::new();
    for part in text.split('/') {
        if part.is_empty() || part == "." || part == ".." || part.ends_with('.') || part.ends_with(' ') || part.starts_with(' ') { return None; }
        if part.chars().any(|c| c.is_control() || matches!(c, ':' | '"' | '*' | '?' | '<' | '>' | '|')) { return None; }
        let stem = part.split('.').next().unwrap_or("").to_lowercase();
        if RESERVED.contains(&stem.as_str()) { return None; }
        parts.push(part.to_owned());
    }
    // Belt and braces: the parts must still form a plain relative path on this system.
    let joined: PathBuf = parts.iter().collect();
    if !joined.components().all(|c| matches!(c, Component::Normal(_))) { return None; }
    Some(parts)
}

/// Which root a reference belongs to and its path inside it: an extra folder's alias as first part wins,
/// otherwise the path is inside the department folder.
fn locate<'a>(roots: &'a [Root], parts: &[String]) -> Option<(&'a Root, Vec<String>)> {
    if let Some(root) = roots.iter().find(|r| !r.alias.is_empty() && same(&r.alias, &parts[0])) { return Some((root, parts[1..].to_vec())); }
    roots.iter().find(|r| r.alias.is_empty()).map(|root| (root, parts.to_vec()))
}

fn lower_ext(name: &str) -> Option<String> { Path::new(name).extension().map(|e| e.to_string_lossy().to_lowercase()) }
/// True for files whose content is never sent: .env files, private keys, certificates with keys, credential stores.
pub(super) fn sensitive_name(name: &str) -> bool {
    let lower = name.to_lowercase();
    if lower == ".env" || lower.starts_with(".env.") || lower.ends_with(".env") { return true; }
    if SENSITIVE_NAMES.contains(&lower.as_str()) { return true; }
    if lower.starts_with("id_") && !lower.ends_with(".pub") && ["id_rsa", "id_dsa", "id_ecdsa", "id_ed25519"].iter().any(|k| lower.starts_with(k)) { return true; }
    lower_ext(&lower).is_some_and(|e| SENSITIVE_EXTENSIONS.contains(&e.as_str()))
}
pub(super) fn sensitive_dir(name: &str) -> bool { SENSITIVE_DIRS.iter().any(|d| same(d, name)) }
pub(super) fn ignored_dir(name: &str) -> bool { IGNORED_DIRS.iter().any(|d| same(d, name)) }
/// Any part of a path inside a root makes it sensitive (a .ssh folder anywhere, or a key file).
fn sensitive_path(relative: &Path, is_dir: bool) -> bool {
    let parts: Vec<String> = relative.components().filter_map(|c| match c { Component::Normal(p) => Some(p.to_string_lossy().into_owned()), _ => None }).collect();
    let last = parts.len().saturating_sub(1);
    parts.iter().enumerate().any(|(i, p)| sensitive_dir(p) || (i == last && !is_dir && sensitive_name(p)))
}

fn missing(reference: &str, status: Status) -> Resolved {
    Resolved { reference: reference.to_owned(), status, path: String::new(), origin: String::new(), size: None, sensitive: false, path_only: false }
}

/// Resolves a reference to a real file or folder inside one of the roots. The real path (links followed) must stay
/// inside the root it started from; otherwise it is "outside" and nothing about the target is reported.
pub(super) fn resolve(roots: &[Root], reference: &str) -> Resolved {
    let Some(parts) = components(reference) else { return missing(reference, Status::Invalid) };
    let Some((root, inner)) = locate(roots, &parts) else { return missing(reference, Status::Missing) };
    let joined = inner.iter().fold(root.path.clone(), |p, part| p.join(part));
    let target = match real(&joined) {
        Ok(path) => path,
        Err(_) => return missing(reference, if fs::symlink_metadata(&joined).is_ok() { Status::Outside } else { Status::Missing }),
    };
    if !within(&target, &root.path) { return missing(reference, Status::Outside); }
    let Ok(meta) = fs::metadata(&target) else { return missing(reference, Status::Missing) };
    let relative = target.strip_prefix(&root.path).map(Path::to_path_buf).unwrap_or_default();
    let sensitive = sensitive_path(&relative, meta.is_dir());
    let (status, size, path_only) = if meta.is_dir() { (Status::Dir, None, sensitive) } else {
        let size = meta.len();
        let image = !sensitive && size <= MAX_IMAGE_BYTES && image_mime(&target.to_string_lossy()).is_some();
        let document = !sensitive && size <= super::doc_text::MAX_DOC_BYTES && super::doc_text::Kind::of(&target.to_string_lossy()).is_some();
        (Status::File, Some(size), !image && !document && (sensitive || size > MAX_READ_BYTES || read_text(&target).is_none()))
    };
    Resolved { reference: reference.to_owned(), status, path: target.to_string_lossy().into_owned(), origin: root.origin.clone(), size, sensitive, path_only }
}

/// The text of a small file, or None when it is too big, binary or not UTF-8.
fn read_text(path: &Path) -> Option<String> {
    let mut bytes = Vec::new();
    fs::File::open(path).ok()?.take(MAX_READ_BYTES + 1).read_to_end(&mut bytes).ok()?;
    if bytes.len() as u64 > MAX_READ_BYTES || bytes.contains(&0) { return None; }
    let text = String::from_utf8(bytes).ok()?;
    Some(text.strip_prefix('\u{feff}').map(str::to_owned).unwrap_or(text))
}

/// How well a name matches what is typed: 0 same, 1 starts with it, 2 contains it, 3 has its letters in order.
pub(super) fn score(name: &str, query: &str) -> Option<u8> {
    if query.is_empty() { return Some(1); }
    let (name, query) = (name.to_lowercase(), query.to_lowercase());
    if name == query { return Some(0); }
    if name.starts_with(&query) { return Some(1); }
    if name.contains(&query) { return Some(2); }
    let mut letters = name.chars();
    query.chars().all(|q| letters.any(|c| c == q)).then_some(3)
}

/// A name that can be offered: no links, nothing sensitive, no characters a reference cannot carry.
fn listable(entry: &fs::DirEntry) -> Option<(String, bool, Option<u64>)> {
    let kind = entry.file_type().ok()?;
    if kind.is_symlink() { return None; }
    let name = entry.file_name().to_string_lossy().into_owned();
    if name.chars().any(|c| c.is_control() || c == '"') || components(&name).is_none() { return None; }
    let is_dir = kind.is_dir();
    if is_dir && sensitive_dir(&name) || !is_dir && sensitive_name(&name) { return None; }
    let size = if is_dir { None } else { entry.metadata().ok().map(|m| m.len()) };
    Some((name, is_dir, size))
}
fn join_ref(prefix: &str, name: &str) -> String { if prefix.is_empty() { name.to_owned() } else { format!("{prefix}/{name}") } }
fn entry(root: &Root, reference: String, name: String, is_dir: bool, path: &Path, size: Option<u64>) -> Entry {
    Entry { reference, name, kind: if is_dir { "dir" } else { "file" }, origin: root.origin.clone(), root: root.path.to_string_lossy().into_owned(), path: path.to_string_lossy().into_owned(), size }
}
fn sort(found: &mut Vec<(u8, usize, Entry)>) {
    found.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.cmp(&b.1)).then((a.2.kind != "dir").cmp(&(b.2.kind != "dir"))).then(a.2.name.to_lowercase().cmp(&b.2.name.to_lowercase())));
    found.truncate(MAX_RESULTS);
}

/// Suggestions for what is typed after "#".
/// - "" lists the department folder's top level and the extra folders.
/// - "carpeta/fil" lists inside that folder, filtered by the last part.
/// - "fil" searches every root by name (limited depth, entries and time; ignored and sensitive folders skipped).
pub(super) fn suggest(roots: &[Root], query: &str) -> Vec<Entry> {
    let query = query.replace('\\', "/");
    if let Some(at) = query.rfind('/') {
        let (folder, filter) = (&query[..at], &query[at + 1..]);
        let resolved = resolve(roots, folder);
        if resolved.status != Status::Dir || resolved.sensitive { return Vec::new(); }
        let Some((root, _)) = components(folder).and_then(|p| locate(roots, &p)) else { return Vec::new() };
        let dir = PathBuf::from(&resolved.path);
        let mut found = Vec::new();
        for item in fs::read_dir(&dir).into_iter().flatten().flatten().take(MAX_VISITED) {
            let Some((name, is_dir, size)) = listable(&item) else { continue };
            if let Some(s) = score(&name, filter) { found.push((s, 0, entry(root, join_ref(folder, &name), name.clone(), is_dir, &dir.join(&name), size))); }
        }
        sort(&mut found);
        return found.into_iter().map(|f| f.2).collect();
    }
    let started = Instant::now();
    let mut found = Vec::new();
    let mut visited = 0usize;
    for root in roots {
        if !root.alias.is_empty() {
            if let Some(s) = score(&root.alias, &query) { found.push((s, 0, entry(root, root.alias.clone(), root.alias.clone(), true, &root.path, None))); }
        }
        if query.is_empty() {
            if root.alias.is_empty() {
                for item in fs::read_dir(&root.path).into_iter().flatten().flatten() {
                    let Some((name, is_dir, size)) = listable(&item) else { continue };
                    found.push((1, 0, entry(root, name.clone(), name.clone(), is_dir, &root.path.join(&name), size)));
                }
            }
            continue;
        }
        // Breadth first, so shallow matches come first and a deep tree cannot use the whole budget early.
        let mut queue = std::collections::VecDeque::from([(root.path.clone(), root.alias.clone(), 0usize)]);
        while let Some((dir, prefix, depth)) = queue.pop_front() {
            for item in fs::read_dir(&dir).into_iter().flatten().flatten() {
                visited += 1;
                if visited > MAX_VISITED || started.elapsed() > SEARCH_TIME { break; }
                let Some((name, is_dir, size)) = listable(&item) else { continue };
                let reference = join_ref(&prefix, &name);
                if let Some(s) = score(&name, &query) { found.push((s, depth, entry(root, reference.clone(), name.clone(), is_dir, &dir.join(&name), size))); }
                if is_dir && depth + 1 < MAX_DEPTH && !ignored_dir(&name) { queue.push_back((dir.join(&name), reference, depth + 1)); }
            }
            if visited > MAX_VISITED || started.elapsed() > SEARCH_TIME { break; }
        }
    }
    sort(&mut found);
    found.into_iter().map(|f| f.2).collect()
}

/// Why a file travels as path only.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) enum PathOnly { Sensitive, Large, Binary, Budget,
    /// A small image: the agent receives it as a real image next to the message.
    Image,
    /// A document (PDF, Word, Excel, PowerPoint, OpenDocument) with no text in it, typically scanned pages.
    NoText,
    /// A document that could not be read (damaged, encrypted, too slow).
    Unreadable,
    /// An image that could not go as an image (over the size limit, or more images than a message may carry).
    ImageLimit }

/// One reference as it is attached to the message for the agent.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Attachment {
    #[serde(rename = "ref")] pub reference: String,
    pub kind: &'static str,
    pub path: String,
    #[serde(skip_serializing_if = "Option::is_none")] pub size: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")] pub content: Option<String>,
    #[serde(skip_serializing_if = "std::ops::Not::not")] pub truncated: bool,
    #[serde(skip_serializing_if = "Option::is_none")] pub total_chars: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")] pub entries: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")] pub more_entries: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")] pub path_only: Option<PathOnly>,
    pub note: String,
    /// The file that really goes to the model when it is not the referenced one: a smaller copy of a big image (the original stays untouched).
    #[serde(skip)] pub image_path: Option<PathBuf>,
}

/// An image of the message that goes to the agent as a real image.
#[derive(Debug, Clone)]
pub(super) struct ImageFile { pub mime: &'static str, pub path: PathBuf }
/// The images of the attachments that were marked to travel as images (at most `MAX_IMAGES`).
pub(super) fn image_files(attachments: &[Attachment]) -> Vec<ImageFile> {
    attachments.iter().filter(|a| a.kind == "file" && a.path_only == Some(PathOnly::Image)).filter_map(|a| {
        let path = a.image_path.clone().unwrap_or_else(|| PathBuf::from(&a.path));
        Some(ImageFile { mime: image_mime(&path.to_string_lossy())?, path })
    }).take(MAX_IMAGES).collect()
}

/// First line of the text files the app writes next to documents; only a file that starts with it is ever replaced.
const SIDECAR_MARK: &str = "[Texto extraído por Sheansuke Agents; archivo generado, se puede borrar]";
/// Saves the full extracted text of a document next to it: `report.pdf.txt`, or `report.pdf.extracted.txt` when that name is
/// a file of the user's. A file is replaced only when it starts with `SIDECAR_MARK`, and never through a link. Returns the
/// ending that was used (".txt" or ".extracted.txt"), or None when nothing could be written (a read-only folder): the
/// agent then only has the text that was inlined.
fn save_sidecar(original: &Path, text: &str) -> Option<&'static str> {
    let content = format!("{SIDECAR_MARK}\n\n{text}\n");
    for ending in [".txt", ".extracted.txt"] {
        let path = PathBuf::from(format!("{}{ending}", original.display()));
        match fs::symlink_metadata(&path) {
            Err(_) => {
                // Not there: created only if still not there (no link can be followed to a file that is not ours).
                if fs::OpenOptions::new().write(true).create_new(true).open(&path).and_then(|mut file| std::io::Write::write_all(&mut file, content.as_bytes())).is_ok() { return Some(ending); }
            }
            Ok(meta) if meta.is_file() && !meta.file_type().is_symlink() && fs::read_to_string(&path).is_ok_and(|existing| existing.starts_with(SIDECAR_MARK)) => {
                if fs::read_to_string(&path).is_ok_and(|existing| existing == content) || fs::write(&path, content.as_bytes()).is_ok() { return Some(ending); }
            }
            Ok(_) => {}
        }
    }
    None
}

/// A copy of a big image that fits a model: at most 4 MB, the longest side 2048 pixels or less (smaller when needed), JPEG
/// (a transparent background becomes white). Kept in the app's cache folder under a name made from the file's path, size and
/// date, so the same image is shrunk once. None when the image cannot be decoded or shrunk (the caller sends the path).
pub(super) fn shrink_image(path: &Path) -> Option<PathBuf> {
    let cache = super::chat_storage::app_root().ok()?.join("cache").join("images");
    shrink_image_in(path, &cache)
}
fn shrink_image_in(path: &Path, cache: &Path) -> Option<PathBuf> {
    use std::hash::{Hash, Hasher};
    let meta = fs::metadata(path).ok()?;
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    (path, meta.len(), meta.modified().ok()).hash(&mut hasher);
    let target = cache.join(format!("{:016x}.jpg", hasher.finish()));
    if fs::metadata(&target).is_ok_and(|m| m.len() > 0 && m.len() <= MAX_IMAGE_BYTES) { return Some(target); }
    let mut reader = image::ImageReader::open(path).ok()?.with_guessed_format().ok()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(30_000);
    limits.max_image_height = Some(30_000);
    limits.max_alloc = Some(1024 * 1024 * 1024);
    reader.limits(limits);
    let decoded = reader.decode().ok()?;
    let mut flat = image::RgbaImage::from_pixel(decoded.width(), decoded.height(), image::Rgba([255, 255, 255, 255]));
    image::imageops::overlay(&mut flat, &decoded.to_rgba8(), 0, 0);
    let base = image::DynamicImage::ImageRgba8(flat);
    fs::create_dir_all(cache).ok()?;
    for side in [2048u32, 1568, 1024, 768, 512] {
        let sized = if base.width().max(base.height()) > side { base.resize(side, side, image::imageops::FilterType::Triangle) } else { base.clone() };
        let rgb = sized.to_rgb8();
        for quality in [85u8, 70, 50] {
            let mut bytes = Vec::new();
            if image::codecs::jpeg::JpegEncoder::new_with_quality(&mut bytes, quality).encode_image(&rgb).is_err() { continue; }
            if bytes.len() as u64 <= MAX_IMAGE_BYTES {
                let part = cache.join(format!(".{:016x}.part", hasher.finish()));
                fs::write(&part, &bytes).ok()?;
                fs::rename(&part, &target).ok()?;
                return Some(target);
            }
        }
    }
    None
}

/// Turns the references of a message into attachments. References that do not exist, point outside the roots or are
/// invalid are left out (they stay as plain text). More than MAX_REFERENCES distinct references is an error.
pub(super) fn attach(roots: &[Root], references: &[String]) -> Result<Vec<Attachment>, &'static str> {
    let mut distinct: Vec<&String> = Vec::new();
    for r in references { if !distinct.iter().any(|d| same(d, r)) { distinct.push(r); } }
    if distinct.len() > MAX_REFERENCES { return Err("refs.tooMany"); }
    let mut budget = MAX_TOTAL_CHARS;
    let mut images = 0usize;
    let mut out = Vec::new();
    for reference in distinct {
        let found = resolve(roots, reference);
        match found.status {
            Status::Dir => out.push(folder_attachment(&found)),
            Status::File => {
                let mut item = Attachment { reference: reference.clone(), kind: "file", path: found.path.clone(), size: found.size, content: None, truncated: false, total_chars: None, entries: None, more_entries: None, path_only: None, note: String::new(), image_path: None };
                let is_image = image_mime(&found.path).is_some();
                let document = super::doc_text::Kind::of(&found.path).filter(|_| !is_image);
                let text = if found.sensitive { Err(PathOnly::Sensitive) }
                    else if is_image && found.size.unwrap_or(0) > 0 && found.size.unwrap_or(0) <= MAX_IMAGE_BYTES && images < MAX_IMAGES { images += 1; Err(PathOnly::Image) }
                    else if is_image && images < MAX_IMAGES && found.size.unwrap_or(0) > MAX_IMAGE_BYTES {
                        // Too big for a model: a smaller copy goes instead, and the original stays where it is.
                        match shrink_image(Path::new(&found.path)) { Some(small) => { images += 1; item.image_path = Some(small); item.note = "Image: the original is big, so a smaller copy is attached to this message as a real image and you can see it. The original file is unchanged at its path.".into(); Err(PathOnly::Image) } None => Err(PathOnly::ImageLimit) }
                    }
                    else if is_image { Err(PathOnly::ImageLimit) }
                    else if let Some(kind) = document {
                        // The text of a PDF or Office document, read locally: the original is binary and stays untouched.
                        match super::doc_text::extract(Path::new(&found.path), kind) {
                            Ok(text) => Ok(text),
                            Err(super::doc_text::Failure::NoText) => Err(PathOnly::NoText),
                            Err(super::doc_text::Failure::Unreadable) => Err(PathOnly::Unreadable),
                            Err(super::doc_text::Failure::TooBig) => Err(PathOnly::Large),
                        }
                    }
                    else if found.size.unwrap_or(0) > MAX_READ_BYTES { Err(PathOnly::Large) } else { read_text(Path::new(&found.path)).ok_or(PathOnly::Binary) };
                let text = text.and_then(|t| if budget == 0 { Err(PathOnly::Budget) } else { Ok(t) });
                match text {
                    Ok(text) => {
                        let total = text.chars().count();
                        let limit = MAX_FILE_CHARS.min(budget);
                        let content: String = text.chars().take(limit).collect();
                        budget -= content.chars().count();
                        item.truncated = total > limit;
                        item.note = match document {
                            None if item.truncated => format!("Content cut: only the first {limit} of {total} characters are included."),
                            None => "Full content included.".into(),
                            Some(kind) if item.truncated => {
                                // The rest of the text goes next to the original so the agent can read it with its file tools.
                                let saved = save_sidecar(Path::new(&found.path), &text).map(|ending| format!(" The full extracted text is saved as {reference}{ending}: read it with your file tools."));
                                format!("Text extracted from this {} document (the original is binary and unchanged). Content cut: only the first {limit} of {total} characters are included.{}", kind.label(), saved.unwrap_or_default())
                            }
                            Some(kind) => format!("Text extracted from this {} document (the original is binary and unchanged). Full text included.", kind.label()),
                        };
                        item.total_chars = Some(total);
                        item.content = Some(content);
                    }
                    Err(reason) => {
                        item.note = match reason {
                            PathOnly::Sensitive => "Content NOT included: the app never sends files that may hold secrets (keys, .env, credentials).",
                            PathOnly::Large => "Content NOT included: the file is too big; only its path and size are sent.",
                            PathOnly::Binary => "Content NOT included: binary or non UTF-8 file (a video, audio, archive or program, for example) that your file tools cannot read; only its path and size are sent. Do not claim to have seen it; say you cannot open this kind of file if the task needs its content.",
                            PathOnly::Budget => "Content NOT included: this message already carries the most file text allowed.",
                            PathOnly::NoText => "Content NOT included: this document has no readable text (it looks like scanned pages or images), so you cannot read it; only its path and size are sent. Tell the user it needs OCR or a text version.",
                            PathOnly::Unreadable => "Content NOT included: this document could not be read (damaged, password-protected or an unsupported variant); only its path and size are sent.",
                            PathOnly::Image if item.image_path.is_some() => item.note.as_str(),
                            PathOnly::Image => "Image: it is attached to this message as a real image, so you can see it. Its path is given too.",
                            PathOnly::ImageLimit => "Image NOT attached as an image (it could not be shrunk, or this message already carries 4 images): only its path and size are sent; you cannot see it.",
                        }.into();
                        item.path_only = Some(reason);
                    }
                }
                out.push(item);
            }
            Status::Missing | Status::Outside | Status::Invalid => {}
        }
    }
    Ok(out)
}

/// A referenced folder: its path and a shallow listing (folders end with "/"; links, sensitive names left out).
fn folder_attachment(found: &Resolved) -> Attachment {
    let mut names: Vec<(bool, String)> = Vec::new();
    if !found.sensitive {
        for item in fs::read_dir(&found.path).into_iter().flatten().flatten() {
            if let Some((name, is_dir, _)) = listable(&item) { names.push((!is_dir, if is_dir { format!("{name}/") } else { name })); }
        }
    }
    names.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.to_lowercase().cmp(&b.1.to_lowercase())));
    let more = names.len().saturating_sub(MAX_FOLDER_ENTRIES);
    let entries: Vec<String> = names.into_iter().take(MAX_FOLDER_ENTRIES).map(|n| n.1).collect();
    let note = if found.sensitive { "Folder that may hold secrets: its content is not listed.".to_owned() }
        else if more > 0 { format!("Shallow listing: first {MAX_FOLDER_ENTRIES} entries, {more} more not shown.") } else { "Shallow listing of the folder (subfolders end with /).".to_owned() };
    Attachment { reference: found.reference.clone(), kind: "dir", path: found.path.clone(), size: None, content: None, truncated: false, total_chars: None, entries: Some(entries), more_entries: (more > 0).then_some(more), path_only: None, note, image_path: None }
}

/// The roots of a department from the database: its folder and its assigned folders.
/// Errors with "Department not found" when the department does not exist.
pub(super) fn department_roots(department_id: &str) -> io::Result<Vec<Root>> {
    let folders = super::chat_storage::list_department_folders(department_id)?;
    let own = super::chat_storage::department_folder(department_id)?;
    let extra: Vec<(String, PathBuf)> = folders.into_iter().map(|f| (f.id, PathBuf::from(f.path))).collect();
    Ok(build_roots(&own, &extra))
}

/// Same note when the agent has the app's file tools (phase C.1): it can open what was not attached.
pub(super) const REFERENCES_NOTE_WITH_FILES: &str = "The last user message has a \"references\" list: files and folders of the department that the user referenced with #, attached by the app as a snapshot. Use their content as context. When a reference has no content (pathOnly) or a folder needs more than its shallow listing, open it with your file tools (sensitive files need the user's approval).";
/// Text added before the conversation when the last message carries references.
pub(super) const REFERENCES_NOTE: &str = "The last user message has a \"references\" list: files and folders of the department that the user referenced with #, attached by the app as a read-only snapshot. Use their content as context. You cannot open files yourself yet: when a reference has no content (pathOnly), say you only know its path and size and do not invent its content.";

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    static N: AtomicUsize = AtomicUsize::new(0);
    struct Tmp(PathBuf);
    impl Drop for Tmp { fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); } }
    fn tmp() -> Tmp {
        let dir = std::env::temp_dir().join(format!("sheansuke-refs-{}-{}", std::process::id(), N.fetch_add(1, Ordering::SeqCst)));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        Tmp(dir)
    }
    fn write(path: &Path, text: &[u8]) { fs::create_dir_all(path.parent().unwrap()).unwrap(); fs::write(path, text).unwrap(); }
    /// department folder with resources/outputs/.agents plus two extra folders named "src" and one named "resources".
    fn setup(base: &Path) -> Vec<Root> {
        let dept = base.join("departments").join("d1");
        for sub in DEPARTMENT_ENTRIES { fs::create_dir_all(dept.join(sub)).unwrap(); }
        write(&dept.join("resources").join("brief.md"), "# Brief\nhola".as_bytes());
        write(&dept.join("resources").join("mi archivo.txt"), b"con espacios");
        write(&dept.join("resources").join(".env"), b"TOKEN=secreto");
        write(&dept.join("resources").join("logo.png"), &[0x89, b'P', b'N', b'G', 0, 1, 2]);
        write(&dept.join("outputs").join("big.txt"), &vec![b'a'; (MAX_READ_BYTES + 10) as usize]);
        let a = base.join("one").join("src");
        let b = base.join("two").join("src");
        let c = base.join("three").join("resources");
        write(&a.join("main.rs"), b"fn main() {}");
        write(&a.join("node_modules").join("lib").join("deep_main.js"), b"x");
        write(&a.join(".ssh").join("config"), b"Host x");
        write(&a.join("keys").join("server.pem"), b"-----BEGIN PRIVATE KEY-----");
        write(&b.join("other.rs"), b"// other");
        write(&c.join("c.txt"), b"c");
        build_roots(&dept, &[("f1".into(), a), ("f2".into(), b), ("f3".into(), c), ("gone".into(), base.join("missing"))])
    }

    #[test]
    fn roots_get_unique_aliases_and_missing_folders_are_left_out() {
        let t = tmp();
        let roots = setup(&t.0);
        let aliases: Vec<&str> = roots.iter().map(|r| r.alias.as_str()).collect();
        assert_eq!(aliases, ["", "src", "src~2", "resources~2"]);
        assert_eq!(roots[1].origin, "folder:f1");
    }

    #[test]
    fn references_resolve_inside_the_department_and_extra_folders() {
        let t = tmp();
        let roots = setup(&t.0);
        let r = resolve(&roots, "resources/brief.md");
        assert_eq!((r.status, r.origin.as_str(), r.path_only, r.size), (Status::File, "department", false, Some(12)));
        assert_eq!(resolve(&roots, "resources").status, Status::Dir);
        assert_eq!(resolve(&roots, "resources/").status, Status::Dir);
        assert_eq!(resolve(&roots, "resources/mi archivo.txt").status, Status::File);
        assert_eq!(resolve(&roots, r"resources\brief.md").status, Status::File, "backslashes are accepted");
        assert_eq!(resolve(&roots, "src/main.rs").origin, "folder:f1");
        assert_eq!(resolve(&roots, "src~2/other.rs").origin, "folder:f2");
        assert_eq!(resolve(&roots, "resources~2/c.txt").origin, "folder:f3");
        assert_eq!(resolve(&roots, "resources/nada.md").status, Status::Missing);
        assert_eq!(resolve(&roots, "src/main.rs").status, Status::File);
    }

    #[test]
    fn traversal_absolute_and_odd_paths_are_refused() {
        let t = tmp();
        let roots = setup(&t.0);
        write(&t.0.join("departments").join("secret.txt"), b"other department data");
        for bad in ["../secret.txt", "resources/../../secret.txt", "src/../../two/src/other.rs", "/etc/passwd", r"C:\Windows\win.ini", "C:/Windows", "resources//brief.md",
                    "./resources", "resources/brief.md:stream", "resources/CON", "resources/nul.txt", "resources/brief.md.", "resources/ brief.md", "", "\"x\"", &"a".repeat(MAX_REF_CHARS + 1)] {
            assert_eq!(resolve(&roots, bad).status, Status::Invalid, "{bad:?}");
        }
        assert!(components(r"\\server\share").is_none());
    }

    #[cfg(unix)]
    #[test]
    fn links_never_lead_outside_a_root() {
        let t = tmp();
        let roots = setup(&t.0);
        write(&t.0.join("outside").join("secret.txt"), b"outside");
        let res = roots[0].path.join("resources");
        std::os::unix::fs::symlink(t.0.join("outside"), res.join("escape")).unwrap();
        std::os::unix::fs::symlink(t.0.join("outside").join("secret.txt"), res.join("secret-link.txt")).unwrap();
        std::os::unix::fs::symlink(t.0.join("nowhere"), res.join("dangling")).unwrap();
        // A link inside the same root is fine: it resolves to a place the user already shares.
        std::os::unix::fs::symlink(res.join("brief.md"), res.join("brief-link.md")).unwrap();
        assert_eq!(resolve(&roots, "resources/escape").status, Status::Outside);
        assert_eq!(resolve(&roots, "resources/escape/secret.txt").status, Status::Outside);
        assert_eq!(resolve(&roots, "resources/secret-link.txt").status, Status::Outside);
        assert_eq!(resolve(&roots, "resources/dangling").status, Status::Outside);
        assert_eq!(resolve(&roots, "resources/brief-link.md").status, Status::File);
        // Links are not offered in suggestions nor in folder listings.
        assert!(suggest(&roots, "resources/").iter().all(|e| !e.name.contains("link") && e.name != "escape"));
        assert!(suggest(&roots, "secret").is_empty(), "search does not walk through links");
        let attached = attach(&roots, &["resources/escape/secret.txt".into(), "resources".into()]).unwrap();
        assert_eq!(attached.len(), 1, "the outside reference is dropped");
        assert!(!attached[0].entries.as_ref().unwrap().iter().any(|e| e.starts_with("escape")));
    }

    #[test]
    fn sensitive_and_ignored_names_are_filtered() {
        for name in [".env", ".env.local", "prod.env", "id_rsa", "id_ed25519", "server.pem", "cert.PFX", "credentials.json", ".npmrc", ".git-credentials", "vault.kdbx"] { assert!(sensitive_name(name), "{name}"); }
        for name in ["brief.md", "id_rsa.pub", "environment.ts", "keyboard.txt", "README.md", "envelope.png"] { assert!(!sensitive_name(name), "{name}"); }
        assert!(sensitive_dir(".ssh") && sensitive_dir(".AWS") && !sensitive_dir("src"));
        assert!(ignored_dir("node_modules") && ignored_dir(".git") && ignored_dir("target") && ignored_dir("__pycache__") && !ignored_dir("docs"));
        let t = tmp();
        let roots = setup(&t.0);
        let env = resolve(&roots, "resources/.env");
        assert!(env.sensitive && env.path_only && env.status == Status::File, "typed by hand it resolves, but only as path");
        assert!(resolve(&roots, "src/.ssh/config").sensitive, "anything inside a credentials folder");
        assert!(resolve(&roots, "src/keys/server.pem").sensitive);
        let listed: Vec<String> = suggest(&roots, "resources/").into_iter().map(|e| e.name).collect();
        assert!(listed.contains(&"brief.md".to_owned()) && !listed.contains(&".env".to_owned()));
        assert!(!suggest(&roots, "src/").iter().any(|e| e.name == ".ssh"));
        assert!(suggest(&roots, "deep_main").is_empty(), "node_modules is not searched");
        assert_eq!(suggest(&roots, "src/node_modules/lib/").len(), 1, "but it can be opened by typing its path");
        assert!(suggest(&roots, "server").is_empty(), "keys are never suggested");
    }

    #[test]
    fn suggestions_list_roots_browse_folders_and_search_by_name() {
        let t = tmp();
        let roots = setup(&t.0);
        let top: Vec<String> = suggest(&roots, "").into_iter().map(|e| e.reference).collect();
        for expected in ["resources", "outputs", ".agents", "src", "src~2", "resources~2"] { assert!(top.contains(&expected.to_owned()), "{expected} in {top:?}"); }
        let inside = suggest(&roots, "resources/bri");
        assert_eq!(inside[0].reference, "resources/brief.md");
        assert_eq!(inside[0].kind, "file");
        let found = suggest(&roots, "main");
        assert_eq!(found[0].reference, "src/main.rs");
        assert_eq!(found[0].origin, "folder:f1");
        assert!(suggest(&roots, "brf").iter().any(|e| e.reference == "resources/brief.md"), "letters in order also match");
        assert!(suggest(&roots, "../").is_empty() && suggest(&roots, "resources/brief.md/").is_empty());
        assert_eq!(score("Brief.md", "brief.md"), Some(0));
        assert_eq!(score("brief.md", "bri"), Some(1));
        assert_eq!(score("my-brief.md", "brief"), Some(2));
        assert_eq!(score("abc", "xyz"), None);
    }

    #[test]
    fn suggestions_are_capped() {
        let t = tmp();
        let roots = setup(&t.0);
        for i in 0..(MAX_RESULTS + 15) { write(&roots[0].path.join("outputs").join(format!("note-{i}.txt")), b"x"); }
        assert_eq!(suggest(&roots, "outputs/").len(), MAX_RESULTS);
        assert_eq!(suggest(&roots, "note").len(), MAX_RESULTS);
    }

    #[test]
    fn documents_are_read_into_text_with_the_rest_saved_next_to_them_and_a_scan_says_so() {
        use std::io::Write;
        let t = tmp();
        let roots = setup(&t.0);
        let dir = t.0.join("departments").join("d1").join("resources");
        let docx = |name: &str, words: usize| {
            let paragraph = "<w:p><w:r><w:t>palabra </w:t></w:r></w:p>".repeat(words);
            let mut writer = zip::ZipWriter::new(fs::File::create(dir.join(name)).unwrap());
            writer.start_file("word/document.xml", zip::write::SimpleFileOptions::default()).unwrap();
            writer.write_all(format!("<w:document><w:body>{paragraph}</w:body></w:document>").as_bytes()).unwrap();
            writer.finish().unwrap();
        };
        docx("corto.docx", 3);
        docx("largo.docx", 8_000);
        write(&dir.join("escaneo.pdf"), b"%PDF-1.4 not really a pdf");
        let refs: Vec<String> = ["resources/corto.docx", "resources/largo.docx", "resources/escaneo.pdf"].iter().map(|s| s.to_string()).collect();
        let got = attach(&roots, &refs).unwrap();
        assert!(got[0].content.as_deref().is_some_and(|c| c.contains("palabra")) && got[0].path_only.is_none() && !got[0].truncated);
        assert!(got[0].note.contains("Text extracted from this Word document") && got[0].note.contains("Full text included"), "{}", got[0].note);
        assert!(got[1].truncated && got[1].note.contains("resources/largo.docx.txt"), "{}", got[1].note);
        let sidecar = fs::read_to_string(dir.join("largo.docx.txt")).unwrap();
        assert!(sidecar.chars().count() > MAX_FILE_CHARS && sidecar.starts_with(SIDECAR_MARK) && sidecar.contains("palabra"), "the whole text is saved next to the original");
        assert!(dir.join("largo.docx").is_file(), "the original stays");
        assert_eq!(got[2].path_only, Some(PathOnly::Unreadable));
        let resolved = resolve(&roots, "resources/corto.docx");
        assert!(!resolved.path_only, "a readable document is not marked as path only");
    }

    #[test]
    fn the_saved_text_never_replaces_a_file_of_the_user_and_never_goes_through_a_link() {
        let t = tmp();
        let original = t.0.join("informe.pdf");
        write(&original, b"%PDF");
        // Free name: created with the app's mark; saving again replaces it (it is ours).
        assert_eq!(save_sidecar(&original, "uno"), Some(".txt"));
        assert_eq!(save_sidecar(&original, "dos"), Some(".txt"));
        assert!(fs::read_to_string(t.0.join("informe.pdf.txt")).unwrap().contains("dos"));
        // A file of the user with that name is left alone: the other name is used.
        write(&t.0.join("otro.pdf.txt"), b"mis notas");
        let other = t.0.join("otro.pdf");
        write(&other, b"%PDF");
        assert_eq!(save_sidecar(&other, "texto"), Some(".extracted.txt"));
        assert_eq!(fs::read(t.0.join("otro.pdf.txt")).unwrap(), b"mis notas");
        // Both names taken by the user's files: nothing is written.
        write(&t.0.join("otro.pdf.extracted.txt"), b"tambien mio");
        assert_eq!(save_sidecar(&other, "texto"), None);
        assert_eq!(fs::read(t.0.join("otro.pdf.extracted.txt")).unwrap(), b"tambien mio");
    }

    #[test]
    fn a_big_image_is_shrunk_into_the_cache_and_the_original_is_left_alone() {
        let t = tmp();
        let big = t.0.join("noise.png");
        let mut seed = 12345u32;
        let noise = image::RgbImage::from_fn(2600, 2600, |_, _| { seed = seed.wrapping_mul(1664525).wrapping_add(1013904223); image::Rgb([(seed >> 24) as u8, (seed >> 16) as u8, (seed >> 8) as u8]) });
        noise.save(&big).unwrap();
        let before = fs::metadata(&big).unwrap().len();
        assert!(before > MAX_IMAGE_BYTES, "the test image must be over the limit ({before})");
        let cache = t.0.join("cache");
        let small = shrink_image_in(&big, &cache).expect("it can be shrunk");
        let bytes = fs::metadata(&small).unwrap().len();
        assert!(bytes > 0 && bytes <= MAX_IMAGE_BYTES, "{bytes}");
        let (w, h) = image::image_dimensions(&small).unwrap();
        assert!(w.max(h) <= 2048, "{w}x{h}");
        assert_eq!(fs::metadata(&big).unwrap().len(), before, "the original is untouched");
        assert_eq!(shrink_image_in(&big, &cache), Some(small), "the same image is shrunk once");
        assert_eq!(shrink_image_in(&t.0.join("missing.png"), &cache), None);
        assert_eq!(shrink_image_in(&t.0.join("not-an-image.png"), &cache), None);
    }

    #[test]
    fn attachments_carry_content_paths_listings_and_clear_limits() {
        let t = tmp();
        let roots = setup(&t.0);
        let refs: Vec<String> = ["resources/brief.md", "resources/logo.png", "outputs/big.txt", "resources/.env", "resources", "resources/nada.md", "../x", "RESOURCES/brief.md"].iter().map(|s| s.to_string()).collect();
        let got = attach(&roots, &refs).unwrap();
        assert_eq!(got.len(), 5, "missing and invalid references stay as text; repeated ones count once");
        assert_eq!(got[0].content.as_deref(), Some("# Brief\nhola"));
        assert!(got[0].path_only.is_none() && !got[0].truncated);
        assert_eq!((got[1].path_only, got[1].size), (Some(PathOnly::Image), Some(7)), "a small image goes as an image");
        assert_eq!(got[2].path_only, Some(PathOnly::Large));
        assert_eq!(got[3].path_only, Some(PathOnly::Sensitive));
        assert!(got[3].content.is_none(), "secrets are never sent");
        assert_eq!(got[4].kind, "dir");
        let entries = got[4].entries.as_ref().unwrap();
        assert!(entries.contains(&"brief.md".to_owned()) && !entries.contains(&".env".to_owned()));
        let json = serde_json::to_string(&got).unwrap();
        assert!(!json.contains("secreto"));
    }

    #[test]
    fn long_files_are_cut_and_the_message_budget_is_respected() {
        let t = tmp();
        let roots = setup(&t.0);
        let long = "ñ".repeat(MAX_FILE_CHARS + 500);
        for i in 0..4 { write(&roots[0].path.join("outputs").join(format!("long{i}.txt")), long.as_bytes()); }
        let refs: Vec<String> = (0..4).map(|i| format!("outputs/long{i}.txt")).collect();
        let got = attach(&roots, &refs).unwrap();
        for item in &got[..3] {
            assert!(item.truncated && item.content.as_ref().unwrap().chars().count() == MAX_FILE_CHARS);
            assert!(item.note.contains("cut") && item.total_chars == Some(MAX_FILE_CHARS + 500));
        }
        assert_eq!(got[3].path_only, Some(PathOnly::Budget), "beyond {MAX_TOTAL_CHARS} characters files go as path only");
        let total: usize = got.iter().filter_map(|a| a.content.as_ref()).map(|c| c.chars().count()).sum();
        assert!(total <= MAX_TOTAL_CHARS);
    }

    #[test]
    fn at_most_ten_references_per_message() {
        let t = tmp();
        let roots = setup(&t.0);
        let refs: Vec<String> = (0..=MAX_REFERENCES).map(|i| format!("x{i}")).collect();
        assert_eq!(attach(&roots, &refs).unwrap_err(), "refs.tooMany");
        assert!(attach(&roots, &refs[..MAX_REFERENCES]).unwrap().is_empty());
    }

    #[test]
    fn folder_listings_are_shallow_and_capped() {
        let t = tmp();
        let roots = setup(&t.0);
        for i in 0..(MAX_FOLDER_ENTRIES + 5) { write(&roots[0].path.join("outputs").join(format!("f{i:03}.txt")), b"x"); }
        let got = attach(&roots, &["outputs".into()]).unwrap();
        assert_eq!(got[0].entries.as_ref().unwrap().len(), MAX_FOLDER_ENTRIES);
        assert_eq!(got[0].more_entries, Some(6), "big.txt + 105 files = 106 entries");
    }
}
