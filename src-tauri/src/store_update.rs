//! Updates of the Microsoft Store package: the Store itself says whether one is available, downloads it and installs it.
//! It shows its own confirmation dialogs, so every request needs the main window as owner and the UI thread
//! (learn.microsoft.com/windows/uwp/packaging/self-install-package-updates).
use crate::{store_rules as rules, updater::{ensure_idle, UpdateInfo}};
use tauri::Manager;
use windows::ApplicationModel::{Package, PackageVersion};
use windows::Services::Store::{StoreContext, StorePackageUpdate, StorePackageUpdateResult};
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Recovery::{RegisterApplicationRestart, UnregisterApplicationRestart, RESTART_NO_CRASH, RESTART_NO_HANG, RESTART_NO_REBOOT};
use windows::Win32::UI::Shell::IInitializeWithWindow;
use windows::core::{Interface, PCWSTR};
use windows_collections::IIterable;

/// A plain list, because the Store's own collection cannot move between threads.
type Updates = Vec<StorePackageUpdate>;

fn collection(updates: Updates) -> IIterable<StorePackageUpdate> { updates.into_iter().map(Some).collect::<Vec<_>>().into() }

fn failed(step: &str, error: impl std::fmt::Display) -> String {
    eprintln!("store update: {step}: {error}");
    rules::STORE_FAILED.into()
}

fn context(app: &tauri::AppHandle) -> Result<StoreContext, String> {
    let window = app.get_webview_window("main").ok_or_else(|| failed("window", "no main window"))?;
    let owner = HWND(window.hwnd().map_err(|e| failed("window", e))?.0);
    let context = StoreContext::GetDefault().map_err(|e| failed("context", e))?;
    let host: IInitializeWithWindow = context.cast().map_err(|e| failed("context", e))?;
    // SAFETY: the handle belongs to the main window, which lives as long as the app (closing it only hides it).
    unsafe { host.Initialize(owner) }.map_err(|e| failed("context", e))?;
    Ok(context)
}

/// Starts a Store operation on the UI thread; the caller awaits it elsewhere, so the window keeps responding.
async fn start<T: Send + 'static>(app: &tauri::AppHandle, step: &'static str,
    operation: impl FnOnce(StoreContext) -> windows::core::Result<T> + Send + 'static) -> Result<T, String> {
    let (send, receive) = tokio::sync::oneshot::channel();
    let handle = app.clone();
    app.run_on_main_thread(move || {
        let _ = send.send(context(&handle).and_then(|c| operation(c).map_err(|e| failed(step, e))));
    }).map_err(|e| failed(step, e))?;
    receive.await.map_err(|e| failed(step, e))?
}

fn parts(v: PackageVersion) -> [u16; 4] { [v.Major, v.Minor, v.Build, v.Revision] }

/// The pending updates and, when the Store tells it, the version they bring.
async fn pending(app: &tauri::AppHandle) -> Result<Option<(Updates, Option<String>)>, String> {
    let updates: Updates = start(app, "check", |c| c.GetAppAndOptionalStorePackageUpdatesAsync()).await?
        .await.map_err(|e| failed("check", e))?.into_iter().collect();
    if updates.is_empty() { return Ok(None); }
    let version = named_version(&updates).unwrap_or_default();
    Ok(Some((updates, version)))
}

fn named_version(updates: &[StorePackageUpdate]) -> windows::core::Result<Option<String>> {
    let installed = Package::Current()?.Id()?;
    for update in updates {
        let id = update.Package()?.Id()?;
        if id.FamilyName()? == installed.FamilyName()? {
            return Ok(rules::announced_version(parts(installed.Version()?), parts(id.Version()?)));
        }
    }
    Ok(None)
}

fn finished(step: &str, result: windows::core::Result<StorePackageUpdateResult>) -> Result<(), String> {
    let state = result.and_then(|r| r.OverallState()).map_err(|e| failed(step, e))?;
    rules::outcome(state.0).map_err(|e| if e == rules::CANCELED { e.into() } else { failed(step, format!("state {}", state.0)) })
}

pub async fn check(app: &tauri::AppHandle) -> Result<UpdateInfo, String> {
    let found = pending(app).await?;
    Ok(UpdateInfo { configured: true, available: found.is_some(), version: found.and_then(|(_, v)| v), notes: None, store: true })
}

/// Downloads first and installs after, so the work that began during the download is still protected.
pub async fn install(app: &tauri::AppHandle, version: Option<String>) -> Result<(), String> {
    ensure_idle()?;
    let (updates, current) = pending(app).await?.ok_or("Update no longer available")?;
    if current != version { return Err("Update changed; check again".into()); }
    let list = updates.clone();
    finished("download", start(app, "download", move |c| c.RequestDownloadStorePackageUpdatesAsync(&collection(list))).await?.await)?;
    ensure_idle()?;
    // Windows closes the app to replace it; this asks it to open the app again. It is optional, so a failure is only logged.
    // SAFETY: a null command line is allowed and means no arguments.
    if let Err(e) = unsafe { RegisterApplicationRestart(PCWSTR::null(), RESTART_NO_CRASH | RESTART_NO_HANG | RESTART_NO_REBOOT) } {
        eprintln!("store update: restart: {e}");
    }
    let installed = match start(app, "install", move |c| c.RequestDownloadAndInstallStorePackageUpdatesAsync(&collection(updates))).await {
        Ok(operation) => finished("install", operation.await),
        Err(e) => Err(e),
    };
    // Kept after a success, because Windows may close the app a moment later.
    // SAFETY: no arguments; it only forgets the registration above.
    if installed.is_err() { let _ = unsafe { UnregisterApplicationRestart() }; }
    installed
}
