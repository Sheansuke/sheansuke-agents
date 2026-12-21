//! Non-interactive command execution. This module does not authorize commands; the caller must obtain approval first.
//! A job object/process group provides best-effort descendant cleanup, not a sandbox: a program can escape it.
use std::{collections::VecDeque, io, path::Path, process::Stdio, sync::Mutex, time::Duration};
use tokio::{io::{AsyncRead, AsyncReadExt}, process::Command, sync::watch};
use serde::{Deserialize, Serialize};

const MAX_OUTPUT: usize = 128 * 1024;
const MAX_RUNTIME: Duration = Duration::from_secs(15 * 60);
const DRAIN_TIMEOUT: Duration = Duration::from_secs(3);

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct ResultData {
    pub exit_code: Option<i32>,
    pub cancelled: bool,
    pub timed_out: bool,
    pub stdout: String,
    pub stderr: String,
    pub stdout_truncated: bool,
    pub stderr_truncated: bool,
}

const MAX_RUNNING: usize = 4;
const MAX_HISTORY: usize = 100;

/// Keep only variables needed to locate the shell/toolchain and temporary or user config folders. Project scripts must
/// not inherit API keys, app tokens, provider credentials, or arbitrary NODE/GIT config from the engine.
const SAFE_ENV: &[&str] = &[
    "PATH", "PATHEXT", "SYSTEMROOT", "WINDIR", "SYSTEMDRIVE", "COMSPEC", "TEMP", "TMP", "TMPDIR",
    "USERPROFILE", "HOME", "HOMEDRIVE", "HOMEPATH", "APPDATA", "LOCALAPPDATA", "PROGRAMDATA",
    // Common toolchain locations (Volta/npm and Rust's user-installed toolchains).
    "VOLTA_HOME", "NVM_HOME", "NVM_SYMLINK", "FNM_DIR", "PNPM_HOME", "BUN_INSTALL", "CARGO_HOME", "RUSTUP_HOME",
    "CODEX_MCP_NODE_PATH",
    "LANG", "LC_ALL", "LC_CTYPE", "TERM", "USER", "LOGNAME",
];

pub(super) fn safe_environment_key(key: &std::ffi::OsStr) -> bool {
    let key = key.to_string_lossy();
    SAFE_ENV.iter().any(|safe| key.eq_ignore_ascii_case(safe))
}

fn scrub_environment(process: &mut Command, entries: impl IntoIterator<Item = (std::ffi::OsString, std::ffi::OsString)>) {
    for (key, _) in entries {
        if !safe_environment_key(&key) { process.env_remove(key); }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct RunView {
    pub id: String,
    pub department_id: String,
    pub agent_id: String,
    pub agent_name: String,
    pub flow_id: Option<String>,
    pub command: String,
    pub cwd: String,
    pub status: String,
    pub result: Option<ResultData>,
    pub error: Option<String>,
}

struct Run { view: RunView, session: String, cancel: Option<watch::Sender<bool>>, persisted: bool }
static RUNS: Mutex<VecDeque<Run>> = Mutex::new(VecDeque::new());

/// An unfinished entry becomes interrupted if the owning future is dropped (including session shutdown).
struct RunningGuard(String);
impl Drop for RunningGuard {
    fn drop(&mut self) {
        let mut runs = RUNS.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(run) = runs.iter_mut().find(|r| r.view.id == self.0 && r.view.status == "running") {
            run.view.status = "interrupted".into();
            run.cancel = None;
            if run.persisted { let _ = persist(&run.view); }
        }
    }
}

/// Register synchronously so the gate can serialize registration with session closure. The session identifier is
/// an internal token and is never serialized or written to the activity log.
pub(super) fn register(department: &str, agent: &str, name: &str, flow: Option<&str>, session: &str, command: &str, cwd: &Path) -> io::Result<RegisteredRun> {
    let id = uuid::Uuid::new_v4().to_string();
    let (sender, receiver) = watch::channel(false);
    {
        let mut runs = RUNS.lock().unwrap_or_else(|e| e.into_inner());
        if runs.iter().filter(|r| r.view.status == "running").count() >= MAX_RUNNING { return Err(io::Error::other("commands.busy")); }
        while runs.len() >= MAX_HISTORY {
            if let Some(i) = runs.iter().position(|r| r.view.status != "running") { runs.remove(i); } else { return Err(io::Error::other("commands.busy")); }
        }
        runs.push_back(Run { view: RunView { id:id.clone(), department_id:department.into(), agent_id:agent.into(), agent_name:name.into(), flow_id:flow.map(str::to_owned), command:command.into(), cwd:cwd.to_string_lossy().into_owned(), status:"running".into(), result:None, error:None }, session:session.into(), cancel:Some(sender), persisted:false });
    }
    Ok(RegisteredRun { id: id.clone(), guard: RunningGuard(id), receiver })
}

pub(super) struct RegisteredRun { id: String, guard: RunningGuard, receiver: watch::Receiver<bool> }
impl RegisteredRun {
/// The initial record must reach the database before execution is allowed to start.
pub(super) fn persist_before_start(&self) -> io::Result<()> {
    let mut runs = RUNS.lock().unwrap_or_else(|e| e.into_inner());
    let run = runs.iter_mut().find(|r| r.view.id == self.id).ok_or_else(|| io::Error::other("commands.notRunning"))?;
    persist(&run.view)?;
    run.persisted = true;
    Ok(())
}
pub(super) async fn execute(self, command: &str, cwd: &Path, automatic: Option<Command>) -> io::Result<ResultData> {
    let Self { id, guard: _guard, receiver } = self;
    let result = run_process(command, cwd, receiver, automatic).await;
    {
        let mut runs = RUNS.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(item) = runs.iter_mut().find(|r| r.view.id == id) {
            item.cancel = None;
            match &result {
                Ok(value) => { item.view.status = (if value.cancelled { "cancelled" } else if value.timed_out { "timedOut" } else if value.exit_code == Some(0) { "done" } else { "failed" }).into(); item.view.result = Some(value.clone()); }
                Err(_) => { item.view.status = "failed".into(); item.view.error = Some("commands.executionFailed".into()); }
            }
            if item.persisted && persist(&item.view).is_err() { item.view.error = Some("commands.historyWriteFailed".into()); }
        }
    }
    result
}
}

fn persist(view: &RunView) -> io::Result<()> {
    let mut db = super::chat_storage::open()?;
    let payload = serde_json::to_string(view).map_err(io::Error::other)?;
    super::command_store::save_run_in(&mut db, &view.id, &view.department_id, &view.status, &payload)
}

pub(super) fn persisted_list(department: &str) -> io::Result<Vec<RunView>> {
    let db = super::chat_storage::open()?;
    let mut saved: Vec<RunView> = super::command_store::run_payloads_in(&db, department)?.into_iter().map(|s| serde_json::from_str(&s).map_err(io::Error::other)).collect::<io::Result<_>>()?;
    // Overlay current state, including an explicit persistence error, over the last durable snapshot.
    for live in list(department) {
        if let Some(existing) = saved.iter_mut().find(|r| r.id == live.id) { *existing = live; }
    }
    Ok(saved)
}

pub(super) fn list(department: &str) -> Vec<RunView> {
    RUNS.lock().unwrap_or_else(|e| e.into_inner()).iter().rev().filter(|r| r.view.department_id == department).map(|r| r.view.clone()).collect()
}

/// How many agent commands are running now.
pub(super) fn running_count() -> usize {
    RUNS.lock().unwrap_or_else(|e| e.into_inner()).iter().filter(|r| r.view.status == "running").count()
}

pub(super) fn cancel(department: &str, id: &str) -> bool {
    let runs = RUNS.lock().unwrap_or_else(|e| e.into_inner());
    runs.iter().find(|r| r.view.department_id == department && r.view.id == id).and_then(|r| r.cancel.as_ref()).is_some_and(|c| c.send(true).is_ok())
}

pub(super) fn cancel_session(session: &str) {
    let runs = RUNS.lock().unwrap_or_else(|e| e.into_inner());
    for run in runs.iter().filter(|r| r.session == session) { if let Some(c) = &run.cancel { let _ = c.send(true); } }
}

/// Read to EOF even after the retention limit, preventing a noisy child from blocking on a full pipe.
async fn collect(mut input: impl AsyncRead + Unpin) -> io::Result<(String, bool)> {
    let mut kept = Vec::new();
    let mut truncated = false;
    let mut buffer = [0u8; 8192];
    loop {
        let n = input.read(&mut buffer).await?;
        if n == 0 { break; }
        let available = MAX_OUTPUT.saturating_sub(kept.len());
        kept.extend_from_slice(&buffer[..n.min(available)]);
        truncated |= n > available;
    }
    Ok((String::from_utf8_lossy(&kept).into_owned(), truncated))
}

/// Fixed shell and flags avoid personal interactive profiles. The exact shell identity must be shown at approval.
pub(super) fn shell() -> io::Result<std::path::PathBuf> {
    #[cfg(windows)]
    { Ok(std::path::PathBuf::from(std::env::var_os("SystemRoot").ok_or_else(|| io::Error::other("SystemRoot unavailable"))?).join("System32").join("cmd.exe")) }
    #[cfg(unix)]
    { Ok(std::path::PathBuf::from("/bin/sh")) }
    #[cfg(not(any(windows, unix)))]
    { Err(io::Error::other("unsupported platform")) }
}

/// Runs only after the engine has checked the exact command, directory and shell against the user's decision.
#[cfg(test)]
async fn run(command: &str, cwd: &Path, cancel: watch::Receiver<bool>) -> io::Result<ResultData> {
    run_process(command,cwd,cancel,None).await
}

async fn run_process(command: &str, cwd: &Path, mut cancel: watch::Receiver<bool>, automatic: Option<Command>) -> io::Result<ResultData> {
    if command.is_empty() || command.contains('\0') || !cwd.is_absolute() || !cwd.is_dir() {
        return Err(io::Error::other("commands.invalidRequest"));
    }
    if *cancel.borrow() { return Ok(ResultData { exit_code: None, cancelled: true, timed_out: false, stdout: String::new(), stderr: String::new(), stdout_truncated: false, stderr_truncated: false }); }
    let direct = automatic.is_some();
    let mut process = if let Some(git) = automatic { git } else {
        let mut shell = Command::new(shell()?);
        #[cfg(windows)]
        shell.args(["/d", "/s", "/c", command]);
        #[cfg(unix)]
        shell.args(["-c", command]);
        shell
    };
    #[cfg(windows)]
    { process.creation_flags(0x08000000 | windows_sys::Win32::System::Threading::CREATE_SUSPENDED); }
    #[cfg(unix)]
    { use std::os::unix::process::CommandExt; process.as_std_mut().process_group(0); }
    // Remove unsafe variables instead of rebuilding the environment block: this preserves platform-specific spellings
    // (notably Windows `Path`) and runtime lookup semantics while keeping credentials and arbitrary overrides out.
    scrub_environment(&mut process, std::env::vars_os());
    if direct {
        process.env("GIT_CONFIG_NOSYSTEM","1").env("GIT_CONFIG_GLOBAL",if cfg!(windows) { "NUL" } else { "/dev/null" })
            .env("GIT_TERMINAL_PROMPT","0").env("GIT_NO_LAZY_FETCH","1");
    }
    process.current_dir(cwd).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).kill_on_drop(true);
    let mut child = process.spawn()?;
    let group = match ProcessGroup::attach(&child) {
        Ok(group) => group,
        Err(error) => { let _ = child.kill().await; return Err(error); }
    };
    let stdout = child.stdout.take().ok_or_else(|| io::Error::other("stdout unavailable"))?;
    let stderr = child.stderr.take().ok_or_else(|| io::Error::other("stderr unavailable"))?;
    let mut out = tokio::spawn(collect(stdout));
    let mut err = tokio::spawn(collect(stderr));
    let mut cancelled = false;
    let mut timed_out = false;
    let status = tokio::select! {
        status = child.wait() => status?,
        _ = async { loop { if *cancel.borrow_and_update() { break; } if cancel.changed().await.is_err() { break; } } } => {
            cancelled = true; group.terminate(); child.kill().await.ok(); child.wait().await?
        },
        _ = tokio::time::sleep(MAX_RUNTIME) => {
            timed_out = true; group.terminate(); child.kill().await.ok(); child.wait().await?
        },
    };
    // A shell may exit while descendants keep pipes open. End the group before collecting its output.
    group.terminate();
    let outputs = tokio::time::timeout(DRAIN_TIMEOUT, async { tokio::join!(&mut out, &mut err) }).await;
    let ((stdout, stdout_truncated), (stderr, stderr_truncated)) = match outputs {
        Ok((a,b)) => (a.map_err(io::Error::other)??, b.map_err(io::Error::other)??),
        Err(_) => { out.abort(); err.abort(); return Err(io::Error::other("commands.outputDrainTimeout")); }
    };
    Ok(ResultData { exit_code: status.code(), cancelled, timed_out, stdout, stderr, stdout_truncated, stderr_truncated })
}

#[cfg(windows)]
struct ProcessGroup(windows_sys::Win32::Foundation::HANDLE);
#[cfg(windows)]
// The owned Windows job handle can be moved between Tokio workers; CloseHandle is called once on drop.
unsafe impl Send for ProcessGroup {}
#[cfg(windows)]
impl ProcessGroup {
    fn attach(child: &tokio::process::Child) -> io::Result<Self> {
        use windows_sys::Win32::{Foundation::CloseHandle, System::JobObjects::*};
        let pid = child.id().ok_or_else(|| io::Error::other("child id unavailable"))?;
        // SAFETY: null security/name request a private job; `info` has the documented size and lives through the call.
        unsafe {
            let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
            if job.is_null() { return Err(io::Error::last_os_error()); }
            let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
            info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            let handle = match child.raw_handle() { Some(handle) => handle, None => { CloseHandle(job); return Err(io::Error::other("child handle unavailable")); } };
            if SetInformationJobObject(job, JobObjectExtendedLimitInformation, &info as *const _ as *const _, std::mem::size_of_val(&info) as u32) == 0 || AssignProcessToJobObject(job, handle as _) == 0 {
                let error = io::Error::last_os_error(); CloseHandle(job); return Err(error);
            }
            // The shell is created suspended. Resume its sole initial thread only after job assignment, so it cannot
            // start descendants in the interval before containment. Failure closes the job and kills the shell.
            if let Err(error) = resume_initial_thread(pid) {
                CloseHandle(job); return Err(error);
            }
            Ok(Self(job))
        }
    }
    fn terminate(&self) { unsafe { windows_sys::Win32::System::JobObjects::TerminateJobObject(self.0, 1); } }
}

#[cfg(windows)]
fn resume_initial_thread(pid: u32) -> io::Result<()> {
    use windows_sys::Win32::{Foundation::{CloseHandle, INVALID_HANDLE_VALUE}, System::{Diagnostics::ToolHelp::*, Threading::{OpenThread, ResumeThread, THREAD_SUSPEND_RESUME}}};
    // SAFETY: snapshot and thread handles are checked and closed. The process was created suspended, so it has only
    // its initial thread. Reject ambiguity rather than resuming a process that cannot be reliably contained.
    unsafe {
        let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0);
        if snapshot == INVALID_HANDLE_VALUE { return Err(io::Error::last_os_error()); }
        let mut entry: THREADENTRY32 = std::mem::zeroed();
        entry.dwSize = std::mem::size_of::<THREADENTRY32>() as u32;
        let mut ids = Vec::new();
        let mut found = Thread32First(snapshot, &mut entry);
        while found != 0 {
            if entry.th32OwnerProcessID == pid { ids.push(entry.th32ThreadID); }
            found = Thread32Next(snapshot, &mut entry);
        }
        CloseHandle(snapshot);
        if ids.len() != 1 { return Err(io::Error::other("commands.initialThreadUnavailable")); }
        let thread = OpenThread(THREAD_SUSPEND_RESUME, 0, ids[0]);
        if thread.is_null() { return Err(io::Error::last_os_error()); }
        let previous = ResumeThread(thread);
        let error = if previous == u32::MAX { Some(io::Error::last_os_error()) } else if previous != 1 { Some(io::Error::other("commands.initialThreadState")) } else { None };
        CloseHandle(thread);
        match error { Some(error) => Err(error), None => Ok(()) }
    }
}
#[cfg(windows)]
impl Drop for ProcessGroup { fn drop(&mut self) { unsafe { windows_sys::Win32::Foundation::CloseHandle(self.0); } } }

#[cfg(unix)]
struct ProcessGroup(i32);
#[cfg(unix)]
impl ProcessGroup {
    fn attach(child: &tokio::process::Child) -> io::Result<Self> { child.id().and_then(|id| i32::try_from(id).ok()).map(Self).ok_or_else(|| io::Error::other("child id unavailable")) }
    fn terminate(&self) { unsafe { libc::kill(-self.0, libc::SIGKILL); } }
}
#[cfg(unix)]
impl Drop for ProcessGroup { fn drop(&mut self) { self.terminate(); } }

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn command_environment_keeps_runtime_paths_but_drops_credentials_and_process_overrides() {
        for safe in ["Path", "SystemRoot", "HOME", "TEMP", "VOLTA_HOME", "CARGO_HOME", "CODEX_MCP_NODE_PATH"] { assert!(safe_environment_key(std::ffi::OsStr::new(safe))); }
        for secret in ["SHEANSUKE_WEB_TOKEN", "OPENAI_API_KEY", "NPM_TOKEN", "CUSTOM_PRIVATE_TOKEN", "AWS_SECRET_ACCESS_KEY", "NODE_OPTIONS", "GIT_CONFIG_COUNT"] {
            assert!(!safe_environment_key(std::ffi::OsStr::new(secret)), "{secret} must not reach project commands");
        }
        let mut process = Command::new("cmd.exe");
        process.env("Path", "toolchain").env("SHEANSUKE_WEB_TOKEN", "web-secret").env("NODE_OPTIONS", "injected.js");
        scrub_environment(&mut process, [
            ("Path".into(), "toolchain".into()),
            ("SHEANSUKE_WEB_TOKEN".into(), "web-secret".into()),
            ("NODE_OPTIONS".into(), "injected.js".into()),
        ]);
        let configured: Vec<_> = process.as_std().get_envs().map(|(key, value)| (key.to_string_lossy().to_ascii_uppercase(), value.map(|v| v.to_string_lossy().into_owned()))).collect();
        assert!(configured.contains(&("PATH".into(), Some("toolchain".into()))));
        assert!(configured.contains(&("SHEANSUKE_WEB_TOKEN".into(), None)));
        assert!(configured.contains(&("NODE_OPTIONS".into(), None)));
    }

    #[tokio::test]
    async fn captures_exit_output_and_bounds_noisy_streams() {
        let (_tx, rx) = watch::channel(false);
        #[cfg(windows)] let script = "echo hello & exit /b 7";
        #[cfg(unix)] let script = "printf hello; exit 7";
        let result = run(script, &std::env::temp_dir(), rx).await.unwrap();
        assert_eq!(result.exit_code, Some(7));
        assert!(result.stdout.contains("hello"));
        let (output, truncated) = collect(&vec![b'x'; MAX_OUTPUT + 99][..]).await.unwrap();
        assert_eq!(output.len(), MAX_OUTPUT);
        assert!(truncated);
    }
    #[cfg(windows)]
    #[tokio::test]
    async fn windows_shell_stays_suspended_until_assigned_to_the_job() {
        let dir = std::env::temp_dir().join(format!("sheansuke-suspended-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir(&dir).unwrap();
        let mut child = Command::new(shell().unwrap()).args(["/d", "/s", "/c", "echo started > marker.txt"])
            .current_dir(&dir).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null())
            .creation_flags(0x08000000 | windows_sys::Win32::System::Threading::CREATE_SUSPENDED).kill_on_drop(true).spawn().unwrap();
        tokio::time::sleep(Duration::from_millis(300)).await;
        assert!(!dir.join("marker.txt").exists(), "the shell ran before containment");
        let group = ProcessGroup::attach(&child).unwrap();
        assert!(tokio::time::timeout(Duration::from_secs(5), child.wait()).await.unwrap().unwrap().success());
        assert!(dir.join("marker.txt").exists());
        drop(group);
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[tokio::test]
    async fn cancellation_stops_a_running_process() {
        let (tx, rx) = watch::channel(false);
        #[cfg(windows)] let script = "ping -n 30 127.0.0.1 > nul";
        #[cfg(unix)] let script = "sleep 30";
        let task = tokio::spawn(async move { run(script, &std::env::temp_dir(), rx).await });
        tokio::time::sleep(Duration::from_millis(300)).await;
        tx.send(true).unwrap();
        let result = tokio::time::timeout(Duration::from_secs(5), task).await.unwrap().unwrap().unwrap();
        assert!(result.cancelled);
    }

    #[tokio::test]
    async fn tracked_execution_is_scoped_and_cancelled_with_its_session() {
        let tag = uuid::Uuid::new_v4().to_string();
        let department = format!("department-{tag}");
        let session = format!("session-{tag}");
        let (d, s) = (department.clone(), session.clone());
        #[cfg(windows)] let script = "ping -n 30 127.0.0.1 > nul";
        #[cfg(unix)] let script = "sleep 30";
        let task = tokio::spawn(async move { register(&d, "agent", "Agent", Some("flow"), &s, script, &std::env::temp_dir()).unwrap().execute(script, &std::env::temp_dir(), None).await });
        let entry = tokio::time::timeout(Duration::from_secs(5), async {
            loop {
                if let Some(entry) = list(&department).into_iter().next() { break entry; }
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        }).await.unwrap();
        assert_eq!(entry.status, "running");
        assert!(!cancel("other-department", &entry.id));
        cancel_session(&session);
        let result = tokio::time::timeout(Duration::from_secs(5), task).await.unwrap().unwrap().unwrap();
        assert!(result.cancelled);
        let completed = list(&department);
        assert_eq!(completed[0].status, "cancelled");
        assert!(completed[0].result.as_ref().unwrap().cancelled);
    }

    #[tokio::test]
    async fn cancellation_stops_a_descendant_before_it_writes() {
        let dir = std::env::temp_dir().join(format!("sheansuke-command-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir(&dir).unwrap();
        #[cfg(windows)]
        std::fs::write(dir.join("child.cmd"), "@echo ready > ready.txt\r\n@ping -n 4 127.0.0.1 >nul\r\n@echo child > marker.txt\r\n").unwrap();
        #[cfg(windows)]
        std::fs::write(dir.join("root.cmd"), "@start \"\" /b cmd /d /c child.cmd\r\n@ping -n 30 127.0.0.1 >nul\r\n").unwrap();
        #[cfg(windows)]
        let script = "call root.cmd";
        #[cfg(unix)]
        let script = "(echo ready > ready.txt; sleep 3; echo child > marker.txt) & sleep 30";
        let (tx, rx) = watch::channel(false);
        let cwd = dir.clone();
        let task = tokio::spawn(async move { run(script, &cwd, rx).await });
        tokio::time::timeout(Duration::from_secs(5), async {
            while !dir.join("ready.txt").exists() { tokio::time::sleep(Duration::from_millis(30)).await; }
        }).await.expect("command did not start its descendant");
        tx.send(true).unwrap();
        assert!(tokio::time::timeout(Duration::from_secs(5), task).await.unwrap().unwrap().unwrap().cancelled);
        tokio::time::sleep(Duration::from_secs(5)).await;
        assert!(!dir.join("marker.txt").exists(), "descendant survived cancellation");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[tokio::test]
    #[ignore = "Requires Node.js and pnpm installed; run explicitly in an isolated temporary project"]
    async fn pnpm_run_test_executes_in_an_isolated_project() {
        let dir = std::env::temp_dir().join(format!("sheansuke-pnpm-test-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir(&dir).unwrap();
        std::fs::write(dir.join("package.json"), r#"{"name":"isolated-command-test","version":"1.0.0","scripts":{"test":"node test.js"}}"#).unwrap();
        std::fs::write(dir.join("test.js"), "require('fs').writeFileSync('test-result.txt','passed'); console.log('isolated test passed');").unwrap();
        let (_tx, rx) = watch::channel(false);
        let result = run("pnpm --config.verify-deps-before-run=warn run test", &dir, rx).await.unwrap();
        assert_eq!(result.exit_code, Some(0), "stdout={}, stderr={}", result.stdout, result.stderr);
        assert_eq!(std::fs::read_to_string(dir.join("test-result.txt")).unwrap(), "passed");
        assert!(result.stdout.contains("isolated test passed"));
        std::fs::remove_dir_all(dir).unwrap();
    }
}
