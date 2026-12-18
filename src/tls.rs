//! Web certificate handling (I05): load and verify imported certificates,
//! generate a restricted lab CA, and hot-reload a replacement without
//! downtime while keeping the previous valid certificate on failure.

use crate::domain::UnixMillis;
use rustls::crypto::CryptoProvider;
use rustls::pki_types::{CertificateDer, PrivateKeyDer};
use rustls::server::{ClientHello, ResolvesServerCert};
use rustls::sign::CertifiedKey;
use serde::Serialize;
use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};

#[derive(Debug, thiserror::Error)]
pub enum TlsError {
    #[error("cannot read {path}: {source}")]
    Read {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("{path} contains no PEM certificate")]
    NoCertificate { path: PathBuf },
    #[error("{path} contains no usable private key")]
    NoKey { path: PathBuf },
    #[error("certificate could not be parsed: {0}")]
    Parse(String),
    #[error("private key does not match the certificate")]
    KeyMismatch,
    #[error("certificate is not valid yet (from {not_before})")]
    NotYetValid { not_before: String },
    #[error("certificate expired at {not_after}")]
    Expired { not_after: String },
    #[error("certificate does not cover `{host}` (SAN: {sans})")]
    NameMismatch { host: String, sans: String },
    #[error("unsupported key type")]
    UnsupportedKey,
    #[error("certificate generation failed: {0}")]
    Generate(String),
    #[error("cannot write {path}: {source}")]
    Write {
        path: PathBuf,
        source: std::io::Error,
    },
}

/// Facts about the active certificate, shown in CLI and Settings.
/// Certificate health for diagnostics: healthy while at least 7 days remain
/// or the renewal point (two thirds of the validity) has not been reached.
/// Short-lived certificates (about 6 days) are therefore healthy when fresh
/// and only fail once their renewal is overdue.
pub fn cert_healthy(not_before_ms: i64, not_after_ms: i64, now_ms: i64) -> bool {
    if now_ms >= not_after_ms {
        return false;
    }
    let life = (not_after_ms - not_before_ms).max(1);
    not_after_ms - now_ms >= 7 * 86_400_000 || (not_after_ms - now_ms) * 3 > life
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CertSummary {
    pub subject_alt_names: Vec<String>,
    pub issuer: String,
    pub not_before: String,
    pub not_after: String,
    pub not_before_ms: i64,
    pub not_after_ms: i64,
    pub chain_len: usize,
    pub sha256_fingerprint: String,
}

/// The ring provider. rustls now recommends aws-lc-rs for post-quantum key
/// exchange; switching needs a C/CMake toolchain on build hosts and is an
/// open Phase 8 decision recorded in docs/ARCHITECTURE.md.
#[allow(deprecated)]
pub fn provider() -> Arc<CryptoProvider> {
    Arc::new(rustls::crypto::ring::default_provider())
}

fn read(path: &Path) -> Result<Vec<u8>, TlsError> {
    std::fs::read(path).map_err(|source| TlsError::Read {
        path: path.to_path_buf(),
        source,
    })
}

pub fn load_pem(
    cert_path: &Path,
    key_path: &Path,
) -> Result<(Vec<CertificateDer<'static>>, PrivateKeyDer<'static>), TlsError> {
    let cert_pem = read(cert_path)?;
    let chain: Vec<CertificateDer<'static>> = rustls_pemfile::certs(&mut cert_pem.as_slice())
        .collect::<Result<_, _>>()
        .map_err(|e| TlsError::Parse(e.to_string()))?;
    if chain.is_empty() {
        return Err(TlsError::NoCertificate {
            path: cert_path.to_path_buf(),
        });
    }
    let key_pem = zeroize::Zeroizing::new(read(key_path)?);
    let key = rustls_pemfile::private_key(&mut key_pem.as_slice())
        .map_err(|e| TlsError::Parse(e.to_string()))?
        .ok_or_else(|| TlsError::NoKey {
            path: key_path.to_path_buf(),
        })?;
    Ok((chain, key))
}

fn host_matches(host: &str, sans: &[String]) -> bool {
    let host = host.to_ascii_lowercase();
    if let Ok(ip) = host.parse::<std::net::IpAddr>() {
        return sans
            .iter()
            .any(|s| s.parse::<std::net::IpAddr>().ok() == Some(ip));
    }
    sans.iter().any(|s| {
        let s = s.to_ascii_lowercase();
        if let Some(rest) = s.strip_prefix("*.") {
            host.split_once('.')
                .is_some_and(|(label, tail)| !label.is_empty() && tail == rest)
        } else {
            s == host
        }
    })
}

/// Parse and verify a certificate chain and key for `host` at `now`.
pub fn verify(
    chain: Vec<CertificateDer<'static>>,
    key: PrivateKeyDer<'static>,
    host: &str,
    now: UnixMillis,
) -> Result<(Arc<CertifiedKey>, CertSummary), TlsError> {
    use x509_parser::prelude::*;
    let (_, leaf) =
        X509Certificate::from_der(chain[0].as_ref()).map_err(|e| TlsError::Parse(e.to_string()))?;
    let mut sans = Vec::new();
    if let Ok(Some(ext)) = leaf.subject_alternative_name() {
        for n in &ext.value.general_names {
            match n {
                GeneralName::DNSName(d) => sans.push((*d).to_string()),
                GeneralName::IPAddress(b) => match b.len() {
                    4 => sans.push(
                        std::net::Ipv4Addr::from(<[u8; 4]>::try_from(*b).unwrap_or_default())
                            .to_string(),
                    ),
                    16 => sans.push(
                        std::net::Ipv6Addr::from(<[u8; 16]>::try_from(*b).unwrap_or_default())
                            .to_string(),
                    ),
                    _ => {}
                },
                _ => {}
            }
        }
    }
    let nb = leaf.validity().not_before.timestamp() * 1000;
    let na = leaf.validity().not_after.timestamp() * 1000;
    let fmt = |ms: i64| UnixMillis(ms).to_rfc3339();
    if now.0 < nb {
        return Err(TlsError::NotYetValid {
            not_before: fmt(nb),
        });
    }
    if now.0 >= na {
        return Err(TlsError::Expired { not_after: fmt(na) });
    }
    if !host_matches(host, &sans) {
        return Err(TlsError::NameMismatch {
            host: host.to_string(),
            sans: sans.join(", "),
        });
    }
    let summary = CertSummary {
        subject_alt_names: sans,
        issuer: leaf.issuer().to_string(),
        not_before: fmt(nb),
        not_after: fmt(na),
        not_before_ms: nb,
        not_after_ms: na,
        chain_len: chain.len(),
        sha256_fingerprint: {
            use sha2::Digest;
            sha2::Sha256::digest(chain[0].as_ref())
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect::<Vec<_>>()
                .join(":")
        },
    };
    let signing = provider()
        .key_provider
        .load_private_key(key)
        .map_err(|_| TlsError::UnsupportedKey)?;
    let ck = CertifiedKey::new(chain, signing);
    ck.keys_match().map_err(|_| TlsError::KeyMismatch)?;
    Ok((Arc::new(ck), summary))
}

pub fn load_and_verify(
    cert: &Path,
    key: &Path,
    host: &str,
    now: UnixMillis,
) -> Result<(Arc<CertifiedKey>, CertSummary), TlsError> {
    let (chain, k) = load_pem(cert, key)?;
    verify(chain, k, host, now)
}

/// `notBefore` of the first certificate in a PEM file, in Unix ms.
pub fn not_before_ms(cert: &Path) -> Option<i64> {
    use x509_parser::prelude::*;
    let pem = std::fs::read(cert).ok()?;
    let der = rustls_pemfile::certs(&mut pem.as_slice()).next()?.ok()?;
    let (_, x) = X509Certificate::from_der(der.as_ref()).ok()?;
    Some(x.validity().not_before.timestamp() * 1000)
}

/// Certificate resolver that can be swapped atomically while serving.
#[derive(Debug)]
pub struct ReloadableCert {
    current: RwLock<(Arc<CertifiedKey>, CertSummary)>,
}

impl ReloadableCert {
    pub fn new(ck: Arc<CertifiedKey>, s: CertSummary) -> Arc<Self> {
        Arc::new(Self {
            current: RwLock::new((ck, s)),
        })
    }
    pub fn summary(&self) -> CertSummary {
        self.current
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .1
            .clone()
    }
    /// Verify the files and swap them in. On any error the previous valid
    /// certificate stays active and the error is returned.
    pub fn reload(
        &self,
        cert: &Path,
        key: &Path,
        host: &str,
        now: UnixMillis,
    ) -> Result<CertSummary, TlsError> {
        let (ck, s) = load_and_verify(cert, key, host, now)?;
        let mut g = self
            .current
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let changed = g.1.sha256_fingerprint != s.sha256_fingerprint;
        *g = (ck, s.clone());
        if changed {
            tracing::info!(not_after = %s.not_after, "web certificate reloaded");
        }
        Ok(s)
    }
}

impl ResolvesServerCert for ReloadableCert {
    fn resolve(&self, _hello: ClientHello<'_>) -> Option<Arc<CertifiedKey>> {
        Some(
            self.current
                .read()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .0
                .clone(),
        )
    }
}

pub fn server_config(resolver: Arc<ReloadableCert>) -> Result<Arc<rustls::ServerConfig>, TlsError> {
    let mut cfg = rustls::ServerConfig::builder_with_provider(provider())
        .with_safe_default_protocol_versions()
        .map_err(|e| TlsError::Parse(e.to_string()))?
        .with_no_client_auth()
        .with_cert_resolver(resolver);
    cfg.alpn_protocols = vec![b"http/1.1".to_vec()];
    Ok(Arc::new(cfg))
}

// ------------------------------------------------------------------ lab CA

/// Paths of a generated lab CA and server certificate.
#[derive(Debug, Clone, Serialize)]
pub struct LabFiles {
    pub ca_cert: PathBuf,
    pub server_cert: PathBuf,
    pub server_key: PathBuf,
}

fn write_file(p: &Path, data: &[u8], mode: u32) -> Result<(), TlsError> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    let w = |source| TlsError::Write {
        path: p.to_path_buf(),
        source,
    };
    if let Some(d) = p.parent() {
        std::fs::create_dir_all(d).map_err(w)?;
    }
    let tmp = p.with_extension("tmp");
    let _ = std::fs::remove_file(&tmp);
    let mut f = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(mode)
        .open(&tmp)
        .map_err(w)?;
    f.write_all(data).map_err(w)?;
    f.sync_all().map_err(w)?;
    std::fs::rename(&tmp, p).map_err(w)
}

/// Generate a restricted lab CA (valid 1 year, name-constrained to `host`)
/// and a server certificate (valid 90 days) for `host`. The CA key is
/// written next to the CA (mode 0600) so the server certificate can be
/// re-issued; operators who prefer can delete it after installing the CA.
pub fn generate_lab(
    dir: &Path,
    host: &str,
    server_cert: &Path,
    server_key: &Path,
) -> Result<LabFiles, TlsError> {
    use rcgen::{
        BasicConstraints, CertificateParams, DnType, ExtendedKeyUsagePurpose, IsCa, KeyPair,
        KeyUsagePurpose, SanType,
    };
    let g = |e: rcgen::Error| TlsError::Generate(e.to_string());
    let now = time::OffsetDateTime::now_utc();
    let san = match host.parse::<std::net::IpAddr>() {
        Ok(ip) => SanType::IpAddress(ip),
        Err(_) => SanType::DnsName(host.try_into().map_err(g)?),
    };

    let ca_key = KeyPair::generate().map_err(g)?;
    let mut ca = CertificateParams::default();
    ca.distinguished_name.push(
        DnType::CommonName,
        format!("IVM restricted lab CA for {host}"),
    );
    ca.is_ca = IsCa::Ca(BasicConstraints::Constrained(0));
    ca.key_usages = vec![KeyUsagePurpose::KeyCertSign, KeyUsagePurpose::CrlSign];
    ca.not_before = now - time::Duration::minutes(5);
    ca.not_after = now + time::Duration::days(365);
    ca.name_constraints = Some(rcgen::NameConstraints {
        permitted_subtrees: vec![match host.parse::<std::net::IpAddr>() {
            Ok(std::net::IpAddr::V4(v4)) => {
                rcgen::GeneralSubtree::IpAddress(rcgen::CidrSubnet::V4(v4.octets(), [255; 4]))
            }
            Ok(std::net::IpAddr::V6(v6)) => {
                rcgen::GeneralSubtree::IpAddress(rcgen::CidrSubnet::V6(v6.octets(), [255; 16]))
            }
            Err(_) => rcgen::GeneralSubtree::DnsName(host.to_string()),
        }],
        excluded_subtrees: vec![],
    });
    let ca_cert = ca.self_signed(&ca_key).map_err(g)?;

    let key = KeyPair::generate().map_err(g)?;
    let mut sp = CertificateParams::default();
    sp.distinguished_name
        .push(DnType::CommonName, host.to_string());
    sp.subject_alt_names = vec![san];
    sp.extended_key_usages = vec![ExtendedKeyUsagePurpose::ServerAuth];
    sp.key_usages = vec![KeyUsagePurpose::DigitalSignature];
    sp.not_before = now - time::Duration::minutes(5);
    sp.not_after = now + time::Duration::days(90);
    let leaf = sp.signed_by(&key, &ca_cert, &ca_key).map_err(g)?;

    let files = LabFiles {
        ca_cert: dir.join("lab-ca.pem"),
        server_cert: server_cert.to_path_buf(),
        server_key: server_key.to_path_buf(),
    };
    write_file(&files.ca_cert, ca_cert.pem().as_bytes(), 0o644)?;
    write_file(
        &dir.join("lab-ca.key"),
        ca_key.serialize_pem().as_bytes(),
        0o600,
    )?;
    write_file(server_key, key.serialize_pem().as_bytes(), 0o600)?;
    write_file(
        server_cert,
        format!("{}{}", leaf.pem(), ca_cert.pem()).as_bytes(),
        0o644,
    )?;
    Ok(files)
}

#[cfg(test)]
mod health_tests {
    use super::cert_healthy;
    const D: i64 = 86_400_000;

    #[test]
    fn short_lived_certificates_are_healthy_until_renewal_is_overdue() {
        assert!(cert_healthy(0, 6 * D, D)); // fresh 6-day cert
        assert!(!cert_healthy(0, 6 * D, 5 * D)); // past 2/3, renewal overdue
        assert!(cert_healthy(0, 90 * D, 80 * D)); // 10 days left of 90
        assert!(!cert_healthy(0, 90 * D, 85 * D)); // 5 days left of 90
        assert!(!cert_healthy(0, 6 * D, 6 * D)); // expired
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lab_certificate_verifies_for_its_host_only() {
        let dir = tempfile::tempdir().unwrap();
        let (c, k) = (dir.path().join("s.pem"), dir.path().join("s.key"));
        generate_lab(dir.path(), "192.0.2.10", &c, &k).unwrap();
        let (_, s) = load_and_verify(&c, &k, "192.0.2.10", UnixMillis::now()).unwrap();
        assert_eq!(s.subject_alt_names, vec!["192.0.2.10"]);
        assert_eq!(s.chain_len, 2);
        assert!(matches!(
            load_and_verify(&c, &k, "192.0.2.11", UnixMillis::now()),
            Err(TlsError::NameMismatch { .. })
        ));
        let far = UnixMillis(s.not_after_ms);
        assert!(matches!(
            load_and_verify(&c, &k, "192.0.2.10", far),
            Err(TlsError::Expired { .. })
        ));
        assert!(matches!(
            load_and_verify(&c, &k, "192.0.2.10", UnixMillis(0)),
            Err(TlsError::NotYetValid { .. })
        ));
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            std::fs::metadata(&k).unwrap().permissions().mode() & 0o777,
            0o600
        );
    }

    #[test]
    fn imported_key_mismatch_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let a = dir.path().join("a");
        let b = dir.path().join("b");
        generate_lab(
            &a,
            "monitor.example.com",
            &a.join("s.pem"),
            &a.join("s.key"),
        )
        .unwrap();
        generate_lab(
            &b,
            "monitor.example.com",
            &b.join("s.pem"),
            &b.join("s.key"),
        )
        .unwrap();
        let r = load_and_verify(
            &a.join("s.pem"),
            &b.join("s.key"),
            "monitor.example.com",
            UnixMillis::now(),
        );
        assert!(matches!(r, Err(TlsError::KeyMismatch)), "{r:?}");
    }

    #[test]
    fn reload_keeps_previous_certificate_on_failure() {
        let dir = tempfile::tempdir().unwrap();
        let (c, k) = (dir.path().join("s.pem"), dir.path().join("s.key"));
        generate_lab(dir.path(), "2001:db8::10", &c, &k).unwrap();
        let (ck, s) = load_and_verify(&c, &k, "2001:db8::10", UnixMillis::now()).unwrap();
        let r = ReloadableCert::new(ck, s.clone());
        std::fs::write(&c, b"garbage").unwrap();
        assert!(r.reload(&c, &k, "2001:db8::10", UnixMillis::now()).is_err());
        assert_eq!(r.summary(), s);
        generate_lab(dir.path(), "2001:db8::10", &c, &k).unwrap();
        let s2 = r.reload(&c, &k, "2001:db8::10", UnixMillis::now()).unwrap();
        assert_ne!(s2.sha256_fingerprint, s.sha256_fingerprint);
        assert_eq!(r.summary(), s2);
    }

    #[test]
    fn wildcard_and_ip_matching() {
        let sans = vec![
            "*.example.com".to_string(),
            "192.0.2.1".to_string(),
            "2001:db8::1".to_string(),
        ];
        assert!(host_matches("monitor.example.com", &sans));
        assert!(!host_matches("a.b.example.com", &sans));
        assert!(!host_matches("example.com", &sans));
        assert!(host_matches("192.0.2.1", &sans));
        assert!(host_matches("2001:DB8:0::1", &sans));
    }
}
