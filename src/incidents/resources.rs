//! Resource rules: the same limits for this server and for every node, each
//! from one table.

use super::rules::{Env, Profile, evidence, simple};
use super::{Signal, Verdict};
use crate::analysis::{Assessment, Cmp, Sustain, assess, subjects, window_values};
use crate::autopsy::{Confidence, Explanation};
use rusqlite::{Connection, OptionalExtension, params};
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
    #[serde(skip)]
    commands: &'static [&'static str],
}

macro_rules! rule {
    ($id:literal, $title:literal, $unit:literal, $dir:tt $open:literal / $rec:literal, $kind:literal, $node:literal, $w:literal / $r:literal, $label:literal, $cause:literal, $steps:expr, $cmds:expr) => {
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
            commands: &$cmds,
        }
    };
    (@ >) => { true };
    (@ <) => { false };
}

pub const RULES: &[Rule] = &[
    rule!("host_cpu", "CPU overloaded", "%", > 90.0 / 75.0, "host.cpu.util", "cpu_pct", 300 / 180, "CPU",
        "One or more processes keep the processor busy.",
        ["Inspect the busiest processes before resizing the server.", "Compare the start time with deployments and scheduled jobs."],
        ["top -b -n 1 -o %CPU | head -n 20", "uptime"]),
    rule!("host_memory", "Low memory", "% available", < 10.0 / 15.0, "host.mem.available_pct", "mem_pct", 300 / 180, "Memory",
        "Processes use nearly all memory.",
        ["Inspect the largest processes.", "Check for a process that grows steadily."],
        ["free -m", "ps aux --sort=-rss | head -n 15"]),
    rule!("host_disk", "Disk almost full", "% used", > 90.0 / 85.0, "host.fs.used_pct", "disk_max_pct", 600 / 300, "Disk",
        "Files fill the filesystem; logs and old packages are common.",
        ["Find what grows. IVM never deletes files."],
        ["df -h", "du -xh --max-depth=2 / 2>/dev/null | sort -h | tail -n 20"]),
    rule!("host_io", "Disk too slow", "% waiting", > 20.0 / 10.0, "host.psi.io_some", "io_psi", 300 / 300, "Disk I/O",
        "Processes wait for the disk.",
        ["Check which processes read and write most.", "Check the disk's health and the provider's limits."],
        ["cat /proc/pressure/io", "vmstat 5 3"]),
    rule!("host_inodes", "Too many files on the disk", "% used", > 90.0 / 85.0, "host.fs.inodes_pct", "inode_pct", 600 / 300, "Inodes",
        "Very many small files; new files fail although space is free.",
        ["Find the directory with the most files."],
        ["df -i"]),
    rule!("host_bandwidth", "Network link near its limit", "% of the link", > 90.0 / 75.0, "host.net.util_pct", "net_util_pct", 300 / 300, "Bandwidth",
        "Traffic is close to the link speed, so packets queue and get lost.",
        ["Check which service causes the traffic.", "Compare with latency and packet loss of the same time."],
        ["ip -s link"]),
    rule!("host_conntrack", "Connection table almost full", "% used", > 85.0 / 70.0, "host.conntrack.used_pct", "conntrack_pct", 180 / 300, "Connection tracking",
        "Too many tracked connections; when the table is full, new ones are dropped.",
        ["Check what opens so many connections.", "Consider a larger limit if memory allows."],
        ["cat /proc/sys/net/netfilter/nf_conntrack_count /proc/sys/net/netfilter/nf_conntrack_max", "ss -s"]),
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
        commands: r.commands.iter().map(|s| (*s).to_string()).collect(),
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
        let list: Vec<String> = match agent {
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
            let w = values(c, r, &from, now - r.window_s * 1000)?;
            let o = assess(&w, r.window_s, step, bad);
            let w = values(c, r, &from, now - r.recover_s * 1000)?;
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
                resource: if subject.is_empty()
                    || matches!(name, "cpu" | "memory" | "io" | "conntrack")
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
    oom(c, env, agent, &who, out)?;
    reboot(c, env, agent, &who, out)
}

fn oom(
    c: &Connection,
    env: &Env<'_>,
    agent: Option<(i64, &str)>,
    who: &str,
    out: &mut Vec<Signal>,
) -> rusqlite::Result<()> {
    let from = env.now - 900_000;
    let v: Vec<Option<f64>> = match agent {
        None => window_values(c, "host.mem.oom_kills", "memory", from)?,
        Some((a, _)) => c
            .prepare_cached("SELECT CAST(json_extract(extra, '$.oom_kills') AS REAL) FROM agent_samples WHERE agent_id = ?1 AND ts_ms >= ?2")?
            .query_map(params![a, from], |r| r.get(0))?
            .collect::<Result<_, _>>()?,
    };
    let known: Vec<f64> = v.into_iter().flatten().collect();
    let kills: f64 = known.iter().sum();
    let next = "Find the killed process in the kernel log.";
    let verdict = if kills > 0.0 {
        Verdict::Bad(simple(
            format!(
                "the kernel ended {kills:.0} process(es) in the last 15 minutes to free memory"
            ),
            next,
            known.len(),
        ))
    } else if known.len() >= 3 {
        Verdict::Good(simple(
            "no process was killed for 15 minutes".into(),
            "",
            known.len(),
        ))
    } else {
        Verdict::Unknown
    };
    out.push(Signal {
        key: format!("host_oom:{who}"),
        rule: "host_oom",
        resource: "Memory".into(),
        severity: "critical",
        explanation: matches!(verdict, Verdict::Bad(_)).then(|| Explanation {
            component: "Memory".into(),
            cause: "host_oom".into(),
            likely_cause:
                "Memory ran out, so the kernel ended a process. A service may be missing now."
                    .into(),
            confidence: Some(Confidence::High),
            steps: vec![next.into(), "Check that all services still run.".into()],
            commands: vec![
                "journalctl -k --since '1 hour ago' | grep -i 'out of memory'".into(),
                "systemctl --failed".into(),
            ],
            ..Default::default()
        }),
        verdict,
        source: agent.map(|a| a.1.to_string()),
        parent: None,
    });
    Ok(())
}

/// How long a restart stays an open notice.
const REBOOT_S: f64 = 900.0;

fn reboot(
    c: &Connection,
    env: &Env<'_>,
    agent: Option<(i64, &str)>,
    who: &str,
    out: &mut Vec<Signal>,
) -> rusqlite::Result<()> {
    let row = |r: &rusqlite::Row<'_>| Ok((r.get::<_, f64>(0)?, r.get::<_, i64>(1)?));
    let last = match agent {
        None => c.query_row("SELECT value, observed_at_ms FROM observations WHERE kind = 'host.uptime' AND value IS NOT NULL ORDER BY observed_at_ms DESC LIMIT 1", [], row),
        Some((a, _)) => c.query_row("SELECT CAST(uptime_s AS REAL), ts_ms FROM agent_samples WHERE agent_id = ?1 AND uptime_s IS NOT NULL ORDER BY ts_ms DESC LIMIT 1", [a], row),
    }
    .optional()?;
    let Some((up, at)) = last.filter(|l| env.now - l.1 < 120_000) else {
        return Ok(());
    };
    // Seen before this start of the system: a restart, not a new server.
    let boot = at - (up * 1000.0) as i64 - 30_000;
    let before: bool = match agent {
        None => c.query_row("SELECT EXISTS(SELECT 1 FROM observations WHERE kind = 'host.uptime' AND value IS NOT NULL AND observed_at_ms < ?1)", [boot], |r| r.get(0)),
        Some((a, _)) => c.query_row("SELECT EXISTS(SELECT 1 FROM agent_samples WHERE agent_id = ?1 AND ts_ms < ?2)", params![a, boot], |r| r.get(0)),
    }?;
    let verdict = if up < REBOOT_S && before {
        Verdict::Bad(simple(
            format!("the system started {:.0} minutes ago", (up / 60.0).max(1.0)),
            "Check why it restarted and that all services run.",
            1,
        ))
    } else {
        Verdict::Good(simple("running for more than 15 minutes".into(), "", 1))
    };
    out.push(Signal {
        key: format!("host_reboot:{who}"),
        rule: "host_reboot",
        resource: "System".into(),
        severity: "warning",
        explanation: matches!(verdict, Verdict::Bad(_)).then(|| Explanation {
            component: "System".into(),
            cause: "host_reboot".into(),
            likely_cause: "The server restarted: planned, by the provider, or after a crash."
                .into(),
            confidence: Some(Confidence::Low),
            steps: vec![
                "Check the end of the previous boot's log.".into(),
                "Check that all services run.".into(),
            ],
            commands: vec![
                "last -x reboot | head -n 5".into(),
                "journalctl -b -1 -n 50".into(),
                "systemctl --failed".into(),
            ],
            ..Default::default()
        }),
        verdict,
        source: agent.map(|a| a.1.to_string()),
        parent: None,
    });
    Ok(())
}
