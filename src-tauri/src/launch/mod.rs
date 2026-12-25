//! Launching installs and tracking play sessions (Phase 4: Linux native).

pub mod command;
pub mod compat;
pub mod desktop_env;
pub mod host;
pub mod host_state;
pub mod logs;
pub mod runners;
pub mod steam_watch;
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

/// The session hosts' state files (`host_state.rs`).
fn states_dir(state: &AppState) -> PathBuf {
    state.data_dir.join(host_state::DIR)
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
    /// Playtime counted so far (sleep left out), for the UI's "Running · …".
    pub played_s: i64,
    /// Launched through Steam.
    pub steam: bool,
}

#[tauri::command(async)]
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
        return Err(AppError::msg("Launching isn't supported on this platform."));
    }

    // Without a display the game can't open a window: say so instead of launching.
    let desktop = desktop_env::current().map_err(AppError::msg)?;
    if let Some(app_id) = install.steam_app_id {
        return launch_steam(&app, &install, app_id, desktop);
    }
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
    let states = states_dir(&state);
    // Without the folder the host just can't record; the launch goes on.
    let state_file = std::fs::create_dir_all(&states).ok().map(|_| host_state::path(&states, session_id));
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
        spec.state = state_file.clone();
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
        waiting: true,
        log: Some(log),
        state_file,
        ..Active::new(session_id, install.game_id, install_id, marker, Some(host), now)
    };
    let _ = app.emit(SESSION_EVENT, a.event("running", "running", 0, None));
    launcher.active.lock().unwrap().push(a);
    Ok(RunningInfo { session_id, game_id: install.game_id, install_id, started_at, waiting: true, played_s: 0, steam: false })
}

/// What a Steam game must not inherit from Choumai: another session's marker, and the IDs
/// of the game Choumai itself was started as, if Steam started it.
const STEAM_ENV_REMOVE: &[&str] = &[MARKER_ENV, "SteamAppId", "SteamGameId", "SteamOverlayGameId"];

/// Asks Steam to start an install's game (0.5.0). Steam runs it with its own Proton, prefix
/// and launch options, so there's no session host, log or marker: the tracker finds the
/// game by its `SteamAppId`, and a watcher records it while Choumai is closed
/// (`steam_watch`). A Steam that isn't running is started by the same command.
fn launch_steam(app: &AppHandle, install: &installs::InstallInfo, app_id: u32, desktop: Vec<(String, String)>) -> AppResult<RunningInfo> {
    let state = app.state::<AppState>();
    let launcher = app.state::<Launcher>();
    let marker = tracker::steam_marker(app_id);
    if launcher.active.lock().unwrap().iter().any(|a| a.marker == marker) {
        return Err(AppError::msg("This Steam game is already running, for another entry in your library."));
    }
    let args = crate::steam::launch_args(app_id, &command::split_args(&install.launch_args)?);
    let program = crate::util::find_tool("steam")
        .ok_or_else(|| AppError::msg("Steam wasn't found (no `steam` command). Install it with your system's package manager; the Flatpak isn't supported."))?;
    spawn_steam(&program, &args, desktop)?;

    let now = Utc::now();
    let started_at = now.to_rfc3339_opts(chrono::SecondsFormat::Secs, true);
    let session_id = state.db.with(|c| {
        let tx = c.transaction()?;
        let id = sessions::start(&tx, install.id, &marker, None, &started_at)?;
        installs::record_pick(&tx, install.game_id, install.id)?;
        tx.commit()?;
        Ok(id)
    })?;
    // Without the watcher the session still works; only time while Choumai is closed is lost.
    let states = states_dir(&state);
    let state_file = host_state::path(&states, session_id);
    let watching = std::fs::create_dir_all(&states)
        .and_then(|_| std::env::current_exe())
        .and_then(|me| steam_watch::spawn(&me, app_id, &state_file));
    if let Err(e) = watching {
        eprintln!("[choumai] the Steam watcher didn't start: {e}");
    }
    let a = Active { waiting: true, state_file: Some(state_file), ..Active::new(session_id, install.game_id, install.id, marker, None, now) };
    let _ = app.emit(SESSION_EVENT, a.event("running", "running", 0, None));
    launcher.active.lock().unwrap().push(a);
    Ok(RunningInfo { session_id, game_id: install.game_id, install_id: install.id, started_at, waiting: true, played_s: 0, steam: true })
}

/// Runs `steam …` detached. If Steam wasn't running, this process becomes the client, so it
/// gets its own session (`setsid`) and outlives Choumai.
fn spawn_steam(program: &Path, args: &[String], desktop: Vec<(String, String)>) -> AppResult<()> {
    use std::os::unix::process::CommandExt;
    let mut cmd = Command::new(program);
    cmd.args(args).envs(desktop).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    for k in STEAM_ENV_REMOVE {
        cmd.env_remove(k);
    }
    if std::env::var_os("APPIMAGE").is_some() {
        for k in APPIMAGE_ENV {
            cmd.env_remove(k);
        }
    }
    // SAFETY: setsid is async-signal-safe.
    unsafe {
        cmd.pre_exec(|| {
            libc::setsid();
            Ok(())
        });
    }
    let mut child = cmd.spawn().map_err(|e| AppError::msg(format!("Couldn't start Steam: {e}")))?;
    std::thread::spawn(move || {
        let _ = child.wait(); // reap it, whenever it ends
    });
    Ok(())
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

// Off the main thread: the tracker holds `active` while it writes to the database.
#[tauri::command(async)]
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
            played_s: a.clock.played_s(),
            steam: a.is_steam(),
        })
        .collect()
}

/// Asks the game to quit; `force` ends it at once. Every process of the session counts
/// (Wine/umu included); helpers like an open editor or browser are left alone.
///
/// - Wine/Proton: Wine's `taskkill` (no `/F`) in the install's prefix and runner, which
///   closes the game's windows (like clicking ✕); SIGTERM would end a Wine process without
///   a dialog.
/// - Native: SIGTERM.
///
/// - Steam: SIGTERM to the game (never to Steam), which ends it at once without a dialog.
///   Before the game has appeared, this cancels the wait.
///
/// Nothing is forced automatically: a game may answer with its own "Quit?" dialog, so the
/// UI offers "Force close" after a few seconds instead; `force` is SIGKILL.
#[tauri::command(async)]
pub fn stop_session(state: State<AppState>, launcher: State<Launcher>, session_id: i64, force: Option<bool>) -> AppResult<()> {
    let force = force.unwrap_or(false);
    let (marker, host, install_id, log) = {
        let mut list = launcher.active.lock().unwrap();
        let a = list.iter_mut().find(|a| a.session_id == session_id).ok_or_else(|| AppError::msg("That session isn't running."))?;
        a.cancelled = a.is_steam() && !a.real_seen;
        (a.marker.clone(), a.host.as_ref().map(|h| h.id()), a.install_id, a.log.clone())
    };
    let procs = tracker::scan();
    let (real, all) = tracker::classify(&procs, &marker, host);
    let signal = |pids: &[u32], sig: i32| {
        for &pid in pids {
            // SAFETY: kill(2) on PIDs that belong to this session.
            unsafe { libc::kill(pid as i32, sig) };
        }
    };
    if tracker::steam_app_of(&marker).is_some() {
        signal(&tracker::steam_stop_targets(&procs, &marker, force), if force { libc::SIGKILL } else { libc::SIGTERM });
        return Ok(());
    }
    if force {
        signal(&all, libc::SIGKILL);
        return Ok(());
    }
    let install = state.db.with(|c| installs::get(c, install_id))?;
    if install.runner != "native" {
        match close_through_wine(&state, &install, &tracker::wine_image_names(&procs, &real), log.as_deref()) {
            Ok(()) => return Ok(()),
            // E.g. nothing Windows-like seen yet (Proton still preparing): end it like a native game.
            Err(e) => eprintln!("[choumai] graceful Wine close not possible ({e}); sending SIGTERM"),
        }
    }
    signal(&all, libc::SIGTERM);
    Ok(())
}

/// Runs Wine's `taskkill` (no `/F`) for the game's programs in the install's prefix, in the
/// background; its output goes to the session's log. See `runners::close_command`.
#[cfg(unix)]
fn close_through_wine(state: &AppState, install: &installs::InstallInfo, images: &[String], log: Option<&Path>) -> AppResult<()> {
    let find = |n: &str| crate::util::find_tool(n);
    let ctx = runners::Ctx { prefixes_dir: state.data_dir.join("prefixes"), find: &find };
    let (program, args, mut env) = runners::close_command(install, images, &ctx)?;
    env.splice(0..0, desktop_env::current().unwrap_or_default());
    let mut cmd = Command::new(&program);
    cmd.args(&args).envs(env).env_remove(MARKER_ENV).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    if std::env::var_os("APPIMAGE").is_some() {
        for k in APPIMAGE_ENV {
            cmd.env_remove(k);
        }
    }
    if let Some(f) = log.and_then(|p| std::fs::OpenOptions::new().append(true).open(p).ok()) {
        use std::io::Write;
        let mut f = f;
        let _ = writeln!(f, "[choumai] Stop: {} {}", program.display(), args.join(" "));
        if let Ok(f2) = f.try_clone() {
            cmd.stdout(f2);
        }
        cmd.stderr(f);
    }
    let mut child = cmd.spawn().map_err(|e| AppError::msg(format!("Couldn't run taskkill: {e}")))?;
    // Reap it; don't let a stuck one linger forever.
    std::thread::spawn(move || {
        for _ in 0..120 {
            if !matches!(child.try_wait(), Ok(None)) {
                return;
            }
            std::thread::sleep(Duration::from_millis(500));
        }
        let _ = child.kill();
        let _ = child.wait();
    });
    Ok(())
}

/// Startup recovery plus the 2-second tracking loop, on its own thread.
pub fn start_tracking(app: &AppHandle) {
    let state = app.state::<AppState>();
    let launcher = app.state::<Launcher>();
    let states = states_dir(&state);
    match tracker::recover_with(&state.db, &tracker::scan(), Utc::now(), Some(&states)) {
        Ok((reattached, closed)) => {
            let running: Vec<i64> = reattached.iter().map(|a| a.session_id).collect();
            let n = host_state::sweep(&states, &running);
            if n > 0 {
                eprintln!("[choumai] removed {n} old session state file(s)");
            }
            if !reattached.is_empty() {
                eprintln!("[choumai] reattached {} running session(s)", reattached.len());
            }
            if !closed.is_empty() {
                eprintln!("[choumai] closed {} session(s) that ended while Choumai was closed", closed.len());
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

#[cfg(test)]
mod steam_tests {
    use super::*;

    /// A stand-in for the `steam` command records how it was called.
    #[test]
    fn steam_is_called_detached_with_the_app_and_without_our_ids() {
        use std::os::unix::fs::PermissionsExt;
        let d = tempfile::tempdir().unwrap();
        let (fake, out) = (d.path().join("steam"), d.path().join("out"));
        let script = "#!/bin/sh\n{ echo \"args:$*\"; echo \"ids:${VNL_SESSION-}${SteamAppId-}${SteamGameId-}\"; echo \"display:$DISPLAY\"; echo \"sid:$(cut -d' ' -f6 /proc/$$/stat) pid:$$\"; } > \"$OUT.tmp\"\nmv \"$OUT.tmp\" \"$OUT\"\n";
        std::fs::write(&fake, script).unwrap();
        std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).unwrap();
        let args = crate::steam::launch_args(900010, &command::split_args("-lang \"en us\"").unwrap());
        assert_eq!(args, ["-applaunch", "900010", "-lang", "en us"]);
        let env = vec![("DISPLAY".to_owned(), ":7".to_owned()), ("OUT".to_owned(), out.to_string_lossy().into_owned())];
        // `sh fake` rather than the file itself: another test's fork could still hold it open for writing.
        let mut all = vec![fake.to_string_lossy().into_owned()];
        all.extend(args);
        spawn_steam(Path::new("/bin/sh"), &all, env).unwrap();
        for _ in 0..100 {
            if out.exists() {
                break;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        let text = std::fs::read_to_string(&out).unwrap();
        let line = |k: &str| text.lines().find_map(|l| l.strip_prefix(k)).unwrap().to_owned();
        assert_eq!((line("args:").as_str(), line("ids:").as_str(), line("display:").as_str()), ("-applaunch 900010 -lang en us", "", ":7"));
        let (sid, pid) = text.lines().find_map(|l| l.strip_prefix("sid:")).unwrap().split_once(" pid:").unwrap();
        assert_eq!(sid, pid, "its own session, so it outlives Choumai");
        assert!(STEAM_ENV_REMOVE.contains(&MARKER_ENV) && STEAM_ENV_REMOVE.contains(&"SteamAppId"));
    }
}
