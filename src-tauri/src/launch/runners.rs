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

pub struct Ctx<'a> {
    /// `<data>/prefixes`
    pub prefixes_dir: PathBuf,
    /// Finds a tool like `wine` or `umu-run` (`util::find_tool` in the app).
    pub find: &'a dyn Fn(&str) -> Option<PathBuf>,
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
    let (exe, cwd) = exe_and_cwd(install)?;
    let mut env: Vec<(String, String)> = vec![];
    let (program, mut args) = match install.runner.as_str() {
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
    };
    args.extend(split_args(&install.launch_args)?);

    if install.japanese_locale {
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
            let wp = if w.contains('/') { PathBuf::from(w) } else { (ctx.find)(w).unwrap_or_else(|| PathBuf::from(w)) };
            let mut all: Vec<String> = rest.to_vec();
            all.push(program.to_string_lossy().into_owned());
            all.extend(args);
            (wp, all)
        }
    };
    Ok(LaunchSpec { program, args, cwd, env, log })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::launch::command::tests::install;

    fn get<'a>(s: &'a LaunchSpec, k: &str) -> Option<&'a str> {
        s.env.iter().rev().find(|(key, _)| key == k).map(|(_, v)| v.as_str())
    }

    fn tools(n: &str) -> Option<PathBuf> {
        match n {
            "wine" => Some("/usr/bin/wine".into()),
            "umu-run" => Some("/usr/local/bin/umu-run".into()),
            "gamemoderun" => Some("/usr/bin/gamemoderun".into()),
            _ => None,
        }
    }

    fn ctx<'a>(find: &'a dyn Fn(&str) -> Option<PathBuf>) -> Ctx<'a> {
        Ctx { prefixes_dir: "/data/prefixes".into(), find }
    }

    #[test]
    fn umu_gets_prefix_gameid_and_proton() {
        let d = tempfile::tempdir().unwrap();
        std::fs::write(d.path().join("Game.exe"), "MZ").unwrap();
        let mut i = install(d.path(), "Game.exe", "umu");
        let s = build(&i, "m", None, &ctx(&tools)).unwrap();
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
        let s = build(&i, "m", None, &ctx(&tools)).unwrap();
        assert_eq!(get(&s, "WINEPREFIX"), Some("/data/prefixes/install-1"));
        assert!(get(&s, "PROTONPATH").unwrap().ends_with("GE-Proton9-20"));
        assert_eq!((get(&s, "LANG"), get(&s, "LC_ALL")), (Some("ja_JP.UTF-8"), Some("ja_JP.UTF-8")));
        assert_eq!(get(&s, "WINEDEBUG"), Some("+seh"));
        assert_eq!(s.env.last().unwrap(), &("VNL_SESSION".to_string(), "m".to_string()), "marker can't be overridden");
    }

    #[test]
    fn wine_runs_exe_bat_and_lnk() {
        let d = tempfile::tempdir().unwrap();
        for f in ["Game.exe", "start.bat", "Game.lnk"] {
            std::fs::write(d.path().join(f), "").unwrap();
        }
        let s = build(&install(d.path(), "Game.exe", "wine"), "m", None, &ctx(&tools)).unwrap();
        assert_eq!(s.program, PathBuf::from("/usr/bin/wine"));
        assert_eq!(s.args[0], d.path().join("Game.exe").to_string_lossy());
        assert_eq!(get(&s, "WINEPREFIX"), Some("/data/prefixes/default"));
        assert_eq!(get(&s, "GAMEID"), None);
        let s = build(&install(d.path(), "start.bat", "wine"), "m", None, &ctx(&tools)).unwrap();
        assert_eq!(&s.args[..2], ["cmd", "/c"]);
        let s = build(&install(d.path(), "Game.lnk", "wine"), "m", None, &ctx(&tools)).unwrap();
        assert_eq!(&s.args[..2], ["start", "/unix"]);
    }

    #[test]
    fn missing_tools_and_wrong_runner_explain_the_fix() {
        let d = tempfile::tempdir().unwrap();
        std::fs::write(d.path().join("Game.exe"), "MZ").unwrap();
        let none = |_: &str| None;
        let e = build(&install(d.path(), "Game.exe", "umu"), "m", None, &ctx(&none)).unwrap_err().to_string();
        assert!(e.contains("umu-launcher-*-zipapp.tar") && e.contains("sudo install -m 755 umu/umu-run /usr/local/bin/umu-run"), "{e}");
        assert!(e.contains(UMU_RELEASES) && !e.contains("dnf install umu"), "{e}");
        let e = build(&install(d.path(), "Game.exe", "wine"), "m", None, &ctx(&none)).unwrap_err().to_string();
        assert!(e.contains("sudo dnf install wine"), "{e}");
        let e = build(&install(d.path(), "Game.exe", "native"), "m", None, &ctx(&tools)).unwrap_err().to_string();
        assert!(e.contains("Compatibility layer"), "{e}");
    }

    #[test]
    fn wrapper_command_goes_in_front() {
        let d = tempfile::tempdir().unwrap();
        std::fs::write(d.path().join("Game.exe"), "MZ").unwrap();
        let mut i = install(d.path(), "Game.exe", "umu");
        i.extra_args = "gamemoderun mangohud --dlsym".into();
        let s = build(&i, "m", None, &ctx(&tools)).unwrap();
        assert_eq!(s.program, PathBuf::from("/usr/bin/gamemoderun"));
        assert_eq!(&s.args[..3], ["mangohud", "--dlsym", "/usr/local/bin/umu-run"]);
        assert_eq!(s.args.last().unwrap(), "--fullscreen");
    }
}
