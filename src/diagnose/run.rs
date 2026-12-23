//! The diagnoses themselves. Each returns what was measured, what is only
//! estimated from it, and what it does not prove.

use super::{Kind, Report, Task, Verdict};
use crate::probes::dnsq::{Via, lookup};
use crate::probes::trace::{self, Hop};
use crate::probes::{
    CheckOutcome, CheckResult, Family, Options, Protocol, TargetSpec, check, percentile,
};
use std::collections::BTreeSet;
use std::net::IpAddr;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::{Duration, Instant};
use tokio_util::sync::CancellationToken;

fn s(x: impl Into<String>) -> String {
    x.into()
}

fn row(a: &str, b: impl Into<String>) -> (String, String) {
    (a.into(), b.into())
}

pub async fn run(t: &Task) -> Result<Report, String> {
    let (p, f) = (&t.params, t.params.family());
    let port = p.port.unwrap_or(443);
    match t.kind {
        Kind::Route => route(&p.host, f, p.rounds.unwrap_or(10)).await,
        Kind::Mtu => mtu(&p.host, f).await,
        Kind::Dns => dns(&p.host, f, port).await,
        Kind::ServerName => server_name(&p.host, f, port).await,
        Kind::Families => families(&p.host, port).await,
        Kind::Load => {
            let dl = p.download.as_deref().map(load_url).transpose()?;
            let ul = p.upload.as_deref().map(load_url).transpose()?;
            let bytes = u64::from(p.max_mb.unwrap_or(1)) * 1_000_000;
            load(&p.host, f, dl, ul, bytes, LOAD_TIME, None).await
        }
    }
}

// ------------------------------------------------------------------- route

async fn route(host: &str, f: Family, rounds: u32) -> Result<Report, String> {
    let addr = trace::address(host, f).await?;
    let (kind, hops) = trace::trace(addr, rounds, trace::MAX_HOPS).await;
    Ok(route_report(addr, kind, &hops))
}

fn route_report(addr: IpAddr, kind: trace::Kind, hops: &[Hop]) -> Report {
    let mut r = Report {
        head: ["Hop", "Router", "Loss", "Best", "Median", "Worst"]
            .map(s)
            .to_vec(),
        measured: vec![
            row("Destination", addr.to_string()),
            row(
                "Packets",
                match kind {
                    trace::Kind::Icmp => "ICMP echo",
                    trace::Kind::Udp => "UDP (ICMP echo is not permitted on this server)",
                },
            ),
        ],
        ..Default::default()
    };
    for h in hops {
        let ms = |v: Option<f64>| v.map_or(s("-"), |v| format!("{v:.1} ms"));
        let best = h.rtts.iter().copied().reduce(f64::min);
        let worst = h.rtts.iter().copied().reduce(f64::max);
        r.rows.push(vec![
            h.ttl.to_string(),
            if h.addrs.is_empty() {
                s("no answer")
            } else {
                h.addrs
                    .iter()
                    .map(ToString::to_string)
                    .collect::<Vec<_>>()
                    .join(", ")
            },
            format!("{:.0}%", h.loss_pct()),
            ms(best),
            ms(percentile(&h.rtts, 50.0)),
            ms(worst),
        ]);
    }
    let end = hops.iter().find(|h| h.reached);
    if let Some(h) = hops.iter().find(|h| h.refused) {
        r.verdict = Verdict::Bad;
        r.summary = format!(
            "The router at hop {} reports that the destination cannot be reached.",
            h.ttl
        );
        return r;
    }
    let Some(end) = end else {
        r.verdict = Verdict::Unknown;
        r.summary = match hops.iter().rev().find(|h| !h.rtts.is_empty()) {
            Some(h) => format!("Answers stop after hop {} ({}).", h.ttl, h.addrs[0]),
            None => s("No router and no destination answered."),
        };
        r.notes.push(s(
            "Silence after a hop can mean a broken path, or a firewall that drops these packets while the service works. Compare with a check of the service itself.",
        ));
        r.missing
            .push(s("The path back; it can differ from the path there"));
        return r;
    };
    r.measured.push(row("Hops", end.ttl.to_string()));
    if let Some(m) = percentile(&end.rtts, 50.0) {
        r.measured.push(row("Round trip", format!("{m:.1} ms")));
    }
    let loss = end.loss_pct();
    if loss >= 10.0 {
        // Real loss continues to the end. Find where it starts.
        let from = hops
            .iter()
            .position(|h| {
                hops[usize::from(h.ttl) - 1..]
                    .iter()
                    .all(|x| x.rtts.is_empty() || x.loss_pct() >= loss / 2.0)
                    && !h.rtts.is_empty()
            })
            .map_or(end.ttl, |i| hops[i].ttl);
        r.verdict = if loss >= 30.0 {
            Verdict::Bad
        } else {
            Verdict::Warning
        };
        r.summary = format!(
            "{loss:.0}% of packets to the destination get lost; the loss starts at hop {from}."
        );
        r.notes.push(format!(
            "It arises at hop {from}, on the link before it, or on the way back from there."
        ));
        if end.sent < 20 {
            r.notes.push(format!(
                "{} packets give only a rough rate. More rounds give a better one.",
                end.sent
            ));
        }
    } else {
        r.verdict = Verdict::Good;
        r.summary = format!(
            "The destination answers after {} hop{} with {loss:.0}% loss.",
            end.ttl,
            if end.ttl == 1 { "" } else { "s" }
        );
    }
    if hops
        .iter()
        .any(|h| !h.reached && h.loss_pct() > loss + 10.0)
    {
        r.notes.push(s(
            "A router that answers less often than the hops behind it only limits its own answers. That is normal and loses no traffic.",
        ));
    }
    if hops.iter().any(|h| h.addrs.len() > 1) {
        r.notes.push(s(
            "Several addresses at one hop: the path is shared between routers.",
        ));
    }
    r
}

// --------------------------------------------------------------------- MTU

async fn mtu(host: &str, f: Family) -> Result<Report, String> {
    let addr = trace::address(host, f).await?;
    let mut r = Report {
        measured: vec![row("Destination", addr.to_string())],
        ..Default::default()
    };
    let m = match trace::mtu(addr).await {
        Ok(m) => m,
        Err(why) => {
            r.summary = format!("The packet size cannot be measured: {why}.");
            r.missing
                .push(s("An answer to ICMP echo from the destination"));
            return Ok(r);
        }
    };
    r.measured
        .push(row("Link of the source", format!("{} bytes", m.local)));
    r.measured.push(row(
        "Largest packet on the path",
        format!("{} bytes", m.path),
    ));
    r.measured.push(row(
        "Limit reported by",
        match m.reported_by {
            Some(ip) => ip.to_string(),
            None if m.path < m.local => s("nobody"),
            None => s("no limit found"),
        },
    ));
    let head = if addr.is_ipv4() { 20 } else { 40 };
    r.estimated = vec![
        row(
            "TCP payload per packet",
            format!("{} bytes", m.path - head - 20),
        ),
        row(
            "WireGuard interface MTU over this path",
            format!("{} bytes", m.path - head - 40),
        ),
    ];
    (r.verdict, r.summary) = if m.black_hole {
        (
            Verdict::Bad,
            format!(
                "Packets above {} bytes disappear without a message.",
                m.path
            ),
        )
    } else if m.path < m.local {
        (
            Verdict::Warning,
            format!(
                "The path carries {} bytes, less than the source's link, and says so correctly.",
                m.path
            ),
        )
    } else {
        (
            Verdict::Good,
            format!("The path carries full packets of {} bytes.", m.path),
        )
    };
    if m.black_hole {
        r.notes.push(s(
            "Connections open but stall as soon as much data flows. Allow ICMP \"fragmentation needed\" and \"packet too big\" on the way, or lower the MTU or MSS of the tunnel.",
        ));
        r.notes.push(s("A destination that ignores only large pings looks the same. Confirm with a large download."));
    }
    Ok(r)
}

// --------------------------------------------------------------------- DNS

fn resolver_list() -> Vec<(String, IpAddr, Via)> {
    let v4 = |a, b, c, d| IpAddr::from([a, b, c, d]);
    let mut v = Vec::new();
    if let Some(ip) = std::fs::read_to_string("/etc/resolv.conf")
        .ok()
        .as_deref()
        .and_then(crate::probes::system_resolver)
    {
        v.push((s("This server's resolver"), ip, Via::Udp));
    }
    v.extend([
        (s("Cloudflare"), v4(1, 1, 1, 1), Via::Udp),
        (
            s("Cloudflare, encrypted"),
            v4(1, 1, 1, 1),
            Via::Tls("one.one.one.one"),
        ),
        (s("Google"), v4(8, 8, 8, 8), Via::Udp),
        (
            s("Google, encrypted"),
            v4(8, 8, 8, 8),
            Via::Tls("dns.google"),
        ),
        (s("Quad9"), v4(9, 9, 9, 9), Via::Udp),
    ]);
    v
}

/// One resolver's answer: its name, the addresses or the reason, the time.
type Answer = (String, Result<(u8, Vec<IpAddr>), String>, f64);

fn private(ip: &IpAddr) -> bool {
    match ip {
        IpAddr::V4(a) => {
            a.is_private()
                || a.is_loopback()
                || a.is_link_local()
                || a.is_unspecified()
                || a.octets()[0] == 100 && a.octets()[1] & 0xc0 == 64
        }
        IpAddr::V6(a) => {
            a.is_loopback() || a.is_unspecified() || a.segments()[0] & 0xfe00 == 0xfc00
        }
    }
}

async fn dns(host: &str, f: Family, port: u16) -> Result<Report, String> {
    let mut set = tokio::task::JoinSet::new();
    for (i, (name, ip, via)) in resolver_list().into_iter().enumerate() {
        let host = host.to_string();
        set.spawn(async move {
            let r = lookup(&host, f, ip, via, Duration::from_secs(5)).await;
            let (a, t) = match r {
                Ok((r, t)) => (Ok((r.rcode, r.addresses)), t),
                Err(e) => (Err(e.replace('_', " ")), 0.0),
            };
            (i, (name, a, t))
        });
    }
    let mut v: Vec<(usize, Answer)> = set.join_all().await;
    v.sort_by_key(|x| x.0);
    let answers: Vec<Answer> = v.into_iter().map(|x| x.1).collect();
    // Does a server at each address prove that it is this name?
    let ips: BTreeSet<IpAddr> = answers
        .iter()
        .filter_map(|a| a.1.as_ref().ok())
        .filter_map(|a| a.1.first().copied())
        .take(6)
        .collect();
    let mut set = tokio::task::JoinSet::new();
    for ip in ips {
        let host = host.to_string();
        set.spawn(async move {
            let r = check(&tls_spec(&ip.to_string(), &host, port), f).await;
            let ok = match (r.outcome, r.reason) {
                (CheckOutcome::Ok, _) => Some(true),
                (_, Some(x)) if x.starts_with("cert_") => Some(false),
                _ => None,
            };
            (ip, ok)
        });
    }
    let proofs = set.join_all().await;
    Ok(dns_report(host, &answers, &proofs))
}

fn dns_report(host: &str, answers: &[Answer], proofs: &[(IpAddr, Option<bool>)]) -> Report {
    use crate::probes::dns::rcode_name;
    let mut r = Report {
        head: ["Resolver", "Answer", "Time"].map(s).to_vec(),
        measured: vec![row("Name", host)],
        ..Default::default()
    };
    for (name, a, t) in answers {
        r.rows.push(vec![
            name.clone(),
            match a {
                Err(e) => e.clone(),
                Ok((0, v)) if v.is_empty() => s("no address"),
                Ok((0, v)) => {
                    let mut v = v.clone();
                    v.sort_unstable();
                    v.iter()
                        .take(4)
                        .map(ToString::to_string)
                        .collect::<Vec<_>>()
                        .join(", ")
                }
                Ok((c, _)) => s(rcode_name(*c)),
            },
            if a.is_ok() {
                format!("{t:.0} ms")
            } else {
                s("-")
            },
        ]);
    }
    let ok: Vec<(&String, &Vec<IpAddr>)> = answers
        .iter()
        .filter_map(|a| match &a.1 {
            Ok((0, v)) if !v.is_empty() => Some((&a.0, v)),
            _ => None,
        })
        .collect();
    let none: Vec<&str> = answers
        .iter()
        .filter(|a| matches!(&a.1, Ok((c, v)) if *c != 0 || v.is_empty()))
        .map(|a| a.0.as_str())
        .collect();
    let silent = answers.iter().filter(|a| a.1.is_err()).count();
    if silent > 0 {
        r.missing.push(format!(
            "Answers of {silent} resolvers; some networks allow only their own"
        ));
    }
    let named: Vec<String> = ok
        .iter()
        .flat_map(|(n, v)| {
            v.iter()
                .filter(|i| private(i))
                .map(move |i| format!("{n} ({i})"))
        })
        .collect();
    let wrong: Vec<IpAddr> = proofs
        .iter()
        .filter(|p| p.1 == Some(false))
        .map(|p| p.0)
        .collect();
    let right = proofs.iter().filter(|p| p.1 == Some(true)).count();
    let sets: BTreeSet<Vec<IpAddr>> = ok
        .iter()
        .map(|(_, v)| {
            let mut v = (*v).clone();
            v.sort_unstable();
            v
        })
        .collect();
    (r.verdict, r.summary) = if ok.is_empty() && none.is_empty() {
        (Verdict::Unknown, s("No resolver answered."))
    } else if ok.is_empty() {
        (
            Verdict::Warning,
            s("All answering resolvers agree that this name has no address."),
        )
    } else if !named.is_empty() && named.len() < ok.len() {
        r.notes.push(s("Private addresses for a public name come from a local DNS setup, a filter, or a changed answer."));
        (
            Verdict::Warning,
            format!(
                "Only some resolvers return a private address: {}.",
                named.join(", ")
            ),
        )
    } else if !none.is_empty() {
        r.notes.push(s("A new or recently changed name can reach resolvers at different times. A filtering resolver answers the same way."));
        (
            Verdict::Warning,
            format!(
                "Resolvers disagree whether the name exists: {} find no address.",
                none.join(", ")
            ),
        )
    } else if !wrong.is_empty() && right > 0 {
        r.notes.push(s("Another address proves this name with a valid certificate. A wrong record, an old cache or a changed answer would all look like this."));
        (
            Verdict::Warning,
            format!("The server at {} cannot prove that it is {host}.", wrong[0]),
        )
    } else if sets.len() > 1 {
        r.notes.push(s("Large sites give each network its nearest servers, so different addresses are normal and no sign of manipulation."));
        (
            Verdict::Good,
            s("Resolvers return different addresses; nothing contradicts them."),
        )
    } else {
        (
            Verdict::Good,
            s("All answering resolvers return the same addresses."),
        )
    };
    if right > 0 {
        r.measured.push(row(
            "Addresses with a valid certificate for this name",
            format!("{right} of {}", proofs.len()),
        ));
    } else if !proofs.is_empty() {
        r.missing.push(s(
            "Proof by certificate; no returned address offers a valid one on this port",
        ));
    }
    r
}

// ------------------------------------------------------------- server name

fn tls_spec(host: &str, sni: &str, port: u16) -> TargetSpec {
    TargetSpec {
        protocol: Protocol::Tls,
        host: host.into(),
        port: Some(port),
        path: None,
        expect: None,
        timeout: Duration::from_secs(5),
        options: Options {
            sni: Some(sni.into()),
            ..Options::default()
        },
    }
}

/// Did the server take part in the handshake? Any TLS answer counts, also a
/// certificate for another name; silence or a cut connection does not.
fn took_part(r: &CheckResult) -> Option<bool> {
    match (r.outcome, r.stage, r.reason.unwrap_or("")) {
        (CheckOutcome::Ok, ..) => Some(true),
        (CheckOutcome::Unknown, ..) | (_, "resolve" | "connect", _) => None,
        (_, _, "tls_timeout" | "reset" | "closed_early" | "timeout") => Some(false),
        _ => Some(true),
    }
}

/// A name reserved for examples: it belongs to nobody's service.
const NEUTRAL: &str = "example.com";

async fn server_name(host: &str, f: Family, port: u16) -> Result<Report, String> {
    let ip = trace::address(host, f).await?;
    let mut out = Vec::new();
    for name in [host, NEUTRAL] {
        let mut v = Vec::new();
        for _ in 0..4 {
            v.push(check(&tls_spec(&ip.to_string(), name, port), f).await);
        }
        out.push((name.to_string(), v));
    }
    Ok(name_report(ip, &out))
}

fn name_report(ip: IpAddr, tries: &[(String, Vec<CheckResult>)]) -> Report {
    let mut r = Report {
        head: ["Server name", "Handshakes answered", "Newest result"]
            .map(s)
            .to_vec(),
        measured: vec![row("Address", ip.to_string())],
        ..Default::default()
    };
    let mut share = Vec::new();
    for (name, v) in tries {
        let known: Vec<bool> = v.iter().filter_map(took_part).collect();
        let yes = known.iter().filter(|x| **x).count();
        r.rows.push(vec![
            name.clone(),
            format!("{yes} of {}", v.len()),
            v.last().map_or(s("-"), |x| match x.reason {
                None => s("handshake completed"),
                Some(e) => e.replace('_', " "),
            }),
        ]);
        share.push((yes, known.len()));
    }
    let ((a, an), (b, bn)) = (share[0], share[1]);
    (r.verdict, r.summary) = if an == 0 && bn == 0 {
        (
            Verdict::Unknown,
            s("No TCP connection was possible, so TLS could not be compared."),
        )
    } else if a == an && an > 0 {
        (
            Verdict::Good,
            s("Handshakes with this server name are answered."),
        )
    } else if a == 0 && b == bn && bn >= 3 {
        r.notes.push(s("The same address answers another name. Either the server refuses this name, or something on the path interrupts handshakes that carry it. This server cannot tell these apart."));
        r.notes.push(s("The same test from another network decides it: if it works there, the path is the cause."));
        r.missing.push(s("The same test from a second network"));
        (
            Verdict::Bad,
            format!(
                "Handshakes with the name {} are cut off, with another name they are not.",
                tries[0].0
            ),
        )
    } else if a == 0 && b == 0 {
        (
            Verdict::Bad,
            s("No handshake is answered, whatever the server name. The name is not the cause."),
        )
    } else {
        r.notes.push(s(
            "Mixed results point to an overloaded server or packet loss rather than to the name.",
        ));
        (
            Verdict::Warning,
            s("Handshakes are answered only some of the time."),
        )
    };
    r
}

// ---------------------------------------------------------------- families

async fn families(host: &str, port: u16) -> Result<Report, String> {
    let mut out = Vec::new();
    for f in [Family::V4, Family::V6] {
        let mut v = Vec::new();
        for i in 0..10 {
            if i > 0 {
                tokio::time::sleep(Duration::from_millis(200)).await;
            }
            let mut sp = tls_spec(host, host, port);
            sp.protocol = Protocol::Tcp;
            sp.options = Options::default();
            sp.timeout = Duration::from_secs(3);
            let r = check(&sp, f).await;
            let unknown = r.outcome == CheckOutcome::Unknown;
            v.push(r);
            if unknown {
                break;
            }
        }
        out.push(v);
    }
    Ok(family_report(port, &out[0], &out[1]))
}

fn family_report(port: u16, v4: &[CheckResult], v6: &[CheckResult]) -> Report {
    let mut r = Report {
        head: ["Family", "Connections", "Median time", "Newest result"]
            .map(s)
            .to_vec(),
        measured: vec![row("Port", format!("TCP {port}"))],
        ..Default::default()
    };
    // Successes, tries that count, median.
    let mut sum = |name: &str, v: &[CheckResult]| {
        let ok: Vec<f64> = v
            .iter()
            .filter(|x| x.outcome == CheckOutcome::Ok)
            .filter_map(|x| x.latency_ms)
            .collect();
        let tried = v
            .iter()
            .filter(|x| x.outcome != CheckOutcome::Unknown)
            .count();
        let mid = percentile(&ok, 50.0);
        r.rows.push(vec![
            s(name),
            if tried == 0 {
                s("not available")
            } else {
                format!("{} of {tried}", ok.len())
            },
            mid.map_or(s("-"), |m| format!("{m:.1} ms")),
            v.last()
                .and_then(|x| x.reason)
                .map_or(s("connected"), |e| e.replace('_', " ")),
        ]);
        (ok.len(), tried, mid)
    };
    let (a, b) = (sum("IPv4", v4), sum("IPv6", v6));
    (r.verdict, r.summary) = match ((a.0, a.1), (b.0, b.1)) {
        ((_, 0), (_, 0)) => (
            Verdict::Unknown,
            s("Neither family could be measured from this source."),
        ),
        (_, (_, 0)) => {
            r.notes.push(s(
                "The destination has no IPv6 address, or this source has no IPv6 connection.",
            ));
            (
                Verdict::Unknown,
                s("Only IPv4 can be measured, so there is nothing to compare."),
            )
        }
        ((_, 0), _) => (
            Verdict::Unknown,
            s("Only IPv6 can be measured, so there is nothing to compare."),
        ),
        ((x, _), (0, _)) if x > 0 => {
            r.notes.push(s(
                "Clients that try IPv6 first wait before they fall back to IPv4.",
            ));
            (Verdict::Bad, s("IPv4 works, IPv6 does not."))
        }
        ((0, _), (x, _)) if x > 0 => (Verdict::Bad, s("IPv6 works, IPv4 does not.")),
        ((0, _), (0, _)) => (Verdict::Bad, s("Neither family connects.")),
        _ => {
            let (x, y) = (a.2.unwrap_or(0.0), b.2.unwrap_or(0.0));
            if (x - y).abs() > (x.min(y) * 0.5).max(10.0) {
                (
                    Verdict::Warning,
                    format!(
                        "Both work, but {} takes {:.0} ms longer.",
                        if x > y { "IPv4" } else { "IPv6" },
                        (x - y).abs()
                    ),
                )
            } else {
                (Verdict::Good, s("Both families work about equally fast."))
            }
        }
    };
    r
}

// -------------------------------------------------------------------- load

/// Host, port and path of a load address: HTTPS without credentials.
pub fn load_url(u: &str) -> Result<(String, u16, String), &'static str> {
    const BAD: &str = "a load test needs an https address without a user name";
    let x: http::Uri = u.parse().map_err(|_| BAD)?;
    let host = x.host().ok_or(BAD)?.trim_matches(['[', ']']).to_string();
    if x.scheme_str() != Some("https")
        || x.authority().is_some_and(|a| a.as_str().contains('@'))
        || !crate::targets::host_ok(&host)
        || u.len() > 500
    {
        return Err(BAD);
    }
    if host.parse().is_ok_and(|ip| crate::probes::forbidden(&ip)) {
        return Err("this address is never measured");
    }
    let path = x.path_and_query().map_or("/", |p| p.as_str()).to_string();
    Ok((host, x.port_u16().unwrap_or(443), path))
}

const LOAD_TIME: Duration = Duration::from_secs(10);
const STREAMS: u64 = 4;
type Url = (String, u16, String);

/// Megabits per second, bytes moved, and the first error if nothing moved.
async fn push(
    url: &Url,
    f: Family,
    up: bool,
    bytes: u64,
    time: Duration,
    roots: Option<&rustls::RootCertStore>,
) -> (f64, u64, Option<String>) {
    let count = Arc::new(AtomicU64::new(0));
    let mut set = tokio::task::JoinSet::new();
    let t0 = Instant::now();
    for _ in 0..STREAMS {
        let (url, count, roots) = (url.clone(), count.clone(), roots.cloned());
        set.spawn(async move {
            crate::probes::http::transfer(
                (&url.0, url.1, &url.2),
                f,
                up.then_some(bytes / STREAMS),
                bytes,
                count,
                roots,
            )
            .await
        });
    }
    let mut error = None;
    // The first second is start-up; rate after it when there is enough.
    let mut early = None;
    let mut tick = tokio::time::interval(Duration::from_millis(100));
    loop {
        tokio::select! {
            r = set.join_next() => match r {
                None => break,
                Some(Ok(Err(e))) => error = Some(e),
                Some(_) => {}
            },
            _ = tick.tick() => {
                if early.is_none() && t0.elapsed() >= Duration::from_secs(1) {
                    early = Some((t0.elapsed(), count.load(Relaxed)));
                }
                if t0.elapsed() >= time || count.load(Relaxed) >= bytes {
                    break;
                }
            }
        }
    }
    let (n, took) = (count.load(Relaxed), t0.elapsed());
    set.shutdown().await;
    let (from, base) = early
        .filter(|e| took - e.0 >= Duration::from_secs(1))
        .unwrap_or((Duration::ZERO, 0));
    let rate = (n - base) as f64 * 8.0 / 1e6 / (took - from).as_secs_f64().max(0.001);
    (rate, n, error.filter(|_| n == 0))
}

fn retransmitted() -> Option<(u64, u64)> {
    let c =
        crate::linux::host::stack::parse_stack(&std::fs::read_to_string("/proc/net/snmp").ok()?);
    Some((*c.get("Tcp.OutSegs")?, *c.get("Tcp.RetransSegs")?))
}

#[allow(clippy::too_many_arguments)]
async fn load(
    host: &str,
    f: Family,
    download: Option<Url>,
    upload: Option<Url>,
    bytes: u64,
    time: Duration,
    roots: Option<rustls::RootCertStore>,
) -> Result<Report, String> {
    let addr = trace::address(host, f).await?;
    let every = Duration::from_millis(200);
    let ping = |stop: CancellationToken| tokio::spawn(trace::ping_until(addr, every, stop));
    let stop = CancellationToken::new();
    let h = ping(stop.clone());
    tokio::time::sleep(time / 3).await;
    stop.cancel();
    let idle = h.await.map_err(|e| e.to_string())?;
    let mut r = Report {
        head: ["Phase", "Throughput", "Latency", "95% below", "Loss"]
            .map(s)
            .to_vec(),
        measured: vec![row("Latency measured to", addr.to_string())],
        ..Default::default()
    };
    let line = |name: &str, rate: Option<f64>, p: &(Vec<f64>, u32)| {
        let ms = |q| percentile(&p.0, q).map_or(s("-"), |v| format!("{v:.1} ms"));
        vec![
            s(name),
            rate.map_or(s("-"), |r| format!("{r:.1} Mbps")),
            ms(50.0),
            ms(95.0),
            crate::probes::loss_pct(p.1, p.0.len() as u32).map_or(s("-"), |l| format!("{l:.0}%")),
        ]
    };
    r.rows.push(line("Idle", None, &idle));
    let before = retransmitted();
    let share = bytes / (u64::from(download.is_some()) + u64::from(upload.is_some())).max(1);
    let (mut moved, mut worst, mut errors) = (0, None::<f64>, Vec::new());
    let base = percentile(&idle.0, 50.0);
    for (name, url, up) in [("Download", &download, false), ("Upload", &upload, true)] {
        let Some(url) = url else { continue };
        let stop = CancellationToken::new();
        // Dropped with this future too, so cancelling ends the pings.
        let _guard = stop.clone().drop_guard();
        let h = ping(stop.clone());
        let (rate, n, err) = push(url, f, up, share, time, roots.as_ref()).await;
        stop.cancel();
        let p = h.await.map_err(|e| e.to_string())?;
        moved += n;
        if let Some(e) = err {
            errors.push(format!("{name}: {e}"));
            continue;
        }
        if let (Some(b), Some(l)) = (base, percentile(&p.0, 50.0)) {
            worst = Some(worst.unwrap_or(0.0).max(l - b));
        }
        r.rows.push(line(name, Some(rate), &p));
    }
    r.measured
        .push(row("Traffic used", format!("{:.1} MB", moved as f64 / 1e6)));
    if let (Some(a), Some(b)) = (before, retransmitted())
        && b.0 > a.0 + 200
    {
        r.measured.push(row(
            "TCP segments sent again by this server meanwhile",
            format!(
                "{:.2}%",
                100.0 * (b.1.saturating_sub(a.1)) as f64 / (b.0 - a.0) as f64
            ),
        ));
    }
    if !errors.is_empty() {
        r.missing.push(errors.join("; "));
    }
    (r.verdict, r.summary) = match worst {
        _ if moved == 0 => (Verdict::Unknown, s("No data could be moved.")),
        None => {
            r.missing.push(s(
                "Latency under load; the destination does not answer ping",
            ));
            (
                Verdict::Unknown,
                s("Throughput was measured, latency was not."),
            )
        }
        Some(d) if d < 30.0 => (
            Verdict::Good,
            format!("Latency rises by {:.0} ms under load.", d.max(0.0)),
        ),
        Some(d) => {
            r.notes.push(s("Packets wait in a full queue on the way (bufferbloat). Limiting the rate slightly below the link speed, or a fair queue on the limiting router, keeps latency low."));
            (
                if d < 100.0 {
                    Verdict::Warning
                } else {
                    Verdict::Bad
                },
                format!("Latency rises by {d:.0} ms while data flows."),
            )
        }
    };
    r.notes.push(s("Throughput depends on both ends and on other traffic at this moment. One short test is no measure of the line."));
    Ok(r)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hop(ttl: u8, ip: &str, sent: u32, got: usize) -> Hop {
        Hop {
            ttl,
            addrs: if got > 0 {
                vec![ip.parse().unwrap()]
            } else {
                vec![]
            },
            sent,
            rtts: vec![f64::from(ttl) * 5.0; got],
            reached: false,
            refused: false,
        }
    }

    #[test]
    fn a_silent_router_is_not_loss_and_real_loss_is_placed() {
        let to: IpAddr = "192.0.2.9".parse().unwrap();
        let mut h = vec![
            hop(1, "10.0.0.1", 10, 10),
            hop(2, "10.0.0.2", 10, 2),
            hop(3, "", 10, 0),
            hop(4, "192.0.2.9", 10, 10),
        ];
        h[3].reached = true;
        let r = route_report(to, trace::Kind::Icmp, &h);
        assert_eq!(r.verdict, Verdict::Good, "{r:?}");
        assert!(r.notes[0].contains("limits its own answers"));
        h = vec![
            hop(1, "10.0.0.1", 10, 10),
            hop(2, "10.0.0.2", 10, 5),
            hop(3, "10.0.0.3", 10, 6),
            hop(4, "192.0.2.9", 10, 5),
        ];
        h[3].reached = true;
        let r = route_report(to, trace::Kind::Icmp, &h);
        assert_eq!(r.verdict, Verdict::Bad);
        assert!(r.summary.contains("starts at hop 2"), "{}", r.summary);
        h[3] = hop(4, "", 10, 0);
        assert_eq!(
            route_report(to, trace::Kind::Icmp, &h).verdict,
            Verdict::Unknown
        );
    }

    #[test]
    fn different_addresses_alone_are_no_problem() {
        let a = |n: &str, ip: &[&str]| -> Answer {
            (
                s(n),
                Ok((0, ip.iter().map(|i| i.parse().unwrap()).collect())),
                5.0,
            )
        };
        let r = dns_report(
            "x.example",
            &[a("A", &["192.0.2.1"]), a("B", &["198.51.100.1"])],
            &[],
        );
        assert_eq!(r.verdict, Verdict::Good);
        assert!(r.notes[0].contains("no sign of manipulation"));
        let r = dns_report(
            "x.example",
            &[a("A", &["10.10.34.35"]), a("B", &["198.51.100.1"])],
            &[],
        );
        assert_eq!(r.verdict, Verdict::Warning);
        let r = dns_report(
            "x.example",
            &[(s("A"), Ok((3, vec![])), 1.0), a("B", &["198.51.100.1"])],
            &[],
        );
        assert!(r.summary.contains("disagree"));
        let bad: IpAddr = "192.0.2.1".parse().unwrap();
        let good: IpAddr = "198.51.100.1".parse().unwrap();
        let r = dns_report(
            "x.example",
            &[a("A", &["192.0.2.1"]), a("B", &["198.51.100.1"])],
            &[(bad, Some(false)), (good, Some(true))],
        );
        assert!(
            r.summary.contains("192.0.2.1 cannot prove"),
            "{}",
            r.summary
        );
        let r = dns_report("x.example", &[(s("A"), Err(s("no response")), 0.0)], &[]);
        assert_eq!(r.verdict, Verdict::Unknown);
    }

    #[test]
    fn the_server_name_is_blamed_only_when_another_one_works() {
        let ip = "192.0.2.1".parse().unwrap();
        let t = |a: fn() -> CheckResult, b: fn() -> CheckResult| {
            name_report(
                ip,
                &[
                    (s("x.example"), (0..4).map(|_| a()).collect()),
                    (s(NEUTRAL), (0..4).map(|_| b()).collect()),
                ],
            )
        };
        fn f_cut() -> CheckResult {
            CheckResult::fail(Family::V4, "tls", "reset")
        }
        fn f_name() -> CheckResult {
            CheckResult::fail(Family::V4, "tls", "cert_name_mismatch")
        }
        fn f_ok() -> CheckResult {
            CheckResult::ok(Family::V4, "tls", 5.0)
        }
        fn f_closed() -> CheckResult {
            CheckResult::fail(Family::V4, "connect", "refused")
        }
        assert_eq!(t(f_ok, f_name).verdict, Verdict::Good);
        let r = t(f_cut, f_name);
        assert_eq!(r.verdict, Verdict::Bad);
        assert!(r.notes[0].contains("cannot tell these apart"));
        assert!(t(f_cut, f_cut).summary.contains("not the cause"));
        assert_eq!(t(f_closed, f_closed).verdict, Verdict::Unknown);
    }

    #[test]
    fn families_are_compared_only_when_both_exist() {
        let ok = |ms| vec![CheckResult::ok(Family::V4, "connect", ms); 5];
        let no = vec![CheckResult::fail(Family::V6, "connect", "timeout"); 5];
        assert_eq!(
            family_report(443, &ok(10.0), &ok(12.0)).verdict,
            Verdict::Good
        );
        assert_eq!(
            family_report(443, &ok(10.0), &ok(80.0)).verdict,
            Verdict::Warning
        );
        assert_eq!(family_report(443, &ok(10.0), &no).verdict, Verdict::Bad);
        let mut none = no.clone();
        none.iter_mut()
            .for_each(|r| r.outcome = CheckOutcome::Unknown);
        assert_eq!(
            family_report(443, &ok(10.0), &none).verdict,
            Verdict::Unknown
        );
    }

    #[tokio::test]
    async fn a_load_test_stays_inside_the_agreed_traffic() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let d = tempfile::tempdir().unwrap();
        let (c, k) = (d.path().join("c.pem"), d.path().join("k.pem"));
        crate::tls::generate_lab(d.path(), "127.0.0.1", &c, &k).unwrap();
        let (chain, key) = crate::tls::load_pem(&c, &k).unwrap();
        let mut roots = rustls::RootCertStore::empty();
        for c in crate::pem::certs(
            &mut std::fs::read(d.path().join("lab-ca.pem"))
                .unwrap()
                .as_slice(),
        ) {
            roots.add(c.unwrap()).unwrap();
        }
        let cfg = rustls::ServerConfig::builder_with_provider(crate::tls::provider())
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_no_client_auth()
            .with_single_cert(chain, key)
            .unwrap();
        let acc = tokio_rustls::TlsAcceptor::from(Arc::new(cfg));
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = l.local_addr().unwrap().port();
        tokio::spawn(async move {
            while let Ok((c, _)) = l.accept().await {
                let acc = acc.clone();
                tokio::spawn(async move {
                    let Ok(mut c) = acc.accept(c).await else {
                        return;
                    };
                    let mut b = vec![0u8; 65536];
                    let n = c.read(&mut b).await.unwrap_or(0);
                    if b[..n].starts_with(b"GET") {
                        // Endless: only the client's limit ends it.
                        let _ = c
                            .write_all(b"HTTP/1.1 200 OK\r\ntransfer-encoding: chunked\r\n\r\n")
                            .await;
                        let chunk = [b"10000\r\n".as_slice(), &[0u8; 65536], b"\r\n"].concat();
                        while c.write_all(&chunk).await.is_ok() {}
                    } else {
                        while c.read(&mut b).await.is_ok_and(|n| n > 0) {}
                    }
                });
            }
        });
        let u = |p: &str| Some((s("127.0.0.1"), port, s(p)));
        let r = load(
            "127.0.0.1",
            Family::V4,
            u("/d"),
            u("/u"),
            6_000_000,
            Duration::from_secs(3),
            Some(roots),
        )
        .await
        .unwrap();
        assert_eq!(r.rows.len(), 3, "{r:?}");
        let mb: f64 = r
            .measured
            .iter()
            .find(|m| m.0 == "Traffic used")
            .unwrap()
            .1
            .trim_end_matches(" MB")
            .parse()
            .unwrap();
        assert!((5.0..8.0).contains(&mb), "{mb}");
        // Without trust in the certificate nothing is transferred.
        let r = load(
            "127.0.0.1",
            Family::V4,
            u("/d"),
            None,
            1_000_000,
            Duration::from_secs(1),
            None,
        )
        .await
        .unwrap();
        assert_eq!(r.verdict, Verdict::Unknown);
        assert!(r.missing[0].contains("cert untrusted"), "{r:?}");
    }
}
