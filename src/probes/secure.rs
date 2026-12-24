//! Trust store and TLS connections. Certificates are always verified.

use super::{Ctx, Fail, ms};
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

fn client(cx: &Ctx, alpn: &[&str]) -> Result<rustls::ClientConfig, Fail> {
    let mut c = rustls::ClientConfig::builder_with_provider(crate::tls::provider())
        .with_safe_default_protocol_versions()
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
}

/// Facts of the certificate that was just verified.
fn certificate(cx: &mut Ctx, chain: &[rustls::pki_types::CertificateDer<'_>]) -> Option<Cert> {
    use x509_parser::prelude::*;
    let (_, x) = X509Certificate::from_der(chain.first()?.as_ref()).ok()?;
    let end = x.validity().not_after.timestamp() * 1000;
    let now = crate::domain::UnixMillis::now().0;
    cx.fact("cert_days", (end - now) as f64 / 86_400_000.0);
    Some(Cert {
        expires: crate::domain::UnixMillis(end).to_rfc3339(),
    })
}

pub(super) type Tls = tokio_rustls::client::TlsStream<tokio::net::TcpStream>;

/// TLS over an open connection, verified for `name`.
pub(super) async fn tls_connect(
    cx: &mut Ctx,
    tcp: tokio::net::TcpStream,
    name: &str,
    alpn: &[&str],
) -> Result<(Tls, Option<Cert>), Fail> {
    let cfg = client(cx, alpn)?;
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
