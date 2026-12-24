//! HTTP and HTTPS checks.
//!
//! hyper parses the answers, so only a real HTTP response counts. The
//! body is bounded; a response is judged as soon as it is complete, whether
//! or not the server keeps the connection open.

use super::{Ctx, Done, Fail, Protocol, TargetSpec, contains, ms, secure};
use bytes::Bytes;
use http_body_util::{BodyExt, Empty};
use std::net::IpAddr;
use std::time::Instant;
use tokio::task::JoinSet;

/// Maximum response bytes read.
pub const BODY_LIMIT: usize = 64 * 1024;

pub(super) fn expected_status(expect: Option<&str>, status: u16) -> bool {
    let want = expect
        .and_then(|e| e.split('|').next())
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let Some(want) = want else {
        return (200..400).contains(&status);
    };
    want.split(',').map(str::trim).any(|w| {
        w.parse::<u16>().ok() == Some(status)
            || w.strip_suffix("xx").and_then(|c| c.parse::<u16>().ok()) == Some(status / 100)
    })
}

/// Name, and the port unless it is the usual one, for the Host header.
fn authority(name: &str, port: u16, tls: bool) -> String {
    let host = match name.parse::<IpAddr>() {
        Ok(IpAddr::V6(v6)) => format!("[{v6}]"),
        _ => name.to_string(),
    };
    if port == if tls { 443 } else { 80 } {
        host
    } else {
        format!("{host}:{port}")
    }
}

struct Reply {
    status: u16,
    /// Host of a redirect: never its path or query (they may be private).
    location: Option<String>,
    body: Vec<u8>,
    version: http::Version,
    /// The body ended, or as much as is read of it arrived.
    complete: bool,
}

fn hyper_fail(e: &hyper::Error, cx: &Ctx) -> Fail {
    let reason = if e.is_parse() || e.is_parse_status() {
        "malformed_response"
    } else if e.is_incomplete_message() || e.is_closed() {
        "closed_early"
    } else {
        match std::error::Error::source(e).and_then(|s| s.downcast_ref::<std::io::Error>()) {
            Some(io) if super::classify_connect(io) != "connect_error" => {
                super::classify_connect(io)
            }
            _ => "protocol_error",
        }
    };
    Fail::new("response", reason)
        .after(ms(cx.start.elapsed()))
        .detail(e.to_string())
}

async fn talk<I>(
    cx: &mut Ctx,
    req: http::Request<Empty<Bytes>>,
    io: I,
    marker: &[u8],
) -> Result<Reply, Fail>
where
    I: hyper::rt::Read + hyper::rt::Write + Unpin + Send + 'static,
{
    let late = || Fail::new("response", "timeout");
    // Dropping the set ends the connection task with this check.
    let mut driver = JoinSet::new();
    let t0 = Instant::now();
    let (mut tx, conn) = cx
        .within(
            late(),
            hyper::client::conn::http1::Builder::new()
                .max_buf_size(BODY_LIMIT)
                .handshake(io),
        )
        .await?
        .map_err(|e| hyper_fail(&e, cx))?;
    driver.spawn(async move {
        let _ = conn.await;
    });
    let sent = cx.within(late(), tx.send_request(req)).await?;
    let resp = sent.map_err(|e| hyper_fail(&e, cx))?;
    cx.fact("ttfb", ms(t0.elapsed()));
    let (head, mut body) = resp.into_parts();
    let declared = head
        .headers
        .get("content-length")
        .and_then(|v| v.to_str().ok()?.parse::<usize>().ok());
    // A stream of unknown length may never end: sample it, do not wait.
    let wait = if declared.is_some() || !marker.is_empty() {
        cx.left()
    } else {
        cx.left() / 2
    };
    let mut data = Vec::new();
    let read = async {
        while data.len() < BODY_LIMIT && !contains(&data, marker) {
            match body.frame().await {
                None => return true,
                Some(Ok(f)) => {
                    if let Ok(d) = f.into_data() {
                        let n = d.len().min(BODY_LIMIT - data.len());
                        data.extend_from_slice(&d[..n]);
                    }
                }
                Some(Err(_)) => return false,
            }
        }
        true
    };
    let ended = tokio::time::timeout(wait, read).await;
    let complete = match ended {
        Ok(x) => x,
        Err(_) => declared.is_none(),
    };
    let location = head
        .status
        .is_redirection()
        .then(|| {
            let l: http::Uri = head.headers.get("location")?.to_str().ok()?.parse().ok()?;
            Some(l.host()?.to_string())
        })
        .flatten();
    Ok(Reply {
        status: head.status.as_u16(),
        location,
        body: data,
        version: head.version,
        complete,
    })
}

fn marker(spec: &TargetSpec) -> &str {
    spec.expect
        .as_deref()
        .and_then(|e| e.split_once('|'))
        .map_or("", |(_, m)| m)
}

pub(super) async fn check(spec: &TargetSpec, cx: &mut Ctx) -> Result<Done, Fail> {
    let tls = spec.protocol != Protocol::Http;
    let (name, port) = (spec.host.trim_end_matches('.'), spec.port()?);
    let path = spec.path.as_deref().filter(|p| p.starts_with('/'));
    let req = http::Request::builder()
        .uri(path.unwrap_or("/"))
        .header("host", authority(name, port, tls))
        .header("user-agent", concat!("IVM/", env!("CARGO_PKG_VERSION")))
        .header("accept", "*/*")
        .body(Empty::new())
        .map_err(|_| Fail::unknown("request", "invalid_request"))?;
    let marker = marker(spec).as_bytes();
    let (tcp, _) = cx.connect(&spec.host, port).await?;
    let (r, cert) = if tls {
        let (s, cert) = secure::tls_connect(cx, tcp, name, &["http/1.1"]).await?;
        let io = hyper_util::rt::TokioIo::new(s);
        (talk(cx, req, io, marker).await?, cert)
    } else {
        let io = hyper_util::rt::TokioIo::new(tcp);
        (talk(cx, req, io, marker).await?, None)
    };
    let total = ms(cx.start.elapsed());
    cx.fact("status", f64::from(r.status));
    let version = if r.version == http::Version::HTTP_10 {
        "HTTP/1.0"
    } else {
        "HTTP/1.1"
    };
    let mut detail = format!("HTTP {}, {version}", r.status);
    if let Some(l) = &r.location {
        detail.push_str(&format!(", redirects to {l}"));
    }
    if let Some(c) = cert {
        detail.push_str(&format!(", cert expires {}", c.expires));
    }
    let why = if !expected_status(spec.expect.as_deref(), r.status) {
        "unexpected_status"
    } else if !r.complete {
        "body_incomplete"
    } else if !marker.is_empty() && !contains(&r.body, marker) {
        "marker_missing"
    } else {
        return super::done("response", total, detail);
    };
    Err(Fail::new("response", why).after(total).detail(detail))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_expectations() {
        assert!(expected_status(None, 200));
        assert!(expected_status(None, 301));
        assert!(!expected_status(None, 404));
        assert!(expected_status(Some("2xx"), 204));
        assert!(!expected_status(Some("2xx"), 301));
        assert!(expected_status(Some("200,204|marker"), 204));
        assert!(expected_status(Some("2xx, 404"), 404));
        assert!(!expected_status(Some("200"), 500));
    }
}
