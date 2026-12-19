//! Optional HTTPS dashboard (I04, A01-A03, U01).
//!
//! The accept loop checks the peer against `allowed_sources` before the TLS
//! handshake, bounds concurrent connections and handshake time, and serves
//! HTTP/1.1 through an axum router. There is no plaintext listener.

mod alerts_api;
mod api;
mod assets;
mod monitor;
mod panel;
mod panels_api;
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
use tower::ServiceExt;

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
        let (ck, summary) =
            tls::load_and_verify(&w.cert_path, &w.key_path, &w.public_host, UnixMillis::now())?;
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
            if !source_allowed(&self.cfg.web, peer.ip()) {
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
            let stop = shutdown.clone();
            set.spawn(async move {
                let _permit = permit;
                let tls =
                    match tokio::time::timeout(HANDSHAKE_TIMEOUT, acceptor.accept(stream)).await {
                        Ok(Ok(t)) => t,
                        _ => return,
                    };
                let svc = hyper::service::service_fn(
                    move |mut req: hyper::Request<hyper::body::Incoming>| {
                        req.extensions_mut().insert(Peer(peer));
                        app.clone().oneshot(req.map(axum::body::Body::new))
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
