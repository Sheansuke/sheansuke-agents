//! "Report a bug": the public form and the diagnostics block the user pastes into it.
//!
//! The block says what a bug report needs and nothing private: app version and mode, operating system, the version of each
//! agent program, and the last few error entries of the Output log. It never carries chat or file content, tokens, the
//! user's name or the user's folders (see `redact`). It is built here, not in the page, so the same text comes out in the
//! desktop app and in the web mode; the page only copies it to the clipboard and opens the form.
use super::*;

/// The public form (a Notion form). One place for the address: the pages ask the engine for it.
pub(super) const BUG_REPORT_URL: &str = "https://sheansuke.notion.site/430c8c6daf9d81929ca5dc577c75a1d6";
/// The project's public repository, where the license, terms and FAQ are read.
const REPOSITORY_URL: &str = "https://github.com/Sheansuke/sheansuke-agents";
/// The legal pages by the name the page may ask for; anything else is refused. Fixed addresses only.
pub(super) fn legal_link(name: &str) -> Option<String> {
    if name == "repository" { return Some(REPOSITORY_URL.to_owned()); }
    let path = match name {
        "license" => "LICENSE", "notice" => "NOTICE",
        "terms" => "docs/TERMS.md", "faq" => "docs/FAQ.md", "terms-es" => "docs/TERMS.es.md", "faq-es" => "docs/FAQ.es.md",
        _ => return None,
    };
    Some(format!("{REPOSITORY_URL}/blob/main/{path}"))
}
/// "About and legal" for Settings: version, license line and the links.
pub(super) fn about() -> Value {
    let links: serde_json::Map<String, Value> = ["license", "terms", "faq", "terms-es", "faq-es", "repository"].iter().filter_map(|n| legal_link(n).map(|u| ((*n).to_owned(), json!(u)))).collect();
    json!({"version": env!("CARGO_PKG_VERSION"), "license": "Apache 2.0", "copyright": "Copyright 2026 Jean Suero (Sheansuke)", "links": links})
}
/// How many of the latest error entries go into the block, and how long each may be.
const MAX_ERRORS: usize = 8;
const MAX_ERROR_CHARS: usize = 200;
/// How long a program may take to say its version.
const VERSION_TIMEOUT: Duration = Duration::from_secs(5);

/// The address of the form and the block to paste.
pub(super) async fn report(mode: &str) -> Value {
    let (claude, codex, agy) = tokio::join!(tool_version("claude"), tool_version("codex"), tool_version("agy"));
    let os = tokio::task::spawn_blocking(os_description).await.unwrap_or_else(|_| std::env::consts::OS.to_owned());
    let errors = recent_errors();
    let mut text = format!("Sheansuke Agents {} ({mode})\nOS: {os} ({})\nClaude Code: {claude}\nCodex: {codex}\nAntigravity (agy): {agy}\n", env!("CARGO_PKG_VERSION"), std::env::consts::ARCH);
    if errors.is_empty() { text.push_str("Recent errors: none since the app started\n"); }
    else { text.push_str("Recent errors (newest last):\n"); for line in errors { text.push_str(&format!("- {line}\n")); } }
    json!({"url": BUG_REPORT_URL, "text": text})
}

/// First line of `<program> --version`, or why there is none.
async fn tool_version(program: &str) -> String {
    let mut command = exec_path::command(program);
    command.arg("--version").stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).kill_on_drop(true);
    #[cfg(windows)]
    command.creation_flags(0x08000000);
    sanitize_child(&mut command);
    let run = async { command.output().await };
    match tokio::time::timeout(VERSION_TIMEOUT, run).await {
        Ok(Ok(out)) if out.status.success() => {
            let line = String::from_utf8_lossy(&out.stdout).lines().next().unwrap_or_default().trim().chars().take(80).collect::<String>();
            if line.is_empty() { "installed (no version)".to_owned() } else { redact(&line) }
        }
        Ok(Ok(_)) => "installed, did not answer --version".to_owned(),
        Ok(Err(_)) => "not found".to_owned(),
        Err(_) => "did not answer in time".to_owned(),
    }
}

fn os_description() -> String {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        if let Ok(out) = std::process::Command::new("cmd").args(["/c", "ver"]).creation_flags(0x08000000).output() {
            let text = String::from_utf8_lossy(&out.stdout).trim().to_owned();
            if !text.is_empty() { return text.chars().take(80).collect(); }
        }
    }
    #[cfg(target_os = "macos")]
    if let Ok(out) = std::process::Command::new("sw_vers").arg("-productVersion").output() {
        let text = String::from_utf8_lossy(&out.stdout).trim().to_owned();
        if !text.is_empty() { return format!("macOS {text}"); }
    }
    #[cfg(target_os = "linux")]
    if let Ok(text) = std::fs::read_to_string("/etc/os-release") {
        if let Some(name) = text.lines().find_map(|l| l.strip_prefix("PRETTY_NAME=")) { return name.trim_matches('"').chars().take(80).collect(); }
    }
    std::env::consts::OS.to_owned()
}

/// The newest error entries of the Output log, as "time kind detail", oldest first, redacted.
fn recent_errors() -> Vec<String> {
    let page = agent_output::since(0, None);
    let mut errors: Vec<String> = page.entries.iter().filter(|e| e.level == "error").map(|e| {
        let seconds = e.time / 1000 % 86_400;
        let line = format!("{:02}:{:02}:{:02} UTC {} {}", seconds / 3600, seconds / 60 % 60, seconds % 60, e.kind, e.detail.as_deref().unwrap_or_default());
        redact(&line).chars().take(MAX_ERROR_CHARS).collect::<String>()
    }).collect();
    let skip = errors.len().saturating_sub(MAX_ERRORS);
    errors.drain(..skip);
    errors
}

/// Takes out what must not leave the computer: the user's home folder and name, secrets in addresses and anything that looks
/// like a token (28 or more letters, digits, "-" or "_" in a row, which also covers ids). Folders keep their shape ("~").
pub(super) fn redact(text: &str) -> String {
    redact_with(text, home_and_name())
}
fn home_and_name() -> (Option<String>, Option<String>) {
    let home = std::env::var(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).ok().filter(|h| h.len() > 3);
    let user = std::env::var(if cfg!(windows) { "USERNAME" } else { "USER" }).ok().filter(|u| u.len() >= 3);
    (home, user)
}
fn redact_with(text: &str, (home, user): (Option<String>, Option<String>)) -> String {
    let mut out = text.to_owned();
    for home in home.into_iter().flat_map(|h| [h.clone(), h.replace('\\', "/")]) { out = replace_ignore_case(&out, &home, "~"); }
    if let Some(user) = user { out = replace_ignore_case(&out, &user, "<user>"); }
    let mut result = String::with_capacity(out.len());
    let mut run = String::new();
    let flush = |run: &mut String, result: &mut String| { if run.len() >= 28 { result.push_str("<redacted>"); } else { result.push_str(run); } run.clear(); };
    for c in out.chars() {
        if c.is_ascii_alphanumeric() || c == '-' || c == '_' { run.push(c); } else { flush(&mut run, &mut result); result.push(c); }
    }
    flush(&mut run, &mut result);
    result
}
fn replace_ignore_case(text: &str, needle: &str, with: &str) -> String {
    if needle.is_empty() { return text.to_owned(); }
    let (low_text, low_needle) = (text.to_lowercase(), needle.to_lowercase());
    if low_text.len() != text.len() { return text.replace(needle, with); }
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    while let Some(found) = low_text[at..].find(&low_needle) {
        out.push_str(&text[at..at + found]);
        out.push_str(with);
        at += found + needle.len();
    }
    out.push_str(&text[at..]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_home_folder_the_user_name_and_token_like_strings_never_leave() {
        let who = (Some(r"C:\Users\Maria Lopez".to_owned()), Some("Maria".to_owned()));
        let line = redact_with(r"failed in C:\Users\Maria Lopez\Documents\work\a.txt for maria with http://127.0.0.1:5000/mcp/0123456789abcdef0123456789abcdef0123456789abcdef/s/files and id 3f2a9c1e-77b4-4d0e-9a52-0c1d2e3f4a5b ok", who);
        assert!(!line.to_lowercase().contains("maria") && !line.contains("0123456789abcdef"), "{line}");
        assert!(!line.contains("3f2a9c1e"), "{line}");
        assert!(line.contains(r"~\Documents\work\a.txt") && line.contains("<user>") && line.contains("/mcp/<redacted>/s/files"), "{line}");
        assert_eq!(redact_with("plain short words only", (None, None)), "plain short words only");
        assert_eq!(redact_with("C:/Users/Maria Lopez/x", (Some(r"C:\Users\Maria Lopez".to_owned()), None)), "~/x", "forward-slash form of the home folder");
    }

    #[test]
    fn only_the_named_legal_pages_have_an_address() {
        assert_eq!(legal_link("license").as_deref(), Some("https://github.com/Sheansuke/sheansuke-agents/blob/main/LICENSE"));
        assert_eq!(legal_link("terms").as_deref(), Some("https://github.com/Sheansuke/sheansuke-agents/blob/main/docs/TERMS.md"));
        assert_eq!(legal_link("faq-es").as_deref(), Some("https://github.com/Sheansuke/sheansuke-agents/blob/main/docs/FAQ.es.md"));
        assert_eq!(legal_link("repository").as_deref(), Some(REPOSITORY_URL));
        assert!(legal_link("terms-es").is_some() && legal_link("faq").is_some() && legal_link("notice").is_some());
        for other in ["", "http://evil.example", "../x", "License", "bug"] { assert_eq!(legal_link(other), None, "{other}"); }
        let about = about();
        assert_eq!(about["license"], "Apache 2.0");
        assert_eq!(about["links"].as_object().map(|l| l.len()), Some(6));
        assert_eq!(about["version"], env!("CARGO_PKG_VERSION"));
    }

    #[test]
    fn the_report_names_the_form_the_version_and_the_programs() {
        let report = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap().block_on(report("test"));
        assert_eq!(report["url"], BUG_REPORT_URL);
        let text = report["text"].as_str().unwrap();
        assert!(text.starts_with(&format!("Sheansuke Agents {} (test)", env!("CARGO_PKG_VERSION"))), "{text}");
        for needle in ["OS: ", "Claude Code: ", "Codex: ", "Antigravity (agy): ", "Recent errors"] { assert!(text.contains(needle), "{needle} in {text}"); }
        let home = std::env::var(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).unwrap_or_default();
        assert!(home.len() < 4 || !text.to_lowercase().contains(&home.to_lowercase()), "the home folder must not appear");
    }

    #[test]
    fn only_error_entries_become_recent_errors_and_they_are_redacted() {
        agent_output::push(agent_output::Event::new("chat", "chat.failed", "error").detail("boom at C:/x/token0123456789012345678901234567890"));
        agent_output::push(agent_output::Event::new("chat", "chat.started", "info").detail("not an error"));
        let errors = recent_errors();
        assert!(errors.iter().any(|e| e.contains("chat.failed") && e.contains("<redacted>")), "{errors:?}");
        assert!(!errors.iter().any(|e| e.contains("not an error")));
        assert!(errors.len() <= MAX_ERRORS);
    }
}
