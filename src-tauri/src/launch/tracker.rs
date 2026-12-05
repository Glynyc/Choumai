//! Playtime tracking. Every 2 s the app scans /proc for each running session's
//! processes: those carrying its `VNL_SESSION` marker, plus everything under
//! its session host (which catches children that clear their environment).
//! Wine infrastructure doesn't count. When nothing real is left, the session
//! ends at the last moment something real was seen.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::process::Child;

use chrono::{DateTime, Utc};
use serde::Serialize;

use crate::db::{sessions, Db};
use crate::error::AppResult;

pub const TICK_SECS: u64 = 2;
pub const HEARTBEAT_SECS: i64 = 30;
/// Shorter sessions are `failed`: the game crashed on start, or it was a mis-click.
pub const MIN_SESSION_SECS: i64 = 10;
/// The longest gap between two sightings of the game that still counts as play. Sightings
/// come every [`TICK_SECS`]; a longer gap means the computer was asleep (or the clock jumped),
/// and that time isn't playtime. 60 s, not less, so a tracker held up for a moment (e.g. by
/// a long import holding the database) doesn't lose time.
pub const MAX_GAP_SECS: i64 = 60;

/// Playtime as the sum of the gaps between sightings of the game (0.3.1). Wall-clock
/// differences (`now - started`) counted a suspended laptop's night, or a clock jump after
/// booting another OS, as play; here a gap over [`MAX_GAP_SECS`] (or a negative one, after
/// the clock was set back) adds nothing. `last_alive` is still the last sighting, so a
/// session keeps ending "when the game was last seen".
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PlayClock {
    played_ms: i64,
    pub last_alive: DateTime<Utc>,
}

impl PlayClock {
    /// A clock that already holds `played_s` (e.g. from the session row), last sighting `at`.
    pub fn new(at: DateTime<Utc>, played_s: i64) -> Self {
        Self { played_ms: played_s.max(0) * 1000, last_alive: at }
    }

    /// The game was seen at `now`. Returns false when the gap since the last sighting was
    /// too long (or negative) to count.
    pub fn seen(&mut self, now: DateTime<Utc>) -> bool {
        let gap = (now - self.last_alive).num_milliseconds();
        let counted = (0..=MAX_GAP_SECS * 1000).contains(&gap);
        if counted {
            self.played_ms += gap;
        }
        self.last_alive = now;
        counted
    }

    pub fn played_s(&self) -> i64 {
        self.played_ms / 1000
    }
}

/// Processes that keep running without being "the game".
/// While only these run, Wine/Proton is still preparing (or tidying up).
const INFRA: &[&str] = &[
    "wineserver", "services.exe", "winedevice.exe", "plugplay.exe", "explorer.exe", "rpcss.exe", "svchost.exe",
    "conhost.exe", "start.exe", "wineboot.exe", "winemenubuilder.exe", "mscorsvw.exe", "steam.exe", "tabtip.exe",
    "umu-run", "umu_run.py", "proton", "pv-bwrap", "pv-adverb", "pressure-vessel-wrap", "pressure-vessel-adverb",
    "steam-runtime-launcher-service", "srt-bwrap", "srt-logger", "reaper", "wine64-preloader", "wine-preloader",
    // Windows: Locale Emulator's loader exits once the game runs; COM surrogates.
    "leproc.exe", "dllhost.exe",
];

/// Interpreters whose script (argv[1]) names the process better than they do:
/// umu-run is a Python zipapp, Proton's `proton` a Python script.
const INTERPRETERS: &[&str] = &["python", "python3", "sh", "bash", "dash", "env", "perl"];

#[derive(Debug, Clone, PartialEq)]
pub struct Proc {
    pub pid: u32,
    pub ppid: u32,
    /// Lower-cased: `comm` and the basename of argv[0] (Wine shows `C:\…\services.exe` there).
    pub names: Vec<String>,
    pub marker: Option<String>,
}

/// Programs a game may open that aren't the game: crash reports in a text editor,
/// links in a browser, a folder in a file manager, Wine's crash dialog. They (and
/// everything they start) don't keep a session alive. `comm` is cut at 15 chars,
/// but argv[0]'s basename is checked too.
const HELPERS: &[&str] = &[
    // text editors
    "kate", "kwrite", "gedit", "gnome-text-editor", "gnome-text-edit", "mousepad", "xed", "pluma", "featherpad",
    "leafpad", "l3afpad", "geany", "gvim", "emacs", "code", "codium", "sublime_text", "notepadqq",
    "notepad.exe", "notepad++.exe", "wordpad.exe", "write.exe",
    // openers
    "xdg-open", "xdg-email", "gio", "kde-open", "kde-open5", "kde-open6", "kioclient", "kioclient5", "kioclient6",
    "gnome-open", "exo-open", "gvfs-open", "winebrowser", "winebrowser.exe",
    // file managers
    "dolphin", "nautilus", "thunar", "nemo", "pcmanfm", "pcmanfm-qt", "caja", "konqueror", "krusader", "winefile.exe",
    // browsers
    "firefox", "firefox-bin", "firefox-esr", "librewolf", "waterfox", "chrome", "chromium", "chromium-browser",
    "google-chrome", "google-chrome-stable", "brave", "brave-browser", "vivaldi", "vivaldi-bin", "opera", "epiphany",
    "falkon", "midori", "zen", "zen-bin", "iexplore.exe", "msedge",
    // document viewers, crash handlers
    "okular", "evince", "drkonqi", "winedbg", "winedbg.exe",
    // Windows: browsers, viewers and crash reporters a game may open
    "msedge.exe", "chrome.exe", "firefox.exe", "brave.exe", "opera.exe", "vivaldi.exe", "iexplore.exe",
    "werfault.exe", "werfaultsecure.exe", "acrord32.exe", "acrobat.exe", "sumatrapdf.exe", "mspaint.exe",
    "photos.exe", "applicationframehost.exe", "openwith.exe",
];

pub fn is_infra(p: &Proc) -> bool {
    p.names.iter().any(|n| {
        INFRA.contains(&n.as_str()) || n.starts_with("pressure-vessel") || n.starts_with("steam-runtime") || n.starts_with("srt-")
    })
}

pub fn is_helper(p: &Proc) -> bool {
    p.names.iter().any(|n| HELPERS.contains(&n.as_str()))
}

/// Real (non-infrastructure) processes of a session.
pub fn members(procs: &[Proc], marker: &str, host_pid: Option<u32>) -> Vec<u32> {
    classify(procs, marker, host_pid).0
}

/// (the game's processes, every process Stop should end: the game plus Wine/umu
/// infrastructure, but not helpers like an editor showing a crash log).
pub fn classify(procs: &[Proc], marker: &str, host_pid: Option<u32>) -> (Vec<u32>, Vec<u32>) {
    let mut set: HashSet<u32> = procs.iter().filter(|p| p.marker.as_deref() == Some(marker)).map(|p| p.pid).collect();
    if let Some(host) = host_pid {
        let mut children: HashMap<u32, Vec<u32>> = HashMap::new();
        for p in procs {
            children.entry(p.ppid).or_default().push(p.pid);
        }
        let mut stack = vec![host];
        while let Some(pid) = stack.pop() {
            for &c in children.get(&pid).into_iter().flatten() {
                set.insert(c);
                stack.push(c); // each process has one parent, so each is visited once
            }
        }
        set.remove(&host);
    }
    let by_pid: HashMap<u32, &Proc> = procs.iter().map(|p| (p.pid, p)).collect();
    // A helper's own children (a browser's content processes, a shell an editor
    // runs) don't count either. Only ancestors inside the session are checked, so
    // a terminal Choumai itself was started from never matters.
    let under_helper = |pid: u32| {
        let mut cur = pid;
        for _ in 0..64 {
            let Some(p) = by_pid.get(&cur) else { return false };
            if is_helper(p) {
                return true;
            }
            if !set.contains(&p.ppid) {
                return false;
            }
            cur = p.ppid;
        }
        false
    };
    let mut all: Vec<u32> = set.iter().copied().filter(|pid| by_pid.contains_key(pid) && !under_helper(*pid)).collect();
    all.sort_unstable();
    let real = all.iter().copied().filter(|pid| !is_infra(by_pid[pid])).collect();
    (real, all)
}

/// Windows image names (`game.exe`) of these processes, as Wine's `taskkill /IM` wants
/// them: the longest `.exe` name of each (`comm` is cut at 15 chars, argv[0] isn't), deduplicated.
pub fn wine_image_names(procs: &[Proc], pids: &[u32]) -> Vec<String> {
    let mut out: Vec<String> = procs
        .iter()
        .filter(|p| pids.contains(&p.pid) && !is_infra(p) && !is_helper(p))
        .filter_map(|p| p.names.iter().filter(|n| n.ends_with(".exe")).max_by_key(|n| n.len()).cloned())
        .collect();
    out.sort();
    out.dedup();
    out
}

/// Status and counted duration of an ended session.
pub fn outcome(real_seen: bool, played_s: i64) -> (&'static str, i64) {
    let secs = if real_seen { played_s.max(0) } else { 0 };
    if real_seen && secs >= MIN_SESSION_SECS {
        ("ok", secs)
    } else {
        ("failed", secs)
    }
}

pub struct Active {
    pub session_id: i64,
    pub game_id: i64,
    pub install_id: i64,
    pub marker: String,
    /// The session host we spawned (None after reattaching on startup).
    pub host: Option<Child>,
    pub started: DateTime<Utc>,
    /// Playtime so far and the last sighting of the game.
    pub clock: PlayClock,
    pub last_beat: DateTime<Utc>,
    pub real_seen: bool,
    /// Launched, but only Wine/umu infrastructure is running so far (a prefix being
    /// created, Proton being downloaded). Playtime starts when the game appears.
    pub waiting: bool,
    pub empty_ticks: u32,
    pub exit_code: Option<i32>,
    pub log: Option<PathBuf>,
    /// The session host's state file (`host_state.rs`), deleted when the session is closed.
    pub state_file: Option<PathBuf>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionEvent {
    pub session_id: i64,
    pub game_id: i64,
    pub install_id: i64,
    /// "running" or "ended"
    pub state: &'static str,
    /// "running" | "ok" | "failed" | "recovered"
    pub status: &'static str,
    pub started_at: String,
    pub duration_s: i64,
    /// Still waiting for the game to appear.
    pub waiting: bool,
    /// Shown to the user when a session failed.
    pub message: Option<String>,
    /// Playtime counted so far (sleep left out): the UI's "Running · …" shows this.
    pub played_s: i64,
}

fn fmt(t: DateTime<Utc>) -> String {
    t.to_rfc3339_opts(chrono::SecondsFormat::Secs, true)
}

impl Active {
    /// A freshly launched (or, with `played_s`, reattached) session.
    pub fn new(session_id: i64, game_id: i64, install_id: i64, marker: String, host: Option<Child>, started: DateTime<Utc>) -> Self {
        Active {
            session_id,
            game_id,
            install_id,
            marker,
            host,
            started,
            clock: PlayClock::new(started, 0),
            last_beat: started,
            real_seen: false,
            waiting: false,
            empty_ticks: 0,
            exit_code: None,
            log: None,
            state_file: None,
        }
    }

    pub fn event(&self, state: &'static str, status: &'static str, duration_s: i64, message: Option<String>) -> SessionEvent {
        SessionEvent {
            session_id: self.session_id,
            game_id: self.game_id,
            install_id: self.install_id,
            state,
            status,
            started_at: fmt(self.started),
            duration_s,
            waiting: self.waiting,
            message,
            played_s: self.clock.played_s(),
        }
    }

    fn host_pid(&self) -> Option<u32> {
        self.host.as_ref().map(Child::id)
    }
}

/// Last lines of the game's log, for failure messages.
fn log_tail(path: &Option<PathBuf>) -> Option<String> {
    let text = std::fs::read_to_string(path.as_ref()?).ok()?;
    // Skip the host's header lines; keep its "couldn't start" note.
    let lines: Vec<&str> = text
        .lines()
        .filter(|l| !l.trim().is_empty() && (!l.starts_with("[choumai] ") || l.starts_with("[choumai] couldn't")))
        .collect();
    (!lines.is_empty()).then(|| lines[lines.len().saturating_sub(4)..].join("\n"))
}

/// One tracking step for every active session. Ended sessions are written to the
/// DB and removed from `active`. Returns events for ended sessions, and for
/// sessions whose game just appeared after a wait (their start moves to that moment).
pub fn tick(db: &Db, active: &mut Vec<Active>, procs: &[Proc], now: DateTime<Utc>) -> AppResult<Vec<SessionEvent>> {
    let mut ended = vec![];
    let mut i = 0;
    while i < active.len() {
        let a = &mut active[i];
        if let Some(h) = a.host.as_mut() {
            if a.exit_code.is_none() {
                if let Ok(Some(st)) = h.try_wait() {
                    a.exit_code = st.code().or(Some(-1));
                }
            }
        }
        let host_alive = a.host.is_some() && a.exit_code.is_none();
        let (live, all) = classify(procs, &a.marker, if host_alive { a.host_pid() } else { None });
        if !live.is_empty() {
            if !a.real_seen && (now - a.started).num_seconds() > 2 * TICK_SECS as i64 {
                // The game appeared after a wait: count from now, not from the click.
                a.started = now;
                a.last_beat = now;
                a.clock = PlayClock::new(now, 0);
                db.with(|c| sessions::restart(c, a.session_id, &fmt(now)))?;
            }
            let counted = a.clock.seen(now);
            let was_waiting = std::mem::replace(&mut a.waiting, false);
            if was_waiting || !counted {
                // The game appeared, or the computer slept: the UI's elapsed time follows `played_s`.
                ended.push(a.event("running", "running", 0, None));
            }
            a.real_seen = true;
            a.empty_ticks = 0;
            // Also after a skipped gap, so the row never keeps a stale heartbeat across a sleep.
            if (now - a.last_beat).num_seconds() >= HEARTBEAT_SECS || !counted {
                db.with(|c| sessions::heartbeat(c, a.session_id, &fmt(now), a.clock.played_s()))?;
                a.last_beat = now;
            }
            i += 1;
            continue;
        }
        if !a.real_seen && host_alive && !all.is_empty() {
            // Only Wine/umu so far: still preparing. Wait (Stop ends it).
            a.empty_ticks = 0;
            i += 1;
            continue;
        }
        a.empty_ticks += 1;
        // A host that's still up may be about to exec the game: give it one more tick.
        if host_alive && a.empty_ticks < 2 {
            i += 1;
            continue;
        }
        let (status, secs) = outcome(a.real_seen, a.clock.played_s());
        let message = (status == "failed").then(|| {
            let mut m = if !a.real_seen {
                "The game didn't start.".to_string()
            } else {
                format!("The game closed after {secs} s. Sessions under {MIN_SESSION_SECS} s don't count as playtime.")
            };
            if let Some(code) = a.exit_code.filter(|c| *c != 0) {
                m.push_str(&format!(" Exit code {code}."));
            }
            if let Some(tail) = log_tail(&a.log) {
                m.push_str("\n\n");
                m.push_str(&tail);
            }
            m
        });
        let end_at = if a.real_seen { a.clock.last_alive } else { now };
        db.with(|c| sessions::finish(c, a.session_id, &fmt(end_at), secs, status, a.exit_code, message.as_deref()))?;
        if let Some(p) = &a.state_file {
            super::host_state::remove(p);
        }
        let a = active.remove(i);
        ended.push(a.event("ended", status, secs, message));
    }
    Ok(ended)
}

/// On startup: reattach `running` sessions whose processes are still alive,
/// close the rest at their last heartbeat as `recovered`.
pub fn recover(db: &Db, procs: &[Proc], now: DateTime<Utc>) -> AppResult<(Vec<Active>, Vec<SessionEvent>)> {
    recover_with(db, procs, now, None)
}

/// [`recover`], reading the session hosts' state files in `states` (0.3.1, `host_state.rs`):
/// - **still running:** reattach, counting on from the larger of the row's and the host's
///   playtime (the host kept counting while Choumai was closed);
/// - **gone, with a usable file** (same marker, last sighting not older than the last
///   heartbeat): close at the host's last sighting with its playtime: `ok` if the host saw
///   the game end, `recovered` if its last write still said running (the host died too),
///   `failed` under [`MIN_SESSION_SECS`]. The start moves to the host's first sighting when
///   Choumai never saw the game (it appeared after Choumai closed), and the exit code is kept;
/// - **gone, no usable file:** close at the last heartbeat with the row's playtime, `recovered`.
pub fn recover_with(
    db: &Db,
    procs: &[Proc],
    now: DateTime<Utc>,
    states: Option<&std::path::Path>,
) -> AppResult<(Vec<Active>, Vec<SessionEvent>)> {
    use super::host_state::{self, parse_time};
    let mut reattached = vec![];
    let mut closed = vec![];
    for r in db.with(|c| sessions::running(c))? {
        let started = parse_time(&r.started_at).unwrap_or(now);
        let marker = r.marker.clone().unwrap_or_default();
        let alive = !marker.is_empty() && !members(procs, &marker, None).is_empty();
        let state_file = states.map(|d| host_state::path(d, r.id));
        let host = state_file.as_deref().and_then(host_state::read).filter(|h| !marker.is_empty() && h.marker == marker);
        // Reattached: keep counting from the playtime the row holds (not `now - started`,
        // which would include any sleep), or the host's if it counted more meanwhile.
        let played = r.duration_s.max(host.as_ref().map_or(0, |h| h.played_s));
        let mut a = Active {
            clock: PlayClock::new(now, played),
            last_beat: now,
            real_seen: true,
            state_file: state_file.clone(),
            ..Active::new(r.id, r.game_id, r.install_id, marker, None, started)
        };
        if alive {
            reattached.push(a);
            continue;
        }
        let beat = parse_time(&r.last_heartbeat).unwrap_or(started);
        let seen = host.and_then(|h| {
            let last = parse_time(h.last_seen.as_deref()?)?;
            (last >= beat).then_some((h, last))
        });
        if let Some((h, last)) = seen {
            let secs = played.max(0);
            let status = if secs < MIN_SESSION_SECS {
                "failed"
            } else if h.running {
                "recovered"
            } else {
                "ok"
            };
            let first = h.first_seen.as_deref().and_then(parse_time).filter(|f| *f > started && r.duration_s == 0);
            db.with(|c| {
                let tx = c.transaction()?;
                if let Some(first) = first {
                    sessions::restart(&tx, r.id, &fmt(first))?;
                }
                sessions::finish(&tx, r.id, &fmt(last), secs, status, h.exit_code, None)?;
                tx.commit()?;
                Ok(())
            })?;
            if let Some(first) = first {
                a.started = first;
            }
            closed.push(a.event("ended", status, secs, None));
        } else {
            // The heartbeat holds the playtime counted so far (sleep left out); the gap from
            // start to last heartbeat would count it.
            let secs = r.duration_s.max(0);
            let status = if secs >= MIN_SESSION_SECS { "recovered" } else { "failed" };
            db.with(|c| sessions::finish(c, r.id, &r.last_heartbeat, secs, status, None, None))?;
            closed.push(a.event("ended", status, secs, None));
        }
        if let Some(p) = &state_file {
            host_state::remove(p);
        }
    }
    Ok((reattached, closed))
}

// ── /proc ────────────────────────────────────────────────────────────────────

/// Our user's processes (Linux). `markers` is used on Windows only: Linux reads every
/// process's marker from its environment.
#[cfg(target_os = "linux")]
pub fn scan(_markers: &[&str]) -> Vec<Proc> {
    use std::os::unix::fs::MetadataExt;
    let uid = unsafe { libc::getuid() };
    let me = std::process::id();
    let needle = format!("{}=", super::MARKER_ENV);
    let mut out = vec![];
    let Ok(rd) = std::fs::read_dir("/proc") else { return out };
    for e in rd.flatten() {
        let Some(pid) = e.file_name().to_str().and_then(|s| s.parse::<u32>().ok()) else { continue };
        if pid == me || e.metadata().map(|m| m.uid() != uid).unwrap_or(true) {
            continue;
        }
        let base = e.path();
        let Ok(stat) = std::fs::read_to_string(base.join("stat")) else { continue };
        // "pid (comm) S ppid …": comm may contain spaces/parens, so split at the last ')'.
        let Some((head, tail)) = stat.rsplit_once(')') else { continue };
        let comm = head.split_once('(').map(|(_, c)| c).unwrap_or_default().to_lowercase();
        let mut fields = tail.split_whitespace();
        let state = fields.next().unwrap_or("");
        if state == "Z" {
            continue; // exited, waiting to be reaped
        }
        let ppid = fields.next().and_then(|p| p.parse().ok()).unwrap_or(0);
        let mut names = vec![comm];
        if let Ok(cmd) = std::fs::read(base.join("cmdline")) {
            names.extend(arg_names(&cmd));
        }
        let marker = std::fs::read(base.join("environ")).ok().and_then(|env| {
            env.split(|b| *b == 0)
                .find_map(|kv| std::str::from_utf8(kv).ok()?.strip_prefix(needle.as_str()).map(String::from))
        });
        out.push(Proc { pid, ppid, names, marker });
    }
    out
}

/// Lower-cased basenames of argv[0], plus argv[1] when argv[0] is an interpreter
/// (`python3 /usr/local/bin/umu-run game.exe` → `python3`, `umu-run`).
pub fn arg_names(cmdline: &[u8]) -> Vec<String> {
    let base = |a: &[u8]| {
        let s = String::from_utf8_lossy(a).to_lowercase();
        s.rsplit(['/', '\\']).next().filter(|b| !b.is_empty()).map(str::to_owned)
    };
    let mut args = cmdline.split(|b| *b == 0);
    let mut out = vec![];
    if let Some(a0) = args.next().and_then(base) {
        let interp = INTERPRETERS.iter().any(|i| a0 == *i || (a0.starts_with("python") && i.starts_with("python")));
        out.push(a0);
        if interp {
            // Skip interpreter options like `-I` or `-u`.
            if let Some(a1) = args.find(|a| !a.starts_with(b"-")).and_then(base) {
                out.push(a1);
            }
        }
    }
    out
}

/// Every process (Toolhelp snapshot), with the processes of each session's Job Object
/// (`markers`) carrying that session's marker.
#[cfg(windows)]
pub fn scan(markers: &[&str]) -> Vec<Proc> {
    super::tracker_windows::scan(markers)
}

#[cfg(not(any(target_os = "linux", windows)))]
pub fn scan(_markers: &[&str]) -> Vec<Proc> {
    vec![]
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Duration;

    fn p(pid: u32, ppid: u32, name: &str, marker: Option<&str>) -> Proc {
        Proc { pid, ppid, names: vec![name.into()], marker: marker.map(String::from) }
    }

    #[test]
    fn members_follow_marker_and_host_tree_but_not_infra() {
        let procs = vec![
            p(10, 1, "choumai", None),
            p(20, 10, "bash", Some("m")),          // launch script
            p(21, 20, "game", None),               // cleared its env, found via the host tree
            p(22, 1, "helper", Some("m")),         // double-forked away, found via the marker
            p(23, 10, "wineserver", Some("m")),    // infrastructure
            p(30, 1, "other", Some("someone-else")),
        ];
        assert_eq!(members(&procs, "m", Some(10)), vec![20, 21, 22]);
        assert_eq!(members(&procs, "m", None), vec![20, 22]);
        let only_infra = vec![p(10, 1, "choumai", None), p(23, 10, "wineserver", Some("m")), p(24, 1, "services.exe", Some("m"))];
        assert!(members(&only_infra, "m", Some(10)).is_empty(), "lingering Wine services don't keep a session alive");
        let wine_path = Proc { pid: 5, ppid: 1, names: vec!["services.exe".into(), "services.exe".into()], marker: Some("m".into()) };
        assert!(is_infra(&wine_path));
    }

    /// A game that crashes and opens its traceback in an editor (or a link in a
    /// browser) ends when the game ends, not when the editor is closed.
    #[test]
    fn editors_browsers_and_openers_do_not_count() {
        let procs = vec![
            p(10, 1, "choumai", None),
            p(20, 10, "kite story.sh", Some("m")), // the launcher script, still running
            p(21, 20, "xdg-open", Some("m")),
            p(22, 1, "kate", Some("m")),             // spawned via xdg-open, reparented
            p(23, 10, "firefox", Some("m")),
            p(24, 23, "isolated web co", Some("m")), // browser's own children
            p(25, 10, "notepad.exe", Some("m")),     // Wine shows tracebacks in Notepad
        ];
        assert_eq!(members(&procs, "m", Some(10)), vec![20]);
        let crashed: Vec<Proc> = procs.into_iter().filter(|p| p.pid != 20).collect();
        assert!(members(&crashed, "m", Some(10)).is_empty(), "only helpers left: the session ends");
        // argv[0] catches names `comm` truncates.
        let long = Proc { pid: 5, ppid: 1, names: vec!["gnome-text-edit".into(), "gnome-text-editor".into()], marker: None };
        assert!(is_helper(&long));
        // A helper *above* the session (Choumai started from Dolphin) doesn't matter.
        let procs = vec![p(2, 1, "dolphin", None), p(10, 2, "choumai", None), p(20, 10, "game", Some("m"))];
        assert_eq!(members(&procs, "m", Some(10)), vec![20]);
    }

    #[test]
    fn interpreter_scripts_are_named_by_their_script() {
        assert_eq!(arg_names(b"/usr/bin/python3\0-I\0/usr/local/bin/umu-run\0C:\\game.exe\0"), ["python3", "umu-run"]);
        assert_eq!(arg_names(b"python3.13\0/x/GE-Proton/proton\0waitforexitandrun\0"), ["python3.13", "proton"]);
        assert_eq!(arg_names(b"C:\\windows\\system32\\services.exe\0"), ["services.exe"]);
        assert_eq!(arg_names(b"/opt/game/Game\0--x\0"), ["game"]);
        let umu = Proc { pid: 1, ppid: 0, names: arg_names(b"/usr/bin/python3\0/usr/local/bin/umu-run\0g.exe\0"), marker: None };
        assert!(is_infra(&umu));
    }

    #[cfg(unix)]
    struct KillOnDrop(u32);
    #[cfg(unix)]
    impl Drop for KillOnDrop {
        fn drop(&mut self) {
            // SAFETY: kill(2) on the test's own child.
            unsafe { libc::kill(self.0 as i32, libc::SIGKILL) };
        }
    }

    /// First Proton run: umu downloads Proton for minutes before the game starts.
    /// The session waits (not "failed"), and playtime starts when the game appears.
    #[cfg(unix)]
    #[test]
    fn waits_while_wine_prepares_then_counts_from_the_game() {
        let (db, install) = setup();
        let t0 = Utc::now();
        let mut a = active(&db, install, t0);
        a.waiting = true;
        let mut list = vec![a];
        // Pretend the host is alive: give it a real child process handle.
        let host = std::process::Command::new("sleep").arg("30").spawn().unwrap();
        let hp = host.id();
        list[0].host = Some(host);
        let _cleanup = KillOnDrop(hp);
        let preparing = vec![p(hp + 1, hp, "umu-run", Some("m")), p(hp + 2, hp + 1, "wineserver", Some("m"))];
        for s in (2..=180).step_by(2) {
            assert!(tick(&db, &mut list, &preparing, t0 + Duration::seconds(s)).unwrap().is_empty(), "still waiting at {s}s");
        }
        let mut game = preparing.clone();
        game.push(p(hp + 3, hp + 1, "game.exe", Some("m")));
        let ev = tick(&db, &mut list, &game, t0 + Duration::seconds(182)).unwrap();
        assert_eq!((ev.len(), ev[0].state, ev[0].waiting), (1, "running", false), "the game appeared");
        assert_eq!(ev[0].started_at, fmt(t0 + Duration::seconds(182)));
        for s in (184..=242).step_by(2) {
            tick(&db, &mut list, &game, t0 + Duration::seconds(s)).unwrap();
        }
        // Game exits; wineserver lingers a moment: that doesn't count.
        // (The host is still up, so it gets one grace tick.)
        assert!(tick(&db, &mut list, &preparing[1..], t0 + Duration::seconds(244)).unwrap().is_empty());
        let ended = tick(&db, &mut list, &preparing[1..], t0 + Duration::seconds(246)).unwrap();
        assert!(list.is_empty(), "session ends when only infrastructure is left");
        assert_eq!((ended[0].status, ended[0].duration_s), ("ok", 60), "download time isn't playtime");
        let started: String = db.with(|c| Ok(c.query_row("SELECT started_at FROM sessions", [], |r| r.get(0))?)).unwrap();
        assert_eq!(started, fmt(t0 + Duration::seconds(182)));
    }

    #[test]
    fn stop_targets_game_and_wine_but_not_helpers() {
        let procs = vec![
            p(10, 1, "choumai", None),
            p(20, 10, "umu-run", Some("m")),
            p(21, 20, "game.exe", Some("m")),
            p(22, 20, "wineserver", Some("m")),
            p(23, 21, "kate", Some("m")),
        ];
        let (real, all) = classify(&procs, "m", Some(10));
        assert_eq!(real, vec![21]);
        assert_eq!(all, vec![20, 21, 22]);
    }

    #[test]
    fn wine_image_names_for_taskkill() {
        let long = Proc { pid: 30, ppid: 20, names: vec!["somelongerganam".into(), "somelongergamename.exe".into()], marker: None };
        let procs = vec![
            p(20, 10, "umu-run", Some("m")),
            p(21, 20, "game.exe", Some("m")),
            p(22, 21, "game.exe", Some("m")),
            p(23, 20, "wineserver", Some("m")),
            p(24, 21, "notepad.exe", Some("m")),
            p(25, 21, "native-helper", Some("m")),
            long,
        ];
        assert_eq!(wine_image_names(&procs, &[20, 21, 22, 23, 24, 25, 30]), ["game.exe", "somelongergamename.exe"]);
        assert!(wine_image_names(&procs, &[20, 23]).is_empty(), "infrastructure is never asked to close");
    }

    #[test]
    fn short_or_empty_sessions_fail() {
        assert_eq!(outcome(true, 125), ("ok", 125));
        assert_eq!(outcome(true, 9), ("failed", 9));
        assert_eq!(outcome(false, 60), ("failed", 0));
    }

    /// Review item 3 (0.3.1): only gaps up to MAX_GAP_SECS between sightings count.
    #[test]
    fn play_clock_skips_sleep_and_clock_jumps() {
        let t0 = Utc::now();
        let mut c = PlayClock::new(t0, 0);
        for s in (2..=20).step_by(2) {
            assert!(c.seen(t0 + Duration::seconds(s)));
        }
        assert_eq!(c.played_s(), 20);
        // Fractions of a second add up instead of being cut off each tick.
        let t = c.last_alive;
        for k in 1..=10 {
            c.seen(t + Duration::milliseconds(2_500 * k));
        }
        assert_eq!(c.played_s(), 45);
        // A night with the lid closed: not counted, but it is the last sighting.
        let night = c.last_alive + Duration::hours(8);
        assert!(!c.seen(night));
        assert_eq!((c.played_s(), c.last_alive), (45, night));
        // The clock set back an hour: not counted either.
        let back = night - Duration::hours(1);
        assert!(!c.seen(back));
        assert_eq!(c.played_s(), 45);
        // A gap of exactly the limit still counts; one millisecond more doesn't.
        assert!(c.seen(back + Duration::seconds(MAX_GAP_SECS)));
        assert_eq!(c.played_s(), 45 + MAX_GAP_SECS);
        let last = c.last_alive;
        assert!(!c.seen(last + Duration::milliseconds(MAX_GAP_SECS * 1000 + 1)));
        // A clock that starts with stored playtime (a reattached session).
        assert_eq!(PlayClock::new(t0, 600).played_s(), 600);
    }

    /// Review item 3 (0.3.1): a game left open while the laptop sleeps 8 h.
    #[test]
    fn tick_does_not_count_a_suspend() {
        let (db, install) = setup();
        let t0 = Utc::now() - Duration::hours(9);
        let mut list = vec![active(&db, install, t0)];
        let game = vec![p(50, 1, "game", Some("m"))];
        let at = |s: i64| t0 + Duration::seconds(s);
        for s in (2..=60).step_by(2) {
            assert!(tick(&db, &mut list, &game, at(s)).unwrap().is_empty());
        }
        // Resume 8 h later, the game still open: the UI is told the corrected playtime, and
        // the heartbeat holds played time, not 8 h.
        let resume = 60 + 8 * 3600;
        let ev = tick(&db, &mut list, &game, at(resume)).unwrap();
        assert_eq!((ev.len(), ev[0].state, ev[0].played_s), (1, "running", 60));
        let beat: i64 = db.with(|c| Ok(c.query_row("SELECT duration_s FROM sessions", [], |r| r.get(0))?)).unwrap();
        assert_eq!(beat, 60);
        for s in (resume + 2..=resume + 20).step_by(2) {
            assert!(tick(&db, &mut list, &game, at(s)).unwrap().is_empty());
        }
        // The game exits.
        let ended = tick(&db, &mut list, &[], at(resume + 22)).unwrap();
        assert_eq!((ended[0].status, ended[0].duration_s), ("ok", 80));
        let (dur, ended_at): (i64, String) =
            db.with(|c| Ok(c.query_row("SELECT duration_s, ended_at FROM sessions", [], |r| Ok((r.get(0)?, r.get(1)?)))?)).unwrap();
        assert_eq!((dur, ended_at), (80, fmt(at(resume + 20))), "ends at the last sighting");
        assert_eq!(db.with(|c| crate::db::games::summary(c, 1)).unwrap().playtime_s, 80);
    }

    /// Review item 4 (0.3.1): sessions that ended while Choumai was closed, with the host's file.
    #[test]
    fn recover_uses_the_host_state_file() {
        use crate::launch::host_state::{self, HostState};
        let d = tempfile::tempdir().unwrap();
        let (db, install) = setup();
        let t0 = Utc::now() - Duration::hours(3);
        let at = |s: i64| t0 + Duration::seconds(s);
        let state = |marker: &str, first: i64, last: i64, played: i64, running: bool, code: Option<i32>| HostState {
            version: host_state::VERSION,
            marker: marker.into(),
            first_seen: Some(fmt(at(first))),
            last_seen: Some(fmt(at(last))),
            played_s: played,
            running,
            host_exited: !running,
            exit_code: code,
        };
        // A session Choumai tracked for 60 s, then closed; the host saw the game end at 600 s.
        let session = |marker: &str, beat: i64, played: i64| {
            let id = db.with(|c| sessions::start(c, install, marker, None, &fmt(t0))).unwrap();
            if beat > 0 {
                db.with(|c| sessions::heartbeat(c, id, &fmt(at(beat)), played)).unwrap();
            }
            id
        };
        let ok = session("a", 60, 60);
        host_state::write(&host_state::path(d.path(), ok), &state("a", 1, 600, 599, false, Some(0))).unwrap();
        // The host's last write still said running (it died too): recovered at its last sighting.
        let died = session("b", 60, 60);
        host_state::write(&host_state::path(d.path(), died), &state("b", 1, 300, 299, true, None)).unwrap();
        // Under 10 s: failed.
        let short = session("c", 0, 0);
        host_state::write(&host_state::path(d.path(), short), &state("c", 1, 6, 5, false, Some(1))).unwrap();
        // Another session's file (wrong marker) and a file older than the heartbeat: ignored.
        let foreign = session("d", 60, 60);
        host_state::write(&host_state::path(d.path(), foreign), &state("x", 1, 900, 899, false, Some(0))).unwrap();
        let stale = session("e", 120, 120);
        host_state::write(&host_state::path(d.path(), stale), &state("e", 1, 90, 89, false, Some(0))).unwrap();
        // The game only appeared after Choumai closed (Proton download): start moves, exit code kept.
        let late = session("f", 0, 0);
        host_state::write(&host_state::path(d.path(), late), &state("f", 200, 500, 300, false, Some(3))).unwrap();
        // Still running: reattached with the host's larger playtime, file kept.
        let live = session("g", 60, 60);
        host_state::write(&host_state::path(d.path(), live), &state("g", 1, 1000, 999, true, None)).unwrap();

        let (reattached, closed) = recover_with(&db, &[p(77, 1, "game", Some("g"))], Utc::now(), Some(d.path())).unwrap();
        assert_eq!(reattached.len(), 1);
        assert_eq!((reattached[0].session_id, reattached[0].clock.played_s()), (live, 999));
        assert_eq!(reattached[0].state_file, Some(host_state::path(d.path(), live)));
        assert!(host_state::path(d.path(), live).exists());

        let row = |id: i64| -> (String, String, String, i64, Option<i32>) {
            db.with(|c| {
                Ok(c.query_row("SELECT status, started_at, ended_at, duration_s, exit_code FROM sessions WHERE id = ?1", [id], |r| {
                    Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
                })?)
            })
            .unwrap()
        };
        assert_eq!(row(ok), ("ok".into(), fmt(t0), fmt(at(600)), 599, Some(0)), "the game's real end, no Recovered badge");
        assert_eq!(row(died), ("recovered".into(), fmt(t0), fmt(at(300)), 299, None));
        // (No heartbeat yet, so Choumai hadn't seen the game: the start is the host's first sighting.)
        assert_eq!(row(short), ("failed".into(), fmt(at(1)), fmt(at(6)), 5, Some(1)));
        assert_eq!(row(foreign), ("recovered".into(), fmt(t0), fmt(at(60)), 60, None), "wrong marker: as before");
        assert_eq!(row(stale), ("recovered".into(), fmt(t0), fmt(at(120)), 120, None), "older than the heartbeat: as before");
        assert_eq!(row(late), ("ok".into(), fmt(at(200)), fmt(at(500)), 300, Some(3)));
        assert_eq!(closed.len(), 6);
        assert_eq!(closed.iter().find(|e| e.session_id == late).unwrap().started_at, fmt(at(200)));
        for id in [ok, died, short, foreign, stale, late] {
            assert!(!host_state::path(d.path(), id).exists(), "closed sessions' files are deleted");
        }
        assert_eq!(db.with(|c| crate::db::games::summary(c, 1)).unwrap().playtime_s, 599 + 299 + 60 + 120 + 300);
    }

    /// The tracker deletes a session's state file when it closes the session.
    #[test]
    fn tick_deletes_the_state_file_of_a_closed_session() {
        let d = tempfile::tempdir().unwrap();
        let (db, install) = setup();
        let t0 = Utc::now();
        let mut a = active(&db, install, t0);
        let file = d.path().join("1.json");
        std::fs::write(&file, b"{}").unwrap();
        a.state_file = Some(file.clone());
        let mut list = vec![a];
        let game = vec![p(50, 1, "game", Some("m"))];
        for s in (2..=20).step_by(2) {
            tick(&db, &mut list, &game, t0 + Duration::seconds(s)).unwrap();
        }
        assert!(file.exists());
        tick(&db, &mut list, &[], t0 + Duration::seconds(22)).unwrap();
        assert!(list.is_empty());
        assert!(!file.exists());
    }

    /// Review item 3 (0.3.1): a session that died while Choumai was closed keeps the playtime
    /// its last heartbeat counted, not "last heartbeat minus start" (which counts any sleep).
    #[test]
    fn recover_uses_stored_played_time() {
        let (db, install) = setup();
        let t0 = Utc::now() - Duration::hours(10);
        let id = db.with(|c| sessions::start(c, install, "gone", None, &fmt(t0))).unwrap();
        db.with(|c| sessions::heartbeat(c, id, &fmt(t0 + Duration::hours(8)), 600)).unwrap();
        let (reattached, closed) = recover(&db, &[], Utc::now()).unwrap();
        assert!(reattached.is_empty());
        assert_eq!((closed[0].status, closed[0].duration_s), ("recovered", 600));
        // A reattached session keeps counting from its stored playtime.
        let live = db.with(|c| sessions::start(c, install, "m", None, &fmt(t0))).unwrap();
        db.with(|c| sessions::heartbeat(c, live, &fmt(t0 + Duration::hours(8)), 900)).unwrap();
        let (reattached, _) = recover(&db, &[p(77, 1, "game", Some("m"))], Utc::now()).unwrap();
        assert_eq!((reattached[0].session_id, reattached[0].clock.played_s()), (live, 900));
    }

    fn setup() -> (Db, i64) {
        let db = Db::open_in_memory();
        let install = db
            .with(|c| {
                let g = crate::db::games::create(c, "G", None)?;
                crate::db::installs::add(c, g, &crate::db::installs::NewInstall { exe_path: "/fake/g/game.sh".into(), name: None })
            })
            .unwrap();
        (db, install)
    }

    fn active(db: &Db, install: i64, t0: DateTime<Utc>) -> Active {
        let id = db.with(|c| sessions::start(c, install, "m", None, &fmt(t0))).unwrap();
        Active::new(id, 1, install, "m".into(), None, t0)
    }

    #[test]
    fn tick_tracks_heartbeats_and_ends_at_last_seen() {
        let (db, install) = setup();
        let t0 = Utc::now();
        let mut list = vec![active(&db, install, t0)];
        let game = vec![p(50, 1, "game", Some("m"))];
        for s in (2..=60).step_by(2) {
            assert!(tick(&db, &mut list, &game, t0 + Duration::seconds(s)).unwrap().is_empty());
        }
        let beat: i64 = db.with(|c| Ok(c.query_row("SELECT duration_s FROM sessions", [], |r| r.get(0))?)).unwrap();
        assert!((30..=60).contains(&beat), "heartbeat wrote progress: {beat}");
        // The game exits; the next tick (2 s later) ends the session at the last sighting.
        let ended = tick(&db, &mut list, &[], t0 + Duration::seconds(62)).unwrap();
        assert_eq!(ended.len(), 1);
        assert_eq!((ended[0].status, ended[0].duration_s), ("ok", 60));
        assert!(list.is_empty());
        let (status, dur, ended_at): (String, i64, String) = db
            .with(|c| Ok(c.query_row("SELECT status, duration_s, ended_at FROM sessions", [], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?))
            .unwrap();
        assert_eq!((status.as_str(), dur), ("ok", 60));
        assert_eq!(ended_at, fmt(t0 + Duration::seconds(60)));
        // Playtime totals now include it.
        let total = db.with(|c| crate::db::games::summary(c, 1)).unwrap().playtime_s;
        assert_eq!(total, 60);
    }

    #[test]
    fn a_game_that_never_appears_fails_with_a_message() {
        let (db, install) = setup();
        let t0 = Utc::now();
        let mut list = vec![active(&db, install, t0)];
        let ended = tick(&db, &mut list, &[], t0 + Duration::seconds(2)).unwrap();
        assert_eq!(ended[0].status, "failed");
        assert!(ended[0].message.as_deref().unwrap().contains("didn't start"));
        assert_eq!(db.with(|c| crate::db::games::summary(c, 1)).unwrap().playtime_s, 0, "failed sessions don't count");
    }

    #[test]
    fn startup_reattaches_live_sessions_and_recovers_dead_ones() {
        let (db, install) = setup();
        let t0 = Utc::now() - Duration::hours(1);
        let live = active(&db, install, t0).session_id;
        let dead = db.with(|c| sessions::start(c, install, "gone", None, &fmt(t0))).unwrap();
        db.with(|c| sessions::heartbeat(c, dead, &fmt(t0 + Duration::seconds(600)), 600)).unwrap();
        let (reattached, closed) = recover(&db, &[p(77, 1, "game", Some("m"))], Utc::now()).unwrap();
        assert_eq!(reattached.iter().map(|a| a.session_id).collect::<Vec<_>>(), vec![live]);
        assert_eq!(closed.len(), 1);
        assert_eq!((closed[0].session_id, closed[0].status, closed[0].duration_s), (dead, "recovered", 600));
    }

    /// With the host gone from view (e.g. after an app restart), only marked
    /// processes count: an unmarked host lingering for Wine services doesn't.
    #[test]
    fn unmarked_host_does_not_keep_a_reattached_session_alive() {
        let procs = vec![p(10, 1, "choumai", None), p(23, 10, "wineserver", Some("m"))];
        assert!(members(&procs, "m", None).is_empty());
    }

    /// Real processes, real /proc scan, real tick loop: a launcher that exits at
    /// once, leaving a marked grandchild that runs ~1.5 s.
    #[cfg(target_os = "linux")]
    #[test]
    fn real_process_tree_is_tracked_until_the_last_process_exits() {
        let (db, install) = setup();
        let marker = format!("e2e-{}", std::process::id());
        let t0 = Utc::now();
        let host = std::process::Command::new("sh")
            .args(["-c", "(sleep 1.5) & exit 4"])
            .env(super::super::MARKER_ENV, &marker)
            .spawn()
            .unwrap();
        let id = db.with(|c| sessions::start(c, install, &marker, None, &fmt(t0))).unwrap();
        let mut list = vec![Active { host: Some(host), marker: marker.clone(), session_id: id, ..active(&db, install, t0) }];
        let mut ended = vec![];
        for _ in 0..40 {
            std::thread::sleep(std::time::Duration::from_millis(250));
            ended = tick(&db, &mut list, &scan(&[&marker]), Utc::now()).unwrap();
            if !ended.is_empty() {
                break;
            }
        }
        assert_eq!(ended.len(), 1, "session ended");
        let elapsed = (Utc::now() - t0).num_milliseconds();
        assert!(elapsed >= 1400, "kept tracking the grandchild after the launcher exited ({elapsed} ms)");
        assert_eq!(ended[0].status, "failed", "under 10 s");
        let code: Option<i32> = db.with(|c| Ok(c.query_row("SELECT exit_code FROM sessions WHERE id = ?1", [id], |r| r.get(0))?)).unwrap();
        assert_eq!(code, Some(4));
    }

    /// The real /proc scan finds a process by its marker.
    #[cfg(target_os = "linux")]
    #[test]
    fn scan_finds_marked_process() {
        let marker = format!("test-{}", std::process::id());
        let mut child = std::process::Command::new("sleep").arg("5").env(super::super::MARKER_ENV, &marker).spawn().unwrap();
        std::thread::sleep(std::time::Duration::from_millis(100));
        let found = members(&scan(&[&marker]), &marker, None);
        child.kill().ok();
        child.wait().ok();
        assert_eq!(found, vec![child.id()]);
    }
}
