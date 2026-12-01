//! Bringing a library over from another computer (Phase 6), e.g. Fedora → Windows.
//!
//! - **Import a backup file**: any Choumai backup (`.sqlite`, e.g. one made with "Back up now"
//!   on the other computer) replaces this library through `Db::replace_with` (integrity
//!   check, newer schema refused, prerestore backup, migration). Images aren't in a backup:
//!   `images::repair_paths` forgets the missing files and the image job downloads them again.
//! - **Import a library…** (a whole data folder) is `import.rs`.
//!
//! Both end with `adapt_for_this_os`: on Windows, installs only Linux can run are archived
//! (their playtime still counts), and session log paths of the other system are cleared.
//! Installs whose launcher isn't found are then moved with "Fix install paths"
//! (`installs::remap_*`) or show as Missing.

use std::path::Path;

use rusqlite::Connection;
use serde::Serialize;

use crate::db::{installs, Db};
use crate::error::{AppError, AppResult};

#[derive(Debug, Clone, Default, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Adapted {
    /// Linux-only installs archived (Windows).
    pub archived_linux: usize,
    /// Active installs whose launcher isn't found here.
    pub missing_installs: usize,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct BackupImport {
    pub games: i64,
    #[serde(flatten)]
    pub adapted: Adapted,
}

/// A path written on the other kind of system: `/…` on Windows, `C:\…` on Linux.
fn foreign_path(p: &str, windows: bool) -> bool {
    let b = p.as_bytes();
    let windows_path = (b.len() >= 2 && b[0].is_ascii_alphabetic() && b[1] == b':') || p.starts_with("\\\\");
    if windows { p.starts_with('/') } else { windows_path }
}

/// Fits a library from another system to this one. Idempotent. Stored Wine prefixes and
/// Proton choices are kept (unused on Windows, still right if the library goes back).
pub fn adapt_for_this_os(c: &Connection, windows: bool) -> AppResult<Adapted> {
    let logs: Vec<(i64, String)> = c
        .prepare("SELECT id, log_path FROM sessions WHERE log_path IS NOT NULL")?
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<Result<_, _>>()?;
    for (id, _) in logs.into_iter().filter(|(_, p)| foreign_path(p, windows)) {
        c.execute("UPDATE sessions SET log_path = NULL WHERE id = ?1", [id])?;
    }
    let archived_linux = if windows { installs::archive_linux_only(c)?.len() } else { 0 };
    Ok(Adapted { archived_linux, missing_installs: installs::missing(c)?.len() })
}

/// Replaces this library with the backup file `file` (from this or another computer).
pub fn import_backup_file(db: &Db, file: &Path) -> AppResult<BackupImport> {
    if !file.is_file() {
        return Err(AppError::msg(format!("{} isn't a file.", file.display())));
    }
    db.replace_with(file, "This backup file", |_| Ok(()))?;
    db.with(|c| {
        let adapted = adapt_for_this_os(c, cfg!(windows))?;
        let games = c.query_row("SELECT COUNT(*) FROM games", [], |r| r.get(0))?;
        Ok(BackupImport { games, adapted })
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::{games, installs::NewInstall};

    #[test]
    fn foreign_paths_by_system() {
        assert!(foreign_path("/home/u/.local/share/app.choumai.launcher/logs/session-1.log", true));
        assert!(!foreign_path(r"C:\Users\u\AppData\Roaming\app.choumai.launcher\logs\session-1.log", true));
        assert!(foreign_path(r"C:\Users\u\x.log", false));
        assert!(foreign_path(r"\\nas\vn\x.log", false));
        assert!(!foreign_path("/home/u/x.log", false));
    }

    /// A Fedora backup on Windows: Linux-only installs archived (playtime kept), Linux log
    /// paths cleared, Windows installs left active (Missing until their paths are fixed).
    #[test]
    fn backup_from_linux_is_adapted_for_windows() {
        let src = tempfile::tempdir().unwrap();
        let fedora = Db::open(src.path()).unwrap();
        fedora
            .with(|c| {
                let g = games::create(c, "Kite Story", None)?;
                let sh = installs::add(c, g, &NewInstall { exe_path: "/vn/kite/start.sh".into(), name: None })?;
                installs::add(c, g, &NewInstall { exe_path: "/vn/kite/Game.exe".into(), name: None })?;
                c.execute(
                    "INSERT INTO sessions (install_id, started_at, last_heartbeat, duration_s, status, log_path)
                     VALUES (?1, '2026-01-01T00:00:00Z', '2026-01-01T02:00:00Z', 7200, 'ok', '/home/u/.local/share/x/logs/session-1.log')",
                    [sh],
                )?;
                Ok(())
            })
            .unwrap();
        let file = fedora.backup_now().unwrap();
        drop(fedora);

        let here = tempfile::tempdir().unwrap();
        let db = Db::open(here.path()).unwrap();
        db.replace_with(&file, "This backup file", |_| Ok(())).unwrap();
        let (adapted, playtime, log, active) = db
            .with(|c| {
                let a = adapt_for_this_os(c, true)?;
                let playtime = games::summary(c, 1)?.playtime_s;
                let log: Option<String> = c.query_row("SELECT log_path FROM sessions", [], |r| r.get(0))?;
                let active: Vec<String> =
                    c.prepare("SELECT exe_path FROM installs WHERE archived = 0")?.query_map([], |r| r.get(0))?.collect::<Result<_, _>>()?;
                Ok((a, playtime, log, active))
            })
            .unwrap();
        assert_eq!(adapted, Adapted { archived_linux: 1, missing_installs: 1 });
        assert_eq!(playtime, 7200, "archived installs keep their playtime");
        assert_eq!(log, None);
        assert_eq!(active, vec!["/vn/kite/Game.exe".to_string()]);
        // Running it again changes nothing.
        assert_eq!(db.with(|c| adapt_for_this_os(c, true)).unwrap(), Adapted { archived_linux: 0, missing_installs: 1 });
    }

    #[test]
    fn import_backup_file_replaces_the_library_and_refuses_non_files() {
        let src = tempfile::tempdir().unwrap();
        let other = Db::open(src.path()).unwrap();
        other.with(|c| games::create(c, "From the other computer", None).map(|_| ())).unwrap();
        let file = other.backup_now().unwrap();
        drop(other);

        let here = tempfile::tempdir().unwrap();
        let db = Db::open(here.path()).unwrap();
        assert!(import_backup_file(&db, here.path()).is_err(), "a folder isn't a backup file");
        let r = import_backup_file(&db, &file).unwrap();
        assert_eq!(r.games, 1);
        let title: String = db.with(|c| Ok(c.query_row("SELECT title FROM games", [], |r| r.get(0))?)).unwrap();
        assert_eq!(title, "From the other computer");
    }
}
