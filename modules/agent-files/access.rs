//! What an agent may do with files, decided and done by the app (phase C.1).
//!
//! Agents never touch the disk themselves: their own file and shell tools stay off, and the app offers file
//! tools (see `gate.rs`). Every path goes through this module, which decides where it really points and whether the
//! user must approve the operation:
//! - free: inside the department's "roots" (its own folder and the folders assigned to it), not sensitive;
//! - approval: anything outside the roots (links that lead out included), sensitive files (.env, keys,
//!   credentials, .ssh…), the app's own data (database, trash, logs, other departments) and writes to read-only
//!   places (the agent's own skills folder, which it may read freely);
//! - refused: malformed paths, network or device paths, and the roots themselves (they cannot be moved or deleted).
//!
//! Nothing is ever deleted for good: deletions go to the app's trash, and the previous version of a file that is
//! overwritten or edited is kept there too, so every change can be undone from the activity log. Each write, edit,
//! move, folder creation, deletion and restore, plus every read that needed approval, is appended to a per-department
//! log (who, what, where, when, outcome) that the user can browse.
//!
//! File names and contents are data: they are never run, never pasted into a shell, and only reach the agent as tool
//! results.
use super::chat_refs::{self, Root};
use serde::{Deserialize, Serialize};
use std::{
    collections::VecDeque,
    fs,
    io::{self, Read, Write},
    path::{Component, Path, PathBuf},
    sync::Mutex,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

/// Alias of the agent's own skills folder (read freely, written only with approval).
pub(super) const SKILLS_ALIAS: &str = "@skills";
/// Longest path accepted from an agent.
pub(super) const MAX_PATH_CHARS: usize = 1_000;
/// Largest file read (in pages) by the read tool.
pub(super) const MAX_READ_FILE_BYTES: u64 = 10 * 1024 * 1024;
/// Most characters returned by one read.
pub(super) const MAX_READ_CHARS: usize = 40_000;
/// Most bytes written in one call.
pub(super) const MAX_WRITE_BYTES: usize = 1_000_000;
/// Previous versions bigger than this are not kept in the trash before an overwrite (the write is then refused).
pub(super) const MAX_BACKUP_BYTES: u64 = 50 * 1024 * 1024;
/// Most entries returned by a listing.
pub(super) const MAX_LIST_ENTRIES: usize = 400;
/// Deepest listing.
pub(super) const MAX_LIST_DEPTH: usize = 3;
/// Most results of a search, and its limits.
pub(super) const MAX_FIND_RESULTS: usize = 200;
const FIND_DEPTH: usize = 8;
const FIND_VISITED: usize = 20_000;
const FIND_TIME: Duration = Duration::from_secs(3);
const FIND_TEXT_BYTES: u64 = 1024 * 1024;
/// Limits of a folder copied between drives (move to trash or move across drives).
const MAX_COPY_ENTRIES: usize = 50_000;
const MAX_COPY_BYTES: u64 = 4 * 1024 * 1024 * 1024;
/// Log entries returned to the UI.
pub(super) const MAX_LOG_ENTRIES: usize = 300;
/// A log file is rotated (one old copy kept) past this size.
const MAX_LOG_BYTES: u64 = 5 * 1024 * 1024;

/// Errors the tools return to the agent and the UI translates: `files.<code>`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct FileError { pub code: &'static str, pub detail: String }
impl FileError {
    pub(super) fn new(code: &'static str, detail: impl Into<String>) -> Self { Self { code, detail: detail.into() } }
    /// Text for the agent: stable code plus an English explanation.
    pub(super) fn message(&self) -> String { if self.detail.is_empty() { format!("files.{}", self.code) } else { format!("files.{}: {}", self.code, self.detail) } }
}
fn io_error(e: io::Error) -> FileError { FileError::new("io", e.to_string()) }

/// What the agent works on: the department's roots, its own skills (read only) and the app's private places.
#[derive(Debug, Clone)]
pub(super) struct Scope {
    /// Writable roots: the department folder (alias "") and assigned folders.
    pub roots: Vec<Root>,
    /// Read-only roots (alias "@skills").
    pub read_only: Vec<Root>,
    /// %USERPROFILE%\.sheansukeagents (real path): protected except the department folder and read-only roots.
    pub app_dir: PathBuf,
    /// Real path of the department folder.
    pub own_folder: PathBuf,
    /// Department root is kept as a secondary workspace when a project or worktree is the active scope.
    department_folder: PathBuf,
    /// Parts of the department folder that belong to other scopes (its `worktrees` folder while a project or worktree is active):
    /// they resolve as outside every root, so they need the user's normal approval.
    excluded: Vec<PathBuf>,
    pub trash_dir: PathBuf,
    pub log_file: PathBuf,
}

impl Scope {
    /// The scope of an agent of a department, read from the database and the disk.
    pub(super) fn for_agent(agent_id: &str, department: &str) -> io::Result<Self> {
        let all = chat_refs::department_roots(department)?;
        let project_id = super::chat_storage::active_project_id(department)?;
        let worktree_id = super::chat_storage::active_worktree_id(department)?;
        // Fails closed: a selection that cannot be resolved (folder removed, worktree deleted outside the app) never widens the scope.
        let worktree = match worktree_id.as_deref() {
            Some(id) => Some(super::git_review::managed_worktree_path(&all, id).map_err(|_| io::Error::other("git.worktreeContextUnavailable"))?.ok_or_else(|| io::Error::other("git.worktreeContextMissing"))?),
            None => None,
        };
        let project = match project_id.as_deref() {
            Some(id) if worktree.is_none() => Some(super::git_review::project_paths(&all, id).map_err(|_| io::Error::other("git.projectContextUnavailable"))?.ok_or_else(|| io::Error::other("git.projectContextMissing"))?),
            _ => None,
        };
        let (roots, excluded) = scoped_roots(all, project, worktree.as_deref())?;
        let app = super::chat_storage::app_root()?;
        let skills = super::skill_store::skills_dir(&app, agent_id)?;
        let mut scope = Self::build(department, roots, Some(&skills), &app)?;
        scope.excluded = excluded;
        Ok(scope)
    }
    /// Builds a scope from explicit places (also used by tests).
    pub(super) fn build(department: &str, roots: Vec<Root>, skills: Option<&Path>, app: &Path) -> io::Result<Self> {
        let app_dir = chat_refs::real(app).unwrap_or_else(|_| app.to_path_buf());
        let own_folder = roots.iter().find(|r| r.alias.is_empty()).map(|r| r.path.clone()).ok_or_else(|| io::Error::other("Department folder not found"))?;
        let department_folder=roots.iter().find(|r|r.origin=="department").map(|r|r.path.clone()).unwrap_or_else(||own_folder.clone());
        let read_only = skills.and_then(|s| chat_refs::real(s).ok()).filter(|p| p.is_dir())
            .map(|path| vec![Root { alias: SKILLS_ALIAS.into(), path, origin: "agent-skills".into() }]).unwrap_or_default();
        Ok(Self { roots, read_only, trash_dir: app.join("trash").join("agent-files").join(department), log_file: app.join("logs").join("file-activity").join(format!("{department}.jsonl")), app_dir, own_folder, department_folder, excluded: Vec::new() })
    }
    /// Lines describing the roots for the agent's prompt and the list_roots tool.
    pub(super) fn describe(&self) -> String {
        let mut out = String::new();
        for root in &self.roots {
            let name = if root.alias.is_empty() { match root.origin.as_str() { "worktree" => "(active worktree: paths without a prefix go here)".to_owned(), "project" => "(active project: paths without a prefix go here)".to_owned(), _ => "(department folder: paths without a prefix go here)".to_owned() } } else { format!("{}/", root.alias) };
            out.push_str(&format!("- {name} -> {} [read and write]\n", root.path.display()));
        }
        for root in &self.read_only { out.push_str(&format!("- {}/ -> {} [your own skills: read only]\n", root.alias, root.path.display())); }
        if self.roots.iter().any(|r| r.origin == "worktree" || r.origin == "project") {
            out.push_str("The user limited this work to the folders above; other department sources and the department's worktrees folder are outside it and need the user's approval.\n");
        }
        out
    }
}

/// The roots an agent gets for the department's current selection, and the department subfolders that stay outside them.
/// - Nothing selected (`All · department context`): every root, as assigned.
/// - A project (its main copy): only that project's folders, the first one as the default path; the department folder stays
///   reachable as `department/` (outputs, resources, skills) without its `worktrees` folder.
/// - A worktree: only that worktree as the default path, plus the department folder in the same way. A worktree wins over a project.
/// Sources outside the selection are not removed from the department: they are simply "outside", so the normal approval applies.
fn scoped_roots(all: Vec<Root>, project: Option<Vec<PathBuf>>, worktree: Option<&Path>) -> io::Result<(Vec<Root>, Vec<PathBuf>)> {
    if project.is_none() && worktree.is_none() { return Ok((all, Vec::new())); }
    let mut department = all.iter().find(|root| root.origin == "department" && root.alias.is_empty()).cloned().ok_or_else(|| io::Error::other("Department folder not found"))?;
    let mut picked: Vec<(PathBuf, &'static str)> = Vec::new();
    if let Some(path) = worktree {
        let path = chat_refs::real(path)?;
        if !path.is_dir() || !chat_refs::within(&path, &department.path) { return Err(io::Error::other("git.worktreeContextUnsafe")); }
        picked.push((path, "worktree"));
    } else {
        for path in project.unwrap_or_default() {
            let path = chat_refs::real(&path)?;
            // A project is always made of folders the user assigned.
            if !path.is_dir() || !all.iter().any(|root| root.origin != "department" && chat_refs::within(&path, &root.path)) { return Err(io::Error::other("git.projectContextUnsafe")); }
            if !picked.iter().any(|(p, _)| *p == path) { picked.push((path, "project")); }
        }
        if picked.is_empty() { return Err(io::Error::other("git.projectContextMissing")); }
    }
    let mut roots: Vec<Root> = Vec::new();
    for (index, (path, origin)) in picked.into_iter().enumerate() {
        let alias = if index == 0 { String::new() } else {
            let base = path.file_name().map(|n| n.to_string_lossy().into_owned()).filter(|n| !n.is_empty()).unwrap_or_else(|| "project".into());
            let mut alias = base.clone(); let mut n = 2;
            while alias.eq_ignore_ascii_case("department") || roots.iter().any(|r: &Root| r.alias.eq_ignore_ascii_case(&alias)) { alias = format!("{base}~{n}"); n += 1; }
            alias
        };
        roots.push(Root { alias, path, origin: origin.into() });
    }
    let excluded = vec![department.path.join("worktrees")];
    department.alias = "department".into();
    roots.push(department);
    Ok((roots, excluded))
}

/// Where a path really points.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Place { Root(usize), ReadOnly(usize), Outside }

/// Why an operation needs the user's approval.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) enum Reason { Outside, Link, Sensitive, Protected, ReadOnly, GitData }
impl Reason { pub(super) fn key(&self) -> &'static str { match self { Self::Outside => "outside", Self::Link => "link", Self::Sensitive => "sensitive", Self::Protected => "protected", Self::ReadOnly => "readOnly", Self::GitData => "gitData" } } }

/// A path given by the agent, resolved.
#[derive(Debug, Clone)]
pub(super) struct Target {
    /// What the agent wrote.
    pub given: String,
    /// The real path (links followed; for a path that does not exist yet, its deepest existing folder is real).
    pub path: PathBuf,
    pub place: Place,
    pub exists: bool,
    pub is_dir: bool,
    /// The path looks inside a root but a link takes it out.
    pub via_link: bool,
    pub sensitive: bool,
    /// Inside a Git repository's own data (`.git`, a linked worktree's `.git` file, a bare or separate git dir): its config and
    /// hooks make Git run programs, so changing them is never free.
    pub git_data: bool,
    pub protected: bool,
    /// The target is a root itself (cannot be moved or deleted).
    pub is_root: bool,
}

/// Operations, as logged and shown in approvals.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) enum Op { List, Read, Find, Write, Edit, CreateFolder, Move, Delete, Restore,
    /// A call to a tool of one of the app's MCP servers (phase C.3); logged and approved like file operations.
    Mcp,
    /// An agent of an ordered flow asks the user before an important action (tool request_approval, phase D.1).
    Ask,
    /// The user deleted an agent for good, or restored one from the trash (phase E; logged with agent_id "user").
    AgentDelete, AgentRestore,
    /// The user moved a chat to the trash, or restored one from it (logged with agent_id "user"; the path is the chat's title).
    ChatDelete, ChatRestore }
impl Op {
    pub(super) fn writes(&self) -> bool { !matches!(self, Self::List | Self::Read | Self::Find) }
}

const RESERVED: [&str; 22] = ["con", "prn", "aux", "nul", "com1", "com2", "com3", "com4", "com5", "com6", "com7", "com8", "com9", "lpt1", "lpt2", "lpt3", "lpt4", "lpt5", "lpt6", "lpt7", "lpt8", "lpt9"];
/// One folder or file name of an absolute path: same rules as references (no ':' streams, no device names…).
fn valid_part(part: &str) -> bool {
    if part.is_empty() || part == "." || part == ".." || part.ends_with('.') || part.ends_with(' ') || part.starts_with(' ') { return false; }
    if part.chars().any(|c| c.is_control() || matches!(c, ':' | '"' | '*' | '?' | '<' | '>' | '|')) { return false; }
    !RESERVED.contains(&part.split('.').next().unwrap_or("").to_lowercase().as_str())
}

/// Added to path errors so the agent knows what to do next.
pub(super) const PATH_HINT: &str = "Call list_roots to see your folders, then pass \"alias/path\" (for example \"resources/brief.md\"), \"\" or \".\" for the department folder, or a full path";
fn bad_path(detail: impl std::fmt::Display) -> FileError { FileError::new("invalidPath", format!("{detail}. {PATH_HINT}")) }

/// Leading "./" (or ".\") parts and a lone "." mean "here": the department folder.
fn strip_here(mut text: &str) -> &str {
    loop {
        if text == "." { return ""; }
        match text.strip_prefix("./").or_else(|| text.strip_prefix(".\\")) {
            Some(rest) => text = rest.trim_start_matches(['/', '\\']),
            None => return text,
        }
    }
}
/// The user's home folder (USERPROFILE on Windows, HOME elsewhere).
fn home_dir() -> Option<PathBuf> { std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(PathBuf::from).filter(|p| p.is_absolute()) }
/// "~" and "~/…" (or "~\…") become a full path in the user's home folder, so the usual approval rules apply to it.
/// "~name" is not expanded (it is an ordinary name).
fn expand_home(text: &str, home: Option<PathBuf>) -> Result<Option<String>, FileError> {
    let rest = if text == "~" { "" } else if let Some(r) = text.strip_prefix("~/").or_else(|| text.strip_prefix("~\\")) { r } else { return Ok(None) };
    let home = home.ok_or_else(|| bad_path("\"~\" cannot be used here (no home folder is known)"))?;
    let mut out = home.to_string_lossy().into_owned();
    let rest = rest.trim_start_matches(['/', '\\']);
    if !rest.is_empty() { out.push(std::path::MAIN_SEPARATOR); out.push_str(rest); }
    Ok(Some(out))
}
/// "C:\…" or "C:/…".
fn looks_like_drive(text: &str) -> bool {
    let b = text.as_bytes();
    b.len() >= 2 && b[0].is_ascii_alphabetic() && b[1] == b':' && (b.len() == 2 || b[2] == b'/' || b[2] == b'\\')
}

/// The lexical path the agent means: an absolute local path, or a path relative to the roots ("alias/…", or the
/// department folder when the first part is not an alias). "", "." and "./…" mean the department folder; "~" the
/// user's home folder; "/" and "\" are both accepted as separators. ".." and device names are refused anywhere, and
/// so are network, device and drive-relative paths.
fn lexical(scope: &Scope, given: &str) -> Result<PathBuf, FileError> {
    lexical_with(scope, given, home_dir())
}
fn lexical_with(scope: &Scope, given: &str, home: Option<PathBuf>) -> Result<PathBuf, FileError> {
    let text = given.trim();
    if text.chars().count() > MAX_PATH_CHARS || text.chars().any(char::is_control) { return Err(bad_path("path too long or with control characters")); }
    let text = strip_here(text);
    if text.is_empty() { return Ok(scope.own_folder.clone()); }
    let expanded = expand_home(text, home)?;
    let text = expanded.as_deref().unwrap_or(text);
    if !cfg!(windows) && looks_like_drive(text) { return Err(bad_path(format!("\"{text}\" is a Windows path, but this computer is not Windows: use a path like /home/name/folder"))); }
    // Outside Windows a backslash is taken as a separator too (agents often mix both styles).
    let text: std::borrow::Cow<str> = if cfg!(windows) { text.into() } else { text.replace('\\', "/").into() };
    let path = Path::new(text.as_ref());
    if path.is_absolute() || text.starts_with('\\') || text.starts_with('/') {
        if cfg!(windows) && (text.starts_with("\\\\") || text.starts_with("//")) { return Err(bad_path("network and device paths (\\\\server\\…) are not supported")); }
        let mut out = PathBuf::new();
        for component in path.components() {
            match component {
                Component::Prefix(prefix) => match prefix.kind() {
                    std::path::Prefix::Disk(_) => out.push(prefix.as_os_str()),
                    _ => return Err(bad_path("network and device paths are not supported")),
                },
                Component::RootDir => out.push(component.as_os_str()),
                Component::Normal(part) => {
                    let part = part.to_string_lossy();
                    if !valid_part(&part) { return Err(bad_path(format!("invalid name \"{part}\" (\":\", \"*\", \"?\", \"<\", \">\", \"|\", quotes and device names such as con or nul are not allowed)"))); }
                    out.push(part.as_ref());
                }
                Component::CurDir => {}
                Component::ParentDir => return Err(bad_path("\"..\" is not allowed")),
            }
        }
        if !out.is_absolute() { return Err(bad_path("on Windows a full path needs its drive letter (C:\\folder\\file.txt); for a department path drop the leading slash")); }
        return Ok(out);
    }
    // Relative: empty and "." parts are skipped ("a//b", "a/./b"), ".." is refused by components().
    let normal = text.replace('\\', "/");
    let clean: Vec<&str> = normal.split('/').filter(|p| !p.is_empty() && *p != ".").collect();
    if clean.is_empty() { return Ok(scope.own_folder.clone()); }
    if clean.contains(&"..") { return Err(bad_path("\"..\" is not allowed")); }
    let parts = chat_refs::components(&clean.join("/")).ok_or_else(|| bad_path(format!("invalid path \"{given}\": \":\", \"*\", \"?\", \"<\", \">\", \"|\", quotes and device names such as con or nul are not allowed", given = given.trim())))?;
    let first = parts[0].to_lowercase();
    let root = scope.read_only.iter().chain(scope.roots.iter()).find(|r| !r.alias.is_empty() && r.alias.to_lowercase() == first);
    let (base, rest) = match root { Some(r) => (r.path.clone(), &parts[1..]), None => (scope.own_folder.clone(), &parts[..]) };
    Ok(rest.iter().fold(base, |p, part| p.join(part)))
}

/// The prefix to put before a name listed or found under `given`, so the agent can pass the result back as is:
/// "" for the department folder, otherwise the path as written with "/" separators and a trailing "/".
pub(super) fn reuse_prefix(given: &str) -> String {
    let text = strip_here(given.trim());
    let text = if cfg!(windows) { text.replace('/', "\\") } else { text.replace('\\', "/") };
    let sep = if cfg!(windows) { '\\' } else { '/' };
    let text = text.trim_end_matches(sep);
    if text.is_empty() || text == "." { String::new() } else { format!("{text}{sep}") }
}

/// "<path> does not exist" with what to do next.
fn missing(given: &str) -> FileError {
    let shown = if given.trim().is_empty() { "the department folder".to_owned() } else { format!("\"{}\"", given.trim()) };
    FileError::new("notFound", format!("{shown} does not exist. Call list on its parent folder (\"\" lists the department folder) or find to locate it"))
}
fn not_a_folder(given: &str) -> FileError { FileError::new("notAFolder", format!("\"{}\" is a file, not a folder: use read for files", given.trim())) }

/// Follows links: an existing path is canonicalized; a new one keeps its missing tail on top of the real path of its
/// deepest existing folder (so a link anywhere above it is followed too).
fn real_path(path: &Path) -> (PathBuf, bool, bool) {
    if fs::symlink_metadata(path).is_ok() {
        return match chat_refs::real(path) {
            Ok(real) => { let is_dir = real.is_dir(); (real, true, is_dir) }
            // A broken link: report the link itself, it can only be treated as outside.
            Err(_) => (path.to_path_buf(), true, false),
        };
    }
    let mut missing = Vec::new();
    let mut current = path.to_path_buf();
    loop {
        let Some(name) = current.file_name().map(|n| n.to_os_string()) else { return (path.to_path_buf(), false, false) };
        missing.push(name);
        let Some(parent) = current.parent().map(Path::to_path_buf) else { return (path.to_path_buf(), false, false) };
        current = parent;
        if fs::symlink_metadata(&current).is_ok() {
            let base = chat_refs::real(&current).unwrap_or(current);
            return (missing.iter().rev().fold(base, |p, n| p.join(n)), false, false);
        }
    }
}

fn names(path: &Path) -> Vec<String> { path.components().filter_map(|c| match c { Component::Normal(p) => Some(p.to_string_lossy().into_owned()), _ => None }).collect() }
/// A .ssh/.aws… folder anywhere in the path, or a secret-looking file name at its end.
fn is_sensitive(relative: &Path, is_dir: bool) -> bool {
    let parts = names(relative);
    let last = parts.len().saturating_sub(1);
    parts.iter().enumerate().any(|(i, p)| chat_refs::sensitive_dir(p) || (i == last && !is_dir && chat_refs::sensitive_name(p)))
}

/// A path part that Git treats as its own folder: `.git` in any letter case (Windows ignores case), with the trailing dots and spaces
/// Windows drops, or its 8.3 short name `GIT~1`.
fn is_git_name(name: &str) -> bool {
    let name = name.trim_end_matches(['.', ' ']).to_lowercase();
    name == ".git" || name.strip_prefix("git~").is_some_and(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()))
}
/// A folder that is a git directory by what it holds (covers a bare or separate git dir such as `repo.git`, which has no `.git` name).
fn is_git_dir(dir: &Path) -> bool { dir.join("HEAD").is_file() && dir.join("objects").is_dir() && dir.join("refs").is_dir() }
/// Inside Git's own data: a `.git` part below the root, or any folder from the path up to the root that is a git dir.
/// Not covered: a git dir OUTSIDE every root (that is already "outside" and asks), and tools an agent's own provider brings with
/// it (Antigravity's native file tools do not go through this gate).
fn is_git_data(root: &Path, path: &Path, relative: &Path) -> bool {
    names(relative).iter().any(|part| is_git_name(part)) || path.ancestors().take_while(|a| chat_refs::within(a, root)).any(|a| a.is_dir() && is_git_dir(a))
}

/// Resolves what the agent wrote into a target with its place and flags.
pub(super) fn resolve(scope: &Scope, given: &str) -> Result<Target, FileError> {
    let lexical = lexical(scope, given)?;
    let (path, exists, is_dir) = real_path(&lexical);
    let find = |roots: &[Root], p: &Path| roots.iter().position(|r| chat_refs::within(p, &r.path) && !(r.origin == "department" && scope.excluded.iter().any(|e| chat_refs::within(p, e))));
    let place = if let Some(i) = find(&scope.roots, &path) { Place::Root(i) } else if let Some(i) = find(&scope.read_only, &path) { Place::ReadOnly(i) } else { Place::Outside };
    let via_link = place == Place::Outside && (find(&scope.roots, &lexical).is_some() || find(&scope.read_only, &lexical).is_some());
    let relative = match place {
        Place::Root(i) => path.strip_prefix(&scope.roots[i].path).map(Path::to_path_buf).unwrap_or_default(),
        Place::ReadOnly(i) => path.strip_prefix(&scope.read_only[i].path).map(Path::to_path_buf).unwrap_or_default(),
        Place::Outside => path.clone(),
    };
    let sensitive = is_sensitive(&relative, is_dir);
    let git_data = match place { Place::Root(i) => is_git_data(&scope.roots[i].path, &path, &relative), _ => false };
    let protected = chat_refs::within(&path, &scope.app_dir) && !chat_refs::within(&path, &scope.department_folder) && !matches!(place, Place::ReadOnly(_));
    let is_root = scope.roots.iter().chain(scope.read_only.iter()).any(|r| chat_refs::within(&r.path, &path));
    Ok(Target { given: given.trim().to_owned(), path, place, exists, is_dir, via_link, sensitive, git_data, protected, is_root })
}

/// Why `op` on `target` needs the user's approval (empty: allowed without asking).
pub(super) fn reasons(target: &Target, op: Op) -> Vec<Reason> {
    let mut out = Vec::new();
    if target.place == Place::Outside { out.push(Reason::Outside); }
    if target.via_link { out.push(Reason::Link); }
    if matches!(target.place, Place::ReadOnly(_)) && op.writes() { out.push(Reason::ReadOnly); }
    if target.sensitive { out.push(Reason::Sensitive); }
    if target.git_data { out.push(Reason::GitData); }
    if target.protected { out.push(Reason::Protected); }
    out
}

/// Refusals that no approval can lift.
pub(super) fn refuse(target: &Target, op: Op) -> Result<(), FileError> {
    if matches!(op, Op::Delete | Op::Move) && target.is_root { return Err(FileError::new("rootLocked", "a department root folder (or a folder that contains one) cannot be moved or deleted")); }
    Ok(())
}

// ---------------------------------------------------------------------------------------------------------------
// Reading

#[derive(Debug, Clone, Serialize)]
pub(super) struct Listed { pub path: String, pub kind: &'static str, #[serde(skip_serializing_if = "Option::is_none")] pub size: Option<u64>, #[serde(skip_serializing_if = "std::ops::Not::not")] pub sensitive: bool }

/// A folder's content, `depth` levels deep (links are shown, never followed; heavy folders are not entered).
pub(super) fn list(target: &Target, depth: usize) -> Result<(Vec<Listed>, bool), FileError> {
    if !target.exists { return Err(missing(&target.given)); }
    if !target.is_dir { return Err(not_a_folder(&target.given)); }
    let depth = depth.clamp(1, MAX_LIST_DEPTH);
    let mut out = Vec::new();
    let mut queue = VecDeque::from([(target.path.clone(), String::new(), 1usize)]);
    let mut truncated = false;
    while let Some((dir, prefix, level)) = queue.pop_front() {
        // Enumeration is bounded: never more entries than could still be shown (plus one to know it was cut).
        let room = MAX_LIST_ENTRIES.saturating_sub(out.len()) + 1;
        let mut items: Vec<fs::DirEntry> = fs::read_dir(&dir).map_err(io_error)?.flatten().take(room).collect();
        if items.len() == room { truncated = true; items.truncate(room - 1); }
        items.sort_by_key(|e| e.file_name().to_string_lossy().to_lowercase());
        for item in items {
            if out.len() >= MAX_LIST_ENTRIES { truncated = true; break; }
            let Ok(kind) = item.file_type() else { continue };
            let name = item.file_name().to_string_lossy().into_owned();
            let path = if prefix.is_empty() { name.clone() } else { format!("{prefix}/{name}") };
            if kind.is_symlink() { out.push(Listed { path, kind: "link", size: None, sensitive: false }); continue; }
            if kind.is_dir() {
                let sensitive = chat_refs::sensitive_dir(&name);
                out.push(Listed { path: format!("{path}/"), kind: "dir", size: None, sensitive });
                if level < depth && !sensitive && !chat_refs::ignored_dir(&name) { queue.push_back((dir.join(&name), path, level + 1)); }
            } else {
                out.push(Listed { path, kind: "file", size: item.metadata().ok().map(|m| m.len()), sensitive: chat_refs::sensitive_name(&name) });
            }
        }
        if truncated { break; }
    }
    Ok((out, truncated))
}

/// The text of a file (UTF-8, BOM removed) or an error for binary, too big or missing files.
pub(super) fn read_text_file(path: &Path, max: u64) -> Result<String, FileError> {
    let meta = fs::metadata(path).map_err(|_| FileError::new("notFound", path.display().to_string()))?;
    if meta.is_dir() { return Err(FileError::new("notAFile", path.display().to_string())); }
    if meta.len() > max { return Err(FileError::new("tooBig", format!("{} bytes; the most is {max}", meta.len()))); }
    let mut bytes = Vec::new();
    fs::File::open(path).map_err(io_error)?.take(max + 1).read_to_end(&mut bytes).map_err(io_error)?;
    if bytes.contains(&0) { return Err(FileError::new("binary", format!("binary file of {} bytes: only its path and size are available", meta.len()))); }
    let text = String::from_utf8(bytes).map_err(|_| FileError::new("binary", "not UTF-8 text"))?;
    Ok(text.strip_prefix('\u{feff}').map(str::to_owned).unwrap_or(text))
}

/// One page of a text file: characters `offset`..`offset+limit` and the total.
pub(super) fn read(target: &Target, offset: usize, limit: usize) -> Result<(String, usize, usize), FileError> {
    if !target.exists { return Err(missing(&target.given)); }
    let text = read_text_file(&target.path, MAX_READ_FILE_BYTES)?;
    let total = text.chars().count();
    let limit = limit.clamp(1, MAX_READ_CHARS);
    let page: String = text.chars().skip(offset).take(limit).collect();
    let end = (offset + page.chars().count()).min(total);
    Ok((page, end, total))
}

#[derive(Debug, Clone, Serialize)]
pub(super) struct Found { pub path: String, pub kind: &'static str, #[serde(skip_serializing_if = "Option::is_none")] pub line: Option<usize>, #[serde(skip_serializing_if = "Option::is_none")] pub text: Option<String> }

/// Name (and optionally text) search under a folder. `name` may use * and ? or be a plain piece of the name.
pub(super) fn find(target: &Target, name: &str, text: Option<&str>) -> Result<(Vec<Found>, bool), FileError> {
    if !target.exists { return Err(missing(&target.given)); }
    if !target.is_dir { return Err(not_a_folder(&target.given)); }
    let pattern = name.trim().to_lowercase();
    let needle = text.map(str::to_lowercase).filter(|t| !t.is_empty());
    let started = Instant::now();
    let mut visited = 0;
    let mut out = Vec::new();
    let mut limited = false;
    let mut queue = VecDeque::from([(target.path.clone(), String::new(), 0usize)]);
    'outer: while let Some((dir, prefix, depth)) = queue.pop_front() {
        for item in fs::read_dir(&dir).into_iter().flatten().flatten() {
            visited += 1;
            if visited > FIND_VISITED || started.elapsed() > FIND_TIME || out.len() >= MAX_FIND_RESULTS { limited = true; break 'outer; }
            let Ok(kind) = item.file_type() else { continue };
            if kind.is_symlink() { continue; }
            let file = item.file_name().to_string_lossy().into_owned();
            let path = if prefix.is_empty() { file.clone() } else { format!("{prefix}/{file}") };
            let name_ok = pattern.is_empty() || matches_name(&file.to_lowercase(), &pattern);
            if kind.is_dir() {
                if chat_refs::sensitive_dir(&file) { continue; }
                if name_ok && needle.is_none() && !pattern.is_empty() { out.push(Found { path: format!("{path}/"), kind: "dir", line: None, text: None }); }
                if depth + 1 < FIND_DEPTH && !chat_refs::ignored_dir(&file) { queue.push_back((dir.join(&file), path, depth + 1)); }
                continue;
            }
            if !name_ok || chat_refs::sensitive_name(&file) { continue; }
            match &needle {
                None => out.push(Found { path, kind: "file", line: None, text: None }),
                Some(needle) => {
                    let Ok(content) = read_text_file(&item.path(), FIND_TEXT_BYTES) else { continue };
                    if let Some((n, line)) = content.lines().enumerate().find(|(_, l)| l.to_lowercase().contains(needle.as_str())) {
                        out.push(Found { path, kind: "file", line: Some(n + 1), text: Some(line.trim().chars().take(200).collect()) });
                    }
                }
            }
        }
    }
    Ok((out, limited))
}
fn matches_name(name: &str, pattern: &str) -> bool {
    if !pattern.contains('*') && !pattern.contains('?') { return name.contains(pattern); }
    // Iterative two-pointer matcher with single-star backtracking: O(name * pattern) worst case, no recursion.
    fn wild(n: &[char], p: &[char]) -> bool {
        let (mut i, mut j) = (0, 0);
        let (mut star, mut mark) = (None, 0);
        while i < n.len() {
            if j < p.len() && (p[j] == '?' || p[j] == n[i]) && p[j] != '*' { i += 1; j += 1; }
            else if j < p.len() && p[j] == '*' { star = Some(j); mark = i; j += 1; }
            else if let Some(s) = star { j = s + 1; mark += 1; i = mark; }
            else { return false; }
        }
        p[j..].iter().all(|c| *c == '*')
    }
    let (n, p): (Vec<char>, Vec<char>) = (name.chars().collect(), pattern.chars().collect());
    p.len() <= 100 && wild(&n, &p)
}

// ---------------------------------------------------------------------------------------------------------------
// Trash

/// Why something is in the trash.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) enum TrashKind { Deleted, PreviousVersion }

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct TrashEntry { pub id: String, pub original: String, pub kind: TrashKind, pub is_dir: bool, pub time: u64 }

pub(super) fn now_ms() -> u64 { SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0) }

fn copy_tree(from: &Path, to: &Path, entries: &mut usize, bytes: &mut u64) -> io::Result<()> {
    let meta = fs::symlink_metadata(from)?;
    *entries += 1;
    if *entries > MAX_COPY_ENTRIES { return Err(io::Error::other("too many entries to copy")); }
    if meta.file_type().is_symlink() { return Err(io::Error::other("links cannot be copied between drives")); }
    if meta.is_dir() {
        fs::create_dir(to)?;
        for item in fs::read_dir(from)? { let item = item?; copy_tree(&item.path(), &to.join(item.file_name()), entries, bytes)?; }
    } else {
        *bytes += meta.len();
        if *bytes > MAX_COPY_BYTES { return Err(io::Error::other("too much data to copy")); }
        fs::copy(from, to)?;
    }
    Ok(())
}
/// Moves a file or folder; across drives it copies and then removes the original (never removes before copying).
pub(super) fn move_any(from: &Path, to: &Path) -> io::Result<()> {
    match fs::rename(from, to) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == io::ErrorKind::CrossesDevices || e.raw_os_error() == Some(if cfg!(windows) { 17 } else { 18 }) => {
            let (mut entries, mut bytes) = (0, 0);
            if let Err(copy) = copy_tree(from, to, &mut entries, &mut bytes) {
                let _ = if to.is_dir() { fs::remove_dir_all(to) } else { fs::remove_file(to) };
                return Err(copy);
            }
            if fs::symlink_metadata(from)?.is_dir() { fs::remove_dir_all(from) } else { fs::remove_file(from) }
        }
        Err(e) => Err(e),
    }
}

/// Puts `path` (a real path) in the department trash. `copy` keeps the original in place (previous versions).
pub(super) fn trash_put(scope: &Scope, path: &Path, kind: TrashKind, copy: bool) -> Result<TrashEntry, FileError> {
    let id = uuid::Uuid::new_v4().to_string();
    let folder = scope.trash_dir.join(&id);
    fs::create_dir_all(&folder).map_err(io_error)?;
    let name = path.file_name().map(|n| n.to_os_string()).unwrap_or_else(|| "item".into());
    let item = folder.join("item");
    fs::create_dir(&item).map_err(io_error)?;
    let dest = item.join(&name);
    let is_dir = fs::metadata(path).map(|m| m.is_dir()).unwrap_or(false);
    let result = if copy { fs::copy(path, &dest).map(|_| ()) } else { move_any(path, &dest) };
    if let Err(e) = result { let _ = fs::remove_dir_all(&folder); return Err(FileError::new("trashFailed", format!("{e}; nothing was deleted"))); }
    let entry = TrashEntry { id, original: path.to_string_lossy().into_owned(), kind, is_dir, time: now_ms() };
    fs::write(folder.join("entry.json"), serde_json::to_vec_pretty(&entry).unwrap_or_default()).map_err(io_error)?;
    Ok(entry)
}

fn trash_entry(scope: &Scope, id: &str) -> Result<(PathBuf, TrashEntry), FileError> {
    if uuid::Uuid::parse_str(id).is_err() { return Err(FileError::new("trashNotFound", "")); }
    let folder = scope.trash_dir.join(id);
    let entry: TrashEntry = fs::read(folder.join("entry.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).ok_or_else(|| FileError::new("trashNotFound", ""))?;
    let name = Path::new(&entry.original).file_name().map(|n| n.to_os_string()).ok_or_else(|| FileError::new("trashNotFound", ""))?;
    Ok((folder.join("item").join(name), entry))
}
pub(super) fn trash_exists(scope: &Scope, id: &str) -> bool { trash_entry(scope, id).is_ok_and(|(item, _)| fs::symlink_metadata(item).is_ok()) }

/// Puts a trashed item back where it was. A deleted item needs a free place; a previous version replaces the
/// current file, whose content first goes to the trash itself (so restoring is undoable too).
pub(super) fn trash_restore(scope: &Scope, id: &str) -> Result<TrashEntry, FileError> {
    let (item, entry) = trash_entry(scope, id)?;
    let original = PathBuf::from(&entry.original);
    match entry.kind {
        TrashKind::Deleted => {
            if fs::symlink_metadata(&original).is_ok() { return Err(FileError::new("restoreTaken", entry.original.clone())); }
            if let Some(parent) = original.parent() { fs::create_dir_all(parent).map_err(io_error)?; }
            move_any(&item, &original).map_err(io_error)?;
        }
        TrashKind::PreviousVersion => {
            if original.is_dir() { return Err(FileError::new("restoreTaken", entry.original.clone())); }
            if original.is_file() { trash_put(scope, &original, TrashKind::PreviousVersion, true)?; }
            if let Some(parent) = original.parent() { fs::create_dir_all(parent).map_err(io_error)?; }
            fs::copy(&item, &original).map_err(io_error)?;
            fs::remove_file(&item).map_err(io_error)?;
        }
    }
    let _ = fs::remove_dir_all(scope.trash_dir.join(id));
    Ok(entry)
}

// ---------------------------------------------------------------------------------------------------------------
// Writing (the caller has already checked `reasons` and got approval when needed)

/// Keeps the current content of a file before it is replaced (refused if it is too big to keep).
fn keep_previous(scope: &Scope, path: &Path) -> Result<Option<String>, FileError> {
    let Ok(meta) = fs::metadata(path) else { return Ok(None) };
    if meta.is_dir() { return Err(FileError::new("notAFile", path.display().to_string())); }
    if meta.len() > MAX_BACKUP_BYTES { return Err(FileError::new("tooBig", "the current file is too big to keep a copy of it before changing it")); }
    Ok(Some(trash_put(scope, path, TrashKind::PreviousVersion, true)?.id))
}

/// Writes through a temporary file in the same folder, so a failure never leaves half a file.
fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), FileError> {
    let parent = path.parent().ok_or_else(|| FileError::new("invalidPath", ""))?;
    fs::create_dir_all(parent).map_err(io_error)?;
    let temp = parent.join(format!(".sheansuke-{}.tmp", uuid::Uuid::new_v4()));
    let result = (|| { let mut file = fs::File::create(&temp)?; file.write_all(bytes)?; file.sync_all()?; drop(file); fs::rename(&temp, path) })();
    if result.is_err() { let _ = fs::remove_file(&temp); }
    result.map_err(io_error)
}

/// What a change did, for the tool result and the log.
#[derive(Debug, Clone, Default)]
pub(super) struct Done { pub bytes: Option<u64>, pub trash_id: Option<String>, pub created: bool, pub note: String,
    /// Size and hash of what was written (write and edit), for Undo.
    pub after: Option<Stamp> }

pub(super) fn write(scope: &Scope, target: &Target, content: &str, overwrite: bool) -> Result<Done, FileError> {
    if content.len() > MAX_WRITE_BYTES { return Err(FileError::new("tooBig", format!("at most {MAX_WRITE_BYTES} bytes per write"))); }
    if target.exists && target.is_dir { return Err(FileError::new("notAFile", target.given.clone())); }
    if target.exists && !overwrite { return Err(FileError::new("exists", "the file exists; pass overwrite=true to replace it (its previous version is kept in the trash)")); }
    let trash_id = if target.exists { keep_previous(scope, &target.path)? } else { None };
    write_atomic(&target.path, content.as_bytes())?;
    Ok(Done { bytes: Some(content.len() as u64), trash_id, created: !target.exists, note: String::new(), after: Some(stamp_bytes(content.as_bytes())) })
}

pub(super) fn edit(scope: &Scope, target: &Target, old: &str, new: &str, all: bool) -> Result<Done, FileError> {
    if old.is_empty() { return Err(FileError::new("editInvalid", "old_text cannot be empty")); }
    let text = read_text_file(&target.path, MAX_WRITE_BYTES as u64)?;
    let count = text.matches(old).count();
    if count == 0 { return Err(FileError::new("editNotFound", "old_text was not found (it must match exactly, including spaces and line breaks)")); }
    if count > 1 && !all { return Err(FileError::new("editAmbiguous", format!("old_text appears {count} times; add more context or pass replace_all=true"))); }
    let changed = if all { text.replace(old, new) } else { text.replacen(old, new, 1) };
    if changed.len() > MAX_WRITE_BYTES { return Err(FileError::new("tooBig", "")); }
    let trash_id = keep_previous(scope, &target.path)?;
    write_atomic(&target.path, changed.as_bytes())?;
    Ok(Done { bytes: Some(changed.len() as u64), trash_id, created: false, note: format!("{count} replacement(s)"), after: Some(stamp_bytes(changed.as_bytes())) })
}

pub(super) fn create_folder(target: &Target) -> Result<Done, FileError> {
    if target.exists { return if target.is_dir { Ok(Done { note: "already existed".into(), ..Done::default() }) } else { Err(FileError::new("exists", target.given.clone())) }; }
    fs::create_dir_all(&target.path).map_err(io_error)?;
    Ok(Done { created: true, ..Done::default() })
}

pub(super) fn move_to(from: &Target, to: &Target) -> Result<Done, FileError> {
    if !from.exists { return Err(missing(&from.given)); }
    if to.exists { return Err(FileError::new("exists", "the destination exists; delete it first or choose another name")); }
    if chat_refs::within(&to.path, &from.path) { return Err(FileError::new("invalidPath", "a folder cannot be moved inside itself")); }
    if let Some(parent) = to.path.parent() { fs::create_dir_all(parent).map_err(io_error)?; }
    move_any(&from.path, &to.path).map_err(io_error)?;
    Ok(Done::default())
}

pub(super) fn delete(scope: &Scope, target: &Target) -> Result<Done, FileError> {
    if !target.exists { return Err(missing(&target.given)); }
    let entry = trash_put(scope, &target.path, TrashKind::Deleted, false)?;
    Ok(Done { trash_id: Some(entry.id), note: "moved to the app's trash; the user can restore it".into(), ..Done::default() })
}

// ---------------------------------------------------------------------------------------------------------------
// Activity log

/// How a logged operation ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) enum Outcome { Done, Failed, Rejected, Expired }
/// Who decided.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) enum Approval { NotNeeded, Approved, Rejected, Expired, User }

/// What Undo needs to know about a logged operation (flattened into the entry: older entries simply lack these fields and
/// can only be restored one by one).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct LogMeta {
    /// The agent turn (one reply of one agent) that did it, and the ordered flow and step it belonged to, if any.
    #[serde(default, skip_serializing_if = "Option::is_none")] pub turn_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")] pub flow_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")] pub flow_step: Option<i64>,
    /// The operation created the file or folder (it did not exist before).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")] pub created: bool,
    /// Size and hash of the file as the agent left it, to tell later if the user changed it.
    #[serde(default, skip_serializing_if = "Option::is_none")] pub after_size: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")] pub after_hash: Option<u64>,
    /// Set on the "restore" entries Undo writes: the id of the entry it undid.
    #[serde(default, skip_serializing_if = "Option::is_none")] pub undid: Option<String>,
}

/// Size and FNV-1a hash of some content (stable between versions of the app, unlike `DefaultHasher`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Stamp { pub size: u64, pub hash: u64 }
pub(super) fn stamp_bytes(bytes: &[u8]) -> Stamp {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in bytes { hash ^= u64::from(*byte); hash = hash.wrapping_mul(0x0000_0100_0000_01b3); }
    Stamp { size: bytes.len() as u64, hash }
}
/// Whether the file at `path` is still exactly what `size` and `hash` describe.
pub(super) fn file_matches(path: &Path, size: u64, hash: u64) -> bool {
    fs::metadata(path).is_ok_and(|m| m.is_file() && m.len() == size) && fs::read(path).is_ok_and(|bytes| stamp_bytes(&bytes) == Stamp { size, hash })
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct LogEntry {
    pub id: String,
    pub time: u64,
    pub department_id: String,
    /// Agent id, or "user" for restores done in the app.
    pub agent_id: String,
    pub agent_name: String,
    pub op: Op,
    pub path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")] pub to: Option<String>,
    pub outcome: Outcome,
    pub approval: Approval,
    #[serde(default)] pub reasons: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")] pub bytes: Option<u64>,
    /// Trash entry holding what was deleted or the previous version.
    #[serde(default, skip_serializing_if = "Option::is_none")] pub trash_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")] pub error: Option<String>,
    /// Filled in when listed: the trash entry still exists and can be restored.
    #[serde(default)] pub restorable: bool,
    #[serde(flatten)] pub meta: LogMeta,
}

static LOG_LOCK: Mutex<()> = Mutex::new(());

/// Every logged operation also appears in the bottom panel's Output log (in memory, without contents).
fn report(entry: &LogEntry) {
    let op = serde_json::to_value(entry.op).ok().and_then(|v| v.as_str().map(str::to_owned)).unwrap_or_default();
    let outcome = serde_json::to_value(entry.outcome).ok().and_then(|v| v.as_str().map(str::to_owned)).unwrap_or_default();
    let source = match entry.op { Op::Mcp => "mcp", Op::Ask => "approval", Op::AgentDelete | Op::AgentRestore => "agents", Op::ChatDelete | Op::ChatRestore => "chat", _ => "file" };
    let level = match entry.outcome { Outcome::Done => if entry.op.writes() { "success" } else { "info" }, Outcome::Failed => "error", Outcome::Rejected | Outcome::Expired => "warning" };
    let agent = if entry.agent_id == "user" { (String::new(), String::new()) } else { (entry.agent_id.clone(), entry.agent_name.clone()) };
    let detail = match &entry.to { Some(to) => format!("{} → {to}", entry.path), None => entry.path.clone() };
    super::agent_output::push(super::agent_output::Event::new(source, format!("{source}.{op}.{outcome}"), level).department(entry.department_id.clone()).agent(agent.0, agent.1).detail(detail));
}

pub(super) fn append_log(scope: &Scope, entry: &LogEntry) {
    report(entry);
    let _guard = LOG_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let result = (|| -> io::Result<()> {
        if let Some(parent) = scope.log_file.parent() { fs::create_dir_all(parent)?; }
        if fs::metadata(&scope.log_file).is_ok_and(|m| m.len() > MAX_LOG_BYTES) { fs::rename(&scope.log_file, scope.log_file.with_extension("old.jsonl"))?; }
        let mut line = serde_json::to_vec(entry).map_err(io::Error::other)?;
        line.push(b'\n');
        fs::OpenOptions::new().create(true).append(true).open(&scope.log_file)?.write_all(&line)
    })();
    if let Err(e) = result { eprintln!("[sheansuke] No se pudo escribir el registro de archivos: {e}"); }
}

/// Same as append_log, for callers without a Scope (agent deletion, phase E).
pub(super) fn append_log_file(file: &Path, entry: &LogEntry) {
    report(entry);
    match serde_json::to_string(entry) { Ok(line) => append_log_line(file, &line), Err(e) => eprintln!("[sheansuke] No se pudo escribir el registro: {e}") }
}
/// Appends one JSON line to a log file (same lock and rotation as the file activity log).
pub(super) fn append_log_line(file: &Path, line: &str) {
    let _guard = LOG_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let result = (|| -> io::Result<()> {
        if let Some(parent) = file.parent() { fs::create_dir_all(parent)?; }
        if fs::metadata(file).is_ok_and(|m| m.len() > MAX_LOG_BYTES) { fs::rename(file, file.with_extension("old.jsonl"))?; }
        fs::OpenOptions::new().create(true).append(true).open(file)?.write_all(format!("{line}\n").as_bytes())
    })();
    if let Err(e) = result { eprintln!("[sheansuke] No se pudo escribir el registro: {e}"); }
}

/// Newest first, optionally for one agent.
pub(super) fn read_log(scope: &Scope, agent: Option<&str>) -> Vec<LogEntry> {
    let _guard = LOG_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut lines = Vec::new();
    for file in [scope.log_file.with_extension("old.jsonl"), scope.log_file.clone()] {
        if let Ok(text) = fs::read_to_string(&file) { lines.extend(text.lines().map(str::to_owned)); }
    }
    drop(_guard);
    let mut out: Vec<LogEntry> = lines.iter().rev().filter_map(|l| serde_json::from_str::<LogEntry>(l).ok())
        .filter(|e| agent.is_none_or(|a| e.agent_id == a)).take(MAX_LOG_ENTRIES).collect();
    for entry in &mut out { entry.restorable = entry.trash_id.as_deref().is_some_and(|id| trash_exists(scope, id)); }
    out
}

/// Every entry of the log, oldest first (Undo looks further back than the newest `MAX_LOG_ENTRIES`).
pub(super) fn read_log_all(scope: &Scope) -> Vec<LogEntry> {
    let _guard = LOG_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut out = Vec::new();
    for file in [scope.log_file.with_extension("old.jsonl"), scope.log_file.clone()] {
        if let Ok(text) = fs::read_to_string(&file) { out.extend(text.lines().filter_map(|l| serde_json::from_str::<LogEntry>(l).ok())); }
    }
    out
}

// ---------------------------------------------------------------------------------------------------------------
// Retention of kept versions and deleted items

/// How long previous versions and deleted items stay in the trash, and the most they may take per department.
pub(super) const KEEP_DAYS: u64 = 30;
pub(super) const MAX_KEPT_BYTES: u64 = 2 * 1024 * 1024 * 1024;

#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct PurgeStats { pub removed: usize, pub freed: u64 }

fn dir_bytes(path: &Path) -> u64 {
    let Ok(meta) = fs::symlink_metadata(path) else { return 0 };
    if !meta.is_dir() { return meta.len(); }
    fs::read_dir(path).into_iter().flatten().flatten().map(|e| dir_bytes(&e.path())).sum()
}

/// Removes trash entries older than `keep_ms`, then the oldest ones while the trash is over `max_bytes`. What is removed can no
/// longer be restored or undone (the Undo preview then says "expired").
pub(super) fn purge_trash(scope: &Scope, now: u64, keep_ms: u64, max_bytes: u64) -> PurgeStats {
    let mut entries: Vec<(u64, u64, PathBuf)> = Vec::new();
    for item in fs::read_dir(&scope.trash_dir).into_iter().flatten().flatten() {
        let path = item.path();
        if !path.is_dir() { continue; }
        let time = fs::read(path.join("entry.json")).ok().and_then(|b| serde_json::from_slice::<TrashEntry>(&b).ok()).map(|e| e.time)
            .or_else(|| item.metadata().and_then(|m| m.modified()).ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map(|d| d.as_millis() as u64)).unwrap_or(0);
        entries.push((time, dir_bytes(&path), path));
    }
    entries.sort_by_key(|e| e.0);
    let mut stats = PurgeStats::default();
    let mut total: u64 = entries.iter().map(|e| e.1).sum();
    for (time, bytes, path) in entries {
        let expired = now.saturating_sub(time) > keep_ms;
        if !expired && total <= max_bytes { break; }
        if fs::remove_dir_all(&path).is_ok() { stats.removed += 1; stats.freed += bytes; total = total.saturating_sub(bytes); }
    }
    stats
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wildcards_match_and_adversarial_patterns_stay_fast() {
        assert!(matches_name("report.final.txt", "*.txt") && matches_name("a.rs", "?.rs") && matches_name("abc", "a*c*"));
        assert!(!matches_name("abc", "a*d") && !matches_name("abc", "??") && !matches_name("ab", "a?b") && matches_name("", "***"));
        assert!(matches_name("notes", "notes") && matches_name("my-notes-1", "notes"), "no wildcard: plain piece of the name");
        // Many stars and a final miss used to take exponential time.
        let name = "a".repeat(5000);
        let pattern = format!("{}b", "a*".repeat(50));
        let started = Instant::now();
        assert!(!matches_name(&name, &pattern));
        assert!(started.elapsed() < Duration::from_secs(2), "{:?}", started.elapsed());
    }

    #[test]
    fn listing_a_huge_folder_stops_at_the_limit() {
        let (_t, scope) = setup();
        let target = resolve(&scope, "resources").unwrap();
        for i in 0..(MAX_LIST_ENTRIES + 20) { fs::write(target.path.join(format!("f{i:05}.txt")), "").unwrap(); }
        let (out, truncated) = list(&target, 1).unwrap();
        assert_eq!(out.len(), MAX_LIST_ENTRIES);
        assert!(truncated);
    }

    struct Tmp(PathBuf);
    impl Drop for Tmp { fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); } }
    /// app dir with a department folder, one assigned folder, the agent's skills and a place outside everything.
    fn setup() -> (Tmp, Scope) {
        let base = std::env::temp_dir().join(format!("sheansuke-files-{}", uuid::Uuid::new_v4()));
        let app = base.join("app");
        let dept = app.join("departments").join("d1");
        for sub in ["resources", "outputs", ".agents/skills"] { fs::create_dir_all(dept.join(sub)).unwrap(); }
        fs::write(dept.join("resources").join("brief.md"), "hola\nmundo\n").unwrap();
        fs::write(dept.join("resources").join(".env"), "TOKEN=x").unwrap();
        let extra = base.join("proyecto");
        fs::create_dir_all(extra.join("src")).unwrap();
        fs::write(extra.join("src").join("main.rs"), "fn main() {}\n").unwrap();
        let skills = app.join("agents").join("a1").join("skills").join("demo");
        fs::create_dir_all(&skills).unwrap();
        fs::write(skills.join("SKILL.md"), "---\nname: demo\n---\nbody").unwrap();
        fs::create_dir_all(base.join("fuera")).unwrap();
        fs::write(base.join("fuera").join("secreto.txt"), "afuera").unwrap();
        fs::write(app.join("sheansukeagens.db"), "db").unwrap();
        let roots = chat_refs::build_roots(&dept, &[("f1".into(), extra.clone())]);
        let scope = Scope::build("d1", roots, Some(&app.join("agents").join("a1").join("skills")), &app).unwrap();
        (Tmp(base), scope)
    }
    fn base(scope: &Scope) -> PathBuf { scope.app_dir.parent().unwrap().to_path_buf() }

    /// Scope with a second assigned folder, a worktree below the department's `worktrees` folder and another project's worktree.
    fn scoped(original: &Scope, project: Option<Vec<PathBuf>>, worktree: Option<&Path>) -> Scope {
        let (roots, excluded) = scoped_roots(original.roots.clone(), project, worktree).unwrap();
        let mut scope = Scope::build("d1", roots, Some(&original.app_dir.join("agents").join("a1").join("skills")), &original.app_dir).unwrap();
        scope.excluded = excluded;
        scope
    }
    fn worktrees(original: &Scope) -> (PathBuf, PathBuf) {
        let mine = original.own_folder.join("worktrees").join("proyecto-f1").join("feature");
        let other = original.own_folder.join("worktrees").join("otro-f2").join("rama");
        for dir in [&mine, &other] { fs::create_dir_all(dir).unwrap(); fs::write(dir.join("work.txt"), "w").unwrap(); }
        (mine, other)
    }

    #[test]
    fn all_department_context_keeps_every_assigned_source() {
        let (_tmp, original) = setup();
        let scope = scoped(&original, None, None);
        assert_eq!(scope.roots.len(), original.roots.len());
        assert_eq!(resolve(&scope, "proyecto/src/main.rs").unwrap().place, Place::Root(1));
        assert!(!scope.describe().contains("The user limited"));
    }

    #[test]
    fn active_project_limits_agents_to_that_source_and_keeps_the_department_folder_without_worktrees() {
        let (_tmp, original) = setup();
        let (mine, other) = worktrees(&original);
        // A second assigned folder that is NOT the active project.
        let second = base(&original).join("segundo");
        fs::create_dir_all(&second).unwrap();
        fs::write(second.join("x.txt"), "x").unwrap();
        let mut all = original.roots.clone();
        all.push(Root { alias: "segundo".into(), path: chat_refs::real(&second).unwrap(), origin: "folder:f2".into() });
        let (roots, excluded) = scoped_roots(all, Some(vec![original.roots[1].path.clone()]), None).unwrap();
        let mut scope = Scope::build("d1", roots, None, &original.app_dir).unwrap();
        scope.excluded = excluded;

        let code = resolve(&scope, "src/main.rs").unwrap();
        assert_eq!(code.path, original.roots[1].path.join("src/main.rs"), "paths without a prefix go to the project");
        assert!(reasons(&code, Op::Write).is_empty());
        assert!(scope.describe().contains("(active project: paths without a prefix go here)"));
        // The other source is outside: normal approval, never opened by the selection.
        let outside = resolve(&scope, &second.join("x.txt").to_string_lossy()).unwrap();
        assert_eq!(outside.place, Place::Outside);
        assert_eq!(reasons(&outside, Op::Write), vec![Reason::Outside]);
        // Department folder: outputs and resources still work through the `department/` alias.
        let out = resolve(&scope, "department/outputs/a.txt").unwrap();
        assert!(matches!(out.place, Place::Root(_)) && reasons(&out, Op::Write).is_empty());
        // But the department's worktrees folder (every project's worktrees) is outside the scope, even by full path.
        for path in [mine.join("work.txt"), other.join("work.txt")] {
            let t = resolve(&scope, &path.to_string_lossy()).unwrap();
            assert_eq!(t.place, Place::Outside, "{path:?}");
            assert_eq!(reasons(&t, Op::Write), vec![Reason::Outside]);
        }
        let via_alias = resolve(&scope, "department/worktrees/otro-f2/rama/work.txt").unwrap();
        assert_eq!(via_alias.place, Place::Outside);
    }

    #[test]
    fn active_worktree_is_the_only_checkout_available_and_other_worktrees_and_sources_are_outside() {
        let (_tmp, original) = setup();
        let (mine, other) = worktrees(&original);
        let scope = scoped(&original, None, Some(&mine));
        assert_eq!(scope.own_folder, chat_refs::real(&mine).unwrap());
        assert_eq!(resolve(&scope, "work.txt").unwrap().path, scope.own_folder.join("work.txt"));
        assert!(reasons(&resolve(&scope, "work.txt").unwrap(), Op::Write).is_empty());
        assert!(scope.describe().contains("(active worktree: paths without a prefix go here)"));
        assert_eq!(resolve(&scope, "department/resources/brief.md").unwrap().path, original.own_folder.join("resources/brief.md"));
        // The project's real checkout and every other worktree are not available without approval.
        let main_copy = resolve(&scope, &original.roots[1].path.join("src/main.rs").to_string_lossy()).unwrap();
        assert_eq!(main_copy.place, Place::Outside);
        assert_eq!(reasons(&main_copy, Op::Write), vec![Reason::Outside]);
        assert_eq!(resolve(&scope, &other.join("work.txt").to_string_lossy()).unwrap().place, Place::Outside);
        let old_alias = resolve(&scope, "proyecto/src/main.rs").unwrap();
        assert_eq!(old_alias.path, scope.own_folder.join("proyecto/src/main.rs"), "the old alias of the source is gone: it is just a path inside the worktree");
    }

    #[test]
    fn a_command_working_folder_follows_the_same_scope() {
        // run_command resolves `cwd` through resolve(): inside the scope it is a plain root, elsewhere it needs approval.
        let (_tmp, original) = setup();
        let (mine, _) = worktrees(&original);
        let scope = scoped(&original, None, Some(&mine));
        assert_eq!(resolve(&scope, ".").unwrap().place, Place::Root(0));
        assert_eq!(resolve(&scope, &original.roots[1].path.to_string_lossy()).unwrap().place, Place::Outside);
    }

    #[test]
    fn a_selection_that_is_not_inside_the_assigned_folders_is_refused() {
        let (_tmp, original) = setup();
        let outside = base(&original).join("fuera");
        assert!(scoped_roots(original.roots.clone(), Some(vec![outside.clone()]), None).is_err(), "a project outside every assigned folder");
        assert!(scoped_roots(original.roots.clone(), None, Some(&outside)).is_err(), "a worktree outside the department folder");
        assert!(scoped_roots(original.roots.clone(), Some(Vec::new()), None).is_err(), "an empty project never means everything");
        // The department folder itself is not an assigned source either.
        assert!(scoped_roots(original.roots.clone(), Some(vec![original.own_folder.clone()]), None).is_err());
    }

    #[test]
    fn paths_inside_the_roots_are_free_and_resolve_by_alias() {
        let (_t, scope) = setup();
        let brief = resolve(&scope, "resources/brief.md").unwrap();
        assert_eq!(brief.place, Place::Root(0));
        assert!(brief.exists && reasons(&brief, Op::Write).is_empty());
        let code = resolve(&scope, "proyecto/src/main.rs").unwrap();
        assert_eq!(code.place, Place::Root(1));
        let absolute = resolve(&scope, &code.path.to_string_lossy()).unwrap();
        assert_eq!(absolute.place, Place::Root(1), "a full path inside a root is the same as its alias path");
        let new = resolve(&scope, "outputs/nuevo/informe.md").unwrap();
        assert!(!new.exists && new.place == Place::Root(0) && reasons(&new, Op::Write).is_empty());
    }

    #[test]
    fn traversal_and_malformed_paths_are_refused() {
        let (_t, scope) = setup();
        // "" is no longer refused: it means the department folder (see empty_dot_and_relative_forms_mean_the_department_folder).
        for bad in ["../fuera/secreto.txt", "resources/../../x", "resources/a:stream", "con", "resources/nul.txt", "a/ b", "x\u{0}y", "resources/file.", "C:relative"] {
            assert!(resolve(&scope, bad).is_err(), "{bad:?} must be refused");
        }
        let absolute_dotdot = format!("{}/../fuera", scope.own_folder.display());
        assert!(resolve(&scope, &absolute_dotdot).is_err(), "no .. even in full paths");
    }

    #[test]
    fn outside_paths_and_the_app_data_need_approval() {
        let (_t, scope) = setup();
        let outside = resolve(&scope, &base(&scope).join("fuera").join("secreto.txt").to_string_lossy()).unwrap();
        assert_eq!(outside.place, Place::Outside);
        assert_eq!(reasons(&outside, Op::Read), vec![Reason::Outside]);
        let db = resolve(&scope, &scope.app_dir.join("sheansukeagens.db").to_string_lossy()).unwrap();
        assert!(reasons(&db, Op::Read).contains(&Reason::Protected));
        let other_department = resolve(&scope, &scope.app_dir.join("departments").join("d2").join("x.txt").to_string_lossy()).unwrap();
        assert!(reasons(&other_department, Op::Write).contains(&Reason::Protected));
    }

    #[test]
    fn git_data_needs_approval_in_every_form_and_ordinary_git_files_do_not() {
        let (_t, scope) = setup();
        let home = scope.own_folder.clone();
        for dir in ["proj/.git/hooks", "proj/sub/.GIT", "bare.git/hooks", "linked"] { fs::create_dir_all(home.join(dir)).unwrap(); }
        for file in ["proj/.git/config", "proj/.git/HEAD", "bare.git/HEAD", "linked/.git"] { fs::write(home.join(file), "x").unwrap(); }
        for dir in ["bare.git/objects", "bare.git/refs"] { fs::create_dir_all(home.join(dir)).unwrap(); }
        for given in ["proj/.git/config", "proj/.git/hooks/pre-commit", "proj/.git/hooks/new-hook", "proj/.GIT/config", "proj/sub/.GIT/config", "linked/.git", "bare.git/config", "bare.git/hooks/post-commit", "bare.git/refs/heads/x", "proj/.git"] {
            let target = resolve(&scope, given).unwrap();
            for op in [Op::Read, Op::Write, Op::Edit, Op::Delete] { assert!(reasons(&target, op).contains(&Reason::GitData), "{given} {op:?}"); }
        }
        // A new file in a new `.git` folder, and the same through a path that moves into it.
        assert!(reasons(&resolve(&scope, "fresh/.git/config").unwrap(), Op::Write).contains(&Reason::GitData));
        // Ordinary Git-related files are normal project files.
        fs::create_dir_all(home.join("proj/.github/workflows")).unwrap();
        fs::create_dir_all(home.join("legit.git")).unwrap();
        for given in ["proj/.gitignore", "proj/.gitattributes", "proj/.github/workflows/ci.yml", "proj/src/main.rs", "legit.git/readme.md", "outputs/gitnotes.md", "proj/digit/x.txt"] {
            assert!(!reasons(&resolve(&scope, given).unwrap(), Op::Write).contains(&Reason::GitData), "{given}");
        }
        // Names Windows would alias to `.git`.
        for name in [".git", ".GIT", ".Git.", ".git ", "GIT~1", "git~12"] { assert!(is_git_name(name), "{name}"); }
        for name in [".github", ".gitignore", "git", "git~", "git~a", "digit", "legit.git", "x.git"] { assert!(!is_git_name(name), "{name}"); }
        assert_eq!(Reason::GitData.key(), "gitData");
    }

    #[test]
    fn sensitive_files_need_approval_even_inside_a_root() {
        let (_t, scope) = setup();
        let env = resolve(&scope, "resources/.env").unwrap();
        assert_eq!(env.place, Place::Root(0));
        assert_eq!(reasons(&env, Op::Read), vec![Reason::Sensitive]);
        assert_eq!(reasons(&resolve(&scope, "outputs/.env.local").unwrap(), Op::Write), vec![Reason::Sensitive], "creating one too");
        assert_eq!(reasons(&resolve(&scope, "outputs/server.pem").unwrap(), Op::Write), vec![Reason::Sensitive]);
        assert_eq!(reasons(&resolve(&scope, "proyecto/.ssh/config").unwrap(), Op::Read), vec![Reason::Sensitive]);
        let (listing, _) = list(&resolve(&scope, "resources").unwrap(), 1).unwrap();
        assert!(listing.iter().any(|e| e.path == ".env" && e.sensitive), "listed but marked");
    }

    #[test]
    fn own_skills_are_readable_but_not_writable_without_approval() {
        let (_t, scope) = setup();
        let skill = resolve(&scope, "@skills/demo/SKILL.md").unwrap();
        assert_eq!(skill.place, Place::ReadOnly(0));
        assert!(reasons(&skill, Op::Read).is_empty());
        assert_eq!(reasons(&skill, Op::Write), vec![Reason::ReadOnly]);
        assert_eq!(read(&skill, 0, 100).unwrap().0, "---\nname: demo\n---\nbody");
    }

    #[cfg(unix)]
    #[test]
    fn links_that_lead_outside_count_as_outside() {
        let (_t, scope) = setup();
        let outside = base(&scope).join("fuera");
        std::os::unix::fs::symlink(&outside, scope.own_folder.join("resources").join("atajo")).unwrap();
        let via = resolve(&scope, "resources/atajo/secreto.txt").unwrap();
        assert_eq!(via.place, Place::Outside);
        assert!(via.via_link);
        assert_eq!(reasons(&via, Op::Read), vec![Reason::Outside, Reason::Link]);
        let new_through_link = resolve(&scope, "resources/atajo/nuevo.txt").unwrap();
        assert_eq!(reasons(&new_through_link, Op::Write), vec![Reason::Outside, Reason::Link], "a new file behind a link too");
        let (listing, _) = list(&resolve(&scope, "resources").unwrap(), 2).unwrap();
        assert!(listing.iter().any(|e| e.path == "atajo" && e.kind == "link"), "links are listed, never entered");
    }

    #[test]
    fn roots_cannot_be_deleted_or_moved() {
        let (_t, scope) = setup();
        let root = resolve(&scope, "proyecto").unwrap();
        assert!(root.is_root);
        assert_eq!(refuse(&root, Op::Delete).unwrap_err().code, "rootLocked");
        let dept = resolve(&scope, &scope.own_folder.to_string_lossy()).unwrap();
        assert_eq!(refuse(&dept, Op::Move).unwrap_err().code, "rootLocked");
        let parent_of_root = resolve(&scope, &base(&scope).to_string_lossy()).unwrap();
        assert_eq!(refuse(&parent_of_root, Op::Delete).unwrap_err().code, "rootLocked", "nor a folder that contains one");
        assert!(refuse(&resolve(&scope, "resources").unwrap(), Op::Delete).is_ok());
    }

    #[test]
    fn delete_goes_to_the_trash_and_can_be_restored() {
        let (_t, scope) = setup();
        let target = resolve(&scope, "resources/brief.md").unwrap();
        let done = delete(&scope, &target).unwrap();
        assert!(!target.path.exists(), "gone from its place");
        let id = done.trash_id.unwrap();
        assert!(trash_exists(&scope, &id));
        let folder = resolve(&scope, "proyecto/src").unwrap();
        let folder_done = delete(&scope, &folder).unwrap();
        assert!(!folder.path.exists());
        trash_restore(&scope, &id).unwrap();
        assert_eq!(fs::read_to_string(&target.path).unwrap(), "hola\nmundo\n");
        assert!(!trash_exists(&scope, &id));
        trash_restore(&scope, folder_done.trash_id.as_deref().unwrap()).unwrap();
        assert!(folder.path.join("main.rs").is_file(), "folders come back whole");
        // Restoring where something new now exists is refused, nothing is overwritten.
        let again = delete(&scope, &resolve(&scope, "resources/brief.md").unwrap()).unwrap();
        fs::write(&target.path, "nuevo").unwrap();
        assert_eq!(trash_restore(&scope, again.trash_id.as_deref().unwrap()).unwrap_err().code, "restoreTaken");
        assert_eq!(fs::read_to_string(&target.path).unwrap(), "nuevo");
        assert_eq!(trash_restore(&scope, "../../etc").unwrap_err().code, "trashNotFound");
    }

    #[test]
    fn overwrite_and_edit_keep_the_previous_version() {
        let (_t, scope) = setup();
        let target = resolve(&scope, "resources/brief.md").unwrap();
        assert_eq!(write(&scope, &target, "x", false).unwrap_err().code, "exists", "no silent overwrite");
        let done = write(&scope, &target, "versión 2", true).unwrap();
        assert_eq!(fs::read_to_string(&target.path).unwrap(), "versión 2");
        let previous = done.trash_id.unwrap();
        let target = resolve(&scope, "resources/brief.md").unwrap();
        assert_eq!(edit(&scope, &target, "nada", "x", false).unwrap_err().code, "editNotFound");
        edit(&scope, &target, "2", "3", false).unwrap();
        assert_eq!(fs::read_to_string(&target.path).unwrap(), "versión 3");
        trash_restore(&scope, &previous).unwrap();
        assert_eq!(fs::read_to_string(&target.path).unwrap(), "hola\nmundo\n", "the first version is back");
        let created = write(&scope, &resolve(&scope, "outputs/a/b/c.md").unwrap(), "nuevo", false).unwrap();
        assert!(created.created && created.trash_id.is_none());
        assert!(fs::read_dir(scope.own_folder.join("outputs/a/b")).unwrap().all(|e| !e.unwrap().file_name().to_string_lossy().ends_with(".tmp")), "no temporary files left");
    }

    #[test]
    fn edit_must_be_unambiguous_and_text_only() {
        let (_t, scope) = setup();
        let path = scope.own_folder.join("outputs").join("t.txt");
        fs::write(&path, "a a a").unwrap();
        let target = resolve(&scope, "outputs/t.txt").unwrap();
        assert_eq!(edit(&scope, &target, "a", "b", false).unwrap_err().code, "editAmbiguous");
        edit(&scope, &target, "a", "b", true).unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "b b b");
        fs::write(scope.own_folder.join("outputs").join("bin.dat"), [0u8, 1, 2]).unwrap();
        assert_eq!(edit(&scope, &resolve(&scope, "outputs/bin.dat").unwrap(), "a", "b", false).unwrap_err().code, "binary");
        assert_eq!(read(&resolve(&scope, "outputs/bin.dat").unwrap(), 0, 10).unwrap_err().code, "binary");
    }

    #[test]
    fn move_and_find_and_paged_read() {
        let (_t, scope) = setup();
        let from = resolve(&scope, "resources/brief.md").unwrap();
        let to = resolve(&scope, "proyecto/docs/brief.md").unwrap();
        move_to(&from, &to).unwrap();
        assert!(to.path.is_file() && !from.path.exists());
        let busy = resolve(&scope, "proyecto/src/main.rs").unwrap();
        assert_eq!(move_to(&resolve(&scope, "proyecto/docs/brief.md").unwrap(), &busy).unwrap_err().code, "exists");
        let (found, _) = find(&resolve(&scope, "proyecto").unwrap(), "*.rs", None).unwrap();
        assert_eq!(found.iter().map(|f| f.path.as_str()).collect::<Vec<_>>(), ["src/main.rs"]);
        let (by_text, _) = find(&resolve(&scope, "proyecto").unwrap(), "", Some("MUNDO")).unwrap();
        assert_eq!((by_text[0].path.as_str(), by_text[0].line), ("docs/brief.md", Some(2)));
        let (page, end, total) = read(&resolve(&scope, "proyecto/docs/brief.md").unwrap(), 5, 3).unwrap();
        assert_eq!((page.as_str(), end, total), ("mun", 8, 11));
    }

    #[test]
    fn the_log_records_who_did_what_and_knows_what_can_be_restored() {
        let (_t, scope) = setup();
        let target = resolve(&scope, "resources/brief.md").unwrap();
        let done = delete(&scope, &target).unwrap();
        let entry = |agent: &str, op: Op, trash: Option<String>| LogEntry { id: uuid::Uuid::new_v4().to_string(), time: now_ms(), department_id: "d1".into(), agent_id: agent.into(), agent_name: agent.into(), op, path: target.path.to_string_lossy().into_owned(), to: None, outcome: Outcome::Done, approval: Approval::NotNeeded, reasons: vec![], bytes: None, trash_id: trash, error: None, restorable: false, meta: Default::default() };
        append_log(&scope, &entry("a1", Op::Delete, done.trash_id.clone()));
        append_log(&scope, &entry("a2", Op::Write, None));
        let all = read_log(&scope, None);
        assert_eq!(all.len(), 2);
        assert_eq!(all[0].agent_id, "a2", "newest first");
        assert!(all[1].restorable);
        assert_eq!(read_log(&scope, Some("a1")).len(), 1);
        trash_restore(&scope, done.trash_id.as_deref().unwrap()).unwrap();
        assert!(!read_log(&scope, Some("a1"))[0].restorable, "already restored");
        assert!(!chat_refs::within(&scope.log_file, &scope.own_folder), "the log lives outside every root the agent can write");
        assert!(!chat_refs::within(&scope.trash_dir, &scope.own_folder), "and so does the trash");
    }

    #[test]
    fn empty_dot_and_relative_forms_mean_the_department_folder() {
        let (_t, scope) = setup();
        for given in ["", "  ", ".", "./", ".\\", "././"] {
            let t = resolve(&scope, given).unwrap_or_else(|e| panic!("{given:?}: {}", e.message()));
            assert_eq!(t.path, scope.own_folder, "{given:?}");
            assert!(t.is_dir && t.place == Place::Root(0) && t.is_root);
            assert!(refuse(&t, Op::Delete).is_err(), "the department folder still cannot be deleted");
        }
        let brief = scope.own_folder.join("resources").join("brief.md");
        for given in ["./resources/brief.md", ".\\resources\\brief.md", "resources\\brief.md", "resources//brief.md", "resources/./brief.md", "resources/", "./resources"] {
            let t = resolve(&scope, given).unwrap_or_else(|e| panic!("{given:?}: {}", e.message()));
            assert!(t.path == brief || t.path == scope.own_folder.join("resources"), "{given:?} -> {:?}", t.path);
            assert_eq!(t.place, Place::Root(0));
        }
        let mixed = resolve(&scope, "PROYECTO\\src/main.rs").unwrap();
        assert_eq!(mixed.place, Place::Root(1), "aliases ignore case and separators can be mixed");
    }

    #[test]
    fn parent_parts_and_device_names_are_still_refused_with_a_hint() {
        let (_t, scope) = setup();
        for given in ["..", "../fuera", "resources/../../fuera", "resources\\..\\..", "./..", "nul", "resources/con.txt", "a:b", "x*", "resources/fi?le"] {
            let e = resolve(&scope, given).unwrap_err();
            assert_eq!(e.code, "invalidPath", "{given:?}");
            assert!(e.detail.contains("list_roots"), "the error tells the agent what to do next: {}", e.detail);
        }
        let abs = format!("{}/../fuera", scope.own_folder.display());
        assert_eq!(resolve(&scope, &abs).unwrap_err().code, "invalidPath");
    }

    #[test]
    fn home_is_expanded_only_for_tilde_slash_and_stays_outside() {
        let (_t, scope) = setup();
        let home = base(&scope).join("casa");
        fs::create_dir_all(home.join("docs")).unwrap();
        let p = lexical_with(&scope, "~/docs", Some(home.clone())).unwrap();
        assert_eq!(p, home.join("docs"));
        assert_eq!(lexical_with(&scope, "~", Some(home.clone())).unwrap(), home);
        assert_eq!(lexical_with(&scope, "~\\docs", Some(home.clone())).unwrap(), home.join("docs"));
        assert_eq!(lexical_with(&scope, "~/docs", None).unwrap_err().code, "invalidPath");
        assert_eq!(lexical_with(&scope, "~/../x", Some(home.clone())).unwrap_err().code, "invalidPath");
        assert_eq!(lexical_with(&scope, "~otro", Some(home)).unwrap(), scope.own_folder.join("~otro"), "~name is an ordinary name");
        let t = resolve(&scope, "~").unwrap();
        assert!(reasons(&t, Op::List).contains(&Reason::Outside) || t.place != Place::Outside, "home goes through the approval rules");
    }

    #[cfg(not(windows))]
    #[test]
    fn windows_paths_on_unix_get_a_clear_error_and_backslashes_work() {
        let (_t, scope) = setup();
        let e = resolve(&scope, "C:\\Users\\x").unwrap_err();
        assert!(e.code == "invalidPath" && e.detail.contains("not Windows"), "{}", e.detail);
        let abs = scope.own_folder.join("resources").join("brief.md").to_string_lossy().replace('/', "\\");
        let t = resolve(&scope, &abs).unwrap();
        assert!(t.exists && t.place == Place::Root(0), "a full path with backslashes works on Unix too");
        let case = resolve(&scope, "Resources/brief.md").unwrap();
        let case_sensitive = !scope.own_folder.join("Resources").exists();
        assert_eq!(case.exists, !case_sensitive, "path lookup follows the filesystem's case sensitivity");
    }

    #[test]
    fn reuse_prefix_gives_paths_the_tools_accept() {
        let sep = std::path::MAIN_SEPARATOR;
        assert_eq!(reuse_prefix(""), "");
        assert_eq!(reuse_prefix("."), "");
        assert_eq!(reuse_prefix("./"), "");
        assert_eq!(reuse_prefix("resources"), format!("resources{sep}"));
        assert_eq!(reuse_prefix("./resources/"), format!("resources{sep}"));
        let (_t, scope) = setup();
        let listed = format!("{}brief.md", reuse_prefix("resources/"));
        assert!(resolve(&scope, &listed).unwrap().exists);
    }

    #[test]
    fn missing_paths_say_what_to_do_next() {
        let (_t, scope) = setup();
        let t = resolve(&scope, "resources/nada").unwrap();
        let e = list(&t, 1).unwrap_err();
        assert!(e.code == "notFound" && e.detail.contains("list"), "{}", e.detail);
        let f = resolve(&scope, "resources/brief.md").unwrap();
        assert_eq!(list(&f, 1).unwrap_err().code, "notAFolder");
        assert_eq!(find(&t, "", None).unwrap_err().code, "notFound");
    }
}
