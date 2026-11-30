//! Shared HTTP setup for VNDB (API and images).
//!
//! Some networks advertise IPv6 but can't route it: connections to the IPv6
//! address hang until the OS gives up (minutes). To cope, like browsers do
//! ("happy eyeballs", RFC 8305):
//! - DNS answers are interleaved by family (v6, v4, v6, v4…), so the second
//!   attempt already uses the other family;
//! - a short connect timeout is shared across those attempts (hyper gives each
//!   address its slice), so a dead family costs a few seconds, not minutes;
//! - after a connect failure, the whole session prefers IPv4 first and the
//!   request is retried once.

use std::net::SocketAddr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use reqwest::dns::{Addrs, Name, Resolve, Resolving};

use crate::error::{AppError, AppResult};

/// Per connection attempt (shared across the addresses of one attempt). `Net::send` makes at
/// most two attempts, so an unreachable VNDB fails within about 10 s.
/// Sent with every VNDB API and image request, so VNDB can tell who's calling.
pub const USER_AGENT: &str = concat!("Choumai/", env!("CARGO_PKG_VERSION"), " (+https://github.com/Glynyc/Choumai)");

pub const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);

/// Interleaves address families, starting with IPv4 if `prefer_v4`, else with
/// whichever family the system resolver listed first.
pub fn interleave(addrs: Vec<SocketAddr>, prefer_v4: bool) -> Vec<SocketAddr> {
    let first_v6 = !prefer_v4 && addrs.first().is_some_and(SocketAddr::is_ipv6);
    let (v6, v4): (Vec<_>, Vec<_>) = addrs.into_iter().partition(SocketAddr::is_ipv6);
    let (a, b) = if first_v6 { (v6, v4) } else { (v4, v6) };
    let mut out = Vec::with_capacity(a.len() + b.len());
    let (mut a, mut b) = (a.into_iter(), b.into_iter());
    loop {
        match (a.next(), b.next()) {
            (None, None) => return out,
            (x, y) => out.extend(x.into_iter().chain(y)),
        }
    }
}

#[derive(Default)]
struct Resolver {
    prefer_v4: Arc<AtomicBool>,
}

impl Resolve for Resolver {
    fn resolve(&self, name: Name) -> Resolving {
        let prefer_v4 = self.prefer_v4.load(Ordering::Relaxed);
        let host = name.as_str().to_owned();
        Box::pin(async move {
            let found: Vec<SocketAddr> = tokio::net::lookup_host((host.as_str(), 0)).await?.collect();
            let addrs: Addrs = Box::new(interleave(found, prefer_v4).into_iter());
            Ok(addrs)
        })
    }
}

/// An HTTP client plus the session-wide "IPv6 doesn't work here" flag.
#[derive(Clone)]
pub struct Net {
    pub client: reqwest::Client,
    prefer_v4: Arc<AtomicBool>,
}

impl Net {
    pub fn new(request_timeout: Duration) -> AppResult<Self> {
        let prefer_v4 = Arc::new(AtomicBool::new(false));
        let client = reqwest::Client::builder()
            .user_agent(USER_AGENT)
            .dns_resolver(Arc::new(Resolver { prefer_v4: prefer_v4.clone() }))
            .connect_timeout(CONNECT_TIMEOUT)
            .timeout(request_timeout)
            .build()
            .map_err(|e| AppError::msg(format!("HTTP client: {e}")))?;
        Ok(Self { client, prefer_v4 })
    }

    pub fn prefers_v4(&self) -> bool {
        self.prefer_v4.load(Ordering::Relaxed)
    }

    /// Sends a request; on a connect failure, switches to IPv4-first and retries once.
    pub async fn send(&self, build: impl Fn(&reqwest::Client) -> reqwest::RequestBuilder) -> Result<reqwest::Response, String> {
        match build(&self.client).send().await {
            Err(e) if is_connect_failure(&e) && !self.prefers_v4() => {
                eprintln!("[choumai] connection failed ({e}); retrying with IPv4 first for this session");
                self.prefer_v4.store(true, Ordering::Relaxed);
                build(&self.client).send().await.map_err(|e| describe(&e))
            }
            r => r.map_err(|e| describe(&e)),
        }
    }
}

fn is_connect_failure(e: &reqwest::Error) -> bool {
    e.is_connect() || (e.is_timeout() && !e.is_body())
}

/// Readable error including the cause chain (reqwest's Display is terse).
pub fn describe(e: &reqwest::Error) -> String {
    let mut msg = e.to_string();
    let mut src = std::error::Error::source(e);
    while let Some(s) = src {
        msg.push_str(": ");
        msg.push_str(&s.to_string());
        src = s.source();
    }
    if e.is_timeout() {
        msg.push_str(" (timed out)");
    }
    msg
}

#[cfg(test)]
mod tests {
    use super::*;

    fn a(s: &str) -> SocketAddr {
        s.parse().unwrap()
    }

    #[test]
    fn interleaves_families() {
        let addrs = vec![a("[2001:db8::1]:443"), a("[2001:db8::2]:443"), a("192.0.2.1:443"), a("192.0.2.2:443")];
        assert_eq!(
            interleave(addrs.clone(), false),
            vec![a("[2001:db8::1]:443"), a("192.0.2.1:443"), a("[2001:db8::2]:443"), a("192.0.2.2:443")]
        );
        assert_eq!(
            interleave(addrs, true),
            vec![a("192.0.2.1:443"), a("[2001:db8::1]:443"), a("192.0.2.2:443"), a("[2001:db8::2]:443")]
        );
        assert_eq!(interleave(vec![a("192.0.2.1:1")], false), vec![a("192.0.2.1:1")]);
    }

    /// A dead first address (nothing listening) must not stop the request:
    /// the next address in the list is tried.
    #[tokio::test]
    async fn falls_through_to_a_working_address() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(async move {
            use tokio::io::{AsyncReadExt, AsyncWriteExt};
            let (mut s, _) = listener.accept().await.unwrap();
            let mut buf = [0u8; 1024];
            let _ = s.read(&mut buf).await;
            s.write_all(b"HTTP/1.1 200 OK\r\ncontent-length: 2\r\nconnection: close\r\n\r\nok").await.unwrap();
        });
        // Port 9 on 127.0.0.2 refuses; 127.0.0.1 answers.
        let dead = a("127.0.0.2:9");
        let client = reqwest::Client::builder()
            .no_proxy()
            .resolve_to_addrs("vndb.test", &[dead, a(&format!("127.0.0.1:{port}"))])
            .connect_timeout(CONNECT_TIMEOUT)
            .build()
            .unwrap();
        let body = client.get(format!("http://vndb.test:{port}/")).send().await.unwrap().text().await.unwrap();
        assert_eq!(body, "ok");
    }
}
