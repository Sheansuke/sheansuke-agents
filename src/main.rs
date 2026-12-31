use axum::{
    Json, Router,
    extract::{Path as UrlPath, State},
    http::{HeaderMap, StatusCode},
    middleware::{self, Next},
    response::{
        IntoResponse, Response, Sse,
        sse::{Event, KeepAlive},
    },
    routing::{delete, get, post},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    convert::Infallible,
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
    process::Stdio,
    sync::Arc,
    time::Duration,
};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    process::Command,
    sync::Mutex,
};
use tower_http::services::ServeDir;
use uuid::Uuid;

#[path = "../lib/database/connection.rs"] mod database;
#[path = "../modules/monitor/backend.rs"] mod monitor;
// The desktop crate uses these rules; they are declared here so their tests run with the rest.
#[cfg(test)] #[path = "../modules/app-updates/store.rs"] mod store_updates;
#[path = "../modules/orchestration/core.rs"] mod orchestration;
#[path = "../modules/orchestration/data.rs"] mod agent_clients;
#[path = "../modules/orchestration/flow_store.rs"] mod flow_store;
#[path = "../modules/orchestration/attempt_history.rs"] mod attempt_history;
#[path = "../modules/orchestration/plan_store.rs"] mod plan_store;
#[path = "../modules/orchestration/blocker_store.rs"] mod blocker_store;
#[path = "../modules/orchestration/task_store.rs"] mod task_store;
#[path = "../modules/tasks/delivery_store.rs"] mod delivery_store;
#[path = "../modules/tasks/impact.rs"] mod task_impact;
#[path = "../modules/tasks/acceptance.rs"] mod task_acceptance;
#[path = "../modules/tasks/artifacts.rs"] mod task_artifacts;
#[path = "../modules/tasks/backlog.rs"] mod backlog;
#[path = "../modules/tasks/queue.rs"] mod task_queue;
#[path = "../modules/tasks/impact_ai.rs"] mod task_impact_ai;
#[path = "../modules/tasks/interventions.rs"] mod task_interventions;
#[path = "../modules/orchestration/subtasks.rs"] mod subtasks;
#[path = "../modules/orchestration/coordinator.rs"] mod coordinator;
#[path = "../modules/orchestration/coordinator_policy.rs"] mod coordinator_policy;
#[path = "../modules/orchestration/advice.rs"] mod advice;
#[path = "../modules/orchestration/config_batch.rs"] mod config_batch;
#[path = "../modules/orchestration/migration_manifest.rs"] mod migration_manifest;
#[path = "../modules/orchestration/migration_plan.rs"] mod migration_plan;
#[path = "../modules/orchestration/claude_login.rs"] mod claude_login;
#[path = "../modules/orchestration/codex_home.rs"] mod codex_home;
#[path = "../modules/orchestration/legacy_codex_files.rs"] mod legacy_codex_files;
#[path = "../modules/orchestration/exec_path.rs"] mod exec_path;
#[path = "../modules/orchestration/agy_login.rs"] mod agy_login;
#[path = "../modules/orchestration/agy_home.rs"] mod agy_home;
#[path = "../modules/agents-chat/codex_sessions.rs"] mod codex_sessions;
#[path = "../modules/agents-chat/backend.rs"] mod agents_chat;
#[path = "../modules/agents-chat/steering.rs"] mod chat_steering;
#[path = "../modules/agents-chat/agy_acp.rs"] mod agy_acp;
#[path = "../modules/agents-chat/codex_server.rs"] mod codex_server;
#[path = "../modules/agents-chat/storage.rs"] mod chat_storage;
#[path = "../modules/agents-chat/run_record.rs"] mod run_record;
#[path = "../modules/agents-chat/doc_text.rs"] mod doc_text;
#[path = "../modules/agents-chat/references.rs"] mod chat_refs;
#[path = "../modules/file-explorer/backend.rs"] mod file_explorer;
#[path = "../modules/git/backend.rs"] mod git_review;
#[path = "../modules/agents-chat/deletion.rs"] mod agent_deletion;
#[path = "../modules/agents-chat/department_deletion.rs"] mod department_deletion;
#[path = "../modules/agents-chat/chat_trash.rs"] mod chat_trash;
#[path = "../modules/agents-chat/attachments.rs"] mod chat_attachments;
#[path = "../modules/about/diagnostics.rs"] mod diagnostics;
#[path = "../modules/agent-skills/catalog.rs"] mod skill_catalog;
#[path = "../modules/agent-skills/store.rs"] mod skill_store;
#[path = "../modules/agent-skills/import.rs"] mod skill_import;
#[path = "../modules/guardrails/store.rs"] mod guardrail_store;
#[path = "../modules/agent-commands/store.rs"] mod command_store;
#[path = "../modules/agent-commands/runner.rs"] mod command_runner;
#[path = "../modules/agent-files/access.rs"] mod file_access;
#[path = "../modules/agent-files/gate.rs"] mod file_gate;
#[path = "../modules/agent-files/undo.rs"] mod file_undo;
#[path = "../modules/app-mcps/store.rs"] mod app_mcp_store;
#[path = "../modules/app-mcps/proxy.rs"] mod app_mcp;
#[path = "../modules/inbound-mcp/store.rs"] mod inbound_store;
#[path = "../modules/inbound-mcp/followup.rs"] mod inbound_followup;
#[path = "../modules/inbound-mcp/backlog.rs"] mod inbound_backlog;
#[path = "../modules/inbound-mcp/config.rs"] mod inbound_config;
#[path = "../modules/inbound-mcp/office.rs"] mod inbound_office;
#[path = "../modules/inbound-mcp/setup.rs"] mod inbound_setup;
#[path = "../modules/inbound-mcp/events.rs"] mod inbound_events;
#[path = "../modules/inbound-mcp/migration.rs"] mod inbound_migration;
#[path = "../modules/inbound-mcp/migration_staging.rs"] mod inbound_migration_staging;
#[path = "../modules/inbound-mcp/server.rs"] mod inbound_mcp;
#[path = "../modules/terminal/backend.rs"] mod terminal;
#[path = "../modules/terminal/web.rs"] mod terminal_web;
#[path = "../modules/agent-output/log.rs"] mod agent_output;
#[path = "../modules/agent-output/activity.rs"] mod agent_activity;
#[path = "../modules/ollama/backend.rs"] mod ollama;
#[path = "../modules/dashboard/activity.rs"] mod dashboard_activity;
#[path = "../modules/dashboard/outcomes.rs"] mod dashboard_outcomes;
// Used by the desktop shell only (src-tauri); the web server never hides anything.
#[allow(dead_code)]
#[path = "../modules/background/state.rs"] pub mod background;
use monitor::*;
use orchestration::*;
use agent_clients::*;
use agents_chat::*;

const HOST: &str = "127.0.0.1:4380";
/// Scripts and parallel local instances may select another loopback port without widening the bind address.
fn web_host() -> String {
    std::env::var("SHEANSUKE_WEB_PORT")
        .ok()
        .and_then(|value| value.parse::<u16>().ok())
        .filter(|port| *port != 0)
        .map(|port| format!("127.0.0.1:{port}"))
        .unwrap_or_else(|| HOST.to_owned())
}
const LIMIT: usize = 256 * 1024;
type Failure = (StatusCode, String);
type Api<T> = Result<T, Failure>;
type Shared = Arc<App>;

struct App {
    root: PathBuf,
    runs: Mutex<HashMap<String, Run>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Run {
    id: String,
    mode: Mode,
    #[serde(default)]
    language: Language,
    #[serde(default = "default_agents")]
    agents: Vec<String>,
    #[serde(default)]
    models: HashMap<String, String>,
    /// Department agent (id) that took each provider step; empty for runs started before agents had instructions.
    #[serde(default)]
    agent_ids: HashMap<String, String>,
    phase: Phase,
    revision: u32,
    analysis: Option<String>,
    proposal: Option<String>,
    detail: String,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Mode {
    Simulated,
    Live,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Language { En, #[default] Es }

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Phase {
    Codex,
    Claude,
    Approval,
    Saved,
    Failed,
    Interrupted,
}

fn default_agents() -> Vec<String> { vec!["codex".into(), "claude".into()] }
fn failure(code: StatusCode, message: impl Into<String>) -> Failure {
    (code, message.into())
}
fn disk() -> Failure {
    failure(
        StatusCode::INTERNAL_SERVER_ERROR,
        "No pude guardar en la carpeta del prototipo. Revisa permisos y espacio.",
    )
}

fn is_link(meta: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        meta.file_attributes() & 0x400 != 0
    }
    #[cfg(not(windows))]
    {
        meta.file_type().is_symlink()
    }
}
fn checked_dir(p: &Path) -> io::Result<()> {
    let meta = fs::symlink_metadata(p)?;
    if meta.is_dir() && !is_link(&meta) {
        Ok(())
    } else {
        Err(io::Error::other(
            "Directory cannot be a symlink or junction",
        ))
    }
}
fn ensure_dir(p: &Path) -> io::Result<()> {
    match fs::create_dir(p) {
        Ok(_) => checked_dir(p),
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => checked_dir(p),
        Err(e) => Err(e),
    }
}
fn read_small(p: &Path, max: usize) -> io::Result<String> {
    let meta = fs::symlink_metadata(p)?;
    if !meta.is_file() || is_link(&meta) || meta.len() > max as u64 {
        return Err(io::Error::other("Expected a small regular file"));
    }
    let mut s = String::new();
    std::io::Read::read_to_string(
        &mut std::io::Read::take(fs::File::open(p)?, max as u64 + 1),
        &mut s,
    )?;
    if s.len() > max {
        return Err(io::Error::other("File too large"));
    }
    Ok(s)
}
fn new_file(p: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut f = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(p)?;
    f.write_all(bytes)?;
    f.sync_all()
}
/// The secret of this run of the local web server: random at every start (or `SHEANSUKE_WEB_TOKEN`, at least 16 characters,
/// for scripts). The link the program prints and opens carries it (`/?token=…`); the page keeps it for its tab and sends it
/// in `X-Sheansuke-UI` with every request, so another program on the computer that does not have the link cannot use the API.
static WEB_TOKEN: std::sync::LazyLock<String> = std::sync::LazyLock::new(|| {
    match std::env::var("SHEANSUKE_WEB_TOKEN") {
        Ok(fixed) if fixed.len() >= 16 && fixed.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') => fixed,
        _ => format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple()),
    }
});
fn same_secret(a: &str, b: &str) -> bool { a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0 }
/// Whether a request to /api/… carries the run's token: in the `X-Sheansuke-UI` header, or (event streams cannot set headers)
/// in `?token=` for /api/runs/…/events. The terminal WebSocket (also unable to set headers) has its own token, which only a
/// request with the header can obtain.
fn api_allowed(path: &str, query: Option<&str>, headers: &HeaderMap, token: &str) -> bool {
    if path.starts_with("/api/terminals/") && path.ends_with("/socket") { return true; }
    if path.starts_with("/api/runs/") && path.ends_with("/events") {
        return query.into_iter().flat_map(|q| q.split('&')).filter_map(|pair| pair.strip_prefix("token=")).any(|value| same_secret(value, token));
    }
    headers.get("x-sheansuke-ui").and_then(|x| x.to_str().ok()).is_some_and(|value| same_secret(value, token))
}
async fn loopback(req: axum::extract::Request, next: Next) -> Response {
    let host = web_host();
    let origin = format!("http://{host}");
    let h = req.headers();
    if h.get("host").and_then(|x| x.to_str().ok()) != Some(host.as_str())
        || h.get("origin")
            .is_some_and(|x| x.to_str().ok() != Some(origin.as_str()))
        || h.get("sec-fetch-site")
            .is_some_and(|x| matches!(x.to_str(), Ok("cross-site" | "same-site")))
    {
        return (StatusCode::FORBIDDEN, "Solo se permite la interfaz local.").into_response();
    }
    let path = req.uri().path();
    if path.starts_with("/api/") && !api_allowed(path, req.uri().query(), h, &WEB_TOKEN) {
        return (StatusCode::UNAUTHORIZED, "web.token").into_response();
    }
    next.run(req).await
}
/// The web build is served by Axum, so Tauri's webview CSP does not protect this origin.
/// Keep the browser surface and sensitive API responses hardened independently.
async fn web_security_headers(req: axum::extract::Request, next: Next) -> Response {
    let is_api = req.uri().path().starts_with("/api/");
    let mut response = next.run(req).await;
    let headers = response.headers_mut();
    let host = web_host();
    let csp = format!("default-src 'self'; script-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' blob: data:; font-src 'self' data:; media-src 'self' blob: data:; connect-src 'self' ws://{host} https://reports.sheansukeagents.app; object-src 'none'; base-uri 'self'; frame-ancestors 'none'; form-action 'self'");
    headers.insert("content-security-policy", csp.parse().expect("loopback host produces a valid CSP header"));
    headers.insert("x-content-type-options", "nosniff".parse().unwrap());
    headers.insert("referrer-policy", "no-referrer".parse().unwrap());
    headers.insert("x-frame-options", "DENY".parse().unwrap());
    headers.insert("cross-origin-resource-policy", "same-origin".parse().unwrap());
    if is_api { headers.insert("cache-control", "no-store".parse().unwrap()); }
    response
}
/// Opens the link in the user's browser when the web server starts (best effort: the link is also printed).
fn open_in_browser(url: &str) {
    if std::env::var_os("SHEANSUKE_NO_BROWSER").is_some() { return; }
    open_url(url);
}
/// Opens an address in the system's default browser. Only called with addresses the engine itself holds.
fn open_url(url: &str) {
    #[cfg(windows)]
    let result = { use std::os::windows::process::CommandExt; std::process::Command::new("rundll32").args(["url.dll,FileProtocolHandler", url]).creation_flags(0x0800_0000).spawn() };
    #[cfg(target_os = "macos")]
    let result = std::process::Command::new("open").arg(url).spawn();
    #[cfg(all(not(windows), not(target_os = "macos")))]
    let result = std::process::Command::new("xdg-open").arg(url).spawn();
    let _ = result;
}
fn ui_write(headers: &HeaderMap) -> Api<()> {
    if headers.get("x-sheansuke-ui").and_then(|x| x.to_str().ok()).is_some_and(|value| same_secret(value, &WEB_TOKEN)) {
        Ok(())
    } else {
        Err(failure(
            StatusCode::FORBIDDEN,
            "Petición fuera de la interfaz local.",
        ))
    }
}
async fn list_providers_api() -> Api<Json<Vec<chat_storage::ProviderSettings>>> { chat_storage::list_providers().map(Json).map_err(|_|disk()) }
async fn update_provider_api(headers:HeaderMap, Json(body):Json<chat_storage::ProviderSettings>) -> Api<StatusCode> {
    ui_write(&headers)?;
    chat_storage::update_provider(body).map_err(|e|{let text=e.to_string();failure(StatusCode::BAD_REQUEST,if text.starts_with("provider.") {text} else {"Invalid provider settings".into()})})?;
    Ok(StatusCode::NO_CONTENT)
}
fn require_provider(id:&str) -> Api<()> {
    if chat_storage::provider_enabled(id).map_err(|_|disk())? { Ok(()) } else { Err(failure(StatusCode::FORBIDDEN,"Proveedor deshabilitado en Configuración.")) }
}
async fn models_api(UrlPath(agent): UrlPath<String>) -> Api<Json<Vec<ModelChoice>>> {
    require_provider(&agent)?;
    list_models(&agent).await.map(Json).map_err(|m| failure(StatusCode::BAD_GATEWAY, m))
}
/// Local Ollama models for the agent form and the model pickers: the installed models, or why there are none (`ollama.notRunning`).
/// Always answers 200 so the UI can show the state in words instead of a failed request.
async fn ollama_models_api() -> Json<Value> { Json(ollama_models_json().await) }
async fn ollama_models_json() -> Value {
    let (enabled, platform) = chat_storage::ollama_settings().unwrap_or((false, "claude".to_owned()));
    match ollama::installed_models().await {
        Ok(models) => json!({"models": models, "error": null, "platforms": ollama::PLATFORMS, "enabled": enabled, "platform": platform}),
        Err(code) => json!({"models": [], "error": code, "platforms": ollama::PLATFORMS, "enabled": enabled, "platform": platform}),
    }
}
#[derive(Deserialize)]
struct OllamaToolsQuery { model:String }
/// Whether one installed model can call tools (the file gate needs it); `tools` is null when Ollama cannot say (`error` is the code).
async fn ollama_tools_api(axum::extract::Query(q):axum::extract::Query<OllamaToolsQuery>) -> Json<Value> { Json(ollama_tools_json(&q.model).await) }
async fn ollama_tools_json(model:&str) -> Value {
    match ollama::model_tools(&ollama::base_url(), model).await {
        Ok(tools) => json!({"tools": tools, "error": null}),
        Err(code) => json!({"tools": null, "error": code}),
    }
}
#[derive(Deserialize)]
struct OllamaSettingsBody { enabled:bool, platform:String }
async fn ollama_settings_api(headers:HeaderMap, Json(body):Json<OllamaSettingsBody>) -> Api<StatusCode> {
    ui_write(&headers)?;
    chat_storage::set_ollama_settings(body.enabled,&body.platform).map(|_|StatusCode::NO_CONTENT).map_err(|_|failure(StatusCode::BAD_REQUEST,"No se pudo guardar la configuración de Ollama."))
}
async fn usage_api(UrlPath(agent): UrlPath<String>, headers: HeaderMap) -> Api<Json<Vec<UsageWindow>>> {
    ui_write(&headers)?;
    require_provider(&agent)?;
    provider_usage(&agent).await.map(Json).map_err(|m| failure(StatusCode::BAD_GATEWAY, m))
}
#[derive(Deserialize)]
#[serde(rename_all="camelCase")]
struct NewDepartmentAgent { name:String, provider:String, #[serde(default)] department_id:Option<String>, #[serde(default)] runtime:Option<String>, #[serde(default)] model:Option<String> }
#[derive(Deserialize)]
#[serde(rename_all="camelCase")]
struct AgentDestination { department_id:Option<String>, #[serde(default)] name:Option<String> }
#[derive(Deserialize)]
struct NewDepartment { name:String }
#[derive(Deserialize)]
#[serde(rename_all="camelCase")]
struct ActiveDepartment { department_id:String }
async fn update_agent_api(UrlPath(id):UrlPath<String>, headers:HeaderMap, Json(body):Json<chat_storage::AgentUpdate>) -> Api<Json<chat_storage::DepartmentAgent>> {
    ui_write(&headers)?;
    chat_storage::update_agent(&id,body).map(Json).map_err(|_| failure(StatusCode::BAD_REQUEST,"No se pudo actualizar el agente."))
}
#[derive(Deserialize)]
struct AgentInstructions { instructions:String }
/// Instruction errors carry a stable `instructions.*` code the UI translates.
fn instructions_failure(e:io::Error) -> Failure {
    let message = e.to_string();
    if message.starts_with("instructions.") { failure(StatusCode::BAD_REQUEST, message) }
    else if message=="Agent not found" { failure(StatusCode::NOT_FOUND, "instructions.agentNotFound") }
    else { disk() }
}
async fn agent_instructions_api(UrlPath(id):UrlPath<String>, headers:HeaderMap, Json(body):Json<AgentInstructions>) -> Api<Json<chat_storage::DepartmentAgent>> {
    ui_write(&headers)?;
    chat_storage::set_agent_instructions(&id,&body.instructions).map(Json).map_err(instructions_failure)
}
/// Guardrail errors carry a stable `guardrail.*` code the UI translates; anything else is a disk problem.
fn guardrail_failure(e:io::Error) -> Failure {
    let message = e.to_string();
    if message=="guardrail.ownerNotFound" { failure(StatusCode::NOT_FOUND, message) }
    else if message.starts_with("guardrail.") { failure(StatusCode::BAD_REQUEST, message) }
    else { disk() }
}
type GuardrailsReply = Api<Json<guardrail_store::Guardrails>>;
async fn agent_guardrails_api(UrlPath(id):UrlPath<String>) -> GuardrailsReply { guardrail_store::view(guardrail_store::Scope::Agent(&id)).map(Json).map_err(guardrail_failure) }
async fn set_agent_guardrails_api(UrlPath(id):UrlPath<String>, headers:HeaderMap, Json(body):Json<guardrail_store::RulesInput>) -> GuardrailsReply {
    ui_write(&headers)?; guardrail_store::save(guardrail_store::Scope::Agent(&id),&body.rules).map(Json).map_err(guardrail_failure)
}
async fn department_guardrails_api(UrlPath(id):UrlPath<String>) -> GuardrailsReply { guardrail_store::view(guardrail_store::Scope::Department(&id)).map(Json).map_err(guardrail_failure) }
async fn set_department_guardrails_api(UrlPath(id):UrlPath<String>, headers:HeaderMap, Json(body):Json<guardrail_store::RulesInput>) -> GuardrailsReply {
    ui_write(&headers)?; guardrail_store::save(guardrail_store::Scope::Department(&id),&body.rules).map(Json).map_err(guardrail_failure)
}
/// Skill errors carry a stable `skill.*` code the UI translates; anything else is a disk problem.
fn skill_failure(e:io::Error) -> Failure {
    let message = e.to_string();
    match message.as_str() {
        "skill.agentNotFound" | "skill.departmentNotFound" | "skill.notFound" | "skill.targetNotFound" => failure(StatusCode::NOT_FOUND, message),
        m if m.starts_with("skill.") => failure(StatusCode::BAD_REQUEST, message),
        _ => { eprintln!("[sheansuke] Error de skills: {e}"); failure(StatusCode::INTERNAL_SERVER_ERROR, "skill.disk") }
    }
}
type SkillsReply = Api<Json<skill_store::AgentSkills>>;
async fn agent_skills_api(UrlPath(id):UrlPath<String>) -> SkillsReply { skill_store::agent_skills(&id).map(Json).map_err(skill_failure) }
async fn create_skill_api(UrlPath(id):UrlPath<String>, headers:HeaderMap, Json(body):Json<skill_store::SkillInput>) -> SkillsReply {
    ui_write(&headers)?; skill_store::create_skill(&id,&body).map(Json).map_err(skill_failure)
}
async fn update_skill_api(UrlPath((id,name)):UrlPath<(String,String)>, headers:HeaderMap, Json(body):Json<skill_store::SkillInput>) -> SkillsReply {
    ui_write(&headers)?; skill_store::update_skill(&id,&name,&body).map(Json).map_err(skill_failure)
}
async fn delete_skill_api(UrlPath((id,name)):UrlPath<(String,String)>, headers:HeaderMap) -> SkillsReply {
    ui_write(&headers)?; skill_store::delete_skill(&id,&name).map(Json).map_err(skill_failure)
}
async fn skills_budget_api() -> Api<Json<skill_store::SkillsBudgetSetting>> { tokio::task::spawn_blocking(|| skill_store::skills_budget_setting()).await.map(Json).map_err(|_| disk()) }
/// {"budget": 24000} or {"budget": null} (no limit). A body without the key is refused: leaving it out must never mean "no limit".
async fn set_skills_budget_api(headers:HeaderMap, Json(body):Json<serde_json::Value>) -> Api<Json<skill_store::SkillsBudgetSetting>> {
    ui_write(&headers)?;
    let budget = match body.get("budget") { Some(serde_json::Value::Null) => None, Some(value) => Some(value.as_u64().and_then(|n| usize::try_from(n).ok()).ok_or_else(|| failure(StatusCode::BAD_REQUEST, "skill.budgetInvalid"))?), None => return Err(failure(StatusCode::BAD_REQUEST, "skill.budgetInvalid")) };
    skill_store::set_skills_budget(budget).map(Json).map_err(skill_failure)
}
#[derive(Deserialize)]
struct SkillSwitch { origin:String, name:String, enabled:bool }
async fn skill_switch_api(UrlPath(id):UrlPath<String>, headers:HeaderMap, Json(body):Json<SkillSwitch>) -> SkillsReply {
    ui_write(&headers)?; skill_store::set_skill_enabled(&id,&body.origin,&body.name,body.enabled).map(Json).map_err(skill_failure)
}
#[derive(Deserialize)]
#[serde(rename_all="camelCase")]
struct SkillCopy { target_agent_id:String }
async fn copy_skill_api(UrlPath((id,name)):UrlPath<(String,String)>, headers:HeaderMap, Json(body):Json<SkillCopy>) -> SkillsReply {
    ui_write(&headers)?; skill_store::copy_skill(&id,&name,&body.target_agent_id).map(Json).map_err(skill_failure)
}
/// Step 1 of a .zip import: the body is the zip itself. Nothing is added to the agent yet.
async fn preview_skill_import_api(UrlPath(id):UrlPath<String>, headers:HeaderMap, body:axum::body::Bytes) -> Api<Json<skill_import::ImportPreview>> {
    ui_write(&headers)?;
    let result = tokio::task::spawn_blocking(move || skill_import::preview(skill_store::Owner::Agent(&id),&body)).await.map_err(|_| disk())?;
    result.map(Json).map_err(skill_failure)
}
#[derive(Deserialize)]
struct SkillImportChoices { choices:Vec<skill_import::ImportChoice> }
/// Step 2: adds the skills the user chose (import, rename, replace or skip each one).
async fn commit_skill_import_api(UrlPath((id,token)):UrlPath<(String,String)>, headers:HeaderMap, Json(body):Json<SkillImportChoices>) -> Api<Json<skill_import::ImportResult>> {
    ui_write(&headers)?; skill_import::commit(skill_store::Owner::Agent(&id),&token,&body.choices).map(Json).map_err(skill_failure)
}
async fn cancel_skill_import_api(UrlPath((_id,token)):UrlPath<(String,String)>, headers:HeaderMap) -> Api<Json<Value>> {
    ui_write(&headers)?; skill_import::cancel(&token).map(|_| Json(json!({"cancelled":true}))).map_err(skill_failure)
}
/// "Promote to department skill": copies the agent's skill into its department's folder.
async fn promote_skill_api(UrlPath((id,name)):UrlPath<(String,String)>, headers:HeaderMap) -> SkillsReply {
    ui_write(&headers)?; skill_store::promote_skill(&id,&name).map(Json).map_err(skill_failure)
}
// Department skills (.agents\skills of the department folder): same operations as an agent's own skills.
fn department_owner(id:&str) -> skill_store::Owner<'_> { skill_store::Owner::Department(id) }
async fn department_skills_api(UrlPath(id):UrlPath<String>) -> SkillsReply { skill_store::department_skills(&id).map(Json).map_err(skill_failure) }
async fn create_department_skill_api(UrlPath(id):UrlPath<String>, headers:HeaderMap, Json(body):Json<skill_store::SkillInput>) -> SkillsReply {
    ui_write(&headers)?; skill_store::create_skill_of(department_owner(&id),&body).map(Json).map_err(skill_failure)
}
async fn update_department_skill_api(UrlPath((id,name)):UrlPath<(String,String)>, headers:HeaderMap, Json(body):Json<skill_store::SkillInput>) -> SkillsReply {
    ui_write(&headers)?; skill_store::update_skill_of(department_owner(&id),&name,&body).map(Json).map_err(skill_failure)
}
async fn delete_department_skill_api(UrlPath((id,name)):UrlPath<(String,String)>, headers:HeaderMap) -> SkillsReply {
    ui_write(&headers)?; skill_store::delete_skill_of(department_owner(&id),&name).map(Json).map_err(skill_failure)
}
async fn copy_department_skill_api(UrlPath((id,name)):UrlPath<(String,String)>, headers:HeaderMap, Json(body):Json<SkillCopy>) -> SkillsReply {
    ui_write(&headers)?; skill_store::copy_department_skill(&id,&name,&body.target_agent_id).map(Json).map_err(skill_failure)
}
async fn preview_department_skill_import_api(UrlPath(id):UrlPath<String>, headers:HeaderMap, body:axum::body::Bytes) -> Api<Json<skill_import::ImportPreview>> {
    ui_write(&headers)?;
    let result = tokio::task::spawn_blocking(move || skill_import::preview(skill_store::Owner::Department(&id),&body)).await.map_err(|_| disk())?;
    result.map(Json).map_err(skill_failure)
}
async fn commit_department_skill_import_api(UrlPath((id,token)):UrlPath<(String,String)>, headers:HeaderMap, Json(body):Json<SkillImportChoices>) -> Api<Json<skill_import::ImportResult>> {
    ui_write(&headers)?; skill_import::commit(department_owner(&id),&token,&body.choices).map(Json).map_err(skill_failure)
}
async fn open_agent_folder_api(UrlPath(id):UrlPath<String>, headers:HeaderMap) -> Api<Json<Value>> {
    ui_write(&headers)?;
    chat_storage::open_agent_folder(&id).map(|_|Json(json!({"opened":true}))).map_err(|_| failure(StatusCode::BAD_REQUEST,"No se pudo abrir la carpeta del agente."))
}
async fn list_agents_api() -> Api<Json<Vec<chat_storage::DepartmentAgent>>> { chat_storage::list_agents().map(Json).map_err(|_| disk()) }
async fn add_agent_api(headers:HeaderMap, Json(body):Json<NewDepartmentAgent>) -> Api<Json<chat_storage::DepartmentAgent>> {
    ui_write(&headers)?;
    chat_storage::add_agent_runtime(&body.name,&body.provider,body.runtime.as_deref(),body.model.as_deref(),body.department_id.as_deref()).map(Json).map_err(|_| failure(StatusCode::BAD_REQUEST,"No se pudo agregar el agente."))
}
async fn move_agent_api(UrlPath(id):UrlPath<String>, headers:HeaderMap, Json(body):Json<AgentDestination>) -> Api<Json<chat_storage::DepartmentAgent>> {
    ui_write(&headers)?;
    if flow_store::agent_in_unfinished_flow(&id).unwrap_or(false) { return Err(failure(StatusCode::CONFLICT, "flow.locked")); }
    chat_storage::move_agent(&id,body.department_id.as_deref()).map(Json).map_err(|_| failure(StatusCode::BAD_REQUEST,"No se pudo mover el agente."))
}
async fn duplicate_agent_api(UrlPath(id):UrlPath<String>, headers:HeaderMap, Json(body):Json<AgentDestination>) -> Api<Json<chat_storage::DepartmentAgent>> {
    ui_write(&headers)?;
    chat_storage::duplicate_agent(&id,body.department_id.as_deref(),body.name.as_deref()).map(Json).map_err(|_| failure(StatusCode::BAD_REQUEST,"No se pudo duplicar el agente."))
}
// Permanent deletion of agents (phase E): preview for the confirmation, delete, and the trash of deleted agents.
fn deletion_failure(e:io::Error) -> Failure {
    let message = e.to_string();
    let status = match message.as_str() {
        "departmentDelete.busy" | "departmentDelete.lastDepartment" | "departmentDelete.lobbyConflict" => StatusCode::CONFLICT,
        "departmentDelete.notFound" => StatusCode::NOT_FOUND,
        "agentDelete.chatting" | "agentDelete.inFlow" | "agentDelete.approvals" | "agentDelete.alreadyExists" | "agentDelete.nameTaken" => StatusCode::CONFLICT,
        "agentDelete.notFound" | "agentDelete.trashNotFound" => StatusCode::NOT_FOUND,
        m if m.starts_with("agentDelete.") => StatusCode::INTERNAL_SERVER_ERROR,
        _ => return disk(),
    };
    failure(status, message)
}
/// Same operations for the desktop command agent_deletion(action, id) (unused by the web server).
#[allow(dead_code)]
fn deletion_action(action:&str, id:&str) -> Result<Value, String> {
    let value = match action {
        "preview" => serde_json::to_value(agent_deletion::preview(id).map_err(|e| e.to_string())?),
        "delete" => serde_json::to_value(agent_deletion::delete(id).map_err(|e| e.to_string())?),
        "list" => serde_json::to_value(agent_deletion::list().map_err(|e| e.to_string())?),
        "restore" => serde_json::to_value(agent_deletion::restore(id).map_err(|e| e.to_string())?),
        "openTrash" => { agent_deletion::open_trash().map_err(|e| e.to_string())?; Ok(json!({"opened":true})) }
        _ => return Err("agentDelete.invalidAction".into()),
    };
    value.map_err(|e| e.to_string())
}
async fn delete_preview_api(UrlPath(id):UrlPath<String>) -> Api<Json<agent_deletion::DeletePreview>> {
    tokio::task::spawn_blocking(move || agent_deletion::preview(&id)).await.map_err(|_| disk())?.map(Json).map_err(deletion_failure)
}
async fn delete_agent_api(UrlPath(id):UrlPath<String>, headers:HeaderMap) -> Api<Json<agent_deletion::Deleted>> {
    ui_write(&headers)?;
    tokio::task::spawn_blocking(move || agent_deletion::delete(&id)).await.map_err(|_| disk())?.map(Json).map_err(deletion_failure)
}
async fn deleted_agents_api() -> Api<Json<agent_deletion::DeletedAgents>> {
    tokio::task::spawn_blocking(agent_deletion::list).await.map_err(|_| disk())?.map(Json).map_err(deletion_failure)
}
async fn restore_deleted_agent_api(UrlPath(trash):UrlPath<String>, headers:HeaderMap) -> Api<Json<chat_storage::DepartmentAgent>> {
    ui_write(&headers)?;
    tokio::task::spawn_blocking(move || agent_deletion::restore(&trash)).await.map_err(|_| disk())?.map(Json).map_err(deletion_failure)
}
async fn open_deleted_agents_api(headers:HeaderMap) -> Api<Json<Value>> {
    ui_write(&headers)?;
    agent_deletion::open_trash().map(|_| Json(json!({"opened":true}))).map_err(|_| failure(StatusCode::BAD_REQUEST, "No se pudo abrir la papelera de agentes."))
}
async fn list_departments_api() -> Api<Json<Vec<chat_storage::Department>>> { chat_storage::list_departments().map(Json).map_err(|_| disk()) }
async fn create_department_api(headers:HeaderMap, Json(body):Json<NewDepartment>) -> Api<Json<chat_storage::Department>> {
    ui_write(&headers)?;
    chat_storage::create_department(&body.name).map(Json).map_err(|_| failure(StatusCode::BAD_REQUEST,"No se pudo crear el departamento."))
}
async fn department_deletion_api(UrlPath(id):UrlPath<String>, headers:HeaderMap, Json(body):Json<DepartmentDeleteRequest>) -> Api<Json<Value>> {
    ui_write(&headers)?;
    tokio::task::spawn_blocking(move || department_deletion::delete(&id,&body.mode)).await.map_err(|_|disk())?
        .map(|fallback|Json(json!({"fallback":fallback}))).map_err(deletion_failure)
}
#[derive(Deserialize)]
struct DepartmentDeleteRequest { mode:String }
async fn department_delete_preview_api(UrlPath(id):UrlPath<String>) -> Api<Json<department_deletion::Preview>> {
    tokio::task::spawn_blocking(move || department_deletion::preview(&id)).await.map_err(|_|disk())?.map(Json).map_err(deletion_failure)
}
async fn rename_department_api(UrlPath(id):UrlPath<String>, headers:HeaderMap, Json(body):Json<NewDepartment>) -> Api<Json<chat_storage::Department>> {
    ui_write(&headers)?;
    chat_storage::rename_department(&id,&body.name).map(Json).map_err(|_| failure(StatusCode::BAD_REQUEST,"No se pudo renombrar el departamento."))
}
async fn open_department_folder_api(UrlPath(id):UrlPath<String>, headers:HeaderMap) -> Api<Json<Value>> {
    ui_write(&headers)?;
    chat_storage::open_department_folder(&id).map(|_|Json(json!({"opened":true}))).map_err(|_| failure(StatusCode::BAD_REQUEST,"No se pudo abrir la carpeta del departamento."))
}
#[derive(Deserialize)]
#[serde(rename_all="camelCase")]
struct NewDepartmentFolder { path:String, #[serde(default)] confirm_broad:bool }
/// Folder errors carry a stable `folder.*` code the UI translates; anything else stays generic.
fn folder_failure(e:io::Error) -> Failure {
    let message = e.to_string();
    if message.starts_with("folder.") { failure(StatusCode::BAD_REQUEST, message) }
    else if message=="Department not found" { failure(StatusCode::NOT_FOUND, "folder.departmentNotFound") }
    else { disk() }
}
async fn list_department_folders_api(UrlPath(id):UrlPath<String>) -> Api<Json<Vec<chat_storage::DepartmentFolder>>> {
    chat_storage::list_department_folders(&id).map(Json).map_err(folder_failure)
}
async fn add_department_folder_api(UrlPath(id):UrlPath<String>, headers:HeaderMap, Json(body):Json<NewDepartmentFolder>) -> Api<Json<chat_storage::AddedFolder>> {
    ui_write(&headers)?;
    chat_storage::add_department_folder(&id,&body.path,body.confirm_broad).map(Json).map_err(folder_failure)
}
async fn remove_department_folder_api(UrlPath((id,folder)):UrlPath<(String,String)>, headers:HeaderMap) -> Api<Json<Value>> {
    ui_write(&headers)?;
    tokio::task::spawn_blocking(move||remove_folder_checked(&id,&folder)).await.map_err(|_|disk())?.map(|_|Json(json!({"removed":true}))).map_err(folder_failure)
}
#[cfg(windows)]
struct PickerOwner(std::num::NonZeroIsize);

#[cfg(windows)]
impl raw_window_handle::HasWindowHandle for PickerOwner {
    fn window_handle(&self) -> Result<raw_window_handle::WindowHandle<'_>, raw_window_handle::HandleError> {
        use raw_window_handle::{RawWindowHandle, Win32WindowHandle, WindowHandle};
        let handle = RawWindowHandle::Win32(Win32WindowHandle::new(self.0));
        // SAFETY: this is the foreground HWND obtained immediately before set_parent.
        // rfd copies the opaque integer for IFileDialog::Show and never dereferences it.
        Ok(unsafe { WindowHandle::borrow_raw(handle) })
    }
}

#[cfg(windows)]
impl raw_window_handle::HasDisplayHandle for PickerOwner {
    fn display_handle(&self) -> Result<raw_window_handle::DisplayHandle<'_>, raw_window_handle::HandleError> {
        Ok(raw_window_handle::DisplayHandle::windows())
    }
}

#[derive(Deserialize)]
struct FolderPicker { #[serde(default)] title:String }
/// Only one native folder picker at a time.
static PICKING_FOLDER: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// Local web mode: the engine runs on the user's own machine, so it opens the system folder picker itself
/// (the desktop app uses tauri-plugin-dialog instead). Answers {"path": null} when the user cancels.
async fn pick_folder_api(headers:HeaderMap, Json(body):Json<FolderPicker>) -> Api<Json<Value>> {
    ui_write(&headers)?;
    #[cfg(windows)]
    {
        use std::sync::atomic::Ordering;
        if PICKING_FOLDER.swap(true, Ordering::SeqCst) { return Err(failure(StatusCode::CONFLICT, "folder.pickerBusy")); }
        let title: String = body.title.chars().filter(|c| !c.is_control()).take(120).collect();
        let picked = tokio::task::spawn_blocking(move || {
            let mut dialog = rfd::FileDialog::new();
            if let Some(hwnd) = std::num::NonZeroIsize::new(chat_storage::foreground_owner() as isize) {
                dialog = dialog.set_parent(&PickerOwner(hwnd));
            }
            let dialog = if title.is_empty() { dialog } else { dialog.set_title(title) };
            dialog.pick_folder()
        }).await;
        PICKING_FOLDER.store(false, Ordering::SeqCst);
        match picked {
            Ok(path) => Ok(Json(json!({"path": path.map(|p| p.to_string_lossy().into_owned())}))),
            Err(_) => Err(failure(StatusCode::INTERNAL_SERVER_ERROR, "folder.pickerFailed")),
        }
    }
    #[cfg(not(windows))]
    {
        let _ = (&body.title, &PICKING_FOLDER);
        Err(failure(StatusCode::NOT_IMPLEMENTED, "folder.pickerUnavailable"))
    }
}
async fn active_department_api() -> Api<Json<Value>> { chat_storage::active_department().map(|id|Json(json!({"departmentId":id}))).map_err(|_| disk()) }
async fn set_active_department_api(headers:HeaderMap, Json(body):Json<ActiveDepartment>) -> Api<Json<Value>> {
    ui_write(&headers)?;
    chat_storage::set_active_department(&body.department_id).map(|id|Json(json!({"departmentId":id}))).map_err(|_| failure(StatusCode::BAD_REQUEST,"No se pudo cambiar de departamento."))
}
#[derive(Deserialize)]
struct NewConversation { kind:String, agent:Option<String>, title:String }
async fn list_conversations_api() -> Api<Json<Vec<chat_storage::Conversation>>> { chat_storage::list_conversations().map(Json).map_err(|_| disk()) }
async fn create_conversation_api(headers:HeaderMap, Json(body):Json<NewConversation>) -> Api<Json<chat_storage::Conversation>> {
    ui_write(&headers)?;
    chat_storage::create_conversation(&body.kind,body.agent.as_deref(),&body.title).map(Json).map_err(|_|failure(StatusCode::BAD_REQUEST,"Invalid conversation"))
}
#[derive(Deserialize)]
struct ConversationTitle { title:String }
async fn rename_conversation_api(UrlPath(id):UrlPath<String>, headers:HeaderMap, Json(body):Json<ConversationTitle>) -> Api<Json<chat_storage::Conversation>> {
    ui_write(&headers)?;
    chat_storage::rename_conversation(&id,&body.title).map(Json).map_err(|e|{let code=e.to_string();failure(if code=="conversation.notFound"{StatusCode::NOT_FOUND}else{StatusCode::BAD_REQUEST},if code.starts_with("conversation."){code}else{"conversation.renameFailed".into()})})
}
// Chat trash: deleting a chat moves it to the trash (chat_trash.rs); errors carry a "chatDelete.*" code.
fn chat_trash_failure(e:io::Error) -> Failure {
    let message = e.to_string();
    let status = match message.as_str() {
        "chatDelete.turn" | "chatDelete.planning" | "chatDelete.flow" | "chatDelete.approvals" | "chatDelete.agentGone" => StatusCode::CONFLICT,
        "chatDelete.notFound" => StatusCode::NOT_FOUND,
        _ => return disk(),
    };
    failure(status, message)
}
/// Same operations for the desktop command chat_trash(action, id) (unused by the web server).
#[allow(dead_code)]
fn chat_trash_action(action:&str, id:&str) -> Result<Value, String> {
    let value = match action {
        "delete" => serde_json::to_value(chat_trash::delete(id).map_err(|e| e.to_string())?),
        "list" => serde_json::to_value(chat_trash::list().map_err(|e| e.to_string())?),
        "restore" => serde_json::to_value(chat_trash::restore(id).map_err(|e| e.to_string())?),
        _ => return Err("chatDelete.invalidAction".into()),
    };
    value.map_err(|e| e.to_string())
}
async fn delete_conversation_api(UrlPath(id):UrlPath<String>, headers:HeaderMap) -> Api<Json<chat_trash::Deleted>> {
    ui_write(&headers)?;
    tokio::task::spawn_blocking(move || chat_trash::delete(&id)).await.map_err(|_| disk())?.map(Json).map_err(chat_trash_failure)
}
async fn deleted_chats_api() -> Api<Json<chat_trash::DeletedChats>> {
    tokio::task::spawn_blocking(chat_trash::list).await.map_err(|_| disk())?.map(Json).map_err(chat_trash_failure)
}
async fn restore_deleted_chat_api(UrlPath(id):UrlPath<String>, headers:HeaderMap) -> Api<Json<chat_trash::Restored>> {
    ui_write(&headers)?;
    tokio::task::spawn_blocking(move || chat_trash::restore(&id)).await.map_err(|_| disk())?.map(Json).map_err(chat_trash_failure)
}
#[derive(Deserialize)]
struct MessagesQuery { conversation:String, #[serde(default)] before:Option<i64>, #[serde(default)] limit:Option<usize> }
/// One page of a chat's history (newest first window, oldest message first inside it); see `chat_storage::messages_page`.
async fn messages_page_api(axum::extract::Query(query):axum::extract::Query<MessagesQuery>) -> Api<Json<chat_storage::MessagePage>> {
    tokio::task::spawn_blocking(move || chat_storage::messages_page(&query.conversation,query.before,query.limit)).await.map_err(|_| disk())?.map(Json)
        .map_err(|e| if e.to_string()=="conversation.notFound" { failure(StatusCode::NOT_FOUND,"conversation.notFound") } else { disk() })
}
async fn save_message_api(headers: HeaderMap, Json(message): Json<chat_storage::StoredMessage>) -> Api<StatusCode> {
    ui_write(&headers)?;
    chat_storage::save_message(message).map_err(|_| disk())?;
    Ok(StatusCode::CREATED)
}
/// "#" references: errors carry a stable `refs.*` code the UI translates.
fn refs_failure(e:io::Error) -> Failure {
    if e.to_string()=="Department not found" { failure(StatusCode::NOT_FOUND, "refs.departmentNotFound") } else { failure(StatusCode::BAD_REQUEST, "refs.departmentNotFound") }
}
#[derive(Deserialize)]
struct ReferenceQuery { #[serde(default)] q:String }
/// Suggestions while typing after "#": only files and folders inside the department folder and its assigned folders.
async fn department_references_api(UrlPath(id):UrlPath<String>, axum::extract::Query(query):axum::extract::Query<ReferenceQuery>) -> Api<Json<Vec<chat_refs::Entry>>> {
    if query.q.chars().count()>chat_refs::MAX_REF_CHARS { return Ok(Json(Vec::new())); }
    let result = tokio::task::spawn_blocking(move || chat_refs::department_roots(&id).map(|roots| chat_refs::suggest(&roots,&query.q))).await.map_err(|_| disk())?;
    result.map(Json).map_err(refs_failure)
}
#[derive(Deserialize)]
struct ReferenceCheck { refs:Vec<String> }
/// Whether each reference exists inside the department's roots (for highlighting and history chips).
async fn check_references_api(UrlPath(id):UrlPath<String>, headers:HeaderMap, Json(body):Json<ReferenceCheck>) -> Api<Json<Vec<chat_refs::Resolved>>> {
    ui_write(&headers)?;
    if body.refs.len()>chat_refs::MAX_CHECKS { return Err(failure(StatusCode::BAD_REQUEST, "refs.tooMany")); }
    let result = tokio::task::spawn_blocking(move || chat_refs::department_roots(&id).map(|roots| body.refs.iter().map(|r| chat_refs::resolve(&roots,r)).collect::<Vec<_>>())).await.map_err(|_| disk())?;
    result.map(Json).map_err(refs_failure)
}
/// File explorer sidebar (read-only tree of the department's folders). Errors carry an `explorer.*` code.
fn explorer_failure(code:&'static str) -> Failure {
    failure(match code { "explorer.departmentNotFound"|"explorer.notFound" => StatusCode::NOT_FOUND, "explorer.outside"|"explorer.sensitive" => StatusCode::FORBIDDEN, "explorer.openFailed" => StatusCode::INTERNAL_SERVER_ERROR, _ => StatusCode::BAD_REQUEST }, code)
}
fn explorer_roots(id:&str) -> Result<Vec<chat_refs::Root>,&'static str> { chat_refs::department_roots(id).map_err(|_| "explorer.departmentNotFound") }
#[derive(Deserialize)]
struct ExplorerQuery { #[serde(default)] path:String }
async fn explorer_list_api(UrlPath(id):UrlPath<String>, axum::extract::Query(query):axum::extract::Query<ExplorerQuery>) -> Api<Json<file_explorer::Listing>> {
    if query.path.chars().count()>chat_refs::MAX_REF_CHARS { return Err(explorer_failure("explorer.notFound")); }
    tokio::task::spawn_blocking(move || explorer_roots(&id).and_then(|roots| file_explorer::list(&roots,&query.path))).await.map_err(|_| disk())?.map(Json).map_err(explorer_failure)
}
async fn explorer_preview_api(UrlPath(id):UrlPath<String>, axum::extract::Query(query):axum::extract::Query<ExplorerQuery>) -> Api<Json<file_explorer::Preview>> {
    if query.path.chars().count()>chat_refs::MAX_REF_CHARS { return Err(explorer_failure("explorer.notFound")); }
    tokio::task::spawn_blocking(move || explorer_roots(&id).and_then(|roots| file_explorer::preview(&roots,&query.path))).await.map_err(|_| disk())?.map(Json).map_err(explorer_failure)
}
#[derive(Deserialize)]
struct ExplorerOpen { #[serde(default)] path:String, target:file_explorer::Target }
async fn explorer_open_api(UrlPath(id):UrlPath<String>, headers:HeaderMap, Json(body):Json<ExplorerOpen>) -> Api<Json<Value>> {
    ui_write(&headers)?;
    if body.path.chars().count()>chat_refs::MAX_REF_CHARS { return Err(explorer_failure("explorer.notFound")); }
    tokio::task::spawn_blocking(move || explorer_roots(&id).and_then(|roots| file_explorer::open(&roots,&body.path,body.target))).await.map_err(|_| disk())?.map(|_| Json(json!({"opened":true}))).map_err(explorer_failure)
}
#[derive(Deserialize)]
struct ExplorerDelete { path:String }
/// Deleting from the sidebar always moves to the app's trash and is logged; codes are `explorer.*` or `files.*`.
async fn explorer_delete_api(UrlPath(id):UrlPath<String>, headers:HeaderMap, Json(body):Json<ExplorerDelete>) -> Api<Json<Value>> {
    ui_write(&headers)?;
    if body.path.chars().count()>chat_refs::MAX_REF_CHARS { return Err(explorer_failure("explorer.notFound")); }
    let result = tokio::task::spawn_blocking(move || explorer_roots(&id).map_err(str::to_owned).and_then(|roots| file_explorer::delete(&roots,&id,&body.path))).await.map_err(|_| disk())?;
    result.map(|entry| Json(json!({"deleted":true,"entryId":entry}))).map_err(|code| failure(match code.as_str() { "files.notFound"|"explorer.notFound"|"explorer.departmentNotFound" => StatusCode::NOT_FOUND, "files.outside"|"files.link"|"files.protected"|"files.rootLocked"|"explorer.outside" => StatusCode::FORBIDDEN, _ => StatusCode::INTERNAL_SERVER_ERROR }, code))
}
async fn explorer_editors_api() -> Api<Json<Vec<file_explorer::EditorInfo>>> { tokio::task::spawn_blocking(file_explorer::editors).await.map(Json).map_err(|_| disk()) }
/// Git review/worktree endpoints. A refusal is a JSON `Problem` whose `code` is `git.<code>` for the UI.
fn git_failure(problem:git_review::Problem) -> Failure {
    let status = match problem.code { "repoNotFound"|"departmentNotFound"|"worktreeNotFound" => StatusCode::NOT_FOUND, "notChanged"|"worktreePathExists"|"worktreeContextBusy"|"worktreeActive" => StatusCode::CONFLICT, "unsafeDirectory"|"outside"|"localConfig"|"worktreePathUnsafe" => StatusCode::FORBIDDEN, "timeout" => StatusCode::GATEWAY_TIMEOUT, "notInstalled"|"tooOld" => StatusCode::SERVICE_UNAVAILABLE, _ => StatusCode::BAD_REQUEST };
    failure(status, serde_json::to_string(&problem).unwrap_or_default())
}
fn git_roots(id:&str) -> Result<Vec<chat_refs::Root>,git_review::Problem> { chat_refs::department_roots(id).map_err(|_| git_review::Problem::department_missing()) }
#[derive(Deserialize)]
struct GitQuery { #[serde(default)] repo:String, #[serde(default)] side:String, #[serde(default)] path:String }
async fn git_overview_api(UrlPath(id):UrlPath<String>) -> Api<Json<git_review::Overview>> {
    tokio::task::spawn_blocking(move || git_roots(&id).map(|roots| git_review::overview(&roots))).await.map_err(|_| disk())?.map(Json).map_err(git_failure)
}
async fn git_active_worktree_api(UrlPath(id):UrlPath<String>) -> Api<Json<Value>> {
    tokio::task::spawn_blocking(move||git_active_worktree(id)).await.map_err(|_|disk())?.map(Json).map_err(|_|disk())
}
#[derive(Deserialize)]
#[serde(rename_all="camelCase")]
struct GitWorktreeSelection { #[serde(default)] project_id:Option<String>, #[serde(default)] worktree_id:Option<String> }
/// Stores which project (and worktree of it) the department's agents work in. Nothing selected = all assigned sources.
/// The engine validates it, refuses it while a flow or reply is running, and the file gate reads it for every tool call.
fn set_git_work_scope(department:&str,project:Option<&str>,worktree:Option<&str>)->Result<(Option<String>,Option<String>),git_review::Problem>{
    let roots=git_roots(department)?;
    let too_long=|id:&str|id.chars().count()>chat_refs::MAX_REF_CHARS;
    if project.is_some_and(too_long)||worktree.is_some_and(too_long){return Err(git_review::Problem::new("worktreeContextInvalid"))}
    let mut project=project.map(str::to_owned);
    if let Some(id)=worktree {
        let overview=git_review::overview(&roots);
        if !overview.git.available{return Err(overview.git.problem.unwrap_or_else(||git_review::Problem::new("notInstalled")))}
        let found=overview.worktrees.iter().find(|item|item.id==id).ok_or_else(||git_review::Problem::new("worktreeContextInvalid"))?;
        if found.locked||found.prunable{return Err(git_review::Problem::new("worktreeContextInvalid"))}
        // A client that only sends the worktree (older UI) gets its project; a different project is a mismatch.
        match project.as_deref() { None=>project=Some(found.repo_id.clone()), Some(p) if p==found.repo_id=>{}, Some(_)=>return Err(git_review::Problem::new("worktreeContextInvalid")) }
    }
    if let Some(id)=project.as_deref() {
        if git_review::project_paths(&roots,id)?.is_none(){return Err(git_review::Problem::new("projectContextInvalid"))}
    }
    // Serialize scope changes with flow starts so the stored snapshot matches the scope the agents use.
    let _context=chat_steering::worktree_context_guard();
    let db=chat_storage::open_db().map_err(|_|git_review::Problem::new("failed"))?;
    if flow_store::unfinished_in(&db,department).map_err(|_|git_review::Problem::new("failed"))?.is_some()||chat_steering::department_busy(department){return Err(git_review::Problem::new("worktreeContextBusy"))}
    chat_storage::set_work_scope(department,project.as_deref(),worktree).map_err(|_|git_review::Problem::new("failed"))?;
    Ok((project,worktree.map(str::to_owned)))
}
pub fn git_active_worktree(department_id:String)->Result<Value,String>{
    let project=chat_storage::active_project_id(&department_id).map_err(|e|e.to_string())?;
    let worktree=chat_storage::active_worktree_id(&department_id).map_err(|e|e.to_string())?;
    // A worktree stored by an older version has no project: the UI derives it from the worktree list.
    Ok(json!({"projectId":project,"worktreeId":worktree}))
}
pub fn git_set_active_worktree(department_id:String,project_id:Option<String>,worktree_id:Option<String>)->Result<Value,String>{
    let (project,worktree)=set_git_work_scope(&department_id,project_id.as_deref(),worktree_id.as_deref()).map_err(|problem|serde_json::to_string(&problem).unwrap_or_else(|_|"git.failed".into()))?;
    Ok(json!({"projectId":project,"worktreeId":worktree}))
}
async fn set_git_worktree_api(UrlPath(id):UrlPath<String>,headers:HeaderMap,Json(body):Json<GitWorktreeSelection>)->Api<Json<Value>>{
    ui_write(&headers)?;
    let (project,worktree)=(body.project_id,body.worktree_id);
    let saved=tokio::task::spawn_blocking(move||set_git_work_scope(&id,project.as_deref(),worktree.as_deref())).await.map_err(|_|disk())?.map_err(git_failure)?;
    Ok(Json(json!({"projectId":saved.0,"worktreeId":saved.1})))
}
#[derive(Deserialize)]
#[serde(rename_all="camelCase")]
struct GitWorktreeRemoval { worktree_id:String }
/// Removes a managed worktree. Refused while it is the active one or a flow/reply is running (agents may be writing in it).
fn remove_git_worktree(department:&str,worktree:&str)->Result<(),git_review::Problem>{
    if worktree.chars().count()>chat_refs::MAX_REF_CHARS{return Err(git_review::Problem::new("worktreeNotFound"))}
    let _context=chat_steering::worktree_context_guard();
    let roots=git_roots(department)?;
    let db=chat_storage::open_db().map_err(|_|git_review::Problem::new("failed"))?;
    if flow_store::unfinished_in(&db,department).map_err(|_|git_review::Problem::new("failed"))?.is_some()||chat_steering::department_busy(department){return Err(git_review::Problem::new("worktreeContextBusy"))}
    if chat_storage::active_worktree_id(department).map_err(|_|git_review::Problem::new("failed"))?.as_deref()==Some(worktree){return Err(git_review::Problem::new("worktreeActive"))}
    git_review::remove_worktree(&roots,worktree)
}
pub fn git_remove_worktree(department_id:String,worktree_id:String)->Result<Value,String>{
    remove_git_worktree(&department_id,&worktree_id).map_err(|problem|serde_json::to_string(&problem).unwrap_or_else(|_|"git.failed".into()))?;
    Ok(json!({"removed":true}))
}
async fn git_remove_worktree_api(UrlPath(id):UrlPath<String>,headers:HeaderMap,Json(body):Json<GitWorktreeRemoval>)->Api<Json<Value>>{
    ui_write(&headers)?;
    tokio::task::spawn_blocking(move||remove_git_worktree(&id,&body.worktree_id)).await.map_err(|_|disk())?.map_err(git_failure)?;
    Ok(Json(json!({"removed":true})))
}
/// Removing an assigned folder changes what a running flow can reach, so it waits for the flow and any reply to finish.
fn remove_folder_checked(department:&str,folder:&str)->io::Result<()>{
    let _context=chat_steering::worktree_context_guard();
    let db=chat_storage::open_db()?;
    if flow_store::unfinished_in(&db,department)?.is_some()||chat_steering::department_busy(department){return Err(io::Error::other("folder.flowRunning"))}
    chat_storage::remove_department_folder(department,folder)
}
async fn git_status_api(UrlPath(id):UrlPath<String>, axum::extract::Query(query):axum::extract::Query<GitQuery>) -> Api<Json<git_review::Detail>> {
    if query.repo.chars().count()>chat_refs::MAX_REF_CHARS { return Err(git_failure(git_review::Problem::new("repoNotFound"))); }
    tokio::task::spawn_blocking(move || git_roots(&id).and_then(|roots| git_review::detail(&roots,&query.repo))).await.map_err(|_| disk())?.map(Json).map_err(git_failure)
}
async fn git_diff_api(UrlPath(id):UrlPath<String>, axum::extract::Query(query):axum::extract::Query<GitQuery>) -> Api<Json<git_review::Diff>> {
    if query.repo.chars().count()>chat_refs::MAX_REF_CHARS { return Err(git_failure(git_review::Problem::new("repoNotFound"))); }
    tokio::task::spawn_blocking(move || git_roots(&id).and_then(|roots| git_review::diff(&roots,&query.repo,&query.side,&query.path))).await.map_err(|_| disk())?.map(Json).map_err(git_failure)
}
#[derive(Deserialize)]
#[serde(rename_all="camelCase")]
struct NewGitWorktree { repo:String, name:String, branch:String, base_branch:String }
async fn git_create_worktree_api(UrlPath(id):UrlPath<String>, headers:HeaderMap, Json(body):Json<NewGitWorktree>) -> Api<Json<git_review::Worktree>> {
    ui_write(&headers)?;
    if body.repo.chars().count()>chat_refs::MAX_REF_CHARS { return Err(git_failure(git_review::Problem::new("repoNotFound"))); }
    let result = tokio::task::spawn_blocking(move || {
        let roots = git_roots(&id)?;
        let department = chat_storage::department_folder(&id).map_err(|_|git_review::Problem::department_missing())?;
        git_review::create_worktree(&roots, &department, &body.repo, &body.name, &body.branch, &body.base_branch)
    }).await.map_err(|_| disk())?;
    result.map(Json).map_err(git_failure)
}
/// Approvals the agents of a department are waiting for (file tools, phase C.1).
async fn file_approvals_api(UrlPath(id): UrlPath<String>) -> Json<Vec<file_gate::ApprovalView>> { Json(file_gate::pending(&id)) }
#[derive(Deserialize)]
struct FileDecision { approve: bool }
#[derive(Deserialize)]
struct CommandDecision { decision: String }
async fn decide_command_approval_api(UrlPath(id): UrlPath<String>, headers: HeaderMap, Json(body): Json<CommandDecision>) -> Api<StatusCode> {
    ui_write(&headers)?;
    let decision = match body.decision.as_str() { "approve" => file_gate::Decision::Approve, "remember" => file_gate::Decision::Remember, "project" => file_gate::Decision::Project, "department" => file_gate::Decision::Department, "reject" => file_gate::Decision::Reject, _ => return Err(failure(StatusCode::BAD_REQUEST, "files.invalidDecision")) };
    file_gate::decide_command(&id, decision).map_err(|code| failure(StatusCode::BAD_REQUEST, code))?;
    Ok(StatusCode::NO_CONTENT)
}
async fn command_runs_api(UrlPath(id): UrlPath<String>) -> Api<Json<Vec<command_runner::RunView>>> { command_runner::persisted_list(&id).map(Json).map_err(|_| disk()) }
async fn command_mode_api(UrlPath(id): UrlPath<String>) -> Api<Json<command_store::Mode>> {
    command_store::mode(&id,None).map(Json).map_err(|_| disk())
}
async fn set_command_mode_api(UrlPath(id): UrlPath<String>, headers: HeaderMap, Json(mode): Json<command_store::Mode>) -> Api<Json<command_store::Mode>> {
    ui_write(&headers)?;
    command_store::mode(&id,Some(mode)).map(Json).map_err(|_| disk())
}
async fn command_rules_api(UrlPath(id): UrlPath<String>) -> Api<Json<Vec<command_store::Rule>>> { command_store::list(&id).map(Json).map_err(|_| disk()) }
async fn revoke_command_rule_api(UrlPath((department, id)): UrlPath<(String, String)>, headers: HeaderMap) -> Api<StatusCode> {
    ui_write(&headers)?;
    match command_store::revoke(&department, &id).map_err(|_| disk())? { true => Ok(StatusCode::NO_CONTENT), false => Err(failure(StatusCode::NOT_FOUND, "commands.ruleNotFound")) }
}
async fn cancel_command_api(UrlPath((department, id)): UrlPath<(String, String)>, headers: HeaderMap) -> Api<StatusCode> {
    ui_write(&headers)?;
    if command_runner::cancel(&department, &id) { Ok(StatusCode::NO_CONTENT) } else { Err(failure(StatusCode::NOT_FOUND, "commands.notRunning")) }
}
async fn decide_file_approval_api(UrlPath(id): UrlPath<String>, headers: HeaderMap, Json(body): Json<FileDecision>) -> Api<StatusCode> {
    ui_write(&headers)?;
    file_gate::decide(&id, body.approve).map_err(|code| failure(StatusCode::NOT_FOUND, code))?;
    Ok(StatusCode::NO_CONTENT)
}
#[derive(Deserialize)]
struct ActivityQuery { #[serde(default)] agent: Option<String> }
async fn file_activity_api(UrlPath(id): UrlPath<String>, axum::extract::Query(query): axum::extract::Query<ActivityQuery>) -> Api<Json<Vec<file_access::LogEntry>>> {
    tokio::task::spawn_blocking(move || file_gate::activity(&id, query.agent.as_deref().filter(|a| !a.is_empty()))).await.map_err(|_| disk())?.map(Json).map_err(|code| failure(StatusCode::BAD_REQUEST, code))
}
async fn restore_file_api(UrlPath((id, entry)): UrlPath<(String, String)>, headers: HeaderMap) -> Api<Json<file_access::LogEntry>> {
    ui_write(&headers)?;
    tokio::task::spawn_blocking(move || file_gate::restore(&id, &entry)).await.map_err(|_| disk())?.map(Json).map_err(|code| failure(StatusCode::BAD_REQUEST, code))
}
/// App MCP servers (phase C.3): GET the overview, POST /api/mcp/{action} for everything else (see app_mcp::action).
async fn mcp_overview_api() -> Api<Json<Value>> { app_mcp::action("overview", Value::Null).await.map(Json).map_err(|code| failure(StatusCode::BAD_REQUEST, code)) }
/// Codex provider: the app's own Codex login (status, login, copy); see codex_home.
async fn codex_login_api(UrlPath(action): UrlPath<String>, headers: HeaderMap) -> Api<Json<Value>> {
    ui_write(&headers)?;
    codex_home::action(&action).await.map(Json).map_err(|code| failure(StatusCode::BAD_REQUEST, &code))
}
/// A file attached to a chat message, copied in chunks (see chat_attachments): each request carries one chunk as its raw body;
/// the name (URL-encoded), the chunk number and whether it is the last come in the query.
#[derive(Deserialize)]
struct AttachmentQuery { name:String, index:u64, #[serde(default)] last:bool }
async fn chat_attachment_api(UrlPath((id,upload)):UrlPath<(String,String)>, axum::extract::Query(query):axum::extract::Query<AttachmentQuery>, headers:HeaderMap, body:axum::body::Bytes) -> Api<Json<Value>> {
    ui_write(&headers)?;
    let saved = tokio::task::spawn_blocking(move || chat_attachments::save_chunk(&id,&upload,&query.name,query.index,query.last,&body)).await.map_err(|_| disk())?;
    saved.map(|s| Json(json!(s))).map_err(|code| failure(StatusCode::BAD_REQUEST, code))
}
/// Stops a copy: its partial file is deleted.
async fn chat_attachment_cancel_api(UrlPath(upload):UrlPath<String>, headers:HeaderMap) -> Api<Json<Value>> {
    ui_write(&headers)?;
    chat_attachments::cancel(&upload);
    Ok(Json(json!({"cancelled": true})))
}
/// Undo of agent file changes (see file_undo): "preview", "apply" or "summary" for a department; `body` carries the scope
/// (`{"scope": {"kind": "turn"|"flow"|"steps", ...}}`), `includeChanged` (entry ids the user ticked) or `turns` and `flows`.
async fn undo_action(department: String, action: &'static str, body: Value) -> Result<Value, String> {
    tokio::task::spawn_blocking(move || -> Result<Value, String> {
        let scope = file_gate::department_scope(&department)?;
        let strings = |key: &str| -> Vec<String> { body[key].as_array().map(|a| a.iter().filter_map(|v| v.as_str().map(str::to_owned)).collect()).unwrap_or_default() };
        let undo = || serde_json::from_value::<file_undo::UndoScope>(body["scope"].clone()).map_err(|_| "undo.invalid".to_owned());
        match action {
            "preview" => serde_json::to_value(file_undo::preview_in(&scope, &undo()?)).map_err(|e| e.to_string()),
            "apply" => serde_json::to_value(file_undo::apply_in(&scope, &department, &undo()?, &strings("includeChanged"))).map_err(|e| e.to_string()),
            _ => Ok(file_undo::summary_in(&scope, &strings("turns"), &strings("flows"), &strings("steps"))),
        }
    }).await.map_err(|e| e.to_string())?
}
async fn undo_api(UrlPath((id, action)): UrlPath<(String, String)>, headers: HeaderMap, Json(body): Json<Value>) -> Api<Json<Value>> {
    ui_write(&headers)?;
    let action = match action.as_str() { "preview" => "preview", "apply" => "apply", "summary" => "summary", _ => return Err(failure(StatusCode::NOT_FOUND, "undo.unknownAction")) };
    undo_action(id, action, body).await.map(Json).map_err(|code| failure(StatusCode::BAD_REQUEST, code))
}
/// "Report a bug": the address of the public form and the diagnostics block to paste into it (see diagnostics).
async fn bug_report_api() -> Json<Value> { Json(diagnostics::report("web").await) }
/// "About and legal": version, license line and the addresses of the license, terms and FAQ.
async fn about_api() -> Json<Value> { Json(diagnostics::about()) }
async fn claude_login_api(UrlPath(action): UrlPath<String>, headers: HeaderMap) -> Api<Json<Value>> {
    ui_write(&headers)?;
    claude_login::action(&action).await.map(Json).map_err(|message| failure(StatusCode::BAD_REQUEST, &message))
}
/// Antigravity sign-in (see agy_login): POST /api/agy-login/{action} with {"code": "..."} for "code".
async fn agy_login_api(UrlPath(action): UrlPath<String>, headers: HeaderMap, Json(body): Json<Value>) -> Api<Json<Value>> {
    ui_write(&headers)?;
    agy_login::action(&action, &body).await.map(Json).map_err(|message| failure(StatusCode::BAD_REQUEST, &message))
}
/// The inbound coordinator MCP (see inbound_mcp): GET the overview, POST /api/inbound/{action} for everything else.
async fn inbound_overview_api() -> Api<Json<Value>> { inbound_mcp::action("overview", Value::Null).await.map(Json).map_err(|code| failure(StatusCode::BAD_REQUEST, code)) }
async fn inbound_action_api(UrlPath(action): UrlPath<String>, headers: HeaderMap, Json(body): Json<Value>) -> Api<Json<Value>> {
    ui_write(&headers)?;
    inbound_mcp::action(&action, body).await.map(Json).map_err(|code| failure(if code.starts_with("inbound.notFound") { StatusCode::NOT_FOUND } else { StatusCode::BAD_REQUEST }, code))
}
async fn mcp_action_api(UrlPath(action): UrlPath<String>, headers: HeaderMap, Json(body): Json<Value>) -> Api<Json<Value>> {
    ui_write(&headers)?;
    app_mcp::action(&action, body).await.map(Json).map_err(|code| failure(if code == "mcp.notFound" { StatusCode::NOT_FOUND } else { StatusCode::BAD_REQUEST }, code))
}
/// Ordered flows (phase D.1). GET the department's state (order + current or last flow); POST /api/flow/{action}
/// for setOrder, start, stop, retry, skip and openReference (see orchestration::flow_action).
async fn flow_state_api(UrlPath(id): UrlPath<String>) -> Api<Json<Value>> { flow_action("state", json!({"departmentId": id})).await.map(Json) }
async fn flow_summary_api() -> Api<Json<Value>> { flow_action("summary", json!({})).await.map(Json) }
/// Task history (read only, see task_store): the department's tasks newest first, and one task with its steps.
#[derive(Deserialize)]
struct TasksQuery { #[serde(default)] filter: Option<String>, #[serde(default)] limit: Option<usize>, #[serde(default)] offset: Option<usize> }
async fn tasks_api(UrlPath(id): UrlPath<String>, axum::extract::Query(query): axum::extract::Query<TasksQuery>) -> Api<Json<Value>> {
    flow_action("tasks", json!({"departmentId": id, "filter": query.filter, "limit": query.limit, "offset": query.offset})).await.map(Json)
}
/// The Tasks board of every department (read only, see task_store::board_in).
#[derive(Deserialize)]
struct BoardQuery { #[serde(default, rename = "perColumn")] per_column: Option<usize>, #[serde(default, rename = "doneLimit")] done_limit: Option<usize> }
async fn tasks_board_api(axum::extract::Query(query): axum::extract::Query<BoardQuery>) -> Api<Json<Value>> {
    flow_action("board", json!({"perColumn": query.per_column, "doneLimit": query.done_limit})).await.map(Json)
}
/// Dashboard: the saved run details as rows (read only, see dashboard_activity).
async fn dashboard_activity_api() -> Api<Json<Value>> { dashboard_activity::activity().map(Json).map_err(|_| failure(StatusCode::INTERNAL_SERVER_ERROR, "No pude leer la actividad.")) }
/// Dashboard "Work outcomes": time to acceptance and human interventions of the tasks started in a period (read only, see dashboard_outcomes).
#[derive(Deserialize)]
struct OutcomesQuery { #[serde(default)] days: Option<i64>, #[serde(default)] department: Option<String>, #[serde(default)] filter: Option<String>, #[serde(default)] offset: Option<usize>, #[serde(default)] limit: Option<usize> }
async fn dashboard_outcomes_api(axum::extract::Query(q): axum::extract::Query<OutcomesQuery>) -> Api<Json<Value>> {
    tokio::task::spawn_blocking(move || dashboard_outcomes::outcomes(q.days, q.department)).await
        .map_err(|_| failure(StatusCode::INTERNAL_SERVER_ERROR, "dashboard.failed"))?.map(Json).map_err(|_| failure(StatusCode::INTERNAL_SERVER_ERROR, "dashboard.failed"))
}
async fn dashboard_outcome_tasks_api(axum::extract::Query(q): axum::extract::Query<OutcomesQuery>) -> Api<Json<Value>> {
    tokio::task::spawn_blocking(move || dashboard_outcomes::tasks(q.days, q.department, q.filter.as_deref().unwrap_or("all"), q.offset.unwrap_or(0), q.limit.unwrap_or(20))).await
        .map_err(|_| failure(StatusCode::INTERNAL_SERVER_ERROR, "dashboard.failed"))?.map(Json).map_err(|_| failure(StatusCode::INTERNAL_SERVER_ERROR, "dashboard.failed"))
}
#[derive(Deserialize)]
struct OutcomeGroup { flow: String, label: Option<String> }
async fn dashboard_outcome_group_api(headers:HeaderMap, Json(body):Json<OutcomeGroup>) -> Api<Json<Value>> {
    ui_write(&headers)?;
    tokio::task::spawn_blocking(move || dashboard_outcomes::set_group(&body.flow,body.label.as_deref())).await
        .map_err(|_| failure(StatusCode::INTERNAL_SERVER_ERROR,"dashboard.failed"))?
        .map_err(|_| failure(StatusCode::BAD_REQUEST,"dashboard.invalidGroup"))?;
    Ok(Json(json!({"ok":true})))
}
async fn task_delivery_api(UrlPath((department, task)): UrlPath<(String,String)>, headers:HeaderMap, Json(request):Json<delivery_store::Request>) -> Api<Json<Value>> {
    ui_write(&headers)?;
    tokio::task::spawn_blocking(move || delivery_store::run(&department,&task,request))
        .await.map_err(|_|disk())?.map(Json).map_err(|code|failure(StatusCode::BAD_REQUEST,code))
}
async fn task_api(UrlPath((id, task)): UrlPath<(String, String)>) -> Api<Json<Value>> { flow_action("task", json!({"departmentId": id, "taskId": task})).await.map(Json) }
/// Direct file dependencies of the files a task recorded (read only, see task_impact).
async fn task_impact_api(UrlPath((id, task)): UrlPath<(String, String)>) -> Api<Json<Value>> { flow_action("taskImpact", json!({"departmentId": id, "taskId": task})).await.map(Json) }
/// Acceptance criteria of a task with their evidence and reviews (read only, see task_acceptance; the user's review goes through the flow action).
async fn task_acceptance_api(UrlPath((id, task)): UrlPath<(String, String)>) -> Api<Json<Value>> { flow_action("taskAcceptance", json!({"departmentId": id, "taskId": task})).await.map(Json) }
async fn flow_action_api(UrlPath(action): UrlPath<String>, headers: HeaderMap, Json(body): Json<Value>) -> Api<Json<Value>> {
    ui_write(&headers)?;
    if matches!(action.as_str(), "state" | "summary" | "tasks" | "task" | "board" | "taskImpact" | "taskAcceptance") { return Err(failure(StatusCode::NOT_FOUND, "flow.unknownAction")); }
    flow_action(&action, body).await.map(Json)
}
/// The user attaches an image to a task (see task_artifacts): the same flow action, with a body limit that fits one image.
async fn task_artifact_add_api(headers: HeaderMap, Json(body): Json<Value>) -> Api<Json<Value>> {
    ui_write(&headers)?;
    flow_action("taskArtifactAdd", body).await.map(Json)
}
/// Same limit and the same check for a reference image of a backlog draft.
async fn backlog_image_add_api(headers: HeaderMap, Json(body): Json<Value>) -> Api<Json<Value>> {
    ui_write(&headers)?;
    flow_action("backlogImageAdd", body).await.map(Json)
}
/// Sends a message to the private-chat turn that is running (see chat_steering): steered into it, or told to queue.
async fn chat_steer_api(headers: HeaderMap, Json(body): Json<chat_steering::SteerRequest>) -> Api<Json<Value>> {
    ui_write(&headers)?;
    Ok(Json(json!(chat_steering::steer_chat(body).await?)))
}
/// Stops the private-chat turn that is running.
async fn chat_stop_api(headers: HeaderMap, Json(body): Json<chat_steering::StopRequest>) -> Api<Json<Value>> {
    ui_write(&headers)?;
    Ok(Json(json!({"stopped": chat_steering::stop(&body.conversation, &body.agent)})))
}
async fn chat_api(State(app): State<Shared>, headers: HeaderMap, Json(body): Json<ChatRequest>) -> Api<Json<Value>> {
    ui_write(&headers)?;
    Ok(Json(json!({"reply": direct_chat(&app, body).await?})))
}
#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    // Started again only to read one document safely (see doc_text): do that and nothing else.
    if doc_text::child_main() { return Ok(()); }
    let root = std::env::current_dir()?;
    if !root.join("Cargo.toml").is_file()
        || !root.join("demo").join("brief.md").is_file()
        || !root.join("dist").join("index.html").is_file()
    {
        return Err(
            "Ejecuta npm run build y luego cargo run desde la raíz de sheansuke-agents.".into(),
        );
    }
    let _shared_engine_lock = chat_storage::lock_engine_in(&chat_storage::app_root()?)?;
    chat_storage::initialize()?;
    // Flows the closing interrupted continue after a short notice (cancellable from the chat).
    tokio::spawn(schedule_auto_resume());
    // The task queue: reconciles what the closing left half done, then looks at every department's queue every few seconds.
    tokio::spawn(task_queue::run());
    app_mcp_store::harden_existing_file();
    // The inbound coordinator MCP is off unless the user left it on (see inbound_mcp).
    tokio::spawn(inbound_mcp::autostart());
    exec_path::warm();
    let runs = load_runs(&root)?;
    let app = Arc::new(App {
        root: root.clone(),
        runs: Mutex::new(runs),
    });
    let router = Router::new()
        .route("/api/runs", get(runs_api))
        .route("/api/chat", post(chat_api))
        .route("/api/chat/steer", post(chat_steer_api))
        .route("/api/chat/stop", post(chat_stop_api))
        .route("/api/departments/{id}/chat-attachments/{upload}", post(chat_attachment_api).layer(axum::extract::DefaultBodyLimit::max(chat_attachments::MAX_CHUNK_BYTES + 1)))
        .route("/api/chat-attachments/{upload}/cancel", post(chat_attachment_cancel_api))
        .route("/api/agents", get(list_agents_api).post(add_agent_api))
        .route("/api/providers", get(list_providers_api).put(update_provider_api))
        .route("/api/agents/{id}", axum::routing::put(update_agent_api).delete(delete_agent_api))
        .route("/api/agents/{id}/delete-preview", get(delete_preview_api))
        .route("/api/deleted-agents", get(deleted_agents_api))
        .route("/api/deleted-agents/open-folder", post(open_deleted_agents_api))
        .route("/api/deleted-agents/{trash}/restore", post(restore_deleted_agent_api))
        .route("/api/agents/{id}/move", post(move_agent_api))
        .route("/api/agents/{id}/duplicate", post(duplicate_agent_api))
        .route("/api/agents/{id}/instructions", axum::routing::put(agent_instructions_api))
        .route("/api/agents/{id}/guardrails", get(agent_guardrails_api).put(set_agent_guardrails_api))
        .route("/api/departments/{id}/guardrails", get(department_guardrails_api).put(set_department_guardrails_api))
        .route("/api/skills-budget", get(skills_budget_api).put(set_skills_budget_api))
        .route("/api/agents/{id}/skills", get(agent_skills_api).post(create_skill_api))
        .route("/api/agents/{id}/skill-switches", axum::routing::put(skill_switch_api))
        .route("/api/agents/{id}/skills/{name}", axum::routing::put(update_skill_api).delete(delete_skill_api))
        .route("/api/agents/{id}/skills/{name}/copy", post(copy_skill_api))
        .route("/api/agents/{id}/skills/{name}/promote", post(promote_skill_api))
        .route("/api/departments/{id}/skills", get(department_skills_api).post(create_department_skill_api))
        .route("/api/departments/{id}/skills/{name}", axum::routing::put(update_department_skill_api).delete(delete_department_skill_api))
        .route("/api/departments/{id}/skills/{name}/copy", post(copy_department_skill_api))
        .route("/api/departments/{id}/skill-imports", post(preview_department_skill_import_api).layer(axum::extract::DefaultBodyLimit::max(skill_import::MAX_ZIP_BYTES + 1)))
        .route("/api/departments/{id}/skill-imports/{token}", post(commit_department_skill_import_api).delete(cancel_skill_import_api))
        .route("/api/agents/{id}/skill-imports", post(preview_skill_import_api).layer(axum::extract::DefaultBodyLimit::max(skill_import::MAX_ZIP_BYTES + 1)))
        .route("/api/agents/{id}/skill-imports/{token}", post(commit_skill_import_api).delete(cancel_skill_import_api))
        .route("/api/agents/{id}/open-folder", post(open_agent_folder_api))
        .route("/api/departments", get(list_departments_api).post(create_department_api))
        .route("/api/departments/active", get(active_department_api).put(set_active_department_api))
        .route("/api/departments/{id}", axum::routing::put(rename_department_api).delete(department_deletion_api))
        .route("/api/departments/{id}/delete-preview", get(department_delete_preview_api))
        .route("/api/departments/{id}/open-folder", post(open_department_folder_api))
        .route("/api/folders/pick", post(pick_folder_api))
        .route("/api/departments/{id}/folders", get(list_department_folders_api).post(add_department_folder_api))
        .route("/api/departments/{id}/folders/{folder}", delete(remove_department_folder_api))
        .route("/api/departments/{id}/references", get(department_references_api))
        .route("/api/departments/{id}/references/check", post(check_references_api))
        .route("/api/departments/{id}/explorer", get(explorer_list_api))
        .route("/api/departments/{id}/explorer/preview", get(explorer_preview_api))
        .route("/api/departments/{id}/explorer/open", post(explorer_open_api))
        .route("/api/departments/{id}/explorer/delete", post(explorer_delete_api))
        .route("/api/explorer/editors", get(explorer_editors_api))
        .route("/api/departments/{id}/git", get(git_overview_api))
        .route("/api/departments/{id}/git/worktree-selection", get(git_active_worktree_api).put(set_git_worktree_api))
        .route("/api/departments/{id}/git/status", get(git_status_api))
        .route("/api/departments/{id}/git/diff", get(git_diff_api))
        .route("/api/departments/{id}/git/worktrees", post(git_create_worktree_api))
        .route("/api/departments/{id}/git/worktrees/remove", post(git_remove_worktree_api))
        .route("/api/departments/{id}/file-approvals", get(file_approvals_api))
        .route("/api/departments/{id}/flow", get(flow_state_api))
        .route("/api/flow/taskArtifactAdd", post(task_artifact_add_api).layer(axum::extract::DefaultBodyLimit::max(task_artifacts::MAX_ENCODED + 64 * 1024)))
        .route("/api/flow/backlogImageAdd", post(backlog_image_add_api).layer(axum::extract::DefaultBodyLimit::max(task_artifacts::MAX_ENCODED + 64 * 1024)))
        .route("/api/flow/{action}", post(flow_action_api))
        .route("/api/flows/summary", get(flow_summary_api))
        .route("/api/tasks/board", get(tasks_board_api))
        .route("/api/dashboard/activity", get(dashboard_activity_api))
        .route("/api/dashboard/outcomes", get(dashboard_outcomes_api))
        .route("/api/dashboard/outcomes/tasks", get(dashboard_outcome_tasks_api))
        .route("/api/dashboard/outcomes/group", post(dashboard_outcome_group_api))
        .route("/api/departments/{id}/tasks", get(tasks_api))
        .route("/api/departments/{id}/tasks/{task}/delivery", post(task_delivery_api))
        .route("/api/departments/{id}/tasks/{task}", get(task_api))
        .route("/api/departments/{id}/tasks/{task}/impact", get(task_impact_api))
        .route("/api/departments/{id}/tasks/{task}/acceptance", get(task_acceptance_api))
        .route("/api/file-approvals/{id}", post(decide_file_approval_api))
        .route("/api/command-approvals/{id}", post(decide_command_approval_api))
        .route("/api/departments/{id}/command-runs", get(command_runs_api))
        .route("/api/departments/{id}/command-runs/{run}/cancel", post(cancel_command_api))
        .route("/api/departments/{id}/command-mode", get(command_mode_api).put(set_command_mode_api))
        .route("/api/departments/{id}/command-rules", get(command_rules_api))
        .route("/api/departments/{id}/command-rules/{rule}/revoke", post(revoke_command_rule_api))
        .route("/api/departments/{id}/file-activity", get(file_activity_api))
        .route("/api/departments/{id}/file-activity/{entry}/restore", post(restore_file_api))
        .route("/api/mcp", get(mcp_overview_api))
        .route("/api/mcp/{action}", post(mcp_action_api))
        .route("/api/inbound", get(inbound_overview_api))
        .route("/api/inbound/{action}", post(inbound_action_api))
        .route("/api/codex-login/{action}", post(codex_login_api))
        .route("/api/claude-login/{action}", post(claude_login_api))
        .route("/api/agy-login/{action}", post(agy_login_api))
        .route("/api/bug-report", get(bug_report_api))
        .route("/api/departments/{id}/undo/{action}", post(undo_api))
        .route("/api/about", get(about_api))
        .route("/api/chat/history", axum::routing::post(save_message_api))
        .route("/api/chat/messages", get(messages_page_api))
        .route("/api/chat/conversations", get(list_conversations_api).post(create_conversation_api))
        .route("/api/chat/conversations/{id}", axum::routing::put(rename_conversation_api).delete(delete_conversation_api))
        .route("/api/deleted-chats", get(deleted_chats_api))
        .route("/api/deleted-chats/{id}/restore", post(restore_deleted_chat_api))
        .route("/api/models/{agent}", get(models_api))
        .route("/api/ollama/models", get(ollama_models_api))
        .route("/api/ollama/tools", get(ollama_tools_api))
        .route("/api/ollama/settings", axum::routing::put(ollama_settings_api))
        .route("/api/usage/{agent}", post(usage_api))
        .route("/api/runs/{id}/events", get(events))
        .route("/api/terminals", get(terminal_web::list_api).post(terminal_web::create_api))
        .route("/api/terminals/shells", get(terminal_web::shells_api))
        .route("/api/terminals/token", post(terminal_web::token_api))
        .route("/api/terminals/text", post(terminal_web::texts_api))
        .route("/api/terminals/{id}", axum::routing::put(terminal_web::rename_api).delete(terminal_web::close_api))
        .route("/api/terminals/{id}/socket", get(terminal_web::socket_api))
        .route("/api/output", get(terminal_web::output_api))
        .fallback_service(ServeDir::new(root.join("dist")))
        .layer(middleware::from_fn(loopback))
        .layer(middleware::from_fn(web_security_headers))
        .with_state(app);
    let host = web_host();
    let listener = tokio::net::TcpListener::bind(&host).await?;
    let link = format!("http://{host}/?token={}", *WEB_TOKEN);
    println!("Sheansuke Agents | {link}");
    println!("Se abre en el navegador. Si no, copia el enlace completo (lleva un código que cambia en cada inicio).");
    open_in_browser(&link);
    axum::serve(listener, router)
        .with_graceful_shutdown(async {
            let _ = tokio::signal::ctrl_c().await;
        })
        .await?;
    terminal::close_all();
    Ok(())
}
async fn runs_api(state: State<Shared>) -> Json<Vec<Run>> {
    runs(state).await
}

#[cfg(test)]
mod tests {
    /// The real middleware on a real socket: what a browser tab, another program and a page of another site each get.
    #[tokio::test]
    async fn the_local_server_answers_only_to_its_own_page_with_the_run_token() {
        let router = Router::new().route("/api/ping", get(|| async { "pong" })).route("/", get(|| async { "page" }))
            .layer(middleware::from_fn(loopback)).layer(middleware::from_fn(web_security_headers));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
        let client = reqwest::Client::new();
        let get = |path: &str, host: &str| client.get(format!("http://{address}{path}")).header("Host", host.to_owned());
        let status = |response: Result<reqwest::Response, reqwest::Error>| response.unwrap().status().as_u16();
        let token = WEB_TOKEN.clone();
        let page = get("/", HOST).send().await.unwrap();
        assert_eq!(page.status().as_u16(), 200, "the page itself loads without the token");
        let csp = page.headers().get("content-security-policy").unwrap().to_str().unwrap();
        assert!(csp.contains("script-src 'self'") && csp.contains("object-src 'none'") && csp.contains("ws://127.0.0.1:4380"));
        assert_eq!(page.headers().get("x-content-type-options").unwrap(), "nosniff");
        assert_eq!(status(get("/api/ping", HOST).send().await), 401, "another program without the link");
        assert_eq!(status(get("/api/ping", HOST).header("X-Sheansuke-UI", "v1").send().await), 401, "the old fixed header no longer works");
        let api = get("/api/ping", HOST).header("X-Sheansuke-UI", token.clone()).send().await.unwrap();
        assert_eq!(api.status().as_u16(), 200, "the page with the token");
        assert_eq!(api.headers().get("cache-control").unwrap(), "no-store");
        assert_eq!(status(get("/api/ping", "evil.example:4380").header("X-Sheansuke-UI", token.clone()).send().await), 403, "DNS rebinding: wrong Host, even with the token");
        assert_eq!(status(get("/api/ping", HOST).header("X-Sheansuke-UI", token.clone()).header("Origin", "http://evil.example").send().await), 403, "a page of another site");
        assert_eq!(status(get("/api/ping", HOST).header("X-Sheansuke-UI", token.clone()).header("Sec-Fetch-Site", "cross-site").send().await), 403);
    }

    fn headers_with(token: Option<&str>) -> HeaderMap { let mut h = HeaderMap::new(); if let Some(t) = token { h.insert("x-sheansuke-ui", t.parse().unwrap()); } h }

    #[test]
    fn the_api_needs_the_runs_token_and_only_the_documented_exceptions_do_not() {
        let token = "a".repeat(64);
        let good = headers_with(Some(&token));
        for path in ["/api/chat", "/api/chat/history", "/api/terminals", "/api/terminals/token", "/api/departments/x/explorer", "/api/departments/x/git", "/api/departments/x/git/status", "/api/departments/x/git/diff", "/api/mcp/save"] {
            assert!(api_allowed(path, None, &good, &token), "{path} with the token");
            assert!(!api_allowed(path, None, &headers_with(None), &token), "{path} without it");
            assert!(!api_allowed(path, None, &headers_with(Some("v1")), &token), "{path} with the old fixed header");
            assert!(!api_allowed(path, None, &headers_with(Some(&"b".repeat(64))), &token), "{path} with a wrong token");
        }
        // Event streams cannot set headers: the token goes in the query, and only there.
        assert!(api_allowed("/api/runs/r1/events", Some(&format!("token={token}")), &headers_with(None), &token));
        assert!(!api_allowed("/api/runs/r1/events", None, &good, &token), "events want the query token");
        assert!(!api_allowed("/api/runs/r1/events", Some("token=nope"), &headers_with(None), &token));
        assert!(!api_allowed("/api/runs", Some(&format!("token={token}")), &headers_with(None), &token), "the query token only opens event streams");
        // The terminal socket has its own token (checked in the handler).
        assert!(api_allowed("/api/terminals/t1/socket", Some("token=x"), &headers_with(None), &token));
        assert!(same_secret("abc", "abc") && !same_secret("abc", "abd") && !same_secret("abc", "ab"));
        assert!(WEB_TOKEN.len() >= 16);
    }

    use super::*;
    fn make_app() -> App {
        let root = std::env::temp_dir().join(format!("sheansuke-test-{}", Uuid::new_v4()));
        fs::create_dir(&root).unwrap();
        fs::create_dir(root.join("demo")).unwrap();
        fs::write(root.join("demo/brief.md"), "Brief sintético").unwrap();
        let runs = load_runs(&root).unwrap();
        App { root, runs: Mutex::new(runs) }
    }
    #[test]
    fn old_runs_stay_readable_and_a_run_cut_by_a_restart_is_marked_interrupted() {
        let app = make_app();
        let id = Uuid::new_v4().to_string();
        let folder = app.root.join(".sheansuke/runs").join(&id);
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join("0002.json"), serde_json::to_vec(&json!({"id": id, "mode": "simulated", "phase": "approval", "revision": 2, "analysis": null, "proposal": "old", "detail": "x"})).unwrap()).unwrap();
        let other = Uuid::new_v4().to_string();
        fs::create_dir_all(app.root.join(".sheansuke/runs").join(&other)).unwrap();
        fs::write(app.root.join(".sheansuke/runs").join(&other).join("0001.json"), serde_json::to_vec(&json!({"id": other, "mode": "live", "phase": "claude", "revision": 1, "analysis": null, "proposal": null, "detail": "x"})).unwrap()).unwrap();
        let runs = load_runs(&app.root).unwrap();
        assert_eq!(runs[&id].proposal.as_deref(), Some("old"));
        assert_eq!(runs[&other].phase, Phase::Interrupted);
        fs::remove_dir_all(&app.root).unwrap();
    }
    #[tokio::test]
    async fn a_busy_simulated_chat_can_be_queued_against_and_stopped() {
        let app = make_app();
        fn find(id: &str) -> io::Result<chat_storage::DepartmentAgent> {
            Ok(chat_storage::DepartmentAgent { id: id.into(), department_id: None, name: id.into(), provider: "codex".into(), enabled: true, default_model: None, default_effort: None, instructions: String::new(), folder: String::new(), flow_position: None, is_coordinator: false, runtime: None })
        }
        let body = ChatRequest { references: Vec::new(), conversation: Some("c-busy".into()), agent: "codex".into(), mode: Mode::Simulated, language: Language::En, turns: vec![ChatTurn { role: "user".into(), text: "work [sim:slow]".into() }], effort: None, model: None };
        let message = |text: &str| chat_storage::StoredMessage { agent: "codex".into(), agent_name: "codex".into(), thread: "c-busy".into(), mode: "simulated".into(), role: "user".into(), text: text.into(), model: None, effort: None, flow_id: None, flow_step: None, created_at: None, steer: false, turn_id: None, seq: None, run: None };
        // Without the marker a simulated reply stays instant and nothing is registered.
        assert!(chat_steering::steer_chat(chat_steering::SteerRequest { conversation: "c-busy".into(), agent: "codex".into(), message: message("hola") }).await.unwrap().status == "idle");
        let (result, ()) = tokio::join!(direct_chat_with(&app, body, find), async {
            // Codex cannot take messages mid-turn: the UI is told to queue, and nothing is saved.
            let reply = loop {
                let reply = chat_steering::steer_chat(chat_steering::SteerRequest { conversation: "c-busy".into(), agent: "codex".into(), message: message("y luego esto") }).await.unwrap();
                if reply.status != "idle" { break reply; }
                tokio::time::sleep(Duration::from_millis(20)).await;
            };
            assert_eq!((reply.status, reply.saved), ("unsupported", false));
            assert!(chat_steering::stop("c-busy", "codex"));
        });
        assert_eq!(result.err().map(|(status, text)| (status, text)), Some((StatusCode::CONFLICT, chat_steering::STOPPED.to_owned())));
        assert!(!chat_steering::stop("c-busy", "codex"), "nothing runs any more");
        fs::remove_dir_all(&app.root).unwrap();
    }
    #[tokio::test]
    async fn chat_simulation_and_validation_do_not_run_agents() {
        let app = make_app();
        let turn = || ChatTurn { role: "user".into(), text: "Hola".into() };
        // Enabled lobby agents named after their provider stand in for the app database (no department: no flow or folders).
        fn find(id: &str) -> io::Result<chat_storage::DepartmentAgent> {
            match id {
                "codex" | "claude" => Ok(chat_storage::DepartmentAgent { id: id.into(), department_id: None, name: id.into(), provider: id.into(), enabled: true, default_model: None, default_effort: None, instructions: String::new(), folder: String::new(), flow_position: None, is_coordinator: false, runtime: None }),
                _ => Err(io::Error::other("Agent not found")),
            }
        }
        async fn direct_chat(app: &App, body: ChatRequest) -> Api<ChatReply> { direct_chat_with(app, body, find).await }
        let reply = direct_chat(&app, ChatRequest { references:Vec::new(), conversation:None, agent:"codex".into(), mode:Mode::Simulated, language:Language::Es, turns:vec![turn()], effort:None, model:None }).await.unwrap();
        assert!(reply.text.contains("Simulación"));
        assert!(reply.usage.is_none(), "a simulation reports no usage: it never calls a provider");
        let english = direct_chat(&app, ChatRequest { references:Vec::new(), conversation:None, agent:"claude".into(), mode:Mode::Simulated, language:Language::En, turns:vec![turn()], effort:None, model:None }).await.unwrap();
        assert!(english.text.contains("Simulation"));
        assert!(direct_chat(&app, ChatRequest { references:Vec::new(), conversation:None, agent:"otro".into(), mode:Mode::Simulated, language:Language::Es, turns:vec![turn()], effort:None, model:None }).await.is_err());
        assert!(direct_chat(&app, ChatRequest { references:Vec::new(), conversation:None, agent:"codex".into(), mode:Mode::Simulated, language:Language::Es, turns:vec![turn()], effort:None, model:Some("--dangerously-bypass".into()) }).await.is_err());
        assert!(direct_chat(&app, ChatRequest { references:Vec::new(), conversation:None, agent:"codex".into(), mode:Mode::Simulated, language:Language::Es, turns:vec![turn()], effort:None, model:Some("model-1".into()) }).await.is_ok());
        assert!(direct_chat(&app, ChatRequest { references:Vec::new(), conversation:None, agent:"claude".into(), mode:Mode::Simulated, language:Language::En, turns:vec![turn()], model:Some("sonnet".into()), effort:Some("ultra".into()) }).await.is_err());
        assert!(direct_chat(&app, ChatRequest { references:Vec::new(), conversation:None, agent:"codex".into(), mode:Mode::Simulated, language:Language::En, turns:vec![turn()], model:None, effort:Some("high".into()) }).await.is_err());
        assert!(direct_chat(&app, ChatRequest { references:Vec::new(), conversation:None, agent:"codex".into(), mode:Mode::Simulated, language:Language::En, turns:vec![turn()], model:Some("model-1".into()), effort:Some("high".into()) }).await.is_ok());
        assert!(!app.root.join(".sheansuke/chat").exists());
        fs::remove_dir_all(&app.root).unwrap();
    }
    #[tokio::test]
    #[ignore = "Requires installed clients; queries metadata without inference"]
    async fn live_client_model_catalogs() {
        for agent in ["codex", "claude"] {
            let models = list_models(agent).await.unwrap();
            assert!(!models.is_empty(), "{agent} returned an empty catalog");
            assert!(models.iter().all(|m| valid_model(&m.id)));
        }
    }
    #[test]
    fn model_catalog_respects_provider_capabilities() {
        let codex = parse_model_choices("codex", vec![json!({"model":"model-1","displayName":"Model 1","supportedReasoningEfforts":[{"reasoningEffort":"low"},{"reasoningEffort":"high"},{"reasoningEffort":"unsafe-value"}]}), json!({"model":"hidden","hidden":true})]);
        assert_eq!(codex.len(), 1);
        assert_eq!(codex[0].efforts, vec!["low", "high"]);
        let claude = parse_model_choices("claude", vec![json!({"value":"sonnet","displayName":"Sonnet","supportedEffortLevels":["medium","max","ultra"]}),json!({"value":"haiku","displayName":"Haiku"})]);
        assert_eq!(claude[0].efforts, vec!["medium", "max"]);
        assert!(claude[1].efforts.is_empty());
    }
    #[test]
    fn legacy_runs_keep_spanish_default() {
        let run: Run = serde_json::from_value(json!({"id":"test", "mode":"simulated", "phase":"approval", "revision":1, "analysis":null, "proposal":"old proposal", "detail":"existing"})).unwrap();
        assert_eq!(run.language, Language::Es);
        assert_eq!(run.proposal.as_deref(), Some("old proposal"));
    }
    #[test]
    fn model_names_are_validated() {
        assert!(valid_model("sonnet[1m]"));
        assert!(!valid_model("--model=other"));
    }
}
