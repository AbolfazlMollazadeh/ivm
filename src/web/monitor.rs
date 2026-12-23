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

/// What IVM itself uses, apart from the rest of this server: memory now and
/// processor time since it started.
fn own() -> serde_json::Value {
    let status = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    let rss = status
        .lines()
        .find_map(|l| l.strip_prefix("VmRSS:"))
        .and_then(|l| l.trim().split(' ').next()?.parse::<u64>().ok())
        .map(|kb| kb * 1024);
    let cpu = nix::sys::resource::getrusage(nix::sys::resource::UsageWho::RUSAGE_SELF).ok();
    let secs = cpu.map(|u| {
        let s = |t: nix::sys::time::TimeVal| t.tv_sec() as f64 + t.tv_usec() as f64 / 1e6;
        s(u.user_time()) + s(u.system_time())
    });
    let up = STARTED.elapsed().as_secs_f64();
    json!({ "memory": rss, "cpu_pct": secs.filter(|_| up > 60.0).map(|s| s / up * 100.0), "uptime": up as u64 })
}

static STARTED: std::sync::LazyLock<std::time::Instant> =
    std::sync::LazyLock::new(std::time::Instant::now);

/// Remember when the process started.
pub(super) fn started() {
    std::sync::LazyLock::force(&STARTED);
}

pub async fn server(State(st): State<AppState>, headers: HeaderMap) -> Response {
    if let Err(r) = st.require(&headers, false).await {
        return r;
    }
    let iv = interval_s(&st);
    let cfg = st.cfg().clone();
    let cert = st.cert().map(|c| c.summary().not_after_ms);
    let r = st
        .with_db(move |db| -> rusqlite::Result<serde_json::Value> {
            let now = UnixMillis::now();
            let c = db.connection();
            // One word per service; the page behind each has the details.
            let telegram = match (
                crate::settings::get::<serde_json::Value>(c, crate::telegram::SETTING)?,
                crate::settings::get::<crate::telegram::Status>(c, crate::telegram::SETTING_STATUS)?,
            ) {
                (None, _) => "off".to_string(),
                (_, Some(s)) if matches!(s.state.as_str(), "ok" | "conflict" | "error") => s.state,
                _ => "waiting".into(),
            };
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
                "process": own(),
                "services": {
                    "certificate_days": cert.map(|t| (t - now.0).div_euclid(86_400_000)),
                    "engine": crate::subs::engine_path().is_some(),
                    "telegram": telegram,
                },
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
                let agents = sources(c, now)?;
                let maint = crate::incidents::in_maintenance(c, now.0)?;
                for t in targets::list(c)? {
                    let (quality, state) =
                        super::insight_api::assess(c, &t, &agents, maint, now.0)?;
                    let since = targets::measured_from(c, t.id)?;
                    let latest = targets::latest_results(c, t.id)?;
                    let mut fams = Vec::new();
                    for &f in t.families.list() {
                        let fam = f.as_str();
                        let cov = targets::target_coverage(
                            c,
                            t.id,
                            fam,
                            ((now.0 - range.span_ms()).max(since), now.0),
                        )?;
                        let last = latest.iter().find(|r| r.family == fam).cloned();
                        let fresh = last
                            .as_ref()
                            .is_some_and(|r| now.0 - r.ts_ms <= t.fresh_ms());
                        fams.push(json!({
                            "family": fam,
                            "latest": last,
                            "fresh": fresh,
                            "last_success_ms": targets::last_success(c, t.id, fam, since)?,
                            "coverage": cov,
                            "quality": quality.iter().find(|q| q.0 == fam).map(|q| &q.1),
                        }));
                    }
                    out.push(json!({
                        "families": fams,
                        "changed_ms": (since > 0).then_some(since),
                        "next_ms": next_ms(&t, now),
                        "source": source(&t, &agents),
                        "state": state,
                        "target": t,
                    }));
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

fn sources(
    c: &rusqlite::Connection,
    now: UnixMillis,
) -> Result<Vec<crate::agents::AgentView>, targets::TargetError> {
    crate::agents::list(c, now)
        .map_err(|_| targets::TargetError::Invalid("server nodes unavailable"))
}

/// Who runs the check: this server, or a paired node and its state.
fn source(t: &targets::Target, agents: &[crate::agents::AgentView]) -> serde_json::Value {
    match t.agent_id {
        None => json!({ "kind": "mother" }),
        Some(id) => {
            let a = agents.iter().find(|a| a.id == id);
            json!({
                "kind": "node",
                "id": id,
                "name": a.map(|a| a.name.as_str()),
                "state": a.map(|a| a.state),
                "last_seen_ms": a.and_then(|a| a.last_seen_ms),
            })
        }
    }
}

/// Start of the next scheduled slot; none while paused.
fn next_ms(t: &targets::Target, now: UnixMillis) -> Option<i64> {
    t.enabled
        .then(|| targets::slot_start(now, t.interval_s) + i64::from(t.interval_s) * 1000)
}

fn target_err(e: targets::TargetError) -> Response {
    match e {
        targets::TargetError::Invalid(m) => (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "invalid_target", "message": m })),
        )
            .into_response(),
        targets::TargetError::Duplicate(id) => (
            StatusCode::CONFLICT,
            Json(json!({ "error": "duplicate", "message": "This check already exists", "id": id })),
        )
            .into_response(),
        targets::TargetError::Sql(_) => err(StatusCode::SERVICE_UNAVAILABLE, "unavailable"),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EditTarget {
    target: NewTarget,
    /// The operator accepted that averages and availability restart.
    #[serde(default)]
    confirm_reset: bool,
}

/// Edit a monitor in place. A change of what is measured is applied only
/// after confirmation; the history always stays.
pub async fn edit_target(
    State(st): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    body: axum::body::Bytes,
) -> Response {
    if let Err(r) = st.require(&headers, true).await {
        return r;
    }
    let b: EditTarget = match serde_json::from_slice(&body) {
        Ok(b) => b,
        Err(e) => {
            return (
                StatusCode::BAD_REQUEST,
                Json(json!({ "error": "invalid_target", "message": e.to_string() })),
            )
                .into_response();
        }
    };
    let r = st
        .with_db(move |db| {
            targets::update(
                db.connection_mut(),
                id,
                &b.target,
                b.confirm_reset,
                UnixMillis::now(),
            )
        })
        .await;
    match r {
        Some(Ok(targets::Edited::Saved)) => {
            Json(json!({ "ok": true, "changed": true })).into_response()
        }
        Some(Ok(targets::Edited::Unchanged)) => {
            Json(json!({ "ok": true, "changed": false })).into_response()
        }
        Some(Ok(targets::Edited::NotFound)) => err(StatusCode::NOT_FOUND, "not_found"),
        Some(Ok(targets::Edited::NeedsConfirm(fields))) => (
            StatusCode::CONFLICT,
            Json(json!({ "error": "confirm_reset", "fields": fields })),
        )
            .into_response(),
        Some(Err(e)) => target_err(e),
        None => err(StatusCode::SERVICE_UNAVAILABLE, "unavailable"),
    }
}

/// Everything stored about one monitor in a window: measured values, the
/// last failure, runs of equal results, edits and pauses.
pub async fn target_details(
    State(st): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Query(q): Query<HistQuery>,
) -> Response {
    if let Err(r) = st.require(&headers, false).await {
        return r;
    }
    let Some((span, _)) = traffic_window(q.range.as_deref().unwrap_or("24h")) else {
        return err(StatusCode::BAD_REQUEST, "bad_range");
    };
    let r = st
        .with_db(move |db| -> Result<Option<serde_json::Value>, targets::TargetError> {
            let now = UnixMillis::now();
            let c = db.connection();
            let Some(t) = targets::list(c)?.into_iter().find(|t| t.id == id) else {
                return Ok(None);
            };
            let fam = t
                .families
                .list()
                .iter()
                .map(|f| f.as_str())
                .find(|f| Some(*f) == q.family.as_deref())
                .unwrap_or(t.families.list()[0].as_str());
            let since = targets::measured_from(c, id)?;
            let from = (now.0 - span).max(since);
            let runs = targets::runs(c, id, fam, now.0 - span, 60)?;
            let last_failure = runs
                .iter()
                .find(|r| r.outcome == "failed" && r.to_ms >= since)
                .cloned();
            let schedule: Vec<serde_json::Value> = c
                .prepare("SELECT effective_from_ms, enabled, interval_s FROM target_schedule WHERE target_id = ?1 AND effective_from_ms >= ?2 ORDER BY effective_from_ms DESC LIMIT 60")?
                .query_map([id, now.0 - span], |r| {
                    Ok(json!({ "at_ms": r.get::<_, i64>(0)?, "enabled": r.get::<_, i64>(1)? == 1, "interval_s": r.get::<_, i64>(2)? }))
                })?
                .collect::<Result<_, _>>()?;
            let created: i64 = c.query_row(
                "SELECT created_ms FROM targets WHERE id = ?1",
                [id],
                |r| r.get(0),
            )?;
            Ok(Some(json!({
                "family": fam,
                "from_ms": now.0 - span,
                "to_ms": now.0,
                "stats_from_ms": from,
                "stats": targets::stats(c, id, fam, from)?,
                "coverage": targets::target_coverage(c, id, fam, (from, now.0))?,
                "last_success_ms": targets::last_success(c, id, fam, since)?,
                "last_failure": last_failure,
                "runs": runs,
                "changes": targets::changes(c, id)?,
                "schedule": schedule,
                "created_ms": created,
            })))
        })
        .await;
    match r {
        Some(Ok(Some(v))) => Json(v).into_response(),
        Some(Ok(None)) => err(StatusCode::NOT_FOUND, "not_found"),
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
        Some(Err(e)) => target_err(e),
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
    // A check assigned to a server node runs only there: its first result
    // arrives with the node's next heartbeat, never from the Mother server.
    if let Some(a) = t.agent_id {
        crate::agents::run_soon(a, id);
        return (
            StatusCode::ACCEPTED,
            Json(json!({ "queued": true, "message": "The server node runs this check after its next report, within half a minute." })),
        )
            .into_response();
    }
    let spec = t.spec();
    let slot = targets::slot_start(UnixMillis::now(), t.interval_s);
    let mut out = Vec::new();
    for &fam in t.families.list() {
        let started = UnixMillis::now();
        let r = crate::probes::check(&spec, fam).await;
        let stored = r.clone();
        let _ = st
            .with_db(move |db| {
                targets::record(
                    db.connection(),
                    id,
                    slot,
                    &stored,
                    started,
                    UnixMillis::now(),
                )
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
                .map(|(i, r)| Observed { target: &list[*i], result: r, fresh: now.0 - r.ts_ms <= list[*i].fresh_ms() })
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
        "1h" => (H, 60_000),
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

#[derive(Deserialize)]
pub struct HistQuery {
    range: Option<String>,
    family: Option<String>,
}

/// Latency history for one monitor (6 h to 30 d). Each bucket averages only
/// successful checks; `fail` and `ok` count measured outcomes. A bucket with
/// no checks is absent, so the chart draws a gap rather than a value.
pub async fn target_history(
    State(st): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Query(q): Query<HistQuery>,
) -> Response {
    if let Err(r) = st.require(&headers, false).await {
        return r;
    }
    let Some((span, step)) = traffic_window(q.range.as_deref().unwrap_or("24h")) else {
        return err(StatusCode::BAD_REQUEST, "bad_range");
    };
    let family = q.family.unwrap_or_else(|| "v4".into());
    if family.len() > 8 {
        return err(StatusCode::BAD_REQUEST, "bad_family");
    }
    let r = st
        .with_db(move |db| {
            target_points(
                db.connection(),
                id,
                &family,
                UnixMillis::now().0,
                span,
                step,
            )
        })
        .await;
    match r {
        Some(Ok(Some(v))) => Json(v).into_response(),
        Some(Ok(None)) => err(StatusCode::NOT_FOUND, "not_found"),
        _ => err(StatusCode::SERVICE_UNAVAILABLE, "unavailable"),
    }
}

pub fn target_points(
    c: &rusqlite::Connection,
    id: i64,
    family: &str,
    now: i64,
    span: i64,
    step: i64,
) -> rusqlite::Result<Option<serde_json::Value>> {
    let known: i64 = c.query_row("SELECT COUNT(*) FROM targets WHERE id = ?1", [id], |r| {
        r.get(0)
    })?;
    if known == 0 {
        return Ok(None);
    }
    let from = (now - span) / step * step;
    let mut st = c.prepare(
        "SELECT (slot_start_ms / ?3) * ?3 t,
                AVG(CASE WHEN outcome = 'ok' THEN COALESCE(rtt_avg_ms, latency_ms) END),
                MAX(CASE WHEN outcome = 'ok' THEN COALESCE(rtt_avg_ms, latency_ms) END),
                SUM(outcome = 'ok'), SUM(outcome = 'failed'), SUM(outcome = 'unknown')
           FROM check_results WHERE target_id = ?1 AND family = ?2 AND slot_start_ms >= ?4
          GROUP BY t ORDER BY t",
    )?;
    let points: Vec<serde_json::Value> = st
        .query_map(rusqlite::params![id, family, step, from], |r| {
            Ok(json!({
                "t": r.get::<_, i64>(0)?,
                "v": r.get::<_, Option<f64>>(1)?,
                "max": r.get::<_, Option<f64>>(2)?,
                "ok": r.get::<_, i64>(3)?,
                "fail": r.get::<_, i64>(4)?,
                "unknown": r.get::<_, i64>(5)?,
            }))
        })?
        .collect::<Result<_, _>>()?;
    Ok(Some(
        json!({ "from_ms": from, "to_ms": now, "step_ms": step, "family": family, "points": points }),
    ))
}

/// Usage history of one mother-server resource, in percent (6 h to 30 d).
pub async fn server_history(
    State(st): State<AppState>,
    headers: HeaderMap,
    Query(q): Query<ResQuery>,
) -> Response {
    if let Err(r) = st.require(&headers, false).await {
        return r;
    }
    let Some((span, step)) = traffic_window(q.range.as_deref().unwrap_or("24h")) else {
        return err(StatusCode::BAD_REQUEST, "bad_range");
    };
    let Some(res) = Resource::parse(&q.res) else {
        return err(StatusCode::BAD_REQUEST, "bad_resource");
    };
    let r = st
        .with_db(move |db| resource_points(db.connection(), res, UnixMillis::now().0, span, step))
        .await;
    match r {
        Some(Ok(v)) => Json(v).into_response(),
        _ => err(StatusCode::SERVICE_UNAVAILABLE, "unavailable"),
    }
}

#[derive(Deserialize)]
pub struct ResQuery {
    res: String,
    range: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Resource {
    Cpu,
    Memory,
    Disk,
    Swap,
}

impl Resource {
    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "cpu" => Self::Cpu,
            "memory" => Self::Memory,
            "disk" => Self::Disk,
            "swap" => Self::Swap,
            _ => return None,
        })
    }
    /// (numerator kind, denominator kind or none for a percent series, subject, invert).
    fn series(self) -> (&'static str, Option<&'static str>, &'static str, bool) {
        match self {
            Self::Cpu => ("host.cpu.util", None, "cpu", false),
            Self::Memory => ("host.mem.available_pct", None, "memory", true),
            Self::Disk => ("host.fs.used_pct", None, "/", false),
            Self::Swap => ("host.swap.used", Some("host.swap.total"), "swap", false),
        }
    }
}

pub fn resource_points(
    c: &rusqlite::Connection,
    res: Resource,
    now: i64,
    span: i64,
    step: i64,
) -> rusqlite::Result<serde_json::Value> {
    let from = (now - span) / step * step;
    let (num, den, subject, invert) = res.series();
    let sql = if span <= history::RAW_RETENTION_MS {
        "SELECT (x.ts_ms / ?2) * ?2 t, AVG(x.value), MAX(x.value) FROM samples x JOIN series s ON s.id = x.series_id
          WHERE s.kind = ?3 AND s.subject = ?4 AND x.ts_ms >= ?1 AND x.value IS NOT NULL GROUP BY t ORDER BY t"
    } else {
        "SELECT (r.bucket_start_ms / ?2) * ?2 t, SUM(r.sum) / SUM(r.n), MAX(r.max) FROM rollups r JOIN series s ON s.id = r.series_id
          WHERE r.bucket_s = 300 AND s.kind = ?3 AND s.subject = ?4 AND r.bucket_start_ms >= ?1 AND r.n > 0 GROUP BY t ORDER BY t"
    };
    let read = |kind: &str| -> rusqlite::Result<std::collections::BTreeMap<i64, (f64, f64)>> {
        let mut st = c.prepare(sql)?;
        let rows = st.query_map(rusqlite::params![from, step, kind, subject], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                (r.get::<_, f64>(1)?, r.get::<_, f64>(2)?),
            ))
        })?;
        rows.collect()
    };
    let a = read(num)?;
    let b = match den {
        Some(k) => Some(read(k)?),
        None => None,
    };
    let clamp = |v: f64| v.clamp(0.0, 100.0);
    let points: Vec<serde_json::Value> = a
        .into_iter()
        .filter_map(|(t, (avg, max))| {
            let (v, mx) = match &b {
                Some(b) => {
                    let (tot, _) = *b.get(&t)?;
                    if tot <= 0.0 {
                        return None;
                    }
                    (avg / tot * 100.0, max / tot * 100.0)
                }
                None if invert => (100.0 - avg, 100.0 - avg),
                None => (avg, max),
            };
            Some(json!({ "t": t, "v": clamp(v), "max": clamp(mx.max(v)) }))
        })
        .collect();
    Ok(json!({ "from_ms": from, "to_ms": now, "step_ms": step, "points": points }))
}

#[cfg(test)]
mod history_tests {
    use super::*;

    fn db() -> (tempfile::TempDir, crate::storage::Db) {
        let dir = tempfile::tempdir().unwrap();
        let db = crate::storage::Db::open(
            &dir.path().join("t.db"),
            crate::storage::OpenMode::ReadWriteMigrate,
        )
        .unwrap();
        (dir, db)
    }

    #[test]
    fn target_history_averages_successes_and_keeps_gaps() {
        let (_d, mut db) = db();
        let t = NewTarget {
            name: "x".into(),
            group: targets::Group::Custom,
            protocol: crate::probes::Protocol::Tcp,
            host: "127.0.0.1".into(),
            port: Some(9),
            path: None,
            expect: None,
            families: targets::Families::V4,
            interval_s: 30,
            timeout_ms: 2000,
            approved: true,
            agent_id: None,
            options: Default::default(),
        };
        let id = targets::add(db.connection_mut(), &t, UnixMillis(0)).unwrap();
        let c = db.connection();
        let m = 60_000;
        let now = 10 * 3_600_000;
        let put = |slot: i64, outcome: &str, lat: Option<f64>| {
            c.execute(
                "INSERT INTO check_results(target_id, family, slot_start_ms, ts_ms, outcome, stage, latency_ms) VALUES (?1, 'v4', ?2, ?2, ?3, 'connect', ?4)",
                rusqlite::params![id, slot, outcome, lat],
            )
            .unwrap();
        };
        let t0 = now - 10 * m;
        put(t0, "ok", Some(10.0));
        put(t0 + 30_000, "failed", None);
        put(t0 + 2 * m, "failed", None);
        let v = target_points(c, id, "v4", now, 6 * 3_600_000, m)
            .unwrap()
            .unwrap();
        let p = v["points"].as_array().unwrap();
        // The minute without checks is absent (a gap), never zero.
        assert_eq!(p.len(), 2);
        // A failure does not pull the average towards zero.
        assert_eq!(p[0]["v"].as_f64(), Some(10.0));
        assert_eq!(p[0]["fail"].as_i64(), Some(1));
        assert!(p[1]["v"].is_null());
        assert_eq!(p[1]["ok"].as_i64(), Some(0));
        assert!(
            target_points(c, id + 99, "v4", now, 6 * 3_600_000, m)
                .unwrap()
                .is_none()
        );
    }

    #[test]
    fn resource_history_percent_and_gaps() {
        let (_d, db) = db();
        let c = db.connection();
        let add = |kind: &str, subject: &str, pts: &[(i64, f64)]| {
            c.execute(
                "INSERT INTO series(kind, subject, unit, source) VALUES (?1, ?2, 'x', 'test')",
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
        let now = 10 * 3_600_000;
        let t0 = now - 5 * m;
        add("host.mem.available_pct", "memory", &[(t0, 40.0)]);
        add("host.swap.used", "swap", &[(t0, 1.0), (t0 + m, 3.0)]);
        add("host.swap.total", "swap", &[(t0, 4.0)]);
        let mem = resource_points(c, Resource::Memory, now, 6 * 3_600_000, m).unwrap();
        assert_eq!(mem["points"][0]["v"].as_f64(), Some(60.0));
        let sw = resource_points(c, Resource::Swap, now, 6 * 3_600_000, m).unwrap();
        let p = sw["points"].as_array().unwrap();
        // The second minute has no total: skipped rather than guessed.
        assert_eq!(p.len(), 1);
        assert_eq!(p[0]["v"].as_f64(), Some(25.0));
        assert!(Resource::parse("gpu").is_none());
    }
}
