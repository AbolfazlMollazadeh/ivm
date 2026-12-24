//! Telegram delivery and the private read-only bot (N03, N04).
//!
//! * Official Bot API over HTTPS with verified TLS. The token is sealed in
//!   the secret store and never appears in logs or errors: request URLs
//!   contain it, so transport errors are reduced to their kind.
//! * Only an exact private chat and sender match is answered. Groups,
//!   forwarded messages, edited messages, stale or replayed updates and
//!   unknown senders are ignored without any reply.
//! * IVM never takes over a bot: if a webhook is configured or another
//!   client is polling (HTTP 409), it reports the conflict and waits.
//! * The bot only reads: it never runs commands, changes a PIN or touches
//!   VPN state.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use http_body_util::{BodyExt, Full, Limited};
use hyper::body::Bytes;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::domain::UnixMillis;
use crate::incidents::messages::{Lang, Style, render, render_html};
use crate::redact::SecretString;
use crate::secrets::{MasterKey, SecretStore};
use crate::storage::Db;

pub mod proxy;
pub use proxy::{ProxyError, Route};

/// Bot token plus the way to reach Telegram; every Bot API call takes one,
/// so no request can bypass a configured proxy.
#[derive(Clone)]
pub struct Link {
    pub token: SecretString,
    pub route: Route,
}

impl Link {
    pub fn direct(token: SecretString) -> Self {
        Self {
            token,
            route: Route::Direct,
        }
    }
}

pub const SETTING: &str = "telegram";
pub const SETTING_OFFSET: &str = "telegram_offset";
pub const SETTING_STATUS: &str = "telegram_status";
pub const TOKEN_ID: &str = "telegram:token";
/// Commands older than this are treated as stale or replayed.
pub const MAX_COMMAND_AGE_S: i64 = 120;
/// Telegram allows about one message per second per private chat.
pub const MIN_SEND_GAP: Duration = Duration::from_millis(1100);

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Settings {
    pub enabled: bool,
    /// Numeric private chat (= user) ID allowed to talk to the bot.
    pub chat_id: i64,
    pub language: Lang,
    pub humor: bool,
    pub milestones: bool,
    pub bot_username: String,
    #[serde(default)]
    pub daily_digest: bool,
    /// UTC hour after which the daily summary is sent.
    #[serde(default = "digest_hour")]
    pub digest_hour_utc: u8,
    /// Time zone for message times (a fixed-offset zone name such as
    /// Asia/Tehran, or +HH:MM). Empty: Asia/Tehran for Persian, else UTC.
    #[serde(default)]
    pub timezone: String,
}

impl Settings {
    pub fn tz_min(&self) -> i32 {
        crate::incidents::messages::tz_offset(&self.timezone).unwrap_or(match self.language {
            Lang::Fa => 210,
            Lang::En => 0,
        })
    }
}

fn digest_hour() -> u8 {
    5
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Status {
    /// ok | conflict | error | unknown
    pub state: String,
    pub detail: String,
    pub at_ms: i64,
    pub last_delivery_ms: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum TgError {
    #[error("the bot token was rejected")]
    Unauthorized,
    #[error("Telegram refused the request: {0}")]
    Refused(String),
    #[error("rate limited; retry after {0} s")]
    RateLimited(u64),
    #[error(
        "another client is already receiving this bot's updates (webhook or polling); IVM will not take it over"
    )]
    Conflict,
    /// Connection could not be made: nothing was sent.
    #[error("Telegram is unreachable from this server ({0})")]
    Unreachable(String),
    /// The request may have been delivered (timeout after sending).
    #[error("no answer from Telegram; the message may have been delivered")]
    Ambiguous,
    /// The configured proxy failed: nothing was sent to Telegram.
    #[error("Telegram proxy: {0}")]
    Proxy(#[from] ProxyError),
}

impl TgError {
    /// Stable code for the dashboard.
    pub fn code(&self) -> &'static str {
        match self {
            Self::Unauthorized => "invalid_token",
            Self::Refused(_) => "refused",
            Self::RateLimited(_) => "rate_limited",
            Self::Conflict => "conflict",
            Self::Unreachable(m) if m.starts_with("DNS") => "dns",
            Self::Unreachable(_) | Self::Ambiguous => "telegram_unavailable",
            Self::Proxy(p) => p.code(),
        }
    }
}

fn api_base() -> String {
    #[cfg(test)]
    if let Some(u) = tests::TEST_API.get() {
        return u.clone();
    }
    // Test builds only (`--features test-hooks`, never in releases): a local
    // fake Bot API on loopback HTTPS, for recorded demonstrations and tests.
    #[cfg(feature = "test-hooks")]
    if let Ok(u) = std::env::var("IVM_TEST_TELEGRAM_API")
        && u.starts_with("https://127.0.0.1:")
    {
        return u;
    }
    "https://api.telegram.org".into()
}

fn roots() -> rustls::RootCertStore {
    #[allow(unused_mut)]
    let mut r = crate::probes::tls_roots();
    #[cfg(test)]
    if let Some(p) = tests::TEST_CA.get() {
        for c in crate::pem::certs(&mut std::fs::read(p).unwrap_or_default().as_slice()).flatten() {
            let _ = r.add(c);
        }
    }
    r
}

fn api_host() -> Result<(String, u16), TgError> {
    let base = api_base();
    let rest = base
        .strip_prefix("https://")
        .ok_or_else(|| TgError::Unreachable("API base must be HTTPS".into()))?;
    Ok(match rest.split_once(':') {
        Some((h, p)) => (
            h.to_string(),
            p.trim_end_matches('/').parse().unwrap_or(443),
        ),
        None => (rest.trim_end_matches('/').to_string(), 443u16),
    })
}

/// One Bot API call. Errors never contain the URL (it holds the token).
pub async fn call(
    link: &Link,
    method: &str,
    body: &Value,
    timeout: Duration,
) -> Result<Value, TgError> {
    let (host, port) = api_host()?;
    let io = proxy::dial(&link.route, &host, port).await?;
    let connect = async {
        let tls = proxy::tls(&host, io)
            .await
            .map_err(|e| TgError::Unreachable(format!("TLS: {e}")))?;
        hyper::client::conn::http1::handshake(hyper_util::rt::TokioIo::new(tls))
            .await
            .map_err(|_| TgError::Unreachable("HTTP handshake failed".into()))
    };
    let (mut send, conn) = tokio::time::timeout(Duration::from_secs(10), connect)
        .await
        .map_err(|_| TgError::Unreachable("connect timed out".into()))??;
    let driver = tokio::spawn(conn);
    let req = hyper::Request::post(format!("/bot{}/{method}", link.token.expose()))
        .header(hyper::header::HOST, host.as_str())
        .header(hyper::header::CONTENT_TYPE, "application/json")
        .header(
            hyper::header::USER_AGENT,
            concat!("IVM/", env!("CARGO_PKG_VERSION")),
        )
        .body(Full::new(Bytes::from(body.to_string())))
        .map_err(|_| TgError::Unreachable("request".into()))?;
    let res = tokio::time::timeout(timeout, async {
        let resp = send
            .send_request(req)
            .await
            .map_err(|_| TgError::Ambiguous)?;
        let status = resp.status().as_u16();
        let body = Limited::new(resp.into_body(), 1 << 20)
            .collect()
            .await
            .map_err(|_| TgError::Ambiguous)?
            .to_bytes();
        Ok::<_, TgError>((status, body))
    })
    .await;
    driver.abort();
    let (status, body) = res.map_err(|_| TgError::Ambiguous)??;
    let v: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
    if v["ok"] == true {
        return Ok(v["result"].clone());
    }
    let desc = v["description"]
        .as_str()
        .unwrap_or("")
        .chars()
        .take(160)
        .collect::<String>();
    Err(match status {
        401 | 404 => TgError::Unauthorized,
        409 => TgError::Conflict,
        429 => TgError::RateLimited(v["parameters"]["retry_after"].as_u64().unwrap_or(30)),
        _ => TgError::Refused(crate::redact::redact(&desc).into_owned()),
    })
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

pub fn token(db: &Db, key: &MasterKey) -> Option<SecretString> {
    SecretStore { key }.get(db, TOKEN_ID).ok()
}

/// The stored token with the configured route.
pub fn link(db: &Db, key: &MasterKey) -> Option<Link> {
    Some(Link {
        token: token(db, key)?,
        route: proxy::route(db, key),
    })
}

fn set_status(c: &rusqlite::Connection, state: &str, detail: &str) {
    let mut s: Status = crate::settings::get(c, SETTING_STATUS)
        .ok()
        .flatten()
        .unwrap_or_default();
    s.state = state.into();
    s.detail = crate::redact::redact(detail).into_owned();
    s.at_ms = UnixMillis::now().0;
    if state == "ok" && detail == "delivered" {
        s.last_delivery_ms = Some(s.at_ms);
    }
    let _ = crate::settings::put(c, SETTING_STATUS, &s);
}

#[derive(Debug, Clone, Serialize)]
pub struct SetupResult {
    pub bot_username: String,
    pub message_id: i64,
}

/// Two-field setup: verify the bot, refuse to take over a webhook, send a
/// test message to the private chat and report the real delivery result.
pub async fn setup(
    link: &Link,
    chat_id: i64,
    observer: &str,
    lang: Lang,
) -> Result<SetupResult, TgError> {
    let t = Duration::from_secs(15);
    let me = call(link, "getMe", &json!({}), t).await?;
    if me["is_bot"] != true {
        return Err(TgError::Refused(
            "the token does not belong to a bot".into(),
        ));
    }
    let hook = call(link, "getWebhookInfo", &json!({}), t).await?;
    if hook["url"].as_str().is_some_and(|u| !u.is_empty()) {
        return Err(TgError::Conflict);
    }
    if chat_id <= 0 {
        return Err(TgError::Refused(
            "use the numeric ID of your private chat (a positive number)".into(),
        ));
    }
    let chat = call(link, "getChat", &json!({ "chat_id": chat_id }), t).await?;
    if chat["type"] != "private" {
        return Err(TgError::Refused(
            "the chat must be a private chat with the bot".into(),
        ));
    }
    let p = crate::incidents::Payload {
        kind: "test".into(),
        incident: None,
        rule: String::new(),
        resource: String::new(),
        severity: "info".into(),
        observer: observer.into(),
        at_ms: UnixMillis::now().0,
        opened_ms: None,
        evidence: None,
        number: None,
        text: None,
        source: None,
        explanation: None,
    };
    let text = render(
        &p,
        &Style {
            lang,
            humor: false,
            tz_min: 0,
        },
        false,
    );
    let sent = call(
        link,
        "sendMessage",
        &json!({ "chat_id": chat_id, "text": text, "disable_web_page_preview": true }),
        t,
    )
    .await?;
    Ok(SetupResult {
        bot_username: me["username"].as_str().unwrap_or("").to_string(),
        message_id: sent["message_id"].as_i64().unwrap_or(0),
    })
}

/// Pairing: does this update carry the one-time code, sent by a person in
/// a private chat (not forwarded, recent)? Returns the chat id and a display
/// name for the owner to confirm. Accepts "/start CODE" (from the bot link)
/// or the bare code.
pub fn pair_match(update: &Value, code: &str, now_s: i64) -> Option<(i64, String)> {
    let m = update.get("message")?;
    let chat = &m["chat"];
    let id = chat["id"].as_i64()?;
    if chat["type"] != "private"
        || m["from"]["id"].as_i64() != Some(id)
        || m["from"]["is_bot"] == true
    {
        return None;
    }
    if m.get("forward_origin").is_some()
        || m.get("forward_from").is_some()
        || m.get("forward_date").is_some()
    {
        return None;
    }
    if now_s - m["date"].as_i64().unwrap_or(0) > 15 * 60 {
        return None;
    }
    let text = m["text"].as_str()?.trim();
    let got = text.strip_prefix("/start").map(str::trim).unwrap_or(text);
    if code.is_empty() || got != code {
        return None;
    }
    let first = m["from"]["first_name"].as_str().unwrap_or("").trim();
    let user = m["from"]["username"].as_str().map(|u| format!("@{u}"));
    let name: String = [Some(first.to_string()).filter(|x| !x.is_empty()), user]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .filter(|c| !c.is_control())
        .take(64)
        .collect();
    Some((
        id,
        if name.is_empty() {
            "Telegram user".into()
        } else {
            name
        },
    ))
}

/// Is this update an authorized, fresh, private, non-forwarded command?
pub fn authorized(update: &Value, chat_id: i64, now_s: i64) -> Option<String> {
    let m = update.get("message")?;
    let chat = &m["chat"];
    if chat["type"] != "private"
        || chat["id"].as_i64() != Some(chat_id)
        || m["from"]["id"].as_i64() != Some(chat_id)
    {
        return None;
    }
    if m.get("forward_origin").is_some()
        || m.get("forward_from").is_some()
        || m.get("forward_date").is_some()
    {
        return None;
    }
    if now_s - m["date"].as_i64().unwrap_or(0) > MAX_COMMAND_AGE_S {
        return None;
    }
    let text = m["text"].as_str()?.trim();
    let cmd = text.split_whitespace().next()?.split('@').next()?;
    cmd.starts_with('/').then(|| cmd.to_ascii_lowercase())
}

/// An authorized press on one of the bot's inline buttons: only from the
/// configured private chat, and only for a message in that chat.
/// Returns (callback id, data, message id).
pub fn authorized_callback(update: &Value, chat_id: i64) -> Option<(String, String, i64)> {
    let q = update.get("callback_query")?;
    let m = q.get("message")?;
    if q["from"]["id"].as_i64() != Some(chat_id)
        || m["chat"]["id"].as_i64() != Some(chat_id)
        || m["chat"]["type"] != "private"
    {
        return None;
    }
    let data = q["data"].as_str()?;
    if data.len() > 64
        || !data
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || ":_-".contains(c))
    {
        return None;
    }
    Some((
        q["id"].as_str()?.to_string(),
        data.to_string(),
        m["message_id"].as_i64()?,
    ))
}

fn btn(text: &str, data: &str) -> Value {
    json!({ "text": text, "callback_data": data })
}

/// The main menu keyboard.
pub fn home_keyboard(lang: Lang) -> Value {
    let fa = lang == Lang::Fa;
    let l = |en: &'static str, f: &'static str| if fa { f } else { en };
    json!({ "inline_keyboard": [
        [btn(l("📊 Status", "📊 وضعیت کلی"), "m:status"), btn(l("🖥 Server", "🖥 سرور"), "m:server")],
        [btn(l("🌐 Network", "🌐 شبکه"), "m:network"), btn(l("🗂 Panels", "🗂 پنل‌ها"), "m:panels")],
        [btn(l("🛰 Nodes", "🛰 نودها"), "m:nodes"), btn(l("🔗 Subscriptions", "🔗 اشتراک‌ها"), "m:subs")],
        [btn(l("🚨 Alerts", "🚨 هشدارها"), "m:alerts"), btn(l("📈 Today", "📈 گزارش امروز"), "m:today")],
        [btn(l("⚙️ Settings", "⚙️ تنظیمات"), "m:settings"), btn(l("🔄 Refresh", "🔄 بروزرسانی"), "m:home")],
    ]})
}

/// Keyboard under a screen: optional extra rows, then Refresh / Back / Home.
fn nav_keyboard(lang: Lang, extra: Vec<Vec<Value>>, refresh: &str, back: &str) -> Value {
    let fa = lang == Lang::Fa;
    let mut rows = extra;
    rows.push(vec![
        btn(
            if fa {
                "🔄 بروزرسانی"
            } else {
                "🔄 Refresh"
            },
            refresh,
        ),
        btn(
            if fa {
                "↩️ بازگشت"
            } else {
                "↩️ Back"
            },
            back,
        ),
        btn(if fa { "🏠 خانه" } else { "🏠 Home" }, "m:home"),
    ]);
    json!({ "inline_keyboard": rows })
}

mod cards;

/// One screen of the interactive menu: text and its keyboard. Read-only.
pub fn screen(
    c: &rusqlite::Connection,
    data: &str,
    observer: &str,
    interval_s: i64,
    lang: Lang,
) -> (String, Value) {
    use crate::incidents::messages::sanitize;
    let fa = lang == Lang::Fa;
    let now = UnixMillis::now().0;
    let parts: Vec<&str> = data.split(':').collect();
    match parts.as_slice() {
        ["m", "home"] | ["m"] => (
            if fa {
                format!("🤖 IVM · {}\nیک گزینه را انتخاب کنید:", sanitize(observer))
            } else {
                format!("🤖 IVM · {}\nChoose an option:", sanitize(observer))
            },
            home_keyboard(lang),
        ),
        ["m", "panels"] => {
            let sums = crate::web::panel_summaries(c, now);
            let mut lines = vec![if fa {
                "🗂 پنل‌ها".to_string()
            } else {
                "🗂 Panels".to_string()
            }];
            let mut rows = Vec::new();
            for s in sums.iter().take(20) {
                let name = sanitize(s["panel"]["name"].as_str().unwrap_or(""));
                let id = s["panel"]["id"].as_i64().unwrap_or(0);
                let ok = s["state"] == "ok";
                let n = &s["snapshot"]["nodes"];
                let nodes = n["total"].as_u64().map_or(String::new(), |t| {
                    format!(" · 🛰 {}/{t}", n["connected"].as_u64().unwrap_or(0))
                });
                let online = s["snapshot"]["users"]["online"]
                    .as_u64()
                    .map_or("—".into(), |v| v.to_string());
                lines.push(format!(
                    "{} {name} · 👥 {online}{nodes}",
                    if ok { "🟢" } else { "🔴" }
                ));
                rows.push(vec![btn(
                    &format!("{} {name}", if ok { "🟢" } else { "🔴" }),
                    &format!("p:{id}"),
                )]);
            }
            if sums.is_empty() {
                lines.push(if fa {
                    "پنلی متصل نیست.".into()
                } else {
                    "No panel connected.".into()
                });
            }
            (
                lines.join("\n"),
                nav_keyboard(lang, rows, "m:panels", "m:home"),
            )
        }
        ["m", "nodes"] => {
            let mut lines = vec![if fa {
                "🛰 نودها".to_string()
            } else {
                "🛰 Nodes".to_string()
            }];
            for s in crate::web::panel_summaries(c, now) {
                let pname = sanitize(s["panel"]["name"].as_str().unwrap_or(""));
                let list = s["snapshot"]["node_list"]
                    .as_array()
                    .cloned()
                    .unwrap_or_default();
                if list.is_empty() {
                    continue;
                }
                lines.push(format!("\n📡 {pname}"));
                for n in list.iter().take(30) {
                    lines.push(format!(
                        "{} {}",
                        state_icon(n["state"].as_str().unwrap_or("")),
                        sanitize(n["name"].as_str().unwrap_or(""))
                    ));
                }
            }
            if lines.len() == 1 {
                lines.push(if fa {
                    "پنل‌های متصل فهرست نودی گزارش نکرده‌اند.".into()
                } else {
                    "No connected panel reports a node list.".into()
                });
            }
            (
                lines.join("\n"),
                nav_keyboard(lang, vec![], "m:nodes", "m:home"),
            )
        }
        ["p", id] => {
            let id: i64 = id.parse().unwrap_or(0);
            let sums = crate::web::panel_summaries(c, now);
            let Some(s) = sums.iter().find(|s| s["panel"]["id"].as_i64() == Some(id)) else {
                return screen(c, "m:panels", observer, interval_s, lang);
            };
            let snap = &s["snapshot"];
            let u = &snap["users"];
            let g = |k: &str| u[k].as_u64().map_or("—".into(), |v| v.to_string());
            let mut lines = vec![
                format!("📡 {}", sanitize(s["panel"]["name"].as_str().unwrap_or(""))),
                format!(
                    "{} {}",
                    if s["state"] == "ok" { "🟢" } else { "🔴" },
                    if s["state"] == "ok" {
                        if fa { "متصل" } else { "Connected" }
                    } else if fa {
                        "مشکل در اتصال"
                    } else {
                        "Not connected"
                    }
                ),
                String::new(),
                format!(
                    "👥 {}: {}",
                    if fa { "آنلاین" } else { "Online" },
                    g("online")
                ),
                format!("✅ {}: {}", if fa { "فعال" } else { "Active" }, g("active")),
                format!(
                    "🔢 {}: {}",
                    if fa {
                        "کل کاربران"
                    } else {
                        "Total users"
                    },
                    g("total")
                ),
            ];
            let mut rows = Vec::new();
            if let Some(list) = snap["node_list"].as_array() {
                let on = list.iter().filter(|n| n["state"] == "online").count();
                lines.push(format!(
                    "🛰 {}: {on}/{}",
                    if fa { "نودها" } else { "Nodes" },
                    list.len()
                ));
                for n in list.iter().take(24) {
                    let nid = n["id"].as_str().unwrap_or("");
                    if nid.len() > 20 {
                        continue;
                    }
                    rows.push(vec![btn(
                        &format!(
                            "{} {}",
                            state_icon(n["state"].as_str().unwrap_or("")),
                            sanitize(n["name"].as_str().unwrap_or(""))
                        ),
                        &format!("n:{id}:{nid}"),
                    )]);
                }
            }
            (
                lines.join("\n"),
                nav_keyboard(lang, rows, &format!("p:{id}"), "m:panels"),
            )
        }
        ["n", pid, nid] => {
            let pid: i64 = pid.parse().unwrap_or(0);
            let pts = crate::panels::history(c, pid, now - 86_400_000).unwrap_or_default();
            let hist = crate::panels::node_history(&pts);
            let Some(h) = hist.iter().find(|h| h.id == *nid) else {
                return screen(c, &format!("p:{pid}"), observer, interval_s, lang);
            };
            let latest = pts
                .iter()
                .rev()
                .find_map(|p| p.snapshot.as_ref())
                .and_then(|s| s.node_list.iter().find(|n| n.id == *nid).cloned());
            let mut lines = vec![
                format!("🛰 {}", sanitize(&h.name)),
                format!("{} {}", state_icon(&h.state), state_word(&h.state, lang)),
            ];
            if let Some(d) = h.down_since_ms {
                lines.push(format!(
                    "⏳ {}: {}",
                    if fa { "مدت قطعی" } else { "Down for" },
                    crate::incidents::messages::duration((now - d) / 1000, lang)
                ));
            }
            if let Some(a) = h.availability {
                lines.push(format!(
                    "📶 {}: {a:.1}%",
                    if fa {
                        "دسترس‌پذیری ۲۴ ساعت"
                    } else {
                        "24 h availability"
                    }
                ));
            }
            lines.push(format!(
                "🔁 {}: {}",
                if fa {
                    "تغییر وضعیت در ۲۴ ساعت"
                } else {
                    "State changes in 24 h"
                },
                h.changes.len()
            ));
            if let Some(n) = latest {
                if let Some(cpu) = n.cpu_pct {
                    lines.push(format!("⚙️ CPU: {cpu:.1}%"));
                }
                if let (Some(u), Some(t)) = (n.mem_used, n.mem_total)
                    && t > 0
                {
                    lines.push(format!("🧠 RAM: {:.1}%", u as f64 / t as f64 * 100.0));
                }
                if let Some(m) = n.message {
                    lines.push(format!("ℹ️ {}", sanitize(&m)));
                }
            }
            (
                lines.join("\n"),
                nav_keyboard(lang, vec![], &format!("n:{pid}:{nid}"), &format!("p:{pid}")),
            )
        }
        ["m", "today"] => {
            let since = now - 86_400_000;
            let opened: i64 = c
                .query_row(
                    "SELECT COUNT(*) FROM incidents WHERE opened_ms >= ?1",
                    [since],
                    |r| r.get(0),
                )
                .unwrap_or(0);
            let resolved: i64 = c
                .query_row(
                    "SELECT COUNT(*) FROM incidents WHERE resolved_ms >= ?1",
                    [since],
                    |r| r.get(0),
                )
                .unwrap_or(0);
            let open = crate::incidents::list(c, true, 100)
                .unwrap_or_default()
                .len();
            let text = if fa {
                format!(
                    "📈 گزارش ۲۴ ساعت گذشته\n\n🔔 رخدادهای جدید: {opened}\n✅ برطرف‌شده: {resolved}\n🔴 باز در حال حاضر: {open}"
                )
            } else {
                format!(
                    "📈 Last 24 hours\n\n🔔 New incidents: {opened}\n✅ Resolved: {resolved}\n🔴 Open now: {open}"
                )
            };
            (text, nav_keyboard(lang, vec![], "m:today", "m:home"))
        }
        ["m", "settings"] => {
            let text = if fa {
                "⚙️ تنظیمات ربات (زبان، هشدارها، گزارش روزانه) از صفحه Alerts در داشبورد یا با فرمان sudo ivm تغییر می‌کند. این ربات فقط‌خواندنی است.".to_string()
            } else {
                "⚙️ Bot settings (language, alerts, daily summary) are changed on the dashboard's Alerts page or with sudo ivm. This bot is read-only.".to_string()
            };
            (text, nav_keyboard(lang, vec![], "m:settings", "m:home"))
        }
        ["m", "subs"] => cards::card(c, None, 0, now, lang),
        ["cfg", id, page] => cards::card(c, Some(id), page.parse().unwrap_or(0), now, lang),
        ["m", cmd] if ["status", "server", "network", "alerts"].contains(cmd) => {
            let text = answer(c, &format!("/{cmd}"), observer, interval_s, lang);
            (
                text,
                nav_keyboard(lang, vec![], &format!("m:{cmd}"), "m:home"),
            )
        }
        _ => screen(c, "m:home", observer, interval_s, lang),
    }
}

fn state_icon(s: &str) -> &'static str {
    match s {
        "online" => "🟢",
        "offline" => "🔴",
        "connecting" | "limited" => "🟠",
        "disabled" => "⚪",
        _ => "⚫",
    }
}

fn state_word(s: &str, lang: Lang) -> &'static str {
    let fa = lang == Lang::Fa;
    match s {
        "online" if fa => "آنلاین",
        "online" => "Online",
        "offline" if fa => "قطع",
        "offline" => "Offline",
        "connecting" if fa => "در حال اتصال",
        "connecting" => "Connecting",
        "limited" if fa => "محدود",
        "limited" => "Limited",
        "disabled" if fa => "غیرفعال",
        "disabled" => "Disabled",
        _ if fa => "نامشخص",
        _ => "Unknown",
    }
}

/// Alerts older than this were held back by an outage and are grouped.
const DELAYED_MS: i64 = 10 * 60_000;
/// Text budget of a grouped message; Telegram allows 4096 UTF-16 units.
const BACKLOG_CHARS: usize = 3600;

struct Delayed {
    id: i64,
    attempts: i64,
    payload: crate::incidents::Payload,
}

/// Delayed openings and recoveries that can go out together, oldest first.
/// Empty unless one of them is due. The others may still be in their own
/// retry pause, which one attempt for all replaces; silenced incidents keep
/// waiting. An entry is left out while an older one of its incident is.
fn delayed(c: &rusqlite::Connection, now: i64) -> Vec<Delayed> {
    type Row = (i64, Option<i64>, i64, bool, bool, String);
    let read = || -> rusqlite::Result<Vec<Row>> {
        let mut st = c.prepare(
            "SELECT o.id, o.incident_id, o.attempts, o.next_ms <= ?1,
                    o.kind IN ('open', 'recover') AND o.created_ms < ?2 AND (o.next_ms <= ?1
                      OR (o.attempts > 0 AND COALESCE(i.silence_until_ms, 0) <= ?1)),
                    o.payload
             FROM outbox o LEFT JOIN incidents i ON i.id = o.incident_id
             WHERE o.state = 'pending' ORDER BY o.id",
        )?;
        st.query_map([now, now - DELAYED_MS], |r| {
            Ok((
                r.get(0)?,
                r.get(1)?,
                r.get(2)?,
                r.get(3)?,
                r.get(4)?,
                r.get(5)?,
            ))
        })?
        .collect()
    };
    let mut out = Vec::new();
    let mut blocked = std::collections::HashSet::new();
    let mut any_due = false;
    for (id, incident, attempts, due, ready, payload) in read().unwrap_or_default() {
        let payload = serde_json::from_str(&payload).ok().filter(|_| ready);
        match (payload, incident) {
            (Some(payload), i) if i.is_none_or(|i| !blocked.contains(&i)) => {
                any_due |= due;
                out.push(Delayed {
                    id,
                    attempts,
                    payload,
                });
            }
            (_, Some(i)) => {
                blocked.insert(i);
            }
            _ => {}
        }
    }
    if any_due { out } else { Vec::new() }
}

/// Sends due outbox entries and answers private commands.
pub struct Bot {
    db: Arc<Mutex<Db>>,
    key: Arc<MasterKey>,
    observer: String,
    interval_s: i64,
    shutdown: tokio_util::sync::CancellationToken,
}

impl Bot {
    pub fn new(
        db: Arc<Mutex<Db>>,
        key: Arc<MasterKey>,
        observer: String,
        interval_s: i64,
        shutdown: tokio_util::sync::CancellationToken,
    ) -> Arc<Self> {
        Arc::new(Self {
            db,
            key,
            observer,
            interval_s,
            shutdown,
        })
    }

    fn load(&self) -> Option<(Settings, Link)> {
        let g = lock(&self.db);
        let s: Settings = crate::settings::get(g.connection(), SETTING)
            .ok()
            .flatten()?;
        if !s.enabled {
            return None;
        }
        Some((s, link(&g, &self.key)?))
    }

    /// Long-running delivery and polling loops; returns on shutdown.
    pub async fn run(self: Arc<Self>) {
        let me = self.clone();
        let sender = tokio::spawn(async move { me.send_loop().await });
        let me = self.clone();
        let poller = tokio::spawn(async move { me.poll_loop().await });
        self.shutdown.cancelled().await;
        sender.abort();
        poller.abort();
    }

    async fn send_loop(&self) {
        loop {
            let wait = match self.load() {
                Some((s, t)) => self.send_due(&s, &t).await,
                None => Duration::from_secs(5),
            };
            tokio::select! {
                () = self.shutdown.cancelled() => return,
                () = tokio::time::sleep(wait) => {}
            }
        }
    }

    /// Send what is due; returns how long to wait before the next round.
    pub async fn send_due(&self, s: &Settings, t: &Link) -> Duration {
        let now = UnixMillis::now().0;
        let (rows, open_rules) = {
            let g = lock(&self.db);
            let c = g.connection();
            let _ = crate::incidents::expire(c, now);
            let rows = crate::incidents::due(c, now, 20).unwrap_or_default();
            let open: Vec<String> = crate::incidents::list(c, true, 50)
                .unwrap_or_default()
                .into_iter()
                .map(|i| i.rule)
                .collect();
            (rows, open)
        };
        if rows.is_empty() {
            return Duration::from_secs(2);
        }
        let combined = open_rules.iter().any(|r| r == "host_cpu")
            && open_rules.iter().any(|r| r == "host_memory");
        let style = Style {
            lang: s.language,
            humor: s.humor,
            tz_min: s.tz_min(),
        };
        // Delivery was unavailable for a while: group old alerts into one
        // accurate summary instead of a burst (N04).
        let old = delayed(lock(&self.db).connection(), now);
        if old.len() >= 2 {
            let payloads: Vec<_> = old.iter().map(|r| r.payload.clone()).collect();
            let (summary, taken) =
                crate::incidents::messages::backlog(&payloads, s.language, BACKLOG_CHARS);
            let old = &old[..taken];
            let p = crate::incidents::Payload {
                kind: "summary".into(),
                incident: None,
                rule: String::new(),
                resource: String::new(),
                severity: "info".into(),
                observer: self.observer.clone(),
                at_ms: now,
                opened_ms: None,
                evidence: None,
                number: Some(old.len() as i64),
                text: Some(summary),
                source: None,
                explanation: None,
            };
            let text = render_html(&p, &style, false);
            match call(
                t,
                "sendMessage",
                &json!({ "chat_id": s.chat_id, "text": text, "parse_mode": "HTML" }),
                Duration::from_secs(15),
            )
            .await
            {
                Ok(_) => {
                    let g = lock(&self.db);
                    for r in old {
                        let _ = crate::incidents::mark(
                            g.connection(),
                            r.id,
                            "grouped",
                            None,
                            None,
                            now,
                        );
                    }
                    set_status(g.connection(), "ok", "delivered");
                }
                // One request carried them all: they share its outcome and
                // the next attempt, and stay one message.
                Err(e) => {
                    let ids: Vec<i64> = old.iter().map(|r| r.id).collect();
                    let attempts = old.iter().map(|r| r.attempts).max().unwrap_or(0);
                    return self.failed(&ids, attempts, &e);
                }
            }
            return MIN_SEND_GAP;
        }
        let r = &rows[0];
        let Ok(p) = serde_json::from_str::<crate::incidents::Payload>(&r.payload) else {
            let _ = crate::incidents::mark(
                lock(&self.db).connection(),
                r.id,
                "failed",
                Some("unreadable payload"),
                None,
                now,
            );
            return MIN_SEND_GAP;
        };
        if p.kind == "digest" && !s.daily_digest {
            let _ = crate::incidents::mark(
                lock(&self.db).connection(),
                r.id,
                "expired",
                Some("daily summary is turned off"),
                None,
                now,
            );
            return Duration::ZERO;
        }
        if p.kind == "milestone" && !s.milestones {
            let _ = crate::incidents::mark(
                lock(&self.db).connection(),
                r.id,
                "expired",
                Some("milestones are turned off"),
                None,
                now,
            );
            return Duration::ZERO;
        }
        let text = render_html(&p, &style, combined);
        match call(
            t,
            "sendMessage",
            &json!({ "chat_id": s.chat_id, "text": text, "parse_mode": "HTML", "disable_web_page_preview": true }),
            Duration::from_secs(15),
        )
        .await
        {
            Ok(_) => {
                let g = lock(&self.db);
                let _ = crate::incidents::mark(g.connection(), r.id, "delivered", None, None, now);
                set_status(g.connection(), "ok", "delivered");
                MIN_SEND_GAP
            }
            Err(e) => self.failed(&[r.id], r.attempts, &e),
        }
    }

    /// Record a failed send for every outbox entry it carried.
    fn failed(&self, ids: &[i64], attempts: i64, e: &TgError) -> Duration {
        let now = UnixMillis::now().0;
        let g = lock(&self.db);
        let c = g.connection();
        let (state, next) = match e {
            // May have been delivered: never resent automatically.
            TgError::Ambiguous => ("uncertain", None),
            TgError::Unauthorized | TgError::Refused(_) => ("pending", Some(now + 15 * 60_000)),
            TgError::RateLimited(s) => ("pending", Some(now + (*s as i64) * 1000)),
            _ => {
                // Exponential back-off with jitter, capped at 15 minutes.
                let base = (2_000i64 << attempts.clamp(0, 9)).min(900_000);
                let jitter =
                    i64::from(crate::secrets::random_bytes::<1>().map_or(0, |b| b[0])) * base / 512;
                ("pending", Some(now + base + jitter))
            }
        };
        for id in ids {
            let _ = crate::incidents::mark(c, *id, state, Some(&e.to_string()), next, now);
        }
        set_status(c, "error", &e.to_string());
        match e {
            TgError::RateLimited(s) => Duration::from_secs(*s),
            _ => Duration::from_secs(2),
        }
    }

    async fn poll_loop(&self) {
        let mut failures = 0u32;
        loop {
            let changed = proxy::CHANGED.notified();
            let round = async {
                let Some((s, t)) = self.load() else {
                    return Duration::from_secs(5);
                };
                let r = self.poll_once(&s, &t, 25).await;
                let g = lock(&self.db);
                let c = g.connection();
                match r {
                    Ok(()) => {
                        // Telegram answers again: an old error is over.
                        // A refused delivery (a blocked bot) is not.
                        let old = crate::settings::get::<Status>(c, SETTING_STATUS)
                            .ok()
                            .flatten();
                        if old.is_none_or(|s| {
                            s.state != "ok"
                                && (failures > 0
                                    || s.state == "conflict"
                                    || s.detail.starts_with("Telegram is unreachable")
                                    || s.detail.starts_with("Telegram proxy"))
                        }) {
                            set_status(c, "ok", "connected");
                        }
                        failures = 0;
                        Duration::from_millis(200)
                    }
                    Err(TgError::Conflict) => {
                        set_status(c, "conflict", &TgError::Conflict.to_string());
                        Duration::from_secs(60)
                    }
                    Err(e) => {
                        set_status(c, "error", &e.to_string());
                        failures = (failures + 1).min(4);
                        Duration::from_secs(15 << (failures - 1))
                    }
                }
            };
            // A changed proxy takes effect now, not after the long poll.
            tokio::select! {
                () = self.shutdown.cancelled() => return,
                () = changed => {}
                () = async {
                    let wait = round.await;
                    tokio::time::sleep(wait).await;
                } => {}
            }
        }
    }

    /// One getUpdates round. The offset is persisted before replying, so an
    /// update is never answered twice after a restart.
    pub async fn poll_once(&self, s: &Settings, t: &Link, timeout_s: u64) -> Result<(), TgError> {
        let offset: i64 = crate::settings::get(lock(&self.db).connection(), SETTING_OFFSET)
            .ok()
            .flatten()
            .unwrap_or(0);
        let updates = call(
            t,
            "getUpdates",
            &json!({ "offset": offset, "timeout": timeout_s, "allowed_updates": ["message", "callback_query"] }),
            Duration::from_secs(timeout_s + 10),
        )
        .await?;
        let list = updates.as_array().cloned().unwrap_or_default();
        let now_s = UnixMillis::now().0 / 1000;
        for u in list {
            let Some(id) = u["update_id"].as_i64() else {
                continue;
            };
            if id < offset {
                continue;
            }
            let _ = crate::settings::put(lock(&self.db).connection(), SETTING_OFFSET, &(id + 1));
            if let Some((qid, data, mid)) = authorized_callback(&u, s.chat_id) {
                let (text, kb) = {
                    let g = lock(&self.db);
                    screen(
                        g.connection(),
                        &data,
                        &self.observer,
                        self.interval_s,
                        s.language,
                    )
                };
                let _ = call(
                    t,
                    "answerCallbackQuery",
                    &json!({ "callback_query_id": qid }),
                    Duration::from_secs(10),
                )
                .await;
                // Edit the menu message in place instead of sending a new one.
                // "message is not modified" (an unchanged refresh) is harmless.
                let _ = call(
                    t,
                    "editMessageText",
                    &json!({ "chat_id": s.chat_id, "message_id": mid, "text": text, "reply_markup": kb, "disable_web_page_preview": true }),
                    Duration::from_secs(15),
                )
                .await;
                continue;
            }
            let Some(cmd) = authorized(&u, s.chat_id, now_s) else {
                continue;
            };
            let menu_cmd = match cmd.as_str() {
                "/start" | "/menu" => Some("m:home"),
                "/panels" => Some("m:panels"),
                "/nodes" => Some("m:nodes"),
                "/today" => Some("m:today"),
                "/subs" => Some("m:subs"),
                _ => None,
            };
            if let Some(key) = menu_cmd {
                let (text, kb) = {
                    let g = lock(&self.db);
                    screen(
                        g.connection(),
                        key,
                        &self.observer,
                        self.interval_s,
                        s.language,
                    )
                };
                call(
                    t,
                    "sendMessage",
                    &json!({ "chat_id": s.chat_id, "text": text, "reply_markup": kb, "disable_web_page_preview": true }),
                    Duration::from_secs(15),
                )
                .await?;
                continue;
            }
            let text = {
                let g = lock(&self.db);
                answer(
                    g.connection(),
                    &cmd,
                    &self.observer,
                    self.interval_s,
                    s.language,
                )
            };
            call(
                t,
                "sendMessage",
                &json!({ "chat_id": s.chat_id, "text": text, "disable_web_page_preview": true }),
                Duration::from_secs(15),
            )
            .await?;
        }
        Ok(())
    }
}

fn age(ms: Option<i64>, now: i64, lang: Lang) -> String {
    match ms {
        None => match lang {
            Lang::En => "no data".into(),
            Lang::Fa => "بدون داده".into(),
        },
        Some(t) => {
            let s = ((now - t) / 1000).max(0);
            match lang {
                Lang::En => format!(
                    "{} ago",
                    crate::incidents::messages::duration(s.max(60), lang)
                ),
                Lang::Fa => format!(
                    "{} پیش",
                    crate::incidents::messages::duration(s.max(60), lang)
                ),
            }
        }
    }
}

fn latest(c: &rusqlite::Connection, kind: &str, subject: &str) -> Option<(i64, f64)> {
    c.query_row(
        "SELECT x.ts_ms, x.value FROM samples x JOIN series s ON s.id = x.series_id WHERE s.kind = ?1 AND s.subject = ?2 AND x.value IS NOT NULL ORDER BY x.ts_ms DESC LIMIT 1",
        [kind, subject],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )
    .ok()
}

/// The nine read-only commands (N03). Labels are sanitized; no secrets.
pub fn answer(
    c: &rusqlite::Connection,
    cmd: &str,
    observer: &str,
    interval_s: i64,
    lang: Lang,
) -> String {
    use crate::incidents::messages::sanitize;
    let now = UnixMillis::now().0;
    let fa = lang == Lang::Fa;
    let t = |en: &str, f: &str| if fa { f.to_string() } else { en.to_string() };
    let fmt = |v: Option<f64>, unit: &str| v.map_or("—".to_string(), |x| format!("{x:.1}{unit}"));
    match cmd {
        "/start" => t(
            &format!(
                "IVM bot for {}. Read-only: it reports monitoring results and never changes anything. Send /help for commands.",
                sanitize(observer)
            ),
            &format!(
                "ربات IVM برای {}. فقط‌خواندنی است: نتایج پایش را گزارش می‌دهد و هیچ چیزی را تغییر نمی‌دهد. برای فهرست فرمان‌ها /help را بفرستید.",
                sanitize(observer)
            ),
        ),
        "/help" => t(
            "/menu – interactive menu\n/status – overall health\n/nodes – panel nodes\n/today – last 24 hours\n/server – CPU, memory, disk, I/O, uptime\n/network – target checks\n/panels – VPN panels\n/subs – configurations\n/alerts – open incidents\n/capacity – sustained pressure\nAll commands are read-only.",
            "/menu – منوی تعاملی\n/status – وضعیت کلی\n/nodes – نودهای پنل\n/today – ۲۴ ساعت گذشته\n/server – پردازنده، حافظه، دیسک، I/O، زمان کار\n/network – بررسی مقصدها\n/panels – پنل‌ها\n/subs – کانفیگ‌ها\n/alerts – رخدادهای باز\n/capacity – فشار پایدار\nهمه فرمان‌ها فقط‌خواندنی هستند.",
        ),
        "/status" => {
            let open = crate::incidents::list(c, true, 100).unwrap_or_default();
            let last = latest(c, "host.cpu.util", "cpu");
            let stale = last.is_none_or(|(ts, _)| now - ts > interval_s * 3000 + 5000);
            let head = match (open.is_empty(), stale) {
                (_, true) => t("Status: data is stale", "وضعیت: داده‌ها قدیمی هستند"),
                (true, false) => t("Status: healthy", "وضعیت: سالم"),
                (false, false) => t(
                    &format!("Status: {} open incident(s)", open.len()),
                    &format!("وضعیت: {} رخداد باز", open.len()),
                ),
            };
            format!(
                "{head}\n{}: {}\n{}: {}",
                t("Observer", "ناظر"),
                sanitize(observer),
                t("Last sample", "آخرین نمونه"),
                age(last.map(|x| x.0), now, lang)
            )
        }
        "/server" => {
            let cpu = latest(c, "host.cpu.util", "cpu").map(|x| x.1);
            let mem = latest(c, "host.mem.available_pct", "memory").map(|x| 100.0 - x.1);
            let disk = latest(c, "host.fs.used_pct", "/").map(|x| x.1);
            let io = latest(c, "host.psi.io_some", "io").map(|x| x.1);
            let up: Option<f64> = c.query_row("SELECT value FROM observations WHERE kind = 'host.uptime' AND value IS NOT NULL ORDER BY observed_at_ms DESC LIMIT 1", [], |r| r.get(0)).ok();
            format!(
                "{}: {}\n{}: {}\n{}: {}\n{}: {}\n{}: {}",
                t("CPU", "پردازنده"),
                fmt(cpu, "%"),
                t("Memory used", "حافظه مصرفی"),
                fmt(mem, "%"),
                t("Disk / used", "دیسک / مصرفی"),
                fmt(disk, "%"),
                t("I/O wait (PSI)", "انتظار I/O"),
                fmt(io, "%"),
                t("Uptime", "زمان کار"),
                up.map_or("—".into(), |s| crate::incidents::messages::duration(
                    s as i64, lang
                ))
            )
        }
        "/network" => {
            let mut lines = vec![t("Target checks (latest):", "بررسی مقصدها (آخرین):")];
            for tg in crate::targets::list(c)
                .unwrap_or_default()
                .into_iter()
                .filter(|x| x.enabled)
                .take(15)
            {
                for r in crate::targets::latest_results(c, tg.id).unwrap_or_default() {
                    lines.push(format!(
                        "{} {}: {}{}",
                        sanitize(&tg.name),
                        r.family,
                        r.outcome,
                        r.latency_ms
                            .map_or(String::new(), |l| format!(" {l:.0} ms"))
                    ));
                }
            }
            if lines.len() == 1 {
                lines.push(t("No approved targets yet.", "هنوز مقصدی تأیید نشده است."));
            }
            lines.join("\n")
        }
        "/panels" => {
            let mut lines = vec![t("Panels:", "پنل‌ها:")];
            for s in crate::web::panel_summaries(c, now) {
                let online = s["snapshot"]["users"]["online"]
                    .as_u64()
                    .map_or("—".into(), |n| n.to_string());
                let total = s["snapshot"]["users"]["total"]
                    .as_u64()
                    .map_or("—".into(), |n| n.to_string());
                lines.push(format!(
                    "{}: {} · {} {online} · {} {total}",
                    sanitize(s["panel"]["name"].as_str().unwrap_or("")),
                    s["state"].as_str().unwrap_or(""),
                    t("online", "آنلاین"),
                    t("users", "کاربر")
                ));
            }
            if lines.len() == 1 {
                lines.push(t("No panel connected.", "پنلی متصل نیست."));
            }
            lines.join("\n")
        }
        "/subs" => cards::card(c, None, 0, now, lang).0,
        "/alerts" => {
            let open = crate::incidents::list(c, true, 20).unwrap_or_default();
            if open.is_empty() {
                return t("No open incidents.", "رخداد بازی وجود ندارد.");
            }
            open.iter()
                .map(|i| {
                    let v = i.last_evidence.value.map_or(String::new(), |v| {
                        format!(" · {v} {}", i.last_evidence.unit)
                    });
                    format!(
                        "{} {} · {} · {}{v}",
                        i.code(),
                        i.severity,
                        sanitize(&i.resource),
                        crate::incidents::messages::duration((now - i.opened_ms) / 1000, lang)
                    )
                })
                .collect::<Vec<_>>()
                .join("\n")
        }
        "/capacity" => {
            let recs =
                crate::analysis::capacity(c, UnixMillis(now), interval_s).unwrap_or_default();
            let sustained: Vec<_> = recs.iter().filter(|r| r.severity == "warning").collect();
            if sustained.is_empty() {
                return t("No sustained pressure.", "فشار پایداری دیده نمی‌شود.");
            }
            sustained
                .iter()
                .map(|r| {
                    format!(
                        "{}: {}\n→ {}",
                        sanitize(&r.subject),
                        r.finding,
                        r.next_check
                    )
                })
                .collect::<Vec<_>>()
                .join("\n")
        }
        _ => t(
            "Unknown command. Send /help.",
            "فرمان ناشناخته. /help را بفرستید.",
        ),
    }
}

#[cfg(test)]
mod tests;
