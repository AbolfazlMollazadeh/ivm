//! Configuration and feed history for the subscription board and detail
//! pages. Unknown outcomes (inconclusive, waiting, unsupported) never count
//! as working or failing, periods without tests stay empty, and outages keep
//! their raw first-failure / last-success / recovery times at every range.

use rusqlite::{Connection, params};
use serde::Serialize;

#[derive(Debug, Clone)]
pub struct Test {
    pub ts: i64,
    pub outcome: String,
    pub reason: String,
    pub latency: Option<f64>,
}

impl Test {
    pub fn known(&self) -> bool {
        !matches!(
            self.outcome.as_str(),
            "inconclusive" | "waiting" | "unsupported"
        )
    }
    pub fn ok(&self) -> bool {
        self.outcome == "verified"
    }
}

pub fn tests(c: &Connection, config: &str, from: i64, to: i64) -> rusqlite::Result<Vec<Test>> {
    let mut st = c.prepare_cached(
        "SELECT ts_ms, outcome, reason, request_ms FROM config_tests WHERE config_id = ?1 AND ts_ms >= ?2 AND ts_ms < ?3 ORDER BY ts_ms",
    )?;
    st.query_map(params![config, from, to], |r| {
        Ok(Test {
            ts: r.get(0)?,
            outcome: r.get(1)?,
            reason: r.get(2)?,
            latency: r.get(3)?,
        })
    })?
    .collect()
}

fn median_gap(t: &[Test]) -> Option<i64> {
    let mut g: Vec<i64> = t
        .windows(2)
        .map(|w| w[1].ts - w[0].ts)
        .filter(|d| *d > 0)
        .collect();
    if g.is_empty() {
        return None;
    }
    g.sort_unstable();
    Some(g[g.len() / 2])
}

fn pctl(v: &mut [f64], p: f64) -> Option<f64> {
    if v.is_empty() {
        return None;
    }
    v.sort_by(|a, b| a.total_cmp(b));
    let i = ((v.len() as f64 - 1.0) * p).round() as usize;
    Some(v[i.min(v.len() - 1)])
}

/// Worst state of a slot: down when only failures, partial when mixed,
/// up when only successes, unknown when no known outcome.
fn slot_state(ok: usize, bad: usize) -> &'static str {
    match (ok, bad) {
        (0, 0) => "unknown",
        (_, 0) => "up",
        (0, _) => "down",
        _ => "partial",
    }
}

/// Latency above which a working configuration is shown as slow.
pub const SLOW_MS: f64 = 1500.0;

/// Compact data for a configuration card: 24 hourly strip slots, a latency
/// trend, 24 h uptime and average latency.
pub fn card(c: &Connection, config: &str, now: i64) -> rusqlite::Result<serde_json::Value> {
    const H: i64 = 3_600_000;
    let from = now - 24 * H;
    let t = tests(c, config, from, now + 1)?;
    let mut strip = Vec::with_capacity(24);
    let mut spark = Vec::with_capacity(24);
    for k in 0..24 {
        let (a, b) = (from + k * H, from + (k + 1) * H);
        let s: Vec<&Test> = t.iter().filter(|x| x.ts >= a && x.ts < b).collect();
        let ok = s.iter().filter(|x| x.ok()).count();
        let bad = s.iter().filter(|x| x.known() && !x.ok()).count();
        let lat: Vec<f64> = s
            .iter()
            .filter(|x| x.ok())
            .filter_map(|x| x.latency)
            .collect();
        let avg = (!lat.is_empty()).then(|| lat.iter().sum::<f64>() / lat.len() as f64);
        // Working but slow (the board's "Slow" threshold) reads as degraded.
        let st = slot_state(ok, bad);
        strip.push(if st == "up" && avg.is_some_and(|v| v > SLOW_MS) {
            "degraded"
        } else {
            st
        });
        spark.push(avg);
    }
    let known: Vec<&Test> = t.iter().filter(|x| x.known()).collect();
    let ok = known.iter().filter(|x| x.ok()).count();
    let lat: Vec<f64> = t
        .iter()
        .filter(|x| x.ok())
        .filter_map(|x| x.latency)
        .collect();
    Ok(serde_json::json!({
        "strip": strip,
        "spark": spark,
        "known_24h": known.len(),
        "uptime_24h": (!known.is_empty()).then_some(ok as f64 / known.len() as f64 * 100.0),
        "avg_ms_24h": (!lat.is_empty()).then(|| lat.iter().sum::<f64>() / lat.len() as f64),
    }))
}

#[derive(Debug, Clone, Serialize)]
pub struct Outage {
    pub start_ms: i64,
    pub end_ms: Option<i64>,
    pub last_ok_ms: Option<i64>,
    pub failures: usize,
    pub reason: String,
}

/// Consecutive failing known tests; unknown outcomes neither start nor end
/// an outage.
pub fn outages(t: &[Test]) -> Vec<Outage> {
    let mut out: Vec<Outage> = Vec::new();
    let mut last_ok = None;
    let mut open: Option<Outage> = None;
    for x in t.iter().filter(|x| x.known()) {
        if x.ok() {
            if let Some(mut o) = open.take() {
                o.end_ms = Some(x.ts);
                out.push(o);
            }
            last_ok = Some(x.ts);
        } else if let Some(o) = open.as_mut() {
            o.failures += 1;
        } else {
            open = Some(Outage {
                start_ms: x.ts,
                end_ms: None,
                last_ok_ms: last_ok,
                failures: 1,
                reason: x.reason.clone(),
            });
        }
    }
    out.extend(open);
    out
}

#[derive(Debug, Clone, Serialize)]
pub struct Bucket {
    pub t: i64,
    pub n: usize,
    pub ok: usize,
    pub bad: usize,
    pub state: &'static str,
    pub lat_avg: Option<f64>,
    pub lat_min: Option<f64>,
    pub lat_max: Option<f64>,
}

pub fn buckets(t: &[Test], from: i64, to: i64, width: i64) -> Vec<Bucket> {
    let mut out: Vec<Bucket> = Vec::new();
    for x in t.iter().filter(|x| x.ts >= from && x.ts < to) {
        let b = from + (x.ts - from) / width * width;
        if out.last().is_none_or(|l| l.t != b) {
            out.push(Bucket {
                t: b,
                n: 0,
                ok: 0,
                bad: 0,
                state: "unknown",
                lat_avg: None,
                lat_min: None,
                lat_max: None,
            });
        }
        let l = out.last_mut().expect("pushed");
        l.n += 1;
        if x.ok() {
            l.ok += 1;
            if let Some(v) = x.latency {
                let n = l.ok as f64;
                l.lat_avg = Some(l.lat_avg.map_or(v, |a| a + (v - a) / n));
                l.lat_min = Some(l.lat_min.map_or(v, |m| m.min(v)));
                l.lat_max = Some(l.lat_max.map_or(v, |m| m.max(v)));
            }
        } else if x.known() {
            l.bad += 1;
        }
        l.state = slot_state(l.ok, l.bad);
    }
    out
}

/// Configuration detail over a window.
pub fn config_history(
    c: &Connection,
    config: &str,
    from: i64,
    to: i64,
) -> rusqlite::Result<serde_json::Value> {
    let t = tests(c, config, from, to)?;
    let prec = median_gap(&t);
    let width = crate::panels::nodehist::bucket_ms(to - from, prec.unwrap_or(60_000));
    let known: Vec<&Test> = t.iter().filter(|x| x.known()).collect();
    let ok = known.iter().filter(|x| x.ok()).count();
    let mut lat: Vec<f64> = t
        .iter()
        .filter(|x| x.ok())
        .filter_map(|x| x.latency)
        .collect();
    let avg = (!lat.is_empty()).then(|| lat.iter().sum::<f64>() / lat.len() as f64);
    let p95 = pctl(&mut lat, 0.95);
    let os = outages(&t);
    let longest = os
        .iter()
        .filter_map(|o| o.end_ms.map(|e| e - o.start_ms))
        .max();
    let last_success: Option<i64> = c.query_row(
        "SELECT MAX(ts_ms) FROM config_tests WHERE config_id = ?1 AND outcome = 'verified' AND ts_ms < ?2",
        params![config, to],
        |r| r.get(0),
    )?;
    let last = t.last();
    Ok(serde_json::json!({
        "from": from, "to": to, "bucket_ms": width,
        "buckets": buckets(&t, from, to, width),
        "outages": os,
        "stats": {
            "tests": t.len(),
            "known": known.len(),
            "precision_ms": prec,
            "availability_pct": (!known.is_empty()).then_some(ok as f64 / known.len() as f64 * 100.0),
            "coverage_pct": prec.map(|p| ((t.len() as f64) / ((to - from) as f64 / p as f64).max(1.0) * 100.0).min(100.0)),
            "failures": known.len() - ok,
            "inconclusive": t.len() - known.len(),
            "latency_now": last.filter(|x| x.ok()).and_then(|x| x.latency),
            "latency_avg": avg,
            "latency_p95": p95,
            "last_success_ms": last_success,
            "last_test_ms": last.map(|x| x.ts),
            "last_outcome": last.map(|x| x.outcome.clone()),
            "last_reason": last.map(|x| x.reason.clone()),
            "longest_outage_ms": longest,
            "last_recovery_ms": os.iter().rev().find_map(|o| o.end_ms),
        },
    }))
}

/// Availability over many days, only when there is enough data to mean
/// something (at least 3 days and 50 known outcomes).
pub fn availability_30d(c: &Connection, now: i64) -> rusqlite::Result<Option<f64>> {
    let (known, ok, first): (i64, i64, Option<i64>) = c.query_row(
        "SELECT COUNT(*), COALESCE(SUM(outcome = 'verified'), 0), MIN(t.ts_ms) FROM config_tests t
         JOIN sub_configs s ON s.id = t.config_id
         WHERE s.removed_ms IS NULL AND t.ts_ms >= ?1 AND t.outcome NOT IN ('inconclusive', 'waiting', 'unsupported')",
        [now - 30 * 86_400_000],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
    )?;
    Ok(
        (known >= 50 && first.is_some_and(|f| now - f >= 3 * 86_400_000))
            .then_some(ok as f64 / known as f64 * 100.0),
    )
}

type FetchRow = (i64, bool, Option<i64>, Option<i64>, Option<String>);

/// Feed refresh history and the working share of its configurations.
pub fn feed_history(
    c: &Connection,
    sub: i64,
    from: i64,
    to: i64,
) -> rusqlite::Result<serde_json::Value> {
    let fetches: Vec<FetchRow> = {
        let mut st = c.prepare(
            "SELECT ts_ms, ok, configs, parse_issues, error FROM sub_fetches WHERE sub_id = ?1 AND ts_ms >= ?2 AND ts_ms < ?3 ORDER BY ts_ms",
        )?;
        st.query_map(params![sub, from, to], |r| {
            Ok((
                r.get(0)?,
                r.get::<_, i64>(1)? == 1,
                r.get(2)?,
                r.get(3)?,
                r.get(4)?,
            ))
        })?
        .collect::<Result<_, _>>()?
    };
    // Buckets no finer than the test interval, so each holds a full round.
    let every: i64 = c
        .query_row(
            "SELECT test_interval_s FROM subscriptions WHERE id = ?1",
            [sub],
            |r| r.get(0),
        )
        .unwrap_or(600);
    let width = crate::panels::nodehist::bucket_ms(to - from, every * 1000);
    // Working ratio per bucket over the configurations tested in it.
    let mut st = c.prepare(
        "SELECT (t.ts_ms - ?2) / ?4, COUNT(DISTINCT t.config_id),
                COUNT(DISTINCT CASE WHEN t.outcome = 'verified' THEN t.config_id END)
         FROM config_tests t JOIN sub_configs s ON s.id = t.config_id
         WHERE s.sub_id = ?1 AND t.ts_ms >= ?2 AND t.ts_ms < ?3
           AND t.outcome NOT IN ('inconclusive', 'waiting', 'unsupported')
         GROUP BY 1 ORDER BY 1",
    )?;
    let ratio: Vec<serde_json::Value> = st
        .query_map(params![sub, from, to, width], |r| {
            let k: i64 = r.get(0)?;
            let n: i64 = r.get(1)?;
            let ok: i64 = r.get(2)?;
            Ok(serde_json::json!({ "t": from + k * width, "tested": n, "working": ok }))
        })?
        .collect::<Result<_, _>>()?;
    let n = fetches.len();
    let okn = fetches.iter().filter(|f| f.1).count();
    Ok(serde_json::json!({
        "from": from, "to": to, "bucket_ms": width,
        "fetches": fetches.iter().map(|f| serde_json::json!({ "ts": f.0, "ok": f.1, "configs": f.2, "parse_issues": f.3, "error": f.4 })).collect::<Vec<_>>(),
        "working": ratio,
        "stats": {
            "fetches": n,
            "success_pct": (n > 0).then_some(okn as f64 / n as f64 * 100.0),
            "failures": n - okn,
            "last_ok_ms": fetches.iter().rev().find(|f| f.1).map(|f| f.0),
            "parse_issues": fetches.iter().rev().find(|f| f.1).and_then(|f| f.3),
        },
    }))
}

#[cfg(test)]
mod t {
    use super::*;
    fn mk(v: &[(i64, &str)]) -> Vec<Test> {
        v.iter()
            .map(|(ts, o)| Test {
                ts: *ts,
                outcome: (*o).into(),
                reason: "r".into(),
                latency: Some(100.0),
            })
            .collect()
    }
    #[test]
    fn unknown_outcomes_do_not_split_or_end_outages() {
        let t = mk(&[
            (1, "verified"),
            (2, "traffic_failed"),
            (3, "inconclusive"),
            (4, "transport_failed"),
            (5, "verified"),
        ]);
        let o = outages(&t);
        assert_eq!(o.len(), 1);
        assert_eq!(
            (o[0].start_ms, o[0].end_ms, o[0].last_ok_ms, o[0].failures),
            (2, Some(5), Some(1), 2)
        );
    }
    #[test]
    fn buckets_keep_failures_visible() {
        let t = mk(&[
            (0, "verified"),
            (10, "verified"),
            (20, "traffic_failed"),
            (100, "inconclusive"),
        ]);
        let b = buckets(&t, 0, 200, 50);
        assert_eq!(b[0].state, "partial");
        assert_eq!(b[1].state, "unknown");
        assert_eq!(b.len(), 2);
    }
}
