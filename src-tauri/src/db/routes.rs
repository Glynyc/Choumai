//! Route checklists (Phase 7): per game, a local list of routes to tick off.
//! VNDB has no route list, so routes are suggested from the VN's main heroines.

use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

use crate::error::{AppError, AppResult};
use crate::util::now;

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Route {
    pub id: i64,
    pub game_id: i64,
    pub name: String,
    pub position: i64,
    pub done: bool,
    pub done_at: Option<String>,
    /// The VNDB character this route was suggested from, if any.
    pub character_id: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NewRoute {
    pub name: String,
    #[serde(default)]
    pub character_id: Option<String>,
}

/// A main character who could be a route.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RouteSuggestion {
    pub character_id: String,
    pub name: String,
    pub original: Option<String>,
}

pub fn list(conn: &Connection, game_id: i64) -> AppResult<Vec<Route>> {
    let mut stmt = conn.prepare(
        "SELECT id, game_id, name, position, done, done_at, character_id FROM routes WHERE game_id = ?1 ORDER BY position, id",
    )?;
    let rows = stmt.query_map([game_id], |r| {
        Ok(Route {
            id: r.get(0)?,
            game_id: r.get(1)?,
            name: r.get(2)?,
            position: r.get(3)?,
            done: r.get(4)?,
            done_at: r.get(5)?,
            character_id: r.get(6)?,
        })
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

fn clean_name(name: &str) -> AppResult<&str> {
    let n = name.trim();
    if n.is_empty() {
        return Err(AppError::msg("A route needs a name"));
    }
    if n.chars().count() > 200 {
        return Err(AppError::msg("That route name is too long (200 characters at most)"));
    }
    Ok(n)
}

fn game_of(conn: &Connection, route_id: i64) -> AppResult<i64> {
    conn.query_row("SELECT game_id FROM routes WHERE id = ?1", [route_id], |r| r.get(0))
        .optional()?
        .ok_or_else(|| AppError::msg("That route no longer exists"))
}

fn name_taken(conn: &Connection, game_id: i64, name: &str, except: Option<i64>) -> AppResult<bool> {
    Ok(conn
        .prepare("SELECT 1 FROM routes WHERE game_id = ?1 AND lower(name) = lower(?2) AND id IS NOT ?3")?
        .exists(params![game_id, name, except])?)
}

/// Appends routes at the end of the game's list. Names the game already has (ignoring case)
/// are refused for a single route and skipped when several are added at once (suggestions).
pub fn add(conn: &mut Connection, game_id: i64, routes: &[NewRoute]) -> AppResult<Vec<Route>> {
    let tx = conn.transaction()?;
    let exists: bool = tx.prepare("SELECT 1 FROM games WHERE id = ?1")?.exists([game_id])?;
    if !exists {
        return Err(AppError::msg(format!("Game {game_id} not found")));
    }
    let mut next: i64 = tx.query_row("SELECT COALESCE(MAX(position) + 1, 0) FROM routes WHERE game_id = ?1", [game_id], |r| r.get(0))?;
    let ts = now();
    for r in routes {
        let name = clean_name(&r.name)?;
        if name_taken(&tx, game_id, name, None)? {
            if routes.len() == 1 {
                return Err(AppError::msg(format!("This game already has a route called “{name}”")));
            }
            continue;
        }
        tx.execute(
            "INSERT INTO routes (game_id, name, position, character_id, created_at) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![game_id, name, next, r.character_id, ts],
        )?;
        next += 1;
    }
    tx.commit()?;
    list(conn, game_id)
}

pub fn rename(conn: &Connection, id: i64, name: &str) -> AppResult<Vec<Route>> {
    let game_id = game_of(conn, id)?;
    let name = clean_name(name)?;
    if name_taken(conn, game_id, name, Some(id))? {
        return Err(AppError::msg(format!("This game already has a route called “{name}”")));
    }
    conn.execute("UPDATE routes SET name = ?2 WHERE id = ?1", params![id, name])?;
    list(conn, game_id)
}

/// Ticks a route off (stamping when) or back on.
pub fn set_done(conn: &Connection, id: i64, done: bool) -> AppResult<Vec<Route>> {
    let game_id = game_of(conn, id)?;
    conn.execute(
        "UPDATE routes SET done = ?2, done_at = CASE WHEN ?2 THEN COALESCE(done_at, ?3) END WHERE id = ?1",
        params![id, done, now()],
    )?;
    list(conn, game_id)
}

/// Puts the game's routes in this order. `ids` must be exactly the game's routes.
pub fn reorder(conn: &mut Connection, game_id: i64, ids: &[i64]) -> AppResult<Vec<Route>> {
    let mut current: Vec<i64> = list(conn, game_id)?.into_iter().map(|r| r.id).collect();
    let mut wanted = ids.to_vec();
    current.sort_unstable();
    wanted.sort_unstable();
    if current != wanted {
        return Err(AppError::msg("The routes changed meanwhile. Reopen the game and try again."));
    }
    let tx = conn.transaction()?;
    for (pos, id) in ids.iter().enumerate() {
        tx.execute("UPDATE routes SET position = ?2 WHERE id = ?1", params![id, pos as i64])?;
    }
    tx.commit()?;
    list(conn, game_id)
}

pub fn delete(conn: &mut Connection, id: i64) -> AppResult<Vec<Route>> {
    let game_id = game_of(conn, id)?;
    conn.execute("DELETE FROM routes WHERE id = ?1", [id])?;
    let ids: Vec<i64> = list(conn, game_id)?.into_iter().map(|r| r.id).collect();
    reorder(conn, game_id, &ids)
}

/// Heroines who could be routes: the VN's main/primary characters whose (apparent) sex is
/// female, at or below `max_spoiler`, and not already a route (by character or by name).
pub fn suggestions(conn: &Connection, game_id: i64, max_spoiler: i64) -> AppResult<Vec<RouteSuggestion>> {
    let vn: Option<String> = conn.query_row("SELECT vndb_id FROM games WHERE id = ?1", [game_id], |r| r.get(0)).optional()?.flatten();
    let Some(vn) = vn else { return Ok(vec![]) };
    let mut stmt = conn.prepare(
        "SELECT ch.id, ch.name, ch.original FROM vndb_vn_characters vc
           JOIN vndb_characters ch ON ch.id = vc.character_id
         WHERE vc.vn_id = ?1 AND vc.role IN ('main', 'primary') AND vc.spoiler <= ?3
           AND json_extract(ch.raw_json, '$.sex[0]') = 'f'
           AND ch.id NOT IN (SELECT character_id FROM routes WHERE game_id = ?2 AND character_id IS NOT NULL)
           AND lower(ch.name) NOT IN (SELECT lower(name) FROM routes WHERE game_id = ?2)
         ORDER BY instr('main primary', vc.role), ch.name COLLATE NOCASE",
    )?;
    let rows = stmt.query_map(params![vn, game_id, max_spoiler], |r| {
        Ok(RouteSuggestion { character_id: r.get(0)?, name: r.get(1)?, original: r.get(2)? })
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::{games, Db};

    fn new(name: &str) -> NewRoute {
        NewRoute { name: name.into(), character_id: None }
    }

    fn names(r: &[Route]) -> Vec<&str> {
        r.iter().map(|r| r.name.as_str()).collect()
    }

    #[test]
    fn add_rename_tick_reorder_delete() {
        let db = Db::open_in_memory();
        db.with(|c| {
            let g = games::create(c, "G", None)?;
            let r = add(c, g, &[new(" Akari "), new("Hina"), new("True end")])?;
            assert_eq!(names(&r), ["Akari", "Hina", "True end"]);
            assert_eq!(r.iter().map(|r| r.position).collect::<Vec<_>>(), [0, 1, 2]);

            // Duplicates (ignoring case) and empty names are refused.
            assert!(add(c, g, &[new("akari")]).is_err());
            assert!(add(c, g, &[new("  ")]).is_err());
            assert!(rename(c, r[1].id, "AKARI").is_err());
            let r = rename(c, r[1].id, "Hina (after story)")?;
            assert_eq!(r[1].name, "Hina (after story)");
            // Renaming to its own name in another case is fine.
            rename(c, r[0].id, "akari")?;

            let r = set_done(c, r[0].id, true)?;
            assert!(r[0].done);
            let stamp = r[0].done_at.clone().expect("done_at set");
            // Ticking again keeps the first stamp; unticking clears it.
            assert_eq!(set_done(c, r[0].id, true)?[0].done_at.as_deref(), Some(stamp.as_str()));
            let r = set_done(c, r[0].id, false)?;
            assert!(!r[0].done && r[0].done_at.is_none());

            let ids: Vec<i64> = r.iter().rev().map(|r| r.id).collect();
            let r = reorder(c, g, &ids)?;
            assert_eq!(names(&r), ["True end", "Hina (after story)", "akari"]);
            // A stale order (missing or foreign ids) is refused.
            assert!(reorder(c, g, &ids[..2]).is_err());
            assert!(reorder(c, g, &[ids[0], ids[1], 999]).is_err());

            let r = delete(c, r[1].id)?;
            assert_eq!(names(&r), ["True end", "akari"]);
            assert_eq!(r.iter().map(|r| r.position).collect::<Vec<_>>(), [0, 1]);
            // New routes go at the end.
            let r = add(c, g, &[new("Bonus")])?;
            assert_eq!(r.last().map(|r| (r.name.as_str(), r.position)), Some(("Bonus", 2)));
            assert!(rename(c, 999, "x").is_err());
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn several_at_once_skip_names_already_there() {
        let db = Db::open_in_memory();
        db.with(|c| {
            let g = games::create(c, "G", None)?;
            add(c, g, &[new("Hina")])?;
            let r = add(c, g, &[new("hina"), new("Ren"), new("Ren")])?;
            assert_eq!(names(&r), ["Hina", "Ren"]);
            assert!(add(c, 999, &[new("x")]).is_err());
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn suggestions_are_unspoilered_female_main_characters_not_yet_routes() {
        let db = Db::open_in_memory();
        db.with(|c| {
            let g = games::create(c, "G", None)?;
            c.execute("UPDATE games SET vndb_id = 'v1' WHERE id = ?1", [g])?;
            let ch = |id: &str, name: &str, sex: &str, role: &str, spoiler: i64| -> AppResult<()> {
                let raw = serde_json::json!({ "id": id, "name": name, "sex": [sex, sex] }).to_string();
                c.execute(
                    "INSERT INTO vndb_characters (id, name, raw_json, fetched_at) VALUES (?1, ?2, ?3, 'x')",
                    params![id, name, raw],
                )?;
                c.execute(
                    "INSERT INTO vndb_vn_characters (vn_id, character_id, role, spoiler) VALUES ('v1', ?1, ?2, ?3)",
                    params![id, role, spoiler],
                )?;
                Ok(())
            };
            ch("c1", "Protagonist", "m", "main", 0)?;
            ch("c2", "Hina", "f", "primary", 0)?;
            ch("c3", "Akari", "f", "primary", 0)?;
            ch("c4", "Shopkeeper", "f", "side", 0)?;
            ch("c5", "Secret Sister", "f", "primary", 2)?;
            ch("c6", "Ren", "f", "main", 1)?;

            let s = |c: &Connection, lvl| -> AppResult<Vec<String>> { Ok(suggestions(c, g, lvl)?.into_iter().map(|s| s.name).collect()) };
            assert_eq!(s(c, 0)?, ["Akari", "Hina"]);
            assert_eq!(s(c, 1)?, ["Ren", "Akari", "Hina"]);
            assert_eq!(s(c, 2)?, ["Ren", "Akari", "Hina", "Secret Sister"]);

            // Accepted (even if renamed later) or already named: not suggested again.
            let r = add(c, g, &[NewRoute { name: "Akari".into(), character_id: Some("c3".into()) }])?;
            rename(c, r[0].id, "Akari's route")?;
            add(c, g, &[new("hina")])?;
            assert_eq!(s(c, 0)?, Vec::<String>::new());

            // Unmatched games have no suggestions.
            let other = games::create(c, "Local", None)?;
            assert!(suggestions(c, other, 2)?.is_empty());
            Ok(())
        })
        .unwrap();
    }
}
