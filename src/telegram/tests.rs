//! Controlled tests against a fake HTTPS Bot API (synthetic token and IDs).
//! The API base and its CA are test-only overrides (cfg(test)); the fake
//! is shared and the tests are serialized.

use super::*;
use crate::incidents::{Evidence, Signal, Verdict};
use crate::storage::OpenMode;
use std::sync::atomic::{AtomicUsize, Ordering};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

const CHAT: i64 = 424242;

#[derive(Default)]
struct FakeState {
    sent: Vec<Value>,
    updates: Vec<Value>,
    mode: String, // "", "conflict", "ratelimit", "down", "webhook", "hang"
    calls: Vec<String>,
}

static INIT: std::sync::Once = std::sync::Once::new();
static FAKE: std::sync::OnceLock<(Arc<Mutex<FakeState>>, String)> = std::sync::OnceLock::new();
static SERIAL: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
static ACCEPTOR: std::sync::OnceLock<tokio_rustls::TlsAcceptor> = std::sync::OnceLock::new();
static HITS: AtomicUsize = AtomicUsize::new(0);

fn fake() -> Arc<Mutex<FakeState>> {
    INIT.call_once(|| {
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(1).enable_all().build().unwrap();
            rt.block_on(async move {
                let dir = tempfile::tempdir().unwrap();
                let lab = crate::tls::generate_lab(dir.path(), "localhost", &dir.path().join("s.pem"), &dir.path().join("s.key")).unwrap();
                let chain: Vec<_> = crate::pem::certs(&mut std::fs::read(dir.path().join("s.pem")).unwrap().as_slice()).collect::<Result<_, _>>().unwrap();
                let key = crate::pem::private_key(&mut std::fs::read(dir.path().join("s.key")).unwrap().as_slice()).unwrap().unwrap();
                let cfg = rustls::ServerConfig::builder_with_provider(crate::tls::provider()).with_safe_default_protocol_versions().unwrap().with_no_client_auth().with_single_cert(chain, key).unwrap();
                let acc = tokio_rustls::TlsAcceptor::from(Arc::new(cfg));
                ACCEPTOR.set(acc.clone()).ok();
                let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
                let st = Arc::new(Mutex::new(FakeState::default()));
                let bundle = dir.path().join("bundle.pem");
                std::fs::copy(&lab.ca_cert, &bundle).unwrap();
                tx.send((st.clone(), format!("https://localhost:{}", l.local_addr().unwrap().port()), bundle)).unwrap();
                let _keep = dir;
                loop {
                    let (tcp, _) = l.accept().await.unwrap();
                    let (acc, st) = (acc.clone(), st.clone());
                    tokio::spawn(async move {
                        let Ok(mut s) = acc.accept(tcp).await else { return };
                        let mut buf = Vec::new();
                        let mut chunk = [0u8; 8192];
                        let (head_end, len) = loop {
                            let n = s.read(&mut chunk).await.unwrap_or(0);
                            if n == 0 { return; }
                            buf.extend_from_slice(&chunk[..n]);
                            if let Some(i) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                                let h = String::from_utf8_lossy(&buf[..i]).to_ascii_lowercase();
                                let len = h.lines().find_map(|l| l.strip_prefix("content-length:").map(|v| v.trim().parse::<usize>().unwrap_or(0))).unwrap_or(0);
                                break (i + 4, len);
                            }
                        };
                        while buf.len() < head_end + len {
                            let n = s.read(&mut chunk).await.unwrap_or(0);
                            if n == 0 { break; }
                            buf.extend_from_slice(&chunk[..n]);
                        }
                        let head = String::from_utf8_lossy(&buf[..head_end]).to_string();
                        let path = head.split_whitespace().nth(1).unwrap_or("").to_string();
                        let body: Value = serde_json::from_slice(&buf[head_end..]).unwrap_or(Value::Null);
                        let method = path.rsplit('/').next().unwrap_or("").to_string();
                        HITS.fetch_add(1, Ordering::SeqCst);
                        let hang = st.lock().unwrap().mode == "hang" && method != "getUpdates";
                        if hang {
                            tokio::time::sleep(Duration::from_secs(60)).await;
                            return;
                        }
                        let (code, out) = {
                            let mut g = st.lock().unwrap();
                            g.calls.push(method.clone());
                            let token_ok = path.starts_with("/bot123:SYNTHETIC/");
                            match (token_ok, method.as_str(), g.mode.as_str()) {
                                (false, _, _) => (401, json!({"ok": false, "description": "Unauthorized"})),
                                (_, "getMe", _) => (200, json!({"ok": true, "result": {"id": 1, "is_bot": true, "username": "ivm_test_bot"}})),
                                (_, "getWebhookInfo", m) => (200, json!({"ok": true, "result": {"url": if m == "webhook" { "https://x.example/hook" } else { "" }}})),
                                (_, "getChat", _) => (200, json!({"ok": true, "result": {"id": body["chat_id"], "type": if body["chat_id"] == CHAT { "private" } else { "group" }}})),
                                (_, "getUpdates", "conflict") => (409, json!({"ok": false, "description": "Conflict: terminated by other getUpdates request"})),
                                (_, "getUpdates", _) => {
                                    let off = body["offset"].as_i64().unwrap_or(0);
                                    let u: Vec<Value> = g.updates.iter().filter(|u| u["update_id"].as_i64().unwrap_or(0) >= off).cloned().collect();
                                    (200, json!({"ok": true, "result": u}))
                                }
                                (_, "sendMessage", "ratelimit") => (429, json!({"ok": false, "description": "Too Many Requests", "parameters": {"retry_after": 7}})),
                                (_, "sendMessage", _) => { g.sent.push(body.clone()); (200, json!({"ok": true, "result": {"message_id": g.sent.len()}})) }
                                _ => (404, json!({"ok": false, "description": "Not Found"})),
                            }
                        };
                        let b = out.to_string();
                        let _ = s.write_all(format!("HTTP/1.1 {code} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{b}", b.len()).as_bytes()).await;
                        let _ = s.shutdown().await;
                    });
                }
            });
        });
        let (st, url, bundle) = rx.recv().unwrap();
        TEST_API.set(url.clone()).ok();
        TEST_CA.set(bundle).ok();
        FAKE.set((st, url)).ok();
    });
    FAKE.get().unwrap().0.clone()
}

pub(crate) static TEST_API: std::sync::OnceLock<String> = std::sync::OnceLock::new();
pub(crate) static TEST_CA: std::sync::OnceLock<std::path::PathBuf> = std::sync::OnceLock::new();

fn tok() -> Link {
    Link::direct(SecretString::new("123:SYNTHETIC"))
}

fn msg(
    id: i64,
    text: &str,
    chat: i64,
    from: i64,
    kind: &str,
    age_s: i64,
    forwarded: bool,
) -> Value {
    let mut m = json!({"message_id": id, "date": UnixMillis::now().0 / 1000 - age_s, "chat": {"id": chat, "type": kind}, "from": {"id": from}, "text": text});
    if forwarded {
        m["forward_origin"] = json!({"type": "user"});
    }
    json!({"update_id": id, "message": m})
}

fn bot() -> (tempfile::TempDir, Arc<Bot>, Settings) {
    let d = tempfile::tempdir().unwrap();
    let db = Arc::new(Mutex::new(
        Db::open(&d.path().join("ivm.db"), OpenMode::ReadWriteMigrate).unwrap(),
    ));
    let s = Settings {
        enabled: true,
        chat_id: CHAT,
        language: Lang::En,
        humor: false,
        milestones: true,
        bot_username: "ivm_test_bot".into(),
        daily_digest: true,
        digest_hour_utc: 5,
        timezone: String::new(),
    };
    (
        d,
        Bot::new(
            db,
            Arc::new(MasterKey::from_bytes([9; 32])),
            "Observer A".into(),
            10,
            tokio_util::sync::CancellationToken::new(),
        ),
        s,
    )
}

#[test]
fn authorization_rules() {
    let now = UnixMillis::now().0 / 1000;
    assert_eq!(
        authorized(
            &msg(1, "/status", CHAT, CHAT, "private", 0, false),
            CHAT,
            now
        )
        .as_deref(),
        Some("/status")
    );
    assert_eq!(
        authorized(
            &msg(1, "/status@ivm_bot extra", CHAT, CHAT, "private", 0, false),
            CHAT,
            now
        )
        .as_deref(),
        Some("/status")
    );
    for bad in [
        msg(1, "/status", CHAT, 7, "private", 0, false), // other sender
        msg(1, "/status", 99, 99, "private", 0, false),  // other chat
        msg(1, "/status", -100, CHAT, "supergroup", 0, false), // group
        msg(1, "/status", CHAT, CHAT, "private", 0, true), // forwarded
        msg(1, "/status", CHAT, CHAT, "private", 600, false), // stale or replayed
        msg(1, "hello", CHAT, CHAT, "private", 0, false), // not a command
        json!({"update_id": 1, "edited_message": {"chat": {"id": CHAT, "type": "private"}, "from": {"id": CHAT}, "text": "/status", "date": now}}),
    ] {
        assert_eq!(authorized(&bad, CHAT, now), None, "{bad}");
    }
}

#[tokio::test]
async fn bot_commands_delivery_and_failures() {
    let _g = SERIAL.lock().await;
    let st = fake();
    let (_d, b, s) = bot();
    // Setup: verified bot, private chat, a real test message.
    let r = setup(&tok(), CHAT, "Observer A", Lang::En).await.unwrap();
    assert_eq!(r.bot_username, "ivm_test_bot");
    assert!(r.message_id > 0);
    assert!(matches!(
        setup(&Link::direct(SecretString::new("bad")), CHAT, "o", Lang::En).await,
        Err(TgError::Unauthorized)
    ));
    assert!(matches!(
        setup(&tok(), -100, "o", Lang::En).await,
        Err(TgError::Refused(_))
    ));
    st.lock().unwrap().mode = "webhook".into();
    assert_eq!(
        setup(&tok(), CHAT, "o", Lang::En).await.unwrap_err(),
        TgError::Conflict,
        "never take over a webhook"
    );
    st.lock().unwrap().mode.clear();

    // Commands: only the authorized private sender gets answers, once.
    let before = st.lock().unwrap().sent.len();
    st.lock().unwrap().updates = vec![
        msg(10, "/status", CHAT, CHAT, "private", 0, false),
        msg(11, "/status", CHAT, 5, "private", 0, false),
        msg(12, "/alerts", -100, CHAT, "group", 0, false),
        msg(13, "/help", CHAT, CHAT, "private", 0, true),
        msg(14, "/capacity", CHAT, CHAT, "private", 0, false),
    ];
    b.poll_once(&s, &tok(), 0).await.unwrap();
    b.poll_once(&s, &tok(), 0).await.unwrap(); // replay: offset persisted
    let sent: Vec<Value> = st.lock().unwrap().sent[before..].to_vec();
    assert_eq!(sent.len(), 2, "{sent:?}");
    assert!(sent.iter().all(|m| m["chat_id"] == CHAT));
    assert!(sent[0]["text"].as_str().unwrap().starts_with("Status:"));
    for cmd in [
        "/start",
        "/help",
        "/status",
        "/server",
        "/network",
        "/panels",
        "/subs",
        "/alerts",
        "/capacity",
    ] {
        let t = answer(lock(&b.db).connection(), cmd, "Observer A", 10, Lang::En);
        assert!(!t.is_empty() && !t.starts_with("Unknown"), "{cmd}");
        let f = answer(lock(&b.db).connection(), cmd, "Observer A", 10, Lang::Fa);
        assert!(
            f.chars().any(|c| ('\u{0600}'..='\u{06ff}').contains(&c)),
            "{cmd} Persian"
        );
    }

    // Conflict with another poller is reported, not fought.
    st.lock().unwrap().mode = "conflict".into();
    assert_eq!(
        b.poll_once(&s, &tok(), 0).await.unwrap_err(),
        TgError::Conflict
    );
    st.lock().unwrap().mode.clear();

    // Outbox: an opening and a recovery are delivered in order, once.
    let e = Evidence {
        value: Some(95.0),
        unit: "%".into(),
        threshold: ">= 90".into(),
        window_s: 300,
        observations: 30,
        coverage_pct: Some(100.0),
        detail: String::new(),
        next_check: "x".into(),
    };
    let sig = |v| Signal {
        key: "k".into(),
        rule: "host_cpu",
        resource: "CPU".into(),
        severity: "warning",
        verdict: v,
    };
    crate::incidents::apply(
        lock(&b.db).connection_mut(),
        "Observer A",
        &[sig(Verdict::Bad(e.clone()))],
        UnixMillis::now(),
    )
    .unwrap();
    crate::incidents::apply(
        lock(&b.db).connection_mut(),
        "Observer A",
        &[sig(Verdict::Good(e.clone()))],
        UnixMillis::now(),
    )
    .unwrap();
    let before = st.lock().unwrap().sent.len();
    // Rate limited first: waits for retry_after, nothing lost.
    st.lock().unwrap().mode = "ratelimit".into();
    assert_eq!(b.send_due(&s, &tok()).await, Duration::from_secs(7));
    st.lock().unwrap().mode.clear();
    let pend = crate::incidents::outbox(lock(&b.db).connection(), 10).unwrap();
    assert!(pend.iter().all(|o| o.state == "pending"));
    // Make them due again and deliver.
    lock(&b.db)
        .connection()
        .execute("UPDATE outbox SET next_ms = 0", [])
        .unwrap();
    b.send_due(&s, &tok()).await;
    b.send_due(&s, &tok()).await;
    b.send_due(&s, &tok()).await;
    let new: Vec<String> = st.lock().unwrap().sent[before..]
        .iter()
        .map(|m| m["text"].as_str().unwrap().to_string())
        .collect();
    assert_eq!(new.len(), 2, "{new:?}");
    assert!(
        new[0].starts_with("🔥 CPU under sustained load")
            && new[0].contains("<blockquote expandable>")
            && new[1].starts_with("✅ Resolved: CPU pressure"),
        "{new:?}"
    );
    let ob = crate::incidents::outbox(lock(&b.db).connection(), 10).unwrap();
    assert!(ob.iter().all(|o| o.state == "delivered"));

    // A timeout after sending is "uncertain" and never resent.
    let p = crate::incidents::Payload {
        kind: "test".into(),
        incident: None,
        rule: String::new(),
        resource: String::new(),
        severity: "info".into(),
        observer: "o".into(),
        at_ms: UnixMillis::now().0,
        opened_ms: None,
        evidence: None,
        number: None,
        text: None,
    };
    crate::incidents::enqueue(lock(&b.db).connection(), "amb", None, &p, 0).unwrap();
    st.lock().unwrap().mode = "hang".into();
    let t0 = std::time::Instant::now();
    let tk = tok();
    let fut = b.send_due(&s, &tk);
    let _ = tokio::time::timeout(Duration::from_secs(20), fut).await;
    st.lock().unwrap().mode.clear();
    assert!(t0.elapsed() < Duration::from_secs(20));
    let amb = crate::incidents::outbox(lock(&b.db).connection(), 1).unwrap();
    assert_eq!(amb[0].state, "uncertain");

    // The token never appears in stored errors or status.
    let dump: String = crate::incidents::outbox(lock(&b.db).connection(), 50)
        .unwrap()
        .iter()
        .filter_map(|o| o.last_error.clone())
        .collect();
    let status: Option<Status> =
        crate::settings::get(lock(&b.db).connection(), SETTING_STATUS).unwrap();
    assert!(!dump.contains("SYNTHETIC") && !format!("{status:?}").contains("SYNTHETIC"));
}

#[test]
fn callbacks_only_from_the_owner_chat() {
    let cb = |from: i64, chat: i64, data: &str| {
        json!({"update_id": 1, "callback_query": {"id": "q1", "from": {"id": from}, "data": data,
            "message": {"message_id": 7, "chat": {"id": chat, "type": "private"}}}})
    };
    assert_eq!(
        authorized_callback(&cb(CHAT, CHAT, "m:panels"), CHAT),
        Some(("q1".into(), "m:panels".into(), 7))
    );
    assert!(authorized_callback(&cb(CHAT + 1, CHAT, "m:panels"), CHAT).is_none());
    assert!(authorized_callback(&cb(CHAT, CHAT + 1, "m:panels"), CHAT).is_none());
    assert!(authorized_callback(&cb(CHAT, CHAT, "m:<script>"), CHAT).is_none());
    let d = tempfile::tempdir().unwrap();
    let db = Db::open(&d.path().join("ivm.db"), OpenMode::ReadWriteMigrate).unwrap();
    let (text, kb) = screen(db.connection(), "m:home", "obs", 10, Lang::Fa);
    assert!(text.contains("IVM") && kb["inline_keyboard"].as_array().unwrap().len() == 5);
    let (text, _) = screen(db.connection(), "m:panels", "obs", 10, Lang::En);
    assert!(text.contains("No panel connected"));
    assert_eq!(
        crate::incidents::messages::tz_offset("Asia/Tehran"),
        Some(210)
    );
    assert_eq!(crate::incidents::messages::tz_offset("+05:30"), Some(330));
    assert_eq!(crate::incidents::messages::tz_offset("Europe/Berlin"), None);
}

#[test]
fn pairing_code_matches_only_a_fresh_private_message() {
    let now = 1_800_000_000;
    let msg = |text: &str, chat_type: &str, from: i64, age: i64| {
        serde_json::json!({ "message": {
            "chat": { "id": 42, "type": chat_type },
            "from": { "id": from, "is_bot": false, "first_name": "Ops", "username": "ops_user" },
            "date": now - age, "text": text }})
    };
    assert_eq!(
        super::pair_match(&msg("/start 48213907", "private", 42, 5), "48213907", now),
        Some((42, "Ops @ops_user".into()))
    );
    assert_eq!(
        super::pair_match(&msg("48213907", "private", 42, 5), "48213907", now).map(|x| x.0),
        Some(42)
    );
    assert!(
        super::pair_match(&msg("/start 11111111", "private", 42, 5), "48213907", now).is_none()
    );
    assert!(super::pair_match(&msg("/start 48213907", "group", 42, 5), "48213907", now).is_none());
    assert!(super::pair_match(&msg("/start 48213907", "private", 7, 5), "48213907", now).is_none());
    assert!(
        super::pair_match(
            &msg("/start 48213907", "private", 42, 3600),
            "48213907",
            now
        )
        .is_none()
    );
    let mut fwd = msg("48213907", "private", 42, 5);
    fwd["message"]["forward_date"] = serde_json::json!(now);
    assert!(super::pair_match(&fwd, "48213907", now).is_none());
    assert!(super::pair_match(&msg("", "private", 42, 5), "", now).is_none());
}

// ------------------------------------------------------------------ proxy

use super::proxy::{Proxy, ProxyKind, ProxySettings};

/// A local proxy: HTTP CONNECT and SOCKS5, optionally with credentials and
/// TLS. Records the destinations it was asked for.
struct MockProxy {
    port: u16,
    asked: Arc<Mutex<Vec<String>>>,
    task: tokio::task::JoinHandle<()>,
}
impl Drop for MockProxy {
    fn drop(&mut self) {
        self.task.abort();
    }
}

async fn mock_proxy(
    auth: Option<(&'static str, &'static str)>,
    tls: bool,
    mode: &'static str,
) -> MockProxy {
    mock_proxy_on(0, auth, tls, mode).await
}

async fn mock_proxy_on(
    port: u16,
    auth: Option<(&'static str, &'static str)>,
    tls: bool,
    mode: &'static str,
) -> MockProxy {
    let l = tokio::net::TcpListener::bind(("127.0.0.1", port))
        .await
        .unwrap();
    let port = l.local_addr().unwrap().port();
    let asked: Arc<Mutex<Vec<String>>> = Arc::default();
    let log = asked.clone();
    let task = tokio::spawn(async move {
        loop {
            let (tcp, _) = l.accept().await.unwrap();
            let log = log.clone();
            tokio::spawn(async move {
                let mut io: Box<dyn proxy::Io> = if tls {
                    match ACCEPTOR.get().unwrap().accept(tcp).await {
                        Ok(s) => Box::new(s),
                        Err(_) => return,
                    }
                } else {
                    Box::new(tcp)
                };
                if mode == "hang" {
                    tokio::time::sleep(Duration::from_secs(60)).await;
                    return;
                }
                if mode == "banner" {
                    let _ = io.write_all(b"SSH-2.0-OpenSSH_9.6\r\n").await;
                    return;
                }
                let _ = serve_proxy(io, auth, mode, log).await;
            });
        }
    });
    MockProxy { port, asked, task }
}

async fn serve_proxy(
    mut io: Box<dyn proxy::Io>,
    auth: Option<(&str, &str)>,
    mode: &str,
    log: Arc<Mutex<Vec<String>>>,
) -> std::io::Result<()> {
    let first = io.read_u8().await?;
    let target;
    if first == 5 {
        let n = io.read_u8().await? as usize;
        let mut m = vec![0; n];
        io.read_exact(&mut m).await?;
        if let Some((u, p)) = auth {
            if !m.contains(&2) {
                return io.write_all(&[5, 0xff]).await;
            }
            io.write_all(&[5, 2]).await?;
            io.read_u8().await?;
            let mut read = async || {
                let n = io.read_u8().await? as usize;
                let mut b = vec![0; n];
                io.read_exact(&mut b).await?;
                Ok::<_, std::io::Error>(String::from_utf8_lossy(&b).to_string())
            };
            let got = (read().await?, read().await?);
            if (got.0.as_str(), got.1.as_str()) != (u, p) {
                return io.write_all(&[1, 1]).await;
            }
            io.write_all(&[1, 0]).await?;
        } else {
            io.write_all(&[5, 0]).await?;
        }
        let mut h = [0u8; 4];
        io.read_exact(&mut h).await?;
        let host = match h[3] {
            1 => {
                let mut b = [0u8; 4];
                io.read_exact(&mut b).await?;
                std::net::Ipv4Addr::from(b).to_string()
            }
            3 => {
                let n = io.read_u8().await? as usize;
                let mut b = vec![0; n];
                io.read_exact(&mut b).await?;
                format!("name:{}", String::from_utf8_lossy(&b))
            }
            _ => return Ok(()),
        };
        target = io.read_u16().await?;
        log.lock().unwrap().push(host);
        if mode == "refuse" {
            return io.write_all(&[5, 4, 0, 1, 0, 0, 0, 0, 0, 0]).await;
        }
        io.write_all(&[5, 0, 0, 1, 0, 0, 0, 0, 0, 0]).await?;
    } else {
        let mut head = vec![first];
        while !head.ends_with(b"\r\n\r\n") {
            head.push(io.read_u8().await?);
        }
        let head = String::from_utf8_lossy(&head).to_string();
        if let Some((u, p)) = auth {
            use base64::Engine;
            let c = base64::engine::general_purpose::STANDARD.encode(format!("{u}:{p}"));
            if !head.contains(&format!("Proxy-Authorization: Basic {c}\r\n")) {
                return io
                    .write_all(
                        b"HTTP/1.1 407 Proxy Authentication Required\r\nContent-Length: 0\r\n\r\n",
                    )
                    .await;
            }
        }
        let dest = head.split_whitespace().nth(1).unwrap_or("").to_string();
        target = dest.rsplit(':').next().unwrap().parse().unwrap();
        log.lock().unwrap().push(dest);
        if mode == "refuse" {
            return io.write_all(b"HTTP/1.1 502 Bad Gateway\r\n\r\n").await;
        }
        io.write_all(b"HTTP/1.1 200 Connection established\r\n\r\n")
            .await?;
    }
    io.flush().await?;
    let mut up = tokio::net::TcpStream::connect(("127.0.0.1", target)).await?;
    let _ = tokio::io::copy_bidirectional(&mut io, &mut up).await;
    Ok(())
}

fn via(kind: ProxyKind, host: &str, port: u16, auth: Option<(&str, &str)>) -> Route {
    let mut settings = ProxySettings {
        enabled: true,
        kind,
        host: host.into(),
        port,
        username: auth.map_or("", |a| a.0).into(),
        has_password: auth.is_some(),
    };
    settings.validate().unwrap();
    Route::Proxy(Box::new(Proxy {
        settings,
        password: auth.map(|a| SecretString::new(a.1)),
    }))
}

async fn get_me(route: Route) -> Result<Value, TgError> {
    let link = Link { route, ..tok() };
    call(&link, "getMe", &json!({}), Duration::from_secs(5)).await
}

#[tokio::test]
async fn every_proxy_type_reaches_telegram_with_and_without_credentials() {
    let _g = SERIAL.lock().await;
    fake();
    for auth in [None, Some(("ivm-user", "pa:ss word"))] {
        let plain = mock_proxy(auth, false, "").await;
        let secure = mock_proxy(auth, true, "").await;
        for (kind, p) in [
            (ProxyKind::Http, &plain),
            (ProxyKind::Https, &secure),
            (ProxyKind::Socks5, &plain),
            (ProxyKind::Socks5h, &plain),
        ] {
            let r = get_me(via(kind, "localhost", p.port, auth)).await;
            assert_eq!(r.unwrap()["is_bot"], true, "{kind:?}");
            let asked = p.asked.lock().unwrap().pop().unwrap();
            match kind {
                // The proxy resolves the name; plain SOCKS5 gets an address.
                ProxyKind::Socks5h => assert_eq!(asked, "name:localhost"),
                ProxyKind::Socks5 => assert_eq!(asked, "127.0.0.1"),
                _ => assert!(asked.starts_with("localhost:"), "{asked}"),
            }
        }
        if auth.is_some() {
            for bad in [Some(("ivm-user", "wrong-secret")), None] {
                for kind in [ProxyKind::Http, ProxyKind::Socks5h] {
                    let e = get_me(via(kind, "localhost", plain.port, bad))
                        .await
                        .unwrap_err();
                    assert_eq!(e.code(), "proxy_auth", "{kind:?}");
                    assert!(!e.to_string().contains("wrong-secret"));
                }
            }
        }
    }
}

#[tokio::test]
async fn proxy_failures_are_told_apart() {
    let _g = SERIAL.lock().await;
    fake();
    let refuse = mock_proxy(None, false, "refuse").await;
    let banner = mock_proxy(None, false, "banner").await;
    let ok = mock_proxy(None, false, "").await;
    for kind in [ProxyKind::Http, ProxyKind::Socks5h] {
        let code = async |host: &str, port| {
            get_me(via(kind, host, port, None))
                .await
                .unwrap_err()
                .code()
        };
        assert_eq!(code("localhost", refuse.port).await, "proxy_refused");
        assert_eq!(code("localhost", banner.port).await, "proxy_protocol");
        assert_eq!(code("127.0.0.1", 1).await, "proxy_unreachable");
        assert_eq!(code("no-such-host.invalid", 1080).await, "dns");
    }
    // A plain proxy is not a TLS one, and its certificate must be trusted.
    let e = get_me(via(ProxyKind::Https, "localhost", banner.port, None)).await;
    assert_eq!(e.unwrap_err().code(), "proxy_tls");
    let secure = mock_proxy(None, true, "").await;
    let e = get_me(via(ProxyKind::Https, "127.0.0.1", secure.port, None)).await;
    assert_eq!(e.unwrap_err().code(), "proxy_tls", "name mismatch");
    // A wrong bot token is not a proxy problem.
    let link = Link {
        token: SecretString::new("1:bad"),
        route: via(ProxyKind::Http, "localhost", ok.port, None),
    };
    let e = call(&link, "getMe", &json!({}), Duration::from_secs(5)).await;
    assert_eq!(e.unwrap_err().code(), "invalid_token");
    assert_eq!(
        get_me(Route::Broken).await.unwrap_err().code(),
        "proxy_settings"
    );
}

#[tokio::test]
async fn a_silent_proxy_times_out() {
    let _g = SERIAL.lock().await;
    fake();
    let hang = mock_proxy(None, false, "hang").await;
    let e = get_me(via(ProxyKind::Http, "localhost", hang.port, None)).await;
    assert_eq!(e.unwrap_err().code(), "proxy_timeout");
}

#[tokio::test]
async fn alerts_wait_for_the_proxy_and_never_go_direct() {
    let _g = SERIAL.lock().await;
    let st = fake();
    let (_d, b, s) = bot();
    st.lock().unwrap().mode.clear();
    let auth = Some(("u", "sealed-proxy-pw"));
    let up = mock_proxy(auth, false, "").await;
    let port = up.port;
    {
        let mut g = lock(&b.db);
        let Route::Proxy(p) = via(ProxyKind::Socks5h, "127.0.0.1", port, auth) else {
            unreachable!()
        };
        crate::settings::put(g.connection(), SETTING, &s).unwrap();
        SecretStore { key: &b.key }
            .put(&mut g, TOKEN_ID, "telegram-token", &tok().token)
            .unwrap();
        proxy::save(&mut g, &b.key, &p).unwrap();
        // Sealed: neither the settings nor the database hold the password.
        let raw = serde_json::to_string(&proxy::stored(&g).unwrap()).unwrap();
        assert!(!raw.contains("sealed-proxy-pw"));
    }
    let queue = |n: i64| {
        let now = UnixMillis::now().0;
        let p = crate::incidents::Payload {
            kind: "test".into(),
            incident: None,
            rule: String::new(),
            resource: String::new(),
            severity: "info".into(),
            observer: "o".into(),
            at_ms: now,
            opened_ms: None,
            evidence: None,
            number: None,
            text: None,
        };
        crate::incidents::enqueue(lock(&b.db).connection(), &format!("p{n}"), None, &p, now)
            .unwrap();
    };
    let state = |g: &Db| {
        crate::settings::get::<Status>(g.connection(), SETTING_STATUS)
            .unwrap()
            .unwrap()
    };

    queue(1);
    let sent = st.lock().unwrap().sent.len();
    let (s1, link) = b.load().unwrap();
    b.send_due(&s1, &link).await;
    assert_eq!(
        st.lock().unwrap().sent.len(),
        sent + 1,
        "delivered by proxy"
    );
    assert_eq!(up.asked.lock().unwrap().len(), 1);
    b.poll_once(&s1, &link, 0).await.unwrap();
    assert_eq!(up.asked.lock().unwrap().len(), 2, "polling uses it as well");

    // Proxy down: the alert stays queued and Telegram is not contacted.
    drop(up);
    tokio::time::sleep(Duration::from_millis(50)).await;
    queue(2);
    let hits = HITS.load(Ordering::SeqCst);
    let (s1, link) = b.load().unwrap();
    b.send_due(&s1, &link).await;
    assert_eq!(HITS.load(Ordering::SeqCst), hits, "no direct fallback");
    let bad = state(&lock(&b.db));
    assert_eq!(bad.state, "error");
    assert!(bad.detail.starts_with("Telegram proxy"), "{}", bad.detail);

    // Proxy back: the same alert is delivered.
    let up = mock_proxy_on(port, auth, false, "").await;
    lock(&b.db)
        .connection()
        .execute("UPDATE outbox SET next_ms = 0", [])
        .unwrap();
    b.send_due(&s1, &link).await;
    assert_eq!(st.lock().unwrap().sent.len(), sent + 2, "recovered");
    assert_eq!(state(&lock(&b.db)).state, "ok");
    drop(up);

    // An unreadable password is an error, not a direct connection.
    lock(&b.db)
        .connection()
        .execute(
            "DELETE FROM secrets WHERE id = ?1",
            [proxy::PROXY_PASSWORD_ID],
        )
        .unwrap();
    let (_, link) = b.load().unwrap();
    assert!(matches!(link.route, Route::Broken));

    // So are settings that cannot be read.
    {
        let g = lock(&b.db);
        let good = proxy::stored(&g).unwrap();
        crate::settings::put(g.connection(), proxy::SETTING_PROXY, &"damaged").unwrap();
        assert!(matches!(proxy::route(&g, &b.key), Route::Broken));
        crate::settings::put(g.connection(), proxy::SETTING_PROXY, &good).unwrap();
    }

    // Off keeps the settings; removing forgets them.
    let g = lock(&b.db);
    assert!(proxy::set_enabled(&g, false).unwrap());
    assert!(matches!(proxy::route(&g, &b.key), Route::Direct));
    assert!(proxy::stored(&g).unwrap().is_some());
    proxy::remove(&g).unwrap();
    assert!(proxy::stored(&g).unwrap().is_none());
    assert!(!proxy::set_enabled(&g, true).unwrap());
}

#[test]
fn proxy_settings_are_validated_and_passwords_stay_with_their_proxy() {
    let base = |host: &str| ProxySettings {
        enabled: true,
        kind: ProxyKind::Http,
        host: host.into(),
        port: 8080,
        username: "u".into(),
        has_password: false,
    };
    for ok in [
        "proxy.example",
        "127.0.0.1",
        "10.0.0.5",
        "[2001:db8::1]",
        " Proxy.Example ",
    ] {
        assert!(base(ok).validate().is_ok(), "{ok}");
    }
    for bad in [
        "",
        "http://proxy.example",
        "proxy.example/path",
        "user@proxy.example",
        "169.254.169.254",
        "0.0.0.0",
        "224.0.0.1",
        "fe80::1",
        "a b",
        "::ffff:169.254.169.254",
    ] {
        assert!(base(bad).validate().is_err(), "{bad}");
    }
    let mut colon = base("proxy.example");
    colon.username = "a:b".into();
    assert!(colon.validate().is_err());

    let (_d, b, _) = bot();
    let mut g = lock(&b.db);
    let Route::Proxy(p) = via(
        ProxyKind::Http,
        "proxy.example",
        8080,
        Some(("u", "secret")),
    ) else {
        unreachable!()
    };
    proxy::save(&mut g, &b.key, &p).unwrap();
    let same = proxy::with_stored_password(&g, &b.key, base("proxy.example"), None).unwrap();
    assert!(same.password.is_some());
    // Never offered to another host.
    let other = proxy::with_stored_password(&g, &b.key, base("evil.example"), None).unwrap();
    assert!(other.password.is_none() && !other.settings.has_password);
}
