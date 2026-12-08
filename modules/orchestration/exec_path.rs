//! Finding the command-line programs the app starts (codex, claude, agy and the MCP servers configured in the app).
//!
//! On Windows nothing changes: programs are found through the app's PATH as before.
//!
//! On macOS and Linux a desktop app started from Finder, the Dock or a menu does not get the PATH of the user's
//! terminal (launchd gives it about `/usr/bin:/bin:/usr/sbin:/sbin`), so `codex`, `claude`, `npx` or `node` installed
//! with Homebrew, npm, nvm, Volta… are not found. There every child gets a fuller PATH, worked out once:
//! 1. the PATH of the user's login shell (`$SHELL -l -i -c printenv PATH`, at most a few seconds, cached),
//! 2. the app's own PATH,
//! 3. usual install folders that exist (/opt/homebrew/bin, /usr/local/bin, ~/.local/bin, ~/.npm-global/bin,
//!    ~/.cargo/bin, ~/.bun/bin, ~/.volta/bin, asdf/mise shims, pnpm, the newest nvm Node, the fnm default…).
//!
//! The child gets that PATH too, because npm installs `codex`/`claude` as scripts that start with
//! `#!/usr/bin/env node`, and Codex and Claude start MCP servers (`npx …`) themselves.
//!
//! A per-provider program path set in Settings › Providers wins over all of this (all systems).
use std::{ffi::{OsStr, OsString}, path::{Path, PathBuf}};
#[cfg(not(windows))]
use std::{io::Read, sync::OnceLock, time::{Duration, Instant}};

/// app_state key of the program path set by the user for a provider (empty or missing: search the PATH).
pub(super) fn override_key(provider: &str) -> String { format!("exec.{provider}") }

/// The program path the user set in Settings for `program` (codex, claude, agy), when it names a file.
fn user_override(program: &str) -> Option<PathBuf> {
    if !matches!(program, "codex" | "claude" | "agy") { return None; }
    // agy is the program of the "antigravity" provider, whose path is saved under that name.
    let value = super::chat_storage::app_value(&override_key(if program == "agy" { "antigravity" } else { program })).ok().flatten()?;
    let path = PathBuf::from(value.trim());
    path.is_file().then_some(path)
}

/// A tokio Command for `program`: the Settings path when set; on macOS/Linux the program is looked up in the fuller
/// PATH (see the module notes), which the child also gets. Windows: as before, plain `Command::new(program)`.
pub(super) fn command(program: &str) -> tokio::process::Command {
    #[allow(unused_mut)]
    let mut c = tokio::process::Command::new(program_path(program));
    #[cfg(not(windows))]
    c.env("PATH", search_path());
    c
}

/// Same as `command`, for std (blocking) commands.
#[allow(dead_code)]
pub(super) fn std_command(program: &str) -> std::process::Command {
    #[allow(unused_mut)]
    let mut c = std::process::Command::new(program_path(program));
    #[cfg(not(windows))]
    c.env("PATH", search_path());
    c
}

/// Where `program` will be started from: the Settings path, the first match in the fuller PATH (macOS/Linux), or the
/// bare name (Windows, or not found: the spawn then fails with NotFound and `spawn_error` explains it).
pub(super) fn program_path(program: &str) -> PathBuf {
    if let Some(path) = user_override(program) { return path; }
    #[cfg(not(windows))]
    if let Some(found) = find_in(program, search_path()) { return found; }
    PathBuf::from(program)
}

/// The PATH children get on macOS/Linux (worked out once). Windows: the app's own PATH.
#[cfg_attr(windows, allow(dead_code))]
pub(super) fn search_path() -> &'static OsStr {
    #[cfg(not(windows))]
    {
        static PATH: OnceLock<OsString> = OnceLock::new();
        PATH.get_or_init(|| {
            let home = std::env::var_os("HOME").map(PathBuf::from);
            let shell = login_shell_path();
            if shell.is_none() { eprintln!("[sheansuke] No pude leer el PATH de tu shell de inicio; uso el PATH de la app y carpetas habituales."); }
            merge_paths(shell.as_deref(), std::env::var_os("PATH").as_deref(), &home.map(|h| extra_dirs(&h)).unwrap_or_default())
        })
    }
    #[cfg(windows)]
    {
        static EMPTY: &str = "";
        // Not used on Windows (children inherit the app's PATH); kept so callers compile everywhere.
        OsStr::new(EMPTY)
    }
}

/// Starts the (possibly slow) login-shell lookup in the background at app start, so the first agent run does not wait.
pub(super) fn warm() {
    #[cfg(not(windows))]
    { std::thread::spawn(|| { let _ = search_path(); }); }
}

/// A clear message for a program that could not be started.
pub(super) fn spawn_error(program: &str, error: &std::io::Error) -> String {
    if error.kind() == std::io::ErrorKind::NotFound {
        let tip = if matches!(program, "codex" | "claude" | "agy") { " o indica su ruta en Ajustes › Proveedores" } else { "" };
        #[cfg(not(windows))]
        return format!("No encontré «{program}». Comprueba que está instalado{tip}. Busqué en el PATH de tu shell de inicio y en carpetas habituales (/opt/homebrew/bin, /usr/local/bin, ~/.local/bin, ~/.npm-global/bin, nvm, Volta…).");
        #[cfg(windows)]
        return format!("No encontré «{program}». Comprueba que está instalado y en el PATH{tip}.");
    }
    format!("No pude iniciar «{program}»: {error}")
}

/// First executable file named `program` in `path` (a name with a slash is used as given).
#[cfg_attr(windows, allow(dead_code))]
fn find_in(program: &str, path: &OsStr) -> Option<PathBuf> {
    if program.contains('/') || program.contains('\\') { return None; }
    std::env::split_paths(path).map(|dir| dir.join(program)).find(|p| is_executable(p))
}

#[cfg_attr(windows, allow(dead_code))]
fn is_executable(path: &Path) -> bool {
    let Ok(meta) = std::fs::metadata(path) else { return false };
    #[cfg(unix)]
    { use std::os::unix::fs::PermissionsExt; meta.is_file() && meta.permissions().mode() & 0o111 != 0 }
    #[cfg(not(unix))]
    { meta.is_file() }
}

/// Login-shell PATH first (what the user sees in a terminal), then the app's PATH, then the usual folders; repeated
/// and empty entries dropped, order kept.
#[cfg_attr(windows, allow(dead_code))]
fn merge_paths(shell: Option<&OsStr>, own: Option<&OsStr>, extra: &[PathBuf]) -> OsString {
    let mut all: Vec<PathBuf> = Vec::new();
    for list in [shell, own].into_iter().flatten() {
        for dir in std::env::split_paths(list) { if !dir.as_os_str().is_empty() && !all.contains(&dir) { all.push(dir); } }
    }
    for dir in extra { if !all.contains(dir) { all.push(dir.clone()); } }
    if all.is_empty() { all = ["/usr/bin", "/bin", "/usr/sbin", "/sbin"].map(PathBuf::from).to_vec(); }
    std::env::join_paths(all).unwrap_or_default()
}

/// Usual install folders (that exist) for CLIs and Node under `home`, plus the system-wide Homebrew/local ones.
#[cfg_attr(windows, allow(dead_code))]
fn extra_dirs(home: &Path) -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = ["/opt/homebrew/bin", "/opt/homebrew/sbin", "/usr/local/bin", "/home/linuxbrew/.linuxbrew/bin", "/snap/bin"]
        .into_iter().map(PathBuf::from).collect();
    for rel in [".local/bin", ".npm-global/bin", ".npm/bin", ".cargo/bin", ".bun/bin", ".volta/bin", ".asdf/shims",
        ".local/share/mise/shims", ".local/share/pnpm", "Library/pnpm", ".yarn/bin", ".deno/bin", ".claude/local",
        ".fnm/aliases/default/bin", ".local/share/fnm/aliases/default/bin", "Library/Application Support/fnm/aliases/default/bin"] {
        dirs.push(home.join(rel));
    }
    if let Some(node) = newest_nvm_node(&home.join(".nvm/versions/node")) { dirs.push(node); }
    dirs.retain(|d| d.is_dir());
    dirs
}

/// `bin` of the highest version folder (vX.Y.Z) in nvm's versions folder.
#[cfg_attr(windows, allow(dead_code))]
fn newest_nvm_node(versions: &Path) -> Option<PathBuf> {
    let parse = |name: &str| -> Option<(u64, u64, u64)> {
        let mut parts = name.strip_prefix('v')?.split('.').map(|p| p.parse::<u64>().ok());
        Some((parts.next()??, parts.next()??, parts.next()??))
    };
    std::fs::read_dir(versions).ok()?
        .filter_map(|e| e.ok())
        .filter_map(|e| parse(&e.file_name().to_string_lossy()).map(|v| (v, e.path().join("bin"))))
        .max_by_key(|(v, _)| *v)
        .map(|(_, bin)| bin)
}

#[cfg(not(windows))]
const MARK: &str = "__SHEANSUKE_PATH__";

/// The text between the two markers the shell printed (interactive shells may print banners around it).
#[cfg_attr(windows, allow(dead_code))]
fn between_marks(output: &str, mark: &str) -> Option<String> {
    let start = output.find(mark)? + mark.len();
    let end = start + output[start..].find(mark)?;
    let value = output[start..end].trim();
    (!value.is_empty() && value.contains('/')).then(|| value.to_owned())
}

/// PATH of the user's login shell, or None (no shell, timeout after 5 s, nothing printed).
#[cfg(not(windows))]
fn login_shell_path() -> Option<OsString> {
    let shell = std::env::var("SHELL").ok().filter(|s| s.starts_with('/') && Path::new(s).is_file())
        .or_else(|| ["/bin/zsh", "/bin/bash", "/bin/sh"].into_iter().find(|s| Path::new(s).is_file()).map(str::to_owned))?;
    let script = format!("echo {MARK}; /usr/bin/env printenv PATH; echo {MARK}");
    let mut child = std::process::Command::new(&shell)
        .args(["-l", "-i", "-c", &script])
        .current_dir(std::env::var_os("HOME").unwrap_or_else(|| "/".into()))
        .env("TERM", "dumb")
        .stdin(std::process::Stdio::null()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::null())
        .spawn().ok()?;
    let mut stdout = child.stdout.take()?;
    let reader = std::thread::spawn(move || { let mut text = Vec::new(); let _ = stdout.read_to_end(&mut text); text });
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(25)),
            _ => { let _ = child.kill(); let _ = child.wait(); return None; }
        }
    }
    // A background process the shell left running could keep stdout open: do not wait for it forever.
    let (send, receive) = std::sync::mpsc::channel();
    std::thread::spawn(move || { let _ = send.send(reader.join()); });
    let text = receive.recv_timeout(Duration::from_secs(1)).ok()?.ok()?;
    between_marks(&String::from_utf8_lossy(&text), MARK).map(OsString::from)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("sheansuke-exec-{tag}-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn reads_the_path_between_the_marks_only() {
        let out = "Welcome!\nlast login…\n__M__\n/opt/homebrew/bin:/usr/bin\n__M__\nbye\n";
        assert_eq!(between_marks(out, "__M__").as_deref(), Some("/opt/homebrew/bin:/usr/bin"));
        assert_eq!(between_marks("__M__\n\n__M__", "__M__"), None, "empty output is no PATH");
        assert_eq!(between_marks("__M__ /usr/bin", "__M__"), None, "a missing end mark is no PATH");
        assert_eq!(between_marks("nothing", "__M__"), None);
    }

    #[cfg(unix)]
    #[test]
    fn merges_shell_then_own_then_extra_without_repeats() {
        let merged = merge_paths(Some(OsStr::new("/a:/b")), Some(OsStr::new("/b:/c:")), &[PathBuf::from("/a"), PathBuf::from("/d")]);
        assert_eq!(merged, OsString::from("/a:/b:/c:/d"));
        assert_eq!(merge_paths(None, None, &[]), OsString::from("/usr/bin:/bin:/usr/sbin:/sbin"));
    }

    #[cfg(unix)]
    #[test]
    fn finds_only_executable_files_in_order() {
        use std::os::unix::fs::PermissionsExt;
        let (one, two) = (temp("one"), temp("two"));
        std::fs::write(one.join("codex"), "not executable").unwrap();
        std::fs::write(two.join("codex"), "#!/bin/sh\n").unwrap();
        std::fs::set_permissions(two.join("codex"), std::fs::Permissions::from_mode(0o755)).unwrap();
        std::fs::create_dir_all(one.join("claude")).unwrap();
        let path = std::env::join_paths([&one, &two]).unwrap();
        assert_eq!(find_in("codex", &path), Some(two.join("codex")), "a file without the x bit is skipped");
        assert_eq!(find_in("claude", &path), None, "a folder is not a program");
        assert_eq!(find_in("/bin/sh", &path), None, "paths are used as given");
        let _ = std::fs::remove_dir_all(one); let _ = std::fs::remove_dir_all(two);
    }

    #[test]
    fn extra_dirs_keep_existing_folders_and_the_newest_nvm_node() {
        let home = temp("home");
        for dir in [".local/bin", ".nvm/versions/node/v9.11.2/bin", ".nvm/versions/node/v20.3.0/bin", ".nvm/versions/node/v18.19.1/bin", ".nvm/versions/node/notaversion/bin"] {
            std::fs::create_dir_all(home.join(dir)).unwrap();
        }
        let dirs = extra_dirs(&home);
        assert!(dirs.contains(&home.join(".local/bin")));
        assert!(dirs.contains(&home.join(".nvm/versions/node/v20.3.0/bin")), "v20 beats v9 and v18 (numeric order): {dirs:?}");
        assert!(!dirs.iter().any(|d| d.ends_with("v9.11.2/bin") || d.ends_with("v18.19.1/bin")));
        assert!(!dirs.contains(&home.join(".cargo/bin")), "missing folders are left out");
        let _ = std::fs::remove_dir_all(home);
    }

    #[test]
    fn not_found_message_points_to_settings_for_providers() {
        let missing = std::io::Error::from(std::io::ErrorKind::NotFound);
        assert!(spawn_error("codex", &missing).contains("Ajustes › Proveedores"));
        assert!(!spawn_error("npx", &missing).contains("Ajustes"));
        assert!(spawn_error("codex", &std::io::Error::other("boom")).contains("boom"));
    }

    #[cfg(unix)]
    #[test]
    fn login_shell_path_is_read_when_a_shell_exists() {
        // Container/CI: whatever the shell, the result is either None or a PATH with at least one folder.
        if let Some(path) = login_shell_path() { assert!(std::env::split_paths(&path).count() >= 1); }
    }
}
