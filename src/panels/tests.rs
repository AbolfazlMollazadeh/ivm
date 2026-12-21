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
    XuiLegacy,
    Rebecca,
    Pasarguard,
    Marzneshin,
    Remnawave,
    Hiddify,
    SUi,
    HUi,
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
                if let Some((code, extra, out)) = f.respond_more(&method, &path, &body, &header) {
                    let resp = format!(
                        "HTTP/1.1 {code} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n{extra}\r\n{out}",
                        out.len()
                    );
                    let _ = s.write_all(resp.as_bytes()).await;
                    let _ = s.shutdown().await;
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
    /// Fixtures for the adapters added from upstream source contracts
    /// (synthetic values in the upstream response shapes).
    fn respond_more(
        &self,
        method: &str,
        path: &str,
        body: &str,
        header: &dyn Fn(&str) -> Option<String>,
    ) -> Option<(u16, String, String)> {
        use Flavor::*;
        let flavor = self.flavor;
        // 3X-UI v3 (main): CSRF-protected sign-in, online list under clients/.
        if flavor == Xui3 {
            let rel = path.strip_prefix(self.base)?;
            let ok = |b: &str| Some((200, String::new(), b.to_string()));
            let authed = header("cookie").as_deref() == Some(&format!("3x-ui={}", self.token()))
                || header("authorization").as_deref() == Some("Bearer api-token-v3");
            return match (method, rel) {
                ("GET", "csrf-token") => Some((
                    200,
                    "Set-Cookie: 3x-ui=pre; Path=/; HttpOnly\r\n".into(),
                    r#"{"success":true,"msg":"","obj":"csrf-token-0123456789abcdef"}"#.into(),
                )),
                ("POST", "login")
                    if header("x-csrf-token").as_deref() != Some("csrf-token-0123456789abcdef")
                        || header("cookie").as_deref() != Some("3x-ui=pre") =>
                {
                    Some((403, String::new(), String::new()))
                }
                ("POST", "panel/api/inbounds/onlines") => {
                    Some((404, String::new(), "404 page not found".into()))
                }
                ("POST", "panel/api/clients/onlines") if authed => {
                    ok(r#"{"success":true,"msg":"","obj":["active1"]}"#)
                }
                _ => None,
            };
        }
        if !matches!(
            flavor,
            XuiLegacy | Rebecca | Pasarguard | Marzneshin | Remnawave | Hiddify | SUi | HUi
        ) {
            return None;
        }
        let Some(rel) = path.strip_prefix(self.base) else {
            return Some((404, String::new(), "404 page not found".into()));
        };
        let tok = self.token();
        let pw = lock(&self.password).clone();
        let form_ok = body.contains(&format!("password={}", super::http_form_for_tests(&pw)))
            && body.contains("username=admin");
        let bearer = header("authorization").as_deref() == Some(&format!("Bearer {tok}"));
        let s = |c: u16, b: &str| Some((c, String::new(), b.to_string()));
        match (flavor, method, rel) {
            (XuiLegacy, "POST", "login") if form_ok => Some((
                200,
                format!("Set-Cookie: session={tok}; Path=/; HttpOnly\r\n"),
                r#"{"success":true,"msg":"ok","obj":null}"#.into(),
            )),
            (XuiLegacy, "POST", "login") => s(200, r#"{"success":false,"msg":"wrong","obj":null}"#),
            (XuiLegacy, _, _) if header("cookie").as_deref() != Some(&format!("session={tok}")) => {
                s(404, "404 page not found")
            }
            (XuiLegacy, "POST", "xui/inbound/list") => s(
                200,
                r#"{"success":true,"msg":"","obj":[{"id":1,"up":100,"down":900,"total":0,"remark":"r","enable":true,"expiryTime":0,"listen":"","port":443,"protocol":"vmess","settings":"{\"clients\":[{\"id\":\"synthetic\"}]}","streamSettings":"{}","tag":"inbound-443","sniffing":"{}"},{"id":2,"up":1,"down":2,"total":0,"enable":false,"port":80,"protocol":"vless"}]}"#,
            ),
            (XuiLegacy, "POST", "server/status") => s(
                200,
                r#"{"success":true,"msg":"","obj":{"cpu":7.5,"mem":{"current":256,"total":1024},"swap":{"current":0,"total":0},"disk":{"current":1,"total":2},"xray":{"state":"running","errorMsg":"","version":"1.4.2"},"uptime":99,"loads":[0.1,0.2,0.3],"tcpCount":3,"udpCount":1,"netIO":{"up":1,"down":2},"netTraffic":{"sent":3,"recv":4}}}"#,
            ),
            (Rebecca, "POST", "api/admin/token") if form_ok => Some((
                200,
                String::new(),
                format!(r#"{{"access_token":"{tok}","token_type":"bearer"}}"#),
            )),
            (Rebecca, "POST", "api/admin/token") => {
                s(401, r#"{"detail":"Incorrect username or password"}"#)
            }
            (Rebecca, _, _) if !bearer => s(401, r#"{"detail":"unauthorized"}"#),
            (Rebecca, "GET", "api/system") => s(
                200,
                r#"{"version":"1.2.0","channel":"stable","cpu_cores":4,"cpu_threads":8,"cpu_usage":20.5,"total_user":30,"online_users":4,"online_users_usage":0,"users_active":25,"users_on_hold":1,"users_disabled":2,"users_expired":1,"users_limited":1,"incoming_bandwidth":10,"outgoing_bandwidth":20,"memory":{"current":300,"total":1200,"percent":25.0},"swap":{"current":0,"total":0,"percent":0},"disk":{"current":1,"total":2,"percent":50},"load_avg":[0.1],"uptime_seconds":100,"panel_uptime_seconds":50}"#,
            ),
            (Rebecca, "GET", "api/core") => s(
                200,
                r#"{"version":"25.3.6","started":true,"logs_websocket":"/api/core/logs"}"#,
            ),
            (Rebecca, "GET", "api/nodes") => s(
                200,
                r#"[{"id":1,"name":"a","status":"connected"},{"id":2,"name":"b","status":"connected"},{"id":3,"name":"c","status":"disabled"}]"#,
            ),
            (Pasarguard, "POST", "api/admin/token")
                if form_ok && body.contains("grant_type=password") =>
            {
                Some((
                    200,
                    String::new(),
                    format!(r#"{{"access_token":"{tok}","token_type":"bearer"}}"#),
                ))
            }
            (Pasarguard, "POST", "api/admin/token") => {
                s(401, r#"{"detail":"Incorrect username or password"}"#)
            }
            (Pasarguard, _, _) if !bearer => s(401, r#"{"detail":"Not authenticated"}"#),
            (Pasarguard, "GET", "api/system") => s(
                200,
                r#"{"version":"1.9.0","uptime_seconds":500,"mem_total":2000,"mem_used":500,"disk_total":null,"disk_used":null,"cpu_cores":2,"cpu_usage":12.0,"total_user":40,"online_users":6,"active_users":30,"on_hold_users":3,"disabled_users":4,"expired_users":2,"limited_users":1,"incoming_bandwidth":1000,"outgoing_bandwidth":3000}"#,
            ),
            (Pasarguard, "GET", "api/nodes/simple") => s(
                200,
                r#"{"nodes":[{"id":1,"name":"x","status":"connected","address":"198.51.100.7","core_config_id":1},{"id":2,"name":"y","status":"error","core_config_id":null}],"total":2}"#,
            ),
            (Pasarguard, "GET", "api/nodes/realtime_stats") => s(
                200,
                r#"{"1":{"mem_total":4000,"mem_used":1000,"cpu_cores":2,"cpu_usage":20.5,"incoming_bandwidth_speed":100,"outgoing_bandwidth_speed":900,"uptime":3600},"2":null}"#,
            ),
            (Pasarguard, "GET", "api/nodes") => s(500, "full node list must never be requested"),
            (Marzneshin, "POST", "api/admins/token") if form_ok => Some((
                200,
                String::new(),
                format!(r#"{{"access_token":"{tok}","is_sudo":false,"token_type":"bearer"}}"#),
            )),
            (Marzneshin, "POST", "api/admins/token") => {
                s(401, r#"{"detail":"Incorrect username or password"}"#)
            }
            (Marzneshin, _, _) if !bearer => s(401, r#"{"detail":"Not authenticated"}"#),
            (Marzneshin, "GET", "api/system/stats/users") => s(
                200,
                r#"{"total":12,"active":9,"on_hold":1,"expired":1,"limited":1,"online":2}"#,
            ),
            (Marzneshin, "GET", "api/system/stats/nodes") => {
                s(403, r#"{"detail":"Access denied"}"#)
            }
            (Remnawave, "POST", "api/auth/login") => {
                let payload = serde_json::from_str::<serde_json::Value>(body).ok()?;
                if header("authorization").is_none()
                    && payload == serde_json::json!({"username":"admin","password":pw})
                {
                    s(200, r#"{"response":{"accessToken":"rw-token"}}"#)
                } else {
                    s(401, "{}")
                }
            }
            (Remnawave, _, _) if header("authorization").as_deref() != Some("Bearer rw-token") => {
                s(401, r#"{"message":"Unauthorized","statusCode":401}"#)
            }
            (Remnawave, "GET", "api/system/stats") => s(
                200,
                r#"{"response":{"cpu":{"cores":4},"memory":{"total":8000,"free":6000,"used":2000},"uptime":100,"timestamp":1,"users":{"statusCounts":{"ACTIVE":70,"DISABLED":5,"LIMITED":3,"EXPIRED":2},"totalUsers":80},"onlineStats":{"lastDay":40,"lastWeek":60,"neverOnline":5,"onlineNow":11},"nodes":{"totalOnline":2,"totalBytesLifetime":"123"}}}"#,
            ),
            (Remnawave, "GET", "api/nodes") => s(
                200,
                r#"{"response":[{"uuid":"u1","name":"a","address":"10.0.0.1","isConnected":true,"isDisabled":false,"countryCode":"de"},{"uuid":"u2","name":"b","address":"10.0.0.2","isConnected":false,"isDisabled":true}]}"#,
            ),
            (Hiddify, _, _) if header("hiddify-api-key").as_deref() != Some("hd-key") => {
                s(401, r#"{"message":"Unauthorized"}"#)
            }
            (Hiddify, "GET", "api/v2/admin/server_status/") => s(
                200,
                r#"{"stats":{"system":{"cpu_percent":9.5,"ram_used":1.0,"ram_total":4.0,"disk_used":1,"disk_total":2},"top5":{}},"usage_history":{"today":{"usage":1,"online":3},"h24":{"usage":0,"online":5},"m5":{"usage":0,"online":2},"yesterday":{"usage":1,"online":1},"last_30_days":{"usage":9,"online":7},"total":{"usage":99,"online":8,"users":15}}}"#,
            ),
            (SUi, "GET", "apiv2/status?r=cpu,mem,sbd")
                if header("token").as_deref() == Some("sui-token") =>
            {
                s(
                    200,
                    r#"{"success":true,"msg":"","obj":{"cpu":4.25,"mem":{"current":100,"total":400},"sbd":{"running":true,"stats":{"NumGoroutine":9,"Alloc":1,"Uptime":5}}}}"#,
                )
            }
            (SUi, "GET", "apiv2/onlines") if header("token").as_deref() == Some("sui-token") => s(
                200,
                r#"{"success":true,"msg":"","obj":{"inbound":["in-1"],"user":["u1","u2","u3"],"outbound":["direct"]}}"#,
            ),
            (SUi, _, _) => s(200, r#"{"success":false,"msg":"invalid token","obj":null}"#),
            (HUi, "POST", "hui/auth/login")
                if body.contains("\"username\":\"admin\"")
                    && body.contains(&format!(
                        "\"pass\":{}",
                        serde_json::Value::from(pw.as_str())
                    )) =>
            {
                Some((
                    200,
                    String::new(),
                    format!(
                        r#"{{"code":20000,"type":"ok","message":"","data":{{"tokenType":"Bearer","accessToken":"{tok}"}}}}"#
                    ),
                ))
            }
            (HUi, "POST", "hui/auth/login") => s(
                200,
                r#"{"code":50001,"type":"no","message":"account not exist","data":null}"#,
            ),
            (HUi, _, _) if !bearer => s(
                200,
                r#"{"code":50401,"type":"no","message":"unauthorized","data":null}"#,
            ),
            (HUi, "GET", "hui/monitor/monitorSystem") => s(
                200,
                r#"{"code":20000,"type":"ok","message":"","data":{"huiVersion":"v0.0.40","cpuPercent":3.5,"memPercent":41.0,"diskPercent":20.0}}"#,
            ),
            (HUi, "GET", "hui/monitor/monitorHysteria2") => s(
                200,
                r#"{"code":20000,"type":"ok","message":"","data":{"userTotal":5,"deviceTotal":7,"version":"v2.6.1","running":true}}"#,
            ),
            _ => s(404, r#"{"detail":"Not Found"}"#),
        }
    }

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
            "GET csrf-token 404",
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
            .filter(|(m, path, _)| !(m == "POST" && path.ends_with("/login")))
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
        &ops(&o)[..4],
        [
            "GET panel/api/inbounds/list 404",
            "GET csrf-token 404",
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
        [
            "GET panel/api/inbounds/list 404",
            "GET csrf-token 404",
            "POST login 200"
        ]
    );
}

#[tokio::test]
async fn xui_v3_password_sign_in_sends_the_csrf_token() {
    let p = start(Flavor::Xui3, "/").await;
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
    let snap = o.result.as_ref().expect("v3 password read");
    assert_eq!(snap.users.online, Some(1));
    let seq = ops(&o);
    assert!(
        seq[0].contains("csrf-token") && seq[1].contains("login"),
        "{seq:?}"
    );
    // The pre-login token is never kept in the session.
    assert!(
        s.cookie
            .as_ref()
            .is_some_and(|c| !c.expose().contains("csrf"))
    );
    // Older 2.x panels (no csrf-token route) still sign in.
    let p2 = start(Flavor::Xui2, "/").await;
    let o = read(
        PanelKind::ThreeXui,
        &Origin::parse(&p2.url).unwrap(),
        Some(&p2.ca_pem),
        &pw(),
        &mut Session::default(),
        None,
        &lo(),
    )
    .await;
    assert!(o.result.is_ok());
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
    // v3 moved the online list to clients/onlines.
    assert_eq!(snap.users.online, Some(1));
    assert!(ops(&o).iter().any(|x| x.contains("clients/onlines")));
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
    assert_eq!(ops(&o), ["GET csrf-token 404", "POST login 200"]);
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
    // The public csrf-token probe and the sign-in, both to the configured
    // origin; neither redirect is followed.
    assert_eq!(lock(&r.fake.seen).len(), 2);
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
    // csrf-token probe, login, list, onlines, status.
    assert_eq!(lock(&good.fake.seen).len(), 5);
}

#[test]
fn backoff_grows_and_caps() {
    assert_eq!(backoff(60, 0), Duration::from_secs(60));
    assert_eq!(backoff(60, 2), Duration::from_secs(240));
    assert_eq!(backoff(60, 20), Duration::from_secs(3600));
    assert_eq!(backoff(3600, 3), Duration::from_secs(3600));
}

#[test]
fn catalog_has_fourteen_rows_with_status() {
    assert_eq!(CATALOG.len(), 14);
    let ids: Vec<_> = CATALOG.iter().map(|c| c.id).collect();
    assert_eq!(
        ids,
        [
            "T01", "T02", "T03", "T04", "T05", "T06", "T07", "T08", "T09", "T10", "T11", "T12",
            "T13", "T14"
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

async fn read_kind(kind: PanelKind, flavor: Flavor, creds: Credentials) -> ReadOutcome {
    let p = start(flavor, "/p/").await;
    read(
        kind,
        &Origin::parse(&p.url).unwrap(),
        Some(&p.ca_pem),
        &creds,
        &mut Session::default(),
        None,
        &lo(),
    )
    .await
}

fn tok(t: &str) -> Credentials {
    Credentials::Token(SecretString::new(t))
}

fn wrong_pw() -> Credentials {
    Credentials::Password {
        username: "admin".into(),
        password: SecretString::new("wrong"),
    }
}

#[tokio::test]
async fn legacy_xui_reports_inbound_traffic_not_users() {
    let o = read_kind(PanelKind::XuiLegacy, Flavor::XuiLegacy, pw()).await;
    let s = o.result.as_ref().expect("read");
    assert_eq!(s.users, Users::default(), "inbounds are not users");
    let t = s.traffic.as_ref().unwrap();
    assert_eq!((t.up_bytes, t.down_bytes), (101, 902));
    assert_eq!(s.core_running, Some(true));
    assert_eq!(s.remote_host.as_ref().unwrap().mem_pct, Some(25.0));
    assert_eq!(
        ops(&o),
        [
            "POST login 200",
            "POST xui/inbound/list 200",
            "POST server/status 200"
        ]
    );
    let o = read_kind(PanelKind::XuiLegacy, Flavor::XuiLegacy, wrong_pw()).await;
    assert_eq!(o.result.unwrap_err(), PanelError::BadCredentials);
}

#[tokio::test]
async fn rebecca_uses_the_marzban_compatible_contract() {
    let o = read_kind(PanelKind::Rebecca, Flavor::Rebecca, pw()).await;
    let s = o.result.as_ref().expect("read");
    assert_eq!(
        s.users,
        Users {
            total: Some(30),
            active: Some(25),
            disabled: Some(2),
            expired: Some(1),
            limited: Some(1),
            on_hold: Some(1),
            online: Some(4)
        }
    );
    assert_eq!(
        s.remote_host.as_ref().unwrap().mem_pct,
        Some(25.0),
        "memory object"
    );
    assert_eq!(
        s.nodes,
        Some(Nodes {
            total: 3,
            connected: 2
        })
    );
    assert!(s.online_window.as_deref().unwrap().contains("Rebecca"));
    let o = read_kind(PanelKind::Rebecca, Flavor::Rebecca, wrong_pw()).await;
    assert_eq!(o.result.unwrap_err(), PanelError::BadCredentials);
}

#[tokio::test]
async fn pasarguard_reads_system_and_simple_nodes_only() {
    let o = read_kind(PanelKind::Pasarguard, Flavor::Pasarguard, pw()).await;
    let s = o.result.as_ref().expect("read");
    assert_eq!(
        s.users,
        Users {
            total: Some(40),
            active: Some(30),
            disabled: Some(4),
            expired: Some(2),
            limited: Some(1),
            on_hold: Some(3),
            online: Some(6)
        }
    );
    assert_eq!(
        s.nodes,
        Some(Nodes {
            total: 2,
            connected: 1
        })
    );
    let t = s.traffic.as_ref().unwrap();
    assert_eq!((t.up_bytes, t.down_bytes), (1000, 3000));
    assert_eq!(
        ops(&o),
        [
            "POST api/admin/token 200",
            "GET api/system 200",
            "GET api/nodes/simple 200",
            "GET api/nodes/realtime_stats 200"
        ]
    );
    assert_eq!(s.node_list.len(), 2);
    assert_eq!(
        (s.node_list[0].id.as_str(), s.node_list[0].state.as_str()),
        ("1", "online")
    );
    assert_eq!(s.node_list[0].cpu_pct, Some(20.5));
    assert_eq!(s.node_list[0].down_bps, Some(900));
    assert_eq!(s.node_list[1].state, "offline");
    assert_eq!(s.node_list[1].cpu_pct, None);
    assert_eq!(s.remote_host.as_ref().unwrap().uptime_s, Some(500));
    assert!(s.online_window.as_deref().unwrap().contains("2 minutes"));
    let o = read_kind(PanelKind::Pasarguard, Flavor::Pasarguard, tok("stale")).await;
    assert_eq!(o.result.unwrap_err(), PanelError::BadCredentials);
}

#[tokio::test]
async fn marzneshin_counts_and_sudo_only_nodes() {
    let o = read_kind(PanelKind::Marzneshin, Flavor::Marzneshin, pw()).await;
    let s = o.result.as_ref().expect("read");
    assert_eq!(s.users.total, Some(12));
    assert_eq!(s.users.online, Some(2));
    assert_eq!(s.users.disabled, None, "never zero for a missing field");
    assert!(s.nodes.is_none());
    assert!(s.unavailable.iter().any(|u| u.contains("sudo admin")));
    assert_eq!(
        ops(&o),
        [
            "POST api/admins/token 200",
            "GET api/system/stats/users 200",
            "GET api/system/stats/nodes 403"
        ]
    );
}

#[tokio::test]
async fn remnawave_refreshes_only_cached_login() {
    let p = start(Flavor::Remnawave, "/p/").await;
    let origin = Origin::parse(&p.url).unwrap();
    let mut session = Session {
        bearer: Some(SecretString::new("expired")),
        ..Default::default()
    };
    for attempt in 0..2 {
        let o = read(
            PanelKind::Remnawave,
            &origin,
            Some(&p.ca_pem),
            &pw(),
            &mut session,
            None,
            &lo(),
        )
        .await;
        assert_eq!(o.result.as_ref().unwrap().users.online, Some(11));
        if attempt == 0 {
            assert_eq!(
                ops(&o),
                [
                    "GET api/system/stats 401",
                    "POST api/auth/login 200",
                    "GET api/system/stats 200",
                    "GET api/nodes 200"
                ]
            );
        } else {
            assert_eq!(ops(&o), ["GET api/system/stats 200", "GET api/nodes 200"]);
        }
    }
}

#[tokio::test]
async fn remnawave_hiddify_sui_token_adapters() {
    let o = read_kind(PanelKind::Remnawave, Flavor::Remnawave, tok("rw-token")).await;
    let s = o.result.as_ref().expect("remnawave");
    assert_eq!(
        s.users,
        Users {
            total: Some(80),
            active: Some(70),
            disabled: Some(5),
            expired: Some(2),
            limited: Some(3),
            on_hold: None,
            online: Some(11)
        }
    );
    assert_eq!(
        s.nodes,
        Some(Nodes {
            total: 2,
            connected: 1
        })
    );
    assert_eq!(s.remote_host.as_ref().unwrap().mem_pct, Some(25.0));
    let o = read_kind(PanelKind::Remnawave, Flavor::Remnawave, tok("bad")).await;
    assert_eq!(o.result.as_ref().unwrap_err(), &PanelError::BadCredentials);
    assert_eq!(ops(&o), ["GET api/system/stats 401"]);
    let o = read_kind(PanelKind::Remnawave, Flavor::Remnawave, pw()).await;
    assert_eq!(
        ops(&o),
        [
            "POST api/auth/login 200",
            "GET api/system/stats 200",
            "GET api/nodes 200"
        ]
    );
    assert_eq!(o.result.unwrap().users.online, Some(11));
    let o = read_kind(PanelKind::Remnawave, Flavor::Remnawave, wrong_pw()).await;
    assert_eq!(ops(&o), ["POST api/auth/login 401"]);
    assert_eq!(o.result.unwrap_err(), PanelError::BadCredentials);

    let o = read_kind(PanelKind::Hiddify, Flavor::Hiddify, tok("hd-key")).await;
    let s = o.result.as_ref().expect("hiddify");
    assert_eq!(
        (s.users.total, s.users.online, s.users.active),
        (Some(15), Some(2), None)
    );
    assert_eq!(s.remote_host.as_ref().unwrap().mem_pct, Some(25.0));
    let o = read_kind(PanelKind::Hiddify, Flavor::Hiddify, tok("nope")).await;
    assert_eq!(o.result.unwrap_err(), PanelError::BadCredentials);

    let o = read_kind(PanelKind::SUi, Flavor::SUi, tok("sui-token")).await;
    let s = o.result.as_ref().expect("s-ui");
    assert_eq!((s.users.online, s.users.total), (Some(3), None));
    assert_eq!(s.core_running, Some(true));
    assert_eq!(
        ops(&o),
        [
            "GET apiv2/status?r=cpu,mem,sbd 200",
            "GET apiv2/onlines 200"
        ]
    );
    let o = read_kind(PanelKind::SUi, Flavor::SUi, tok("deleted")).await;
    assert_eq!(
        o.result.unwrap_err(),
        PanelError::BadCredentials,
        "200 with success=false"
    );
}

#[tokio::test]
async fn hui_envelope_codes_and_json_sign_in() {
    let o = read_kind(PanelKind::HUi, Flavor::HUi, pw()).await;
    let s = o.result.as_ref().expect("read");
    assert_eq!(s.users.online, Some(5));
    assert_eq!(s.version.as_deref(), Some("v0.0.40"));
    assert_eq!(
        (s.core_running, s.core_version.as_deref()),
        (Some(true), Some("v2.6.1"))
    );
    assert_eq!(s.remote_host.as_ref().unwrap().mem_pct, Some(41.0));
    let o = read_kind(PanelKind::HUi, Flavor::HUi, wrong_pw()).await;
    assert_eq!(o.result.unwrap_err(), PanelError::BadCredentials);
    // A stale pasted token: HTTP 200 with code 50401 is not a success.
    let o = read_kind(PanelKind::HUi, Flavor::HUi, tok("stale")).await;
    assert_eq!(o.result.unwrap_err(), PanelError::BadCredentials);
}

#[test]
fn every_kind_round_trips_and_declares_operations() {
    for k in ALL_KINDS {
        assert_eq!(PanelKind::parse(k.as_str()), Some(*k));
        assert!(!k.auth_modes().is_empty());
        assert!(*k == PanelKind::Generic || !k.allowed().is_empty());
        // Writes are limited to sign-in and documented read-only POSTs.
        for a in k.allowed() {
            assert!(a.method == "GET" || a.method == "POST", "{k:?} {a:?}");
        }
    }
    let covered: Vec<_> = CATALOG
        .iter()
        .filter(|c| c.kind.is_some())
        .map(|c| c.id)
        .collect();
    assert_eq!(covered.len(), 14, "{covered:?}");
    // Legacy X-UI still parses for stored panels but is not offered.
    assert_eq!(PanelKind::parse("x-ui"), Some(PanelKind::XuiLegacy));
    assert_eq!(PanelKind::parse_new("x-ui"), None);
    assert!(!KINDS.contains(&PanelKind::XuiLegacy));
    assert_eq!(PanelKind::parse_new("vpn-ui"), Some(PanelKind::VpnUi));
    assert_eq!(PanelKind::VpnUi.auth_modes(), &[super::AuthMode::Password]);
}

#[tokio::test]
async fn vpn_ui_reads_through_the_3x_ui_session_contract() {
    let p = start(Flavor::Xui2, "/vpn/").await;
    let origin = Origin::parse(&p.url).unwrap();
    let mut s = Session::default();
    let o = read(
        PanelKind::VpnUi,
        &origin,
        Some(&p.ca_pem),
        &pw(),
        &mut s,
        None,
        &lo(),
    )
    .await;
    let snap = o.result.expect("vpn-ui read");
    assert_eq!(snap.users.total, Some(5));
    assert!(s.cookie.is_some());
}

#[test]
fn addresses_keep_their_base_path_and_ui_pages_are_only_suggested() {
    use super::{PanelKind, normalize_url, suggest_base};
    // Fragment and query are removed automatically; the path never is.
    let (u, n) = normalize_url(
        PanelKind::Pasarguard,
        "https://example.com/dashboard/#/admins",
    );
    assert_eq!(u, "https://example.com/dashboard/");
    assert_eq!(n.len(), 1);
    let (u, n) = normalize_url(PanelKind::ThreeXui, "https://h.example:2053/panel/?x=1");
    assert_eq!(
        u, "https://h.example:2053/panel/",
        "a /panel/ base path is kept"
    );
    assert_eq!(n.len(), 1);
    // A trailing web-interface page is only suggested, prefix kept.
    assert_eq!(
        suggest_base(
            PanelKind::Pasarguard,
            "https://example.com:8443/proxy/dashboard/"
        )
        .unwrap()
        .0,
        "https://example.com:8443/proxy/"
    );
    assert_eq!(
        suggest_base(
            PanelKind::ThreeXui,
            "https://h.example:2053/secret/panel/inbounds"
        )
        .unwrap()
        .0,
        "https://h.example:2053/secret/"
    );
    // /panel inside a longer base path is not a suffix: no suggestion.
    assert!(suggest_base(PanelKind::ThreeXui, "https://h.example/panel/secret/").is_none());
    assert!(suggest_base(PanelKind::Pasarguard, "https://example.com/mydashboard/").is_none());
    assert!(suggest_base(PanelKind::Remnawave, "https://r.example/dashboard/").is_none());
    // IPv6 and IP addresses with ports keep their authority.
    assert_eq!(
        suggest_base(
            PanelKind::AlirezaXui,
            "https://[2001:db8::1]:54321/xyz/panel/"
        )
        .unwrap()
        .0,
        "https://[2001:db8::1]:54321/xyz/"
    );
    assert_eq!(
        suggest_base(PanelKind::XuiLegacy, "https://192.0.2.4:54321/xui/inbounds")
            .unwrap()
            .0,
        "https://192.0.2.4:54321/"
    );
}

#[test]
fn node_history_ignores_failed_panel_reads() {
    use super::{HistoryPoint, NodeInfo, Snapshot, node_history};
    let snap = |states: &[(&str, &str)]| Snapshot {
        node_list: states
            .iter()
            .map(|(id, st)| NodeInfo {
                id: (*id).into(),
                name: format!("N{id}"),
                state: (*st).into(),
                ..NodeInfo::default()
            })
            .collect(),
        ..Snapshot::default()
    };
    let pt = |t: i64, ok: bool, s: Option<Snapshot>| HistoryPoint {
        ts_ms: t,
        ok,
        latency_ms: None,
        error_kind: None,
        snapshot: s,
    };
    let pts = vec![
        pt(0, true, Some(snap(&[("1", "online"), ("2", "online")]))),
        pt(60, false, None),
        pt(120, true, Some(snap(&[("1", "offline"), ("2", "online")]))),
        pt(180, true, Some(snap(&[("1", "online")]))),
    ];
    let h = node_history(&pts);
    assert_eq!(h.len(), 2);
    let n1 = &h[0];
    assert_eq!(n1.observations, 3);
    assert_eq!(n1.changes.len(), 2);
    assert_eq!(n1.state, "online");
    assert_eq!(n1.downtime_ms, 60);
    assert!(n1.down_since_ms.is_none());
    assert!(!h[1].present);
    assert_eq!(h[1].availability, Some(100.0));
}

#[tokio::test]
async fn a_failed_first_sample_write_stores_nothing() {
    let (_dir, db, key) = test_db();
    let np = NewPanel {
        kind: PanelKind::ThreeXui,
        name: "Atomic".into(),
        url: "https://10.0.0.5:2053/".into(),
        ca_pem: None,
        interval_s: 60,
        creds: pw(),
        spec: None,
    };
    let origin = np.validate().unwrap();
    let first = ReadOutcome {
        result: Ok(Snapshot::default()),
        ops: vec![],
        latency_ms: 1.0,
    };
    // Injected write failure: the first sample cannot be inserted.
    lock(&db)
        .connection()
        .execute_batch(
            "CREATE TEMP TRIGGER fail_reads BEFORE INSERT ON panel_reads
             BEGIN SELECT RAISE(ABORT, 'disk full (injected)'); END;",
        )
        .unwrap();
    let r = add_with_first(
        &mut lock(&db),
        &key,
        &np,
        &origin,
        None,
        &first,
        UnixMillis(5),
    );
    assert!(matches!(r, Err(StoreError::Sql(_))), "{r:?}");
    let count = |sql: &str| -> i64 {
        lock(&db)
            .connection()
            .query_row(sql, [], |r| r.get(0))
            .unwrap()
    };
    assert_eq!(count("SELECT COUNT(*) FROM panels"), 0);
    assert_eq!(
        count("SELECT COUNT(*) FROM secrets WHERE purpose = 'panel-credentials'"),
        0
    );
    // After recovery the same connection saves completely.
    lock(&db)
        .connection()
        .execute_batch("DROP TRIGGER fail_reads")
        .unwrap();
    let id = add_with_first(
        &mut lock(&db),
        &key,
        &np,
        &origin,
        None,
        &first,
        UnixMillis(6),
    )
    .unwrap();
    assert_eq!(count("SELECT COUNT(*) FROM panels"), 1);
    assert_eq!(count("SELECT COUNT(*) FROM panel_reads"), 1);
    assert!(last_good(lock(&db).connection(), id).unwrap().is_some());
}

#[tokio::test]
async fn a_reading_that_cannot_be_saved_is_reported_and_not_scheduled_as_success() {
    let (_dir, db, key) = test_db();
    let good = start(Flavor::Xui2, "/").await;
    let np = NewPanel {
        kind: PanelKind::ThreeXui,
        name: "persist".into(),
        url: good.url.clone(),
        ca_pem: Some(good.ca_pem.clone()),
        interval_s: 60,
        creds: pw(),
        spec: None,
    };
    let o = np.validate().unwrap();
    let id = add(&mut lock(&db), &key, &np, &o, None, UnixMillis(1)).unwrap();
    crate::settings::put(
        lock(&db).connection(),
        crate::subs::SETTING_ALLOW_PRIVATE,
        &lo(),
    )
    .unwrap();
    lock(&db)
        .connection()
        .execute_batch(
            "CREATE TEMP TRIGGER fail_reads BEFORE INSERT ON panel_reads
             BEGIN SELECT RAISE(ABORT, 'disk full (injected)'); END;",
        )
        .unwrap();
    let runner = PanelRunner::new(db.clone(), key, tokio_util::sync::CancellationToken::new());
    runner.clone().dispatch().await.unwrap();
    let t0 = Instant::now();
    while persist_error(id).is_none() {
        assert!(
            t0.elapsed() < Duration::from_secs(10),
            "no persistence error"
        );
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let (_, msg) = persist_error(id).unwrap();
    assert!(msg.contains("injected"), "{msg}");
    assert!(!msg.contains("s3cret"), "{msg}");
    let st = runner.state.lock().unwrap().get(&id).cloned().unwrap();
    loop {
        let g = st.lock().await;
        if !g.running {
            assert_eq!(g.failures, 1, "a failed save must count as a failure");
            break;
        }
        drop(g);
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    // Recovery clears the error on the next saved reading.
    lock(&db)
        .connection()
        .execute_batch("DROP TRIGGER fail_reads")
        .unwrap();
    st.lock().await.next_due = None;
    runner.clone().dispatch().await.unwrap();
    let t0 = Instant::now();
    while persist_error(id).is_some() {
        assert!(t0.elapsed() < Duration::from_secs(10), "error not cleared");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

#[tokio::test]
async fn node_states_ids_and_addresses_come_from_the_panel_only() {
    // Remnawave: a paused node is "disabled", never offline; country is the
    // panel's own per-node field.
    let p = start(Flavor::Remnawave, "/").await;
    let o = read(
        PanelKind::Remnawave,
        &Origin::parse(&p.url).unwrap(),
        Some(&p.ca_pem),
        &Credentials::Token(SecretString::new("rw-token")),
        &mut Session::default(),
        None,
        &lo(),
    )
    .await;
    {
        let s = o.result.as_ref().expect("remnawave read");
        let states: Vec<_> = s
            .node_list
            .iter()
            .map(|n| (n.id.as_str(), n.state.as_str()))
            .collect();
        assert_eq!(states, [("u1", "online"), ("u2", "disabled")]);
        assert_eq!(s.nodes.as_ref().unwrap().connected, 1);
        assert_eq!(s.node_list[0].country.as_deref(), Some("DE"));
        assert_eq!(s.node_list[0].address.as_deref(), Some("10.0.0.1"));
    }

    // Two PasarGuard panels: same upstream node ids, separate histories, and
    // the node address is the node's, never the panel's.
    let (_dir, db, key) = test_db();
    let mut ids = vec![];
    for name in ["pg-a", "pg-b"] {
        let f = start(Flavor::Pasarguard, "/").await;
        let np = NewPanel {
            kind: PanelKind::Pasarguard,
            name: name.into(),
            url: f.url.clone(),
            ca_pem: Some(f.ca_pem.clone()),
            interval_s: 60,
            creds: pw(),
            spec: None,
        };
        let origin = np.validate().unwrap();
        let o = read(
            PanelKind::Pasarguard,
            &origin,
            Some(&f.ca_pem),
            &pw(),
            &mut Session::default(),
            None,
            &lo(),
        )
        .await;
        let s = o.result.as_ref().expect("pasarguard read");
        assert_eq!(s.node_list[0].address.as_deref(), Some("198.51.100.7"));
        assert_eq!(s.node_list[1].address, None, "no substitute address");
        assert_eq!(s.nodes.as_ref().unwrap().connected, 1);
        let id =
            add_with_first(&mut lock(&db), &key, &np, &origin, None, &o, UnixMillis(10)).unwrap();
        ids.push(id);
    }
    let c = lock(&db);
    for id in &ids {
        let n: i64 = c
            .connection()
            .query_row(
                "SELECT COUNT(*) FROM node_samples WHERE panel_id = ?1",
                [id],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(n, 2, "each panel keeps its own node history");
    }
    assert_ne!(ids[0], ids[1]);
}

#[test]
fn node_ids_without_numbers_survive_reordering() {
    assert_eq!(
        stable_node_id(Some(7), Some("de"), None).as_deref(),
        Some("7")
    );
    assert_eq!(
        stable_node_id(None, Some(" de "), Some("x")).as_deref(),
        Some("name:de")
    );
    assert_eq!(
        stable_node_id(None, None, Some("198.51.100.9")).as_deref(),
        Some("addr:198.51.100.9")
    );
    assert_eq!(stable_node_id(None, Some(""), Some(" ")), None);
    let n = |id: &str, st: &str| NodeInfo {
        id: id.into(),
        state: st.into(),
        ..NodeInfo::default()
    };
    assert_eq!(
        online_count(&[
            n("a", "online"),
            n("b", "disabled"),
            n("c", "unknown"),
            n("d", "offline")
        ]),
        1
    );
}

#[tokio::test]
async fn generic_mapping_with_no_usable_metric_is_rejected() {
    let p = start(Flavor::Generic, "/x/").await;
    let origin = Origin::parse(&p.url).unwrap();
    // Only a field the panel answers with null, plus a version string.
    let spec = generic::Spec::parse(
        r#"{"auth": {"kind": "header", "name": "X-Api-Key"}, "reads": ["api/v2/stats"],
            "fields": {"expired": {"read": 0, "pointer": "/data/users/expired"},
                       "version": {"read": 0, "pointer": "/version"}}}"#,
    )
    .unwrap();
    let o = read(
        PanelKind::Generic,
        &origin,
        Some(&p.ca_pem),
        &Credentials::Token(SecretString::new("gen-key")),
        &mut Session::default(),
        Some(&spec),
        &lo(),
    )
    .await;
    assert!(
        matches!(o.result, Err(PanelError::SchemaDrift(ref m)) if m.contains("no usable metric")),
        "{:?}",
        o.result
    );
    // A wrong key is still an auth failure, never masked as a mapping issue.
    let o = read(
        PanelKind::Generic,
        &origin,
        Some(&p.ca_pem),
        &Credentials::Token(SecretString::new("wrong")),
        &mut Session::default(),
        Some(&spec),
        &lo(),
    )
    .await;
    assert_eq!(o.result.unwrap_err(), PanelError::BadCredentials);
}

#[tokio::test]
async fn sync_now_reads_at_once_and_is_rate_limited() {
    let (_dir, db, key) = test_db();
    let good = start(Flavor::Xui2, "/").await;
    let np = NewPanel {
        kind: PanelKind::ThreeXui,
        name: "sync".into(),
        url: good.url.clone(),
        ca_pem: Some(good.ca_pem.clone()),
        interval_s: 900,
        creds: pw(),
        spec: None,
    };
    let o = np.validate().unwrap();
    let first = ReadOutcome {
        result: Ok(Snapshot::default()),
        ops: vec![],
        latency_ms: 1.0,
    };
    let id = add_with_first(
        &mut lock(&db),
        &key,
        &np,
        &o,
        None,
        &first,
        UnixMillis::now(),
    )
    .unwrap();
    crate::settings::put(
        lock(&db).connection(),
        crate::subs::SETTING_ALLOW_PRIVATE,
        &lo(),
    )
    .unwrap();
    let reads = || -> i64 {
        lock(&db)
            .connection()
            .query_row(
                "SELECT COUNT(*) FROM panel_reads WHERE panel_id = ?1",
                [id],
                |r| r.get(0),
            )
            .unwrap()
    };
    let runner = PanelRunner::new(db.clone(), key, tokio_util::sync::CancellationToken::new());
    runner.clone().dispatch().await.unwrap();
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(
        reads(),
        1,
        "a fresh read is not repeated before its interval"
    );
    request_sync(id, UnixMillis::now()).unwrap();
    assert!(
        request_sync(id, UnixMillis::now()).is_err(),
        "a second request within 30 s is refused"
    );
    runner.clone().dispatch().await.unwrap();
    let t0 = Instant::now();
    while reads() < 2 {
        assert!(t0.elapsed() < Duration::from_secs(10), "sync did not read");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

#[test]
fn operator_addresses_and_resolved_host_names_locate_nodes() {
    let (dir, db, key) = test_db();
    let np = NewPanel {
        kind: PanelKind::Pasarguard,
        name: "PG".into(),
        url: "https://10.0.0.6/".into(),
        ca_pem: None,
        interval_s: 60,
        creds: pw(),
        spec: None,
    };
    let origin = np.validate().unwrap();
    let id = add(&mut lock(&db), &key, &np, &origin, None, UnixMillis(1)).unwrap();
    let g = lock(&db);
    let c = g.connection();
    // PasarGuard's simple list carries no address.
    let n = NodeInfo {
        id: "7".into(),
        name: "n7".into(),
        ..NodeInfo::default()
    };
    let l = node_location(c, id, &n).unwrap();
    assert_eq!(l["address_source"], "none");
    assert_eq!(l["source"], "unknown");
    // The operator gives a literal public IP (1.0.0.7 is US in the table).
    set_node_location(c, id, "7", None, Some(Some("1.0.0.7")), UnixMillis(2)).unwrap();
    let l = node_location(c, id, &n).unwrap();
    assert_eq!(
        (
            l["address_source"].as_str(),
            l["geoip"].as_str(),
            l["source"].as_str()
        ),
        (Some("operator"), Some("US"), Some("geoip"))
    );
    // A manual country keeps the stored address; clearing the country keeps it too.
    set_node_location(c, id, "7", Some("DE"), None, UnixMillis(3)).unwrap();
    assert_eq!(node_location(c, id, &n).unwrap()["source"], "manual");
    set_node_location(c, id, "7", None, None, UnixMillis(4)).unwrap();
    assert_eq!(
        node_location(c, id, &n).unwrap()["operator_address"],
        "1.0.0.7"
    );
    // A host name is resolved in the background; a cached answer is used.
    set_node_location(
        c,
        id,
        "7",
        None,
        Some(Some("n7.example.net")),
        UnixMillis(5),
    )
    .unwrap();
    crate::geoip::seed_resolution("n7.example.net", "1.0.5.1".parse().unwrap());
    let l = node_location(c, id, &n).unwrap();
    assert_eq!(
        (
            l["ip"].as_str(),
            l["geoip"].as_str(),
            l["resolved_from"].as_str()
        ),
        (Some("1.0.5.1"), Some("AU"), Some("n7.example.net"))
    );
    // The panel's own address wins over the operator's.
    let reported = NodeInfo {
        address: Some("203.0.113.9".into()),
        ..n.clone()
    };
    let l = node_location(c, id, &reported).unwrap();
    assert_eq!(
        (l["address_source"].as_str(), l["ip_note"].as_str()),
        (Some("panel"), Some("private or reserved address"))
    );
    // Clearing both removes the row.
    set_node_location(c, id, "7", None, Some(None), UnixMillis(6)).unwrap();
    let rows: i64 = c
        .query_row("SELECT count(*) FROM node_locations", [], |r| r.get(0))
        .unwrap();
    assert_eq!(rows, 0);
    drop(dir);
}
