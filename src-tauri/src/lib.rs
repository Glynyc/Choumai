mod commands;
mod db;
mod error;
mod import;
pub mod launch;
mod migrate;
mod paths;
mod net;
mod scan;
pub mod secrets;
mod tray;
mod util;
mod window;
mod vndb;
mod vndb_commands;

use tauri::Manager;
// Only release builds register it (see `run`).
#[cfg(debug_assertions)]
use tauri_plugin_single_instance as _;
use tauri_plugin_dialog::{DialogExt, MessageDialogKind};

/// The main window stays hidden until the frontend has painted (`app_ready`), at most this long.
const SHOW_FALLBACK: std::time::Duration = std::time::Duration::from_secs(5);

/// Builds the main window from its tauri.conf.json entry: hidden, with the theme's background
/// on the window and the webview, so there's no white flash while the page loads. The
/// frontend shows it (`commands::app_ready`); a fallback shows it anyway after
/// `SHOW_FALLBACK`, so a page that never signals still appears.
///
/// Windows dev builds keep WebView2's browser profile with the dev library (`<data>\webview`)
/// instead of `%LOCALAPPDATA%\app.choumai.launcher`; release builds keep WebView2's default there.
fn main_window(app: &tauri::App, data_dir: &std::path::Path) -> tauri::Result<()> {
    let config = app
        .config()
        .app
        .windows
        .iter()
        .find(|w| w.label == "main")
        .cloned()
        .expect("tauri.conf.json defines the main window");
    let builder = tauri::WebviewWindowBuilder::from_config(app.handle(), &config)?;
    #[cfg(all(windows, debug_assertions))]
    let builder = builder.data_directory(data_dir.join("webview"));
    #[cfg(not(all(windows, debug_assertions)))]
    let _ = data_dir;
    let window = builder.build()?;
    // 0.3.0: last size/position (or Start maximized), applied while the window is still hidden.
    window::restore(&window);
    let events = window.clone();
    window.on_window_event(move |e| match e {
        tauri::WindowEvent::CloseRequested { api, .. } => {
            window::save_now(&events);
            if tray::hides_on_close(events.app_handle()) {
                api.prevent_close();
                tray::hide_main(events.app_handle());
            }
        }
        tauri::WindowEvent::Resized(_) => {
            if events.is_minimized().unwrap_or(false) {
                if tray::hides_on_minimize(events.app_handle()) {
                    tray::hide_main(events.app_handle());
                }
            } else {
                window::schedule_save(&events);
            }
        }
        tauri::WindowEvent::Moved(_) => window::schedule_save(&events),
        // Minimizing may come without a resize (GTK); it always takes the focus away.
        tauri::WindowEvent::Focused(false)
            if events.is_minimized().unwrap_or(false) && tray::hides_on_minimize(events.app_handle()) =>
        {
            tray::hide_main(events.app_handle());
        }
        _ => {}
    });
    std::thread::spawn(move || {
        std::thread::sleep(SHOW_FALLBACK);
        if !window.is_visible().unwrap_or(true) {
            eprintln!("[choumai] the page didn't signal it was ready; showing the window anyway");
            let _ = window.show();
            let _ = window.set_focus();
        }
    });
    Ok(())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let builder = tauri::Builder::default();
    // Starting Choumai again shows the running one (it may be hidden in the tray). Release builds
    // only: dev and release share the app identifier, and `tauri dev` must start beside the
    // installed app. Must be the first plugin.
    #[cfg(not(debug_assertions))]
    let builder = builder.plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| tray::show_main(app)));
    builder
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            let opened = paths::resolve_data_dir(app.handle()).and_then(|dir| {
                let db = db::Db::open(&dir)?;
                let vndb = vndb_commands::Vndb::new()?;
                let secrets = std::sync::Arc::new(secrets::Secrets::new(Box::new(secrets::Keyring)));
                Ok(commands::AppState { db, data_dir: dir, vndb, secrets })
            });
            match opened {
                Ok(state) => {
                    // Cached VNDB images are the only local files the webview may load.
                    let images = state.images_dir();
                    let _ = std::fs::create_dir_all(&images);
                    match vndb::images::repair_paths(&state.db, &images) {
                        Ok(0) => {}
                        Ok(n) => eprintln!("[choumai] repaired {n} cached image path(s)"),
                        Err(e) => eprintln!("[choumai] can't repair image paths: {e}"),
                    }
                    if let Err(e) = app.asset_protocol_scope().allow_directory(&images, true) {
                        eprintln!("[choumai] can't allow image directory: {e}");
                    }
                    let data_dir = state.data_dir.clone();
                    app.manage(state);
                    app.manage(launch::Launcher::default());
                    app.manage(tray::Tray::default());
                    app.manage(window::Saver::default());
                    launch::start_tracking(app.handle());
                    // The window is created here, after the state exists (`"create": false` in
                    // tauri.conf.json), so the page's first commands always find it.
                    main_window(app, &data_dir)?;
                    tray::listen(app.handle());
                    tray::apply(app.handle());
                }
                Err(e) => {
                    // Don't start with a broken or half-migrated library: tell the user and quit.
                    eprintln!("[choumai] can't open library: {e}");
                    app.dialog()
                        .message(format!("Choumai couldn't open your library.\n\n{e}"))
                        .title("Choumai")
                        .kind(MessageDialogKind::Error)
                        .show(|_| std::process::exit(1));
                }
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::list_games,
            commands::list_labels,
            commands::list_tags,
            commands::get_game,
            commands::add_game_from_exe,
            commands::update_game,
            commands::delete_game,
            commands::set_game_labels,
            commands::add_install,
            commands::update_install,
            commands::archive_install,
            commands::set_default_install,
            commands::pick_install,
            commands::scan_folder,
            commands::import_scan,
            commands::get_settings,
            commands::set_setting,
            commands::app_info,
            commands::app_ready,
            commands::list_backups,
            commands::backup_now,
            commands::restore_backup,
            commands::import_offer,
            commands::import_inspect,
            commands::import_library,
            commands::import_dismiss,
            commands::import_backup_file,
            commands::installs_missing,
            commands::installs_remap_preview,
            commands::installs_remap_apply,
            commands::delete_backup,
            commands::dev_seed,
            launch::launch_install,
            launch::stop_session,
            launch::running_sessions,
            launch::compat::compat_status,
            launch::compat::list_protons,
            launch::compat::prefix_dir,
            launch::compat::run_prefix_tool,
            vndb_commands::vndb_search,
            vndb_commands::vndb_match,
            vndb_commands::vndb_add,
            vndb_commands::vndb_account,
            vndb_commands::vndb_connect,
            vndb_commands::vndb_disconnect,
            vndb_commands::vndb_import_preview,
            vndb_commands::vndb_import_apply,
            vndb_commands::vndb_write_plan,
            vndb_commands::vndb_pending_changes,
            vndb_commands::vndb_write_send,
            vndb_commands::vndb_write_cancel,
            vndb_commands::vndb_outbox,
            vndb_commands::vndb_outbox_retry,
            vndb_commands::vndb_outbox_discard,
            commands::set_game_list_fields,
            commands::dev_demo_count,
            commands::dev_remove_demo,
            commands::stats_data,
            commands::blacklist_info,
            window::toggle_fullscreen,
            tray::tray_status,
            tray::tray_apply,
            commands::list_sessions,
            commands::add_manual_session,
            commands::update_session,
            commands::delete_session,
            commands::list_routes,
            commands::add_routes,
            commands::rename_route,
            commands::set_route_done,
            commands::reorder_routes,
            commands::delete_route,
            commands::route_suggestions,
            commands::continue_playing,
            vndb_commands::vndb_unmatch,
            vndb_commands::vndb_refresh,
            vndb_commands::vndb_cancel,
            vndb_commands::vndb_job_running,
            vndb_commands::vndb_retry_images,
            vndb_commands::get_releases,
            vndb_commands::get_characters,
            vndb_commands::set_ownership,
            vndb_commands::add_release_install,
            vndb_commands::link_install,
            vndb_commands::set_patch_applied,
            vndb_commands::friends_list,
            vndb_commands::friend_add,
            vndb_commands::friend_refresh,
            vndb_commands::friend_remove,
            vndb_commands::friend_stats_data,
        ])
        .run(tauri::generate_context!())
        .expect("error while running Choumai");
}
