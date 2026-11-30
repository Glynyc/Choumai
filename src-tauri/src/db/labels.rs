use rusqlite::{params, Connection, OptionalExtension};

use crate::error::AppResult;
use crate::util::now;

/// All labels currently in use, alphabetically.
pub fn list(conn: &Connection) -> AppResult<Vec<String>> {
    let mut stmt = conn.prepare("SELECT name FROM labels ORDER BY name COLLATE NOCASE")?;
    let rows = stmt.query_map([], |r| r.get(0))?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// Replaces a game's labels. New names are created; local labels nobody uses any more are removed.
pub fn set_for_game(conn: &mut Connection, game_id: i64, names: &[String]) -> AppResult<()> {
    let tx = conn.transaction()?;
    set_for_game_in(&tx, game_id, names)?;
    tx.commit()?;
    Ok(())
}

/// Same as [`set_for_game`], for callers already inside a transaction.
pub fn set_for_game_in(conn: &Connection, game_id: i64, names: &[String]) -> AppResult<()> {
    // VNDB's "Voted" label is read-only: it follows My score, so it's kept as it was.
    conn.execute(
        "DELETE FROM game_labels WHERE game_id = ?1
           AND label_id NOT IN (SELECT id FROM labels WHERE vndb_label_id = ?2)",
        params![game_id, VOTED_VNDB_ID],
    )?;
    let voted: Option<String> =
        conn.query_row("SELECT name FROM labels WHERE vndb_label_id = ?1", [VOTED_VNDB_ID], |r| r.get(0)).optional()?;
    for name in names.iter().map(|n| n.trim()).filter(|n| !n.is_empty()) {
        if voted.as_deref().is_some_and(|v| v.eq_ignore_ascii_case(name)) {
            continue;
        }
        conn.execute("INSERT OR IGNORE INTO labels (name) VALUES (?1)", [name])?;
        conn.execute(
            "INSERT OR IGNORE INTO game_labels (game_id, label_id) SELECT ?1, id FROM labels WHERE name = ?2",
            params![game_id, name],
        )?;
    }
    conn.execute("UPDATE games SET local_modified_at = ?2 WHERE id = ?1", params![game_id, now()])?;
    prune_unused(conn)
}

/// VNDB's automatic "Voted" label.
pub const VOTED_VNDB_ID: i64 = 7;

/// Puts the game in VNDB's "Voted" label exactly when it has a score (if that label is known locally).
pub fn sync_voted(conn: &Connection, game_id: i64, has_vote: bool) -> AppResult<()> {
    if has_vote {
        conn.execute(
            "INSERT OR IGNORE INTO game_labels (game_id, label_id) SELECT ?1, id FROM labels WHERE vndb_label_id = ?2",
            params![game_id, VOTED_VNDB_ID],
        )?;
    } else {
        conn.execute(
            "DELETE FROM game_labels WHERE game_id = ?1 AND label_id IN (SELECT id FROM labels WHERE vndb_label_id = ?2)",
            params![game_id, VOTED_VNDB_ID],
        )?;
    }
    Ok(())
}

/// Removes local labels with no games. VNDB-mapped labels are kept for sync.
pub fn prune_unused(conn: &Connection) -> AppResult<()> {
    conn.execute(
        "DELETE FROM labels WHERE vndb_label_id IS NULL AND id NOT IN (SELECT label_id FROM game_labels)",
        [],
    )?;
    Ok(())
}
