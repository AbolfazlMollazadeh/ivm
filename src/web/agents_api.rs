//! Server nodes: the operator's `/api/v1/agents` (session + CSRF) and the
//! agents' own `/agent/v1/*` endpoints (one-time pairing code, then a bearer
//! token). Agents only ever call the Mother; nothing here connects to them.

use axum::Json;
use axum::extract::{Extension, Path, Query, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use serde::Deserialize;
use serde_json::json;

use super::Peer;
use super::api::{AppState, err};
use crate::agents::{self, AgentError, Heartbeat, JoinRequest};
use crate::domain::UnixMillis;

const MAX_HEARTBEAT_BODY: usize = 256 * 1024;

fn agent_err(e: AgentError) -> Response {
    match e {
        AgentError::Invalid(m) => (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "invalid", "message": m })),
        )
            .into_response(),
        _ => err(StatusCode::SERVICE_UNAVAILABLE, "unavailable"),
    }
}

/// What a node needs to trust this Mother, read from the certificate chain
/// presented right now. Files and configuration may already describe another
/// certificate: issuing one replaces it in the running service, and a command
/// that pins the previous CA can never pair (`cert_untrusted`).
fn trust(st: &AppState) -> Option<(Vec<rustls::pki_types::CertificateDer<'static>>, Trust)> {
    let cert = st.cert()?;
    let chain = cert.chain();
    let s = cert.summary();
    let now = UnixMillis::now().0;
    let t = if now < s.not_before_ms || now >= s.not_after_ms {
        Trust::Invalid
    } else {
        match crate::tls::pin_for(&chain, &st.cfg().web.public_host) {
            Some(p) => Trust::Pin(p),
            None => Trust::Public,
        }
    };
    Some((chain, t))
}

enum Trust {
    /// The system roots of the node apply.
    Public,
    /// Trust exactly this certificate (SHA-256).
    Pin(String),
    /// Expired or not valid yet: no node can connect.
    Invalid,
}

// ---------------------------------------------------------------- operator

pub async fn list(State(st): State<AppState>, headers: HeaderMap) -> Response {
    if let Err(r) = st.require(&headers, false).await {
        return r;
    }
    match st
        .with_db(|db| {
            let now = UnixMillis::now();
            let c = db.connection();
            Ok((agents::list(c, now)?, agents::pending(c, now)?))
        })
        .await
    {
        Some(Ok((v, pending))) => Json(json!({
            "agents": v,
            "pending": pending,
            "heartbeat_s": agents::HEARTBEAT_S,
            "offline_after_ms": agents::OFFLINE_AFTER_MS,
        }))
        .into_response(),
        Some(Err(e)) => agent_err(e),
        None => err(StatusCode::SERVICE_UNAVAILABLE, "unavailable"),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PairBody {
    name: String,
    /// "Generate new command": withdraw this pairing in the same step.
    #[serde(default)]
    replaces: Option<i64>,
    /// Reconnect this existing node instead of adding one.
    #[serde(default)]
    node: Option<i64>,
}

pub async fn pair(
    State(st): State<AppState>,
    headers: HeaderMap,
    Json(b): Json<PairBody>,
) -> Response {
    if let Err(r) = st.require(&headers, true).await {
        return r;
    }
    let st2 = st.clone();
    let fp = match tokio::task::spawn_blocking(move || trust(&st2).map(|(_, t)| t)).await {
        Ok(Some(Trust::Pin(fp))) => Some(fp),
        Ok(Some(Trust::Public)) => None,
        Ok(Some(Trust::Invalid)) => {
            return agent_err(AgentError::Invalid(
                "The certificate of this server is not valid now, so no node could connect. On this server run: sudo ivm tls check",
            ));
        }
        _ => return err(StatusCode::SERVICE_UNAVAILABLE, "unavailable"),
    };
    let name = b.name;
    let r = st
        .with_db(move |db| {
            agents::create_pairing(
                db.connection_mut(),
                &name,
                b.replaces,
                b.node,
                UnixMillis::now(),
            )
        })
        .await;
    let new = match r {
        Some(Ok(x)) => x,
        Some(Err(e)) => return agent_err(e),
        None => return err(StatusCode::SERVICE_UNAVAILABLE, "unavailable"),
    };
    let w = &st.cfg().web;
    let server = format!("{}{}", w.origin(), w.base_prefix());
    let join = match &fp {
        Some(fp) => format!("sudo ivm node join --server '{server}' --ca-sha256 {fp}"),
        None => format!("sudo ivm node join --server '{server}'"),
    };
    let restricted = !w.allowed_sources.iter().any(|n| n.prefix_len() == 0);
    Json(json!({
        "id": new.id,
        "code": new.code,
        "expires_ms": new.expires_ms,
        "install": "bash <(curl -fsSL https://raw.githubusercontent.com/AbolfazlMollazadeh/ivm/main/install.sh) --node",
        "join": join,
        "pinned": fp.is_some(),
        "restricted": restricted,
    }))
    .into_response()
}

/// Progress of one pairing: waiting, joined (with the node's id) or gone
/// (withdrawn, replaced or expired).
pub async fn pair_state(
    State(st): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> Response {
    if let Err(r) = st.require(&headers, false).await {
        return r;
    }
    if let Some((agent, at)) = agents::joined(id) {
        return Json(json!({ "state": "joined", "agent_id": agent, "joined_ms": at }))
            .into_response();
    }
    match st
        .with_db(|db| agents::pending(db.connection(), UnixMillis::now()))
        .await
    {
        Some(Ok(v)) => Json(match v.iter().find(|p| p.id == id) {
            Some(p) => json!({ "state": "waiting", "expires_ms": p.expires_ms }),
            None => json!({ "state": "gone" }),
        })
        .into_response(),
        Some(Err(e)) => agent_err(e),
        None => err(StatusCode::SERVICE_UNAVAILABLE, "unavailable"),
    }
}

/// Withdraw a pending pairing: its command stops working at once.
pub async fn pair_withdraw(
    State(st): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> Response {
    if let Err(r) = st.require(&headers, true).await {
        return r;
    }
    match st
        .with_db(move |db| agents::withdraw(db.connection(), id, UnixMillis::now()))
        .await
    {
        Some(Ok(true)) => Json(json!({ "ok": true })).into_response(),
        Some(Ok(false)) => err(StatusCode::NOT_FOUND, "not_found"),
        Some(Err(e)) => agent_err(e),
        None => err(StatusCode::SERVICE_UNAVAILABLE, "unavailable"),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RenameBody {
    name: String,
}

pub async fn rename(
    State(st): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Json(b): Json<RenameBody>,
) -> Response {
    if let Err(r) = st.require(&headers, true).await {
        return r;
    }
    match st
        .with_db(move |db| agents::rename(db.connection(), id, &b.name))
        .await
    {
        Some(Ok(true)) => Json(json!({ "ok": true })).into_response(),
        Some(Ok(false)) => err(StatusCode::NOT_FOUND, "not_found"),
        Some(Err(e)) => agent_err(e),
        None => err(StatusCode::SERVICE_UNAVAILABLE, "unavailable"),
    }
}

pub async fn remove(
    State(st): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> Response {
    if let Err(r) = st.require(&headers, true).await {
        return r;
    }
    match st
        .with_db(move |db| agents::remove(db.connection(), id, UnixMillis::now()))
        .await
    {
        Some(Ok(true)) => Json(json!({ "ok": true })).into_response(),
        Some(Ok(false)) => err(StatusCode::NOT_FOUND, "not_found"),
        Some(Err(e)) => agent_err(e),
        None => err(StatusCode::SERVICE_UNAVAILABLE, "unavailable"),
    }
}

#[derive(Deserialize)]
pub struct RangeQ {
    range: Option<String>,
}

pub async fn history(
    State(st): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Query(q): Query<RangeQ>,
) -> Response {
    if let Err(r) = st.require(&headers, false).await {
        return r;
    }
    let range = q.range.unwrap_or_else(|| "24h".into());
    let Some((span, step)) = super::monitor::traffic_window(&range) else {
        return err(StatusCode::BAD_REQUEST, "bad_range");
    };
    let now = UnixMillis::now().0;
    match st
        .with_db(move |db| {
            let c = db.connection();
            Ok((
                agents::history(c, id, now - span, now)?,
                agents::gaps(c, id, now - span, UnixMillis(now))?,
            ))
        })
        .await
    {
        Some(Ok((points, gaps))) => Json(json!({
            "gaps": gaps,
            "range": range, "from_ms": now - span, "to_ms": now, "step_ms": step,
            "expected_ms": agents::HEARTBEAT_S * 1000, "points": points,
            "offline_after_ms": agents::OFFLINE_AFTER_MS,
        }))
        .into_response(),
        Some(Err(e)) => agent_err(e),
        None => err(StatusCode::SERVICE_UNAVAILABLE, "unavailable"),
    }
}

// ---------------------------------------------------------------- agents

/// The certificate (public) an agent pins, when the chain is not publicly
/// trusted.
pub async fn ca(State(st): State<AppState>) -> Response {
    let r = tokio::task::spawn_blocking(move || trust(&st)).await;
    match r {
        Ok(Some((chain, Trust::Pin(_)))) if !chain.is_empty() => (
            [(header::CONTENT_TYPE, "application/x-pem-file")],
            crate::pem::encode_cert(chain[chain.len() - 1].as_ref()),
        )
            .into_response(),
        _ => err(StatusCode::NOT_FOUND, "not_found"),
    }
}

/// Use a one-time pairing code. Attempts share the sign-in rate limit of the
/// source address, so codes cannot be guessed faster than access codes.
pub async fn join(
    State(st): State<AppState>,
    Extension(Peer(peer)): Extension<Peer>,
    body: axum::body::Bytes,
) -> Response {
    let source = crate::auth::source_key(peer.ip());
    let limits = st.limits();
    let src2 = source.clone();
    let adm = st
        .with_db(move |db| {
            crate::auth::reserve(db.connection_mut(), &src2, UnixMillis::now(), &limits)
        })
        .await;
    let id = match adm {
        Some(Ok(crate::auth::Admission::Reserved(id))) => id,
        Some(Ok(crate::auth::Admission::Limited { retry_after })) => {
            return (
                StatusCode::TOO_MANY_REQUESTS,
                Json(json!({ "error": "rate_limited", "retry_after_seconds": retry_after.as_secs().max(1) })),
            )
                .into_response();
        }
        _ => return err(StatusCode::SERVICE_UNAVAILABLE, "unavailable"),
    };
    let finish = |st: &AppState, end: crate::auth::AttemptEnd| {
        let st = st.clone();
        async move {
            let _ = st
                .with_db(move |db| crate::auth::finish(db.connection(), id, end))
                .await;
        }
    };
    let Ok(req) = serde_json::from_slice::<JoinRequest>(&body) else {
        finish(&st, crate::auth::AttemptEnd::Malformed).await;
        return err(StatusCode::BAD_REQUEST, "invalid_request");
    };
    let addr = peer.ip().to_canonical().to_string();
    let r = st
        .with_db(move |db| agents::join(db.connection_mut(), &req, &addr, UnixMillis::now()))
        .await;
    match r {
        Some(Ok(Some(reply))) => {
            finish(&st, crate::auth::AttemptEnd::Succeeded).await;
            tracing::info!(agent = reply.id, "server node paired");
            Json(reply).into_response()
        }
        Some(Ok(None)) => {
            finish(&st, crate::auth::AttemptEnd::Failed).await;
            tracing::info!(source = %source, "server node pairing rejected");
            err(StatusCode::UNAUTHORIZED, "invalid_code")
        }
        _ => err(StatusCode::SERVICE_UNAVAILABLE, "unavailable"),
    }
}

fn bearer(h: &HeaderMap) -> Option<String> {
    h.get(header::AUTHORIZATION)?
        .to_str()
        .ok()?
        .strip_prefix("Bearer ")
        .map(|t| t.trim().to_string())
}

pub async fn heartbeat(
    State(st): State<AppState>,
    Extension(Peer(peer)): Extension<Peer>,
    headers: HeaderMap,
    body: axum::body::Bytes,
) -> Response {
    let Some(token) = bearer(&headers) else {
        return err(StatusCode::UNAUTHORIZED, "unauthenticated");
    };
    if body.len() > MAX_HEARTBEAT_BODY {
        return err(StatusCode::PAYLOAD_TOO_LARGE, "too_large");
    }
    let Ok(hb) = serde_json::from_slice::<Heartbeat>(&body) else {
        return err(StatusCode::BAD_REQUEST, "invalid_request");
    };
    let addr = peer.ip().to_canonical().to_string();
    let defaults = st.cfg().collection.default_monitors;
    let r = st
        .with_db(
            move |db| -> Result<Option<agents::HeartbeatReply>, AgentError> {
                let Some(id) = agents::authenticate(db.connection(), &token)? else {
                    return Ok(None);
                };
                let now = UnixMillis::now();
                agents::heartbeat(db.connection_mut(), id, &hb, &addr, now)?;
                if defaults
                    && let Err(e) =
                        crate::targets::defaults::seed(db.connection_mut(), Some(id), now)
                {
                    tracing::warn!(agent = id, error = %e, "standard monitors not added");
                }
                Ok(Some(agents::HeartbeatReply {
                    interval_s: agents::next_report_s(db.connection(), id, now)?,
                    checks: agents::assignments(db.connection(), id)?,
                    features: vec![agents::EXTENDED.into()],
                    tasks: crate::nettools::open_tasks(db.connection(), id, now)?,
                    run_now: agents::take_run_now(id),
                }))
            },
        )
        .await;
    match r {
        Some(Ok(Some(reply))) => Json(reply).into_response(),
        Some(Ok(None)) => err(StatusCode::UNAUTHORIZED, "revoked"),
        Some(Err(e)) => agent_err(e),
        None => err(StatusCode::SERVICE_UNAVAILABLE, "unavailable"),
    }
}

// ------------------------------------------------------------------ GeoIP

#[derive(Deserialize)]
pub struct GeoipBody {
    auto_update: Option<bool>,
    resolve_hostnames: Option<bool>,
}

fn geoip_state(auto: bool) -> serde_json::Value {
    let st = crate::geoip::update::status();
    let version = crate::geoip::version();
    json!({
        "version": version,
        "source": if version == crate::geoip::EMBEDDED_VERSION { "embedded" } else { "updated" },
        "package": crate::geoip::update::PACKAGE,
        "auto_update": auto,
        "resolve_hostnames": crate::geoip::resolve_hostnames(),
        "last_check_ms": st.last_check_ms,
        "last_result": st.last_result,
        "last_error": st.last_error,
        "running": st.running,
    })
}

/// GeoIP table version, update status and the two privacy switches.
pub async fn geoip(State(st): State<AppState>, headers: HeaderMap) -> Response {
    if let Err(r) = st.require(&headers, false).await {
        return r;
    }
    let auto = st
        .with_db(|db| crate::settings::get::<bool>(db.connection(), crate::jobs::GEOIP_AUTO_UPDATE))
        .await;
    match auto {
        Some(Ok(a)) => Json(geoip_state(a.unwrap_or(true))).into_response(),
        _ => err(StatusCode::SERVICE_UNAVAILABLE, "unavailable"),
    }
}

pub async fn geoip_set(
    State(st): State<AppState>,
    headers: HeaderMap,
    Json(b): Json<GeoipBody>,
) -> Response {
    if let Err(r) = st.require(&headers, true).await {
        return r;
    }
    let r = st
        .with_db(move |db| {
            let c = db.connection();
            if let Some(v) = b.auto_update {
                crate::settings::put(c, crate::jobs::GEOIP_AUTO_UPDATE, &v)?;
            }
            if let Some(v) = b.resolve_hostnames {
                crate::settings::put(c, crate::jobs::GEOIP_RESOLVE, &v)?;
                crate::geoip::set_resolve_hostnames(v);
            }
            crate::settings::get::<bool>(c, crate::jobs::GEOIP_AUTO_UPDATE)
        })
        .await;
    match r {
        Some(Ok(a)) => Json(geoip_state(a.unwrap_or(true))).into_response(),
        _ => err(StatusCode::SERVICE_UNAVAILABLE, "unavailable"),
    }
}

/// "Check now": one verified update check in the background.
pub async fn geoip_check(State(st): State<AppState>, headers: HeaderMap) -> Response {
    if let Err(r) = st.require(&headers, true).await {
        return r;
    }
    if crate::geoip::update::status().running {
        return (
            StatusCode::ACCEPTED,
            Json(json!({ "queued": false, "running": true })),
        )
            .into_response();
    }
    let dir = st.cfg().paths.state_dir.clone();
    tokio::spawn(async move { crate::geoip::update::run_and_record(&dir).await });
    (StatusCode::ACCEPTED, Json(json!({ "queued": true }))).into_response()
}
