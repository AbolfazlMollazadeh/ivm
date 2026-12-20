//! Monitoring API: server snapshot, metric history, targets, diagnosis.

use super::api::{AppState, err};
use crate::analysis::{self, Observed};
use crate::domain::UnixMillis;
use crate::history::{self, Range};
use crate::targets::{self, NewTarget};
use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use serde::Deserialize;
use serde_json::json;

const SERVER_KINDS: &[&str] = &[
    "host.cpu.util",
    "host.cpu.user",
    "host.cpu.system",
    "host.cpu.iowait",
    "host.cpu.steal",
    "host.cpu.count",
    "host.load.1m",
    "host.load.5m",
    "host.load.15m",
    "host.mem.total",
    "host.mem.available",
    "host.mem.used",
    "host.mem.available_pct",
    "host.swap.total",
    "host.swap.used",
    "host.fs.size",
    "host.fs.used",
    "host.fs.free",
    "host.fs.used_pct",
    "host.disk.read_bps",
    "host.disk.write_bps",
    "host.disk.read_iops",
    "host.disk.write_iops",
    "host.net.rx_bps",
    "host.net.tx_bps",
    "host.net.errors_ps",
    "host.net.drops_ps",
    "host.psi.cpu_some",
    "host.psi.mem_some",
    "host.psi.mem_full",
    "host.psi.io_some",
    "host.psi.io_full",
];

fn interval_s(st: &AppState) -> i64 {
    i64::try_from(st.cfg().collection.host_interval_secs).unwrap_or(10)
}

pub async fn server(State(st): State<AppState>, headers: HeaderMap) -> Response {
    if let Err(r) = st.require(&headers, false).await {
        return r;
    }
    let iv = interval_s(&st);
    let cfg = st.cfg().clone();
    let r = st
        .with_db(move |db| -> rusqlite::Result<serde_json::Value> {
            let now = UnixMillis::now();
            let latest = history::latest(db.connection(), SERVER_KINDS)?;
            let recs = analysis::capacity(db.connection(), now, iv)?;
            let newest = latest.iter().map(|l| l.ts_ms).max();
            let freshness = crate::domain::Freshness::classify(newest.map(UnixMillis), now, std::time::Duration::from_secs(iv as u64));
            Ok(json!({
                "observer": { "id": cfg.observer.id.as_str(), "label": cfg.observer.label, "scope": crate::app::detect_scope() },
                "interval_seconds": iv,
                "sampled_at_ms": newest,
                "freshness": freshness,
                "latest": latest,
                "capacity": recs,
            }))
        })
        .await;
    match r {
        Some(Ok(v)) => Json(v).into_response(),
        _ => err(StatusCode::SERVICE_UNAVAILABLE, "unavailable"),
    }
}

#[derive(Deserialize)]
pub struct MetricQuery {
    kind: String,
    subject: String,
    range: Option<String>,
}

pub async fn metrics(
    State(st): State<AppState>,
    headers: HeaderMap,
    Query(q): Query<MetricQuery>,
) -> Response {
    if let Err(r) = st.require(&headers, false).await {
        return r;
    }
    let Some(range) = Range::parse(q.range.as_deref().unwrap_or("1h")) else {
        return err(StatusCode::BAD_REQUEST, "bad_range");
    };
    if q.kind.len() > 64 || q.subject.len() > 256 {
        return err(StatusCode::BAD_REQUEST, "bad_series");
    }
    let step = interval_s(&st) * 1000;
    let r = st
        .with_db(move |db| {
            history::query(
                db.connection(),
                &q.kind,
                &q.subject,
                range,
                UnixMillis::now(),
                step,
            )
        })
        .await;
    match r {
        Some(Ok(Some(d))) => Json(d).into_response(),
        Some(Ok(None)) => err(StatusCode::NOT_FOUND, "no_such_series"),
        _ => err(StatusCode::SERVICE_UNAVAILABLE, "unavailable"),
    }
}

#[derive(Deserialize)]
pub struct RangeQuery {
    range: Option<String>,
}

pub async fn list_targets(
    State(st): State<AppState>,
    headers: HeaderMap,
    Query(q): Query<RangeQuery>,
) -> Response {
    if let Err(r) = st.require(&headers, false).await {
        return r;
    }
    let Some(range) = Range::parse(q.range.as_deref().unwrap_or("1d")) else {
        return err(StatusCode::BAD_REQUEST, "bad_range");
    };
    let r = st
        .with_db(
            move |db| -> Result<serde_json::Value, targets::TargetError> {
                let now = UnixMillis::now();
                let c = db.connection();
                let mut out = Vec::new();
                for t in targets::list(c)? {
                    let latest = targets::latest_results(c, t.id)?;
                    let mut fams = Vec::new();
                    for &f in t.families.list() {
                        let fam = f.as_str();
                        let cov = targets::target_coverage(
                            c,
                            t.id,
                            fam,
                            (now.0 - range.span_ms(), now.0),
                        )?;
                        let last = latest.iter().find(|r| r.family == fam).cloned();
                        let fresh = last
                            .as_ref()
                            .is_some_and(|r| now.0 - r.ts_ms <= i64::from(t.interval_s) * 3000);
                        fams.push(json!({
                            "family": fam,
                            "latest": last,
                            "fresh": fresh,
                            "last_success_ms": targets::last_success(c, t.id, fam)?,
                            "coverage": cov,
                        }));
                    }
                    out.push(json!({ "target": t, "families": fams }));
                }
                Ok(json!({ "range": range, "targets": out }))
            },
        )
        .await;
    match r {
        Some(Ok(v)) => Json(v).into_response(),
        _ => err(StatusCode::SERVICE_UNAVAILABLE, "unavailable"),
    }
}

pub async fn add_target(
    State(st): State<AppState>,
    headers: HeaderMap,
    body: axum::body::Bytes,
) -> Response {
    if let Err(r) = st.require(&headers, true).await {
        return r;
    }
    let t: NewTarget = match serde_json::from_slice(&body) {
        Ok(t) => t,
        Err(e) => {
            return (
                StatusCode::BAD_REQUEST,
                Json(json!({ "error": "invalid_target", "message": e.to_string() })),
            )
                .into_response();
        }
    };
    let r = st
        .with_db(move |db| targets::add(db.connection_mut(), &t, UnixMillis::now()))
        .await;
    match r {
        Some(Ok(id)) => (StatusCode::CREATED, Json(json!({ "id": id }))).into_response(),
        Some(Err(targets::TargetError::Invalid(m))) => (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "invalid_target", "message": m })),
        )
            .into_response(),
        _ => err(StatusCode::SERVICE_UNAVAILABLE, "unavailable"),
    }
}

async fn toggle(st: AppState, headers: HeaderMap, id: i64, on: bool) -> Response {
    if let Err(r) = st.require(&headers, true).await {
        return r;
    }
    match st
        .with_db(move |db| targets::set_enabled(db.connection_mut(), id, on, UnixMillis::now()))
        .await
    {
        Some(Ok(true)) => Json(json!({ "ok": true })).into_response(),
        Some(Ok(false)) => err(StatusCode::NOT_FOUND, "not_found"),
        _ => err(StatusCode::SERVICE_UNAVAILABLE, "unavailable"),
    }
}

pub async fn enable_target(
    State(st): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> Response {
    toggle(st, headers, id, true).await
}

pub async fn disable_target(
    State(st): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> Response {
    toggle(st, headers, id, false).await
}

/// Runs an operator-added target once, now, for each of its address
/// families, and stores the result in the current slot. Only targets that
/// already exist can be run (never an address from the request), at most
/// once per target every 10 seconds.
pub async fn run_target(
    State(st): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> Response {
    use std::sync::{Mutex, OnceLock};
    static LAST: OnceLock<Mutex<std::collections::HashMap<i64, std::time::Instant>>> =
        OnceLock::new();
    if let Err(r) = st.require(&headers, true).await {
        return r;
    }
    {
        let mut m = LAST
            .get_or_init(Default::default)
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let now = std::time::Instant::now();
        if m.get(&id)
            .is_some_and(|t| now.duration_since(*t) < std::time::Duration::from_secs(10))
        {
            return err(StatusCode::TOO_MANY_REQUESTS, "rate_limited");
        }
        m.retain(|_, t| now.duration_since(*t) < std::time::Duration::from_secs(60));
        m.insert(id, now);
    }
    run_checks(&st, id).await
}

/// First check of a monitor that has never been checked (the "Monitor
/// added · First response" confirmation). Not rate-limited like Run now,
/// but refused once any result exists, so it cannot be used to generate
/// traffic on demand.
pub async fn first_check(
    State(st): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> Response {
    if let Err(r) = st.require(&headers, true).await {
        return r;
    }
    let checked = st
        .with_db(move |db| {
            db.connection().query_row(
                "SELECT EXISTS(SELECT 1 FROM check_results WHERE target_id = ?1)",
                [id],
                |r| r.get::<_, bool>(0),
            )
        })
        .await;
    match checked {
        Some(Ok(false)) => run_checks(&st, id).await,
        Some(Ok(true)) => err(StatusCode::CONFLICT, "already_checked"),
        _ => err(StatusCode::SERVICE_UNAVAILABLE, "unavailable"),
    }
}

async fn run_checks(st: &AppState, id: i64) -> Response {
    let Some(Ok(list)) = st.with_db(|db| targets::list(db.connection())).await else {
        return err(StatusCode::SERVICE_UNAVAILABLE, "unavailable");
    };
    let Some(t) = list.into_iter().find(|t| t.id == id) else {
        return err(StatusCode::NOT_FOUND, "not_found");
    };
    let spec = t.spec();
    let slot = targets::slot_start(UnixMillis::now(), t.interval_s);
    let mut out = Vec::new();
    for &fam in t.families.list() {
        let hard = spec.timeout + std::time::Duration::from_secs(2);
        let r = tokio::time::timeout(hard, crate::probes::check(&spec, fam))
            .await
            .unwrap_or_else(|_| crate::probes::CheckResult::fail(fam, "check", "timeout"));
        let stored = r.clone();
        let _ = st
            .with_db(move |db| {
                targets::record(db.connection(), id, slot, &stored, UnixMillis::now())
            })
            .await;
        out.push(r);
    }
    Json(json!({ "results": out })).into_response()
}

/// Removes the local target and its history only.
pub async fn delete_target(
    State(st): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> Response {
    if let Err(r) = st.require(&headers, true).await {
        return r;
    }
    match st
        .with_db(move |db| targets::remove(db.connection(), id))
        .await
    {
        Some(Ok(true)) => Json(json!({ "ok": true })).into_response(),
        Some(Ok(false)) => err(StatusCode::NOT_FOUND, "not_found"),
        _ => err(StatusCode::SERVICE_UNAVAILABLE, "unavailable"),
    }
}

pub async fn diagnosis(State(st): State<AppState>, headers: HeaderMap) -> Response {
    if let Err(r) = st.require(&headers, false).await {
        return r;
    }
    let iv = interval_s(&st);
    let r = st
        .with_db(move |db| -> Result<serde_json::Value, targets::TargetError> {
            let now = UnixMillis::now();
            let c = db.connection();
            let list = targets::list(c)?;
            let results: Vec<(usize, targets::StoredResult)> = list
                .iter()
                .enumerate()
                .filter(|(_, t)| t.enabled)
                .flat_map(|(i, t)| targets::latest_results(c, t.id).unwrap_or_default().into_iter().map(move |r| (i, r)))
                .collect();
            let observed: Vec<Observed<'_>> = results
                .iter()
                .map(|(i, r)| Observed { target: &list[*i], result: r, fresh: now.0 - r.ts_ms <= i64::from(list[*i].interval_s) * 3000 })
                .collect();
            let pressure = analysis::capacity(c, now, iv)
                .map(|v| v.iter().any(|r| r.assessment.state == analysis::Sustain::Sustained))
                .unwrap_or(false);
            let findings = analysis::diagnose(&observed, pressure, "latest fresh result per target (3 intervals)");
            Ok(json!({ "findings": findings, "inbound": analysis::INBOUND_NOTE, "targets_considered": observed.iter().filter(|o| o.fresh).count() }))
        })
        .await;
    match r {
        Some(Ok(v)) => Json(v).into_response(),
        _ => err(StatusCode::SERVICE_UNAVAILABLE, "unavailable"),
    }
}

/// Host traffic history for the Overview chart (6 h to 30 d). Physical
/// interfaces only, summed per bucket; a bucket where any interface has no
/// sample is a gap (null), never a smaller total and never zero.
pub async fn traffic_history(
    State(st): State<AppState>,
    headers: HeaderMap,
    Query(q): Query<RangeQuery>,
) -> Response {
    if let Err(r) = st.require(&headers, false).await {
        return r;
    }
    let Some((span, step)) = traffic_window(q.range.as_deref().unwrap_or("24h")) else {
        return err(StatusCode::BAD_REQUEST, "bad_range");
    };
    let r = st
        .with_db(move |db| traffic_points(db.connection(), UnixMillis::now().0, span, step))
        .await;
    match r {
        Some(Ok(v)) => Json(v).into_response(),
        _ => err(StatusCode::SERVICE_UNAVAILABLE, "unavailable"),
    }
}

/// (span, bucket) in milliseconds for a range name.
pub fn traffic_window(r: &str) -> Option<(i64, i64)> {
    const H: i64 = 3_600_000;
    Some(match r {
        "6h" => (6 * H, 60_000),
        "12h" => (12 * H, 120_000),
        "24h" => (24 * H, 300_000),
        "7d" => (168 * H, 1_800_000),
        "30d" => (720 * H, 2 * H),
        _ => return None,
    })
}

pub fn traffic_points(
    c: &rusqlite::Connection,
    now: i64,
    span: i64,
    step: i64,
) -> rusqlite::Result<serde_json::Value> {
    let from = (now - span) / step * step;
    // Raw samples cover 7 days; 30 days come from the 5-minute rollups.
    let per_series = if span <= history::RAW_RETENTION_MS {
        "SELECT s.id sid, s.kind k, (x.ts_ms / ?2) * ?2 t, AVG(x.value) v, MAX(x.value) mx
           FROM samples x JOIN series s ON s.id = x.series_id
          WHERE s.kind IN ('host.net.rx_bps','host.net.tx_bps') AND s.subject LIKE '%|physical'
            AND x.ts_ms >= ?1 AND x.value IS NOT NULL GROUP BY sid, t"
    } else {
        "SELECT s.id sid, s.kind k, (r.bucket_start_ms / ?2) * ?2 t, SUM(r.sum) / SUM(r.n) v, MAX(r.max) mx
           FROM rollups r JOIN series s ON s.id = r.series_id
          WHERE r.bucket_s = 300 AND s.kind IN ('host.net.rx_bps','host.net.tx_bps') AND s.subject LIKE '%|physical'
            AND r.bucket_start_ms >= ?1 AND r.n > 0 GROUP BY sid, t"
    };
    let sql = format!(
        "WITH b AS ({per_series}),
              tot AS (SELECT k, COUNT(DISTINCT sid) n FROM b GROUP BY k)
         SELECT b.t, b.k, SUM(b.v), COUNT(*), SUM(b.mx), tot.n FROM b JOIN tot ON tot.k = b.k
         GROUP BY b.t, b.k ORDER BY b.t"
    );
    let mut st = c.prepare(&sql)?;
    let mut by_t: std::collections::BTreeMap<i64, [Option<f64>; 4]> = Default::default();
    let rows = st.query_map(rusqlite::params![from, step], |r| {
        Ok((
            r.get::<_, i64>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, f64>(2)?,
            r.get::<_, i64>(3)?,
            r.get::<_, f64>(4)?,
            r.get::<_, i64>(5)?,
        ))
    })?;
    let mbps = |b: f64| b * 8.0 / 1_000_000.0;
    for row in rows {
        let (t, k, sum, n, mx, total) = row?;
        let e = by_t.entry(t).or_default();
        let i = if k.ends_with("rx_bps") { 0 } else { 1 };
        if n == total {
            e[i] = Some(mbps(sum));
            e[i + 2] = Some(mbps(mx));
        }
    }
    let points: Vec<serde_json::Value> = by_t
        .into_iter()
        .map(|(t, [rx, tx, rx_max, tx_max])| json!({ "t": t, "rx": rx, "tx": tx, "rx_max": rx_max, "tx_max": tx_max }))
        .collect();
    Ok(json!({ "from_ms": from, "to_ms": now, "step_ms": step, "points": points }))
}

#[cfg(test)]
mod traffic_tests {
    use super::*;

    #[test]
    fn traffic_gaps_stay_null_and_sum_physical_only() {
        let dir = tempfile::tempdir().unwrap();
        let db = crate::storage::Db::open(
            &dir.path().join("t.db"),
            crate::storage::OpenMode::ReadWriteMigrate,
        )
        .unwrap();
        let c = db.connection();
        let now = 10 * 3_600_000;
        let add = |kind: &str, subject: &str, pts: &[(i64, f64)]| {
            c.execute(
                "INSERT INTO series(kind, subject, unit, source) VALUES (?1, ?2, 'B/s', 'test')",
                rusqlite::params![kind, subject],
            )
            .unwrap();
            let id = c.last_insert_rowid();
            for (t, v) in pts {
                c.execute(
                    "INSERT INTO samples(series_id, ts_ms, value) VALUES (?1, ?2, ?3)",
                    rusqlite::params![id, t, v],
                )
                .unwrap();
            }
        };
        let m = 60_000;
        let t0 = now - 30 * m;
        add(
            "host.net.rx_bps",
            "eth0|physical",
            &[(t0, 125_000.0), (t0 + m, 125_000.0)],
        );
        add("host.net.rx_bps", "eth1|physical", &[(t0, 125_000.0)]);
        add("host.net.rx_bps", "veth|virtual", &[(t0, 9e9)]);
        let v = traffic_points(c, now, 6 * 3_600_000, m).unwrap();
        let p = v["points"].as_array().unwrap();
        assert_eq!(p.len(), 2);
        // Both NICs reported: 1 + 1 Mbps; the virtual interface is ignored.
        assert_eq!(p[0]["rx"].as_f64(), Some(2.0));
        // eth1 missing in the second minute: a gap, not 1 Mbps and not 0.
        assert!(p[1]["rx"].is_null());
        assert!(p[0]["tx"].is_null());
    }
}
