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
    // Locale Emulator's loader (it exits once the game runs) and COM surrogates.
    "leproc.exe", "dllhost.exe",
    // Steam (0.5.0): what it wraps a game in, and what it runs before one.
    STEAM_WRAPPER, "steam", "gameoverlayui", "fossilize_replay", "iscriptevaluator.exe",
];

/// Added to the names of a process that is only part of how Steam starts a game
/// ([`is_steam_wrapper`]); such a process can be a plain `sh`.
const STEAM_WRAPPER: &str = "steam-launch-wrapper";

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
    /// The app Steam started it for (`SteamAppId` in its environment, 0.5.0).
    pub steam_app: Option<u32>,
}

/// Steam starts its games itself, so they can't carry our marker. Everything it starts for
/// a game carries `SteamAppId=<id>` instead, so that's what a Steam session's marker names.
const STEAM_MARKER: &str = "steam:";

/// How long a launch may wait for Steam to start the game (Steam starting, updating the
/// game, asking something). Preparations Steam is seen making don't count against it.
pub const STEAM_WAIT_SECS: i64 = 600;
/// Steam's preparations are gone and no game followed: give up after this many ticks
/// (Steam runs install scripts and the game one after the other, with a gap between them).
const STEAM_GAP_TICKS: u32 = 15;

pub fn steam_marker(app_id: u32) -> String {
    format!("{STEAM_MARKER}{app_id}")
}

/// The app a session's marker names, if it's a Steam session.
pub fn steam_app_of(marker: &str) -> Option<u32> {
    marker.strip_prefix(STEAM_MARKER)?.parse().ok()
}

/// The Steam client's own programs. They're never signalled, whatever they carry.
const STEAM_CLIENT: &[&str] = &["steam", "steam.sh", "steamwebhelper", "steam-runtime-launch-client"];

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
    // Windows programs (under Wine): browsers, viewers and crash reporters a game may open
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
    let steam_app = steam_app_of(marker);
    let ours = |p: &Proc| match steam_app {
        // A game Choumai started itself has its own marker, whatever Steam ID it carries.
        Some(app) => p.steam_app == Some(app) && p.marker.is_none(),
        None => p.marker.as_deref() == Some(marker),
    };
    let mut set: HashSet<u32> = procs.iter().filter(|p| ours(p)).map(|p| p.pid).collect();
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

/// The processes Stop signals in a Steam session. Stop: the game only, because ending the
/// container around it (`srt-bwrap`) would kill the game outright; the wrappers end by
/// themselves once it's gone. While only wrappers run, those. Force: everything of the
/// session. Never the Steam client.
pub fn steam_stop_targets(procs: &[Proc], marker: &str, force: bool) -> Vec<u32> {
    let (real, all) = classify(procs, marker, None);
    if !force && !real.is_empty() {
        return real;
    }
    let client = |pid: &u32| procs.iter().any(|p| p.pid == *pid && p.names.iter().any(|n| STEAM_CLIENT.contains(&n.as_str())));
    all.into_iter().filter(|pid| !client(pid)).collect()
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
    /// Steam was seen preparing the game (its wrappers ran).
    pub steam_prepared: bool,
    /// Stop was pressed before the game appeared.
    pub cancelled: bool,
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
    /// Launched through Steam (Stop closes such a game at once, so the UI says to save first).
    pub steam: bool,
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
            steam_prepared: false,
            cancelled: false,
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
            steam: self.is_steam(),
        }
    }

    pub fn is_steam(&self) -> bool {
        steam_app_of(&self.marker).is_some()
    }

    /// A Steam session whose game hasn't appeared: keep waiting? Counts the empty ticks.
    fn steam_may_still_start(&mut self, wrappers: bool, now: DateTime<Utc>) -> bool {
        if self.cancelled {
            return false;
        }
        if wrappers {
            self.steam_prepared = true;
            self.empty_ticks = 0;
            return true;
        }
        self.empty_ticks += 1;
        if self.steam_prepared {
            self.empty_ticks < STEAM_GAP_TICKS
        } else {
            (now - self.started).num_seconds() < STEAM_WAIT_SECS
        }
    }

    fn host_pid(&self) -> Option<u32> {
        self.host.as_ref().map(Child::id)
    }
}

/// Last lines of the game's log, for failure messages.
fn log_tail(path: &Option<PathBuf>) -> Option<String> {
    // Only the end, and lossily: a log can be megabytes and needn't be UTF-8 (`logs.rs`).
    let text = super::logs::tail(path.as_ref()?, super::logs::TAIL_READ)?;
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
        let steam = a.is_steam();
        if steam && !a.real_seen && a.steam_may_still_start(!all.is_empty(), now) {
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
        // (So may a Steam game's launcher, and there's no host to tell.)
        if (host_alive || (steam && a.real_seen)) && a.empty_ticks < 2 {
            i += 1;
            continue;
        }
        let (status, secs) = outcome(a.real_seen, a.clock.played_s());
        let message = (status == "failed").then(|| {
            let mut m = if steam && a.cancelled && !a.real_seen {
                "Stopped before the game started. If Steam still starts it, that time isn't tracked.".to_string()
            } else if steam && !a.real_seen {
                "Steam didn't start the game. Look at Steam's window: it may be asking something, or still be updating the game.".to_string()
            } else if !a.real_seen {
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
        // A Steam session's marker names the app, not the launch. If the watcher saw this one
        // end, a game running now was started again from Steam and isn't this session.
        let ended = a.is_steam() && host.as_ref().is_some_and(|h| h.first_seen.is_some() && !h.running);
        if alive && !ended {
            reattached.push(a);
            continue;
        }
        // Choumai was closed while Steam was still getting the game ready: go on waiting.
        let steam_pending = a.is_steam()
            && r.duration_s == 0
            && host.as_ref().is_none_or(|h| h.first_seen.is_none())
            && (0..STEAM_WAIT_SECS).contains(&(now - started).num_seconds());
        if steam_pending {
            a.real_seen = false;
            a.waiting = true;
            a.clock = PlayClock::new(started, 0);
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

/// Our user's processes, each with the session marker from its environment.
#[cfg(target_os = "linux")]
pub fn scan() -> Vec<Proc> {
    use std::os::unix::fs::MetadataExt;
    let uid = unsafe { libc::getuid() };
    let me = std::process::id();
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
            if is_steam_wrapper(&cmd) {
                names.push(STEAM_WRAPPER.into());
            }
        }
        let env = std::fs::read(base.join("environ")).unwrap_or_default();
        let var = |name: &str| {
            env.split(|b| *b == 0)
                .find_map(|kv| std::str::from_utf8(kv).ok()?.strip_prefix(name)?.strip_prefix('=').map(String::from))
        };
        let marker = var(super::MARKER_ENV);
        let steam_app = var("SteamAppId").and_then(|v| v.parse().ok());
        out.push(Proc { pid, ppid, names, marker, steam_app });
    }
    out
}

/// Part of how Steam starts a game, not the game: its command line still holds Steam's
/// `… reaper SteamLaunch AppId=<id> -- <the game's command>` (as one `sh -c` argument or as
/// separate ones), or it's a script of the Steam Linux Runtime or a program of Proton's. By
/// name alone these can be `sh`, `bash` or `wine`.
pub fn is_steam_wrapper(cmdline: &[u8]) -> bool {
    let text = String::from_utf8_lossy(cmdline);
    if text.contains("SteamLaunch AppId=") || text.contains("SteamLaunch\0AppId=") {
        return true;
    }
    if text.split('\0').take(2).any(|a| a.contains("/steamapps/common/SteamLinuxRuntime")) {
        return true;
    }
    // A program of Proton's own (`…/Proton 10.0/files/…/wine`, `…\\files\\share\\xalia\\xalia.exe`).
    let program = text.split('\0').next().unwrap_or_default().replace('\\', "/").to_lowercase();
    ["/steamapps/common/proton", "/compatibilitytools.d/"].iter().any(|t| program.split_once(t).is_some_and(|(_, rest)| rest.contains("/files/")))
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

#[cfg(not(target_os = "linux"))]
pub fn scan() -> Vec<Proc> {
    vec![]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Review item 14 (0.5.0): a failed game's last log lines reach the message even when the
    /// game printed non-UTF-8 text (Japanese games often print Shift-JIS), and only the end
    /// of a big log is read.
    #[test]
    fn log_tail_survives_non_utf8_and_big_logs() {
        let dir = tempfile::tempdir().unwrap();
        let sjis = dir.path().join("sjis.log");
        // "エラー" in Shift-JIS, then an ASCII line.
        std::fs::write(&sjis, b"[choumai] /games/x/game []\n\x83G\x83\x89\x81[: save\nTraceback: boom\n").unwrap();
        let tail = log_tail(&Some(sjis)).expect("a tail despite the encoding");
        assert!(tail.ends_with("Traceback: boom"), "{tail}");
        assert!(!tail.contains("[choumai] /games"), "header lines stay out");

        let big = dir.path().join("big.log");
        let mut text = "[choumai] header\n".to_string();
        for i in 0..200_000 {
            text.push_str(&format!("line {i}\n"));
        }
        std::fs::write(&big, &text).unwrap();
        assert_eq!(log_tail(&Some(big)).unwrap(), "line 199996\nline 199997\nline 199998\nline 199999");
    }
    use chrono::Duration;

    fn p(pid: u32, ppid: u32, name: &str, marker: Option<&str>) -> Proc {
        Proc { pid, ppid, names: vec![name.into()], steam_app: None, marker: marker.map(String::from) }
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
        let wine_path = Proc { pid: 5, ppid: 1, names: vec!["services.exe".into(), "services.exe".into()], steam_app: None, marker: Some("m".into()) };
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
        let long = Proc { pid: 5, ppid: 1, names: vec!["gnome-text-edit".into(), "gnome-text-editor".into()], steam_app: None, marker: None };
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
        let umu = Proc { pid: 1, ppid: 0, names: arg_names(b"/usr/bin/python3\0/usr/local/bin/umu-run\0g.exe\0"), steam_app: None, marker: None };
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
        let long = Proc { pid: 30, ppid: 20, names: vec!["somelongerganam".into(), "somelongergamename.exe".into()], steam_app: None, marker: None };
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
            ended = tick(&db, &mut list, &scan(), Utc::now()).unwrap();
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
        let found = members(&scan(), &marker, None);
        child.kill().ok();
        child.wait().ok();
        assert_eq!(found, vec![child.id()]);
    }

    // ── Steam (0.5.0) ────────────────────────────────────────────────────────

    fn sp(pid: u32, ppid: u32, cmd: &[u8], app: Option<u32>) -> Proc {
        let mut names = arg_names(cmd);
        if is_steam_wrapper(cmd) {
            names.push(STEAM_WRAPPER.into());
        }
        Proc { pid, ppid, names, steam_app: app, marker: None }
    }

    /// What Steam ran for a native game (recorded 2026-12-24, names invented), without the
    /// game itself (`steam_game`).
    fn steam_wrappers() -> Vec<Proc> {
        let a = Some(900010);
        vec![
            sp(10, 1, b"/home/u/.local/share/Steam/steamrt64/steam\0", None),
            sp(20, 10, b"steam-runtime-launch-client\0--alongside-steam\0--\0/s/bin/steam-runtime-supervisor\0--\0/bin/sh\0-c\0/s/steam-launch-wrapper -- /s/reaper SteamLaunch AppId=900010 -- '/s/common/Amber/Amber.sh'\0", a),
            sp(21, 11, b"/s/bin/steam-runtime-supervisor\0--\0/bin/sh\0-c\0/s/steam-launch-wrapper -- /s/reaper SteamLaunch AppId=900010 -- '/s/common/Amber/Amber.sh'\0", None),
            sp(22, 21, b"/bin/sh\0-c\0/s/steam-launch-wrapper -- /s/reaper SteamLaunch AppId=900010 -- '/s/common/Amber/Amber.sh'\0", a),
            sp(23, 22, b"/s/reaper\0SteamLaunch\0AppId=900010\0--\0/s/common/Amber/Amber.sh\0", a),
            sp(24, 23, b"/bin/bash\0/l/steamapps/common/SteamLinuxRuntime_soldier/_v2-entry-point\0--\0/s/common/Amber/Amber.sh\0", a),
            sp(25, 23, b"/l/steamapps/common/SteamLinuxRuntime_soldier/pressure-vessel/libexec/srt-bwrap\0--args\x0026\0", a),
            sp(26, 25, b"/usr/lib/pressure-vessel/from-host/libexec/steam-runtime-tools-0/pv-adverb\0--fd\x0011\0", a),
        ]
    }

    fn steam_game() -> Vec<Proc> {
        let mut v = steam_wrappers();
        v.push(sp(30, 26, b"/s/common/Amber/lib/linux-x86_64/Amber\0-EO\0/s/common/Amber/Amber.py\0", Some(900010)));
        v
    }

    fn steam_active(db: &Db, install: i64, t0: DateTime<Utc>) -> Active {
        let marker = steam_marker(900010);
        let id = db.with(|c| sessions::start(c, install, &marker, None, &fmt(t0))).unwrap();
        Active { waiting: true, ..Active::new(id, 1, install, marker, None, t0) }
    }

    #[test]
    fn steam_session_is_the_game_not_its_wrappers() {
        let m = steam_marker(900010);
        assert_eq!(steam_app_of(&m), Some(900010));
        assert_eq!((steam_app_of("0b1c-uuid"), steam_app_of("steam:x")), (None, None));
        assert!(members(&steam_wrappers(), &m, None).is_empty(), "Steam's sh, bash, reaper and container aren't the game");
        assert_eq!(members(&steam_game(), &m, None), vec![30]);
        // The game's own launch script is the game.
        assert_eq!(members(&[sp(5, 1, b"/bin/sh\0/s/common/Amber/Amber.sh\0", Some(900010))], &m, None), vec![5]);
        // Another app, and a game Choumai started itself that carries the ID, aren't this session.
        assert!(members(&[sp(5, 1, b"other\0", Some(5))], &m, None).is_empty());
        let own = Proc { marker: Some("uuid".into()), ..sp(5, 1, b"game\0", Some(900010)) };
        assert!(members(std::slice::from_ref(&own), &m, None).is_empty());
        assert_eq!(members(&[own], "uuid", None), vec![5]);
    }

    /// What Steam ran for a Windows game with Proton (recorded 2026-12-24, names invented).
    #[test]
    fn steam_session_with_proton_is_the_game_not_wine_or_proton() {
        let a = Some(900020);
        let m = steam_marker(900020);
        let mut procs = vec![
            sp(27, 26, b"python3\0/l/steamapps/common/Proton - Experimental/proton\0waitforexitandrun\0/l/steamapps/common/Zenith/Zen.exe\0", a),
            sp(28, 27, b"/l/steamapps/common/Proton - Experimental/files/lib//wine/x86_64-unix/wine\0c:\\windows\\system32\\steam.exe\0/l/steamapps/common/Zenith/Zen.exe\0", a),
            sp(29, 26, b"c:\\windows\\system32\\steam.exe\0/l/steamapps/common/Zenith/Zen.exe\0", a),
            sp(31, 26, b"\\\\?\\S:\\steamapps\\common\\Proton - Experimental\\files\\share\\wine/../xalia/xalia.exe\0", a),
            sp(32, 26, b"/home/u/.local/share/Steam/compatibilitytools.d/GE-Proton10-4/files/bin/wine\0x.exe\0", a),
        ];
        for (n, exe) in ["wineboot.exe", "services.exe", "winedevice.exe", "plugplay.exe", "svchost.exe", "tabtip.exe", "rpcss.exe", "explorer.exe"].iter().enumerate() {
            procs.push(sp(40 + n as u32, 26, format!("C:\\windows\\system32\\{exe}\0").as_bytes(), a));
        }
        procs.push(sp(50, 26, b"/usr/lib/wine/wineserver\0", a));
        assert!(members(&procs, &m, None).is_empty(), "Proton getting ready isn't the game");
        procs.push(sp(60, 26, b"S:\\steamapps\\common\\Zenith\\Zen.exe\0", a));
        assert_eq!(members(&procs, &m, None), vec![60]);
        assert_eq!(steam_stop_targets(&procs, &m, false), vec![60]);
        // Not Proton's: a game whose name starts like it, and the system's Wine.
        assert!(!is_steam_wrapper(b"/l/steamapps/common/Proton Pulse/game.x86_64\0"));
        assert!(!is_steam_wrapper(b"/usr/bin/wine\0/games/files/x.exe\0"));
    }

    #[test]
    fn steam_stop_signals_the_game_and_never_steam() {
        let m = steam_marker(900010);
        assert_eq!(steam_stop_targets(&steam_game(), &m, false), vec![30], "not the container: that would kill the game outright");
        assert_eq!(steam_stop_targets(&steam_game(), &m, true), vec![22, 23, 24, 25, 26, 30], "force: the wrappers too, not Steam's client");
        assert_eq!(steam_stop_targets(&steam_wrappers(), &m, false), vec![22, 23, 24, 25, 26], "still preparing");
        // Even a Steam client that carries the ID is left alone.
        assert!(steam_stop_targets(&[sp(10, 1, b"/s/steamrt64/steam\0", Some(900010))], &m, true).is_empty());
        assert!(steam_stop_targets(&[], &m, true).is_empty());
    }

    #[test]
    fn steam_launch_waits_counts_from_the_game_and_ends_with_it() {
        let (db, install) = setup();
        let t0 = Utc::now();
        let at = |s: i64| t0 + Duration::seconds(s);
        let mut list = vec![steam_active(&db, install, t0)];
        // Steam starts (nothing yet), prepares the game, and it appears after 100 s.
        for s in (2..=60).step_by(2) {
            assert!(tick(&db, &mut list, &[], at(s)).unwrap().is_empty(), "waiting at {s} s");
        }
        for s in (62..100).step_by(2) {
            assert!(tick(&db, &mut list, &steam_wrappers(), at(s)).unwrap().is_empty());
        }
        assert!(list[0].waiting);
        let ev = tick(&db, &mut list, &steam_game(), at(100)).unwrap();
        assert_eq!((ev[0].state, ev[0].waiting, ev[0].steam, ev[0].started_at.as_str()), ("running", false, true, fmt(at(100)).as_str()));
        for s in (102..=140).step_by(2) {
            tick(&db, &mut list, &steam_game(), at(s)).unwrap();
        }
        // One missed look isn't the end (a launcher handing over); two are, wrappers or not.
        assert!(tick(&db, &mut list, &steam_wrappers(), at(142)).unwrap().is_empty());
        let ev = tick(&db, &mut list, &steam_wrappers(), at(144)).unwrap();
        assert_eq!((ev[0].state, ev[0].status, ev[0].duration_s), ("ended", "ok", 40));
        assert!(list.is_empty());
    }

    #[test]
    fn steam_launch_gives_up_after_the_wait_a_failed_start_or_stop() {
        let (db, install) = setup();
        let t0 = Utc::now();
        let at = |s: i64| t0 + Duration::seconds(s);
        let message = |ev: Vec<SessionEvent>| {
            assert_eq!((ev.len(), ev[0].status, ev[0].duration_s), (1, "failed", 0));
            ev[0].message.clone().unwrap()
        };
        // Steam never does anything.
        let mut list = vec![steam_active(&db, install, t0)];
        assert!(tick(&db, &mut list, &[], at(STEAM_WAIT_SECS - 1)).unwrap().is_empty());
        assert!(message(tick(&db, &mut list, &[], at(STEAM_WAIT_SECS)).unwrap()).starts_with("Steam didn't start the game"));
        // Preparing for longer than that is fine; once it stops without a game, 30 s are enough.
        let mut list = vec![steam_active(&db, install, t0)];
        assert!(tick(&db, &mut list, &steam_wrappers(), at(2 * STEAM_WAIT_SECS)).unwrap().is_empty());
        for n in 1..STEAM_GAP_TICKS as i64 {
            assert!(tick(&db, &mut list, &[], at(2 * STEAM_WAIT_SECS + 2 * n)).unwrap().is_empty());
        }
        assert!(message(tick(&db, &mut list, &[], at(2 * STEAM_WAIT_SECS + 30)).unwrap()).starts_with("Steam didn't start the game"));
        // Stop before the game appeared.
        let mut list = vec![Active { cancelled: true, ..steam_active(&db, install, t0) }];
        assert!(message(tick(&db, &mut list, &steam_wrappers(), at(4)).unwrap()).starts_with("Stopped before the game started"));
    }

    #[test]
    fn steam_sessions_reattach_or_go_on_waiting_after_a_restart() {
        let (db, install) = setup();
        let now = Utc::now();
        let id = steam_active(&db, install, now - Duration::hours(1)).session_id;
        db.with(|c| sessions::heartbeat(c, id, &fmt(now - Duration::minutes(5)), 1800)).unwrap();
        let (re, closed) = recover(&db, &steam_game(), now).unwrap();
        assert_eq!((re.len(), closed.len(), re[0].clock.played_s(), re[0].waiting), (1, 0, 1800, false));
        // The game is gone: closed at the last heartbeat.
        let (re, closed) = recover(&db, &steam_wrappers(), now).unwrap();
        assert_eq!((re.len(), closed[0].status, closed[0].duration_s), (0, "recovered", 1800));
        // Closed right after the launch: still waiting for Steam, and the game then counts.
        steam_active(&db, install, now - Duration::seconds(30));
        let (mut re, closed) = recover(&db, &[], now).unwrap();
        assert_eq!((re.len(), closed.len(), re[0].waiting, re[0].real_seen), (1, 0, true, false));
        assert!(tick(&db, &mut re, &steam_game(), now + Duration::seconds(2)).unwrap().iter().any(|e| e.state == "running" && !e.waiting));
        re.clear();
        db.with(|c| Ok(c.execute("DELETE FROM sessions", [])?)).unwrap();
        // Too long ago to still be starting.
        steam_active(&db, install, now - Duration::seconds(STEAM_WAIT_SECS + 1));
        let (re, closed) = recover(&db, &[], now).unwrap();
        assert_eq!((re.len(), closed[0].status), (0, "failed"));
    }

    #[test]
    fn steam_sessions_use_the_watchers_record_of_the_time_choumai_was_closed() {
        use super::super::host_state::{self, HostState};
        let (db, install) = setup();
        let d = tempfile::tempdir().unwrap();
        let now = Utc::now();
        let start = now - Duration::minutes(50);
        // Choumai saw the first 30 s, then was closed.
        let session = |state: HostState| {
            db.with(|c| Ok(c.execute("DELETE FROM sessions", [])?)).unwrap();
            let id = steam_active(&db, install, start).session_id;
            db.with(|c| sessions::heartbeat(c, id, &fmt(start + Duration::seconds(30)), 30)).unwrap();
            host_state::write(&host_state::path(d.path(), id), &state).unwrap();
            id
        };
        let state = |last: DateTime<Utc>, played_s: i64, running: bool| HostState {
            version: host_state::VERSION,
            marker: steam_marker(900010),
            first_seen: Some(fmt(start)),
            last_seen: Some(fmt(last)),
            played_s,
            running,
            host_exited: false,
            exit_code: None,
        };
        // Still running: the time meanwhile counts.
        session(state(now, 2900, true));
        let (re, closed) = recover_with(&db, &steam_game(), now, Some(d.path())).unwrap();
        assert_eq!((re.len(), closed.len(), re[0].clock.played_s()), (1, 0, 2900));
        // Ended while Choumai was closed: its real end, no Recovered badge.
        let end = start + Duration::minutes(20);
        let id = session(state(end, 1200, false));
        let (re, closed) = recover_with(&db, &[], now, Some(d.path())).unwrap();
        assert_eq!((re.len(), closed[0].status, closed[0].duration_s), (0, "ok", 1200));
        let ended_at: String = db.with(|c| Ok(c.query_row("SELECT ended_at FROM sessions WHERE id = ?1", [id], |r| r.get(0))?)).unwrap();
        assert_eq!(ended_at, fmt(end));
        assert!(!host_state::path(d.path(), id).exists());
        // Ended, then started again from Steam directly: that isn't this session.
        session(state(end, 1200, false));
        let (re, closed) = recover_with(&db, &steam_game(), now, Some(d.path())).unwrap();
        assert_eq!((re.len(), closed[0].status, closed[0].duration_s), (0, "ok", 1200));
    }

    /// Real /proc: a process is found by the `SteamAppId` in its environment.
    #[cfg(target_os = "linux")]
    #[test]
    fn scan_finds_a_steam_game_by_its_app_id() {
        let app = 4_000_000_000 + std::process::id() % 100_000_000; // no real app has such an ID
        let mut child = std::process::Command::new("sleep").arg("5").env("SteamAppId", app.to_string()).env_remove(super::super::MARKER_ENV).spawn().unwrap();
        std::thread::sleep(std::time::Duration::from_millis(100));
        let found = members(&scan(), &steam_marker(app), None);
        child.kill().ok();
        child.wait().ok();
        assert_eq!(found, vec![child.id()]);
    }

    /// What the tracker sees of a Steam game running right now (reads /proc only):
    /// `CHOUMAI_STEAM_APP=<id> cargo test this_computers_running_steam_game -- --ignored --nocapture`
    #[cfg(target_os = "linux")]
    #[test]
    #[ignore]
    fn this_computers_running_steam_game() {
        let m = steam_marker(std::env::var("CHOUMAI_STEAM_APP").unwrap().parse().unwrap());
        let procs = scan();
        let (real, all) = classify(&procs, &m, None);
        for p in procs.iter().filter(|p| all.contains(&p.pid)) {
            println!("{} {} {:?}", p.pid, if real.contains(&p.pid) { "GAME   " } else { "wrapper" }, p.names);
        }
        println!("Stop would signal {:?}", steam_stop_targets(&procs, &m, false));
    }
}
