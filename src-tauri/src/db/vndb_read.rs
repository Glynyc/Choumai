//! Reads the VNDB cache for the detail view. Only local data: works offline.

use std::collections::BTreeMap;

use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
use serde_json::Value;

use crate::error::AppResult;
use crate::vndb::bbcode;

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ImageRef {
    pub id: String,
    pub url: String,
    /// Downloaded file, if any; served via the asset protocol.
    pub local_path: Option<String>,
    /// VNDB averages, 0 (safe) ..= 2 (explicit / brutal).
    pub sexual: f64,
    pub violence: f64,
    /// Why the last download failed (shown with a Retry button).
    pub error: Option<String>,
}

pub fn image(c: &Connection, id: Option<&str>) -> AppResult<Option<ImageRef>> {
    let Some(id) = id else { return Ok(None) };
    Ok(c.query_row("SELECT id, url, local_path, sexual, violence, download_error FROM vndb_images WHERE id = ?1", [id], |r| {
        Ok(ImageRef {
            id: r.get(0)?,
            url: r.get(1)?,
            local_path: r.get(2)?,
            sexual: r.get(3)?,
            violence: r.get(4)?,
            error: r.get(5)?,
        })
    })
    .optional()?)
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TagInfo {
    pub name: String,
    pub rating: f64,
    /// 0 none, 1 minor, 2 major.
    pub spoiler: i64,
    /// VNDB category: "cont" (content), "ero" (sexual content) or "tech" (technical).
    pub category: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StaffEntry {
    pub id: String,
    pub name: String,
    pub original: Option<String>,
    pub note: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StaffGroup {
    pub role: String,
    pub people: Vec<StaffEntry>,
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VnExtras {
    pub description_html: Option<String>,
    pub tags: Vec<TagInfo>,
    pub developers: Vec<String>,
    pub staff: Vec<StaffGroup>,
    pub cover: Option<ImageRef>,
    pub fetched_at: Option<String>,
}

const STAFF_ROLE_ORDER: &[&str] = &["scenario", "director", "chardesign", "art", "music", "songs", "translator", "editor", "qa", "staff"];

pub fn role_label(role: &str) -> &str {
    match role {
        "scenario" => "Scenario",
        "director" => "Director",
        "chardesign" => "Character design",
        "art" => "Artist",
        "music" => "Composer",
        "songs" => "Vocals",
        "translator" => "Translator",
        "editor" => "Editor",
        "qa" => "Quality assurance",
        _ => "Staff",
    }
}

pub fn vn_extras(c: &Connection, vn_id: &str) -> AppResult<VnExtras> {
    let row: Option<(String, Option<String>, String)> = c
        .query_row("SELECT raw_json, image_id, fetched_at FROM vndb_vns WHERE id = ?1", [vn_id], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?))
        })
        .optional()?;
    let Some((raw, image_id, fetched_at)) = row else { return Ok(VnExtras::default()) };
    let v: Value = serde_json::from_str(&raw)?;

    let mut tags: Vec<TagInfo> = v["tags"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|t| {
            Some(TagInfo {
                name: t["name"].as_str()?.to_owned(),
                rating: t["rating"].as_f64().unwrap_or(0.0),
                spoiler: t["spoiler"].as_i64().unwrap_or(0),
                category: t["category"].as_str().unwrap_or("cont").to_owned(),
            })
        })
        .collect();
    tags.sort_by(|a, b| b.rating.total_cmp(&a.rating));

    let developers = v["developers"].as_array().into_iter().flatten().filter_map(|d| d["name"].as_str().map(String::from)).collect();

    let mut by_role: BTreeMap<usize, (String, Vec<StaffEntry>)> = BTreeMap::new();
    let mut stmt = c.prepare(
        "SELECT vs.role, s.id, s.name, s.original, vs.note FROM vndb_vn_staff vs JOIN vndb_staff s ON s.id = vs.staff_id
         WHERE vs.vn_id = ?1 ORDER BY s.name COLLATE NOCASE",
    )?;
    let rows = stmt.query_map([vn_id], |r| {
        Ok((r.get::<_, String>(0)?, StaffEntry { id: r.get(1)?, name: r.get(2)?, original: r.get(3)?, note: r.get(4)? }))
    })?;
    for row in rows {
        let (role, e) = row?;
        let rank = STAFF_ROLE_ORDER.iter().position(|r| *r == role).unwrap_or(STAFF_ROLE_ORDER.len());
        by_role.entry(rank).or_insert_with(|| (role_label(&role).to_owned(), vec![])).1.push(e);
    }

    Ok(VnExtras {
        description_html: v["description"].as_str().map(bbcode::to_html),
        tags,
        developers,
        staff: by_role.into_values().map(|(role, people)| StaffGroup { role, people }).collect(),
        cover: image(c, image_id.as_deref())?,
        fetched_at: Some(fetched_at),
    })
}

// ── Releases ─────────────────────────────────────────────────────────────────

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReleaseLang {
    pub lang: String,
    pub title: Option<String>,
    pub mtl: bool,
    pub main: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExtLink {
    pub url: String,
    pub label: String,
    /// VNDB's site key, e.g. "jastusa", "steam", "dlsite".
    pub name: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Producer {
    pub name: String,
    pub developer: bool,
    pub publisher: bool,
}

#[derive(Debug, Clone, Default, Serialize, serde::Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Ownership {
    /// VNDB rlist status 0..=4, `None` = not on my list.
    pub status: Option<i64>,
    pub obtained_from_store: Option<String>,
    pub obtained_from_url: Option<String>,
    #[serde(default)]
    pub notes: String,
    /// `None` unknown, 0 DRM-free, 1 DRM.
    pub drm: Option<i64>,
    #[serde(default)]
    pub drm_note: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReleaseInfo {
    pub id: String,
    pub title: String,
    pub alttitle: Option<String>,
    pub released: Option<String>,
    pub minage: Option<i64>,
    pub patch: bool,
    pub freeware: bool,
    pub official: bool,
    /// `None` = VNDB doesn't know.
    pub uncensored: Option<bool>,
    pub has_ero: bool,
    pub languages: Vec<ReleaseLang>,
    pub platforms: Vec<String>,
    /// complete | partial | trial (for this game's VN).
    pub rtype: String,
    pub producers: Vec<Producer>,
    pub extlinks: Vec<ExtLink>,
    pub pkgfront: Option<ImageRef>,
    pub ownership: Option<Ownership>,
    /// Active installs linked to this release.
    pub install_ids: Vec<i64>,
    /// For patch releases: installs it's applied to.
    pub applied_to: Vec<i64>,
}

fn release_from_raw(c: &Connection, raw: &Value, rtype: String) -> AppResult<ReleaseInfo> {
    let id = raw["id"].as_str().unwrap_or_default().to_owned();
    let arr = |k: &str| raw[k].as_array().cloned().unwrap_or_default();
    let pkgfront = arr("images").iter().find(|i| i["type"] == "pkgfront").and_then(|i| i["id"].as_str().map(String::from));
    Ok(ReleaseInfo {
        title: raw["title"].as_str().unwrap_or(&id).to_owned(),
        alttitle: raw["alttitle"].as_str().map(String::from),
        released: raw["released"].as_str().map(String::from),
        minage: raw["minage"].as_i64(),
        patch: raw["patch"].as_bool().unwrap_or(false),
        freeware: raw["freeware"].as_bool().unwrap_or(false),
        official: raw["official"].as_bool().unwrap_or(true),
        uncensored: raw["uncensored"].as_bool(),
        has_ero: raw["has_ero"].as_bool().unwrap_or(false),
        languages: arr("languages")
            .iter()
            .filter_map(|l| {
                Some(ReleaseLang {
                    lang: l["lang"].as_str()?.to_owned(),
                    title: l["title"].as_str().map(String::from),
                    mtl: l["mtl"].as_bool().unwrap_or(false),
                    main: l["main"].as_bool().unwrap_or(false),
                })
            })
            .collect(),
        platforms: arr("platforms").iter().filter_map(|p| p.as_str().map(String::from)).collect(),
        rtype,
        producers: arr("producers")
            .iter()
            .filter_map(|p| {
                Some(Producer {
                    name: p["name"].as_str()?.to_owned(),
                    developer: p["developer"].as_bool().unwrap_or(false),
                    publisher: p["publisher"].as_bool().unwrap_or(false),
                })
            })
            .collect(),
        extlinks: arr("extlinks")
            .iter()
            .filter_map(|l| {
                Some(ExtLink {
                    url: l["url"].as_str()?.to_owned(),
                    label: l["label"].as_str().unwrap_or_default().to_owned(),
                    name: l["name"].as_str().unwrap_or_default().to_owned(),
                })
            })
            .collect(),
        pkgfront: image(c, pkgfront.as_deref())?,
        ownership: super::ownership::get(c, &id)?,
        install_ids: ids(c, "SELECT id FROM installs WHERE release_id = ?1 AND archived = 0 ORDER BY id", &id)?,
        applied_to: ids(
            c,
            "SELECT p.install_id FROM install_patches p JOIN installs i ON i.id = p.install_id
             WHERE p.patch_release_id = ?1 AND i.archived = 0 ORDER BY p.install_id",
            &id,
        )?,
        id,
    })
}

fn ids(c: &Connection, sql: &str, id: &str) -> AppResult<Vec<i64>> {
    let mut stmt = c.prepare(sql)?;
    let rows = stmt.query_map([id], |r| r.get(0))?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// All cached releases of a VN, oldest first.
pub fn releases_for_vn(c: &Connection, vn_id: &str) -> AppResult<Vec<ReleaseInfo>> {
    let mut stmt = c.prepare(
        "SELECT r.raw_json, rv.rtype FROM vndb_release_vns rv JOIN vndb_releases r ON r.id = rv.release_id
         WHERE rv.vn_id = ?1 ORDER BY r.released IS NULL, r.released, r.id",
    )?;
    let rows: Vec<(String, String)> = stmt.query_map([vn_id], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<Result<_, _>>()?;
    rows.into_iter().map(|(raw, rtype)| release_from_raw(c, &serde_json::from_str(&raw)?, rtype)).collect()
}

/// Short description used in install names and the info bar.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReleaseBrief {
    pub id: String,
    pub title: String,
    /// Main language first.
    pub languages: Vec<String>,
    pub platforms: Vec<String>,
    pub publisher: Option<String>,
}

pub fn release_brief(c: &Connection, id: &str) -> AppResult<Option<ReleaseBrief>> {
    let raw: Option<String> = c.query_row("SELECT raw_json FROM vndb_releases WHERE id = ?1", [id], |r| r.get(0)).optional()?;
    let Some(raw) = raw else { return Ok(None) };
    let v: Value = serde_json::from_str(&raw)?;
    let mut langs: Vec<(bool, String)> = v["languages"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|l| Some((!l["main"].as_bool().unwrap_or(false), l["lang"].as_str()?.to_owned())))
        .collect();
    langs.sort_by_key(|(not_main, _)| *not_main);
    Ok(Some(ReleaseBrief {
        id: id.to_owned(),
        title: v["title"].as_str().unwrap_or(id).to_owned(),
        languages: langs.into_iter().map(|(_, l)| l).collect(),
        platforms: v["platforms"].as_array().into_iter().flatten().filter_map(|p| p.as_str().map(String::from)).collect(),
        publisher: v["producers"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|p| p["publisher"].as_bool().unwrap_or(false))
            .and_then(|p| p["name"].as_str().map(String::from)),
    }))
}

// ── Characters ───────────────────────────────────────────────────────────────

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Trait {
    pub group: String,
    pub name: String,
    pub spoiler: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CharacterInfo {
    pub id: String,
    pub name: String,
    pub original: Option<String>,
    /// main | primary | side | appears
    pub role: String,
    /// How much of a spoiler the character itself is (0..=2).
    pub spoiler: i64,
    pub image: Option<ImageRef>,
    pub description_html: Option<String>,
    pub aliases: Vec<String>,
    pub traits: Vec<Trait>,
    pub sex: Option<String>,
    pub age: Option<i64>,
    pub birthday: Option<String>,
    pub height: Option<i64>,
    pub blood_type: Option<String>,
}

pub fn characters_for_vn(c: &Connection, vn_id: &str) -> AppResult<Vec<CharacterInfo>> {
    let mut stmt = c.prepare(
        "SELECT ch.raw_json, vc.role, vc.spoiler, ch.image_id FROM vndb_vn_characters vc
         JOIN vndb_characters ch ON ch.id = vc.character_id WHERE vc.vn_id = ?1
         ORDER BY instr('main primary side appears', vc.role), ch.name COLLATE NOCASE",
    )?;
    let rows: Vec<(String, String, i64, Option<String>)> =
        stmt.query_map([vn_id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?.collect::<Result<_, _>>()?;
    rows.into_iter()
        .map(|(raw, role, spoiler, image_id)| {
            let v: Value = serde_json::from_str(&raw)?;
            let birthday = v["birthday"].as_array().and_then(|b| {
                let (m, d) = (b.first()?.as_i64()?, b.get(1)?.as_i64()?);
                Some(format!("{m}/{d}"))
            });
            Ok(CharacterInfo {
                id: v["id"].as_str().unwrap_or_default().to_owned(),
                name: v["name"].as_str().unwrap_or_default().to_owned(),
                original: v["original"].as_str().map(String::from),
                role,
                spoiler,
                image: image(c, image_id.as_deref())?,
                description_html: v["description"].as_str().map(bbcode::to_html),
                aliases: v["aliases"].as_array().into_iter().flatten().filter_map(|a| a.as_str().map(String::from)).collect(),
                traits: v["traits"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|t| {
                        Some(Trait {
                            group: t["group_name"].as_str().unwrap_or_default().to_owned(),
                            name: t["name"].as_str()?.to_owned(),
                            spoiler: t["spoiler"].as_i64().unwrap_or(0),
                        })
                    })
                    .collect(),
                // VNDB: sex = [apparent, real]; only the apparent one is non-spoiler.
                sex: v["sex"].as_array().and_then(|s| s.first()?.as_str().map(String::from)),
                age: v["age"].as_i64(),
                birthday,
                height: v["height"].as_i64(),
                blood_type: v["blood_type"].as_str().map(String::from),
            })
        })
        .collect()
}

/// The VN's original language, for the Releases tab's "my languages".
pub fn olang(c: &Connection, vn_id: &str) -> AppResult<Option<String>> {
    Ok(c.query_row("SELECT olang FROM vndb_vns WHERE id = ?1", params![vn_id], |r| r.get(0)).optional()?.flatten())
}
