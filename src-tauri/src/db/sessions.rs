//! Play sessions. A launch inserts a `running` row; the tracker updates its
//! heartbeat and closes it as `ok`, `failed` or (after a crash) `recovered`.
//!
//! Schema v8 (0.3.0): a session belongs to a game, its install is optional. Manual
//! sessions (played elsewhere) are `ok` rows with `manual = 1`, and any session the
//! user edits gets `edited_at`. Running sessions can't be edited or deleted.

use chrono::{DateTime, Utc};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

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
        "INSERT INTO sessions (game_id, install_id, started_at, last_heartbeat, duration_s, status, marker, log_path)
         SELECT game_id, id, ?2, ?2, 0, 'running', ?3, ?4 FROM installs WHERE id = ?1",
        params![install_id, now, marker, log_path],
    )?;
    if c.changes() == 0 {
        return Err(AppError::msg("That install doesn't exist."));
    }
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
        "SELECT s.id, s.install_id, s.game_id, s.marker, s.started_at, s.last_heartbeat
         FROM sessions s WHERE s.status = 'running' AND s.install_id IS NOT NULL ORDER BY s.id",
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
        "SELECT id FROM sessions WHERE game_id = ?1 AND status = 'running'",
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

/// A session as the Sessions dialog lists it.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SessionInfo {
    pub id: i64,
    pub install_id: Option<i64>,
    pub install_name: Option<String>,
    pub started_at: String,
    pub ended_at: Option<String>,
    pub duration_s: i64,
    /// `running`, `ok`, `recovered` or `failed`.
    pub status: String,
    pub manual: bool,
    pub edited_at: Option<String>,
    pub error: Option<String>,
}

/// What the user enters for a manual session or an edit.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionInput {
    /// RFC 3339 (the UI sends UTC).
    pub started_at: String,
    pub duration_s: i64,
    /// None: no install ("played elsewhere"). Must be one of the game's installs (archived ones too).
    pub install_id: Option<i64>,
}

pub const MIN_MANUAL_S: i64 = 60;
pub const MAX_MANUAL_S: i64 = 24 * 3600;

/// Every session of a game, newest first.
pub fn list_for_game(c: &Connection, game_id: i64) -> AppResult<Vec<SessionInfo>> {
    let mut stmt = c.prepare(
        "SELECT s.id, s.install_id, i.name, s.started_at, s.ended_at, s.duration_s, s.status, s.manual, s.edited_at, s.error
           FROM sessions s LEFT JOIN installs i ON i.id = s.install_id
          WHERE s.game_id = ?1 ORDER BY s.started_at DESC, s.id DESC",
    )?;
    let rows = stmt.query_map([game_id], |r| {
        Ok(SessionInfo {
            id: r.get(0)?,
            install_id: r.get(1)?,
            install_name: r.get(2)?,
            started_at: r.get(3)?,
            ended_at: r.get(4)?,
            duration_s: r.get(5)?,
            status: r.get(6)?,
            manual: r.get(7)?,
            edited_at: r.get(8)?,
            error: r.get(9)?,
        })
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

fn fmt(t: DateTime<Utc>) -> String {
    t.to_rfc3339_opts(chrono::SecondsFormat::Secs, true)
}

/// Checks an entered session and returns its normalised (start, end).
fn validate(c: &Connection, game_id: i64, input: &SessionInput, now: DateTime<Utc>) -> AppResult<(String, String)> {
    let start = DateTime::parse_from_rfc3339(&input.started_at)
        .map_err(|_| AppError::msg("That start time isn't valid."))?
        .with_timezone(&Utc);
    if !(MIN_MANUAL_S..=MAX_MANUAL_S).contains(&input.duration_s) {
        return Err(AppError::msg("A session lasts between 1 minute and 24 hours."));
    }
    let end = start + chrono::Duration::seconds(input.duration_s);
    // A minute of slack for clocks and rounding in the form.
    if end > now + chrono::Duration::seconds(60) {
        return Err(AppError::msg("That session would end in the future."));
    }
    if let Some(install) = input.install_id {
        let owner: Option<i64> =
            c.query_row("SELECT game_id FROM installs WHERE id = ?1", [install], |r| r.get(0)).optional()?;
        if owner != Some(game_id) {
            return Err(AppError::msg("That install doesn't belong to this game."));
        }
    }
    Ok((fmt(start), fmt(end)))
}

/// Adds a manual session (played elsewhere or before Choumai). It counts as playtime.
pub fn add_manual(c: &Connection, game_id: i64, input: &SessionInput, now: DateTime<Utc>) -> AppResult<i64> {
    let exists: bool = c.query_row("SELECT EXISTS(SELECT 1 FROM games WHERE id = ?1)", [game_id], |r| r.get(0))?;
    if !exists {
        return Err(AppError::msg(format!("Game {game_id} not found")));
    }
    let (start, end) = validate(c, game_id, input, now)?;
    c.execute(
        "INSERT INTO sessions (game_id, install_id, started_at, last_heartbeat, ended_at, duration_s, status, manual)
         VALUES (?1, ?2, ?3, ?4, ?4, ?5, 'ok', 1)",
        params![game_id, input.install_id, start, end, input.duration_s],
    )?;
    Ok(c.last_insert_rowid())
}

fn game_and_status(c: &Connection, id: i64) -> AppResult<(i64, String)> {
    let row: Option<(i64, String)> =
        c.query_row("SELECT game_id, status FROM sessions WHERE id = ?1", [id], |r| Ok((r.get(0)?, r.get(1)?))).optional()?;
    let (game, status) = row.ok_or_else(|| AppError::msg("That session doesn't exist any more."))?;
    if status == "running" {
        return Err(AppError::msg("That session is still running. Stop the game first."));
    }
    Ok((game, status))
}

/// Changes a session's start, duration and install, and stamps `edited_at`. A failed
/// session given a duration becomes `ok` (it then counts as playtime). Returns the game ID.
pub fn update(c: &Connection, id: i64, input: &SessionInput, now: DateTime<Utc>) -> AppResult<i64> {
    let (game, _) = game_and_status(c, id)?;
    let (start, end) = validate(c, game, input, now)?;
    c.execute(
        "UPDATE sessions SET started_at = ?2, last_heartbeat = ?3, ended_at = ?3, duration_s = ?4, install_id = ?5,
                status = CASE WHEN status = 'failed' THEN 'ok' ELSE status END,
                error = CASE WHEN status = 'failed' THEN NULL ELSE error END,
                edited_at = ?6
          WHERE id = ?1",
        params![id, start, end, input.duration_s, input.install_id, fmt(now)],
    )?;
    Ok(game)
}

/// Deletes a session (not a running one). Returns the game ID.
pub fn delete(c: &Connection, id: i64) -> AppResult<i64> {
    let (game, _) = game_and_status(c, id)?;
    c.execute("DELETE FROM sessions WHERE id = ?1", [id])?;
    Ok(game)
}

/// Seconds of counted playtime per game that no install holds (manual sessions without
/// an install), for the per-install breakdown's "No install" row.
pub fn unassigned_playtime(c: &Connection, game_id: i64) -> AppResult<(i64, i64)> {
    Ok(c.query_row(
        "SELECT COALESCE(SUM(duration_s), 0), COUNT(*) FROM sessions
          WHERE game_id = ?1 AND install_id IS NULL AND status IN ('ok', 'recovered')",
        [game_id],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::{games, installs, Db};

    fn t(s: &str) -> DateTime<Utc> {
        DateTime::parse_from_rfc3339(s).unwrap().with_timezone(&Utc)
    }

    fn input(start: &str, secs: i64, install: Option<i64>) -> SessionInput {
        SessionInput { started_at: start.into(), duration_s: secs, install_id: install }
    }

    /// A game with one install and one tracked `ok` session, plus a game without installs.
    fn setup(c: &Connection) -> (i64, i64, i64, i64) {
        let g = games::create(c, "Lanterns", None).unwrap();
        let i = installs::add(c, g, &installs::NewInstall { exe_path: "/g/l.exe".into(), name: None }).unwrap();
        let s = start(c, i, "m1", None, "2026-03-01T10:00:00Z").unwrap();
        finish(c, s, "2026-03-01T11:00:00Z", 3600, "ok", Some(0), None).unwrap();
        let bare = games::create(c, "Kite", None).unwrap();
        (g, i, s, bare)
    }

    const NOW: &str = "2026-06-01T12:00:00Z";

    #[test]
    fn manual_sessions_count_for_games_without_installs() {
        let db = Db::open_in_memory();
        db.with(|c| {
            let (_, _, _, bare) = setup(c);
            let id = add_manual(c, bare, &input("2026-05-01T12:00:00+02:00", 5400, None), t(NOW))?;
            let list = list_for_game(c, bare)?;
            assert_eq!(list.len(), 1);
            assert_eq!(list[0].id, id);
            assert!(list[0].manual && list[0].edited_at.is_none());
            assert_eq!((list[0].started_at.as_str(), list[0].ended_at.as_deref()), ("2026-05-01T10:00:00Z", Some("2026-05-01T11:30:00Z")));
            let sum = games::summary(c, bare)?;
            assert_eq!((sum.playtime_s, sum.play_count, sum.last_played.as_deref()), (5400, 1, Some("2026-05-01T10:00:00Z")));
            assert_eq!(unassigned_playtime(c, bare)?, (5400, 1));
            // Shows up in Continue playing (with nothing to resume).
            let recent = games::recent(c, 8, false)?;
            assert!(recent.iter().any(|r| r.summary.id == bare && r.resume_install_id.is_none()));
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn manual_input_is_validated() {
        let db = Db::open_in_memory();
        db.with(|c| {
            let (g, i, _, bare) = setup(c);
            let now = t(NOW);
            for (inp, game) in [
                (input("2026-05-01", 3600, None), g),                       // not a timestamp
                (input("2026-05-01T10:00:00Z", 59, None), g),               // too short
                (input("2026-05-01T10:00:00Z", 24 * 3600 + 1, None), g),    // too long
                (input("2026-06-01T11:30:00Z", 3600, None), g),             // ends in the future
                (input("2026-05-01T10:00:00Z", 3600, Some(i)), bare),       // someone else's install
                (input("2026-05-01T10:00:00Z", 3600, Some(9999)), g),       // no such install
            ] {
                assert!(add_manual(c, game, &inp, now).is_err(), "{inp:?}");
            }
            assert!(add_manual(c, 9999, &input("2026-05-01T10:00:00Z", 3600, None), now).is_err());
            // Its own install is fine, also when archived.
            installs::archive(c, i)?;
            add_manual(c, g, &input("2026-05-01T10:00:00Z", 3600, Some(i)), now)?;
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn edits_are_stamped_and_failed_sessions_become_ok() {
        let db = Db::open_in_memory();
        db.with(|c| {
            let (g, i, s, _) = setup(c);
            update(c, s, &input("2026-03-01T10:00:00Z", 1800, None), t(NOW))?;
            let row = &list_for_game(c, g)?[0];
            assert_eq!((row.duration_s, row.install_id, row.manual), (1800, None, false));
            assert_eq!(row.edited_at.as_deref(), Some(NOW));
            assert_eq!(games::summary(c, g)?.playtime_s, 1800);

            let f = start(c, i, "m2", None, "2026-03-02T10:00:00Z")?;
            finish(c, f, "2026-03-02T10:00:03Z", 3, "failed", Some(1), Some("crashed"))?;
            assert_eq!(games::summary(c, g)?.play_count, 1);
            update(c, f, &input("2026-03-02T10:00:00Z", 600, Some(i)), t(NOW))?;
            let row = list_for_game(c, g)?.into_iter().find(|r| r.id == f).unwrap();
            assert_eq!((row.status.as_str(), row.error), ("ok", None));
            assert_eq!(games::summary(c, g)?.playtime_s, 2400);
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn running_sessions_are_left_alone_and_deletes_work() {
        let db = Db::open_in_memory();
        db.with(|c| {
            let (g, i, s, _) = setup(c);
            let r = start(c, i, "m3", None, "2026-06-01T11:00:00Z")?;
            assert!(update(c, r, &input("2026-05-01T10:00:00Z", 600, None), t(NOW)).is_err());
            assert!(delete(c, r).is_err());
            assert_eq!(delete(c, s)?, g);
            assert!(delete(c, s).is_err());
            assert_eq!(games::summary(c, g)?.playtime_s, 0);
            assert_eq!(list_for_game(c, g)?.len(), 1);
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn sessions_go_with_their_game_and_outlive_their_install() {
        let db = Db::open_in_memory();
        db.with(|c| {
            let (g, i, _, bare) = setup(c);
            add_manual(c, bare, &input("2026-05-01T10:00:00Z", 600, None), t(NOW))?;
            c.execute("DELETE FROM installs WHERE id = ?1", [i])?;
            let left = list_for_game(c, g)?;
            assert_eq!((left.len(), left[0].install_id), (1, None));
            games::delete(c, g)?;
            games::delete(c, bare)?;
            let n: i64 = c.query_row("SELECT COUNT(*) FROM sessions", [], |r| r.get(0))?;
            assert_eq!(n, 0);
            Ok(())
        })
        .unwrap();
    }
}
