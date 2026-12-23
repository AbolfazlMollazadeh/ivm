//! Why a server node is silent.
//!
//! Nobody measures a silent node, so the explanation uses what it reported
//! before, what the other nodes do, and (on request) whether its last known
//! address still answers. Old evidence is always named as such.

use super::run::{self, Path};
use super::{Report, Verdict};
use crate::autopsy::{self, Confidence, Explanation};
use crate::domain::UnixMillis;
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};

/// Facts about the life of a node that heartbeats carry, kept by the Mother.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Life {
    /// Node clock minus this server's clock.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub clock_off_ms: Option<i64>,
    /// It announced an orderly stop, and was not started since.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stopped_ms: Option<i64>,
    /// Its service ended without a normal stop before this start.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub crashed_ms: Option<i64>,
    /// When it last came back, and what it saw while it could not report.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub back_ms: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub outage: Option<String>,
}

pub fn life(c: &Connection, id: i64) -> rusqlite::Result<Life> {
    let s: Option<String> = c
        .prepare_cached("SELECT life FROM agents WHERE id = ?1")?
        .query_row([id], |r| r.get(0))
        .optional()?
        .flatten();
    Ok(s.and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default())
}

fn clock(ms: i64) -> String {
    let t = UnixMillis(ms).to_rfc3339();
    format!("{} UTC", t.get(11..16).unwrap_or(&t))
}

/// Reports of the last ten minutes before the silence.
struct Last {
    cpu: Option<f64>,
    mem: Option<f64>,
    disk: Option<f64>,
    uptime_s: Option<i64>,
    oom: bool,
}

fn last(c: &Connection, id: i64, seen: i64) -> rusqlite::Result<Option<Last>> {
    // Memory and disk at their worst, the rest from the newest report.
    let Some((cpu, uptime_s)) = c
        .prepare_cached(
            "SELECT cpu_pct, uptime_s FROM agent_samples WHERE agent_id = ?1 AND ts_ms BETWEEN ?2 AND ?3 ORDER BY ts_ms DESC LIMIT 1",
        )?
        .query_row(params![id, seen - 600_000, seen + 1_000], |r| Ok((r.get(0)?, r.get(1)?)))
        .optional()?
    else {
        return Ok(None);
    };
    c.prepare_cached(
        "SELECT MAX(mem_pct), MAX(COALESCE(extra ->> 'disk_max_pct', disk_pct)), IFNULL(SUM(extra ->> 'oom_kills'), 0) > 0
         FROM agent_samples WHERE agent_id = ?1 AND ts_ms BETWEEN ?2 AND ?3",
    )?
    .query_row(params![id, seen - 600_000, seen + 1_000], |r| {
        Ok(Some(Last {
            cpu,
            uptime_s,
            mem: r.get(0)?,
            disk: r.get(1)?,
            oom: r.get(2)?,
        }))
    })
}

/// Explain a silent node from stored evidence only.
pub fn explain(c: &Connection, id: i64, seen: i64) -> rusqlite::Result<Explanation> {
    let mut e = Explanation {
        component: "Server node".into(),
        ..Default::default()
    };
    let life = life(c, id)?;
    let before = last(c, id, seen)?;
    // Checks of its last five minutes.
    let (checks, failed): (i64, i64) = c
        .prepare_cached(
            "SELECT COUNT(*), IFNULL(SUM(r.outcome = 'failed'), 0) FROM check_results r JOIN targets t ON t.id = r.target_id
             WHERE t.agent_id = ?1 AND r.slot_start_ms BETWEEN ?2 AND ?3 AND r.outcome != 'unknown'",
        )?
        .query_row(params![id, seen - 300_000, seen + 60_000], |r| Ok((r.get(0)?, r.get(1)?)))?;
    // Other nodes that fell silent within the same two minutes, and others.
    let (others, with_it): (i64, i64) = c
        .prepare_cached(
            "SELECT COUNT(*), IFNULL(SUM(last_seen_ms < ?2 + 120000), 0) FROM agents WHERE id != ?1 AND last_seen_ms > ?2 - 120000",
        )?
        .query_row(params![id, seen], |r| Ok((r.get(0)?, r.get(1)?)))?;

    use Confidence::*;
    let mem = before.as_ref().and_then(|b| b.mem).unwrap_or(0.0);
    let disk = before.as_ref().and_then(|b| b.disk).unwrap_or(0.0);
    let (code, conf) = if life.stopped_ms.is_some() {
        ("node_stopped", High)
    } else if others > 0 && with_it == others {
        ("nodes_all_silent", Medium)
    } else if before.as_ref().is_some_and(|b| b.oom) || mem >= 97.0 {
        ("node_memory", Medium)
    } else if disk >= 99.0 {
        ("node_disk", Medium)
    } else if checks >= 3 && failed * 2 >= checks {
        ("node_network", Medium)
    } else {
        ("node_silent", Low)
    };
    autopsy::set(&mut e, code, conf);

    if life.stopped_ms.is_some() {
        e.evidence
            .push(format!("It announced its stop at {}", clock(seen)));
    }
    if let Some(b) = &before {
        let mut v = Vec::new();
        let mut add = |n: &str, x: Option<f64>| {
            if let Some(x) = x {
                v.push(format!("{n} {x:.0}%"));
            }
        };
        add("CPU", b.cpu);
        add("memory", b.mem);
        add("disk", b.disk);
        if let Some(u) = b.uptime_s {
            v.push(format!(
                "running for {}",
                crate::incidents::messages::duration(u, crate::incidents::messages::Lang::En)
            ));
        }
        e.evidence
            .push(format!("Last report at {}: {}", clock(seen), v.join(", ")));
        if b.oom {
            e.evidence
                .push("The kernel ended a process for lack of memory shortly before".into());
        }
    }
    if checks > 0 {
        e.evidence.push(format!(
            "{} of {checks} checks of its monitors succeeded in the last five minutes before",
            checks - failed
        ));
    }
    if others > 0 {
        e.evidence.push(if with_it == 0 {
            format!(
                "{others} other node{} still report{}",
                if others == 1 { "" } else { "s" },
                if others == 1 { "s" } else { "" }
            )
        } else {
            format!("{with_it} of {others} other nodes went silent at the same time")
        });
    }
    if code == "node_silent" {
        e.alternatives = vec![
            "The server is off or restarting".into(),
            "Its network or a firewall blocks the way to this server".into(),
            "The IVM service on it stopped".into(),
        ];
    }
    e.missing
        .push("Its state since then: a silent node cannot be measured".into());
    e.steps = autopsy::steps(code);
    e.commands = vec![
        "systemctl status ivm --no-pager".into(),
        "sudo ivm node status".into(),
        "journalctl -u ivm -n 50 --no-pager".into(),
    ];
    Ok(e)
}

/// What an operator can see on request.
pub struct Subject {
    pub name: String,
    /// Address the node last connected from.
    pub address: Option<std::net::IpAddr>,
    /// `None`: it reports normally.
    pub silent: Option<Explanation>,
    pub last_seen_ms: i64,
    pub life: Life,
}

pub fn subject(c: &Connection, id: i64, now: UnixMillis) -> Result<Subject, String> {
    let a = crate::agents::list(c, now)
        .map_err(|e| e.to_string())?
        .into_iter()
        .find(|a| a.id == id)
        .ok_or("this node no longer exists")?;
    let seen = a.last_seen_ms.ok_or("this node has never reported")?;
    let db = |e: rusqlite::Error| e.to_string();
    Ok(Subject {
        address: a.address.as_deref().and_then(|x| x.parse().ok()),
        silent: match a.state {
            "online" => None,
            _ => Some(explain(c, id, seen).map_err(db)?),
        },
        life: life(c, id).map_err(db)?,
        name: a.name,
        last_seen_ms: seen,
    })
}

pub async fn diagnose(s: Subject) -> Report {
    let mut rep = Report::default();
    let Some(e) = s.silent else {
        rep.verdict = Verdict::Good;
        rep.problem = "The node reports normally.".into();
        rep.explanation.component = s.name;
        if let Some(o) = &s.life.outage {
            rep.explanation
                .evidence
                .push(format!("During its last interruption it saw: {o}"));
        }
        if let Some(off) = s.life.clock_off_ms.filter(|o| o.abs() >= CLOCK_BAD_MS) {
            rep.verdict = Verdict::Warning;
            rep.problem = "The clock of the node is wrong.".into();
            autopsy::set(&mut rep.explanation, "clock", Confidence::High);
            rep.explanation.evidence.push(clock_text(off));
            rep.explanation.steps = autopsy::steps("clock");
        }
        return rep;
    };
    rep.verdict = Verdict::Bad;
    rep.problem = format!("The node has not reported since {}.", clock(s.last_seen_ms));
    rep.explanation = e;
    rep.explanation.component = s.name;
    let Some(ip) = s.address.filter(|a| !crate::probes::forbidden(a)) else {
        return rep;
    };
    let (step, path) = run::route(ip, 5).await;
    rep.add(step);
    let e = &mut rep.explanation;
    if e.cause == "node_silent" {
        match path {
            Path::Open(l) if l < 50.0 => {
                autopsy::set(e, "node_service", Confidence::Medium);
                e.alternatives = vec![
                    "A router in front of the node answers at this address instead of the node"
                        .into(),
                ];
            }
            Path::Refused => autopsy::set(e, "node_unreachable", Confidence::High),
            _ => {
                autopsy::set(e, "node_unreachable", Confidence::Low);
                e.alternatives = vec!["The server runs, but its firewall drops ping".into()];
            }
        }
        e.steps = autopsy::steps(&e.cause);
    }
    rep
}

/// A clock this wrong spoils times and certificates.
pub const CLOCK_BAD_MS: i64 = 30_000;

pub fn clock_text(off: i64) -> String {
    format!(
        "The node's clock is {} s {} this server's",
        off.abs() / 1000,
        if off > 0 { "ahead of" } else { "behind" }
    )
}
