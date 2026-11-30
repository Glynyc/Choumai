//! Writes VNDB API objects into the rebuildable `vndb_*` cache tables.
//! Each table keeps a few query columns plus the full object in `raw_json`.

use rusqlite::{params, Connection};
use serde_json::Value;

use crate::error::AppResult;
use crate::util::now;

fn s(v: &Value) -> Option<&str> {
    v.as_str()
}

fn b(v: &Value) -> Option<bool> {
    v.as_bool()
}

/// Upserts an image's metadata. Keeps an existing `local_path` unless the URL changed.
pub fn upsert_image(c: &Connection, img: &Value) -> AppResult<Option<String>> {
    let (Some(id), Some(url)) = (s(&img["id"]), s(&img["url"])) else { return Ok(None) };
    let dims = img["dims"].as_array();
    let w = dims.and_then(|d| d.first()).and_then(Value::as_i64);
    let h = dims.and_then(|d| d.get(1)).and_then(Value::as_i64);
    c.execute(
        "INSERT INTO vndb_images (id, url, sexual, violence, width, height) VALUES (?1, ?2, ?3, ?4, ?5, ?6)
         ON CONFLICT(id) DO UPDATE SET
           local_path = CASE WHEN vndb_images.url = excluded.url THEN vndb_images.local_path END,
           url = excluded.url, sexual = excluded.sexual, violence = excluded.violence,
           width = excluded.width, height = excluded.height",
        params![id, url, img["sexual"].as_f64().unwrap_or(0.0), img["violence"].as_f64().unwrap_or(0.0), w, h],
    )?;
    Ok(Some(id.to_string()))
}

pub fn store_vn(c: &Connection, v: &Value) -> AppResult<()> {
    let id = s(&v["id"]).unwrap_or_default();
    let image_id = if v["image"].is_object() { upsert_image(c, &v["image"])? } else { None };
    c.execute(
        "INSERT INTO vndb_vns (id, title, alttitle, olang, released, length_minutes, rating, image_id, raw_json, fetched_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
         ON CONFLICT(id) DO UPDATE SET title = excluded.title, alttitle = excluded.alttitle, olang = excluded.olang,
           released = excluded.released, length_minutes = excluded.length_minutes, rating = excluded.rating,
           image_id = excluded.image_id, raw_json = excluded.raw_json, fetched_at = excluded.fetched_at",
        params![
            id,
            s(&v["title"]).unwrap_or(id),
            s(&v["alttitle"]),
            s(&v["olang"]),
            s(&v["released"]),
            v["length_minutes"].as_i64(),
            v["rating"].as_f64(),
            image_id,
            v.to_string(),
            now()
        ],
    )?;
    c.execute("DELETE FROM vndb_vn_staff WHERE vn_id = ?1", [id])?;
    for st in v["staff"].as_array().into_iter().flatten() {
        let Some(sid) = s(&st["id"]) else { continue };
        // Placeholder until /staff fills in the details; never overwrites a full entry.
        c.execute(
            "INSERT INTO vndb_staff (id, name, original, raw_json, fetched_at) VALUES (?1, ?2, ?3, '{}', ?4)
             ON CONFLICT(id) DO NOTHING",
            params![sid, s(&st["name"]).unwrap_or(sid), s(&st["original"]), now()],
        )?;
        c.execute(
            "INSERT OR IGNORE INTO vndb_vn_staff (vn_id, staff_id, role, note) VALUES (?1, ?2, ?3, ?4)",
            params![id, sid, s(&st["role"]).unwrap_or("staff"), s(&st["note"])],
        )?;
    }
    Ok(())
}

/// Drops release/character links for these VNs before a refresh re-adds them,
/// so entries removed on VNDB disappear locally too.
pub fn clear_links(c: &Connection, vn_ids: &[String]) -> AppResult<()> {
    for id in vn_ids {
        c.execute("DELETE FROM vndb_release_vns WHERE vn_id = ?1", [id])?;
        c.execute("DELETE FROM vndb_vn_characters WHERE vn_id = ?1", [id])?;
    }
    Ok(())
}

pub fn store_release(c: &Connection, r: &Value) -> AppResult<()> {
    let id = s(&r["id"]).unwrap_or_default();
    for img in r["images"].as_array().into_iter().flatten() {
        upsert_image(c, img)?;
    }
    c.execute(
        "INSERT INTO vndb_releases (id, title, released, minage, official, patch, freeware, raw_json, fetched_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
         ON CONFLICT(id) DO UPDATE SET title = excluded.title, released = excluded.released, minage = excluded.minage,
           official = excluded.official, patch = excluded.patch, freeware = excluded.freeware,
           raw_json = excluded.raw_json, fetched_at = excluded.fetched_at",
        params![
            id,
            s(&r["title"]).unwrap_or(id),
            s(&r["released"]),
            r["minage"].as_i64(),
            b(&r["official"]),
            b(&r["patch"]),
            b(&r["freeware"]),
            r.to_string(),
            now()
        ],
    )?;
    for v in r["vns"].as_array().into_iter().flatten() {
        if let Some(vid) = s(&v["id"]) {
            c.execute(
                "INSERT INTO vndb_release_vns (release_id, vn_id, rtype) VALUES (?1, ?2, ?3)
                 ON CONFLICT(release_id, vn_id) DO UPDATE SET rtype = excluded.rtype",
                params![id, vid, s(&v["rtype"]).unwrap_or("complete")],
            )?;
        }
    }
    Ok(())
}

pub fn store_character(c: &Connection, ch: &Value) -> AppResult<()> {
    let id = s(&ch["id"]).unwrap_or_default();
    let image_id = if ch["image"].is_object() { upsert_image(c, &ch["image"])? } else { None };
    c.execute(
        "INSERT INTO vndb_characters (id, name, original, image_id, raw_json, fetched_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6)
         ON CONFLICT(id) DO UPDATE SET name = excluded.name, original = excluded.original, image_id = excluded.image_id,
           raw_json = excluded.raw_json, fetched_at = excluded.fetched_at",
        params![id, s(&ch["name"]).unwrap_or(id), s(&ch["original"]), image_id, ch.to_string(), now()],
    )?;
    for v in ch["vns"].as_array().into_iter().flatten() {
        let Some(vid) = s(&v["id"]) else { continue };
        // A character can appear once per release of the same VN; keep the most prominent role.
        c.execute(
            "INSERT INTO vndb_vn_characters (vn_id, character_id, role, spoiler) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(vn_id, character_id) DO UPDATE SET
               role = CASE WHEN instr('main primary side appears', excluded.role) < instr('main primary side appears', vndb_vn_characters.role)
                           THEN excluded.role ELSE vndb_vn_characters.role END,
               spoiler = min(spoiler, excluded.spoiler)",
            params![vid, id, s(&v["role"]).unwrap_or("appears"), v["spoiler"].as_i64().unwrap_or(0)],
        )?;
    }
    Ok(())
}

pub fn store_staff(c: &Connection, st: &Value) -> AppResult<()> {
    let id = s(&st["id"]).unwrap_or_default();
    c.execute(
        "INSERT INTO vndb_staff (id, name, original, raw_json, fetched_at) VALUES (?1, ?2, ?3, ?4, ?5)
         ON CONFLICT(id) DO UPDATE SET name = excluded.name, original = excluded.original,
           raw_json = excluded.raw_json, fetched_at = excluded.fetched_at",
        params![id, s(&st["name"]).unwrap_or(id), s(&st["original"]), st.to_string(), now()],
    )?;
    Ok(())
}

/// Images still to download: VN covers, character images and release package fronts.
pub fn images_to_download(c: &Connection) -> AppResult<Vec<(String, String)>> {
    let mut stmt = c.prepare(
        "SELECT id, url FROM vndb_images i WHERE local_path IS NULL AND (
           EXISTS (SELECT 1 FROM vndb_vns v WHERE v.image_id = i.id)
           OR EXISTS (SELECT 1 FROM vndb_characters ch WHERE ch.image_id = i.id)
           OR EXISTS (SELECT 1 FROM vndb_releases r, json_each(r.raw_json, '$.images') j
                      WHERE json_extract(j.value, '$.id') = i.id AND json_extract(j.value, '$.type') = 'pkgfront'))
         ORDER BY id",
    )?;
    let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
    Ok(rows.collect::<Result<_, _>>()?)
}

pub fn set_image_path(c: &Connection, id: &str, path: &str) -> AppResult<()> {
    c.execute("UPDATE vndb_images SET local_path = ?2, download_error = NULL WHERE id = ?1", params![id, path])?;
    Ok(())
}

pub fn set_image_error(c: &Connection, id: &str, error: &str) -> AppResult<()> {
    let short: String = error.chars().take(300).collect();
    c.execute("UPDATE vndb_images SET download_error = ?2 WHERE id = ?1", params![id, short])?;
    Ok(())
}
