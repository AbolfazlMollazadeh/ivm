//! The dashboard served from the Rust app, and the snapshot behind its
//! Overview page and status header.
//!
//! Every field comes from stored observations. What was not observed is sent
//! as null or counted as "not confirmed", never as zero or "ok".

use super::api::{AppState, err};
use crate::domain::UnixMillis;
use axum::Json;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Redirect, Response};
use rusqlite::{Connection, OptionalExtension, params};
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
asset!(ui_js, "ui.js", "text/javascript; charset=utf-8");
asset!(app, "app.js", "text/javascript; charset=utf-8");
asset!(session_js, "session.js", "text/javascript; charset=utf-8");
asset!(panels_js, "panels.js", "text/javascript; charset=utf-8");
asset!(subs_js, "subs.js", "text/javascript; charset=utf-8");
asset!(network_js, "network.js", "text/javascript; charset=utf-8");
asset!(pop_js, "pop.js", "text/javascript; charset=utf-8");
asset!(nodes_js, "nodes.js", "text/javascript; charset=utf-8");
asset!(diagnose_js, "diagnose.js", "text/javascript; charset=utf-8");
asset!(telegram_js, "telegram.js", "text/javascript; charset=utf-8");
asset!(settings_js, "settings.js", "text/javascript; charset=utf-8");
asset!(alerts_js, "alerts.js", "text/javascript; charset=utf-8");
asset!(overview_js, "overview.js", "text/javascript; charset=utf-8");
asset!(fx_js, "fx.js", "text/javascript; charset=utf-8");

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

/// Newest value of a series, unless it is older than `since`.
fn latest(c: &Connection, kind: &str, subject: &str, since: i64) -> rusqlite::Result<Option<f64>> {
    c.query_row(
        "SELECT x.value FROM samples x JOIN series s ON s.id = x.series_id
         WHERE s.kind = ?1 AND s.subject = ?2 AND x.value IS NOT NULL AND x.ts_ms >= ?3 ORDER BY x.ts_ms DESC LIMIT 1",
        params![kind, subject, since],
        |r| r.get(0),
    )
    .optional()
}

/// Newest receive or transmit rate in Mbps, summed over the physical
/// interfaces. A partial sum (one interface missing) is not a total: null.
fn rate(c: &Connection, kind: &str, since: i64) -> rusqlite::Result<Option<f64>> {
    let r: Option<(Option<f64>, i64, i64)> = c
        .query_row(
            "SELECT SUM(x.value), COUNT(x.value), COUNT(*) FROM samples x JOIN series s ON s.id = x.series_id
             WHERE s.kind = ?1 AND s.subject LIKE '%|physical' AND x.ts_ms >= ?2
             GROUP BY x.ts_ms ORDER BY x.ts_ms DESC LIMIT 1",
            params![kind, since],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?;
    Ok(
        r.and_then(|(sum, valid, all)| (valid == all).then_some(sum).flatten())
            .map(|b| b * 8.0 / 1_000_000.0),
    )
}

/// Everything with a state is counted as working only with a fresh good
/// result, as failing only with a fresh bad one, and otherwise as not
/// confirmed. A paused item is not counted at all.
#[derive(Default, Debug, PartialEq, serde::Serialize)]
struct Count {
    total: u32,
    ok: u32,
    bad: u32,
}

impl Count {
    fn add(&mut self, state: Option<bool>) {
        self.total += 1;
        match state {
            Some(true) => self.ok += 1,
            Some(false) => self.bad += 1,
            None => {}
        }
    }
}

fn monitors(c: &Connection, now: i64) -> Result<Count, crate::targets::TargetError> {
    let mut n = Count::default();
    for t in crate::targets::list(c)?.iter().filter(|t| t.enabled) {
        let last = crate::targets::latest_results(c, t.id)?;
        let fresh = |o: &str| {
            last.iter()
                .any(|r| r.outcome == o && now - r.ts_ms <= t.fresh_ms())
        };
        n.add(if fresh("failed") {
            Some(false)
        } else {
            fresh("ok").then_some(true)
        });
    }
    Ok(n)
}

/// Every configuration in exactly one category. Untested and unclear ones
/// are neither working nor failed.
#[derive(Default, Debug, PartialEq, serde::Serialize)]
struct Configs {
    /// All that are tested; paused ones are not in it.
    total: u32,
    ok: u32,
    bad: u32,
    /// Waiting for the first test.
    pending: u32,
    /// Tested without a clear result, or too long ago.
    unknown: u32,
    /// Of a type the test engine cannot run.
    unsupported: u32,
    paused: u32,
}

fn configs(c: &Connection, now: i64) -> rusqlite::Result<Configs> {
    let mut st = c.prepare(
        "SELECT s.test_interval_s, t.outcome, t.ts_ms, s.enabled FROM sub_configs f
         JOIN subscriptions s ON s.id = f.sub_id
         LEFT JOIN config_tests t ON t.config_id = f.id
              AND t.ts_ms = (SELECT MAX(ts_ms) FROM config_tests WHERE config_id = f.id)
         WHERE f.removed_ms IS NULL",
    )?;
    let mut n = Configs::default();
    let mut rows = st.query([])?;
    while let Some(r) = rows.next()? {
        if r.get::<_, i64>(3)? == 0 {
            n.paused += 1;
            continue;
        }
        n.total += 1;
        let outcome: Option<String> = r.get(1)?;
        *match (
            crate::subs::config_state(outcome.as_deref(), r.get(2)?, r.get(0)?, now),
            outcome.as_deref(),
        ) {
            ("working", _) => &mut n.ok,
            ("failed", _) => &mut n.bad,
            (_, None | Some("waiting")) => &mut n.pending,
            (_, Some("unsupported")) => &mut n.unsupported,
            _ => &mut n.unknown,
        } += 1;
    }
    Ok(n)
}

/// Subscription links: the last refresh worked, failed, or never happened.
fn feeds(c: &Connection) -> rusqlite::Result<Count> {
    let mut n = Count::default();
    let mut st = c.prepare("SELECT last_ok_ms, last_error FROM subscriptions WHERE enabled = 1")?;
    let mut rows = st.query([])?;
    while let Some(r) = rows.next()? {
        n.add(
            match (r.get::<_, Option<i64>>(0)?, r.get::<_, Option<String>>(1)?) {
                (_, Some(_)) => Some(false),
                (Some(_), None) => Some(true),
                _ => None,
            },
        );
    }
    Ok(n)
}

/// The VPN panels and the nodes they report. Nodes of a panel that does not
/// answer have no known state.
fn panels(c: &Connection, now: i64) -> rusqlite::Result<Value> {
    let (mut own, mut nodes, mut online) = (Count::default(), Count::default(), Some(0u64));
    for s in super::panels_api::summaries(c, now)? {
        let state = s["state"].as_str().unwrap_or("unknown");
        if state == "disabled" {
            continue;
        }
        let ok = state == "ok";
        own.add(match state {
            "ok" => Some(true),
            "stale" | "failed" => Some(false),
            _ => None,
        });
        // A sum with one panel missing would understate the total.
        online = online
            .zip(s["snapshot"]["users"]["online"].as_u64().filter(|_| ok))
            .map(|(a, b)| a + b);
        let n = &s["snapshot"]["nodes"];
        let count = |k: &str| n[k].as_u64().and_then(|x| u32::try_from(x).ok());
        if let Some(all) = count("total") {
            nodes.total += all;
            if let Some(up) = count("connected").filter(|_| ok) {
                nodes.ok += up;
                nodes.bad += all.saturating_sub(up);
            }
        }
    }
    let online = online.filter(|_| own.total > 0);
    Ok(json!({ "panels": own, "vpn_nodes": nodes, "online_users": online }))
}

/// What happened lately, from the stored incidents: opened and recovered.
fn events(c: &Connection, now: i64) -> rusqlite::Result<Vec<Value>> {
    let mut st = c.prepare(
        "SELECT id, rule, resource, source, opened_ms, resolved_ms FROM incidents
         WHERE parent_id IS NULL AND MAX(opened_ms, IFNULL(resolved_ms, 0)) >= ?1
         ORDER BY MAX(opened_ms, IFNULL(resolved_ms, 0)) DESC LIMIT 6",
    )?;
    let rows = st.query_map([now - 3 * 86_400_000], |r| {
        let (opened, resolved): (i64, Option<i64>) = (r.get(4)?, r.get(5)?);
        Ok(json!({
            "id": r.get::<_, i64>(0)?,
            "rule": r.get::<_, String>(1)?,
            "title": crate::incidents::title(&r.get::<_, String>(1)?),
            "resource": r.get::<_, String>(2)?,
            "source": r.get::<_, Option<String>>(3)?,
            "kind": if resolved.is_some() { "recovered" } else { "opened" },
            "at": resolved.unwrap_or(opened),
            "lasted_ms": resolved.map(|t| t - opened),
        }))
    })?;
    rows.collect()
}

/// The one request behind the Overview page and the status in the header.
pub async fn overview(State(st): State<AppState>, headers: HeaderMap) -> Response {
    if let Err(r) = st.require(&headers, false).await {
        return r;
    }
    let interval = i64::try_from(st.cfg().collection.host_interval_secs).unwrap_or(10);
    let host = st.cfg().observer.label.clone();
    let r = st
        .with_db(move |db| snapshot(db.connection(), interval, &host, UnixMillis::now().0))
        .await;
    match r {
        Some(Ok(Some(v))) => Json(v).into_response(),
        Some(Ok(None)) => err(StatusCode::SERVICE_UNAVAILABLE, "no_samples_yet"),
        Some(Err(e)) => {
            tracing::warn!(error = %e, "the overview could not be read");
            err(StatusCode::SERVICE_UNAVAILABLE, "unavailable")
        }
        None => err(StatusCode::SERVICE_UNAVAILABLE, "unavailable"),
    }
}

fn snapshot(
    c: &Connection,
    interval: i64,
    host: &str,
    now: i64,
) -> Result<Option<Value>, crate::targets::TargetError> {
    let at: Option<i64> = c.query_row(
        "SELECT MAX(x.ts_ms) FROM samples x JOIN series s ON s.id = x.series_id WHERE s.kind = 'host.cpu.count'",
        [],
        |r| r.get(0),
    )?;
    let Some(at) = at else {
        return Ok(None); // no observation yet: nothing to show as "live"
    };
    // Older values are not the current state and are left out.
    let since = now - (interval * 6000).max(120_000);
    let mut open = crate::incidents::list(c, true, 200)?;
    open.retain(|i| i.parent_id.is_none());
    let here = open.iter().any(|i| {
        i.source.is_none()
            && (i.rule.starts_with("host_")
                || matches!(i.rule.as_str(), "source_network" | "certificate"))
    });
    let mut nodes = Count::default();
    for a in crate::agents::list(c, UnixMillis(now)).unwrap_or_default() {
        nodes.add(match a.state {
            "online" => Some(true),
            "offline" => Some(false),
            _ => None,
        });
    }
    let p = panels(c, now)?;
    let uptime = latest(c, "host.uptime", "host", since)?.or(c
        .query_row(
            "SELECT value FROM observations WHERE kind = 'host.uptime' AND value IS NOT NULL ORDER BY observed_at_ms DESC LIMIT 1",
            [],
            |r| r.get(0),
        )
        .optional()?);
    Ok(Some(json!({
        "at": at,
        "interval": interval,
        "host": host,
        "server_status": if here { "warning" } else { "ok" },
        "uptime": uptime,
        "cpu": latest(c, "host.cpu.util", "cpu", since)?,
        "ram": latest(c, "host.mem.available_pct", "memory", since)?.map(|v| 100.0 - v),
        "disk": latest(c, "host.fs.used_pct", "/", since)?,
        "rx": rate(c, "host.net.rx_bps", since)?,
        "tx": rate(c, "host.net.tx_bps", since)?,
        "nodes": nodes,
        "panels": p["panels"],
        "vpn_nodes": p["vpn_nodes"],
        "online_users": p["online_users"],
        "configs": configs(c, now)?,
        "feeds": feeds(c)?,
        "monitors": monitors(c, now)?,
        "alerts": open.len(),
        "incidents": open.iter().take(5).map(crate::incidents::view).collect::<Vec<_>>(),
        "events": events(c, now)?,
    })))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::{Db, OpenMode};

    fn db() -> (tempfile::TempDir, Db) {
        let d = tempfile::tempdir().unwrap();
        let db = Db::open(&d.path().join("d.db"), OpenMode::ReadWriteMigrate).unwrap();
        (d, db)
    }

    const NOW: i64 = 1_700_000_000_000;

    #[test]
    fn nothing_is_shown_before_the_first_sample() {
        let (_d, db) = db();
        assert!(snapshot(db.connection(), 10, "h", NOW).unwrap().is_none());
    }

    #[test]
    fn only_fresh_results_count_as_working_or_failing() {
        let (_d, db) = db();
        let c = db.connection();
        c.execute_batch(&format!(
            "INSERT INTO targets(id, name, grp, protocol, host, port, families, interval_s, timeout_ms, enabled, approved_at_ms, created_ms) VALUES
               (1, 'a', 'custom', 'tcp', 'a.example', 1, 'v4', 60, 5000, 1, 1, 1), (2, 'b', 'custom', 'tcp', 'b.example', 1, 'v4', 60, 5000, 1, 1, 1),
               (3, 'c', 'custom', 'tcp', 'c.example', 1, 'v4', 60, 5000, 1, 1, 1), (4, 'd', 'custom', 'tcp', 'd.example', 1, 'v4', 60, 5000, 0, 1, 1),
               (5, 'e', 'custom', 'tcp', 'e.example', 1, 'v4', 60, 5000, 1, 1, 1);
             INSERT INTO check_results(target_id, family, slot_start_ms, ts_ms, outcome, stage) VALUES
               (1, 'v4', {f}, {f}, 'ok', 'connect'), (2, 'v4', {f}, {f}, 'failed', 'connect'),
               (3, 'v4', {o}, {o}, 'ok', 'connect'), (4, 'v4', {f}, {f}, 'failed', 'connect');",
            f = NOW - 30_000,
            o = NOW - 3_600_000
        ))
        .unwrap();
        // Paused is not counted; old and never measured is not confirmed.
        assert_eq!(
            monitors(c, NOW).unwrap(),
            Count {
                total: 4,
                ok: 1,
                bad: 1
            }
        );
    }

    #[test]
    fn a_configuration_counts_with_its_newest_test() {
        let (_d, db) = db();
        let c = db.connection();
        c.execute_batch(&format!(
            "INSERT INTO subscriptions(id, name, secret_id, host_hint, interval_s, test_interval_s, enabled, created_ms) VALUES (1, 's', 'x', 'h', 3600, 900, 1, 1);
             INSERT INTO sub_configs(id, sub_id, family, transport, secret_id, first_seen_ms, last_seen_ms) VALUES
               ('a', 1, 'vless', 'tcp', 'a', 1, 1), ('b', 1, 'vless', 'tcp', 'b', 1, 1), ('c', 1, 'vless', 'tcp', 'c', 1, 1);
             INSERT INTO config_tests(config_id, ts_ms, outcome, stage, reason, engine) VALUES
               ('a', {o}, 'transport_failed', 2, '', 'e'), ('a', {f}, 'verified', 5, '', 'e'),
               ('b', {o}, 'verified', 5, '', 'e'), ('b', {f}, 'transport_failed', 2, '', 'e');",
            f = NOW - 30_000,
            o = NOW - 90_000
        ))
        .unwrap();
        let want = Configs {
            total: 3,
            ok: 1,
            bad: 1,
            pending: 1,
            ..Configs::default()
        };
        assert_eq!(configs(c, NOW).unwrap(), want);
    }

    #[test]
    fn incidents_of_others_do_not_degrade_this_server() {
        let (_d, db) = db();
        let c = db.connection();
        c.execute_batch(&format!(
            "INSERT INTO series(id, kind, subject, unit, source) VALUES (1, 'host.cpu.count', 'cpu', '', 't');
             INSERT INTO samples(series_id, ts_ms, value) VALUES (1, {NOW}, 2);"
        ))
        .unwrap();
        let open = |key: &str, rule: &str, source: Option<&str>, parent: Option<i64>| {
            c.execute(
                "INSERT INTO incidents(key, rule, resource, severity, state, opened_ms, open_evidence, last_evidence, policy_version, source, parent_id)
                 VALUES (?1, ?2, 'x', 'warning', 'open', ?4, '{}', '{}', 1, ?3, ?5)",
                params![key, rule, source, NOW, parent],
            )
            .unwrap();
            let v = snapshot(c, 10, "h", NOW).unwrap().unwrap();
            (
                v["server_status"].as_str().unwrap().to_string(),
                v["alerts"].as_i64().unwrap(),
            )
        };
        assert_eq!(
            open("a", "check_failure", Some("edge"), None),
            ("ok".into(), 1)
        );
        assert_eq!(open("b", "host_cpu", Some("edge"), None), ("ok".into(), 2));
        assert_eq!(open("c", "panel_read", None, None), ("ok".into(), 3));
        // One that another incident explains is not a problem of its own.
        assert_eq!(open("d", "check_failure", None, Some(1)), ("ok".into(), 3));
        assert_eq!(open("e", "host_cpu", None, None), ("warning".into(), 4));
    }
}
