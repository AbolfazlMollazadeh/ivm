//! Authorized target checks (M02): ICMP, TCP, DNS, HTTP and HTTPS.
//!
//! Every check returns one final outcome per address family: `ok`, `failed`
//! (the target was measured and did not meet expectations) or `unknown`
//! (IVM could not produce a target result, e.g. missing permission or no
//! address of that family). Outcomes keep their failing stage and reason so
//! DNS failure, refusal, timeout, routing error, TLS failure and HTTP status
//! stay distinct.

pub mod dns;

use serde::{Deserialize, Serialize};
use std::net::{IpAddr, SocketAddr};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Protocol {
    Icmp,
    Tcp,
    Udp,
    Dns,
    Http,
    Https,
}

impl Protocol {
    pub fn as_str(self) -> &'static str {
        match self {
            Protocol::Icmp => "icmp",
            Protocol::Tcp => "tcp",
            Protocol::Udp => "udp",
            Protocol::Dns => "dns",
            Protocol::Http => "http",
            Protocol::Https => "https",
        }
    }
    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "icmp" => Protocol::Icmp,
            "tcp" => Protocol::Tcp,
            "udp" => Protocol::Udp,
            "dns" => Protocol::Dns,
            "http" => Protocol::Http,
            "https" => Protocol::Https,
            _ => return None,
        })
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
        }
    }
    pub(crate) fn ok(family: Family, stage: &'static str, ms: f64) -> Self {
        let mut r = Self::new(family, CheckOutcome::Ok, stage, None);
        r.latency_ms = Some(ms);
        r
    }
    pub(crate) fn fail(family: Family, stage: &'static str, reason: &'static str) -> Self {
        Self::new(family, CheckOutcome::Failed, stage, Some(reason))
    }
    fn unknown(family: Family, stage: &'static str, reason: &'static str) -> Self {
        Self::new(family, CheckOutcome::Unknown, stage, Some(reason))
    }
    fn with_detail(mut self, d: impl Into<String>) -> Self {
        self.detail = Some(crate::redact::redact(&d.into()).into_owned());
        self
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TargetSpec {
    pub protocol: Protocol,
    pub host: String,
    pub port: Option<u16>,
    /// HTTP(S) path, default "/".
    pub path: Option<String>,
    /// HTTP: expected status ("200", "2xx"); DNS: expected address;
    /// optional HTTP body marker after "|".
    pub expect: Option<String>,
    pub timeout: Duration,
}

fn ms(d: Duration) -> f64 {
    d.as_secs_f64() * 1000.0
}

/// Addresses that are never checked, even if an operator enters them:
/// cloud metadata endpoints and unspecified/multicast addresses.
pub fn forbidden(ip: &IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            v4.octets()[..2] == [169, 254]
                || v4.is_unspecified()
                || v4.is_multicast()
                || v4.is_broadcast()
        }
        IpAddr::V6(v6) => {
            v6.is_unspecified()
                || v6.is_multicast()
                || (v6.segments()[0] & 0xffc0) == 0xfe80
                || *v6 == "fd00:ec2::254".parse::<std::net::Ipv6Addr>().unwrap_or(*v6)
        }
    }
}

/// Resolve `host` for one family with the system resolver.
// The error value is the check's final result (returned once per check,
// not on a hot path), so boxing it would add an allocation for nothing.
#[allow(clippy::result_large_err)]
async fn resolve(
    host: &str,
    port: u16,
    family: Family,
    timeout: Duration,
) -> Result<(Vec<SocketAddr>, Duration), CheckResult> {
    let t0 = Instant::now();
    if let Ok(ip) = host.parse::<IpAddr>() {
        if !family.matches(&ip) {
            return Err(CheckResult::unknown(
                family,
                "resolve",
                "family_unavailable",
            ));
        }
        if forbidden(&ip) {
            return Err(CheckResult::unknown(
                family,
                "resolve",
                "forbidden_destination",
            ));
        }
        return Ok((vec![SocketAddr::new(ip, port)], Duration::ZERO));
    }
    let lookup = tokio::time::timeout(timeout, tokio::net::lookup_host((host, port))).await;
    let addrs: Vec<SocketAddr> = match lookup {
        Err(_) => return Err(CheckResult::fail(family, "resolve", "dns_timeout")),
        Ok(Err(_)) => return Err(CheckResult::fail(family, "resolve", "dns_failure")),
        Ok(Ok(it)) => it.filter(|a| family.matches(&a.ip())).collect(),
    };
    if addrs.is_empty() {
        return Err(CheckResult::unknown(
            family,
            "resolve",
            "family_unavailable",
        ));
    }
    if addrs.iter().all(|a| forbidden(&a.ip())) {
        return Err(CheckResult::unknown(
            family,
            "resolve",
            "forbidden_destination",
        ));
    }
    Ok((
        addrs.into_iter().filter(|a| !forbidden(&a.ip())).collect(),
        t0.elapsed(),
    ))
}

fn classify_connect(e: &std::io::Error) -> &'static str {
    use std::io::ErrorKind as K;
    match e.kind() {
        K::ConnectionRefused => "refused",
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

// Same reason as `resolve`: the error is the check's final result.
#[allow(clippy::result_large_err)]
async fn connect(
    addr: SocketAddr,
    family: Family,
    deadline: Instant,
) -> Result<(tokio::net::TcpStream, Duration), CheckResult> {
    let t0 = Instant::now();
    let left = deadline.saturating_duration_since(t0);
    match tokio::time::timeout(left, tokio::net::TcpStream::connect(addr)).await {
        Err(_) => Err(CheckResult::fail(family, "connect", "timeout")),
        Ok(Err(e)) => {
            let reason = classify_connect(&e);
            if reason == "family_unavailable" {
                Err(CheckResult::unknown(family, "connect", reason))
            } else {
                Err(CheckResult::fail(family, "connect", reason))
            }
        }
        Ok(Ok(s)) => Ok((s, t0.elapsed())),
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
    match spec.protocol {
        Protocol::Tcp => tcp(spec, family).await,
        Protocol::Udp => udp(spec, family).await,
        Protocol::Http | Protocol::Https => http(spec, family, roots).await,
        Protocol::Dns => dns(spec, family).await,
        Protocol::Icmp => icmp(spec, family).await,
    }
}

async fn tcp(spec: &TargetSpec, family: Family) -> CheckResult {
    let deadline = Instant::now() + spec.timeout;
    let Some(port) = spec.port else {
        return CheckResult::unknown(family, "resolve", "port_missing");
    };
    let (addrs, _) = match resolve(&spec.host, port, family, spec.timeout).await {
        Ok(a) => a,
        Err(r) => return r,
    };
    match connect(addrs[0], family, deadline).await {
        Ok((_, d)) => CheckResult::ok(family, "connect", ms(d)).with_detail(addrs[0].to_string()),
        Err(r) => r,
    }
}

/// UDP has no handshake, so a "reachable" result needs a validated reply:
/// one small datagram carrying a random nonce goes out, and only a reply
/// that echoes the nonce counts (an echo or reply service must be running).
/// Silence is a failure with reason `no_reply`; it never counts as up.
/// `expect` value of a UDP monitor whose destination is a DNS server.
pub const UDP_DNS: &str = "dns";
/// The reserved example name asked in DNS-over-UDP mode (RFC 2606).
const UDP_DNS_NAME: &str = "example.com";

async fn udp(spec: &TargetSpec, family: Family) -> CheckResult {
    let deadline = Instant::now() + spec.timeout;
    let Some(port) = spec.port else {
        return CheckResult::unknown(family, "resolve", "port_missing");
    };
    let (addrs, _) = match resolve(&spec.host, port, family, spec.timeout).await {
        Ok(a) => a,
        Err(r) => return r,
    };
    let addr = addrs[0];
    let bind: SocketAddr = if addr.is_ipv4() {
        "0.0.0.0:0".parse().unwrap_or(addr)
    } else {
        "[::]:0".parse().unwrap_or(addr)
    };
    let sock = match tokio::net::UdpSocket::bind(bind).await {
        Ok(s) => s,
        Err(_) => return CheckResult::unknown(family, "connect", "family_unavailable"),
    };
    if sock.connect(addr).await.is_err() {
        return CheckResult::fail(family, "connect", "unreachable");
    }
    let Ok(n) = crate::secrets::random_bytes::<8>() else {
        return CheckResult::unknown(family, "request", "rng");
    };
    let nonce: String = n.iter().map(|b| format!("{b:02x}")).collect();
    // Two reply contracts: a DNS server (a real DNS answer carrying our
    // random query id) or an echo service (the reply contains our nonce).
    // Either way an unrelated packet is never counted as success.
    let dns_mode = spec.expect.as_deref() == Some(UDP_DNS);
    let qid = u16::from_be_bytes([n[0], n[1]]);
    let msg = if dns_mode {
        match dns::encode_query(qid, UDP_DNS_NAME, dns::TYPE_A) {
            Ok(q) => q,
            Err(_) => return CheckResult::unknown(family, "request", "encode"),
        }
    } else {
        format!("IVM-PROBE {nonce}\n").into_bytes()
    };
    let t0 = Instant::now();
    if sock.send(&msg).await.is_err() {
        return CheckResult::fail(family, "request", "send_failed");
    }
    let mut buf = [0u8; 512];
    let mut wrong = false;
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        match tokio::time::timeout(left, sock.recv(&mut buf)).await {
            Err(_) => {
                return CheckResult::fail(
                    family,
                    "response",
                    if wrong {
                        "unexpected_reply"
                    } else {
                        "no_reply"
                    },
                );
            }
            Ok(Err(e)) if e.kind() == std::io::ErrorKind::ConnectionRefused => {
                return CheckResult::fail(family, "response", "refused");
            }
            Ok(Err(_)) => return CheckResult::fail(family, "response", "unreachable"),
            Ok(Ok(len)) => {
                let valid = if dns_mode {
                    dns::parse_response(&buf[..len]).is_ok_and(|r| r.id == qid)
                } else {
                    String::from_utf8_lossy(&buf[..len]).contains(&nonce)
                };
                if valid {
                    return CheckResult::ok(family, "response", ms(t0.elapsed()))
                        .with_detail(addr.to_string());
                }
                // A reply without the nonce is not proof; keep waiting until
                // the deadline, then report it.
                wrong = true;
            }
        }
    }
}

// --------------------------------------------------------------- HTTP(S)

fn expected_status(expect: Option<&str>, status: u16) -> bool {
    let want = expect
        .and_then(|e| e.split('|').next())
        .map(str::trim)
        .filter(|s| !s.is_empty());
    match want {
        None => (200..400).contains(&status),
        Some(w) if w.len() == 3 && w.ends_with("xx") => {
            w.as_bytes()[0] == b'0' + (status / 100) as u8
        }
        Some(w) => w
            .split(',')
            .any(|c| c.trim().parse::<u16>().ok() == Some(status)),
    }
}

pub(crate) fn tls_roots() -> rustls::RootCertStore {
    let mut roots = rustls::RootCertStore::empty();
    let loaded = rustls_native_certs::load_native_certs();
    for c in loaded.certs {
        let _ = roots.add(c);
    }
    roots
}

/// Maximum response bytes read for a marker check.
pub const HTTP_BODY_LIMIT: usize = 64 * 1024;

async fn http(
    spec: &TargetSpec,
    family: Family,
    roots: Option<rustls::RootCertStore>,
) -> CheckResult {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let t_start = Instant::now();
    let deadline = t_start + spec.timeout;
    let https = spec.protocol == Protocol::Https;
    let port = spec.port.unwrap_or(if https { 443 } else { 80 });
    let (addrs, _) = match resolve(&spec.host, port, family, spec.timeout).await {
        Ok(a) => a,
        Err(r) => return r,
    };
    let (tcp, _) = match connect(addrs[0], family, deadline).await {
        Ok(x) => x,
        Err(r) => return r,
    };
    let path = spec
        .path
        .clone()
        .filter(|p| p.starts_with('/'))
        .unwrap_or_else(|| "/".into());
    let host_header = match spec.host.parse::<IpAddr>() {
        Ok(IpAddr::V6(v6)) => format!("[{v6}]"),
        _ => spec.host.clone(),
    };
    let host_header = if (https && port != 443) || (!https && port != 80) {
        format!("{host_header}:{port}")
    } else {
        host_header
    };
    let req = format!(
        "GET {path} HTTP/1.1\r\nHost: {host_header}\r\nUser-Agent: IVM/{}\r\nAccept: */*\r\nConnection: close\r\n\r\n",
        env!("CARGO_PKG_VERSION")
    );
    let left = || deadline.saturating_duration_since(Instant::now());

    let mut tls_detail = None;
    let mut buf = Vec::with_capacity(4096);
    let read_result: Result<(), CheckResult> = if https {
        let cfg = match rustls::ClientConfig::builder_with_provider(crate::tls::provider())
            .with_safe_default_protocol_versions()
        {
            Ok(b) => b
                .with_root_certificates(roots.unwrap_or_else(tls_roots))
                .with_no_client_auth(),
            Err(_) => return CheckResult::unknown(family, "tls", "tls_config"),
        };
        let name = match rustls::pki_types::ServerName::try_from(spec.host.clone()) {
            Ok(n) => n,
            Err(_) => return CheckResult::unknown(family, "tls", "invalid_name"),
        };
        let connector = tokio_rustls::TlsConnector::from(std::sync::Arc::new(cfg));
        let mut s = match tokio::time::timeout(left(), connector.connect(name, tcp)).await {
            Err(_) => return CheckResult::fail(family, "tls", "tls_timeout"),
            Ok(Err(e)) => {
                return CheckResult::fail(family, "tls", classify_tls(&e))
                    .with_detail(e.to_string());
            }
            Ok(Ok(s)) => s,
        };
        if let Some(cert) = s.get_ref().1.peer_certificates().and_then(|c| c.first()) {
            use x509_parser::prelude::*;
            if let Ok((_, x)) = X509Certificate::from_der(cert.as_ref()) {
                tls_detail = Some(format!(
                    "cert expires {}",
                    crate::domain::UnixMillis(x.validity().not_after.timestamp() * 1000)
                        .to_rfc3339()
                ));
            }
        }
        async {
            s.write_all(req.as_bytes())
                .await
                .map_err(|_| CheckResult::fail(family, "request", "write_failed"))?;
            let mut chunk = [0u8; 8192];
            while buf.len() < HTTP_BODY_LIMIT {
                match s.read(&mut chunk).await {
                    Ok(0) => break,
                    Ok(n) => buf.extend_from_slice(&chunk[..n]),
                    Err(_) if !buf.is_empty() => break,
                    Err(_) => return Err(CheckResult::fail(family, "response", "read_failed")),
                }
            }
            Ok(())
        }
        .await
    } else {
        let mut s = tcp;
        async {
            s.write_all(req.as_bytes())
                .await
                .map_err(|_| CheckResult::fail(family, "request", "write_failed"))?;
            let mut chunk = [0u8; 8192];
            while buf.len() < HTTP_BODY_LIMIT {
                match s.read(&mut chunk).await {
                    Ok(0) => break,
                    Ok(n) => buf.extend_from_slice(&chunk[..n]),
                    Err(_) if !buf.is_empty() => break,
                    Err(_) => return Err(CheckResult::fail(family, "response", "read_failed")),
                }
            }
            Ok(())
        }
        .await
    };
    if Instant::now() >= deadline && buf.is_empty() {
        return CheckResult::fail(family, "response", "timeout");
    }
    if let Err(r) = read_result {
        return r;
    }
    let text = String::from_utf8_lossy(&buf);
    let status: Option<u16> = text
        .lines()
        .next()
        .and_then(|l| l.split_whitespace().nth(1))
        .and_then(|s| s.parse().ok());
    let Some(status) = status else {
        return CheckResult::fail(family, "response", "malformed_response");
    };
    let total = ms(t_start.elapsed());
    let mut detail = format!("HTTP {status}");
    if let Some(t) = tls_detail {
        detail.push_str(&format!(", {t}"));
    }
    if !expected_status(spec.expect.as_deref(), status) {
        let mut r = CheckResult::fail(family, "response", "unexpected_status").with_detail(detail);
        r.latency_ms = Some(total);
        return r;
    }
    if let Some(marker) = spec
        .expect
        .as_deref()
        .and_then(|e| e.split_once('|'))
        .map(|(_, m)| m)
    {
        let body = text.split_once("\r\n\r\n").map(|x| x.1).unwrap_or("");
        if !marker.is_empty() && !body.contains(marker) {
            let mut r = CheckResult::fail(family, "response", "marker_missing").with_detail(detail);
            r.latency_ms = Some(total);
            return r;
        }
    }
    CheckResult::ok(family, "response", total).with_detail(detail)
}

pub(crate) fn classify_tls(e: &std::io::Error) -> &'static str {
    let s = e.to_string().to_ascii_lowercase();
    if s.contains("expired") {
        "cert_expired"
    } else if s.contains("notvalidforname") || s.contains("not valid for name") {
        "cert_name_mismatch"
    } else if s.contains("notvalidyet") || s.contains("not valid yet") {
        // Before the catch-all below: usually a wrong clock, not a wrong CA.
        "cert_not_yet_valid"
    } else if s.contains("unknownissuer")
        || s.contains("unknown issuer")
        || s.contains("invalid peer certificate")
    {
        "cert_untrusted"
    } else {
        "tls_handshake_failed"
    }
}

// -------------------------------------------------------------------- DNS

/// First `nameserver` in resolv.conf (the resolver identity we report).
pub fn system_resolver(resolv_conf: &str) -> Option<IpAddr> {
    resolv_conf
        .lines()
        .filter_map(|l| l.trim().strip_prefix("nameserver"))
        .filter_map(|r| r.trim().split('%').next()?.parse().ok())
        .next()
}

async fn dns(spec: &TargetSpec, family: Family) -> CheckResult {
    // Resolver: explicit IP in `port`-less host form "name@resolver" or the
    // system resolver from /etc/resolv.conf.
    let (qname, resolver) = match spec.host.split_once('@') {
        Some((n, r)) => (n.to_string(), r.parse::<IpAddr>().ok()),
        None => (
            spec.host.clone(),
            std::fs::read_to_string("/etc/resolv.conf")
                .ok()
                .as_deref()
                .and_then(system_resolver),
        ),
    };
    let Some(resolver) = resolver else {
        return CheckResult::unknown(family, "query", "no_resolver");
    };
    let qtype = if family == Family::V4 {
        dns::TYPE_A
    } else {
        dns::TYPE_AAAA
    };
    let id = u16::from_le_bytes(crate::secrets::random_bytes::<2>().unwrap_or([7, 7]));
    let bytes = match dns::encode_query(id, &qname, qtype) {
        Ok(b) => b,
        Err(why) => return CheckResult::unknown(family, "query", why),
    };
    let bind: SocketAddr = if resolver.is_ipv4() {
        SocketAddr::new(IpAddr::V4(std::net::Ipv4Addr::UNSPECIFIED), 0)
    } else {
        SocketAddr::new(IpAddr::V6(std::net::Ipv6Addr::UNSPECIFIED), 0)
    };
    let Ok(sock) = tokio::net::UdpSocket::bind(bind).await else {
        return CheckResult::unknown(family, "query", "socket_failed");
    };
    let server = SocketAddr::new(resolver, spec.port.unwrap_or(53));
    let t0 = Instant::now();
    if sock.send_to(&bytes, server).await.is_err() {
        return CheckResult::fail(family, "query", "send_failed")
            .with_detail(format!("resolver {resolver}"));
    }
    let mut buf = [0u8; 4096];
    let deadline = t0 + spec.timeout;
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        let n = match tokio::time::timeout(left, sock.recv_from(&mut buf)).await {
            Err(_) => {
                return CheckResult::fail(family, "query", "no_response")
                    .with_detail(format!("resolver {resolver}"));
            }
            Ok(Err(_)) => return CheckResult::fail(family, "query", "receive_failed"),
            Ok(Ok((n, from))) if from == server => n,
            Ok(Ok(_)) => continue, // ignore datagrams from elsewhere
        };
        let Ok(resp) = dns::parse_response(&buf[..n]) else {
            return CheckResult::fail(family, "query", "malformed_response");
        };
        if resp.id != id {
            continue;
        }
        let elapsed = ms(t0.elapsed());
        let detail = format!(
            "resolver {resolver}, rcode {}, {} answers",
            dns::rcode_name(resp.rcode),
            resp.answer_count
        );
        if resp.rcode != 0 {
            let mut r = CheckResult::fail(
                family,
                "query",
                if resp.rcode == 3 {
                    "nxdomain"
                } else {
                    "rcode_error"
                },
            )
            .with_detail(detail);
            r.latency_ms = Some(elapsed);
            return r;
        }
        let ips = resp.addresses;
        if ips.is_empty() {
            let mut r = CheckResult::fail(family, "query", "no_answer").with_detail(detail);
            r.latency_ms = Some(elapsed);
            return r;
        }
        if let Some(want) = spec
            .expect
            .as_deref()
            .and_then(|e| e.parse::<IpAddr>().ok())
            && !ips.contains(&want)
        {
            let mut r = CheckResult::fail(family, "query", "unexpected_answer").with_detail(detail);
            r.latency_ms = Some(elapsed);
            return r;
        }
        return CheckResult::ok(family, "query", elapsed).with_detail(detail);
    }
}

// ------------------------------------------------------------------- ICMP

/// Packets per ICMP batch and spacing.
pub const ICMP_COUNT: u32 = 5;
pub const ICMP_SPACING: Duration = Duration::from_millis(200);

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

async fn icmp(spec: &TargetSpec, family: Family) -> CheckResult {
    use surge_ping::{Client, Config, ICMP, PingIdentifier, PingSequence};
    let (addrs, _) = match resolve(&spec.host, 0, family, spec.timeout).await {
        Ok(a) => a,
        Err(r) => return r,
    };
    let ip = addrs[0].ip();
    let cfg = Config::builder()
        .kind(if family == Family::V4 {
            ICMP::V4
        } else {
            ICMP::V6
        })
        .sock_type_hint(socket2::Type::DGRAM)
        .build();
    let client = match Client::new(&cfg) {
        Ok(c) => c,
        Err(e) => {
            let reason = if e.kind() == std::io::ErrorKind::PermissionDenied {
                "icmp_not_permitted"
            } else {
                "icmp_socket_unavailable"
            };
            return CheckResult::unknown(family, "icmp", reason)
                .with_detail("unprivileged ICMP sockets are disabled (net.ipv4.ping_group_range); TCP, DNS and HTTP checks continue");
        }
    };
    let ident = PingIdentifier(u16::from_le_bytes(
        crate::secrets::random_bytes::<2>().unwrap_or([1, 2]),
    ));
    let mut pinger = client.pinger(ip, ident).await;
    let per = spec.timeout.min(Duration::from_secs(2));
    pinger.timeout(per);
    let payload = [0u8; 32];
    let mut rtts = Vec::new();
    let mut sent = 0;
    for seq in 0..ICMP_COUNT {
        if seq > 0 {
            tokio::time::sleep(ICMP_SPACING).await;
        }
        match pinger.ping(PingSequence(seq as u16), &payload).await {
            Ok((_, rtt)) => {
                sent += 1;
                rtts.push(ms(rtt));
            }
            Err(surge_ping::SurgeError::Timeout { .. }) => sent += 1,
            Err(_) if sent == 0 => return CheckResult::unknown(family, "icmp", "icmp_send_failed"),
            Err(_) => sent += 1,
        }
    }
    let received = rtts.len() as u32;
    let mut r = if received > 0 {
        CheckResult::ok(family, "icmp", 0.0)
    } else {
        CheckResult::fail(family, "icmp", "no_replies")
    };
    r.latency_ms = None;
    r.sent = Some(sent);
    r.received = Some(received);
    if !rtts.is_empty() {
        r.rtt_min_ms = rtts.iter().copied().reduce(f64::min);
        r.rtt_max_ms = rtts.iter().copied().reduce(f64::max);
        r.rtt_avg_ms = Some(rtts.iter().sum::<f64>() / rtts.len() as f64);
    }
    r.jitter_ms = jitter(&rtts);
    r
}

#[cfg(test)]
mod tests;
