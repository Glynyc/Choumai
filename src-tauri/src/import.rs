//! Importing a whole library from another Choumai data folder: on the first start of a
//! release build, the dev build's `dev-data` (database with settings, images, backups,
//! session logs and, if chosen, Wine prefixes). The source folder is only ever read:
//! the database is snapshotted through a read-only connection (`VACUUM INTO`) and files
//! are copied, never moved. The VNDB token isn't part of it (it stays in the keyring,
//! shared by both builds).

use std::fs;
use std::path::{Path, PathBuf};

use rusqlite::{params, Connection, OpenFlags};
use serde::Serialize;

use crate::db::{settings, Db, DB_FILE};
use crate::error::{AppError, AppResult};

/// Folders copied besides the database. Prefixes are optional (they can be large).
const DIRS: &[&str] = &["images", "backups", "logs"];
const PREFIXES: &str = "prefixes";
/// Set in the new library when the user declines the first-start offer.
pub const DISMISSED_KEY: &str = "dev_import_dismissed";

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Source {
    pub path: String,
    pub games: i64,
    pub installs: i64,
    pub schema: u32,
    pub db_bytes: u64,
    pub images_bytes: u64,
    pub backups_bytes: u64,
    pub logs_bytes: u64,
    pub prefixes_bytes: u64,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Summary {
    pub games: i64,
    pub files: u64,
    pub bytes: u64,
    pub prefixes: bool,
    /// Set by the command after `migrate::adapt_for_this_os`.
    #[serde(flatten)]
    pub adapted: crate::migrate::Adapted,
}

/// The dev build's data folder as a path string. Release builds only know one if it was given
/// at build time (`CHOUMAI_DEV_IMPORT_DIR`, for a personal build next to a dev checkout), so
/// published binaries carry no build-machine path; debug builds use `<project>/dev-data`.
fn baked_dev_dir() -> Option<&'static str> {
    if let Some(dir) = option_env!("CHOUMAI_DEV_IMPORT_DIR") {
        return Some(dir);
    }
    #[cfg(debug_assertions)]
    return Some(concat!(env!("CARGO_MANIFEST_DIR"), "/../dev-data"));
    #[cfg(not(debug_assertions))]
    None
}

/// The dev build's data folder, if this build knows one and it holds a library.
pub fn dev_data_candidate() -> Option<PathBuf> {
    fs::canonicalize(baked_dev_dir()?).ok().filter(|p| p.join(DB_FILE).is_file())
}

/// What a data folder holds, read without changing it.
pub fn inspect(from: &Path) -> AppResult<Source> {
    let db = from.join(DB_FILE);
    if !db.is_file() {
        return Err(AppError::msg(format!("{} has no Choumai library ({DB_FILE}).", from.display())));
    }
    let copy = DbCopy::new(from, &std::env::temp_dir())?;
    let c = open_read_only(&copy.db)?;
    let count = |sql: &str| -> AppResult<i64> { Ok(c.query_row(sql, [], |r| r.get(0))?) };
    Ok(Source {
        path: from.to_string_lossy().into_owned(),
        games: count("SELECT COUNT(*) FROM games")?,
        installs: count("SELECT COUNT(*) FROM installs WHERE archived = 0")?,
        schema: c.query_row("PRAGMA user_version", [], |r| r.get(0))?,
        db_bytes: fs::metadata(&db).map(|m| m.len()).unwrap_or(0)
            + fs::metadata(from.join(format!("{DB_FILE}-wal"))).map(|m| m.len()).unwrap_or(0),
        images_bytes: tree_size(&from.join("images")),
        backups_bytes: tree_size(&from.join("backups")),
        logs_bytes: tree_size(&from.join("logs")),
        prefixes_bytes: tree_size(&from.join(PREFIXES)),
    })
}

/// The first-start offer: the dev library, if this is a release build (or
/// `CHOUMAI_OFFER_DEV_IMPORT=1`), the current library is empty, the user hasn't declined,
/// and the dev folder isn't the one in use.
pub fn offer(db: &Db, data_dir: &Path) -> AppResult<Option<Source>> {
    let forced = std::env::var("CHOUMAI_OFFER_DEV_IMPORT").is_ok_and(|v| v == "1");
    if cfg!(debug_assertions) && !forced {
        return Ok(None);
    }
    let Some(dev) = dev_data_candidate() else { return Ok(None) };
    if same_dir(&dev, data_dir) {
        return Ok(None);
    }
    let (empty, dismissed) = db.with(|c| Ok((library_is_empty(c)?, settings::all(c)?.contains_key(DISMISSED_KEY))))?;
    if !empty || dismissed {
        return Ok(None);
    }
    inspect(&dev).map(Some)
}

pub fn dismiss(db: &Db) -> AppResult<()> {
    db.with(|c| settings::set_internal(c, DISMISSED_KEY, Some(&chrono::Utc::now().to_rfc3339())))
}

fn library_is_empty(c: &Connection) -> AppResult<bool> {
    Ok(c.query_row("SELECT COUNT(*) FROM games", [], |r| r.get::<_, i64>(0))? == 0)
}

/// Imports the library in `from` into `data_dir` (whose library must be empty).
/// Order: snapshot the database and point its stored paths at `data_dir`, copy the folders
/// (existing files in `data_dir` are kept), then swap the database in (`Db::replace_with`,
/// which migrates an older schema with a premigrate backup first).
pub fn import(db: &Db, data_dir: &Path, from: &Path, with_prefixes: bool) -> AppResult<Summary> {
    // Wine prefixes are useless on Windows (games run natively), and full of symlinks.
    let with_prefixes = with_prefixes && !cfg!(windows);
    let from = fs::canonicalize(from).map_err(|e| AppError::msg(format!("Can't open {}: {e}", from.display())))?;
    if same_dir(&from, data_dir) {
        return Err(AppError::msg("That's the data folder Choumai is already using."));
    }
    let source = inspect(&from)?;
    if !db.with(|c| library_is_empty(c))? {
        return Err(AppError::msg("Your library here isn't empty, so nothing was imported (importing replaces the whole library)."));
    }

    let snapshot = data_dir.join(".import.sqlite");
    let _ = fs::remove_file(&snapshot);
    let result = (|| {
        let snap = snapshot.to_str().ok_or_else(|| AppError::msg("Data folder path is not valid UTF-8"))?;
        let copy = DbCopy::new(&from, data_dir)?;
        open_read_only(&copy.db)?
            .execute("VACUUM INTO ?1", [snap])
            .map_err(|e| AppError::msg(format!("Couldn't read the library in {}: {e}", from.display())))?;
        rewrite_paths(&snapshot, &from, data_dir)?;

        let mut copied = (0u64, 0u64);
        let mut dirs: Vec<&str> = DIRS.to_vec();
        if with_prefixes {
            dirs.push(PREFIXES);
        }
        for d in dirs {
            let (files, bytes) = copy_tree(&from.join(d), &data_dir.join(d))?;
            copied.0 += files;
            copied.1 += bytes;
        }
        db.replace_with(&snapshot, "The imported library", |c| {
            if library_is_empty(c)? {
                Ok(())
            } else {
                Err(AppError::msg("Your library here isn't empty any more, so nothing was imported."))
            }
        })?;
        Ok(Summary { games: source.games, files: copied.0, bytes: copied.1, prefixes: with_prefixes, adapted: Default::default() })
    })();
    let _ = fs::remove_file(&snapshot);
    result
}

/// A private copy of a library's database files (`library.sqlite` and its `-wal`), so that
/// reading it never creates or touches anything in the source folder: SQLite opens a WAL
/// database with `-wal`/`-shm` files beside it, even read-only. Deleted on drop.
struct DbCopy {
    dir: PathBuf,
    db: PathBuf,
}

impl DbCopy {
    fn new(from: &Path, parent: &Path) -> AppResult<Self> {
        let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
        let dir = parent.join(format!(".choumai-import-{}-{nanos}", std::process::id()));
        fs::create_dir_all(&dir)?;
        let copy = DbCopy { db: dir.join(DB_FILE), dir };
        fs::copy(from.join(DB_FILE), &copy.db)?;
        let wal = from.join(format!("{DB_FILE}-wal"));
        if wal.is_file() {
            fs::copy(&wal, copy.dir.join(format!("{DB_FILE}-wal")))?;
        }
        Ok(copy)
    }
}

impl Drop for DbCopy {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

fn open_read_only(path: &Path) -> AppResult<Connection> {
    Ok(Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX)?)
}

fn same_dir(a: &Path, b: &Path) -> bool {
    match (fs::canonicalize(a), fs::canonicalize(b)) {
        (Ok(a), Ok(b)) => a == b,
        _ => a == b,
    }
}

/// Paths stored in the database that point into the old data folder: cached images,
/// session logs and separate Wine prefixes. Everything else (game folders, custom
/// prefixes elsewhere) is left alone. Also matches the uncanonicalised dev path
/// (`src-tauri/../dev-data`) that older builds stored.
fn rewrite_paths(db: &Path, from: &Path, to: &Path) -> AppResult<()> {
    let c = Connection::open(db)?;
    let to = to.to_string_lossy();
    let mut roots = vec![from.to_string_lossy().into_owned()];
    if let Some(raw) = baked_dev_dir().filter(|raw| fs::canonicalize(raw).ok().as_deref() == Some(from)) {
        roots.push(raw.to_owned());
    }
    for root in &roots {
        for (table, col) in [("vndb_images", "local_path"), ("sessions", "log_path"), ("installs", "prefix_path")] {
            c.execute(
                &format!(
                    "UPDATE {table} SET {col} = ?2 || substr({col}, length(?1) + 1)
                     WHERE {col} = ?1 OR substr({col}, 1, length(?1) + 1) = ?1 || '/'"
                ),
                params![root, to],
            )?;
        }
    }
    // The decline marker of an earlier offer has no meaning in the imported library.
    c.execute("DELETE FROM settings WHERE key = ?1", [DISMISSED_KEY])?;
    Ok(())
}

/// Bytes under `dir`, not following symlinks (Wine prefixes link to `/` and the home folder).
fn tree_size(dir: &Path) -> u64 {
    let Ok(entries) = fs::read_dir(dir) else { return 0 };
    entries
        .flatten()
        .map(|e| match e.path().symlink_metadata() {
            Ok(m) if m.is_dir() => tree_size(&e.path()),
            Ok(m) if m.is_file() => m.len(),
            _ => 0,
        })
        .sum()
}

/// Copies `from` into `to` recursively. Symlinks are recreated as symlinks (never followed:
/// a Wine prefix's `dosdevices/z:` points at `/`), and files already in `to` are kept.
/// Returns (files copied, bytes copied). A missing `from` copies nothing.
fn copy_tree(from: &Path, to: &Path) -> AppResult<(u64, u64)> {
    let Ok(meta) = from.symlink_metadata() else { return Ok((0, 0)) };
    if !meta.is_dir() {
        return Ok((0, 0));
    }
    fs::create_dir_all(to)?;
    let mut total = (0, 0);
    for e in fs::read_dir(from)? {
        let e = e?;
        let (src, dst) = (e.path(), to.join(e.file_name()));
        let m = src.symlink_metadata()?;
        if dst.symlink_metadata().is_ok() && !m.is_dir() {
            continue;
        }
        if m.file_type().is_symlink() {
            #[cfg(unix)]
            std::os::unix::fs::symlink(fs::read_link(&src)?, &dst)?;
        } else if m.is_dir() {
            let (f, b) = copy_tree(&src, &dst)?;
            total.0 += f;
            total.1 += b;
        } else if m.is_file() {
            total.1 += fs::copy(&src, &dst).map_err(|e| AppError::msg(format!("Couldn't copy {}: {e}", src.display())))?;
            total.0 += 1;
        }
    }
    Ok(total)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A dev-style data folder: a library with one game, a cached image and a session log
    /// stored under the folder's absolute path, a shared prefix with a `z:` → `/` link.
    fn dev_folder(root: &Path) -> PathBuf {
        let dev = root.join("dev-data");
        let db = Db::open(&dev).unwrap();
        let d = fs::canonicalize(&dev).unwrap();
        let ds = d.to_string_lossy();
        db.with(|c| {
            c.execute_batch(&format!(
                "INSERT INTO games (id, title, date_added, local_modified_at) VALUES (1, 'Lanterns', '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z');
                 INSERT INTO installs (id, game_id, name, exe_path, working_dir, runner, prefix_path, date_added)
                   VALUES (1, 1, 'Lanterns', '/games/l/l.exe', '/games/l', 'umu', '{ds}/prefixes/install-1', '2026-01-01T00:00:00Z');
                 INSERT INTO vndb_images (id, url, local_path) VALUES ('cv1', 'https://t.vndb.org/cv/01/1.jpg', '{ds}/images/cv/cv1.jpg');
                 INSERT INTO sessions (id, game_id, install_id, started_at, last_heartbeat, status, log_path)
                   VALUES (1, 1, 1, '2026-01-02T00:00:00Z', '2026-01-02T01:00:00Z', 'ok', '{ds}/logs/session-1.log');
                 INSERT INTO settings (key, value) VALUES ('tile_size', '200'), ('{DISMISSED_KEY}', 'x');"
            ))?;
            Ok(())
        })
        .unwrap();
        db.backup_now().unwrap();
        drop(db);
        fs::create_dir_all(d.join("images/cv")).unwrap();
        fs::write(d.join("images/cv/cv1.jpg"), b"jpeg").unwrap();
        fs::create_dir_all(d.join("logs")).unwrap();
        fs::write(d.join("logs/session-1.log"), b"log").unwrap();
        fs::create_dir_all(d.join("prefixes/default/dosdevices")).unwrap();
        fs::create_dir_all(d.join("prefixes/default/drive_c/saves")).unwrap();
        fs::write(d.join("prefixes/default/drive_c/saves/save1.dat"), b"save").unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink("/", d.join("prefixes/default/dosdevices/z:")).unwrap();
        d
    }

    fn snapshot_of(dir: &Path) -> Vec<(String, Vec<u8>)> {
        let mut out = vec![];
        fn walk(base: &Path, dir: &Path, out: &mut Vec<(String, Vec<u8>)>) {
            let mut entries: Vec<_> = fs::read_dir(dir).unwrap().flatten().collect();
            entries.sort_by_key(|e| e.file_name());
            for e in entries {
                let p = e.path();
                let m = p.symlink_metadata().unwrap();
                let name = p.strip_prefix(base).unwrap().to_string_lossy().into_owned();
                if m.file_type().is_symlink() {
                    out.push((name, fs::read_link(&p).unwrap().to_string_lossy().as_bytes().to_vec()));
                } else if m.is_dir() {
                    walk(base, &p, out);
                } else {
                    out.push((name, fs::read(&p).unwrap()));
                }
            }
        }
        walk(dir, dir, &mut out);
        out
    }

    #[test]
    fn imports_everything_rewrites_paths_and_leaves_the_source_untouched() {
        let tmp = tempfile::tempdir().unwrap();
        let dev = dev_folder(tmp.path());
        let before = snapshot_of(&dev);
        let target = crate::paths::normalize(&tmp.path().join("user-data")).unwrap();
        let db = Db::open(&target).unwrap();

        let src = inspect(&dev).unwrap();
        assert_eq!((src.games, src.installs), (1, 1));
        assert!(src.prefixes_bytes >= 4 && src.images_bytes >= 4 && src.backups_bytes > 0);

        let s = import(&db, &target, &dev, true).unwrap();
        assert_eq!(s.games, 1);
        assert_eq!(s.prefixes, cfg!(unix), "never copied on Windows");
        assert!(s.files >= if cfg!(unix) { 4 } else { 3 });
        let t = target.to_string_lossy();
        db.with(|c| {
            let one = |sql: &str| -> String { c.query_row(sql, [], |r| r.get(0)).unwrap() };
            assert_eq!(one("SELECT title FROM games"), "Lanterns");
            assert_eq!(one("SELECT local_path FROM vndb_images"), format!("{t}/images/cv/cv1.jpg"));
            assert_eq!(one("SELECT log_path FROM sessions"), format!("{t}/logs/session-1.log"));
            assert_eq!(one("SELECT prefix_path FROM installs"), format!("{t}/prefixes/install-1"));
            assert_eq!(one("SELECT value FROM settings WHERE key = 'tile_size'"), "200");
            let dismissed: i64 = c.query_row("SELECT COUNT(*) FROM settings WHERE key = ?1", [DISMISSED_KEY], |r| r.get(0))?;
            assert_eq!(dismissed, 0);
            Ok(())
        })
        .unwrap();
        assert_eq!(fs::read(target.join("images/cv/cv1.jpg")).unwrap(), b"jpeg");
        #[cfg(unix)]
        {
            assert_eq!(fs::read(target.join("prefixes/default/drive_c/saves/save1.dat")).unwrap(), b"save");
            assert_eq!(fs::read_link(target.join("prefixes/default/dosdevices/z:")).unwrap(), PathBuf::from("/"));
        }
        #[cfg(windows)]
        assert!(!target.join("prefixes").exists());
        assert!(fs::read_dir(target.join("backups")).unwrap().count() >= 1);
        assert!(!target.join(".import.sqlite").exists());
        assert!(!fs::read_dir(&target).unwrap().flatten().any(|e| e.file_name().to_string_lossy().starts_with(".choumai-import")));

        // The source folder is byte-for-byte unchanged.
        let after = snapshot_of(&dev);
        let names = |v: &[(String, Vec<u8>)]| v.iter().map(|(n, b)| format!("{n}:{}", b.len())).collect::<Vec<_>>();
        assert_eq!(names(&after), names(&before));
        for ((n, a), (_, b)) in after.iter().zip(&before) {
            assert!(a == b, "{n} changed");
        }
        // A second import is refused: the library isn't empty any more.
        assert!(import(&db, &target, &dev, false).unwrap_err().to_string().contains("isn't empty"));
    }

    #[test]
    fn prefixes_are_optional_and_a_non_empty_library_is_never_replaced() {
        let tmp = tempfile::tempdir().unwrap();
        let dev = dev_folder(tmp.path());
        let target = crate::paths::normalize(&tmp.path().join("user-data")).unwrap();
        let db = Db::open(&target).unwrap();
        import(&db, &target, &dev, false).unwrap();
        assert!(!target.join("prefixes").exists());

        let other = crate::paths::normalize(&tmp.path().join("other")).unwrap();
        let db2 = Db::open(&other).unwrap();
        db2.with(|c| {
            c.execute("INSERT INTO games (title, date_added, local_modified_at) VALUES ('Mine', '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')", [])?;
            Ok(())
        })
        .unwrap();
        assert!(import(&db2, &other, &dev, false).is_err());
        let titles: String = db2.with(|c| Ok(c.query_row("SELECT group_concat(title) FROM games", [], |r| r.get(0))?)).unwrap();
        assert_eq!(titles, "Mine");
        assert!(!other.join("images").exists(), "nothing copied when refused");
        // Its own folder and a folder without a library are refused too.
        assert!(import(&db, &target, &target, false).is_err());
        assert!(inspect(tmp.path()).is_err());
    }

    #[test]
    fn declining_is_remembered_and_debug_builds_never_offer() {
        let tmp = tempfile::tempdir().unwrap();
        let target = crate::paths::normalize(&tmp.path().join("user-data")).unwrap();
        let db = Db::open(&target).unwrap();
        // Tests are debug builds: no offer unless forced.
        if std::env::var("CHOUMAI_OFFER_DEV_IMPORT").is_err() {
            assert_eq!(offer(&db, &target).unwrap(), None);
        }
        dismiss(&db).unwrap();
        assert!(db.with(|c| Ok(settings::all(c)?.contains_key(DISMISSED_KEY))).unwrap());
    }
}
