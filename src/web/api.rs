//! HTTP routes and request controls (A03, E04).

use super::{Peer, assets};
use crate::auth::{self, Admission, AttemptEnd, Limits, SessionInfo, SessionPolicy, pin};
use crate::config::Config;
use crate::domain::UnixMillis;
use crate::secrets::MasterKey;
use crate::storage::Db;
use crate::tls::ReloadableCert;
use axum::body::Bytes;
use axum::extract::{DefaultBodyLimit, Request, State};
use axum::http::{HeaderMap, HeaderName, HeaderValue, Method, StatusCode, header};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Extension, Json, Router};
use serde_json::json;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;
use tokio::sync::Semaphore;

pub const SESSION_COOKIE: &str = "__Host-ivm_session";
pub const CSRF_HEADER: &str = "x-csrf-token";
pub const MAX_BODY: usize = 8 * 1024;
/// Pasted configuration text (512 KiB) plus JSON escaping.
pub const MAX_SUBSCRIPTION_BODY: usize = 704 * 1024;
/// A 64 KiB logo in base64 plus the other sponsor fields.
pub const MAX_SPONSOR_BODY: usize = 96 * 1024;
/// Bound on waiting for the single Argon2id hashing slot.
pub const HASH_QUEUE_TIMEOUT: Duration = Duration::from_secs(10);

const FORWARDED_HEADERS: [&str; 6] = [
    "forwarded",
    "x-forwarded-for",
    "x-forwarded-host",
    "x-forwarded-proto",
    "x-real-ip",
    "x-client-ip",
];

#[derive(Clone)]
pub struct AppState {
    inner: Arc<Inner>,
}

struct Inner {
    cfg: Config,
    db: Arc<Mutex<Db>>,
    pepper: Arc<MasterKey>,
    hash_gate: Semaphore,
    limits: Limits,
    sessions: SessionPolicy,
    cert: OnceLock<Arc<ReloadableCert>>,
    secret_key: OnceLock<Arc<MasterKey>>,
    config_path: OnceLock<std::path::PathBuf>,
}

impl AppState {
    pub fn new(cfg: Config, db: Arc<Mutex<Db>>, pepper: Arc<MasterKey>) -> Self {
        Self::with_policy(
            cfg,
            db,
            pepper,
            auth::DEFAULT_LIMITS,
            auth::DEFAULT_SESSION_POLICY,
        )
    }
    pub fn with_policy(
        cfg: Config,
        db: Arc<Mutex<Db>>,
        pepper: Arc<MasterKey>,
        limits: Limits,
        sessions: SessionPolicy,
    ) -> Self {
        Self {
            inner: Arc::new(Inner {
                cfg,
                db,
                pepper,
                // At most one active PIN hash (E05): bounds memory and CPU.
                hash_gate: Semaphore::new(1),
                limits,
                sessions,
                cert: OnceLock::new(),
                secret_key: OnceLock::new(),
                config_path: OnceLock::new(),
            }),
        }
    }
    /// The secret-store key, needed to seal panel credentials.
    pub fn set_secret_key(&self, k: Arc<MasterKey>) {
        let _ = self.inner.secret_key.set(k);
    }

    pub(super) fn db_arc(&self) -> Arc<Mutex<Db>> {
        self.inner.db.clone()
    }

    pub(super) fn secret_key(&self) -> Option<Arc<MasterKey>> {
        self.inner.secret_key.get().cloned()
    }

    pub fn set_config_path(&self, p: std::path::PathBuf) {
        let _ = self.inner.config_path.set(p);
    }

    pub(super) fn config_path(&self) -> Option<&std::path::Path> {
        self.inner.config_path.get().map(|p| p.as_path())
    }

    pub(super) fn limits(&self) -> Limits {
        self.inner.limits
    }

    pub(super) fn pepper(&self) -> Arc<MasterKey> {
        self.inner.pepper.clone()
    }

    pub(super) fn hash_gate(&self) -> &Semaphore {
        &self.inner.hash_gate
    }

    pub fn set_cert(&self, c: Arc<ReloadableCert>) {
        let _ = self.inner.cert.set(c);
    }

    pub(super) fn cert(&self) -> Option<Arc<ReloadableCert>> {
        self.inner.cert.get().cloned()
    }

    pub(super) fn cfg(&self) -> &Config {
        &self.inner.cfg
    }

    /// Require a valid session; for mutations also the CSRF header.
    pub(super) async fn require(
        &self,
        h: &HeaderMap,
        mutation: bool,
    ) -> Result<SessionInfo, Response> {
        let Some((info, _)) = current_session(self, h).await else {
            return Err(err(StatusCode::UNAUTHORIZED, "unauthenticated"));
        };
        if mutation
            && !info.csrf_matches(
                h.get(CSRF_HEADER)
                    .and_then(|v| v.to_str().ok())
                    .unwrap_or(""),
            )
        {
            return Err(err(StatusCode::FORBIDDEN, "bad_csrf"));
        }
        Ok(info)
    }

    pub(super) async fn with_db<T: Send + 'static>(
        &self,
        f: impl FnOnce(&mut Db) -> T + Send + 'static,
    ) -> Option<T> {
        let db = self.inner.db.clone();
        tokio::task::spawn_blocking(move || {
            let mut g = db.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            f(&mut g)
        })
        .await
        .ok()
    }
}

pub(super) fn err(status: StatusCode, code: &str) -> Response {
    (status, Json(json!({ "error": code }))).into_response()
}

/// The generic 404 used for unknown routes and wrong panel paths, with the
/// same security headers as every other response.
pub fn not_found() -> Response {
    let mut r = err(StatusCode::NOT_FOUND, "not_found");
    for (k, v) in [
        ("cache-control", "no-store"),
        ("x-content-type-options", "nosniff"),
        ("referrer-policy", "no-referrer"),
        ("strict-transport-security", "max-age=31536000"),
        (
            "content-security-policy",
            "default-src 'none'; frame-ancestors 'none'",
        ),
    ] {
        r.headers_mut()
            .insert(HeaderName::from_static(k), HeaderValue::from_static(v));
    }
    r
}

pub fn router(state: AppState) -> Router {
    Router::new()
        .route("/", get(super::panel::dashboard))
        .route("/login", get(assets::index))
        .route(
            "/manage",
            get(|| async { axum::response::Redirect::to("./#network") }),
        )
        .route("/style.css", get(super::panel::style))
        .route("/ui.css", get(super::panel::ui_css))
        .route("/ui.js", get(super::panel::ui_js))
        .route("/live.js", get(super::panel::live))
        .route("/app.js", get(super::panel::app))
        .route("/session.js", get(super::panel::session_js))
        .route("/panels.js", get(super::panel::panels_js))
        .route("/subs.js", get(super::panel::subs_js))
        .route("/network.js", get(super::panel::network_js))
        .route("/pop.js", get(super::panel::pop_js))
        .route("/monitors.js", get(super::panel::monitors_js))
        .route("/insight.js", get(super::panel::insight_js))
        .route("/nodes.js", get(super::panel::nodes_js))
        .route("/tgproxy.js", get(super::panel::tgproxy_js))
        .route("/alerts.js", get(super::panel::alerts_js))
        .route("/timeline.js", get(super::panel::timeline_js))
        .route("/overview.js", get(super::panel::overview_js))
        .route("/motion.js", get(super::panel::motion_js))
        .route("/fx.js", get(super::panel::fx_js))
        .route("/sponsor.js", get(super::panel::sponsor_js))
        .route("/inmapp.jpg", get(super::panel::inmapp_logo))
        .route("/en.woff", get(super::panel::font))
        .route("/en-bold.woff", get(super::panel::font_bold))
        .route("/probe.txt", get(super::panel::probe))
        .route("/Manrope-OFL.txt", get(super::panel::license))
        .route("/assets/app.js", get(assets::js))
        .route("/assets/app.css", get(assets::css))
        .route("/assets/monitor.js", get(assets::monitor_js))
        .route("/assets/shell.js", get(assets::shell_js))
        .route("/favicon.ico", get(assets::favicon))
        .route("/assets/icon.svg", get(assets::favicon))
        .route("/api/v1/auth/login", post(login))
        .route("/api/v1/auth/logout", post(logout))
        .route("/api/v1/session", get(session))
        .route("/api/v1/status", get(overview))
        .route("/api/v1/overview", get(super::panel::overview))
        .route("/api/v1/settings", get(settings))
        .route("/api/v1/server", get(super::monitor::server))
        .route("/api/v1/metrics", get(super::monitor::metrics))
        .route("/api/v1/traffic", get(super::monitor::traffic_history))
        .route(
            "/api/v1/server/history",
            get(super::monitor::server_history),
        )
        .route(
            "/api/v1/targets/{id}/history",
            get(super::monitor::target_history),
        )
        .route(
            "/api/v1/targets",
            get(super::monitor::list_targets).post(super::monitor::add_target),
        )
        .route(
            "/api/v1/targets/{id}/enable",
            post(super::monitor::enable_target),
        )
        .route(
            "/api/v1/targets/{id}/disable",
            post(super::monitor::disable_target),
        )
        .route("/api/v1/targets/{id}/run", post(super::monitor::run_target))
        .route(
            "/api/v1/targets/{id}/first",
            post(super::monitor::first_check),
        )
        .route(
            "/api/v1/targets/{id}",
            axum::routing::delete(super::monitor::delete_target).put(super::monitor::edit_target),
        )
        .route(
            "/api/v1/targets/{id}/details",
            get(super::monitor::target_details),
        )
        .route("/api/v1/sources", get(super::insight_api::sources))
        .route(
            "/api/v1/sources/{id}/history",
            get(super::insight_api::source_history),
        )
        .route(
            "/api/v1/targets/{id}/quality",
            get(super::insight_api::target_quality),
        )
        .route(
            "/api/v1/diagnostics",
            get(super::insight_api::diagnostics).post(super::insight_api::diagnose_start),
        )
        .route(
            "/api/v1/diagnostics/{id}/cancel",
            post(super::insight_api::diagnose_cancel),
        )
        .route(
            "/api/v1/diagnostics/{id}",
            get(super::insight_api::diagnose_get).delete(super::insight_api::diagnose_delete),
        )
        .route(
            "/api/v1/provision",
            get(super::insight_api::provision_get).put(super::insight_api::provision_set),
        )
        .route(
            "/api/v1/provision/{source}",
            post(super::insight_api::provision_apply),
        )
        .route("/api/v1/diagnosis", get(super::monitor::diagnosis))
        .route(
            "/api/v1/panels",
            get(super::panels_api::list).post(super::panels_api::create),
        )
        .route("/api/v1/panels/test", post(super::panels_api::test))
        .route(
            "/api/v1/panels/normalize",
            post(super::panels_api::normalize),
        )
        .route(
            "/api/v1/panels/{id}/history",
            get(super::panels_api::history),
        )
        .route("/api/v1/panels/{id}/nodes", get(super::panels_api::nodes))
        .route(
            "/api/v1/panels/{id}/nodes/{node}/history",
            get(super::panels_api::node_history),
        )
        .route(
            "/api/v1/panels/{id}/sync",
            post(super::panels_api::sync_now),
        )
        .route(
            "/api/v1/panels/{id}/nodes/{node}/location",
            axum::routing::put(super::panels_api::set_location),
        )
        .route(
            "/api/v1/subscriptions",
            get(super::subs_api::list)
                .post(super::subs_api::create)
                .layer(DefaultBodyLimit::max(MAX_SUBSCRIPTION_BODY)),
        )
        .route(
            "/api/v1/subscriptions/{id}/refresh",
            post(super::subs_api::refresh),
        )
        .route(
            "/api/v1/subscriptions/{id}/enable",
            post(super::subs_api::enable),
        )
        .route(
            "/api/v1/subscriptions/{id}/disable",
            post(super::subs_api::disable),
        )
        .route(
            "/api/v1/subscriptions/{id}/tests",
            get(super::subs_api::tests),
        )
        .route(
            "/api/v1/subscriptions/{id}",
            axum::routing::delete(super::subs_api::delete),
        )
        .route(
            "/api/v1/configs/{id}/history",
            get(super::subs_api::config_history),
        )
        .route(
            "/api/v1/subscriptions/{id}/history",
            get(super::subs_api::feed_history),
        )
        .route(
            "/api/v1/configs/{id}/benchmarks",
            get(super::insight_api::benchmarks).post(super::insight_api::benchmark_start),
        )
        .route(
            "/api/v1/configs/{id}/benchmark-schedule",
            axum::routing::put(super::insight_api::benchmark_schedule),
        )
        .route(
            "/api/v1/configs/{id}/test",
            post(super::subs_api::test_config),
        )
        .route(
            "/api/v1/settings/internal-ranges",
            post(super::subs_api::set_internal),
        )
        .route("/api/v1/incidents", get(super::alerts_api::list))
        .route("/api/v1/incidents/{id}/ack", post(super::alerts_api::ack))
        .route(
            "/api/v1/incidents/{id}/silence",
            post(super::alerts_api::silence),
        )
        .route(
            "/api/v1/telegram",
            get(super::alerts_api::telegram_get)
                .post(super::alerts_api::telegram_set)
                .delete(super::alerts_api::telegram_delete),
        )
        .route(
            "/api/v1/telegram/pair",
            get(super::alerts_api::telegram_pair_get)
                .post(super::alerts_api::telegram_pair_start)
                .delete(super::alerts_api::telegram_pair_cancel),
        )
        .route(
            "/api/v1/telegram/proxy",
            axum::routing::put(super::alerts_api::telegram_proxy_set)
                .patch(super::alerts_api::telegram_proxy_switch)
                .delete(super::alerts_api::telegram_proxy_delete),
        )
        .route(
            "/api/v1/telegram/proxy/test",
            post(super::alerts_api::telegram_proxy_test),
        )
        .route(
            "/api/v1/telegram/preview",
            get(super::alerts_api::telegram_preview),
        )
        .route(
            "/api/v1/telegram/pair/confirm",
            post(super::alerts_api::telegram_pair_confirm),
        )
        .route(
            "/api/v1/telegram/test",
            post(super::alerts_api::telegram_test),
        )
        .route(
            "/api/v1/maintenance",
            get(super::alerts_api::windows_get).post(super::alerts_api::windows_add),
        )
        .route(
            "/api/v1/maintenance/{id}",
            axum::routing::delete(super::alerts_api::windows_delete),
        )
        .route(
            "/api/v1/auth/code",
            axum::routing::post(super::account_api::change_code),
        )
        .route(
            "/api/v1/backup",
            axum::routing::post(super::account_api::backup),
        )
        .route(
            "/api/v1/sponsor/inmapp",
            axum::routing::post(super::sponsor_api::set_inmapp),
        )
        .route(
            "/api/v1/sponsor",
            get(super::sponsor_api::get)
                .post(super::sponsor_api::set)
                .layer(DefaultBodyLimit::max(MAX_SPONSOR_BODY)),
        )
        .route("/api/v1/sponsor/logo", get(super::sponsor_api::logo))
        .route(
            "/api/v1/settings/alerts",
            get(super::alerts_api::profile_get).post(super::alerts_api::profile_set),
        )
        .route(
            "/api/v1/settings/test-destination",
            post(super::subs_api::set_destination).delete(super::subs_api::clear_destination),
        )
        .route(
            "/api/v1/panels/{id}/enable",
            post(super::panels_api::enable),
        )
        .route(
            "/api/v1/panels/{id}/disable",
            post(super::panels_api::disable),
        )
        .route(
            "/api/v1/panels/{id}",
            axum::routing::delete(super::panels_api::delete),
        )
        .route(
            "/api/v1/geoip",
            get(super::agents_api::geoip).put(super::agents_api::geoip_set),
        )
        .route("/api/v1/geoip/check", post(super::agents_api::geoip_check))
        .route("/api/v1/agents", get(super::agents_api::list))
        .route("/api/v1/agents/pair", post(super::agents_api::pair))
        .route(
            "/api/v1/agents/pair/{id}",
            get(super::agents_api::pair_state).delete(super::agents_api::pair_withdraw),
        )
        .route(
            "/api/v1/agents/{id}",
            axum::routing::delete(super::agents_api::remove).patch(super::agents_api::rename),
        )
        .route(
            "/api/v1/agents/{id}/history",
            get(super::agents_api::history),
        )
        .route("/agent/v1/ca", get(super::agents_api::ca))
        .route("/agent/v1/join", post(super::agents_api::join))
        .route(
            "/agent/v1/heartbeat",
            post(super::agents_api::heartbeat).layer(DefaultBodyLimit::max(256 * 1024)),
        )
        .fallback(|| async { err(StatusCode::NOT_FOUND, "not_found") })
        .layer(DefaultBodyLimit::max(MAX_BODY))
        .layer(middleware::from_fn_with_state(state.clone(), guard))
        .with_state(state)
}

/// Session and CSRF token before the body of an API request is even read.
/// Handlers check again, so neither check stands alone.
async fn signed_in(st: &AppState, path: &str, m: &Method, h: &HeaderMap) -> Result<(), Response> {
    let open = ["auth/login", "auth/logout", "session"];
    match path.split_once("/api/v1/") {
        Some((_, p)) if !open.contains(&p) => {
            let change = !matches!(*m, Method::GET | Method::HEAD);
            st.require(h, change).await.map(|_| ())
        }
        _ => Ok(()),
    }
}

/// Host/Origin validation, forwarded-header rejection, content-type checks
/// and security headers for every response.
async fn guard(State(st): State<AppState>, req: Request, next: Next) -> Response {
    let w = &st.inner.cfg.web;
    // Copies: a request with its body cannot be shared across an await.
    let (path, method) = (req.uri().path().to_string(), req.method().clone());
    let headers = req.headers().clone();
    let h = &headers;
    let mut resp = if FORWARDED_HEADERS.iter().any(|n| h.contains_key(*n)) {
        err(StatusCode::BAD_REQUEST, "forwarded_header_rejected")
    } else if !h
        .get(header::HOST)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| w.is_authority(v))
    {
        err(StatusCode::MISDIRECTED_REQUEST, "bad_host")
    } else if !matches!(*req.method(), Method::GET | Method::HEAD)
        && !h
            .get(header::ORIGIN)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.strip_prefix("https://"))
            .is_some_and(|v| w.is_authority(v))
    {
        err(StatusCode::FORBIDDEN, "bad_origin")
    } else if req.method() == Method::POST
        && !h
            .get(header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .is_some_and(|v| {
                v.split(';')
                    .next()
                    .is_some_and(|m| m.trim().eq_ignore_ascii_case("application/json"))
            })
    {
        err(StatusCode::UNSUPPORTED_MEDIA_TYPE, "json_required")
    } else if let Err(r) = signed_in(&st, &path, &method, &headers).await {
        r
    } else {
        next.run(req).await
    };
    let hs = resp.headers_mut();
    let set = |hs: &mut HeaderMap, k: &'static str, v: &'static str| {
        hs.insert(HeaderName::from_static(k), HeaderValue::from_static(v));
    };
    set(
        hs,
        "content-security-policy",
        "default-src 'none'; script-src 'self'; style-src 'self'; img-src 'self' data:; connect-src 'self'; \
         font-src 'self'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'",
    );
    set(hs, "cache-control", "no-store");
    set(hs, "x-content-type-options", "nosniff");
    set(hs, "referrer-policy", "no-referrer");
    set(hs, "x-frame-options", "DENY");
    set(hs, "cross-origin-opener-policy", "same-origin");
    set(hs, "cross-origin-resource-policy", "same-origin");
    set(
        hs,
        "permissions-policy",
        "camera=(), microphone=(), geolocation=(), interest-cohort=()",
    );
    set(hs, "strict-transport-security", "max-age=31536000");
    resp
}

fn cookie_token(h: &HeaderMap) -> Option<String> {
    h.get_all(header::COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(';'))
        .filter_map(|kv| kv.trim().split_once('='))
        .find(|(k, _)| *k == SESSION_COOKIE)
        .map(|(_, v)| v.to_string())
}

async fn current_session(st: &AppState, h: &HeaderMap) -> Option<(SessionInfo, String)> {
    let token = cookie_token(h)?;
    let policy = st.inner.sessions;
    let t2 = token.clone();
    let info = st
        .with_db(move |db| auth::validate_session(db.connection(), &t2, UnixMillis::now(), &policy))
        .await?
        .ok()??;
    Some((info, token))
}

fn clear_cookie() -> HeaderValue {
    HeaderValue::from_static(
        "__Host-ivm_session=; Path=/; Secure; HttpOnly; SameSite=Strict; Max-Age=0",
    )
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct LoginBody {
    pin: String,
}

async fn login(
    State(st): State<AppState>,
    Extension(Peer(peer)): Extension<Peer>,
    body: Bytes,
) -> Response {
    let source = auth::source_key(peer.ip());
    let limits = st.inner.limits;
    let src2 = source.clone();
    let Some(Ok(adm)) = st
        .with_db(move |db| auth::reserve(db.connection_mut(), &src2, UnixMillis::now(), &limits))
        .await
    else {
        return err(StatusCode::SERVICE_UNAVAILABLE, "unavailable");
    };
    let id = match adm {
        Admission::Limited { retry_after } => {
            let secs = retry_after.as_secs().max(1);
            tracing::warn!(source = %source, retry_after_s = secs, "login rate limited");
            let mut r = (
                StatusCode::TOO_MANY_REQUESTS,
                Json(json!({ "error": "rate_limited", "retry_after_seconds": secs })),
            )
                .into_response();
            if let Ok(v) = HeaderValue::from_str(&secs.to_string()) {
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

    let parsed = serde_json::from_slice::<LoginBody>(&body)
        .ok()
        .and_then(|b| pin::parse(&b.pin).ok());
    let Some(pin) = parsed else {
        finish(AttemptEnd::Malformed).await;
        return err(StatusCode::UNAUTHORIZED, "invalid_pin");
    };
    let Some(Ok(Some((phc, generation)))) =
        st.with_db(|db| auth::load_verifier(db.connection())).await
    else {
        finish(AttemptEnd::Failed).await;
        return err(StatusCode::SERVICE_UNAVAILABLE, "not_provisioned");
    };
    let Ok(Ok(permit)) =
        tokio::time::timeout(HASH_QUEUE_TIMEOUT, st.inner.hash_gate.acquire()).await
    else {
        finish(AttemptEnd::Failed).await;
        return err(StatusCode::SERVICE_UNAVAILABLE, "busy");
    };
    let pepper = st.inner.pepper.clone();
    let ok =
        tokio::task::spawn_blocking(move || auth::verify_pin(&pin, &phc, &pepper).unwrap_or(false))
            .await
            .unwrap_or(false);
    drop(permit);
    if !ok {
        finish(AttemptEnd::Failed).await;
        tracing::info!(source = %source, "login rejected");
        return err(StatusCode::UNAUTHORIZED, "invalid_pin");
    }
    finish(AttemptEnd::Succeeded).await;
    let policy = st.inner.sessions;
    let src3 = source.clone();
    let created = st
        .with_db(move |db| {
            // The PIN may have been reset while hashing; never issue a session
            // for a superseded verifier.
            if auth::current_generation(db.connection())? != Some(generation) {
                return Ok(None);
            }
            auth::create_session(
                db.connection_mut(),
                generation,
                &src3,
                UnixMillis::now(),
                &policy,
            )
            .map(Some)
        })
        .await;
    let Some(Ok(Some(s))) = created else {
        return err(StatusCode::UNAUTHORIZED, "invalid_pin");
    };
    tracing::info!(source = %source, "login accepted");
    let cookie = format!(
        "{SESSION_COOKIE}={}; Path=/; Secure; HttpOnly; SameSite=Strict; Max-Age={}",
        s.token.expose(),
        policy.absolute.as_secs()
    );
    let mut r = Json(json!({ "ok": true, "csrf": s.csrf.expose(), "absolute_expires_at": s.absolute_end.to_rfc3339() })).into_response();
    if let Ok(v) = HeaderValue::from_str(&cookie) {
        r.headers_mut().insert(header::SET_COOKIE, v);
    }
    r
}

async fn logout(State(st): State<AppState>, headers: HeaderMap) -> Response {
    let Some((info, _)) = current_session(&st, &headers).await else {
        let mut r = err(StatusCode::UNAUTHORIZED, "unauthenticated");
        r.headers_mut().insert(header::SET_COOKIE, clear_cookie());
        return r;
    };
    let csrf = headers
        .get(CSRF_HEADER)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    if !info.csrf_matches(csrf) {
        return err(StatusCode::FORBIDDEN, "bad_csrf");
    }
    st.with_db(move |db| auth::revoke_session(db.connection(), &info))
        .await;
    let mut r = Json(json!({ "ok": true })).into_response();
    r.headers_mut().insert(header::SET_COOKIE, clear_cookie());
    r
}

async fn session(State(st): State<AppState>, headers: HeaderMap) -> Response {
    match current_session(&st, &headers).await {
        Some((info, token)) => Json(json!({
            "authenticated": true,
            "csrf": auth::csrf_for(&token).expose(),
            "idle_expires_at": info.idle_end.to_rfc3339(),
            "absolute_expires_at": info.absolute_end.to_rfc3339(),
        }))
        .into_response(),
        None => {
            let kind = st
                .with_db(|db| {
                    crate::settings::get::<pin::CredentialKind>(db.connection(), pin::KIND_SETTING)
                })
                .await
                .and_then(|r| r.ok().flatten())
                .unwrap_or_default();
            Json(json!({ "authenticated": false, "credential": kind })).into_response()
        }
    }
}

async fn overview(State(st): State<AppState>, headers: HeaderMap) -> Response {
    if current_session(&st, &headers).await.is_none() {
        return err(StatusCode::UNAUTHORIZED, "unauthenticated");
    }
    let cfg = st.inner.cfg.clone();
    match tokio::task::spawn_blocking(move || crate::app::status(&cfg)).await {
        Ok(Ok(s)) => Json(json!({ "status": s })).into_response(),
        _ => err(StatusCode::SERVICE_UNAVAILABLE, "status_unavailable"),
    }
}

async fn settings(State(st): State<AppState>, headers: HeaderMap) -> Response {
    let Some((info, _)) = current_session(&st, &headers).await else {
        return err(StatusCode::UNAUTHORIZED, "unauthenticated");
    };
    let w = &st.inner.cfg.web;
    Json(json!({
        "version": env!("CARGO_PKG_VERSION"),
        "observer": { "id": st.inner.cfg.observer.id.as_str(), "label": st.inner.cfg.observer.label },
        "web": {
            "origin": w.origin(),
            "bind": w.bind.to_string(),
            "allowed_sources": w.allowed_sources.iter().map(ToString::to_string).collect::<Vec<_>>(),
            "tls_mode": w.tls_mode,
            "certificate": st.inner.cert.get().map(|c| c.summary()),
        },
        "session": {
            "idle_expires_at": info.idle_end.to_rfc3339(),
            "absolute_expires_at": info.absolute_end.to_rfc3339(),
        },
        "recovery": "sudo ivm auth reset",
        "monitoring": {
            "host_interval_secs": st.inner.cfg.collection.host_interval_secs,
        },
        "retention": [
            { "what": "raw samples", "keep": "7 days" },
            { "what": "5-minute rollups", "keep": "30 days" },
            { "what": "hourly rollups", "keep": "365 days" },
            { "what": "check, panel and configuration results", "keep": "30 days" },
        ],
    }))
    .into_response()
}
