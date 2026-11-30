use std::ffi::OsString;
use std::path::PathBuf;

use crate::error::{AppError, AppResult};

pub const DATA_DIR_ENV: &str = "VNL_DATA_DIR";

/// Where app data (database, backups, images, prefixes) lives:
/// 1. `$VNL_DATA_DIR` if set and non-empty,
/// 2. `<project>/dev-data/` in debug builds,
/// 3. the per-user app data dir (XDG on Linux, AppData on Windows) in release builds.
///
/// The result is created if needed and made absolute with no `..`: file paths
/// under it (e.g. cached images) are checked against the asset-protocol scope,
/// which rejects paths like `src-tauri/../dev-data/…`.
pub fn resolve_data_dir(app: &tauri::AppHandle) -> AppResult<PathBuf> {
    use tauri::Manager;
    let dir = resolve(std::env::var_os(DATA_DIR_ENV), cfg!(debug_assertions), || {
        app.path()
            .app_data_dir()
            .map_err(|e| AppError::msg(format!("Can't find the user data folder: {e}")))
    })?;
    normalize(&dir)
}

/// Creates `dir` and returns its absolute, `..`-free form.
pub fn normalize(dir: &std::path::Path) -> AppResult<PathBuf> {
    std::fs::create_dir_all(dir)?;
    let abs = std::fs::canonicalize(dir)?;
    // Windows canonical paths carry a `\\?\` prefix that other APIs dislike.
    #[cfg(windows)]
    let abs = match abs.to_str().and_then(|s| s.strip_prefix(r"\\?\")) {
        Some(p) if !p.starts_with("UNC") => PathBuf::from(p),
        _ => abs,
    };
    Ok(abs)
}

fn resolve(
    env: Option<OsString>,
    debug: bool,
    release_dir: impl FnOnce() -> AppResult<PathBuf>,
) -> AppResult<PathBuf> {
    if let Some(dir) = env.filter(|d| !d.is_empty()) {
        return Ok(PathBuf::from(dir));
    }
    if debug {
        if let Some(dir) = dev_data_dir() {
            return Ok(dir);
        }
    }
    release_dir()
}

/// `<project>/dev-data`: a compile-time path, so it's right whatever directory `tauri dev`
/// runs from. Only compiled into debug builds, so release binaries carry no build-machine path.
#[cfg(debug_assertions)]
fn dev_data_dir() -> Option<PathBuf> {
    Some(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..").join("dev-data"))
}

#[cfg(not(debug_assertions))]
fn dev_data_dir() -> Option<PathBuf> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn never() -> AppResult<PathBuf> {
        panic!("release dir should not be consulted")
    }

    #[test]
    fn env_var_wins() {
        let p = resolve(Some("/x/data".into()), true, never).unwrap();
        assert_eq!(p, PathBuf::from("/x/data"));
    }

    #[test]
    fn empty_env_var_is_ignored() {
        let p = resolve(Some("".into()), true, never).unwrap();
        assert!(p.ends_with("dev-data"));
    }

    #[test]
    fn debug_uses_project_dev_data() {
        let p = resolve(None, true, never).unwrap();
        assert!(p.ends_with("dev-data"));
        assert!(p.starts_with(env!("CARGO_MANIFEST_DIR")));
    }

    #[test]
    fn normalize_removes_dot_dot() {
        let d = tempfile::tempdir().unwrap();
        let messy = d.path().join("a").join("..").join("data");
        let clean = normalize(&messy).unwrap();
        assert!(clean.is_absolute());
        assert!(!clean.components().any(|c| c == std::path::Component::ParentDir));
        assert!(clean.ends_with("data") && clean.is_dir());
    }

    #[test]
    fn release_uses_user_dir() {
        let p = resolve(None, false, || Ok(PathBuf::from("/home/u/.local/share/app"))).unwrap();
        assert_eq!(p, PathBuf::from("/home/u/.local/share/app"));
    }
}
