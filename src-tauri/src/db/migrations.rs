use rusqlite::Connection;
use rusqlite_migration::{Migrations, M};

use crate::error::AppResult;

/// Append-only. Never edit a migration that has shipped; add a new one.
const STEPS: &[M] = &[
    M::up(include_str!("sql/001_initial.sql")),
    M::up(include_str!("sql/002_ownership_patches.sql")),
    M::up(include_str!("sql/003_image_errors.sql")),
    M::up(include_str!("sql/004_session_details.sql")),
    M::up(include_str!("sql/005_install_platform.sql")),
    M::up(include_str!("sql/006_routes.sql")),
    M::up(include_str!("sql/007_friends.sql")),
    M::up(include_str!("sql/008_session_game.sql")),
    M::up(include_str!("sql/009_steam_app.sql")),
];

pub const MIGRATIONS: Migrations = Migrations::from_slice(STEPS);

/// Schema version this build understands (rusqlite_migration stores it in `user_version`).
pub const LATEST: u32 = STEPS.len() as u32;

pub fn user_version(conn: &Connection) -> AppResult<u32> {
    Ok(conn.query_row("PRAGMA user_version", [], |r| r.get(0))?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn migrations_are_valid() {
        MIGRATIONS.validate().unwrap();
    }

    #[test]
    fn migrates_empty_db_to_latest() {
        let mut c = Connection::open_in_memory().unwrap();
        MIGRATIONS.to_latest(&mut c).unwrap();
        assert_eq!(user_version(&c).unwrap(), LATEST);
        let n: i64 = c
            .query_row("SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name='installs'", [], |r| r.get(0))
            .unwrap();
        assert_eq!(n, 1);
    }

    #[test]
    fn v1_to_v2_keeps_ownership_and_allows_null_status() {
        let mut c = Connection::open_in_memory().unwrap();
        MIGRATIONS.to_version(&mut c, 1).unwrap();
        c.execute_batch(
            "INSERT INTO release_ownership (release_id, status, local_modified_at, vndb_synced_at)
               VALUES ('r1', 2, '2026-01-01T00:00:00Z', '2026-01-02T00:00:00Z');",
        )
        .unwrap();
        MIGRATIONS.to_latest(&mut c).unwrap();
        let row: (Option<i64>, String, Option<String>, String) = c
            .query_row(
                "SELECT status, local_modified_at, vndb_synced_at, notes FROM release_ownership WHERE release_id = 'r1'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .unwrap();
        assert_eq!(row, (Some(2), "2026-01-01T00:00:00Z".into(), Some("2026-01-02T00:00:00Z".into()), String::new()));
        // Owned-without-list-status and DRM are now representable; bad values are not.
        c.execute("INSERT INTO release_ownership (release_id, status, drm, local_modified_at) VALUES ('r2', NULL, 0, 'x')", [])
            .unwrap();
        assert!(c.execute("INSERT INTO release_ownership (release_id, status, local_modified_at) VALUES ('r3', 5, 'x')", []).is_err());
        assert!(c.execute("INSERT INTO release_ownership (release_id, drm, local_modified_at) VALUES ('r4', 2, 'x')", []).is_err());
    }

    #[test]
    fn v5_backfills_install_platforms() {
        let mut c = Connection::open_in_memory().unwrap();
        MIGRATIONS.to_version(&mut c, 4).unwrap();
        c.execute_batch(
            "INSERT INTO games (id, title, date_added, local_modified_at) VALUES (1, 'G', 'x', 'x');
             INSERT INTO installs (game_id, name, exe_path, working_dir, runner, date_added) VALUES
               (1, 'a', '/g/Game.EXE', '/g', 'umu', 'x'),
               (1, 'b', '/g/Game.sh', '/g', 'native', 'x'),
               (1, 'c', '/g/game', '/g', 'native', 'x'),
               (1, 'd', '/g/setup', '/g', 'wine', 'x');",
        )
        .unwrap();
        MIGRATIONS.to_latest(&mut c).unwrap();
        let p: Vec<String> =
            c.prepare("SELECT platform FROM installs ORDER BY name").unwrap().query_map([], |r| r.get(0)).unwrap().map(Result::unwrap).collect();
        assert_eq!(p, ["win", "lin", "lin", "win"]);
        assert!(c.execute("UPDATE installs SET platform = 'ps4'", []).is_err());
    }

    /// Per game: (sessions, ok+recovered sessions, ok+recovered seconds, last ok/recovered start).
    type GameTotals = std::collections::BTreeMap<i64, (i64, i64, i64, Option<String>)>;

    fn totals(c: &Connection, game_of_session: &str) -> GameTotals {
        let sql = format!(
            "SELECT {game_of_session} AS g, COUNT(*),
                    SUM(s.status IN ('ok','recovered')),
                    COALESCE(SUM(CASE WHEN s.status IN ('ok','recovered') THEN s.duration_s END), 0),
                    MAX(CASE WHEN s.status IN ('ok','recovered') THEN s.started_at END)
               FROM sessions s LEFT JOIN installs i ON i.id = s.install_id GROUP BY g"
        );
        let mut st = c.prepare(&sql).unwrap();
        let rows = st.query_map([], |r| Ok((r.get::<_, Option<i64>>(0)?.unwrap_or(-1), (r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))));
        rows.unwrap().map(Result::unwrap).collect()
    }

    fn table_counts(c: &Connection) -> Vec<(String, i64)> {
        let names: Vec<String> = c
            .prepare("SELECT name FROM sqlite_master WHERE type = 'table' AND name NOT LIKE 'sqlite_%' ORDER BY name")
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .map(Result::unwrap)
            .collect();
        names.into_iter().map(|n| {
            let k = c.query_row(&format!("SELECT COUNT(*) FROM \"{n}\""), [], |r| r.get(0)).unwrap();
            (n, k)
        }).collect()
    }

    fn status_counts(c: &Connection) -> Vec<(String, i64)> {
        c.prepare("SELECT status, COUNT(*) FROM sessions GROUP BY status ORDER BY status")
            .unwrap()
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap()
            .map(Result::unwrap)
            .collect()
    }

    /// Dry run of the v8 migration on a private copy of a real library (0.3.0). Run with
    /// `CHOUMAI_V8_DRYRUN=<folder holding a copied library.sqlite (+ -wal)> cargo test v8_dry_run -- --ignored --nocapture`.
    /// The folder must be a throwaway copy: the migrated data folder is created inside it.
    /// Prints only counts and totals (no titles).
    #[test]
    #[ignore]
    fn v8_dry_run() {
        use crate::db::{backup, Db, DB_FILE};
        let Ok(dir) = std::env::var("CHOUMAI_V8_DRYRUN") else { panic!("set CHOUMAI_V8_DRYRUN") };
        let dir = std::path::PathBuf::from(dir);
        let data = dir.join("data");
        std::fs::create_dir_all(&data).unwrap();
        // A clean single-file snapshot (applies the copied WAL), like a real library on disk.
        Connection::open(dir.join(DB_FILE)).unwrap().execute("VACUUM INTO ?1", [data.join(DB_FILE).to_str().unwrap()]).unwrap();

        let (v_before, before, tables_before, status_before, orphans) = {
            let c = Connection::open(data.join(DB_FILE)).unwrap();
            let orphans: i64 = c
                .query_row("SELECT COUNT(*) FROM sessions s LEFT JOIN installs i ON i.id = s.install_id WHERE i.id IS NULL", [], |r| r.get(0))
                .unwrap();
            (user_version(&c).unwrap(), totals(&c, "i.game_id"), table_counts(&c), status_counts(&c), orphans)
        };
        println!("before: schema v{v_before}, {orphans} session(s) without an install, sessions by status {status_before:?}");
        assert_eq!(v_before, 7, "expected a v7 library");

        let db = Db::open(&data).unwrap();
        let pre: Vec<_> = backup::list(&db.backups_dir).unwrap().into_iter().filter(|b| b.reason == "premigrate-v7").collect();
        assert_eq!(pre.len(), 1, "premigrate-v7 backup");
        assert_eq!(backup::verify(&db.backups_dir.join(&pre[0].file_name)).unwrap(), 7);

        db.with(|c| {
            assert_eq!(user_version(c).unwrap(), LATEST);
            let ok: String = c.query_row("PRAGMA integrity_check", [], |r| r.get(0)).unwrap();
            assert_eq!(ok, "ok");
            let fk: i64 = c.query_row("SELECT COUNT(*) FROM pragma_foreign_key_check", [], |r| r.get(0)).unwrap();
            assert_eq!(fk, 0, "foreign key problems");
            let mismatched: i64 = c
                .query_row(
                    "SELECT COUNT(*) FROM sessions s JOIN installs i ON i.id = s.install_id WHERE i.game_id <> s.game_id",
                    [],
                    |r| r.get(0),
                )
                .unwrap();
            assert_eq!(mismatched, 0, "game_id differs from the install's game");
            let manual: i64 = c.query_row("SELECT COUNT(*) FROM sessions WHERE manual <> 0 OR edited_at IS NOT NULL", [], |r| r.get(0)).unwrap();
            assert_eq!(manual, 0);

            let after = totals(c, "s.game_id");
            assert_eq!(after, before, "per-game totals changed");
            assert_eq!(status_counts(c), status_before);
            assert_eq!(table_counts(c), tables_before, "row counts changed");

            let secs: i64 = after.values().map(|t| t.2).sum();
            let counted: i64 = after.values().map(|t| t.1).sum();
            let all: i64 = after.values().map(|t| t.0).sum();
            let tables = tables_before.iter().map(|(_, n)| n).sum::<i64>();
            println!(
                "after: schema v8, integrity ok, 0 foreign key problems; {} tables / {tables} rows unchanged; \
                 {all} sessions ({counted} counted) in {} games, {:.2} h total, identical per game; backup {}",
                tables_before.len(),
                after.len(),
                secs as f64 / 3600.0,
                pre[0].file_name
            );
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn v8_moves_sessions_to_their_game_and_never_drops_one() {
        let v7 = || {
            let mut c = Connection::open_in_memory().unwrap();
            c.pragma_update(None, "foreign_keys", true).unwrap();
            MIGRATIONS.to_version(&mut c, 7).unwrap();
            c.execute_batch(
                "INSERT INTO games (id, title, date_added, local_modified_at) VALUES (1, 'A', 'x', 'x'), (2, 'B', 'x', 'x');
                 INSERT INTO installs (id, game_id, name, exe_path, working_dir, runner, date_added) VALUES
                   (10, 1, 'a', '/a.exe', '/', 'umu', 'x'), (20, 2, 'b', '/b.sh', '/', 'native', 'x');
                 INSERT INTO sessions (id, install_id, started_at, last_heartbeat, duration_s, status, marker, exit_code, error, log_path) VALUES
                   (1, 10, '2026-01-01T10:00:00Z', '2026-01-01T11:00:00Z', 3600, 'ok', 'm1', 0, NULL, '/l/1.log'),
                   (2, 20, '2026-01-02T10:00:00Z', '2026-01-02T10:00:04Z', 4, 'failed', 'm2', 1, 'boom', NULL),
                   (3, 20, '2026-01-03T10:00:00Z', '2026-01-03T10:30:00Z', 1800, 'running', 'm3', NULL, NULL, NULL);",
            )
            .unwrap();
            c
        };
        let mut c = v7();
        let before = totals(&c, "i.game_id");
        MIGRATIONS.to_latest(&mut c).unwrap();
        assert_eq!(totals(&c, "s.game_id"), before);
        #[allow(clippy::type_complexity)]
        let rows: Vec<(i64, i64, Option<i64>, String, Option<String>, bool, Option<String>)> = c
            .prepare("SELECT id, game_id, install_id, status, error, manual, edited_at FROM sessions ORDER BY id")
            .unwrap()
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?)))
            .unwrap()
            .map(Result::unwrap)
            .collect();
        assert_eq!(
            rows,
            vec![
                (1, 1, Some(10), "ok".into(), None, false, None),
                (2, 2, Some(20), "failed".into(), Some("boom".into()), false, None),
                (3, 2, Some(20), "running".into(), None, false, None),
            ]
        );
        // The partial index for running sessions is back.
        let idx: i64 = c.query_row("SELECT COUNT(*) FROM sqlite_master WHERE name = 'sessions_running'", [], |r| r.get(0)).unwrap();
        assert_eq!(idx, 1);

        // A session whose install is gone fails the migration (one transaction) instead of vanishing.
        let mut c = v7();
        c.pragma_update(None, "foreign_keys", false).unwrap();
        c.execute("DELETE FROM installs WHERE id = 20", []).unwrap();
        assert!(MIGRATIONS.to_latest(&mut c).is_err());
        assert_eq!(user_version(&c).unwrap(), 7);
        let n: i64 = c.query_row("SELECT COUNT(*) FROM sessions", [], |r| r.get(0)).unwrap();
        assert_eq!(n, 3);
    }

    #[test]
    fn v6_adds_routes_that_go_with_their_game() {
        let mut c = Connection::open_in_memory().unwrap();
        c.pragma_update(None, "foreign_keys", true).unwrap();
        MIGRATIONS.to_version(&mut c, 5).unwrap();
        c.execute("INSERT INTO games (id, title, date_added, local_modified_at) VALUES (1, 'G', 'x', 'x')", []).unwrap();
        MIGRATIONS.to_latest(&mut c).unwrap();
        let title: String = c.query_row("SELECT title FROM games WHERE id = 1", [], |r| r.get(0)).unwrap();
        assert_eq!(title, "G");
        c.execute("INSERT INTO routes (game_id, name, position, created_at) VALUES (1, 'A', 0, 'x')", []).unwrap();
        assert!(c.execute("INSERT INTO routes (game_id, name, position, done, created_at) VALUES (1, 'B', 1, 2, 'x')", []).is_err());
        c.execute("DELETE FROM games WHERE id = 1", []).unwrap();
        let n: i64 = c.query_row("SELECT COUNT(*) FROM routes", [], |r| r.get(0)).unwrap();
        assert_eq!(n, 0);
    }
    /// v9 (0.5.0) only adds `installs.steam_app_id`: every install is kept as it is, with no
    /// app ID.
    #[test]
    fn v9_adds_the_steam_app_id_and_keeps_installs() {
        let mut c = Connection::open_in_memory().unwrap();
        c.pragma_update(None, "foreign_keys", true).unwrap();
        MIGRATIONS.to_version(&mut c, 8).unwrap();
        c.execute_batch(
            "INSERT INTO games (id, title, date_added, local_modified_at) VALUES (1, 'A', 'x', 'x');
             INSERT INTO installs (id, game_id, name, exe_path, working_dir, runner, date_added, platform) VALUES
               (10, 1, 'a', '/a.exe', '/', 'umu', 'x', 'win'), (20, 1, 'b', '/b.sh', '/', 'native', 'x', 'lin');
             INSERT INTO sessions (id, game_id, install_id, started_at, last_heartbeat, duration_s, status) VALUES
               (1, 1, 10, '2026-01-01T10:00:00Z', '2026-01-01T11:00:00Z', 3600, 'ok');",
        )
        .unwrap();
        let rows = |c: &Connection, cols: &str| -> Vec<String> {
            c.prepare(&format!("SELECT {cols} FROM installs ORDER BY id")).unwrap().query_map([], |r| r.get(0)).unwrap().collect::<Result<_, _>>().unwrap()
        };
        let before = rows(&c, "id || '|' || name || '|' || exe_path || '|' || runner || '|' || platform");
        MIGRATIONS.to_latest(&mut c).unwrap();
        assert_eq!(user_version(&c).unwrap(), 9);
        assert_eq!(rows(&c, "id || '|' || name || '|' || exe_path || '|' || runner || '|' || platform"), before);
        assert_eq!(rows(&c, "COALESCE(steam_app_id, 'none')"), ["none", "none"]);
        let played: i64 = c.query_row("SELECT SUM(duration_s) FROM sessions WHERE install_id = 10", [], |r| r.get(0)).unwrap();
        assert_eq!(played, 3600);
        c.execute("UPDATE installs SET steam_app_id = 812560 WHERE id = 10", []).unwrap();
        assert!(c.execute("UPDATE installs SET steam_app_id = -1 WHERE id = 20", []).is_err());
    }
}
