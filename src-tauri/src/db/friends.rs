//! Friends (Phase 9): their public VNDB lists, cached locally so the Friends tab works
//! offline. Read-only towards VNDB: no write path exists for friends.
//!
//! `stats_data` turns a friend's list into the same `StatsData` shape as My Stats, so the
//! frontend computes their statistics with the same tested code (`src/lib/stats.ts`).
//! Their games get synthetic IDs (1…n in list order) that only mean something inside it.

use std::collections::BTreeMap;

use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;

use super::stats::{StatsData, StatsGame, StatsRelease, StatsStaff, StatsTag};
use super::vndb_read::{self, ImageRef};
use crate::error::{AppError, AppResult};
use crate::util::now;

/// VNDB's built-in labels keep their meaning on every list (1 Playing, 2 Finished, 3 Stalled,
/// 4 Dropped, 5 Wishlist, 6 Blacklist, 7 Voted); custom labels start at 10.
const BUILTIN_LABELS: i64 = 7;

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FriendInfo {
    pub id: i64,
    pub user_id: String,
    pub username: String,
    pub added_at: String,
    pub fetched_at: Option<String>,
    pub fetch_error: Option<String>,
    /// Public entries on their list.
    pub entries: i64,
    pub scored: i64,
    /// Releases on their list that VNDB showed.
    pub releases: i64,
    /// One of my own VNDB accounts (added before that was refused); set by the command.
    pub is_me: bool,
}

/// One entry of a friend's list as fetched (see `vndb::friends`).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct FriendEntry {
    pub vn_id: String,
    pub title: String,
    pub alttitle: Option<String>,
    pub vote: Option<i64>,
    pub started: Option<String>,
    pub finished: Option<String>,
    pub labels: Vec<i64>,
    pub added: Option<i64>,
    pub lastmod: Option<i64>,
    /// release id → rlist status (0–4).
    pub releases: Vec<(String, i64)>,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct FriendList {
    pub labels: Vec<(i64, String)>,
    pub entries: Vec<FriendEntry>,
}

const INFO_SQL: &str = "SELECT f.id, f.vndb_user_id, f.username, f.added_at, f.fetched_at, f.fetch_error,
       (SELECT COUNT(*) FROM friend_entries e WHERE e.friend_id = f.id),
       (SELECT COUNT(*) FROM friend_entries e WHERE e.friend_id = f.id AND e.vote IS NOT NULL),
       (SELECT COUNT(DISTINCT release_id) FROM friend_releases r WHERE r.friend_id = f.id)
     FROM friends f";

fn info_row(r: &rusqlite::Row) -> rusqlite::Result<FriendInfo> {
    Ok(FriendInfo {
        id: r.get(0)?,
        user_id: r.get(1)?,
        username: r.get(2)?,
        added_at: r.get(3)?,
        fetched_at: r.get(4)?,
        fetch_error: r.get(5)?,
        entries: r.get(6)?,
        scored: r.get(7)?,
        releases: r.get(8)?,
        is_me: false,
    })
}

pub fn list(c: &Connection) -> AppResult<Vec<FriendInfo>> {
    let mut stmt = c.prepare(&format!("{INFO_SQL} ORDER BY f.username COLLATE NOCASE"))?;
    let rows = stmt.query_map([], info_row)?;
    Ok(rows.collect::<Result<_, _>>()?)
}

pub fn get(c: &Connection, id: i64) -> AppResult<FriendInfo> {
    c.query_row(&format!("{INFO_SQL} WHERE f.id = ?1"), [id], info_row)
        .optional()?
        .ok_or_else(|| AppError::msg("That friend is no longer in your list"))
}

/// Adds a friend (or returns the existing one with this VNDB user ID, renamed if needed).
pub fn upsert(c: &Connection, user_id: &str, username: &str) -> AppResult<i64> {
    c.execute(
        "INSERT INTO friends (vndb_user_id, username, added_at) VALUES (?1, ?2, ?3)
         ON CONFLICT(vndb_user_id) DO UPDATE SET username = excluded.username",
        params![user_id, username, now()],
    )?;
    Ok(c.query_row("SELECT id FROM friends WHERE vndb_user_id = ?1", [user_id], |r| r.get(0))?)
}

/// Replaces the cached list with a fresh fetch.
pub fn store_list(c: &mut Connection, id: i64, list: &FriendList) -> AppResult<()> {
    let tx = c.transaction()?;
    for t in ["friend_labels", "friend_entries", "friend_releases"] {
        tx.execute(&format!("DELETE FROM {t} WHERE friend_id = ?1"), [id])?;
    }
    for (lid, name) in &list.labels {
        tx.execute("INSERT OR REPLACE INTO friend_labels (friend_id, label_id, name) VALUES (?1, ?2, ?3)", params![id, lid, name])?;
    }
    for e in &list.entries {
        tx.execute(
            "INSERT OR REPLACE INTO friend_entries (friend_id, vn_id, title, alttitle, vote, started, finished, labels_json, added, lastmod)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            params![id, e.vn_id, e.title, e.alttitle, e.vote, e.started, e.finished, serde_json::to_string(&e.labels)?, e.added, e.lastmod],
        )?;
        for (rid, status) in &e.releases {
            tx.execute(
                "INSERT OR REPLACE INTO friend_releases (friend_id, vn_id, release_id, status) VALUES (?1, ?2, ?3, ?4)",
                params![id, e.vn_id, rid, status],
            )?;
        }
    }
    tx.execute("UPDATE friends SET fetched_at = ?2, fetch_error = NULL WHERE id = ?1", params![id, now()])?;
    tx.commit()?;
    Ok(())
}

/// A failed refresh keeps the cached list and records why.
pub fn set_error(c: &Connection, id: i64, error: &str) -> AppResult<()> {
    c.execute("UPDATE friends SET fetch_error = ?2 WHERE id = ?1", params![id, error])?;
    Ok(())
}

pub fn remove(c: &Connection, id: i64) -> AppResult<()> {
    c.execute("DELETE FROM friends WHERE id = ?1", [id])?;
    Ok(())
}

/// Their VNs missing from the VN cache, or (when not in my library) cached more than
/// `stale_days` ago. My library's VNs are kept fresh by my own refreshes.
pub fn vns_to_fetch(c: &Connection, id: i64, stale_days: i64) -> AppResult<Vec<String>> {
    let mut stmt = c.prepare(
        "SELECT e.vn_id FROM friend_entries e LEFT JOIN vndb_vns v ON v.id = e.vn_id
         WHERE e.friend_id = ?1 AND (v.id IS NULL OR (
           julianday('now') - julianday(v.fetched_at) > ?2 AND e.vn_id NOT IN (SELECT vndb_id FROM games WHERE vndb_id IS NOT NULL)))
         ORDER BY e.vn_id",
    )?;
    let rows = stmt.query_map(params![id, stale_days], |r| r.get(0))?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// Releases on their list that aren't in the release cache yet.
pub fn releases_to_fetch(c: &Connection, id: i64) -> AppResult<Vec<String>> {
    let mut stmt = c.prepare(
        "SELECT DISTINCT r.release_id FROM friend_releases r LEFT JOIN vndb_releases c ON c.id = r.release_id
         WHERE r.friend_id = ?1 AND c.id IS NULL ORDER BY r.release_id",
    )?;
    let rows = stmt.query_map([id], |r| r.get(0))?;
    Ok(rows.collect::<Result<_, _>>()?)
}

fn unix_to_rfc3339(t: Option<i64>) -> Option<String> {
    t.and_then(|t| chrono::DateTime::from_timestamp(t, 0)).map(|d| d.to_rfc3339_opts(chrono::SecondsFormat::Secs, true))
}

fn json_names(raw: Option<&str>, key: &str) -> Vec<String> {
    let v: serde_json::Value = raw.and_then(|r| serde_json::from_str(r).ok()).unwrap_or_default();
    v[key]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|x| x.as_str().map(String::from).or_else(|| x["name"].as_str().map(String::from)).or_else(|| x["lang"].as_str().map(String::from)))
        .collect()
}

/// A friend's list as `StatsData` (no sessions: playtime only exists for my own games).
pub fn stats_data(c: &Connection, id: i64) -> AppResult<StatsData> {
    get(c, id)?;
    let label_names: BTreeMap<i64, String> = c
        .prepare("SELECT label_id, name FROM friend_labels WHERE friend_id = ?1")?
        .query_map([id], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<Result<_, _>>()?;

    #[allow(clippy::type_complexity)]
    let rows: Vec<(String, String, Option<i64>, Option<String>, Option<String>, String, Option<i64>, Option<i64>)> = c
        .prepare(
            "SELECT vn_id, title, vote, started, finished, labels_json, added, lastmod FROM friend_entries
             WHERE friend_id = ?1 ORDER BY title COLLATE NOCASE, vn_id",
        )?
        .query_map([id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?, r.get(7)?)))?
        .collect::<Result<_, _>>()?;

    let mut vn_stmt = c.prepare(
        "SELECT v.title, v.rating, v.length_minutes, v.released, v.olang, v.raw_json, v.image_id,
                (SELECT MAX(r.minage) FROM vndb_release_vns rv JOIN vndb_releases r ON r.id = rv.release_id WHERE rv.vn_id = v.id)
         FROM vndb_vns v WHERE v.id = ?1",
    )?;
    let mut games = Vec::with_capacity(rows.len());
    let mut game_of: BTreeMap<String, i64> = BTreeMap::new();
    for (i, (vn, title, vote, started, finished, labels_json, added, lastmod)) in rows.into_iter().enumerate() {
        let gid = i as i64 + 1;
        game_of.insert(vn.clone(), gid);
        #[allow(clippy::type_complexity)]
        let cached: Option<(String, Option<f64>, Option<i64>, Option<String>, Option<String>, String, Option<String>, Option<i64>)> = vn_stmt
            .query_row([&vn], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?, r.get(7)?)))
            .optional()?;
        let label_ids: Vec<i64> = serde_json::from_str(&labels_json).unwrap_or_default();
        let labels = label_ids.iter().map(|l| label_names.get(l).cloned().unwrap_or_else(|| format!("Label {l}"))).collect();
        let (rating, length, released, olang, raw, image_id, min_age) = match &cached {
            Some((_, rating, length, released, olang, raw, image_id, min_age)) => {
                (*rating, *length, released.clone(), olang.clone(), Some(raw.as_str()), image_id.clone(), *min_age)
            }
            None => (None, None, None, None, None, None, None),
        };
        let cover: Option<ImageRef> = vndb_read::image(c, image_id.as_deref())?;
        games.push(StatsGame {
            id: gid,
            title,
            vndb_id: Some(vn),
            cover,
            min_age,
            vote,
            started,
            finished,
            rating,
            length_minutes: length,
            released,
            olang,
            developers: json_names(raw, "developers"),
            labels,
            playtime_s: 0,
            play_count: 0,
            install_count: 0,
            date_added: unix_to_rfc3339(added.or(lastmod)).unwrap_or_default(),
        });
    }

    let mut releases: BTreeMap<String, StatsRelease> = BTreeMap::new();
    let mut stmt = c.prepare(
        "SELECT fr.release_id, fr.vn_id, fr.status, r.title, r.raw_json FROM friend_releases fr
         LEFT JOIN vndb_releases r ON r.id = fr.release_id WHERE fr.friend_id = ?1 ORDER BY fr.release_id",
    )?;
    #[allow(clippy::type_complexity)]
    let rel_rows: Vec<(String, String, i64, Option<String>, Option<String>)> =
        stmt.query_map([id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)))?.collect::<Result<_, _>>()?;
    for (rid, vn, status, title, raw) in rel_rows {
        let gid = game_of.get(&vn).copied();
        let e = releases.entry(rid.clone()).or_insert_with(|| StatsRelease {
            release_id: rid,
            title,
            status,
            store: None,
            store_label: None,
            languages: json_names(raw.as_deref(), "languages"),
            platforms: json_names(raw.as_deref(), "platforms"),
            game_ids: vec![],
        });
        if let Some(g) = gid {
            if !e.game_ids.contains(&g) {
                e.game_ids.push(g);
            }
        }
    }

    let mut tags = vec![];
    let mut stmt = c.prepare(
        "SELECT json_extract(t.value, '$.name'), COALESCE(json_extract(t.value, '$.category'), 'cont'),
                COALESCE(json_extract(t.value, '$.spoiler'), 0), COALESCE(json_extract(t.value, '$.rating'), 0)
         FROM vndb_vns v, json_each(v.raw_json, '$.tags') t WHERE v.id = ?1 AND json_extract(t.value, '$.name') IS NOT NULL",
    )?;
    let mut staff_stmt = c.prepare(
        "SELECT DISTINCT s.id, s.name, vs.role FROM vndb_vn_staff vs JOIN vndb_staff s ON s.id = vs.staff_id
         WHERE vs.vn_id = ?1 AND vs.role IN ('scenario', 'art', 'chardesign')",
    )?;
    let mut staff = vec![];
    for (vn, gid) in &game_of {
        for t in stmt.query_map([vn], |r| {
            Ok(StatsTag { game_id: *gid, name: r.get(0)?, category: r.get(1)?, spoiler: r.get(2)?, rating: r.get(3)? })
        })? {
            tags.push(t?);
        }
        for s in staff_stmt.query_map([vn], |r| Ok(StatsStaff { game_id: *gid, staff_id: r.get(0)?, name: r.get(1)?, role: r.get(2)? }))? {
            staff.push(s?);
        }
    }

    let label_ids = label_names.iter().filter(|(id, _)| **id <= BUILTIN_LABELS).map(|(id, name)| (name.clone(), *id)).collect();
    Ok(StatsData { games, sessions: vec![], releases: releases.into_values().collect(), tags, staff, label_ids, now: now() })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::{games, Db};

    pub fn sample() -> FriendList {
        FriendList {
            labels: vec![(2, "Finished".into()), (7, "Voted".into()), (12, "Favourites".into())],
            entries: vec![
                FriendEntry {
                    vn_id: "v1".into(),
                    title: "Lanterns".into(),
                    vote: Some(90),
                    finished: Some("2025-04-10".into()),
                    labels: vec![2, 7, 12],
                    added: Some(1_700_000_000),
                    releases: vec![("r1".into(), 2)],
                    ..Default::default()
                },
                FriendEntry { vn_id: "v2".into(), title: "Beta".into(), labels: vec![99], ..Default::default() },
            ],
        }
    }

    #[test]
    fn store_replace_list_remove() {
        let db = Db::open_in_memory();
        db.with(|c| {
            let id = upsert(c, "u7", "reader")?;
            assert_eq!(upsert(c, "u7", "renamed")?, id, "same VNDB user: same friend");
            store_list(c, id, &sample())?;
            let f = get(c, id)?;
            assert_eq!((f.username.as_str(), f.entries, f.scored, f.releases), ("renamed", 2, 1, 1));
            assert!(f.fetched_at.is_some());

            set_error(c, id, "offline")?;
            assert_eq!(get(c, id)?.fetch_error.as_deref(), Some("offline"));
            assert_eq!(get(c, id)?.entries, 2, "a failed refresh keeps the cache");

            // A refresh replaces everything; the error is cleared.
            let mut l = sample();
            l.entries.truncate(1);
            l.entries[0].releases.clear();
            store_list(c, id, &l)?;
            let f = get(c, id)?;
            assert_eq!((f.entries, f.releases, f.fetch_error), (1, 0, None));

            remove(c, id)?;
            assert!(list(c)?.is_empty());
            let left: i64 = c.query_row("SELECT (SELECT COUNT(*) FROM friend_entries) + (SELECT COUNT(*) FROM friend_labels)", [], |r| r.get(0))?;
            assert_eq!(left, 0, "cascade");
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn stats_data_uses_the_vn_cache_and_their_labels() {
        let db = Db::open_in_memory();
        db.with(|c| {
            c.execute(
                "INSERT INTO vndb_vns (id, title, length_minutes, olang, rating, released, raw_json, fetched_at) VALUES ('v1', 'Lanterns', 1200, 'ja', 80, '2019-07-11',
                 '{\"developers\":[{\"name\":\"Studio K\"}],\"tags\":[{\"name\":\"Drama\",\"category\":\"cont\",\"spoiler\":0,\"rating\":2.5}]}', datetime('now'))",
                [],
            )?;
            c.execute(
                "INSERT INTO vndb_releases (id, title, minage, raw_json, fetched_at) VALUES ('r1', 'Lanterns EN', 18, '{\"languages\":[{\"lang\":\"en\"}],\"platforms\":[\"win\"]}', 'x')",
                [],
            )?;
            c.execute("INSERT INTO vndb_release_vns (release_id, vn_id, rtype) VALUES ('r1', 'v1', 'complete')", [])?;
            c.execute("INSERT INTO vndb_staff (id, name, raw_json, fetched_at) VALUES ('s1', 'Writer W', '{}', 'x')", [])?;
            c.execute("INSERT INTO vndb_vn_staff (vn_id, staff_id, role) VALUES ('v1', 's1', 'scenario')", [])?;
            let id = upsert(c, "u7", "reader")?;
            store_list(c, id, &sample())?;

            let d = stats_data(c, id)?;
            assert!(d.sessions.is_empty());
            let g = d.games.iter().find(|g| g.vndb_id.as_deref() == Some("v1")).unwrap();
            assert_eq!((g.vote, g.rating, g.length_minutes, g.min_age), (Some(90), Some(80.0), Some(1200), Some(18)));
            assert_eq!(g.developers, ["Studio K"]);
            assert_eq!(g.labels, ["Finished", "Voted", "Favourites"]);
            assert_eq!(g.date_added, "2023-11-14T22:13:20Z");
            let b = d.games.iter().find(|g| g.vndb_id.as_deref() == Some("v2")).unwrap();
            assert_eq!((b.labels.as_slice(), b.rating), (["Label 99".to_string()].as_slice(), None), "uncached VN, unknown label");
            // Built-in labels keep their VNDB meaning; custom ones aren't mapped.
            assert_eq!(d.label_ids.get("Finished"), Some(&2));
            assert_eq!(d.label_ids.get("Favourites"), None);
            let r = &d.releases[0];
            assert_eq!((r.status, r.game_ids.as_slice(), r.platforms.as_slice()), (2, [g.id].as_slice(), ["win".to_string()].as_slice()));
            assert_eq!((d.tags.len(), d.tags[0].game_id), (1, g.id));
            assert_eq!(d.staff[0].name, "Writer W");
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn fetch_lists_only_what_is_missing_or_stale() {
        let db = Db::open_in_memory();
        db.with(|c| {
            let id = upsert(c, "u7", "reader")?;
            let mut l = sample();
            l.entries.push(FriendEntry { vn_id: "v3".into(), title: "Old".into(), ..Default::default() });
            l.entries.push(FriendEntry { vn_id: "v4".into(), title: "Mine, old".into(), ..Default::default() });
            store_list(c, id, &l)?;
            c.execute("INSERT INTO vndb_vns (id, title, raw_json, fetched_at) VALUES ('v1', 'x', '{}', datetime('now'))", [])?;
            c.execute("INSERT INTO vndb_vns (id, title, raw_json, fetched_at) VALUES ('v3', 'x', '{}', '2020-01-01T00:00:00Z')", [])?;
            c.execute("INSERT INTO vndb_vns (id, title, raw_json, fetched_at) VALUES ('v4', 'x', '{}', '2020-01-01T00:00:00Z')", [])?;
            let g = games::create(c, "Mine", None)?;
            c.execute("UPDATE games SET vndb_id = 'v4' WHERE id = ?1", [g])?;
            assert_eq!(vns_to_fetch(c, id, 30)?, ["v2", "v3"]);
            assert_eq!(releases_to_fetch(c, id)?, ["r1"]);
            Ok(())
        })
        .unwrap();
    }
}
