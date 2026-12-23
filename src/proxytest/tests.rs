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

/// The orphan check counts and stops every worker of this process, so tests
/// that start workers take turns.
static WORKERS: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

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
    for c in crate::pem::certs(&mut std::fs::read(&l.ca_cert).unwrap().as_slice()) {
        roots.add(c.unwrap()).unwrap();
    }
    let chain: Vec<_> = crate::pem::certs(&mut std::fs::read(&cert).unwrap().as_slice())
        .collect::<Result<_, _>>()
        .unwrap();
    let k = crate::pem::private_key(&mut std::fs::read(&key).unwrap().as_slice())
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
        load: None,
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
    let _turn = WORKERS.lock().await;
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

/// WireGuard (F07): IVM's tester against a WireGuard responder on loopback.
/// The responder is built from the same libraries (boringtun + smoltcp), so
/// this proves the tunnel, handshake and in-tunnel HTTPS path end to end but
/// is NOT independent interoperability; the CI job `wireguard-kernel` covers
/// a Linux kernel peer.
mod wireguard {
    use super::*;
    use crate::proxytest::wg::{Endpoint, pump};
    use base64::Engine as _;
    use boringtun::noise::Tunn;
    use boringtun::x25519::{PublicKey, StaticSecret};
    use smoltcp::socket::tcp;
    use smoltcp::wire::{IpAddress, IpCidr};

    pub(super) fn b64(k: &[u8; 32]) -> String {
        let s = base64::engine::general_purpose::STANDARD.encode(k);
        s.replace('+', "%2B")
            .replace('/', "%2F")
            .replace('=', "%3D")
    }

    pub(super) fn lab_for(host: &str) -> Lab {
        let dir = tempfile::tempdir().unwrap();
        let cert = dir.path().join("s.pem");
        let key = dir.path().join("s.key");
        let l = crate::tls::generate_lab(dir.path(), host, &cert, &key).unwrap();
        let mut roots = rustls::RootCertStore::empty();
        for c in crate::pem::certs(&mut std::fs::read(&l.ca_cert).unwrap().as_slice()) {
            roots.add(c.unwrap()).unwrap();
        }
        let chain: Vec<_> = crate::pem::certs(&mut std::fs::read(&cert).unwrap().as_slice())
            .collect::<Result<_, _>>()
            .unwrap();
        let k = crate::pem::private_key(&mut std::fs::read(&key).unwrap().as_slice())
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

    /// Responder: accepts one in-tunnel TCP connection on 192.0.2.1:443 and
    /// relays it to the local HTTPS destination.
    pub(super) async fn responder(
        server: [u8; 32],
        client_pub: [u8; 32],
        psk: Option<[u8; 32]>,
        dest_port: u16,
    ) -> u16 {
        let udp = tokio::net::UdpSocket::bind("127.0.0.1:0").await.unwrap();
        let port = udp.local_addr().unwrap().port();
        let tunn = Tunn::new(
            StaticSecret::from(server),
            PublicKey::from(client_pub),
            psk,
            None,
            7,
            None,
        );
        let addr = IpCidr::new(IpAddress::v4(192, 0, 2, 1), 32);
        tokio::spawn(async move {
            let mut ep = Endpoint::new(udp, None, tunn, &[addr], 1420);
            let mut s = tcp::Socket::new(
                tcp::SocketBuffer::new(vec![0; 65536]),
                tcp::SocketBuffer::new(vec![0; 65536]),
            );
            s.listen(443).unwrap();
            let h = ep.sockets.add(s);
            let local = tokio::net::TcpStream::connect(("127.0.0.1", dest_port))
                .await
                .unwrap();
            pump(
                &mut ep,
                h,
                local,
                std::time::Instant::now() + Duration::from_secs(15),
            )
            .await;
        });
        port
    }

    pub(super) fn keys(n: u8) -> ([u8; 32], [u8; 32]) {
        let s = StaticSecret::from([n; 32]);
        (s.to_bytes(), PublicKey::from(&s).to_bytes())
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn wireguard_verifies_through_the_tunnel_and_fails_closed() {
        let lab = lab_for("192.0.2.1");
        let (dport, hits) = destination(&lab).await;
        let e = env(&lab, None);
        let d = Destination::parse("https://192.0.2.1/probe", 200, Some("ivm-ok".into()), true)
            .unwrap();
        let (cpriv, cpub) = keys(3);
        let (spriv, spub) = keys(5);
        let psk = [9u8; 32];

        // Correct keys and pre-shared key: verified, nonce bound.
        let port = responder(spriv, cpub, Some(psk), dport).await;
        let uri = format!(
            "wireguard://{}@127.0.0.1:{port}?publickey={}&presharedkey={}&address=10.7.0.2/32&mtu=1380",
            b64(&cpriv),
            b64(&spub),
            b64(&psk)
        );
        let c = parse_uri(&uri).unwrap();
        assert!(supported(&c, &e).is_ok());
        let r = run(&c, &d, &e).await;
        assert_eq!(r.outcome, Outcome::Verified, "{r:?}");
        assert_eq!(r.stage, 5);
        assert!(r.bound.is_some() && r.timings.handshake_ms.is_some());
        assert_eq!(r.engine, "ivm-wireguard (boringtun + smoltcp)");
        assert_eq!(hits.load(Ordering::SeqCst), 1);

        // Wrong peer public key: no authenticated response, nothing reaches the destination.
        let port = responder(spriv, cpub, Some(psk), dport).await;
        let (_, other) = keys(11);
        let uri = format!(
            "wireguard://{}@127.0.0.1:{port}?publickey={}&presharedkey={}&address=10.7.0.2/32",
            b64(&cpriv),
            b64(&other),
            b64(&psk)
        );
        let r = run(&parse_uri(&uri).unwrap(), &d, &e).await;
        assert_eq!((r.outcome, r.stage), (Outcome::HandshakeFailed, 3), "{r:?}");

        // Wrong pre-shared key also fails at the handshake.
        let port = responder(spriv, cpub, Some(psk), dport).await;
        let uri = format!(
            "wireguard://{}@127.0.0.1:{port}?publickey={}&presharedkey={}&address=10.7.0.2/32",
            b64(&cpriv),
            b64(&spub),
            b64(&[1u8; 32])
        );
        let r = run(&parse_uri(&uri).unwrap(), &d, &e).await;
        assert_eq!((r.outcome, r.stage), (Outcome::HandshakeFailed, 3), "{r:?}");

        // Closed UDP port.
        let uri = format!(
            "wireguard://{}@127.0.0.1:{}?publickey={}&address=10.7.0.2/32",
            b64(&cpriv),
            free_udp(),
            b64(&spub)
        );
        let r = run(&parse_uri(&uri).unwrap(), &d, &e).await;
        assert!(
            matches!(
                r.outcome,
                Outcome::TransportFailed | Outcome::HandshakeFailed
            ),
            "{r:?}"
        );
        assert_eq!(
            hits.load(Ordering::SeqCst),
            1,
            "failed tunnels never reach the destination"
        );

        // WARP 'reserved' bytes and malformed keys are explicit, not guessed.
        let uri = format!(
            "wireguard://{}@127.0.0.1:1?publickey={}&address=10.7.0.2/32&reserved=1,2,3",
            b64(&cpriv),
            b64(&spub)
        );
        assert!(
            supported(&parse_uri(&uri).unwrap(), &e)
                .unwrap_err()
                .contains("reserved")
        );
    }
}

/// Independent WireGuard interoperability: IVM against a Linux kernel
/// WireGuard peer prepared by the CI job `wireguard-kernel` (needs root to
/// create the namespace, so it is ignored by default). Environment:
/// IVM_WG_URI (share link for IVM), IVM_WG_BAD_URI (same with a wrong peer
/// key), IVM_WG_DEST (https URL inside the tunnel), IVM_WG_CA (CA PEM path).
#[tokio::test]
#[ignore = "needs a kernel WireGuard peer (CI job wireguard-kernel)"]
async fn wireguard_kernel_peer() {
    let var = |k: &str| std::env::var(k).unwrap_or_else(|_| panic!("{k} is not set"));
    let mut roots = rustls::RootCertStore::empty();
    for c in crate::pem::certs(&mut std::fs::read(var("IVM_WG_CA")).unwrap().as_slice()) {
        roots.add(c.unwrap()).unwrap();
    }
    let roots = Arc::new(roots);
    let e = Env {
        engine: None,
        allow_private: vec!["10.0.0.0/8".parse().unwrap()],
        dest_roots: Some(roots.clone()),
        proxy_roots: Some(roots),
        deadline: Duration::from_secs(20),
        load: None,
    };
    let d = Destination::parse(&var("IVM_WG_DEST"), 200, Some("ivm-ok".into()), true).unwrap();
    for _ in 0..10 {
        let r = run(&parse_uri(&var("IVM_WG_URI")).unwrap(), &d, &e).await;
        assert_eq!((r.outcome, r.stage), (Outcome::Verified, 5), "{r:?}");
        assert!(r.bound.is_some());
    }
    let r = run(&parse_uri(&var("IVM_WG_BAD_URI")).unwrap(), &d, &e).await;
    assert_eq!((r.outcome, r.stage), (Outcome::HandshakeFailed, 3), "{r:?}");
}

/// Speed-test destination: `HEAD`, a paced endless `/down` and `/up`. With
/// `h2` it offers HTTP/2. `/cut` breaks the connection after some data.
mod quality {
    use super::*;
    use crate::bench::{self, Params};
    use crate::diagnose::Verdict;
    use bytes::Bytes;
    use http_body_util::{BodyExt, combinators::BoxBody};
    use hyper::body::Frame;

    async fn serve(lab: &Lab, h2: bool) -> u16 {
        let mut cfg = (*lab.server_cfg).clone();
        cfg.alpn_protocols = if h2 {
            vec![b"h2".to_vec(), b"http/1.1".to_vec()]
        } else {
            vec![b"http/1.1".to_vec()]
        };
        let acceptor = tokio_rustls::TlsAcceptor::from(Arc::new(cfg));
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = l.local_addr().unwrap().port();
        tokio::spawn(async move {
            while let Ok((tcp, _)) = l.accept().await {
                let a = acceptor.clone();
                tokio::spawn(async move {
                    let Ok(s) = a.accept(tcp).await else { return };
                    let two = s.get_ref().1.alpn_protocol() == Some(b"h2");
                    let io = hyper_util::rt::TokioIo::new(s);
                    let svc = hyper::service::service_fn(answer);
                    if two {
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

    async fn answer(
        r: http::Request<hyper::body::Incoming>,
    ) -> Result<http::Response<BoxBody<Bytes, std::io::Error>>, std::io::Error> {
        let path = r.uri().path().to_string();
        let head = r.method() == http::Method::HEAD;
        let empty = || http_body_util::Empty::new().map_err(|e| match e {}).boxed();
        if path == "/missing" {
            return Ok(http::Response::builder().status(404).body(empty()).unwrap());
        }
        if head {
            return Ok(http::Response::new(empty()));
        }
        if path == "/up" {
            let mut b = r.into_body();
            while let Some(f) = b.frame().await {
                f.map_err(std::io::Error::other)?;
                tokio::time::sleep(Duration::from_millis(3)).await;
            }
            return Ok(http::Response::new(empty()));
        }
        // About 32 Mbps per request.
        let (tx, rx) = tokio::sync::mpsc::channel(2);
        tokio::spawn(async move {
            for i in 0.. {
                let x = if path == "/cut" && i == 20 {
                    Err(std::io::Error::other("cut"))
                } else {
                    Ok(Frame::data(Bytes::from(vec![7u8; 40_000])))
                };
                if tx.send(x).await.is_err() {
                    return;
                }
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        });
        Ok(http::Response::new(Paced(rx).boxed()))
    }

    struct Paced(tokio::sync::mpsc::Receiver<Result<Frame<Bytes>, std::io::Error>>);

    impl hyper::body::Body for Paced {
        type Data = Bytes;
        type Error = std::io::Error;
        fn poll_frame(
            mut self: std::pin::Pin<&mut Self>,
            cx: &mut std::task::Context<'_>,
        ) -> std::task::Poll<Option<Result<Frame<Bytes>, Self::Error>>> {
            self.0.poll_recv(cx)
        }
    }

    fn params(port: u16, down: &str, up: Option<&str>, max_mb: u32) -> Params {
        let u = |p: &str| format!("https://127.0.0.1:{port}{p}");
        Params {
            config: "0123456789abcdef".into(),
            download: Some(u(down)),
            upload: up.map(u),
            max_mb,
        }
    }

    fn value<'a>(r: &'a crate::diagnose::Report, k: &str) -> &'a str {
        r.measured
            .iter()
            .find(|x| x.0 == k)
            .map_or("", |x| x.1.as_str())
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn benchmark_measures_wireguard() {
        use super::wireguard::{b64, keys, lab_for, responder};
        let lab = lab_for("192.0.2.1");
        let port = serve(&lab, true).await;
        let ((cpriv, cpub), (spriv, spub)) = (keys(3), keys(5));
        let wg = responder(spriv, cpub, None, port).await;
        let c = parse_uri(&format!(
            "wireguard://{}@127.0.0.1:{wg}?publickey={}&address=10.7.0.2/32&mtu=1380",
            b64(&cpriv),
            b64(&spub)
        ))
        .unwrap();
        let mut p = params(443, "/down", Some("/up"), 8);
        for u in [&mut p.download, &mut p.upload].into_iter().flatten() {
            *u = u.replace("127.0.0.1", "192.0.2.1");
        }
        let r = bench::run(&p, &c, None, &env(&lab, None)).await.unwrap();
        assert_eq!(r.verdict, Verdict::Good, "{r:?}");
        assert!(r.rows[1..].iter().all(|x| x[1].ends_with("Mbps")), "{r:?}");
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn benchmark_measures_real_transfers_through_the_tunnel() {
        let Some(eng) = engine() else {
            eprintln!("skipped: set IVM_SHOES to the pinned shoes binary");
            return;
        };
        let _turn = WORKERS.lock().await;
        let lab = lab();
        let (dport, _) = destination(&lab).await;
        let e = env(&lab, Some(eng.clone()));
        let (cert, key) = (
            lab.cert.display().to_string(),
            lab.key.display().to_string(),
        );
        let (p, uh) = (free_port(), free_udp());
        let _srv = shoes_server(&eng, serde_json::json!([
            {"address": format!("127.0.0.1:{p}"), "protocol": {"type": "tls", "default_tls_target": {"cert": cert, "key": key, "protocol": {"type": "trojan", "password": "tr-pass"}}}},
            {"address": format!("127.0.0.1:{uh}"), "transport": "quic", "quic_settings": {"cert": cert, "key": key, "alpn_protocols": ["h3"]}, "protocol": {"type": "hysteria2", "password": "hy-pass"}},
        ]), Some(p)).await;
        tokio::time::sleep(Duration::from_millis(500)).await;
        let good = parse_uri(&format!(
            "trojan://tr-pass@127.0.0.1:{p}?sni=127.0.0.1&allowInsecure=1"
        ))
        .unwrap();
        let quic = parse_uri(&format!(
            "hysteria2://hy-pass@127.0.0.1:{uh}?sni=127.0.0.1&insecure=1"
        ))
        .unwrap();
        let wrong = parse_uri(&format!(
            "trojan://wrong@127.0.0.1:{p}?sni=127.0.0.1&allowInsecure=1"
        ))
        .unwrap();
        let (h2, h1) = (serve(&lab, true).await, serve(&lab, false).await);
        let probe = dest(dport);

        let full = params(h2, "/down", Some("/up"), 30);
        let old = params(h1, "/down", Some("/up"), 4);
        let cut = params(h2, "/cut", None, 30);
        let (a, b, c, d, w) = tokio::join!(
            bench::run(&full, &good, Some(&probe), &e),
            bench::run(&old, &good, Some(&probe), &e),
            bench::run(&cut, &good, None, &e),
            bench::run(&old, &wrong, Some(&probe), &e),
            bench::run(&old, &quic, Some(&probe), &e),
        );
        let a = a.unwrap();
        assert_eq!(a.verdict, Verdict::Good, "{a:?}");
        assert_eq!(value(&a, "Connections that worked"), "5 of 5");
        assert_eq!(a.rows.len(), 3);
        for r in &a.rows[1..] {
            assert!(r[1].ends_with("Mbps") && r[3].ends_with("ms"), "{r:?}");
        }
        let mbps: f64 = a.rows[2][1].trim_end_matches(" Mbps").parse().unwrap();
        assert!((20.0..110.0).contains(&mbps), "three paced streams: {mbps}");
        let used: f64 = value(&a, "Traffic used by the transfers")
            .split(' ')
            .next()
            .unwrap()
            .parse()
            .unwrap();
        assert!(used > 1.0 && used <= 30.5, "{used}");

        let b = b.unwrap();
        assert_eq!(b.verdict, Verdict::Good, "{b:?}");
        assert!(b.missing.iter().any(|m| m.contains("HTTP/1.1")), "{b:?}");

        let c = c.unwrap();
        assert_eq!(c.verdict, Verdict::Warning, "{c:?}");
        assert!(value(&c, "Breaks and stalls").contains("cut off"), "{c:?}");

        let d = d.unwrap();
        assert_eq!(d.verdict, Verdict::Bad, "{d:?}");
        assert!(d.summary.starts_with("No connection worked"));
        assert_eq!(
            value(&d, "Traffic used by the transfers"),
            "0.0 of at most 4 MB"
        );

        let w = w.unwrap();
        assert_eq!(w.verdict, Verdict::Good, "{w:?}");
        assert!(value(&w, "Protocol handshake").ends_with("ms"), "{w:?}");
    }
}
