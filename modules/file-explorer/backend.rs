//! File explorer sidebar: a tree of the current department's folders (its own folder with resources, outputs
//! and .agents, plus the assigned extra folders), a text preview, and "open in" actions (system file explorer, VS Code,
//! Cursor, Antigravity).
//!
//! It reuses the roots and path rules of the "#" references (references.rs): paths are relative references, never
//! absolute; no `..`, no links leading outside a root. Credentials are listed (so the user knows they exist) but never
//! previewed or opened in an editor. The user can also delete from the tree, but only into the app's trash (restorable
//! from the activity log), never roots or anything outside them. Errors are stable `explorer.*` / `files.*` codes the
//! UI translates.
use super::chat_refs::{self as refs, Root, Status};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::Read,
    path::{Path, PathBuf},
    time::UNIX_EPOCH,
};

/// Most entries listed for one folder (the rest is reported as truncated).
pub(super) const MAX_ENTRIES: usize = 500;

/// One entry of the tree. `ref` is what the UI sends back to list, preview or open it.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Node {
    #[serde(rename = "ref")] pub reference: String,
    pub name: String,
    pub kind: &'static str,
    /// "department" or "folder:<id>".
    pub origin: String,
    /// Absolute path (the file activity log uses the same text, so the UI can mark files agents changed).
    pub path: String,
    pub size: Option<u64>,
    /// Last modification, milliseconds since 1970.
    pub modified: Option<u64>,
    /// Heavy or generated folder (node_modules, .git…): shown dimmed, not opened by the UI.
    pub ignored: bool,
    /// Keys and credentials: listed, never previewed.
    pub sensitive: bool,
    /// Top-level assigned folder.
    pub root: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Listing { pub reference: String, pub entries: Vec<Node>, pub truncated: bool }

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Preview {
    #[serde(rename = "ref")] pub reference: String,
    pub name: String,
    pub size: u64,
    /// "text", "binary" (not UTF-8 or has NUL bytes), "tooBig" or "sensitive": only "text" carries content.
    pub kind: &'static str,
    pub text: String,
    pub truncated: bool,
}

fn millis(meta: &fs::Metadata) -> Option<u64> {
    meta.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map(|d| d.as_millis() as u64)
}

fn child_ref(parent: &str, name: &str) -> String { if parent.is_empty() { name.to_owned() } else { format!("{parent}/{name}") } }

/// Folders first, then by name; at the top the assigned folders stay after the department's own entries.
fn sort(entries: &mut [Node]) { entries.sort_by(|a, b| (a.kind != "dir", a.name.to_lowercase()).cmp(&(b.kind != "dir", b.name.to_lowercase()))); }

/// Lists one folder of the tree. "" is the top: the department folder's own entries plus one entry per assigned folder.
pub(super) fn list(roots: &[Root], reference: &str) -> Result<Listing, &'static str> {
    let reference = reference.trim_matches('/');
    let mut entries = Vec::new();
    let mut truncated = false;
    if reference.is_empty() {
        let own = roots.iter().find(|r| r.alias.is_empty());
        if let Some(root) = own { truncated = read_dir(root, &root.path, "", false, &mut entries); }
        sort(&mut entries);
        for root in roots.iter().filter(|r| !r.alias.is_empty()) {
            let meta = fs::metadata(&root.path).ok();
            entries.push(Node { reference: root.alias.clone(), name: root.alias.clone(), kind: "dir", origin: root.origin.clone(), path: root.path.to_string_lossy().into_owned(), size: None, modified: meta.as_ref().and_then(millis), ignored: false, sensitive: false, root: true });
        }
    } else {
        let found = refs::resolve(roots, reference);
        match found.status {
            Status::Dir => {}
            Status::File => return Err("explorer.notDir"),
            Status::Outside => return Err("explorer.outside"),
            _ => return Err("explorer.notFound"),
        }
        if found.sensitive { return Err("explorer.sensitive"); }
        let root = roots.iter().find(|r| r.origin == found.origin && refs::within(Path::new(&found.path), &r.path)
            && (r.alias.is_empty() || reference.split('/').next().is_some_and(|first| first.eq_ignore_ascii_case(&r.alias))))
            .ok_or("explorer.notFound")?;
        truncated = read_dir(root, Path::new(&found.path), reference, true, &mut entries);
    }
    if !reference.is_empty() { sort(&mut entries); }
    Ok(Listing { reference: reference.to_owned(), entries, truncated })
}

/// Appends the entries of `dir` (links are skipped). Returns true when the folder has more than MAX_ENTRIES.
fn read_dir(root: &Root, dir: &Path, parent_ref: &str, _nested: bool, out: &mut Vec<Node>) -> bool {
    let Ok(read) = fs::read_dir(dir) else { return false };
    let mut count = 0;
    for item in read.flatten() {
        let Ok(kind) = item.file_type() else { continue };
        if kind.is_symlink() { continue; }
        let name = item.file_name().to_string_lossy().into_owned();
        let reference = child_ref(parent_ref, &name);
        // Names the reference rules cannot express (device names, ':', trailing dots…) could never be opened safely.
        if refs::components(&reference).is_none() { continue; }
        if count >= MAX_ENTRIES { return true; }
        count += 1;
        let Ok(meta) = item.metadata() else { continue };
        let is_dir = meta.is_dir();
        out.push(Node {
            reference, kind: if is_dir { "dir" } else { "file" }, origin: root.origin.clone(), path: item.path().to_string_lossy().into_owned(),
            size: if is_dir { None } else { Some(meta.len()) }, modified: millis(&meta),
            ignored: is_dir && refs::ignored_dir(&name),
            sensitive: if is_dir { refs::sensitive_dir(&name) } else { refs::sensitive_name(&name) },
            root: false, name,
        });
    }
    false
}

/// Text preview of one file: small UTF-8 files only, cut at the same size as chat references.
pub(super) fn preview(roots: &[Root], reference: &str) -> Result<Preview, &'static str> {
    let found = refs::resolve(roots, reference);
    match found.status {
        Status::File => {}
        Status::Dir => return Err("explorer.notFile"),
        Status::Outside => return Err("explorer.outside"),
        _ => return Err("explorer.notFound"),
    }
    let path = PathBuf::from(&found.path);
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let size = found.size.unwrap_or(0);
    let make = |kind: &'static str, text: String, truncated: bool| Preview { reference: reference.to_owned(), name: name.clone(), size, kind, text, truncated };
    if found.sensitive { return Ok(make("sensitive", String::new(), false)); }
    if size > refs::MAX_READ_BYTES { return Ok(make("tooBig", String::new(), false)); }
    let mut bytes = Vec::new();
    fs::File::open(&path).and_then(|f| f.take(refs::MAX_READ_BYTES + 1).read_to_end(&mut bytes)).map_err(|_| "explorer.openFailed")?;
    if bytes.len() as u64 > refs::MAX_READ_BYTES { return Ok(make("tooBig", String::new(), false)); }
    if bytes.contains(&0) { return Ok(make("binary", String::new(), false)); }
    let Ok(text) = String::from_utf8(bytes) else { return Ok(make("binary", String::new(), false)) };
    let text = text.strip_prefix('\u{feff}').map(str::to_owned).unwrap_or(text);
    if text.chars().count() > refs::MAX_FILE_CHARS { Ok(make("text", text.chars().take(refs::MAX_FILE_CHARS).collect(), true)) } else { Ok(make("text", text, false)) }
}

// ---- Delete ----------------------------------------------------------------------------------------------------

/// The real path of what the user wants to delete, checked against the roots. The department folder itself ("") and
/// the assigned folders are refused here; the gate repeats every check (roots, links, protected places).
fn delete_path(roots: &[Root], reference: &str) -> Result<String, String> {
    let reference = reference.trim_matches('/');
    if reference.is_empty() { return Err("files.rootLocked".into()); }
    let found = refs::resolve(roots, reference);
    match found.status {
        Status::File | Status::Dir => {}
        Status::Outside => return Err("explorer.outside".into()),
        _ => return Err("explorer.notFound".into()),
    }
    Ok(found.path)
}

/// Moves a file or folder of the tree to the app's trash (never a permanent delete) and logs it as done by the user.
/// Returns the id of the log entry, which the activity log can restore. Errors are "explorer.*" or "files.*" codes.
pub(super) fn delete(roots: &[Root], department: &str, reference: &str) -> Result<String, String> {
    let path = delete_path(roots, reference)?;
    super::file_gate::delete_as_user(department, &path).map(|entry| entry.id)
}

// ---- Editors -------------------------------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum Editor { Code, Cursor, Antigravity }
impl Editor {
    pub(super) const ALL: [Editor; 3] = [Editor::Code, Editor::Cursor, Editor::Antigravity];
    fn label(self) -> &'static str { match self { Self::Code => "VS Code", Self::Cursor => "Cursor", Self::Antigravity => "Antigravity" } }
    /// Command names looked for in PATH, in order.
    fn commands(self) -> &'static [&'static str] {
        match self {
            Self::Code => &["code.cmd", "code.exe", "code"],
            Self::Cursor => &["cursor.cmd", "cursor.exe", "cursor"],
            Self::Antigravity => &["antigravity.cmd", "antigravity.exe", "antigravity", "agy.cmd", "agy.exe", "agy"],
        }
    }
    /// Usual install locations (Windows), tried before PATH: the real program, not a .cmd shim.
    fn install_paths(self) -> Vec<PathBuf> {
        let mut out = Vec::new();
        let local = std::env::var_os("LOCALAPPDATA").map(PathBuf::from);
        let program_files: Vec<PathBuf> = ["ProgramFiles", "ProgramFiles(x86)"].iter().filter_map(|v| std::env::var_os(v)).map(PathBuf::from).collect();
        let (folder, exe) = match self { Self::Code => ("Microsoft VS Code", "Code.exe"), Self::Cursor => ("cursor", "Cursor.exe"), Self::Antigravity => ("Antigravity", "Antigravity.exe") };
        if let Some(local) = local { out.push(local.join("Programs").join(folder).join(exe)); }
        for base in program_files { out.push(base.join(folder).join(exe)); }
        out
    }
}

#[derive(Debug, Clone, Serialize)]
pub(super) struct EditorInfo { pub id: Editor, pub name: &'static str }

/// First existing file called one of `names` in `dirs`.
pub(super) fn find_in_dirs(dirs: &[PathBuf], names: &[&str]) -> Option<PathBuf> {
    for name in names { for dir in dirs { let candidate = dir.join(name); if candidate.is_file() { return Some(candidate); } } }
    None
}

fn launcher(editor: Editor) -> Option<PathBuf> {
    if cfg!(windows) { if let Some(found) = editor.install_paths().into_iter().find(|p| p.is_file()) { return Some(found); } }
    let dirs: Vec<PathBuf> = std::env::var_os("PATH").map(|p| std::env::split_paths(&p).collect()).unwrap_or_default();
    find_in_dirs(&dirs, editor.commands())
}

/// Editors found on this computer (the UI hides the others).
pub(super) fn editors() -> Vec<EditorInfo> {
    Editor::ALL.iter().copied().filter(|e| launcher(*e).is_some()).map(|e| EditorInfo { id: e, name: e.label() }).collect()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum Target { Explorer, Code, Cursor, Antigravity }

/// The real path a reference points at; "" is the department folder itself. Never a path the user typed.
fn target_path(roots: &[Root], reference: &str) -> Result<(PathBuf, bool, bool), &'static str> {
    let reference = reference.trim_matches('/');
    if reference.is_empty() {
        let own = roots.iter().find(|r| r.alias.is_empty()).ok_or("explorer.notFound")?;
        return Ok((own.path.clone(), false, false));
    }
    let found = refs::resolve(roots, reference);
    match found.status {
        Status::File => Ok((PathBuf::from(found.path), true, found.sensitive)),
        Status::Dir => Ok((PathBuf::from(found.path), false, found.sensitive)),
        Status::Outside => Err("explorer.outside"),
        _ => Err("explorer.notFound"),
    }
}

/// Opens a file or folder of the tree in the system file explorer (a file is only selected, never run) or in an editor.
pub(super) fn open(roots: &[Root], reference: &str, target: Target) -> Result<(), &'static str> {
    let (path, is_file, sensitive) = target_path(roots, reference)?;
    let editor = match target {
        Target::Explorer => return super::chat_storage::reveal_in_explorer(&path, is_file).map_err(|_| "explorer.openFailed"),
        Target::Code => Editor::Code,
        Target::Cursor => Editor::Cursor,
        Target::Antigravity => Editor::Antigravity,
    };
    if sensitive { return Err("explorer.sensitive"); }
    let program = launcher(editor).ok_or("explorer.editorMissing")?;
    let mut command = std::process::Command::new(program);
    command.arg(&path);
    #[cfg(windows)]
    { use std::os::windows::process::CommandExt; command.creation_flags(0x0800_0000); }
    command.spawn().map(|_| ()).map_err(|_| "explorer.openFailed")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    static N: AtomicUsize = AtomicUsize::new(0);
    struct Tmp(PathBuf);
    impl Drop for Tmp { fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); } }
    fn tmp() -> Tmp {
        let dir = std::env::temp_dir().join(format!("sheansuke-explorer-{}-{}", std::process::id(), N.fetch_add(1, Ordering::SeqCst)));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        Tmp(dir)
    }
    fn write(path: &Path, bytes: &[u8]) { fs::create_dir_all(path.parent().unwrap()).unwrap(); fs::write(path, bytes).unwrap(); }
    fn setup(base: &Path) -> Vec<Root> {
        let dept = base.join("departments").join("d1");
        for sub in ["resources", "outputs", ".agents"] { fs::create_dir_all(dept.join(sub)).unwrap(); }
        write(&dept.join("resources").join("brief.md"), b"# Brief\nhola");
        write(&dept.join("resources").join(".env"), b"TOKEN=secreto");
        write(&dept.join("resources").join("logo.png"), &[0x89, b'P', b'N', b'G', 0, 1]);
        write(&dept.join("resources").join("latin1.txt"), &[0xE9, 0xE8]);
        write(&dept.join("outputs").join("big.txt"), &vec![b'a'; (refs::MAX_READ_BYTES + 5) as usize]);
        write(&dept.join("outputs").join("long.txt"), "x".repeat(refs::MAX_FILE_CHARS + 50).as_bytes());
        write(&dept.join("resources").join("node_modules").join("a.js"), b"1");
        write(&dept.join("resources").join(".ssh").join("id_rsa"), b"KEY");
        let extra = base.join("extra").join("informes");
        write(&extra.join("q1.txt"), b"q1");
        write(&base.join("secret.txt"), b"fuera");
        refs::build_roots(&dept, &[("f1".into(), extra)])
    }

    #[test]
    fn top_level_lists_department_entries_and_assigned_folders() {
        let t = tmp();
        let roots = setup(&t.0);
        let top = list(&roots, "").unwrap();
        let names: Vec<&str> = top.entries.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, vec![".agents", "outputs", "resources", "informes"]);
        assert!(top.entries.iter().any(|e| e.name == "informes" && e.root && e.origin == "folder:f1"));
        assert!(top.entries.iter().all(|e| e.kind == "dir"));
    }

    #[test]
    fn nested_listing_marks_ignored_and_sensitive_and_sorts_folders_first() {
        let t = tmp();
        let roots = setup(&t.0);
        let l = list(&roots, "resources").unwrap();
        let find = |n: &str| l.entries.iter().find(|e| e.name == n).unwrap();
        assert!(find("node_modules").ignored && find("node_modules").kind == "dir");
        assert!(find(".ssh").sensitive);
        assert!(find(".env").sensitive && !find("brief.md").sensitive);
        assert_eq!(l.entries[0].kind, "dir");
        assert_eq!(find("brief.md").reference, "resources/brief.md");
        assert_eq!(list(&roots, "informes").unwrap().entries[0].reference, "informes/q1.txt");
    }

    #[test]
    fn listing_refuses_unsafe_and_sensitive_paths() {
        let t = tmp();
        let roots = setup(&t.0);
        assert_eq!(list(&roots, "..").err(), Some("explorer.notFound"));
        assert_eq!(list(&roots, "resources/../..").err(), Some("explorer.notFound"));
        assert_eq!(list(&roots, "C:/Windows").err(), Some("explorer.notFound"));
        assert_eq!(list(&roots, "resources/.ssh").err(), Some("explorer.sensitive"));
        assert_eq!(list(&roots, "resources/brief.md").err(), Some("explorer.notDir"));
        assert_eq!(list(&roots, "nope").err(), Some("explorer.notFound"));
    }

    #[test]
    fn preview_reads_text_and_never_secrets_binaries_or_big_files() {
        let t = tmp();
        let roots = setup(&t.0);
        let p = preview(&roots, "resources/brief.md").unwrap();
        assert_eq!((p.kind, p.text.as_str(), p.truncated), ("text", "# Brief\nhola", false));
        assert_eq!(preview(&roots, "resources/.env").unwrap().kind, "sensitive");
        assert!(preview(&roots, "resources/.env").unwrap().text.is_empty());
        assert_eq!(preview(&roots, "resources/.ssh/id_rsa").unwrap().kind, "sensitive");
        assert_eq!(preview(&roots, "resources/logo.png").unwrap().kind, "binary");
        assert_eq!(preview(&roots, "resources/latin1.txt").unwrap().kind, "binary");
        assert_eq!(preview(&roots, "outputs/big.txt").unwrap().kind, "tooBig");
        let long = preview(&roots, "outputs/long.txt").unwrap();
        assert!(long.truncated && long.text.chars().count() == refs::MAX_FILE_CHARS);
        assert_eq!(preview(&roots, "resources").err(), Some("explorer.notFile"));
        assert_eq!(preview(&roots, "../secret.txt").err(), Some("explorer.notFound"));
        assert_eq!(preview(&roots, "informes/q1.txt").unwrap().text, "q1");
    }

    #[test]
    fn open_resolves_only_inside_the_roots() {
        let t = tmp();
        let roots = setup(&t.0);
        assert_eq!(target_path(&roots, "").unwrap().1, false);
        assert!(target_path(&roots, "").unwrap().0.ends_with("d1"));
        let (path, is_file, sensitive) = target_path(&roots, "resources/.env").unwrap();
        assert!(is_file && sensitive && path.ends_with(".env"));
        assert_eq!(target_path(&roots, "..").err(), Some("explorer.notFound"));
        assert_eq!(target_path(&roots, "C:/Windows").err(), Some("explorer.notFound"));
        assert_eq!(target_path(&roots, "missing").err(), Some("explorer.notFound"));
        // A sensitive file never goes to an editor, whatever editors are installed.
        assert_eq!(open(&roots, "resources/.env", Target::Code).err(), Some("explorer.sensitive"));
    }

    #[cfg(unix)]
    #[test]
    fn links_are_not_listed_and_cannot_be_followed_out() {
        let t = tmp();
        let roots = setup(&t.0);
        let dept = t.0.join("departments").join("d1");
        std::os::unix::fs::symlink(t.0.join("secret.txt"), dept.join("resources").join("link.txt")).unwrap();
        std::os::unix::fs::symlink(&t.0, dept.join("resources").join("linkdir")).unwrap();
        let l = list(&roots, "resources").unwrap();
        assert!(!l.entries.iter().any(|e| e.name == "link.txt" || e.name == "linkdir"));
        assert_eq!(list(&roots, "resources/linkdir").err(), Some("explorer.outside"));
        assert_eq!(preview(&roots, "resources/link.txt").err(), Some("explorer.outside"));
        assert_eq!(open(&roots, "resources/link.txt", Target::Explorer).err(), Some("explorer.outside"));
    }

    fn scope_for(base: &Path, roots: &[Root]) -> super::super::file_access::Scope {
        super::super::file_access::Scope::build("d1", roots.to_vec(), None, &base.join("app")).unwrap()
    }

    #[test]
    fn delete_moves_to_the_trash_logs_it_and_can_be_restored() {
        use super::super::{file_access as access, file_gate as gate};
        let t = tmp();
        let roots = setup(&t.0);
        let scope = scope_for(&t.0, &roots);
        let path = delete_path(&roots, "resources/brief.md").unwrap();
        let entry = gate::delete_in(&scope, "d1", &path).unwrap();
        assert!(!Path::new(&path).exists());
        assert!(entry.agent_id == "user" && entry.op == access::Op::Delete && entry.outcome == access::Outcome::Done);
        let trash = entry.trash_id.clone().unwrap();
        assert!(access::trash_exists(&scope, &trash));
        let logged = access::read_log(&scope, None);
        assert!(logged.iter().any(|e| e.id == entry.id && e.restorable));
        access::trash_restore(&scope, &trash).unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"# Brief\nhola");
    }

    #[test]
    fn delete_takes_whole_folders_and_sensitive_files() {
        use super::super::file_gate as gate;
        let t = tmp();
        let roots = setup(&t.0);
        let scope = scope_for(&t.0, &roots);
        let folder = delete_path(&roots, "resources/node_modules").unwrap();
        gate::delete_in(&scope, "d1", &folder).unwrap();
        assert!(!Path::new(&folder).exists());
        let env = delete_path(&roots, "resources/.env").unwrap();
        gate::delete_in(&scope, "d1", &env).unwrap();
        assert!(!Path::new(&env).exists());
        let extra = delete_path(&roots, "informes/q1.txt").unwrap();
        gate::delete_in(&scope, "d1", &extra).unwrap();
        assert!(!Path::new(&extra).exists());
    }

    #[test]
    fn delete_refuses_roots_invalid_paths_and_anything_outside() {
        use super::super::file_gate as gate;
        let t = tmp();
        let roots = setup(&t.0);
        let scope = scope_for(&t.0, &roots);
        assert_eq!(delete_path(&roots, "").err().as_deref(), Some("files.rootLocked"));
        assert_eq!(delete_path(&roots, "/").err().as_deref(), Some("files.rootLocked"));
        assert_eq!(delete_path(&roots, "..").err().as_deref(), Some("explorer.notFound"));
        assert_eq!(delete_path(&roots, "../secret.txt").err().as_deref(), Some("explorer.notFound"));
        assert_eq!(delete_path(&roots, "C:/Windows").err().as_deref(), Some("explorer.notFound"));
        assert_eq!(delete_path(&roots, "missing.txt").err().as_deref(), Some("explorer.notFound"));
        // The assigned folder itself and the department folder cannot go, even when the gate is called directly.
        let assigned = delete_path(&roots, "informes").unwrap();
        assert_eq!(gate::delete_in(&scope, "d1", &assigned).err().as_deref(), Some("files.rootLocked"));
        let own = roots[0].path.to_string_lossy().into_owned();
        assert_eq!(gate::delete_in(&scope, "d1", &own).err().as_deref(), Some("files.rootLocked"));
        let outside = t.0.join("secret.txt").to_string_lossy().into_owned();
        assert_eq!(gate::delete_in(&scope, "d1", &outside).err().as_deref(), Some("files.outside"));
        assert!(t.0.join("secret.txt").exists());
        // The app's own folders (trash, logs) are protected.
        let app_file = t.0.join("app").join("logs").join("x.txt");
        write(&app_file, b"x");
        assert!(gate::delete_in(&scope, "d1", &app_file.to_string_lossy()).is_err());
        assert!(app_file.exists());
    }

    #[cfg(unix)]
    #[test]
    fn delete_never_follows_links_out_of_the_roots() {
        use super::super::file_gate as gate;
        let t = tmp();
        let roots = setup(&t.0);
        let scope = scope_for(&t.0, &roots);
        let dept = t.0.join("departments").join("d1");
        std::os::unix::fs::symlink(t.0.join("secret.txt"), dept.join("resources").join("link.txt")).unwrap();
        assert_eq!(delete_path(&roots, "resources/link.txt").err().as_deref(), Some("explorer.outside"));
        let lexical = dept.join("resources").join("link.txt").to_string_lossy().into_owned();
        assert!(gate::delete_in(&scope, "d1", &lexical).is_err());
        assert!(t.0.join("secret.txt").exists());
    }

    #[test]
    fn finds_editor_commands_in_path_dirs() {
        let t = tmp();
        let (a, b) = (t.0.join("a"), t.0.join("b"));
        write(&b.join("cursor.cmd"), b"");
        write(&a.join("agy"), b"");
        let dirs = [a.clone(), b.clone()];
        assert_eq!(find_in_dirs(&dirs, Editor::Cursor.commands()), Some(b.join("cursor.cmd")));
        assert_eq!(find_in_dirs(&dirs, Editor::Antigravity.commands()), Some(a.join("agy")));
        assert_eq!(find_in_dirs(&dirs, Editor::Code.commands()), None);
    }
}
