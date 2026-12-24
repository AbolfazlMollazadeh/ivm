//! What a tool measured, in plain words, and what it does not prove.

use crate::probes::percentile;
use crate::probes::trace::{self, Hop, Mtu};
use serde::{Deserialize, Serialize};
use std::net::IpAddr;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Verdict {
    Good,
    Warning,
    Bad,
    #[default]
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Report {
    pub verdict: Verdict,
    /// The result in one sentence.
    pub summary: String,
    /// Measured values: label and value.
    pub measured: Vec<(String, String)>,
    /// Values derived from them; not measurements.
    pub estimated: Vec<(String, String)>,
    pub head: Vec<String>,
    pub rows: Vec<Vec<String>>,
    /// What the values mean and what they do not prove.
    pub notes: Vec<String>,
    /// What could not be measured.
    pub missing: Vec<String>,
    /// Route: the routers that answered at each hop; empty: silent.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub path: Vec<Vec<String>>,
    /// Route: the destination itself answered at the last hop.
    pub reached: bool,
}

/// A report received from a node is shown as text and kept small.
pub(super) fn bounded(mut r: Report) -> Report {
    fn t(s: &mut String, max: usize) {
        *s = crate::redact::redact(s)
            .chars()
            .filter(|c| !c.is_control())
            .take(max)
            .collect();
    }
    fn list(v: &mut Vec<String>, n: usize, max: usize) {
        v.truncate(n);
        v.iter_mut().for_each(|x| t(x, max));
    }
    t(&mut r.summary, 400);
    for v in [&mut r.measured, &mut r.estimated] {
        v.truncate(12);
        for (a, b) in v {
            t(a, 80);
            t(b, 200);
        }
    }
    list(&mut r.head, 8, 60);
    r.rows.truncate(40);
    r.rows.iter_mut().for_each(|x| list(x, 8, 200));
    list(&mut r.notes, 8, 400);
    list(&mut r.missing, 8, 400);
    r.path.truncate(usize::from(trace::MAX_HOPS));
    for h in &mut r.path {
        h.truncate(8);
        h.retain(|a| a.parse::<IpAddr>().is_ok());
    }
    r
}

pub(super) fn refused(why: impl std::fmt::Display) -> Report {
    Report {
        summary: format!("Nothing was measured: {why}."),
        ..Report::default()
    }
}

fn s(x: impl Into<String>) -> String {
    x.into()
}

fn row(a: &str, b: impl Into<String>) -> (String, String) {
    (a.into(), b.into())
}

// ------------------------------------------------------------------- route

pub(super) async fn route(addr: IpAddr, rounds: u32) -> Report {
    let (kind, hops) = trace::trace(addr, rounds, trace::MAX_HOPS).await;
    route_report(addr, kind, &hops)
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
        path: hops
            .iter()
            .map(|h| h.addrs.iter().map(ToString::to_string).collect())
            .collect(),
        reached: hops.iter().any(|h| h.reached),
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

pub(super) async fn mtu(addr: IpAddr) -> Report {
    match trace::mtu(addr).await {
        Ok(m) => mtu_report(addr, &m),
        Err(why) => {
            let mut r = Report {
                summary: format!("The packet size cannot be measured: {why}."),
                measured: vec![row("Destination", addr.to_string())],
                ..Report::default()
            };
            if let Some(m) = trace::local_mtu(addr) {
                r.measured
                    .push(row("MTU of the source's interface", format!("{m} bytes")));
            }
            r.notes.push(s(
                "This says nothing about the path. Many servers and firewalls ignore ping. Try another destination behind the same path.",
            ));
            r.missing
                .push(s("An answer to ICMP echo from the destination"));
            r
        }
    }
}

fn mtu_report(addr: IpAddr, m: &Mtu) -> Report {
    let mut r = Report {
        measured: vec![
            row("Destination", addr.to_string()),
            row(
                "MTU of the source's interface",
                format!("{} bytes", m.local),
            ),
            row(
                "Largest packet on the path (path MTU)",
                format!("{} bytes", m.path),
            ),
            row("Method", "ICMP echo that must not be split (DF)"),
            row(
                "Limit reported by",
                match m.reported_by {
                    Some(ip) => ip.to_string(),
                    None if m.path < m.local => s("nobody"),
                    None => s("no limit found"),
                },
            ),
        ],
        ..Report::default()
    };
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
        r.notes.push(s(
            "Connections open but stall as soon as much data flows. Allow ICMP \"fragmentation needed\" and \"packet too big\" on the way, or lower the MTU or MSS of the tunnel.",
        ));
        r.notes.push(s(
            "A destination that ignores only large pings looks the same. Confirm with a large download.",
        ));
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
    r.notes.push(s(
        "Measured in one direction. The way back can carry another size.",
    ));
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
    fn a_missing_limit_message_is_a_problem_and_a_smaller_path_is_not() {
        let to: IpAddr = "192.0.2.9".parse().unwrap();
        let mut m = Mtu {
            local: 1500,
            path: 1500,
            reported_by: None,
            black_hole: false,
        };
        assert_eq!(mtu_report(to, &m).verdict, Verdict::Good);
        m.path = 1420;
        m.reported_by = Some("192.0.2.1".parse().unwrap());
        let r = mtu_report(to, &m);
        assert_eq!(r.verdict, Verdict::Warning);
        assert_eq!(r.estimated[0].1, "1380 bytes");
        m.reported_by = None;
        m.black_hole = true;
        assert_eq!(mtu_report(to, &m).verdict, Verdict::Bad);
    }

    #[test]
    fn a_report_of_a_node_is_bounded_and_checked() {
        let r = bounded(Report {
            summary: "a b ".repeat(3000),
            rows: vec![vec![s("a"); 50]; 500],
            path: vec![vec![s("192.0.2.1"), s("<script>")]; 90],
            ..Report::default()
        });
        assert_eq!(
            (r.summary.len(), r.rows.len(), r.rows[0].len()),
            (400, 40, 8)
        );
        assert_eq!(r.path.len(), usize::from(trace::MAX_HOPS));
        assert_eq!(r.path[0], ["192.0.2.1"]);
    }
}
