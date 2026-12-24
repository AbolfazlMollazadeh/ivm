//! Quality of a monitor from its stored results: loss with its uncertainty,
//! latency and jitter against the monitor's own usual values, and the state
//! shown in the interface. Incident rules and the web API use the same
//! assessment, so a list never says "healthy" while an alert says otherwise.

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
         FROM check_results WHERE target_id = ?1 AND family = ?2 AND slot_start_ms >= ?3 - 3600000 AND ts_ms >= ?3 ORDER BY slot_start_ms DESC LIMIT ?4",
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

pub fn latency_shift(rows: &[Check], b: Option<&Baseline>, now: i64) -> Option<Shift> {
    let v: Vec<(i64, f64)> = rows
        .iter()
        .filter(|r| r.outcome == "ok")
        .filter_map(|r| Some((r.ts_ms, r.ms?)))
        .collect();
    b.and_then(|b| shift(&v, now, Some(b.ms), limit(b.ms, b.ms_spread, 25.0)))
}

pub fn jitter_shift(rows: &[Check], b: Option<&Baseline>, now: i64) -> Option<Shift> {
    let v: Vec<(i64, f64)> = rows
        .iter()
        .filter(|r| r.outcome == "ok")
        .filter_map(|r| Some((r.ts_ms, r.jitter_ms?)))
        .collect();
    let usual = b.and_then(|b| Some((b.jitter_ms?, b.jitter_spread?)));
    usual.and_then(|(m, s)| shift(&v, now, Some(m), limit(m, s, 20.0)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::{Db, OpenMode};

    const MIN: i64 = 60_000;
    const T0: i64 = 1_700_000_000_000 / HOUR * HOUR;

    fn setup(interval_s: u32) -> (tempfile::TempDir, Db) {
        let d = tempfile::tempdir().unwrap();
        let mut db = Db::open(&d.path().join("q.db"), OpenMode::ReadWriteMigrate).unwrap();
        let t: crate::targets::NewTarget = serde_json::from_value(serde_json::json!({
            "name": "T", "group": "custom", "protocol": "icmp", "host": "192.0.2.1",
            "families": "v4", "interval_s": interval_s, "timeout_ms": 5000, "approved": true
        }))
        .unwrap();
        crate::targets::add(db.connection_mut(), &t, crate::domain::UnixMillis(0)).unwrap();
        (d, db)
    }

    fn put(c: &Connection, at: i64, outcome: &str, ms: f64, jitter: f64, got: i64) {
        c.execute(
            "INSERT INTO check_results(target_id, family, slot_start_ms, ts_ms, outcome, stage, rtt_avg_ms, jitter_ms, sent, received)
             VALUES (1, 'v4', ?1, ?1, ?2, 'icmp', ?3, ?4, 10, ?5)",
            params![at, outcome, ms, jitter, got],
        )
        .unwrap();
    }

    fn now_loss(c: &Connection, now: i64) -> Loss {
        loss(&recent(c, 1, "v4", 0, 60).unwrap(), now, 60).unwrap()
    }

    /// Trends of latency and jitter.
    fn trends(c: &Connection, now: i64) -> (Shift, Shift) {
        let rows = recent(c, 1, "v4", 0, 60).unwrap();
        let b = baseline(c, 1, "v4", 0, now).unwrap();
        (
            latency_shift(&rows, b.as_ref(), now).unwrap(),
            jitter_shift(&rows, b.as_ref(), now).unwrap(),
        )
    }

    #[test]
    fn heavy_loss_is_never_healthy() {
        // The case of v1.0.6: 40% loss at the default interval was healthy.
        let (_d, db) = setup(60);
        let c = db.connection();
        put(c, T0, "ok", 20.0, 1.0, 6);
        for i in 1..5 {
            put(c, T0 + i * MIN, "ok", 20.0, 1.0, 9);
        }
        let l = now_loss(c, T0 + 4 * MIN + 1000);
        assert_eq!((l.sent, l.lost), (50, 8));
        assert!(l.pct >= 10.0 && l.low > 1.0, "{l:?}");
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
        let (_d, db) = setup(60);
        let c = db.connection();
        for i in 0..600 {
            put(c, T0 + i * MIN, "ok", 40.0 + (i % 5) as f64, 2.0, 10);
        }
        let now = T0 + 600 * MIN;
        assert_eq!(trends(c, now).0.trend, Trend::Normal);
        // Two slow checks among ten.
        put(c, now, "ok", 300.0, 2.0, 10);
        put(c, now + MIN, "ok", 300.0, 2.0, 10);
        assert_ne!(trends(c, now + MIN).0.trend, Trend::Degraded);
        for i in 2..14 {
            put(c, now + i * MIN, "ok", 120.0, 60.0, 10);
        }
        let (l, j) = trends(c, now + 13 * MIN);
        assert_eq!((l.trend, j.trend), (Trend::Degraded, Trend::Degraded));
        assert!((l.usual.unwrap() - 42.0).abs() < 1.5);
        for i in 14..28 {
            put(c, now + i * MIN, "ok", 43.0, 2.0, 10);
        }
        assert_eq!(trends(c, now + 27 * MIN).0.trend, Trend::Normal);
    }
}
