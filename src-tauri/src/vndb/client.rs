//! VNDB Kana API client: one shared request queue behind a token bucket,
//! 429/5xx backoff, and transparent pagination.
//!
//! VNDB allows 200 requests per 5 minutes and 1 s of server time per minute,
//! and aborts requests that take over 3 s, so pages stay at 100 results and
//! callers only ask for the fields they need.

use std::future::Future;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use serde_json::{json, Value};
use tokio::sync::Mutex;
use tokio::time::{sleep, Instant};

use crate::error::{AppError, AppResult};
use crate::secrets::Token;

pub const API: &str = "https://api.vndb.org/kana";
pub const PAGE_SIZE: usize = 100;
/// Safety cap: no single query should need more than this many pages.
const MAX_PAGES: usize = 50;
const MAX_RETRIES: u32 = 5;

/// Burst of 20, refilling 0.6/s (= 180 per 5 min, under VNDB's 200).
pub const BUCKET_CAPACITY: f64 = 20.0;
pub const BUCKET_PER_SEC: f64 = 0.6;

tokio::task_local! {
    static FAIL_FAST: bool;
    /// The Cancel flag of the background job this request belongs to (see [`cancellable`]).
    static CANCEL: Arc<AtomicBool>;
}

/// Runs `f` as part of a cancellable job: its requests stop with [`AppError::Cancelled`] once
/// `flag` is set. Requests made anywhere else (search, friends, the import preview,
/// write-back) never see a job's flag, so pressing Cancel on a refresh can't break them or
/// drop confirmed writes (0.3.1: the flag used to live on the shared client and stayed set).
pub async fn cancellable<F: Future>(flag: Arc<AtomicBool>, f: F) -> F::Output {
    CANCEL.scope(flag, f).await
}

/// Runs `f` so that a request that can't reach VNDB (network error, timeout) isn't retried
/// and ends it right away: for interactive actions like refreshing a friend, where waiting a
/// minute through backoff only to report "offline" is worse than failing in a few seconds.
/// 429 and 5xx (VNDB is reachable) are still retried. Background jobs keep the patient default.
pub async fn fail_fast<F: Future>(f: F) -> F::Output {
    FAIL_FAST.scope(true, f).await
}

fn failing_fast() -> bool {
    FAIL_FAST.try_with(|v| *v).unwrap_or(false)
}

#[derive(Debug)]
pub struct TokenBucket {
    capacity: f64,
    per_sec: f64,
    tokens: f64,
    last: Instant,
}

impl TokenBucket {
    pub fn new(capacity: f64, per_sec: f64, now: Instant) -> Self {
        Self { capacity, per_sec, tokens: capacity, last: now }
    }

    fn refill(&mut self, now: Instant) {
        let dt = now.saturating_duration_since(self.last).as_secs_f64();
        self.tokens = (self.tokens + dt * self.per_sec).min(self.capacity);
        self.last = now;
    }

    /// Takes a token, or says how long to wait before one is available.
    pub fn try_take(&mut self, now: Instant) -> Result<(), Duration> {
        self.refill(now);
        // Small tolerance: float rounding must not leave us at 0.99999 forever.
        if self.tokens >= 1.0 - 1e-6 {
            self.tokens = (self.tokens - 1.0).max(0.0);
            Ok(())
        } else {
            let secs = (1.0 - self.tokens) / self.per_sec;
            Err(Duration::from_secs_f64(secs).max(Duration::from_millis(1)))
        }
    }

    /// After a 429: assume the server-side budget is spent.
    pub fn drain(&mut self, now: Instant) {
        self.refill(now);
        self.tokens = 0.0;
    }
}

pub struct Response {
    pub status: u16,
    pub retry_after: Option<Duration>,
    pub body: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Method {
    Get,
    Post,
    /// Write-back (3c): /ulist and /rlist entries.
    Patch,
    Delete,
}

/// The HTTP layer, swappable in tests. `token` adds `Authorization: token …`.
pub trait Transport: Send + Sync + 'static {
    fn send(&self, method: Method, path: &str, body: Option<&Value>, token: Option<&Token>) -> impl Future<Output = Result<Response, String>> + Send;
}

pub struct Http {
    net: crate::net::Net,
}

impl Http {
    pub fn new(net: crate::net::Net) -> Self {
        Self { net }
    }
}

impl Transport for Http {
    async fn send(&self, method: Method, path: &str, body: Option<&Value>, token: Option<&Token>) -> Result<Response, String> {
        let url = format!("{API}{path}");
        let r = self
            .net
            .send(|c| {
                let mut req = match method {
                    Method::Get => c.get(&url),
                    Method::Post => c.post(&url),
                    Method::Patch => c.patch(&url),
                    Method::Delete => c.delete(&url),
                };
                if let Some(b) = body {
                    req = req.json(b);
                }
                if let Some(t) = token {
                    let mut v = reqwest::header::HeaderValue::from_str(&format!("token {}", t.expose()))
                        .unwrap_or_else(|_| reqwest::header::HeaderValue::from_static(""));
                    v.set_sensitive(true);
                    req = req.header(reqwest::header::AUTHORIZATION, v);
                }
                req
            })
            .await?;
        let status = r.status().as_u16();
        let retry_after = r
            .headers()
            .get(reqwest::header::RETRY_AFTER)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.trim().parse::<u64>().ok())
            .map(Duration::from_secs);
        let body = r.text().await.map_err(|e| crate::net::describe(&e))?;
        Ok(Response { status, retry_after, body })
    }
}

pub struct Client<T: Transport> {
    transport: T,
    bucket: Mutex<TokenBucket>,
}

impl<T: Transport> Client<T> {
    pub fn new(transport: T) -> Self {
        Self {
            transport,
            bucket: Mutex::new(TokenBucket::new(BUCKET_CAPACITY, BUCKET_PER_SEC, Instant::now())),
        }
    }

    /// Only requests inside [`cancellable`] can be cancelled, and only by their own job's flag.
    fn check_cancel(&self) -> AppResult<()> {
        if CANCEL.try_with(|f| f.load(Ordering::Relaxed)).unwrap_or(false) {
            Err(AppError::Cancelled)
        } else {
            Ok(())
        }
    }

    async fn acquire(&self) -> AppResult<()> {
        loop {
            self.check_cancel()?;
            let wait = self.bucket.lock().await.try_take(Instant::now());
            match wait {
                Ok(()) => return Ok(()),
                // Sleep in short steps so Cancel stays responsive.
                Err(d) => sleep(d.min(Duration::from_millis(500))).await,
            }
        }
    }

    /// One POST with rate limiting and retries (429 and 5xx/network errors).
    pub async fn post(&self, path: &str, body: &Value) -> AppResult<Value> {
        self.request(Method::Post, path, Some(body), None).await
    }

    /// An unauthenticated GET (public endpoints: /user, a friend's /ulist_labels).
    pub async fn get(&self, path: &str) -> AppResult<Value> {
        self.request(Method::Get, path, None, None).await
    }

    /// An authenticated request (account endpoints: /authinfo, /ulist, /ulist_labels).
    pub async fn request_auth(&self, method: Method, path: &str, body: Option<&Value>, token: &Token) -> AppResult<Value> {
        self.request(method, path, body, Some(token)).await
    }

    async fn request(&self, method: Method, path: &str, body: Option<&Value>, token: Option<&Token>) -> AppResult<Value> {
        let mut attempt = 0;
        loop {
            self.acquire().await?;
            attempt += 1;
            let res = self.transport.send(method, path, body, token).await;
            let backoff = Duration::from_secs(2u64.pow(attempt.min(5)));
            match res {
                // PATCH/DELETE answer 204 No Content (or an empty 200).
                Ok(r) if r.status == 204 || (r.status == 200 && r.body.trim().is_empty()) => return Ok(Value::Null),
                Ok(r) if r.status == 200 => return Ok(serde_json::from_str(&r.body)?),
                Ok(r) if r.status == 429 && attempt < MAX_RETRIES => {
                    self.bucket.lock().await.drain(Instant::now());
                    self.pause(r.retry_after.unwrap_or(backoff).max(Duration::from_secs(5))).await?;
                }
                Ok(r) if r.status >= 500 && attempt < MAX_RETRIES => self.pause(backoff).await?,
                Ok(r) if r.status == 401 && token.is_some() => {
                    return Err(AppError::msg(
                        "VNDB rejected the API token (it may have been deleted or mistyped). Enter a new one in Settings → VNDB.",
                    ));
                }
                Ok(r) => {
                    let mut msg = r.body.trim().chars().take(300).collect::<String>();
                    if let Some(t) = token {
                        msg = msg.replace(t.expose(), "<token>");
                    }
                    return Err(AppError::msg(format!("VNDB returned {}: {msg}", r.status)));
                }
                Err(_) if attempt < MAX_RETRIES && !failing_fast() => self.pause(backoff).await?,
                Err(e) => return Err(AppError::msg(format!("Can't reach VNDB: {e}"))),
            }
        }
    }

    async fn pause(&self, d: Duration) -> AppResult<()> {
        let until = Instant::now() + d;
        while Instant::now() < until {
            self.check_cancel()?;
            sleep((until - Instant::now()).min(Duration::from_millis(500))).await;
        }
        Ok(())
    }

    /// All results of a query, following `more` across pages.
    pub async fn query_all(&self, path: &str, filters: &Value, fields: &str, sort: Option<&str>) -> AppResult<Vec<Value>> {
        let mut base = json!({ "filters": filters, "fields": fields });
        if let Some(s) = sort {
            base["sort"] = json!(s);
        }
        self.query_pages(path, base, None).await
    }

    /// All pages of a query whose body is `base` plus `results`/`page`; with a token if given.
    pub async fn query_pages(&self, path: &str, base: Value, token: Option<&Token>) -> AppResult<Vec<Value>> {
        let mut out = vec![];
        for page in 1..=MAX_PAGES {
            let mut body = base.clone();
            body["results"] = json!(PAGE_SIZE);
            body["page"] = json!(page);
            let r = self.request(Method::Post, path, Some(&body), token).await?;
            if let Some(items) = r["results"].as_array() {
                out.extend(items.iter().cloned());
            }
            if !r["more"].as_bool().unwrap_or(false) {
                return Ok(out);
            }
        }
        Err(AppError::msg(format!("VNDB query on {path} returned more than {MAX_PAGES} pages")))
    }
}

#[cfg(test)]
impl Client<tests::Fake> {
    pub fn transport_requests(&self) -> Vec<(String, Value)> {
        self.transport.requests.lock().unwrap().clone()
    }
    pub fn transport_authed(&self) -> Vec<bool> {
        self.transport.authed.lock().unwrap().clone()
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use std::sync::Mutex as StdMutex;

    /// Replays canned responses and records request bodies (GET: Null) and whether a token was sent.
    #[derive(Default)]
    pub struct Fake {
        pub responses: StdMutex<Vec<Response>>,
        pub requests: StdMutex<Vec<(String, Value)>>,
        pub authed: StdMutex<Vec<bool>>,
    }

    impl Fake {
        pub fn new(responses: Vec<Response>) -> Self {
            let mut r = responses;
            r.reverse();
            Self { responses: StdMutex::new(r), ..Default::default() }
        }
        pub fn ok(v: Value) -> Response {
            Response { status: 200, retry_after: None, body: v.to_string() }
        }
    }

    impl Transport for Fake {
        async fn send(&self, _method: Method, path: &str, body: Option<&Value>, token: Option<&Token>) -> Result<Response, String> {
            self.requests.lock().unwrap().push((path.to_string(), body.cloned().unwrap_or(Value::Null)));
            self.authed.lock().unwrap().push(token.is_some());
            self.responses.lock().unwrap().pop().ok_or_else(|| "no more canned responses".to_string())
        }
    }

    #[tokio::test(start_paused = true)]
    async fn token_bucket_allows_burst_then_paces() {
        let t0 = Instant::now();
        let mut b = TokenBucket::new(BUCKET_CAPACITY, BUCKET_PER_SEC, t0);
        for _ in 0..20 {
            b.try_take(t0).unwrap();
        }
        let wait = b.try_take(t0).unwrap_err();
        assert!((wait.as_secs_f64() - 1.0 / 0.6).abs() < 0.01, "{wait:?}");
        b.try_take(t0 + wait).unwrap();
        // Sustained: never more than 200 requests in any 5 minutes.
        let mut b = TokenBucket::new(BUCKET_CAPACITY, BUCKET_PER_SEC, t0);
        let mut now = t0;
        let mut n = 0;
        while now < t0 + Duration::from_secs(300) {
            match b.try_take(now) {
                Ok(()) => n += 1,
                Err(d) => now += d,
            }
        }
        assert!(n <= 200, "{n} requests in 5 minutes");
        assert!(n >= 190, "too conservative: {n}");
    }

    #[tokio::test(start_paused = true)]
    async fn fail_fast_gives_up_after_one_network_error() {
        // No canned responses: every send is a network error.
        let c = Client::new(Fake::new(vec![]));
        let t0 = Instant::now();
        assert!(fail_fast(c.get("/user?q=x")).await.unwrap_err().to_string().contains("Can't reach VNDB"));
        assert_eq!(c.transport_requests().len(), 1);
        assert!(Instant::now() - t0 < Duration::from_secs(1), "no backoff");
        // Outside fail_fast the same error is retried with backoff.
        assert!(c.get("/user?q=x").await.is_err());
        assert_eq!(c.transport_requests().len(), 1 + MAX_RETRIES as usize);
        // A 5xx is still retried inside fail_fast (VNDB is reachable).
        let c = Client::new(Fake::new(vec![
            Response { status: 502, retry_after: None, body: "busy".into() },
            Fake::ok(json!({ "ok": true })),
        ]));
        assert_eq!(fail_fast(c.get("/x")).await.unwrap()["ok"], true);
    }

    #[tokio::test(start_paused = true)]
    async fn paginates_until_more_is_false() {
        let fake = Fake::new(vec![
            Fake::ok(json!({ "results": [{ "id": "r1" }, { "id": "r2" }], "more": true })),
            Fake::ok(json!({ "results": [{ "id": "r3" }], "more": false })),
        ]);
        let c = Client::new(fake);
        let all = c.query_all("/release", &json!(["vn", "=", ["id", "=", "v1"]]), "id", None).await.unwrap();
        assert_eq!(all.len(), 3);
        let reqs = c.transport.requests.lock().unwrap();
        assert_eq!(reqs.len(), 2);
        assert_eq!(reqs[0].1["page"], 1);
        assert_eq!(reqs[1].1["page"], 2);
        assert_eq!(reqs[1].1["results"], 100);
        assert_eq!(reqs[1].1["fields"], "id");
    }

    #[tokio::test(start_paused = true)]
    async fn retries_after_429_and_reports_client_errors() {
        let fake = Fake::new(vec![
            Response { status: 429, retry_after: Some(Duration::from_secs(7)), body: "Throttled".into() },
            Fake::ok(json!({ "results": [], "more": false })),
            Response { status: 400, retry_after: None, body: "Invalid filter".into() },
        ]);
        let c = Client::new(fake);
        let t0 = Instant::now();
        c.post("/vn", &json!({})).await.unwrap();
        assert!(Instant::now() - t0 >= Duration::from_secs(7), "honours Retry-After");
        let e = c.post("/vn", &json!({})).await.unwrap_err().to_string();
        assert!(e.contains("400") && e.contains("Invalid filter"), "{e}");
    }

    #[tokio::test(start_paused = true)]
    async fn cancel_stops_before_the_next_request() {
        let c = Client::new(Fake::new(vec![]));
        let flag = Arc::new(AtomicBool::new(true));
        assert!(matches!(cancellable(flag, c.post("/vn", &json!({}))).await, Err(AppError::Cancelled)));
        assert!(c.transport.requests.lock().unwrap().is_empty());
    }

    /// Review item 2 (0.3.1): a cancelled job's flag never reaches requests outside it.
    #[tokio::test(start_paused = true)]
    async fn cancel_is_scoped_to_its_job() {
        let c = Client::new(Fake::new(vec![Fake::ok(json!({ "n": 1 })), Fake::ok(json!({ "n": 2 })), Fake::ok(json!({ "n": 3 }))]));
        let flag = Arc::new(AtomicBool::new(false));

        // A job is running and gets cancelled while a search runs beside it.
        let (job_body, search_body) = (json!({ "job": true }), json!({ "search": true }));
        let job = cancellable(flag.clone(), async {
            flag.store(true, Ordering::Relaxed);
            c.post("/vn", &job_body).await
        });
        let (job, search) = tokio::join!(job, c.post("/vn", &search_body));
        assert!(matches!(job, Err(AppError::Cancelled)), "the job stops");
        assert_eq!(search.unwrap()["n"], 1, "a request outside the job isn't cancelled");

        // After the job, nothing is cancelled any more (the flag stays set, but no one reads it).
        assert!(flag.load(Ordering::Relaxed));
        assert_eq!(c.post("/vn", &json!({})).await.unwrap()["n"], 2);
        // The next job has a fresh flag.
        assert_eq!(cancellable(Arc::new(AtomicBool::new(false)), c.post("/vn", &json!({}))).await.unwrap()["n"], 3);
        assert_eq!(c.transport.requests.lock().unwrap().len(), 3, "the cancelled job sent nothing");
    }
}
