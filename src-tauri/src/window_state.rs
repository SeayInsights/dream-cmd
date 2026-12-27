//! Where the window was and how big, kept in the app's own data folder so the next start opens it there.
//! The window has no permission to do this itself; the Rust side reads and writes one small file.

use serde::{Deserialize, Serialize};
use std::path::Path;

const FILE: &str = "window.json";
/// A window smaller than this was not one the owner chose.
const MIN_WIDTH: u32 = 480;
const MIN_HEIGHT: u32 = 320;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

/// The last ordinary (not maximized) window rectangle, and whether the window was maximized when it closed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Saved {
    pub rect: Rect,
    pub maximized: bool,
}

/// What to keep when the window closes. A maximized window keeps the rectangle it had before, so un-maximizing it later
/// does not give back a window the size of the screen.
pub fn record(previous: Option<Saved>, now: Rect, maximized: bool) -> Saved {
    match (maximized, previous) {
        (true, Some(before)) => Saved { rect: before.rect, maximized: true },
        _ => Saved { rect: now, maximized },
    }
}

/// Whether a saved rectangle can be shown as it is: a sensible size, and enough of its title bar on a monitor that is
/// connected now (a monitor unplugged since would leave the window out of reach).
pub fn usable(saved: &Saved, monitors: &[Rect]) -> bool {
    let r = saved.rect;
    if r.width < MIN_WIDTH || r.height < MIN_HEIGHT {
        return false;
    }
    let (left, top, right, bottom) = (r.x as i64, r.y as i64, r.x as i64 + r.width as i64, r.y as i64 + 40);
    monitors.iter().any(|m| {
        let (ml, mt, mr, mb) = (m.x as i64, m.y as i64, m.x as i64 + m.width as i64, m.y as i64 + m.height as i64);
        right.min(mr) - left.max(ml) >= 100 && bottom.min(mb) - top.max(mt) >= 40
    })
}

pub fn load(dir: &Path) -> Option<Saved> {
    serde_json::from_str(&std::fs::read_to_string(dir.join(FILE)).ok()?).ok()
}

pub fn store(dir: &Path, saved: &Saved) {
    if std::fs::create_dir_all(dir).is_err() {
        return;
    }
    if let Ok(text) = serde_json::to_string(saved) {
        let _ = std::fs::write(dir.join(FILE), text);
    }
}

fn area(position: &tauri::PhysicalPosition<i32>, size: &tauri::PhysicalSize<u32>) -> Rect {
    Rect { x: position.x, y: position.y, width: size.width, height: size.height }
}

/// Puts the window where it was. Anything that does not fit the monitors now leaves the window as the config made it.
pub fn restore(window: &tauri::WebviewWindow, dir: &Path) {
    let Some(saved) = load(dir) else { return };
    let monitors: Vec<Rect> = window.available_monitors().unwrap_or_default().iter().map(|m| area(m.position(), m.size())).collect();
    if !usable(&saved, &monitors) {
        return;
    }
    let _ = window.set_size(tauri::PhysicalSize::new(saved.rect.width, saved.rect.height));
    let _ = window.set_position(tauri::PhysicalPosition::new(saved.rect.x, saved.rect.y));
    if saved.maximized {
        let _ = window.maximize();
    }
}

/// Remembers the window as it is now. A minimized window has no real rectangle, so it is left alone.
pub fn remember(window: &tauri::Window, dir: &Path) {
    if window.is_minimized().unwrap_or(false) {
        return;
    }
    let (Ok(position), Ok(size)) = (window.outer_position(), window.outer_size()) else { return };
    let maximized = window.is_maximized().unwrap_or(false);
    store(dir, &record(load(dir), area(&position, &size), maximized));
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCREEN: Rect = Rect { x: 0, y: 0, width: 1920, height: 1080 };
    const WINDOW: Rect = Rect { x: 100, y: 80, width: 1280, height: 800 };

    #[test]
    fn what_is_stored_is_read_back_and_a_damaged_file_reads_as_nothing() {
        let dir = std::env::temp_dir().join(format!("dream-cmd-window-{}", std::process::id()));
        let saved = Saved { rect: WINDOW, maximized: true };
        store(&dir, &saved);
        assert_eq!(load(&dir), Some(saved));
        std::fs::write(dir.join(FILE), "{ not json").unwrap();
        assert_eq!(load(&dir), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_window_on_a_monitor_that_is_gone_or_far_too_small_is_not_restored() {
        let ok = Saved { rect: WINDOW, maximized: false };
        assert!(usable(&ok, &[SCREEN]));
        let on_second = Saved { rect: Rect { x: 2200, ..WINDOW }, maximized: false };
        assert!(!usable(&on_second, &[SCREEN]), "the second monitor was unplugged");
        assert!(usable(&on_second, &[SCREEN, Rect { x: 1920, y: 0, width: 1920, height: 1080 }]));
        let above = Saved { rect: Rect { y: -900, ..WINDOW }, maximized: false };
        assert!(!usable(&above, &[SCREEN]), "the title bar would be off the top");
        assert!(!usable(&Saved { rect: Rect { width: 50, height: 50, ..WINDOW }, maximized: false }, &[SCREEN]));
    }

    #[test]
    fn closing_maximized_keeps_the_ordinary_size_from_before() {
        let before = Saved { rect: WINDOW, maximized: false };
        let screen_sized = Rect { x: 0, y: 0, width: 1920, height: 1040 };
        assert_eq!(record(Some(before), screen_sized, true), Saved { rect: WINDOW, maximized: true });
        assert_eq!(record(None, screen_sized, true), Saved { rect: screen_sized, maximized: true }, "nothing earlier to keep");
        assert_eq!(record(Some(before), screen_sized, false), Saved { rect: screen_sized, maximized: false });
    }
}
