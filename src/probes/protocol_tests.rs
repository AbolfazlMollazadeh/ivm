//! Every protocol type against a working server and against the faults it
//! must recognise. The servers run in this process on loopback.

use super::*;
use rustls::pki_types::{CertificateDer, PrivateKeyDer};
use std::sync::Arc;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, UdpSocket};

fn spec(protocol: Protocol, port: u16) -> TargetSpec {
    TargetSpec {
        protocol,
        host: "127.0.0.1".into(),
        port: Some(port),
        path: None,
        expect: None,
        timeout: Duration::from_millis(1500),
        options: Options::default(),
    }
}

/// `ok`, or `stage/reason`.
fn say(r: &CheckResult) -> String {
    match r.outcome {
        CheckOutcome::Ok => "ok".into(),
        _ => format!("{}/{}", r.stage, r.reason.unwrap_or("?")),
    }
}

fn fact(r: &CheckResult, k: &str) -> Option<f64> {
    r.facts.iter().find(|f| f.0 == k).map(|f| f.1)
}

struct Lab {
    _dir: tempfile::TempDir,
    chain: Vec<CertificateDer<'static>>,
    key: PrivateKeyDer<'static>,
    roots: rustls::RootCertStore,
}

fn lab() -> Lab {
    let dir = tempfile::tempdir().unwrap();
    let (c, k) = (dir.path().join("s.pem"), dir.path().join("s.key"));
    crate::tls::generate_lab(dir.path(), "127.0.0.1", &c, &k).unwrap();
    let (chain, key) = crate::tls::load_pem(&c, &k).unwrap();
    let pem = std::fs::read(dir.path().join("lab-ca.pem")).unwrap();
    let mut roots = rustls::RootCertStore::empty();
    for c in crate::pem::certs(&mut pem.as_slice()) {
        roots.add(c.unwrap()).unwrap();
    }
    Lab {
        _dir: dir,
        chain,
        key,
        roots,
    }
}

impl Lab {
    fn server(&self, alpn: &[&str]) -> rustls::ServerConfig {
        let mut c = rustls::ServerConfig::builder_with_provider(crate::tls::provider())
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_no_client_auth()
            .with_single_cert(self.chain.clone(), self.key.clone_key())
            .unwrap();
        c.alpn_protocols = alpn.iter().map(|a| a.as_bytes().to_vec()).collect();
        c
    }
    async fn check(&self, s: &TargetSpec) -> CheckResult {
        check_with_roots(s, Family::V4, Some(self.roots.clone())).await
    }
    fn quic(&self, alpn: &str) -> quinn::Endpoint {
        let q = quinn::crypto::rustls::QuicServerConfig::try_from(self.server(&[alpn])).unwrap();
        quinn::Endpoint::server(
            quinn::ServerConfig::with_crypto(Arc::new(q)),
            "127.0.0.1:0".parse().unwrap(),
        )
        .unwrap()
    }
}

/// A TCP server that sends `reply` after the first bytes (or at once), then
/// closes or keeps the connection open.
async fn raw(first: bool, reply: &'static [u8], close: bool) -> u16 {
    let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = l.local_addr().unwrap().port();
    tokio::spawn(async move {
        while let Ok((mut s, _)) = l.accept().await {
            tokio::spawn(async move {
                if !first {
                    let _ = s.read(&mut [0u8; 2048]).await;
                }
                let _ = s.write_all(reply).await;
                if !close {
                    tokio::time::sleep(Duration::from_secs(20)).await;
                }
            });
        }
    });
    port
}

async fn udp(reply: impl Fn(&[u8], usize) -> Option<Vec<u8>> + Send + 'static) -> u16 {
    let s = UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let port = s.local_addr().unwrap().port();
    tokio::spawn(async move {
        let mut b = [0u8; 2048];
        let mut n = 0;
        while let Ok((len, a)) = s.recv_from(&mut b).await {
            n += 1;
            if let Some(r) = reply(&b[..len], n) {
                let _ = s.send_to(&r, a).await;
            }
        }
    });
    port
}

#[tokio::test]
async fn http_is_judged_by_the_response_not_by_the_connection() {
    for (reply, close, want) in [
        // Valid, and the server keeps the connection open: was a timeout.
        (
            &b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok"[..],
            false,
            "ok",
        ),
        (b"HTTP/1.1 204 No Content\r\n\r\n", false, "ok"),
        // A stream that never ends is a working service.
        (
            b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n2\r\nok\r\n",
            false,
            "ok",
        ),
        // Not HTTP at all: was healthy.
        (b"HELLO 200\r\n", true, "response/malformed_response"),
        (
            b"HTTP/1.1 abc OK\r\n\r\n",
            true,
            "response/malformed_response",
        ),
        (b"", true, "response/closed_early"),
        (b"", false, "response/timeout"),
        (
            b"HTTP/1.1 200 OK\r\nContent-Length: 50\r\n\r\npart",
            false,
            "response/body_incomplete",
        ),
        (
            b"HTTP/1.1 200 OK\r\nContent-Length: 50\r\n\r\npart",
            true,
            "response/body_incomplete",
        ),
        (
            b"HTTP/1.1 500 No\r\nContent-Length: 0\r\n\r\n",
            true,
            "response/unexpected_status",
        ),
    ] {
        let p = raw(false, reply, close).await;
        let r = check(&spec(Protocol::Http, p), Family::V4).await;
        assert_eq!(say(&r), want, "{:?} {r:?}", String::from_utf8_lossy(reply));
        if want == "ok" {
            assert!(fact(&r, "ttfb").is_some() && fact(&r, "connect").is_some());
        }
    }
}

#[tokio::test]
async fn a_redirect_is_named_and_not_followed() {
    let portal = raw(
        false,
        b"HTTP/1.1 302 Found\r\nLocation: http://portal.example/login?user=x\r\nContent-Length: 0\r\n\r\n",
        true,
    )
    .await;
    let s = spec(Protocol::Http, portal);
    let r = check(&s, Family::V4).await;
    assert_eq!(
        r.detail.as_deref(),
        Some("HTTP 302, HTTP/1.1, redirects to portal.example"),
        "names the host, not the query"
    );
}

async fn https_server(lab: &Lab, alpn: &[&str], body: &'static [u8]) -> u16 {
    let acc = tokio_rustls::TlsAcceptor::from(Arc::new(lab.server(alpn)));
    let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = l.local_addr().unwrap().port();
    tokio::spawn(async move {
        while let Ok((s, _)) = l.accept().await {
            let acc = acc.clone();
            tokio::spawn(async move {
                let Ok(s) = acc.accept(s).await else { return };
                let svc = hyper::service::service_fn(move |_| async move {
                    Ok::<_, std::convert::Infallible>(::http::Response::new(
                        http_body_util::Full::new(bytes::Bytes::from_static(body)),
                    ))
                });
                let _ = hyper::server::conn::http1::Builder::new()
                    .serve_connection(hyper_util::rt::TokioIo::new(s), svc)
                    .await;
            });
        }
    });
    port
}

#[tokio::test]
async fn https_checks_the_certificate_the_status_and_the_marker() {
    let lab = lab();
    let port = https_server(&lab, &["http/1.1"], b"hello IVM").await;
    let mut s = spec(Protocol::Https, port);
    s.expect = Some("200|IVM".into());
    let r = lab.check(&s).await;
    assert_eq!(say(&r), "ok", "{r:?}");
    assert!(fact(&r, "tls").is_some() && fact(&r, "cert_days").unwrap() > 80.0);
    s.expect = Some("200|other".into());
    assert_eq!(say(&lab.check(&s).await), "response/marker_missing");
    // Without the CA the certificate is refused, never ignored.
    let r = check(&s, Family::V4).await;
    assert_eq!(say(&r), "tls/cert_untrusted");
}

#[tokio::test]
async fn tls_reports_versions_certificates_and_refusals() {
    let lab = lab();
    let p = https_server(&lab, &["h2"], b"").await;
    let mut s = spec(Protocol::Tls, p);
    s.options.alpn = Some("h2".into());
    let r = lab.check(&s).await;
    assert_eq!(say(&r), "ok", "{r:?}");
    let d = r.detail.clone().unwrap();
    assert!(d.starts_with("TLS 1.3, h2, cert expires"), "{d}");
    assert_eq!(fact(&r, "tls_version"), Some(1.3));
    s.options.alpn = Some("imap".into());
    assert_eq!(say(&lab.check(&s).await), "tls/alpn_rejected");
    s.options = Options {
        sni: Some("other.example".into()),
        ..Options::default()
    };
    assert_eq!(say(&lab.check(&s).await), "tls/cert_name_mismatch");
    let plain = raw(false, b"HTTP/1.1 400 Bad Request\r\n\r\n", true).await;
    let r = lab.check(&spec(Protocol::Tls, plain)).await;
    assert_eq!(say(&r), "tls/not_tls", "{r:?}");
    let silent = raw(false, b"", false).await;
    let r = lab.check(&spec(Protocol::Tls, silent)).await;
    assert_eq!(say(&r), "tls/tls_timeout");
}

/// The question echoed with one A record, hand-built.
fn dns_answer(q: &[u8]) -> Vec<u8> {
    let mut r = q.to_vec();
    r[2] |= 0x80;
    r[7] = 1;
    r.extend_from_slice(&[0xc0, 12, 0, 1, 0, 1, 0, 0, 0, 60, 0, 4, 192, 0, 2, 7]);
    r
}

#[tokio::test]
async fn quic_needs_a_verified_handshake() {
    let lab = lab();
    let ep = lab.quic("h3");
    let port = ep.local_addr().unwrap().port();
    tokio::spawn(async move {
        while let Some(i) = ep.accept().await {
            tokio::spawn(async move {
                if let Ok(c) = i.await {
                    c.closed().await;
                }
            });
        }
    });
    let mut s = spec(Protocol::Quic, port);
    let r = lab.check(&s).await;
    assert_eq!(say(&r), "ok", "{r:?}");
    assert!(fact(&r, "handshake").is_some() && fact(&r, "cert_days").is_some());
    let r = check(&s, Family::V4).await;
    assert_eq!(say(&r), "quic/cert_untrusted", "{r:?}");
    s.options.alpn = Some("doq".into());
    let r = lab.check(&s).await;
    assert_eq!(say(&r), "quic/alpn_rejected", "{r:?}");

    // A server with TCP only: QUIC is missing, the server is not.
    let tcp = raw(false, b"", false).await;
    let r = lab.check(&spec(Protocol::Quic, tcp)).await;
    assert_eq!(say(&r), "quic/quic_no_answer");
    assert_eq!(fact(&r, "tcp_answers"), Some(1.0));
    // Any UDP service is not QUIC.
    let echo = udp(|b, _| Some(b.to_vec())).await;
    let r = lab.check(&spec(Protocol::Quic, echo)).await;
    assert_eq!(r.outcome, CheckOutcome::Failed, "{r:?}");
    assert_eq!(fact(&r, "tcp_answers"), Some(0.0));
}

#[tokio::test]
async fn dns_accepts_only_the_answer_to_its_question() {
    let mut s = spec(Protocol::Dns, 0);
    s.host = "probe.example@127.0.0.1".into();
    let mut run = async |port: u16| {
        s.port = Some(port);
        check(&s, Family::V4).await
    };
    // Another name in the answer: was accepted.
    let other = udp(|q, _| {
        let mut r = dns_answer(q);
        r[13] = b'x';
        Some(r)
    })
    .await;
    assert_eq!(say(&run(other).await), "query/wrong_answer");
    for (rcode, want) in [
        (2, "query/servfail"),
        (3, "query/nxdomain"),
        (5, "query/refused_query"),
    ] {
        let p = udp(move |q, _| {
            let mut r = q.to_vec();
            r[2] |= 0x80;
            r[3] = rcode;
            Some(r)
        })
        .await;
        assert_eq!(say(&run(p).await), want);
    }
    // One lost datagram is repeated, not an outage.
    let lossy = udp(|q, n| (n > 1).then(|| dns_answer(q))).await;
    let r = run(lossy).await;
    assert_eq!((say(&r).as_str(), fact(&r, "repeated")), ("ok", Some(1.0)));

    // A truncated answer is asked again over TCP: was "no answer".
    let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = l.local_addr().unwrap().port();
    let u = UdpSocket::bind(("127.0.0.1", port)).await.unwrap();
    tokio::spawn(async move {
        let mut b = [0u8; 512];
        while let Ok((n, a)) = u.recv_from(&mut b).await {
            let mut r = b[..n].to_vec();
            r[2] |= 0x82;
            let _ = u.send_to(&r, a).await;
        }
    });
    tokio::spawn(async move {
        while let Ok((mut s, _)) = l.accept().await {
            let n = s.read_u16().await.unwrap_or(0);
            let mut q = vec![0; usize::from(n)];
            let _ = s.read_exact(&mut q).await;
            let a = dns_answer(&q);
            let _ = s.write_u16(a.len() as u16).await;
            let _ = s.write_all(&a).await;
        }
    });
    let r = run(port).await;
    assert_eq!(
        (say(&r).as_str(), fact(&r, "tcp_fallback")),
        ("ok", Some(1.0)),
        "{r:?}"
    );
}

#[tokio::test]
async fn every_check_ends_at_its_deadline() {
    let silent = raw(false, b"", false).await;
    let quiet = udp(|_, _| None).await;
    let lab = lab();
    for p in Protocol::ALL {
        let mut s = spec(p, silent);
        s.timeout = Duration::from_millis(400);
        if matches!(p, Protocol::Udp | Protocol::Quic) {
            s.port = Some(quiet);
        }
        if p == Protocol::Dns {
            s.host = "a.example@127.0.0.1".into();
            s.port = Some(quiet);
        }
        let t = Instant::now();
        let r = lab.check(&s).await;
        assert!(
            t.elapsed() < Duration::from_millis(600),
            "{p:?} {:?}",
            t.elapsed()
        );
        assert_ne!(r.stage, "check", "{p:?} stopped only by the outer guard");
        if !matches!(p, Protocol::Tcp | Protocol::Icmp) {
            assert_eq!(r.outcome, CheckOutcome::Failed, "{p:?} {r:?}");
        }
    }
}

/// A QUIC server for tests/lab/tools.py, until it is stopped.
#[tokio::test]
#[ignore = "started by tests/lab/tools.py"]
async fn lab_quic() {
    let e = |k| std::env::var(k).expect("set by the lab");
    let (c, k) = (e("IVM_LAB_CERT"), e("IVM_LAB_KEY"));
    let (chain, key) = crate::tls::load_pem(c.as_ref(), k.as_ref()).unwrap();
    let lab = Lab {
        _dir: tempfile::tempdir().unwrap(),
        chain,
        key,
        roots: rustls::RootCertStore::empty(),
    };
    let q = quinn::crypto::rustls::QuicServerConfig::try_from(lab.server(&["h3"])).unwrap();
    let q = quinn::ServerConfig::with_crypto(Arc::new(q));
    let s = quinn::Endpoint::server(q, e("IVM_LAB_ADDR").parse().unwrap()).unwrap();
    while let Some(c) = s.accept().await {
        tokio::spawn(async move {
            if let Ok(c) = c.await {
                c.closed().await;
            }
        });
    }
}
