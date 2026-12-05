//! The optional system tray icon (0.3.0, off by default): Open, Continue playing ▸, Quit.
//!
//! With `tray_close` (default on), closing the window hides it to the tray; with
//! `tray_minimize`, minimizing does too (X11 and Windows only: Wayland never tells an app
//! that it was minimized). Playtime tracking doesn't depend on the window: the tracker thread
//! and the session hosts keep running while it's hidden.
//!
//! On Linux the icon goes through libayatana-appindicator (loaded at runtime). If it's missing,
//! creating the tray fails (the library loader panics; that's caught) and Settings says what to
//! install; closing the window then quits as usual, so the window can never get lost.

use std::sync::Mutex;

use serde::Serialize;
use tauri::menu::{Menu, MenuBuilder, MenuItem, SubmenuBuilder};
use tauri::tray::{MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Listener, Manager};

use crate::commands::AppState;
use crate::db::{games, sessions, settings};
use crate::error::{AppError, AppResult};

pub const ENABLED: &str = "tray_enabled";
pub const CLOSE: &str = "tray_close";
pub const MINIMIZE: &str = "tray_minimize";
const TRAY_ID: &str = "choumai";
const RECENT: i64 = 8;
/// Frontend events: open a game's modal (Continue playing entry without an install), and a toast.
pub const OPEN_GAME_EVENT: &str = "tray-open-game";
pub const TOAST_EVENT: &str = "tray-toast";
/// Shown in Settings when the tray library is missing (Fedora; Debian/Ubuntu: libayatana-appindicator3-1).
pub const MISSING_HINT: &str = "sudo dnf install libayatana-appindicator-gtk3";

#[derive(Default)]
pub struct Tray {
    icon: Mutex<Option<TrayIcon>>,
    error: Mutex<Option<String>>,
    /// The last settings and Continue playing entries read from the library. The main thread
    /// (window events, menu building) never waits for the database: while it's busy (e.g. an
    /// import) these last known values are used.
    cache: Mutex<Cache>,
}

#[derive(Default)]
struct Cache {
    settings: std::collections::BTreeMap<String, String>,
    entries: Vec<(String, String, bool)>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TrayStatus {
    /// The tray icon exists right now.
    pub active: bool,
    /// Why it couldn't be created, if it failed.
    pub error: Option<String>,
    /// Minimize-to-tray can't work here (Wayland).
    pub minimize_unsupported: bool,
}

/// Called from window events on the main thread: never waits for the database.
fn setting(app: &AppHandle, key: &str, default: bool) -> bool {
    let tray = app.state::<Tray>();
    if let Some(Ok(all)) = app.state::<AppState>().db.try_with(|c| settings::all(c)) {
        tray.cache.lock().unwrap_or_else(|e| e.into_inner()).settings = all;
    }
    let cache = tray.cache.lock().unwrap_or_else(|e| e.into_inner());
    cache.settings.get(key).map(|v| v == "true").unwrap_or(default)
}

/// Reads the settings and Continue playing entries into the cache. `wait` false (main
/// thread): gives up at once while the database is busy and keeps the last values.
fn load(app: &AppHandle, wait: bool) {
    let read = |c: &mut rusqlite::Connection| {
        let all = settings::all(c)?;
        let hide_blacklisted = all.get("hide_blacklisted").map(|v| v != "false").unwrap_or(true);
        let entries = recent_entries(c, hide_blacklisted)?;
        Ok((all, entries))
    };
    let db = &app.state::<AppState>().db;
    let result = if wait { Some(db.with(read)) } else { db.try_with(read) };
    match result {
        Some(Ok((settings, entries))) => {
            *app.state::<Tray>().cache.lock().unwrap_or_else(|e| e.into_inner()) = Cache { settings, entries };
        }
        Some(Err(e)) => eprintln!("[choumai] can't read the tray menu entries: {e}"),
        None => {}
    }
}

pub fn is_active(app: &AppHandle) -> bool {
    app.state::<Tray>().icon.lock().map(|i| i.is_some()).unwrap_or(false)
}

/// Close to tray: only when the tray icon really exists, so the window can't get lost.
pub fn hides_on_close(app: &AppHandle) -> bool {
    is_active(app) && setting(app, CLOSE, true)
}

pub fn hides_on_minimize(app: &AppHandle) -> bool {
    is_active(app) && setting(app, MINIMIZE, false) && !crate::window::is_wayland()
}

pub fn status(app: &AppHandle) -> TrayStatus {
    let tray = app.state::<Tray>();
    TrayStatus {
        active: is_active(app),
        error: tray.error.lock().ok().and_then(|e| e.clone()),
        minimize_unsupported: crate::window::is_wayland(),
    }
}

/// Shows, restores and focuses the main window.
pub fn show_main(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
    }
}

/// Hides the main window to the tray.
pub fn hide_main(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        crate::window::save_now(&w);
        let _ = w.hide();
    }
    refresh(app);
}

/// Creates or removes the tray icon to match the `tray_enabled` setting. Runs on the main
/// thread (GTK).
pub fn apply(app: &AppHandle) {
    let handle = app.clone();
    let _ = app.run_on_main_thread(move || apply_now(&handle));
}

fn apply_now(app: &AppHandle) {
    let want = setting(app, ENABLED, false);
    let tray = app.state::<Tray>();
    let mut icon = tray.icon.lock().unwrap();
    if !want {
        if let Some(old) = icon.take() {
            let _ = app.remove_tray_by_id(old.id());
        }
        *tray.error.lock().unwrap() = None;
        return;
    }
    load(app, false);
    if icon.is_some() {
        drop(icon);
        refresh_now(app);
        return;
    }
    // libappindicator-sys panics when the library can't be loaded: report that instead.
    let built = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| build(app)));
    let result = match built {
        Ok(r) => r,
        Err(_) => Err(AppError::msg(format!(
            "The system tray library (libayatana-appindicator3 or libappindicator3) isn't installed. Install it with: {MISSING_HINT}"
        ))),
    };
    match result {
        Ok(t) => {
            *icon = Some(t);
            *tray.error.lock().unwrap() = None;
        }
        Err(e) => {
            eprintln!("[choumai] system tray not available: {e}");
            *tray.error.lock().unwrap() = Some(e.to_string());
        }
    }
}

fn build(app: &AppHandle) -> AppResult<TrayIcon> {
    let menu = menu(app)?;
    let mut b = TrayIconBuilder::with_id(TRAY_ID)
        .tooltip("Choumai")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, e| on_menu(app, e.id().as_ref()))
        // Windows/X11 trays report clicks (Linux appindicator doesn't: there's "Open").
        .on_tray_icon_event(|t, e| {
            if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = e {
                show_main(t.app_handle());
            }
        });
    if let Some(icon) = app.default_window_icon() {
        b = b.icon(icon.clone());
    }
    b.build(app).map_err(|e| AppError::msg(e.to_string()))
}

/// The Continue playing entries: (menu ID, label, enabled).
pub fn recent_entries(c: &rusqlite::Connection, hide_blacklisted: bool) -> AppResult<Vec<(String, String, bool)>> {
    let running: Vec<i64> = sessions::running(c)?.into_iter().map(|s| s.game_id).collect();
    Ok(games::recent(c, RECENT, hide_blacklisted)?
        .into_iter()
        .map(|r| {
            let playing = running.contains(&r.summary.id);
            let label = if playing { format!("● {} (playing)", r.summary.title) } else { r.summary.title.clone() };
            (format!("game:{}", r.summary.id), label, !playing)
        })
        .collect())
}

/// Builds the menu from the cached entries (see [`load`]); runs on the main thread.
fn menu(app: &AppHandle) -> AppResult<Menu<tauri::Wry>> {
    let err = |e: tauri::Error| AppError::msg(e.to_string());
    let entries = app.state::<Tray>().cache.lock().unwrap_or_else(|e| e.into_inner()).entries.clone();
    let mut sub = SubmenuBuilder::new(app, "Continue playing");
    if entries.is_empty() {
        sub = sub.item(&MenuItem::with_id(app, "none", "Nothing played yet", false, None::<&str>).map_err(err)?);
    }
    for (id, label, enabled) in entries {
        sub = sub.item(&MenuItem::with_id(app, id, label, enabled, None::<&str>).map_err(err)?);
    }
    MenuBuilder::new(app)
        .text("open", "Open Choumai")
        .item(&sub.build().map_err(err)?)
        .separator()
        .text("quit", "Quit")
        .build()
        .map_err(err)
}

/// Rebuilds the menu (after sessions start or end, and when the window hides).
/// The entries are read on a thread of their own (it may wait for the database), then the
/// menu is built on the main thread.
pub fn refresh(app: &AppHandle) {
    let handle = app.clone();
    std::thread::spawn(move || {
        load(&handle, true);
        let h = handle.clone();
        let _ = handle.run_on_main_thread(move || refresh_now(&h));
    });
}

fn refresh_now(app: &AppHandle) {
    let tray = app.state::<Tray>();
    let guard = tray.icon.lock().unwrap();
    if let Some(icon) = guard.as_ref() {
        match menu(app) {
            Ok(m) => {
                let _ = icon.set_menu(Some(m));
            }
            Err(e) => eprintln!("[choumai] can't update the tray menu: {e}"),
        }
    }
}

fn on_menu(app: &AppHandle, id: &str) {
    match id {
        "open" => show_main(app),
        "quit" => {
            if let Some(w) = app.get_webview_window("main") {
                crate::window::save_now(&w);
            }
            app.exit(0);
        }
        _ => {
            if let Some(game) = id.strip_prefix("game:").and_then(|g| g.parse::<i64>().ok()) {
                resume(app, game);
            }
        }
    }
}

/// Resume from the tray: the same install Continue playing would launch. Without one (no
/// active install), the game opens in the window instead. Menu events arrive on the main
/// thread, so the work (which reads the database) runs on a thread of its own.
fn resume(app: &AppHandle, game_id: i64) {
    let app = app.clone();
    std::thread::spawn(move || {
        let install = app.state::<AppState>().db.with(|c| {
            Ok(games::recent(c, 50, false)?.into_iter().find(|r| r.summary.id == game_id).and_then(|r| r.resume_install_id))
        });
        match install {
            Ok(Some(id)) => {
                if let Err(e) = crate::launch::launch_install(app.clone(), id) {
                    show_main(&app);
                    let _ = app.emit(TOAST_EVENT, e.to_string());
                }
                refresh(&app);
            }
            Ok(None) => {
                show_main(&app);
                let _ = app.emit(OPEN_GAME_EVENT, game_id);
            }
            Err(e) => {
                show_main(&app);
                let _ = app.emit(TOAST_EVENT, e.to_string());
            }
        }
    });
}

/// Keeps the menu current: sessions starting and ending change Continue playing.
pub fn listen(app: &AppHandle) {
    let handle = app.clone();
    app.listen_any(crate::launch::SESSION_EVENT, move |_| {
        if is_active(&handle) {
            refresh(&handle);
        }
    });
}

#[tauri::command]
pub fn tray_status(app: AppHandle) -> TrayStatus {
    status(&app)
}

/// After a settings change: create/remove the tray, then report its state. Waits for the
/// main thread to apply it, so the answer is current.
#[tauri::command]
pub async fn tray_apply(app: AppHandle) -> TrayStatus {
    let (tx, rx) = tokio::sync::oneshot::channel();
    let handle = app.clone();
    let _ = app.run_on_main_thread(move || {
        apply_now(&handle);
        let _ = tx.send(());
    });
    let _ = rx.await;
    status(&app)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::{installs, Db};

    #[test]
    fn continue_playing_entries_mark_the_running_game() {
        let db = Db::open_in_memory();
        db.with(|c| {
            let a = games::create(c, "Lanterns", None)?;
            let b = games::create(c, "Kite", None)?;
            let ia = installs::add(c, a, &installs::NewInstall { exe_path: "/g/a.exe".into(), name: None })?;
            let ib = installs::add(c, b, &installs::NewInstall { exe_path: "/g/b.exe".into(), name: None })?;
            let s = sessions::start(c, ia, "m1", None, "2026-03-01T10:00:00Z")?;
            sessions::finish(c, s, "2026-03-01T11:00:00Z", 3600, "ok", Some(0), None)?;
            let s = sessions::start(c, ib, "m2", None, "2026-03-02T10:00:00Z")?;
            sessions::finish(c, s, "2026-03-02T11:00:00Z", 3600, "ok", Some(0), None)?;
            sessions::start(c, ia, "m3", None, "2026-03-03T10:00:00Z")?;
            let e = recent_entries(c, true)?;
            assert_eq!(
                e,
                vec![
                    (format!("game:{b}"), "Kite".to_string(), true),
                    (format!("game:{a}"), "● Lanterns (playing)".to_string(), false),
                ]
            );
            Ok(())
        })
        .unwrap();
    }
}
