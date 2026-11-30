//! Fetches everything the detail view needs for a set of VNs and writes it to
//! the cache: /vn, then /release and /character (batched by VN), then /staff.
//! Images are downloaded separately (see images.rs).

use serde::Serialize;
use serde_json::{json, Value};

use super::client::{Client, Transport};
use super::filters;
use crate::db::{vndb_cache, Db};
use crate::error::AppResult;

pub const VN_FIELDS: &str = "title, alttitle, titles{lang,title,latin,official,main}, olang, description, \
    image{id,url,sexual,violence,dims}, developers{id,name,original}, released, length_minutes, length, rating, \
    votecount, tags{id,name,rating,spoiler,category}, staff{id,role,note,name,original}, extlinks{url,label,name}";

pub const RELEASE_FIELDS: &str = "title, alttitle, languages{lang,title,latin,mtl,main}, platforms, media{medium,qty}, \
    vns{id,rtype}, producers{id,name,original,developer,publisher}, released, minage, patch, freeware, official, \
    uncensored, has_ero, voiced, extlinks{url,label,name,id}, images{id,type,url,sexual,violence,dims,languages}";

pub const CHARACTER_FIELDS: &str = "name, original, aliases, description, image{id,url,sexual,violence,dims}, \
    blood_type, height, weight, bust, waist, hips, cup, age, birthday, sex, vns{id,role,spoiler}, \
    traits{id,name,group_name,spoiler}";

pub const STAFF_FIELDS: &str = "name, original, lang, gender, description, aliases{aid,name,latin,ismain}, extlinks{url,label,name}";

pub const SEARCH_FIELDS: &str = "title, alttitle, released, olang, developers{name}, image{url,sexual,violence}, rating";

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Progress {
    /// "vn" | "releases" | "characters" | "staff" | "images" | "done"
    pub stage: &'static str,
    pub done: usize,
    pub total: usize,
    pub message: String,
}

/// Refreshes metadata for `vn_ids` (no images). `progress` is called between requests.
pub async fn refresh<T: Transport>(
    client: &Client<T>,
    db: &Db,
    vn_ids: &[String],
    progress: &mut (dyn FnMut(Progress) + Send),
) -> AppResult<()> {
    let batches = filters::batches(vn_ids);
    let total = vn_ids.len();
    let mut done = 0;
    for batch in &batches {
        progress(Progress { stage: "vn", done, total, message: format!("Fetching {} VN(s)…", batch.len()) });
        let vns = client.query_all("/vn", &filters::ids(batch), VN_FIELDS, None).await?;
        progress(Progress { stage: "releases", done, total, message: "Fetching releases…".into() });
        let releases = client.query_all("/release", &filters::by_vn(batch), RELEASE_FIELDS, Some("released")).await?;
        progress(Progress { stage: "characters", done, total, message: "Fetching characters…".into() });
        let chars = client.query_all("/character", &filters::by_vn(batch), CHARACTER_FIELDS, None).await?;

        let staff_ids: Vec<String> = vns
            .iter()
            .flat_map(|v| v["staff"].as_array().cloned().unwrap_or_default())
            .filter_map(|s| s["id"].as_str().map(String::from))
            .collect();
        let mut staff = vec![];
        for sb in filters::batches(&staff_ids) {
            progress(Progress { stage: "staff", done, total, message: "Fetching staff…".into() });
            // /staff has one row per alias; only the main name.
            let f = json!(["and", filters::ids(&sb), ["ismain", "=", 1]]);
            staff.extend(client.query_all("/staff", &f, STAFF_FIELDS, None).await?);
        }

        db.with(|c| {
            let tx = c.transaction()?;
            vndb_cache::clear_links(&tx, batch)?;
            for v in &vns {
                vndb_cache::store_vn(&tx, v)?;
            }
            for r in &releases {
                vndb_cache::store_release(&tx, r)?;
            }
            for ch in &chars {
                vndb_cache::store_character(&tx, ch)?;
            }
            for s in &staff {
                vndb_cache::store_staff(&tx, s)?;
            }
            tx.commit()?;
            Ok(())
        })?;
        done += batch.len();
    }
    progress(Progress { stage: "vn", done, total, message: "Metadata saved.".into() });
    Ok(())
}

/// Title search (or a direct ID) for the Match dialog.
pub async fn search<T: Transport>(client: &Client<T>, query: &str) -> AppResult<Vec<Value>> {
    let filter = match filters::parse_vn_id(query) {
        Some(id) => json!(["id", "=", id]),
        None => json!(["search", "=", query.trim()]),
    };
    let r = client
        .post("/vn", &json!({ "filters": filter, "fields": SEARCH_FIELDS, "sort": "searchrank", "results": 25 }))
        .await
        .or_else(|e| {
            // "searchrank" is only valid with a search filter.
            if filters::parse_vn_id(query).is_some() { Ok(json!({ "results": [] })) } else { Err(e) }
        })?;
    Ok(r["results"].as_array().cloned().unwrap_or_default())
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::vndb::client::tests::Fake;

    fn fixture(name: &str) -> Value {
        let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures").join(name);
        serde_json::from_str(&std::fs::read_to_string(p).unwrap()).unwrap()
    }

    /// Number of /staff batches the vn.json fixture needs.
    fn staff_batches() -> usize {
        let vns = fixture("vn.json");
        let ids: Vec<String> = vns["results"]
            .as_array()
            .unwrap()
            .iter()
            .flat_map(|v| v["staff"].as_array().unwrap().iter().map(|s| s["id"].as_str().unwrap().to_string()))
            .collect();
        filters::batches(&ids).len()
    }

    fn fixture_client() -> Client<Fake> {
        let mut r = vec![Fake::ok(fixture("vn.json")), Fake::ok(fixture("release.json")), Fake::ok(fixture("character.json"))];
        r.extend((0..staff_batches()).map(|_| Fake::ok(fixture("staff.json"))));
        Client::new(Fake::new(r))
    }

    /// A cache filled from the v11 (Fate/stay night) + v17 (Ever17) fixtures.
    pub async fn fixture_db() -> Db {
        let db = Db::open_in_memory();
        let ids = vec!["v11".to_string(), "v17".to_string()];
        refresh(&fixture_client(), &db, &ids, &mut |_| {}).await.unwrap();
        db
    }

    #[tokio::test(start_paused = true)]
    async fn refresh_stores_everything_in_one_batch() {
        let db = Db::open_in_memory();
        let client = fixture_client();
        let ids = vec!["v11".to_string(), "v17".to_string()];
        let mut stages = vec![];
        refresh(&client, &db, &ids, &mut |p| stages.push(p.stage)).await.unwrap();

        // Batched, not per VN: one request each for /vn, /release, /character; /staff per 100 IDs.
        let reqs = client.transport_requests();
        let paths: Vec<&str> = reqs.iter().map(|(p, _)| p.as_str()).collect();
        assert_eq!(&paths[..3], ["/vn", "/release", "/character"]);
        assert_eq!(paths.len(), 3 + staff_batches());
        assert!(paths[3..].iter().all(|p| *p == "/staff"));
        assert_eq!(reqs[1].1["filters"], json!(["vn", "=", ["or", ["id", "=", "v11"], ["id", "=", "v17"]]]));
        assert_eq!(reqs[3].1["filters"][2], json!(["ismain", "=", 1]));
        assert!(stages.contains(&"releases"));

        let count = |sql: &str| db.with(|c| Ok(c.query_row(sql, [], |r| r.get::<_, i64>(0))?)).unwrap();
        assert_eq!(count("SELECT COUNT(*) FROM vndb_vns"), 2);
        assert_eq!(count("SELECT COUNT(*) FROM vndb_releases"), 72);
        assert_eq!(count("SELECT COUNT(*) FROM vndb_release_vns WHERE vn_id = 'v11'"), 72);
        assert_eq!(count("SELECT COUNT(*) FROM vndb_characters"), 31);
        assert!(count("SELECT COUNT(*) FROM vndb_vn_staff") > 0);
        // Covers, character images and package fronts are queued for download; screenshots never.
        let imgs = db.with(|c| vndb_cache::images_to_download(c)).unwrap();
        assert!(imgs.iter().any(|(id, _)| id.starts_with("cv")));
        assert!(imgs.iter().any(|(id, _)| id.starts_with("ch")));
        assert!(imgs.iter().all(|(id, _)| !id.starts_with("sf")));
    }
}
