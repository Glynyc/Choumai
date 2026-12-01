//! The desktop-session variables a game needs to open a window and talk to the
//! session: DISPLAY, WAYLAND_DISPLAY, XAUTHORITY, XDG_RUNTIME_DIR and
//! DBUS_SESSION_BUS_ADDRESS.
//!
//! Choumai passes on its own values when it has them. When it was started without
//! them (from a service, a script or an IDE), they're found from the running
//! session instead: the runtime dir `/run/user/$UID`, its `wayland-*` socket and
//! `bus`, and the X server (XWayland on Plasma) with its `-auth` file, or else
//! `/tmp/.X11-unix/X<n>` and `/run/user/$UID/xauth_*`.

use std::path::{Path, PathBuf};

pub const VARS: &[&str] = &["DISPLAY", "WAYLAND_DISPLAY", "XAUTHORITY", "XDG_RUNTIME_DIR", "DBUS_SESSION_BUS_ADDRESS"];

/// Where to look. `env` is Choumai's own environment in the app, a map in tests.
pub struct Probe<'a> {
    pub env: &'a dyn Fn(&str) -> Option<String>,
    pub uid: u32,
    /// `/run/user`
    pub run_root: PathBuf,
    /// `/tmp/.X11-unix`
    pub x11_dir: PathBuf,
    pub home: Option<PathBuf>,
    /// Command lines of our user's X servers (Xwayland / Xorg).
    pub x_servers: Vec<Vec<String>>,
}

pub const NO_DISPLAY: &str = "Couldn't find a graphical display to open the game on: \
Choumai has no DISPLAY or WAYLAND_DISPLAY, and no Wayland socket in /run/user/<uid> or X server in /tmp/.X11-unix was found.\n\n\
Start Choumai from your desktop session (app menu or a terminal inside Plasma) and try again.";

/// `KEY=value` pairs to give the game, or an error when there's no display at all.
pub fn detect(p: &Probe) -> Result<Vec<(String, String)>, String> {
    let get = |k: &str| (p.env)(k).filter(|v| !v.trim().is_empty());
    let mut out = vec![];

    let runtime = get("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .or_else(|| Some(p.run_root.join(p.uid.to_string())).filter(|d| d.is_dir()));

    let wayland = get("WAYLAND_DISPLAY").or_else(|| runtime.as_deref().and_then(wayland_socket));

    // An X server's own command line gives both its display and its auth file.
    let servers: Vec<(Option<String>, Option<String>)> = p.x_servers.iter().map(|a| parse_x_args(a)).collect();
    let display = get("DISPLAY")
        .or_else(|| servers.iter().find_map(|(d, _)| d.clone()))
        .or_else(|| lowest_x_socket(&p.x11_dir));
    let xauth = display.as_ref().and_then(|d| {
        get("XAUTHORITY")
            .or_else(|| servers.iter().find(|(sd, _)| sd.as_deref() == Some(d.as_str())).and_then(|(_, a)| a.clone()))
            .or_else(|| servers.iter().find_map(|(_, a)| a.clone()))
            .or_else(|| runtime.as_deref().and_then(newest_xauth))
            .or_else(|| p.home.as_ref().map(|h| h.join(".Xauthority")).filter(|f| f.is_file()).map(path_str))
    });
    let bus = get("DBUS_SESSION_BUS_ADDRESS")
        .or_else(|| runtime.as_ref().map(|r| r.join("bus")).filter(|b| b.exists()).map(|b| format!("unix:path={}", b.display())));

    if display.is_none() && wayland.is_none() {
        return Err(NO_DISPLAY.to_owned());
    }
    for (k, v) in [
        ("DISPLAY", display),
        ("WAYLAND_DISPLAY", wayland),
        ("XAUTHORITY", xauth),
        ("XDG_RUNTIME_DIR", runtime.map(path_str)),
        ("DBUS_SESSION_BUS_ADDRESS", bus),
    ] {
        if let Some(v) = v {
            out.push((k.to_owned(), v));
        }
    }
    Ok(out)
}

fn path_str(p: PathBuf) -> String {
    p.to_string_lossy().into_owned()
}

/// `Xwayland :0 -auth /run/user/1000/xauth_x -listenfd 5` → (":0", "/run/user/1000/xauth_x").
pub fn parse_x_args(args: &[String]) -> (Option<String>, Option<String>) {
    let display = args
        .iter()
        .skip(1)
        .find(|a| a.strip_prefix(':').is_some_and(|n| !n.is_empty() && n.split('.').next().unwrap().chars().all(|c| c.is_ascii_digit())))
        .cloned();
    let auth = args.windows(2).find(|w| w[0] == "-auth").map(|w| w[1].clone());
    (display, auth)
}

/// `wayland-0` (not `wayland-0.lock`), lowest name first.
fn wayland_socket(runtime: &Path) -> Option<String> {
    let mut names: Vec<String> = std::fs::read_dir(runtime)
        .ok()?
        .flatten()
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|n| n.starts_with("wayland-") && !n.ends_with(".lock"))
        .collect();
    names.sort();
    names.into_iter().next()
}

/// `/tmp/.X11-unix/X0` → `:0`.
fn lowest_x_socket(dir: &Path) -> Option<String> {
    std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .filter_map(|e| e.file_name().to_str()?.strip_prefix('X')?.parse::<u32>().ok())
        .min()
        .map(|n| format!(":{n}"))
}

fn newest_xauth(runtime: &Path) -> Option<String> {
    std::fs::read_dir(runtime)
        .ok()?
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().starts_with("xauth_"))
        .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
        .max()
        .map(|(_, p)| path_str(p))
}

/// Command lines of our user's Xwayland/Xorg processes.
#[cfg(target_os = "linux")]
fn x_servers(uid: u32) -> Vec<Vec<String>> {
    use std::os::unix::fs::MetadataExt;
    let Ok(rd) = std::fs::read_dir("/proc") else { return vec![] };
    rd.flatten()
        .filter(|e| e.file_name().to_str().is_some_and(|s| s.bytes().all(|b| b.is_ascii_digit())))
        .filter(|e| e.metadata().map(|m| m.uid() == uid).unwrap_or(false))
        .filter(|e| {
            std::fs::read_to_string(e.path().join("comm"))
                .map(|c| matches!(c.trim().to_lowercase().as_str(), "xwayland" | "xorg" | "x"))
                .unwrap_or(false)
        })
        .filter_map(|e| std::fs::read(e.path().join("cmdline")).ok())
        .map(|c| c.split(|b| *b == 0).filter(|a| !a.is_empty()).map(|a| String::from_utf8_lossy(a).into_owned()).collect())
        .collect()
}

/// The real session's variables, for a launch.
#[cfg(target_os = "linux")]
pub fn current() -> Result<Vec<(String, String)>, String> {
    // SAFETY: getuid has no preconditions.
    let uid = unsafe { libc::getuid() };
    let env = |k: &str| std::env::var(k).ok();
    detect(&Probe {
        env: &env,
        uid,
        run_root: "/run/user".into(),
        x11_dir: "/tmp/.X11-unix".into(),
        home: std::env::var_os("HOME").map(PathBuf::from),
        x_servers: x_servers(uid),
    })
}

#[cfg(not(target_os = "linux"))]
pub fn current() -> Result<Vec<(String, String)>, String> {
    Ok(vec![])
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn probe<'a>(env: &'a dyn Fn(&str) -> Option<String>, root: &Path, servers: Vec<Vec<String>>) -> Probe<'a> {
        Probe {
            env,
            uid: 1000,
            run_root: root.join("run"),
            x11_dir: root.join("x11"),
            home: Some(root.join("home")),
            x_servers: servers,
        }
    }

    fn get<'a>(v: &'a [(String, String)], k: &str) -> Option<&'a str> {
        v.iter().find(|(key, _)| key == k).map(|(_, v)| v.as_str())
    }

    #[test]
    fn inherited_values_win() {
        let d = tempfile::tempdir().unwrap();
        let map: HashMap<&str, &str> = HashMap::from([
            ("DISPLAY", ":1"),
            ("WAYLAND_DISPLAY", "wayland-1"),
            ("XAUTHORITY", "/x/auth"),
            ("XDG_RUNTIME_DIR", "/r"),
            ("DBUS_SESSION_BUS_ADDRESS", "unix:path=/r/bus"),
        ]);
        let env = |k: &str| map.get(k).map(|s| s.to_string());
        let v = detect(&probe(&env, d.path(), vec![])).unwrap();
        assert_eq!(v.len(), 5);
        assert_eq!(get(&v, "DISPLAY"), Some(":1"));
        assert_eq!(get(&v, "XAUTHORITY"), Some("/x/auth"));
    }

    // Linux desktop sessions only (Unix paths: `/run/user/1000`).
    #[cfg(unix)]
    #[test]
    fn detects_everything_from_the_running_session() {
        let d = tempfile::tempdir().unwrap();
        let run = d.path().join("run/1000");
        std::fs::create_dir_all(&run).unwrap();
        for f in ["wayland-0", "wayland-0.lock", "bus", "xauth_old"] {
            std::fs::write(run.join(f), "").unwrap();
        }
        std::fs::create_dir_all(d.path().join("x11")).unwrap();
        std::fs::write(d.path().join("x11/X1"), "").unwrap();
        let env = |_: &str| None;
        let xw: Vec<String> = ["/usr/bin/Xwayland", ":1", "-auth", "/run/user/1000/xauth_kwin", "-listenfd", "5"]
            .map(String::from)
            .to_vec();
        let v = detect(&probe(&env, d.path(), vec![xw])).unwrap();
        assert_eq!(get(&v, "DISPLAY"), Some(":1"));
        assert_eq!(get(&v, "XAUTHORITY"), Some("/run/user/1000/xauth_kwin"), "the X server's own auth file");
        assert_eq!(get(&v, "WAYLAND_DISPLAY"), Some("wayland-0"));
        assert_eq!(get(&v, "XDG_RUNTIME_DIR"), Some(run.to_str().unwrap()));
        assert_eq!(get(&v, "DBUS_SESSION_BUS_ADDRESS"), Some(format!("unix:path={}", run.join("bus").display()).as_str()));

        // No X server process visible: the X socket and the newest xauth_* file.
        let v = detect(&probe(&env, d.path(), vec![])).unwrap();
        assert_eq!(get(&v, "DISPLAY"), Some(":1"));
        assert_eq!(get(&v, "XAUTHORITY"), Some(run.join("xauth_old").to_str().unwrap()));

        // DISPLAY inherited, XAUTHORITY missing (the reported case): auth is still found.
        let env = |k: &str| (k == "DISPLAY").then(|| ":1".to_string());
        let v = detect(&probe(&env, d.path(), vec![])).unwrap();
        assert!(get(&v, "XAUTHORITY").is_some());
    }

    #[test]
    fn no_display_is_a_clear_error() {
        let d = tempfile::tempdir().unwrap();
        let env = |_: &str| None;
        let e = detect(&probe(&env, d.path(), vec![])).unwrap_err();
        assert!(e.contains("graphical display"), "{e}");
    }

    #[test]
    fn parses_x_server_args() {
        let a = |s: &[&str]| s.iter().map(|x| x.to_string()).collect::<Vec<_>>();
        assert_eq!(parse_x_args(&a(&["Xwayland", ":0", "-auth", "/a"])), (Some(":0".into()), Some("/a".into())));
        assert_eq!(parse_x_args(&a(&["Xorg", "-nolisten", "tcp", ":12.0"])), (Some(":12.0".into()), None));
        assert_eq!(parse_x_args(&a(&["Xwayland", "-rootless"])), (None, None));
    }
}
