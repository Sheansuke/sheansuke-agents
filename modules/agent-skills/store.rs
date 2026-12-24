//! Skills on disk, in three places:
//! - the agent's own: %USERPROFILE%\.sheansukeagents\agents\<agent id>\skills\<name>\SKILL.md (edited in the app);
//! - the department's: %USERPROFILE%\.sheansukeagents\departments\<id>\.agents\skills\<name>\SKILL.md (edited in
//!   the app, shared by every agent of the department);
//! - each folder assigned to the department: <folder>\.agents\skills\<name>\SKILL.md. READ ONLY: the app lists and
//!   resolves them but never creates, edits, moves or deletes anything there (no function below takes such a path
//!   as a destination).
//!
//! Each skill is a standard Agent Skills folder, so the same files work with Claude Code and Codex and can be read on
//! demand once agents get file tools (phase C). Which skills an agent switched off (of any origin) is kept in the
//! agent's `skills.json`. Nothing here is a schema change: the database is untouched. Deleted skills go to
//! `trash\agent-skills\<agent id>\` or `trash\department-skills\<department id>\` instead of being erased.
//! Errors that the UI translates are `skill.*` codes.
use super::skill_catalog::{self as catalog, CatalogEntry, SkillDoc, SkillFile, SkillFiles, SkillOrigin, SkillProblem, SkillSource};
use std::{collections::HashSet, fs, io, path::{Path, PathBuf}};

pub(super) const SKILL_FILE: &str = "SKILL.md";
const STATE_FILE: &str = "skills.json";
/// A SKILL.md bigger than this is not read (the app writes at most ~13 KB; this leaves room for hand-made files).
pub(super) const MAX_SKILL_FILE_BYTES: u64 = 256 * 1024;
/// Most files in one skill folder (SKILL.md plus scripts/, references/, assets/…), for copies and imports.
pub(super) const MAX_SKILL_FILES: usize = 200;
/// Most bytes in one skill folder, for copies and imports.
pub(super) const MAX_SKILL_BYTES: u64 = 50 * 1024 * 1024;
/// Most entries looked at in one skills folder before giving up (a folder the user assigned may hold anything).
const MAX_SCANNED_ENTRIES: usize = 2_000;

pub(super) fn err(code: &str) -> io::Error { io::Error::other(format!("skill.{code}")) }

/// Agent and department ids become folder names, so only plain ids are accepted (uuids and the built-in ids).
pub(super) fn valid_agent_id(id: &str) -> bool { !id.is_empty() && id.len() <= 64 && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') }

/// The agent's own folder, derived from its id (renaming or moving the agent never moves it).
pub(super) fn agent_folder_in(root: &Path, agent: &str) -> io::Result<PathBuf> {
    if !valid_agent_id(agent) { return Err(err("agentNotFound")); }
    Ok(root.join("agents").join(agent))
}
pub(super) fn skills_dir(root: &Path, agent: &str) -> io::Result<PathBuf> { Ok(agent_folder_in(root, agent)?.join("skills")) }
/// `.agents\skills` of the department folder (created by phase A.1; recreated here when needed).
pub(super) fn department_skills_dir(root: &Path, department: &str) -> io::Result<PathBuf> {
    if !valid_agent_id(department) { return Err(err("departmentNotFound")); }
    Ok(root.join("departments").join(department).join(".agents").join("skills"))
}

/// Who keeps a set of skills the app may change: one agent, or one department (shared by its agents).
/// Assigned folders are deliberately not an owner: nothing can be written there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Owner<'a> { Agent(&'a str), Department(&'a str) }
impl Owner<'_> {
    /// "agent:<id>" or "department:<id>", stored in import previews.
    pub(super) fn key(&self) -> String { match self { Self::Agent(id) => format!("agent:{id}"), Self::Department(id) => format!("department:{id}") } }
    pub(super) fn skills_dir(&self, root: &Path) -> io::Result<PathBuf> {
        match *self { Self::Agent(id) => skills_dir(root, id), Self::Department(id) => department_skills_dir(root, id) }
    }
    pub(super) fn max_skills(&self) -> usize { match self { Self::Agent(_) => catalog::MAX_AGENT_SKILLS, Self::Department(_) => catalog::MAX_DEPARTMENT_SKILLS } }
    fn trash_dir(&self, root: &Path) -> PathBuf {
        match *self { Self::Agent(id) => root.join("trash").join("agent-skills").join(id), Self::Department(id) => root.join("trash").join("department-skills").join(id) }
    }
}
pub(super) fn skill_dir_of(root: &Path, owner: Owner, name: &str) -> io::Result<PathBuf> {
    let dir = owner.skills_dir(root)?;
    if !catalog::valid_skill_name(name) { return Err(err("notFound")); }
    Ok(dir.join(name))
}
pub(super) fn is_link(meta: &fs::Metadata) -> bool {
    #[cfg(windows)]
    { use std::os::windows::fs::MetadataExt; if meta.file_attributes() & 0x400 != 0 { return true; } }
    meta.file_type().is_symlink()
}
/// A real folder (not a link or junction that could point elsewhere).
pub(super) fn real_dir(path: &Path) -> bool { fs::symlink_metadata(path).is_ok_and(|m| m.is_dir() && !is_link(&m)) }

/// Writes through a temporary file and a rename, so a crash never leaves half a SKILL.md.
pub(super) fn write_atomic(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let tmp = path.with_extension("tmp");
    fs::write(&tmp, bytes)?;
    fs::rename(&tmp, path).inspect_err(|_| { let _ = fs::remove_file(&tmp); })
}

// ---------------------------------------------------------------------------------------------------------------
// Switches (skills.json)

#[derive(Debug, Default, Clone, serde::Serialize, serde::Deserialize)]
struct SkillState { #[serde(default)] disabled: Vec<Switch> }
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
struct Switch { origin: String, name: String }

fn read_state(root: &Path, agent: &str) -> io::Result<SkillState> {
    let path = agent_folder_in(root, agent)?.join(STATE_FILE);
    match fs::read_to_string(&path) {
        Ok(text) => Ok(serde_json::from_str(&text).unwrap_or_else(|e| {
            // A damaged file must not hide the agent's skills: everything counts as switched on until saved again.
            eprintln!("[sheansuke] {} no es válido ({e}); se ignoran los interruptores de skills.", path.display());
            SkillState::default()
        })),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(SkillState::default()),
        Err(e) => Err(e),
    }
}
fn write_state(root: &Path, agent: &str, state: &SkillState) -> io::Result<()> {
    let folder = agent_folder_in(root, agent)?;
    fs::create_dir_all(&folder)?;
    write_atomic(&folder.join(STATE_FILE), serde_json::to_string_pretty(state).map_err(io::Error::other)?.as_bytes())
}
fn disabled_set(state: &SkillState) -> HashSet<(String, String)> { state.disabled.iter().map(|s| (s.origin.clone(), s.name.clone())).collect() }

/// "agent", "department" or "folder:<folder id>".
fn valid_origin_key(key: &str) -> bool {
    matches!(key, "agent" | "department") || key.strip_prefix("folder:").is_some_and(valid_agent_id)
}

/// Renames (Some) or forgets (None) the switch of one skill in several agents (a department skill renamed or
/// deleted: the agents of that department keep or lose their "off" switch with it). Best effort per agent.
fn retarget_switches(root: &Path, agents: &[String], origin: &str, name: &str, new_name: Option<&str>) {
    for agent in agents {
        let Ok(mut state) = read_state(root, agent) else { continue };
        let before = state.disabled.clone();
        match new_name {
            Some(new) => for s in state.disabled.iter_mut().filter(|s| s.origin == origin && s.name == name) { s.name = new.to_owned(); },
            None => state.disabled.retain(|s| !(s.origin == origin && s.name == name)),
        }
        if state.disabled != before {
            if let Err(e) = write_state(root, agent, &state) { eprintln!("[sheansuke] No se pudo actualizar skills.json del agente {agent}: {e}"); }
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Reading

/// Reads every skill folder in `dir` as one source. Broken folders are reported, not fatal. A missing `dir` is empty.
/// At most MAX_SOURCE_SKILLS folders are read (by name order); the rest is reported as one problem.
pub(super) fn read_source(dir: &Path, origin: SkillOrigin) -> io::Result<SkillSource> {
    let key = origin.key();
    let mut source = SkillSource { origin, skills: Vec::new(), problems: Vec::new() };
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(source),
        Err(e) => return Err(e),
    };
    let mut folders = Vec::new();
    for entry in entries.take(MAX_SCANNED_ENTRIES) {
        let entry = entry?;
        let folder = entry.file_name().to_string_lossy().into_owned();
        let Ok(meta) = fs::symlink_metadata(entry.path()) else { continue };
        // Loose files, hidden folders (".trash", ".git") and links are not skills.
        if !meta.is_dir() || is_link(&meta) || folder.starts_with('.') { continue; }
        folders.push((folder, entry.path()));
    }
    folders.sort();
    if folders.len() > catalog::MAX_SOURCE_SKILLS {
        let skipped = folders.split_off(catalog::MAX_SOURCE_SKILLS);
        source.problems.push(SkillProblem { folder: format!("{} (+{})", skipped[0].0, skipped.len() - 1), code: "skill.sourceLimit".into(), origin: key.clone() });
    }
    for (folder, path) in folders {
        let problem = |code: &str| SkillProblem { folder: folder.clone(), code: format!("skill.{code}"), origin: key.clone() };
        let file = path.join(SKILL_FILE);
        let parsed = match fs::symlink_metadata(&file) {
            Err(_) => Err(problem("missingSkillFile")),
            Ok(m) if !m.is_file() || is_link(&m) => Err(problem("missingSkillFile")),
            Ok(m) if m.len() > MAX_SKILL_FILE_BYTES => Err(problem("fileTooLarge")),
            Ok(_) => match fs::read(&file) {
                Err(_) => Err(problem("unreadable")),
                Ok(bytes) => match String::from_utf8(bytes) {
                    Err(_) => Err(problem("notUtf8")),
                    Ok(text) => catalog::parse_skill_md(&text).map_err(|code| SkillProblem { folder: folder.clone(), code, origin: key.clone() }),
                },
            },
        };
        match parsed {
            Ok(skill) if skill.name != folder => source.problems.push(problem("nameMismatch")),
            Ok(skill) if !catalog::valid_skill_name(&skill.name) => source.problems.push(problem("invalidName")),
            Ok(mut skill) => { skill.files = list_files(&path); source.skills.push(skill) }
            Err(p) => source.problems.push(p),
        }
    }
    source.problems.sort_by(|a, b| a.folder.cmp(&b.folder));
    Ok(source)
}

/// A source that never fails: a place that cannot be read becomes one problem, so the other sources still work.
fn read_source_or_problem(dir: &Path, origin: SkillOrigin, place: &str) -> SkillSource {
    read_source(dir, origin.clone()).unwrap_or_else(|e| {
        eprintln!("[sheansuke] No se pudieron leer las skills de {}: {e}", dir.display());
        SkillSource { problems: vec![SkillProblem { folder: place.to_owned(), code: "skill.unreadable".into(), origin: origin.key() }], origin, skills: Vec::new() }
    })
}

#[cfg(unix)]
fn unix_mode(meta: &fs::Metadata) -> Option<u32> { use std::os::unix::fs::PermissionsExt; Some(meta.permissions().mode()) }
#[cfg(not(unix))]
fn unix_mode(_: &fs::Metadata) -> Option<u32> { None }

/// Lists the files of a skill folder (read-only, links skipped, at most MAX_LISTED_FILES rows), sorted by path.
pub(super) fn list_files(dir: &Path) -> SkillFiles {
    fn walk(dir: &Path, prefix: &str, out: &mut Vec<SkillFile>, truncated: &mut bool, incomplete: &mut bool, depth: usize) {
        let Ok(entries) = fs::read_dir(dir) else { *incomplete = true; return };
        let mut all: Vec<fs::DirEntry> = Vec::new();
        for (n, entry) in entries.enumerate() {
            if n >= MAX_SCANNED_ENTRIES { *incomplete = true; break; }
            match entry { Ok(e) => all.push(e), Err(_) => *incomplete = true }
        }
        all.sort_by_key(|e| e.file_name());
        for entry in all {
            let Ok(meta) = fs::symlink_metadata(entry.path()) else { *incomplete = true; continue };
            if is_link(&meta) { *incomplete = true; continue; }
            let path = format!("{prefix}{}", entry.file_name().to_string_lossy());
            if meta.is_dir() {
                if depth < 16 { walk(&entry.path(), &format!("{path}/"), out, truncated, incomplete, depth + 1); } else { *incomplete = true; }
            } else if meta.is_file() {
                if out.len() >= catalog::MAX_LISTED_FILES { *truncated = true; return; }
                out.push(SkillFile { executable: catalog::looks_executable(&path, unix_mode(&meta)), path, bytes: meta.len() });
            } else { *incomplete = true; }
        }
    }
    let mut files = SkillFiles::default();
    walk(dir, "", &mut files.list, &mut files.truncated, &mut files.incomplete, 0);
    // SKILL.md first, then folders and files by path.
    files.list.sort_by(|a, b| (a.path != SKILL_FILE, &a.path).cmp(&(b.path != SKILL_FILE, &b.path)));
    files
}

/// A folder assigned to a department (phase A.2), as the skills need it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct AssignedFolder { pub id: String, pub path: String }

/// Where an agent's generic skills come from: its department (None in the lobby) and that department's folders,
/// in the order the user assigned them (earlier folders win a name conflict between folders).
#[derive(Debug, Clone, Default)]
pub(super) struct SkillContext { pub department: Option<String>, pub folders: Vec<AssignedFolder> }

/// Reads `.agents\skills` of an assigned folder without ever writing there. A folder that no longer exists, or whose
/// `.agents` / `skills` is a link or a file, is reported as a problem of that origin and adds no skills.
fn folder_source(folder: &AssignedFolder) -> SkillSource {
    let origin = SkillOrigin::Folder { id: folder.id.clone(), path: folder.path.clone() };
    let problem = |code: &str| SkillSource { problems: vec![SkillProblem { folder: folder.path.clone(), code: format!("skill.{code}"), origin: origin.key() }], origin: origin.clone(), skills: Vec::new() };
    let base = Path::new(&folder.path);
    if !base.is_absolute() || !base.is_dir() { return problem("folderMissing"); }
    let dir = base.join(".agents").join("skills");
    for part in [base.join(".agents"), dir.clone()] {
        match fs::symlink_metadata(&part) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => return SkillSource { origin, skills: Vec::new(), problems: Vec::new() },
            Err(_) => return problem("unreadable"),
            Ok(m) if is_link(&m) => return problem("folderLink"),
            Ok(m) if !m.is_dir() => return problem("folderNotDirectory"),
            Ok(_) => {}
        }
    }
    read_source_or_problem(&dir, origin, &folder.path)
}

/// Every source an agent sees, most specific first: its own, its department's, then each assigned folder.
fn sources_for(root: &Path, agent: &str, context: &SkillContext) -> io::Result<Vec<SkillSource>> {
    let mut sources = vec![read_source(&skills_dir(root, agent)?, SkillOrigin::Agent)?];
    if let Some(department) = &context.department {
        let dir = department_skills_dir(root, department)?;
        sources.push(read_source_or_problem(&dir, SkillOrigin::Department, &dir.to_string_lossy()));
        sources.extend(context.folders.iter().map(folder_source));
    }
    Ok(sources)
}

/// What the UI shows for an agent (or a department): the resolved catalog with how each skill is sent, problems and
/// limits. For a department `budget`/`used` are 0: what is sent depends on each agent.
#[derive(Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct AgentSkills {
    pub skills: Vec<CatalogEntry>,
    pub problems: Vec<SkillProblem>,
    /// Characters of skills sent per turn: null = no limit; 0 for a department (it depends on each agent).
    pub budget: Option<usize>,
    /// Characters the delivery plan uses (catalog lines plus whole contents). Each active skill's `delivery` says
    /// whether it goes whole, as name and description only, or not at all.
    pub used: usize,
    pub max_body: usize,
    pub max_description: usize,
    /// Most skills the owner (agent or department) can keep.
    pub max_skills: usize,
    /// Most skills read from one place.
    pub max_source_skills: usize,
}
fn view(skills: Vec<CatalogEntry>, problems: Vec<SkillProblem>, budget: Option<usize>, used: usize, max_skills: usize) -> AgentSkills {
    AgentSkills { skills, problems, budget, used, max_body: catalog::MAX_SKILL_BODY, max_description: catalog::MAX_SKILL_DESCRIPTION, max_skills, max_source_skills: catalog::MAX_SOURCE_SKILLS }
}

/// The agent's catalog planned with `budget`: the same plan a turn uses, so the UI never recomputes it.
pub(super) fn agent_skills_planned(root: &Path, agent: &str, context: &SkillContext, budget: catalog::SkillsBudget) -> io::Result<AgentSkills> {
    let sources = sources_for(root, agent, context)?;
    let state = read_state(root, agent)?;
    let mut skills = catalog::resolve(&sources, &disabled_set(&state));
    let used = catalog::plan_delivery(&mut skills, budget.limit());
    Ok(view(skills, sources.into_iter().flat_map(|s| s.problems).collect(), budget.chars(), used, catalog::MAX_AGENT_SKILLS))
}
/// With the default budget (tests never read the real settings).
#[cfg(test)]
pub(super) fn agent_skills_with(root: &Path, agent: &str, context: &SkillContext) -> io::Result<AgentSkills> { agent_skills_planned(root, agent, context, catalog::SkillsBudget::default()) }

/// app_state key of the skills budget.
const BUDGET_KEY: &str = "skills_budget";
/// The skills budget the user chose (the default when none is saved or the value is damaged).
pub(super) fn skills_budget() -> catalog::SkillsBudget {
    match super::chat_storage::app_value(BUDGET_KEY) {
        Ok(value) => catalog::SkillsBudget::from_stored(value.as_deref()),
        Err(e) => { eprintln!("[sheansuke] No se pudo leer el límite de skills: {e}"); catalog::SkillsBudget::default() }
    }
}
/// Settings › Agents: the budget and its bounds, so the UI states them instead of repeating numbers.
#[derive(Debug, serde::Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub(super) struct SkillsBudgetSetting { pub budget: Option<usize>, pub default: usize, pub min: usize, pub max: usize, pub codex_limit: usize }
fn budget_setting(budget: catalog::SkillsBudget) -> SkillsBudgetSetting {
    SkillsBudgetSetting { budget: budget.chars(), default: catalog::SKILLS_PROMPT_BUDGET, min: catalog::MIN_SKILLS_BUDGET, max: catalog::MAX_SKILLS_BUDGET, codex_limit: catalog::CODEX_ARG_LIMIT }
}
pub(super) fn skills_budget_setting() -> SkillsBudgetSetting { budget_setting(skills_budget()) }
/// Saves the budget: a number of characters within range, or None for no limit. Out of range is refused
/// (`skill.budgetInvalid`), never clamped.
pub(super) fn set_skills_budget(chars: Option<usize>) -> io::Result<SkillsBudgetSetting> {
    let budget = catalog::SkillsBudget::from_setting(chars).ok_or_else(|| err("budgetInvalid"))?;
    super::chat_storage::set_app_value(BUDGET_KEY, &budget.stored())?;
    Ok(budget_setting(budget))
}
/// An agent with only its own skills (tests and the lobby).
#[cfg(test)]
pub(super) fn agent_skills_in(root: &Path, agent: &str) -> io::Result<AgentSkills> { agent_skills_with(root, agent, &SkillContext::default()) }

/// What the department panel shows: its own skills (editable) and those of its assigned folders (read only),
/// resolved between them with no agent switches (each agent may still switch them off).
pub(super) fn department_skills_with(root: &Path, department: &str, folders: &[AssignedFolder]) -> io::Result<AgentSkills> {
    let mut sources = vec![read_source(&department_skills_dir(root, department)?, SkillOrigin::Department)?];
    sources.extend(folders.iter().map(folder_source));
    let skills = catalog::resolve(&sources, &HashSet::new());
    Ok(view(skills, sources.into_iter().flat_map(|s| s.problems).collect(), Some(0), 0, catalog::MAX_DEPARTMENT_SKILLS))
}

/// The resolved catalog used when a turn starts (the caller decides the budget and renders it).
pub(super) fn resolved_catalog_with(root: &Path, agent: &str, context: &SkillContext) -> io::Result<Vec<CatalogEntry>> {
    let sources = sources_for(root, agent, context)?;
    Ok(catalog::resolve(&sources, &disabled_set(&read_state(root, agent)?)))
}

pub(super) fn skill_count(root: &Path, owner: Owner) -> io::Result<usize> {
    let dir = owner.skills_dir(root)?;
    match fs::read_dir(&dir) {
        Ok(entries) => Ok(entries.filter_map(Result::ok).filter(|e| !e.file_name().to_string_lossy().starts_with('.') && real_dir(&e.path())).count()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(0),
        Err(e) => Err(e),
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Changes (only ever inside an agent's or a department's own skills folder)

/// Fields the user edits.
#[derive(Debug, Clone, serde::Deserialize)]
pub(super) struct SkillInput { pub name: String, pub description: String, pub body: String }

pub(super) fn create_in(root: &Path, owner: Owner, input: &SkillInput) -> io::Result<()> {
    let skill = catalog::clean_skill(&input.name, &input.description, &input.body).map_err(io::Error::other)?;
    if skill_count(root, owner)? >= owner.max_skills() { return Err(err("tooMany")); }
    let dir = skill_dir_of(root, owner, &skill.name)?;
    fs::create_dir_all(dir.parent().unwrap())?;
    // create_dir (not _all) fails when the name is already used, so two saves never merge into one folder.
    fs::create_dir(&dir).map_err(|e| if e.kind() == io::ErrorKind::AlreadyExists { err("nameTaken") } else { e })?;
    write_atomic(&dir.join(SKILL_FILE), catalog::render_skill_md(&skill).as_bytes()).inspect_err(|_| { let _ = fs::remove_dir_all(&dir); })
}

/// Saves changes to an existing skill, renaming its folder when the name changes. Front matter keys the app does not
/// edit (license, metadata…) and any extra files in the folder are kept. Returns the name it has now.
/// A hand-made SKILL.md whose content is longer than the editor allows is refused (`bodyTooLong`) rather than cut.
pub(super) fn update_in(root: &Path, owner: Owner, current: &str, input: &SkillInput) -> io::Result<String> {
    let mut skill = catalog::clean_skill(&input.name, &input.description, &input.body).map_err(io::Error::other)?;
    let old_dir = skill_dir_of(root, owner, current)?;
    if !real_dir(&old_dir) { return Err(err("notFound")); }
    skill.extra = fs::read_to_string(old_dir.join(SKILL_FILE)).ok().and_then(|t| catalog::parse_skill_md(&t).ok()).map(|s: SkillDoc| s.extra).unwrap_or_default();
    let dir = if skill.name != current {
        let new_dir = skill_dir_of(root, owner, &skill.name)?;
        if fs::symlink_metadata(&new_dir).is_ok() { return Err(err("nameTaken")); }
        fs::rename(&old_dir, &new_dir)?;
        // A switched-off skill stays switched off under its new name.
        if let Owner::Agent(agent) = owner { retarget_switches(root, &[agent.to_owned()], "agent", current, Some(&skill.name)); }
        new_dir
    } else { old_dir };
    write_atomic(&dir.join(SKILL_FILE), catalog::render_skill_md(&skill).as_bytes())?;
    Ok(skill.name)
}

/// Moves a whole skill folder (SKILL.md and every resource) to the app's trash. Switches are left alone.
pub(super) fn trash_skill_folder_of(root: &Path, owner: Owner, name: &str) -> io::Result<PathBuf> {
    let dir = skill_dir_of(root, owner, name)?;
    if !real_dir(&dir) { return Err(err("notFound")); }
    let trash = owner.trash_dir(root);
    fs::create_dir_all(&trash)?;
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or_default();
    let mut target = trash.join(format!("{name}-{stamp}"));
    let mut n = 1;
    while fs::symlink_metadata(&target).is_ok() { n += 1; target = trash.join(format!("{name}-{stamp}-{n}")); }
    fs::rename(&dir, &target)?;
    Ok(target)
}

/// Moves the skill folder to the app's trash (recoverable by hand). An agent forgets its switch for it.
pub(super) fn delete_in(root: &Path, owner: Owner, name: &str) -> io::Result<PathBuf> {
    let target = trash_skill_folder_of(root, owner, name)?;
    if let Owner::Agent(agent) = owner { retarget_switches(root, &[agent.to_owned()], "agent", name, None); }
    Ok(target)
}

/// Switches a skill of any origin on or off for this agent. By default every skill in its reach is on.
/// Only the agent's own skills.json is written, whatever the origin: a folder skill is never touched.
pub(super) fn set_skill_enabled_in(root: &Path, agent: &str, origin: &str, name: &str, enabled: bool) -> io::Result<()> {
    if !valid_origin_key(origin) || !catalog::valid_skill_name(name) { return Err(err("notFound")); }
    let mut state = read_state(root, agent)?;
    let switch = Switch { origin: origin.to_owned(), name: name.to_owned() };
    let present = state.disabled.contains(&switch);
    if enabled == !present { return Ok(()); }
    if enabled { state.disabled.retain(|s| s != &switch); } else { state.disabled.push(switch); }
    write_state(root, agent, &state)
}

/// How much a copy has written so far, checked against the limits per skill.
#[derive(Default)]
struct CopyCount { files: usize, bytes: u64 }

/// Copies a folder tree with every file in it (resources included), skipping links (which could point outside the
/// skill) and stopping at MAX_SKILL_FILES files or MAX_SKILL_BYTES bytes.
fn copy_tree(from: &Path, to: &Path, count: &mut CopyCount) -> io::Result<()> {
    fs::create_dir(to)?;
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        let meta = fs::symlink_metadata(entry.path())?;
        if is_link(&meta) { continue; }
        let target = to.join(entry.file_name());
        if meta.is_dir() { copy_tree(&entry.path(), &target, count)?; }
        else if meta.is_file() {
            count.files += 1;
            count.bytes += meta.len();
            if count.files > MAX_SKILL_FILES || count.bytes > MAX_SKILL_BYTES { return Err(err("copyTooLarge")); }
            fs::copy(entry.path(), &target)?;
        }
    }
    Ok(())
}

/// Copies every skill folder of `from` into `to` (duplicate agent), with the per-skill limits applied to each one.
fn copy_skills_dir(from: &Path, to: &Path) -> io::Result<()> {
    fs::create_dir(to)?;
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        let meta = fs::symlink_metadata(entry.path())?;
        if is_link(&meta) { continue; }
        let target = to.join(entry.file_name());
        if meta.is_dir() { copy_tree(&entry.path(), &target, &mut CopyCount::default())?; }
        else if meta.is_file() { fs::copy(entry.path(), &target)?; }
    }
    Ok(())
}

/// Gives another owner an independent copy of a skill (whole folder): agent to agent, agent to its department
/// ("promote") or department to agent. The copy is switched on; later changes are not synced.
pub(super) fn copy_between_in(root: &Path, from: Owner, name: &str, to: Owner) -> io::Result<()> {
    if from == to { return Err(err("sameAgent")); }
    let source = skill_dir_of(root, from, name)?;
    if !real_dir(&source) { return Err(err("notFound")); }
    let target = skill_dir_of(root, to, name)?;
    if fs::symlink_metadata(&target).is_ok() { return Err(err("targetNameTaken")); }
    if skill_count(root, to)? >= to.max_skills() { return Err(err("targetTooMany")); }
    fs::create_dir_all(target.parent().unwrap())?;
    copy_tree(&source, &target, &mut CopyCount::default()).inspect_err(|_| { let _ = fs::remove_dir_all(&target); })
}

/// Copies all of an agent's skills and switches to a new agent (duplicate agent). Switches of department and
/// folder skills only make sense in the same department, so they are kept only when `same_department`.
pub(super) fn copy_all_in(root: &Path, from: &str, to: &str, same_department: bool) -> io::Result<()> {
    let source = skills_dir(root, from)?;
    let target_folder = agent_folder_in(root, to)?;
    let result = (|| {
        if real_dir(&source) {
            fs::create_dir_all(&target_folder)?;
            copy_skills_dir(&source, &target_folder.join("skills"))?;
        }
        let mut state = read_state(root, from)?;
        if !same_department { state.disabled.retain(|s| s.origin == "agent"); }
        if !state.disabled.is_empty() { write_state(root, to, &state)?; }
        Ok(())
    })();
    if result.is_err() { let _ = fs::remove_dir_all(&target_folder); }
    result
}

// Short names kept for the agent's own skills (tests and other modules use them).
#[cfg_attr(not(test), allow(dead_code))]
pub(super) fn create_skill_in(root: &Path, agent: &str, input: &SkillInput) -> io::Result<()> { create_in(root, Owner::Agent(agent), input) }
#[cfg(test)]
pub(super) fn update_skill_in(root: &Path, agent: &str, current: &str, input: &SkillInput) -> io::Result<()> { update_in(root, Owner::Agent(agent), current, input).map(|_| ()) }
#[cfg(test)]
pub(super) fn delete_skill_in(root: &Path, agent: &str, name: &str) -> io::Result<PathBuf> { delete_in(root, Owner::Agent(agent), name) }
#[cfg(test)]
pub(super) fn copy_skill_in(root: &Path, from: &str, name: &str, to: &str) -> io::Result<()> { copy_between_in(root, Owner::Agent(from), name, Owner::Agent(to)) }

// ---------------------------------------------------------------------------------------------------------------
// Entry points for the HTTP and desktop commands: the agent or department must exist in the database.

/// The agent's department and that department's assigned folders, from the database.
fn agent_context(agent: &str) -> io::Result<SkillContext> {
    let found = super::chat_storage::list_agents()?.into_iter().find(|a| a.id == agent).ok_or_else(|| err("agentNotFound"))?;
    let Some(department) = found.department_id else { return Ok(SkillContext::default()) };
    let folders = super::chat_storage::list_department_folders(&department).map(|list| list.into_iter().map(|f| AssignedFolder { id: f.id, path: f.path }).collect()).unwrap_or_else(|e| {
        eprintln!("[sheansuke] No se pudieron leer las carpetas del departamento {department}: {e}");
        Vec::new()
    });
    Ok(SkillContext { department: Some(department), folders })
}
/// A department's assigned folders and the ids of its agents (whose switches follow renames and deletes).
fn department_context(department: &str) -> io::Result<(Vec<AssignedFolder>, Vec<String>)> {
    if !valid_agent_id(department) || !super::chat_storage::list_departments()?.iter().any(|d| d.id == department) { return Err(err("departmentNotFound")); }
    let folders = super::chat_storage::list_department_folders(department)?.into_iter().map(|f| AssignedFolder { id: f.id, path: f.path }).collect();
    let agents = super::chat_storage::list_agents()?.into_iter().filter(|a| a.department_id.as_deref() == Some(department)).map(|a| a.id).collect();
    Ok((folders, agents))
}

pub(super) fn existing(agent: &str) -> io::Result<PathBuf> {
    if !super::chat_storage::agent_exists(agent)? { return Err(err("agentNotFound")); }
    super::chat_storage::app_root()
}
/// The app folder, once the owner is known to exist.
pub(super) fn existing_owner(owner: Owner) -> io::Result<PathBuf> {
    match owner { Owner::Agent(agent) => existing(agent), Owner::Department(department) => { department_context(department)?; super::chat_storage::app_root() } }
}
/// The fresh view of an owner after a change.
pub(super) fn owner_skills_in(root: &Path, owner: Owner) -> io::Result<AgentSkills> {
    match owner {
        Owner::Agent(agent) => agent_skills_planned(root, agent, &agent_context(agent)?, skills_budget()),
        Owner::Department(department) => department_skills_with(root, department, &department_context(department)?.0),
    }
}

pub(super) fn agent_skills(agent: &str) -> io::Result<AgentSkills> { owner_skills_in(&existing(agent)?, Owner::Agent(agent)) }
pub(super) fn department_skills(department: &str) -> io::Result<AgentSkills> { owner_skills_in(&existing_owner(Owner::Department(department))?, Owner::Department(department)) }

pub(super) fn create_skill_of(owner: Owner, input: &SkillInput) -> io::Result<AgentSkills> { let root = existing_owner(owner)?; create_in(&root, owner, input)?; owner_skills_in(&root, owner) }
pub(super) fn update_skill_of(owner: Owner, current: &str, input: &SkillInput) -> io::Result<AgentSkills> {
    let root = existing_owner(owner)?;
    let name = update_in(&root, owner, current, input)?;
    if let Owner::Department(department) = owner { if name != current { retarget_switches(&root, &department_context(department)?.1, "department", current, Some(&name)); } }
    owner_skills_in(&root, owner)
}
pub(super) fn delete_skill_of(owner: Owner, name: &str) -> io::Result<AgentSkills> {
    let root = existing_owner(owner)?;
    delete_in(&root, owner, name)?;
    if let Owner::Department(department) = owner { retarget_switches(&root, &department_context(department)?.1, "department", name, None); }
    owner_skills_in(&root, owner)
}
pub(super) fn create_skill(agent: &str, input: &SkillInput) -> io::Result<AgentSkills> { create_skill_of(Owner::Agent(agent), input) }
pub(super) fn update_skill(agent: &str, current: &str, input: &SkillInput) -> io::Result<AgentSkills> { update_skill_of(Owner::Agent(agent), current, input) }
pub(super) fn delete_skill(agent: &str, name: &str) -> io::Result<AgentSkills> { delete_skill_of(Owner::Agent(agent), name) }
pub(super) fn set_skill_enabled(agent: &str, origin: &str, name: &str, enabled: bool) -> io::Result<AgentSkills> { let root = existing(agent)?; set_skill_enabled_in(&root, agent, origin, name, enabled)?; agent_skills(agent) }
/// Agent to agent.
pub(super) fn copy_skill(agent: &str, name: &str, target: &str) -> io::Result<AgentSkills> {
    let root = existing(agent)?;
    if !super::chat_storage::agent_exists(target)? { return Err(err("targetNotFound")); }
    copy_between_in(&root, Owner::Agent(agent), name, Owner::Agent(target))?;
    agent_skills(agent)
}
/// "Promote to department skill": a copy of the agent's skill in its department's folder. The agent keeps its own
/// copy, which still wins for this agent until it is deleted or switched off.
pub(super) fn promote_skill(agent: &str, name: &str) -> io::Result<AgentSkills> {
    let root = existing(agent)?;
    let department = agent_context(agent)?.department.ok_or_else(|| err("noDepartment"))?;
    copy_between_in(&root, Owner::Agent(agent), name, Owner::Department(&department))?;
    agent_skills(agent)
}
/// "Copy to agent" from the department panel.
pub(super) fn copy_department_skill(department: &str, name: &str, target: &str) -> io::Result<AgentSkills> {
    let root = existing_owner(Owner::Department(department))?;
    if !super::chat_storage::agent_exists(target)? { return Err(err("targetNotFound")); }
    copy_between_in(&root, Owner::Department(department), name, Owner::Agent(target))?;
    department_skills(department)
}
/// The catalog used when a turn starts: own, department and assigned folder skills. A place that cannot be read
/// must not block the agent: the turn runs with what could be read and the problem is logged (the panel shows it).
pub(super) fn catalog_for_turn(agent: &str) -> Vec<CatalogEntry> {
    let context = agent_context(agent).unwrap_or_else(|e| { eprintln!("[sheansuke] No se pudo leer el departamento del agente {agent}: {e}"); SkillContext::default() });
    match super::chat_storage::app_root().and_then(|root| resolved_catalog_with(&root, agent, &context)) {
        Ok(catalog) => catalog,
        Err(e) => { eprintln!("[sheansuke] No se pudieron leer las skills del agente {agent}: {e}"); Vec::new() }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use catalog::{Delivery, SkillStatus};

    struct Root(PathBuf);
    impl Drop for Root { fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); } }
    fn root() -> Root { let p = std::env::temp_dir().join(format!("sheansuke-skills-{}", uuid::Uuid::new_v4())); fs::create_dir_all(&p).unwrap(); Root(p) }
    fn input(name: &str, description: &str, body: &str) -> SkillInput { SkillInput { name: name.into(), description: description.into(), body: body.into() } }
    fn code(r: io::Result<impl std::fmt::Debug>) -> String { r.unwrap_err().to_string() }
    fn names(root: &Path, agent: &str) -> Vec<String> { agent_skills_in(root, agent).unwrap().skills.into_iter().map(|s| s.name).collect() }

    #[test]
    fn create_read_update_and_delete_a_skill() {
        let r = root();
        let root = r.0.as_path();
        assert!(agent_skills_in(root, "ana").unwrap().skills.is_empty(), "an agent without a folder has no skills");
        create_skill_in(root, "ana", &input("review", "Reviews code. Use on pull requests.", "1. Read the diff\n2. Comment")).unwrap();
        let file = root.join("agents/ana/skills/review/SKILL.md");
        let text = fs::read_to_string(&file).unwrap();
        assert!(text.starts_with("---\nname: review\ndescription: \"Reviews code. Use on pull requests.\"\n---\n\n1. Read the diff"), "a standard SKILL.md: {text}");
        let listed = agent_skills_in(root, "ana").unwrap();
        assert_eq!(listed.skills.len(), 1);
        let skill = &listed.skills[0];
        assert_eq!((skill.status, skill.delivery, skill.origin_key.as_str(), skill.body.as_deref()), (SkillStatus::Active, Some(Delivery::Full), "agent", Some("1. Read the diff\n2. Comment")));
        assert_eq!(code(create_skill_in(root, "ana", &input("review", "d", "b"))), "skill.nameTaken");
        assert_eq!(code(create_skill_in(root, "ana", &input("Review Code", "d", "b"))), "skill.invalidName");

        // A key the app does not edit, added by hand, survives an edit and a rename; so does an extra file.
        fs::write(&file, text.replace("---\n\n", "license: MIT\n---\n\n")).unwrap();
        fs::write(root.join("agents/ana/skills/review/notes.md"), "extra").unwrap();
        set_skill_enabled_in(root, "ana", "agent", "review", false).unwrap();
        update_skill_in(root, "ana", "review", &input("code-review", "Reviews code.", "New body")).unwrap();
        assert!(!root.join("agents/ana/skills/review").exists());
        let renamed = fs::read_to_string(root.join("agents/ana/skills/code-review/SKILL.md")).unwrap();
        assert!(renamed.contains("name: code-review") && renamed.contains("license: MIT") && renamed.ends_with("New body\n"));
        assert!(root.join("agents/ana/skills/code-review/notes.md").exists());
        assert_eq!(agent_skills_in(root, "ana").unwrap().skills[0].status, SkillStatus::Disabled, "the switch follows the rename");
        assert_eq!(code(update_skill_in(root, "ana", "missing", &input("x", "d", "b"))), "skill.notFound");
        create_skill_in(root, "ana", &input("other", "d", "b")).unwrap();
        assert_eq!(code(update_skill_in(root, "ana", "other", &input("code-review", "d", "b"))), "skill.nameTaken");
        assert_eq!(code(update_skill_in(root, "ana", "other", &input("other", "", "b"))), "skill.descriptionRequired");

        let trashed = delete_skill_in(root, "ana", "code-review").unwrap();
        assert!(trashed.join("SKILL.md").exists() && trashed.starts_with(root.join("trash/agent-skills/ana")), "deleted skills can be recovered");
        assert_eq!(names(root, "ana"), ["other"]);
        assert!(read_state(root, "ana").unwrap().disabled.is_empty(), "the switch of a deleted skill is forgotten");
        assert_eq!(code(delete_skill_in(root, "ana", "code-review")), "skill.notFound");
    }

    #[test]
    fn unsafe_names_and_ids_never_become_paths() {
        let r = root();
        for agent in ["..", "../x", "a/b", "a\\b", "", "C:"] { assert_eq!(code(agent_folder_in(&r.0, agent)), "skill.agentNotFound"); }
        for name in ["..", "../../x", "a\\b", "CON.."] { assert!(delete_skill_in(&r.0, "ana", name).is_err()); }
        assert_eq!(code(set_skill_enabled_in(&r.0, "ana", "folder:../x", "a", false)), "skill.notFound");
        assert_eq!(code(set_skill_enabled_in(&r.0, "ana", "elsewhere", "a", false)), "skill.notFound");
        assert!(set_skill_enabled_in(&r.0, "ana", "folder:f1", "lint", false).is_ok(), "switches for B.3 origins are accepted");
    }

    #[test]
    fn hand_made_and_broken_folders_are_reported_not_fatal() {
        let r = root();
        let dir = r.0.join("agents/ana/skills");
        for (folder, text) in [("good", "---\nname: good\ndescription: ok\n---\nbody"), ("wrong", "---\nname: other\ndescription: d\n---\n"), ("plain", "no front matter")] {
            fs::create_dir_all(dir.join(folder)).unwrap();
            fs::write(dir.join(folder).join("SKILL.md"), text).unwrap();
        }
        fs::create_dir_all(dir.join("empty")).unwrap();
        fs::create_dir_all(dir.join(".hidden")).unwrap();
        fs::write(dir.join("loose.md"), "x").unwrap();
        let listed = agent_skills_in(&r.0, "ana").unwrap();
        assert_eq!(listed.skills.iter().map(|s| s.name.as_str()).collect::<Vec<_>>(), ["good"]);
        let problems: Vec<(&str, &str)> = listed.problems.iter().map(|p| (p.folder.as_str(), p.code.as_str())).collect();
        assert_eq!(problems, [("empty", "skill.missingSkillFile"), ("plain", "skill.missingFrontMatter"), ("wrong", "skill.nameMismatch")]);
        fs::write(r.0.join("agents/ana/skills.json"), "{ not json").unwrap();
        assert_eq!(agent_skills_in(&r.0, "ana").unwrap().skills[0].status, SkillStatus::Active, "a damaged switch file does not hide skills");
    }

    #[test]
    fn an_agent_keeps_at_most_the_limit() {
        let r = root();
        for i in 0..catalog::MAX_AGENT_SKILLS { create_skill_in(&r.0, "ana", &input(&format!("s{i}"), "d", "b")).unwrap(); }
        assert_eq!(code(create_skill_in(&r.0, "ana", &input("one-more", "d", "b"))), "skill.tooMany");
        create_skill_in(&r.0, "beto", &input("one-more", "d", "b")).unwrap();
        assert_eq!(code(copy_skill_in(&r.0, "beto", "one-more", "ana")), "skill.targetTooMany");
    }

    #[test]
    fn copies_are_independent() {
        let r = root();
        let root = r.0.as_path();
        create_skill_in(root, "ana", &input("review", "Reviews.", "Original")).unwrap();
        fs::write(root.join("agents/ana/skills/review/checklist.md"), "- [ ] tests").unwrap();
        copy_skill_in(root, "ana", "review", "beto").unwrap();
        assert!(root.join("agents/beto/skills/review/checklist.md").exists(), "the whole skill folder is copied");
        update_skill_in(root, "beto", "review", &input("review", "Reviews.", "Changed in beto")).unwrap();
        let ana = agent_skills_in(root, "ana").unwrap();
        assert_eq!(ana.skills[0].body.as_deref(), Some("Original"), "editing the copy leaves the original alone");
        assert_eq!(code(copy_skill_in(root, "ana", "review", "beto")), "skill.targetNameTaken");
        assert_eq!(code(copy_skill_in(root, "ana", "review", "ana")), "skill.sameAgent");
        assert_eq!(code(copy_skill_in(root, "ana", "missing", "beto")), "skill.notFound");
    }

    #[test]
    fn duplicating_an_agent_copies_its_skills_and_switches() {
        let r = root();
        let root = r.0.as_path();
        create_skill_in(root, "ana", &input("a-one", "d", "1")).unwrap();
        create_skill_in(root, "ana", &input("b-two", "d", "2")).unwrap();
        set_skill_enabled_in(root, "ana", "agent", "b-two", false).unwrap();
        set_skill_enabled_in(root, "ana", "department", "dept-skill", false).unwrap();
        copy_all_in(root, "ana", "twin", true).unwrap();
        assert_eq!(names(root, "twin"), ["a-one", "b-two"]);
        assert_eq!(read_state(root, "twin").unwrap().disabled.len(), 2);
        copy_all_in(root, "ana", "far", false).unwrap();
        assert_eq!(read_state(root, "far").unwrap().disabled, vec![Switch { origin: "agent".into(), name: "b-two".into() }], "department switches stay behind when the copy goes elsewhere");
        delete_skill_in(root, "twin", "a-one").unwrap();
        assert_eq!(names(root, "ana"), ["a-one", "b-two"], "the original keeps its skills");
        copy_all_in(root, "nobody", "empty", true).unwrap();
        assert!(names(root, "empty").is_empty(), "an agent without skills duplicates to one without skills");
    }

    /// A skill with resources like the ones published for Claude Code / Codex: scripts, references, assets, a nested
    /// folder and a binary file.
    fn skill_with_resources(root: &Path, agent: &str, name: &str) {
        create_skill_in(root, agent, &input(name, "Fills PDF forms.", "Run scripts/fill.py; read references/api.md")).unwrap();
        let dir = root.join("agents").join(agent).join("skills").join(name);
        for (path, bytes) in [("scripts/fill.py", b"print('x')".to_vec()), ("references/api.md", b"# API".to_vec()), ("assets/logo.png", vec![0x89, b'P', b'N', b'G', 0, 255]), ("assets/fonts/a/b.ttf", vec![1; 2048])] {
            let file = dir.join(path);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(file, bytes).unwrap();
        }
    }
    fn tree(dir: &Path) -> Vec<(String, Vec<u8>)> {
        list_files(dir).list.iter().map(|f| (f.path.clone(), fs::read(dir.join(&f.path)).unwrap())).collect()
    }

    #[test]
    fn resources_are_listed_and_flagged() {
        let r = root();
        skill_with_resources(&r.0, "ana", "pdf");
        let listed = agent_skills_in(&r.0, "ana").unwrap();
        let files = &listed.skills[0].files;
        let paths: Vec<&str> = files.list.iter().map(|f| f.path.as_str()).collect();
        assert_eq!(paths, ["SKILL.md", "assets/fonts/a/b.ttf", "assets/logo.png", "references/api.md", "scripts/fill.py"]);
        assert_eq!(files.list[1].bytes, 2048);
        assert!(files.has_executables() && files.list.iter().filter(|f| f.executable).count() == 1);
        assert_eq!(files.resource_count(), 4);
    }

    #[test]
    fn copy_duplicate_rename_and_trash_keep_every_resource() {
        let r = root();
        let root = r.0.as_path();
        skill_with_resources(root, "ana", "pdf");
        let original = tree(&root.join("agents/ana/skills/pdf"));
        assert_eq!(original.len(), 5);
        copy_skill_in(root, "ana", "pdf", "beto").unwrap();
        assert_eq!(tree(&root.join("agents/beto/skills/pdf")), original, "copy to another agent: same files, same bytes");
        copy_all_in(root, "ana", "twin", true).unwrap();
        assert_eq!(tree(&root.join("agents/twin/skills/pdf")), original, "duplicate agent");
        update_skill_in(root, "twin", "pdf", &input("pdf-forms", "Fills PDF forms.", "New body")).unwrap();
        let renamed = tree(&root.join("agents/twin/skills/pdf-forms"));
        assert_eq!(renamed[1..], original[1..], "editing or renaming keeps the resources");
        let trashed = delete_skill_in(root, "beto", "pdf").unwrap();
        assert_eq!(tree(&trashed), original, "the trash gets the whole folder");
    }

    #[test]
    fn copies_stop_at_the_size_limits() {
        let r = root();
        let root = r.0.as_path();
        create_skill_in(root, "ana", &input("many", "d", "b")).unwrap();
        for i in 0..MAX_SKILL_FILES { fs::write(root.join(format!("agents/ana/skills/many/f{i}.txt")), "x").unwrap(); }
        assert_eq!(code(copy_skill_in(root, "ana", "many", "beto")), "skill.copyTooLarge");
        assert!(!root.join("agents/beto/skills/many").exists(), "a failed copy leaves nothing behind");
    }

    // ----- Phase B.3: department and assigned folder skills -----

    fn write_skill(dir: &Path, name: &str, description: &str, body: &str) {
        fs::create_dir_all(dir.join(name)).unwrap();
        fs::write(dir.join(name).join("SKILL.md"), format!("---\nname: {name}\ndescription: {description}\n---\n{body}")).unwrap();
    }
    /// An assigned folder outside the app folder, with `.agents/skills` inside.
    fn assigned(root: &Path, id: &str) -> (AssignedFolder, PathBuf) {
        let path = root.join("user-folders").join(id);
        let skills = path.join(".agents").join("skills");
        fs::create_dir_all(&skills).unwrap();
        (AssignedFolder { id: id.into(), path: path.to_string_lossy().into_owned() }, skills)
    }
    /// Every file and its bytes under a folder, to prove nothing was written there.
    fn snapshot(dir: &Path) -> Vec<(PathBuf, Vec<u8>)> {
        let mut out = Vec::new();
        fn walk(dir: &Path, out: &mut Vec<(PathBuf, Vec<u8>)>) {
            let mut entries: Vec<_> = fs::read_dir(dir).unwrap().map(|e| e.unwrap().path()).collect();
            entries.sort();
            for path in entries { if path.is_dir() { out.push((path.clone(), Vec::new())); walk(&path, out) } else { out.push((path.clone(), fs::read(&path).unwrap())) } }
        }
        walk(dir, &mut out);
        out
    }
    fn context(department: &str, folders: &[&AssignedFolder]) -> SkillContext { SkillContext { department: Some(department.into()), folders: folders.iter().map(|f| (*f).clone()).collect() } }
    fn entry<'a>(view: &'a AgentSkills, name: &str, origin: &str) -> &'a CatalogEntry { view.skills.iter().find(|e| e.name == name && e.origin_key == origin).unwrap_or_else(|| panic!("{name} from {origin}")) }

    #[test]
    fn three_sources_resolve_by_priority_and_switches() {
        let r = root();
        let root = r.0.as_path();
        create_skill_in(root, "ana", &input("style", "Mine.", "A")).unwrap();
        create_in(root, Owner::Department("lab"), &input("style", "Department style.", "D")).unwrap();
        create_in(root, Owner::Department("lab"), &input("deploy", "Department deploy.", "D2")).unwrap();
        let (f1, f1_skills) = assigned(root, "f1");
        let (f2, f2_skills) = assigned(root, "f2");
        write_skill(&f1_skills, "deploy", "Folder deploy.", "F1");
        write_skill(&f1_skills, "lint", "Folder lint.", "L1");
        write_skill(&f2_skills, "lint", "Second folder lint.", "L2");
        let ctx = context("lab", &[&f1, &f2]);
        let view = agent_skills_with(root, "ana", &ctx).unwrap();
        assert_eq!(entry(&view, "style", "agent").status, SkillStatus::Active, "agent beats department");
        assert_eq!(entry(&view, "style", "department").shadowed_by.as_deref(), Some("agent"));
        assert_eq!(entry(&view, "deploy", "department").status, SkillStatus::Active, "department beats folders");
        assert_eq!(entry(&view, "deploy", "folder:f1").shadowed_by.as_deref(), Some("department"));
        assert_eq!(entry(&view, "lint", "folder:f1").status, SkillStatus::Active, "the first assigned folder beats the second");
        assert_eq!(entry(&view, "lint", "folder:f2").shadowed_by.as_deref(), Some("folder:f1"));
        assert!(matches!(&entry(&view, "lint", "folder:f1").origin, SkillOrigin::Folder { path, .. } if path == &f1.path), "the folder path reaches the UI");
        assert!(view.skills.iter().filter(|e| e.status == SkillStatus::Active).all(|e| e.delivery == Some(Delivery::Full)));

        // Switching off the winners lets the next one through, origin by origin.
        set_skill_enabled_in(root, "ana", "agent", "style", false).unwrap();
        set_skill_enabled_in(root, "ana", "department", "deploy", false).unwrap();
        set_skill_enabled_in(root, "ana", "folder:f1", "lint", false).unwrap();
        let view = agent_skills_with(root, "ana", &ctx).unwrap();
        assert_eq!(entry(&view, "style", "department").status, SkillStatus::Active);
        assert_eq!(entry(&view, "deploy", "folder:f1").status, SkillStatus::Active);
        assert_eq!(entry(&view, "lint", "folder:f2").status, SkillStatus::Active);
        assert_eq!(entry(&view, "lint", "folder:f1").status, SkillStatus::Disabled);

        // What the turn receives is the same resolution.
        let turn = resolved_catalog_with(root, "ana", &ctx).unwrap();
        let text = catalog::skills_prompt_within(&turn, catalog::SKILLS_PROMPT_BUDGET).unwrap();
        assert!(text.contains("origin=\"department\">\nD\n") && text.contains("origin=\"folder:f1\">\nF1") && text.contains("origin=\"folder:f2\">\nL2"), "{text}");
        assert!(!text.contains("\nA\n") && !text.contains("L1"), "switched-off skills are not sent");

        // A lobby agent (no department) only sees its own skills.
        assert!(agent_skills_with(root, "ana", &SkillContext::default()).unwrap().skills.iter().all(|e| e.origin_key == "agent"));
    }

    #[test]
    fn missing_folders_and_broken_skill_files_never_break_the_catalog() {
        let r = root();
        let root = r.0.as_path();
        create_in(root, Owner::Department("lab"), &input("ok", "Fine.", "x")).unwrap();
        let (good, skills) = assigned(root, "good");
        write_skill(&skills, "valid", "Valid.", "v");
        fs::create_dir_all(skills.join("no-file")).unwrap();
        fs::create_dir_all(skills.join("bad")).unwrap();
        fs::write(skills.join("bad/SKILL.md"), "no front matter").unwrap();
        fs::create_dir_all(skills.join("huge")).unwrap();
        fs::write(skills.join("huge/SKILL.md"), format!("---\nname: huge\ndescription: d\n---\n{}", "x".repeat(MAX_SKILL_FILE_BYTES as usize))).unwrap();
        fs::create_dir_all(skills.join("binary")).unwrap();
        fs::write(skills.join("binary/SKILL.md"), [0xff, 0xfe, 0]).unwrap();
        let gone = AssignedFolder { id: "gone".into(), path: root.join("user-folders/deleted").to_string_lossy().into_owned() };
        let relative = AssignedFolder { id: "rel".into(), path: "relative/path".into() };
        let (file_instead, _) = assigned(root, "weird");
        fs::remove_dir_all(Path::new(&file_instead.path).join(".agents")).unwrap();
        fs::write(Path::new(&file_instead.path).join(".agents"), "not a folder").unwrap();
        let (empty, _) = assigned(root, "empty");
        fs::remove_dir_all(Path::new(&empty.path).join(".agents")).unwrap();

        let view = agent_skills_with(root, "ana", &context("lab", &[&gone, &good, &relative, &file_instead, &empty])).unwrap();
        let names: Vec<&str> = view.skills.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, ["ok", "valid"], "valid skills still arrive");
        let problems: Vec<(&str, &str)> = view.problems.iter().map(|p| (p.origin.as_str(), p.code.as_str())).collect();
        for expected in [("folder:gone", "skill.folderMissing"), ("folder:rel", "skill.folderMissing"), ("folder:weird", "skill.folderNotDirectory"),
            ("folder:good", "skill.missingSkillFile"), ("folder:good", "skill.missingFrontMatter"), ("folder:good", "skill.fileTooLarge"), ("folder:good", "skill.notUtf8")] {
            assert!(problems.contains(&expected), "{expected:?} in {problems:?}");
        }
        assert!(!problems.iter().any(|(o, _)| *o == "folder:empty"), "a folder without .agents/skills simply has no skills");
        assert!(view.problems.iter().any(|p| p.code == "skill.folderMissing" && p.folder == gone.path), "the missing path is shown");
        // The turn still runs with what could be read.
        assert_eq!(resolved_catalog_with(root, "ana", &context("lab", &[&gone, &good])).unwrap().len(), 2);
    }

    #[test]
    fn a_huge_assigned_folder_is_capped() {
        let r = root();
        let (folder, skills) = assigned(&r.0, "big");
        for i in 0..catalog::MAX_SOURCE_SKILLS + 7 { write_skill(&skills, &format!("s{i:03}"), "d", "b"); }
        let view = agent_skills_with(&r.0, "ana", &context("lab", &[&folder])).unwrap();
        assert_eq!(view.skills.len(), catalog::MAX_SOURCE_SKILLS);
        assert_eq!(view.skills.last().unwrap().name, format!("s{:03}", catalog::MAX_SOURCE_SKILLS - 1), "the first ones by name are kept");
        let limit = view.problems.iter().find(|p| p.code == "skill.sourceLimit").unwrap();
        assert_eq!((limit.origin.as_str(), limit.folder.as_str()), ("folder:big", "s050 (+6)"));
        let mut turn = resolved_catalog_with(&r.0, "ana", &context("lab", &[&folder])).unwrap();
        assert!(catalog::plan_delivery(&mut turn, catalog::SKILLS_PROMPT_BUDGET) <= catalog::SKILLS_PROMPT_BUDGET, "the budget still holds");
    }

    #[test]
    fn assigned_folders_are_read_only() {
        let r = root();
        let root = r.0.as_path();
        let (folder, skills) = assigned(root, "f1");
        write_skill(&skills, "lint", "Lints.", "Run the linter.");
        fs::create_dir_all(skills.join("lint/scripts")).unwrap();
        fs::write(skills.join("lint/scripts/run.sh"), "echo hi").unwrap();
        let base = Path::new(&folder.path);
        let before = snapshot(base);
        let ctx = context("lab", &[&folder]);
        // Every read and every switch, on and off.
        agent_skills_with(root, "ana", &ctx).unwrap();
        department_skills_with(root, "lab", &ctx.folders).unwrap();
        set_skill_enabled_in(root, "ana", "folder:f1", "lint", false).unwrap();
        set_skill_enabled_in(root, "ana", "folder:f1", "lint", true).unwrap();
        resolved_catalog_with(root, "ana", &ctx).unwrap();
        // Same-name skills created, edited and deleted by the app go to the app's folders only.
        create_in(root, Owner::Department("lab"), &input("lint", "Dept lint.", "x")).unwrap();
        update_in(root, Owner::Department("lab"), "lint", &input("lint", "Dept lint 2.", "y")).unwrap();
        delete_in(root, Owner::Department("lab"), "lint").unwrap();
        create_skill_in(root, "ana", &input("lint", "Mine.", "z")).unwrap();
        delete_skill_in(root, "ana", "lint").unwrap();
        assert_eq!(snapshot(base), before, "nothing in the assigned folder changed");
        // There is no owner for a folder: names and ids that try to reach it are refused.
        for bad in ["../user-folders/f1", "..", "f1/../../x"] {
            assert!(create_in(root, Owner::Department(bad), &input("x", "d", "b")).is_err());
            assert!(delete_in(root, Owner::Department(bad), "lint").is_err());
        }
        assert!(!root.join("departments").exists() || !snapshot(&root.join("departments")).iter().any(|(p, _)| p.starts_with(base)));
    }

    #[test]
    fn department_skills_crud_matches_agent_skills() {
        let r = root();
        let root = r.0.as_path();
        let lab = Owner::Department("lab");
        create_in(root, lab, &input("review", "Reviews code.", "Steps")).unwrap();
        let file = root.join("departments/lab/.agents/skills/review/SKILL.md");
        assert!(fs::read_to_string(&file).unwrap().starts_with("---\nname: review\n"), "standard SKILL.md in the department folder");
        assert_eq!(code(create_in(root, lab, &input("review", "d", "b"))), "skill.nameTaken");
        fs::write(file.parent().unwrap().join("notes.md"), "extra").unwrap();
        assert_eq!(update_in(root, lab, "review", &input("code-review", "Reviews.", "New")).unwrap(), "code-review");
        assert!(root.join("departments/lab/.agents/skills/code-review/notes.md").exists(), "resources survive a rename");
        let view = department_skills_with(root, "lab", &[]).unwrap();
        assert_eq!((view.skills.len(), view.skills[0].origin_key.as_str(), view.skills[0].body.as_deref(), view.budget), (1, "department", Some("New"), Some(0)));
        let trashed = delete_in(root, lab, "code-review").unwrap();
        assert!(trashed.starts_with(root.join("trash/department-skills/lab")) && trashed.join("notes.md").exists(), "deleted to the app trash with its files");
        assert!(department_skills_with(root, "lab", &[]).unwrap().skills.is_empty());
        for i in 0..catalog::MAX_DEPARTMENT_SKILLS { create_in(root, lab, &input(&format!("s{i}"), "d", "b")).unwrap(); }
        assert_eq!(code(create_in(root, lab, &input("one-more", "d", "b"))), "skill.tooMany");
        // A hand-made skill longer than the editor allows is never cut by a save.
        let long = root.join("departments/lab/.agents/skills/s0/SKILL.md");
        fs::write(&long, format!("---\nname: s0\ndescription: d\n---\n{}", "x".repeat(catalog::MAX_SKILL_BODY + 10))).unwrap();
        assert!(department_skills_with(root, "lab", &[]).unwrap().skills.iter().find(|e| e.name == "s0").unwrap().body_truncated);
        assert_eq!(code(update_in(root, lab, "s0", &input("s0", "d", &"x".repeat(catalog::MAX_SKILL_BODY + 10)))), "skill.bodyTooLong");
    }

    #[test]
    fn promote_and_copy_between_agent_and_department() {
        let r = root();
        let root = r.0.as_path();
        let lab = Owner::Department("lab");
        skill_with_resources(root, "ana", "pdf");
        copy_between_in(root, Owner::Agent("ana"), "pdf", lab).unwrap();
        let original = tree(&root.join("agents/ana/skills/pdf"));
        assert_eq!(tree(&root.join("departments/lab/.agents/skills/pdf")), original, "promoted with every resource");
        let view = agent_skills_with(root, "ana", &context("lab", &[])).unwrap();
        assert_eq!(entry(&view, "pdf", "department").shadowed_by.as_deref(), Some("agent"), "the agent's own copy still wins for it");
        assert_eq!(code(copy_between_in(root, Owner::Agent("ana"), "pdf", lab)), "skill.targetNameTaken");
        copy_between_in(root, lab, "pdf", Owner::Agent("beto")).unwrap();
        assert_eq!(tree(&root.join("agents/beto/skills/pdf")), original, "copy to agent");
        assert_eq!(code(copy_between_in(root, lab, "pdf", lab)), "skill.sameAgent");
        assert_eq!(code(copy_between_in(root, lab, "missing", Owner::Agent("beto"))), "skill.notFound");
    }

    #[test]
    fn department_renames_and_deletes_carry_the_agents_switches() {
        let r = root();
        let root = r.0.as_path();
        create_in(root, Owner::Department("lab"), &input("style", "d", "b")).unwrap();
        set_skill_enabled_in(root, "ana", "department", "style", false).unwrap();
        set_skill_enabled_in(root, "ana", "agent", "style", false).unwrap();
        let agents = vec!["ana".to_owned(), "nobody".to_owned()];
        update_in(root, Owner::Department("lab"), "style", &input("house-style", "d", "b")).unwrap();
        retarget_switches(root, &agents, "department", "style", Some("house-style"));
        let state = read_state(root, "ana").unwrap();
        assert!(state.disabled.contains(&Switch { origin: "department".into(), name: "house-style".into() }));
        assert!(state.disabled.contains(&Switch { origin: "agent".into(), name: "style".into() }), "only the department switch follows");
        assert!(!root.join("agents/nobody").exists(), "agents without switches get no file");
        retarget_switches(root, &agents, "department", "house-style", None);
        assert_eq!(read_state(root, "ana").unwrap().disabled, vec![Switch { origin: "agent".into(), name: "style".into() }]);
    }

    #[test]
    fn the_view_reports_the_plan_for_the_chosen_budget() {
        let r = root();
        let root = r.0.as_path();
        for name in ["a", "b", "c"] { create_skill_in(root, "ana", &input(name, "Does things.", &"x".repeat(3_000))).unwrap(); }
        let ctx = SkillContext::default();
        let view = |budget| agent_skills_planned(root, "ana", &ctx, budget).unwrap();
        let count = |v: &AgentSkills, d| v.skills.iter().filter(|s| s.delivery == Some(d)).count();

        let default = view(catalog::SkillsBudget::default());
        assert_eq!((default.budget, count(&default, Delivery::Full)), (Some(16_000), 3));
        assert!(default.used > 9_000 && default.used <= 16_000, "{}", default.used);

        let small = view(catalog::SkillsBudget::Chars(4_000));
        assert_eq!((small.budget, count(&small, Delivery::Full), count(&small, Delivery::CatalogOnly)), (Some(4_000), 1, 2));
        assert!(small.used <= 4_000);

        let tiny = view(catalog::SkillsBudget::Chars(1_000));
        assert_eq!((count(&tiny, Delivery::Full), count(&tiny, Delivery::CatalogOnly)), (0, 3), "a skill of 3,000 characters cannot fit in 1,000, but its name does");
        let unlimited = view(catalog::SkillsBudget::Unlimited);
        assert_eq!((unlimited.budget, count(&unlimited, Delivery::Full)), (None, 3), "null means no limit");
        assert_eq!(unlimited.used, default.used, "what is sent does not change when everything already fits");
        assert!(serde_json::to_string(&unlimited).unwrap().contains("\"budget\":null"));
    }

    #[test]
    fn the_budget_setting_refuses_values_out_of_range_before_touching_anything() {
        // Out-of-range values fail validation first, so this never reaches the app database.
        for bad in [0, 999, 200_001] { assert_eq!(code(set_skills_budget(Some(bad))), "skill.budgetInvalid", "{bad}"); }
        assert_eq!(budget_setting(catalog::SkillsBudget::Unlimited), SkillsBudgetSetting { budget: None, default: 16_000, min: 1_000, max: 200_000, codex_limit: 30_000 });
    }
}
