//! Bringing a library over from another computer (Phase 6), e.g. from Windows (0.3.1 and
//! earlier) to Linux, or from one Linux machine to another.
//!
//! - **Import a backup file**: any Choumai backup (`.sqlite`, e.g. one made with "Back up now"
//!   on the other computer) replaces this library through `Db::replace_with` (integrity
//!   check, newer schema refused, prerestore backup, migration). Images aren't in a backup:
//!   `images::repair_paths` forgets the missing files and the image job downloads them again.
//! - **Import a library…** (a whole data folder) is `import.rs`.
//!
//! Both end with `adapt_for_this_os`: session log paths written on Windows are cleared.
//! Installs whose launcher isn't found are then moved with "Fix install paths"
//! (`installs::remap_*`) or show as Missing. Installs made on Windows have runner `native`,
//! so they need Proton or Wine picked by hand.

use std::path::Path;

use rusqlite::Connection;
use serde::Serialize;

use crate::db::{installs, Db};
use crate::error::{AppError, AppResult};

#[derive(Debug, Clone, Default, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Adapted {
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

/// A path written on Windows: `C:\…`, `C:/…` or `\\server\…`.
fn foreign_path(p: &str) -> bool {
    let b = p.as_bytes();
    (b.len() >= 2 && b[0].is_ascii_alphabetic() && b[1] == b':') || p.starts_with("\\\\")
}

/// Fits a library from Windows to this system. Idempotent. Stored Wine prefixes and Proton
/// choices are kept.
pub fn adapt_for_this_os(c: &Connection) -> AppResult<Adapted> {
    // One transaction: one commit however many rows change (each commit is an fsync).
    let tx = c.unchecked_transaction()?;
    let logs: Vec<(i64, String)> = tx
        .prepare("SELECT id, log_path FROM sessions WHERE log_path IS NOT NULL")?
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<Result<_, _>>()?;
    for (id, _) in logs.into_iter().filter(|(_, p)| foreign_path(p)) {
        tx.execute("UPDATE sessions SET log_path = NULL WHERE id = ?1", [id])?;
    }
    tx.commit()?;
    Ok(Adapted { missing_installs: installs::missing(c)?.len() })
}

/// Only the file name, for log lines (never the whole path).
pub fn file_name(p: &Path) -> String {
    p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

/// Replaces this library with the backup file `file` (from this or another computer), fits it
/// to this system and points its image rows at this data folder (`images_dir`). Images aren't
/// in a backup; the caller starts the download job afterwards. Runs off the main thread.
pub fn import_backup_file(db: &Db, file: &Path, images_dir: &Path) -> AppResult<BackupImport> {
    if !file.is_file() {
        return Err(AppError::msg(format!("{} isn't a file.", file.display())));
    }
    eprintln!("[choumai] import backup: start ({})", file_name(file));
    let t = std::time::Instant::now();
    db.replace_with(file, "This backup file", |_| Ok(()))?;
    eprintln!("[choumai] import backup: library replaced ({} ms)", t.elapsed().as_millis());
    let result = db.with(|c| {
        let adapted = adapt_for_this_os(c)?;
        let games = c.query_row("SELECT COUNT(*) FROM games", [], |r| r.get(0))?;
        Ok(BackupImport { games, adapted })
    })?;
    eprintln!(
        "[choumai] import backup: {} games, {} installs missing",
        result.games, result.adapted.missing_installs
    );
    repair_images(db, images_dir, "import backup");
    eprintln!("[choumai] import backup: done ({} ms)", t.elapsed().as_millis());
    Ok(result)
}

/// After the library was replaced: point image rows at this data folder and clear old
/// download errors, so the image job fetches what's missing. Failures are only logged (the
/// library itself is already in place).
pub fn repair_images(db: &Db, images_dir: &Path, what: &str) {
    let t = std::time::Instant::now();
    match crate::vndb::images::repair_paths(db, images_dir) {
        Ok(n) => eprintln!("[choumai] {what}: image paths repaired ({n} changed, {} ms)", t.elapsed().as_millis()),
        Err(e) => eprintln!("[choumai] {what}: can't repair image paths: {e}"),
    }
    if let Err(e) = db.with(|c| Ok(c.execute("UPDATE vndb_images SET download_error = NULL WHERE local_path IS NULL", [])?)) {
        eprintln!("[choumai] {what}: can't reset image download errors: {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::{games, installs::NewInstall};

    #[test]
    fn foreign_paths_are_windows_paths() {
        assert!(foreign_path(r"C:\Users\u\AppData\Roaming\app.choumai.launcher\logs\session-1.log"));
        assert!(foreign_path("C:/Users/u/x.log"));
        assert!(foreign_path(r"\\nas\vn\x.log"));
        assert!(!foreign_path("/home/u/.local/share/app.choumai.launcher/logs/session-1.log"));
    }

    /// A Windows backup (0.3.1) on Linux: Windows log paths cleared, playtime kept, installs
    /// left active and counted Missing until their paths are fixed; Linux paths untouched.
    #[test]
    fn backup_from_windows_is_adapted_for_linux() {
        let src = tempfile::tempdir().unwrap();
        let windows = Db::open(src.path()).unwrap();
        windows
            .with(|c| {
                let g = games::create(c, "Kite Story", None)?;
                let exe = installs::add(c, g, &NewInstall { exe_path: r"C:\Games\Kite\Game.exe".into(), name: None })?;
                // Installs made on Windows ran natively.
                c.execute("UPDATE installs SET runner = 'native' WHERE id = ?1", [exe])?;
                c.execute(
                    r"INSERT INTO sessions (game_id, install_id, started_at, last_heartbeat, duration_s, status, log_path)
                     VALUES ((SELECT game_id FROM installs WHERE id = ?1), ?1, '2026-01-01T00:00:00Z', '2026-01-01T02:00:00Z', 7200, 'ok',
                             'C:\Users\u\AppData\Roaming\app.choumai.launcher\logs\session-1.log'),
                            ((SELECT game_id FROM installs WHERE id = ?1), ?1, '2026-01-02T00:00:00Z', '2026-01-02T01:00:00Z', 3600, 'ok',
                             '/home/u/.local/share/app.choumai.launcher/logs/session-2.log')",
                    [exe],
                )?;
                Ok(())
            })
            .unwrap();
        let file = windows.backup_now().unwrap();
        drop(windows);

        let here = tempfile::tempdir().unwrap();
        let db = Db::open(here.path()).unwrap();
        db.replace_with(&file, "This backup file", |_| Ok(())).unwrap();
        let (adapted, playtime, logs, active) = db
            .with(|c| {
                let a = adapt_for_this_os(c)?;
                let playtime = games::summary(c, 1)?.playtime_s;
                let logs: Vec<Option<String>> =
                    c.prepare("SELECT log_path FROM sessions ORDER BY id")?.query_map([], |r| r.get(0))?.collect::<Result<_, _>>()?;
                let active: Vec<(String, String)> = c
                    .prepare("SELECT exe_path, runner FROM installs WHERE archived = 0")?
                    .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
                    .collect::<Result<_, _>>()?;
                Ok((a, playtime, logs, active))
            })
            .unwrap();
        assert_eq!(adapted, Adapted { missing_installs: 1 });
        assert_eq!(playtime, 10800, "playtime kept");
        assert_eq!(logs, vec![None, Some("/home/u/.local/share/app.choumai.launcher/logs/session-2.log".to_string())]);
        assert_eq!(active, vec![(r"C:\Games\Kite\Game.exe".to_string(), "native".to_string())], "kept active, runner unchanged");
        // Running it again changes nothing.
        assert_eq!(db.with(|c| adapt_for_this_os(c)).unwrap(), Adapted { missing_installs: 1 });
    }

    #[test]
    fn import_backup_file_replaces_the_library_and_refuses_non_files() {
        let src = tempfile::tempdir().unwrap();
        let other = Db::open(src.path()).unwrap();
        other
            .with(|c| {
                games::create(c, "From the other computer", None)?;
                // Image rows point into the other computer's data folder; one had failed there.
                c.execute_batch(
                    "INSERT INTO vndb_images (id, url, local_path) VALUES
                       ('cv1', 'https://t.vndb.org/cv/01/1.jpg', '/home/u/.local/share/app.choumai.launcher/images/cv/cv1.jpg'),
                       ('cv2', 'https://t.vndb.org/cv/02/2.jpg', '/home/u/.local/share/app.choumai.launcher/images/cv/cv2.jpg');
                     INSERT INTO vndb_images (id, url, download_error) VALUES ('cv3', 'https://t.vndb.org/cv/03/3.jpg', 'HTTP 500');",
                )?;
                Ok(())
            })
            .unwrap();
        let file = other.backup_now().unwrap();
        drop(other);

        let here = tempfile::tempdir().unwrap();
        let images = here.path().join("images");
        std::fs::create_dir_all(images.join("cv")).unwrap();
        std::fs::write(images.join("cv").join("cv1.jpg"), b"jpg").unwrap();
        let db = Db::open(here.path()).unwrap();
        assert!(import_backup_file(&db, here.path(), &images).is_err(), "a folder isn't a backup file");
        let r = import_backup_file(&db, &file, &images).unwrap();
        assert_eq!(r.games, 1);
        let title: String = db.with(|c| Ok(c.query_row("SELECT title FROM games", [], |r| r.get(0))?)).unwrap();
        assert_eq!(title, "From the other computer");
        // Image rows now point here (or are cleared for download), old errors are reset.
        let rows: Vec<(Option<String>, Option<String>)> = db
            .with(|c| {
                Ok(c.prepare("SELECT local_path, download_error FROM vndb_images ORDER BY id")?
                    .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
                    .collect::<Result<_, _>>()?)
            })
            .unwrap();
        assert_eq!(
            rows,
            vec![(Some(images.join("cv").join("cv1.jpg").to_string_lossy().into_owned()), None), (None, None), (None, None)]
        );
    }
}
