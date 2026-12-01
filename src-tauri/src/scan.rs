//! Folder scan: finds likely game executables under a folder.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::error::AppResult;

/// Files directly in the chosen folder are depth 0; `root/Game/x.exe` is depth 1;
/// `root/Game/bin/x.exe` is depth 2.
pub const MAX_DEPTH: usize = 2;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScanCandidate {
    pub exe_path: String,
    /// Top-level folder name under the scanned folder (or the file stem).
    pub suggested_title: String,
    /// Path relative to the scanned folder, for display.
    pub relative_path: String,
    pub size_bytes: u64,
    /// Best guess for the game's main executable within its folder.
    pub recommended: bool,
    /// An active install already uses this executable.
    pub already_added: bool,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScanImport {
    pub exe_path: String,
    pub title: String,
    /// Attach to this existing game instead of creating a new one.
    pub game_id: Option<i64>,
}

/// Lower-case file-name prefixes of helpers that are never the game itself.
const SKIP_PREFIXES: &[&str] = &[
    "unins", "uninstall", "vcredist", "vc_redist", "dxsetup", "dxwebsetup", "directx", "dotnetfx", "ndp4",
    "oalinst", "physx", "unitycrashhandler", "crashpad", "crashreport", "notification_helper", "setup",
    "install", "7z", "ffmpeg", "python", "java", "node",
];

fn is_candidate(path: &Path) -> bool {
    let name = path.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
    if SKIP_PREFIXES.iter().any(|p| name.starts_with(p)) {
        return false;
    }
    // Windows (Phase 6) runs only Windows programs, natively.
    let exts: &[&str] = if cfg!(windows) { &["exe", "bat"] } else { &["exe", "x86_64", "x86", "appimage", "sh"] };
    exts.iter().any(|e| name.ends_with(&format!(".{e}"))) || (path.extension().is_none() && is_native_binary(path))
}

/// An extensionless Linux executable (many native games ship one): executable bit + ELF header.
#[cfg(unix)]
fn is_native_binary(path: &Path) -> bool {
    use std::io::Read;
    use std::os::unix::fs::PermissionsExt;
    let exec = fs::metadata(path).map(|m| m.permissions().mode() & 0o111 != 0).unwrap_or(false);
    let mut magic = [0u8; 4];
    exec && fs::File::open(path).and_then(|mut f| f.read_exact(&mut magic)).is_ok() && magic == *b"\x7fELF"
}
#[cfg(not(unix))]
fn is_native_binary(_: &Path) -> bool {
    false
}

pub fn scan(root: &Path, known_exes: &HashSet<String>) -> AppResult<Vec<ScanCandidate>> {
    let mut found: Vec<(PathBuf, u64)> = vec![];
    walk(root, 0, &mut found)?;

    let mut out: Vec<ScanCandidate> = found
        .into_iter()
        .map(|(p, size)| {
            let rel = p.strip_prefix(root).unwrap_or(&p).to_path_buf();
            let mut comps = rel.components();
            let first = comps.next().map(|c| c.as_os_str().to_string_lossy().into_owned()).unwrap_or_default();
            let suggested_title = if comps.next().is_some() {
                first
            } else {
                p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default()
            };
            let exe_path = p.to_string_lossy().into_owned();
            ScanCandidate {
                already_added: known_exes.contains(&exe_path),
                relative_path: rel.to_string_lossy().into_owned(),
                exe_path,
                suggested_title,
                size_bytes: size,
                recommended: false,
            }
        })
        .collect();

    mark_recommended(&mut out);
    out.sort_by_key(|c| c.relative_path.to_lowercase());
    Ok(out)
}

/// Per suggested title, recommend one executable: one whose name resembles the
/// folder name (a `.sh` launcher first), else the largest. Already-added ones are never recommended.
fn mark_recommended(cands: &mut [ScanCandidate]) {
    let norm = |s: &str| s.chars().filter(|c| c.is_alphanumeric()).collect::<String>().to_lowercase();
    let mut best: HashMap<String, usize> = HashMap::new();
    for (i, c) in cands.iter().enumerate() {
        if c.already_added {
            continue;
        }
        let score = |c: &ScanCandidate| {
            let stem = norm(Path::new(&c.exe_path).file_stem().map(|s| s.to_string_lossy()).unwrap_or_default().as_ref());
            let title = norm(&c.suggested_title);
            let name_match = !stem.is_empty() && (title.contains(&stem) || stem.contains(&title));
            // A launch script beats the binary it starts (it sets up library paths etc.).
            let script = c.exe_path.to_lowercase().ends_with(".sh");
            (name_match, script, c.size_bytes)
        };
        match best.get(&c.suggested_title) {
            Some(&j) if score(&cands[j]) >= score(c) => {}
            _ => {
                best.insert(c.suggested_title.clone(), i);
            }
        }
    }
    for i in best.into_values() {
        cands[i].recommended = true;
    }
}

fn walk(dir: &Path, depth: usize, out: &mut Vec<(PathBuf, u64)>) -> AppResult<()> {
    let rd = match fs::read_dir(dir) {
        Ok(rd) => rd,
        // Unreadable subfolders are skipped; an unreadable root is an error.
        Err(e) if depth > 0 => {
            eprintln!("[choumai] scan: skipping {}: {e}", dir.display());
            return Ok(());
        }
        Err(e) => return Err(e.into()),
    };
    for entry in rd.flatten() {
        let path = entry.path();
        let hidden = entry.file_name().to_string_lossy().starts_with('.');
        // symlink_metadata: don't follow symlinked folders (loops, huge trees).
        let Ok(meta) = fs::symlink_metadata(&path) else { continue };
        if meta.is_dir() {
            if depth < MAX_DEPTH && !hidden {
                walk(&path, depth + 1, out)?;
            }
        } else if meta.is_file() && is_candidate(&path) {
            out.push((path, meta.len()));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn touch(root: &Path, rel: &str, size: usize) {
        let p = root.join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, vec![0u8; size]).unwrap();
    }

    #[cfg(windows)]
    #[test]
    fn windows_finds_exe_and_bat_only() {
        let d = tempfile::tempdir().unwrap();
        let r = d.path();
        touch(r, "Hoshimi Bay/HoshimiBay.exe", 10);
        touch(r, "Hoshimi Bay/unins000.exe", 5);
        touch(r, "Kite/Kite Story.sh", 1);
        touch(r, "Kite/start.bat", 1);
        let c = scan(r, &HashSet::new()).unwrap();
        let rels: Vec<_> = c.iter().map(|c| c.relative_path.replace('\\', "/")).collect();
        assert_eq!(rels, vec!["Hoshimi Bay/HoshimiBay.exe", "Kite/start.bat"]);
    }

    #[cfg(unix)]
    #[test]
    fn finds_games_and_skips_helpers() {
        let d = tempfile::tempdir().unwrap();
        let r = d.path();
        touch(r, "Hoshimi Bay/HoshimiBay.exe", 10);
        touch(r, "Hoshimi Bay/config.exe", 50);
        touch(r, "Hoshimi Bay/unins000.exe", 5);
        touch(r, "Hoshimi Bay/readme.txt", 5);
        touch(r, "Clockwork/bin/game.exe", 30);
        touch(r, "Clockwork/bin/tools/deep.exe", 30); // depth 3: too deep
        touch(r, "Clockwork/vcredist_x86.exe", 30);
        touch(r, "Static/start.sh", 1);
        touch(r, ".hidden/x.exe", 1);
        touch(r, "loose.exe", 1);
        touch(r, "Kite/Kite Story.sh", 1);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::write(r.join("Kite/KiteBin"), b"\x7fELF....").unwrap();
            fs::set_permissions(r.join("Kite/KiteBin"), fs::Permissions::from_mode(0o755)).unwrap();
            fs::write(r.join("Kite/README"), b"plain text").unwrap();
            fs::set_permissions(r.join("Kite/README"), fs::Permissions::from_mode(0o755)).unwrap();
        }

        let known = HashSet::from([r.join("Static/start.sh").to_string_lossy().into_owned()]);
        let c = scan(r, &known).unwrap();
        let rels: Vec<_> = c.iter().map(|c| c.relative_path.as_str()).collect();
        assert_eq!(
            rels,
            vec![
                "Clockwork/bin/game.exe",
                "Hoshimi Bay/config.exe",
                "Hoshimi Bay/HoshimiBay.exe",
                "Kite/Kite Story.sh",
                "Kite/KiteBin",
                "loose.exe",
                "Static/start.sh"
            ]
        );
        let by = |rel: &str| c.iter().find(|c| c.relative_path == rel).unwrap();
        assert_eq!(by("Clockwork/bin/game.exe").suggested_title, "Clockwork");
        assert_eq!(by("loose.exe").suggested_title, "loose");
        assert!(by("Hoshimi Bay/HoshimiBay.exe").recommended, "name match beats bigger file");
        assert!(by("Kite/Kite Story.sh").recommended, "the launch script matching the folder name is the pick");
        assert!(!by("Hoshimi Bay/config.exe").recommended);
        assert!(by("Static/start.sh").already_added);
        assert!(!by("Static/start.sh").recommended);
    }
}
