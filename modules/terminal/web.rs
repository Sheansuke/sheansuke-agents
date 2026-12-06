//! Local web entry points of the bottom panel: the user's terminals (REST + one WebSocket per open view) and the agents'
//! Output log. Every request already passed the loopback filter (host 127.0.0.1:4380, same origin); changes also need
//! the UI header, and the WebSocket needs the per-start token that only the UI header can obtain.

use super::{Api, failure, terminal, agent_output, chat_storage, ui_write};
use axum::{
    Json,
    extract::{Path as UrlPath, Query, ws::{Message, WebSocket, WebSocketUpgrade}},
    http::{HeaderMap, StatusCode},
    response::Response,
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::sync::OnceLock;

/// Random per engine start; the page asks for it with the UI header and passes it when it opens a terminal socket.
fn token() -> &'static str {
    static TOKEN: OnceLock<String> = OnceLock::new();
    TOKEN.get_or_init(|| format!("{}{}", uuid::Uuid::new_v4().simple(), uuid::Uuid::new_v4().simple()))
}
fn same(a: &str, b: &str) -> bool { a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0 }
fn bad(code: String) -> (StatusCode, String) {
    let status = match code.as_str() { "terminal.notFound" => StatusCode::NOT_FOUND, "terminal.tooMany" | "terminal.ended" => StatusCode::CONFLICT, c if c.ends_with("Failed") => StatusCode::INTERNAL_SERVER_ERROR, _ => StatusCode::BAD_REQUEST };
    failure(status, code)
}

pub(super) async fn shells_api() -> Json<Vec<terminal::Shell>> { Json(tokio::task::spawn_blocking(terminal::shells).await.unwrap_or_default()) }
pub(super) async fn list_api() -> Json<Vec<terminal::TerminalInfo>> { Json(terminal::list()) }
/// Plain text of every terminal (download .log / copy). POST with the UI header: the text may hold secrets.
pub(super) async fn texts_api(headers: HeaderMap) -> Api<Json<Vec<terminal::TerminalText>>> { ui_write(&headers)?; Ok(Json(terminal::texts())) }
pub(super) async fn token_api(headers: HeaderMap) -> Api<Json<Value>> { ui_write(&headers)?; Ok(Json(json!({"token": token()}))) }

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct CreateBody { shell_id: String, department_id: Option<String>, cols: Option<u16>, rows: Option<u16> }
pub(super) async fn create_api(headers: HeaderMap, Json(body): Json<CreateBody>) -> Api<Json<terminal::TerminalInfo>> {
    ui_write(&headers)?;
    tokio::task::spawn_blocking(move || create(body)).await.map_err(|_| failure(StatusCode::INTERNAL_SERVER_ERROR, "terminal.openFailed"))?.map(Json).map_err(bad)
}
/// Shared with the desktop entry point: the terminal starts in the department's folder.
pub(super) fn create(body: CreateBody) -> Result<terminal::TerminalInfo, String> {
    let folder = body.department_id.as_deref().filter(|d| !d.is_empty()).and_then(|d| chat_storage::department_folder(d).ok());
    terminal::create(&body.shell_id, &terminal::start_folder(folder), body.cols.unwrap_or(100), body.rows.unwrap_or(24))
}
/// The desktop entry point passes the request as JSON.
#[allow(dead_code)]
pub(super) fn create_value(body: Value) -> Result<terminal::TerminalInfo, String> {
    create(serde_json::from_value(body).map_err(|_| "terminal.invalidRequest".to_owned())?)
}

#[derive(Deserialize)]
pub(super) struct RenameBody { name: String }
pub(super) async fn rename_api(UrlPath(id): UrlPath<String>, headers: HeaderMap, Json(body): Json<RenameBody>) -> Api<Json<terminal::TerminalInfo>> {
    ui_write(&headers)?;
    terminal::rename(&id, &body.name).map(Json).map_err(bad)
}
pub(super) async fn close_api(UrlPath(id): UrlPath<String>, headers: HeaderMap) -> Api<StatusCode> {
    ui_write(&headers)?;
    terminal::close(&id).map_err(bad)?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
pub(super) struct SocketQuery { token: String, cols: Option<u16>, rows: Option<u16> }
pub(super) async fn socket_api(UrlPath(id): UrlPath<String>, Query(query): Query<SocketQuery>, upgrade: WebSocketUpgrade) -> Api<Response> {
    if !same(&query.token, token()) { return Err(failure(StatusCode::FORBIDDEN, "terminal.forbidden")); }
    // The view's size first, so the screen it receives is drawn for it.
    if let (Some(cols), Some(rows)) = (query.cols, query.rows) { let _ = terminal::resize(&id, cols, rows); }
    let (history, ended, live) = terminal::attach(&id).map_err(bad)?;
    Ok(upgrade.max_message_size(terminal::MAX_INPUT_BYTES * 2).on_upgrade(move |socket| serve(socket, id, history, ended, live)))
}

/// Messages: server → page {"t":"o","d":text} output, {"t":"x","code":n|null} the shell ended; page → server
/// {"t":"i","d":text} typed input, {"t":"r","cols":n,"rows":n} resize.
async fn serve(mut socket: WebSocket, id: String, history: String, ended: Option<Option<u32>>, mut live: tokio::sync::broadcast::Receiver<terminal::Output>) {
    use tokio::sync::broadcast::error::RecvError;
    let send = |v: Value| Message::Text(v.to_string().into());
    if !history.is_empty() && socket.send(send(json!({"t": "o", "d": history}))).await.is_err() { return; }
    if let Some(code) = ended { let _ = socket.send(send(json!({"t": "x", "code": code}))).await; }
    loop {
        tokio::select! {
            out = live.recv() => match out {
                Ok(terminal::Output::Data(d)) => if socket.send(send(json!({"t": "o", "d": d}))).await.is_err() { return },
                Ok(terminal::Output::Exit(code)) => if socket.send(send(json!({"t": "x", "code": code}))).await.is_err() { return },
                // Too far behind: the page redraws from the history on its next attach; tell it to reconnect.
                Err(RecvError::Lagged(_)) => { let _ = socket.send(send(json!({"t": "lag"}))).await; return }
                Err(RecvError::Closed) => return,
            },
            incoming = socket.recv() => match incoming {
                Some(Ok(Message::Text(text))) => handle(&id, &text),
                Some(Ok(Message::Close(_))) | None | Some(Err(_)) => return,
                Some(Ok(_)) => {}
            },
        }
    }
}
fn handle(id: &str, text: &str) {
    let Ok(message) = serde_json::from_str::<Value>(text) else { return };
    match message.get("t").and_then(Value::as_str) {
        Some("i") => if let Some(d) = message.get("d").and_then(Value::as_str) { let _ = terminal::input(id, d); },
        Some("r") => {
            let size = |k: &str| message.get(k).and_then(Value::as_u64).map(|v| v.min(u16::MAX as u64) as u16);
            if let (Some(cols), Some(rows)) = (size("cols"), size("rows")) { let _ = terminal::resize(id, cols, rows); }
        }
        _ => {}
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct OutputQuery { after: Option<u64>, department_id: Option<String> }
pub(super) async fn output_api(Query(q): Query<OutputQuery>) -> Json<agent_output::Page> {
    Json(agent_output::since(q.after.unwrap_or(0), q.department_id.as_deref().filter(|d| !d.is_empty())))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_socket_token_is_long_and_compared_exactly() {
        assert_eq!(token().len(), 64);
        assert!(same(token(), &token().to_owned()));
        assert!(!same(token(), ""));
        assert!(!same(token(), &format!("{}x", &token()[1..])));
    }
}
