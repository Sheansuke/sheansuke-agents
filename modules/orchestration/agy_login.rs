//! Antigravity sign-in from Settings › Providers: the same "paste a code" flow as `agy acp --login` in a terminal (the
//! `terminal-login` method agy advertises over ACP). The app runs that command, shows the link it prints, takes the code
//! the user copies from the Antigravity page and writes it to the process. The code goes straight to agy's input: it is
//! never kept, logged or sent anywhere else, and the app has no other copy of the credentials agy saves itself.
use std::{process::Stdio, sync::{LazyLock, Mutex}, time::Duration};
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

/// How long a sign-in may stay open before it is abandoned.
const LOGIN_TIMEOUT: Duration = Duration::from_secs(10 * 60);
/// The longest code accepted.
const MAX_CODE: usize = 2048;

#[derive(Default)]
struct Login { running: bool, url: Option<String>, error: Option<String>, cancelled: bool, generation: u64 }
static LOGIN: LazyLock<Mutex<Login>> = LazyLock::new(Mutex::default);
static INPUT: LazyLock<tokio::sync::Mutex<Option<tokio::process::ChildStdin>>> = LazyLock::new(Default::default);
static STOP: LazyLock<Mutex<Option<tokio::sync::oneshot::Sender<()>>>> = LazyLock::new(Default::default);
fn login() -> std::sync::MutexGuard<'static, Login> { LOGIN.lock().unwrap_or_else(|e| e.into_inner()) }

/// "status", "start", "code" (with `{"code": "..."}`) and "cancel". Every answer is the current state.
pub(super) async fn action(action: &str, body: &Value) -> Result<Value, String> {
    match action {
        "status" => {}
        "start" => start().await?,
        "code" => send_code(body["code"].as_str().unwrap_or_default()).await?,
        "cancel" => cancel().await,
        _ => return Err("Acción desconocida.".into()),
    }
    Ok(state())
}

fn state() -> Value {
    let s = login();
    json!({"running": s.running, "url": s.url, "error": s.error})
}

async fn start() -> Result<(), String> {
    let generation = {
        let mut s = login();
        if s.running { return Ok(()); }
        s.generation += 1;
        *s = Login { running: true, generation: s.generation, ..Login::default() };
        s.generation
    };
    let mut c = super::exec_path::command("agy");
    #[cfg(windows)]
    c.creation_flags(0x08000000); // CREATE_NO_WINDOW
    c.args(["acp", "--login"]).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).kill_on_drop(true);
    super::sanitize_child(&mut c);
    let mut child = match c.spawn() {
        Ok(child) => child,
        Err(e) => { login().running = false; return Err(super::exec_path::spawn_error("agy", &e)); }
    };
    *INPUT.lock().await = child.stdin.take();
    let (out, err) = (child.stdout.take(), child.stderr.take());
    // The sign-in link is the first https address agy prints (on either stream).
    for stream in [out.map(|s| Box::new(s) as Box<dyn tokio::io::AsyncRead + Unpin + Send>), err.map(|s| Box::new(s) as Box<dyn tokio::io::AsyncRead + Unpin + Send>)].into_iter().flatten() {
        tokio::spawn(async move {
            let mut lines = BufReader::new(stream).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                if let Some(url) = link_in(&line) {
                    let mut s = login();
                    if s.generation == generation && s.url.is_none() { s.url = Some(url); }
                }
            }
        });
    }
    let (stop, stopped) = tokio::sync::oneshot::channel();
    *STOP.lock().unwrap_or_else(|e| e.into_inner()) = Some(stop);
    tokio::spawn(async move {
        let outcome = tokio::select! {
            result = tokio::time::timeout(LOGIN_TIMEOUT, child.wait()) => Some(result),
            _ = stopped => None,
        };
        let _ = child.start_kill();
        *INPUT.lock().await = None;
        let mut s = login();
        if s.generation != generation { return; }
        s.running = false;
        s.error = match outcome {
            None => None,
            Some(_) if s.cancelled => None,
            Some(Ok(Ok(status))) if status.success() => None,
            Some(Ok(Ok(_))) => Some("agy no pudo completar el inicio de sesión. Revisa el código y vuelve a intentarlo, o ejecuta `agy` en una terminal.".into()),
            Some(Ok(Err(e))) => Some(e.to_string()),
            Some(Err(_)) => Some("El inicio de sesión tardó demasiado y se canceló.".into()),
        };
    });
    Ok(())
}

async fn send_code(code: &str) -> Result<(), String> {
    let code = code.trim();
    if code.is_empty() || code.len() > MAX_CODE || code.chars().any(char::is_control) { return Err("Código no válido: pega el código que muestra la página de Antigravity.".into()); }
    if !login().running { return Err("No hay un inicio de sesión en curso: pulsa «Abrir navegador» primero.".into()); }
    let mut input = INPUT.lock().await;
    let stdin = input.as_mut().ok_or("agy no está esperando un código.")?;
    stdin.write_all(format!("{code}\n").as_bytes()).await.map_err(|_| "agy ya no acepta el código.".to_owned())?;
    stdin.flush().await.map_err(|_| "agy ya no acepta el código.".to_owned())
}

async fn cancel() {
    login().cancelled = true;
    if let Some(stop) = STOP.lock().unwrap_or_else(|e| e.into_inner()).take() { let _ = stop.send(()); }
    *INPUT.lock().await = None;
    let mut s = login();
    s.running = false;
    s.url = None;
}

/// The https address in a line of agy's output, without trailing punctuation.
fn link_in(line: &str) -> Option<String> {
    let at = line.find("https://")?;
    let url = line[at..].split_whitespace().next()?.trim_end_matches(['.', ',', ')', '>', '"', '\'']);
    (url.len() > "https://".len() && url.len() <= 4096 && !url.chars().any(char::is_control)).then(|| url.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_link_is_the_first_https_address_without_trailing_punctuation() {
        assert_eq!(link_in("Open this URL: https://accounts.google.com/o/oauth2/auth?x=1&y=2."), Some("https://accounts.google.com/o/oauth2/auth?x=1&y=2".into()));
        assert_eq!(link_in("Paste the code:"), None);
        assert_eq!(link_in("see https://"), None);
    }

    #[tokio::test]
    async fn codes_are_checked_before_they_reach_agy() {
        assert!(send_code("").await.is_err() && send_code("a\nb").await.is_err() && send_code(&"x".repeat(MAX_CODE + 1)).await.is_err());
        assert_eq!(send_code("abc").await.unwrap_err(), "No hay un inicio de sesión en curso: pulsa «Abrir navegador» primero.");
        assert!(action("nope", &Value::Null).await.is_err());
    }
}
