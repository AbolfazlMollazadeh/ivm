//! Controlled integration tests against a fake HTTPS panel that speaks the
//! documented 3X-UI and Marzban contracts. Fixtures are synthetic.

use super::http::Origin;
use super::*;
use std::sync::atomic::{AtomicU32, Ordering};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

#[derive(Clone, Copy, PartialEq)]
enum Flavor {
    Xui2,
    Xui3,
    MarzbanNew,
    MarzbanOld,
    Hang,
    Redirect,
    Generic,
    Alireza,
}

struct Fake {
    flavor: Flavor,
    base: &'static str,
    /// Session generation: bumping it invalidates issued cookies/tokens.
    generation: AtomicU32,
    password: Mutex<String>,
    seen: Mutex<Vec<(String, String, String)>>, // method, path, body
}

struct Running {
    url: String,
    ca_pem: String,
    fake: Arc<Fake>,
    _dir: tempfile::TempDir,
}

async fn start(flavor: Flavor, base: &'static str) -> Running {
    let dir = tempfile::tempdir().unwrap();
    let lab = crate::tls::generate_lab(
        dir.path(),
        "127.0.0.1",
        &dir.path().join("s.pem"),
        &dir.path().join("s.key"),
    )
    .unwrap();
    let certs: Vec<_> = crate::pem::certs(&mut std::fs::read(&lab.server_cert).unwrap().as_slice())
        .collect::<Result<_, _>>()
        .unwrap();
    let key = crate::pem::private_key(&mut std::fs::read(&lab.server_key).unwrap().as_slice())
        .unwrap()
        .unwrap();
    let cfg = rustls::ServerConfig::builder_with_provider(crate::tls::provider())
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_no_client_auth()
        .with_single_cert(certs, key)
        .unwrap();
    let acceptor = tokio_rustls::TlsAcceptor::from(Arc::new(cfg));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let fake = Arc::new(Fake {
        flavor,
        base,
        generation: AtomicU32::new(1),
        password: Mutex::new("s3cret pass&=".into()),
        seen: Mutex::new(vec![]),
    });
    let f2 = fake.clone();
    tokio::spawn(async move {
        loop {
            let Ok((tcp, _)) = listener.accept().await else {
                return;
            };
            let acceptor = acceptor.clone();
            let f = f2.clone();
            tokio::spawn(async move {
                let Ok(mut s) = acceptor.accept(tcp).await else {
                    return;
                };
                let mut buf = Vec::new();
                let mut chunk = [0u8; 4096];
                let head_end = loop {
                    let Ok(n) = s.read(&mut chunk).await else {
                        return;
                    };
                    if n == 0 {
                        return;
                    }
                    buf.extend_from_slice(&chunk[..n]);
                    if let Some(i) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                        break i + 4;
                    }
                };
                let head = String::from_utf8_lossy(&buf[..head_end]).to_string();
                let len: usize = head
                    .lines()
                    .find_map(|l| {
                        l.to_ascii_lowercase()
                            .strip_prefix("content-length:")
                            .map(|v| v.trim().parse().unwrap_or(0))
                    })
                    .unwrap_or(0);
                while buf.len() < head_end + len {
                    let Ok(n) = s.read(&mut chunk).await else {
                        return;
                    };
                    if n == 0 {
                        break;
                    }
                    buf.extend_from_slice(&chunk[..n]);
                }
                let body = String::from_utf8_lossy(&buf[head_end..]).to_string();
                let mut first = head.lines().next().unwrap_or("").split(' ');
                let method = first.next().unwrap_or("").to_string();
                let path = first.next().unwrap_or("").to_string();
                let header = |name: &str| {
                    head.lines().find_map(|l| {
                        let (k, v) = l.split_once(':')?;
                        k.eq_ignore_ascii_case(name).then(|| v.trim().to_string())
                    })
                };
                lock(&f.seen).push((method.clone(), path.clone(), body.clone()));
                if f.flavor == Flavor::Hang {
                    tokio::time::sleep(Duration::from_secs(60)).await;
                    return;
                }
                let (code, extra, out) = f.respond(
                    &method,
                    &path,
                    &body,
                    header("cookie"),
                    header("authorization"),
                    header("x-api-key"),
                );
                let resp = format!(
                    "HTTP/1.1 {code} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n{extra}\r\n{out}",
                    out.len()
                );
                let _ = s.write_all(resp.as_bytes()).await;
                let _ = s.shutdown().await;
            });
        }
    });
    Running {
        url: format!("https://127.0.0.1:{port}{base}"),
        ca_pem: std::fs::read_to_string(&lab.ca_cert).unwrap(),
        fake,
        _dir: dir,
    }
}

const NOW_PLUS: i64 = 4_102_444_800_000; // 2100-01-01
const XUI_LIST: &str = r#"{"success":true,"msg":"","obj":[
 {"id":1,"remark":"a","port":443,"protocol":"vless","enable":true,"up":1000,"down":5000,"total":0,"expiryTime":0,
  "clientStats":[
   {"id":1,"inboundId":1,"email":"active1","enable":true,"up":10,"down":20,"total":0,"expiryTime":0},
   {"id":2,"inboundId":1,"email":"off1","enable":false,"up":0,"down":0,"total":0,"expiryTime":0},
   {"id":3,"inboundId":1,"email":"old1","enable":true,"up":0,"down":0,"total":0,"expiryTime":1000},
   {"id":4,"inboundId":1,"email":"full1","enable":true,"up":600,"down":500,"total":1000,"expiryTime":NOWPLUS}
  ]},
 {"id":2,"remark":"b","port":8443,"protocol":"trojan","enable":true,"up":7,"down":3,"total":0,"expiryTime":0,
  "clientStats":[
   {"id":5,"inboundId":2,"email":"delayed1","enable":true,"up":0,"down":0,"total":0,"expiryTime":-86400000},
   {"id":6,"inboundId":2,"email":"active1","enable":true,"up":1,"down":1,"total":0,"expiryTime":0}
  ]},
 {"id":3,"remark":"c","port":9000,"protocol":"vmess","enable":false,"up":0,"down":0,"clientStats":null}
]}"#;

impl Fake {
    fn token(&self) -> String {
        format!("gen{}", self.generation.load(Ordering::SeqCst))
    }

    fn respond(
        &self,
        method: &str,
        path: &str,
        body: &str,
        cookie: Option<String>,
        auth: Option<String>,
        apikey: Option<String>,
    ) -> (u16, String, String) {
        // Alireza X-UI: the same model under its own documented routes; the
        // 3X-UI routes must NOT exist there.
        let mut flavor = self.flavor;
        let mapped;
        let path = if flavor == Flavor::Alireza {
            flavor = Flavor::Xui2;
            let rel = path.strip_prefix(self.base).unwrap_or("");
            mapped = match rel {
                "xui/API/inbounds/" => format!("{}panel/api/inbounds/list", self.base),
                "xui/API/inbounds/onlines" => format!("{}panel/api/inbounds/onlines", self.base),
                "xui/API/server/status" => format!("{}panel/api/server/status", self.base),
                "login" => format!("{}login", self.base),
                _ => "/nowhere".into(),
            };
            mapped.as_str()
        } else {
            path
        };
        let Some(rel) = path.strip_prefix(self.base) else {
            return (404, String::new(), "404 page not found".into());
        };
        let pw_ok = body.contains(&format!(
            "password={}",
            super::http_form_for_tests(&lock(&self.password))
        )) && body.contains("username=admin");
        let authed = cookie.as_deref() == Some(&format!("3x-ui={}", self.token()))
            || auth.as_deref() == Some(&format!("Bearer {}", self.token()))
            || auth.as_deref() == Some("Bearer api-token-v3");
        match (flavor, method, rel) {
            (Flavor::Generic, "GET", "api/v2/stats") if apikey.as_deref() == Some("gen-key") => (
                200,
                String::new(),
                if lock(&self.password).as_str() == "drift" {
                    r#"{"data":{"users":{"total":"ten"}}}"#.into()
                } else {
                    r#"{"data":{"users":{"total":10,"active":7,"online":3,"expired":null}},"traffic":{"up":5,"down":6},"version":"9.1"}"#.into()
                },
            ),
            (Flavor::Generic, "GET", "api/v2/nodes") if apikey.as_deref() == Some("gen-key") => (200, String::new(), r#"{"count":4,"up":3.0}"#.into()),
            (Flavor::Generic, _, _) => (401, String::new(), r#"{"error":"unauthorized"}"#.into()),
            (Flavor::Redirect, _, _) => (302, "Location: https://elsewhere.example/\r\n".into(), String::new()),
            (Flavor::Xui2 | Flavor::Xui3, "POST", "login") => {
                if pw_ok {
                    (200, format!("Set-Cookie: 3x-ui={}; Path=/; HttpOnly\r\n", self.token()), r#"{"success":true,"msg":"Login Successfully","obj":null}"#.into())
                } else {
                    (200, String::new(), r#"{"success":false,"msg":"Invalid username or password","obj":null}"#.into())
                }
            }
            (Flavor::Xui2 | Flavor::Xui3, _, _) if !authed => (404, String::new(), "404 page not found".into()),
            (Flavor::Xui2 | Flavor::Xui3, "GET", "panel/api/inbounds/list") => {
                (200, String::new(), XUI_LIST.replace("NOWPLUS", &NOW_PLUS.to_string()))
            }
            (Flavor::Xui2, "POST", "panel/api/inbounds/onlines") => {
                (200, String::new(), r#"{"success":true,"msg":"","obj":["active1","delayed1"]}"#.into())
            }
            (Flavor::Xui2, "GET", "panel/api/server/status") => (200, String::new(), r#"{"success":true,"msg":"","obj":{"cpu":12.5,"cpuCores":4,"mem":{"current":512,"total":2048},"xray":{"state":"running","errorMsg":"","version":"25.1.1"},"uptime":1234}}"#.into()),
            (Flavor::Xui3, "GET", "panel/api/server/status") => (200, String::new(), r#"{"success":true,"obj":{"cpu":3.0,"cpuCores":2,"mem":null,"xray":null,"panelVersion":"3.1.0","resourceScope":"host","sampleAgeMillis":125,"unavailableMetrics":["mem"]}}"#.into()),
            (Flavor::MarzbanNew | Flavor::MarzbanOld, "POST", "api/admin/token") => {
                if pw_ok && body.contains("grant_type=password") {
                    (200, String::new(), format!(r#"{{"access_token":"{}","token_type":"bearer"}}"#, self.token()))
                } else {
                    (401, String::new(), r#"{"detail":"Incorrect username or password"}"#.into())
                }
            }
            (Flavor::MarzbanNew | Flavor::MarzbanOld, _, _) if !authed => (401, String::new(), r#"{"detail":"Could not validate credentials"}"#.into()),
            (Flavor::MarzbanNew, "GET", "api/system") => (200, String::new(), r#"{"version":"0.8.4","mem_total":4000,"mem_used":1000,"cpu_cores":2,"cpu_usage":40.0,"total_user":50,"online_users":7,"users_active":40,"users_on_hold":2,"users_disabled":3,"users_expired":4,"users_limited":1,"incoming_bandwidth":111,"outgoing_bandwidth":222,"incoming_bandwidth_speed":0,"outgoing_bandwidth_speed":0}"#.into()),
            (Flavor::MarzbanOld, "GET", "api/system") => (200, String::new(), r#"{"version":"0.4.9","mem_total":4000,"mem_used":3000,"cpu_cores":2,"cpu_usage":5.0,"total_user":9,"users_active":8,"incoming_bandwidth":1,"outgoing_bandwidth":2,"incoming_bandwidth_speed":0,"outgoing_bandwidth_speed":0}"#.into()),
            (Flavor::MarzbanNew | Flavor::MarzbanOld, "GET", "api/core") => (200, String::new(), r#"{"version":"1.8.4","started":true,"logs_websocket":"/api/core/logs"}"#.into()),
            (Flavor::MarzbanNew, "GET", "api/nodes") => (200, String::new(), r#"[{"id":1,"name":"de","address":"x","status":"connected"},{"id":2,"name":"nl","address":"y","status":"error"}]"#.into()),
            (Flavor::MarzbanOld, "GET", "api/nodes") => (403, String::new(), r#"{"detail":"You're not allowed"}"#.into()),
            _ => (404, String::new(), r#"{"detail":"Not Found"}"#.into()),
        }
    }
}

fn pw() -> Credentials {
    Credentials::Password {
        username: "admin".into(),
        password: SecretString::new("s3cret pass&="),
    }
}

fn ops(o: &ReadOutcome) -> Vec<String> {
    o.ops
        .iter()
        .map(|r| {
            format!(
                "{} {} {}",
                r.method,
                r.path,
                r.status.map_or("-".into(), |s| s.to_string())
            )
        })
        .collect()
}

#[tokio::test]
async fn xui_2x_password_flow_reads_distinct_counts() {
    let p = start(Flavor::Xui2, "/hidden/base/").await;
    let origin = Origin::parse(&p.url).unwrap();
    let mut s = Session::default();
    let o = read(
        PanelKind::ThreeXui,
        &origin,
        Some(&p.ca_pem),
        &pw(),
        &mut s,
        None,
        &lo(),
    )
    .await;
    let snap = o.result.as_ref().expect("read");
    // active1 (deduplicated across inbounds), delayed1 -> active; off1
    // disabled; old1 expired; full1 limited.
    assert_eq!(
        snap.users,
        Users {
            total: Some(5),
            active: Some(2),
            disabled: Some(1),
            expired: Some(1),
            limited: Some(1),
            on_hold: None,
            online: Some(2),
        }
    );
    assert_eq!(
        snap.traffic.as_ref().map(|t| (t.up_bytes, t.down_bytes)),
        Some((1007, 5003))
    );
    let host = snap.remote_host.as_ref().unwrap();
    assert_eq!((host.cpu_pct, host.mem_pct), (Some(12.5), Some(25.0)));
    assert_eq!(snap.core_running, Some(true));
    assert_eq!(snap.core_version.as_deref(), Some("25.1.1"));
    assert!(snap.version.is_none());
    assert!(
        snap.unavailable
            .iter()
            .any(|u| u.starts_with("panel version"))
    );
    assert_eq!(
        ops(&o),
        [
            "POST login 200",
            "GET panel/api/inbounds/list 200",
            "POST panel/api/inbounds/onlines 200",
            "GET panel/api/server/status 200"
        ]
    );
    // Every request went to the base path; the password went only to login.
    let seen = lock(&p.fake.seen).clone();
    assert!(
        seen.iter()
            .all(|(_, path, _)| path.starts_with("/hidden/base/"))
    );
    assert!(
        seen.iter()
            .skip(1)
            .all(|(_, _, body)| !body.contains("s3cret") && !body.contains("pass"))
    );

    // The session is reused on the next read: no second login.
    let o = read(
        PanelKind::ThreeXui,
        &origin,
        Some(&p.ca_pem),
        &pw(),
        &mut s,
        None,
        &lo(),
    )
    .await;
    assert!(o.result.is_ok());
    assert!(!ops(&o).iter().any(|x| x.starts_with("POST login")));
}

#[tokio::test]
async fn xui_session_expiry_logs_in_once_and_never_loops() {
    let p = start(Flavor::Xui2, "/b/").await;
    let origin = Origin::parse(&p.url).unwrap();
    let mut s = Session::default();
    assert!(
        read(
            PanelKind::ThreeXui,
            &origin,
            Some(&p.ca_pem),
            &pw(),
            &mut s,
            None,
            &lo()
        )
        .await
        .result
        .is_ok()
    );
    p.fake.generation.fetch_add(1, Ordering::SeqCst); // panel restarted
    let o = read(
        PanelKind::ThreeXui,
        &origin,
        Some(&p.ca_pem),
        &pw(),
        &mut s,
        None,
        &lo(),
    )
    .await;
    assert!(o.result.is_ok());
    assert_eq!(
        &ops(&o)[..3],
        [
            "GET panel/api/inbounds/list 404",
            "POST login 200",
            "GET panel/api/inbounds/list 200"
        ]
    );
    // Password changed upstream: one failed re-login, then stop.
    p.fake.generation.fetch_add(1, Ordering::SeqCst);
    *lock(&p.fake.password) = "rotated".into();
    let o = read(
        PanelKind::ThreeXui,
        &origin,
        Some(&p.ca_pem),
        &pw(),
        &mut s,
        None,
        &lo(),
    )
    .await;
    assert_eq!(o.result.as_ref().unwrap_err(), &PanelError::BadCredentials);
    assert_eq!(
        ops(&o),
        ["GET panel/api/inbounds/list 404", "POST login 200"]
    );
}

#[tokio::test]
async fn xui_v3_token_flow_marks_missing_fields_unavailable() {
    let p = start(Flavor::Xui3, "/").await;
    let origin = Origin::parse(&p.url).unwrap();
    let mut s = Session::default();
    let creds = Credentials::Token(SecretString::new("api-token-v3"));
    let o = read(
        PanelKind::ThreeXui,
        &origin,
        Some(&p.ca_pem),
        &creds,
        &mut s,
        None,
        &lo(),
    )
    .await;
    let snap = o.result.as_ref().expect("read");
    assert_eq!(snap.version.as_deref(), Some("3.1.0"));
    assert_eq!(snap.users.online, None);
    assert!(snap.unavailable.iter().any(|u| u.starts_with("online")));
    assert_eq!(snap.remote_host.as_ref().unwrap().mem_pct, None);
    assert!(!ops(&o).iter().any(|x| x.contains("login")));
    // A rejected token is bad credentials, not an endless refresh.
    let bad = Credentials::Token(SecretString::new("wrong"));
    let o = read(
        PanelKind::ThreeXui,
        &origin,
        Some(&p.ca_pem),
        &bad,
        &mut Session::default(),
        None,
        &lo(),
    )
    .await;
    assert_eq!(o.result.unwrap_err(), PanelError::BadCredentials);
    assert_eq!(o.ops.len(), 1);
}

#[tokio::test]
async fn failures_are_classified() {
    let p = start(Flavor::Xui2, "/real/").await;
    // Wrong password.
    let wrong = Credentials::Password {
        username: "admin".into(),
        password: SecretString::new("nope"),
    };
    let o = read(
        PanelKind::ThreeXui,
        &Origin::parse(&p.url).unwrap(),
        Some(&p.ca_pem),
        &wrong,
        &mut Session::default(),
        None,
        &lo(),
    )
    .await;
    assert_eq!(o.result.clone().unwrap_err(), PanelError::BadCredentials);
    assert_eq!(ops(&o), ["POST login 200"]);
    // Wrong base path.
    let other = p.url.replace("/real/", "/");
    let o = read(
        PanelKind::ThreeXui,
        &Origin::parse(&other).unwrap(),
        Some(&p.ca_pem),
        &pw(),
        &mut Session::default(),
        None,
        &lo(),
    )
    .await;
    assert_eq!(o.result.unwrap_err().kind(), "unsupported_version");
    // Private CA not provided: the system roots do not trust it.
    let o = read(
        PanelKind::ThreeXui,
        &Origin::parse(&p.url).unwrap(),
        None,
        &pw(),
        &mut Session::default(),
        None,
        &lo(),
    )
    .await;
    assert_eq!(
        o.result.unwrap_err(),
        PanelError::Certificate("cert_untrusted".into())
    );
    // Redirects are not followed.
    let r = start(Flavor::Redirect, "/").await;
    let o = read(
        PanelKind::ThreeXui,
        &Origin::parse(&r.url).unwrap(),
        Some(&r.ca_pem),
        &pw(),
        &mut Session::default(),
        None,
        &lo(),
    )
    .await;
    assert_eq!(o.result.unwrap_err(), PanelError::Redirect);
    assert_eq!(lock(&r.fake.seen).len(), 1);
    // Wrong panel type: a Marzban adapter against 3X-UI.
    let o = read(
        PanelKind::Marzban,
        &Origin::parse(&p.url).unwrap(),
        Some(&p.ca_pem),
        &pw(),
        &mut Session::default(),
        None,
        &lo(),
    )
    .await;
    assert_eq!(o.result.unwrap_err().kind(), "unsupported_version");
}

#[tokio::test]
async fn marzban_new_and_old_releases() {
    let p = start(Flavor::MarzbanNew, "/").await;
    let origin = Origin::parse(&p.url).unwrap();
    let o = read(
        PanelKind::Marzban,
        &origin,
        Some(&p.ca_pem),
        &pw(),
        &mut Session::default(),
        None,
        &lo(),
    )
    .await;
    let snap = o.result.as_ref().expect("read");
    assert_eq!(
        snap.users,
        Users {
            total: Some(50),
            active: Some(40),
            disabled: Some(3),
            expired: Some(4),
            limited: Some(1),
            on_hold: Some(2),
            online: Some(7)
        }
    );
    assert_eq!(
        snap.nodes,
        Some(Nodes {
            total: 2,
            connected: 1
        })
    );
    assert_eq!(snap.version.as_deref(), Some("0.8.4"));
    assert_eq!(snap.remote_host.as_ref().unwrap().mem_pct, Some(25.0));
    assert_eq!(
        ops(&o),
        [
            "POST api/admin/token 200",
            "GET api/system 200",
            "GET api/core 200",
            "GET api/nodes 200"
        ]
    );

    let p = start(Flavor::MarzbanOld, "/").await;
    let o = read(
        PanelKind::Marzban,
        &Origin::parse(&p.url).unwrap(),
        Some(&p.ca_pem),
        &pw(),
        &mut Session::default(),
        None,
        &lo(),
    )
    .await;
    let snap = o.result.as_ref().expect("read");
    assert_eq!(snap.users.online, None, "never zero for a missing field");
    assert_eq!(snap.users.disabled, None);
    assert!(snap.nodes.is_none());
    assert!(
        snap.unavailable
            .iter()
            .any(|u| u.starts_with("nodes: listing nodes needs a sudo admin"))
    );
    // Expired token with token-only credentials: bad credentials, one request.
    let o = read(
        PanelKind::Marzban,
        &Origin::parse(&p.url).unwrap(),
        Some(&p.ca_pem),
        &Credentials::Token(SecretString::new("stale")),
        &mut Session::default(),
        None,
        &lo(),
    )
    .await;
    assert_eq!(o.result.unwrap_err(), PanelError::BadCredentials);
    assert_eq!(o.ops.len(), 1);
}

#[tokio::test]
async fn allowlist_refuses_unlisted_operations() {
    let mut c = http::Client::new(
        Origin::parse("https://127.0.0.1:1/").unwrap(),
        None,
        xui::ALLOWED,
    )
    .unwrap();
    for (m, p) in [
        ("POST", "panel/api/inbounds/add"),
        ("POST", "panel/api/inbounds/resetAllTraffics"),
        ("GET", "login"),
    ] {
        let e = c.send(m, p, http::Body::Empty).await.err().unwrap();
        assert_eq!(e.kind(), "refused", "{m} {p}");
    }
    assert!(c.log.is_empty(), "nothing was sent");
    // The declared operations contain no mutating verb.
    for a in xui::ALLOWED.iter().chain(marzban::ALLOWED) {
        let p = a.path.to_ascii_lowercase();
        for bad in [
            "add", "del", "update", "reset", "set", "import", "restart", "remove",
        ] {
            assert!(!p.split('/').any(|seg| seg.starts_with(bad)), "{}", a.path);
        }
    }
}

fn test_db() -> (tempfile::TempDir, Arc<Mutex<Db>>, Arc<MasterKey>) {
    let dir = tempfile::tempdir().unwrap();
    let db = Db::open(
        &dir.path().join("ivm.db"),
        crate::storage::OpenMode::ReadWriteMigrate,
    )
    .unwrap();
    (
        dir,
        Arc::new(Mutex::new(db)),
        Arc::new(MasterKey::from_bytes([7; 32])),
    )
}

#[tokio::test]
async fn store_seals_credentials_and_removal_deletes_them() {
    let (dir, db, key) = test_db();
    let np = NewPanel {
        kind: PanelKind::ThreeXui,
        name: "Main".into(),
        url: "https://10.0.0.5:2053/secretpath".into(),
        ca_pem: None,
        interval_s: 60,
        creds: pw(),
        spec: None,
    };
    let origin = np.validate().unwrap();
    let id = add(
        &mut lock(&db),
        &key,
        &np,
        &origin,
        Some("2.5.0"),
        UnixMillis(1),
    )
    .unwrap();
    assert!(matches!(
        add(&mut lock(&db), &key, &np, &origin, None, UnixMillis(1)),
        Err(StoreError::Duplicate(_))
    ));
    let p = list(lock(&db).connection()).unwrap().remove(0);
    assert_eq!(p.address, "https://10.0.0.5:2053/…/");
    let json = serde_json::to_string(&p).unwrap();
    assert!(
        !json.contains("secretpath") && !json.contains("secret_id"),
        "{json}"
    );
    match credentials(&lock(&db), &key, &p).unwrap() {
        Credentials::Password { username, password } => {
            assert_eq!(
                (username.as_str(), password.expose()),
                ("admin", "s3cret pass&=")
            );
        }
        Credentials::Token(_) => panic!(),
    }
    drop(db);
    let raw = std::fs::read(dir.path().join("ivm.db")).unwrap();
    assert!(
        !raw.windows(6).any(|w| w == b"s3cret"),
        "password stored in plain text"
    );
    let db = Arc::new(Mutex::new(
        Db::open(
            &dir.path().join("ivm.db"),
            crate::storage::OpenMode::ReadWriteMigrate,
        )
        .unwrap(),
    ));
    assert!(remove(&mut lock(&db), id).unwrap());
    let n: i64 = lock(&db)
        .connection()
        .query_row(
            "SELECT COUNT(*) FROM secrets WHERE purpose = 'panel-credentials'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(n, 0);
}

#[tokio::test]
async fn one_hanging_panel_does_not_delay_another() {
    let (_dir, db, key) = test_db();
    let good = start(Flavor::Xui2, "/").await;
    let hang = start(Flavor::Hang, "/").await;
    for (name, r) in [("hang", &hang), ("good", &good)] {
        let np = NewPanel {
            kind: PanelKind::ThreeXui,
            name: name.into(),
            url: r.url.clone(),
            ca_pem: Some(r.ca_pem.clone()),
            interval_s: 60,
            creds: pw(),
            spec: None,
        };
        let o = np.validate().unwrap();
        add(&mut lock(&db), &key, &np, &o, None, UnixMillis(1)).unwrap();
    }
    crate::settings::put(
        lock(&db).connection(),
        crate::subs::SETTING_ALLOW_PRIVATE,
        &lo(),
    )
    .unwrap();
    let runner = PanelRunner::new(db.clone(), key, tokio_util::sync::CancellationToken::new());
    runner.clone().dispatch().await.unwrap();
    let t0 = Instant::now();
    loop {
        let n: i64 = lock(&db)
            .connection()
            .query_row("SELECT COUNT(*) FROM panel_reads WHERE ok = 1", [], |r| {
                r.get(0)
            })
            .unwrap();
        if n == 1 {
            break;
        }
        assert!(t0.elapsed() < Duration::from_secs(5), "good panel delayed");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let ps = list(lock(&db).connection()).unwrap();
    let good_id = ps.iter().find(|p| p.name == "good").unwrap().id;
    let hang_id = ps.iter().find(|p| p.name == "hang").unwrap().id;
    assert!(
        last_good(lock(&db).connection(), good_id)
            .unwrap()
            .is_some()
    );
    assert!(
        recent_reads(lock(&db).connection(), hang_id, 5)
            .unwrap()
            .is_empty()
    );
    // The hanging read is still in flight: the next dispatch does not start
    // a second one, and the good panel is not read again before its interval.
    runner.clone().dispatch().await.unwrap();
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(lock(&hang.fake.seen).len(), 1);
    assert_eq!(lock(&good.fake.seen).len(), 4);
}

#[test]
fn backoff_grows_and_caps() {
    assert_eq!(backoff(60, 0), Duration::from_secs(60));
    assert_eq!(backoff(60, 2), Duration::from_secs(240));
    assert_eq!(backoff(60, 20), Duration::from_secs(3600));
    assert_eq!(backoff(3600, 3), Duration::from_secs(3600));
}

#[test]
fn catalog_has_thirteen_rows_with_status() {
    assert_eq!(CATALOG.len(), 13);
    let ids: Vec<_> = CATALOG.iter().map(|c| c.id).collect();
    assert_eq!(
        ids,
        [
            "T01", "T02", "T03", "T04", "T05", "T06", "T07", "T08", "T09", "T10", "T11", "T12",
            "T13"
        ]
    );
    assert!(
        CATALOG
            .iter()
            .all(|c| !c.evidence.is_empty() && !c.next_action.is_empty())
    );
    // No entry claims a live verification without an authorized live read.
    assert!(
        CATALOG
            .iter()
            .all(|c| !c.evidence.to_ascii_lowercase().contains("live-verified"))
    );
}

const SPEC: &str = r#"{
  "auth": {"kind": "header", "name": "X-Api-Key"},
  "reads": ["api/v2/stats", "api/v2/nodes"],
  "fields": {
    "total": {"read": 0, "pointer": "/data/users/total"},
    "active": {"read": 0, "pointer": "/data/users/active"},
    "online": {"read": 0, "pointer": "/data/users/online"},
    "expired": {"read": 0, "pointer": "/data/users/expired"},
    "up_bytes": {"read": 0, "pointer": "/traffic/up"},
    "down_bytes": {"read": 0, "pointer": "/traffic/down"},
    "version": {"read": 0, "pointer": "/version"},
    "nodes_total": {"read": 1, "pointer": "/count"},
    "nodes_connected": {"read": 1, "pointer": "/up"}
  },
  "online_window": "connections in the last 60 s"
}"#;

#[tokio::test]
async fn generic_adapter_maps_typed_fields_read_only() {
    let p = start(Flavor::Generic, "/x/").await;
    let origin = Origin::parse(&p.url).unwrap();
    let spec = generic::Spec::parse(SPEC).unwrap();
    let key = Credentials::Token(SecretString::new("gen-key"));
    let o = read(
        PanelKind::Generic,
        &origin,
        Some(&p.ca_pem),
        &key,
        &mut Session::default(),
        Some(&spec),
        &lo(),
    )
    .await;
    let s = o.result.as_ref().expect("read");
    assert_eq!(
        (s.users.total, s.users.active, s.users.online),
        (Some(10), Some(7), Some(3))
    );
    assert_eq!(
        s.users.expired, None,
        "null upstream is unavailable, never zero"
    );
    assert_eq!(s.users.disabled, None);
    assert!(
        s.unavailable
            .iter()
            .any(|u| u == "expired: not present in the response")
    );
    assert!(s.unavailable.iter().any(|u| u == "disabled: not mapped"));
    assert_eq!(
        s.traffic.as_ref().map(|t| (t.up_bytes, t.down_bytes)),
        Some((5, 6))
    );
    assert_eq!(
        s.nodes,
        Some(Nodes {
            total: 4,
            connected: 3
        })
    );
    assert_eq!(s.version.as_deref(), Some("9.1"));
    assert_eq!(
        s.online_window.as_deref(),
        Some("connections in the last 60 s")
    );
    assert_eq!(ops(&o), ["GET api/v2/stats 200", "GET api/v2/nodes 200"]);
    // The key went only in the named header.
    assert!(
        lock(&p.fake.seen)
            .iter()
            .all(|(m, path, _)| m == "GET" && path.starts_with("/x/api/v2/"))
    );
    // Wrong key: bad credentials, one request.
    let o = read(
        PanelKind::Generic,
        &origin,
        Some(&p.ca_pem),
        &Credentials::Token(SecretString::new("nope")),
        &mut Session::default(),
        Some(&spec),
        &lo(),
    )
    .await;
    assert_eq!(o.result.unwrap_err(), PanelError::BadCredentials);
    // A string where a number is mapped: schema drift, not zero.
    *lock(&p.fake.password) = "drift".into();
    let o = read(
        PanelKind::Generic,
        &origin,
        Some(&p.ca_pem),
        &key,
        &mut Session::default(),
        Some(&spec),
        &lo(),
    )
    .await;
    assert_eq!(o.result.unwrap_err().kind(), "schema_drift");
    // Only mapped GET paths can be sent.
    let mut c = http::Client::new(origin.clone(), Some(&p.ca_pem), &[]).unwrap();
    c.get_paths = spec.reads.clone();
    for (m, path) in [
        ("POST", "api/v2/stats"),
        ("GET", "api/v2/users"),
        ("DELETE", "api/v2/nodes"),
    ] {
        assert_eq!(
            c.send(m, path, http::Body::Empty)
                .await
                .err()
                .unwrap()
                .kind(),
            "refused",
            "{m} {path}"
        );
    }
}

#[test]
fn generic_mapping_validation() {
    let ok = generic::Spec::parse(SPEC).unwrap();
    assert_eq!(ok.reads.len(), 2);
    let bad = |m: &str| {
        generic::Spec::parse(&SPEC.replace("\"api/v2/nodes\"", m))
            .unwrap_err()
            .to_string()
    };
    for p in [
        "\"/abs\"",
        "\"../x\"",
        "\"https://evil.example/x\"",
        "\"a b\"",
        "\"a//b\"",
    ] {
        assert!(bad(p).contains("read path"), "{p}");
    }
    let hdr = |h: &str| generic::Spec::parse(&SPEC.replace("X-Api-Key", h)).is_err();
    for h in ["Cookie", "Host", "Authorization", "X Bad", ""] {
        assert!(hdr(h), "{h}");
    }
    assert!(
        generic::Spec::parse(&SPEC.replace("\"total\": {", "\"password\": {")).is_err(),
        "unknown field"
    );
    assert!(
        generic::Spec::parse(&SPEC.replace("\"read\": 1", "\"read\": 9")).is_err(),
        "bad read index"
    );
    assert!(
        generic::Spec::parse(
            &SPEC.replace("\"online_window\"", "\"script\": \"x\", \"online_window\"")
        )
        .is_err(),
        "unknown keys refused"
    );
    let np = NewPanel {
        kind: PanelKind::Generic,
        name: "G".into(),
        url: "https://g.example/".into(),
        ca_pem: None,
        interval_s: 60,
        creds: Credentials::Token(SecretString::new("k")),
        spec: None,
    };
    assert!(np.validate().is_err(), "generic needs a mapping");
}

#[tokio::test]
async fn alireza_xui_uses_its_own_routes() {
    let p = start(Flavor::Alireza, "/a/").await;
    let origin = Origin::parse(&p.url).unwrap();
    let o = read(
        PanelKind::AlirezaXui,
        &origin,
        Some(&p.ca_pem),
        &pw(),
        &mut Session::default(),
        None,
        &lo(),
    )
    .await;
    let s = o.result.as_ref().expect("read");
    assert_eq!((s.users.total, s.users.online), (Some(5), Some(2)));
    assert_eq!(
        s.online_window.as_deref(),
        Some("connected now (Alireza X-UI online list)")
    );
    assert_eq!(
        ops(&o),
        [
            "POST login 200",
            "GET xui/API/inbounds/ 200",
            "POST xui/API/inbounds/onlines 200",
            "GET xui/API/server/status 200"
        ]
    );
    // The 3X-UI adapter is not certified for this fork: its routes do not exist.
    let o = read(
        PanelKind::ThreeXui,
        &origin,
        Some(&p.ca_pem),
        &pw(),
        &mut Session::default(),
        None,
        &lo(),
    )
    .await;
    assert!(o.result.is_err());
}

fn lo() -> Vec<ipnet::IpNet> {
    vec!["127.0.0.0/8".parse().unwrap()]
}

#[tokio::test]
async fn loopback_panels_need_owner_approval() {
    let p = start(Flavor::Xui2, "/").await;
    let o = read(
        PanelKind::ThreeXui,
        &Origin::parse(&p.url).unwrap(),
        Some(&p.ca_pem),
        &pw(),
        &mut Session::default(),
        None,
        &[],
    )
    .await;
    assert_eq!(o.result.unwrap_err().kind(), "refused");
    assert!(lock(&p.fake.seen).is_empty(), "nothing was sent");
}
