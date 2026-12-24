//! Against a mock router that speaks the documented API protocol over TLS.
//! The answers follow the documented differences of RouterOS v6 and v7; no
//! test here has read a real device.

use super::*;
use crate::panels::{self, AuthMode, NewPanel, PanelKind};
use crate::redact::SecretString;
use std::sync::Mutex;

const PASSWORD: &str = "s3cret pass=&";

#[derive(Clone, Copy, PartialEq)]
enum Os {
    /// Sign-in with a challenge, sensors in one row, no WireGuard menu.
    V6Old,
    V6,
    V7,
    /// The account's group lacks a policy.
    NoRead,
    NoApi,
    Hang,
    Garbage,
    Endless,
    Fatal,
}

struct Router {
    origin: Origin,
    /// The certificate it presents, and the CA that issued it.
    own: String,
    ca: String,
    seen: Arc<Mutex<Vec<Vec<String>>>>,
}

fn row(s: &str) -> Vec<String> {
    s.split('|').map(str::to_string).collect()
}

/// What the router answers to a command, without the closing `!done`.
fn answer(os: Os, cmd: &str) -> Vec<String> {
    let v6 = matches!(os, Os::V6 | Os::V6Old);
    let no_menu = || vec!["!trap|=message=no such command prefix".to_string()];
    let all: Vec<&str> = match cmd {
        "/system/resource/print" if os == Os::NoRead => {
            vec!["!trap|=message=not enough permissions (9)"]
        }
        "/system/resource/print" if v6 => vec![
            "!re|=uptime=3w2d4h5m6s|=version=6.49.10 (long-term)|=free-memory=50331648|=total-memory=134217728|=cpu-load=7|=free-hdd-space=4194304|=total-hdd-space=16777216|=architecture-name=mipsbe|=board-name=hAP lite",
        ],
        "/system/resource/print" => vec![
            "!re|=uptime=1d2h|=version=7.16.2 (stable)|=free-memory=805306368|=total-memory=1073741824|=cpu-load=12|=free-hdd-space=100663296|=total-hdd-space=134217728|=architecture-name=arm64|=board-name=RB5009UG+S+",
        ],
        "/system/identity/print" => vec!["!re|=name=office-router"],
        "/system/routerboard/print" => vec!["!re|=routerboard=true|=model=RB5009UG+S+"],
        "/system/health/print" if v6 => vec!["!re|=voltage=24.1|=temperature=41"],
        "/system/health/print" => vec![
            "!re|=.id=*D|=name=voltage|=value=24.0|=type=V",
            "!re|=.id=*E|=name=cpu-temperature|=value=52|=type=C",
        ],
        "/interface/print" => vec![
            "!re|=name=ether2|=type=ether|=running=false|=disabled=false|=rx-byte=0|=tx-byte=0|=rx-error=0|=tx-error=0|=rx-drop=0|=tx-drop=0",
            "!re|=name=ether1|=type=ether|=running=true|=disabled=false|=rx-byte=9000000000|=tx-byte=1000000000|=rx-error=3|=tx-error=0|=rx-drop=11|=tx-drop=1|=link-downs=2",
            "!re|=name=ether3|=type=ether|=running=false|=disabled=true",
            "!re|=name=branch|=type=l2tp-out|=running=true|=disabled=false|=rx-byte=5000|=tx-byte=6000",
            "!re|=name=<pppoe-alice>|=type=pppoe-in|=running=true|=disabled=false|=rx-byte=1|=tx-byte=1",
        ],
        "/ip/route/print" if v6 => {
            vec!["!re|=gateway=192.0.2.1|=gateway-status=192.0.2.1 reachable via  ether1"]
        }
        "/ip/route/print" => vec!["!re|=gateway=192.0.2.1|=immediate-gw=192.0.2.1%ether1"],
        "/ppp/active/print" => vec![
            "!re|=service=pppoe",
            "!re|=service=l2tp",
            "!re|=service=pppoe",
        ],
        "/ip/hotspot/active/print" if v6 => return no_menu(),
        "/interface/wireguard/peers/print" if v6 => return no_menu(),
        "/interface/wireguard/peers/print" => vec![
            "!re|=.id=*1|=interface=wg0|=comment=Phone|=disabled=false|=last-handshake=1m5s",
            "!re|=.id=*2|=interface=wg0|=name=peer2|=disabled=false|=last-handshake=2h1s",
            "!re|=.id=*3|=interface=wg0|=disabled=true",
        ],
        "/ip/ipsec/active-peers/print" if os == Os::V6 => {
            vec!["!trap|=message=not enough permissions (9)"]
        }
        "/ip/ipsec/active-peers/print" => vec!["!re|=.id=*1|=state=established|=comment=HQ"],
        _ => vec!["!trap|=message=unexpected command"],
    };
    all.into_iter().map(str::to_string).collect()
}

async fn start(os: Os) -> Router {
    let dir = tempfile::tempdir().unwrap();
    let p = |n: &str| dir.path().join(n);
    let lab = crate::tls::generate_lab(dir.path(), "127.0.0.1", &p("s.pem"), &p("s.key")).unwrap();
    let own = std::fs::read_to_string(&lab.server_cert).unwrap();
    let certs: Vec<CertificateDer<'static>> = crate::pem::certs(&mut own.as_bytes())
        .collect::<Result<_, _>>()
        .unwrap();
    let key = crate::pem::private_key(&mut std::fs::read(&lab.server_key).unwrap().as_slice())
        .unwrap()
        .unwrap();
    // A router presents its own certificate only.
    let first = own.find("-----END CERTIFICATE-----").unwrap() + 26;
    let cfg = rustls::ServerConfig::builder_with_provider(crate::tls::provider())
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_no_client_auth()
        .with_single_cert(vec![certs[0].clone()], key)
        .unwrap();
    let tls = tokio_rustls::TlsAcceptor::from(Arc::new(cfg));
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = l.local_addr().unwrap().port();
    let seen = Arc::new(Mutex::new(Vec::new()));
    let log = seen.clone();
    tokio::spawn(async move {
        while let Ok((t, _)) = l.accept().await {
            let (tls, log) = (tls.clone(), log.clone());
            tokio::spawn(async move {
                if let Ok(io) = tls.accept(t).await {
                    let _ = serve(
                        os,
                        Conn {
                            io,
                            left: MAX_BYTES,
                        },
                        log,
                    )
                    .await;
                }
            });
        }
    });
    Router {
        origin: Origin::parse(&format!("https://127.0.0.1:{port}")).unwrap(),
        own: own[..first].to_string(),
        ca: std::fs::read_to_string(&lab.ca_cert).unwrap(),
        seen,
    }
}

async fn serve<S: AsyncRead + AsyncWrite + Unpin>(
    os: Os,
    mut c: Conn<S>,
    log: Arc<Mutex<Vec<Vec<String>>>>,
) -> Result<(), PanelError> {
    const CHALLENGE: &str = "000102030405060708090a0b0c0d0e0f";
    let mut inside = false;
    loop {
        let s = c.sentence().await?;
        log.lock().unwrap().push(s.clone());
        let mut out: Vec<String>;
        if s[0] == "/login" {
            let right = if os == Os::V6Old {
                s.contains(&challenge_response(PASSWORD, CHALLENGE).unwrap())
            } else {
                s.contains(&format!("=password={PASSWORD}"))
            } && s.contains(&"=name=ivm".to_string());
            if os == Os::V6Old && !s.iter().any(|w| w.starts_with("=response=")) {
                c.send(&["!done", &format!("=ret={CHALLENGE}")]).await?;
                continue;
            }
            out = match (os, right) {
                (Os::Hang, _) => {
                    tokio::time::sleep(Duration::from_secs(600)).await;
                    return Ok(());
                }
                (Os::Garbage, _) => {
                    c.io.write_all(b"HTTP/1.1 400 Bad Request\r\n\r\n")
                        .await
                        .unwrap();
                    return Ok(());
                }
                (Os::NoApi, _) => vec!["!trap|=message=not enough permissions (9)".into()],
                (_, false) => vec!["!trap|=message=invalid user name or password (6)".into()],
                _ => vec![],
            };
            inside = right;
        } else if !inside {
            c.send(&["!fatal", "not logged in"]).await?;
            return Ok(());
        } else if os == Os::Fatal && s[0] == "/interface/print" {
            c.send(&["!fatal", "session terminated on request"]).await?;
            return Ok(());
        } else if os == Os::Endless && s[0] == "/interface/print" {
            let w = format!("=name={}", "e".repeat(60_000));
            loop {
                c.send(&["!re", &w]).await?;
            }
        } else if s.contains(&"=count-only=".to_string()) && os == Os::V7 {
            c.send(&["!done", "=ret=9"]).await?;
            continue;
        } else {
            out = answer(os, &s[0]);
        }
        out.push("!done".into());
        for l in out {
            let r = row(&l);
            c.send(&r.iter().map(String::as_str).collect::<Vec<_>>())
                .await?;
        }
    }
}

fn creds(password: &str) -> Credentials {
    Credentials::Password {
        username: "ivm".into(),
        password: SecretString::new(password),
    }
}

async fn read_with(r: &Router, pem: Option<&str>, password: &str) -> ReadOutcome {
    read_once(
        &r.origin,
        pem,
        &creds(password),
        &["127.0.0.0/8".parse().unwrap()],
    )
    .await
}

#[test]
fn words_have_the_documented_lengths() {
    for (n, head) in [
        (0, vec![0]),
        (0x7F, vec![0x7F]),
        (0x80, vec![0x80, 0x80]),
        (0x3FFF, vec![0xBF, 0xFF]),
        (0x4000, vec![0xC0, 0x40, 0x00]),
        (0x1F_FFFF, vec![0xDF, 0xFF, 0xFF]),
        (0x20_0000, vec![0xE0, 0x20, 0x00, 0x00]),
        (0x1000_0000, vec![0xF0, 0x10, 0x00, 0x00, 0x00]),
    ] {
        assert_eq!(length(n), head, "{n:#x}");
    }
    assert_eq!(encode(&["/login", "=a=b"]), b"\x06/login\x04=a=b\x00");
}

#[test]
fn durations_and_sensors_of_both_versions() {
    for (t, s) in [
        ("3w2d4h5m6s", Some(2_001_906)),
        ("1d2h", Some(93_600)),
        ("5m3s120ms", Some(303)),
        ("1d03:04:05", Some(97_445)),
        ("00:00:07", Some(7)),
        ("0s", Some(0)),
        ("never", None),
        ("", None),
        ("12", None),
        ("99999999999999999999w", None),
    ] {
        assert_eq!(seconds(t), s, "{t:?}");
    }
    let r = |s: &str| -> Row {
        s.split('|')
            .map(|p| p.split_once('=').unwrap())
            .map(|(k, v)| (k.into(), v.into()))
            .collect()
    };
    assert_eq!(temperature(&[r("voltage=24.1|temperature=41")]), Some(41.0));
    assert_eq!(
        temperature(&[
            r("name=board-temperature1|value=38"),
            r("name=cpu-temperature|value=52")
        ]),
        Some(52.0)
    );
    assert_eq!(
        temperature(&[r("name=voltage|value=24")]),
        None,
        "nothing, not zero"
    );
    assert_eq!(
        uplinks(&[r("gateway=pppoe-out1")], &["ether1", "pppoe-out1"]),
        ["pppoe-out1"]
    );
    assert_eq!(
        uplinks(
            &[r(
                "gateway=192.0.2.1,198.51.100.1|gateway-status=192.0.2.1 reachable via  ether1,198.51.100.1 reachable via  ether2"
            )],
            &["ether1", "ether2"]
        ),
        ["ether1", "ether2"]
    );
}

#[tokio::test]
async fn reads_a_v7_router() {
    let r = start(Os::V7).await;
    let o = read_with(&r, Some(&r.ca), PASSWORD).await;
    let s = o.result.unwrap();
    let h = s.remote_host.clone().unwrap();
    assert_eq!(s.version.as_deref(), Some("7.16.2 (stable)"));
    assert_eq!(
        (h.cpu_pct, h.mem_pct, h.uptime_s),
        (Some(12.0), Some(25.0), Some(93_600))
    );
    assert_eq!(h.disk_used, Some(33_554_432));
    let d = s.device.unwrap();
    assert_eq!(d.identity.as_deref(), Some("office-router"));
    assert_eq!((d.temperature_c, d.hotspot), (Some(52.0), Some(9)));
    assert_eq!(d.ppp, Some(vec![("pppoe".into(), 2), ("l2tp".into(), 1)]));
    assert_eq!(d.uplinks, ["ether1"]);
    // The session interface of a user is counted, not listed; its name stays out.
    let names: Vec<&str> = d.interfaces.iter().map(|i| i.name.as_str()).collect();
    assert_eq!(names, ["ether1", "branch", "ether2", "ether3"]);
    let e = &d.interfaces[0];
    assert_eq!(
        (e.errors, e.drops, e.link_downs),
        (Some(3), Some(12), Some(2))
    );
    assert_eq!(
        (
            d.interfaces[3].state.as_str(),
            d.interfaces[3].rx_bytes,
            d.interfaces[3].errors
        ),
        ("disabled", None, None)
    );
    let vpn: Vec<(&str, &str)> = d
        .vpn
        .iter()
        .map(|v| (v.name.as_str(), v.state.as_str()))
        .collect();
    assert_eq!(
        vpn,
        [
            ("branch", "up"),
            ("wg0 · Phone", "up"),
            ("wg0 · peer2", "idle"),
            ("wg0 · peer *3", "disabled"),
            ("HQ", "up")
        ]
    );
    let t = s.traffic.unwrap();
    assert_eq!((t.down_bytes, t.up_bytes), (9_000_000_000, 1_000_000_000));
    assert!(s.unavailable.is_empty(), "{:?}", s.unavailable);
}

#[tokio::test]
async fn reads_v6_and_says_what_it_does_not_have() {
    for os in [Os::V6, Os::V6Old] {
        let r = start(os).await;
        let s = read_with(&r, Some(&r.ca), PASSWORD).await.result.unwrap();
        let d = s.device.unwrap();
        assert_eq!(
            (d.temperature_c, d.uplinks.clone()),
            (Some(41.0), vec!["ether1".to_string()])
        );
        assert_eq!(d.hotspot, None, "unavailable is not zero");
        let has = |t: &str| s.unavailable.iter().any(|u| u == t);
        assert!(
            has("Hotspot users: this router does not offer it"),
            "{:?}",
            s.unavailable
        );
        assert!(has("WireGuard peers: this router does not offer it"));
        assert_eq!(
            has("IPsec peers: the account may not read it"),
            os == Os::V6
        );
        // The old sign-in does not repeat the password.
        let log = r.seen.lock().unwrap();
        assert_eq!(
            log.iter().filter(|s| s[0] == "/login").count(),
            1 + usize::from(os == Os::V6Old)
        );
    }
}

#[tokio::test]
async fn sends_only_reads_and_never_asks_for_secrets() {
    let r = start(Os::V7).await;
    let o = read_with(&r, Some(&r.ca), PASSWORD).await;
    for s in r.seen.lock().unwrap().iter() {
        assert!(s[0] == "/login" || s[0].ends_with("/print"), "{s:?}");
        assert!(READS.iter().any(|a| a.path == s[0]), "{s:?}");
        if s[0] != "/login" && s[0] != "/system/health/print" {
            assert!(
                s.iter()
                    .any(|w| w.starts_with("=.proplist=") || w == "=count-only="),
                "{s:?}"
            );
        }
        let all = s.join(" ");
        for bad in ["key", "secret", "serial", "user", "endpoint"] {
            assert!(!all.contains(bad), "{bad} in {all}");
        }
    }
    let shown = format!(
        "{:?} {}",
        o.ops,
        serde_json::to_string(&o.result.unwrap()).unwrap()
    );
    assert!(
        !shown.contains(PASSWORD) && !shown.contains("alice"),
        "{shown}"
    );
    let mut c = Conn {
        io: tokio::io::duplex(64).0,
        left: 10,
    };
    for bad in [
        "/system/reboot",
        "/user/print",
        "/ip/firewall/filter/add",
        "/interface/set",
    ] {
        assert!(
            matches!(c.talk(&[bad]).await, Err(PanelError::Refused(_))),
            "{bad}"
        );
    }
}

#[tokio::test]
async fn trusts_only_a_verified_certificate() {
    let r = start(Os::V7).await;
    let other = start(Os::V7).await;
    // Its CA, or exactly its own certificate.
    assert!(read_with(&r, Some(&r.ca), PASSWORD).await.result.is_ok());
    assert!(read_with(&r, Some(&r.own), PASSWORD).await.result.is_ok());
    for pem in [None, Some(other.ca.as_str()), Some(other.own.as_str())] {
        let o = read_with(&r, pem, PASSWORD).await;
        assert!(
            matches!(o.result, Err(PanelError::Certificate(_))),
            "{:?}",
            o.result
        );
    }
    assert!(matches!(
        read_with(&r, Some("no certificate"), PASSWORD).await.result,
        Err(PanelError::InvalidUrl(_))
    ));
    // The CA vouches for a name; the router's own certificate is itself.
    let named = Router {
        origin: Origin::parse(&format!("https://localhost:{}", r.origin.port)).unwrap(),
        own: r.own.clone(),
        ca: r.ca.clone(),
        seen: r.seen.clone(),
    };
    assert!(
        read_with(&named, Some(&r.own), PASSWORD)
            .await
            .result
            .is_ok()
    );
    let sent = r
        .seen
        .lock()
        .unwrap()
        .iter()
        .filter(|s| s[0] == "/login")
        .count();
    assert_eq!(
        sent, 3,
        "no credentials reach a router that is not verified"
    );
}

#[tokio::test]
async fn failures_have_their_own_reasons() {
    let of = async |os, pw: &str| {
        let r = start(os).await;
        read_with(&r, Some(&r.ca), pw).await
    };
    let o = of(Os::V7, "wrong").await;
    assert!(matches!(o.result, Err(PanelError::BadCredentials)));
    assert_eq!(o.ops.last().unwrap().status, Some(401));
    assert!(matches!(
        of(Os::V6Old, "wrong").await.result,
        Err(PanelError::BadCredentials)
    ));
    assert!(matches!(
        of(Os::NoApi, PASSWORD).await.result,
        Err(PanelError::Forbidden(_))
    ));
    assert!(matches!(
        of(Os::NoRead, PASSWORD).await.result,
        Err(PanelError::Forbidden(_))
    ));
    assert!(matches!(
        of(Os::Fatal, PASSWORD).await.result,
        Err(PanelError::Transport(_))
    ));
    assert!(of(Os::Garbage, PASSWORD).await.result.is_err());
    assert!(matches!(
        of(Os::Endless, PASSWORD).await.result,
        Err(PanelError::SchemaDrift(_))
    ));
    let r = start(Os::V7).await;
    let o = read_once(&r.origin, Some(&r.ca), &creds(PASSWORD), &[]).await;
    assert!(
        matches!(o.result, Err(PanelError::Refused(_))),
        "a private address needs approval"
    );
}

#[tokio::test(start_paused = true)]
async fn a_silent_router_ends_the_read_in_time() {
    let r = start(Os::Hang).await;
    let t = tokio::time::Instant::now();
    let o = read_with(&r, Some(&r.ca), PASSWORD).await;
    assert!(
        matches!(o.result, Err(PanelError::Timeout)),
        "{:?}",
        o.result
    );
    assert!(t.elapsed() <= READ_TIMEOUT + Duration::from_secs(1));
}

fn reading(uptime: u64, rx: u64, tx: u64, up: bool) -> Snapshot {
    let i = Interface {
        name: "ether1".into(),
        kind: "ether".into(),
        state: if up { "up" } else { "down" }.into(),
        rx_bytes: Some(rx),
        tx_bytes: Some(tx),
        tracked: true,
        ..Interface::default()
    };
    Snapshot {
        remote_host: Some(RemoteHost {
            uptime_s: Some(uptime),
            ..RemoteHost::default()
        }),
        device: Some(Device {
            uplinks: if up { vec!["ether1".into()] } else { vec![] },
            interfaces: vec![i],
            ..Device::default()
        }),
        ..Snapshot::default()
    }
}

#[test]
fn rates_stop_at_restarts_resets_and_long_gaps() {
    let old = (0, reading(1000, 1_000_000, 500_000, true));
    let of = |s: Snapshot, at| {
        let mut s = s;
        rates(&mut s, Some(&old), at);
        let d = s.device.unwrap();
        (d.interfaces[0].down_bps, d.interfaces[0].up_bps)
    };
    assert_eq!(
        of(reading(1060, 7_000_000, 1_100_000, true), 60_000),
        (Some(100_000), Some(10_000))
    );
    assert_eq!(
        of(reading(10, 7_000_000, 1_100_000, true), 60_000),
        (None, None),
        "restarted"
    );
    assert_eq!(
        of(reading(1060, 10, 1_100_000, true), 60_000),
        (None, None),
        "reset"
    );
    assert_eq!(
        of(reading(8200, 7_000_000, 1_100_000, true), 7_200_000),
        (None, None),
        "too long ago"
    );
}

#[test]
fn history_stays_small_and_a_lost_uplink_is_reported_once() {
    let dir = tempfile::tempdir().unwrap();
    let mut db = crate::storage::Db::open(
        &dir.path().join("t.db"),
        crate::storage::OpenMode::ReadWriteMigrate,
    )
    .unwrap();
    let key = crate::secrets::MasterKey::from_bytes([7; 32]);
    let np = NewPanel {
        kind: PanelKind::Mikrotik,
        name: "Office".into(),
        url: "https://192.0.2.10:8729".into(),
        ca_pem: None,
        interval_s: 60,
        creds: creds(PASSWORD),
        spec: None,
    };
    let o = np.validate().unwrap();
    let id = panels::add(&mut db, &key, &np, &o, None, crate::domain::UnixMillis(1)).unwrap();
    let c = db.connection();
    let now = 1_700_000_000_000i64;
    let put = |n: i64, s: Snapshot| {
        let r = ReadOutcome {
            result: Ok(s),
            ops: vec![],
            latency_ms: 1.0,
        };
        panels::record(c, id, crate::domain::UnixMillis(now + n * 60_000), &r).unwrap();
    };
    use crate::incidents::{
        Verdict,
        rules::{Env, Profile, evaluate},
    };
    let state = |n: i64| {
        let env = Env {
            observer: "Mother",
            now: now + n * 60_000,
            interval_s: 60,
            cert: None,
            running_s: 3600,
        };
        evaluate(c, &env, &Profile::default())
            .unwrap()
            .into_iter()
            .find(|s| s.rule == "router_link")
            .map(|s| match s.verdict {
                Verdict::Good(_) => "good",
                Verdict::Bad(_) => "bad",
                _ => "unknown",
            })
    };
    for n in 0..5 {
        put(
            n,
            reading(1000 + 60 * n as u64, 1_000_000 * n as u64, 0, true),
        );
    }
    assert_eq!(state(4), Some("good"));
    put(5, reading(1300, 5_000_000, 0, false));
    assert_eq!(state(5), Some("unknown"), "one reading is not enough");
    put(6, reading(1360, 5_000_000, 0, false));
    assert_eq!(state(6), Some("bad"));
    put(7, reading(1420, 6_000_000, 0, true));
    assert_eq!(state(7), Some("good"));
    // Only the newest reading keeps the lists.
    let full: i64 = c
        .query_row(
            "SELECT count(*) FROM panel_reads WHERE snapshot LIKE '%\"interfaces\"%'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(full, 1);
    let s = panels::nodehist::samples(c, id, "if:ether1", 0, i64::MAX).unwrap();
    assert_eq!(s.len(), 8);
    assert_eq!(s[1].down, Some(16_666.0));
}

#[test]
fn addresses_and_sign_in_of_a_router() {
    let k = PanelKind::Mikrotik;
    assert_eq!(
        panels::normalize_url(k, "https://192.0.2.1").0,
        "https://192.0.2.1:8729"
    );
    assert_eq!(
        panels::normalize_url(k, "https://[2001:db8::1]/").0,
        "https://[2001:db8::1]:8729"
    );
    assert_eq!(
        panels::normalize_url(k, "https://r.example.com:9000").0,
        "https://r.example.com:9000"
    );
    assert_eq!(k.auth_modes(), [AuthMode::Password]);
    assert_eq!(PanelKind::parse_new("mikrotik"), Some(k));
}
