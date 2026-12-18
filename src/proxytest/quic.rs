//! IVM's own Hysteria2 and TUIC v5 clients (TCP relay only).
//!
//! * Hysteria2: QUIC with ALPN `h3`; HTTP/3 `POST https://hysteria/auth`
//!   with `Hysteria-Auth`; success is status 233. A TCP request is a bidi
//!   stream: varint 0x401, varint address length, "host:port", varint
//!   padding length, padding; the reply is status (0 = ok), varint message
//!   length, message, varint padding length, padding.
//! * TUIC v5: QUIC; Authenticate on a unidirectional stream: version 5,
//!   command 0, UUID (16 bytes), token (32 bytes exported keying material,
//!   label = UUID bytes, context = password). Connect on a bidi stream:
//!   version 5, command 1, address (type 0: length + name), port (BE).
//!
//! A successful authentication response (Hysteria2 status 233) is credible
//! handshake evidence; TUIC sends none, so its handshake time stays unknown
//! and the tunnel is proven by stage 4.

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::{Duration, Instant};

use tokio::io::AsyncReadExt;

use super::{Destination, Env, Outcome, TestResult, Timings, https_request, ms};
use crate::subs::parse::{Family, ProxyConfig, Security};

pub fn supported(c: &ProxyConfig) -> Result<(), String> {
    if !matches!(c.security, Security::Tls { .. }) {
        return Err("QUIC protocols require TLS settings".into());
    }
    if c.family == Family::Hysteria2 {
        if let Some(o) = c.extra.get("obfs").filter(|o| !o.is_empty()) {
            return Err(format!("Hysteria2 obfuscation {o:?} is not supported yet"));
        }
        if c.extra.contains_key("pinsha256") {
            return Err("Hysteria2 certificate pinning is not supported yet".into());
        }
    }
    if c.family == Family::Tuic
        && c.user
            .as_deref()
            .map(parse_uuid)
            .is_none_or(|u| u.is_none())
    {
        return Err("TUIC needs a UUID".into());
    }
    Ok(())
}

fn parse_uuid(s: &str) -> Option<[u8; 16]> {
    let h: String = s.chars().filter(|c| *c != '-').collect();
    if h.len() != 32 {
        return None;
    }
    let mut out = [0u8; 16];
    for (i, b) in out.iter_mut().enumerate() {
        *b = u8::from_str_radix(&h[i * 2..i * 2 + 2], 16).ok()?;
    }
    Some(out)
}

pub(crate) fn varint(v: u64, out: &mut Vec<u8>) {
    if v < 1 << 6 {
        out.push(v as u8);
    } else if v < 1 << 14 {
        out.extend_from_slice(&((v as u16) | 0x4000).to_be_bytes());
    } else if v < 1 << 30 {
        out.extend_from_slice(&((v as u32) | 0x8000_0000).to_be_bytes());
    } else {
        out.extend_from_slice(&(v | 0xc000_0000_0000_0000).to_be_bytes());
    }
}

async fn read_varint<R: tokio::io::AsyncRead + Unpin>(r: &mut R) -> std::io::Result<u64> {
    let first = r.read_u8().await?;
    let len = 1usize << (first >> 6);
    let mut v = u64::from(first & 0x3f);
    for _ in 1..len {
        v = (v << 8) | u64::from(r.read_u8().await?);
    }
    Ok(v)
}

/// Accepts any certificate. Used only when the configuration itself sets
/// `insecure`; every result then carries `cert_unverified`.
#[derive(Debug)]
struct NoVerify(Arc<rustls::crypto::CryptoProvider>);

impl rustls::client::danger::ServerCertVerifier for NoVerify {
    fn verify_server_cert(
        &self,
        _: &rustls::pki_types::CertificateDer<'_>,
        _: &[rustls::pki_types::CertificateDer<'_>],
        _: &rustls::pki_types::ServerName<'_>,
        _: &[u8],
        _: rustls::pki_types::UnixTime,
    ) -> Result<rustls::client::danger::ServerCertVerified, rustls::Error> {
        Ok(rustls::client::danger::ServerCertVerified::assertion())
    }
    fn verify_tls12_signature(
        &self,
        m: &[u8],
        c: &rustls::pki_types::CertificateDer<'_>,
        d: &rustls::DigitallySignedStruct,
    ) -> Result<rustls::client::danger::HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls12_signature(m, c, d, &self.0.signature_verification_algorithms)
    }
    fn verify_tls13_signature(
        &self,
        m: &[u8],
        c: &rustls::pki_types::CertificateDer<'_>,
        d: &rustls::DigitallySignedStruct,
    ) -> Result<rustls::client::danger::HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls13_signature(m, c, d, &self.0.signature_verification_algorithms)
    }
    fn supported_verify_schemes(&self) -> Vec<rustls::SignatureScheme> {
        self.0.signature_verification_algorithms.supported_schemes()
    }
}

async fn connect(
    c: &ProxyConfig,
    server: SocketAddr,
    env: &Env,
) -> Result<(quinn::Endpoint, quinn::Connection, f64), TestResult> {
    let Security::Tls {
        sni,
        alpn,
        insecure,
    } = &c.security
    else {
        return Err(TestResult::new(
            Outcome::Unsupported,
            1,
            "TLS settings required",
        ));
    };
    let provider = crate::tls::provider();
    let builder = rustls::ClientConfig::builder_with_provider(provider.clone())
        .with_protocol_versions(&[&rustls::version::TLS13])
        .map_err(|e| TestResult::new(Outcome::Inconclusive, 2, e.to_string()))?;
    let mut tls = if *insecure {
        builder
            .dangerous()
            .with_custom_certificate_verifier(Arc::new(NoVerify(provider)))
            .with_no_client_auth()
    } else {
        let mut roots = crate::probes::tls_roots();
        if let Some(extra) = &env.proxy_roots {
            roots.extend(extra.roots.iter().cloned());
        }
        builder.with_root_certificates(roots).with_no_client_auth()
    };
    tls.alpn_protocols = if c.family == Family::Hysteria2 || alpn.is_empty() {
        vec![b"h3".to_vec()]
    } else {
        alpn.iter().map(|a| a.as_bytes().to_vec()).collect()
    };
    let qc = quinn::crypto::rustls::QuicClientConfig::try_from(tls)
        .map_err(|e| TestResult::new(Outcome::Inconclusive, 2, e.to_string()))?;
    let mut cfg = quinn::ClientConfig::new(Arc::new(qc));
    let mut transport = quinn::TransportConfig::default();
    transport.max_idle_timeout(Some(
        Duration::from_secs(10)
            .try_into()
            .unwrap_or_else(|_| quinn::IdleTimeout::from(quinn::VarInt::from_u32(10_000))),
    ));
    cfg.transport_config(Arc::new(transport));
    let bind: SocketAddr = if server.is_ipv6() {
        "[::]:0".parse().unwrap_or(server)
    } else {
        "0.0.0.0:0".parse().unwrap_or(server)
    };
    let mut ep = quinn::Endpoint::client(bind)
        .map_err(|e| TestResult::new(Outcome::Inconclusive, 2, format!("UDP socket: {e}")))?;
    ep.set_default_client_config(cfg);
    let name = sni.clone().unwrap_or_else(|| c.server.clone());
    let t = Instant::now();
    let connecting = ep
        .connect(server, &name)
        .map_err(|e| TestResult::new(Outcome::TransportFailed, 2, format!("QUIC: {e}")))?;
    let conn = match tokio::time::timeout(Duration::from_secs(8), connecting).await {
        Ok(Ok(c)) => c,
        Ok(Err(quinn::ConnectionError::TransportError(e)))
            if e.to_string().contains("certificate")
                || e.to_string().to_ascii_lowercase().contains("crypto") =>
        {
            return Err(TestResult::new(
                Outcome::HandshakeFailed,
                3,
                format!("QUIC TLS failed: {e}"),
            ));
        }
        Ok(Err(e)) => {
            return Err(TestResult::new(
                Outcome::TransportFailed,
                2,
                format!("QUIC connection failed: {e}"),
            ));
        }
        Err(_) => {
            return Err(TestResult::new(
                Outcome::TransportFailed,
                2,
                "QUIC connection timed out (UDP blocked or server down)",
            ));
        }
    };
    Ok((ep, conn, ms(t)))
}

pub async fn run(c: &ProxyConfig, server: SocketAddr, dest: &Destination, env: &Env) -> TestResult {
    let unverified = matches!(c.security, Security::Tls { insecure: true, .. });
    let mut r = match c.family {
        Family::Hysteria2 => hysteria2(c, server, dest, env).await,
        Family::Tuic => tuic(c, server, dest, env).await,
        _ => TestResult::new(Outcome::Unsupported, 1, "not a QUIC family"),
    };
    r.cert_unverified = unverified;
    r.engine = "ivm-quic".into();
    r
}

fn done(res: Result<String, TestResult>, timings: Timings) -> TestResult {
    match res {
        Ok(bound) => TestResult {
            outcome: Outcome::Verified,
            stage: 5,
            reason: "traffic verified through the tunnel".into(),
            timings,
            cert_unverified: false,
            engine: String::new(),
            bound: Some(bound),
        },
        Err(mut e) => {
            e.timings = timings;
            e
        }
    }
}

/// A stream reset with H3_NO_ERROR (0x0) before the auth response is not a
/// refusal (a wrong password gets an HTTP answer). It was seen from busy
/// servers right after connection setup; try once more on a fresh
/// connection, and report the second outcome whatever it is.
async fn hysteria2(
    c: &ProxyConfig,
    server: SocketAddr,
    dest: &Destination,
    env: &Env,
) -> TestResult {
    let first = hysteria2_once(c, server, dest, env).await;
    if first.outcome == Outcome::HandshakeFailed && first.reason.contains("reset: 0x0") {
        let mut second = hysteria2_once(c, server, dest, env).await;
        second.reason = format!(
            "{} (second attempt after a no-error stream reset)",
            second.reason
        );
        return second;
    }
    first
}

async fn hysteria2_once(
    c: &ProxyConfig,
    server: SocketAddr,
    dest: &Destination,
    env: &Env,
) -> TestResult {
    let (ep, conn, connect_ms) = match connect(c, server, env).await {
        Ok(x) => x,
        Err(r) => return r,
    };
    let t = Instant::now();
    let auth = async {
        let (mut driver, mut send) = h3::client::new(h3_quinn::Connection::new(conn.clone()))
            .await
            .map_err(|e| format!("HTTP/3 setup failed: {e}"))?;
        let drive = tokio::spawn(async move {
            let _ = std::future::poll_fn(|cx| driver.poll_close(cx)).await;
        });
        let pad: String = std::iter::repeat_n('a', 16).collect();
        let req = http::Request::builder()
            .method("POST")
            .uri("https://hysteria/auth")
            .header("Hysteria-Auth", c.secret.as_str())
            .header("Hysteria-CC-RX", "0")
            .header("Hysteria-Padding", pad)
            .body(())
            .map_err(|e| e.to_string())?;
        let mut stream = send
            .send_request(req)
            .await
            .map_err(|e| format!("auth request failed: {e}"))?;
        stream
            .finish()
            .await
            .map_err(|e| format!("auth request failed: {e}"))?;
        let resp = stream
            .recv_response()
            .await
            .map_err(|e| format!("no auth response: {e}"))?;
        Ok::<_, String>((resp.status().as_u16(), drive, send))
    };
    let (status, drive, _keep) = match tokio::time::timeout(Duration::from_secs(8), auth).await {
        Ok(Ok(x)) => x,
        Ok(Err(e)) => {
            return TestResult {
                timings: Timings {
                    connect_ms: Some(connect_ms),
                    ..Default::default()
                },
                ..TestResult::new(Outcome::HandshakeFailed, 3, e)
            };
        }
        Err(_) => return TestResult::new(Outcome::HandshakeFailed, 3, "authentication timed out"),
    };
    if status != 233 {
        drive.abort();
        return TestResult {
            timings: Timings {
                connect_ms: Some(connect_ms),
                ..Default::default()
            },
            ..TestResult::new(
                Outcome::HandshakeFailed,
                3,
                format!("authentication rejected (HTTP {status})"),
            )
        };
    }
    let handshake_ms = ms(t);
    let t = Instant::now();
    let res = async {
        let (mut send, mut recv) = conn
            .open_bi()
            .await
            .map_err(|e| TestResult::new(Outcome::TrafficFailed, 4, format!("stream: {e}")))?;
        let addr = format!("{}:{}", dest.host, dest.port);
        let mut req = Vec::new();
        varint(0x401, &mut req);
        varint(addr.len() as u64, &mut req);
        req.extend_from_slice(addr.as_bytes());
        varint(0, &mut req);
        send.write_all(&req)
            .await
            .map_err(|e| TestResult::new(Outcome::TrafficFailed, 4, format!("TCP request: {e}")))?;
        let io = |e: std::io::Error| {
            TestResult::new(
                Outcome::TrafficFailed,
                4,
                format!("TCP response: {}", e.kind()),
            )
        };
        let st = recv.read_u8().await.map_err(io)?;
        let mlen = read_varint(&mut recv).await.map_err(io)?;
        if mlen > 4096 {
            return Err(TestResult::new(
                Outcome::TrafficFailed,
                4,
                "malformed TCP response",
            ));
        }
        let mut msg = vec![0u8; mlen as usize];
        AsyncReadExt::read_exact(&mut recv, &mut msg)
            .await
            .map_err(io)?;
        let plen = read_varint(&mut recv).await.map_err(io)?;
        if plen > 4096 {
            return Err(TestResult::new(
                Outcome::TrafficFailed,
                4,
                "malformed TCP response",
            ));
        }
        let mut pad = vec![0u8; plen as usize];
        AsyncReadExt::read_exact(&mut recv, &mut pad)
            .await
            .map_err(io)?;
        if st != 0 {
            return Err(TestResult::new(
                Outcome::TrafficFailed,
                4,
                format!(
                    "the server could not reach the destination: {}",
                    String::from_utf8_lossy(&msg)
                ),
            ));
        }
        https_request(tokio::io::join(recv, send), dest, env).await
    }
    .await;
    let timings = Timings {
        resolve_ms: None,
        connect_ms: Some(connect_ms),
        handshake_ms: Some(handshake_ms),
        request_ms: Some(ms(t)),
    };
    drive.abort();
    conn.close(0u32.into(), b"done");
    ep.wait_idle().await;
    done(res, timings)
}

async fn tuic(c: &ProxyConfig, server: SocketAddr, dest: &Destination, env: &Env) -> TestResult {
    let Some(uuid) = c.user.as_deref().and_then(parse_uuid) else {
        return TestResult::new(Outcome::Unsupported, 1, "TUIC needs a UUID");
    };
    let (ep, conn, connect_ms) = match connect(c, server, env).await {
        Ok(x) => x,
        Err(r) => return r,
    };
    let t = Instant::now();
    let res = async {
        let mut token = [0u8; 32];
        conn.export_keying_material(&mut token, &uuid, c.secret.as_bytes())
            .map_err(|_| {
                TestResult::new(Outcome::HandshakeFailed, 3, "keying material export failed")
            })?;
        let mut auth = vec![5u8, 0];
        auth.extend_from_slice(&uuid);
        auth.extend_from_slice(&token);
        let mut uni = conn.open_uni().await.map_err(|e| {
            TestResult::new(Outcome::HandshakeFailed, 3, format!("auth stream: {e}"))
        })?;
        uni.write_all(&auth)
            .await
            .map_err(|e| TestResult::new(Outcome::HandshakeFailed, 3, format!("auth: {e}")))?;
        let _ = uni.finish();
        let (mut send, recv) = conn
            .open_bi()
            .await
            .map_err(|e| TestResult::new(Outcome::TrafficFailed, 4, format!("stream: {e}")))?;
        let host = dest.host.as_bytes();
        let mut req = vec![5u8, 1, 0, u8::try_from(host.len()).unwrap_or(255)];
        req.extend_from_slice(host);
        req.extend_from_slice(&dest.port.to_be_bytes());
        send.write_all(&req)
            .await
            .map_err(|e| TestResult::new(Outcome::TrafficFailed, 4, format!("connect: {e}")))?;
        match https_request(tokio::io::join(recv, send), dest, env).await {
            Ok(b) => Ok(b),
            // TUIC gives no explicit auth reply: a connection closed by the
            // server right after auth is reported as a handshake failure.
            Err(e) if conn.close_reason().is_some() => Err(TestResult::new(
                Outcome::HandshakeFailed,
                3,
                format!(
                    "the server closed the connection after authentication ({})",
                    e.reason
                ),
            )),
            Err(e) => Err(e),
        }
    }
    .await;
    let timings = Timings {
        resolve_ms: None,
        connect_ms: Some(connect_ms),
        handshake_ms: None,
        request_ms: Some(ms(t)),
    };
    conn.close(0u32.into(), b"done");
    ep.wait_idle().await;
    done(res, timings)
}
