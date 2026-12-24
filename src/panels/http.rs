//! A deliberately small HTTPS client for remote panel APIs (P01, P03).
//!
//! * HTTPS only, to the one origin the operator entered (scheme, host, port
//!   and base path). Redirects are never followed.
//! * Each adapter declares the exact operations it may send; anything else is
//!   refused before a byte leaves the host. HTTP method alone does not prove
//!   read-only behaviour, so the allowlist names each operation.
//! * Deadlines, a response-size limit and no credential forwarding: cookies
//!   and bearer tokens go only to the configured origin.
//! * Every sent operation is recorded without query, body or base path, so
//!   tests and evidence can prove what was (and was not) requested.

use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;
use std::time::{Duration, Instant};

use http_body_util::{BodyExt, Full, Limited};
use hyper::body::Bytes;
use hyper::{Method, Request, StatusCode};

use super::PanelError;
use crate::redact::SecretString;

/// Largest response body accepted from a panel.
pub const BODY_LIMIT: usize = 4 * 1024 * 1024;
/// Deadline for one request, including DNS, TCP, TLS and the body.
pub const REQUEST_TIMEOUT: Duration = Duration::from_secs(12);

/// The operator-entered panel address: `https://host[:port]/base/path/`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Origin {
    pub host: String,
    pub port: u16,
    /// Always starts and ends with `/`.
    pub base_path: String,
}

impl Origin {
    pub fn parse(url: &str) -> Result<Self, PanelError> {
        let bad = |why: &str| PanelError::InvalidUrl(why.into());
        let url = url.trim();
        let rest = url
            .strip_prefix("https://")
            .ok_or_else(|| bad("the panel address must start with https://"))?;
        if rest.contains(['?', '#', '@', ' ', '\\']) {
            return Err(bad(
                "remove any query, fragment, user name or spaces from the address",
            ));
        }
        let (authority, path) = match rest.find('/') {
            Some(i) => (&rest[..i], &rest[i..]),
            None => (rest, "/"),
        };
        let (host, port) = if let Some(v6) = authority.strip_prefix('[') {
            let end = v6.find(']').ok_or_else(|| bad("unclosed IPv6 bracket"))?;
            let host = &v6[..end];
            host.parse::<std::net::Ipv6Addr>()
                .map_err(|_| bad("invalid IPv6 address"))?;
            let port = match &v6[end + 1..] {
                "" => 443,
                p => p
                    .strip_prefix(':')
                    .and_then(|p| p.parse().ok())
                    .ok_or_else(|| bad("invalid port"))?,
            };
            (host.to_string(), port)
        } else {
            match authority.rsplit_once(':') {
                Some((h, p)) => (h.to_string(), p.parse().map_err(|_| bad("invalid port"))?),
                None => (authority.to_string(), 443),
            }
        };
        if host.is_empty() || port == 0 {
            return Err(bad("missing host or port"));
        }
        if host.parse::<IpAddr>().is_err()
            && !host
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '.')
        {
            return Err(bad("invalid host name"));
        }
        if path.contains("..") || path.contains("//") {
            return Err(bad("invalid base path"));
        }
        let mut base_path = path.to_string();
        if !base_path.ends_with('/') {
            base_path.push('/');
        }
        Ok(Self {
            host: host.to_ascii_lowercase(),
            port,
            base_path,
        })
    }

    /// The address as shown to the operator. The base path of some panels
    /// (3X-UI) is part of their access control, so it is only shown masked.
    pub fn display_masked(&self) -> String {
        let host = if self.host.contains(':') {
            format!("[{}]", self.host)
        } else {
            self.host.clone()
        };
        let path = if self.base_path == "/" { "/" } else { "/…/" };
        format!("https://{host}:{}{path}", self.port)
    }

    fn host_header(&self) -> String {
        let h = if self.host.contains(':') {
            format!("[{}]", self.host)
        } else {
            self.host.clone()
        };
        if self.port == 443 {
            h
        } else {
            format!("{h}:{}", self.port)
        }
    }
}

/// One permitted operation, relative to the base path.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Allowed {
    pub method: &'static str,
    pub path: &'static str,
    /// Why this operation is safe: shown in the evidence matrix.
    pub semantics: &'static str,
}

#[derive(Debug, Clone, serde::Serialize, PartialEq, Eq)]
pub struct OpRecord {
    pub method: String,
    /// Relative to the (unlogged) base path.
    pub path: String,
    pub status: Option<u16>,
}

pub enum Body {
    Empty,
    /// `application/x-www-form-urlencoded`; values are percent-encoded here.
    Form(Vec<(&'static str, SecretString)>),
    Json(&'static str),
    /// JSON object of string fields; values may be secrets.
    JsonFields(Vec<(&'static str, SecretString)>),
    /// A built JSON document (server-node heartbeats; never panel secrets).
    Value(serde_json::Value),
}

pub struct Response {
    pub status: StatusCode,
    pub set_cookies: Vec<String>,
    pub body: Bytes,
}

pub struct Client {
    origin: Origin,
    tls: Arc<rustls::ClientConfig>,
    allow: &'static [Allowed],
    /// Generic adapter: reviewed GET-only paths (relative to the base path).
    pub get_paths: Vec<String>,
    /// Generic adapter: API token in a named header.
    pub api_header: Option<(String, SecretString)>,
    /// Owner-approved internal ranges; others private/loopback are refused.
    pub allow_private: Vec<ipnet::IpNet>,
    pub cookie: Option<SecretString>,
    pub bearer: Option<SecretString>,
    /// `Origin` header for POSTs to an IVM Mother server (its CSRF guard).
    pub origin_header: Option<String>,
    /// Response size cap; panels use `BODY_LIMIT`.
    pub body_limit: usize,
    /// Whole-request timeout; panels use `REQUEST_TIMEOUT`.
    pub timeout: Duration,
    pub log: Vec<OpRecord>,
    /// How long the last TCP connect took, in microseconds: one round trip
    /// to the server. 0 = not measured.
    connect_us: std::sync::atomic::AtomicU32,
}

impl Client {
    pub fn new(
        origin: Origin,
        ca_pem: Option<&str>,
        allow: &'static [Allowed],
    ) -> Result<Self, PanelError> {
        let roots = match ca_pem {
            Some(pem) => {
                let mut store = rustls::RootCertStore::empty();
                for c in crate::pem::certs(&mut pem.as_bytes()) {
                    let c = c.map_err(|e| PanelError::InvalidUrl(format!("CA file: {e}")))?;
                    store
                        .add(c)
                        .map_err(|e| PanelError::InvalidUrl(format!("CA certificate: {e}")))?;
                }
                if store.is_empty() {
                    return Err(PanelError::InvalidUrl(
                        "the CA file contains no certificate".into(),
                    ));
                }
                store
            }
            None => crate::probes::tls_roots(),
        };
        let tls = rustls::ClientConfig::builder_with_provider(crate::tls::provider())
            .with_safe_default_protocol_versions()
            .map_err(|e| PanelError::Transport(e.to_string()))?
            .with_root_certificates(roots)
            .with_no_client_auth();
        Ok(Self::with_tls(origin, Arc::new(tls), allow))
    }

    /// A client with a prepared TLS configuration (a pinned trust anchor).
    pub fn with_tls(
        origin: Origin,
        tls: Arc<rustls::ClientConfig>,
        allow: &'static [Allowed],
    ) -> Self {
        Self {
            origin,
            tls,
            allow,
            get_paths: Vec::new(),
            api_header: None,
            allow_private: Vec::new(),
            cookie: None,
            bearer: None,
            origin_header: None,
            body_limit: BODY_LIMIT,
            timeout: REQUEST_TIMEOUT,
            log: Vec::new(),
            connect_us: Default::default(),
        }
    }

    /// Round-trip time of the last TCP connect, taken once.
    pub fn take_rtt_ms(&self) -> Option<f64> {
        let us = self
            .connect_us
            .swap(0, std::sync::atomic::Ordering::Relaxed);
        (us > 0).then(|| f64::from(us) / 1000.0)
    }

    /// Whether `method path` is on this client's allowlist.
    pub fn allows(&self, method: &str, path: &str) -> bool {
        self.allow
            .iter()
            .any(|a| a.method == method && a.path == path)
    }

    pub fn origin(&self) -> &Origin {
        &self.origin
    }

    pub async fn send(
        &mut self,
        method: &str,
        path: &str,
        body: Body,
    ) -> Result<Response, PanelError> {
        if !self
            .allow
            .iter()
            .any(|a| a.method == method && a.path == path)
            && !(method == "GET" && self.get_paths.iter().any(|p| p == path))
        {
            return Err(PanelError::Refused(format!(
                "{method} {path} is not an allowed read operation"
            )));
        }
        // The log is read after one series of requests, never longer.
        if self.log.len() >= 256 {
            self.log.clear();
        }
        let rec = self.log.len();
        self.log.push(OpRecord {
            method: method.into(),
            path: path.into(),
            status: None,
        });
        let r = tokio::time::timeout(self.timeout, self.exchange(method, path, body))
            .await
            .unwrap_or(Err(PanelError::Timeout))?;
        self.log[rec].status = Some(r.status.as_u16());
        if r.status.is_redirection() {
            return Err(PanelError::Redirect);
        }
        if r.status == StatusCode::TOO_MANY_REQUESTS {
            return Err(PanelError::Throttled);
        }
        Ok(r)
    }

    /// A verified TLS connection to the configured origin.
    pub(super) async fn connect(
        &self,
    ) -> Result<tokio_rustls::client::TlsStream<tokio::net::TcpStream>, PanelError> {
        // Every permitted address is tried in turn, but only for the TCP
        // connect: nothing has been sent yet, so no request is replayed. The
        // TLS name and Host stay those of the configured origin, and the
        // whole exchange stays inside the one request timeout.
        let addrs = self.resolve().await?;
        let per =
            self.timeout.min(REQUEST_TIMEOUT) / u32::try_from(addrs.len().clamp(1, 4)).unwrap_or(1);
        let mut last = PanelError::Transport("connect: no address".into());
        let mut tcp = None;
        for addr in addrs.iter().take(4) {
            let t0 = std::time::Instant::now();
            match tokio::time::timeout(per, tokio::net::TcpStream::connect(*addr)).await {
                Ok(Ok(t)) => {
                    let us = u32::try_from(t0.elapsed().as_micros()).unwrap_or(u32::MAX);
                    self.connect_us
                        .store(us.max(1), std::sync::atomic::Ordering::Relaxed);
                    tcp = Some(t);
                    break;
                }
                Ok(Err(e)) => last = PanelError::Transport(format!("connect: {}", e.kind())),
                Err(_) => last = PanelError::Timeout,
            }
        }
        let Some(tcp) = tcp else { return Err(last) };
        let name = rustls::pki_types::ServerName::try_from(self.origin.host.clone())
            .map_err(|_| PanelError::InvalidUrl("invalid host name".into()))?;
        tokio_rustls::TlsConnector::from(self.tls.clone())
            .connect(name, tcp)
            .await
            .map_err(|e| match crate::probes::classify_tls(&e) {
                "tls_handshake_failed" => PanelError::Transport(format!("TLS: {e}")),
                code => PanelError::Certificate(code.into()),
            })
    }

    async fn exchange(&self, method: &str, path: &str, body: Body) -> Result<Response, PanelError> {
        let tls = self.connect().await?;
        let (mut sender, conn) =
            hyper::client::conn::http1::handshake(hyper_util::rt::TokioIo::new(tls))
                .await
                .map_err(|e| PanelError::Transport(e.to_string()))?;
        let driver = tokio::spawn(conn);
        let _abort = AbortOnDrop(driver);

        let uri = format!("{}{}", self.origin.base_path, path);
        let mut req = Request::builder()
            .method(
                Method::from_bytes(method.as_bytes())
                    .map_err(|_| PanelError::Refused(method.into()))?,
            )
            .uri(uri)
            .header(hyper::header::HOST, self.origin.host_header())
            .header(
                hyper::header::USER_AGENT,
                concat!("IVM/", env!("CARGO_PKG_VERSION")),
            )
            .header(hyper::header::ACCEPT, "application/json");
        if let Some(c) = &self.cookie {
            req = req.header(hyper::header::COOKIE, c.expose());
        }
        if let Some((name, value)) = &self.api_header {
            req = req.header(name.as_str(), value.expose());
        }
        if let Some(o) = &self.origin_header {
            req = req.header(hyper::header::ORIGIN, o.as_str());
        }
        if let Some(t) = &self.bearer {
            req = req.header(
                hyper::header::AUTHORIZATION,
                format!("Bearer {}", t.expose()),
            );
        }
        let payload = match body {
            Body::Empty => Bytes::new(),
            Body::Json(s) => {
                req = req.header(hyper::header::CONTENT_TYPE, "application/json");
                Bytes::from_static(s.as_bytes())
            }
            Body::Value(v) => {
                req = req.header(hyper::header::CONTENT_TYPE, "application/json");
                Bytes::from(v.to_string())
            }
            Body::JsonFields(fields) => {
                req = req.header(hyper::header::CONTENT_TYPE, "application/json");
                let m: serde_json::Map<String, serde_json::Value> = fields
                    .iter()
                    .map(|(k, v)| ((*k).to_string(), serde_json::Value::from(v.expose())))
                    .collect();
                Bytes::from(serde_json::Value::Object(m).to_string())
            }
            Body::Form(fields) => {
                req = req.header(
                    hyper::header::CONTENT_TYPE,
                    "application/x-www-form-urlencoded",
                );
                let s = fields
                    .iter()
                    .map(|(k, v)| format!("{k}={}", form_encode(v.expose())))
                    .collect::<Vec<_>>()
                    .join("&");
                Bytes::from(s)
            }
        };
        let req = req
            .body(Full::new(payload))
            .map_err(|e| PanelError::Transport(e.to_string()))?;
        let resp = sender
            .send_request(req)
            .await
            .map_err(|e| PanelError::Transport(e.to_string()))?;
        let (parts, body) = resp.into_parts();
        let set_cookies = parts
            .headers
            .get_all(hyper::header::SET_COOKIE)
            .iter()
            .filter_map(|v| v.to_str().ok())
            .filter_map(|v| v.split(';').next())
            .map(|v| v.trim().to_string())
            .filter(|v| v.contains('='))
            .collect();
        let body = Limited::new(body, self.body_limit)
            .collect()
            .await
            .map_err(|e| {
                if e.to_string().contains("length limit") {
                    PanelError::SchemaDrift(format!(
                        "response larger than {} bytes",
                        self.body_limit
                    ))
                } else {
                    PanelError::Transport(e.to_string())
                }
            })?
            .to_bytes();
        Ok(Response {
            status: parts.status,
            set_cookies,
            body,
        })
    }

    async fn resolve(&self) -> Result<Vec<SocketAddr>, PanelError> {
        let addrs: Vec<SocketAddr> =
            tokio::net::lookup_host((self.origin.host.as_str(), self.origin.port))
                .await
                .map_err(|_| PanelError::Transport("the panel host name does not resolve".into()))?
                .collect();
        let ok: Vec<SocketAddr> = addrs
            .into_iter()
            .filter(|a| crate::proxytest::allowed_with(&a.ip(), &self.allow_private))
            .collect();
        if ok.is_empty() {
            return Err(PanelError::Refused("the panel address is private, loopback or forbidden; approve its range under Settings first".into()));
        }
        Ok(ok)
    }
}

struct AbortOnDrop<T>(tokio::task::JoinHandle<T>);
impl<T> Drop for AbortOnDrop<T> {
    fn drop(&mut self) {
        self.0.abort();
    }
}

pub(crate) fn form_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char)
            }
            b' ' => out.push('+'),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// Elapsed milliseconds as a float, for read latency.
pub fn elapsed_ms(t: Instant) -> f64 {
    t.elapsed().as_secs_f64() * 1000.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn origin_parsing() {
        let o = Origin::parse("https://Panel.Example.com:2053/secret/base").unwrap();
        assert_eq!(o.host, "panel.example.com");
        assert_eq!(o.port, 2053);
        assert_eq!(o.base_path, "/secret/base/");
        assert_eq!(o.display_masked(), "https://panel.example.com:2053/…/");
        let o = Origin::parse("https://[2001:db8::1]:8443").unwrap();
        assert_eq!(
            (o.host.as_str(), o.port, o.base_path.as_str()),
            ("2001:db8::1", 8443, "/")
        );
        assert_eq!(Origin::parse("https://10.0.0.5").unwrap().port, 443);
        for bad in [
            "http://x.example",
            "https://user:pw@x.example/",
            "https://x.example/?token=1",
            "https://x.example/a/../b",
            "https://x.example:0/",
            "https://exa mple/",
            "ftp://x",
        ] {
            assert!(Origin::parse(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn form_values_are_encoded() {
        assert_eq!(form_encode("a b&c=d/é"), "a+b%26c%3Dd%2F%C3%A9");
    }
}
