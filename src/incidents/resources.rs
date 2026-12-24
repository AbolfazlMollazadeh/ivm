//! Resource rules: the same limits for this server and for every node, each
//! from one table.

use super::rules::{Env, Profile, because, evidence, simple};
use super::{Signal, Verdict};
use crate::analysis::{Assessment, Cmp, Sustain, assess, subjects, window_values};
use crate::autopsy::{Confidence, Explanation};
use crate::capacity;
use crate::linux::gateway::State;
use rusqlite::{Connection, params};
use serde::Serialize;

/// One adjustable resource rule. `up`: too much is bad; otherwise too little.
#[derive(Debug, Clone, Copy, Serialize)]
pub struct Rule {
    pub id: &'static str,
    pub title: &'static str,
    pub unit: &'static str,
    pub up: bool,
    pub open: f64,
    pub recover: f64,
    #[serde(skip)]
    kind: &'static str,
    /// Column or extra name in `agent_samples`.
    #[serde(skip)]
    node: &'static str,
    #[serde(skip)]
    window_s: i64,
    #[serde(skip)]
    recover_s: i64,
    #[serde(skip)]
    label: &'static str,
    #[serde(skip)]
    cause: &'static str,
    #[serde(skip)]
    steps: &'static [&'static str],
}

macro_rules! rule {
    ($id:literal, $title:literal, $unit:literal, $dir:tt $open:literal / $rec:literal, $kind:literal, $node:literal, $w:literal / $r:literal, $label:literal, $cause:literal, $steps:expr) => {
        Rule {
            id: $id,
            title: $title,
            unit: $unit,
            up: rule!(@ $dir),
            open: $open,
            recover: $rec,
            kind: $kind,
            node: $node,
            window_s: $w,
            recover_s: $r,
            label: $label,
            cause: $cause,
            steps: &$steps,
        }
    };
    (@ >) => { true };
    (@ <) => { false };
}

pub const RULES: &[Rule] = &[
    rule!("host_cpu", "CPU overloaded", "%", > 90.0 / 75.0, "host.cpu.util", "cpu_pct", 300 / 180, "CPU",
        "One or more processes keep the processor busy.",
        ["Inspect the busiest processes before resizing the server.", "Compare the start time with deployments and scheduled jobs."]),
    rule!("host_memory", "Low memory", "% available", < 10.0 / 15.0, "host.mem.available_pct", "mem_pct", 300 / 180, "Memory",
        "Processes use nearly all memory.",
        ["Inspect the largest processes.", "Check for a process that grows steadily."]),
    rule!("host_disk", "Disk almost full", "% used", > 90.0 / 85.0, "host.fs.used_pct", "disk_max_pct", 600 / 300, "Disk",
        "Files fill the filesystem; logs and old packages are common.",
        ["Find what grows. IVM never deletes files."]),
    rule!("host_io", "Disk too slow", "% waiting", > 20.0 / 10.0, "host.psi.io_some", "io_psi", 300 / 300, "Disk I/O",
        "Processes wait for the disk.",
        ["Check which processes read and write most.", "Check the disk's health and the provider's limits."]),
    rule!("host_bandwidth", "Network link near its limit", "% of the link", > 90.0 / 75.0, "host.net.util_pct", "net_util_pct", 300 / 300, "Bandwidth",
        "Traffic is close to the link speed, so packets queue and get lost.",
        ["Check which service causes the traffic.", "Compare with latency and packet loss of the same time."]),
];

pub(super) const NODE_SAMPLE_S: i64 = 30;

/// Where readings come from.
enum From<'a> {
    Mother { subject: &'a str },
    Node { agent: i64 },
}

fn values(c: &Connection, r: &Rule, f: &From<'_>, from: i64) -> rusqlite::Result<Vec<Option<f64>>> {
    match f {
        From::Mother { subject } => window_values(c, r.kind, subject, from),
        From::Node { agent } => {
            // Names come from RULES, never from input. Memory is reported as
            // used; the rule speaks of available.
            let expr = match r.node {
                "mem_pct" => "100.0 - mem_pct".into(),
                "cpu_pct" => "cpu_pct".into(),
                "disk_max_pct" => {
                    "COALESCE(json_extract(extra, '$.disk_max_pct'), disk_pct)".into()
                }
                x => format!("json_extract(extra, '$.{x}')"),
            };
            let mut st = c.prepare_cached(&format!(
                "SELECT CAST({expr} AS REAL) FROM agent_samples WHERE agent_id = ?1 AND ts_ms >= ?2 ORDER BY ts_ms"
            ))?;
            st.query_map(params![agent, from], |r| r.get(0))?.collect()
        }
    }
}

fn explanation(r: &Rule, a: &Assessment, now: Option<f64>) -> Explanation {
    let mut e = Explanation {
        component: r.title.into(),
        cause: r.id.into(),
        likely_cause: r.cause.into(),
        confidence: Some(Confidence::Medium),
        steps: r.steps.iter().map(|s| (*s).to_string()).collect(),
        ..Default::default()
    };
    if let (Some(lo), Some(hi)) = (a.min, a.max) {
        e.evidence.push(format!(
            "Between {lo:.1} and {hi:.1} {} over {} minutes",
            r.unit,
            a.window_s / 60
        ));
    }
    if let Some(steal) = now.filter(|s| r.id == "host_cpu" && *s >= 15.0) {
        e.likely_cause =
            "The hypervisor gives this virtual server less processor time than it asks for.".into();
        e.evidence.push(format!(
            "{steal:.0}% of the time is taken by the hypervisor"
        ));
    }
    e
}

/// Evaluate all resource rules of one source. `agent` is its id and name.
pub fn signals(
    c: &Connection,
    env: &Env<'_>,
    p: &Profile,
    agent: Option<(i64, &str)>,
    out: &mut Vec<Signal>,
) -> rusqlite::Result<()> {
    let now = env.now;
    let who = agent.map_or(env.observer.to_string(), |a| format!("agent-{}", a.0));
    let steal: Vec<Option<f64>> = match agent {
        None => window_values(c, "host.cpu.steal", "cpu", now - 120_000)?,
        Some((a, _)) => c
            .prepare_cached("SELECT CAST(extra ->> 'cpu_steal' AS REAL) FROM agent_samples WHERE agent_id = ?1 AND ts_ms >= ?2 ORDER BY ts_ms")?
            .query_map(params![a, now - 120_000], |r| r.get(0))?
            .collect::<Result<_, _>>()?,
    };
    let steal = steal.into_iter().flatten().next_back();
    for r in RULES {
        let (open, recover) = p.limits(r);
        // A capacity entered by the operator counts for the whole server.
        let entered = match r.id {
            "host_bandwidth" => capacity::entered(c, agent.map(|a| a.0))?,
            _ => None,
        };
        let list: Vec<String> = match agent {
            None if entered.is_some() => vec!["link".into()],
            None => subjects(c, r.kind)?
                .into_iter()
                .filter(|s| r.id != "host_cpu" || s == "cpu")
                // Loopback and virtual links repeat what physical ones count.
                .filter(|s| !s.contains('|') || s.ends_with("|physical"))
                .collect(),
            Some(_) => vec![String::new()],
        };
        let step = match agent {
            Some(_) => NODE_SAMPLE_S,
            // Readings of `host::stack` are taken once a minute.
            None if matches!(r.id, "host_cpu" | "host_memory" | "host_disk" | "host_io") => {
                env.interval_s
            }
            None if entered.is_some() => env.interval_s,
            None => 60,
        };
        for subject in list {
            let from = match agent {
                None => From::Mother { subject: &subject },
                Some((a, _)) => From::Node { agent: a },
            };
            let bad = if r.up {
                Cmp::AtLeast(open)
            } else {
                Cmp::AtMost(open)
            };
            let good = if r.up {
                Cmp::AtMost(recover)
            } else {
                Cmp::AtLeast(recover)
            };
            let read = |from_ms: i64| match entered {
                Some(limit) => Ok(capacity::window(c, agent.map(|a| a.0), from_ms)?
                    .into_iter()
                    .map(|v| v.map(|v| 100.0 * v / limit))
                    .collect()),
                None => values(c, r, &from, from_ms),
            };
            let w = read(now - r.window_s * 1000)?;
            let o = assess(&w, r.window_s, step, bad);
            let w = read(now - r.recover_s * 1000)?;
            let g = assess(&w, r.recover_s, step, good);
            let verdict = if o.state == Sustain::Sustained {
                Verdict::Bad(evidence(
                    &o,
                    r.unit,
                    format!("{} readings crossed {}", o.observations, o.threshold),
                    r.steps[0],
                ))
            } else if g.state == Sustain::Sustained {
                Verdict::Good(evidence(&g, r.unit, String::new(), ""))
            } else {
                Verdict::Unknown
            };
            let name = subject.split('|').next().unwrap_or("");
            out.push(Signal {
                key: match agent {
                    None => format!("{}:{who}:{subject}", r.id),
                    Some(_) => format!("{}:{who}", r.id),
                },
                rule: r.id,
                resource: if subject.is_empty() || matches!(name, "cpu" | "memory" | "io" | "link")
                {
                    r.label.into()
                } else {
                    format!("{} {name}", r.label)
                },
                severity: "warning",
                explanation: matches!(verdict, Verdict::Bad(_)).then(|| explanation(r, &o, steal)),
                verdict,
                source: agent.map(|a| a.1.to_string()),
                parent: None,
            });
        }
    }
    traffic(c, env, agent, &who, out)?;
    gateway(c, env, agent, out)
}

/// Traffic far above what this server usually has at its busiest.
fn traffic(
    c: &Connection,
    env: &Env<'_>,
    agent: Option<(i64, &str)>,
    who: &str,
    out: &mut Vec<Signal>,
) -> rusqlite::Result<()> {
    let id = agent.map(|a| a.0);
    let Some(usual) = capacity::usual(c, id, env.now)? else {
        return Ok(());
    };
    let step = agent.map_or(env.interval_s, |_| NODE_SAMPLE_S);
    let limit = capacity::unusual_above(usual);
    let w = capacity::window(c, id, env.now - 600_000)?;
    let high = assess(&w, 600, step, Cmp::AtLeast(limit));
    let normal = assess(&w, 600, step, Cmp::AtMost(limit * 0.7));
    let verdict = if high.state == Sustain::Sustained {
        let mut e = evidence(
            &high,
            "Mbps",
            format!("the busiest times of the last week reach {usual:.0} Mbps"),
            "Check which service causes the traffic.",
        );
        e.threshold = format!(">= {limit:.0}");
        Verdict::Bad(e)
    } else if normal.state == Sustain::Sustained {
        Verdict::Good(evidence(&normal, "Mbps", String::new(), ""))
    } else {
        Verdict::Unknown
    };
    out.push(Signal {
        key: format!("host_traffic:{who}"),
        rule: "host_traffic",
        resource: "Network traffic".into(),
        severity: "warning",
        explanation: matches!(verdict, Verdict::Bad(_)).then(|| {
            let mut e = because("Network traffic", "traffic_unusual", Confidence::Low);
            e.evidence.push(format!(
                "At least {:.0} Mbps for 10 minutes; usually up to {usual:.0} Mbps",
                high.min.unwrap_or_default()
            ));
            e
        }),
        verdict,
        source: agent.map(|a| a.1.to_string()),
        parent: None,
    });
    Ok(())
}

/// Newest first.
fn gateway_states(c: &Connection, agent: Option<i64>, from: i64) -> rusqlite::Result<Vec<State>> {
    let v: Vec<Option<f64>> = match agent {
        None => window_values(c, "host.gw.state", "gateway", from)?,
        Some(a) => c
            .prepare_cached("SELECT CAST(extra ->> 'gw_state' AS REAL) FROM agent_samples WHERE agent_id = ?1 AND ts_ms >= ?2 ORDER BY ts_ms")?
            .query_map(params![a, from], |r| r.get(0))?
            .collect::<Result<_, _>>()?,
    };
    Ok(v.into_iter().flatten().rev().map(State::of).collect())
}

/// What the gateway says about an outage of everything behind it.
pub(super) fn gateway_note(
    c: &Connection,
    agent: Option<i64>,
    now: i64,
) -> rusqlite::Result<Option<String>> {
    Ok(match gateway_states(c, agent, now - 150_000)?.first() {
        Some(State::Answers) => {
            Some("The default gateway answers, so the problem lies behind it".into())
        }
        Some(State::Silent) => Some(
            "The default gateway is present but ignores ping; the problem probably lies behind it"
                .into(),
        ),
        _ => None,
    })
}

fn gateway(
    c: &Connection,
    env: &Env<'_>,
    agent: Option<(i64, &str)>,
    out: &mut Vec<Signal>,
) -> rusqlite::Result<()> {
    let id = agent.map(|a| a.0);
    // Three looks, one a minute; a node repeats each in two reports.
    let states = gateway_states(c, id, env.now - 200_000)?;
    let enough = if agent.is_some() { 6 } else { 3 };
    let Some(newest) = states.first().copied() else {
        return Ok(());
    };
    // A server without a default route (IPv6 only, a closed network) never
    // had a gateway to lose.
    let lost = newest != State::NoRoute
        || gateway_states(c, id, env.now - 86_400_000)?
            .iter()
            .any(|s| matches!(s, State::Answers | State::Silent));
    let verdict = if states.len() >= enough && states.iter().all(|s| s.failed()) && lost {
        Verdict::Bad(simple(
            match newest {
                State::NoRoute => "the server has no default route any more".into(),
                _ => "the gateway does not answer on the local network".into(),
            },
            "Check the server's network interface and its provider.",
            states.len(),
        ))
    } else if states.len() >= 2
        && states[..2]
            .iter()
            .all(|s| matches!(s, State::Answers | State::Silent))
    {
        Verdict::Good(simple("the gateway is there".into(), "", states.len()))
    } else {
        Verdict::Unknown
    };
    let code = match newest {
        State::NoRoute => "gateway_no_route",
        _ => "gateway_gone",
    };
    out.push(Signal {
        key: super::rules::gateway_key(id, env),
        rule: "gateway",
        resource: "Default gateway".into(),
        severity: "critical",
        explanation: matches!(verdict, Verdict::Bad(_))
            .then(|| because("Default gateway", code, Confidence::High)),
        verdict,
        source: agent.map(|a| a.1.to_string()),
        parent: None,
    });
    Ok(())
}
