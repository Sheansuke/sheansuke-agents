//! The user's own terminals in the bottom panel: real shells of this machine (PowerShell, cmd, Git Bash, WSL…) run in a
//! pseudo console (ConPTY on Windows) owned by the engine, so they keep running when the department changes or the page
//! reloads, and end with the app. The UI can only pick a detected shell by id, type into a terminal it opened, resize,
//! rename and close it: there is no way to run a given command line or program through this module.

use portable_pty::{ChildKiller, CommandBuilder, MasterPty, PtySize, native_pty_system};
use serde::Serialize;
use std::{
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::{Arc, Mutex, OnceLock},
};
use tokio::sync::broadcast;

pub(super) const MAX_TERMINALS: usize = 12;
pub(super) const MAX_NAME_CHARS: usize = 40;
/// Largest single input message (a paste); bigger ones are refused, not cut.
pub(super) const MAX_INPUT_BYTES: usize = 64 * 1024;
/// Lines kept above the screen per terminal and redrawn when a view attaches (reload, reopened panel).
const SCROLLBACK_LINES: usize = 3000;

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub(super) struct Shell {
    pub id: String,
    pub name: String,
    #[serde(skip)] pub program: PathBuf,
    #[serde(skip)] pub args: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct TerminalInfo {
    pub id: String,
    pub name: String,
    pub shell_id: String,
    pub shell_name: String,
    pub cwd: String,
    pub created_at: u64,
    pub running: bool,
    #[serde(skip_serializing_if = "Option::is_none")] pub exit_code: Option<u32>,
}

/// What a view receives after attaching.
#[derive(Debug, Clone)]
pub(super) enum Output { Data(String), Exit(Option<u32>) }

/// `answered`: the pseudo console's start-up cursor query was answered (see emit).
/// `parser` mirrors what the shell drew (screen, cursor, modes and scrollback), so a view attaching later gets the
/// same picture with the cursor where the shell has it, whatever happened before.
struct Screen { parser: vt100::Parser, running: bool, exit_code: Option<u32>, answered: bool }

struct Terminal {
    info: Mutex<TerminalInfo>,
    writer: Mutex<Box<dyn Write + Send>>,
    /// Dropped when the shell ends (on Windows that closes the pseudo console, which ends the reader).
    master: Mutex<Option<Box<dyn MasterPty + Send>>>,
    killer: Mutex<Box<dyn ChildKiller + Send + Sync>>,
    /// History and live output share this lock so an attaching view gets no gap and no repeat.
    screen: Mutex<Screen>,
    live: broadcast::Sender<Output>,
}

fn terminals() -> &'static Mutex<Vec<Arc<Terminal>>> {
    static ALL: OnceLock<Mutex<Vec<Arc<Terminal>>>> = OnceLock::new();
    ALL.get_or_init(|| Mutex::new(Vec::new()))
}
fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> { m.lock().unwrap_or_else(|e| e.into_inner()) }
fn find(id: &str) -> Result<Arc<Terminal>, String> {
    lock(terminals()).iter().find(|t| lock(&t.info).id == id).cloned().ok_or_else(|| "terminal.notFound".to_owned())
}
fn now_ms() -> u64 { std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0) }

// ---------------------------------------------------------------------------------------------------------------
// Shell detection
// ---------------------------------------------------------------------------------------------------------------

/// Shells installed on this machine, in the order the UI offers them (the first is the default). Detected once.
pub(super) fn shells() -> Vec<Shell> {
    static FOUND: OnceLock<Vec<Shell>> = OnceLock::new();
    FOUND.get_or_init(detect).clone()
}

#[cfg(windows)]
fn on_path(exe: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path).map(|dir| dir.join(exe)).find(|p| p.is_file())
}
fn shell(id: &str, name: &str, program: PathBuf, args: &[&str]) -> Shell {
    Shell { id: id.into(), name: name.into(), program, args: args.iter().map(|a| a.to_string()).collect() }
}

#[cfg(windows)]
fn detect() -> Vec<Shell> {
    let env_path = |key: &str| std::env::var_os(key).map(PathBuf::from);
    let mut found = Vec::new();
    let pwsh = on_path("pwsh.exe").or_else(|| {
        [env_path("ProgramFiles"), env_path("ProgramW6432")].into_iter().flatten().map(|p| p.join("PowerShell").join("7").join("pwsh.exe")).find(|p| p.is_file())
    });
    if let Some(p) = pwsh { found.push(shell("pwsh", "PowerShell 7", p, &["-NoLogo"])); }
    let system = env_path("SystemRoot").unwrap_or_else(|| PathBuf::from(r"C:\Windows")).join("System32");
    let windows_ps = system.join(r"WindowsPowerShell\v1.0\powershell.exe");
    if windows_ps.is_file() { found.push(shell("powershell", "Windows PowerShell", windows_ps, &["-NoLogo"])); }
    let cmd = env_path("ComSpec").filter(|p| p.is_file()).unwrap_or_else(|| system.join("cmd.exe"));
    if cmd.is_file() { found.push(shell("cmd", "Command Prompt", cmd, &[])); }
    if let Some(bash) = git_bash() { found.push(shell("git-bash", "Git Bash", bash, &["--login", "-i"])); }
    let wsl = system.join("wsl.exe");
    if wsl.is_file() {
        for distro in wsl_distros(&wsl) {
            let id = format!("wsl:{distro}");
            found.push(shell(&id, &format!("WSL · {distro}"), wsl.clone(), &["-d", &distro]));
        }
    }
    found
}

#[cfg(windows)]
fn git_bash() -> Option<PathBuf> {
    let env_path = |key: &str| std::env::var_os(key).map(PathBuf::from);
    // git.exe lives in <Git>\cmd or <Git>\bin; bash.exe in <Git>\bin.
    let from_git = on_path("git.exe").and_then(|git| git.parent()?.parent().map(|root| root.join("bin").join("bash.exe")));
    let installed = [env_path("ProgramFiles"), env_path("ProgramW6432"), env_path("LOCALAPPDATA").map(|p| p.join("Programs"))]
        .into_iter().flatten().map(|p| p.join("Git").join("bin").join("bash.exe"));
    from_git.into_iter().chain(installed).find(|p| p.is_file())
}

/// Installed WSL distributions ("wsl -l -q" writes UTF-16). Names are checked so they can only be passed to "-d".
#[cfg(windows)]
fn wsl_distros(wsl: &Path) -> Vec<String> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let Ok(out) = std::process::Command::new(wsl).args(["-l", "-q"]).creation_flags(CREATE_NO_WINDOW).stdin(std::process::Stdio::null()).stderr(std::process::Stdio::null()).output() else { return Vec::new() };
    if !out.status.success() { return Vec::new(); }
    parse_wsl_list(&out.stdout)
}

/// Parses the output of "wsl -l -q": UTF-16LE (sometimes UTF-8), one distribution per line.
/// Only called on Windows, but kept on every platform so its tests run everywhere.
#[cfg_attr(not(windows), allow(dead_code))]
pub(super) fn parse_wsl_list(bytes: &[u8]) -> Vec<String> {
    let text = if bytes.len() >= 2 && bytes.len() % 2 == 0 && bytes.iter().skip(1).step_by(2).filter(|b| **b == 0).count() * 2 >= bytes.len() / 2 {
        String::from_utf16_lossy(&bytes.chunks(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect::<Vec<_>>())
    } else { String::from_utf8_lossy(bytes).into_owned() };
    text.lines().map(|l| l.trim_matches(|c: char| c.is_whitespace() || c == '\u{feff}' || c == '\0').to_owned())
        .filter(|l| !l.is_empty() && l.len() <= 64 && l.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.')))
        .collect()
}

#[cfg(not(windows))]
fn detect() -> Vec<Shell> {
    let mut found = Vec::new();
    if let Some(own) = std::env::var_os("SHELL").map(PathBuf::from).filter(|p| p.is_file()) {
        let name = own.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "shell".into());
        found.push(shell(&name.clone(), &name, own, &["-l"]));
    }
    for (id, path) in [("bash", "/bin/bash"), ("zsh", "/bin/zsh"), ("sh", "/bin/sh")] {
        if Path::new(path).is_file() && !found.iter().any(|s: &Shell| s.id == id) { found.push(shell(id, id, PathBuf::from(path), &[])); }
    }
    found
}

// ---------------------------------------------------------------------------------------------------------------
// Sessions
// ---------------------------------------------------------------------------------------------------------------

pub(super) fn list() -> Vec<TerminalInfo> { lock(terminals()).iter().map(|t| lock(&t.info).clone()).collect() }

/// A terminal with what it shows as plain text (for the bottom panel's "download .log" and "copy").
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct TerminalText { #[serde(flatten)] pub info: TerminalInfo, pub text: String }

/// Every terminal's scrollback (up to SCROLLBACK_LINES) and screen as plain text: no colors or escape codes, trailing
/// spaces and empty lines at the end removed. It is what the shell printed, so it may contain secrets the user typed or
/// a program showed.
pub(super) fn texts() -> Vec<TerminalText> {
    let all: Vec<Arc<Terminal>> = lock(terminals()).clone();
    all.iter().map(|t| { let text = plain_text(&mut lock(&t.screen).parser); TerminalText { info: lock(&t.info).clone(), text } }).collect()
}

/// The parser's scrollback then screen, as plain lines.
pub(super) fn plain_text(parser: &mut vt100::Parser) -> String {
    let screen = parser.screen_mut();
    let cols = screen.size().1.get();
    let mut lines: Vec<String> = Vec::new();
    screen.set_scrollback(usize::MAX);
    let depth = screen.scrollback();
    for offset in (1..=depth).rev() {
        screen.set_scrollback(offset);
        lines.push(screen.rows(0, cols).next().unwrap_or_default());
    }
    screen.set_scrollback(0);
    lines.extend(screen.rows(0, cols));
    let mut lines: Vec<String> = lines.into_iter().map(|l| l.trim_end().to_owned()).collect();
    while lines.last().is_some_and(String::is_empty) { lines.pop(); }
    lines.join("\n")
}

/// A name the user typed: trimmed, no control characters, 1..=MAX_NAME_CHARS characters.
pub(super) fn clean_name(name: &str) -> Result<String, String> {
    let clean = name.trim();
    if clean.is_empty() || clean.chars().count() > MAX_NAME_CHARS || clean.chars().any(char::is_control) { return Err("terminal.invalidName".into()); }
    Ok(clean.to_owned())
}
fn clamp_size(cols: u16, rows: u16) -> PtySize { PtySize { cols: cols.clamp(10, 500), rows: rows.clamp(3, 300), pixel_width: 0, pixel_height: 0 } }

/// Opens a new terminal with a detected shell in `cwd` (the active department's folder, or the user folder).
pub(super) fn create(shell_id: &str, cwd: &Path, cols: u16, rows: u16) -> Result<TerminalInfo, String> {
    let shell = shells().into_iter().find(|s| s.id == shell_id).ok_or("terminal.unknownShell")?;
    if lock(terminals()).len() >= MAX_TERMINALS { return Err("terminal.tooMany".into()); }
    let size = clamp_size(cols, rows);
    let pair = native_pty_system().openpty(size).map_err(|e| { eprintln!("[sheansuke] No se pudo abrir la terminal: {e}"); "terminal.openFailed".to_owned() })?;
    let mut command = CommandBuilder::new(&shell.program);
    command.args(&shell.args);
    if cwd.is_dir() { command.cwd(cwd); }
    command.env("TERM", "xterm-256color");
    command.env("COLORTERM", "truecolor");
    let mut child = pair.slave.spawn_command(command).map_err(|e| { eprintln!("[sheansuke] No se pudo iniciar {}: {e}", shell.name); "terminal.startFailed".to_owned() })?;
    drop(pair.slave);
    let reader = pair.master.try_clone_reader().map_err(|_| "terminal.openFailed".to_owned())?;
    let writer = pair.master.take_writer().map_err(|_| "terminal.openFailed".to_owned())?;
    let count = lock(terminals()).iter().filter(|t| lock(&t.info).shell_id == shell.id).count();
    let info = TerminalInfo {
        id: uuid::Uuid::new_v4().to_string(),
        name: if count == 0 { shell.name.clone() } else { format!("{} {}", shell.name, count + 1) },
        shell_id: shell.id.clone(), shell_name: shell.name.clone(), cwd: cwd.display().to_string(), created_at: now_ms(), running: true, exit_code: None,
    };
    let (live, _) = broadcast::channel(256);
    let terminal = Arc::new(Terminal {
        info: Mutex::new(info.clone()), writer: Mutex::new(writer), master: Mutex::new(Some(pair.master)), killer: Mutex::new(child.clone_killer()),
        screen: Mutex::new(Screen { parser: new_parser(size), running: true, exit_code: None, answered: false }), live,
    });
    // Reader: decodes UTF-8 across reads and keeps the screen mirror.
    let reading = terminal.clone();
    std::thread::spawn(move || read_output(reader, &reading));
    // Waiter: when the shell ends, record it and release the pseudo console so the reader stops.
    let waiting = terminal.clone();
    std::thread::spawn(move || {
        let code = child.wait().ok().map(|s| s.exit_code());
        lock(&waiting.master).take();
        finish(&waiting, code);
    });
    lock(terminals()).push(terminal);
    Ok(info)
}

fn read_output(mut reader: Box<dyn Read + Send>, terminal: &Terminal) {
    let mut buf = [0u8; 8192];
    let mut pending: Vec<u8> = Vec::new();
    loop {
        let n = match reader.read(&mut buf) { Ok(0) | Err(_) => break, Ok(n) => n };
        pending.extend_from_slice(&buf[..n]);
        let text = take_utf8(&mut pending);
        if !text.is_empty() { emit(terminal, text); }
    }
    if !pending.is_empty() { emit(terminal, String::from_utf8_lossy(&pending).into_owned()); }
}

/// The complete UTF-8 text at the start of `pending`; an incomplete trailing sequence stays for the next read.
pub(super) fn take_utf8(pending: &mut Vec<u8>) -> String {
    let mut text = String::new();
    loop {
        match std::str::from_utf8(pending) {
            Ok(all) => { text.push_str(all); pending.clear(); return text; }
            Err(e) => {
                let valid = e.valid_up_to();
                text.push_str(std::str::from_utf8(&pending[..valid]).expect("checked above"));
                match e.error_len() {
                    // Invalid bytes: replace them and continue.
                    Some(bad) => { text.push('\u{fffd}'); pending.drain(..valid + bad); }
                    // Incomplete sequence at the end: wait for more bytes.
                    None => { pending.drain(..valid); return text; }
                }
            }
        }
    }
}

/// ConPTY's cursor position query ("Device Status Report").
const CURSOR_QUERY: &str = "\u{1b}[6n";

fn emit(terminal: &Terminal, mut text: String) {
    let mut screen = lock(&terminal.screen);
    // At start-up ConPTY asks where the cursor is and waits for the answer before showing anything. The engine answers
    // that first query itself (a new screen starts at 1;1) and keeps it from the views: a view attaching later
    // could otherwise answer it again and the answer would reach the shell as typed text. Later queries go to the view.
    if !screen.answered {
        if let Some(at) = text.find(CURSOR_QUERY) {
            text.replace_range(at..at + CURSOR_QUERY.len(), "");
            screen.answered = true;
            let mut writer = lock(&terminal.writer);
            let _ = writer.write_all(b"\x1b[1;1R").and_then(|_| writer.flush());
        }
    }
    if text.is_empty() { return; }
    screen.parser.process(text.as_bytes());
    let _ = terminal.live.send(Output::Data(text));
}

fn new_parser(size: PtySize) -> vt100::Parser {
    let dim = |v: u16| std::num::NonZeroU16::new(v).unwrap_or(std::num::NonZeroU16::MIN);
    vt100::Parser::new(dim(size.rows), dim(size.cols), SCROLLBACK_LINES)
}

/// Escape codes that redraw the parser's state on a reset terminal of the same size: the scrollback lines first
/// (pushed above the screen), then the screen itself with its colors, cursor and input modes.
pub(super) fn snapshot(parser: &mut vt100::Parser) -> String {
    let screen = parser.screen_mut();
    let (rows, cols) = screen.size();
    let mut out = String::new();
    screen.set_scrollback(usize::MAX);
    let depth = screen.scrollback();
    for offset in (1..=depth).rev() {
        screen.set_scrollback(offset);
        if let Some(line) = screen.rows_formatted(0, cols.get()).next() { out.push_str(&line); }
        out.push_str("\x1b[m\r\n");
    }
    screen.set_scrollback(0);
    if depth > 0 { for _ in 1..rows.get() { out.push_str("\r\n"); } }
    out.push_str(&screen.state_formatted());
    out
}

fn finish(terminal: &Terminal, code: Option<u32>) {
    {
        let mut screen = lock(&terminal.screen);
        screen.running = false;
        screen.exit_code = code;
        let _ = terminal.live.send(Output::Exit(code));
    }
    let mut info = lock(&terminal.info);
    info.running = false;
    info.exit_code = code;
}

/// History to draw first and the live output after it.
pub(super) fn attach(id: &str) -> Result<(String, Option<Option<u32>>, broadcast::Receiver<Output>), String> {
    let terminal = find(id)?;
    let mut screen = lock(&terminal.screen);
    let ended = if screen.running { None } else { Some(screen.exit_code) };
    let picture = snapshot(&mut screen.parser);
    Ok((picture, ended, terminal.live.subscribe()))
}

pub(super) fn input(id: &str, data: &str) -> Result<(), String> {
    if data.len() > MAX_INPUT_BYTES { return Err("terminal.inputTooLarge".into()); }
    let terminal = find(id)?;
    if !lock(&terminal.screen).running { return Err("terminal.ended".into()); }
    let mut writer = lock(&terminal.writer);
    writer.write_all(data.as_bytes()).and_then(|_| writer.flush()).map_err(|_| "terminal.writeFailed".to_owned())
}

pub(super) fn resize(id: &str, cols: u16, rows: u16) -> Result<(), String> {
    let terminal = find(id)?;
    let size = clamp_size(cols, rows);
    let master = lock(&terminal.master);
    let Some(m) = master.as_ref() else { return Ok(()) };
    // Same lock order as the reader (screen, then output) so the mirror changes size between two outputs.
    let mut screen = lock(&terminal.screen);
    m.resize(size).map_err(|_| "terminal.resizeFailed".to_owned())?;
    let dim = |v: u16| std::num::NonZeroU16::new(v).unwrap_or(std::num::NonZeroU16::MIN);
    screen.parser.set_size(dim(size.rows), dim(size.cols));
    Ok(())
}

pub(super) fn rename(id: &str, name: &str) -> Result<TerminalInfo, String> {
    let name = clean_name(name)?;
    let terminal = find(id)?;
    let mut info = lock(&terminal.info);
    info.name = name;
    Ok(info.clone())
}

/// Ends the shell (if it still runs) and forgets the terminal.
pub(super) fn close(id: &str) -> Result<(), String> {
    let terminal = find(id)?;
    lock(terminals()).retain(|t| !Arc::ptr_eq(t, &terminal));
    if lock(&terminal.screen).running { let _ = lock(&terminal.killer).kill(); }
    Ok(())
}

/// Ends every shell (engine shutdown).
pub(super) fn close_all() {
    let all: Vec<_> = std::mem::take(&mut *lock(terminals()));
    for terminal in all { if lock(&terminal.screen).running { let _ = lock(&terminal.killer).kill(); } }
}

/// The folder a new terminal starts in: the department's folder when it exists, otherwise the user folder.
pub(super) fn start_folder(department_folder: Option<PathBuf>) -> PathBuf {
    department_folder.filter(|p| p.is_dir())
        .or_else(|| std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(PathBuf::from).filter(|p| p.is_dir()))
        .unwrap_or_else(|| std::env::temp_dir())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn utf8_split_across_reads_is_joined() {
        let bytes = "año ✓".as_bytes();
        let mut pending = bytes[..2].to_vec(); // "a" + first byte of "ñ"
        assert_eq!(take_utf8(&mut pending), "a");
        assert_eq!(pending.len(), 1);
        let rest = &bytes[2..];
        pending.extend_from_slice(rest);
        assert_eq!(take_utf8(&mut pending), "ño ✓");
        assert!(pending.is_empty());
        let mut bad = vec![b'o', 0xff, b'k'];
        assert_eq!(take_utf8(&mut bad), "o\u{fffd}k");
    }
    #[test]
    fn plain_text_has_scrollback_then_screen_without_escape_codes() {
        let mut parser = vt100::Parser::new(std::num::NonZeroU16::new(3).unwrap(), std::num::NonZeroU16::new(20).unwrap(), 100);
        parser.process(b"line 1\r\n\x1b[31mline 2\x1b[m\r\nline 3\r\nline 4   \r\n");
        assert_eq!(plain_text(&mut parser), "line 1\nline 2\nline 3\nline 4");
        assert_eq!(parser.screen().scrollback(), 0, "the live mirror is left at the bottom");
        let mut empty = vt100::Parser::new(std::num::NonZeroU16::new(3).unwrap(), std::num::NonZeroU16::new(20).unwrap(), 100);
        assert_eq!(plain_text(&mut empty), "");
    }

    #[test]
    fn a_snapshot_redraws_screen_cursor_and_scrollback() {
        let size = PtySize { rows: 4, cols: 20, pixel_width: 0, pixel_height: 0 };
        let mut live = new_parser(size);
        live.process(b"line 1\r\nline 2\r\nline 3\r\n\x1b[31mred\x1b[m line 4\r\nline 5\r\nprompt> ab\x1b[2D");
        let picture = snapshot(&mut live);
        let mut view = vt100::Parser::new(std::num::NonZeroU16::new(4).unwrap(), std::num::NonZeroU16::new(20).unwrap(), 100);
        view.process(picture.as_bytes());
        assert_eq!(view.screen().contents(), live.screen().contents());
        assert_eq!(view.screen().cursor_position(), live.screen().cursor_position());
        assert_eq!(view.screen().cursor_position(), (3, 8));
        assert!(picture.starts_with("line 1"), "scrollback comes first: {picture:?}");
        assert_eq!(live.screen().scrollback(), 0, "the live mirror is left at the bottom");
    }
    #[test]
    fn names_are_checked() {
        assert_eq!(clean_name("  Build  ").unwrap(), "Build");
        assert!(clean_name("   ").is_err());
        assert!(clean_name("a\u{1b}[31m").is_err());
        assert!(clean_name(&"x".repeat(MAX_NAME_CHARS + 1)).is_err());
    }
    #[test]
    fn wsl_list_is_parsed_from_utf16_and_unsafe_names_are_dropped() {
        let text = "\u{feff}Ubuntu-22.04\r\ndocker-desktop\r\nbad name;rm\r\n\r\n";
        let utf16: Vec<u8> = text.encode_utf16().flat_map(|u| u.to_le_bytes()).collect();
        assert_eq!(parse_wsl_list(&utf16), vec!["Ubuntu-22.04", "docker-desktop"]);
        assert_eq!(parse_wsl_list(b"Debian\n"), vec!["Debian"]);
    }
    #[test]
    fn unknown_shells_and_terminals_are_refused() {
        assert_eq!(create("--not-a-shell", Path::new("."), 80, 24).unwrap_err(), "terminal.unknownShell");
        assert_eq!(input("missing", "ls").unwrap_err(), "terminal.notFound");
        assert!(close("missing").is_err());
    }
    /// Opens the first detected shell for real, types a command and reads its output (local shells only, no network).
    #[test]
    fn a_detected_shell_runs_in_a_pseudo_console() {
        let Some(shell) = shells().into_iter().next() else { return };
        let info = create(&shell.id, &std::env::temp_dir(), 80, 24).unwrap();
        let (_, _, mut live) = attach(&info.id).unwrap();
        input(&info.id, "echo sheansuke-terminal-ok\r").unwrap();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
        let mut seen = String::new();
        while std::time::Instant::now() < deadline && seen.matches("sheansuke-terminal-ok").count() < 2 {
            match live.try_recv() { Ok(Output::Data(d)) => seen.push_str(&d), Ok(Output::Exit(_)) => break, Err(_) => std::thread::sleep(std::time::Duration::from_millis(50)) }
        }
        let picture = attach(&info.id).unwrap().0;
        close(&info.id).unwrap();
        assert!(picture.contains("sheansuke-terminal-ok"), "output was: {seen:?}");
        assert!(!seen.contains(CURSOR_QUERY), "the start-up query is answered by the engine");
        assert!(list().iter().all(|t| t.id != info.id));
    }
}
