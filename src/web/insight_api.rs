//! `/api/v1/diagnostics`, `/api/v1/provision` and monitor quality.

use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use serde::Deserialize;
use serde_json::{Value, json};

use super::api::{AppState, err};
use crate::agents::AgentView;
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
