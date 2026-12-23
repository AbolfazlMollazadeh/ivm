//! Per-configuration proof (V03, V04).
//!
//! Stage 1 (fetch, parse) lives in `subs`. This module runs stages 2-5 for
//! one configuration:
//!
//! 2. resolve the proxy server and connect with the intended transport;
//!    the address policy is enforced on every resolved address,
//! 3. establish the protocol (authenticated tunnel),
//! 4. send one HTTPS request THROUGH that tunnel to the operator-approved
//!    destination, carrying a per-test nonce, and verify the response,
//! 5. tear everything down. Direct fallback is impossible by construction:
//!    the worker has exactly one outbound (the tunnel) and no direct route,
//!    and a failed tunnel can only fail the test.
//!
//! Engines: `shoes` (MIT, pinned, separate supervised process) for VLESS,
//! VMess, Trojan, Shadowsocks, SOCKS5 and HTTP(S) proxies; IVM's own Rust
//! clients for Hysteria2 and TUIC v5 (QUIC); boringtun (Noise IK) with a
//! smoltcp userspace TCP/IP stack for WireGuard (no TUN device, no root).

// Stage functions return the final, fully described test result as their
// error; it is produced once per test, not on a hot path, so boxing it
// would only add an allocation.
#![allow(clippy::result_large_err)]

pub mod load;
pub mod quic;
pub mod shoes;
pub mod wg;

use std::net::{IpAddr, SocketAddr};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

use crate::subs::parse::{Family, ProxyConfig};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    Verified,
    FetchFailed,
    ParseFailed,
    Unsupported,
    ResolveFailed,
    TransportFailed,
    HandshakeFailed,
    TrafficFailed,
    Inconclusive,
    /// No approved test destination yet: nothing was sent.
    Waiting,
}

impl Outcome {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Verified => "verified",
            Self::FetchFailed => "fetch_failed",
            Self::ParseFailed => "parse_failed",
            Self::Unsupported => "unsupported",
            Self::ResolveFailed => "resolve_failed",
            Self::TransportFailed => "transport_failed",
            Self::HandshakeFailed => "handshake_failed",
            Self::TrafficFailed => "traffic_failed",
            Self::Inconclusive => "inconclusive",
            Self::Waiting => "waiting",
        }
    }
    /// Counts toward availability (known outcome about the configuration).
    pub fn is_known(self) -> bool {
        !matches!(self, Self::Inconclusive | Self::Waiting | Self::Unsupported)
    }
}

/// Unobservable stages stay `None`.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Timings {
    pub resolve_ms: Option<f64>,
    pub connect_ms: Option<f64>,
    pub handshake_ms: Option<f64>,
    pub request_ms: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct TestResult {
    pub outcome: Outcome,
    /// Stage reached (1-5).
    pub stage: u8,
    pub reason: String,
    pub timings: Timings,
    /// The configuration disables certificate verification.
    pub cert_unverified: bool,
    pub engine: String,
    /// How the response was bound to this test.
    pub bound: Option<String>,
}

impl TestResult {
    fn new(outcome: Outcome, stage: u8, reason: impl Into<String>) -> Self {
        Self {
            outcome,
            stage,
            reason: crate::redact::redact(&reason.into()).into_owned(),
            timings: Timings::default(),
            cert_unverified: false,
            engine: String::new(),
            bound: None,
        }
    }
}

/// The operator-approved destination for traffic tests.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Destination {
    pub host: String,
    pub port: u16,
    pub path: String,
    pub expect_status: u16,
    /// Text the response body must contain.
    pub marker: Option<String>,
    /// The destination echoes the `ivm-test` nonce (an IVM echo endpoint):
    /// the response is then cryptographically bound to this test.
    pub echo_nonce: bool,
}

impl Destination {
    pub fn parse(
        url: &str,
        expect_status: u16,
        marker: Option<String>,
        echo_nonce: bool,
    ) -> Result<Self, String> {
        let o = crate::panels::http::Origin::parse(url).map_err(|e| e.to_string())?;
        let path = url
            .trim()
            .trim_start_matches("https://")
            .find('/')
            .map(|i| url.trim().trim_start_matches("https://")[i..].to_string())
            .unwrap_or_else(|| "/".into());
        if !(100..=599).contains(&expect_status) {
            return Err("expected status must be 100-599".into());
        }
        Ok(Self {
            host: o.host,
            port: o.port,
            path,
            expect_status,
            marker: marker.filter(|m| !m.is_empty()),
            echo_nonce,
        })
    }
}

/// Test environment: engine location, address policy and trust roots.
#[derive(Clone)]
pub struct Env {
    pub engine: Option<PathBuf>,
    /// Owner-approved internal ranges (empty = public addresses only).
    pub allow_private: Vec<ipnet::IpNet>,
    /// Roots for the destination (None = system roots).
    pub dest_roots: Option<Arc<rustls::RootCertStore>>,
    /// Extra roots for QUIC proxy servers (None = system roots).
    pub proxy_roots: Option<Arc<rustls::RootCertStore>>,
    pub deadline: Duration,
    /// Measure quality instead of sending one request.
    pub load: Option<Arc<load::Load>>,
}

impl Env {
    pub fn system(engine: Option<PathBuf>) -> Self {
        Self {
            engine,
            allow_private: vec![],
            dest_roots: None,
            proxy_roots: None,
            deadline: Duration::from_secs(20),
            load: None,
        }
    }
}

fn is_private(ip: &IpAddr) -> bool {
    match ip {
        IpAddr::V4(v) => {
            let o = v.octets();
            v.is_loopback()
                || v.is_private()
                || v.is_link_local()
                || (o[0] == 100 && (64..128).contains(&o[1]))
                || o[0] == 0
        }
        IpAddr::V6(v) => {
            v.is_loopback()
                || (v.segments()[0] & 0xfe00) == 0xfc00
                || (v.segments()[0] & 0xffc0) == 0xfe80
                || v.to_ipv4_mapped()
                    .is_some_and(|m| is_private(&IpAddr::V4(m)))
        }
    }
}

/// The address policy (V04): metadata and special addresses are always
/// refused; private, loopback and link-local only when owner-approved.
pub fn allowed(ip: &IpAddr, env: &Env) -> bool {
    allowed_with(ip, &env.allow_private)
}

/// The same policy for any caller holding the approved ranges.
pub fn allowed_with(ip: &IpAddr, approved: &[ipnet::IpNet]) -> bool {
    if crate::probes::forbidden(ip) {
        return false;
    }
    !is_private(ip) || approved.iter().any(|n| n.contains(ip))
}

/// Resolve and filter with the policy. Errors are stage-2 results.
pub async fn resolve(host: &str, port: u16, env: &Env) -> Result<Vec<SocketAddr>, TestResult> {
    let addrs: Vec<SocketAddr> = match tokio::time::timeout(
        Duration::from_secs(5),
        tokio::net::lookup_host((host, port)),
    )
    .await
    {
        Ok(Ok(a)) => a.collect(),
        Ok(Err(_)) => {
            return Err(TestResult::new(
                Outcome::ResolveFailed,
                2,
                "the server name does not resolve",
            ));
        }
        Err(_) => {
            return Err(TestResult::new(
                Outcome::ResolveFailed,
                2,
                "name resolution timed out",
            ));
        }
    };
    let ok: Vec<_> = addrs
        .iter()
        .filter(|a| allowed(&a.ip(), env))
        .copied()
        .collect();
    if ok.is_empty() {
        return Err(TestResult::new(
            Outcome::ResolveFailed,
            2,
            if addrs.is_empty() {
                "no address".to_string()
            } else {
                "the server resolves only to addresses refused by policy".to_string()
            },
        ));
    }
    Ok(ok)
}

fn nonce() -> String {
    let b = crate::secrets::random_bytes::<12>().unwrap_or([7; 12]);
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn ms(t: Instant) -> f64 {
    (t.elapsed().as_secs_f64() * 1000.0 * 10.0).round() / 10.0
}

/// Stage 4: one HTTPS request to the destination over an established
/// tunnel stream. Returns how the response was bound to this test.
pub(crate) async fn https_request<S>(
    stream: S,
    dest: &Destination,
    env: &Env,
) -> Result<String, TestResult>
where
    S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    let roots = env
        .dest_roots
        .as_deref()
        .cloned()
        .unwrap_or_else(crate::probes::tls_roots);
    if let Some(l) = &env.load {
        return load::drive(stream, dest, roots, l).await;
    }
    let cfg = rustls::ClientConfig::builder_with_provider(crate::tls::provider())
        .with_safe_default_protocol_versions()
        .map_err(|e| TestResult::new(Outcome::Inconclusive, 4, e.to_string()))?
        .with_root_certificates(roots)
        .with_no_client_auth();
    let name = rustls::pki_types::ServerName::try_from(dest.host.clone())
        .map_err(|_| TestResult::new(Outcome::Inconclusive, 4, "invalid destination name"))?;
    let mut tls = tokio_rustls::TlsConnector::from(Arc::new(cfg))
        .connect(name, stream)
        .await
        .map_err(|e| {
            TestResult::new(
                Outcome::TrafficFailed,
                4,
                format!(
                    "TLS to the destination through the tunnel failed: {}",
                    crate::probes::classify_tls(&e)
                ),
            )
        })?;
    let n = nonce();
    let sep = if dest.path.contains('?') { '&' } else { '?' };
    let host = if dest.port == 443 {
        dest.host.clone()
    } else {
        format!("{}:{}", dest.host, dest.port)
    };
    let req = format!(
        "GET {}{sep}ivm-test={n} HTTP/1.1\r\nHost: {host}\r\nUser-Agent: IVM/{}\r\nAccept: */*\r\nCache-Control: no-cache\r\nConnection: close\r\n\r\n",
        dest.path,
        env!("CARGO_PKG_VERSION")
    );
    tls.write_all(req.as_bytes()).await.map_err(|e| {
        TestResult::new(
            Outcome::TrafficFailed,
            4,
            format!("request write failed: {}", e.kind()),
        )
    })?;
    let mut buf = Vec::new();
    let mut chunk = [0u8; 8192];
    while buf.len() < 64 * 1024 {
        match tls.read(&mut chunk).await {
            Ok(0) => break,
            Ok(k) => buf.extend_from_slice(&chunk[..k]),
            Err(_) if !buf.is_empty() => break,
            Err(e) => {
                return Err(TestResult::new(
                    Outcome::TrafficFailed,
                    4,
                    format!("no response through the tunnel: {}", e.kind()),
                ));
            }
        }
    }
    let text = String::from_utf8_lossy(&buf);
    let status: Option<u16> = text
        .lines()
        .next()
        .and_then(|l| l.split_whitespace().nth(1))
        .and_then(|s| s.parse().ok());
    let Some(status) = status else {
        return Err(TestResult::new(
            Outcome::TrafficFailed,
            4,
            "malformed or empty response through the tunnel",
        ));
    };
    if status != dest.expect_status {
        return Err(TestResult::new(
            Outcome::TrafficFailed,
            4,
            format!(
                "unexpected status {status} (expected {})",
                dest.expect_status
            ),
        ));
    }
    let body = text.split_once("\r\n\r\n").map(|x| x.1).unwrap_or("");
    if let Some(m) = &dest.marker
        && !body.contains(m.as_str())
    {
        return Err(TestResult::new(
            Outcome::TrafficFailed,
            4,
            "the expected marker is missing from the response",
        ));
    }
    if dest.echo_nonce {
        if !body.contains(&n) {
            return Err(TestResult::new(
                Outcome::TrafficFailed,
                4,
                "the response does not echo this test's nonce",
            ));
        }
        return Ok("nonce echoed by the destination".into());
    }
    Ok(format!(
        "status {status}{}",
        if dest.marker.is_some() {
            " and marker"
        } else {
            ""
        }
    ))
}

/// Whether the destination answers IVM directly, without any tunnel. Cached
/// for a minute so a batch of tests checks it once.
pub async fn destination_reachable(dest: &Destination, env: &Env) -> bool {
    static LAST: std::sync::Mutex<Option<(Instant, String, bool)>> = std::sync::Mutex::new(None);
    let key = format!("{}:{}{}", dest.host, dest.port, dest.path);
    if let Ok(g) = LAST.lock()
        && let Some((t, k, ok)) = g.as_ref()
        && *k == key
        && t.elapsed() < Duration::from_secs(60)
    {
        return *ok;
    }
    let ok = async {
        let addrs = resolve(&dest.host, dest.port, env).await.ok()?;
        let tcp = tokio::time::timeout(
            Duration::from_secs(6),
            tokio::net::TcpStream::connect(addrs.first()?),
        )
        .await
        .ok()?
        .ok()?;
        tokio::time::timeout(Duration::from_secs(8), https_request(tcp, dest, env))
            .await
            .ok()?
            .ok()
    }
    .await
    .is_some();
    if let Ok(mut g) = LAST.lock() {
        *g = Some((Instant::now(), key, ok));
    }
    ok
}

/// A failure at the destination stage says nothing about the configuration
/// when the destination does not answer IVM directly either: one shared
/// endpoint must not mark every configuration offline.
pub async fn guard_shared_destination(r: TestResult, dest: &Destination, env: &Env) -> TestResult {
    if r.outcome != Outcome::TrafficFailed || destination_reachable(dest, env).await {
        return r;
    }
    TestResult {
        outcome: Outcome::Inconclusive,
        reason: format!(
            "the test destination does not answer IVM directly either, so this says nothing about the configuration ({})",
            r.reason
        ),
        ..r
    }
}

/// Run stages 2-5 for one configuration with an overall deadline.
pub async fn run(cfg: &ProxyConfig, dest: &Destination, env: &Env) -> TestResult {
    let t0 = Instant::now();
    let fut = run_inner(cfg, dest, env);
    let mut r = match tokio::time::timeout(env.deadline, fut).await {
        Ok(r) => r,
        Err(_) => TestResult::new(
            Outcome::Inconclusive,
            0,
            "the test exceeded its deadline and was torn down",
        ),
    };
    if r.engine.is_empty() {
        r.engine = engine_name(cfg.family).into();
    }
    if r.outcome == Outcome::Verified && r.timings.request_ms.is_none() {
        r.timings.request_ms = Some(ms(t0));
    }
    r
}

pub fn engine_name(f: Family) -> &'static str {
    match f {
        Family::Hysteria2 | Family::Tuic => "ivm-quic",
        Family::Wireguard => "ivm-wireguard",
        _ => shoes::ENGINE,
    }
}

async fn run_inner(cfg: &ProxyConfig, dest: &Destination, env: &Env) -> TestResult {
    if let Err(why) = supported(cfg, env) {
        return TestResult::new(Outcome::Unsupported, 1, why);
    }
    let t = Instant::now();
    let addrs = match resolve(&cfg.server, cfg.port, env).await {
        Ok(a) => a,
        Err(r) => return r,
    };
    let resolve_ms = ms(t);
    let mut r = match cfg.family {
        Family::Hysteria2 | Family::Tuic => quic::run(cfg, addrs[0], dest, env).await,
        Family::Wireguard => wg::run(cfg, addrs[0], dest, env).await,
        _ => shoes::run(cfg, addrs[0], dest, env).await,
    };
    r.timings.resolve_ms = Some(resolve_ms);
    r
}

/// Whether IVM can test this exact variant. Parsing alone proves nothing.
pub fn supported(cfg: &ProxyConfig, env: &Env) -> Result<(), String> {
    match cfg.family {
        Family::Wireguard => wg::params(cfg).map(|_| ()),
        Family::Hysteria2 | Family::Tuic => quic::supported(cfg),
        _ => {
            if env.engine.is_none() {
                return Err(format!("the {} engine is not installed", shoes::ENGINE));
            }
            shoes::supported(cfg)
        }
    }
}

/// Minimal SOCKS5 CONNECT (no auth) to the local worker inbound.
pub(crate) async fn socks_connect(
    s: &mut tokio::net::TcpStream,
    host: &str,
    port: u16,
) -> Result<(), u8> {
    let io = |_| 0xffu8;
    s.write_all(&[5, 1, 0]).await.map_err(io)?;
    let mut r = [0u8; 2];
    s.read_exact(&mut r).await.map_err(io)?;
    if r != [5, 0] {
        return Err(0xfe);
    }
    let mut req = vec![5, 1, 0, 3, u8::try_from(host.len()).map_err(|_| 0xfdu8)?];
    req.extend_from_slice(host.as_bytes());
    req.extend_from_slice(&port.to_be_bytes());
    s.write_all(&req).await.map_err(io)?;
    let mut head = [0u8; 4];
    s.read_exact(&mut head).await.map_err(io)?;
    if head[1] != 0 {
        return Err(head[1]);
    }
    let skip = match head[3] {
        1 => 4 + 2,
        4 => 16 + 2,
        3 => {
            let mut l = [0u8; 1];
            s.read_exact(&mut l).await.map_err(io)?;
            usize::from(l[0]) + 2
        }
        _ => return Err(0xfc),
    };
    let mut rest = vec![0u8; skip];
    s.read_exact(&mut rest).await.map_err(io)?;
    Ok(())
}

#[cfg(test)]
mod tests;
