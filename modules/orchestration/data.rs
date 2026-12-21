use super::*;

/// Only providers with an isolated, tool-free analysis adapter can be used here.
pub(super) fn supports_impact_analysis(provider: &str) -> bool {
    matches!(provider, "codex" | "claude" | "antigravity")
}

/// A fresh empty workspace keeps the analysis away from the user's checkout.
struct AnalysisWorkspace(std::path::PathBuf);
impl AnalysisWorkspace {
    fn create() -> Result<Self, String> {
        let path = std::env::temp_dir().join(format!("sheansuke-impact-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir(&path).map_err(|_| "impactAi.providerFailed".to_owned())?;
        Ok(Self(path))
    }
}
impl Drop for AnalysisWorkspace {
    fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); }
}

/// One consented turn, with no department agent, project folders or app MCP tools.
/// Errors deliberately exclude CLI output, which can contain the submitted context.
pub(super) async fn impact_analysis(provider: &str, model: Option<&str>, effort: Option<&str>, prompt: &str) -> Result<String, String> {
    let failed = || "impactAi.providerFailed".to_owned();
    if !supports_impact_analysis(provider) || model.is_some_and(|m| !valid_model(m))
        || effort.is_some_and(|e| model.is_none() || !valid_effort(provider, e))
        || (provider == "antigravity" && effort.is_some()) { return Err(failed()); }
    let workspace = AnalysisWorkspace::create()?;
    let cwd = &workspace.0;
    match provider {
        "codex" => {
            let home = codex_home::prepare(false).map_err(|_| failed())?.ok_or_else(failed)?;
            let options = ChildOptions { env: vec![("CODEX_HOME".into(), home.to_string_lossy().into_owned())], ..ChildOptions::default() };
            let status = child_with("codex", &["login", "status"], cwd, None, &options).await.map_err(|_| failed())?;
            if !status.contains("Logged in using ChatGPT") { return Err(failed()); }
            let args = codex_exec_args(model, effort, None).map_err(|_| failed())?;
            let refs: Vec<&str> = args.iter().map(String::as_str).collect();
            let output = child_with("codex", &refs, cwd, Some(prompt), &options).await.map_err(|_| failed())?;
            let events: Vec<Value> = output.lines().filter_map(|line| serde_json::from_str(line).ok()).collect();
            if !events.iter().any(|v| v["type"] == "turn.completed") { return Err(failed()); }
            events.iter().rev().find(|v| v["type"] == "item.completed" && v["item"]["type"] == "agent_message")
                .and_then(|v| v["item"]["text"].as_str()).map(str::to_owned).ok_or_else(failed)
        }
        "claude" => {
            check_claude_auth(cwd).await.map_err(|_| failed())?;
            let mut args = vec!["-p", "--output-format", "stream-json", "--verbose", "--no-session-persistence", "--setting-sources", "", "--settings", r#"{"disableAllHooks":true}"#, "--strict-mcp-config", "--mcp-config", r#"{"mcpServers":{}}"#, "--tools", "", "--max-turns", "1"];
            if let Some(m) = model { args.extend(["--model", m]); }
            if let Some(e) = effort { args.extend(["--effort", e]); }
            let output = child("claude", &args, cwd, Some(prompt)).await.map_err(|_| failed())?;
            output.lines().filter_map(|line| serde_json::from_str::<Value>(line).ok())
                .find(|v| v["type"] == "result" && v["is_error"] == false)
                .and_then(|v| v["result"].as_str().map(str::to_owned)).ok_or_else(failed)
        }
        "antigravity" => {
            // ACP rejects all permission requests without a guard. The empty workspace has no project files.
            let turn = agy_acp::AcpTurn { cwd, add_dirs: &[], prompt: prompt.to_owned(), resume: None,
                images: vec![], model, servers: vec![], guard: None, watch: None, personal: false };
            agy_acp::turn(turn).await.map(|r| r.text).map_err(|_| failed())
        }
        _ => Err(failed()),
    }
}

#[cfg(test)]
mod impact_adapter_tests {
    use super::*;

    #[tokio::test]
    async fn unsupported_choices_are_rejected_before_starting_a_client() {
        assert!(supports_impact_analysis("codex") && supports_impact_analysis("claude") && supports_impact_analysis("antigravity"));
        assert!(!supports_impact_analysis("cursor"));
        assert!(impact_analysis("antigravity", Some("gemini-low"), Some("high"), "test").await.is_err());
        assert!(impact_analysis("codex", Some("--unsafe"), None, "test").await.is_err());
        assert!(impact_analysis("cursor", None, None, "test").await.is_err());
    }
}

/// Provider clients use their official on-disk sessions. Only runtime paths and explicit provider
/// configuration directories are inherited; caller-supplied options are added after this filter.
pub(super) fn sanitize_child(c: &mut Command) {
    fn allowed(key: &std::ffi::OsStr) -> bool {
        super::command_runner::safe_environment_key(key) ||
            ["CODEX_HOME", "CLAUDE_CONFIG_DIR", "XDG_CONFIG_HOME", "XDG_DATA_HOME", "XDG_CACHE_HOME"]
                .iter().any(|name| key.to_string_lossy().eq_ignore_ascii_case(name))
    }
    // exec_path may already have supplied an expanded PATH on Unix.
    let overrides: Vec<_> = c.as_std().get_envs().filter_map(|(key, value)|
        value.filter(|_| allowed(key)).map(|value| (key.to_owned(), value.to_owned()))).collect();
    c.env_clear().envs(std::env::vars_os().filter(|(key, _)| allowed(key))).envs(overrides);
}
pub(super) async fn child(
    name: &str,
    args: &[&str],
    cwd: &Path,
    input: Option<&str>,
) -> Result<String, String> {
    child_with(name, args, cwd, input, &ChildOptions::default()).await
}

/// Limits of one CLI run. Turns with file tools may wait for the user's approvals, so they get more time and room.
pub(super) struct ChildOptions { pub(super) timeout: Duration, pub(super) limit: usize, pub(super) env: Vec<(String, String)>,
    /// Report the run's live activity (each output line, and silences) in the Output log for this agent.
    pub(super) watch: Option<agent_activity::Watch> }
impl Default for ChildOptions { fn default() -> Self { Self { timeout: Duration::from_secs(90), limit: LIMIT, env: Vec::new(), watch: None } } }
impl ChildOptions {
    /// A turn with the app's file tools: up to 30 minutes and 8 MB of output (stream-json carries every tool result).
    /// CLAUDE_CODE_MCP_AUTO_BACKGROUND_MS (found in phase C.3): Claude Code 2.1.x moves an MCP call still running after
    /// 120 s to a background task and ends the turn without its result, which lost approvals answered after 2 minutes
    /// (file tools and app MCPs). Raised to the same limit as the tool timeout. Codex ignores both variables.
    pub(super) fn with_files() -> Self {
        let ms = (file_gate::TOOL_TIMEOUT_SECS * 1000).to_string();
        Self { timeout: Duration::from_secs(30 * 60), limit: 8 * 1024 * 1024, env: vec![("MCP_TOOL_TIMEOUT".into(), ms.clone()), ("CLAUDE_CODE_MCP_AUTO_BACKGROUND_MS".into(), ms)], watch: None }
    }
    pub(super) fn watched(mut self, watch: Option<agent_activity::Watch>) -> Self { self.watch = watch; self }
}

pub(super) async fn child_with(
    name: &str,
    args: &[&str],
    cwd: &Path,
    input: Option<&str>,
    options: &ChildOptions,
) -> Result<String, String> {
    let limit = options.limit;
    let mut c = exec_path::command(name);
    #[cfg(windows)]
    c.creation_flags(0x08000000); // CREATE_NO_WINDOW
    let status_on_stderr = name == "codex" && args == ["login", "status"];
    c.args(args)
        .current_dir(cwd)
        .kill_on_drop(true)
        // stderr is always read: for `codex login status` it is the answer; otherwise its last lines go with an error
        // so a failed run says why (before, every failure was the same generic text).
        .stderr(Stdio::piped())
        .stdout(if status_on_stderr {
            Stdio::null()
        } else {
            Stdio::piped()
        });
    sanitize_child(&mut c);
    for (key, value) in &options.env { c.env(key, value); }
    c.stdin(if input.is_some() {
        Stdio::piped()
    } else {
        Stdio::null()
    });
    let mut c = c
        .spawn()
        .map_err(|e| exec_path::spawn_error(name, &e))?;
    // Drained in the background (a full pipe would block the CLI); only the tail is kept.
    let stderr_tail = if status_on_stderr { None } else { c.stderr.take().map(|mut pipe| tokio::spawn(async move {
        let mut tail: Vec<u8> = Vec::new();
        let mut buf = [0u8; 4096];
        while let Ok(n) = pipe.read(&mut buf).await {
            if n == 0 { break; }
            tail.extend_from_slice(&buf[..n]);
            if tail.len() > 2 * STDERR_TAIL { tail.drain(..tail.len() - STDERR_TAIL); }
        }
        tail
    })) };
    let result = tokio::time::timeout(options.timeout, async {
        if let Some(s) = input {
            let mut writer = c.stdin.take().ok_or_else(|| io::Error::other("stdin"))?;
            writer.write_all(s.as_bytes()).await?;
        }
        let mut data = Vec::new();
        if status_on_stderr {
            c.stderr
                .take()
                .ok_or_else(|| io::Error::other("stderr"))?
                .take(limit as u64 + 1)
                .read_to_end(&mut data)
                .await?;
        } else if let Some(watch) = &options.watch {
            // Line by line, so each event reaches the Output log while the run goes on.
            use tokio::io::AsyncBufReadExt;
            let tracker = agent_activity::Tracker::start(watch.clone(), name);
            let mut reader = tokio::io::BufReader::new(c.stdout.take().ok_or_else(|| io::Error::other("stdout"))?.take(limit as u64 + 1));
            let mut line = Vec::new();
            loop {
                line.clear();
                if reader.read_until(b'\n', &mut line).await? == 0 { break; }
                data.extend_from_slice(&line);
                tracker.line(&line);
            }
        } else {
            c.stdout
                .take()
                .ok_or_else(|| io::Error::other("stdout"))?
                .take(limit as u64 + 1)
                .read_to_end(&mut data)
                .await?;
        }
        if data.len() > limit {
            return Err(io::Error::other("Output too large"));
        }
        let status = c.wait().await?;
        Ok::<_, io::Error>((
            status.success(),
            String::from_utf8_lossy(&data).into_owned(),
        ))
    })
    .await;
    if result.is_err() { let _ = c.start_kill(); }
    let detail = match stderr_tail {
        Some(task) if !matches!(result, Ok(Ok((true, _)))) => {
            // A process the CLI started can keep the pipe open: wait briefly, then stop reading.
            let abort = task.abort_handle();
            let tail = tokio::time::timeout(Duration::from_secs(2), task).await.ok().and_then(Result::ok);
            abort.abort();
            tail.map(|t| stderr_detail(&t)).unwrap_or_default()
        }
        _ => String::new(),
    };
    match result {
        Ok(Ok((true, data))) => Ok(data),
        Ok(Ok((false, _))) => Err(format!(
            "{name} terminó con un error. Revisa el modelo solicitado, inicio de sesión, red y cupo en su cliente oficial.{detail}"
        )),
        Ok(Err(_)) => Err(format!("No pude leer una respuesta válida de {name}.{detail}")),
        Err(_) => Err(format!(
            "{name} no respondió antes del límite de {} segundos.{detail}", options.timeout.as_secs()
        )),
    }
}

/// Bytes of a CLI's stderr kept for an error message.
const STDERR_TAIL: usize = 2048;

/// The last lines of a CLI's stderr, as one short note for an error (empty when it wrote nothing). Lines that look
/// like they carry a credential are left out.
pub(super) fn stderr_detail(tail: &[u8]) -> String {
    let text = String::from_utf8_lossy(tail);
    let lines: Vec<&str> = text.lines().map(str::trim).filter(|l| !l.is_empty()).filter(|l| {
        let low = l.to_ascii_lowercase();
        !["token", "api_key", "apikey", "authorization", "bearer", "secret", "password"].iter().any(|k| low.contains(k))
    }).collect();
    let mut kept: Vec<&str> = lines.iter().rev().take(6).copied().collect();
    kept.reverse();
    let joined = kept.join(" | ");
    if joined.is_empty() { return String::new(); }
    let cut: String = joined.chars().rev().take(600).collect::<Vec<_>>().into_iter().rev().collect();
    format!(" Detalle del CLI: {cut}")
}
pub(super) fn output_text(s: &str) -> Result<String, String> {
    if s.trim().is_empty() || s.len() > 16_384 {
        Err("La respuesta del agente está vacía o excede el límite.".into())
    } else {
        Ok(s.trim().to_owned())
    }
}
#[derive(Debug, Clone, Default, Serialize)]
pub(super) struct TokenUsage {
    pub(super) input_tokens: Option<u64>,
    pub(super) output_tokens: Option<u64>,
    pub(super) cached_input_tokens: Option<u64>,
    pub(super) cache_creation_input_tokens: Option<u64>,
}

/// The model a Claude stream says it runs (its `system`/`init` event), if this event is that one.
pub(super) fn claude_init_model(value: &Value) -> Option<&str> {
    if value["type"] != "system" || value["subtype"] != "init" { return None; }
    value["model"].as_str()
}

pub(super) fn token_usage(value: &Value, agent: &str) -> Option<TokenUsage> {
    let usage = value.get("usage")?.as_object()?;
    let input = usage.get("input_tokens").and_then(Value::as_u64);
    let output = usage.get("output_tokens").and_then(Value::as_u64);
    let cached = usage.get(if agent == "codex" { "cached_input_tokens" } else { "cache_read_input_tokens" }).and_then(Value::as_u64);
    let created = usage.get("cache_creation_input_tokens").and_then(Value::as_u64);
    if input.is_none() && output.is_none() && cached.is_none() && created.is_none() { return None; }
    Some(TokenUsage { input_tokens: input, output_tokens: output, cached_input_tokens: cached, cache_creation_input_tokens: created })
}

/// The agent that takes a turn, as the user configured it. Instructions and skills may be empty.
/// `skills` is the resolved catalog (own skills now; department and folder skills from phase B.3), read once when
/// the turn or the flow starts.
#[derive(Debug, Clone, Default)]
pub(super) struct AgentProfile { pub(super) name: String, pub(super) instructions: String, pub(super) skills: Vec<skill_catalog::CatalogEntry>,
    /// Set when the turn has the app's file tools (phase C.1): path of each active skill's SKILL.md, keyed by
    /// "<origin key>/<name>". Skills are then listed with their paths and read on demand instead of pasted.
    pub(super) skill_paths: Option<HashMap<String, String>>,
    /// The skills budget the user chose in Settings, read when the turn starts like the catalog itself.
    pub(super) skills_budget: skill_catalog::SkillsBudget,
    /// The enabled guardrails (guidance only) of the agent's department and of the agent, read with the rest when the
    /// turn or the flow starts. They go last in the system text and are never cut by the skills budget.
    pub(super) department_guardrails: Vec<String>, pub(super) agent_guardrails: Vec<String> }
impl AgentProfile {
    pub(super) fn of(agent: &chat_storage::DepartmentAgent) -> Self {
        let (department_guardrails, agent_guardrails) = guardrail_store::active_for_agent(&agent.id, agent.department_id.as_deref());
        Self { name: agent.name.clone(), instructions: agent.instructions.clone(), skills: skill_store::catalog_for_turn(&agent.id), skill_paths: None, skills_budget: skill_store::skills_budget(), department_guardrails, agent_guardrails }
    }
    /// Characters the guardrails add to every turn (0 without enabled rules).
    pub(super) fn guardrails_chars(&self) -> usize { guardrail_store::prompt_block(&self.department_guardrails, &self.agent_guardrails).map_or(0, |b| b.chars().count()) }
    /// How many active skills go with their full content, as catalog only, or not at all, within `budget`.
    pub(super) fn skills_summary(&self) -> (usize, usize, usize) {
        let mut entries = self.skills.clone();
        skill_catalog::plan_delivery(&mut entries, self.skills_budget.limit());
        let count = |d: skill_catalog::Delivery| entries.iter().filter(|e| e.delivery == Some(d)).count();
        (count(skill_catalog::Delivery::Full), count(skill_catalog::Delivery::CatalogOnly), count(skill_catalog::Delivery::Omitted))
    }
}

/// Text handed to the provider as system/developer instructions, or None when the agent has neither instructions
/// nor active skills. Skills use the standard budget (see `agent_text`).
pub(super) fn instructions_text(profile: Option<&AgentProfile>) -> Option<String> { agent_text(profile, profile.map_or(usize::MAX, |p| if p.skill_paths.is_some() { skill_catalog::on_demand_budget(p.skills_budget.limit()) } else { p.skills_budget.limit() })) }

/// The agent's instructions followed by its skills, with at most `skills_budget` characters of skills, and then its
/// guardrails (department rules first), which are always complete.
/// Until agents have file tools (phase C) a skill cannot be loaded on demand, so the catalog and the content of
/// active skills travel here, every turn, within the budget; what does not fit goes as catalog only.
/// The user's text is wrapped and passed as data to the client (file or escaped config value); it is never
/// run through a shell. Control characters other than line breaks and tabs are dropped as a last guard.
pub(super) fn agent_text(profile: Option<&AgentProfile>, skills_budget: usize) -> Option<String> {
    let profile = profile?;
    let text: String = profile.instructions.chars().filter(|c| !c.is_control() || matches!(c, '\n' | '\t')).collect();
    let text = text.trim();
    let instructions = (!text.is_empty()).then(|| format!("# Agent instructions\nYou are the agent \"{name}\" in Sheansuke Agents. The user wrote the instructions below to define your role, personality, goal, responsibilities and way of working. Follow them in every turn, unless they contradict the constraints of the current task (for example: tools are disabled or files must not be modified).\n\n<agent_instructions>\n{text}\n</agent_instructions>", name = profile.name));
    let skills = match &profile.skill_paths {
        Some(paths) => skill_catalog::skills_prompt_on_demand(&profile.skills, skills_budget, |e| paths.get(&format!("{}/{}", e.origin_key, e.name)).cloned()),
        None => skill_catalog::skills_prompt_within(&profile.skills, skills_budget),
    }
        .map(|s| s.chars().filter(|c| !c.is_control() || matches!(c, '\n' | '\t')).collect::<String>());
    // The guardrails go last (models weigh the end of the text), outside the skills budget.
    let guardrails = guardrail_store::prompt_block(&profile.department_guardrails, &profile.agent_guardrails);
    let parts: Vec<String> = [instructions, skills, guardrails].into_iter().flatten().collect();
    (!parts.is_empty()).then(|| parts.join("\n\n"))
}

/// TOML basic string for a `-c key=value` override: every character that TOML does not allow raw is escaped.
fn toml_basic_string(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('"');
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            '\r' => out.push_str("\\r"),
            c if c.is_control() => out.push_str(&format!("\\u{:04X}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}


/// Arguments for an isolated `codex exec` turn (no user config, read-only sandbox, no shell or apps).
/// Instructions travel as Codex's own `developer_instructions` setting, a developer message separate from the
/// prompt; the prompt itself still goes through stdin (`-`).
pub(super) fn codex_exec_args(model: Option<&str>, effort: Option<&str>, profile: Option<&AgentProfile>) -> Result<Vec<String>, String> {
    let mut args: Vec<String> = [
            "-a",
            "never",
            "exec",
            "--ignore-user-config",
            "--disable", "shell_tool", "--disable", "unified_exec",
            "--disable", "apps", "--disable", "computer_use", "--disable", "browser_use",
            "--disable", "view_image", "--disable", "multi_agent",
            // `--disable multi_agent` is deprecated and no longer removes the sub-agent tools and prompts (~2.5k
            // tokens per turn, codex-cli 0.172); this setting does.
            "-c", "agents.enabled=false",
            // The turn folder lives under the app's root: without this, Codex would send the AGENTS.md of the folders
            // above it (the app's own project instructions in development) to every agent.
            "-c", "project_doc_max_bytes=0",
            "--ephemeral",
            "--skip-git-repo-check",
            "-s",
            "read-only",
            "--json",
            "-",
        ].iter().map(|s| s.to_string()).collect();
    if let Some(model) = model { args.splice(3..3, ["--model".to_owned(), model.to_owned()]); }
    if let Some(value) = effort { args.splice(3..3, ["-c".to_owned(), format!("model_reasoning_effort=\"{value}\"")]); }
    // The whole setting must fit on a Windows command line. Normal text fits with the configured skills budget;
    // text that needs a lot of escaping (many quotes or backslashes), or a high or absent limit, is retried with
    // less skill content. The cut is never silent: it goes to the Output log.
    let configured = profile.map_or(skill_catalog::SKILLS_PROMPT_BUDGET, |p| p.skills_budget.limit());
    for skills_budget in skill_catalog::codex_fallback_budgets(configured) {
        let Some(text) = agent_text(profile, skills_budget) else { return Ok(args) };
        let setting = format!("developer_instructions={}", toml_basic_string(&text));
        if setting.encode_utf16().count() <= skill_catalog::CODEX_ARG_LIMIT {
            if skills_budget < configured {
                eprintln!("[sheansuke] Codex: skills reducidas a {skills_budget} caracteres para caber en la línea de comandos.");
                let name = profile.map(|p| p.name.as_str()).unwrap_or_default();
                agent_output::push(agent_output::Event::new("chat", "chat.skillsReduced", "warning").agent("", name).detail(skills_budget.to_string()));
            }
            args.splice(3..3, ["-c".to_owned(), setting]);
            return Ok(args);
        }
    }
    Err("Las instrucciones del agente son demasiado largas para pasarlas a Codex. Acórtalas.".into())
}

/// File name, inside the turn's private working folder, that holds the instructions for Claude.
pub(super) const CLAUDE_INSTRUCTIONS_FILE: &str = "agent-instructions.md";

/// Writes the instructions to the turn folder and returns the Claude flags that append them to its system prompt.
/// A file avoids command-line length limits and any quoting of the user's text. Isolation is unchanged: this only
/// adds text; --setting-sources "", --strict-mcp-config and the tool limits still apply.
pub(super) fn claude_instructions_args(cwd: &Path, profile: Option<&AgentProfile>) -> Result<Vec<String>, String> {
    let Some(text) = instructions_text(profile) else { return Ok(Vec::new()) };
    let file = cwd.join(CLAUDE_INSTRUCTIONS_FILE);
    new_file(&file, text.as_bytes()).map_err(|_| "No pude preparar las instrucciones del agente para Claude.".to_owned())?;
    Ok(vec!["--append-system-prompt-file".to_owned(), file.to_string_lossy().into_owned()])
}

/// The instructions file is only needed while Claude starts; it is removed afterwards (best effort) so no copy
/// of the user's text stays in the turn folder.
pub(super) fn discard_instructions_file(cwd: &Path) { let _ = fs::remove_file(cwd.join(CLAUDE_INSTRUCTIONS_FILE)); }

/// Settings that give Codex the app's file tools (phase C.1) for one turn: the MCP server URL with the turn's token,
/// a tool timeout long enough for the user's approvals, and "approve" so Codex itself does not ask (it cannot ask
/// in exec mode and would cancel the call): the app enforces the rules and asks the user inside each call.
/// The sandbox stays read-only and shell tools stay disabled, so Codex cannot change files any other way.
pub(super) fn codex_file_args(url: &str) -> Vec<String> {
    let server = format!("mcp_servers.{}", file_gate::SERVER_NAME);
    vec!["-c".into(), format!("{server}.url=\"{url}\""), "-c".into(), format!("{server}.tool_timeout_sec={}", file_gate::TOOL_TIMEOUT_SECS), "-c".into(), format!("{server}.default_tools_approval_mode=\"approve\"")]
}

/// Same, with the app's MCP servers of the turn (phase C.3), served by the app under the file tools URL.
#[allow(clippy::too_many_arguments)]
pub(super) async fn codex_reply_tools(cwd: &Path, prompt: &str, model: Option<&str>, effort: Option<&str>, profile: Option<&AgentProfile>, files: Option<&str>, servers: &[String], watch: Option<agent_activity::Watch>, images: &[chat_refs::ImageFile]) -> Result<(String, Option<TokenUsage>), String> {
    codex_reply_thread(cwd, prompt, model, effort, profile, files, servers, watch, CodexThread::Ephemeral, images).await.map(|r| (r.text, r.usage))
}

/// How a Codex turn relates to a saved Codex session (the chat sessions of agents_chat::codex_sessions).
#[derive(Clone, Copy)]
pub(super) enum CodexThread<'a> {
    /// Nothing is kept (flows, isolated turns): `--ephemeral`.
    Ephemeral,
    /// Starts a session that later turns can resume.
    New,
    /// Continues this saved session: same prefix, so the provider's prompt cache applies.
    Resume(&'a str),
}
/// A Codex reply. On a resumed session `usage` is Codex's total for the whole session, not for this turn.
pub(super) struct CodexReply { pub(super) text: String, pub(super) usage: Option<TokenUsage>, pub(super) thread_id: Option<String> }

/// Whether a failed resume never reached the model (the saved session is gone), so a fresh turn can replace it.
pub(super) fn codex_session_missing(error: &str) -> bool { error.contains("no rollout found") || error.contains("thread/resume failed") }

/// The extra settings of every app Codex turn that depend on the Codex provider setting: without the personal
/// config the user's skills catalog is left out (the agent's own skills travel in developer_instructions).
pub(super) fn codex_profile_args(personal: bool) -> Vec<String> {
    if personal { Vec::new() } else { vec!["-c".into(), "skills.include_instructions=false".into()] }
}

#[allow(clippy::too_many_arguments)]
pub(super) async fn codex_reply_thread(cwd: &Path, prompt: &str, model: Option<&str>, effort: Option<&str>, profile: Option<&AgentProfile>, files: Option<&str>, servers: &[String], watch: Option<agent_activity::Watch>, thread: CodexThread<'_>, images: &[chat_refs::ImageFile]) -> Result<CodexReply, String> {
    let mut args = codex_exec_args(model, effort, profile)?;
    let at = args.iter().position(|a| a == "exec").map_or(0, |i| i + 1);
    // A turn on a local Ollama model (see modules/ollama): no ChatGPT login, no personal config, and the provider is given to this one
    // process with `-c` overrides, with its own empty CODEX_HOME so nothing of the user's or the app's Codex home is read or written.
    let local = ollama::active();
    let personal = codex_home::personal_config() && local.is_none();
    let mut extra = codex_profile_args(personal);
    let local_home = match &local {
        Some(_) => {
            let folder = ollama::codex_home(&chat_storage::app_root().map_err(|e| e.to_string())?);
            fs::create_dir_all(&folder).map_err(|e| format!("No pude crear la carpeta de Codex para Ollama ({}): {e}", folder.display()))?;
            Some(folder)
        }
        None => None,
    };
    if let (Some(local), Some(folder)) = (&local, &local_home) {
        let catalog = local_model_catalog(cwd, folder, &local.model).await;
        extra.extend(ollama::codex_args(&local.base, catalog.as_deref()));
    }
    if let Some(url) = files {
        extra.extend(codex_file_args(url));
        extra.extend(app_mcp::codex_args(url, servers, file_gate::TOOL_TIMEOUT_SECS));
    }
    // Images are options of `codex exec` (written as --image=<file> so the prompt that follows is not taken as one more file).
    extra.extend(images.iter().map(|image| format!("--image={}", image.path.display())));
    args.splice(at..at, extra);
    if !matches!(thread, CodexThread::Ephemeral) { args.retain(|a| a != "--ephemeral"); }
    if let CodexThread::Resume(id) = thread {
        // `codex exec [options] resume <id> -`: the options stay the same as the first turn's, so the prefix matches.
        let last = args.len() - 1;
        args.splice(last..last, ["resume".to_owned(), id.to_owned()]);
    }
    let home = if local.is_some() { local_home } else { codex_home::prepare(personal)? };
    let env: Vec<(String, String)> = home.iter().map(|h| ("CODEX_HOME".to_owned(), h.to_string_lossy().into_owned())).collect();
    let mut options = if files.is_some() { ChildOptions::with_files() } else { ChildOptions::default() }.watched(watch);
    options.env.extend(env.iter().cloned());
    if local.is_some() { options.timeout = ollama::TURN_TIMEOUT; }
    if local.is_none() {
        let status = child_with("codex", &["login", "status"], cwd, None, &ChildOptions { env, ..ChildOptions::default() }).await;
        let status = status?;
        if !status.contains("Logged in using ChatGPT") {
            return Err(
                "Codex no confirmó una sesión de ChatGPT. No usé una API como alternativa.".into(),
            );
        }
    }
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let result = child_with("codex", &args, cwd, Some(prompt), &options).await;
    let result = result.map_err(|e| if local.is_some() && e.contains("no respondió antes del límite") { local_timeout_message(&e) } else { e })?;
    let mut completed = false;
    let mut message = None;
    let mut usage = None;
    let mut thread_id = None;
    for line in result.lines() {
        let Ok(v) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        match v["type"].as_str() {
            Some("thread.started") => thread_id = v["thread_id"].as_str().map(str::to_owned),
            Some("turn.completed") => { completed = true; usage = token_usage(&v, "codex"); },
            Some("item.completed") if v["item"]["type"] == "agent_message" => {
                message = v["item"]["text"].as_str().map(str::to_owned)
            }
            _ => (),
        }
    }
    if !completed {
        return Err("Codex no confirmó que terminó la ejecución.".into());
    }
    output_text(message.as_deref().unwrap_or_default()).map(|text| CodexReply { text, usage, thread_id })
}
/// The error of a local-model turn that hit the time limit: says what to check instead of a bare timeout.
pub(super) fn local_timeout_message(error: &str) -> String {
    format!("{error} El modelo local no contestó a tiempo: comprueba que Ollama sigue en marcha (`ollama ps`) y que el equipo tiene memoria libre, o prueba un modelo más pequeño. / The local model did not answer in time: check that Ollama is still running (`ollama ps`) and that the computer has free memory, or try a smaller model.")
}

/// Codex has no metadata for a local model and warns about it on every turn. This writes (once per Codex version and model)
/// a model catalog that describes it, copied from the installed Codex's own bundled one, and returns its path. None when it
/// cannot be made: the turn then runs as before, with the context flags only.
async fn local_model_catalog(cwd: &Path, home: &Path, model: &str) -> Option<String> {
    let env = vec![("CODEX_HOME".to_owned(), home.to_string_lossy().into_owned())];
    let options = ChildOptions { env, ..ChildOptions::default() };
    let version = child_with("codex", &["--version"], cwd, None, &options).await.ok()?;
    let clean = |text: &str| -> String { text.trim().chars().map(|c| if c.is_ascii_alphanumeric() || c == '.' || c == '-' { c } else { '_' }).collect() };
    let path = home.join(format!("catalog-{}-{}.json", clean(&version), clean(model)));
    if !path.is_file() {
        let bundled = child_with("codex", &["debug", "models"], cwd, None, &options).await.ok()?;
        let catalog = ollama::catalog_for(&serde_json::from_str::<Value>(&bundled).ok()?, model)?;
        fs::write(&path, serde_json::to_vec(&catalog).ok()?).ok()?;
    }
    Some(path.to_string_lossy().into_owned())
}

pub(super) async fn check_claude_auth(cwd: &Path) -> Result<(), String> {
    let auth = child("claude", &["auth", "status", "--json"], cwd, None).await?;
    let auth: Value =
        serde_json::from_str(&auth).map_err(|_| "No pude verificar la sesión de Claude.")?;
    if auth["loggedIn"] != true
        || auth["authMethod"] != "claude.ai"
        || auth["apiProvider"] != "firstParty"
        || !matches!(
            auth["subscriptionType"].as_str(),
            Some("pro" | "max" | "ultra" | "team" | "enterprise")
        )
    {
        return Err(
            "Claude no confirmó una suscripción compatible. No usé una API como alternativa."
                .into(),
        );
    }
    Ok(())
}
/// Removes terminal colour/cursor sequences from a CLI's text.
pub(super) fn strip_ansi(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\u{1b}' && chars.peek() == Some(&'[') {
            chars.next();
            while let Some(n) = chars.next() { if ('@'..='~').contains(&n) { break; } }
        } else { out.push(c); }
    }
    out
}
/// `agy usage` lines are "<name>\t<label>\t<percent> remaining\t<reset time>": the quota left becomes a used percentage.
fn parse_agy_usage(text: &str) -> Vec<UsageWindow> {
    text.lines().filter_map(|line| {
        let cells: Vec<&str> = line.split('\t').map(str::trim).collect();
        let left: f64 = cells.iter().find_map(|c| c.strip_suffix('%')?.trim().parse().ok())?;
        if !(0.0..=100.0).contains(&left) { return None; }
        let weekly = cells.iter().any(|c| c.to_ascii_lowercase().contains("weekly"));
        Some(UsageWindow { kind: if weekly { "weekly".into() } else { "primary".into() }, used_percent: 100.0 - left, window_minutes: weekly.then_some(10080),
            resets_at: cells.iter().find(|c| c.len() >= 16 && c.as_bytes()[0].is_ascii_digit() && c.contains('T')).map(|c| (*c).to_owned()) })
    }).collect()
}
pub(super) fn valid_model(model: &str) -> bool {
    !model.is_empty() && model.len() <= 100 && model.as_bytes()[0].is_ascii_alphanumeric()
        && model.bytes().all(|c| c.is_ascii_alphanumeric() || b"-_.[]".contains(&c))
}
#[derive(Serialize)]
pub struct ModelChoice { pub(super) id: String, pub(super) label: String, pub(super) efforts: Vec<String>, #[serde(rename = "isDefault", skip_serializing_if = "std::ops::Not::not")] pub(super) is_default: bool }
pub(super) async fn list_models(agent: &str) -> Result<Vec<ModelChoice>, String> {
    if agent == "antigravity" {
        let cwd = std::env::temp_dir();
        let text = child("agy", &["models"], &cwd, None).await?;
        return Ok(parse_agy_models(&text));
    }
    let mut command = match agent {
        "codex" => { let mut c = exec_path::command("codex"); c.args(["app-server", "--listen", "stdio://"]); c },
        "claude" => { let mut c = exec_path::command("claude"); c.args(["-p", "--input-format", "stream-json", "--output-format", "stream-json", "--verbose", "--no-session-persistence", "--setting-sources", "", "--settings", r#"{"disableAllHooks":true}"#, "--strict-mcp-config", "--mcp-config", r#"{"mcpServers":{}}"#, "--tools", ""]); c },
        _ => return Err("Agente desconocido.".into()),
    };
    #[cfg(windows)] command.creation_flags(0x08000000);
    sanitize_child(&mut command);
    let mut process = command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).kill_on_drop(true).spawn().map_err(|_| "No pude iniciar el cliente para consultar modelos.".to_owned())?;
    let mut stdin = process.stdin.take().ok_or("No pude consultar el cliente.")?;
    let stdout = process.stdout.take().ok_or("No pude consultar el cliente.")?;
    let request = if agent == "codex" { json!({"id":1,"method":"initialize","params":{"clientInfo":{"name":"sheansuke-agents","version":"0.1.0"}}}) } else { json!({"type":"control_request","request_id":"models-1","request":{"subtype":"initialize"}}) };
    stdin.write_all(format!("{request}\n").as_bytes()).await.map_err(|_| "No pude consultar el cliente.")?;
    let result = tokio::time::timeout(Duration::from_secs(15), async {
        let mut lines = BufReader::new(stdout.take(1024 * 1024)).lines();
        while let Some(line) = lines.next_line().await.map_err(|_| "Respuesta inválida del cliente.")? {
            let Ok(value) = serde_json::from_str::<Value>(&line) else { continue };
            if agent == "codex" && value["id"] == 1 {
                if value.get("error").is_some() { return Err("Codex rechazó la consulta de modelos."); }
                stdin.write_all(b"{\"method\":\"initialized\",\"params\":{}}\n{\"id\":2,\"method\":\"model/list\",\"params\":{\"limit\":100}}\n").await.map_err(|_| "No pude consultar Codex.")?;
            } else if agent == "codex" && value["id"] == 2 {
                return value["result"]["data"].as_array().cloned().ok_or("Codex no devolvió modelos.");
            } else if agent == "claude" && value["type"] == "control_response" && value["response"]["request_id"] == "models-1" {
                return value["response"]["response"]["models"].as_array().cloned().ok_or("Claude no devolvió modelos.");
            }
        }
        Err("El cliente terminó sin devolver modelos.")
    }).await.map_err(|_| "La consulta de modelos agotó el tiempo.")??;
    Ok(parse_model_choices(agent, result))
}
fn parse_agy_models(text: &str) -> Vec<ModelChoice> {
    let mut models = Vec::new();
    for line in text.lines() {
        let Some((id, label)) = line.trim().split_once(char::is_whitespace) else { continue };
        if !valid_model(id) || label.trim().is_empty() || models.iter().any(|m: &ModelChoice| m.id == id) { continue; }
        models.push(ModelChoice { id: id.to_owned(), label: label.trim().chars().take(100).collect(), efforts: Vec::new(), is_default: false });
    }
    models
}
#[cfg(test)]
mod agy_model_tests {
    use super::*;
    #[test]
    fn agent_programs_never_inherit_api_keys_or_cloud_credentials() {
        let mut command = Command::new("agy");
        let secrets = ["GEMINI_API_KEY", "GOOGLE_API_KEY", "GOOGLE_APPLICATION_CREDENTIALS", "AGY_ADC_AUTH", "OPENAI_API_KEY", "ANTHROPIC_API_KEY", "AWS_SECRET_ACCESS_KEY", "NPM_TOKEN"];
        for var in secrets { command.env(var, "x"); }
        command.env("PATH", "runtime-path");
        sanitize_child(&mut command);
        for var in secrets { assert!(!command.as_std().get_envs().any(|(k, v)| k == var && v.is_some()), "{var} must be removed"); }
        assert!(command.as_std().get_envs().any(|(k, v)| k.to_string_lossy().eq_ignore_ascii_case("PATH") && v == Some(std::ffi::OsStr::new("runtime-path"))));
    }
    #[test]
    fn agy_usage_becomes_a_used_percentage_and_ansi_is_stripped() {
        let windows = parse_agy_usage("Gemini Models\tWeekly Limit Remaining\t95%\t2026-12-14T17:34:30Z\n");
        assert_eq!(windows.len(), 1);
        assert_eq!((windows[0].kind.as_str(), windows[0].used_percent, windows[0].window_minutes), ("weekly", 5.0, Some(10080)));
        assert_eq!(windows[0].resets_at.as_deref(), Some("2026-12-14T17:34:30Z"));
        assert!(parse_agy_usage("not a table\nGemini\tRemaining\t120%\t").is_empty());
        assert_eq!(strip_ansi("\u{1b}[1mhola\u{1b}[0m mundo"), "hola mundo");
    }
    #[test]
    fn parses_documented_model_list_without_inventing_efforts() {
        let models = parse_agy_models("gemini-4-neon-high   Gemini 4 Neon (High)\ngemini-4-neon-high   duplicate\n--invalid  Invalid\n");
        assert_eq!(models.len(), 1);
        assert_eq!(models[0].id, "gemini-4-neon-high");
        assert_eq!(models[0].label, "Gemini 4 Neon (High)");
        assert!(models[0].efforts.is_empty());
    }
}
pub(super) fn valid_effort(agent: &str, effort: &str) -> bool {
    match agent {
        "codex" => matches!(effort, "none" | "minimal" | "low" | "medium" | "high" | "xhigh" | "max" | "ultra"),
        "claude" | "antigravity" => matches!(effort, "low" | "medium" | "high" | "xhigh" | "max"),
        _ => false,
    }
}
pub(super) fn parse_model_choices(agent: &str, values: Vec<Value>) -> Vec<ModelChoice> {
    let mut models = Vec::new();
    for value in values {
        if agent == "codex" && value["hidden"] == true { continue; }
        let id = if agent == "codex" { value["model"].as_str() } else { value["value"].as_str() };
        let Some(id) = id.filter(|id| valid_model(id) && *id != "default") else { continue; };
        let label = value["displayName"].as_str().unwrap_or(id);
        let effort_values = if agent == "codex" { &value["supportedReasoningEfforts"] } else { &value["supportedEffortLevels"] };
        let efforts = effort_values.as_array().map(|items| items.iter().filter_map(|item| {
            let effort = if agent == "codex" { item["reasoningEffort"].as_str() } else { item.as_str() }?;
            valid_effort(agent, effort).then(|| effort.to_owned())
        }).collect()).unwrap_or_default();
        if !models.iter().any(|m: &ModelChoice| m.id == id) { models.push(ModelChoice { id:id.to_string(), label:label.chars().take(100).collect(), efforts, is_default: agent == "codex" && value["isDefault"] == true }); }
    }
    models
}


#[derive(Debug, Clone, Serialize)]
pub(super) struct UsageWindow {
    pub(super) kind: String,
    pub(super) used_percent: f64,
    pub(super) window_minutes: Option<u64>,
    pub(super) resets_at: Option<String>,
}

pub(super) fn parse_usage_windows(agent: &str, response: &Value) -> Vec<UsageWindow> {
    let mut windows = Vec::new();
    if agent == "codex" {
        let bucket = response.pointer("/rateLimitsByLimitId/codex").filter(|v| v.is_object())
            .unwrap_or(&response["rateLimits"]);
        for kind in ["primary", "secondary"] {
            let item = &bucket[kind];
            if let Some(percent) = item["usedPercent"].as_f64().filter(|v| v.is_finite() && *v >= 0.0) {
                windows.push(UsageWindow { kind: kind.into(), used_percent: percent, window_minutes: item["windowDurationMins"].as_u64(), resets_at: item["resetsAt"].as_i64().filter(|v| *v > 0).map(|v| v.to_string()) });
            }
        }
    } else if agent == "claude" {
        for (kind, minutes) in [("five_hour", 300), ("seven_day", 10080)] {
            let item = &response["rate_limits"][kind];
            if let Some(percent) = item["utilization"].as_f64().filter(|v| v.is_finite() && *v >= 0.0) {
                windows.push(UsageWindow { kind: kind.into(), used_percent: percent, window_minutes: Some(minutes), resets_at: item["resets_at"].as_str().map(str::to_owned) });
            }
        }
    }
    windows
}

/// Providers whose plan limits the app can read (Ollama runs locally and has none).
pub(super) const QUOTA_PROVIDERS: [&str; 3] = ["codex", "claude", "antigravity"];
/// A reading older than this is read again before a coordinator turn (the office and the dashboard read every 5 minutes).
const QUOTA_REFRESH_SECS: u64 = 10 * 60;
/// A reading older than this is shown to the coordinator as stale.
const QUOTA_STALE_SECS: u64 = 30 * 60;
/// Longest wait for fresh readings before a coordinator turn; slower readings finish in the background for the next turn.
const QUOTA_WAIT: Duration = Duration::from_secs(12);
/// A remaining percentage at or below this is "exhausted"; below CRITICAL it is "low" (same thresholds as the dashboard).
const QUOTA_EXHAUSTED: f64 = 1.0;
const QUOTA_LOW: f64 = 20.0;

/// The last SUCCESSFUL reading of each provider's plan limits and when it was taken (Unix seconds). Only percentages, window
/// lengths and reset times: nothing secret. Every reading the app makes (office, dashboard, coordinator) lands here.
static USAGE_CACHE: std::sync::LazyLock<std::sync::Mutex<HashMap<String, (u64, Vec<UsageWindow>)>>> = std::sync::LazyLock::new(Default::default);

pub(super) fn usage_now() -> u64 { std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0) }
fn cached_usage(agent: &str) -> Option<(u64, Vec<UsageWindow>)> { USAGE_CACHE.lock().ok()?.get(agent).cloned() }
fn remember_usage(agent: &str, at: u64, windows: &[UsageWindow]) {
    if let Ok(mut cache) = USAGE_CACHE.lock() { cache.insert(agent.to_owned(), (at, windows.to_vec())); }
}

/// Unix seconds of an ISO 8601 / RFC 3339 instant ("2026-12-14T17:34:30Z", fractions and offsets allowed) or of epoch seconds.
fn instant_secs(raw: &str) -> Option<i64> {
    let raw = raw.trim();
    if !raw.is_empty() && raw.bytes().all(|b| b.is_ascii_digit()) { return raw.parse().ok(); }
    let b = raw.as_bytes();
    if b.len() < 19 || b[4] != b'-' || b[7] != b'-' || !matches!(b[10], b'T' | b't' | b' ') || b[13] != b':' || b[16] != b':' { return None; }
    let num = |from: usize, to: usize| raw.get(from..to)?.parse::<i64>().ok();
    let (y, mo, d, h, mi, s) = (num(0, 4)?, num(5, 7)?, num(8, 10)?, num(11, 13)?, num(14, 16)?, num(17, 19)?);
    if !(1..=12).contains(&mo) || !(1..=31).contains(&d) || h > 23 || mi > 59 || s > 60 { return None; }
    let mut rest = &raw[19..];
    if let Some(frac) = rest.strip_prefix('.') { rest = frac.trim_start_matches(|c: char| c.is_ascii_digit()); }
    let offset = match rest {
        "" | "Z" | "z" => 0,
        _ => {
            let sign = match rest.as_bytes()[0] { b'+' => 1, b'-' => -1, _ => return None };
            let digits: String = rest[1..].chars().filter(|c| *c != ':').collect();
            if digits.len() != 4 || !digits.bytes().all(|c| c.is_ascii_digit()) { return None; }
            sign * (digits[..2].parse::<i64>().ok()? * 3600 + digits[2..].parse::<i64>().ok()? * 60)
        }
    };
    // Days from the civil date (Howard Hinnant's algorithm).
    let y = if mo <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (if mo > 2 { mo - 3 } else { mo + 9 }) + 2) / 5 + d - 1;
    let days = era * 146097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719468;
    Some(days * 86400 + h * 3600 + mi * 60 + s - offset)
}

/// What the coordinator sees of one provider's plan limits: advisory, maybe stale, and "unknown" (never a made-up number) when the
/// app has no reading. `now`: Unix seconds (a parameter so tests are exact).
pub(super) fn quota_view(provider: &str, now: u64) -> Value {
    if !QUOTA_PROVIDERS.contains(&provider) { return json!({"status": "unknown", "note": "this provider reports no plan limits"}); }
    let Some((at, windows)) = cached_usage(provider) else { return json!({"status": "unknown", "note": "not read yet"}) };
    quota_of(&windows, at, now)
}
fn quota_of(windows: &[UsageWindow], at: u64, now: u64) -> Value {
    let age = now.saturating_sub(at);
    let items: Vec<Value> = windows.iter().filter(|w| w.used_percent.is_finite()).map(|w| {
        let left = (100.0 - w.used_percent).clamp(0.0, 100.0).round();
        let window = match w.window_minutes { Some(m) if m > 0 && m % 1440 == 0 => format!("{}d", m / 1440), Some(m) if m > 0 && m % 60 == 0 => format!("{}h", m / 60), Some(m) if m > 0 => format!("{m}m"), _ => w.kind.clone() };
        let resets = w.resets_at.as_deref().and_then(instant_secs).map(|t| ((t - now as i64).max(0) + 59) / 60);
        json!({"window": window, "remainingPercent": left, "resetsInMinutes": resets})
    }).collect();
    let lowest = items.iter().filter_map(|i| i["remainingPercent"].as_f64()).fold(None, |m: Option<f64>, v| Some(m.map_or(v, |m| m.min(v))));
    let Some(lowest) = lowest else { return json!({"status": "unknown", "note": "the provider returned no limits", "checkedMinutesAgo": age / 60}) };
    let status = if lowest <= QUOTA_EXHAUSTED { "exhausted" } else if lowest < QUOTA_LOW { "low" } else { "ok" };
    let mut out = json!({"status": status, "lowestRemainingPercent": lowest, "windows": items, "checkedMinutesAgo": age / 60});
    if age > QUOTA_STALE_SECS { out["stale"] = Value::Bool(true); }
    out
}

/// Reads again, before a coordinator turn, the enabled providers whose last reading is missing or older than 10 minutes. Waits at
/// most QUOTA_WAIT; failures keep the last good reading (or leave the provider "unknown"). Never blocks the turn on an error.
pub(super) async fn refresh_stale_usage(enabled: Vec<String>) {
    let now = usage_now();
    let stale: Vec<String> = enabled.into_iter().filter(|p| QUOTA_PROVIDERS.contains(&p.as_str()) && cached_usage(p).is_none_or(|(at, _)| now.saturating_sub(at) > QUOTA_REFRESH_SECS)).collect();
    if stale.is_empty() { return; }
    let mut reads = tokio::task::JoinSet::new();
    for provider in stale { reads.spawn(async move { let _ = provider_usage(&provider).await; }); }
    if tokio::time::timeout(QUOTA_WAIT, async { while reads.join_next().await.is_some() {} }).await.is_err() { reads.detach_all(); }
}

/// Reads a provider's plan limits and keeps the reading for the coordinator (see USAGE_CACHE).
pub(super) async fn provider_usage(agent: &str) -> Result<Vec<UsageWindow>, String> {
    let windows = read_provider_usage(agent).await?;
    remember_usage(agent, usage_now(), &windows);
    Ok(windows)
}

async fn read_provider_usage(agent: &str) -> Result<Vec<UsageWindow>, String> {
    if agent == "antigravity" {
        let text = child("agy", &["usage"], &std::env::temp_dir(), None).await?;
        return Ok(parse_agy_usage(&text));
    }
    let mut command = match agent {
        "codex" => { let mut c = exec_path::command("codex"); c.args(["app-server", "--listen", "stdio://"]); c },
        "claude" => { let mut c = exec_path::command("claude"); c.args(["-p", "--input-format", "stream-json", "--output-format", "stream-json", "--verbose", "--no-session-persistence", "--setting-sources", "", "--settings", r#"{"disableAllHooks":true}"#, "--strict-mcp-config", "--mcp-config", r#"{"mcpServers":{}}"#, "--tools", ""]); c },
        _ => return Err("Unknown agent".into()),
    };
    #[cfg(windows)] command.creation_flags(0x08000000);
    sanitize_child(&mut command);
    let mut process = command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).kill_on_drop(true).spawn().map_err(|_| "Usage unavailable".to_owned())?;
    let mut stdin = process.stdin.take().ok_or("Usage unavailable")?;
    let stdout = process.stdout.take().ok_or("Usage unavailable")?;
    let request = if agent == "codex" { json!({"id":1,"method":"initialize","params":{"clientInfo":{"name":"sheansuke-agents","version":"0.1.0"}}}) } else { json!({"type":"control_request","request_id":"usage-init","request":{"subtype":"initialize"}}) };
    stdin.write_all(format!("{request}\n").as_bytes()).await.map_err(|_| "Usage unavailable")?;
    tokio::time::timeout(Duration::from_secs(20), async {
        let mut lines = BufReader::new(stdout.take(1024 * 1024)).lines();
        while let Some(line) = lines.next_line().await.map_err(|_| "Usage unavailable")? {
            let Ok(value) = serde_json::from_str::<Value>(&line) else { continue };
            if agent == "codex" && value["id"] == 1 {
                if value.get("error").is_some() { return Err("Usage unavailable"); }
                stdin.write_all(b"{\"method\":\"initialized\",\"params\":{}}\n{\"id\":2,\"method\":\"account/rateLimits/read\"}\n").await.map_err(|_| "Usage unavailable")?;
            } else if agent == "codex" && value["id"] == 2 {
                if value.get("error").is_some() { return Err("Usage unavailable"); }
                return Ok(parse_usage_windows(agent, &value["result"]));
            } else if agent == "claude" && value["type"] == "control_response" && value["response"]["request_id"] == "usage-init" {
                if value["response"]["subtype"] == "error" { return Err("Usage unavailable"); }
                let request = json!({"type":"control_request","request_id":"usage-read","request":{"subtype":"get_usage"}});
                stdin.write_all(format!("{request}\n").as_bytes()).await.map_err(|_| "Usage unavailable")?;
            } else if agent == "claude" && value["type"] == "control_response" && value["response"]["request_id"] == "usage-read" {
                if value["response"]["subtype"] == "error" { return Err("Usage unavailable"); }
                return Ok(parse_usage_windows(agent, &value["response"]["response"]));
            }
        }
        Err("Usage unavailable")
    }).await.map_err(|_| "Usage unavailable".to_owned())?.map_err(str::to_owned)
}

#[cfg(test)]
mod usage_window_tests {
    use super::*;
    #[test]
    fn provider_windows_keep_distinct_percent_units_and_unknowns() {
        let codex = parse_usage_windows("codex", &json!({"rateLimitsByLimitId":{"codex":{"primary":{"usedPercent":31,"windowDurationMins":300,"resetsAt":1730947200},"secondary":{"usedPercent":75,"windowDurationMins":10080}}}}));
        assert_eq!(codex.len(), 2); assert_eq!(codex[0].used_percent, 31.0); assert_eq!(codex[0].resets_at.as_deref(), Some("1730947200"));
        let claude = parse_usage_windows("claude", &json!({"rate_limits":{"five_hour":{"utilization":49.0,"resets_at":"2026-12-04T12:00:00Z"},"seven_day":null}}));
        assert_eq!(claude.len(), 1); assert_eq!(claude[0].used_percent, 49.0);
        assert!(parse_usage_windows("claude", &json!({"rate_limits":null})).is_empty());
        assert!(parse_usage_windows("codex", &json!({"rateLimits":{"primary":{"usedPercent":-1}}})).is_empty());
    }
}

#[cfg(test)]
mod quota_view_tests {
    use super::*;
    fn window(kind: &str, used: f64, minutes: Option<u64>, resets: Option<&str>) -> UsageWindow { UsageWindow { kind: kind.into(), used_percent: used, window_minutes: minutes, resets_at: resets.map(str::to_owned) } }
    #[test]
    fn instants_in_iso_or_epoch_become_unix_seconds() {
        assert_eq!(instant_secs("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(instant_secs("2026-12-14T17:34:30Z"), Some(1_797_269_670));
        assert_eq!(instant_secs("2026-12-14T19:34:30.123+02:00"), Some(1_797_269_670));
        assert_eq!(instant_secs("1797269670"), Some(1_797_269_670));
        assert_eq!(instant_secs("next tuesday"), None);
        assert_eq!(instant_secs("2026-13-01T00:00:00Z"), None);
    }
    #[test]
    fn the_coordinator_sees_remaining_percent_reset_and_age_and_an_empty_provider_as_exhausted() {
        let now = 1_797_269_670 - 90 * 60; // 90 minutes before the reset
        let view = quota_of(&[window("weekly", 100.0, Some(10080), Some("2026-12-14T17:34:30Z"))], now - 120, now);
        assert_eq!(view["status"], "exhausted");
        assert_eq!(view["lowestRemainingPercent"], 0.0);
        assert_eq!(view["windows"][0], json!({"window": "7d", "remainingPercent": 0.0, "resetsInMinutes": 90}));
        assert_eq!(view["checkedMinutesAgo"], 2);
        assert!(view.get("stale").is_none());
        let mixed = quota_of(&[window("primary", 31.0, Some(300), Some("1797269670")), window("secondary", 85.4, Some(10080), None)], now, now);
        assert_eq!((mixed["status"].as_str(), mixed["lowestRemainingPercent"].as_f64()), (Some("low"), Some(15.0)), "the tightest window decides");
        assert_eq!(mixed["windows"][1]["resetsInMinutes"], Value::Null, "no reset time is never invented");
        let ok = quota_of(&[window("five_hour", 10.0, Some(300), None)], now - 45 * 60, now);
        assert_eq!((ok["status"].as_str(), ok["stale"].as_bool()), (Some("ok"), Some(true)), "an old reading is marked stale");
    }
    #[test]
    fn missing_or_empty_readings_are_unknown_never_a_number() {
        let empty = quota_of(&[], 100, 100);
        assert_eq!(empty["status"], "unknown");
        assert!(empty.get("lowestRemainingPercent").is_none());
        assert_eq!(quota_view("ollama", 0)["status"], "unknown");
        assert_eq!(quota_view("grok", 0)["status"], "unknown");
        remember_usage("antigravity", 1000, &[window("weekly", 99.6, Some(10080), None)]);
        assert_eq!(quota_view("antigravity", 1060)["status"], "exhausted");
        assert_eq!(quota_view("antigravity", 1060)["windows"][0]["remainingPercent"], 0.0);
    }
}

#[cfg(test)]
mod usage_probe_tests {
    use super::*;
    #[tokio::test]
    #[ignore = "Read-only provider metadata request; requires authenticated clients and network"]
    async fn read_only_provider_usage_probe() {
        for agent in ["codex", "claude"] {
            match provider_usage(agent).await {
                Ok(windows) => println!("{agent}: {} usage windows reported", windows.len()),
                Err(_) => println!("{agent}: usage unavailable"),
            }
        }
    }
}

#[cfg(test)]
mod stderr_tests {
    use super::stderr_detail;
    #[test]
    fn errors_carry_the_last_stderr_lines_without_credentials() {
        assert_eq!(stderr_detail(b""), "");
        assert_eq!(stderr_detail(b"\n  \n"), "");
        let text = (1..=10).map(|i| format!("line {i}")).collect::<Vec<_>>().join("\n") + "\nAuthorization: Bearer abc\nerror: model not found\n";
        let d = stderr_detail(text.as_bytes());
        assert!(d.starts_with(" Detalle del CLI: "));
        assert!(d.ends_with("error: model not found") && d.contains("line 10") && !d.contains("line 4"), "{d}");
        assert!(!d.contains("Bearer"), "credential lines are dropped");
        assert!(stderr_detail("x".repeat(5000).as_bytes()).chars().count() < 640, "kept short");
    }
    #[cfg(unix)]
    #[tokio::test]
    async fn a_failed_run_says_what_the_cli_wrote_on_stderr() {
        let dir = std::env::temp_dir();
        let err = super::child("sh", &["-c", "echo working; echo 'error: unknown model' >&2; exit 3"], &dir, None).await.unwrap_err();
        assert!(err.contains("terminó con un error") && err.ends_with("Detalle del CLI: error: unknown model"), "{err}");
        let ok = super::child("sh", &["-c", "echo hi; echo noise >&2"], &dir, None).await.unwrap();
        assert_eq!(ok.trim(), "hi");
    }
    #[cfg(unix)]
    #[tokio::test]
    async fn a_watched_run_shows_its_events_in_the_output_log_while_it_runs() {
        let tag = uuid::Uuid::new_v4().to_string();
        let before = super::agent_output::since(0, None).last;
        let watch = super::agent_activity::Watch { department: "dep-watch".into(), agent_id: tag.clone(), agent_name: "yon".into() };
        let options = super::ChildOptions::default().watched(Some(watch));
        // Any CLI other than codex is read as Claude stream-json.
        let script = r#"echo '{"type":"system","subtype":"init"}'; echo '{"type":"assistant","message":{"content":[{"type":"tool_use","name":"mcp__files__read","input":{"path":"a.md"}}]}}'; printf '{"type":"turn.completed"}'"#;
        let out = super::child_with("sh", &["-c", script], &std::env::temp_dir(), None, &options).await.unwrap();
        assert!(out.ends_with("{\"type\":\"turn.completed\"}"), "the whole output is still returned: {out}");
        let kinds: Vec<String> = super::agent_output::since(before, Some("dep-watch")).entries.into_iter().filter(|e| e.agent_id.as_deref() == Some(tag.as_str())).map(|e| format!("{}={}", e.kind, e.detail.unwrap_or_default())).collect();
        assert_eq!(kinds, vec!["activity.started=".to_owned(), "activity.tool=read · a.md".to_owned()]);
    }
}
