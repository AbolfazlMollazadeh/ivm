//! Guarded feed download (V01, V04): HTTPS only, certificate checks, a
//! deadline, a size limit, and at most three redirects, each to HTTPS and
//! each re-checked against the address policy at resolution.

use std::sync::Arc;
use std::time::Duration;

use http_body_util::{BodyExt, Empty, Limited};
use hyper::body::Bytes;

use crate::diagnose::config::Plan;
use crate::proxytest::Env;

pub const TIMEOUT: Duration = Duration::from_secs(20);

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum FetchError {
    #[error("invalid subscription URL: {0}")]
    InvalidUrl(String),
    #[error("{0}")]
    Refused(String),
    #[error("the host does not resolve")]
    Resolve,
    #[error("connection failed: {0}")]
    Transport(String),
    #[error("certificate problem: {0}")]
    Certificate(String),
    #[error("HTTP status {0}")]
    Status(u16),
    #[error("too many redirects")]
    Redirects,
    #[error("the feed is larger than the limit")]
    TooLarge,
    #[error("timed out")]
    Timeout,
}

#[derive(Debug, Clone)]
struct Target {
    host: String,
    port: u16,
    path_and_query: String,
}

fn parse(url: &str) -> Result<Target, FetchError> {
    let bad = |m: &str| FetchError::InvalidUrl(m.into());
    let rest = url
        .trim()
        .strip_prefix("https://")
        .ok_or_else(|| bad("must start with https://"))?;
    let rest = rest.split('#').next().unwrap_or("");
    let (auth, pq) = match rest.find(['/', '?']) {
        Some(i) => (&rest[..i], rest[i..].to_string()),
        None => (rest, "/".to_string()),
    };
    if auth.contains('@') {
        return Err(bad("user names in the URL are not allowed"));
    }
    let o = crate::panels::http::Origin::parse(&format!("https://{auth}/"))
        .map_err(|e| bad(&e.to_string()))?;
    let pq = if pq.starts_with('?') {
        format!("/{pq}")
    } else {
        pq
    };
    if pq.len() > 4096 || pq.chars().any(|c| c.is_control() || c == ' ') {
        return Err(bad("invalid path"));
    }
    Ok(Target {
        host: o.host,
        port: o.port,
        path_and_query: pq,
    })
}

/// Validate a URL without fetching it.
pub fn validate(url: &str) -> Result<String, FetchError> {
    parse(url).map(|t| t.host)
}

pub struct Feed {
    pub body: Vec<u8>,
    pub plan: Plan,
}

/// `upload=1; download=2; total=3; expire=4` (bytes, seconds since 1970).
fn plan(header: &str) -> Plan {
    let get = |k: &str| {
        header.split(';').find_map(|p| {
            let (n, v) = p.split_once('=')?;
            (n.trim().eq_ignore_ascii_case(k)).then(|| v.trim().parse::<f64>().ok())?
        })
    };
    let int = |v: f64| (0.0..9e15).contains(&v).then_some(v as i64);
    let used = match (get("upload"), get("download")) {
        (None, None) => None,
        (a, b) => Some(a.unwrap_or(0.0) + b.unwrap_or(0.0)),
    };
    Plan {
        used: used.and_then(int),
        total: get("total").and_then(int),
        expire_ms: get("expire").map(|s| s * 1000.0).and_then(int),
    }
}

pub async fn get(url: &str, env: &Env, limit: usize) -> Result<Feed, FetchError> {
    tokio::time::timeout(TIMEOUT, get_inner(url, env, limit))
        .await
        .unwrap_or(Err(FetchError::Timeout))
}

async fn get_inner(url: &str, env: &Env, limit: usize) -> Result<Feed, FetchError> {
    let mut t = parse(url)?;
    for _ in 0..=3 {
        let addrs = crate::proxytest::resolve(&t.host, t.port, env)
            .await
            .map_err(|r| {
                if r.reason.contains("policy") {
                    FetchError::Refused(
                        "the feed host resolves only to addresses refused by policy".into(),
                    )
                } else {
                    FetchError::Resolve
                }
            })?;
        let tcp = tokio::net::TcpStream::connect(addrs[0])
            .await
            .map_err(|e| FetchError::Transport(e.kind().to_string()))?;
        let roots = env
            .dest_roots
            .as_deref()
            .cloned()
            .unwrap_or_else(crate::probes::tls_roots);
        let cfg = rustls::ClientConfig::builder_with_provider(crate::tls::provider())
            .with_safe_default_protocol_versions()
            .map_err(|e| FetchError::Transport(e.to_string()))?
            .with_root_certificates(roots)
            .with_no_client_auth();
        let name = rustls::pki_types::ServerName::try_from(t.host.clone())
            .map_err(|_| FetchError::InvalidUrl("host".into()))?;
        let tls = tokio_rustls::TlsConnector::from(Arc::new(cfg))
            .connect(name, tcp)
            .await
            .map_err(|e| match crate::probes::classify_tls(&e) {
                "tls_handshake_failed" => FetchError::Transport(e.to_string()),
                c => FetchError::Certificate(c.into()),
            })?;
        let (mut send, conn) =
            hyper::client::conn::http1::handshake(hyper_util::rt::TokioIo::new(tls))
                .await
                .map_err(|e| FetchError::Transport(e.to_string()))?;
        let driver = tokio::spawn(conn);
        let host = if t.port == 443 {
            t.host.clone()
        } else {
            format!("{}:{}", t.host, t.port)
        };
        let req = hyper::Request::get(t.path_and_query.as_str())
            .header(hyper::header::HOST, host)
            .header(
                hyper::header::USER_AGENT,
                concat!("IVM/", env!("CARGO_PKG_VERSION")),
            )
            .body(Empty::<Bytes>::new())
            .map_err(|e| FetchError::Transport(e.to_string()))?;
        let resp = send
            .send_request(req)
            .await
            .map_err(|e| FetchError::Transport(e.to_string()));
        let resp = match resp {
            Ok(r) => r,
            Err(e) => {
                driver.abort();
                return Err(e);
            }
        };
        let status = resp.status();
        if status.is_redirection() {
            let loc = resp
                .headers()
                .get(hyper::header::LOCATION)
                .and_then(|v| v.to_str().ok())
                .map(str::to_string);
            driver.abort();
            let loc = loc.ok_or(FetchError::Status(status.as_u16()))?;
            t = if loc.starts_with('/') {
                Target {
                    path_and_query: loc,
                    ..t
                }
            } else {
                parse(&loc).map_err(|_| {
                    FetchError::Refused("redirect to a non-HTTPS or invalid address refused".into())
                })?
            };
            continue;
        }
        if !status.is_success() {
            driver.abort();
            return Err(FetchError::Status(status.as_u16()));
        }
        let plan = resp
            .headers()
            .get("subscription-userinfo")
            .and_then(|v| v.to_str().ok())
            .map(plan)
            .unwrap_or_default();
        let body = Limited::new(resp.into_body(), limit).collect().await;
        driver.abort();
        let body = body.map(|b| b.to_bytes().to_vec());
        return body.map(|body| Feed { body, plan }).map_err(|e| {
            if e.to_string().contains("length limit") {
                FetchError::TooLarge
            } else {
                FetchError::Transport(e.to_string())
            }
        });
    }
    Err(FetchError::Redirects)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plans() {
        let p = plan("upload=10; download=20; total=100; expire=1700000000");
        assert_eq!(
            (p.used, p.total, p.expire_ms),
            (Some(30), Some(100), Some(1_700_000_000_000))
        );
        assert_eq!(plan("nonsense; total=x"), Plan::default());
        assert_eq!(plan("total=-1; expire=1e99"), Plan::default());
    }

    #[test]
    fn urls() {
        let t = parse("https://Sub.Example.com:8443/api/v1/client/sub?token=abc#x").unwrap();
        assert_eq!(
            (t.host.as_str(), t.port, t.path_and_query.as_str()),
            ("sub.example.com", 8443, "/api/v1/client/sub?token=abc")
        );
        assert_eq!(
            parse("https://s.example.com?t=1").unwrap().path_and_query,
            "/?t=1"
        );
        for bad in [
            "http://s.example.com/x",
            "https://u:p@s.example.com/",
            "https://s.example.com/a b",
            "file:///etc/passwd",
        ] {
            assert!(parse(bad).is_err(), "{bad}");
        }
    }
}
