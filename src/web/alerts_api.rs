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
    daily_digest: bool,
    #[serde(default)]
    digest_hour_utc: Option<u8>,
    /// Fixed-offset time zone for message times (empty: language default).
    #[serde(default)]
    timezone: Option<String>,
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
    let mut t: TgIn = match serde_json::from_slice(&body) {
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
    let token = match t.token.take().filter(|x| !x.trim().is_empty()) {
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
    finish(st, key, token, t, lang).await
}

/// Verify, send the test message, then store token and settings.
async fn finish(
    st: AppState,
    key: std::sync::Arc<crate::secrets::MasterKey>,
    token: SecretString,
    t: TgIn,
    lang: crate::incidents::messages::Lang,
) -> Response {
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
        daily_digest: t.daily_digest,
        digest_hour_utc: t.digest_hour_utc.unwrap_or(5).min(23),
        timezone: t
            .timezone
            .as_deref()
            .map(str::trim)
            .filter(|z| crate::incidents::messages::tz_offset(z).is_some())
            .unwrap_or("")
            .to_string(),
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

#[derive(Deserialize)]
pub struct WindowIn {
    start_ms: i64,
    end_ms: i64,
    #[serde(default)]
    note: String,
}

pub async fn windows_get(State(st): State<AppState>, headers: HeaderMap) -> Response {
    if let Err(r) = st.require(&headers, false).await {
        return r;
    }
    let now = UnixMillis::now().0;
    match st.with_db(move |db| incidents::windows(db.connection(), now - 86_400_000)).await {
        Some(Ok(w)) => Json(json!({ "windows": w, "active": w.iter().any(|x| x.start_ms <= now && x.end_ms > now) })).into_response(),
        _ => err(StatusCode::SERVICE_UNAVAILABLE, "unavailable"),
    }
}

pub async fn windows_add(
    State(st): State<AppState>,
    headers: HeaderMap,
    body: axum::body::Bytes,
) -> Response {
    if let Err(r) = st.require(&headers, true).await {
        return r;
    }
    let Ok(w) = serde_json::from_slice::<WindowIn>(&body) else {
        return err(StatusCode::BAD_REQUEST, "invalid");
    };
    let now = UnixMillis::now().0;
    match st
        .with_db(move |db| {
            incidents::add_window(db.connection(), w.start_ms, w.end_ms, &w.note, now)
        })
        .await
    {
        Some(Ok(id)) => (StatusCode::CREATED, Json(json!({ "id": id }))).into_response(),
        Some(Err(m)) => bad(StatusCode::BAD_REQUEST, "invalid", m),
        None => err(StatusCode::SERVICE_UNAVAILABLE, "unavailable"),
    }
}

pub async fn windows_delete(
    State(st): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> Response {
    if let Err(r) = st.require(&headers, true).await {
        return r;
    }
    match st
        .with_db(move |db| incidents::delete_window(db.connection(), id))
        .await
    {
        Some(Ok(true)) => Json(json!({ "ok": true })).into_response(),
        Some(Ok(false)) => err(StatusCode::NOT_FOUND, "not_found"),
        _ => err(StatusCode::SERVICE_UNAVAILABLE, "unavailable"),
    }
}

// ------------------------------------------------------------- pairing
// Instead of typing a numeric Telegram ID, the owner opens the bot link (or
// sends the one-time code to the bot); IVM sees the code through getUpdates,
// shows who sent it, and pairs that private chat only after the owner
// confirms here. The code expires after ten minutes and is single use; the
// token stays in memory only until pairing ends.
struct Pairing {
    token: SecretString,
    bot: String,
    code: String,
    expires_ms: i64,
    offset: i64,
    found: Option<(i64, String)>,
}
static PAIRING: std::sync::Mutex<Option<Pairing>> = std::sync::Mutex::new(None);
const PAIR_TTL_MS: i64 = 10 * 60_000;

fn pairing() -> std::sync::MutexGuard<'static, Option<Pairing>> {
    PAIRING
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

#[derive(Deserialize)]
pub struct PairIn {
    #[serde(default)]
    token: Option<String>,
    #[serde(default)]
    approve: bool,
}

fn pair_view(p: Option<&Pairing>, now: i64) -> serde_json::Value {
    match p {
        None => json!({ "state": "none" }),
        Some(p) if now >= p.expires_ms => json!({ "state": "expired", "bot": p.bot }),
        Some(p) => json!({
            "state": if p.found.is_some() { "found" } else { "waiting" },
            "bot": p.bot,
            "code": p.code,
            "link": format!("https://t.me/{}?start={}", p.bot, p.code),
            "expires_ms": p.expires_ms,
            "chat": p.found.as_ref().map(|(_, n)| json!({ "name": n })),
        }),
    }
}

/// Start pairing: verify the token server-side and issue a one-time code.
pub async fn telegram_pair_start(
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
    let p: PairIn = match serde_json::from_slice(&body) {
        Ok(p) => p,
        Err(e) => return bad(StatusCode::BAD_REQUEST, "invalid", e.to_string()),
    };
    if !p.approve {
        return err(StatusCode::BAD_REQUEST, "approval_required");
    }
    let token = match p
        .token
        .map(|x| x.trim().to_string())
        .filter(|x| !x.is_empty())
    {
        Some(x)
            if x.len() <= 100
                && x.contains(':')
                && !x.chars().any(|c| c.is_whitespace() || c.is_control()) =>
        {
            SecretString::new(x)
        }
        Some(_) => {
            return bad(
                StatusCode::BAD_REQUEST,
                "invalid_token",
                "this does not look like a BotFather token",
            );
        }
        None => match st
            .with_db(move |db| telegram::token(db, &key))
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
    let t = std::time::Duration::from_secs(15);
    let me = match telegram::call(&token, "getMe", &json!({}), t).await {
        Ok(m) if m["is_bot"] == true => m,
        Ok(_) => {
            return bad(
                StatusCode::UNPROCESSABLE_ENTITY,
                "telegram_failed",
                "the token does not belong to a bot",
            );
        }
        Err(e) => {
            return bad(
                StatusCode::UNPROCESSABLE_ENTITY,
                "telegram_failed",
                e.to_string(),
            );
        }
    };
    match telegram::call(&token, "getWebhookInfo", &json!({}), t).await {
        Ok(h) if h["url"].as_str().is_some_and(|u| !u.is_empty()) => {
            return bad(
                StatusCode::UNPROCESSABLE_ENTITY,
                "telegram_failed",
                telegram::TgError::Conflict.to_string(),
            );
        }
        Ok(_) => {}
        Err(e) => {
            return bad(
                StatusCode::UNPROCESSABLE_ENTITY,
                "telegram_failed",
                e.to_string(),
            );
        }
    }
    let bot = me["username"].as_str().unwrap_or("").to_string();
    if bot.is_empty() || !bot.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
        return bad(
            StatusCode::UNPROCESSABLE_ENTITY,
            "telegram_failed",
            "the bot has no valid username",
        );
    }
    let Ok(r) = crate::secrets::random_bytes::<8>() else {
        return err(StatusCode::SERVICE_UNAVAILABLE, "unavailable");
    };
    let code = format!("{:08}", u64::from_le_bytes(r) % 100_000_000);
    let now = UnixMillis::now().0;
    let mut g = pairing();
    *g = Some(Pairing {
        token,
        bot,
        code,
        expires_ms: now + PAIR_TTL_MS,
        offset: 0,
        found: None,
    });
    Json(pair_view(g.as_ref(), now)).into_response()
}

/// Pairing state; while waiting, one non-blocking getUpdates round looks
/// for the code.
pub async fn telegram_pair_get(State(st): State<AppState>, headers: HeaderMap) -> Response {
    if let Err(r) = st.require(&headers, false).await {
        return r;
    }
    let now = UnixMillis::now().0;
    let poll = {
        let g = pairing();
        g.as_ref()
            .filter(|p| p.found.is_none() && now < p.expires_ms)
            .map(|p| (p.token.clone(), p.code.clone(), p.offset))
    };
    if let Some((token, code, offset)) = poll {
        let body = json!({ "offset": offset, "timeout": 0, "allowed_updates": ["message"] });
        if let Ok(v) = telegram::call(
            &token,
            "getUpdates",
            &body,
            std::time::Duration::from_secs(10),
        )
        .await
        {
            let mut next = offset;
            let mut found = None;
            for u in v.as_array().into_iter().flatten() {
                next = next.max(u["update_id"].as_i64().unwrap_or(0) + 1);
                if found.is_none() {
                    found = telegram::pair_match(u, &code, now / 1000);
                }
            }
            let mut g = pairing();
            if let Some(p) = g.as_mut().filter(|p| p.code == code) {
                p.offset = p.offset.max(next);
                if p.found.is_none() {
                    p.found = found;
                }
            }
        }
    }
    let g = pairing();
    Json(pair_view(g.as_ref(), now)).into_response()
}

/// The owner confirms the chat that sent the code: verify, send the test
/// message and store, exactly like manual setup.
pub async fn telegram_pair_confirm(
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
    let mut t: TgIn = match serde_json::from_slice(&body) {
        Ok(t) => t,
        Err(e) => return bad(StatusCode::BAD_REQUEST, "invalid", e.to_string()),
    };
    if !t.approve {
        return err(StatusCode::BAD_REQUEST, "approval_required");
    }
    let now = UnixMillis::now().0;
    let (token, chat) = {
        let g = pairing();
        match g.as_ref() {
            Some(p) if now < p.expires_ms => match &p.found {
                Some((id, _)) => (p.token.clone(), *id),
                None => {
                    return bad(
                        StatusCode::CONFLICT,
                        "not_paired",
                        "no message with the code has arrived yet",
                    );
                }
            },
            _ => {
                return bad(
                    StatusCode::GONE,
                    "expired",
                    "the pairing code expired; start again",
                );
            }
        }
    };
    t.chat_id = chat;
    let lang = match t.language {
        telegram_lang::L::En => crate::incidents::messages::Lang::En,
        telegram_lang::L::Fa => crate::incidents::messages::Lang::Fa,
    };
    let r = finish(st, key, token, t, lang).await;
    if r.status().is_success() {
        *pairing() = None;
    }
    r
}

/// Cancel pairing and forget the token held for it.
pub async fn telegram_pair_cancel(State(st): State<AppState>, headers: HeaderMap) -> Response {
    if let Err(r) = st.require(&headers, true).await {
        return r;
    }
    *pairing() = None;
    Json(json!({ "ok": true })).into_response()
}

#[derive(Deserialize)]
pub struct PreviewQ {
    #[serde(default)]
    screen: Option<String>,
    #[serde(default)]
    lang: Option<String>,
}

/// The bot's real menu screen (text and buttons) rendered from current
/// data, for the preview on the Telegram Bot page. Nothing is sent.
pub async fn telegram_preview(
    State(st): State<AppState>,
    headers: HeaderMap,
    Query(q): Query<PreviewQ>,
) -> Response {
    if let Err(r) = st.require(&headers, false).await {
        return r;
    }
    let data = q.screen.unwrap_or_else(|| "m:home".into());
    if data.len() > 64
        || !data
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, ':' | '_' | '-' | '.'))
    {
        return err(StatusCode::BAD_REQUEST, "invalid");
    }
    let lang = if q.lang.as_deref() == Some("fa") {
        crate::incidents::messages::Lang::Fa
    } else {
        crate::incidents::messages::Lang::En
    };
    let observer = st.cfg().observer.label.clone();
    let interval = i64::try_from(st.cfg().collection.host_interval_secs).unwrap_or(10);
    match st
        .with_db(move |db| telegram::screen(db.connection(), &data, &observer, interval, lang))
        .await
    {
        Some((text, kb)) => {
            let rows: Vec<Vec<serde_json::Value>> = kb["inline_keyboard"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|r| {
                    r.as_array()
                        .into_iter()
                        .flatten()
                        .map(|b| json!({ "text": b["text"], "data": b["callback_data"] }))
                        .collect()
                })
                .collect();
            Json(json!({ "text": text, "buttons": rows })).into_response()
        }
        None => err(StatusCode::SERVICE_UNAVAILABLE, "unavailable"),
    }
}
