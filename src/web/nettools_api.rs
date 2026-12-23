//! `/api/v1/tools`, `/api/v1/routes` and `/api/v1/network`: the three
//! network tools, the routes the operator follows, and the gateway and link
//! of every server.

use axum::Json;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use rusqlite::{Connection, OptionalExtension};
use serde::Deserialize;
use serde_json::{Value, json};

use super::api::{AppState, err};
use crate::agents::AgentView;
use crate::capacity;
use crate::domain::UnixMillis;
use crate::linux::gateway;
use crate::nettools::{self, Tool, routes};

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

/// Why a node cannot run a tool now.
fn blocked(a: &AgentView) -> Option<&'static str> {
    if a.state != "online" {
        Some("offline")
    } else if !crate::agents::is_extended(a.version.as_deref().unwrap_or_default()) {
        Some("needs IVM 1.0.7")
    } else {
        None
    }
}

fn usable(c: &Connection, source: Option<i64>, now: UnixMillis) -> Result<(), String> {
    let Some(id) = source else { return Ok(()) };
    let l = crate::agents::list(c, now).map_err(|e| e.to_string())?;
    let a = l
        .iter()
        .find(|a| a.id == id)
        .ok_or("this node no longer exists")?;
    match blocked(a) {
        Some(w) => Err(format!("this node cannot run the test: {w}")),
        None => Ok(()),
    }
}

/// Where a tool can run.
pub async fn sources(State(st): State<AppState>, headers: HeaderMap) -> Response {
    if let Err(r) = st.require(&headers, false).await {
        return r;
    }
    match st
        .with_db(|db| crate::agents::list(db.connection(), UnixMillis::now()))
        .await
    {
        Some(Ok(l)) => {
            let mut v = vec![json!({ "id": null, "name": "Mother server", "ok": true })];
            v.extend(l.iter().map(|a| {
                let why = blocked(a);
                json!({ "id": a.id, "name": a.name, "ok": why.is_none(), "why": why })
            }));
            Json(json!({ "sources": v })).into_response()
        }
        _ => unavailable(),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NewRun {
    /// The node that measures; none: this server.
    #[serde(default)]
    source: Option<i64>,
    run: Tool,
}

/// Start one tool: exactly this measurement and nothing else.
pub async fn start(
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
    let b: NewRun = match serde_json::from_slice(&body) {
        Ok(b) => b,
        Err(_) => return bad("these settings are not valid"),
    };
    if let Err(m) = b.run.validate() {
        return bad(m);
    }
    if !nettools::admit(who.key()) {
        return (
            StatusCode::TOO_MANY_REQUESTS,
            Json(json!({ "error": "too_many", "message": "too many tests in one minute; wait a moment" })),
        )
            .into_response();
    }
    let r = st
        .with_db(move |db| -> Result<_, String> {
            let (c, now) = (db.connection(), UnixMillis::now());
            usable(c, b.source, now)?;
            let known = nettools::known_hosts(c, b.source).map_err(|e| e.to_string())?;
            let id = nettools::create(c, b.source, &b.run, None, now)?;
            Ok((id, b, known))
        })
        .await;
    match r {
        Some(Ok((id, b, known))) => {
            if b.source.is_none() {
                tokio::spawn(async move {
                    if let Some(r) = nettools::stoppable(id, nettools::run(id, b.run, known)).await
                    {
                        st.with_db(move |db| {
                            nettools::finish(db.connection(), None, r, UnixMillis::now())
                        })
                        .await;
                    }
                });
            }
            (StatusCode::ACCEPTED, Json(json!({ "id": id }))).into_response()
        }
        Some(Err(m)) => bad(m),
        None => unavailable(),
    }
}

pub async fn result(
    State(st): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> Response {
    if let Err(r) = st.require(&headers, false).await {
        return r;
    }
    match st
        .with_db(move |db| nettools::get(db.connection(), id, UnixMillis::now()))
        .await
    {
        Some(Ok(Some(v))) => Json(v).into_response(),
        Some(Ok(None)) => err(StatusCode::NOT_FOUND, "not_found"),
        _ => unavailable(),
    }
}

pub async fn cancel(
    State(st): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> Response {
    if let Err(r) = st.require(&headers, true).await {
        return r;
    }
    match st
        .with_db(move |db| nettools::cancel(db.connection(), id, UnixMillis::now()))
        .await
    {
        Some(Ok(stopped)) => Json(json!({ "stopped": stopped })).into_response(),
        _ => unavailable(),
    }
}

// ------------------------------------------------------------------ routes

pub async fn routes(State(st): State<AppState>, headers: HeaderMap) -> Response {
    if let Err(r) = st.require(&headers, false).await {
        return r;
    }
    match st.with_db(|db| routes::list(db.connection())).await {
        Some(Ok(v)) => Json(json!({ "routes": v })).into_response(),
        _ => unavailable(),
    }
}

pub async fn route_add(
    State(st): State<AppState>,
    headers: HeaderMap,
    body: axum::body::Bytes,
) -> Response {
    if let Err(r) = st.require(&headers, true).await {
        return r;
    }
    let b: routes::NewWatch = match serde_json::from_slice(&body) {
        Ok(b) => b,
        Err(_) => return bad("these settings are not valid"),
    };
    let r = st
        .with_db(move |db| {
            let (c, now) = (db.connection(), UnixMillis::now());
            usable(c, b.source, now)?;
            routes::add(c, &b, now)
        })
        .await;
    match r {
        Some(Ok(id)) => (StatusCode::CREATED, Json(json!({ "id": id }))).into_response(),
        Some(Err(m)) => bad(m),
        None => unavailable(),
    }
}

fn changed(r: Option<rusqlite::Result<bool>>) -> Response {
    match r {
        Some(Ok(true)) => Json(json!({ "ok": true })).into_response(),
        Some(Ok(false)) => err(StatusCode::NOT_FOUND, "not_found"),
        _ => unavailable(),
    }
}

/// Stop following a route; its history goes with it.
pub async fn route_delete(
    State(st): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> Response {
    if let Err(r) = st.require(&headers, true).await {
        return r;
    }
    changed(
        st.with_db(move |db| routes::remove(db.connection(), id))
            .await,
    )
}

pub async fn route_check(
    State(st): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> Response {
    if let Err(r) = st.require(&headers, true).await {
        return r;
    }
    changed(
        st.with_db(move |db| routes::soon(db.connection(), id, UnixMillis::now()))
            .await,
    )
}

// ------------------------------------------------------- gateway and link

/// The gateway as this source saw it within the last minutes.
fn gateway_of(c: &Connection, agent: Option<i64>, now: i64) -> rusqlite::Result<Option<Value>> {
    let r = match agent {
        None => gateway::latest().map(|r| (r.state, r.addr, r.ms)),
        Some(a) => c
            .query_row(
                "SELECT CAST(extra ->> 'gw_state' AS REAL), CAST(extra ->> 'gw_addr' AS REAL), CAST(extra ->> 'gw_ms' AS REAL)
                 FROM agent_samples WHERE agent_id = ?1 AND ts_ms >= ?2 ORDER BY ts_ms DESC LIMIT 1",
                [a, now - 150_000],
                |r| Ok((r.get::<_, Option<f64>>(0)?, r.get::<_, Option<f64>>(1)?, r.get(2)?)),
            )
            .optional()?
            .and_then(|(s, a, ms)| {
                let addr = a.map(|a| std::net::Ipv4Addr::from(a as u32));
                Some((gateway::State::of(s?), addr, ms))
            }),
    };
    Ok(r.map(|(s, addr, ms)| json!({ "state": s.as_str(), "address": addr, "ms": ms })))
}

pub async fn network(State(st): State<AppState>, headers: HeaderMap) -> Response {
    if let Err(r) = st.require(&headers, false).await {
        return r;
    }
    let r = st
        .with_db(|db| -> Result<Value, crate::agents::AgentError> {
            let (c, now) = (db.connection(), UnixMillis::now());
            let mut all = vec![(None, "Mother server".to_string())];
            all.extend(
                crate::agents::list(c, now)?
                    .into_iter()
                    .map(|a| (Some(a.id), a.name)),
            );
            let v = all
                .into_iter()
                .map(|(id, name)| {
                    Ok(json!({
                        "id": id,
                        "name": name,
                        "gateway": gateway_of(c, id, now.0)?,
                        "link": capacity::current(c, id, now.0)?,
                    }))
                })
                .collect::<rusqlite::Result<Vec<_>>>()?;
            Ok(json!({ "sources": v }))
        })
        .await;
    match r {
        Some(Ok(v)) => Json(v).into_response(),
        _ => unavailable(),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Link {
    #[serde(default)]
    source: Option<i64>,
    /// None: not known, or as the network card reports it.
    mbps: Option<f64>,
}

/// The link speed the operator knows, for example from the provider.
pub async fn link(
    State(st): State<AppState>,
    headers: HeaderMap,
    body: axum::body::Bytes,
) -> Response {
    if let Err(r) = st.require(&headers, true).await {
        return r;
    }
    let b: Link = match serde_json::from_slice(&body) {
        Ok(b) => b,
        Err(_) => return bad("enter the link speed in Mbps"),
    };
    if b.mbps
        .is_some_and(|v| !(1.0..=capacity::MAX_MBPS).contains(&v))
    {
        return bad("the link speed must be between 1 and 400000 Mbps");
    }
    let r = st
        .with_db(move |db| -> Result<bool, String> {
            let c = db.connection();
            if let Some(id) = b.source {
                let l = crate::agents::list(c, UnixMillis::now()).map_err(|e| e.to_string())?;
                if !l.iter().any(|a| a.id == id) {
                    return Ok(false);
                }
            }
            capacity::enter(c, b.source, b.mbps).map_err(|e| e.to_string())?;
            Ok(true)
        })
        .await;
    changed(r.map(|r| r.map_err(|_| rusqlite::Error::InvalidQuery)))
}
