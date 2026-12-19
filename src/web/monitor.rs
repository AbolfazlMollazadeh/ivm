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
