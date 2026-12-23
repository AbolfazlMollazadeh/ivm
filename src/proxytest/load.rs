//! Quality of an established tunnel: time to first byte, throughput in both
//! directions, latency while data flows, and whether transfers break. Runs
//! over the same stream a normal configuration test uses, within the traffic
//! and time the operator agreed to.

use super::{Destination, Outcome, TestResult};
use crate::probes::http::Zeros;
use http_body_util::BodyExt;
use hyper_util::rt::{TokioExecutor, TokioIo};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::task::JoinSet;
use tokio::time::Instant;

/// Width of one throughput sample.
const STEP: Duration = Duration::from_millis(250);

pub struct Load {
    /// Path and query on the destination, for each direction.
    pub download: Option<String>,
    pub upload: Option<String>,
    /// Most bytes to move, both directions together.
    pub bytes: u64,
    /// Longest time for one direction.
    pub time: Duration,
    out: Mutex<Measured>,
    /// Everything handed to or received from the tunnel, also when a run is
    /// cut short.
    moved: Arc<AtomicU64>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Measured {
    pub tls_ms: Option<f64>,
    pub ttfb_ms: Option<f64>,
    pub idle_ms: Vec<f64>,
    /// Requests ran next to the transfers, so latency under load is known.
    pub parallel: bool,
    pub down: Option<Way>,
    pub up: Option<Way>,
}

/// One direction.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Way {
    pub bytes: u64,
    pub mbps: Option<f64>,
    /// Bytes per `STEP`.
    pub steps: Vec<u64>,
    pub loaded_ms: Vec<f64>,
    /// Why the transfer ended before its limit.
    pub broken: Option<String>,
}

impl Way {
    /// Longest time without any data, in seconds.
    pub fn stall_s(&self) -> f64 {
        let longest = self
            .steps
            .split(|b| *b > 0)
            .map(<[u64]>::len)
            .max()
            .unwrap_or(0);
        longest as f64 * STEP.as_secs_f64()
    }

    /// Share of samples with at least half the usual rate, the median of the
    /// samples in which data moved.
    pub fn steady_pct(&self) -> Option<f64> {
        // The first second is start-up.
        let v: Vec<f64> = self.steps.iter().skip(4).map(|b| *b as f64).collect();
        if v.len() < 8 {
            return None;
        }
        let moving: Vec<f64> = v.iter().copied().filter(|x| *x > 0.0).collect();
        let m = crate::probes::percentile(&moving, 50.0)?;
        Some(100.0 * v.iter().filter(|x| **x * 2.0 >= m).count() as f64 / v.len() as f64)
    }
}

impl Load {
    pub fn new(
        download: Option<String>,
        upload: Option<String>,
        bytes: u64,
        time: Duration,
    ) -> Arc<Self> {
        Arc::new(Self {
            download,
            upload,
            bytes,
            time,
            out: Mutex::default(),
            moved: Arc::default(),
        })
    }
    pub fn measured(&self) -> Measured {
        self.out().clone()
    }
    pub fn moved(&self) -> u64 {
        self.moved.load(Relaxed)
    }
    fn out(&self) -> std::sync::MutexGuard<'_, Measured> {
        self.out.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

type Body = Zeros;

#[derive(Clone)]
enum Client {
    One(Arc<tokio::sync::Mutex<hyper::client::conn::http1::SendRequest<Body>>>),
    Two(hyper::client::conn::http2::SendRequest<Body>),
}

struct Host {
    client: Client,
    host: String,
    port: u16,
}

impl Host {
    async fn send(
        &self,
        method: &str,
        path: &str,
        body: Body,
    ) -> Result<http::Response<hyper::body::Incoming>, String> {
        let auth = if self.port == 443 {
            self.host.clone()
        } else {
            format!("{}:{}", self.host, self.port)
        };
        let b = http::Request::builder()
            .method(method)
            .header("user-agent", concat!("IVM/", env!("CARGO_PKG_VERSION")))
            .header("content-type", "application/octet-stream");
        let b = match self.client {
            Client::One(_) => b.uri(path).header("host", auth),
            Client::Two(_) => b.uri(format!("https://{auth}{path}")),
        };
        let req = b
            .body(body)
            .map_err(|_| "this address cannot be requested".to_string())?;
        let cut = |_| "the connection was cut off".to_string();
        match &self.client {
            Client::One(c) => {
                let mut c = c.lock().await;
                c.ready().await.map_err(cut)?;
                c.send_request(req).await.map_err(cut)
            }
            Client::Two(c) => c.clone().send_request(req).await.map_err(cut),
        }
    }

    /// Round trip of one small request.
    async fn ping(&self, path: &str) -> Result<f64, String> {
        let t = Instant::now();
        let r = self
            .send("HEAD", path, Zeros::new(0, Arc::default()))
            .await?;
        let ms = t.elapsed().as_secs_f64() * 1000.0;
        let mut b = r.into_body();
        while b.frame().await.is_some() {}
        Ok(ms)
    }
}

fn traffic(e: impl std::fmt::Display) -> TestResult {
    TestResult::new(Outcome::TrafficFailed, 4, e.to_string())
}

/// Measure over a stream that ends at the destination. The values are in
/// `load` even when this fails or is dropped.
pub(super) async fn drive<S>(
    stream: S,
    dest: &Destination,
    roots: rustls::RootCertStore,
    load: &Load,
) -> Result<String, TestResult>
where
    S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    let mut cfg = rustls::ClientConfig::builder_with_provider(crate::tls::provider())
        .with_safe_default_protocol_versions()
        .map_err(traffic)?
        .with_root_certificates(roots)
        .with_no_client_auth();
    cfg.alpn_protocols = vec![b"h2".to_vec(), b"http/1.1".to_vec()];
    let name = rustls::pki_types::ServerName::try_from(dest.host.clone())
        .map_err(|_| traffic("invalid destination name"))?;
    let t = Instant::now();
    let tls = tokio_rustls::TlsConnector::from(Arc::new(cfg))
        .connect(name, stream)
        .await
        .map_err(|e| {
            traffic(format!(
                "TLS to the destination through the tunnel failed: {}",
                crate::probes::classify_tls(&e)
            ))
        })?;
    load.out().tls_ms = Some(t.elapsed().as_secs_f64() * 1000.0);
    let two = tls.get_ref().1.alpn_protocol() == Some(b"h2");
    let cut = |_| traffic("the destination closed the connection through the tunnel");
    if two {
        let (tx, conn) = hyper::client::conn::http2::Builder::new(TokioExecutor::new())
            .initial_stream_window_size(4 << 20)
            .initial_connection_window_size(8 << 20)
            .handshake(TokioIo::new(tls))
            .await
            .map_err(cut)?;
        run_on(conn, Client::Two(tx), dest, load).await
    } else {
        let (tx, conn) = hyper::client::conn::http1::handshake(TokioIo::new(tls))
            .await
            .map_err(cut)?;
        let c = Client::One(Arc::new(tokio::sync::Mutex::new(tx)));
        run_on(conn, c, dest, load).await
    }
}

/// The connection is driven here, not in its own task, so it ends with the
/// test.
async fn run_on<C>(
    conn: C,
    client: Client,
    dest: &Destination,
    load: &Load,
) -> Result<String, TestResult>
where
    C: Future<Output = Result<(), hyper::Error>>,
{
    let h = Arc::new(Host {
        client,
        host: dest.host.clone(),
        port: dest.port,
    });
    let work = measure(h, load);
    tokio::pin!(conn, work);
    tokio::select! {
        r = &mut work => r,
        // Requests still waiting report the closed connection themselves.
        _ = &mut conn => work.await,
    }
}

async fn measure(h: Arc<Host>, load: &Load) -> Result<String, TestResult> {
    let small = load
        .download
        .clone()
        .or_else(|| load.upload.clone())
        .unwrap_or_else(|| "/".into());
    let first = h.ping(&small).await.map_err(traffic)?;
    {
        let mut o = load.out();
        o.ttfb_ms = Some(first);
        o.parallel = matches!(h.client, Client::Two(_));
    }
    for _ in 0..8 {
        let v = h.ping(&small).await.map_err(traffic)?;
        load.out().idle_ms.push(v);
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    let ways = u64::from(load.download.is_some()) + u64::from(load.upload.is_some());
    let share = load.bytes / ways.max(1);
    // Upload first: a download that is stopped half way ends an HTTP/1.1
    // connection.
    if let Some(p) = &load.upload {
        let w = way(&h, p, &small, true, share, load).await;
        load.out().up = Some(w);
    }
    if let Some(p) = &load.download {
        let w = way(&h, p, &small, false, share, load).await;
        load.out().down = Some(w);
    }
    Ok("measured through the tunnel".into())
}

async fn way(h: &Arc<Host>, path: &str, small: &str, up: bool, limit: u64, load: &Load) -> Way {
    let done = Arc::new(AtomicU64::new(0));
    let two = matches!(h.client, Client::Two(_));
    let mut set: JoinSet<Result<(), String>> = JoinSet::new();
    for _ in 0..if two { 3 } else { 1 } {
        let (h, path) = (h.clone(), path.to_string());
        let (done, moved) = (done.clone(), load.moved.clone());
        let lanes = if two { 3 } else { 1 };
        set.spawn(async move {
            if up {
                push(&h, &path, limit / lanes, &done, &moved).await
            } else {
                pull(&h, &path, limit, &done, &moved).await
            }
        });
    }
    let pings = Arc::new(Mutex::new(Vec::new()));
    let mut side = JoinSet::new();
    if two {
        let (h, small, pings) = (h.clone(), small.to_string(), pings.clone());
        side.spawn(async move {
            // Let the queues fill first.
            tokio::time::sleep(Duration::from_millis(500)).await;
            while let Ok(v) = h.ping(&small).await {
                pings.lock().unwrap_or_else(PoisonError::into_inner).push(v);
                tokio::time::sleep(Duration::from_millis(200)).await;
            }
        });
    }
    let t0 = Instant::now();
    let mut w = Way::default();
    let mut tick = tokio::time::interval_at(t0 + STEP, STEP);
    // (when, bytes) of the samples, for the rate after start-up.
    let mut at: VecDeque<(Duration, u64)> = VecDeque::from([(Duration::ZERO, 0)]);
    let mut last = 0;
    loop {
        tokio::select! {
            r = set.join_next() => match r {
                None => break,
                Some(Ok(Err(e))) => { w.broken.get_or_insert(e); }
                Some(_) => {}
            },
            _ = tick.tick() => {
                let n = done.load(Relaxed);
                w.steps.push(n - last);
                last = n;
                at.push_back((t0.elapsed(), n));
                if t0.elapsed() >= load.time || n >= limit { break; }
            }
        }
    }
    let end = (t0.elapsed(), done.load(Relaxed));
    set.abort_all();
    side.abort_all();
    // The first second is start-up; leave it out when enough follows.
    let from = at
        .iter()
        .find(|(t, _)| *t >= Duration::from_secs(1) && end.0 - *t >= Duration::from_secs(1))
        .copied()
        .unwrap_or_default();
    let took = (end.0 - from.0).as_secs_f64();
    w.bytes = end.1;
    w.mbps = (end.1 > from.1 && took > 0.0).then(|| (end.1 - from.1) as f64 * 8.0 / 1e6 / took);
    w.loaded_ms = std::mem::take(&mut *pings.lock().unwrap_or_else(PoisonError::into_inner));
    w
}

fn ok(r: &http::Response<hyper::body::Incoming>) -> Result<(), String> {
    if r.status().is_success() {
        return Ok(());
    }
    Err(format!("the server answered HTTP {}", r.status().as_u16()))
}

/// Download until `limit` bytes arrived over all lanes.
async fn pull(
    h: &Host,
    path: &str,
    limit: u64,
    done: &AtomicU64,
    moved: &AtomicU64,
) -> Result<(), String> {
    while done.load(Relaxed) < limit {
        let r = h.send("GET", path, Zeros::new(0, Arc::default())).await?;
        ok(&r)?;
        let mut b = r.into_body();
        let mut any = false;
        while let Some(f) = b.frame().await {
            let f = f.map_err(|_| "the download was cut off".to_string())?;
            if let Some(d) = f.data_ref() {
                any = true;
                let n = d.len() as u64;
                moved.fetch_add(n, Relaxed);
                if done.fetch_add(n, Relaxed) + n >= limit {
                    return Ok(());
                }
            }
        }
        if !any {
            return Err("the download address returns no data".into());
        }
    }
    Ok(())
}

/// Upload in pieces; only a piece the server confirmed counts as delivered.
async fn push(
    h: &Host,
    path: &str,
    limit: u64,
    done: &AtomicU64,
    moved: &Arc<AtomicU64>,
) -> Result<(), String> {
    let (mut left, mut piece) = (limit, 64 * 1024);
    while left > 0 {
        let n = piece.min(left);
        let t = Instant::now();
        let r = h.send("POST", path, Zeros::new(n, moved.clone())).await?;
        ok(&r)?;
        let mut b = r.into_body();
        while let Some(f) = b.frame().await {
            f.map_err(|_| "the upload was cut off".to_string())?;
        }
        done.fetch_add(n, Relaxed);
        left -= n;
        // Pieces of about a quarter of a second keep the samples even.
        if t.elapsed() < STEP {
            piece = (piece * 2).min(8 << 20);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stalls_and_steadiness_come_from_the_samples() {
        let mut w = Way {
            steps: vec![0, 1, 5, 9, 10, 10, 10, 10, 10, 10, 10, 10],
            ..Default::default()
        };
        assert_eq!(w.stall_s(), 0.25);
        assert_eq!(w.steady_pct(), Some(100.0));
        w.steps = vec![10, 10, 10, 10, 10, 0, 0, 0, 0, 10, 10, 10];
        assert_eq!(w.stall_s(), 1.0);
        assert_eq!(w.steady_pct(), Some(50.0));
        w.steps.truncate(6);
        assert_eq!(w.steady_pct(), None);
    }
}
