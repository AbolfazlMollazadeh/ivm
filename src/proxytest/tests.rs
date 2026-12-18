//! Controlled interoperability tests: IVM's tester (shoes client worker or
//! IVM's own QUIC clients) against independent `shoes` servers on loopback,
//! reaching a local HTTPS destination that echoes the per-test nonce.
//! Synthetic credentials only. Skipped (with a message) when the pinned
//! engine is not available: set IVM_SHOES to its path.

use super::*;
use crate::subs::parse::parse_uri;
use std::sync::atomic::{AtomicUsize, Ordering};

const UUID: &str = "b831381d-6324-4d53-ad4f-8cda48b30811";

fn engine() -> Option<PathBuf> {
    std::env::var_os("IVM_SHOES")
        .map(PathBuf::from)
        .filter(|p| p.is_file())
}

struct Lab {
    _dir: tempfile::TempDir,
    cert: PathBuf,
    key: PathBuf,
    roots: Arc<rustls::RootCertStore>,
    server_cfg: Arc<rustls::ServerConfig>,
}

fn lab() -> Lab {
    let dir = tempfile::tempdir().unwrap();
    let cert = dir.path().join("s.pem");
    let key = dir.path().join("s.key");
    let l = crate::tls::generate_lab(dir.path(), "127.0.0.1", &cert, &key).unwrap();
    let mut roots = rustls::RootCertStore::empty();
    for c in rustls_pemfile::certs(&mut std::fs::read(&l.ca_cert).unwrap().as_slice()) {
        roots.add(c.unwrap()).unwrap();
    }
    let chain: Vec<_> = rustls_pemfile::certs(&mut std::fs::read(&cert).unwrap().as_slice())
        .collect::<Result<_, _>>()
        .unwrap();
    let k = rustls_pemfile::private_key(&mut std::fs::read(&key).unwrap().as_slice())
        .unwrap()
        .unwrap();
    let server_cfg = rustls::ServerConfig::builder_with_provider(crate::tls::provider())
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_no_client_auth()
        .with_single_cert(chain, k)
        .unwrap();
    Lab {
        _dir: dir,
        cert,
        key,
        roots: Arc::new(roots),
        server_cfg: Arc::new(server_cfg),
    }
}

/// HTTPS destination that echoes the `ivm-test` nonce and counts requests.
async fn destination(lab: &Lab) -> (u16, Arc<AtomicUsize>) {
    let acceptor = tokio_rustls::TlsAcceptor::from(lab.server_cfg.clone());
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = l.local_addr().unwrap().port();
    let hits = Arc::new(AtomicUsize::new(0));
    let h = hits.clone();
    tokio::spawn(async move {
        loop {
            let Ok((tcp, _)) = l.accept().await else {
                return;
            };
            let a = acceptor.clone();
            let h = h.clone();
            tokio::spawn(async move {
                let Ok(mut s) = a.accept(tcp).await else {
                    return;
                };
                let mut buf = vec![0u8; 4096];
                let n = s.read(&mut buf).await.unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]).to_string();
                let nonce = req
                    .split("ivm-test=")
                    .nth(1)
                    .and_then(|r| r.split([' ', '&']).next())
                    .unwrap_or("")
                    .to_string();
                h.fetch_add(1, Ordering::SeqCst);
                let body = format!("ivm-ok {nonce}");
                let _ = s.write_all(format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).as_bytes()).await;
                let _ = s.shutdown().await;
            });
        }
    });
    (port, hits)
}

fn free_port() -> u16 {
    std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}
fn free_udp() -> u16 {
    std::net::UdpSocket::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

struct Server(
    #[allow(dead_code)] tokio::process::Child,
    #[allow(dead_code)] tempfile::TempDir,
);

async fn shoes_server(engine: &Path, cfg: serde_json::Value, wait_tcp: Option<u16>) -> Server {
    let dir = tempfile::tempdir().unwrap();
    let f = dir.path().join("server.json");
    std::fs::write(&f, cfg.to_string()).unwrap();
    let child = tokio::process::Command::new(engine)
        .args(["--no-reload", "-t", "1"])
        .arg(&f)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .unwrap();
    for _ in 0..100 {
        match wait_tcp {
            Some(p)
                if tokio::net::TcpStream::connect(("127.0.0.1", p))
                    .await
                    .is_ok() =>
            {
                break;
            }
            None => {
                tokio::time::sleep(Duration::from_millis(400)).await;
                break;
            }
            _ => tokio::time::sleep(Duration::from_millis(30)).await,
        }
    }
    Server(child, dir)
}

use std::path::Path;

fn env(lab: &Lab, engine: Option<PathBuf>) -> Env {
    Env {
        engine,
        allow_private: vec!["127.0.0.0/8".parse().unwrap()],
        dest_roots: Some(lab.roots.clone()),
        proxy_roots: Some(lab.roots.clone()),
        deadline: Duration::from_secs(20),
    }
}

fn dest(port: u16) -> Destination {
    Destination::parse(
        &format!("https://127.0.0.1:{port}/probe"),
        200,
        Some("ivm-ok".into()),
        true,
    )
    .unwrap()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn all_supported_families_verify_end_to_end_and_fail_closed() {
    let Some(eng) = engine() else {
        eprintln!("skipped: set IVM_SHOES to the pinned shoes binary");
        return;
    };
    let lab = lab();
    let (dport, hits) = destination(&lab).await;
    let e = env(&lab, Some(eng.clone()));
    let d = dest(dport);
    let (cert, key) = (
        lab.cert.display().to_string(),
        lab.key.display().to_string(),
    );
    let tls = |inner: serde_json::Value| serde_json::json!({"type": "tls", "default_tls_target": {"cert": cert, "key": key, "protocol": inner}});

    let p: Vec<u16> = (0..9).map(|_| free_port()).collect();
    let (uh, ut) = (free_udp(), free_udp());
    let servers = serde_json::json!([
        {"address": format!("127.0.0.1:{}", p[0]), "protocol": tls(serde_json::json!({"type": "vless", "user_id": UUID}))},
        {"address": format!("127.0.0.1:{}", p[1]), "protocol": {"type": "vmess", "cipher": "aes-128-gcm", "user_id": UUID}},
        {"address": format!("127.0.0.1:{}", p[2]), "protocol": {"type": "websocket", "targets": [{"matching_path": "/ws", "protocol": {"type": "vmess", "cipher": "chacha20-poly1305", "user_id": UUID}}]}},
        {"address": format!("127.0.0.1:{}", p[3]), "protocol": tls(serde_json::json!({"type": "trojan", "password": "tr-pass"}))},
        {"address": format!("127.0.0.1:{}", p[4]), "protocol": {"type": "shadowsocks", "cipher": "aes-256-gcm", "password": "ss-pass"}},
        {"address": format!("127.0.0.1:{}", p[5]), "protocol": {"type": "socks", "username": "u", "password": "sp"}},
        {"address": format!("127.0.0.1:{}", p[6]), "protocol": {"type": "http", "username": "u", "password": "hp"}},
        {"address": format!("127.0.0.1:{uh}"), "transport": "quic", "quic_settings": {"cert": cert, "key": key, "alpn_protocols": ["h3"]}, "protocol": {"type": "hysteria2", "password": "hy-pass"}},
        {"address": format!("127.0.0.1:{ut}"), "transport": "quic", "quic_settings": {"cert": cert, "key": key, "alpn_protocols": ["h3"]}, "protocol": {"type": "tuic", "uuid": UUID, "password": "tu-pass"}},
    ]);
    let _srv = shoes_server(&eng, servers, Some(p[0])).await;
    tokio::time::sleep(Duration::from_millis(500)).await;

    let vmess_ws = base64::Engine::encode(&base64::engine::general_purpose::STANDARD, serde_json::json!({"add": "127.0.0.1", "port": p[2], "id": UUID, "aid": "0", "net": "ws", "path": "/ws", "scy": "chacha20-poly1305"}).to_string());
    let vmess_tcp = base64::Engine::encode(
        &base64::engine::general_purpose::STANDARD,
        serde_json::json!({"add": "127.0.0.1", "port": p[1], "id": UUID, "aid": "0", "net": "tcp"})
            .to_string(),
    );
    let ss_user = base64::Engine::encode(
        &base64::engine::general_purpose::URL_SAFE_NO_PAD,
        "aes-256-gcm:ss-pass",
    );
    let good = [
        format!(
            "vless://{UUID}@127.0.0.1:{}?security=tls&sni=127.0.0.1&allowInsecure=1",
            p[0]
        ),
        format!("vmess://{vmess_tcp}"),
        format!("vmess://{vmess_ws}"),
        format!(
            "trojan://tr-pass@127.0.0.1:{}?sni=127.0.0.1&allowInsecure=1",
            p[3]
        ),
        format!("ss://{ss_user}@127.0.0.1:{}", p[4]),
        format!("socks5://u:sp@127.0.0.1:{}", p[5]),
        format!("http://u:hp@127.0.0.1:{}", p[6]),
        format!("hy2://hy-pass@127.0.0.1:{uh}?sni=127.0.0.1"),
        format!("tuic://{UUID}:tu-pass@127.0.0.1:{ut}?sni=127.0.0.1&alpn=h3"),
    ];
    let mut seen_families = std::collections::BTreeSet::new();
    for uri in &good {
        let c = parse_uri(uri).unwrap();
        let before = hits.load(Ordering::SeqCst);
        let r = run(&c, &d, &e).await;
        assert_eq!(r.outcome, Outcome::Verified, "{}: {r:?}", c.label());
        assert_eq!(r.bound.as_deref(), Some("nonce echoed by the destination"));
        assert_eq!(hits.load(Ordering::SeqCst), before + 1, "{}", c.label());
        assert!(r.timings.resolve_ms.is_some() && r.timings.connect_ms.is_some());
        // Configs that disable verification are flagged; QUIC ones verified
        // the lab CA for real.
        assert_eq!(
            r.cert_unverified,
            uri.contains("allowInsecure=1"),
            "{}",
            c.label()
        );
        if c.family == Family::Hysteria2 {
            assert!(
                r.timings.handshake_ms.is_some(),
                "status 233 is handshake evidence"
            );
        }
        seen_families.insert(c.family);
    }
    assert_eq!(
        seen_families.len(),
        8,
        "every family except WireGuard verified"
    );

    // Broken tunnels fail closed: wrong credentials never reach the
    // destination over the normal route, although it is directly reachable.
    let before = hits.load(Ordering::SeqCst);
    for (uri, want) in [
        (
            format!(
                "trojan://wrong@127.0.0.1:{}?sni=127.0.0.1&allowInsecure=1",
                p[3]
            ),
            Outcome::HandshakeFailed,
        ),
        (
            format!(
                "ss://{}@127.0.0.1:{}",
                base64::Engine::encode(
                    &base64::engine::general_purpose::URL_SAFE_NO_PAD,
                    "aes-256-gcm:wrong"
                ),
                p[4]
            ),
            Outcome::HandshakeFailed,
        ),
        (
            format!("socks5://u:wrong@127.0.0.1:{}", p[5]),
            Outcome::HandshakeFailed,
        ),
        (
            format!("hy2://wrong@127.0.0.1:{uh}?sni=127.0.0.1"),
            Outcome::HandshakeFailed,
        ),
        (
            format!("tuic://{UUID}:wrong@127.0.0.1:{ut}?sni=127.0.0.1&alpn=h3"),
            Outcome::HandshakeFailed,
        ),
        (
            format!(
                "vless://{UUID}@127.0.0.1:{}?security=tls&sni=127.0.0.1&allowInsecure=1",
                p[8]
            ),
            Outcome::TransportFailed,
        ),
    ] {
        let c = parse_uri(&uri).unwrap();
        let r = run(&c, &d, &e).await;
        assert_ne!(r.outcome, Outcome::Verified, "{}", c.label());
        assert!(
            matches!(
                r.outcome,
                Outcome::HandshakeFailed | Outcome::TrafficFailed | Outcome::TransportFailed
            ),
            "{}: {r:?}",
            c.label()
        );
        if want == Outcome::TransportFailed {
            assert_eq!(r.outcome, want, "{}: {r:?}", c.label());
        }
    }
    assert_eq!(
        hits.load(Ordering::SeqCst),
        before,
        "a broken tunnel reached the destination"
    );

    // Hysteria2 certificate checking is never downgraded: without the lab CA
    // the QUIC TLS handshake fails.
    let mut strict = e.clone();
    strict.proxy_roots = None;
    let r = run(&parse_uri(&good[7]).unwrap(), &d, &strict).await;
    assert_eq!(r.outcome, Outcome::HandshakeFailed, "{r:?}");

    // Wrong expected marker: traffic flows but is not accepted.
    let mut bad = d.clone();
    bad.marker = Some("not-there".into());
    let r = run(&parse_uri(&good[4]).unwrap(), &bad, &e).await;
    assert_eq!(r.outcome, Outcome::TrafficFailed);

    // No worker or temporary directory is left behind.
    assert_eq!(shoes::reap_orphans(), 0);
}

#[tokio::test]
async fn policy_and_unsupported_results_are_explicit() {
    let lab = lab();
    let d = dest(443);
    let mut e = env(&lab, None);
    e.allow_private.clear();
    let c = parse_uri("hy2://p@127.0.0.1:443?sni=x.example.com").unwrap();
    let r = run(&c, &d, &e).await;
    assert_eq!((r.outcome, r.stage), (Outcome::ResolveFailed, 2));
    assert!(r.reason.contains("policy"));
    let c = parse_uri("hy2://p@169.254.169.254:443?sni=x.example.com").unwrap();
    e.allow_private = vec!["0.0.0.0/0".parse().unwrap()];
    assert_eq!(
        run(&c, &d, &e).await.outcome,
        Outcome::ResolveFailed,
        "metadata is always refused"
    );
    for uri in [
        "wireguard://a@w.example.com:51820?publickey=b&address=10.0.0.2/32".to_string(),
        format!("vless://{UUID}@v.example.com:443?type=grpc&security=tls"),
        "hy2://a@h.example.com:443?obfs=salamander&obfs-password=x".to_string(),
        "ss://Y2hhY2hhMjAtaWV0Zjpwdw@s.example.com:1".to_string(),
        "trojan://p@t.example.com:443".to_string(), // no engine configured
    ] {
        let r = run(&parse_uri(&uri).unwrap(), &d, &e).await;
        assert_eq!(r.outcome, Outcome::Unsupported, "{uri}: {r:?}");
        assert!(!r.reason.is_empty());
    }
}

#[test]
fn worker_config_has_no_direct_route_and_pins_the_address() {
    let c = parse_uri(&format!(
        "vless://{UUID}@v.example.com:443?security=tls&sni=v.example.com&flow=xtls-rprx-vision"
    ))
    .unwrap();
    let v = shoes::worker_config(&c, "203.0.113.9:443".parse().unwrap(), 4000).unwrap();
    let s = v.to_string();
    assert!(!s.contains("direct"), "{s}");
    assert!(s.contains("\"address\":\"203.0.113.9:443\""));
    assert!(
        s.contains("\"sni_hostname\":\"v.example.com\"")
            && s.contains("\"vision\":true")
            && s.contains("\"verify\":true")
    );
    assert_eq!(v[0]["address"], "127.0.0.1:4000");
    let mut b = Vec::new();
    quic::varint(0x401, &mut b);
    assert_eq!(b, [0x44, 0x01]);
}
