//! Rule evaluation (N02) over stored evidence. Open and recover thresholds
//! differ (hysteresis); insufficient coverage or observations is unknown.

use rusqlite::{Connection, params};
use serde::{Deserialize, Serialize};

use super::{Evidence, Signal, Verdict};
use crate::analysis::{Cmp, Sustain, assess, subjects, window_values};

/// Operator-adjustable profile (defaults from N02's proposed examples).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Profile {
    pub cpu_open_pct: f64,
    pub cpu_recover_pct: f64,
    pub mem_open_available_pct: f64,
    pub mem_recover_available_pct: f64,
    pub disk_open_pct: f64,
    pub disk_recover_pct: f64,
    pub io_open_pct: f64,
    pub loss_open_pct: f64,
    pub loss_recover_pct: f64,
    pub check_failures_to_open: usize,
    pub check_successes_to_recover: usize,
    pub panel_failures_to_open: usize,
    pub config_failures_to_open: usize,
}

impl Default for Profile {
    fn default() -> Self {
        Self {
            cpu_open_pct: 90.0,
            cpu_recover_pct: 75.0,
            mem_open_available_pct: 10.0,
            mem_recover_available_pct: 15.0,
            disk_open_pct: 90.0,
            disk_recover_pct: 85.0,
            io_open_pct: 20.0,
            loss_open_pct: 10.0,
            loss_recover_pct: 3.0,
            check_failures_to_open: 3,
            check_successes_to_recover: 2,
            panel_failures_to_open: 3,
            config_failures_to_open: 3,
        }
    }
}

impl Profile {
    pub fn validate(&self) -> Result<(), String> {
        let pct = |v: f64| (0.0..=100.0).contains(&v);
        if ![
            self.cpu_open_pct,
            self.cpu_recover_pct,
            self.mem_open_available_pct,
            self.mem_recover_available_pct,
            self.disk_open_pct,
            self.disk_recover_pct,
            self.io_open_pct,
            self.loss_open_pct,
            self.loss_recover_pct,
        ]
        .into_iter()
        .all(pct)
        {
            return Err("percentages must be between 0 and 100".into());
        }
        if self.cpu_recover_pct >= self.cpu_open_pct
            || self.disk_recover_pct >= self.disk_open_pct
            || self.loss_recover_pct >= self.loss_open_pct
        {
            return Err("recovery thresholds must be below opening thresholds".into());
        }
        if self.mem_recover_available_pct <= self.mem_open_available_pct {
            return Err("memory recovery must require more available memory than opening".into());
        }
        for n in [
            self.check_failures_to_open,
            self.check_successes_to_recover,
            self.panel_failures_to_open,
            self.config_failures_to_open,
        ] {
            if !(1..=20).contains(&n) {
                return Err("counts must be between 1 and 20".into());
            }
        }
        Ok(())
    }
}

pub const SETTING_PROFILE: &str = "alert_profile";

/// slot, outcome, reason, sent, received
type CheckRow = (i64, String, Option<String>, Option<i64>, Option<i64>);

fn evidence(a: &crate::analysis::Assessment, unit: &str, detail: String, next: &str) -> Evidence {
    Evidence {
        value: a.avg.map(|v| (v * 10.0).round() / 10.0),
        unit: unit.into(),
        threshold: a.threshold.clone(),
        window_s: a.window_s,
        observations: a.observations,
        coverage_pct: Some((a.coverage_pct * 10.0).round() / 10.0),
        detail,
        next_check: next.into(),
    }
}

#[allow(clippy::too_many_arguments)]
fn host_rule(
    c: &Connection,
    out: &mut Vec<Signal>,
    observer: &str,
    now: i64,
    interval_s: i64,
    rule: &'static str,
    kind: &str,
    open: (Cmp, i64),
    recover: (Cmp, i64),
    unit: &str,
    label: &dyn Fn(&str) -> String,
    next: &str,
) -> rusqlite::Result<()> {
    for subject in subjects(c, kind)? {
        if kind == "host.cpu.util" && subject != "cpu" {
            continue;
        }
        let o = assess(
            &window_values(c, kind, &subject, now - open.1 * 1000)?,
            open.1,
            interval_s,
            open.0,
        );
        let r = assess(
            &window_values(c, kind, &subject, now - recover.1 * 1000)?,
            recover.1,
            interval_s,
            recover.0,
        );
        let verdict = if o.state == Sustain::Sustained {
            Verdict::Bad(evidence(
                &o,
                unit,
                format!(
                    "{} of {} observations crossed {}",
                    o.observations, o.observations, o.threshold
                ),
                next,
            ))
        } else if r.state == Sustain::Sustained {
            Verdict::Good(evidence(&r, unit, String::new(), ""))
        } else {
            Verdict::Unknown
        };
        out.push(Signal {
            key: format!("{rule}:{observer}:{subject}"),
            rule,
            resource: label(&subject),
            severity: "warning",
            verdict,
        });
    }
    Ok(())
}

/// Consecutive-run verdict over newest-first outcomes (`Some(true)` = good,
/// `Some(false)` = bad, `None` = unknown/missed, which breaks a run).
pub fn run_verdict(newest_first: &[Option<bool>], bad_n: usize, good_n: usize) -> Option<bool> {
    if newest_first.len() >= bad_n && newest_first[..bad_n].iter().all(|x| *x == Some(false)) {
        return Some(false);
    }
    if newest_first.len() >= good_n && newest_first[..good_n].iter().all(|x| *x == Some(true)) {
        return Some(true);
    }
    None
}

fn simple(detail: String, next: &str, observations: usize) -> Evidence {
    Evidence {
        value: None,
        unit: String::new(),
        threshold: String::new(),
        window_s: 0,
        observations,
        coverage_pct: None,
        detail,
        next_check: next.into(),
    }
}

/// Evaluate every rule. `cert` is the installed web certificate (not-before,
/// not-after) when the web panel is enabled.
pub fn evaluate(
    c: &Connection,
    observer: &str,
    now: i64,
    interval_s: i64,
    p: &Profile,
    cert: Option<(i64, i64)>,
) -> rusqlite::Result<Vec<Signal>> {
    let mut out = Vec::new();
    host_rule(
        c,
        &mut out,
        observer,
        now,
        interval_s,
        "host_cpu",
        "host.cpu.util",
        (Cmp::AtLeast(p.cpu_open_pct), 300),
        (Cmp::AtMost(p.cpu_recover_pct), 180),
        "%",
        &|_| "CPU".into(),
        "Inspect busy processes (top -o %CPU) before resizing.",
    )?;
    host_rule(
        c,
        &mut out,
        observer,
        now,
        interval_s,
        "host_memory",
        "host.mem.available_pct",
        (Cmp::AtMost(p.mem_open_available_pct), 300),
        (Cmp::AtLeast(p.mem_recover_available_pct), 180),
        "% available",
        &|_| "Memory".into(),
        "Inspect memory use (ps aux --sort=-rss | head) and swap activity.",
    )?;
    host_rule(
        c,
        &mut out,
        observer,
        now,
        interval_s,
        "host_disk",
        "host.fs.used_pct",
        (Cmp::AtLeast(p.disk_open_pct), 600),
        (Cmp::AtMost(p.disk_recover_pct), 300),
        "% used",
        &|s| format!("Disk {s}"),
        "Review disk growth (du -xh --max-depth=1); IVM never deletes files.",
    )?;
    host_rule(
        c,
        &mut out,
        observer,
        now,
        interval_s,
        "host_io",
        "host.psi.io_some",
        (Cmp::AtLeast(p.io_open_pct), 300),
        (Cmp::AtMost(p.io_open_pct / 2.0), 300),
        "% waiting",
        &|_| "Disk I/O".into(),
        "Check which processes write most and the disk's health.",
    )?;

    // Target checks: consecutive eligible outcomes per target and family; a
    // missed slot (gap larger than 1.5 intervals) breaks the run.
    for t in crate::targets::list(c)
        .map_err(|e| rusqlite::Error::InvalidParameterName(e.to_string()))?
        .into_iter()
        .filter(|t| t.enabled)
    {
        // Results of a destination that was edited away say nothing here.
        let since = crate::targets::measured_from(c, t.id)
            .map_err(|e| rusqlite::Error::InvalidParameterName(e.to_string()))?;
        for fam in ["v4", "v6"] {
            let rows: Vec<CheckRow> = {
                let mut st = c.prepare(
                    "SELECT slot_start_ms, outcome, reason, sent, received FROM check_results WHERE target_id = ?1 AND family = ?2 AND ts_ms >= ?3 ORDER BY slot_start_ms DESC LIMIT 20",
                )?;
                st.query_map(params![t.id, fam, since], |r| {
                    Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
                })?
                .collect::<Result<_, _>>()?
            };
            if rows.is_empty() {
                continue;
            }
            let step = i64::from(t.interval_s) * 1000;
            let mut seq = Vec::new();
            // The newest result must belong to the current or previous slot;
            // older means collection stopped (unknown, never "recovered").
            if now - rows[0].0 > step * 2 + i64::from(t.timeout_ms) {
                seq.push(None);
            }
            let mut prev = rows[0].0 + step;
            for r in &rows {
                if prev - r.0 > step * 3 / 2 {
                    seq.push(None); // missed slot
                }
                seq.push(match r.1.as_str() {
                    "ok" => Some(true),
                    "failed" => Some(false),
                    _ => None,
                });
                prev = r.0;
            }
            let label = format!("{} ({})", t.name, if fam == "v4" { "IPv4" } else { "IPv6" });
            let verdict =
                match run_verdict(&seq, p.check_failures_to_open, p.check_successes_to_recover) {
                    Some(false) => Verdict::Bad(simple(
                        format!(
                            "{} consecutive failed checks; last reason: {}",
                            p.check_failures_to_open,
                            rows[0].2.clone().unwrap_or_else(|| "unknown".into())
                        ),
                        "Compare with another target and check the path from this server.",
                        rows.len(),
                    )),
                    Some(true) => Verdict::Good(simple(
                        format!(
                            "{} consecutive successful checks",
                            p.check_successes_to_recover
                        ),
                        "",
                        rows.len(),
                    )),
                    None => Verdict::Unknown,
                };
            out.push(Signal {
                key: format!("check:{observer}:{}:{fam}", t.id),
                rule: "check_failure",
                resource: label.clone(),
                severity: "critical",
                verdict,
            });

            // ICMP loss over the last 5 minutes (>= 30 sent packets).
            if t.protocol.as_str() == "icmp" {
                let (sent, recv): (i64, i64) = rows
                    .iter()
                    .filter(|r| now - r.0 <= 300_000)
                    .fold((0, 0), |a, r| {
                        (a.0 + r.3.unwrap_or(0), a.1 + r.4.unwrap_or(0))
                    });
                let verdict = if sent < 30 {
                    Verdict::Unknown
                } else {
                    let loss = (sent - recv) as f64 * 100.0 / sent as f64;
                    let e = Evidence {
                        value: Some((loss * 10.0).round() / 10.0),
                        unit: "% loss".into(),
                        threshold: format!(">= {}%", p.loss_open_pct),
                        window_s: 300,
                        observations: sent as usize,
                        coverage_pct: None,
                        detail: format!("{} of {sent} probes lost", sent - recv),
                        next_check:
                            "Check the target's ICMP policy and compare with other targets.".into(),
                    };
                    if loss >= p.loss_open_pct {
                        Verdict::Bad(e)
                    } else if loss < p.loss_recover_pct {
                        Verdict::Good(e)
                    } else {
                        Verdict::Unknown
                    }
                };
                out.push(Signal {
                    key: format!("loss:{observer}:{}:{fam}", t.id),
                    rule: "packet_loss",
                    resource: label,
                    severity: "warning",
                    verdict,
                });
            }
        }
    }

    // Panels.
    for pn in crate::panels::list(c)?.into_iter().filter(|x| x.enabled) {
        let reads = crate::panels::recent_reads(c, pn.id, 10)?;
        let seq: Vec<Option<bool>> = reads.iter().rev().map(|r| Some(r.ok)).collect();
        let verdict = match run_verdict(&seq, p.panel_failures_to_open, 1) {
            Some(false) => Verdict::Bad(simple(
                format!(
                    "{} consecutive failed reads; last: {}",
                    p.panel_failures_to_open,
                    reads
                        .last()
                        .and_then(|r| r.error_kind.clone())
                        .unwrap_or_default()
                ),
                "Open the Panels page for the corrective action.",
                reads.len(),
            )),
            Some(true) => Verdict::Good(simple("the panel answered again".into(), "", reads.len())),
            None => Verdict::Unknown,
        };
        out.push(Signal {
            key: format!("panel:{observer}:{}", pn.id),
            rule: "panel_read",
            resource: format!("Panel {}", pn.name),
            severity: "warning",
            verdict,
        });
    }

    // Nodes, from the panel's own reports. A panel whose newest read
    // failed says nothing about its nodes: their state stays unknown, so a
    // panel outage never turns into one alert per node.
    for pn in crate::panels::list(c)?.into_iter().filter(|x| x.enabled) {
        let pts = crate::panels::history(c, pn.id, now - 6 * 3_600_000)?;
        if pts.last().is_none_or(|h| !h.ok) {
            continue;
        }
        let good: Vec<&crate::panels::Snapshot> = pts
            .iter()
            .rev()
            .filter(|h| h.ok)
            .filter_map(|h| h.snapshot.as_ref())
            .take(6)
            .collect();
        let Some(newest) = good.first() else { continue };
        let need = p.panel_failures_to_open.clamp(1, 2);
        let mut down = Vec::new();
        for n in &newest.node_list {
            let seq: Vec<Option<bool>> =
                good.iter()
                    .map(|s| {
                        s.node_list.iter().find(|x| x.id == n.id).and_then(|x| {
                            match x.state.as_str() {
                                "online" => Some(true),
                                "offline" | "connecting" | "limited" => Some(false),
                                _ => None,
                            }
                        })
                    })
                    .collect();
            let verdict = match run_verdict(&seq, need, 1) {
                Some(false) => {
                    down.push(n.name.clone());
                    Verdict::Bad(simple(
                        format!(
                            "the panel reports the node {}{}",
                            n.state,
                            n.message
                                .as_deref()
                                .map(|m| format!(": {m}"))
                                .unwrap_or_default()
                        ),
                        "Check the node server and its connection to the panel.",
                        seq.len(),
                    ))
                }
                Some(true) => Verdict::Good(simple(
                    "the panel reports the node online".into(),
                    "",
                    seq.len(),
                )),
                None => Verdict::Unknown,
            };
            out.push(Signal {
                key: format!("node:{observer}:{}:{}", pn.id, n.id),
                rule: "node_down",
                resource: format!("Node {} · {}", n.name, pn.name),
                severity: "warning",
                verdict,
            });
        }
        // Sustained download drops per node (same detector as the node
        // page). Only while the panel answers; a drop alone never claims
        // throttling.
        for n in &newest.node_list {
            use crate::panels::nodehist;
            let s = nodehist::samples(c, pn.id, &n.id, now - 8 * 86_400_000, now + 1)?;
            let ev = nodehist::traffic_events(&s, now - 6 * 3_600_000);
            let verdict = match ev.last() {
                Some(e) if e.end_ms.is_none() => {
                    let b = e.baseline.map(|b| b.bps).unwrap_or(0.0) / nodehist::MBPS;
                    let v = e.value_bps.unwrap_or(0.0) / nodehist::MBPS;
                    Verdict::Bad(Evidence {
                        value: Some(v),
                        unit: "Mbps".into(),
                        threshold: format!("usual {b:.0} Mbps"),
                        window_s: nodehist::PERSIST_MS / 1000,
                        observations: s.len(),
                        coverage_pct: None,
                        detail: format!(
                            "download fell from a usual {b:.0} Mbps to {v:.0} Mbps ({:.0}%)",
                            e.change_pct.unwrap_or(0.0)
                        ),
                        next_check: "Compare with online users and the node's own checks. Low demand, missing telemetry or a connectivity problem can all lower traffic.".into(),
                    })
                }
                Some(_) => Verdict::Good(simple(
                    "download is back to its usual rate".into(),
                    "",
                    s.len(),
                )),
                None if nodehist::baseline(&s, now).is_some() => Verdict::Good(simple(
                    "download within its usual range".into(),
                    "",
                    s.len(),
                )),
                None => Verdict::Unknown,
            };
            out.push(Signal {
                key: format!("nodetraffic:{observer}:{}:{}", pn.id, n.id),
                rule: "node_traffic",
                resource: format!("Node {} · {}", n.name, pn.name),
                severity: "warning",
                verdict,
            });
        }
        let verdict = if down.len() >= 2 {
            Verdict::Bad(simple(
                format!("{} nodes offline: {}", down.len(), down.join(", ")),
                "Several nodes failing together usually points at the panel host or a shared network path.",
                down.len(),
            ))
        } else {
            Verdict::Good(simple(
                "fewer than two nodes offline".into(),
                "",
                down.len(),
            ))
        };
        out.push(Signal {
            key: format!("nodes:{observer}:{}", pn.id),
            rule: "nodes_multi",
            resource: format!("Panel {}", pn.name),
            severity: "critical",
            verdict,
        });
    }

    // Subscriptions and configurations.
    for s in crate::subs::list(c)?.into_iter().filter(|s| s.enabled) {
        let failing = s.last_error.is_some()
            && s.last_fetch_ms.is_some()
            && s.last_ok_ms
                .is_none_or(|t| now - t > i64::from(s.interval_s) * 2000);
        let verdict = if failing {
            Verdict::Bad(simple(
                s.last_error.clone().unwrap_or_default(),
                "Check that the subscription URL still works; previous configurations are kept.",
                0,
            ))
        } else if s.last_error.is_none() && s.last_ok_ms.is_some() {
            Verdict::Good(simple("the feed refreshed successfully".into(), "", 0))
        } else {
            Verdict::Unknown
        };
        out.push(Signal {
            key: format!("feed:{observer}:{}", s.id),
            rule: "subscription_refresh",
            resource: format!("Subscription {}", s.name),
            severity: "warning",
            verdict,
        });
        for row in crate::subs::configs(c, Some(s.id), false)? {
            let tests = crate::subs::recent_tests(c, &row.id, 10)?;
            let seq: Vec<Option<bool>> = tests
                .iter()
                .rev()
                .map(|t| match t.outcome.as_str() {
                    "verified" => Some(true),
                    "handshake_failed" | "traffic_failed" | "transport_failed"
                    | "resolve_failed" => Some(false),
                    _ => None,
                })
                .collect();
            let verdict = match run_verdict(&seq, p.config_failures_to_open, 2) {
                Some(false) => Verdict::Bad(simple(
                    format!(
                        "{} consecutive failed tests; last: stage {} {}",
                        p.config_failures_to_open,
                        tests.last().map_or(0, |t| t.stage),
                        tests.last().map(|t| t.outcome.clone()).unwrap_or_default()
                    ),
                    "Open the Subscriptions page to see the failing stage.",
                    tests.len(),
                )),
                Some(true) => {
                    Verdict::Good(simple("traffic verified again".into(), "", tests.len()))
                }
                None => Verdict::Unknown,
            };
            out.push(Signal {
                key: format!("config:{observer}:{}", row.id),
                rule: "config_failure",
                resource: row.label.clone(),
                severity: "warning",
                verdict,
            });
        }
    }

    // Web certificate.
    if let Some((nb, na)) = cert {
        let days = (na - now) as f64 / 86_400_000.0;
        let e = Evidence {
            value: Some((days * 10.0).round() / 10.0),
            unit: "days left".into(),
            threshold: "renewal window".into(),
            window_s: 0,
            observations: 1,
            coverage_pct: None,
            detail: String::new(),
            next_check: "Run `sudo ivm tls renew` or check `ivm diagnose`.".into(),
        };
        let verdict = if crate::tls::cert_healthy(nb, na, now) {
            Verdict::Good(e)
        } else {
            Verdict::Bad(e)
        };
        out.push(Signal {
            key: format!("cert:{observer}:web"),
            rule: "certificate",
            resource: "Web certificate".into(),
            severity: "warning",
            verdict,
        });
    }

    // IVM health: a stuck notification queue.
    let oldest: Option<i64> = c.query_row(
        "SELECT MIN(created_ms) FROM outbox WHERE state = 'pending' AND next_ms <= ?1",
        [now],
        |r| r.get(0),
    )?;
    let verdict = match oldest {
        Some(t) if now - t > 3_600_000 => Verdict::Bad(simple(
            "notifications have been waiting for more than an hour".into(),
            "Check Telegram settings and this server's outbound HTTPS.",
            0,
        )),
        _ => Verdict::Good(simple("the notification queue is moving".into(), "", 0)),
    };
    out.push(Signal {
        key: format!("queue:{observer}"),
        rule: "notification_queue",
        resource: "Notification queue".into(),
        severity: "warning",
        verdict,
    });
    Ok(out)
}
