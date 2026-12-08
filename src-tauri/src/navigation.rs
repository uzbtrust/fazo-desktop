//! What may load inside the app, and where everything else goes.
//!
//! - The Fazo origin loads in the app (main window, or a secondary window for `target=_blank`).
//! - Other http(s) links, `mailto:`, `tel:`, `tg:`, `sms:` open in the system default handler.
//! - Secondary windows never get the bridge.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::Ordering;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use tauri::webview::{NewWindowFeatures, NewWindowResponse, PageLoadEvent, PermissionKind, PermissionResponse};
use tauri::{AppHandle, Manager, Url, WebviewUrl, WebviewWindow, WebviewWindowBuilder, Wry};
use tauri_plugin_opener::OpenerExt as _;

use crate::{downloads, platform, Shell};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Role {
    /// The single main window: Fazo site + bridge.
    Main,
    /// `target=_blank` / `window.open` to the Fazo origin: no bridge.
    Secondary,
    /// Invisible window handed to `window.open("")`; the page then sets its location.
    Catcher,
}

#[derive(Default)]
pub struct Windows {
    /// Secondary windows that have shown a page (the rest are still hidden).
    shown: Mutex<HashSet<String>>,
    /// Recently opened external URLs, to swallow duplicate triggers of one click.
    recent_external: Mutex<HashMap<String, Instant>>,
}

pub fn forget_window(app: &AppHandle, label: &str) {
    app.state::<Windows>().shown.lock().unwrap().remove(label);
}

#[derive(Debug, PartialEq, Eq)]
pub enum Target {
    /// The Fazo origin (or the debug dev origin).
    Fazo,
    /// The bundled splash page.
    Local,
    /// about:blank, blob:, data: — nothing is fetched from another site.
    Inert,
    /// Goes to the system default handler.
    External,
    /// Anything else (file:, custom schemes): refused.
    Blocked,
}

pub fn classify(shell: &Shell, url: &Url) -> Target {
    match url.scheme() {
        "http" | "https" => {
            if shell.is_fazo(url) || selftest_foreign(url) {
                Target::Fazo
            } else if url.host_str() == Some("tauri.localhost") {
                Target::Local
            } else {
                Target::External
            }
        }
        "tauri" => Target::Local,
        "about" | "blob" | "data" => Target::Inert,
        "mailto" | "tel" | "tg" | "sms" => Target::External,
        _ => Target::Blocked,
    }
}

#[cfg(feature = "selftest")]
fn selftest_foreign(url: &Url) -> bool {
    crate::selftest::foreign_origin().as_deref() == Some(url.origin().ascii_serialization().as_str())
}

#[cfg(not(feature = "selftest"))]
fn selftest_foreign(_: &Url) -> bool {
    false
}

fn describe(url: &Url) -> String {
    // Logs carry no paths or query strings (they may hold personal data or tokens).
    match url.host_str() {
        Some(host) => format!("{}://{}", url.scheme(), host),
        None => format!("{}:", url.scheme()),
    }
}

pub fn open_external(app: &AppHandle, url: &Url) {
    {
        let windows = app.state::<Windows>();
        let mut recent = windows.recent_external.lock().unwrap();
        let now = Instant::now();
        recent.retain(|_, at| now.duration_since(*at) < Duration::from_secs(3));
        if recent.contains_key(url.as_str()) {
            return;
        }
        recent.insert(url.to_string(), now);
    }
    log::info!("open externally: {}", describe(url));
    #[cfg(feature = "selftest")]
    if crate::selftest::suppress_open() {
        log::info!("selftest: external open suppressed");
        return;
    }
    if let Err(err) = app.opener().open_url(url.as_str(), None::<&str>) {
        log::warn!("could not open {}: {err}", describe(url));
    }
}

fn next_label(app: &AppHandle, prefix: &str) -> String {
    let n = app.state::<Shell>().window_counter.fetch_add(1, Ordering::SeqCst) + 1;
    format!("{prefix}-{n}")
}

/// Navigation, new-window, download and permission handlers shared by all windows.
pub fn attach_handlers<'a>(
    app: &AppHandle,
    builder: WebviewWindowBuilder<'a, Wry, AppHandle>,
    role: Role,
) -> WebviewWindowBuilder<'a, Wry, AppHandle> {
    let nav_app = app.clone();
    let new_app = app.clone();
    let dl_app = app.clone();
    let perm_app = app.clone();
    let load_app = app.clone();

    builder
        .on_navigation(move |url| on_navigation(&nav_app, role, url))
        .on_new_window(move |url, features| on_new_window(&new_app, url, features))
        .on_download(move |webview, event| downloads::handle(&dl_app, &webview, event))
        .on_permission_request(move |webview, kind| {
            let fazo = webview
                .url()
                .map(|u| perm_app.state::<Shell>().is_fazo(&u))
                .unwrap_or(false);
            match kind {
                // Voice notes on the site.
                PermissionKind::Microphone if fazo => PermissionResponse::Allow,
                PermissionKind::Microphone | PermissionKind::Camera => PermissionResponse::Deny,
                _ => PermissionResponse::Default,
            }
        })
        .on_page_load(move |window, payload| match payload.event() {
            PageLoadEvent::Started => on_page_started(&load_app, &window, payload.url().clone()),
            PageLoadEvent::Finished => {
                log::debug!("page loaded in {}: {}", window.label(), describe(payload.url()));
                #[cfg(feature = "selftest")]
                if window.label() == crate::MAIN {
                    crate::selftest::on_main_loaded(&load_app, &window, payload.url());
                }
            }
        })
}

fn on_navigation(app: &AppHandle, role: Role, url: &Url) -> bool {
    let target = classify(&app.state::<Shell>(), url);
    match (role, target) {
        (_, Target::Fazo) if role != Role::Catcher => true,
        (Role::Main, Target::Local) => true,
        (_, Target::Inert) => true,
        (Role::Catcher, Target::Fazo) => {
            // `tab.location = <Fazo page>`: open a normal secondary window instead.
            let app2 = app.clone();
            let url = url.clone();
            tauri::async_runtime::spawn(async move { open_secondary(&app2, url) });
            close_catchers_soon(app);
            false
        }
        (role, Target::External) => {
            open_external(app, url);
            if role == Role::Catcher {
                close_catchers_soon(app);
            }
            false
        }
        _ => {
            log::warn!("blocked navigation to {}", describe(url));
            false
        }
    }
}

fn on_new_window(app: &AppHandle, url: Url, features: NewWindowFeatures) -> NewWindowResponse<Wry> {
    let target = classify(&app.state::<Shell>(), &url);
    match target {
        Target::Fazo => {
            let app2 = app.clone();
            tauri::async_runtime::spawn(async move { open_secondary(&app2, url) });
            NewWindowResponse::Deny
        }
        Target::External => {
            open_external(app, &url);
            NewWindowResponse::Deny
        }
        Target::Inert if url.as_str() == "about:blank" || url.as_str().is_empty() => {
            // `const tab = window.open("", "_blank"); tab.location.href = url` — the page needs a
            // real window object. Hand it an invisible one and route wherever it is sent.
            match create_catcher(app, features) {
                Ok(window) => NewWindowResponse::Create { window },
                Err(err) => {
                    log::warn!("could not create window: {err}");
                    NewWindowResponse::Deny
                }
            }
        }
        _ => {
            log::warn!("blocked new window for {}", describe(&url));
            NewWindowResponse::Deny
        }
    }
}

fn on_page_started(app: &AppHandle, window: &WebviewWindow, url: Url) {
    if window.label() == crate::MAIN {
        return;
    }
    // Secondary windows start hidden: a link that turns out to be a download never flashes
    // an empty window. Show it once a page is actually committed.
    if classify(&app.state::<Shell>(), &url) == Target::Fazo || url.scheme() == "blob" || url.scheme() == "data" {
        let first = app
            .state::<Windows>()
            .shown
            .lock()
            .unwrap()
            .insert(window.label().to_owned());
        if first {
            let _ = window.show();
            let _ = window.set_focus();
        }
    }
}

pub fn was_shown(app: &AppHandle, label: &str) -> bool {
    app.state::<Windows>().shown.lock().unwrap().contains(label)
}

/// A normal in-app window for a Fazo page opened with `target=_blank` / `window.open(url)`.
pub fn open_secondary(app: &AppHandle, url: Url) {
    let label = next_label(app, "view");
    let app2 = app.clone();
    let _ = app.run_on_main_thread(move || {
        let builder = WebviewWindowBuilder::new(&app2, &label, WebviewUrl::External(url))
            .title("Fazo")
            .inner_size(1100.0, 780.0)
            .min_inner_size(380.0, 400.0)
            .visible(false)
            .disable_drag_drop_handler()
            .on_document_title_changed(|window, title| {
                let title = title.trim();
                let _ = window.set_title(if title.is_empty() { "Fazo" } else { title });
            });
        let builder = attach_handlers(&app2, builder, Role::Secondary);
        let builder = platform::configure_builder(&app2, builder);
        match builder.build() {
            Ok(window) => {
                platform::after_build(&app2, &window);
                // A window whose URL turns into a download stays hidden; drop it if nothing
                // shows up at all.
                let app3 = app2.clone();
                tauri::async_runtime::spawn(async move {
                    tokio::time::sleep(Duration::from_secs(120)).await;
                    if let Some(w) = app3.get_webview_window(&label) {
                        if !was_shown(&app3, &label) && !downloads::busy(&app3, &label) {
                            let _ = w.close();
                        }
                    }
                });
            }
            Err(err) => log::warn!("could not open window: {err}"),
        }
    });
}

fn create_catcher(app: &AppHandle, features: NewWindowFeatures) -> tauri::Result<WebviewWindow> {
    let label = next_label(app, "pending");
    let builder = WebviewWindowBuilder::new(app, &label, WebviewUrl::External("about:blank".parse().unwrap()))
        .title("Fazo")
        .visible(false)
        .window_features(features);
    let builder = attach_handlers(app, builder, Role::Catcher);
    let window = builder.build()?;
    // Never shown; gone after a while if the page did not use it.
    let app2 = app.clone();
    let label2 = label.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_secs(120)).await;
        if let Some(w) = app2.get_webview_window(&label2) {
            if !downloads::busy(&app2, &label2) {
                let _ = w.close();
            }
        }
    });
    Ok(window)
}

/// Closes invisible catcher windows once their job is done (not from inside their own callback).
fn close_catchers_soon(app: &AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_millis(300)).await;
        for (label, window) in app.webview_windows() {
            if label.starts_with("pending-") && !downloads::busy(&app, &label) {
                let _ = window.close();
            }
        }
    });
}
