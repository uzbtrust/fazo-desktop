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

            if let Some(foreign) = std::env::var("FAZO_SELFTEST_FOREIGN")
                .ok()
                .and_then(|u| Url::parse(&u).ok())
            {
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
    let Ok(path) = std::env::var("FAZO_SELFTEST_CMD_FILE") else {
        return;
    };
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
            let Ok(cmd) = std::fs::read_to_string(&path) else {
                continue;
            };
            let cmd = cmd.trim().to_owned();
            if cmd.is_empty() {
                continue;
            }
            let Some(window) = crate::main_window(&app) else {
                continue;
            };
            log::info!("selftest: cmd {}", cmd.lines().next().unwrap_or(""));
            #[cfg(target_os = "macos")]
            if let Some(id) = cmd.strip_prefix("!menu ") {
                let app2 = app.clone();
                let id = id.trim().to_owned();
                let _ = app.run_on_main_thread(move || crate::menu::run_menu_command(&app2, &id));
                continue;
            }
            #[cfg(target_os = "macos")]
            if let Some(spec) = cmd.strip_prefix("!key ") {
                let spec = spec.trim().to_owned();
                let w = window.clone();
                let _ = app.run_on_main_thread(move || keys::post(&w, &spec, false));
                continue;
            }
            #[cfg(target_os = "macos")]
            if let Some(spec) = cmd.strip_prefix("!menukey ") {
                let spec = spec.trim().to_owned();
                let w = window.clone();
                let _ = app.run_on_main_thread(move || keys::post(&w, &spec, true));
                continue;
            }
            #[cfg(target_os = "macos")]
            if matches!(
                cmd.as_str(),
                "!activate" | "!greenbutton" | "!state" | "!menudump" | "!unhide-twins" | "!settwin" | "!nscenter"
            ) {
                let w = window.clone();
                let which = cmd.clone();
                let _ = app.run_on_main_thread(move || keys::native(&w, &which));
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
                    log::info!(
                        "selftest: geometry pos={pos:?} size={size:?} maximized={:?}",
                        window.is_maximized()
                    );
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

/// Real AppKit key events for the shortcut test: posted to the app's own event queue, so they
/// travel NSApplication → key window (WKWebView, the page) → main menu, like keyboard input.
#[cfg(target_os = "macos")]
mod keys {
    use objc2::MainThreadMarker;
    use objc2_app_kit::{NSApplication, NSEvent, NSEventModifierFlags, NSEventType, NSWindow, NSWindowButton};
    use objc2_foundation::{NSPoint, NSProcessInfo, NSString};
    use tauri::WebviewWindow;

    fn ns_window(w: &WebviewWindow) -> Option<&'static NSWindow> {
        let ptr = w.ns_window().ok()?;
        if ptr.is_null() {
            return None;
        }
        Some(unsafe { &*(ptr as *const NSWindow) })
    }

    /// (keyCode, unshifted char, shifted char) on the US layout.
    fn key(name: &str) -> Option<(u16, &'static str, &'static str)> {
        Some(match name {
            "a" => (0, "a", "A"),
            "c" => (8, "c", "C"),
            "f" => (3, "f", "F"),
            "h" => (4, "h", "H"),
            "m" => (46, "m", "M"),
            "q" => (12, "q", "Q"),
            "r" => (15, "r", "R"),
            "v" => (9, "v", "V"),
            "w" => (13, "w", "W"),
            "x" => (7, "x", "X"),
            "z" => (6, "z", "Z"),
            "=" => (24, "=", "+"),
            "plus" => (24, "+", "+"),
            "-" => (27, "-", "_"),
            "0" => (29, "0", ")"),
            _ => return None,
        })
    }

    /// `menu_only`: hand the event straight to the main menu (AppKit key-equivalent matching).
    pub fn post(w: &WebviewWindow, spec: &str, menu_only: bool) {
        let Some(mtm) = MainThreadMarker::new() else { return };
        let parts: Vec<&str> = spec.split('+').collect();
        let (name, mods) = parts
            .split_last()
            .map(|(k, m)| (*k, m.to_vec()))
            .unwrap_or(("", vec![]));
        let Some((code, plain, shifted)) = key(name) else {
            log::warn!("selftest: unknown key {spec}");
            return;
        };
        let mut flags = NSEventModifierFlags::empty();
        for m in &mods {
            flags |= match *m {
                "cmd" => NSEventModifierFlags::Command,
                "shift" => NSEventModifierFlags::Shift,
                "ctrl" => NSEventModifierFlags::Control,
                "alt" => NSEventModifierFlags::Option,
                _ => NSEventModifierFlags::empty(),
            };
        }
        let shift = flags.contains(NSEventModifierFlags::Shift);
        let ignoring = if shift { shifted } else { plain };
        let characters = if flags.contains(NSEventModifierFlags::Control)
            && name.len() == 1
            && name.as_bytes()[0].is_ascii_lowercase()
        {
            ((name.as_bytes()[0] - b'a' + 1) as char).to_string()
        } else {
            ignoring.to_string()
        };
        let window_number = ns_window(w).map(|n| n.windowNumber()).unwrap_or(0);
        let app = NSApplication::sharedApplication(mtm);
        for kind in [NSEventType::KeyDown, NSEventType::KeyUp] {
            let event = NSEvent::keyEventWithType_location_modifierFlags_timestamp_windowNumber_context_characters_charactersIgnoringModifiers_isARepeat_keyCode(
                kind,
                NSPoint::new(0.0, 0.0),
                flags,
                NSProcessInfo::processInfo().systemUptime(),
                window_number,
                None,
                &NSString::from_str(&characters),
                &NSString::from_str(ignoring),
                false,
                code,
            );
            if let Some(event) = event {
                if menu_only {
                    if kind == NSEventType::KeyDown {
                        let handled = app.mainMenu().map(|m| m.performKeyEquivalent(&event)).unwrap_or(false);
                        log::info!("selftest: menu key {spec} handled={handled}");
                    }
                } else {
                    app.postEvent_atStart(&event, false);
                }
            }
        }
        log::info!("selftest: posted key {spec}");
    }

    pub fn native(w: &WebviewWindow, which: &str) {
        let Some(mtm) = MainThreadMarker::new() else { return };
        let app = NSApplication::sharedApplication(mtm);
        match which {
            "!activate" => {
                #[allow(deprecated)]
                app.activateIgnoringOtherApps(true);
                if let Some(n) = ns_window(w) {
                    n.makeKeyAndOrderFront(None);
                }
            }
            "!greenbutton" => {
                if let Some(button) = ns_window(w).and_then(|n| n.standardWindowButton(NSWindowButton::ZoomButton)) {
                    unsafe { button.performClick(None) };
                    log::info!("selftest: clicked the green button");
                }
            }
            "!menudump" => {
                if let Some(main) = app.mainMenu() {
                    for item in main.itemArray().iter() {
                        let Some(sub) = item.submenu() else { continue };
                        for e in sub.itemArray().iter() {
                            log::info!(
                                "selftest: menu [{}] {:?} key={:?} mask={:?} hidden={} whenHidden={} enabled={}",
                                sub.title(),
                                e.title().to_string(),
                                e.keyEquivalent().to_string(),
                                e.keyEquivalentModifierMask(),
                                e.isHidden(),
                                e.allowsKeyEquivalentWhenHidden(),
                                e.isEnabled()
                            );
                        }
                    }
                }
            }
            "!settwin" => {
                if let Some(main) = app.mainMenu() {
                    for item in main.itemArray().iter() {
                        let Some(sub) = item.submenu() else { continue };
                        for e in sub.itemArray().iter() {
                            if e.title().to_string() == "Kattalashtirish " && e.keyEquivalent().to_string().is_empty() {
                                e.setKeyEquivalent(&NSString::from_str("+"));
                                e.setKeyEquivalentModifierMask(NSEventModifierFlags::Command);
                                log::info!("selftest: twin set to cmd + '+'");
                                break;
                            }
                        }
                    }
                }
            }
            "!nscenter" => {
                #[allow(deprecated)]
                {
                    use objc2_foundation::{NSUserNotification, NSUserNotificationCenter};
                    let center = NSUserNotificationCenter::defaultUserNotificationCenter();
                    let n = NSUserNotification::new();
                    n.setTitle(Some(&NSString::from_str("Fazo NS probe")));
                    n.setInformativeText(Some(&NSString::from_str("direct NSUserNotificationCenter")));
                    center.deliverNotification(&n);
                    log::info!(
                        "selftest: nscenter delivered={} presented={}",
                        center.deliveredNotifications().count(),
                        n.isPresented()
                    );
                }
            }
            "!unhide-twins" => {
                if let Some(main) = app.mainMenu() {
                    for item in main.itemArray().iter() {
                        let Some(sub) = item.submenu() else { continue };
                        for e in sub.itemArray().iter() {
                            if e.isHidden() {
                                e.setHidden(false);
                            }
                        }
                    }
                }
            }
            _ => {
                let n = ns_window(w);
                log::info!(
                    "selftest: state active={} hidden={} key={} visible={} miniaturized={}",
                    app.isActive(),
                    app.isHidden(),
                    n.map(|n| n.isKeyWindow()).unwrap_or(false),
                    n.map(|n| n.isVisible()).unwrap_or(false),
                    n.map(|n| n.isMiniaturized()).unwrap_or(false),
                );
            }
        }
    }
}
