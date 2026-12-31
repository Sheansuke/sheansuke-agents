#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
use std::fs;
use tauri::Manager;

mod background;
mod updater;
#[cfg(all(windows, feature = "store-distribution"))]
#[path = "../../modules/app-updates/store.rs"]
mod store_rules;
#[cfg(all(windows, feature = "store-distribution"))]
mod store_update;

mod engine {
    include!("../../src/main.rs");

    pub fn set_ollama_settings(enabled:bool,platform:String) -> Result<(),String> { chat_storage::set_ollama_settings(enabled,&platform).map_err(|e|e.to_string()) }
    pub async fn ollama_models() -> serde_json::Value { ollama_models_json().await }
    pub async fn ollama_model_tools(model:String) -> serde_json::Value { ollama_tools_json(&model).await }
    pub async fn models(agent: &str) -> Result<Vec<ModelChoice>, String> { require_provider(agent).map_err(|(_,m)|m)?; list_models(agent).await }
    pub async fn usage(agent: &str) -> Result<serde_json::Value, String> { require_provider(agent).map_err(|(_,m)|m)?; serde_json::to_value(provider_usage(agent).await?).map_err(|e| e.to_string()) }
    pub fn dashboard_runs() -> Result<serde_json::Value,String> { dashboard_activity::activity().map_err(|e|e.to_string()) }
    pub fn dashboard_outcomes(days:Option<i64>,department:Option<String>) -> Result<serde_json::Value,String> { dashboard_outcomes::outcomes(days,department).map_err(|e|e.to_string()) }
    pub fn dashboard_outcome_tasks(days:Option<i64>,department:Option<String>,filter:String,offset:usize,limit:usize) -> Result<serde_json::Value,String> { dashboard_outcomes::tasks(days,department,&filter,offset,limit).map_err(|e|e.to_string()) }
    pub fn dashboard_outcome_group(flow:String,label:Option<String>) -> Result<(),String> { dashboard_outcomes::set_group(&flow,label.as_deref()).map_err(|e|e.to_string()) }
    pub fn providers() -> Result<serde_json::Value,String> { serde_json::to_value(chat_storage::list_providers().map_err(|e|e.to_string())?).map_err(|e|e.to_string()) }
    pub fn update_provider(body:serde_json::Value) -> Result<(),String> { let settings=serde_json::from_value(body).map_err(|_|"Invalid provider settings".to_owned())?;chat_storage::update_provider(settings).map_err(|e|e.to_string()) }
    pub fn update_agent(id:String,body:serde_json::Value) -> Result<serde_json::Value,String> {
        let update=serde_json::from_value(body).map_err(|_|"Configuración inválida".to_string())?;
        serde_json::to_value(chat_storage::update_agent(&id,update).map_err(|e|e.to_string())?).map_err(|e|e.to_string())
    }
    pub fn set_agent_instructions(id:String,instructions:String) -> Result<serde_json::Value,String> { serde_json::to_value(chat_storage::set_agent_instructions(&id,&instructions).map_err(|e|e.to_string())?).map_err(|e|e.to_string()) }
    fn guardrails_json(r:io::Result<guardrail_store::Guardrails>) -> Result<serde_json::Value,String> { serde_json::to_value(r.map_err(|e|e.to_string())?).map_err(|e|e.to_string()) }
    fn guardrail_scope<'a>(department:bool,id:&'a str) -> guardrail_store::Scope<'a> { if department { guardrail_store::Scope::Department(id) } else { guardrail_store::Scope::Agent(id) } }
    pub fn guardrails(department:bool,id:String) -> Result<serde_json::Value,String> { guardrails_json(guardrail_store::view(guardrail_scope(department,&id))) }
    pub fn set_guardrails(department:bool,id:String,body:serde_json::Value) -> Result<serde_json::Value,String> {
        let input:guardrail_store::RulesInput=serde_json::from_value(body).map_err(|_|"guardrail.invalid".to_owned())?;
        guardrails_json(guardrail_store::save(guardrail_scope(department,&id),&input.rules))
    }
    fn skills_json(r:io::Result<skill_store::AgentSkills>) -> Result<serde_json::Value,String> { serde_json::to_value(r.map_err(|e|e.to_string())?).map_err(|e|e.to_string()) }
    fn skill_input(name:String,description:String,body:String) -> skill_store::SkillInput { skill_store::SkillInput{name,description,body} }
    pub fn skills_budget() -> Result<serde_json::Value,String> { serde_json::to_value(skill_store::skills_budget_setting()).map_err(|e|e.to_string()) }
    pub fn set_skills_budget(budget:Option<usize>) -> Result<serde_json::Value,String> { serde_json::to_value(skill_store::set_skills_budget(budget).map_err(|e|e.to_string())?).map_err(|e|e.to_string()) }
    pub fn agent_skills(id:String) -> Result<serde_json::Value,String> { skills_json(skill_store::agent_skills(&id)) }
    pub fn create_agent_skill(id:String,name:String,description:String,body:String) -> Result<serde_json::Value,String> { skills_json(skill_store::create_skill(&id,&skill_input(name,description,body))) }
    pub fn update_agent_skill(id:String,current:String,name:String,description:String,body:String) -> Result<serde_json::Value,String> { skills_json(skill_store::update_skill(&id,&current,&skill_input(name,description,body))) }
    pub fn delete_agent_skill(id:String,name:String) -> Result<serde_json::Value,String> { skills_json(skill_store::delete_skill(&id,&name)) }
    pub fn switch_agent_skill(id:String,origin:String,name:String,enabled:bool) -> Result<serde_json::Value,String> { skills_json(skill_store::set_skill_enabled(&id,&origin,&name,enabled)) }
    pub fn copy_agent_skill(id:String,name:String,target_agent_id:String) -> Result<serde_json::Value,String> { skills_json(skill_store::copy_skill(&id,&name,&target_agent_id)) }
    pub fn agent_deletion_action(action:String,id:String) -> Result<serde_json::Value,String> { deletion_action(&action,&id) }
    pub fn chat_trash_command(action:String,id:String) -> Result<serde_json::Value,String> { chat_trash_action(&action,&id) }
    pub fn agents() -> Result<serde_json::Value,String> { serde_json::to_value(chat_storage::list_agents().map_err(|e|e.to_string())?).map_err(|e|e.to_string()) }
    pub fn add_agent(name:String,provider:String,department_id:Option<String>,runtime:Option<String>,model:Option<String>) -> Result<serde_json::Value,String> { serde_json::to_value(chat_storage::add_agent_runtime(&name,&provider,runtime.as_deref(),model.as_deref(),department_id.as_deref()).map_err(|e|e.to_string())?).map_err(|e|e.to_string()) }
    pub fn move_agent(id:String,department_id:Option<String>) -> Result<serde_json::Value,String> { if flow_store::agent_in_unfinished_flow(&id).unwrap_or(false) { return Err("flow.locked".into()); } serde_json::to_value(chat_storage::move_agent(&id,department_id.as_deref()).map_err(|e|e.to_string())?).map_err(|e|e.to_string()) }
    pub fn duplicate_agent(id:String,department_id:Option<String>,name:Option<String>) -> Result<serde_json::Value,String> { serde_json::to_value(chat_storage::duplicate_agent(&id,department_id.as_deref(),name.as_deref()).map_err(|e|e.to_string())?).map_err(|e|e.to_string()) }
    pub fn departments() -> Result<serde_json::Value,String> { serde_json::to_value(chat_storage::list_departments().map_err(|e|e.to_string())?).map_err(|e|e.to_string()) }
    pub fn department_delete_preview(id:String) -> Result<serde_json::Value,String> { serde_json::to_value(department_deletion::preview(&id).map_err(|e|e.to_string())?).map_err(|e|e.to_string()) }
    pub fn delete_department(id:String,mode:String) -> Result<String,String> { department_deletion::delete(&id,&mode).map_err(|e|e.to_string()) }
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
    pub fn remove_department_folder(department_id:String,folder_id:String) -> Result<(),String> { remove_folder_checked(&department_id,&folder_id).map_err(|e|e.to_string()) }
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
    fn explorer_roots_owned(id:&str) -> Result<Vec<chat_refs::Root>,String> { chat_refs::department_roots(id).map_err(|_|"explorer.departmentNotFound".to_owned()) }
    pub fn explorer_list(department_id:String,path:String) -> Result<serde_json::Value,String> {
        if path.chars().count()>chat_refs::MAX_REF_CHARS { return Err("explorer.notFound".into()); }
        let listing=file_explorer::list(&explorer_roots_owned(&department_id)?,&path).map_err(str::to_owned)?;
        serde_json::to_value(listing).map_err(|e|e.to_string())
    }
    pub fn explorer_preview(department_id:String,path:String) -> Result<serde_json::Value,String> {
        if path.chars().count()>chat_refs::MAX_REF_CHARS { return Err("explorer.notFound".into()); }
        let preview=file_explorer::preview(&explorer_roots_owned(&department_id)?,&path).map_err(str::to_owned)?;
        serde_json::to_value(preview).map_err(|e|e.to_string())
    }
    pub fn explorer_open(department_id:String,path:String,target:String) -> Result<(),String> {
        if path.chars().count()>chat_refs::MAX_REF_CHARS { return Err("explorer.notFound".into()); }
        let target:file_explorer::Target=serde_json::from_value(serde_json::Value::String(target)).map_err(|_|"explorer.openFailed".to_owned())?;
        file_explorer::open(&explorer_roots_owned(&department_id)?,&path,target).map_err(str::to_owned)
    }
    pub fn explorer_delete(department_id:String,path:String) -> Result<serde_json::Value,String> {
        if path.chars().count()>chat_refs::MAX_REF_CHARS { return Err("explorer.notFound".into()); }
        let entry=file_explorer::delete(&explorer_roots_owned(&department_id)?,&department_id,&path)?;
        Ok(serde_json::json!({"deleted":true,"entryId":entry}))
    }
    fn git_json<T:serde::Serialize>(value:Result<T,git_review::Problem>) -> Result<serde_json::Value,String> {
        match value { Ok(v) => serde_json::to_value(v).map_err(|e|e.to_string()), Err(p) => Err(serde_json::to_string(&p).unwrap_or_else(|_|"git.failed".to_owned())) }
    }
    pub fn task_delivery(department:String,task:String,request:serde_json::Value)->Result<serde_json::Value,String> {
        let request=serde_json::from_value(request).map_err(|_|"delivery.invalid".to_owned())?;
        delivery_store::run(&department,&task,request)
    }
    pub fn git_overview(department_id:String) -> Result<serde_json::Value,String> {
        git_json(chat_refs::department_roots(&department_id).map_err(|_|git_review::Problem::department_missing()).map(|roots|git_review::overview(&roots)))
    }
    pub fn git_status(department_id:String,repo:String) -> Result<serde_json::Value,String> {
        if repo.chars().count()>chat_refs::MAX_REF_CHARS { return git_json::<()>(Err(git_review::Problem::new("repoNotFound"))); }
        git_json(chat_refs::department_roots(&department_id).map_err(|_|git_review::Problem::department_missing()).and_then(|roots|git_review::detail(&roots,&repo)))
    }
    pub fn git_diff(department_id:String,repo:String,side:String,path:String) -> Result<serde_json::Value,String> {
        if repo.chars().count()>chat_refs::MAX_REF_CHARS { return git_json::<()>(Err(git_review::Problem::new("repoNotFound"))); }
        git_json(chat_refs::department_roots(&department_id).map_err(|_|git_review::Problem::department_missing()).and_then(|roots|git_review::diff(&roots,&repo,&side,&path)))
    }
    pub fn git_create_worktree(department_id:String,repo:String,name:String,branch:String,base_branch:String) -> Result<serde_json::Value,String> {
        if repo.chars().count()>chat_refs::MAX_REF_CHARS { return git_json::<()>(Err(git_review::Problem::new("repoNotFound"))); }
        let department=chat_storage::department_folder(&department_id).map_err(|_|"git.departmentNotFound".to_owned())?;
        git_json(chat_refs::department_roots(&department_id).map_err(|_|git_review::Problem::department_missing()).and_then(|roots|git_review::create_worktree(&roots,&department,&repo,&name,&branch,&base_branch)))
    }
    pub fn explorer_editors() -> Result<serde_json::Value,String> { serde_json::to_value(file_explorer::editors()).map_err(|e|e.to_string()) }
    pub fn active_department() -> Result<String,String> { chat_storage::active_department().map_err(|e|e.to_string()) }
    pub fn set_active_department(department_id:String) -> Result<String,String> { chat_storage::set_active_department(&department_id).map_err(|e|e.to_string()) }
    pub fn conversations() -> Result<serde_json::Value,String> { serde_json::to_value(chat_storage::list_conversations().map_err(|e|e.to_string())?).map_err(|e|e.to_string()) }
    pub fn create_conversation(kind:String,agent:Option<String>,title:String) -> Result<serde_json::Value,String> { serde_json::to_value(chat_storage::create_conversation(&kind,agent.as_deref(),&title).map_err(|e|e.to_string())?).map_err(|e|e.to_string()) }
    pub fn rename_conversation(id:String,title:String) -> Result<serde_json::Value,String> { serde_json::to_value(chat_storage::rename_conversation(&id,&title).map_err(|e|e.to_string())?).map_err(|e|e.to_string()) }
    pub fn messages_page(conversation:String,before:Option<i64>,limit:Option<usize>) -> Result<serde_json::Value,String> { serde_json::to_value(chat_storage::messages_page(&conversation,before,limit).map_err(|e|e.to_string())?).map_err(|e|e.to_string()) }
    pub fn save_message(body:serde_json::Value) -> Result<(),String> { let message=serde_json::from_value(body).map_err(|e|format!("Invalid message: {e}"))?; chat_storage::save_message(message).map_err(|e|e.to_string()) }
    pub async fn app_mcp(action:String,body:serde_json::Value) -> Result<serde_json::Value,String> { app_mcp::action(&action,body).await }
    pub async fn inbound_mcp(action:String,body:serde_json::Value) -> Result<serde_json::Value,String> { inbound_mcp::action(&action,body).await }
    /// Codex provider: the app's own Codex login, same actions as POST /api/codex-login/{action}.
    pub async fn codex_login(action:String) -> Result<serde_json::Value,String> { codex_home::action(&action).await }
    pub fn save_chat_attachment(id:&str,upload:&str,name:&str,index:u64,last:bool,bytes:&[u8]) -> Result<serde_json::Value,String> { serde_json::to_value(chat_attachments::save_chunk(id,upload,name,index,last,bytes)?).map_err(|e|e.to_string()) }
    pub fn cancel_chat_attachment(upload:&str) { chat_attachments::cancel(upload) }
    pub fn document_reader() -> bool { doc_text::child_main() }
    pub async fn bug_report() -> serde_json::Value { diagnostics::report("desktop").await }
    /// Opens the public bug form in the system browser (the address is the engine's own constant, never the page's).
    pub fn open_bug_report() { open_url(diagnostics::BUG_REPORT_URL) }
    pub fn about() -> serde_json::Value { diagnostics::about() }
    pub async fn undo(department: String, action: &'static str, body: serde_json::Value) -> Result<serde_json::Value, String> { undo_action(department, action, body).await }
    /// Opens one of the legal pages (by name: license, notice, terms, faq) in the system browser; unknown names do nothing.
    pub fn open_legal_link(name:&str) { if let Some(url)=diagnostics::legal_link(name) { open_url(&url) } }
    pub async fn claude_login(action:String) -> Result<serde_json::Value,String> { claude_login::action(&action).await }
    pub async fn agy_login(action:String,body:serde_json::Value) -> Result<serde_json::Value,String> { agy_login::action(&action,&body).await }
    /// Ordered flows (phase D.1): same actions as POST /api/flow/{action} (state, setOrder, start, stop, retry, skip, openReference).
    pub async fn task_queue_run() { task_queue::run().await }
    pub async fn agent_flow(action:String,body:serde_json::Value) -> Result<serde_json::Value,String> { flow_action(&action,body).await.map_err(|(_,m)|m) }
    pub fn file_approvals(department_id:String) -> Result<serde_json::Value,String> { serde_json::to_value(file_gate::pending(&department_id)).map_err(|e|e.to_string()) }
    pub fn decide_file_approval(id:String,approve:bool) -> Result<(),String> { file_gate::decide(&id,approve) }
    pub fn decide_command_approval(id:String,decision:String) -> Result<(),String> {
        let decision=match decision.as_str() { "approve"=>file_gate::Decision::Approve, "remember"=>file_gate::Decision::Remember, "project" => file_gate::Decision::Project, "department" => file_gate::Decision::Department, "reject"=>file_gate::Decision::Reject, _=>return Err("files.invalidDecision".into()) };
        file_gate::decide_command(&id,decision)
    }
    pub fn command_runs(department_id:String) -> Result<serde_json::Value,String> { serde_json::to_value(command_runner::persisted_list(&department_id).map_err(|e|e.to_string())?).map_err(|e|e.to_string()) }
    pub fn command_mode(department_id:String,mode:Option<String>) -> Result<serde_json::Value,String> {
        let update = mode.map(|v| serde_json::from_value(serde_json::Value::String(v))).transpose().map_err(|_| "commands.invalidMode".to_string())?;
        serde_json::to_value(command_store::mode(&department_id,update).map_err(|e|e.to_string())?).map_err(|e|e.to_string())
    }
    pub fn command_rules(department_id:String) -> Result<serde_json::Value,String> { serde_json::to_value(command_store::list(&department_id).map_err(|e|e.to_string())?).map_err(|e|e.to_string()) }
    pub fn revoke_command_rule(department_id:String,id:String) -> Result<(),String> { match command_store::revoke(&department_id,&id).map_err(|e|e.to_string())? { true=>Ok(()), false=>Err("commands.ruleNotFound".into()) } }
    pub fn cancel_command(department_id:String,id:String) -> Result<(),String> { if command_runner::cancel(&department_id,&id) { Ok(()) } else { Err("commands.notRunning".into()) } }
    pub fn file_activity(department_id:String,agent:Option<String>) -> Result<serde_json::Value,String> { serde_json::to_value(file_gate::activity(&department_id,agent.as_deref().filter(|a|!a.is_empty()))?).map_err(|e|e.to_string()) }
    pub fn restore_file(department_id:String,entry_id:String) -> Result<serde_json::Value,String> { serde_json::to_value(file_gate::restore(&department_id,&entry_id)?).map_err(|e|e.to_string()) }
    // Bottom panel (terminals and Output): same engine functions as /api/terminals and /api/output.
    fn to_json<T: serde::Serialize>(v: T) -> Result<serde_json::Value,String> { serde_json::to_value(v).map_err(|e|e.to_string()) }
    pub fn terminal_shells() -> Result<serde_json::Value,String> { to_json(terminal::shells()) }
    pub fn terminals() -> Result<serde_json::Value,String> { to_json(terminal::list()) }
    pub fn terminal_create(body:serde_json::Value) -> Result<serde_json::Value,String> { to_json(terminal_web::create_value(body)?) }
    pub fn terminal_rename(id:String,name:String) -> Result<serde_json::Value,String> { to_json(terminal::rename(&id,&name)?) }
    pub fn terminal_close(id:String) -> Result<(),String> { terminal::close(&id) }
    pub fn terminal_input(id:String,data:String) -> Result<(),String> { terminal::input(&id,&data) }
    pub fn terminal_resize(id:String,cols:u16,rows:u16) -> Result<(),String> { terminal::resize(&id,cols,rows) }
    pub fn terminal_close_all() { terminal::close_all() }
    pub fn terminal_texts() -> Result<serde_json::Value,String> { to_json(terminal::texts()) }
    /// Sends the history, then the live output, to `send` until the terminal ends, is closed or `send` fails.
    pub async fn terminal_attach(id:String, send: impl Fn(serde_json::Value) -> bool) -> Result<(),String> {
        use tokio::sync::broadcast::error::RecvError;
        let (history, ended, mut live) = terminal::attach(&id)?;
        if !history.is_empty() && !send(serde_json::json!({"t":"o","d":history})) { return Ok(()); }
        if let Some(code) = ended { send(serde_json::json!({"t":"x","code":code})); return Ok(()); }
        loop {
            let message = match live.recv().await {
                Ok(terminal::Output::Data(d)) => serde_json::json!({"t":"o","d":d}),
                Ok(terminal::Output::Exit(code)) => serde_json::json!({"t":"x","code":code}),
                Err(RecvError::Lagged(_)) => { send(serde_json::json!({"t":"lag"})); return Ok(()); }
                Err(RecvError::Closed) => return Ok(()),
            };
            if !send(message) { return Ok(()); }
        }
    }
    pub fn agent_output(after:u64,department_id:Option<String>) -> Result<serde_json::Value,String> { to_json(agent_output::since(after,department_id.as_deref().filter(|d|!d.is_empty()))) }
    pub struct Desktop(Shared, fs::File, fs::File);
    impl Desktop {
        pub fn new(root: PathBuf) -> io::Result<Self> {
            let lock = fs::OpenOptions::new().write(true).create(true).open(root.join("engine.lock"))?;
            lock.try_lock().map_err(|_| io::Error::other("La aplicación ya está abierta."))?;
            let shared_lock = chat_storage::lock_engine_in(&chat_storage::app_root()?)?;
            chat_storage::initialize()?;
            // Flows the closing interrupted continue after a short notice (cancellable from the chat).
            tauri::async_runtime::spawn(schedule_auto_resume());
            tauri::async_runtime::spawn(task_queue_run());
            app_mcp_store::harden_existing_file();
            exec_path::warm();
            // The inbound coordinator MCP is off unless the user left it on (see inbound_mcp).
            tauri::async_runtime::spawn(inbound_mcp::autostart());
            let loaded = load_runs(&root)?;
            Ok(Self(Arc::new(App { root, runs: Mutex::new(loaded) }), lock, shared_lock))
        }
        pub async fn list(&self) -> serde_json::Value {
            serde_json::to_value(runs(State(self.0.clone())).await.0).unwrap()
        }
        /// Message sent while a private-chat agent answers (see chat_steering).
        pub async fn steer(body: serde_json::Value) -> Result<serde_json::Value, String> {
            let request: chat_steering::SteerRequest = serde_json::from_value(body).map_err(|_| "Solicitud inválida".to_string())?;
            let reply = chat_steering::steer_chat(request).await.map_err(|(_, msg)| msg)?;
            serde_json::to_value(reply).map_err(|e| e.to_string())
        }
        pub fn stop(body: serde_json::Value) -> Result<serde_json::Value, String> {
            let request: chat_steering::StopRequest = serde_json::from_value(body).map_err(|_| "Solicitud inválida".to_string())?;
            Ok(serde_json::json!({"stopped": chat_steering::stop(&request.conversation, &request.agent)}))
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
fn guardrails(department:bool,id:String) -> Result<serde_json::Value,String> { engine::guardrails(department,id) }
#[tauri::command]
fn set_guardrails(department:bool,id:String,rules:serde_json::Value) -> Result<serde_json::Value,String> { engine::set_guardrails(department,id,serde_json::json!({"rules":rules})) }
#[tauri::command]
fn skills_budget() -> Result<serde_json::Value,String> { engine::skills_budget() }
#[tauri::command]
fn set_skills_budget(budget:Option<usize>) -> Result<serde_json::Value,String> { engine::set_skills_budget(budget) }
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
fn add_department_agent(name:String,provider:String,department_id:Option<String>,runtime:Option<String>,model:Option<String>) -> Result<serde_json::Value,String> { engine::add_agent(name,provider,department_id,runtime,model) }
#[tauri::command]
fn set_ollama_settings(enabled:bool,platform:String) -> Result<(),String> { engine::set_ollama_settings(enabled,platform) }
#[tauri::command]
async fn ollama_models() -> serde_json::Value { engine::ollama_models().await }
#[tauri::command]
async fn ollama_model_tools(model:String) -> serde_json::Value { engine::ollama_model_tools(model).await }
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
fn department_delete_preview(id:String) -> Result<serde_json::Value,String> { engine::department_delete_preview(id) }
#[tauri::command]
fn delete_department(id:String,mode:String) -> Result<String,String> { engine::delete_department(id,mode) }
#[tauri::command]
fn create_department(name:String) -> Result<serde_json::Value,String> { engine::create_department(name) }
#[tauri::command]
#[tauri::command]
fn rename_department(id:String,name:String) -> Result<serde_json::Value,String> { engine::rename_department(id,name) }
#[tauri::command]
fn open_department_folder(id:String) -> Result<(),String> { engine::open_department_folder(id) }
#[tauri::command]
async fn department_references(department_id:String,query:String) -> Result<serde_json::Value,String> { tauri::async_runtime::spawn_blocking(move||engine::department_references(department_id,query)).await.map_err(|e|e.to_string())? }
#[tauri::command]
async fn explorer_list(department_id:String,path:String) -> Result<serde_json::Value,String> { tauri::async_runtime::spawn_blocking(move||engine::explorer_list(department_id,path)).await.map_err(|e|e.to_string())? }
#[tauri::command]
async fn explorer_preview(department_id:String,path:String) -> Result<serde_json::Value,String> { tauri::async_runtime::spawn_blocking(move||engine::explorer_preview(department_id,path)).await.map_err(|e|e.to_string())? }
#[tauri::command]
async fn explorer_open(department_id:String,path:String,target:String) -> Result<(),String> { tauri::async_runtime::spawn_blocking(move||engine::explorer_open(department_id,path,target)).await.map_err(|e|e.to_string())? }
#[tauri::command]
async fn explorer_delete(department_id:String,path:String) -> Result<serde_json::Value,String> { tauri::async_runtime::spawn_blocking(move||engine::explorer_delete(department_id,path)).await.map_err(|e|e.to_string())? }
#[tauri::command]
async fn task_delivery(department:String,task:String,request:serde_json::Value)->Result<serde_json::Value,String> {
    tauri::async_runtime::spawn_blocking(move||engine::task_delivery(department,task,request)).await.map_err(|e|e.to_string())?
}
#[tauri::command]
async fn git_overview(department_id:String) -> Result<serde_json::Value,String> { tauri::async_runtime::spawn_blocking(move||engine::git_overview(department_id)).await.map_err(|e|e.to_string())? }
#[tauri::command]
async fn git_active_worktree(department_id:String) -> Result<serde_json::Value,String> { tauri::async_runtime::spawn_blocking(move||engine::git_active_worktree(department_id)).await.map_err(|e|e.to_string())? }
#[tauri::command]
async fn git_set_active_worktree(department_id:String,project_id:Option<String>,worktree_id:Option<String>) -> Result<serde_json::Value,String> { tauri::async_runtime::spawn_blocking(move||engine::git_set_active_worktree(department_id,project_id,worktree_id)).await.map_err(|e|e.to_string())? }
#[tauri::command]
async fn git_remove_worktree(department_id:String,worktree_id:String) -> Result<serde_json::Value,String> { tauri::async_runtime::spawn_blocking(move||engine::git_remove_worktree(department_id,worktree_id)).await.map_err(|e|e.to_string())? }
#[tauri::command]
async fn git_status(department_id:String,repo:String) -> Result<serde_json::Value,String> { tauri::async_runtime::spawn_blocking(move||engine::git_status(department_id,repo)).await.map_err(|e|e.to_string())? }
#[tauri::command]
async fn git_diff(department_id:String,repo:String,side:String,path:String) -> Result<serde_json::Value,String> { tauri::async_runtime::spawn_blocking(move||engine::git_diff(department_id,repo,side,path)).await.map_err(|e|e.to_string())? }
#[tauri::command]
async fn git_create_worktree(department_id:String,repo:String,name:String,branch:String,base_branch:String) -> Result<serde_json::Value,String> { tauri::async_runtime::spawn_blocking(move||engine::git_create_worktree(department_id,repo,name,branch,base_branch)).await.map_err(|e|e.to_string())? }
#[tauri::command]
async fn explorer_editors() -> Result<serde_json::Value,String> { tauri::async_runtime::spawn_blocking(engine::explorer_editors).await.map_err(|e|e.to_string())? }
#[tauri::command]
async fn check_department_references(department_id:String,refs:Vec<String>) -> Result<serde_json::Value,String> { tauri::async_runtime::spawn_blocking(move||engine::check_department_references(department_id,refs)).await.map_err(|e|e.to_string())? }
/// App MCP servers (phase C.3): same actions as POST /api/mcp/{action}.
#[tauri::command]
async fn app_mcp(action:String,body:serde_json::Value) -> Result<serde_json::Value,String> { engine::app_mcp(action,body).await }
#[tauri::command]
async fn inbound_mcp(action:String,body:serde_json::Value) -> Result<serde_json::Value,String> { engine::inbound_mcp(action,body).await }
#[tauri::command]
async fn codex_login(action:String) -> Result<serde_json::Value,String> { engine::codex_login(action).await }
/// "Report a bug": the form's address and the diagnostics block to paste.
#[tauri::command]
async fn bug_report() -> serde_json::Value { engine::bug_report().await }
#[tauri::command]
fn open_bug_report() { engine::open_bug_report() }
/// Undo of agent file changes: the same three actions as POST /api/departments/{id}/undo/{action}.
#[tauri::command]
async fn undo_preview(department_id: String, body: serde_json::Value) -> Result<serde_json::Value, String> { engine::undo(department_id, "preview", body).await }
#[tauri::command]
async fn undo_apply(department_id: String, body: serde_json::Value) -> Result<serde_json::Value, String> { engine::undo(department_id, "apply", body).await }
#[tauri::command]
async fn undo_summary(department_id: String, body: serde_json::Value) -> Result<serde_json::Value, String> { engine::undo(department_id, "summary", body).await }
#[tauri::command]
fn about_info() -> serde_json::Value { engine::about() }
#[tauri::command]
fn open_legal_link(name:String) { engine::open_legal_link(&name) }
/// One chunk of a file travels as the raw request body; the department, the upload, the URL-encoded name, the chunk number
/// and whether it is the last come in headers.
#[tauri::command]
async fn save_chat_attachment(request:tauri::ipc::Request<'_>) -> Result<serde_json::Value,String> {
    let tauri::ipc::InvokeBody::Raw(bytes)=request.body() else { return Err("attachment.invalid".into()) };
    let header=|name:&str| request.headers().get(name).and_then(|v|v.to_str().ok()).map(str::to_owned);
    let (Some(id),Some(upload),Some(name),Some(index))=(header("department-id"),header("upload-id"),header("file-name"),header("chunk-index").and_then(|v|v.parse::<u64>().ok())) else { return Err("attachment.invalid".into()) };
    let last=header("last-chunk").as_deref()==Some("1");
    let name=percent_decode(&name);
    let bytes=bytes.clone();
    tauri::async_runtime::spawn_blocking(move || engine::save_chat_attachment(&id,&upload,&name,index,last,&bytes)).await.map_err(|e|e.to_string())?
}
#[tauri::command]
fn cancel_chat_attachment(upload:String) { engine::cancel_chat_attachment(&upload) }
/// Decodes the %XX sequences of a header value (UTF-8); anything malformed stays as it is.
fn percent_decode(text:&str) -> String {
    let bytes=text.as_bytes();let mut out=Vec::with_capacity(bytes.len());let mut i=0;
    while i<bytes.len() {
        if bytes[i]==b'%' && i+2<bytes.len() { if let Ok(v)=u8::from_str_radix(&text[i+1..i+3],16) { out.push(v);i+=3;continue; } }
        out.push(bytes[i]);i+=1;
    }
    String::from_utf8_lossy(&out).into_owned()
}
#[tauri::command]
async fn claude_login(action:String) -> Result<serde_json::Value,String> { engine::claude_login(action).await }
#[tauri::command]
async fn agy_login(action:String,body:serde_json::Value) -> Result<serde_json::Value,String> { engine::agy_login(action,body).await }
#[tauri::command]
fn file_approvals(department_id:String) -> Result<serde_json::Value,String> { engine::file_approvals(department_id) }
#[tauri::command]
fn decide_file_approval(id:String,approve:bool) -> Result<(),String> { engine::decide_file_approval(id,approve) }
#[tauri::command]
fn decide_command_approval(id:String,decision:String) -> Result<(),String> { engine::decide_command_approval(id,decision) }
#[tauri::command]
fn command_runs(department_id:String) -> Result<serde_json::Value,String> { engine::command_runs(department_id) }
#[tauri::command]
fn command_mode(department_id:String,mode:Option<String>) -> Result<serde_json::Value,String> { engine::command_mode(department_id,mode) }
#[tauri::command]
fn command_rules(department_id:String) -> Result<serde_json::Value,String> { engine::command_rules(department_id) }
#[tauri::command]
fn revoke_command_rule(department_id:String,id:String) -> Result<(),String> { engine::revoke_command_rule(department_id,id) }
#[tauri::command]
fn cancel_command(department_id:String,id:String) -> Result<(),String> { engine::cancel_command(department_id,id) }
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
async fn chat_trash(action:String,id:String) -> Result<serde_json::Value,String> { tauri::async_runtime::spawn_blocking(move||engine::chat_trash_command(action,id)).await.map_err(|e|e.to_string())? }
#[tauri::command]
fn rename_chat_conversation(id:String,title:String) -> Result<serde_json::Value,String> { engine::rename_conversation(id,title) }
#[tauri::command]
fn chat_messages(conversation:String,before:Option<i64>,limit:Option<usize>) -> Result<serde_json::Value,String> { engine::messages_page(conversation,before,limit) }
#[tauri::command]
fn save_chat_message(body:serde_json::Value) -> Result<(),String> { engine::save_message(body) }
#[tauri::command]
async fn list_runs(app: tauri::State<'_, engine::Desktop>) -> Result<serde_json::Value, String> { Ok(app.list().await) }
#[tauri::command]
async fn agent_flow(action: String, body: serde_json::Value) -> Result<serde_json::Value, String> { engine::agent_flow(action, body).await }
#[tauri::command]
async fn chat_steer(body: serde_json::Value) -> Result<serde_json::Value, String> { engine::Desktop::steer(body).await }
#[tauri::command]
fn chat_stop(body: serde_json::Value) -> Result<serde_json::Value, String> { engine::Desktop::stop(body) }
#[tauri::command]
async fn chat_agent(app: tauri::State<'_, engine::Desktop>, body: serde_json::Value) -> Result<serde_json::Value, String> { app.chat(body).await }
#[tauri::command]
async fn models_for_agent(agent: String) -> Result<serde_json::Value, String> { serde_json::to_value(engine::models(&agent).await?).map_err(|e| e.to_string()) }
#[tauri::command]
fn dashboard_activity() -> Result<serde_json::Value, String> { engine::dashboard_runs() }
#[tauri::command(async)]
fn dashboard_outcomes(days: Option<i64>, department: Option<String>) -> Result<serde_json::Value, String> { engine::dashboard_outcomes(days, department) }
#[tauri::command(async)]
fn dashboard_outcome_tasks(days: Option<i64>, department: Option<String>, filter: String, offset: usize, limit: usize) -> Result<serde_json::Value, String> { engine::dashboard_outcome_tasks(days, department, filter, offset, limit) }
#[tauri::command]
fn dashboard_outcome_group(flow:String,label:Option<String>) -> Result<(),String> { engine::dashboard_outcome_group(flow,label) }
#[tauri::command]
async fn usage_for_agent(agent: String) -> Result<serde_json::Value, String> { engine::usage(&agent).await }
#[tauri::command]
async fn terminal_shells() -> Result<serde_json::Value,String> { tauri::async_runtime::spawn_blocking(engine::terminal_shells).await.map_err(|e|e.to_string())? }
#[tauri::command]
fn terminals() -> Result<serde_json::Value,String> { engine::terminals() }
#[tauri::command]
async fn terminal_create(body:serde_json::Value) -> Result<serde_json::Value,String> { tauri::async_runtime::spawn_blocking(move||engine::terminal_create(body)).await.map_err(|e|e.to_string())? }
#[tauri::command]
fn terminal_texts() -> Result<serde_json::Value,String> { engine::terminal_texts() }
#[tauri::command]
fn terminal_rename(id:String,name:String) -> Result<serde_json::Value,String> { engine::terminal_rename(id,name) }
#[tauri::command]
fn terminal_close(id:String) -> Result<(),String> { engine::terminal_close(id) }
#[tauri::command]
fn terminal_input(id:String,data:String) -> Result<(),String> { engine::terminal_input(id,data) }
#[tauri::command]
fn terminal_resize(id:String,cols:u16,rows:u16) -> Result<(),String> { engine::terminal_resize(id,cols,rows) }
/// Views attached to a terminal (attach id → task), so a view that goes away stops receiving.
fn attachments() -> &'static std::sync::Mutex<std::collections::HashMap<String,tauri::async_runtime::JoinHandle<()>>> {
    static ALL: std::sync::OnceLock<std::sync::Mutex<std::collections::HashMap<String,tauri::async_runtime::JoinHandle<()>>>> = std::sync::OnceLock::new();
    ALL.get_or_init(Default::default)
}
/// Streams a terminal to the page through a channel; returns the attach id for terminal_detach.
#[tauri::command]
fn terminal_attach(id:String,cols:Option<u16>,rows:Option<u16>,on_event:tauri::ipc::Channel<serde_json::Value>) -> Result<String,String> {
    if let (Some(c),Some(r))=(cols,rows) { let _=engine::terminal_resize(id.clone(),c,r); }
    engine::terminals()?.as_array().filter(|all|all.iter().any(|t|t["id"]==id.as_str())).ok_or("terminal.notFound")?;
    let attach = uuid_like();
    let key = attach.clone();
    let task = tauri::async_runtime::spawn(async move {
        let _ = engine::terminal_attach(id, |message| on_event.send(message).is_ok()).await;
        attachments().lock().unwrap_or_else(|e|e.into_inner()).remove(&key);
    });
    attachments().lock().unwrap_or_else(|e|e.into_inner()).insert(attach.clone(), task);
    Ok(attach)
}
#[tauri::command]
fn terminal_detach(attach:String) { if let Some(task)=attachments().lock().unwrap_or_else(|e|e.into_inner()).remove(&attach) { task.abort(); } }
fn uuid_like() -> String { format!("{:x}{:x}", std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d|d.as_nanos()).unwrap_or(0), std::process::id()) }
/// Background run: the engine's language and notification switch for the tray, and what it is doing now.
#[tauri::command]
fn set_background_language(language:String) -> Result<(),String> { engine::background::set_language(&language) }
#[tauri::command]
fn set_background_notify(enabled:bool) -> Result<(),String> { engine::background::set_notify(enabled) }
#[tauri::command]
fn set_background_sound(enabled:bool) -> Result<(),String> { engine::background::set_sound(enabled) }
/// The kinds of notice the user left on in the settings (reply, flowDone, flowFailed, approval, inbound): the engine's toasts follow them.
#[tauri::command]
fn set_background_events(events:Vec<String>) -> Result<(),String> { engine::background::set_events(&events) }
/// The page reports when its document is hidden or visible again: the engine notifies exactly while the page stands down.
#[tauri::command]
fn set_background_page_hidden(hidden:bool) { engine::background::set_page_hidden(hidden) }
#[tauri::command]
async fn background_status() -> Result<serde_json::Value,String> {
    let (status,_)=tauri::async_runtime::spawn_blocking(engine::background::read).await.map_err(|e|e.to_string())?;
    serde_json::to_value(status).map_err(|e|e.to_string())
}
#[tauri::command]
fn agent_output(after:u64,department_id:Option<String>) -> Result<serde_json::Value,String> { engine::agent_output(after,department_id) }
fn main() {
    // Started again only to read one document safely (see doc_text): do that and nothing else.
    if engine::document_reader() { return; }
    tauri::Builder::default()
        // First: a second launch shows the window of the running app instead of starting another engine.
        .plugin(tauri_plugin_single_instance::init(|app,_args,_cwd| background::show_main(app)))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .setup(|app| {
            let root = app.path().app_local_data_dir()?;
            fs::create_dir_all(root.join("demo"))?;
            let resource = app.path().resource_dir()?.join("demo");
            for name in ["brief.md", "mcp.mjs"] {
                let target = root.join("demo").join(name);
                if !target.exists() { fs::copy(resource.join(name), target)?; }
            }
            app.manage(engine::Desktop::new(root)?);
            background::setup(app)?;
            Ok(())
        })
        .on_window_event(|window,event| background::on_window_event(window,event))
        .invoke_handler(tauri::generate_handler![updater::check_update, updater::install_update, ollama_model_tools, dashboard_activity, dashboard_outcomes, dashboard_outcome_tasks, dashboard_outcome_group, set_background_language, set_background_notify, set_background_sound, set_background_events, set_background_page_hidden, background_status, task_delivery, git_overview, git_active_worktree, git_set_active_worktree, git_status, git_diff, git_create_worktree, git_remove_worktree, undo_preview, undo_apply, undo_summary, bug_report, open_bug_report, about_info, open_legal_link, save_chat_attachment, cancel_chat_attachment, chat_steer, chat_stop, agent_deletion, app_mcp, inbound_mcp, codex_login, claude_login, agy_login, provider_settings, update_provider_settings, update_department_agent, set_agent_instructions, guardrails, set_guardrails, skills_budget, set_skills_budget, agent_skills, create_agent_skill, update_agent_skill, delete_agent_skill, switch_agent_skill, copy_agent_skill, promote_agent_skill, department_skills, create_department_skill, update_department_skill, delete_department_skill, copy_department_skill, preview_skill_import, commit_skill_import, cancel_skill_import, open_agent_folder, department_agents, add_department_agent, move_department_agent, duplicate_department_agent, departments, create_department, rename_department, department_delete_preview, delete_department, open_department_folder, department_folders, department_references, check_department_references, explorer_list, explorer_preview, explorer_open, explorer_delete, explorer_editors, file_approvals, decide_file_approval, decide_command_approval, command_runs, cancel_command, command_mode, command_rules, revoke_command_rule, file_activity, restore_file, add_department_folder, remove_department_folder, active_department, set_active_department, chat_conversations, create_chat_conversation, rename_chat_conversation, chat_trash, chat_messages, save_chat_message, list_runs, agent_flow, chat_agent, models_for_agent, ollama_models, set_ollama_settings, usage_for_agent, terminal_shells, terminals, terminal_create, terminal_rename, terminal_close, terminal_input, terminal_resize, terminal_attach, terminal_detach, terminal_texts, agent_output])
        .build(tauri::generate_context!())
        .expect("No se pudo iniciar Sheansuke Agents")
        .run(|_app, event| match event {
            tauri::RunEvent::Exit => engine::terminal_close_all(),
            // macOS: clicking the Dock icon brings back a window hidden to the menu bar.
            #[cfg(target_os = "macos")]
            tauri::RunEvent::Reopen { .. } => background::show_main(_app),
            _ => {}
        });
}
