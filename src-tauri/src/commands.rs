//! The `#[tauri::command]` surface. Thin wrappers: real logic lives in `db/` and `scan.rs`.

use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};

use serde::Serialize;
use tauri::{Manager, State};

use crate::db::backup::{self, BackupInfo};
use crate::db::games::{self, GameDetail, GameSummary, GameUpdate, ListQuery};
use crate::db::installs::{self, InstallUpdate, NewInstall};
use crate::db::seed::{self, SeedGame};
use crate::db::{labels, migrations, settings, Db};
use crate::error::{AppError, AppResult};
use crate::scan::{self, ScanCandidate, ScanImport};

pub struct AppState {
    pub db: Db,
    pub data_dir: PathBuf,
    pub vndb: crate::vndb_commands::Vndb,
    /// The VNDB token (keyring only). Its calls block: use them off the async runtime.
    pub secrets: std::sync::Arc<crate::secrets::Secrets>,
}

impl AppState {
    pub fn images_dir(&self) -> PathBuf {
        self.data_dir.join("images")
    }

    fn prefixes_dir(&self) -> PathBuf {
        self.data_dir.join("prefixes")
    }
}

type S<'a> = State<'a, AppState>;

// ── Library ──────────────────────────────────────────────────────────────────

// Commands that touch the database are `#[tauri::command(async)]`: Tauri runs plain sync
// commands on the main thread, where waiting for the database (held by a long import or
// restore) freezes the window. Never add a sync DB command.

#[tauri::command(async)]
pub fn list_games(state: S, query: ListQuery) -> AppResult<Vec<GameSummary>> {
    state.db.with(|c| games::list(c, &query))
}

#[tauri::command(async)]
pub fn list_tags(state: S, max_spoiler: i64, include_sexual: bool, hide_blacklisted: bool) -> AppResult<Vec<games::LibraryTag>> {
    state.db.with(|c| games::library_tags(c, max_spoiler, include_sexual, hide_blacklisted))
}

/// The Blacklist label's name and how many games carry it ("N blacklisted games hidden").
#[tauri::command(async)]
pub fn blacklist_info(state: S) -> AppResult<games::BlacklistInfo> {
    state.db.with(|c| games::blacklist_info(c))
}

#[tauri::command(async)]
pub fn list_labels(state: S) -> AppResult<Vec<String>> {
    state.db.with(|c| labels::list(c))
}

#[tauri::command(async)]
pub fn get_game(state: S, id: i64) -> AppResult<GameDetail> {
    state.db.with(|c| games::detail(c, id))
}

/// Creates a game named after the exe's folder, with that exe as its first install.
#[tauri::command(async)]
pub fn add_game_from_exe(state: S, exe_path: String) -> AppResult<i64> {
    let title = installs::default_name(Path::new(&exe_path));
    state.db.with(|c| {
        let tx = c.transaction()?;
        let id = games::create(&tx, &title, None)?;
        installs::add(&tx, id, &NewInstall { exe_path, name: None })?;
        tx.commit()?;
        Ok(id)
    })
}

#[tauri::command(async)]
pub fn update_game(state: S, id: i64, update: GameUpdate) -> AppResult<()> {
    state.db.with(|c| games::update(c, id, &update))
}

#[tauri::command(async)]
pub fn delete_game(state: S, id: i64) -> AppResult<()> {
    if state.db.with(|c| crate::db::sessions::running_for_game(c, id))?.is_some() {
        return Err(AppError::msg("This game is running. Close it before removing it."));
    }
    state.db.with(|c| games::delete(c, id))
}

#[tauri::command(async)]
pub fn set_game_labels(state: S, id: i64, labels: Vec<String>) -> AppResult<()> {
    state.db.with(|c| labels::set_for_game(c, id, &labels))
}

// ── Installs ─────────────────────────────────────────────────────────────────

#[tauri::command(async)]
pub fn add_install(state: S, game_id: i64, install: NewInstall) -> AppResult<i64> {
    state.db.with(|c| installs::add(c, game_id, &install))
}

#[tauri::command(async)]
pub fn update_install(state: S, id: i64, update: InstallUpdate) -> AppResult<()> {
    let prefixes = state.prefixes_dir();
    state.db.with(|c| installs::update(c, id, &update, &prefixes))
}

#[tauri::command(async)]
pub fn archive_install(state: S, id: i64) -> AppResult<()> {
    state.db.with(|c| installs::archive(c, id))
}

#[tauri::command(async)]
pub fn set_default_install(state: S, game_id: i64, install_id: Option<i64>) -> AppResult<()> {
    state.db.with(|c| installs::set_default(c, game_id, install_id))
}

#[tauri::command(async)]
pub fn pick_install(state: S, game_id: i64, install_id: i64) -> AppResult<()> {
    state.db.with(|c| installs::record_pick(c, game_id, install_id))
}

// ── Folder scan ──────────────────────────────────────────────────────────────

#[tauri::command]
pub async fn scan_folder(state: S<'_>, path: String) -> AppResult<Vec<ScanCandidate>> {
    let known: HashSet<String> = state.db.with(|c| installs::exe_paths(c))?.into_iter().collect();
    // Walking a big folder can take a moment; keep it off the main thread.
    tauri::async_runtime::spawn_blocking(move || scan::scan(Path::new(&path), &known))
        .await
        .map_err(|e| AppError::msg(format!("Scan failed: {e}")))?
}

/// "Find Steam games…" (0.5.0): the games in Steam's libraries on this computer, each with
/// the library releases VNDB links to it. Reads Steam's folders, never writes there.
#[tauri::command(async)]
pub fn steam_scan(state: S) -> AppResult<crate::steam::SteamScan> {
    let libraries = crate::steam::libraries(&crate::steam::default_roots());
    let apps = crate::steam::apps(&libraries);
    Ok(crate::steam::SteamScan { steam_found: !libraries.is_empty(), apps: state.db.with(|c| crate::steam::describe(c, &apps))? })
}

/// Adds the picked Steam games as Steam installs. Returns the number added.
#[tauri::command(async)]
pub fn steam_import(state: S, items: Vec<crate::steam::SteamImport>) -> AppResult<usize> {
    state.db.with(|c| {
        let tx = c.transaction()?;
        let n = crate::steam::import(&tx, &items)?;
        tx.commit()?;
        Ok(n)
    })
}

/// Imports the chosen scan results. Items with a `game_id` become installs of that
/// game; the rest create new games, where items sharing a title (ignoring case)
/// become installs of one new game. Returns the number of installs added.
#[tauri::command(async)]
pub fn import_scan(state: S, items: Vec<ScanImport>) -> AppResult<usize> {
    state.db.with(|c| import_scan_in(c, &items))
}

fn import_scan_in(c: &mut rusqlite::Connection, items: &[ScanImport]) -> AppResult<usize> {
    let tx = c.transaction()?;
    let mut created: std::collections::HashMap<String, i64> = Default::default();
    for it in items {
        let game_id = match it.game_id {
            Some(g) => g,
            None => match created.get(&it.title.trim().to_lowercase()) {
                Some(&g) => g,
                None => {
                    let g = games::create(&tx, &it.title, None)?;
                    created.insert(it.title.trim().to_lowercase(), g);
                    g
                }
            },
        };
        installs::add(&tx, game_id, &NewInstall { exe_path: it.exe_path.clone(), name: None })?;
    }
    tx.commit()?;
    Ok(items.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn import_groups_same_title_into_one_game() {
        let db = Db::open_in_memory();
        db.with(|c| {
            let existing = games::create(c, "Existing", None)?;
            let item = |exe: &str, title: &str, game_id| ScanImport { exe_path: exe.into(), title: title.into(), game_id };
            let n = import_scan_in(
                c,
                &[
                    item("/a/EN/a.exe", "Alpha", None),
                    item("/a/JP/a.exe", "alpha ", None),
                    item("/b/b.exe", "Beta", None),
                    item("/e/e.exe", "ignored", Some(existing)),
                ],
            )?;
            assert_eq!(n, 4);
            let count = |sql: &str| c.query_row(sql, [], |r| r.get::<_, i64>(0));
            assert_eq!(count("SELECT COUNT(*) FROM games")?, 3);
            assert_eq!(count("SELECT COUNT(*) FROM installs WHERE game_id = (SELECT id FROM games WHERE title = 'Alpha')")?, 2);
            assert_eq!(installs::list_for_game(c, existing)?.len(), 1);
            Ok(())
        })
        .unwrap();
    }
}

// ── Settings & app info ──────────────────────────────────────────────────────

#[tauri::command(async)]
pub fn get_settings(state: S) -> AppResult<BTreeMap<String, String>> {
    state.db.with(|c| settings::all(c))
}

#[tauri::command(async)]
pub fn set_setting(state: S, key: String, value: String) -> AppResult<()> {
    state.db.with(|c| settings::set(c, &key, &value))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppInfo {
    data_dir: String,
    db_path: String,
    backups_dir: String,
    schema_version: u32,
    dev_build: bool,
}

/// The frontend has mounted and painted: show the main window (created hidden, see
/// `lib.rs::main_window`). Showing an already visible window does nothing.
#[tauri::command]
pub fn app_ready(window: tauri::WebviewWindow) -> AppResult<()> {
    if !window.is_visible().unwrap_or(false) {
        eprintln!("[choumai] page ready: showing the window");
        window.show().map_err(|e| AppError::msg(e.to_string()))?;
        let _ = window.set_focus();
    }
    Ok(())
}

#[tauri::command(async)]
pub fn app_info(state: S) -> AppResult<AppInfo> {
    Ok(AppInfo {
        data_dir: state.data_dir.to_string_lossy().into_owned(),
        db_path: state.db.path.to_string_lossy().into_owned(),
        backups_dir: state.db.backups_dir.to_string_lossy().into_owned(),
        schema_version: state.db.with(|c| migrations::user_version(c))?,
        dev_build: cfg!(debug_assertions),
    })
}

// ── Backups ──────────────────────────────────────────────────────────────────

#[tauri::command(async)]
pub fn list_backups(state: S) -> AppResult<Vec<BackupInfo>> {
    backup::list(&state.db.backups_dir)
}

#[tauri::command(async)]
pub fn backup_now(state: S) -> AppResult<String> {
    let p = state.db.backup_now()?;
    Ok(p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default())
}

/// Holds the database for seconds (backup, copy, migration), so it runs off the main thread.
#[tauri::command]
pub async fn restore_backup(app: tauri::AppHandle, file_name: String) -> AppResult<()> {
    blocking(app.clone(), move |st| {
        eprintln!("[choumai] restore: start ({file_name})");
        let t = std::time::Instant::now();
        st.db.restore(&file_name)?;
        // A backup copied over from the other system needs the same fixes as an import.
        st.db.with(|c| crate::migrate::adapt_for_this_os(c))?;
        crate::migrate::repair_images(&st.db, &st.images_dir(), "restore");
        eprintln!("[choumai] restore: done ({} ms)", t.elapsed().as_millis());
        Ok(())
    })
    .await?;
    crate::vndb_commands::start_image_job(app, "restore");
    Ok(())
}

// ── Moving a library between computers (Phase 6) ─────────────────────────────

/// Replaces this library with a backup file (e.g. made with "Back up now" on Fedora), then
/// downloads the images again (a backup holds only the database). The frontend reloads.
#[tauri::command]
pub async fn import_backup_file(app: tauri::AppHandle, path: String) -> AppResult<crate::migrate::BackupImport> {
    let result = blocking(app.clone(), move |st| {
        crate::migrate::import_backup_file(&st.db, std::path::Path::new(&path), &st.images_dir())
    })
    .await?;
    crate::vndb_commands::start_image_job(app, "import backup");
    Ok(result)
}

/// Active installs whose launcher isn't found on this computer.
#[tauri::command(async)]
pub fn installs_missing(state: S) -> AppResult<Vec<installs::RemapRow>> {
    state.db.with(|c| installs::missing(c))
}

#[tauri::command(async)]
pub fn installs_remap_preview(state: S, rules: Vec<installs::RemapRule>) -> AppResult<Vec<installs::RemapRow>> {
    state.db.with(|c| installs::remap_preview(c, &rules))
}

/// Moves the missing installs the rules find. Returns how many moved.
#[tauri::command(async)]
pub fn installs_remap_apply(state: S, rules: Vec<installs::RemapRule>) -> AppResult<usize> {
    state.db.with(|c| {
        let tx = c.transaction()?;
        let n = installs::remap_apply(&tx, &rules)?;
        tx.commit()?;
        Ok(n)
    })
}

// ── Importing a library from another data folder (first start of a release build) ─────

/// The dev build's library, if it should be offered (see `import::offer`). Sizing the
/// folders walks them, so this runs off the async runtime.
#[tauri::command]
pub async fn import_offer(app: tauri::AppHandle) -> AppResult<Option<crate::import::Source>> {
    blocking(app, |st| crate::import::offer(&st.db, &st.data_dir)).await
}

#[tauri::command]
pub async fn import_inspect(app: tauri::AppHandle, path: String) -> AppResult<crate::import::Source> {
    blocking(app, move |_| crate::import::inspect(std::path::Path::new(&path))).await
}

/// Imports the library in `path` (this library must be empty). The frontend reloads afterwards.
#[tauri::command]
pub async fn import_library(app: tauri::AppHandle, path: String, prefixes: bool) -> AppResult<crate::import::Summary> {
    blocking(app, move |st| {
        let mut summary = crate::import::import(&st.db, &st.data_dir, std::path::Path::new(&path), prefixes)?;
        if let Err(e) = crate::vndb::images::repair_paths(&st.db, &st.images_dir()) {
            eprintln!("[choumai] can't repair image paths after the import: {e}");
        }
        // A library from Windows (0.3.1 and earlier).
        summary.adapted = st.db.with(|c| crate::migrate::adapt_for_this_os(c))?;
        Ok(summary)
    })
    .await
}

#[tauri::command(async)]
pub fn import_dismiss(state: S) -> AppResult<()> {
    crate::import::dismiss(&state.db)
}

/// Runs `f` on the blocking thread pool: for work that holds the database (or disk) for long.
pub(crate) async fn blocking<T: Send + 'static>(
    app: tauri::AppHandle,
    f: impl FnOnce(&AppState) -> AppResult<T> + Send + 'static,
) -> AppResult<T> {
    tauri::async_runtime::spawn_blocking(move || f(&app.state::<AppState>()))
        .await
        .map_err(|e| AppError::msg(format!("Background task failed: {e}")))?
}

#[tauri::command(async)]
pub fn delete_backup(state: S, file_name: String) -> AppResult<()> {
    backup::delete(&state.db.backups_dir, &file_name)
}

// ── Dev ──────────────────────────────────────────────────────────────────────

#[tauri::command(async)]
pub fn dev_seed(state: S, games: Vec<SeedGame>) -> AppResult<usize> {
    let prefixes = state.prefixes_dir();
    state.db.with(|c| seed::seed(c, &games, &prefixes))
}

/// Dev only: how many library games are demo entries.
#[tauri::command(async)]
pub fn dev_demo_count(state: S, games: Vec<SeedGame>) -> AppResult<usize> {
    state.db.with(|c| Ok(seed::find_demo(c, &games)?.len()))
}

/// Dev only: removes the demo entries (installs and sessions included).
#[tauri::command(async)]
pub fn dev_remove_demo(state: S, games: Vec<SeedGame>) -> AppResult<usize> {
    if !cfg!(debug_assertions) {
        return Err(AppError::msg("Demo data is only available in development builds"));
    }
    state.db.with(|c| seed::remove_demo(c, &games))
}

/// My score and start/finish dates (3b; written back to VNDB in 3c).
#[tauri::command(async)]
pub fn set_game_list_fields(state: State<AppState>, id: i64, fields: crate::db::games::ListFields) -> AppResult<()> {
    state.db.with(|c| crate::db::games::set_list_fields(c, id, &fields))
}

// ── Phase 7: route checklists, Continue playing ─────────────────────────────

use crate::db::routes::{self, NewRoute, Route, RouteSuggestion};

#[tauri::command(async)]
pub fn list_routes(state: S, game_id: i64) -> AppResult<Vec<Route>> {
    state.db.with(|c| routes::list(c, game_id))
}

#[tauri::command(async)]
pub fn add_routes(state: S, game_id: i64, routes: Vec<NewRoute>) -> AppResult<Vec<Route>> {
    state.db.with(|c| routes::add(c, game_id, &routes))
}

#[tauri::command(async)]
pub fn rename_route(state: S, id: i64, name: String) -> AppResult<Vec<Route>> {
    state.db.with(|c| routes::rename(c, id, &name))
}

#[tauri::command(async)]
pub fn set_route_done(state: S, id: i64, done: bool) -> AppResult<Vec<Route>> {
    state.db.with(|c| routes::set_done(c, id, done))
}

#[tauri::command(async)]
pub fn reorder_routes(state: S, game_id: i64, ids: Vec<i64>) -> AppResult<Vec<Route>> {
    state.db.with(|c| routes::reorder(c, game_id, &ids))
}

#[tauri::command(async)]
pub fn delete_route(state: S, id: i64) -> AppResult<Vec<Route>> {
    state.db.with(|c| routes::delete(c, id))
}

#[tauri::command(async)]
pub fn route_suggestions(state: S, game_id: i64, max_spoiler: i64) -> AppResult<Vec<RouteSuggestion>> {
    state.db.with(|c| routes::suggestions(c, game_id, max_spoiler))
}

// ── 0.3.0: manual playtime, editing and deleting sessions ───────────────────
// Every change returns the game's sessions, newest first.

use crate::db::sessions::{self, SessionInfo, SessionInput};

#[tauri::command(async)]
pub fn list_sessions(state: S, game_id: i64) -> AppResult<Vec<SessionInfo>> {
    state.db.with(|c| sessions::list_for_game(c, game_id))
}

#[tauri::command(async)]
pub fn add_manual_session(app: tauri::AppHandle, state: S, game_id: i64, session: SessionInput) -> AppResult<Vec<SessionInfo>> {
    let list = state.db.with(|c| {
        sessions::add_manual(c, game_id, &session, chrono::Utc::now())?;
        sessions::list_for_game(c, game_id)
    })?;
    crate::tray::refresh(&app);
    Ok(list)
}

#[tauri::command(async)]
pub fn update_session(app: tauri::AppHandle, state: S, id: i64, session: SessionInput) -> AppResult<Vec<SessionInfo>> {
    let list = state.db.with(|c| {
        let game = sessions::update(c, id, &session, chrono::Utc::now())?;
        sessions::list_for_game(c, game)
    })?;
    crate::tray::refresh(&app);
    Ok(list)
}

#[tauri::command(async)]
pub fn delete_session(app: tauri::AppHandle, state: S, id: i64) -> AppResult<Vec<SessionInfo>> {
    let list = state.db.with(|c| {
        let game = sessions::delete(c, id)?;
        sessions::list_for_game(c, game)
    })?;
    crate::tray::refresh(&app);
    Ok(list)
}

#[tauri::command(async)]
pub fn continue_playing(state: S, limit: i64, hide_blacklisted: bool) -> AppResult<Vec<games::RecentGame>> {
    state.db.with(|c| games::recent(c, limit, hide_blacklisted))
}

/// My Stats (Phase 8): the library's raw facts; the statistics are computed in the frontend.
#[tauri::command(async)]
pub fn stats_data(state: S) -> AppResult<crate::db::stats::StatsData> {
    state.db.with(|c| crate::db::stats::data(c))
}
