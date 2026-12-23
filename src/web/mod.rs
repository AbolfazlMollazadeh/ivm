//! Optional HTTPS dashboard (I04, A01-A03, U01).
//!
//! The accept loop checks the peer against `allowed_sources` before the TLS
//! handshake, bounds concurrent connections and handshake time, and serves
//! HTTP/1.1 through an axum router. A plaintext request on the same port only
//! gets a redirect to the HTTPS address. The temporary HTTP recovery access an
//! operator can switch on is a listener of its own ([`plain`]).

mod account_api;
mod agents_api;
mod alerts_api;
mod api;
mod assets;
mod charts;
mod insight_api;
mod monitor;
mod panel;
mod panels_api;
pub mod plain;
mod sponsor_api;
mod subs_api;

pub use api::{AppState, router};

/// Panel health summaries (also used by the Telegram /panels command).
pub fn panel_summaries(c: &rusqlite::Connection, now: i64) -> Vec<serde_json::Value> {
    panels_api::summaries(c, now).unwrap_or_default()
}

use crate::config::{Config, WebConfig};
use crate::domain::UnixMillis;
use crate::tls::{self, ReloadableCert};
use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;
use tokio::net::TcpListener;
use tokio::sync::Semaphore;
use tokio::task::JoinSet;
use tokio_util::sync::CancellationToken;

pub const MAX_CONNECTIONS: usize = 64;
pub const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(10);
pub const HEADER_TIMEOUT: Duration = Duration::from_secs(10);

/// Peer address made available to handlers.
#[derive(Debug, Clone, Copy)]
pub struct Peer(pub SocketAddr);

#[derive(Debug, thiserror::Error)]
pub enum WebError {
    #[error(transparent)]
    Tls(#[from] tls::TlsError),
    #[error("cannot listen on {addr}: {source} (is another service using the port?)")]
    Bind {
        addr: SocketAddr,
        source: std::io::Error,
    },
}

pub fn normalize(ip: IpAddr) -> IpAddr {
    match ip {
        IpAddr::V6(v6) => v6.to_ipv4_mapped().map_or(ip, IpAddr::V4),
        v4 => v4,
    }
}

pub fn source_allowed(w: &WebConfig, ip: IpAddr) -> bool {
    let ip = normalize(ip);
    w.allowed_sources.iter().any(|n| n.contains(&ip))
}

/// Connections from this host itself (loopback, or the listener's own
/// address as source) are always let through to the login, so the local
/// health check works with any source restriction. Authentication still
/// applies to them.
pub fn from_this_host(peer: IpAddr, local: Option<IpAddr>) -> bool {
    let peer = normalize(peer);
    peer.is_loopback() || local.map(normalize) == Some(peer)
}

/// Map a request path onto the router's root-relative routes. With a panel
/// path configured only `/<path>/...` is served; `/<path>` redirects to the
/// canonical URL with a slash; everything else gets the same generic 404
/// as an unknown route, so the path is not revealed.
pub enum Routed {
    Inner(axum::http::Uri),
    Redirect(String),
    NotFound,
}

pub fn route_base(prefix: &str, uri: &axum::http::Uri) -> Routed {
    if prefix.is_empty() {
        return Routed::Inner(uri.clone());
    }
    let path = uri.path();
    let Some(rest) = path.strip_prefix(prefix) else {
        return Routed::NotFound;
    };
    if rest.is_empty() {
        return Routed::Redirect(format!("{prefix}/"));
    }
    if !rest.starts_with('/') {
        return Routed::NotFound;
    }
    let pq = match uri.query() {
        Some(q) => format!("{rest}?{q}"),
        None => rest.to_string(),
    };
    pq.parse().map_or(Routed::NotFound, Routed::Inner)
}

/// Serve one request under the configured panel path.
pub async fn dispatch(
    app: axum::Router,
    prefix: &str,
    mut req: axum::extract::Request,
) -> axum::response::Response {
    use axum::response::IntoResponse;
    use tower::ServiceExt;
    match route_base(prefix, req.uri()) {
        Routed::Inner(u) => {
            *req.uri_mut() = u;
            match app.oneshot(req).await {
                Ok(r) => r,
                Err(e) => match e {},
            }
        }
        Routed::Redirect(to) => (
            axum::http::StatusCode::PERMANENT_REDIRECT,
            [
                (axum::http::header::LOCATION, to),
                (axum::http::header::CACHE_CONTROL, "no-store".to_string()),
            ],
        )
            .into_response(),
        Routed::NotFound => api::not_found(),
    }
}

/// A bound, ready-to-serve web listener. Binding is separated from serving
/// so that setup can verify the port before committing configuration.
pub struct WebServer {
    listener: TcpListener,
    cert: Arc<ReloadableCert>,
    cfg: Config,
    state: AppState,
}

impl WebServer {
    pub async fn bind(cfg: Config, state: AppState) -> Result<Self, WebError> {
        let w = &cfg.web;
        let load =
            || tls::load_for_start(&w.cert_path, &w.key_path, &w.public_host, UnixMillis::now());
        let (mut ck, mut summary, mut problem) = load()?;
        if problem.is_some() && w.tls_mode == crate::config::TlsMode::Lab {
            // Our own certificate: issue it again from the same CA.
            match crate::ops::renew_lab(&cfg, true) {
                Ok(_) => (ck, summary, problem) = load()?,
                Err(e) => tracing::error!(error = %e, "cannot re-issue the web certificate"),
            }
        }
        if let Some(e) = problem {
            tracing::error!(error = %e, "the web certificate is not valid now: browsers warn and server nodes refuse to connect until it is renewed (sudo ivm tls check)");
        }
        let cert = ReloadableCert::new(ck, summary);
        let addr = SocketAddr::new(w.bind, w.port);
        let listener = TcpListener::bind(addr)
            .await
            .map_err(|source| WebError::Bind { addr, source })?;
        Ok(Self {
            listener,
            cert,
            cfg,
            state,
        })
    }

    pub fn local_addr(&self) -> Option<SocketAddr> {
        self.listener.local_addr().ok()
    }

    pub fn cert(&self) -> Arc<ReloadableCert> {
        self.cert.clone()
    }

    pub async fn serve(self, shutdown: CancellationToken) -> Result<(), WebError> {
        let tls_cfg = tls::server_config(self.cert.clone())?;
        let acceptor = tokio_rustls::TlsAcceptor::from(tls_cfg);
        let app = router(self.state.clone());
        let origin: Arc<str> = self.cfg.web.origin().into();
        let prefix: Arc<str> = self.cfg.web.base_prefix().into();
        let conns = Arc::new(Semaphore::new(MAX_CONNECTIONS));
        let mut set = JoinSet::new();
        let reload = tokio::spawn(reload_loop(
            self.cert.clone(),
            self.cfg.web.clone(),
            shutdown.clone(),
        ));
        tracing::info!(
            addr = %self.listener.local_addr().map(|a| a.to_string()).unwrap_or_default(),
            origin = %self.cfg.web.origin(),
            panel_path = !self.cfg.web.panel_path.is_empty(),
            "web listener started"
        );
        loop {
            let (stream, peer) = tokio::select! {
                () = shutdown.cancelled() => break,
                Some(_) = set.join_next(), if !set.is_empty() => continue,
                r = self.listener.accept() => match r {
                    Ok(x) => x,
                    Err(e) => {
                        tracing::warn!(error = %e, "accept failed");
                        tokio::time::sleep(Duration::from_millis(50)).await;
                        continue;
                    }
                },
            };
            let local = stream.local_addr().ok().map(|a| a.ip());
            if !source_allowed(&self.cfg.web, peer.ip()) && !from_this_host(peer.ip(), local) {
                tracing::debug!(peer = %normalize(peer.ip()), "connection from disallowed source dropped");
                drop(stream);
                continue;
            }
            let Ok(permit) = conns.clone().try_acquire_owned() else {
                tracing::warn!("connection limit reached; dropping connection");
                continue;
            };
            let acceptor = acceptor.clone();
            let app = app.clone();
            let prefix = prefix.clone();
            let origin = origin.clone();
            let stop = shutdown.clone();
            set.spawn(async move {
                let _permit = permit;
                // A TLS connection starts with a handshake record (0x16).
                let mut first = [0u8; 1];
                match tokio::time::timeout(HANDSHAKE_TIMEOUT, stream.peek(&mut first)).await {
                    Ok(Ok(1)) if first[0].is_ascii_uppercase() => {
                        let _ = tokio::time::timeout(
                            HEADER_TIMEOUT,
                            plain::redirect_to_https(stream, &origin),
                        )
                        .await;
                        return;
                    }
                    Ok(Ok(1)) => {}
                    _ => return,
                }
                let tls =
                    match tokio::time::timeout(HANDSHAKE_TIMEOUT, acceptor.accept(stream)).await {
                        Ok(Ok(t)) => t,
                        _ => return,
                    };
                let svc = hyper::service::service_fn(
                    move |mut req: hyper::Request<hyper::body::Incoming>| {
                        req.extensions_mut().insert(Peer(peer));
                        let app = app.clone();
                        let prefix = prefix.clone();
                        async move {
                            Ok::<_, std::convert::Infallible>(
                                dispatch(app, &prefix, req.map(axum::body::Body::new)).await,
                            )
                        }
                    },
                );
                let conn = hyper::server::conn::http1::Builder::new()
                    .timer(hyper_util::rt::TokioTimer::new())
                    .header_read_timeout(HEADER_TIMEOUT)
                    .max_buf_size(64 * 1024)
                    .serve_connection(hyper_util::rt::TokioIo::new(tls), svc);
                tokio::pin!(conn);
                tokio::select! {
                    _ = conn.as_mut() => {}
                    () = stop.cancelled() => {
                        conn.as_mut().graceful_shutdown();
                        let _ = tokio::time::timeout(Duration::from_secs(2), conn).await;
                    }
                }
            });
        }
        let _ = tokio::time::timeout(Duration::from_secs(3), async {
            while set.join_next().await.is_some() {}
        })
        .await;
        set.abort_all();
        reload.abort();
        tracing::info!("web listener stopped");
        Ok(())
    }
}

/// Re-read certificate files every minute; swap in a valid replacement.
async fn reload_loop(cert: Arc<ReloadableCert>, w: WebConfig, stop: CancellationToken) {
    let mut last_err: Option<String> = None;
    loop {
        tokio::select! {
            () = stop.cancelled() => return,
            () = tokio::time::sleep(Duration::from_secs(60)) => {}
        }
        match cert.reload(&w.cert_path, &w.key_path, &w.public_host, UnixMillis::now()) {
            Ok(_) => last_err = None,
            Err(e) => {
                let msg = e.to_string();
                if last_err.as_deref() != Some(&msg) {
                    tracing::warn!(error = %msg, "certificate replacement rejected; keeping the current certificate");
                }
                last_err = Some(msg);
            }
        }
    }
}

#[cfg(test)]
mod base_tests {
    use super::*;

    fn r(prefix: &str, u: &str) -> String {
        match route_base(prefix, &u.parse().unwrap()) {
            Routed::Inner(u) => format!("inner {u}"),
            Routed::Redirect(t) => format!("redirect {t}"),
            Routed::NotFound => "404".into(),
        }
    }

    #[test]
    fn base_path_routing() {
        let p = "/K9mPx7Qa2VrN8sLd";
        assert_eq!(r(p, "/K9mPx7Qa2VrN8sLd/"), "inner /");
        assert_eq!(
            r(p, "/K9mPx7Qa2VrN8sLd/api/v1/session?x=1"),
            "inner /api/v1/session?x=1"
        );
        assert_eq!(r(p, "/K9mPx7Qa2VrN8sLd"), "redirect /K9mPx7Qa2VrN8sLd/");
        for bad in [
            "/",
            "/login",
            "/api/v1/session",
            "/K9mPx7Qa2VrN8sLdX/",
            "/k9mpx7qa2vrn8sld/",
            "/assets/app.js",
        ] {
            assert_eq!(r(p, bad), "404", "{bad}");
        }
        assert_eq!(r("", "/login"), "inner /login");
    }

    #[test]
    fn this_host_is_recognized() {
        let me: IpAddr = "203.0.113.10".parse().unwrap();
        assert!(from_this_host("127.0.0.1".parse().unwrap(), Some(me)));
        assert!(from_this_host(
            "::ffff:203.0.113.10".parse().unwrap(),
            Some(me)
        ));
        assert!(!from_this_host("198.51.100.7".parse().unwrap(), Some(me)));
    }
}
