//! Friends (Phase 9): reads a VNDB user's public list. **No token is ever sent**: the user
//! is resolved with the public `GET /user?q=`, their labels with `GET /ulist_labels?user=`
//! and their list with `POST /ulist` (`user` filter), all unauthenticated, so VNDB returns
//! only what's public. Nothing here writes to VNDB.

use serde_json::{json, Value};

use super::account::{self, OwnAccount};
use super::client::{fail_fast, Client, Transport};
use super::{fetch, filters};
use crate::db::friends::{self, FriendEntry, FriendList};
use crate::db::{games, vndb_cache, Db};
use crate::error::{AppError, AppResult};

pub const FRIEND_ULIST_FIELDS: &str =
    "id, vote, started, finished, added, lastmod, labels.id, releases.id, releases.list_status, vn.title, vn.alttitle";
/// The same without releases, in case VNDB refuses them for an anonymous request.
const FRIEND_ULIST_FIELDS_NO_RELEASES: &str = "id, vote, started, finished, added, lastmod, labels.id, vn.title, vn.alttitle";
/// Friend-only VNs (not in my library) are re-fetched after this many days.
pub const STALE_DAYS: i64 = 30;

/// `u123`, a vndb.org/u123 link, or a username → what to send to `GET /user?q=`.
pub fn parse_user(input: &str) -> AppResult<String> {
    let s = input.trim();
    let s = s.split_once("vndb.org/").map(|(_, rest)| rest).unwrap_or(s);
    let s = s.trim_end_matches('/').split(['/', '?', '#']).next().unwrap_or("").trim();
    let valid = !s.is_empty() && s.len() <= 30 && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
    if !valid {
        return Err(AppError::msg("Enter a VNDB username, a user ID like u123, or a link to their vndb.org profile."));
    }
    Ok(s.to_owned())
}

/// Resolves a username or user ID to (user ID, username).
pub async fn resolve_user<T: Transport>(client: &Client<T>, input: &str) -> AppResult<(String, String)> {
    let q = parse_user(input)?;
    let r = client.get(&format!("/user?q={q}")).await?;
    let u = &r[q.as_str()];
    match (u["id"].as_str(), u["username"].as_str()) {
        (Some(id), Some(name)) => Ok((id.to_owned(), name.to_owned())),
        _ => Err(AppError::msg(format!("VNDB has no user “{q}”."))),
    }
}

fn text(v: &Value) -> Option<String> {
    v.as_str().map(str::trim).filter(|s| !s.is_empty()).map(String::from)
}

fn parse_entry(v: &Value) -> Option<FriendEntry> {
    let vn_id = filters::parse_vn_id(v["id"].as_str()?)?;
    Some(FriendEntry {
        title: text(&v["vn"]["title"]).unwrap_or_else(|| vn_id.clone()),
        alttitle: text(&v["vn"]["alttitle"]),
        vote: v["vote"].as_i64().filter(|x| (10..=100).contains(x)),
        started: games::clean_date(v["started"].as_str()).ok().flatten(),
        finished: games::clean_date(v["finished"].as_str()).ok().flatten(),
        labels: v["labels"].as_array().into_iter().flatten().filter_map(|l| l["id"].as_i64()).collect(),
        added: v["added"].as_i64(),
        lastmod: v["lastmod"].as_i64(),
        releases: v["releases"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|r| Some((r["id"].as_str()?.to_owned(), r["list_status"].as_i64().filter(|s| (0..=4).contains(s))?)))
            .collect(),
        vn_id,
    })
}

/// Their public labels and list entries (unauthenticated).
pub async fn fetch_list<T: Transport>(client: &Client<T>, user_id: &str) -> AppResult<FriendList> {
    let labels = client.get(&format!("/ulist_labels?user={user_id}")).await?;
    let query = |fields: &str| json!({ "user": user_id, "fields": fields, "sort": "id" });
    let items = match client.query_pages("/ulist", query(FRIEND_ULIST_FIELDS), None).await {
        Err(AppError::Msg(m)) if m.starts_with("VNDB returned 400") => {
            client.query_pages("/ulist", query(FRIEND_ULIST_FIELDS_NO_RELEASES), None).await?
        }
        r => r?,
    };
    Ok(FriendList {
        labels: labels["labels"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|l| Some((l["id"].as_i64()?, text(&l["label"])?)))
            .collect(),
        entries: items.iter().filter_map(parse_entry).collect(),
    })
}

/// Fetches their list and stores it, then caches metadata for their VNs and releases that
/// aren't cached yet (VNs only through /vn: no characters, staff details or screenshots).
/// A failure keeps the previous cache and is recorded on the friend.
pub async fn refresh<T: Transport>(client: &Client<T>, db: &Db, friend_id: i64) -> AppResult<()> {
    let user_id = db.with(|c| friends::get(c, friend_id))?.user_id;
    // Interactive: the first request that can't reach VNDB ends the refresh (no backoff).
    let result: AppResult<()> = fail_fast(async {
        let list = fetch_list(client, &user_id).await?;
        db.with(|c| friends::store_list(c, friend_id, &list))?;
        let vns = db.with(|c| friends::vns_to_fetch(c, friend_id, STALE_DAYS))?;
        for batch in filters::batches(&vns) {
            let items = client.query_all("/vn", &filters::ids(&batch), fetch::VN_FIELDS, None).await?;
            db.with(|c| {
                let tx = c.transaction()?;
                for v in &items {
                    vndb_cache::store_vn(&tx, v)?;
                }
                tx.commit()?;
                Ok(())
            })?;
        }
        let releases = db.with(|c| friends::releases_to_fetch(c, friend_id))?;
        for batch in filters::batches(&releases) {
            let items = client.query_all("/release", &filters::ids(&batch), fetch::RELEASE_FIELDS, None).await?;
            db.with(|c| {
                let tx = c.transaction()?;
                for r in &items {
                    vndb_cache::store_release(&tx, r)?;
                }
                tx.commit()?;
                Ok(())
            })?;
        }
        Ok(())
    })
    .await;
    if let Err(e) = &result {
        db.with(|c| friends::set_error(c, friend_id, &e.to_string()))?;
    }
    result
}

fn own_account_error(user_id: &str, username: &str) -> AppError {
    AppError::msg(format!(
        "That's your own VNDB account ({username}, {user_id}). Your own list is under My Stats; Friends compares you with other people."
    ))
}

/// Resolves `input`, adds the user as a friend (or finds them) and fetches their list.
/// Returns the friend's ID, also when the fetch failed (the error is on the friend).
/// `own` are my accounts (`account::own_accounts`): adding one is refused, by name or ID
/// before asking VNDB, and by the resolved ID after.
pub async fn add<T: Transport>(client: &Client<T>, db: &Db, input: &str, own: &[OwnAccount]) -> AppResult<(i64, Option<String>)> {
    let q = parse_user(input)?;
    if let Some(me) = own.iter().find(|a| account::is_own(std::slice::from_ref(a), &q)) {
        return Err(own_account_error(&me.id, &me.username));
    }
    let (user_id, username) = fail_fast(resolve_user(client, input)).await?;
    if account::is_own(own, &user_id) {
        return Err(own_account_error(&user_id, &username));
    }
    let id = db.with(|c| friends::upsert(c, &user_id, &username))?;
    let err = refresh(client, db, id).await.err().map(|e| e.to_string());
    Ok((id, err))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vndb::client::tests::Fake;
    use crate::vndb::client::Response;

    #[test]
    fn user_input_forms() {
        assert_eq!(parse_user(" u123 ").unwrap(), "u123");
        assert_eq!(parse_user("https://vndb.org/u123/ulist?l=1").unwrap(), "u123");
        assert_eq!(parse_user("vndb.org/u5/").unwrap(), "u5");
        assert_eq!(parse_user("some_reader-9").unwrap(), "some_reader-9");
        assert!(parse_user("").is_err());
        assert!(parse_user("a name").is_err());
        assert!(parse_user("x&y=1").is_err(), "nothing that could change the request");
    }

    fn list_responses() -> Vec<Response> {
        vec![
            Fake::ok(json!({ "labels": [{ "id": 2, "label": "Finished" }, { "id": 12, "label": "Favourites" }] })),
            Fake::ok(json!({ "more": false, "results": [
                { "id": "v1", "vote": 90, "started": "2025-03-01", "finished": "2025-04-10", "added": 1700000000, "lastmod": 1700000500,
                  "labels": [{ "id": 2 }, { "id": 12 }], "releases": [{ "id": "r1", "list_status": 2 }], "vn": { "title": "Lanterns" } },
                { "id": "v2", "vote": null, "labels": [{ "id": 5 }], "releases": [], "vn": { "title": "Beta", "alttitle": "ベータ" } },
                { "id": "bogus", "labels": [] }
            ] })),
        ]
    }

    #[tokio::test(start_paused = true)]
    async fn add_resolves_fetches_and_caches_without_a_token() {
        let db = Db::open_in_memory();
        let mut responses = vec![Fake::ok(json!({ "reader": { "id": "u7", "username": "Reader" } }))];
        responses.extend(list_responses());
        responses.push(Fake::ok(json!({ "more": false, "results": [{ "id": "v1", "title": "Lanterns", "olang": "ja", "rating": 80, "tags": [] }, { "id": "v2", "title": "Beta" }] })));
        responses.push(Fake::ok(json!({ "more": false, "results": [{ "id": "r1", "title": "Lanterns EN", "minage": 18, "vns": [{ "id": "v1", "rtype": "complete" }], "platforms": ["win"], "languages": [{ "lang": "en" }] }] })));
        let client = Client::new(Fake::new(responses));

        let (id, err) = add(&client, &db, "reader", &[OwnAccount { id: "u1".into(), username: "Me".into() }]).await.unwrap();
        assert_eq!(err, None);
        let reqs = client.transport_requests();
        let paths: Vec<&str> = reqs.iter().map(|(p, _)| p.as_str()).collect();
        assert_eq!(paths, ["/user?q=reader", "/ulist_labels?user=u7", "/ulist", "/vn", "/release"]);
        assert!(client.transport_authed().iter().all(|a| !a), "never authenticated");
        assert_eq!(reqs[2].1["user"], "u7");

        let f = db.with(|c| friends::get(c, id)).unwrap();
        assert_eq!((f.username.as_str(), f.entries, f.scored, f.releases), ("Reader", 2, 1, 1));
        let d = db.with(|c| friends::stats_data(c, id)).unwrap();
        let lanterns = d.games.iter().find(|g| g.title == "Lanterns").unwrap();
        assert_eq!((lanterns.rating, lanterns.min_age, lanterns.labels.len()), (Some(80.0), Some(18), 2));
        // Nothing left to fetch on the next refresh.
        assert!(db.with(|c| friends::vns_to_fetch(c, id, STALE_DAYS)).unwrap().is_empty());
        assert!(db.with(|c| friends::releases_to_fetch(c, id)).unwrap().is_empty());
    }

    #[tokio::test(start_paused = true)]
    async fn unknown_user_and_own_account_are_refused() {
        let db = Db::open_in_memory();
        let client = Client::new(Fake::new(vec![
            Fake::ok(json!({ "nobody": null })),
            Fake::ok(json!({ "someone": { "id": "u1", "username": "Me" } })),
        ]));
        let me = [OwnAccount { id: "u1".into(), username: "Me".into() }];
        assert!(add(&client, &db, "nobody", &me).await.unwrap_err().to_string().contains("no user"));
        // By resolved ID: "someone" turns out to be u1.
        assert!(add(&client, &db, "someone", &me).await.unwrap_err().to_string().contains("your own VNDB account"));
        // By name or ID before any request (no canned responses left: a request would fail differently).
        for input in ["me", "U1", "https://vndb.org/u1"] {
            assert!(add(&client, &db, input, &me).await.unwrap_err().to_string().contains("your own VNDB account (Me, u1)"), "{input}");
        }
        assert_eq!(client.transport_requests().len(), 2);
        assert!(db.with(|c| friends::list(c)).unwrap().is_empty());
    }

    #[tokio::test(start_paused = true)]
    async fn refused_release_fields_fall_back_and_failures_keep_the_cache() {
        let db = Db::open_in_memory();
        let id = db.with(|c| friends::upsert(c, "u7", "Reader")).unwrap();
        // Offline: one failed request, no backoff, cache untouched.
        let offline = Client::new(Fake::new(vec![]));
        let t0 = tokio::time::Instant::now();
        assert!(refresh(&offline, &db, id).await.unwrap_err().to_string().contains("Can't reach VNDB"));
        assert_eq!(offline.transport_requests().len(), 1);
        assert!(tokio::time::Instant::now() - t0 < std::time::Duration::from_secs(1));

        let client = Client::new(Fake::new(vec![
            Fake::ok(json!({ "labels": [] })),
            Response { status: 400, retry_after: None, body: "Unknown field 'releases'".into() },
            Fake::ok(json!({ "more": false, "results": [{ "id": "v1", "vote": 70, "labels": [{ "id": 7 }], "vn": { "title": "Lanterns" } }] })),
            Fake::ok(json!({ "more": false, "results": [] })),
            // Second refresh: VNDB fails (400 on labels: not retried).
            Response { status: 400, retry_after: None, body: "Oops".into() },
        ]));
        refresh(&client, &db, id).await.unwrap();
        let reqs = client.transport_requests();
        assert!(!reqs[2].1["fields"].as_str().unwrap().contains("releases"), "retried without releases");
        assert_eq!(db.with(|c| friends::get(c, id)).unwrap().entries, 1);

        assert!(refresh(&client, &db, id).await.is_err());
        let f = db.with(|c| friends::get(c, id)).unwrap();
        assert_eq!(f.entries, 1, "cache kept");
        assert!(f.fetch_error.unwrap().contains("Oops"));
    }
}
