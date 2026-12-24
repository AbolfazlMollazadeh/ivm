//! Network traffic of this server and of each node against the link's
//! capacity and against their own usual traffic.
//!
//! Capacity is known only when the network card reports its speed or the
//! operator enters what was bought. Without it there is no percentage:
//! virtual servers often report nothing or a number that means nothing.

use rusqlite::{Connection, OptionalExtension, params};
use serde::Serialize;
use std::collections::{BTreeMap, HashMap};
use std::sync::{LazyLock, Mutex};

/// Speeds entered by the operator in Mbit/s, by source.
const SETTING: &str = "link_speeds";
/// Fastest link that can be entered.
pub const MAX_MBPS: f64 = 400_000.0;

fn key(agent: Option<i64>) -> String {
    agent.map_or("mother".into(), |a| format!("agent-{a}"))
}

fn speeds(c: &Connection) -> rusqlite::Result<BTreeMap<String, f64>> {
    Ok(crate::settings::get(c, SETTING)?.unwrap_or_default())
}

/// The link speed the operator entered for this source.
pub fn entered(c: &Connection, agent: Option<i64>) -> rusqlite::Result<Option<f64>> {
    Ok(speeds(c)?.get(&key(agent)).copied())
}

pub fn enter(c: &Connection, agent: Option<i64>, mbps: Option<f64>) -> rusqlite::Result<()> {
    let mut m = speeds(c)?;
    match mbps {
        Some(v) => m.insert(key(agent), v),
        None => m.remove(&key(agent)),
    };
    crate::settings::put(c, SETTING, &m)
}

const MBPS: f64 = 8.0 / 1e6;

/// Received and sent bytes per second over time, summed over physical
/// interfaces. A reading with an interface missing is no total.
fn rates(
    c: &Connection,
    agent: Option<i64>,
    from: i64,
) -> rusqlite::Result<Vec<(i64, [Option<f64>; 2])>> {
    if let Some(a) = agent {
        return c
            .prepare_cached(
                "SELECT ts_ms, rx_bps, tx_bps FROM agent_samples WHERE agent_id = ?1 AND ts_ms >= ?2 ORDER BY ts_ms",
            )?
            .query_map(params![a, from], |r| Ok((r.get(0)?, [r.get(1)?, r.get(2)?])))?
            .collect();
    }
    let mut by: BTreeMap<i64, [Option<f64>; 2]> = BTreeMap::new();
    let mut st = c.prepare_cached(
        "SELECT x.ts_ms, s.kind = 'host.net.tx_bps', CASE WHEN COUNT(x.value) = COUNT(*) THEN SUM(x.value) END
         FROM series s JOIN samples x ON x.series_id = s.id
         WHERE s.kind IN ('host.net.rx_bps', 'host.net.tx_bps') AND s.subject LIKE '%|physical' AND x.ts_ms >= ?1
         GROUP BY x.ts_ms, s.kind",
    )?;
    let rows = st.query_map([from], |r| {
        Ok((r.get::<_, i64>(0)?, r.get::<_, bool>(1)?, r.get(2)?))
    })?;
    for row in rows {
        let (t, tx, v) = row?;
        by.entry(t).or_default()[usize::from(tx)] = v;
    }
    Ok(by.into_iter().collect())
}

/// The busier direction in Mbit/s.
fn busier(v: [Option<f64>; 2]) -> Option<f64> {
    v.into_iter().flatten().reduce(f64::max).map(|b| b * MBPS)
}

/// Readings of the busier direction since `from`, in Mbit/s.
pub fn window(c: &Connection, agent: Option<i64>, from: i64) -> rusqlite::Result<Vec<Option<f64>>> {
    Ok(rates(c, agent, from)?
        .into_iter()
        .map(|r| busier(r.1))
        .collect())
}

const DAY: i64 = 86_400_000;
const FIVE: i64 = 300_000;

/// Five-minute averages needed before traffic is called usual: a whole day.
const MIN_BUCKETS: usize = 280;

type Usual = HashMap<Option<i64>, (i64, Option<f64>)>;
static USUAL: LazyLock<Mutex<Usual>> = LazyLock::new(Mutex::default);

/// What the busy times of the last week look like, in Mbit/s: 95% of all
/// five-minute averages are below it. The newest two hours do not count, so
/// a flood does not become usual while it lasts. Kept for half an hour.
pub fn usual(c: &Connection, agent: Option<i64>, now: i64) -> rusqlite::Result<Option<f64>> {
    let lock = || {
        USUAL
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    };
    if let Some((at, v)) = lock().get(&agent)
        && (0..DAY / 48).contains(&(now - at))
    {
        return Ok(*v);
    }
    let v = measure_usual(c, agent, now)?;
    let mut m = lock();
    m.retain(|_, x| now - x.0 < DAY);
    m.insert(agent, (now, v));
    Ok(v)
}

fn measure_usual(c: &Connection, agent: Option<i64>, now: i64) -> rusqlite::Result<Option<f64>> {
    let (from, to) = (now - 7 * DAY, now - DAY / 12);
    let sql = match agent {
        Some(_) => {
            "SELECT MAX(AVG(rx_bps), AVG(tx_bps)) FROM agent_samples
             WHERE ts_ms >= ?1 AND ts_ms < ?2 AND agent_id = ?4 AND rx_bps IS NOT NULL AND tx_bps IS NOT NULL
             GROUP BY ts_ms / ?3"
        }
        None => {
            "SELECT MAX(b) FROM (
               SELECT r.bucket_start_ms t, s.kind k, SUM(r.sum / r.n) b FROM series s JOIN rollups r ON r.series_id = s.id
               WHERE s.kind IN ('host.net.rx_bps', 'host.net.tx_bps') AND s.subject LIKE '%|physical'
                 AND r.bucket_s = ?3 / 1000 AND r.bucket_start_ms >= ?1 AND r.bucket_start_ms < ?2 AND r.n > 0 AND ?4 IS NULL
               GROUP BY t, k) GROUP BY t"
        }
    };
    let v: Vec<f64> = c
        .prepare_cached(sql)?
        .query_map(params![from, to, FIVE, agent], |r| r.get(0))?
        .collect::<Result<_, _>>()?;
    Ok((v.len() >= MIN_BUCKETS)
        .then(|| crate::probes::percentile(&v, 95.0))
        .flatten()
        .map(|b| b * MBPS))
}

/// Above this, traffic is unusual: three times the busy level, and at least
/// 20 Mbit/s more than it, so that a quiet server's first download is none.
pub fn unusual_above(usual: f64) -> f64 {
    (3.0 * usual).max(usual + 20.0)
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Capacity {
    pub rx_mbps: Option<f64>,
    pub tx_mbps: Option<f64>,
    /// `None`: not known; then nothing is said about its use.
    pub limit_mbps: Option<f64>,
    /// "interface" or "operator".
    pub limit_from: Option<&'static str>,
    pub used_pct: Option<f64>,
    pub free_mbps: Option<f64>,
    /// Busy level of the last week.
    pub usual_mbps: Option<f64>,
}

/// Use and speed of the busiest physical interface that reports a speed.
fn interface(c: &Connection, agent: Option<i64>, now: i64) -> rusqlite::Result<Option<(f64, f64)>> {
    let pair =
        |r: &rusqlite::Row<'_>| Ok((r.get::<_, Option<f64>>(0)?, r.get::<_, Option<f64>>(1)?));
    let v = match agent {
        Some(a) => c
            .query_row(
                "SELECT CAST(extra ->> 'net_util_pct' AS REAL), CAST(extra ->> 'net_speed_mbps' AS REAL) FROM agent_samples
                 WHERE agent_id = ?1 AND ts_ms >= ?2 ORDER BY ts_ms DESC LIMIT 1",
                params![a, now - 150_000],
                pair,
            )
            .optional()?,
        None => c
            .query_row(
                "SELECT u.value, v.value FROM series s JOIN samples u ON u.series_id = s.id
                   JOIN series z ON z.kind = 'host.net.speed_mbps' AND z.subject = s.subject
                   JOIN samples v ON v.series_id = z.id AND v.ts_ms >= ?1
                 WHERE s.kind = 'host.net.util_pct' AND u.ts_ms >= ?1 AND u.value IS NOT NULL
                 ORDER BY u.ts_ms DESC, u.value DESC LIMIT 1",
                [now - 150_000],
                pair,
            )
            .optional()?,
    };
    Ok(v.and_then(|(u, s)| Some((u?, s?))))
}

pub fn current(c: &Connection, agent: Option<i64>, now: i64) -> rusqlite::Result<Capacity> {
    let last = rates(c, agent, now - 150_000)?.pop().map(|r| r.1);
    let round = |v: f64| (v * 100.0).round() / 100.0;
    let [rx, tx] = last.unwrap_or_default().map(|v| v.map(|b| round(b * MBPS)));
    let mut out = Capacity {
        rx_mbps: rx,
        tx_mbps: tx,
        usual_mbps: usual(c, agent, now)?.map(round),
        ..Capacity::default()
    };
    if let Some(limit) = entered(c, agent)? {
        out.limit_mbps = Some(limit);
        out.limit_from = Some("operator");
        if let Some(b) = last.and_then(busier) {
            out.used_pct = Some((1000.0 * b / limit).round() / 10.0);
            out.free_mbps = Some(round((limit - b).max(0.0)));
        }
    } else if let Some((used, speed)) = interface(c, agent, now)? {
        out.limit_mbps = Some(speed);
        out.limit_from = Some("interface");
        out.used_pct = Some((used * 10.0).round() / 10.0);
        out.free_mbps = Some(round(speed * (1.0 - used / 100.0).max(0.0)));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::{Db, OpenMode};

    const NOW: i64 = 1_700_000_000_000;

    fn db() -> (tempfile::TempDir, Db) {
        let d = tempfile::tempdir().unwrap();
        let db = Db::open(&d.path().join("a.db"), OpenMode::ReadWriteMigrate).unwrap();
        db.connection()
            .execute_batch("INSERT INTO agents(id, name, token_hash, created_ms) VALUES (71, 'Edge', x'01', 1)")
            .unwrap();
        (d, db)
    }

    fn sample(c: &Connection, at: i64, mbps: f64, extra: Option<&str>) {
        c.execute(
            "INSERT INTO agent_samples(agent_id, ts_ms, rx_bps, tx_bps, extra) VALUES (71, ?1, ?2, ?3, ?4)",
            params![at, mbps / MBPS, mbps / MBPS / 2.0, extra],
        )
        .unwrap();
    }

    #[test]
    fn no_percentage_without_a_known_link() {
        let (_d, db) = db();
        let c = db.connection();
        sample(c, NOW - 1000, 40.0, None);
        let x = current(c, Some(71), NOW).unwrap();
        assert_eq!((x.rx_mbps, x.tx_mbps), (Some(40.0), Some(20.0)));
        assert_eq!((x.limit_mbps, x.used_pct, x.free_mbps), (None, None, None));
        // Entered by the operator: the busier direction counts.
        enter(c, Some(71), Some(100.0)).unwrap();
        let x = current(c, Some(71), NOW).unwrap();
        assert_eq!((x.used_pct, x.free_mbps), (Some(40.0), Some(60.0)));
        assert_eq!(x.limit_from, Some("operator"));
        enter(c, Some(71), None).unwrap();
        // Reported by the network card.
        sample(
            c,
            NOW,
            40.0,
            Some(r#"{"net_util_pct":4.0,"net_speed_mbps":1000.0}"#),
        );
        let x = current(c, Some(71), NOW).unwrap();
        assert_eq!((x.used_pct, x.free_mbps), (Some(4.0), Some(960.0)));
        // One decimal, like the entered speed: the page shows it as it is.
        let raw = r#"{"net_util_pct":0.0032176531849,"net_speed_mbps":50000.0}"#;
        sample(c, NOW + 1, 1.6, Some(raw));
        let x = current(c, Some(71), NOW + 1).unwrap();
        assert_eq!((x.used_pct, x.free_mbps), (Some(0.0), Some(49_998.39)));
        // Old readings say nothing about now.
        assert_eq!(
            current(c, Some(71), NOW + 600_000).unwrap(),
            Capacity::default()
        );
    }

    #[test]
    fn usual_traffic_needs_a_day_of_history() {
        let (_d, db) = db();
        let c = db.connection();
        c.execute_batch("BEGIN").unwrap();
        for i in 0..270 {
            sample(c, NOW - DAY / 12 - i * FIVE - 1, 10.0, None);
        }
        assert_eq!(measure_usual(c, Some(71), NOW).unwrap(), None);
        for i in 270..300 {
            sample(c, NOW - DAY / 12 - i * FIVE - 1, 10.0, None);
        }
        // The flood of the last hour is not usual.
        for i in 0..10 {
            sample(c, NOW - i * FIVE - 1, 900.0, None);
        }
        let u = measure_usual(c, Some(71), NOW).unwrap().unwrap();
        assert!((u - 10.0).abs() < 0.01, "{u}");
        assert_eq!((unusual_above(1.0), unusual_above(100.0)), (21.0, 300.0));
    }
}
