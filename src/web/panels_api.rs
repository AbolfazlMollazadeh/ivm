//! `/api/v1/panels`: one-screen Test & Connect (P01), list without secrets,
//! enable/disable and local removal.

use axum::Json;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use serde::Deserialize;
use serde_json::json;

use super::api::{AppState, err};
use crate::domain::UnixMillis;
use crate::panels::{self, Credentials, NewPanel, PanelError, PanelKind, Session};
use crate::redact::SecretString;

#[derive(Deserialize)]
pub struct Proposal {
    kind: String,
    name: String,
    url: String,
    auth: String,
    #[serde(default)]
    username: Option<String>,
    #[serde(default)]
    password: Option<String>,
    #[serde(default)]
    token: Option<String>,
    #[serde(default)]
    ca_pem: Option<String>,
    #[serde(default)]
    interval_s: Option<u32>,
    /// Generic adapter mapping (JSON text).
    #[serde(default)]
    spec: Option<String>,
    /// Explicit operator intent to store the verified connection.
    #[serde(default)]
    approve: bool,
}

impl Proposal {
    fn into_new(self) -> Result<(NewPanel, bool), PanelError> {
        let kind = PanelKind::parse(&self.kind)
            .ok_or_else(|| PanelError::InvalidUrl("choose a supported panel type".into()))?;
        let creds = match self.auth.as_str() {
            "password" => Credentials::Password {
                username: self.username.unwrap_or_default().trim().to_string(),
                password: SecretString::new(self.password.unwrap_or_default()),
            },
            "token" => Credentials::Token(SecretString::new(self.token.unwrap_or_default().trim())),
            _ => return Err(PanelError::InvalidUrl("choose a sign-in method".into())),
        };
        Ok((
            NewPanel {
                kind,
                name: self.name,
                url: self.url,
                ca_pem: self.ca_pem.filter(|p| !p.trim().is_empty()),
                interval_s: self.interval_s.unwrap_or(300),
                creds,
                spec: self.spec.filter(|s| !s.trim().is_empty()),
            },
            self.approve,
        ))
    }
}

fn failure(status: StatusCode, e: &PanelError, ops: &[panels::http::OpRecord]) -> Response {
    (
        status,
        Json(json!({
            "ok": false,
            "error": {
                "kind": e.kind(),
                "message": crate::redact::redact(&e.to_string()),
                "action": e.action(),
            },
            "operations": ops,
        })),
    )
        .into_response()
}

/// Validate the destination and certificate, sign in, read once.
async fn probe(
    np: &NewPanel,
    approved: &[ipnet::IpNet],
) -> Result<(panels::http::Origin, panels::ReadOutcome), Response> {
    let origin = np
        .validate()
        .map_err(|e| failure(StatusCode::BAD_REQUEST, &e, &[]))?;
    let mut session = Session::default();
    let spec = np
        .spec()
        .map_err(|e| failure(StatusCode::BAD_REQUEST, &e, &[]))?;
    let out = panels::read(
        np.kind,
        &origin,
        np.ca_pem.as_deref(),
        &np.creds,
        &mut session,
        spec.as_ref(),
        approved,
    )
    .await;
    Ok((origin, out))
}

pub async fn test(
    State(st): State<AppState>,
    headers: HeaderMap,
    body: axum::body::Bytes,
) -> Response {
    if let Err(r) = st.require(&headers, true).await {
        return r;
    }
    let (np, _) = match serde_json::from_slice::<Proposal>(&body).map_err(|e| e.to_string()) {
        Ok(p) => match p.into_new() {
            Ok(x) => x,
            Err(e) => return failure(StatusCode::BAD_REQUEST, &e, &[]),
        },
        Err(m) => return failure(StatusCode::BAD_REQUEST, &PanelError::InvalidUrl(m), &[]),
    };
    let approved = st
        .with_db(|db| crate::subs::env_from(db.connection()).allow_private)
        .await
        .unwrap_or_default();
    let (origin, out) = match probe(&np, &approved).await {
        Ok(x) => x,
        Err(r) => return r,
    };
    match &out.result {
        Ok(snap) => Json(json!({
            "ok": true,
            "kind": np.kind.as_str(),
            "kind_label": np.kind.label(),
            "address": origin.display_masked(),
            "preview": snap,
            "operations": out.ops,
            "latency_ms": out.latency_ms,
        }))
        .into_response(),
        Err(e) => failure(StatusCode::UNPROCESSABLE_ENTITY, e, &out.ops),
    }
}

pub async fn create(
    State(st): State<AppState>,
    headers: HeaderMap,
    body: axum::body::Bytes,
) -> Response {
    if let Err(r) = st.require(&headers, true).await {
        return r;
    }
    let Some(key) = st.secret_key() else {
        return err(StatusCode::SERVICE_UNAVAILABLE, "unavailable");
    };
    let (np, approve) = match serde_json::from_slice::<Proposal>(&body).map_err(|e| e.to_string()) {
        Ok(p) => match p.into_new() {
            Ok(x) => x,
            Err(e) => return failure(StatusCode::BAD_REQUEST, &e, &[]),
        },
        Err(m) => return failure(StatusCode::BAD_REQUEST, &PanelError::InvalidUrl(m), &[]),
    };
    if !approve {
        return err(StatusCode::BAD_REQUEST, "approval_required");
    }
    // Save only after a successful validation in this same request.
    let approved = st
        .with_db(|db| crate::subs::env_from(db.connection()).allow_private)
        .await
        .unwrap_or_default();
    let (origin, out) = match probe(&np, &approved).await {
        Ok(x) => x,
        Err(r) => return r,
    };
    let snap = match out.result {
        Ok(s) => s,
        Err(e) => return failure(StatusCode::UNPROCESSABLE_ENTITY, &e, &out.ops),
    };
    let version = snap.version.clone();
    let ops = out.ops.clone();
    let latency = out.latency_ms;
    let r = st
        .with_db(move |db| {
            let id = panels::add(
                db,
                &key,
                &np,
                &origin,
                version.as_deref(),
                UnixMillis::now(),
            )?;
            let first = panels::ReadOutcome {
                result: Ok(snap),
                ops,
                latency_ms: latency,
            };
            panels::record(db.connection(), id, UnixMillis::now(), &first)?;
            Ok::<_, panels::StoreError>(id)
        })
        .await;
    match r {
        Some(Ok(id)) => (StatusCode::CREATED, Json(json!({ "id": id }))).into_response(),
        Some(Err(panels::StoreError::Duplicate(n))) => (
            StatusCode::CONFLICT,
            Json(json!({ "error": "duplicate", "message": format!("a panel named {n:?} already exists") })),
        )
            .into_response(),
        _ => err(StatusCode::SERVICE_UNAVAILABLE, "unavailable"),
    }
}

/// Freshness of one panel, from its reads and interval.
fn state_of(
    p: &panels::Panel,
    last_ok: Option<i64>,
    latest: Option<&panels::StoredRead>,
    now: i64,
) -> &'static str {
    if !p.enabled {
        return "disabled";
    }
    match (latest, last_ok) {
        (None, _) => "pending",
        (Some(r), Some(t)) if r.ok && now - t <= i64::from(p.interval_s) * 3000 + 30_000 => "ok",
        (Some(_), Some(_)) => "stale",
        (Some(_), None) => "failed",
    }
}

pub(crate) fn summaries(
    conn: &rusqlite::Connection,
    now: i64,
) -> rusqlite::Result<Vec<serde_json::Value>> {
    let mut out = Vec::new();
    for p in panels::list(conn)? {
        let good = panels::last_good(conn, p.id)?;
        let recent = panels::recent_reads(conn, p.id, 18)?;
        let latest = recent.last();
        let state = state_of(&p, good.as_ref().map(|g| g.0), latest, now);
        let last_error = latest.filter(|r| !r.ok).map(|r| {
            let action = match r.error_kind.as_deref() {
                Some("bad_credentials") => PanelError::BadCredentials.action(),
                Some("session_expired") => PanelError::SessionExpired.action(),
                Some("insufficient_scope") => PanelError::Forbidden(String::new()).action(),
                Some("certificate") => PanelError::Certificate(String::new()).action(),
                Some("throttled") => PanelError::Throttled.action(),
                Some("schema_drift") | Some("unsupported_version") => {
                    PanelError::Unsupported(String::new()).action()
                }
                Some("redirect") => PanelError::Redirect.action(),
                _ => PanelError::Timeout.action(),
            };
            json!({ "kind": r.error_kind, "message": r.detail, "action": action, "at": r.ts_ms })
        });
        out.push(json!({
            "panel": p,
            "kind_label": p.kind.label(),
            "state": state,
            "last_ok_ms": good.as_ref().map(|g| g.0),
            "snapshot": good.map(|g| g.1),
            "last_error": last_error,
            "recent": recent,
        }));
    }
    Ok(out)
}

pub async fn list(State(st): State<AppState>, headers: HeaderMap) -> Response {
    if let Err(r) = st.require(&headers, false).await {
        return r;
    }
    let now = UnixMillis::now().0;
    let r = st.with_db(move |db| summaries(db.connection(), now)).await;
    let catalog: Vec<_> = panels::CATALOG
        .iter()
        .map(|c| {
            json!({
                "id": c.id,
                "name": c.name,
                "adapter": c.kind.map(PanelKind::as_str),
                "auth": c.kind.map(|k| k.auth_modes()),
                "operations": c.kind.map(|k| k.allowed().iter().map(|a| json!({"method": a.method, "path": a.path, "semantics": a.semantics})).collect::<Vec<_>>()),
                "evidence": c.evidence,
                "next_action": c.next_action,
                "live_verified": false,
            })
        })
        .collect();
    match r {
        Some(Ok(p)) => Json(json!({
            "panels": p,
            "catalog": catalog,
            "verified_live": 0,
            "catalog_total": panels::CATALOG.len(),
        }))
        .into_response(),
        _ => err(StatusCode::SERVICE_UNAVAILABLE, "unavailable"),
    }
}

async fn toggle(st: AppState, headers: HeaderMap, id: i64, on: bool) -> Response {
    if let Err(r) = st.require(&headers, true).await {
        return r;
    }
    match st
        .with_db(move |db| panels::set_enabled(db.connection(), id, on))
        .await
    {
        Some(Ok(true)) => Json(json!({ "ok": true })).into_response(),
        Some(Ok(false)) => err(StatusCode::NOT_FOUND, "not_found"),
        _ => err(StatusCode::SERVICE_UNAVAILABLE, "unavailable"),
    }
}

pub async fn enable(
    State(st): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> Response {
    toggle(st, headers, id, true).await
}

pub async fn disable(
    State(st): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> Response {
    toggle(st, headers, id, false).await
}

/// Removes the local connection and its sealed credentials only.
pub async fn delete(
    State(st): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> Response {
    if let Err(r) = st.require(&headers, true).await {
        return r;
    }
    match st.with_db(move |db| panels::remove(db, id)).await {
        Some(Ok(true)) => Json(json!({ "ok": true, "upstream_changed": false })).into_response(),
        Some(Ok(false)) => err(StatusCode::NOT_FOUND, "not_found"),
        _ => err(StatusCode::SERVICE_UNAVAILABLE, "unavailable"),
    }
}
