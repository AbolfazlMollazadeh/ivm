//! `/api/v1/incidents`, `/api/v1/telegram`, `/api/v1/settings/alerts`.

use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use serde::Deserialize;
use serde_json::json;

use super::api::{AppState, err};
use crate::domain::UnixMillis;
use crate::incidents::{self, rules::Profile};
use crate::redact::SecretString;
use crate::telegram;

fn bad(status: StatusCode, code: &str, message: impl Into<String>) -> Response {
    (
        status,
        Json(json!({ "error": code, "message": crate::redact::redact(&message.into()) })),
    )
        .into_response()
}

#[derive(Deserialize)]
pub struct ListQ {
    #[serde(default)]
    open: Option<bool>,
}

pub async fn list(
    State(st): State<AppState>,
    headers: HeaderMap,
    Query(q): Query<ListQ>,
) -> Response {
    if let Err(r) = st.require(&headers, false).await {
        return r;
    }
    let open = q.open.unwrap_or(false);
    let r = st
        .with_db(move |db| {
            let c = db.connection();
            Ok::<_, rusqlite::Error>((incidents::list(c, open, 200)?, incidents::outbox(c, 100)?))
        })
        .await;
    match r {
        Some(Ok((inc, ob))) => {
            let counts = ob.iter().fold(
                std::collections::BTreeMap::<String, usize>::new(),
                |mut m, o| {
                    *m.entry(o.state.clone()).or_default() += 1;
                    m
                },
            );
            Json(json!({ "incidents": inc.iter().map(|i| json!({"incident": i, "code": i.code()})).collect::<Vec<_>>(), "outbox": ob, "delivery": counts })).into_response()
        }
        _ => err(StatusCode::SERVICE_UNAVAILABLE, "unavailable"),
    }
}

pub async fn ack(State(st): State<AppState>, headers: HeaderMap, Path(id): Path<i64>) -> Response {
    if let Err(r) = st.require(&headers, true).await {
        return r;
    }
    match st
        .with_db(move |db| incidents::acknowledge(db.connection(), id, UnixMillis::now()))
        .await
    {
        Some(Ok(true)) => Json(json!({ "ok": true })).into_response(),
        Some(Ok(false)) => err(StatusCode::NOT_FOUND, "not_found"),
        _ => err(StatusCode::SERVICE_UNAVAILABLE, "unavailable"),
    }
}

#[derive(Deserialize)]
pub struct SilenceIn {
    minutes: i64,
}

pub async fn silence(
    State(st): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    body: axum::body::Bytes,
) -> Response {
    if let Err(r) = st.require(&headers, true).await {
        return r;
    }
    let Ok(s) = serde_json::from_slice::<SilenceIn>(&body) else {
        return err(StatusCode::BAD_REQUEST, "invalid");
    };
    if !(1..=7 * 24 * 60).contains(&s.minutes) {
        return bad(
            StatusCode::BAD_REQUEST,
            "invalid",
            "silence for 1 minute to 7 days",
        );
    }
    let until = UnixMillis::now().0 + s.minutes * 60_000;
    match st
        .with_db(move |db| incidents::silence(db.connection(), id, until))
        .await
    {
        Some(Ok(true)) => Json(json!({ "ok": true, "until_ms": until })).into_response(),
        Some(Ok(false)) => err(StatusCode::NOT_FOUND, "not_found"),
        _ => err(StatusCode::SERVICE_UNAVAILABLE, "unavailable"),
    }
}

pub async fn telegram_get(State(st): State<AppState>, headers: HeaderMap) -> Response {
    if let Err(r) = st.require(&headers, false).await {
        return r;
    }
    let r = st
        .with_db(|db| {
            let c = db.connection();
            let s: Option<telegram::Settings> = crate::settings::get(c, telegram::SETTING)?;
            let status: Option<telegram::Status> =
                crate::settings::get(c, telegram::SETTING_STATUS)?;
            let has_token = db.get_secret(telegram::TOKEN_ID).ok().flatten().is_some();
            Ok::<_, rusqlite::Error>((s, status, has_token))
        })
        .await;
    match r {
        Some(Ok((s, status, has_token))) => {
            Json(json!({ "settings": s, "status": status, "token_stored": has_token }))
                .into_response()
        }
        _ => err(StatusCode::SERVICE_UNAVAILABLE, "unavailable"),
    }
}

#[derive(Deserialize)]
pub struct TgIn {
    /// Omitted to keep the stored token (preferences-only update).
    #[serde(default)]
    token: Option<String>,
    chat_id: i64,
    #[serde(default)]
    language: telegram_lang::L,
    #[serde(default)]
    humor: bool,
    #[serde(default = "yes")]
    milestones: bool,
    #[serde(default)]
    approve: bool,
}
fn yes() -> bool {
    true
}
mod telegram_lang {
    #[derive(serde::Deserialize, Default, Clone, Copy)]
    #[serde(rename_all = "lowercase")]
    pub enum L {
        #[default]
        En,
        Fa,
    }
}

/// Two-field setup: verify, send a real test message, then store.
pub async fn telegram_set(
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
    let t: TgIn = match serde_json::from_slice(&body) {
        Ok(t) => t,
        Err(e) => return bad(StatusCode::BAD_REQUEST, "invalid", e.to_string()),
    };
    if !t.approve {
        return err(StatusCode::BAD_REQUEST, "approval_required");
    }
    let lang = match t.language {
        telegram_lang::L::En => crate::incidents::messages::Lang::En,
        telegram_lang::L::Fa => crate::incidents::messages::Lang::Fa,
    };
    let k2 = key.clone();
    let token = match t.token.filter(|x| !x.trim().is_empty()) {
        Some(x) => {
            let x = x.trim().to_string();
            if x.len() > 100
                || !x.contains(':')
                || x.chars().any(|c| c.is_whitespace() || c.is_control())
            {
                return bad(
                    StatusCode::BAD_REQUEST,
                    "invalid_token",
                    "this does not look like a BotFather token",
                );
            }
            SecretString::new(x)
        }
        None => match st
            .with_db(move |db| telegram::token(db, &k2))
            .await
            .flatten()
        {
            Some(x) => x,
            None => {
                return bad(
                    StatusCode::BAD_REQUEST,
                    "token_required",
                    "enter the bot token from BotFather",
                );
            }
        },
    };
    let observer = st.cfg().observer.label.clone();
    let res = match telegram::setup(&token, t.chat_id, &observer, lang).await {
        Ok(r) => r,
        Err(e) => {
            return bad(
                StatusCode::UNPROCESSABLE_ENTITY,
                "telegram_failed",
                e.to_string(),
            );
        }
    };
    let s = telegram::Settings {
        enabled: true,
        chat_id: t.chat_id,
        language: lang,
        humor: t.humor,
        milestones: t.milestones,
        bot_username: res.bot_username.clone(),
    };
    let stored = st
        .with_db(move |db| {
            crate::secrets::SecretStore { key: &key }
                .put(db, telegram::TOKEN_ID, "telegram-token", &token)
                .map_err(|e| e.to_string())?;
            crate::settings::put(db.connection(), telegram::SETTING, &s)
                .map_err(|e| e.to_string())?;
            crate::settings::delete(db.connection(), telegram::SETTING_OFFSET)
                .map_err(|e| e.to_string())?;
            Ok::<_, String>(())
        })
        .await;
    match stored {
        Some(Ok(())) => {
            Json(json!({ "ok": true, "bot": res.bot_username, "test_message_id": res.message_id }))
                .into_response()
        }
        _ => err(StatusCode::SERVICE_UNAVAILABLE, "unavailable"),
    }
}

/// Turn notifications off and delete the stored token.
pub async fn telegram_delete(State(st): State<AppState>, headers: HeaderMap) -> Response {
    if let Err(r) = st.require(&headers, true).await {
        return r;
    }
    let r = st
        .with_db(|db| {
            let c = db.connection();
            crate::settings::delete(c, telegram::SETTING)?;
            crate::settings::delete(c, telegram::SETTING_STATUS)?;
            c.execute("DELETE FROM secrets WHERE id = ?1", [telegram::TOKEN_ID])?;
            Ok::<_, rusqlite::Error>(())
        })
        .await;
    match r {
        Some(Ok(())) => Json(json!({ "ok": true })).into_response(),
        _ => err(StatusCode::SERVICE_UNAVAILABLE, "unavailable"),
    }
}

/// Queue a test message through the normal outbox (shows delivery state).
pub async fn telegram_test(State(st): State<AppState>, headers: HeaderMap) -> Response {
    if let Err(r) = st.require(&headers, true).await {
        return r;
    }
    let observer = st.cfg().observer.label.clone();
    let now = UnixMillis::now().0;
    let p = incidents::Payload {
        kind: "test".into(),
        incident: None,
        rule: String::new(),
        resource: String::new(),
        severity: "info".into(),
        observer,
        at_ms: now,
        opened_ms: None,
        evidence: None,
        number: None,
        text: None,
    };
    match st
        .with_db(move |db| {
            incidents::enqueue(db.connection(), &format!("test-{now}"), None, &p, now)
        })
        .await
    {
        Some(Ok(_)) => Json(json!({ "ok": true, "queued": true })).into_response(),
        _ => err(StatusCode::SERVICE_UNAVAILABLE, "unavailable"),
    }
}

pub async fn profile_get(State(st): State<AppState>, headers: HeaderMap) -> Response {
    if let Err(r) = st.require(&headers, false).await {
        return r;
    }
    match st.with_db(|db| crate::settings::get::<Profile>(db.connection(), incidents::rules::SETTING_PROFILE)).await {
        Some(Ok(p)) => Json(json!({ "profile": p.unwrap_or_default(), "defaults": Profile::default(), "policy_version": incidents::POLICY_VERSION })).into_response(),
        _ => err(StatusCode::SERVICE_UNAVAILABLE, "unavailable"),
    }
}

pub async fn profile_set(
    State(st): State<AppState>,
    headers: HeaderMap,
    body: axum::body::Bytes,
) -> Response {
    if let Err(r) = st.require(&headers, true).await {
        return r;
    }
    let p: Profile = match serde_json::from_slice(&body) {
        Ok(p) => p,
        Err(e) => return bad(StatusCode::BAD_REQUEST, "invalid", e.to_string()),
    };
    if let Err(m) = p.validate() {
        return bad(StatusCode::BAD_REQUEST, "invalid", m);
    }
    match st
        .with_db(move |db| {
            crate::settings::put(db.connection(), incidents::rules::SETTING_PROFILE, &p)
        })
        .await
    {
        Some(Ok(())) => Json(json!({ "ok": true })).into_response(),
        _ => err(StatusCode::SERVICE_UNAVAILABLE, "unavailable"),
    }
}
