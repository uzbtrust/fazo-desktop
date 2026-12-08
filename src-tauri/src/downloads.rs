//! Files downloaded from the site (`Content-Disposition: attachment`, `<a download>`) go to the
//! user's Downloads folder under a unique name and are revealed in Finder / Explorer.

use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use tauri::webview::DownloadEvent;
use tauri::{AppHandle, Manager, Url, Webview};
use tauri_plugin_opener::OpenerExt as _;

use crate::navigation;

#[derive(Default)]
pub struct Downloads {
    /// Destination per download URL (macOS does not report it when the download finishes).
    pending: Mutex<HashMap<String, VecDeque<PathBuf>>>,
    /// Windows with a download in progress.
    active: Mutex<HashMap<String, usize>>,
}

pub fn busy(app: &AppHandle, label: &str) -> bool {
    app.state::<Downloads>()
        .active
        .lock()
        .unwrap()
        .get(label)
        .copied()
        .unwrap_or(0)
        > 0
}

pub fn handle(app: &AppHandle, webview: &Webview, event: DownloadEvent<'_>) -> bool {
    let state = app.state::<Downloads>();
    match event {
        DownloadEvent::Requested { url, destination } => {
            if !allowed_source(app, &url) {
                log::warn!("download refused ({})", url.scheme());
                return false;
            }
            let dir = app
                .path()
                .download_dir()
                .ok()
                .or_else(|| destination.parent().map(Path::to_path_buf))
                .unwrap_or_else(std::env::temp_dir);
            let name = destination
                .file_name()
                .and_then(|n| n.to_str())
                .map(sanitize)
                .filter(|n| !n.is_empty())
                .unwrap_or_else(|| "fayl".to_owned());
            let path = unique_path(&dir, &name);
            log::info!("download started");
            log::debug!("download destination: {}", path.display());
            *destination = path.clone();
            state
                .pending
                .lock()
                .unwrap()
                .entry(url.to_string())
                .or_default()
                .push_back(path);
            *state
                .active
                .lock()
                .unwrap()
                .entry(webview.label().to_owned())
                .or_default() += 1;
            true
        }
        DownloadEvent::Finished { url, path, success } => {
            let remembered = state
                .pending
                .lock()
                .unwrap()
                .get_mut(url.as_str())
                .and_then(VecDeque::pop_front);
            let path = path.or(remembered);
            {
                let mut active = state.active.lock().unwrap();
                if let Some(n) = active.get_mut(webview.label()) {
                    *n = n.saturating_sub(1);
                }
            }
            match (success, path) {
                (true, Some(path)) => {
                    log::info!("download finished");
                    log::debug!("download saved to {}", path.display());
                    crate::platform::announce_download(&path);
                    if let Err(err) = app.opener().reveal_item_in_dir(&path) {
                        log::warn!("could not reveal download: {err}");
                    }
                }
                (true, None) => log::info!("download finished (path unknown)"),
                (false, _) => log::warn!("download failed"),
            }
            // A secondary window that only served this download has nothing to show: close it.
            let label = webview.label().to_owned();
            if label != crate::MAIN && !navigation::was_shown(app, &label) && !busy(app, &label) {
                if let Some(window) = app.get_webview_window(&label) {
                    let _ = window.close();
                }
            }
            true
        }
        _ => true,
    }
}

fn allowed_source(app: &AppHandle, url: &Url) -> bool {
    match url.scheme() {
        "blob" | "data" => true,
        _ => app.state::<crate::Shell>().is_fazo(url),
    }
}

/// Keeps the file name only: no directories, no characters Windows or macOS reject.
fn sanitize(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '_',
            c if c.is_control() => '_',
            c => c,
        })
        .collect();
    let trimmed = cleaned.trim().trim_matches('.').trim();
    let mut out: String = trimmed.chars().take(180).collect();
    // Reserved device names on Windows.
    let stem = out.split('.').next().unwrap_or("").to_ascii_uppercase();
    if matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || (stem.len() == 4
            && (stem.starts_with("COM") || stem.starts_with("LPT"))
            && stem.as_bytes()[3].is_ascii_digit())
    {
        out.insert(0, '_');
    }
    out
}

/// `name.ext`, `name (1).ext`, `name (2).ext`, … — the first that does not exist yet.
fn unique_path(dir: &Path, name: &str) -> PathBuf {
    let candidate = dir.join(name);
    if !candidate.exists() {
        return candidate;
    }
    let (stem, ext) = split_name(name);
    for n in 1..10_000 {
        let candidate = dir.join(format!("{stem} ({n}){ext}"));
        if !candidate.exists() {
            return candidate;
        }
    }
    dir.join(format!("{stem} ({}){ext}", std::process::id()))
}

fn split_name(name: &str) -> (&str, &str) {
    for double in [".tar.gz", ".tar.bz2", ".tar.xz"] {
        if name.len() > double.len() && name.to_ascii_lowercase().ends_with(double) {
            let at = name.len() - double.len();
            return (&name[..at], &name[at..]);
        }
    }
    match name.rfind('.') {
        Some(0) | None => (name, ""),
        Some(at) => (&name[..at], &name[at..]),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_extensions() {
        assert_eq!(split_name("hisobot.pdf"), ("hisobot", ".pdf"));
        assert_eq!(split_name("a.b.c.docx"), ("a.b.c", ".docx"));
        assert_eq!(split_name("arxiv.tar.gz"), ("arxiv", ".tar.gz"));
        assert_eq!(split_name("README"), ("README", ""));
        assert_eq!(split_name(".env"), (".env", ""));
    }

    #[test]
    fn sanitizes_names() {
        assert_eq!(sanitize("../../etc/passwd"), "_.._etc_passwd");
        assert_eq!(sanitize("a:b?.txt"), "a_b_.txt");
        assert_eq!(sanitize("CON.txt"), "_CON.txt");
        assert_eq!(sanitize("  hisobot.pdf "), "hisobot.pdf");
    }

    #[test]
    fn numbers_duplicates() {
        let dir = std::env::temp_dir().join(format!("fazo-dl-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let first = unique_path(&dir, "fayl.pdf");
        assert_eq!(first.file_name().unwrap(), "fayl.pdf");
        std::fs::write(&first, b"x").unwrap();
        let second = unique_path(&dir, "fayl.pdf");
        assert_eq!(second.file_name().unwrap(), "fayl (1).pdf");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
