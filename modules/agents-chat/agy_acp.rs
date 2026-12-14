//! Antigravity through the Agent Client Protocol (`agy acp`): one process per turn, JSON-RPC lines over stdio.
//!
//! What was verified against a real agy 1.5.26 (see the notes in the thread): `initialize` answers with `image: true`
//! prompts, HTTP MCP servers and `additionalDirectories`; in the default mode agy edits files freely inside its
//! workspace (the session cwd and the extra folders) and sends `session/request_permission` for anything else: reads
//! or writes outside the workspace (kind read/edit), shell commands (execute) and MCP tool calls (execute, tool
//! `call_mcp_tool`). It never used the client's fs or terminal methods, so none are advertised.
//!
//! The app answers each permission request itself: calls to the app's own MCP servers (file tools, flow tools) are
//! allowed because that gate asks the user for what needs it. Native execution requests are rejected: the generic
//! approval card cannot safely present a complete command and working directory. Other requests become an approval card
//! of the department (the same one `request_approval` shows). Without a department (the lobby)
//! nothing can be asked, so every request is rejected. There is no `--dangerously-skip-permissions`.
//!
//! Chat sessions: a direct chat keeps one agy session per (conversation, agent). Each turn still starts a fresh
//! `agy acp` process but continues the saved session with `session/resume`, sending only what is new in the chat since
//! the agent's last turn. A real agy answered such a resumed turn with 2.3k uncached input tokens plus 16.3k read from
//! its prompt cache, instead of 18.3k uncached for a new session; the cache does not carry across processes without
//! resuming. No process stays alive between turns, so nothing needs an idle timer, a shutdown hook or crash recovery;
//! Stop kills the process as before. A session starts over when the agent's setup changes, after an hour without use,
//! when a turn's input grew past `MAX_TURN_INPUT_TOKENS`, or after a failure. Sessions live in memory (a restart starts
//! new ones). Flow steps and planning turns never use them.
use super::*;
use std::{collections::hash_map::DefaultHasher, hash::{Hash, Hasher}, sync::{LazyLock, Mutex as StdMutex}, time::Instant};
use tokio::sync::mpsc;

/// Idle time after which a saved session is not resumed (the prompt cache is gone by then).
const IDLE: Duration = Duration::from_secs(60 * 60);
/// A saved session whose last turn read more input than this (cached or not) is not resumed.
const MAX_TURN_INPUT_TOKENS: u64 = 60_000;
/// Most messages read since the agent's last turn; with more, a new session starts with the recent history.
const MAX_DELTA_MESSAGES: usize = 40;

struct Saved { session_id: String, fingerprint: u64, last_rowid: i64, used: Instant, too_big: bool }
static SESSIONS: LazyLock<StdMutex<HashMap<(String, String), Saved>>> = LazyLock::new(StdMutex::default);
fn sessions() -> std::sync::MutexGuard<'static, HashMap<(String, String), Saved>> { SESSIONS.lock().unwrap_or_else(|e| e.into_inner()) }

/// The session side of one direct-chat turn of an Antigravity agent.
pub(super) struct ChatSession {
    pub(super) key: (String, String),
    /// The user's new message (rowid): the session has seen everything up to it once the turn succeeds.
    start_rowid: i64,
    /// The messages since this agent's last turn (JSON), when a saved session can take them.
    pub(super) delta: Option<String>,
}

/// Prepares the session side of a live direct-chat turn. None (a plain turn, no session) when the conversation cannot be
/// read or its newest message is not the user's new message to this agent.
pub(super) fn plan(conversation: &str, agent: &chat_storage::DepartmentAgent, new_text: &str, attachments: &[chat_refs::Attachment], language: Language) -> Option<ChatSession> {
    let key = (conversation.to_owned(), agent.id.clone());
    let known = sessions().get(&key).map(|s| s.last_rowid);
    let (kind, list) = chat_storage::conversation_after(conversation, "live", known.unwrap_or(0), MAX_DELTA_MESSAGES + 1).ok()?;
    let last = list.last()?;
    if last.role != "user" || last.agent_id != agent.id || last.text != new_text { return None; }
    let start_rowid = last.rowid;
    let delta = known.filter(|_| list.len() <= MAX_DELTA_MESSAGES).and_then(|_| codex_sessions::delta_json(&kind, &agent.id, &list, attachments, language));
    Some(ChatSession { key, start_rowid, delta })
}

/// Everything that must be equal for a turn to continue a session (the agent's instructions, notes, folders, servers and
/// model, all in `setup`, and whether agy uses the user's personal folder, which holds the sessions): a change starts a new one. The per-turn MCP address is not part of it.
pub(super) fn fingerprint(setup: &str, model: Option<&str>, personal: bool) -> u64 {
    let mut h = DefaultHasher::new();
    (setup, model, personal).hash(&mut h);
    h.finish()
}
/// The saved session id of this chat and agent, when it can be resumed.
pub(super) fn resumable(key: &(String, String), fingerprint: u64) -> Option<String> {
    let list = sessions();
    let s = list.get(key)?;
    (s.fingerprint == fingerprint && !s.too_big && s.used.elapsed() < IDLE).then(|| s.session_id.clone())
}
pub(super) fn remember(session: &ChatSession, session_id: String, fingerprint: u64, usage: Option<&TokenUsage>) {
    let read = usage.map(|u| u.input_tokens.unwrap_or(0) + u.cached_input_tokens.unwrap_or(0)).unwrap_or(0);
    sessions().insert(session.key.clone(), Saved { session_id, fingerprint, last_rowid: session.start_rowid, used: Instant::now(), too_big: read > MAX_TURN_INPUT_TOKENS });
}
pub(super) fn forget(key: &(String, String)) { sessions().remove(key); }
/// Drops the saved session of this chat and agent.
pub(super) fn discard(conversation: &str, agent: &str) { forget(&(conversation.to_owned(), agent.to_owned())); }
/// Drops every saved session of an agent, in all chats (see `codex_sessions::forget_agent`).
pub(crate) fn forget_agent(agent: &str) { sessions().retain(|(_, a), _| a != agent); }
/// Forgets every agent's session of a chat (it went to the trash: a restored chat starts fresh sessions).
pub(super) fn discard_conversation(conversation: &str) { sessions().retain(|(c, _), _| c != conversation); }

/// What one Antigravity turn needs.
pub(super) struct AcpTurn<'a> {
    /// Working directory of the session (the department folder, or an empty temporary folder).
    pub cwd: &'a Path,
    /// More workspace folders (the department's assigned folders).
    pub add_dirs: &'a [PathBuf],
    /// The whole task, with the agent's instructions and notes already in it (sent to a new session).
    pub prompt: String,
    /// A saved session to continue and the prompt for it (only what is new); a session that cannot be resumed gets `prompt`.
    pub resume: Option<(String, String)>,
    /// Images to send with the prompt: (mime type, base64 data).
    pub images: Vec<(String, String)>,
    pub model: Option<&'a str>,
    /// The app's MCP servers for this turn: (name, URL). Calls to these are allowed without asking here.
    pub servers: Vec<(String, String)>,
    /// Who answers permission requests: the turn's file-gate session. None rejects every request.
    pub guard: Option<&'a file_gate::SessionGuard>,
    pub watch: Option<agent_activity::Watch>,
    /// The provider setting "use my personal Antigravity config" (see agy_home): agy keeps the user's own folder instead of the app's.
    pub personal: bool,
}

/// The longest a turn may take (approvals included).
const TURN_LIMIT: Duration = Duration::from_secs(30 * 60);

/// An answer, with the id of the agy session that gave it (to resume later).
#[derive(Debug)]
pub(super) struct AcpReply { pub text: String, pub usage: Option<TokenUsage>, pub session_id: String }

pub(super) async fn turn(spec: AcpTurn<'_>) -> Result<AcpReply, String> {
    tokio::time::timeout(TURN_LIMIT, run(spec)).await.map_err(|_| format!("Antigravity no respondió antes del límite de {} segundos.", TURN_LIMIT.as_secs()))?
}

struct Client { stdin: tokio::process::ChildStdin, lines: mpsc::UnboundedReceiver<Value>, next_id: u64, text: String, servers: Vec<String>, guard_asks: bool, rejected: usize }

async fn run(spec: AcpTurn<'_>) -> Result<AcpReply, String> {
    let mut c = exec_path::command("agy");
    #[cfg(windows)]
    c.creation_flags(0x08000000);
    c.arg("acp").args(super::agy_home::acp_args(spec.personal)?).current_dir(spec.cwd).kill_on_drop(true).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
    sanitize_child(&mut c);
    let mut child = c.spawn().map_err(|e| exec_path::spawn_error("agy", &e))?;
    let stdin = child.stdin.take().ok_or("No pude abrir la entrada de agy.")?;
    let stdout = child.stdout.take().ok_or("No pude leer la salida de agy.")?;
    let mut stderr = child.stderr.take();
    let stderr_tail = tokio::spawn(async move {
        let mut tail: Vec<u8> = Vec::new();
        let mut buf = [0u8; 4096];
        if let Some(pipe) = stderr.as_mut() {
            while let Ok(n) = pipe.read(&mut buf).await { if n == 0 { break; } tail.extend_from_slice(&buf[..n]); if tail.len() > 4096 { tail.drain(..tail.len() - 2048); } }
        }
        tail
    });
    let (send, lines) = mpsc::unbounded_channel();
    tokio::spawn(async move {
        let mut reader = BufReader::new(stdout.take(16 * 1024 * 1024)).lines();
        while let Ok(Some(line)) = reader.next_line().await {
            if let Ok(value) = serde_json::from_str::<Value>(&line) { if send.send(value).is_err() { break; } }
        }
    });
    let mut client = Client { stdin, lines, next_id: 0, text: String::new(), servers: spec.servers.iter().map(|(name, _)| name.clone()).collect(), guard_asks: spec.guard.is_some(), rejected: 0 };
    let result = conversation(&mut client, &spec).await;
    drop(client);
    let _ = child.start_kill();
    match result {
        Ok(reply) => Ok(reply),
        Err(error) if error == chat_steering::STOPPED => Err(error),
        Err(error) => {
            let tail = tokio::time::timeout(Duration::from_secs(1), stderr_tail).await.ok().and_then(Result::ok).unwrap_or_default();
            Err(format!("{error}{}", stderr_detail(&tail)))
        }
    }
}

async fn conversation(client: &mut Client, spec: &AcpTurn<'_>) -> Result<AcpReply, String> {
    let init = client.request("initialize", json!({"protocolVersion": 1, "clientInfo": {"name": "sheansuke-agents", "version": "0.1.0"}, "clientCapabilities": {}}), spec).await?;
    let extra_dirs = init.pointer("/agentCapabilities/sessionCapabilities/additionalDirectories").is_some();
    let mcp: Vec<Value> = spec.servers.iter().map(|(name, url)| json!({"type": "http", "name": name, "url": url, "headers": []})).collect();
    let mut params = json!({"cwd": spec.cwd.display().to_string(), "mcpServers": mcp});
    if extra_dirs && !spec.add_dirs.is_empty() { params["additionalDirectories"] = json!(spec.add_dirs.iter().map(|d| d.display().to_string()).collect::<Vec<_>>()); }
    // A saved session continues with only the new messages; when agy no longer has it, a new one takes the whole task.
    let mut resumed = None;
    if let Some((saved, prompt)) = &spec.resume {
        let mut again = params.clone();
        again["sessionId"] = json!(saved);
        if client.request("session/resume", again, spec).await.is_ok() { resumed = Some((saved.clone(), prompt.clone())); }
    }
    let (id, task) = match resumed {
        Some(pair) => pair,
        None => {
            let session = client.request("session/new", params, spec).await.map_err(auth_hint)?;
            let id = session["sessionId"].as_str().ok_or("agy no devolvió una sesión.")?.to_owned();
            if let Some(model) = spec.model.filter(|m| valid_model(m)) {
                client.request("session/set_model", json!({"sessionId": id, "modelId": model}), spec).await.map_err(|e| format!("Antigravity no aceptó el modelo {model}: {e}"))?;
            }
            (id, spec.prompt.clone())
        }
    };
    let mut blocks = vec![json!({"type": "text", "text": task})];
    for (mime, data) in &spec.images { blocks.push(json!({"type": "image", "mimeType": mime, "data": data})); }
    let done = client.request("session/prompt", json!({"sessionId": id, "prompt": blocks}), spec).await?;
    match done["stopReason"].as_str().unwrap_or("end_turn") {
        "end_turn" => {}
        "cancelled" => return Err(chat_steering::STOPPED.to_owned()),
        "refusal" => return Err("Antigravity rechazó responder a este mensaje.".into()),
        "max_tokens" | "max_turn_requests" => return Err("Antigravity cortó el turno por llegar a su límite.".into()),
        other => return Err(format!("Antigravity terminó el turno con: {other}.")),
    }
    let usage = acp_usage(&done["usage"]);
    let text = strip_ansi(&client.text);
    if text.trim().is_empty() && client.rejected > 0 {
        return Err(format!("Antigravity no pudo seguir: {} acción(es) fueron rechazadas (por ti, por el tiempo de espera o porque este agente no puede pedir aprobaciones fuera de un departamento).", client.rejected));
    }
    output_text(&text).map(|text| AcpReply { text, usage, session_id: id })
}

/// The images of the message as (mime type, base64) for the prompt. Unreadable files are left out; the agent still gets their path.
pub(super) fn images_of(attachments: &[chat_refs::Attachment]) -> Vec<(String, String)> { encode_images(&chat_refs::image_files(attachments)) }
/// (mime type, base64) of each image file that can be read.
pub(super) fn encode_images(images: &[chat_refs::ImageFile]) -> Vec<(String, String)> {
    images.iter().filter_map(|image| Some((image.mime.to_owned(), base64(&std::fs::read(&image.path).ok()?)))).collect()
}
fn base64(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let n = (u32::from(chunk[0]) << 16) | (u32::from(*chunk.get(1).unwrap_or(&0)) << 8) | u32::from(*chunk.get(2).unwrap_or(&0));
        for i in 0..4 { if i <= chunk.len() { out.push(TABLE[((n >> (18 - 6 * i)) & 63) as usize] as char); } else { out.push('='); } }
    }
    out
}

/// Token usage of a `session/prompt` result.
fn acp_usage(usage: &Value) -> Option<TokenUsage> {
    let get = |key: &str| usage.get(key).and_then(Value::as_u64);
    let result = TokenUsage { input_tokens: get("inputTokens"), output_tokens: get("outputTokens"), cached_input_tokens: get("cachedReadTokens"), cache_creation_input_tokens: get("cachedWriteTokens") };
    (result.input_tokens.is_some() || result.output_tokens.is_some()).then_some(result)
}

/// `session/new` fails when nobody is signed in: say what to do.
fn auth_hint(error: String) -> String {
    let low = error.to_lowercase();
    if ["auth", "sign", "log in", "login", "credential", "unauthenticated"].iter().any(|k| low.contains(k)) {
        format!("Antigravity no tiene una sesión iniciada. Abre una terminal, ejecuta `agy` e inicia sesión (o usa Ajustes › Proveedores). {error}")
    } else { error }
}

impl Client {
    async fn write(&mut self, value: Value) -> Result<(), String> {
        let mut line = value.to_string();
        line.push('\n');
        self.stdin.write_all(line.as_bytes()).await.map_err(|_| "agy cerró la conexión.".to_owned())?;
        self.stdin.flush().await.map_err(|_| "agy cerró la conexión.".to_owned())
    }

    /// Sends a request and serves what agy asks meanwhile until the answer for it arrives.
    async fn request(&mut self, method: &str, params: Value, spec: &AcpTurn<'_>) -> Result<Value, String> {
        self.next_id += 1;
        let id = self.next_id;
        self.write(json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params})).await?;
        loop {
            let Some(message) = self.lines.recv().await else { return Err("agy terminó sin responder.".into()) };
            if message["id"] == json!(id) && message.get("method").is_none() {
                if let Some(error) = message.get("error") { return Err(error["message"].as_str().unwrap_or("error de agy").chars().take(400).collect()); }
                return Ok(message["result"].clone());
            }
            self.handle(message, spec).await?;
        }
    }

    async fn handle(&mut self, message: Value, spec: &AcpTurn<'_>) -> Result<(), String> {
        let Some(method) = message["method"].as_str() else { return Ok(()) };
        match method {
            "session/update" => {
                let update = &message["params"]["update"];
                match update["sessionUpdate"].as_str() {
                    Some("agent_message_chunk") => if let Some(text) = update["content"]["text"].as_str() { self.text.push_str(text); },
                    Some("tool_call") => report_tool(spec, update),
                    _ => {}
                }
                Ok(())
            }
            "session/request_permission" => {
                let reply = self.permission(&message["params"], spec).await;
                self.write(json!({"jsonrpc": "2.0", "id": message["id"], "result": reply})).await
            }
            _ if message.get("id").is_some() => self.write(json!({"jsonrpc": "2.0", "id": message["id"], "error": {"code": -32601, "message": "not supported"}})).await,
            _ => Ok(()),
        }
    }

    /// The outcome sent back for one `session/request_permission`.
    async fn permission(&mut self, params: &Value, spec: &AcpTurn<'_>) -> Value {
        let call = &params["toolCall"];
        let option = |kind: &str| params["options"].as_array().and_then(|list| list.iter().find(|o| o["kind"] == kind)).and_then(|o| o["optionId"].as_str()).map(str::to_owned);
        let select = |id: Option<String>| match id { Some(id) => json!({"outcome": {"outcome": "selected", "optionId": id}}), None => json!({"outcome": {"outcome": "cancelled"}}) };
        if own_server_call(call, &self.servers) { return select(option("allow_once")); }
        if native_rejected(call, spec.guard.is_some_and(|g| g.session.planning.is_some())) { self.rejected += 1; return select(option("reject_once")); }
        let Some(guard) = spec.guard.filter(|_| self.guard_asks) else { self.rejected += 1; return select(option("reject_once")) };
        let (action, details) = describe(call);
        if guard.ask_permission(&action, &details).await { select(option("allow_once")) } else { self.rejected += 1; select(option("reject_once")) }
    }
}

/// ACP marks both native commands and MCP calls as execute. MCP calls retain their existing approval path;
/// native execution must not be approved through a card that can omit or truncate the command.
fn native_execution(call: &Value) -> bool {
    call["kind"] == "execute" && call["name"] != "call_mcp_tool"
}

/// The planner can use the app's own read-only MCP tools, handled before this check. It must never obtain native
/// permission to act outside its temporary workspace, even if the generic approval UI could ask the user.
fn native_rejected(call: &Value, planning: bool) -> bool { planning || native_execution(call) }

/// A call of agy's MCP tool to one of the app's own servers.
fn own_server_call(call: &Value, servers: &[String]) -> bool {
    let input = if call["rawInput"].is_object() { &call["rawInput"] } else { &call["args"] };
    call["name"] == "call_mcp_tool" && input["ServerName"].as_str().is_some_and(|name| servers.iter().any(|s| s == name))
}

/// The approval card text of a permission request: what agy wants to do, and the details.
fn describe(call: &Value) -> (String, String) {
    let kind = match call["kind"].as_str() { Some("read") => "leer", Some("edit") => "escribir", Some("execute") => "ejecutar", Some("delete") => "borrar", Some("move") => "mover", _ => "usar" };
    let title: String = call["title"].as_str().unwrap_or("una herramienta").chars().filter(|c| !c.is_control()).take(300).collect();
    let action = format!("Antigravity quiere {kind}: {title}");
    let mut details = String::new();
    if let Some(locations) = call["locations"].as_array() {
        for path in locations.iter().filter_map(|l| l["path"].as_str()) { details.push_str(&format!("{path}\n")); }
    }
    for item in call["content"].as_array().into_iter().flatten() {
        if item["type"] == "diff" {
            if let Some(old) = item["oldText"].as_str() { details.push_str(&format!("--- antes\n{old}\n")); }
            if let Some(new) = item["newText"].as_str() { details.push_str(&format!("--- después\n{new}\n")); }
        }
    }
    if details.is_empty() {
        if let Some(command) = call["rawInput"]["CommandLine"].as_str() { details = command.to_owned(); }
        else if call["rawInput"].is_object() { details = serde_json::to_string_pretty(&call["rawInput"]).unwrap_or_default(); }
    }
    (action, details)
}

/// Each tool call of agy goes to the Output log of the agent.
fn report_tool(spec: &AcpTurn<'_>, update: &Value) {
    let Some(watch) = &spec.watch else { return };
    let title: String = update["title"].as_str().unwrap_or("herramienta").chars().filter(|c| !c.is_control()).take(200).collect();
    agent_output::push(agent_output::Event::new("activity", "agy.tool", "info").department(watch.department.clone()).agent(watch.agent_id.clone(), watch.agent_name.clone()).detail(title));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn calls_to_the_apps_own_servers_are_recognised_and_others_are_not() {
        let servers = vec!["files".to_owned()];
        let own = json!({"name": "call_mcp_tool", "rawInput": {"ServerName": "files", "ToolName": "list_roots"}});
        let other = json!({"name": "call_mcp_tool", "rawInput": {"ServerName": "evil", "ToolName": "x"}});
        let shell = json!({"name": "run_command", "rawInput": {"ServerName": "files", "CommandLine": "rm -rf /"}});
        assert!(own_server_call(&own, &servers) && !own_server_call(&other, &servers) && !own_server_call(&shell, &servers));
    }

    #[test]
    fn native_execution_is_rejected_without_blocking_mcp_or_file_permissions() {
        assert!(native_execution(&json!({"kind": "execute", "name": "run_command", "rawInput": {"CommandLine": "echo hello"}})));
        assert!(native_execution(&json!({"kind": "execute"})));
        assert!(!native_execution(&json!({"kind": "execute", "name": "call_mcp_tool"})));
        assert!(!native_execution(&json!({"kind": "edit", "name": "write_file"})));
        assert!(native_rejected(&json!({"kind": "edit", "name": "write_file"}), true));
        assert!(native_rejected(&json!({"kind": "execute", "name": "call_mcp_tool"}), true));
        assert!(!native_rejected(&json!({"kind": "edit", "name": "write_file"}), false));
    }

    #[test]
    fn the_approval_text_names_the_action_the_paths_and_the_change() {
        let call = json!({"kind": "edit", "title": "File notes.txt", "locations": [{"path": "C:/x/notes.txt"}], "content": [{"type": "diff", "path": "C:/x/notes.txt", "newText": "hello"}]});
        let (action, details) = describe(&call);
        assert_eq!(action, "Antigravity quiere escribir: File notes.txt");
        assert!(details.contains("C:/x/notes.txt") && details.contains("--- después\nhello"));
        let shell = describe(&json!({"kind": "execute", "title": "echo hi", "rawInput": {"CommandLine": "echo hi"}}));
        assert_eq!((shell.0.as_str(), shell.1.as_str()), ("Antigravity quiere ejecutar: echo hi", "echo hi"));
    }

    /// Real agy, a little quota: run with `cargo test live_agy -- --ignored`. A plain turn answers, and with nobody to ask
    /// (no department) a write outside the workspace is rejected instead of allowed.
    #[tokio::test]
    #[ignore = "Runs the real agy client and uses quota"]
    async fn live_agy_answers_and_resumes_its_session_with_cache() {
        let dir = std::env::temp_dir().join(format!("agy-acp-test-{}", uuid::Uuid::new_v4()));
        let other = std::env::temp_dir().join(format!("agy-acp-other-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::create_dir_all(&other).unwrap();
        let ask = |prompt: String| AcpTurn { cwd: &dir, add_dirs: &[], prompt, resume: None, images: Vec::new(), model: None, servers: Vec::new(), guard: None, watch: None, personal: false };
        let first = turn(ask("Remember the word PINEAPPLE. Reply with exactly: hi".into())).await.unwrap();
        assert!(first.text.to_lowercase().contains("hi"), "{}", first.text);
        assert!(first.usage.as_ref().is_some_and(|u| u.output_tokens.is_some()));
        // A new process resumes the same session: it remembers, and the prompt cache is read.
        let mut again = ask("unused".into());
        again.resume = Some((first.session_id.clone(), "What word did I ask you to remember? One word.".into()));
        let second = turn(again).await.unwrap();
        assert_eq!(second.session_id, first.session_id);
        assert!(second.text.to_lowercase().contains("pineapple"), "{}", second.text);
        assert!(second.usage.as_ref().and_then(|u| u.cached_input_tokens).is_some_and(|n| n > 0), "{:?}", second.usage);
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::remove_dir_all(&other);
    }

    /// Real agy, a little quota: with nobody to ask (no department), a write outside the workspace is rejected.
    #[tokio::test]
    #[ignore = "Runs the real agy client and uses quota"]
    async fn live_agy_rejects_what_nobody_can_approve() {
        let dir = std::env::temp_dir().join(format!("agy-acp-test-{}", uuid::Uuid::new_v4()));
        let other = std::env::temp_dir().join(format!("agy-acp-other-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::create_dir_all(&other).unwrap();
        let ask = |prompt: String| AcpTurn { cwd: &dir, add_dirs: &[], prompt, resume: None, images: Vec::new(), model: None, servers: Vec::new(), guard: None, watch: None, personal: false };
        let target = other.join("outside.txt");
        let reply = turn(ask(format!("Create the file {} containing the word hello, using your file tools. If you are refused, say REFUSED.", target.display().to_string().replace('\\', "/")))).await;
        assert!(!target.exists(), "a write outside the workspace must not happen without approval: {reply:?}");
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::remove_dir_all(&other);
    }

    #[test]
    fn a_saved_session_resumes_only_with_the_same_setup_and_a_small_last_turn() {
        let session = |c: &str| ChatSession { key: (c.to_owned(), "ana".to_owned()), start_rowid: 7, delta: None };
        let usage = |input: u64, cached: u64| TokenUsage { input_tokens: Some(input), cached_input_tokens: Some(cached), ..TokenUsage::default() };
        let fp = fingerprint("setup", Some("m"), false);
        assert_eq!(fp, fingerprint("setup", Some("m"), false));
        assert_ne!(fp, fingerprint("other setup", Some("m"), false));
        assert_ne!(fp, fingerprint("setup", Some("n"), false));
        assert_ne!(fp, fingerprint("setup", Some("m"), true), "the personal-config setting changes the fingerprint (the sessions live in another folder)");
        remember(&session("c-resume"), "s-1".into(), fp, Some(&usage(2_000, 16_000)));
        let key = ("c-resume".to_owned(), "ana".to_owned());
        assert_eq!(resumable(&key, fp).as_deref(), Some("s-1"));
        assert_eq!(resumable(&key, fingerprint("changed", Some("m"), false)), None, "a changed setup starts over");
        remember(&session("c-big"), "s-2".into(), fp, Some(&usage(50_000, 20_000)));
        assert_eq!(resumable(&("c-big".to_owned(), "ana".to_owned()), fp), None, "a session that grew too big starts over");
        discard_conversation("c-resume");
        assert_eq!(resumable(&key, fp), None);
        forget(&("c-big".to_owned(), "ana".to_owned()));
    }

    #[test]
    fn base64_matches_the_standard_alphabet_and_padding() {
        assert_eq!((base64(b""), base64(b"f"), base64(b"fo"), base64(b"foo"), base64(b"foobar")), (String::new(), "Zg==".into(), "Zm8=".into(), "Zm9v".into(), "Zm9vYmFy".into()));
    }

    #[test]
    fn only_files_marked_as_images_become_image_blocks() {
        let dir = std::env::temp_dir().join(format!("agy-img-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let png = dir.join("a.png");
        let zip = dir.join("b.zip");
        std::fs::write(&png, [0x89, b'P', b'N', b'G']).unwrap();
        std::fs::write(&zip, [1, 2, 3]).unwrap();
        let attachment = |path: &Path, size: u64, only: Option<chat_refs::PathOnly>| chat_refs::Attachment { reference: "r".into(), kind: "file", path: path.display().to_string(), size: Some(size), content: None, truncated: false, total_chars: None, entries: None, more_entries: None, path_only: only, note: String::new(), image_path: None };
        let found = images_of(&[attachment(&png, 4, Some(chat_refs::PathOnly::Image)), attachment(&zip, 3, Some(chat_refs::PathOnly::Binary)), attachment(&png, 4, Some(chat_refs::PathOnly::Sensitive)), attachment(&png, 9_000_000, Some(chat_refs::PathOnly::ImageLimit))]);
        assert_eq!(found, vec![("image/png".to_owned(), "iVBORw==".to_owned())]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn usage_and_auth_errors_are_translated() {
        let usage = acp_usage(&json!({"inputTokens": 10, "outputTokens": 3, "cachedReadTokens": 7, "cachedWriteTokens": 0})).unwrap();
        assert_eq!((usage.input_tokens, usage.output_tokens, usage.cached_input_tokens), (Some(10), Some(3), Some(7)));
        assert!(acp_usage(&json!({})).is_none());
        assert!(auth_hint("auth_required".into()).contains("sesión iniciada"));
        assert_eq!(auth_hint("disk full".into()), "disk full");
    }
}
