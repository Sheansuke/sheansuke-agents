//! Desktop shell of the background run: tray icon, close handler and toasts while the window is hidden.
//! The rules and the readings are in modules/background/state.rs (tested there); this file only wires them to Tauri.
//!
//! Never started here: flows, approvals, anything automatic. Closing the window to the tray only keeps what the user
//! already started; "Quit completely" in the tray menu always works. Background mode is always on (no setting).
use crate::engine::background as rules;
use std::sync::atomic::{AtomicBool, Ordering};
use tauri::menu::{MenuBuilder, MenuItemBuilder};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager, WindowEvent};
use tauri_plugin_dialog::{DialogExt, MessageDialogButtons};
use tauri_plugin_notification::NotificationExt;

/// The tray exists, so a hidden window can be brought back.
static TRAY_OK: AtomicBool = AtomicBool::new(false);
const WATCH_EVERY: std::time::Duration = std::time::Duration::from_secs(4);

pub fn show_main(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.show();
        let _ = window.unminimize();
        let _ = window.set_focus();
    }
}

fn toast(app: &AppHandle, title: &str, body: &str) { let _ = app.notification().builder().title(title).body(body).show(); }
/// A toast with the distinct system sound of its kind (flow finished, failed, needs approval; replies are silent); the sound
/// switch is read each time. Only "requested": the plugin reports no later fact about whether the system showed it.
fn toast_with_sound(app: &AppHandle, title: &str, body: &str, kind: rules::NoticeKind) {
    let mut builder = app.notification().builder().title(title).body(body);
    if rules::notice_has_sound(kind) && rules::sound_enabled() { builder = builder.sound(rules::notice_sound(kind, std::env::consts::OS)); }
    let _ = builder.show();
}

/// Whether the page is out of sight (hidden to the tray, minimized, or the page itself says its document is hidden, as when
/// other windows cover it): only then the engine notifies, so the page's own notices and these never repeat and none is lost.
fn window_out_of_sight(app: &AppHandle) -> bool {
    rules::out_of_sight(app.get_webview_window("main").is_none_or(|w| !w.is_visible().unwrap_or(true) || w.is_minimized().unwrap_or(false)))
}
/// Each toast also follows the per-event switch of the page's settings (the window mirrors them).
fn allowed(kind: rules::NoticeKind) -> bool { rules::event_enabled(kind.event()) }

/// Window close: background mode is always on, so the window hides to the tray and a toast says the app keeps running
/// and how to quit for good. Without a tray (Linux, or it failed to start) the window closes as before.
pub fn on_window_event(window: &tauri::Window, event: &WindowEvent) {
    let WindowEvent::CloseRequested { api, .. } = event else { return };
    if window.label() != "main" { return; }
    if !rules::should_hide(TRAY_OK.load(Ordering::SeqCst)) { return; }
    api.prevent_close();
    let _ = window.hide();
    let (status, _) = rules::read();
    let (title, body) = rules::hidden_notice(&status, rules::language_is_es());
    toast(window.app_handle(), title, &body);
}

/// "Quit completely": asks first when it would stop a running flow or lose a waiting approval.
fn quit(app: &AppHandle) {
    let (status, _) = rules::read();
    if !rules::quit_needs_confirmation(&status) { app.exit(0); return; }
    let es = rules::language_is_es();
    let message = rules::quit_confirmation_text(&status, es);
    let handle = app.clone();
    app.dialog().message(message).title("Sheansuke Agents")
        .buttons(MessageDialogButtons::OkCancelCustom(if es { "Salir por completo".into() } else { "Quit completely".into() }, if es { "Cancelar".into() } else { "Cancel".into() }))
        .show(move |yes| { if yes { handle.exit(0); } });
}

/// Tray icon with Open, the status line and Quit completely, and the loop that looks at the engine. Linux builds no
/// tray: many desktops do not show one and the window could not be recovered, so it never hides there.
pub fn setup(app: &tauri::App) -> tauri::Result<()> {
    let handle = app.handle().clone();
    if !cfg!(target_os = "linux") {
        let es = rules::language_is_es();
        let open = MenuItemBuilder::with_id("open", if es { "Abrir" } else { "Open" }).build(app)?;
        let status = MenuItemBuilder::with_id("status", rules::status_line(&rules::Status::default(), es)).enabled(false).build(app)?;
        let quit_item = MenuItemBuilder::with_id("quit", if es { "Salir por completo" } else { "Quit completely" }).build(app)?;
        let menu = MenuBuilder::new(app).item(&open).item(&status).separator().item(&quit_item).build()?;
        let mut tray = TrayIconBuilder::with_id("main").tooltip("Sheansuke Agents").menu(&menu).show_menu_on_left_click(false)
            .on_menu_event(|app, event| match event.id().as_ref() { "open" => show_main(app), "quit" => quit(app), _ => {} })
            .on_tray_icon_event(|tray, event| { if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = event { show_main(tray.app_handle()); } });
        if let Some(icon) = app.default_window_icon() { tray = tray.icon(icon.clone()); }
        match tray.build(app) {
            Ok(_) => TRAY_OK.store(true, Ordering::SeqCst),
            Err(e) => eprintln!("background: no tray, the window will not hide: {e}"),
        }
        let _ = handle.notification().request_permission();
        if TRAY_OK.load(Ordering::SeqCst) {
            let status_item = status.clone();
            tauri::async_runtime::spawn(watch(handle, status_item));
        }
    }
    Ok(())
}

/// Every few seconds: refresh the status line and tooltip, and toast what needs the user while the window is out of sight.
async fn watch(app: AppHandle, status_item: tauri::menu::MenuItem<tauri::Wry>) {
    let mut watcher = rules::Watcher::default();
    let mut starts = rules::StartWatcher::default();
    // Shared with the blocking task each look, so the watcher keeps its state even if a task fails to join.
    let activity = std::sync::Arc::new(std::sync::Mutex::new(rules::ActivityWatcher::default()));
    let received = std::sync::Arc::new(std::sync::Mutex::new(rules::ReceivedWatcher::default()));
    let replies = std::sync::Arc::new(std::sync::Mutex::new(rules::ReplyWatcher::default()));
    let failures = std::sync::Arc::new(std::sync::Mutex::new(rules::FailureWatcher::default()));
    loop {
        tokio::time::sleep(WATCH_EVERY).await;
        let Ok((status, snapshot)) = tauri::async_runtime::spawn_blocking(rules::read).await else { continue };
        let es = rules::language_is_es();
        let line = rules::status_line(&status, es);
        let _ = status_item.set_text(&line);
        if let Some(tray) = app.tray_by_id("main") { let _ = tray.set_tooltip(Some(format!("Sheansuke Agents · {line}"))); }
        // Every notice here (approval, Inbox request, flow end, start) follows the page's desktop-notifications switch.
        let notify = rules::notify_enabled();
        let hidden = window_out_of_sight(&app);
        let mut notices = watcher.observe(snapshot, hidden, notify);
        // Inbox requests: read from the log of accepted calls, not from the count of waiting items.
        let received = received.clone();
        let inbox = tauri::async_runtime::spawn_blocking(move || {
            let mut guard = received.lock().unwrap_or_else(|e| e.into_inner());
            rules::read_activity_db().and_then(|db| guard.observe(&db, hidden, notify))
        }).await;
        if let Ok(Some(notice)) = inbox { notices.push(notice); }
        // Answers of agents and of the coordinator (saved messages). The answer that came with a plan is told by the plan notice.
        let (replies_state, plan_chats) = (replies.clone(), watcher.recent_plan_chats());
        let answered = tauri::async_runtime::spawn_blocking(move || {
            let mut guard = replies_state.lock().unwrap_or_else(|e| e.into_inner());
            rules::read_activity_db().map(|db| guard.observe(&db, hidden, notify, &plan_chats)).unwrap_or_default()
        }).await;
        if let Ok(list) = answered { notices.extend(list); }
        // A direct agent or the coordinator failed (from the engine's output log; a user's Stop is not announced).
        let failures = failures.clone();
        let failed = tauri::async_runtime::spawn_blocking(move || failures.lock().unwrap_or_else(|e| e.into_inner()).observe(hidden, notify)).await;
        if let Ok(Some(notice)) = failed { notices.push(notice); }
        for notice in notices.into_iter().filter(|n| allowed(n.kind)) {
            let (title, body) = rules::notice_text(notice, es);
            toast_with_sound(&app, title, &body, notice.kind);
        }
        // One notice per request that began on its own (inbound MCP auto-accept + department auto-run), only with notifications on.
        let started = tauri::async_runtime::spawn_blocking(rules::read_auto_starts).await.unwrap_or_default();
        let inbound_on = rules::event_enabled("inbound");
        for department in starts.observe(&started, window_out_of_sight(&app), notify && inbound_on) {
            let (title, body) = rules::start_text(&department, es);
            toast(&app, title, &body);
        }
        // Another tool changed things through the inbound MCP (created agents, auto-accepted tasks or changes): one toast per token.
        let shared = activity.clone();
        let seen = tauri::async_runtime::spawn_blocking(move || {
            let mut guard = shared.lock().unwrap_or_else(|e| e.into_inner());
            rules::read_activity_db().map(|db| guard.observe(&db, hidden, notify && inbound_on)).unwrap_or_default()
        }).await;
        if let Ok(calls) = seen {
            for call in calls { let (title, body) = rules::activity_text(&call, es); toast(&app, &title, &body); }
        }
    }
}
