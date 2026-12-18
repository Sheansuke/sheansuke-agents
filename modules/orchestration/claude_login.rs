//! Claude Code's own browser sign-in. No credentials are read or stored by the app.
use std::{process::Stdio, sync::{LazyLock, Mutex}, time::Duration};
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, BufReader};

#[derive(Default)]
struct Login { running: bool, url: Option<String>, error: Option<String> }
static LOGIN: LazyLock<Mutex<Login>> = LazyLock::new(Mutex::default);
fn login() -> std::sync::MutexGuard<'static, Login> { LOGIN.lock().unwrap_or_else(|e| e.into_inner()) }

pub(super) async fn action(action: &str) -> Result<Value, String> {
    match action {
        "status" => {}
        "login" => start()?,
        _ => return Err("Acción desconocida.".into()),
    }
    // The CLI may exit with 1 when signed out while still returning valid JSON.
    let mut cmd = super::exec_path::command("claude");
    #[cfg(windows)]
    cmd.creation_flags(0x08000000);
    cmd.args(["auth", "status", "--json"]).stdin(Stdio::null()).kill_on_drop(true);
    super::sanitize_child(&mut cmd);
    let status = tokio::time::timeout(Duration::from_secs(15), cmd.output()).await;
    let (signed, available) = match status {
        Ok(Ok(output)) => match serde_json::from_slice::<Value>(&output.stdout) {
            Ok(v) => (v["loggedIn"] == true && v["authMethod"] == "claude.ai"
                && v["apiProvider"] == "firstParty"
                && matches!(v["subscriptionType"].as_str(), Some("pro" | "max" | "ultra" | "team" | "enterprise")), true),
            Err(_) => (false, false),
        },
        _ => (false, false),
    };
    let state = login();
    Ok(json!({"signedIn": signed, "available": available, "running": state.running, "url": state.url, "error": state.error}))
}

fn start() -> Result<(), String> {
    let mut state = login();
    if state.running { return Ok(()); }
    let mut cmd = super::exec_path::command("claude");
    #[cfg(windows)]
    cmd.creation_flags(0x08000000);
    cmd.args(["auth", "login"]).stdin(Stdio::null()).stdout(Stdio::piped())
        .stderr(Stdio::piped()).kill_on_drop(true);
    super::sanitize_child(&mut cmd);
    let mut child = cmd.spawn().map_err(|e| super::exec_path::spawn_error("claude", &e))?;
    *state = Login { running: true, ..Login::default() };
    let (out, err) = (child.stdout.take(), child.stderr.take());
    for stream in [out.map(|s| Box::new(s) as Box<dyn tokio::io::AsyncRead + Unpin + Send>), err.map(|s| Box::new(s) as Box<dyn tokio::io::AsyncRead + Unpin + Send>)].into_iter().flatten() {
        tokio::spawn(async move {
            let mut lines = BufReader::new(stream).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                if let Some(at) = line.find("https://") {
                    let url = line[at..].split_whitespace().next().unwrap_or_default();
                    if url.starts_with("https://claude.ai/") || url.starts_with("https://console.anthropic.com/") {
                        let mut s = login();
                        if s.running && s.url.is_none() { s.url = Some(url.to_owned()); }
                    }
                }
            }
        });
    }
    tokio::spawn(async move {
        let result = tokio::time::timeout(Duration::from_secs(600), child.wait()).await;
        let _ = child.start_kill();
        let mut state = login();
        state.running = false;
        state.error = match result {
            Ok(Ok(s)) if s.success() => None,
            _ => Some("Claude sign-in did not complete. Retry or run claude auth login in a terminal.".into()),
        };
    });
    Ok(())
}
