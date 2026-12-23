//! `/api/v1/diagnostics`, `/api/v1/provision` and monitor quality.

use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use serde::Deserialize;
use serde_json::{Value, json};

use super::api::{AppState, err};
use crate::agents::AgentView;
use crate::bench;
use crate::diagnose::{self, Kind, Params, Task};
use crate::domain::UnixMillis;
use crate::provision;
use crate::quality::{self, Quality, Source, State as Q};
use crate::targets::{self, Target, TargetError};

fn bad(m: impl Into<String>) -> Response {
    let m: String = m.into();
    (
        StatusCode::BAD_REQUEST,
        Json(json!({ "error": "invalid", "message": m })),
    )
        .into_response()
}

fn unavailable() -> Response {
    err(StatusCode::SERVICE_UNAVAILABLE, "unavailable")
}

// ----------------------------------------------------------------- quality

fn source_of(t: &Target, agents: &[AgentView]) -> Source {
    match t.agent_id {
        None => Source {
            offline: false,
            capable: true,
        },
        Some(id) => {
            let a = agents.iter().find(|a| a.id == id);
            Source {
                offline: a.is_none_or(|a| a.state != "online"),
                capable: a.is_none_or(|a| {
                    a.version.is_none()
                        || crate::agents::is_extended(a.version.as_deref().unwrap_or_default())
                        || (t.protocol.in_first_release() && t.options.request().is_empty())
                }),
            }
        }
    }
}

/// Quality by address family.
type Families = Vec<(&'static str, Quality)>;

/// Quality of each address family, and the state of the whole monitor.
pub(super) fn assess(
    c: &rusqlite::Connection,
    t: &Target,
    agents: &[AgentView],
    maintenance: bool,
    now: i64,
) -> Result<(Families, Q), TargetError> {
    let src = source_of(t, agents);
    let v = t
        .families
        .list()
        .iter()
        .map(|f| {
            Ok((
                f.as_str(),
                quality::assess(c, t, f.as_str(), src, maintenance, now)?,
            ))
        })
        .collect::<Result<Vec<_>, TargetError>>()?;
    let rank = |q: &Q| match q {
        Q::Failed => 0,
        Q::Degraded => 1,
        Q::Stale => 2,
        Q::Unknown => 3,
        Q::Healthy => 4,
        Q::Waiting => 5,
        // One family that cannot be measured does not hide the other.
        _ => 6,
    };
    let state = v
        .iter()
        .map(|x| x.1.state)
        .min_by_key(rank)
        .unwrap_or(Q::Waiting);
    Ok((v, state))
}

#[derive(Deserialize)]
pub struct FamilyQ {
    family: Option<String>,
}

/// Everything known about the quality of one monitor: state, baseline,
/// recurring busy hours, the layer that fails and the likely cause.
pub async fn target_quality(
    State(st): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Query(q): Query<FamilyQ>,
) -> Response {
    if let Err(r) = st.require(&headers, false).await {
        return r;
    }
    let r = st
        .with_db(move |db| -> Result<Option<Value>, TargetError> {
            let now = UnixMillis::now();
            let c = db.connection();
            let Some(t) = targets::list(c)?.into_iter().find(|t| t.id == id) else {
                return Ok(None);
            };
            let agents = crate::agents::list(c, now)
                .map_err(|_| TargetError::Invalid("server nodes unavailable"))?;
            let maint = crate::incidents::in_maintenance(c, now.0)?;
            let (v, state) = assess(c, &t, &agents, maint, now.0)?;
            let (fam, quality) = v
                .into_iter()
                .find(|x| q.family.as_deref().is_none_or(|f| f == x.0))
                .ok_or(TargetError::Invalid(
                    "this monitor does not use this family",
                ))?;
            let since = targets::measured_from(c, id)?;
            let rows = quality::recent(c, id, fam, since.max(now.0 - 86_400_000), 2000)?;
            let ms: Vec<f64> = rows
                .iter()
                .filter(|r| r.outcome == "ok")
                .filter_map(|r| r.ms)
                .collect();
            let p = |x| crate::probes::percentile(&ms, x);
            let mut why = crate::autopsy::explain(c, &t, fam, now.0)?;
            if quality.state == Q::Degraded
                && quality
                    .why
                    .iter()
                    .any(|w| matches!(*w, "loss" | "latency" | "jitter"))
            {
                why = Some(crate::autopsy::explain_quality(
                    c,
                    &t,
                    fam,
                    !quality.why.contains(&"loss"),
                    &[],
                    now.0,
                )?);
            }
            Ok(Some(json!({
                "state": state,
                "family": fam,
                "quality": quality,
                "day": { "checks": rows.len(), "p50": p(50.0), "p95": p(95.0), "p99": p(99.0) },
                "recurring": quality::recurring(c, id, fam, since, now.0)?,
                "explanation": why,
                "commands": crate::autopsy::commands(&t, fam),
            })))
        })
        .await;
    match r {
        Some(Ok(Some(v))) => Json(v).into_response(),
        Some(Ok(None)) => err(StatusCode::NOT_FOUND, "not_found"),
        Some(Err(TargetError::Invalid(m))) => bad(m),
        _ => unavailable(),
    }
}

// ------------------------------------------------------------- diagnostics

pub async fn diagnostics(State(st): State<AppState>, headers: HeaderMap) -> Response {
    if let Err(r) = st.require(&headers, false).await {
        return r;
    }
    match st
        .with_db(|db| diagnose::list(db.connection(), UnixMillis::now()))
        .await
    {
        Some(Ok(v)) => Json(json!({ "diagnostics": v })).into_response(),
        _ => unavailable(),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NewDiagnosis {
    kind: Kind,
    params: Params,
    #[serde(default)]
    agent_id: Option<i64>,
    #[serde(default)]
    target_id: Option<i64>,
    /// The operator agrees to contact this destination now.
    approved: bool,
}

pub async fn diagnose_start(
    State(st): State<AppState>,
    headers: HeaderMap,
    body: axum::body::Bytes,
) -> Response {
    if let Err(r) = st.require(&headers, true).await {
        return r;
    }
    let b: NewDiagnosis = match serde_json::from_slice(&body) {
        Ok(b) => b,
        Err(e) => return bad(e.to_string()),
    };
    if !b.approved {
        return bad("approve contacting this destination first");
    }
    if let Err(m) = b.params.validate(b.kind) {
        return bad(m);
    }
    let r = st
        .with_db(move |db| -> Result<(i64, Option<Task>), String> {
            let c = db.connection();
            let now = UnixMillis::now();
            if let Some(a) = b.agent_id {
                let v = crate::agents::list(c, now).map_err(|e| e.to_string())?;
                let a = v
                    .iter()
                    .find(|x| x.id == a)
                    .ok_or("this node no longer exists")?;
                if !crate::agents::is_extended(a.version.as_deref().unwrap_or_default()) {
                    return Err("update IVM on this node first; its release has no diagnoses".into());
                }
                if a.state != "online" {
                    return Err("this node is offline".into());
                }
            }
            let id = diagnose::create(c, b.agent_id, b.target_id, b.kind, &b.params, now)?;
            c.execute(
                "INSERT INTO audit(at_ms, actor, action, subject, outcome) VALUES (?1, 'web', 'diagnostics.start', ?2, 'ok')",
                rusqlite::params![now.0, format!("{} {id}", b.kind.as_str())],
            )
            .map_err(|e| e.to_string())?;
            Ok((
                id,
                b.agent_id.is_none().then_some(Task {
                    id,
                    kind: b.kind,
                    params: b.params,
                }),
            ))
        })
        .await;
    match r {
        Some(Ok((id, here))) => {
            if let Some(t) = here {
                let st2 = st.clone();
                let rt = tokio::runtime::Handle::current();
                diagnose::start(t, move |r| {
                    rt.block_on(st2.with_db(move |db| {
                        diagnose::finish(db.connection(), None, r, UnixMillis::now())
                    }));
                });
            }
            (StatusCode::ACCEPTED, Json(json!({ "id": id }))).into_response()
        }
        Some(Err(m)) => bad(m),
        None => unavailable(),
    }
}

pub async fn diagnose_cancel(
    State(st): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> Response {
    if let Err(r) = st.require(&headers, true).await {
        return r;
    }
    match st
        .with_db(move |db| diagnose::cancel(db.connection(), id, UnixMillis::now()))
        .await
    {
        Some(Ok(true)) => Json(json!({ "ok": true })).into_response(),
        Some(Ok(false)) => err(StatusCode::NOT_FOUND, "not_found"),
        _ => unavailable(),
    }
}

pub async fn diagnose_delete(
    State(st): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> Response {
    if let Err(r) = st.require(&headers, true).await {
        return r;
    }
    match st
        .with_db(move |db| diagnose::delete(db.connection(), id))
        .await
    {
        Some(Ok(true)) => Json(json!({ "ok": true })).into_response(),
        Some(Ok(false)) => err(StatusCode::NOT_FOUND, "not_found"),
        _ => unavailable(),
    }
}

pub async fn diagnose_get(
    State(st): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> Response {
    if let Err(r) = st.require(&headers, false).await {
        return r;
    }
    match st
        .with_db(move |db| diagnose::get(db.connection(), id))
        .await
    {
        Some(Ok(Some(v))) => Json(v).into_response(),
        Some(Ok(None)) => err(StatusCode::NOT_FOUND, "not_found"),
        _ => unavailable(),
    }
}

// ------------------------------------------- benchmarks of configurations

pub async fn benchmarks(
    State(st): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Response {
    if let Err(r) = st.require(&headers, false).await {
        return r;
    }
    let r = st
        .with_db(move |db| {
            let c = db.connection();
            let s = bench::schedule(c)?;
            let mine = s.items.iter().find(|p| p.config == id).cloned();
            Ok::<_, rusqlite::Error>(json!({
                "benchmarks": bench::list(c, &id)?,
                "schedule": mine.map(|p| json!({ "every_h": s.every_h, "daily_mb": s.daily_mb, "params": p })),
                "every_h": s.every_h,
                "daily_mb": s.daily_mb,
            }))
        })
        .await;
    match r {
        Some(Ok(v)) => Json(v).into_response(),
        _ => unavailable(),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NewBenchmark {
    #[serde(default)]
    download: Option<String>,
    #[serde(default)]
    upload: Option<String>,
    max_mb: u32,
    /// The operator saw the expected traffic and agrees.
    approved: bool,
}

pub async fn benchmark_start(
    State(st): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    body: axum::body::Bytes,
) -> Response {
    if let Err(r) = st.require(&headers, true).await {
        return r;
    }
    let b: NewBenchmark = match serde_json::from_slice(&body) {
        Ok(b) => b,
        Err(e) => return bad(e.to_string()),
    };
    if !b.approved {
        return bad("agree to the expected traffic first");
    }
    let Some(key) = st.secret_key() else {
        return unavailable();
    };
    let p = bench::Params {
        config: id,
        download: b.download,
        upload: b.upload,
        max_mb: b.max_mb,
    };
    let db = st.db_arc();
    let rt = tokio::runtime::Handle::current();
    let r = tokio::task::spawn_blocking(move || {
        let _in = rt.enter();
        bench::start(&db, &key, p)
    })
    .await;
    match r {
        Ok(Ok(id)) => (StatusCode::ACCEPTED, Json(json!({ "id": id }))).into_response(),
        Ok(Err(m)) => bad(m),
        Err(_) => unavailable(),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ScheduleIn {
    enabled: bool,
    #[serde(default)]
    download: Option<String>,
    #[serde(default)]
    upload: Option<String>,
    #[serde(default)]
    max_mb: u32,
    #[serde(default)]
    every_h: u32,
    #[serde(default)]
    daily_mb: u32,
}

/// Switch the repeated benchmark of one configuration on or off.
pub async fn benchmark_schedule(
    State(st): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    body: axum::body::Bytes,
) -> Response {
    if let Err(r) = st.require(&headers, true).await {
        return r;
    }
    let b: ScheduleIn = match serde_json::from_slice(&body) {
        Ok(b) => b,
        Err(e) => return bad(e.to_string()),
    };
    let r = st
        .with_db(move |db| -> Result<(), String> {
            let c = db.connection();
            let e = |e: rusqlite::Error| e.to_string();
            let mut s = bench::schedule(c).map_err(e)?;
            s.items.retain(|p| p.config != id);
            if b.enabled {
                s.items.push(bench::Params {
                    config: id,
                    download: b.download,
                    upload: b.upload,
                    max_mb: b.max_mb,
                });
                s.every_h = b.every_h;
                s.daily_mb = b.daily_mb;
            }
            s.validate()?;
            bench::set_schedule(c, &s).map_err(e)
        })
        .await;
    match r {
        Some(Ok(())) => Json(json!({ "ok": true })).into_response(),
        Some(Err(m)) => bad(m),
        None => unavailable(),
    }
}

// ------------------------------------------------------------ provisioning

pub async fn provision_get(State(st): State<AppState>, headers: HeaderMap) -> Response {
    if let Err(r) = st.require(&headers, false).await {
        return r;
    }
    match st
        .with_db(|db| {
            let c = db.connection();
            Ok::<_, rusqlite::Error>((provision::profile(c)?, provision::sources(c)?))
        })
        .await
    {
        Some(Ok((p, s))) => Json(json!({
            "profile": p,
            "defaults": provision::Profile::default(),
            "sources": s,
        }))
        .into_response(),
        _ => unavailable(),
    }
}

/// Save the profile and bring untouched default monitors to it.
pub async fn provision_set(
    State(st): State<AppState>,
    headers: HeaderMap,
    body: axum::body::Bytes,
) -> Response {
    if let Err(r) = st.require(&headers, true).await {
        return r;
    }
    let p: provision::Profile = match serde_json::from_slice(&body) {
        Ok(p) => p,
        Err(e) => return bad(e.to_string()),
    };
    if let Err(m) = p.validate() {
        return bad(m);
    }
    match st
        .with_db(move |db| -> Result<provision::Done, TargetError> {
            crate::settings::put(db.connection(), provision::SETTING, &p)?;
            provision::apply_all(db.connection_mut(), &p, UnixMillis::now())
        })
        .await
    {
        Some(Ok(d)) => Json(json!({ "ok": true, "applied": d })).into_response(),
        Some(Err(e)) => bad(e.to_string()),
        None => unavailable(),
    }
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub struct Restore {
    /// Also bring back deleted and edited default monitors.
    #[serde(default)]
    restore: bool,
}

/// Give one source (a node id, or 0 for this server) the default monitors.
pub async fn provision_apply(
    State(st): State<AppState>,
    headers: HeaderMap,
    Path(source): Path<i64>,
    Json(b): Json<Restore>,
) -> Response {
    if let Err(r) = st.require(&headers, true).await {
        return r;
    }
    match st
        .with_db(move |db| -> Result<provision::Done, TargetError> {
            let c = db.connection_mut();
            let known: bool = c.query_row(
                "SELECT ?1 = 0 OR EXISTS(SELECT 1 FROM agents WHERE id = ?1)",
                [source],
                |r| r.get(0),
            )?;
            if !known {
                return Err(TargetError::Invalid("this node no longer exists"));
            }
            let p = provision::profile(c)?;
            provision::apply(c, source, &p, b.restore, UnixMillis::now())
        })
        .await
    {
        Some(Ok(d)) => Json(json!({ "ok": true, "applied": d })).into_response(),
        Some(Err(e)) => bad(e.to_string()),
        None => unavailable(),
    }
}

// ----------------------------------------------------------------- sources

/// Current numbers of this server under the names nodes use.
fn mother_now(c: &rusqlite::Connection) -> rusqlite::Result<(Value, Option<i64>)> {
    use crate::linux::host::stack::EXTRA;
    let mut kinds: Vec<&str> = EXTRA.iter().map(|e| e.1).collect();
    kinds.extend(["host.net.rx_bps", "host.net.tx_bps"]);
    let l = crate::history::latest(c, &kinds)?;
    let newest = l.iter().map(|x| x.ts_ms).max();
    // Series of an interface or disk that is gone end; they are not current.
    let current = |k: &'static str| {
        l.iter()
            .filter(move |x| x.kind == k && newest.is_some_and(|n| n - x.ts_ms < 180_000))
            .filter(|x| !x.subject.contains('|') || x.subject.ends_with("|physical"))
            .filter_map(|x| x.value)
    };
    let mut m = serde_json::Map::new();
    for (name, kind, fold) in EXTRA {
        if let Some(v) = fold.of(current(kind)) {
            m.insert((*name).into(), json!(v));
        }
    }
    for (name, kind) in [("rx_bps", "host.net.rx_bps"), ("tx_bps", "host.net.tx_bps")] {
        let v: Vec<f64> = current(kind).collect();
        if !v.is_empty() {
            m.insert(name.into(), json!(v.iter().sum::<f64>()));
        }
    }
    Ok((Value::Object(m), newest))
}

/// Every place checks run from: this server and its nodes, with their
/// current interface, traffic and stack readings and open incidents. What a
/// server cannot measure is missing, never zero.
pub async fn sources(State(st): State<AppState>, headers: HeaderMap) -> Response {
    if let Err(r) = st.require(&headers, false).await {
        return r;
    }
    let label = st.cfg().observer.label.clone();
    let r = st
        .with_db(move |db| -> Result<Value, crate::agents::AgentError> {
            let c = db.connection();
            let now = UnixMillis::now();
            let open = c
                .prepare(
                    "SELECT source, severity FROM incidents WHERE state = 'open'",
                )?
                .query_map([], |r| {
                    Ok((
                        r.get::<_, Option<String>>(0)?,
                        r.get::<_, String>(1)?,
                    ))
                })?
                .collect::<Result<Vec<_>, _>>()?;
            let agents = crate::agents::list(c, now)?;
            let count = |who: &dyn Fn(Option<&str>) -> bool| {
                let v: Vec<_> = open.iter().filter(|i| who(i.0.as_deref())).collect();
                json!({ "open": v.len(), "critical": v.iter().filter(|i| i.1 == "critical").count() })
            };
            let (values, at) = mother_now(c)?;
            let names: Vec<&str> = agents.iter().map(|a| a.name.as_str()).collect();
            let mut out = vec![json!({
                "id": 0,
                "name": label,
                "state": "online",
                "last_ms": at,
                "now": values,
                "incidents": count(&|i| i.is_none_or(|s| !names.contains(&s))),
            })];
            for a in &agents {
                let extra: Option<String> = c
                    .query_row(
                        "SELECT extra FROM agent_samples WHERE agent_id = ?1 ORDER BY ts_ms DESC LIMIT 1",
                        [a.id],
                        |r| r.get(0),
                    )
                    .or_else(|e| match e {
                        rusqlite::Error::QueryReturnedNoRows => Ok(None),
                        e => Err(e),
                    })?;
                let mut now_v: serde_json::Map<String, Value> = extra
                    .and_then(|x| serde_json::from_str(&x).ok())
                    .unwrap_or_default();
                if let Some(s) = &a.latest {
                    for (k, v) in [("rx_bps", s.rx_bps), ("tx_bps", s.tx_bps)] {
                        if let Some(v) = v {
                            now_v.insert(k.into(), json!(v));
                        }
                    }
                }
                out.push(json!({
                    "id": a.id,
                    "name": a.name,
                    "state": a.state,
                    "version": a.version,
                    "extended": crate::agents::is_extended(a.version.as_deref().unwrap_or_default()),
                    "last_ms": a.last_seen_ms,
                    "now": now_v,
                    "incidents": count(&|i| i == Some(a.name.as_str())),
                }));
            }
            Ok(json!({ "sources": out }))
        })
        .await;
    match r {
        Some(Ok(v)) => Json(v).into_response(),
        _ => unavailable(),
    }
}

#[derive(Deserialize)]
pub struct SeriesQ {
    key: String,
    range: Option<String>,
}

/// History of one named reading of a source.
pub async fn source_history(
    State(st): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Query(q): Query<SeriesQ>,
) -> Response {
    if let Err(r) = st.require(&headers, false).await {
        return r;
    }
    let Some((span, step)) = super::monitor::traffic_window(q.range.as_deref().unwrap_or("24h"))
    else {
        return err(StatusCode::BAD_REQUEST, "bad_range");
    };
    let r = st
        .with_db(move |db| series(db.connection(), id, &q.key, UnixMillis::now().0, span, step))
        .await;
    match r {
        Some(Ok(Some(v))) => Json(v).into_response(),
        Some(Ok(None)) => bad("this reading does not exist"),
        _ => unavailable(),
    }
}

fn series(
    c: &rusqlite::Connection,
    source: i64,
    key: &str,
    now: i64,
    span: i64,
    step: i64,
) -> rusqlite::Result<Option<Value>> {
    use crate::linux::host::stack::{EXTRA, Fold};
    let from = (now - span) / step * step;
    let known = EXTRA
        .iter()
        .find(|e| e.0 == key)
        .map(|e| (e.1, e.2))
        .or(match key {
            "rx_bps" => Some(("host.net.rx_bps", Fold::Sum)),
            "tx_bps" => Some(("host.net.tx_bps", Fold::Sum)),
            _ => None,
        });
    let Some((kind, fold)) = known else {
        return Ok(None);
    };
    let mut buckets: std::collections::BTreeMap<i64, Vec<f64>> = Default::default();
    let mut add = |t: i64, v: f64| buckets.entry(t).or_default().push(v);
    let mut fold = fold;
    if source == 0 {
        let sql = if span <= crate::history::RAW_RETENTION_MS {
            "SELECT (x.ts_ms / ?2) * ?2 t, AVG(x.value) FROM samples x JOIN series s ON s.id = x.series_id
              WHERE s.kind = ?3 AND (instr(s.subject, '|') = 0 OR s.subject LIKE '%|physical')
                AND x.ts_ms >= ?1 AND x.value IS NOT NULL GROUP BY s.id, t"
        } else {
            "SELECT (r.bucket_start_ms / ?2) * ?2 t, SUM(r.sum) / SUM(r.n) FROM rollups r JOIN series s ON s.id = r.series_id
              WHERE r.bucket_s = 300 AND s.kind = ?3 AND (instr(s.subject, '|') = 0 OR s.subject LIKE '%|physical')
                AND r.bucket_start_ms >= ?1 AND r.n > 0 GROUP BY s.id, t"
        };
        let mut st = c.prepare(sql)?;
        let rows = st.query_map(rusqlite::params![from, step, kind], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })?;
        for r in rows {
            let (t, v) = r?;
            add(t, v);
        }
    } else {
        // `key` is one of the fixed names above, never free text.
        let col = match key {
            "rx_bps" | "tx_bps" => key.to_string(),
            k => format!("json_extract(extra, '$.{k}')"),
        };
        let mut st = c.prepare(&format!(
            "SELECT (ts_ms / ?2) * ?2 t, AVG({col}) FROM agent_samples
              WHERE agent_id = ?3 AND ts_ms >= ?1 AND {col} IS NOT NULL GROUP BY t"
        ))?;
        let rows = st.query_map(rusqlite::params![from, step, source], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })?;
        for r in rows {
            let (t, v) = r?;
            add(t, v);
        }
        fold = Fold::One;
    }
    let points: Vec<Value> = buckets
        .into_iter()
        .filter_map(|(t, v)| Some(json!({ "t": t, "v": fold.of(v.into_iter())? })))
        .collect();
    Ok(Some(
        json!({ "from_ms": from, "to_ms": now, "step_ms": step, "points": points }),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn readings_are_named_alike_and_missing_ones_stay_missing() {
        let d = tempfile::tempdir().unwrap();
        let mut db = crate::storage::Db::open(
            &d.path().join("s.db"),
            crate::storage::OpenMode::ReadWriteMigrate,
        )
        .unwrap();
        let c = db.connection_mut();
        c.execute_batch(
            "INSERT INTO agents(id, name, token_hash, created_ms) VALUES (4,'n',x'01',1);
             INSERT INTO agent_samples(agent_id, ts_ms, rx_bps, extra) VALUES (4, 7200000, 10, '{\"tcp_retrans_pct\":1.5}'), (4, 7230000, 30, NULL);",
        )
        .unwrap();
        let now = 7_260_000;
        let get = |k: &str, s: i64| series(c, s, k, now, 21_600_000, 60_000).unwrap();
        let n = |v: Option<Value>| v.unwrap()["points"].as_array().unwrap().clone();
        assert_eq!(
            n(get("rx_bps", 4)),
            vec![json!({"t": 7_200_000, "v": 20.0})]
        );
        assert_eq!(
            n(get("tcp_retrans_pct", 4)),
            vec![json!({"t": 7_200_000, "v": 1.5})]
        );
        assert!(n(get("conntrack_pct", 4)).is_empty(), "not zero");
        assert!(get("x') --", 4).is_none());
        assert!(n(get("tcp_retrans_pct", 0)).is_empty());
        let (v, at) = mother_now(c).unwrap();
        assert_eq!((v, at), (json!({}), None));
    }
}
