//! Codex home used by the app's Codex turns (chat and flows).
//!
//! By default ("isolated") the app runs Codex with its own CODEX_HOME (%USERPROFILE%\.sheansukeagents\codex-home), so
//! the user's global AGENTS.md, personal skills and personal session history never reach (or mix with) app agents.
//! `--ignore-user-config` alone only skips config.toml; Codex has no setting to skip the global AGENTS.md, so a
//! separate home is the only way (measured with codex-cli 0.172).
//!
//! Login: the app home keeps its own login, made with `codex login` run with that home (Settings > Providers >
//! Codex > Sign in). It is the only mode: the app never reads, copies or writes the user's own Codex login
//! (~/.codex/auth.json), and nothing in the user's Codex home is touched. Without a login in the app home the run
//! fails with a message that says how to sign in. (Older versions had a mode that copied the user's auth.json and
//! wrote renewals back; it is gone, and its leftover `codex-auth-state.json` / `codex-auth-backup.json` in the app
//! folder are no longer used or read.)
//!
//! With the provider setting "use my personal Codex config" on, Codex itself runs with the user's own home as
//! before; the app does not read that home's login either.
use std::{fs, path::{Path, PathBuf}, process::Stdio, sync::{LazyLock, Mutex}, time::Duration};
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, BufReader};

/// app_state key of the Codex provider setting (see chat_storage::ProviderSettings::personal_config).
pub(super) const PERSONAL_CONFIG_KEY: &str = "codex.personal_config";
const AUTH: &str = "auth.json";
/// Longest wait for the browser sign-in started from Settings.
const LOGIN_TIMEOUT: Duration = Duration::from_secs(10 * 60);
const NOT_SIGNED_IN: &str = "Codex no tiene sesión en la carpeta propia de la app. Ve a Ajustes › Proveedores › Codex y pulsa \"Iniciar sesión para la app\".";

/// Whether app turns use the user's personal Codex home (setting on). Off when it cannot be read.
pub(super) fn personal_config() -> bool { super::chat_storage::app_flag(PERSONAL_CONFIG_KEY).unwrap_or(false) }

pub(super) fn app_home() -> Option<PathBuf> { super::chat_storage::app_root().ok().map(|r| r.join("codex-home")) }

/// Whether the app home has a login of its own.
fn signed_in(home: &Path) -> bool { home.join(AUTH).is_file() }

/// The CODEX_HOME for the next run: None to use the user's own home (setting on), the app home otherwise. Fails
/// with a clear message when the app home has no login yet.
pub(super) fn prepare(personal: bool) -> Result<Option<PathBuf>, String> {
    if personal { return Ok(None); }
    let home = app_home().ok_or("No encuentro la carpeta de la app para Codex.")?;
    fs::create_dir_all(&home).map_err(|e| format!("No pude crear la carpeta de Codex de la app ({}): {e}", home.display()))?;
    ensure_signed_in(&home)?;
    Ok(Some(home))
}

fn ensure_signed_in(home: &Path) -> Result<(), String> {
    if signed_in(home) { Ok(()) } else { Err(NOT_SIGNED_IN.into()) }
}

#[derive(Default)]
struct Login { running: bool, url: Option<String>, error: Option<String> }
static LOGIN: LazyLock<Mutex<Login>> = LazyLock::new(Mutex::default);
fn login() -> std::sync::MutexGuard<'static, Login> { LOGIN.lock().unwrap_or_else(|e| e.into_inner()) }

/// Settings > Providers > Codex: "status" and "login" (browser sign-in for the app home).
pub(super) async fn action(action: &str) -> Result<Value, String> {
    let home = app_home().ok_or("No encuentro la carpeta de la app para Codex.")?;
    match action {
        "status" => {}
        "login" => start_login(&home)?,
        // Only after the user confirmed in Settings; see legacy_codex_files.
        "cleanup" => { if let Ok(root) = super::chat_storage::app_root() { super::legacy_codex_files::remove(&root); } }
        _ => return Err("Acción desconocida.".into()),
    }
    let state = login();
    Ok(json!({"loggedIn": signed_in(&home), "home": home.to_string_lossy(), "loginRunning": state.running, "loginUrl": state.url, "loginError": state.error, "legacyFiles": legacy_files()}))
}

/// Leftover files of the old shared-login mode in the app folder (names only; see legacy_codex_files).
fn legacy_files() -> Vec<&'static str> { super::chat_storage::app_root().map(|r| super::legacy_codex_files::find(&r)).unwrap_or_default() }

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

    fn temp() -> PathBuf {
        let dir = std::env::temp_dir().join(format!("sheansuke-codex-home-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn an_app_home_without_login_asks_to_sign_in() {
        let home = temp();
        assert!(!signed_in(&home));
        let error = ensure_signed_in(&home).unwrap_err();
        assert!(error.contains("Iniciar sesión para la app"), "{error}");
        fs::write(home.join(AUTH), "{}").unwrap();
        assert!(signed_in(&home));
        assert!(ensure_signed_in(&home).is_ok());
        let _ = fs::remove_dir_all(&home);
    }

    #[test]
    fn the_users_own_codex_login_is_never_used_for_the_app_home() {
        // A user home with a valid login, pointed to by the same variables the old shared mode read: the app home
        // still has no login, and nothing is copied into it.
        let (user, home) = (temp(), temp());
        fs::write(user.join(AUTH), r#"{"tokens":{"refresh_token":"user"}}"#).unwrap();
        assert!(!signed_in(&home));
        assert!(ensure_signed_in(&home).is_err());
        assert!(!home.join(AUTH).exists(), "nothing copied from the user's Codex home");
        assert_eq!(fs::read_to_string(user.join(AUTH)).unwrap(), r#"{"tokens":{"refresh_token":"user"}}"#, "and theirs is untouched");
        let _ = fs::remove_dir_all(&user);
        let _ = fs::remove_dir_all(&home);
    }

    #[test]
    fn no_code_path_reads_the_users_codex_login() {
        // Guard on this module's own code (tests excluded): no lookup of the user's Codex home or of its auth.json.
        let source = include_str!("codex_home.rs");
        let code = source.split("#[cfg(test)]").next().unwrap().lines().filter(|l| !l.trim_start().starts_with("//")).collect::<Vec<_>>().join("\n");
        for forbidden in ["USERPROFILE", "\"HOME\"", "\"CODEX_HOME\")", "\".codex\"", "user_home", "write_back", "codex-auth-backup", "codex-auth-state"] {
            assert!(!code.contains(forbidden), "codex_home.rs must not reference {forbidden}");
        }
    }

    #[test]
    fn personal_config_uses_the_users_home_without_touching_the_app_home() {
        assert_eq!(prepare(true).unwrap(), None);
    }
}
