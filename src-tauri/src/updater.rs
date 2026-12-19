//! Desktop updates from published GitHub releases. Tauri verifies the signed bundle before installation.
use serde::{Deserialize, Serialize};
use std::time::Duration;
use tauri_plugin_updater::UpdaterExt;

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    draft: bool,
    prerelease: bool,
    assets: Vec<Asset>,
}
#[derive(Deserialize)]
struct Asset { name: String }

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateInfo {
    configured: bool,
    version: Option<String>,
    notes: Option<String>,
}

fn configured() -> bool {
    // Microsoft Store owns updates for packages built with this feature.
    if cfg!(feature = "store-distribution") { return false; }
    serde_json::from_str::<serde_json::Value>(include_str!("../tauri.conf.json"))
        .ok().and_then(|v| v["plugins"]["updater"]["pubkey"].as_str().map(|s| !s.trim().is_empty()))
        .unwrap_or(false)
}

fn manifest_tag(releases: &[Release], allow_beta: bool) -> Option<&str> {
    releases.iter().find(|r| !r.draft && (allow_beta || !r.prerelease)
        && r.tag_name.starts_with('v')
        && r.tag_name.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-')
        && r.assets.iter().any(|a| a.name == "latest.json"))
        .map(|r| r.tag_name.as_str())
}

async fn available(app: &tauri::AppHandle) -> Result<Option<tauri_plugin_updater::Update>, String> {
    if !configured() { return Err("Updater is not configured".into()); }
    let client = reqwest::Client::builder().timeout(Duration::from_secs(30))
        .user_agent("Sheansuke-Agents-Updater").build().map_err(|_| "Update check failed")?;
    let response = client.get("https://api.github.com/repos/Sheansuke/sheansuke-agents/releases?per_page=30")
        .send().await.map_err(|_| "Update check failed")?
        .error_for_status().map_err(|_| "Update check failed")?
        .text().await.map_err(|_| "Update check failed")?;
    let releases: Vec<Release> = serde_json::from_str(&response).map_err(|_| "Update check failed")?;
    let Some(tag) = manifest_tag(&releases, !app.package_info().version.pre.is_empty()) else { return Ok(None) };
    let endpoint = format!("https://github.com/Sheansuke/sheansuke-agents/releases/download/{tag}/latest.json")
        .parse().map_err(|_| "Update check failed")?;
    app.updater_builder().endpoints(vec![endpoint]).map_err(|_| "Update check failed")?
        .timeout(Duration::from_secs(30)).build().map_err(|_| "Update check failed")?
        .check().await.map_err(|_| "Update check failed".into())
}

#[tauri::command]
pub async fn check_update(app: tauri::AppHandle) -> Result<UpdateInfo, String> {
    if !configured() { return Ok(UpdateInfo { configured: false, version: None, notes: None }); }
    let update = available(&app).await?;
    Ok(UpdateInfo { configured: true, version: update.as_ref().map(|u| u.version.clone()),
        notes: update.and_then(|u| u.body) })
}

#[tauri::command]
pub async fn install_update(app: tauri::AppHandle, version: String) -> Result<(), String> {
    let _guard = INSTALL_LOCK.try_lock().map_err(|_| "Update already in progress")?;
    let update = available(&app).await?.ok_or("Update no longer available")?;
    if update.version != version { return Err("Update changed; check again".into()); }
    let bytes = update.download(|_, _| {}, || {}).await.map_err(|_| "Update download failed")?;
    // Work and in-memory approvals must survive until the user has finished them.
    let (status, _) = crate::engine::background::read();
    if crate::engine::background::quit_needs_confirmation(&status) {
        return Err("Finish active work before installing".into());
    }
    update.install(bytes).map_err(|_| "Update installation failed")?;
    app.restart();
}

static INSTALL_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn selects_only_published_signed_channels() {
        let releases: Vec<Release> = serde_json::from_str(r#"[
            {"tag_name":"v3.0.0","draft":true,"prerelease":false,"assets":[{"name":"latest.json"}]},
            {"tag_name":"v2.0.0-beta.1","draft":false,"prerelease":true,"assets":[{"name":"latest.json"}]},
            {"tag_name":"v1.0.0","draft":false,"prerelease":false,"assets":[{"name":"latest.json"}]}
        ]"#).unwrap();
        assert_eq!(manifest_tag(&releases, true), Some("v2.0.0-beta.1"));
        assert_eq!(manifest_tag(&releases, false), Some("v1.0.0"));
    }
}
