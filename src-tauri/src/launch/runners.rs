//! Turns an install into a launch for its runner (Phase 5):
//!
//! - `native`: the Linux launcher itself (scripts via their interpreter).
//! - `wine`:   `wine <exe>` with `WINEPREFIX`.
//! - `umu`:    `umu-run <exe>` with `WINEPREFIX`, `GAMEID=umu-0` and `PROTONPATH`
//!   (default `GE-Proton`: umu downloads the latest GE-Proton on first use).
//!
//! Environment, in order (later wins): the desktop session (added by the caller),
//! the runner's own variables, the Japanese locale, the install's env, the
//! session marker. The install's wrapper command (`extra_args`, e.g.
//! `gamemoderun`) goes in front of everything.

use std::path::{Path, PathBuf};

use super::command::{exe_and_cwd, native_program, split_args, LaunchSpec};
use crate::db::installs::InstallInfo;
use crate::error::{AppError, AppResult};

pub const SHARED_PREFIX: &str = "default";
pub const DEFAULT_PROTON: &str = "GE-Proton";
pub const UMU_GAMEID: &str = "umu-0";
pub const JA_LOCALE: &str = "ja_JP.UTF-8";

pub const WINE_MISSING: &str = "Wine isn't installed (no `wine` on PATH). Install it with:\n  sudo dnf install wine\n\nor switch this install's Compatibility layer to Proton (umu-launcher).";
/// umu-launcher's releases page: its zipapp is the way to install it on Fedora (no package).
pub const UMU_RELEASES: &str = "https://github.com/Open-Wine-Components/umu-launcher/releases";

/// How to install umu-launcher from its zipapp (Settings → Wine / Proton and the LAUNCH error).
/// A macro so both texts can be built with `concat!`.
macro_rules! umu_install {
    () => {
        "# umu-launcher isn't in Fedora's repos: download umu-launcher-<version>-zipapp.tar from\n\
         # https://github.com/Open-Wine-Components/umu-launcher/releases, then:\n\
         tar -xf umu-launcher-*-zipapp.tar\n\
         sudo install -m 755 umu/umu-run /usr/local/bin/umu-run"
    };
}
pub const UMU_INSTALL: &str = umu_install!();
pub const UMU_MISSING: &str = concat!(
    "umu-launcher wasn't found (no `umu-run` on PATH, in /usr/local/bin or ~/.local/bin). Install it from its zipapp:\n",
    umu_install!(),
    "\n\nor switch this install's Compatibility layer to Wine."
);

/// Locale Emulator's releases page (Windows: the Japanese locale option needs it).
pub const LE_RELEASES: &str = "https://github.com/xupefei/Locale-Emulator/releases";
pub const LE_MISSING: &str = "\"Japanese locale\" is on, but Locale Emulator wasn't found.\n\nDownload it from https://github.com/xupefei/Locale-Emulator/releases, unpack it, and pick its LEProc.exe in Settings → Compatibility. Or turn off \"Japanese locale\" for this install.";
pub const LINUX_ON_WINDOWS: &str =
    "This is a Linux launcher (.sh script or Linux program), which can't run on Windows. Edit the install and pick the game's Windows .exe.";

pub struct Ctx<'a> {
    /// `<data>/prefixes`
    pub prefixes_dir: PathBuf,
    /// Finds a tool like `wine` or `umu-run` (`util::find_tool` in the app).
    pub find: &'a dyn Fn(&str) -> Option<PathBuf>,
    /// Windows: Locale Emulator's `LEProc.exe`, if found (`find_locale_emulator`).
    pub locale_emulator: Option<PathBuf>,
}

/// Locale Emulator's `LEProc.exe`: the path picked in Settings if it exists, else the usual
/// places (next to Choumai, Program Files, `%LOCALAPPDATA%\Programs`, PATH). LE is portable,
/// so there's no install record to read.
pub fn find_locale_emulator(configured: Option<&str>) -> Option<PathBuf> {
    if let Some(p) = configured.map(str::trim).filter(|p| !p.is_empty()).map(PathBuf::from) {
        if p.is_file() {
            return Some(p);
        }
    }
    let var = |k: &str| std::env::var_os(k).map(PathBuf::from);
    let mut dirs: Vec<PathBuf> = vec![];
    if let Some(me) = std::env::current_exe().ok().and_then(|p| p.parent().map(Path::to_path_buf)) {
        dirs.push(me.join("Locale Emulator"));
    }
    for (k, sub) in [("ProgramFiles", ""), ("ProgramFiles(x86)", ""), ("LOCALAPPDATA", "Programs")] {
        if let Some(base) = var(k) {
            dirs.push(base.join(sub).join("Locale Emulator"));
        }
    }
    dirs.into_iter()
        .map(|d| d.join("LEProc.exe"))
        .find(|p| p.is_file())
        .or_else(|| crate::util::find_in_path("LEProc.exe"))
}

/// What a Windows install runs: the exe (or batch file) itself, a shortcut through
/// `cmd /c start` (so the game it opens is still a child of the session), and with
/// "Japanese locale" the exe through Locale Emulator (`LEProc.exe -run <exe> …`).
fn windows_target(install: &InstallInfo, exe: &Path, ctx: &Ctx) -> AppResult<(PathBuf, Vec<String>)> {
    if install.platform == "lin" || crate::db::installs::detect_platform(exe) == "lin" {
        return Err(AppError::msg(LINUX_ON_WINDOWS));
    }
    let ext = exe.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    let path = exe.to_string_lossy().into_owned();
    if install.japanese_locale {
        if !matches!(ext.as_str(), "exe" | "com") {
            return Err(AppError::msg(
                "Locale Emulator can only start .exe files. Point this install at the game's .exe, or turn off \"Japanese locale\".",
            ));
        }
        let le = ctx.locale_emulator.clone().ok_or_else(|| AppError::msg(LE_MISSING))?;
        return Ok((le, vec!["-run".into(), path]));
    }
    match ext.as_str() {
        // Rust's std runs batch files through cmd.exe with safe quoting.
        "exe" | "com" | "bat" | "cmd" => Ok((exe.to_path_buf(), vec![])),
        "lnk" => {
            let cmd = std::env::var_os("ComSpec").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("cmd.exe"));
            Ok((cmd, vec!["/c".into(), "start".into(), String::new(), path]))
        }
        _ => Err(AppError::msg(format!(
            "This isn't a Windows program (.exe, .bat or .lnk):\n{}\n\nEdit the install and pick the game's .exe.",
            exe.display()
        ))),
    }
}

/// The install's Wine prefix: its own path if set, else the shared one.
pub fn prefix_for(install: &InstallInfo, prefixes_dir: &Path) -> PathBuf {
    match install.prefix_path.as_deref().map(str::trim).filter(|p| !p.is_empty()) {
        Some(p) => PathBuf::from(p),
        None => prefixes_dir.join(SHARED_PREFIX),
    }
}

/// `PROTONPATH` for umu: the install's choice, else GE-Proton.
pub fn proton_for(install: &InstallInfo) -> String {
    install.proton_path.as_deref().map(str::trim).filter(|p| !p.is_empty()).unwrap_or(DEFAULT_PROTON).to_owned()
}

fn is_windows_file(exe: &Path) -> bool {
    exe.extension()
        .is_some_and(|e| ["exe", "bat", "cmd", "com", "lnk", "msi"].iter().any(|w| e.eq_ignore_ascii_case(w)))
}

/// Wine needs a helper for files that aren't programs: batch files via `cmd`,
/// shortcuts via `start`, installers via `msiexec`.
fn wine_target(exe: &Path) -> Vec<String> {
    let path = exe.to_string_lossy().into_owned();
    let ext = exe.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    match ext.as_str() {
        "bat" | "cmd" => vec!["cmd".into(), "/c".into(), path],
        "lnk" => vec!["start".into(), "/unix".into(), path],
        "msi" => vec!["msiexec".into(), "/i".into(), path],
        _ => vec![path],
    }
}

fn kv(k: &str, v: impl Into<String>) -> (String, String) {
    (k.to_owned(), v.into())
}

/// The full launch for an install. Doesn't touch the disk (the caller creates the prefix).
pub fn build(install: &InstallInfo, marker: &str, log: Option<PathBuf>, ctx: &Ctx) -> AppResult<LaunchSpec> {
    build_for(install, marker, log, ctx, cfg!(windows))
}

/// `build` for Windows (`windows = true`: every install runs natively, whatever runner it
/// was given on Linux; the stored runner is kept) or Linux.
pub fn build_for(install: &InstallInfo, marker: &str, log: Option<PathBuf>, ctx: &Ctx, windows: bool) -> AppResult<LaunchSpec> {
    let (exe, cwd) = exe_and_cwd(install)?;
    let mut env: Vec<(String, String)> = vec![];
    let (program, mut args) = if windows {
        windows_target(install, &exe, ctx)?
    } else {
        linux_target(install, &exe, ctx, &mut env)?
    };
    args.extend(split_args(&install.launch_args)?);

    // Windows has no per-process locale variables: Locale Emulator does that job.
    if install.japanese_locale && !windows {
        env.push(kv("LANG", JA_LOCALE));
        env.push(kv("LC_ALL", JA_LOCALE));
    }
    env.extend(install.env.iter().map(|(k, v)| (k.clone(), v.clone())));
    env.push(kv(super::MARKER_ENV, marker));

    // Wrapper command in front: `gamemoderun mangohud` + the launch.
    let wrapper = split_args(&install.extra_args)?;
    let (program, args) = match wrapper.split_first() {
        None => (program, args),
        Some((w, rest)) => {
            let wp = if w.contains('/') || w.contains('\\') { PathBuf::from(w) } else { (ctx.find)(w).unwrap_or_else(|| PathBuf::from(w)) };
            let mut all: Vec<String> = rest.to_vec();
            all.push(program.to_string_lossy().into_owned());
            all.extend(args);
            (wp, all)
        }
    };
    Ok(LaunchSpec { program, args, cwd, env, log, state: None })
}

/// Program, args and env of a helper run in an install's prefix (prefix tools, Stop).
pub type ToolCommand = (PathBuf, Vec<String>, Vec<(String, String)>);

/// Stop for a Wine/Proton game on Linux, the Windows way: `taskkill /IM <image>…` without
/// `/F` in the install's prefix and runner, so Wine sends WM_CLOSE to the game's windows and
/// the game can answer with its own "Quit?" dialog (SIGTERM ends a Wine process at once).
/// umu runs it with Proton's `runinprefix` verb: the default `waitforexitandrun` would wait
/// for the game's wineserver to exit first. Returns program, args and env (no marker:
/// taskkill must never count as the game).
#[cfg(unix)]
pub fn close_command(install: &InstallInfo, images: &[String], ctx: &Ctx) -> AppResult<ToolCommand> {
    if images.is_empty() {
        return Err(AppError::msg("No Windows program to close."));
    }
    let mut args = vec!["taskkill".to_string()];
    for i in images {
        args.push("/IM".into());
        args.push(i.clone());
    }
    let mut env = vec![kv("WINEPREFIX", prefix_for(install, &ctx.prefixes_dir).to_string_lossy()), kv("WINEDEBUG", "fixme-all")];
    let program = match install.runner.as_str() {
        "wine" => (ctx.find)("wine").ok_or_else(|| AppError::msg(WINE_MISSING))?,
        "umu" => {
            env.push(kv("GAMEID", UMU_GAMEID));
            env.push(kv("PROTONPATH", proton_for(install)));
            (ctx.find)("umu-run").ok_or_else(|| AppError::msg(UMU_MISSING))?
        }
        other => return Err(AppError::msg(format!("The {other} runner has no Wine prefix."))),
    };
    if install.japanese_locale {
        env.push(kv("LANG", JA_LOCALE));
        env.push(kv("LC_ALL", JA_LOCALE));
    }
    // The same environment as the game (e.g. a WINEPREFIX override)…
    env.extend(install.env.iter().map(|(k, v)| (k.clone(), v.clone())));
    // …but never Proton's waiting verb.
    if install.runner == "umu" {
        env.push(kv("PROTON_VERB", "runinprefix"));
    }
    Ok((program, args, env))
}

/// Program + leading args on Linux, per runner (native, Wine, umu/Proton).
fn linux_target(install: &InstallInfo, exe: &Path, ctx: &Ctx, env: &mut Vec<(String, String)>) -> AppResult<(PathBuf, Vec<String>)> {
    let exe = exe.to_path_buf();
    Ok(match install.runner.as_str() {
        "native" => {
            if cfg!(unix) && is_windows_file(&exe) {
                return Err(AppError::msg(
                    "This is a Windows program. Set this install's Compatibility layer to Proton (umu-launcher) or Wine to run it.",
                ));
            }
            native_program(&exe)?
        }
        "wine" => {
            let wine = (ctx.find)("wine").ok_or_else(|| AppError::msg(WINE_MISSING))?;
            env.push(kv("WINEPREFIX", prefix_for(install, &ctx.prefixes_dir).to_string_lossy()));
            // Keep error lines in the log, drop the flood of "fixme" ones.
            env.push(kv("WINEDEBUG", "fixme-all"));
            (wine, wine_target(&exe))
        }
        "umu" => {
            let umu = (ctx.find)("umu-run").ok_or_else(|| AppError::msg(UMU_MISSING))?;
            env.push(kv("WINEPREFIX", prefix_for(install, &ctx.prefixes_dir).to_string_lossy()));
            env.push(kv("GAMEID", UMU_GAMEID));
            env.push(kv("PROTONPATH", proton_for(install)));
            env.push(kv("WINEDEBUG", "fixme-all"));
            (umu, vec![exe.to_string_lossy().into_owned()])
        }
        other => return Err(AppError::msg(format!("Unknown runner: {other}"))),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::launch::command::tests::install;

    fn get<'a>(s: &'a LaunchSpec, k: &str) -> Option<&'a str> {
        s.env.iter().rev().find(|(key, _)| key == k).map(|(_, v)| v.as_str())
    }

    #[cfg(unix)]
    fn tools(n: &str) -> Option<PathBuf> {
        match n {
            "wine" => Some("/usr/bin/wine".into()),
            "umu-run" => Some("/usr/local/bin/umu-run".into()),
            "gamemoderun" => Some("/usr/bin/gamemoderun".into()),
            _ => None,
        }
    }

    fn ctx<'a>(find: &'a dyn Fn(&str) -> Option<PathBuf>) -> Ctx<'a> {
        Ctx { prefixes_dir: "/data/prefixes".into(), find, locale_emulator: None }
    }

    /// The Linux launch (wine/umu/native runners).
    #[cfg(unix)]
    fn lb(i: &InstallInfo, marker: &str, log: Option<PathBuf>, ctx: &Ctx) -> AppResult<LaunchSpec> {
        build_for(i, marker, log, ctx, false)
    }

    /// The Windows launch.
    fn wb(i: &InstallInfo, ctx: &Ctx) -> AppResult<LaunchSpec> {
        build_for(i, "m", None, ctx, true)
    }

    fn win_install(dir: &Path, exe: &str, runner: &str) -> InstallInfo {
        let mut i = install(dir, exe, runner);
        i.platform = "win".into();
        i
    }

    #[test]
    fn windows_runs_everything_natively_whatever_the_runner() {
        let d = tempfile::tempdir().unwrap();
        for f in ["Game.exe", "start.bat", "Game.lnk", "readme.txt"] {
            std::fs::write(d.path().join(f), "MZ").unwrap();
        }
        let none = |_: &str| None;
        for runner in ["native", "wine", "umu"] {
            let s = wb(&win_install(d.path(), "Game.exe", runner), &ctx(&none)).unwrap();
            assert_eq!(s.program, d.path().join("Game.exe"), "{runner}");
            assert_eq!(s.args, ["--fullscreen"]);
            assert_eq!(s.cwd, d.path());
            assert_eq!(get(&s, "WINEPREFIX"), None);
            assert_eq!(get(&s, "FOO"), Some("1"), "the install's env still applies");
            assert_eq!(s.env.last().unwrap(), &("VNL_SESSION".to_string(), "m".to_string()));
        }
        let s = wb(&win_install(d.path(), "start.bat", "native"), &ctx(&none)).unwrap();
        assert_eq!(s.program, d.path().join("start.bat"), "std runs batch files through cmd safely");
        // A shortcut opens through `cmd /c start`, so its game is still a child of the session.
        let s = wb(&win_install(d.path(), "Game.lnk", "native"), &ctx(&none)).unwrap();
        assert_eq!(&s.args[..3], ["/c", "start", ""]);
        assert_eq!(s.args[3], d.path().join("Game.lnk").to_string_lossy());
        assert!(wb(&win_install(d.path(), "readme.txt", "native"), &ctx(&none)).unwrap_err().to_string().contains("isn't a Windows program"));
    }

    #[test]
    fn windows_refuses_linux_launchers() {
        let d = tempfile::tempdir().unwrap();
        std::fs::write(d.path().join("Game.sh"), "#!/bin/sh\n").unwrap();
        std::fs::write(d.path().join("game"), "\x7fELF").unwrap();
        std::fs::write(d.path().join("Game.exe"), "MZ").unwrap();
        let none = |_: &str| None;
        for f in ["Game.sh", "game"] {
            let e = wb(&win_install(d.path(), f, "native"), &ctx(&none)).unwrap_err().to_string();
            assert!(e.contains("Linux launcher"), "{f}: {e}");
        }
        // An install marked as Linux is refused even if the file looks fine.
        let e = wb(&install(d.path(), "Game.exe", "native"), &ctx(&none)).unwrap_err().to_string();
        assert!(e.contains("Linux launcher"), "{e}");
    }

    #[test]
    fn windows_japanese_locale_goes_through_locale_emulator() {
        let d = tempfile::tempdir().unwrap();
        std::fs::write(d.path().join("Game.exe"), "MZ").unwrap();
        std::fs::write(d.path().join("start.bat"), "").unwrap();
        let none = |_: &str| None;
        let mut i = win_install(d.path(), "Game.exe", "native");
        i.japanese_locale = true;
        let e = wb(&i, &ctx(&none)).unwrap_err().to_string();
        assert!(e.contains("Locale Emulator wasn't found") && e.contains(LE_RELEASES), "{e}");

        let le = PathBuf::from(r"C:\Tools\Locale Emulator\LEProc.exe");
        let with_le = Ctx { locale_emulator: Some(le.clone()), ..ctx(&none) };
        let s = wb(&i, &with_le).unwrap();
        assert_eq!(s.program, le);
        assert_eq!(s.args, ["-run", d.path().join("Game.exe").to_string_lossy().as_ref(), "--fullscreen"]);
        assert_eq!((get(&s, "LANG"), get(&s, "LC_ALL")), (None, None), "no locale variables on Windows");

        i.exe_path = d.path().join("start.bat").to_string_lossy().into_owned();
        assert!(wb(&i, &with_le).unwrap_err().to_string().contains("only start .exe"));
    }

    #[test]
    fn locale_emulator_setting_wins_when_the_file_exists() {
        let d = tempfile::tempdir().unwrap();
        let le = d.path().join("LEProc.exe");
        std::fs::write(&le, "MZ").unwrap();
        assert_eq!(find_locale_emulator(Some(le.to_str().unwrap())), Some(le));
        // A stale setting falls back to the usual places (none in a test environment).
        let missing = d.path().join("gone").join("LEProc.exe");
        assert_ne!(find_locale_emulator(Some(missing.to_str().unwrap())), Some(missing));
    }

    // The Linux runner tests use Linux paths (`/data/prefixes/default`).
    #[cfg(unix)]
    #[test]
    fn umu_gets_prefix_gameid_and_proton() {
        let d = tempfile::tempdir().unwrap();
        std::fs::write(d.path().join("Game.exe"), "MZ").unwrap();
        let mut i = install(d.path(), "Game.exe", "umu");
        let s = lb(&i, "m", None, &ctx(&tools)).unwrap();
        assert_eq!(s.program, PathBuf::from("/usr/local/bin/umu-run"));
        assert_eq!(s.args, [d.path().join("Game.exe").to_string_lossy().as_ref(), "--fullscreen"]);
        assert_eq!(s.cwd, d.path());
        assert_eq!(get(&s, "WINEPREFIX"), Some("/data/prefixes/default"), "shared prefix by default");
        assert_eq!(get(&s, "GAMEID"), Some("umu-0"));
        assert_eq!(get(&s, "PROTONPATH"), Some("GE-Proton"));
        assert_eq!(get(&s, "LANG"), None);
        assert_eq!(get(&s, "VNL_SESSION"), Some("m"));

        i.prefix_path = Some("/data/prefixes/install-1".into());
        i.proton_path = Some("/home/u/.local/share/Steam/compatibilitytools.d/GE-Proton9-20".into());
        i.japanese_locale = true;
        i.env.insert("WINEDEBUG".into(), "+seh".into()); // the install's env wins
        let s = lb(&i, "m", None, &ctx(&tools)).unwrap();
        assert_eq!(get(&s, "WINEPREFIX"), Some("/data/prefixes/install-1"));
        assert!(get(&s, "PROTONPATH").unwrap().ends_with("GE-Proton9-20"));
        assert_eq!((get(&s, "LANG"), get(&s, "LC_ALL")), (Some("ja_JP.UTF-8"), Some("ja_JP.UTF-8")));
        assert_eq!(get(&s, "WINEDEBUG"), Some("+seh"));
        assert_eq!(s.env.last().unwrap(), &("VNL_SESSION".to_string(), "m".to_string()), "marker can't be overridden");
    }

    #[cfg(unix)]
    #[test]
    fn stop_asks_wine_to_close_the_game() {
        let d = tempfile::tempdir().unwrap();
        let images = vec!["game.exe".to_string(), "helper.exe".to_string()];
        let mut i = install(d.path(), "Game.exe", "umu");
        i.prefix_path = Some("/data/prefixes/install-1".into());
        i.japanese_locale = true;
        i.env.insert("PROTON_VERB".into(), "waitforexitandrun".into());
        let (p, a, env) = close_command(&i, &images, &ctx(&tools)).unwrap();
        let last = |k: &str| env.iter().rev().find(|(key, _)| key == k).map(|(_, v)| v.as_str());
        assert_eq!(p, PathBuf::from("/usr/local/bin/umu-run"));
        assert_eq!(a, ["taskkill", "/IM", "game.exe", "/IM", "helper.exe"], "no /F: a graceful close");
        assert_eq!(last("WINEPREFIX"), Some("/data/prefixes/install-1"));
        assert_eq!((last("GAMEID"), last("PROTONPATH")), (Some("umu-0"), Some("GE-Proton")));
        assert_eq!(last("PROTON_VERB"), Some("runinprefix"), "never waits for the game's wineserver");
        assert_eq!(last("LANG"), Some("ja_JP.UTF-8"));
        assert_eq!(last("FOO"), Some("1"), "the install's env applies");
        assert_eq!(last("VNL_SESSION"), None, "taskkill must never count as the game");

        let (p, a, env) = close_command(&install(d.path(), "Game.exe", "wine"), &images[..1], &ctx(&tools)).unwrap();
        assert_eq!((p, a), (PathBuf::from("/usr/bin/wine"), vec!["taskkill".to_string(), "/IM".into(), "game.exe".into()]));
        assert!(env.contains(&("WINEPREFIX".into(), "/data/prefixes/default".into())));
        assert!(!env.iter().any(|(k, _)| k == "PROTON_VERB"));

        assert!(close_command(&install(d.path(), "game.sh", "native"), &images, &ctx(&tools)).is_err());
        assert!(close_command(&install(d.path(), "Game.exe", "wine"), &[], &ctx(&tools)).is_err());
        let none = |_: &str| None;
        assert!(close_command(&install(d.path(), "Game.exe", "wine"), &images, &ctx(&none)).unwrap_err().to_string().contains("dnf install wine"));
    }

    #[cfg(unix)]
    #[test]
    fn wine_runs_exe_bat_and_lnk() {
        let d = tempfile::tempdir().unwrap();
        for f in ["Game.exe", "start.bat", "Game.lnk"] {
            std::fs::write(d.path().join(f), "").unwrap();
        }
        let s = lb(&install(d.path(), "Game.exe", "wine"), "m", None, &ctx(&tools)).unwrap();
        assert_eq!(s.program, PathBuf::from("/usr/bin/wine"));
        assert_eq!(s.args[0], d.path().join("Game.exe").to_string_lossy());
        assert_eq!(get(&s, "WINEPREFIX"), Some("/data/prefixes/default"));
        assert_eq!(get(&s, "GAMEID"), None);
        let s = lb(&install(d.path(), "start.bat", "wine"), "m", None, &ctx(&tools)).unwrap();
        assert_eq!(&s.args[..2], ["cmd", "/c"]);
        let s = lb(&install(d.path(), "Game.lnk", "wine"), "m", None, &ctx(&tools)).unwrap();
        assert_eq!(&s.args[..2], ["start", "/unix"]);
    }

    #[cfg(unix)]
    #[test]
    fn missing_tools_and_wrong_runner_explain_the_fix() {
        let d = tempfile::tempdir().unwrap();
        std::fs::write(d.path().join("Game.exe"), "MZ").unwrap();
        let none = |_: &str| None;
        let e = lb(&install(d.path(), "Game.exe", "umu"), "m", None, &ctx(&none)).unwrap_err().to_string();
        assert!(e.contains("umu-launcher-*-zipapp.tar") && e.contains("sudo install -m 755 umu/umu-run /usr/local/bin/umu-run"), "{e}");
        assert!(e.contains(UMU_RELEASES) && !e.contains("dnf install umu"), "{e}");
        let e = lb(&install(d.path(), "Game.exe", "wine"), "m", None, &ctx(&none)).unwrap_err().to_string();
        assert!(e.contains("sudo dnf install wine"), "{e}");
        let e = lb(&install(d.path(), "Game.exe", "native"), "m", None, &ctx(&tools)).unwrap_err().to_string();
        assert!(e.contains("Compatibility layer"), "{e}");
    }

    #[cfg(unix)]
    #[test]
    fn wrapper_command_goes_in_front() {
        let d = tempfile::tempdir().unwrap();
        std::fs::write(d.path().join("Game.exe"), "MZ").unwrap();
        let mut i = install(d.path(), "Game.exe", "umu");
        i.extra_args = "gamemoderun mangohud --dlsym".into();
        let s = lb(&i, "m", None, &ctx(&tools)).unwrap();
        assert_eq!(s.program, PathBuf::from("/usr/bin/gamemoderun"));
        assert_eq!(&s.args[..3], ["mangohud", "--dlsym", "/usr/local/bin/umu-run"]);
        assert_eq!(s.args.last().unwrap(), "--fullscreen");
    }
}
