//! Diagnosis with confidence (M04) and capacity recommendations (M05).
//! Every conclusion carries its evidence, observation window, coverage and
//! a safe next check. Nothing here names an ISP, country or actor as a cause.

use crate::domain::UnixMillis;
use crate::targets::{Group, StoredResult, Target};
use rusqlite::{Connection, params};
use serde::Serialize;

// ------------------------------------------------------------- capacity

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Sustain {
    /// Every valid observation in the window crossed the threshold with
    /// enough coverage and observations.
    Sustained,
    /// Some observations crossed it: a temporary spike, not saturation.
    Spike,
    Normal,
    /// Too few observations or coverage below the minimum.
    InsufficientData,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Cmp {
    AtLeast(f64),
    AtMost(f64),
}

impl Cmp {
    pub(crate) fn hit(self, v: f64) -> bool {
        match self {
            Cmp::AtLeast(t) => v >= t,
            Cmp::AtMost(t) => v <= t,
        }
    }
    fn describe(self) -> String {
        match self {
            Cmp::AtLeast(t) => format!(">= {t}"),
            Cmp::AtMost(t) => format!("<= {t}"),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Assessment {
    pub state: Sustain,
    pub threshold: String,
    pub window_s: i64,
    pub observations: usize,
    pub coverage_pct: f64,
    pub min: Option<f64>,
    pub avg: Option<f64>,
    pub max: Option<f64>,
}

/// Minimum coverage (fraction of expected samples) and observations (N02).
pub const MIN_COVERAGE: f64 = 0.8;
pub const MIN_OBSERVATIONS: usize = 3;

/// Assess raw values (`None` = missing) covering `window_s` at `interval_s`.
pub fn assess(values: &[Option<f64>], window_s: i64, interval_s: i64, cmp: Cmp) -> Assessment {
    let valid: Vec<f64> = values.iter().flatten().copied().collect();
    let expected = (window_s / interval_s.max(1)).max(1) as f64;
    let coverage = (valid.len() as f64 / expected).min(1.0);
    let hits = valid.iter().filter(|v| cmp.hit(**v)).count();
    let state = if hits > 0 && hits < valid.len() {
        // Some values crossed and some did not: a spike, whatever the coverage.
        Sustain::Spike
    } else if valid.len() < MIN_OBSERVATIONS || coverage < MIN_COVERAGE {
        // Too little evidence to call anything sustained (or normal).
        Sustain::InsufficientData
    } else if hits == valid.len() {
        Sustain::Sustained
    } else if hits > 0 {
        Sustain::Spike
    } else {
        Sustain::Normal
    };
    Assessment {
        state,
        threshold: cmp.describe(),
        window_s,
        observations: valid.len(),
        coverage_pct: 100.0 * coverage,
        min: valid.iter().copied().reduce(f64::min),
        avg: (!valid.is_empty()).then(|| valid.iter().sum::<f64>() / valid.len() as f64),
        max: valid.iter().copied().reduce(f64::max),
    }
}

pub(crate) fn window_values(
    conn: &Connection,
    kind: &str,
    subject: &str,
    from: i64,
) -> rusqlite::Result<Vec<Option<f64>>> {
    let mut st = conn.prepare(
        "SELECT x.value FROM samples x JOIN series s ON s.id = x.series_id
         WHERE s.kind = ?1 AND s.subject = ?2 AND x.ts_ms >= ?3 ORDER BY x.ts_ms",
    )?;
    let v = st
        .query_map(params![kind, subject, from], |r| r.get(0))?
        .collect::<Result<Vec<Option<f64>>, _>>()?;
    Ok(v)
}

pub(crate) fn subjects(conn: &Connection, kind: &str) -> rusqlite::Result<Vec<String>> {
    let mut st = conn.prepare("SELECT subject FROM series WHERE kind = ?1 ORDER BY subject")?;
    let v = st
        .query_map([kind], |r| r.get(0))?
        .collect::<Result<Vec<String>, _>>()?;
    Ok(v)
}

#[derive(Debug, Clone, Serialize)]
pub struct Recommendation {
    pub id: &'static str,
    pub metric: String,
    pub subject: String,
    pub severity: &'static str,
    pub assessment: Assessment,
    pub finding: String,
    pub next_check: String,
}

struct CapRule {
    id: &'static str,
    kind: &'static str,
    cmp: Cmp,
    window_s: i64,
    finding: &'static str,
    next: &'static str,
}

const CAP_RULES: &[CapRule] = &[
    CapRule {
        id: "cpu_saturation",
        kind: "host.cpu.util",
        cmp: Cmp::AtLeast(90.0),
        window_s: 300,
        finding: "CPU utilization stayed at or above 90% for the whole window.",
        next: "Inspect busy processes (for example `top -o %CPU`) before resizing.",
    },
    CapRule {
        id: "cpu_steal",
        kind: "host.cpu.steal",
        cmp: Cmp::AtLeast(10.0),
        window_s: 600,
        finding: "CPU steal stayed at or above 10%: the hypervisor is not giving this VM its CPU time.",
        next: "Ask the provider about sustained CPU steal on this host.",
    },
    CapRule {
        id: "memory_pressure",
        kind: "host.mem.available_pct",
        cmp: Cmp::AtMost(10.0),
        window_s: 300,
        finding: "Available memory stayed at or below 10% of total.",
        next: "Inspect memory use (for example `ps aux --sort=-rss | head`) and check swap activity.",
    },
    CapRule {
        id: "disk_full",
        kind: "host.fs.used_pct",
        cmp: Cmp::AtLeast(90.0),
        window_s: 600,
        finding: "Filesystem usage stayed at or above 90%.",
        next: "Review disk growth (for example `du -xh --max-depth=1` on this mount); IVM never deletes files.",
    },
    CapRule {
        id: "io_pressure",
        kind: "host.psi.io_some",
        cmp: Cmp::AtLeast(20.0),
        window_s: 300,
        finding: "Tasks waited on I/O at least 20% of the time (PSI).",
        next: "Correlate with disk throughput and available space; check which processes write most (`iotop` if installed).",
    },
];

/// Capacity recommendations from raw samples (M05). Only sustained
/// conditions produce a recommendation; spikes are reported as such.
pub fn capacity(
    conn: &Connection,
    now: UnixMillis,
    interval_s: i64,
) -> rusqlite::Result<Vec<Recommendation>> {
    let mut out = Vec::new();
    for rule in CAP_RULES {
        for subject in subjects(conn, rule.kind)? {
            if rule.kind == "host.cpu.util" && subject != "cpu" {
                continue; // per-core values are context, the total decides
            }
            let vals = window_values(conn, rule.kind, &subject, now.0 - rule.window_s * 1000)?;
            let a = assess(&vals, rule.window_s, interval_s, rule.cmp);
            let (severity, finding) = match a.state {
                Sustain::Sustained => ("warning", rule.finding.to_string()),
                Sustain::Spike => (
                    "info",
                    format!(
                        "Temporary spike only: {} of {} observations crossed {}; not sustained.",
                        vals.iter().flatten().filter(|v| rule.cmp.hit(**v)).count(),
                        a.observations,
                        a.threshold
                    ),
                ),
                _ => continue,
            };
            out.push(Recommendation {
                id: rule.id,
                metric: rule.kind.into(),
                subject,
                severity,
                assessment: a,
                finding,
                next_check: if severity == "warning" {
                    rule.next.into()
                } else {
                    "Keep watching; no action needed for a short spike.".into()
                },
            });
        }
    }
    Ok(out)
}

// ------------------------------------------------------------- diagnosis

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Confidence {
    Low,
    Medium,
    High,
}

#[derive(Debug, Clone, Serialize)]
pub struct Finding {
    pub id: &'static str,
    pub confidence: Confidence,
    pub summary: String,
    pub facts: Vec<String>,
    pub alternatives: Vec<String>,
    pub next_check: String,
    pub window: String,
}

/// Latest result of one target and family, with freshness.
#[derive(Debug, Clone)]
pub struct Observed<'a> {
    pub target: &'a Target,
    pub result: &'a StoredResult,
    pub fresh: bool,
}

fn label(o: &Observed<'_>) -> String {
    format!(
        "{} ({} {}, {})",
        o.target.name,
        o.target.protocol.as_str(),
        o.result.family,
        o.target.group.as_str()
    )
}

/// Apply the M04 rules to the latest fresh results. `host_pressure` is true
/// when a sustained capacity condition is active on the observer.
pub fn diagnose(observed: &[Observed<'_>], host_pressure: bool, window: &str) -> Vec<Finding> {
    let fresh: Vec<&Observed<'_>> = observed
        .iter()
        .filter(|o| o.fresh && o.result.outcome != "unknown")
        .collect();
    let ok = |o: &&&Observed<'_>| o.result.outcome == "ok";
    let failed = |o: &&&Observed<'_>| o.result.outcome == "failed";
    let mut out = Vec::new();

    // ICMP fails, a service on the same host answers.
    for icmp in fresh.iter().filter(|o| {
        o.target.protocol == crate::probes::Protocol::Icmp && o.result.outcome == "failed"
    }) {
        if let Some(svc) = fresh.iter().find(|o| {
            o.target.host == icmp.target.host
                && o.target.protocol != crate::probes::Protocol::Icmp
                && o.result.outcome == "ok"
        }) {
            out.push(Finding {
                id: "icmp_filtered_service_up",
                confidence: Confidence::Medium,
                summary: format!(
                    "{} does not answer ICMP, but its service answered.",
                    icmp.target.host
                ),
                facts: vec![
                    format!("{}: no ICMP replies", label(icmp)),
                    format!("{}: ok", label(svc)),
                ],
                alternatives: vec![
                    "The destination or a network on the path may drop ICMP by policy.".into(),
                ],
                next_check:
                    "Check the target's ICMP policy; rely on the service check for availability."
                        .into(),
                window: window.into(),
            });
        }
    }
    // DNS fails while an independent service check answers.
    let dns_failed: Vec<_> = fresh
        .iter()
        .filter(|o| o.target.protocol == crate::probes::Protocol::Dns)
        .filter(failed)
        .collect();
    let independent_ok: Vec<_> = fresh
        .iter()
        .filter(|o| {
            o.target.protocol != crate::probes::Protocol::Dns
                && o.target.host.parse::<std::net::IpAddr>().is_ok()
        })
        .filter(ok)
        .collect();
    if !dns_failed.is_empty() && !independent_ok.is_empty() {
        out.push(Finding {
            id: "dns_path",
            confidence: if independent_ok.len() >= 2 { Confidence::Medium } else { Confidence::Low },
            summary: "DNS checks fail while a service reached by IP address still answers.".into(),
            facts: dns_failed.iter().map(|o| format!("{}: {}", label(o), o.result.reason.clone().unwrap_or_default())).chain(independent_ok.iter().map(|o| format!("{}: ok", label(o)))).collect(),
            alternatives: vec!["The queried name may be misconfigured at its authoritative servers.".into()],
            next_check: "Investigate the resolver or the DNS path (compare another resolver with a DNS target `name@resolver`).".into(),
            window: window.into(),
        });
    }
    // TCP works but TLS validation fails.
    for t in fresh
        .iter()
        .filter(|o| o.result.stage == "tls" && o.result.outcome == "failed")
    {
        out.push(Finding {
            id: "tls_validation",
            confidence: Confidence::High,
            summary: format!(
                "{} accepts TCP connections but its certificate failed validation ({}).",
                t.target.name,
                t.result.reason.clone().unwrap_or_default()
            ),
            facts: vec![format!(
                "{}: failed at TLS, {}",
                label(t),
                t.result.detail.clone().unwrap_or_default()
            )],
            alternatives: vec![
                "The observer's clock may be wrong.".into(),
                "A middlebox may be intercepting TLS.".into(),
            ],
            next_check:
                "Inspect the observer's time, the requested hostname and the certificate chain."
                    .into(),
            window: window.into(),
        });
    }
    // Several international targets fail while domestic controls answer.
    let intl_failed: Vec<_> = fresh
        .iter()
        .filter(|o| o.target.group == Group::International)
        .filter(failed)
        .collect();
    let domestic_ok: Vec<_> = fresh
        .iter()
        .filter(|o| o.target.group == Group::Domestic)
        .filter(ok)
        .collect();
    if intl_failed.len() >= 2 && !domestic_ok.is_empty() {
        let mut protocols: Vec<&str> = intl_failed
            .iter()
            .map(|o| o.target.protocol.as_str())
            .collect();
        protocols.sort_unstable();
        protocols.dedup();
        let mut hosts: Vec<&str> = intl_failed.iter().map(|o| o.target.host.as_str()).collect();
        hosts.sort_unstable();
        hosts.dedup();
        let confidence = if hosts.len() >= 3 && protocols.len() >= 2 && domestic_ok.len() >= 2 {
            Confidence::Medium
        } else {
            Confidence::Low
        };
        out.push(Finding {
            id: "path_degradation",
            confidence,
            summary: "Several international targets fail while domestic controls still respond: possible path-specific degradation.".into(),
            facts: intl_failed.iter().map(|o| format!("{}: {}", label(o), o.result.reason.clone().unwrap_or_default())).chain(domestic_ok.iter().map(|o| format!("{}: ok", label(o)))).collect(),
            alternatives: vec![
                "The failing targets may share a provider or be down themselves.".into(),
                "Results come from one observation point; other networks may differ.".into(),
            ],
            next_check: "Check routes and upstream, and compare other sites and protocols. A single observer cannot establish the cause.".into(),
            window: window.into(),
        });
    }
    // Everything fails.
    if fresh.len() >= 2 && fresh.iter().all(|o| o.result.outcome == "failed") {
        out.push(Finding {
            id: if host_pressure {
                "observer_saturated"
            } else {
                "observer_isolated"
            },
            confidence: Confidence::Low,
            summary: if host_pressure {
                "All targets fail while the observer is under sustained pressure.".into()
            } else {
                "All targets fail from this observer.".into()
            },
            facts: fresh
                .iter()
                .map(|o| {
                    format!(
                        "{}: {}",
                        label(o),
                        o.result.reason.clone().unwrap_or_default()
                    )
                })
                .collect(),
            alternatives: vec!["The observer's own uplink may be down.".into()],
            next_check: if host_pressure {
                "Check local saturation (CPU, memory, I/O) and the observer itself.".into()
            } else {
                "Check the observer's network connection and default route.".into()
            },
            window: window.into(),
        });
    }
    out
}

/// Statement shown whenever no independent outside observer exists (S04).
pub const INBOUND_NOTE: &str = "Inbound visibility unavailable: IVM observes only from this server. Reachability from outside needs an independent observer.";

#[cfg(test)]
mod tests {
    use super::*;
    use crate::probes::Protocol;
    use crate::targets::Families;

    #[test]
    fn spike_is_not_sustained() {
        let w = 300;
        let full: Vec<Option<f64>> = (0..30).map(|_| Some(95.0)).collect();
        assert_eq!(
            assess(&full, w, 10, Cmp::AtLeast(90.0)).state,
            Sustain::Sustained
        );
        let mut spike = vec![Some(20.0); 30];
        spike[10] = Some(99.0);
        spike[11] = Some(99.0);
        assert_eq!(
            assess(&spike, w, 10, Cmp::AtLeast(90.0)).state,
            Sustain::Spike
        );
        // Coverage below 80% can never be sustained.
        let sparse: Vec<Option<f64>> = (0..20).map(|_| Some(95.0)).collect();
        assert_eq!(
            assess(&sparse, w, 10, Cmp::AtLeast(90.0)).state,
            Sustain::InsufficientData
        );
        let gaps: Vec<Option<f64>> = (0..30)
            .map(|i| if i % 2 == 0 { None } else { Some(95.0) })
            .collect();
        let a = assess(&gaps, w, 10, Cmp::AtLeast(90.0));
        assert_eq!(a.state, Sustain::InsufficientData);
        assert!((a.coverage_pct - 50.0).abs() < 1e-9);
        assert_eq!(
            assess(&[], w, 10, Cmp::AtLeast(90.0)).state,
            Sustain::InsufficientData
        );
        assert_eq!(
            assess(&vec![Some(50.0); 30], w, 10, Cmp::AtMost(10.0)).state,
            Sustain::Normal
        );
    }

    fn target(id: i64, name: &str, group: Group, protocol: Protocol, host: &str) -> Target {
        Target {
            id,
            name: name.into(),
            group,
            protocol,
            host: host.into(),
            port: Some(443),
            path: None,
            expect: None,
            families: Families::V4,
            interval_s: 60,
            timeout_ms: 2000,
            enabled: true,
            agent_id: None,
            options: Default::default(),
        }
    }

    fn res(outcome: &str, stage: &str, reason: Option<&str>) -> StoredResult {
        StoredResult {
            family: "v4".into(),
            slot_start_ms: 0,
            ts_ms: 0,
            outcome: outcome.into(),
            stage: stage.into(),
            reason: reason.map(Into::into),
            latency_ms: None,
            rtt_avg_ms: None,
            jitter_ms: None,
            sent: None,
            received: None,
            detail: None,
            facts: None,
        }
    }

    #[test]
    fn rules_and_confidence() {
        let t = [
            target(
                1,
                "Intl A",
                Group::International,
                Protocol::Https,
                "a.example",
            ),
            target(
                2,
                "Intl B",
                Group::International,
                Protocol::Tcp,
                "198.51.100.2",
            ),
            target(
                3,
                "Home control",
                Group::Domestic,
                Protocol::Https,
                "c.example",
            ),
            target(
                4,
                "Intl A ping",
                Group::International,
                Protocol::Icmp,
                "a.example",
            ),
            target(5, "Bad cert", Group::Custom, Protocol::Https, "d.example"),
        ];
        let r = [
            res("failed", "connect", Some("timeout")),
            res("failed", "connect", Some("timeout")),
            res("ok", "response", None),
            res("failed", "icmp", Some("no_replies")),
            res("failed", "tls", Some("cert_expired")),
        ];
        let obs: Vec<Observed<'_>> = t
            .iter()
            .zip(r.iter())
            .map(|(target, result)| Observed {
                target,
                result,
                fresh: true,
            })
            .collect();
        let f = diagnose(&obs, false, "last 5 minutes");
        let ids: Vec<&str> = f.iter().map(|x| x.id).collect();
        assert!(ids.contains(&"path_degradation"), "{ids:?}");
        assert!(ids.contains(&"tls_validation"));
        // Two failing international targets, one domestic control: low.
        assert_eq!(
            f.iter()
                .find(|x| x.id == "path_degradation")
                .unwrap()
                .confidence,
            Confidence::Low
        );
        // No ISP or country is ever named as a cause.
        for x in &f {
            let all = format!("{} {}", x.summary, x.next_check).to_lowercase();
            assert!(
                !all.contains("isp") && !all.contains("filtering") && !all.contains("iran"),
                "{all}"
            );
        }
        // Stale results are ignored entirely.
        let stale: Vec<Observed<'_>> = obs
            .iter()
            .map(|o| Observed {
                fresh: false,
                ..o.clone()
            })
            .collect();
        assert!(diagnose(&stale, false, "w").is_empty());
    }

    #[test]
    fn icmp_policy_and_all_fail() {
        let t = [
            target(1, "Svc", Group::Custom, Protocol::Https, "e.example"),
            target(2, "Svc ping", Group::Custom, Protocol::Icmp, "e.example"),
        ];
        let r = [
            res("ok", "response", None),
            res("failed", "icmp", Some("no_replies")),
        ];
        let obs: Vec<Observed<'_>> = t
            .iter()
            .zip(r.iter())
            .map(|(target, result)| Observed {
                target,
                result,
                fresh: true,
            })
            .collect();
        assert_eq!(diagnose(&obs, false, "w")[0].id, "icmp_filtered_service_up");
        let r2 = [
            res("failed", "connect", Some("timeout")),
            res("failed", "icmp", Some("no_replies")),
        ];
        let obs: Vec<Observed<'_>> = t
            .iter()
            .zip(r2.iter())
            .map(|(target, result)| Observed {
                target,
                result,
                fresh: true,
            })
            .collect();
        assert!(
            diagnose(&obs, true, "w")
                .iter()
                .any(|f| f.id == "observer_saturated")
        );
    }
}
