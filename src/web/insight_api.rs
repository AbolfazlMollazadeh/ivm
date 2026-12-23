//! `/api/v1/diagnose` and monitor quality.

use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use serde::Deserialize;
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};

use super::api::{AppState, err};
use crate::agents::AgentView;
use crate::diagnose::{self, Kind, New, Report, tools};
use crate::domain::UnixMillis;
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
                        || (t.protocol.in_first_release() && t.options.is_empty())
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
/// the layer that fails and the likely cause.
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

// --------------------------------------------------------------- diagnose

#[derive(Deserialize)]
pub struct Subject {
    kind: Kind,
    subject: String,
}

/// The newest diagnoses of one monitor, configuration or node.
pub async fn diagnoses(
    State(st): State<AppState>,
    headers: HeaderMap,
    Query(q): Query<Subject>,
) -> Response {
    if let Err(r) = st.require(&headers, false).await {
        return r;
    }
    match st
        .with_db(move |db| {
            diagnose::list(
                db.connection(),
                q.kind.as_str(),
                &q.subject,
                UnixMillis::now(),
            )
        })
        .await
    {
        Some(Ok(v)) => Json(json!({ "diagnoses": v })).into_response(),
        _ => unavailable(),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NewDiagnosis {
    kind: Kind,
    /// Number of the monitor or node, or the configuration's identity.
    subject: String,
    #[serde(default)]
    family: Option<String>,
}

type Work = std::pin::Pin<Box<dyn Future<Output = Report> + Send>>;

/// What this server has to measure; `None` when a node does it.
fn prepare(
    c: &rusqlite::Connection,
    shared: &Arc<Mutex<crate::storage::Db>>,
    key: Option<Arc<crate::secrets::MasterKey>>,
    b: &NewDiagnosis,
    now: UnixMillis,
) -> Result<(i64, Option<Work>), String> {
    let number = || b.subject.parse::<i64>().map_err(|_| "unknown number");
    let mut new = New {
        kind: b.kind,
        subject: &b.subject,
        agent: None,
        target: None,
        family: "v4",
        trouble: None,
        tool: None,
    };
    let work: Option<Work> = match b.kind {
        Kind::Monitor => {
            let id = number()?;
            let t = targets::list(c)
                .map_err(|e| e.to_string())?
                .into_iter()
                .find(|t| t.id == id)
                .ok_or("this monitor no longer exists")?;
            let agents = crate::agents::list(c, now).map_err(|e| e.to_string())?;
            if let Some(a) = t.agent_id.and_then(|a| agents.iter().find(|x| x.id == a)) {
                if !crate::agents::is_extended(a.version.as_deref().unwrap_or_default()) {
                    return Err("update IVM on this node first; its release cannot diagnose".into());
                }
                if a.state != "online" {
                    return Err(
                        "the node of this monitor is offline; diagnose the node instead".into(),
                    );
                }
            }
            let (all, _) = assess(c, &t, &agents, false, now.0).map_err(|e| e.to_string())?;
            // The family that is in trouble, unless one was named.
            let (f, q) = all
                .iter()
                .find(|x| match &b.family {
                    Some(f) => f == x.0,
                    None => matches!(x.1.state, Q::Failed | Q::Degraded),
                })
                .or(all.first())
                .ok_or("this monitor uses no address family")?;
            let trouble = ["loss", "latency"].into_iter().find(|w| q.why.contains(w));
            new.agent = t.agent_id;
            new.target = Some(id);
            new.family = f;
            new.trouble = trouble;
            t.agent_id.is_none().then(|| {
                let spec = t.spec();
                let fam = if *f == "v6" {
                    crate::probes::Family::V6
                } else {
                    crate::probes::Family::V4
                };
                let both = t.families.list().len() > 1;
                Box::pin(async move { diagnose::monitor(&spec, fam, both, trouble).await }) as Work
            })
        }
        Kind::Node => {
            let s = diagnose::node::subject(c, number()?, now)?;
            Some(Box::pin(diagnose::node::diagnose(s)))
        }
        Kind::Tool => return Err("a tool has its own address: /api/v1/tools".into()),
        Kind::Config => {
            let key = key.ok_or("the key of this server is not available")?;
            let known = crate::subs::configs(c, None, false)
                .map_err(|e| e.to_string())?
                .iter()
                .any(|r| r.id == b.subject);
            if !known {
                return Err("this configuration no longer exists".into());
            }
            Some(Box::pin(diagnose::config::run(
                shared.clone(),
                key,
                b.subject.clone(),
            )))
        }
    };
    Ok((diagnose::create(c, &new, now)?, work))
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
    let (shared, key) = (st.db_arc(), st.secret_key());
    let r = st
        .with_db(move |db| prepare(db.connection(), &shared, key, &b, UnixMillis::now()))
        .await;
    match r {
        Some(Ok((id, work))) => {
            if let Some(work) = work {
                let st = st.clone();
                run_here(st, id, diagnose::limited(id, work));
            }
            (StatusCode::ACCEPTED, Json(json!({ "id": id }))).into_response()
        }
        Some(Err(m)) => bad(m),
        None => unavailable(),
    }
}

/// Run it in the background and store the result, unless it is stopped.
fn run_here(
    st: AppState,
    id: i64,
    work: impl Future<Output = diagnose::TaskResult> + Send + 'static,
) {
    tokio::spawn(async move {
        if let Some(r) = diagnose::stoppable(id, work).await {
            st.with_db(move |db| diagnose::finish(db.connection(), None, r, UnixMillis::now()))
                .await;
        }
    });
}

// ------------------------------------------------------------------- tools

/// Where a tool can run and which DNS servers it may ask.
pub async fn tool_sources(State(st): State<AppState>, headers: HeaderMap) -> Response {
    if let Err(r) = st.require(&headers, false).await {
        return r;
    }
    let icmp = crate::probes::trace::kind(std::net::Ipv4Addr::LOCALHOST.into())
        == crate::probes::trace::Kind::Icmp;
    match st
        .with_db(|db| crate::agents::list(db.connection(), UnixMillis::now()))
        .await
    {
        Some(Ok(l)) => {
            let mut v =
                vec![json!({ "id": null, "name": "Mother server", "ok": true, "icmp": icmp })];
            v.extend(l.iter().map(|a| {
                let why = tool_block(a);
                json!({ "id": a.id, "name": a.name, "ok": why.is_none(), "why": why })
            }));
            let r: Vec<_> = tools::RESOLVERS
                .iter()
                .map(|r| json!({ "name": r.0, "ip": r.1 }))
                .collect();
            Json(json!({ "sources": v, "resolvers": r })).into_response()
        }
        _ => unavailable(),
    }
}

/// Why a node cannot run a tool now.
fn tool_block(a: &AgentView) -> Option<&'static str> {
    if a.state != "online" {
        Some("offline")
    } else if !crate::agents::is_extended(a.version.as_deref().unwrap_or_default()) {
        Some("needs IVM 1.0.7")
    } else {
        None
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NewTool {
    /// The node that measures; none: this server.
    #[serde(default)]
    source: Option<i64>,
    run: tools::Tool,
}

/// Start one tool: exactly this measurement and nothing else.
pub async fn tool_start(
    State(st): State<AppState>,
    headers: HeaderMap,
    body: axum::body::Bytes,
) -> Response {
    let who = match st.require(&headers, true).await {
        Ok(i) => i,
        Err(r) => return r,
    };
    if body.len() > 4096 {
        return err(StatusCode::PAYLOAD_TOO_LARGE, "too_large");
    }
    let b: NewTool = match serde_json::from_slice(&body) {
        Ok(b) => b,
        Err(_) => return bad("these settings are not valid"),
    };
    if let Err(m) = b.run.validate() {
        return bad(m);
    }
    if !tools::admit(who.key()) {
        return (
            StatusCode::TOO_MANY_REQUESTS,
            Json(json!({ "error": "too_many", "message": "too many tests in one minute; wait a moment" })),
        )
            .into_response();
    }
    let r = st
        .with_db(move |db| -> Result<_, String> {
            let (c, now) = (db.connection(), UnixMillis::now());
            if let Some(id) = b.source {
                let l = crate::agents::list(c, now).map_err(|e| e.to_string())?;
                let a = l
                    .iter()
                    .find(|a| a.id == id)
                    .ok_or("this node no longer exists")?;
                if let Some(w) = tool_block(a) {
                    return Err(format!("this node cannot run the test: {w}"));
                }
            }
            let known: Vec<String> = targets::list(c)
                .map_err(|e| e.to_string())?
                .into_iter()
                .filter(|t| t.enabled && t.agent_id == b.source)
                .map(|t| t.host)
                .collect();
            if b.run
                .resolver
                .is_some_and(|r| !tools::resolver_ok(r, &known))
            {
                return Err(
                    "this DNS server is not on the list; add a DNS monitor that uses it first"
                        .into(),
                );
            }
            let new = New {
                kind: Kind::Tool,
                subject: &b.run.subject(),
                agent: b.source,
                target: None,
                family: b.run.family.map_or("auto", crate::probes::Family::as_str),
                trouble: None,
                tool: Some(&b.run),
            };
            let id = diagnose::create(c, &new, now)?;
            Ok((id, b, known))
        })
        .await;
    match r {
        Some(Ok((id, b, known))) => {
            if b.source.is_none() {
                run_here(st, id, diagnose::tool(id, b.run, known));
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
        Some(Ok(stopped)) => Json(json!({ "stopped": stopped })).into_response(),
        _ => unavailable(),
    }
}

/// One page of earlier diagnoses and tests.
pub async fn runs(
    State(st): State<AppState>,
    headers: HeaderMap,
    Query(f): Query<diagnose::Filter>,
) -> Response {
    if let Err(r) = st.require(&headers, false).await {
        return r;
    }
    match st
        .with_db(move |db| diagnose::runs(db.connection(), &f, UnixMillis::now()))
        .await
    {
        Some(Ok((v, more))) => Json(json!({ "runs": v, "more": more })).into_response(),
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
