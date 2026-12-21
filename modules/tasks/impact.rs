//! Change impact of a task (Tasks, read only): the DIRECT file dependencies of the files the task recorded.
//!
//! Two kinds of evidence, never mixed:
//! - `dependencies` (observed): a changed file contains an import of another file, with the line where the text was found.
//! - `dependents` (possible impact): a file the task did NOT change imports a changed file. The text is observed, but whether the
//!   change really affects it is unknown, so the UI calls it only a possible impact.
//!
//! Support is deliberately narrow: relative `import`/`export … from`/`import()`/`require()` specifiers in JS/TS files, resolved by
//! file name and extension only. No aliases, packages, tsconfig paths, other languages or transitive graph: what is not supported is
//! reported (`unsupported`, `unresolved`, `scan.complete`), never guessed. Reads never leave the department's roots, skip links,
//! sensitive and heavy folders, and are bounded by size, count, depth and time.
use super::chat_refs::{self, Root};
use super::file_access;
use serde::Serialize;
use std::{
    collections::{HashSet, VecDeque},
    fs,
    path::{Component, Path, PathBuf},
    time::{Duration, Instant},
};

/// Recorded files analysed per task; the rest are only counted.
pub const MAX_FILES: usize = 40;
/// Largest file read. Bigger files are reported as `tooBig`, never cut.
pub const MAX_FILE_BYTES: u64 = 512 * 1024;
/// Imports kept per changed file.
pub const MAX_DEPENDENCIES: usize = 50;
/// Possible-impact files kept.
pub const MAX_DEPENDENTS: usize = 100;
const MAX_IMPORTS_SCANNED: usize = 500;
const MAX_LINE_CHARS: usize = 2000;
const TEXT_CHARS: usize = 160;
pub const WALK_DEPTH: usize = 8;
pub const WALK_VISITED: usize = 20_000;
pub const WALK_READS: usize = 4_000;
const WALK_TIME: Duration = Duration::from_secs(3);
/// Extensions whose imports are read.
const SUPPORTED: [&str; 8] = ["ts", "tsx", "js", "jsx", "mjs", "cjs", "mts", "cts"];
/// Tried after the written name, in order.
const RESOLVE_EXTENSIONS: [&str; 9] = ["ts", "tsx", "js", "jsx", "mjs", "cjs", "mts", "cts", "json"];

/// One entry of the file log of the task's flow.
#[derive(Debug, Clone)]
pub struct Recorded {
    pub path: String,
    pub to: Option<String>,
    pub kind: String,
    pub undone: bool,
    /// Size and hash of the file as the agent left it, when the file log kept them.
    pub after: Option<(u64, u64)>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Dependency {
    pub specifier: String,
    /// `resolved`, `notFound` (no file with that name) or `blocked` (outside the department's folders or sensitive: not shown).
    pub resolution: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target: Option<String>,
    pub line: usize,
    pub text: String,
    /// The target is also a file this task recorded.
    pub also_changed: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FileImpact {
    pub path: String,
    /// `analyzed`, `unsupported` (language not read), `missing` (deleted or moved away), `outside`, `sensitive`, `link`, `tooBig`,
    /// `binary` or `unreadable`. Only `analyzed` has a complete `dependencies` list.
    pub state: &'static str,
    pub dependencies: Vec<Dependency>,
    pub dependencies_truncated: bool,
    /// What the task's log says it did to the file: `created`, `edited`, `deleted` or `moved`.
    pub change: &'static str,
    /// `current` (still as the agent left it), `changedAfter` (someone changed it after the task's last write: evidence of that moment
    /// may be outdated) or `unknown` (no fingerprint was recorded, or the file cannot be read).
    pub freshness: &'static str,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Dependent {
    pub path: String,
    pub specifier: String,
    pub line: usize,
    pub text: String,
    /// The changed file it imports.
    pub imports: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Scan {
    /// False when a limit stopped the search for dependents: absence of a dependent is then NOT evidence.
    pub complete: bool,
    /// `time`, `visited`, `reads`, `results`, `depth` or `unreadable` (a file that could not be searched).
    pub reason: Option<&'static str>,
    pub scanned: usize,
    /// Supported files that were too big or unreadable and so were not searched.
    pub skipped: usize,
    pub roots: usize,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Impact {
    pub files: Vec<FileImpact>,
    /// Recorded files beyond `MAX_FILES` that were not analysed.
    pub omitted_files: usize,
    pub dependents: Vec<Dependent>,
    pub scan: Scan,
    /// What the analysis can read, so the screen never has to guess.
    pub supported: Vec<&'static str>,
}

fn norm(path: &Path) -> String {
    let text = path.to_string_lossy().replace('\\', "/");
    if cfg!(windows) { text.to_lowercase() } else { text }
}
fn shown(path: &Path) -> String { path.to_string_lossy().into_owned() }
fn short(line: &str) -> String {
    let line = line.trim();
    if line.chars().count() <= TEXT_CHARS { line.to_owned() } else { format!("{}…", line.chars().take(TEXT_CHARS).collect::<String>()) }
}
fn supported(path: &Path) -> bool {
    path.extension().and_then(|e| e.to_str()).is_some_and(|e| SUPPORTED.iter().any(|s| s.eq_ignore_ascii_case(e)))
}
/// The most specific root that holds the path.
fn root_of(roots: &[Root], path: &Path) -> Option<usize> {
    roots.iter().enumerate().filter(|(_, r)| chat_refs::within(path, &r.path)).max_by_key(|(_, r)| r.path.as_os_str().len()).map(|(i, _)| i)
}
fn sensitive(root: &Path, path: &Path) -> bool {
    let Ok(relative) = path.strip_prefix(root) else { return true };
    let parts: Vec<String> = relative.components().filter_map(|c| match c { Component::Normal(p) => Some(p.to_string_lossy().into_owned()), _ => None }).collect();
    let last = parts.len().saturating_sub(1);
    parts.iter().enumerate().any(|(i, p)| chat_refs::sensitive_dir(p) || (i == last && chat_refs::sensitive_name(p)))
}

// ---------------------------------------------------------------------------------------------------------------
// Reading imports

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Import { pub line: usize, pub specifier: String, pub text: String }

fn boundary(before: &str) -> bool { !before.chars().next_back().is_some_and(|c| c.is_alphanumeric() || matches!(c, '_' | '$' | '.')) }
fn ends_word(text: &str, word: &str) -> bool { text.strip_suffix(word).is_some_and(boundary) }
/// The text before a string literal says it is a module specifier: `from "x"`, `import "x"`, `import("x")`, `require("x")`.
fn import_context(before: &str) -> bool {
    let before = before.trim_end();
    if ends_word(before, "from") || ends_word(before, "import") { return true; }
    before.strip_suffix('(').map(str::trim_end).is_some_and(|b| ends_word(b, "import") || ends_word(b, "require"))
}
fn relative(spec: &str) -> bool { spec == "." || spec == ".." || spec.starts_with("./") || spec.starts_with("../") }

fn specifiers(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut at = 0;
    while at < line.len() {
        let Some(offset) = line[at..].find(['\'', '"', '`']) else { break };
        let start = at + offset;
        let quote = line[start..].chars().next().unwrap_or('"');
        let body = start + quote.len_utf8();
        let Some(end) = line[body..].find(quote).map(|e| body + e) else { break };
        let literal = &line[body..end];
        if relative(literal) && literal.len() <= 300 && !literal.contains('\n') && import_context(&line[..start]) { out.push(literal.to_owned()); }
        at = end + quote.len_utf8();
    }
    out
}

/// Relative module specifiers of a JS/TS source, one per occurrence with its 1-based line. Comment-only lines are skipped; strings and
/// multi-line comment bodies are not parsed, so this is text evidence, not a syntax analysis.
pub fn imports(content: &str) -> Vec<Import> {
    let mut out = Vec::new();
    let mut in_block = false;
    for (index, raw) in content.lines().enumerate() {
        if out.len() >= MAX_IMPORTS_SCANNED { break; }
        let mut line = raw.trim();
        if in_block {
            match line.find("*/") { Some(p) => { in_block = false; line = line[p + 2..].trim(); } None => continue }
        }
        if line.starts_with("//") { continue; }
        if line.starts_with("/*") {
            match line.find("*/") { Some(p) => line = line[p + 2..].trim(), None => { in_block = true; continue; } }
        }
        if line.is_empty() || line.len() > MAX_LINE_CHARS { continue; }
        for specifier in specifiers(line) { out.push(Import { line: index + 1, specifier, text: short(raw) }); }
    }
    out
}

enum Resolved { Found(PathBuf), Blocked, Missing }

fn lexical(path: &Path) -> Option<PathBuf> {
    let mut out = PathBuf::new();
    for part in path.components() {
        match part {
            Component::ParentDir => { if !out.pop() { return None; } }
            Component::CurDir => {}
            other => out.push(other.as_os_str()),
        }
    }
    Some(out)
}
fn regular_file(path: &Path) -> bool { fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_file()) }

/// Finds the file a relative specifier names by file name and extension only (as written, `.js` for `.ts`, appended extensions,
/// folder `index`). The result must be a real file inside a root and not sensitive.
fn resolve(roots: &[Root], from_dir: &Path, specifier: &str) -> Resolved {
    let clean = specifier.split(['?', '#']).next().unwrap_or(specifier);
    let Some(joined) = lexical(&from_dir.join(clean)) else { return Resolved::Blocked };
    let mut candidates = vec![joined.clone()];
    if let Some(ext) = joined.extension().and_then(|e| e.to_str()) {
        let swaps: &[&str] = match ext { "js" => &["ts", "tsx"], "jsx" => &["tsx"], "mjs" => &["mts"], "cjs" => &["cts"], _ => &[] };
        candidates.extend(swaps.iter().map(|e| joined.with_extension(e)));
    }
    let with = |base: &Path, ext: &str| { let mut name = base.as_os_str().to_owned(); name.push("."); name.push(ext); PathBuf::from(name) };
    candidates.extend(RESOLVE_EXTENSIONS.iter().map(|e| with(&joined, *e)));
    let index = joined.join("index");
    candidates.extend(RESOLVE_EXTENSIONS.iter().map(|e| with(&index, *e)));
    for candidate in candidates {
        if !regular_file(&candidate) { continue; }
        let Ok(real) = chat_refs::real(&candidate) else { continue };
        return match root_of(roots, &real) {
            Some(i) if !sensitive(&roots[i].path, &real) => Resolved::Found(real),
            _ => Resolved::Blocked,
        };
    }
    Resolved::Missing
}

// ---------------------------------------------------------------------------------------------------------------
// Analysis

struct Prepared { real: PathBuf, root: usize }

fn blank(path: String, state: &'static str) -> FileImpact { FileImpact { path, state, dependencies: Vec::new(), dependencies_truncated: false, change: "edited", freshness: "unknown" } }

/// Where a recorded file stands now, before anything is read.
fn inspect(roots: &[Root], raw: &str) -> (FileImpact, Option<Prepared>) {
    let path = Path::new(raw);
    if !path.is_absolute() { return (blank(raw.to_owned(), "outside"), None); }
    let Ok(meta) = fs::symlink_metadata(path) else { return (blank(raw.to_owned(), "missing"), None) };
    if meta.file_type().is_symlink() { return (blank(raw.to_owned(), "link"), None); }
    if !meta.is_file() { return (blank(raw.to_owned(), "unsupported"), None); }
    let Ok(real) = chat_refs::real(path) else { return (blank(raw.to_owned(), "unreadable"), None) };
    let Some(root) = root_of(roots, &real) else { return (blank(raw.to_owned(), "outside"), None) };
    if sensitive(&roots[root].path, &real) { return (blank(raw.to_owned(), "sensitive"), None); }
    let display = shown(&real);
    let state = if supported(&real) { "analyzed" } else { "unsupported" };
    (blank(display, state), Some(Prepared { real, root }))
}

/// A file the task changed, with what its log says: the kind of change and the fingerprint of its last write.
struct Target { path: String, change: &'static str, after: Option<(u64, u64)> }

fn change_kind(kind: &str) -> &'static str { match kind { "created" => "created", "deleted" => "deleted", "moved" => "moved", _ => "edited" } }

/// The files to analyse: what the task changed and still exists in the log (a move counts at its destination). A file created and then
/// edited stays `created`; the fingerprint is the one of the newest entry.
fn targets(recorded: &[Recorded]) -> Vec<Target> {
    let mut out: Vec<Target> = Vec::new();
    for entry in recorded {
        if entry.undone || entry.kind == "folder" { continue; }
        let path = if entry.kind == "moved" { entry.to.as_deref().unwrap_or(&entry.path) } else { entry.path.as_str() };
        let kind = change_kind(&entry.kind);
        match out.iter_mut().find(|t| norm(Path::new(&t.path)) == norm(Path::new(path))) {
            Some(t) => { if t.change != "created" || kind == "deleted" { t.change = kind; } t.after = entry.after; }
            None => out.push(Target { path: path.to_owned(), change: kind, after: entry.after }),
        }
    }
    out
}

/// Accept only recorded files or importers shown by the task inspector. Re-check the live roots on every action.
pub(super) fn file_action(roots: &[Root], recorded: &[Recorded], raw: &str, operation: &str) -> std::io::Result<serde_json::Value> {
    use std::io::{Error, Read};
    use serde_json::json;
    let denied = || Error::other("task.fileUnavailable");
    let path = inspect(roots, raw).1.ok_or_else(denied)?.real;
    let matches = |s: &str| Path::new(s) == path || s == raw;
    if !targets(recorded).iter().any(|t| matches(&t.path)) &&
        (operation == "preview" || !analyze(roots, recorded).dependents.iter().any(|d| matches(&d.path))) {
        return Err(denied());
    }
    match operation {
        "preview" => {
            const LIMIT: usize = 128 * 1024;
            let mut bytes = Vec::new();
            fs::File::open(path)?.take(LIMIT as u64 + 1).read_to_end(&mut bytes)?;
            let truncated = bytes.len() > LIMIT;
            bytes.truncate(LIMIT);
            if bytes.contains(&0) { return Ok(json!({"binary":true})); }
            let text = match std::str::from_utf8(&bytes) {
                Ok(text) => text,
                Err(e) if truncated && e.error_len().is_none() => std::str::from_utf8(&bytes[..e.valid_up_to()]).unwrap_or_default(),
                Err(_) => return Ok(json!({"binary":true})),
            };
            return Ok(json!({"text":text,"truncated":truncated}));
        }
        "reveal" => super::chat_storage::reveal_in_explorer(&path, true)?,
        "code" | "cursor" => {
            use std::process::Command;
            #[cfg(windows)]
            let mut editor = {
                let name = if operation == "code" { "Microsoft VS Code/Code.exe" } else { "Cursor/Cursor.exe" };
                let exe = [("LOCALAPPDATA","Programs"), ("ProgramFiles","")].iter()
                    .filter_map(|(key,sub)| std::env::var_os(key).map(|p| PathBuf::from(p).join(sub).join(name)))
                    .find(|p| p.is_absolute() && p.is_file()).ok_or_else(denied)?;
                Command::new(exe)
            };
            #[cfg(target_os="macos")]
            let mut editor = {
                let mut cmd = Command::new("/usr/bin/open");
                cmd.args(["-a", if operation == "code" { "Visual Studio Code" } else { "Cursor" }]);
                cmd
            };
            #[cfg(not(any(windows,target_os="macos")))]
            let mut editor = Command::new(operation);
            let mut child = editor.arg(path).spawn()?;
            std::thread::spawn(move || { let _ = child.wait(); });
        }
        _ => return Err(denied()),
    }
    Ok(json!({"opened":true}))
}

fn could_target(specifier: &str, stems: &HashSet<String>) -> bool {
    if stems.contains("index") { return true; }
    let clean = specifier.split(['?', '#']).next().unwrap_or(specifier);
    let last = clean.rsplit('/').next().unwrap_or(clean);
    if last == "." || last == ".." { return true; }
    let stem = last.rsplit_once('.').map_or(last, |(s, _)| s);
    stems.contains(&last.to_lowercase()) || stems.contains(&stem.to_lowercase())
}

fn stem_of(path: &Path) -> String { path.file_stem().map(|s| s.to_string_lossy().to_lowercase()).unwrap_or_default() }

pub fn analyze(roots: &[Root], recorded: &[Recorded]) -> Impact {
    let all = targets(recorded);
    let omitted_files = all.len().saturating_sub(MAX_FILES);
    let mut files: Vec<FileImpact> = Vec::new();
    let mut prepared: Vec<Option<Prepared>> = Vec::new();
    for target in all.iter().take(MAX_FILES) {
        let (mut file, prep) = inspect(roots, &target.path);
        file.change = target.change;
        file.freshness = match (&prep, target.after) {
            (Some(p), Some((size, hash))) if target.change != "deleted" => if file_access::file_matches(&p.real, size, hash) { "current" } else { "changedAfter" },
            _ => "unknown",
        };
        files.push(file);
        prepared.push(prep);
    }
    let changed: HashSet<String> = prepared.iter().flatten().map(|p| norm(&p.real)).collect();
    let mut stems: HashSet<String> = prepared.iter().flatten().map(|p| stem_of(&p.real)).collect();
    // A changed file may also be named by its full file name (`./data.json`).
    stems.extend(prepared.iter().flatten().filter_map(|p| p.real.file_name().map(|n| n.to_string_lossy().to_lowercase())));

    for (file, prep) in files.iter_mut().zip(&prepared) {
        let Some(prep) = prep else { continue };
        if file.state != "analyzed" { continue; }
        let content = match file_access::read_text_file(&prep.real, MAX_FILE_BYTES) {
            Ok(text) => text,
            Err(e) => { file.state = match e.code { "tooBig" => "tooBig", "binary" => "binary", _ => "unreadable" }; continue; }
        };
        let from_dir = prep.real.parent().unwrap_or(&prep.real);
        let found = imports(&content);
        file.dependencies_truncated = found.len() > MAX_DEPENDENCIES || text_limited(&content);
        for import in found.into_iter().take(MAX_DEPENDENCIES) {
            let (resolution, target) = match resolve(roots, from_dir, &import.specifier) {
                Resolved::Found(real) => ("resolved", Some(real)),
                Resolved::Blocked => ("blocked", None),
                Resolved::Missing => ("notFound", None),
            };
            let also_changed = target.as_ref().is_some_and(|t| changed.contains(&norm(t)));
            file.dependencies.push(Dependency { specifier: import.specifier, resolution, target: target.map(|t| shown(&t)), line: import.line, text: import.text, also_changed });
        }
    }

    let walk_roots: Vec<usize> = { let mut v: Vec<usize> = prepared.iter().flatten().map(|p| p.root).collect(); v.sort_unstable(); v.dedup(); v };
    let mut scan = Scan { complete: true, reason: None, scanned: 0, skipped: 0, roots: walk_roots.len() };
    let mut dependents = Vec::new();
    if !changed.is_empty() { find_dependents(roots, &walk_roots, &changed, &stems, &mut dependents, &mut scan); }
    Impact { files, omitted_files, dependents, scan, supported: SUPPORTED.to_vec() }
}

fn stop(scan: &mut Scan, reason: &'static str) { if scan.complete { scan.complete = false; scan.reason = Some(reason); } }

fn text_limited(content: &str) -> bool {
    content.lines().any(|line| line.trim().len() > MAX_LINE_CHARS)
        || imports(content).len() >= MAX_IMPORTS_SCANNED
}

/// Bounded breadth-first walk of the roots that hold changed files, looking for unchanged files that import a changed one.
fn find_dependents(roots: &[Root], walk: &[usize], changed: &HashSet<String>, stems: &HashSet<String>, out: &mut Vec<Dependent>, scan: &mut Scan) {
    let started = Instant::now();
    let mut visited = 0usize;
    'roots: for &index in walk {
        let root = &roots[index].path;
        let mut queue = VecDeque::from([(root.clone(), 0usize)]);
        while let Some((dir, depth)) = queue.pop_front() {
            let Ok(entries) = fs::read_dir(&dir) else { stop(scan, "unreadable"); continue };
            for item in entries {
                let Ok(item) = item else { stop(scan, "unreadable"); continue };
                visited += 1;
                if visited > WALK_VISITED { stop(scan, "visited"); break 'roots; }
                if started.elapsed() > WALK_TIME { stop(scan, "time"); break 'roots; }
                let Ok(kind) = item.file_type() else { stop(scan, "unreadable"); continue };
                if kind.is_symlink() { continue; }
                let name = item.file_name().to_string_lossy().into_owned();
                let path = dir.join(&name);
                // Windows junctions can redirect a directory without reporting a symlink.
                let Ok(real) = chat_refs::real(&path) else { stop(scan, "unreadable"); continue };
                if !chat_refs::within(&real, root) || sensitive(root, &real) { continue; }
                if kind.is_dir() {
                    if chat_refs::sensitive_dir(&name) || chat_refs::ignored_dir(&name) { continue; }
                    // Another root nested here is searched on its own (or is not part of the changed files' root).
                    if depth + 1 > WALK_DEPTH { stop(scan, "depth"); continue; }
                    queue.push_back((path, depth + 1));
                    continue;
                }
                if !kind.is_file() || !supported(&path) || chat_refs::sensitive_name(&name) || changed.contains(&norm(&real)) { continue; }
                if scan.scanned >= WALK_READS { stop(scan, "reads"); break 'roots; }
                scan.scanned += 1;
                let Ok(content) = file_access::read_text_file(&path, MAX_FILE_BYTES) else { scan.skipped += 1; continue };
                if text_limited(&content) { stop(scan, "textLimit"); }
                for import in imports(&content) {
                    if !could_target(&import.specifier, stems) { continue; }
                    let Resolved::Found(target) = resolve(roots, &dir, &import.specifier) else { continue };
                    if !changed.contains(&norm(&target)) { continue; }
                    if out.len() >= MAX_DEPENDENTS { stop(scan, "results"); break 'roots; }
                    out.push(Dependent { path: shown(&path), specifier: import.specifier, line: import.line, text: import.text, imports: shown(&target) });
                }
            }
        }
    }
    // A supported file that could not be read may hold the very import that was looked for.
    if scan.skipped > 0 { stop(scan, "unreadable"); }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Tmp(PathBuf);
    impl Drop for Tmp { fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); } }
    fn setup() -> (Tmp, Vec<Root>, PathBuf) {
        let base = std::env::temp_dir().join(format!("sheansuke-impact-{}", uuid::Uuid::new_v4()));
        let root = base.join("project");
        fs::create_dir_all(&root).unwrap();
        fs::create_dir_all(base.join("elsewhere")).unwrap();
        let real = chat_refs::real(&root).unwrap();
        (Tmp(base), vec![Root { alias: String::new(), path: real.clone(), origin: "department".into() }], real)
    }
    fn write(root: &Path, relative: &str, content: &str) -> PathBuf {
        let path = root.join(relative);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, content).unwrap();
        path
    }
    fn change(path: &Path) -> Recorded { Recorded { path: shown(path), to: None, kind: "edited".into(), undone: false, after: None } }
    fn file<'a>(impact: &'a Impact, name: &str) -> &'a FileImpact { impact.files.iter().find(|f| f.path.replace('\\', "/").ends_with(name)).unwrap_or_else(|| panic!("no file {name}")) }

    #[test]
    fn preview_checks_task_membership_scope_and_size() {
        let (_tmp, roots, root) = setup();
        let path = write(&root, "new.json", &"x".repeat(140000));
        let preview = |p: &Path| file_action(&roots, &[change(p)], &shown(p), "preview");
        assert_eq!(preview(&path).unwrap()["truncated"], true);
        assert!(file_action(&roots, &[], &shown(&path), "preview").is_err());
        assert!(preview(&write(&root, ".env", "secret")).is_err());
        assert!(preview(&write(root.parent().unwrap(), "elsewhere/a.ts", "a")).is_err());
        assert_eq!(preview(&write(&root, "binary.dat", "a\0b")).unwrap()["binary"], true);
    }

    #[test]
    fn reads_relative_specifiers_with_their_line_and_ignores_comments_and_packages() {
        let source = "import React from \"react\";\n// import x from \"./commented\";\nimport {a} from './b';\n/* import y from \"./block\";\n   import z from \"./inside\"; */\nexport * from \"../up/c\";\nconst m = await import(\"./lazy\");\nconst r = require ('./old');\nimport {\n  q,\n} from \"./multi\";\nconst note = \"see ./not-an-import\";\nimport \"./side-effect.css\";";
        let found: Vec<(usize, String)> = imports(source).into_iter().map(|i| (i.line, i.specifier)).collect();
        assert_eq!(found, vec![(3, "./b".to_owned()), (6, "../up/c".to_owned()), (7, "./lazy".to_owned()), (8, "./old".to_owned()), (11, "./multi".to_owned()), (13, "./side-effect.css".to_owned())]);
        assert!(imports("const s = reimport \"./a\"; const t = xfrom \"./b\"; const u = `./c`;").is_empty(), "a word that merely ends in from/import is not an import");
    }

    #[test]
    fn a_changed_file_shows_what_it_imports_with_line_resolution_and_what_is_missing_or_blocked() {
        let (_tmp, roots, root) = setup();
        write(&root, "src/b.ts", "export const b = 1;");
        write(&root, "src/c.ts", "export const c = 1;");
        write(&root, "src/dir/index.tsx", "export const d = 1;");
        write(&root, "src/style.module.css", ".a{}");
        write(&root, ".env", "KEY=1");
        fs::write(root.parent().unwrap().join("elsewhere/secret.ts"), "export {}").unwrap();
        let a = write(&root, "src/a.ts", "import b from './b';\nimport c from './c.js';\nimport d from './dir';\nimport './style.module.css';\nimport gone from './gone';\nimport out from '../../elsewhere/secret';\nimport env from '../.env';\nimport r from 'react';\n");
        let b = root.join("src/b.ts");
        let impact = analyze(&roots, &[change(&a), change(&b)]);
        let a = file(&impact, "src/a.ts");
        assert_eq!(a.state, "analyzed");
        let seen: Vec<(&str, usize, &str, bool)> = a.dependencies.iter().map(|d| (d.specifier.as_str(), d.line, d.resolution, d.also_changed)).collect();
        assert_eq!(seen, vec![("./b", 1, "resolved", true), ("./c.js", 2, "resolved", false), ("./dir", 3, "resolved", false), ("./style.module.css", 4, "resolved", false), ("./gone", 5, "notFound", false), ("../../elsewhere/secret", 6, "blocked", false), ("../.env", 7, "blocked", false)]);
        assert!(a.dependencies[1].target.as_deref().unwrap().replace('\\', "/").ends_with("src/c.ts"), "a .js specifier finds the .ts source");
        assert!(a.dependencies[5].target.is_none() && a.dependencies[6].target.is_none(), "blocked targets are never named");
        assert_eq!(a.dependencies[0].text, "import b from './b';");
    }

    #[test]
    fn unchanged_files_that_import_a_changed_file_are_possible_impact_with_their_line() {
        let (_tmp, roots, root) = setup();
        let target = write(&root, "src/util.ts", "export const u = 1;");
        write(&root, "src/user.ts", "import a from './other';\nimport {u} from \"./util\";\n");
        write(&root, "src/deep/more.tsx", "import {u} from '../util.js';\n");
        write(&root, "src/unrelated.ts", "import x from './other';\n");
        write(&root, "src/changed.ts", "import {u} from './util';\n");
        write(&root, "node_modules/pkg/index.ts", "import {u} from '../../src/util';\n");
        write(&root, "src/.env.ts", "import {u} from './util';\n");
        let changed = root.join("src/changed.ts");
        let impact = analyze(&roots, &[change(&target), change(&changed)]);
        let mut found: Vec<(String, usize)> = impact.dependents.iter().map(|d| (d.path.replace('\\', "/").rsplit('/').next().unwrap().to_owned(), d.line)).collect();
        found.sort();
        assert_eq!(found, vec![("more.tsx".to_owned(), 1), ("user.ts".to_owned(), 2)], "changed, unrelated, ignored-folder and sensitive-name files are not dependents");
        assert!(impact.dependents.iter().all(|d| d.imports.replace('\\', "/").ends_with("src/util.ts")));
        assert!(impact.scan.complete && impact.scan.reason.is_none());
        assert!(file(&impact, "src/changed.ts").dependencies[0].also_changed);
    }

    #[test]
    fn missing_unsupported_outside_sensitive_and_undone_files_say_why_and_read_nothing() {
        let (tmp, roots, root) = setup();
        let py = write(&root, "tool.py", "import os\n");
        let env = write(&root, ".env", "from './x'");
        let outside = tmp.0.join("elsewhere/o.ts");
        fs::write(&outside, "import a from './b';").unwrap();
        let gone = root.join("deleted.ts");
        let mut deleted = change(&gone);
        deleted.kind = "deleted".into();
        let mut undone = change(&write(&root, "undone.ts", "export {}"));
        undone.undone = true;
        let folder = Recorded { path: shown(&root.join("src")), to: None, kind: "folder".into(), undone: false, after: None };
        let relative = Recorded { path: "src/rel.ts".into(), to: None, kind: "edited".into(), undone: false, after: None };
        let impact = analyze(&roots, &[change(&py), change(&env), change(&outside), deleted, undone, folder, relative]);
        let states: Vec<(&str, &str)> = impact.files.iter().map(|f| (f.path.rsplit(['/', '\\']).next().unwrap(), f.state)).collect();
        assert_eq!(states, vec![("tool.py", "unsupported"), (".env", "sensitive"), ("o.ts", "outside"), ("deleted.ts", "missing"), ("rel.ts", "outside")]);
        assert!(impact.files.iter().all(|f| f.dependencies.is_empty()));
        assert!(impact.dependents.is_empty());
        let none = analyze(&roots, &[]);
        assert!(none.files.is_empty() && none.dependents.is_empty() && none.scan.complete && none.scan.roots == 0);
    }

    fn stamped(path: &Path, kind: &str) -> Recorded {
        let stamp = file_access::stamp_bytes(&fs::read(path).unwrap());
        Recorded { path: shown(path), to: None, kind: kind.into(), undone: false, after: Some((stamp.size, stamp.hash)) }
    }

    #[test]
    fn a_file_changed_after_the_task_is_flagged_and_one_still_as_left_is_current() {
        let (_tmp, roots, root) = setup();
        let kept = write(&root, "kept.ts", "export const a = 1;");
        let moved_on = write(&root, "moved-on.ts", "export const b = 1;");
        let unstamped = write(&root, "plain.ts", "export const c = 1;");
        let records = [stamped(&kept, "created"), stamped(&moved_on, "edited"), change(&unstamped)];
        fs::write(&moved_on, "export const b = 2; // someone else").unwrap();
        let impact = analyze(&roots, &records);
        assert_eq!((file(&impact, "kept.ts").freshness, file(&impact, "kept.ts").change), ("current", "created"));
        assert_eq!(file(&impact, "moved-on.ts").freshness, "changedAfter", "an outside edit after the agent's last write is reported, not hidden");
        assert_eq!(file(&impact, "plain.ts").freshness, "unknown", "without a recorded fingerprint nothing is claimed");
    }

    #[test]
    fn the_newest_entry_sets_the_fingerprint_and_a_created_file_stays_created_unless_deleted_later() {
        let (_tmp, roots, root) = setup();
        let path = write(&root, "a.ts", "v1");
        let first = stamped(&path, "created");
        fs::write(&path, "v2").unwrap();
        let second = stamped(&path, "edited");
        let impact = analyze(&roots, &[first.clone(), second]);
        assert_eq!((file(&impact, "a.ts").change, file(&impact, "a.ts").freshness), ("created", "current"), "the second write is the one the file matches");
        let impact = analyze(&roots, &[first]);
        assert_eq!(file(&impact, "a.ts").freshness, "changedAfter", "only the first write was recorded and the file moved on");
        let created = stamped(&path, "created");
        let mut gone = change(&path);
        gone.kind = "deleted".into();
        fs::remove_file(&path).unwrap();
        let impact = analyze(&roots, &[created, gone]);
        assert_eq!((file(&impact, "a.ts").change, file(&impact, "a.ts").state), ("deleted", "missing"));
    }

    #[test]
    fn a_moved_file_is_analysed_at_its_destination() {
        let (_tmp, roots, root) = setup();
        write(&root, "x.ts", "export {}");
        let new = write(&root, "moved/y.ts", "import x from '../x';\n");
        let moved = Recorded { path: shown(&root.join("old/y.ts")), to: Some(shown(&new)), kind: "moved".into(), undone: false, after: None };
        let impact = analyze(&roots, &[moved]);
        assert_eq!(impact.files.len(), 1);
        assert_eq!(impact.files[0].dependencies[0].resolution, "resolved");
    }

    #[test]
    fn limits_are_reported_instead_of_hidden() {
        let (_tmp, roots, root) = setup();
        let big = write(&root, "big.ts", &"a".repeat(MAX_FILE_BYTES as usize + 1));
        let binary = root.join("bin.ts");
        fs::write(&binary, [b'i', 0, 0]).unwrap();
        let many = write(&root, "many.ts", &(0..MAX_DEPENDENCIES + 5).map(|i| format!("import m{i} from './m{i}';\n")).collect::<String>());
        let impact = analyze(&roots, &[change(&big), change(&binary), change(&many)]);
        assert_eq!(file(&impact, "big.ts").state, "tooBig");
        assert_eq!(file(&impact, "bin.ts").state, "binary");
        let many = file(&impact, "many.ts");
        assert!(many.dependencies_truncated && many.dependencies.len() == MAX_DEPENDENCIES);

        let (_tmp2, roots2, root2) = setup();
        let target = write(&root2, "t.ts", "export {}");
        for i in 0..MAX_DEPENDENTS + 3 { write(&root2, &format!("u{i}.ts"), "import t from './t';\n"); }
        let capped = analyze(&roots2, &[change(&target)]);
        assert_eq!(capped.dependents.len(), MAX_DEPENDENTS);
        assert!(!capped.scan.complete && capped.scan.reason == Some("results"));

        let (_tmp3, roots3, root3) = setup();
        let target = write(&root3, "t.ts", "export {}");
        let deep = (0..=WALK_DEPTH).map(|i| format!("d{i}")).collect::<Vec<_>>().join("/");
        write(&root3, &format!("{deep}/late.ts"), "import t from '../../t';\n");
        let shallow = analyze(&roots3, &[change(&target)]);
        assert!(!shallow.scan.complete && shallow.scan.reason == Some("depth"), "a folder below the depth limit is not searched, and that is said");

        let (_tmp4, roots4, root4) = setup();
        let target = write(&root4, "t.ts", "export {}");
        write(&root4, "huge.ts", &"a".repeat(MAX_FILE_BYTES as usize + 1));
        let skipped = analyze(&roots4, &[change(&target)]);
        assert!(!skipped.scan.complete && skipped.scan.skipped == 1, "a file that could not be searched makes the search incomplete");
    }

    #[test]
    fn long_lines_and_import_limits_report_partial_analysis() {
        let (_tmp, roots, root) = setup();
        let target = write(&root, "target.ts", "export {};");
        let long = write(&root, "long.ts", &format!("{} import x from './target';", " ".repeat(MAX_LINE_CHARS + 1)));
        // Non-whitespace padding keeps the line over the parser's limit after trimming.
        fs::write(&long, format!("{}; import x from './target';", "x".repeat(MAX_LINE_CHARS + 1))).unwrap();
        let many = write(&root, "many.ts", &"import x from './target';\n".repeat(MAX_IMPORTS_SCANNED + 1));
        let impact = analyze(&roots, &[change(&target), change(&long), change(&many)]);
        assert!(file(&impact, "long.ts").dependencies_truncated);
        assert!(file(&impact, "many.ts").dependencies_truncated);
        let scan = analyze(&roots, &[change(&target)]).scan;
        assert!(!scan.complete && scan.reason == Some("textLimit"));
    }

    #[test]
    fn more_changed_files_than_the_limit_are_counted_not_analysed() {
        let (_tmp, roots, root) = setup();
        let changes: Vec<Recorded> = (0..MAX_FILES + 2).map(|i| change(&write(&root, &format!("f{i}.ts"), "export {}"))).collect();
        let impact = analyze(&roots, &changes);
        assert_eq!((impact.files.len(), impact.omitted_files), (MAX_FILES, 2));
    }

    #[cfg(unix)]
    #[test]
    fn links_are_never_followed() {
        let (tmp, roots, root) = setup();
        let secret = tmp.0.join("elsewhere/s.ts");
        fs::write(&secret, "import a from './a';").unwrap();
        let link = root.join("link.ts");
        std::os::unix::fs::symlink(&secret, &link).unwrap();
        let target = write(&root, "t.ts", "export {}");
        std::os::unix::fs::symlink(&secret, root.join("importer.ts")).unwrap();
        let impact = analyze(&roots, &[change(&link), change(&target)]);
        assert_eq!(file(&impact, "link.ts").state, "link");
        assert!(impact.dependents.is_empty());
    }
}
