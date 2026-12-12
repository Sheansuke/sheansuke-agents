//! Desktop shell of the background run: tray icon, close handler and toasts while the window is hidden.
//! The rules and the readings are in modules/background/state.rs (tested there); this file only wires them to Tauri.
//!
//! Never started here: flows, approvals, anything automatic. Closing the window to the tray only keeps what the user
//! already started; "Quit completely" in the tray menu always works.
use crate::engine::background as rules;
use std::sync::atomic::{AtomicBool, Ordering};
use tauri::menu::{MenuBuilder, MenuItemBuilder};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager, WindowEvent};
use tauri_plugin_dialog::{DialogExt, MessageDialogButtons};
use tauri_plugin_notification::NotificationExt;

/// The tray exists, so a hidden window can be brought back.
static TRAY_OK: AtomicBool = AtomicBool::new(false);
/// The "still running in the background" toast is shown once per launch.
static HIDDEN_TOLD: AtomicBool = AtomicBool::new(false);
const WATCH_EVERY: std::time::Duration = std::time::Duration::from_secs(4);

pub fn show_main(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.show();
        let _ = window.unminimize();
        let _ = window.set_focus();
    }
}

fn toast(app: &AppHandle, title: &str, body: &str) { let _ = app.notification().builder().title(title).body(body).show(); }

/// Whether the page is out of sight (hidden to the tray or minimized): only then the engine notifies, so the page's own
/// notices and these never repeat.
fn window_out_of_sight(app: &AppHandle) -> bool {
    app.get_webview_window("main").is_none_or(|w| !w.is_visible().unwrap_or(true) || w.is_minimized().unwrap_or(false))
}

/// Window close: hides to the tray when the setting and the state say so, otherwise the app exits as before.
pub fn on_window_event(window: &tauri::Window, event: &WindowEvent) {
    let WindowEvent::CloseRequested { api, .. } = event else { return };
    if window.label() != "main" { return; }
    let (status, _) = rules::read();
    if !rules::should_hide(rules::close_setting(), &status, TRAY_OK.load(Ordering::SeqCst)) { return; }
    api.prevent_close();
    let _ = window.hide();
    if !HIDDEN_TOLD.swap(true, Ordering::SeqCst) {
        let es = rules::language_is_es();
        toast(window.app_handle(),
            if es { "Sigue trabajando en segundo plano" } else { "Still working in the background" },
            if es { "Ábrela desde el icono de la bandeja. «Salir por completo» la detiene." } else { "Open it from the tray icon. “Quit completely” stops it." });
    }
}

/// "Quit completely": asks first when it would stop a running flow or lose a waiting approval.
fn quit(app: &AppHandle) {
    let (status, _) = rules::read();
    if !rules::quit_needs_confirmation(&status) { app.exit(0); return; }
    let es = rules::language_is_es();
    let message = if es {
        format!("Hay trabajo en curso ({}). Si sales, se detiene: los flujos quedan interrumpidos y las aprobaciones pendientes se pierden.", rules::status_line(&status, true))
    } else {
        format!("Work is in progress ({}). Quitting stops it: flows are left interrupted and waiting approvals are lost.", rules::status_line(&status, false))
    };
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
    loop {
        tokio::time::sleep(WATCH_EVERY).await;
        let Ok((status, snapshot)) = tauri::async_runtime::spawn_blocking(rules::read).await else { continue };
        let es = rules::language_is_es();
        let line = rules::status_line(&status, es);
        let _ = status_item.set_text(&line);
        if let Some(tray) = app.tray_by_id("main") { let _ = tray.set_tooltip(Some(format!("Sheansuke Agents · {line}"))); }
        // Every notice here (approval, Inbox request, flow end, start) follows the page's desktop-notifications switch.
        let notify = rules::notify_enabled();
        for notice in watcher.observe(snapshot, window_out_of_sight(&app), notify) {
            let (title, body) = rules::notice_text(notice, es);
            toast(&app, title, &body);
        }
        // One notice per request that began on its own (inbound MCP auto-accept + department auto-run), only with notifications on.
        let started = tauri::async_runtime::spawn_blocking(rules::read_auto_starts).await.unwrap_or_default();
        for department in starts.observe(&started, window_out_of_sight(&app), notify) {
            let (title, body) = rules::start_text(&department, es);
            toast(&app, title, &body);
        }
    }
}
