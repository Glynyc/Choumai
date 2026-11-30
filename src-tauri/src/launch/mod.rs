//! Launching installs and tracking play sessions (Phase 4: Linux native).

pub mod command;
pub mod compat;
pub mod desktop_env;
pub mod host;
pub mod runners;
pub mod tracker;

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::time::Duration;

use chrono::Utc;
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State};

use crate::commands::AppState;
use crate::db::{installs, sessions};
use crate::error::{AppError, AppResult};
use tracker::Active;

/// Every process of a session carries `VNL_SESSION=<uuid>`.
pub const MARKER_ENV: &str = "VNL_SESSION";
pub const SESSION_EVENT: &str = "session-changed";
const KEEP_LOGS: usize = 30;

/// Sessions being tracked right now.
#[derive(Default)]
pub struct Launcher {
    active: Mutex<Vec<Active>>,
}

impl Launcher {
    pub fn is_tracking_game(&self, game_id: i64) -> bool {
        self.active.lock().unwrap().iter().any(|a| a.game_id == game_id)
    }
}

/// Environment variables an AppImage build of Choumai sets for itself; the game must not inherit them.
const APPIMAGE_ENV: &[&str] = &[
    "LD_LIBRARY_PATH", "LD_PRELOAD", "PYTHONHOME", "PYTHONPATH", "GDK_PIXBUF_MODULE_FILE", "GIO_MODULE_DIR",
    "GTK_PATH", "GTK_EXE_PREFIX", "GSETTINGS_SCHEMA_DIR", "APPDIR", "APPIMAGE", "OWD", "ARGV0",
];

fn logs_dir(state: &AppState) -> PathBuf {
    state.data_dir.join("logs")
}

fn prune_logs(dir: &Path) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    let mut logs: Vec<(std::time::SystemTime, PathBuf)> = rd
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().starts_with("session-"))
        .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
        .collect();
    logs.sort();
    for (_, p) in logs.iter().rev().skip(KEEP_LOGS) {
        let _ = std::fs::remove_file(p);
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RunningInfo {
    pub session_id: i64,
    pub game_id: i64,
    pub install_id: i64,
    pub started_at: String,
    /// Launched, but the game hasn't appeared yet (Wine/Proton preparing).
    pub waiting: bool,
}

#[tauri::command]
pub fn launch_install(app: AppHandle, install_id: i64) -> AppResult<RunningInfo> {
    let state = app.state::<AppState>();
    let launcher = app.state::<Launcher>();
    let install = state.db.with(|c| installs::get(c, install_id))?;
    if install.archived {
        return Err(AppError::msg("This install is archived."));
    }
    if launcher.is_tracking_game(install.game_id) || state.db.with(|c| sessions::running_for_game(c, install.game_id))?.is_some() {
        return Err(AppError::msg("This game is already running."));
    }
    if !cfg!(target_os = "linux") {
        return Err(AppError::msg("Launching on this platform arrives in Phase 6."));
    }

    // Without a display the game can't open a window: say so instead of launching.
    let desktop = desktop_env::current().map_err(AppError::msg)?;
    let marker = uuid::Uuid::new_v4().to_string();
    let logs = logs_dir(&state);
    std::fs::create_dir_all(&logs)?;
    let now = Utc::now();
    let started_at = now.to_rfc3339_opts(chrono::SecondsFormat::Secs, true);
    // The session row comes first so the log can be named after it.
    let session_id = state.db.with(|c| {
        let tx = c.transaction()?;
        let id = sessions::start(&tx, install_id, &marker, None, &started_at)?;
        installs::record_pick(&tx, install.game_id, install_id)?;
        tx.commit()?;
        Ok(id)
    })?;
    let log = logs.join(format!("session-{session_id}.log"));
    let prefixes = state.data_dir.join("prefixes");
    let find = |n: &str| crate::util::find_tool(n);
    let ctx = runners::Ctx { prefixes_dir: prefixes.clone(), find: &find };
    let spawned = runners::build(&install, &marker, Some(log.clone()), &ctx).and_then(|mut spec| {
        if install.runner != "native" {
            // Wine/Proton set up a missing prefix themselves, but its folder's parent must exist.
            let prefix = runners::prefix_for(&install, &prefixes);
            std::fs::create_dir_all(&prefix)
                .map_err(|e| AppError::msg(format!("Couldn't create the Wine prefix folder {}: {e}", prefix.display())))?;
        }
        // The session's variables first, so the install's own env can override them.
        spec.env.splice(0..0, desktop);
        spawn_host(&spec)
    });
    let host = match spawned {
        Ok(h) => h,
        Err(e) => {
            // Never leave a "running" row behind for a launch that didn't happen.
            state.db.with(|c| sessions::finish(c, session_id, &started_at, 0, "failed", None, Some(&e.to_string())))?;
            return Err(e);
        }
    };
    state.db.with(|c| {
        c.execute("UPDATE sessions SET log_path = ?2 WHERE id = ?1", rusqlite::params![session_id, log.to_string_lossy()])?;
        Ok(())
    })?;
    prune_logs(&logs);

    let a = Active {
        session_id,
        game_id: install.game_id,
        install_id,
        marker,
        host: Some(host),
        started: now,
        last_alive: now,
        last_beat: now,
        real_seen: false,
        waiting: true,
        empty_ticks: 0,
        exit_code: None,
        log: Some(log),
    };
    let _ = app.emit(SESSION_EVENT, a.event("running", "running", 0, None));
    launcher.active.lock().unwrap().push(a);
    Ok(RunningInfo { session_id, game_id: install.game_id, install_id, started_at, waiting: true })
}

/// Starts the session host. The host itself does *not* carry the session marker
/// (only the game does, via `spec.env`), so it's never mistaken for the game.
fn spawn_host(spec: &command::LaunchSpec) -> AppResult<std::process::Child> {
    let me = std::env::current_exe()?;
    let mut cmd = Command::new(me);
    cmd.arg(host::ARG)
        .env(host::SPEC_ENV, serde_json::to_string(spec)?)
        .env_remove(MARKER_ENV)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    if std::env::var_os("APPIMAGE").is_some() {
        for k in APPIMAGE_ENV {
            cmd.env_remove(k);
        }
    }
    cmd.spawn().map_err(|e| AppError::msg(format!("Couldn't start the game: {e}")))
}

#[tauri::command]
pub fn running_sessions(launcher: State<Launcher>) -> Vec<RunningInfo> {
    launcher
        .active
        .lock()
        .unwrap()
        .iter()
        .map(|a| RunningInfo {
            session_id: a.session_id,
            game_id: a.game_id,
            install_id: a.install_id,
            started_at: a.started.to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
            waiting: a.waiting,
        })
        .collect()
}

/// Asks the game to quit (SIGTERM to every process of the session, Wine/umu
/// included, helpers like an open editor excluded), then forces it after 5 s.
#[tauri::command]
pub fn stop_session(launcher: State<Launcher>, session_id: i64) -> AppResult<()> {
    let (marker, host) = {
        let list = launcher.active.lock().unwrap();
        let a = list.iter().find(|a| a.session_id == session_id).ok_or_else(|| AppError::msg("That session isn't running."))?;
        (a.marker.clone(), a.host.as_ref().map(|h| h.id()))
    };
    #[cfg(unix)]
    {
        let signal_all = move |sig: i32| {
            for pid in tracker::classify(&tracker::scan(), &marker, host).1 {
                // SAFETY: kill(2) on PIDs that belong to this session.
                unsafe { libc::kill(pid as i32, sig) };
            }
        };
        signal_all(libc::SIGTERM);
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_secs(5));
            signal_all(libc::SIGKILL);
        });
    }
    Ok(())
}

/// Startup recovery plus the 2-second tracking loop, on its own thread.
pub fn start_tracking(app: &AppHandle) {
    let state = app.state::<AppState>();
    let launcher = app.state::<Launcher>();
    match tracker::recover(&state.db, &tracker::scan(), Utc::now()) {
        Ok((reattached, closed)) => {
            if !reattached.is_empty() {
                eprintln!("[choumai] reattached {} running session(s)", reattached.len());
            }
            if !closed.is_empty() {
                eprintln!("[choumai] closed {} interrupted session(s) as recovered", closed.len());
            }
            launcher.active.lock().unwrap().extend(reattached);
        }
        Err(e) => eprintln!("[choumai] session recovery failed: {e}"),
    }
    let app = app.clone();
    std::thread::Builder::new()
        .name("choumai-tracker".into())
        .spawn(move || loop {
            std::thread::sleep(Duration::from_secs(tracker::TICK_SECS));
            let state = app.state::<AppState>();
            let launcher = app.state::<Launcher>();
            let mut list = launcher.active.lock().unwrap();
            if list.is_empty() {
                continue;
            }
            let procs = tracker::scan();
            match tracker::tick(&state.db, &mut list, &procs, Utc::now()) {
                Ok(events) => {
                    drop(list);
                    for e in events {
                        let _ = app.emit(SESSION_EVENT, e);
                    }
                }
                Err(e) => eprintln!("[choumai] tracking error: {e}"),
            }
        })
        .expect("spawn tracker thread");
}
