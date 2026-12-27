//! What a person needs to report a problem or to know where their data is: versions, the folders Dream Command writes to
//! and how big they are, and a file with the recent log they can send. Nothing leaves the computer by itself.

use serde::Serialize;
use std::path::{Path, PathBuf};
use tauri::Manager;

/// The file the log is written to inside the log folder (the plugin adds `.log`).
pub const LOG_NAME: &str = "dream-command";
/// How much of the end of the log goes into an exported bundle.
const BUNDLE_LOG_BYTES: usize = 200_000;
/// Folders deeper or fuller than this are counted as far as this and no further, so a huge folder cannot stall the window.
const SIZE_FILE_LIMIT: usize = 50_000;

#[derive(Serialize)]
pub struct Place {
    pub name: String,
    pub path: String,
    pub bytes: u64,
    pub exists: bool,
}

#[derive(Serialize)]
pub struct Report {
    pub app_version: String,
    pub os: String,
    pub arch: String,
    pub places: Vec<Place>,
}

/// The last `max` bytes of `text`, starting at a whole line so the first line is not cut in half.
pub fn tail(text: &str, max: usize) -> &str {
    if text.len() <= max {
        return text;
    }
    let mut start = text.len() - max;
    while !text.is_char_boundary(start) {
        start += 1;
    }
    match text[start..].find('\n') {
        Some(newline) => &text[start + newline + 1..],
        None => &text[start..],
    }
}

fn folder_bytes(path: &Path) -> u64 {
    let mut total = 0u64;
    let mut seen = 0usize;
    let mut pending = vec![path.to_path_buf()];
    while let Some(dir) = pending.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else { continue };
        for entry in entries.flatten() {
            seen += 1;
            if seen > SIZE_FILE_LIMIT {
                return total;
            }
            let Ok(meta) = entry.metadata() else { continue };
            if meta.is_dir() {
                pending.push(entry.path());
            } else {
                total += meta.len();
            }
        }
    }
    total
}

fn place(name: &str, path: PathBuf) -> Place {
    let exists = path.exists();
    let bytes = if exists { if path.is_dir() { folder_bytes(&path) } else { std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0) } } else { 0 };
    Place { name: name.to_string(), path: path.to_string_lossy().into_owned(), bytes, exists }
}

fn places(app: &tauri::AppHandle) -> Vec<Place> {
    let mut out = Vec::new();
    if let Ok(dir) = app.path().app_data_dir() {
        out.push(place("Sessions and their history", dir.join("sessions")));
        out.push(place("Hand-offs between agents", dir.join("handoffs")));
        out.push(place("Everything else Dream Command keeps (settings, agents, connections)", dir));
    }
    if let Ok(dir) = app.path().app_log_dir() {
        out.push(place("Log", dir));
    }
    out
}

fn report(app: &tauri::AppHandle) -> Report {
    Report { app_version: app.package_info().version.to_string(), os: std::env::consts::OS.to_string(), arch: std::env::consts::ARCH.to_string(), places: places(app) }
}

#[tauri::command]
pub async fn diagnostics_report(app: tauri::AppHandle) -> Result<Report, String> {
    tauri::async_runtime::spawn_blocking(move || report(&app)).await.map_err(|e| e.to_string())
}

fn bundle_text(report: &Report, log: &str) -> String {
    let mut text = format!("Dream Command {} on {} {}\n\n", report.app_version, report.os, report.arch);
    for item in &report.places {
        text.push_str(&format!("{}: {} ({} bytes{})\n", item.name, item.path, item.bytes, if item.exists { "" } else { ", not created yet" }));
    }
    text.push_str("\n--- end of the log ---\n");
    text.push_str(tail(log, BUNDLE_LOG_BYTES));
    text
}

/// Asks where to save, then writes the report and the end of the log there. None when the owner closed the dialog.
#[tauri::command]
pub async fn diagnostics_export(app: tauri::AppHandle) -> Result<Option<String>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let Some(target) = rfd::FileDialog::new().set_title("Save the diagnostics").set_file_name("dream-command-diagnostics.txt").save_file() else { return Ok(None) };
        let log = app.path().app_log_dir().ok().map(|dir| dir.join(format!("{LOG_NAME}.log"))).and_then(|path| std::fs::read(path).ok()).map(|bytes| String::from_utf8_lossy(&bytes).into_owned()).unwrap_or_default();
        std::fs::write(&target, bundle_text(&report(&app), &log)).map_err(|e| e.to_string())?;
        Ok(Some(target.to_string_lossy().into_owned()))
    })
    .await
    .map_err(|e| e.to_string())?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_end_of_a_long_log_starts_on_a_whole_line_and_never_splits_a_character() {
        let log = "first line\nsecond line\nthird line\n";
        assert_eq!(tail(log, 1000), log);
        assert_eq!(tail(log, 16), "third line\n");
        let accented = "é".repeat(20);
        assert!(tail(&accented, 7).chars().all(|c| c == 'é'));
    }

    #[test]
    fn a_folder_is_counted_through_its_subfolders_and_a_missing_one_is_zero() {
        let dir = std::env::temp_dir().join(format!("dream-cmd-diag-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("a")).unwrap();
        std::fs::write(dir.join("one"), [0u8; 10]).unwrap();
        std::fs::write(dir.join("a").join("two"), [0u8; 5]).unwrap();
        assert_eq!(folder_bytes(&dir), 15);
        let missing = place("x", dir.join("nope"));
        assert!(!missing.exists && missing.bytes == 0);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
