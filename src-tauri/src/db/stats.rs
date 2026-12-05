//! My Stats (Phase 8): the library's raw facts in one read. Every statistic is computed
//! from this in the frontend (`src/lib/stats.ts`, tested there), so calendar days and
//! streaks use the viewer's local time zone. Read-only, offline (cache tables only).

use std::collections::BTreeMap;

use rusqlite::{params, Connection};
use serde::Serialize;

use super::games::{self, ListQuery};
use super::vndb_read::ImageRef;
use crate::error::AppResult;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StatsGame {
    pub id: i64,
    pub title: String,
    pub vndb_id: Option<String>,
    pub cover: Option<ImageRef>,
    pub min_age: Option<i64>,
    /// My score ×10 (10–100).
    pub vote: Option<i64>,
    pub started: Option<String>,
    pub finished: Option<String>,
    /// VNDB rating ×10 (10–100).
    pub rating: Option<f64>,
    pub length_minutes: Option<i64>,
    /// VN release date (`YYYY-MM-DD`, or partial like `2019` / `TBA`).
    pub released: Option<String>,
    pub olang: Option<String>,
    pub developers: Vec<String>,
    pub labels: Vec<String>,
    pub playtime_s: i64,
    pub play_count: i64,
    pub install_count: i64,
    pub date_added: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StatsSession {
    pub game_id: i64,
    /// RFC 3339 UTC.
    pub start: String,
    pub duration_s: i64,
    /// Entered by hand (played elsewhere), not tracked by Choumai.
    pub manual: bool,
}

/// A release on my list (any rlist status), with what it's linked to in the library.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StatsRelease {
    pub release_id: String,
    pub title: Option<String>,
    /// 0 Unknown, 1 Pending, 2 Obtained, 3 On loan, 4 Deleted.
    pub status: i64,
    pub store: Option<String>,
    /// VNDB's label for the store ID (from any cached release's extlinks), e.g. "jastusa" → its label.
    pub store_label: Option<String>,
    pub languages: Vec<String>,
    pub platforms: Vec<String>,
    pub game_ids: Vec<i64>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StatsTag {
    pub game_id: i64,
    pub name: String,
    /// "cont" | "ero" | "tech"
    pub category: String,
    pub spoiler: i64,
    pub rating: f64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StatsStaff {
    pub game_id: i64,
    pub staff_id: String,
    pub name: String,
    /// VNDB role: "scenario", "art", "chardesign", …
    pub role: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StatsData {
    pub games: Vec<StatsGame>,
    pub sessions: Vec<StatsSession>,
    pub releases: Vec<StatsRelease>,
    pub tags: Vec<StatsTag>,
    pub staff: Vec<StatsStaff>,
    /// Local label name → VNDB label ID (1 Playing, 2 Finished, 4 Dropped, …) where linked.
    pub label_ids: BTreeMap<String, i64>,
    /// Now (UTC), so "this week" and streaks agree with the backend clock.
    pub now: String,
}

fn json_strings(raw: Option<String>, path: &str) -> Vec<String> {
    let v: serde_json::Value = raw.and_then(|r| serde_json::from_str(&r).ok()).unwrap_or_default();
    v.pointer(path)
        .and_then(|a| a.as_array())
        .map(|a| {
            a.iter()
                .filter_map(|x| x.as_str().map(String::from).or_else(|| x["name"].as_str().map(String::from)).or_else(|| x["lang"].as_str().map(String::from)))
                .collect()
        })
        .unwrap_or_default()
}

pub fn data(c: &Connection) -> AppResult<StatsData> {
    let summaries = games::list(c, &ListQuery { asc: true, max_spoiler: 2, ..Default::default() })?;
    let mut extra = c.prepare(
        "SELECT g.vote, g.started, g.finished, v.length_minutes, v.olang, v.raw_json
         FROM games g LEFT JOIN vndb_vns v ON v.id = g.vndb_id WHERE g.id = ?1",
    )?;
    let mut out_games = Vec::with_capacity(summaries.len());
    for s in summaries {
        #[allow(clippy::type_complexity)]
        let (vote, started, finished, length, olang, raw): (Option<i64>, Option<String>, Option<String>, Option<i64>, Option<String>, Option<String>) =
            extra.query_row([s.id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?)))?;
        out_games.push(StatsGame {
            id: s.id,
            title: s.title,
            vndb_id: s.vndb_id,
            cover: s.cover,
            min_age: s.min_age,
            vote,
            started,
            finished,
            rating: s.rating,
            length_minutes: length,
            released: s.release_date,
            olang,
            developers: json_strings(raw, "/developers"),
            labels: s.labels,
            playtime_s: s.playtime_s,
            play_count: s.play_count,
            install_count: s.install_count,
            date_added: s.date_added,
        });
    }

    let mut stmt = c.prepare(
        "SELECT s.game_id, s.started_at, s.duration_s, s.manual FROM sessions s
         WHERE s.status IN ('ok', 'recovered') AND s.duration_s > 0 ORDER BY s.started_at",
    )?;
    let sessions = stmt
        .query_map([], |r| Ok(StatsSession { game_id: r.get(0)?, start: r.get(1)?, duration_s: r.get(2)?, manual: r.get(3)? }))?
        .collect::<Result<_, _>>()?;

    let mut stmt = c.prepare(
        "SELECT o.release_id, r.title, o.status, o.obtained_from_store, r.raw_json,
                (SELECT json_group_array(DISTINCT g.id) FROM games g
                  WHERE g.vndb_id IN (SELECT vn_id FROM vndb_release_vns WHERE release_id = o.release_id)
                     OR g.id IN (SELECT game_id FROM installs WHERE release_id = o.release_id)),
                CASE WHEN o.obtained_from_store IS NOT NULL THEN
                  (SELECT json_extract(e.value, '$.label') FROM vndb_releases r2, json_each(r2.raw_json, '$.extlinks') e
                    WHERE json_extract(e.value, '$.name') = o.obtained_from_store
                    ORDER BY r2.id = o.release_id DESC LIMIT 1) END
         FROM release_ownership o LEFT JOIN vndb_releases r ON r.id = o.release_id
         WHERE o.status IS NOT NULL ORDER BY o.release_id",
    )?;
    let releases = stmt
        .query_map([], |r| {
            let raw: Option<String> = r.get(4)?;
            let ids: Option<String> = r.get(5)?;
            Ok(StatsRelease {
                release_id: r.get(0)?,
                title: r.get(1)?,
                status: r.get(2)?,
                store: r.get::<_, Option<String>>(3)?.map(|s| s.trim().to_owned()).filter(|s| !s.is_empty()),
                store_label: r.get(6)?,
                languages: json_strings(raw.clone(), "/languages"),
                platforms: json_strings(raw, "/platforms"),
                game_ids: ids.and_then(|j| serde_json::from_str(&j).ok()).unwrap_or_default(),
            })
        })?
        .collect::<Result<_, _>>()?;

    let mut stmt = c.prepare(
        "SELECT g.id, json_extract(t.value, '$.name'), COALESCE(json_extract(t.value, '$.category'), 'cont'),
                COALESCE(json_extract(t.value, '$.spoiler'), 0), COALESCE(json_extract(t.value, '$.rating'), 0)
         FROM games g JOIN vndb_vns v ON v.id = g.vndb_id, json_each(v.raw_json, '$.tags') t
         WHERE json_extract(t.value, '$.name') IS NOT NULL",
    )?;
    let tags = stmt
        .query_map([], |r| Ok(StatsTag { game_id: r.get(0)?, name: r.get(1)?, category: r.get(2)?, spoiler: r.get(3)?, rating: r.get(4)? }))?
        .collect::<Result<_, _>>()?;

    let mut stmt = c.prepare(
        "SELECT DISTINCT g.id, s.id, s.name, vs.role FROM games g
         JOIN vndb_vn_staff vs ON vs.vn_id = g.vndb_id JOIN vndb_staff s ON s.id = vs.staff_id
         WHERE vs.role IN ('scenario', 'art', 'chardesign') ORDER BY g.id",
    )?;
    let staff = stmt
        .query_map([], |r| Ok(StatsStaff { game_id: r.get(0)?, staff_id: r.get(1)?, name: r.get(2)?, role: r.get(3)? }))?
        .collect::<Result<_, _>>()?;

    let mut stmt = c.prepare("SELECT name, vndb_label_id FROM labels WHERE vndb_label_id IS NOT NULL")?;
    let label_ids = stmt.query_map(params![], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<Result<_, _>>()?;

    Ok(StatsData { games: out_games, sessions, releases, tags, staff, label_ids, now: crate::util::now() })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::installs::{self, NewInstall};
    use crate::db::Db;

    #[test]
    fn collects_games_sessions_releases_tags_and_staff() {
        let db = Db::open_in_memory();
        db.with(|c| {
            let g = games::create(c, "Lanterns", None)?;
            c.execute("UPDATE games SET vndb_id = 'v1', vote = 85, started = '2025-03-01', finished = '2025-04-10' WHERE id = ?1", [g])?;
            c.execute(
                "INSERT INTO vndb_vns (id, title, length_minutes, olang, rating, raw_json, fetched_at) VALUES ('v1', 'Lanterns', 1200, 'ja', 80,
                 '{\"developers\":[{\"name\":\"Studio K\"}],\"tags\":[{\"name\":\"Drama\",\"category\":\"cont\",\"spoiler\":0,\"rating\":2.5}]}', 'x')",
                [],
            )?;
            c.execute(
                "INSERT INTO vndb_releases (id, title, minage, raw_json, fetched_at)
                 VALUES ('r1', 'Lanterns EN', 18, '{\"languages\":[{\"lang\":\"en\"}],\"platforms\":[\"win\"],
                   \"extlinks\":[{\"name\":\"jastusa\",\"label\":\"Demo Label Store\",\"url\":\"https://example.com\"}]}', 'x')",
                [],
            )?;
            c.execute("INSERT INTO vndb_release_vns (release_id, vn_id, rtype) VALUES ('r1', 'v1', 'complete')", [])?;
            c.execute(
                "INSERT INTO release_ownership (release_id, status, obtained_from_store, local_modified_at) VALUES ('r1', 2, 'jastusa', 'x')",
                [],
            )?;
            c.execute("INSERT INTO vndb_staff (id, name, raw_json, fetched_at) VALUES ('s1', 'Writer W', '{}', 'x')", [])?;
            c.execute("INSERT INTO vndb_vn_staff (vn_id, staff_id, role) VALUES ('v1', 's1', 'scenario')", [])?;
            c.execute("INSERT INTO labels (name, vndb_label_id) VALUES ('Finished', 2)", [])?;
            crate::db::labels::set_for_game_in(c, g, &["Finished".to_string()])?;
            let i = installs::add(c, g, &NewInstall { exe_path: "/x/game.exe".into(), name: None })?;
            for (st, d, status) in [("2025-03-01T20:00:00Z", 3600, "ok"), ("2025-03-02T23:30:00Z", 1800, "recovered"), ("2025-03-03T10:00:00Z", 4, "failed")] {
                c.execute(
                    "INSERT INTO sessions (game_id, install_id, started_at, last_heartbeat, duration_s, status) VALUES ((SELECT game_id FROM installs WHERE id = ?1), ?1, ?2, ?2, ?3, ?4)",
                    params![i, st, d, status],
                )?;
            }

            let d = data(c)?;
            let sg = &d.games[0];
            assert_eq!((sg.vote, sg.length_minutes, sg.olang.as_deref()), (Some(85), Some(1200), Some("ja")));
            assert_eq!(sg.developers, ["Studio K"]);
            assert_eq!(sg.min_age, Some(18));
            assert_eq!(d.sessions.len(), 2, "failed sessions don't count");
            let r = &d.releases[0];
            assert_eq!((r.status, r.store.as_deref(), r.game_ids.as_slice()), (2, Some("jastusa"), [g].as_slice()));
            assert_eq!(r.store_label.as_deref(), Some("Demo Label Store"), "readable name from VNDB's extlink label");
            assert_eq!((r.languages.as_slice(), r.platforms.as_slice()), (["en".to_string()].as_slice(), ["win".to_string()].as_slice()));
            assert_eq!((d.tags[0].name.as_str(), d.tags[0].category.as_str()), ("Drama", "cont"));
            assert_eq!((d.staff[0].name.as_str(), d.staff[0].role.as_str()), ("Writer W", "scenario"));
            assert_eq!(d.label_ids.get("Finished"), Some(&2));
            Ok(())
        })
        .unwrap();
    }
}
