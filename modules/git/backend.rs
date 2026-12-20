//! Git review and managed worktrees: read-only repository status/diffs plus explicit creation of a linked worktree.
//!
//! It runs the user's own `git` with a fixed list of read commands (`rev-parse`, `config --list`, `status`, `diff`) and never
//! through a shell. Review never writes. The only mutation is user-requested `git worktree add -b` into the department's
//! managed worktree folder; it does not stage, commit, fetch, merge or alter the original source checkout. What keeps
//! review read only, and what it does NOT promise, is written down in
//! `docs`-style comments next to each guard below and proved by the tests at the end of this file (marker scripts that must
//! never run, and byte-for-byte snapshots of the repository before and after).
//!
//! Boundaries:
//! - For review, the client names a department folder (`department`, `folder:<id>` or `folder:<id>#<child>`) and a repo-relative
//!   path that Git itself just reported. For creation it sends a repo id, a validated folder name and a validated branch; the
//!   engine derives the destination under the department folder.
//! - A repository may be larger than the folder the user assigned. Only the assigned folders' part is listed (a pathspec limit),
//!   and the card says so.
//! - Credentials and key files are listed (the user should know they changed) but their diff is never read or sent.
//! - Nothing from a diff is logged. Errors carry stable `git.*` codes the UI translates.
use super::chat_refs::{self as refs, Root};
use serde::{Deserialize, Serialize};
#[path = "delivery.rs"] pub(crate) mod delivery;
use std::{
    ffi::OsString,
    fs,
    io::Read,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{Mutex, OnceLock},
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

const STATUS_TIMEOUT: Duration = Duration::from_secs(10);
const DIFF_TIMEOUT: Duration = Duration::from_secs(15);
const QUICK_TIMEOUT: Duration = Duration::from_secs(5);
/// Raw `status` output kept (the rest is dropped and the list is marked incomplete).
const MAX_STATUS_BYTES: usize = 8 * 1024 * 1024;
/// Files listed in one repository view (the counters keep counting past it).
const MAX_ENTRIES: usize = 1000;
const MAX_DIFF_BYTES: usize = 512 * 1024;
const MAX_DIFF_LINES: usize = 5000;
/// An untracked file is shown as "all added" only up to this size (same limit as the explorer preview).
const MAX_UNTRACKED_BYTES: u64 = 256 * 1024;
/// Subfolders of a folder without a repo that are looked at for their own repo (one level, never deeper).
const MAX_CHILDREN: usize = 100;
/// Repositories shown for one department.
const MAX_REPOS: usize = 12;
const MAX_WORKTREES: usize = 100;
const WORKTREE_TIMEOUT: Duration = Duration::from_secs(120);
const MIN_GIT: (u32, u32) = (2, 20);

// ---------------------------------------------------------------------------------------------------------------
// Errors and shapes

/// A reason something cannot be shown. `code` is `git.<code>` for the UI.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub(super) struct Problem {
    pub code: &'static str,
    /// First line of Git's own message (never file contents), cut short.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub detail: String,
    /// Names (not values) of the repository settings that stopped the view.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub keys: Vec<String>,
}
impl Problem {
    pub(super) fn new(code: &'static str) -> Self { Self { code, detail: String::new(), keys: Vec::new() } }
    /// For the entry points: the department (and so its folders) does not exist.
    pub(super) fn department_missing() -> Self { Self::new("departmentNotFound") }
    fn with(code: &'static str, detail: &str) -> Self { Self { code, detail: first_line(detail), keys: Vec::new() } }
}
fn first_line(text: &str) -> String {
    let lines: Vec<&str> = text.lines().map(str::trim).filter(|line| !line.is_empty()).collect();
    let diagnostic = lines.iter().copied().find(|line| {
        let lower = line.to_ascii_lowercase();
        lower.starts_with("fatal:") || lower.starts_with("error:")
    }).or_else(|| lines.first().copied()).unwrap_or("");
    diagnostic.chars().take(200).collect()
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct GitInfo { pub available: bool, pub version: String, #[serde(skip_serializing_if = "Option::is_none")] pub problem: Option<Problem> }

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct SourceInfo {
    /// `department`, `folder:<id>` or `folder:<id>#<child>`.
    pub key: String,
    /// The assigned folder's name (empty for the department's own folder).
    pub label: String,
    /// Where this folder sits inside the repository ("" = it is the repository's top folder).
    pub scope: String,
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Head {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
    pub detached: bool,
    /// Short id of HEAD (detached) or none (no commits yet).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub short_oid: Option<String>,
    /// The branch exists but has no commit yet.
    pub unborn: bool,
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Counts { pub staged: usize, pub unstaged: usize, pub untracked: usize, pub conflicts: usize }

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct RepoCard {
    pub id: String,
    pub name: String,
    /// The repository's top folder (the `\\?\` prefix removed).
    pub root: String,
    pub sources: Vec<SourceInfo>,
    /// Only these folders of the repository are listed (a repository can be bigger than what was assigned).
    pub limited: bool,
    /// "ok", "blocked" (the repository's own settings define commands Sheansuke will not run) or "error".
    pub state: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub problem: Option<Problem>,
    pub head: Head,
    pub local_branches: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub upstream: Option<String>,
    /// Commits ahead of / behind the upstream as of the last fetch (Sheansuke never fetches).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ahead: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub behind: Option<u32>,
    /// "merge", "rebase", "cherryPick", "revert", "bisect": informative only.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub operation: Option<&'static str>,
    /// Linked worktree: the main repository's folder name.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub worktree_of: Option<String>,
    pub counts: Counts,
    /// The list was cut (too many files, or too much output): counters may be incomplete.
    pub truncated: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct FolderNote { pub key: String, pub label: String }

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Overview {
    pub git: GitInfo,
    pub repos: Vec<RepoCard>,
    pub worktrees: Vec<Worktree>,
    /// Assigned folders that are not part of a repository (not an error: the rest of the app works the same).
    pub without_git: Vec<FolderNote>,
    /// Repositories or folders left out because there were too many.
    pub omitted: usize,
    pub generated_at: u64,
}

/// A linked worktree known to Git. Only worktrees under the department's managed `worktrees` folder are exposed in its
/// selector; other linked worktrees remain outside the department's file scope.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Worktree {
    pub id: String,
    pub repo_id: String,
    pub repo_name: String,
    pub name: String,
    pub path: String,
    pub branch: Option<String>,
    pub detached: bool,
    pub locked: bool,
    pub prunable: bool,
}

/// One changed path. `status` is "modified", "added", "deleted", "typeChanged".
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub(super) struct Change {
    pub path: String,
    pub status: &'static str,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub submodule: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub symlink: bool,
    /// Keys, .env files, credentials: listed, never read.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub sensitive: bool,
    /// The name is not valid UTF-8: shown with replacement characters, no diff.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub invalid_name: bool,
    /// An untracked folder (collapsed: its files are not listed).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub dir: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Detail {
    #[serde(flatten)]
    pub card: RepoCard,
    pub staged: Vec<Change>,
    pub unstaged: Vec<Change>,
    pub untracked: Vec<Change>,
    pub conflicts: Vec<Change>,
    pub generated_at: u64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Diff {
    /// "text", "binary", "tooBig", "sensitive", "submodule", "conflict", "folder", "symlink", "invalidName".
    pub kind: &'static str,
    pub text: String,
    pub truncated: bool,
    pub added: usize,
    pub removed: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size: Option<u64>,
    pub generated_at: u64,
}

fn now_ms() -> u64 { SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0) }

// ---------------------------------------------------------------------------------------------------------------
// Running git

/// Where git is and how to start it. Tests add `env` (an isolated HOME) after the scrub.
#[derive(Debug, Clone)]
pub(super) struct Ctx { git: PathBuf, env: Vec<(String, String)> }

static FOUND: OnceLock<Mutex<Option<PathBuf>>> = OnceLock::new();

/// The git executable as an ABSOLUTE path (never looked up by the child process, so a `git.exe` dropped into a project
/// folder is never picked up). Only a hit is remembered: installing Git while the app runs works without a restart.
fn find_git() -> Option<PathBuf> {
    let cache = FOUND.get_or_init(|| Mutex::new(None));
    if let Some(path) = cache.lock().ok().and_then(|g| g.clone()) { if path.is_file() { return Some(path); } }
    let mut dirs: Vec<PathBuf> = std::env::var_os("PATH").map(|p| std::env::split_paths(&p).collect()).unwrap_or_default();
    dirs.retain(|d| d.is_absolute());
    if cfg!(windows) {
        for var in ["ProgramFiles", "ProgramFiles(x86)", "ProgramW6432"] { if let Some(base) = std::env::var_os(var) { dirs.push(PathBuf::from(base).join("Git").join("cmd")); } }
        if let Some(base) = std::env::var_os("LOCALAPPDATA") { dirs.push(PathBuf::from(base).join("Programs").join("Git").join("cmd")); }
    } else {
        for dir in ["/usr/bin", "/usr/local/bin", "/opt/homebrew/bin"] { dirs.push(PathBuf::from(dir)); }
    }
    let found = super::file_explorer::find_in_dirs(&dirs, if cfg!(windows) { &["git.exe"] } else { &["git"] })?;
    if let Ok(mut guard) = cache.lock() { *guard = Some(found.clone()); }
    Some(found)
}

struct Run { stdout: Vec<u8>, cut: bool, stderr: String, exit_code: Option<i32>, ok: bool }

/// Fixed read-only queries advertised in Commands. Never invoke a shell or Git in the agent's cwd.
pub(super) fn automatic_query(command: &str, cwd: &Path, roots: &[Root]) -> Option<tokio::process::Command> {
    let query = match command {
        "git --version" => args(&["--version"]),
        "git status" => args(&["status","--ignore-submodules=all"]),
        "git status --short" => args(&["status","--short","--ignore-submodules=all"]),
        "git diff --stat" => args(&["diff","--stat","--no-ext-diff","--no-textconv","--ignore-submodules=all"]),
        "git diff --name-only" => args(&["diff","--name-only","--no-ext-diff","--no-textconv","--ignore-submodules=all","--"]),
        "git branch --show-current" => args(&["branch","--show-current"]),
        "git rev-parse --show-toplevel" => args(&["rev-parse","--show-toplevel"]),
        "git log -5 --oneline" => args(&["log","-5","--oneline","--no-show-signature","--no-ext-diff","--no-textconv","--"]),
        _ => return None,
    };
    let (ctx, _) = Ctx::system().ok()?;
    if command != "git --version" {
        let found = discover(&ctx,cwd).ok()??;
        let top = refs::real(&found.toplevel).ok()?;
        if !roots.iter().any(|r| refs::within(&top,&r.path) && refs::within(cwd,&r.path))
            || local_config_problem(&ctx,&found).ok()?.is_some() { return None; }
    }
    let mut process = tokio::process::Command::new(ctx.git);
    process.args(base_args()).args(query);
    Some(process)
}

fn null_path() -> &'static str { if cfg!(windows) { "NUL" } else { "/dev/null" } }

/// The options in front of every command. Each one closes a way for a repository's own settings to run something or for a
/// read to write; none of them is the only defence (see `local_config_problem` and the environment below).
fn base_args() -> Vec<OsString> {
    let mut args: Vec<OsString> = ["--no-pager", "--no-optional-locks"].iter().map(OsString::from).collect();
    for setting in [
        "core.fsmonitor=false",
        "core.untrackedCache=false",
        "core.pager=cat",
        "color.ui=never",
        "core.quotePath=false",
        "status.submoduleSummary=false",
        "submodule.recurse=false",
        "diff.noprefix=false",
        "diff.mnemonicPrefix=false",
    ] { args.push("-c".into()); args.push(setting.into()); }
    args.push("-c".into());
    args.push(format!("core.hooksPath={}", null_path()).into());
    args
}

/// The inherited variables that steer Git itself (any `GIT_*`, whatever the case on Windows).
fn git_variables(keys: impl Iterator<Item = OsString>) -> Vec<OsString> { keys.filter(|k| k.to_string_lossy().to_ascii_uppercase().starts_with("GIT_")).collect() }

fn run(ctx: &Ctx, cwd: &Path, args: &[OsString], timeout: Duration, max_out: usize) -> Result<Run, Problem> {
    let mut command = Command::new(&ctx.git);
    // GIT_DIR, GIT_WORK_TREE, GIT_INDEX_FILE, GIT_EXTERNAL_DIFF, GIT_CONFIG_*, GIT_SSH… inherited from the app's own environment
    // must not steer a read of the user's repository.
    for key in git_variables(std::env::vars_os().map(|(k, _)| k)) { command.env_remove(key); }
    for (key, value) in &ctx.env { command.env(key, value); }
    command.env("GIT_OPTIONAL_LOCKS", "0").env("GIT_TERMINAL_PROMPT", "0").env("GIT_LITERAL_PATHSPECS", "1").env("LC_ALL", "C").env("LANG", "C");
    command.args(base_args()).args(args).current_dir(cwd).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    #[cfg(windows)]
    { use std::os::windows::process::CommandExt; command.creation_flags(0x0800_0000); }
    execute_command(command, timeout, max_out)
}

fn execute_command(mut command: Command, timeout: Duration, max_out: usize) -> Result<Run, Problem> {
    let mut child = command.spawn().map_err(|e| if e.kind() == std::io::ErrorKind::NotFound { Problem::new("notInstalled") } else { Problem::with("failed", &e.to_string()) })?;
    let mut out = child.stdout.take().expect("piped stdout");
    let mut err = child.stderr.take().expect("piped stderr");
    use std::sync::{atomic::{AtomicBool, Ordering}, Arc};
    // The readers are never joined: a program started by git can keep a pipe open after git is gone, and waiting for it would
    // turn a timeout into a hang. They fill shared buffers; after git ends we wait a moment for them and take what they have.
    let data = Arc::new(Mutex::new(Vec::<u8>::new()));
    let (cut, out_done) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicBool::new(false)));
    {
        let (data, cut, done) = (data.clone(), cut.clone(), out_done.clone());
        thread::spawn(move || {
            let mut chunk = [0u8; 16 * 1024];
            loop {
                match out.read(&mut chunk) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => {
                        let Ok(mut buffer) = data.lock() else { break };
                        buffer.extend_from_slice(&chunk[..n]);
                        if buffer.len() > max_out { buffer.truncate(max_out); cut.store(true, Ordering::SeqCst); break; }
                    }
                }
            }
            done.store(true, Ordering::SeqCst);
        });
    }
    let messages = Arc::new(Mutex::new(Vec::<u8>::new()));
    let err_done = Arc::new(AtomicBool::new(false));
    {
        let (messages, done) = (messages.clone(), err_done.clone());
        thread::spawn(move || {
            let mut chunk = [0u8; 4096];
            while let Ok(n) = err.read(&mut chunk) {
                if n == 0 { break; }
                if let Ok(mut buffer) = messages.lock() { let room = 8192usize.saturating_sub(buffer.len()); buffer.extend_from_slice(&chunk[..n.min(room)]); }
            }
            done.store(true, Ordering::SeqCst);
        });
    }
    let started = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Some(status),
            Ok(None) => {
                if cut.load(Ordering::SeqCst) { let _ = child.kill(); break child.wait().ok(); }
                if started.elapsed() > timeout { let _ = child.kill(); let _ = child.wait(); return Err(Problem::new("timeout")); }
                thread::sleep(Duration::from_millis(8));
            }
            Err(e) => return Err(Problem::with("failed", &e.to_string())),
        }
    };
    let grace = Instant::now();
    while !(out_done.load(Ordering::SeqCst) && err_done.load(Ordering::SeqCst)) && grace.elapsed() < Duration::from_millis(500) { thread::sleep(Duration::from_millis(2)); }
    let stdout = data.lock().map(|b| b.clone()).unwrap_or_default();
    let stderr = String::from_utf8_lossy(&messages.lock().map(|b| b.clone()).unwrap_or_default()).into_owned();
    let was_cut = cut.load(Ordering::SeqCst);
    let exit_code = status.and_then(|s| s.code());
    Ok(Run { stdout, cut: was_cut, stderr, exit_code, ok: was_cut || exit_code == Some(0) })
}

fn args(list: &[&str]) -> Vec<OsString> { list.iter().map(OsString::from).collect() }

/// Turns a failed command's message into a code. Text is matched in English: the child runs with LC_ALL=C.
fn failure(run: &Run) -> Problem {
    let text = run.stderr.to_lowercase();
    if text.contains("dubious ownership") { Problem::with("unsafeDirectory", &run.stderr) }
    else if text.contains("not a git repository") { Problem::new("notRepo") }
    else { Problem::with("failed", &run.stderr) }
}

impl Ctx {
    /// The installed git, or why it cannot be used.
    pub(super) fn system() -> Result<(Ctx, String), (GitInfo, Problem)> {
        let Some(git) = find_git() else {
            let problem = Problem::new("notInstalled");
            return Err((GitInfo { available: false, version: String::new(), problem: Some(problem.clone()) }, problem));
        };
        Ctx { git, env: Vec::new() }.checked()
    }
    fn checked(self) -> Result<(Ctx, String), (GitInfo, Problem)> {
        let cwd = std::env::temp_dir();
        let reply = run(&self, &cwd, &args(&["--version"]), QUICK_TIMEOUT, 4096);
        let version = reply.as_ref().ok().filter(|r| r.ok).map(|r| String::from_utf8_lossy(&r.stdout).trim().to_owned()).unwrap_or_default();
        let problem = match (&reply, parse_version(&version)) {
            (Err(p), _) => Some(p.clone()),
            (_, None) => Some(Problem::with("failed", &version)),
            (_, Some(v)) if v < MIN_GIT => Some(Problem::with("tooOld", &version)),
            _ => None,
        };
        match problem {
            Some(problem) => Err((GitInfo { available: false, version, problem: Some(problem.clone()) }, problem)),
            None => Ok((self, version)),
        }
    }
}

/// "git version 2.43.0.windows.1" → (2, 43).
fn parse_version(text: &str) -> Option<(u32, u32)> {
    let numbers = text.split_whitespace().find(|w| w.chars().next().is_some_and(|c| c.is_ascii_digit()))?;
    let mut parts = numbers.split('.');
    Some((parts.next()?.parse().ok()?, parts.next()?.parse().ok()?))
}

// ---------------------------------------------------------------------------------------------------------------
// Finding the repository

#[derive(Debug, Clone)]
struct Found { toplevel: PathBuf, git_dir: PathBuf, common_dir: PathBuf }

fn path_from(text: &str, base: &Path) -> PathBuf {
    let path = PathBuf::from(text.trim());
    let joined = if path.is_absolute() { path } else { base.join(path) };
    refs::real(&joined).unwrap_or(joined)
}

/// The repository a folder belongs to (git looks upward, like in a terminal). `Ok(None)`: not in a repository.
fn discover(ctx: &Ctx, folder: &Path) -> Result<Option<Found>, Problem> {
    let bare = run(ctx, folder, &args(&["rev-parse", "--is-bare-repository"]), QUICK_TIMEOUT, 1024)?;
    if !bare.ok { return match failure(&bare) { p if p.code == "notRepo" => Ok(None), p => Err(p) }; }
    if String::from_utf8_lossy(&bare.stdout).trim() == "true" { return Err(Problem::new("bare")); }
    let info = run(ctx, folder, &args(&["rev-parse", "--show-toplevel", "--absolute-git-dir", "--git-common-dir"]), QUICK_TIMEOUT, 16 * 1024)?;
    if !info.ok { return match failure(&info) { p if p.code == "notRepo" => Ok(None), p => Err(p) }; }
    let text = String::from_utf8_lossy(&info.stdout).into_owned();
    let mut lines = text.lines();
    let (Some(top), Some(git_dir), Some(common)) = (lines.next(), lines.next(), lines.next()) else { return Err(Problem::new("failed")) };
    Ok(Some(Found { toplevel: path_from(top, folder), git_dir: path_from(git_dir, folder), common_dir: path_from(common, folder) }))
}

#[derive(Debug, Clone)]
struct Source { key: String, label: String, path: PathBuf }

/// A folder that holds repositories but is not inside one: its direct subfolders that have their own `.git` (a folder or a
/// `gitdir:` file). One level only, no links, bounded.
fn child_candidates(root: &Source) -> Vec<Source> {
    let Ok(read) = fs::read_dir(&root.path) else { return Vec::new() };
    let mut names: Vec<String> = Vec::new();
    for entry in read.flatten().take(MAX_CHILDREN * 4) {
        let Ok(kind) = entry.file_type() else { continue };
        if !kind.is_dir() { continue; }
        let name = entry.file_name().to_string_lossy().into_owned();
        if refs::ignored_dir(&name) || refs::sensitive_dir(&name) || name.contains('#') { continue; }
        if entry.path().join(".git").symlink_metadata().is_ok() { names.push(name); }
    }
    names.sort_by_key(|n| n.to_lowercase());
    names.into_iter().take(MAX_CHILDREN).map(|name| Source { key: format!("{}#{}", root.key, name), label: if root.label.is_empty() { name.clone() } else { format!("{}/{}", root.label, name) }, path: root.path.join(name) }).collect()
}

struct Group { id: String, found: Found, sources: Vec<(Source, String)>, worktree: Option<WorktreeRecord>, parent_id: Option<String>, parent_name: Option<String> }
enum Probe { Repo(Found), NotRepo, Broken(Problem) }

fn par_map<T: Send, R: Send>(items: Vec<T>, f: impl Fn(T) -> R + Sync) -> Vec<R> {
    let mut out = Vec::new();
    let mut iter = items.into_iter();
    loop {
        let batch: Vec<T> = iter.by_ref().take(4).collect();
        if batch.is_empty() { break; }
        thread::scope(|scope| {
            let f = &f;
            let handles: Vec<_> = batch.into_iter().map(|item| scope.spawn(move || f(item))).collect();
            for handle in handles { out.push(handle.join().expect("git worker")); }
        });
    }
    out
}

fn key_of(path: &Path) -> String { let text = path.to_string_lossy().replace('\\', "/"); if cfg!(windows) { text.to_lowercase() } else { text } }

#[derive(Debug, Clone, Default)]
struct WorktreeRecord { path: PathBuf, branch: Option<String>, detached: bool, locked: bool, prunable: bool }

fn worktree_records(ctx: &Ctx, repo: &Path) -> Result<Vec<WorktreeRecord>, Problem> {
    let out = run(ctx, repo, &args(&["worktree", "list", "--porcelain", "-z"]), QUICK_TIMEOUT, 1024 * 1024)?;
    if !out.ok { return Err(failure(&out)); }
    let mut records = Vec::new();
    let mut row = WorktreeRecord::default();
    let mut has_path = false;
    for field in String::from_utf8_lossy(&out.stdout).split('\0') {
        if field.is_empty() {
            if has_path { records.push(row); row = WorktreeRecord::default(); has_path = false; }
        } else if let Some(path) = field.strip_prefix("worktree ") {
            row.path = PathBuf::from(path); has_path = true;
        } else if let Some(branch) = field.strip_prefix("branch refs/heads/") { row.branch = Some(branch.to_owned()); }
        else if field == "detached" { row.detached = true; }
        else if field == "locked" || field.starts_with("locked ") { row.locked = true; }
        else if field == "prunable" || field.starts_with("prunable ") { row.prunable = true; }
    }
    if has_path { records.push(row); }
    Ok(records)
}

fn worktree_id(path: &Path, department: &Path) -> Option<String> {
    let prefix = format!("{}/", key_of(department).trim_end_matches('/'));
    let relative = key_of(path).strip_prefix(&prefix)?.to_owned();
    Some(format!("worktree:{relative}"))
}

fn safe_component(value: &str, fallback: &str) -> String {
    let mut out = String::new();
    for c in value.chars() {
        if c.is_ascii_alphanumeric() { out.push(c.to_ascii_lowercase()); }
        else if !out.is_empty() && !out.ends_with('-') { out.push('-'); }
        if out.len() >= 24 { break; }
    }
    let out = out.trim_matches('-').to_owned();
    if out.is_empty() { fallback.to_owned() } else { out }
}

fn valid_worktree_name(value: &str) -> bool {
    !value.is_empty() && value.len() <= 64 && value == value.trim()
        && !value.ends_with('.') && !value.ends_with(' ') && value != "." && value != ".."
        && value.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
        && !["con", "prn", "aux", "nul", "com1", "com2", "com3", "com4", "com5", "com6", "com7", "com8", "com9", "lpt1", "lpt2", "lpt3", "lpt4", "lpt5", "lpt6", "lpt7", "lpt8", "lpt9"].contains(&value.to_ascii_lowercase().as_str())
}

struct Discovery { groups: Vec<Group>, worktrees: Vec<Group>, broken: Vec<(Source, Problem)>, plain: Vec<Source>, omitted: usize }

/// Every repository the department's folders belong to, grouped (two folders of one repository are one entry).
fn discover_all(ctx: &Ctx, roots: &[Root]) -> Discovery {
    let sources: Vec<Source> = roots.iter().map(|r| Source { key: r.origin.clone(), label: r.alias.clone(), path: r.path.clone() }).collect();
    let probes = par_map(sources.clone(), |s| { let probe = match discover(ctx, &s.path) { Ok(Some(f)) => Probe::Repo(f), Ok(None) => Probe::NotRepo, Err(p) => Probe::Broken(p) }; (s, probe) });
    let mut all: Vec<(Source, Probe)> = Vec::new();
    let mut plain = Vec::new();
    let mut children: Vec<Source> = Vec::new();
    for (source, probe) in probes {
        match probe { Probe::NotRepo => { let found = child_candidates(&source); if found.is_empty() { plain.push(source); } else { children.extend(found); } } other => all.push((source, other)) }
    }
    let mut omitted = 0;
    if children.len() > MAX_REPOS { omitted += children.len() - MAX_REPOS; children.truncate(MAX_REPOS); }
    all.extend(par_map(children, |s| { let probe = match discover(ctx, &s.path) { Ok(Some(f)) => Probe::Repo(f), Ok(None) => Probe::NotRepo, Err(p) => Probe::Broken(p) }; (s, probe) }));
    let mut groups: Vec<Group> = Vec::new();
    let mut worktrees: Vec<Group> = Vec::new();
    let mut broken = Vec::new();
    for (source, probe) in all {
        match probe {
            Probe::NotRepo => plain.push(source),
            Probe::Broken(p) => broken.push((source, p)),
            Probe::Repo(found) => {
                let real = refs::real(&source.path).unwrap_or_else(|_| source.path.clone());
                let scope = match real.strip_prefix(&found.toplevel) {
                    Ok(rest) => rest.components().map(|c| c.as_os_str().to_string_lossy().into_owned()).collect::<Vec<_>>().join("/"),
                    Err(_) if refs::within(&real, &found.toplevel) => String::new(),
                    Err(_) => { broken.push((source, Problem::new("outside"))); continue; }
                };
                let top = key_of(&found.toplevel);
                match groups.iter_mut().find(|g| key_of(&g.found.toplevel) == top) {
                    Some(group) => group.sources.push((source, scope)),
                    None => groups.push(Group { id: source.key.clone(), found, sources: vec![(source, scope)], worktree: None, parent_id: None, parent_name: None }),
                }
            }
        }
    }
    // Worktrees created by Sheansuke live below the department folder, not inside the user's source project. Discover
    // them from Git's own linked-worktree registry and expose them in that project's selector.
    if let Some(department) = roots.iter().find(|r| r.alias.is_empty()).and_then(|r| refs::real(&r.path).ok()) {
        let managed = department.join("worktrees");
        if let Ok(managed_real) = refs::real(&managed) {
            if refs::within(&managed_real, &department) {
                let mut sources: Vec<(String, PathBuf, PathBuf, String)> = Vec::new();
                for g in &groups {
                    if sources.iter().any(|(_, _, common, _)| key_of(common) == key_of(&g.found.common_dir)) { continue; }
                    sources.push((g.id.clone(), g.found.toplevel.clone(), g.found.common_dir.clone(), g.sources.first().map(|(s, _)| s.label.clone()).unwrap_or_default()));
                }
                let mut candidates = Vec::new();
                for (parent_id, repo, common, label) in sources {
                    let Ok(records) = worktree_records(ctx, &repo) else { continue };
                    for record in records {
                        let path = refs::real(&record.path).unwrap_or_else(|_| record.path.clone());
                        if !refs::within(&path, &managed_real) || key_of(&path) == key_of(&repo) { continue; }
                        let Some(id) = worktree_id(&path, &department) else { continue };
                        if groups.iter().any(|g| key_of(&g.found.toplevel) == key_of(&path)) || worktrees.iter().any(|g| key_of(&g.found.toplevel) == key_of(&path)) || candidates.iter().any(|(p, _, _, _, _, _): &(PathBuf, PathBuf, String, String, WorktreeRecord, String)| key_of(p) == key_of(&path)) { continue; }
                        candidates.push((path, common.clone(), label.clone(), id, record, parent_id.clone()));
                    }
                }
                if worktrees.len() + candidates.len() > MAX_WORKTREES { omitted += worktrees.len() + candidates.len() - MAX_WORKTREES; candidates.truncate(MAX_WORKTREES.saturating_sub(worktrees.len())); }
                for (path, common, label, id, record, parent_id) in candidates {
                    match discover(ctx, &path) {
                        Ok(Some(found)) if key_of(&found.common_dir) == key_of(&common) => {
                            let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "worktree".into());
                            let source = Source { key: id.clone(), label: if label.is_empty() { name } else { format!("{label} · {name}") }, path };
                            let parent_name = common.parent().map(name_of).unwrap_or_else(|| name_of(&common));
                            worktrees.push(Group { id, found, sources: vec![(source, String::new())], worktree: Some(record), parent_id: Some(parent_id), parent_name: Some(parent_name) });
                        }
                        _ => {}
                    }
                }
            }
        }
    }
    if groups.len() > MAX_REPOS { omitted += groups.len() - MAX_REPOS; groups.truncate(MAX_REPOS); }
    Discovery { groups, worktrees, broken, plain, omitted }
}

impl Group {
    /// Pathspecs that limit a command to the assigned folders; empty = the whole repository was assigned.
    fn scopes(&self) -> Vec<String> {
        if self.sources.iter().any(|(_, scope)| scope.is_empty()) { return Vec::new(); }
        let mut scopes: Vec<String> = self.sources.iter().map(|(_, s)| s.clone()).collect();
        scopes.sort();
        scopes.dedup();
        scopes
    }
}

// ---------------------------------------------------------------------------------------------------------------
// The repository's own settings

/// Settings a repository can carry that make Git start a program while it only reads, and that no command-line option can
/// switch off by name (a filter has a name chosen by the repository). Settings that an option does switch off are NOT here: the
/// options in `base_args` and the flags of `diff` handle them (`core.fsmonitor`, `core.hooksPath`, `core.pager`, external diff
/// drivers, textconv). A repository that defines any of these is not read at all: the card says which settings.
/// Settings in the user's own global/system configuration are the user's (for example the filter git-lfs installs) and are
/// allowed; only the repository's own file counts here.
fn dangerous_local_keys(list: &str) -> Vec<String> {
    let mut found = Vec::new();
    for entry in list.split('\0').filter(|e| !e.is_empty()) {
        let (key, value) = entry.split_once('\n').unwrap_or((entry, ""));
        let key = key.to_lowercase();
        let value = value.trim().to_lowercase();
        let bad = key.starts_with("include.") || key.starts_with("includeif.")
            || key == "core.worktree"
            || (key.starts_with("filter.") && (key.ends_with(".clean") || key.ends_with(".smudge") || key.ends_with(".process")))
            // `true` is Git's built-in file system monitor (not started by a read: fsmonitor is forced off); anything else is a hook program.
            || (key == "core.fsmonitor" && !matches!(value.as_str(), "" | "true" | "false" | "0" | "1" | "yes" | "no" | "on" | "off"));
        if bad && !found.contains(&key) { found.push(key); }
    }
    found
}

/// Reads the repository's own settings (a read; includes are not expanded, they are themselves a reason to stop).
fn local_config_problem(ctx: &Ctx, found: &Found) -> Result<Option<Problem>, Problem> {
    let local = run(ctx, &found.toplevel, &args(&["config", "--local", "--list", "-z", "--no-includes"]), QUICK_TIMEOUT, 512 * 1024)?;
    if !local.ok { return Err(failure(&local)); }
    let mut text = String::from_utf8_lossy(&local.stdout).into_owned();
    if text.to_lowercase().contains("extensions.worktreeconfig\ntrue") {
        let path = found.git_dir.join("config.worktree");
        if path.is_file() {
            let file = run(ctx, &found.toplevel, &[OsString::from("config"), "--file".into(), path.into_os_string(), "--list".into(), "-z".into(), "--no-includes".into()], QUICK_TIMEOUT, 512 * 1024)?;
            if file.ok { text.push('\0'); text.push_str(&String::from_utf8_lossy(&file.stdout)); }
        }
    }
    let keys = dangerous_local_keys(&text);
    Ok((!keys.is_empty()).then(|| Problem { code: "localConfig", detail: String::new(), keys }))
}

/// "merge", "rebase"… from the files Git keeps while an operation is in progress (informative only).
fn operation(git_dir: &Path) -> Option<&'static str> {
    let has = |name: &str| git_dir.join(name).symlink_metadata().is_ok();
    if has("rebase-merge") || has("rebase-apply") { Some("rebase") }
    else if has("MERGE_HEAD") { Some("merge") }
    else if has("CHERRY_PICK_HEAD") { Some("cherryPick") }
    else if has("REVERT_HEAD") { Some("revert") }
    else if has("BISECT_LOG") { Some("bisect") }
    else { None }
}

// ---------------------------------------------------------------------------------------------------------------
// Status

fn sensitive_path(path: &str, dir: bool) -> bool {
    let parts: Vec<&str> = path.split('/').filter(|p| !p.is_empty()).collect();
    let last = parts.len().saturating_sub(1);
    parts.iter().enumerate().any(|(i, p)| refs::sensitive_dir(p) || (i == last && !dir && refs::sensitive_name(p)))
}

fn word(code: char) -> Option<&'static str> {
    match code { 'M' => Some("modified"), 'A' => Some("added"), 'D' => Some("deleted"), 'T' => Some("typeChanged"), 'R' | 'C' => Some("modified"), _ => None }
}

#[derive(Default)]
struct Parsed {
    head: Head, upstream: Option<String>, ahead: Option<u32>, behind: Option<u32>,
    staged: Vec<Change>, unstaged: Vec<Change>, untracked: Vec<Change>, conflicts: Vec<Change>, counts: Counts, truncated: bool,
}

fn change(path: &[u8], status: &'static str, submodule: bool, symlink: bool, dir: bool) -> Change {
    let (text, invalid) = match std::str::from_utf8(path) { Ok(t) => (t.to_owned(), false), Err(_) => (String::from_utf8_lossy(path).into_owned(), true) };
    let text = text.trim_end_matches('/').to_owned();
    Change { sensitive: sensitive_path(&text, dir), path: text, status, submodule, symlink, invalid_name: invalid, dir }
}

/// `status --porcelain=v2 -z --branch` (paths are relative to the repository's top folder).
fn parse_status(raw: &[u8], cut: bool) -> Parsed {
    let mut out = Parsed { truncated: cut, ..Parsed::default() };
    let mut oid = String::new();
    let tokens: Vec<&[u8]> = raw.split(|b| *b == 0).filter(|t| !t.is_empty()).collect();
    let mut index = 0;
    let stored = |out: &Parsed| out.staged.len() + out.unstaged.len() + out.untracked.len() + out.conflicts.len();
    while index < tokens.len() {
        let token = tokens[index];
        index += 1;
        let text = String::from_utf8_lossy(token);
        if let Some(header) = text.strip_prefix("# ") {
            if let Some(v) = header.strip_prefix("branch.oid ") { oid = v.to_owned(); }
            else if let Some(v) = header.strip_prefix("branch.head ") { if v == "(detached)" { out.head.detached = true; } else { out.head.branch = Some(v.to_owned()); } }
            else if let Some(v) = header.strip_prefix("branch.upstream ") { out.upstream = Some(v.to_owned()); }
            else if let Some(v) = header.strip_prefix("branch.ab ") {
                let mut parts = v.split_whitespace();
                out.ahead = parts.next().and_then(|a| a.trim_start_matches('+').parse().ok());
                out.behind = parts.next().and_then(|b| b.trim_start_matches('-').parse().ok());
            }
            continue;
        }
        let kind = token.first().copied().unwrap_or(b' ');
        match kind {
            b'1' | b'2' | b'u' => {
                // "1 XY sub mH mI mW hH hI path", "2 … score path\0orig", "u XY sub m1 m2 m3 mW h1 h2 h3 path".
                let fields = match kind { b'1' => 9, b'2' => 10, _ => 11 };
                let mut start = 0;
                let mut seen = 0;
                for (i, b) in token.iter().enumerate() { if *b == b' ' { seen += 1; if seen == fields - 1 { start = i + 1; break; } } }
                if seen < fields - 1 { continue; }
                let path = &token[start..];
                let head: Vec<&str> = text.splitn(fields, ' ').take(fields - 1).collect();
                let xy: Vec<char> = head.get(1).map(|s| s.chars().collect()).unwrap_or_default();
                let sub = head.get(2).copied().unwrap_or("N...");
                let modes: Vec<&str> = head[3..head.len().min(if kind == b'u' { 7 } else { 6 })].to_vec();
                let submodule = sub.starts_with('S') || modes.iter().any(|m| *m == "160000");
                let symlink = modes.iter().any(|m| *m == "120000");
                if kind == b'2' { index += 1; }
                if kind == b'u' {
                    out.counts.conflicts += 1;
                    if stored(&out) < MAX_ENTRIES { out.conflicts.push(change(path, "conflict", submodule, symlink, false)); } else { out.truncated = true; }
                    continue;
                }
                if xy.len() != 2 { continue; }
                if let Some(w) = word(xy[0]) { out.counts.staged += 1; if stored(&out) < MAX_ENTRIES { out.staged.push(change(path, w, submodule, symlink, false)); } else { out.truncated = true; } }
                if let Some(w) = word(xy[1]) { out.counts.unstaged += 1; if stored(&out) < MAX_ENTRIES { out.unstaged.push(change(path, w, submodule, symlink, false)); } else { out.truncated = true; } }
            }
            b'?' => {
                let path = &token[2.min(token.len())..];
                let dir = path.ends_with(b"/");
                out.counts.untracked += 1;
                if stored(&out) < MAX_ENTRIES { out.untracked.push(change(path, "added", false, false, dir)); } else { out.truncated = true; }
            }
            _ => {}
        }
    }
    out.head.unborn = oid == "(initial)";
    if !out.head.unborn && out.head.detached && oid.len() >= 7 { out.head.short_oid = Some(oid[..7].to_owned()); }
    for list in [&mut out.staged, &mut out.unstaged, &mut out.untracked, &mut out.conflicts] { list.sort_by_key(|c| c.path.to_lowercase()); }
    out
}

fn name_of(path: &Path) -> String { path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| path.to_string_lossy().into_owned()) }
fn show(path: &Path) -> String { path.to_string_lossy().into_owned() }

fn source_infos(group: &Group) -> Vec<SourceInfo> { group.sources.iter().map(|(s, scope)| SourceInfo { key: s.key.clone(), label: s.label.clone(), scope: scope.clone() }).collect() }

fn empty_card(group: &Group, state: &'static str, problem: Option<Problem>) -> RepoCard {
    let worktree_of = (key_of(&group.found.git_dir) != key_of(&group.found.common_dir)).then(|| group.found.common_dir.parent().map(name_of).unwrap_or_default());
    RepoCard {
        id: group.id.clone(), name: name_of(&group.found.toplevel), root: show(&group.found.toplevel), sources: source_infos(group), limited: !group.scopes().is_empty(),
        state, problem, head: Head::default(), local_branches:Vec::new(), upstream: None, ahead: None, behind: None, operation: operation(&group.found.git_dir), worktree_of, counts: Counts::default(), truncated: false,
    }
}

/// The repository's card plus its files. A blocked or failing repository is a card with its reason, not an error.
fn inspect(ctx: &Ctx, group: &Group) -> Detail {
    let done = |card: RepoCard| Detail { card, staged: Vec::new(), unstaged: Vec::new(), untracked: Vec::new(), conflicts: Vec::new(), generated_at: now_ms() };
    match local_config_problem(ctx, &group.found) {
        Err(problem) => return done(empty_card(group, "error", Some(problem))),
        Ok(Some(problem)) => return done(empty_card(group, "blocked", Some(problem))),
        Ok(None) => {}
    }
    let mut command = args(&["status", "--porcelain=v2", "-z", "--branch", "--no-renames", "--untracked-files=normal", "--ignore-submodules=dirty", "--"]);
    command.extend(group.scopes().iter().map(OsString::from));
    let reply = match run(ctx, &group.found.toplevel, &command, STATUS_TIMEOUT, MAX_STATUS_BYTES) { Ok(r) => r, Err(p) => return done(empty_card(group, "error", Some(p))) };
    if !reply.ok { return done(empty_card(group, "error", Some(failure(&reply)))); }
    let parsed = parse_status(&reply.stdout, reply.cut);
    let mut card = empty_card(group, "ok", None);
    card.head = parsed.head; card.upstream = parsed.upstream; card.ahead = parsed.ahead; card.behind = parsed.behind; card.counts = parsed.counts; card.truncated = parsed.truncated;
    Detail { card, staged: parsed.staged, unstaged: parsed.unstaged, untracked: parsed.untracked, conflicts: parsed.conflicts, generated_at: now_ms() }
}

fn broken_card(source: &Source, problem: Problem) -> RepoCard {
    RepoCard {
        id: source.key.clone(), name: name_of(&source.path), root: show(&source.path), sources: vec![SourceInfo { key: source.key.clone(), label: source.label.clone(), scope: String::new() }], limited: false,
        state: "error", problem: Some(problem), head: Head::default(), local_branches:Vec::new(), upstream: None, ahead: None, behind: None, operation: None, worktree_of: None, counts: Counts::default(), truncated: false,
    }
}

/// Local branch names used only as a base-branch choice when creating a fresh worktree branch.
fn local_branches(ctx:&Ctx,repo:&Path)->Vec<String>{
    let reply=run(ctx,repo,&args(&["branch","--list","--format=%(refname:short)"]),QUICK_TIMEOUT,64*1024);
    let Ok(reply)=reply else{return Vec::new()};
    if !reply.ok||reply.cut{return Vec::new()}
    String::from_utf8_lossy(&reply.stdout).lines().map(str::trim).filter(|name|!name.is_empty()).take(200).map(str::to_owned).collect()
}

// ---------------------------------------------------------------------------------------------------------------
// Entry points

pub(super) fn overview(roots: &[Root]) -> Overview {
    match Ctx::system() { Ok((ctx, version)) => overview_with(&ctx, roots, version), Err((info, _)) => Overview { git: info, repos: Vec::new(), worktrees: Vec::new(), without_git: Vec::new(), omitted: 0, generated_at: now_ms() } }
}

/// Resolve a stored selection without building repository status cards (file tools call this during agent turns).
pub(super) fn managed_worktree_path(roots:&[Root],id:&str)->Result<Option<PathBuf>,Problem>{
    let (ctx,_)=Ctx::system().map_err(|(_,problem)|problem)?;
    managed_worktree_path_with(&ctx,roots,id)
}
fn managed_worktree_path_with(ctx:&Ctx,roots:&[Root],id:&str)->Result<Option<PathBuf>,Problem>{
    let found=discover_all(ctx,roots);
    Ok(found.worktrees.into_iter().find(|group|group.id==id).and_then(|group|{
        let record=group.worktree?;
        (!record.locked&&!record.prunable).then_some(group.found.toplevel)
    }))
}

/// Creates a new branch and linked worktree under the department's managed folder. The repository itself is never given
/// a destination path: it is derived from the department root and a validated leaf name.
pub(super) fn create_worktree(roots: &[Root], department: &Path, repo_id: &str, name: &str, branch: &str, base_branch:&str) -> Result<Worktree, Problem> {
    let (ctx,_) = Ctx::system().map_err(|(_, p)| p)?;
    create_worktree_with(&ctx,roots,department,repo_id,name,branch,base_branch)
}
fn create_worktree_with(ctx:&Ctx,roots: &[Root], department: &Path, repo_id: &str, name: &str, branch: &str, base_branch:&str) -> Result<Worktree, Problem> {
    if !valid_worktree_name(name) { return Err(Problem::new("invalidWorktreeName")); }
    if branch.is_empty() || branch.len() > 240 || branch.starts_with('-') || branch.contains('\0') { return Err(Problem::new("invalidBranch")); }
    if base_branch.is_empty()||base_branch.len()>240||base_branch.starts_with('-')||base_branch.contains('\0'){return Err(Problem::new("invalidBaseBranch"))}
    let group = match find_group(ctx, roots, repo_id)? { Ok(g) => g, Err((_, p)) => return Err(p) };
    let review = inspect(ctx, &group);
    if review.card.state != "ok" { return Err(review.card.problem.unwrap_or_else(|| Problem::new("failed"))); }
    let branch_check = run(ctx, &group.found.toplevel, &args(&["check-ref-format", "--branch", branch]), QUICK_TIMEOUT, 4096)?;
    if !branch_check.ok { return Err(Problem::new("invalidBranch")); }
    let base_check=run(ctx,&group.found.toplevel,&args(&["check-ref-format","--branch",base_branch]),QUICK_TIMEOUT,4096)?;
    if !base_check.ok{return Err(Problem::new("invalidBaseBranch"))}
    let branches = run(ctx, &group.found.toplevel, &args(&["branch", "--list", "--format=%(refname:short)", branch]), QUICK_TIMEOUT, 128 * 1024)?;
    if !branches.ok { return Err(failure(&branches)); }
    if String::from_utf8_lossy(&branches.stdout).lines().any(|line| line.trim() == branch){return Err(Problem::new("branchExists"))}
    let base_branches=run(ctx,&group.found.toplevel,&args(&["branch","--list","--format=%(refname:short)",base_branch]),QUICK_TIMEOUT,64*1024)?;
    if !base_branches.ok||!String::from_utf8_lossy(&base_branches.stdout).lines().any(|line|line.trim()==base_branch){return Err(Problem::new("baseBranchNotFound"))}

    let department = refs::real(department).map_err(|_| Problem::new("departmentNotFound"))?;
    let project_name = group.parent_name.clone().unwrap_or_else(||name_of(&group.found.toplevel));
    let source_key = group.parent_id.as_deref().or_else(|| group.sources.first().map(|(s, _)| s.key.as_str())).unwrap_or("source");
    let project = format!("{}-{}", safe_component(&project_name, "project"), safe_component(source_key, "source"));
    let managed = department.join("worktrees");
    ensure_managed_directory(&department, &managed)?;
    let project_dir = managed.join(project);
    ensure_managed_directory(&department, &project_dir)?;
    let target = project_dir.join(name);
    if target.exists() || fs::symlink_metadata(&target).is_ok() { return Err(Problem::new("worktreePathExists")); }

    let target_text = target.to_string_lossy().into_owned();
    // This command runs with an empty global config (below), so a `safe.directory` the user set globally would not apply.
    // Trust exactly this repository for this one command (command-line config is a protected scope for safe.directory).
    let mut command = safe_directory_args(&group.found);
    command.extend(args(&["worktree", "add", "-b", branch]));
    command.push(target_text.clone().into());
    command.push(base_branch.into());
    // Checkout honors .gitattributes. Do not let repository-controlled attributes activate filters from the user's global
    // Git config during this write operation; local filter config was already rejected by local_config_problem().
    let config_path = std::env::temp_dir().join(format!("sheansuke-worktree-{}.config", uuid::Uuid::new_v4()));
    fs::OpenOptions::new().write(true).create_new(true).open(&config_path).map_err(|_| Problem::new("worktreeCreateFailed"))?;
    let mut controlled = ctx.clone();
    controlled.env.push(("GIT_CONFIG_GLOBAL".into(), config_path.to_string_lossy().into_owned()));
    controlled.env.push(("GIT_CONFIG_NOSYSTEM".into(), "1".into()));
    let result = run(&controlled, &group.found.toplevel, &command, WORKTREE_TIMEOUT, 16 * 1024);
    let _ = fs::remove_file(&config_path);
    let result = result?;
    if !result.ok {
        let mut detail = format!("Git exited with code {:?}: {}", result.exit_code, result.stderr);
        let stdout = String::from_utf8_lossy(&result.stdout);
        if !stdout.trim().is_empty() { if !detail.is_empty() { detail.push('\n'); } detail.push_str(stdout.trim()); }
        if result.stderr.to_lowercase().contains("dubious ownership") { return Err(Problem::with("unsafeDirectory", &detail)); }
        return Err(Problem::with("worktreeFailed", &detail));
    }
    let path = refs::real(&target).unwrap_or(target);
    let department = refs::real(department.as_path()).unwrap_or(department);
    let id = worktree_id(&path, &department).unwrap_or_else(|| format!("worktree:{}", path.to_string_lossy()));
    let repo_id = group.parent_id.clone().unwrap_or_else(|| group.id.clone());
    let repo_name = group.parent_name.clone().unwrap_or_else(|| group.found.common_dir.parent().map(name_of).unwrap_or_else(|| name_of(&group.found.toplevel)));
    Ok(Worktree { id, repo_id, repo_name, name:name_of(&path), path: show(&path), branch: Some(branch.to_owned()), detached: false, locked: false, prunable: false })
}

/// The folders agents may use while `id` is the active project: every assigned folder of that project (a Git repository can be
/// reached through several assigned folders) or the plain folder. `id` is a repository card id or a Git-free folder key from the
/// overview. The department's own folder is never a project. Without Git installed only the folder keys are known.
pub(super) fn project_paths(roots: &[Root], id: &str) -> Result<Option<Vec<PathBuf>>, Problem> {
    if id.is_empty() || id == "department" { return Ok(None); }
    Ok(match Ctx::system() { Ok((ctx, _)) => project_paths_with(&ctx, roots, id), Err(_) => project_paths_plain(roots, id) })
}
#[cfg_attr(not(test), allow(dead_code))]
fn project_paths_with(ctx: &Ctx, roots: &[Root], id: &str) -> Option<Vec<PathBuf>> {
    if id.is_empty() || id == "department" { return None; }
    let found = discover_all(ctx, roots);
    if let Some(group) = found.groups.iter().find(|g| g.id == id) { return Some(group.sources.iter().map(|(s, _)| s.path.clone()).collect()); }
    if let Some((source, _)) = found.broken.iter().find(|(s, _)| s.key == id) { return Some(vec![source.path.clone()]); }
    found.plain.iter().find(|s| s.key == id).map(|s| vec![s.path.clone()])
}
fn project_paths_plain(roots: &[Root], id: &str) -> Option<Vec<PathBuf>> {
    if id.is_empty() || id == "department" { return None; }
    if let Some(root) = roots.iter().find(|r| r.origin == id) { return Some(vec![root.path.clone()]); }
    let (origin, child) = id.split_once('#')?;
    let root = roots.iter().find(|r| r.origin == origin)?;
    (!child.is_empty() && !child.contains(['/', '\\']) && child != "..").then(|| root.path.join(child)).filter(|p| p.is_dir()).map(|p| vec![p])
}

/// Removes one worktree that Sheansuke manages (below the department's `worktrees` folder). Git itself refuses when the worktree has
/// uncommitted or untracked work (no `--force`), so that work is never destroyed here. The branch is kept.
pub(super) fn remove_worktree(roots: &[Root], id: &str) -> Result<(), Problem> {
    let (ctx, _) = Ctx::system().map_err(|(_, p)| p)?;
    remove_worktree_with(&ctx, roots, id)
}
fn remove_worktree_with(ctx: &Ctx, roots: &[Root], id: &str) -> Result<(), Problem> {
    let found = discover_all(ctx, roots);
    let group = found.worktrees.iter().find(|g| g.id == id).ok_or_else(|| Problem::new("worktreeNotFound"))?;
    if group.worktree.as_ref().is_some_and(|w| w.locked) { return Err(Problem::new("worktreeLocked")); }
    let parent = found.groups.iter().find(|g| Some(&g.id) == group.parent_id.as_ref()).ok_or_else(|| Problem::new("worktreeNotFound"))?;
    let mut command = safe_directory_args(&parent.found);
    command.extend(args(&["worktree", "remove"]));
    command.push(group.found.toplevel.clone().into_os_string());
    let result = run(ctx, &parent.found.toplevel, &command, WORKTREE_TIMEOUT, 16 * 1024)?;
    if !result.ok {
        let mut detail = format!("Git exited with code {:?}: {}", result.exit_code, result.stderr);
        let stdout = String::from_utf8_lossy(&result.stdout);
        if !stdout.trim().is_empty() { detail.push('\n'); detail.push_str(stdout.trim()); }
        return Err(Problem::with("worktreeRemoveFailed", &detail));
    }
    Ok(())
}

/// `-c safe.directory=<path>` for exactly the repository being written to (its work tree and the work tree that owns the
/// common dir), never a wildcard. The paths come from Git's own discovery of a folder the user added to the department.
fn safe_directory_args(found: &Found) -> Vec<OsString> {
    let mut paths: Vec<String> = vec![git_config_path(&found.toplevel)];
    if let Some(parent) = found.common_dir.parent() { let owner = git_config_path(parent); if !paths.contains(&owner) { paths.push(owner); } }
    let mut args = Vec::new();
    for path in paths { args.push(OsString::from("-c")); args.push(OsString::from(format!("safe.directory={path}"))); }
    args
}
/// Git compares `safe.directory` values textually: forward slashes, and no `\\?\` verbatim prefix on Windows.
fn git_config_path(path: &Path) -> String {
    let text = path.to_string_lossy().into_owned();
    let text = text.strip_prefix(r"\\?\").unwrap_or(&text).replace('\\', "/");
    text.trim_end_matches('/').to_owned()
}

fn ensure_managed_directory(department: &Path, path: &Path) -> Result<(), Problem> {
    if !refs::within(path, department) { return Err(Problem::new("outside")); }
    let relative = path.strip_prefix(department).map_err(|_| Problem::new("outside"))?;
    let mut current = department.to_path_buf();
    for component in relative.components() {
        current.push(component);
        match fs::symlink_metadata(&current) {
            Ok(meta) if meta.file_type().is_symlink() || !meta.is_dir() => return Err(Problem::new("worktreePathUnsafe")),
            Ok(_) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => fs::create_dir(&current).map_err(|_| Problem::new("worktreeCreateFailed"))?,
            Err(_) => return Err(Problem::new("worktreeCreateFailed")),
        }
        let real = refs::real(&current).map_err(|_| Problem::new("worktreePathUnsafe"))?;
        if !refs::within(&real, department) { return Err(Problem::new("outside")); }
    }
    Ok(())
}

fn overview_with(ctx: &Ctx, roots: &[Root], version: String) -> Overview {
    let found = discover_all(ctx, roots);
    let mut repos: Vec<RepoCard> = par_map(found.groups.iter().collect(), |g|{
        let mut card=inspect(ctx,g).card;
        if card.state=="ok"{card.local_branches=local_branches(ctx,Path::new(&card.root));}
        card
    });
    repos.extend(found.broken.into_iter().map(|(s, p)| broken_card(&s, p)));
    let worktrees = found.worktrees.iter().filter_map(|g| {
        let record = g.worktree.as_ref()?;
        Some(Worktree { id:g.id.clone(), repo_id:g.parent_id.clone()?, repo_name:g.parent_name.clone().unwrap_or_default(), name:name_of(&g.found.toplevel), path:show(&g.found.toplevel), branch:record.branch.clone(), detached:record.detached, locked:record.locked, prunable:record.prunable })
    }).collect();
    Overview {
        git: GitInfo { available: true, version, problem: None }, repos, worktrees,
        without_git: found.plain.iter().map(|s| FolderNote { key: s.key.clone(), label: s.label.clone() }).collect(), omitted: found.omitted, generated_at: now_ms(),
    }
}

pub(super) fn detail(roots: &[Root], id: &str) -> Result<Detail, Problem> {
    let (ctx, _) = Ctx::system().map_err(|(_, p)| p)?;
    detail_with(&ctx, roots, id)
}

fn find_group(ctx: &Ctx, roots: &[Root], id: &str) -> Result<Result<Group, (Source, Problem)>, Problem> {
    let found = discover_all(ctx, roots);
    if let Some(group) = found.groups.into_iter().find(|g| g.id == id).or_else(|| found.worktrees.into_iter().find(|g| g.id == id)) { return Ok(Ok(group)); }
    if let Some(pair) = found.broken.into_iter().find(|(s, _)| s.key == id) { return Ok(Err(pair)); }
    Err(Problem::new("repoNotFound"))
}

/// The selected checkout at task start. This is a snapshot of HEAD, not proof of file ownership.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct TaskLocation {
    pub repo_name: String,
    pub repo_root: String,
    pub worktree_name: Option<String>,
    pub worktree_path: String,
    pub branch: Option<String>,
    pub base_commit: Option<String>,
    pub detached: bool,
}

/// Resolve only IDs already validated against the department's assigned roots.
pub(super) fn task_location(roots: &[Root], project: &str, worktree: Option<&str>) -> Result<TaskLocation, Problem> {
    let (ctx, _) = Ctx::system().map_err(|(_, p)| p)?;
    task_location_with(&ctx, roots, project, worktree)
}

/// Reject nested repositories and stale checkout selections.
pub(super) fn command_project(roots:&[Root], project:&str, tree:Option<&str>, cwd:&Path) -> Option<TaskLocation> {
    let (ctx,_) = Ctx::system().ok()?;
    let location = task_location_with(&ctx,roots,project,tree).ok()?;
    let actual = discover(&ctx,cwd).ok()??;
    (show(&actual.toplevel)==location.worktree_path).then_some(location)
}

fn task_location_with(ctx: &Ctx, roots: &[Root], project: &str, worktree: Option<&str>) -> Result<TaskLocation, Problem> {
    let found = discover_all(ctx, roots);
    let repo = found.groups.iter().find(|g| g.id == project).ok_or_else(|| Problem::new("repoNotFound"))?;
    let group = match worktree {
        Some(id) => found.worktrees.iter().find(|g| g.id == id && g.parent_id.as_deref() == Some(project)
            && g.worktree.as_ref().is_some_and(|w| !w.locked && !w.prunable))
            .ok_or_else(|| Problem::new("worktreeContextInvalid"))?,
        None => repo,
    };
    if let Some(problem) = local_config_problem(ctx, &group.found)? { return Err(problem); }
    let branch = run(ctx, &group.found.toplevel, &args(&["symbolic-ref", "--quiet", "--short", "HEAD"]), QUICK_TIMEOUT, 4096)?;
    let commit = run(ctx, &group.found.toplevel, &args(&["rev-parse", "--verify", "--quiet", "HEAD"]), QUICK_TIMEOUT, 4096)?;
    let value = |r: Run| if r.ok && !r.cut { Some(String::from_utf8_lossy(&r.stdout).trim().to_owned()).filter(|s| !s.is_empty()) } else { None };
    let branch = value(branch);
    let base_commit = value(commit);
    if branch.is_none() && base_commit.is_none() { return Err(Problem::new("failed")); }
    Ok(TaskLocation {
        repo_name: name_of(&repo.found.toplevel), repo_root: show(&repo.found.toplevel),
        worktree_name: worktree.map(|_| name_of(&group.found.toplevel)),
        worktree_path: show(&group.found.toplevel),
        detached: branch.is_none(), branch, base_commit,
    })
}

fn detail_with(ctx: &Ctx, roots: &[Root], id: &str) -> Result<Detail, Problem> {
    match find_group(ctx, roots, id)? {
        Ok(group) => Ok(inspect(ctx, &group)),
        Err((source, problem)) => Ok(Detail { card: broken_card(&source, problem), staged: Vec::new(), unstaged: Vec::new(), untracked: Vec::new(), conflicts: Vec::new(), generated_at: now_ms() }),
    }
}

pub(super) fn diff(roots: &[Root], id: &str, side: &str, path: &str) -> Result<Diff, Problem> {
    let (ctx, _) = Ctx::system().map_err(|(_, p)| p)?;
    diff_with(&ctx, roots, id, side, path)
}

fn too_long(path: &str) -> bool { path.is_empty() || path.chars().count() > 1000 || path.contains('\0') }

fn diff_with(ctx: &Ctx, roots: &[Root], id: &str, side: &str, path: &str) -> Result<Diff, Problem> {
    if too_long(path) { return Err(Problem::new("notChanged")); }
    let group = match find_group(ctx, roots, id)? { Ok(g) => g, Err((_, p)) => return Err(p) };
    // The path must be one Git just reported for this repository (inside the assigned folders): never a path the client made up.
    let view = inspect(ctx, &group);
    if view.card.state != "ok" { return Err(view.card.problem.unwrap_or_else(|| Problem::new("failed"))); }
    let list = match side { "staged" => &view.staged, "unstaged" => &view.unstaged, "untracked" => &view.untracked, "conflict" => &view.conflicts, _ => return Err(Problem::new("notChanged")) };
    let Some(entry) = list.iter().find(|c| c.path == path) else { return Err(Problem::new("notChanged")) };
    let made = |kind: &'static str| Diff { kind, text: String::new(), truncated: false, added: 0, removed: 0, size: None, generated_at: now_ms() };
    if entry.sensitive { return Ok(made("sensitive")); }
    if entry.invalid_name { return Ok(made("invalidName")); }
    if side == "conflict" { return Ok(made("conflict")); }
    if entry.submodule { return Ok(made("submodule")); }
    if entry.dir { return Ok(made("folder")); }
    if side == "untracked" { return Ok(untracked_diff(&group.found.toplevel, path)); }
    let mut command = args(&["diff"]);
    if side == "staged" { command.push("--cached".into()); }
    command.extend(args(&["--no-color", "--no-ext-diff", "--no-textconv", "--no-renames", "--ignore-submodules=all", "--unified=3", "--src-prefix=a/", "--dst-prefix=b/", "--"]));
    command.push(path.into());
    let reply = run(ctx, &group.found.toplevel, &command, DIFF_TIMEOUT, MAX_DIFF_BYTES)?;
    if !reply.ok { return Err(failure(&reply)); }
    Ok(shape_diff(&reply.stdout, reply.cut, now_ms()))
}

/// Turns Git's unified diff into the reply: binary marker, line limit, counters.
fn shape_diff(stdout: &[u8], cut: bool, at: u64) -> Diff {
    let mut text = String::from_utf8_lossy(stdout).into_owned();
    if text.lines().any(|l| l.starts_with("Binary files ") || l.starts_with("GIT binary patch")) { return Diff { kind: "binary", text: String::new(), truncated: false, added: 0, removed: 0, size: None, generated_at: at }; }
    let mut truncated = cut;
    if cut { if let Some(i) = text.rfind('\n') { text.truncate(i + 1); } }
    if text.lines().count() > MAX_DIFF_LINES { text = text.lines().take(MAX_DIFF_LINES).collect::<Vec<_>>().join("\n"); text.push('\n'); truncated = true; }
    let (mut added, mut removed, mut in_hunk) = (0, 0, false);
    for line in text.lines() {
        if line.starts_with("@@") { in_hunk = true; continue; }
        if !in_hunk { continue; }
        if line.starts_with('+') { added += 1; } else if line.starts_with('-') { removed += 1; }
    }
    Diff { kind: "text", text, truncated, added, removed, size: None, generated_at: at }
}

/// Git has no diff for a file it does not track: shown as "all added", with the explorer's limits (text up to 256 KB). The file
/// is read from the repository's folder; a link is never followed.
fn untracked_diff(top: &Path, path: &str) -> Diff {
    let made = |kind: &'static str, size: Option<u64>| Diff { kind, text: String::new(), truncated: false, added: 0, removed: 0, size, generated_at: now_ms() };
    let full = path.split('/').fold(top.to_path_buf(), |p, part| p.join(part));
    let Ok(meta) = fs::symlink_metadata(&full) else { return made("folder", None) };
    if meta.file_type().is_symlink() { return made("symlink", None); }
    if !meta.is_file() { return made("folder", None); }
    // Every folder above the file must also be a real folder inside the repository (no link leads out of it).
    match refs::real(&full) { Ok(real) if refs::within(&real, top) => {} _ => return made("symlink", None) }
    if meta.len() > MAX_UNTRACKED_BYTES { return made("tooBig", Some(meta.len())); }
    let Ok(file) = fs::File::open(&full) else { return made("binary", Some(meta.len())) };
    let mut bytes = Vec::new();
    if file.take(MAX_UNTRACKED_BYTES + 1).read_to_end(&mut bytes).is_err() { return made("binary", Some(meta.len())); }
    let Ok(text) = String::from_utf8(bytes) else { return made("binary", Some(meta.len())) };
    if text.contains('\0') { return made("binary", Some(meta.len())); }
    let lines: Vec<&str> = text.split_inclusive('\n').collect();
    let mut out = format!("--- /dev/null\n+++ b/{path}\n@@ -0,0 +1,{} @@\n", lines.len());
    let mut truncated = false;
    for (i, line) in lines.iter().enumerate() {
        if i >= MAX_DIFF_LINES { truncated = true; break; }
        out.push('+');
        out.push_str(line.trim_end_matches('\n'));
        out.push('\n');
        if !line.ends_with('\n') { out.push_str("\\ No newline at end of file\n"); }
    }
    Diff { kind: "text", added: lines.len().min(MAX_DIFF_LINES), removed: 0, text: out, truncated, size: Some(meta.len()), generated_at: now_ms() }
}

// ---------------------------------------------------------------------------------------------------------------
// Tests: real git on isolated temporary repositories. No agent, provider or network is involved.
#[cfg(test)]
#[path = "tests.rs"]
mod tests;
