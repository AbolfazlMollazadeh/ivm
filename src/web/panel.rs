//! The black-and-gold dashboard (design/web-panel) served from the Rust app,
//! and the snapshot contract its live.js adapter reads.
//!
//! Every field comes from stored observations. Fields IVM cannot observe yet
//! (online users, panels, feeds, Telegram delivery, open incidents) are sent
//! as null / [] / "unknown", never as zero or "ok".

use super::api::{AppState, err};
use crate::analysis::{self, Sustain};
use crate::domain::UnixMillis;
use axum::Json;
use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Redirect, Response};
use rusqlite::{Connection, params};
use serde::Deserialize;
use serde_json::{Value, json};

macro_rules! asset {
    ($name:ident, $file:literal, $mime:literal) => {
        pub async fn $name() -> impl IntoResponse {
            (
                [(header::CONTENT_TYPE, $mime)],
                include_bytes!(concat!("panel/", $file)).as_slice(),
            )
        }
    };
}

asset!(style, "style.css", "text/css; charset=utf-8");
asset!(ui_css, "ui.css", "text/css; charset=utf-8");
asset!(ui_js, "ui.js", "text/javascript; charset=utf-8");
asset!(live, "live.js", "text/javascript; charset=utf-8");
asset!(app, "app.js", "text/javascript; charset=utf-8");
asset!(session_js, "session.js", "text/javascript; charset=utf-8");
asset!(panels_js, "panels.js", "text/javascript; charset=utf-8");
asset!(subs_js, "subs.js", "text/javascript; charset=utf-8");
asset!(network_js, "network.js", "text/javascript; charset=utf-8");
asset!(tools_js, "tools.js", "text/javascript; charset=utf-8");
asset!(monitors_js, "monitors.js", "text/javascript; charset=utf-8");
asset!(pop_js, "pop.js", "text/javascript; charset=utf-8");
asset!(nodes_js, "nodes.js", "text/javascript; charset=utf-8");
asset!(tgproxy_js, "tgproxy.js", "text/javascript; charset=utf-8");
asset!(alerts_js, "alerts.js", "text/javascript; charset=utf-8");
asset!(timeline_js, "timeline.js", "text/javascript; charset=utf-8");
asset!(overview_js, "overview.js", "text/javascript; charset=utf-8");
asset!(motion_js, "motion.js", "text/javascript; charset=utf-8");
asset!(fx_js, "fx.js", "text/javascript; charset=utf-8");
asset!(sponsor_js, "sponsor.js", "text/javascript; charset=utf-8");
asset!(inmapp_logo, "inmapp.jpg", "image/jpeg");
asset!(font, "en.woff", "font/woff");
asset!(font_bold, "en-bold.woff", "font/woff");
asset!(probe, "probe.txt", "text/plain; charset=utf-8");
asset!(license, "Manrope-OFL.txt", "text/plain; charset=utf-8");

/// `/`: the dashboard for a signed-in operator, otherwise the sign-in page.
pub async fn dashboard(State(st): State<AppState>, headers: HeaderMap) -> Response {
    if st.require(&headers, false).await.is_err() {
        return Redirect::to("login").into_response();
    }
    (
        [(header::CONTENT_TYPE, "text/html; charset=utf-8")],
        include_str!("panel/index.html"),
    )
        .into_response()
}

#[derive(Deserialize)]
pub struct OverviewQuery {
    range: Option<u32>,
}

/// Points per resource array (the adapter keeps the last 30).
const POINTS: i64 = 30;

fn bucketed(
    conn: &Connection,
    kind: &str,
    subject: &str,
    from: i64,
    to: i64,
) -> rusqlite::Result<Vec<Option<f64>>> {
    let step = ((to - from) / POINTS).max(1);
    let mut out = vec![(0.0, 0u32); POINTS as usize];
    let mut st = conn.prepare(
        "SELECT x.ts_ms, x.value FROM samples x JOIN series s ON s.id = x.series_id
         WHERE s.kind = ?1 AND s.subject = ?2 AND x.ts_ms >= ?3 AND x.ts_ms <= ?4 AND x.value IS NOT NULL",
    )?;
    let rows = st.query_map(params![kind, subject, from, to], |r| {
        Ok((r.get::<_, i64>(0)?, r.get::<_, f64>(1)?))
    })?;
    for r in rows {
        let (t, v) = r?;
        let i = (((t - from) / step) as usize).min(POINTS as usize - 1);
        out[i].0 += v;
        out[i].1 += 1;
    }
    // Missing buckets stay null; they are never filled or counted as zero.
    Ok(out
        .into_iter()
        .map(|(s, n)| (n > 0).then(|| s / f64::from(n)))
        .collect())
}

fn latest_value(
    conn: &Connection,
    kind: &str,
    subject: &str,
) -> rusqlite::Result<Option<(i64, f64)>> {
    use rusqlite::OptionalExtension;
    conn.query_row(
        "SELECT x.ts_ms, x.value FROM samples x JOIN series s ON s.id = x.series_id
         WHERE s.kind = ?1 AND s.subject = ?2 AND x.value IS NOT NULL ORDER BY x.ts_ms DESC LIMIT 1",
        params![kind, subject],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )
    .optional()
}

/// When this server was last read. Values that never change, such as the
/// number of processors, are stored only once a minute and do not tell.
fn sampled_at(c: &Connection) -> rusqlite::Result<Option<i64>> {
    let memory = latest_value(c, "host.mem.available_pct", "memory")?;
    let cpu = latest_value(c, "host.cpu.count", "cpu")?;
    Ok(memory.map(|v| v.0).max(cpu.map(|v| v.0)))
}

/// Receive/transmit in Mbps, summed over physical interfaces only (virtual
/// interfaces, bridges' members and loopback would double count).
fn traffic(conn: &Connection, from: i64) -> rusqlite::Result<Vec<Value>> {
    let mut st = conn.prepare(
        "SELECT x.ts_ms, s.kind, SUM(x.value), COUNT(x.value), COUNT(*) FROM samples x JOIN series s ON s.id = x.series_id
         WHERE s.kind IN ('host.net.rx_bps', 'host.net.tx_bps') AND s.subject LIKE '%|physical' AND x.ts_ms >= ?1
         GROUP BY x.ts_ms, s.kind ORDER BY x.ts_ms",
    )?;
    let mut by_ts: std::collections::BTreeMap<i64, (Option<f64>, Option<f64>)> = Default::default();
    let rows = st.query_map([from], |r| {
        Ok((
            r.get::<_, i64>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, Option<f64>>(2)?,
            r.get::<_, i64>(3)?,
            r.get::<_, i64>(4)?,
        ))
    })?;
    for r in rows {
        let (t, k, sum, valid, all) = r?;
        // A partial sum (some interfaces missing) is not a total: null.
        let v = (valid == all)
            .then_some(sum)
            .flatten()
            .map(|b| b * 8.0 / 1_000_000.0);
        let e = by_ts.entry(t).or_default();
        if k.ends_with("rx_bps") {
            e.0 = v
        } else {
            e.1 = v
        }
    }
    let all: Vec<Value> = by_ts
        .into_iter()
        .map(|(t, (rx, tx))| json!({ "at": t, "rx": rx, "tx": tx }))
        .collect();
    Ok(all[all.len().saturating_sub(400)..].to_vec())
}

/// RTT and loss from the first enabled ICMP target (host ICMP evidence).
/// Latency and loss series, oldest first; `None` marks an unknown result.
type Series = Vec<Option<f64>>;

/// The first ping monitor of this server; nodes have their own pages.
fn icmp(conn: &Connection, from: i64) -> rusqlite::Result<(Series, Series)> {
    let mut st = conn.prepare(
        "SELECT c.outcome, c.rtt_avg_ms, c.sent, c.received FROM check_results c JOIN targets t ON t.id = c.target_id
         WHERE t.protocol = 'icmp' AND t.enabled = 1 AND c.slot_start_ms >= ?1
           AND t.id = (SELECT MIN(id) FROM targets WHERE protocol = 'icmp' AND enabled = 1 AND agent_id IS NULL)
         ORDER BY c.ts_ms DESC LIMIT 30",
    )?;
    let mut ping = Vec::new();
    let mut loss = Vec::new();
    let rows = st.query_map([from], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, Option<f64>>(1)?,
            r.get::<_, Option<i64>>(2)?,
            r.get::<_, Option<i64>>(3)?,
        ))
    })?;
    for r in rows {
        let (outcome, rtt, sent, recv) = r?;
        // "unknown" (e.g. no ICMP permission) is a gap, not a measurement.
        if outcome == "unknown" {
            ping.push(None);
            loss.push(None);
            continue;
        }
        ping.push(rtt);
        loss.push(match (sent, recv) {
            (Some(s), Some(r)) if s > 0 => crate::probes::loss_pct(s as u32, r as u32),
            _ => None,
        });
    }
    ping.reverse();
    loss.reverse();
    Ok((ping, loss))
}

/// Down/recover transitions of checks over the last day, newest first.
fn events(conn: &Connection, now: i64) -> rusqlite::Result<Vec<Value>> {
    let mut st = conn.prepare(
        "SELECT t.name, c.family, c.ts_ms, c.outcome FROM check_results c JOIN targets t ON t.id = c.target_id
         WHERE c.slot_start_ms >= ?1 AND c.outcome != 'unknown' ORDER BY c.target_id, c.family, c.slot_start_ms",
    )?;
    let mut out = Vec::new();
    let mut prev: Option<(String, String, String)> = None;
    let rows = st.query_map([now - 86_400_000], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, i64>(2)?,
            r.get::<_, String>(3)?,
        ))
    })?;
    for r in rows {
        let (name, fam, at, outcome) = r?;
        if let Some((pn, pf, po)) = &prev
            && *pn == name
            && *pf == fam
            && *po != outcome
        {
            let kind = if outcome == "ok" { "recover" } else { "down" };
            out.push(json!({ "name": format!("{name} ({fam})"), "kind": kind, "at": at }));
        }
        prev = Some((name, fam, outcome));
    }
    out.sort_by_key(|e| std::cmp::Reverse(e["at"].as_i64().unwrap_or(0)));
    out.truncate(20);
    Ok(out)
}

/// An open incident measured by this server about itself or its monitors, not
/// one of a node, a panel or a subscription.
fn server_incident(c: &Connection) -> rusqlite::Result<bool> {
    c.query_row(
        "SELECT EXISTS(SELECT 1 FROM incidents WHERE state = 'open' AND source IS NULL
           AND rule NOT IN ('panel_read', 'node_down', 'node_traffic', 'nodes_multi', 'router_link',
             'subscription_refresh', 'config_failure', 'config_server', 'notification_queue'))",
        [],
        |r| r.get(0),
    )
}

pub async fn overview(
    State(st): State<AppState>,
    headers: HeaderMap,
    Query(q): Query<OverviewQuery>,
) -> Response {
    if let Err(r) = st.require(&headers, false).await {
        return r;
    }
    let range = q.range.unwrap_or(300);
    if ![60, 300, 3600].contains(&range) {
        return err(StatusCode::BAD_REQUEST, "bad_range");
    }
    let interval = i64::try_from(st.cfg().collection.host_interval_secs).unwrap_or(10);
    let host = st.cfg().observer.label.clone();
    let r = st
        .with_db(move |db| -> rusqlite::Result<Option<Value>> {
            let c = db.connection();
            let now = UnixMillis::now().0;
            let from = now - i64::from(range) * 1000;
            let Some(at) = sampled_at(c)? else {
                return Ok(None); // no observation yet: nothing to show as "live"
            };
            let cpu = bucketed(c, "host.cpu.util", "cpu", from, now)?;
            let ram: Vec<Option<f64>> = bucketed(c, "host.mem.available_pct", "memory", from, now)?.into_iter().map(|v| v.map(|a| 100.0 - a)).collect();
            let (ping, loss) = icmp(c, from)?;
            let recs = analysis::capacity(c, UnixMillis(now), interval)?;
            let sustained = recs.iter().any(|r| r.assessment.state == Sustain::Sustained);
            // The newest check of each monitor of this server; nodes have
            // their own state.
            let failing_here: i64 = c.query_row(
                "SELECT COUNT(*) FROM check_results c JOIN targets t ON t.id = c.target_id
                 WHERE t.enabled = 1 AND t.agent_id IS NULL AND c.outcome = 'failed' AND c.ts_ms >= ?1
                   AND c.slot_start_ms = (SELECT MAX(slot_start_ms) FROM check_results WHERE target_id = c.target_id AND family = c.family)",
                [now - 3 * 3_600_000],
                |r| r.get(0),
            )?;
            let troubled = server_incident(c)?;
            let uptime: Option<f64> = c
                .query_row(
                    "SELECT value FROM observations WHERE kind = 'host.uptime' AND value IS NOT NULL ORDER BY observed_at_ms DESC LIMIT 1",
                    [],
                    |r| r.get(0),
                )
                .ok();
            let (panel_items, online) = panel_cards(c, now)?;
            Ok(Some(json!({
                "at": at,
                "interval": interval,
                "range": range,
                "host": host,
                "status": if sustained || failing_here > 0 || troubled { "warning" } else { "ok" },
                "online": online,
                "uptime": uptime,
                "disk": latest_value(c, "host.fs.used_pct", "/")?.map(|v| v.1),
                "cpu": cpu,
                "ram": ram,
                "ping": ping,
                "loss": loss,
                "history": traffic(c, from)?,
                "panels": panel_items,
                "feeds": feed_cards(c, now)?,
                "events": events(c, now)?,
                "telegram": telegram_state(c),
                "capacity": if sustained { "warning" } else { "ok" },
                "alerts": c.query_row("SELECT COUNT(*) FROM incidents WHERE state = 'open'", [], |r| r.get::<_, i64>(0))?,
                "evidence": {
                    "real": ["at", "interval", "uptime", "disk", "cpu", "ram", "ping", "loss", "history", "events", "capacity", "status", "panels", "online"],
                    "online": "sum of panel-reported online users; null unless every enabled panel is fresh and reports it",
                    "feeds": "configuration health from verified end-to-end tests",
                    "alerts": "open incidents",
                    "telegram": "ok after a delivery, warning on delivery errors or polling conflicts, unknown when not set up",
                    "not_available": []
                }
            })))
        })
        .await;
    match r {
        Some(Ok(Some(v))) => Json(v).into_response(),
        Some(Ok(None)) => err(StatusCode::SERVICE_UNAVAILABLE, "no_samples_yet"),
        _ => err(StatusCode::SERVICE_UNAVAILABLE, "unavailable"),
    }
}

/// Dashboard cards for remote panels plus the summed online count. The sum
/// is only shown when every enabled panel is fresh and reports "online";
/// a partial sum would understate the total.
fn panel_cards(c: &rusqlite::Connection, now: i64) -> rusqlite::Result<(Vec<Value>, Value)> {
    let mut items = Vec::new();
    let mut sum: Option<u64> = Some(0);
    let mut any = false;
    for s in super::panels_api::summaries(c, now)? {
        let state = s["state"].as_str().unwrap_or("unknown");
        if state == "disabled" {
            continue;
        }
        any = true;
        let online = s["snapshot"]["users"]["online"].as_u64();
        sum = match (sum, online, state) {
            (Some(a), Some(b), "ok") => Some(a + b),
            _ => None,
        };
        let recent = s["recent"].as_array().cloned().unwrap_or_default();
        items.push(json!({
            "name": s["panel"]["name"],
            "ms": recent.last().and_then(|r| r["latency_ms"].as_f64()).map(f64::round),
            "online": online,
            "status": match state { "ok" => "ok", "stale" => "stale", "failed" => "down", _ => "unknown" },
            "history": recent.iter().map(|r| if r["ok"].as_bool() == Some(true) { 1 } else { 0 }).collect::<Vec<_>>(),
        }));
    }
    let online = match (any, sum) {
        (true, Some(n)) => json!(n),
        _ => Value::Null,
    };
    Ok((items, online))
}

/// One dashboard row per active configuration (anonymized label).
fn feed_cards(c: &rusqlite::Connection, now: i64) -> rusqlite::Result<Vec<Value>> {
    let mut out = Vec::new();
    for row in crate::subs::configs(c, None, false)?.into_iter().take(64) {
        let h = crate::subs::health(c, &row.id, now, 86_400_000)?;
        let recent = crate::subs::recent_tests(c, &row.id, 18)?;
        let status = match h.last_outcome.as_deref() {
            None | Some("waiting" | "unsupported" | "inconclusive") => "unknown",
            Some("verified") if h.last_attempt_ms.is_some_and(|t| now - t < 3 * 3_600_000) => "ok",
            Some("verified") => "stale",
            Some(_) => "down",
        };
        out.push(json!({
            "name": row.label,
            "ms": h.latency_ms.map(f64::round),
            "status": status,
            "history": recent.iter().map(|t| i32::from(t.outcome == "verified")).collect::<Vec<_>>(),
        }));
    }
    Ok(out)
}

fn telegram_state(c: &rusqlite::Connection) -> &'static str {
    let s: Option<crate::telegram::Settings> = crate::settings::get(c, crate::telegram::SETTING)
        .ok()
        .flatten();
    let st: Option<crate::telegram::Status> =
        crate::settings::get(c, crate::telegram::SETTING_STATUS)
            .ok()
            .flatten();
    match (s.filter(|s| s.enabled), st) {
        (None, _) => "unknown",
        (Some(_), Some(st)) if st.state == "ok" => "ok",
        (Some(_), Some(st)) if st.state == "conflict" || st.state == "error" => "warning",
        _ => "unknown",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::{Db, OpenMode};

    #[test]
    fn readings_of_a_node_are_not_shown_as_those_of_this_server() {
        let d = tempfile::tempdir().unwrap();
        let db = Db::open(&d.path().join("d.db"), OpenMode::ReadWriteMigrate).unwrap();
        let c = db.connection();
        c.execute_batch(
            "INSERT INTO agents(id, name, token_hash, created_ms) VALUES (1, 'edge', x'01', 1);
             INSERT INTO targets(id, name, grp, protocol, host, families, interval_s, timeout_ms, enabled, approved_at_ms, created_ms, agent_id)
               VALUES (1, 'node ping', 'custom', 'icmp', '192.0.2.1', 'v4', 60, 5000, 1, 1, 1, 1);
             INSERT INTO check_results(target_id, family, slot_start_ms, ts_ms, outcome, stage, reason, sent, received)
               VALUES (1, 'v4', 60000, 60000, 'failed', 'reply', 'timeout', 5, 0);",
        )
        .unwrap();
        assert_eq!(icmp(c, 0).unwrap(), (vec![], vec![]));
        c.execute_batch(
            "INSERT INTO targets(id, name, grp, protocol, host, families, interval_s, timeout_ms, enabled, approved_at_ms, created_ms)
               VALUES (2, 'own ping', 'custom', 'icmp', '192.0.2.2', 'v4', 60, 5000, 1, 1, 1);
             INSERT INTO check_results(target_id, family, slot_start_ms, ts_ms, outcome, stage, rtt_avg_ms, sent, received)
               VALUES (2, 'v4', 60000, 60000, 'ok', 'reply', 9.0, 5, 5);",
        )
        .unwrap();
        assert_eq!(icmp(c, 0).unwrap(), (vec![Some(9.0)], vec![Some(0.0)]));
        let open = |key: &str, rule: &str, source: Option<&str>| {
            c.execute(
                "INSERT INTO incidents(key, rule, resource, severity, state, opened_ms, open_evidence, last_evidence, policy_version, source)
                 VALUES (?1, ?2, 'x', 'warning', 'open', 1, '{}', '{}', 1, ?3)",
                rusqlite::params![key, rule, source],
            )
            .unwrap();
            server_incident(c).unwrap()
        };
        assert!(!open("a", "check_failure", Some("edge")));
        assert!(!open("b", "host_cpu", Some("edge")));
        assert!(!open("c", "panel_read", None));
        assert!(open("d", "host_cpu", None));
    }

    #[test]
    fn the_age_of_a_reading_ignores_values_that_are_stored_rarely() {
        let d = tempfile::tempdir().unwrap();
        let mut db = Db::open(&d.path().join("a.db"), OpenMode::ReadWriteMigrate).unwrap();
        let m = |kind, subject: &str, unit, v| crate::linux::host::Metric {
            kind,
            subject: subject.into(),
            unit,
            source: "/proc",
            value: Ok(v),
        };
        let mut cache = crate::history::SeriesCache::default();
        for i in 0..5 {
            let l = [
                m("host.cpu.count", "cpu", crate::domain::Unit::Count, 4.0),
                m(
                    "host.mem.available_pct",
                    "memory",
                    crate::domain::Unit::Percent,
                    50.0,
                ),
            ];
            crate::history::write_samples(
                db.connection_mut(),
                &mut cache,
                UnixMillis(1_000_000 + i * 10_000),
                &l,
            )
            .unwrap();
        }
        assert_eq!(sampled_at(db.connection()).unwrap(), Some(1_040_000));
    }
}
