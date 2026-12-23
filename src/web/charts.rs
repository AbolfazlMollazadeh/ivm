//! `/api/v1/charts`: stored history for charts, as columns of equal length.
//!
//! One request returns everything a page draws. Each part has its own grid
//! (`from`, `step`): never finer than the data was measured, at most 300
//! values, averages together with the peak of each step. A step without a
//! measurement is `null`, so a chart shows a gap, never a zero.

use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use rusqlite::{Connection, OptionalExtension, params};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::sync::Mutex;

use super::api::{AppState, err};
use crate::domain::UnixMillis;

const MIN: i64 = 60_000;
const HOUR: i64 = 60 * MIN;

/// Span and finest step of a range.
fn window(range: &str) -> Option<(i64, i64)> {
    Some(match range {
        "1h" => (HOUR, MIN),
        "6h" => (6 * HOUR, 2 * MIN),
        "24h" => (24 * HOUR, 5 * MIN),
        "7d" => (168 * HOUR, 40 * MIN),
        "30d" => (720 * HOUR, 3 * HOUR),
        _ => return None,
    })
}

#[derive(Clone, Copy)]
struct Grid {
    from: i64,
    step: i64,
    n: usize,
    now: i64,
}

impl Grid {
    /// `every`: how often the data is measured, in ms.
    fn new(now: i64, (span, step): (i64, i64), every: i64) -> Self {
        let step = (every.max(1) + step - 1) / step * step;
        // The step that has just begun would always look like a gap.
        let end = now / step * step
            + if now % step >= step.min(every * 3 / 2) {
                step
            } else {
                0
            };
        let n = span.div_euclid(step).max(1);
        Self {
            from: end - n * step,
            step,
            n: usize::try_from(n).unwrap_or(1),
            now,
        }
    }
    fn at(&self, k: i64) -> Option<usize> {
        usize::try_from(k).ok().filter(|k| *k < self.n)
    }
    fn json(&self, more: Value) -> Value {
        let mut v = json!({ "from": self.from, "step": self.step, "n": self.n, "to": self.now });
        if let (Some(a), Value::Object(b)) = (v.as_object_mut(), more) {
            a.extend(b);
        }
        v
    }
}

type Column = Vec<Option<f64>>;

/// Numbers short enough for a chart: three significant digits.
fn short(v: Option<f64>) -> Value {
    let Some(v) = v.filter(|v| v.is_finite()) else {
        return Value::Null;
    };
    let digits = if v.abs() >= 100.0 {
        1.0
    } else if v.abs() >= 1.0 {
        10.0
    } else {
        1000.0
    };
    let r = (v * digits).round() / digits;
    if r.fract() == 0.0 {
        json!(r as i64)
    } else {
        json!(r)
    }
}

fn column(v: &[Option<f64>]) -> Value {
    Value::Array(v.iter().map(|x| short(*x)).collect())
}

/// First moment with a value: where a range is only partly covered.
fn first(g: &Grid, columns: &[&Column]) -> Option<i64> {
    (0..g.n)
        .find(|i| columns.iter().any(|c| c[*i].is_some()))
        .map(|i| g.from + i as i64 * g.step)
}

// -------------------------------------------------------------------- host

/// Average and peak per step of all series of one kind. Several subjects
/// (interfaces, disks) are added up; a step where one of them is missing is
/// a gap, not a smaller total.
fn series(
    c: &Connection,
    g: &Grid,
    kind: &str,
    subject: &str,
) -> rusqlite::Result<(Column, Column)> {
    // Five-minute rollups are enough above a day and far cheaper to read.
    let sql = if g.step <= 5 * MIN {
        "SELECT s.id, (x.ts_ms - ?1) / ?2, AVG(x.value), MAX(x.value)
           FROM series s JOIN samples x ON x.series_id = s.id
          WHERE s.kind = ?3 AND s.subject LIKE ?4 AND x.ts_ms >= ?1 AND x.value IS NOT NULL GROUP BY 1, 2"
    } else {
        "SELECT s.id, (r.bucket_start_ms - ?1) / ?2, SUM(r.sum) / SUM(r.n), MAX(r.max)
           FROM series s JOIN rollups r ON r.series_id = s.id
          WHERE r.bucket_s = 300 AND s.kind = ?3 AND s.subject LIKE ?4 AND r.bucket_start_ms >= ?1 AND r.n > 0 GROUP BY 1, 2"
    };
    let mut names =
        c.prepare_cached("SELECT id, subject FROM series WHERE kind = ?1 AND subject LIKE ?2")?;
    // A mapped disk or an array is counted with the disks it is made of.
    let skip: Vec<i64> = names
        .query_map([kind, subject], |r| Ok((r.get(0)?, r.get::<_, String>(1)?)))?
        .filter_map(Result::ok)
        .filter(|x| !crate::linux::host::stack::real_disk(&x.1))
        .map(|x: (i64, String)| x.0)
        .collect();
    let mut ids = std::collections::BTreeSet::new();
    let mut sum = vec![(0usize, 0.0, 0.0); g.n];
    let mut st = c.prepare_cached(sql)?;
    let mut rows = st.query(params![g.from, g.step, kind, subject])?;
    while let Some(r) = rows.next()? {
        let id = r.get(0)?;
        if skip.contains(&id) {
            continue;
        }
        ids.insert(id);
        if let Some(k) = g.at(r.get(1)?) {
            sum[k].0 += 1;
            sum[k].1 += r.get::<_, f64>(2)?;
            sum[k].2 += r.get::<_, f64>(3)?;
        }
    }
    let all = |x: &(usize, f64, f64)| x.0 > 0 && x.0 == ids.len();
    Ok((
        sum.iter().map(|x| all(x).then_some(x.1)).collect(),
        sum.iter().map(|x| all(x).then_some(x.2)).collect(),
    ))
}

fn scale(v: Column, f: impl Fn(f64) -> f64) -> Column {
    v.into_iter().map(|x| x.map(&f)).collect()
}

fn host(c: &Connection, g: &Grid, io: bool) -> rusqlite::Result<Value> {
    let pct = |v: f64| v.clamp(0.0, 100.0);
    let mbps = |v: f64| v * 8.0 / 1e6;
    let (cpu, cpu_max) = series(c, g, "host.cpu.util", "cpu")?;
    let mem = series(c, g, "host.mem.available_pct", "memory")?.0;
    let mem = scale(mem, |v| pct(100.0 - v));
    let disk = scale(series(c, g, "host.fs.used_pct", "/")?.0, pct);
    let (rx, rx_max) = series(c, g, "host.net.rx_bps", "%|physical")?;
    let (tx, tx_max) = series(c, g, "host.net.tx_bps", "%|physical")?;
    let since = first(g, &[&cpu, &mem, &disk, &rx]);
    let mut v = json!({
        "since": since,
        "cpu": column(&scale(cpu, pct)), "cpu_max": column(&scale(cpu_max, pct)),
        "mem": column(&mem), "disk": column(&disk),
        "rx": column(&scale(rx, mbps)), "tx": column(&scale(tx, mbps)),
        "rx_max": column(&scale(rx_max, mbps)), "tx_max": column(&scale(tx_max, mbps)),
    });
    if io {
        for (k, kind) in [
            ("read", "host.disk.read_bps"),
            ("write", "host.disk.write_bps"),
        ] {
            v[k] = column(&scale(series(c, g, kind, "%")?.0, |b| b / 1e6));
        }
    }
    Ok(g.json(v))
}

// ----------------------------------------------------------------- monitor

fn monitor(
    c: &Connection,
    now: i64,
    w: (i64, i64),
    id: i64,
    family: Option<&str>,
) -> rusqlite::Result<Option<Value>> {
    let t: Option<(i64, String)> = c
        .query_row(
            "SELECT interval_s, families FROM targets WHERE id = ?1",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    let Some((every, families)) = t else {
        return Ok(None);
    };
    // The family that answers, unless one was named.
    let family = match (family, families.as_str()) {
        (Some(f), "both") => f.to_string(),
        (_, "v6") => "v6".into(),
        (_, "v4") => "v4".into(),
        _ => c
            .query_row(
                "SELECT family FROM check_results WHERE target_id = ?1 AND slot_start_ms >= ?2 AND outcome <> 'unknown' ORDER BY family LIMIT 1",
                params![id, now - w.0],
                |r| r.get(0),
            )
            .optional()?
            .unwrap_or_else(|| "v4".into()),
    };
    let g = Grid::new(now, w, every * 1000);
    let mut col: [Column; 7] = std::array::from_fn(|_| vec![None; g.n]);
    let mut st = c.prepare_cached(
        "SELECT (slot_start_ms - ?3) / ?4,
                AVG(CASE WHEN outcome = 'ok' THEN COALESCE(rtt_avg_ms, latency_ms) END),
                MAX(CASE WHEN outcome = 'ok' THEN COALESCE(rtt_max_ms, rtt_avg_ms, latency_ms) END),
                AVG(jitter_ms), SUM(sent), SUM(received), SUM(outcome = 'ok'), SUM(outcome = 'failed')
           FROM check_results WHERE target_id = ?1 AND family = ?2 AND slot_start_ms >= ?3 GROUP BY 1",
    )?;
    let mut rows = st.query(params![id, family, g.from, g.step])?;
    let (mut sent, mut received, mut ok, mut failed) = (0i64, 0i64, 0i64, 0i64);
    while let Some(r) = rows.next()? {
        let Some(k) = g.at(r.get(0)?) else { continue };
        let n = |i| Ok::<_, rusqlite::Error>(r.get::<_, Option<i64>>(i)?.unwrap_or(0));
        let (s, v, o, f) = (n(4)?, n(5)?, n(6)?, n(7)?);
        sent += s;
        received += v;
        ok += o;
        failed += f;
        for (i, x) in [1, 2, 3].into_iter().enumerate() {
            col[i][k] = r.get(x)?;
        }
        // Shares come from counts, never from averages of shares.
        col[3][k] = (s > 0).then(|| (s - v.min(s)) as f64 / s as f64 * 100.0);
        col[4][k] = (o + f > 0).then(|| o as f64 / (o + f) as f64 * 100.0);
        col[5][k] = Some(o as f64);
        col[6][k] = Some(f as f64);
    }
    let since = first(&g, &[&col[4]]);
    // Of all successful checks, not of the averages that are drawn.
    let (n, low, avg, high): (i64, Option<f64>, Option<f64>, Option<f64>) = c
        .prepare_cached(
            "SELECT COUNT(v), MIN(v), AVG(v), MAX(v) FROM (SELECT COALESCE(rtt_avg_ms, latency_ms) v FROM check_results
              WHERE target_id = ?1 AND family = ?2 AND slot_start_ms >= ?3 AND outcome = 'ok')",
        )?
        .query_row(params![id, family, g.from], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
        })?;
    // Below 20 checks the 95th percentile is only the highest value.
    let p95: Option<f64> = if n < 20 {
        None
    } else {
        c.prepare_cached(
            "SELECT COALESCE(rtt_avg_ms, latency_ms) v FROM check_results
              WHERE target_id = ?1 AND family = ?2 AND slot_start_ms >= ?3 AND outcome = 'ok' AND v IS NOT NULL
              ORDER BY v LIMIT 1 OFFSET ?4",
        )?
        .query_row(params![id, family, g.from, (n * 95 + 99) / 100 - 1], |r| r.get(0))
        .optional()?
    };
    Ok(Some(g.json(json!({
        "min": short(low), "avg": short(avg), "p95": short(p95), "max": short(high),
        "id": id, "family": family, "since": since,
        "ms": column(&col[0]), "ms_max": column(&col[1]), "jitter": column(&col[2]),
        "loss": column(&col[3]), "up": column(&col[4]),
        "ok": ok, "failed": failed, "sent": sent, "received": received,
    }))))
}

// ----------------------------------------------------------- subscriptions

/// Tests of configurations: how many succeeded and failed. Tests without a
/// clear result are counted apart.
fn subs(c: &Connection, now: i64, w: (i64, i64), sub: Option<i64>) -> rusqlite::Result<Value> {
    let every: Option<i64> = c.query_row(
        "SELECT MAX(test_interval_s) FROM subscriptions WHERE enabled = 1 AND (?1 IS NULL OR id = ?1)",
        [sub],
        |r| r.get(0),
    )?;
    let g = Grid::new(now, w, every.unwrap_or(300) * 1000);
    let mut col: [Column; 3] = std::array::from_fn(|_| vec![None; g.n]);
    let mut total = [0i64; 3];
    let sql = if sub.is_some() {
        "SELECT (t.ts_ms - ?1) / ?2, SUM(t.outcome = 'verified'), SUM(t.outcome IN ('inconclusive', 'waiting', 'unsupported', 'unknown')), COUNT(*), AVG(CASE WHEN t.outcome = 'verified' THEN t.request_ms END)
           FROM sub_configs f JOIN config_tests t ON t.config_id = f.id WHERE f.sub_id = ?3 AND t.ts_ms >= ?1 GROUP BY 1"
    } else {
        "SELECT (ts_ms - ?1) / ?2, SUM(outcome = 'verified'), SUM(outcome IN ('inconclusive', 'waiting', 'unsupported', 'unknown')), COUNT(*), AVG(CASE WHEN outcome = 'verified' THEN request_ms END)
           FROM config_tests WHERE ts_ms >= ?1 AND ?3 IS NULL GROUP BY 1"
    };
    let mut st = c.prepare_cached(sql)?;
    let mut rows = st.query(params![g.from, g.step, sub])?;
    while let Some(r) = rows.next()? {
        let Some(k) = g.at(r.get(0)?) else { continue };
        let (ok, open, all) = (
            r.get::<_, i64>(1)?,
            r.get::<_, i64>(2)?,
            r.get::<_, i64>(3)?,
        );
        let bad = all - ok - open;
        for (i, x) in [ok, bad, open].into_iter().enumerate() {
            total[i] += x;
        }
        col[0][k] = (ok + bad > 0).then_some(ok as f64);
        col[1][k] = (ok + bad > 0).then_some(bad as f64);
        col[2][k] = r.get(4)?;
    }
    let since = first(&g, &[&col[0]]);
    Ok(g.json(json!({
        "since": since, "ok": column(&col[0]), "failed": column(&col[1]), "ms": column(&col[2]),
        "tests": { "ok": total[0], "failed": total[1], "unclear": total[2] },
    })))
}

// -------------------------------------------------------------- VPN panels

#[derive(Default)]
struct Flow {
    /// Bytes per step, down and up, with the time they cover.
    down: BTreeMap<usize, (f64, f64)>,
    up: BTreeMap<usize, (f64, f64)>,
    total: [u64; 2],
    resets: u32,
    failed: u32,
    reads: u32,
    online: BTreeMap<usize, f64>,
    first: Option<i64>,
    last: Option<i64>,
    /// The newest good read has counters.
    counts: bool,
    seen: bool,
}

/// Traffic of one panel from its cumulative counters. A lower counter is a
/// restart of the panel: that pair is left out, so a total is never too
/// high. Bytes across an outage count for the total, but have no rate.
fn flow(c: &Connection, g: &Grid, panel: i64, every: i64) -> rusqlite::Result<Flow> {
    let mut f = Flow::default();
    let mut st = c.prepare_cached(
        "SELECT ts_ms, ok, snapshot ->> '$.traffic.down_bytes', snapshot ->> '$.traffic.up_bytes', snapshot ->> '$.users.online'
           FROM panel_reads WHERE panel_id = ?1 AND ts_ms >= ?2 ORDER BY ts_ms",
    )?;
    let mut rows = st.query(params![panel, g.from])?;
    let mut before: Option<(i64, [Option<u64>; 2])> = None;
    while let Some(r) = rows.next()? {
        let t: i64 = r.get(0)?;
        f.reads += 1;
        if r.get::<_, i64>(1)? == 0 {
            f.failed += 1;
            continue;
        }
        let n = |i| {
            Ok::<_, rusqlite::Error>(
                r.get::<_, Option<i64>>(i)?
                    .and_then(|v| u64::try_from(v).ok()),
            )
        };
        let now = [n(2)?, n(3)?];
        let k = g.at((t - g.from) / g.step);
        if let (Some(k), Some(o)) = (k, r.get::<_, Option<i64>>(4)?) {
            f.online.insert(k, o as f64);
        }
        f.seen = true;
        f.counts = now.iter().any(Option::is_some);
        if !f.counts {
            continue;
        }
        f.first = f.first.or(Some(t));
        f.last = Some(t);
        if let Some((t0, old)) = before {
            let gap = t - t0 > every * 3 + MIN;
            let mut reset = false;
            for (i, map) in [&mut f.down, &mut f.up].into_iter().enumerate() {
                let (Some(a), Some(b)) = (old[i], now[i]) else {
                    continue;
                };
                if b < a {
                    reset = true;
                    continue;
                }
                f.total[i] += b - a;
                if let Some(k) = k.filter(|_| !gap) {
                    let e = map.entry(k).or_default();
                    e.0 += (b - a) as f64;
                    e.1 += (t - t0) as f64 / 1000.0;
                }
            }
            f.resets += u32::from(reset);
        }
        before = Some((t, now));
    }
    Ok(f)
}

/// Traffic of one panel, or the sum over all that report it.
fn traffic(c: &Connection, now: i64, w: (i64, i64), panel: Option<i64>) -> rusqlite::Result<Value> {
    let list: Vec<_> = crate::panels::list(c)?
        .into_iter()
        .filter(|p| panel.map_or(p.enabled, |id| id == p.id))
        .collect();
    let every = list
        .iter()
        .map(|p| i64::from(p.interval_s))
        .max()
        .unwrap_or(60)
        * 1000;
    let g = Grid::new(now, w, every);
    let mut flows = Vec::new();
    let mut about = Vec::new();
    for p in &list {
        let f = flow(c, &g, p.id, i64::from(p.interval_s) * 1000)?;
        let has = f.first.is_some();
        about.push(json!({
            "id": p.id, "name": p.name,
            // Nothing read yet is not the same as "cannot".
            "supported": if f.seen { Some(f.counts || has) } else { None },
            "last": f.last,
        }));
        flows.push(f);
    }
    let with: Vec<&Flow> = flows.iter().filter(|f| f.first.is_some()).collect();
    // Where one of them has no measurement, a sum would be too small.
    let rate = |pick: fn(&Flow) -> &BTreeMap<usize, (f64, f64)>| -> Column {
        (0..g.n)
            .map(|k| {
                let end = g.from + (k as i64 + 1) * g.step;
                let on: Vec<_> = with
                    .iter()
                    .filter(|f| f.first.is_some_and(|t| t < end))
                    .collect();
                let v: Option<Vec<f64>> = on
                    .iter()
                    .map(|f| {
                        pick(f)
                            .get(&k)
                            .filter(|x| x.1 > 0.0)
                            .map(|x| x.0 * 8.0 / 1e6 / x.1)
                    })
                    .collect();
                v.filter(|v| !v.is_empty()).map(|v| v.iter().sum())
            })
            .collect()
    };
    let (down, up) = (rate(|f| &f.down), rate(|f| &f.up));
    let online: Column = match &flows[..] {
        [f] => (0..g.n).map(|k| f.online.get(&k).copied()).collect(),
        _ => Vec::new(),
    };
    let sum = |i: usize| (!with.is_empty()).then(|| with.iter().map(|f| f.total[i]).sum::<u64>());
    Ok(g.json(json!({
        "since": with.iter().filter_map(|f| f.first).max(),
        "down": column(&down), "up": column(&up), "online": column(&online),
        "down_bytes": sum(0), "up_bytes": sum(1),
        "resets": flows.iter().map(|f| f.resets).sum::<u32>(),
        "reads": flows.iter().map(|f| f.reads).sum::<u32>(),
        "failed": flows.iter().map(|f| f.failed).sum::<u32>(),
        "panels": about,
    })))
}

// ------------------------------------------------------------------- nodes

fn node(c: &Connection, now: i64, w: (i64, i64), id: i64) -> rusqlite::Result<Option<Value>> {
    let known: Option<i64> = c
        .query_row("SELECT id FROM agents WHERE id = ?1", [id], |r| r.get(0))
        .optional()?;
    if known.is_none() {
        return Ok(None);
    }
    let g = Grid::new(now, w, i64::from(crate::agents::HEARTBEAT_S) * 1000);
    const KEYS: [&str; 13] = [
        "cpu", "cpu_max", "mem", "disk", "swap", "load", "rx", "tx", "rx_max", "tx_max", "rtt",
        "read", "write",
    ];
    let mut col: [Column; 13] = std::array::from_fn(|_| vec![None; g.n]);
    let mut st = c.prepare_cached(
        "SELECT (ts_ms - ?2) / ?3, AVG(cpu_pct), MAX(cpu_pct), AVG(mem_pct), AVG(disk_pct), AVG(swap_pct), AVG(load1),
                AVG(rx_bps) * 8e-6, AVG(tx_bps) * 8e-6, MAX(rx_bps) * 8e-6, MAX(tx_bps) * 8e-6,
                AVG(extra ->> 'mother_rtt_ms'), AVG(extra ->> 'disk_read_bps') / 1e6, AVG(extra ->> 'disk_write_bps') / 1e6
           FROM agent_samples WHERE agent_id = ?1 AND ts_ms >= ?2 GROUP BY 1",
    )?;
    let mut rows = st.query(params![id, g.from, g.step])?;
    while let Some(r) = rows.next()? {
        let Some(k) = g.at(r.get(0)?) else { continue };
        for (i, c) in col.iter_mut().enumerate() {
            c[k] = r.get(i + 1)?;
        }
    }
    let last: Option<i64> = c.query_row(
        "SELECT MAX(ts_ms) FROM agent_samples WHERE agent_id = ?1",
        [id],
        |r| r.get(0),
    )?;
    let mut v = json!({ "id": id, "since": first(&g, &[&col[0], &col[2]]), "last": last });
    for (k, x) in KEYS.iter().zip(&col) {
        // A value this node never sends takes no space.
        if x.iter().any(Option::is_some) {
            v[*k] = column(x);
        }
    }
    Ok(Some(g.json(v)))
}

// ----------------------------------------------------------------- request

#[derive(Deserialize, Clone, PartialEq, Debug)]
#[serde(deny_unknown_fields)]
pub struct Ask {
    range: String,
    /// Comma list: host, io, monitor, subs, traffic, node.
    parts: String,
    monitor: Option<i64>,
    family: Option<String>,
    sub: Option<i64>,
    /// None: all panels.
    panel: Option<i64>,
    node: Option<i64>,
}

fn answer(c: &Connection, q: &Ask, now: i64) -> Result<Value, &'static str> {
    let w = window(&q.range).ok_or("bad_range")?;
    let mut out = json!({ "at": now, "range": q.range });
    let parts: Vec<&str> = q.parts.split(',').collect();
    if parts.len() > 6 {
        return Err("bad_parts");
    }
    let e = |_: rusqlite::Error| "unavailable";
    for (table, id) in [("subscriptions", q.sub), ("panels", q.panel)] {
        if let Some(id) = id {
            let sql = format!("SELECT EXISTS (SELECT 1 FROM {table} WHERE id = ?1)");
            if !c.query_row(&sql, [id], |r| r.get(0)).map_err(e)? {
                return Err("not_found");
            }
        }
    }
    for p in &parts {
        out[*p] = match (*p, q.monitor, q.node) {
            ("host", ..) => host(c, &Grid::new(now, w, MIN), parts.contains(&"io")).map_err(e)?,
            ("io", ..) => Value::Null,
            ("subs", ..) => subs(c, now, w, q.sub).map_err(e)?,
            ("traffic", ..) => traffic(c, now, w, q.panel).map_err(e)?,
            ("monitor", Some(id), _) => monitor(c, now, w, id, q.family.as_deref())
                .map_err(e)?
                .ok_or("not_found")?,
            ("node", _, Some(id)) => node(c, now, w, id).map_err(e)?.ok_or("not_found")?,
            _ => return Err("bad_parts"),
        };
    }
    Ok(out)
}

/// The last few answers: several open pages, or a return to one, do not read
/// the same history again.
static RECENT: Mutex<Vec<(Ask, i64, String)>> = Mutex::new(Vec::new());
const RECENT_MAX: usize = 6;

fn recent() -> std::sync::MutexGuard<'static, Vec<(Ask, i64, String)>> {
    RECENT
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

pub async fn charts(
    State(st): State<AppState>,
    headers: HeaderMap,
    Query(q): Query<Ask>,
) -> Response {
    if let Err(r) = st.require(&headers, false).await {
        return r;
    }
    let Some((_, step)) = window(&q.range) else {
        return err(StatusCode::BAD_REQUEST, "bad_range");
    };
    if q.parts.len() > 60
        || q.family
            .as_deref()
            .is_some_and(|f| !matches!(f, "v4" | "v6"))
    {
        return err(StatusCode::BAD_REQUEST, "bad_parts");
    }
    let now = UnixMillis::now().0;
    let keep = (step / 4).clamp(15_000, 10 * MIN);
    let hit = {
        let mut l = recent();
        l.retain(|x| (0..10 * MIN).contains(&(now - x.1)));
        l.iter()
            .find(|x| x.0 == q && now - x.1 < keep)
            .map(|x| x.2.clone())
    };
    let body = match hit {
        Some(b) => b,
        None => {
            let ask = q.clone();
            let r = st
                .with_db(move |db| answer(db.connection(), &ask, now).map(|v| v.to_string()))
                .await;
            match r {
                Some(Ok(b)) => {
                    let mut l = recent();
                    l.retain(|x| x.0 != q);
                    if l.len() >= RECENT_MAX {
                        l.remove(0);
                    }
                    l.push((q, now, b.clone()));
                    b
                }
                Some(Err("not_found")) => return err(StatusCode::NOT_FOUND, "not_found"),
                Some(Err(e @ ("bad_parts" | "bad_range"))) => {
                    return err(StatusCode::BAD_REQUEST, e);
                }
                _ => return err(StatusCode::SERVICE_UNAVAILABLE, "unavailable"),
            }
        }
    };
    ([(header::CONTENT_TYPE, "application/json")], body).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::{Db, OpenMode};

    const NOW: i64 = 1_800_000_000_000;

    fn db() -> (tempfile::TempDir, Db) {
        let d = tempfile::tempdir().unwrap();
        let db = Db::open(&d.path().join("d.db"), OpenMode::ReadWriteMigrate).unwrap();
        (d, db)
    }

    fn ask(range: &str, parts: &str) -> Ask {
        Ask {
            range: range.into(),
            parts: parts.into(),
            monitor: Some(1),
            family: None,
            sub: None,
            panel: None,
            node: Some(1),
        }
    }

    #[test]
    fn every_range_has_its_own_span_and_a_bounded_number_of_values() {
        let (_d, db) = db();
        for (r, span) in [("1h", 1), ("6h", 6), ("24h", 24), ("7d", 168), ("30d", 720)] {
            let v = answer(db.connection(), &ask(r, "host,subs,traffic"), NOW).unwrap();
            for p in ["host", "subs", "traffic"] {
                let (n, step) = (v[p]["n"].as_i64().unwrap(), v[p]["step"].as_i64().unwrap());
                assert!((10..=300).contains(&n), "{r} {p}: {n}");
                assert!((n * step - span * HOUR).abs() <= step, "{r} {p}");
            }
            assert_eq!(
                v["host"]["cpu"].as_array().unwrap().len() as i64,
                v["host"]["n"].as_i64().unwrap()
            );
            assert!(
                v["host"]["since"].is_null(),
                "nothing measured, nothing invented"
            );
        }
        assert!(answer(db.connection(), &ask("12h", "host"), NOW).is_err());
        assert!(answer(db.connection(), &ask("1h", "secrets"), NOW).is_err());
        assert_eq!(
            answer(db.connection(), &ask("1h", "monitor"), NOW),
            Err("not_found")
        );
        assert_eq!(
            answer(db.connection(), &ask("1h", "node"), NOW),
            Err("not_found")
        );
    }

    #[test]
    fn shares_come_from_counts_and_gaps_stay_empty() {
        let (_d, db) = db();
        let c = db.connection();
        c.execute_batch(
            "INSERT INTO targets(id, name, grp, protocol, host, families, interval_s, timeout_ms, enabled, approved_at_ms, created_ms)
             VALUES (1, 'a', 'custom', 'icmp', 'a.example', 'v4', 60, 5000, 1, 1, 1);",
        )
        .unwrap();
        let add = |min: i64, outcome: &str, sent: i64, got: i64, ms: Option<f64>| {
            let t = (NOW / MIN - min) * MIN;
            c.execute(
                "INSERT INTO check_results(target_id, family, slot_start_ms, ts_ms, outcome, stage, rtt_avg_ms, rtt_max_ms, sent, received)
                 VALUES (1, 'v4', ?1, ?1, ?2, 'icmp', ?3, ?3 * 2, ?4, ?5)",
                params![t, outcome, ms, sent, got],
            )
            .unwrap();
        };
        // One step of five minutes: 1 of 10 and 9 of 10 lost is 50% of 20.
        let base = (NOW / (5 * MIN)) * 5;
        let k = NOW / MIN - base;
        add(k + 20, "ok", 10, 9, Some(10.0));
        add(k + 19, "ok", 10, 1, Some(30.0));
        add(k + 18, "failed", 10, 0, None);
        add(k + 17, "unknown", 0, 0, None);
        let v = answer(c, &ask("24h", "monitor"), NOW).unwrap();
        let m = &v["monitor"];
        let i = m["ms"]
            .as_array()
            .unwrap()
            .iter()
            .position(|x| !x.is_null())
            .unwrap();
        assert_eq!(m["ms"][i], json!(20));
        assert_eq!(m["ms_max"][i], json!(60), "the peak stays visible");
        assert_eq!(m["loss"][i], json!(66.7));
        assert_eq!(m["up"][i], json!(66.7), "unknown is no failure");
        assert!(m["up"][i + 1].is_null() && m["up"][i - 1].is_null());
        assert_eq!((m["ok"].as_i64(), m["failed"].as_i64()), (Some(2), Some(1)));
        assert_eq!(
            (&m["min"], &m["avg"], &m["max"]),
            (&json!(10), &json!(20), &json!(30))
        );
        assert!(m["p95"].is_null(), "two checks have no 95th percentile");
        for k in 0..100 {
            add(200 + k, "ok", 1, 1, Some(1.0 + k as f64));
        }
        let v = answer(c, &ask("24h", "monitor"), NOW).unwrap();
        assert_eq!(v["monitor"]["p95"], json!(95));
    }

    fn panel(c: &Connection, id: i64, reads: &[(i64, Option<(u64, u64)>)]) {
        c.execute(
            "INSERT INTO panels(id, kind, name, base_url, auth, secret_id, enabled, interval_s, created_ms)
             VALUES (?1, 'marzban', 'P' || ?1, 'https://p.example/', 'password', 'x', 1, 60, 1)",
            [id],
        )
        .unwrap();
        for (min, x) in reads {
            let s = json!({ "users": { "online": 3 },
                "traffic": x.map(|(d, u)| json!({ "down_bytes": d, "up_bytes": u })) });
            c.execute(
                "INSERT INTO panel_reads(panel_id, ts_ms, ok, snapshot) VALUES (?1, ?2, 1, ?3)",
                params![id, NOW - min * MIN, s.to_string()],
            )
            .unwrap();
        }
    }

    #[test]
    fn a_counter_reset_and_an_outage_never_invent_traffic() {
        let (_d, db) = db();
        let c = db.connection();
        let mb = 1_000_000;
        panel(
            c,
            1,
            &[
                (30, Some((100 * mb, 10 * mb))),
                (29, Some((160 * mb, 16 * mb))),
                // The panel restarted.
                (28, Some((5 * mb, mb))),
                (27, Some((65 * mb, 7 * mb))),
                // Ten minutes without an answer.
                (17, Some((365 * mb, 37 * mb))),
                (16, Some((425 * mb, 43 * mb))),
            ],
        );
        let v = answer(c, &ask("1h", "traffic"), NOW).unwrap();
        let t = &v["traffic"];
        assert_eq!(t["resets"], json!(1));
        assert_eq!(t["down_bytes"], json!(480 * mb), "60 + 60 + 300 + 60");
        let rates: Vec<f64> = t["down"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(Value::as_f64)
            .collect();
        assert_eq!(
            rates,
            [8.0, 8.0, 8.0],
            "no rate for the reset or the outage"
        );
    }

    #[test]
    fn a_sum_is_complete_or_a_gap_and_unsupported_is_not_zero() {
        let (_d, db) = db();
        let c = db.connection();
        let up = |a: i64, b: i64| -> Vec<(i64, Option<(u64, u64)>)> {
            (b..=a)
                .rev()
                .map(|m| (m, Some(((100 - m as u64) * 7_500_000, 0))))
                .collect()
        };
        panel(c, 1, &up(30, 1));
        panel(c, 2, &up(30, 15));
        panel(c, 3, &[(5, None)]);
        let v = answer(c, &ask("1h", "traffic"), NOW).unwrap();
        let t = &v["traffic"];
        let d: Vec<f64> = t["down"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(Value::as_f64)
            .collect();
        assert!(!d.is_empty() && d.iter().all(|x| *x == 2.0), "{d:?}");
        assert!(d.len() < 18, "steps without the second panel are gaps");
        assert_eq!(t["panels"][2]["supported"], json!(false));
        let mut only = ask("1h", "traffic");
        only.panel = Some(3);
        let v = answer(c, &only, NOW).unwrap();
        assert!(
            v["traffic"]["down_bytes"].is_null(),
            "unsupported is not zero"
        );
    }

    #[test]
    fn unclear_tests_are_neither_success_nor_failure() {
        let (_d, db) = db();
        let c = db.connection();
        c.execute_batch(&format!(
            "INSERT INTO subscriptions(id, name, secret_id, host_hint, interval_s, test_interval_s, enabled, created_ms) VALUES (1, 's', 'x', 'h', 3600, 600, 1, 1);
             INSERT INTO sub_configs(id, sub_id, family, transport, secret_id, first_seen_ms, last_seen_ms) VALUES ('a', 1, 'vless', 'tcp', 'a', 1, 1);
             INSERT INTO config_tests(config_id, ts_ms, outcome, stage, reason, engine) VALUES
               ('a', {a}, 'verified', 5, '', 'e'), ('a', {b}, 'traffic_failed', 2, '', 'e'), ('a', {c}, 'inconclusive', 2, '', 'e');",
            a = NOW - 50 * MIN, b = NOW - 40 * MIN, c = NOW - 30 * MIN
        ))
        .unwrap();
        for sub in [None, Some(1)] {
            let mut q = ask("1h", "subs");
            q.sub = sub;
            let v = answer(c, &q, NOW).unwrap();
            assert_eq!(
                v["subs"]["tests"],
                json!({ "ok": 1, "failed": 1, "unclear": 1 })
            );
        }
    }
}
