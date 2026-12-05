//! VNDB write-back (Phase 3c). Off by default; needs the `listwrite` permission.
//!
//! Every write is **planned** first: a local edit (already saved) becomes exact requests
//! (`PATCH /ulist/<vid>`, `PATCH`/`DELETE /rlist/<rid>`) with a readable summary. The
//! frontend shows them in a confirmation dialog; only the IDs of planned writes can be
//! sent, each exactly once, so nothing reaches VNDB that the user didn't see and confirm.
//! Failed writes go to `vndb_outbox` (Retry plans them again, which asks again; Discard).
//! Local data is never rolled back.

use std::collections::{BTreeSet, HashMap};
use std::sync::Mutex;

use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};

use super::client::{Client, Method, Transport};
use super::sync::status_name;
use crate::db::{games, labels::VOTED_VNDB_ID};
use crate::error::{AppError, AppResult};
use crate::secrets::Token;

/// A local edit that may be written back.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum Change {
    Vote { game_id: i64, vote: Option<i64> },
    Started { game_id: i64, date: Option<String> },
    Finished { game_id: i64, date: Option<String> },
    /// Local label names added / removed; only VNDB-linked labels are sent ("Voted" never).
    Labels { game_id: i64, added: Vec<String>, removed: Vec<String> },
    /// rlist status (0–4), or None = remove the release from my list.
    Release { release_id: String, status: Option<i64> },
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlannedWrite {
    /// One-time ID: `send` accepts only these.
    pub id: String,
    /// "PATCH" | "DELETE"
    pub method: String,
    pub path: String,
    /// The exact JSON body (null for DELETE).
    pub body: Value,
    /// What changes, in words, one line per field.
    pub summary: Vec<String>,
    /// Set when this is a retry of an outbox entry.
    pub outbox_id: Option<i64>,
}

fn method_of(m: &str) -> AppResult<Method> {
    match m {
        "PATCH" => Ok(Method::Patch),
        "DELETE" => Ok(Method::Delete),
        _ => Err(AppError::msg(format!("Unsupported write method {m}"))),
    }
}

fn score(v: Option<i64>) -> String {
    match v {
        None => "no score".into(),
        Some(v) if v % 10 == 0 => format!("{}", v / 10),
        Some(v) => format!("{:.1}", v as f64 / 10.0),
    }
}

/// VNDB's API can't clear a ulist date: `started`/`finished` have no default in its
/// validation, so `null` (and `""`) are refused with "400 Invalid 'started' member",
/// although the docs say null unsets any field. (`vote: null` works.)
pub const DATE_CLEAR_UNSUPPORTED: &str = "VNDB's API can't clear dates, so clear it on vndb.org";

/// Planned writes plus the edits that can't be sent (one readable line each).
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Plan {
    pub writes: Vec<PlannedWrite>,
    pub not_sent: Vec<String>,
}

/// (vn, title, body, summary lines)
type UlistDraft = (String, String, Map<String, Value>, Vec<String>);

/// Builds the requests for these edits. Several edits of one VN become one PATCH.
/// Games without a VNDB ID and edits with nothing to send are left out; a cleared date
/// can't be sent (see [`DATE_CLEAR_UNSUPPORTED`]) and is listed in `not_sent` instead.
pub fn plan(c: &Connection, changes: &[Change]) -> AppResult<Plan> {
    // vn → (title, body, summary lines), in first-seen order.
    let mut ulist: Vec<UlistDraft> = vec![];
    let mut out: Vec<PlannedWrite> = vec![];
    let mut not_sent: Vec<String> = vec![];
    fn entry(ulist: &mut Vec<UlistDraft>, vn: String, title: String) -> usize {
        match ulist.iter().position(|(v, ..)| *v == vn) {
            Some(i) => i,
            None => {
                ulist.push((vn, title, Map::new(), vec![]));
                ulist.len() - 1
            }
        }
    }
    let game = |id: i64| -> AppResult<Option<(String, String)>> {
        Ok(c.query_row("SELECT vndb_id, title FROM games WHERE id = ?1", [id], |r| Ok((r.get::<_, Option<String>>(0)?, r.get(1)?)))
            .optional()?
            .and_then(|(v, t)| v.map(|v| (v, t))))
    };

    for ch in changes {
        match ch {
            Change::Vote { game_id, vote } => {
                let vote = games::valid_vote(*vote)?;
                let Some((vn, title)) = game(*game_id)? else { continue };
                let i = entry(&mut ulist, vn, title);
                ulist[i].2.insert("vote".into(), json!(vote));
                ulist[i].3.push(format!("My score: {}", score(vote)));
            }
            Change::Started { game_id, date } | Change::Finished { game_id, date } => {
                let date = games::clean_date(date.as_deref())?;
                let Some((vn, title)) = game(*game_id)? else { continue };
                let (key, label) = if matches!(ch, Change::Started { .. }) { ("started", "Started") } else { ("finished", "Finished") };
                let Some(date) = date else {
                    not_sent.push(format!("“{title}”: {label} date cleared only in Choumai. {DATE_CLEAR_UNSUPPORTED} (vndb.org/{vn})."));
                    continue;
                };
                let i = entry(&mut ulist, vn, title);
                ulist[i].2.insert(key.into(), json!(date));
                ulist[i].3.push(format!("{label}: {date}"));
            }
            Change::Labels { game_id, added, removed } => {
                let Some((vn, title)) = game(*game_id)? else { continue };
                let map = |names: &[String]| -> AppResult<Vec<(i64, String)>> {
                    let mut v = vec![];
                    for n in names {
                        let id: Option<Option<i64>> =
                            c.query_row("SELECT vndb_label_id FROM labels WHERE name = ?1", [n], |r| r.get(0)).optional()?;
                        if let Some(Some(id)) = id.filter(|i| *i != Some(VOTED_VNDB_ID)) {
                            v.push((id, n.clone()));
                        }
                    }
                    Ok(v)
                };
                let (set, unset) = (map(added)?, map(removed)?);
                if set.is_empty() && unset.is_empty() {
                    continue;
                }
                let i = entry(&mut ulist, vn, title);
                let ids = |v: &[(i64, String)]| v.iter().map(|(i, _)| *i).collect::<BTreeSet<_>>();
                if !set.is_empty() {
                    ulist[i].2.insert("labels_set".into(), json!(ids(&set)));
                    ulist[i].3.push(format!("Add labels: {}", set.iter().map(|(_, n)| n.as_str()).collect::<Vec<_>>().join(", ")));
                }
                if !unset.is_empty() {
                    ulist[i].2.insert("labels_unset".into(), json!(ids(&unset)));
                    ulist[i].3.push(format!("Remove labels: {}", unset.iter().map(|(_, n)| n.as_str()).collect::<Vec<_>>().join(", ")));
                }
            }
            Change::Release { release_id, status } => {
                if !release_id.starts_with('r') || !release_id[1..].chars().all(|c| c.is_ascii_digit()) || release_id.len() < 2 {
                    return Err(AppError::msg(format!("Not a VNDB release ID: {release_id}")));
                }
                if status.is_some_and(|s| !(0..=4).contains(&s)) {
                    return Err(AppError::msg("Invalid release status"));
                }
                let title: String = c
                    .query_row("SELECT title FROM vndb_releases WHERE id = ?1", [release_id], |r| r.get(0))
                    .unwrap_or_else(|_| release_id.clone());
                let (method, body, line) = match status {
                    Some(s) => ("PATCH", json!({ "status": s }), format!("“{title}”: {}", status_name(Some(*s)).unwrap_or_default())),
                    None => ("DELETE", Value::Null, format!("“{title}”: remove from my list")),
                };
                out.push(PlannedWrite {
                    id: String::new(),
                    method: method.into(),
                    path: format!("/rlist/{release_id}"),
                    body,
                    summary: vec![line],
                    outbox_id: None,
                });
            }
        }
    }
    let mut all: Vec<PlannedWrite> = ulist
        .into_iter()
        .filter(|(_, _, body, _)| !body.is_empty())
        .map(|(vn, title, body, mut summary)| {
            summary.insert(0, format!("“{title}” ({vn})"));
            PlannedWrite { id: String::new(), method: "PATCH".into(), path: format!("/ulist/{vn}"), body: Value::Object(body), summary, outbox_id: None }
        })
        .collect();
    all.extend(out);
    Ok(Plan { writes: all, not_sent })
}

/// Planned writes waiting for the user's confirmation. `take` hands each out once.
#[derive(Default)]
pub struct Pending(Mutex<HashMap<String, PlannedWrite>>);

impl Pending {
    pub fn register(&self, mut writes: Vec<PlannedWrite>) -> Vec<PlannedWrite> {
        let mut map = self.0.lock().unwrap_or_else(|e| e.into_inner());
        for w in &mut writes {
            w.id = uuid::Uuid::new_v4().to_string();
            map.insert(w.id.clone(), w.clone());
        }
        writes
    }

    /// The confirmed writes; unknown or already-sent IDs are an error (nothing is sent).
    pub fn take(&self, ids: &[String]) -> AppResult<Vec<PlannedWrite>> {
        let mut map = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(bad) = ids.iter().find(|id| !map.contains_key(*id)) {
            return Err(AppError::msg(format!("That change was already sent or cancelled ({bad}). Nothing was written.")));
        }
        Ok(ids.iter().filter_map(|id| map.remove(id)).collect())
    }

    /// The dialog was cancelled: forget these.
    pub fn drop_ids(&self, ids: &[String]) {
        let mut map = self.0.lock().unwrap_or_else(|e| e.into_inner());
        for id in ids {
            map.remove(id);
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SendResult {
    pub id: String,
    pub ok: bool,
    pub error: Option<String>,
    /// Where the failed write went.
    pub outbox_id: Option<i64>,
}

/// After a successful write. A release's list status is the only synced field of its row,
/// and the write covered it, so the release is in sync now.
///
/// A `/ulist` write is deliberately **not** marked: it only carries the fields it changed,
/// while notes, a cleared date (`not_sent`) or unticked pending changes may still differ.
/// Stamping the game synced made those look "unchanged in Choumai", so the next import
/// offered VNDB's value as a plain update (0.3.1 fix). Unstamped, fields the write sent
/// match on both sides and don't show; anything else that differs shows as a conflict;
/// the next import stamps the game.
fn mark_synced(c: &Connection, path: &str, now: &str) -> AppResult<()> {
    if let Some(rid) = path.strip_prefix("/rlist/") {
        c.execute("UPDATE release_ownership SET vndb_synced_at = ?2 WHERE release_id = ?1", params![rid, now])?;
    }
    Ok(())
}

pub fn record_failure(c: &Connection, w: &PlannedWrite, error: &str, now: &str) -> AppResult<i64> {
    let description = w.summary.join("\n");
    let body = w.body.to_string();
    match w.outbox_id {
        Some(id) if c.execute("UPDATE vndb_outbox SET last_error = ?2 WHERE id = ?1", params![id, error])? > 0 => Ok(id),
        _ => {
            c.execute(
                "INSERT INTO vndb_outbox (method, path, body_json, description, created_at, last_error) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![w.method, w.path, body, description, now, error],
            )?;
            Ok(c.last_insert_rowid())
        }
    }
}

/// Sends confirmed writes one by one. A failure doesn't stop the others; it goes to the outbox.
pub async fn send<T: Transport>(
    client: &Client<T>,
    db: &crate::db::Db,
    token: &Token,
    writes: Vec<PlannedWrite>,
    now: &str,
) -> AppResult<Vec<SendResult>> {
    let mut out = vec![];
    for w in writes {
        let body = (!w.body.is_null()).then_some(&w.body);
        let res = client.request_auth(method_of(&w.method)?, &w.path, body, token).await;
        match res {
            Ok(_) => {
                db.with(|c| {
                    mark_synced(c, &w.path, now)?;
                    if let Some(id) = w.outbox_id {
                        c.execute("DELETE FROM vndb_outbox WHERE id = ?1", [id])?;
                    }
                    Ok(())
                })?;
                out.push(SendResult { id: w.id, ok: true, error: None, outbox_id: None });
            }
            // Any failure, a cancellation included, keeps the write in the outbox and the batch
            // goes on: a confirmed write is never silently dropped. (Write-back doesn't run
            // inside a cancellable job; this is defence in depth.)
            Err(e) => {
                let msg = e.to_string();
                let oid = db.with(|c| record_failure(c, &w, &msg, now))?;
                out.push(SendResult { id: w.id, ok: false, error: Some(msg), outbox_id: Some(oid) });
            }
        }
    }
    Ok(out)
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OutboxItem {
    pub id: i64,
    pub method: String,
    pub path: String,
    pub body: Value,
    pub summary: Vec<String>,
    pub created_at: String,
    pub last_error: Option<String>,
}

pub fn outbox(c: &Connection) -> AppResult<Vec<OutboxItem>> {
    let mut stmt = c.prepare("SELECT id, method, path, body_json, description, created_at, last_error FROM vndb_outbox ORDER BY id")?;
    let rows = stmt.query_map([], |r| {
        let body: String = r.get(3)?;
        let desc: String = r.get(4)?;
        Ok(OutboxItem {
            id: r.get(0)?,
            method: r.get(1)?,
            path: r.get(2)?,
            body: serde_json::from_str(&body).unwrap_or(Value::Null),
            summary: desc.lines().map(String::from).collect(),
            created_at: r.get(5)?,
            last_error: r.get(6)?,
        })
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// An outbox entry as a write to confirm again. Entries saved before date clears were
/// left out of plans can carry `"started": null` / `"finished": null`, which VNDB refuses:
/// those members (and their summary lines) are dropped, and the stored entry is fixed too.
/// An entry left with nothing to send is removed, with an error that says why.
pub fn plan_retry(c: &Connection, id: i64) -> AppResult<PlannedWrite> {
    let mut item = outbox(c)?.into_iter().find(|o| o.id == id).ok_or_else(|| AppError::msg("That outbox entry no longer exists"))?;
    method_of(&item.method)?;
    if let Value::Object(body) = &mut item.body {
        let mut cleared = vec![];
        for (key, label) in [("started", "Started"), ("finished", "Finished")] {
            if body.get(key).is_some_and(|v| !v.is_string()) {
                body.remove(key);
                cleared.push(label);
            }
        }
        if !cleared.is_empty() {
            item.summary.retain(|l| !cleared.iter().any(|label| *l == format!("{label}: cleared")));
            let what = cleared.join(" and ");
            if body.is_empty() {
                discard(c, id)?;
                let vn = item.path.trim_start_matches("/ulist/");
                return Err(AppError::msg(format!(
                    "This update only cleared the {what} date. {DATE_CLEAR_UNSUPPORTED} (vndb.org/{vn}). It was removed from the outbox; Choumai keeps the date cleared."
                )));
            }
            c.execute(
                "UPDATE vndb_outbox SET body_json = ?2, description = ?3 WHERE id = ?1",
                params![id, item.body.to_string(), item.summary.join("\n")],
            )?;
        }
    }
    Ok(PlannedWrite { id: String::new(), method: item.method, path: item.path, body: item.body, summary: item.summary, outbox_id: Some(item.id) })
}

pub fn discard(c: &Connection, id: i64) -> AppResult<()> {
    c.execute("DELETE FROM vndb_outbox WHERE id = ?1", [id])?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::Db;
    use crate::vndb::client::tests::Fake;
    use crate::vndb::client::Response;

    fn setup(c: &Connection) -> i64 {
        let g = games::create(c, "Lanterns", None).unwrap();
        c.execute("UPDATE games SET vndb_id = 'v17' WHERE id = ?1", [g]).unwrap();
        for (name, id) in [("Playing", Some(1)), ("Finished", Some(2)), ("Voted", Some(7)), ("Comfy", Some(10)), ("Local only", None)] {
            c.execute("INSERT INTO labels (name, vndb_label_id) VALUES (?1, ?2)", params![name, id]).unwrap();
        }
        c.execute("INSERT INTO vndb_releases (id, title, raw_json, fetched_at) VALUES ('r5', 'Lanterns EN', '{}', 'x')", []).unwrap();
        g
    }

    fn s(v: &[&str]) -> Vec<String> {
        v.iter().map(|x| x.to_string()).collect()
    }

    #[test]
    fn plans_exact_patch_bodies() {
        let db = Db::open_in_memory();
        db.with(|c| {
            let g = setup(c);
            let unmatched = games::create(c, "Local", None)?;
            let p = plan(
                c,
                &[
                    Change::Vote { game_id: g, vote: Some(75) },
                    Change::Labels { game_id: g, added: s(&["Finished", "Voted", "Local only"]), removed: s(&["Playing", "Comfy"]) },
                    Change::Finished { game_id: g, date: Some("2025-04-10".into()) },
                    Change::Started { game_id: g, date: None },
                    Change::Vote { game_id: unmatched, vote: Some(80) },
                    Change::Release { release_id: "r5".into(), status: Some(2) },
                    Change::Release { release_id: "r6".into(), status: None },
                ],
            )?;
            assert_eq!(p.not_sent, ["“Lanterns”: Started date cleared only in Choumai. VNDB's API can't clear dates, so clear it on vndb.org (vndb.org/v17)."]);
            let p = p.writes;
            assert_eq!(p.len(), 3, "one PATCH per VN, one per release; the unmatched game is skipped");
            assert_eq!((p[0].method.as_str(), p[0].path.as_str()), ("PATCH", "/ulist/v17"));
            assert_eq!(
                p[0].body,
                json!({ "vote": 75, "labels_set": [2], "labels_unset": [1, 10], "finished": "2025-04-10" }),
                "Voted and local-only labels are never sent, nor a cleared date"
            );
            assert_eq!(p[0].summary[0], "“Lanterns” (v17)");
            assert!(p[0].summary.contains(&"My score: 7.5".to_string()));
            assert!(p[0].summary.contains(&"Finished: 2025-04-10".to_string()));
            assert!(!p[0].summary.iter().any(|l| l.starts_with("Started")));
            assert_eq!((p[1].method.as_str(), p[1].path.as_str(), &p[1].body), ("PATCH", "/rlist/r5", &json!({ "status": 2 })));
            assert_eq!(p[1].summary, ["“Lanterns EN”: Obtained"]);
            assert_eq!((p[2].method.as_str(), p[2].path.as_str(), &p[2].body), ("DELETE", "/rlist/r6", &Value::Null));

            assert!(plan(c, &[Change::Labels { game_id: g, added: s(&["Voted"]), removed: vec![] }])?.writes.is_empty(), "nothing to send");
            assert!(plan(c, &[Change::Vote { game_id: g, vote: Some(5) }]).is_err());
            assert!(plan(c, &[Change::Release { release_id: "v1".into(), status: Some(2) }]).is_err());
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn only_confirmed_planned_writes_can_be_sent_once() {
        let pending = Pending::default();
        let w = PlannedWrite { id: String::new(), method: "PATCH".into(), path: "/ulist/v1".into(), body: json!({"vote": 80}), summary: vec![], outbox_id: None };
        let reg = pending.register(vec![w.clone(), w]);
        assert!(pending.take(&["made-up".into()]).is_err(), "an ID that wasn't planned sends nothing");
        let ids = vec![reg[0].id.clone()];
        assert_eq!(pending.take(&ids).unwrap().len(), 1);
        assert!(pending.take(&ids).is_err(), "a write can't be sent twice");
        pending.drop_ids(&[reg[1].id.clone()]);
        assert!(pending.take(&[reg[1].id.clone()]).is_err(), "cancelled writes are gone");
    }

    #[tokio::test(start_paused = true)]
    async fn failed_writes_go_to_the_outbox_and_successes_mark_releases_synced() {
        let db = Db::open_in_memory();
        let g = db.with(|c| Ok(setup(c))).unwrap();
        db.with(|c| Ok(c.execute("UPDATE games SET vndb_synced_at = '2025-01-01T00:00:00Z' WHERE id = ?1", [g])?)).unwrap();
        let token = Token::parse("abcd-efghi-jklmn-opqr-stuvw-xyz12-3456").unwrap();
        let writes = db.with(|c| plan(c, &[Change::Vote { game_id: g, vote: Some(90) }, Change::Release { release_id: "r5".into(), status: Some(1) }])).unwrap().writes;
        let client = Client::new(Fake::new(vec![
            Response { status: 204, retry_after: None, body: String::new() },
            Response { status: 400, retry_after: None, body: "Invalid release".into() },
        ]));
        let res = send(&client, &db, &token, writes, "2025-07-01T00:00:00Z").await.unwrap();
        assert!(res[0].ok && !res[1].ok);
        assert_eq!(client.transport_authed(), [true, true], "writes are authenticated");
        let reqs = client.transport_requests();
        assert_eq!((reqs[0].0.as_str(), &reqs[0].1), ("/ulist/v17", &json!({ "vote": 90 })));
        // A ulist write leaves the game's sync stamp alone (other fields may still differ).
        let synced: Option<String> = db.with(|c| Ok(c.query_row("SELECT vndb_synced_at FROM games WHERE id = ?1", [g], |r| r.get(0))?)).unwrap();
        assert_eq!(synced.as_deref(), Some("2025-01-01T00:00:00Z"));

        let ob = db.with(|c| outbox(c)).unwrap();
        assert_eq!(ob.len(), 1);
        assert_eq!((ob[0].path.as_str(), &ob[0].body), ("/rlist/r5", &json!({ "status": 1 })));
        assert!(ob[0].last_error.as_deref().unwrap().contains("Invalid release"));

        // Retry plans it again (to confirm again); success removes it from the outbox and
        // marks the release synced.
        db.with(|c| Ok(c.execute("INSERT INTO release_ownership (release_id, status, local_modified_at) VALUES ('r5', 1, 'x')", [])?))
            .unwrap();
        let retry = db.with(|c| plan_retry(c, ob[0].id)).unwrap();
        assert_eq!(retry.outbox_id, Some(ob[0].id));
        let client = Client::new(Fake::new(vec![Response { status: 204, retry_after: None, body: String::new() }]));
        let res = send(&client, &db, &token, vec![retry], "2025-07-02T00:00:00Z").await.unwrap();
        assert!(res[0].ok);
        assert!(db.with(|c| outbox(c)).unwrap().is_empty());
        let rsynced: Option<String> =
            db.with(|c| Ok(c.query_row("SELECT vndb_synced_at FROM release_ownership WHERE release_id = 'r5'", [], |r| r.get(0))?)).unwrap();
        assert_eq!(rsynced.as_deref(), Some("2025-07-02T00:00:00Z"));
        db.with(|c| discard(c, 999)).unwrap();
    }

    /// Review item 2 (0.3.1): even if a send ran inside a cancelled job, every confirmed
    /// write ends up in the outbox (nothing sent, nothing dropped).
    #[tokio::test(start_paused = true)]
    async fn a_cancelled_send_keeps_every_write_in_the_outbox() {
        let db = Db::open_in_memory();
        let g = db.with(|c| Ok(setup(c))).unwrap();
        let token = Token::parse("abcd-efghi-jklmn-opqr-stuvw-xyz12-3456").unwrap();
        let writes = db.with(|c| plan(c, &[Change::Vote { game_id: g, vote: Some(90) }, Change::Release { release_id: "r5".into(), status: Some(2) }])).unwrap().writes;
        let client = Client::new(Fake::new(vec![]));
        let flag = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
        let res = crate::vndb::client::cancellable(flag, send(&client, &db, &token, writes, "2025-07-01T00:00:00Z")).await.unwrap();
        assert_eq!(res.len(), 2);
        assert!(res.iter().all(|r| !r.ok && r.outbox_id.is_some()));
        assert!(client.transport_requests().is_empty(), "nothing was sent");
        let paths: Vec<String> = db.with(|c| outbox(c)).unwrap().into_iter().map(|o| o.path).collect();
        assert_eq!(paths, ["/ulist/v17", "/rlist/r5"]);
    }

    /// Review item 1 (0.3.1): a game synced by an import, then score + notes edited locally,
    /// then only the score written back. The next import must not offer VNDB's (empty) notes
    /// as a plain update: they show as a conflict, and the score (now equal) doesn't show.
    #[tokio::test(start_paused = true)]
    async fn writeback_then_import_keeps_unsent_notes() {
        let db = Db::open_in_memory();
        let g = db.with(|c| Ok(setup(c))).unwrap();
        db.with(|c| {
            c.execute(
                "UPDATE games SET vote = 70, notes = '', local_modified_at = '2025-01-01T00:00:00Z', vndb_synced_at = '2025-01-01T00:00:00Z' WHERE id = ?1",
                [g],
            )?;
            games::set_list_fields(c, g, &games::ListFields { vote: Some(90), started: None, finished: None })?;
            games::update(c, g, &games::GameUpdate { title: "Lanterns".into(), original_title: None, notes: "Route order: A, then B".into() })?;
            Ok(())
        })
        .unwrap();
        let token = Token::parse("abcd-efghi-jklmn-opqr-stuvw-xyz12-3456").unwrap();
        let writes = db.with(|c| plan(c, &[Change::Vote { game_id: g, vote: Some(90) }])).unwrap().writes;
        let client = Client::new(Fake::new(vec![Response { status: 204, retry_after: None, body: String::new() }]));
        let res = send(&client, &db, &token, writes, &crate::util::now()).await.unwrap();
        assert!(res[0].ok);

        // VNDB now: the new score, no notes, modified by our PATCH (after the local edits).
        let entry = crate::vndb::sync::Entry {
            vn_id: "v17".into(),
            title: "Lanterns".into(),
            vote: Some(90),
            lastmod: chrono::Utc::now().timestamp() + 60,
            ..Default::default()
        };
        let list = crate::vndb::sync::RemoteList { user: None, labels: vec![], entries: vec![entry] };
        let p = db.with(|c| crate::vndb::sync::preview(c, &list)).unwrap();
        assert!(p.matched.is_empty(), "nothing is taken from VNDB without asking: {:?}", p.matched);
        assert_eq!(p.conflicts.len(), 1);
        let keys: Vec<(&str, bool)> = p.conflicts[0].changes.iter().map(|ch| (ch.key.as_str(), ch.conflict)).collect();
        assert_eq!(keys, [("notes", true)], "only the unsent notes differ, as a conflict");
    }

    /// The same for a cleared date, which VNDB's API can't clear (`not_sent`): sending the
    /// score must not let the next import put the old date back without asking.
    #[tokio::test(start_paused = true)]
    async fn writeback_then_import_keeps_a_cleared_date() {
        let db = Db::open_in_memory();
        let g = db.with(|c| Ok(setup(c))).unwrap();
        db.with(|c| {
            c.execute(
                "UPDATE games SET vote = 70, started = '2024-05-01', local_modified_at = '2025-01-01T00:00:00Z', vndb_synced_at = '2025-01-01T00:00:00Z' WHERE id = ?1",
                [g],
            )?;
            games::set_list_fields(c, g, &games::ListFields { vote: Some(90), started: None, finished: None })?;
            Ok(())
        })
        .unwrap();
        let plan = db
            .with(|c| plan(c, &[Change::Vote { game_id: g, vote: Some(90) }, Change::Started { game_id: g, date: None }]))
            .unwrap();
        assert_eq!(plan.not_sent.len(), 1, "the cleared date can't be sent");
        let token = Token::parse("abcd-efghi-jklmn-opqr-stuvw-xyz12-3456").unwrap();
        let client = Client::new(Fake::new(vec![Response { status: 204, retry_after: None, body: String::new() }]));
        assert!(send(&client, &db, &token, plan.writes, &crate::util::now()).await.unwrap()[0].ok);

        let entry = crate::vndb::sync::Entry {
            vn_id: "v17".into(),
            title: "Lanterns".into(),
            vote: Some(90),
            started: Some("2024-05-01".into()),
            lastmod: chrono::Utc::now().timestamp() + 60,
            ..Default::default()
        };
        let list = crate::vndb::sync::RemoteList { user: None, labels: vec![], entries: vec![entry] };
        let p = db.with(|c| crate::vndb::sync::preview(c, &list)).unwrap();
        assert!(p.matched.is_empty(), "the old date isn't taken back without asking: {:?}", p.matched);
        let keys: Vec<(&str, bool)> = p.conflicts[0].changes.iter().map(|ch| (ch.key.as_str(), ch.conflict)).collect();
        assert_eq!(keys, [("started", true)]);
    }

    /// VNDB refuses `null` for `started`/`finished` (400 "Invalid 'started' member") but
    /// accepts it for `vote`. Each field cleared on its own:
    #[test]
    fn clearing_each_field() {
        let db = Db::open_in_memory();
        db.with(|c| {
            let g = setup(c);
            let vote = plan(c, &[Change::Vote { game_id: g, vote: None }])?;
            assert_eq!(vote.writes[0].body, json!({ "vote": null }), "a cleared score is sent as null");
            assert_eq!(vote.writes[0].summary[1], "My score: no score");
            assert!(vote.not_sent.is_empty());
            for (ch, label) in [(Change::Started { game_id: g, date: None }, "Started"), (Change::Finished { game_id: g, date: None }, "Finished")] {
                let p = plan(c, &[ch])?;
                assert!(p.writes.is_empty(), "{label}: nothing VNDB would accept");
                assert_eq!(p.not_sent.len(), 1);
                assert!(p.not_sent[0].starts_with(&format!("“Lanterns”: {label} date cleared only in Choumai.")));
            }
            // Cleared together with a score: the PATCH carries only the score.
            let both = plan(c, &[Change::Finished { game_id: g, date: None }, Change::Vote { game_id: g, vote: Some(80) }])?;
            assert_eq!(both.writes[0].body, json!({ "vote": 80 }));
            assert_eq!(both.not_sent.len(), 1);
            // Notes and labels are never cleared by write-back (notes aren't sent at all).
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn retrying_an_old_outbox_entry_with_a_null_date() {
        let db = Db::open_in_memory();
        db.with(|c| {
            setup(c);
            let add = |body: &str, desc: &str| -> AppResult<i64> {
                c.execute(
                    "INSERT INTO vndb_outbox (method, path, body_json, description, created_at, last_error) VALUES ('PATCH', '/ulist/v17', ?1, ?2, 'x', 'VNDB returned 400: Invalid ''started'' member.')",
                    params![body, desc],
                )?;
                Ok(c.last_insert_rowid())
            };
            // Only a cleared date: nothing to send, so the entry goes away with the reason.
            let only = add(r#"{"started":null}"#, "“Lanterns” (v17)\nStarted: cleared")?;
            let err = plan_retry(c, only).unwrap_err().to_string();
            assert!(err.contains("only cleared the Started date") && err.contains("vndb.org/v17"), "{err}");
            assert!(outbox(c)?.iter().all(|o| o.id != only), "removed from the outbox");

            // Mixed: the score still goes, the null date is dropped (also from the stored entry).
            let mixed = add(r#"{"vote":80,"finished":null}"#, "“Lanterns” (v17)\nMy score: 8\nFinished: cleared")?;
            let w = plan_retry(c, mixed)?;
            assert_eq!(w.body, json!({ "vote": 80 }));
            assert_eq!(w.summary, ["“Lanterns” (v17)", "My score: 8"]);
            assert_eq!(w.outbox_id, Some(mixed));
            let stored = outbox(c)?.into_iter().find(|o| o.id == mixed).unwrap();
            assert_eq!((stored.body, stored.summary), (json!({ "vote": 80 }), w.summary.clone()));

            // A normal entry is retried unchanged.
            let ok = add(r#"{"started":"2025-01-02"}"#, "“Lanterns” (v17)\nStarted: 2025-01-02")?;
            assert_eq!(plan_retry(c, ok)?.body, json!({ "started": "2025-01-02" }));
            Ok(())
        })
        .unwrap();
    }
}
