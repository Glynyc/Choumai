//! The Steam watcher: `choumai --steam-watch <app id> <state file>`, one per Steam launch.
//!
//! Steam starts its games itself, so a Steam session has no session host (`host.rs`), and
//! nobody watched the game while Choumai was closed: its session ended at the last
//! heartbeat, and time played meanwhile was lost. This small process only watches. It never
//! starts, stops or signals anything; it reads `/proc` with the tracker's rules
//! (`host_state::HostWatch`) and keeps the same state file a session host would, which
//! `tracker::recover_with` reads on the next start.
//!
//! The app creates the state file before starting the watcher and deletes it when it closes
//! the session, so a missing file means there's nothing left to watch.

use std::path::Path;
use std::process::{Command, Stdio};
use std::time::Duration;

use chrono::{DateTime, Utc};

use super::host_state::{self, HostState, HostWatch};
use super::tracker::{classify, steam_marker, Proc, STEAM_WAIT_SECS, TICK_SECS};

pub const ARG: &str = "--steam-watch";

/// One step's result: a state to write, and whether the watcher is finished.
#[derive(Debug, PartialEq)]
struct Step {
    write: Option<HostState>,
    done: bool,
}

struct SteamWatch {
    marker: String,
    watch: HostWatch,
    /// Last time there was a reason to wait: the start, or Steam seen preparing the game.
    hopeful: DateTime<Utc>,
}

impl SteamWatch {
    fn new(app_id: u32, now: DateTime<Utc>) -> Self {
        let marker = steam_marker(app_id);
        SteamWatch { watch: HostWatch::new(&marker, None), marker, hopeful: now }
    }

    fn step(&mut self, procs: &[Proc], now: DateTime<Utc>) -> Step {
        let write = self.watch.step(procs, now);
        if self.watch.ended() {
            return Step { write, done: true };
        }
        if !self.watch.appeared() {
            if !classify(procs, &self.marker, None).1.is_empty() {
                self.hopeful = now;
            }
            // Never started: give up like the app does.
            return Step { write, done: (now - self.hopeful).num_seconds() >= STEAM_WAIT_SECS };
        }
        Step { write, done: false }
    }
}

/// Runs the watcher. Returns the process exit code.
pub fn run(args: &[String]) -> i32 {
    let (Some(app_id), Some(path)) = (args.first().and_then(|a| a.parse::<u32>().ok()), args.get(1).map(Path::new)) else {
        eprintln!("choumai steam watcher: expected an app ID and a state file");
        return 120;
    };
    let mut watch = SteamWatch::new(app_id, Utc::now());
    while path.exists() {
        let step = watch.step(&super::tracker::scan(), Utc::now());
        // Looked at again: the scan takes a moment, and a closed session's file must stay gone.
        if let Some(state) = step.write.filter(|_| path.exists()) {
            let _ = host_state::write(path, &state);
        }
        if step.done {
            break;
        }
        std::thread::sleep(Duration::from_secs(TICK_SECS));
    }
    0
}

/// Creates the state file and starts the watcher for it, detached (`setsid`) so it outlives
/// Choumai. `program` is Choumai's own binary.
pub fn spawn(program: &Path, app_id: u32, path: &Path) -> std::io::Result<()> {
    use std::os::unix::process::CommandExt;
    host_state::write(path, &HostWatch::new(&steam_marker(app_id), None).state(false, None))?;
    let mut cmd = Command::new(program);
    cmd.arg(ARG).arg(app_id.to_string()).arg(path).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    // It must never look like the game itself.
    for k in super::STEAM_ENV_REMOVE {
        cmd.env_remove(k);
    }
    // SAFETY: setsid is async-signal-safe.
    unsafe {
        cmd.pre_exec(|| {
            libc::setsid();
            Ok(())
        });
    }
    let mut child = cmd.spawn()?;
    std::thread::spawn(move || {
        let _ = child.wait(); // reap it if it ends first
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Duration;

    fn p(pid: u32, name: &str) -> Proc {
        Proc { pid, ppid: 1, names: vec![name.into()], marker: None, steam_app: Some(900010) }
    }

    #[test]
    fn records_the_game_from_its_start_to_its_end() {
        let t0 = Utc::now();
        let at = |s: i64| t0 + Duration::seconds(s);
        let mut w = SteamWatch::new(900010, t0);
        assert_eq!(w.step(&[], at(2)), Step { write: None, done: false });
        assert_eq!(w.step(&[p(5, "reaper")], at(4)), Step { write: None, done: false }, "Steam preparing isn't the game");
        let first = w.step(&[p(5, "reaper"), p(6, "game")], at(6)).write.unwrap();
        assert_eq!((first.running, first.played_s, first.marker.as_str()), (true, 0, "steam:900010"));
        for s in (8..=46).step_by(2) {
            assert!(!w.step(&[p(6, "game")], at(s)).done);
        }
        assert!(!w.step(&[p(5, "reaper")], at(48)).done, "one missed look isn't the end");
        let end = w.step(&[], at(50));
        let state = end.write.unwrap();
        assert!(end.done);
        assert_eq!((state.running, state.played_s, state.last_seen), (false, 40, Some(at(46).to_rfc3339_opts(chrono::SecondsFormat::Secs, true))));
    }

    #[test]
    fn gives_up_when_the_game_never_appears() {
        let t0 = Utc::now();
        let at = |s: i64| t0 + Duration::seconds(s);
        let mut w = SteamWatch::new(900010, t0);
        assert!(!w.step(&[], at(STEAM_WAIT_SECS - 1)).done);
        // Steam preparing (a long update) starts the wait again.
        assert!(!w.step(&[p(5, "reaper")], at(STEAM_WAIT_SECS)).done);
        assert!(!w.step(&[], at(2 * STEAM_WAIT_SECS - 1)).done);
        assert_eq!(w.step(&[], at(2 * STEAM_WAIT_SECS)), Step { write: None, done: true });
    }

    #[test]
    fn stops_at_once_when_the_session_is_closed() {
        let d = tempfile::tempdir().unwrap();
        let gone = d.path().join("7.json");
        assert_eq!(run(&["900010".into(), gone.to_string_lossy().into_owned()]), 0);
        assert!(!gone.exists(), "a closed session's file isn't made again");
        assert_eq!(run(&["x".into()]), 120);
    }
}
