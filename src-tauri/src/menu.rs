//! macOS menu bar (Uzbek). Windows has no menu bar: WebView2 handles reload/zoom keys itself.

use tauri::AppHandle;

#[cfg(target_os = "macos")]
mod mac {
    use std::sync::Mutex;

    use tauri::menu::{
        AboutMetadataBuilder, CheckMenuItem, CheckMenuItemBuilder, Menu, MenuItemBuilder, PredefinedMenuItem,
        SubmenuBuilder,
    };
    use tauri::{AppHandle, Manager, Wry};
    use tauri_plugin_autostart::ManagerExt as _;

    use crate::{bridge, main_window, settings, updates};

    pub struct AutostartItem(pub Mutex<Option<CheckMenuItem<Wry>>>);

    /// Title of hidden items that only exist for their key equivalent.
    const TWIN: &str = "Kattalashtirish ";

    const ZOOM_STEPS: &[f64] = &[0.5, 0.67, 0.75, 0.8, 0.9, 1.0, 1.1, 1.25, 1.5, 1.75, 2.0, 2.5, 3.0];

    pub fn install(app: &AppHandle) -> tauri::Result<()> {
        let version = app.package_info().version.to_string();
        let about = AboutMetadataBuilder::new()
            .name(Some("Fazo"))
            .version(Some(version))
            .copyright(Some("Fazo"))
            .build();

        let autostart_on = app.autolaunch().is_enabled().unwrap_or(false);
        let autostart = CheckMenuItemBuilder::with_id("autostart", "Kompyuter yonganda ochilsin")
            .checked(autostart_on)
            .build(app)?;

        let app_menu = SubmenuBuilder::new(app, "Fazo")
            .item(&PredefinedMenuItem::about(app, Some("Fazo haqida"), Some(about))?)
            .separator()
            .item(&MenuItemBuilder::with_id("check_update", "Yangilanishni tekshirish…").build(app)?)
            .separator()
            .item(&autostart)
            .separator()
            .item(&PredefinedMenuItem::hide(app, Some("Fazoni yashirish"))?)
            .item(&PredefinedMenuItem::hide_others(app, Some("Boshqalarini yashirish"))?)
            .item(&PredefinedMenuItem::show_all(app, Some("Hammasini ko‘rsatish"))?)
            .separator()
            .item(&PredefinedMenuItem::quit(app, Some("Fazodan chiqish"))?)
            .build()?;

        let edit = SubmenuBuilder::new(app, "Tahrirlash")
            .item(&PredefinedMenuItem::undo(app, Some("Bekor qilish"))?)
            .item(&PredefinedMenuItem::redo(app, Some("Qaytarish"))?)
            .separator()
            .item(&PredefinedMenuItem::cut(app, Some("Kesib olish"))?)
            .item(&PredefinedMenuItem::copy(app, Some("Nusxa olish"))?)
            .item(&PredefinedMenuItem::paste(app, Some("Qo‘yish"))?)
            .item(&PredefinedMenuItem::select_all(app, Some("Hammasini belgilash"))?)
            .separator()
            // Present in our menu, AppKit does not add its English versions.
            .item(&PredefinedMenuItem::start_dictation(app, Some("Ovozli yozish…"))?)
            .item(&PredefinedMenuItem::emoji_and_symbols(app, Some("Emoji va belgilar"))?)
            .build()?;

        let view = SubmenuBuilder::new(app, "Ko‘rinish")
            .item(
                &MenuItemBuilder::with_id("reload", "Qayta yuklash")
                    .accelerator("CmdOrCtrl+R")
                    .build(app)?,
            )
            .separator()
            .item(
                &MenuItemBuilder::with_id("zoom_reset", "Asl o‘lcham")
                    .accelerator("CmdOrCtrl+0")
                    .build(app)?,
            )
            // Key equivalent «⌘+» is set natively below (muda cannot express "+").
            .item(&MenuItemBuilder::with_id("zoom_in", "Kattalashtirish").build(app)?)
            .item(
                &MenuItemBuilder::with_id("zoom_in_alt", TWIN)
                    .accelerator("CmdOrCtrl+=")
                    .build(app)?,
            )
            .item(
                &MenuItemBuilder::with_id("zoom_out", "Kichiklashtirish")
                    .accelerator("CmdOrCtrl+-")
                    .build(app)?,
            )
            .separator()
            .item(&PredefinedMenuItem::fullscreen(app, Some("To‘liq ekran"))?)
            .build()?;

        let window = SubmenuBuilder::new(app, "Oyna")
            .item(&PredefinedMenuItem::minimize(app, Some("Yig‘ish"))?)
            .item(&PredefinedMenuItem::maximize(app, Some("Masshtab"))?)
            .separator()
            .item(&PredefinedMenuItem::close_window(app, Some("Oynani yopish"))?)
            .separator()
            .item(&PredefinedMenuItem::bring_all_to_front(
                app,
                Some("Hammasini oldinga chiqarish"),
            )?)
            .build()?;
        window.set_as_windows_menu_for_nsapp()?;

        let menu = Menu::with_items(app, &[&app_menu, &edit, &view, &window])?;
        app.set_menu(menu)?;
        app.manage(AutostartItem(Mutex::new(Some(autostart))));
        app.on_menu_event(|app, event| on_menu(app, event.id().as_ref()));

        // «Kattalashtirish» answers ⌘+ (with or without Shift, as in Safari); its hidden twin ⌘=.
        crate::platform::set_menu_key_equivalent(app, "Ko‘rinish", "Kattalashtirish", "+");
        crate::platform::hide_menu_item_titled(app, "Ko‘rinish", TWIN);
        // AppKit's English «AutoFill» submenu (macOS 14+) has no Uzbek title: keep it out.
        crate::platform::hide_menu_item_titled(app, "Tahrirlash", "AutoFill");
        Ok(())
    }

    pub fn on_menu(app: &AppHandle, id: &str) {
        log::debug!("menu: {id}");
        match id {
            "check_update" => {
                let app = app.clone();
                tauri::async_runtime::spawn(async move {
                    updates::check(&app, updates::Origin::Menu).await;
                });
            }
            "autostart" => {
                let current = app.autolaunch().is_enabled().unwrap_or(false);
                bridge::set_autostart_state(app, !current);
            }
            "reload" => {
                // The focused window (a secondary one too), else the main window.
                let target = app
                    .webview_windows()
                    .into_values()
                    .find(|w| w.is_focused().unwrap_or(false))
                    .or_else(|| main_window(app));
                if let Some(window) = target {
                    let _ = window.reload();
                }
            }
            "zoom_in" | "zoom_in_alt" => zoom(app, "zoom_in"),
            "zoom_out" | "zoom_reset" => zoom(app, id),
            _ => {}
        }
    }

    pub fn zoom(app: &AppHandle, id: &str) {
        let current = settings::get(app).zoom;
        let next = match id {
            "zoom_in" => ZOOM_STEPS
                .iter()
                .copied()
                .find(|z| *z > current + 0.001)
                .unwrap_or(current),
            "zoom_out" => ZOOM_STEPS
                .iter()
                .rev()
                .copied()
                .find(|z| *z < current - 0.001)
                .unwrap_or(current),
            _ => 1.0,
        };
        settings::update(app, |s| s.zoom = next);
        apply_zoom(app);
    }

    pub fn apply_zoom(app: &AppHandle) {
        let zoom = settings::get(app).zoom;
        for (_, window) in app.webview_windows() {
            let _ = window.set_zoom(zoom);
        }
    }

    pub fn sync_autostart(app: &AppHandle, on: bool) {
        if let Some(state) = app.try_state::<AutostartItem>() {
            if let Some(item) = state.0.lock().unwrap().as_ref() {
                let _ = item.set_checked(on);
            }
        }
    }
}

pub fn install(app: &AppHandle) -> tauri::Result<()> {
    #[cfg(target_os = "macos")]
    return mac::install(app);
    #[cfg(not(target_os = "macos"))]
    {
        let _ = app;
        Ok(())
    }
}

/// Runs a menu command by id (the selftest uses it; menus call it on click).
#[cfg(all(target_os = "macos", feature = "selftest"))]
pub fn run_menu_command(app: &AppHandle, id: &str) {
    mac::on_menu(app, id);
}

pub fn sync_autostart(app: &AppHandle, on: bool) {
    #[cfg(target_os = "macos")]
    mac::sync_autostart(app, on);
    #[cfg(not(target_os = "macos"))]
    let _ = (app, on);
}
