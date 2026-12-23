//! Trust store, TLS and QUIC connections shared by every encrypted type, and
//! the TLS and QUIC monitors themselves. Certificates are always verified.

use super::{Ctx, Done, Fail, Family, TargetSpec, done, ms};
use std::net::{IpAddr, SocketAddr};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub(crate) fn tls_roots() -> rustls::RootCertStore {
    let mut roots = rustls::RootCertStore::empty();
    let loaded = rustls_native_certs::load_native_certs();
    for c in loaded.certs {
        let _ = roots.add(c);
    }
    roots
}

/// The system trust store, read again at most every ten minutes.
fn shared_roots() -> Arc<rustls::RootCertStore> {
    static CACHE: Mutex<Option<(Instant, Arc<rustls::RootCertStore>)>> = Mutex::new(None);
    let mut c = CACHE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    match &*c {
        Some((at, r)) if at.elapsed() < Duration::from_secs(600) && !r.is_empty() => r.clone(),
        _ => {
            let r = Arc::new(tls_roots());
            *c = Some((Instant::now(), r.clone()));
            r
        }
    }
}

pub(crate) fn classify_tls(e: &std::io::Error) -> &'static str {
    classify_text(&e.to_string())
}

fn classify_text(s: &str) -> &'static str {
    let s = s.to_ascii_lowercase();
    if s.contains("expired") {
        "cert_expired"
    } else if s.contains("notvalidforname") || s.contains("not valid for name") {
        "cert_name_mismatch"
    } else if s.contains("notvalidyet") || s.contains("not valid yet") {
        // Before the catch-all below: usually a wrong clock, not a wrong CA.
        "cert_not_yet_valid"
    } else if s.contains("unknownissuer")
        || s.contains("unknown issuer")
        || s.contains("invalid peer certificate")
    {
        "cert_untrusted"
    } else {
        "tls_handshake_failed"
    }
}

/// As [`classify_tls`], telling apart what a server refuses and a peer that
/// does not speak TLS at all.
fn tls_reason(e: &std::io::Error) -> &'static str {
    use rustls::{AlertDescription as A, Error as E};
    match e.get_ref().and_then(|e| e.downcast_ref::<rustls::Error>()) {
        Some(E::AlertReceived(A::UnrecognisedName)) => "sni_rejected",
        Some(E::AlertReceived(A::NoApplicationProtocol) | E::NoApplicationProtocol) => {
            "alpn_rejected"
        }
        Some(E::AlertReceived(A::ProtocolVersion) | E::PeerIncompatible(_)) => "tls_version",
        Some(E::InvalidMessage(_)) => "not_tls",
        Some(_) => classify_tls(e),
        None if e.kind() == std::io::ErrorKind::UnexpectedEof => "closed_early",
        None => match super::classify_connect(e) {
            "connect_error" => "tls_handshake_failed",
            r => r,
        },
    }
}

fn client(cx: &Ctx, alpn: &[&str], tls13: bool) -> Result<rustls::ClientConfig, Fail> {
    let b = rustls::ClientConfig::builder_with_provider(crate::tls::provider());
    let b = if tls13 {
        b.with_protocol_versions(&[&rustls::version::TLS13])
    } else {
        b.with_safe_default_protocol_versions()
    };
    let mut c = b
        .map_err(|_| Fail::unknown("tls", "tls_config"))?
        .with_root_certificates(cx.roots.clone().unwrap_or_else(shared_roots))
        .with_no_client_auth();
    c.alpn_protocols = alpn.iter().map(|a| a.as_bytes().to_vec()).collect();
    // Each check measures a full handshake.
    c.resumption = rustls::client::Resumption::disabled();
    Ok(c)
}

pub(super) struct Cert {
    pub expires: String,
    pub issuer: String,
}

/// Facts of the certificate that was just verified.
fn certificate(cx: &mut Ctx, chain: &[rustls::pki_types::CertificateDer<'_>]) -> Option<Cert> {
    use x509_parser::prelude::*;
    let (_, x) = X509Certificate::from_der(chain.first()?.as_ref()).ok()?;
    let end = x.validity().not_after.timestamp() * 1000;
    let now = crate::domain::UnixMillis::now().0;
    cx.fact("cert_days", (end - now) as f64 / 86_400_000.0);
    let issuer = x
        .issuer()
        .iter_organization()
        .chain(x.issuer().iter_common_name())
        .find_map(|a| a.as_str().ok())
        .unwrap_or("unknown issuer")
        .chars()
        .take(60)
        .collect();
    Some(Cert {
        expires: crate::domain::UnixMillis(end).to_rfc3339(),
        issuer,
    })
}

pub(super) type Tls = tokio_rustls::client::TlsStream<tokio::net::TcpStream>;

/// TLS over an open connection. Verification uses `sni`, else the host.
pub(super) async fn tls_connect(
    cx: &mut Ctx,
    tcp: tokio::net::TcpStream,
    name: &str,
    alpn: &[&str],
) -> Result<(Tls, Option<Cert>), Fail> {
    let cfg = client(cx, alpn, false)?;
    let server = rustls::pki_types::ServerName::try_from(name.to_string())
        .map_err(|_| Fail::unknown("tls", "invalid_name"))?;
    let t0 = Instant::now();
    let s = cx
        .within(
            Fail::new("tls", "tls_timeout"),
            tokio_rustls::TlsConnector::from(Arc::new(cfg)).connect(server, tcp),
        )
        .await?
        .map_err(|e| Fail::new("tls", tls_reason(&e)).detail(e.to_string()))?;
    cx.fact("tls", ms(t0.elapsed()));
    let conn = s.get_ref().1;
    let version = match conn.protocol_version() {
        Some(rustls::ProtocolVersion::TLSv1_3) => 1.3,
        _ => 1.2,
    };
    cx.fact("tls_version", version);
    let chain = conn.peer_certificates().unwrap_or_default().to_vec();
    let cert = certificate(cx, &chain);
    Ok((s, cert))
}

pub(super) fn server_name(spec: &TargetSpec) -> &str {
    spec.options
        .sni
        .as_deref()
        .unwrap_or(&spec.host)
        .trim_end_matches('.')
}

pub(super) async fn tls(spec: &TargetSpec, cx: &mut Ctx) -> Result<Done, Fail> {
    let (tcp, _) = cx.connect(&spec.host, spec.port()?).await?;
    let want: Vec<&str> = spec.options.alpn.as_deref().into_iter().collect();
    let t0 = Instant::now();
    let (s, cert) = tls_connect(cx, tcp, server_name(spec), &want).await?;
    let took = ms(t0.elapsed());
    let conn = s.get_ref().1;
    let got = conn
        .alpn_protocol()
        .map(|a| String::from_utf8_lossy(a).into_owned());
    if let Some(w) = want.first()
        && got.as_deref() != Some(*w)
    {
        return Err(Fail::new("tls", "alpn_not_negotiated")
            .after(took)
            .detail(format!("the server did not choose {w}")));
    }
    let chain = conn.peer_certificates().map_or(0, <[_]>::len);
    let version = match conn.protocol_version() {
        Some(rustls::ProtocolVersion::TLSv1_3) => "TLS 1.3",
        _ => "TLS 1.2",
    };
    let mut d = version.to_string();
    if let Some(a) = got {
        d.push_str(&format!(", {a}"));
    }
    if let Some(c) = cert {
        d.push_str(&format!(
            ", cert expires {}, issued by {}, {chain} certificates sent",
            c.expires, c.issuer
        ));
    }
    done("tls", took, d)
}

// ------------------------------------------------------------------- QUIC

pub(super) struct Quic {
    pub conn: quinn::Connection,
    pub addr: SocketAddr,
    pub cert: Option<Cert>,
    /// Handshake time in ms.
    pub took: f64,
    _endpoint: quinn::Endpoint,
}

impl Drop for Quic {
    fn drop(&mut self) {
        self.conn.close(0u32.into(), b"");
    }
}

/// Reason and explanation of a failed QUIC connection.
fn quic_reason(e: &quinn::ConnectionError) -> (&'static str, String) {
    use quinn::ConnectionError as C;
    // Crypto errors carry the TLS alert in their low byte (RFC 9001, 4.8).
    let alert = |code: u64, text: &str| match code {
        0x178 => "alpn_rejected",
        0x170 => "sni_rejected",
        0x100..=0x1ff => match classify_text(text) {
            "tls_handshake_failed" => "quic_tls_failed",
            r => r,
        },
        _ => "quic_transport_error",
    };
    match e {
        C::VersionMismatch => ("quic_version", "no common QUIC version".into()),
        C::TransportError(t) => (alert(t.code.into(), &t.reason), t.to_string()),
        C::ConnectionClosed(c) => (
            alert(c.error_code.into(), &String::from_utf8_lossy(&c.reason)),
            c.to_string(),
        ),
        C::ApplicationClosed(c) => ("quic_closed", c.to_string()),
        C::Reset => ("reset", "the server reset the QUIC connection".into()),
        C::TimedOut => ("quic_no_answer", "no QUIC answer over UDP".into()),
        _ => ("quic_transport_error", e.to_string()),
    }
}

/// A verified QUIC connection. When nothing answers, a TCP connection to the
/// same port tells a missing server from blocked UDP or a server without QUIC.
pub(super) async fn quic_connect(
    cx: &mut Ctx,
    host: &str,
    port: u16,
    name: &str,
    alpn: &[&str],
) -> Result<Quic, Fail> {
    let addr = cx.resolve(host, port).await?[0];
    let tls = client(cx, alpn, true)?;
    let qc = quinn::crypto::rustls::QuicClientConfig::try_from(tls)
        .map_err(|_| Fail::unknown("quic", "tls_config"))?;
    let mut cfg = quinn::ClientConfig::new(Arc::new(qc));
    let mut transport = quinn::TransportConfig::default();
    transport.max_idle_timeout(
        quinn::IdleTimeout::try_from(cx.left().max(Duration::from_secs(1)) * 2).ok(),
    );
    cfg.transport_config(Arc::new(transport));
    let any: IpAddr = if cx.family == Family::V4 {
        std::net::Ipv4Addr::UNSPECIFIED.into()
    } else {
        std::net::Ipv6Addr::UNSPECIFIED.into()
    };
    let mut endpoint = quinn::Endpoint::client(SocketAddr::new(any, 0))
        .map_err(|_| Fail::unknown("quic", "family_unavailable"))?;
    endpoint.set_default_client_config(cfg);
    let t0 = Instant::now();
    let connecting = endpoint
        .connect(addr, name)
        .map_err(|e| Fail::unknown("quic", "quic_config").detail(e.to_string()))?;
    let wait = cx.left().mul_f64(0.7);
    let failed = match tokio::time::timeout(wait, connecting).await {
        Ok(Ok(conn)) => {
            let took = ms(t0.elapsed());
            cx.fact("handshake", took);
            let chain = conn
                .peer_identity()
                .and_then(|i| {
                    i.downcast::<Vec<rustls::pki_types::CertificateDer<'static>>>()
                        .ok()
                })
                .map(|c| *c)
                .unwrap_or_default();
            let cert = certificate(cx, &chain);
            return Ok(Quic {
                conn,
                addr,
                cert,
                took,
                _endpoint: endpoint,
            });
        }
        Ok(Err(e)) => quic_reason(&e),
        Err(_) => ("quic_no_answer", "no QUIC answer over UDP".to_string()),
    };
    let (reason, mut text) = failed;
    if reason == "quic_no_answer" {
        let tcp = tokio::time::timeout(cx.left(), tokio::net::TcpStream::connect(addr)).await;
        let answers = matches!(tcp, Ok(Ok(_)));
        cx.fact("tcp_answers", f64::from(u8::from(answers)));
        text = if answers {
            format!("{text}; TCP port {port} answers, so UDP is blocked or the server has no QUIC")
        } else {
            format!("{text}; TCP port {port} does not answer either")
        };
    }
    Err(Fail::new("quic", reason).detail(text))
}

pub(super) async fn quic(spec: &TargetSpec, cx: &mut Ctx) -> Result<Done, Fail> {
    let alpn = spec.options.alpn.as_deref().unwrap_or("h3");
    let q = quic_connect(cx, &spec.host, spec.port()?, server_name(spec), &[alpn]).await?;
    let rtt = ms(q.conn.rtt());
    cx.fact("path_rtt", rtt);
    let cert = q
        .cert
        .as_ref()
        .map_or(String::new(), |c| format!(", cert expires {}", c.expires));
    done("quic", q.took, format!("QUIC {alpn} at {}{cert}", q.addr))
}
