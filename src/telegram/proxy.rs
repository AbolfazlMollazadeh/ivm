//! Optional outbound proxy for Telegram traffic, and only for Telegram.
//!
//! * The proxy carries a tunnel to the Bot API host; TLS to Telegram is
//!   still verified end to end, so the proxy never sees the bot token.
//! * The password is sealed in the secret store. Errors name the kind of
//!   failure only, never credentials or what the proxy answered.
//! * There is no fallback: when a proxy is enabled but unusable (or its
//!   password cannot be read), Telegram calls fail instead of going direct.

use super::*;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

pub const SETTING_PROXY: &str = "telegram_proxy";
pub const PROXY_PASSWORD_ID: &str = "telegram:proxy_password";
const PURPOSE: &str = "telegram-proxy-password";
const STEP: Duration = Duration::from_secs(if cfg!(test) { 3 } else { 10 });

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum ProxyKind {
    /// HTTP CONNECT over plain TCP.
    Http,
    /// HTTP CONNECT inside TLS; the proxy's certificate is verified.
    Https,
    /// SOCKS5; this server resolves the Telegram host name.
    Socks5,
    /// SOCKS5; the proxy resolves the Telegram host name.
    Socks5h,
}

impl ProxyKind {
    pub const ALL: [ProxyKind; 4] = [Self::Http, Self::Https, Self::Socks5, Self::Socks5h];
    pub fn label(self) -> &'static str {
        match self {
            Self::Http => "HTTP CONNECT",
            Self::Https => "HTTPS",
            Self::Socks5 => "SOCKS5",
            Self::Socks5h => "SOCKS5h (remote DNS)",
        }
    }
}

/// Stored without the password.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ProxySettings {
    pub enabled: bool,
    pub kind: ProxyKind,
    pub host: String,
    pub port: u16,
    #[serde(default)]
    pub username: String,
    /// A password is stored (sealed) for this proxy.
    #[serde(default)]
    pub has_password: bool,
}

impl ProxySettings {
    pub fn validate(&mut self) -> Result<(), &'static str> {
        let h = self.host.trim();
        let h = h
            .strip_prefix('[')
            .and_then(|x| x.strip_suffix(']'))
            .unwrap_or(h);
        self.host = h.to_ascii_lowercase();
        self.username = self.username.trim().to_string();
        if self.host.is_empty() {
            return Err("enter the proxy host name or IP address");
        }
        match self.host.parse::<std::net::IpAddr>() {
            Ok(ip) if !address_ok(ip) => return Err("this address cannot be a proxy"),
            Ok(_) => {}
            Err(_) => {
                if !host_ok(&self.host) {
                    return Err(
                        "enter only the host name or IP address, without https:// or a path",
                    );
                }
            }
        }
        if self.port == 0 {
            return Err("the port must be between 1 and 65535");
        }
        if self.username.len() > 255 || self.username.chars().any(char::is_control) {
            return Err("the user name is not valid");
        }
        if matches!(self.kind, ProxyKind::Http | ProxyKind::Https) && self.username.contains(':') {
            return Err("the user name of an HTTP proxy cannot contain a colon");
        }
        Ok(())
    }

    /// Same endpoint and account: only then may a stored password be reused.
    pub fn same_account(&self, o: &Self) -> bool {
        self.kind == o.kind
            && self.host == o.host
            && self.port == o.port
            && self.username == o.username
    }

    /// Where it connects, for status lines (no credentials).
    pub fn endpoint(&self) -> String {
        if self.host.contains(':') {
            format!("[{}]:{}", self.host, self.port)
        } else {
            format!("{}:{}", self.host, self.port)
        }
    }
}

pub fn password_ok(p: &str) -> bool {
    p.len() <= 255 && !p.chars().any(char::is_control)
}

fn host_ok(h: &str) -> bool {
    h.len() <= 253
        && h.split('.').all(|l| {
            !l.is_empty()
                && l.len() <= 63
                && !l.starts_with('-')
                && !l.ends_with('-')
                && l.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        })
}

/// Loopback and private proxies are normal (a local SOCKS client). Link-local
/// (cloud metadata), multicast and unspecified addresses are never proxies.
fn address_ok(ip: std::net::IpAddr) -> bool {
    match ip.to_canonical() {
        std::net::IpAddr::V4(v) => {
            !(v.is_link_local() || v.is_multicast() || v.is_broadcast() || v.octets()[0] == 0)
        }
        std::net::IpAddr::V6(v) => {
            !(v.is_multicast() || v.is_unspecified() || (v.segments()[0] & 0xffc0) == 0xfe80)
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ProxyError {
    #[error("the proxy rejected the user name or password")]
    Auth,
    #[error("the proxy connection timed out")]
    Timeout,
    #[error("the proxy host name could not be resolved")]
    Dns,
    #[error("the Telegram host name could not be resolved on this server; try SOCKS5h")]
    TargetDns,
    #[error("the proxy could not be reached ({0})")]
    Unreachable(String),
    #[error("the proxy's TLS certificate was not accepted ({0})")]
    Tls(String),
    #[error("the server at this address did not answer like a proxy of this type")]
    Protocol,
    #[error("the proxy could not open a connection to Telegram ({0})")]
    Refused(String),
    #[error("the stored proxy settings cannot be used; enter the proxy again")]
    Settings,
}

impl ProxyError {
    /// Stable code for the dashboard.
    pub fn code(&self) -> &'static str {
        match self {
            Self::Auth => "proxy_auth",
            Self::Timeout => "proxy_timeout",
            Self::Dns | Self::TargetDns => "dns",
            Self::Unreachable(_) => "proxy_unreachable",
            Self::Tls(_) => "proxy_tls",
            Self::Protocol => "proxy_protocol",
            Self::Refused(_) => "proxy_refused",
            Self::Settings => "proxy_settings",
        }
    }
}

#[derive(Clone)]
pub struct Proxy {
    pub settings: ProxySettings,
    pub password: Option<SecretString>,
}

/// How Telegram is reached.
#[derive(Clone)]
pub enum Route {
    Direct,
    Proxy(Box<Proxy>),
    /// A proxy is enabled but its stored settings or password are unusable.
    Broken,
}

/// The configured route. Unreadable settings are never treated as "direct".
pub fn route(db: &Db, key: &MasterKey) -> Route {
    match stored(db) {
        Ok(None) => Route::Direct,
        Ok(Some(s)) if !s.enabled => Route::Direct,
        Ok(Some(settings)) => match stored_password(db, key, &settings) {
            Ok(password) => Route::Proxy(Box::new(Proxy { settings, password })),
            Err(_) => Route::Broken,
        },
        Err(_) => Route::Broken,
    }
}

/// The stored proxy without its password. Settings that exist but cannot be
/// read are an error (`settings::get` alone would report "nothing stored").
pub fn stored(db: &Db) -> Result<Option<ProxySettings>, String> {
    let c = db.connection();
    if let Some(s) = crate::settings::get(c, SETTING_PROXY).map_err(|e| e.to_string())? {
        return Ok(Some(s));
    }
    let present: bool = c
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM settings WHERE key = ?1)",
            [SETTING_PROXY],
            |r| r.get(0),
        )
        .map_err(|e| e.to_string())?;
    if present {
        return Err(ProxyError::Settings.to_string());
    }
    Ok(None)
}

pub fn stored_password(
    db: &Db,
    key: &MasterKey,
    s: &ProxySettings,
) -> Result<Option<SecretString>, ProxyError> {
    if !s.has_password {
        return Ok(None);
    }
    SecretStore { key }
        .get(db, PROXY_PASSWORD_ID)
        .map(Some)
        .map_err(|_| ProxyError::Settings)
}

/// Fill in the stored password when the operator left the field empty, but
/// only for the same proxy and account.
pub fn with_stored_password(
    db: &Db,
    key: &MasterKey,
    mut settings: ProxySettings,
    entered: Option<SecretString>,
) -> Result<Proxy, ProxyError> {
    let password = match entered {
        Some(p) => Some(p),
        None => match stored(db).ok().flatten() {
            Some(old) if old.same_account(&settings) => stored_password(db, key, &old)?,
            _ => None,
        },
    };
    settings.has_password = password.is_some();
    Ok(Proxy { settings, password })
}

/// Store a proxy (password first, so the settings never name a missing one).
pub fn save(db: &mut Db, key: &MasterKey, p: &Proxy) -> Result<(), String> {
    let id = PROXY_PASSWORD_ID;
    if let Some(pw) = &p.password {
        SecretStore { key }
            .put(db, id, PURPOSE, pw)
            .map_err(|e| e.to_string())?;
    }
    crate::settings::put(db.connection(), SETTING_PROXY, &p.settings).map_err(|e| e.to_string())?;
    if p.password.is_none() {
        db.connection()
            .execute("DELETE FROM secrets WHERE id = ?1", [id])
            .map_err(|e| e.to_string())?;
    }
    CHANGED.notify_waiters();
    Ok(())
}

/// Switch the stored proxy on or off without changing it.
pub fn set_enabled(db: &Db, on: bool) -> Result<bool, String> {
    let Some(mut s) = stored(db)? else {
        return Ok(false);
    };
    s.enabled = on;
    crate::settings::put(db.connection(), SETTING_PROXY, &s).map_err(|e| e.to_string())?;
    CHANGED.notify_waiters();
    Ok(true)
}

/// Forget the proxy and its password: Telegram is reached directly.
pub fn remove(db: &Db) -> Result<(), String> {
    let c = db.connection();
    crate::settings::delete(c, SETTING_PROXY).map_err(|e| e.to_string())?;
    c.execute("DELETE FROM secrets WHERE id = ?1", [PROXY_PASSWORD_ID])
        .map_err(|e| e.to_string())?;
    CHANGED.notify_waiters();
    Ok(())
}

/// Wakes a running long poll so it reconnects with the new route.
pub static CHANGED: tokio::sync::Notify = tokio::sync::Notify::const_new();

// ------------------------------------------------------------------ dialing

pub trait Io: AsyncRead + AsyncWrite + Unpin + Send {}
impl<T: AsyncRead + AsyncWrite + Unpin + Send> Io for T {}

async fn step<T>(
    e: impl Into<TgError>,
    f: impl std::future::Future<Output = Result<T, TgError>>,
) -> Result<T, TgError> {
    match tokio::time::timeout(STEP, f).await {
        Ok(r) => r,
        Err(_) => Err(e.into()),
    }
}

async fn tcp(host: &str, port: u16) -> Result<tokio::net::TcpStream, ProxyError> {
    let addrs: Vec<_> = tokio::net::lookup_host((host, port))
        .await
        .map_err(|_| ProxyError::Dns)?
        .filter(|a| address_ok(a.ip()))
        .collect();
    if addrs.is_empty() {
        return Err(ProxyError::Dns);
    }
    tokio::net::TcpStream::connect(addrs.as_slice())
        .await
        .map_err(|e| ProxyError::Unreachable(e.kind().to_string()))
}

/// TLS with verified certificate and host name.
pub(super) async fn tls(
    host: &str,
    io: Box<dyn Io>,
) -> Result<tokio_rustls::client::TlsStream<Box<dyn Io>>, String> {
    let cfg = rustls::ClientConfig::builder_with_provider(crate::tls::provider())
        .with_safe_default_protocol_versions()
        .map_err(|e| e.to_string())?
        .with_root_certificates(roots())
        .with_no_client_auth();
    let name =
        rustls::pki_types::ServerName::try_from(host.to_string()).map_err(|_| "invalid name")?;
    tokio_rustls::TlsConnector::from(Arc::new(cfg))
        .connect(name, io)
        .await
        .map_err(|e| crate::probes::classify_tls(&e).to_string())
}

/// A byte stream to `host:port` (the Bot API host) along the route.
pub(super) async fn dial(route: &Route, host: &str, port: u16) -> Result<Box<dyn Io>, TgError> {
    match route {
        Route::Broken => Err(ProxyError::Settings.into()),
        Route::Direct => {
            step(TgError::Unreachable("connect timed out".into()), async {
                let addrs: Vec<_> = tokio::net::lookup_host((host, port))
                    .await
                    .map_err(|_| TgError::Unreachable("DNS resolution failed".into()))?
                    .collect();
                tokio::net::TcpStream::connect(addrs.as_slice())
                    .await
                    .map(|s| Box::new(s) as Box<dyn Io>)
                    .map_err(|e| TgError::Unreachable(e.kind().to_string()))
            })
            .await
        }
        Route::Proxy(p) => {
            step(ProxyError::Timeout, async {
                Ok(tunnel(p, host, port).await?)
            })
            .await
        }
    }
}

async fn tunnel(p: &Proxy, host: &str, port: u16) -> Result<Box<dyn Io>, ProxyError> {
    let s = &p.settings;
    let mut io: Box<dyn Io> = Box::new(tcp(&s.host, s.port).await?);
    if s.kind == ProxyKind::Https {
        io = Box::new(tls(&s.host, io).await.map_err(ProxyError::Tls)?);
    }
    let pw = p.password.as_ref().map_or("", |x| x.expose());
    match s.kind {
        ProxyKind::Http | ProxyKind::Https => {
            connect_http(&mut io, &s.username, pw, host, port).await?
        }
        ProxyKind::Socks5 | ProxyKind::Socks5h => {
            let ip = if s.kind == ProxyKind::Socks5 {
                Some(
                    tokio::net::lookup_host((host, port))
                        .await
                        .ok()
                        // Many SOCKS servers have no IPv6: prefer IPv4.
                        .and_then(|a| a.min_by_key(|a| a.is_ipv6()))
                        .ok_or(ProxyError::TargetDns)?
                        .ip(),
                )
            } else {
                None
            };
            connect_socks(&mut io, &s.username, pw, host, ip, port).await?
        }
    }
    Ok(io)
}

fn lost(e: std::io::Error) -> ProxyError {
    if e.kind() == std::io::ErrorKind::UnexpectedEof {
        ProxyError::Protocol
    } else {
        ProxyError::Unreachable(e.kind().to_string())
    }
}

async fn connect_http(
    io: &mut Box<dyn Io>,
    user: &str,
    pw: &str,
    host: &str,
    port: u16,
) -> Result<(), ProxyError> {
    use base64::Engine;
    let auth = if user.is_empty() {
        String::new()
    } else {
        let c = base64::engine::general_purpose::STANDARD.encode(format!("{user}:{pw}"));
        format!("Proxy-Authorization: Basic {c}\r\n")
    };
    io.write_all(
        format!("CONNECT {host}:{port} HTTP/1.1\r\nHost: {host}:{port}\r\n{auth}\r\n").as_bytes(),
    )
    .await
    .map_err(lost)?;
    io.flush().await.map_err(lost)?;
    // Byte by byte: nothing after the header belongs to this function.
    let mut head = Vec::with_capacity(256);
    while !head.ends_with(b"\r\n\r\n") {
        if head.len() >= 8192 {
            return Err(ProxyError::Protocol);
        }
        head.push(io.read_u8().await.map_err(lost)?);
        if head.len() == 5 && head != b"HTTP/" {
            return Err(ProxyError::Protocol);
        }
    }
    let status = std::str::from_utf8(&head)
        .ok()
        .and_then(|h| h.split_whitespace().nth(1)?.parse::<u16>().ok())
        .ok_or(ProxyError::Protocol)?;
    match status {
        200..=299 => Ok(()),
        401 | 407 => Err(ProxyError::Auth),
        s => Err(ProxyError::Refused(format!("HTTP {s}"))),
    }
}

async fn connect_socks(
    io: &mut Box<dyn Io>,
    user: &str,
    pw: &str,
    host: &str,
    ip: Option<std::net::IpAddr>,
    port: u16,
) -> Result<(), ProxyError> {
    let hello: &[u8] = if user.is_empty() {
        &[5, 1, 0]
    } else {
        &[5, 2, 0, 2]
    };
    io.write_all(hello).await.map_err(lost)?;
    io.flush().await.map_err(lost)?;
    let mut r = [0u8; 2];
    io.read_exact(&mut r).await.map_err(lost)?;
    if r[0] != 5 {
        return Err(ProxyError::Protocol);
    }
    match r[1] {
        0 => {}
        2 if !user.is_empty() => {
            let mut m = vec![1, user.len() as u8];
            m.extend_from_slice(user.as_bytes());
            m.push(pw.len() as u8);
            m.extend_from_slice(pw.as_bytes());
            io.write_all(&m).await.map_err(lost)?;
            io.flush().await.map_err(lost)?;
            // Some servers close instead of answering a wrong password.
            io.read_exact(&mut r).await.map_err(|_| ProxyError::Auth)?;
            if r[1] != 0 {
                return Err(ProxyError::Auth);
            }
        }
        // No acceptable method: the proxy wants credentials.
        2 | 0xff => return Err(ProxyError::Auth),
        _ => return Err(ProxyError::Protocol),
    }
    let mut m = vec![5, 1, 0];
    match ip {
        Some(std::net::IpAddr::V4(v)) => {
            m.push(1);
            m.extend_from_slice(&v.octets());
        }
        Some(std::net::IpAddr::V6(v)) => {
            m.push(4);
            m.extend_from_slice(&v.octets());
        }
        None => {
            m.push(3);
            m.push(host.len() as u8);
            m.extend_from_slice(host.as_bytes());
        }
    }
    m.extend_from_slice(&port.to_be_bytes());
    io.write_all(&m).await.map_err(lost)?;
    io.flush().await.map_err(lost)?;
    let mut r = [0u8; 4];
    io.read_exact(&mut r).await.map_err(lost)?;
    if r[0] != 5 {
        return Err(ProxyError::Protocol);
    }
    if r[1] != 0 {
        return Err(ProxyError::Refused(
            match r[1] {
                2 => "not allowed by the proxy rules",
                3 => "network unreachable",
                4 => "host unreachable",
                5 => "connection refused",
                6 => "timed out",
                _ => "general failure",
            }
            .into(),
        ));
    }
    let skip = match r[3] {
        1 => 4,
        4 => 16,
        3 => usize::from(io.read_u8().await.map_err(lost)?),
        _ => return Err(ProxyError::Protocol),
    };
    let mut rest = vec![0u8; skip + 2];
    io.read_exact(&mut rest).await.map_err(lost)?;
    Ok(())
}

// ------------------------------------------------------------------ testing

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct TestReport {
    /// ok | reachable (no bot token stored yet)
    pub state: &'static str,
    /// Time to open the tunnel to Telegram, measured now.
    pub tunnel_ms: f64,
    /// Time of one whole Bot API request, measured now.
    pub telegram_ms: f64,
}

fn ms(t: std::time::Instant) -> f64 {
    (t.elapsed().as_secs_f64() * 10_000.0).round() / 10.0
}

/// Open a tunnel to the Bot API host and close it again.
pub async fn test_tunnel(route: &Route) -> Result<f64, TgError> {
    let (host, port) = api_host()?;
    let t = std::time::Instant::now();
    dial(route, &host, port).await?;
    Ok(ms(t))
}

/// Tunnel, verified TLS and one harmless `getMe`. Without a stored token,
/// only the TLS connection to Telegram is verified.
pub async fn test(route: &Route, token: Option<SecretString>) -> Result<TestReport, TgError> {
    let tunnel_ms = test_tunnel(route).await?;
    let t = std::time::Instant::now();
    let state = match token {
        Some(token) => {
            let link = Link {
                token,
                route: route.clone(),
            };
            call(&link, "getMe", &json!({}), Duration::from_secs(15)).await?;
            "ok"
        }
        None => {
            let (host, port) = api_host()?;
            let io = dial(route, &host, port).await?;
            step(TgError::Unreachable("TLS timed out".into()), async {
                tls(&host, io)
                    .await
                    .map_err(|e| TgError::Unreachable(format!("TLS: {e}")))
            })
            .await?;
            "reachable"
        }
    };
    Ok(TestReport {
        state,
        tunnel_ms,
        telegram_ms: ms(t),
    })
}
