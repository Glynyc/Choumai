//! Turns an install into the exact program, arguments and directory to run.
//! Phase 4: Linux-native installs (ELF binaries and `.sh` launch scripts).

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::db::installs::InstallInfo;
use crate::error::{AppError, AppResult};

/// What the session host runs. Serialised into its environment.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LaunchSpec {
    pub program: PathBuf,
    pub args: Vec<String>,
    pub cwd: PathBuf,
    /// Extra environment for the game (merged over ours).
    pub env: Vec<(String, String)>,
    /// Where the game's stdout/stderr go.
    pub log: Option<PathBuf>,
    /// Where the session host records what it saw of the game (0.3.1, `host_state.rs`).
    #[serde(default)]
    pub state: Option<PathBuf>,
}

/// Splits launch arguments like a shell would: whitespace separates words,
/// '…' is literal, "…" allows \" and \\, and a backslash escapes outside quotes.
pub fn split_args(s: &str) -> AppResult<Vec<String>> {
    let mut out = vec![];
    let mut cur = String::new();
    let mut in_word = false;
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        match c {
            c if c.is_whitespace() => {
                if in_word {
                    out.push(std::mem::take(&mut cur));
                    in_word = false;
                }
            }
            '\'' => {
                in_word = true;
                loop {
                    match chars.next() {
                        Some('\'') => break,
                        Some(c) => cur.push(c),
                        None => return Err(AppError::msg("Launch arguments: unclosed ' quote")),
                    }
                }
            }
            '"' => {
                in_word = true;
                loop {
                    match chars.next() {
                        Some('"') => break,
                        Some('\\') => match chars.next() {
                            Some(c @ ('"' | '\\' | '$' | '`')) => cur.push(c),
                            Some(c) => {
                                cur.push('\\');
                                cur.push(c);
                            }
                            None => return Err(AppError::msg("Launch arguments: unclosed \" quote")),
                        },
                        Some(c) => cur.push(c),
                        None => return Err(AppError::msg("Launch arguments: unclosed \" quote")),
                    }
                }
            }
            '\\' => {
                in_word = true;
                if let Some(c) = chars.next() {
                    cur.push(c);
                }
            }
            c => {
                in_word = true;
                cur.push(c);
            }
        }
    }
    if in_word {
        out.push(cur);
    }
    Ok(out)
}

/// `#!/usr/bin/env bash` → ("/usr/bin/env", Some("bash")). Like the kernel,
/// everything after the interpreter is one optional argument.
pub fn parse_shebang(first_line: &str) -> Option<(String, Option<String>)> {
    let rest = first_line.strip_prefix("#!")?.trim();
    if rest.is_empty() {
        return None;
    }
    match rest.split_once(char::is_whitespace) {
        Some((interp, arg)) => Some((interp.to_owned(), Some(arg.trim().to_owned()).filter(|a| !a.is_empty()))),
        None => Some((rest.to_owned(), None)),
    }
}

fn first_line(path: &Path) -> String {
    use std::io::{BufRead, BufReader, Read};
    std::fs::File::open(path)
        .ok()
        .and_then(|f| {
            let mut line = String::new();
            // Only the first 512 bytes: enough for a shebang, safe on huge binaries.
            BufReader::new(f.take(512)).read_line(&mut line).ok().map(|_| line)
        })
        .unwrap_or_default()
}

#[cfg(unix)]
fn is_executable(p: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    p.metadata().map(|m| m.permissions().mode() & 0o111 != 0).unwrap_or(false)
}
#[cfg(not(unix))]
fn is_executable(_: &Path) -> bool {
    true
}

fn is_script(exe: &Path) -> bool {
    exe.extension().is_some_and(|e| e.eq_ignore_ascii_case("sh")) || first_line(exe).starts_with("#!")
}

/// Program + leading args for a script: its shebang interpreter if that exists,
/// else bash. Doesn't need the script to be executable.
fn script_runner(script: &Path) -> (PathBuf, Vec<String>) {
    if let Some((interp, arg)) = parse_shebang(first_line(script).trim_end()) {
        let p = PathBuf::from(&interp);
        if p.is_absolute() && p.is_file() {
            let mut args: Vec<String> = arg.into_iter().collect();
            args.push(script.to_string_lossy().into_owned());
            return (p, args);
        }
    }
    let bash = crate::util::find_in_path("bash").unwrap_or_else(|| PathBuf::from("/bin/bash"));
    (bash, vec![script.to_string_lossy().into_owned()])
}

/// The install's executable (must exist) and working directory (defaults to the exe's folder).
pub fn exe_and_cwd(install: &InstallInfo) -> AppResult<(PathBuf, PathBuf)> {
    let exe = PathBuf::from(&install.exe_path);
    if !exe.is_file() {
        return Err(AppError::msg(format!(
            "Can't find the game's executable:\n{}\n\nIf the game moved, edit the install and pick it again.",
            exe.display()
        )));
    }
    let cwd = match install.working_dir.trim() {
        "" => None,
        d => Some(PathBuf::from(d)).filter(|p| p.is_dir()),
    }
    .or_else(|| exe.parent().map(Path::to_path_buf))
    .unwrap_or_else(|| PathBuf::from("/"));
    Ok((exe, cwd))
}

/// Program + leading args for a native Linux launcher: scripts via their
/// interpreter, binaries directly (they must be executable).
pub fn native_program(exe: &Path) -> AppResult<(PathBuf, Vec<String>)> {
    if is_script(exe) {
        Ok(script_runner(exe))
    } else if is_executable(exe) {
        Ok((exe.to_path_buf(), vec![]))
    } else {
        Err(AppError::msg(format!(
            "The file isn't marked as executable:\n{}\n\nFix it with: chmod +x '{}'",
            exe.display(),
            exe.display().to_string().replace('\'', r"'\''")
        )))
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use std::collections::BTreeMap;

    #[test]
    fn splits_like_a_shell() {
        assert_eq!(split_args("").unwrap(), Vec::<String>::new());
        assert_eq!(split_args("  -a  b ").unwrap(), ["-a", "b"]);
        assert_eq!(split_args(r#"--name "Hello World" 'it''s' a\ b"#).unwrap(), ["--name", "Hello World", "its", "a b"]);
        assert_eq!(split_args(r#""say \"hi\"" ''"#).unwrap(), [r#"say "hi""#, ""]);
        assert!(split_args("'open").is_err());
    }

    #[test]
    fn parses_shebangs() {
        assert_eq!(parse_shebang("#!/bin/sh"), Some(("/bin/sh".into(), None)));
        assert_eq!(parse_shebang("#! /usr/bin/env bash"), Some(("/usr/bin/env".into(), Some("bash".into()))));
        assert_eq!(parse_shebang("#!/bin/bash -e -x"), Some(("/bin/bash".into(), Some("-e -x".into()))));
        assert_eq!(parse_shebang("echo hi"), None);
        assert_eq!(parse_shebang("#!"), None);
    }

    pub fn install(dir: &Path, exe: &str, runner: &str) -> InstallInfo {
        InstallInfo {
            id: 1,
            game_id: 1,
            name: "x".into(),
            release_id: None,
            exe_path: dir.join(exe).to_string_lossy().into_owned(),
            working_dir: String::new(),
            launch_args: "--fullscreen".into(),
            runner: runner.into(),
            prefix_path: None,
            proton_path: None,
            japanese_locale: false,
            env: BTreeMap::from([("FOO".to_string(), "1".to_string())]),
            extra_args: String::new(),
            archived: false,
            date_added: String::new(),
            platform: "lin".into(),
            exe_missing: false,
            playtime_s: 0,
            last_played: None,
            play_count: 0,
            release: None,
            patches: vec![],
        }
    }

    #[cfg(unix)]
    fn build_native(i: &InstallInfo, marker: &str, log: Option<PathBuf>) -> AppResult<LaunchSpec> {
        let find = |n: &str| crate::util::find_in_path(n);
        let ctx = super::super::runners::Ctx { prefixes_dir: "/p".into(), find: &find, locale_emulator: None };
        super::super::runners::build_for(i, marker, log, &ctx, false)
    }

    #[cfg(unix)]
    #[test]
    fn scripts_run_via_shebang_or_bash_from_the_game_folder() {
        use std::os::unix::fs::PermissionsExt;
        let d = tempfile::tempdir().unwrap();
        std::fs::write(d.path().join("Game.sh"), "#!/bin/sh\nexec ./game\n").unwrap(); // not executable: fine
        std::fs::write(d.path().join("plain.sh"), "echo no shebang\n").unwrap();
        std::fs::write(d.path().join("game.bin"), "\x7fELF").unwrap();
        std::fs::set_permissions(d.path().join("game.bin"), std::fs::Permissions::from_mode(0o755)).unwrap();
        std::fs::write(d.path().join("noexec.x86_64"), "\x7fELF").unwrap();

        let s = build_native(&install(d.path(), "Game.sh", "native"), "m1", None).unwrap();
        assert_eq!(s.program, PathBuf::from("/bin/sh"));
        assert_eq!(s.args, [d.path().join("Game.sh").to_string_lossy().as_ref(), "--fullscreen"]);
        assert_eq!(s.cwd, d.path());
        assert!(s.env.contains(&("VNL_SESSION".into(), "m1".into())) && s.env.contains(&("FOO".into(), "1".into())));

        let s = build_native(&install(d.path(), "plain.sh", "native"), "m", None).unwrap();
        assert!(s.program.ends_with("bash"));

        let s = build_native(&install(d.path(), "game.bin", "native"), "m", None).unwrap();
        assert_eq!(s.program, d.path().join("game.bin"));
        assert_eq!(s.args, ["--fullscreen"]);

        let e = build_native(&install(d.path(), "noexec.x86_64", "native"), "m", None).unwrap_err().to_string();
        assert!(e.contains("chmod +x"), "{e}");
        assert!(build_native(&install(d.path(), "missing.sh", "native"), "m", None).is_err());
    }
}
