//! Small persisted preferences of the shell itself (page zoom).
//! Only the macOS menu zooms through the shell; on Windows WebView2 zooms by itself.
#![cfg_attr(not(target_os = "macos"), allow(dead_code))]

use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub zoom: f64,
}

impl Default for Settings {
    fn default() -> Self {
        Self { zoom: 1.0 }
    }
}

pub struct SettingsState(pub Mutex<Settings>);

fn path(app: &AppHandle) -> Option<std::path::PathBuf> {
    app.path().app_config_dir().ok().map(|d| d.join("settings.json"))
}

pub fn load(app: &AppHandle) {
    let settings = path(app)
        .and_then(|p| std::fs::read(p).ok())
        .and_then(|bytes| serde_json::from_slice::<Settings>(&bytes).ok())
        .map(|mut s| {
            if !s.zoom.is_finite() || !(0.25..=5.0).contains(&s.zoom) {
                s.zoom = 1.0;
            }
            s
        })
        .unwrap_or_default();
    app.manage(SettingsState(Mutex::new(settings)));
}

pub fn get(app: &AppHandle) -> Settings {
    app.state::<SettingsState>().0.lock().unwrap().clone()
}

pub fn update(app: &AppHandle, f: impl FnOnce(&mut Settings)) {
    let snapshot = {
        let state = app.state::<SettingsState>();
        let mut settings = state.0.lock().unwrap();
        f(&mut settings);
        settings.clone()
    };
    if let Some(path) = path(app) {
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        if let Ok(json) = serde_json::to_vec_pretty(&snapshot) {
            if let Err(err) = std::fs::write(&path, json) {
                log::warn!("could not save settings: {err}");
            }
        }
    }
}
