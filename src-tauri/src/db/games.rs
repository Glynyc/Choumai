use rusqlite::{named_params, params, Connection, OptionalExtension, Row};
use serde::{Deserialize, Serialize};

use super::installs::{self, InstallInfo};
use super::vndb_read::{self, ImageRef, VnExtras};
use crate::error::{AppError, AppResult};
use crate::util::now;

#[derive(Debug, Clone, Copy, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum SortKey {
    #[default]
    Name,
    LastPlayed,
    Playtime,
    ReleaseDate,
}

#[derive(Debug, Clone, Copy, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum InstallStatus {
    #[default]
    All,
    Installed,
    NotInstalled,
}

/// Ownership statuses set on any release of a game's VN (or linked to one of its installs).
const GAME_STATUSES: &str = "SELECT o.status FROM release_ownership o WHERE o.status IS NOT NULL AND o.release_id IN (
       SELECT rv.release_id FROM vndb_release_vns rv WHERE rv.vn_id = base.vndb_id
       UNION SELECT i.release_id FROM installs i WHERE i.game_id = base.id AND i.release_id IS NOT NULL)";

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ListQuery {
    #[serde(default)]
    pub search: String,
    pub sort: SortKey,
    pub asc: bool,
    /// Games must carry all of these labels.
    #[serde(default)]
    pub labels: Vec<String>,
    #[serde(default)]
    pub install_status: InstallStatus,
    /// VNDB rlist statuses (0–4, or -1 = "not on my list"); a game matches if any
    /// of its releases has one of them. Empty = no ownership filter.
    #[serde(default)]
    pub ownership: Vec<i64>,
    /// Games must have all of these VNDB tags…
    #[serde(default)]
    pub tags_include: Vec<String>,
    /// …and none of these.
    #[serde(default)]
    pub tags_exclude: Vec<String>,
    /// Tags with a higher spoiler level don't count (so filters can't reveal spoilers).
    #[serde(default)]
    pub max_spoiler: i64,
    /// Only these games (My Stats click-through: "games from store X", "released in 2019"…).
    #[serde(default)]
    pub game_ids: Option<Vec<i64>>,
    /// Leave out games with the Blacklist label (the frontend decides: setting, temporary
    /// "show", or the Blacklist label ticked in the filter).
    #[serde(default)]
    pub hide_blacklisted: bool,
}

/// A VNDB tag across the library, for the tag filter.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LibraryTag {
    pub name: String,
    pub category: String,
    /// Library games with this tag.
    pub count: i64,
}

/// Games carrying the VNDB "Blacklist" label (VNDB label 6, or a local label of that name).
pub const BLACKLISTED: &str = "SELECT gl.game_id FROM game_labels gl JOIN labels l ON l.id = gl.label_id
     WHERE l.vndb_label_id = 6 OR l.name = 'Blacklist' COLLATE NOCASE";

/// The blacklist label's local name (if any) and how many games carry it.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BlacklistInfo {
    pub label: Option<String>,
    pub count: i64,
}

pub fn blacklist_info(conn: &Connection) -> AppResult<BlacklistInfo> {
    let label = conn
        .query_row(
            "SELECT name FROM labels WHERE vndb_label_id = 6 OR name = 'Blacklist' COLLATE NOCASE ORDER BY vndb_label_id IS NULL LIMIT 1",
            [],
            |r| r.get(0),
        )
        .optional()?;
    let count = conn.query_row(&format!("SELECT COUNT(DISTINCT game_id) FROM ({BLACKLISTED})"), [], |r| r.get(0))?;
    Ok(BlacklistInfo { label, count })
}

/// Tags of a game's VN that are visible at `:max_spoiler` (a subquery over the cached raw JSON).
const GAME_TAGS: &str = "SELECT json_extract(t.value, '$.name') FROM vndb_vns v, json_each(v.raw_json, '$.tags') t
     WHERE v.id = base.vndb_id AND COALESCE(json_extract(t.value, '$.spoiler'), 0) <= :max_spoiler";

pub fn library_tags(conn: &Connection, max_spoiler: i64, include_ero: bool, hide_blacklisted: bool) -> AppResult<Vec<LibraryTag>> {
    let mut stmt = conn.prepare(&format!(
        "SELECT json_extract(t.value, '$.name') AS name, COALESCE(json_extract(t.value, '$.category'), 'cont') AS cat,
                COUNT(DISTINCT g.id)
         FROM games g JOIN vndb_vns v ON v.id = g.vndb_id, json_each(v.raw_json, '$.tags') t
         WHERE COALESCE(json_extract(t.value, '$.spoiler'), 0) <= ?1 AND (?2 OR cat != 'ero') AND name IS NOT NULL
           AND NOT (?3 AND g.id IN ({BLACKLISTED}))
         GROUP BY name ORDER BY COUNT(DISTINCT g.id) DESC, name COLLATE NOCASE"
    ))?;
    let rows = stmt.query_map(params![max_spoiler, include_ero, hide_blacklisted], |r| Ok(LibraryTag { name: r.get(0)?, category: r.get(1)?, count: r.get(2)? }))?;
    Ok(rows.collect::<Result<_, _>>()?)
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GameSummary {
    pub id: i64,
    pub title: String,
    pub original_title: Option<String>,
    pub vndb_id: Option<String>,
    pub developer: Option<String>,
    pub release_date: Option<String>,
    pub rating: Option<f64>,
    pub labels: Vec<String>,
    /// Active (not archived) installs.
    pub install_count: i64,
    /// Summed over all installs, archived ones included.
    pub playtime_s: i64,
    pub last_played: Option<String>,
    pub play_count: i64,
    pub date_added: String,
    /// Cached VNDB cover (with NSFW flags), if matched and fetched.
    pub cover: Option<ImageRef>,
    /// Age rating (VNDB `minage`): the owned releases' highest if known, else all releases'.
    pub min_age: Option<i64>,
    /// Route checklist (Phase 7): routes ticked off / all routes.
    pub routes_done: i64,
    pub routes_total: i64,
    /// Active installs whose launcher isn't found on this computer (Phase 6). When it equals
    /// `install_count`, the game can't start: the grid shows "Missing".
    pub missing_installs: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GameDetail {
    #[serde(flatten)]
    pub summary: GameSummary,
    pub notes: String,
    /// My score ×10 like VNDB's vote (10–100: 7.5 = 75), or none.
    pub vote: Option<i64>,
    /// Start / finish dates, `YYYY-MM-DD` (VNDB ulist `started` / `finished`).
    pub started: Option<String>,
    pub finished: Option<String>,
    pub length_minutes: Option<i64>,
    /// VNDB original language code, e.g. `ja`.
    pub olang: Option<String>,
    /// Description (safe HTML), tags with spoiler levels, developers, staff; empty when unmatched.
    #[serde(flatten)]
    pub vndb: VnExtras,
    pub default_install_id: Option<i64>,
    pub last_install_id: Option<i64>,
    /// Install the Launching selector starts on (default → last picked → first added).
    pub selected_install_id: Option<i64>,
    /// Active installs first, then archived ones.
    pub installs: Vec<InstallInfo>,
    /// Platforms of the releases I own (Obtained, Pending or On loan): the info
    /// bar's fallback when the game has no installs.
    pub owned_platforms: Vec<String>,
    /// Languages of the releases I own: the info bar's Language fallback, the same way.
    pub owned_languages: Vec<String>,
    /// Platforms of all this VN's releases (patches left out): the Platform fallback when
    /// nothing is owned either, like Language falls back to the original language.
    pub vn_platforms: Vec<String>,
    /// Counted playtime and sessions that belong to no install (manual sessions entered
    /// without one): the per-install breakdown's "No install" row.
    pub unassigned_playtime_s: i64,
    pub unassigned_play_count: i64,
}

/// Distinct platforms of this VN's owned releases, most common first.
pub fn owned_platforms(conn: &Connection, vndb_id: &str) -> AppResult<Vec<String>> {
    let mut stmt = conn.prepare(
        "SELECT p.value FROM vndb_release_vns rv
           JOIN vndb_releases r ON r.id = rv.release_id
           JOIN release_ownership o ON o.release_id = r.id AND o.status IN (1, 2, 3),
           json_each(r.raw_json, '$.platforms') p
         WHERE rv.vn_id = ?1 GROUP BY p.value ORDER BY COUNT(*) DESC, MIN(r.released), p.value",
    )?;
    let rows = stmt.query_map([vndb_id], |r| r.get(0))?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// Distinct platforms of all this VN's cached releases except patches, most common first.
/// VNDB's own VN platforms are the same union of its releases' platforms.
pub fn vn_platforms(conn: &Connection, vndb_id: &str) -> AppResult<Vec<String>> {
    let mut stmt = conn.prepare(
        "SELECT p.value FROM vndb_release_vns rv
           JOIN vndb_releases r ON r.id = rv.release_id,
           json_each(r.raw_json, '$.platforms') p
         WHERE rv.vn_id = ?1 AND COALESCE(json_extract(r.raw_json, '$.patch'), 0) = 0
         GROUP BY p.value ORDER BY COUNT(*) DESC, MIN(r.released), p.value",
    )?;
    let rows = stmt.query_map([vndb_id], |r| r.get(0))?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// The info bar's languages for a VN without installs, from the releases I own (Obtained,
/// Pending or On loan). Multi-language releases list many languages (a Steam release can
/// have 14, the original Japanese among them), so this picks, in order:
/// 1. owned languages that are in my languages (`my_languages`, default `en`), in that order;
/// 2. else the owned releases' main languages (VNDB's `main` flag);
/// 3. else every owned language.
///
/// Each step's list is most common first. Empty when nothing is owned.
pub fn owned_languages(conn: &Connection, vndb_id: &str) -> AppResult<Vec<String>> {
    let mut stmt = conn.prepare(
        "SELECT json_extract(l.value, '$.lang') AS lang,
                MAX(COALESCE(json_extract(l.value, '$.main'), 0)) AS main
           FROM vndb_release_vns rv
           JOIN vndb_releases r ON r.id = rv.release_id
           JOIN release_ownership o ON o.release_id = r.id AND o.status IN (1, 2, 3),
           json_each(r.raw_json, '$.languages') l
         WHERE rv.vn_id = ?1 AND lang IS NOT NULL
         GROUP BY lang ORDER BY COUNT(*) DESC, MIN(r.released), lang",
    )?;
    let owned: Vec<(String, bool)> = stmt
        .query_map([vndb_id], |r| Ok((r.get(0)?, r.get::<_, i64>(1)? != 0)))?
        .collect::<Result<_, _>>()?;
    let mine = crate::db::settings::all(conn)?.remove("my_languages").unwrap_or_else(|| "en".into());
    let preferred: Vec<String> = mine
        .split(',')
        .map(str::trim)
        .filter(|m| owned.iter().any(|(l, _)| l == m))
        .map(String::from)
        .collect();
    if !preferred.is_empty() {
        return Ok(preferred);
    }
    let main: Vec<String> = owned.iter().filter(|(_, m)| *m).map(|(l, _)| l.clone()).collect();
    Ok(if main.is_empty() { owned.into_iter().map(|(l, _)| l).collect() } else { main })
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GameUpdate {
    pub title: String,
    pub original_title: Option<String>,
    #[serde(default)]
    pub notes: String,
}

/// Playtime only counts sessions that really ran (`failed` and `running` are excluded).
/// Manual sessions (schema v8) are `ok` and count like tracked ones.
const SUMMARY_SQL: &str = "
WITH play AS (
  SELECT s.game_id, SUM(s.duration_s) AS playtime_s, MAX(s.started_at) AS last_played, COUNT(*) AS play_count
  FROM sessions s
  WHERE s.status IN ('ok', 'recovered')
  GROUP BY s.game_id
), base AS (
  SELECT g.id, g.title, g.original_title, g.vndb_id, g.date_added,
         v.released AS release_date, v.rating,
         json_extract(v.raw_json, '$.developers[0].name') AS developer,
         (SELECT COUNT(*) FROM installs i WHERE i.game_id = g.id AND i.archived = 0) AS install_count,
         COALESCE(p.playtime_s, 0) AS playtime_s, p.last_played, COALESCE(p.play_count, 0) AS play_count,
         (SELECT json_group_array(l.name) FROM game_labels gl JOIN labels l ON l.id = gl.label_id
           WHERE gl.game_id = g.id) AS labels_json,
         img.id AS cover_id, img.url AS cover_url, img.local_path AS cover_path,
         img.sexual AS cover_sexual, img.violence AS cover_violence, img.download_error AS cover_error,
         -- Age rating: the owned releases' (Pending/Obtained/On loan) highest minimum age if
         -- known, else the highest of all the VN's releases.
         (SELECT COALESCE(MAX(CASE WHEN o.release_id IS NOT NULL THEN r.minage END), MAX(r.minage))
            FROM vndb_release_vns rv JOIN vndb_releases r ON r.id = rv.release_id
            LEFT JOIN release_ownership o ON o.release_id = r.id AND o.status IN (1, 2, 3)
           WHERE rv.vn_id = g.vndb_id) AS min_age,
         (SELECT COUNT(*) FROM routes ro WHERE ro.game_id = g.id AND ro.done = 1) AS routes_done,
         (SELECT COUNT(*) FROM routes ro WHERE ro.game_id = g.id) AS routes_total,
         (SELECT json_group_array(i.exe_path) FROM installs i WHERE i.game_id = g.id AND i.archived = 0 AND i.steam_app_id IS NULL) AS exe_paths
  FROM games g
  LEFT JOIN vndb_vns v ON v.id = g.vndb_id
  LEFT JOIN vndb_images img ON img.id = v.image_id
  LEFT JOIN play p ON p.game_id = g.id
)
SELECT id, title, original_title, vndb_id, developer, release_date, rating, labels_json,
       install_count, playtime_s, last_played, play_count, date_added,
       cover_id, cover_url, cover_path, cover_sexual, cover_violence, cover_error, min_age,
       routes_done, routes_total, exe_paths
FROM base";

fn summary_from_row(r: &Row) -> rusqlite::Result<GameSummary> {
    let labels_json: Option<String> = r.get(7)?;
    let mut labels: Vec<String> = labels_json.and_then(|j| serde_json::from_str(&j).ok()).unwrap_or_default();
    labels.sort_by_key(|l| l.to_lowercase());
    Ok(GameSummary {
        id: r.get(0)?,
        title: r.get(1)?,
        original_title: r.get(2)?,
        vndb_id: r.get(3)?,
        developer: r.get(4)?,
        release_date: r.get(5)?,
        rating: r.get(6)?,
        labels,
        install_count: r.get(8)?,
        playtime_s: r.get(9)?,
        last_played: r.get(10)?,
        play_count: r.get(11)?,
        date_added: r.get(12)?,
        cover: match r.get::<_, Option<String>>(13)? {
            Some(id) => Some(ImageRef {
                id,
                url: r.get(14)?,
                local_path: r.get(15)?,
                sexual: r.get(16)?,
                violence: r.get(17)?,
                error: r.get(18)?,
            }),
            None => None,
        },
        min_age: r.get(19)?,
        routes_done: r.get(20)?,
        routes_total: r.get(21)?,
        missing_installs: {
            let paths: Vec<String> = r.get::<_, Option<String>>(22)?.and_then(|j| serde_json::from_str(&j).ok()).unwrap_or_default();
            paths.iter().filter(|p| !std::path::Path::new(p).is_file()).count() as i64
        },
    })
}

fn escape_like(s: &str) -> String {
    s.replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_")
}

pub fn list(conn: &Connection, q: &ListQuery) -> AppResult<Vec<GameSummary>> {
    let dir = if q.asc { "ASC" } else { "DESC" };
    // Column names are fixed per SortKey, never user text.
    let order = match q.sort {
        SortKey::Name => format!("title COLLATE NOCASE {dir}, id"),
        SortKey::LastPlayed => format!("last_played IS NULL, last_played {dir}, title COLLATE NOCASE"),
        SortKey::Playtime => format!("playtime_s {dir}, title COLLATE NOCASE"),
        SortKey::ReleaseDate => format!("release_date IS NULL, release_date {dir}, title COLLATE NOCASE"),
    };
    let sql = format!(
        "{SUMMARY_SQL}
         WHERE (:search = '' OR title LIKE :pat ESCAPE '\\' OR original_title LIKE :pat ESCAPE '\\'
                OR developer LIKE :pat ESCAPE '\\')
           AND (:install_status = 0 OR (:install_status = 1 AND install_count > 0) OR (:install_status = 2 AND install_count = 0))
           AND (json_array_length(:own) = 0 OR EXISTS (SELECT 1 FROM json_each(:own) f
                 WHERE (f.value = -1 AND NOT EXISTS ({GAME_STATUSES})) OR f.value IN ({GAME_STATUSES})))
           AND (SELECT COUNT(*) FROM json_each(:labels) f
                 WHERE f.value IN (SELECT value FROM json_each(base.labels_json))) = json_array_length(:labels)
           AND NOT EXISTS (SELECT 1 FROM json_each(:tags_inc) f WHERE f.value NOT IN ({GAME_TAGS}))
           AND NOT EXISTS (SELECT 1 FROM json_each(:tags_exc) f WHERE f.value IN ({GAME_TAGS}))
           AND (:ids IS NULL OR id IN (SELECT value FROM json_each(:ids)))
           AND NOT (:hide_bl AND id IN ({BLACKLISTED}))
         ORDER BY {order}"
    );
    let search = q.search.trim();
    let pat = format!("%{}%", escape_like(search));
    let labels = serde_json::to_string(&q.labels)?;
    let tags_inc = serde_json::to_string(&q.tags_include)?;
    let tags_exc = serde_json::to_string(&q.tags_exclude)?;
    let own = serde_json::to_string(&q.ownership)?;
    let ids = q.game_ids.as_ref().map(serde_json::to_string).transpose()?;
    let install_status = match q.install_status {
        InstallStatus::All => 0,
        InstallStatus::Installed => 1,
        InstallStatus::NotInstalled => 2,
    };
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map(
        named_params! {
            ":search": search, ":pat": pat, ":install_status": install_status, ":own": own, ":labels": labels,
            ":tags_inc": tags_inc, ":tags_exc": tags_exc, ":max_spoiler": q.max_spoiler, ":ids": ids, ":hide_bl": q.hide_blacklisted,
        },
        summary_from_row,
    )?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// A game in "Continue playing": the summary plus the install Resume launches.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RecentGame {
    #[serde(flatten)]
    pub summary: GameSummary,
    /// The last-used install (`last_install_id`) if it's still active, else the one the
    /// Launching selector would start on. None: no active installs.
    pub resume_install_id: Option<i64>,
    pub resume_install_name: Option<String>,
}

/// The most recently played games (newest first), for "Continue playing".
pub fn recent(conn: &Connection, limit: i64, hide_blacklisted: bool) -> AppResult<Vec<RecentGame>> {
    let mut stmt = conn.prepare(&format!(
        "{SUMMARY_SQL} WHERE last_played IS NOT NULL AND NOT (?2 AND id IN ({BLACKLISTED}))
         ORDER BY last_played DESC, id LIMIT ?1"
    ))?;
    let games: Vec<GameSummary> = stmt.query_map(params![limit.clamp(1, 50), hide_blacklisted], summary_from_row)?.collect::<Result<_, _>>()?;
    games
        .into_iter()
        .map(|summary| {
            let (default, last): (Option<i64>, Option<i64>) =
                conn.query_row("SELECT default_install_id, last_install_id FROM games WHERE id = ?1", [summary.id], |r| {
                    Ok((r.get(0)?, r.get(1)?))
                })?;
            let installs = installs::list_for_game(conn, summary.id)?;
            let active = |id: i64| installs.iter().any(|i| i.id == id && !i.archived);
            let resume = last.filter(|&id| active(id)).or_else(|| installs::select_initial(default, last, &installs));
            let resume_install_name = resume.and_then(|id| installs.iter().find(|i| i.id == id)).map(|i| i.name.clone());
            Ok(RecentGame { summary, resume_install_id: resume, resume_install_name })
        })
        .collect()
}

pub fn summary(conn: &Connection, id: i64) -> AppResult<GameSummary> {
    conn.query_row(&format!("{SUMMARY_SQL} WHERE id = ?1"), [id], summary_from_row)
        .optional()?
        .ok_or_else(|| AppError::msg(format!("Game {id} not found")))
}

pub fn detail(conn: &Connection, id: i64) -> AppResult<GameDetail> {
    let summary = summary(conn, id)?;
    #[allow(clippy::type_complexity)]
    let (notes, default_install_id, last_install_id, vote, started, finished): (
        String,
        Option<i64>,
        Option<i64>,
        Option<i64>,
        Option<String>,
        Option<String>,
    ) = conn.query_row(
        "SELECT notes, default_install_id, last_install_id, vote, started, finished FROM games WHERE id = ?1",
        [id],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?)),
    )?;
    let (length_minutes, olang): (Option<i64>, Option<String>) = match &summary.vndb_id {
        Some(v) => conn
            .query_row("SELECT length_minutes, olang FROM vndb_vns WHERE id = ?1", [v], |r| Ok((r.get(0)?, r.get(1)?)))
            .optional()?
            .unwrap_or((None, None)),
        None => (None, None),
    };
    let vndb = match &summary.vndb_id {
        Some(v) => vndb_read::vn_extras(conn, v)?,
        None => VnExtras::default(),
    };

    let (owned_platforms, owned_languages, vn_platforms) = match &summary.vndb_id {
        Some(v) => (owned_platforms(conn, v)?, owned_languages(conn, v)?, vn_platforms(conn, v)?),
        None => (vec![], vec![], vec![]),
    };
    let installs = installs::list_for_game(conn, id)?;
    let selected_install_id = installs::select_initial(default_install_id, last_install_id, &installs);
    let (unassigned_playtime_s, unassigned_play_count) = super::sessions::unassigned_playtime(conn, id)?;
    Ok(GameDetail {
        unassigned_playtime_s,
        unassigned_play_count,
        summary,
        notes,
        vote,
        started,
        finished,
        length_minutes,
        olang,
        vndb,
        default_install_id,
        last_install_id,
        selected_install_id,
        installs,
        owned_platforms,
        owned_languages,
        vn_platforms,
    })
}

pub fn create(conn: &Connection, title: &str, original_title: Option<&str>) -> AppResult<i64> {
    let title = title.trim();
    if title.is_empty() {
        return Err(AppError::msg("A game needs a title"));
    }
    let ts = now();
    conn.execute(
        "INSERT INTO games (title, original_title, date_added, local_modified_at) VALUES (?1, ?2, ?3, ?3)",
        params![title, original_title, ts],
    )?;
    Ok(conn.last_insert_rowid())
}

/// My score and start/finish dates (the VNDB ulist fields), edited in the modal.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ListFields {
    /// 10–100 (VNDB's vote scale), or none.
    pub vote: Option<i64>,
    pub started: Option<String>,
    pub finished: Option<String>,
}

/// `YYYY-MM-DD`, a real date; empty = none.
pub fn clean_date(d: Option<&str>) -> AppResult<Option<String>> {
    match d.map(str::trim).filter(|s| !s.is_empty()) {
        None => Ok(None),
        Some(s) => chrono::NaiveDate::parse_from_str(s, "%Y-%m-%d")
            .ok()
            .filter(|_| s.len() == 10)
            .map(|_| Some(s.to_owned()))
            .ok_or_else(|| AppError::msg(format!("“{s}” isn't a date (YYYY-MM-DD)"))),
    }
}

pub fn valid_vote(v: Option<i64>) -> AppResult<Option<i64>> {
    match v {
        Some(v) if !(10..=100).contains(&v) => Err(AppError::msg("My score must be between 1 and 10")),
        v => Ok(v),
    }
}

pub fn set_list_fields(conn: &Connection, id: i64, f: &ListFields) -> AppResult<()> {
    let vote = valid_vote(f.vote)?;
    let started = clean_date(f.started.as_deref())?;
    let finished = clean_date(f.finished.as_deref())?;
    let n = conn.execute(
        "UPDATE games SET vote = ?2, started = ?3, finished = ?4, local_modified_at = ?5 WHERE id = ?1",
        params![id, vote, started, finished, now()],
    )?;
    if n == 0 {
        return Err(AppError::msg(format!("Game {id} not found")));
    }
    super::labels::sync_voted(conn, id, vote.is_some())
}

/// A VN from "Add from VNDB…": the library game it is (now) in.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AddedVn {
    pub vn_id: String,
    pub game_id: i64,
    pub title: String,
    /// Already in the library: nothing was changed.
    pub existed: bool,
}

/// Which of these VNDB IDs are already library games.
pub fn in_library(conn: &Connection, vn_ids: &[String]) -> AppResult<Vec<String>> {
    let mut stmt = conn.prepare("SELECT 1 FROM games WHERE vndb_id = ?1")?;
    let mut out = vec![];
    for id in vn_ids {
        if stmt.exists([id])? {
            out.push(id.clone());
        }
    }
    Ok(out)
}

/// Creates a game with no installs for each (vn_id, title, alttitle) not yet in
/// the library, with `labels`. VNs already in the library are returned as they are.
pub fn add_from_vndb(
    conn: &Connection,
    vns: &[(String, Option<String>, Option<String>)],
    labels: &[String],
) -> AppResult<Vec<AddedVn>> {
    let mut out: Vec<AddedVn> = vec![];
    for (vn_id, title, alttitle) in vns {
        if out.iter().any(|a| &a.vn_id == vn_id) {
            continue;
        }
        let existing: Option<(i64, String)> = conn
            .query_row("SELECT id, title FROM games WHERE vndb_id = ?1", [vn_id], |r| Ok((r.get(0)?, r.get(1)?)))
            .optional()?;
        if let Some((game_id, title)) = existing {
            out.push(AddedVn { vn_id: vn_id.clone(), game_id, title, existed: true });
            continue;
        }
        let title = title.as_deref().map(str::trim).filter(|t| !t.is_empty()).unwrap_or(vn_id);
        let alt = alttitle.as_deref().map(str::trim).filter(|t| !t.is_empty());
        let game_id = create(conn, title, alt)?;
        conn.execute("UPDATE games SET vndb_id = ?2 WHERE id = ?1", params![game_id, vn_id])?;
        if !labels.is_empty() {
            super::labels::set_for_game_in(conn, game_id, labels)?;
        }
        out.push(AddedVn { vn_id: vn_id.clone(), game_id, title: title.to_owned(), existed: false });
    }
    Ok(out)
}

pub fn update(conn: &Connection, id: i64, u: &GameUpdate) -> AppResult<()> {
    let title = u.title.trim();
    if title.is_empty() {
        return Err(AppError::msg("A game needs a title"));
    }
    let original = u.original_title.as_deref().map(str::trim).filter(|s| !s.is_empty());
    let n = conn.execute(
        "UPDATE games SET title = ?2, original_title = ?3, notes = ?4, local_modified_at = ?5 WHERE id = ?1",
        params![id, title, original, u.notes, now()],
    )?;
    if n == 0 {
        return Err(AppError::msg(format!("Game {id} not found")));
    }
    Ok(())
}

/// Deletes the game with all its installs and play history.
pub fn delete(conn: &Connection, id: i64) -> AppResult<()> {
    conn.execute("DELETE FROM games WHERE id = ?1", [id])?;
    super::labels::prune_unused(conn)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::installs::NewInstall;
    use crate::db::{labels, routes, Db};

    fn add_session(c: &Connection, install: i64, started: &str, secs: i64, status: &str) {
        c.execute(
            "INSERT INTO sessions (game_id, install_id, started_at, last_heartbeat, ended_at, duration_s, status)
             VALUES ((SELECT game_id FROM installs WHERE id = ?1), ?1, ?2, ?2, ?2, ?3, ?4)",
            params![install, started, secs, status],
        )
        .unwrap();
    }

    fn q(sort: SortKey, asc: bool) -> ListQuery {
        ListQuery { sort, asc, ..Default::default() }
    }

    #[test]
    fn blacklisted_games_can_be_hidden_from_list_and_tags() {
        let db = Db::open_in_memory();
        db.with(|c| {
            let mut ids = vec![];
            for (n, vn) in [("A", "v1"), ("B", "v2")] {
                let id = create(c, n, None)?;
                c.execute("UPDATE games SET vndb_id = ?2 WHERE id = ?1", params![id, vn])?;
                c.execute(
                    "INSERT INTO vndb_vns (id, title, raw_json, fetched_at) VALUES (?1, ?1, ?2, 'x')",
                    params![vn, format!(r#"{{"tags":[{{"name":"T{n}","spoiler":0,"category":"cont"}}]}}"#)],
                )?;
                ids.push(id);
            }
            assert_eq!(blacklist_info(c)?, BlacklistInfo { label: None, count: 0 });
            c.execute("INSERT INTO labels (name, vndb_label_id) VALUES ('Blacklist', 6)", [])?;
            crate::db::labels::set_for_game_in(c, ids[1], &["Blacklist".to_string()])?;
            assert_eq!(blacklist_info(c)?, BlacklistInfo { label: Some("Blacklist".into()), count: 1 });
            let hidden = list(c, &ListQuery { hide_blacklisted: true, ..Default::default() })?;
            assert_eq!(hidden.iter().map(|g| g.id).collect::<Vec<_>>(), [ids[0]]);
            assert_eq!(list(c, &ListQuery::default())?.len(), 2, "shown when not hiding");
            let tags: Vec<String> = library_tags(c, 0, true, true)?.into_iter().map(|t| t.name).collect();
            assert_eq!(tags, ["TA"]);
            assert_eq!(library_tags(c, 0, true, false)?.len(), 2);
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn age_rating_prefers_owned_releases() {
        let db = Db::open_in_memory();
        db.with(|c| {
            let id = create(c, "G", None)?;
            c.execute("UPDATE games SET vndb_id = 'v1' WHERE id = ?1", [id])?;
            assert_eq!(summary(c, id)?.min_age, None, "no releases cached");
            for (rid, age) in [("r1", Some(18)), ("r2", Some(12)), ("r3", None)] {
                c.execute(
                    "INSERT INTO vndb_releases (id, title, minage, raw_json, fetched_at) VALUES (?1, ?1, ?2, '{}', 'x')",
                    params![rid, age],
                )?;
                c.execute("INSERT INTO vndb_release_vns (release_id, vn_id, rtype) VALUES (?1, 'v1', 'complete')", [rid])?;
            }
            assert_eq!(summary(c, id)?.min_age, Some(18), "highest of all releases");
            c.execute("INSERT INTO release_ownership (release_id, status, local_modified_at) VALUES ('r2', 2, 'x')", [])?;
            assert_eq!(summary(c, id)?.min_age, Some(12), "the owned (all-ages) release wins");
            c.execute("UPDATE release_ownership SET release_id = 'r3'", [])?;
            assert_eq!(summary(c, id)?.min_age, Some(18), "owned release with unknown age: all releases");
            c.execute("UPDATE release_ownership SET status = 4", [])?;
            assert_eq!(summary(c, id)?.min_age, Some(18), "Deleted doesn't count as owned");
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn score_and_dates_are_validated() {
        let db = Db::open_in_memory();
        db.with(|c| {
            let id = create(c, "G", None)?;
            set_list_fields(c, id, &ListFields { vote: Some(75), started: Some("2026-01-02".into()), finished: Some(" ".into()) })?;
            let d = detail(c, id)?;
            assert_eq!((d.vote, d.started.as_deref(), d.finished.as_deref()), (Some(75), Some("2026-01-02"), None));
            assert!(set_list_fields(c, id, &ListFields { vote: Some(5), ..Default::default() }).is_err());
            assert!(set_list_fields(c, id, &ListFields { vote: Some(101), ..Default::default() }).is_err());
            assert!(set_list_fields(c, id, &ListFields { started: Some("2026-02-30".into()), ..Default::default() }).is_err());
            assert!(set_list_fields(c, id, &ListFields { started: Some("2026-2-3".into()), ..Default::default() }).is_err());
            set_list_fields(c, id, &ListFields::default())?;
            assert_eq!(detail(c, id)?.vote, None, "clearing works");

            // VNDB's "Voted" label follows the score and can't be set by hand.
            c.execute("INSERT INTO labels (name, vndb_label_id) VALUES ('Voted', 7)", [])?;
            set_list_fields(c, id, &ListFields { vote: Some(80), ..Default::default() })?;
            assert_eq!(detail(c, id)?.summary.labels, ["Voted"]);
            labels::set_for_game_in(c, id, &["Backlog".to_string()])?;
            let mut l = detail(c, id)?.summary.labels;
            l.sort();
            assert_eq!(l, ["Backlog", "Voted"], "removing Voted by hand is ignored");
            set_list_fields(c, id, &ListFields::default())?;
            labels::set_for_game_in(c, id, &["Voted".to_string()])?;
            assert!(detail(c, id)?.summary.labels.is_empty(), "adding Voted by hand is ignored");
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn add_from_vndb_creates_not_installed_games_and_skips_existing() {
        let db = Db::open_in_memory();
        db.with(|c| {
            let old = create(c, "Already Here", None)?;
            c.execute("UPDATE games SET vndb_id = 'v5' WHERE id = ?1", [old])?;
            let vns = vec![
                ("v5".to_string(), Some("Ignored".to_string()), None),
                ("v7".to_string(), Some("New One".to_string()), Some("新しい".to_string())),
                ("v7".to_string(), Some("Dup".to_string()), None),
                ("v9".to_string(), None, None),
            ];
            let out = add_from_vndb(c, &vns, &["Wishlist".to_string()])?;
            assert_eq!(out.len(), 3);
            assert_eq!(out[0], AddedVn { vn_id: "v5".into(), game_id: old, title: "Already Here".into(), existed: true });
            assert!(!out[1].existed && out[1].title == "New One");
            assert_eq!(out[2].title, "v9", "no title: the ID until the VNDB fetch");

            let d = detail(c, out[1].game_id)?;
            assert_eq!(d.summary.vndb_id.as_deref(), Some("v7"));
            assert_eq!(d.summary.original_title.as_deref(), Some("新しい"));
            assert!(d.installs.is_empty(), "Not installed");
            assert_eq!(d.summary.labels, ["Wishlist"]);
            assert!(detail(c, old)?.summary.labels.is_empty(), "existing entries are left alone");
            assert_eq!(in_library(c, &["v5".into(), "v7".into(), "v8".into()])?, ["v5", "v7"]);
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn tag_filters_include_exclude_and_respect_spoilers() {
        let db = Db::open_in_memory();
        db.with(|c| {
            for (id, vn, tags) in [
                (1, "v1", r#"[{"name":"Romance","spoiler":0,"category":"cont"},{"name":"Twist","spoiler":2,"category":"cont"}]"#),
                (2, "v2", r#"[{"name":"Romance","spoiler":0,"category":"cont"},{"name":"Sexual Content","spoiler":0,"category":"ero"}]"#),
                (3, "v3", r#"[{"name":"Horror","spoiler":0,"category":"cont"}]"#),
            ] {
                c.execute(
                    "INSERT INTO games (id, title, vndb_id, date_added, local_modified_at) VALUES (?1, ?2, ?3, 'x', 'x')",
                    params![id, format!("G{id}"), vn],
                )?;
                c.execute(
                    "INSERT INTO vndb_vns (id, title, raw_json, fetched_at) VALUES (?1, ?1, ?2, 'x')",
                    params![vn, format!(r#"{{"tags":{tags}}}"#)],
                )?;
            }
            Ok(())
        })
        .unwrap();
        let ids = |q: ListQuery| db.with(|c| list(c, &q)).unwrap().into_iter().map(|g| g.id).collect::<Vec<_>>();
        let base = q(SortKey::Name, true);
        assert_eq!(ids(ListQuery { tags_include: vec!["Romance".into()], ..base.clone() }), vec![1, 2]);
        assert_eq!(ids(ListQuery { tags_exclude: vec!["Romance".into()], ..base.clone() }), vec![3]);
        assert_eq!(
            ids(ListQuery { tags_include: vec!["Romance".into()], tags_exclude: vec!["Sexual Content".into()], ..base.clone() }),
            vec![1]
        );
        // A spoiler tag can't be used to find games until spoilers are shown.
        assert!(ids(ListQuery { tags_include: vec!["Twist".into()], ..base.clone() }).is_empty());
        assert_eq!(ids(ListQuery { tags_include: vec!["Twist".into()], max_spoiler: 2, ..base.clone() }), vec![1]);

        let tags = db.with(|c| library_tags(c, 0, false, false)).unwrap();
        assert_eq!(tags.iter().map(|t| (t.name.as_str(), t.count)).collect::<Vec<_>>(), [("Romance", 2), ("Horror", 1)]);
        assert!(db.with(|c| library_tags(c, 0, true, false)).unwrap().iter().any(|t| t.category == "ero"));
    }

    fn setup() -> (Db, i64, i64, i64) {
        let db = Db::open_in_memory();
        let ids = db
            .with(|c| {
                let a = create(c, "Alpha", Some("アルファ"))?;
                let b = create(c, "beta", None)?;
                let z = create(c, "Zeta 100%", None)?;
                let a1 = installs::add(c, a, &NewInstall { exe_path: "/g/a/a.exe".into(), name: None })?;
                let a2 = installs::add(c, a, &NewInstall { exe_path: "/g/a2/a.exe".into(), name: None })?;
                let b1 = installs::add(c, b, &NewInstall { exe_path: "/g/b/b.exe".into(), name: None })?;
                add_session(c, a1, "2026-01-01T10:00:00Z", 600, "ok");
                add_session(c, a2, "2026-02-01T10:00:00Z", 300, "recovered");
                add_session(c, a2, "2026-03-01T10:00:00Z", 999, "failed");
                add_session(c, b1, "2026-01-15T10:00:00Z", 60, "ok");
                labels::set_for_game(c, a, &["Finished".into(), "Favourites".into()])?;
                labels::set_for_game(c, b, &["Finished".into()])?;
                installs::archive(c, a2)?;
                Ok((a, b, z))
            })
            .unwrap();
        (db, ids.0, ids.1, ids.2)
    }

    #[test]
    fn totals_include_archived_installs_and_skip_failed_sessions() {
        let (db, a, _, z) = setup();
        let s = db.with(|c| summary(c, a)).unwrap();
        assert_eq!(s.playtime_s, 900);
        assert_eq!(s.play_count, 2);
        assert_eq!(s.last_played.as_deref(), Some("2026-02-01T10:00:00Z"));
        assert_eq!(s.install_count, 1, "archived install not counted as active");
        let z = db.with(|c| summary(c, z)).unwrap();
        assert_eq!((z.playtime_s, z.play_count, z.last_played), (0, 0, None));
    }

    #[test]
    fn continue_playing_is_newest_first_and_resumes_the_last_used_install() {
        let (db, a, b, z) = setup();
        db.with(|c| {
            let r = recent(c, 10, false)?;
            // Never-played games aren't listed; Alpha's last session (archived a2) is newer.
            assert_eq!(r.iter().map(|g| g.summary.id).collect::<Vec<_>>(), [a, b]);
            // Alpha's only active install is a1 (a2 is archived).
            let a1 = installs::list_for_game(c, a)?.into_iter().find(|i| !i.archived).unwrap().id;
            assert_eq!(r[0].resume_install_id, Some(a1));
            assert_eq!(recent(c, 1, false)?.len(), 1);

            // The last-used install wins over the default.
            let b2 = installs::add(c, b, &NewInstall { exe_path: "/g/b2/b.exe".into(), name: None })?;
            let b1 = installs::list_for_game(c, b)?[0].id;
            installs::set_default(c, b, Some(b1))?;
            installs::record_pick(c, b, b2)?;
            assert_eq!(recent(c, 10, false)?[1].resume_install_id, Some(b2));
            // Archived: back to the default.
            installs::archive(c, b2)?;
            assert_eq!(recent(c, 10, false)?[1].resume_install_id, Some(b1));
            // No active installs: nothing to resume.
            installs::archive(c, b1)?;
            let r = recent(c, 10, false)?;
            assert_eq!((r[1].resume_install_id, r[1].resume_install_name.as_deref()), (None, None));

            labels::set_for_game(c, a, &["Blacklist".into()])?;
            assert_eq!(recent(c, 10, true)?.iter().map(|g| g.summary.id).collect::<Vec<_>>(), [b]);

            // Route counts reach the summary.
            routes::add(c, z, &[routes::NewRoute { name: "A".into(), character_id: None }])?;
            let id = routes::add(c, z, &[routes::NewRoute { name: "B".into(), character_id: None }])?[1].id;
            routes::set_done(c, id, true)?;
            let s = summary(c, z)?;
            assert_eq!((s.routes_done, s.routes_total), (1, 2));
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn sorts() {
        let (db, a, b, z) = setup();
        let ids = |q: ListQuery| db.with(|c| list(c, &q)).unwrap().into_iter().map(|g| g.id).collect::<Vec<_>>();
        assert_eq!(ids(q(SortKey::Name, true)), vec![a, b, z], "case-insensitive");
        assert_eq!(ids(q(SortKey::Name, false)), vec![z, b, a]);
        assert_eq!(ids(q(SortKey::Playtime, false)), vec![a, b, z]);
        // Never-played games sort last in both directions.
        assert_eq!(ids(q(SortKey::LastPlayed, false)), vec![a, b, z]);
        assert_eq!(ids(q(SortKey::LastPlayed, true)), vec![b, a, z]);
    }

    #[test]
    fn filters() {
        let (db, a, b, z) = setup();
        let ids = |q: ListQuery| db.with(|c| list(c, &q)).unwrap().into_iter().map(|g| g.id).collect::<Vec<_>>();
        let mut f = q(SortKey::Name, true);
        f.labels = vec!["Finished".into()];
        assert_eq!(ids(f.clone()), vec![a, b]);
        f.labels.push("Favourites".into());
        assert_eq!(ids(f), vec![a], "all labels must match");

        let mut s = q(SortKey::Name, true);
        s.search = "アル".into();
        assert_eq!(ids(s.clone()), vec![a], "matches original title");
        s.search = "100%".into();
        assert_eq!(ids(s.clone()), vec![z], "LIKE wildcards are escaped");
        s.search = "%".into();
        assert_eq!(ids(s), vec![z]);

        let mut i = q(SortKey::Name, true);
        i.install_status = InstallStatus::Installed;
        assert_eq!(ids(i.clone()), vec![a, b]);
        i.install_status = InstallStatus::NotInstalled;
        assert_eq!(ids(i), vec![z]);
    }

    #[test]
    fn ownership_filter_matches_any_release() {
        let (db, a, b, z) = setup();
        db.with(|c| {
            c.execute_batch(
                r#"UPDATE games SET vndb_id = 'v1' WHERE title = 'Alpha';
                 UPDATE games SET vndb_id = 'v2' WHERE title = 'beta';
                 INSERT INTO vndb_releases (id, title, raw_json, fetched_at) VALUES
                   ('r1', 'R1', '{"platforms":["win"],"languages":[{"lang":"en","mtl":false}]}', 'x'),
                   ('r2', 'R2', '{"platforms":["lin","win"],"languages":[{"lang":"en"},{"lang":"zh-Hans"}]}', 'x'),
                   ('r3', 'R3', '{"platforms":["swi"],"languages":[{"lang":"ja"}]}', 'x');
                 INSERT INTO vndb_release_vns (release_id, vn_id, rtype) VALUES ('r1', 'v1', 'complete'), ('r2', 'v1', 'complete'),
                   ('r3', 'v2', 'complete');
                 INSERT INTO release_ownership (release_id, status, local_modified_at) VALUES ('r1', 2, 'x'), ('r2', 1, 'x');
                 -- a record with notes/DRM but no list status counts as 'not on my list'
                 INSERT INTO release_ownership (release_id, status, drm, local_modified_at) VALUES ('r3', NULL, 0, 'x');"#,
            )?;
            Ok(())
        })
        .unwrap();
        let ids = |own: Vec<i64>| {
            db.with(|c| list(c, &ListQuery { ownership: own, ..q(SortKey::Name, true) })).unwrap().into_iter().map(|g| g.id).collect::<Vec<_>>()
        };
        assert_eq!(ids(vec![]), vec![a, b, z]);
        assert_eq!(ids(vec![2]), vec![a]);
        assert_eq!(ids(vec![1]), vec![a], "any release with the status");
        assert_eq!(ids(vec![-1]), vec![b, z], "no release has a status");
        assert_eq!(ids(vec![-1, 2]), vec![a, b, z], "several statuses: any of them");
        assert!(ids(vec![4]).is_empty());
        // The info-bar fallback: platforms of owned releases, most common first.
        assert_eq!(db.with(|c| owned_platforms(c, "v1")).unwrap(), ["win", "lin"]);
        assert!(db.with(|c| owned_platforms(c, "v2")).unwrap().is_empty(), "r3 isn't owned");
        // Language falls back the same way, preferring my languages (default: English).
        assert_eq!(db.with(|c| owned_languages(c, "v1")).unwrap(), ["en"]);
        assert!(db.with(|c| owned_languages(c, "v2")).unwrap().is_empty(), "r3 isn't owned: no language from it");
        // With nothing owned, Platform falls back to all the VN's releases, patches left out.
        db.with(|c| {
            c.execute_batch(
                r#"INSERT INTO vndb_releases (id, title, raw_json, fetched_at) VALUES
                     ('r4', 'Patch', '{"platforms":["and"],"patch":true}', 'x'),
                     ('r5', 'R5', '{"platforms":["swi","ps4"],"patch":false}', 'x');
                   INSERT INTO vndb_release_vns (release_id, vn_id, rtype) VALUES ('r4', 'v2', 'complete'), ('r5', 'v2', 'complete');"#,
            )?;
            Ok(())
        })
        .unwrap();
        assert_eq!(db.with(|c| vn_platforms(c, "v2")).unwrap(), ["swi", "ps4"], "most common first, no patch platforms");
        assert_eq!(db.with(|c| vn_platforms(c, "v1")).unwrap(), ["win", "lin"], "owned or not");
        assert!(db.with(|c| vn_platforms(c, "v9")).unwrap().is_empty());
    }

    #[test]
    fn owned_languages_prefer_my_languages_then_the_main_one() {
        let db = Db::open_in_memory();
        db.with(|c| {
            c.execute_batch(
                r#"INSERT INTO vndb_releases (id, title, raw_json, fetched_at) VALUES
                   -- one owned release in many languages, Japanese main (like a Steam release)
                   ('r1', 'R1', '{"languages":[{"lang":"en","main":false},{"lang":"fr","main":false},{"lang":"ja","main":true},{"lang":"zh-Hans","main":false}]}', 'x'),
                   ('r2', 'R2', '{"languages":[{"lang":"de","main":true}]}', 'x');
                 INSERT INTO vndb_release_vns (release_id, vn_id, rtype) VALUES ('r1', 'v1', 'complete'), ('r2', 'v2', 'complete');
                 INSERT INTO release_ownership (release_id, status, local_modified_at) VALUES ('r1', 2, 'x'), ('r2', 2, 'x');"#,
            )?;
            Ok(())
        })
        .unwrap();
        let langs = |vn: &str| db.with(|c| owned_languages(c, vn)).unwrap();
        // Default my languages = en: English, not the 4 languages or the Japanese original.
        assert_eq!(langs("v1"), ["en"]);
        // My languages in their order, only those the release has.
        db.with(|c| crate::db::settings::set(c, "my_languages", "zh-Hans,fr,ko")).unwrap();
        assert_eq!(langs("v1"), ["zh-Hans", "fr"]);
        // None of mine: the release's main language.
        db.with(|c| crate::db::settings::set(c, "my_languages", "ko")).unwrap();
        assert_eq!(langs("v1"), ["ja"]);
        assert_eq!(langs("v2"), ["de"]);
    }

    #[test]
    fn delete_cascades_and_prunes_labels() {
        let (db, a, b, _) = setup();
        db.with(|c| delete(c, a)).unwrap();
        db.with(|c| delete(c, b)).unwrap();
        let (installs, sessions): (i64, i64) = db
            .with(|c| {
                Ok(c.query_row("SELECT (SELECT COUNT(*) FROM installs), (SELECT COUNT(*) FROM sessions)", [], |r| {
                    Ok((r.get(0)?, r.get(1)?))
                })?)
            })
            .unwrap();
        assert_eq!((installs, sessions), (0, 0));
        assert!(db.with(|c| labels::list(c)).unwrap().is_empty());
    }
}
