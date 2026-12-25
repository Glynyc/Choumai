//! SQLite backups in `<data>/backups/`.
//!
//! File names: `choumai-<YYYYMMDD-HHMMSS>-<reason>[-n].sqlite`, where reason is
//! `premigrate-v<N>` (N = schema version inside the backup), `daily`, `manual`
//! or `prerestore`. `-n` only appears when two backups land in the same second.
//!
//! Backups are written with `VACUUM INTO` to a hidden temp file, checked with
//! `PRAGMA integrity_check`, then renamed into place, so a half-written file
//! never looks like a finished backup.

use std::fs;
use std::path::{Path, PathBuf};

use chrono::{Local, NaiveDate, NaiveDateTime};
use rusqlite::{Connection, OpenFlags};
use serde::Serialize;

use crate::error::{AppError, AppResult};

/// How many `daily` and how many `premigrate` backups to keep (separately).
pub const KEEP: usize = 7;

const PREFIX: &str = "choumai-";
const EXT: &str = ".sqlite";

/// Deletes one old backup file.
type Remove<'a> = dyn Fn(&Path) -> std::io::Result<()> + 'a;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reason {
    /// Schema version of the database being backed up.
    PreMigrate(u32),
    Daily,
    Manual,
    PreRestore,
}

impl Reason {
    fn tag(self) -> String {
        match self {
            Reason::PreMigrate(v) => format!("premigrate-v{v}"),
            Reason::Daily => "daily".into(),
            Reason::Manual => "manual".into(),
            Reason::PreRestore => "prerestore".into(),
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupInfo {
    pub file_name: String,
    /// Local time the backup was taken, `YYYY-MM-DDTHH:MM:SS`.
    pub created_at: String,
    /// `premigrate-vN`, `daily`, `manual` or `prerestore`.
    pub reason: String,
    pub size_bytes: u64,
    /// `None` if the file can't be read as a database.
    pub schema_version: Option<u32>,
}

/// Backs up the database behind `conn` into `dir`, verifies it, and prunes old
/// automatic backups (best effort). Returns the new file's path.
pub fn create(conn: &Connection, dir: &Path, reason: Reason) -> AppResult<PathBuf> {
    create_with(conn, dir, reason, &|p| fs::remove_file(p))
}

/// [`create`] with the function that deletes an old backup (tests make it fail).
fn create_with(conn: &Connection, dir: &Path, reason: Reason, remove: &Remove<'_>) -> AppResult<PathBuf> {
    fs::create_dir_all(dir)?;
    let stamp = Local::now().format("%Y%m%d-%H%M%S");
    let base = format!("{PREFIX}{stamp}-{}", reason.tag());

    let mut target = dir.join(format!("{base}{EXT}"));
    let mut n = 2;
    while target.exists() {
        target = dir.join(format!("{base}-{n}{EXT}"));
        n += 1;
    }

    let tmp = dir.join(format!(".{base}.tmp"));
    let _ = fs::remove_file(&tmp);
    let tmp_str = tmp.to_str().ok_or_else(|| AppError::msg("Backup path is not valid UTF-8"))?;
    if let Err(e) = conn.execute("VACUUM INTO ?1", [tmp_str]) {
        let _ = fs::remove_file(&tmp);
        return Err(AppError::msg(format!("Backup failed: {e}")));
    }
    if let Err(e) = verify(&tmp) {
        let _ = fs::remove_file(&tmp);
        return Err(AppError::msg(format!("Backup failed its integrity check and was deleted: {e}")));
    }
    fs::rename(&tmp, &target)?;
    // The backup is done and verified: cleaning up old ones can't undo that.
    prune(dir, remove);
    Ok(target)
}

/// Runs `PRAGMA integrity_check` on a database file and returns its schema version.
pub fn verify(path: &Path) -> AppResult<u32> {
    let c = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX)?;
    let result: String = c.query_row("PRAGMA integrity_check", [], |r| r.get(0))?;
    if result != "ok" {
        return Err(AppError::msg(format!("integrity check reported: {result}")));
    }
    Ok(c.query_row("PRAGMA user_version", [], |r| r.get(0))?)
}

/// Takes a `daily` backup unless one already exists for `today`.
pub fn daily_if_needed(conn: &Connection, dir: &Path, today: NaiveDate) -> AppResult<Option<PathBuf>> {
    let have_today = list(dir)?
        .iter()
        .filter(|b| b.reason == "daily")
        .filter_map(|b| parse_name(&b.file_name))
        .any(|(t, _)| t.date() == today);
    if have_today {
        return Ok(None);
    }
    create(conn, dir, Reason::Daily).map(Some)
}

/// All backups in `dir`, newest first.
pub fn list(dir: &Path) -> AppResult<Vec<BackupInfo>> {
    let rd = match fs::read_dir(dir) {
        Ok(rd) => rd,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(vec![]),
        Err(e) => return Err(e.into()),
    };
    let mut out = vec![];
    for entry in rd {
        // One unreadable entry doesn't hide the other backups.
        let Ok(entry) = entry else { continue };
        let name = entry.file_name().to_string_lossy().into_owned();
        let Some((time, reason)) = parse_name(&name) else { continue };
        let Ok(meta) = entry.metadata() else { continue };
        if !meta.is_file() {
            continue;
        }
        out.push(BackupInfo {
            schema_version: read_schema_version(&entry.path()),
            file_name: name,
            created_at: time.format("%Y-%m-%dT%H:%M:%S").to_string(),
            reason,
            size_bytes: meta.len(),
        });
    }
    // Names start with a sortable timestamp.
    out.sort_by(|a, b| b.file_name.cmp(&a.file_name));
    Ok(out)
}

/// Resolves a backup file name from the UI to a path inside `dir`, rejecting
/// anything that isn't a plain backup file name (no separators, no `..`).
pub fn resolve(dir: &Path, file_name: &str) -> AppResult<PathBuf> {
    let plain = !file_name.contains(['/', '\\']) && file_name != ".." && parse_name(file_name).is_some();
    let path = dir.join(file_name);
    if !plain || !path.is_file() {
        return Err(AppError::msg(format!("Backup not found: {file_name}")));
    }
    Ok(path)
}

pub fn delete(dir: &Path, file_name: &str) -> AppResult<()> {
    fs::remove_file(resolve(dir, file_name)?)?;
    Ok(())
}

/// Keeps the newest [`KEEP`] `daily` and the newest [`KEEP`] `premigrate`
/// backups. `manual` and `prerestore` backups are never removed here.
///
/// Best effort: a file that can't be removed (or a folder that can't be listed) is logged
/// and left, and the rest is still pruned. It never fails the backup that was just made:
/// a failed premigrate backup would stop Choumai from starting.
fn prune(dir: &Path, remove: &Remove<'_>) {
    let all = match list(dir) {
        Ok(all) => all, // newest first
        Err(e) => return eprintln!("[choumai] backup: can't list old backups to prune them: {e}"),
    };
    for group in [|r: &str| r == "daily", |r: &str| r.starts_with("premigrate")] {
        for old in all.iter().filter(|b| group(&b.reason)).skip(KEEP) {
            if let Err(e) = remove(&dir.join(&old.file_name)) {
                eprintln!("[choumai] backup: can't remove old backup {}: {e}", old.file_name);
            }
        }
    }
}

fn read_schema_version(path: &Path) -> Option<u32> {
    let c = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX).ok()?;
    c.query_row("PRAGMA user_version", [], |r| r.get(0)).ok()
}

/// `choumai-20261128-160000-daily-2.sqlite` → (2026-11-28 16:00:00, "daily").
fn parse_name(name: &str) -> Option<(NaiveDateTime, String)> {
    let rest = name.strip_prefix(PREFIX)?.strip_suffix(EXT)?;
    if rest.len() < 17 || rest.as_bytes().get(15) != Some(&b'-') {
        return None;
    }
    let (stamp, reason) = (&rest[..15], &rest[16..]);
    let time = NaiveDateTime::parse_from_str(stamp, "%Y%m%d-%H%M%S").ok()?;
    // Drop a same-second collision counter (`-2`, `-3`, …).
    let reason = match reason.rsplit_once('-') {
        Some((head, n)) if !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()) => head,
        _ => reason,
    };
    let known = matches!(reason, "daily" | "manual" | "prerestore")
        || reason.strip_prefix("premigrate-v").is_some_and(|v| v.parse::<u32>().is_ok());
    known.then(|| (time, reason.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn db_with_data() -> Connection {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch("CREATE TABLE t (x); INSERT INTO t VALUES (42); PRAGMA user_version = 3;").unwrap();
        c
    }

    fn fake_backup(dir: &Path, stamp: &str, reason: &str) {
        let c = Connection::open(dir.join(format!("{PREFIX}{stamp}-{reason}{EXT}"))).unwrap();
        c.execute_batch("CREATE TABLE t (x);").unwrap();
    }

    #[test]
    fn parses_names() {
        let (t, r) = parse_name("choumai-20261128-160000-daily.sqlite").unwrap();
        assert_eq!(t.to_string(), "2026-11-28 16:00:00");
        assert_eq!(r, "daily");
        assert_eq!(parse_name("choumai-20261128-160000-premigrate-v3-2.sqlite").unwrap().1, "premigrate-v3");
        assert!(parse_name("choumai-20261128-160000-weird.sqlite").is_none());
        assert!(parse_name(".choumai-20261128-160000-daily.tmp").is_none());
        assert!(parse_name("library.sqlite").is_none());
    }

    #[test]
    fn create_verifies_and_contains_data() {
        let dir = tempfile::tempdir().unwrap();
        let c = db_with_data();
        let p = create(&c, dir.path(), Reason::Manual).unwrap();
        assert_eq!(verify(&p).unwrap(), 3);
        let b = Connection::open(&p).unwrap();
        let x: i64 = b.query_row("SELECT x FROM t", [], |r| r.get(0)).unwrap();
        assert_eq!(x, 42);
        // Same second → collision suffix, still listed with the right reason.
        create(&c, dir.path(), Reason::Manual).unwrap();
        let l = list(dir.path()).unwrap();
        assert_eq!(l.len(), 2);
        assert!(l.iter().all(|b| b.reason == "manual" && b.schema_version == Some(3)));
    }

    #[test]
    fn daily_once_per_day() {
        let dir = tempfile::tempdir().unwrap();
        let c = db_with_data();
        let today = Local::now().date_naive();
        assert!(daily_if_needed(&c, dir.path(), today).unwrap().is_some());
        assert!(daily_if_needed(&c, dir.path(), today).unwrap().is_none());
        // An old daily backup doesn't count for today.
        let dir2 = tempfile::tempdir().unwrap();
        fake_backup(dir2.path(), "20200101-120000", "daily");
        assert!(daily_if_needed(&c, dir2.path(), today).unwrap().is_some());
    }

    #[test]
    fn retention_keeps_seven_of_each_and_all_manual() {
        let dir = tempfile::tempdir().unwrap();
        for d in 1..=10 {
            fake_backup(dir.path(), &format!("202001{d:02}-120000"), "daily");
            fake_backup(dir.path(), &format!("202001{d:02}-130000"), "premigrate-v1");
            fake_backup(dir.path(), &format!("202001{d:02}-140000"), "manual");
            fake_backup(dir.path(), &format!("202001{d:02}-150000"), "prerestore");
        }
        prune(dir.path(), &|p| fs::remove_file(p));
        let l = list(dir.path()).unwrap();
        let count = |f: fn(&str) -> bool| l.iter().filter(|b| f(&b.reason)).count();
        assert_eq!(count(|r| r == "daily"), KEEP);
        assert_eq!(count(|r| r.starts_with("premigrate")), KEEP);
        assert_eq!(count(|r| r == "manual"), 10);
        assert_eq!(count(|r| r == "prerestore"), 10);
        // The newest ones survive.
        assert!(l.iter().any(|b| b.file_name == "choumai-20200110-120000-daily.sqlite"));
        assert!(!l.iter().any(|b| b.file_name == "choumai-20200103-120000-daily.sqlite"));
    }

    /// Review item 13 (0.5.0): an old backup that can't be deleted (read-only or immutable
    /// file, a folder restored by root) must not make the new backup count as failed. A failed
    /// premigrate backup stops Choumai from starting, a failed prerestore one blocks restore.
    #[test]
    fn a_backup_that_cannot_be_pruned_does_not_fail_the_new_one() {
        let dir = tempfile::tempdir().unwrap();
        for d in 1..=9 {
            fake_backup(dir.path(), &format!("202001{d:02}-120000"), "premigrate-v1");
        }
        let stuck = "choumai-20200101-120000-premigrate-v1.sqlite";
        let tried = std::cell::RefCell::new(vec![]);
        let remove = |p: &Path| {
            let name = p.file_name().unwrap().to_string_lossy().into_owned();
            tried.borrow_mut().push(name.clone());
            if name == stuck {
                return Err(std::io::Error::from(std::io::ErrorKind::PermissionDenied));
            }
            fs::remove_file(p)
        };
        let c = db_with_data();
        let p = create_with(&c, dir.path(), Reason::PreMigrate(3), &remove).expect("the new backup is fine");
        assert_eq!(verify(&p).unwrap(), 3);
        // The stuck one stays, and the others past the limit are still removed.
        let names: Vec<String> = list(dir.path()).unwrap().into_iter().map(|b| b.file_name).collect();
        assert_eq!(names.len(), KEEP + 1);
        assert!(names.iter().any(|n| n == stuck));
        assert!(!names.iter().any(|n| n == "choumai-20200102-120000-premigrate-v1.sqlite"));
        assert!(!names.iter().any(|n| n == "choumai-20200103-120000-premigrate-v1.sqlite"));
        assert_eq!(tried.borrow().len(), 3);
    }

    #[test]
    fn corrupt_file_fails_verification() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("choumai-20200101-120000-manual.sqlite");
        fs::write(&p, b"this is not a database at all, just some bytes padded out to look big enough").unwrap();
        assert!(verify(&p).is_err());
    }

    #[test]
    fn resolve_rejects_path_tricks() {
        let dir = tempfile::tempdir().unwrap();
        fake_backup(dir.path(), "20200101-120000", "manual");
        assert!(resolve(dir.path(), "choumai-20200101-120000-manual.sqlite").is_ok());
        assert!(resolve(dir.path(), "../library.sqlite").is_err());
        assert!(resolve(dir.path(), "choumai-20200101-120000-manual.sqlite/..").is_err());
        assert!(resolve(dir.path(), "missing.sqlite").is_err());
    }
}
