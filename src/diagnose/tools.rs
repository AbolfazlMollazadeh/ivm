//! Single network tools: one measurement each, run on request.
//!
//! A tool measures from this server or from a node. Whoever measures checks
//! the request again and resolves the name itself, once: every packet of the
//! run goes to that one address, so a name cannot point somewhere else in the
//! middle of it. Private addresses are measured only when a monitor of the
//! same source already uses them, because that is how an operator approves
//! them. Everything is bounded: packets, sizes, hops, time and runs a minute.

use super::run::{row, s};
use super::{Report, Step, Verdict, run};
use crate::probes::{
    CheckOutcome, CheckResult, Family, Options, Protocol, TargetSpec, check, jitter, loss_pct,
    percentile, trace,
};
use serde::{Deserialize, Serialize};
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::Mutex;
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Name {
    Mtu,
    Dns,
    Route,
    Ping,
    Tcp,
    Tls,
    Quic,
    Compare,
}

impl Name {
    pub fn as_str(self) -> &'static str {
        match self {
            Name::Mtu => "mtu",
            Name::Dns => "dns",
            Name::Route => "route",
            Name::Ping => "ping",
            Name::Tcp => "tcp",
            Name::Tls => "tls",
            Name::Quic => "quic",
            Name::Compare => "compare",
        }
    }
}

/// One request, as the dashboard and a node receive it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Tool {
    pub tool: Name,
    pub target: String,
    /// `None`: IPv4 if the destination has it, else IPv6.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub family: Option<Family>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub port: Option<u16>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sni: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub alpn: Option<String>,
    /// DNS: the server to ask; `None`: the one this source uses itself.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resolver: Option<IpAddr>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub record: Option<String>,
    /// Ping: packets; route: rounds; TCP, TLS and QUIC: attempts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub count: Option<u8>,
    /// MTU: smallest and largest packet to try.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min: Option<u16>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max: Option<u16>,
}

/// Public resolvers anyone may ask.
pub const RESOLVERS: [(&str, &str); 6] = [
    ("Cloudflare", "1.1.1.1"),
    ("Google", "8.8.8.8"),
    ("Quad9", "9.9.9.9"),
    ("Cloudflare, IPv6", "2606:4700:4700::1111"),
    ("Google, IPv6", "2001:4860:4860::8888"),
    ("Quad9, IPv6", "2620:fe::fe"),
];

/// Longest run, including a wait for the run before it.
pub const LIMIT: Duration = Duration::from_secs(75);

impl Tool {
    /// Rounds, packets or attempts of this run.
    fn count(&self) -> u8 {
        let (usual, max) = match self.tool {
            Name::Ping => (10, 50),
            Name::Route => (3, 20),
            _ => (3, 10),
        };
        self.count.unwrap_or(usual).clamp(1, max)
    }

    pub fn port(&self) -> u16 {
        self.port.unwrap_or(443)
    }

    /// Short text for lists: the tool and its destination.
    pub fn subject(&self) -> String {
        let at = match self.tool {
            Name::Tcp | Name::Tls | Name::Quic | Name::Compare => {
                SocketAddrText(&self.target, self.port()).to_string()
            }
            _ => self.target.clone(),
        };
        format!("{} {at}", self.tool.as_str())
    }

    pub fn validate(&self) -> Result<(), &'static str> {
        let t = &self.target;
        if !t.is_ascii() {
            return Err(
                "enter an international name in its technical form, which starts with xn--",
            );
        }
        let ip = t.parse::<IpAddr>().is_ok();
        let number = |l: &str| l.starts_with("0x") || l.bytes().all(|b| b.is_ascii_digit());
        if t.contains('@')
            || !crate::targets::host_ok(t)
            // "127.1" or "0x7f000001" would be read as an address.
            || (!ip && t.trim_end_matches('.').rsplit('.').next().is_none_or(number))
        {
            return Err("enter only an IP address or a name, without a scheme, path or port");
        }
        if self.tool == Name::Dns && ip {
            return Err("enter a name, not an IP address");
        }
        if self.port == Some(0) {
            return Err("ports range from 1 to 65535");
        }
        let sizes = self.min.unwrap_or(576)..=self.max.unwrap_or(1500);
        if self.min.is_some_and(|m| !(576..=9000).contains(&m))
            || self.max.is_some_and(|m| !(576..=9000).contains(&m))
            || sizes.is_empty()
        {
            return Err("packet sizes range from 576 to 9000 bytes, smallest first");
        }
        Options {
            sni: self.sni.clone(),
            alpn: self.alpn.clone(),
            record: self.record.clone(),
        }
        .validate()
    }
}

struct SocketAddrText<'a>(&'a str, u16);
impl std::fmt::Display for SocketAddrText<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.0.contains(':') {
            write!(f, "[{}]:{}", self.0, self.1)
        } else {
            write!(f, "{}:{}", self.0, self.1)
        }
    }
}

/// Addresses inside someone's own network.
pub fn internal(ip: &IpAddr) -> bool {
    let v4 = |a: Ipv4Addr| {
        let o = a.octets();
        a.is_private()
            || a.is_loopback()
            || a.is_link_local()
            || o[0] == 0
            || o[0] == 100 && o[1] & 0xc0 == 64
            || o[0] == 198 && o[1] & 0xfe == 18
    };
    match ip {
        IpAddr::V4(a) => v4(*a),
        IpAddr::V6(a) => {
            let s = a.segments();
            let inside = |i: usize| {
                let [w, x] = s[i].to_be_bytes();
                let [y, z] = s[i + 1].to_be_bytes();
                v4(Ipv4Addr::new(w, x, y, z))
            };
            a.is_loopback()
                || a.is_unspecified()
                || s[0] & 0xfe00 == 0xfc00
                // IPv4 inside IPv6: mapped, compatible, NAT64 and 6to4.
                || (s[..5] == [0; 5] && matches!(s[5], 0 | 0xffff) && inside(6))
                || (s[..6] == [0x64, 0xff9b, 0, 0, 0, 0] && inside(6))
                || (s[0] == 0x64 && s[1] == 0xff9b && s[2] == 1)
                || (s[0] == 0x2002 && inside(1))
        }
    }
}

/// Whether a source may ask this resolver. `known`: hosts of its monitors.
pub fn resolver_ok(ip: IpAddr, known: &[String]) -> bool {
    !crate::probes::forbidden(&ip)
        && (RESOLVERS.iter().any(|r| r.1.parse() == Ok(ip))
            || known.iter().any(|k| {
                let (host, via) = k
                    .split_once('@')
                    .map_or((k.as_str(), None), |(n, r)| (n, Some(r)));
                [Some(host), via]
                    .into_iter()
                    .flatten()
                    .any(|h| h.parse() == Ok(ip))
            }))
}

/// The one address of a run.
async fn resolve(t: &Tool, f: Family, known: &[String]) -> Result<IpAddr, String> {
    let ip = trace::address(&t.target, f).await?;
    let host = |k: &String| {
        let k = k.split('@').next().unwrap_or(k);
        k.eq_ignore_ascii_case(&t.target) || k.parse() == Ok(ip)
    };
    if internal(&ip) && !known.iter().any(host) {
        return Err(
            "this address is inside a private network; add it as a monitor of this source first, which approves it"
                .into(),
        );
    }
    Ok(ip)
}

// ------------------------------------------------------------------ limits

/// Starts of the last minute: who asked, when.
static STARTS: Mutex<Vec<(Vec<u8>, Instant)>> = Mutex::new(Vec::new());
const PER_USER: usize = 10;
const PER_SERVER: usize = 20;

/// Count a start; `false` when there were too many in the last minute.
pub fn admit(who: &[u8]) -> bool {
    let mut l = STARTS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let now = Instant::now();
    l.retain(|s| now.duration_since(s.1) < Duration::from_secs(60));
    if l.len() >= PER_SERVER || l.iter().filter(|s| s.0 == who).count() >= PER_USER {
        return false;
    }
    l.push((who.to_vec(), now));
    true
}

// ------------------------------------------------------------------- tools

fn refused(t: &Tool, why: impl Into<String>) -> Report {
    let why = why.into();
    let mut r = Report {
        problem: format!("Nothing was measured: {why}."),
        ..Report::default()
    };
    r.explanation.component = t.target.clone();
    r
}

/// Run one tool here. `known`: hosts of the monitors of this source.
pub async fn run(t: &Tool, known: &[String]) -> Report {
    if let Err(e) = t.validate() {
        return refused(t, e);
    }
    if t.tool == Name::Dns {
        return match t.resolver {
            Some(r) if !resolver_ok(r, known) => {
                refused(t, "this DNS server is not on the list of approved ones")
            }
            _ => finish(t, vec![dns(t).await]),
        };
    }
    if t.tool == Name::Compare {
        return compare(t, known).await;
    }
    let f = t.family;
    let ip = match resolve(t, f.unwrap_or(Family::V4), known).await {
        Err(_) if f.is_none() => match resolve(t, Family::V6, known).await {
            Ok(ip) => Ok(ip),
            // The reason that belongs to the usual family.
            Err(e6) => Err(resolve(t, Family::V4, known).await.err().unwrap_or(e6)),
        },
        r => r,
    };
    let ip = match ip {
        Ok(ip) => ip,
        Err(e) => return refused(t, e),
    };
    let steps = match t.tool {
        Name::Mtu => vec![mtu(t, ip).await],
        Name::Route => vec![route(ip, t.count()).await],
        Name::Ping => vec![ping(t, ip).await],
        Name::Tcp => vec![tcp(t, ip).await],
        Name::Tls | Name::Quic => vec![secure(t, ip).await],
        Name::Dns | Name::Compare => Vec::new(),
    };
    finish(t, steps)
}

fn finish(t: &Tool, steps: Vec<Step>) -> Report {
    let mut r = Report::default();
    r.explanation.component = t.target.clone();
    if let Some(x) = steps.first() {
        r.verdict = x.verdict;
        r.problem = x.summary.clone();
    }
    r.steps = steps;
    r
}

async fn mtu(t: &Tool, ip: IpAddr) -> Step {
    let sizes = (t.min.is_some() || t.max.is_some())
        .then(|| (t.min.map_or(0, u32::from), t.max.map_or(9216, u32::from)));
    run::mtu_within(ip, sizes).await.0
}

async fn route(ip: IpAddr, rounds: u8) -> Step {
    let (mut r, _) = run::route(ip, u32::from(rounds)).await;
    r.measured.push(row("Rounds", rounds.to_string()));
    r
}

/// Replies to `n` echo requests, 200 ms apart, in the order of sending.
async fn echo(ip: IpAddr, n: u8) -> (u32, Vec<f64>) {
    let mut set = tokio::task::JoinSet::new();
    for i in 0..n {
        set.spawn(async move {
            tokio::time::sleep(Duration::from_millis(200) * u32::from(i)).await;
            (
                i,
                trace::one(ip, trace::Kind::Icmp, 0, 84, Duration::from_secs(2)).await,
            )
        });
    }
    let mut all = set.join_all().await;
    all.sort_by_key(|x| x.0);
    let sent = all.iter().filter(|x| x.1 != trace::Reply::NotSent).count();
    let got = all.iter().filter_map(|x| match x.1 {
        trace::Reply::Reached(_, t) => Some(t),
        _ => None,
    });
    (sent as u32, got.collect())
}

/// Times of `n` TCP connections, and why the others failed.
async fn connects(ip: IpAddr, port: u16, n: u8) -> (Vec<f64>, Vec<String>) {
    let (mut ok, mut bad) = (Vec::new(), Vec::new());
    for i in 0..n {
        if i > 0 {
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
        let r = check(
            &spec(Protocol::Tcp, ip, port, 3, Options::default()),
            family(ip),
        )
        .await;
        match r.outcome {
            CheckOutcome::Ok => ok.extend(r.latency_ms),
            _ => bad.push(reason(&r)),
        }
    }
    (ok, bad)
}

fn family(ip: IpAddr) -> Family {
    if ip.is_ipv4() { Family::V4 } else { Family::V6 }
}

fn spec(p: Protocol, ip: IpAddr, port: u16, secs: u64, options: Options) -> TargetSpec {
    TargetSpec {
        protocol: p,
        host: ip.to_string(),
        port: Some(port),
        path: None,
        expect: None,
        timeout: Duration::from_secs(secs),
        options,
    }
}

fn reason(r: &CheckResult) -> String {
    r.reason.unwrap_or("no result").replace('_', " ")
}

fn ms(v: f64) -> String {
    format!("{v:.1} ms")
}

/// Best, average, worst and jitter of round trips.
fn times(v: &[f64]) -> Vec<(String, String)> {
    let mut out = Vec::new();
    if let (Some(a), Some(b)) = (
        v.iter().copied().reduce(f64::min),
        v.iter().copied().reduce(f64::max),
    ) {
        out.push(row("Best", ms(a)));
        out.push(row("Average", ms(v.iter().sum::<f64>() / v.len() as f64)));
        out.push(row("Worst", ms(b)));
        if v.len() >= 5 {
            out.extend(percentile(v, 95.0).map(|p| row("95% faster than", ms(p))));
        }
        out.extend(jitter(v).map(|j| row("Jitter", ms(j))));
    }
    out
}

fn judge_loss(loss: f64) -> Verdict {
    match loss {
        x if x >= 20.0 => Verdict::Bad,
        x if x > 0.0 => Verdict::Warning,
        _ => Verdict::Good,
    }
}

async fn ping(t: &Tool, ip: IpAddr) -> Step {
    let mut r = Step {
        title: s("Ping and loss"),
        measured: vec![row("Destination", ip.to_string())],
        ..Step::default()
    };
    let icmp = trace::kind(ip) == trace::Kind::Icmp;
    let (sent, got) = if icmp {
        echo(ip, t.count()).await
    } else {
        (0, Vec::new())
    };
    if !got.is_empty() {
        let loss = loss_pct(sent, got.len() as u32).unwrap_or(0.0);
        r.measured.push(row("Method", "ICMP echo"));
        r.measured
            .push(row("Answered", format!("{} of {sent} packets", got.len())));
        r.measured.push(row("Packet loss", format!("{loss:.0}%")));
        r.measured.extend(times(&got));
        r.verdict = judge_loss(loss);
        r.summary = format!(
            "{} of {sent} pings answered, {loss:.0}% loss, {} on average.",
            got.len(),
            ms(got.iter().sum::<f64>() / got.len() as f64)
        );
        if loss > 0.0 && sent < 20 {
            r.notes.push(format!(
                "{sent} packets give only a rough loss rate. Send more for a better one."
            ));
        }
        return r;
    }
    if icmp {
        r.measured
            .push(row("ICMP echo", format!("0 of {sent} answered")));
    } else {
        r.missing.push(s(
            "ICMP echo; this server may not send it (net.ipv4.ping_group_range)",
        ));
    }
    // Another way to see whether anyone is there; never called a ping.
    let port = t.port();
    let (ok, bad) = connects(ip, port, t.count().min(10)).await;
    let n = ok.len() + bad.len();
    r.measured.push(row(
        "Method",
        format!("TCP connection to port {port} instead of ICMP"),
    ));
    r.measured
        .push(row("Connected", format!("{} of {n} attempts", ok.len())));
    r.measured.extend(times(&ok));
    if ok.is_empty() {
        r.verdict = Verdict::Unknown;
        r.summary =
            format!("Neither ping nor TCP port {port} was answered, so loss cannot be measured.");
        r.notes.push(s(
            "The destination can be down, or a firewall ignores both. Try a port that is known to be open.",
        ));
    } else {
        r.verdict = if bad.is_empty() {
            Verdict::Good
        } else {
            Verdict::Warning
        };
        r.summary = format!(
            "{} TCP port {port} accepted {} of {n} connections, {} on average.",
            if icmp {
                "Ping is not answered."
            } else {
                "This server may not send pings."
            },
            ok.len(),
            ms(ok.iter().sum::<f64>() / ok.len() as f64)
        );
        r.notes.push(s(
            "Failed connections are not packet loss: TCP repeats lost packets by itself.",
        ));
    }
    r
}

async fn tcp(t: &Tool, ip: IpAddr) -> Step {
    let port = t.port();
    let (ok, bad) = connects(ip, port, t.count()).await;
    let n = ok.len() + bad.len();
    let mut r = Step {
        title: s("TCP connection"),
        measured: vec![
            row("Address", SocketAddr::new(ip, port).to_string()),
            row("Connected", format!("{} of {n} attempts", ok.len())),
        ],
        ..Step::default()
    };
    r.measured.extend(times(&ok));
    if let Some(b) = bad.last() {
        r.measured.push(row("Failure", b.clone()));
    }
    (r.verdict, r.summary) = if bad.is_empty() {
        (Verdict::Good, format!("Port {port} accepts connections."))
    } else if ok.is_empty() {
        (
            Verdict::Bad,
            format!("Port {port} accepted no connection: {}.", bad[0]),
        )
    } else {
        (
            Verdict::Warning,
            format!("Port {port} accepted only {} of {n} connections.", ok.len()),
        )
    };
    match bad.last().map(String::as_str) {
        Some("refused") => r.notes.push(s(
            "The server is reachable, but nothing listens on this port, or a firewall there refuses it.",
        )),
        Some("timeout") => r.notes.push(s(
            "Silence means a switched-off server, a wrong address, or a firewall that drops packets. This test cannot tell them apart.",
        )),
        _ => {}
    }
    r
}

/// TLS or QUIC handshakes with full certificate verification.
async fn secure(t: &Tool, ip: IpAddr) -> Step {
    let quic = t.tool == Name::Quic;
    let name = t.sni.clone().unwrap_or_else(|| t.target.clone());
    let port = t.port();
    let what = if quic { "QUIC" } else { "TLS" };
    let mut r = Step {
        title: format!("{what} handshake"),
        measured: vec![
            row("Address", SocketAddr::new(ip, port).to_string()),
            row("Server name", name.clone()),
        ],
        ..Step::default()
    };
    let o = Options {
        // An address is verified as itself; it cannot be a server name.
        sni: (name.parse::<IpAddr>().is_err()).then(|| name.clone()),
        alpn: t.alpn.clone(),
        record: None,
    };
    let p = if quic { Protocol::Quic } else { Protocol::Tls };
    let sp = spec(p, ip, port, 6, o);
    let mut all = Vec::new();
    for _ in 0..t.count().min(5) {
        all.push(check(&sp, family(ip)).await);
    }
    let ok: Vec<f64> = all
        .iter()
        .filter_map(|x| {
            (x.outcome == CheckOutcome::Ok)
                .then_some(x.latency_ms)
                .flatten()
        })
        .collect();
    r.measured.push(row(
        "Completed",
        format!("{} of {} handshakes", ok.len(), all.len()),
    ));
    r.measured.extend(times(&ok));
    if let Some(d) = all
        .last()
        .and_then(|x| x.facts.iter().find(|f| f.0 == "cert_days").map(|f| f.1))
    {
        r.measured
            .push(row("Certificate valid for", format!("{d:.0} days")));
    }
    if let Some(d) = all.iter().rev().find_map(|x| x.detail.clone()) {
        r.measured.push(row("Details", d));
    }
    let failed = all.iter().rev().find(|x| x.outcome != CheckOutcome::Ok);
    let Some(x) = failed else {
        r.verdict = Verdict::Good;
        r.summary =
            format!("The {what} handshake completes and the certificate is valid for {name}.");
        return r;
    };
    let why = reason(x);
    r.verdict = if x.outcome == CheckOutcome::Unknown {
        Verdict::Unknown
    } else if ok.is_empty() {
        Verdict::Bad
    } else {
        Verdict::Warning
    };
    r.summary = if ok.is_empty() {
        format!("No {what} handshake completed: {why}.")
    } else {
        format!(
            "Only {} of {} {what} handshakes completed: {why}.",
            ok.len(),
            all.len()
        )
    };
    let answers = x
        .facts
        .iter()
        .find(|f| f.0 == "tcp_answers")
        .map(|f| f.1 > 0.0);
    r.notes.push(s(match (x.reason.unwrap_or(""), answers) {
        (_, Some(true)) => "TCP works on the same port, so the server is up. Either UDP is blocked on the way, or the server offers no QUIC.",
        (_, Some(false)) => "TCP does not answer on this port either, so QUIC is probably not the problem.",
        (c, _) if c.starts_with("cert_") => "The connection works, but the certificate does not prove this name. The test never accepts such a certificate.",
        ("refused" | "timeout", _) => "The connection failed before encryption started. Use the TCP tool to look at the port alone.",
        _ => "The server or something on the way ended the handshake. Try the same name from another source, and another name on this address.",
    }));
    r
}

async fn dns(t: &Tool) -> Step {
    let record = t.record.clone().unwrap_or_else(|| {
        s(if t.family == Some(Family::V6) {
            "AAAA"
        } else {
            "A"
        })
    });
    let host = match t.resolver {
        Some(r) => format!("{}@{r}", t.target),
        None => t.target.clone(),
    };
    let sp = TargetSpec {
        protocol: Protocol::Dns,
        host,
        port: Some(53),
        path: None,
        expect: None,
        timeout: Duration::from_secs(6),
        options: Options {
            record: Some(record.to_ascii_uppercase()),
            ..Options::default()
        },
    };
    let x = check(&sp, Family::V4).await;
    let mut r = Step {
        title: s("DNS lookup"),
        measured: vec![
            row("Name", t.target.clone()),
            row("Record type", record.to_ascii_uppercase()),
            row(
                "DNS server",
                t.resolver
                    .map_or(s("The one this server uses"), |i| i.to_string()),
            ),
        ],
        ..Step::default()
    };
    // "resolver 192.0.2.53, example.com A: 2 records (…)"
    if let Some(d) = &x.detail {
        r.measured.push(row(
            "Answer",
            d.split_once(": ").map_or(d.as_str(), |a| a.1),
        ));
    }
    r.measured.push(row(
        "Status",
        match x.outcome {
            CheckOutcome::Ok => s("NOERROR"),
            _ => reason(&x),
        },
    ));
    if let Some(v) = x.latency_ms {
        r.measured.push(row("Response time", ms(v)));
    }
    (r.verdict, r.summary) = match (x.outcome, x.reason.unwrap_or("")) {
        (CheckOutcome::Ok, _) => (Verdict::Good, s("The name was found.")),
        (_, "nxdomain") => (Verdict::Bad, s("This name does not exist.")),
        (_, "no_answer") => (
            Verdict::Warning,
            s("The name exists, but has no entry of this type."),
        ),
        (CheckOutcome::Unknown, _) => (
            Verdict::Unknown,
            format!("The lookup could not be made: {}.", reason(&x)),
        ),
        (_, "no_response") => (Verdict::Bad, s("The DNS server did not answer.")),
        _ => (Verdict::Bad, format!("The lookup failed: {}.", reason(&x))),
    };
    if x.outcome != CheckOutcome::Ok {
        r.notes.push(s(
            "Ask a second DNS server. If that one knows the name, the problem is the first server, not the name.",
        ));
    }
    r
}

/// The same measurements over IPv4 and IPv6, side by side.
async fn compare(t: &Tool, known: &[String]) -> Report {
    let port = t.port();
    let mut r = Step {
        title: s("IPv4 and IPv6"),
        head: ["", "Address", "Ping", "Loss", "TCP connection"]
            .map(s)
            .to_vec(),
        ..Step::default()
    };
    // (name, works, median connection time)
    let mut out: Vec<(&str, bool, Option<f64>)> = Vec::new();
    let mut absent = Vec::new();
    for (f, n) in [(Family::V4, "IPv4"), (Family::V6, "IPv6")] {
        let ip = match resolve(t, f, known).await {
            Ok(ip) => ip,
            Err(e) => {
                r.rows.push(vec![s(n), e.clone(), s("-"), s("-"), s("-")]);
                absent.push((n, e));
                continue;
            }
        };
        let (sent, got) = if trace::kind(ip) == trace::Kind::Icmp {
            echo(ip, 10).await
        } else {
            (0, Vec::new())
        };
        let (ok, bad) = connects(ip, port, t.count()).await;
        let mid = percentile(&ok, 50.0);
        r.rows.push(vec![
            s(n),
            ip.to_string(),
            percentile(&got, 50.0).map_or(s("no answer"), ms),
            if got.is_empty() {
                s("not measured")
            } else {
                format!("{:.0}%", loss_pct(sent, got.len() as u32).unwrap_or(0.0))
            },
            mid.map_or_else(
                || bad.last().cloned().unwrap_or_default(),
                |v| format!("{} ({} of {})", ms(v), ok.len(), ok.len() + bad.len()),
            ),
        ]);
        out.push((n, !ok.is_empty(), mid));
    }
    (r.verdict, r.summary) = match (&out[..], &absent[..]) {
        ([], [(_, e), ..]) => return refused(t, e.clone()),
        ([(n, ok, _)], [(m, _), ..]) => (
            if *ok { Verdict::Warning } else { Verdict::Bad },
            format!(
                "Only {n} can be tested; {}. Over {n}, port {port} {}.",
                format_args!("there is no usable {m} address"),
                if *ok { "works" } else { "does not answer" }
            ),
        ),
        ([(_, true, a), (_, true, b)], _) => {
            let (a, b) = (a.unwrap_or(0.0), b.unwrap_or(0.0));
            let text = if (a - b).abs() < 5.0 || a.max(b) < a.min(b) * 1.3 {
                s("Both work and are about equally fast.")
            } else {
                format!(
                    "Both work; {} connects faster ({} against {}).",
                    if a < b { "IPv4" } else { "IPv6" },
                    ms(a.min(b)),
                    ms(a.max(b))
                )
            };
            (Verdict::Good, text)
        }
        ([(n, x, _), (m, y, _)], _) if x != y => {
            let (good, bad) = if *x { (n, m) } else { (m, n) };
            r.notes.push(format!(
                "Programs that try {bad} first can hang or start slowly. Repair {bad} or remove its DNS entry."
            ));
            (
                Verdict::Bad,
                format!("Port {port} works over {good} but not over {bad}."),
            )
        }
        _ => (
            Verdict::Bad,
            format!("Port {port} answers over neither IPv4 nor IPv6."),
        ),
    };
    finish(t, vec![r])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tool(v: serde_json::Value) -> Result<Tool, String> {
        let t: Tool = serde_json::from_value(v).map_err(|e| e.to_string())?;
        t.validate().map_err(String::from)?;
        Ok(t)
    }

    #[test]
    fn hostile_requests_are_refused() {
        let long = "a".repeat(300);
        for host in [
            "",
            " ",
            "a b",
            "example.com;id",
            "$(id)",
            "`id`",
            "-n example.com",
            "https://example.com",
            "example.com/x",
            "example.com:80",
            "a@b.example",
            "exämple.com",
            "\u{202e}example.com",
            "example.com\n",
            "a..b",
            "127.1",
            "2130706433",
            "0x7f000001",
            "10.0.0.0/24",
            "[::1]",
            long.as_str(),
        ] {
            assert!(
                tool(serde_json::json!({"tool": "ping", "target": host})).is_err(),
                "{host:?}"
            );
        }
        for bad in [
            serde_json::json!({"tool": "shell", "target": "example.com"}),
            serde_json::json!({"tool": "tcp", "target": "example.com", "port": 0}),
            serde_json::json!({"tool": "tcp", "target": "example.com", "port": 70000}),
            serde_json::json!({"tool": "tcp", "target": "example.com", "ports": "1-9"}),
            serde_json::json!({"tool": "mtu", "target": "example.com", "min": 10}),
            serde_json::json!({"tool": "mtu", "target": "example.com", "min": 1500, "max": 1400}),
            serde_json::json!({"tool": "mtu", "target": "example.com", "max": 65000}),
            serde_json::json!({"tool": "dns", "target": "192.0.2.1"}),
            serde_json::json!({"tool": "dns", "target": "example.com", "record": "ANY"}),
            serde_json::json!({"tool": "dns", "target": "example.com", "resolver": "x"}),
            serde_json::json!({"tool": "tls", "target": "example.com", "sni": "a b"}),
        ] {
            assert!(tool(bad.clone()).is_err(), "{bad}");
        }
        let t = tool(serde_json::json!({"tool": "route", "target": "example.com", "count": 255}))
            .unwrap();
        assert_eq!(t.count(), 20, "bounded");
    }

    #[test]
    fn internal_addresses_are_recognised_in_every_form() {
        for ip in [
            "127.0.0.1",
            "10.1.2.3",
            "172.16.0.1",
            "192.168.1.1",
            "100.64.0.1",
            "169.254.169.254",
            "0.0.0.0",
            "::1",
            "fd00::1",
            "::ffff:10.0.0.1",
            "::ffff:127.0.0.1",
            "64:ff9b::a00:1",
            "2002:0a00:0001::1",
            "198.18.0.1",
        ] {
            assert!(internal(&ip.parse().unwrap()), "{ip}");
        }
        for ip in [
            "192.0.2.1",
            "1.1.1.1",
            "2001:db8::1",
            "::ffff:1.1.1.1",
            "2002:0101:0101::1",
        ] {
            assert!(!internal(&ip.parse().unwrap()), "{ip}");
        }
    }

    #[test]
    fn only_approved_resolvers_are_asked() {
        let known = vec!["example.com@192.0.2.53".to_string(), "198.51.100.7".into()];
        let ok = |ip: &str| resolver_ok(ip.parse().unwrap(), &known);
        assert!(ok("1.1.1.1") && ok("192.0.2.53") && ok("198.51.100.7"));
        assert!(!ok("203.0.113.9") && !ok("10.0.0.1"));
        assert!(!resolver_ok(
            "169.254.169.254".parse().unwrap(),
            &["169.254.169.254".into()]
        ));
    }

    #[tokio::test]
    async fn private_destinations_need_a_monitor() {
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = l.local_addr().unwrap().port();
        tokio::spawn(async move {
            loop {
                let _ = l.accept().await;
            }
        });
        let t = tool(
            serde_json::json!({"tool": "tcp", "target": "127.0.0.1", "port": port, "count": 2}),
        )
        .unwrap();
        let r = run(&t, &[]).await;
        assert!(r.problem.contains("private network"), "{r:?}");
        assert!(r.steps.is_empty());
        let r = run(&t, &["127.0.0.1".into()]).await;
        assert_eq!(r.verdict, Verdict::Good, "{r:?}");
        // A name that leads to the inside is no way around it.
        let n = Tool {
            target: "localhost".into(),
            ..t.clone()
        };
        assert!(run(&n, &[]).await.problem.contains("private network"));
        let m = Tool {
            target: "169.254.169.254".into(),
            ..t
        };
        let r = run(&m, &["169.254.169.254".into()]).await;
        assert!(r.problem.contains("never measured"), "{r:?}");
    }

    #[tokio::test]
    async fn a_closed_port_is_bad_and_says_why() {
        let port = std::net::TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        let known = vec!["127.0.0.1".to_string()];
        let j = |tool_: &str| {
            tool(
                serde_json::json!({"tool": tool_, "target": "127.0.0.1", "port": port, "count": 1}),
            )
            .unwrap()
        };
        let r = run(&j("tcp"), &known).await;
        assert_eq!(r.verdict, Verdict::Bad);
        assert!(r.problem.contains("refused"), "{}", r.problem);
        let r = run(&j("tls"), &known).await;
        assert_eq!(r.verdict, Verdict::Bad);
        assert_eq!(r.steps.len(), 1, "one tool runs only itself");
    }

    #[test]
    fn starts_are_limited_per_user_and_in_total() {
        let n = (0..30).filter(|_| admit(b"a")).count();
        assert_eq!(n, PER_USER);
        let all = (0..30u8).filter(|i| admit(&[b'x', *i])).count();
        assert_eq!(all, PER_SERVER - PER_USER);
    }
}
