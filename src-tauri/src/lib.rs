//! Fazo desktop shell: a native window around https://fazo-task.vercel.app.

mod bridge;
mod downloads;
mod menu;
mod navigation;
#[cfg(target_os = "macos")]
mod notify_mac;
mod platform;
mod plugin_wrap;
#[cfg(feature = "selftest")]
mod selftest;
mod settings;
mod updates;

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::Duration;

use tauri::{AppHandle, Manager, RunEvent, Url, WebviewUrl, WebviewWindow, WebviewWindowBuilder, WindowEvent};
use tauri_plugin_window_state::{AppHandleExt, StateFlags};

/// The production site. Only this origin is loaded inside the app.
pub const SITE_URL: &str = "https://fazo-task.vercel.app/";
pub const MAIN: &str = "main";

pub fn window_state_flags() -> StateFlags {
    StateFlags::SIZE | StateFlags::POSITION | StateFlags::MAXIMIZED
}

/// Shared runtime state of the shell.
pub struct Shell {
    /// Address the main window opens after the splash.
    pub target: Url,
    /// Origins that may load in the app and receive the bridge.
    pub origins: Vec<String>,
    pub fullscreen: AtomicBool,
    pub theme: Mutex<Option<bridge::ThemeMode>>,
    pub window_counter: AtomicUsize,
    pub quitting: AtomicBool,
}

impl Shell {
    fn new() -> Self {
        #[allow(unused_mut)]
        let mut target = Url::parse(SITE_URL).expect("valid site url");
        #[allow(unused_mut)]
        let mut origins = vec![target.origin().ascii_serialization()];

        // Debug builds only: FAZO_DEV_URL=http://127.0.0.1:3400 replaces the site.
        // (Local verification builds with `--features selftest` read FAZO_SELFTEST_SITE the same way.)
        #[cfg(debug_assertions)]
        let dev = std::env::var("FAZO_DEV_URL");
        #[cfg(all(not(debug_assertions), feature = "selftest"))]
        let dev = std::env::var("FAZO_SELFTEST_SITE");
        #[cfg(any(debug_assertions, feature = "selftest"))]
        if let Ok(dev) = dev {
            match Url::parse(dev.trim()) {
                Ok(url) if matches!(url.scheme(), "http" | "https") && url.host().is_some() => {
                    origins.push(url.origin().ascii_serialization());
                    target = url;
                }
                _ => eprintln!("FAZO_DEV_URL is not an http(s) URL, ignored"),
            }
        }

        Self {
            target,
            origins,
            fullscreen: AtomicBool::new(false),
            theme: Mutex::new(None),
            window_counter: AtomicUsize::new(0),
            quitting: AtomicBool::new(false),
        }
    }

    pub fn is_fazo(&self, url: &Url) -> bool {
        matches!(url.scheme(), "http" | "https") && self.origins.contains(&url.origin().ascii_serialization())
    }

    #[cfg(any(debug_assertions, feature = "selftest"))]
    pub fn dev_origin(&self) -> Option<&str> {
        self.origins.get(1).map(String::as_str)
    }
}

pub fn main_window(app: &AppHandle) -> Option<WebviewWindow> {
    app.get_webview_window(MAIN)
}

/// Brings the main window to the front (Dock, notification click, second launch).
pub fn show_main(app: &AppHandle) {
    if let Some(window) = main_window(app) {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
    }
}

fn build_log_plugin() -> tauri::plugin::TauriPlugin<tauri::Wry> {
    use tauri_plugin_log::{RotationStrategy, Target, TargetKind};
    let level = if cfg!(debug_assertions) {
        log::LevelFilter::Debug
    } else {
        log::LevelFilter::Info
    };
    tauri_plugin_log::Builder::new()
        .clear_targets()
        .target(Target::new(TargetKind::LogDir {
            file_name: Some("fazo".into()),
        }))
        .target(Target::new(TargetKind::Stdout))
        .level(level)
        .level_for("tauri_plugin_updater", log::LevelFilter::Debug)
        .level_for("tao", log::LevelFilter::Warn)
        .level_for("reqwest", log::LevelFilter::Warn)
        .level_for("hyper_util", log::LevelFilter::Warn)
        .max_file_size(512 * 1024)
        .rotation_strategy(RotationStrategy::KeepSome(3))
        .build()
}

fn create_main_window(app: &AppHandle) -> tauri::Result<WebviewWindow> {
    let script = {
        let shell = app.state::<Shell>();
        bridge::init_script(&shell, &app.package_info().version.to_string())
    };

    let builder = WebviewWindowBuilder::new(app, MAIN, WebviewUrl::App("index.html".into()))
        .title("Fazo")
        .inner_size(1280.0, 820.0)
        .min_inner_size(380.0, 560.0)
        .center()
        .visible(false)
        .disable_drag_drop_handler()
        .initialization_script(script)
        .background_throttling(tauri::utils::config::BackgroundThrottlingPolicy::Disabled);
    let builder = navigation::attach_handlers(app, builder, navigation::Role::Main);
    let builder = platform::configure_builder(app, builder);
    builder.build()
}

fn on_window_event(window: &tauri::Window, event: &WindowEvent) {
    let app = window.app_handle();
    if window.label() != MAIN {
        if let WindowEvent::Destroyed = event {
            navigation::forget_window(app, window.label());
        }
        return;
    }
    match event {
        WindowEvent::CloseRequested { api, .. } => {
            let _ = app.save_window_state(window_state_flags());
            if cfg!(target_os = "macos") && !app.state::<Shell>().quitting.load(Ordering::SeqCst) {
                // macOS: the app stays in the Dock; the window comes back from there.
                api.prevent_close();
                if window.is_fullscreen().unwrap_or(false) {
                    let _ = window.set_fullscreen(false);
                    let w = window.clone();
                    tauri::async_runtime::spawn(async move {
                        tokio::time::sleep(Duration::from_millis(900)).await;
                        let _ = w.hide();
                    });
                } else {
                    let _ = window.hide();
                }
            } else if !cfg!(target_os = "macos") {
                // Windows: closing the window quits the app.
                app.state::<Shell>().quitting.store(true, Ordering::SeqCst);
                app.exit(0);
            }
        }
        WindowEvent::Resized(_) => bridge::refresh_fullscreen(app),
        WindowEvent::Focused(true) => {
            bridge::refresh_fullscreen(app);
            updates::on_main_focused(app);
        }
        WindowEvent::ThemeChanged(_) => bridge::reapply_theme(app),
        _ => {}
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let builder = tauri::Builder::default()
        // Must be the first plugin: a second launch focuses the running app instead.
        .plugin(tauri_plugin_single_instance::init(|app, _argv, _cwd| {
            log::info!("second launch: focusing the existing window");
            show_main(app);
        }))
        .plugin(build_log_plugin())
        .plugin(
            tauri_plugin_window_state::Builder::new()
                .with_state_flags(window_state_flags())
                .with_filter(|label| label == MAIN)
                .build(),
        )
        .plugin(
            tauri_plugin_opener::Builder::new()
                .open_js_links_on_click(false)
                .build(),
        )
        // Both plugins inject JS polyfills (window.Notification, alert/confirm) into every page.
        // The remote site must not get them, so only their Rust side is registered.
        .plugin(plugin_wrap::WithoutScript(tauri_plugin_notification::init()))
        .plugin(plugin_wrap::WithoutScript(tauri_plugin_dialog::init()))
        .plugin(tauri_plugin_autostart::init(
            tauri_plugin_autostart::MacosLauncher::LaunchAgent,
            None,
        ))
        .plugin(tauri_plugin_updater::Builder::new().build())
        .manage(Shell::new())
        .manage(navigation::Windows::default())
        .manage(downloads::Downloads::default())
        .manage(updates::Updates::default())
        .invoke_handler(tauri::generate_handler![
            bridge::desktop_state,
            bridge::badge,
            bridge::notify,
            bridge::theme,
            bridge::autostart,
            bridge::set_autostart,
            bridge::check_update,
        ])
        .on_window_event(on_window_event)
        .setup(|app| {
            let handle = app.handle().clone();
            log::info!(
                "Fazo {} starting ({} {}), site {}",
                app.package_info().version,
                std::env::consts::OS,
                std::env::consts::ARCH,
                handle.state::<Shell>().target.origin().ascii_serialization()
            );

            // Windows: an update postponed last time is installed before anything opens.
            updates::apply_pending_on_launch(&handle);

            #[cfg(any(debug_assertions, feature = "selftest"))]
            bridge::register_dev_capability(&handle)?;

            settings::load(&handle);
            menu::install(&handle)?;
            bridge::init_notifications(&handle);

            let window = create_main_window(&handle)?;
            platform::prepare_and_show(&handle, &window);

            updates::start_background_checks(handle.clone());
            #[cfg(feature = "selftest")]
            selftest::start_command_watcher(&handle);
            Ok(())
        });

    let app = builder
        .build(tauri::generate_context!())
        .expect("error while building the Fazo app");

    app.run(|app, event| match event {
        #[cfg(target_os = "macos")]
        RunEvent::Reopen { .. } => show_main(app),
        RunEvent::ExitRequested { .. } => {
            app.state::<Shell>().quitting.store(true, Ordering::SeqCst);
        }
        RunEvent::Exit => {
            let _ = app.save_window_state(window_state_flags());
            log::info!("exit");
        }
        _ => {}
    });
}
