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

async fn closed_port() -> u16 {
    let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
    l.local_addr().unwrap().port()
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
async fn redirects_stay_on_the_approved_destination() {
    let portal = raw(
        false,
        b"HTTP/1.1 302 Found\r\nLocation: http://portal.example/login?user=x\r\nContent-Length: 0\r\n\r\n",
        true,
    )
    .await;
    let mut s = spec(Protocol::Http, portal);
    let r = check(&s, Family::V4).await;
    assert_eq!(
        r.detail.as_deref(),
        Some("HTTP 302, HTTP/1.1, redirects to portal.example"),
        "names the host, not the query"
    );
    s.options.follow = Some(true);
    let r = check(&s, Family::V4).await;
    assert_eq!(say(&r), "response/redirect_elsewhere");
    let looping = raw(
        false,
        b"HTTP/1.1 302 Found\r\nLocation: /again\r\nContent-Length: 0\r\n\r\n",
        true,
    )
    .await;
    s.port = Some(looping);
    let r = check(&s, Family::V4).await;
    assert_eq!(say(&r), "response/too_many_redirects");
}

async fn h2_server(lab: &Lab, alpn: &[&str], body: &'static [u8], kind: &'static str) -> u16 {
    let acc = tokio_rustls::TlsAcceptor::from(Arc::new(lab.server(alpn)));
    let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = l.local_addr().unwrap().port();
    tokio::spawn(async move {
        while let Ok((s, _)) = l.accept().await {
            let acc = acc.clone();
            tokio::spawn(async move {
                let Ok(s) = acc.accept(s).await else { return };
                let h2 = s.get_ref().1.alpn_protocol() == Some(b"h2");
                let svc = hyper::service::service_fn(
                    move |req: ::http::Request<hyper::body::Incoming>| async move {
                        use http_body_util::BodyExt;
                        let q = req
                            .into_body()
                            .collect()
                            .await
                            .map(|b| b.to_bytes())
                            .unwrap_or_default();
                        // For DoH: the question plus the answer in `body`.
                        let out = if kind == "application/dns-message" {
                            dns_answer(&q)
                        } else {
                            body.to_vec()
                        };
                        ::http::Response::builder()
                            .header("content-type", kind)
                            .body(http_body_util::Full::new(bytes::Bytes::from(out)))
                    },
                );
                let io = hyper_util::rt::TokioIo::new(s);
                if h2 {
                    let _ = hyper::server::conn::http2::Builder::new(
                        hyper_util::rt::TokioExecutor::new(),
                    )
                    .serve_connection(io, svc)
                    .await;
                } else {
                    let _ = hyper::server::conn::http1::Builder::new()
                        .serve_connection(io, svc)
                        .await;
                }
            });
        }
    });
    port
}

#[tokio::test]
async fn http2_and_https_name_the_negotiated_version() {
    let lab = lab();
    let both = h2_server(&lab, &["h2", "http/1.1"], b"hello IVM", "text/plain").await;
    let old = h2_server(&lab, &["http/1.1"], b"hello IVM", "text/plain").await;
    let mut s = spec(Protocol::Http2, both);
    s.expect = Some("200|IVM".into());
    let r = lab.check(&s).await;
    assert_eq!(say(&r), "ok", "{r:?}");
    assert_eq!(fact(&r, "http_version"), Some(2.0));
    assert!(fact(&r, "tls").is_some() && fact(&r, "cert_days").unwrap() > 80.0);
    s.port = Some(old);
    let r = lab.check(&s).await;
    assert_eq!(say(&r), "tls/http2_not_negotiated");
    assert!(r.detail.unwrap().contains("HTTP/1.1"));
    s.protocol = Protocol::Https;
    let r = lab.check(&s).await;
    assert_eq!(
        (say(&r).as_str(), fact(&r, "http_version")),
        ("ok", Some(1.1))
    );
    // Without the CA the certificate is refused, never ignored.
    let r = check(&s, Family::V4).await;
    assert_eq!(say(&r), "tls/cert_untrusted");
}

#[tokio::test]
async fn tls_reports_versions_certificates_and_refusals() {
    let lab = lab();
    let p = h2_server(&lab, &["h2"], b"", "text/plain").await;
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
async fn quic_http3_and_doq() {
    let lab = lab();
    let ep = lab.quic("h3");
    let port = ep.local_addr().unwrap().port();
    tokio::spawn(async move {
        while let Some(i) = ep.accept().await {
            tokio::spawn(async move {
                let Ok(c) = i.await else { return };
                let Ok(mut h) =
                    h3::server::Connection::<_, bytes::Bytes>::new(h3_quinn::Connection::new(c))
                        .await
                else {
                    return;
                };
                while let Ok(Some(r)) = h.accept().await {
                    let Ok((_, mut s)) = r.resolve_request().await else {
                        return;
                    };
                    let _ = s.send_response(::http::Response::new(())).await;
                    let _ = s.send_data(bytes::Bytes::from_static(b"over three")).await;
                    let _ = s.finish().await;
                }
            });
        }
    });
    let mut s = spec(Protocol::Quic, port);
    let r = lab.check(&s).await;
    assert_eq!(say(&r), "ok", "{r:?}");
    assert!(fact(&r, "handshake").is_some() && fact(&r, "cert_days").is_some());
    s.options.alpn = Some("doq".into());
    let r = lab.check(&s).await;
    assert_eq!(say(&r), "quic/alpn_rejected", "{r:?}");
    let mut h = spec(Protocol::Http3, port);
    h.expect = Some("200|three".into());
    let r = lab.check(&h).await;
    assert_eq!(say(&r), "ok", "{r:?}");
    assert_eq!(fact(&r, "http_version"), Some(3.0));
    let r = check(&h, Family::V4).await;
    assert_eq!(say(&r), "quic/cert_untrusted", "{r:?}");

    // A server with TCP only: QUIC is missing, the server is not.
    let tcp = raw(false, b"", false).await;
    let r = lab.check(&spec(Protocol::Http3, tcp)).await;
    assert_eq!(say(&r), "quic/quic_no_answer");
    assert_eq!(fact(&r, "tcp_answers"), Some(1.0));
    // Any UDP service is not QUIC.
    let echo = udp(|b, _| Some(b.to_vec())).await;
    let r = lab.check(&spec(Protocol::Quic, echo)).await;
    assert_eq!(r.outcome, CheckOutcome::Failed, "{r:?}");
    assert_eq!(fact(&r, "tcp_answers"), Some(0.0));

    let ep = lab.quic("doq");
    let port = ep.local_addr().unwrap().port();
    tokio::spawn(async move {
        while let Some(i) = ep.accept().await {
            let Ok(c) = i.await else { continue };
            tokio::spawn(async move {
                while let Ok((mut tx, mut rx)) = c.accept_bi().await {
                    let m = rx.read_to_end(2000).await.unwrap_or_default();
                    let a = dns_answer(&m[2..]);
                    let _ = tx.write_all(&(a.len() as u16).to_be_bytes()).await;
                    let _ = tx.write_all(&a).await;
                    let _ = tx.finish();
                }
            });
        }
    });
    let mut s = spec(Protocol::Doq, port);
    s.expect = Some("192.0.2.7".into());
    let r = lab.check(&s).await;
    assert_eq!(say(&r), "ok", "{r:?}");
    s.expect = Some("192.0.2.8".into());
    assert_eq!(say(&lab.check(&s).await), "query/unexpected_answer");
}

#[tokio::test]
async fn dns_over_tls_and_https() {
    let lab = lab();
    let acc = tokio_rustls::TlsAcceptor::from(Arc::new(lab.server(&["dot"])));
    let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = l.local_addr().unwrap().port();
    tokio::spawn(async move {
        while let Ok((s, _)) = l.accept().await {
            let Ok(mut s) = acc.accept(s).await else {
                continue;
            };
            let n = s.read_u16().await.unwrap_or(0);
            let mut q = vec![0; usize::from(n)];
            let _ = s.read_exact(&mut q).await;
            let a = dns_answer(&q);
            let _ = s.write_u16(a.len() as u16).await;
            let _ = s.write_all(&a).await;
            let _ = s.shutdown().await;
        }
    });
    let r = lab.check(&spec(Protocol::Dot, port)).await;
    assert_eq!(say(&r), "ok", "{r:?}");
    assert!(r.detail.unwrap().contains("192.0.2.7"));
    let good = h2_server(&lab, &["h2"], b"", "application/dns-message").await;
    let r = lab.check(&spec(Protocol::Doh, good)).await;
    assert_eq!(say(&r), "ok", "{r:?}");
    let web = h2_server(&lab, &["h2"], b"<html>", "text/html").await;
    let r = lab.check(&spec(Protocol::Doh, web)).await;
    assert_eq!(say(&r), "response/not_a_dns_answer");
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
async fn websocket_needs_a_real_upgrade_and_pong() {
    async fn server(answer_ping: bool, honest: bool) -> u16 {
        let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = l.local_addr().unwrap().port();
        tokio::spawn(async move {
            while let Ok((mut s, _)) = l.accept().await {
                tokio::spawn(async move {
                    let mut b = vec![0u8; 4096];
                    let n = s.read(&mut b).await.unwrap_or(0);
                    let text = String::from_utf8_lossy(&b[..n]).to_string();
                    let key = text
                        .lines()
                        .find_map(|l| l.strip_prefix("sec-websocket-key: "))
                        .unwrap_or("");
                    use base64::Engine;
                    let d = ring::digest::digest(
                        &ring::digest::SHA1_FOR_LEGACY_USE_ONLY,
                        format!("{key}258EAFA5-E914-47DA-95CA-C5AB0DC85B11").as_bytes(),
                    );
                    let acc = base64::engine::general_purpose::STANDARD.encode(if honest {
                        d.as_ref()
                    } else {
                        b"x"
                    });
                    let _ = s
                        .write_all(format!("HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {acc}\r\n\r\n").as_bytes())
                        .await;
                    loop {
                        let mut h = [0u8; 6];
                        if s.read_exact(&mut h).await.is_err() {
                            return;
                        }
                        let mut d = vec![0u8; usize::from(h[1] & 0x7f)];
                        let _ = s.read_exact(&mut d).await;
                        for (i, x) in d.iter_mut().enumerate() {
                            *x ^= h[2 + i % 4];
                        }
                        if !answer_ping {
                            return;
                        }
                        // Ping: pong. Text: echo.
                        let op = if h[0] & 15 == 9 { 0x8a } else { 0x81 };
                        let _ = s.write_all(&[op, d.len() as u8]).await;
                        let _ = s.write_all(&d).await;
                    }
                });
            }
        });
        port
    }
    let mut s = spec(Protocol::Websocket, server(true, true).await);
    s.options.plain = Some(true);
    s.options.spacing_ms = Some(50);
    s.options.send = Some("hello".into());
    s.expect = Some("hell".into());
    let r = check(&s, Family::V4).await;
    assert_eq!(
        (say(&r).as_str(), r.sent, r.received),
        ("ok", Some(3), Some(3)),
        "{r:?}"
    );
    s.expect = Some("other".into());
    assert_eq!(
        say(&check(&s, Family::V4).await),
        "response/unexpected_reply"
    );
    s.port = Some(server(false, true).await);
    assert_eq!(say(&check(&s, Family::V4).await), "ping/disconnected");
    s.port = Some(server(true, false).await);
    assert_eq!(say(&check(&s, Family::V4).await), "upgrade/upgrade_invalid");
    s.port = Some(raw(false, b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n", true).await);
    assert_eq!(say(&check(&s, Family::V4).await), "upgrade/upgrade_refused");
}

#[tokio::test]
async fn ssh_reads_the_identification_and_optionally_the_offer() {
    let ok = raw(
        true,
        b"SSH-2.0-OpenSSH_9.6\r\n\0\0\0\x0c\x04\x14aaaaaaaaaa",
        false,
    )
    .await;
    let mut s = spec(Protocol::Ssh, ok);
    let r = check(&s, Family::V4).await;
    assert_eq!(
        (say(&r).as_str(), r.detail.as_deref()),
        ("ok", Some("SSH-2.0-OpenSSH_9.6"))
    );
    s.options.handshake = Some(true);
    assert_eq!(say(&check(&s, Family::V4).await), "ok");
    for (reply, close, want) in [
        (&b"SSH-1.5-old\r\n"[..], false, "response/ssh_version"),
        (b"220 mail ready\r\n", true, "response/not_ssh"),
        (b"HTTP/1.1 400 Bad\r\n", false, "response/not_ssh"),
        (b"", false, "response/no_banner"),
        (b"", true, "response/closed_early"),
    ] {
        let p = raw(true, reply, close).await;
        assert_eq!(say(&check(&spec(Protocol::Ssh, p), Family::V4).await), want);
    }
    let r = check(&spec(Protocol::Ssh, closed_port().await), Family::V4).await;
    assert_eq!(say(&r), "connect/refused");
}

#[tokio::test]
async fn ntp_and_stun_validate_the_transaction() {
    let ntp = udp(|q, _| {
        let mut r = vec![0u8; 48];
        (r[0], r[1]) = (0x24, 1);
        r[24..32].copy_from_slice(&q[40..48]);
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap();
        // A server clock 5 s ahead.
        let s = (now.as_secs() + 2_208_988_805) as u32;
        let f = (f64::from(now.subsec_nanos()) / 1e9 * 4_294_967_296.0) as u32;
        for at in [32, 40] {
            r[at..at + 4].copy_from_slice(&s.to_be_bytes());
            r[at + 4..at + 8].copy_from_slice(&f.to_be_bytes());
        }
        Some(r)
    })
    .await;
    let r = check(&spec(Protocol::Ntp, ntp), Family::V4).await;
    assert_eq!(say(&r), "ok", "{r:?}");
    let off = fact(&r, "clock_offset").unwrap();
    assert!((4900.0..5100.0).contains(&off), "{off}");

    let stun = udp(|q, _| {
        let mut r = vec![1, 1, 0, 12];
        r.extend_from_slice(&q[4..20]);
        r.extend_from_slice(&[0, 0x20, 0, 8, 0, 1, 0, 0]);
        // 203.0.113.9 masked with the cookie.
        r.extend([203 ^ 0x21, 0x12, 113 ^ 0xa4, 9 ^ 0x42]);
        Some(r)
    })
    .await;
    let r = check(&spec(Protocol::Stun, stun), Family::V4).await;
    assert_eq!(say(&r), "ok", "{r:?}");
    let d = r.detail.clone().unwrap();
    assert!(d.contains("203.0.x.x") && !d.contains("113"), "{d}");
    assert_eq!(fact(&r, "nat"), Some(1.0));

    // An echo service is neither, and a closed port says so.
    let echo = udp(|b, _| Some(b.to_vec())).await;
    for p in [Protocol::Ntp, Protocol::Stun] {
        assert_eq!(
            check(&spec(p, echo), Family::V4).await.outcome,
            CheckOutcome::Failed
        );
        let r = check(&spec(p, closed_port().await), Family::V4).await;
        assert_eq!(say(&r), "response/refused", "{p:?} {r:?}");
    }
}

#[tokio::test]
async fn udp_counts_lost_replies() {
    let half = udp(|b, n| (n % 2 == 1).then(|| b.to_vec())).await;
    let mut s = spec(Protocol::Udp, half);
    s.options.samples = Some(10);
    s.options.spacing_ms = Some(50);
    let r = check(&s, Family::V4).await;
    assert_eq!(
        (say(&r).as_str(), r.sent, r.received),
        ("ok", Some(10), Some(5))
    );
    assert_eq!(fact(&r, "lost_in_a_row"), Some(1.0));
    // A custom request with an expected reply.
    let game = udp(|b, _| Some([b"\xff\xffstatus:", b].concat())).await;
    s.port = Some(game);
    s.options.send = Some(r"\xff\xffinfo".into());
    s.expect = Some("status:".into());
    assert_eq!(say(&check(&s, Family::V4).await), "ok");
    s.expect = Some("players".into());
    assert_eq!(
        say(&check(&s, Family::V4).await),
        "response/unexpected_reply"
    );
}

#[tokio::test]
async fn tcp_can_require_an_answer() {
    let p = raw(false, b"+PONG\r\n", false).await;
    let mut s = spec(Protocol::Tcp, p);
    assert_eq!(say(&check(&s, Family::V4).await), "ok");
    s.options.send = Some(r"PING\r\n".into());
    s.expect = Some("+PONG".into());
    let r = check(&s, Family::V4).await;
    assert_eq!((say(&r).as_str(), r.stage), ("ok", "response"));
    s.expect = Some("+OK".into());
    assert_eq!(
        say(&check(&s, Family::V4).await),
        "response/unexpected_reply"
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
        if matches!(
            p,
            Protocol::Udp | Protocol::Ntp | Protocol::Stun | Protocol::Quic
        ) {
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
