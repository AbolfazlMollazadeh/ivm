//! Diagnosis of one monitor, on the server that measures it.

use super::run::{self, Names, Path};
use super::{Report, Step, Verdict};
use crate::autopsy::{self, Confidence};
use crate::probes::{CheckOutcome, CheckResult, Family, Protocol, TargetSpec, check, trace};
use std::net::IpAddr;
use std::time::Duration;

/// Repetitions of the check. An ICMP check already sends ten packets.
fn tries(p: Protocol) -> usize {
    if p == Protocol::Icmp { 1 } else { 3 }
}

fn plain(r: &CheckResult) -> String {
    r.reason.unwrap_or("no reason given").replace('_', " ")
}

/// The same reason for a reader who does not know protocols.
fn words(r: &CheckResult) -> String {
    match r.reason.unwrap_or("") {
        "refused" => "the connection is refused",
        "timeout" | "no_response" | "no_replies" | "quic_no_answer" => "no answer in time",
        "reset" => "the connection is cut off",
        "unreachable" | "host_unreachable" | "network_unreachable" => {
            "there is no way to the destination"
        }
        "dns_failure" | "nxdomain" | "no_answer" => "the name is not found",
        "dns_timeout" | "servfail" => "the DNS server gives no answer for the name",
        "tls_timeout" | "tls_handshake_failed" => "no secure connection comes about",
        "cert_untrusted" => "the certificate is not trusted",
        "cert_expired" => "the certificate has expired",
        "cert_not_yet_valid" => "the certificate is not valid yet",
        "cert_name_mismatch" => "the certificate belongs to another name",
        "unexpected_status" => "the website gives an unexpected answer",
        "marker_missing" => "the expected text is missing",
        _ => return plain(r),
    }
    .into()
}

/// Whether a failure can lie on the way to the destination.
fn on_the_way(code: &str) -> bool {
    matches!(
        code,
        "no_packets" | "no_route" | "connection_cut" | "tls_silent" | "app_slow" | "quic_blocked"
    )
}

/// Repeat the check, find the first failing layer, and measure only what can
/// explain it. `both`: the monitor uses IPv4 and IPv6.
pub async fn monitor(spec: &TargetSpec, f: Family, both: bool, trouble: Option<&str>) -> Report {
    let host = spec.host.split('@').next().unwrap_or(&spec.host);
    let mut rep = Report::default();
    if !crate::targets::host_ok(&spec.host) {
        rep.problem = "This destination is not valid, so nothing was measured.".into();
        return rep;
    }
    let n = tries(spec.protocol);
    let mut all = Vec::new();
    for i in 0..n {
        if i > 0 {
            tokio::time::sleep(Duration::from_millis(400)).await;
        }
        all.push(check(spec, f).await);
    }
    let failed: Vec<&CheckResult> = all
        .iter()
        .filter(|r| r.outcome == CheckOutcome::Failed)
        .collect();
    let port = spec.port.or(spec.protocol.default_port());
    let is_name = host.parse::<IpAddr>().is_err();
    if let Some(u) = all.iter().find(|r| r.outcome == CheckOutcome::Unknown) {
        rep.problem =
            "This server cannot make the check, so nothing is known about the destination.".into();
        autopsy::set(&mut rep.explanation, "unknown", Confidence::Low);
        rep.explanation.evidence.push(plain(u));
        return rep;
    }
    let Some(last) = failed.last() else {
        healthy(&mut rep, spec, f, &all, trouble).await;
        return rep;
    };

    rep.verdict = if failed.len() == n {
        Verdict::Bad
    } else {
        Verdict::Warning
    };
    rep.problem = if failed.len() == n {
        format!("The check fails: {}.", words(last))
    } else {
        format!("{} of {n} checks fail: {}.", failed.len(), words(last))
    };
    let e = &mut rep.explanation;
    let tcp = last.facts.iter().find(|x| x.0 == "tcp_answers");
    let (code, conf) = autopsy::why(
        last.stage,
        last.reason.unwrap_or(""),
        tcp.map(|x| x.1 > 0.0),
    );
    autopsy::set(e, code, conf);
    e.layers = autopsy::layers(
        spec.protocol,
        host,
        "failed",
        last.stage,
        last.reason.unwrap_or(""),
    );
    e.evidence.push(match &last.detail {
        Some(d) => format!("Failed at {}: {} ({d})", last.stage, plain(last)),
        None => format!("Failed at {}: {}", last.stage, plain(last)),
    });
    if let Some(t) = tcp {
        e.evidence.push(if t.1 > 0.0 {
            "TCP on the same port is accepted".into()
        } else {
            "TCP on the same port is not accepted either".into()
        });
    }

    // The other IP version tells a broken route or record from a broken server.
    if both && on_the_way(code) {
        let other = if f == Family::V4 {
            Family::V6
        } else {
            Family::V4
        };
        let r = check(spec, other).await;
        let name = |f| if f == Family::V4 { "IPv4" } else { "IPv6" };
        match r.outcome {
            CheckOutcome::Ok => {
                e.evidence
                    .push(format!("{} works, only {} fails", name(other), name(f)));
                autopsy::set(e, "one_family", Confidence::High);
            }
            CheckOutcome::Failed => e.evidence.push(format!("{} fails too", name(other))),
            CheckOutcome::Unknown => {}
        }
    }

    if is_name && matches!(code, "name_resolution" | "name_missing" | "dns_server") {
        let (step, names) = run::dns(host, f, None).await;
        rep.add(step);
        let e = &mut rep.explanation;
        match names {
            Names::HereFails => autopsy::set(e, "resolver_here", Confidence::High),
            Names::Missing => autopsy::set(e, "name_missing", Confidence::High),
            _ => {}
        }
        return rep;
    }
    if !on_the_way(code) && code != "tls_refused" {
        // The service itself answered: the path is not the problem.
        return rep;
    }
    let Ok(ip) = trace::address(host, f).await else {
        return rep;
    };
    if matches!(code, "tls_silent" | "connection_cut" | "tls_refused") && port.is_some() {
        let name = spec.options.sni.as_deref().unwrap_or(host);
        if name.parse::<IpAddr>().is_err() && spec.protocol != Protocol::Quic {
            let step = run::server_name(ip, name, port.unwrap_or(443)).await;
            let blamed = step.verdict == Verdict::Bad && !step.missing.is_empty();
            rep.add(step);
            if blamed {
                autopsy::set(&mut rep.explanation, "name_interrupted", Confidence::Medium);
                return rep;
            }
        }
    }
    let (step, path) = run::route(ip, 6).await;
    rep.add(step);
    let e = &mut rep.explanation;
    match path {
        Path::Refused => autopsy::set(e, "no_route", Confidence::High),
        // ICMP itself was the check: then the path is all there is.
        Path::Open(loss)
            if code == "no_packets" && spec.protocol != Protocol::Icmp && loss < 50.0 =>
        {
            autopsy::set(e, "port_filtered", Confidence::Medium);
        }
        _ => {}
    }
    if matches!(path, Path::Open(_))
        && matches!(
            code,
            "tls_silent" | "connection_cut" | "app_slow" | "quic_blocked"
        )
    {
        size(&mut rep, ip).await;
    }
    rep
}

/// Packet size on the path; a black hole explains stalling connections.
async fn size(rep: &mut Report, ip: IpAddr) {
    let (step, hole) = run::mtu(ip).await;
    if step.verdict == Verdict::Unknown {
        return;
    }
    rep.add(step);
    if hole {
        autopsy::set(&mut rep.explanation, "packet_size", Confidence::Medium);
    }
}

/// The checks succeed: explain a known quality problem, or say that all is
/// well now.
async fn healthy(
    rep: &mut Report,
    spec: &TargetSpec,
    f: Family,
    all: &[CheckResult],
    trouble: Option<&str>,
) {
    let host = spec.host.split('@').next().unwrap_or(&spec.host);
    let e = &mut rep.explanation;
    e.layers = autopsy::layers(spec.protocol, host, "ok", "", "");
    let ms: Vec<f64> = all
        .iter()
        .filter_map(|r| r.rtt_avg_ms.or(r.latency_ms))
        .collect();
    let avg = ms.iter().sum::<f64>() / ms.len().max(1) as f64;
    let (sent, got) = all.iter().fold((0, 0), |a, r| {
        (a.0 + r.sent.unwrap_or(0), a.1 + r.received.unwrap_or(0))
    });
    let lossy = sent >= 5 && got * 10 <= sent * 9;
    e.evidence.push(format!(
        "{} of {} checks succeed now, {avg:.0} ms on average",
        all.len(),
        all.len()
    ));
    if lossy {
        e.evidence
            .push(format!("{got} of {sent} packets are answered"));
    }
    if !lossy && trouble.is_none() {
        rep.verdict = Verdict::Good;
        rep.problem = "The check succeeds now.".into();
        return;
    }
    let slow = trouble == Some("latency") && !lossy;
    let path = match trace::address(host, f).await {
        Ok(ip) => {
            let (step, path) = run::route(ip, 10).await;
            rep.add(step);
            Some(path)
        }
        Err(_) => None,
    };
    let loss_now = lossy || matches!(path, Some(Path::Open(l)) if l >= 10.0);
    if !loss_now && !slow {
        rep.verdict = Verdict::Good;
        rep.problem = "No loss can be measured now.".into();
        return;
    }
    rep.verdict = Verdict::Warning;
    rep.problem = if loss_now {
        "Packets to this destination get lost.".into()
    } else {
        "The destination answers slower than usual.".into()
    };
    let code = if loss_now {
        "loss_single"
    } else {
        "delay_single"
    };
    autopsy::set(&mut rep.explanation, code, Confidence::Medium);
}

impl Step {
    /// Replace addresses that the interface does not show elsewhere.
    pub(super) fn hide(mut self, what: &[&str]) -> Self {
        let f = |s: &mut String| {
            for w in what.iter().filter(|w| !w.is_empty()) {
                *s = s.replace(w, "VPN server");
            }
        };
        f(&mut self.summary);
        self.measured.iter_mut().for_each(|m| f(&mut m.1));
        self.rows.iter_mut().flatten().for_each(f);
        self.notes.iter_mut().for_each(f);
        self
    }
}
