//! Self-update: a few seconds after launch and every 6 hours.
//!
//! An update is downloaded (and on macOS installed in place) in the background, then a native
//! dialog offers «Qayta ishga tushirish» / «Keyinroq». Postponed: macOS simply starts the new
//! bundle next time; Windows keeps the verified installer and runs it on the next launch.
//! Failures are logged, never shown, unless the user asked from the menu.

use std::sync::Mutex;
use std::time::{Duration, SystemTime};

use tauri::{AppHandle, Manager};
use tauri_plugin_dialog::{DialogExt, MessageDialogButtons, MessageDialogKind};
use tauri_plugin_updater::{Update, UpdaterExt};
use tauri_plugin_window_state::AppHandleExt;

use crate::main_window;

const FIRST_CHECK_DELAY: Duration = Duration::from_secs(8);
const CHECK_EVERY: Duration = Duration::from_secs(6 * 60 * 60);
const TICK: Duration = Duration::from_secs(15 * 60);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Origin {
    Background,
    Menu,
    Site,
}

struct Ready {
    version: String,
    #[cfg_attr(not(windows), allow(dead_code))]
    update: Update,
    #[cfg_attr(not(windows), allow(dead_code))]
    bytes: Vec<u8>,
}

#[derive(Default)]
struct Inner {
    checking: bool,
    downloading: Option<String>,
    ready: Option<Ready>,
    last_success: Option<SystemTime>,
    dialog_open: bool,
    dialog_pending: bool,
}

#[derive(Default)]
pub struct Updates(Mutex<Inner>);

fn enabled() -> bool {
    // A debug binary is not an installed bundle: never let the updater replace anything.
    !cfg!(debug_assertions) || std::env::var("FAZO_UPDATER_DEBUG").is_ok()
}

pub fn start_background_checks(app: AppHandle) {
    if !enabled() {
        log::info!("updater: background checks disabled in debug builds");
        return;
    }
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(FIRST_CHECK_DELAY).await;
        loop {
            let due = {
                let state = app.state::<Updates>();
                let inner = state.0.lock().unwrap();
                inner.ready.is_none()
                    && inner
                        .last_success
                        .is_none_or(|at| at.elapsed().map_or(true, |e| e >= CHECK_EVERY))
            };
            if due {
                check(&app, Origin::Background).await;
            }
            tokio::time::sleep(TICK).await;
        }
    });
}

/// Checks now. Returns the new version if one is available (being downloaded or ready).
pub async fn check(app: &AppHandle, origin: Origin) -> Option<String> {
    if !enabled() && origin == Origin::Background {
        return None;
    }
    {
        let state = app.state::<Updates>();
        let mut inner = state.0.lock().unwrap();
        if let Some(ready) = &inner.ready {
            let version = ready.version.clone();
            drop(inner);
            if origin != Origin::Background {
                show_ready_dialog(app);
            }
            return Some(version);
        }
        if let Some(version) = &inner.downloading {
            return Some(version.clone());
        }
        if inner.checking {
            return None;
        }
        inner.checking = true;
    }

    log::info!("updater: checking ({origin:?})");
    let result = match app.updater() {
        Ok(updater) => updater.check().await,
        Err(err) => Err(err),
    };

    let state = app.state::<Updates>();
    let mut inner = state.0.lock().unwrap();
    inner.checking = false;
    match result {
        Ok(Some(update)) => {
            inner.last_success = Some(SystemTime::now());
            let version = update.version.clone();
            log::info!("updater: {} available (current {})", version, update.current_version);
            inner.downloading = Some(version.clone());
            drop(inner);
            let app = app.clone();
            tauri::async_runtime::spawn(async move { download(app, update, origin).await });
            Some(version)
        }
        Ok(None) => {
            inner.last_success = Some(SystemTime::now());
            drop(inner);
            log::info!("updater: up to date");
            if origin == Origin::Menu {
                let version = app.package_info().version.to_string();
                info_dialog(
                    app,
                    "Fazo yangi",
                    &format!("Sizda eng so‘nggi versiya o‘rnatilgan ({version})."),
                );
            }
            None
        }
        Err(err) => {
            drop(inner);
            log::warn!("updater: check failed: {err}");
            if origin == Origin::Menu {
                info_dialog(
                    app,
                    "Yangilanishni tekshirib bo‘lmadi",
                    "Internet aloqasini tekshirib, keyinroq qayta urinib ko‘ring.",
                );
            }
            None
        }
    }
}

async fn download(app: AppHandle, update: Update, origin: Origin) {
    let version = update.version.clone();
    let started = std::time::Instant::now();
    let mut received = 0usize;
    let result = update
        .download(|chunk, _total| received += chunk, || {})
        .await
        .and_then(|bytes| {
            log::info!(
                "updater: downloaded {version} ({} bytes in {:?})",
                bytes.len(),
                started.elapsed()
            );
            prepare(&app, &update, &bytes)?;
            Ok(bytes)
        });

    let state = app.state::<Updates>();
    let mut inner = state.0.lock().unwrap();
    inner.downloading = None;
    match result {
        Ok(bytes) => {
            log::info!("updater: {version} ready");
            inner.ready = Some(Ready { version, update, bytes });
            drop(inner);
            show_ready_dialog(&app);
        }
        Err(err) => {
            drop(inner);
            log::warn!("updater: {version} failed after {received} bytes: {err}");
            if origin == Origin::Menu {
                info_dialog(
                    &app,
                    "Yangilanib bo‘lmadi",
                    "Yangi versiyani yuklab olib bo‘lmadi. Keyinroq qayta urinib ko‘ring.",
                );
            }
        }
    }
}

/// macOS: install into the bundle now (the running app keeps working, the next start is new).
/// Windows: keep the verified installer for «Qayta ishga tushirish» or the next launch.
fn prepare(app: &AppHandle, update: &Update, bytes: &[u8]) -> tauri_plugin_updater::Result<()> {
    #[cfg(windows)]
    {
        pending::save(app, update, bytes);
        Ok(())
    }
    #[cfg(not(windows))]
    {
        let _ = app;
        update.install(bytes)?;
        log::info!("updater: installed {} into the app bundle", update.version);
        Ok(())
    }
}

pub fn on_main_focused(app: &AppHandle) {
    let pending = {
        let state = app.state::<Updates>();
        let mut inner = state.0.lock().unwrap();
        std::mem::take(&mut inner.dialog_pending)
    };
    if pending {
        show_ready_dialog(app);
    }
}

fn show_ready_dialog(app: &AppHandle) {
    let Some(window) = main_window(app) else { return };
    let visible = window.is_visible().unwrap_or(false) && !window.is_minimized().unwrap_or(false);
    let version = {
        let state = app.state::<Updates>();
        let mut inner = state.0.lock().unwrap();
        let Some(ready) = &inner.ready else { return };
        let version = ready.version.clone();
        if !visible {
            // Shown when the window comes back.
            inner.dialog_pending = true;
            return;
        }
        if inner.dialog_open {
            return;
        }
        inner.dialog_open = true;
        version
    };

    let handle = app.clone();
    app.dialog()
        .message(format!(
            "Fazo {version} o‘rnatishga tayyor. U ilova qayta ishga tushganda ishlay boshlaydi."
        ))
        .title("Yangi versiya tayyor")
        .kind(MessageDialogKind::Info)
        .buttons(MessageDialogButtons::OkCancelCustom(
            "Qayta ishga tushirish".into(),
            "Keyinroq".into(),
        ))
        .parent(&window)
        .show(move |restart| {
            handle.state::<Updates>().0.lock().unwrap().dialog_open = false;
            if restart {
                log::info!("updater: restarting into the new version");
                restart_now(&handle);
            } else {
                log::info!("updater: postponed until the next launch");
            }
        });
}

fn restart_now(app: &AppHandle) {
    let _ = app.save_window_state(crate::window_state_flags());
    #[cfg(windows)]
    {
        let ready = app.state::<Updates>().0.lock().unwrap().ready.take();
        if let Some(ready) = ready {
            // Runs the installer (passive, per-user) and exits; the installer restarts Fazo.
            if let Err(err) = ready.update.install(&ready.bytes) {
                log::warn!("updater: install failed: {err}");
            }
        }
    }
    #[cfg(not(windows))]
    app.restart();
}

fn info_dialog(app: &AppHandle, title: &str, text: &str) {
    let mut dialog = app
        .dialog()
        .message(text)
        .title(title)
        .kind(MessageDialogKind::Info)
        .buttons(MessageDialogButtons::OkCustom("Yaxshi".into()));
    if let Some(window) = main_window(app).filter(|w| w.is_visible().unwrap_or(false)) {
        dialog = dialog.parent(&window);
    }
    dialog.show(|_| {});
}

/// Windows: install an update the user postponed, before the window opens.
pub fn apply_pending_on_launch(app: &AppHandle) {
    #[cfg(windows)]
    {
        let Some((raw, bytes)) = pending::load(app) else { return };
        let restored = app.updater().and_then(|u| u.restore_update(raw));
        match restored {
            Ok(Some(update)) => {
                log::info!("updater: installing postponed {}", update.version);
                let _ = app.save_window_state(crate::window_state_flags());
                if let Err(err) = update.install(&bytes) {
                    log::warn!("updater: postponed install failed: {err}");
                    pending::clear(app);
                }
            }
            Ok(None) => pending::clear(app),
            Err(err) => {
                log::warn!("updater: postponed update unusable: {err}");
                pending::clear(app);
            }
        }
    }
    #[cfg(not(windows))]
    let _ = app;
}

#[cfg(windows)]
mod pending {
    use std::path::PathBuf;

    use tauri::{AppHandle, Manager};
    use tauri_plugin_updater::Update;

    fn dir(app: &AppHandle) -> Option<PathBuf> {
        app.path().app_local_data_dir().ok().map(|d| d.join("pending-update"))
    }

    pub fn save(app: &AppHandle, update: &Update, bytes: &[u8]) {
        let Some(dir) = dir(app) else { return };
        let result = std::fs::create_dir_all(&dir)
            .and_then(|_| std::fs::write(dir.join("installer.bin"), bytes))
            .and_then(|_| std::fs::write(dir.join("release.json"), update.raw_json.to_string()));
        if let Err(err) = result {
            log::warn!("updater: could not keep the installer: {err}");
        }
    }

    pub fn load(app: &AppHandle) -> Option<(serde_json::Value, Vec<u8>)> {
        let dir = dir(app)?;
        let raw = std::fs::read(dir.join("release.json")).ok()?;
        let bytes = std::fs::read(dir.join("installer.bin")).ok()?;
        Some((serde_json::from_slice(&raw).ok()?, bytes))
    }

    pub fn clear(app: &AppHandle) {
        if let Some(dir) = dir(app) {
            let _ = std::fs::remove_dir_all(dir);
        }
    }
}
