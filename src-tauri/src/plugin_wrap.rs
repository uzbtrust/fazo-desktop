//! Registers a plugin without the JavaScript it would inject into every page.
//!
//! The notification and dialog plugins add polyfills (`window.Notification`, `alert`, `confirm`)
//! to every webview, including the remote Fazo site, where their IPC calls are not permitted.
//! The shell only uses their Rust APIs, so the scripts are dropped.

use tauri::{
    ipc::Invoke,
    plugin::Plugin,
    webview::PageLoadPayload,
    AppHandle, RunEvent, Runtime, Url, Webview, Window,
};

pub struct WithoutScript<P>(pub P);

impl<R: Runtime, P: Plugin<R>> Plugin<R> for WithoutScript<P> {
    fn name(&self) -> &'static str {
        self.0.name()
    }

    fn initialize(
        &mut self,
        app: &AppHandle<R>,
        config: serde_json::Value,
    ) -> Result<(), Box<dyn std::error::Error>> {
        self.0.initialize(app, config)
    }

    // `initialization_script_2` keeps its default, which reads this one.
    fn initialization_script(&self) -> Option<String> {
        None
    }

    fn window_created(&mut self, window: Window<R>) {
        self.0.window_created(window)
    }

    fn webview_created(&mut self, webview: Webview<R>) {
        self.0.webview_created(webview)
    }

    fn on_navigation(&mut self, webview: &Webview<R>, url: &Url) -> bool {
        self.0.on_navigation(webview, url)
    }

    fn on_page_load(&mut self, webview: &Webview<R>, payload: &PageLoadPayload<'_>) {
        self.0.on_page_load(webview, payload)
    }

    fn on_event(&mut self, app: &AppHandle<R>, event: &RunEvent) {
        self.0.on_event(app, event)
    }

    fn extend_api(&mut self, invoke: Invoke<R>) -> bool {
        self.0.extend_api(invoke)
    }
}
