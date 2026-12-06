//! Codex home used by the app's Codex turns (chat and flows).
//!
//! By default ("isolated") the app runs Codex with its own CODEX_HOME (%USERPROFILE%\.sheansukeagents\codex-home), so
//! the user's global AGENTS.md, personal skills and personal session history never reach (or mix with) app agents.
//! `--ignore-user-config` alone only skips config.toml; Codex has no setting to skip the global AGENTS.md, so a
//! separate home is the only way (measured with codex-cli 0.172).
//!
//! Login, two modes (Settings > Providers > Codex):
//! - Shared (default): before each run the user's `auth.json` is copied into the app home. When Codex renews the
//!   login there (ChatGPT refresh tokens rotate, so the old copy stops working), the renewed file is written back to
//!   the user's home, so their own Codex is not left with a used token. The write-back happens only when the app copy
//!   changed, is valid JSON, is newer than the user's file and the user's file is still the one the app copied; it
//!   goes through a temporary file renamed over `auth.json`, and the user's previous file is backed up once in the
//!   app folder (codex-auth-backup.json). Nothing else in the user's Codex home is written or deleted.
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

/// Whether app turns use the user's personal Codex home (setting on). Off when it cannot be read.
pub(super) fn personal_config() -> bool { super::chat_storage::app_flag(PERSONAL_CONFIG_KEY).unwrap_or(false) }
fn own_login() -> bool { super::chat_storage::app_flag(OWN_LOGIN_KEY).unwrap_or(false) }

/// Content of auth.json as the app last copied it into (or wrote it back from) its own home, in shared mode.
static PLACED: Mutex<Option<Vec<u8>>> = Mutex::new(None);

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
    let theirs = fs::read(user.join(AUTH)).map_err(|_| format!("No encontré tu sesión de Codex ({}). Inicia sesión con `codex login` en una terminal, o en Ajustes › Proveedores › Codex elige una sesión propia para la app.", user.join(AUTH).display()))?;
    let mut placed = PLACED.lock().unwrap_or_else(|e| e.into_inner());
    // A renewal from an earlier run that could not be written back yet goes back first.
    write_back_if_renewed(&home, &user, &mut placed);
    let theirs = fs::read(user.join(AUTH)).unwrap_or(theirs);
    if fs::read(home.join(AUTH)).ok().as_deref() != Some(theirs.as_slice()) {
        write_file(&home.join(AUTH), &theirs).map_err(|e| format!("No pude copiar tu sesión de Codex a la carpeta de la app: {e}"))?;
    }
    *placed = Some(theirs);
    Ok(Some(home))
}

/// After a run with `prepare`'s home: in shared mode, gives a renewed login back to the user (see the module notes).
pub(super) fn after_run(home: Option<&Path>) {
    let (Some(home), Some(user)) = (home, user_home()) else { return };
    if own_login() { return; }
    let mut placed = PLACED.lock().unwrap_or_else(|e| e.into_inner());
    write_back_if_renewed(home, &user, &mut placed);
}

fn write_back_if_renewed(home: &Path, user: &Path, placed: &mut Option<Vec<u8>>) {
    let Some(last) = placed.clone() else { return };
    let (ours_path, theirs_path) = (home.join(AUTH), user.join(AUTH));
    let Ok(ours) = fs::read(&ours_path) else { return };
    if ours == last { return; }
    // Valid, and newer than the user's file, which must still be the one the app copied (else the user signed in
    // again meanwhile and theirs wins on the next run).
    if serde_json::from_slice::<Value>(&ours).map(|v| !v.is_object()).unwrap_or(true) { return; }
    let Ok(theirs) = fs::read(&theirs_path) else { return };
    if theirs != last { return; }
    let modified = |p: &Path| fs::metadata(p).and_then(|m| m.modified()).ok();
    if let (Some(a), Some(b)) = (modified(&ours_path), modified(&theirs_path)) { if a <= b { return; } }
    if let Some(backup) = super::chat_storage::app_root().ok().map(|r| r.join("codex-auth-backup.json")) {
        if !backup.exists() {
            if let Err(e) = write_file(&backup, &theirs) { eprintln!("[sheansuke] Codex: no pude respaldar tu auth.json; no lo toco: {e}"); return; }
        }
    }
    match write_file(&theirs_path, &ours) {
        Ok(()) => *placed = Some(ours),
        Err(e) => eprintln!("[sheansuke] Codex: no pude devolver el inicio de sesión renovado a tu carpeta de Codex: {e}"),
    }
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
        "home": home.to_string_lossy(), "loginRunning": state.running, "loginUrl": state.url, "loginError": state.error}))
}

/// Runs `codex login` with the app home in the background; it opens the browser and ends when the user signs in.
fn start_login(home: &Path) -> Result<(), String> {
    let mut state = login();
    if state.running { return Ok(()); }
    fs::create_dir_all(home).map_err(|e| e.to_string())?;
    let mut c = tokio::process::Command::new("codex");
    #[cfg(windows)]
    c.creation_flags(0x08000000); // CREATE_NO_WINDOW
    c.args(["login"]).env("CODEX_HOME", home).env_remove("OPENAI_API_KEY").env_remove("CODEX_API_KEY")
        .stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).kill_on_drop(true);
    let mut child = c.spawn().map_err(|e| format!("No pude iniciar `codex login`: {e}"))?;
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
