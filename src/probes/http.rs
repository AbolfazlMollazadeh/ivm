//! HTTP/1.1, HTTP/2, HTTP/3 and WebSocket checks.
//!
//! hyper and h3 parse the answers, so only a real HTTP response counts. The
//! body is bounded; a response is judged as soon as it is complete, whether
//! or not the server keeps the connection open.

use super::{Ctx, Done, Fail, Protocol, TargetSpec, ms, secure, text};
use bytes::{Buf, Bytes};
use http_body_util::{BodyExt, Full};
use std::net::IpAddr;
use std::time::Instant;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::task::JoinSet;

/// Maximum response bytes read.
pub const BODY_LIMIT: usize = 64 * 1024;
const MAX_REDIRECTS: usize = 5;

pub(super) fn expected_status(expect: Option<&str>, status: u16) -> bool {
    let want = expect
        .and_then(|e| e.split('|').next())
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let Some(want) = want else {
        return (200..400).contains(&status);
    };
    want.split(',').map(str::trim).any(|w| {
        w.parse::<u16>().ok() == Some(status)
            || w.strip_suffix("xx").and_then(|c| c.parse::<u16>().ok()) == Some(status / 100)
    })
}

/// One request's destination.
#[derive(Clone)]
pub(super) struct Url<'a> {
    pub tls: bool,
    pub host: &'a str,
    /// Name in the certificate and the Host header.
    pub name: &'a str,
    pub port: u16,
    pub path: String,
}

impl<'a> Url<'a> {
    pub fn of(spec: &'a TargetSpec, tls: bool, default_path: &str) -> Result<Self, Fail> {
        Ok(Self {
            tls,
            host: &spec.host,
            name: secure::server_name(spec),
            port: spec.port()?,
            path: spec
                .path
                .clone()
                .filter(|p| p.starts_with('/'))
                .unwrap_or_else(|| default_path.into()),
        })
    }
    fn authority(&self) -> String {
        let host = match self.name.parse::<IpAddr>() {
            Ok(IpAddr::V6(v6)) => format!("[{v6}]"),
            _ => self.name.to_string(),
        };
        if self.port == if self.tls { 443 } else { 80 } {
            host
        } else {
            format!("{host}:{}", self.port)
        }
    }
}

pub(super) struct Reply {
    pub status: u16,
    pub headers: http::HeaderMap,
    pub body: Vec<u8>,
    pub version: http::Version,
    /// The body ended, or as much as is read of it arrived.
    pub complete: bool,
    pub cert: Option<secure::Cert>,
}

fn request(url: &Url<'_>, h1: bool, dns: Option<&[u8]>) -> Result<http::Request<()>, Fail> {
    let auth = url.authority();
    let scheme = if url.tls { "https" } else { "http" };
    let mut r = http::Request::builder()
        .method(if dns.is_some() { "POST" } else { "GET" })
        .header("user-agent", concat!("IVM/", env!("CARGO_PKG_VERSION")));
    r = if h1 {
        r.uri(&url.path).header("host", auth)
    } else {
        r.uri(format!("{scheme}://{auth}{}", url.path))
    };
    r = match dns {
        Some(b) => r
            .header("accept", "application/dns-message")
            .header("content-type", "application/dns-message")
            .header("content-length", b.len()),
        None => r.header("accept", "*/*"),
    };
    r.body(())
        .map_err(|_| Fail::unknown("request", "invalid_request"))
}

fn hyper_fail(e: &hyper::Error, cx: &Ctx) -> Fail {
    let reason = if e.is_parse() || e.is_parse_status() {
        "malformed_response"
    } else if e.is_incomplete_message() || e.is_closed() {
        "closed_early"
    } else {
        match std::error::Error::source(e).and_then(|s| s.downcast_ref::<std::io::Error>()) {
            Some(io) if super::classify_connect(io) != "connect_error" => {
                super::classify_connect(io)
            }
            _ => "protocol_error",
        }
    };
    Fail::new("response", reason)
        .after(ms(cx.start.elapsed()))
        .detail(e.to_string())
}

/// GET (or POST a DNS message) over HTTP/1.1 or, when negotiated, HTTP/2.
pub(super) async fn fetch(
    cx: &mut Ctx,
    url: &Url<'_>,
    marker: &[u8],
    dns: Option<&[u8]>,
) -> Result<Reply, Fail> {
    let (tcp, _) = cx.connect(url.host, url.port).await?;
    if !url.tls {
        return talk(
            cx,
            url,
            hyper_util::rt::TokioIo::new(tcp),
            false,
            marker,
            dns,
        )
        .await;
    }
    let (s, cert) = secure::tls_connect(cx, tcp, url.name, &["h2", "http/1.1"]).await?;
    let h2 = s.get_ref().1.alpn_protocol() == Some(b"h2");
    let mut r = talk(cx, url, hyper_util::rt::TokioIo::new(s), h2, marker, dns).await?;
    r.cert = cert;
    Ok(r)
}

async fn talk<I>(
    cx: &mut Ctx,
    url: &Url<'_>,
    io: I,
    h2: bool,
    marker: &[u8],
    dns: Option<&[u8]>,
) -> Result<Reply, Fail>
where
    I: hyper::rt::Read + hyper::rt::Write + Unpin + Send + 'static,
{
    let late = || Fail::new("response", "timeout");
    let (parts, ()) = request(url, !h2, dns)?.into_parts();
    let req = http::Request::from_parts(
        parts,
        Full::new(Bytes::copy_from_slice(dns.unwrap_or_default())),
    );
    // Dropping the set ends the connection task with this check.
    let mut driver = JoinSet::new();
    let t0 = Instant::now();
    let sent = if h2 {
        let (mut tx, conn) = cx
            .within(
                late(),
                hyper::client::conn::http2::handshake(hyper_util::rt::TokioExecutor::new(), io),
            )
            .await?
            .map_err(|e| hyper_fail(&e, cx))?;
        driver.spawn(async move {
            let _ = conn.await;
        });
        cx.within(late(), tx.send_request(req)).await?
    } else {
        let (mut tx, conn) = cx
            .within(
                late(),
                hyper::client::conn::http1::Builder::new()
                    .max_buf_size(BODY_LIMIT)
                    .handshake(io),
            )
            .await?
            .map_err(|e| hyper_fail(&e, cx))?;
        driver.spawn(async move {
            let _ = conn.await;
        });
        cx.within(late(), tx.send_request(req)).await?
    };
    let resp = sent.map_err(|e| hyper_fail(&e, cx))?;
    cx.fact("ttfb", ms(t0.elapsed()));
    let (head, mut body) = resp.into_parts();
    let declared = head
        .headers
        .get("content-length")
        .and_then(|v| v.to_str().ok()?.parse::<usize>().ok());
    // A stream of unknown length may never end: sample it, do not wait.
    let wait = if declared.is_some() || !marker.is_empty() {
        cx.left()
    } else {
        cx.left() / 2
    };
    let mut data = Vec::new();
    let read = async {
        while data.len() < BODY_LIMIT && !text::contains(&data, marker) {
            match body.frame().await {
                None => return true,
                Some(Ok(f)) => {
                    if let Ok(d) = f.into_data() {
                        let n = d.len().min(BODY_LIMIT - data.len());
                        data.extend_from_slice(&d[..n]);
                    }
                }
                Some(Err(_)) => return false,
            }
        }
        true
    };
    let ended = tokio::time::timeout(wait, read).await;
    let complete = match ended {
        Ok(x) => x,
        Err(_) => declared.is_none(),
    };
    Ok(Reply {
        status: head.status.as_u16(),
        headers: head.headers,
        body: data,
        version: head.version,
        complete,
        cert: None,
    })
}

/// Status, marker and completeness: the judgement shared by all versions.
fn judge(
    cx: &mut Ctx,
    spec: &TargetSpec,
    r: &Reply,
    redirect: Option<String>,
) -> Result<Done, Fail> {
    let total = ms(cx.start.elapsed());
    cx.fact("status", f64::from(r.status));
    cx.fact("bytes", r.body.len() as f64);
    let version = match r.version {
        http::Version::HTTP_3 => ("HTTP/3", 3.0),
        http::Version::HTTP_2 => ("HTTP/2", 2.0),
        http::Version::HTTP_10 => ("HTTP/1.0", 1.0),
        _ => ("HTTP/1.1", 1.1),
    };
    cx.fact("http_version", version.1);
    let mut detail = format!("HTTP {}, {}", r.status, version.0);
    if let Some(l) = redirect {
        detail.push_str(&format!(", redirects to {l}"));
    }
    if let Some(c) = &r.cert {
        detail.push_str(&format!(", cert expires {}", c.expires));
    }
    let fail = |why| {
        Err(Fail::new("response", why)
            .after(total)
            .detail(detail.clone()))
    };
    if !expected_status(spec.expect.as_deref(), r.status) {
        return fail("unexpected_status");
    }
    if !r.complete {
        return fail("body_incomplete");
    }
    let marker = marker(spec);
    if !marker.is_empty() && !text::contains(&r.body, marker.as_bytes()) {
        return fail("marker_missing");
    }
    super::done("response", total, detail)
}

fn marker(spec: &TargetSpec) -> &str {
    spec.expect
        .as_deref()
        .and_then(|e| e.split_once('|'))
        .map_or("", |(_, m)| m)
}

/// Host shown for a redirect: never its path or query (they may be private).
fn location(r: &Reply, url: &Url<'_>) -> Option<(Option<http::Uri>, String)> {
    if !(300..400).contains(&r.status) {
        return None;
    }
    let l: http::Uri = r.headers.get("location")?.to_str().ok()?.parse().ok()?;
    let host = l.host().unwrap_or(url.name).to_string();
    Some((Some(l), host))
}

pub(super) async fn check(spec: &TargetSpec, cx: &mut Ctx) -> Result<Done, Fail> {
    let mut url = Url::of(spec, spec.protocol != Protocol::Http, "/")?;
    let marker = marker(spec).as_bytes();
    for hop in 0..=MAX_REDIRECTS {
        let r = fetch(cx, &url, marker, None).await?;
        if spec.protocol == Protocol::Http2 && r.version != http::Version::HTTP_2 {
            return Err(Fail::new("tls", "http2_not_negotiated")
                .after(ms(cx.start.elapsed()))
                .detail(format!(
                    "the server answered HTTP {} with HTTP/1.1",
                    r.status
                )));
        }
        let to = location(&r, &url);
        let (Some((Some(l), host)), Some(true)) = (&to, spec.options.follow) else {
            return judge(cx, spec, &r, to.map(|t| t.1));
        };
        let bad = |why| Err(Fail::new("response", why).detail(format!("redirects to {host}")));
        // Only the approved destination is contacted, and never less securely.
        if !host.eq_ignore_ascii_case(url.name) {
            return bad("redirect_elsewhere");
        }
        let tls = l.scheme_str().map_or(url.tls, |s| s == "https");
        if url.tls && !tls {
            return bad("redirect_to_plain_http");
        }
        cx.fact("redirects", (hop + 1) as f64);
        if l.scheme().is_some() {
            url.port = l.port_u16().unwrap_or(if tls { 443 } else { 80 });
        }
        url.tls = tls;
        let p = l.path_and_query().map_or("/", |p| p.as_str());
        url.path = if p.starts_with('/') {
            p.to_string()
        } else {
            let base = url.path.rsplit_once('/').map_or("", |b| b.0);
            format!("{base}/{p}")
        };
    }
    Err(Fail::new("response", "too_many_redirects"))
}

pub(super) async fn http3(spec: &TargetSpec, cx: &mut Ctx) -> Result<Done, Fail> {
    let url = Url::of(spec, true, "/")?;
    let mut q = secure::quic_connect(cx, url.host, url.port, url.name, &["h3"]).await?;
    let failed = |e: String| Fail::new("response", "http3_error").detail(e);
    let late = || Fail::new("response", "timeout");
    let (mut driver, mut tx) = cx
        .within(
            late(),
            h3::client::new(h3_quinn::Connection::new(q.conn.clone())),
        )
        .await?
        .map_err(|e| failed(e.to_string()))?;
    let mut set = JoinSet::new();
    set.spawn(async move {
        let _ = std::future::poll_fn(|c| driver.poll_close(c)).await;
    });
    let req = request(&url, false, None)?;
    let t0 = Instant::now();
    let mut stream = cx
        .within(late(), tx.send_request(req))
        .await?
        .map_err(|e| failed(e.to_string()))?;
    cx.within(late(), stream.finish())
        .await?
        .map_err(|e| failed(e.to_string()))?;
    let resp = cx
        .within(late(), stream.recv_response())
        .await?
        .map_err(|e| failed(e.to_string()))?;
    cx.fact("ttfb", ms(t0.elapsed()));
    let mark = marker(spec).as_bytes();
    let declared = resp.headers().contains_key("content-length");
    let mut body = Vec::new();
    let wait = if declared || !mark.is_empty() {
        cx.left()
    } else {
        cx.left() / 2
    };
    let read = async {
        while body.len() < BODY_LIMIT && !text::contains(&body, mark) {
            match stream.recv_data().await {
                Ok(Some(mut d)) => {
                    let n = d.remaining().min(BODY_LIMIT - body.len());
                    body.extend_from_slice(&d.copy_to_bytes(n));
                }
                Ok(None) => return true,
                Err(_) => return false,
            }
        }
        true
    };
    let complete = tokio::time::timeout(wait, read).await.unwrap_or(!declared);
    let r = Reply {
        status: resp.status().as_u16(),
        headers: resp.headers().clone(),
        body,
        version: http::Version::HTTP_3,
        complete,
        cert: q.cert.take(),
    };
    let to = location(&r, &url).map(|t| t.1);
    judge(cx, spec, &r, to)
}

// -------------------------------------------------------------- WebSocket

const WS_GUID: &str = "258EAFA5-E914-47DA-95CA-C5AB0DC85B11";
const WS_FRAME_LIMIT: u64 = 64 * 1024;

fn ws_accept(key: &str) -> String {
    use base64::Engine;
    let d = ring::digest::digest(
        &ring::digest::SHA1_FOR_LEGACY_USE_ONLY,
        format!("{key}{WS_GUID}").as_bytes(),
    );
    base64::engine::general_purpose::STANDARD.encode(d)
}

async fn ws_send<W: AsyncWrite + Unpin>(w: &mut W, opcode: u8, data: &[u8]) -> std::io::Result<()> {
    let mask = crate::secrets::random_bytes::<4>().unwrap_or([1, 2, 3, 4]);
    let mut f = vec![0x80 | opcode];
    if data.len() < 126 {
        f.push(0x80 | data.len() as u8);
    } else {
        f.push(0x80 | 126);
        f.extend_from_slice(&(data.len() as u16).to_be_bytes());
    }
    f.extend_from_slice(&mask);
    f.extend(data.iter().zip(mask.iter().cycle()).map(|(b, m)| b ^ m));
    w.write_all(&f).await?;
    w.flush().await
}

/// The next frame: opcode and payload.
async fn ws_read<R: AsyncRead + Unpin>(r: &mut R) -> std::io::Result<(u8, Vec<u8>)> {
    let bad = |m| std::io::Error::new(std::io::ErrorKind::InvalidData, m);
    let mut h = [0u8; 2];
    r.read_exact(&mut h).await?;
    if h[0] & 0x70 != 0 || h[1] & 0x80 != 0 {
        return Err(bad("invalid WebSocket frame"));
    }
    let len = match h[1] {
        126 => u64::from(r.read_u16().await?),
        127 => r.read_u64().await?,
        n => u64::from(n),
    };
    if len > WS_FRAME_LIMIT {
        return Err(bad("WebSocket frame too large"));
    }
    let mut data = vec![0u8; len as usize];
    r.read_exact(&mut data).await?;
    Ok((h[0] & 15, data))
}

/// Upgrade, then Ping and Pong; optionally one message and its answer. The
/// connection is closed at the end of every check.
pub(super) async fn websocket(spec: &TargetSpec, cx: &mut Ctx) -> Result<Done, Fail> {
    use base64::Engine;
    let tls = spec.options.plain != Some(true);
    let mut url = Url::of(spec, tls, "/")?;
    if !tls && spec.port.is_none() {
        url.port = 80;
    }
    let (tcp, _) = cx.connect(url.host, url.port).await?;
    if !tls {
        return ws_run(spec, cx, &url, tcp).await;
    }
    let (s, _) = secure::tls_connect(cx, tcp, url.name, &["http/1.1"]).await?;
    return ws_run(spec, cx, &url, s).await;

    async fn ws_run<S>(spec: &TargetSpec, cx: &mut Ctx, url: &Url<'_>, io: S) -> Result<Done, Fail>
    where
        S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
    {
        let late = || Fail::new("upgrade", "timeout");
        let key = base64::engine::general_purpose::STANDARD.encode(
            crate::secrets::random_bytes::<16>().map_err(|_| Fail::unknown("upgrade", "rng"))?,
        );
        let mut req = request(url, true, None)?;
        let h = req.headers_mut();
        for (k, v) in [
            ("connection", "Upgrade"),
            ("upgrade", "websocket"),
            ("sec-websocket-version", "13"),
        ] {
            h.insert(k, http::HeaderValue::from_static(v));
        }
        h.insert(
            "sec-websocket-key",
            http::HeaderValue::from_str(&key).map_err(|_| Fail::unknown("upgrade", "encode"))?,
        );
        let origin = format!(
            "http{}://{}",
            if url.tls { "s" } else { "" },
            url.authority()
        );
        if let Ok(o) = http::HeaderValue::from_str(&origin) {
            h.insert("origin", o);
        }
        let t0 = Instant::now();
        let (mut tx, conn) = cx
            .within(
                late(),
                hyper::client::conn::http1::handshake(hyper_util::rt::TokioIo::new(io)),
            )
            .await?
            .map_err(|e| hyper_fail(&e, cx))?;
        let mut set = JoinSet::new();
        set.spawn(async move {
            let _ = conn.with_upgrades().await;
        });
        let resp = cx
            .within(
                late(),
                tx.send_request(req.map(|()| Full::<Bytes>::default())),
            )
            .await?
            .map_err(|e| hyper_fail(&e, cx))?;
        let status = resp.status().as_u16();
        cx.fact("status", f64::from(status));
        if status != 101 {
            return Err(Fail::new("upgrade", "upgrade_refused").detail(format!("HTTP {status}")));
        }
        let accept = resp
            .headers()
            .get("sec-websocket-accept")
            .map(|v| v.as_bytes());
        if accept != Some(ws_accept(&key).as_bytes()) {
            return Err(Fail::new("upgrade", "upgrade_invalid"));
        }
        let up = cx
            .within(late(), hyper::upgrade::on(resp))
            .await?
            .map_err(|e| hyper_fail(&e, cx))?;
        cx.fact("upgrade", ms(t0.elapsed()));
        let mut ws = hyper_util::rt::TokioIo::new(up);
        let gone = |e: std::io::Error| {
            let why = if e.kind() == std::io::ErrorKind::InvalidData {
                "malformed_response"
            } else {
                "disconnected"
            };
            Fail::new("ping", why).detail(e.to_string())
        };
        let (n, spacing) = super::icmp::schedule(spec, 3);
        let mut out = Vec::with_capacity(n);
        let outcome = async {
            for i in 0..n {
                if i > 0 {
                    tokio::time::sleep(spacing.min(cx.left())).await;
                }
                let token = crate::secrets::random_bytes::<8>()
                    .map_err(|_| Fail::unknown("ping", "rng"))?;
                let t = Instant::now();
                out.push(None);
                cx.within(Fail::new("ping", "no_pong"), ws_send(&mut ws, 9, &token))
                    .await?
                    .map_err(gone)?;
                loop {
                    let (op, data) = cx
                        .within(Fail::new("ping", "no_pong"), ws_read(&mut ws))
                        .await?
                        .map_err(gone)?;
                    match op {
                        10 if data == token => break,
                        9 => ws_send(&mut ws, 10, &data).await.map_err(gone)?,
                        8 => return Err(Fail::new("ping", "disconnected")),
                        _ => {}
                    }
                }
                out[i] = Some(ms(t.elapsed()));
            }
            Ok(())
        }
        .await;
        let samples = super::Samples(out);
        let rtts = samples.rtts();
        cx.samples = Some(samples);
        outcome?;
        if let Some(m) = &spec.options.send {
            let want = text::unescape(spec.expect.as_deref().unwrap_or_default());
            cx.within(late(), ws_send(&mut ws, 1, &text::unescape(m)))
                .await?
                .map_err(gone)?;
            loop {
                let (op, data) = cx
                    .within(Fail::new("response", "no_reply"), ws_read(&mut ws))
                    .await?
                    .map_err(gone)?;
                match op {
                    1 | 2 if want.is_empty() || text::contains(&data, &want) => break,
                    1 | 2 => return Err(Fail::new("response", "unexpected_reply")),
                    9 => ws_send(&mut ws, 10, &data).await.map_err(gone)?,
                    8 => return Err(Fail::new("response", "disconnected")),
                    _ => {}
                }
            }
        }
        let _ = ws_send(&mut ws, 8, &1000u16.to_be_bytes()).await;
        super::done(
            "ping",
            rtts.iter().sum::<f64>() / rtts.len().max(1) as f64,
            format!("{} of {} pings answered", rtts.len(), n),
        )
    }
}

// --------------------------------------------------------------- transfers

/// Zero bytes for an upload, counted as they leave.
pub struct Zeros {
    left: u64,
    count: std::sync::Arc<std::sync::atomic::AtomicU64>,
}

impl Zeros {
    pub fn new(left: u64, count: std::sync::Arc<std::sync::atomic::AtomicU64>) -> Self {
        Self { left, count }
    }
}

impl hyper::body::Body for Zeros {
    type Data = Bytes;
    type Error = std::convert::Infallible;
    fn poll_frame(
        mut self: std::pin::Pin<&mut Self>,
        _: &mut std::task::Context<'_>,
    ) -> std::task::Poll<Option<Result<hyper::body::Frame<Bytes>, Self::Error>>> {
        static ZERO: [u8; 32 * 1024] = [0; 32 * 1024];
        let n = self.left.min(ZERO.len() as u64);
        if n == 0 {
            return std::task::Poll::Ready(None);
        }
        self.left -= n;
        self.count
            .fetch_add(n, std::sync::atomic::Ordering::Relaxed);
        std::task::Poll::Ready(Some(Ok(hyper::body::Frame::data(Bytes::from_static(
            &ZERO[..n as usize],
        )))))
    }
    fn size_hint(&self) -> hyper::body::SizeHint {
        hyper::body::SizeHint::with_exact(self.left)
    }
}

/// Move data over one HTTPS connection: download, or upload `up` bytes of
/// zeros. Every byte adds to `count`; the caller stops it by dropping it.
pub async fn transfer(
    (host, port, path): (&str, u16, &str),
    family: super::Family,
    up: Option<u64>,
    limit: u64,
    count: std::sync::Arc<std::sync::atomic::AtomicU64>,
    roots: Option<rustls::RootCertStore>,
) -> Result<(), String> {
    use std::sync::atomic::Ordering::Relaxed;
    let start = Instant::now();
    let mut cx = Ctx {
        family,
        start,
        deadline: start + std::time::Duration::from_secs(8),
        facts: Vec::new(),
        samples: None,
        roots: roots.map(std::sync::Arc::new),
    };
    let say = |f: Fail| format!("{} failed: {}", f.stage, f.reason.replace('_', " "));
    let (tcp, _) = cx.connect(host, port).await.map_err(say)?;
    let (s, _) = secure::tls_connect(&mut cx, tcp, host, &["http/1.1"])
        .await
        .map_err(say)?;
    let (mut tx, conn) = hyper::client::conn::http1::Builder::new()
        .max_buf_size(BODY_LIMIT)
        .handshake(hyper_util::rt::TokioIo::new(s))
        .await
        .map_err(|_| "the connection was closed".to_string())?;
    let mut driver = JoinSet::new();
    driver.spawn(async move {
        let _ = conn.await;
    });
    let req = http::Request::builder()
        .method(if up.is_some() { "POST" } else { "GET" })
        .uri(path)
        .header(
            "host",
            if port == 443 {
                host.to_string()
            } else {
                format!("{host}:{port}")
            },
        )
        .header("user-agent", concat!("IVM/", env!("CARGO_PKG_VERSION")))
        .header("content-type", "application/octet-stream")
        .body(Zeros {
            left: up.unwrap_or(0),
            count: count.clone(),
        })
        .map_err(|_| "this address cannot be requested".to_string())?;
    let r = tx
        .send_request(req)
        .await
        .map_err(|_| "the connection was closed".to_string())?;
    if !r.status().is_success() {
        return Err(format!("the server answered HTTP {}", r.status().as_u16()));
    }
    let mut body = r.into_body();
    while let Some(f) = body.frame().await {
        let f = f.map_err(|_| "the transfer was cut off".to_string())?;
        if up.is_none()
            && let Some(d) = f.data_ref()
            && count.fetch_add(d.len() as u64, Relaxed) + d.len() as u64 >= limit
        {
            break;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accept_key_of_the_rfc() {
        assert_eq!(
            ws_accept("dGhlIHNhbXBsZSBub25jZQ=="),
            "s3pPLMBiTxaQ9kYGzzhZRbK+xOo="
        );
    }

    #[test]
    fn status_expectations() {
        assert!(expected_status(None, 200));
        assert!(expected_status(None, 301));
        assert!(!expected_status(None, 404));
        assert!(expected_status(Some("2xx"), 204));
        assert!(!expected_status(Some("2xx"), 301));
        assert!(expected_status(Some("200,204|marker"), 204));
        assert!(expected_status(Some("2xx, 404"), 404));
        assert!(!expected_status(Some("200"), 500));
    }
}
