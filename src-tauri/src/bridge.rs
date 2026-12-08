//! `window.fazoDesktop`: the contract with the website (see README).
//!
//! The commands below are the only IPC the remote origin can reach
//! (capabilities/fazo-remote.json, window `main` only).

use std::sync::atomic::Ordering;

use serde::Serialize;
use serde_json::json;
use tauri::{AppHandle, Manager, Runtime, WebviewWindow};
use tauri_plugin_autostart::ManagerExt as _;
use tauri_plugin_notification::NotificationExt as _;

use crate::{main_window, platform, updates, Shell};

const SCRIPT: &str = include_str!("bridge.js");

/// Same list as capabilities/fazo-remote.json (used for the debug-only dev origin).
#[cfg(any(debug_assertions, feature = "selftest"))]
pub const COMMAND_PERMISSIONS: &[&str] = &[
    "allow-desktop-state",
    "allow-badge",
    "allow-notify",
    "allow-theme",
    "allow-autostart",
    "allow-set-autostart",
    "allow-check-update",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThemeMode {
    Light,
    Dark,
}

pub fn platform_name() -> &'static str {
    if cfg!(target_os = "macos") {
        "macos"
    } else if cfg!(windows) {
        "windows"
    } else {
        "linux"
    }
}

/// The document-start script of the main window, with its configuration filled in.
pub fn init_script(shell: &Shell, version: &str) -> String {
    let config = json!({
        "origins": shell.origins,
        "local": ["tauri://localhost", "http://tauri.localhost", "https://tauri.localhost"],
        "target": shell.target.as_str(),
        "version": version,
        "platform": platform_name(),
        "fullscreen": shell.fullscreen.load(Ordering::SeqCst),
    });
    SCRIPT.replace("__FAZO_CONFIG__", &config.to_string())
}

/// Debug builds: the FAZO_DEV_URL origin gets the same bridge permissions as production.
#[cfg(any(debug_assertions, feature = "selftest"))]
pub fn register_dev_capability(app: &AppHandle) -> tauri::Result<()> {
    let Some(origin) = app.state::<Shell>().dev_origin().map(str::to_owned) else {
        return Ok(());
    };
    let mut capability = tauri::ipc::CapabilityBuilder::new("fazo-dev")
        .remote(format!("{origin}/*"))
        .local(false)
        .window(crate::MAIN);
    for permission in COMMAND_PERMISSIONS {
        capability = capability.permission(*permission);
    }
    app.add_capability(capability)?;
    log::warn!("debug: bridge enabled for dev origin {origin}");
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// Fullscreen state, pushed to the page.

pub fn refresh_fullscreen(app: &AppHandle) {
    let Some(window) = main_window(app) else { return };
    update_fullscreen(app, &window);
    // macOS reports the final state only after the transition animation.
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_millis(800)).await;
        if let Some(window) = main_window(&app) {
            update_fullscreen(&app, &window);
        }
    });
}

fn update_fullscreen(app: &AppHandle, window: &WebviewWindow) {
    let Ok(now) = window.is_fullscreen() else { return };
    let shell = app.state::<Shell>();
    if shell.fullscreen.swap(now, Ordering::SeqCst) != now {
        log::info!("fullscreen: {now}");
        push_state(window, now);
    }
}

fn push_state<R: Runtime>(window: &WebviewWindow<R>, fullscreen: bool) {
    let js = format!(
        "window.__fazoDesktopSync&&window.__fazoDesktopSync({});",
        json!({ "fullscreen": fullscreen })
    );
    let _ = window.eval(js);
}

// ---------------------------------------------------------------------------------------------
// Theme of the native title bar.

pub fn reapply_theme(app: &AppHandle) {
    let mode = *app.state::<Shell>().theme.lock().unwrap();
    if let (Some(mode), Some(window)) = (mode, main_window(app)) {
        platform::set_titlebar_theme(app, &window, mode);
    }
}

// ---------------------------------------------------------------------------------------------
// Notifications.

pub fn init_notifications(app: &AppHandle) {
    #[cfg(target_os = "macos")]
    if crate::notify_mac::available() {
        crate::notify_mac::init(app);
        return;
    }
    let handle = app.clone();
    // A click on a notification brings the window to the front.
    let result = app.notification().on_action(move |action| {
        log::info!("notification action: {}", action.action_id());
        let app = handle.clone();
        let _ = handle.run_on_main_thread(move || crate::show_main(&app));
    });
    if let Err(err) = result {
        log::warn!("notification click handler unavailable: {err}");
    }
}

// ---------------------------------------------------------------------------------------------
// Commands.

#[derive(Serialize)]
pub struct DesktopState {
    fullscreen: bool,
}

#[tauri::command]
pub fn desktop_state(app: AppHandle) -> DesktopState {
    let fullscreen = main_window(&app).and_then(|w| w.is_fullscreen().ok()).unwrap_or(false);
    app.state::<Shell>().fullscreen.store(fullscreen, Ordering::SeqCst);
    DesktopState { fullscreen }
}

#[tauri::command]
pub fn badge(app: AppHandle, count: f64) {
    if !count.is_finite() || count < 0.0 {
        return;
    }
    let count = count.floor().min(1_000_000.0) as u32;
    log::debug!("badge: {count}");
    platform::set_badge(&app, count);
}

#[tauri::command]
pub fn notify(app: AppHandle, title: String, body: Option<String>) {
    let title: String = title.trim().chars().take(256).collect();
    let body: String = body.unwrap_or_default().trim().chars().take(2048).collect();
    let title = if title.is_empty() { "Fazo".to_owned() } else { title };

    #[cfg(target_os = "macos")]
    if crate::notify_mac::available() {
        crate::notify_mac::show(&title, &body);
        return;
    }

    let notifications = app.notification();
    // Windows needs no permission; the plugin reports Granted on desktop.
    if let Ok(state) = notifications.permission_state() {
        if state != tauri::plugin::PermissionState::Granted {
            let _ = notifications.request_permission();
        }
    }
    let mut builder = notifications.builder().title(title);
    if !body.is_empty() {
        builder = builder.body(body);
    }
    match builder.show() {
        Ok(()) => log::info!("notification shown"),
        Err(err) => log::warn!("notification failed: {err}"),
    }
}

#[tauri::command]
pub fn theme(app: AppHandle, mode: String) {
    let mode = match mode.as_str() {
        "light" => ThemeMode::Light,
        "dark" => ThemeMode::Dark,
        _ => return,
    };
    *app.state::<Shell>().theme.lock().unwrap() = Some(mode);
    log::debug!("theme: {mode:?}");
    if let Some(window) = main_window(&app) {
        platform::set_titlebar_theme(&app, &window, mode);
    }
}

#[tauri::command]
pub fn autostart(app: AppHandle) -> bool {
    app.autolaunch().is_enabled().unwrap_or(false)
}

#[tauri::command]
pub fn set_autostart(app: AppHandle, on: bool) -> bool {
    set_autostart_state(&app, on)
}

pub fn set_autostart_state(app: &AppHandle, on: bool) -> bool {
    let launcher = app.autolaunch();
    let result = if on { launcher.enable() } else { launcher.disable() };
    if let Err(err) = result {
        log::warn!("autostart {on}: {err}");
    }
    let state = launcher.is_enabled().unwrap_or(false);
    log::info!("autostart: {state}");
    crate::menu::sync_autostart(app, state);
    state
}

#[derive(Serialize)]
pub struct UpdateCheck {
    available: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    version: Option<String>,
}

#[tauri::command]
pub async fn check_update(app: AppHandle) -> UpdateCheck {
    let version = updates::check(&app, updates::Origin::Site).await;
    UpdateCheck {
        available: version.is_some(),
        version,
    }
}
