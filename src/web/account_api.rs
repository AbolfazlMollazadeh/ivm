//! Account actions from the dashboard: change the access code and create a
//! local backup. Both need a signed-in session with CSRF; the code change
//! also proves the current code through the login rate limiter, then signs
//! out every session (the new code is required everywhere, A02).

use axum::Json;
use axum::body::Bytes;
use axum::extract::{Extension, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use serde_json::json;

use super::Peer;
use super::api::{AppState, HASH_QUEUE_TIMEOUT, err};
use crate::auth::{self, Admission, AttemptEnd, pin};
use crate::domain::UnixMillis;

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct CodeBody {
    current: String,
    new: String,
}

pub async fn change_code(
    State(st): State<AppState>,
    Extension(Peer(peer)): Extension<Peer>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    if let Err(r) = st.require(&headers, true).await {
        return r;
    }
    let Ok(b) = serde_json::from_slice::<CodeBody>(&body) else {
        return err(StatusCode::BAD_REQUEST, "invalid_body");
    };
    // Policy first: a rejected new code never costs a login attempt.
    let Ok(new) = pin::parse(&b.new) else {
        return bad("invalid_new_code", "Use 8 to 32 digits.");
    };
    if pin::check_policy(&new).is_err() || !new.is_code() {
        return bad(
            "weak_code",
            "Avoid repeated, sequential or common codes; use at least 8 digits.",
        );
    }
    let source = auth::source_key(peer.ip());
    let limits = st.limits();
    let src2 = source.clone();
    let Some(Ok(adm)) = st
        .with_db(move |db| auth::reserve(db.connection_mut(), &src2, UnixMillis::now(), &limits))
        .await
    else {
        return err(StatusCode::SERVICE_UNAVAILABLE, "unavailable");
    };
    let id = match adm {
        Admission::Limited { retry_after } => {
            let mut r = (
                StatusCode::TOO_MANY_REQUESTS,
                Json(json!({ "error": "rate_limited", "retry_after_seconds": retry_after.as_secs().max(1) })),
            )
                .into_response();
            if let Ok(v) = HeaderValue::from_str(&retry_after.as_secs().max(1).to_string()) {
                r.headers_mut().insert(header::RETRY_AFTER, v);
            }
            return r;
        }
        Admission::Reserved(id) => id,
    };
    let finish = |end: AttemptEnd| {
        let st = st.clone();
        async move {
            st.with_db(move |db| auth::finish(db.connection(), id, end))
                .await;
        }
    };
    let Ok(current) = pin::parse(&b.current) else {
        finish(AttemptEnd::Malformed).await;
        return err(StatusCode::UNAUTHORIZED, "invalid_pin");
    };
    let Some(Ok(Some((phc, _)))) = st.with_db(|db| auth::load_verifier(db.connection())).await
    else {
        finish(AttemptEnd::Failed).await;
        return err(StatusCode::SERVICE_UNAVAILABLE, "not_provisioned");
    };
    let Ok(Ok(permit)) = tokio::time::timeout(HASH_QUEUE_TIMEOUT, st.hash_gate().acquire()).await
    else {
        finish(AttemptEnd::Failed).await;
        return err(StatusCode::SERVICE_UNAVAILABLE, "busy");
    };
    let pepper = st.pepper();
    let res = tokio::task::spawn_blocking(move || {
        if !auth::verify_pin(&current, &phc, &pepper).unwrap_or(false) {
            return Ok(None);
        }
        auth::hash_pin(&new, &pepper).map(|h| Some((h, new.kind())))
    })
    .await;
    drop(permit);
    let (phc, kind) = match res {
        Ok(Ok(Some(x))) => x,
        Ok(Ok(None)) => {
            finish(AttemptEnd::Failed).await;
            tracing::info!(source = %source, "access code change rejected");
            return err(StatusCode::UNAUTHORIZED, "invalid_pin");
        }
        _ => {
            finish(AttemptEnd::Failed).await;
            return err(StatusCode::INTERNAL_SERVER_ERROR, "internal");
        }
    };
    finish(AttemptEnd::Succeeded).await;
    let saved = st
        .with_db(move |db| -> Result<(), String> {
            auth::set_pin(db.connection_mut(), &phc, "web", UnixMillis::now())
                .map_err(|e| e.to_string())?;
            crate::settings::put(db.connection(), pin::KIND_SETTING, &kind)
                .map_err(|e| e.to_string())
        })
        .await;
    if !matches!(saved, Some(Ok(()))) {
        return err(StatusCode::INTERNAL_SERVER_ERROR, "internal");
    }
    tracing::info!(source = %source, "access code changed from the dashboard; all sessions signed out");
    let mut r = Json(json!({ "ok": true, "signed_out": true })).into_response();
    r.headers_mut().insert(
        header::SET_COOKIE,
        HeaderValue::from_static(
            "__Host-ivm_session=; Path=/; Secure; HttpOnly; SameSite=Strict; Max-Age=0",
        ),
    );
    r
}

fn bad(code: &str, message: &str) -> Response {
    (
        StatusCode::UNPROCESSABLE_ENTITY,
        Json(json!({ "error": code, "message": message })),
    )
        .into_response()
}

/// Write a backup into the state directory (never downloaded through the
/// browser: it contains the master key). At most one per minute.
pub async fn backup(State(st): State<AppState>, headers: HeaderMap) -> Response {
    if let Err(r) = st.require(&headers, true).await {
        return r;
    }
    let Some(config_path) = st.config_path().map(|p| p.to_path_buf()) else {
        return bad(
            "unavailable",
            "Backups from the dashboard need the service started by `ivm run`; use `sudo ivm backup create`.",
        );
    };
    let cfg = st.cfg().clone();
    let dir = cfg.paths.state_dir.join("backups");
    let recent = std::fs::read_dir(&dir).ok().and_then(|it| {
        it.filter_map(Result::ok)
            .filter_map(|e| e.metadata().ok()?.modified().ok())
            .max()
    });
    if recent
        .and_then(|t| t.elapsed().ok())
        .is_some_and(|d| d.as_secs() < 60)
    {
        return (
            StatusCode::TOO_MANY_REQUESTS,
            Json(json!({ "error": "rate_limited", "message": "A backup was written less than a minute ago." })),
        )
            .into_response();
    }
    let res = tokio::task::spawn_blocking(move || {
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let t = UnixMillis::now().to_rfc3339().replace([':', '.'], "-");
        let path = dir.join(format!("ivm-{t}.ivmbak"));
        crate::backup::create(&cfg, &config_path, &path)
            .map(|m| (path, m))
            .map_err(|e| e.to_string())
    })
    .await;
    match res {
        Ok(Ok((path, m))) => {
            tracing::info!(file = %path.display(), "backup written from the dashboard");
            Json(json!({
                "ok": true,
                "file": path.file_name().map(|f| f.to_string_lossy().to_string()),
                "directory": path.parent().map(|d| d.display().to_string()),
                "entries": m.entries.len(),
                "schema": m.schema_version,
            }))
            .into_response()
        }
        Ok(Err(e)) => bad("backup_failed", &crate::redact::redact(&e)),
        Err(_) => err(StatusCode::INTERNAL_SERVER_ERROR, "internal"),
    }
}
