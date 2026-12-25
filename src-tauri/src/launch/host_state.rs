//! The session host's own record of the game (0.3.1).
//!
//! While Choumai runs, its tracker decides when a session ends. When Choumai is closed
//! mid-game nobody watched the game, and on the next start `recover` could only close the
//! session at its last heartbeat. The per-launch session host (`host.rs`) outlives the
//! app, so it now watches the game with the same rules as
//! the tracker (`classify`: Wine infrastructure and helpers such as a browser don't count,
//! `PlayClock`: sleep doesn't count) and writes what it saw to
//! `<data>/sessions/<session_id>.json`:
//! - every [`HEARTBEAT_SECS`] while the game runs,
//! - at once when the game is gone,
//! - a last time when the host exits (with the game's exit code).
//!
//! The host never touches the database: the app stays its only writer and reads the file
//! in `tracker::recover`. Files are written to a `.tmp` file and renamed, so a reader never
//! sees half a file. The app deletes a session's file when it closes the session, and on
//! startup every file whose session isn't running any more (`sweep`).

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use super::tracker::{members, PlayClock, Proc, HEARTBEAT_SECS, TICK_SECS};

pub const VERSION: u32 = 1;
/// Folder of the state files, under the data folder (not `logs/`: log pruning never sees them).
pub const DIR: &str = "sessions";

/// The game ends after this many sightings in a row without it, like the app's tracker
/// (one grace tick while the host is alive, e.g. a launcher about to exec the game).
const MISSED_TO_END: u32 = 2;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HostState {
    pub version: u32,
    pub marker: String,
    /// First and last sighting of the game (RFC 3339 UTC); None until it appeared.
    pub first_seen: Option<String>,
    pub last_seen: Option<String>,
    /// Playtime between those, sleep left out.
    pub played_s: i64,
    /// The game was still running at the time of this write.
    pub running: bool,
    /// Written by the host on its way out.
    pub host_exited: bool,
    pub exit_code: Option<i32>,
}

fn fmt(t: DateTime<Utc>) -> String {
    t.to_rfc3339_opts(chrono::SecondsFormat::Secs, true)
}

pub fn parse_time(s: &str) -> Option<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(s).ok().map(|d| d.with_timezone(&Utc))
}

/// What the host knows about the game. Pure: fed process lists and times.
pub struct HostWatch {
    marker: String,
    host_pid: Option<u32>,
    first_seen: Option<DateTime<Utc>>,
    clock: Option<PlayClock>,
    running: bool,
    /// The game was seen and is gone: nothing changes any more.
    ended: bool,
    missed: u32,
    last_write: Option<DateTime<Utc>>,
}

impl HostWatch {
    /// `host_pid`: the host's own PID (finds children that cleared their environment); tests
    /// pass None.
    pub fn new(marker: &str, host_pid: Option<u32>) -> Self {
        HostWatch {
            marker: marker.to_owned(),
            host_pid,
            first_seen: None,
            clock: None,
            running: false,
            ended: false,
            missed: 0,
            last_write: None,
        }
    }

    /// One look at the processes. Returns a state to write, if one is due.
    pub fn step(&mut self, procs: &[Proc], now: DateTime<Utc>) -> Option<HostState> {
        if self.ended {
            return None;
        }
        let seen = !members(procs, &self.marker, self.host_pid).is_empty();
        if seen {
            self.missed = 0;
            let counted = match self.clock.as_mut() {
                Some(c) => c.seen(now),
                None => {
                    self.first_seen = Some(now);
                    self.clock = Some(PlayClock::new(now, 0));
                    self.running = true;
                    return Some(self.written(now));
                }
            };
            let due = self.last_write.is_none_or(|t| (now - t).num_seconds() >= HEARTBEAT_SECS);
            return (due || !counted).then(|| self.written(now));
        }
        if !self.running {
            return None; // not appeared yet (Wine/Proton preparing)
        }
        self.missed += 1;
        if self.missed < MISSED_TO_END {
            return None;
        }
        self.running = false;
        self.ended = true;
        Some(self.written(now))
    }

    /// The game has been seen (it may be gone again).
    pub fn appeared(&self) -> bool {
        self.first_seen.is_some()
    }

    /// The game was seen and is gone.
    pub fn ended(&self) -> bool {
        self.ended
    }

    fn written(&mut self, now: DateTime<Utc>) -> HostState {
        self.last_write = Some(now);
        self.state(false, None)
    }

    /// The current state; the host's last write passes `host_exited` and the exit code.
    pub fn state(&self, host_exited: bool, exit_code: Option<i32>) -> HostState {
        HostState {
            version: VERSION,
            marker: self.marker.clone(),
            first_seen: self.first_seen.map(fmt),
            last_seen: self.clock.map(|c| fmt(c.last_alive)),
            played_s: self.clock.map_or(0, |c| c.played_s()),
            // Once the host exits, nothing of the session is left.
            running: self.running && !host_exited,
            host_exited,
            exit_code,
        }
    }
}

/// `<dir>/<session_id>.json`.
pub fn path(dir: &Path, session_id: i64) -> PathBuf {
    dir.join(format!("{session_id}.json"))
}

/// Writes atomically: a `.tmp` file renamed into place.
pub fn write(path: &Path, state: &HostState) -> std::io::Result<()> {
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, serde_json::to_vec(state)?)?;
    std::fs::rename(&tmp, path)
}

/// A state file, if it exists and parses (and is of a version this app reads).
pub fn read(path: &Path) -> Option<HostState> {
    let s: HostState = serde_json::from_slice(&std::fs::read(path).ok()?).ok()?;
    (s.version == VERSION).then_some(s)
}

pub fn remove(path: &Path) {
    let _ = std::fs::remove_file(path);
}

/// Deletes state files of sessions that aren't running (and stray `.tmp` files). A host
/// may write its last state after the app has already closed the session.
pub fn sweep(dir: &Path, running: &[i64]) -> usize {
    let Ok(rd) = std::fs::read_dir(dir) else { return 0 };
    let mut n = 0;
    for e in rd.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        let keep = name.strip_suffix(".json").and_then(|id| id.parse::<i64>().ok()).is_some_and(|id| running.contains(&id));
        if !keep && (name.ends_with(".json") || name.ends_with(".json.tmp")) {
            remove(&e.path());
            n += 1;
        }
    }
    n
}

/// The host's watcher thread: scans every [`TICK_SECS`] and writes what's due, until
/// `stop` is set. Returns the watch so the host can write the last state.
pub fn spawn_watcher(
    path: PathBuf,
    marker: String,
    host_pid: Option<u32>,
    stop: Arc<AtomicBool>,
) -> std::io::Result<std::thread::JoinHandle<HostWatch>> {
    std::thread::Builder::new().name("choumai-host-watch".into()).spawn(move || {
        let mut watch = HostWatch::new(&marker, host_pid);
        while !stop.load(Ordering::Relaxed) {
            if let Some(s) = watch.step(&super::tracker::scan(), Utc::now()) {
                let _ = write(&path, &s);
            }
            // Sleep in short steps so the host exits promptly once the game is gone.
            for _ in 0..(TICK_SECS * 10) {
                if stop.load(Ordering::Relaxed) {
                    break;
                }
                std::thread::sleep(Duration::from_millis(100));
            }
        }
        watch
    })
}

/// The host's last write, after every process of the session has exited.
pub fn finish_watcher(path: &Path, watcher: Option<(std::thread::JoinHandle<HostWatch>, Arc<AtomicBool>)>, exit_code: i32) {
    let Some((handle, stop)) = watcher else { return };
    stop.store(true, Ordering::Relaxed);
    if let Ok(watch) = handle.join() {
        let _ = write(path, &watch.state(true, Some(exit_code)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Duration as D;

    fn p(pid: u32, ppid: u32, name: &str, marker: Option<&str>) -> Proc {
        Proc { pid, ppid, names: vec![name.into()], steam_app: None, marker: marker.map(String::from) }
    }

    #[test]
    fn writes_when_the_game_appears_every_30_s_and_when_it_is_gone() {
        let t0 = Utc::now();
        let at = |s: i64| t0 + D::seconds(s);
        let mut w = HostWatch::new("m", Some(10));
        // Wine preparing: nothing to write.
        let infra = vec![p(20, 10, "umu-run", Some("m")), p(21, 20, "wineserver", Some("m"))];
        assert_eq!(w.step(&infra, at(0)), None);
        let mut game = infra.clone();
        game.push(p(22, 20, "game.exe", None)); // found through the host tree
        let first = w.step(&game, at(2)).expect("written when the game appears");
        assert_eq!((first.first_seen.as_deref(), first.running, first.played_s), (Some(fmt(at(2)).as_str()), true, 0));
        let mut writes = vec![];
        for s in (4..=64).step_by(2) {
            if let Some(st) = w.step(&game, at(s)) {
                writes.push((s, st.played_s));
            }
        }
        assert_eq!(writes, [(32, 30), (62, 60)], "every 30 s while it runs");
        // Gone: one grace step, then written at once (wineserver lingering doesn't count).
        assert_eq!(w.step(&infra, at(66)), None);
        let gone = w.step(&infra, at(68)).expect("written when the game is gone");
        assert_eq!((gone.running, gone.last_seen.as_deref(), gone.played_s), (false, Some(fmt(at(64)).as_str()), 62));
        assert_eq!(w.step(&game, at(70)), None, "a session that ended stays ended");
        let last = w.state(true, Some(3));
        assert_eq!((last.host_exited, last.exit_code, last.running, last.played_s), (true, Some(3), false, 62));
    }

    #[test]
    fn a_helper_left_open_does_not_keep_the_game_running() {
        let t0 = Utc::now();
        let mut w = HostWatch::new("m", Some(10));
        let game = vec![p(20, 10, "game", Some("m")), p(21, 20, "firefox", Some("m"))];
        assert!(w.step(&game, t0).is_some());
        let browser_only = vec![p(21, 10, "firefox", Some("m")), p(22, 21, "isolated web co", Some("m"))];
        assert_eq!(w.step(&browser_only, t0 + D::seconds(2)), None);
        let s = w.step(&browser_only, t0 + D::seconds(4)).unwrap();
        assert!(!s.running);
        assert_eq!(s.last_seen, Some(fmt(t0)));
    }

    #[test]
    fn skips_a_suspend_and_writes_after_it() {
        let t0 = Utc::now();
        let mut w = HostWatch::new("m", None);
        let game = vec![p(20, 1, "game", Some("m"))];
        w.step(&game, t0);
        for s in (2..=20).step_by(2) {
            w.step(&game, t0 + D::seconds(s));
        }
        let after = w.step(&game, t0 + D::seconds(20) + D::hours(8)).expect("written after a skipped gap");
        assert_eq!((after.played_s, after.running), (20, true));
    }

    #[test]
    fn a_game_that_never_appeared_has_no_sighting() {
        let mut w = HostWatch::new("m", None);
        assert_eq!(w.step(&[], Utc::now()), None);
        let s = w.state(true, Some(127));
        assert_eq!((s.first_seen, s.last_seen, s.running, s.played_s), (None, None, false, 0));
    }

    #[test]
    fn files_round_trip_atomically_and_sweep_keeps_running_sessions() {
        let d = tempfile::tempdir().unwrap();
        let mut w = HostWatch::new("m", None);
        let s = w.step(&[p(5, 1, "game", Some("m"))], Utc::now()).unwrap();
        write(&path(d.path(), 7), &s).unwrap();
        assert_eq!(read(&path(d.path(), 7)), Some(s.clone()));
        assert!(!d.path().join("7.json.tmp").exists(), "renamed into place");
        // A half-written file is never read: only `<id>.json` counts, and garbage is ignored.
        std::fs::write(d.path().join("8.json.tmp"), b"{\"version\":1,").unwrap();
        assert_eq!(read(&path(d.path(), 8)), None);
        std::fs::write(path(d.path(), 9), b"{\"version\":1,").unwrap();
        assert_eq!(read(&path(d.path(), 9)), None);
        // A newer format is left alone.
        write(&path(d.path(), 10), &HostState { version: 99, ..s }).unwrap();
        assert_eq!(read(&path(d.path(), 10)), None);
        std::fs::write(d.path().join("notes.txt"), b"x").unwrap();
        assert_eq!(sweep(d.path(), &[7]), 3);
        let mut left: Vec<String> = std::fs::read_dir(d.path()).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        left.sort();
        assert_eq!(left, ["7.json", "notes.txt"]);
        assert_eq!(sweep(&d.path().join("missing"), &[]), 0);
    }

    /// A real process tree with a marker, watched through the real scan: the launcher exits
    /// at once, its child runs ~1.5 s. The last state says the game ended, ~1–2 s played.
    #[cfg(target_os = "linux")]
    #[test]
    fn real_process_is_watched_until_it_exits() {
        let marker = format!("hostwatch-{}", std::process::id());
        let mut child = std::process::Command::new("sh")
            .args(["-c", "(sleep 1.5) & exit 0"])
            .env(super::super::MARKER_ENV, &marker)
            .spawn()
            .unwrap();
        // Marker only: the test process's other children (parallel tests) aren't the game.
        let mut w = HostWatch::new(&marker, None);
        let mut last = None;
        for _ in 0..40 {
            if let Some(s) = w.step(&super::super::tracker::scan(), Utc::now()) {
                last = Some(s);
                if !last.as_ref().unwrap().running {
                    break;
                }
            }
            let _ = child.try_wait();
            std::thread::sleep(Duration::from_millis(200));
        }
        let _ = child.wait();
        let s = last.expect("wrote a state");
        assert!(!s.running, "the game's end was recorded");
        assert!((1..=3).contains(&s.played_s), "played {} s", s.played_s);
        assert!(s.first_seen.is_some() && s.last_seen.is_some());
    }
}
