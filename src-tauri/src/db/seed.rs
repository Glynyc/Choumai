//! Dev-only demo library. The frontend sends the fake games from `src/lib/mock.ts`.
//! Everything here is invented: fake titles, fake `/fake/vn/...` exe paths and
//! made-up VNDB-style IDs (v9xxxx) that don't correspond to real entries.

use rusqlite::{params, Connection};
use serde::Deserialize;
use serde_json::json;

use super::{games, installs, labels};
use crate::error::{AppError, AppResult};
use crate::util::now;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SeedGame {
    pub title: String,
    pub original_title: Option<String>,
    pub vndb_id: Option<String>,
    pub developer: Option<String>,
    pub release_date: Option<String>,
    pub length_minutes: Option<i64>,
    pub rating: Option<f64>,
    pub description: Option<String>,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub labels: Vec<String>,
    pub olang: Option<String>,
    pub notes: Option<String>,
    #[serde(default)]
    pub installs: Vec<SeedInstall>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SeedInstall {
    pub name: String,
    pub exe_path: String,
    pub runner: String,
    #[serde(default)]
    pub japanese_locale: bool,
    #[serde(default)]
    pub separate_prefix: bool,
    #[serde(default)]
    pub archived: bool,
    #[serde(default)]
    pub default: bool,
    pub playtime_minutes: i64,
    pub sessions: i64,
    /// Days ago of the most recent session.
    pub last_played_days_ago: Option<i64>,
}

/// Inserts the demo games. Refuses if the library isn't empty, and always in release builds.
pub fn seed(conn: &mut Connection, games_in: &[SeedGame], prefixes_dir: &std::path::Path) -> AppResult<usize> {
    if !cfg!(debug_assertions) {
        return Err(AppError::msg("Demo data is only available in development builds"));
    }
    let existing: i64 = conn.query_row("SELECT COUNT(*) FROM games", [], |r| r.get(0))?;
    if existing > 0 {
        return Err(AppError::msg("The library isn't empty. Delete dev-data/ to start over."));
    }
    let tx = conn.transaction()?;
    let now_dt = chrono::Utc::now();
    for (n, g) in games_in.iter().enumerate() {
        let id = games::create(&tx, &g.title, g.original_title.as_deref())?;
        let added = (now_dt - chrono::Duration::days(400 - n as i64 * 25)).to_rfc3339_opts(chrono::SecondsFormat::Secs, true);
        tx.execute(
            "UPDATE games SET vndb_id = ?2, notes = ?3, date_added = ?4 WHERE id = ?1",
            params![id, g.vndb_id, g.notes.clone().unwrap_or_default(), added],
        )?;
        if let Some(vid) = &g.vndb_id {
            let raw = json!({
                "id": vid,
                "title": g.title,
                "alttitle": g.original_title,
                "olang": g.olang,
                "description": g.description,
                "developers": g.developer.as_ref().map(|d| vec![json!({ "name": d })]).unwrap_or_default(),
                "released": g.release_date,
                "length_minutes": g.length_minutes,
                "rating": g.rating,
                "tags": g.tags.iter().enumerate()
                    .map(|(i, t)| json!({ "name": t, "rating": 3.0 - i as f64 * 0.1, "spoiler": 0 }))
                    .collect::<Vec<_>>(),
            });
            tx.execute(
                "INSERT INTO vndb_vns (id, title, alttitle, olang, released, length_minutes, rating, raw_json, fetched_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                params![vid, g.title, g.original_title, g.olang, g.release_date, g.length_minutes, g.rating, raw.to_string(), now()],
            )?;
        }
        labels::set_for_game_in(&tx, id, &g.labels)?;
        for si in &g.installs {
            let iid = installs::add(&tx, id, &installs::NewInstall { exe_path: si.exe_path.clone(), name: Some(si.name.clone()) })?;
            let prefix = si.separate_prefix.then(|| prefixes_dir.join(format!("install-{iid}")).to_string_lossy().into_owned());
            tx.execute(
                "UPDATE installs SET runner = ?2, japanese_locale = ?3, prefix_path = ?4, date_added = ?5 WHERE id = ?1",
                params![iid, si.runner, si.japanese_locale, prefix, added],
            )?;
            if si.default {
                tx.execute("UPDATE games SET default_install_id = ?2 WHERE id = ?1", params![id, iid])?;
            }
            insert_sessions(&tx, iid, si, now_dt)?;
            if si.archived {
                installs::archive(&tx, iid)?;
            }
        }
    }
    tx.commit()?;
    Ok(games_in.len())
}

/// Library games that are demo entries: same title and VNDB ID as a demo game, and every
/// install (archived ones too) has one of that demo game's fake exe paths. A real game that
/// merely shares a title never matches.
pub fn find_demo(conn: &Connection, games_in: &[SeedGame]) -> AppResult<Vec<i64>> {
    let mut out = vec![];
    for g in games_in {
        let mut stmt = conn.prepare("SELECT id FROM games WHERE title = ?1 AND vndb_id IS ?2")?;
        let ids: Vec<i64> = stmt.query_map(params![g.title, g.vndb_id], |r| r.get(0))?.collect::<Result<_, _>>()?;
        for id in ids {
            let mut stmt = conn.prepare("SELECT exe_path FROM installs WHERE game_id = ?1")?;
            let exes: Vec<String> = stmt.query_map([id], |r| r.get(0))?.collect::<Result<_, _>>()?;
            if exes.iter().all(|e| g.installs.iter().any(|si| &si.exe_path == e)) && !out.contains(&id) {
                out.push(id);
            }
        }
    }
    Ok(out)
}

/// Deletes the demo games (their installs, sessions and patches go with them), their fake
/// VNDB cache rows when nothing else uses them, and labels left unused. Refuses while one runs.
pub fn remove_demo(conn: &mut Connection, games_in: &[SeedGame]) -> AppResult<usize> {
    let tx = conn.transaction()?;
    let ids = find_demo(&tx, games_in)?;
    for &id in &ids {
        if super::sessions::running_for_game(&tx, id)?.is_some() {
            return Err(AppError::msg("A demo game is running. Close it first."));
        }
    }
    for &id in &ids {
        let vn: Option<String> = tx.query_row("SELECT vndb_id FROM games WHERE id = ?1", [id], |r| r.get(0))?;
        tx.execute("DELETE FROM games WHERE id = ?1", [id])?;
        if let Some(v) = vn {
            let used = tx.query_row("SELECT COUNT(*) FROM games WHERE vndb_id = ?1", [&v], |r| r.get::<_, i64>(0))?;
            if used == 0 {
                tx.execute("DELETE FROM vndb_vns WHERE id = ?1", [&v])?;
            }
        }
    }
    labels::prune_unused(&tx)?;
    tx.commit()?;
    Ok(ids.len())
}

/// Spreads `playtime_minutes` over `sessions` sessions, the newest `last_played_days_ago` days back.
fn insert_sessions(c: &Connection, install: i64, si: &SeedInstall, now_dt: chrono::DateTime<chrono::Utc>) -> AppResult<()> {
    let (Some(days), true) = (si.last_played_days_ago, si.sessions > 0) else { return Ok(()) };
    let per = si.playtime_minutes * 60 / si.sessions;
    let rem = si.playtime_minutes * 60 - per * si.sessions;
    for k in 0..si.sessions {
        let start = now_dt - chrono::Duration::days(days + k * 3) - chrono::Duration::hours(2 + k % 5);
        let dur = per + if k == 0 { rem } else { 0 };
        let end = start + chrono::Duration::seconds(dur);
        let fmt = |t: chrono::DateTime<chrono::Utc>| t.to_rfc3339_opts(chrono::SecondsFormat::Secs, true);
        c.execute(
            "INSERT INTO sessions (game_id, install_id, started_at, last_heartbeat, ended_at, duration_s, status)
             VALUES ((SELECT game_id FROM installs WHERE id = ?1), ?1, ?2, ?3, ?3, ?4, 'ok')",
            params![install, fmt(start), fmt(end), dur],
        )?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::Db;

    /// Same JSON shape the frontend sends (camelCase, optional fields omitted).
    const SAMPLE: &str = r#"[
      { "title": "Demo A", "vndbId": "v90001", "developer": "Studio", "olang": "ja",
        "description": "Desc", "tags": ["T1", "T2"], "labels": ["Finished"],
        "installs": [
          { "name": "EN", "exePath": "/fake/vn/A/a.exe", "runner": "umu", "default": true,
            "playtimeMinutes": 125, "sessions": 3, "lastPlayedDaysAgo": 2 },
          { "name": "Old", "exePath": "/fake/vn/A-old/a.exe", "runner": "wine", "archived": true,
            "separatePrefix": true, "japaneseLocale": true,
            "playtimeMinutes": 60, "sessions": 1, "lastPlayedDaysAgo": 100 }
        ] },
      { "title": "Demo B", "tags": [], "labels": [], "installs": [] }
    ]"#;

    #[test]
    fn seeds_games_installs_and_sessions() {
        let db = Db::open_in_memory();
        let games_in: Vec<SeedGame> = serde_json::from_str(SAMPLE).unwrap();
        let n = db.with(|c| seed(c, &games_in, std::path::Path::new("/data/prefixes"))).unwrap();
        assert_eq!(n, 2);

        let list = db
            .with(|c| {
                games::list(
                    c,
                    &games::ListQuery { asc: true, ..Default::default() },
                )
            })
            .unwrap();
        let a = &list[0];
        assert_eq!(a.title, "Demo A");
        assert_eq!(a.playtime_s, (125 + 60) * 60, "totals include the archived install");
        assert_eq!(a.play_count, 4);
        assert_eq!(a.install_count, 1);
        assert_eq!(a.developer.as_deref(), Some("Studio"));
        assert_eq!(a.labels, vec!["Finished"]);
        assert_eq!(list[1].install_count, 0);

        let d = db.with(|c| games::detail(c, a.id)).unwrap();
        assert_eq!(d.vndb.tags.iter().map(|t| t.name.as_str()).collect::<Vec<_>>(), vec!["T1", "T2"]);
        assert_eq!(d.vndb.description_html.as_deref(), Some("Desc"));
        let en = d.installs.iter().find(|i| i.name == "EN").unwrap();
        assert_eq!(d.default_install_id, Some(en.id));
        assert_eq!(d.selected_install_id, Some(en.id));
        assert_eq!(en.playtime_s, 125 * 60, "remainder seconds are not lost");
        let old = d.installs.iter().find(|i| i.name == "Old").unwrap();
        assert!(old.archived && old.japanese_locale);
        let want = std::path::Path::new("/data/prefixes").join(format!("install-{}", old.id));
        assert_eq!(old.prefix_path.as_deref(), Some(want.to_string_lossy().as_ref()));

        // A second seed is refused.
        assert!(db.with(|c| seed(c, &games_in, std::path::Path::new("/p"))).is_err());
    }

    #[test]
    fn removes_only_demo_games() {
        let db = Db::open_in_memory();
        let games_in: Vec<SeedGame> = serde_json::from_str(SAMPLE).unwrap();
        db.with(|c| seed(c, &games_in, std::path::Path::new("/p"))).unwrap();
        db.with(|c| {
            // A real game with a demo title, and one with a demo title + a real install.
            let real = games::create(c, "Demo A", None)?;
            let mixed = games::list(c, &games::ListQuery { asc: true, ..Default::default() })?[0].id;
            installs::add(c, mixed, &installs::NewInstall { exe_path: "/home/me/Games/real.exe".into(), name: None })?;
            assert_eq!(find_demo(c, &games_in)?.len(), 1, "only the untouched demo game");
            let n = remove_demo(c, &games_in)?;
            assert_eq!(n, 1);
            let left: Vec<i64> = games::list(c, &games::ListQuery::default())?.iter().map(|g| g.id).collect();
            assert!(left.contains(&real) && left.contains(&mixed));
            let sessions: i64 = c.query_row("SELECT COUNT(*) FROM sessions", [], |r| r.get(0))?;
            assert_eq!(sessions, 4, "the kept game's sessions stay; the removed one's are gone");
            Ok(())
        })
        .unwrap();
    }
}
