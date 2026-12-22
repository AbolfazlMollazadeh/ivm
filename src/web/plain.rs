//! Plain HTTP, in two strictly limited roles.
//!
//! 1. A plaintext request on the HTTPS port gets a redirect to the panel's
//!    HTTPS origin and nothing else.
//! 2. Temporary recovery access (`ivm web http on`): a listener on another
//!    port, for the time HTTPS cannot be used. It never starts by itself, ends
//!    by itself, and listens on 127.0.0.1 (for an SSH tunnel) unless the
//!    operator accepted the risk of a public one. Server nodes cannot use it,
//!    and a public one hands out no pairing commands.
//!
//! The application behind it is unchanged. This module checks Host and Origin
//! for the HTTP address, then presents the request under the HTTPS origin; the
//! session cookie has another name here, because browsers accept `__Host-`
//! cookies over HTTPS only.

use super::api::{self, AppState};
use super::{MAX_CONNECTIONS, Peer, dispatch, from_this_host, route_base, source_allowed};
use crate::config::Config;
use crate::domain::UnixMillis;
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode, header};
use axum::response::{IntoResponse, Response};
use serde::{Deserialize, Serialize};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::Semaphore;
use tokio_util::sync::CancellationToken;

pub const DEFAULT_PORT: u16 = 7781;
pub const MAX_MINUTES: u32 = 24 * 60;
const COOKIE: &str = "ivm_http_session";

/// Recovery access as the operator switched it on. Kept beside the database,
/// not in the configuration: it is temporary, and an earlier release that is
/// rolled back to ignores it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Recovery {
    pub port: u16,
    /// Listen on every address instead of 127.0.0.1.
    pub public: bool,
    /// Address in the public URL (an IP address, see `ivm web http on`).
    pub host: String,
    pub until_ms: i64,
}

fn path(cfg: &Config) -> PathBuf {
    cfg.paths.state_dir.join("http-recovery.json")
}

impl Recovery {
    /// The recovery access in force now, if any.
    pub fn load(cfg: &Config) -> Option<Self> {
        let r: Self = serde_json::from_slice(&std::fs::read(path(cfg)).ok()?).ok()?;
        let now = UnixMillis::now().0;
        let max = i64::from(MAX_MINUTES) * 60_000;
        (r.port > 0 && now < r.until_ms && r.until_ms - now <= max).then_some(r)
    }

    pub fn save(&self, cfg: &Config) -> std::io::Result<()> {
        let p = path(cfg);
        let tmp = p.with_extension("tmp");
        std::fs::write(&tmp, serde_json::to_vec(self).unwrap_or_default())?;
        // Read by the unprivileged service whatever root's umask is.
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o644))?;
        std::fs::rename(&tmp, &p)
    }

    /// Switch it off. `false` when it was not on.
    pub fn clear(cfg: &Config) -> std::io::Result<bool> {
        match std::fs::remove_file(path(cfg)) {
            Ok(()) => Ok(true),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
            Err(e) => Err(e),
        }
    }

    fn authority(&self) -> String {
        match self.host.parse::<IpAddr>() {
            Ok(ip) => format!("{}:{}", crate::netdetect::url_host(ip), self.port),
            Err(_) => format!("{}:{}", self.host.to_ascii_lowercase(), self.port),
        }
    }

    /// Address to open: public, or this end of an SSH tunnel.
    pub fn url(&self, cfg: &Config) -> String {
        let a = if self.public {
            self.authority()
        } else {
            format!("127.0.0.1:{}", self.port)
        };
        format!("http://{a}{}/", cfg.web.base_prefix())
    }
}

/// Answer one plaintext request on the HTTPS port. The target host is always
/// the configured origin, never the request's Host header.
pub(super) async fn redirect_to_https(mut s: TcpStream, origin: &str) {
    let mut buf = Vec::with_capacity(1024);
    let mut chunk = [0u8; 1024];
    while !buf.windows(4).any(|w| w == b"\r\n\r\n") && buf.len() < 16 * 1024 {
        match s.read(&mut chunk).await {
            Ok(n) if n > 0 => buf.extend_from_slice(&chunk[..n]),
            _ => return,
        }
    }
    let text = String::from_utf8_lossy(&buf);
    let mut first = text.lines().next().unwrap_or("").split(' ');
    let (method, target) = (first.next().unwrap_or(""), first.next().unwrap_or(""));
    let safe = target.starts_with('/') && target.bytes().all(|b| b.is_ascii_graphic());
    let resp = if matches!(method, "GET" | "HEAD") && safe {
        // Not permanent, so that no browser remembers it.
        format!("HTTP/1.1 307 Temporary Redirect\r\nLocation: {origin}{target}\r\n")
    } else {
        "HTTP/1.1 400 Bad Request\r\n".to_string()
    };
    let _ = s
        .write_all(
            format!(
                "{resp}Cache-Control: no-store\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
            )
            .as_bytes(),
        )
        .await;
    let _ = s.shutdown().await;
}

/// Follow the recovery file: start, stop and expire the listener.
pub async fn supervise(cfg: Config, state: AppState, shutdown: CancellationToken) {
    let mut running: Option<(Recovery, CancellationToken)> = None;
    if Recovery::load(&cfg).is_none() && Recovery::clear(&cfg).unwrap_or(false) {
        // It expired while the service was down.
        state
            .with_db(|db| crate::auth::revoke_all_sessions(db.connection()))
            .await;
    }
    let mut failed: Option<Recovery> = None;
    loop {
        let want = Recovery::load(&cfg);
        if let Some((r, stop)) = &running
            && want.as_ref() != Some(r)
        {
            stop.cancel();
            tracing::warn!(port = r.port, "temporary HTTP access ended");
            if r.public {
                // Session cookies crossed the network unencrypted.
                state
                    .with_db(|db| crate::auth::revoke_all_sessions(db.connection()))
                    .await;
            }
            running = None;
        }
        if want.is_none() {
            failed = None;
        }
        if running.is_none()
            && let Some(r) = want
            && failed.as_ref() != Some(&r)
        {
            let ip = match (r.public, cfg.web.bind) {
                (false, _) => IpAddr::V4(Ipv4Addr::LOCALHOST),
                (true, IpAddr::V6(_)) => IpAddr::V6(Ipv6Addr::UNSPECIFIED),
                (true, IpAddr::V4(_)) => IpAddr::V4(Ipv4Addr::UNSPECIFIED),
            };
            match TcpListener::bind(SocketAddr::new(ip, r.port)).await {
                Ok(l) => {
                    tracing::warn!(
                        port = r.port,
                        public = r.public,
                        "temporary HTTP access started; it is not encrypted"
                    );
                    let stop = shutdown.child_token();
                    tokio::spawn(serve(
                        l,
                        r.clone(),
                        cfg.clone(),
                        state.clone(),
                        stop.clone(),
                    ));
                    running = Some((r, stop));
                }
                Err(e) => {
                    tracing::error!(port = r.port, error = %e, "temporary HTTP access cannot start");
                    failed = Some(r);
                }
            }
        }
        tokio::select! {
            () = shutdown.cancelled() => return,
            () = tokio::time::sleep(Duration::from_secs(2)) => {}
        }
    }
}

async fn serve(
    listener: TcpListener,
    rec: Recovery,
    cfg: Config,
    state: AppState,
    stop: CancellationToken,
) {
    let app = api::router(state);
    let ctx = Arc::new((rec, cfg));
    let conns = Arc::new(Semaphore::new(MAX_CONNECTIONS));
    loop {
        let (stream, peer) = tokio::select! {
            () = stop.cancelled() => return,
            r = listener.accept() => match r {
                Ok(x) => x,
                Err(_) => {
                    tokio::time::sleep(Duration::from_millis(50)).await;
                    continue;
                }
            },
        };
        let local = stream.local_addr().ok().map(|a| a.ip());
        if !source_allowed(&ctx.1.web, peer.ip()) && !from_this_host(peer.ip(), local) {
            continue;
        }
        let Ok(permit) = conns.clone().try_acquire_owned() else {
            continue;
        };
        let (app, ctx, stop) = (app.clone(), ctx.clone(), stop.clone());
        tokio::spawn(async move {
            let _permit = permit;
            let svc = hyper::service::service_fn(
                move |mut req: hyper::Request<hyper::body::Incoming>| {
                    req.extensions_mut().insert(Peer(peer));
                    let (app, ctx) = (app.clone(), ctx.clone());
                    async move {
                        let req = req.map(axum::body::Body::new);
                        Ok::<_, std::convert::Infallible>(
                            handle(app, &ctx.0, &ctx.1, peer, req).await,
                        )
                    }
                },
            );
            let conn = hyper::server::conn::http1::Builder::new()
                .timer(hyper_util::rt::TokioTimer::new())
                .header_read_timeout(super::HEADER_TIMEOUT)
                .max_buf_size(64 * 1024)
                .serve_connection(hyper_util::rt::TokioIo::new(stream), svc);
            tokio::select! {
                _ = conn => {}
                // Ends at once: nothing may outlive the permitted time.
                () = stop.cancelled() => {}
            }
        });
    }
}

/// `Host` values accepted: the public address, or the local end of a tunnel
/// (any port, the operator picks it) for connections from this host.
fn host_ok(rec: &Recovery, peer: IpAddr, host: &str) -> bool {
    if rec.public && host.eq_ignore_ascii_case(&rec.authority()) {
        return true;
    }
    let name = host.rsplit_once(':').map_or(host, |(h, _)| h);
    super::normalize(peer).is_loopback() && matches!(name, "127.0.0.1" | "localhost")
}

async fn handle(
    app: axum::Router,
    rec: &Recovery,
    cfg: &Config,
    peer: SocketAddr,
    mut req: axum::extract::Request,
) -> Response {
    let refuse = |code, error: &str, message: &str| {
        (
            code,
            [(header::CACHE_CONTROL, "no-store")],
            axum::Json(serde_json::json!({ "error": error, "message": message })),
        )
            .into_response()
    };
    let get = |h: &HeaderMap, k| {
        h.get(k)
            .and_then(|v: &HeaderValue| v.to_str().ok())
            .map(str::to_string)
    };
    let host = get(req.headers(), header::HOST).unwrap_or_default();
    if !host_ok(rec, peer.ip(), &host) {
        return refuse(
            StatusCode::MISDIRECTED_REQUEST,
            "bad_host",
            "Unknown host name.",
        );
    }
    let same_origin = get(req.headers(), header::ORIGIN)
        .is_some_and(|o| o.eq_ignore_ascii_case(&format!("http://{host}")));
    if let super::Routed::Inner(u) = route_base(&cfg.web.base_prefix(), req.uri()) {
        let p = u.path();
        if p.starts_with("/agent/") {
            return refuse(
                StatusCode::FORBIDDEN,
                "https_required",
                "Server nodes connect over HTTPS only.",
            );
        }
        if rec.public && req.method() != Method::GET && p.starts_with("/api/v1/agents/pair") {
            return refuse(
                StatusCode::FORBIDDEN,
                "https_required",
                "Pairing commands are not sent over public HTTP. Open the panel over HTTPS or through an SSH tunnel.",
            );
        }
    }
    let h = req.headers_mut();
    if let Ok(v) = HeaderValue::from_str(&cfg.web.authority()) {
        h.insert(header::HOST, v);
    }
    // Any other Origin stays as it is and is refused like on HTTPS.
    if same_origin && let Ok(v) = HeaderValue::from_str(&cfg.web.origin()) {
        h.insert(header::ORIGIN, v);
    }
    cookies_in(h);
    let mut resp = dispatch(app, &cfg.web.base_prefix(), req).await;
    cookies_out(resp.headers_mut());
    resp.headers_mut().remove(header::STRICT_TRANSPORT_SECURITY);
    resp
}

/// Only the HTTP session cookie counts here, under its HTTPS name.
fn cookies_in(h: &mut HeaderMap) {
    let token = h
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(';'))
        .filter_map(|kv| kv.trim().split_once('='))
        .find(|(k, _)| *k == COOKIE)
        .map(|(_, v)| v.to_string());
    h.remove(header::COOKIE);
    if let Some(t) = token
        && let Ok(v) = HeaderValue::from_str(&format!("{}={t}", api::SESSION_COOKIE))
    {
        h.insert(header::COOKIE, v);
    }
}

fn cookies_out(h: &mut HeaderMap) {
    let set: Vec<HeaderValue> = h
        .get_all(header::SET_COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .filter_map(|v| {
            HeaderValue::from_str(
                &v.replace(api::SESSION_COOKIE, COOKIE)
                    .replace(" Secure;", ""),
            )
            .ok()
        })
        .collect();
    h.remove(header::SET_COOKIE);
    for v in set {
        h.append(header::SET_COOKIE, v);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hosts_and_urls() {
        let mut cfg = Config::example(std::path::Path::new("/tmp/x"));
        cfg.web.panel_path = "K9mPx7Qa2VrN8sLd".into();
        let mut r = Recovery {
            port: 7781,
            public: false,
            host: "192.0.2.10".into(),
            until_ms: 0,
        };
        let me: IpAddr = "127.0.0.1".parse().unwrap();
        let far: IpAddr = "198.51.100.7".parse().unwrap();
        assert_eq!(r.url(&cfg), "http://127.0.0.1:7781/K9mPx7Qa2VrN8sLd/");
        assert!(host_ok(&r, me, "localhost:9000"));
        assert!(!host_ok(&r, me, "attacker.example:7781"));
        assert!(!host_ok(&r, far, "192.0.2.10:7781"));
        r.public = true;
        assert_eq!(r.url(&cfg), "http://192.0.2.10:7781/K9mPx7Qa2VrN8sLd/");
        assert!(host_ok(&r, far, "192.0.2.10:7781"));
        assert!(!host_ok(&r, far, "127.0.0.1:7781"));
    }

    #[test]
    fn recovery_expires_and_is_bounded() {
        let dir = tempfile::tempdir().unwrap();
        let cfg = Config::example(dir.path());
        let mut r = Recovery {
            port: 7781,
            public: true,
            host: "192.0.2.10".into(),
            until_ms: UnixMillis::now().0 + 60_000,
        };
        assert_eq!(Recovery::load(&cfg), None);
        r.save(&cfg).unwrap();
        assert_eq!(Recovery::load(&cfg), Some(r.clone()));
        r.until_ms = UnixMillis::now().0 - 1;
        r.save(&cfg).unwrap();
        assert_eq!(Recovery::load(&cfg), None);
        r.until_ms = UnixMillis::now().0 + 48 * 3_600_000;
        r.save(&cfg).unwrap();
        assert_eq!(
            Recovery::load(&cfg),
            None,
            "an endless file is not honoured"
        );
        assert!(Recovery::clear(&cfg).unwrap());
        assert!(!Recovery::clear(&cfg).unwrap());
    }

    #[test]
    fn session_cookie_changes_name() {
        let mut h = HeaderMap::new();
        h.insert(
            header::COOKIE,
            HeaderValue::from_static("__Host-ivm_session=https; ivm_http_session=abc"),
        );
        cookies_in(&mut h);
        assert_eq!(h[header::COOKIE], "__Host-ivm_session=abc");
        h.append(
            header::SET_COOKIE,
            HeaderValue::from_static(
                "__Host-ivm_session=t; Path=/; Secure; HttpOnly; SameSite=Strict; Max-Age=9",
            ),
        );
        cookies_out(&mut h);
        assert_eq!(
            h[header::SET_COOKIE],
            "ivm_http_session=t; Path=/; HttpOnly; SameSite=Strict; Max-Age=9"
        );
    }
}
