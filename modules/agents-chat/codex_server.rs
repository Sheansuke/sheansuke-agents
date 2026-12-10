//! Codex over `codex app-server`, with the app's file tools as DIRECT tools.
//!
//! Why: Codex 0.172 lists every MCP tool as "deferred" (reachable only from its JavaScript `exec` tool), and with a
//! read-only sandbox and no shell the model concluded "the workspace is read-only, I cannot create files" without ever
//! looking for them (real flow step, and a probe with a fake file server: no tool call at all). The app-server accepts
//! `dynamicTools` at `thread/start` (experimental API): functions with `deferLoading:false`, in the model's normal tool
//! list. Each call comes back as a server request `item/tool/call`; the app answers it through the SAME gate as before
//! (file_gate::ToolHost: access rules, approvals asked in the call, trash, log, flow claims), so nothing about the rules changed.
//!
//! Two uses:
//! - private chats (`turn`): one long-lived process per (conversation, agent), so a message sent while the agent works can
//!   enter the running turn (`turn/steer`) and Stop can interrupt it (`turn/interrupt`);
//! - flow steps (`flow_turn`): one process per step, an ephemeral thread, no session reuse; flow steering restarts the
//!   step and drops the future, which kills the process.
//! Anything that goes wrong BEFORE the turn starts (process, handshake, thread) returns None and the caller runs the
//! turn with `codex exec` as before (the steering inbox then refuses messages so the UI queues them).
//!
//! Protocol (codex-cli 0.172.0, outputs/steering-notes.md): JSON-RPC lines over stdio. `initialize` with capabilities
//! `experimentalApi:true`, `initialized`, `thread/start {dynamicTools, developerInstructions, sandbox:"read-only",
//! approvalPolicy:"never", ephemeral}`, `turn/start`, `turn/steer {expectedTurnId}`, `turn/interrupt`; notifications
//! `item/completed` (agentMessage phase commentary|final_answer), `thread/tokenUsage/updated` (cumulative `total`),
//! `turn/completed`; server request `item/tool/call {tool, arguments, callId}` answered with
//! `{contentItems:[{type:"inputText",text}], success}`. Structure after the public Codex adapter of T3 Code (MIT).
//! `dynamicTools` exist only on `thread/start`, so a process is never "resumed" into a new one: when its process is gone the
//! next message starts a new thread with the recent history (the session-reuse rules of codex_sessions.rs still decide
//! while the process lives: same fingerprint, idle limit, size, usage as the difference of the cumulative total).
//! The app's own MCP servers (Settings > MCPs) stay MCP servers, so Codex still lists them as deferred tools.
use super::*;
use std::{future::Future, pin::Pin, sync::{LazyLock, Mutex as StdMutex, atomic::{AtomicBool, AtomicU64, Ordering}}, time::Instant};
use tokio::{process::{Child, ChildStdin}, sync::{mpsc, oneshot}};

const REQUEST_TIMEOUT: Duration = Duration::from_secs(30);
const START_TIMEOUT: Duration = Duration::from_secs(60);
/// Longest wait for a turn with the file tools (they may wait for the user's approvals).
const TURN_TIMEOUT: Duration = Duration::from_secs(30 * 60);
/// Rounds of "messages that arrived after the turn ended" answered in a row.
const MAX_FOLLOW_UPS: usize = 3;

type Pending = Arc<StdMutex<HashMap<u64, oneshot::Sender<Result<Value, Value>>>>>;
/// Runs one dynamic tool call: Ok(text) or Err(text), both are the result the model reads.
pub(super) type ToolExec = Arc<dyn Fn(String, Value) -> Pin<Box<dyn Future<Output = Result<String, String>> + Send>> + Send + Sync>;
/// Output-log entry of the agent (the app-server path writes its own: Codex's JSON-RPC is not the `codex exec` stream
/// that `agent_activity::summarize` reads). Never put file contents, arguments beyond a path, or secrets in `detail`.
fn note(watch: &agent_activity::Watch, kind: &'static str, level: &'static str, detail: impl AsRef<str>) {
    agent_output::push(agent_output::Event::new("activity", kind, level).department(watch.department.clone()).agent(watch.agent_id.clone(), watch.agent_name.clone()).detail(detail));
}
fn watch_of(agent: &chat_storage::DepartmentAgent) -> agent_activity::Watch { agent_activity::Watch { department: agent.department_id.clone().unwrap_or_default(), agent_id: agent.id.clone(), agent_name: agent.name.clone() } }
/// The Output log says the turn runs with `codex exec` instead of the app-server, and why (the file tools are then MCP tools again).
fn fallback(agent: &chat_storage::DepartmentAgent, reason: &str) {
    eprintln!("[sheansuke] Codex app-server no disponible ({reason}); uso codex exec.");
    note(&watch_of(agent), "codex.fallback", "warning", reason);
}
fn short(text: &str) -> String { text.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(160).collect() }
/// What one turn reports in the Output log, and the idle watcher that warns when it goes quiet (every event counts as activity).
struct Activity { watch: agent_activity::Watch, tracker: agent_activity::Tracker }
impl Activity {
    fn new(agent: &chat_storage::DepartmentAgent) -> Self { let watch = watch_of(agent); Self { tracker: agent_activity::Tracker::start(watch.clone(), "codex"), watch } }
    fn note(&self, kind: &'static str, level: &'static str, detail: impl AsRef<str>) { self.tracker.touch(); note(&self.watch, kind, level, detail); }
}
/// The tools offered at `thread/start`, once per thread: names only.
fn report_tools(watch: &agent_activity::Watch, tools: &[Value]) {
    note(watch, "activity.tools", "info", format!("{} · {}", tools.len(), tools.iter().filter_map(|t| t["name"].as_str()).collect::<Vec<_>>().join(", ")));
}
/// Runs a tool call through the host and writes it in the Output log: the app-server has no other trace of what the model
/// called. Only the tool name and its path are shown; a failure shows the start of the gate's error text (no contents).
fn exec_of(host: file_gate::ToolHost, watch: agent_activity::Watch) -> ToolExec {
    logged(Arc::new(move |name, args| { let host = host.clone(); Box::pin(async move { host.call(&name, &args).await }) }), watch)
}
fn logged(inner: ToolExec, watch: agent_activity::Watch) -> ToolExec {
    Arc::new(move |name, args| {
        let (inner, watch) = (inner.clone(), watch.clone());
        Box::pin(async move {
            let target = args.get("path").or_else(|| args.get("from")).and_then(Value::as_str).unwrap_or_default().chars().take(120).collect::<String>();
            note(&watch, "activity.tool", "info", if target.is_empty() { name.clone() } else { format!("{name} · {target}") });
            let result = inner(name.clone(), args).await;
            if let Err(error) = &result { note(&watch, "activity.toolFailed", "warning", format!("{name} · {}", short(error))); }
            result
        })
    })
}

/// One `codex app-server` process and its JSON-RPC conversation.
pub(super) struct Client {
    stdin: Mutex<ChildStdin>,
    pending: Pending,
    next: AtomicU64,
    alive: Arc<AtomicBool>,
    events: Mutex<mpsc::Receiver<Value>>,
    /// Why the reader stopped on its own (a line or the event queue went over its limit), shown instead of a bare "closed".
    fault: Arc<StdMutex<Option<String>>>,
    _child: Child,
    reader: tokio::task::JoinHandle<()>,
}
impl Drop for Client { fn drop(&mut self) { self.reader.abort(); } }

/// Longest JSON-RPC line accepted from the process, and most events waiting for the turn to take them.
const MAX_LINE_BYTES: usize = 16 * 1024 * 1024;
const MAX_QUEUED_EVENTS: usize = 4096;

/// Reads one line without ever holding more than `max` bytes. `Ok(None)` at the end of the stream; `Err` with the
/// kind `InvalidData` when the line is longer than `max` (the rest of the stream is then not trusted).
async fn read_line_bounded<R: tokio::io::AsyncBufRead + Unpin>(reader: &mut R, max: usize) -> std::io::Result<Option<Vec<u8>>> {
    use tokio::io::AsyncBufReadExt;
    let mut buf = Vec::new();
    loop {
        let chunk = reader.fill_buf().await?;
        if chunk.is_empty() { return Ok(if buf.is_empty() { None } else { Some(buf) }); }
        let (take, done) = match chunk.iter().position(|b| *b == b'\n') { Some(at) => (at + 1, true), None => (chunk.len(), false) };
        if buf.len() + take > max + 1 { return Err(std::io::Error::new(std::io::ErrorKind::InvalidData, "line too long")); }
        buf.extend_from_slice(&chunk[..take]);
        reader.consume(take);
        if done { return Ok(Some(buf)); }
    }
}

fn line(value: &Value) -> Vec<u8> { let mut bytes = value.to_string().into_bytes(); bytes.push(b'\n'); bytes }

/// What the app answers to a request of the server that is not a tool call. Approvals never reach the user through
/// Codex: the app's tools ask inside the tool call, and Codex runs with approval policy "never", so anything else is refused.
fn answer_server_request(method: &str) -> Result<Value, Value> {
    match method {
        "mcpServer/elicitation/request" => Ok(json!({"action": "decline", "content": null, "_meta": null})),
        _ => Err(json!({"code": -32601, "message": format!("{method} is not supported by this client")})),
    }
}

impl Client {
    async fn spawn(args: &[String], cwd: &Path, env: &[(String, String)]) -> Result<Self, String> {
        let mut c = exec_path::command("codex");
        #[cfg(windows)]
        c.creation_flags(0x08000000);
        c.args(args).current_dir(cwd).kill_on_drop(true).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null());
        sanitize_child(&mut c);
        for (key, value) in env { c.env(key, value); }
        Self::from_child(c.spawn().map_err(|e| exec_path::spawn_error("codex", &e))?).await
    }
    /// Talks to a process that already runs (tests give a scripted fake server).
    async fn from_child(mut child: Child) -> Result<Self, String> {
        let stdin = child.stdin.take().ok_or("stdin")?;
        let stdout = child.stdout.take().ok_or("stdout")?;
        let pending: Pending = Arc::default();
        let alive = Arc::new(AtomicBool::new(true));
        let (tx, events) = mpsc::channel(MAX_QUEUED_EVENTS);
        let fault: Arc<StdMutex<Option<String>>> = Arc::default();
        let stdin = Mutex::new(stdin);
        let reader = {
            let (pending, alive, tx, fault) = (pending.clone(), alive.clone(), tx.clone(), fault.clone());
            tokio::spawn(async move {
                let mut reader = BufReader::new(stdout);
                let stop = |why: &str| *fault.lock().unwrap_or_else(|e| e.into_inner()) = Some(why.to_owned());
                loop {
                    let text = match read_line_bounded(&mut reader, MAX_LINE_BYTES).await {
                        Ok(Some(text)) => text,
                        Ok(None) => break,
                        Err(e) => {
                            if e.kind() == std::io::ErrorKind::InvalidData { stop("Codex envió un mensaje demasiado grande (más de 16 MB) y la app cortó la conexión."); }
                            break;
                        }
                    };
                    let Ok(v) = serde_json::from_slice::<Value>(&text) else { continue };
                    match (v.get("id"), v["method"].as_str()) {
                        (Some(id), None) => {
                            let Some(id) = id.as_u64() else { continue };
                            if let Some(waiting) = pending.lock().unwrap_or_else(|e| e.into_inner()).remove(&id) {
                                let _ = waiting.send(match v.get("error") { Some(e) if !e.is_null() => Err(e.clone()), _ => Ok(v["result"].clone()) });
                            }
                        }
                        // A request or a notification of the server: forwarded so the turn can answer it (see `Client::serve`).
                        (_, Some(_)) => {
                            if tx.try_send(v).is_err() {
                                if !tx.is_closed() { stop("Codex envió más eventos de los que la app puede encolar y se cortó la conexión."); }
                                break;
                            }
                        }
                        _ => {}
                    }
                }
                alive.store(false, Ordering::SeqCst);
                pending.lock().unwrap_or_else(|e| e.into_inner()).clear();
                let _ = tx.try_send(json!({"method": "__closed"}));
            })
        };
        let client = Self { stdin, pending, next: AtomicU64::new(1), alive, events: Mutex::new(events), fault, _child: child, reader };
        // experimentalApi: needed for `dynamicTools`.
        client.request("initialize", json!({"clientInfo": {"name": "sheansuke-agents", "title": null, "version": "0"}, "capabilities": {"experimentalApi": true}}), START_TIMEOUT).await?;
        client.notify("initialized", json!({})).await?;
        Ok(client)
    }
    pub(super) fn is_alive(&self) -> bool { self.alive.load(Ordering::SeqCst) }
    async fn write(&self, value: Value) -> Result<(), String> {
        let mut stdin = self.stdin.lock().await;
        stdin.write_all(&line(&value)).await.map_err(|_| "Codex ya no responde.".to_owned())?;
        stdin.flush().await.map_err(|_| "Codex ya no responde.".to_owned())
    }
    async fn notify(&self, method: &str, params: Value) -> Result<(), String> { self.write(json!({"jsonrpc": "2.0", "method": method, "params": params})).await }
    async fn request(&self, method: &str, params: Value, timeout: Duration) -> Result<Value, String> {
        let id = self.next.fetch_add(1, Ordering::SeqCst);
        let (tx, rx) = oneshot::channel();
        self.pending.lock().unwrap_or_else(|e| e.into_inner()).insert(id, tx);
        if let Err(e) = self.write(json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params})).await { self.pending.lock().unwrap_or_else(|e| e.into_inner()).remove(&id); return Err(e); }
        match tokio::time::timeout(timeout, rx).await {
            Ok(Ok(Ok(result))) => Ok(result),
            Ok(Ok(Err(error))) => Err(format!("{method} failed: {}", error["message"].as_str().unwrap_or("error"))),
            Ok(Err(_)) => Err("Codex ya no responde.".into()),
            Err(_) => { self.pending.lock().unwrap_or_else(|e| e.into_inner()).remove(&id); Err(format!("{method} failed: timeout")) }
        }
    }
    /// Answers a request the server made: a dynamic tool call goes through the app's tools, anything else is declined.
    async fn serve(&self, v: &Value, exec: &ToolExec) {
        let (Some(id), Some(method)) = (v.get("id"), v["method"].as_str()) else { return };
        let reply = if method == "item/tool/call" {
            let (name, args) = (v["params"]["tool"].as_str().unwrap_or_default().to_owned(), v["params"]["arguments"].clone());
            let (text, ok) = match exec(name, if args.is_null() { json!({}) } else { args }).await { Ok(text) => (text, true), Err(text) => (text, false) };
            json!({"jsonrpc": "2.0", "id": id, "result": {"contentItems": [{"type": "inputText", "text": text}], "success": ok}})
        } else {
            match answer_server_request(method) { Ok(result) => json!({"jsonrpc": "2.0", "id": id, "result": result}), Err(error) => json!({"jsonrpc": "2.0", "id": id, "error": error}) }
        };
        let _ = self.write(reply).await;
    }
}

/// A live process with the thread it talks about; its tool calls run through the session `host`.
struct Live { client: Arc<Client>, thread_id: String, fingerprint: u64, _guard: file_gate::SessionGuard, exec: ToolExec, used: StdMutex<Instant>, interrupting: StdMutex<Option<tokio::task::JoinHandle<()>>>, home: Option<PathBuf> }
impl Drop for Live { fn drop(&mut self) { codex_home::after_run(self.home.as_deref()); } }
static LIVE: LazyLock<StdMutex<HashMap<(String, String), Arc<Live>>>> = LazyLock::new(StdMutex::default);
fn live() -> std::sync::MutexGuard<'static, HashMap<(String, String), Arc<Live>>> { LIVE.lock().unwrap_or_else(|e| e.into_inner()) }
/// Whether this chat and agent have a live process (a stopped turn is interrupted in it instead of discarding the session).
pub(super) fn has_live(conversation: &str, agent: &str) -> bool { live().get(&(conversation.to_owned(), agent.to_owned())).is_some_and(|l| l.client.is_alive()) }

/// Drops the live processes of a chat that went to the trash (they would only sit idle until the reaper).
pub(super) fn drop_conversation(conversation: &str) { live().retain(|(c, _), _| c != conversation); }

fn reap() {
    let mut map = live();
    map.retain(|_, l| l.client.is_alive() && l.used.lock().unwrap_or_else(|e| e.into_inner()).elapsed() < codex_sessions::IDLE);
}
fn start_reaper() {
    static REAPER: std::sync::Once = std::sync::Once::new();
    REAPER.call_once(|| { tokio::spawn(async { loop { tokio::time::sleep(Duration::from_secs(60)).await; reap(); } }); });
}

/// The arguments of `codex app-server` with the isolation settings of an app `codex exec` turn. The file tools are not an
/// MCP server here (they are dynamic tools); only the app's own MCP servers (`servers`) are configured, under the gate URL.
fn server_args(personal: bool, gate_url: &str, servers: &[String]) -> Vec<String> {
    let mut args: Vec<String> = ["app-server", "-c", "agents.enabled=false", "-c", "project_doc_max_bytes=0",
        "--disable", "shell_tool", "--disable", "unified_exec", "--disable", "apps", "--disable", "computer_use", "--disable", "browser_use", "--disable", "view_image", "--disable", "multi_agent"]
        .iter().map(|s| s.to_string()).collect();
    args.extend(codex_profile_args(personal));
    args.extend(app_mcp::codex_args(gate_url, servers, file_gate::TOOL_TIMEOUT_SECS));
    args
}

/// The files and MCP setup of a department agent without opening a session: what the notes say and what makes a live
/// process obsolete when it changes.
async fn current_setup(agent: &chat_storage::DepartmentAgent) -> Option<(String, String, String)> {
    let department = agent.department_id.clone()?;
    let id = agent.id.clone();
    let roots = tokio::task::spawn_blocking(move || file_access::Scope::for_agent(&id, &department).map(|s| s.describe())).await.ok()?.ok()?;
    let servers = tokio::task::spawn_blocking(app_mcp_store::for_agents).await.ok()?.0;
    let names: Vec<String> = servers.iter().map(|s| s.name.clone()).collect();
    let mut notes = vec![file_gate::files_note_direct(&roots)];
    if !names.is_empty() { notes.push(app_mcp::mcp_note(&names)); }
    let signature = format!("direct;{}", servers.iter().map(|s| format!("{}:{}", s.name, s.fingerprint)).collect::<Vec<_>>().join(","));
    Some((notes.join("\n\n"), signature, roots))
}

/// What the agent's developer instructions say about the file tools. In a real run (Codex 0.172, a flow step) the model listed
/// and read files through the direct tools but never wrote, and reported "the environment is read-only": its own permissions
/// text says the sandbox is read-only, and nothing at that level told it the app's tools are different. This does.
const FILE_TOOLS_RULES: &str = "# File tools (Sheansuke Agents)\nYour environment notes may say the sandbox is read-only and that you have no shell. That only describes Codex's own built-in tools, which are off on purpose. You DO have the app's file tools in your tool list: files_list_roots, files_list, files_read, files_find, files_write, files_edit, files_create_folder, files_move, files_delete. They really create and change files in the user's department folder. When a task asks for files, save them with files_write (or files_edit) and then say which files you saved. Never answer that you cannot create files, and never paste a file's content in your reply instead of saving it, unless a files_* call actually failed (then report that error).";
fn direct_instructions(base: Option<String>) -> Option<String> { Some(match base { Some(text) if !text.trim().is_empty() => format!("{FILE_TOOLS_RULES}\n\n{text}"), _ => FILE_TOOLS_RULES.to_owned() }) }

fn input(text: &str, images: &[chat_refs::ImageFile]) -> Value {
    let mut items = vec![json!({"type": "text", "text": text, "text_elements": []})];
    items.extend(images.iter().map(|image| json!({"type": "localImage", "path": image.path.display().to_string()})));
    Value::Array(items)
}

/// Interrupts the turn when its future is dropped (the user pressed Stop): the process and its thread stay for the next message.
struct TurnGuard { client: Arc<Client>, slot: Option<Arc<Live>>, thread: String, turn: Option<String> }
impl Drop for TurnGuard {
    fn drop(&mut self) {
        let Some(turn) = self.turn.take() else { return };
        let (client, thread) = (self.client.clone(), self.thread.clone());
        let task = tokio::spawn(async move { let _ = client.request("turn/interrupt", json!({"threadId": thread, "turnId": turn}), Duration::from_secs(8)).await; });
        if let Some(live) = &self.slot { *live.interrupting.lock().unwrap_or_else(|e| e.into_inner()) = Some(task); }
    }
}

fn usage_of(total: &Value) -> TokenUsage {
    let n = |k: &str| total[k].as_u64();
    TokenUsage { input_tokens: n("inputTokens"), output_tokens: n("outputTokens"), cached_input_tokens: n("cachedInputTokens"), cache_creation_input_tokens: n("cacheWriteInputTokens").filter(|v| *v > 0) }
}

/// How one turn (one `turn/start`, plus the messages steered into it) ended.
struct Outcome { text: String, total: Option<TokenUsage> }

/// Runs one `turn/start` and returns its final answer. Dynamic tool calls are answered meanwhile. Messages that arrive in
/// the inbox are steered into the turn; those the server refuses (the turn had just ended) are returned to the caller to
/// answer as a turn of their own.
async fn run_turn(client: &Arc<Client>, slot: Option<&Arc<Live>>, thread: &str, text: &str, effort: Option<&str>, inbox: Option<&chat_steering::SteerInbox>, exec: &ToolExec, activity: &Activity, images: &[chat_refs::ImageFile]) -> Result<(Outcome, Vec<String>), String> {
    let mut params = json!({"threadId": thread, "input": input(text, images)});
    if let Some(effort) = effort { params["effort"] = json!(effort); }
    let started = client.request("turn/start", params, REQUEST_TIMEOUT).await?;
    let turn_id = started["turn"]["id"].as_str().ok_or("turn/start failed: no turn id")?.to_owned();
    activity.note("activity.started", "info", "");
    let mut guard = TurnGuard { client: client.clone(), slot: slot.cloned(), thread: thread.to_owned(), turn: Some(turn_id.clone()) };
    let mut events = client.events.lock().await;
    let deadline = tokio::time::sleep(TURN_TIMEOUT);
    tokio::pin!(deadline);
    let (mut answer, mut commentary, mut total, mut late) = (None::<String>, None::<String>, None::<TokenUsage>, Vec::<String>::new());
    let failure: Option<String> = loop {
        tokio::select! {
            event = events.recv() => {
                let Some(v) = event else { break Some(client.fault.lock().unwrap_or_else(|e| e.into_inner()).clone().unwrap_or_else(|| "Codex ya no responde.".into())) };
                if v.get("id").is_some() { client.serve(&v, exec).await; continue; }
                let method = v["method"].as_str().unwrap_or_default();
                let p = &v["params"];
                activity.tracker.touch();
                if method == "__closed" { break Some(client.fault.lock().unwrap_or_else(|e| e.into_inner()).clone().unwrap_or_else(|| "Codex se cerró durante el turno.".into())); }
                if p["turnId"].as_str().is_some_and(|t| t != turn_id) || p["turn"]["id"].as_str().is_some_and(|t| t != turn_id) { continue; }
                match method {
                    "item/completed" if p["item"]["type"] == "agentMessage" => {
                        let text = p["item"]["text"].as_str().unwrap_or_default().to_owned();
                        if !text.trim().is_empty() { activity.note("activity.message", "info", short(&text)); }
                        if p["item"]["phase"] == "commentary" { commentary = Some(text); } else { answer = Some(text); }
                    }
                    "thread/tokenUsage/updated" => total = Some(usage_of(&p["tokenUsage"]["total"])),
                    "error" if p["willRetry"] == false => { activity.note("activity.error", "error", short(p["error"]["message"].as_str().unwrap_or("error"))); break Some(p["error"]["message"].as_str().unwrap_or("error").to_owned()) }
                    "turn/completed" => match p["turn"]["status"].as_str() {
                        Some("failed") => break Some(p["turn"]["error"]["message"].as_str().unwrap_or("el turno falló").to_owned()),
                        Some("interrupted") => { activity.note("activity.interrupted", "info", ""); break Some(chat_steering::STOPPED.to_owned()) }
                        _ => break None,
                    },
                    _ => {}
                }
            }
            message = async { match inbox { Some(inbox) => inbox.recv().await, None => std::future::pending().await } } => if let Some(message) = message {
                // The server refuses a steer when the turn is no longer the active one: the message then gets a turn of its own.
                match client.request("turn/steer", json!({"threadId": thread, "expectedTurnId": turn_id, "input": input(&message, &[])}), REQUEST_TIMEOUT).await {
                    Ok(_) => activity.note("activity.steer", "info", "accepted"),
                    Err(e) => { activity.note("activity.steer", "warning", format!("rejected · {}", short(&e))); late.push(message); }
                }
            },
            _ = &mut deadline => break Some("codex no respondió antes del límite de 1800 segundos.".into()),
        }
    };
    guard.turn = None;
    if let Some(error) = failure { return Err(error); }
    while let Some(message) = inbox.and_then(|i| i.try_recv()) { late.push(message); }
    let text = answer.or(commentary).unwrap_or_default();
    Ok((Outcome { text, total }, late))
}

/// `thread/start` parameters of an agent turn: read-only sandbox, approvals never (the app's tools ask inside the call),
/// the agent's instructions, and the app's file tools as direct (non-deferred) dynamic tools.
fn thread_params(cwd: &Path, instructions: Option<String>, model: Option<&str>, tools: Vec<Value>, ephemeral: bool) -> Value {
    let mut params = json!({"cwd": cwd.to_string_lossy(), "approvalPolicy": "never", "sandbox": "read-only", "developerInstructions": instructions, "dynamicTools": tools, "ephemeral": ephemeral});
    if let Some(model) = model { params["model"] = json!(model); }
    params
}

/// The process of a Codex turn with the app's settings and its login, or None when it cannot start (nothing ran).
async fn start_process(cwd: &Path, gate_url: &str, servers: &[String]) -> Result<(Arc<Client>, Option<PathBuf>), String> {
    let personal = codex_home::personal_config();
    let home = codex_home::prepare(personal).map_err(|e| format!("Codex home: {e}"))?;
    let env: Vec<(String, String)> = home.iter().map(|h| ("CODEX_HOME".to_owned(), h.to_string_lossy().into_owned())).collect();
    let status = child_with("codex", &["login", "status"], cwd, None, &ChildOptions { env: env.clone(), ..ChildOptions::default() }).await;
    if !status.is_ok_and(|s| s.contains("Logged in using ChatGPT")) { codex_home::after_run(home.as_deref()); return Err("no ChatGPT sign-in confirmed".into()); }
    match tokio::time::timeout(START_TIMEOUT, Client::spawn(&server_args(personal, gate_url, servers), cwd, &env)).await {
        Ok(Ok(client)) => Ok((Arc::new(client), home)),
        other => { codex_home::after_run(home.as_deref()); Err(format!("app-server did not start: {}", match other { Ok(Err(e)) => short(&e), _ => "timeout".into() })) }
    }
}

fn codex_failure(detail: &str) -> String { format!("codex terminó con un error. Revisa el modelo solicitado, inicio de sesión, red y cupo en su cliente oficial. Detalle: {}", detail.chars().take(300).collect::<String>()) }

/// One step of an ordered flow through the app-server: its own process and an ephemeral thread; the process ends with the step
/// (or when the step's future is dropped by a restart or a stop). `prompt` is the whole task text, notes included.
/// None: the app-server cannot be used (nothing ran), the caller runs the step with `codex exec`.
pub(super) async fn flow_turn(t: &AgentTurn<'_>, host: file_gate::ToolHost, gate_url: &str, instructions: Option<String>, servers: &[String], prompt: &str) -> Option<Result<(String, Option<TokenUsage>), String>> {
    let (client, home) = match start_process(t.cwd, gate_url, servers).await { Ok(started) => started, Err(reason) => { fallback(t.agent, &reason); return None; } };
    let result = flow_run(t, &client, host, instructions, prompt).await;
    codex_home::after_run(home.as_deref());
    result
}
async fn flow_run(t: &AgentTurn<'_>, client: &Arc<Client>, host: file_gate::ToolHost, instructions: Option<String>, prompt: &str) -> Option<Result<(String, Option<TokenUsage>), String>> {
    let tools = host.dynamic_tools();
    report_tools(&watch_of(t.agent), &tools);
    let started = match client.request("thread/start", thread_params(t.cwd, direct_instructions(instructions), t.model.as_deref(), tools, true), START_TIMEOUT).await { Ok(v) => v, Err(e) => { fallback(t.agent, &short(&e)); return None; } };
    let Some(thread) = started["thread"]["id"].as_str().map(str::to_owned) else { fallback(t.agent, "thread/start answered without a thread id"); return None };
    if let Some(model) = started["model"].as_str() { run_record::note_model(model); }
    let exec = exec_of(host, watch_of(t.agent));
    let activity = Activity::new(t.agent);
    let reply = run_turn(client, None, &thread, prompt, t.effort.as_deref(), None, &exec, &activity, &chat_refs::image_files(t.attachments)).await;
    Some(match reply {
        Ok((outcome, _)) => output_text(&outcome.text).map(|text| (text, outcome.total)),
        Err(error) if error == chat_steering::STOPPED => Err(error),
        Err(error) => Err(codex_failure(&error)),
    })
}

/// One private-chat turn of a Codex agent through its app-server. None: the app-server cannot be used (nothing ran), so
/// the caller runs the turn with `codex exec`.
pub(super) async fn turn(t: &AgentTurn<'_>, prompt: &(dyn Fn(bool) -> String + Sync)) -> Option<Result<(String, Option<TokenUsage>), String>> {
    let (session, inbox) = (t.session.as_ref()?, t.steer.as_ref()?);
    let key = session.key.clone();
    match prepare(t, session, prompt).await {
        Ok(Some((live, text, before, fingerprint))) => Some(answer(t, session, inbox, live, text, before, fingerprint, &key).await),
        Ok(None) | Err(_) => { inbox.refuse(); None }
    }
}

type Prepared = (Arc<Live>, String, TokenUsage, u64);
/// Finds or starts the process and thread for this turn and builds its prompt. Ok(None): not available (fall back).
async fn prepare(t: &AgentTurn<'_>, session: &codex_sessions::ChatSession, prompt: &(dyn Fn(bool) -> String + Sync)) -> Result<Option<Prepared>, String> {
    let Some((setup, signature, _roots)) = current_setup(t.agent).await else { fallback(t.agent, "the department folders could not be read"); return Ok(None) };
    let mut profile = t.profile.clone();
    let key = session.key.clone();
    let fingerprint = codex_sessions::fingerprint(&profile, &format!("{setup}\u{1}{signature}"), t.model.as_deref(), t.effort.as_deref(), true);
    let references = t.has_references.then(|| chat_refs::REFERENCES_NOTE_WITH_FILES.to_owned());
    let compose = |body: String| -> String { let mut parts = vec![setup.clone()]; parts.extend(references.clone()); parts.push(body); parts.join("\n\n") };
    let resumed_body = session.delta.as_deref().map(|delta| references.iter().cloned().chain([delta_prompt(delta, true)]).collect::<Vec<_>>().join("\n\n"));
    let saved = resumed_body.as_ref().and_then(|_| codex_sessions::resumable(&key, fingerprint));
    // A live process of this thread is reused as it is.
    let existing = live().get(&key).cloned().filter(|l| l.client.is_alive() && l.fingerprint == fingerprint);
    if let (Some(live), Some((thread, _, before)), Some(body)) = (&existing, &saved, &resumed_body) {
        if &live.thread_id == thread {
            let interrupting = live.interrupting.lock().unwrap_or_else(|e| e.into_inner()).take();
            if let Some(task) = interrupting { let _ = tokio::time::timeout(Duration::from_secs(10), task).await; }
            *live.used.lock().unwrap_or_else(|e| e.into_inner()) = Instant::now();
            return Ok(Some((live.clone(), body.clone(), before.clone(), fingerprint)));
        }
    }
    // A new process and thread (its tools are fixed at thread/start): the saved session of an older process is not continued.
    live().remove(&key);
    codex_sessions::forget(&key);
    start_reaper();
    let mcp = app_mcp::TurnMcp::for_turn().await;
    let Ok(Some(files)) = file_gate::open_with(t.agent, mcp, &t.turn_id).await else { fallback(t.agent, "the file tools session could not be opened"); return Ok(None) };
    profile.skill_paths = Some(files.skill_paths(&profile.skills));
    let names = files.session.mcp.names();
    let (client, home) = match start_process(t.cwd, &files.url, &names).await { Ok(started) => started, Err(reason) => { fallback(t.agent, &reason); return Ok(None); } };
    let host = files.host();
    let tools = host.dynamic_tools();
    report_tools(&watch_of(t.agent), &tools);
    let started = match client.request("thread/start", thread_params(t.cwd, direct_instructions(instructions_text(Some(&profile))), t.model.as_deref(), tools, false), START_TIMEOUT).await { Ok(v) => v, Err(e) => { fallback(t.agent, &short(&e)); codex_home::after_run(home.as_deref()); return Ok(None); } };
    let Some(thread_id) = started["thread"]["id"].as_str().map(str::to_owned) else { fallback(t.agent, "thread/start answered without a thread id"); return Ok(None) };
    if let Some(model) = started["model"].as_str() { run_record::note_model(model); }
    let entry = Arc::new(Live { client, thread_id, fingerprint, _guard: files, exec: exec_of(host, watch_of(t.agent)), used: StdMutex::new(Instant::now()), interrupting: StdMutex::default(), home });
    live().insert(key, entry.clone());
    Ok(Some((entry, compose(prompt(true)), TokenUsage::default(), fingerprint)))
}

#[allow(clippy::too_many_arguments)]
async fn answer(t: &AgentTurn<'_>, session: &codex_sessions::ChatSession, inbox: &chat_steering::SteerInbox, live_entry: Arc<Live>, first: String, before: TokenUsage, fingerprint: u64, key: &(String, String)) -> Result<(String, Option<TokenUsage>), String> {
    // The tool summary under the reply covers this turn only.
    live_entry._guard.set_turn(&t.turn_id);
    { let mcp = &live_entry._guard.session.mcp; mcp.calls.lock().unwrap_or_else(|e| e.into_inner()).clear(); mcp.notes.lock().unwrap_or_else(|e| e.into_inner()).clear(); }
    let (mut text, mut total, mut prompt) = (Vec::<String>::new(), None::<TokenUsage>, first);
    let activity = Activity::new(t.agent);
    let first_images = chat_refs::image_files(t.attachments);
    for round in 0..=MAX_FOLLOW_UPS {
        let (outcome, late) = match run_turn(&live_entry.client, Some(&live_entry), &live_entry.thread_id, &prompt, t.effort.as_deref(), Some(inbox), &live_entry.exec, &activity, if round == 0 { &first_images } else { &[] }).await {
            Ok(done) => done,
            Err(error) => { live().remove(key); codex_sessions::forget(key); return Err(if error == chat_steering::STOPPED { error } else { codex_failure(&error) }); }
        };
        if !outcome.text.trim().is_empty() { text.push(outcome.text); }
        if outcome.total.is_some() { total = outcome.total; }
        if late.is_empty() || round == MAX_FOLLOW_UPS { break; }
        prompt = late.join("\n\n");
    }
    let usage = total.as_ref().map(|total| codex_sessions::turn_usage(total, &before));
    codex_sessions::remember(session, live_entry.thread_id.clone(), fingerprint, Path::new(&t.cwd), total.clone().unwrap_or_default(), usage.as_ref());
    // A session that grew too big starts over next time (its process goes with it).
    if usage.as_ref().and_then(|u| u.input_tokens).is_some_and(|n| n > codex_sessions::MAX_TURN_INPUT_TOKENS) { live().remove(key); }
    codex_home::after_run(live_entry.home.as_deref());
    let summary = app_mcp::turn_summary(&live_entry._guard.session.mcp, matches!(t.language, Language::Es));
    let reply = text.join("\n\n");
    output_text(&reply).map(|reply| (format!("{reply}{summary}"), usage)).map_err(|e| format!("{e}{summary}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn images_go_to_the_app_server_as_local_image_items_after_the_text() {
        let image = chat_refs::ImageFile { mime: "image/png", path: PathBuf::from("C:/x/a.png") };
        let items = input("mira", &[image]);
        assert_eq!(items[0]["type"], "text");
        assert_eq!((items[1]["type"].as_str(), items[1]["path"].as_str()), (Some("localImage"), Some("C:/x/a.png")));
        assert_eq!(input("hola", &[]).as_array().map(Vec::len), Some(1));
    }

    #[test]
    fn the_server_gets_the_isolation_and_file_tool_settings_of_a_codex_exec_turn() {
        let args = server_args(false, "http://127.0.0.1:9/mcp/tok", &[]);
        assert_eq!(args[0], "app-server");
        for expected in ["agents.enabled=false", "project_doc_max_bytes=0", "skills.include_instructions=false"] {
            assert!(args.iter().any(|a| a == expected), "{expected} missing in {args:?}");
        }
        // The file tools are dynamic tools now: no MCP server named "files" is configured (its tools were deferred).
        assert!(!args.iter().any(|a| a.contains("mcp_servers.files")), "{args:?}");
        for disabled in ["shell_tool", "unified_exec", "apps", "multi_agent"] { assert!(args.windows(2).any(|w| w[0] == "--disable" && w[1] == disabled), "{disabled}"); }
        assert!(!server_args(true, "u", &[]).iter().any(|a| a.contains("skills.include_instructions")), "the personal config keeps the user's skills catalog");
    }
    /// Real Codex through the real engine pieces (file gate, sessions, steering), in a TEMPORARY app folder: it uses a
    /// little of the Codex plan (four short turns). `cargo test live_codex -- --ignored --nocapture`
    #[tokio::test]
    #[ignore = "Runs the installed Codex client"]
    async fn live_codex_app_server_steers_asks_approvals_and_keeps_the_cache() {
        let real = PathBuf::from(std::env::var_os("USERPROFILE").unwrap()).join(".codex");
        let temp = std::env::temp_dir().join(format!("sheansuke-live-{}", Uuid::new_v4()));
        fs::create_dir_all(&temp).unwrap();
        // SAFETY: this ignored test runs alone (`--ignored` with a filter), nothing else reads the environment meanwhile.
        unsafe { std::env::set_var("CODEX_HOME", &real); std::env::set_var("USERPROFILE", &temp); }
        chat_storage::initialize().unwrap();
        let agent = chat_storage::add_agent("tester", "codex", Some("default")).unwrap();
        let conversation = match chat_storage::list_conversations().unwrap().into_iter().find(|c| c.kind == "private" && c.agent_id.as_deref() == Some(agent.id.as_str())) { Some(c) => c.id, None => chat_storage::create_conversation("private", Some(&agent.id), "t").unwrap().id };
        let folder = chat_storage::department_folder("default").unwrap();
        fs::write(folder.join("hello.txt"), "The code word is CANTALOUPE.").unwrap();
        let outside = temp.join("outside"); fs::create_dir_all(&outside).unwrap();
        let secret = outside.join("secret.txt"); fs::write(&secret, "The second word is ZETA.").unwrap();
        let app = App { root: temp.clone(), runs: Mutex::new(HashMap::new()) };
        let message = |role: &str, text: &str| chat_storage::StoredMessage { agent: agent.id.clone(), agent_name: "tester".into(), thread: conversation.clone(), mode: "live".into(), role: role.into(), text: text.into(), model: None, effort: None, flow_id: None, flow_step: None, created_at: None, steer: false, turn_id: None, seq: None, run: None };
        let ask = |text: &str| ChatRequest { agent: agent.id.clone(), mode: Mode::Live, turns: vec![ChatTurn { role: "user".into(), text: text.into() }], model: None, effort: None, language: Language::En, references: Vec::new(), conversation: Some(conversation.clone()) };
        let say = |text: &'static str| { chat_storage::save_message(message("user", text)).unwrap(); ask(text) };
        let ratio = |u: &Option<TokenUsage>| u.as_ref().map(|u| (u.input_tokens.unwrap_or(0), u.cached_input_tokens.unwrap_or(0)));

        // Turn 1: a file tool call inside the department, and a message steered into the running turn.
        let first = say("Use your file tool to read hello.txt, then call the file tool list once more, then tell me the code word in one line.");
        let steer_request = chat_steering::SteerRequest { conversation: conversation.clone(), agent: agent.id.clone(), message: message("user", "Also end your answer with the word BANANA.") };
        let (reply, steered) = tokio::join!(direct_chat_with(&app, first, |id| chat_storage::get_agent(id, true)), async {
            for _ in 0..60 {
                tokio::time::sleep(Duration::from_millis(500)).await;
                let r = chat_steering::steer_chat(chat_steering::SteerRequest { conversation: conversation.clone(), agent: agent.id.clone(), message: message("user", "Also end your answer with the word BANANA.") }).await.unwrap();
                if r.status != "idle" { return r.status; }
            }
            "never-busy"
        });
        let _ = steer_request;
        let reply = reply.unwrap_or_else(|e| panic!("turn 1 failed: {e:?}"));
        println!("TURN 1 steer={steered} usage(in,cached)={:?}
{}
", ratio(&reply.usage), reply.text);
        assert!(reply.text.to_uppercase().contains("CANTALOUPE"), "the file tool worked through the app-server");
        assert_eq!(steered, "steered");
        assert!(reply.text.to_uppercase().contains("BANANA"), "the steered message reached the same turn");
        chat_storage::save_message(message("assistant", &reply.text)).unwrap();
        assert!(has_live(&conversation, &agent.id), "the process stays for the next message");

        // Turn 2: a file outside the department: the gate asks the user inside the tool call; the test answers it like the UI.
        let second = say(Box::leak(format!("Use your file tool to read this file and tell me the second word: {}", secret.display()).into_boxed_str()));
        let (reply2, approvals) = tokio::join!(direct_chat_with(&app, second, |id| chat_storage::get_agent(id, true)), async {
            let mut answered = 0;
            for _ in 0..120 {
                tokio::time::sleep(Duration::from_millis(500)).await;
                for item in file_gate::pending("default") { if file_gate::decide(&item.id, true).is_ok() { answered += 1; } }
                if answered > 0 && !has_live("never", "never") { break; }
            }
            answered
        });
        let reply2 = reply2.unwrap_or_else(|e| panic!("turn 2 failed: {e:?}"));
        println!("TURN 2 approvals={approvals} usage(in,cached)={:?}
{}
", ratio(&reply2.usage), reply2.text);
        assert!(approvals >= 1, "the approval card was asked through the existing gate");
        assert!(reply2.text.to_uppercase().contains("ZETA"));
        chat_storage::save_message(message("assistant", &reply2.text)).unwrap();

        // Turn 3: cache of the continued thread.
        let reply3 = direct_chat_with(&app, say("Which two code words did you read? One line, no tools."), |id| chat_storage::get_agent(id, true)).await.unwrap_or_else(|e| panic!("turn 3 failed: {e:?}"));
        let (input, cached) = ratio(&reply3.usage).unwrap();
        println!("TURN 3 usage(in,cached)=({input},{cached}) = {:.1}% cached
{}
", 100.0 * cached as f64 / input.max(1) as f64, reply3.text);
        assert!(reply3.text.to_uppercase().contains("CANTALOUPE") && reply3.text.to_uppercase().contains("ZETA"));
        assert!(cached as f64 / input.max(1) as f64 > 0.8, "the cache stays high on a live thread");
    }

    /// A scripted fake of `codex app-server` (node): checks what the client sends and plays one turn. Mode "steer" waits for
    /// a `turn/steer` before it answers, "refuse" refuses it, "stop" waits for `turn/interrupt`.
    const FAKE_SERVER: &str = r#"
const mode = process.env.FAKE_MODE || 'tool';
const rl = require('readline').createInterface({ input: process.stdin });
const send = (o) => process.stdout.write(JSON.stringify(o) + '\n');
let tools = [], experimental = false, steered = null, toolResult = null, turnId = 'turn-1', thread = null, started = false;
const finish = (text) => {
  send({ method: 'item/completed', params: { threadId: thread, turnId, item: { type: 'agentMessage', phase: 'commentary', text: 'working' } } });
  send({ method: 'item/completed', params: { threadId: thread, turnId, item: { type: 'agentMessage', phase: 'final_answer', text } } });
  send({ method: 'thread/tokenUsage/updated', params: { threadId: thread, turnId, tokenUsage: { total: { inputTokens: 1000, cachedInputTokens: 900, outputTokens: 20, cacheWriteInputTokens: 0, totalTokens: 1020 }, last: {} } } });
  send({ method: 'turn/completed', params: { threadId: thread, turn: { id: turnId, status: 'completed' } } });
};
const summary = () => `tools=${tools.map(t => t.name).join(',')} direct=${tools.every(t => t.deferLoading === false && t.type === 'function')} experimental=${experimental} result=${toolResult}${steered ? ' steered=' + steered : ''}`;
rl.on('line', (line) => {
  const m = JSON.parse(line);
  if (m.method === 'initialize') { experimental = !!(m.params.capabilities && m.params.capabilities.experimentalApi); return send({ id: m.id, result: {} }); }
  if (m.method === 'thread/start') { tools = m.params.dynamicTools || []; thread = 'thread-1'; return send({ id: m.id, result: { thread: { id: thread } } }); }
  if (m.method === 'turn/start') {
    send({ id: m.id, result: { turn: { id: turnId, status: 'inProgress' } } });
    if (mode === 'tool' || mode === 'deny') return send({ id: 900, method: 'item/tool/call', params: { threadId: thread, turnId, callId: 'c1', tool: mode === 'deny' ? 'delete' : 'write', arguments: { path: 'a.txt', content: 'x' } } });
    if (mode === 'steer' || mode === 'refuse') return;
    return;
  }
  if (m.id === 900) { toolResult = m.result.contentItems[0].text + '|success=' + m.result.success; return finish(summary()); }
  if (m.method === 'turn/steer') {
    if (mode === 'refuse') return send({ id: m.id, error: { code: -32000, message: 'expected turn id does not match' } });
    steered = m.params.input[0].text; send({ id: m.id, result: { turnId } }); return finish(summary());
  }
  if (m.method === 'turn/interrupt') { send({ id: m.id, result: {} }); send({ method: 'turn/completed', params: { threadId: thread, turn: { id: turnId, status: 'interrupted' } } }); }
});
"#;

    async fn fake(mode: &str) -> Option<Arc<Client>> {
        if std::process::Command::new("node").arg("--version").output().is_err() { eprintln!("node not found: fake app-server test skipped"); return None; }
        // A file, not `-e`: the script has quotes and lines that Windows command lines mangle.
        let file = std::env::temp_dir().join(format!("sheansuke-fake-app-server-{}.cjs", Uuid::new_v4()));
        fs::write(&file, FAKE_SERVER).unwrap();
        let mut c = Command::new("node");
        c.arg(&file).env("FAKE_MODE", mode).kill_on_drop(true).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::inherit());
        Some(Arc::new(Client::from_child(c.spawn().unwrap()).await.expect("the fake answers initialize")))
    }
    fn test_agent(id: &str) -> agent_activity::Watch { agent_activity::Watch { department: "dep-codex-act".into(), agent_id: id.into(), agent_name: id.into() } }
    fn test_activity() -> Activity { let watch = test_agent("act-test"); Activity { tracker: agent_activity::Tracker::start(watch.clone(), "codex"), watch } }
    fn events_of(agent: &str) -> Vec<(String, String, String)> {
        agent_output::since(0, Some("dep-codex-act")).entries.into_iter().filter(|e| e.agent_id.as_deref() == Some(agent)).map(|e| (e.kind, e.level.to_owned(), e.detail.unwrap_or_default())).collect()
    }
    fn tools_for_test() -> Vec<Value> { vec![json!({"type": "function", "name": "write", "description": "w", "inputSchema": {"type": "object"}, "deferLoading": false}), json!({"type": "function", "name": "delete", "description": "d", "inputSchema": {"type": "object"}, "deferLoading": false})] }
    fn exec_with(log: Arc<StdMutex<Vec<(String, Value)>>>, reply: fn(&str) -> Result<String, String>) -> ToolExec {
        Arc::new(move |name, args| { let log = log.clone(); Box::pin(async move { log.lock().unwrap().push((name.clone(), args)); reply(&name) }) })
    }

    #[tokio::test]
    async fn direct_tools_are_sent_and_each_call_is_answered_through_the_tool_executor() {
        let Some(client) = fake("tool").await else { return };
        let started = client.request("thread/start", thread_params(Path::new("."), Some("be brief".into()), Some("gpt-x"), tools_for_test(), true), START_TIMEOUT).await.unwrap();
        assert_eq!(started["thread"]["id"], "thread-1");
        let log = Arc::new(StdMutex::new(Vec::new()));
        let exec = exec_with(log.clone(), |_| Ok("written a.txt (1 bytes)".into()));
        let (outcome, late) = run_turn(&client, None, "thread-1", "make a file", Some("low"), None, &exec, &test_activity(), &[]).await.unwrap();
        assert!(late.is_empty());
        // dynamic tools were sent as plain functions, the experimental API was requested, the call reached the executor and its text went back
        assert_eq!(outcome.text, "tools=write,delete direct=true experimental=true result=written a.txt (1 bytes)|success=true");
        assert_eq!(log.lock().unwrap().as_slice(), [("write".to_owned(), json!({"path": "a.txt", "content": "x"}))]);
        // usage is the thread's cumulative total, cached input included
        let usage = outcome.total.unwrap();
        assert_eq!((usage.input_tokens, usage.cached_input_tokens, usage.output_tokens), (Some(1000), Some(900), Some(20)));
    }

    #[tokio::test]
    async fn tool_calls_messages_and_failures_are_written_in_the_output_log_without_contents() {
        let Some(client) = fake("tool").await else { return };
        let watch = test_agent("act-ok");
        let ok = Activity { tracker: agent_activity::Tracker::start(watch.clone(), "codex"), watch: watch.clone() };
        report_tools(&watch, &tools_for_test());
        client.request("thread/start", thread_params(Path::new("."), None, None, tools_for_test(), true), START_TIMEOUT).await.unwrap();
        let exec = logged(exec_with(Arc::default(), |_| Ok("done".into())), watch);
        run_turn(&client, None, "thread-1", "go", None, None, &exec, &ok, &[]).await.unwrap();
        let events = events_of("act-ok");
        let kinds: Vec<&str> = events.iter().map(|e| e.0.as_str()).collect();
        assert_eq!(kinds, ["activity.tools", "activity.started", "activity.tool", "activity.message", "activity.message"], "{events:?}");
        assert_eq!(events[0].2, "2 · write, delete");
        assert_eq!(events[2].2, "write · a.txt", "tool and path only: the content argument is never logged");
        assert!(!events.iter().any(|e| e.2.contains("\"content\"") || e.2.contains("x\"")));
        // A refused call is a warning with the start of the gate's error.
        let Some(client) = fake("deny").await else { return };
        let watch = test_agent("act-fail");
        let act = Activity { tracker: agent_activity::Tracker::start(watch.clone(), "codex"), watch: watch.clone() };
        client.request("thread/start", thread_params(Path::new("."), None, None, tools_for_test(), true), START_TIMEOUT).await.unwrap();
        let exec = logged(exec_with(Arc::default(), |_| Err("files.rejected: the user rejected this operation".into())), watch);
        run_turn(&client, None, "thread-1", "go", None, None, &exec, &act, &[]).await.unwrap();
        let failed = events_of("act-fail").into_iter().find(|e| e.0 == "activity.toolFailed").expect("a failed tool call is logged");
        assert_eq!((failed.1.as_str(), failed.2.as_str()), ("warning", "delete · files.rejected: the user rejected this operation"));
    }

    #[test]
    fn falling_back_to_codex_exec_is_written_in_the_output_log_with_the_reason() {
        let agent = chat_storage::DepartmentAgent { id: "act-fb".into(), department_id: Some("dep-codex-act".into()), name: "ana".into(), provider: "codex".into(), enabled: true, default_model: None, default_effort: None, instructions: String::new(), folder: String::new(), flow_position: None, is_coordinator: false };
        fallback(&agent, "app-server did not start: timeout");
        let events = events_of("act-fb");
        assert_eq!(events, [("codex.fallback".to_owned(), "warning".to_owned(), "app-server did not start: timeout".to_owned())]);
    }

    #[tokio::test]
    async fn a_refused_or_failed_tool_call_comes_back_as_an_unsuccessful_result() {
        let Some(client) = fake("deny").await else { return };
        client.request("thread/start", thread_params(Path::new("."), None, None, tools_for_test(), true), START_TIMEOUT).await.unwrap();
        let exec = exec_with(Arc::default(), |_| Err("files.rejected: the user rejected this operation".into()));
        let (outcome, _) = run_turn(&client, None, "thread-1", "delete it", None, None, &exec, &test_activity(), &[]).await.unwrap();
        assert!(outcome.text.ends_with("result=files.rejected: the user rejected this operation|success=false"), "{}", outcome.text);
    }

    #[tokio::test]
    async fn a_message_steered_into_the_turn_reaches_the_server_and_a_refused_one_is_returned_for_its_own_turn() {
        for (mode, expect_steered) in [("steer", true), ("refuse", false)] {
            let Some(client) = fake(mode).await else { return };
            client.request("thread/start", thread_params(Path::new("."), None, None, vec![], true), START_TIMEOUT).await.unwrap();
            let turn = chat_steering::begin(Some(&format!("c-{mode}")), "a", true).unwrap();
            let inbox = turn.inbox().unwrap();
            let Some(tx) = chat_steering::sender_for_test(&format!("c-{mode}"), "a") else { panic!("steerable") };
            tx.send("also add tests".into()).unwrap();
            let exec = exec_with(Arc::default(), |_| Ok(String::new()));
            let act = test_activity();
            let run = run_turn(&client, None, "thread-1", "work", None, Some(&inbox), &exec, &act, &[]);
            if expect_steered {
                let (outcome, late) = run.await.unwrap();
                assert!(late.is_empty() && outcome.text.ends_with("steered=also add tests"), "{}", outcome.text);
            } else {
                // The server refuses the steer and never finishes the turn by itself: stop it like the user would.
                let stop = async { tokio::time::sleep(Duration::from_millis(400)).await; client.request("turn/interrupt", json!({"threadId": "thread-1", "turnId": "turn-1"}), REQUEST_TIMEOUT).await.unwrap(); };
                let (result, _) = tokio::join!(run, stop);
                assert_eq!(result.err().as_deref(), Some(chat_steering::STOPPED), "an interrupted turn ends as stopped");
            }
        }
    }

    #[tokio::test]
    async fn dropping_a_turn_interrupts_it_in_the_server() {
        let Some(client) = fake("stop").await else { return };
        client.request("thread/start", thread_params(Path::new("."), None, None, vec![], true), START_TIMEOUT).await.unwrap();
        let exec = exec_with(Arc::default(), |_| Ok(String::new()));
        // The turn never ends by itself; the select drops it like the Stop button does.
        let result = tokio::time::timeout(Duration::from_millis(500), run_turn(&client, None, "thread-1", "work", None, None, &exec, &test_activity(), &[])).await;
        assert!(result.is_err(), "still running when dropped");
        // The guard sent turn/interrupt: the fake answers it with a turn/completed (interrupted) that a next turn must skip.
        tokio::time::sleep(Duration::from_millis(300)).await;
        assert!(client.is_alive());
    }

    #[test]
    fn the_thread_is_read_only_ephemeral_for_flows_and_never_asks_for_approval() {
        let params = thread_params(Path::new("C:/x"), Some("rules".into()), Some("m"), tools_for_test(), true);
        assert_eq!((params["sandbox"].as_str(), params["approvalPolicy"].as_str(), params["ephemeral"].as_bool()), (Some("read-only"), Some("never"), Some(true)));
        assert_eq!(params["dynamicTools"].as_array().unwrap().len(), 2);
        assert_eq!(params["model"], "m");
        assert!(!thread_params(Path::new("."), None, None, vec![], false)["ephemeral"].as_bool().unwrap());
    }

    #[test]
    fn the_developer_instructions_say_the_app_file_tools_work_despite_the_read_only_sandbox() {
        let text = direct_instructions(Some("Eres un desarrollador.".into())).unwrap();
        for needle in ["files_write", "read-only", "Never answer that you cannot create files", "Eres un desarrollador."] { assert!(text.contains(needle), "{needle}"); }
        assert!(text.find("files_write").unwrap() < text.find("Eres un desarrollador.").unwrap(), "the rules come first");
        assert_eq!(direct_instructions(None).unwrap(), FILE_TOOLS_RULES);
        assert_eq!(direct_instructions(Some("  ".into())).unwrap(), FILE_TOOLS_RULES);
    }

    #[test]
    fn server_requests_are_declined_never_approved() {
        assert_eq!(answer_server_request("mcpServer/elicitation/request").unwrap()["action"], "decline");
        assert!(answer_server_request("item/commandExecution/requestApproval").is_err());
    }
    #[test]
    fn usage_comes_from_the_threads_cumulative_total() {
        let total = json!({"totalTokens": 26211, "inputTokens": 26197, "cachedInputTokens": 16640, "cacheWriteInputTokens": 0, "outputTokens": 14, "reasoningOutputTokens": 0});
        let usage = usage_of(&total);
        assert_eq!((usage.input_tokens, usage.cached_input_tokens, usage.output_tokens, usage.cache_creation_input_tokens), (Some(26197), Some(16640), Some(14), None));
        let turn = codex_sessions::turn_usage(&usage, &TokenUsage { input_tokens: Some(13089), cached_input_tokens: Some(3712), output_tokens: Some(7), cache_creation_input_tokens: None });
        assert_eq!((turn.input_tokens, turn.cached_input_tokens), (Some(13108), Some(12928)));
    }

    #[tokio::test]
    async fn lines_are_read_whole_and_a_line_over_the_limit_is_refused() {
        let mut ok = tokio::io::BufReader::new(&b"{\"a\":1}
last"[..]);
        assert_eq!(read_line_bounded(&mut ok, 16).await.unwrap().unwrap(), b"{\"a\":1}
");
        assert_eq!(read_line_bounded(&mut ok, 16).await.unwrap().unwrap(), b"last", "a final line without newline");
        assert!(read_line_bounded(&mut ok, 16).await.unwrap().is_none());
        // 1 MiB with no newline against a 1 KiB limit: refused without buffering it all.
        let big = vec![b'x'; 1 << 20];
        let mut reader = tokio::io::BufReader::with_capacity(256, &big[..]);
        let error = read_line_bounded(&mut reader, 1024).await.unwrap_err();
        assert_eq!(error.kind(), std::io::ErrorKind::InvalidData);
    }
}
