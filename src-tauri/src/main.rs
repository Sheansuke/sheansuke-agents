#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
use std::fs;
use tauri::Manager;

mod engine {
    include!("../../src/main.rs");

    pub async fn models(agent: &str) -> Result<Vec<ModelChoice>, String> { require_provider(agent).map_err(|(_,m)|m)?; list_models(agent).await }
    pub async fn usage(agent: &str) -> Result<serde_json::Value, String> { require_provider(agent).map_err(|(_,m)|m)?; serde_json::to_value(provider_usage(agent).await?).map_err(|e| e.to_string()) }
    pub fn providers() -> Result<serde_json::Value,String> { serde_json::to_value(chat_storage::list_providers().map_err(|e|e.to_string())?).map_err(|e|e.to_string()) }
    pub fn update_provider(body:serde_json::Value) -> Result<(),String> { let settings=serde_json::from_value(body).map_err(|_|"Invalid provider settings".to_owned())?;chat_storage::update_provider(settings).map_err(|e|e.to_string()) }
    pub fn update_agent(id:String,body:serde_json::Value) -> Result<serde_json::Value,String> {
        let update=serde_json::from_value(body).map_err(|_|"Configuración inválida".to_string())?;
        serde_json::to_value(chat_storage::update_agent(&id,update).map_err(|e|e.to_string())?).map_err(|e|e.to_string())
    }
    pub fn set_agent_instructions(id:String,instructions:String) -> Result<serde_json::Value,String> { serde_json::to_value(chat_storage::set_agent_instructions(&id,&instructions).map_err(|e|e.to_string())?).map_err(|e|e.to_string()) }
    fn skills_json(r:io::Result<skill_store::AgentSkills>) -> Result<serde_json::Value,String> { serde_json::to_value(r.map_err(|e|e.to_string())?).map_err(|e|e.to_string()) }
    fn skill_input(name:String,description:String,body:String) -> skill_store::SkillInput { skill_store::SkillInput{name,description,body} }
    pub fn agent_skills(id:String) -> Result<serde_json::Value,String> { skills_json(skill_store::agent_skills(&id)) }
    pub fn create_agent_skill(id:String,name:String,description:String,body:String) -> Result<serde_json::Value,String> { skills_json(skill_store::create_skill(&id,&skill_input(name,description,body))) }
    pub fn update_agent_skill(id:String,current:String,name:String,description:String,body:String) -> Result<serde_json::Value,String> { skills_json(skill_store::update_skill(&id,&current,&skill_input(name,description,body))) }
    pub fn delete_agent_skill(id:String,name:String) -> Result<serde_json::Value,String> { skills_json(skill_store::delete_skill(&id,&name)) }
    pub fn switch_agent_skill(id:String,origin:String,name:String,enabled:bool) -> Result<serde_json::Value,String> { skills_json(skill_store::set_skill_enabled(&id,&origin,&name,enabled)) }
    pub fn copy_agent_skill(id:String,name:String,target_agent_id:String) -> Result<serde_json::Value,String> { skills_json(skill_store::copy_skill(&id,&name,&target_agent_id)) }
    pub fn agent_deletion_action(action:String,id:String) -> Result<serde_json::Value,String> { deletion_action(&action,&id) }
    pub fn agents() -> Result<serde_json::Value,String> { serde_json::to_value(chat_storage::list_agents().map_err(|e|e.to_string())?).map_err(|e|e.to_string()) }
    pub fn add_agent(name:String,provider:String,department_id:Option<String>) -> Result<serde_json::Value,String> { serde_json::to_value(chat_storage::add_agent(&name,&provider,department_id.as_deref()).map_err(|e|e.to_string())?).map_err(|e|e.to_string()) }
    pub fn move_agent(id:String,department_id:Option<String>) -> Result<serde_json::Value,String> { if flow_store::agent_in_unfinished_flow(&id).unwrap_or(false) { return Err("flow.locked".into()); } serde_json::to_value(chat_storage::move_agent(&id,department_id.as_deref()).map_err(|e|e.to_string())?).map_err(|e|e.to_string()) }
    pub fn duplicate_agent(id:String,department_id:Option<String>,name:Option<String>) -> Result<serde_json::Value,String> { serde_json::to_value(chat_storage::duplicate_agent(&id,department_id.as_deref(),name.as_deref()).map_err(|e|e.to_string())?).map_err(|e|e.to_string()) }
    pub fn departments() -> Result<serde_json::Value,String> { serde_json::to_value(chat_storage::list_departments().map_err(|e|e.to_string())?).map_err(|e|e.to_string()) }
    pub fn create_department(name:String) -> Result<serde_json::Value,String> { serde_json::to_value(chat_storage::create_department(&name).map_err(|e|e.to_string())?).map_err(|e|e.to_string()) }
    pub fn rename_department(id:String,name:String) -> Result<serde_json::Value,String> { serde_json::to_value(chat_storage::rename_department(&id,&name).map_err(|e|e.to_string())?).map_err(|e|e.to_string()) }
    pub fn open_department_folder(id:String) -> Result<(),String> { chat_storage::open_department_folder(&id).map_err(|e|e.to_string()) }
    pub fn open_agent_folder(id:String) -> Result<(),String> { chat_storage::open_agent_folder(&id).map_err(|e|e.to_string()) }
    /// `department` true: the id is a department's (its .agents\skills); otherwise an agent's.
    fn owner(id:&str, department:bool) -> skill_store::Owner<'_> { if department { skill_store::Owner::Department(id) } else { skill_store::Owner::Agent(id) } }
    pub fn preview_skill_import(id:&str,department:bool,zip:&[u8]) -> Result<serde_json::Value,String> { serde_json::to_value(skill_import::preview(owner(id,department),zip).map_err(|e|e.to_string())?).map_err(|e|e.to_string()) }
    pub fn commit_skill_import(id:String,department:bool,token:String,choices:serde_json::Value) -> Result<serde_json::Value,String> {
        let choices:Vec<skill_import::ImportChoice>=serde_json::from_value(choices).map_err(|_|"skill.importInvalid".to_owned())?;
        serde_json::to_value(skill_import::commit(owner(&id,department),&token,&choices).map_err(|e|e.to_string())?).map_err(|e|e.to_string())
    }
    pub fn promote_agent_skill(id:String,name:String) -> Result<serde_json::Value,String> { skills_json(skill_store::promote_skill(&id,&name)) }
    pub fn department_skills(id:String) -> Result<serde_json::Value,String> { skills_json(skill_store::department_skills(&id)) }
    pub fn create_department_skill(id:String,name:String,description:String,body:String) -> Result<serde_json::Value,String> { skills_json(skill_store::create_skill_of(owner(&id,true),&skill_input(name,description,body))) }
    pub fn update_department_skill(id:String,current:String,name:String,description:String,body:String) -> Result<serde_json::Value,String> { skills_json(skill_store::update_skill_of(owner(&id,true),&current,&skill_input(name,description,body))) }
    pub fn delete_department_skill(id:String,name:String) -> Result<serde_json::Value,String> { skills_json(skill_store::delete_skill_of(owner(&id,true),&name)) }
    pub fn copy_department_skill(id:String,name:String,target_agent_id:String) -> Result<serde_json::Value,String> { skills_json(skill_store::copy_department_skill(&id,&name,&target_agent_id)) }
    pub fn cancel_skill_import(token:String) -> Result<(),String> { skill_import::cancel(&token).map_err(|e|e.to_string()) }
    pub fn department_folders(department_id:String) -> Result<serde_json::Value,String> { serde_json::to_value(chat_storage::list_department_folders(&department_id).map_err(|e|e.to_string())?).map_err(|e|e.to_string()) }
    pub fn add_department_folder(department_id:String,path:String,confirm_broad:bool) -> Result<serde_json::Value,String> { serde_json::to_value(chat_storage::add_department_folder(&department_id,&path,confirm_broad).map_err(|e|e.to_string())?).map_err(|e|e.to_string()) }
    pub fn remove_department_folder(department_id:String,folder_id:String) -> Result<(),String> { chat_storage::remove_department_folder(&department_id,&folder_id).map_err(|e|e.to_string()) }
    pub fn department_references(department_id:String,query:String) -> Result<serde_json::Value,String> {
        if query.chars().count()>chat_refs::MAX_REF_CHARS { return Ok(serde_json::json!([])); }
        let roots=chat_refs::department_roots(&department_id).map_err(|_|"refs.departmentNotFound".to_owned())?;
        serde_json::to_value(chat_refs::suggest(&roots,&query)).map_err(|e|e.to_string())
    }
    pub fn check_department_references(department_id:String,refs:Vec<String>) -> Result<serde_json::Value,String> {
        if refs.len()>chat_refs::MAX_CHECKS { return Err("refs.tooMany".to_owned()); }
        let roots=chat_refs::department_roots(&department_id).map_err(|_|"refs.departmentNotFound".to_owned())?;
        serde_json::to_value(refs.iter().map(|r|chat_refs::resolve(&roots,r)).collect::<Vec<_>>()).map_err(|e|e.to_string())
    }
    pub fn active_department() -> Result<String,String> { chat_storage::active_department().map_err(|e|e.to_string()) }
    pub fn set_active_department(department_id:String) -> Result<String,String> { chat_storage::set_active_department(&department_id).map_err(|e|e.to_string()) }
    pub fn conversations() -> Result<serde_json::Value,String> { serde_json::to_value(chat_storage::list_conversations().map_err(|e|e.to_string())?).map_err(|e|e.to_string()) }
    pub fn create_conversation(kind:String,agent:Option<String>,title:String) -> Result<serde_json::Value,String> { serde_json::to_value(chat_storage::create_conversation(&kind,agent.as_deref(),&title).map_err(|e|e.to_string())?).map_err(|e|e.to_string()) }
    pub fn history() -> Result<serde_json::Value,String> { serde_json::to_value(chat_storage::messages().map_err(|e|e.to_string())?).map_err(|e|e.to_string()) }
    pub fn save_message(body:serde_json::Value) -> Result<(),String> { let message=serde_json::from_value(body).map_err(|e|format!("Invalid message: {e}"))?; chat_storage::save_message(message).map_err(|e|e.to_string()) }
    pub async fn app_mcp(action:String,body:serde_json::Value) -> Result<serde_json::Value,String> { app_mcp::action(&action,body).await }
    /// Ordered flows (phase D.1): same actions as POST /api/flow/{action} (state, setOrder, start, stop, retry, skip, openReference).
    pub async fn agent_flow(action:String,body:serde_json::Value) -> Result<serde_json::Value,String> { flow_action(&action,body).await.map_err(|(_,m)|m) }
    pub fn file_approvals(department_id:String) -> Result<serde_json::Value,String> { serde_json::to_value(file_gate::pending(&department_id)).map_err(|e|e.to_string()) }
    pub fn decide_file_approval(id:String,approve:bool) -> Result<(),String> { file_gate::decide(&id,approve) }
    pub fn file_activity(department_id:String,agent:Option<String>) -> Result<serde_json::Value,String> { serde_json::to_value(file_gate::activity(&department_id,agent.as_deref().filter(|a|!a.is_empty()))?).map_err(|e|e.to_string()) }
    pub fn restore_file(department_id:String,entry_id:String) -> Result<serde_json::Value,String> { serde_json::to_value(file_gate::restore(&department_id,&entry_id)?).map_err(|e|e.to_string()) }
    pub struct Desktop(Shared, fs::File);
    impl Desktop {
        pub fn new(root: PathBuf) -> io::Result<Self> {
            let lock = fs::OpenOptions::new().write(true).create(true).open(root.join("engine.lock"))?;
            lock.try_lock().map_err(|_| io::Error::other("La aplicación ya está abierta."))?;
            chat_storage::initialize()?;
            let loaded = load_runs(&root)?;
            Ok(Self(Arc::new(App { root, runs: Mutex::new(loaded) }), lock))
        }
        pub async fn list(&self) -> serde_json::Value {
            serde_json::to_value(runs(State(self.0.clone())).await.0).unwrap()
        }
        pub async fn chat(&self, body: serde_json::Value) -> Result<serde_json::Value, String> {
            let request: ChatRequest = serde_json::from_value(body).map_err(|_| "Solicitud de chat inválida".to_string())?;
            let reply = direct_chat(&self.0, request).await.map_err(|(_, msg)| msg)?;
            serde_json::to_value(reply).map_err(|e| e.to_string())
        }
    }
}
#[tauri::command]
fn provider_settings() -> Result<serde_json::Value,String> { engine::providers() }
#[tauri::command]
fn update_provider_settings(body:serde_json::Value) -> Result<(),String> { engine::update_provider(body) }
#[tauri::command]
fn set_agent_instructions(id:String,instructions:String) -> Result<serde_json::Value,String> { engine::set_agent_instructions(id,instructions) }
#[tauri::command]
fn agent_skills(id:String) -> Result<serde_json::Value,String> { engine::agent_skills(id) }
#[tauri::command]
fn create_agent_skill(id:String,name:String,description:String,body:String) -> Result<serde_json::Value,String> { engine::create_agent_skill(id,name,description,body) }
#[tauri::command]
fn update_agent_skill(id:String,current:String,name:String,description:String,body:String) -> Result<serde_json::Value,String> { engine::update_agent_skill(id,current,name,description,body) }
#[tauri::command]
fn delete_agent_skill(id:String,name:String) -> Result<serde_json::Value,String> { engine::delete_agent_skill(id,name) }
#[tauri::command]
fn switch_agent_skill(id:String,origin:String,name:String,enabled:bool) -> Result<serde_json::Value,String> { engine::switch_agent_skill(id,origin,name,enabled) }
#[tauri::command]
fn copy_agent_skill(id:String,name:String,target_agent_id:String) -> Result<serde_json::Value,String> { engine::copy_agent_skill(id,name,target_agent_id) }
/// The zip travels as the raw request body (no JSON number arrays); the owner comes in the "agent-id" or the
/// "department-id" header.
#[tauri::command]
async fn preview_skill_import(request:tauri::ipc::Request<'_>) -> Result<serde_json::Value,String> {
    let tauri::ipc::InvokeBody::Raw(zip)=request.body() else { return Err("skill.zipInvalid".into()) };
    let header=|name:&str| request.headers().get(name).and_then(|v|v.to_str().ok()).map(str::to_owned);
    let (id,department)=match (header("agent-id"),header("department-id")) { (Some(id),_) => (id,false), (None,Some(id)) => (id,true), _ => return Err("skill.agentNotFound".into()) };
    let zip=zip.clone();
    tauri::async_runtime::spawn_blocking(move || engine::preview_skill_import(&id,department,&zip)).await.map_err(|e|e.to_string())?
}
#[tauri::command]
fn commit_skill_import(id:String,token:String,choices:serde_json::Value,department:Option<bool>) -> Result<serde_json::Value,String> { engine::commit_skill_import(id,department.unwrap_or(false),token,choices) }
#[tauri::command]
fn promote_agent_skill(id:String,name:String) -> Result<serde_json::Value,String> { engine::promote_agent_skill(id,name) }
#[tauri::command]
fn department_skills(id:String) -> Result<serde_json::Value,String> { engine::department_skills(id) }
#[tauri::command]
fn create_department_skill(id:String,name:String,description:String,body:String) -> Result<serde_json::Value,String> { engine::create_department_skill(id,name,description,body) }
#[tauri::command]
fn update_department_skill(id:String,current:String,name:String,description:String,body:String) -> Result<serde_json::Value,String> { engine::update_department_skill(id,current,name,description,body) }
#[tauri::command]
fn delete_department_skill(id:String,name:String) -> Result<serde_json::Value,String> { engine::delete_department_skill(id,name) }
#[tauri::command]
fn copy_department_skill(id:String,name:String,target_agent_id:String) -> Result<serde_json::Value,String> { engine::copy_department_skill(id,name,target_agent_id) }
#[tauri::command]
fn cancel_skill_import(token:String) -> Result<(),String> { engine::cancel_skill_import(token) }
#[tauri::command]
fn open_agent_folder(id:String) -> Result<(),String> { engine::open_agent_folder(id) }
#[tauri::command]
fn update_department_agent(id:String,body:serde_json::Value) -> Result<serde_json::Value,String> { engine::update_agent(id,body) }
#[tauri::command]
fn department_agents() -> Result<serde_json::Value,String> { engine::agents() }
#[tauri::command]
fn add_department_agent(name:String,provider:String,department_id:Option<String>) -> Result<serde_json::Value,String> { engine::add_agent(name,provider,department_id) }
#[tauri::command]
fn move_department_agent(id:String,department_id:Option<String>) -> Result<serde_json::Value,String> { engine::move_agent(id,department_id) }
#[tauri::command]
fn duplicate_department_agent(id:String,department_id:Option<String>,name:Option<String>) -> Result<serde_json::Value,String> { engine::duplicate_agent(id,department_id,name) }
/// Permanent deletion of agents and their trash (phase E): action preview | delete | list | restore | openTrash.
#[tauri::command]
async fn agent_deletion(action:String,id:String) -> Result<serde_json::Value,String> { tauri::async_runtime::spawn_blocking(move||engine::agent_deletion_action(action,id)).await.map_err(|e|e.to_string())? }
#[tauri::command]
fn departments() -> Result<serde_json::Value,String> { engine::departments() }
#[tauri::command]
fn create_department(name:String) -> Result<serde_json::Value,String> { engine::create_department(name) }
#[tauri::command]
fn rename_department(id:String,name:String) -> Result<serde_json::Value,String> { engine::rename_department(id,name) }
#[tauri::command]
fn open_department_folder(id:String) -> Result<(),String> { engine::open_department_folder(id) }
#[tauri::command]
async fn department_references(department_id:String,query:String) -> Result<serde_json::Value,String> { tauri::async_runtime::spawn_blocking(move||engine::department_references(department_id,query)).await.map_err(|e|e.to_string())? }
#[tauri::command]
async fn check_department_references(department_id:String,refs:Vec<String>) -> Result<serde_json::Value,String> { tauri::async_runtime::spawn_blocking(move||engine::check_department_references(department_id,refs)).await.map_err(|e|e.to_string())? }
/// App MCP servers (phase C.3): same actions as POST /api/mcp/{action}.
#[tauri::command]
async fn app_mcp(action:String,body:serde_json::Value) -> Result<serde_json::Value,String> { engine::app_mcp(action,body).await }
#[tauri::command]
fn file_approvals(department_id:String) -> Result<serde_json::Value,String> { engine::file_approvals(department_id) }
#[tauri::command]
fn decide_file_approval(id:String,approve:bool) -> Result<(),String> { engine::decide_file_approval(id,approve) }
#[tauri::command]
async fn file_activity(department_id:String,agent:Option<String>) -> Result<serde_json::Value,String> { tauri::async_runtime::spawn_blocking(move||engine::file_activity(department_id,agent)).await.map_err(|e|e.to_string())? }
#[tauri::command]
async fn restore_file(department_id:String,entry_id:String) -> Result<serde_json::Value,String> { tauri::async_runtime::spawn_blocking(move||engine::restore_file(department_id,entry_id)).await.map_err(|e|e.to_string())? }
#[tauri::command]
fn department_folders(department_id:String) -> Result<serde_json::Value,String> { engine::department_folders(department_id) }
#[tauri::command]
fn add_department_folder(department_id:String,path:String,confirm_broad:Option<bool>) -> Result<serde_json::Value,String> { engine::add_department_folder(department_id,path,confirm_broad.unwrap_or(false)) }
#[tauri::command]
fn remove_department_folder(department_id:String,folder_id:String) -> Result<(),String> { engine::remove_department_folder(department_id,folder_id) }
#[tauri::command]
fn active_department() -> Result<String,String> { engine::active_department() }
#[tauri::command]
fn set_active_department(department_id:String) -> Result<String,String> { engine::set_active_department(department_id) }
#[tauri::command]
fn chat_conversations() -> Result<serde_json::Value,String> { engine::conversations() }
#[tauri::command]
fn create_chat_conversation(kind:String,agent:Option<String>,title:String) -> Result<serde_json::Value,String> { engine::create_conversation(kind,agent,title) }
#[tauri::command]
fn chat_history() -> Result<serde_json::Value,String> { engine::history() }
#[tauri::command]
fn save_chat_message(body:serde_json::Value) -> Result<(),String> { engine::save_message(body) }
#[tauri::command]
async fn list_runs(app: tauri::State<'_, engine::Desktop>) -> Result<serde_json::Value, String> { Ok(app.list().await) }
#[tauri::command]
async fn agent_flow(action: String, body: serde_json::Value) -> Result<serde_json::Value, String> { engine::agent_flow(action, body).await }
#[tauri::command]
async fn chat_agent(app: tauri::State<'_, engine::Desktop>, body: serde_json::Value) -> Result<serde_json::Value, String> { app.chat(body).await }
#[tauri::command]
async fn models_for_agent(agent: String) -> Result<serde_json::Value, String> { serde_json::to_value(engine::models(&agent).await?).map_err(|e| e.to_string()) }
#[tauri::command]
async fn usage_for_agent(agent: String) -> Result<serde_json::Value, String> { engine::usage(&agent).await }
fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_notification::init())
        .setup(|app| {
            let root = app.path().app_local_data_dir()?;
            fs::create_dir_all(root.join("demo"))?;
            let resource = app.path().resource_dir()?.join("demo");
            for name in ["brief.md", "mcp.mjs"] {
                let target = root.join("demo").join(name);
                if !target.exists() { fs::copy(resource.join(name), target)?; }
            }
            app.manage(engine::Desktop::new(root)?);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![agent_deletion, app_mcp, provider_settings, update_provider_settings, update_department_agent, set_agent_instructions, agent_skills, create_agent_skill, update_agent_skill, delete_agent_skill, switch_agent_skill, copy_agent_skill, promote_agent_skill, department_skills, create_department_skill, update_department_skill, delete_department_skill, copy_department_skill, preview_skill_import, commit_skill_import, cancel_skill_import, open_agent_folder, department_agents, add_department_agent, move_department_agent, duplicate_department_agent, departments, create_department, rename_department, open_department_folder, department_folders, department_references, check_department_references, file_approvals, decide_file_approval, file_activity, restore_file, add_department_folder, remove_department_folder, active_department, set_active_department, chat_conversations, create_chat_conversation, chat_history, save_chat_message, list_runs, agent_flow, chat_agent, models_for_agent, usage_for_agent])
        .run(tauri::generate_context!())
        .expect("No se pudo iniciar Sheansuke Agents");
}
