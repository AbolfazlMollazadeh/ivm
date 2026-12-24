//! MikroTik RouterOS v6 and v7, read over the RouterOS API inside TLS
//! (the `api-ssl` service, normally port 8729).
//!
//! * Read-only: the only commands this module can send are `/login` and the
//!   `print` commands in [`READS`]. Anything else is refused before a byte
//!   leaves the host.
//! * The router's certificate is always verified: against the public roots, a
//!   private CA the operator pasted, or exactly the pasted certificate itself
//!   (routers often use one they signed themselves).
//! * Every command names the fields it wants, so keys, passwords, user names
//!   and serial numbers are never requested.
//! * What a router does not have or the account may not read is reported as
//!   unavailable with the reason, never as zero.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use rustls::client::WebPkiServerVerifier;
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use serde::{Deserialize, Serialize};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

use super::http::{Allowed, Client, OpRecord, Origin};
use super::{Credentials, PanelError, ReadOutcome, RemoteHost, Snapshot, Traffic};

/// The port of the `api-ssl` service.
pub const PORT: u16 = 8729;
/// Deadline for a whole reading: connect, sign in and every command.
const READ_TIMEOUT: Duration = Duration::from_secs(25);
/// Longest single word, rows of one answer and bytes of a whole reading.
const MAX_WORD: usize = 64 * 1024;
const MAX_ROWS: usize = 20_000;
const MAX_BYTES: usize = 4 * 1024 * 1024;
/// Interfaces kept in a reading, and of those with a stored history.
const MAX_INTERFACES: usize = 64;
const MAX_TRACKED: usize = 16;
/// Peers and tunnels kept in a reading.
const MAX_VPN: usize = 64;
/// WireGuard renews its keys every two minutes while a peer is in use.
const WG_ACTIVE_S: u64 = 180;

const fn read(path: &'static str, semantics: &'static str) -> Allowed {
    Allowed {
        method: "API",
        path,
        semantics,
    }
}

/// Every command this adapter may send.
pub const READS: &[Allowed] = &[
    read(
        "/login",
        "Signs in; opens a session that ends with the read",
    ),
    read(
        "/system/resource/print",
        "Reads load, memory, storage, uptime and version",
    ),
    read("/system/identity/print", "Reads the name of the router"),
    read("/system/routerboard/print", "Reads the model"),
    read("/system/health/print", "Reads the temperature sensors"),
    read(
        "/interface/print",
        "Reads state and counters of the interfaces",
    ),
    read(
        "/ip/route/print",
        "Reads which interface carries the default route",
    ),
    read("/ppp/active/print", "Counts PPP sessions by service"),
    read("/ip/hotspot/active/print", "Counts Hotspot users"),
    read(
        "/interface/wireguard/peers/print",
        "Reads names and last handshakes of WireGuard peers",
    ),
    read(
        "/ip/ipsec/active-peers/print",
        "Reads states of IPsec peers",
    ),
];

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Device {
    pub identity: Option<String>,
    pub model: Option<String>,
    pub architecture: Option<String>,
    pub temperature_c: Option<f64>,
    /// Interfaces that carry the default route.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub uplinks: Vec<String>,
    /// Only the newest reading keeps these two lists.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub interfaces: Vec<Interface>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub vpn: Vec<Link>,
    /// Interfaces of the router beyond those listed.
    #[serde(default)]
    pub more_interfaces: usize,
    /// PPP sessions by service (pppoe, l2tp, …).
    pub ppp: Option<Vec<(String, u64)>>,
    pub hotspot: Option<u64>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Interface {
    pub name: String,
    pub kind: String,
    /// up | down | disabled
    pub state: String,
    pub rx_bytes: Option<u64>,
    pub tx_bytes: Option<u64>,
    pub errors: Option<u64>,
    pub drops: Option<u64>,
    pub link_downs: Option<u64>,
    /// Bytes per second since the reading before; none after a restart or a
    /// counter reset.
    #[serde(default)]
    pub down_bps: Option<u64>,
    #[serde(default)]
    pub up_bps: Option<u64>,
    /// Whether its history is stored.
    #[serde(default)]
    pub tracked: bool,
}

/// A VPN connection of the router: a tunnel it opens, or a peer.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Link {
    pub name: String,
    /// wireguard | ipsec | l2tp | pptp | sstp | ovpn | pppoe …
    pub kind: String,
    /// up | down | idle | disabled | unknown. A WireGuard peer without recent
    /// traffic is idle: WireGuard cannot tell idle from unreachable.
    pub state: String,
    pub handshake_s: Option<u64>,
}

// ---------------------------------------------------------------- the protocol

fn length(n: usize) -> Vec<u8> {
    let b = u32::try_from(n).unwrap_or(u32::MAX).to_be_bytes();
    match n {
        0..=0x7F => vec![b[3]],
        0x80..=0x3FFF => vec![b[2] | 0x80, b[3]],
        0x4000..=0x1F_FFFF => vec![b[1] | 0xC0, b[2], b[3]],
        0x20_0000..=0xFFF_FFFF => vec![b[0] | 0xE0, b[1], b[2], b[3]],
        _ => vec![0xF0, b[0], b[1], b[2], b[3]],
    }
}

pub(super) fn encode(words: &[&str]) -> Vec<u8> {
    let mut out = Vec::new();
    for w in words {
        out.extend(length(w.len()));
        out.extend(w.as_bytes());
    }
    out.push(0);
    out
}

fn drift(what: &str) -> PanelError {
    PanelError::SchemaDrift(what.into())
}

struct Conn<S> {
    io: S,
    /// Bytes this reading may still receive.
    left: usize,
}

impl<S: AsyncRead + AsyncWrite + Unpin> Conn<S> {
    async fn fill(&mut self, b: &mut [u8]) -> Result<(), PanelError> {
        self.left = self
            .left
            .checked_sub(b.len())
            .ok_or_else(|| drift("the router sent more data than IVM accepts"))?;
        self.io
            .read_exact(b)
            .await
            .map(|_| ())
            .map_err(|e| PanelError::Transport(format!("read: {}", e.kind())))
    }

    async fn word(&mut self) -> Result<String, PanelError> {
        let mut first = [0u8; 1];
        self.fill(&mut first).await?;
        let (more, start) = match first[0] {
            b @ 0..=0x7F => (0, b),
            b @ 0x80..=0xBF => (1, b & 0x3F),
            b @ 0xC0..=0xDF => (2, b & 0x1F),
            b @ 0xE0..=0xEF => (3, b & 0x0F),
            0xF0 => (4, 0),
            _ => return Err(drift("this is not a RouterOS API service")),
        };
        let mut rest = [0u8; 4];
        self.fill(&mut rest[..more]).await?;
        let n = rest[..more]
            .iter()
            .fold(usize::from(start), |n, b| n << 8 | usize::from(*b));
        if n > MAX_WORD {
            return Err(drift("this is not a RouterOS API service"));
        }
        let mut b = vec![0u8; n];
        self.fill(&mut b).await?;
        // Names may be in any single-byte code page.
        Ok(String::from_utf8_lossy(&b).into_owned())
    }

    async fn sentence(&mut self) -> Result<Vec<String>, PanelError> {
        let mut out = Vec::new();
        loop {
            let w = self.word().await?;
            if w.is_empty() {
                return Ok(out);
            }
            if out.len() >= 256 {
                return Err(drift("an answer with too many fields"));
            }
            out.push(w);
        }
    }

    async fn send(&mut self, words: &[&str]) -> Result<(), PanelError> {
        let e = |e: std::io::Error| PanelError::Transport(format!("write: {}", e.kind()));
        self.io.write_all(&encode(words)).await.map_err(e)?;
        self.io.flush().await.map_err(e)
    }

    /// One command and its whole answer. The outer error ends the reading,
    /// the inner one is the router refusing this command.
    async fn talk(&mut self, words: &[&str]) -> Result<Result<Answer, Trap>, PanelError> {
        if !READS.iter().any(|r| r.path == words[0]) {
            return Err(PanelError::Refused(format!(
                "{} is not an allowed read operation",
                words[0]
            )));
        }
        self.send(words).await?;
        let mut a = Answer::default();
        let mut trap = None;
        loop {
            let s = self.sentence().await?;
            let Some(kind) = s.first() else { continue };
            let row: Row = s[1..]
                .iter()
                .filter_map(|w| w.strip_prefix('=')?.split_once('='))
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect();
            match kind.as_str() {
                "!re" => {
                    if a.rows.len() >= MAX_ROWS {
                        return Err(drift("an answer with too many rows"));
                    }
                    a.rows.push(row);
                }
                "!empty" => {}
                "!done" => {
                    a.done = row;
                    return Ok(match trap {
                        Some(t) => Err(t),
                        None => Ok(a),
                    });
                }
                "!trap" => {
                    let m = row.get("message").map_or("refused", String::as_str);
                    trap.get_or_insert(Trap(m.chars().take(120).collect()));
                }
                "!fatal" => {
                    return Err(PanelError::Transport(format!(
                        "the router closed the session: {}",
                        s.get(1).map_or("no reason given", String::as_str)
                    )));
                }
                _ => return Err(drift("this is not a RouterOS API service")),
            }
        }
    }
}

type Row = HashMap<String, String>;

#[derive(Default)]
struct Answer {
    rows: Vec<Row>,
    done: Row,
}

struct Trap(String);

impl Trap {
    /// The account may not do this, as opposed to: the router has no such
    /// menu, package or hardware.
    fn denied(&self) -> bool {
        self.0.contains("not enough permissions")
    }
    fn why(&self) -> &'static str {
        if self.denied() {
            "the account may not read it"
        } else {
            "this router does not offer it"
        }
    }
}

/// `response` of the sign-in before RouterOS 6.43.
fn challenge_response(password: &str, challenge: &str) -> Option<String> {
    use md5::{Digest, Md5};
    if challenge.len() != 32 || !challenge.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let c: Vec<u8> = (0..16)
        .filter_map(|i| u8::from_str_radix(&challenge[2 * i..2 * i + 2], 16).ok())
        .collect();
    let mut h = Md5::new();
    h.update([0u8]);
    h.update(password.as_bytes());
    h.update(&c);
    let hex: String = h.finalize().iter().map(|b| format!("{b:02x}")).collect();
    Some(format!("=response=00{hex}"))
}

async fn sign_in<S: AsyncRead + AsyncWrite + Unpin>(
    c: &mut Conn<S>,
    username: &str,
    password: &str,
) -> Result<(), PanelError> {
    let refused = |t: Trap| {
        if t.0.contains("user name or password") || t.0.contains("cannot log in") {
            PanelError::BadCredentials
        } else {
            PanelError::Forbidden(
                "the API (the group of the account needs the policy \"api\")".into(),
            )
        }
    };
    let user = format!("=name={username}");
    // The connection is already encrypted and the router's identity verified.
    let pass = format!("=password={password}");
    let a = c.talk(&["/login", &user, &pass]).await?.map_err(refused)?;
    if let Some(ch) = a.done.get("ret") {
        let r = challenge_response(password, ch).ok_or_else(|| drift("sign-in challenge"))?;
        c.talk(&["/login", &user, &r]).await?.map_err(refused)?;
    }
    Ok(())
}

// ---------------------------------------------------------------- the values

/// RouterOS durations: `1w2d3h4m5s`, `5m3s120ms`, and `1d03:04:05`.
pub(super) fn seconds(s: &str) -> Option<u64> {
    let (mut total, mut n, mut digits, mut clock) = (0u64, 0u64, false, Vec::new());
    let mut it = s.chars().peekable();
    while let Some(ch) = it.next() {
        match ch {
            '0'..='9' => {
                n = n.checked_mul(10)?.checked_add(u64::from(ch) - 48)?;
                digits = true;
                continue;
            }
            ':' if digits => clock.push(n),
            'm' if digits && it.peek() == Some(&'s') => {
                it.next();
            }
            'w' | 'd' | 'h' | 'm' | 's' if digits => {
                let unit = match ch {
                    'w' => 604_800,
                    'd' => 86_400,
                    'h' => 3600,
                    'm' => 60,
                    _ => 1,
                };
                total = total.checked_add(n.checked_mul(unit)?)?;
            }
            _ => return None,
        }
        n = 0;
        digits = false;
    }
    if !clock.is_empty() {
        if !digits || clock.len() > 2 {
            return None;
        }
        clock.push(n);
        total = total.checked_add(clock.iter().fold(0, |a, x| a * 60 + x))?;
    } else if digits || s.is_empty() {
        return None;
    }
    Some(total)
}

fn num(r: &Row, k: &str) -> Option<u64> {
    r.get(k)?.parse().ok()
}
/// The sum of the counters that exist.
fn sum(r: &Row, keys: [&str; 2]) -> Option<u64> {
    match keys.map(|k| num(r, k)) {
        [None, None] => None,
        [a, b] => Some(a.unwrap_or(0).saturating_add(b.unwrap_or(0))),
    }
}
fn yes(r: &Row, k: &str) -> bool {
    r.get(k).is_some_and(|v| v == "true" || v == "yes")
}
fn text(r: &Row, k: &str) -> Option<String> {
    let t: String = r
        .get(k)?
        .chars()
        .filter(|c| !c.is_control())
        .take(64)
        .collect();
    (!t.trim().is_empty()).then(|| t.trim().to_string())
}

/// v6 answers with one row of named sensors, v7 with one row per sensor.
/// The processor or board temperature, in that order.
fn temperature(rows: &[Row]) -> Option<f64> {
    let get = |name: &str| {
        rows.iter().find_map(|r| {
            let v = if r.get("name").is_some_and(|n| n == name) {
                r.get("value")
            } else {
                r.get(name)
            };
            v?.trim_end_matches('C').parse::<f64>().ok()
        })
    };
    [
        "cpu-temperature",
        "temperature",
        "board-temperature1",
        "board-temperature",
    ]
    .iter()
    .find_map(|n| get(n))
    .filter(|t| (-60.0..=150.0).contains(t))
}

/// Which interfaces the active default routes leave through. v7 says
/// `192.0.2.1%ether1`, v6 `192.0.2.1 reachable via  ether1`; a route may also
/// name the interface itself (PPPoE).
fn uplinks(rows: &[Row], names: &[&str]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for r in rows {
        for k in ["immediate-gw", "gateway-status", "gateway"] {
            let found: Vec<&str> = r
                .get(k)
                .into_iter()
                .flat_map(|v| v.split(','))
                .filter_map(|p| {
                    let p = p.rsplit(['%']).next().unwrap_or(p);
                    let p = p.rsplit(" via ").next().unwrap_or(p).trim();
                    let p = p.strip_suffix(" reachable").unwrap_or(p).trim();
                    names.iter().copied().find(|n| *n == p)
                })
                .collect();
            if !found.is_empty() {
                for f in found {
                    if !out.iter().any(|o| o == f) {
                        out.push(f.to_string());
                    }
                }
                break;
            }
        }
    }
    out
}

/// Interfaces a client session creates: counted as sessions, not listed.
fn session(kind: &str) -> bool {
    kind.ends_with("-in") || kind == "ppp-in"
}

fn interfaces(rows: &[Row]) -> Vec<Interface> {
    rows.iter()
        .filter_map(|r| {
            Some(Interface {
                name: text(r, "name")?,
                kind: text(r, "type").unwrap_or_default(),
                state: match (yes(r, "disabled"), yes(r, "running")) {
                    (true, _) => "disabled",
                    (_, true) => "up",
                    _ => "down",
                }
                .into(),
                rx_bytes: num(r, "rx-byte"),
                tx_bytes: num(r, "tx-byte"),
                errors: sum(r, ["rx-error", "tx-error"]),
                drops: sum(r, ["rx-drop", "tx-drop"]),
                link_downs: num(r, "link-downs"),
                ..Interface::default()
            })
        })
        .collect()
}

/// Uplinks first, then the tunnels of the router, then its ports. Whether an
/// interface is up does not matter: one that fails keeps its place.
fn arrange(d: &mut Device) {
    let Device {
        uplinks,
        interfaces,
        ..
    } = d;
    interfaces.sort_by_key(|i| {
        (
            !uplinks.contains(&i.name),
            i.state == "disabled",
            !i.kind.ends_with("-out"),
            i.kind != "ether",
        )
    });
    d.more_interfaces = d.interfaces.len().saturating_sub(MAX_INTERFACES);
    d.interfaces.truncate(MAX_INTERFACES);
    let mut n = 0;
    for i in &mut d.interfaces {
        i.tracked = i.state != "disabled" && i.rx_bytes.is_some() && n < MAX_TRACKED;
        n += usize::from(i.tracked);
    }
}

async fn collect<S: AsyncRead + AsyncWrite + Unpin>(
    c: &mut Conn<S>,
    ops: &mut Vec<OpRecord>,
) -> Result<Snapshot, PanelError> {
    let mut s = Snapshot::default();
    let mut d = Device::default();

    let a = ask(c, ops, &["/system/resource/print", "=.proplist=uptime,version,cpu-load,free-memory,total-memory,free-hdd-space,total-hdd-space,architecture-name,board-name"]).await?;
    let r = match a {
        Ok(a) => a.rows.into_iter().next(),
        Err(t) if t.denied() => {
            return Err(PanelError::Forbidden("the router's resources".into()));
        }
        Err(_) => None,
    }
    .filter(|r| r.contains_key("version"))
    .ok_or_else(|| drift("no answer about the router's resources"))?;
    s.version = text(&r, "version");
    d.architecture = text(&r, "architecture-name");
    d.model = text(&r, "board-name");
    let used = |total: &str, free: &str| {
        let (t, f) = (num(&r, total)?, num(&r, free)?);
        (t > 0 && f <= t).then(|| (t - f, t))
    };
    let (mem, disk) = (
        used("total-memory", "free-memory"),
        used("total-hdd-space", "free-hdd-space"),
    );
    let h = RemoteHost {
        cpu_pct: num(&r, "cpu-load").filter(|c| *c <= 100).map(|c| c as f64),
        mem_pct: mem.map(|(u, t)| u as f64 / t as f64 * 100.0),
        source: "RouterOS".into(),
        mem_used: mem.map(|m| m.0),
        mem_total: mem.map(|m| m.1),
        disk_used: disk.map(|m| m.0),
        disk_total: disk.map(|m| m.1),
        uptime_s: r.get("uptime").and_then(|u| seconds(u)),
    };
    let mut lost = |what: &str, why: &str| s.unavailable.push(format!("{what}: {why}"));
    for (what, missing) in [
        ("CPU load", h.cpu_pct.is_none()),
        ("memory", h.mem_pct.is_none()),
        ("storage", h.disk_total.is_none()),
        ("uptime", h.uptime_s.is_none()),
    ] {
        if missing {
            lost(what, "not in the router's answer");
        }
    }
    s.remote_host = Some(h);

    if let Ok(a) = ask(c, ops, &["/system/identity/print", "=.proplist=name"]).await? {
        d.identity = a.rows.first().and_then(|r| text(r, "name"));
    }
    if let Ok(a) = ask(
        c,
        ops,
        &["/system/routerboard/print", "=.proplist=routerboard,model"],
    )
    .await?
        && let Some(m) = a.rows.first().and_then(|r| text(r, "model"))
    {
        d.model = Some(m);
    }
    match ask(c, ops, &["/system/health/print"]).await? {
        Ok(a) => {
            d.temperature_c = temperature(&a.rows);
            if d.temperature_c.is_none() {
                lost("temperature", "this router reports no sensor");
            }
        }
        Err(t) => lost("temperature", t.why()),
    }

    match ask(c, ops, &["/interface/print", "=.proplist=name,type,running,disabled,rx-byte,tx-byte,rx-error,tx-error,rx-drop,tx-drop,link-downs"]).await? {
        Ok(a) => d.interfaces = interfaces(&a.rows),
        Err(t) => lost("interfaces", t.why()),
    }
    let names: Vec<&str> = d.interfaces.iter().map(|i| i.name.as_str()).collect();
    match ask(
        c,
        ops,
        &[
            "/ip/route/print",
            "=.proplist=gateway,gateway-status,immediate-gw",
            "?dst-address=0.0.0.0/0",
            "?active=true",
        ],
    )
    .await?
    {
        Ok(a) => d.uplinks = uplinks(&a.rows, &names),
        Err(t) => lost("default route", t.why()),
    }
    let up: Vec<&Interface> = d
        .interfaces
        .iter()
        .filter(|i| d.uplinks.contains(&i.name))
        .collect();
    let total = |f: fn(&Interface) -> Option<u64>| {
        up.iter()
            .map(|i| f(i))
            .try_fold(0u64, |a, x| Some(a.saturating_add(x?)))
    };
    match (up.is_empty(), total(|i| i.rx_bytes), total(|i| i.tx_bytes)) {
        (false, Some(down_bytes), Some(up_bytes)) => {
            s.traffic = Some(Traffic {
                up_bytes,
                down_bytes,
                scope: format!(
                    "internet interface {}, since the router started",
                    d.uplinks.join(" + ")
                ),
            });
        }
        (true, ..) => lost(
            "internet traffic",
            "no interface with an active default route",
        ),
        _ => lost("internet traffic", "the interface has no counters"),
    }

    match ask(c, ops, &["/ppp/active/print", "=.proplist=service"]).await? {
        Ok(a) => {
            let mut by: Vec<(String, u64)> = Vec::new();
            for r in &a.rows {
                let k = text(r, "service").unwrap_or_else(|| "other".into());
                match by.iter_mut().find(|x| x.0 == k) {
                    Some(x) => x.1 += 1,
                    None => by.push((k, 1)),
                }
            }
            by.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
            by.truncate(12);
            d.ppp = Some(by);
        }
        Err(t) => lost("PPP sessions", t.why()),
    }
    match ask(c, ops, &["/ip/hotspot/active/print", "=count-only="]).await? {
        Ok(a) => {
            d.hotspot = num(&a.done, "ret");
            if d.hotspot.is_none() {
                lost("Hotspot users", "no count in the router's answer");
            }
        }
        Err(t) => lost("Hotspot users", t.why()),
    }

    for i in &d.interfaces {
        if let Some(k) = i.kind.strip_suffix("-out") {
            d.vpn.push(Link {
                name: i.name.clone(),
                kind: k.into(),
                state: i.state.clone(),
                handshake_s: None,
            });
        }
    }
    match ask(
        c,
        ops,
        &[
            "/interface/wireguard/peers/print",
            "=.proplist=.id,interface,name,comment,disabled,last-handshake",
        ],
    )
    .await?
    {
        Ok(a) => d.vpn.extend(a.rows.iter().map(|r| {
            let handshake_s = r.get("last-handshake").and_then(|v| seconds(v));
            let label = text(r, "comment").or_else(|| text(r, "name"));
            let state = if yes(r, "disabled") {
                "disabled"
            } else if handshake_s.is_some_and(|s| s <= WG_ACTIVE_S) {
                "up"
            } else {
                "idle"
            };
            Link {
                name: format!(
                    "{} · {}",
                    text(r, "interface").unwrap_or_else(|| "wireguard".into()),
                    label.unwrap_or_else(|| format!("peer {}", text(r, ".id").unwrap_or_default()))
                ),
                kind: "wireguard".into(),
                state: state.into(),
                handshake_s,
            }
        })),
        Err(t) => lost("WireGuard peers", t.why()),
    }
    match ask(
        c,
        ops,
        &[
            "/ip/ipsec/active-peers/print",
            "=.proplist=.id,state,comment",
        ],
    )
    .await?
    {
        Ok(a) => d.vpn.extend(a.rows.iter().map(|r| {
            Link {
                name: text(r, "comment")
                    .unwrap_or_else(|| format!("peer {}", text(r, ".id").unwrap_or_default())),
                kind: "ipsec".into(),
                state: match r.get("state").map(String::as_str) {
                    Some("established") => "up",
                    Some(_) => "down",
                    None => "unknown",
                }
                .into(),
                handshake_s: None,
            }
        })),
        Err(t) => lost("IPsec peers", t.why()),
    }
    d.vpn.truncate(MAX_VPN);
    let up_names = d.uplinks.clone();
    d.interfaces
        .retain(|i| !session(&i.kind) || up_names.contains(&i.name));
    arrange(&mut d);
    s.device = Some(d);
    Ok(s)
}

/// One recorded command.
async fn ask<S: AsyncRead + AsyncWrite + Unpin>(
    c: &mut Conn<S>,
    ops: &mut Vec<OpRecord>,
    words: &[&str],
) -> Result<Result<Answer, Trap>, PanelError> {
    ops.push(OpRecord {
        method: "API".into(),
        path: words[0].into(),
        status: None,
    });
    let r = c.talk(words).await?;
    if let Some(o) = ops.last_mut() {
        o.status = Some(match &r {
            Ok(_) => 200,
            Err(t) if t.denied() => 403,
            Err(_) => 404,
        });
    }
    Ok(r)
}

/// Read a router once: connect, sign in, ask, disconnect.
pub async fn read_once(
    origin: &Origin,
    ca_pem: Option<&str>,
    creds: &Credentials,
    allow_private: &[ipnet::IpNet],
) -> ReadOutcome {
    let t0 = Instant::now();
    let mut ops = Vec::new();
    let result = tokio::time::timeout(
        READ_TIMEOUT,
        exchange(origin, ca_pem, creds, allow_private, &mut ops),
    )
    .await
    .unwrap_or(Err(PanelError::Timeout));
    ReadOutcome {
        result,
        ops,
        latency_ms: super::http::elapsed_ms(t0),
    }
}

async fn exchange(
    origin: &Origin,
    ca_pem: Option<&str>,
    creds: &Credentials,
    allow_private: &[ipnet::IpNet],
    ops: &mut Vec<OpRecord>,
) -> Result<Snapshot, PanelError> {
    let Credentials::Password { username, password } = creds else {
        return Err(PanelError::InvalidUrl(
            "a router is read with a user name and password".into(),
        ));
    };
    let mut net = match ca_pem {
        None => Client::new(origin.clone(), None, READS)?,
        Some(pem) => Client::with_tls(origin.clone(), private_trust(pem)?, READS),
    };
    net.allow_private = allow_private.to_vec();
    ops.push(OpRecord {
        method: "API".into(),
        path: "/login".into(),
        status: None,
    });
    // A router without a certificate refuses the TLS handshake.
    let io = net.connect().await.map_err(|e| {
        match e {
        PanelError::Transport(m) if m.starts_with("TLS:") => PanelError::Certificate(
            "the router did not complete the TLS handshake; the api-ssl service needs a certificate"
                .into(),
        ),
        e => e,
    }
    })?;
    let mut c = Conn {
        io,
        left: MAX_BYTES,
    };
    let r = sign_in(&mut c, username, password.expose()).await;
    ops[0].status = match &r {
        Ok(()) => Some(200),
        Err(PanelError::BadCredentials) => Some(401),
        Err(PanelError::Forbidden(_)) => Some(403),
        Err(_) => None,
    };
    r?;
    let s = collect(&mut c, ops).await?;
    let _ = tokio::time::timeout(Duration::from_secs(1), c.io.shutdown()).await;
    Ok(s)
}

/// TLS that trusts only the pasted certificates: as authorities, and each one
/// also as the router's own certificate. The second form compares the whole
/// certificate, so its host name does not matter, but it must not be expired.
fn private_trust(pem: &str) -> Result<Arc<rustls::ClientConfig>, PanelError> {
    let bad = |e: String| PanelError::InvalidUrl(e);
    let certs: Vec<CertificateDer<'static>> = crate::pem::certs(&mut pem.as_bytes())
        .collect::<Result<_, _>>()
        .map_err(|e| bad(format!("certificate: {e}")))?;
    let mut roots = rustls::RootCertStore::empty();
    for c in &certs {
        roots
            .add(c.clone())
            .map_err(|e| bad(format!("certificate: {e}")))?;
    }
    if certs.is_empty() {
        return Err(bad("the text contains no certificate".into()));
    }
    let web = WebPkiServerVerifier::builder_with_provider(Arc::new(roots), crate::tls::provider())
        .build()
        .map_err(|e| PanelError::Transport(e.to_string()))?;
    let tls = rustls::ClientConfig::builder_with_provider(crate::tls::provider())
        .with_safe_default_protocol_versions()
        .map_err(|e| PanelError::Transport(e.to_string()))?
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(Private { certs, web }))
        .with_no_client_auth();
    Ok(Arc::new(tls))
}

#[derive(Debug)]
struct Private {
    certs: Vec<CertificateDer<'static>>,
    web: Arc<WebPkiServerVerifier>,
}

impl ServerCertVerifier for Private {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        intermediates: &[CertificateDer<'_>],
        server_name: &ServerName<'_>,
        ocsp: &[u8],
        now: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        if self.certs.iter().any(|c| c == end_entity) {
            crate::node::check_dates(end_entity, now)?;
            return Ok(ServerCertVerified::assertion());
        }
        self.web
            .verify_server_cert(end_entity, intermediates, server_name, ocsp, now)
    }
    // The handshake must still prove possession of the private key.
    fn verify_tls12_signature(
        &self,
        m: &[u8],
        c: &CertificateDer<'_>,
        d: &rustls::DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        self.web.verify_tls12_signature(m, c, d)
    }
    fn verify_tls13_signature(
        &self,
        m: &[u8],
        c: &CertificateDer<'_>,
        d: &rustls::DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        self.web.verify_tls13_signature(m, c, d)
    }
    fn supported_verify_schemes(&self) -> Vec<rustls::SignatureScheme> {
        self.web.supported_verify_schemes()
    }
}

/// Fill in the rates of `new` from the counters of the reading before it.
/// Nothing is derived across a restart, a counter that went back, or more
/// than an hour without a reading.
pub fn rates(new: &mut Snapshot, before: Option<&(i64, Snapshot)>, now_ms: i64) {
    let Some((t, old)) = before else { return };
    let dt = (now_ms - t) as f64 / 1000.0;
    if !(5.0..=3700.0).contains(&dt) {
        return;
    }
    let up = |s: &Snapshot| s.remote_host.as_ref().and_then(|h| h.uptime_s);
    if let Some(u) = up(new)
        && (up(old).is_some_and(|o| u < o) || (u as f64) < dt)
    {
        return;
    }
    let (Some(d), Some(o)) = (&mut new.device, &old.device) else {
        return;
    };
    for i in &mut d.interfaces {
        let Some(p) = o.interfaces.iter().find(|p| p.name == i.name) else {
            continue;
        };
        let rate = |a: Option<u64>, b: Option<u64>| Some((b?.checked_sub(a?)? as f64 / dt) as u64);
        // Both or none: one counter that went back means both were reset.
        if let (Some(rx), Some(tx)) = (rate(p.rx_bytes, i.rx_bytes), rate(p.tx_bytes, i.tx_bytes)) {
            i.down_bps = Some(rx);
            i.up_bps = Some(tx);
        }
    }
}

/// How the history of an interface is stored among the samples of nodes.
pub fn sample_id(interface: &str) -> String {
    format!("if:{interface}")
}

#[cfg(test)]
mod tests;
