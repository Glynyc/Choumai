//! Tauri commands for VNDB (Phase 3a) and the release-centric install management.
//! Read-only VNDB access: nothing here writes to VNDB.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use tauri::{AppHandle, Emitter, Manager, State};

use crate::commands::AppState;
use crate::db::vndb_read::{self, CharacterInfo, Ownership, ReleaseInfo};
use crate::db::{games, ownership, settings};
use std::time::Duration;

use crate::error::{AppError, AppResult};
use crate::net::Net;
use crate::vndb::client::{Client, Http};
use crate::vndb::fetch::{self, Progress};
use crate::secrets::Token;
use crate::vndb::{account, filters, images, sync, writeback};

pub const PROGRESS_EVENT: &str = "vndb-progress";

/// Shared VNDB state: one client (one rate limiter) and at most one job.
pub struct Vndb {
    pub client: Client<Http>,
    /// For image downloads; shares nothing with the API client but the IPv6 fallback logic.
    pub net: Net,
    running: AtomicBool,
    /// VNs to refresh after the running job (e.g. added from VNDB while a refresh runs).
    pending: std::sync::Mutex<Vec<String>>,
    /// The list fetched for the last import preview; applying uses exactly this.
    last_list: std::sync::Mutex<Option<sync::RemoteList>>,
    /// Write-back (3c): planned writes waiting for confirmation.
    pub writes: writeback::Pending,
    /// The Cancel flag of the running job. Each job gets a fresh one (`spawn_job`), and only
    /// that job's requests read it (`client::cancellable`).
    job_cancel: std::sync::Mutex<Arc<AtomicBool>>,
}

impl Vndb {
    pub fn new() -> AppResult<Self> {
        let api_net = Net::new(Duration::from_secs(30))?;
        Ok(Self { client: Client::new(Http::new(api_net)), net: Net::new(Duration::from_secs(60))?, running: AtomicBool::new(false), pending: Default::default(), last_list: Default::default(), writes: Default::default(), job_cancel: Default::default() })
    }
}

enum Job {
    /// Metadata for these VNs, then any missing images.
    Refresh(Vec<String>),
    /// Only re-download missing or failed images.
    Images,
}

type S<'a> = State<'a, AppState>;

// ── Search & match ───────────────────────────────────────────────────────────

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchHit {
    pub id: String,
    pub title: String,
    pub alttitle: Option<String>,
    pub released: Option<String>,
    pub developers: Vec<String>,
    pub image_url: Option<String>,
    pub image_sexual: f64,
    pub rating: Option<f64>,
    /// Library game already matched to this VN.
    pub in_library: Option<i64>,
}

#[tauri::command]
pub async fn vndb_search(state: S<'_>, query: String) -> AppResult<Vec<SearchHit>> {
    if query.trim().len() < 2 {
        return Ok(vec![]);
    }
    let hits = fetch::search(&state.vndb.client, &query).await?;
    hits.iter()
        .map(|h: &Value| {
            let id = h["id"].as_str().unwrap_or_default().to_owned();
            let in_library = state.db.with(|c| {
                use rusqlite::OptionalExtension;
                Ok(c.query_row("SELECT id FROM games WHERE vndb_id = ?1", [&id], |r| r.get(0)).optional()?)
            })?;
            Ok(SearchHit {
                title: h["title"].as_str().unwrap_or(&id).to_owned(),
                alttitle: h["alttitle"].as_str().map(String::from),
                released: h["released"].as_str().map(String::from),
                developers: h["developers"].as_array().into_iter().flatten().filter_map(|d| d["name"].as_str().map(String::from)).collect(),
                image_url: h["image"]["url"].as_str().filter(|u| u.starts_with("https://t.vndb.org/")).map(String::from),
                image_sexual: h["image"]["sexual"].as_f64().unwrap_or(0.0),
                rating: h["rating"].as_f64(),
                in_library,
                id,
            })
        })
        .collect()
}

/// Links a library game to a VNDB entry, adopts its titles, and fetches everything for it.
#[tauri::command]
pub async fn vndb_match(app: AppHandle, game_id: i64, vn_id: String, title: String, alttitle: Option<String>) -> AppResult<()> {
    let vn_id = filters::parse_vn_id(&vn_id).ok_or_else(|| AppError::msg("That isn't a VNDB ID (like v17)"))?;
    let state = app.state::<AppState>();
    state.db.with(|c| {
        use rusqlite::OptionalExtension;
        let other: Option<String> = c
            .query_row("SELECT title FROM games WHERE vndb_id = ?1 AND id != ?2", rusqlite::params![vn_id, game_id], |r| r.get(0))
            .optional()?;
        if let Some(t) = other {
            return Err(AppError::msg(format!("“{t}” in your library is already matched to {vn_id}.")));
        }
        let title = title.trim();
        let title = if title.is_empty() { None } else { Some(title) };
        c.execute(
            "UPDATE games SET vndb_id = ?2, title = COALESCE(?3, title), original_title = COALESCE(?4, original_title),
               local_modified_at = ?5 WHERE id = ?1",
            rusqlite::params![game_id, vn_id, title, alttitle.as_deref().filter(|s| !s.trim().is_empty()), crate::util::now()],
        )?;
        Ok(())
    })?;
    start_job(app.clone(), Job::Refresh(vec![vn_id]))
}

/// Unlinks a game from VNDB (the cache stays; installs keep their release links).
#[tauri::command(async)]
pub fn vndb_unmatch(state: S, game_id: i64) -> AppResult<()> {
    state.db.with(|c| {
        c.execute("UPDATE games SET vndb_id = NULL, local_modified_at = ?2 WHERE id = ?1", rusqlite::params![game_id, crate::util::now()])?;
        Ok(())
    })
}

// ── Add from VNDB ────────────────────────────────────────────────────────────

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AddVn {
    /// v12345 or a vndb.org link
    pub id: String,
    /// Known from a search result; looked up on VNDB when missing.
    pub title: Option<String>,
    pub alttitle: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AddVnsResult {
    pub added: Vec<games::AddedVn>,
    /// IDs VNDB doesn't know.
    pub not_found: Vec<String>,
}

/// Adds VNs to the library as "Not installed" games (labels on the new ones) and
/// fetches their VNDB data in the background. VNs already in the library are
/// returned with `existed` and left alone. Nothing is written to VNDB.
#[tauri::command]
pub async fn vndb_add(app: AppHandle, vns: Vec<AddVn>, labels: Vec<String>) -> AppResult<AddVnsResult> {
    let mut items: Vec<(String, Option<String>, Option<String>)> = vec![];
    for v in vns {
        let id = filters::parse_vn_id(&v.id).ok_or_else(|| AppError::msg(format!("“{}” isn't a VNDB ID (like v17) or a vndb.org link.", v.id.trim())))?;
        if !items.iter().any(|(i, ..)| *i == id) {
            items.push((id, v.title.filter(|t| !t.trim().is_empty()), v.alttitle));
        }
    }
    if items.is_empty() {
        return Ok(AddVnsResult { added: vec![], not_found: vec![] });
    }
    let state = app.state::<AppState>();
    let ids: Vec<String> = items.iter().map(|(i, ..)| i.clone()).collect();
    let existing = state.db.with(|c| games::in_library(c, &ids))?;

    // Titles for new VNs that came without one (typed IDs). Unknown IDs aren't added.
    let lookup: Vec<String> = items.iter().filter(|(i, t, _)| t.is_none() && !existing.contains(i)).map(|(i, ..)| i.clone()).collect();
    let mut not_found = vec![];
    if !lookup.is_empty() {
        let mut found = std::collections::HashMap::new();
        for batch in filters::batches(&lookup) {
            for v in state.vndb.client.query_all("/vn", &filters::ids(&batch), "title, alttitle", None).await? {
                if let Some(id) = v["id"].as_str() {
                    found.insert(id.to_owned(), (v["title"].as_str().unwrap_or(id).to_owned(), v["alttitle"].as_str().map(String::from)));
                }
            }
        }
        items.retain_mut(|(id, title, alt)| {
            if title.is_some() || existing.contains(id) {
                return true;
            }
            match found.remove(id.as_str()) {
                Some((t, a)) => {
                    *title = Some(t);
                    *alt = a;
                    true
                }
                None => {
                    not_found.push(id.clone());
                    false
                }
            }
        });
    }

    let added = state.db.with(|c| {
        let tx = c.transaction()?;
        let added = games::add_from_vndb(&tx, &items, &labels)?;
        tx.commit()?;
        Ok(added)
    })?;
    let new: Vec<String> = added.iter().filter(|a| !a.existed).map(|a| a.vn_id.clone()).collect();
    if !new.is_empty() {
        queue_refresh(app.clone(), new);
    }
    Ok(AddVnsResult { added, not_found })
}

// ── Account and list import (3b; read-only) ─────────────────────────────────

pub const IMPORT_EVENT: &str = "vndb-import-progress";

/// The stored token, read off the async runtime (the keyring call blocks).
async fn stored_token(app: &AppHandle) -> Option<Token> {
    let secrets = app.state::<AppState>().secrets.clone();
    tauri::async_runtime::spawn_blocking(move || secrets.token()).await.ok().flatten()
}

async fn require_token(app: &AppHandle) -> AppResult<Token> {
    stored_token(app).await.ok_or_else(|| AppError::msg("Connect your VNDB account first (Settings → VNDB)."))
}

#[tauri::command]
pub async fn vndb_account(app: AppHandle) -> AppResult<account::Account> {
    let has = stored_token(&app).await.is_some();
    let state = app.state::<AppState>();
    state.db.with(|c| account::describe(c, &state.secrets, has))
}

/// Verifies a token with GET /authinfo, then keeps it in the system keyring.
#[tauri::command]
pub async fn vndb_connect(app: AppHandle, token: String) -> AppResult<account::Account> {
    let token = Token::parse(&token).ok_or_else(|| {
        AppError::msg("That doesn't look like a VNDB API token. Create one on vndb.org under My Profile → Applications.")
    })?;
    let state = app.state::<AppState>();
    let auth = sync::authinfo(&state.vndb.client, &token).await?;
    if !auth.permissions.iter().any(|p| p == "listread") {
        return Err(AppError::msg("This token lacks the “Access to my list” (listread) permission. Create one with it ticked."));
    }
    // The keyring call blocks (KWallet may ask to be unlocked), so run it off the runtime.
    let app2 = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let st = app2.state::<AppState>();
        st.db.with(|c| {
            account::remember(c, &st.secrets, token, &auth)?;
            account::describe(c, &st.secrets, true)
        })
    })
    .await
    .map_err(|_| AppError::msg("Saving the token failed"))?
}

/// Forgets the token (keyring) and the account details. The library is untouched.
#[tauri::command]
pub async fn vndb_disconnect(app: AppHandle) -> AppResult<account::Account> {
    let app2 = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let st = app2.state::<AppState>();
        st.db.with(|c| match account::forget(c, &st.secrets)? {
            Some(e) => Err(AppError::msg(format!("Disconnected, but the token couldn't be removed from the keyring: {e}"))),
            None => account::describe(c, &st.secrets, false),
        })
    })
    .await
    .map_err(|_| AppError::msg("Disconnecting failed"))?
}

/// Reads my VNDB list and builds the import preview. Nothing is changed yet.
#[tauri::command]
pub async fn vndb_import_preview(app: AppHandle) -> AppResult<sync::Preview> {
    let token = require_token(&app).await?;
    let state = app.state::<AppState>();
    let say = |m: &str| {
        let _ = app.emit(IMPORT_EVENT, m.to_owned());
    };
    say("Checking your account…");
    let auth = sync::authinfo(&state.vndb.client, &token).await?;
    say("Reading your VNDB list…");
    let list = sync::fetch_list(&state.vndb.client, &token, &auth).await?;
    let mut preview = state.db.with(|c| sync::preview(c, &list))?;

    // Library games without a VNDB ID that the list didn't match: try a VNDB search.
    let todo = state.db.with(|c| sync::unsuggested(c, &preview))?;
    let total = todo.len().min(sync::MAX_SEARCHES);
    for (i, (gid, title, original)) in todo.into_iter().take(sync::MAX_SEARCHES).enumerate() {
        say(&format!("Looking up unmatched games on VNDB ({}/{total})…", i + 1));
        let hits = fetch::search(&state.vndb.client, &title).await?;
        let taken_ids: Vec<String> = preview.suggestions.iter().map(|s| s.vn_id.clone()).collect();
        let in_lib = state.db.with(|c| games::in_library(c, &hits.iter().filter_map(|h| h["id"].as_str().map(String::from)).collect::<Vec<_>>()))?;
        let taken = |id: &str| taken_ids.iter().any(|t| t == id) || in_lib.iter().any(|t| t == id);
        if let Some(s) = sync::suggest_from_search(gid, &title, original.as_deref(), &hits, &taken) {
            preview.suggestions.push(s);
        }
    }
    *state.vndb.last_list.lock().unwrap_or_else(|e| e.into_inner()) = Some(list);
    Ok(preview)
}

/// Applies the accepted parts of the last preview, then fetches metadata for new matches.
#[tauri::command]
pub async fn vndb_import_apply(app: AppHandle, decisions: sync::Decisions) -> AppResult<sync::ApplySummary> {
    let state = app.state::<AppState>();
    let list = state
        .vndb
        .last_list
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .take()
        .ok_or_else(|| AppError::msg("The import preview expired. Open it again."))?;
    // Matching a game needs its search-hit title: entries not on the list are skipped by apply,
    // so add search matches as list-less entries.
    let mut list = list;
    for m in &decisions.matches {
        if list.entry(&m.vn_id).is_none() {
            list.entries.push(sync::Entry { vn_id: m.vn_id.clone(), title: m.vn_id.clone(), ..Default::default() });
        }
    }
    let sum = state.db.with(|c| {
        let tx = c.transaction()?;
        let s = sync::apply(&tx, &list, &decisions, chrono::Utc::now())?;
        tx.commit()?;
        Ok(s)
    })?;
    if !sum.fetch.is_empty() {
        queue_refresh(app.clone(), sum.fetch.clone());
    }
    Ok(sum)
}

// ── Write-back (3c): every write is planned, shown, confirmed, then sent ─────

/// Write-back is on (setting) and the stored account has `listwrite`.
fn writeback_enabled(state: &AppState) -> AppResult<bool> {
    let s = state.db.with(|c| settings::all(c))?;
    let on = s.get("vndb_writeback").is_some_and(|v| v == "true");
    let can = s.get("vndb_permissions").is_some_and(|p| p.split(',').any(|x| x == "listwrite"));
    Ok(on && can)
}

/// Turns saved local edits into the exact VNDB requests, for the confirmation dialog.
/// Empty when write-back is off or there's nothing to send. Sends nothing.
#[tauri::command(async)]
pub fn vndb_write_plan(state: S, changes: Vec<writeback::Change>) -> AppResult<writeback::Plan> {
    if !writeback_enabled(&state)? {
        return Ok(writeback::Plan { writes: vec![], not_sent: vec![] });
    }
    let plan = state.db.with(|c| writeback::plan(c, &changes))?;
    Ok(writeback::Plan { writes: state.vndb.writes.register(plan.writes), not_sent: plan.not_sent })
}

/// Every difference between Choumai and my VNDB list that write-back could send.
/// Reads the list (read-only); sends nothing.
#[tauri::command]
pub async fn vndb_pending_changes(app: AppHandle) -> AppResult<Vec<sync::PendingChange>> {
    let token = require_token(&app).await?;
    let state = app.state::<AppState>();
    let auth = sync::authinfo(&state.vndb.client, &token).await?;
    let list = sync::fetch_list(&state.vndb.client, &token, &auth).await?;
    state.db.with(|c| sync::pending(c, &list))
}

/// Sends the writes the user confirmed (by their one-time IDs). Failures go to the outbox.
#[tauri::command]
pub async fn vndb_write_send(app: AppHandle, ids: Vec<String>) -> AppResult<Vec<writeback::SendResult>> {
    let state = app.state::<AppState>();
    if !writeback_enabled(&state)? {
        state.vndb.writes.drop_ids(&ids);
        return Err(AppError::msg("Writing to VNDB is off, or your token lacks the “Change my list” permission. Nothing was sent."));
    }
    let writes = state.vndb.writes.take(&ids)?;
    let token = match stored_token(&app).await {
        Some(t) => t,
        None => {
            let now = crate::util::now();
            state.db.with(|c| {
                for w in &writes {
                    writeback::record_failure(c, w, "Not connected to VNDB", &now)?;
                }
                Ok(())
            })?;
            return Err(AppError::msg("Not connected to VNDB. The changes were kept in the outbox (Settings → VNDB account)."));
        }
    };
    writeback::send(&state.vndb.client, &state.db, &token, writes, &crate::util::now()).await
}

/// The dialog was cancelled: forget the planned writes (nothing is sent).
#[tauri::command]
pub fn vndb_write_cancel(state: S, ids: Vec<String>) {
    state.vndb.writes.drop_ids(&ids);
}

#[tauri::command(async)]
pub fn vndb_outbox(state: S) -> AppResult<Vec<writeback::OutboxItem>> {
    state.db.with(|c| writeback::outbox(c))
}

/// Plans an outbox entry again; it's only sent after a new confirmation.
#[tauri::command(async)]
pub fn vndb_outbox_retry(state: S, id: i64) -> AppResult<writeback::PlannedWrite> {
    let w = state.db.with(|c| writeback::plan_retry(c, id))?;
    Ok(state.vndb.writes.register(vec![w]).remove(0))
}

#[tauri::command(async)]
pub fn vndb_outbox_discard(state: S, id: i64) -> AppResult<()> {
    state.db.with(|c| writeback::discard(c, id))
}

// ── Refresh job ──────────────────────────────────────────────────────────────

/// Refreshes the given games (or every matched game) in the background.
/// Progress arrives as `vndb-progress` events; the last one has stage "done", "cancelled" or "error".
#[tauri::command(async)]
pub fn vndb_refresh(app: AppHandle, game_ids: Option<Vec<i64>>) -> AppResult<usize> {
    let state = app.state::<AppState>();
    let vn_ids: Vec<String> = state.db.with(|c| {
        let mut stmt = c.prepare("SELECT id, vndb_id FROM games WHERE vndb_id IS NOT NULL ORDER BY id")?;
        let rows: Vec<(i64, String)> = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<Result<_, _>>()?;
        Ok(rows.into_iter().filter(|(id, _)| game_ids.as_ref().is_none_or(|g| g.contains(id))).map(|(_, v)| v).collect())
    })?;
    if vn_ids.is_empty() {
        return Err(AppError::msg("No games matched to VNDB yet. Use “Match to VNDB” in a game's Releases tab."));
    }
    let n = vn_ids.len();
    start_job(app, Job::Refresh(vn_ids))?;
    Ok(n)
}

/// Re-downloads cached images that are missing or failed (e.g. after a network problem).
/// Repairing walks every image file, so it runs off the main thread.
#[tauri::command]
pub async fn vndb_retry_images(app: AppHandle) -> AppResult<()> {
    crate::commands::blocking(app.clone(), |st| {
        images::repair_paths(&st.db, &st.images_dir())?;
        st.db.with(|c| {
            c.execute("UPDATE vndb_images SET download_error = NULL WHERE local_path IS NULL", [])?;
            Ok(())
        })
    })
    .await?;
    start_job(app, Job::Images)
}

/// Starts downloading missing images after the library was replaced (`what`: for the log).
/// A running VNDB job is left alone; its images are fetched by the next refresh or Retry.
pub fn start_image_job(app: AppHandle, what: &str) {
    if let Err(e) = start_job(app, Job::Images) {
        eprintln!("[choumai] {what}: image download not started: {e}");
    }
}

#[tauri::command]
pub fn vndb_cancel(state: S) {
    state.vndb.job_cancel.lock().unwrap_or_else(|e| e.into_inner()).store(true, Ordering::Relaxed);
}

#[tauri::command]
pub fn vndb_job_running(state: S) -> bool {
    state.vndb.running.load(Ordering::Relaxed)
}

fn start_job(app: AppHandle, job: Job) -> AppResult<()> {
    let state = app.state::<AppState>();
    let _queue = state.vndb.pending.lock().unwrap_or_else(|e| e.into_inner());
    if state.vndb.running.swap(true, Ordering::SeqCst) {
        return Err(AppError::msg("A VNDB refresh is already running. Wait for it or cancel it first."));
    }
    drop(_queue);
    spawn_job(app, job);
    Ok(())
}

/// Refreshes these VNs now, or right after the running job if there is one.
fn queue_refresh(app: AppHandle, vn_ids: Vec<String>) {
    let state = app.state::<AppState>();
    let mut queue = state.vndb.pending.lock().unwrap_or_else(|e| e.into_inner());
    if state.vndb.running.swap(true, Ordering::SeqCst) {
        queue.extend(vn_ids);
        return;
    }
    drop(queue);
    spawn_job(app, Job::Refresh(vn_ids));
}

/// Runs `job` (the caller has set `running`), then anything queued meanwhile.
fn spawn_job(app: AppHandle, job: Job) {
    tauri::async_runtime::spawn(async move {
        let state = app.state::<AppState>();
        let emit = |p: Progress| {
            let _ = app.emit(PROGRESS_EVENT, p);
        };
        let mut job = job;
        loop {
            let total = match &job {
                Job::Refresh(ids) => ids.len(),
                Job::Images => 0,
            };
            // A fresh Cancel flag per job (queued ones too): a Cancel never outlives its job.
            let cancel = Arc::new(AtomicBool::new(false));
            *state.vndb.job_cancel.lock().unwrap_or_else(|e| e.into_inner()) = cancel.clone();
            let result = crate::vndb::client::cancellable(cancel.clone(), run_job(&app, &state, &job, cancel)).await;
            let cancelled = matches!(result, Err(AppError::Cancelled));
            match result {
                Ok((images, failed)) => {
                    let what = if total > 0 { format!("Updated {total} VN(s), {images} new image(s)") } else { format!("Downloaded {images} image(s)") };
                    // An image-only job with nothing to do (e.g. after refreshing a friend whose
                    // covers are cached) reports nothing: the frontend shows no toast for "".
                    let message = if failed > 0 {
                        format!("{what}; {failed} image(s) failed. Use Retry on an image to try again.")
                    } else if total == 0 && images == 0 {
                        String::new()
                    } else {
                        format!("{what}.")
                    };
                    emit(Progress { stage: "done", done: total, total, message })
                }
                Err(AppError::Cancelled) => emit(Progress { stage: "cancelled", done: 0, total, message: "Refresh cancelled.".into() }),
                Err(e) => emit(Progress { stage: "error", done: 0, total, message: e.to_string() }),
            }
            // Under the queue lock, so queue_refresh never adds to a job that already ended.
            let mut queue = state.vndb.pending.lock().unwrap_or_else(|e| e.into_inner());
            if cancelled {
                queue.clear();
            }
            if queue.is_empty() {
                state.vndb.running.store(false, Ordering::SeqCst);
                break;
            }
            let mut next = std::mem::take(&mut *queue);
            drop(queue);
            next.dedup();
            job = Job::Refresh(next);
        }
    });
}

/// Returns (images downloaded, images that failed).
async fn run_job(app: &AppHandle, state: &AppState, job: &Job, cancel: Arc<AtomicBool>) -> AppResult<(usize, usize)> {
    let mut emit = |p: Progress| {
        let _ = app.emit(PROGRESS_EVENT, p);
    };
    if let Job::Refresh(vn_ids) = job {
        fetch::refresh(&state.vndb.client, &state.db, vn_ids, &mut emit).await?;
    }
    let mut img_progress = |done: usize, total: usize| {
        let _ = app.emit(PROGRESS_EVENT, Progress { stage: "images", done, total, message: format!("Downloading images {done}/{total}…") });
    };
    let ok = images::download_pending(&state.vndb.net, &state.db, &state.images_dir(), cancel, &mut img_progress).await?;
    let failed = state.db.with(|c| {
        Ok(c.query_row("SELECT COUNT(*) FROM vndb_images WHERE local_path IS NULL AND download_error IS NOT NULL", [], |r| r.get::<_, i64>(0))?)
    })?;
    Ok((ok, failed as usize))
}

// ── Detail tabs ──────────────────────────────────────────────────────────────

fn vn_of(state: &AppState, game_id: i64) -> AppResult<Option<String>> {
    state.db.with(|c| Ok(c.query_row("SELECT vndb_id FROM games WHERE id = ?1", [game_id], |r| r.get(0))?))
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReleasesData {
    pub vn_id: Option<String>,
    pub olang: Option<String>,
    /// From the `my_languages` setting (default `en`), plus the VN's original language.
    pub my_languages: Vec<String>,
    pub releases: Vec<ReleaseInfo>,
}

#[tauri::command(async)]
pub fn get_releases(state: S, game_id: i64) -> AppResult<ReleasesData> {
    let vn = vn_of(&state, game_id)?;
    state.db.with(|c| {
        let setting = settings::all(c)?.remove("my_languages").unwrap_or_else(|| "en".into());
        let mut mine: Vec<String> = setting.split(',').map(|s| s.trim().to_owned()).filter(|s| !s.is_empty()).collect();
        let (olang, releases) = match &vn {
            Some(v) => (vndb_read::olang(c, v)?, vndb_read::releases_for_vn(c, v)?),
            None => (None, vec![]),
        };
        if let Some(o) = &olang {
            if !mine.contains(o) {
                mine.push(o.clone());
            }
        }
        Ok(ReleasesData { vn_id: vn.clone(), olang, my_languages: mine, releases })
    })
}

#[tauri::command(async)]
pub fn get_characters(state: S, game_id: i64) -> AppResult<Vec<CharacterInfo>> {
    match vn_of(&state, game_id)? {
        Some(v) => state.db.with(|c| vndb_read::characters_for_vn(c, &v)),
        None => Ok(vec![]),
    }
}

#[tauri::command(async)]
pub fn set_ownership(state: S, release_id: String, ownership: Ownership) -> AppResult<()> {
    state.db.with(|c| ownership::set(c, &release_id, &ownership))
}

#[tauri::command(async)]
pub fn add_release_install(state: S, game_id: i64, release_id: String, exe_path: String) -> AppResult<i64> {
    state.db.with(|c| {
        let tx = c.transaction()?;
        let id = ownership::add_release_install(&tx, game_id, &release_id, &exe_path)?;
        tx.commit()?;
        Ok(id)
    })
}

/// A new install that launches through Steam (0.5.0), linked to `release_id` if given.
/// `app` is an app ID or a Steam store link.
#[tauri::command(async)]
pub fn add_steam_install(state: S, game_id: i64, release_id: Option<String>, app: String) -> AppResult<i64> {
    let app_id = crate::steam::parse_app_id(&app)
        .ok_or_else(|| AppError::msg("That isn't a Steam app ID. Enter the number, or the game's Steam store link."))?;
    state.db.with(|c| {
        let tx = c.transaction()?;
        let id = match &release_id {
            Some(rid) => ownership::add_release_steam_install(&tx, game_id, rid, app_id)?,
            None => crate::db::installs::add_steam(&tx, game_id, app_id, None)?,
        };
        tx.commit()?;
        Ok(id)
    })
}

#[tauri::command(async)]
pub fn link_install(state: S, install_id: i64, release_id: Option<String>) -> AppResult<()> {
    state.db.with(|c| ownership::link_install(c, install_id, release_id.as_deref()))
}

#[tauri::command(async)]
pub fn set_patch_applied(state: S, game_id: i64, release_id: String, install_ids: Vec<i64>) -> AppResult<()> {
    state.db.with(|c| {
        let tx = c.transaction()?;
        ownership::set_patch_applied(&tx, game_id, &release_id, &install_ids)?;
        tx.commit()?;
        Ok(())
    })
}

// ── Friends (Phase 9): public lists only, read without a token, never written ──

use crate::db::friends::{self as friends_db, FriendInfo};
use crate::vndb::friends;

/// My VNDB accounts, for refusing to add myself as a friend. If none is known yet but a token
/// is stored (e.g. connected before accounts were remembered, or the account details were
/// cleared), asks /authinfo once (failing fast offline) and remembers the answer.
async fn own_accounts(app: &AppHandle) -> AppResult<Vec<account::OwnAccount>> {
    let state = app.state::<AppState>();
    let own = state.db.with(|c| account::own_accounts(c))?;
    if !own.is_empty() {
        return Ok(own);
    }
    let Some(token) = stored_token(app).await else { return Ok(own) };
    match crate::vndb::client::fail_fast(sync::authinfo(&state.vndb.client, &token)).await {
        Ok(auth) => {
            state.db.with(|c| account::remember_own(c, &auth.id, &auth.username))?;
            state.db.with(|c| account::own_accounts(c))
        }
        Err(_) => Ok(own),
    }
}

#[tauri::command]
pub async fn friends_list(app: AppHandle) -> AppResult<Vec<FriendInfo>> {
    let own = own_accounts(&app).await?;
    let mut list = app.state::<AppState>().db.with(|c| friends_db::list(c))?;
    for f in &mut list {
        f.is_me = account::is_own(&own, &f.user_id);
    }
    Ok(list)
}

/// The result of adding or refreshing a friend: their info, plus the fetch error if the
/// list couldn't be (re)fetched (the cached list is kept).
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FriendFetch {
    friend: FriendInfo,
    error: Option<String>,
}

/// Downloads covers of newly cached VNs in the background, unless a VNDB job is running
/// (its image step picks them up anyway).
fn fetch_friend_covers(app: &AppHandle) {
    let _ = start_job(app.clone(), Job::Images);
}

#[tauri::command]
pub async fn friend_add(app: AppHandle, input: String) -> AppResult<FriendFetch> {
    let state = app.state::<AppState>();
    let own = own_accounts(&app).await?;
    let (id, error) = friends::add(&state.vndb.client, &state.db, &input, &own).await?;
    fetch_friend_covers(&app);
    Ok(FriendFetch { friend: state.db.with(|c| friends_db::get(c, id))?, error })
}

#[tauri::command]
pub async fn friend_refresh(app: AppHandle, id: i64) -> AppResult<FriendFetch> {
    let state = app.state::<AppState>();
    let own = state.db.with(|c| account::own_accounts(c))?;
    let user_id = state.db.with(|c| friends_db::get(c, id))?.user_id;
    if account::is_own(&own, &user_id) {
        return Err(AppError::msg("That's your own VNDB account: remove it here, your own list is under My Stats."));
    }
    let error = friends::refresh(&state.vndb.client, &state.db, id).await.err().map(|e| e.to_string());
    fetch_friend_covers(&app);
    Ok(FriendFetch { friend: state.db.with(|c| friends_db::get(c, id))?, error })
}

#[tauri::command(async)]
pub fn friend_remove(state: S, id: i64) -> AppResult<()> {
    state.db.with(|c| friends_db::remove(c, id))
}

/// A friend's list in the My Stats shape (computed in the frontend like mine).
#[tauri::command(async)]
pub fn friend_stats_data(state: S, id: i64) -> AppResult<crate::db::stats::StatsData> {
    state.db.with(|c| friends_db::stats_data(c, id))
}
