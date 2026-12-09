//! "Report a bug": the public form and the diagnostics block the user pastes into it.
//!
//! The block says what a bug report needs: app version and mode, operating system, the version of each agent program, and the
//! last few error entries of the Output log. Chat and file content are never read into it, and every piece of free text goes
//! through `redact`, which tries to remove keys, tokens, addresses, the user's name and folder paths. That is a best effort,
//! not a promise: the page shows the whole text first and the user decides what to copy and send, nothing is sent from here.
//! It is built here, not in the page, so the same text comes out in the desktop app and in the web mode.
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
    let os = redact(&tokio::task::spawn_blocking(os_description).await.unwrap_or_else(|_| std::env::consts::OS.to_owned()));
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

/// Takes out what must not leave the computer. This is a best effort and not a guarantee: the page shows the whole text
/// before anything is copied, and the user reads it. In order: credentials inside addresses, the user's home folder and
/// name, values after words like key/token/secret/password/authorization, e-mail addresses, absolute folder paths (only
/// the app's own data folder keeps its name) and anything that looks like a token: known key prefixes (`shg_`, `sk-`,
/// `ghp_`, `xox*-`, `AKIA`, `AIza`, ...), JWTs and long runs of letters and digits (which also covers ids).
pub(super) fn redact(text: &str) -> String {
    redact_with(text, home_and_name())
}
fn home_and_name() -> (Option<String>, Option<String>) {
    let home = std::env::var(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).ok().filter(|h| h.len() > 3);
    let user = std::env::var(if cfg!(windows) { "USERNAME" } else { "USER" }).ok().filter(|u| u.len() >= 3);
    (home, user)
}
fn redact_with(text: &str, (home, user): (Option<String>, Option<String>)) -> String {
    let mut out: String = text.chars().filter(|c| !c.is_control() || matches!(c, '\n' | '\t')).collect();
    out = redact_url_credentials(&out);
    for home in home.into_iter().flat_map(|h| [h.clone(), h.replace('\\', "/")]) { out = replace_ignore_case(&out, home.trim_end_matches(['\\', '/']), "~"); }
    if let Some(user) = user { out = replace_ignore_case(&out, &user, "<user>"); }
    out = redact_keyword_values(&out);
    out = redact_emails(&out);
    out = redact_paths(&out);
    redact_tokens(&out)
}

const REDACTED: &str = "<redacted>";
fn is_word(c: char) -> bool { c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | '+') }
fn starts_at(chars: &[char], at: usize, needle: &str) -> bool {
    let mut k = at;
    for n in needle.chars() { if chars.get(k) != Some(&n) { return false; } k += 1; }
    true
}

/// `scheme://user:password@host/...` keeps the scheme and the host and loses the credentials.
fn redact_url_credentials(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find("://") {
        let (head, tail) = rest.split_at(at + 3);
        out.push_str(head);
        let end = tail.find(|c: char| c.is_whitespace() || matches!(c, '/' | '?' | '#' | '"' | '\'' | '<' | '>')).unwrap_or(tail.len());
        match tail[..end].rfind('@') {
            Some(i) => { out.push_str(REDACTED); rest = &tail[i..]; }
            None => rest = tail,
        }
    }
    out.push_str(rest);
    out
}

/// The value after `key=`, `"password": "..."`, `Authorization: Bearer ...`, `?token=...` and the like.
const SECRET_WORDS: [&str; 11] = ["key", "token", "secret", "password", "passwd", "pwd", "authorization", "bearer", "cookie", "credential", "passphrase"];
fn redact_keyword_values(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let lower: Vec<char> = chars.iter().map(|c| c.to_ascii_lowercase()).collect();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while i < chars.len() {
        if let Some(word) = SECRET_WORDS.iter().find(|w| starts_at(&lower, i, w)) {
            if let Some((start, end)) = value_after(&chars, &lower, i + word.len(), matches!(*word, "authorization" | "bearer")) {
                out.extend(&chars[i..start]);
                out.push_str(REDACTED);
                i = end;
                continue;
            }
        }
        out.push(chars[i]);
        i += 1;
    }
    out
}
/// Where the secret value starts and ends after a keyword that ends at `at`, if there is one.
fn value_after(chars: &[char], lower: &[char], at: usize, spaced: bool) -> Option<(usize, usize)> {
    let mut j = at;
    while chars.get(j).is_some_and(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-')) { j += 1; }
    if matches!(chars.get(j), Some('"' | '\'')) { j += 1; }
    while matches!(chars.get(j), Some(' ' | '\t')) { j += 1; }
    let separated = matches!(chars.get(j), Some(':' | '='));
    if separated { j += 1; if chars.get(j) == Some(&'=') { j += 1; } } else if !spaced { return None; }
    while matches!(chars.get(j), Some(' ' | '\t' | '"' | '\'')) { j += 1; }
    for scheme in ["bearer ", "basic ", "token ", "digest "] { if starts_at(lower, j, scheme) { j += scheme.len(); break; } }
    let start = j;
    while chars.get(j).is_some_and(|c| !c.is_whitespace() && !matches!(c, '"' | '\'' | ',' | ';' | '&' | ')' | ']' | '}' | '<' | '>')) { j += 1; }
    let value = &chars[start..j];
    if value.is_empty() || value.first() == Some(&'<') { return None; }
    // Without a ":" or "=" the word is probably prose ("authorization failed"), so only something that looks like a secret goes.
    if !separated && !(value.len() >= 20 || (value.len() >= 6 && value.iter().any(|c| c.is_ascii_digit()))) { return None; }
    Some((start, j))
}

/// `name@example.com` becomes `<email>`.
fn redact_emails(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out: Vec<char> = Vec::with_capacity(chars.len());
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '@' {
            let local = out.iter().rev().take_while(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '%' | '+' | '-')).count();
            let mut end = i + 1;
            while chars.get(end).is_some_and(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-')) { end += 1; }
            while end > i + 1 && matches!(chars[end - 1], '.' | '-') { end -= 1; }
            if local > 0 && chars[i + 1..end].contains(&'.') {
                out.truncate(out.len() - local);
                out.extend("<email>".chars());
                i = end;
                continue;
            }
        }
        out.push(chars[i]);
        i += 1;
    }
    out.into_iter().collect()
}

/// Absolute folder paths become `<path>`; only the app's own data folder (`~/.sheansukeagents`) keeps its name.
fn redact_paths(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while i < chars.len() {
        if let Some(end) = path_end(&chars, i) { out.push_str("<path>"); i = end; } else { out.push(chars[i]); i += 1; }
    }
    out
}
fn path_end(c: &[char], i: usize) -> Option<usize> {
    let prev = if i == 0 { None } else { Some(c[i - 1]) };
    let at = |k: usize| c.get(k).copied();
    let word_before = prev.is_some_and(|p| p.is_alphanumeric() || matches!(p, '_' | '-' | '.' | '~' | '$'));
    let slash_before = matches!(prev, Some('/' | '\\'));
    let first = c[i];
    let drive = first.is_ascii_alphabetic() && at(i + 1) == Some(':') && matches!(at(i + 2), Some('\\' | '/')) && !word_before;
    let unc = first == '\\' && at(i + 1) == Some('\\') && at(i + 2).is_some_and(|n| n.is_alphanumeric()) && !word_before && !slash_before;
    let home = first == '~' && matches!(at(i + 1), Some('/' | '\\')) && !word_before && !slash_before && !starts_at(c, i + 2, ".sheansukeagents");
    let unix = first == '/' && !word_before && !slash_before && prev != Some(':') && at(i + 1).is_some_and(|n| n.is_alphanumeric() || matches!(n, '_' | '.' | '-'));
    if !(drive || unc || home || unix) { return None; }
    let stops = |ch: char| ch.is_whitespace() || matches!(ch, '"' | '\'' | '<' | '>' | '|' | '*' | '?' | '`');
    let mut j = i + 1;
    loop {
        while j < c.len() && !stops(c[j]) { j += 1; }
        // A folder name with spaces ("C:\Program Files\x"): the next word belongs to the path if it has a separator of its own.
        if c.get(j) == Some(&' ') {
            let mut k = j + 1;
            while k < c.len() && !stops(c[k]) { k += 1; }
            let word: String = c[j + 1..k].iter().collect();
            if k > j + 1 && (word.contains('/') || word.contains('\\')) && !word.contains("://") { j = k; continue; }
        }
        break;
    }
    while j > i + 1 && matches!(c[j - 1], '.' | ',' | ';' | ':' | ')' | ']' | '}' | '!') { j -= 1; }
    if unix {
        // "/api/chats" is a route and "/a" alone is not a place: a folder needs two parts and is not one of the app's routes.
        let text: String = c[i..j].iter().collect();
        let first_part = text[1..].split('/').next().unwrap_or_default();
        if text.matches('/').count() < 2 || matches!(first_part, "api" | "mcp" | "ws" | "s") { return None; }
    }
    Some(j)
}

/// Words that are keys by their shape: known prefixes, JWTs and long runs of letters and digits.
fn redact_tokens(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut word = String::new();
    for c in text.chars() {
        if is_word(c) { word.push(c); } else { flush_word(&mut word, &mut out); out.push(c); }
    }
    flush_word(&mut word, &mut out);
    out
}
fn flush_word(word: &mut String, out: &mut String) {
    if word.is_empty() { return; }
    if has_secret_prefix(word) { out.push_str(REDACTED); }
    else {
        let parts: Vec<&str> = word.split('.').map(|p| if p.len() >= 28 { REDACTED } else { p }).collect();
        out.push_str(&parts.join("."));
    }
    word.clear();
}
fn has_secret_prefix(word: &str) -> bool {
    let long = |min: usize| word.len() >= min;
    let alnum_upper = |from: usize| word.len() >= from + 16 && word[from..].chars().take(16).all(|c| c.is_ascii_uppercase() || c.is_ascii_digit());
    (word.starts_with("eyJ") && long(17)) || (word.starts_with("shg_") && long(8)) || (word.starts_with("sk-") && long(11))
        || ["sk_live_", "sk_test_", "pk_live_", "rk_live_"].iter().any(|p| word.starts_with(p) && long(16))
        || ["ghp_", "gho_", "ghu_", "ghs_", "ghr_", "github_pat_", "npm_", "hf_"].iter().any(|p| word.starts_with(p) && long(p.len() + 12))
        || ((word.starts_with("xoxa-") || word.starts_with("xoxb-") || word.starts_with("xoxp-") || word.starts_with("xoxr-") || word.starts_with("xoxs-") || word.starts_with("xapp-")) && long(12))
        || ((word.starts_with("AKIA") || word.starts_with("ASIA")) && alnum_upper(4))
        || (word.starts_with("AIza") && long(30)) || (word.starts_with("glpat-") && long(14))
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

    fn who() -> (Option<String>, Option<String>) { (Some(r"C:\Users\Maria Lopez".to_owned()), Some("Maria".to_owned())) }
    fn gone(text: &str, secrets: &[&str]) {
        let out = redact_with(text, who());
        for s in secrets { assert!(!out.contains(s), "{s:?} survived in {out:?}"); }
    }

    #[test]
    fn the_home_folder_the_user_name_and_token_like_strings_never_leave() {
        let line = redact_with(r"failed in C:\Users\Maria Lopez\Documents\work\a.txt for maria with http://127.0.0.1:5000/mcp/0123456789abcdef0123456789abcdef0123456789abcdef/s/files and id 3f2a9c1e-77b4-4d0e-9a52-0c1d2e3f4a5b ok", who());
        assert!(!line.to_lowercase().contains("maria") && !line.contains("0123456789abcdef") && !line.contains("Documents"), "{line}");
        assert!(!line.contains("3f2a9c1e"), "{line}");
        assert!(line.contains("failed in <path> for <user> with") && line.contains("/mcp/<redacted>/s/files"), "{line}");
        assert_eq!(redact_with("plain short words only", (None, None)), "plain short words only");
        assert_eq!(redact_with("C:/Users/Maria Lopez/x", who()), "<path>", "forward-slash form of the home folder");
    }

    #[test]
    fn only_the_app_data_folder_keeps_its_path() {
        assert_eq!(redact_with(r"read C:\Users\Maria Lopez\.sheansukeagents\app.db ok", who()), r"read ~\.sheansukeagents\app.db ok");
        assert_eq!(redact_with("see /home/ana/.sheansukeagents/x", (Some("/home/ana".to_owned()), None)), "see ~/.sheansukeagents/x");
        gone(r"open D:\Clients\Secret Corp\plan.docx now", &["Clients", "Secret", "plan"]);
        gone(r"share \\fileserver\finance\q3.xlsx", &["fileserver", "finance"]);
        gone("cannot read /Users/other/Documents/tax return.pdf", &["other", "Documents"]);
        gone("cannot read /home/alice/.ssh/id_rsa:", &["alice", ".ssh", "id_rsa"]);
        gone("cwd=/var/www/site-name/app", &["site-name"]);
        gone(r#"{"path":"C:\Program Files\Tool\bin","x":1}"#, &["Program", "Tool"]);
        assert_eq!(redact_with("GET /api/chats failed", (None, None)), "GET /api/chats failed", "routes are not folders");
        assert_eq!(redact_with("http://127.0.0.1:5000/mcp/x ok", (None, None)), "http://127.0.0.1:5000/mcp/x ok");
    }

    #[test]
    fn keys_tokens_and_secrets_in_known_shapes_are_removed() {
        gone("Authorization: Bearer abc123def456", &["abc123def456"]);
        gone("authorization: basic dXNlcjpwYXNz", &["dXNlcjpwYXNz"]);
        gone("header Bearer q8Xv2LmZ0a9PkW3rT5yU", &["q8Xv2LmZ0a9PkW3rT5yU"]);
        gone(r#"{"api_key": "hunter2", "Password":"p@ss w0rd"}"#, &["hunter2", "p@ss"]);
        gone("GET /x?token=abc&other=1", &["abc"]);
        assert!(redact_with("GET /x?token=abc&other=1", (None, None)).contains("other=1"));
        gone("PASSWORD=short", &["short"]);
        gone("x-api-key: k1", &["k1"]);
        // Secret-shaped fixtures are assembled at run time from short pieces (all made up), so no key-shaped literal sits in the source.
        let cat = |parts: &[&str]| parts.concat();
        let shg = cat(&["sh", "g_", "Fx7q", "Lm2Z", "p9"]);
        gone(&format!("use {shg} now"), &[&shg[4..]]);
        let ant = cat(&["sk", "-ant-", "api03-", "Qw3rTy", "Ui0pAs", "DfGhJk", "LzXc"]);
        gone(&ant, &["Qw3rTy"]);
        let proj = cat(&["sk", "-proj-", "zz9y8x7w6v"]);
        gone(&proj, &["zz9y8x7w6v"]);
        let ghp = cat(&["gh", "p_", "Aa1Bb2Cc3Dd4", "Ee5Ff6Gg7Hh8", "Ii9Jj0Kk1Ll2"]);
        gone(&ghp, &["Aa1Bb2Cc3Dd4"]);
        let pat = cat(&["github", "_pat_", "Zq1Xw2Ce3R", "v4Bt5Ny6Mu", "7Ik8Ol"]);
        gone(&pat, &["Zq1Xw2Ce3R"]);
        let slack = cat(&["xo", "xb-", "5550001112", "-5550003334", "-FakeFake"]);
        gone(&slack, &["5550001112"]);
        let aws = cat(&["AK", "IA", "ZZZZ", "YYYY", "XXXX", "WWWW"]);
        gone(&format!("id {aws} end"), &[&aws]);
        let google = cat(&["AI", "za", "Sy", "-FakeFakeFake", "FakeFakeFake", "Fake00"]);
        gone(&google, &["FakeFakeFake"]);
        let jwt = cat(&["ey", "JmYWtlIjoxfQ", ".", "ey", "JzeW50aGV0aWMiOjF9", ".", "c2lnbmF0dXJlLWZha2UtMDAwMDAwMDA"]);
        gone(&format!("jwt {jwt} ok"), &["JmYWtlIjox", "JzeW50aGV0", "c2lnbmF0dXJl"]);
        let hex = cat(&["0123", "4567", "89ab", "cdef", "0123", "4567", "89ab", "cdef", "0123", "4567"]);
        gone(&format!("hash {hex} ok"), &[&hex[..8]]);
        let blob = cat(&["QUJD", "REVG", "R0hJ", "SktM", "TU5P", "UFFS", "U1RV", "VldY", "WVow", "MTIz", "NDU2", "Nzg5", "Kys="]);
        gone(&format!("blob {blob} done"), &["QUJDREVG"]);
    }

    #[test]
    fn addresses_with_credentials_and_email_addresses_are_removed() {
        let out = redact_with("fetch https://bob:p%40ss@git.example.com/org/repo?x=1 failed", who());
        assert!(out.contains("https://<redacted>@git.example.com/org/repo?x=1"), "{out}");
        gone("proxy http://user:secret@10.0.0.2:8080", &["user:", "secret"]);
        gone("contact jean.suero+test@gmail.com or ops@corp.example.org.", &["jean", "gmail", "ops@", "corp"]);
        assert_eq!(redact_with("a @ b and user@localhost", (None, None)), "a @ b and user@localhost", "not an e-mail: no dotted domain");
    }

    #[test]
    fn ordinary_words_and_control_characters_are_handled() {
        assert_eq!(redact_with("token expired, authorization failed for the call", (None, None)), "token expired, authorization failed for the call");
        assert_eq!(redact_with("mcp.secretsUnavailable at 12:00:01 UTC chat.failed", (None, None)), "mcp.secretsUnavailable at 12:00:01 UTC chat.failed");
        assert_eq!(redact_with("a\u{1b}[31mred\u{7}\r\nb", (None, None)), "a[31mred\nb");
        assert_eq!(redact_with(&redact_with("password=abc C:\\x\\y ok", (None, None)), (None, None)), "password=<redacted> <path> ok", "redacting twice changes nothing");
        assert_eq!(redact_with("", (None, None)), "");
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
        agent_output::push(agent_output::Event::new("chat", "chat.failed", "error").detail("boom at C:/x/y token0123456789012345678901234567890"));
        agent_output::push(agent_output::Event::new("chat", "chat.started", "info").detail("not an error"));
        let errors = recent_errors();
        assert!(errors.iter().any(|e| e.contains("chat.failed") && e.contains("<redacted>") && e.contains("<path>") && !e.contains("0123456789")), "{errors:?}");
        assert!(!errors.iter().any(|e| e.contains("not an error")));
        assert!(errors.len() <= MAX_ERRORS);
    }
}
