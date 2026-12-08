fn main() {
    // App commands get generated `allow-<command>` permissions; only the capability in
    // capabilities/fazo-remote.json grants them, to the Fazo origin in the main window.
    tauri_build::try_build(tauri_build::Attributes::new().app_manifest(
        tauri_build::AppManifest::new().commands(&[
            "desktop_state",
            "badge",
            "notify",
            "theme",
            "autostart",
            "set_autostart",
            "check_update",
        ]),
    ))
    .expect("failed to run tauri-build");
}
