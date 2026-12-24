//! Rule evaluation (N02) over stored evidence. Open and recover thresholds
//! differ (hysteresis); insufficient coverage or observations is unknown.

use rusqlite::{Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

use super::resources::{self, Rule};
use super::{Evidence, Signal, Verdict};
use crate::autopsy::{Confidence, Explanation, node, vpn};
use crate::quality::{self, Trend};
use crate::targets::Target;
use std::collections::{BTreeMap, HashMap};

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

/// What the rules are evaluated for.
#[derive(Debug, Clone, Copy)]
pub struct Env<'a> {
    pub observer: &'a str,
    pub now: i64,
    pub interval_s: i64,
    /// Installed web certificate (not-before, not-after), if the web panel
    /// is enabled.
    pub cert: Option<(i64, i64)>,
    /// How long this process has been receiving heartbeats.
    pub running_s: i64,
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
    /// Opening and recovery limit of a resource rule.
    pub fn limits(&self, r: &Rule) -> (f64, f64) {
        match r.id {
            "host_cpu" => (self.cpu_open_pct, self.cpu_recover_pct),
            "host_memory" => (self.mem_open_available_pct, self.mem_recover_available_pct),
            "host_disk" => (self.disk_open_pct, self.disk_recover_pct),
            "host_io" => (self.io_open_pct, self.io_open_pct / 2.0),
            _ => (r.open, r.recover),
        }
    }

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

pub(super) fn evidence(
    a: &crate::analysis::Assessment,
    unit: &str,
    detail: String,
    next: &str,
) -> Evidence {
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

pub(super) fn simple(detail: String, next: &str, observations: usize) -> Evidence {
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

/// Heartbeats missing for this long mean the node is offline.
const NODE_OFFLINE_MS: i64 = 180_000;

fn db_err(e: impl std::fmt::Display) -> rusqlite::Error {
    rusqlite::Error::InvalidParameterName(e.to_string())
}

/// Evaluate every rule and find open incidents nothing measures any more.
pub fn evaluate(c: &Connection, env: &Env<'_>, p: &Profile) -> rusqlite::Result<Vec<Signal>> {
    let agents: Vec<(i64, String, Option<i64>)> = c
        .prepare("SELECT id, name, last_seen_ms FROM agents ORDER BY id")?
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
        .collect::<Result<_, _>>()?;
    let mut out = Vec::new();
    resources::signals(c, env, p, None, &mut out)?;
    for (id, name, seen) in &agents {
        node_signals(c, env, *id, name, *seen, &mut out)?;
        resources::signals(c, env, p, Some((*id, name)), &mut out)?;
    }
    checks(c, env, p, &agents, &mut out)?;
    services(c, env, p, &mut out)?;
    let known: std::collections::HashSet<&str> = out.iter().map(|s| s.key.as_str()).collect();
    let mut ended = Vec::new();
    for i in super::list(c, true, 10_000)? {
        if !known.contains(i.key.as_str())
            && let Some(why) = gone(c, &i, env.now)?
        {
            ended.push(Signal {
                key: i.key,
                // Kept in the incident; the rule may not exist any more.
                rule: "",
                resource: i.resource,
                severity: "info",
                verdict: Verdict::Ended(why.into()),
                source: i.source,
                parent: None,
                explanation: None,
            });
        }
    }
    out.extend(ended);
    Ok(out)
}

const TARGET_KEYS: [&str; 5] = ["check", "risk", "loss", "latency", "jitter"];

/// Why an incident without a signal can never recover, or `None` when its
/// data is only missing for now.
fn gone(c: &Connection, i: &super::Incident, now: i64) -> rusqlite::Result<Option<&'static str>> {
    let v: Vec<&str> = i.key.split(':').collect();
    let id = |n: usize| v.get(n).and_then(|x| x.parse::<i64>().ok()).unwrap_or(-1);
    let there = |sql: &str, id: i64| -> rusqlite::Result<Option<bool>> {
        c.query_row(sql, [id], |r| r.get(0)).optional()
    };
    let created = |id: i64| -> rusqlite::Result<i64> {
        c.query_row("SELECT created_ms FROM targets WHERE id = ?1", [id], |r| {
            r.get(0)
        })
    };
    if let Some(a) = v.get(1).and_then(|w| w.strip_prefix("agent-")) {
        let a = a.parse().unwrap_or(-1);
        if there("SELECT 1 FROM agents WHERE id = ?1", a)?.is_none() {
            return Ok(Some("the server node was removed"));
        }
    }
    Ok(match v[0] {
        k if TARGET_KEYS.contains(&k) => {
            match crate::targets::list(c)
                .map_err(db_err)?
                .into_iter()
                .find(|t| t.id == id(2))
            {
                None => Some("the monitor was deleted"),
                Some(t) if !t.enabled => Some("the monitor was paused"),
                Some(t) => {
                    let fam = v.get(3).copied().unwrap_or("");
                    if !t.families.list().iter().any(|f| f.as_str() == fam) {
                        Some("the monitor no longer uses this address family")
                    } else if created(t.id)? > i.opened_ms
                        || crate::targets::measured_from(c, t.id).map_err(db_err)? > i.opened_ms
                    {
                        Some("the monitor now measures something else")
                    } else {
                        None
                    }
                }
            }
        }
        "panel" | "node" | "nodes" | "nodetraffic" => {
            match there("SELECT enabled FROM panels WHERE id = ?1", id(2))? {
                None => Some("the panel was removed"),
                Some(false) => Some("the panel was paused"),
                // A node the panel no longer lists, once the panel answers.
                Some(true) if v[0].starts_with("node") && v.len() > 3 => {
                    let pts = crate::panels::history(c, id(2), now - 3_600_000)?;
                    let node = v[3..].join(":");
                    match pts
                        .last()
                        .filter(|h| h.ok)
                        .and_then(|h| h.snapshot.as_ref())
                    {
                        Some(s) if !s.node_list.iter().any(|n| n.id == node) => {
                            Some("the panel no longer lists this node")
                        }
                        _ => None,
                    }
                }
                Some(true) => None,
            }
        }
        "link" => match there("SELECT enabled FROM panels WHERE id = ?1", id(2))? {
            None => Some("the router was removed"),
            Some(false) => Some("the router was paused"),
            Some(true) => match crate::panels::last_good(c, id(2))?.and_then(|(_, s)| s.device) {
                Some(d) if !d.interfaces.iter().any(|i| i.name == v[3..].join(":")) => {
                    Some("the router no longer has this interface")
                }
                _ => None,
            },
        },
        "feed" => match there("SELECT enabled FROM subscriptions WHERE id = ?1", id(2))? {
            None => Some("the subscription was removed"),
            Some(false) => Some("the subscription was paused"),
            Some(true) => None,
        },
        "configs" | "cserver" => Some("too few configurations are tested"),
        "config" => {
            let live = crate::subs::list(c)?
                .iter()
                .filter(|s| s.enabled)
                .map(|s| crate::subs::configs(c, Some(s.id), false))
                .collect::<Result<Vec<_>, _>>()?
                .iter()
                .flatten()
                .any(|r| v.get(2) == Some(&r.id.as_str()));
            (!live).then_some("the configuration is no longer tested")
        }
        "source" => Some("too few destinations are measured from this source"),
        "cert" => Some("the web panel was switched off"),
        "host_bandwidth" => Some("the capacity of the link was changed"),
        // Alerts of earlier builds.
        "unstable" | "tcert" | "clock" | "crash" | "cquality" | "host_inodes"
        | "host_conntrack" | "host_oom" | "host_reboot" => {
            Some("this check is no longer part of IVM")
        }
        _ => None,
    })
}

/// A node that stopped reporting, or reports but does not run well. Its
/// destinations become unknown, not failed: nobody measures them.
fn node_signals(
    c: &Connection,
    env: &Env<'_>,
    id: i64,
    name: &str,
    seen: Option<i64>,
    out: &mut Vec<Signal>,
) -> rusqlite::Result<()> {
    // Never connected.
    let Some(seen) = seen else { return Ok(()) };
    let life = node::life(c, id)?;
    let mut add = |key: &str, rule, severity, verdict: Verdict, e: Option<Explanation>| {
        out.push(Signal {
            key: format!("{key}:agent-{id}"),
            rule,
            resource: "Server node".into(),
            severity,
            explanation: e.filter(|_| matches!(verdict, Verdict::Bad(_))),
            verdict,
            source: Some(name.into()),
            parent: None,
        });
    };
    let quiet = env.now - seen;
    let verdict = match quiet {
        q if q <= crate::agents::OFFLINE_AFTER_MS => {
            // Why it was silent is often known only now.
            let why = life
                .outage
                .as_ref()
                .filter(|_| life.back_ms.is_some_and(|t| env.now - t < 600_000));
            Verdict::Good(simple(
                match why {
                    Some(w) => format!("the node reports again; meanwhile it saw: {w}"),
                    None => "the node reports again".into(),
                },
                "",
                1,
            ))
        }
        // This server itself must have been listening.
        q if q > NODE_OFFLINE_MS && env.running_s * 1000 > NODE_OFFLINE_MS => {
            let mut e = simple(
                format!("no report for {} minutes", q / 60_000),
                "Check that the node server runs and can reach this server.",
                1,
            );
            e.window_s = q / 1000;
            Verdict::Bad(e)
        }
        _ => Verdict::Unknown,
    };
    let why = match verdict {
        Verdict::Bad(_) => Some(node::explain(c, id, seen)?),
        _ => None,
    };
    add("agent", "agent_offline", "critical", verdict, why);

    if quiet > crate::agents::OFFLINE_AFTER_MS {
        return Ok(());
    }
    // Reports that came late: a missed one is a gap of two intervals.
    let late: i64 = c
        .prepare_cached(
            "SELECT COUNT(*) FROM (SELECT ts_ms - LAG(ts_ms) OVER (ORDER BY ts_ms) gap FROM agent_samples
               WHERE agent_id = ?1 AND ts_ms > ?2) WHERE gap BETWEEN 50000 AND ?3",
        )?
        .query_row([id, env.now - 900_000, NODE_OFFLINE_MS], |r| r.get(0))?;
    let off = life.clock_off_ms.unwrap_or(0);
    let crashed = life.crashed_ms.is_some_and(|t| env.now - t < 900_000);
    let mut found = Vec::new();
    if crashed {
        found.push((
            "service_crash",
            "the IVM service on the node ended without a normal stop and started again".into(),
        ));
    }
    if off.abs() >= node::CLOCK_BAD_MS {
        found.push(("clock", node::clock_text(off)));
    }
    if late >= 5 {
        found.push((
            "node_reports_late",
            format!("{late} reports were missing in the last 15 minutes"),
        ));
    }
    let verdict = if let Some((code, text)) = found.first() {
        let next = crate::autopsy::steps(code);
        Verdict::Bad(simple(
            text.clone(),
            next.first().map_or("", String::as_str),
            1,
        ))
    } else if late <= 1 && off.abs() < node::CLOCK_BAD_MS / 2 {
        Verdict::Good(simple("the node reports steadily".into(), "", 1))
    } else {
        Verdict::Unknown
    };
    let why = found.first().map(|(code, _)| {
        let sure = if *code == "node_reports_late" {
            Confidence::Medium
        } else {
            Confidence::High
        };
        let mut e = because("Server node", code, sure);
        e.evidence = found.iter().map(|f| f.1.clone()).collect();
        e
    });
    add("nodestate", "agent_degraded", "warning", verdict, why);
    Ok(())
}

/// An explanation with its cause and next steps.
fn router_links(
    c: &Connection,
    pn: &crate::panels::Panel,
    now: i64,
    observer: &str,
) -> rusqlite::Result<Vec<Signal>> {
    use crate::panels::{mikrotik, nodehist};
    let read = crate::panels::recent_reads(c, pn.id, 1)?;
    let newest = crate::panels::last_good(c, pn.id)?;
    let Some((ts, Some(d))) = newest.map(|(t, s)| (t, s.device)) else {
        return Ok(vec![]);
    };
    if read.last().is_none_or(|r| !r.ok || r.ts_ms != ts) {
        return Ok(vec![]);
    }
    // An uplink that fails is no uplink any more: remember those of today.
    let mut st = c.prepare_cached(
        "SELECT DISTINCT u.value FROM panel_reads r, json_each(r.snapshot, '$.device.uplinks') u
         WHERE r.panel_id = ?1 AND r.ok = 1 AND r.ts_ms >= ?2",
    )?;
    let uplinks: Vec<String> = st
        .query_map(rusqlite::params![pn.id, now - 86_400_000], |r| r.get(0))?
        .collect::<Result<_, _>>()?;
    let mut out = Vec::new();
    for i in d.interfaces.iter().filter(|i| i.tracked) {
        let uplink = uplinks.contains(&i.name);
        if !uplink && !i.kind.ends_with("-out") {
            continue;
        }
        let s = nodehist::samples(
            c,
            pn.id,
            &mikrotik::sample_id(&i.name),
            now - 86_400_000,
            now + 1,
        )?;
        let seq: Vec<Option<bool>> = s.iter().rev().map(|x| Some(x.online())).collect();
        let what = if uplink {
            "internet link"
        } else {
            "VPN connection"
        };
        let verdict = match run_verdict(&seq, 2, 1) {
            Some(true) => Verdict::Good(simple(format!("the {what} is up"), "", seq.len())),
            Some(false) if s.iter().any(nodehist::Sample::online) => Verdict::Bad(simple(
                format!("the router reports the {what} {} as down", i.name),
                "Check the cable, the modem or the far end of this link.",
                seq.len(),
            )),
            _ => Verdict::Unknown,
        };
        out.push(Signal {
            key: format!("link:{observer}:{}:{}", pn.id, i.name),
            rule: "router_link",
            resource: format!("{} · {}", i.name, pn.name),
            severity: "warning",
            explanation: matches!(verdict, Verdict::Bad(_)).then(|| {
                let mut e = because("Link of the router", "router_link", Confidence::Medium);
                e.evidence
                    .push("The router itself answers: only this link is down".into());
                e
            }),
            verdict,
            source: None,
            parent: None,
        });
    }
    Ok(out)
}

pub(super) fn because(component: &str, code: &str, c: Confidence) -> Explanation {
    let mut e = Explanation {
        component: component.into(),
        steps: crate::autopsy::steps(code),
        ..Default::default()
    };
    crate::autopsy::set(&mut e, code, c);
    e
}

/// Key of the gateway incident of a source.
pub(super) fn gateway_key(agent: Option<i64>, env: &Env<'_>) -> String {
    match agent {
        Some(a) => format!("gateway:agent-{a}"),
        None => format!("gateway:{}", env.observer),
    }
}

/// Whether failures come and go: three of the last six checks, or 30% of
/// the last ten to twenty. `seq` is newest first, `None` for unknown ones.
fn risk(rows: &[quality::Check], seq: &[Option<bool>]) -> Verdict {
    let known: Vec<bool> = seq.iter().flatten().copied().collect();
    let count = |v: &[bool]| {
        let failed = v.iter().filter(|x| !**x).count();
        (failed, v.windows(2).filter(|w| w[0] != w[1]).count())
    };
    let all = known.len();
    let hit = match known.get(..6).map(count) {
        Some((failed, turns)) if failed >= 3 && turns >= 2 => Some((failed, 6)),
        _ => {
            let (failed, turns) = count(&known);
            (all >= 10 && failed * 10 >= all * 3 && turns >= 3).then_some((failed, all))
        }
    };
    if let Some((failed, of)) = hit {
        return Verdict::Bad(Evidence {
            value: Some((100.0 * failed as f64 / of as f64).round()),
            unit: "% failed".into(),
            threshold: ">= 30%".into(),
            window_s: (rows[0].slot_ms - rows[of.min(rows.len()) - 1].slot_ms) / 1000,
            observations: of,
            coverage_pct: None,
            detail: format!("{failed} of the last {of} checks failed, with successes in between"),
            next_check: "Compare the failure times with other monitors.".into(),
        });
    }
    let (failed, _) = count(&known);
    if all >= 6 && known[..6].iter().all(|x| *x) && failed * 10 <= all {
        Verdict::Good(simple("checks succeed steadily".into(), "", all))
    } else {
        Verdict::Unknown
    }
}

/// Destination checks of this server and of all nodes.
fn checks(
    c: &Connection,
    env: &Env<'_>,
    p: &Profile,
    agents: &[(i64, String, Option<i64>)],
    out: &mut Vec<Signal>,
) -> rusqlite::Result<()> {
    let now = env.now;
    let list: Vec<Target> = crate::targets::list(c)
        .map_err(db_err)?
        .into_iter()
        .filter(|t| t.enabled)
        .collect();
    let mut sigs: Vec<(Option<i64>, String, bool, Signal)> = Vec::new();
    // Monitors slower than usual, to tell a shared cause from a single one.
    let mut slow = Vec::new();
    let mut quality = Vec::new();
    let mut risks = Vec::new();
    for t in &list {
        // Results of a destination that was edited away say nothing here.
        let since = crate::targets::measured_from(c, t.id).map_err(db_err)?;
        let name = t
            .agent_id
            .and_then(|a| agents.iter().find(|x| x.0 == a))
            .map(|a| a.1.clone());
        for fam in ["v4", "v6"] {
            let rows = quality::recent(c, t.id, fam, since, 60)?;
            if rows.is_empty() {
                continue;
            }
            let label = format!("{} ({})", t.name, if fam == "v4" { "IPv4" } else { "IPv6" });
            let sig = |rule, key: &str, severity, verdict| Signal {
                key: format!("{key}:{}:{}:{fam}", env.observer, t.id),
                rule,
                resource: label.clone(),
                severity,
                verdict,
                source: name.clone(),
                parent: None,
                explanation: None,
            };
            let step = i64::from(t.interval_s) * 1000;
            // The newest result must belong to the current or previous slot;
            // older means collection stopped (unknown, never "recovered").
            let fresh = now - rows[0].slot_ms <= step * 2 + i64::from(t.timeout_ms) + t.report_ms();
            let mut seq = Vec::new();
            if !fresh {
                seq.push(None);
            }
            let mut prev = rows[0].slot_ms + step;
            for r in rows.iter().take(20) {
                if prev - r.slot_ms > step * 3 / 2 {
                    seq.push(None); // missed slot
                }
                seq.push(match r.outcome.as_str() {
                    "ok" => Some(true),
                    "failed" => Some(false),
                    _ => None,
                });
                prev = r.slot_ms;
            }
            let run = run_verdict(&seq, p.check_failures_to_open, p.check_successes_to_recover);
            let mut s = sig(
                "check_failure",
                "check",
                "critical",
                match run {
                    Some(false) => Verdict::Bad(simple(
                        format!(
                            "{} consecutive failed checks; last reason: {}",
                            p.check_failures_to_open,
                            rows[0]
                                .reason
                                .as_deref()
                                .unwrap_or("unknown")
                                .replace('_', " ")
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
                },
            );
            if run == Some(false) {
                s.explanation = crate::autopsy::explain(c, t, fam, now).map_err(db_err)?;
            }
            // Not confirmed yet, but its newest check failed.
            let failing = fresh && seq.iter().flatten().next() == Some(&false);
            sigs.push((t.agent_id, t.host.clone(), failing, s));

            // Fails again and again without failing steadily: an outage is
            // possible, but none is confirmed.
            let v = if run == Some(false) {
                Verdict::Replaced("the outage is confirmed".into())
            } else if fresh {
                risk(&rows, &seq)
            } else {
                Verdict::Unknown
            };
            let mut s = sig("outage_risk", "risk", "warning", v);
            if matches!(s.verdict, Verdict::Bad(_)) {
                let mut e = crate::autopsy::explain(c, t, fam, now)
                    .map_err(db_err)?
                    .unwrap_or_default();
                e.cause = "unstable".into();
                e.likely_cause = crate::autopsy::cause_text("unstable", false)
                    .unwrap_or_default()
                    .into();
                e.confidence = Some(Confidence::Medium);
                s.explanation = Some(e);
            }
            risks.push((t.agent_id, s));

            // Loss among answered checks; an outage has its own incident, and
            // the checks next to it lost packets because of it.
            let failed = |i: usize| rows.get(i).is_some_and(|r| r.outcome == "failed");
            let answered: Vec<_> = rows
                .iter()
                .enumerate()
                .filter(|(i, r)| {
                    r.outcome == "ok" && !failed(i + 1) && !i.checked_sub(1).is_some_and(failed)
                })
                .map(|(_, r)| r.clone())
                .collect();
            if answered.iter().any(|r| r.sent > 1) {
                let open = p.loss_open_pct;
                let close = p.loss_recover_pct.min(open * 0.6);
                let v = match quality::loss(&answered, now, i64::from(t.interval_s)) {
                    Some(l) if fresh => {
                        let e = Evidence {
                            value: Some((l.pct * 10.0).round() / 10.0),
                            unit: "% loss".into(),
                            threshold: format!(">= {open}%"),
                            window_s: l.window_s,
                            observations: l.sent as usize,
                            coverage_pct: None,
                            detail: format!(
                                "{} of {} packets lost; with this many packets the rate is between {:.0}% and {:.0}%",
                                l.lost, l.sent, l.low, l.high
                            ),
                            next_check: "Compare with other destinations of the same source."
                                .into(),
                        };
                        if l.pct >= open && l.low > close.min(1.0) {
                            Verdict::Bad(e)
                        } else if l.pct < close {
                            Verdict::Good(e)
                        } else {
                            Verdict::Unknown
                        }
                    }
                    _ => Verdict::Unknown,
                };
                quality.push((t, sig("packet_loss", "loss", "warning", v)));
            }

            let base = quality::baseline(c, t.id, fam, since, now)?;
            for (rule, key, shift) in [
                (
                    "latency",
                    "latency",
                    quality::latency_shift(&rows, base.as_ref(), now),
                ),
                (
                    "jitter",
                    "jitter",
                    quality::jitter_shift(&rows, base.as_ref(), now),
                ),
            ] {
                let Some(x) = shift else { continue };
                let usual = x
                    .usual
                    .map_or(String::new(), |u| format!(", usually {u:.0} ms"));
                let e = Evidence {
                    value: Some(x.now.round()),
                    unit: "ms".into(),
                    threshold: format!("> {:.0}", x.limit),
                    window_s: x.window_s,
                    observations: x.checks,
                    coverage_pct: None,
                    detail: format!("{} ms{usual}", x.now.round()),
                    next_check: "Compare with other destinations and the server's load.".into(),
                };
                let v = match x.trend {
                    Trend::Degraded if fresh => {
                        slow.push(t.id);
                        Verdict::Bad(e)
                    }
                    Trend::Normal if fresh => Verdict::Good(e),
                    _ => Verdict::Unknown,
                };
                quality.push((t, sig(rule, key, "warning", v)));
            }
        }
    }
    // Loss, delay and jitter of one monitor have one cause: the first one that
    // opens an incident stands for all three.
    let mut open: Vec<String> = c
        .prepare_cached(
            "SELECT key FROM incidents WHERE state = 'open' AND rule IN ('packet_loss', 'latency', 'jitter')",
        )?
        .query_map([], |r| r.get(0))?
        .collect::<Result<_, _>>()?;
    let monitor = |key: &str| key.split_once(':').map(|x| x.1.to_string());
    for (t, mut s) in quality {
        if matches!(s.verdict, Verdict::Bad(_)) {
            if open
                .iter()
                .any(|k| *k != s.key && monitor(k) == monitor(&s.key))
            {
                s.verdict = Verdict::Unknown;
                out.push(s);
                continue;
            }
            open.push(s.key.clone());
            s.explanation = Some(
                crate::autopsy::explain_quality(c, t, s.rule != "packet_loss", &slow, now)
                    .map_err(db_err)?,
            );
        }
        out.push(s);
    }

    // Most destinations of one source failing together: one wide incident,
    // the single ones refer to it.
    // Destinations are checked at different moments: one confirmed failure
    // and the newest checks of the others open it, before each of them
    // reaches its own limit and alerts separately.
    let mut by: BTreeMap<Option<i64>, HashMap<&str, (bool, &str)>> = BTreeMap::new();
    let mut confirmed = std::collections::BTreeSet::new();
    for (agent, host, failing, s) in &sigs {
        let bad = match s.verdict {
            Verdict::Bad(_) => {
                confirmed.insert(*agent);
                true
            }
            Verdict::Good(_) => false,
            Verdict::Unknown if *failing => true,
            _ => continue,
        };
        let e = by
            .entry(*agent)
            .or_default()
            .entry(host)
            .or_insert((true, &s.resource));
        e.0 &= bad;
    }
    let mut wide = Vec::new();
    for (agent, hosts) in &by {
        let failing: Vec<&str> = hosts.values().filter(|h| h.0).map(|h| h.1).collect();
        let (n, all) = (failing.len(), hosts.len());
        if all < crate::autopsy::SHARED_HOSTS {
            continue;
        }
        let key = match agent {
            Some(a) => format!("source:agent-{a}"),
            None => format!("source:{}", env.observer),
        };
        let verdict = if n * 5 >= all * 4 && confirmed.contains(agent) {
            Verdict::Bad(simple(
                format!("{n} of {all} destinations fail at the same time"),
                "Check the source server's own connection first.",
                all,
            ))
        } else if n * 2 < all {
            Verdict::Good(simple("most destinations answer again".into(), "", all))
        } else {
            Verdict::Unknown
        };
        let bad = matches!(verdict, Verdict::Bad(_));
        if bad {
            wide.push((*agent, key.clone()));
        }
        let gateway = if bad {
            resources::gateway_note(c, *agent, now)?
        } else {
            None
        };
        let mut names = failing;
        names.sort_unstable();
        names.truncate(5);
        out.push(Signal {
            key,
            rule: "source_network",
            resource: "Network connection".into(),
            severity: "critical",
            verdict,
            source: agent
                .and_then(|a| agents.iter().find(|x| x.0 == a))
                .map(|a| a.1.clone()),
            // Without a gateway nothing answers.
            parent: out
                .iter()
                .find(|s| {
                    s.rule == "gateway"
                        && s.key == gateway_key(*agent, env)
                        && matches!(s.verdict, Verdict::Bad(_))
                })
                .map(|s| s.key.clone()),
            explanation: bad.then(|| Explanation {
                component: "Network connection of the source".into(),
                cause: "source_network".into(),
                likely_cause: crate::autopsy::cause_text("source_network", false)
                    .unwrap_or_default()
                    .into(),
                confidence: Some(if n == all {
                    Confidence::High
                } else {
                    Confidence::Medium
                }),
                evidence: [
                    Some(format!(
                        "{n} of {all} destinations fail, among them {}",
                        names.join(", ")
                    )),
                    gateway.clone(),
                ]
                .into_iter()
                .flatten()
                .collect(),
                steps: vec![
                    "Check the source server's interface, gateway and firewall.".into(),
                    "Check for a provider notice.".into(),
                ],
            }),
        });
    }
    let single = sigs.into_iter().map(|x| (x.0, x.3)).chain(risks);
    for (agent, mut s) in single {
        s.parent = wide.iter().find(|w| w.0 == agent).map(|w| w.1.clone());
        out.push(s);
    }
    Ok(())
}

/// Panels, their nodes, subscriptions, the web certificate and the queue.
fn services(
    c: &Connection,
    env: &Env<'_>,
    p: &Profile,
    out: &mut Vec<Signal>,
) -> rusqlite::Result<()> {
    let Env {
        observer,
        now,
        cert,
        ..
    } = *env;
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
        let why = matches!(verdict, Verdict::Bad(_)).then(|| {
            let last = reads.last();
            let kind = last.and_then(|r| r.error_kind.as_deref()).unwrap_or("");
            let (code, c) = match kind {
                "timeout" | "transport" => ("panel_unreachable", Confidence::Medium),
                "bad_credentials" | "session_expired" | "insufficient_scope" => {
                    ("panel_login", Confidence::High)
                }
                "certificate" => ("panel_certificate", Confidence::High),
                "throttled" => ("panel_busy", Confidence::High),
                _ => ("panel_answer", Confidence::Medium),
            };
            let mut e = because("Connection to the panel", code, c);
            if let Some(d) = last.and_then(|r| r.detail.as_ref()) {
                e.evidence.push(format!("Last read: {d}"));
            }
            if code == "panel_unreachable" && reads.iter().any(|r| r.ok) {
                e.evidence
                    .push("Earlier reads with the same settings succeeded".into());
            }
            e
        });
        out.push(Signal {
            key: format!("panel:{observer}:{}", pn.id),
            rule: "panel_read",
            resource: format!("Panel {}", pn.name),
            severity: "warning",
            verdict,
            source: None,
            parent: None,
            explanation: why,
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
        let multi = format!("nodes:{observer}:{}", pn.id);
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
                explanation: matches!(verdict, Verdict::Bad(_)).then(|| {
                    let mut e = because(
                        "VPN node of the panel",
                        "panel_node",
                        if n.message.is_some() {
                            Confidence::Medium
                        } else {
                            Confidence::Low
                        },
                    );
                    if let Some(m) = &n.message {
                        e.evidence.push(format!("The panel says: {m}"));
                    }
                    let up = newest
                        .node_list
                        .iter()
                        .filter(|x| x.state == "online")
                        .count();
                    e.evidence.push(format!(
                        "{up} of {} nodes of this panel are online",
                        newest.node_list.len()
                    ));
                    e
                }),
                verdict,
                source: None,
                // Several together are one problem.
                parent: Some(multi.clone()),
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
                explanation: matches!(verdict, Verdict::Bad(_)).then(|| {
                    let mut e = because("Traffic of the node", "node_traffic_low", Confidence::Low);
                    if let Verdict::Bad(x) = &verdict {
                        e.evidence.push(x.detail.clone());
                    }
                    e
                }),
                verdict,
                source: None,
                parent: None,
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
            key: multi,
            rule: "nodes_multi",
            resource: format!("Panel {}", pn.name),
            severity: "critical",
            explanation: matches!(verdict, Verdict::Bad(_)).then(|| {
                let mut e = because("Nodes of the panel", "panel_nodes", Confidence::Medium);
                e.evidence.push(format!(
                    "{} of {} nodes are offline: {}",
                    down.len(),
                    newest.node_list.len(),
                    down.join(", ")
                ));
                e
            }),
            verdict,
            source: None,
            parent: None,
        });
    }

    // Links of routers: the way to the internet and the VPN tunnels a router
    // opens itself. Ports, and tunnels that were never up, stay silent; while
    // the router cannot be read, nothing is said about its links.
    for pn in crate::panels::list(c)?
        .into_iter()
        .filter(|x| x.enabled && x.kind == crate::panels::PanelKind::Mikrotik)
    {
        out.extend(router_links(c, &pn, now, observer)?);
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
            explanation: matches!(verdict, Verdict::Bad(_)).then(|| {
                let m = s.last_error.as_deref().unwrap_or("");
                let (code, c) = if m.contains("HTTP status") {
                    ("feed_refused", Confidence::High)
                } else if m.contains("certificate") {
                    ("certificate_untrusted", Confidence::Medium)
                } else if m.contains("parse") {
                    ("feed_content", Confidence::High)
                } else {
                    ("feed_unreachable", Confidence::Medium)
                };
                let mut e = because("Subscription link", code, c);
                e.evidence.push(format!("Last refresh: {m}"));
                e
            }),
            verdict,
            source: None,
            parent: None,
        });
    }
    configs(c, env, p, out)?;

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
            explanation: matches!(verdict, Verdict::Bad(_)).then(|| {
                because(
                    "Certificate of this panel",
                    "own_certificate",
                    Confidence::Medium,
                )
            }),
            verdict,
            source: None,
            parent: None,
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
        explanation: matches!(verdict, Verdict::Bad(_))
            .then(|| because("Telegram delivery", "queue_stuck", Confidence::Medium)),
        verdict,
        source: None,
        parent: None,
    });
    Ok(())
}

/// VPN configurations. Those of one server that fail together are one
/// incident, and so are failures on all servers.
fn configs(
    c: &Connection,
    env: &Env<'_>,
    p: &Profile,
    out: &mut Vec<Signal>,
) -> rusqlite::Result<()> {
    let (observer, now) = (env.observer, env.now);
    struct One {
        signal: Signal,
        group: Option<String>,
        /// Newest known result failed.
        failing: Option<bool>,
        confirmed: bool,
    }
    let mut all: Vec<One> = Vec::new();
    for s in crate::subs::list(c)?.into_iter().filter(|s| s.enabled) {
        for row in crate::subs::configs(c, Some(s.id), false)? {
            let tests = crate::subs::recent_tests(c, &row.id, 20)?;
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
            let run = run_verdict(&seq, p.config_failures_to_open, 2);
            let last = tests.last();
            let sig = |key: &str, rule, verdict, explanation| Signal {
                key: format!("{key}:{observer}:{}", row.id),
                rule,
                resource: row.label.clone(),
                severity: "warning",
                verdict,
                source: None,
                parent: None,
                explanation,
            };
            let verdict = match run {
                Some(false) => Verdict::Bad(simple(
                    format!("{} consecutive failed tests", p.config_failures_to_open),
                    "Test the configuration again on the Subscriptions page.",
                    tests.len(),
                )),
                Some(true) => {
                    Verdict::Good(simple("traffic verified again".into(), "", tests.len()))
                }
                None => Verdict::Unknown,
            };
            let why = match (run, last) {
                (Some(false), Some(t)) => Some(vpn::explain(
                    c,
                    &row.id,
                    &t.outcome,
                    &t.reason,
                    s.plan(),
                    now,
                )?),
                _ => None,
            };
            all.push(One {
                signal: sig("config", "config_failure", verdict, why),
                group: row.group.as_ref().map(|g| format!("{}:{g}", s.id)),
                failing: seq.iter().flatten().next().map(|ok| !ok),
                confirmed: run == Some(false),
            });
        }
    }

    // One server, then all servers.
    let mut groups: BTreeMap<&str, Vec<&One>> = BTreeMap::new();
    for o in all.iter().filter(|o| o.failing.is_some()) {
        if let Some(g) = &o.group {
            groups.entry(g).or_default().push(o);
        }
    }
    // Tests run at different moments: one confirmed failure and the newest
    // test of the others open the wide incident before each one alerts.
    let failing = |v: &[&One]| v.iter().all(|o| o.failing == Some(true));
    let down = |v: &[&One]| failing(v) && v.iter().any(|o| o.confirmed);
    let servers = groups.len();
    let dead: Vec<&str> = groups.iter().filter(|g| down(g.1)).map(|g| *g.0).collect();
    let everything = servers >= crate::autopsy::SHARED_HOSTS
        && !dead.is_empty()
        && groups.values().all(|v| failing(v));
    let mut wide = Vec::new();
    if servers >= crate::autopsy::SHARED_HOSTS {
        let n = all.iter().filter(|o| o.failing == Some(true)).count();
        let verdict = if everything {
            Verdict::Bad(simple(
                format!("{n} configurations on {servers} servers fail at the same time"),
                "Check this server's own connection first.",
                n,
            ))
        } else {
            Verdict::Good(simple("not all servers fail".into(), "", n))
        };
        wide.push(Signal {
            key: format!("configs:{observer}"),
            rule: "config_server",
            resource: "All VPN configurations".into(),
            severity: "critical",
            explanation: everything.then(|| {
                let mut e = because("VPN configurations", "vpn_all_down", Confidence::Medium);
                e.evidence
                    .push(format!("All {servers} VPN servers fail together"));
                e
            }),
            verdict,
            source: None,
            parent: None,
        });
    }
    for (g, v) in groups.iter().filter(|g| g.1.len() >= 2) {
        let bad = dead.contains(g);
        let first = v.iter().find(|o| o.confirmed).unwrap_or(&v[0]);
        let verdict = if bad {
            Verdict::Bad(simple(
                format!("all {} configurations of this server fail", v.len()),
                "Check the VPN server.",
                v.len(),
            ))
        } else {
            Verdict::Good(simple("the server works again".into(), "", v.len()))
        };
        wide.push(Signal {
            key: format!("cserver:{observer}:{g}"),
            rule: "config_server",
            resource: format!("VPN server of {}", first.signal.resource),
            severity: "critical",
            explanation: bad.then(|| {
                let mut e = because("VPN server", "vpn_server_shared", Confidence::High);
                e.evidence.push(format!(
                    "All {} configurations of this server fail",
                    v.len()
                ));
                if let Some(x) = &first.signal.explanation {
                    e.evidence.extend(x.evidence.first().cloned());
                }
                e
            }),
            verdict,
            source: None,
            parent: everything.then(|| format!("configs:{observer}")),
        });
    }
    let parents: Vec<Option<String>> = all
        .iter()
        .map(|o| {
            let g = o.group.as_deref()?;
            if dead.contains(&g) && groups[g].len() >= 2 {
                Some(format!("cserver:{observer}:{g}"))
            } else {
                everything.then(|| format!("configs:{observer}"))
            }
        })
        .collect();
    out.extend(wide);
    for (o, parent) in all.into_iter().zip(parents) {
        out.push(Signal { parent, ..o.signal });
    }
    Ok(())
}
