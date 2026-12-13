//! Local Ollama as a way to run the Claude Code and Codex CLIs (phase 1 of the Ollama provider).
//!
//! The app does not talk to the model itself: it starts the same CLI as always and points that one process at the local
//! Ollama server, through environment variables (Claude Code) or `-c` overrides (Codex) given to that process only. Nothing
//! is written to `~/.claude` or `~/.codex`, and the user's own login is never touched. The file gate, skills and app MCPs
//! reach the CLI exactly as before.
//!
//! Facts measured on a real PC (gemma4:e4b, 2026-12-13): both CLIs answered and used tools against local Ollama without any
//! login, but they need a 32k context (Ollama's 8k default breaks Claude Code). Ollama only sets the context per model or
//! per server, so the app asks Ollama for a derived model (`<model>-ctx32k`, same weights, no extra download) and runs the CLI
//! with that one.
//!
//! This file has no dependency on the rest of the engine except `reqwest`/`serde_json`, so it is tested on its own.
use serde::Serialize;
use serde_json::{Value, json};
use std::time::Duration;

/// Context length (tokens) the CLIs are run with.
pub const CONTEXT_TOKENS: u64 = 32_768;
/// Suffix of the derived model that carries `CONTEXT_TOKENS`.
pub const DERIVED_SUFFIX: &str = "-ctx32k";
const TIMEOUT: Duration = Duration::from_secs(8);
/// Creating the derived model only copies metadata, but Ollama may need to load the base first.
const CREATE_TIMEOUT: Duration = Duration::from_secs(120);

/// Platforms (CLIs) that can run an Ollama model. Phase 2 and 3 (OpenCode, Hermes) are added here only once verified.
pub const PLATFORMS: [&str; 2] = ["claude", "codex"];
pub fn valid_platform(platform: &str) -> bool { PLATFORMS.contains(&platform) }

/// Base URL of the Ollama server: `OLLAMA_HOST` the way Ollama itself reads it (`host`, `host:port`, `:port`, `http(s)://…`),
/// default `http://127.0.0.1:11434`. A wildcard bind address (`0.0.0.0`, `::`) is reached through loopback.
pub fn base_url() -> String { base_url_from(std::env::var("OLLAMA_HOST").ok().as_deref()) }

pub fn base_url_from(host: Option<&str>) -> String {
    let raw = host.map(str::trim).filter(|h| !h.is_empty()).unwrap_or("127.0.0.1:11434");
    let (scheme, rest) = match raw.split_once("://") { Some((s, r)) if s == "http" || s == "https" => (s, r), Some(_) => ("http", "127.0.0.1:11434"), None => ("http", raw) };
    let rest = rest.trim_end_matches('/');
    let (name, port) = if let Some(v6) = rest.strip_prefix('[') {
        match v6.split_once(']') { Some((addr, tail)) => (format!("[{addr}]"), tail.strip_prefix(':').map(str::to_owned)), None => ("127.0.0.1".to_owned(), None) }
    } else { match rest.rsplit_once(':') { Some((n, p)) if !n.contains(':') => (n.to_owned(), Some(p.to_owned())), _ => (rest.to_owned(), None) } };
    let name = match name.as_str() { "" | "0.0.0.0" | "[::]" | "::" => "127.0.0.1".to_owned(), n => n.to_owned() };
    let port = port.filter(|p| !p.is_empty() && p.bytes().all(|c| c.is_ascii_digit())).unwrap_or_else(|| if scheme == "https" { "443".into() } else { "11434".into() });
    format!("{scheme}://{name}:{port}")
}

/// Model tags Ollama accepts: letters, digits and `-_.:/` (for example `gemma4:e4b` or `hf.co/user/model:Q4_K_M`).
pub fn valid_model(model: &str) -> bool {
    !model.is_empty() && model.len() <= 200 && model.as_bytes()[0].is_ascii_alphanumeric()
        && model.bytes().all(|c| c.is_ascii_alphanumeric() || b"-_.:/".contains(&c)) && !model.contains("..")
}

/// Name of the derived 32k model for `model` (`gemma4:e4b` → `gemma4:e4b-ctx32k`; a tag-less name gets `latest`).
pub fn derived_name(model: &str) -> String {
    if model.ends_with(DERIVED_SUFFIX) { return model.to_owned(); }
    let last = model.rsplit('/').next().unwrap_or(model);
    if last.contains(':') { format!("{model}{DERIVED_SUFFIX}") } else { format!("{model}:latest{DERIVED_SUFFIX}") }
}

/// The model as the user knows it: without the `-ctx32k` suffix of the copy the app runs (`gemma4:e4b-ctx32k` → `gemma4:e4b`).
pub fn display_model(model: &str) -> &str { model.strip_suffix(DERIVED_SUFFIX).unwrap_or(model) }

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct LocalModel {
    pub id: String,
    pub label: String,
    /// Size on disk in bytes, when Ollama reports it.
    #[serde(skip_serializing_if = "Option::is_none")] pub size: Option<u64>,
}

/// Models installed in Ollama, without the derived 32k copies the app makes. Error code `ollama.notRunning` when the server
/// does not answer.
pub async fn installed_models() -> Result<Vec<LocalModel>, String> { installed_models_at(&base_url()).await }
pub async fn installed_models_at(base: &str) -> Result<Vec<LocalModel>, String> {
    let value = get_json(base, "/api/tags").await?;
    Ok(parse_tags(&value))
}
pub fn parse_tags(value: &Value) -> Vec<LocalModel> {
    let mut out: Vec<LocalModel> = Vec::new();
    for item in value["models"].as_array().into_iter().flatten() {
        let Some(name) = item["model"].as_str().or_else(|| item["name"].as_str()) else { continue };
        if !valid_model(name) || name.ends_with(DERIVED_SUFFIX) || out.iter().any(|m| m.id == name) { continue; }
        out.push(LocalModel { id: name.to_owned(), label: name.to_owned(), size: item["size"].as_u64() });
    }
    out
}

/// What a model can do, from `/api/show` capabilities (`completion`, `tools`, `thinking`, `vision`…).
pub fn supports_tools(show: &Value) -> bool { show["capabilities"].as_array().is_some_and(|c| c.iter().any(|v| v == "tools")) }

/// Whether an installed model can call tools, for the model picker (`check_model` turns the same answer into an error before a turn).
pub async fn model_tools(base: &str, model: &str) -> Result<bool, String> {
    if !valid_model(model) { return Err("ollama.invalidModel".into()); }
    let show = post_json(base, "/api/show", &json!({"model": model}), TIMEOUT).await.map_err(|e| if e == "ollama.http404" { "ollama.modelMissing".to_owned() } else { e })?;
    Ok(supports_tools(&show))
}

/// Checks that `model` is installed and can call tools (an agent that cannot call tools cannot use the file gate). Errors are
/// codes the UI translates: `ollama.notRunning`, `ollama.modelMissing`, `ollama.noTools`, `ollama.invalidModel`.
pub async fn check_model(base: &str, model: &str) -> Result<(), String> {
    if !valid_model(model) { return Err("ollama.invalidModel".into()); }
    let show = post_json(base, "/api/show", &json!({"model": model}), TIMEOUT).await.map_err(|e| if e == "ollama.http404" { "ollama.modelMissing".to_owned() } else { e })?;
    if supports_tools(&show) { Ok(()) } else { Err("ollama.noTools".into()) }
}

/// Makes sure the derived 32k model exists and returns its name. Reuses it when it is already there.
pub async fn ensure_context_model(base: &str, model: &str) -> Result<String, String> {
    check_model(base, model).await?;
    let derived = derived_name(model);
    if derived == model { return Ok(derived); }
    if post_json(base, "/api/show", &json!({"model": derived}), TIMEOUT).await.is_ok() { return Ok(derived); }
    post_json(base, "/api/create", &json!({"model": derived, "from": model, "parameters": {"num_ctx": CONTEXT_TOKENS}, "stream": false}), CREATE_TIMEOUT).await?;
    Ok(derived)
}

/// Environment for one Claude Code process: the local server, no real login. The three default models are mapped to the local
/// one so the background calls (titles, summaries) do not ask Anthropic for a model Ollama does not have, and traffic that is not
/// needed is switched off. Set after the app's own sanitising, so it replaces what was removed there.
pub fn claude_env(base: &str, model: &str) -> Vec<(String, String)> {
    let mut env = vec![
        ("ANTHROPIC_BASE_URL".into(), base.to_owned()),
        ("ANTHROPIC_AUTH_TOKEN".into(), "ollama".into()),
        ("ANTHROPIC_API_KEY".into(), String::new()),
        ("CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC".into(), "1".into()),
    ];
    for var in ["ANTHROPIC_DEFAULT_HAIKU_MODEL", "ANTHROPIC_DEFAULT_SONNET_MODEL", "ANTHROPIC_DEFAULT_OPUS_MODEL"] { env.push((var.into(), model.to_owned())); }
    env
}

/// Tokens of the 32k context at which Codex compacts the conversation (75%, leaving room for the answer and tool results).
pub const CODEX_COMPACT_TOKENS: u64 = CONTEXT_TOKENS / 4 * 3;

/// `-c` overrides for one Codex process: a custom provider on the local server (no login, `wire_api = "responses"`). The id
/// `app_ollama` avoids Codex's reserved built-in `ollama`. The model itself is passed with `-m`/`model` as always.
/// Codex does not know a local model's context, so it is told: the window of the derived model and when to compact. `catalog`
/// is a model catalog file that describes the model (see `catalog_for`); without it Codex warns that it has no metadata for
/// the model and uses generic values.
pub fn codex_args(base: &str, catalog: Option<&str>) -> Vec<String> {
    let url = format!("{}/v1/", base.trim_end_matches('/'));
    let mut settings = vec![
        "model_provider=\"app_ollama\"".to_owned(),
        "model_providers.app_ollama.name=\"Ollama\"".to_owned(),
        format!("model_providers.app_ollama.base_url=\"{url}\""),
        "model_providers.app_ollama.wire_api=\"responses\"".to_owned(),
        "analytics.enabled=false".to_owned(),
        format!("model_context_window={CONTEXT_TOKENS}"),
        format!("model_auto_compact_token_limit={CODEX_COMPACT_TOKENS}"),
    ];
    // A TOML literal string, so Windows backslashes need no escaping; a path with a quote is not used.
    if let Some(path) = catalog.filter(|p| !p.contains('\'') && !p.contains('\n')) { settings.push(format!("model_catalog_json='{path}'")); }
    settings.into_iter().flat_map(|s| ["-c".to_owned(), s]).collect()
}

/// A Codex model catalog (`codex debug models` format) that describes one local model: a copy of a bundled GPT entry, because
/// the schema belongs to the installed Codex, with the local slug and the 32k window. None when `bundled` has no usable entry.
pub fn catalog_for(bundled: &Value, model: &str) -> Option<Value> {
    let models = bundled["models"].as_array()?;
    let template = models.iter().find(|m| m["visibility"] == "list" && m["use_responses_lite"] == false)
        .or_else(|| models.iter().find(|m| m["visibility"] == "list"))?;
    let mut entry = template.as_object()?.clone();
    for (key, value) in [
        ("slug", json!(model)), ("display_name", json!(model)), ("description", json!("Local Ollama model")), ("visibility", json!("hide")),
        ("context_window", json!(CONTEXT_TOKENS)), ("max_context_window", json!(CONTEXT_TOKENS)), ("upgrade", Value::Null),
        ("additional_speed_tiers", json!([])), ("service_tiers", json!([])), ("input_modalities", json!(["text"])), ("supports_search_tool", json!(false)),
    ] { if entry.contains_key(key) { entry.insert(key.to_owned(), value); } }
    Some(json!({"models": [entry]}))
}

/// Loads `model` into memory and keeps it there for a while, before the CLI starts. A cold load can take more than a minute
/// (62 s measured for gemma4:e4b), longer than the CLIs wait for the first byte of an answer, so the first request would fail
/// and be retried. Best effort: a failure here is reported by the turn itself.
pub async fn warm_up(base: &str, model: &str) {
    let _ = post_json(base, "/api/generate", &json!({"model": model, "keep_alive": "30m", "stream": false}), CREATE_TIMEOUT).await;
}

/// Longest a turn on a local model may run: a stuck server or model must end in a clear error, not an agent that stays "working".
pub const TURN_TIMEOUT: Duration = Duration::from_secs(15 * 60);

/// A turn that runs on a local model: where the server is and which (derived, 32k) model the CLI is given. Set around the
/// turn by `scope`, so the spawn sites (Claude and Codex) read it without every function in between growing a parameter. It
/// only lives in the turn's own task: a CLI started for anything else (model lists, usage, login checks) never sees it.
#[derive(Debug, Clone, PartialEq)]
pub struct Active { pub base: String, pub model: String }
tokio::task_local! { static ACTIVE: Active; }
/// Runs `turn` with `active` visible to `active()`; None runs it untouched (the provider's own service).
pub async fn scope<F: std::future::Future>(active: Option<Active>, turn: F) -> F::Output {
    match active { Some(a) => ACTIVE.scope(a, turn).await, None => turn.await }
}
pub fn active() -> Option<Active> { ACTIVE.try_with(Clone::clone).ok() }

/// Folder used as `CODEX_HOME` for Codex turns on a local model. It has no login and no config of its own, so it never
/// reads or touches the user's `~/.codex` nor the app's signed-in Codex home; the provider is given with `-c` overrides.
pub fn codex_home(app_root: &std::path::Path) -> std::path::PathBuf { app_root.join("codex-home-ollama") }

async fn get_json(base: &str, path: &str) -> Result<Value, String> { request(base, path, None, TIMEOUT).await }
async fn post_json(base: &str, path: &str, body: &Value, timeout: Duration) -> Result<Value, String> { request(base, path, Some(body), timeout).await }
async fn request(base: &str, path: &str, body: Option<&Value>, timeout: Duration) -> Result<Value, String> {
    let client = reqwest::Client::builder().timeout(timeout).no_proxy().build().map_err(|_| "ollama.notRunning".to_owned())?;
    let url = format!("{}{path}", base.trim_end_matches('/'));
    let response = match body { Some(b) => client.post(&url).header("content-type", "application/json").body(b.to_string()).send().await, None => client.get(&url).send().await }.map_err(|_| "ollama.notRunning".to_owned())?;
    let status = response.status();
    if !status.is_success() { return Err(format!("ollama.http{}", status.as_u16())); }
    let bytes = response.bytes().await.map_err(|_| "ollama.badResponse".to_owned())?;
    serde_json::from_slice::<Value>(&bytes).map_err(|_| "ollama.badResponse".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn host_is_read_the_way_ollama_reads_it() {
        assert_eq!(base_url_from(None), "http://127.0.0.1:11434");
        assert_eq!(base_url_from(Some("")), "http://127.0.0.1:11434");
        assert_eq!(base_url_from(Some("0.0.0.0")), "http://127.0.0.1:11434");
        assert_eq!(base_url_from(Some("0.0.0.0:5000")), "http://127.0.0.1:5000");
        assert_eq!(base_url_from(Some(":9999")), "http://127.0.0.1:9999");
        assert_eq!(base_url_from(Some("box.lan")), "http://box.lan:11434");
        assert_eq!(base_url_from(Some("https://ollama.example.com/")), "https://ollama.example.com:443");
        assert_eq!(base_url_from(Some("http://10.0.0.2:8080")), "http://10.0.0.2:8080");
        assert_eq!(base_url_from(Some("[::1]:11500")), "http://[::1]:11500");
        assert_eq!(base_url_from(Some("ftp://x")), "http://127.0.0.1:11434");
        assert_eq!(base_url_from(Some("host:abc")), "http://host:11434");
    }
    #[test]
    fn model_tags_are_validated_and_derived_names_are_stable() {
        for ok in ["gemma4:e4b", "qwen3:8b", "hf.co/user/model:Q4_K_M", "llama3"] { assert!(valid_model(ok), "{ok}"); }
        for bad in ["", "-x", ":x", "a b", "a;b", "../x", "a\nb", "x".repeat(201).as_str()] { assert!(!valid_model(bad), "{bad:?}"); }
        assert_eq!(derived_name("gemma4:e4b"), "gemma4:e4b-ctx32k");
        assert_eq!(derived_name("llama3"), "llama3:latest-ctx32k");
        assert_eq!(derived_name("hf.co/u/m:Q4"), "hf.co/u/m:Q4-ctx32k");
        assert_eq!(derived_name("gemma4:e4b-ctx32k"), "gemma4:e4b-ctx32k");
        assert!(valid_model(&derived_name("llama3")));
    }
    #[test]
    fn the_derived_copy_is_shown_under_the_users_model_name() {
        assert_eq!(display_model("gemma4:e4b-ctx32k"), "gemma4:e4b");
        assert_eq!(display_model("gemma4:e4b"), "gemma4:e4b");
        assert_eq!(display_model("llama3:latest-ctx32k"), "llama3:latest");
        assert_eq!(display_model(&derived_name("hf.co/u/m:Q4")), "hf.co/u/m:Q4");
    }
    #[test]
    fn installed_models_hide_the_apps_derived_copies() {
        let tags = json!({"models":[{"name":"gemma4:e4b","model":"gemma4:e4b","size":9000},{"name":"gemma4:e4b-ctx32k","model":"gemma4:e4b-ctx32k"},{"name":"bad name"},{"name":"gemma4:e4b"}]});
        let models = parse_tags(&tags);
        assert_eq!(models, vec![LocalModel { id: "gemma4:e4b".into(), label: "gemma4:e4b".into(), size: Some(9000) }]);
        assert!(parse_tags(&json!({})).is_empty());
    }
    #[test]
    fn tool_support_comes_from_the_capabilities_list() {
        assert!(supports_tools(&json!({"capabilities":["completion","tools"]})));
        assert!(!supports_tools(&json!({"capabilities":["completion"]})));
        assert!(!supports_tools(&json!({})));
    }
    #[test]
    fn claude_gets_a_local_endpoint_and_no_real_credentials() {
        let env = claude_env("http://127.0.0.1:11434", "m:1");
        let get = |k: &str| env.iter().find(|(n, _)| n == k).map(|(_, v)| v.as_str());
        assert_eq!(get("ANTHROPIC_BASE_URL"), Some("http://127.0.0.1:11434"));
        assert_eq!(get("ANTHROPIC_AUTH_TOKEN"), Some("ollama"));
        assert_eq!(get("ANTHROPIC_API_KEY"), Some(""));
        for var in ["ANTHROPIC_DEFAULT_HAIKU_MODEL", "ANTHROPIC_DEFAULT_SONNET_MODEL", "ANTHROPIC_DEFAULT_OPUS_MODEL"] { assert_eq!(get(var), Some("m:1")); }
        assert_eq!(get("CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC"), Some("1"));
    }
    #[test]
    fn codex_overrides_are_valid_toml_pairs_that_avoid_the_reserved_provider_id() {
        let args = codex_args("http://127.0.0.1:11434/", Some(r"C:\Users\me\codex-home-ollama\catalog.json"));
        assert!(args.chunks(2).all(|p| p[0] == "-c"));
        let table: toml::Table = args.chunks(2).map(|p| p[1].as_str()).collect::<Vec<_>>().join("\n").parse().unwrap();
        assert_eq!(table["model_provider"].as_str(), Some("app_ollama"));
        assert_eq!(table["model_providers"]["app_ollama"]["base_url"].as_str(), Some("http://127.0.0.1:11434/v1/"));
        assert_eq!(table["model_providers"]["app_ollama"]["wire_api"].as_str(), Some("responses"));
        assert_eq!(table["model_context_window"].as_integer(), Some(32768), "the window of the derived model");
        assert_eq!(table["model_auto_compact_token_limit"].as_integer(), Some(24576));
        assert_eq!(table["model_catalog_json"].as_str(), Some(r"C:\Users\me\codex-home-ollama\catalog.json"), "a Windows path survives as a literal string");
        assert!(!codex_args("http://127.0.0.1:11434", None).iter().any(|a| a.starts_with("model_catalog_json")));
        assert!(!codex_args("http://127.0.0.1:11434", Some("it's.json")).iter().any(|a| a.starts_with("model_catalog_json")), "a path that cannot be quoted is left out");
    }
    #[test]
    fn the_local_models_catalog_copies_a_bundled_entry_with_the_local_slug_and_window() {
        let bundled = json!({"models":[
            {"slug":"hidden","visibility":"hide","use_responses_lite":false,"context_window":1},
            {"slug":"gpt-lite","visibility":"list","use_responses_lite":true,"context_window":500000},
            {"slug":"gpt-5.5","visibility":"list","use_responses_lite":false,"context_window":272000,"max_context_window":272000,"upgrade":{"model":"x"},"service_tiers":[1],"shell_type":"unified_exec"}]});
        let catalog = catalog_for(&bundled, "gemma4:e4b-ctx32k").unwrap();
        let models = catalog["models"].as_array().unwrap();
        assert_eq!(models.len(), 1);
        let m = &models[0];
        assert_eq!((m["slug"].as_str(), m["context_window"].as_u64(), m["max_context_window"].as_u64()), (Some("gemma4:e4b-ctx32k"), Some(32768), Some(32768)));
        assert!(m["upgrade"].is_null() && m["service_tiers"] == json!([]), "no migration prompt or speed tiers");
        assert_eq!(m["shell_type"], "unified_exec", "the rest of the schema stays the installed Codex's own");
        assert!(catalog_for(&json!({"models":[{"slug":"h","visibility":"hide"}]}), "m:1").is_none());
        assert!(catalog_for(&json!({}), "m:1").is_none());
    }
    #[tokio::test]
    async fn the_active_run_is_only_visible_inside_its_scope() {
        assert!(active().is_none());
        let a = Active { base: "http://127.0.0.1:11434".into(), model: "m:1-ctx32k".into() };
        let seen = scope(Some(a.clone()), async { tokio::task::yield_now().await; active() }).await;
        assert_eq!(seen, Some(a));
        assert!(scope(None, async { active() }).await.is_none());
        assert!(active().is_none());
    }
    #[tokio::test]
    async fn a_server_that_is_not_running_gives_a_clear_code() {
        assert_eq!(installed_models_at("http://127.0.0.1:9").await.unwrap_err(), "ollama.notRunning");
        assert_eq!(check_model("http://127.0.0.1:9", "m:1").await.unwrap_err(), "ollama.notRunning");
        assert_eq!(check_model("http://127.0.0.1:9", "bad model").await.unwrap_err(), "ollama.invalidModel");
        assert_eq!(model_tools("http://127.0.0.1:9", "m:1").await.unwrap_err(), "ollama.notRunning");
        assert_eq!(model_tools("http://127.0.0.1:9", "bad model").await.unwrap_err(), "ollama.invalidModel");
    }
}
