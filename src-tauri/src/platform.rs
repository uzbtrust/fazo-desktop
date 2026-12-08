//! Platform specifics: user agent, title bar theme, badge, download announcement, keys.

use tauri::{AppHandle, WebviewWindow, WebviewWindowBuilder, Wry};

use crate::bridge::ThemeMode;

pub fn ua_suffix(app: &AppHandle) -> String {
    format!("FazoDesktop/{}", app.package_info().version)
}

/// Builder options every in-app window gets.
pub fn configure_builder<'a>(
    app: &AppHandle,
    builder: WebviewWindowBuilder<'a, Wry, AppHandle>,
) -> WebviewWindowBuilder<'a, Wry, AppHandle> {
    #[cfg(target_os = "macos")]
    {
        // WebKit appends `applicationNameForUserAgent` to its normal UA string.
        match mac::webview_configuration(&ua_suffix(app)) {
            Some(config) => builder.with_webview_configuration(config),
            None => builder,
        }
    }
    #[cfg(windows)]
    {
        let _ = app;
        // Ctrl +/-/0 and Ctrl+wheel are WebView2's own zoom.
        builder.zoom_hotkeys_enabled(true)
    }
    #[cfg(not(any(target_os = "macos", windows)))]
    {
        let _ = app;
        builder
    }
}

/// Work that needs the created webview (Windows: UA, F11).
pub fn after_build(app: &AppHandle, window: &WebviewWindow) {
    #[cfg(windows)]
    win::after_build(app, window);
    #[cfg(target_os = "macos")]
    {
        let zoom = crate::settings::get(app).zoom;
        if (zoom - 1.0).abs() > 0.001 {
            let _ = window.set_zoom(zoom);
        }
    }
    #[cfg(not(any(target_os = "macos", windows)))]
    let _ = (app, window);
}

/// First show of the main window: background matching the system theme, then visible.
pub fn prepare_and_show(app: &AppHandle, window: &WebviewWindow) {
    if let Ok(tauri::Theme::Dark) = window.theme() {
        let _ = window.set_background_color(Some(tauri::window::Color(0, 0, 0, 255)));
    }
    after_build(app, window);
    let _ = window.show();
    let _ = window.set_focus();
}

pub fn set_titlebar_theme(app: &AppHandle, window: &WebviewWindow, mode: ThemeMode) {
    #[cfg(target_os = "macos")]
    {
        let window = window.clone();
        let _ = app.run_on_main_thread(move || {
            if let Ok(ptr) = window.ns_window() {
                mac::set_titlebar_appearance(ptr, mode);
            }
        });
    }
    #[cfg(windows)]
    {
        let _ = app;
        if let Ok(hwnd) = window.hwnd() {
            win::set_titlebar_dark(hwnd, mode == ThemeMode::Dark);
        }
    }
    #[cfg(not(any(target_os = "macos", windows)))]
    let _ = (app, window, mode);
}

pub fn set_badge(app: &AppHandle, count: u32) {
    let Some(window) = crate::main_window(app) else { return };
    #[cfg(windows)]
    {
        win::set_overlay(&window, count);
    }
    #[cfg(not(windows))]
    {
        let _ = window.set_badge_count(if count > 0 { Some(count as i64) } else { None });
    }
}

pub fn announce_download(path: &std::path::Path) {
    #[cfg(target_os = "macos")]
    mac::bounce_downloads(path);
    #[cfg(not(target_os = "macos"))]
    let _ = path;
}

/// macOS: gives a menu item a ⌘ key equivalent that the accelerator syntax cannot express.
#[cfg(target_os = "macos")]
pub fn set_menu_key_equivalent(app: &AppHandle, menu_title: &'static str, title: &'static str, key: &'static str) {
    #[cfg(target_os = "macos")]
    {
        let _ = app.run_on_main_thread(move || mac::set_menu_key_equivalent(menu_title, title, key));
    }
    #[cfg(not(target_os = "macos"))]
    let _ = (app, menu_title, title, key);
}

/// macOS: hides menu items by title; their key equivalents keep working. Used for shortcut twins
/// and for an item AppKit inserts on its own (it may appear a moment after the menu is set).
#[cfg(target_os = "macos")]
pub fn hide_menu_item_titled(app: &AppHandle, menu_title: &'static str, title: &'static str) {
    #[cfg(target_os = "macos")]
    {
        for delay in [0u64, 1500] {
            let app = app.clone();
            tauri::async_runtime::spawn(async move {
                tokio::time::sleep(std::time::Duration::from_millis(delay)).await;
                let _ = app.run_on_main_thread(move || mac::hide_menu_item_titled(menu_title, title));
            });
        }
    }
    #[cfg(not(target_os = "macos"))]
    let _ = (app, menu_title, title);
}

#[cfg(target_os = "macos")]
mod mac {
    use objc2::rc::Retained;
    use objc2::MainThreadMarker;
    use objc2_app_kit::{
        NSAppearance, NSAppearanceCustomization, NSAppearanceNameAqua, NSAppearanceNameDarkAqua, NSApplication,
        NSWindow,
    };
    use objc2_foundation::{ns_string, NSDistributedNotificationCenter, NSString};
    use objc2_web_kit::WKWebViewConfiguration;

    use crate::bridge::ThemeMode;

    pub fn webview_configuration(app_name: &str) -> Option<Retained<WKWebViewConfiguration>> {
        let mtm = MainThreadMarker::new()?;
        let config = unsafe { WKWebViewConfiguration::new(mtm) };
        unsafe { config.setApplicationNameForUserAgent(Some(&NSString::from_str(app_name))) };
        Some(config)
    }

    /// The window (title bar, sheets) takes the site's theme; its content view is pinned to the
    /// system appearance, so the page's `prefers-color-scheme` keeps reporting the system theme
    /// (the site reads it for its own «system» mode). Tauri's `set_theme` would instead change
    /// the whole app, page included. Called again when the system theme changes.
    pub fn set_titlebar_appearance(ns_window: *mut std::ffi::c_void, mode: ThemeMode) {
        let Some(mtm) = MainThreadMarker::new() else { return };
        if ns_window.is_null() {
            return;
        }
        let window: &NSWindow = unsafe { &*(ns_window as *const NSWindow) };
        let name = unsafe {
            match mode {
                ThemeMode::Dark => NSAppearanceNameDarkAqua,
                ThemeMode::Light => NSAppearanceNameAqua,
            }
        };
        let Some(appearance) = NSAppearance::appearanceNamed(name) else {
            return;
        };
        // NSApp.appearance is never set by the shell, so this is the system's.
        let system = NSApplication::sharedApplication(mtm).effectiveAppearance();
        if let Some(content) = window.contentView() {
            content.setAppearance(Some(&system));
        }
        window.setAppearance(Some(&appearance));
    }

    /// Makes the Downloads stack in the Dock bounce, as browsers do.
    pub fn bounce_downloads(path: &std::path::Path) {
        let center = NSDistributedNotificationCenter::defaultCenter();
        let path = NSString::from_str(&path.to_string_lossy());
        // SAFETY: a plain NSString object, as Safari and Chrome post it.
        unsafe { center.postNotificationName_object(ns_string!("com.apple.DownloadFileFinished"), Some(&path)) };
    }

    fn submenu_titled(title: &str) -> Option<Retained<objc2_app_kit::NSMenu>> {
        let mtm = MainThreadMarker::new()?;
        let main = NSApplication::sharedApplication(mtm).mainMenu()?;
        main.itemArray()
            .iter()
            .filter_map(|item| item.submenu())
            .find(|submenu| submenu.title().to_string() == title)
    }

    pub fn set_menu_key_equivalent(menu_title: &str, title: &str, key: &str) {
        let Some(submenu) = submenu_titled(menu_title) else {
            return;
        };
        for entry in submenu.itemArray().iter() {
            if entry.title().to_string() == title {
                entry.setKeyEquivalent(&NSString::from_str(key));
                entry.setKeyEquivalentModifierMask(objc2_app_kit::NSEventModifierFlags::Command);
            }
        }
    }

    pub fn hide_menu_item_titled(menu_title: &str, title: &str) {
        let Some(submenu) = submenu_titled(menu_title) else {
            return;
        };
        for entry in submenu.itemArray().iter() {
            if entry.title().to_string() == title {
                entry.setHidden(true);
                entry.setAllowsKeyEquivalentWhenHidden(true);
            }
        }
    }
}

#[cfg(windows)]
mod win {
    use tauri::image::Image;
    use tauri::{AppHandle, Manager, WebviewWindow};
    use webview2_com::Microsoft::Web::WebView2::Win32::{
        ICoreWebView2Settings2, COREWEBVIEW2_KEY_EVENT_KIND, COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN,
        COREWEBVIEW2_KEY_EVENT_KIND_SYSTEM_KEY_DOWN, COREWEBVIEW2_PHYSICAL_KEY_STATUS,
    };
    use webview2_com::{take_pwstr, AcceleratorKeyPressedEventHandler};
    use windows::core::{Interface, HSTRING, PWSTR};
    use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
    use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWINDOWATTRIBUTE};
    use windows::Win32::UI::Input::KeyboardAndMouse::GetActiveWindow;
    use windows::Win32::UI::WindowsAndMessaging::{DefWindowProcW, WM_NCACTIVATE};

    const VK_F11: u32 = 0x7A;

    pub fn after_build(app: &AppHandle, window: &WebviewWindow) {
        let suffix = super::ua_suffix(app);
        let label = window.label().to_owned();
        let app = app.clone();
        let _ = window.with_webview(move |platform| unsafe {
            let controller = platform.controller();

            // User agent: WebView2's own string + " FazoDesktop/<version>".
            if let Ok(core) = controller.CoreWebView2() {
                if let Ok(settings) = core.Settings().and_then(|s| s.cast::<ICoreWebView2Settings2>()) {
                    let mut current = PWSTR::null();
                    if settings.UserAgent(&mut current).is_ok() {
                        let current = take_pwstr(current);
                        if !current.contains("FazoDesktop/") {
                            let ua = format!("{current} {suffix}");
                            if let Err(err) = settings.SetUserAgent(&HSTRING::from(ua)) {
                                log::warn!("could not set user agent: {err}");
                            }
                        }
                    }
                }
            }

            // F11 toggles full screen (WebView2 has no such key of its own).
            let handler = AcceleratorKeyPressedEventHandler::create(Box::new(move |_, args| {
                let Some(args) = args else { return Ok(()) };
                let mut kind = COREWEBVIEW2_KEY_EVENT_KIND::default();
                args.KeyEventKind(&mut kind)?;
                let mut key = 0u32;
                args.VirtualKey(&mut key)?;
                if key != VK_F11
                    || (kind != COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN
                        && kind != COREWEBVIEW2_KEY_EVENT_KIND_SYSTEM_KEY_DOWN)
                {
                    return Ok(());
                }
                args.SetHandled(true)?;
                let mut status = COREWEBVIEW2_PHYSICAL_KEY_STATUS::default();
                args.PhysicalKeyStatus(&mut status)?;
                if status.WasKeyDown.as_bool() {
                    return Ok(());
                }
                let app = app.clone();
                let label = label.clone();
                tauri::async_runtime::spawn(async move {
                    if let Some(w) = app.get_webview_window(&label) {
                        let full = w.is_fullscreen().unwrap_or(false);
                        let _ = w.set_fullscreen(!full);
                    }
                });
                Ok(())
            }));
            let mut token = 0i64;
            if let Err(err) = controller.add_AcceleratorKeyPressed(&handler, &mut token) {
                log::warn!("could not register F11: {err}");
            }
        });
    }

    /// Dark or light caption without touching the page's `prefers-color-scheme`
    /// (Tauri's `set_theme` would change both).
    pub fn set_titlebar_dark(hwnd: HWND, dark: bool) {
        let value = windows::core::BOOL::from(dark);
        unsafe {
            // 20 = DWMWA_USE_IMMERSIVE_DARK_MODE (Windows 10 20H1+), 19 on earlier builds.
            for attr in [20, 19] {
                if DwmSetWindowAttribute(
                    hwnd,
                    DWMWINDOWATTRIBUTE(attr),
                    &value as *const _ as *const _,
                    std::mem::size_of::<windows::core::BOOL>() as u32,
                )
                .is_ok()
                {
                    break;
                }
            }
            // Repaint the caption now.
            if GetActiveWindow() == hwnd {
                DefWindowProcW(hwnd, WM_NCACTIVATE, WPARAM(0), LPARAM(0));
                DefWindowProcW(hwnd, WM_NCACTIVATE, WPARAM(1), LPARAM(0));
            } else {
                DefWindowProcW(hwnd, WM_NCACTIVATE, WPARAM(1), LPARAM(0));
                DefWindowProcW(hwnd, WM_NCACTIVATE, WPARAM(0), LPARAM(0));
            }
        }
    }

    macro_rules! badges {
        ($($name:literal),*) => {
            &[$(
                [
                    include_bytes!(concat!("../badges/", $name, "-16.png")).as_slice(),
                    include_bytes!(concat!("../badges/", $name, "-24.png")).as_slice(),
                    include_bytes!(concat!("../badges/", $name, "-32.png")).as_slice(),
                ]
            ),*]
        };
    }

    static BADGES: &[[&[u8]; 3]] = badges!("1", "2", "3", "4", "5", "6", "7", "8", "9", "9plus");

    pub fn set_overlay(window: &WebviewWindow, count: u32) {
        if count == 0 {
            let _ = window.set_overlay_icon(None);
            return;
        }
        let index = (count.min(10) - 1) as usize;
        let scale = window.scale_factor().unwrap_or(1.0);
        let size = if scale >= 1.75 {
            2
        } else if scale >= 1.25 {
            1
        } else {
            0
        };
        match Image::from_bytes(BADGES[index][size]) {
            Ok(image) => {
                if let Err(err) = window.set_overlay_icon(Some(image)) {
                    log::warn!("overlay icon: {err}");
                }
            }
            Err(err) => log::warn!("badge image: {err}"),
        }
    }
}
