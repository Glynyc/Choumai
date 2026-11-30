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
}
