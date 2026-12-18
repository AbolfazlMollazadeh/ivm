//! Supervised `shoes` worker for TCP-based families.
//!
//! The worker gets a generated configuration (JSON, which shoes' YAML parser
//! accepts) with exactly one SOCKS5 inbound on 127.0.0.1 and one rule whose
//! only route is the configuration under test, pinned to the IP that IVM
//! resolved and approved. There is no direct outbound. It runs with
//! resource limits (`prlimit`), dies with its parent (`setpriv
//! --pdeathsig`), and its private temporary directory is removed afterwards.

use std::net::SocketAddr;
use std::path::Path;
use std::process::Stdio;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::{Destination, Env, Outcome, TestResult, https_request, ms, socks_connect};
use crate::subs::parse::{Family, ProxyConfig, Security, Transport};

pub const ENGINE: &str = "shoes 0.3.2";
/// Temporary directories of workers start with this prefix (orphan scan).
pub const TMP_PREFIX: &str = "ivm-pt-";

const SS_CIPHERS: &[&str] = &[
    "aes-128-gcm",
    "aes-256-gcm",
    "chacha20-ietf-poly1305",
    "2022-blake3-aes-128-gcm",
    "2022-blake3-aes-256-gcm",
    "2022-blake3-chacha20-ietf-poly1305",
];

fn vmess_cipher(m: Option<&str>) -> Result<&'static str, String> {
    match m.unwrap_or("auto") {
        // V2Ray's "auto" selects AES-128-GCM on AES-capable amd64/arm64.
        "auto" | "aes-128-gcm" => Ok("aes-128-gcm"),
        "chacha20-poly1305" => Ok("chacha20-poly1305"),
        "none" => Ok("none"),
        other => Err(format!(
            "VMess security {other:?} is not supported by {ENGINE}"
        )),
    }
}

pub fn supported(c: &ProxyConfig) -> Result<(), String> {
    if let Transport::Other { name } = &c.transport {
        return Err(format!("transport {name:?} is not supported by {ENGINE}"));
    }
    if matches!(c.transport, Transport::Quic | Transport::Udp) {
        return Err("UDP transports are not supported by this engine".into());
    }
    if let Some(f) = &c.flow {
        if f != "xtls-rprx-vision" {
            return Err(format!("flow {f:?} is not supported"));
        }
        if matches!(c.security, Security::None) || !matches!(c.transport, Transport::Tcp) {
            return Err("XTLS Vision needs TLS or REALITY over TCP".into());
        }
    }
    match c.family {
        Family::Shadowsocks => {
            let m = c.method.as_deref().unwrap_or("");
            if !SS_CIPHERS.contains(&m) {
                return Err(format!(
                    "Shadowsocks cipher {m:?} is not supported by {ENGINE}"
                ));
            }
        }
        Family::Vmess => {
            vmess_cipher(c.method.as_deref())?;
        }
        Family::Socks5 if !matches!(c.security, Security::None) => {
            return Err("SOCKS5 over TLS is not supported".into());
        }
        _ => {}
    }
    if matches!(c.security, Security::Reality { .. })
        && c.family != Family::Vless
        && c.family != Family::Trojan
    {
        return Err("REALITY is supported with VLESS and Trojan only".into());
    }
    Ok(())
}

/// The client protocol for shoes, outermost layer first.
fn client_protocol(c: &ProxyConfig) -> Result<Value, String> {
    let mut inner = match c.family {
        Family::Vless => json!({"type": "vless", "user_id": c.secret}),
        Family::Vmess => {
            json!({"type": "vmess", "cipher": vmess_cipher(c.method.as_deref())?, "user_id": c.secret})
        }
        Family::Trojan => json!({"type": "trojan", "password": c.secret}),
        Family::Shadowsocks => {
            json!({"type": "shadowsocks", "cipher": c.method, "password": c.secret})
        }
        Family::Socks5 | Family::Http => {
            let mut v = json!({"type": if c.family == Family::Http { "http" } else { "socks" }});
            if let Some(u) = &c.user {
                v["username"] = json!(u);
                v["password"] = json!(c.secret);
            }
            v
        }
        _ => return Err("not a shoes family".into()),
    };
    if let Transport::Ws { path, host } = &c.transport {
        let mut ws = json!({"type": "websocket", "matching_path": path, "protocol": inner});
        if let Some(h) = host {
            ws["matching_headers"] = json!({"host": h});
        }
        inner = ws;
    }
    let vision = c.flow.as_deref() == Some("xtls-rprx-vision");
    Ok(match &c.security {
        Security::None => inner,
        Security::Tls {
            sni,
            alpn,
            insecure,
        } => {
            let mut v = json!({
                "type": "tls",
                "verify": !insecure,
                "sni_hostname": sni.clone().unwrap_or_else(|| c.server.clone()),
                "protocol": inner,
            });
            if !alpn.is_empty() {
                v["alpn_protocols"] = json!(alpn);
            }
            if vision {
                v["vision"] = json!(true);
            }
            v
        }
        Security::Reality {
            sni,
            public_key,
            short_id,
        } => json!({
            "type": "reality",
            "public_key": public_key,
            "short_id": short_id,
            "sni_hostname": sni,
            "vision": vision,
            "protocol": inner,
        }),
    })
}

pub fn worker_config(c: &ProxyConfig, server: SocketAddr, listen: u16) -> Result<Value, String> {
    Ok(json!([{
        "address": format!("127.0.0.1:{listen}"),
        "protocol": {"type": "socks"},
        "rules": [{
            "masks": ["0.0.0.0/0", "::/0"],
            "action": "allow",
            "client_chain": {"address": server.to_string(), "protocol": client_protocol(c)?},
        }],
    }]))
}

fn which(name: &str) -> Option<std::path::PathBuf> {
    std::env::var_os("PATH")?
        .to_str()?
        .split(':')
        .map(|d| Path::new(d).join(name))
        .find(|p| p.is_file())
}

struct TmpDir(std::path::PathBuf);
impl Drop for TmpDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn private_dir() -> std::io::Result<TmpDir> {
    use std::os::unix::fs::DirBuilderExt;
    let n: String = crate::secrets::random_bytes::<8>()
        .unwrap_or([1; 8])
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    let p = std::env::temp_dir().join(format!("{TMP_PREFIX}{n}"));
    std::fs::DirBuilder::new().mode(0o700).create(&p)?;
    Ok(TmpDir(p))
}

pub async fn run(c: &ProxyConfig, server: SocketAddr, dest: &Destination, env: &Env) -> TestResult {
    let cert_unverified = matches!(c.security, Security::Tls { insecure: true, .. });
    let mut r = run_stages(c, server, dest, env).await;
    // The worker closed the local SOCKS connection without any reply (an
    // I/O error, not a protocol verdict). Seen under heavy CPU load; run the
    // whole test once more on a fresh worker and report that outcome.
    if r.outcome == Outcome::HandshakeFailed && r.reason.contains("worker reply 255") {
        r = run_stages(c, server, dest, env).await;
        r.reason = format!(
            "{} (second attempt after the worker closed without a reply)",
            r.reason
        );
    }
    r.cert_unverified = cert_unverified;
    r.engine = ENGINE.into();
    r
}

async fn run_stages(
    c: &ProxyConfig,
    server: SocketAddr,
    dest: &Destination,
    env: &Env,
) -> TestResult {
    let Some(engine) = env.engine.clone() else {
        return TestResult::new(
            Outcome::Unsupported,
            1,
            format!("the {ENGINE} engine is not installed"),
        );
    };
    // Stage 2: TCP connect to the approved address, so transport failures are
    // distinct from protocol failures.
    let t = Instant::now();
    match tokio::time::timeout(
        Duration::from_secs(6),
        tokio::net::TcpStream::connect(server),
    )
    .await
    {
        Ok(Ok(_)) => {}
        Ok(Err(e)) => {
            return TestResult::new(
                Outcome::TransportFailed,
                2,
                format!("TCP connect failed: {}", e.kind()),
            );
        }
        Err(_) => return TestResult::new(Outcome::TransportFailed, 2, "TCP connect timed out"),
    }
    let connect_ms = ms(t);
    let listen = match std::net::TcpListener::bind("127.0.0.1:0").and_then(|l| l.local_addr()) {
        Ok(a) => a.port(),
        Err(e) => return TestResult::new(Outcome::Inconclusive, 3, format!("no local port: {e}")),
    };
    let cfg = match worker_config(c, server, listen) {
        Ok(v) => v,
        Err(e) => return TestResult::new(Outcome::Unsupported, 1, e),
    };
    let dir = match private_dir() {
        Ok(d) => d,
        Err(e) => {
            return TestResult::new(
                Outcome::Inconclusive,
                3,
                format!("temporary directory: {e}"),
            );
        }
    };
    let file = dir.0.join("worker.json");
    {
        use std::io::Write;
        use std::os::unix::fs::OpenOptionsExt;
        let w = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&file)
            .and_then(|mut f| f.write_all(cfg.to_string().as_bytes()));
        if let Err(e) = w {
            return TestResult::new(
                Outcome::Inconclusive,
                3,
                format!("worker configuration: {e}"),
            );
        }
    }
    let mut argv: Vec<std::ffi::OsString> = Vec::new();
    if let Some(p) = which("setpriv") {
        argv.extend([
            p.into_os_string(),
            "--pdeathsig".into(),
            "KILL".into(),
            "--".into(),
        ]);
    }
    if let Some(p) = which("prlimit") {
        argv.extend([
            p.into_os_string(),
            "--as=1073741824".into(),
            "--nofile=256".into(),
            "--core=0".into(),
            "--".into(),
        ]);
    }
    argv.extend([
        engine.into_os_string(),
        "--no-reload".into(),
        "-t".into(),
        "1".into(),
        file.clone().into_os_string(),
    ]);
    let mut child = match tokio::process::Command::new(&argv[0])
        .args(&argv[1..])
        .current_dir(&dir.0)
        .env_clear()
        .env("RUST_LOG", "error")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
    {
        Ok(ch) => ch,
        Err(e) => {
            return TestResult::new(
                Outcome::Inconclusive,
                3,
                format!("engine failed to start: {e}"),
            );
        }
    };
    // Wait for the local inbound (or an early engine exit).
    let ready = Instant::now();
    let mut sock = loop {
        if let Ok(Some(st)) = child.try_wait() {
            let mut err = String::new();
            if let Some(mut e) = child.stderr.take() {
                use tokio::io::AsyncReadExt;
                let mut b = vec![0u8; 2048];
                let n = e.read(&mut b).await.unwrap_or(0);
                err = String::from_utf8_lossy(&b[..n])
                    .lines()
                    .last()
                    .unwrap_or("")
                    .to_string();
            }
            return TestResult::new(
                Outcome::Inconclusive,
                3,
                format!("engine exited ({st}): {err}"),
            );
        }
        if let Ok(s) = tokio::net::TcpStream::connect(("127.0.0.1", listen)).await {
            break s;
        }
        if ready.elapsed() > Duration::from_secs(5) {
            return TestResult::new(
                Outcome::Inconclusive,
                3,
                "engine did not open its local inbound",
            );
        }
        tokio::time::sleep(Duration::from_millis(30)).await;
    };
    // Stage 3: the worker establishes the protocol to the server, then
    // CONNECTs to the destination through it. A refusal here means the
    // tunnel could not be established.
    let t = Instant::now();
    if let Err(code) = socks_connect(&mut sock, &dest.host, dest.port).await {
        let _ = child.kill().await;
        return TestResult {
            timings: super::Timings {
                connect_ms: Some(connect_ms),
                ..Default::default()
            },
            ..TestResult::new(
                Outcome::HandshakeFailed,
                3,
                format!(
                    "the tunnel could not be established or could not reach the destination (worker reply {code})"
                ),
            )
        };
    }
    let tunnel_ms = ms(t);
    // Stage 4.
    let t = Instant::now();
    let res = https_request(sock, dest, env).await;
    let request_ms = ms(t);
    // Stage 5: teardown (kill, then the temporary directory is removed).
    let _ = child.kill().await;
    let _ = child.wait().await;
    let timings = super::Timings {
        resolve_ms: None,
        connect_ms: Some(connect_ms),
        // shoes does not expose the protocol handshake separately; the
        // CONNECT round trip includes it and the destination connect.
        handshake_ms: None,
        request_ms: Some(request_ms + tunnel_ms),
    };
    match res {
        Ok(bound) => TestResult {
            outcome: Outcome::Verified,
            stage: 5,
            reason: "traffic verified through the tunnel".into(),
            timings,
            cert_unverified: false,
            engine: ENGINE.into(),
            bound: Some(bound),
        },
        Err(mut e) => {
            e.timings = timings;
            e
        }
    }
}

/// Kill workers left behind by a crashed IVM (orphan detection, V04).
/// Returns how many were found.
pub fn reap_orphans() -> usize {
    let Ok(rd) = std::fs::read_dir("/proc") else {
        return 0;
    };
    let mut n = 0;
    for e in rd.flatten() {
        let Some(pid) = e.file_name().to_str().and_then(|s| s.parse::<i32>().ok()) else {
            continue;
        };
        let Ok(cmd) = std::fs::read(e.path().join("cmdline")) else {
            continue;
        };
        let cmd = String::from_utf8_lossy(&cmd);
        if cmd.contains(&format!("/{TMP_PREFIX}")) && cmd.contains("worker.json") {
            n += 1;
            let _ = std::process::Command::new("kill")
                .args(["-9", &pid.to_string()])
                .status();
        }
    }
    if let Ok(rd) = std::fs::read_dir(std::env::temp_dir()) {
        for e in rd.flatten() {
            if e.file_name().to_string_lossy().starts_with(TMP_PREFIX) {
                let _ = std::fs::remove_dir_all(e.path());
            }
        }
    }
    n
}
