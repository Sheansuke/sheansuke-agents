//! The MCP servers configured in the app (phase C.3) and how they are kept.
//!
//! One JSON file, `%USERPROFILE%\.sheansukeagents\mcp-servers.json`, written atomically (temporary file + rename).
//! It is not in the SQLite database on purpose: no schema change, and the file can be backed up or reset alone.
//! Environment values and HTTP header values are treated as secrets: on Windows they are sealed with DPAPI for the
//! current Windows user (`dpapi:<hex>`), so a copy of the file is useless on another account or machine. On macOS and Linux
//! there is no sealing yet: they are stored as `plain:<value>`, protected only by file permissions: the file is created
//! with mode 0600 (owner only) from its first byte, and a file left by an older version is tightened at startup. Anyone
//! who can read the user's account files (a backup, another program run by the same user, root) can read them. They are
//! never returned by the list API, never logged, and only revealed on an explicit request from the app's own UI (the
//! "Show" button while editing).
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{fs, io, path::{Path, PathBuf}, sync::Mutex};

pub(super) const FILE_NAME: &str = "mcp-servers.json";
pub(super) const MAX_SERVERS: usize = 32;
const MAX_ARGS: usize = 64;
const MAX_PAIRS: usize = 64;
const MAX_TEXT: usize = 4096;
const MAX_VALUE: usize = 16 * 1024;
/// Names the agents can't use: the app's own file tools are the MCP server "files".
const RESERVED: [&str; 3] = ["files", "sheansuke", "app"];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub(super) enum Transport { #[default] Stdio, Http }

/// When a tool call needs the user's approval.
/// - auto: a read-only hint requires the user's first approval each session; other tools always ask.
/// - ask: every call asks.
/// - allow: no call asks (the user trusts this server fully).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub(super) enum Policy { Auto, #[default] Ask, Allow }

#[derive(Debug, Clone, Serialize, Deserialize)]
struct SealedPair { key: String, value: String }

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct StoredServer {
    id: String,
    name: String,
    enabled: bool,
    transport: Transport,
    #[serde(default)] command: String,
    #[serde(default)] args: Vec<String>,
    #[serde(default)] env: Vec<SealedPair>,
    #[serde(default)] cwd: Option<String>,
    #[serde(default)] url: String,
    #[serde(default)] headers: Vec<SealedPair>,
    #[serde(default)] policy: Policy,
    created_at: u64,
    updated_at: u64,
}

fn yes() -> bool { true }
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Stored { version: u32, #[serde(default = "yes")] allow_agents: bool, #[serde(default)] servers: Vec<StoredServer> }
impl Default for Stored { fn default() -> Self { Self { version: 1, allow_agents: true, servers: Vec::new() } } }

/// A key and its value as typed in the form. `value: None` while editing keeps the stored value of that key.
#[derive(Debug, Clone, Deserialize, Serialize, PartialEq)]
pub(super) struct PairInput { pub key: String, #[serde(default)] pub value: Option<String> }

#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub(super) struct ServerInput {
    pub name: String,
    #[serde(default)] pub transport: Transport,
    #[serde(default)] pub command: String,
    #[serde(default)] pub args: Vec<String>,
    #[serde(default)] pub env: Vec<PairInput>,
    #[serde(default)] pub cwd: Option<String>,
    #[serde(default)] pub url: String,
    #[serde(default)] pub headers: Vec<PairInput>,
    #[serde(default)] pub policy: Policy,
}

/// A secret as the UI sees it: only the key.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct MaskedPair { pub key: String, pub has_value: bool }

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct ServerView {
    pub id: String, pub name: String, pub enabled: bool, pub transport: Transport,
    pub command: String, pub args: Vec<String>, pub env: Vec<MaskedPair>, pub cwd: Option<String>,
    pub url: String, pub headers: Vec<MaskedPair>, pub policy: Policy, pub created_at: u64, pub updated_at: u64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Overview { pub allow_agents: bool, pub protection: &'static str, pub file: String, pub servers: Vec<ServerView> }

#[derive(Debug, Clone, Serialize)]
pub(super) struct RevealedPair { pub key: String, pub value: String }
#[derive(Debug, Clone, Serialize)]
pub(super) struct Revealed { pub env: Vec<RevealedPair>, pub headers: Vec<RevealedPair> }

/// A server ready to start: secrets opened. Only lives in memory.
#[derive(Clone)]
pub(super) struct Resolved {
    pub id: String, pub name: String, pub transport: Transport, pub command: String, pub args: Vec<String>,
    pub env: Vec<(String, String)>, pub cwd: Option<PathBuf>, pub url: String, pub headers: Vec<(String, String)>, pub policy: Policy,
    /// Changes whenever anything that affects the connection changes (a running server is restarted then).
    pub fingerprint: u64,
}
impl Resolved {
    /// Secret values, to hide them in any text shown to the user or the agent.
    pub(super) fn secrets(&self) -> Vec<&str> { self.env.iter().chain(&self.headers).map(|(_, v)| v.as_str()).filter(|v| v.len() >= 4).collect() }
    /// Replaces every secret value found in `text`.
    pub(super) fn redact(&self, text: &str) -> String { let mut out = text.to_owned(); for s in self.secrets() { out = out.replace(s, "••••"); } out }
}
impl std::fmt::Debug for Resolved {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result { write!(f, "Resolved({})", self.name) }
}

// ---------------------------------------------------------------------------------------------------------------
// Secret sealing

mod seal {
    pub(super) fn kind() -> &'static str { if cfg!(windows) { "dpapi" } else { "plain" } }

    pub(super) fn close(plain: &str) -> Result<String, String> {
        #[cfg(windows)] { dpapi::protect(plain.as_bytes()).map(|bytes| format!("dpapi:{}", hex(&bytes))) }
        #[cfg(not(windows))] { Ok(format!("plain:{plain}")) }
    }

    pub(super) fn open(stored: &str) -> Result<String, String> {
        if let Some(rest) = stored.strip_prefix("plain:") { return Ok(rest.to_owned()); }
        if let Some(rest) = stored.strip_prefix("dpapi:") {
            let bytes = unhex(rest).ok_or("mcp.secretsUnavailable")?;
            #[cfg(windows)] { return dpapi::unprotect(&bytes).and_then(|b| String::from_utf8(b).map_err(|_| "mcp.secretsUnavailable".to_owned())); }
            #[cfg(not(windows))] { let _ = bytes; return Err("mcp.secretsUnavailable".into()); }
        }
        Err("mcp.secretsUnavailable".into())
    }

    #[allow(dead_code)]
    fn hex(bytes: &[u8]) -> String { bytes.iter().map(|b| format!("{b:02x}")).collect() }
    fn unhex(text: &str) -> Option<Vec<u8>> {
        if text.len() % 2 != 0 { return None; }
        (0..text.len()).step_by(2).map(|i| u8::from_str_radix(text.get(i..i + 2)?, 16).ok()).collect()
    }

    /// Windows DPAPI for the current user (CryptProtectData without UI), with an app-specific entropy.
    #[cfg(windows)]
    mod dpapi {
        use windows_sys::Win32::Foundation::LocalFree;
        use windows_sys::Win32::Security::Cryptography::{CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData};
        const ENTROPY: &[u8] = b"sheansuke-agents/mcp-secrets/v1";
        fn blob(data: &[u8]) -> CRYPT_INTEGER_BLOB { CRYPT_INTEGER_BLOB { cbData: data.len() as u32, pbData: data.as_ptr() as *mut u8 } }
        fn take(out: CRYPT_INTEGER_BLOB) -> Vec<u8> {
            // SAFETY: on success the API returns a buffer of cbData bytes that we copy and then free with LocalFree.
            let bytes = unsafe { std::slice::from_raw_parts(out.pbData, out.cbData as usize) }.to_vec();
            unsafe { LocalFree(out.pbData as _); }
            bytes
        }
        pub(super) fn protect(data: &[u8]) -> Result<Vec<u8>, String> {
            let (input, entropy) = (blob(data), blob(ENTROPY));
            let mut out = CRYPT_INTEGER_BLOB { cbData: 0, pbData: std::ptr::null_mut() };
            // SAFETY: all pointers are valid for the duration of the call; out is filled by the API.
            let ok = unsafe { CryptProtectData(&input, std::ptr::null(), &entropy, std::ptr::null(), std::ptr::null(), CRYPTPROTECT_UI_FORBIDDEN, &mut out) };
            if ok == 0 { return Err("mcp.secretsUnavailable".into()); }
            Ok(take(out))
        }
        pub(super) fn unprotect(data: &[u8]) -> Result<Vec<u8>, String> {
            let (input, entropy) = (blob(data), blob(ENTROPY));
            let mut out = CRYPT_INTEGER_BLOB { cbData: 0, pbData: std::ptr::null_mut() };
            // SAFETY: as above.
            let ok = unsafe { CryptUnprotectData(&input, std::ptr::null_mut(), &entropy, std::ptr::null(), std::ptr::null(), CRYPTPROTECT_UI_FORBIDDEN, &mut out) };
            if ok == 0 { return Err("mcp.secretsUnavailable".into()); }
            Ok(take(out))
        }
    }

    #[cfg(test)]
    #[test]
    fn hex_round_trip() { assert_eq!(unhex(&hex(&[0, 1, 254, 255])).unwrap(), vec![0, 1, 254, 255]); assert!(unhex("abc").is_none()); }
}

// ---------------------------------------------------------------------------------------------------------------
// File

static LOCK: Mutex<()> = Mutex::new(());

fn file_in(root: &Path) -> PathBuf { root.join(FILE_NAME) }
fn default_root() -> Result<PathBuf, String> { super::chat_storage::app_root().map_err(|_| "mcp.io".to_owned()) }

fn load(root: &Path) -> Result<Stored, String> {
    match fs::read(file_in(root)) {
        Ok(bytes) => serde_json::from_slice(&bytes).map_err(|_| "mcp.fileInvalid".to_owned()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Stored::default()),
        Err(_) => Err("mcp.io".into()),
    }
}
/// Creates the file readable by its owner only, with that mode from the start (no moment with wider permissions).
fn write_private(path: &Path, bytes: &[u8]) -> io::Result<()> {
    use io::Write;
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)] { use std::os::unix::fs::OpenOptionsExt; options.mode(0o600); }
    let mut file = options.open(path)?;
    file.write_all(bytes)?;
    file.sync_all()
}
/// Startup: a file written by an older version may be readable by other users; make it owner-only. Silent if it is absent.
pub(super) fn harden_existing_file() {
    #[cfg(unix)]
    if let Ok(root) = default_root() { harden_in(&root); }
}
#[cfg(unix)]
fn harden_in(root: &Path) {
    use std::os::unix::fs::PermissionsExt;
    let path = file_in(root);
    if fs::metadata(&path).is_ok_and(|m| m.permissions().mode() & 0o077 != 0) {
        if let Err(e) = fs::set_permissions(&path, fs::Permissions::from_mode(0o600)) { eprintln!("[sheansuke] No se pudieron restringir los permisos de {FILE_NAME}: {e}"); }
    }
}
fn save(root: &Path, stored: &Stored) -> Result<(), String> {
    fs::create_dir_all(root).map_err(|_| "mcp.io")?;
    let bytes = serde_json::to_vec_pretty(stored).map_err(|_| "mcp.io")?;
    let tmp = root.join(format!("{FILE_NAME}.{}.tmp", uuid::Uuid::new_v4().simple()));
    write_private(&tmp, &bytes).map_err(|_| { let _ = fs::remove_file(&tmp); "mcp.io" })?;
    fs::rename(&tmp, file_in(root)).map_err(|_| { let _ = fs::remove_file(&tmp); "mcp.io".to_owned() })
}
fn now() -> u64 { std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0) }

/// Read-modify-write under the lock.
fn change<T>(root: &Path, f: impl FnOnce(&mut Stored) -> Result<T, String>) -> Result<T, String> {
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut stored = load(root)?;
    let out = f(&mut stored)?;
    save(root, &stored)?;
    Ok(out)
}

// ---------------------------------------------------------------------------------------------------------------
// Validation

pub(super) fn valid_name(name: &str) -> bool {
    (1..=32).contains(&name.len()) && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-') && name.chars().next().is_some_and(|c| c.is_ascii_alphanumeric())
}
fn clean(text: &str, max: usize) -> bool { text.len() <= max && !text.chars().any(|c| c.is_control()) }
fn valid_env_key(key: &str) -> bool { (1..=128).contains(&key.len()) && key.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') && !key.starts_with(|c: char| c.is_ascii_digit()) }
fn valid_header_key(key: &str) -> bool { (1..=128).contains(&key.len()) && key.chars().all(|c| c.is_ascii_alphanumeric() || "!#$%&'*+-.^_`|~".contains(c)) }
fn valid_http_endpoint(raw: &str) -> bool {
    let Ok(url) = reqwest::Url::parse(raw) else { return false };
    // URLs are displayed and stored as text. Put credentials in sealed headers instead.
    if !url.username().is_empty() || url.password().is_some() || url.query().is_some() || url.fragment().is_some() { return false; }
    match url.scheme() {
        "https" => url.host_str().is_some(),
        "http" => url.host_str().is_some_and(|host| {
            host.eq_ignore_ascii_case("localhost") || host.trim_start_matches('[').trim_end_matches(']')
                .parse::<std::net::IpAddr>().is_ok_and(|ip| ip.is_loopback())
        }),
        _ => false,
    }
}

/// Checks a form (or an imported entry). `existing` is the stored server being edited, if any.
fn check(input: &ServerInput, editing: bool) -> Result<(), String> {
    let name = input.name.trim();
    if !valid_name(name) { return Err("mcp.nameInvalid".into()); }
    if RESERVED.iter().any(|r| r.eq_ignore_ascii_case(name)) { return Err("mcp.nameReserved".into()); }
    match input.transport {
        Transport::Stdio => {
            if input.command.trim().is_empty() { return Err("mcp.commandRequired".into()); }
            if !clean(&input.command, 1024) { return Err("mcp.commandInvalid".into()); }
            if input.args.len() > MAX_ARGS || input.args.iter().any(|a| !clean(a, MAX_TEXT)) { return Err("mcp.argsInvalid".into()); }
            if input.env.len() > MAX_PAIRS { return Err("mcp.envInvalid".into()); }
            let mut seen = Vec::new();
            for pair in &input.env {
                if !valid_env_key(&pair.key) || seen.contains(&pair.key.to_ascii_uppercase()) { return Err("mcp.envInvalid".into()); }
                seen.push(pair.key.to_ascii_uppercase());
                match &pair.value { Some(v) if v.len() > MAX_VALUE || v.contains('\0') => return Err("mcp.envInvalid".into()), None if !editing => return Err("mcp.envInvalid".into()), _ => {} }
            }
            if let Some(cwd) = input.cwd.as_deref().map(str::trim).filter(|c| !c.is_empty()) {
                let path = Path::new(cwd);
                if !clean(cwd, MAX_TEXT) || !path.is_absolute() || !path.is_dir() { return Err("mcp.cwdInvalid".into()); }
            }
        }
        Transport::Http => {
            let url = input.url.trim();
            if !clean(url, 2048) || url.contains(char::is_whitespace) || !valid_http_endpoint(url) { return Err("mcp.urlInvalid".into()); }
            if input.headers.len() > MAX_PAIRS { return Err("mcp.headerInvalid".into()); }
            let mut seen = Vec::new();
            for pair in &input.headers {
                if !valid_header_key(&pair.key) || seen.contains(&pair.key.to_ascii_lowercase()) { return Err("mcp.headerInvalid".into()); }
                seen.push(pair.key.to_ascii_lowercase());
                match &pair.value { Some(v) if v.len() > MAX_VALUE || v.chars().any(|c| c.is_control()) => return Err("mcp.headerInvalid".into()), None if !editing => return Err("mcp.headerInvalid".into()), _ => {} }
            }
        }
    }
    Ok(())
}

/// The pairs to store: typed values are sealed, `None` keeps the old sealed value of the same key.
fn seal_pairs(input: &[PairInput], old: &[SealedPair]) -> Result<Vec<SealedPair>, String> {
    input.iter().map(|p| {
        let value = match &p.value {
            Some(v) => seal::close(v)?,
            None => old.iter().find(|o| o.key == p.key).map(|o| o.value.clone()).ok_or("mcp.secretMissing")?,
        };
        Ok(SealedPair { key: p.key.clone(), value })
    }).collect()
}

fn build(input: &ServerInput, id: String, enabled: bool, created_at: u64, old: Option<&StoredServer>) -> Result<StoredServer, String> {
    let stdio = input.transport == Transport::Stdio;
    Ok(StoredServer {
        id, name: input.name.trim().to_owned(), enabled, transport: input.transport,
        command: if stdio { input.command.trim().to_owned() } else { String::new() },
        args: if stdio { input.args.clone() } else { Vec::new() },
        env: if stdio { seal_pairs(&input.env, old.map_or(&[][..], |o| &o.env))? } else { Vec::new() },
        cwd: if stdio { input.cwd.as_deref().map(str::trim).filter(|c| !c.is_empty()).map(str::to_owned) } else { None },
        url: if stdio { String::new() } else { input.url.trim().to_owned() },
        headers: if stdio { Vec::new() } else { seal_pairs(&input.headers, old.map_or(&[][..], |o| &o.headers))? },
        policy: input.policy, created_at, updated_at: now(),
    })
}

fn view(s: &StoredServer) -> ServerView {
    let mask = |pairs: &[SealedPair]| pairs.iter().map(|p| MaskedPair { key: p.key.clone(), has_value: !p.value.is_empty() }).collect();
    ServerView { id: s.id.clone(), name: s.name.clone(), enabled: s.enabled, transport: s.transport, command: s.command.clone(), args: s.args.clone(), env: mask(&s.env), cwd: s.cwd.clone(), url: if valid_http_endpoint(&s.url) { s.url.clone() } else { String::new() }, headers: mask(&s.headers), policy: s.policy, created_at: s.created_at, updated_at: s.updated_at }
}
fn overview_of(root: &Path, stored: &Stored) -> Overview {
    Overview { allow_agents: stored.allow_agents, protection: seal::kind(), file: file_in(root).display().to_string(), servers: stored.servers.iter().map(view).collect() }
}
fn taken(stored: &Stored, name: &str, except: Option<&str>) -> bool { stored.servers.iter().any(|s| s.name.eq_ignore_ascii_case(name.trim()) && Some(s.id.as_str()) != except) }

fn resolve(s: &StoredServer) -> Result<Resolved, String> {
    // Revalidate persisted settings too: older versions allowed remote HTTP endpoints.
    if s.transport == Transport::Http && !valid_http_endpoint(&s.url) { return Err("mcp.urlInvalid".into()); }
    use std::hash::{Hash, Hasher};
    let open = |pairs: &[SealedPair]| pairs.iter().map(|p| seal::open(&p.value).map(|v| (p.key.clone(), v))).collect::<Result<Vec<_>, String>>();
    let (env, headers) = (open(&s.env)?, open(&s.headers)?);
    let mut h = std::collections::hash_map::DefaultHasher::new();
    (s.transport == Transport::Http, &s.command, &s.args, &env, &s.cwd, &s.url, &headers).hash(&mut h);
    Ok(Resolved { id: s.id.clone(), name: s.name.clone(), transport: s.transport, command: s.command.clone(), args: s.args.clone(), env, cwd: s.cwd.as_ref().map(PathBuf::from), url: s.url.clone(), headers, policy: s.policy, fingerprint: h.finish() })
}

// ---------------------------------------------------------------------------------------------------------------
// Operations (root = the app folder; tests pass a temp folder)

pub(super) fn overview_in(root: &Path) -> Result<Overview, String> { let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner()); Ok(overview_of(root, &load(root)?)) }

/// New servers always start disabled: the user turns them on after reviewing them (and ideally testing them).
pub(super) fn create_in(root: &Path, input: &ServerInput) -> Result<Overview, String> {
    check(input, false)?;
    change(root, |stored| {
        if stored.servers.len() >= MAX_SERVERS { return Err("mcp.tooMany".into()); }
        if taken(stored, &input.name, None) { return Err("mcp.nameTaken".into()); }
        let t = now();
        stored.servers.push(build(input, uuid::Uuid::new_v4().to_string(), false, t, None)?);
        Ok(overview_of(root, stored))
    })
}

pub(super) fn update_in(root: &Path, id: &str, input: &ServerInput) -> Result<Overview, String> {
    check(input, true)?;
    change(root, |stored| {
        if taken(stored, &input.name, Some(id)) { return Err("mcp.nameTaken".into()); }
        let at = stored.servers.iter().position(|s| s.id == id).ok_or("mcp.notFound")?;
        let old = stored.servers[at].clone();
        stored.servers[at] = build(input, old.id.clone(), old.enabled, old.created_at, Some(&old))?;
        Ok(overview_of(root, stored))
    })
}

pub(super) fn delete_in(root: &Path, id: &str) -> Result<Overview, String> {
    change(root, |stored| {
        let before = stored.servers.len();
        stored.servers.retain(|s| s.id != id);
        if stored.servers.len() == before { return Err("mcp.notFound".into()); }
        Ok(overview_of(root, stored))
    })
}

pub(super) fn set_enabled_in(root: &Path, id: &str, enabled: bool) -> Result<Overview, String> {
    change(root, |stored| {
        let server = stored.servers.iter_mut().find(|s| s.id == id).ok_or("mcp.notFound")?;
        server.enabled = enabled;
        server.updated_at = now();
        Ok(overview_of(root, stored))
    })
}

pub(super) fn set_allow_agents_in(root: &Path, allow: bool) -> Result<Overview, String> {
    change(root, |stored| { stored.allow_agents = allow; Ok(overview_of(root, stored)) })
}

/// The secret values of one server, for the edit form's "Show" button.
pub(super) fn reveal_in(root: &Path, id: &str) -> Result<Revealed, String> {
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let stored = load(root)?;
    let s = stored.servers.iter().find(|s| s.id == id).ok_or("mcp.notFound")?;
    let open = |pairs: &[SealedPair]| pairs.iter().map(|p| seal::open(&p.value).map(|value| RevealedPair { key: p.key.clone(), value })).collect::<Result<Vec<_>, String>>();
    Ok(Revealed { env: open(&s.env)?, headers: open(&s.headers)? })
}

/// One server ready to start (for "Test connection"), whatever its switch.
pub(super) fn resolved_in(root: &Path, id: &str) -> Result<Resolved, String> {
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let stored = load(root)?;
    resolve(stored.servers.iter().find(|s| s.id == id).ok_or("mcp.notFound")?)
}

/// The servers agents get in a turn: none when the global switch is off; otherwise the enabled ones. A server whose
/// secrets cannot be opened (file copied from another Windows user) is skipped and reported by name.
pub(super) fn for_agents_in(root: &Path) -> (Vec<Resolved>, Vec<String>) {
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let Ok(stored) = load(root) else { return (Vec::new(), Vec::new()) };
    if !stored.allow_agents { return (Vec::new(), Vec::new()); }
    let mut ok = Vec::new();
    let mut failed = Vec::new();
    for s in stored.servers.iter().filter(|s| s.enabled) { match resolve(s) { Ok(r) => ok.push(r), Err(_) => failed.push(s.name.clone()) } }
    (ok, failed)
}

pub(super) fn overview() -> Result<Overview, String> { overview_in(&default_root()?) }
pub(super) fn create(input: &ServerInput) -> Result<Overview, String> { create_in(&default_root()?, input) }
pub(super) fn update(id: &str, input: &ServerInput) -> Result<Overview, String> { update_in(&default_root()?, id, input) }
pub(super) fn delete(id: &str) -> Result<Overview, String> { delete_in(&default_root()?, id) }
pub(super) fn set_enabled(id: &str, enabled: bool) -> Result<Overview, String> { set_enabled_in(&default_root()?, id, enabled) }
pub(super) fn set_allow_agents(allow: bool) -> Result<Overview, String> { set_allow_agents_in(&default_root()?, allow) }
pub(super) fn reveal(id: &str) -> Result<Revealed, String> { reveal_in(&default_root()?, id) }
pub(super) fn resolved(id: &str) -> Result<Resolved, String> { resolved_in(&default_root()?, id) }
pub(super) fn for_agents() -> (Vec<Resolved>, Vec<String>) { default_root().map(|r| for_agents_in(&r)).unwrap_or_default() }

// ---------------------------------------------------------------------------------------------------------------
// Import from the standard "mcpServers" JSON (Claude Desktop, Claude Code .mcp.json, Cursor; VS Code's "servers")

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct ImportItem {
    pub name: String,
    pub transport: Transport,
    pub command: String,
    pub args: Vec<String>,
    pub env_keys: Vec<String>,
    pub url: String,
    pub header_keys: Vec<String>,
    /// Error code that prevents importing it (invalid entry, name taken…).
    #[serde(skip_serializing_if = "Option::is_none")] pub error: Option<String>,
    /// Things worth knowing that don't prevent importing (e.g. "${VAR}" placeholders are not expanded).
    pub warnings: Vec<String>,
    #[serde(skip)] input: Option<ServerInput>,
}

/// Parses the pasted text. Nothing is started or saved.
pub(super) fn parse_import(text: &str, existing: &[String]) -> Result<Vec<ImportItem>, String> {
    if text.len() > 256 * 1024 { return Err("mcp.importTooLarge".into()); }
    let value: Value = serde_json::from_str(text.trim()).map_err(|_| "mcp.importInvalid".to_owned())?;
    let map = value.get("mcpServers").or_else(|| value.get("servers")).or_else(|| value.get("mcp").and_then(|m| m.get("servers"))).and_then(Value::as_object).ok_or("mcp.importNoServers")?;
    if map.is_empty() { return Err("mcp.importNoServers".into()); }
    if map.len() > MAX_SERVERS { return Err("mcp.tooMany".into()); }
    let mut seen: Vec<String> = Vec::new();
    Ok(map.iter().map(|(name, entry)| {
        let mut warnings = Vec::new();
        let strings = |v: Option<&Value>| -> Option<Vec<String>> { match v { None | Some(Value::Null) => Some(Vec::new()), Some(Value::Array(a)) => a.iter().map(|x| x.as_str().map(str::to_owned)).collect(), _ => None } };
        let pairs = |v: Option<&Value>| -> Option<Vec<PairInput>> { match v { None | Some(Value::Null) => Some(Vec::new()), Some(Value::Object(o)) => o.iter().map(|(k, x)| match x { Value::String(s) => Some(PairInput { key: k.clone(), value: Some(s.clone()) }), Value::Number(n) => Some(PairInput { key: k.clone(), value: Some(n.to_string()) }), Value::Bool(b) => Some(PairInput { key: k.clone(), value: Some(b.to_string()) }), _ => None }).collect(), _ => None } };
        let kind = entry.get("type").and_then(Value::as_str).unwrap_or("");
        let url = entry.get("url").or_else(|| entry.get("serverUrl")).and_then(Value::as_str).unwrap_or("").to_owned();
        let transport = if !url.is_empty() || matches!(kind, "http" | "streamable-http" | "streamableHttp" | "sse") { Transport::Http } else { Transport::Stdio };
        if kind == "sse" { warnings.push("mcp.importSse".to_owned()); }
        let parsed = (|| -> Result<ServerInput, String> {
            if !entry.is_object() { return Err("mcp.importEntryInvalid".into()); }
            let args = strings(entry.get("args")).ok_or("mcp.argsInvalid")?;
            let env = pairs(entry.get("env")).ok_or("mcp.envInvalid")?;
            let headers = pairs(entry.get("headers")).ok_or("mcp.headerInvalid")?;
            let command = entry.get("command").and_then(Value::as_str).unwrap_or("").to_owned();
            let cwd = entry.get("cwd").and_then(Value::as_str).map(str::to_owned);
            Ok(ServerInput { name: name.clone(), transport, command, args, env, cwd, url: url.clone(), headers, policy: Policy::Ask })
        })();
        let (input, error) = match parsed {
            Ok(input) => {
                let mut error = check(&input, false).err();
                if error.is_none() && (existing.iter().any(|e| e.eq_ignore_ascii_case(name)) || seen.iter().any(|e| e.eq_ignore_ascii_case(name))) { error = Some("mcp.nameTaken".into()); }
                let placeholder = |s: &str| s.contains("${") || (s.starts_with('<') && s.ends_with('>'));
                if input.env.iter().chain(&input.headers).any(|p| p.value.as_deref().is_some_and(placeholder)) || input.args.iter().any(|a| placeholder(a)) { warnings.push("mcp.importPlaceholders".to_owned()); }
                (Some(input), error)
            }
            Err(code) => (None, Some(code)),
        };
        seen.push(name.clone());
        ImportItem {
            name: name.clone(), transport, command: input.as_ref().map(|i| i.command.clone()).unwrap_or_default(), args: input.as_ref().map(|i| i.args.clone()).unwrap_or_default(),
            env_keys: input.as_ref().map(|i| i.env.iter().map(|p| p.key.clone()).collect()).unwrap_or_default(), url: if valid_http_endpoint(&url) { url } else { String::new() }, header_keys: input.as_ref().map(|i| i.headers.iter().map(|p| p.key.clone()).collect()).unwrap_or_default(),
            error, warnings, input,
        }
    }).collect())
}

pub(super) fn preview_import_in(root: &Path, text: &str) -> Result<Vec<ImportItem>, String> {
    let names: Vec<String> = overview_in(root)?.servers.into_iter().map(|s| s.name).collect();
    parse_import(text, &names)
}

/// Adds the chosen entries of the pasted text (all of them start disabled). Entries with an error are skipped.
pub(super) fn commit_import_in(root: &Path, text: &str, names: &[String]) -> Result<Overview, String> {
    change(root, |stored| {
        let existing: Vec<String> = stored.servers.iter().map(|s| s.name.clone()).collect();
        let items = parse_import(text, &existing)?;
        let chosen: Vec<&ImportItem> = items.iter().filter(|i| names.contains(&i.name) && i.error.is_none()).collect();
        if chosen.is_empty() { return Err("mcp.importNothing".into()); }
        if stored.servers.len() + chosen.len() > MAX_SERVERS { return Err("mcp.tooMany".into()); }
        for item in chosen { let t = now(); stored.servers.push(build(item.input.as_ref().ok_or("mcp.importInvalid")?, uuid::Uuid::new_v4().to_string(), false, t, None)?); }
        Ok(overview_of(root, stored))
    })
}
pub(super) fn preview_import(text: &str) -> Result<Vec<ImportItem>, String> { preview_import_in(&default_root()?, text) }
pub(super) fn commit_import(text: &str, names: &[String]) -> Result<Overview, String> { commit_import_in(&default_root()?, text, names) }

#[cfg(test)]
mod tests {
    use super::*;
    fn temp() -> PathBuf { let d = std::env::temp_dir().join(format!("sheansuke-mcp-store-{}", uuid::Uuid::new_v4())); fs::create_dir_all(&d).unwrap(); d }
    fn stdio(name: &str) -> ServerInput {
        ServerInput { name: name.into(), transport: Transport::Stdio, command: "npx".into(), args: vec!["-y".into(), "@modelcontextprotocol/server-everything".into()],
            env: vec![PairInput { key: "API_TOKEN".into(), value: Some("tok-SECRET-123".into()) }], ..Default::default() }
    }

    #[cfg(unix)]
    #[test]
    fn the_secrets_file_is_owner_only_when_created_and_an_old_wide_one_is_tightened() {
        use std::os::unix::fs::PermissionsExt;
        let mode = |p: &Path| fs::metadata(p).unwrap().permissions().mode() & 0o777;
        let root = temp();
        create_in(&root, &stdio("everything")).unwrap();
        assert_eq!(mode(&root.join(FILE_NAME)), 0o600, "new file");
        // A later save replaces the file with a fresh private one.
        set_allow_agents_in(&root, false).unwrap();
        assert_eq!(mode(&root.join(FILE_NAME)), 0o600, "after a rewrite");
        assert!(fs::read_dir(&root).unwrap().all(|e| !e.unwrap().file_name().to_string_lossy().ends_with(".tmp")), "no leftover temporary file");
        // A file from an older version, readable by others, is fixed at startup.
        fs::set_permissions(root.join(FILE_NAME), fs::Permissions::from_mode(0o644)).unwrap();
        harden_in(&root);
        assert_eq!(mode(&root.join(FILE_NAME)), 0o600, "tightened");
        harden_in(&root.join("missing"));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn servers_are_stored_disabled_and_secrets_never_leave_masked() {
        let root = temp();
        let o = create_in(&root, &stdio("everything")).unwrap();
        assert_eq!(o.servers.len(), 1);
        let s = &o.servers[0];
        assert!(!s.enabled, "new servers start disabled");
        assert_eq!((s.env[0].key.as_str(), s.env[0].has_value), ("API_TOKEN", true));
        let listed = serde_json::to_string(&overview_in(&root).unwrap()).unwrap();
        assert!(!listed.contains("tok-SECRET-123"), "the list never carries secret values: {listed}");
        let raw = fs::read_to_string(root.join(FILE_NAME)).unwrap();
        assert!(raw.contains(if cfg!(windows) { "dpapi:" } else { "plain:" }));
        if cfg!(windows) { assert!(!raw.contains("tok-SECRET-123"), "sealed on Windows"); }
        assert_eq!(reveal_in(&root, &s.id).unwrap().env[0].value, "tok-SECRET-123", "shown only on request");
        // Editing with value None keeps the stored secret; a new key needs a value.
        let mut edit = stdio("everything");
        edit.env = vec![PairInput { key: "API_TOKEN".into(), value: None }];
        edit.args.push("--extra".into());
        update_in(&root, &s.id, &edit).unwrap();
        assert_eq!(reveal_in(&root, &s.id).unwrap().env[0].value, "tok-SECRET-123");
        edit.env.push(PairInput { key: "OTHER".into(), value: None });
        assert_eq!(update_in(&root, &s.id, &edit).unwrap_err(), "mcp.secretMissing");
        // No agent sees a disabled server; enabled and global switch decide.
        assert!(for_agents_in(&root).0.is_empty());
        set_enabled_in(&root, &s.id, true).unwrap();
        let (on, failed) = for_agents_in(&root);
        assert_eq!((on.len(), failed.len()), (1, 0));
        assert_eq!(on[0].env, vec![("API_TOKEN".to_owned(), "tok-SECRET-123".to_owned())]);
        assert_eq!(on[0].redact("error: bad token tok-SECRET-123!"), "error: bad token ••••!");
        set_allow_agents_in(&root, false).unwrap();
        assert!(for_agents_in(&root).0.is_empty(), "global switch off");
        delete_in(&root, &s.id).unwrap();
        assert_eq!(delete_in(&root, &s.id).unwrap_err(), "mcp.notFound");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn forms_are_validated() {
        let root = temp();
        create_in(&root, &stdio("a")).unwrap();
        assert_eq!(create_in(&root, &stdio("A")).unwrap_err(), "mcp.nameTaken");
        assert_eq!(create_in(&root, &stdio("files")).unwrap_err(), "mcp.nameReserved");
        assert_eq!(create_in(&root, &stdio("bad name")).unwrap_err(), "mcp.nameInvalid");
        assert_eq!(create_in(&root, &stdio("-x")).unwrap_err(), "mcp.nameInvalid");
        let mut no_cmd = stdio("b"); no_cmd.command = " ".into();
        assert_eq!(create_in(&root, &no_cmd).unwrap_err(), "mcp.commandRequired");
        let mut bad_env = stdio("b"); bad_env.env = vec![PairInput { key: "1X".into(), value: Some("v".into()) }];
        assert_eq!(create_in(&root, &bad_env).unwrap_err(), "mcp.envInvalid");
        let mut bad_cwd = stdio("b"); bad_cwd.cwd = Some("relative/dir".into());
        assert_eq!(create_in(&root, &bad_cwd).unwrap_err(), "mcp.cwdInvalid");
        let http = |url: &str| ServerInput { name: "h".into(), transport: Transport::Http, url: url.into(), headers: vec![PairInput { key: "Authorization".into(), value: Some("Bearer x".into()) }], ..Default::default() };
        assert_eq!(create_in(&root, &http("ftp://x")).unwrap_err(), "mcp.urlInvalid");
        assert_eq!(create_in(&root, &http("https://")).unwrap_err(), "mcp.urlInvalid");
        assert_eq!(create_in(&root, &http("http://example.com/mcp")).unwrap_err(), "mcp.urlInvalid", "credentials must not be sent over cleartext to remote hosts");
        for url in ["https://user:password@example.com/mcp", "https://example.com/mcp?token=secret", "https://example.com/mcp#secret"] {
            assert_eq!(create_in(&root, &http(url)).unwrap_err(), "mcp.urlInvalid");
        }
        assert!(check(&http("http://127.0.0.1:3000/mcp"), false).is_ok());
        assert!(check(&http("http://[::1]:3000/mcp"), false).is_ok());
        assert!(check(&http("http://localhost:3000/mcp"), false).is_ok());
        let legacy_http = StoredServer { id: "legacy".into(), name: "legacy".into(), enabled: true, transport: Transport::Http,
            command: String::new(), args: Vec::new(), env: Vec::new(), cwd: None, url: "http://example.com/mcp".into(),
            headers: vec![SealedPair { key: "Authorization".into(), value: seal::close("Bearer legacy").unwrap() }], policy: Policy::Auto, created_at: 0, updated_at: 0 };
        assert_eq!(resolve(&legacy_http).unwrap_err(), "mcp.urlInvalid", "persisted legacy settings must not bypass the new transport rule");
        let mut crlf = http("https://example.com/mcp"); crlf.headers[0].value = Some("x\r\nInjected: 1".into());
        assert_eq!(create_in(&root, &crlf).unwrap_err(), "mcp.headerInvalid");
        let o = create_in(&root, &http("https://example.com/mcp")).unwrap();
        let h = o.servers.iter().find(|s| s.name == "h").unwrap();
        assert!(h.command.is_empty() && h.env.is_empty() && h.headers[0].has_value);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn import_previews_without_starting_anything_and_adds_disabled() {
        let root = temp();
        create_in(&root, &stdio("taken")).unwrap();
        let text = r#"{"mcpServers":{
            "everything":{"command":"npx","args":["-y","@modelcontextprotocol/server-everything"]},
            "github":{"type":"http","url":"https://api.githubcopilot.com/mcp/","headers":{"Authorization":"Bearer ${GITHUB_TOKEN}"}},
            "taken":{"command":"uvx","args":["mcp-server-time"]},
            "broken":{"args":["x"]},
            "weird":{"command":"x","args":[1]}
        }}"#;
        let items = preview_import_in(&root, text).unwrap();
        let get = |n: &str| items.iter().find(|i| i.name == n).unwrap();
        assert!(get("everything").error.is_none());
        assert_eq!(get("github").transport, Transport::Http);
        assert_eq!(get("github").header_keys, ["Authorization"]);
        assert!(get("github").warnings.contains(&"mcp.importPlaceholders".to_owned()));
        assert!(!serde_json::to_string(&items).unwrap().contains("Bearer"), "the preview never shows secret values");
        assert_eq!(get("taken").error.as_deref(), Some("mcp.nameTaken"));
        assert_eq!(get("broken").error.as_deref(), Some("mcp.commandRequired"));
        assert_eq!(get("weird").error.as_deref(), Some("mcp.argsInvalid"));
        assert_eq!(overview_in(&root).unwrap().servers.len(), 1, "preview saves nothing");
        let o = commit_import_in(&root, text, &["everything".into(), "github".into(), "taken".into()]).unwrap();
        assert_eq!(o.servers.len(), 3, "entries with errors are skipped");
        assert!(o.servers.iter().all(|s| !s.enabled));
        assert_eq!(commit_import_in(&root, text, &["broken".into()]).unwrap_err(), "mcp.importNothing");
        assert_eq!(parse_import("not json", &[]).unwrap_err(), "mcp.importInvalid");
        assert_eq!(parse_import(r#"{"x":1}"#, &[]).unwrap_err(), "mcp.importNoServers");
        assert_eq!(parse_import(r#"{"servers":{"v":{"command":"node","args":["s.js"]}}}"#, &[]).unwrap().len(), 1, "VS Code format");
        fs::remove_dir_all(root).unwrap();
    }
}
