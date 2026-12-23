//! End-to-end tests of the web panel over real TLS against the real binary.
#![allow(clippy::unwrap_used)]

mod common;
use common::*;
use ivm::config::Config;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::process::{Child, Stdio};
use std::sync::Arc;
use std::time::{Duration, Instant};

const PIN: &str = "012589";

struct Web {
    env: Env,
    cfg: Config,
    port: u16,
    child: Option<Child>,
}

/// Never the same port twice: tests run in parallel, and one would reach the
/// server of the other.
fn free_port() -> u16 {
    static GIVEN: std::sync::Mutex<Vec<u16>> = std::sync::Mutex::new(Vec::new());
    loop {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        let mut given = GIVEN.lock().unwrap();
        if !given.contains(&port) {
            given.push(port);
            return port;
        }
    }
}

impl Web {
    fn new(allowed: &str) -> Self {
        let env = Env::init();
        let mut cfg = Config::load(&env.config).unwrap();
        let port = free_port();
        cfg.web.enabled = true;
        cfg.web.bind = "127.0.0.1".parse().unwrap();
        cfg.web.port = port;
        cfg.web.public_host = "127.0.0.1".into();
        cfg.web.allowed_sources = vec![allowed.parse().unwrap()];
        ivm::ops::tls_lab(&mut cfg).unwrap();
        ivm::ops::write_config(&env.config, &cfg).unwrap();
        ivm::ops::reset_pin(&cfg, Some(ivm::auth::pin::parse(PIN).unwrap())).unwrap();
        Self {
            env,
            cfg,
            port,
            child: None,
        }
    }

    fn start(&mut self) {
        let child = self
            .env
            .ivm()
            .arg("run")
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        self.child = Some(child);
        let t0 = Instant::now();
        while TcpStream::connect(("127.0.0.1", self.port)).is_err() {
            assert!(
                t0.elapsed() < Duration::from_secs(10),
                "web listener did not start"
            );
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    fn stop(&mut self) -> String {
        let mut child = self.child.take().unwrap();
        sigterm(&child);
        let st = wait_bounded(&mut child, Duration::from_secs(8));
        let mut e = String::new();
        child.stderr.take().unwrap().read_to_string(&mut e).unwrap();
        assert!(st.success(), "{st:?}: {e}");
        e
    }

    fn tls_client(&self) -> Arc<rustls::ClientConfig> {
        let ca = std::fs::read(self.cfg.paths.state_dir.join("tls/lab-ca.pem")).unwrap();
        let mut roots = rustls::RootCertStore::empty();
        for c in ivm::pem::certs(&mut ca.as_slice()) {
            roots.add(c.unwrap()).unwrap();
        }
        Arc::new(
            rustls::ClientConfig::builder_with_provider(ivm::tls::provider())
                .with_safe_default_protocol_versions()
                .unwrap()
                .with_root_certificates(roots)
                .with_no_client_auth(),
        )
    }

    /// Raw HTTPS request. `extra` headers are added verbatim.
    fn req(&self, method: &str, path: &str, extra: &[(&str, &str)], body: Option<&str>) -> Resp {
        let tcp = TcpStream::connect(("127.0.0.1", self.port)).unwrap();
        tcp.set_read_timeout(Some(Duration::from_secs(20))).unwrap();
        let name = rustls::pki_types::ServerName::try_from("127.0.0.1").unwrap();
        let conn = rustls::ClientConnection::new(self.tls_client(), name).unwrap();
        let mut s = rustls::StreamOwned::new(conn, tcp);
        let mut head = format!("{method} {path} HTTP/1.1\r\nConnection: close\r\n");
        let has = |k: &str| extra.iter().any(|(h, _)| h.eq_ignore_ascii_case(k));
        if !has("host") {
            head.push_str(&format!("Host: 127.0.0.1:{}\r\n", self.port));
        }
        if !matches!(method, "GET" | "HEAD") && !has("origin") {
            head.push_str(&format!("Origin: https://127.0.0.1:{}\r\n", self.port));
        }
        if method == "POST" && !has("content-type") {
            head.push_str("Content-Type: application/json\r\n");
        }
        for (k, v) in extra {
            if !v.is_empty() {
                head.push_str(&format!("{k}: {v}\r\n"));
            }
        }
        let b = body.unwrap_or("");
        head.push_str(&format!("Content-Length: {}\r\n\r\n", b.len()));
        s.write_all(head.as_bytes()).unwrap();
        s.write_all(b.as_bytes()).unwrap();
        let mut raw = Vec::new();
        let _ = s.read_to_end(&mut raw);
        Resp::parse(&raw)
    }

    fn login(&self, pin: &str) -> Resp {
        self.req(
            "POST",
            "/api/v1/auth/login",
            &[],
            Some(&format!("{{\"pin\":\"{pin}\"}}")),
        )
    }
}

impl Drop for Web {
    fn drop(&mut self) {
        if let Some(mut c) = self.child.take() {
            let _ = c.kill();
            let _ = c.wait();
        }
    }
}

#[derive(Debug)]
struct Resp {
    status: u16,
    headers: Vec<(String, String)>,
    body: String,
}

impl Resp {
    fn parse(raw: &[u8]) -> Self {
        let text = String::from_utf8_lossy(raw).to_string();
        let (head, body) = text.split_once("\r\n\r\n").unwrap_or((&text, ""));
        let mut lines = head.lines();
        let status = lines
            .next()
            .and_then(|l| l.split_whitespace().nth(1))
            .and_then(|s| s.parse().ok())
            .unwrap_or(0);
        let headers = lines
            .filter_map(|l| l.split_once(':'))
            .map(|(k, v)| (k.trim().to_ascii_lowercase(), v.trim().to_string()))
            .collect();
        Self {
            status,
            headers,
            body: body.to_string(),
        }
    }
    fn header(&self, k: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(h, _)| h == k)
            .map(|(_, v)| v.as_str())
    }
    fn json(&self) -> serde_json::Value {
        serde_json::from_str(&self.body).unwrap_or(serde_json::Value::Null)
    }
    fn cookie(&self) -> String {
        let c = self.header("set-cookie").unwrap();
        c.split(';').next().unwrap().to_string()
    }
}

/// Count LISTEN sockets owned by `pid` (from /proc, like `ss -ltnp`).
fn listening_sockets(pid: u32) -> usize {
    let inodes: Vec<String> = std::fs::read_dir(format!("/proc/{pid}/fd"))
        .unwrap()
        .filter_map(|e| std::fs::read_link(e.ok()?.path()).ok())
        .filter_map(|l| {
            l.to_str()?
                .strip_prefix("socket:[")?
                .strip_suffix(']')
                .map(str::to_string)
        })
        .collect();
    ["/proc/net/tcp", "/proc/net/tcp6"]
        .iter()
        .filter_map(|f| std::fs::read_to_string(f).ok())
        .flat_map(|t| t.lines().skip(1).map(str::to_string).collect::<Vec<_>>())
        .filter(|l| {
            let c: Vec<&str> = l.split_whitespace().collect();
            c.get(3) == Some(&"0A") && c.get(9).is_some_and(|i| inodes.iter().any(|x| x == i))
        })
        .count()
}

#[test]
fn engine_only_mode_opens_no_listener() {
    let env = Env::init();
    let mut child = env
        .ivm()
        .arg("run")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    std::thread::sleep(Duration::from_millis(1_500));
    assert_eq!(listening_sockets(child.id()), 0);
    sigterm(&child);
    assert!(wait_bounded(&mut child, Duration::from_secs(5)).success());
}

#[test]
fn port_collision_leaves_engine_and_other_service_running() {
    let mut w = Web::new("127.0.0.1/32");
    let other = TcpListener::bind(("127.0.0.1", w.port)).unwrap();
    let mut child = w
        .env
        .ivm()
        .arg("run")
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    std::thread::sleep(Duration::from_millis(2_200));
    assert!(
        child.try_wait().unwrap().is_none(),
        "engine must keep running"
    );
    let (code, v) = status_json(&w.env);
    assert_eq!(code, 0, "{v}");
    assert_eq!(listening_sockets(child.id()), 0);
    // The other service's socket is untouched.
    assert_eq!(other.local_addr().unwrap().port(), w.port);
    w.child = Some(child);
    let log = w.stop();
    assert!(log.contains("web panel not started"), "{log}");
}

#[test]
fn login_session_csrf_and_logout() {
    let mut w = Web::new("127.0.0.1/32");
    w.start();
    // Unauthenticated session probe and protected route.
    assert_eq!(
        w.req("GET", "/api/v1/session", &[], None).json()["authenticated"],
        false
    );
    assert_eq!(w.req("GET", "/api/v1/status", &[], None).status, 401);
    // Login page and assets are served with security headers.
    // Unauthenticated "/" redirects to the sign-in page.
    let root = w.req("GET", "/", &[], None);
    assert_eq!(root.status, 303);
    assert_eq!(root.header("location"), Some("login"));
    let page = w.req("GET", "/login", &[], None);
    assert_eq!(page.status, 200);
    assert!(page.body.contains("Enter your access code"));
    let csp = page.header("content-security-policy").unwrap();
    assert!(csp.contains("default-src 'none'") && csp.contains("frame-ancestors 'none'"));
    assert_eq!(page.header("cache-control"), Some("no-store"));
    assert!(page.header("access-control-allow-origin").is_none());
    assert_eq!(w.req("GET", "/assets/app.js", &[], None).status, 200);

    let bad = w.login("012588");
    assert_eq!(bad.status, 401);
    assert_eq!(bad.json()["error"], "invalid_pin");
    assert!(bad.header("set-cookie").is_none());

    let ok = w.login(PIN);
    assert_eq!(ok.status, 200, "{ok:?}");
    let set = ok.header("set-cookie").unwrap();
    for attr in [
        "__Host-ivm_session=",
        "Path=/",
        "Secure",
        "HttpOnly",
        "SameSite=Strict",
    ] {
        assert!(set.contains(attr), "{set}");
    }
    assert!(!set.contains("Domain"), "{set}");
    let csrf = ok.json()["csrf"].as_str().unwrap().to_string();
    let cookie = ok.cookie();

    let s = w.req("GET", "/api/v1/session", &[("Cookie", &cookie)], None);
    assert_eq!(s.json()["authenticated"], true);
    assert_eq!(s.json()["csrf"], csrf.as_str());
    let ov = w.req("GET", "/api/v1/status", &[("Cookie", &cookie)], None);
    assert_eq!(ov.status, 200);
    assert!(ov.json()["status"]["uptime"]["source"] == "/proc/uptime");
    let st = w.req("GET", "/api/v1/settings", &[("Cookie", &cookie)], None);
    assert_eq!(
        st.json()["web"]["certificate"]["subject_alt_names"][0],
        "127.0.0.1"
    );

    // Logout needs the CSRF token.
    assert_eq!(
        w.req(
            "POST",
            "/api/v1/auth/logout",
            &[("Cookie", &cookie)],
            Some("{}")
        )
        .status,
        403
    );
    assert_eq!(
        w.req(
            "POST",
            "/api/v1/auth/logout",
            &[("Cookie", &cookie), ("X-CSRF-Token", "forged")],
            Some("{}")
        )
        .status,
        403
    );
    let out = w.req(
        "POST",
        "/api/v1/auth/logout",
        &[("Cookie", &cookie), ("X-CSRF-Token", &csrf)],
        Some("{}"),
    );
    assert_eq!(out.status, 200);
    assert!(out.header("set-cookie").unwrap().contains("Max-Age=0"));
    assert_eq!(
        w.req("GET", "/api/v1/status", &[("Cookie", &cookie)], None)
            .status,
        401
    );
    w.stop();
}

#[test]
fn pin_formats_digits_and_lengths() {
    let mut w = Web::new("127.0.0.1/32");
    w.start();
    // Persian and Arabic-Indic digits are normalized on the server.
    assert_eq!(w.login("۰۱۲۵۸۹").status, 200);
    assert_eq!(w.login("٠١٢٥٨٩").status, 200);
    // Wrong lengths fail (no truncation).
    for p in ["01258", "0125890", "01258900"] {
        assert_eq!(w.login(p).status, 401, "{p}");
    }
    // Not JSON / unknown fields also fail generically.
    assert_eq!(
        w.req("POST", "/api/v1/auth/login", &[], Some("pin=012589"))
            .status,
        401
    );
    assert_eq!(
        w.req(
            "POST",
            "/api/v1/auth/login",
            &[],
            Some(r#"{"pin":"012589","x":1}"#)
        )
        .status,
        401
    );
    w.stop();
}

#[test]
fn request_controls() {
    let mut w = Web::new("127.0.0.1/32");
    w.start();
    let body = Some(r#"{"pin":"012589"}"#);
    assert_eq!(
        w.req("GET", "/", &[("Host", "evil.example.com")], None)
            .status,
        421
    );
    assert_eq!(
        w.req(
            "POST",
            "/api/v1/auth/login",
            &[("Origin", "https://evil.example.com")],
            body
        )
        .status,
        403
    );
    assert_eq!(
        w.req(
            "POST",
            "/api/v1/auth/login",
            &[("Origin", &format!("http://127.0.0.1:{}", w.port))],
            body
        )
        .status,
        403
    );
    assert_eq!(
        w.req("GET", "/", &[("X-Forwarded-For", "203.0.113.9")], None)
            .status,
        400
    );
    assert_eq!(
        w.req(
            "POST",
            "/api/v1/auth/login",
            &[("Forwarded", "for=203.0.113.9")],
            body
        )
        .status,
        400
    );
    assert_eq!(
        w.req(
            "POST",
            "/api/v1/auth/login",
            &[("Content-Type", "text/plain")],
            body
        )
        .status,
        415
    );
    let big = format!(r#"{{"pin":"{}"}}"#, "1".repeat(9_000));
    assert_eq!(
        w.req("POST", "/api/v1/auth/login", &[], Some(&big)).status,
        413
    );
    // None of the refused requests created a session or consumed the login.
    assert_eq!(w.login(PIN).status, 200);
    w.stop();
}

#[test]
fn rate_limits_persist_across_restart_and_reset_clears_them() {
    let mut w = Web::new("127.0.0.1/32");
    w.start();
    let good = w.login(PIN);
    let cookie = good.cookie();
    for _ in 0..5 {
        assert_eq!(w.login("730416").status, 401);
    }
    let limited = w.login(PIN);
    assert_eq!(limited.status, 429, "{limited:?}");
    let ra: u64 = limited.header("retry-after").unwrap().parse().unwrap();
    assert!(ra > 800 && ra <= 900, "{ra}");
    w.stop();
    w.start();
    assert_eq!(w.login(PIN).status, 429, "limits must survive a restart");
    // Root recovery while running: new verifier, lockout cleared, sessions revoked.
    ivm::ops::reset_pin(&w.cfg, Some(ivm::auth::pin::parse("481593").unwrap())).unwrap();
    assert_eq!(
        w.req("GET", "/api/v1/status", &[("Cookie", &cookie)], None)
            .status,
        401
    );
    assert_eq!(w.login(PIN).status, 401, "old PIN must stop working");
    assert_eq!(w.login("481593").status, 200);
    w.stop();
}

#[test]
fn concurrent_attempts_respect_the_global_budget() {
    let mut w = Web::new("127.0.0.1/32");
    w.start();
    let w = Arc::new(w);
    let hs: Vec<_> = (0..10)
        .map(|_| {
            let w = w.clone();
            std::thread::spawn(move || w.login("730416").status)
        })
        .collect();
    let mut codes: Vec<u16> = hs.into_iter().map(|h| h.join().unwrap()).collect();
    codes.sort_unstable();
    assert_eq!(codes.iter().filter(|&&c| c == 401).count(), 5, "{codes:?}");
    assert_eq!(codes.iter().filter(|&&c| c == 429).count(), 5, "{codes:?}");
    let mut w = Arc::try_unwrap(w).ok().unwrap();
    w.stop();
}

#[test]
fn local_check_works_with_source_restrictions() {
    // Only 10.0.0.0/8 may connect from outside; this host's own health
    // check over loopback is still served (and still needs to sign in).
    let mut w = Web::new("10.0.0.0/8");
    w.start();
    let r = ivm::ops::local_https_check(&w.cfg);
    assert!(r.is_ok(), "{r:?}");
    assert_eq!(w.req("GET", "/api/v1/status", &[], None).status, 401);
    w.stop();
    // The decision for other sources: denied before TLS.
    assert!(!ivm::web::source_allowed(
        &w.cfg.web,
        "198.51.100.7".parse().unwrap()
    ));
    assert!(!ivm::web::from_this_host(
        "198.51.100.7".parse().unwrap(),
        Some("127.0.0.1".parse().unwrap())
    ));
}

#[test]
fn panel_path_serves_everything_under_the_secret_path_only() {
    let mut w = Web::new("127.0.0.1/32");
    let p = "K9mPx7Qa2VrN8sLd";
    w.cfg.web.panel_path = p.into();
    ivm::ops::write_config(&w.env.config, &w.cfg).unwrap();
    w.start();
    // Nothing at the root or under a wrong path; the same generic 404.
    for bad in [
        "/",
        "/login",
        "/api/v1/session",
        "/assets/app.js",
        "/K9mPx7Qa2VrN8sLX/",
        "/k9mpx7qa2vrn8sld/login",
    ] {
        let r = w.req("GET", bad, &[], None);
        assert_eq!(r.status, 404, "{bad}");
        assert!(!r.body.contains(p), "{bad}");
        assert!(r.header("location").is_none(), "{bad}");
    }
    let r = w.req("GET", &format!("/{p}"), &[], None);
    assert_eq!(r.status, 308);
    assert_eq!(r.header("location"), Some(format!("/{p}/").as_str()));
    let r = w.req("GET", &format!("/{p}/"), &[], None);
    assert_eq!(r.status, 303);
    assert_eq!(r.header("location"), Some("login"));
    let page = w.req("GET", &format!("/{p}/login"), &[], None);
    assert_eq!(page.status, 200);
    // Assets are referenced relatively, so they resolve under the path.
    assert!(page.body.contains("href=\"assets/app.css\""));
    assert!(!page.body.contains("\"/assets/"));
    for a in [
        "assets/app.js",
        "assets/app.css",
        "assets/shell.js",
        "settings.js",
        "style.css",
        "app.js",
    ] {
        assert_eq!(
            w.req("GET", &format!("/{p}/{a}"), &[], None).status,
            200,
            "{a}"
        );
    }
    let s = w
        .req("GET", &format!("/{p}/api/v1/session"), &[], None)
        .json();
    assert_eq!(s["authenticated"], false);
    assert_eq!(s["credential"]["kind"], "code");
    assert_eq!(s["credential"]["length"], 6);
    // Sign in, use the API and sign out under the path.
    let login = w.req(
        "POST",
        &format!("/{p}/api/v1/auth/login"),
        &[],
        Some(&format!("{{\"pin\":\"{PIN}\"}}")),
    );
    assert_eq!(login.status, 200);
    let cookie = login.cookie();
    let csrf = login.json()["csrf"].as_str().unwrap().to_string();
    let st = w.req(
        "GET",
        &format!("/{p}/api/v1/status"),
        &[("Cookie", &cookie)],
        None,
    );
    assert_eq!(st.status, 200);
    let dash = w.req("GET", &format!("/{p}/"), &[("Cookie", &cookie)], None);
    assert_eq!(dash.status, 200);
    let out = w.req(
        "POST",
        &format!("/{p}/api/v1/auth/logout"),
        &[("Cookie", &cookie), ("X-CSRF-Token", &csrf)],
        Some("{}"),
    );
    assert!(out.status == 200 || out.status == 204, "{}", out.status);
    assert_eq!(
        w.req(
            "GET",
            &format!("/{p}/api/v1/status"),
            &[("Cookie", &cookie)],
            None
        )
        .status,
        401
    );
    // The local health check uses the path.
    assert!(ivm::ops::local_https_check(&w.cfg).is_ok());
    let log = w.stop();
    assert!(!log.contains(p), "panel path leaked into the log");
}

#[test]
fn eight_digit_codes_and_passwords_sign_in() {
    let mut w = Web::new("127.0.0.1/32");
    let code = "73041682";
    ivm::ops::reset_pin(&w.cfg, Some(ivm::auth::pin::parse(code).unwrap())).unwrap();
    w.start();
    let s = w.req("GET", "/api/v1/session", &[], None).json();
    assert_eq!(s["credential"]["length"], 8);
    assert_eq!(w.login("73041681").status, 401);
    assert_eq!(w.login("۷۳۰۴۱۶۸۲").status, 200);
    w.stop();
    ivm::ops::reset_pin(
        &w.cfg,
        Some(ivm::auth::pin::parse("Gold-Panel-2026").unwrap()),
    )
    .unwrap();
    w.start();
    let s = w.req("GET", "/api/v1/session", &[], None).json();
    assert_eq!(s["credential"]["kind"], "password");
    assert!(s["credential"].get("length").is_none());
    assert_eq!(w.login("Gold-Panel-2025").status, 401);
    assert_eq!(w.login("Gold-Panel-2026").status, 200);
    w.stop();
}

#[test]
fn local_https_check_passes_for_lab_certificate() {
    let mut w = Web::new("127.0.0.1/32");
    w.start();
    let r = ivm::ops::local_https_check(&w.cfg);
    assert!(r.is_ok(), "{r:?}");
    let _: SocketAddr = format!("127.0.0.1:{}", w.port).parse().unwrap();
    w.stop();
}

#[test]
fn dashboard_assets_and_overview_contract() {
    let mut w = Web::new("127.0.0.1/32");
    w.start();
    // Assets are served with the right MIME types.
    for (path, mime) in [
        ("/style.css", "text/css"),
        ("/app.js", "text/javascript"),
        ("/ui.js", "text/javascript"),
        ("/fx.js", "text/javascript"),
        ("/session.js", "text/javascript"),
        ("/pop.js", "text/javascript"),
        ("/diagnose.js", "text/javascript"),
        ("/overview.js", "text/javascript"),
        ("/network.js", "text/javascript"),
        ("/nodes.js", "text/javascript"),
        ("/panels.js", "text/javascript"),
        ("/subs.js", "text/javascript"),
        ("/alerts.js", "text/javascript"),
        ("/telegram.js", "text/javascript"),
        ("/settings.js", "text/javascript"),
    ] {
        let r = w.req("GET", path, &[], None);
        assert_eq!(r.status, 200, "{path}");
        assert!(
            r.header("content-type").unwrap().starts_with(mime),
            "{path}"
        );
    }
    // The contract is private.
    assert_eq!(w.req("GET", "/api/v1/overview", &[], None).status, 401);
    let cookie = w.login(PIN).cookie();
    let dash = w.req("GET", "/", &[("Cookie", &cookie)], None);
    assert_eq!(dash.status, 200);
    assert!(dash.body.contains("app.js") && dash.body.contains("session.js"));
    // The scripts of a page are loaded when it is opened.
    assert!(!dash.body.contains("network.js") && !dash.body.contains("settings.js"));
    assert!(!dash.body.contains("preview.js"));
    // Wait for the first host-metrics samples (1 s interval in tests).
    let t0 = Instant::now();
    let v = loop {
        let r = w.req("GET", "/api/v1/overview", &[("Cookie", &cookie)], None);
        if r.status == 200 {
            break r.json();
        }
        assert_eq!(r.json()["error"], "no_samples_yet", "{r:?}");
        assert!(t0.elapsed() < Duration::from_secs(10));
        std::thread::sleep(Duration::from_millis(300));
    };
    assert_eq!(v["interval"], 1);
    let at = v["at"].as_i64().unwrap();
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as i64;
    assert!(at <= now && now - at < 10_000);
    assert!(v["ram"].as_f64().unwrap() > 0.0);
    assert!(v["uptime"].as_f64().unwrap() > 0.0);
    // Not observable yet: null or nothing counted, never zero or ok.
    assert!(
        v["online_users"].is_null(),
        "no panel: online is unknown, not zero"
    );
    assert_eq!(v["alerts"], 0, "incidents are evaluated: a known zero");
    let none = serde_json::json!({ "total": 0, "ok": 0, "bad": 0 });
    for k in ["nodes", "panels", "vpn_nodes", "feeds", "monitors"] {
        assert_eq!(v[k], none, "{k}");
    }
    for (k, n) in v["configs"].as_object().unwrap() {
        assert_eq!(n, 0, "configs.{k}");
    }
    assert!(v["incidents"].as_array().unwrap().is_empty());
    w.stop();
}

#[test]
fn panels_api_contract() {
    let mut w = Web::new("127.0.0.1/32");
    w.start();
    assert_eq!(w.req("GET", "/api/v1/panels", &[], None).status, 401);
    assert_eq!(w.req("GET", "/panels.js", &[], None).status, 200);
    let ok = w.login(PIN);
    let csrf = ok.json()["csrf"].as_str().unwrap().to_string();
    let cookie = ok.cookie();
    let h = [
        ("Cookie", cookie.as_str()),
        ("X-CSRF-Token", csrf.as_str()),
        ("Content-Type", "application/json"),
    ];
    let v = w.req("GET", "/api/v1/panels", &h[..1], None).json();
    assert_eq!(v["panels"].as_array().unwrap().len(), 0);
    assert_eq!(v["catalog"].as_array().unwrap().len(), 14);
    assert_eq!(v["verified_live"], 0);
    // Mutations need the CSRF token.
    let body = r#"{"kind":"3x-ui","name":"A","url":"https://127.0.0.1:1/","auth":"password","username":"u","password":"p"}"#;
    assert_eq!(
        w.req("POST", "/api/v1/panels/test", &[h[0], h[2]], Some(body))
            .status,
        403
    );
    // Plain HTTP is refused before any connection.
    let r = w.req(
        "POST",
        "/api/v1/panels/test",
        &h,
        Some(&body.replace("https://", "http://")),
    );
    assert_eq!(r.status, 400);
    assert_eq!(r.json()["error"]["kind"], "invalid_url");
    // A loopback panel without owner approval is refused before any
    // connection, with a corrective action (address policy, V04).
    let r = w.req("POST", "/api/v1/panels/test", &h, Some(body));
    assert_eq!(r.status, 422, "{}", r.body);
    assert_eq!(r.json()["error"]["kind"], "refused");
    assert!(
        r.json()["error"]["action"]
            .as_str()
            .unwrap()
            .contains("allowed network")
    );
    assert!(!r.body.contains("\"p\""), "password echoed: {}", r.body);
    // Saving requires explicit approval and a successful test.
    let r = w.req("POST", "/api/v1/panels", &h, Some(body));
    assert_eq!(r.json()["error"], "approval_required");
    let approved = body.replace("{", r#"{"approve":true,"#);
    let r = w.req("POST", "/api/v1/panels", &h, Some(&approved));
    assert_eq!(r.status, 422);
    let v = w.req("GET", "/api/v1/panels", &h[..1], None).json();
    assert_eq!(v["panels"].as_array().unwrap().len(), 0, "nothing stored");
    assert_eq!(
        w.req("DELETE", "/api/v1/panels/99", &h[..2], None).status,
        404
    );
    w.stop();
}

#[test]
fn charts_and_tools_refuse_what_they_were_not_made_for() {
    let mut w = Web::new("127.0.0.1/32");
    w.start();
    let ok = w.login(PIN);
    let csrf = ok.json()["csrf"].as_str().unwrap().to_string();
    let cookie = ok.cookie();
    let h = [("Cookie", cookie.as_str()), ("X-CSRF-Token", csrf.as_str())];
    let get = |p: &str| w.req("GET", &format!("/api/v1/{p}"), &h[..1], None);

    // Charts: known ranges and parts, ids that exist, nothing else.
    for r in ["1h", "6h", "24h", "7d", "30d"] {
        let v = get(&format!("charts?range={r}&parts=host,subs,traffic"));
        assert_eq!(v.status, 200, "{r}: {}", v.body);
        let v = v.json();
        for part in ["host", "subs", "traffic"] {
            let n = v[part]["n"].as_u64().unwrap();
            assert!((1..=300).contains(&n), "{r} {part}: {n}");
        }
        assert!(
            v["traffic"]["down"]
                .as_array()
                .unwrap()
                .iter()
                .all(serde_json::Value::is_null)
        );
    }
    for q in [
        "",
        "?range=2h&parts=host",
        "?range=24h&parts=secrets",
        "?range=24h&parts=",
        "?range=24h&parts=host&monitor=x",
        "?range=24h&parts=host&sql=1",
        "?range=24h&parts=monitor&monitor=1&family=v5",
    ] {
        assert_eq!(get(&format!("charts{q}")).status, 400, "{q}");
    }
    for q in [
        "monitor&monitor=99",
        "node&node=99",
        "traffic&panel=99",
        "subs&sub=99",
        "node&node=-1",
    ] {
        assert_eq!(
            get(&format!("charts?range=24h&parts={q}")).status,
            404,
            "{q}"
        );
    }

    // Tools: every request that is not a plain destination is refused, and
    // the answer never repeats what was sent.
    let run = |b: &str| w.req("POST", "/api/v1/tools", &h, Some(b));
    let long = "a".repeat(300);
    for t in [
        "https://example.com/x",
        "example.com/x",
        "example.com:443",
        "user@example.com",
        "example.com; id",
        "$(id).example.com",
        "-oProxyCommand=x",
        "ex ample.com",
        "ex\\nample.com",
        "\u{4f8b}\u{5b50}.example",
        "0x7f000001",
        "2130706433",
        "127.1",
        "",
        &long,
    ] {
        let r = run(&format!(r#"{{"run":{{"tool":"ping","target":"{t}"}}}}"#));
        assert_eq!(r.status, 400, "{t:?}: {}", r.body);
        assert!(
            !r.body.contains("ProxyCommand") && !r.body.contains(&long),
            "{}",
            r.body
        );
    }
    for b in [
        "{}",
        "[]",
        r#"{"run":{"tool":"shell","target":"example.com"}}"#,
        r#"{"run":{"tool":"ping","target":"example.com","command":"id"}}"#,
        r#"{"run":{"tool":"tcp","target":"example.com","port":0}}"#,
        r#"{"run":{"tool":"tcp","target":"example.com","port":70000}}"#,
        r#"{"run":{"tool":"ping","target":"example.com","count":1000}}"#,
        r#"{"run":{"tool":"mtu","target":"example.com","min":10}}"#,
        r#"{"run":{"tool":"mtu","target":"example.com","min":1500,"max":1000}}"#,
        r#"{"run":{"tool":"dns","target":"example.com","resolver":"192.0.2.53"}}"#,
        r#"{"run":{"tool":"dns","target":"example.com","resolver":"127.0.0.1"}}"#,
        r#"{"run":{"tool":"tls","target":"example.com","sni":"a b"}}"#,
        r#"{"source":99,"run":{"tool":"ping","target":"example.com"}}"#,
    ] {
        assert_eq!(run(b).status, 400, "{b}");
    }
    let big = format!(
        r#"{{"run":{{"tool":"ping","target":"{}"}}}}"#,
        "a".repeat(5000)
    );
    assert_eq!(run(&big).status, 413);
    // Another site cannot start one, even with the cookie and the token.
    let evil = [h[0], h[1], ("Origin", "https://attacker.example")];
    let b = r#"{"run":{"tool":"ping","target":"127.0.0.1"}}"#;
    assert_eq!(w.req("POST", "/api/v1/tools", &evil, Some(b)).status, 403);
    // The server's own private addresses need the approval of a monitor.
    w.stop();
    w.start(); // the refused ones above counted as starts
    let ok = w.login(PIN);
    let csrf = ok.json()["csrf"].as_str().unwrap().to_string();
    let cookie = ok.cookie();
    let h = [("Cookie", cookie.as_str()), ("X-CSRF-Token", csrf.as_str())];
    let id = w.req("POST", "/api/v1/tools", &h, Some(b)).json()["id"]
        .as_i64()
        .unwrap();
    let t0 = Instant::now();
    let v = loop {
        let v = w
            .req("GET", &format!("/api/v1/diagnose/{id}"), &h[..1], None)
            .json();
        if v["state"] != "queued" && v["state"] != "running" {
            break v;
        }
        assert!(t0.elapsed() < Duration::from_secs(20));
        std::thread::sleep(Duration::from_millis(200));
    };
    assert!(
        v["report"]["problem"]
            .as_str()
            .unwrap()
            .contains("private network"),
        "{v}"
    );
    assert!(v["report"]["steps"].as_array().unwrap().is_empty());
    // A run that is over, or never was, cannot be stopped or found.
    let stop = |id: i64| {
        w.req(
            "POST",
            &format!("/api/v1/diagnose/{id}/cancel"),
            &h,
            Some("{}"),
        )
    };
    assert_eq!(stop(id).json()["stopped"], false);
    assert_ne!(stop(999).json()["stopped"], true);
    assert_eq!(
        w.req("GET", "/api/v1/diagnose/999", &h[..1], None).status,
        404
    );
    // History: filters are values, never part of a query.
    let list = |q: &str| w.req("GET", &format!("/api/v1/runs?{q}"), &h[..1], None);
    assert_eq!(list("since=0").json()["runs"].as_array().unwrap().len(), 1);
    assert_eq!(
        list("since=0&source=mother&kind=tool&q=127").json()["runs"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    for q in [
        "since=0&q=%27%20OR%201=1--",
        "since=0&q=%25",
        "since=0&source=7",
        "since=0&before=1",
    ] {
        assert_eq!(list(q).json()["runs"].as_array().unwrap().len(), 0, "{q}");
    }
    // Too many starts in one minute.
    let n = (0..11)
        .filter(|_| w.req("POST", "/api/v1/tools", &h, Some(b)).status == 429)
        .count();
    assert!(n >= 1, "no limit");
    w.stop();
}

#[test]
fn larger_bodies_only_where_needed() {
    let mut w = Web::new("127.0.0.1/32");
    w.start();
    let ok = w.login(PIN);
    let csrf = ok.json()["csrf"].as_str().unwrap().to_string();
    let cookie = ok.cookie();
    let h = [
        ("Cookie", cookie.as_str()),
        ("X-CSRF-Token", csrf.as_str()),
        ("Content-Type", "application/json"),
    ];
    // ~160 KiB of pasted share links is accepted (not 413) and imported.
    let lines: Vec<String> = (0..2000)
        .map(|i| {
            format!("vless://00000000-0000-4000-8000-{i:012}@h{i}.example.com:443?security=tls")
        })
        .collect();
    let body = serde_json::json!({"content": lines.join("\n"), "name": "Pasted", "approve": true})
        .to_string();
    assert!(body.len() > 100 * 1024);
    let r = w.req("POST", "/api/v1/subscriptions", &h, Some(&body));
    assert_eq!(r.status, 201, "{r:?}");
    assert_eq!(r.json()["configs"], 2000);
    // The pasted text never comes back.
    let list = w.req("GET", "/api/v1/subscriptions", &h[..1], None);
    assert!(!list.body.contains("h1999.example.com"));
    // Other endpoints keep the 8 KiB limit.
    let big = format!(r#"{{"cidrs":["{}"],"approve":true}}"#, "1".repeat(9_000));
    assert_eq!(
        w.req("POST", "/api/v1/settings/internal-ranges", &h, Some(&big))
            .status,
        413
    );
    w.stop();
}

#[test]
fn access_code_change_and_web_backup() {
    let mut w = Web::new("127.0.0.1/32");
    w.start();
    let ok = w.login(PIN);
    let csrf = ok.json()["csrf"].as_str().unwrap().to_string();
    let cookie = ok.cookie();
    let auth = [("Cookie", cookie.as_str()), ("X-CSRF-Token", csrf.as_str())];
    let body = |cur: &str, new: &str| format!(r#"{{"current":"{cur}","new":"{new}"}}"#);
    // CSRF is required for both actions.
    let no_csrf = [("Cookie", cookie.as_str())];
    let b = body(PIN, "40719385");
    assert_eq!(
        w.req("POST", "/api/v1/auth/code", &no_csrf, Some(&b))
            .status,
        403
    );
    assert_eq!(
        w.req("POST", "/api/v1/backup", &no_csrf, Some("{}")).status,
        403
    );
    // A weak new code is refused before the current code is checked.
    let weak = w.req(
        "POST",
        "/api/v1/auth/code",
        &auth,
        Some(&body("999999", "12345678")),
    );
    assert_eq!(weak.status, 422, "{weak:?}");
    assert_eq!(weak.json()["error"], "weak_code");
    // Unknown fields are rejected.
    assert_eq!(
        w.req(
            "POST",
            "/api/v1/auth/code",
            &auth,
            Some(r#"{"current":"1","new":"2","x":1}"#)
        )
        .status,
        400
    );
    // Wrong current code: refused, session kept.
    let wrong = w.req(
        "POST",
        "/api/v1/auth/code",
        &auth,
        Some(&body("012588", "40719385")),
    );
    assert_eq!(wrong.status, 401);
    assert_eq!(w.req("GET", "/api/v1/status", &no_csrf, None).status, 200);

    // Backup: written on the server, never returned; one per minute.
    let bk = w.req("POST", "/api/v1/backup", &auth, Some("{}"));
    assert_eq!(bk.status, 200, "{bk:?}");
    let j = bk.json();
    let file =
        std::path::Path::new(j["directory"].as_str().unwrap()).join(j["file"].as_str().unwrap());
    assert!(
        file.extension().is_some_and(|e| e == "ivmbak") && file.is_file(),
        "{file:?}"
    );
    assert!(!bk.body.contains("BEGIN") && bk.body.len() < 2000);
    assert_eq!(
        w.req("POST", "/api/v1/backup", &auth, Some("{}")).status,
        429
    );

    // A valid change signs every session out; only the new code works.
    let ch = w.req("POST", "/api/v1/auth/code", &auth, Some(&b));
    assert_eq!(ch.status, 200, "{ch:?}");
    assert_eq!(ch.json()["signed_out"], true);
    assert_eq!(w.req("GET", "/api/v1/status", &no_csrf, None).status, 401);
    assert_eq!(w.login(PIN).status, 401);
    assert_eq!(w.login("40719385").status, 200);
    w.stop();
}

/// Every API route, read from the router's source so that none is forgotten.
fn api_routes() -> Vec<(String, String)> {
    let src = include_str!("../src/web/api.rs");
    let mut out = Vec::new();
    for part in src.split(".route(").skip(1) {
        let mut q = part.split('"');
        let path = q.nth(1).unwrap();
        // The handler ends where the parenthesis of `.route(` closes.
        let (mut depth, mut end) = (1, part.len());
        for (i, ch) in part.char_indices() {
            depth += i32::from(ch == '(') - i32::from(ch == ')');
            if depth == 0 {
                end = i;
                break;
            }
        }
        let handler = &part[..end];
        for m in ["get", "post", "put", "delete", "patch"] {
            let call = format!("{m}(");
            let used = handler
                .match_indices(&call)
                .any(|(i, _)| !handler[..i].ends_with(|c: char| c.is_alphanumeric() || c == '_'));
            if used && path.starts_with("/api/") {
                out.push((m.to_uppercase(), path.replace("{id}", "1")));
            }
        }
    }
    out
}

#[test]
fn every_api_route_needs_a_session_and_every_change_a_csrf_token() {
    // Open by design: sign-in and its state. Calls of nodes are not below
    // /api and carry their own credentials.
    let open = |p: &str| {
        [
            "/api/v1/auth/login",
            "/api/v1/auth/logout",
            "/api/v1/session",
        ]
        .contains(&p)
    };
    let mut w = Web::new("127.0.0.1/32");
    w.start();
    let routes = api_routes();
    assert!(routes.len() > 60, "only {} routes found", routes.len());
    let cookie = w.login(PIN).cookie();
    let mut wrong = Vec::new();
    for (m, p) in routes.iter().filter(|r| !open(&r.1)) {
        let p = p.replace(['{', '}'], "");
        let body = (m != "GET").then_some("{}");
        let r = w.req(m, &p, &[], body);
        if r.status != 401 {
            wrong.push(format!("{m} {p} without session: {}", r.status));
        }
        if m != "GET" {
            let r = w.req(m, &p, &[("Cookie", cookie.as_str())], body);
            if r.status != 403 {
                wrong.push(format!("{m} {p} without token: {}", r.status));
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
    w.stop();
}
