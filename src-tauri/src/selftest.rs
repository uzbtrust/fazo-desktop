//! Verification probes, compiled only with `--features selftest` (never in shipped builds).
//!
//! FAZO_SELFTEST=1            run the probes below and log their results (`selftest:` lines)
//! FAZO_SELFTEST_NO_OPEN=1    external links are logged instead of opened
//! FAZO_SELFTEST_FOREIGN=url  afterwards navigate the main window to a non-Fazo origin and
//!                            check that IPC is refused there

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use tauri::{AppHandle, Manager, Url, WebviewWindow};

static STARTED: AtomicBool = AtomicBool::new(false);
static FOREIGN_DONE: AtomicBool = AtomicBool::new(false);

pub fn enabled() -> bool {
    std::env::var("FAZO_SELFTEST").is_ok()
}

pub fn suppress_open() -> bool {
    std::env::var("FAZO_SELFTEST_NO_OPEN").is_ok()
}

pub fn foreign_origin() -> Option<String> {
    let url = Url::parse(&std::env::var("FAZO_SELFTEST_FOREIGN").ok()?).ok()?;
    Some(url.origin().ascii_serialization())
}

const SNAPSHOT: &str = r#"JSON.stringify({
  url: location.origin + location.pathname,
  ua: navigator.userAgent,
  bridge: typeof window.fazoDesktop,
  keys: window.fazoDesktop ? Object.keys(window.fazoDesktop) : null,
  version: window.fazoDesktop && window.fazoDesktop.version,
  platform: window.fazoDesktop && window.fazoDesktop.platform,
  fullscreen: window.fazoDesktop && window.fazoDesktop.fullscreen,
  tauriInternals: typeof window.__TAURI_INTERNALS__,
  globalTauri: typeof window.__TAURI__,
  notificationApi: typeof window.Notification,
  notificationNative: typeof window.Notification === "function" && String(window.Notification).indexOf("[native code]") !== -1,
  alertNative: String(window.alert).indexOf("[native code]") !== -1,
  title: document.title
})"#;

const IPC_PROBE: &str = r#"(function () {
  window.__fazoProbe = null;
  var I = window.__TAURI_INTERNALS__;
  var tests = [
    ["desktop_state", "desktop_state", {}],
    ["autostart", "autostart", {}],
    ["plugin:opener|open_url", "plugin:opener|open_url", { url: "https://example.com" }],
    ["plugin:notification|notify", "plugin:notification|notify", { options: { title: "x" } }],
    ["plugin:updater|check", "plugin:updater|check", {}],
    ["plugin:window|close", "plugin:window|close", { label: "main" }],
    ["plugin:webview|set_webview_zoom", "plugin:webview|set_webview_zoom", { value: 2 }],
    ["plugin:dialog|message", "plugin:dialog|message", { message: "x" }]
  ];
  var out = {};
  if (!I) { window.__fazoProbe = { error: "no __TAURI_INTERNALS__" }; return "started"; }
  Promise.all(tests.map(function (t) {
    return Promise.resolve().then(function () { return I.invoke(t[1], t[2]); }).then(
      function (v) { out[t[0]] = { allowed: true, value: v }; },
      function (e) { out[t[0]] = { allowed: false, error: String(e).slice(0, 160) }; }
    );
  })).then(function () { window.__fazoProbe = out; });
  return "started";
})()"#;

fn log_eval(window: &WebviewWindow, name: &'static str, js: &str) {
    let _ = window.eval_with_callback(js, move |result| log::info!("selftest: {name} = {result}"));
}

async fn eval_value(window: &WebviewWindow, js: &str) -> String {
    let (tx, rx) = tokio::sync::oneshot::channel::<String>();
    let tx = std::sync::Mutex::new(Some(tx));
    let _ = window.eval_with_callback(js, move |result| {
        if let Some(tx) = tx.lock().unwrap().take() {
            let _ = tx.send(result);
        }
    });
    tokio::time::timeout(Duration::from_secs(5), rx)
        .await
        .ok()
        .and_then(Result::ok)
        .unwrap_or_default()
}

pub fn on_main_loaded(app: &AppHandle, window: &WebviewWindow, url: &Url) {
    if !enabled() {
        return;
    }
    let shell = app.state::<crate::Shell>();
    let foreign = foreign_origin();
    let origin = url.origin().ascii_serialization();

    if shell.is_fazo(url) && !STARTED.swap(true, Ordering::SeqCst) {
        let app = app.clone();
        let window = window.clone();
        tauri::async_runtime::spawn(async move {
            tokio::time::sleep(Duration::from_millis(1500)).await;
            log_eval(&window, "snapshot", SNAPSHOT);
            log_eval(&window, "ipc_probe", IPC_PROBE);
            tokio::time::sleep(Duration::from_millis(3000)).await;
            log_eval(&window, "ipc_result", "JSON.stringify(window.__fazoProbe)");

            // Native full screen on and off; the page sees `fazo-desktop` events.
            tokio::time::sleep(Duration::from_millis(500)).await;
            log::info!("selftest: entering full screen");
            let _ = window.set_fullscreen(true);
            tokio::time::sleep(Duration::from_millis(2500)).await;
            log_eval(&window, "fullscreen_on", "JSON.stringify({ fullscreen: window.fazoDesktop && window.fazoDesktop.fullscreen, events: window.__fazoEvents || null })");
            let _ = window.set_fullscreen(false);
            tokio::time::sleep(Duration::from_millis(2500)).await;
            log_eval(&window, "fullscreen_off", "JSON.stringify({ fullscreen: window.fazoDesktop && window.fazoDesktop.fullscreen, events: window.__fazoEvents || null })");

            // Test page steps (badge, notify, theme, links, windows, downloads).
            let count = eval_value(&window, "String(window.__steps ? window.__steps.length : 0)").await;
            let count: usize = count.trim_matches('"').parse().unwrap_or(0);
            for i in 0..count {
                tokio::time::sleep(Duration::from_millis(1500)).await;
                let result = eval_value(&window, &format!("window.__runStep({i})")).await;
                log::info!("selftest: step {i} = {result}");
            }
            if count > 0 {
                tokio::time::sleep(Duration::from_millis(3000)).await;
                log_eval(&window, "after_steps", "JSON.stringify({ darkNow: matchMedia('(prefers-color-scheme: dark)').matches, events: window.__fazoEvents })");
            }

            if let Some(foreign) = std::env::var("FAZO_SELFTEST_FOREIGN").ok().and_then(|u| Url::parse(&u).ok()) {
                tokio::time::sleep(Duration::from_millis(1000)).await;
                log::info!("selftest: navigating main window to a non-Fazo origin");
                let _ = window.navigate(foreign);
            }
            let _ = app;
        });
    } else if foreign.as_deref() == Some(origin.as_str()) && !FOREIGN_DONE.swap(true, Ordering::SeqCst) {
        let window = window.clone();
        tauri::async_runtime::spawn(async move {
            tokio::time::sleep(Duration::from_millis(1500)).await;
            log_eval(&window, "foreign_snapshot", SNAPSHOT);
            log_eval(&window, "foreign_ipc_probe", IPC_PROBE);
            tokio::time::sleep(Duration::from_millis(3000)).await;
            log_eval(&window, "foreign_ipc_result", "JSON.stringify(window.__fazoProbe)");
        });
    }
}

/// FAZO_SELFTEST_CMD_FILE=path: whenever the file changes, its content is run in the main window
/// (JavaScript, result logged), or one of the native commands `!close`, `!fullscreen`, `!windowed`,
/// `!minimize`, `!zoom-in`, `!reload`.
pub fn start_command_watcher(app: &AppHandle) {
    let Ok(path) = std::env::var("FAZO_SELFTEST_CMD_FILE") else { return };
    let app = app.clone();
    std::thread::spawn(move || {
        let mut last = None;
        loop {
            std::thread::sleep(Duration::from_millis(400));
            let Ok(meta) = std::fs::metadata(&path) else { continue };
            let stamp = meta.modified().ok();
            if stamp == last {
                continue;
            }
            last = stamp;
            let Ok(cmd) = std::fs::read_to_string(&path) else { continue };
            let cmd = cmd.trim().to_owned();
            if cmd.is_empty() {
                continue;
            }
            let Some(window) = crate::main_window(&app) else { continue };
            log::info!("selftest: cmd {}", cmd.lines().next().unwrap_or(""));
            #[cfg(target_os = "macos")]
            if let Some(id) = cmd.strip_prefix("!menu ") {
                let app2 = app.clone();
                let id = id.trim().to_owned();
                let _ = app.run_on_main_thread(move || crate::menu::run_menu_command(&app2, &id));
                continue;
            }
            if let Some(rest) = cmd.strip_prefix("!geom ") {
                let n: Vec<f64> = rest.split_whitespace().filter_map(|v| v.parse().ok()).collect();
                if n.len() == 4 {
                    let _ = window.set_position(tauri::LogicalPosition::new(n[0], n[1]));
                    let _ = window.set_size(tauri::LogicalSize::new(n[2], n[3]));
                }
                continue;
            }
            match cmd.as_str() {
                "!quit" => app.exit(0),
                "!geom?" => {
                    let scale = window.scale_factor().unwrap_or(1.0);
                    let pos = window.outer_position().map(|p| p.to_logical::<f64>(scale));
                    let size = window.inner_size().map(|s| s.to_logical::<f64>(scale));
                    log::info!("selftest: geometry pos={pos:?} size={size:?} maximized={:?}", window.is_maximized());
                }
                "!close" => {
                    let _ = window.close();
                }
                "!fullscreen" => {
                    let _ = window.set_fullscreen(true);
                }
                "!windowed" => {
                    let _ = window.set_fullscreen(false);
                }
                "!minimize" => {
                    let _ = window.minimize();
                }
                "!reload" => {
                    let _ = window.reload();
                }
                #[cfg(target_os = "macos")]
                "!appearance" => {
                    let w = window.clone();
                    let _ = app.run_on_main_thread(move || {
                        use objc2_app_kit::{NSAppearanceCustomization, NSWindow};
                        let Ok(ptr) = w.ns_window() else { return };
                        let ns: &NSWindow = unsafe { &*(ptr as *const NSWindow) };
                        let window_name = ns.effectiveAppearance().name().to_string();
                        let content_name = ns.contentView().map(|v| v.effectiveAppearance().name().to_string());
                        log::info!("selftest: appearance window={window_name} content={content_name:?}");
                    });
                }
                _ => log_eval(&window, "cmd_result", &cmd),
            }
        }
    });
}
