//! Authorized target checks: seventeen protocol types on one probe engine.
//!
//! Every check returns one final outcome per address family: `ok`, `failed`
//! (the target was measured and did not meet expectations) or `unknown`
//! (IVM could not produce a target result, e.g. missing permission or no
//! address of that family). Outcomes keep their failing stage and reason so
//! DNS failure, refusal, timeout, routing error, TLS failure and HTTP status
//! stay distinct.
//!
//! Shared by all types: one deadline per check, name resolution and address
//! choice ([`Ctx`]), the trust store, TLS and QUIC set-up ([`secure`]). Each
//! module adds only what its protocol must prove. Measured values that are
//! not the main latency (phases, certificate days, clock offset) are `facts`.

pub mod dns;
pub mod dnsq;
pub(crate) mod http;
mod icmp;
pub(crate) mod secure;
mod text;
pub mod trace;
mod udp;

pub(crate) use secure::{classify_tls, tls_roots};
pub use udp::UDP_DNS;

use serde::{Deserialize, Serialize};
use std::net::{IpAddr, SocketAddr};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Protocol {
    Icmp,
    Tcp,
    Udp,
    Dns,
    Http,
    Https,
    Tls,
    Quic,
    Http2,
    Http3,
    Websocket,
    Doh,
    Dot,
    Doq,
    Ntp,
    Ssh,
    Stun,
}

impl Protocol {
    pub const ALL: [Protocol; 17] = [
        Protocol::Icmp,
        Protocol::Tcp,
        Protocol::Udp,
        Protocol::Dns,
        Protocol::Http,
        Protocol::Https,
        Protocol::Tls,
        Protocol::Quic,
        Protocol::Http2,
        Protocol::Http3,
        Protocol::Websocket,
        Protocol::Doh,
        Protocol::Dot,
        Protocol::Doq,
        Protocol::Ntp,
        Protocol::Ssh,
        Protocol::Stun,
    ];
    pub fn as_str(self) -> &'static str {
        match self {
            Protocol::Icmp => "icmp",
            Protocol::Tcp => "tcp",
            Protocol::Udp => "udp",
            Protocol::Dns => "dns",
            Protocol::Http => "http",
            Protocol::Https => "https",
            Protocol::Tls => "tls",
            Protocol::Quic => "quic",
            Protocol::Http2 => "http2",
            Protocol::Http3 => "http3",
            Protocol::Websocket => "websocket",
            Protocol::Doh => "doh",
            Protocol::Dot => "dot",
            Protocol::Doq => "doq",
            Protocol::Ntp => "ntp",
            Protocol::Ssh => "ssh",
            Protocol::Stun => "stun",
        }
    }
    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|p| p.as_str() == s)
    }
    /// Port used when the operator gives none; `None`: a port is required
    /// (or, for ICMP, does not exist).
    pub fn default_port(self) -> Option<u16> {
        match self {
            Protocol::Icmp | Protocol::Tcp | Protocol::Udp => None,
            Protocol::Dns => Some(53),
            Protocol::Http => Some(80),
            Protocol::Https
            | Protocol::Tls
            | Protocol::Quic
            | Protocol::Http2
            | Protocol::Http3
            | Protocol::Websocket
            | Protocol::Doh => Some(443),
            Protocol::Dot | Protocol::Doq => Some(853),
            Protocol::Ntp => Some(123),
            Protocol::Ssh => Some(22),
            Protocol::Stun => Some(3478),
        }
    }
    /// Known to nodes before 1.0.7. An older node cannot read a check list
    /// that names any other type.
    pub fn in_first_release(self) -> bool {
        use Protocol::*;
        matches!(self, Icmp | Tcp | Udp | Dns | Http | Https)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Family {
    V4,
    V6,
}

impl Family {
    pub fn as_str(self) -> &'static str {
        match self {
            Family::V4 => "v4",
            Family::V6 => "v6",
        }
    }
    pub fn matches(self, ip: &IpAddr) -> bool {
        matches!(
            (self, ip),
            (Family::V4, IpAddr::V4(_)) | (Family::V6, IpAddr::V6(_))
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CheckOutcome {
    Ok,
    Failed,
    Unknown,
}

impl CheckOutcome {
    pub fn as_str(self) -> &'static str {
        match self {
            CheckOutcome::Ok => "ok",
            CheckOutcome::Failed => "failed",
            CheckOutcome::Unknown => "unknown",
        }
    }
}

/// Result of one check for one address family.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct CheckResult {
    pub family: Family,
    pub outcome: CheckOutcome,
    /// Last stage reached: resolve, connect, tls, request, response, icmp, query.
    pub stage: &'static str,
    /// Stable reason code on failure/unknown.
    pub reason: Option<&'static str>,
    pub latency_ms: Option<f64>,
    pub rtt_min_ms: Option<f64>,
    pub rtt_avg_ms: Option<f64>,
    pub rtt_max_ms: Option<f64>,
    pub jitter_ms: Option<f64>,
    pub sent: Option<u32>,
    pub received: Option<u32>,
    /// Small redacted human detail (status code, resolver, cert expiry).
    pub detail: Option<String>,
    /// Other measured numbers by name: phases in ms, days, percentiles.
    pub facts: Vec<(&'static str, f64)>,
}

impl CheckResult {
    fn new(
        family: Family,
        outcome: CheckOutcome,
        stage: &'static str,
        reason: Option<&'static str>,
    ) -> Self {
        Self {
            family,
            outcome,
            stage,
            reason,
            latency_ms: None,
            rtt_min_ms: None,
            rtt_avg_ms: None,
            rtt_max_ms: None,
            jitter_ms: None,
            sent: None,
            received: None,
            detail: None,
            facts: Vec::new(),
        }
    }
    #[cfg(test)]
    pub(crate) fn ok(family: Family, stage: &'static str, ms: f64) -> Self {
        let mut r = Self::new(family, CheckOutcome::Ok, stage, None);
        r.latency_ms = Some(ms);
        r
    }
    #[cfg(test)]
    pub(crate) fn fail(family: Family, stage: &'static str, reason: &'static str) -> Self {
        Self::new(family, CheckOutcome::Failed, stage, Some(reason))
    }
}

/// Settings beyond destination and expectation; which ones apply depends on
/// the protocol. Everything is optional and has a safe default.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Options {
    /// ICMP, UDP, NTP, STUN, WebSocket: requests per check (1-20).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub samples: Option<u8>,
    /// Milliseconds between them (50-2000).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub spacing_ms: Option<u16>,
    /// TLS server name when it differs from the destination.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sni: Option<String>,
    /// TLS and QUIC: application protocol to negotiate ("h3", "h2").
    #[serde(skip_serializing_if = "Option::is_none")]
    pub alpn: Option<String>,
    /// DoH, DoT, DoQ: the name to ask for.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub query: Option<String>,
    /// DNS types: record type; default A (IPv4) or AAAA (IPv6).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub record: Option<String>,
    /// DNS: ask over TCP from the start.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tcp: Option<bool>,
    /// HTTP types: follow redirects on the same host (at most 5).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub follow: Option<bool>,
    /// WebSocket: without TLS.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub plain: Option<bool>,
    /// TCP, UDP, WebSocket: text to send; `expect` must then be in the reply.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub send: Option<String>,
    /// SSH: also read the server's key exchange offer (never logs in).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub handshake: Option<bool>,
    /// Shown as degraded above these values.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub warn_ms: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub warn_loss_pct: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub warn_jitter_ms: Option<u32>,
    /// Certificate checks: warn this many days before expiry (default 14).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub warn_cert_days: Option<u16>,
}

impl Options {
    /// Only what decides what is asked: the rest leaves results comparable.
    pub fn request(&self) -> Self {
        Self {
            samples: None,
            spacing_ms: None,
            warn_ms: None,
            warn_loss_pct: None,
            warn_jitter_ms: None,
            warn_cert_days: None,
            ..self.clone()
        }
    }

    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    pub fn validate(&self) -> Result<(), &'static str> {
        let name = |v: &Option<String>| {
            v.as_ref().is_none_or(|n| {
                let n = n.trim_end_matches('.');
                !n.is_empty()
                    && n.len() <= 253
                    && n.split('.').all(|l| {
                        !l.is_empty()
                            && l.len() <= 63
                            && l.bytes()
                                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
                    })
            })
        };
        let within = |v: Option<u32>, lo: u32, hi: u32| v.is_none_or(|x| (lo..=hi).contains(&x));
        if !within(self.samples.map(u32::from), 1, 20) {
            return Err("samples must be 1-20");
        }
        if !within(self.spacing_ms.map(u32::from), 50, 2000) {
            return Err("sample spacing must be 50-2000 ms");
        }
        if !name(&self.sni) {
            return Err("the TLS server name must be a DNS name");
        }
        if !name(&self.query) {
            return Err("the name to look up must be a DNS name");
        }
        if self
            .record
            .as_deref()
            .is_some_and(|r| dns::type_code(r).is_none())
        {
            return Err("unknown DNS record type");
        }
        if self.alpn.as_ref().is_some_and(|a| {
            a.is_empty() || a.len() > 32 || !a.bytes().all(|b| b.is_ascii_graphic())
        }) {
            return Err("the application protocol must be 1-32 visible characters");
        }
        if self
            .send
            .as_ref()
            .is_some_and(|x| x.is_empty() || x.len() > 512)
        {
            return Err("text to send must be 1-512 characters");
        }
        if !within(self.warn_ms, 1, 60_000)
            || !within(self.warn_jitter_ms, 1, 60_000)
            || !within(self.warn_loss_pct.map(u32::from), 1, 100)
            || !within(self.warn_cert_days.map(u32::from), 1, 365)
        {
            return Err("a warning threshold is out of range");
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TargetSpec {
    pub protocol: Protocol,
    pub host: String,
    pub port: Option<u16>,
    /// HTTP types: path, default "/".
    pub path: Option<String>,
    /// HTTP: expected status ("200", "2xx") and optional body marker after
    /// "|"; DNS types: expected record; TCP, UDP, WebSocket: expected reply.
    pub expect: Option<String>,
    pub timeout: Duration,
    pub options: Options,
}

impl TargetSpec {
    fn port(&self) -> Result<u16, Fail> {
        self.port
            .or(self.protocol.default_port())
            .ok_or(Fail::unknown("resolve", "port_missing"))
    }
}

/// Why a check did not succeed.
#[derive(Debug)]
pub(crate) struct Fail {
    stage: &'static str,
    reason: &'static str,
    /// IVM could not measure the target (never counted against it).
    unknown: bool,
    detail: Option<String>,
    latency_ms: Option<f64>,
}

impl Fail {
    fn new(stage: &'static str, reason: &'static str) -> Self {
        Self {
            stage,
            reason,
            unknown: false,
            detail: None,
            latency_ms: None,
        }
    }
    fn unknown(stage: &'static str, reason: &'static str) -> Self {
        Self {
            unknown: true,
            ..Self::new(stage, reason)
        }
    }
    fn detail(mut self, d: impl Into<String>) -> Self {
        self.detail = Some(d.into());
        self
    }
    fn after(mut self, ms: f64) -> Self {
        self.latency_ms = Some(ms);
        self
    }
}

/// A successful check: the stage that proves it, and what was measured.
#[derive(Debug, Default)]
pub(crate) struct Done {
    stage: &'static str,
    latency_ms: Option<f64>,
    detail: Option<String>,
}

fn done(stage: &'static str, latency_ms: f64, detail: impl Into<String>) -> Result<Done, Fail> {
    Ok(Done {
        stage,
        latency_ms: Some(latency_ms),
        detail: Some(detail.into()),
    })
}

/// Round trips of the requests sent in one check, in sending order
/// (`None`: no valid reply in time).
#[derive(Debug, Default, Clone)]
pub(crate) struct Samples(Vec<Option<f64>>);

/// State of one running check: its deadline and what was measured so far
/// (kept when a later stage fails).
pub(crate) struct Ctx {
    family: Family,
    start: Instant,
    deadline: Instant,
    facts: Vec<(&'static str, f64)>,
    samples: Option<Samples>,
    roots: Option<std::sync::Arc<rustls::RootCertStore>>,
}

impl Ctx {
    fn left(&self) -> Duration {
        self.deadline.saturating_duration_since(Instant::now())
    }
    fn fact(&mut self, name: &'static str, v: f64) {
        self.facts.retain(|f| f.0 != name);
        self.facts.push((name, (v * 100.0).round() / 100.0));
    }
    /// Run `f` until the deadline; `late` says what running out means.
    async fn within<T>(
        &self,
        late: Fail,
        f: impl std::future::Future<Output = T>,
    ) -> Result<T, Fail> {
        tokio::time::timeout(self.left(), f).await.map_err(|_| late)
    }

    /// Addresses of `host` in this family, never a forbidden one.
    async fn resolve(&mut self, host: &str, port: u16) -> Result<Vec<SocketAddr>, Fail> {
        let family = self.family;
        if let Ok(ip) = host.parse::<IpAddr>() {
            if !family.matches(&ip) {
                return Err(Fail::unknown("resolve", "family_unavailable"));
            }
            if forbidden(&ip) {
                return Err(Fail::unknown("resolve", "forbidden_destination"));
            }
            return Ok(vec![SocketAddr::new(ip, port)]);
        }
        let t0 = Instant::now();
        let found: Vec<SocketAddr> = self
            .within(
                Fail::new("resolve", "dns_timeout"),
                tokio::net::lookup_host((host, port)),
            )
            .await?
            .map_err(|_| Fail::new("resolve", "dns_failure"))?
            .filter(|a| family.matches(&a.ip()))
            .collect();
        self.fact("dns", ms(t0.elapsed()));
        if found.is_empty() {
            return Err(Fail::unknown("resolve", "family_unavailable"));
        }
        let allowed: Vec<_> = found.into_iter().filter(|a| !forbidden(&a.ip())).collect();
        if allowed.is_empty() {
            return Err(Fail::unknown("resolve", "forbidden_destination"));
        }
        Ok(allowed)
    }

    /// Resolve and open a TCP connection. When a name has several addresses
    /// and the first does not answer, the second gets the remaining half.
    async fn connect(
        &mut self,
        host: &str,
        port: u16,
    ) -> Result<(tokio::net::TcpStream, SocketAddr), Fail> {
        let addrs = self.resolve(host, port).await?;
        let mut last = Fail::new("connect", "timeout");
        for (i, addr) in addrs.iter().take(2).enumerate() {
            let more = i == 0 && addrs.len() > 1;
            let wait = if more { self.left() / 2 } else { self.left() };
            let t0 = Instant::now();
            match tokio::time::timeout(wait, tokio::net::TcpStream::connect(addr)).await {
                Ok(Ok(s)) => {
                    let _ = s.set_nodelay(true);
                    self.fact("connect", ms(t0.elapsed()));
                    if i > 0 {
                        self.fact("addresses_failed", i as f64);
                    }
                    return Ok((s, *addr));
                }
                Ok(Err(e)) => {
                    let reason = classify_connect(&e);
                    last = if reason == "family_unavailable" {
                        Fail::unknown("connect", reason)
                    } else {
                        Fail::new("connect", reason).detail(addr.to_string())
                    };
                }
                Err(_) => last = Fail::new("connect", "timeout").detail(addr.to_string()),
            }
        }
        Err(last)
    }
}

fn ms(d: Duration) -> f64 {
    d.as_secs_f64() * 1000.0
}

/// Addresses that are never checked, even if an operator enters them:
/// cloud metadata endpoints and unspecified/multicast addresses.
pub fn forbidden(ip: &IpAddr) -> bool {
    // An IPv4 address can be written, and is reachable, inside an IPv6 one.
    let inner = match ip {
        IpAddr::V4(v4) => Some(*v4),
        IpAddr::V6(v6) => {
            let s = v6.segments();
            let last = || {
                let [a, b, c, d] = (u32::from(s[6]) << 16 | u32::from(s[7])).to_be_bytes();
                std::net::Ipv4Addr::new(a, b, c, d)
            };
            // Mapped, compatible, and translated (NAT64) forms.
            let embeds = (s[..5] == [0; 5] && (s[5] == 0xffff || (s[5] == 0 && s[6] != 0)))
                || s[..6] == [0x64, 0xff9b, 0, 0, 0, 0];
            embeds.then(last)
        }
    };
    if let Some(v4) = inner {
        return v4.is_link_local()
            || v4.is_unspecified()
            || v4.is_multicast()
            || v4.is_broadcast()
            // Metadata services outside the link-local range.
            || [[100, 100, 100, 200], [192, 0, 0, 192]].contains(&v4.octets());
    }
    match ip {
        IpAddr::V4(_) => false,
        IpAddr::V6(v6) => {
            v6.is_unspecified()
                || v6.is_multicast()
                || (v6.segments()[0] & 0xffc0) == 0xfe80
                || v6.segments() == [0xfd00, 0xec2, 0, 0, 0, 0, 0, 0x254]
        }
    }
}

fn classify_connect(e: &std::io::Error) -> &'static str {
    use std::io::ErrorKind as K;
    match e.kind() {
        K::ConnectionRefused => "refused",
        K::ConnectionReset | K::ConnectionAborted => "reset",
        K::TimedOut => "timeout",
        K::NetworkUnreachable => "network_unreachable",
        K::HostUnreachable => "host_unreachable",
        K::AddrNotAvailable => "family_unavailable",
        K::PermissionDenied => "blocked_locally",
        _ => match e.raw_os_error() {
            Some(101) => "network_unreachable",
            Some(113) => "host_unreachable",
            Some(97) | Some(99) => "family_unavailable",
            _ => "connect_error",
        },
    }
}

/// Run one check for one family.
pub async fn check(spec: &TargetSpec, family: Family) -> CheckResult {
    check_with_roots(spec, family, None).await
}

/// As [`check`], with an explicit TLS trust store (tests, owner-approved
/// private CAs). `None` uses the operating system's trust store.
pub async fn check_with_roots(
    spec: &TargetSpec,
    family: Family,
    roots: Option<rustls::RootCertStore>,
) -> CheckResult {
    let start = Instant::now();
    let mut cx = Ctx {
        family,
        start,
        deadline: start + spec.timeout,
        facts: Vec::new(),
        samples: None,
        roots: roots.map(std::sync::Arc::new),
    };
    // Every probe keeps its own deadline; this only guards against a stage
    // that does not (a blocked resolver thread, a stuck driver).
    let hard = spec.timeout + Duration::from_secs(1);
    let out = tokio::time::timeout(hard, run(spec, &mut cx))
        .await
        .unwrap_or_else(|_| Err(Fail::new("check", "timeout")));
    let mut r = match out {
        Ok(d) => {
            let mut r = CheckResult::new(family, CheckOutcome::Ok, d.stage, None);
            r.latency_ms = d.latency_ms;
            r.detail = d.detail;
            r
        }
        Err(f) => {
            let outcome = if f.unknown {
                CheckOutcome::Unknown
            } else {
                CheckOutcome::Failed
            };
            let mut r = CheckResult::new(family, outcome, f.stage, Some(f.reason));
            r.latency_ms = f.latency_ms;
            r.detail = f.detail;
            r
        }
    };
    if let Some(s) = cx.samples.take() {
        s.describe(&mut r, &mut cx);
    }
    r.facts = cx.facts;
    r.detail = r.detail.map(|d| {
        let d = crate::redact::redact(&d).into_owned();
        d.chars().filter(|c| !c.is_control()).take(300).collect()
    });
    r
}

async fn run(spec: &TargetSpec, cx: &mut Ctx) -> Result<Done, Fail> {
    match spec.protocol {
        Protocol::Icmp => icmp::check(spec, cx).await,
        Protocol::Tcp => text::tcp(spec, cx).await,
        Protocol::Ssh => text::ssh(spec, cx).await,
        Protocol::Udp => udp::check(spec, cx).await,
        Protocol::Ntp => udp::ntp(spec, cx).await,
        Protocol::Stun => udp::stun(spec, cx).await,
        Protocol::Dns => dnsq::plain(spec, cx).await,
        Protocol::Dot => dnsq::dot(spec, cx).await,
        Protocol::Doh => dnsq::doh(spec, cx).await,
        Protocol::Doq => dnsq::doq(spec, cx).await,
        Protocol::Http | Protocol::Https | Protocol::Http2 => http::check(spec, cx).await,
        Protocol::Http3 => http::http3(spec, cx).await,
        Protocol::Websocket => http::websocket(spec, cx).await,
        Protocol::Tls => secure::tls(spec, cx).await,
        Protocol::Quic => secure::quic(spec, cx).await,
    }
}

/// Requests per check and their spacing, where the protocol repeats.
pub const SAMPLES: u8 = 10;
const SPACING: Duration = Duration::from_millis(200);
/// A reply later than this is lost, even with a longer timeout.
const LATE: Duration = Duration::from_secs(2);

/// Loss in percent; `None` when nothing was sent (M02).
pub fn loss_pct(sent: u32, received: u32) -> Option<f64> {
    (sent > 0).then(|| 100.0 * f64::from(sent - received.min(sent)) / f64::from(sent))
}

/// Jitter: mean absolute difference between consecutive valid RTTs within
/// one batch. `None` with fewer than two replies.
pub fn jitter(rtts: &[f64]) -> Option<f64> {
    (rtts.len() >= 2).then(|| {
        rtts.windows(2).map(|w| (w[1] - w[0]).abs()).sum::<f64>() / (rtts.len() - 1) as f64
    })
}

/// Nearest-rank percentile of unsorted values.
pub fn percentile(values: &[f64], p: f64) -> Option<f64> {
    let mut v: Vec<f64> = values.iter().copied().filter(|x| x.is_finite()).collect();
    v.sort_by(f64::total_cmp);
    let rank = (p / 100.0 * v.len() as f64).ceil() as usize;
    v.get(rank.clamp(1, v.len().max(1)) - 1).copied()
}

impl Samples {
    fn rtts(&self) -> Vec<f64> {
        self.0.iter().flatten().copied().collect()
    }
    fn describe(&self, r: &mut CheckResult, cx: &mut Ctx) {
        let rtts = self.rtts();
        r.sent = Some(self.0.len() as u32);
        r.received = Some(rtts.len() as u32);
        r.jitter_ms = jitter(&rtts);
        let lost_run = self
            .0
            .split(Option::is_some)
            .map(<[Option<f64>]>::len)
            .max()
            .unwrap_or(0);
        if lost_run > 0 {
            cx.fact("lost_in_a_row", lost_run as f64);
        }
        if rtts.is_empty() {
            return;
        }
        r.rtt_min_ms = rtts.iter().copied().reduce(f64::min);
        r.rtt_max_ms = rtts.iter().copied().reduce(f64::max);
        r.rtt_avg_ms = Some(rtts.iter().sum::<f64>() / rtts.len() as f64);
        // Percentiles of a handful of packets would only repeat the maximum.
        if rtts.len() >= 5 {
            for (n, p) in [("p50", 50.0), ("p95", 95.0)] {
                if let Some(v) = percentile(&rtts, p) {
                    cx.fact(n, v);
                }
            }
        }
    }
}

/// First `nameserver` in resolv.conf (the resolver identity we report).
pub fn system_resolver(resolv_conf: &str) -> Option<IpAddr> {
    resolv_conf
        .lines()
        .filter_map(|l| l.trim().strip_prefix("nameserver"))
        .filter_map(|r| r.trim().split('%').next()?.parse().ok())
        .next()
}

#[cfg(test)]
mod protocol_tests;
#[cfg(test)]
mod tests;
