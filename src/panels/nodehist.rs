//! Node history and incident inspection (rc.3).
//!
//! Every successful panel read stores one row per node (`node_samples`).
//! This module turns those rows into bounded chart buckets that keep gaps,
//! extremes and the worst state of each bucket, and into a list of events:
//! sustained traffic drops against a robust baseline, observed offline
//! periods and periods when the panel itself could not be read. Nothing is
//! interpolated between samples: an event carries the last good and first
//! bad observation, so the exact moment of a transition is never invented.

use rusqlite::{Connection, params};
use serde::Serialize;

/// Rates are stored as the panel reports them: bytes per second.
pub const MBPS: f64 = 1_000_000.0 / 8.0;
/// A drop must be at least this large, and the baseline at least this
/// high, to count (5 Mbps): small absolute changes are noise.
pub const MIN_DROP_BPS: f64 = 5.0 * MBPS;
/// Onset: the rate is at most this fraction of the baseline.
pub const DROP_RATIO: f64 = 0.5;
/// Recovery: the rate is back to at least this fraction of the baseline
/// frozen at onset (a separate, higher threshold, so states do not flap).
pub const RECOVER_RATIO: f64 = 0.8;
/// Persistence: consecutive low samples spanning at least this long.
pub const PERSIST_SAMPLES: usize = 3;
pub const PERSIST_MS: i64 = 120_000;
/// Baseline: at least this many usable samples.
pub const MIN_BASELINE_SAMPLES: usize = 10;
/// Same-time-of-day baseline: needs this many earlier days with data.
pub const MIN_BASELINE_DAYS: usize = 3;

#[derive(Debug, Clone, PartialEq)]
pub struct Sample {
    pub ts: i64,
    pub state: String,
    pub down: Option<f64>,
    pub up: Option<f64>,
    pub cpu: Option<f64>,
    pub mem_used: Option<f64>,
    pub mem_total: Option<f64>,
}

impl Sample {
    pub fn online(&self) -> bool {
        self.state == "online"
    }
    /// Observed not working: offline or error states reported by the panel.
    pub fn down_state(&self) -> bool {
        matches!(self.state.as_str(), "offline" | "error")
    }
}

/// Node samples in `[from, to)`, oldest first (primary-key range scan).
pub fn samples(
    c: &Connection,
    panel: i64,
    node: &str,
    from: i64,
    to: i64,
) -> rusqlite::Result<Vec<Sample>> {
    let mut st = c.prepare_cached(
        "SELECT ts_ms, state, down_bps, up_bps, cpu_pct, mem_used, mem_total FROM node_samples
         WHERE panel_id = ?1 AND node_id = ?2 AND ts_ms >= ?3 AND ts_ms < ?4 ORDER BY ts_ms",
    )?;
    st.query_map(params![panel, node, from, to], |r| {
        Ok(Sample {
            ts: r.get(0)?,
            state: r.get(1)?,
            down: r.get(2)?,
            up: r.get(3)?,
            cpu: r.get(4)?,
            mem_used: r.get(5)?,
            mem_total: r.get(6)?,
        })
    })?
    .collect()
}

/// Failed panel reads in `[from, to)`: while the panel cannot be read, a
/// node's state is unknown (never offline).
pub fn panel_failures(
    c: &Connection,
    panel: i64,
    from: i64,
    to: i64,
) -> rusqlite::Result<Vec<(i64, bool)>> {
    let mut st = c.prepare_cached(
        "SELECT ts_ms, ok FROM panel_reads WHERE panel_id = ?1 AND ts_ms >= ?2 AND ts_ms < ?3 ORDER BY ts_ms",
    )?;
    st.query_map(params![panel, from, to], |r| {
        Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)? == 1))
    })?
    .collect()
}

/// Typical spacing between samples (median), the precision of every
/// timestamp derived from them.
pub fn precision_ms(s: &[Sample]) -> Option<i64> {
    let mut d: Vec<i64> = s
        .windows(2)
        .map(|w| w[1].ts - w[0].ts)
        .filter(|d| *d > 0)
        .collect();
    if d.is_empty() {
        return None;
    }
    d.sort_unstable();
    Some(d[d.len() / 2])
}

fn median(v: &mut [f64]) -> Option<f64> {
    if v.is_empty() {
        return None;
    }
    v.sort_by(|a, b| a.total_cmp(b));
    let n = v.len();
    Some(if n % 2 == 1 {
        v[n / 2]
    } else {
        (v[n / 2 - 1] + v[n / 2]) / 2.0
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Basis {
    /// Median of the same time of day (±30 min) on earlier days.
    TimeOfDay,
    /// Median of the preceding three hours (ending ten minutes earlier),
    /// when they cover at least an hour.
    Recent,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Baseline {
    pub bps: f64,
    pub basis: Basis,
    pub samples: usize,
    pub days: usize,
}

/// Robust baseline for the download rate at `t`, from samples strictly
/// before `t` (online, rate reported). `None` when history is insufficient.
pub fn baseline(all: &[Sample], t: i64) -> Option<Baseline> {
    const DAY: i64 = 86_400_000;
    const HALF: i64 = 30 * 60_000;
    let usable = |s: &Sample| s.online() && s.down.is_some();
    let window = |a: i64, b: i64| {
        let i = all.partition_point(|s| s.ts < a);
        let j = all.partition_point(|s| s.ts < b);
        all[i..j]
            .iter()
            .filter(|s| usable(s))
            .filter_map(|s| s.down)
    };
    let mut vals = Vec::new();
    let mut days = 0;
    for d in 1..=7 {
        let before = vals.len();
        vals.extend(window(t - d * DAY - HALF, t - d * DAY + HALF));
        if vals.len() > before {
            days += 1;
        }
    }
    if days >= MIN_BASELINE_DAYS && vals.len() >= MIN_BASELINE_SAMPLES {
        let n = vals.len();
        return median(&mut vals).map(|bps| Baseline {
            bps,
            basis: Basis::TimeOfDay,
            samples: n,
            days,
        });
    }
    let (a, b) = (t - 3 * 3_600_000, t - 10 * 60_000);
    let mut v: Vec<f64> = window(a, b).collect();
    // The recent window must cover at least an hour of observations.
    let i = all.partition_point(|s| s.ts < a);
    let j = all.partition_point(|s| s.ts < b);
    let spans_hour = j > i && all[j - 1].ts - all[i].ts >= 3_600_000;
    if v.len() >= MIN_BASELINE_SAMPLES && spans_hour {
        let n = v.len();
        return median(&mut v).map(|bps| Baseline {
            bps,
            basis: Basis::Recent,
            samples: n,
            days: 0,
        });
    }
    None
}

/// One moment of an event, with the measured value where it applies.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Step {
    pub ts: i64,
    /// drop | last_ok | offline | online | restored | panel_lost | panel_back
    pub what: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bps: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Event {
    /// traffic_drop | offline | panel_unreachable
    pub kind: &'static str,
    pub start_ms: i64,
    /// First observation after the event; `None` while it continues.
    pub end_ms: Option<i64>,
    /// Last observation before the event started (the transition happened
    /// somewhere between this and `start_ms`).
    pub last_ok_ms: Option<i64>,
    /// Observed duration: first bad observation to first good one.
    pub observed_ms: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub baseline: Option<Baseline>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub value_bps: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub change_pct: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub recovered_bps: Option<f64>,
    pub steps: Vec<Step>,
}

/// Observed offline periods (offline or error states). Panel read failures
/// split nothing: they are reported separately and never count as offline.
pub fn offline_events(s: &[Sample]) -> Vec<Event> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < s.len() {
        if !s[i].down_state() {
            i += 1;
            continue;
        }
        let start = s[i].ts;
        let last_ok = s[..i].iter().rev().find(|x| x.online()).map(|x| x.ts);
        let mut j = i;
        while j < s.len() && !s[j].online() {
            j += 1;
        }
        let end = s.get(j).map(|x| x.ts);
        let mut steps = Vec::new();
        if let Some(t) = last_ok {
            steps.push(Step {
                ts: t,
                what: "last_ok",
                bps: None,
            });
        }
        steps.push(Step {
            ts: start,
            what: "offline",
            bps: None,
        });
        if let Some(t) = end {
            steps.push(Step {
                ts: t,
                what: "online",
                bps: None,
            });
        }
        out.push(Event {
            kind: "offline",
            start_ms: start,
            end_ms: end,
            last_ok_ms: last_ok,
            observed_ms: end.map(|e| e - start),
            baseline: None,
            value_bps: None,
            change_pct: None,
            recovered_bps: None,
            steps,
        });
        i = j.max(i + 1);
    }
    out
}

/// Sustained download drops against the baseline. `all` may start before
/// `from` (the baseline needs earlier days); detection starts a day before
/// `from` and events that end before `from` are dropped. A drop stays open
/// through an offline period and ends when the rate is back above the
/// recovery threshold.
pub fn traffic_events(all: &[Sample], from: i64) -> Vec<Event> {
    let scan = all.partition_point(|s| s.ts < from - 86_400_000);
    let mut out = traffic_events_from(all, scan);
    out.retain(|e| e.end_ms.is_none_or(|t| t >= from));
    out
}

fn traffic_events_from(all: &[Sample], scan: usize) -> Vec<Event> {
    let mut out: Vec<Event> = Vec::new();
    // Candidate run before persistence is confirmed.
    let mut run: Vec<(usize, Baseline)> = Vec::new();
    let mut open: Option<Event> = None;
    let mut good_streak: Vec<usize> = Vec::new();
    for (k, s) in all.iter().enumerate().skip(scan) {
        if let Some(ev) = open.as_mut() {
            let base = ev.baseline.map(|b| b.bps).unwrap_or(0.0);
            match (s.online(), s.down) {
                (true, Some(v)) if v >= RECOVER_RATIO * base => {
                    good_streak.push(k);
                    if good_streak.len() >= 2 {
                        let first = &all[good_streak[0]];
                        ev.end_ms = Some(first.ts);
                        ev.observed_ms = Some(first.ts - ev.start_ms);
                        ev.recovered_bps = first.down;
                        ev.steps.push(Step {
                            ts: first.ts,
                            what: "restored",
                            bps: first.down,
                        });
                        out.push(open.take().expect("open"));
                        good_streak.clear();
                    }
                }
                (true, Some(_)) => good_streak.clear(),
                _ => {}
            }
            continue;
        }
        let low = match (s.online(), s.down) {
            (true, Some(v)) => baseline(all, s.ts).filter(|b| {
                b.bps >= MIN_DROP_BPS && v <= DROP_RATIO * b.bps && b.bps - v >= MIN_DROP_BPS
            }),
            _ => None,
        };
        match low {
            Some(b) => {
                run.push((k, b));
                let (f, b0) = run[0];
                let first = &all[f];
                if run.len() >= PERSIST_SAMPLES && s.ts - first.ts >= PERSIST_MS {
                    let v = first.down.unwrap_or(0.0);
                    let last_ok = all[..f]
                        .iter()
                        .rev()
                        .find(|x| x.online() && x.down.is_some())
                        .map(|x| x.ts);
                    open = Some(Event {
                        kind: "traffic_drop",
                        start_ms: first.ts,
                        end_ms: None,
                        last_ok_ms: last_ok,
                        observed_ms: None,
                        baseline: Some(b0),
                        value_bps: Some(v),
                        change_pct: Some((v - b0.bps) / b0.bps * 100.0),
                        recovered_bps: None,
                        steps: vec![Step {
                            ts: first.ts,
                            what: "drop",
                            bps: Some(v),
                        }],
                    });
                    run.clear();
                }
            }
            // Missing telemetry or a non-online state neither confirms
            // nor cancels a candidate run; a normal rate cancels it.
            None if s.online() && s.down.is_some() => run.clear(),
            None => {}
        }
    }
    if let Some(ev) = open {
        out.push(ev);
    }
    out
}

/// Periods when the panel could not be read (node state unknown).
pub fn panel_events(reads: &[(i64, bool)]) -> Vec<Event> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < reads.len() {
        if reads[i].1 {
            i += 1;
            continue;
        }
        let start = reads[i].0;
        let last_ok = reads[..i].iter().rev().find(|r| r.1).map(|r| r.0);
        let mut j = i;
        while j < reads.len() && !reads[j].1 {
            j += 1;
        }
        let end = reads.get(j).map(|r| r.0);
        let mut steps = vec![Step {
            ts: start,
            what: "panel_lost",
            bps: None,
        }];
        if let Some(t) = end {
            steps.push(Step {
                ts: t,
                what: "panel_back",
                bps: None,
            });
        }
        out.push(Event {
            kind: "panel_unreachable",
            start_ms: start,
            end_ms: end,
            last_ok_ms: last_ok,
            observed_ms: end.map(|e| e - start),
            baseline: None,
            value_bps: None,
            change_pct: None,
            recovered_bps: None,
            steps,
        });
        i = j;
    }
    out
}

/// One chart bucket. Values are kept apart (never zero-filled): a bucket
/// without samples is simply absent.
#[derive(Debug, Clone, Serialize)]
pub struct Bucket {
    pub t: i64,
    pub n: usize,
    /// up | down | partial | degraded | paused | unknown
    pub state: &'static str,
    pub down_avg: Option<f64>,
    pub down_min: Option<f64>,
    pub down_max: Option<f64>,
    pub up_avg: Option<f64>,
    pub up_max: Option<f64>,
    pub cpu: Option<f64>,
    pub mem_pct: Option<f64>,
    /// Baseline download rate at the bucket start, when known.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub base: Option<f64>,
}

/// Bucket width for a window so that at most about 400 points are drawn,
/// never finer than the sampling interval.
pub fn bucket_ms(span: i64, precision: i64) -> i64 {
    const STEPS: [i64; 12] = [
        60_000, 120_000, 300_000, 600_000, 900_000, 1_800_000, 3_600_000, 7_200_000, 10_800_000,
        21_600_000, 43_200_000, 86_400_000,
    ];
    STEPS
        .into_iter()
        .find(|s| *s >= precision && span / s <= 400)
        .unwrap_or(86_400_000)
}

pub fn buckets(all: &[Sample], from: i64, to: i64, width: i64, with_base: bool) -> Vec<Bucket> {
    let start = all.partition_point(|s| s.ts < from);
    let end = all.partition_point(|s| s.ts < to);
    let mut out = Vec::new();
    let mut i = start;
    while i < end {
        let t = from + (all[i].ts - from) / width * width;
        let mut j = i;
        while j < end && all[j].ts < t + width {
            j += 1;
        }
        let b = &all[i..j];
        let vals = |f: fn(&Sample) -> Option<f64>| -> Vec<f64> { b.iter().filter_map(f).collect() };
        let avg = |v: &[f64]| (!v.is_empty()).then(|| v.iter().sum::<f64>() / v.len() as f64);
        let down = vals(|s| s.down);
        let up = vals(|s| s.up);
        let cpu = vals(|s| s.cpu);
        let mem: Vec<f64> = b
            .iter()
            .filter_map(|s| match (s.mem_used, s.mem_total) {
                (Some(u), Some(t)) if t > 0.0 => Some(u / t * 100.0),
                _ => None,
            })
            .collect();
        let on = b.iter().filter(|s| s.online()).count();
        let bad = b.iter().filter(|s| s.down_state()).count();
        let paused = b.iter().filter(|s| s.state == "disabled").count();
        let state = if bad > 0 && on > 0 {
            "partial"
        } else if bad > 0 {
            "down"
        } else if on == b.len() {
            "up"
        } else if paused == b.len() {
            "paused"
        } else if on > 0
            || b.iter()
                .any(|s| matches!(s.state.as_str(), "connecting" | "limited"))
        {
            "degraded"
        } else {
            "unknown"
        };
        out.push(Bucket {
            t,
            n: b.len(),
            state,
            down_avg: avg(&down),
            down_min: down.iter().copied().reduce(f64::min),
            down_max: down.iter().copied().reduce(f64::max),
            up_avg: avg(&up),
            up_max: up.iter().copied().reduce(f64::max),
            cpu: avg(&cpu),
            mem_pct: avg(&mem),
            base: if with_base {
                baseline(all, t).map(|b| b.bps)
            } else {
                None
            },
        });
        i = j;
    }
    out
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct Stats {
    pub samples: usize,
    pub precision_ms: Option<i64>,
    /// Online share of observations where the state was known.
    pub availability_pct: Option<f64>,
    /// Observations made out of those expected at the sampling interval.
    pub coverage_pct: Option<f64>,
    pub offline_observed_ms: i64,
    pub down_now: Option<f64>,
    pub down_avg: Option<f64>,
    pub down_peak: Option<f64>,
    pub up_now: Option<f64>,
    pub up_avg: Option<f64>,
    pub up_peak: Option<f64>,
    pub first_ms: Option<i64>,
    pub last_ms: Option<i64>,
    pub last_online_ms: Option<i64>,
    pub state: Option<String>,
}

pub fn stats(all: &[Sample], from: i64, to: i64, events: &[Event]) -> Stats {
    let i = all.partition_point(|s| s.ts < from);
    let j = all.partition_point(|s| s.ts < to);
    let s = &all[i..j];
    let prec = precision_ms(all);
    let known: Vec<&Sample> = s.iter().filter(|x| x.online() || x.down_state()).collect();
    let rate = |f: fn(&Sample) -> Option<f64>| {
        let v: Vec<f64> = s.iter().filter_map(f).collect();
        (
            (!v.is_empty()).then(|| v.iter().sum::<f64>() / v.len() as f64),
            v.iter().copied().reduce(f64::max),
        )
    };
    let (da, dp) = rate(|x| x.down);
    let (ua, up) = rate(|x| x.up);
    let last = s.last();
    Stats {
        samples: s.len(),
        precision_ms: prec,
        availability_pct: (!known.is_empty()).then(|| {
            known.iter().filter(|x| x.online()).count() as f64 / known.len() as f64 * 100.0
        }),
        coverage_pct: prec.filter(|p| *p > 0).map(|p| {
            ((s.len() as f64) / ((to - from) as f64 / p as f64).max(1.0) * 100.0).min(100.0)
        }),
        offline_observed_ms: events
            .iter()
            .filter(|e| e.kind == "offline")
            .map(|e| {
                e.observed_ms
                    .unwrap_or_else(|| to.min(last.map_or(to, |l| l.ts)) - e.start_ms)
                    .max(0)
            })
            .sum(),
        down_now: last.and_then(|l| l.down),
        down_avg: da,
        down_peak: dp,
        up_now: last.and_then(|l| l.up),
        up_avg: ua,
        up_peak: up,
        first_ms: s.first().map(|x| x.ts),
        last_ms: last.map(|x| x.ts),
        last_online_ms: all[..j].iter().rev().find(|x| x.online()).map(|x| x.ts),
        state: last.map(|x| x.state.clone()),
    }
}

/// Download-rate trend for list rows: `points` buckets over the window,
/// `None` where nothing was reported.
pub fn trend(all: &[Sample], from: i64, to: i64, points: usize) -> Vec<Option<f64>> {
    let w = ((to - from) / points.max(1) as i64).max(1);
    let mut out = vec![None; points];
    let mut acc = vec![(0.0, 0usize); points];
    for s in all.iter().filter(|s| s.ts >= from && s.ts < to) {
        if let Some(v) = s.down {
            let k = (((s.ts - from) / w) as usize).min(points - 1);
            acc[k].0 += v;
            acc[k].1 += 1;
        }
    }
    for (k, (sum, n)) in acc.into_iter().enumerate() {
        if n > 0 {
            out[k] = Some(sum / n as f64);
        }
    }
    out
}

/// All events in a window, newest last.
pub fn events(all: &[Sample], reads: &[(i64, bool)], from: i64, to: i64) -> Vec<Event> {
    let i = all.partition_point(|s| s.ts < from);
    let j = all.partition_point(|s| s.ts < to);
    // Offline periods that began before the window but continue into it
    // are kept (they explain the window's first observations).
    let ctx = all[..i].iter().rposition(|s| s.online()).unwrap_or(i);
    let mut ev: Vec<Event> = offline_events(&all[ctx..j])
        .into_iter()
        .filter(|e| e.end_ms.is_none_or(|t| t >= from))
        .collect();
    ev.extend(traffic_events(&all[..j], from));
    ev.extend(
        panel_events(reads)
            .into_iter()
            .filter(|e| e.end_ms.is_none_or(|t| t >= from)),
    );
    ev.sort_by_key(|e| e.start_ms);
    ev
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Deterministic fixture: "Germany 01" on 20 Dec 2026 (Asia/Tehran,
    /// UTC+03:30), sampled every minute. Usual download 80 Mbps; at 03:05
    /// it falls to 20 Mbps; last online observation 03:11; offline from
    /// 03:12; online again 03:24 (still slow); back to 78 Mbps at 03:29.
    pub fn germany01() -> (Vec<Sample>, i64) {
        // 2026-12-20 00:00 Asia/Tehran = 2026-12-19 20:30 UTC.
        let day0 = 1_797_724_800_000 - 210 * 60_000; // 2026-12-20T00:00Z - 3h30
        let t = |h: i64, m: i64| day0 + (h * 60 + m) * 60_000;
        let mut v = Vec::new();
        // Seven earlier days: 80 Mbps around the clock.
        for m in (-7 * 1440)..(3 * 60 + 5) {
            let ts = day0 + m * 60_000;
            v.push(s(ts, "online", Some(80.0)));
        }
        for m in 5..12 {
            v.push(s(t(3, m), "online", Some(20.0)));
        }
        for m in 12..24 {
            v.push(s(t(3, m), "offline", None));
        }
        for m in 24..29 {
            v.push(s(t(3, m), "online", Some(30.0)));
        }
        for m in 29..60 {
            v.push(s(t(3, m), "online", Some(78.0)));
        }
        (v, day0)
    }

    fn s(ts: i64, st: &str, mbps: Option<f64>) -> Sample {
        Sample {
            ts,
            state: st.into(),
            down: mbps.map(|m| m * MBPS),
            up: mbps.map(|m| m * MBPS / 10.0),
            cpu: Some(10.0),
            mem_used: Some(1.0),
            mem_total: Some(4.0),
        }
    }

    #[test]
    fn germany01_drop_outage_and_recovery_are_distinct_events() {
        let (all, day0) = germany01();
        let t = |h: i64, m: i64| day0 + (h * 60 + m) * 60_000;
        let ev = events(&all, &[], day0, t(4, 0));
        assert_eq!(ev.len(), 2, "{ev:#?}");
        let drop = ev.iter().find(|e| e.kind == "traffic_drop").unwrap();
        assert_eq!(drop.start_ms, t(3, 5));
        let b = drop.baseline.unwrap();
        assert_eq!(b.basis, Basis::TimeOfDay);
        assert!((b.bps / MBPS - 80.0).abs() < 1e-9);
        assert!((drop.value_bps.unwrap() / MBPS - 20.0).abs() < 1e-9);
        assert!((drop.change_pct.unwrap() + 75.0).abs() < 1e-9);
        assert_eq!(drop.end_ms, Some(t(3, 29)));
        assert!((drop.recovered_bps.unwrap() / MBPS - 78.0).abs() < 1e-9);
        let off = ev.iter().find(|e| e.kind == "offline").unwrap();
        assert_eq!(off.last_ok_ms, Some(t(3, 11)));
        assert_eq!(off.start_ms, t(3, 12));
        assert_eq!(off.end_ms, Some(t(3, 24)));
        assert_eq!(off.observed_ms, Some(12 * 60_000));
        let whats: Vec<(&str, i64)> = {
            let mut s: Vec<_> = ev
                .iter()
                .flat_map(|e| e.steps.iter().map(|x| (x.what, x.ts)))
                .collect();
            s.sort_by_key(|x| x.1);
            s
        };
        assert_eq!(
            whats,
            vec![
                ("drop", t(3, 5)),
                ("last_ok", t(3, 11)),
                ("offline", t(3, 12)),
                ("online", t(3, 24)),
                ("restored", t(3, 29)),
            ]
        );
        assert_eq!(precision_ms(&all), Some(60_000));
    }

    #[test]
    fn no_baseline_no_drop_and_missing_data_is_not_zero() {
        // Twenty minutes of history only: not enough for any baseline.
        let mut all: Vec<Sample> = (0..20)
            .map(|m| s(m * 60_000, "online", Some(80.0)))
            .collect();
        all.extend((20..30).map(|m| s(m * 60_000, "online", Some(5.0))));
        assert!(traffic_events(&all, 0).is_empty());
        // Telemetry gaps stay gaps in buckets.
        let gap = vec![s(0, "online", Some(10.0)), s(600_000, "online", None)];
        let b = buckets(&gap, 0, 1_200_000, 300_000, false);
        assert_eq!(b.len(), 2);
        assert!(b[1].down_avg.is_none());
        assert_eq!(b[1].state, "up");
    }

    #[test]
    fn short_dips_and_small_drops_are_ignored() {
        let (mut all, day0) = germany01();
        all.retain(|x| x.ts < day0 + 3 * 3_600_000);
        let t0 = day0 + 3 * 3_600_000;
        // Two low samples only, then normal: below the persistence window.
        all.push(s(t0, "online", Some(10.0)));
        all.push(s(t0 + 60_000, "online", Some(10.0)));
        all.extend((2..10).map(|m| s(t0 + m * 60_000, "online", Some(80.0))));
        assert!(traffic_events(&all, day0).is_empty());
    }

    #[test]
    fn panel_outage_is_unknown_not_offline() {
        let reads = vec![
            (0, true),
            (60_000, false),
            (120_000, false),
            (180_000, true),
        ];
        let ev = panel_events(&reads);
        assert_eq!(ev.len(), 1);
        assert_eq!(ev[0].kind, "panel_unreachable");
        assert_eq!(ev[0].start_ms, 60_000);
        assert_eq!(ev[0].end_ms, Some(180_000));
        // No node samples while the panel was down: no offline event.
        let all = vec![s(0, "online", Some(1.0)), s(180_000, "online", Some(1.0))];
        assert!(offline_events(&all).is_empty());
    }

    #[test]
    fn buckets_keep_outages_and_extremes() {
        let (all, day0) = germany01();
        let t = |h: i64, m: i64| day0 + (h * 60 + m) * 60_000;
        let b = buckets(&all, t(3, 0), t(4, 0), 1_800_000, false);
        assert_eq!(b.len(), 2);
        assert_eq!(b[0].state, "partial");
        assert!((b[0].down_min.unwrap() / MBPS - 20.0).abs() < 1e-9);
        assert!((b[0].down_max.unwrap() / MBPS - 80.0).abs() < 1e-9);
    }
}
