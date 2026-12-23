use super::*;
use std::sync::Arc;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

fn spec(protocol: Protocol, host: &str, port: Option<u16>) -> TargetSpec {
    TargetSpec {
        protocol,
        host: host.into(),
        port,
        path: None,
        expect: None,
        timeout: Duration::from_secs(3),
        options: Options::default(),
    }
}

async fn http_server(response: &'static str) -> u16 {
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = l.local_addr().unwrap().port();
    tokio::spawn(async move {
        while let Ok((mut s, _)) = l.accept().await {
            tokio::spawn(async move {
                let mut b = [0u8; 1024];
                let _ = s.read(&mut b).await;
                let _ = s.write_all(response.as_bytes()).await;
            });
        }
    });
    port
}

#[test]
fn loss_and_jitter_definitions() {
    assert_eq!(loss_pct(0, 0), None);
    assert_eq!(loss_pct(100, 88), Some(12.0));
    assert_eq!(loss_pct(5, 5), Some(0.0));
    assert_eq!(jitter(&[10.0]), None);
    assert_eq!(jitter(&[10.0, 12.0, 11.0]), Some(1.5));
}

#[test]
fn forbidden_destinations() {
    assert!(forbidden(&"169.254.169.254".parse().unwrap()));
    assert!(forbidden(&"fe80::1".parse().unwrap()));
    assert!(forbidden(&"0.0.0.0".parse().unwrap()));
    for hidden in [
        "::ffff:169.254.169.254",
        "::169.254.169.254",
        "64:ff9b::a9fe:a9fe",
        "::ffff:0.0.0.0",
        "fd00:ec2::254",
        "100.100.100.200",
        "192.0.0.192",
        "::",
        "ff02::1",
    ] {
        assert!(forbidden(&hidden.parse().unwrap()), "{hidden}");
    }
    for fine in ["::1", "::ffff:10.0.0.1", "64:ff9b::808:808", "2001:db8::1"] {
        assert!(!forbidden(&fine.parse().unwrap()), "{fine}");
    }
    assert!(!forbidden(&"10.0.0.1".parse().unwrap()));
    assert!(!forbidden(&"127.0.0.1".parse().unwrap()));
    assert_eq!(
        system_resolver("# c\nsearch x\nnameserver 192.0.2.53\nnameserver 192.0.2.54\n"),
        "192.0.2.53".parse().ok()
    );
}

#[tokio::test]
async fn tcp_ok_refused_and_family() {
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = l.local_addr().unwrap().port();
    let ok = check(&spec(Protocol::Tcp, "127.0.0.1", Some(port)), Family::V4).await;
    assert_eq!(ok.outcome, CheckOutcome::Ok, "{ok:?}");
    assert!(ok.latency_ms.is_some());
    drop(l);
    let refused = check(&spec(Protocol::Tcp, "127.0.0.1", Some(port)), Family::V4).await;
    assert_eq!(
        (refused.outcome, refused.reason),
        (CheckOutcome::Failed, Some("refused"))
    );
    // An IPv4 literal has no IPv6 address: unknown, not a failure.
    let fam = check(&spec(Protocol::Tcp, "127.0.0.1", Some(port)), Family::V6).await;
    assert_eq!(
        (fam.outcome, fam.reason),
        (CheckOutcome::Unknown, Some("family_unavailable"))
    );
    let meta = check(
        &spec(Protocol::Tcp, "169.254.169.254", Some(80)),
        Family::V4,
    )
    .await;
    assert_eq!(meta.reason, Some("forbidden_destination"));
}

#[tokio::test]
async fn dns_failure_is_distinct_from_refusal() {
    let r = check(
        &spec(Protocol::Tcp, "ivm-nonexistent.invalid", Some(80)),
        Family::V4,
    )
    .await;
    assert_eq!(r.outcome, CheckOutcome::Failed);
    assert!(
        matches!(r.reason, Some("dns_failure" | "dns_timeout")),
        "{r:?}"
    );
    assert_eq!(r.stage, "resolve");
}

#[tokio::test]
async fn http_status_marker_and_application_errors() {
    let port = http_server("HTTP/1.1 200 OK\r\nContent-Length: 13\r\n\r\nhello IVM ok!").await;
    let mut s = spec(Protocol::Http, "127.0.0.1", Some(port));
    let ok = check(&s, Family::V4).await;
    assert_eq!(ok.outcome, CheckOutcome::Ok, "{ok:?}");
    assert_eq!(ok.detail.as_deref(), Some("HTTP 200, HTTP/1.1"));
    s.expect = Some("2xx|IVM".into());
    assert_eq!(check(&s, Family::V4).await.outcome, CheckOutcome::Ok);
    s.expect = Some("2xx|absent-marker".into());
    assert_eq!(check(&s, Family::V4).await.reason, Some("marker_missing"));
    let p500 = http_server("HTTP/1.1 503 Service Unavailable\r\nContent-Length: 0\r\n\r\n").await;
    let r = check(&spec(Protocol::Http, "127.0.0.1", Some(p500)), Family::V4).await;
    // An unexpected status is an observed application result, after the
    // connection stage succeeded.
    assert_eq!(
        (r.outcome, r.stage, r.reason),
        (CheckOutcome::Failed, "response", Some("unexpected_status"))
    );
    assert_eq!(r.detail.as_deref(), Some("HTTP 503, HTTP/1.1"));
    let garbage = http_server("not http at all").await;
    assert_eq!(
        check(
            &spec(Protocol::Http, "127.0.0.1", Some(garbage)),
            Family::V4
        )
        .await
        .reason,
        Some("malformed_response")
    );
}

async fn tls_server(cert: &std::path::Path, key: &std::path::Path) -> u16 {
    let (chain, k) = crate::tls::load_pem(cert, key).unwrap();
    let cfg = rustls::ServerConfig::builder_with_provider(crate::tls::provider())
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_no_client_auth()
        .with_single_cert(chain, k)
        .unwrap();
    let acc = tokio_rustls::TlsAcceptor::from(Arc::new(cfg));
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = l.local_addr().unwrap().port();
    tokio::spawn(async move {
        while let Ok((s, _)) = l.accept().await {
            let acc = acc.clone();
            tokio::spawn(async move {
                if let Ok(mut t) = acc.accept(s).await {
                    let mut b = [0u8; 1024];
                    let _ = t.read(&mut b).await;
                    let _ = t
                        .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok")
                        .await;
                    let _ = t.shutdown().await;
                }
            });
        }
    });
    port
}

fn roots(ca: &std::path::Path) -> rustls::RootCertStore {
    let pem = std::fs::read(ca).unwrap();
    let mut r = rustls::RootCertStore::empty();
    for c in crate::pem::certs(&mut pem.as_slice()) {
        r.add(c.unwrap()).unwrap();
    }
    r
}

#[tokio::test]
async fn https_trust_name_and_success_are_distinct() {
    let dir = tempfile::tempdir().unwrap();
    let (c, k) = (dir.path().join("s.pem"), dir.path().join("s.key"));
    crate::tls::generate_lab(dir.path(), "127.0.0.1", &c, &k).unwrap();
    let port = tls_server(&c, &k).await;
    let s = spec(Protocol::Https, "127.0.0.1", Some(port));
    // System trust store does not know the lab CA: untrusted, at the TLS stage.
    let untrusted = check(&s, Family::V4).await;
    assert_eq!(
        (untrusted.outcome, untrusted.stage),
        (CheckOutcome::Failed, "tls"),
        "{untrusted:?}"
    );
    assert_eq!(untrusted.reason, Some("cert_untrusted"));
    // Trusted CA: success, with certificate expiry reported.
    let ok = check_with_roots(&s, Family::V4, Some(roots(&dir.path().join("lab-ca.pem")))).await;
    assert_eq!(ok.outcome, CheckOutcome::Ok, "{ok:?}");
    assert!(ok.detail.as_deref().unwrap().contains("cert expires"));
    // Certificate for another name: name mismatch.
    let other = tempfile::tempdir().unwrap();
    let (c2, k2) = (other.path().join("s.pem"), other.path().join("s.key"));
    crate::tls::generate_lab(other.path(), "monitor.example.com", &c2, &k2).unwrap();
    let p2 = tls_server(&c2, &k2).await;
    let mm = check_with_roots(
        &spec(Protocol::Https, "127.0.0.1", Some(p2)),
        Family::V4,
        Some(roots(&other.path().join("lab-ca.pem"))),
    )
    .await;
    assert_eq!(mm.reason, Some("cert_name_mismatch"), "{mm:?}");
}

/// Independent hand-built replies (with a compression pointer, as real
/// servers send), not produced by IVM's codec.
async fn dns_server(answer: Option<&'static str>, rcode: u8) -> u16 {
    let sock = tokio::net::UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let port = sock.local_addr().unwrap().port();
    tokio::spawn(async move {
        let mut buf = [0u8; 1500];
        while let Ok((n, from)) = sock.recv_from(&mut buf).await {
            let mut r = buf[..n].to_vec();
            r[2] |= 0x80; // QR
            r[3] = 0x80 | rcode; // RA + rcode
            if let Some(a) = answer {
                r[7] = 1;
                let ip: std::net::Ipv4Addr = a.parse().unwrap();
                r.extend_from_slice(&[0xc0, 12, 0, 1, 0, 1, 0, 0, 0, 60, 0, 4]);
                r.extend_from_slice(&ip.octets());
            }
            let _ = sock.send_to(&r, from).await;
        }
    });
    port
}

#[tokio::test]
async fn dns_answers_rcodes_and_silence() {
    let p = dns_server(Some("192.0.2.7"), 0).await;
    let mut s = spec(Protocol::Dns, "probe.example.@127.0.0.1", Some(p));
    let ok = check(&s, Family::V4).await;
    assert_eq!(ok.outcome, CheckOutcome::Ok, "{ok:?}");
    assert!(ok.detail.as_deref().unwrap().contains("resolver 127.0.0.1"));
    s.expect = Some("192.0.2.8".into());
    assert_eq!(
        check(&s, Family::V4).await.reason,
        Some("unexpected_answer")
    );
    let nx = dns_server(None, 3).await;
    assert_eq!(
        check(
            &spec(Protocol::Dns, "x.example.@127.0.0.1", Some(nx)),
            Family::V4
        )
        .await
        .reason,
        Some("nxdomain")
    );
    let empty = dns_server(None, 0).await;
    assert_eq!(
        check(
            &spec(Protocol::Dns, "x.example.@127.0.0.1", Some(empty)),
            Family::V4
        )
        .await
        .reason,
        Some("no_answer")
    );
    // Nobody answers: "no response" is different from "no answer".
    let silent = tokio::net::UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let sp = silent.local_addr().unwrap().port();
    let mut q = spec(Protocol::Dns, "x.example.@127.0.0.1", Some(sp));
    q.timeout = Duration::from_millis(300);
    assert_eq!(check(&q, Family::V4).await.reason, Some("no_response"));
}

#[tokio::test]
async fn icmp_reports_missing_permission_instead_of_failing() {
    let r = check(&spec(Protocol::Icmp, "127.0.0.1", None), Family::V4).await;
    match r.outcome {
        // Host allows unprivileged ICMP (e.g. CI runners): real replies.
        CheckOutcome::Ok => {
            assert_eq!(r.sent, Some(u32::from(SAMPLES)));
            assert!(r.received.unwrap() > 0 && r.rtt_avg_ms.is_some());
        }
        // ping_group_range excludes us: explained unknown, never a failure.
        CheckOutcome::Unknown => {
            assert!(
                matches!(
                    r.reason,
                    Some("icmp_not_permitted" | "icmp_socket_unavailable")
                ),
                "{r:?}"
            )
        }
        CheckOutcome::Failed => {
            panic!("loopback ICMP must not be reported as a target failure: {r:?}")
        }
    }
}

#[tokio::test]
async fn udp_needs_a_validated_reply() {
    // Echo service: replies with the request (nonce included).
    let echo = tokio::net::UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let echo_port = echo.local_addr().unwrap().port();
    tokio::spawn(async move {
        let mut b = [0u8; 512];
        while let Ok((n, a)) = echo.recv_from(&mut b).await {
            let _ = echo.send_to(&b[..n], a).await;
        }
    });
    // Replies, but without the nonce.
    let liar = tokio::net::UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let liar_port = liar.local_addr().unwrap().port();
    tokio::spawn(async move {
        let mut b = [0u8; 512];
        while let Ok((_, a)) = liar.recv_from(&mut b).await {
            let _ = liar.send_to(b"OK", a).await;
        }
    });
    // Silent: bound, never answers.
    let silent = tokio::net::UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let silent_port = silent.local_addr().unwrap().port();
    let mut s = spec(Protocol::Udp, "127.0.0.1", Some(echo_port));
    s.timeout = Duration::from_millis(600);
    assert_eq!(check(&s, Family::V4).await.outcome, CheckOutcome::Ok);
    s.port = Some(liar_port);
    let r = check(&s, Family::V4).await;
    assert_eq!(
        (r.outcome, r.reason),
        (CheckOutcome::Failed, Some("unexpected_reply"))
    );
    s.port = Some(silent_port);
    let r = check(&s, Family::V4).await;
    assert_eq!(r.outcome, CheckOutcome::Failed);
    assert!(matches!(r.reason, Some("no_reply" | "refused")));
    drop(silent);
    s.port = None;
    assert_eq!(check(&s, Family::V4).await.reason, Some("port_missing"));
}

#[tokio::test]
async fn udp_dns_mode_needs_a_dns_answer_to_our_query() {
    // A DNS server: answers with the query id, QR set, NXDOMAIN, no records.
    let srv = tokio::net::UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let port = srv.local_addr().unwrap().port();
    tokio::spawn(async move {
        let mut b = [0u8; 512];
        while let Ok((n, a)) = srv.recv_from(&mut b).await {
            let mut r = b[..n].to_vec();
            r[2] |= 0x80;
            r[3] = (r[3] & 0xf0) | 3;
            let _ = srv.send_to(&r, a).await;
        }
    });
    // Answers as DNS but with another id.
    let wrong = tokio::net::UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let wrong_port = wrong.local_addr().unwrap().port();
    tokio::spawn(async move {
        let mut b = [0u8; 512];
        while let Ok((n, a)) = wrong.recv_from(&mut b).await {
            let mut r = b[..n].to_vec();
            r[0] ^= 0xff;
            r[2] |= 0x80;
            let _ = wrong.send_to(&r, a).await;
        }
    });
    // An echo service is not a DNS server: the echoed query is not an answer.
    let echo = tokio::net::UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let echo_port = echo.local_addr().unwrap().port();
    tokio::spawn(async move {
        let mut b = [0u8; 512];
        while let Ok((n, a)) = echo.recv_from(&mut b).await {
            let _ = echo.send_to(&b[..n], a).await;
        }
    });
    let mut s = spec(Protocol::Udp, "127.0.0.1", Some(port));
    s.expect = Some(crate::probes::UDP_DNS.into());
    s.timeout = Duration::from_millis(600);
    assert_eq!(check(&s, Family::V4).await.outcome, CheckOutcome::Ok);
    for p in [wrong_port, echo_port] {
        s.port = Some(p);
        let r = check(&s, Family::V4).await;
        assert_eq!(
            (r.outcome, r.reason),
            (CheckOutcome::Failed, Some("unexpected_reply")),
            "port {p}"
        );
    }
}
