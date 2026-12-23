//! Quality of a monitor from its stored results: loss with its uncertainty,
//! latency and jitter against the monitor's own usual values, and the state
//! shown in the interface. Incident rules and the web API use the same
//! assessment, so a list never says "healthy" while an alert says otherwise.

use crate::targets::{Target, TargetError};
use rusqlite::{Connection, OptionalExtension, params};
use serde::Serialize;

/// Packets needed before a loss rate is judged at all.
pub const MIN_PACKETS: i64 = 20;
const HOUR: i64 = 3_600_000;

#[derive(Debug, Clone, PartialEq)]
pub struct Check {
    pub slot_ms: i64,
    pub ts_ms: i64,
    pub outcome: String,
    pub stage: String,
    pub reason: Option<String>,
    pub ms: Option<f64>,
    pub jitter_ms: Option<f64>,
    pub sent: i64,
    pub received: i64,
    pub facts: Option<String>,
}

impl Check {
    pub fn fact(&self, name: &str) -> Option<f64> {
        let v: serde_json::Value = serde_json::from_str(self.facts.as_deref()?).ok()?;
        v.get(name)?.as_f64()
    }
}

/// Newest first, only results of what the monitor measures now.
pub fn recent(
    c: &Connection,
    target: i64,
    family: &str,
    since: i64,
    limit: u32,
) -> rusqlite::Result<Vec<Check>> {
    let mut st = c.prepare_cached(
        "SELECT slot_start_ms, ts_ms, outcome, stage, reason, COALESCE(rtt_avg_ms, latency_ms), jitter_ms, IFNULL(sent, 0), IFNULL(received, 0), facts
         FROM check_results WHERE target_id = ?1 AND family = ?2 AND ts_ms >= ?3 ORDER BY slot_start_ms DESC LIMIT ?4",
    )?;
    st.query_map(params![target, family, since, limit], |r| {
        Ok(Check {
            slot_ms: r.get(0)?,
            ts_ms: r.get(1)?,
            outcome: r.get(2)?,
            stage: r.get(3)?,
            reason: r.get(4)?,
            ms: r.get(5)?,
            jitter_ms: r.get(6)?,
            sent: r.get(7)?,
            received: r.get(8)?,
            facts: r.get(9)?,
        })
    })?
    .collect()
}

// ------------------------------------------------------------------- loss

/// 90% Wilson interval of a loss rate, in percent.
pub fn loss_interval(lost: i64, sent: i64) -> (f64, f64) {
    let (n, p, z) = (sent as f64, lost as f64 / sent as f64, 1.645);
    let mid = p + z * z / (2.0 * n);
    let half = z * (p * (1.0 - p) / n + z * z / (4.0 * n * n)).sqrt();
    let d = 1.0 + z * z / n;
    (
        100.0 * ((mid - half) / d).max(0.0),
        100.0 * ((mid + half) / d).min(1.0),
    )
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Loss {
    pub pct: f64,
    pub low: f64,
    pub high: f64,
    pub sent: i64,
    pub lost: i64,
    pub window_s: i64,
}

/// Loss over the last five minutes, or over as many checks as it takes to
/// have enough packets (at most half an hour). `None`: too few to judge.
pub fn loss(rows: &[Check], now: i64, interval_s: i64) -> Option<Loss> {
    let mut span = 300.max(interval_s * 3 / 2);
    loop {
        let (sent, got) = rows
            .iter()
            .filter(|r| now - r.ts_ms <= span * 1000)
            .fold((0, 0), |a, r| (a.0 + r.sent, a.1 + r.received));
        if sent >= MIN_PACKETS {
            let lost = (sent - got).max(0);
            let (low, high) = loss_interval(lost, sent);
            return Some(Loss {
                pct: 100.0 * lost as f64 / sent as f64,
                low,
                high,
                sent,
                lost,
                window_s: span,
            });
        }
        if span >= 1800 {
            return None;
        }
        span = (span * 2).min(1800);
    }
}

// ---------------------------------------------------------------- baseline

/// Usual values of a monitor: medians and their spread (median absolute
/// deviation, scaled to compare with a standard deviation).
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Baseline {
    pub checks: i64,
    pub ms: f64,
    pub ms_spread: f64,
    pub jitter_ms: Option<f64>,
    pub jitter_spread: Option<f64>,
}

/// Successful checks needed before anything is called usual.
pub const MIN_BASELINE: usize = 30;

pub fn median(v: &mut [f64]) -> Option<f64> {
    if v.is_empty() {
        return None;
    }
    v.sort_by(f64::total_cmp);
    let m = v.len() / 2;
    Some(if v.len() % 2 == 1 {
        v[m]
    } else {
        (v[m - 1] + v[m]) / 2.0
    })
}

fn center(v: &mut [f64]) -> Option<(f64, f64)> {
    let m = median(v)?;
    let mut d: Vec<f64> = v.iter().map(|x| (x - m).abs()).collect();
    Some((m, 1.4826 * median(&mut d)?))
}

/// The baseline from the last seven days without the newest two hours (so a
/// problem does not become usual while it lasts), kept for half an hour. A
/// new monitor uses what it has, except its newest 15 minutes.
pub fn baseline(
    c: &Connection,
    target: i64,
    family: &str,
    since: i64,
    now: i64,
) -> rusqlite::Result<Option<Baseline>> {
    let row = |r: &rusqlite::Row<'_>| {
        Ok((
            r.get::<_, i64>(0)?,
            Baseline {
                checks: r.get(1)?,
                ms: r.get(2)?,
                ms_spread: r.get(3)?,
                jitter_ms: r.get(4)?,
                jitter_spread: r.get(5)?,
            },
        ))
    };
    let kept = c
        .query_row(
            "SELECT computed_ms, checks, ms, ms_spread, jitter_ms, jitter_spread FROM baselines WHERE target_id = ?1 AND family = ?2",
            params![target, family],
            row,
        )
        .optional()?;
    if let Some((at, b)) = kept
        && at >= since
        && (0..HOUR / 2).contains(&(now - at))
    {
        return Ok(Some(b));
    }
    let read = |from: i64, to: i64| -> rusqlite::Result<Vec<(f64, Option<f64>)>> {
        let mut st = c.prepare_cached(
            "SELECT COALESCE(rtt_avg_ms, latency_ms), jitter_ms FROM check_results
             WHERE target_id = ?1 AND family = ?2 AND slot_start_ms >= ?3 AND slot_start_ms < ?4
               AND outcome = 'ok' AND COALESCE(rtt_avg_ms, latency_ms) IS NOT NULL",
        )?;
        st.query_map(params![target, family, from, to], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })?
        .collect()
    };
    let from = since.max(now - 168 * HOUR);
    let mut rows = read(from, now - 2 * HOUR)?;
    if rows.len() < MIN_BASELINE {
        rows = read(from, now - HOUR / 4)?;
    }
    if rows.len() < MIN_BASELINE {
        return Ok(None);
    }
    let mut lat: Vec<f64> = rows.iter().map(|r| r.0).collect();
    let mut jit: Vec<f64> = rows.iter().filter_map(|r| r.1).collect();
    let Some((ms, ms_spread)) = center(&mut lat) else {
        return Ok(None);
    };
    let j = (jit.len() >= MIN_BASELINE)
        .then(|| center(&mut jit))
        .flatten();
    let b = Baseline {
        checks: rows.len() as i64,
        ms,
        ms_spread,
        jitter_ms: j.map(|j| j.0),
        jitter_spread: j.map(|j| j.1),
    };
    c.execute(
        "INSERT OR REPLACE INTO baselines(target_id, family, computed_ms, checks, ms, ms_spread, jitter_ms, jitter_spread) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        params![target, family, now, b.checks, b.ms, b.ms_spread, b.jitter_ms, b.jitter_spread],
    )?;
    Ok(Some(b))
}

// ------------------------------------------------------------- degradation

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Trend {
    /// Persistently above the limit.
    Degraded,
    /// Clearly back below it.
    Normal,
    /// A single spike, in between, or too little data.
    Unclear,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Shift {
    pub trend: Trend,
    pub now: f64,
    pub usual: Option<f64>,
    pub limit: f64,
    pub checks: usize,
    pub window_s: i64,
}

/// Compare the newest checks (at least five, at least ten minutes) with a
/// limit. Persistent means: the median and four of five values are above it.
/// Normal needs the median below three quarters of the way back.
fn shift(v: &[(i64, f64)], now: i64, usual: Option<f64>, limit: f64) -> Option<Shift> {
    let n = v.iter().filter(|x| now - x.0 <= 600_000).count().max(5);
    let w: Vec<f64> = v.iter().take(n).map(|x| x.1).collect();
    if w.len() < 5 {
        return None;
    }
    let above = w.iter().filter(|x| **x > limit).count();
    let mid = median(&mut w.clone())?;
    let back = usual.map_or(limit * 0.8, |u| u + (limit - u) * 0.75);
    Some(Shift {
        trend: if mid > limit && above * 5 >= w.len() * 4 {
            Trend::Degraded
        } else if mid <= back {
            Trend::Normal
        } else {
            Trend::Unclear
        },
        now: mid,
        usual,
        limit,
        checks: w.len(),
        window_s: (now - v[w.len() - 1].0) / 1000,
    })
}

/// How far above usual counts: half as much again, five spreads, and never
/// less than `floor` ms (below that nobody notices).
fn limit(usual: f64, spread: f64, floor: f64) -> f64 {
    usual + (usual * 0.5).max(5.0 * spread).max(floor)
}

pub fn latency_shift(t: &Target, rows: &[Check], b: Option<&Baseline>, now: i64) -> Option<Shift> {
    let v: Vec<(i64, f64)> = rows
        .iter()
        .filter(|r| r.outcome == "ok")
        .filter_map(|r| Some((r.ts_ms, r.ms?)))
        .collect();
    match (t.options.warn_ms, b) {
        (Some(w), _) => shift(&v, now, b.map(|b| b.ms), f64::from(w)),
        (None, Some(b)) => shift(&v, now, Some(b.ms), limit(b.ms, b.ms_spread, 25.0)),
        _ => None,
    }
}

pub fn jitter_shift(t: &Target, rows: &[Check], b: Option<&Baseline>, now: i64) -> Option<Shift> {
    let v: Vec<(i64, f64)> = rows
        .iter()
        .filter(|r| r.outcome == "ok")
        .filter_map(|r| Some((r.ts_ms, r.jitter_ms?)))
        .collect();
    let usual = b.and_then(|b| Some((b.jitter_ms?, b.jitter_spread?)));
    match (t.options.warn_jitter_ms, usual) {
        (Some(w), _) => shift(&v, now, usual.map(|u| u.0), f64::from(w)),
        (None, Some((m, s))) => shift(&v, now, Some(m), limit(m, s, 20.0)),
        _ => None,
    }
}

// ------------------------------------------------------------------ states

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    Healthy,
    Degraded,
    Failed,
    /// Cannot be measured from this source (no IPv6, no ICMP permission).
    Unsupported,
    Unknown,
    /// No recent result although the source is connected.
    Stale,
    SourceOffline,
    Maintenance,
    Disabled,
    Waiting,
}

/// What is known about the source of a monitor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Source {
    pub offline: bool,
    /// The node runs a release that knows this monitor type.
    pub capable: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct Quality {
    pub state: State,
    /// Short machine-readable causes of `degraded`.
    pub why: Vec<&'static str>,
    pub loss: Option<Loss>,
    pub latency: Option<Shift>,
    pub jitter: Option<Shift>,
    pub baseline: Option<Baseline>,
    /// Share of successful checks of the last 20 measured ones.
    pub success_pct: Option<f64>,
    pub cert_days: Option<f64>,
}

const NOT_MEASURABLE: &[&str] = &[
    "family_unavailable",
    "icmp_not_permitted",
    "icmp_socket_unavailable",
    "forbidden_destination",
    "port_missing",
    "no_resolver",
];

/// Days before expiry at which a certificate is a warning.
pub fn cert_warning(t: &Target) -> f64 {
    f64::from(t.options.warn_cert_days.unwrap_or(14))
}

/// Loss above which a monitor is degraded.
pub fn loss_warning(t: &Target, default: f64) -> f64 {
    t.options.warn_loss_pct.map_or(default, f64::from)
}

pub fn assess(
    c: &Connection,
    t: &Target,
    family: &str,
    src: Source,
    maintenance: bool,
    now: i64,
) -> Result<Quality, TargetError> {
    let since = crate::targets::measured_from(c, t.id)?;
    let rows = recent(c, t.id, family, since, 60)?;
    let b = baseline(c, t.id, family, since, now)?;
    let measured: Vec<bool> = rows
        .iter()
        .filter(|r| r.outcome != "unknown")
        .take(20)
        .map(|r| r.outcome == "ok")
        .collect();
    let mut q = Quality {
        state: State::Healthy,
        why: Vec::new(),
        loss: loss(&rows, now, i64::from(t.interval_s)),
        latency: latency_shift(t, &rows, b.as_ref(), now),
        jitter: jitter_shift(t, &rows, b.as_ref(), now),
        baseline: b,
        success_pct: (!measured.is_empty()).then(|| {
            100.0 * measured.iter().filter(|x| **x).count() as f64 / measured.len() as f64
        }),
        cert_days: rows.first().and_then(|r| r.fact("cert_days")),
    };
    let fresh_ms = t.fresh_ms();
    let no_way = |r: &Check| {
        r.outcome == "unknown"
            && r.reason
                .as_deref()
                .is_some_and(|x| NOT_MEASURABLE.contains(&x))
    };
    q.state = if !t.enabled {
        State::Disabled
    } else if !src.capable {
        State::Unsupported
    } else if src.offline {
        State::SourceOffline
    } else if maintenance {
        State::Maintenance
    } else {
        match rows.first() {
            None => State::Waiting,
            // Tried less often on purpose, so it may be older.
            Some(r) if no_way(r) && now - r.ts_ms <= fresh_ms * crate::checks::SLOW_FACTOR => {
                State::Unsupported
            }
            Some(r) if now - r.ts_ms > fresh_ms => State::Stale,
            Some(r) if r.outcome == "unknown" => State::Unknown,
            Some(r) if r.outcome == "failed" => State::Failed,
            Some(_) => {
                if q.loss
                    .is_some_and(|l| l.pct >= loss_warning(t, 5.0) && l.low > 1.0)
                {
                    q.why.push("loss");
                }
                // One check alone can already show heavy loss.
                if let Some(r) = rows.first()
                    && r.sent >= 5
                    && r.received * 10 <= r.sent * 7
                    && !q.why.contains(&"loss")
                {
                    q.why.push("loss");
                }
                if q.latency.is_some_and(|s| s.trend == Trend::Degraded) {
                    q.why.push("latency");
                }
                if q.jitter.is_some_and(|s| s.trend == Trend::Degraded) {
                    q.why.push("jitter");
                }
                if measured.len() >= 5
                    && measured.iter().filter(|x| !**x).count() * 10 >= measured.len()
                {
                    q.why.push("intermittent");
                }
                if q.cert_days.is_some_and(|d| d < cert_warning(t)) {
                    q.why.push("certificate");
                }
                if q.why.is_empty() {
                    State::Healthy
                } else {
                    State::Degraded
                }
            }
        }
    };
    Ok(q)
}

// ------------------------------------------------------- time-of-day pattern

/// Hours of the day (UTC) in which a monitor is regularly worse.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Recurring {
    pub hour_utc: u8,
    pub days: usize,
    pub ms: f64,
    pub usual_ms: f64,
}

/// An hour counts when on at least four days, and on most measured days, its
/// median was above the limit of the whole period.
pub fn recurring(
    c: &Connection,
    target: i64,
    family: &str,
    since: i64,
    now: i64,
) -> rusqlite::Result<Vec<Recurring>> {
    let mut st = c.prepare(
        "SELECT slot_start_ms, COALESCE(rtt_avg_ms, latency_ms) FROM check_results
         WHERE target_id = ?1 AND family = ?2 AND slot_start_ms >= ?3 AND outcome = 'ok'
           AND COALESCE(rtt_avg_ms, latency_ms) IS NOT NULL",
    )?;
    let rows: Vec<(i64, f64)> = st
        .query_map(
            params![target, family, since.max(now - 14 * 24 * HOUR)],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?
        .collect::<Result<_, _>>()?;
    let mut all: Vec<f64> = rows.iter().map(|r| r.1).collect();
    let Some((usual, spread)) = center(&mut all) else {
        return Ok(Vec::new());
    };
    let line = limit(usual, spread, 25.0);
    let mut by: std::collections::BTreeMap<(i64, i64), Vec<f64>> = Default::default();
    for (t, v) in rows {
        by.entry((t.div_euclid(HOUR).rem_euclid(24), t.div_euclid(24 * HOUR)))
            .or_default()
            .push(v);
    }
    let mut out = Vec::new();
    for h in 0..24 {
        let mut days: Vec<f64> = by
            .iter_mut()
            .filter(|(k, v)| k.0 == h && v.len() >= 3)
            .filter_map(|(_, v)| median(v))
            .collect();
        let bad = days.iter().filter(|m| **m > line).count();
        if bad >= 4 && bad * 3 >= days.len() * 2 {
            out.push(Recurring {
                hour_utc: h as u8,
                days: bad,
                ms: median(&mut days).unwrap_or_default(),
                usual_ms: usual,
            });
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::{Db, OpenMode};

    const MIN: i64 = 60_000;
    const T0: i64 = 1_700_000_000_000 / HOUR * HOUR;

    fn setup(interval_s: u32) -> (tempfile::TempDir, Db, Target) {
        let d = tempfile::tempdir().unwrap();
        let mut db = Db::open(&d.path().join("q.db"), OpenMode::ReadWriteMigrate).unwrap();
        let t: crate::targets::NewTarget = serde_json::from_value(serde_json::json!({
            "name": "T", "group": "custom", "protocol": "icmp", "host": "192.0.2.1",
            "families": "v4", "interval_s": interval_s, "timeout_ms": 5000, "approved": true
        }))
        .unwrap();
        crate::targets::add(db.connection_mut(), &t, crate::domain::UnixMillis(0)).unwrap();
        let t = crate::targets::list(db.connection()).unwrap().remove(0);
        (d, db, t)
    }

    fn put(c: &Connection, at: i64, outcome: &str, ms: f64, jitter: f64, got: i64) {
        c.execute(
            "INSERT INTO check_results(target_id, family, slot_start_ms, ts_ms, outcome, stage, rtt_avg_ms, jitter_ms, sent, received)
             VALUES (1, 'v4', ?1, ?1, ?2, 'icmp', ?3, ?4, 10, ?5)",
            params![at, outcome, ms, jitter, got],
        )
        .unwrap();
    }

    const ON: Source = Source {
        offline: false,
        capable: true,
    };

    #[test]
    fn heavy_loss_is_never_healthy() {
        // The case of v1.0.6: 40% loss at the default interval was healthy.
        let (_d, db, t) = setup(60);
        let c = db.connection();
        put(c, T0, "ok", 20.0, 1.0, 6);
        let q = assess(c, &t, "v4", ON, false, T0 + 1000).unwrap();
        assert_eq!(
            (q.state, q.why.as_slice()),
            (State::Degraded, &["loss"][..])
        );
        for i in 1..5 {
            put(c, T0 + i * MIN, "ok", 20.0, 1.0, 9);
        }
        let q = assess(c, &t, "v4", ON, false, T0 + 4 * MIN + 1000).unwrap();
        assert_eq!(q.state, State::Degraded, "{q:?}");
        assert_eq!(q.loss.unwrap().sent, 50);
        // One lost packet in fifty is not a degradation.
        let (lo, hi) = loss_interval(1, 50);
        assert!(lo < 1.0 && hi < 10.0, "{lo} {hi}");
        // Long intervals look further back instead of never deciding.
        let far = |i: i64| Check {
            slot_ms: 0,
            ts_ms: T0 - i * 300_000,
            outcome: "ok".into(),
            stage: String::new(),
            reason: None,
            ms: None,
            jitter_ms: None,
            sent: 10,
            received: 6,
            facts: None,
        };
        let l = loss(&(0..6).map(far).collect::<Vec<_>>(), T0, 300).unwrap();
        assert!((l.pct - 40.0).abs() < 0.1);
        assert!(
            loss(&[far(0)], T0, 300).is_none(),
            "ten packets are too few"
        );
    }

    #[test]
    fn a_persistent_rise_is_degraded_and_a_spike_is_not() {
        let (_d, db, t) = setup(60);
        let c = db.connection();
        for i in 0..600 {
            put(c, T0 + i * MIN, "ok", 40.0 + (i % 5) as f64, 2.0, 10);
        }
        let now = T0 + 600 * MIN;
        assert_eq!(
            assess(c, &t, "v4", ON, false, now).unwrap().state,
            State::Healthy
        );
        // Two slow checks among ten.
        put(c, now, "ok", 300.0, 2.0, 10);
        put(c, now + MIN, "ok", 300.0, 2.0, 10);
        let q = assess(c, &t, "v4", ON, false, now + MIN).unwrap();
        assert_ne!(q.latency.unwrap().trend, Trend::Degraded, "{q:?}");
        for i in 2..14 {
            put(c, now + i * MIN, "ok", 120.0, 60.0, 10);
        }
        let q = assess(c, &t, "v4", ON, false, now + 13 * MIN).unwrap();
        assert_eq!(q.why, ["latency", "jitter"], "{q:?}");
        assert!((q.latency.unwrap().usual.unwrap() - 42.0).abs() < 1.5);
        for i in 14..28 {
            put(c, now + i * MIN, "ok", 43.0, 2.0, 10);
        }
        let q = assess(c, &t, "v4", ON, false, now + 27 * MIN).unwrap();
        assert_eq!(
            (q.state, q.latency.unwrap().trend),
            (State::Healthy, Trend::Normal)
        );
    }

    #[test]
    fn states_never_turn_missing_data_into_health() {
        let (_d, db, mut t) = setup(60);
        let c = db.connection();
        let at = |t: &Target, src, m, now| assess(c, t, "v4", src, m, now).unwrap().state;
        assert_eq!(at(&t, ON, false, T0), State::Waiting);
        put(c, T0, "ok", 20.0, 1.0, 10);
        assert_eq!(at(&t, ON, false, T0 + MIN), State::Healthy);
        assert_eq!(at(&t, ON, false, T0 + 4 * MIN), State::Stale);
        // A node reports every 30 s: what waits there is not stale yet.
        let mut quick = t.clone();
        quick.interval_s = 10;
        assert_eq!(at(&quick, ON, false, T0 + 45_000), State::Stale);
        quick.agent_id = Some(1);
        assert_eq!(at(&quick, ON, false, T0 + 45_000), State::Healthy);
        assert_eq!(at(&quick, ON, false, T0 + 65_000), State::Stale);
        assert_eq!(at(&t, ON, true, T0 + MIN), State::Maintenance);
        let off = Source {
            offline: true,
            ..ON
        };
        assert_eq!(at(&t, off, false, T0 + MIN), State::SourceOffline);
        let old = Source {
            capable: false,
            ..ON
        };
        assert_eq!(at(&t, old, false, T0 + MIN), State::Unsupported);
        put(c, T0 + 5 * MIN, "failed", 0.0, 0.0, 0);
        assert_eq!(at(&t, ON, false, T0 + 5 * MIN), State::Failed);
        c.execute("INSERT INTO check_results(target_id, family, slot_start_ms, ts_ms, outcome, stage, reason) VALUES (1,'v4',?1,?1,'unknown','icmp','icmp_not_permitted')", [T0 + 6 * MIN]).unwrap();
        assert_eq!(at(&t, ON, false, T0 + 11 * MIN), State::Unsupported);
        t.enabled = false;
        assert_eq!(at(&t, ON, false, T0 + 11 * MIN), State::Disabled);
    }

    #[test]
    fn a_daily_busy_hour_is_found() {
        let (_d, db, _t) = setup(600);
        let c = db.connection();
        let day0 = T0 / (24 * HOUR) * 24 * HOUR;
        for i in 0..(7 * 144) {
            let at = day0 + i * 10 * MIN;
            let h = at.div_euclid(HOUR).rem_euclid(24);
            put(c, at, "ok", if h == 20 { 180.0 } else { 40.0 }, 1.0, 10);
        }
        let r = recurring(c, 1, "v4", 0, day0 + 7 * 24 * HOUR).unwrap();
        assert_eq!(r.len(), 1, "{r:?}");
        assert_eq!((r[0].hour_utc, r[0].days), (20, 7));
    }
}
