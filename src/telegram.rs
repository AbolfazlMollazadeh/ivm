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
use crate::incidents::messages::{Lang, Style, render};
use crate::redact::SecretString;
use crate::secrets::{MasterKey, SecretStore};
use crate::storage::Db;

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
}

fn api_base() -> String {
    #[cfg(test)]
    if let Some(u) = tests::TEST_API.get() {
        return u.clone();
    }
    "https://api.telegram.org".into()
}

fn roots() -> rustls::RootCertStore {
    #[allow(unused_mut)]
    let mut r = crate::probes::tls_roots();
    #[cfg(test)]
    if let Some(p) = tests::TEST_CA.get() {
        for c in
            rustls_pemfile::certs(&mut std::fs::read(p).unwrap_or_default().as_slice()).flatten()
        {
            let _ = r.add(c);
        }
    }
    r
}

/// One Bot API call. Errors never contain the URL (it holds the token).
pub async fn call(
    token: &SecretString,
    method: &str,
    body: &Value,
    timeout: Duration,
) -> Result<Value, TgError> {
    let base = api_base();
    let rest = base
        .strip_prefix("https://")
        .ok_or_else(|| TgError::Unreachable("API base must be HTTPS".into()))?;
    let (host, port) = match rest.split_once(':') {
        Some((h, p)) => (
            h.to_string(),
            p.trim_end_matches('/').parse().unwrap_or(443),
        ),
        None => (rest.trim_end_matches('/').to_string(), 443u16),
    };
    let connect = async {
        let tcp = tokio::net::TcpStream::connect((host.as_str(), port))
            .await
            .map_err(|e| TgError::Unreachable(e.kind().to_string()))?;
        let cfg = rustls::ClientConfig::builder_with_provider(crate::tls::provider())
            .with_safe_default_protocol_versions()
            .map_err(|e| TgError::Unreachable(e.to_string()))?
            .with_root_certificates(roots())
            .with_no_client_auth();
        let name = rustls::pki_types::ServerName::try_from(host.clone())
            .map_err(|_| TgError::Unreachable("invalid API host".into()))?;
        let tls = tokio_rustls::TlsConnector::from(Arc::new(cfg))
            .connect(name, tcp)
            .await
            .map_err(|e| {
                TgError::Unreachable(format!("TLS: {}", crate::probes::classify_tls(&e)))
            })?;
        hyper::client::conn::http1::handshake(hyper_util::rt::TokioIo::new(tls))
            .await
            .map_err(|_| TgError::Unreachable("HTTP handshake failed".into()))
    };
    let (mut send, conn) = tokio::time::timeout(Duration::from_secs(10), connect)
        .await
        .map_err(|_| TgError::Unreachable("connect timed out".into()))??;
    let driver = tokio::spawn(conn);
    let req = hyper::Request::post(format!("/bot{}/{method}", token.expose()))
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
    token: &SecretString,
    chat_id: i64,
    observer: &str,
    lang: Lang,
) -> Result<SetupResult, TgError> {
    let t = Duration::from_secs(15);
    let me = call(token, "getMe", &json!({}), t).await?;
    if me["is_bot"] != true {
        return Err(TgError::Refused(
            "the token does not belong to a bot".into(),
        ));
    }
    let hook = call(token, "getWebhookInfo", &json!({}), t).await?;
    if hook["url"].as_str().is_some_and(|u| !u.is_empty()) {
        return Err(TgError::Conflict);
    }
    if chat_id <= 0 {
        return Err(TgError::Refused(
            "use the numeric ID of your private chat (a positive number)".into(),
        ));
    }
    let chat = call(token, "getChat", &json!({ "chat_id": chat_id }), t).await?;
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
    };
    let text = render(&p, &Style { lang, humor: false }, false);
    let sent = call(
        token,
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

    fn load(&self) -> Option<(Settings, SecretString)> {
        let g = lock(&self.db);
        let s: Settings = crate::settings::get(g.connection(), SETTING)
            .ok()
            .flatten()?;
        if !s.enabled {
            return None;
        }
        Some((s, token(&g, &self.key)?))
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
    pub async fn send_due(&self, s: &Settings, t: &SecretString) -> Duration {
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
        };
        // Delivery was unavailable for a while: group old entries into one
        // accurate summary instead of a burst (N04).
        let old: Vec<_> = rows
            .iter()
            .filter(|r| now - r.created_ms > 10 * 60_000)
            .collect();
        if old.len() >= 5 {
            let mut lines = Vec::new();
            for r in &old {
                if let Ok(p) = serde_json::from_str::<crate::incidents::Payload>(&r.payload) {
                    lines.push(
                        render(
                            &p,
                            &Style {
                                lang: s.language,
                                humor: false,
                            },
                            false,
                        )
                        .lines()
                        .next()
                        .unwrap_or("")
                        .to_string(),
                    );
                }
            }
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
                text: Some(lines.join("\n")),
            };
            let text = render(&p, &style, false);
            match call(
                t,
                "sendMessage",
                &json!({ "chat_id": s.chat_id, "text": text }),
                Duration::from_secs(15),
            )
            .await
            {
                Ok(_) => {
                    let g = lock(&self.db);
                    for r in &old {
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
                Err(e) => return self.failed(old[0].id, old[0].attempts, &e),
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
        let text = render(&p, &style, combined);
        match call(
            t,
            "sendMessage",
            &json!({ "chat_id": s.chat_id, "text": text, "disable_web_page_preview": true }),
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
            Err(e) => self.failed(r.id, r.attempts, &e),
        }
    }

    fn failed(&self, id: i64, attempts: i64, e: &TgError) -> Duration {
        let now = UnixMillis::now().0;
        let g = lock(&self.db);
        let c = g.connection();
        match e {
            // May have been delivered: never resent automatically.
            TgError::Ambiguous => {
                let _ = crate::incidents::mark(c, id, "uncertain", Some(&e.to_string()), None, now);
            }
            TgError::Unauthorized | TgError::Refused(_) => {
                let _ = crate::incidents::mark(
                    c,
                    id,
                    "pending",
                    Some(&e.to_string()),
                    Some(now + 15 * 60_000),
                    now,
                );
            }
            TgError::RateLimited(s) => {
                let _ = crate::incidents::mark(
                    c,
                    id,
                    "pending",
                    Some(&e.to_string()),
                    Some(now + (*s as i64) * 1000),
                    now,
                );
                set_status(c, "error", &e.to_string());
                return Duration::from_secs(*s);
            }
            _ => {
                // Exponential back-off with jitter, capped at 15 minutes.
                let base = (2_000i64 << attempts.clamp(0, 9)).min(900_000);
                let jitter =
                    i64::from(crate::secrets::random_bytes::<1>().map_or(0, |b| b[0])) * base / 512;
                let _ = crate::incidents::mark(
                    c,
                    id,
                    "pending",
                    Some(&e.to_string()),
                    Some(now + base + jitter),
                    now,
                );
            }
        }
        set_status(c, "error", &e.to_string());
        Duration::from_secs(2)
    }

    async fn poll_loop(&self) {
        loop {
            let wait = match self.load() {
                Some((s, t)) => match self.poll_once(&s, &t, 25).await {
                    Ok(()) => Duration::from_millis(200),
                    Err(TgError::Conflict) => {
                        set_status(
                            lock(&self.db).connection(),
                            "conflict",
                            &TgError::Conflict.to_string(),
                        );
                        Duration::from_secs(60)
                    }
                    Err(e) => {
                        set_status(lock(&self.db).connection(), "error", &e.to_string());
                        Duration::from_secs(15)
                    }
                },
                None => Duration::from_secs(5),
            };
            tokio::select! {
                () = self.shutdown.cancelled() => return,
                () = tokio::time::sleep(wait) => {}
            }
        }
    }

    /// One getUpdates round. The offset is persisted before replying, so an
    /// update is never answered twice after a restart.
    pub async fn poll_once(
        &self,
        s: &Settings,
        t: &SecretString,
        timeout_s: u64,
    ) -> Result<(), TgError> {
        let offset: i64 = crate::settings::get(lock(&self.db).connection(), SETTING_OFFSET)
            .ok()
            .flatten()
            .unwrap_or(0);
        let updates = call(
            t,
            "getUpdates",
            &json!({ "offset": offset, "timeout": timeout_s, "allowed_updates": ["message"] }),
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
            let Some(cmd) = authorized(&u, s.chat_id, now_s) else {
                continue;
            };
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
            "/status – overall health\n/server – CPU, memory, disk, I/O, uptime\n/network – target checks\n/panels – VPN panels\n/subs – configurations\n/alerts – open incidents\n/capacity – sustained pressure\nAll commands are read-only.",
            "/status – وضعیت کلی\n/server – پردازنده، حافظه، دیسک، I/O، زمان کار\n/network – بررسی مقصدها\n/panels – پنل‌ها\n/subs – کانفیگ‌ها\n/alerts – رخدادهای باز\n/capacity – فشار پایدار\nهمه فرمان‌ها فقط‌خواندنی هستند.",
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
        "/subs" => {
            let mut lines = vec![t("Configurations:", "کانفیگ‌ها:")];
            for row in crate::subs::configs(c, None, false)
                .unwrap_or_default()
                .into_iter()
                .take(25)
            {
                let h = crate::subs::health(c, &row.id, now, 86_400_000).ok();
                let out = h
                    .as_ref()
                    .and_then(|h| h.last_outcome.clone())
                    .unwrap_or_else(|| t("not tested", "آزمون‌نشده"));
                let stage = h
                    .as_ref()
                    .and_then(|h| h.failed_stage)
                    .map_or(String::new(), |s| format!(" ({} {s})", t("stage", "مرحله")));
                lines.push(format!("{}: {out}{stage}", row.label));
            }
            if lines.len() == 1 {
                lines.push(t("No subscription yet.", "هنوز اشتراکی ثبت نشده است."));
            }
            lines.join("\n")
        }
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
