//! Persistent history: raw samples, rollups with counts and denominators,
//! retention, range queries and availability/coverage (M03, E05).

use crate::domain::{MissingReason, Unit, UnixMillis};
use crate::linux::host::Metric;
use rusqlite::{Connection, OptionalExtension, params};
use serde::Serialize;
use std::collections::{HashMap, hash_map::Entry};

/// Retention (E05 proposed defaults).
pub const RAW_RETENTION_MS: i64 = 7 * 86_400_000;
pub const ROLLUP_5M_RETENTION_MS: i64 = 30 * 86_400_000;
pub const ROLLUP_1H_RETENTION_MS: i64 = 365 * 86_400_000;
pub const CHECK_RETENTION_MS: i64 = 30 * 86_400_000;
pub const OBSERVATION_RETENTION_MS: i64 = 3_600_000;

/// Cached series ids for a writer.
#[derive(Default)]
pub struct SeriesCache {
    ids: HashMap<(&'static str, String), Kept>,
}

struct Kept {
    id: i64,
    ts_ms: i64,
    value: Option<f64>,
    /// A disk that was idle ever since.
    idle: bool,
}

/// Capacities change rarely and a disk may never be used: an equal value is
/// stored again after this time, so every minute still has one.
const REPEAT_MS: i64 = 50_000;

fn slow(kind: &str) -> bool {
    matches!(
        kind,
        "host.cpu.count"
            | "host.mem.total"
            | "host.swap.total"
            | "host.fs.size"
            | "host.fs.used"
            | "host.fs.free"
    )
}

fn series_id(tx: &Connection, m: &Metric) -> rusqlite::Result<i64> {
    tx.execute(
        "INSERT INTO series(kind, subject, unit, source) VALUES (?1, ?2, ?3, ?4) ON CONFLICT(kind, subject) DO NOTHING",
        params![m.kind, m.subject, m.unit.as_str(), m.source],
    )?;
    tx.query_row(
        "SELECT id FROM series WHERE kind = ?1 AND subject = ?2",
        params![m.kind, m.subject],
        |r| r.get(0),
    )
}

/// Write one collection pass atomically.
pub fn write_samples(
    conn: &mut Connection,
    cache: &mut SeriesCache,
    ts: UnixMillis,
    metrics: &[Metric],
) -> rusqlite::Result<usize> {
    let tx = conn.transaction()?;
    let mut n = 0;
    for m in metrics {
        let (v, r) = match m.value {
            // Whole bytes take half the space of a fraction.
            Ok(v) if v.is_finite() && matches!(m.unit, Unit::Bytes | Unit::BytesPerSecond) => {
                (Some(v.round()), None)
            }
            Ok(v) if v.is_finite() => (Some(v), None),
            Ok(_) => (None, Some(MissingReason::ParseError.as_str())),
            Err(reason) => (None, Some(reason.as_str())),
        };
        let quiet = v.is_none_or(|v| v == 0.0);
        let id = match cache.ids.entry((m.kind, m.subject.clone())) {
            Entry::Occupied(mut e) => {
                let k = e.get_mut();
                k.idle &= quiet;
                if k.value == v
                    && (slow(m.kind) || k.idle)
                    && (0..REPEAT_MS).contains(&(ts.0 - k.ts_ms))
                {
                    continue;
                }
                (k.ts_ms, k.value) = (ts.0, v);
                k.id
            }
            Entry::Vacant(e) => {
                e.insert(Kept {
                    id: series_id(&tx, m)?,
                    ts_ms: ts.0,
                    value: v,
                    idle: quiet && m.kind.starts_with("host.disk."),
                })
                .id
            }
        };
        n += tx
            .prepare_cached(
                "INSERT INTO samples(series_id, ts_ms, value, reason) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(series_id, ts_ms) DO NOTHING",
            )?
            .execute(params![id, ts.0, v, r])?;
    }
    tx.commit()?;
    Ok(n)
}

fn meta_get(conn: &Connection, key: &str) -> rusqlite::Result<Option<i64>> {
    conn.query_row("SELECT value FROM meta WHERE key = ?1", [key], |r| {
        r.get::<_, String>(0)
    })
    .optional()
    .map(|o| o.and_then(|s| s.parse().ok()))
}

fn meta_set(conn: &Connection, key: &str, v: i64) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT INTO meta(key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        params![key, v.to_string()],
    )?;
    Ok(())
}

/// Roll up closed buckets (at most `max_buckets` per call, so work stays
/// bounded) and apply retention. Returns buckets processed.
pub fn maintain(
    conn: &mut Connection,
    now: UnixMillis,
    max_buckets: usize,
) -> rusqlite::Result<usize> {
    let mut done = 0;
    for (bucket_s, key) in [(300i64, "rollup_300_until"), (3600i64, "rollup_3600_until")] {
        let b = bucket_s * 1000;
        // Leave a grace period so late samples land before their bucket closes.
        let closed_until = (now.0 - 60_000).div_euclid(b) * b;
        let mut from = match meta_get(conn, key)? {
            Some(v) => v,
            None => {
                let first: Option<i64> =
                    conn.query_row(
                        "SELECT MIN((SELECT MIN(ts_ms) FROM samples WHERE series_id = s.id)) FROM series s",
                        [],
                        |r| r.get(0),
                    )?;
                match first {
                    Some(f) => f.div_euclid(b) * b,
                    None => closed_until,
                }
            }
        };
        while from < closed_until && done < max_buckets {
            let to = from + b;
            let tx = conn.transaction()?;
            if bucket_s == 300 {
                tx.execute(
                    "INSERT OR REPLACE INTO rollups(series_id, bucket_s, bucket_start_ms, n, n_missing, sum, min, max)
                     SELECT x.series_id, 300, ?1, COUNT(x.value), COUNT(*) - COUNT(x.value), SUM(x.value), MIN(x.value), MAX(x.value)
                     FROM series s CROSS JOIN samples x ON x.series_id = s.id AND x.ts_ms >= ?1 AND x.ts_ms < ?2 GROUP BY s.id",
                    params![from, to],
                )?;
            } else {
                tx.execute(
                    "INSERT OR REPLACE INTO rollups(series_id, bucket_s, bucket_start_ms, n, n_missing, sum, min, max)
                     SELECT r.series_id, 3600, ?1, SUM(r.n), SUM(r.n_missing), SUM(r.sum), MIN(r.min), MAX(r.max)
                     FROM series s CROSS JOIN rollups r ON r.series_id = s.id AND r.bucket_s = 300
                       AND r.bucket_start_ms >= ?1 AND r.bucket_start_ms < ?2 GROUP BY s.id",
                    params![from, to],
                )?;
            }
            meta_set(&tx, key, to)?;
            tx.commit()?;
            from = to;
            done += 1;
        }
    }
    // Every statement below seeks by primary key: no index on the time alone
    // is kept only to delete with it.
    let ids = |sql: &str| -> rusqlite::Result<Vec<i64>> {
        conn.prepare_cached(sql)?
            .query_map([], |r| r.get(0))?
            .collect()
    };
    for id in ids("SELECT id FROM series")? {
        conn.prepare_cached("DELETE FROM samples WHERE series_id = ?1 AND ts_ms < ?2")?
            .execute([id, now.0 - RAW_RETENTION_MS])?;
        let mut st = conn.prepare_cached(
            "DELETE FROM rollups WHERE series_id = ?1 AND bucket_s = ?2 AND bucket_start_ms < ?3",
        )?;
        st.execute([id, 300, now.0 - ROLLUP_5M_RETENTION_MS])?;
        st.execute([id, 3600, now.0 - ROLLUP_1H_RETENTION_MS])?;
    }
    for id in ids("SELECT id FROM targets")? {
        for family in ["v4", "v6"] {
            conn.prepare_cached(
                "DELETE FROM check_results WHERE target_id = ?1 AND family = ?2 AND slot_start_ms < ?3",
            )?
            .execute(params![id, family, now.0 - CHECK_RETENTION_MS])?;
        }
    }
    // The uptime is needed as of now; the last good one is kept for reboots.
    conn.prepare_cached(
        "DELETE FROM observations WHERE observed_at_ms < ?1 AND id NOT IN
           (SELECT MAX(id) FROM observations WHERE outcome = 'ok' GROUP BY kind, subject)",
    )?
    .execute([now.0 - OBSERVATION_RETENTION_MS])?;
    Ok(done)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Range {
    #[serde(rename = "1h")]
    H1,
    #[serde(rename = "6h")]
    H6,
    #[serde(rename = "1d")]
    D1,
    #[serde(rename = "7d")]
    D7,
    #[serde(rename = "30d")]
    D30,
}

impl Range {
    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "1h" => Range::H1,
            "6h" => Range::H6,
            "1d" | "24h" => Range::D1,
            "7d" => Range::D7,
            "30d" => Range::D30,
            _ => return None,
        })
    }
    pub fn span_ms(self) -> i64 {
        match self {
            Range::H1 => 3_600_000,
            Range::H6 => 6 * 3_600_000,
            Range::D1 => 86_400_000,
            Range::D7 => 7 * 86_400_000,
            Range::D30 => 30 * 86_400_000,
        }
    }
    /// Resolution used for the query: raw for 1 h, 5-min for 1 d and 7 d,
    /// hourly for 30 d.
    pub fn bucket_s(self) -> Option<i64> {
        match self {
            Range::H1 => None,
            Range::H6 | Range::D1 | Range::D7 => Some(300),
            Range::D30 => Some(3600),
        }
    }
}

/// One chart point. `avg` is `sum / n` of real values; `n_missing` counts
/// samples that carried a missing reason. Absent buckets are gaps.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Point {
    pub t: i64,
    pub avg: Option<f64>,
    pub min: Option<f64>,
    pub max: Option<f64>,
    pub n: i64,
    pub n_missing: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct SeriesData {
    pub kind: String,
    pub subject: String,
    pub unit: String,
    pub source: String,
    pub range: Range,
    pub step_ms: i64,
    pub from_ms: i64,
    pub to_ms: i64,
    pub points: Vec<Point>,
    pub latest_at_ms: Option<i64>,
}

pub fn query(
    conn: &Connection,
    kind: &str,
    subject: &str,
    range: Range,
    now: UnixMillis,
    raw_step_ms: i64,
) -> rusqlite::Result<Option<SeriesData>> {
    let Some((id, unit, source)) = conn
        .query_row(
            "SELECT id, unit, source FROM series WHERE kind = ?1 AND subject = ?2",
            params![kind, subject],
            |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                ))
            },
        )
        .optional()?
    else {
        return Ok(None);
    };
    let from = now.0 - range.span_ms();
    let (step, points) = match range.bucket_s() {
        None => {
            let mut st = conn.prepare("SELECT ts_ms, value FROM samples WHERE series_id = ?1 AND ts_ms >= ?2 ORDER BY ts_ms")?;
            let pts = st
                .query_map(params![id, from], |r| {
                    let v: Option<f64> = r.get(1)?;
                    Ok(Point {
                        t: r.get(0)?,
                        avg: v,
                        min: v,
                        max: v,
                        n: i64::from(v.is_some()),
                        n_missing: i64::from(v.is_none()),
                    })
                })?
                .collect::<Result<Vec<_>, _>>()?;
            (raw_step_ms, pts)
        }
        Some(b) => {
            let mut st = conn.prepare(
                "SELECT bucket_start_ms, n, n_missing, sum, min, max FROM rollups
                 WHERE series_id = ?1 AND bucket_s = ?2 AND bucket_start_ms >= ?3 ORDER BY bucket_start_ms",
            )?;
            let pts = st
                .query_map(params![id, b, from], |r| {
                    let n: i64 = r.get(1)?;
                    let sum: Option<f64> = r.get(3)?;
                    Ok(Point {
                        t: r.get(0)?,
                        avg: sum.filter(|_| n > 0).map(|s| s / n as f64),
                        min: r.get(4)?,
                        max: r.get(5)?,
                        n,
                        n_missing: r.get(2)?,
                    })
                })?
                .collect::<Result<Vec<_>, _>>()?;
            (b * 1000, pts)
        }
    };
    let latest: Option<i64> = conn.query_row(
        "SELECT MAX(ts_ms) FROM samples WHERE series_id = ?1",
        [id],
        |r| r.get(0),
    )?;
    Ok(Some(SeriesData {
        kind: kind.into(),
        subject: subject.into(),
        unit,
        source,
        range,
        step_ms: step,
        from_ms: from,
        to_ms: now.0,
        points,
        latest_at_ms: latest,
    }))
}

/// Latest value per series of the given kinds (for current-state views).
pub fn latest(conn: &Connection, kinds: &[&str]) -> rusqlite::Result<Vec<LatestValue>> {
    let mut out = Vec::new();
    let mut st = conn.prepare(
        "SELECT s.kind, s.subject, s.unit, x.ts_ms, x.value, x.reason FROM series s
         JOIN samples x ON x.series_id = s.id
         WHERE s.kind = ?1 AND x.ts_ms = (SELECT MAX(ts_ms) FROM samples WHERE series_id = s.id)",
    )?;
    for k in kinds {
        let rows = st.query_map([k], |r| {
            Ok(LatestValue {
                kind: r.get(0)?,
                subject: r.get(1)?,
                unit: r.get(2)?,
                ts_ms: r.get(3)?,
                value: r.get(4)?,
                reason: r.get(5)?,
            })
        })?;
        for r in rows {
            out.push(r?);
        }
    }
    Ok(out)
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct LatestValue {
    pub kind: String,
    pub subject: String,
    pub unit: String,
    pub ts_ms: i64,
    pub value: Option<f64>,
    pub reason: Option<String>,
}

// ---------------------------------------------------------------- coverage

/// A period during which a target had a fixed schedule.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Segment {
    pub from_ms: i64,
    pub interval_ms: i64,
    pub enabled: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Coverage {
    pub eligible_slots: i64,
    pub known_slots: i64,
    pub successful_slots: i64,
    pub failed_slots: i64,
    /// `None` = "No data" (zero denominator).
    pub availability_pct: Option<f64>,
    pub coverage_pct: Option<f64>,
    pub maintenance_excluded_ms: i64,
    /// Time-weighted eligibility: slots = overlap / interval per segment.
    pub method: &'static str,
}

/// Availability = ok / known * 100, coverage = known / eligible * 100 (M03).
///
/// Slots are aligned to wall-clock multiples of the interval, exactly as the
/// check dispatcher assigns them. A slot is eligible when it overlaps an
/// enabled schedule segment inside the window and has fully elapsed; the
/// slot still in progress at the end of the window counts only once it has
/// a result. Mixed intervals are handled per segment. `slots` are final
/// per-slot outcomes (`true` = ok, `false` = failed); unknown outcomes must
/// not be passed in. Slots starting inside maintenance are excluded from
/// both counts and their duration is reported.
pub fn coverage(
    window: (i64, i64),
    schedule: &[Segment],
    maintenance: &[(i64, i64)],
    slots: &[(i64, bool)],
) -> Coverage {
    let in_maint = |t: i64| maintenance.iter().any(|m| t >= m.0 && t < m.1);
    let mut eligible = 0i64;
    let mut excluded_ms = 0i64;
    let mut counted: Vec<bool> = Vec::new();
    for (i, seg) in schedule.iter().enumerate() {
        let iv = seg.interval_ms;
        let end = schedule
            .get(i + 1)
            .map_or(window.1, |n| n.from_ms)
            .min(window.1);
        let start = seg.from_ms.max(window.0);
        if !seg.enabled || end <= start || iv <= 0 {
            continue;
        }
        let first = start.div_euclid(iv) * iv;
        let mut s = first;
        while s < end {
            let complete = s + iv <= window.1;
            let result = slots.iter().find(|(t, _)| *t == s).map(|(_, ok)| *ok);
            if in_maint(s) {
                excluded_ms += iv;
            } else if complete || result.is_some() {
                eligible += 1;
                if let Some(ok) = result {
                    counted.push(ok);
                }
            }
            s += iv;
        }
    }
    let ok = counted.iter().filter(|x| **x).count() as i64;
    let known = counted.len() as i64;
    Coverage {
        eligible_slots: eligible,
        known_slots: known,
        successful_slots: ok,
        failed_slots: known - ok,
        availability_pct: (known > 0).then_some(100.0 * ok as f64 / known as f64),
        coverage_pct: (eligible > 0).then_some(100.0 * known as f64 / eligible as f64),
        maintenance_excluded_ms: excluded_ms,
        method: "wall-aligned slots per schedule segment",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::Unit;
    use crate::storage::{Db, OpenMode};

    #[test]
    fn worked_example_60_slots() {
        // 60 eligible one-minute slots: 47 ok, 3 failed, 10 never ran.
        let w = (0, 60 * 60_000);
        let sched = [Segment {
            from_ms: 0,
            interval_ms: 60_000,
            enabled: true,
        }];
        let mut slots: Vec<(i64, bool)> = (0..47).map(|i| (i * 60_000, true)).collect();
        slots.extend((47..50).map(|i| (i * 60_000, false)));
        let c = coverage(w, &sched, &[], &slots);
        assert_eq!(
            (c.eligible_slots, c.known_slots, c.successful_slots),
            (60, 50, 47)
        );
        assert!((c.availability_pct.unwrap() - 94.0).abs() < 1e-9);
        assert!((c.coverage_pct.unwrap() - 83.333).abs() < 1e-3);
    }

    #[test]
    fn target_added_mid_slot_never_exceeds_100_percent() {
        // Schedule starts at 90 s into a 60 s slot grid; the first run uses
        // slot 60 s (which began before the target existed).
        let sched = [Segment {
            from_ms: 90_000,
            interval_ms: 60_000,
            enabled: true,
        }];
        let slots = [(60_000, true), (120_000, true), (180_000, true)];
        let c = coverage((0, 200_000), &sched, &[], &slots);
        // Slots 60 s and 120 s complete; 180 s in progress but has a result.
        assert_eq!((c.eligible_slots, c.known_slots), (3, 3));
        assert_eq!(c.coverage_pct, Some(100.0));
        // In-progress slot without a result is not counted as missing.
        let c = coverage((0, 200_000), &sched, &[], &slots[..2]);
        assert_eq!((c.eligible_slots, c.known_slots), (2, 2));
    }

    #[test]
    fn zero_denominators_are_no_data() {
        let c = coverage((0, 1000), &[], &[], &[]);
        assert_eq!(c.availability_pct, None);
        assert_eq!(c.coverage_pct, None);
    }

    #[test]
    fn schedule_change_and_maintenance() {
        // 30 min at 1-min interval, then 30 min at 5-min interval = 30 + 6.
        let sched = [
            Segment {
                from_ms: 0,
                interval_ms: 60_000,
                enabled: true,
            },
            Segment {
                from_ms: 30 * 60_000,
                interval_ms: 300_000,
                enabled: true,
            },
        ];
        let c = coverage((0, 60 * 60_000), &sched, &[], &[]);
        assert_eq!(c.eligible_slots, 36);
        // 10 minutes of maintenance in the first segment remove 10 slots and
        // any results inside it.
        let maint = [(0, 10 * 60_000)];
        let slots = [(5 * 60_000, false), (20 * 60_000, true)];
        let c = coverage((0, 60 * 60_000), &sched, &maint, &slots);
        assert_eq!(c.eligible_slots, 26);
        assert_eq!(c.maintenance_excluded_ms, 10 * 60_000);
        assert_eq!((c.known_slots, c.successful_slots), (1, 1));
        // A disabled segment contributes no eligible slots.
        let off = [Segment {
            from_ms: 0,
            interval_ms: 60_000,
            enabled: false,
        }];
        assert_eq!(coverage((0, 3_600_000), &off, &[], &[]).eligible_slots, 0);
    }

    fn metric(kind: &'static str, v: Result<f64, MissingReason>) -> Metric {
        Metric {
            kind,
            subject: "cpu".into(),
            unit: Unit::Percent,
            value: v,
            source: "/proc/stat",
        }
    }

    #[test]
    fn samples_rollups_query_and_retention() {
        let dir = tempfile::tempdir().unwrap();
        let mut db = Db::open(&dir.path().join("h.db"), OpenMode::ReadWriteMigrate).unwrap();
        let c = db.connection_mut();
        let mut cache = SeriesCache::default();
        let base = 1_700_000_000_000i64 / 300_000 * 300_000;
        // 10-second samples for 10 minutes; one missing value; a gap of 2 min.
        for i in 0..60i64 {
            if (30..42).contains(&i) {
                continue; // gap: collector did not run
            }
            let v = if i == 5 {
                Err(MissingReason::PermissionDenied)
            } else {
                Ok(i as f64)
            };
            write_samples(
                c,
                &mut cache,
                UnixMillis(base + i * 10_000),
                &[metric("host.cpu.util", v)],
            )
            .unwrap();
        }
        let now = UnixMillis(base + 11 * 60_000);
        assert_eq!(maintain(c, now, 100).unwrap(), 2);
        let r: Vec<(i64, i64, f64)> = c
            .prepare("SELECT n, n_missing, sum FROM rollups WHERE bucket_s = 300 ORDER BY bucket_start_ms")
            .unwrap()
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        assert_eq!(r.len(), 2);
        assert_eq!((r[0].0, r[0].1), (29, 1));
        assert_eq!(r[1].0, 18);
        // Raw query shows the missing sample and leaves the gap absent.
        let q = query(c, "host.cpu.util", "cpu", Range::H1, now, 10_000)
            .unwrap()
            .unwrap();
        assert_eq!(q.points.len(), 48);
        assert_eq!(q.points[5].avg, None);
        assert_eq!(q.points[5].n_missing, 1);
        // 1 d range uses 5-minute rollups with true averages.
        let q = query(c, "host.cpu.util", "cpu", Range::D1, now, 10_000)
            .unwrap()
            .unwrap();
        assert_eq!(q.step_ms, 300_000);
        let expect0 = ((0..30).filter(|&i| i != 5).sum::<i64>()) as f64 / 29.0;
        assert!((q.points[0].avg.unwrap() - expect0).abs() < 1e-9);
        assert_eq!(
            query(c, "nope", "cpu", Range::H1, now, 10_000)
                .unwrap()
                .map(|_| ()),
            None
        );
        // Retention removes raw samples older than 7 days.
        maintain(c, UnixMillis(base + RAW_RETENTION_MS + 11 * 60_000), 10).unwrap();
        let n: i64 = c
            .query_row("SELECT COUNT(*) FROM samples", [], |r| r.get(0))
            .unwrap();
        assert_eq!(n, 0);
    }
}
