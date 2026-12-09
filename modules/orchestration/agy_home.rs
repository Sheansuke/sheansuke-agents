//! Antigravity home used by the app's `agy acp` turns.
//!
//! agy loads the user's whole `~/.gemini` into every new session: the skills and plugins catalog, `GEMINI.md` and the
//! MCP servers of their own config (measured with agy 1.5.27: a plain "hi" cost 18.3k input tokens, 10.0k with an empty
//! folder). By default ("isolated") the app runs `agy acp --gemini-dir <app folder>\agy-home`, so app agents only get
//! what the app gives them. The sign-in does not live in that folder (a fresh empty one still authenticates), so
//! the isolated mode needs no copy of the user's login and `agy acp --login` is unchanged.
//!
//! With the provider setting "use my personal Antigravity config" on, agy runs as before with the user's own folder.
//! `agy models` and `agy usage` take no folder flag and are not affected.
use std::path::PathBuf;

/// app_state key of the Antigravity provider setting (see chat_storage::ProviderSettings::personal_config).
pub(super) const PERSONAL_CONFIG_KEY: &str = "antigravity.personal_config";

/// Whether app turns use the user's personal agy folder (setting on). Off when it cannot be read.
pub(super) fn personal_config() -> bool { super::chat_storage::app_flag(PERSONAL_CONFIG_KEY).unwrap_or(false) }

/// The app's own agy folder: %USERPROFILE%\.sheansukeagents\agy-home.
pub(super) fn app_home() -> Option<PathBuf> { super::chat_storage::app_root().ok().map(|r| r.join("agy-home")) }

/// The arguments that point `agy acp` at the app's folder (created if missing); none with the personal config.
/// Fails rather than silently falling back to the user's folder when the app's cannot be prepared.
pub(super) fn acp_args(personal: bool) -> Result<Vec<String>, String> {
    if personal { return Ok(Vec::new()); }
    let home = app_home().ok_or("No encuentro la carpeta de la app para Antigravity.")?;
    isolated_args(&home)
}

fn isolated_args(home: &std::path::Path) -> Result<Vec<String>, String> {
    std::fs::create_dir_all(home).map_err(|e| format!("No pude crear la carpeta de Antigravity de la app ({}): {e}", home.display()))?;
    Ok(vec!["--gemini-dir".to_owned(), home.to_string_lossy().into_owned()])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_isolated_mode_points_agy_at_a_created_app_folder_and_the_personal_mode_adds_nothing() {
        assert!(acp_args(true).unwrap().is_empty());
        let home = std::env::temp_dir().join(format!("agy-home-test-{}", uuid::Uuid::new_v4())).join("agy-home");
        let args = isolated_args(&home).unwrap();
        assert_eq!(args, vec!["--gemini-dir".to_owned(), home.to_string_lossy().into_owned()]);
        assert!(home.is_dir());
        let _ = std::fs::remove_dir_all(home.parent().unwrap());
    }
}
