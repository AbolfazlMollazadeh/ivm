//! PEM decoding via `rustls-pki-types` (replaces the unmaintained
//! `rustls-pemfile`, RUSTSEC-2025-0134). Same call shapes as before.

use rustls::pki_types::pem::{self, PemObject};
use rustls::pki_types::{CertificateDer, PrivateKeyDer};

fn io(e: pem::Error) -> std::io::Error {
    std::io::Error::new(std::io::ErrorKind::InvalidData, e.to_string())
}

/// All certificates in a PEM document.
pub fn certs(
    rd: &mut &[u8],
) -> impl Iterator<Item = Result<CertificateDer<'static>, std::io::Error>> {
    let data = rd.to_vec();
    CertificateDer::pem_slice_iter(&data)
        .map(|r| r.map_err(io))
        .collect::<Vec<_>>()
        .into_iter()
}

/// One certificate as a PEM document.
pub fn encode_cert(der: &[u8]) -> String {
    use base64::Engine;
    let b = base64::engine::general_purpose::STANDARD.encode(der);
    let mut s = String::from("-----BEGIN CERTIFICATE-----\n");
    for l in b.as_bytes().chunks(64) {
        s.push_str(&String::from_utf8_lossy(l));
        s.push('\n');
    }
    s.push_str("-----END CERTIFICATE-----\n");
    s
}

/// The first private key (PKCS#8, PKCS#1 or SEC1), or `None`.
pub fn private_key(rd: &mut &[u8]) -> Result<Option<PrivateKeyDer<'static>>, std::io::Error> {
    match PrivateKeyDer::from_pem_slice(rd) {
        Ok(k) => Ok(Some(k)),
        Err(pem::Error::NoItemsFound) => Ok(None),
        Err(e) => Err(io(e)),
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn decodes_lab_material_and_rejects_garbage() {
        let d = tempfile::tempdir().unwrap();
        let l = crate::tls::generate_lab(
            d.path(),
            "127.0.0.1",
            &d.path().join("s.pem"),
            &d.path().join("s.key"),
        )
        .unwrap();
        let ca = std::fs::read(&l.ca_cert).unwrap();
        let der = super::certs(&mut ca.as_slice()).next().unwrap().unwrap();
        let again = super::encode_cert(&der);
        assert_eq!(
            super::certs(&mut again.as_bytes()).next().unwrap().unwrap(),
            der
        );
        let k = std::fs::read(d.path().join("s.key")).unwrap();
        assert!(super::private_key(&mut k.as_slice()).unwrap().is_some());
        assert!(
            super::private_key(&mut &b"no pem here"[..])
                .unwrap()
                .is_none()
        );
        assert_eq!(super::certs(&mut &b"nothing"[..]).count(), 0);
    }
}
