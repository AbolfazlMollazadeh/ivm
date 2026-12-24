//! `/api/v1/subscriptions`, configuration tests and the test destination.
//! Views carry anonymized labels only: no source URLs, UUIDs, keys,
//! passwords or remarks.

use axum::Json;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use serde::Deserialize;
use serde_json::json;

use super::api::{AppState, err};
use crate::domain::UnixMillis;
use crate::subs::{self, DestinationSetting};

const DAY: i64 = 86_400_000;

pub(crate) fn summaries(c: &rusqlite::Connection, now: i64) -> rusqlite::Result<serde_json::Value> {
    let mut out = Vec::new();
    for s in subs::list(c)? {
        let mut cfgs = Vec::new();
        for row in subs::configs(c, Some(s.id), true)? {
            let h = subs::health(c, &row.id, now, DAY)?;
            let state = subs::config_state(
                h.last_outcome.as_deref(),
                h.last_attempt_ms,
                s.test_interval_s,
                now,
            );
            let recent: Vec<i32> = subs::recent_tests(c, &row.id, 18)?
                .iter()
                .map(|t| i32::from(t.outcome == "verified"))
                .collect();
            let card = subs::hist::card(c, &row.id, now)?;
            cfgs.push(json!({ "config": row, "health": h, "state": state, "history": recent, "card": card }));
        }
        out.push(json!({ "subscription": s, "configs": cfgs }));
    }
    Ok(json!(out))
}

pub async fn list(State(st): State<AppState>, headers: HeaderMap) -> Response {
    if let Err(r) = st.require(&headers, false).await {
        return r;
    }
    let now = UnixMillis::now().0;
    let r = st
        .with_db(move |db| {
            let c = db.connection();
            let dest = subs::effective_destination(c)?;
            Ok::<_, rusqlite::Error>((
                summaries(c, now)?,
                dest,
                subs::hist::availability_30d(c, now)?,
            ))
        })
        .await;
    let families: Vec<_> = subs::parse::Family::ALL
        .iter()
        .map(|f| json!({ "id": f.id(), "label": f.label(), "engine": crate::proxytest::engine_name(*f) }))
        .collect();
    match r {
        Some(Ok((list, (dest, mode), a30))) => Json(json!({
            "subscriptions": list,
            "availability_30d": a30,
            "destination": dest,
            "destination_mode": mode,
            "destination_presets": subs::PRESETS.iter().map(|p| json!({"id": p.0, "label": p.1, "url": p.2})).collect::<Vec<_>>(),
            "engine": { "name": crate::proxytest::shoes::ENGINE, "installed": subs::engine_path().is_some() },
            "families": families,
        }))
        .into_response(),
        _ => err(StatusCode::SERVICE_UNAVAILABLE, "unavailable"),
    }
}

#[derive(Deserialize)]
pub struct NewSub {
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    url: String,
    /// Pasted configuration text instead of a feed URL.
    #[serde(default)]
    content: Option<String>,
    #[serde(default)]
    interval_s: Option<u32>,
    #[serde(default)]
    test_interval_s: Option<u32>,
    #[serde(default)]
    approve: bool,
}

fn bad(status: StatusCode, code: &str, message: impl Into<String>) -> Response {
    (
        status,
        Json(json!({ "error": code, "message": crate::redact::redact(&message.into()) })),
    )
        .into_response()
}

/// Validate (fetch and parse now) and add a feed. Nothing is stored when
/// the first refresh fails.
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
    let n: NewSub = match serde_json::from_slice(&body) {
        Ok(n) => n,
        Err(e) => return bad(StatusCode::BAD_REQUEST, "invalid", e.to_string()),
    };
    if !n.approve {
        return err(StatusCode::BAD_REQUEST, "approval_required");
    }
    let name = n
        .name
        .filter(|x| !x.trim().is_empty())
        .unwrap_or_else(|| format!("Feed {}", UnixMillis::now().0 % 10_000));
    let (url, k2) = (n.url.clone(), key.clone());
    let content = n.content.clone().filter(|c| !c.trim().is_empty());
    let added = st
        .with_db(move |db| match content {
            Some(text) => subs::add_inline(db, &k2, &name, &text, n.test_interval_s.unwrap_or(900)),
            None => subs::add(
                db,
                &k2,
                &name,
                &url,
                n.interval_s.unwrap_or(3600),
                n.test_interval_s.unwrap_or(900),
            ),
        })
        .await;
    let id = match added {
        Some(Ok(id)) => id,
        Some(Err(subs::SubError::Duplicate(m))) => {
            return bad(
                StatusCode::CONFLICT,
                "duplicate",
                format!("a feed named {m:?} already exists"),
            );
        }
        Some(Err(subs::SubError::Invalid(m))) => {
            return bad(StatusCode::BAD_REQUEST, "invalid_url", m);
        }
        _ => return err(StatusCode::SERVICE_UNAVAILABLE, "unavailable"),
    };
    let db = st.db_arc();
    let sub = st
        .with_db(move |d| subs::list(d.connection()))
        .await
        .and_then(Result::ok)
        .and_then(|l| l.into_iter().find(|s| s.id == id));
    let Some(sub) = sub else {
        return err(StatusCode::SERVICE_UNAVAILABLE, "unavailable");
    };
    match subs::refresh(&db, &key, &sub).await {
        Ok((parsed, rec)) => (
            StatusCode::CREATED,
            Json(json!({
                "id": id,
                "configs": parsed.configs.len(),
                "duplicates": parsed.duplicates,
                "issues": parsed.issues,
                "format": parsed.format,
                "reconciled": rec,
            })),
        )
            .into_response(),
        Err(m) => {
            let _ = st.with_db(move |d| subs::remove(d, id)).await;
            bad(StatusCode::UNPROCESSABLE_ENTITY, "feed_invalid", m)
        }
    }
}

pub async fn refresh(
    State(st): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> Response {
    if let Err(r) = st.require(&headers, true).await {
        return r;
    }
    let Some(key) = st.secret_key() else {
        return err(StatusCode::SERVICE_UNAVAILABLE, "unavailable");
    };
    let sub = st
        .with_db(move |d| subs::list(d.connection()))
        .await
        .and_then(Result::ok)
        .and_then(|l| l.into_iter().find(|s| s.id == id));
    let Some(sub) = sub else {
        return err(StatusCode::NOT_FOUND, "not_found");
    };
    match subs::refresh(&st.db_arc(), &key, &sub).await {
        Ok((p, rec)) => Json(json!({ "ok": true, "configs": p.configs.len(), "issues": p.issues, "reconciled": rec })).into_response(),
        Err(m) => bad(StatusCode::UNPROCESSABLE_ENTITY, "refresh_failed", format!("{m}. The previous membership is kept.")),
    }
}

async fn toggle(st: AppState, headers: HeaderMap, id: i64, on: bool) -> Response {
    if let Err(r) = st.require(&headers, true).await {
        return r;
    }
    match st
        .with_db(move |d| subs::set_enabled(d.connection(), id, on))
        .await
    {
        Some(Ok(true)) => Json(json!({ "ok": true })).into_response(),
        Some(Ok(false)) => err(StatusCode::NOT_FOUND, "not_found"),
        _ => err(StatusCode::SERVICE_UNAVAILABLE, "unavailable"),
    }
}
pub async fn enable(State(st): State<AppState>, h: HeaderMap, Path(id): Path<i64>) -> Response {
    toggle(st, h, id, true).await
}
pub async fn disable(State(st): State<AppState>, h: HeaderMap, Path(id): Path<i64>) -> Response {
    toggle(st, h, id, false).await
}

pub async fn delete(
    State(st): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> Response {
    if let Err(r) = st.require(&headers, true).await {
        return r;
    }
    match st.with_db(move |d| subs::remove(d, id)).await {
        Some(Ok(true)) => Json(json!({ "ok": true })).into_response(),
        Some(Ok(false)) => err(StatusCode::NOT_FOUND, "not_found"),
        _ => err(StatusCode::SERVICE_UNAVAILABLE, "unavailable"),
    }
}

/// Redacted staged outcomes for every configuration of one feed.
pub async fn tests(
    State(st): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> Response {
    if let Err(r) = st.require(&headers, false).await {
        return r;
    }
    let r = st
        .with_db(move |d| {
            let c = d.connection();
            let mut out = Vec::new();
            for row in subs::configs(c, Some(id), true)? {
                let t = subs::recent_tests(c, &row.id, 50)?;
                out.push(json!({ "config": row, "tests": t }));
            }
            Ok::<_, rusqlite::Error>(out)
        })
        .await;
    match r {
        Some(Ok(v)) => Json(json!({ "configs": v })).into_response(),
        _ => err(StatusCode::SERVICE_UNAVAILABLE, "unavailable"),
    }
}

pub async fn test_config(
    State(st): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Response {
    if let Err(r) = st.require(&headers, true).await {
        return r;
    }
    if id.len() != 16 || !id.chars().all(|c| c.is_ascii_hexdigit()) {
        return err(StatusCode::NOT_FOUND, "not_found");
    }
    let Some(key) = st.secret_key() else {
        return err(StatusCode::SERVICE_UNAVAILABLE, "unavailable");
    };
    match subs::test_now(&st.db_arc(), &key, &id).await {
        Some(r) => Json(json!({ "result": r })).into_response(),
        None => err(StatusCode::NOT_FOUND, "not_found"),
    }
}

#[derive(Deserialize)]
pub struct DestIn {
    #[serde(default)]
    url: String,
    /// A built-in preset id instead of a custom URL.
    #[serde(default)]
    preset: Option<String>,
    #[serde(default = "ok200")]
    expect_status: u16,
    #[serde(default)]
    marker: Option<String>,
    #[serde(default)]
    echo_nonce: bool,
    #[serde(default)]
    approve: bool,
}
fn ok200() -> u16 {
    200
}

/// Approve the operator-controlled destination for traffic tests.
pub async fn set_destination(
    State(st): State<AppState>,
    headers: HeaderMap,
    body: axum::body::Bytes,
) -> Response {
    if let Err(r) = st.require(&headers, true).await {
        return r;
    }
    let d: DestIn = match serde_json::from_slice(&body) {
        Ok(d) => d,
        Err(e) => return bad(StatusCode::BAD_REQUEST, "invalid", e.to_string()),
    };
    if !d.approve {
        return err(StatusCode::BAD_REQUEST, "approval_required");
    }
    if let Some(p) = d.preset.as_deref() {
        let Some(s) = subs::preset(p) else {
            return bad(
                StatusCode::BAD_REQUEST,
                "invalid_destination",
                "unknown preset",
            );
        };
        return match st
            .with_db(move |db| crate::settings::put(db.connection(), subs::SETTING_DESTINATION, &s))
            .await
        {
            Some(Ok(())) => Json(json!({ "ok": true })).into_response(),
            _ => err(StatusCode::SERVICE_UNAVAILABLE, "unavailable"),
        };
    }
    let s = DestinationSetting {
        url: d.url.trim().to_string(),
        expect_status: d.expect_status,
        marker: d
            .marker
            .map(|m| m.trim().to_string())
            .filter(|m| !m.is_empty() && m.len() <= 200),
        echo_nonce: d.echo_nonce,
    };
    if let Err(m) = s.destination() {
        return bad(StatusCode::BAD_REQUEST, "invalid_destination", m);
    }
    match st
        .with_db(move |db| crate::settings::put(db.connection(), subs::SETTING_DESTINATION, &s))
        .await
    {
        Some(Ok(())) => Json(json!({ "ok": true })).into_response(),
        _ => err(StatusCode::SERVICE_UNAVAILABLE, "unavailable"),
    }
}

pub async fn clear_destination(State(st): State<AppState>, headers: HeaderMap) -> Response {
    if let Err(r) = st.require(&headers, true).await {
        return r;
    }
    match st
        .with_db(|db| crate::settings::delete(db.connection(), subs::SETTING_DESTINATION))
        .await
    {
        Some(Ok(())) => Json(json!({ "ok": true })).into_response(),
        _ => err(StatusCode::SERVICE_UNAVAILABLE, "unavailable"),
    }
}

#[derive(Deserialize)]
pub struct InternalIn {
    cidrs: Vec<String>,
    #[serde(default)]
    approve: bool,
}

/// Owner-approved internal ranges for feeds, proxy servers and the test
/// destination (V04). Metadata addresses stay forbidden regardless.
pub async fn set_internal(
    State(st): State<AppState>,
    headers: HeaderMap,
    body: axum::body::Bytes,
) -> Response {
    if let Err(r) = st.require(&headers, true).await {
        return r;
    }
    let d: InternalIn = match serde_json::from_slice(&body) {
        Ok(d) => d,
        Err(e) => return bad(StatusCode::BAD_REQUEST, "invalid", e.to_string()),
    };
    if !d.approve {
        return err(StatusCode::BAD_REQUEST, "approval_required");
    }
    let mut nets = Vec::new();
    for c in d
        .cidrs
        .iter()
        .map(|c| c.trim())
        .filter(|c| !c.is_empty())
        .take(16)
    {
        match c.parse::<ipnet::IpNet>() {
            Ok(n) if n.prefix_len() >= 8 || n.addr().is_loopback() => nets.push(n.trunc()),
            Ok(_) => {
                return bad(
                    StatusCode::BAD_REQUEST,
                    "too_broad",
                    format!("{c} is too broad; approve specific internal ranges"),
                );
            }
            Err(_) => {
                return bad(
                    StatusCode::BAD_REQUEST,
                    "invalid",
                    format!("{c} is not a CIDR range"),
                );
            }
        }
    }
    match st
        .with_db(move |db| {
            crate::settings::put(db.connection(), subs::SETTING_ALLOW_PRIVATE, &nets)
        })
        .await
    {
        Some(Ok(())) => Json(json!({ "ok": true })).into_response(),
        _ => err(StatusCode::SERVICE_UNAVAILABLE, "unavailable"),
    }
}

#[derive(Deserialize)]
pub struct WindowQ {
    from: Option<i64>,
    to: Option<i64>,
}

fn window(q: &WindowQ) -> Option<(i64, i64)> {
    let now = UnixMillis::now().0;
    let to = q.to.unwrap_or(now).min(now + 60_000);
    let from = q.from.unwrap_or(to - DAY);
    (to - from >= 3_600_000 && to - from <= 31 * DAY).then_some((from, to))
}

/// One configuration over a window: latency buckets, outages, P95.
pub async fn config_history(
    State(st): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    axum::extract::Query(q): axum::extract::Query<WindowQ>,
) -> Response {
    if let Err(r) = st.require(&headers, false).await {
        return r;
    }
    if id.len() != 16 || !id.chars().all(|c| c.is_ascii_hexdigit()) {
        return err(StatusCode::NOT_FOUND, "not_found");
    }
    let Some((from, to)) = window(&q) else {
        return err(StatusCode::BAD_REQUEST, "invalid_window");
    };
    let r = st
        .with_db(move |d| {
            let c = d.connection();
            let Some(row) = subs::configs(c, None, true)?.into_iter().find(|r| r.id == id) else {
                return Ok(None);
            };
            let sub = subs::list(c)?.into_iter().find(|s| s.id == row.sub_id);
            let h = subs::hist::config_history(c, &id, from, to)?;
            Ok::<_, rusqlite::Error>(Some(json!({ "config": row, "subscription": sub.map(|s| json!({"id": s.id, "name": s.name, "test_interval_s": s.test_interval_s})), "history": h, "now": UnixMillis::now().0 })))
        })
        .await;
    match r {
        Some(Ok(Some(v))) => Json(v).into_response(),
        Some(Ok(None)) => err(StatusCode::NOT_FOUND, "not_found"),
        _ => err(StatusCode::SERVICE_UNAVAILABLE, "unavailable"),
    }
}

/// Feed health over a window: refreshes, parse issues, working ratio.
pub async fn feed_history(
    State(st): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    axum::extract::Query(q): axum::extract::Query<WindowQ>,
) -> Response {
    if let Err(r) = st.require(&headers, false).await {
        return r;
    }
    let Some((from, to)) = window(&q) else {
        return err(StatusCode::BAD_REQUEST, "invalid_window");
    };
    let r = st
        .with_db(move |d| {
            let c = d.connection();
            if !subs::list(c)?.iter().any(|s| s.id == id) {
                return Ok(None);
            }
            Ok::<_, rusqlite::Error>(Some(subs::hist::feed_history(c, id, from, to)?))
        })
        .await;
    match r {
        Some(Ok(Some(v))) => Json(v).into_response(),
        Some(Ok(None)) => err(StatusCode::NOT_FOUND, "not_found"),
        _ => err(StatusCode::SERVICE_UNAVAILABLE, "unavailable"),
    }
}
