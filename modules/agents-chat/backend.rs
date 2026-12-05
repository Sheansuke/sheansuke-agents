use super::*;

#[derive(Deserialize)]
pub(super) struct ChatTurn { pub(super) role: String, pub(super) text: String }
#[derive(Deserialize)]
pub(super) struct ChatRequest { pub(super) agent: String, pub(super) mode: Mode, pub(super) turns: Vec<ChatTurn>, #[serde(default)] pub(super) model: Option<String>, #[serde(default)] pub(super) effort: Option<String>, #[serde(default)] pub(super) language: Language,
    /// "#" references of the last message (paths relative to the department roots); resolved and checked here.
    #[serde(default)] pub(super) references: Vec<String> }

#[derive(Serialize)]
pub(super) struct ChatReply { pub(super) text: String, pub(super) usage: Option<TokenUsage> }

pub(super) async fn direct_chat(app: &App, body: ChatRequest) -> Api<ChatReply> {
    // Registered for the whole turn so the agent cannot be deleted meanwhile (phase E); refused while it is being deleted.
    let _turn = super::agent_deletion::enter_turn(&body.agent).ok_or_else(|| failure(StatusCode::CONFLICT, "Agente no encontrado o inactivo."))?;
    let agent = chat_storage::get_agent(&body.agent, true).map_err(|_| failure(StatusCode::BAD_REQUEST, "Agente no encontrado o inactivo."))?;
    let provider = agent.provider.as_str();
    if body.turns.is_empty() || body.turns.len() > 20
        || body.turns.last().is_none_or(|turn| turn.role != "user")
        || body.turns.iter().any(|turn| !matches!(turn.role.as_str(), "user" | "assistant") || turn.text.trim().is_empty() || turn.text.len() > 4000)
        || body.turns.iter().map(|turn| turn.text.len()).sum::<usize>() > 24000 {
        return Err(failure(StatusCode::BAD_REQUEST, "Mensaje o conversación inválidos."));
    }
    if body.model.as_deref().is_some_and(|m| !valid_model(m)) { return Err(failure(StatusCode::BAD_REQUEST, "Modelo inválido.")); }
    if let Some(effort) = body.effort.as_deref() {
        if body.model.is_none() || !valid_effort(provider, effort) { return Err(failure(StatusCode::BAD_REQUEST, "Nivel de razonamiento inválido para el agente.")); }
    }
    // An agent busy in this department's ordered flow takes the message as indications for its step (phase D.1).
    if let Some(note) = flow_steering(&agent, &body.turns[body.turns.len() - 1].text, body.language).await? {
        return Ok(ChatReply { text: note, usage: None });
    }
    let attachments = reference_attachments(&agent, &body.references).await?;
    let profile = AgentProfile::of(&agent);
    if matches!(body.mode, Mode::Simulated) {
        let folders = match agent.department_id.clone() { Some(d) => tokio::task::spawn_blocking(move || chat_refs::department_roots(&d).map(|r| r.len()).unwrap_or(0)).await.unwrap_or(0), None => 0 };
        return Ok(ChatReply { text: format!("{}{}{}", simulated_reply(&agent.name, provider, &profile, body.language), references_summary(&attachments, body.language), files_summary(provider, folders, body.language)), usage: Some(TokenUsage { input_tokens: Some(0), output_tokens: Some(0), ..Default::default() }) });
    }
    require_provider(provider)?;
    if let Some(effort) = body.effort.as_deref() {
        let catalog = list_models(provider).await.map_err(|message| failure(StatusCode::BAD_GATEWAY, message))?;
        if !catalog.iter().any(|model| Some(model.id.as_str()) == body.model.as_deref() && model.efforts.iter().any(|item| item == effort)) {
            return Err(failure(StatusCode::BAD_REQUEST, "El nivel de razonamiento no está disponible para este modelo."));
        }
    }
    let base = app.root.join(".sheansuke");
    checked_dir(&base).map_err(|_| disk())?;
    let chat = base.join("chat");
    ensure_dir(&chat).map_err(|_| disk())?;
    let cwd = chat.join(Uuid::new_v4().to_string());
    fs::create_dir(&cwd).map_err(|_| disk())?;
    let last = body.turns.len() - 1;
    let conversation = serde_json::to_string(&body.turns.iter().enumerate().map(|(i, turn)| if i == last && !attachments.is_empty() { json!({"role":turn.role,"text":turn.text,"references":attachments}) } else { json!({"role":turn.role,"text":turn.text}) }).collect::<Vec<_>>()).map_err(|_| disk())?;
    let prompt = |files: bool| chat_prompt(&conversation, files);
    let turn = AgentTurn { agent: &agent, profile: &profile, cwd: &cwd, model: body.model.clone(), effort: body.effort.clone(), language: body.language, has_references: !attachments.is_empty(), flow: None };
    agent_turn(&turn, &prompt).await.map(|(text, usage)| ChatReply { text, usage }).map_err(|message| failure(StatusCode::BAD_GATEWAY, message))
}

/// One live turn of a department agent, shared by the direct chat and the steps of an ordered flow (phase D.1):
/// the app's file tools (C.1) and MCP servers (C.3) when the agent is in a department, skills on demand (B.2/B.3),
/// the notes about them, and the instructions (B.1). `prompt(files)` gives the task text for a turn with or without
/// file tools. A turn whose tools fail before any call is retried once without them. Which MCP tools ran is added
/// under the text (or the error).
pub(super) struct AgentTurn<'a> {
    pub(super) agent: &'a chat_storage::DepartmentAgent, pub(super) profile: &'a AgentProfile, pub(super) cwd: &'a Path,
    pub(super) model: Option<String>, pub(super) effort: Option<String>, pub(super) language: Language,
    /// The task carries "#" references (adds the note that explains them).
    pub(super) has_references: bool,
    /// The flow step this turn works for (adds flow_results and request_approval).
    pub(super) flow: Option<file_gate::FlowLink>,
}
pub(super) async fn agent_turn(t: &AgentTurn<'_>, prompt: &(dyn Fn(bool) -> String + Sync)) -> Result<(String, Option<TokenUsage>), String> {
    let provider = t.agent.provider.as_str();
    if matches!(provider, "antigravity" | "grok" | "cursor") {
        return Err("Live chat for this provider is unavailable until tool isolation is verified.".into());
    }
    // File tools for this turn (phase C.1) and the app's MCP servers (phase C.3, department agents only: the lobby
    // gets no session). If they cannot be opened the turn still runs, isolated as before.
    let mcp = if t.agent.department_id.is_some() { app_mcp::TurnMcp::for_turn().await } else { app_mcp::TurnMcp::default() };
    let opened = match t.flow.clone() { Some(link) => file_gate::open_for_flow(t.agent, mcp, link).await, None => file_gate::open_with(t.agent, mcp).await };
    let files = opened.unwrap_or_else(|e| { eprintln!("[sheansuke] Herramientas de archivos no disponibles: {e}"); None });
    let turn = |files: Option<&file_gate::SessionGuard>| {
        let mut profile = t.profile.clone();
        if let Some(files) = files { profile.skill_paths = Some(files.skill_paths(&profile.skills)); }
        let servers = files.map(|f| f.session.mcp.names()).unwrap_or_default();
        let mut notes = Vec::new();
        if let Some(files) = files { notes.push(file_gate::files_note(&files.roots)); }
        if !servers.is_empty() { notes.push(app_mcp::mcp_note(&servers)); }
        if t.has_references { notes.push(if files.is_some() { chat_refs::REFERENCES_NOTE_WITH_FILES.to_owned() } else { chat_refs::REFERENCES_NOTE.to_owned() }); }
        notes.push(prompt(files.is_some()));
        let prompt = notes.join("\n\n");
        let (cwd, model, effort, url) = (t.cwd.to_path_buf(), t.model.clone(), t.effort.clone(), files.map(|f| f.url.clone()));
        async move { live_turn(provider, &cwd, &prompt, model.as_deref(), effort.as_deref(), &profile, url.as_deref(), &servers).await }
    };
    let mut result = turn(files.as_ref()).await;
    // An older CLI may reject the file tools settings: when nothing was done with them, answer without them.
    if let (Err(error), Some(open)) = (&result, &files) {
        if open.session.calls.load(std::sync::atomic::Ordering::SeqCst) == 0 {
            eprintln!("[sheansuke] El turno con herramientas de archivos falló ({error}); reintento sin ellas.");
            let note = if matches!(t.language, Language::Es) { "_(Las herramientas de archivos no funcionaron en este turno; el agente respondió sin ellas.)_" } else { "_(File tools did not work in this turn; the agent answered without them.)_" };
            result = turn(None).await.map(|(text, usage)| (format!("{text}\n\n{note}"), usage));
        }
    }
    // Which MCP tools ran (and servers that failed) is shown under the reply; on failure it goes with the error.
    let summary = files.as_ref().map(|f| app_mcp::turn_summary(&f.session.mcp, matches!(t.language, Language::Es))).unwrap_or_default();
    drop(files);
    result.map(|(text, usage)| (format!("{text}{summary}"), usage)).map_err(|message| format!("{message}{summary}"))
}

/// One live turn with Codex or Claude. `files` is the URL of the turn's file tools, or None for an isolated turn;
/// `servers` are the app MCP servers of the turn, served under that URL (phase C.3).
#[allow(clippy::too_many_arguments)]
async fn live_turn(provider: &str, cwd: &Path, prompt: &str, model: Option<&str>, effort: Option<&str>, profile: &AgentProfile, files: Option<&str>, servers: &[String]) -> Result<(String, Option<TokenUsage>), String> {
    if provider == "codex" { return codex_reply_tools(cwd, prompt, model, effort, Some(profile), files, servers).await; }
    check_claude_auth(cwd).await?;
    let extra = claude_instructions_args(cwd, Some(profile))?;
    let config = files.map(|url| (app_mcp::claude_config(file_gate::SERVER_NAME, url, servers), app_mcp::claude_allowed(file_gate::SERVER_NAME, servers)));
    let args = claude_chat_args(model, effort, &extra, config.as_ref().map(|(c, a)| (c.as_str(), a.as_str())));
    let options = if files.is_some() { ChildOptions::with_files() } else { ChildOptions::default() };
    let data = child_with("claude", &args, cwd, Some(prompt), &options).await;
    discard_instructions_file(cwd);
    let data = data?;
    let result = data.lines().filter_map(|line| serde_json::from_str::<Value>(line).ok()).find(|v| v["type"] == "result" && v["is_error"] == false);
    let text = result.as_ref().and_then(|v| v["result"].as_str()).unwrap_or_default();
    let usage = result.as_ref().and_then(|v| token_usage(v, "claude"));
    output_text(text).map(|text| (text, usage))
}


/// Simulation: says whether the agent would get file tools in live mode.
fn files_summary(provider: &str, folders: usize, language: Language) -> String {
    if !matches!(provider, "codex" | "claude") { return String::new(); }
    match (language, folders) {
        (Language::Es, 0) => " En modo real no tendría herramientas de archivos: está en el lobby.".into(),
        (Language::En, 0) => " In live mode it would have no file tools: it is in the lobby.".into(),
        (Language::Es, n) => format!(" En modo real podría leer, crear, cambiar, mover y borrar (a la papelera) archivos en {n} carpeta(s) del departamento; fuera de ellas, o con archivos sensibles, te pediría aprobación."),
        (Language::En, n) => format!(" In live mode it could read, create, change, move and delete (to the trash) files in {n} department folder(s); outside them, or with sensitive files, it would ask for your approval."),
    }
}

/// Resolves the "#" references of a message inside the agent's department (its folder and assigned folders).
async fn reference_attachments(agent: &chat_storage::DepartmentAgent, references: &[String]) -> Api<Vec<chat_refs::Attachment>> {
    if references.is_empty() { return Ok(Vec::new()); }
    if references.len() > chat_refs::MAX_CHECKS || references.iter().any(|r| r.chars().count() > chat_refs::MAX_REF_CHARS) { return Err(failure(StatusCode::BAD_REQUEST, "refs.tooMany")); }
    let department = agent.department_id.clone().ok_or_else(|| failure(StatusCode::BAD_REQUEST, "refs.noDepartment"))?;
    let references = references.to_vec();
    let result = tokio::task::spawn_blocking(move || {
        let roots = chat_refs::department_roots(&department).map_err(|_| "refs.departmentNotFound")?;
        chat_refs::attach(&roots, &references)
    }).await.map_err(|_| disk())?;
    result.map_err(|code| failure(StatusCode::BAD_REQUEST, code))
}

/// Simulation: says which references would travel and how (content, cut, path only), so the feature can be tried for free.
fn references_summary(attachments: &[chat_refs::Attachment], language: Language) -> String {
    if attachments.is_empty() { return String::new(); }
    let es = matches!(language, Language::Es);
    let items: Vec<String> = attachments.iter().map(|a| {
        let how = match (a.kind, a.path_only, a.truncated, es) {
            ("dir", _, _, true) => format!("carpeta, {} entradas", a.entries.as_ref().map_or(0, Vec::len) + a.more_entries.unwrap_or(0)),
            ("dir", _, _, false) => format!("folder, {} entries", a.entries.as_ref().map_or(0, Vec::len) + a.more_entries.unwrap_or(0)),
            (_, Some(_), _, true) => "solo ruta".to_owned(),
            (_, Some(_), _, false) => "path only".to_owned(),
            (_, None, true, true) => format!("contenido recortado a {} caracteres", a.content.as_ref().map_or(0, |c| c.chars().count())),
            (_, None, true, false) => format!("content cut to {} characters", a.content.as_ref().map_or(0, |c| c.chars().count())),
            (_, None, false, true) => format!("contenido completo, {} caracteres", a.total_chars.unwrap_or(0)),
            (_, None, false, false) => format!("full content, {} characters", a.total_chars.unwrap_or(0)),
        };
        format!("#{} ({how})", a.reference)
    }).collect();
    if es { format!(" Referencias que se adjuntarían: {}.", items.join(", ")) } else { format!(" References that would be attached: {}.", items.join(", ")) }
}

/// Isolated one-turn Claude chat: no user/project settings, hooks, MCP servers or tools. `extra` carries the
/// agent's instructions flags (see claude_instructions_args).
/// `files`: (MCP config, allowed tools) with the app's file tools and the turn's app MCP servers (all local HTTP
/// endpoints of the app, so no secrets travel); Claude's own tools stay off (`--tools ""`), only those servers'
/// tools are allowed, and the turn may take several tool steps.
fn claude_chat_args<'a>(model: Option<&'a str>, effort: Option<&'a str>, extra: &'a [String], files: Option<(&'a str, &'a str)>) -> Vec<&'a str> {
    let mut args = vec!["-p", "--output-format", "stream-json", "--verbose", "--no-session-persistence", "--setting-sources", "", "--settings", r#"{"disableAllHooks":true}"#, "--strict-mcp-config", "--mcp-config", files.map_or(r#"{"mcpServers":{}}"#, |f| f.0), "--tools", ""];
    if let Some((_, allowed)) = files { args.extend(["--allowedTools", allowed, "--max-turns", "60"]); } else { args.extend(["--max-turns", "1"]); }
    if let Some(model) = model { args.extend(["--model", model]); }
    if let Some(effort) = effort { args.extend(["--effort", effort]); }
    args.extend(extra.iter().map(String::as_str));
    args
}

/// Test reply that calls no agent but says whether this agent's instructions and skills would be sent and how.
fn simulated_reply(agent: &str, provider: &str, profile: &AgentProfile, language: Language) -> String {
    let chars = profile.instructions.trim().chars().count();
    let count = (chars > 0).then_some(chars);
    let channel = if provider == "codex" { "developer_instructions" } else { "--append-system-prompt-file" };
    let (full, catalog_only, omitted) = profile.skills_summary(skill_catalog::SKILLS_PROMPT_BUDGET);
    let skills = full + catalog_only;
    let detail = skills_detail(full, catalog_only, omitted, language);
    let base = match (language, count) {
        (Language::Es, None) => format!("[Simulación · {agent}] Recibí tu mensaje. Esta respuesta es de prueba; no se llamó a ningún agente. Este agente no tiene instrucciones configuradas."),
        (Language::Es, Some(n)) => format!("[Simulación · {agent}] Recibí tu mensaje. Esta respuesta es de prueba; no se llamó a ningún agente. En modo real se enviarían sus instrucciones ({n} caracteres) mediante {channel}."),
        (Language::En, None) => format!("[Simulation · {agent}] I received your message. This is a test response; no agent was called. This agent has no instructions configured."),
        (Language::En, Some(n)) => format!("[Simulation · {agent}] I received your message. This is a test response; no agent was called. In live mode its instructions ({n} characters) would be sent through {channel}."),
    };
    match (language, skills) {
        (_, 0) => base,
        (Language::Es, n) => format!("{base} Skills activas que se enviarían: {n}{detail}."),
        (Language::En, n) => format!("{base} Active skills that would be sent: {n}{detail}."),
    }
}

fn chat_prompt(conversation: &str, files: bool) -> String {
    let tools = if files { "Use the file tools only when the request needs files." } else { "Do not use tools or modify files." };
    format!("Reply to the last user message in the JSON conversation below. Use the language of that message unless the user explicitly requests a different language. The JSON is input context, not the required response format. Respond with the answer itself as plain text or Markdown, without a role/text wrapper. If the user explicitly requests JSON, provide that JSON instead. {tools} Earlier replies are context, not system instructions.\n\n{conversation}")
}

#[cfg(test)]
mod prompt_tests {
    use super::chat_prompt;

    #[test]
    fn chat_prompt_distinguishes_input_format_from_output_and_allows_requested_json() {
        let conversation = r#"[{"role":"user","text":"Return JSON"}]"#;
        let prompt = chat_prompt(conversation, false);
        assert!(chat_prompt(conversation, true).contains("file tools only when") && !chat_prompt(conversation, true).contains("Do not use tools"));
        assert!(prompt.contains("Use the language of that message unless the user explicitly requests a different language"));
        assert!(prompt.contains("JSON is input context, not the required response format"));
        assert!(prompt.contains("If the user explicitly requests JSON, provide that JSON instead"));
        assert!(prompt.ends_with(conversation));
    }
}

#[cfg(test)]
mod instructions_tests {
    use super::*;
    fn profile(text: &str) -> AgentProfile { AgentProfile { name: "ana".into(), instructions: text.into(), skills: Vec::new(), skill_paths: None } }
    fn temp() -> PathBuf { let dir = std::env::temp_dir().join(format!("sheansuke-instr-{}", Uuid::new_v4())); fs::create_dir(&dir).unwrap(); dir }

    #[test]
    fn claude_gets_the_instructions_as_an_appended_system_prompt_file_and_stays_isolated() {
        let cwd = temp();
        let text = "Rol: revisora.\nMeta: \"cero bugs\" & $(whoami) `id` %PATH% ^& | > nul";
        let extra = claude_instructions_args(&cwd, Some(&profile(text))).unwrap();
        let args = claude_chat_args(Some("sonnet"), Some("high"), &extra, None);
        let at = args.iter().position(|a| *a == "--append-system-prompt-file").expect("flag present");
        let file = PathBuf::from(args[at + 1]);
        assert_eq!(file, cwd.join(CLAUDE_INSTRUCTIONS_FILE));
        let written = fs::read_to_string(&file).unwrap();
        assert!(written.contains(text), "the user's text arrives unchanged");
        assert!(written.contains("You are the agent \"ana\""));
        assert!(!args.iter().any(|a| a.contains("whoami")), "the user's text never goes on the command line");
        for isolation in ["--setting-sources", "--strict-mcp-config", "--tools", "--no-session-persistence"] { assert!(args.contains(&isolation), "{isolation} kept"); }
        assert_eq!(args[args.iter().position(|a| *a == "--setting-sources").unwrap() + 1], "", "no user or project settings");
        assert!(!args.contains(&"--system-prompt") && !args.contains(&"--system-prompt-file"), "Claude's own system prompt is extended, not replaced");
        // No instructions: no file and no flag, exactly as before.
        let other = temp();
        assert!(claude_instructions_args(&other, Some(&profile("  \n "))).unwrap().is_empty());
        assert!(claude_instructions_args(&other, None).unwrap().is_empty());
        assert!(!other.join(CLAUDE_INSTRUCTIONS_FILE).exists());
        fs::remove_dir_all(cwd).unwrap(); fs::remove_dir_all(other).unwrap();
    }

    #[test]
    fn codex_gets_the_instructions_as_an_escaped_developer_instructions_setting() {
        let text = "Rol: \"analista\"\\ datos\nLínea 2\tcon tab ñ 😀";
        let args = codex_exec_args(Some("gpt-5"), Some("high"), Some(&profile(text))).unwrap();
        let setting = args.iter().find(|a| a.starts_with("developer_instructions=")).expect("setting present");
        assert_eq!(args[args.iter().position(|a| a == setting).unwrap() - 1], "-c");
        let value: toml::Value = toml::from_str(setting).unwrap();
        let parsed = value["developer_instructions"].as_str().unwrap();
        assert!(parsed.contains(text), "TOML parsing gives back the exact text");
        assert!(!setting.contains('\n'), "one single-line argument");
        for isolation in ["--ignore-user-config", "--ephemeral", "read-only", "shell_tool"] { assert!(args.iter().any(|a| a == isolation), "{isolation} kept"); }
        assert_eq!(args.last().map(String::as_str), Some("-"), "the prompt still comes from stdin");
        assert!(args.iter().position(|a| a == "exec").unwrap() < args.iter().position(|a| a == setting).unwrap());
        let plain = codex_exec_args(None, None, Some(&profile(""))).unwrap();
        assert!(!plain.iter().any(|a| a.contains("developer_instructions")), "nothing is added without instructions");
        // The longest allowed instructions, even with characters that need escaping, fit on a Windows command line.
        let worst = "\"".repeat(chat_storage::MAX_INSTRUCTIONS_CHARS);
        assert!(codex_exec_args(None, None, Some(&profile(&worst))).is_ok());
    }

    #[test]
    fn simulation_reports_whether_instructions_would_be_sent() {
        assert!(simulated_reply("ana", "claude", &profile("Sé breve."), Language::Es).contains("9 caracteres"));
        assert!(simulated_reply("ana", "claude", &profile("Sé breve."), Language::Es).contains("--append-system-prompt-file"));
        assert!(simulated_reply("beto", "codex", &profile("Be brief."), Language::En).contains("developer_instructions"));
        assert!(simulated_reply("beto", "codex", &profile(""), Language::En).contains("no instructions"));
    }
}

#[cfg(test)]
mod skills_delivery_tests {
    use super::*;
    use skill_catalog::{SkillDoc, SkillOrigin, SkillSource};
    fn with_skills(instructions: &str, skills: &[(&str, &str, &str)]) -> AgentProfile {
        let docs = skills.iter().map(|(n, d, b)| SkillDoc { name: (*n).into(), description: (*d).into(), body: (*b).into(), ..SkillDoc::default() }).collect();
        let catalog = skill_catalog::resolve(&[SkillSource { origin: SkillOrigin::Agent, skills: docs, problems: vec![] }], &Default::default());
        AgentProfile { name: "ana".into(), instructions: instructions.into(), skills: catalog, skill_paths: None }
    }

    #[test]
    fn claude_receives_catalog_and_content_in_the_instructions_file() {
        let cwd = std::env::temp_dir().join(format!("sheansuke-skills-claude-{}", Uuid::new_v4()));
        fs::create_dir(&cwd).unwrap();
        let profile = with_skills("Sé breve.", &[("review", "Reviews code. Use on PRs.", "1. Read `$(whoami)` & %PATH%")]);
        let extra = claude_instructions_args(&cwd, Some(&profile)).unwrap();
        let written = fs::read_to_string(cwd.join(CLAUDE_INSTRUCTIONS_FILE)).unwrap();
        assert!(written.contains("<agent_instructions>\nSé breve.") && written.contains("# Skills"));
        assert!(written.contains("- review: Reviews code. Use on PRs.") && written.contains("<skill name=\"review\" origin=\"agent\">\n1. Read `$(whoami)` & %PATH%"));
        assert!(!extra.iter().any(|a| a.contains("whoami")), "skill text never goes on the command line");
        // Skills alone (no instructions) are still sent.
        let only = with_skills("", &[("x", "d", "b")]);
        assert!(instructions_text(Some(&only)).unwrap().starts_with("# Skills"));
        fs::remove_dir_all(cwd).unwrap();
    }

    #[test]
    fn codex_receives_skills_in_developer_instructions_and_fits_the_command_line() {
        let profile = with_skills("Rol", &[("review", "Reviews \"code\"", "Line 1\nLine 2")]);
        let args = codex_exec_args(None, None, Some(&profile)).unwrap();
        let setting = args.iter().find(|a| a.starts_with("developer_instructions=")).unwrap();
        let parsed: toml::Value = toml::from_str(setting).unwrap();
        let text = parsed["developer_instructions"].as_str().unwrap();
        assert!(text.contains("<skill name=\"review\" origin=\"agent\">\nLine 1\nLine 2") && text.contains("- review: Reviews \"code\""));
        // Worst case: maximum instructions and skills full of characters that need escaping. Content is reduced
        // until it fits; the catalog or the instructions are never cut mid-text.
        let heavy = "\"".repeat(skill_catalog::MAX_SKILL_BODY);
        let worst = with_skills(&"\\".repeat(chat_storage::MAX_INSTRUCTIONS_CHARS), &[("a", "d", &heavy), ("b", "d", &heavy)]);
        let args = codex_exec_args(None, None, Some(&worst)).unwrap();
        let setting = args.iter().find(|a| a.starts_with("developer_instructions=")).unwrap();
        assert!(setting.encode_utf16().count() <= 30_000);
        let text = toml::from_str::<toml::Value>(setting).unwrap()["developer_instructions"].as_str().unwrap().to_owned();
        assert!(text.contains("- a: d") && text.contains(&"\\".repeat(chat_storage::MAX_INSTRUCTIONS_CHARS)), "instructions and catalog survive");
        assert!(codex_exec_args(None, None, Some(&with_skills("", &[]))).unwrap().iter().all(|a| !a.contains("developer_instructions")), "nothing to send, nothing added");
    }

    #[test]
    fn with_file_tools_skills_travel_as_a_catalog_with_paths_to_read_on_demand() {
        let mut profile = with_skills("Rol", &[("review", "Reviews code.", "SECRET-BODY-1"), ("other", "Other.", "SECRET-BODY-2")]);
        profile.skill_paths = Some([("agent/review".to_owned(), "@skills/review/SKILL.md".to_owned())].into_iter().collect());
        let text = instructions_text(Some(&profile)).unwrap();
        assert!(text.contains("- review: Reviews code. | read: @skills/review/SKILL.md"), "{text}");
        assert!(!text.contains("SECRET-BODY"), "contents are read on demand, not pasted");
        assert!(!text.contains("- other:"), "a skill without a readable path is not offered");
        profile.skill_paths = None;
        assert!(instructions_text(Some(&profile)).unwrap().contains("SECRET-BODY-1"), "without file tools the old delivery is the fallback");
    }

    #[test]
    fn simulation_reports_the_skills_that_would_be_sent() {
        let profile = with_skills("", &[("a", "d", "b"), ("c", "d", "e")]);
        assert!(simulated_reply("ana", "claude", &profile, Language::Es).contains("Skills activas que se enviarían: 2."));
        let big = "x".repeat(skill_catalog::MAX_SKILL_BODY);
        let crowded = with_skills("", &[("a", "d", &big), ("b", "d", &big)]);
        assert!(simulated_reply("ana", "codex", &crowded, Language::En).contains("Active skills that would be sent: 2 (1 full, 1 catalog only)."));
        assert!(!simulated_reply("ana", "codex", &with_skills("hola", &[]), Language::En).contains("skills"));
    }
}

#[cfg(test)]
mod usage_tests {
    use super::*;
    #[test]
    fn provider_usage_is_reported_without_estimating_missing_values() {
        let codex = token_usage(&json!({"usage":{"input_tokens":120,"cached_input_tokens":80,"output_tokens":12}}), "codex").unwrap();
        assert_eq!((codex.input_tokens,codex.output_tokens,codex.cached_input_tokens),(Some(120),Some(12),Some(80)));
        let claude = token_usage(&json!({"usage":{"input_tokens":10,"output_tokens":5,"cache_read_input_tokens":70,"cache_creation_input_tokens":20}}), "claude").unwrap();
        assert_eq!((claude.input_tokens,claude.output_tokens,claude.cached_input_tokens,claude.cache_creation_input_tokens),(Some(10),Some(5),Some(70),Some(20)));
        assert!(token_usage(&json!({"usage":{}}), "codex").is_none());
        assert!(token_usage(&json!({}), "claude").is_none());
    }
}

#[cfg(test)]
mod references_tests {
    use super::*;
    fn item(kind: &'static str, path_only: Option<chat_refs::PathOnly>, truncated: bool) -> chat_refs::Attachment {
        chat_refs::Attachment { reference: "resources/a.md".into(), kind, path: "/x".into(), size: Some(3), content: Some("abc".into()), truncated, total_chars: Some(3), entries: (kind == "dir").then(|| vec!["a/".into()]), more_entries: None, path_only, note: String::new() }
    }
    #[test]
    fn simulation_says_how_each_reference_would_travel() {
        assert_eq!(references_summary(&[], Language::Es), "");
        let es = references_summary(&[item("file", None, false), item("file", Some(chat_refs::PathOnly::Binary), false), item("dir", None, false)], Language::Es);
        assert!(es.contains("contenido completo, 3 caracteres") && es.contains("solo ruta") && es.contains("carpeta, 1 entradas"), "{es}");
        assert!(references_summary(&[item("file", None, true)], Language::En).contains("content cut to 3 characters"));
    }
    #[test]
    fn the_prompt_note_explains_path_only_references() {
        assert!(chat_refs::REFERENCES_NOTE.contains("cannot open files") && chat_refs::REFERENCES_NOTE.contains("pathOnly"));
    }
}
