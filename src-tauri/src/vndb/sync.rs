//! VNDB account sync, read side (Phase 3b): fetch my list, build an import
//! preview, apply what the user accepted. Nothing here writes to VNDB.
//!
//! Change rules per field (vote, started, finished, notes, mapped labels, and the
//! status of each release on my rlist), with "synced" = the game's `vndb_synced_at`:
//! - Never synced: an empty local value takes VNDB's; an empty VNDB value keeps
//!   the local one; two different values are a conflict.
//! - Synced before: only VNDB changed (`lastmod` > synced) → take VNDB's; only
//!   Choumai changed (`local_modified_at` > synced) → keep local (3c writes it
//!   back); both changed → conflict.
//!
//! After applying, everything on the list is marked synced; a game that still
//! differs from VNDB (a kept local value) stays "locally modified".

use std::collections::{BTreeMap, BTreeSet, HashMap};

use chrono::{DateTime, Utc};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use super::client::{Client, Method, Transport};
use crate::db::{games, settings};
use crate::error::{AppError, AppResult};
use crate::secrets::Token;

pub const WISHLIST_LABEL: i64 = 5;
pub const BLACKLIST_LABEL: i64 = 6;
pub const ULIST_FIELDS: &str =
    "id, vote, started, finished, notes, lastmod, labels.id, releases.id, releases.list_status, vn.title, vn.alttitle";
/// Library games without a VNDB ID that get a VNDB search when the list has no match.
pub const MAX_SEARCHES: usize = 25;
/// Suggestions at or above this are ticked by default.
pub const AUTO_ACCEPT: f64 = 0.9;
const MIN_SUGGEST: f64 = 0.6;

// ── Remote data ──────────────────────────────────────────────────────────────

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AuthInfo {
    pub id: String,
    pub username: String,
    pub permissions: Vec<String>,
}

pub fn parse_authinfo(v: &Value) -> AppResult<AuthInfo> {
    let id = v["id"].as_str().filter(|s| s.starts_with('u')).ok_or_else(|| AppError::msg("VNDB's /authinfo answer has no user ID"))?;
    Ok(AuthInfo {
        id: id.to_owned(),
        username: v["username"].as_str().unwrap_or(id).to_owned(),
        permissions: v["permissions"].as_array().into_iter().flatten().filter_map(|p| p.as_str().map(String::from)).collect(),
    })
}

pub async fn authinfo<T: Transport>(client: &Client<T>, token: &Token) -> AppResult<AuthInfo> {
    parse_authinfo(&client.request_auth(Method::Get, "/authinfo", None, token).await?)
}

#[derive(Debug, Clone, PartialEq)]
pub struct RemoteLabel {
    pub id: i64,
    pub label: String,
    pub private: bool,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Entry {
    pub vn_id: String,
    pub title: String,
    pub alttitle: Option<String>,
    pub vote: Option<i64>,
    pub started: Option<String>,
    pub finished: Option<String>,
    pub notes: Option<String>,
    /// Unix seconds.
    pub lastmod: i64,
    pub labels: BTreeSet<i64>,
    /// release id → rlist status (0–4).
    pub releases: BTreeMap<String, i64>,
}

#[derive(Debug, Clone, Default)]
pub struct RemoteList {
    pub user: Option<AuthInfo>,
    pub labels: Vec<RemoteLabel>,
    pub entries: Vec<Entry>,
}

impl RemoteList {
    pub fn entry(&self, vn: &str) -> Option<&Entry> {
        self.entries.iter().find(|e| e.vn_id == vn)
    }
    fn label_name(&self, id: i64) -> String {
        self.labels.iter().find(|l| l.id == id).map(|l| l.label.clone()).unwrap_or_else(|| format!("Label {id}"))
    }
}

fn text(v: &Value) -> Option<String> {
    v.as_str().map(str::trim).filter(|s| !s.is_empty()).map(String::from)
}

pub fn parse_labels(v: &Value) -> Vec<RemoteLabel> {
    v["labels"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|l| {
            Some(RemoteLabel { id: l["id"].as_i64()?, label: text(&l["label"])?, private: l["private"].as_bool().unwrap_or(false) })
        })
        .collect()
}

pub fn parse_entry(v: &Value) -> Option<Entry> {
    let vn_id = super::filters::parse_vn_id(v["id"].as_str()?)?;
    Some(Entry {
        title: text(&v["vn"]["title"]).unwrap_or_else(|| vn_id.clone()),
        alttitle: text(&v["vn"]["alttitle"]),
        vote: v["vote"].as_i64().filter(|x| (10..=100).contains(x)),
        started: games::clean_date(v["started"].as_str()).ok().flatten(),
        finished: games::clean_date(v["finished"].as_str()).ok().flatten(),
        notes: text(&v["notes"]),
        lastmod: v["lastmod"].as_i64().unwrap_or(0),
        labels: v["labels"].as_array().into_iter().flatten().filter_map(|l| l["id"].as_i64()).collect(),
        releases: v["releases"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|r| Some((r["id"].as_str()?.to_owned(), r["list_status"].as_i64().filter(|s| (0..=4).contains(s))?)))
            .collect(),
        vn_id,
    })
}

/// My list and labels (private ones too: the token has `listread`).
pub async fn fetch_list<T: Transport>(client: &Client<T>, token: &Token, user: &AuthInfo) -> AppResult<RemoteList> {
    let labels = client.request_auth(Method::Get, &format!("/ulist_labels?user={}", user.id), None, token).await?;
    let items = client.query_pages("/ulist", json!({ "user": user.id, "fields": ULIST_FIELDS, "sort": "id" }), Some(token)).await?;
    Ok(RemoteList { user: Some(user.clone()), labels: parse_labels(&labels), entries: items.iter().filter_map(parse_entry).collect() })
}

// ── Preview ──────────────────────────────────────────────────────────────────

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Change {
    /// "vote" | "started" | "finished" | "notes" | "labels" | "release:<rid>"
    pub key: String,
    pub label: String,
    pub local: Option<String>,
    pub remote: Option<String>,
    pub conflict: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GameDiff {
    pub game_id: i64,
    pub title: String,
    pub vn_id: String,
    pub changes: Vec<Change>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Suggestion {
    pub game_id: i64,
    pub game_title: String,
    pub vn_id: String,
    pub vn_title: String,
    pub confidence: f64,
    /// "list" (title matches an entry of my list) or "search" (VNDB search).
    pub source: &'static str,
    /// Ticked by default.
    pub accept: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NewVn {
    pub vn_id: String,
    pub title: String,
    pub alttitle: Option<String>,
    pub labels: Vec<String>,
    pub vote: Option<i64>,
    /// Ticked by default (not Wishlist/Blacklist).
    pub add: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Preview {
    pub username: Option<String>,
    pub list_size: usize,
    /// Games on the list with changes to take from VNDB.
    pub matched: Vec<GameDiff>,
    /// Games on the list with nothing to change.
    pub up_to_date: usize,
    /// Games with at least one conflicting field (choose a side per field).
    pub conflicts: Vec<GameDiff>,
    pub suggestions: Vec<Suggestion>,
    pub not_in_library: Vec<NewVn>,
}

#[derive(Debug, Clone)]
struct Local {
    id: i64,
    title: String,
    original_title: Option<String>,
    vndb_id: Option<String>,
    vote: Option<i64>,
    started: Option<String>,
    finished: Option<String>,
    notes: Option<String>,
    modified: Option<DateTime<Utc>>,
    synced: Option<DateTime<Utc>>,
    labels: BTreeSet<i64>,
}

fn ts(s: Option<&str>) -> Option<DateTime<Utc>> {
    s.and_then(|s| DateTime::parse_from_rfc3339(s).ok()).map(|d| d.with_timezone(&Utc))
}

fn local_games(c: &Connection) -> AppResult<Vec<Local>> {
    let mut stmt = c.prepare(
        "SELECT id, title, original_title, vndb_id, vote, started, finished, notes, local_modified_at, vndb_synced_at FROM games ORDER BY id",
    )?;
    let mut games: Vec<Local> = stmt
        .query_map([], |r| {
            Ok(Local {
                id: r.get(0)?,
                title: r.get(1)?,
                original_title: r.get(2)?,
                vndb_id: r.get(3)?,
                vote: r.get(4)?,
                started: r.get(5)?,
                finished: r.get(6)?,
                notes: r.get::<_, String>(7).ok().map(|s| s.trim().to_owned()).filter(|s| !s.is_empty()),
                modified: ts(r.get::<_, Option<String>>(8)?.as_deref()),
                synced: ts(r.get::<_, Option<String>>(9)?.as_deref()),
                labels: BTreeSet::new(),
            })
        })?
        .collect::<Result<_, _>>()?;
    let mut stmt = c.prepare("SELECT game_id, label_id FROM game_labels")?;
    let links: Vec<(i64, i64)> = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<Result<_, _>>()?;
    for (g, l) in links {
        if let Some(game) = games.iter_mut().find(|x| x.id == g) {
            game.labels.insert(l);
        }
    }
    Ok(games)
}

/// VNDB label id → local label (id, name): by `vndb_label_id`, else by name.
fn label_map(c: &Connection, labels: &[RemoteLabel]) -> AppResult<HashMap<i64, (i64, String)>> {
    let mut out = HashMap::new();
    for l in labels {
        let found: Option<(i64, String)> = c
            .query_row("SELECT id, name FROM labels WHERE vndb_label_id = ?1", [l.id], |r| Ok((r.get(0)?, r.get(1)?)))
            .optional()?;
        let found = match found {
            Some(f) => Some(f),
            None => c
                .query_row("SELECT id, name FROM labels WHERE name = ?1 AND vndb_label_id IS NULL", [&l.label], |r| Ok((r.get(0)?, r.get(1)?)))
                .optional()?,
        };
        if let Some(f) = found {
            out.insert(l.id, f);
        }
    }
    Ok(out)
}

pub fn status_name(s: Option<i64>) -> Option<String> {
    s.map(|s| ["Unknown", "Pending", "Obtained", "On loan", "Deleted"].get(s as usize).copied().unwrap_or("?").to_owned())
}

fn score(v: Option<i64>) -> Option<String> {
    v.map(|v| if v % 10 == 0 { format!("{}", v / 10) } else { format!("{:.1}", v as f64 / 10.0) })
}

/// (local_modified_at, vndb_synced_at)
type Stamp = Option<DateTime<Utc>>;
type Stamps = (Stamp, Stamp);

struct Field {
    key: String,
    label: String,
    local: Option<String>,
    remote: Option<String>,
    /// Release rows have their own timestamps.
    stamps: Option<Stamps>,
}

fn release_row(c: &Connection, rid: &str) -> AppResult<(Option<i64>, Stamp, Stamp)> {
    let row: Option<(Option<i64>, Option<String>, Option<String>)> = c
        .query_row("SELECT status, local_modified_at, vndb_synced_at FROM release_ownership WHERE release_id = ?1", [rid], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?))
        })
        .optional()?;
    Ok(match row {
        Some((s, m, sy)) => (s, ts(m.as_deref()), ts(sy.as_deref())),
        None => (None, None, None),
    })
}

fn release_title(c: &Connection, rid: &str) -> String {
    c.query_row("SELECT title FROM vndb_releases WHERE id = ?1", [rid], |r| r.get::<_, String>(0)).unwrap_or_else(|_| rid.to_owned())
}

/// Every field where the local game and its list entry differ.
fn differing(c: &Connection, g: &Local, e: &Entry, list: &RemoteList, map: &HashMap<i64, (i64, String)>) -> AppResult<Vec<Field>> {
    let mut out = vec![];
    let mut push = |key: &str, label: &str, local: Option<String>, remote: Option<String>| {
        if local != remote {
            out.push(Field { key: key.into(), label: label.into(), local, remote, stamps: None });
        }
    };
    push("vote", "My score", score(g.vote), score(e.vote));
    push("started", "Started", g.started.clone(), e.started.clone());
    push("finished", "Finished", g.finished.clone(), e.finished.clone());
    push("notes", "Notes", g.notes.clone(), e.notes.clone());

    // Labels: only the ones mapped to VNDB labels count.
    let local_set: BTreeSet<i64> = map.iter().filter(|(_, (lid, _))| g.labels.contains(lid)).map(|(v, _)| *v).collect();
    if local_set != e.labels {
        let names = |s: &BTreeSet<i64>| Some(s.iter().map(|v| list.label_name(*v)).collect::<Vec<_>>().join(", ")).filter(|x| !x.is_empty());
        out.push(Field { key: "labels".into(), label: "Labels".into(), local: names(&local_set), remote: names(&e.labels), stamps: None });
    }

    for (rid, status) in &e.releases {
        let (local, modified, synced) = release_row(c, rid)?;
        if local != Some(*status) {
            out.push(Field {
                key: format!("release:{rid}"),
                label: release_title(c, rid),
                local: status_name(local),
                remote: status_name(Some(*status)),
                stamps: Some((modified, synced)),
            });
        }
    }
    Ok(out)
}

/// None = nothing to do (keep local), Some(false) = take VNDB's, Some(true) = conflict.
fn decide(f: &Field, g: &Local, lastmod: Option<DateTime<Utc>>) -> Option<bool> {
    let (modified, synced) = f.stamps.unwrap_or((g.modified, g.synced));
    match synced {
        None => match (&f.local, &f.remote) {
            (None, Some(_)) => Some(false),
            (_, None) => None,
            _ => Some(true),
        },
        Some(s) => {
            let local_changed = modified.is_some_and(|m| m > s);
            let remote_changed = lastmod.is_some_and(|m| m > s);
            match (local_changed, remote_changed) {
                (false, true) => Some(false),
                (true, true) => Some(true),
                _ => None,
            }
        }
    }
}

fn normalize(s: &str) -> String {
    s.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

/// Title similarity 0–1: equal after normalising = 1, else Dice over character bigrams
/// (works for spaced Latin titles and unspaced Japanese ones alike).
pub fn similarity(a: &str, b: &str) -> f64 {
    let (a, b) = (normalize(a), normalize(b));
    if a.is_empty() || b.is_empty() {
        return 0.0;
    }
    if a == b {
        return 1.0;
    }
    let grams = |s: &str| -> Vec<(char, char)> {
        let cs: Vec<char> = s.chars().collect();
        cs.windows(2).map(|w| (w[0], w[1])).collect()
    };
    let (ga, gb) = (grams(&a), grams(&b));
    if ga.is_empty() || gb.is_empty() {
        return 0.0;
    }
    let mut rest = gb.clone();
    let mut common = 0;
    for g in &ga {
        if let Some(i) = rest.iter().position(|x| x == g) {
            rest.swap_remove(i);
            common += 1;
        }
    }
    // Never call a near match certain.
    (2.0 * common as f64 / (ga.len() + gb.len()) as f64).min(0.99)
}

fn best_score(g: &Local, title: &str, alt: Option<&str>) -> f64 {
    let mut s = similarity(&g.title, title);
    for (x, y) in [(Some(g.title.as_str()), alt), (g.original_title.as_deref(), Some(title)), (g.original_title.as_deref(), alt)] {
        if let (Some(x), Some(y)) = (x, y) {
            s = s.max(similarity(x, y));
        }
    }
    s
}

pub fn preview(c: &Connection, list: &RemoteList) -> AppResult<Preview> {
    let games = local_games(c)?;
    let map = label_map(c, &list.labels)?;
    let in_library: HashMap<&str, &Local> = games.iter().filter_map(|g| g.vndb_id.as_deref().map(|v| (v, g))).collect();

    let mut matched = vec![];
    let mut conflicts = vec![];
    let mut up_to_date = 0;
    for e in &list.entries {
        let Some(g) = in_library.get(e.vn_id.as_str()) else { continue };
        let lastmod = DateTime::from_timestamp(e.lastmod, 0);
        let changes: Vec<Change> = differing(c, g, e, list, &map)?
            .into_iter()
            .filter_map(|f| {
                decide(&f, g, lastmod).map(|conflict| Change { key: f.key, label: f.label, local: f.local, remote: f.remote, conflict })
            })
            .collect();
        if changes.is_empty() {
            up_to_date += 1;
            continue;
        }
        let diff = GameDiff { game_id: g.id, title: g.title.clone(), vn_id: e.vn_id.clone(), changes };
        if diff.changes.iter().any(|ch| ch.conflict) {
            conflicts.push(diff);
        } else {
            matched.push(diff);
        }
    }

    // Library games without a VNDB ID: the best title match among list VNs not in the library.
    let candidates: Vec<&Entry> = list.entries.iter().filter(|e| !in_library.contains_key(e.vn_id.as_str())).collect();
    let mut suggestions: Vec<Suggestion> = vec![];
    for g in games.iter().filter(|g| g.vndb_id.is_none()) {
        let best = candidates
            .iter()
            .filter(|e| !suggestions.iter().any(|s| s.vn_id == e.vn_id))
            .map(|e| (best_score(g, &e.title, e.alttitle.as_deref()), e))
            .max_by(|a, b| a.0.total_cmp(&b.0));
        if let Some((conf, e)) = best.filter(|(s, _)| *s >= MIN_SUGGEST) {
            suggestions.push(Suggestion {
                game_id: g.id,
                game_title: g.title.clone(),
                vn_id: e.vn_id.clone(),
                vn_title: e.title.clone(),
                confidence: conf,
                source: "list",
                accept: conf >= AUTO_ACCEPT,
            });
        }
    }

    let not_in_library = candidates
        .iter()
        .map(|e| NewVn {
            vn_id: e.vn_id.clone(),
            title: e.title.clone(),
            alttitle: e.alttitle.clone(),
            labels: e.labels.iter().map(|l| list.label_name(*l)).collect(),
            vote: e.vote,
            add: !e.labels.contains(&WISHLIST_LABEL) && !e.labels.contains(&BLACKLIST_LABEL),
        })
        .collect();

    Ok(Preview {
        username: list.user.as_ref().map(|u| u.username.clone()),
        list_size: list.entries.len(),
        matched,
        up_to_date,
        conflicts,
        suggestions,
        not_in_library,
    })
}

/// Library games (id, title, original title) without a VNDB ID and without a suggestion yet.
pub fn unsuggested(c: &Connection, p: &Preview) -> AppResult<Vec<(i64, String, Option<String>)>> {
    Ok(local_games(c)?
        .into_iter()
        .filter(|g| g.vndb_id.is_none() && !p.suggestions.iter().any(|s| s.game_id == g.id))
        .map(|g| (g.id, g.title, g.original_title))
        .collect())
}

/// The best VNDB search hit for a library title, as a suggestion.
pub fn suggest_from_search(game_id: i64, title: &str, original: Option<&str>, hits: &[Value], taken: &dyn Fn(&str) -> bool) -> Option<Suggestion> {
    let g = Local {
        id: game_id,
        title: title.to_owned(),
        original_title: original.map(String::from),
        vndb_id: None,
        vote: None,
        started: None,
        finished: None,
        notes: None,
        modified: None,
        synced: None,
        labels: BTreeSet::new(),
    };
    hits.iter()
        .filter_map(|h| {
            let id = h["id"].as_str()?;
            let t = h["title"].as_str()?;
            (!taken(id)).then(|| (best_score(&g, t, h["alttitle"].as_str()), id, t))
        })
        .max_by(|a, b| a.0.total_cmp(&b.0))
        .filter(|(s, ..)| *s >= MIN_SUGGEST)
        .map(|(conf, id, t)| Suggestion {
            game_id,
            game_title: title.to_owned(),
            vn_id: id.to_owned(),
            vn_title: t.to_owned(),
            confidence: conf,
            source: "search",
            accept: conf >= AUTO_ACCEPT,
        })
}

// ── Pending local changes (3c: "Send my pending changes to VNDB…") ───────────

/// One field where Choumai and my VNDB list differ, with the write that would make VNDB match.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PendingChange {
    pub game_id: i64,
    pub title: String,
    pub vn_id: String,
    /// "vote" | "started" | "finished" | "labels" | "release:<rid>"
    pub key: String,
    pub label: String,
    /// Choumai's value (what would be sent)
    pub local: Option<String>,
    /// VNDB's current value
    pub remote: Option<String>,
    pub change: super::writeback::Change,
    /// Ticked by default: Choumai has a value. Clearing or removing something on VNDB starts unticked.
    pub suggested: bool,
    /// Why this can't be sent (a date cleared in Choumai: VNDB's API can't clear dates).
    pub blocked: Option<String>,
}

/// Every difference between the library and my list, for the fields write-back can send
/// (score, dates, VNDB-linked labels except Voted, release status). Notes aren't included.
/// Library VNs that aren't on the list at all count as an empty entry.
pub fn pending(c: &Connection, list: &RemoteList) -> AppResult<Vec<PendingChange>> {
    use super::writeback::Change;
    let map = label_map(c, &list.labels)?;
    let mut out = vec![];
    for g in local_games(c)? {
        let Some(vn) = g.vndb_id.clone() else { continue };
        let empty = Entry { vn_id: vn.clone(), ..Default::default() };
        let e = list.entry(&vn).unwrap_or(&empty);
        let mut push = |key: String, label: String, local: Option<String>, remote: Option<String>, change: Change| {
            let blocked = (local.is_none() && matches!(change, Change::Started { .. } | Change::Finished { .. }))
                .then(|| super::writeback::DATE_CLEAR_UNSUPPORTED.to_string());
            let suggested = local.is_some();
            out.push(PendingChange { game_id: g.id, title: g.title.clone(), vn_id: vn.clone(), key, label, local, remote, change, suggested, blocked });
        };
        if g.vote != e.vote {
            push("vote".into(), "My score".into(), score(g.vote), score(e.vote), Change::Vote { game_id: g.id, vote: g.vote });
        }
        if g.started != e.started {
            push("started".into(), "Started".into(), g.started.clone(), e.started.clone(), Change::Started { game_id: g.id, date: g.started.clone() });
        }
        if g.finished != e.finished {
            push("finished".into(), "Finished".into(), g.finished.clone(), e.finished.clone(), Change::Finished { game_id: g.id, date: g.finished.clone() });
        }
        // Labels both sides know (linked locally), never Voted.
        let local_set: BTreeSet<i64> =
            map.iter().filter(|(v, (lid, _))| **v != crate::db::labels::VOTED_VNDB_ID && g.labels.contains(lid)).map(|(v, _)| *v).collect();
        let remote_set: BTreeSet<i64> = e.labels.iter().copied().filter(|v| *v != crate::db::labels::VOTED_VNDB_ID && map.contains_key(v)).collect();
        if local_set != remote_set {
            let names = |ids: &mut dyn Iterator<Item = &i64>| ids.filter_map(|v| map.get(v).map(|(_, n)| n.clone())).collect::<Vec<_>>();
            let added = names(&mut local_set.difference(&remote_set));
            let removed = names(&mut remote_set.difference(&local_set));
            let show = |s: &BTreeSet<i64>| Some(names(&mut s.iter()).join(", ")).filter(|x| !x.is_empty());
            let suggested = !added.is_empty();
            out.push(PendingChange {
                game_id: g.id,
                title: g.title.clone(),
                vn_id: vn.clone(),
                key: "labels".into(),
                label: "Labels".into(),
                local: show(&local_set),
                remote: show(&remote_set),
                change: Change::Labels { game_id: g.id, added, removed },
                suggested,
                blocked: None,
            });
        }
        // Releases of this VN that either side has on the list.
        let mut stmt = c.prepare(
            "SELECT o.release_id FROM release_ownership o JOIN vndb_release_vns rv ON rv.release_id = o.release_id
             WHERE rv.vn_id = ?1 AND o.status IS NOT NULL",
        )?;
        let mut rids: BTreeSet<String> = stmt.query_map([&vn], |r| r.get(0))?.collect::<Result<_, _>>()?;
        rids.extend(e.releases.keys().cloned());
        for rid in rids {
            let local = release_row(c, &rid)?.0;
            let remote = e.releases.get(&rid).copied();
            if local != remote {
                let title = release_title(c, &rid);
                let suggested = local.is_some();
                out.push(PendingChange {
                    game_id: g.id,
                    title: g.title.clone(),
                    vn_id: vn.clone(),
                    key: format!("release:{rid}"),
                    label: title,
                    local: status_name(local).or(Some("Not on my list".into())),
                    remote: status_name(remote).or(Some("Not on my list".into())),
                    change: Change::Release { release_id: rid.clone(), status: local },
                    suggested,
                    blocked: None,
                });
            }
        }
    }
    Ok(out)
}

// ── Apply ────────────────────────────────────────────────────────────────────

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MatchPick {
    pub game_id: i64,
    pub vn_id: String,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Decisions {
    /// "<gameId>:<key>" for every change to take from VNDB (non-conflicts the user
    /// kept ticked, and conflicts where VNDB's side was chosen).
    pub take_remote: Vec<String>,
    pub matches: Vec<MatchPick>,
    /// VN IDs to add as "Not installed" games.
    pub add: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ApplySummary {
    pub updated: usize,
    pub matched: usize,
    pub added: usize,
    /// Newly matched or added VNs: their metadata gets fetched next.
    pub fetch: Vec<String>,
}

/// Maps every VNDB label to a local label, creating or linking them as needed.
fn ensure_labels(c: &Connection, labels: &[RemoteLabel]) -> AppResult<HashMap<i64, (i64, String)>> {
    let mut map = label_map(c, labels)?;
    for l in labels {
        if let Some((lid, _)) = map.get(&l.id) {
            c.execute("UPDATE labels SET vndb_label_id = ?2 WHERE id = ?1", params![lid, l.id])?;
            continue;
        }
        // The name may be taken by a local label linked to another VNDB label.
        let taken = c.query_row("SELECT 1 FROM labels WHERE name = ?1", [&l.label], |_| Ok(())).optional()?.is_some();
        let name = if taken { format!("{} (VNDB)", l.label) } else { l.label.clone() };
        c.execute("INSERT INTO labels (name, vndb_label_id) VALUES (?1, ?2)", params![name, l.id])?;
        map.insert(l.id, (c.last_insert_rowid(), name));
    }
    Ok(map)
}

fn set_release_status(c: &Connection, rid: &str, status: i64, now: &str) -> AppResult<()> {
    c.execute(
        "INSERT INTO release_ownership (release_id, status, local_modified_at) VALUES (?1, ?2, ?3)
         ON CONFLICT(release_id) DO UPDATE SET status = excluded.status",
        params![rid, status, now],
    )?;
    Ok(())
}

fn take(c: &Connection, game_id: i64, key: &str, e: &Entry, map: &HashMap<i64, (i64, String)>, now: &str) -> AppResult<()> {
    match key {
        "vote" => c.execute("UPDATE games SET vote = ?2 WHERE id = ?1", params![game_id, e.vote])?,
        "started" => c.execute("UPDATE games SET started = ?2 WHERE id = ?1", params![game_id, e.started])?,
        "finished" => c.execute("UPDATE games SET finished = ?2 WHERE id = ?1", params![game_id, e.finished])?,
        "notes" => c.execute("UPDATE games SET notes = ?2 WHERE id = ?1", params![game_id, e.notes.clone().unwrap_or_default()])?,
        "labels" => {
            for (lid, _) in map.values() {
                c.execute("DELETE FROM game_labels WHERE game_id = ?1 AND label_id = ?2", params![game_id, lid])?;
            }
            for v in &e.labels {
                if let Some((lid, _)) = map.get(v) {
                    c.execute("INSERT OR IGNORE INTO game_labels (game_id, label_id) VALUES (?1, ?2)", params![game_id, lid])?;
                }
            }
            0
        }
        k => match k.strip_prefix("release:").and_then(|rid| e.releases.get(rid).map(|s| (rid, *s))) {
            Some((rid, s)) => {
                set_release_status(c, rid, s, now)?;
                0
            }
            None => return Err(AppError::msg(format!("Unknown import change: {k}"))),
        },
    };
    Ok(())
}

/// A game that just got its VNDB ID: fill what's empty locally, add VNDB's labels.
fn fill(c: &Connection, game_id: i64, e: &Entry, map: &HashMap<i64, (i64, String)>, now: &str) -> AppResult<()> {
    c.execute(
        "UPDATE games SET vote = COALESCE(vote, ?2), started = COALESCE(started, ?3), finished = COALESCE(finished, ?4),
           notes = CASE WHEN TRIM(notes) = '' THEN ?5 ELSE notes END WHERE id = ?1",
        params![game_id, e.vote, e.started, e.finished, e.notes.clone().unwrap_or_default()],
    )?;
    for v in &e.labels {
        if let Some((lid, _)) = map.get(v) {
            c.execute("INSERT OR IGNORE INTO game_labels (game_id, label_id) VALUES (?1, ?2)", params![game_id, lid])?;
        }
    }
    for (rid, s) in &e.releases {
        if release_row(c, rid)?.0.is_none() {
            set_release_status(c, rid, *s, now)?;
        }
    }
    Ok(())
}

/// Applies the user's choices. Run inside a transaction.
pub fn apply(c: &Connection, list: &RemoteList, d: &Decisions, now: DateTime<Utc>) -> AppResult<ApplySummary> {
    let stamp = now.to_rfc3339_opts(chrono::SecondsFormat::Secs, true);
    let later = (now + chrono::Duration::seconds(1)).to_rfc3339_opts(chrono::SecondsFormat::Secs, true);
    let map = ensure_labels(c, &list.labels)?;
    let mut sum = ApplySummary::default();

    for m in &d.matches {
        let Some(e) = list.entry(&m.vn_id) else { continue };
        let free: bool = c.query_row("SELECT vndb_id IS NULL FROM games WHERE id = ?1", [m.game_id], |r| r.get(0)).optional()?.unwrap_or(false);
        if !free || !games::in_library(c, std::slice::from_ref(&m.vn_id))?.is_empty() {
            continue;
        }
        c.execute("UPDATE games SET vndb_id = ?2 WHERE id = ?1", params![m.game_id, m.vn_id])?;
        fill(c, m.game_id, e, &map, &stamp)?;
        sum.matched += 1;
        sum.fetch.push(m.vn_id.clone());
    }

    let mut touched = BTreeSet::new();
    for item in &d.take_remote {
        let Some((gid, key)) = item.split_once(':') else { continue };
        let Ok(gid) = gid.parse::<i64>() else { continue };
        let vn: Option<String> = c.query_row("SELECT vndb_id FROM games WHERE id = ?1", [gid], |r| r.get(0)).optional()?.flatten();
        let Some(e) = vn.as_deref().and_then(|v| list.entry(v)) else { continue };
        take(c, gid, key, e, &map, &stamp)?;
        touched.insert(gid);
    }
    sum.updated = touched.len();

    for vn in &d.add {
        let Some(e) = list.entry(vn) else { continue };
        let added = games::add_from_vndb(c, &[(e.vn_id.clone(), Some(e.title.clone()), e.alttitle.clone())], &[])?;
        if let Some(a) = added.into_iter().find(|a| !a.existed) {
            fill(c, a.game_id, e, &map, &stamp)?;
            sum.added += 1;
            sum.fetch.push(e.vn_id.clone());
        }
    }

    // Everything on the list is now synced; whatever still differs stays "locally modified".
    let games = local_games(c)?;
    for g in games.iter().filter(|g| g.vndb_id.is_some()) {
        let Some(e) = list.entry(g.vndb_id.as_deref().unwrap_or_default()) else { continue };
        let diffs = differing(c, g, e, list, &map)?;
        let game_differs = diffs.iter().any(|f| f.stamps.is_none());
        c.execute(
            "UPDATE games SET vndb_synced_at = ?2, local_modified_at = CASE WHEN ?3 THEN ?4 ELSE local_modified_at END WHERE id = ?1",
            params![g.id, stamp, game_differs, later],
        )?;
        for rid in e.releases.keys() {
            let differs = diffs.iter().any(|f| f.key == format!("release:{rid}"));
            c.execute(
                "UPDATE release_ownership SET vndb_synced_at = ?2,
                   local_modified_at = CASE WHEN ?3 THEN ?4 ELSE local_modified_at END WHERE release_id = ?1",
                params![rid, stamp, differs, later],
            )?;
        }
    }
    settings::set_internal(c, "vndb_last_import", Some(&stamp))?;
    Ok(sum)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::Db;

    pub fn fixture(name: &str) -> Value {
        let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures").join(name);
        serde_json::from_str(&std::fs::read_to_string(p).unwrap()).unwrap()
    }

    fn list() -> RemoteList {
        RemoteList {
            user: Some(parse_authinfo(&fixture("authinfo.json")).unwrap()),
            labels: parse_labels(&fixture("ulist_labels.json")),
            entries: fixture("ulist.json")["results"].as_array().unwrap().iter().filter_map(parse_entry).collect(),
        }
    }

    fn game(c: &Connection, title: &str, vn: Option<&str>, modified: &str, synced: Option<&str>) -> i64 {
        c.execute(
            "INSERT INTO games (title, vndb_id, date_added, local_modified_at, vndb_synced_at) VALUES (?1, ?2, 'x', ?3, ?4)",
            params![title, vn, modified, synced],
        )
        .unwrap();
        c.last_insert_rowid()
    }

    fn label(c: &Connection, game: i64, name: &str) {
        c.execute("INSERT OR IGNORE INTO labels (name) VALUES (?1)", [name]).unwrap();
        c.execute("INSERT INTO game_labels (game_id, label_id) SELECT ?1, id FROM labels WHERE name = ?2", params![game, name]).unwrap();
    }

    #[test]
    fn parses_the_fixtures() {
        let l = list();
        assert_eq!(l.user.as_ref().unwrap().username, "demo-reader");
        assert!(l.labels.iter().any(|x| x.id == 10 && x.label == "Comfy" && x.private));
        let e = l.entry("v1001").unwrap();
        assert_eq!((e.vote, e.started.as_deref(), e.finished.as_deref()), (Some(85), Some("2025-03-01"), Some("2025-04-10")));
        assert_eq!(e.labels, BTreeSet::from([2, 7, 10]));
        assert_eq!(e.releases.get("r5001"), Some(&2));
    }

    /// Fixture list (all invented):
    /// v1001 Lanterns (in library, never synced, local empty → matched)
    /// v1002 Clockwork (in library, synced; both sides changed → conflict)
    /// v1003 Velvet (in library, synced, only local changed → up to date / kept)
    /// v1004 "Paper Planets" (not in library; a local unmatched game has that title → suggestion)
    /// v1005 Wishlist VN, v1006 plain VN (not in library)
    fn library(c: &Connection) -> (i64, i64, i64, i64) {
        let a = game(c, "Lanterns Over Hoshimi Bay", Some("v1001"), "2025-01-01T00:00:00Z", None);
        label(c, a, "Favourites"); // not a VNDB label: never touched
        let b = game(c, "Clockwork Requiem", Some("v1002"), "2025-06-01T00:00:00Z", Some("2025-05-01T00:00:00Z"));
        c.execute("UPDATE games SET vote = 60 WHERE id = ?1", [b]).unwrap();
        let v = game(c, "Velvet Midnight", Some("v1003"), "2025-06-01T00:00:00Z", Some("2025-05-01T00:00:00Z"));
        c.execute("UPDATE games SET finished = '2025-05-20' WHERE id = ?1", [v]).unwrap();
        let p = game(c, "Paper Planets", None, "2025-01-01T00:00:00Z", None);
        (a, b, v, p)
    }

    #[test]
    fn preview_sorts_the_list_into_four_groups() {
        let db = Db::open_in_memory();
        db.with(|c| {
            let (a, b, _v, p) = library(c);
            let pv = preview(c, &list())?;
            assert_eq!(pv.username.as_deref(), Some("demo-reader"));
            assert_eq!(pv.list_size, 6);

            // 1. matched: local fields empty → VNDB's values, no conflicts.
            assert_eq!(pv.matched.len(), 1);
            let m = &pv.matched[0];
            assert_eq!(m.game_id, a);
            let keys: Vec<&str> = m.changes.iter().map(|ch| ch.key.as_str()).collect();
            assert_eq!(keys, ["vote", "started", "finished", "notes", "labels", "release:r5001"]);
            assert!(m.changes.iter().all(|ch| !ch.conflict));
            assert_eq!(m.changes[0].remote.as_deref(), Some("8.5"));
            assert_eq!(m.changes[4].remote.as_deref(), Some("Finished, Voted, Comfy"));
            assert_eq!(m.changes[5].remote.as_deref(), Some("Obtained"));

            // 2. conflict: changed on both sides since the last sync.
            assert_eq!(pv.conflicts.len(), 1);
            let cf = &pv.conflicts[0];
            assert_eq!(cf.game_id, b);
            let vote = cf.changes.iter().find(|ch| ch.key == "vote").unwrap();
            assert!(vote.conflict);
            assert_eq!((vote.local.as_deref(), vote.remote.as_deref()), (Some("6"), Some("7.5")));

            // v1003: only changed locally → kept, nothing to show.
            assert_eq!(pv.up_to_date, 1);

            // 3. suggestion for the unmatched local game, from the list.
            assert_eq!(pv.suggestions.len(), 1);
            let s = &pv.suggestions[0];
            assert_eq!((s.game_id, s.vn_id.as_str(), s.source, s.accept), (p, "v1004", "list", true));

            // 4. not in library: Wishlist unticked, others ticked.
            let n: Vec<(&str, bool)> = pv.not_in_library.iter().map(|x| (x.vn_id.as_str(), x.add)).collect();
            assert_eq!(n, [("v1004", true), ("v1005", false), ("v1006", true)]);
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn apply_takes_only_what_was_chosen_and_marks_everything_synced() {
        let db = Db::open_in_memory();
        db.with(|c| {
            let (a, b, v, p) = library(c);
            let l = list();
            let pv = preview(c, &l)?;
            let mut take: Vec<String> = pv.matched[0].changes.iter().map(|ch| format!("{a}:{}", ch.key)).collect();
            take.retain(|k| !k.ends_with(":notes")); // user unticked notes
            let d = Decisions {
                take_remote: take,
                matches: vec![MatchPick { game_id: p, vn_id: "v1004".into() }],
                add: vec!["v1006".into(), "v1001".into() /* already in library: ignored */],
            };
            let now = DateTime::parse_from_rfc3339("2025-07-01T12:00:00Z").unwrap().with_timezone(&Utc);
            let sum = apply(c, &l, &d, now)?;
            assert_eq!((sum.updated, sum.matched, sum.added), (1, 1, 1));
            assert_eq!(sum.fetch, ["v1004", "v1006"]);

            let ga = games::detail(c, a)?;
            assert_eq!((ga.vote, ga.finished.as_deref(), ga.notes.as_str()), (Some(85), Some("2025-04-10"), ""));
            let mut labels = ga.summary.labels.clone();
            labels.sort();
            assert_eq!(labels, ["Comfy", "Favourites", "Finished", "Voted"], "local-only labels stay");
            let st: i64 = c.query_row("SELECT status FROM release_ownership WHERE release_id = 'r5001'", [], |r| r.get(0))?;
            assert_eq!(st, 2);

            // Conflict left alone (no side chosen) keeps the local value.
            assert_eq!(games::detail(c, b)?.vote, Some(60));
            // Matched from a suggestion: empty fields filled from the list.
            let gp = games::detail(c, p)?;
            assert_eq!((gp.summary.vndb_id.as_deref(), gp.vote), (Some("v1004"), Some(70)));
            // Added as Not installed, with list data.
            let added = c.query_row("SELECT id FROM games WHERE vndb_id = 'v1006'", [], |r| r.get::<_, i64>(0))?;
            let gn = games::detail(c, added)?;
            assert!(gn.installs.is_empty());
            assert_eq!(gn.started.as_deref(), Some("2025-06-15"));
            assert!(c.query_row("SELECT 1 FROM games WHERE vndb_id = 'v1005'", [], |_| Ok(())).optional()?.is_none(), "unticked");

            // Synced stamps: a (notes kept local → still differs) stays locally modified; v3 too.
            let stamps = |id: i64| -> (String, String) {
                c.query_row("SELECT local_modified_at, vndb_synced_at FROM games WHERE id = ?1", [id], |r| Ok((r.get(0)?, r.get(1)?))).unwrap()
            };
            assert_eq!(stamps(a), ("2025-07-01T12:00:01Z".into(), "2025-07-01T12:00:00Z".into()));
            assert_eq!(stamps(v).0, "2025-07-01T12:00:01Z");
            // VNDB labels exist locally now, linked by ID.
            let fin: i64 = c.query_row("SELECT vndb_label_id FROM labels WHERE name = 'Finished'", [], |r| r.get(0))?;
            assert_eq!(fin, 2);

            // A second import right away: nothing new from VNDB, local differences kept quietly.
            let again = preview(c, &l)?;
            assert!(again.matched.is_empty(), "{:?}", again.matched);
            assert!(again.conflicts.is_empty(), "a conflict left on the local side is now a kept local change");
            assert!(again.suggestions.is_empty());
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn local_labels_with_the_same_name_are_linked_not_duplicated() {
        let db = Db::open_in_memory();
        db.with(|c| {
            let a = game(c, "Lanterns", Some("v1001"), "2025-01-01T00:00:00Z", None);
            label(c, a, "Finished");
            let pv = preview(c, &list())?;
            // First sync, both sides have labels and they differ: a conflict, not an overwrite.
            let labels = pv.conflicts[0].changes.iter().find(|ch| ch.key == "labels").unwrap();
            assert!(labels.conflict);
            assert_eq!(labels.local.as_deref(), Some("Finished"), "matched by name");
            let map = ensure_labels(c, &list().labels)?;
            let n: i64 = c.query_row("SELECT COUNT(*) FROM labels WHERE name LIKE 'Finished%'", [], |r| r.get(0))?;
            assert_eq!(n, 1);
            assert!(map.contains_key(&2));
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn pending_lists_every_difference_with_the_write_to_fix_it() {
        use crate::vndb::writeback::Change;
        let db = Db::open_in_memory();
        db.with(|c| {
            let a = game(c, "Lanterns", Some("v1001"), "2025-01-01T00:00:00Z", None);
            c.execute("UPDATE games SET vote = 90, finished = '2025-04-10' WHERE id = ?1", [a])?; // started: none locally
            c.execute("INSERT INTO labels (name, vndb_label_id) VALUES ('Finished', 2), ('Playing', 1), ('Voted', 7)", [])?;
            for l in ["Finished", "Playing", "Voted"] {
                label(c, a, l);
            }
            for (rid, st) in [("r5001", 1), ("r5009", 2)] {
                c.execute("INSERT INTO vndb_releases (id, title, raw_json, fetched_at) VALUES (?1, ?1, '{}', 'x')", [rid])?;
                c.execute("INSERT INTO vndb_release_vns (release_id, vn_id, rtype) VALUES (?1, 'v1001', 'complete')", [rid])?;
                c.execute("INSERT INTO release_ownership (release_id, status, local_modified_at) VALUES (?1, ?2, 'x')", params![rid, st])?;
            }
            // A library VN that isn't on the list at all, with dates (e.g. a freeware VN tracked only locally).
            let k = game(c, "Not on list", Some("v2000"), "2025-01-01T00:00:00Z", None);
            c.execute("UPDATE games SET started = '2024-12-01', finished = '2024-12-20' WHERE id = ?1", [k])?;
            game(c, "Unmatched", None, "2025-01-01T00:00:00Z", None);

            let p = pending(c, &list())?;
            let get = |gid: i64, key: &str| p.iter().find(|x| x.game_id == gid && x.key == key).cloned();
            let v = get(a, "vote").unwrap();
            assert_eq!((v.local.as_deref(), v.remote.as_deref(), v.suggested), (Some("9"), Some("8.5"), true));
            assert_eq!(v.change, Change::Vote { game_id: a, vote: Some(90) });
            let s = get(a, "started").unwrap();
            assert!(!s.suggested, "clearing VNDB's date starts unticked");
            assert!(s.blocked.as_deref().is_some_and(|b| b.contains("can't clear dates")), "and can't be sent at all");
            assert!(v.blocked.is_none(), "a score can be cleared or set");
            assert!(get(a, "finished").is_none(), "same on both sides");
            let l = get(a, "labels").unwrap();
            assert_eq!(l.change, Change::Labels { game_id: a, added: vec!["Playing".into()], removed: vec![] });
            assert_eq!(l.remote.as_deref(), Some("Finished"), "Voted and VNDB-only labels (Comfy, not linked here) are left out");
            let r1 = get(a, "release:r5001").unwrap();
            assert_eq!((r1.local.as_deref(), r1.remote.as_deref()), (Some("Pending"), Some("Obtained")));
            let r9 = get(a, "release:r5009").unwrap();
            assert_eq!((r9.remote.as_deref(), r9.suggested), (Some("Not on my list"), true));
            assert_eq!(r9.change, Change::Release { release_id: "r5009".into(), status: Some(2) });
            let ks: Vec<&str> = p.iter().filter(|x| x.game_id == k).map(|x| x.key.as_str()).collect();
            assert_eq!(ks, ["started", "finished"]);
            assert!(p.iter().all(|x| x.key != "notes"), "notes are never sent");
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn title_similarity() {
        assert_eq!(similarity("Paper Planets!", "paper planets"), 1.0);
        assert!(similarity("Muv-Luv Alternative", "Muv Luv Alternative Total Eclipse") > 0.6);
        assert!(similarity("星見湾のランタン", "星見湾のランタン 完全版") > 0.8);
        assert!(similarity("Clockwork", "Velvet Midnight") < 0.3);
        let hits = vec![json!({"id": "v9", "title": "Snowbound Express"}), json!({"id": "v8", "title": "Snowbound"})];
        let s = suggest_from_search(1, "Snowbound Express", None, &hits, &|_| false).unwrap();
        assert_eq!((s.vn_id.as_str(), s.accept), ("v9", true));
        assert!(suggest_from_search(1, "Snowbound Express", None, &hits, &|id| id == "v9").unwrap().vn_id == "v8");
    }
}
