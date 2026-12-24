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
    edits: Vec<Value>,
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
                                (_, "sendMessage", "refused") => (403, json!({"ok": false, "description": "Forbidden: bot was blocked by the user"})),
                                (_, "answerCallbackQuery", _) => (200, json!({"ok": true, "result": true})),
                                (_, "editMessageText", "unchanged") => { g.edits.push(body.clone()); (400, json!({"ok": false, "description": "Bad Request: message is not modified"})) }
                                (_, "editMessageText", _) => { g.edits.push(body.clone()); (200, json!({"ok": true, "result": {"message_id": body["message_id"]}})) }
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
        source: None,
        parent: None,
        explanation: None,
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
            && new[1].starts_with("✅ Resolved: CPU overloaded"),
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
        source: None,
        explanation: None,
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
            source: None,
            explanation: None,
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

const DAY: i64 = 86_400_000;

/// A database with one feed and the named configurations `c0`, `c1`, ...
fn configs_db(names: &[&str]) -> (tempfile::TempDir, Db) {
    let d = tempfile::tempdir().unwrap();
    let db = Db::open(&d.path().join("ivm.db"), OpenMode::ReadWriteMigrate).unwrap();
    add_configs(db.connection(), names);
    (d, db)
}

fn add_configs(c: &rusqlite::Connection, names: &[&str]) {
    c.execute_batch("INSERT INTO subscriptions(id,name,secret_id,host_hint,interval_s,test_interval_s,created_ms) VALUES(1,'feed','secret','host',300,60,1);").unwrap();
    for (i, name) in names.iter().enumerate() {
        c.execute(
            "INSERT INTO sub_configs(id,sub_id,family,transport,secret_id,first_seen_ms,last_seen_ms,name) VALUES(?1,1,'vless','tcp+reality','SEALED-REF',1,1,?2)",
            rusqlite::params![format!("{i:02x}aabbccddeeff00"), name],
        )
        .unwrap();
    }
}

fn cid(i: usize) -> String {
    format!("{i:02x}aabbccddeeff00")
}

fn check(c: &rusqlite::Connection, i: usize, ts: i64, outcome: &str, stage: i64, ms: Option<f64>) {
    c.execute(
        "INSERT INTO config_tests(config_id,ts_ms,outcome,stage,reason,request_ms,engine) VALUES (?1,?2,?3,?4,'SECRET-REASON',?5,'test')",
        rusqlite::params![cid(i), ts, outcome, stage, ms],
    )
    .unwrap();
}

/// Configuration buttons (text, data) of a card, without navigation rows.
fn config_buttons(kb: &Value, selected: &str) -> Vec<(String, String)> {
    let rows = kb["inline_keyboard"].as_array().unwrap();
    rows.iter()
        .flat_map(|r| r.as_array().unwrap())
        .map(|b| {
            (
                b["text"].as_str().unwrap().to_string(),
                b["callback_data"].as_str().unwrap().to_string(),
            )
        })
        .filter(|(_, d)| d.starts_with("cfg:") && !d.contains(selected))
        .collect()
}

fn line<'a>(text: &'a str, start: &str) -> &'a str {
    text.lines()
        .find(|l| l.starts_with(start))
        .unwrap_or_else(|| panic!("no {start:?} in {text}"))
}

#[test]
fn config_card_shows_one_configuration_and_a_two_column_keyboard() {
    let (_d, db) = configs_db(&["Finland", "France", "Germany 1", "Poland", "Germany Gemini"]);
    let c = db.connection();
    let now = UnixMillis::now().0;
    check(c, 0, now - 120_000, "verified", 5, Some(72.4));
    check(c, 0, now - 60_000, "inconclusive", 4, None);
    check(c, 0, now - 30_000, "transport_failed", 2, None);
    let (text, kb) = screen(c, "m:subs", "obs", 10, Lang::En);
    assert!(text.starts_with("Finland\nVLESS · tcp+reality\n"), "{text}");
    assert!(text.contains("🔴 Connection failed\nFailed at stage: 2 (connect)"));
    // The old latency is labelled as such; the unknown result is an attempt
    // but not a success.
    assert_eq!(line(&text, "⚡"), "⚡ Request latency (last OK): 72 ms");
    assert_eq!(line(&text, "📊"), "📊 Successful checks (24 h): 50.0%");
    assert_eq!(line(&text, "Attempts"), "Attempts: 3 · Coverage: 66.6%");
    assert!(line(&text, "Last check").ends_with("s ago"));
    assert_eq!(line(&text, "Last success"), "Last success: 2 min ago");
    assert!(!text.contains("France") && !text.contains("ICMP"));
    assert!(!text.contains("SECRET") && !text.contains("SEALED"));
    assert_eq!(answer(c, "/subs", "obs", 10, Lang::En), text);

    // Exactly the four others, two per row, then the usual navigation.
    let rows = kb["inline_keyboard"].as_array().unwrap();
    let names = |r: usize| -> Vec<&str> {
        let r = rows[r].as_array().unwrap();
        r.iter().map(|b| b["text"].as_str().unwrap()).collect()
    };
    assert_eq!(names(0), ["France", "Germany 1"]);
    assert_eq!(names(1), ["Poland", "Germany Gemini"]);
    assert_eq!(rows.len(), 3);
    assert_eq!(rows[2][0]["callback_data"], format!("cfg:{}:0", cid(0)));
    assert_eq!(rows[2][1]["callback_data"], "m:home");
    assert_eq!(rows[2][2]["callback_data"], "m:home");

    // Never tested: dashes, no invented figures. Persian follows the setting.
    let key = rows[0][0]["callback_data"].as_str().unwrap();
    let (en, _) = screen(c, key, "obs", 10, Lang::En);
    assert!(en.starts_with("France\n") && en.contains("⚪ No checks in 24 h"));
    assert_eq!(en.matches('—').count(), 5, "{en}");
    assert!(en.contains("Attempts: 0") && !en.contains('%') && !en.contains(" ago"));
    let (fa, keys) = screen(c, key, "obs", 10, Lang::Fa);
    assert!(fa.starts_with("France\n") && fa.contains("بدون آزمایش"));
    assert!(!fa.contains("Attempts") && !fa.contains("Last"));
    assert_eq!(keys["inline_keyboard"][2][0]["callback_data"], key);
    let (fa, _) = screen(c, "m:subs", "obs", 10, Lang::Fa);
    assert!(fa.contains("🔴 اتصال برقرار نشد\nخطا در مرحله: 2 (اتصال)"));

    // Removed, whether deleted or withdrawn by the feed.
    c.execute("DELETE FROM sub_configs WHERE id = ?1", [cid(1)])
        .unwrap();
    c.execute(
        "UPDATE sub_configs SET removed_ms = 5 WHERE id = ?1",
        [cid(2)],
    )
    .unwrap();
    for i in [1, 2] {
        let (gone, kb) = screen(c, &format!("cfg:{}:0", cid(i)), "obs", 10, Lang::En);
        assert!(gone.contains("was removed"));
        assert_eq!(kb["inline_keyboard"][0][0]["callback_data"], "m:subs");
    }
    let (_, kb) = screen(c, "m:subs", "obs", 10, Lang::En);
    assert_eq!(config_buttons(&kb, &cid(0)).len(), 2);
}

#[test]
fn config_card_with_no_and_one_configuration() {
    let (_d, db) = configs_db(&[]);
    for (lang, want) in [
        (Lang::En, "No active configurations."),
        (Lang::Fa, "کانفیگ فعالی وجود ندارد."),
    ] {
        let (text, kb) = screen(db.connection(), "m:subs", "obs", 10, lang);
        assert_eq!(text, want);
        assert_eq!(kb["inline_keyboard"].as_array().unwrap().len(), 1);
    }
    let (_d, db) = configs_db(&["Only"]);
    let (text, kb) = screen(db.connection(), "m:subs", "obs", 10, Lang::En);
    assert!(text.starts_with("Only\n"));
    assert_eq!(kb["inline_keyboard"].as_array().unwrap().len(), 1);
}

#[test]
fn config_card_history_outside_the_window_and_unknown_results() {
    let (_d, db) = configs_db(&["Old", "Unknown", "Nearly", "Cert"]);
    let c = db.connection();
    let now = UnixMillis::now().0;
    let card = |i: usize| screen(c, &format!("cfg:{}:0", cid(i)), "obs", 10, Lang::En).0;

    // The last success is two days old: still named, with its age, while
    // the 24-hour figures count only the failure.
    check(c, 0, now - 2 * DAY, "verified", 5, Some(88.0));
    let t = card(0);
    assert!(t.contains("No checks in 24 h") && t.contains("Successful checks (24 h): —"));
    assert!(t.contains("(last OK): 88 ms") && t.contains("Last check: 2 d 0 h ago"));
    check(c, 0, now - 60_000, "handshake_failed", 3, None);
    let t = card(0);
    assert!(t.contains("(last OK): 88 ms") && t.contains("Last success: 2 d 0 h ago"));
    assert!(t.contains("(24 h): 0.0%") && t.contains("stage: 3 (handshake)"));

    // Only unknown results: no percentage of success, coverage zero.
    check(c, 1, now - 60_000, "inconclusive", 4, None);
    check(c, 1, now - 50_000, "waiting", 1, None);
    check(c, 1, now - 40_000, "unsupported", 1, None);
    let t = card(1);
    assert!(t.contains("(24 h): —") && t.contains("Attempts: 3 · Coverage: 0.0%"));
    assert!(t.contains("⚪ Not supported") && !t.contains("Failed at stage") && !t.contains("🟢"));

    // One failure in 2001 never rounds up to 100%.
    for n in 0..2000 {
        check(c, 2, now - 1_000_000 - n, "verified", 5, Some(10.0));
    }
    check(c, 2, now - 5_000_000, "traffic_failed", 4, None);
    assert!(card(2).contains("(24 h): 99.9%"));

    // The certificate warning stays while later checks fail earlier.
    check(c, 3, now - 60_000, "verified", 5, Some(10.0));
    assert!(!card(3).contains("Certificate"));
    c.execute(
        "UPDATE config_tests SET cert_unverified = 1 WHERE config_id = ?1",
        [cid(3)],
    )
    .unwrap();
    assert!(card(3).contains("🟢 Working") && card(3).contains("⚠️ Certificate not verified"));
    check(c, 3, now - 30_000, "resolve_failed", 2, None);
    let t = card(3);
    assert!(t.contains("🔴 DNS lookup failed") && t.contains("⚠️ Certificate not verified"));
}

#[test]
fn config_card_pages_reach_every_entry_with_distinct_labels() {
    let long = "A very long configuration name that goes on";
    let names = [
        "Germany",
        "Germany",
        "Germany 1",
        "",
        long,
        long,
        "Poland",
        "France",
        "Spain",
        "Italy",
        "Finland",
        "Norway",
    ];
    let (_d, db) = configs_db(&names);
    let c = db.connection();
    let first = cid(0);
    let (mut key, mut seen, mut sizes) = ("m:subs".to_string(), vec![], vec![]);
    loop {
        let (text, kb) = screen(c, &key, "obs", 10, Lang::En);
        assert!(text.starts_with("Germany · 00aa\n"), "{text}");
        let b = config_buttons(&kb, &first);
        sizes.push(b.len());
        seen.extend(b);
        for r in kb["inline_keyboard"].as_array().unwrap() {
            for b in r.as_array().unwrap() {
                let d = b["callback_data"].as_str().unwrap();
                assert!(d.len() <= 64);
                let cb = json!({"callback_query": {"id": "q", "from": {"id": CHAT}, "data": d,
                    "message": {"message_id": 7, "chat": {"id": CHAT, "type": "private"}}}});
                assert!(authorized_callback(&cb, CHAT).is_some(), "{d}");
            }
        }
        let rows = kb["inline_keyboard"].as_array().unwrap().clone();
        // Refresh keeps the item and the page.
        let refresh = rows.last().unwrap()[0]["callback_data"].as_str().unwrap();
        assert_eq!(screen(c, refresh, "obs", 10, Lang::En).1, kb);
        let next = rows[rows.len() - 2].as_array().unwrap().iter();
        match next.clone().find(|b| b["text"] == "Next ›") {
            Some(b) => key = b["callback_data"].as_str().unwrap().to_string(),
            None => break,
        }
    }
    assert_eq!(sizes, [4, 4, 3], "an odd last page");
    let labels: std::collections::HashSet<_> = seen.iter().map(|x| &x.0).collect();
    let ids: std::collections::HashSet<_> = seen.iter().map(|x| &x.1).collect();
    assert_eq!((labels.len(), ids.len()), (11, 11), "{seen:?}");
    // Only real duplicates get an ID.
    assert_eq!(seen[0].0, "Germany · 01aa");
    assert_eq!(seen[1].0, "Germany 1");
    assert_eq!(seen[2].0, "VLESS #03aabb", "an empty name");
    assert!(seen[3].0.starts_with("A very long") && seen[3].0.ends_with("… · 04aa"));

    // Choosing an entry stays on its page; a page that no longer exists
    // falls back to the last one, and nonsense to the first.
    assert!(seen[5].1.ends_with(":1"));
    let (_, kb) = screen(c, &format!("cfg:{first}:999"), "obs", 10, Lang::En);
    assert_eq!(config_buttons(&kb, &first).len(), 3);
    let (_, kb) = screen(c, &format!("cfg:{first}:x"), "obs", 10, Lang::En);
    assert_eq!(config_buttons(&kb, &first).len(), 4);
}

#[test]
fn config_names_never_leak_links_or_keys() {
    let bad = [
        "vless://b831381d-6324-4d53-ad4f-8cda48b30811@h.example:443",
        "user:pass@h.example",
        "panel.example/sub/abc",
        "b831381d-6324-4d53-ad4f-8cda48b30811",
        "k c2VjcmV0LXN5bnRoZXRpYy1rZXk=c2Vj",
        "\u{202e}\u{200b}",
    ];
    let (_d, db) = configs_db(&bad);
    for i in 0..bad.len() {
        let (text, kb) = screen(
            db.connection(),
            &format!("cfg:{}:0", cid(i)),
            "o",
            10,
            Lang::En,
        );
        assert!(
            text.starts_with(&format!("VLESS #{}\n", &cid(i)[..6])),
            "{text}"
        );
        let all = format!("{text}{kb}");
        for s in ["example", "pass", "b831", "c2Vj", "\u{202e}"] {
            assert!(!all.contains(s), "{s}: {all}");
        }
    }
    let (_d, db) = configs_db(&["Germany-Frankfurt-Premium-01", "🇩🇪 <b>DE</b> & Co"]);
    let c = db.connection();
    let (t, kb) = screen(c, "m:subs", "o", 10, Lang::En);
    assert!(t.starts_with("Germany-Frankfurt-Premium-01\n"));
    assert_eq!(config_buttons(&kb, &cid(0))[0].0, "🇩🇪 bDE/b & Co");
}

#[tokio::test]
async fn config_buttons_edit_one_message_and_only_for_the_owner() {
    let _g = SERIAL.lock().await;
    let st = fake();
    let (_d, b, s) = bot();
    add_configs(lock(&b.db).connection(), &["Finland", "France"]);
    let press = |id: i64, from: i64, data: &str| {
        json!({"update_id": id, "callback_query": {"id": format!("q{id}"), "from": {"id": from}, "data": data,
            "message": {"message_id": 7, "chat": {"id": from, "type": "private"}}}})
    };
    let (sent, edits) = {
        let mut g = st.lock().unwrap();
        g.mode.clear();
        g.updates = vec![
            msg(10, "/subs", CHAT, CHAT, "private", 0, false),
            msg(11, "/subs", 9, 9, "private", 0, false),
            press(12, 9, "m:subs"),
            press(13, CHAT, "m:subs"),
            press(14, CHAT, &format!("cfg:{}:0", cid(1))),
            press(15, CHAT, "cfg:<b>:0"),
        ];
        (g.sent.len(), g.edits.len())
    };
    b.poll_once(&s, &tok(), 0).await.unwrap();
    {
        let g = st.lock().unwrap();
        let (new, ed) = (&g.sent[sent..], &g.edits[edits..]);
        assert_eq!(new.len(), 1, "one answer, to the owner: {new:?}");
        assert!(new[0]["chat_id"] == CHAT && new[0]["reply_markup"].is_object());
        assert!(new[0].get("parse_mode").is_none(), "plain text");
        assert_eq!(ed.len(), 2, "{ed:?}");
        assert!(
            ed.iter()
                .all(|e| e["message_id"] == 7 && e["chat_id"] == CHAT)
        );
        assert!(ed[0]["text"].as_str().unwrap().starts_with("Finland\n"));
        assert!(ed[1]["text"].as_str().unwrap().starts_with("France\n"));
    }
    // Telegram refuses an identical edit: no second message appears.
    {
        let mut g = st.lock().unwrap();
        g.mode = "unchanged".into();
        g.updates = vec![press(16, CHAT, &format!("cfg:{}:0", cid(1)))];
    }
    b.poll_once(&s, &tok(), 0).await.unwrap();
    let mut g = st.lock().unwrap();
    g.mode.clear();
    g.updates.clear();
    assert_eq!((g.sent.len(), g.edits.len()), (sent + 1, edits + 3));
}

fn event(id: i64, kind: &str, rule: &str, resource: &str) -> crate::incidents::Payload {
    crate::incidents::Payload {
        kind: kind.into(),
        incident: (id > 0).then(|| format!("INC-{id}")),
        rule: rule.into(),
        resource: resource.into(),
        severity: "warning".into(),
        observer: "test".into(),
        at_ms: UnixMillis::now().0,
        opened_ms: None,
        evidence: None,
        number: None,
        text: None,
        source: None,
        explanation: None,
    }
}

#[test]
fn delayed_alerts_are_grouped_by_type_and_recovery() {
    use crate::incidents::messages::backlog;
    let items = [
        event(1, "open", "node_traffic", "Node France · Amie"),
        event(4, "open", "host_cpu", "CPU"),
        event(2, "open", "node_traffic", "Node Finland · Amie"),
        event(3, "recover", "node_traffic", "Node Poland · Amie"),
    ];
    let (en, n) = backlog(&items, Lang::En, 3600);
    assert_eq!(n, 4);
    assert_eq!(
        en,
        "📉 Node traffic dropped × 2\n• France · Amie · INC-1\n• Finland · Amie · INC-2\n\n\
         🔥 CPU under sustained load × 1\n• CPU · INC-4\n\n\
         🟢 Node traffic is back to normal × 1\n• Poland · Amie · INC-3"
    );
    let (fa, _) = backlog(&items, Lang::Fa, 3600);
    assert!(fa.contains("📉 ترافیک نود افت کرد × 2\n• France") && fa.contains("برگشت × 1"));

    // Too many for one message: a prefix, in order, within the limit.
    let long = format!("Node {} · {}", "😀".repeat(70), "P".repeat(79));
    let many: Vec<_> = (1..=100)
        .map(|i| event(i, "open", "node_down", &long))
        .collect();
    let (text, n) = backlog(&many, Lang::En, 3600);
    assert!(
        n > 10 && n < 100 && text.encode_utf16().count() <= 3600,
        "{n}"
    );
    assert!(text.contains(&format!("× {n}\n")) && text.contains(&format!("INC-{n}")));
    assert!(text.contains(&"P".repeat(40)), "the panel is still named");
}

#[tokio::test]
async fn delayed_alerts_are_delivered_once_in_one_message() {
    let _g = SERIAL.lock().await;
    let st = fake();
    let (_d, b, s) = bot();
    st.lock().unwrap().mode.clear();
    let now = UnixMillis::now().0;
    let old = now - 60 * 60_000;
    let sent = || st.lock().unwrap().sent.len();
    let last = || {
        let g = st.lock().unwrap();
        g.sent.last().unwrap()["text"].as_str().unwrap().to_string()
    };
    let mode = |m: &str| st.lock().unwrap().mode = m.into();
    let sql = |q: &str| lock(&b.db).connection().execute(q, []).unwrap();
    let queue = |id: i64, p: &crate::incidents::Payload, at: i64| {
        let g = lock(&b.db);
        let c = g.connection();
        c.execute(
            "INSERT OR IGNORE INTO incidents(id, key, rule, resource, severity, state, opened_ms, open_evidence, last_evidence, policy_version) VALUES (?1, 'k' || ?1, 'node_down', 'r', 'warning', 'resolved', 1, '{}', '{}', 1)",
            [id],
        )
        .unwrap();
        let mut p = p.clone();
        p.at_ms = at;
        let key = format!("{}-{id}-{at}", p.kind);
        assert!(crate::incidents::enqueue(c, &key, (id > 0).then_some(id), &p, at).unwrap());
    };
    let states = || -> Vec<String> {
        let mut v: Vec<_> = crate::incidents::outbox(lock(&b.db).connection(), 50)
            .unwrap()
            .into_iter()
            .map(|o| o.state)
            .collect();
        v.reverse();
        v
    };
    let node = |id: i64, kind: &str| event(id, kind, "node_down", &format!("Node N{id} · Amie"));

    // Three openings, the recovery of the first, an old report and a live
    // alert. The entries are in different retry pauses.
    for id in 1..=3 {
        queue(id, &node(id, "open"), old);
    }
    queue(1, &node(1, "recover"), old + 1);
    let mut report = event(0, "digest", "", "");
    report.text = Some("1|2|3|100|4|5".into());
    queue(0, &report, old);
    queue(4, &node(4, "open"), now);
    lock(&b.db)
        .connection()
        .execute(
            "UPDATE outbox SET attempts = 3, last_error = 'x', next_ms = ?1 WHERE incident_id IN (2, 3)",
            [now + 600_000],
        )
        .unwrap();
    // One of them is silenced: it keeps waiting.
    lock(&b.db)
        .connection()
        .execute(
            "UPDATE incidents SET silence_until_ms = ?1 WHERE id = 3",
            [now + 600_000],
        )
        .unwrap();

    // Refused: nothing is marked delivered, and the group stays together.
    let n = sent();
    mode("refused");
    b.send_due(&s, &tok()).await;
    assert!(states().iter().all(|x| x == "pending"), "{:?}", states());
    let next: Vec<i64> = {
        let ob = crate::incidents::outbox(lock(&b.db).connection(), 50).unwrap();
        ob.iter()
            .filter(|o| matches!(o.incident_id, Some(1 | 2)))
            .map(|o| o.next_ms)
            .collect()
    };
    assert_eq!(next.len(), 3);
    assert!(next.iter().all(|x| *x == next[0] && *x > now), "{next:?}");
    // The backlog's pause does not hold up the report and the live alert.
    mode("");
    b.send_due(&s, &tok()).await;
    assert!(last().contains("Daily summary"));
    b.send_due(&s, &tok()).await;
    assert!(last().starts_with("🔴 Node disconnected\n\n") && last().contains("INC-4"));
    assert_eq!(sent(), n + 2);

    // Rate limited, then confirmed: one message, no repeats.
    sql("UPDATE outbox SET next_ms = 0 WHERE incident_id = 1 AND kind = 'open'");
    mode("ratelimit");
    assert_eq!(b.send_due(&s, &tok()).await, Duration::from_secs(7));
    assert_eq!(states()[..4], ["pending"; 4]);
    mode("");
    sql("UPDATE outbox SET next_ms = 0 WHERE incident_id = 1 AND kind = 'open'");
    b.send_due(&s, &tok()).await;
    assert_eq!(
        last(),
        "📬 Delayed alerts\n\n🔴 Node disconnected × 2\n• N1 · Amie · INC-1\n• N2 · Amie · INC-2\n\n\
         🟢 Node is back online × 1\n• N1 · Amie · INC-1"
    );
    assert_eq!(
        states(),
        [
            "grouped",
            "grouped",
            "pending",
            "grouped",
            "delivered",
            "delivered"
        ]
    );
    b.send_due(&s, &tok()).await;
    assert_eq!(sent(), n + 3, "nothing is repeated");

    // The silence ends: a single delayed alert keeps its full message.
    sql("UPDATE incidents SET silence_until_ms = NULL");
    sql("UPDATE outbox SET next_ms = 0 WHERE state = 'pending'");
    b.send_due(&s, &tok()).await;
    assert!(last().starts_with("🔴 Node disconnected\n\n") && last().contains("INC-3"));

    // No answer after sending: all entries of the request are uncertain and
    // none is sent again.
    for id in 5..=6 {
        queue(id, &node(id, "open"), old);
    }
    mode("hang");
    let n = sent();
    b.send_due(&s, &tok()).await;
    mode("");
    assert_eq!(states()[6..], ["uncertain", "uncertain"]);
    b.send_due(&s, &tok()).await;
    assert_eq!(sent(), n);
}
