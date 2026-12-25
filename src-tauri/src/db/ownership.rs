//! My data about releases (ownership, where I got it, DRM, notes), patches
//! applied to installs, and installs linked to releases.

use std::path::Path;

use rusqlite::{params, Connection, OptionalExtension};

use super::installs::{self, NewInstall};
use super::vndb_read::{self, Ownership};
use crate::error::{AppError, AppResult};
use crate::util::now;

pub fn get(c: &Connection, release_id: &str) -> AppResult<Option<Ownership>> {
    Ok(c.query_row(
        "SELECT status, obtained_from_store, obtained_from_url, notes, drm, drm_note FROM release_ownership WHERE release_id = ?1",
        [release_id],
        |r| {
            Ok(Ownership {
                status: r.get(0)?,
                obtained_from_store: r.get(1)?,
                obtained_from_url: r.get(2)?,
                notes: r.get(3)?,
                drm: r.get(4)?,
                drm_note: r.get(5)?,
            })
        },
    )
    .optional()?)
}

fn clean(s: &Option<String>) -> Option<String> {
    s.as_deref().map(str::trim).filter(|s| !s.is_empty()).map(String::from)
}

/// Saves ownership details. An all-empty record (not on my list, nothing noted) is removed.
pub fn set(c: &Connection, release_id: &str, o: &Ownership) -> AppResult<()> {
    if o.status.is_some_and(|s| !(0..=4).contains(&s)) || o.drm.is_some_and(|d| !(0..=1).contains(&d)) {
        return Err(AppError::msg("Invalid ownership value"));
    }
    if let Some(url) = clean(&o.obtained_from_url) {
        let l = url.to_ascii_lowercase();
        if !(l.starts_with("https://") || l.starts_with("http://")) {
            return Err(AppError::msg("The link must start with http:// or https://"));
        }
    }
    let empty = o.status.is_none()
        && clean(&o.obtained_from_store).is_none()
        && clean(&o.obtained_from_url).is_none()
        && o.notes.trim().is_empty()
        && o.drm.is_none()
        && o.drm_note.trim().is_empty();
    if empty {
        c.execute("DELETE FROM release_ownership WHERE release_id = ?1", [release_id])?;
        return Ok(());
    }
    c.execute(
        "INSERT INTO release_ownership (release_id, status, obtained_from_store, obtained_from_url, notes, drm, drm_note, local_modified_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
         ON CONFLICT(release_id) DO UPDATE SET status = excluded.status, obtained_from_store = excluded.obtained_from_store,
           obtained_from_url = excluded.obtained_from_url, notes = excluded.notes, drm = excluded.drm,
           drm_note = excluded.drm_note, local_modified_at = excluded.local_modified_at",
        params![
            release_id,
            o.status,
            clean(&o.obtained_from_store),
            clean(&o.obtained_from_url),
            o.notes.trim(),
            o.drm,
            o.drm_note.trim(),
            now()
        ],
    )?;
    Ok(())
}

/// Install name for a release: its title; if another active install of the game
/// already has that name, add language · platform · publisher, then a number.
pub fn release_install_name(c: &Connection, game_id: i64, release_id: &str, exclude: Option<i64>) -> AppResult<String> {
    let brief = vndb_read::release_brief(c, release_id)?;
    let taken = installs::active_names(c, game_id, exclude)?;
    let taken_refs: Vec<&str> = taken.iter().map(String::as_str).collect();
    let Some(b) = brief else { return Ok(installs::unique_name(&taken_refs, release_id)) };
    if !taken_refs.iter().any(|t| t.eq_ignore_ascii_case(&b.title)) {
        return Ok(b.title);
    }
    let parts: Vec<String> = [b.languages.first().map(|l| crate::util::language_name(l)), b.platforms.first().map(|p| crate::util::platform_name(p)), b.publisher.clone()]
        .into_iter()
        .flatten()
        .collect();
    let base = if parts.is_empty() { b.title } else { format!("{} ({})", b.title, parts.join(" · ")) };
    Ok(installs::unique_name(&taken_refs, &base))
}

/// "Set install location" on a release: a new install linked to it.
pub fn add_release_install(c: &Connection, game_id: i64, release_id: &str, exe_path: &str) -> AppResult<i64> {
    let name = release_install_name(c, game_id, release_id, None)?;
    let id = installs::add(c, game_id, &NewInstall { exe_path: exe_path.to_owned(), name: Some(name) })?;
    c.execute("UPDATE installs SET release_id = ?2 WHERE id = ?1", params![id, release_id])?;
    Ok(id)
}

/// "Use Steam" on a release with a Steam store link: a new Steam install linked to it.
pub fn add_release_steam_install(c: &Connection, game_id: i64, release_id: &str, app_id: u32) -> AppResult<i64> {
    let name = release_install_name(c, game_id, release_id, None)?;
    let id = installs::add_steam(c, game_id, app_id, Some(&name))?;
    c.execute("UPDATE installs SET release_id = ?2 WHERE id = ?1", params![id, release_id])?;
    Ok(id)
}

/// Links (or unlinks) an existing install; linking renames it after the release.
pub fn link_install(c: &Connection, install_id: i64, release_id: Option<&str>) -> AppResult<()> {
    let inst = installs::get(c, install_id)?;
    match release_id {
        Some(rid) => {
            let name = release_install_name(c, inst.game_id, rid, Some(install_id))?;
            c.execute("UPDATE installs SET release_id = ?2, name = ?3 WHERE id = ?1", params![install_id, rid, name])?;
        }
        None => {
            let names = installs::active_names(c, inst.game_id, Some(install_id))?;
            let refs: Vec<&str> = names.iter().map(String::as_str).collect();
            let name = installs::unique_name(&refs, &installs::default_name(Path::new(&inst.exe_path)));
            c.execute("UPDATE installs SET release_id = NULL, name = ?2 WHERE id = ?1", params![install_id, name])?;
        }
    }
    Ok(())
}

/// "Applied to": which installs of `game_id` a patch release is applied to.
pub fn set_patch_applied(c: &Connection, game_id: i64, patch_release_id: &str, install_ids: &[i64]) -> AppResult<()> {
    let is_patch: Option<bool> =
        c.query_row("SELECT patch FROM vndb_releases WHERE id = ?1", [patch_release_id], |r| r.get(0)).optional()?.flatten();
    if is_patch != Some(true) {
        return Err(AppError::msg("Only patch releases can be applied to an install"));
    }
    c.execute(
        "DELETE FROM install_patches WHERE patch_release_id = ?1 AND install_id IN (SELECT id FROM installs WHERE game_id = ?2)",
        params![patch_release_id, game_id],
    )?;
    for id in install_ids {
        let owner: Option<i64> = c.query_row("SELECT game_id FROM installs WHERE id = ?1", [id], |r| r.get(0)).optional()?;
        if owner != Some(game_id) {
            return Err(AppError::msg(format!("Install {id} doesn't belong to this game")));
        }
        c.execute("INSERT INTO install_patches (install_id, patch_release_id) VALUES (?1, ?2)", params![id, patch_release_id])?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::{games, vndb_cache, vndb_read, Db};
    use crate::vndb::fetch::tests::fixture_db;

    /// The fixture cache plus a library game matched to v11 (Fate/stay night).
    async fn game_v11() -> (Db, i64) {
        let db = fixture_db().await;
        let id = db
            .with(|c| {
                let id = games::create(c, "Fate/stay night", None)?;
                c.execute("UPDATE games SET vndb_id = 'v11' WHERE id = ?1", [id])?;
                Ok(id)
            })
            .unwrap();
        (db, id)
    }

    #[tokio::test(start_paused = true)]
    async fn detail_renders_from_cache_only() {
        // fixture_db's fake transport is gone: everything below is local reads.
        let (db, id) = game_v11().await;
        let d = db.with(|c| games::detail(c, id)).unwrap();
        assert!(d.vndb.description_html.as_deref().unwrap().contains("Placeholder description for tests (v11)"));
        assert!(!d.vndb.tags.is_empty() && !d.vndb.staff.is_empty() && !d.vndb.developers.is_empty());
        assert_eq!(d.vndb.cover.as_ref().unwrap().id, "cv89071");
        assert_eq!(d.olang.as_deref(), Some("ja"));
        let rels = db.with(|c| vndb_read::releases_for_vn(c, "v11")).unwrap();
        assert_eq!(rels.len(), 72);
        let chars = db.with(|c| vndb_read::characters_for_vn(c, "v11")).unwrap();
        assert_eq!(chars.len(), 31);
        assert_eq!(chars[0].role, "main", "most prominent role first");
    }

    #[tokio::test(start_paused = true)]
    async fn nsfw_flags_reach_the_cover() {
        let (db, id) = game_v11().await;
        // Simulate VNDB re-rating the cover image.
        db.with(|c| {
            vndb_cache::upsert_image(
                c,
                &serde_json::json!({ "id": "cv89071", "url": "https://t.vndb.org/cv/71/89071.jpg", "sexual": 1.6, "violence": 0.4 }),
            )?;
            Ok(())
        })
        .unwrap();
        let s = db.with(|c| games::summary(c, id)).unwrap();
        let cover = s.cover.unwrap();
        assert_eq!((cover.sexual, cover.violence), (1.6, 0.4));
        let chars = db.with(|c| vndb_read::characters_for_vn(c, "v11")).unwrap();
        assert!(chars.iter().filter_map(|c| c.image.as_ref()).all(|i| i.sexual >= 0.0));
    }

    #[tokio::test(start_paused = true)]
    async fn set_install_location_links_release_and_names_it() {
        let (db, gid) = game_v11().await;
        let (a, b) = db
            .with(|c| Ok((add_release_install(c, gid, "r349", "/fake/a/fsn.exe")?, add_release_install(c, gid, "r351", "/fake/b/fsn.exe")?)))
            .unwrap();
        let d = db.with(|c| games::detail(c, gid)).unwrap();
        let ia = d.installs.iter().find(|i| i.id == a).unwrap();
        let ib = d.installs.iter().find(|i| i.id == b).unwrap();
        assert_eq!(ia.release_id.as_deref(), Some("r349"));
        assert_eq!(ia.name, "Fate/Stay Night - Trial Edition");
        assert_eq!(ib.name, "Fate/Stay Night - Trial Edition (English · Windows · insani)");
        assert_eq!(ib.release.as_ref().unwrap().languages, vec!["en"]);
        let rels = db.with(|c| vndb_read::releases_for_vn(c, "v11")).unwrap();
        assert_eq!(rels.iter().find(|r| r.id == "r351").unwrap().install_ids, vec![b]);
    }

    #[tokio::test(start_paused = true)]
    async fn unlinked_install_can_be_linked_and_unlinked() {
        let (db, gid) = game_v11().await;
        let iid = db.with(|c| installs::add(c, gid, &NewInstall { exe_path: "/fake/FSN/fsn.exe".into(), name: None })).unwrap();
        let i = db.with(|c| installs::get(c, iid)).unwrap();
        assert!(i.release_id.is_none() && i.release.is_none(), "folder-scan installs start unlinked");
        assert_eq!(i.name, "FSN");
        db.with(|c| link_install(c, iid, Some("r351"))).unwrap();
        assert_eq!(db.with(|c| installs::get(c, iid)).unwrap().name, "Fate/Stay Night - Trial Edition");
        db.with(|c| link_install(c, iid, None)).unwrap();
        let i = db.with(|c| installs::get(c, iid)).unwrap();
        assert_eq!((i.release_id, i.name.as_str()), (None, "FSN"));
    }

    #[tokio::test(start_paused = true)]
    async fn patches_apply_to_installs_and_show_in_the_install() {
        let (db, gid) = game_v11().await;
        let iid = db.with(|c| add_release_install(c, gid, "r349", "/fake/a/fsn.exe")).unwrap();
        db.with(|c| set_patch_applied(c, gid, "r428", &[iid])).unwrap();
        let i = db.with(|c| installs::get(c, iid)).unwrap();
        assert_eq!(i.patches.iter().map(|p| p.id.as_str()).collect::<Vec<_>>(), ["r428"]);
        let rels = db.with(|c| vndb_read::releases_for_vn(c, "v11")).unwrap();
        assert_eq!(rels.iter().find(|r| r.id == "r428").unwrap().applied_to, vec![iid]);
        // Not a patch / not this game's install.
        assert!(db.with(|c| set_patch_applied(c, gid, "r351", &[iid])).is_err());
        let other = db.with(|c| games::create(c, "Other", None)).unwrap();
        assert!(db.with(|c| set_patch_applied(c, other, "r428", &[iid])).is_err());
        // Unapplying clears it.
        db.with(|c| set_patch_applied(c, gid, "r428", &[])).unwrap();
        assert!(db.with(|c| installs::get(c, iid)).unwrap().patches.is_empty());
    }

    #[tokio::test(start_paused = true)]
    async fn ownership_round_trip_validation_and_cleanup() {
        let (db, _) = game_v11().await;
        let o = Ownership {
            status: Some(2),
            obtained_from_store: Some(" jastusa ".into()),
            obtained_from_url: Some("https://jastusa.com/my-library".into()),
            notes: "Boxed".into(),
            drm: Some(0),
            drm_note: String::new(),
        };
        db.with(|c| set(c, "r351", &o)).unwrap();
        let got = db.with(|c| get(c, "r351")).unwrap().unwrap();
        assert_eq!(got.obtained_from_store.as_deref(), Some("jastusa"));
        assert_eq!(got.status, Some(2));
        // Owned-without-list-status is allowed (notes only).
        db.with(|c| set(c, "r349", &Ownership { notes: "Have the disc".into(), ..Default::default() })).unwrap();
        assert_eq!(db.with(|c| get(c, "r349")).unwrap().unwrap().status, None);
        assert!(db.with(|c| set(c, "r1", &Ownership { obtained_from_url: Some("javascript:x".into()), ..Default::default() })).is_err());
        assert!(db.with(|c| set(c, "r1", &Ownership { status: Some(7), ..Default::default() })).is_err());
        db.with(|c| set(c, "r349", &Ownership::default())).unwrap();
        assert!(db.with(|c| get(c, "r349")).unwrap().is_none(), "empty record is removed");
    }
    /// 0.5.0: "Use Steam" on a release makes a Steam install linked to it, named like any
    /// other install of that release.
    #[test]
    fn a_release_can_get_a_steam_install() {
        let db = Db::open_in_memory();
        db.with(|c| {
            let g = games::create(c, "G", None)?;
            let id = add_release_steam_install(c, g, "r123", 812560)?;
            let i = installs::get(c, id)?;
            assert_eq!((i.release_id.as_deref(), i.steam_app_id, i.exe_missing), (Some("r123"), Some(812560), false));
            assert_eq!(i.name, "r123", "an uncached release falls back to its ID, as for other installs");
            Ok(())
        })
        .unwrap();
    }
}
