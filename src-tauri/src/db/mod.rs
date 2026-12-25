pub mod backup;
pub mod friends;
pub mod games;
pub mod installs;
pub mod labels;
pub mod migrations;
pub mod routes;
pub mod seed;
pub mod stats;
pub mod sessions;
pub mod ownership;
pub mod settings;
pub mod vndb_cache;
pub mod vndb_read;

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use rusqlite::Connection;

use crate::error::{AppError, AppResult};

pub const DB_FILE: &str = "library.sqlite";

/// The library database. One connection behind a mutex: commands are short,
/// and SQLite serialises writes anyway.
pub struct Db {
    conn: Mutex<Connection>,
    pub path: PathBuf,
    pub backups_dir: PathBuf,
}

impl Db {
    /// Opens (creating if needed) `<data_dir>/library.sqlite`, backing it up
    /// before any pending migration and once per day.
    pub fn open(data_dir: &Path) -> AppResult<Self> {
        fs::create_dir_all(data_dir)?;
        let path = data_dir.join(DB_FILE);
        let backups_dir = data_dir.join("backups");
        let existed = file_has_data(&path);
        let conn = open_and_migrate(&path, &backups_dir)?;
        if existed {
            // A failed daily backup is worth reporting but not worth refusing to start.
            if let Err(e) = backup::daily_if_needed(&conn, &backups_dir, chrono::Local::now().date_naive()) {
                eprintln!("[choumai] daily backup failed: {e}");
            }
        }
        Ok(Db { conn: Mutex::new(conn), path, backups_dir })
    }

    pub fn with<T>(&self, f: impl FnOnce(&mut Connection) -> AppResult<T>) -> AppResult<T> {
        let mut guard = self.conn.lock().map_err(|_| AppError::msg("Database lock poisoned"))?;
        f(&mut guard)
    }

    /// Like [`Db::with`], but never waits: `None` while another thread holds the database
    /// (e.g. an import). For the main thread's window events, which must not block.
    pub fn try_with<T>(&self, f: impl FnOnce(&mut Connection) -> AppResult<T>) -> Option<AppResult<T>> {
        match self.conn.try_lock() {
            Ok(mut guard) => Some(f(&mut guard)),
            Err(std::sync::TryLockError::WouldBlock) => None,
            Err(std::sync::TryLockError::Poisoned(_)) => Some(Err(AppError::msg("Database lock poisoned"))),
        }
    }

    pub fn backup_now(&self) -> AppResult<PathBuf> {
        self.with(|c| backup::create(c, &self.backups_dir, backup::Reason::Manual))
    }

    /// Replaces the live database with a backup. Takes a `prerestore` backup
    /// first, and puts it back if the restored file can't be opened.
    pub fn restore(&self, file_name: &str) -> AppResult<()> {
        let source = backup::resolve(&self.backups_dir, file_name)?;
        self.replace_with(&source, "This backup", |_| Ok(()))
    }

    /// Replaces the live database with the database file `source` (a backup, or an imported
    /// library), after `check` approves the live one. `what` names the source in errors.
    ///
    /// The source is first copied next to the library, **without the database lock** (it may
    /// sit on a USB stick or a network share, and every other database command waits for
    /// that lock), and that copy is what's checked and installed: the source itself may
    /// change or vanish afterwards. The lock then covers the prerestore backup, a rename and
    /// the migration.
    pub fn replace_with(&self, source: &Path, what: &str, check: impl FnOnce(&Connection) -> AppResult<()>) -> AppResult<()> {
        let staged = Staged::copy(source, &self.path).map_err(|e| AppError::msg(format!("{what} can't be read: {e}")))?;
        let version = backup::verify(&staged.path)
            .map_err(|e| AppError::msg(format!("{what} can't be used: {e}")))?;
        if version > migrations::LATEST {
            return Err(AppError::msg(format!(
                "{what} uses schema v{version}, but this version of Choumai only supports up to v{}. Update Choumai first.",
                migrations::LATEST
            )));
        }

        let mut guard = self.conn.lock().map_err(|_| AppError::msg("Database lock poisoned"))?;
        let running: i64 = guard.query_row("SELECT COUNT(*) FROM sessions WHERE status = 'running'", [], |r| r.get(0))?;
        if running > 0 {
            return Err(AppError::msg("A game is running. Close it first."));
        }
        check(&guard)?;
        let safety = backup::create(&guard, &self.backups_dir, backup::Reason::PreRestore)?;

        // Close the live connection (this also checkpoints and removes the WAL).
        let old = std::mem::replace(&mut *guard, Connection::open_in_memory()?);
        old.close().map_err(|(_, e)| AppError::from(e))?;

        let installed = staged.install(&self.path).and_then(|()| open_and_migrate(&self.path, &self.backups_dir));
        match installed {
            Ok(conn) => {
                *guard = conn;
                Ok(())
            }
            Err(e) => {
                // Roll back to the state before the restore.
                replace_db_file(&safety, &self.path)?;
                *guard = open_and_migrate(&self.path, &self.backups_dir)?;
                Err(AppError::msg(format!("Restore failed, your library was left unchanged: {e}")))
            }
        }
    }

    #[cfg(test)]
    pub fn open_in_memory() -> Self {
        let mut c = Connection::open_in_memory().unwrap();
        configure(&c).unwrap();
        migrations::MIGRATIONS.to_latest(&mut c).unwrap();
        Db { conn: Mutex::new(c), path: PathBuf::new(), backups_dir: PathBuf::new() }
    }
}

fn file_has_data(path: &Path) -> bool {
    fs::metadata(path).map(|m| m.len() > 0).unwrap_or(false)
}

fn configure(conn: &Connection) -> AppResult<()> {
    conn.pragma_update(None, "foreign_keys", true)?;
    conn.query_row("PRAGMA journal_mode = WAL", [], |_| Ok(()))?;
    conn.busy_timeout(std::time::Duration::from_secs(5))?;
    Ok(())
}

/// Opens the database file and migrates it to the latest schema. If the file
/// already holds data and migrations are pending, it's backed up first, and a
/// failed backup aborts before anything is changed.
pub fn open_and_migrate(path: &Path, backups_dir: &Path) -> AppResult<Connection> {
    let existed = file_has_data(path);
    let mut conn = Connection::open(path)?;
    configure(&conn)?;

    let version = migrations::user_version(&conn)?;
    if version > migrations::LATEST {
        return Err(AppError::msg(format!(
            "Your library uses schema v{version}, which is newer than this version of Choumai supports (v{}). Update Choumai.",
            migrations::LATEST
        )));
    }
    if existed && version < migrations::LATEST {
        backup::create(&conn, backups_dir, backup::Reason::PreMigrate(version)).map_err(|e| {
            AppError::msg(format!("Couldn't back up your library before updating it, so nothing was changed. {e}"))
        })?;
    }
    migrations::MIGRATIONS.to_latest(&mut conn)?;
    Ok(conn)
}

/// Copies `from` next to `to`, then renames it over `to`, removing any stale WAL files.
fn replace_db_file(from: &Path, to: &Path) -> AppResult<()> {
    Staged::copy(from, to)?.install(to)
}

/// A private copy of a database file, next to the library it may replace (same folder, so
/// installing it is a rename). Deleted on drop unless it was installed.
struct Staged {
    path: PathBuf,
}

impl Staged {
    fn copy(from: &Path, library: &Path) -> AppResult<Staged> {
        // Its own name per copy: two replaces never share a file.
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let staged = Staged { path: library.with_extension(format!("sqlite.incoming-{}-{n}.tmp", std::process::id())) };
        fs::copy(from, &staged.path)?;
        Ok(staged)
    }

    /// Renames the copy over `to`, removing any stale WAL files of the old database.
    fn install(self, to: &Path) -> AppResult<()> {
        // Opening the copy to check it may have left WAL files of its own.
        self.remove_side_files();
        for ext in ["sqlite-wal", "sqlite-shm"] {
            let _ = fs::remove_file(to.with_extension(ext));
        }
        fs::rename(&self.path, to)?;
        Ok(())
    }

    fn remove_side_files(&self) {
        for suffix in ["-wal", "-shm"] {
            let mut p = self.path.clone().into_os_string();
            p.push(suffix);
            let _ = fs::remove_file(p);
        }
    }
}

impl Drop for Staged {
    fn drop(&mut self) {
        // Already renamed away after an install: nothing to remove then.
        let _ = fs::remove_file(&self.path);
        self.remove_side_files();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn count_backups(db: &Db, reason: &str) -> usize {
        backup::list(&db.backups_dir).unwrap().iter().filter(|b| b.reason.starts_with(reason)).count()
    }

    #[test]
    fn fresh_db_has_no_backups() {
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open(dir.path()).unwrap();
        assert!(backup::list(&db.backups_dir).unwrap().is_empty());
    }

    #[test]
    fn reopen_takes_daily_but_no_premigrate_when_current() {
        let dir = tempfile::tempdir().unwrap();
        drop(Db::open(dir.path()).unwrap());
        let db = Db::open(dir.path()).unwrap();
        assert_eq!(count_backups(&db, "daily"), 1);
        assert_eq!(count_backups(&db, "premigrate"), 0);
        drop(db);
        let db = Db::open(dir.path()).unwrap();
        assert_eq!(count_backups(&db, "daily"), 1, "only one daily backup per day");
    }

    #[test]
    fn pending_migration_is_backed_up_first() {
        let dir = tempfile::tempdir().unwrap();
        // A database at schema v0 that holds data, i.e. one from "before" migration 1.
        let path = dir.path().join(DB_FILE);
        Connection::open(&path).unwrap().execute_batch("CREATE TABLE legacy (x); INSERT INTO legacy VALUES (1);").unwrap();
        let db = Db::open(dir.path()).unwrap();
        let backups = backup::list(&db.backups_dir).unwrap();
        let pre: Vec<_> = backups.iter().filter(|b| b.reason == "premigrate-v0").collect();
        assert_eq!(pre.len(), 1);
        assert_eq!(pre[0].schema_version, Some(0));
        assert_eq!(db.with(|c| migrations::user_version(c)).unwrap(), migrations::LATEST);
    }

    #[test]
    fn v1_database_is_backed_up_and_upgraded_with_data() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(DB_FILE);
        {
            let mut c = Connection::open(&path).unwrap();
            migrations::MIGRATIONS.to_version(&mut c, 1).unwrap();
            c.execute_batch(
                "INSERT INTO games (id, title, date_added, local_modified_at) VALUES (1, 'Kept', 'x', 'x');
                 INSERT INTO release_ownership (release_id, status, local_modified_at) VALUES ('r9', 1, 'x');",
            )
            .unwrap();
        }
        let db = Db::open(dir.path()).unwrap();
        let pre: Vec<_> = backup::list(&db.backups_dir).unwrap().into_iter().filter(|b| b.reason == "premigrate-v1").collect();
        assert_eq!(pre.len(), 1);
        assert_eq!(pre[0].schema_version, Some(1));
        let (title, status): (String, i64) = db
            .with(|c| {
                Ok(c.query_row(
                    "SELECT g.title, o.status FROM games g, release_ownership o WHERE g.id = 1 AND o.release_id = 'r9'",
                    [],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )?)
            })
            .unwrap();
        assert_eq!((title.as_str(), status), ("Kept", 1));
        assert_eq!(db.with(|c| migrations::user_version(c)).unwrap(), migrations::LATEST);
    }

    #[test]
    fn failed_premigrate_backup_aborts_migration() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(DB_FILE);
        Connection::open(&path).unwrap().execute_batch("CREATE TABLE legacy (x);").unwrap();
        // Make the backups "directory" a file so the backup can't be written.
        fs::write(dir.path().join("backups"), b"").unwrap();
        assert!(Db::open(dir.path()).is_err());
        let c = Connection::open(&path).unwrap();
        assert_eq!(migrations::user_version(&c).unwrap(), 0, "schema must be untouched");
    }

    #[test]
    fn newer_schema_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(DB_FILE);
        Connection::open(&path).unwrap().execute_batch("PRAGMA user_version = 999;").unwrap();
        assert!(Db::open(dir.path()).is_err());
    }

    #[test]
    fn restore_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open(dir.path()).unwrap();
        let game = db.with(|c| games::create(c, "Before", None)).unwrap();
        let snap = db.backup_now().unwrap();
        db.with(|c| games::update(c, game, &games::GameUpdate { title: "After".into(), original_title: None, notes: String::new() }))
            .unwrap();

        db.restore(snap.file_name().unwrap().to_str().unwrap()).unwrap();
        let title: String = db.with(|c| Ok(c.query_row("SELECT title FROM games", [], |r| r.get(0))?)).unwrap();
        assert_eq!(title, "Before");
        assert_eq!(count_backups(&db, "prerestore"), 1);

        // The prerestore backup holds the state from just before the restore.
        let pre = backup::list(&db.backups_dir).unwrap().into_iter().find(|b| b.reason == "prerestore").unwrap();
        let c = Connection::open(db.backups_dir.join(pre.file_name)).unwrap();
        let t: String = c.query_row("SELECT title FROM games", [], |r| r.get(0)).unwrap();
        assert_eq!(t, "After");
    }

    #[test]
    fn restore_refuses_newer_schema_and_corrupt_files() {
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open(dir.path()).unwrap();
        fs::create_dir_all(&db.backups_dir).unwrap();

        let newer = "choumai-20200101-120000-manual.sqlite";
        Connection::open(db.backups_dir.join(newer)).unwrap().execute_batch("PRAGMA user_version = 999;").unwrap();
        assert!(db.restore(newer).unwrap_err().to_string().contains("v999"));

        let corrupt = "choumai-20200102-120000-manual.sqlite";
        fs::write(db.backups_dir.join(corrupt), vec![7u8; 4096]).unwrap();
        assert!(db.restore(corrupt).is_err());

        assert_eq!(count_backups(&db, "prerestore"), 0, "refused restores must not touch anything");
    }

    /// Review item 9 (0.5.0): the file that's installed is the copy that was checked, made
    /// before the database is locked. The source may sit on a USB stick or a network share:
    /// it can change or vanish after the check, and copying it must not hold the lock.
    #[test]
    fn replace_installs_the_checked_copy_not_the_source_as_it_is_later() {
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open(dir.path()).unwrap();
        db.with(|c| games::create(c, "Checked", None)).unwrap();
        let checked = db.backup_now().unwrap();
        db.with(|c| Ok(c.execute("UPDATE games SET title = 'Swapped in later'", [])?)).unwrap();
        let other = db.backup_now().unwrap();
        db.with(|c| Ok(c.execute("UPDATE games SET title = 'Live'", [])?)).unwrap();
        let title = |db: &Db| -> String { db.with(|c| Ok(c.query_row("SELECT title FROM games", [], |r| r.get(0))?)).unwrap() };

        // `check` runs under the lock, after the source was verified: the source changes now.
        let source = dir.path().join("on-a-usb-stick.sqlite");
        fs::copy(&checked, &source).unwrap();
        db.replace_with(&source, "This backup file", |_| {
            fs::copy(&other, &source)?;
            Ok(())
        })
        .unwrap();
        assert_eq!(title(&db), "Checked", "not what the file became after the check");

        // Or it's gone by then (stick pulled): the checked copy is still installed.
        fs::copy(&other, &source).unwrap();
        db.replace_with(&source, "This backup file", |_| {
            fs::remove_file(&source)?;
            Ok(())
        })
        .unwrap();
        assert_eq!(title(&db), "Swapped in later");

        // Nothing is left behind next to the library.
        let left: Vec<String> = fs::read_dir(dir.path())
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|n| n.contains("tmp"))
            .collect();
        assert!(left.is_empty(), "{left:?}");
    }

    /// A source that can't be used leaves no staged copy behind either.
    #[test]
    fn a_refused_source_leaves_no_staged_copy() {
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open(dir.path()).unwrap();
        let bad = dir.path().join("not-a-library.sqlite");
        fs::write(&bad, vec![7u8; 4096]).unwrap();
        assert!(db.replace_with(&bad, "This backup file", |_| Ok(())).is_err());
        assert!(db.replace_with(&dir.path().join("missing.sqlite"), "This backup file", |_| Ok(())).is_err());
        let names: Vec<String> = fs::read_dir(dir.path()).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        assert!(!names.iter().any(|n| n.contains("tmp")), "{names:?}");
    }

    #[test]
    fn try_with_never_waits_for_a_busy_database() {
        let db = std::sync::Arc::new(Db::open_in_memory());
        assert_eq!(db.try_with(|_| Ok(1)).unwrap().unwrap(), 1);
        let (held_tx, held_rx) = std::sync::mpsc::channel();
        let (release_tx, release_rx) = std::sync::mpsc::channel::<()>();
        let holder = {
            let db = db.clone();
            std::thread::spawn(move || {
                db.with(|_| {
                    held_tx.send(()).unwrap();
                    release_rx.recv().unwrap();
                    Ok(())
                })
                .unwrap()
            })
        };
        held_rx.recv().unwrap();
        assert!(db.try_with(|_| Ok(())).is_none(), "busy: returns at once instead of waiting");
        release_tx.send(()).unwrap();
        holder.join().unwrap();
        assert!(db.try_with(|_| Ok(())).is_some());
    }

    #[test]
    fn restore_blocked_while_running() {
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open(dir.path()).unwrap();
        let snap = db.backup_now().unwrap();
        db.with(|c| {
            let g = games::create(c, "G", None)?;
            let i = installs::add(c, g, &installs::NewInstall { exe_path: "/g/g.exe".into(), name: None })?;
            c.execute(
                "INSERT INTO sessions (game_id, install_id, started_at, last_heartbeat, status) VALUES ((SELECT game_id FROM installs WHERE id = ?1), ?1, 'x', 'x', 'running')",
                [i],
            )?;
            Ok(())
        })
        .unwrap();
        let err = db.restore(snap.file_name().unwrap().to_str().unwrap()).unwrap_err();
        assert!(err.to_string().contains("running"));
    }
}
