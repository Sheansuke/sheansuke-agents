//! Importing skills from a .zip file, in two steps: `preview` checks and unpacks the zip into a private staging
//! folder and says what it found; `commit` moves the skills the user chose into the owner's
//! skills folder (an agent's or a department's; never an assigned folder, which is read only).
//!
//! Safety rules (a zip is untrusted input):
//! - Nothing in the zip is ever run or opened as a program. Files are only copied; scripts are flagged for the UI.
//! - Paths are checked before anything is written: no absolute paths, drive letters, "..", empty parts, links,
//!   devices, Windows reserved names (CON, NUL, COM1…), characters Windows forbids, names ending in a dot or a
//!   space, or two paths that only differ in letter case. One bad path rejects the whole zip.
//! - Sizes are limited on the bytes actually decompressed, not on what the zip headers claim (zip bombs lie).
//! - Every SKILL.md must pass the same rules as a skill typed in the app (name, description, content length).
//! - An existing skill is never overwritten silently: a name conflict needs "replace" (old one goes to the trash),
//!   "rename" or "skip".
use super::skill_catalog::{self as catalog, SkillFiles};
use super::skill_store::{self as store, err, Owner, SKILL_FILE};
use std::{collections::{HashMap, HashSet}, fs, io::{self, Cursor, Read}, path::{Path, PathBuf}};

/// Largest .zip accepted (compressed).
pub(super) const MAX_ZIP_BYTES: usize = 20 * 1024 * 1024;
/// Most entries (files and folders) listed in the zip's directory.
pub(super) const MAX_ZIP_ENTRIES: usize = 2_000;
/// Most files kept from one zip, all skills together (each skill also stays within store::MAX_SKILL_FILES).
pub(super) const MAX_IMPORT_FILES: usize = 500;
/// Largest single file once decompressed.
pub(super) const MAX_IMPORT_FILE_BYTES: u64 = 10 * 1024 * 1024;
/// Most bytes decompressed from one zip, all files together.
pub(super) const MAX_IMPORT_TOTAL_BYTES: u64 = 100 * 1024 * 1024;
/// Most skills in one zip.
pub(super) const MAX_IMPORT_SKILLS: usize = catalog::MAX_AGENT_SKILLS;
/// Longest path inside a skill, in characters (keeps the full Windows path well under 260).
const MAX_PATH_CHARS: usize = 160;
/// Deepest folder nesting.
const MAX_DEPTH: usize = 12;
/// Staging folders older than this are removed (previews the user never confirmed).
const STAGING_TTL_SECS: u64 = 60 * 60;
const MANIFEST: &str = "import.json";

/// An error with the path that caused it, as "skill.<code>|<detail>" (the UI translates the code and shows the path).
fn err_at(code: &str, detail: &str) -> io::Error { io::Error::other(format!("skill.{code}|{detail}")) }

// ---------------------------------------------------------------------------------------------------------------
// Paths

const RESERVED: &[&str] = &["con", "prn", "aux", "nul", "conin$", "conout$", "clock$"];

/// Windows device names that cannot be files in any folder, with or without an extension ("nul.txt" too).
pub(super) fn reserved_windows_name(part: &str) -> bool {
    let stem = part.split('.').next().unwrap_or(part).trim_end().to_ascii_lowercase();
    if RESERVED.contains(&stem.as_str()) { return true; }
    let mut chars = stem.chars();
    let prefix: String = chars.by_ref().take(3).collect();
    let rest: String = chars.collect();
    (prefix == "com" || prefix == "lpt") && (matches!(rest.as_str(), "0" | "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"))
}

/// Checks one path from a zip and splits it into safe parts. Accepts "/" and "\" as separators (some Windows tools
/// write "\"). Returns the parts and whether the entry names a folder (trailing separator).
pub(super) fn safe_parts(raw: &str) -> Result<(Vec<String>, bool), String> {
    let bad = |code: &str| Err(format!("{code}|{raw}"));
    if raw.is_empty() || raw.chars().any(|c| c.is_control()) { return bad("zipUnsafePath"); }
    let path = raw.replace('\\', "/");
    if path.starts_with('/') { return bad("zipUnsafePath"); }
    let bytes = path.as_bytes();
    if bytes.len() >= 2 && bytes[1] == b':' { return bad("zipUnsafePath"); }
    let is_dir = path.ends_with('/');
    let trimmed = path.trim_end_matches('/');
    let mut parts = Vec::new();
    for part in trimmed.split('/') {
        if part.is_empty() || part == "." || part == ".." { return bad("zipUnsafePath"); }
        if part.chars().any(|c| matches!(c, '<' | '>' | ':' | '"' | '|' | '?' | '*')) || part.ends_with('.') || part.ends_with(' ') || part.len() > 255 {
            return bad("zipInvalidName");
        }
        if reserved_windows_name(part) { return bad("zipInvalidName"); }
        parts.push(part.to_owned());
    }
    if parts.len() > MAX_DEPTH || trimmed.chars().count() > MAX_PATH_CHARS { return bad("zipPathTooLong"); }
    Ok((parts, is_dir))
}

/// System clutter that zip tools add and that is dropped silently (counted as ignored).
fn junk(parts: &[String]) -> bool {
    parts.iter().any(|p| p == "__MACOSX" || p == ".git" || p == ".svn")
        || parts.last().is_some_and(|f| matches!(f.to_ascii_lowercase().as_str(), ".ds_store" | "thumbs.db" | "desktop.ini") || f.starts_with("._"))
}

// ---------------------------------------------------------------------------------------------------------------
// Reading the zip

struct Entry { index: usize, parts: Vec<String>, unix_mode: Option<u32> }

/// What a zip contains, with every path checked and the skills found. Pure apart from reading the zip in memory.
struct Scan { files: Vec<Entry>, roots: Vec<Vec<String>>, ignored: usize }

fn zip_error(e: zip::result::ZipError) -> io::Error {
    match e {
        zip::result::ZipError::UnsupportedArchive(m) if m.to_ascii_lowercase().contains("password") => err("zipEncrypted"),
        _ => err("zipInvalid"),
    }
}

fn scan(archive: &mut zip::ZipArchive<Cursor<&[u8]>>) -> io::Result<Scan> {
    if archive.len() > MAX_ZIP_ENTRIES { return Err(err("zipTooManyEntries")); }
    let mut files = Vec::new();
    let mut ignored = 0;
    let mut seen: HashSet<String> = HashSet::new();
    let mut file_paths: HashSet<String> = HashSet::new();
    let mut dir_paths: HashSet<String> = HashSet::new();
    let mut declared: u64 = 0;
    for index in 0..archive.len() {
        let entry = archive.by_index_raw(index).map_err(zip_error)?;
        let raw = entry.name().map_err(|_| err("zipInvalid"))?.into_owned();
        let (parts, named_dir) = safe_parts(&raw).map_err(|code| io::Error::other(format!("skill.{code}")))?;
        if entry.is_symlink() { return Err(err_at("zipLink", &raw)); }
        let mode = entry.unix_mode();
        // Only plain files and folders: no links, devices, pipes or sockets.
        if let Some(kind) = mode.map(|m| m & 0o170000) { if kind != 0 && kind != 0o100000 && kind != 0o040000 { return Err(err_at("zipLink", &raw)); } }
        if entry.encrypted() { return Err(err("zipEncrypted")); }
        let is_dir = named_dir || entry.is_dir();
        if junk(&parts) { ignored += usize::from(!is_dir); continue; }
        let key = parts.join("/").to_lowercase();
        // Windows does not tell "Readme.md" from "README.md": two such entries would overwrite each other.
        if !seen.insert(key.clone()) && !is_dir { return Err(err_at("zipDuplicatePath", &raw)); }
        if is_dir { if file_paths.contains(&key) { return Err(err_at("zipDuplicatePath", &raw)); } dir_paths.insert(key); continue; }
        // A file cannot also be a folder (or sit under a path that is a file).
        let mut prefix = String::new();
        for part in &parts[..parts.len() - 1] {
            if !prefix.is_empty() { prefix.push('/'); }
            prefix.push_str(&part.to_lowercase());
            if file_paths.contains(&prefix) { return Err(err_at("zipDuplicatePath", &raw)); }
            dir_paths.insert(prefix.clone());
        }
        if dir_paths.contains(&key) { return Err(err_at("zipDuplicatePath", &raw)); }
        file_paths.insert(key);
        // Early refusal on what the headers claim; the real limits are applied again while decompressing.
        if entry.size() > MAX_IMPORT_FILE_BYTES { return Err(err_at("zipFileTooLarge", &raw)); }
        declared = declared.saturating_add(entry.size());
        if declared > MAX_IMPORT_TOTAL_BYTES { return Err(err("zipTooLarge")); }
        files.push(Entry { index, parts, unix_mode: mode });
        if files.len() > MAX_IMPORT_FILES { return Err(err("zipTooManyFiles")); }
    }
    // A skill is the folder that directly holds a SKILL.md. A SKILL.md inside another skill is just one of its files.
    let mut candidates: Vec<Vec<String>> = files.iter().filter(|f| f.parts.last().is_some_and(|n| n == SKILL_FILE)).map(|f| f.parts[..f.parts.len() - 1].to_vec()).collect();
    candidates.sort_by_key(|p| p.len());
    let mut roots: Vec<Vec<String>> = Vec::new();
    for candidate in candidates { if !roots.iter().any(|r| candidate.starts_with(r)) { roots.push(candidate); } }
    if roots.is_empty() { return Err(err("zipNoSkill")); }
    if roots.len() > MAX_IMPORT_SKILLS { return Err(err("zipTooManySkills")); }
    roots.sort();
    Ok(Scan { files, roots, ignored })
}


// ---------------------------------------------------------------------------------------------------------------
// Preview

/// One skill found in the zip, as the preview shows it.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct ImportedSkill {
    /// Position in the zip; the commit refers to skills by it.
    pub index: usize,
    /// Folder of the skill inside the zip ("" when SKILL.md is at the top).
    pub folder: String,
    /// Name in SKILL.md (may be invalid: then the user must rename it).
    pub name: String,
    pub description: String,
    pub chars: usize,
    pub files: SkillFiles,
    /// Problem with SKILL.md that blocks the import (a `skill.*` code), or None.
    pub problem: Option<String>,
    /// The name is not valid but the rest is: importable under a new name.
    pub needs_rename: bool,
    /// The owner (agent or department) already has a skill with this name.
    pub conflict: bool,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct ImportPreview {
    pub token: String,
    /// Owner key ("agent:<id>" or "department:<id>"): a preview can only be committed to the same owner.
    pub owner: String,
    pub skills: Vec<ImportedSkill>,
    /// Files outside any skill folder or system clutter (__MACOSX, .DS_Store…), not imported.
    pub ignored: usize,
    /// Free places for new skills in this owner.
    pub free_slots: usize,
}

fn staging_root(root: &Path) -> PathBuf { root.join("tmp").join("skill-imports") }

/// Removes previews nobody confirmed. Best effort: a folder in use is tried again next time.
fn clean_stale(root: &Path) {
    let Ok(entries) = fs::read_dir(staging_root(root)) else { return };
    for entry in entries.filter_map(Result::ok) {
        let old = entry.metadata().and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).is_some_and(|age| age.as_secs() > STAGING_TTL_SECS);
        if old { let _ = fs::remove_dir_all(entry.path()); }
    }
}

/// Reads the zip, checks everything and unpacks the skills into a staging folder. Nothing is added to the owner yet.
pub(super) fn preview_in(root: &Path, owner: Owner, zip_bytes: &[u8]) -> io::Result<ImportPreview> {
    owner.skills_dir(root)?;
    if zip_bytes.len() > MAX_ZIP_BYTES { return Err(err("zipTooLarge")); }
    clean_stale(root);
    let mut archive = zip::ZipArchive::new(Cursor::new(zip_bytes)).map_err(zip_error)?;
    let scan = scan(&mut archive)?;
    let token = uuid::Uuid::new_v4().to_string();
    let staging = staging_root(root).join(&token);
    fs::create_dir_all(&staging)?;
    let result = unpack(&mut archive, &scan, &staging).and_then(|(outside, modes)| {
        let own: HashSet<String> = existing_names(root, owner)?;
        let mut skills = Vec::new();
        for (i, parts) in scan.roots.iter().enumerate() { skills.push(describe(&staging.join(i.to_string()), i, parts, &own, &modes[i])); }
        let free_slots = owner.max_skills().saturating_sub(store::skill_count(root, owner)?);
        let preview = ImportPreview { token: token.clone(), owner: owner.key(), skills, ignored: scan.ignored + outside, free_slots };
        store::write_atomic(&staging.join(MANIFEST), serde_json::to_string(&preview).map_err(io::Error::other)?.as_bytes())?;
        Ok(preview)
    });
    if result.is_err() { let _ = fs::remove_dir_all(&staging); }
    result
}

/// Decompresses the files of each skill into staging/<skill index>/, counting real bytes. Returns how many files
/// were outside every skill folder (not unpacked) and, per skill, the Unix modes the zip recorded (only used to warn
/// about executables: modes are never applied to the copies).
fn unpack(archive: &mut zip::ZipArchive<Cursor<&[u8]>>, scan: &Scan, staging: &Path) -> io::Result<(usize, Vec<HashMap<String, u32>>)> {
    let mut total: u64 = 0;
    let mut outside = 0;
    let mut modes: Vec<HashMap<String, u32>> = vec![HashMap::new(); scan.roots.len()];
    let mut per_skill: HashMap<usize, (usize, u64)> = HashMap::new();
    for file in &scan.files {
        let Some((skill, root)) = scan.roots.iter().enumerate().find(|(_, r)| file.parts.starts_with(r)) else { outside += 1; continue };
        let relative = &file.parts[root.len()..];
        let shown = file.parts.join("/");
        let mut entry = archive.by_index(file.index).map_err(zip_error)?;
        let mut bytes = Vec::new();
        // Never trust the declared size: read at most one byte past the limit.
        (&mut entry).take(MAX_IMPORT_FILE_BYTES + 1).read_to_end(&mut bytes).map_err(|_| err_at("zipCorrupt", &shown))?;
        if bytes.len() as u64 > MAX_IMPORT_FILE_BYTES { return Err(err_at("zipFileTooLarge", &shown)); }
        total += bytes.len() as u64;
        if total > MAX_IMPORT_TOTAL_BYTES { return Err(err("zipTooLarge")); }
        let count = per_skill.entry(skill).or_default();
        count.0 += 1;
        count.1 += bytes.len() as u64;
        if count.0 > store::MAX_SKILL_FILES || count.1 > store::MAX_SKILL_BYTES { return Err(err_at("zipSkillTooLarge", &root.join("/"))); }
        drop(entry);
        // The path is rebuilt from checked parts only, under the staging folder of this skill.
        let mut target = staging.join(skill.to_string());
        for part in relative { target.push(part); }
        fs::create_dir_all(target.parent().unwrap())?;
        let mut out = fs::OpenOptions::new().write(true).create_new(true).open(&target).map_err(|e| if e.kind() == io::ErrorKind::AlreadyExists { err_at("zipDuplicatePath", &shown) } else { e })?;
        io::Write::write_all(&mut out, &bytes)?;
        if let Some(mode) = file.unix_mode { modes[skill].insert(relative.join("/"), mode); }
    }
    Ok((outside, modes))
}

/// Reads and checks the unpacked SKILL.md of one skill with the same rules as the editor.
fn describe(dir: &Path, index: usize, root: &[String], own: &HashSet<String>, modes: &HashMap<String, u32>) -> ImportedSkill {
    let mut files = store::list_files(dir);
    for file in &mut files.list { file.executable = catalog::looks_executable(&file.path, modes.get(&file.path).copied()); }
    let mut skill = ImportedSkill { index, folder: root.join("/"), name: root.last().cloned().unwrap_or_default(), description: String::new(), chars: 0, files, problem: None, needs_rename: false, conflict: false };
    let file = dir.join(SKILL_FILE);
    let text = match fs::metadata(&file) {
        Ok(m) if m.len() > store::MAX_SKILL_FILE_BYTES => { skill.problem = Some("skill.fileTooLarge".into()); return skill }
        _ => match fs::read(&file).map(String::from_utf8) {
            Ok(Ok(text)) => text,
            Ok(Err(_)) => { skill.problem = Some("skill.notUtf8".into()); return skill }
            Err(_) => { skill.problem = Some("skill.unreadable".into()); return skill }
        },
    };
    let doc = match catalog::parse_skill_md(&text) { Ok(doc) => doc, Err(code) => { skill.problem = Some(code); return skill } };
    skill.name = doc.name.clone();
    skill.description = doc.description.replace(['\r', '\n'], " ").trim().to_owned();
    skill.chars = doc.body.chars().count();
    // Same rules as a skill typed in the app; the name is checked apart so a bad name can be fixed by renaming.
    if let Err(code) = catalog::clean_skill("placeholder", &doc.description, &doc.body) { skill.problem = Some(code); return skill }
    skill.needs_rename = !catalog::valid_skill_name(&doc.name);
    skill.conflict = !skill.needs_rename && own.contains(&doc.name);
    skill
}

fn existing_names(root: &Path, owner: Owner) -> io::Result<HashSet<String>> {
    let dir = owner.skills_dir(root)?;
    match fs::read_dir(&dir) {
        Ok(entries) => Ok(entries.filter_map(Result::ok).filter(|e| store::real_dir(&e.path())).map(|e| e.file_name().to_string_lossy().into_owned()).collect()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(HashSet::new()),
        Err(e) => Err(e),
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Commit

/// What to do with one skill of the preview. Skills without a choice are skipped.
#[derive(Debug, Clone, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct ImportChoice {
    pub index: usize,
    /// "import" (keep its name), "rename" (use `name`), "replace" (old skill with that name goes to the trash) or "skip".
    pub action: String,
    #[serde(default)]
    pub name: Option<String>,
}

fn valid_token(token: &str) -> bool { uuid::Uuid::parse_str(token).is_ok() }

fn load_manifest(root: &Path, owner: Owner, token: &str) -> io::Result<(PathBuf, ImportPreview)> {
    if !valid_token(token) { return Err(err("importExpired")); }
    let staging = staging_root(root).join(token);
    let text = fs::read_to_string(staging.join(MANIFEST)).map_err(|_| err("importExpired"))?;
    let preview: ImportPreview = serde_json::from_str(&text).map_err(|_| err("importExpired"))?;
    if preview.owner != owner.key() { return Err(err("importExpired")); }
    Ok((staging, preview))
}

/// Adds the chosen skills to the owner. Everything is checked before the first one is moved, so a bad choice changes
/// nothing. Returns the names imported.
pub(super) fn commit_in(root: &Path, owner: Owner, token: &str, choices: &[ImportChoice]) -> io::Result<Vec<String>> {
    let (staging, preview) = load_manifest(root, owner, token)?;
    let own = existing_names(root, owner)?;
    let mut plan: Vec<(&ImportedSkill, String, bool)> = Vec::new();
    let mut names = HashSet::new();
    for choice in choices {
        let Some(skill) = preview.skills.iter().find(|s| s.index == choice.index) else { return Err(err("importExpired")) };
        let (name, replace) = match choice.action.as_str() {
            "skip" => continue,
            "import" => (skill.name.clone(), false),
            "replace" => (skill.name.clone(), true),
            "rename" => (choice.name.clone().unwrap_or_default().trim().to_owned(), false),
            _ => return Err(err("importInvalid")),
        };
        if let Some(problem) = &skill.problem { return Err(io::Error::other(format!("{problem}|{}", if skill.folder.is_empty() { &skill.name } else { &skill.folder }))); }
        if !catalog::valid_skill_name(&name) { return Err(err_at("invalidName", &name)); }
        if !names.insert(name.clone()) { return Err(err_at("importDuplicate", &name)); }
        if own.contains(&name) && !replace { return Err(err_at("nameTaken", &name)); }
        plan.push((skill, name, replace));
    }
    if plan.is_empty() { return Err(err("importNothing")); }
    let replaced = plan.iter().filter(|(_, name, replace)| *replace && own.contains(name)).count();
    if own.len() - replaced + plan.len() > owner.max_skills() { return Err(err("tooMany")); }

    let skills_dir = owner.skills_dir(root)?;
    fs::create_dir_all(&skills_dir)?;
    let mut done = Vec::new();
    for (skill, name, replace) in plan {
        let from = staging.join(skill.index.to_string());
        if name != skill.name {
            // The folder name and the name in SKILL.md must match: rewrite the front matter, keeping other keys.
            let file = from.join(SKILL_FILE);
            let mut doc = catalog::parse_skill_md(&fs::read_to_string(&file)?).map_err(io::Error::other)?;
            doc.name = name.clone();
            store::write_atomic(&file, catalog::render_skill_md(&doc).as_bytes())?;
        }
        if replace && own.contains(&name) { store::trash_skill_folder_of(root, owner, &name)?; }
        fs::rename(&from, skills_dir.join(&name))?;
        done.push(name);
    }
    let _ = fs::remove_dir_all(&staging);
    Ok(done)
}

/// Throws away a preview.
pub(super) fn cancel_in(root: &Path, token: &str) -> io::Result<()> {
    if !valid_token(token) { return Ok(()); }
    match fs::remove_dir_all(staging_root(root).join(token)) { Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e), _ => Ok(()) }
}

// ---------------------------------------------------------------------------------------------------------------
// Entry points (the agent or department must exist)

pub(super) fn preview(owner: Owner, zip_bytes: &[u8]) -> io::Result<ImportPreview> { preview_in(&store::existing_owner(owner)?, owner, zip_bytes) }

#[derive(Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct ImportResult { pub imported: Vec<String>, pub skills: store::AgentSkills }

pub(super) fn commit(owner: Owner, token: &str, choices: &[ImportChoice]) -> io::Result<ImportResult> {
    let root = store::existing_owner(owner)?;
    let imported = commit_in(&root, owner, token, choices)?;
    Ok(ImportResult { imported, skills: store::owner_skills_in(&root, owner)? })
}
pub(super) fn cancel(token: &str) -> io::Result<()> { cancel_in(&super::chat_storage::app_root()?, token) }

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use zip::write::SimpleFileOptions;

    const ANA: Owner = Owner::Agent("ana");
    struct Root(PathBuf);
    impl Drop for Root { fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); } }
    fn root() -> Root { let p = std::env::temp_dir().join(format!("sheansuke-import-{}", uuid::Uuid::new_v4())); fs::create_dir_all(&p).unwrap(); Root(p) }
    fn code(r: io::Result<impl std::fmt::Debug>) -> String { r.unwrap_err().to_string() }
    fn skill_md(name: &str) -> String { format!("---\nname: {name}\ndescription: Does {name} things. Use when asked.\nlicense: MIT\n---\n\n# {name}\nRun scripts/run.py") }

    /// Builds a zip in memory. Entries: (path, contents); a path ending in "/" is a folder.
    fn zip_of(entries: &[(&str, &[u8])]) -> Vec<u8> {
        let mut out = zip::ZipWriter::new(Cursor::new(Vec::new()));
        let options = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        for (path, bytes) in entries {
            if path.ends_with('/') { out.add_directory(*path, options).unwrap(); continue; }
            out.start_file(*path, options).unwrap();
            out.write_all(bytes).unwrap();
        }
        out.finish().unwrap().into_inner()
    }
    fn import_all(root: &Path, agent: Owner, bytes: &[u8]) -> io::Result<Vec<String>> {
        let preview = preview_in(root, agent, bytes)?;
        let choices: Vec<ImportChoice> = preview.skills.iter().map(|s| ImportChoice { index: s.index, action: "import".into(), name: None }).collect();
        commit_in(root, agent, &preview.token, &choices)
    }
    fn skills_dir(root: &Path) -> PathBuf { root.join("agents/ana/skills") }
    fn staging_is_empty(root: &Path) -> bool { fs::read_dir(staging_root(root)).map(|d| d.count() == 0).unwrap_or(true) }

    #[test]
    fn a_single_skill_at_the_top_or_in_one_folder() {
        let r = root();
        let md = skill_md("pdf");
        let top = zip_of(&[("SKILL.md", md.as_bytes()), ("scripts/run.py", b"print(1)"), ("references/api.md", b"# api"), ("assets/logo.png", &[0x89, 0, 255])]);
        let preview = preview_in(&r.0, ANA, &top).unwrap();
        assert_eq!(preview.skills.len(), 1);
        let skill = &preview.skills[0];
        assert_eq!((skill.name.as_str(), skill.folder.as_str(), skill.problem.as_deref(), skill.conflict), ("pdf", "", None, false));
        assert_eq!(skill.files.list.iter().map(|f| f.path.as_str()).collect::<Vec<_>>(), ["SKILL.md", "assets/logo.png", "references/api.md", "scripts/run.py"]);
        assert!(skill.files.has_executables(), "scripts are flagged");
        assert!(skills_dir(&r.0).read_dir().is_err(), "a preview adds nothing to the agent");
        commit_in(&r.0, ANA, &preview.token, &[ImportChoice { index: 0, action: "import".into(), name: None }]).unwrap();
        assert_eq!(fs::read(skills_dir(&r.0).join("pdf/assets/logo.png")).unwrap(), [0x89, 0, 255], "binary resources arrive intact");
        assert_eq!(fs::read_to_string(skills_dir(&r.0).join("pdf/SKILL.md")).unwrap(), md, "SKILL.md is kept byte for byte");
        assert!(staging_is_empty(&r.0), "the staging folder is removed after the import");

        let wrapped = zip_of(&[("my-skill-main/", b""), ("my-skill-main/SKILL.md", skill_md("docx").as_bytes()), ("my-skill-main/references/x.md", b"x"), ("__MACOSX/._SKILL.md", b"junk"), (".DS_Store", b"junk")]);
        let preview = preview_in(&r.0, ANA, &wrapped).unwrap();
        assert_eq!((preview.skills[0].name.as_str(), preview.skills[0].folder.as_str(), preview.ignored), ("docx", "my-skill-main", 2));
        assert_eq!(preview.skills[0].files.list.len(), 2, "clutter is not imported");
    }

    #[test]
    fn several_skills_in_one_zip() {
        let r = root();
        let zip = zip_of(&[
            ("repo/README.md", b"readme"),
            ("repo/skills/alpha/SKILL.md", skill_md("alpha").as_bytes()), ("repo/skills/alpha/references/a.md", b"a"),
            ("repo/skills/beta/SKILL.md", skill_md("beta").as_bytes()), ("repo/skills/beta/examples/SKILL.md", skill_md("nested").as_bytes()),
        ]);
        let preview = preview_in(&r.0, ANA, &zip).unwrap();
        assert_eq!(preview.skills.iter().map(|s| s.name.as_str()).collect::<Vec<_>>(), ["alpha", "beta"]);
        assert_eq!(preview.ignored, 1, "files outside any skill folder are left out");
        assert!(preview.skills[1].files.list.iter().any(|f| f.path == "examples/SKILL.md"), "a SKILL.md inside a skill is one of its files");
        let choices = [ImportChoice { index: 0, action: "import".into(), name: None }, ImportChoice { index: 1, action: "skip".into(), name: None }];
        assert_eq!(commit_in(&r.0, ANA, &preview.token, &choices).unwrap(), ["alpha"]);
        assert!(!skills_dir(&r.0).join("beta").exists());
        assert_eq!(code(commit_in(&r.0, ANA, &preview.token, &choices)), "skill.importExpired", "a preview is used once");
    }

    #[test]
    fn name_conflicts_are_never_overwritten_silently() {
        let r = root();
        import_all(&r.0, ANA, &zip_of(&[("SKILL.md", skill_md("pdf").as_bytes()), ("old.txt", b"old")])).unwrap();
        let newer = zip_of(&[("SKILL.md", skill_md("pdf").replace("Run scripts", "Version 2. Run scripts").as_bytes()), ("new.txt", b"new")]);
        let preview = preview_in(&r.0, ANA, &newer).unwrap();
        assert!(preview.skills[0].conflict);
        let token = preview.token.clone();
        let choice = |action: &str, name: Option<&str>| [ImportChoice { index: 0, action: action.into(), name: name.map(Into::into) }];
        assert_eq!(code(commit_in(&r.0, ANA, &token, &choice("import", None))), "skill.nameTaken|pdf");
        assert_eq!(code(commit_in(&r.0, ANA, &token, &choice("rename", Some("Bad Name")))), "skill.invalidName|Bad Name");
        assert_eq!(code(commit_in(&r.0, ANA, &token, &choice("skip", None))), "skill.importNothing");
        assert!(skills_dir(&r.0).join("pdf/old.txt").exists(), "failed choices change nothing");

        commit_in(&r.0, ANA, &token, &choice("rename", Some("pdf-v2"))).unwrap();
        let renamed = fs::read_to_string(skills_dir(&r.0).join("pdf-v2/SKILL.md")).unwrap();
        assert!(renamed.contains("name: pdf-v2") && renamed.contains("license: MIT") && renamed.contains("Version 2"), "{renamed}");
        assert!(skills_dir(&r.0).join("pdf-v2/new.txt").exists() && skills_dir(&r.0).join("pdf/old.txt").exists());

        let preview = preview_in(&r.0, ANA, &newer).unwrap();
        commit_in(&r.0, ANA, &preview.token, &choice("replace", None)).unwrap();
        assert!(skills_dir(&r.0).join("pdf/new.txt").exists() && !skills_dir(&r.0).join("pdf/old.txt").exists());
        let trash = r.0.join("trash/agent-skills/ana");
        assert!(fs::read_dir(&trash).unwrap().any(|e| e.unwrap().path().join("old.txt").exists()), "the replaced skill goes to the trash with its files");

        // Two skills with the same name in one zip.
        let twins = zip_of(&[("a/SKILL.md", skill_md("same").as_bytes()), ("b/SKILL.md", skill_md("same").as_bytes())]);
        assert_eq!(code(import_all(&r.0, ANA, &twins)), "skill.importDuplicate|same");
    }

    #[test]
    fn skill_md_follows_the_same_rules_as_the_editor() {
        let r = root();
        let long = format!("---\nname: long\ndescription: d\n---\n{}", "x".repeat(catalog::MAX_SKILL_BODY + 1));
        let bad_name = "---\nname: My Skill\ndescription: d\n---\nbody";
        let zip = zip_of(&[("long/SKILL.md", long.as_bytes()), ("bad/SKILL.md", bad_name.as_bytes()), ("none/SKILL.md", b"no front matter"), ("bin/SKILL.md", &[0xff, 0xfe, 0])]);
        let preview = preview_in(&r.0, ANA, &zip).unwrap();
        let by_folder = |f: &str| preview.skills.iter().find(|s| s.folder == f).unwrap();
        assert_eq!(by_folder("long").problem.as_deref(), Some("skill.bodyTooLong"));
        assert_eq!(by_folder("none").problem.as_deref(), Some("skill.missingFrontMatter"));
        assert_eq!(by_folder("bin").problem.as_deref(), Some("skill.notUtf8"));
        let bad = by_folder("bad");
        assert!(bad.problem.is_none() && bad.needs_rename);
        let index = |f: &str| by_folder(f).index;
        assert_eq!(code(commit_in(&r.0, ANA, &preview.token, &[ImportChoice { index: index("long"), action: "import".into(), name: None }])), "skill.bodyTooLong|long");
        assert_eq!(code(commit_in(&r.0, ANA, &preview.token, &[ImportChoice { index: index("bad"), action: "import".into(), name: None }])), "skill.invalidName|My Skill");
        commit_in(&r.0, ANA, &preview.token, &[ImportChoice { index: index("bad"), action: "rename".into(), name: Some("my-skill".into()) }]).unwrap();
        assert!(fs::read_to_string(skills_dir(&r.0).join("my-skill/SKILL.md")).unwrap().contains("name: my-skill"));
    }

    #[test]
    fn zip_slip_paths_are_rejected() {
        let r = root();
        for path in ["../evil.txt", "a/../../evil.txt", "/etc/evil", "\\evil", "C:/evil.txt", "c:evil", "a\\..\\..\\evil", "a//b", "./a"] {
            let zip = zip_of(&[("SKILL.md", skill_md("x").as_bytes()), (path, b"evil")]);
            let result = preview_in(&r.0, ANA, &zip);
            assert!(result.as_ref().is_err_and(|e| e.to_string().starts_with("skill.zipUnsafePath|")), "{path}: {result:?}");
        }
        assert!(!r.0.join("evil.txt").exists() && !r.0.parent().unwrap().join("evil.txt").exists());
        assert!(staging_is_empty(&r.0), "a rejected zip leaves nothing behind");
    }

    #[test]
    fn windows_reserved_and_invalid_names_are_rejected() {
        let r = root();
        for path in ["CON", "assets/nul.txt", "Com1.md", "lpt9", "AUX.tar.gz", "a/b:c", "what?.md", "star*.md", "dot.", "space ", "pipe|x", "quote\"x", "lt<x"] {
            let zip = zip_of(&[("SKILL.md", skill_md("x").as_bytes()), (path, b"x")]);
            assert!(code(preview_in(&r.0, ANA, &zip)).starts_with("skill.zipInvalidName|"), "{path}");
        }
        for ok in ["console.md", "nullable.txt", "com10.txt", "auxiliary/x.md"] { assert!(safe_parts(ok).is_ok(), "{ok}"); }
        let deep = format!("{}f.md", "d/".repeat(MAX_DEPTH));
        assert!(code(preview_in(&r.0, ANA, &zip_of(&[("SKILL.md", skill_md("x").as_bytes()), (&deep, b"x")]))).starts_with("skill.zipPathTooLong|"));
        let case = zip_of(&[("SKILL.md", skill_md("x").as_bytes()), ("Readme.md", b"1"), ("README.md", b"2")]);
        assert!(code(preview_in(&r.0, ANA, &case)).starts_with("skill.zipDuplicatePath|"), "names that only differ in case collide on Windows");
        let file_and_dir = zip_of(&[("SKILL.md", skill_md("x").as_bytes()), ("docs", b"1"), ("docs/a.md", b"2")]);
        assert!(code(preview_in(&r.0, ANA, &file_and_dir)).starts_with("skill.zipDuplicatePath|"));
    }

    #[test]
    fn links_are_rejected() {
        let r = root();
        let mut out = zip::ZipWriter::new(Cursor::new(Vec::new()));
        let options = SimpleFileOptions::default();
        out.start_file("SKILL.md", options).unwrap();
        out.write_all(skill_md("x").as_bytes()).unwrap();
        out.add_symlink("secrets", "/home/user/.ssh/id_rsa", options).unwrap();
        let zip = out.finish().unwrap().into_inner();
        assert_eq!(code(preview_in(&r.0, ANA, &zip)), "skill.zipLink|secrets");
        assert!(staging_is_empty(&r.0));
    }

    #[test]
    fn zip_bombs_and_oversized_zips_are_stopped() {
        let r = root();
        // One file over the per-file limit (compresses to a few KB).
        let big = vec![0u8; (MAX_IMPORT_FILE_BYTES + 1) as usize];
        assert_eq!(code(preview_in(&r.0, ANA, &zip_of(&[("SKILL.md", skill_md("x").as_bytes()), ("big.bin", &big)]))), "skill.zipFileTooLarge|big.bin");
        // Many files just under the per-file limit that together pass the total limit.
        let chunk = vec![0u8; (MAX_IMPORT_FILE_BYTES - 1) as usize];
        let names: Vec<String> = (0..(MAX_IMPORT_TOTAL_BYTES / MAX_IMPORT_FILE_BYTES + 1)).map(|i| format!("s{i}/f.bin")).collect();
        let mut entries: Vec<(&str, &[u8])> = vec![("SKILL.md", skill_md("x").as_bytes().to_vec().leak())];
        for name in &names { entries.push((name, &chunk)); }
        assert_eq!(code(preview_in(&r.0, ANA, &zip_of(&entries))), "skill.zipTooLarge");
        // Too many files.
        let many: Vec<String> = (0..=MAX_IMPORT_FILES).map(|i| format!("f{i}.txt")).collect();
        let mut entries: Vec<(&str, &[u8])> = vec![("SKILL.md", skill_md("x").as_bytes().to_vec().leak())];
        for name in &many { entries.push((name, b"x")); }
        assert_eq!(code(preview_in(&r.0, ANA, &zip_of(&entries))), "skill.zipTooManyFiles");
        // A zip over the upload limit is refused before it is opened.
        assert_eq!(code(preview_in(&r.0, ANA, &vec![0u8; MAX_ZIP_BYTES + 1])), "skill.zipTooLarge");
        assert_eq!(code(preview_in(&r.0, ANA, b"not a zip")), "skill.zipInvalid");
        assert_eq!(code(preview_in(&r.0, ANA, &zip_of(&[("readme.md", b"no skill here")]))), "skill.zipNoSkill");
        assert!(staging_is_empty(&r.0));
    }

    #[test]
    fn headers_that_lie_about_the_size_do_not_help() {
        let r = root();
        let real = vec![b'a'; (MAX_IMPORT_FILE_BYTES + 1024) as usize];
        let mut zip = zip_of(&[("SKILL.md", skill_md("x").as_bytes()), ("bomb.txt", &real)]);
        // Patch the declared uncompressed size of every header of bomb.txt to 10 bytes.
        let patch = |zip: &mut Vec<u8>, signature: [u8; 4], size_at: usize, name_len_at: usize, name_at: usize| {
            let mut i = 0;
            while i + name_at < zip.len() {
                if zip[i..i + 4] == signature {
                    let len = u16::from_le_bytes([zip[i + name_len_at], zip[i + name_len_at + 1]]) as usize;
                    if &zip[i + name_at..i + name_at + len] == b"bomb.txt" { zip[i + size_at..i + size_at + 4].copy_from_slice(&10u32.to_le_bytes()); }
                }
                i += 1;
            }
        };
        patch(&mut zip, [0x50, 0x4b, 0x03, 0x04], 22, 26, 30);
        patch(&mut zip, [0x50, 0x4b, 0x01, 0x02], 24, 28, 46);
        let result = preview_in(&r.0, ANA, &zip);
        match &result {
            Err(e) => assert!(e.to_string().starts_with("skill.zip"), "{e}"),
            Ok(p) => assert!(p.skills[0].files.list.iter().all(|f| f.bytes <= 10 || f.path == "SKILL.md"), "at most the declared bytes are written"),
        }
        assert!(skills_dir(&r.0).read_dir().is_err());
    }

    #[test]
    fn imports_respect_the_skill_limit_and_bad_tokens() {
        let r = root();
        for i in 0..catalog::MAX_AGENT_SKILLS - 1 { import_all(&r.0, ANA, &zip_of(&[("SKILL.md", skill_md(&format!("s{i}")).as_bytes())])).unwrap(); }
        let two = zip_of(&[("a/SKILL.md", skill_md("one").as_bytes()), ("b/SKILL.md", skill_md("two").as_bytes())]);
        let preview = preview_in(&r.0, ANA, &two).unwrap();
        assert_eq!(preview.free_slots, 1);
        assert_eq!(code(import_all(&r.0, ANA, &two)), "skill.tooMany");
        assert_eq!(code(commit_in(&r.0, ANA, "../../etc", &[])), "skill.importExpired");
        assert_eq!(code(commit_in(&r.0, Owner::Agent("beto"), &preview.token, &[ImportChoice { index: 0, action: "import".into(), name: None }])), "skill.importExpired", "a preview belongs to one agent");
        cancel_in(&r.0, &preview.token).unwrap();
        assert_eq!(code(commit_in(&r.0, ANA, &preview.token, &[ImportChoice { index: 0, action: "import".into(), name: None }])), "skill.importExpired");
    }

    #[test]
    fn a_zip_imports_into_a_department_with_the_same_rules() {
        let r = root();
        let lab = Owner::Department("lab");
        let zip = zip_of(&[("pdf/SKILL.md", skill_md("pdf").as_bytes()), ("pdf/scripts/run.py", b"print(1)"), ("../evil", b"x")]);
        assert!(code(preview_in(&r.0, lab, &zip)).starts_with("skill.zipUnsafePath|"), "zip-slip is refused for departments too");
        let zip = zip_of(&[("pdf/SKILL.md", skill_md("pdf").as_bytes()), ("pdf/scripts/run.py", b"print(1)")]);
        let preview = preview_in(&r.0, lab, &zip).unwrap();
        assert_eq!((preview.owner.as_str(), preview.free_slots), ("department:lab", catalog::MAX_DEPARTMENT_SKILLS));
        assert!(preview.skills[0].files.has_executables());
        assert_eq!(code(commit_in(&r.0, ANA, &preview.token, &[ImportChoice { index: 0, action: "import".into(), name: None }])), "skill.importExpired", "a department preview cannot land in an agent");
        commit_in(&r.0, lab, &preview.token, &[ImportChoice { index: 0, action: "import".into(), name: None }]).unwrap();
        let dir = r.0.join("departments/lab/.agents/skills/pdf");
        assert!(dir.join("scripts/run.py").exists() && dir.join("SKILL.md").exists());
        // Conflicts: replace sends the old one to the department trash.
        let preview = preview_in(&r.0, lab, &zip_of(&[("SKILL.md", skill_md("pdf").replace("Run", "V2 Run").as_bytes())])).unwrap();
        assert!(preview.skills[0].conflict);
        commit_in(&r.0, lab, &preview.token, &[ImportChoice { index: 0, action: "replace".into(), name: None }]).unwrap();
        assert!(fs::read_to_string(dir.join("SKILL.md")).unwrap().contains("V2") && !dir.join("scripts").exists());
        assert!(fs::read_dir(r.0.join("trash/department-skills/lab")).unwrap().count() == 1);
        assert_eq!(code(preview_in(&r.0, Owner::Department("../x"), &zip)), "skill.departmentNotFound");
    }
}
