//! The measurements a diagnosis can make. Each returns what was measured,
//! what is only estimated from it, and what it does not prove.

use super::{Step, Verdict};
use crate::probes::dnsq::{Via, lookup};
use crate::probes::trace::{self, Hop};
use crate::probes::{
    CheckOutcome, CheckResult, Family, Options, Protocol, TargetSpec, check, percentile,
};
use std::collections::BTreeSet;
use std::net::IpAddr;
use std::time::Duration;

pub(super) fn s(x: impl Into<String>) -> String {
    x.into()
}

pub(super) fn row(a: &str, b: impl Into<String>) -> (String, String) {
    (a.into(), b.into())
}

// ------------------------------------------------------------------- route

/// What a route proves, besides its table.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Path {
    /// The destination answers; loss in percent.
    Open(f64),
    /// A router says that there is no way.
    Refused,
    /// Answers stop on the way, or nothing answers.
    Silent,
}

pub(super) async fn route(addr: IpAddr, rounds: u32) -> (Step, Path) {
    let (kind, hops) = trace::trace(addr, rounds, trace::MAX_HOPS).await;
    let path = if hops.iter().any(|h| h.refused) {
        Path::Refused
    } else {
        let end = hops.iter().find(|h| h.reached);
        end.map_or(Path::Silent, |h| Path::Open(h.loss_pct()))
    };
    (route_report(addr, kind, &hops), path)
}

pub(super) fn route_report(addr: IpAddr, kind: trace::Kind, hops: &[Hop]) -> Step {
    let mut r = Step {
        title: s("Route"),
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

/// The largest packet on the path; `true` when larger ones disappear.
pub(super) async fn mtu(addr: IpAddr) -> (Step, bool) {
    mtu_within(addr, None).await
}

/// The same, trying only packets of these sizes.
pub(super) async fn mtu_within(addr: IpAddr, sizes: Option<(u32, u32)>) -> (Step, bool) {
    let mut r = Step {
        title: s("Packet size"),
        measured: vec![row("Destination", addr.to_string())],
        ..Default::default()
    };
    let m = match trace::mtu(addr, sizes).await {
        Ok(m) => m,
        Err(why) => {
            r.summary = format!("The packet size cannot be measured: {why}.");
            if let Some(m) = trace::local_mtu(addr) {
                r.measured
                    .push(row("MTU of the source's interface", format!("{m} bytes")));
            }
            r.notes.push(s(
                "This says nothing about the path. Many servers and firewalls ignore ping. Try another destination behind the same path.",
            ));
            r.missing
                .push(s("An answer to ICMP echo from the destination"));
            return (r, false);
        }
    };
    r.measured.push(row(
        "MTU of the source's interface",
        format!("{} bytes", m.local),
    ));
    r.measured.push(row(
        "Largest packet on the path (path MTU)",
        if m.path == m.tried && m.tried < m.local {
            format!("at least {} bytes", m.path)
        } else {
            format!("{} bytes", m.path)
        },
    ));
    r.measured
        .push(row("Method", "ICMP echo that must not be split (DF)"));
    r.measured.push(row(
        "Limit reported by",
        match m.reported_by {
            Some(ip) => ip.to_string(),
            None if m.path < m.tried => s("nobody"),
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
    } else if m.path == m.tried && m.tried < m.local {
        (
            Verdict::Good,
            format!(
                "Packets up to {} bytes pass. Larger ones were not tried.",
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
    (r, m.black_hole)
}

// --------------------------------------------------------------------- DNS

const HERE: &str = "This server's resolver";

fn resolver_list() -> Vec<(String, IpAddr, Via)> {
    let v4 = |a, b, c, d| IpAddr::from([a, b, c, d]);
    let mut v = Vec::new();
    if let Some(ip) = std::fs::read_to_string("/etc/resolv.conf")
        .ok()
        .as_deref()
        .and_then(crate::probes::system_resolver)
    {
        v.push((s(HERE), ip, Via::Udp));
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

/// What several resolvers say about one name.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Names {
    /// This server's resolver answers like the others.
    Same,
    /// Others know the name, this server's resolver does not.
    HereFails,
    /// Everyone who answers says that it has no address.
    Missing,
    /// Contradictions, or nobody answers.
    Unclear,
}

pub(super) async fn dns(host: &str, f: Family, port: Option<u16>) -> (Step, Names) {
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
    let found = |a: &Answer| matches!(&a.1, Ok((0, v)) if !v.is_empty());
    let here = answers.first().filter(|a| a.0 == HERE);
    let others = answers.iter().filter(|a| a.0 != HERE);
    let names = if answers.iter().all(|a| a.1.is_err()) {
        Names::Unclear
    } else if !answers.iter().any(found) {
        Names::Missing
    } else if here.is_some_and(|h| !found(h)) && others.clone().any(found) {
        Names::HereFails
    } else if others.clone().any(|a| a.1.is_ok() && !found(a)) {
        Names::Unclear
    } else {
        Names::Same
    };
    // Does a server at each address prove that it is this name?
    let ips: BTreeSet<IpAddr> = answers
        .iter()
        .filter_map(|a| a.1.as_ref().ok())
        .filter_map(|a| a.1.first().copied())
        .take(6)
        .collect();
    let mut set = tokio::task::JoinSet::new();
    for (ip, port) in ips.into_iter().filter_map(|i| Some((i, port?))) {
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
    (dns_report(host, &answers, &proofs), names)
}

fn dns_report(host: &str, answers: &[Answer], proofs: &[(IpAddr, Option<bool>)]) -> Step {
    use crate::probes::dns::rcode_name;
    let mut r = Step {
        title: s("Name at several resolvers"),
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

/// Handshakes with this server name and with a neutral one.
pub(super) async fn server_name(ip: IpAddr, host: &str, port: u16) -> Step {
    let f = if ip.is_ipv4() { Family::V4 } else { Family::V6 };
    let mut out = Vec::new();
    for name in [host, NEUTRAL] {
        let mut v = Vec::new();
        for _ in 0..4 {
            v.push(check(&tls_spec(&ip.to_string(), name, port), f).await);
        }
        out.push((name.to_string(), v));
    }
    name_report(ip, &out)
}

fn name_report(ip: IpAddr, tries: &[(String, Vec<CheckResult>)]) -> Step {
    let mut r = Step {
        title: s("Server name"),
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
}
