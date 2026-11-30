//! Play sessions. A launch inserts a `running` row; the tracker updates its
//! heartbeat and closes it as `ok`, `failed` or (after a crash) `recovered`.

use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;

use crate::error::{AppError, AppResult};

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RunningSession {
    pub id: i64,
    pub install_id: i64,
    pub game_id: i64,
    pub marker: Option<String>,
    pub started_at: String,
    pub last_heartbeat: String,
}

pub fn start(c: &Connection, install_id: i64, marker: &str, log_path: Option<&str>, now: &str) -> AppResult<i64> {
    c.execute(
        "INSERT INTO sessions (install_id, started_at, last_heartbeat, duration_s, status, marker, log_path)
         VALUES (?1, ?2, ?2, 0, 'running', ?3, ?4)",
        params![install_id, now, marker, log_path],
    )?;
    Ok(c.last_insert_rowid())
}

/// Moves a running session's start to when the game actually appeared.
pub fn restart(c: &Connection, id: i64, now: &str) -> AppResult<()> {
    c.execute(
        "UPDATE sessions SET started_at = ?2, last_heartbeat = ?2, duration_s = 0 WHERE id = ?1 AND status = 'running'",
        params![id, now],
    )?;
    Ok(())
}

pub fn heartbeat(c: &Connection, id: i64, now: &str, duration_s: i64) -> AppResult<()> {
    c.execute(
        "UPDATE sessions SET last_heartbeat = ?2, duration_s = ?3 WHERE id = ?1 AND status = 'running'",
        params![id, now, duration_s],
    )?;
    Ok(())
}

pub fn finish(
    c: &Connection,
    id: i64,
    ended_at: &str,
    duration_s: i64,
    status: &str,
    exit_code: Option<i32>,
    error: Option<&str>,
) -> AppResult<()> {
    if !matches!(status, "ok" | "failed" | "recovered") {
        return Err(AppError::msg(format!("bad session status {status}")));
    }
    c.execute(
        "UPDATE sessions SET ended_at = ?2, last_heartbeat = ?2, duration_s = ?3, status = ?4, exit_code = ?5, error = ?6
         WHERE id = ?1",
        params![id, ended_at, duration_s.max(0), status, exit_code, error],
    )?;
    Ok(())
}

pub fn running(c: &Connection) -> AppResult<Vec<RunningSession>> {
    let mut stmt = c.prepare(
        "SELECT s.id, s.install_id, i.game_id, s.marker, s.started_at, s.last_heartbeat
         FROM sessions s JOIN installs i ON i.id = s.install_id WHERE s.status = 'running' ORDER BY s.id",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok(RunningSession {
            id: r.get(0)?,
            install_id: r.get(1)?,
            game_id: r.get(2)?,
            marker: r.get(3)?,
            started_at: r.get(4)?,
            last_heartbeat: r.get(5)?,
        })
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// The running session of any install of this game, if one exists.
pub fn running_for_game(c: &Connection, game_id: i64) -> AppResult<Option<i64>> {
    Ok(c.query_row(
        "SELECT s.id FROM sessions s JOIN installs i ON i.id = s.install_id WHERE i.game_id = ?1 AND s.status = 'running'",
        [game_id],
        |r| r.get(0),
    )
    .optional()?)
}

/// Seconds between two RFC 3339 timestamps (0 if unparsable or negative).
pub fn seconds_between(start: &str, end: &str) -> i64 {
    match (chrono::DateTime::parse_from_rfc3339(start), chrono::DateTime::parse_from_rfc3339(end)) {
        (Ok(a), Ok(b)) => (b - a).num_seconds().max(0),
        _ => 0,
    }
}
