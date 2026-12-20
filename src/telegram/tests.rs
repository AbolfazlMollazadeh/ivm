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

fn tok() -> SecretString {
    SecretString::new("123:SYNTHETIC")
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
        setup(&SecretString::new("bad"), CHAT, "o", Lang::En).await,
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
