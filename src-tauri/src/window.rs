//! The main window's size and position between launches, "Start maximized" and F11 (0.3.0).
//!
//! The state is an internal setting (`window_state`, JSON) in the library database, so dev
//! builds keep it in `dev-data` and nothing is written outside the data folder. Size is in
//! logical pixels (survives scale changes), position in physical pixels (monitor coordinates).
//!
//! Wayland (KDE Plasma's default) doesn't let apps place their own windows: the compositor
//! decides, and apps can't read their position either. There only the size and the maximized
//! state are restored; the position is neither saved nor applied.

use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, LogicalSize, Manager, PhysicalPosition, WebviewWindow};

use crate::commands::AppState;
use crate::db::settings;
use crate::error::{AppError, AppResult};

pub const STATE_KEY: &str = "window_state";
pub const START_MAXIMIZED: &str = "start_maximized";
/// Saved this long after the last resize or move (they come in bursts while dragging).
const SAVE_DELAY: Duration = Duration::from_millis(500);
/// tauri.conf.json's minimum window size.
pub const MIN_SIZE: (f64, f64) = (900.0, 600.0);

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct SavedState {
    /// Logical size of the window's content when it was last neither maximized nor fullscreen.
    pub w: f64,
    pub h: f64,
    /// Physical position of the window's outer top-left corner; None on Wayland.
    #[serde(default)]
    pub x: Option<i32>,
    #[serde(default)]
    pub y: Option<i32>,
    #[serde(default)]
    pub maximized: bool,
}

/// A monitor's physical work area and scale factor.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Monitor {
    pub x: i32,
    pub y: i32,
    pub w: u32,
    pub h: u32,
    pub scale: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Plan {
    pub size: Option<(f64, f64)>,
    pub position: Option<(i32, i32)>,
    pub maximize: bool,
}

/// What to apply at startup. The size is clamped between the minimum size and the largest
/// monitor (in logical pixels); the position is used only if at least 100×50 physical pixels
/// of the window's top part lie on a monitor, so it can always be grabbed.
pub fn plan(saved: Option<SavedState>, start_maximized: bool, monitors: &[Monitor], wayland: bool) -> Plan {
    let mut out = Plan { size: None, position: None, maximize: start_maximized };
    let Some(s) = saved else { return out };
    out.maximize |= s.maximized;
    if !(s.w.is_finite() && s.h.is_finite()) || s.w <= 0.0 || s.h <= 0.0 {
        return out;
    }
    let (max_w, max_h) = monitors
        .iter()
        .map(|m| (m.w as f64 / m.scale, m.h as f64 / m.scale))
        .fold((0.0f64, 0.0f64), |a, b| (a.0.max(b.0), a.1.max(b.1)));
    let clamp = |v: f64, min: f64, max: f64| if max > min { v.clamp(min, max) } else { v.max(min) };
    let size = (clamp(s.w, MIN_SIZE.0, max_w), clamp(s.h, MIN_SIZE.1, max_h));
    out.size = Some(size);
    if wayland {
        return out;
    }
    if let (Some(x), Some(y)) = (s.x, s.y) {
        let visible = monitors.iter().any(|m| {
            let (mx2, my2) = (m.x + m.w as i32, m.y + m.h as i32);
            let ix = (x + 100).min(mx2) - x.max(m.x);
            let iy = (y + 50).min(my2) - y.max(m.y);
            ix >= 100 && iy >= 50
        });
        if visible {
            out.position = Some((x, y));
        }
    }
    out
}

/// Whether the window runs on Wayland (GTK picks Wayland when WAYLAND_DISPLAY is set, unless
/// GDK_BACKEND says otherwise).
pub fn is_wayland() -> bool {
    if !cfg!(target_os = "linux") {
        return false;
    }
    let backend = std::env::var("GDK_BACKEND").unwrap_or_default();
    if backend.starts_with("x11") {
        return false;
    }
    std::env::var_os("WAYLAND_DISPLAY").is_some_and(|v| !v.is_empty())
}

fn monitors(window: &WebviewWindow) -> Vec<Monitor> {
    window
        .available_monitors()
        .unwrap_or_default()
        .into_iter()
        .map(|m| {
            let area = m.work_area();
            Monitor { x: area.position.x, y: area.position.y, w: area.size.width, h: area.size.height, scale: m.scale_factor() }
        })
        .collect()
}

/// Runs `f` on the library database. With `wait` false it gives up at once (`None`) while
/// another thread holds the database: the main thread's window events must never wait for a
/// long import or restore (the window would stop responding).
fn with_db<T>(app: &AppHandle, wait: bool, f: impl FnOnce(&mut rusqlite::Connection) -> AppResult<T>) -> Option<AppResult<T>> {
    let state = app.state::<AppState>();
    if wait {
        Some(state.db.with(f))
    } else {
        state.db.try_with(f)
    }
}

fn read_saved(app: &AppHandle, wait: bool) -> Option<(Option<SavedState>, bool)> {
    let all = with_db(app, wait, |c| settings::all(c))?.unwrap_or_default();
    let saved = all.get(STATE_KEY).and_then(|j| serde_json::from_str(j).ok());
    Some((saved, all.get(START_MAXIMIZED).is_some_and(|v| v == "true")))
}

/// Applies the saved size/position and maximized state to the (still hidden) main window.
pub fn restore(window: &WebviewWindow) {
    let (saved, start_maximized) = read_saved(window.app_handle(), true).unwrap_or_default();
    let p = plan(saved, start_maximized, &monitors(window), is_wayland());
    if let Some((w, h)) = p.size {
        let _ = window.set_size(LogicalSize::new(w, h));
    }
    if let Some((x, y)) = p.position {
        let _ = window.set_position(PhysicalPosition::new(x, y));
    }
    if p.maximize {
        let _ = window.maximize();
    }
}

/// Saves the window's current state (keeping the last normal size while maximized). Called
/// from window events on the main thread (close, hide to tray, Quit), so it never waits: while
/// the library is busy (an import or restore) the state isn't saved this time.
pub fn save_now(window: &WebviewWindow) {
    save(window, false);
}

fn save(window: &WebviewWindow, wait: bool) {
    let minimized = window.is_minimized().unwrap_or(false);
    let fullscreen = window.is_fullscreen().unwrap_or(false);
    if minimized || fullscreen || !window.is_visible().unwrap_or(false) {
        return;
    }
    let maximized = window.is_maximized().unwrap_or(false);
    let Some((old, _)) = read_saved(window.app_handle(), wait) else {
        eprintln!("[choumai] window state not saved: the library is busy");
        return;
    };
    let mut next = old.unwrap_or(SavedState { w: 0.0, h: 0.0, x: None, y: None, maximized });
    next.maximized = maximized;
    if !maximized {
        if let Ok(size) = window.inner_size() {
            let logical = size.to_logical::<f64>(window.scale_factor().unwrap_or(1.0));
            next.w = logical.width.round();
            next.h = logical.height.round();
        }
        if !is_wayland() {
            if let Ok(pos) = window.outer_position() {
                next.x = Some(pos.x);
                next.y = Some(pos.y);
            }
        } else {
            next.x = None;
            next.y = None;
        }
    }
    if next.w <= 0.0 || old == Some(next) {
        return;
    }
    let Ok(json) = serde_json::to_string(&next) else { return };
    match with_db(window.app_handle(), wait, |c| settings::set_internal(c, STATE_KEY, Some(&json))) {
        None => eprintln!("[choumai] window state not saved: the library is busy"),
        Some(Err(e)) => eprintln!("[choumai] can't save the window size: {e}"),
        Some(Ok(_)) => {}
    }
}

/// Debounces saving: each resize/move bumps the generation, and only the last one saves.
#[derive(Default)]
pub struct Saver {
    generation: AtomicU64,
}

pub fn schedule_save(window: &WebviewWindow) {
    let saver = window.app_handle().state::<Saver>();
    let mine = saver.generation.fetch_add(1, Ordering::SeqCst) + 1;
    let window = window.clone();
    std::thread::spawn(move || {
        std::thread::sleep(SAVE_DELAY);
        // Its own thread: it may wait for the database.
        if window.app_handle().state::<Saver>().generation.load(Ordering::SeqCst) == mine {
            save(&window, true);
        }
    });
}

/// F11: toggles fullscreen (the frontend's key handler calls this).
#[tauri::command]
pub fn toggle_fullscreen(window: WebviewWindow) -> AppResult<bool> {
    let next = !window.is_fullscreen().map_err(|e| AppError::msg(e.to_string()))?;
    window.set_fullscreen(next).map_err(|e| AppError::msg(e.to_string()))?;
    Ok(next)
}

#[cfg(test)]
mod tests {
    use super::*;

    const FHD: Monitor = Monitor { x: 0, y: 0, w: 1920, h: 1040, scale: 1.0 };
    const HIDPI_RIGHT: Monitor = Monitor { x: 1920, y: 0, w: 3840, h: 2100, scale: 2.0 };

    fn saved(w: f64, h: f64, pos: Option<(i32, i32)>, maximized: bool) -> Option<SavedState> {
        Some(SavedState { w, h, x: pos.map(|p| p.0), y: pos.map(|p| p.1), maximized })
    }

    #[test]
    fn nothing_saved_keeps_the_defaults() {
        assert_eq!(plan(None, false, &[FHD], false), Plan { size: None, position: None, maximize: false });
        assert_eq!(plan(None, true, &[FHD], false), Plan { size: None, position: None, maximize: true });
    }

    #[test]
    fn size_and_position_come_back_on_x11() {
        let p = plan(saved(1400.0, 900.0, Some((200, 80)), false), false, &[FHD], false);
        assert_eq!(p, Plan { size: Some((1400.0, 900.0)), position: Some((200, 80)), maximize: false });
        // Maximized last time, or Start maximized: maximize (the normal size is kept for later).
        assert!(plan(saved(1400.0, 900.0, None, true), false, &[FHD], false).maximize);
        assert!(plan(saved(1400.0, 900.0, None, false), true, &[FHD], false).maximize);
    }

    #[test]
    fn size_is_clamped_to_the_minimum_and_the_largest_monitor() {
        let p = plan(saved(500.0, 300.0, None, false), false, &[FHD], false);
        assert_eq!(p.size, Some(MIN_SIZE));
        let p = plan(saved(5000.0, 4000.0, None, false), false, &[FHD], false);
        assert_eq!(p.size, Some((1920.0, 1040.0)));
        // A 4K monitor at 200% is 1920×1050 logical: the largest wins.
        let p = plan(saved(5000.0, 4000.0, None, false), false, &[FHD, HIDPI_RIGHT], false);
        assert_eq!(p.size, Some((1920.0, 1050.0)));
        assert_eq!(plan(saved(f64::NAN, 900.0, None, false), false, &[FHD], false).size, None);
    }

    #[test]
    fn off_screen_positions_are_dropped() {
        // Its monitor was unplugged.
        assert_eq!(plan(saved(1400.0, 900.0, Some((2500, 100)), false), false, &[FHD], false).position, None);
        assert_eq!(plan(saved(1400.0, 900.0, Some((2500, 100)), false), false, &[FHD, HIDPI_RIGHT], false).position, Some((2500, 100)));
        // Only a sliver visible at the right edge.
        assert_eq!(plan(saved(1400.0, 900.0, Some((1880, 100)), false), false, &[FHD], false).position, None);
        // Title bar above the screen.
        assert_eq!(plan(saved(1400.0, 900.0, Some((100, -40)), false), false, &[FHD], false).position, None);
    }

    #[test]
    fn wayland_restores_size_but_never_position() {
        let p = plan(saved(1400.0, 900.0, Some((200, 80)), true), false, &[FHD], true);
        assert_eq!(p, Plan { size: Some((1400.0, 900.0)), position: None, maximize: true });
    }

    #[test]
    fn saved_state_reads_older_and_partial_json() {
        let s: SavedState = serde_json::from_str(r#"{"w":1320,"h":840}"#).unwrap();
        assert_eq!(s, SavedState { w: 1320.0, h: 840.0, x: None, y: None, maximized: false });
    }
}
