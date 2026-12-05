use std::collections::BTreeMap;

use rusqlite::{params, Connection};

use crate::error::{AppError, AppResult};

/// Keys the frontend may write. Anything else is rejected, so a buggy or
/// hostile page can't stash arbitrary data (never the VNDB token, which
/// lives in the system keyring).
const ALLOWED: &[&str] = &[
    "view_mode",
    "sort_key",
    "sort_asc",
    "installed_only", // legacy (before Phase 4 fixes); read once, replaced by install_status
    "install_status", // "all" | "installed" | "notInstalled"
    // Phase 3a
    "my_languages",   // comma-separated VNDB language codes; default "en" (+ each VN's original language)
    "nsfw_blur",      // "true" | "false" (default true)
    "nsfw_threshold", // blur images whose VNDB `sexual` average is >= this (0..2, default 1)
    "spoiler_level",  // 0 none, 1 minor, 2 all (default 0)
    "hide_sexual_tags", // "true" | "false" (default false): hide VNDB's "ero" tag category
    "blur_adult_covers", // "true" | "false" (default false): blur covers of 18+ games (by release age rating)
    "hide_blacklisted", // "true" | "false" (default true): hide games with the VNDB Blacklist label
    "vndb_writeback",   // "true" | "false" (default false): write changes back to VNDB (3c, needs listwrite)
    "tile_size",        // grid card minimum width in px (120..=280, default 168)
    "continue_collapsed", // "true" | "false" (default false): Continue playing collapsed (Phase 7)
    "dim_uninstalled",    // "true" | "false" (default true): dim covers of games with no active install
    "locale_emulator_path", // Windows (Phase 6): Locale Emulator's LEProc.exe; empty = look in the usual places
    // 0.3.0: window and tray
    "start_maximized", // "true" | "false" (default false)
    "tray_enabled",    // "true" | "false" (default false): show a system tray icon
    "tray_close",      // "true" | "false" (default true): closing the window hides it to the tray (tray on)
    "tray_minimize",   // "true" | "false" (default false): minimizing hides it to the tray (X11/Windows)
];

/// Keys only the backend writes (VNDB account info: never the token itself).
const INTERNAL: &[&str] = &[
    "vndb_user_id",
    "vndb_username",
    "vndb_permissions",
    "vndb_last_import",
    "vndb_own_accounts",
    "dev_import_dismissed",
    "window_state", // 0.3.0: the main window's last size/position (window.rs)
];

pub fn set_internal(conn: &Connection, key: &str, value: Option<&str>) -> AppResult<()> {
    if !INTERNAL.contains(&key) {
        return Err(AppError::msg(format!("Unknown internal setting: {key}")));
    }
    match value {
        Some(v) => conn.execute(
            "INSERT INTO settings (key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![key, v],
        )?,
        None => conn.execute("DELETE FROM settings WHERE key = ?1", [key])?,
    };
    Ok(())
}

pub fn all(conn: &Connection) -> AppResult<BTreeMap<String, String>> {
    let mut stmt = conn.prepare("SELECT key, value FROM settings")?;
    let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
    Ok(rows.collect::<Result<_, _>>()?)
}

pub fn set(conn: &Connection, key: &str, value: &str) -> AppResult<()> {
    if !ALLOWED.contains(&key) {
        return Err(AppError::msg(format!("Unknown setting: {key}")));
    }
    conn.execute(
        "INSERT INTO settings (key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        params![key, value],
    )?;
    Ok(())
}
