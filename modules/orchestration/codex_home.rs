//! Codex home used by the app's Codex turns (chat and flows).
//!
//! By default ("isolated") the app runs Codex with its own CODEX_HOME (%USERPROFILE%\.sheansukeagents\codex-home), so
//! the user's global AGENTS.md, personal skills and personal session history never reach (or mix with) app agents.
//! `--ignore-user-config` alone only skips config.toml; Codex has no setting to skip the global AGENTS.md, so a
//! separate home is the only way (measured with codex-cli 0.172).
//!
//! Login, two modes (Settings > Providers > Codex):
//! - Shared (default): the user's `auth.json` is copied into the app home, and when Codex renews the login there
//!   (ChatGPT refresh tokens rotate, so the old copy stops working) the renewed file is written back to the user's
//!   home, so their own Codex is not left with a used token. Rules (see `sync_before_run`, `write_back`):
//!   * The app remembers a fingerprint (not the content) of the auth.json it last placed or wrote back, on disk
//!     (codex-auth-state.json in the app folder), so write-back also works after an app restart.
//!   * Write-back only when the app copy changed since then, is valid JSON, and the user's file is still exactly the
//!     one the app placed (else the user signed in again meanwhile and theirs is the newer login).
//!   * The app copy is replaced by the user's file only when it is missing, broken, unchanged since the app placed
//!     it, or when the user's file is valid AND strictly newer. A renewed app copy is never replaced by an older or
//!     broken user file (before, that could kill both logins).
//!   * Before the first write of any auth.json the user's file is backed up once (codex-auth-backup.json); without
//!     that backup the user's file is never written. All writes go through a temporary file renamed over the target.
//!   * When the user's Codex keeps its login in the OS keyring (`cli_auth_credentials_store = "keyring"`, or "auto"
//!     with no auth.json) there is nothing to share: a clear message says to use "own login".
//!   Nothing else in the user's Codex home is written or deleted.
//! - Own login: the app home keeps its own login (the app runs `codex login` with that home); nothing is copied.
//!
//! With the provider setting "use my personal Codex config" on, the user's home is used as before.
use std::{fs, path::{Path, PathBuf}, process::Stdio, sync::{LazyLock, Mutex}, time::Duration};
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, BufReader};

/// app_state key of the Codex provider setting (see chat_storage::ProviderSettings::personal_config).
pub(super) const PERSONAL_CONFIG_KEY: &str = "codex.personal_config";
/// app_state key of the "own login" mode (see the module notes).
pub(super) const OWN_LOGIN_KEY: &str = "codex.own_login";
const AUTH: &str = "auth.json";
/// Longest wait for the browser sign-in started from Settings.
const LOGIN_TIMEOUT: Duration = Duration::from_secs(10 * 60);
const KEYRING_MESSAGE: &str = "Tu Codex guarda la sesión en el llavero del sistema (cli_auth_credentials_store en tu config.toml), no en auth.json, así que la app no puede compartirla. Ve a Ajustes › Proveedores › Codex, elige la sesión propia para la app y pulsa \"Iniciar sesión para la app\".";

/// Whether app turns use the user's personal Codex home (setting on). Off when it cannot be read.
pub(super) fn personal_config() -> bool { super::chat_storage::app_flag(PERSONAL_CONFIG_KEY).unwrap_or(false) }
fn own_login() -> bool { super::chat_storage::app_flag(OWN_LOGIN_KEY).unwrap_or(false) }

/// One sync at a time (parallel runs share the app home).
static SYNC: Mutex<()> = Mutex::new(());

/// The user's Codex home: CODEX_HOME of the app's environment, otherwise ~/.codex.
fn user_home() -> Option<PathBuf> {
    if let Some(home) = std::env::var_os("CODEX_HOME").filter(|v| !v.is_empty()) { return Some(PathBuf::from(home)); }
    #[cfg(windows)]
    let home = std::env::var_os("USERPROFILE");
    #[cfg(not(windows))]
    let home = std::env::var_os("HOME");
    home.map(|h| PathBuf::from(h).join(".codex"))
}

pub(super) fn app_home() -> Option<PathBuf> { super::chat_storage::app_root().ok().map(|r| r.join("codex-home")) }

/// The files of the shared mode.
struct Shared { theirs: PathBuf, ours: PathBuf, state: PathBuf, backup: PathBuf }
impl Shared {
    fn new(user: &Path, home: &Path, app_root: &Path) -> Self {
        Self { theirs: user.join(AUTH), ours: home.join(AUTH), state: app_root.join("codex-auth-state.json"), backup: app_root.join("codex-auth-backup.json") }
    }
}

/// The CODEX_HOME for the next run: None to use the user's own home (setting on), the app home otherwise. Fails
/// with a clear message when the app home has no login yet.
pub(super) fn prepare(personal: bool) -> Result<Option<PathBuf>, String> {
    if personal { return Ok(None); }
    let home = app_home().ok_or("No encuentro la carpeta de la app para Codex.")?;
    fs::create_dir_all(&home).map_err(|e| format!("No pude crear la carpeta de Codex de la app ({}): {e}", home.display()))?;
    if own_login() {
        if !home.join(AUTH).is_file() {
            return Err("Codex no tiene sesión en la carpeta propia de la app. Ve a Ajustes › Proveedores › Codex y pulsa \"Iniciar sesión para la app\" (o elige compartir tu sesión de Codex).".into());
        }
        return Ok(Some(home));
    }
    let user = user_home().ok_or("No encuentro tu carpeta de Codex.")?;
    let root = super::chat_storage::app_root().map_err(|e| e.to_string())?;
    let _sync = SYNC.lock().unwrap_or_else(|e| e.into_inner());
    sync_before_run(&user, &Shared::new(&user, &home, &root))?;
    Ok(Some(home))
}

/// After a run with `prepare`'s home: in shared mode, gives a renewed login back to the user (see the module notes).
pub(super) fn after_run(home: Option<&Path>) {
    let (Some(home), Some(user)) = (home, user_home()) else { return };
    if own_login() { return; }
    let Ok(root) = super::chat_storage::app_root() else { return };
    let _sync = SYNC.lock().unwrap_or_else(|e| e.into_inner());
    write_back(&Shared::new(&user, home, &root));
}

/// Where the user's Codex keeps its login, from `cli_auth_credentials_store` in their config.toml ("file" when unset).
fn credentials_store(user_home: &Path) -> String {
    let Ok(text) = fs::read_to_string(user_home.join("config.toml")) else { return "file".into() };
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') { break; } // only top-level keys
        let Some((key, value)) = line.split_once('=') else { continue };
        if key.trim() == "cli_auth_credentials_store" {
            let value = value.split('#').next().unwrap_or("").trim().trim_matches(|c| c == '"' || c == '\'');
            return value.to_ascii_lowercase();
        }
    }
    "file".into()
}

/// Shared mode, before a run: write back a pending renewal, then make the app copy the right one (module notes).
fn sync_before_run(user_home: &Path, files: &Shared) -> Result<(), String> {
    let store = credentials_store(user_home);
    if store == "keyring" || (store == "auto" && !files.theirs.is_file()) { return Err(KEYRING_MESSAGE.into()); }
    if !files.theirs.is_file() {
        return Err(format!("No encontré tu sesión de Codex ({}). Inicia sesión con `codex login` en una terminal, o en Ajustes › Proveedores › Codex elige una sesión propia para la app.", files.theirs.display()));
    }
    // A renewal from an earlier run (or an earlier app session) that could not be written back yet goes back first.
    write_back(files);
    let theirs = fs::read(&files.theirs).map_err(|e| format!("No pude leer tu sesión de Codex ({}): {e}", files.theirs.display()))?;
    let ours = fs::read(&files.ours).ok();
    if ours.as_deref() == Some(theirs.as_slice()) {
        if load_state(&files.state).as_deref() != Some(&fingerprint(&theirs)) { save_state(&files.state, &theirs); }
        return Ok(());
    }
    let theirs_newer = matches!((modified(&files.theirs), modified(&files.ours)), (Some(a), Some(b)) if a > b);
    match choose(&theirs, ours.as_deref(), load_state(&files.state).as_deref(), theirs_newer) {
        Choice::UseTheirs => {
            if !ensure_backup(files, &theirs) { eprintln!("[sheansuke] Codex: no pude respaldar tu auth.json (sigo: solo se escribe la copia de la app)."); }
            write_file(&files.ours, &theirs).map_err(|e| format!("No pude copiar tu sesión de Codex a la carpeta de la app: {e}"))?;
            save_state(&files.state, &theirs);
        }
        Choice::KeepOurs => eprintln!("[sheansuke] Codex: la copia de la app es más reciente que tu auth.json (o el tuyo no es válido); la conservo."),
    }
    Ok(())
}

#[derive(Debug, PartialEq)]
enum Choice { UseTheirs, KeepOurs }

/// Which auth.json the app home should use when the two differ. `placed`: fingerprint of what the app last placed or
/// wrote back (None when unknown); `theirs_newer`: the user's file was modified strictly after the app copy.
fn choose(theirs: &[u8], ours: Option<&[u8]>, placed: Option<&str>, theirs_newer: bool) -> Choice {
    let Some(ours) = ours else { return Choice::UseTheirs };
    if !valid_auth(ours) { return Choice::UseTheirs; }
    if !valid_auth(theirs) { return Choice::KeepOurs; }
    // The app copy is still what the app placed: the user's file changed (new sign-in, or their Codex renewed it).
    if placed == Some(fingerprint(ours).as_str()) { return Choice::UseTheirs; }
    // The app copy was renewed (or its origin is unknown): it only gives way to a strictly newer, valid user file.
    if theirs_newer { Choice::UseTheirs } else { Choice::KeepOurs }
}

/// Gives a renewed app copy back to the user when it is safe (module notes). Returns whether it wrote.
fn write_back(files: &Shared) -> bool {
    let Some(placed) = load_state(&files.state) else { return false };
    let Ok(ours) = fs::read(&files.ours) else { return false };
    if fingerprint(&ours) == placed || !valid_auth(&ours) { return false; }
    let Ok(theirs) = fs::read(&files.theirs) else { return false };
    if fingerprint(&theirs) != placed { return false; }
    if !ensure_backup(files, &theirs) { eprintln!("[sheansuke] Codex: no pude respaldar tu auth.json; no lo toco."); return false; }
    match write_file(&files.theirs, &ours) {
        Ok(()) => { save_state(&files.state, &ours); true }
        Err(e) => { eprintln!("[sheansuke] Codex: no pude devolver el inicio de sesión renovado a tu carpeta de Codex: {e}"); false }
    }
}

/// A login file Codex can use: a JSON object.
fn valid_auth(bytes: &[u8]) -> bool { serde_json::from_slice::<Value>(bytes).is_ok_and(|v| v.is_object()) }

fn modified(path: &Path) -> Option<std::time::SystemTime> { fs::metadata(path).and_then(|m| m.modified()).ok() }

/// FNV-1a 64 + length: stable across builds (unlike std's hasher), and the state file never holds the credentials.
fn fingerprint(bytes: &[u8]) -> String {
    let hash = bytes.iter().fold(0xcbf29ce484222325u64, |h, b| (h ^ u64::from(*b)).wrapping_mul(0x100000001b3));
    format!("{hash:016x}-{}", bytes.len())
}

fn load_state(path: &Path) -> Option<String> {
    let value: Value = serde_json::from_slice(&fs::read(path).ok()?).ok()?;
    value["placed"].as_str().map(str::to_owned)
}

fn save_state(path: &Path, placed: &[u8]) {
    let body = json!({"placed": fingerprint(placed)}).to_string();
    if let Err(e) = write_file(path, body.as_bytes()) { eprintln!("[sheansuke] Codex: no pude guardar el estado de la sesión compartida: {e}"); }
}

/// The one-time backup of the user's auth.json; true when it exists (now or before).
fn ensure_backup(files: &Shared, theirs: &[u8]) -> bool {
    files.backup.exists() || write_file(&files.backup, theirs).is_ok()
}

/// Writes through a temporary file in the same folder renamed over the target, so a reader never sees half a file.
fn write_file(target: &Path, content: &[u8]) -> std::io::Result<()> {
    let name = target.file_name().and_then(|n| n.to_str()).unwrap_or("file");
    let tmp = target.with_file_name(format!(".{name}.sheansuke-{}.tmp", std::process::id()));
    fs::write(&tmp, content)?;
    #[cfg(unix)]
    { use std::os::unix::fs::PermissionsExt; fs::set_permissions(&tmp, fs::Permissions::from_mode(0o600))?; }
    fs::rename(&tmp, target).inspect_err(|_| { let _ = fs::remove_file(&tmp); })
}

#[derive(Default)]
struct Login { running: bool, url: Option<String>, error: Option<String> }
static LOGIN: LazyLock<Mutex<Login>> = LazyLock::new(Mutex::default);
fn login() -> std::sync::MutexGuard<'static, Login> { LOGIN.lock().unwrap_or_else(|e| e.into_inner()) }

/// Settings > Providers > Codex: "status" and "login" (browser sign-in for the app home, own-login mode).
pub(super) async fn action(action: &str) -> Result<Value, String> {
    let home = app_home().ok_or("No encuentro la carpeta de la app para Codex.")?;
    match action {
        "status" => {}
        "login" => start_login(&home)?,
        _ => return Err("Acción desconocida.".into()),
    }
    let state = login();
    Ok(json!({"loggedIn": home.join(AUTH).is_file(), "personalLoginAvailable": user_home().is_some_and(|h| h.join(AUTH).is_file()),
        "personalLoginKeyring": user_home().is_some_and(|h| { let s = credentials_store(&h); s == "keyring" || (s == "auto" && !h.join(AUTH).is_file()) }),
        "home": home.to_string_lossy(), "loginRunning": state.running, "loginUrl": state.url, "loginError": state.error}))
}

/// Runs `codex login` with the app home in the background; it opens the browser and ends when the user signs in.
fn start_login(home: &Path) -> Result<(), String> {
    let mut state = login();
    if state.running { return Ok(()); }
    fs::create_dir_all(home).map_err(|e| e.to_string())?;
    let mut c = super::exec_path::command("codex");
    #[cfg(windows)]
    c.creation_flags(0x08000000); // CREATE_NO_WINDOW
    c.args(["login"]).env("CODEX_HOME", home).env_remove("OPENAI_API_KEY").env_remove("CODEX_API_KEY")
        .stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).kill_on_drop(true);
    let mut child = c.spawn().map_err(|e| super::exec_path::spawn_error("codex", &e))?;
    *state = Login { running: true, url: None, error: None };
    let (out, err) = (child.stdout.take(), child.stderr.take());
    // The sign-in URL, in case the browser did not open by itself.
    for stream in [out.map(|s| Box::new(s) as Box<dyn tokio::io::AsyncRead + Unpin + Send>), err.map(|s| Box::new(s) as Box<dyn tokio::io::AsyncRead + Unpin + Send>)].into_iter().flatten() {
        tokio::spawn(async move {
            let mut lines = BufReader::new(stream).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                if let Some(at) = line.find("https://") {
                    let url: String = line[at..].split_whitespace().next().unwrap_or_default().to_owned();
                    let mut state = login();
                    if state.url.is_none() { state.url = Some(url); }
                }
            }
        });
    }
    tokio::spawn(async move {
        let result = tokio::time::timeout(LOGIN_TIMEOUT, child.wait()).await;
        let mut state = login();
        state.running = false;
        state.error = match result {
            Ok(Ok(status)) if status.success() => None,
            Ok(Ok(status)) => Some(format!("codex login terminó con {status}")),
            Ok(Err(e)) => Some(e.to_string()),
            Err(_) => Some("Tiempo de espera agotado".into()),
        };
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, SystemTime};

    const OLD: &str = r#"{"tokens":{"refresh_token":"r1"}}"#;
    const RENEWED: &str = r#"{"tokens":{"refresh_token":"r2"}}"#;
    const NEW_LOGIN: &str = r#"{"tokens":{"refresh_token":"user-new"}}"#;

    struct Env { user: PathBuf, files: Shared, root: PathBuf }
    fn env() -> Env {
        let root = std::env::temp_dir().join(format!("sheansuke-codex-auth-{}", uuid::Uuid::new_v4()));
        let (user, home) = (root.join("user-codex"), root.join("codex-home"));
        fs::create_dir_all(&user).unwrap();
        fs::create_dir_all(&home).unwrap();
        let files = Shared::new(&user, &home, &root);
        Env { user, files, root }
    }
    impl Drop for Env { fn drop(&mut self) { let _ = fs::remove_dir_all(&self.root); } }
    fn read(p: &Path) -> String { fs::read_to_string(p).unwrap() }
    /// Sets a file's modification time `secs` seconds from now (negative: in the past).
    fn touch(p: &Path, secs: i64) {
        let at = if secs >= 0 { SystemTime::now() + Duration::from_secs(secs as u64) } else { SystemTime::now() - Duration::from_secs((-secs) as u64) };
        fs::File::options().write(true).open(p).unwrap().set_modified(at).unwrap();
    }

    #[test]
    fn first_run_copies_the_user_login_backs_it_up_and_remembers_it() {
        let e = env();
        fs::write(&e.files.theirs, OLD).unwrap();
        sync_before_run(&e.user, &e.files).unwrap();
        assert_eq!(read(&e.files.ours), OLD);
        assert_eq!(read(&e.files.backup), OLD, "backup written before the first write");
        assert_eq!(load_state(&e.files.state), Some(fingerprint(OLD.as_bytes())));
        assert!(!read(&e.files.state).contains("r1"), "the state file never holds the credentials");
    }

    #[test]
    fn a_renewal_goes_back_to_the_user_even_after_a_restart() {
        let e = env();
        fs::write(&e.files.theirs, OLD).unwrap();
        sync_before_run(&e.user, &e.files).unwrap();
        // Codex renewed the login in the app home; the app was restarted before after_run (nothing in memory).
        fs::write(&e.files.ours, RENEWED).unwrap();
        touch(&e.files.theirs, 30); // even with a user file that looks newer (clock skew, sync tools…)
        sync_before_run(&e.user, &e.files).unwrap();
        assert_eq!(read(&e.files.theirs), RENEWED, "written back: the user's file was still the one the app placed");
        assert_eq!(read(&e.files.ours), RENEWED);
        assert_eq!(read(&e.files.backup), OLD);
        assert_eq!(load_state(&e.files.state), Some(fingerprint(RENEWED.as_bytes())));
    }

    #[test]
    fn a_renewed_app_copy_is_never_replaced_by_an_older_user_file() {
        let e = env();
        fs::write(&e.files.theirs, OLD).unwrap();
        sync_before_run(&e.user, &e.files).unwrap();
        fs::write(&e.files.ours, RENEWED).unwrap();
        // The write-back cannot happen: the user's file changed meanwhile, but it is older than the renewed copy.
        fs::write(&e.files.theirs, NEW_LOGIN).unwrap();
        touch(&e.files.theirs, -60);
        sync_before_run(&e.user, &e.files).unwrap();
        assert_eq!(read(&e.files.ours), RENEWED, "the renewed app copy is kept");
        assert_eq!(read(&e.files.theirs), NEW_LOGIN, "and the user's file is not touched");
    }

    #[test]
    fn a_strictly_newer_valid_user_login_wins() {
        let e = env();
        fs::write(&e.files.theirs, OLD).unwrap();
        sync_before_run(&e.user, &e.files).unwrap();
        fs::write(&e.files.ours, RENEWED).unwrap();
        touch(&e.files.ours, -60);
        fs::write(&e.files.theirs, NEW_LOGIN).unwrap(); // the user signed in again, after the renewal
        sync_before_run(&e.user, &e.files).unwrap();
        assert_eq!(read(&e.files.ours), NEW_LOGIN);
        assert_eq!(read(&e.files.theirs), NEW_LOGIN);
    }

    #[test]
    fn an_invalid_user_file_never_replaces_or_receives_anything() {
        let e = env();
        fs::write(&e.files.theirs, OLD).unwrap();
        sync_before_run(&e.user, &e.files).unwrap();
        fs::write(&e.files.ours, RENEWED).unwrap();
        fs::write(&e.files.theirs, "{\"tokens\":").unwrap(); // half-written by another program
        touch(&e.files.theirs, 60);
        sync_before_run(&e.user, &e.files).unwrap();
        assert_eq!(read(&e.files.ours), RENEWED, "a broken user file does not replace a valid app copy");
        assert_eq!(read(&e.files.theirs), "{\"tokens\":", "nor is it overwritten (it is not the file the app placed)");
    }

    #[test]
    fn a_broken_app_copy_is_not_written_back_and_is_replaced() {
        let e = env();
        fs::write(&e.files.theirs, OLD).unwrap();
        sync_before_run(&e.user, &e.files).unwrap();
        fs::write(&e.files.ours, "[1,2").unwrap();
        after_run_with(&e);
        assert_eq!(read(&e.files.theirs), OLD, "invalid JSON never goes back");
        sync_before_run(&e.user, &e.files).unwrap();
        assert_eq!(read(&e.files.ours), OLD);
    }

    #[test]
    fn unknown_origin_keeps_a_newer_app_copy_without_touching_the_user() {
        // Upgrade from the version that kept this in memory: no state file yet.
        let e = env();
        fs::write(&e.files.theirs, OLD).unwrap();
        touch(&e.files.theirs, -120);
        fs::write(&e.files.ours, RENEWED).unwrap();
        sync_before_run(&e.user, &e.files).unwrap();
        assert_eq!(read(&e.files.ours), RENEWED);
        assert_eq!(read(&e.files.theirs), OLD);
        assert!(!e.files.backup.exists(), "nothing was written, so no backup was needed");
        // Unknown origin and an OLDER app copy: the user's login is used.
        touch(&e.files.ours, -600);
        sync_before_run(&e.user, &e.files).unwrap();
        assert_eq!(read(&e.files.ours), OLD);
        assert_eq!(read(&e.files.backup), OLD);
    }

    #[test]
    fn the_user_file_is_never_written_without_a_backup() {
        let e = env();
        fs::write(&e.files.theirs, OLD).unwrap();
        sync_before_run(&e.user, &e.files).unwrap();
        fs::write(&e.files.ours, RENEWED).unwrap();
        // A backup path that cannot be written (its parent is a file).
        let blocked = Shared { backup: e.files.theirs.join("backup.json"), ..Shared::new(&e.user, e.files.ours.parent().unwrap(), &e.root) };
        assert!(!write_back(&blocked));
        assert_eq!(read(&e.files.theirs), OLD);
    }

    #[test]
    fn after_run_writes_back_a_renewal_and_ignores_unchanged_copies() {
        let e = env();
        fs::write(&e.files.theirs, OLD).unwrap();
        sync_before_run(&e.user, &e.files).unwrap();
        assert!(!write_back(&e.files), "nothing changed");
        fs::write(&e.files.ours, RENEWED).unwrap();
        assert!(write_back(&e.files));
        assert_eq!(read(&e.files.theirs), RENEWED);
        assert!(!write_back(&e.files), "only once");
    }

    #[test]
    fn keyring_logins_get_a_clear_message() {
        let e = env();
        fs::write(e.user.join("config.toml"), "model = \"x\"\ncli_auth_credentials_store = \"keyring\" # macOS Keychain\n[profiles.a]\n").unwrap();
        fs::write(&e.files.theirs, OLD).unwrap();
        let error = sync_before_run(&e.user, &e.files).unwrap_err();
        assert!(error.contains("llavero") && error.contains("sesión propia"), "{error}");
        assert!(!e.files.ours.exists(), "nothing copied");
        // "auto" with no auth.json: the login is in the keyring.
        fs::write(e.user.join("config.toml"), "cli_auth_credentials_store = 'auto'\n").unwrap();
        fs::remove_file(&e.files.theirs).unwrap();
        assert!(sync_before_run(&e.user, &e.files).unwrap_err().contains("llavero"));
        // "auto" with an auth.json, or the key only inside a table: the file is shared as usual.
        fs::write(&e.files.theirs, OLD).unwrap();
        assert!(sync_before_run(&e.user, &e.files).is_ok());
        fs::write(e.user.join("config.toml"), "[profiles.x]\ncli_auth_credentials_store = \"keyring\"\n").unwrap();
        assert_eq!(credentials_store(&e.user), "file");
    }

    #[test]
    fn missing_user_login_says_how_to_sign_in() {
        let e = env();
        let error = sync_before_run(&e.user, &e.files).unwrap_err();
        assert!(error.contains("codex login"), "{error}");
    }

    #[test]
    fn choice_rules() {
        let (o, r) = (OLD.as_bytes(), RENEWED.as_bytes());
        assert_eq!(choose(o, None, None, false), Choice::UseTheirs);
        assert_eq!(choose(o, Some(b"{"), Some(&fingerprint(o)), false), Choice::UseTheirs);
        assert_eq!(choose(b"nope", Some(r), None, true), Choice::KeepOurs);
        assert_eq!(choose(o, Some(r), Some(&fingerprint(r)), false), Choice::UseTheirs, "app copy unchanged since placed");
        assert_eq!(choose(o, Some(r), Some(&fingerprint(o)), false), Choice::KeepOurs, "renewed");
        assert_eq!(choose(o, Some(r), Some(&fingerprint(o)), true), Choice::UseTheirs, "renewed but the user's is strictly newer");
        assert_eq!(choose(o, Some(r), None, false), Choice::KeepOurs);
    }

    fn after_run_with(e: &Env) { write_back(&e.files); }
}
