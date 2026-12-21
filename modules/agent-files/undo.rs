//! Undo for what agents did to files: one agent reply (a turn), a whole ordered flow, or some steps of a flow.
//!
//! It is built on the file log (`access.rs`): every write, edit, move, folder creation and deletion an agent made through the
//! app's file tools is logged with the turn and flow it belonged to, whether it created the file, and what the file looked like
//! when the agent left it. Undo walks the entries of a scope from newest to oldest and takes each back:
//! - an overwritten or edited file gets its previous version back (the version the agent replaced was kept in the trash);
//! - a file the agent created is removed (into the trash, not for good);
//! - a deleted item is restored from the trash, a moved one is moved back, a folder the agent created is removed if empty.
//!
//! Nothing happens without a preview: `preview` says what each step would do and why some cannot be done, and `apply` only does
//! what the user confirmed. A file the user changed after the agent is marked "changed" and is only touched when the user ticks
//! it; then what the user wrote goes to the trash first, so even that can be reverted. Every undone step is logged as a restore
//! (so it is not undone twice), and what Undo replaces ends in the trash, so Undo can itself be undone.
//!
//! Not covered, and said so in the preview: tool calls to MCP servers, shell commands, and the file tools of an agent that has its
//! own (Antigravity inside its workspace): they are not in the log. Entries logged before this feature have no turn id and are only
//! restorable one by one from the activity list.
use super::file_access::{self as access, Approval, FileError, LogEntry, LogMeta, Op, Outcome, Scope, TrashKind};
use serde::{Deserialize, Serialize};
use std::{collections::{HashMap, HashSet}, fs, path::{Path, PathBuf}};

/// What to undo.
#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub(super) enum UndoScope {
    Turn { #[serde(rename = "turnId")] turn_id: String },
    Flow { #[serde(rename = "flowId")] flow_id: String },
    Steps { #[serde(rename = "flowId")] flow_id: String, steps: Vec<i64> },
}
impl UndoScope {
    fn matches(&self, meta: &LogMeta) -> bool {
        match self {
            Self::Turn { turn_id } => meta.turn_id.as_deref() == Some(turn_id),
            Self::Flow { flow_id } => meta.flow_id.as_deref() == Some(flow_id),
            Self::Steps { flow_id, steps } => meta.flow_id.as_deref() == Some(flow_id) && meta.flow_step.is_some_and(|s| steps.contains(&s)),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) enum Action { RestorePrevious, RestoreDeleted, RemoveCreated, MoveBack, RemoveFolder }

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) enum Status {
    /// Can be done as it is.
    Ready,
    /// The user changed the file after the agent: only done when the user ticks it.
    Changed,
    /// The kept version is gone (older than the retention or over the size limit).
    Expired,
    /// Something is in the way: see `detail`.
    Blocked,
    /// Nothing left to do (the file is already gone, or the folder).
    Gone,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Item {
    pub entry_id: String,
    pub action: Action,
    pub path: String,
    #[serde(skip_serializing_if = "Option::is_none")] pub to: Option<String>,
    pub agent_name: String,
    pub time: u64,
    pub flow_step: Option<i64>,
    pub status: Status,
    /// Why it is blocked: "taken" (something exists at the original place), "missing", "notEmpty".
    #[serde(skip_serializing_if = "Option::is_none")] pub detail: Option<&'static str>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Preview {
    pub items: Vec<Item>,
    /// Tool calls of MCP servers in the same scope: they cannot be undone.
    pub not_undoable: Vec<String>,
    /// For some steps of a flow: later steps that touched the same files (undoing without them leaves a mixed state).
    pub related_steps: Vec<i64>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Applied { pub entry_id: String, pub path: String, pub result: &'static str, #[serde(skip_serializing_if = "Option::is_none")] pub error: Option<String> }
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct UndoResult { pub done: usize, pub skipped: usize, pub failed: usize, pub items: Vec<Applied> }

fn is_change(op: Op) -> bool { matches!(op, Op::Write | Op::Edit | Op::CreateFolder | Op::Move | Op::Delete) }

/// The undoable entries of the log of one scope, newest first, without the ones a previous Undo already took back.
fn scope_entries(scope: &Scope, undo: &UndoScope) -> (Vec<LogEntry>, Vec<LogEntry>) {
    let all = access::read_log_all(scope);
    let undone: HashSet<&str> = all.iter().filter_map(|e| e.meta.undid.as_deref()).collect();
    let mut changes: Vec<LogEntry> = all.iter().filter(|e| e.outcome == Outcome::Done && undo.matches(&e.meta) && !undone.contains(e.id.as_str()) && is_change(e.op)).cloned().collect();
    let tools: Vec<LogEntry> = all.iter().filter(|e| e.outcome == Outcome::Done && undo.matches(&e.meta) && e.op == Op::Mcp).cloned().collect();
    changes.reverse();
    (changes, tools)
}

fn action_of(entry: &LogEntry) -> Option<Action> {
    match entry.op {
        Op::Write if entry.meta.created => Some(Action::RemoveCreated),
        Op::Write | Op::Edit => entry.trash_id.as_ref().map(|_| Action::RestorePrevious),
        Op::CreateFolder if entry.meta.created => Some(Action::RemoveFolder),
        Op::Move => entry.to.as_ref().map(|_| Action::MoveBack),
        Op::Delete => entry.trash_id.as_ref().map(|_| Action::RestoreDeleted),
        _ => None,
    }
}

/// Where the thing the entry touched lives now (a move ends at `to`).
fn live_path(entry: &LogEntry) -> &str { if entry.op == Op::Move { entry.to.as_deref().unwrap_or(&entry.path) } else { &entry.path } }
fn key(path: &str) -> String { let p = path.replace('\\', "/"); if cfg!(windows) { p.to_lowercase() } else { p } }

/// The status of one step now. `newest`: it is the newest step of the scope on that path, so the file should still be as the
/// agent left it (older steps see what the newer steps' undo leaves).
fn check(scope: &Scope, entry: &LogEntry, action: Action, newest: bool) -> (Status, Option<&'static str>) {
    let path = Path::new(&entry.path);
    match action {
        Action::RestorePrevious | Action::RestoreDeleted => {
            let Some(id) = entry.trash_id.as_deref() else { return (Status::Expired, None) };
            if !access::trash_exists(scope, id) { return (Status::Expired, None); }
            if action == Action::RestoreDeleted {
                return if fs::symlink_metadata(path).is_ok() { (Status::Blocked, Some("taken")) } else { (Status::Ready, None) };
            }
            if path.is_dir() { return (Status::Blocked, Some("taken")); }
            match (newest, entry.meta.after_size, entry.meta.after_hash) {
                (true, Some(size), Some(hash)) if path.is_file() && !access::file_matches(path, size, hash) => (Status::Changed, None),
                _ => (Status::Ready, None),
            }
        }
        Action::RemoveCreated => {
            if fs::symlink_metadata(path).is_err() { return (Status::Gone, None); }
            if path.is_dir() { return (Status::Blocked, Some("taken")); }
            match (newest, entry.meta.after_size, entry.meta.after_hash) {
                (true, Some(size), Some(hash)) if !access::file_matches(path, size, hash) => (Status::Changed, None),
                _ => (Status::Ready, None),
            }
        }
        Action::MoveBack => {
            let to = Path::new(entry.to.as_deref().unwrap_or_default());
            if fs::symlink_metadata(to).is_err() { return (Status::Blocked, Some("missing")); }
            if fs::symlink_metadata(path).is_ok() { return (Status::Blocked, Some("taken")); }
            (Status::Ready, None)
        }
        Action::RemoveFolder => {
            if !path.exists() { return (Status::Gone, None); }
            if !path.is_dir() { return (Status::Blocked, Some("taken")); }
            if fs::read_dir(path).is_ok_and(|mut d| d.next().is_some()) { (Status::Blocked, Some("notEmpty")) } else { (Status::Ready, None) }
        }
    }
}

fn item_of(scope: &Scope, entry: &LogEntry, newest: &HashMap<String, &str>) -> Option<Item> {
    let action = action_of(entry)?;
    let is_newest = newest.get(&key(live_path(entry))).is_some_and(|id| *id == entry.id);
    let (status, detail) = check(scope, entry, action, is_newest);
    Some(Item { entry_id: entry.id.clone(), action, path: entry.path.clone(), to: entry.to.clone(), agent_name: entry.agent_name.clone(), time: entry.time, flow_step: entry.meta.flow_step, status, detail })
}

/// For each path, the id of its newest step among `changes` (newest first).
fn newest_by_path(changes: &[LogEntry]) -> HashMap<String, &str> {
    let mut newest = HashMap::new();
    for entry in changes { newest.entry(key(live_path(entry))).or_insert(entry.id.as_str()); }
    newest
}

/// What undoing `undo` would do, without doing it.
pub(super) fn preview_in(scope: &Scope, undo: &UndoScope) -> Preview {
    let (changes, tools) = scope_entries(scope, undo);
    let newest = newest_by_path(&changes);
    let items: Vec<Item> = changes.iter().filter_map(|e| item_of(scope, e, &newest)).collect();
    let related_steps = match undo {
        UndoScope::Steps { flow_id, steps } => related_steps(scope, flow_id, steps, &changes),
        _ => Vec::new(),
    };
    let not_undoable = tools.iter().map(|e| e.path.clone()).collect::<Vec<_>>();
    Preview { items, not_undoable, related_steps }
}

/// Later steps of the flow that touched a file the chosen steps touched.
fn related_steps(scope: &Scope, flow_id: &str, steps: &[i64], chosen: &[LogEntry]) -> Vec<i64> {
    let Some(last) = steps.iter().max() else { return Vec::new() };
    let paths: HashSet<String> = chosen.iter().flat_map(|e| [key(&e.path), e.to.as_deref().map(key).unwrap_or_default()]).filter(|p| !p.is_empty()).collect();
    let all = access::read_log_all(scope);
    let undone: HashSet<&str> = all.iter().filter_map(|e| e.meta.undid.as_deref()).collect();
    let mut later: Vec<i64> = all.iter().filter(|e| e.outcome == Outcome::Done && is_change(e.op) && !undone.contains(e.id.as_str()) && e.meta.flow_id.as_deref() == Some(flow_id))
        .filter(|e| e.meta.flow_step.is_some_and(|s| s > *last && !steps.contains(&s)))
        .filter(|e| paths.contains(&key(&e.path)) || e.to.as_deref().is_some_and(|t| paths.contains(&key(t))))
        .filter_map(|e| e.meta.flow_step).collect();
    later.sort_unstable();
    later.dedup();
    later
}

/// Does what the user confirmed: every "ready" step, and the "changed" ones whose entry id is in `include_changed`. Steps are
/// checked again right before they run (the disk may have changed since the preview).
pub(super) fn apply_in(scope: &Scope, department: &str, undo: &UndoScope, include_changed: &[String]) -> UndoResult {
    let (changes, _) = scope_entries(scope, undo);
    let newest = newest_by_path(&changes);
    let mut out = UndoResult { done: 0, skipped: 0, failed: 0, items: Vec::new() };
    for entry in &changes {
        let Some(action) = action_of(entry) else { continue };
        let is_newest = newest.get(&key(live_path(entry))).is_some_and(|id| *id == entry.id);
        let (status, _) = check(scope, entry, action, is_newest);
        let record = |result: &'static str, error: Option<String>, out: &mut UndoResult| {
            match result { "done" => out.done += 1, "failed" => out.failed += 1, _ => out.skipped += 1 }
            out.items.push(Applied { entry_id: entry.id.clone(), path: entry.path.clone(), result, error });
        };
        match status {
            Status::Gone => { log_undo(scope, department, entry, Ok(())); record("done", None, &mut out); continue; }
            Status::Ready => {}
            Status::Changed if include_changed.iter().any(|id| *id == entry.id) => {}
            _ => { record("skipped", None, &mut out); continue; }
        }
        match run(scope, entry, action) {
            Ok(()) => { log_undo(scope, department, entry, Ok(())); record("done", None, &mut out); }
            Err(e) => { log_undo(scope, department, entry, Err(&e)); record("failed", Some(e.message()), &mut out); }
        }
    }
    out
}

fn run(scope: &Scope, entry: &LogEntry, action: Action) -> Result<(), FileError> {
    let path = PathBuf::from(&entry.path);
    match action {
        Action::RestorePrevious | Action::RestoreDeleted => {
            let id = entry.trash_id.as_deref().ok_or_else(|| FileError::new("trashNotFound", ""))?;
            access::trash_restore(scope, id).map(|_| ())
        }
        // The file goes to the trash (not for good): what the user may have written in it is not lost either.
        Action::RemoveCreated => access::trash_put(scope, &path, TrashKind::Deleted, false).map(|_| ()),
        Action::MoveBack => {
            let to = PathBuf::from(entry.to.as_deref().unwrap_or_default());
            if let Some(parent) = path.parent() { fs::create_dir_all(parent).map_err(|e| FileError::new("io", e.to_string()))?; }
            access::move_any(&to, &path).map_err(|e| FileError::new("io", e.to_string()))
        }
        Action::RemoveFolder => fs::remove_dir(&path).map_err(|e| FileError::new("io", e.to_string())),
    }
}

/// An undone step is logged as a restore by "user", pointing at the entry it took back.
fn log_undo(scope: &Scope, department: &str, entry: &LogEntry, result: Result<(), &FileError>) {
    access::append_log(scope, &LogEntry {
        id: uuid::Uuid::new_v4().to_string(), time: access::now_ms(), department_id: department.into(), agent_id: "user".into(), agent_name: String::new(),
        op: Op::Restore, path: entry.path.clone(), to: None, outcome: if result.is_ok() { Outcome::Done } else { Outcome::Failed }, approval: Approval::User, reasons: vec![], bytes: None,
        trash_id: None, error: result.err().map(FileError::message), restorable: false,
        meta: LogMeta { undid: result.is_ok().then(|| entry.id.clone()), turn_id: entry.meta.turn_id.clone(), flow_id: entry.meta.flow_id.clone(), flow_step: entry.meta.flow_step, ..Default::default() },
    });
}

/// How many undoable changes each turn, flow and flow step ("<flow id>#<step>") has (for the buttons): `{turns, flows, steps}`.
pub(super) fn summary_in(scope: &Scope, turns: &[String], flows: &[String], steps: &[String]) -> serde_json::Value {
    let all = access::read_log_all(scope);
    let undone: HashSet<&str> = all.iter().filter_map(|e| e.meta.undid.as_deref()).collect();
    let (mut turn_counts, mut flow_counts, mut step_counts) = (serde_json::Map::new(), serde_json::Map::new(), serde_json::Map::new());
    for entry in all.iter().filter(|e| e.outcome == Outcome::Done && is_change(e.op) && action_of(e).is_some() && !undone.contains(e.id.as_str())) {
        if let Some(id) = entry.meta.turn_id.as_deref().filter(|id| turns.iter().any(|t| t == id)) { bump(&mut turn_counts, id); }
        if let Some(id) = entry.meta.flow_id.as_deref().filter(|id| flows.iter().any(|f| f == id)) { bump(&mut flow_counts, id); }
        if let (Some(flow), Some(step)) = (entry.meta.flow_id.as_deref(), entry.meta.flow_step) {
            let id = format!("{flow}#{step}");
            if steps.iter().any(|s| *s == id) { bump(&mut step_counts, &id); }
        }
    }
    serde_json::json!({"turns": turn_counts, "flows": flow_counts, "steps": step_counts})
}
/// One file change an agent made inside a flow, for the task history.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub(super) struct FlowChange {
    pub entry_id: String,
    pub step: Option<i64>,
    /// "created", "edited" (a write over an existing file or an edit), "deleted", "moved" or "folder" (a folder created).
    pub kind: &'static str,
    pub path: String,
    #[serde(skip_serializing_if = "Option::is_none")] pub to: Option<String>,
    /// A previous Undo already took it back.
    pub undone: bool,
    /// Size and hash of the file as the agent left it (not sent to the UI): lets the impact view tell a later outside edit.
    #[serde(skip)] pub after: Option<(u64, u64)>,
}
/// Most changes listed for one task.
pub(super) const MAX_FLOW_CHANGES: usize = 300;

/// The file changes the agents made in one flow, oldest first (the same log entries Undo uses). Only what was logged: shell commands,
/// MCP tools and the own file tools of some agents are not here.
pub(super) fn flow_changes_in(scope: &Scope, flow_id: &str) -> Vec<FlowChange> {
    let all = access::read_log_all(scope);
    let undone: HashSet<&str> = all.iter().filter_map(|e| e.meta.undid.as_deref()).collect();
    all.iter().filter(|e| e.outcome == Outcome::Done && is_change(e.op) && e.meta.flow_id.as_deref() == Some(flow_id)).take(MAX_FLOW_CHANGES).map(|e| FlowChange {
        entry_id: e.id.clone(), step: e.meta.flow_step, path: e.path.clone(), to: e.to.clone(), undone: undone.contains(e.id.as_str()), after: e.meta.after_size.zip(e.meta.after_hash),
        kind: match e.op { Op::Write if e.meta.created => "created", Op::Write | Op::Edit => "edited", Op::CreateFolder => "folder", Op::Move => "moved", _ => "deleted" },
    }).collect()
}

fn bump(map: &mut serde_json::Map<String, serde_json::Value>, id: &str) {
    let n = map.get(id).and_then(|v| v.as_u64()).unwrap_or(0) + 1;
    map.insert(id.to_owned(), serde_json::json!(n));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chat_refs;

    struct Tmp(PathBuf);
    impl Drop for Tmp { fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); } }
    fn setup() -> (Tmp, Scope) {
        let base = std::env::temp_dir().join(format!("sheansuke-undo-{}", uuid::Uuid::new_v4()));
        let app = base.join("app");
        let dept = app.join("departments").join("d1");
        for sub in ["resources", "outputs", ".agents/skills"] { fs::create_dir_all(dept.join(sub)).unwrap(); }
        let roots = chat_refs::build_roots(&dept, &[]);
        let scope = Scope::build("d1", roots, None, &app).unwrap();
        (Tmp(base), scope)
    }
    fn target(scope: &Scope, given: &str) -> access::Target { access::resolve(scope, given).unwrap() }
    /// Does a file operation like the tools do and logs it under `turn` (and `step` of flow "f1" when given).
    fn log(scope: &Scope, op: Op, t: &access::Target, to: Option<&access::Target>, done: &access::Done, turn: &str, step: Option<i64>) -> String {
        let id = uuid::Uuid::new_v4().to_string();
        access::append_log(scope, &LogEntry { id: id.clone(), time: access::now_ms(), department_id: "d1".into(), agent_id: "a1".into(), agent_name: "ana".into(), op, path: t.path.display().to_string(),
            to: to.map(|x| x.path.display().to_string()), outcome: Outcome::Done, approval: Approval::NotNeeded, reasons: vec![], bytes: done.bytes, trash_id: done.trash_id.clone(), error: None, restorable: false,
            meta: LogMeta { turn_id: Some(turn.into()), flow_id: step.map(|_| "f1".to_owned()), flow_step: step, created: done.created, after_size: done.after.map(|s| s.size), after_hash: done.after.map(|s| s.hash), undid: None } });
        id
    }
    fn write(scope: &Scope, given: &str, text: &str, turn: &str, step: Option<i64>) -> String {
        let t = target(scope, given);
        let done = access::write(scope, &t, text, true).unwrap();
        log(scope, Op::Write, &t, None, &done, turn, step)
    }
    fn turn(id: &str) -> UndoScope { UndoScope::Turn { turn_id: id.into() } }
    fn read(scope: &Scope, given: &str) -> String { fs::read_to_string(&target(scope, given).path).unwrap() }
    fn statuses(p: &Preview) -> Vec<Status> { p.items.iter().map(|i| i.status).collect() }

    #[test]
    fn a_turn_is_taken_back_newest_first_whatever_it_did() {
        let (_t, scope) = setup();
        // Before the turn: an old file and one to be deleted and one to be moved.
        fs::write(target(&scope, "resources/old.md").path, "v0").unwrap();
        fs::write(target(&scope, "resources/gone.md").path, "keep me").unwrap();
        fs::write(target(&scope, "resources/moved.md").path, "m").unwrap();
        // The turn: edits old.md twice, creates new.md, deletes gone.md, moves moved.md, creates a folder.
        write(&scope, "resources/old.md", "v1", "t1", None);
        write(&scope, "resources/old.md", "v2", "t1", None);
        write(&scope, "outputs/new.md", "new", "t1", None);
        let gone = target(&scope, "resources/gone.md");
        let done = access::delete(&scope, &gone).unwrap();
        log(&scope, Op::Delete, &gone, None, &done, "t1", None);
        let (from, to) = (target(&scope, "resources/moved.md"), target(&scope, "outputs/moved.md"));
        access::move_to(&from, &to).unwrap();
        log(&scope, Op::Move, &from, Some(&to), &access::Done::default(), "t1", None);
        let folder = target(&scope, "outputs/dir");
        let done = access::create_folder(&folder).unwrap();
        log(&scope, Op::CreateFolder, &folder, None, &done, "t1", None);
        // Another turn that must stay untouched.
        write(&scope, "outputs/other.md", "other", "t2", None);

        let preview = preview_in(&scope, &turn("t1"));
        assert_eq!(preview.items.len(), 6);
        assert!(statuses(&preview).iter().all(|s| *s == Status::Ready), "{:?}", statuses(&preview));
        assert_eq!(preview.items[0].action, Action::RemoveFolder, "newest first");

        let result = apply_in(&scope, "d1", &turn("t1"), &[]);
        assert_eq!((result.done, result.skipped, result.failed), (6, 0, 0), "{:?}", result.items);
        assert_eq!(read(&scope, "resources/old.md"), "v0", "both edits are undone, back to the version before the turn");
        assert!(!target(&scope, "outputs/new.md").path.exists(), "the created file is removed");
        assert_eq!(read(&scope, "resources/gone.md"), "keep me", "the deleted file is back");
        assert_eq!(read(&scope, "resources/moved.md"), "m");
        assert!(!target(&scope, "outputs/moved.md").path.exists());
        assert!(!target(&scope, "outputs/dir").path.exists());
        assert_eq!(read(&scope, "outputs/other.md"), "other", "another turn is not touched");
        // Done once: a second Undo finds nothing left.
        assert!(preview_in(&scope, &turn("t1")).items.is_empty());
    }

    #[test]
    fn a_file_the_user_changed_afterwards_waits_for_a_tick_and_is_kept_in_the_trash() {
        let (_t, scope) = setup();
        fs::write(target(&scope, "resources/a.md").path, "before").unwrap();
        let edit_id = write(&scope, "resources/a.md", "by the agent", "t1", None);
        write(&scope, "outputs/b.md", "agent file", "t1", None);
        fs::write(target(&scope, "resources/a.md").path, "the user kept writing").unwrap();
        fs::write(target(&scope, "outputs/b.md").path, "and edited this too").unwrap();

        let preview = preview_in(&scope, &turn("t1"));
        assert_eq!(statuses(&preview), vec![Status::Changed, Status::Changed]);
        let skipped = apply_in(&scope, "d1", &turn("t1"), &[]);
        assert_eq!((skipped.done, skipped.skipped), (0, 2));
        assert_eq!(read(&scope, "resources/a.md"), "the user kept writing", "nothing is touched without the tick");

        let result = apply_in(&scope, "d1", &turn("t1"), &[edit_id]);
        assert_eq!((result.done, result.skipped), (1, 1), "only the ticked one: {:?}", result.items);
        assert_eq!(read(&scope, "resources/a.md"), "before");
        let kept = fs::read_dir(&scope.trash_dir).unwrap().flatten().filter_map(|e| fs::read_to_string(e.path().join("item").join("a.md")).ok()).collect::<Vec<_>>();
        assert!(kept.contains(&"the user kept writing".to_owned()), "what the user wrote went to the trash first: {kept:?}");
        assert!(target(&scope, "outputs/b.md").path.exists(), "the unticked file stays");
    }

    #[test]
    fn what_cannot_be_done_is_said_and_never_forced() {
        let (_t, scope) = setup();
        // A deleted file whose place was taken, an expired version, a folder that is no longer empty, a move whose file is gone.
        fs::write(target(&scope, "resources/taken.md").path, "orig").unwrap();
        let t = target(&scope, "resources/taken.md");
        let done = access::delete(&scope, &t).unwrap();
        log(&scope, Op::Delete, &t, None, &done, "t1", None);
        fs::write(&t.path, "someone made a new one").unwrap();
        fs::write(target(&scope, "resources/v.md").path, "v0").unwrap();
        let v_id = write(&scope, "resources/v.md", "v1", "t1", None);
        let v_entry = access::read_log_all(&scope).into_iter().find(|e| e.id == v_id).unwrap();
        let _ = fs::remove_dir_all(scope.trash_dir.join(v_entry.trash_id.unwrap()));
        let folder = target(&scope, "outputs/full");
        let done = access::create_folder(&folder).unwrap();
        log(&scope, Op::CreateFolder, &folder, None, &done, "t1", None);
        fs::write(folder.path.join("later.txt"), "x").unwrap();
        fs::write(target(&scope, "resources/m.md").path, "m").unwrap();
        let (from, to) = (target(&scope, "resources/m.md"), target(&scope, "outputs/m.md"));
        access::move_to(&from, &to).unwrap();
        log(&scope, Op::Move, &from, Some(&to), &access::Done::default(), "t1", None);
        fs::remove_file(&to.path).unwrap();

        let preview = preview_in(&scope, &turn("t1"));
        let by_action = |a: Action| preview.items.iter().find(|i| i.action == a).unwrap();
        assert_eq!((by_action(Action::RestoreDeleted).status, by_action(Action::RestoreDeleted).detail), (Status::Blocked, Some("taken")));
        assert_eq!(by_action(Action::RestorePrevious).status, Status::Expired);
        assert_eq!((by_action(Action::RemoveFolder).status, by_action(Action::RemoveFolder).detail), (Status::Blocked, Some("notEmpty")));
        assert_eq!((by_action(Action::MoveBack).status, by_action(Action::MoveBack).detail), (Status::Blocked, Some("missing")));
        let result = apply_in(&scope, "d1", &turn("t1"), &[]);
        assert_eq!((result.done, result.skipped, result.failed), (0, 4, 0));
        assert_eq!(read(&scope, "resources/taken.md"), "someone made a new one");
        assert!(folder.path.join("later.txt").exists());
    }

    #[test]
    fn a_step_of_a_flow_lists_later_steps_that_touched_the_same_files() {
        let (_t, scope) = setup();
        write(&scope, "outputs/game.js", "step 1", "ta", Some(1));
        write(&scope, "outputs/art.png.txt", "step 2 only", "tb", Some(2));
        write(&scope, "outputs/game.js", "step 3 changes game.js too", "tc", Some(3));
        let one = UndoScope::Steps { flow_id: "f1".into(), steps: vec![1] };
        assert_eq!(preview_in(&scope, &one).related_steps, vec![3], "step 2 touched other files, step 3 the same one");
        let whole = UndoScope::Flow { flow_id: "f1".into() };
        assert_eq!(preview_in(&scope, &whole).items.len(), 3);
        let both = UndoScope::Steps { flow_id: "f1".into(), steps: vec![1, 3] };
        let result = apply_in(&scope, "d1", &both, &[]);
        assert_eq!((result.done, result.failed), (2, 0), "{:?}", result.items);
        assert!(!target(&scope, "outputs/game.js").path.exists(), "game.js was created by step 1: gone after undoing 3 then 1");
        assert!(target(&scope, "outputs/art.png.txt").path.exists(), "step 2 stays");
    }

    #[test]
    fn the_summary_counts_undoable_changes_per_turn_and_flow_and_ignores_undone_ones() {
        let (_t, scope) = setup();
        write(&scope, "outputs/a.md", "a", "t1", Some(1));
        write(&scope, "outputs/b.md", "b", "t1", Some(1));
        write(&scope, "outputs/c.md", "c", "t2", None);
        let summary = summary_in(&scope, &["t1".into(), "t2".into(), "t3".into()], &["f1".into()], &["f1#1".into(), "f1#2".into()]);
        assert_eq!((summary["turns"]["t1"].as_u64(), summary["turns"]["t2"].as_u64(), summary["turns"]["t3"].as_u64(), summary["flows"]["f1"].as_u64()), (Some(2), Some(1), None, Some(2)));
        assert_eq!((summary["steps"]["f1#1"].as_u64(), summary["steps"]["f1#2"].as_u64()), (Some(2), None), "step 1 made two changes, step 2 none");
        apply_in(&scope, "d1", &turn("t1"), &[]);
        let after = summary_in(&scope, &["t1".into()], &["f1".into()], &[]);
        assert!(after["turns"]["t1"].is_null() && after["flows"]["f1"].is_null(), "{after}");
    }

    /// Writes a file and logs it as a step of the given flow (the helper above always uses flow "f1").
    fn write_in_flow(scope: &Scope, given: &str, text: &str, flow: &str, step: i64) -> String {
        let t = target(scope, given);
        let done = access::write(scope, &t, text, true).unwrap();
        let id = uuid::Uuid::new_v4().to_string();
        access::append_log(scope, &LogEntry { id: id.clone(), time: access::now_ms(), department_id: "d1".into(), agent_id: "a1".into(), agent_name: "ana".into(), op: Op::Write, path: t.path.display().to_string(),
            to: None, outcome: Outcome::Done, approval: Approval::NotNeeded, reasons: vec![], bytes: done.bytes, trash_id: done.trash_id.clone(), error: None, restorable: false,
            meta: LogMeta { turn_id: Some(format!("{flow}-turn")), flow_id: Some(flow.to_owned()), flow_step: Some(step), created: done.created, after_size: done.after.map(|s| s.size), after_hash: done.after.map(|s| s.hash), undid: None } });
        id
    }
    fn flow_scope(id: &str) -> UndoScope { UndoScope::Flow { flow_id: id.into() } }

    #[test]
    fn the_task_history_lists_what_each_step_of_a_flow_changed_and_what_undo_already_took_back() {
        let (_t, scope) = setup();
        fs::write(target(&scope, "resources/old.md").path, "v0").unwrap();
        write(&scope, "resources/old.md", "v1", "t1", Some(1));
        write(&scope, "outputs/new.md", "new", "t1", Some(1));
        fs::write(target(&scope, "resources/gone.md").path, "bye").unwrap();
        let gone = target(&scope, "resources/gone.md");
        let done = access::delete(&scope, &gone).unwrap();
        log(&scope, Op::Delete, &gone, None, &done, "t2", Some(2));
        let folder = target(&scope, "outputs/dir");
        let done = access::create_folder(&folder).unwrap();
        log(&scope, Op::CreateFolder, &folder, None, &done, "t2", Some(2));
        write(&scope, "outputs/other-flow.md", "x", "t9", None);
        let changes = flow_changes_in(&scope, "f1");
        assert_eq!(changes.iter().map(|c| (c.step, c.kind)).collect::<Vec<_>>(), vec![(Some(1), "edited"), (Some(1), "created"), (Some(2), "deleted"), (Some(2), "folder")], "only this flow's changes, oldest first");
        assert!(changes.iter().all(|c| !c.undone) && flow_changes_in(&scope, "nope").is_empty());
        // The same entries Undo uses: after Undo they are marked, not hidden, so the history stays true.
        apply_in(&scope, "d1", &flow_scope("f1"), &[]);
        assert!(flow_changes_in(&scope, "f1").iter().all(|c| c.undone), "{:?}", flow_changes_in(&scope, "f1"));
        assert_eq!(flow_changes_in(&scope, "f1").len(), 4);
    }

    #[test]
    fn undoing_a_task_that_a_later_task_edited_the_same_file_after_asks_before_touching_it() {
        let (_t, scope) = setup();
        let first = write_in_flow(&scope, "outputs/report.md", "first task", "f1", 1);
        write_in_flow(&scope, "outputs/other.md", "only the first", "f1", 1);
        let second = write_in_flow(&scope, "outputs/report.md", "second task rewrote it", "f2", 1);
        let preview = preview_in(&scope, &flow_scope("f1"));
        let by_path = |p: &Preview, name: &str| p.items.iter().find(|i| i.path.ends_with(name)).map(|i| i.status);
        assert_eq!(by_path(&preview, "report.md"), Some(Status::Changed), "a later task changed it: the same check as for the user's own edits");
        assert_eq!(by_path(&preview, "other.md"), Some(Status::Ready));
        let skipped = apply_in(&scope, "d1", &flow_scope("f1"), &[]);
        assert_eq!((skipped.done, skipped.skipped), (1, 1), "{:?}", skipped.items);
        assert_eq!(read(&scope, "outputs/report.md"), "second task rewrote it", "the later task's work is not thrown away without a tick");
        // With the tick the later version first goes to the trash, so even that can be reverted.
        let ticked = apply_in(&scope, "d1", &flow_scope("f1"), &[first.clone()]);
        assert_eq!(ticked.done, 1, "{:?}", ticked.items);
        assert!(!target(&scope, "outputs/report.md").path.exists());
        let kept = fs::read_dir(&scope.trash_dir).unwrap().flatten().filter_map(|e| fs::read_to_string(e.path().join("item").join("report.md")).ok()).collect::<Vec<_>>();
        assert!(kept.contains(&"second task rewrote it".to_owned()), "{kept:?}");
        // The second flow still lists its own change.
        assert_eq!(flow_changes_in(&scope, "f2").iter().map(|c| (c.entry_id.clone(), c.kind)).collect::<Vec<_>>(), vec![(second, "edited")]);
    }

    #[test]
    fn old_trash_entries_and_the_oldest_ones_over_the_size_limit_are_purged() {
        let (_t, scope) = setup();
        let keep = |name: &str, bytes: usize, age_days: u64| {
            let f = target(&scope, &format!("resources/{name}"));
            fs::write(&f.path, vec![b'x'; bytes]).unwrap();
            let entry = access::trash_put(&scope, &f.path, TrashKind::Deleted, false).unwrap();
            // Re-date the entry.
            let file = scope.trash_dir.join(&entry.id).join("entry.json");
            let mut value: serde_json::Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
            value["time"] = serde_json::json!(access::now_ms() - age_days * 86_400_000);
            fs::write(&file, serde_json::to_vec(&value).unwrap()).unwrap();
            entry.id
        };
        let old = keep("old.bin", 10, 40);
        let mid = keep("mid.bin", 600, 5);
        let new = keep("new.bin", 600, 1);
        let day = 86_400_000;
        let stats = access::purge_trash(&scope, access::now_ms(), 30 * day, 1000);
        assert_eq!(stats.removed, 2, "the 40-day-old one, then the oldest of the two that exceed 1000 bytes");
        assert!(!scope.trash_dir.join(&old).exists() && !scope.trash_dir.join(&mid).exists() && scope.trash_dir.join(&new).exists());
        assert_eq!(access::purge_trash(&scope, access::now_ms(), 30 * day, 1000), access::PurgeStats::default(), "nothing more to do");
    }
}
