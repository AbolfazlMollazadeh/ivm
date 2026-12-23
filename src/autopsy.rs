//! Path Autopsy: what a failing check proves, layer by layer.
//!
//! The newest result names the layer that failed. Results of other monitors
//! (same source, same destination, other address family) then support or
//! weaken explanations. Everything stated comes from stored measurements; a
//! cause is "likely" with a confidence, never a fact, and what was not
//! measured is listed as missing.

use crate::probes::Protocol;
use crate::targets::{Target, TargetError};
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Confidence {
    Low,
    Medium,
    High,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Layer {
    pub name: String,
    /// ok, failed, not_reached, not_measured
    pub state: String,
}

/// Why something is wrong, as far as the evidence goes.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Explanation {
    /// The component in trouble, in plain words.
    pub component: String,
    /// Stable code of the likely cause; wording is chosen when shown.
    pub cause: String,
    pub likely_cause: String,
    pub confidence: Option<Confidence>,
    pub layers: Vec<Layer>,
    pub evidence: Vec<String>,
    pub alternatives: Vec<String>,
    /// Measurements that would settle it and do not exist.
    pub missing: Vec<String>,
    pub steps: Vec<String>,
    /// Read-only commands for the named source server.
    pub commands: Vec<String>,
}

fn v(x: &[&str]) -> Vec<String> {
    x.iter().map(|s| (*s).to_string()).collect()
}

// ------------------------------------------------------------ wording

/// Cause code, English and Persian wording.
const CAUSES: &[(&str, &str, &str)] = &[
    (
        "source_network",
        "The connection of the source server itself, since most of its destinations fail together.",
        "اتصال خود سرور مبدأ؛ چون بیشتر مقصدهای آن هم‌زمان قطع شده‌اند.",
    ),
    (
        "destination_down",
        "The destination or its network: it fails from several places.",
        "خود مقصد یا شبکه آن؛ از چند جا در دسترس نیست.",
    ),
    (
        "path_from_source",
        "The path between this source and the destination: another source still reaches it.",
        "مسیر بین این مبدأ و مقصد؛ از مبدأ دیگری هنوز در دسترس است.",
    ),
    (
        "name_resolution",
        "The name could not be resolved on the source server.",
        "نام مقصد روی سرور مبدأ به آدرس تبدیل نشد.",
    ),
    (
        "name_missing",
        "The DNS answer says this name does not exist.",
        "پاسخ DNS می‌گوید این نام وجود ندارد.",
    ),
    (
        "dns_server",
        "The DNS server answered with an error or not at all.",
        "سرور DNS پاسخ نداد یا خطا برگرداند.",
    ),
    (
        "dns_answer",
        "The DNS server answered, but not with what this monitor expects.",
        "سرور DNS پاسخ داد، اما نه با مقدار مورد انتظار.",
    ),
    (
        "no_packets",
        "Packets get no answer: the server is off, the path is broken, or a firewall drops them.",
        "بسته‌ها بی‌پاسخ می‌مانند: سرور خاموش است، مسیر قطع است یا فایروال آن‌ها را دور می‌اندازد.",
    ),
    (
        "no_route",
        "A router or this server reports no route to the destination.",
        "یک روتر یا همین سرور می‌گوید مسیری به مقصد وجود ندارد.",
    ),
    (
        "port_closed",
        "The server is reachable, but nothing listens on this port or a firewall rejects it.",
        "سرور در دسترس است، اما روی این پورت سرویسی گوش نمی‌دهد یا فایروال آن را رد می‌کند.",
    ),
    (
        "connection_cut",
        "The connection was opened and then closed by the server or something on the path.",
        "اتصال برقرار شد و سپس سرور یا چیزی در مسیر آن را بست.",
    ),
    (
        "quic_blocked",
        "UDP on this port gets no answer while TCP works: QUIC is not enabled there, or UDP is filtered.",
        "روی این پورت UDP پاسخی ندارد ولی TCP کار می‌کند: یا QUIC فعال نیست یا UDP فیلتر شده است.",
    ),
    (
        "quic_unsupported",
        "The server answers but does not offer the requested QUIC protocol or version.",
        "سرور پاسخ می‌دهد اما پروتکل یا نسخه QUIC خواسته‌شده را ندارد.",
    ),
    (
        "certificate_expired",
        "The server presents a certificate outside its validity period.",
        "گواهی سرور خارج از بازه اعتبار است.",
    ),
    (
        "certificate_name",
        "The server presents a certificate for another name.",
        "گواهی سرور برای نام دیگری صادر شده است.",
    ),
    (
        "certificate_untrusted",
        "The certificate does not lead to a public authority: self-signed, an incomplete chain, or another server answers.",
        "گواهی به مرجع معتبر عمومی نمی‌رسد: خودامضا است، زنجیره ناقص است یا سرور دیگری پاسخ می‌دهد.",
    ),
    (
        "tls_refused",
        "The server is reachable but the TLS handshake fails.",
        "سرور در دسترس است اما برقراری TLS شکست می‌خورد.",
    ),
    (
        "tls_silent",
        "TCP connects, but the TLS handshake gets no answer. An overloaded server or filtering of this server name can both cause this.",
        "TCP وصل می‌شود اما TLS پاسخی نمی‌گیرد. سرور پرفشار یا فیلتر شدن این نام هر دو ممکن است.",
    ),
    (
        "not_expected_protocol",
        "Something answers on this port, but not with the expected protocol.",
        "روی این پورت چیزی پاسخ می‌دهد، اما نه با پروتکل مورد انتظار.",
    ),
    (
        "protocol_version",
        "The server works, but does not offer the requested protocol version.",
        "سرور کار می‌کند، اما نسخه خواسته‌شده پروتکل را ارائه نمی‌دهد.",
    ),
    (
        "app_error",
        "The application answers with an error or an unexpected result.",
        "برنامه با خطا یا نتیجه غیرمنتظره پاسخ می‌دهد.",
    ),
    (
        "app_slow",
        "The server accepts the connection, but the application does not answer in time.",
        "سرور اتصال را می‌پذیرد اما برنامه به‌موقع پاسخ نمی‌دهد.",
    ),
    (
        "loss_shared",
        "Loss affects several destinations of this source, so it is likely near the source.",
        "چند مقصد این مبدأ دچار افت بسته‌اند؛ پس احتمالاً مشکل نزدیک مبدأ است.",
    ),
    (
        "loss_single",
        "Only this destination loses packets: its path, its server, or a limit on ping answers.",
        "فقط این مقصد بسته گم می‌کند: مسیر آن، سرور آن یا محدودیت پاسخ به پینگ.",
    ),
    (
        "delay_shared",
        "Several destinations of this source became slower together: likely the source's link or load.",
        "چند مقصد این مبدأ هم‌زمان کند شده‌اند: احتمالاً لینک یا بار سرور مبدأ.",
    ),
    (
        "delay_single",
        "Only this destination became slower: a changed route, congestion on it, or a busy server.",
        "فقط این مقصد کند شده است: تغییر مسیر، ازدحام یا شلوغی سرور مقصد.",
    ),
    (
        "unstable",
        "The destination answers only some of the time.",
        "مقصد فقط گاهی پاسخ می‌دهد.",
    ),
    (
        "port_filtered",
        "The server is reachable, but this port gets no answer: a firewall drops it, or the service is not running.",
        "سرور در دسترس است اما این پورت پاسخی نمی‌دهد: فایروال آن را دور می‌اندازد یا سرویس اجرا نیست.",
    ),
    (
        "name_interrupted",
        "Connections with this server name are cut off, with another name they are not. The server or something on the path reacts to the name.",
        "اتصال با این نام سرور قطع می‌شود اما با نام دیگر نه. خود سرور یا چیزی در مسیر به این نام واکنش نشان می‌دهد.",
    ),
    (
        "packet_size",
        "Large packets disappear on the path without a message, so connections open and then stall.",
        "بسته‌های بزرگ در مسیر بی‌صدا گم می‌شوند؛ اتصال برقرار می‌شود و سپس گیر می‌کند.",
    ),
    (
        "resolver_here",
        "The resolver of the source server fails, while other resolvers know the name.",
        "سرور DNS سرور مبدأ کار نمی‌کند، اما سرورهای DNS دیگر این نام را می‌شناسند.",
    ),
    (
        "one_family",
        "Only one IP version fails; the other one works.",
        "فقط یکی از نسخه‌های IP مشکل دارد و دیگری کار می‌کند.",
    ),
    (
        "vpn_server_name",
        "The address of the VPN server does not resolve.",
        "نام سرور VPN به آدرس تبدیل نمی‌شود.",
    ),
    (
        "vpn_server_down",
        "The VPN server gets no connection: it is off, unreachable, or a firewall drops the port.",
        "به سرور VPN وصل نمی‌شود: خاموش یا خارج از دسترس است یا فایروال پورت را بسته است.",
    ),
    (
        "vpn_port_closed",
        "The VPN server is reachable, but no service listens on the port of this configuration.",
        "سرور VPN در دسترس است اما روی پورت این کانفیگ سرویسی اجرا نیست.",
    ),
    (
        "vpn_udp_silent",
        "UDP on the port of this configuration gets no answer: the service is off, the keys are wrong, or UDP is filtered.",
        "UDP روی پورت این کانفیگ پاسخی ندارد: سرویس خاموش است، کلیدها اشتباه‌اند یا UDP فیلتر شده است.",
    ),
    (
        "vpn_tls",
        "The TLS connection to the VPN server fails before the VPN protocol starts.",
        "اتصال TLS به سرور VPN پیش از شروع پروتکل شکست می‌خورد.",
    ),
    (
        "vpn_handshake",
        "The VPN server accepts the connection, but no tunnel opens: a disabled user, outdated settings or a TLS problem.",
        "سرور VPN اتصال را می‌پذیرد اما تونل باز نمی‌شود: کاربر غیرفعال، تنظیمات قدیمی یا مشکل TLS.",
    ),
    (
        "vpn_slow",
        "The tunnel works but is slower than usual: a busy VPN server or congestion on the way.",
        "تونل کار می‌کند اما کندتر از معمول است: سرور VPN شلوغ است یا مسیر ازدحام دارد.",
    ),
    (
        "vpn_auth",
        "The VPN server answers but does not accept this configuration: the user was removed or disabled, or its settings changed.",
        "سرور VPN پاسخ می‌دهد اما این کانفیگ را نمی‌پذیرد: کاربر حذف یا غیرفعال شده یا تنظیمات عوض شده است.",
    ),
    (
        "vpn_transport",
        "The web server in front of the VPN answers, but not on the WebSocket path of this configuration.",
        "وب‌سرور جلوی VPN پاسخ می‌دهد اما نه روی مسیر WebSocket این کانفیگ.",
    ),
    (
        "vpn_no_traffic",
        "The tunnel opens, but no traffic comes back: the VPN server cannot reach the internet, or large packets get lost.",
        "تونل باز می‌شود اما ترافیکی برنمی‌گردد: سرور VPN به اینترنت دسترسی ندارد یا بسته‌های بزرگ گم می‌شوند.",
    ),
    (
        "vpn_expired",
        "The subscription has expired.",
        "اعتبار اشتراک تمام شده است.",
    ),
    (
        "vpn_quota",
        "The traffic allowance of the subscription is used up.",
        "حجم مجاز اشتراک تمام شده است.",
    ),
    (
        "vpn_server_shared",
        "The VPN server itself: all of its tested configurations fail together.",
        "خود سرور VPN؛ همه کانفیگ‌های آزمایش‌شده آن هم‌زمان قطع شده‌اند.",
    ),
    (
        "vpn_all_down",
        "The connection of this monitoring server, since configurations of all VPN servers fail together.",
        "اتصال همین سرور مانیتورینگ؛ چون کانفیگ‌های همه سرورها هم‌زمان قطع شده‌اند.",
    ),
    (
        "node_silent",
        "The node server is down, its IVM service stopped, or it cannot reach this server.",
        "سرور نود خاموش است، سرویس IVM آن متوقف شده یا به این سرور دسترسی ندارد.",
    ),
    (
        "node_stopped",
        "The IVM service on the node was stopped or the server was shut down in an orderly way.",
        "سرویس IVM روی نود متوقف شده یا سرور به‌صورت عادی خاموش شده است.",
    ),
    (
        "node_memory",
        "The node probably ran out of memory: it was almost used up in the last reports.",
        "احتمالاً حافظه نود تمام شده است؛ در آخرین گزارش‌ها تقریباً پر بود.",
    ),
    (
        "node_disk",
        "The disk of the node was full in the last reports, so its services may have stopped.",
        "دیسک نود در آخرین گزارش‌ها پر بود و ممکن است سرویس‌های آن متوقف شده باشند.",
    ),
    (
        "node_network",
        "The network of the node: its monitors already failed or lost packets before it went silent.",
        "شبکه نود؛ مانیتورهای آن پیش از قطع گزارش خطا یا افت بسته داشتند.",
    ),
    (
        "nodes_all_silent",
        "This server's own connection or firewall, since all nodes went silent together.",
        "اتصال یا فایروال همین سرور؛ چون همه نودها هم‌زمان ساکت شده‌اند.",
    ),
    (
        "node_unreachable",
        "The node server does not answer from here either: it is off, or its network is down.",
        "سرور نود از اینجا هم پاسخ نمی‌دهد: خاموش است یا شبکه‌اش قطع است.",
    ),
    (
        "node_service",
        "The node server is up, but its IVM service does not report: the service stopped, or it cannot reach this server.",
        "سرور نود روشن است اما سرویس IVM آن گزارش نمی‌دهد: متوقف شده یا به این سرور دسترسی ندارد.",
    ),
    (
        "panel_unreachable",
        "The panel does not answer: it is stopped, its server is down, or a firewall blocks this server.",
        "پنل پاسخ نمی‌دهد: متوقف شده، سرور آن خاموش است یا فایروال این سرور را بسته است.",
    ),
    (
        "panel_login",
        "The panel refuses the stored login: the password, token or its rights changed.",
        "پنل ورود ذخیره‌شده را نمی‌پذیرد: رمز، توکن یا دسترسی آن تغییر کرده است.",
    ),
    (
        "panel_certificate",
        "The certificate of the panel is not valid for this address.",
        "گواهی پنل برای این آدرس معتبر نیست.",
    ),
    (
        "panel_busy",
        "The panel limits how often it may be asked.",
        "پنل تعداد درخواست‌ها را محدود کرده است.",
    ),
    (
        "panel_answer",
        "The panel answers differently than expected: its address, path or version changed.",
        "پاسخ پنل با انتظار فرق دارد: آدرس، مسیر یا نسخه آن تغییر کرده است.",
    ),
    (
        "panel_node",
        "The panel lost its connection to this node: the node server or its VPN service is down, or the way between them is blocked.",
        "ارتباط پنل با این نود قطع شده: سرور نود یا سرویس VPN آن خاموش است یا مسیر بین آن‌ها بسته است.",
    ),
    (
        "panel_nodes",
        "Something the nodes share: the panel server, its network, or a certificate all nodes use.",
        "چیزی که بین نودها مشترک است: سرور پنل، شبکه آن یا گواهی مشترک نودها.",
    ),
    (
        "node_traffic_low",
        "Fewer users, a limit at the provider, or a connection problem of the node. A drop alone proves none of them.",
        "کاربر کمتر، محدودیت ارائه‌دهنده یا مشکل اتصال نود؛ افت به‌تنهایی هیچ‌کدام را ثابت نمی‌کند.",
    ),
    (
        "feed_refused",
        "The subscription server refuses the link: it was changed, disabled or has expired.",
        "سرور اشتراک این لینک را نمی‌پذیرد: تغییر کرده، غیرفعال یا منقضی شده است.",
    ),
    (
        "feed_unreachable",
        "The subscription server does not answer from here.",
        "سرور اشتراک از اینجا پاسخ نمی‌دهد.",
    ),
    (
        "feed_content",
        "The link answers, but not with a subscription IVM can read.",
        "لینک پاسخ می‌دهد اما محتوای آن اشتراک قابل خواندن نیست.",
    ),
    (
        "own_certificate",
        "The certificate of this panel was not renewed in time.",
        "گواهی این پنل به‌موقع تمدید نشده است.",
    ),
    (
        "queue_stuck",
        "Telegram cannot be reached from this server, or the bot settings are no longer valid.",
        "تلگرام از این سرور در دسترس نیست یا تنظیمات ربات دیگر معتبر نیست.",
    ),
    (
        "clock",
        "The clock of the node is wrong, so its results get wrong times and certificates may be refused.",
        "ساعت نود نادرست است؛ زمان نتایج اشتباه ثبت می‌شود و گواهی‌ها ممکن است رد شوند.",
    ),
    (
        "service_crash",
        "The IVM service on the node ended without a normal stop and started again.",
        "سرویس IVM روی نود بدون توقف عادی پایان یافته و دوباره اجرا شده است.",
    ),
    (
        "unknown",
        "The measurements do not point to one cause.",
        "اندازه‌گیری‌ها به یک علت مشخص اشاره نمی‌کنند.",
    ),
];

pub fn cause_text(code: &str, fa: bool) -> Option<&'static str> {
    CAUSES
        .iter()
        .find(|c| c.0 == code)
        .map(|c| if fa { c.2 } else { c.1 })
}

pub fn set(e: &mut Explanation, code: &str, c: Confidence) {
    e.cause = code.into();
    e.likely_cause = cause_text(code, false).unwrap_or_default().into();
    e.confidence = Some(c);
}

// ------------------------------------------------------------ layers

const LAYERS: [&str; 5] = [
    "Name resolution",
    "Network path",
    "Transport",
    "Encryption",
    "Application",
];

/// Layers a protocol uses, as indexes into [`LAYERS`].
fn used(protocol: Protocol, host: &str) -> Vec<usize> {
    use Protocol::*;
    let name = protocol != Dns && host.parse::<std::net::IpAddr>().is_err();
    let rest: &[usize] = match protocol {
        Icmp => &[1],
        Tcp => &[1, 2],
        Http => &[1, 2, 4],
        Udp | Dns => &[1, 4],
        Tls | Quic => &[1, 2, 3],
        Https => &[1, 2, 3, 4],
    };
    name.then_some(0)
        .into_iter()
        .chain(rest.iter().copied())
        .collect()
}

/// The layer a failure belongs to.
fn failed_layer(stage: &str, reason: &str) -> usize {
    match (stage, reason) {
        ("resolve", _) => 0,
        (_, "unreachable" | "host_unreachable" | "network_unreachable" | "blocked_locally") => 1,
        ("icmp", _) => 1,
        ("connect", "timeout") => 1,
        ("connect", _) => 2,
        ("quic", "quic_no_answer" | "refused") => 2,
        ("quic" | "tls", _) => 3,
        _ => 4,
    }
}

pub(crate) fn layers(
    protocol: Protocol,
    host: &str,
    outcome: &str,
    stage: &str,
    reason: &str,
) -> Vec<Layer> {
    let bad = (outcome == "failed").then(|| failed_layer(stage, reason));
    used(protocol, host)
        .into_iter()
        .map(|i| Layer {
            name: LAYERS[i].into(),
            state: match bad {
                _ if outcome == "unknown" => "not_measured",
                None => "ok",
                Some(b) if i < b => "ok",
                // Several layers may share one stage (UDP has no handshake).
                Some(b) if i == b => "failed",
                Some(_) => "not_reached",
            }
            .into(),
        })
        .collect()
}

// ------------------------------------------------------------ neighbours

struct Latest {
    name: String,
    source: Option<String>,
    agent: Option<i64>,
    id: i64,
    host: String,
    family: String,
    protocol: String,
    port: Option<i64>,
    ok: bool,
    lossy: bool,
}

/// The newest fresh result of every enabled monitor, except failures of the
/// measuring itself.
fn latest(c: &Connection, now: i64) -> rusqlite::Result<Vec<Latest>> {
    let mut st = c.prepare_cached(
        "SELECT t.name, a.name, t.agent_id, t.id, t.host, r.family, r.outcome, IFNULL(r.sent, 0), IFNULL(r.received, 0), t.protocol, t.port
         FROM targets t LEFT JOIN agents a ON a.id = t.agent_id
         JOIN check_results r ON r.target_id = t.id AND r.slot_start_ms =
           (SELECT MAX(slot_start_ms) FROM check_results x WHERE x.target_id = t.id AND x.family = r.family)
         WHERE t.enabled = 1 AND r.outcome != 'unknown' AND r.ts_ms >= ?1 - 3000 * t.interval_s",
    )?;
    st.query_map([now], |r| {
        let (sent, got): (i64, i64) = (r.get(7)?, r.get(8)?);
        Ok(Latest {
            name: r.get(0)?,
            source: r.get(1)?,
            agent: r.get(2)?,
            id: r.get(3)?,
            host: r.get(4)?,
            family: r.get(5)?,
            ok: r.get::<_, String>(6)? == "ok",
            lossy: sent >= 5 && got * 10 <= sent * 9,
            protocol: r.get(9)?,
            port: r.get(10)?,
        })
    })?
    .collect()
}

/// One source's destinations: distinct hosts measured, and how many of them
/// fail everywhere they are measured from this source.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Spread {
    pub hosts: usize,
    pub failing: usize,
    pub names: Vec<String>,
}

/// Distinct destinations needed before "most of them fail" means anything.
pub const SHARED_HOSTS: usize = 3;

impl Spread {
    pub fn shared(&self) -> bool {
        self.hosts >= SHARED_HOSTS && self.failing * 5 >= self.hosts * 4
    }
}

fn spread_of(all: &[Latest], agent: Option<i64>, bad: impl Fn(&Latest) -> bool) -> Spread {
    let mut by: std::collections::BTreeMap<&str, bool> = Default::default();
    for l in all.iter().filter(|l| l.agent == agent) {
        let e = by.entry(&l.host).or_insert(true);
        *e = *e && bad(l);
    }
    Spread {
        hosts: by.len(),
        failing: by.values().filter(|b| **b).count(),
        names: all
            .iter()
            .filter(|l| l.agent == agent && bad(l) && by.get(l.host.as_str()) == Some(&true))
            .map(|l| l.name.clone())
            .collect(),
    }
}

pub fn spread(c: &Connection, agent: Option<i64>, now: i64) -> rusqlite::Result<Spread> {
    Ok(spread_of(&latest(c, now)?, agent, |l| !l.ok))
}

// ------------------------------------------------------------ the autopsy

/// Characters allowed in a suggested command without quoting.
pub(crate) fn plain(s: &str) -> bool {
    !s.is_empty()
        && !s.starts_with('-')
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | ':' | '_'))
}

/// Read-only commands that repeat the failing layer by hand.
pub fn commands(t: &Target, family: &str) -> Vec<String> {
    use Protocol::*;
    let (host, server) = match t.host.split_once('@') {
        Some((h, s)) => (h, Some(s)),
        None => (t.host.as_str(), None),
    };
    if !plain(host) || server.is_some_and(|s| !plain(s)) {
        return Vec::new();
    }
    let f = if family == "v6" { 6 } else { 4 };
    let port = t.port.or(t.protocol.default_port()).unwrap_or(0);
    let url_host = if host.contains(':') {
        format!("[{host}]")
    } else {
        host.to_string()
    };
    let sni = t
        .options
        .sni
        .as_deref()
        .filter(|s| plain(s))
        .unwrap_or(host);
    let mut out = vec![format!("ping -{f} -c 20 {host}")];
    let curl = |scheme: &str| {
        format!(
            "curl -{f} -sS -o /dev/null -w '%{{http_code}} %{{http_version}} %{{time_total}}s\\n' --max-time 10 {scheme}://{url_host}:{port}/"
        )
    };
    let tls = || {
        format!(
            "openssl s_client -{f} -connect {url_host}:{port} -servername {sni} -brief </dev/null"
        )
    };
    let tcp = || format!("nc -{f} -vz -w 5 {host} {port}");
    match t.protocol {
        Icmp => out.push(format!("tracepath -{f} {host}")),
        Tcp => out.push(tcp()),
        Udp => {}
        Dns => {
            let at = server.map_or(String::new(), |s| format!("@{s} "));
            out = vec![format!("dig {at}{host}"), format!("dig +tcp {at}{host}")];
        }
        Http => out.extend([tcp(), curl("http")]),
        Https => out.extend([tls(), curl("https")]),
        Tls => out.extend([tcp(), tls()]),
        // The usual curl has no HTTP/3, so only the TCP side is offered.
        Quic => out.push(tcp()),
    }
    out
}

pub(crate) fn why(
    stage: &str,
    reason: &str,
    tcp_answers: Option<bool>,
) -> (&'static str, Confidence) {
    use Confidence::*;
    match (stage, reason) {
        ("resolve", _) => ("name_resolution", High),
        (_, "nxdomain") => ("name_missing", High),
        (
            _,
            "servfail" | "refused_query" | "rcode_error" | "no_response" | "tcp_fallback_failed",
        ) => ("dns_server", High),
        (_, "no_answer" | "unexpected_answer" | "wrong_answer") => ("dns_answer", High),
        (_, "unreachable" | "host_unreachable" | "network_unreachable" | "blocked_locally") => {
            ("no_route", High)
        }
        ("connect" | "response", "refused") => ("port_closed", High),
        ("quic", "quic_no_answer" | "refused") if tcp_answers == Some(true) => {
            ("quic_blocked", Medium)
        }
        ("quic", "quic_version" | "alpn_rejected") => ("quic_unsupported", High),
        ("quic", "quic_no_answer") | ("icmp", _) | ("connect", "timeout") => ("no_packets", Medium),
        (_, "no_reply" | "no_replies") => ("no_packets", Medium),
        (_, "cert_expired" | "cert_not_yet_valid") => ("certificate_expired", High),
        (_, "cert_name_mismatch") => ("certificate_name", High),
        (_, "cert_untrusted") => ("certificate_untrusted", Medium),
        (_, "not_tls" | "malformed_response") => ("not_expected_protocol", High),
        (_, "alpn_not_negotiated" | "alpn_rejected" | "tls_version") => ("protocol_version", High),
        (_, "tls_timeout") => ("tls_silent", Medium),
        (_, "reset" | "closed_early" | "disconnected" | "quic_closed" | "write_failed") => {
            ("connection_cut", Medium)
        }
        ("tls" | "quic", _) => ("tls_refused", Medium),
        (_, "timeout" | "body_incomplete") => ("app_slow", Medium),
        (_, "unexpected_status" | "marker_missing" | "unexpected_reply") => ("app_error", High),
        _ => ("unknown", Low),
    }
}

/// Steps that follow from a cause.
pub fn steps(code: &str) -> Vec<String> {
    v(match code {
        "source_network" => &[
            "Check the source server's network interface, gateway and firewall.",
            "Look for a provider notice or a changed route.",
            "Compare the start time with other alerts of this server.",
        ],
        "destination_down" => &[
            "Check whether the destination server and its service run.",
            "Ask its provider about an outage.",
        ],
        "path_from_source" | "no_packets" | "loss_single" | "delay_single" => &[
            "Press Diagnose to measure the path while the problem lasts.",
            "Check firewalls on both ends.",
            "Compare with another source.",
        ],
        "no_route" => &[
            "Check the source server's routes for this address family.",
            "Check local firewall rules that reject the destination.",
        ],
        "name_resolution" => &[
            "Test the name on the source server.",
            "Check /etc/resolv.conf and the resolver it names.",
        ],
        "name_missing" => &[
            "Check the name for a typo.",
            "Check the domain's records and its registration.",
        ],
        "dns_server" => &[
            "Query another resolver and compare.",
            "Check that the DNS server runs and permits this client.",
        ],
        "dns_answer" => &[
            "Compare the records at the authoritative server.",
            "Different addresses can be normal for a CDN.",
        ],
        "port_closed" => &[
            "Check that the service runs and listens on this port.",
            "Check the firewall on the destination.",
        ],
        "connection_cut" => &[
            "Check the service's log at the time of the failure.",
            "Compare from another network.",
        ],
        "quic_blocked" => &[
            "Check that the server listens on UDP, not only on TCP.",
            "Allow UDP on this port in the firewall.",
            "Compare from another source.",
        ],
        "quic_unsupported" | "protocol_version" => {
            &["Enable the protocol on the server, or change the monitor type."]
        }
        "certificate_expired" => &[
            "Renew the certificate and reload the service.",
            "Check the clock of both servers.",
        ],
        "certificate_name" => &[
            "Check the server name in the monitor.",
            "Install a certificate that covers this name.",
        ],
        "certificate_untrusted" => &[
            "Install the full certificate chain.",
            "Compare the certificate from another network.",
        ],
        "tls_refused" | "tls_silent" => &[
            "Compare with another server name on the same address.",
            "Check the load and TLS settings of the server.",
        ],
        "port_filtered" | "vpn_udp_silent" => &[
            "Check that the service runs and listens on this port.",
            "Allow the port in the firewall of the server and of its provider.",
        ],
        "name_interrupted" => &[
            "Diagnose the same destination from another node: if it works there, the path is the cause.",
            "Check the server name the server is set up for.",
        ],
        "packet_size" | "vpn_no_traffic" => &[
            "Check that the server itself reaches the internet and resolves names.",
            "Lower the MTU of the tunnel, or allow ICMP \"packet too big\" on the way.",
        ],
        "resolver_here" => &[
            "Check /etc/resolv.conf and the resolver it names.",
            "Use another resolver on the source server.",
        ],
        "one_family" => &["Check the address record and the route of the failing IP version."],
        "vpn_server_name" => &[
            "Check the domain's records and its registration.",
            "Refresh the subscription; the server may have a new name.",
        ],
        "vpn_server_down" | "vpn_server_shared" => &[
            "Check with the provider that the VPN server runs.",
            "Check the VPN service and the firewall on it.",
        ],
        "vpn_port_closed" => &[
            "Start the VPN service on the server.",
            "Check that its port is still the one in this configuration.",
        ],
        "vpn_tls" => &[
            "Check the certificate and the server name on the VPN server.",
            "Refresh the subscription; these settings may have changed.",
        ],
        "vpn_auth" | "vpn_handshake" => &[
            "Check in the panel that this user exists and is active.",
            "Refresh the subscription to get the current settings.",
        ],
        "vpn_transport" => &[
            "Compare the WebSocket path of the server with this configuration.",
            "Check the reverse proxy or CDN in front of the VPN service.",
        ],
        "vpn_slow" => &[
            "Check the load and the traffic of the VPN server.",
            "Compare with the other configurations at the same time.",
        ],
        "vpn_expired" | "vpn_quota" => {
            &["Renew the subscription in the panel or with its provider."]
        }
        "vpn_all_down" => &["Check this server's internet connection and firewall."],
        "node_stopped" => &["Start the service on the node: sudo systemctl start ivm"],
        "node_memory" => &[
            "Look for killed processes in the kernel log of the node.",
            "Give the node more memory or swap, or stop what uses it.",
        ],
        "node_disk" => &["Free space on the node, then restart its services."],
        "node_network" | "node_unreachable" => &[
            "Check the server in the console of its provider.",
            "Look for a provider notice about its network.",
        ],
        "nodes_all_silent" => &[
            "Check that the port of this server's web address is open.",
            "Check this server's own network connection.",
        ],
        "node_silent" => &[
            "Check the node server with its provider or over SSH.",
            "Check the service on it: systemctl status ivm",
            "Check that it still reaches this server's address and port.",
        ],
        "node_service" => &[
            "Check the service on the node: systemctl status ivm",
            "Check that the node still reaches this server's address and port.",
        ],
        "panel_unreachable" => &[
            "Check that the panel service runs on its server.",
            "Allow this server's address in the panel's firewall.",
        ],
        "panel_login" => &["Enter the current login under VPN Panels."],
        "panel_certificate" => {
            &["Renew the panel's certificate, or add its private CA under VPN Panels."]
        }
        "panel_busy" => &["Lengthen the refresh interval of this panel."],
        "panel_answer" => &[
            "Check the panel address and its base path under VPN Panels.",
            "Check whether the panel was updated.",
        ],
        "panel_node" => &[
            "Check that the node server and its VPN service run.",
            "Check the port between the panel and the node.",
        ],
        "panel_nodes" => &["Check the panel server and its network first."],
        "node_traffic_low" => &[
            "Compare with the number of online users.",
            "Check the traffic allowance of the server at its provider.",
        ],
        "feed_refused" => &["Copy the current link from the panel or provider."],
        "feed_unreachable" => &[
            "Open the link from another place.",
            "Check the DNS and outgoing HTTPS of this server.",
        ],
        "feed_content" => &["Check that the link is a subscription, not a web page."],
        "own_certificate" => &["Renew it: sudo ivm tls renew"],
        "queue_stuck" => &["Send a test message from the Telegram page."],
        "clock" => &["Switch on time synchronization on the node: sudo timedatectl set-ntp true"],
        "service_crash" => &[
            "Read the end of the previous run in the service log of the node.",
            "Check the kernel log for a process killed for lack of memory.",
        ],
        "not_expected_protocol" => &[
            "Check that the port belongs to the expected service.",
            "A captive portal or proxy may answer instead.",
        ],
        "app_error" => &[
            "Open the address and compare the answer with what the monitor expects.",
            "Check the application log.",
        ],
        "app_slow" => &[
            "Check the load and log of the application.",
            "Raise the timeout only if slow answers are normal.",
        ],
        "loss_shared" | "delay_shared" => &[
            "Check the source server's bandwidth, load and interface errors.",
            "Look for a backup, update or transfer that fills the link.",
        ],
        _ => &["Repeat the check and compare with another source."],
    })
}

fn src_name(s: &Option<String>) -> String {
    s.clone().unwrap_or_else(|| "this server".into())
}

/// Explain the newest result of a monitor.
pub fn explain(
    c: &Connection,
    t: &Target,
    family: &str,
    now: i64,
) -> Result<Option<Explanation>, TargetError> {
    let row = c
        .query_row(
            "SELECT outcome, stage, reason, detail, facts, sent, received, ts_ms FROM check_results
             WHERE target_id = ?1 AND family = ?2 AND ts_ms >= ?3 ORDER BY slot_start_ms DESC LIMIT 1",
            params![t.id, family, crate::targets::measured_from(c, t.id)?],
            |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, Option<String>>(2)?.unwrap_or_default(),
                    r.get::<_, Option<String>>(3)?,
                    r.get::<_, Option<String>>(4)?,
                    r.get::<_, Option<i64>>(5)?,
                    r.get::<_, Option<i64>>(6)?,
                    r.get::<_, i64>(7)?,
                ))
            },
        )
        .optional()?;
    let Some((outcome, stage, reason, detail, facts, sent, received, _)) = row else {
        return Ok(None);
    };
    let facts: serde_json::Value = facts
        .and_then(|f| serde_json::from_str(&f).ok())
        .unwrap_or_default();
    let fact = |k: &str| facts.get(k).and_then(serde_json::Value::as_f64);
    let mut e = Explanation {
        component: t.name.clone(),
        layers: layers(t.protocol, &t.host, &outcome, &stage, &reason),
        ..Default::default()
    };
    if outcome == "unknown" {
        set(&mut e, "unknown", Confidence::Low);
        e.likely_cause =
            "The check could not be made, so nothing is known about the destination.".into();
        e.evidence
            .push(format!("{stage}: {}", reason.replace('_', " ")));
        return Ok(Some(e));
    }
    if outcome == "failed" {
        let tcp = fact("tcp_answers").map(|x| x > 0.0);
        let (code, conf) = why(&stage, &reason, tcp);
        set(&mut e, code, conf);
        e.evidence.push(match &detail {
            Some(d) => format!("Failed at {stage}: {} ({d})", reason.replace('_', " ")),
            None => format!("Failed at {stage}: {}", reason.replace('_', " ")),
        });
        if let Some(ok) = tcp {
            e.evidence.push(if ok {
                "TCP on the same port is accepted".into()
            } else {
                "TCP on the same port is not accepted either".into()
            });
        }
    } else {
        set(&mut e, "unknown", Confidence::Low);
    }
    let lossy = sent.unwrap_or(0) >= 5 && received.unwrap_or(0) * 10 <= sent.unwrap_or(0) * 9;
    if lossy && outcome == "ok" {
        e.evidence.push(format!(
            "{} of {} packets answered in the newest check",
            received.unwrap_or(0),
            sent.unwrap_or(0)
        ));
    }
    compare(c, t, family, outcome == "failed", &mut e, now)?;
    e.steps = steps(&e.cause);
    e.commands = commands(t, family);
    Ok(Some(e))
}

/// Add what other monitors measured at the same time: it tells a broken
/// destination from a broken path and a broken source.
pub fn compare(
    c: &Connection,
    t: &Target,
    family: &str,
    failed: bool,
    e: &mut Explanation,
    now: i64,
) -> Result<(), TargetError> {
    let all = latest(c, now)?;
    // The same destination and service seen by others.
    let twin = |l: &&Latest| {
        l.id != t.id
            && l.host == t.host
            && l.family == family
            && l.protocol == t.protocol.as_str()
            && l.port == t.port.map(i64::from)
            && l.agent != t.agent_id
    };
    let (up, down): (Vec<_>, Vec<_>) = all.iter().filter(twin).partition(|l| l.ok);
    let list = |v: &[&Latest]| {
        let mut n: Vec<String> = v.iter().map(|l| src_name(&l.source)).collect();
        n.sort();
        n.dedup();
        n.truncate(4);
        n.join(", ")
    };
    // A failure in the network could be anywhere; one in the application
    // is already located.
    let network = matches!(
        e.cause.as_str(),
        "no_packets" | "no_route" | "connection_cut" | "tls_silent" | "quic_blocked" | "app_slow"
    );
    if failed {
        if !up.is_empty() {
            e.evidence
                .push(format!("Reachable at the same time from {}", list(&up)));
        }
        if !down.is_empty() {
            e.evidence
                .push(format!("Also failing from {}", list(&down)));
        }
        if network && !up.is_empty() && down.is_empty() {
            set(e, "path_from_source", Confidence::Medium);
        } else if network && up.is_empty() && !down.is_empty() {
            set(
                e,
                "destination_down",
                if down.len() > 1 {
                    Confidence::High
                } else {
                    Confidence::Medium
                },
            );
        }
        if up.is_empty() && down.is_empty() {
            e.missing.push("The same check from a second source".into());
        }
    }
    // Other destinations of the same source.
    let s = spread_of(&all, t.agent_id, |l| !l.ok);
    if failed && s.hosts > 1 {
        e.evidence.push(format!(
            "{} of {} destinations of this source fail",
            s.failing, s.hosts
        ));
        if s.shared() && (network || e.cause == "path_from_source" || e.cause == "name_resolution")
        {
            set(
                e,
                "source_network",
                if s.failing == s.hosts {
                    Confidence::High
                } else {
                    Confidence::Medium
                },
            );
        }
    } else if failed {
        e.missing
            .push("Another destination measured from this source".into());
    }
    // The other address family.
    if let Some(o) = all.iter().find(|l| l.id == t.id && l.family != family) {
        let fam = |f: &str| if f == "v4" { "IPv4" } else { "IPv6" };
        if failed && o.ok {
            e.evidence.push(format!(
                "{} works, only {} fails",
                fam(&o.family),
                fam(family)
            ));
            if network || e.cause == "path_from_source" {
                set(e, "one_family", Confidence::High);
            }
        }
    }
    e.alternatives.extend(match e.cause.as_str() {
        "no_packets" | "path_from_source" => v(&[
            "A firewall drops this kind of packet although the server runs",
            "The destination limits or refuses requests from this source",
        ]),
        "destination_down" => v(&["A network that all sources share"]),
        "source_network" => v(&["A resolver or upstream network that all these destinations need"]),
        "tls_silent" | "connection_cut" => v(&[
            "An overloaded service",
            "A device on the path that interferes with this protocol or name",
            "A packet size problem on the path",
        ]),
        "certificate_untrusted" => v(&["A proxy on the path that replaces the certificate"]),
        "quic_blocked" => v(&["The server offers no QUIC on this port"]),
        "app_slow" => v(&["Packet loss on the path"]),
        _ => Vec::new(),
    });
    Ok(())
}

/// Explain a persistent quality problem of a reachable destination.
/// `delay`: latency or jitter; otherwise loss.
pub fn explain_quality(
    c: &Connection,
    t: &Target,
    family: &str,
    delay: bool,
    slower: &[i64],
    now: i64,
) -> Result<Explanation, TargetError> {
    let all = latest(c, now)?;
    let s = if delay {
        spread_of(&all, t.agent_id, |l| slower.contains(&l.id))
    } else {
        spread_of(&all, t.agent_id, |l| l.lossy || !l.ok)
    };
    let mut e = Explanation {
        component: t.name.clone(),
        layers: layers(t.protocol, &t.host, "ok", "", ""),
        ..Default::default()
    };
    let shared = s.hosts >= 2 && s.failing >= 2 && s.failing * 2 >= s.hosts;
    set(
        &mut e,
        match (delay, shared) {
            (true, true) => "delay_shared",
            (true, false) => "delay_single",
            (false, true) => "loss_shared",
            (false, false) => "loss_single",
        },
        if s.hosts < SHARED_HOSTS {
            Confidence::Low
        } else {
            Confidence::Medium
        },
    );
    if s.hosts > 1 {
        e.evidence.push(format!(
            "{} of {} destinations of this source are affected",
            s.failing.max(1),
            s.hosts
        ));
    } else {
        e.missing
            .push("Another destination measured from this source".into());
    }
    if !delay && t.protocol == Protocol::Icmp {
        e.alternatives
            .push("The destination limits ping answers while its services are fine".into());
    }
    e.alternatives
        .push("Congestion at busy hours; compare the time of day in the history".into());
    e.missing
        .push("The path itself; Diagnose measures it while the problem lasts".into());
    e.steps = steps(&e.cause);
    e.commands = commands(t, family);
    Ok(e)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::UnixMillis;
    use crate::storage::{Db, OpenMode};

    const T: i64 = 1_700_000_000_000;

    fn db() -> (tempfile::TempDir, Db) {
        let d = tempfile::tempdir().unwrap();
        let db = Db::open(&d.path().join("a.db"), OpenMode::ReadWriteMigrate).unwrap();
        db.connection()
            .execute_batch(
                "INSERT INTO agents(id, name, token_hash, hostname, version, created_ms, last_seen_ms) VALUES (1,'Edge A',x'01','h','1.0.7',1,1),(2,'Edge B',x'02','h','1.0.7',1,1);",
            )
            .unwrap();
        (d, db)
    }

    fn add(
        db: &mut Db,
        name: &str,
        proto: &str,
        host: &str,
        port: Option<u16>,
        agent: Option<i64>,
        r: (&str, &str, Option<&str>),
    ) -> i64 {
        let t: crate::targets::NewTarget = serde_json::from_value(serde_json::json!({
            "name": name, "group": "custom", "protocol": proto, "host": host, "port": port,
            "families": "v4", "interval_s": 60, "timeout_ms": 5000, "approved": true, "agent_id": agent
        }))
        .unwrap();
        let id = crate::targets::add(db.connection_mut(), &t, UnixMillis(0)).unwrap();
        db.connection()
            .execute(
                "INSERT INTO check_results(target_id, family, slot_start_ms, ts_ms, outcome, stage, reason) VALUES (?1,'v4',?2,?2,?3,?4,?5)",
                params![id, T, r.0, r.1, r.2],
            )
            .unwrap();
        id
    }

    fn of(db: &Db, id: i64) -> Explanation {
        let t = crate::targets::list(db.connection())
            .unwrap()
            .into_iter()
            .find(|t| t.id == id)
            .unwrap();
        explain(db.connection(), &t, "v4", T + 1000)
            .unwrap()
            .unwrap()
    }

    #[test]
    fn names_the_layer_and_compares_sources() {
        let (_d, mut db) = db();
        let fail = ("failed", "connect", Some("timeout"));
        let ok = ("ok", "response", None);
        let a = add(
            &mut db,
            "Site",
            "https",
            "site.example",
            Some(443),
            None,
            fail,
        );
        let e = of(&db, a);
        assert_eq!(e.cause, "no_packets");
        let l: Vec<_> = e.layers.iter().map(|l| l.state.as_str()).collect();
        assert_eq!(
            l,
            ["ok", "failed", "not_reached", "not_reached", "not_reached"]
        );
        assert!(
            !e.missing.is_empty(),
            "one source and one destination prove little"
        );

        // Another source still reaches it: the path, not the destination.
        let b = add(
            &mut db,
            "Site",
            "https",
            "site.example",
            Some(443),
            Some(1),
            ok,
        );
        assert_eq!(of(&db, a).cause, "path_from_source");
        // Now both fail: the destination.
        db.connection().execute("UPDATE check_results SET outcome='failed', stage='connect', reason='timeout' WHERE target_id = ?1", [b]).unwrap();
        assert_eq!(of(&db, a).cause, "destination_down");
        // Everything from this server fails: the server's own connection.
        for h in ["one.example", "two.example"] {
            add(&mut db, h, "tcp", h, Some(443), None, fail);
        }
        let e = of(&db, a);
        assert_eq!(
            (e.cause.as_str(), e.confidence),
            ("source_network", Some(Confidence::High))
        );
        // An application error stays what it is.
        let x = add(
            &mut db,
            "App",
            "https",
            "app.example",
            Some(443),
            Some(2),
            ("failed", "response", Some("unexpected_status")),
        );
        assert_eq!(of(&db, x).cause, "app_error");
    }

    #[test]
    fn every_failure_has_wording_and_safe_commands() {
        for (s, r) in [
            ("connect", "refused"),
            ("tls", "cert_expired"),
            ("quic", "quic_no_answer"),
            ("query", "servfail"),
            ("response", "unexpected_status"),
            ("resolve", "dns_failure"),
            ("icmp", "no_replies"),
        ] {
            let (code, _) = why(s, r, Some(true));
            assert!(
                cause_text(code, false).is_some() && cause_text(code, true).is_some(),
                "{code}"
            );
            assert_ne!(code, "unknown", "{s}/{r}");
            assert!(!steps(code).is_empty());
        }
        let (_d, mut db) = db();
        let id = add(
            &mut db,
            "x",
            "dns",
            "a.example@192.0.2.53",
            None,
            None,
            ("ok", "query", None),
        );
        let mut t = crate::targets::list(db.connection())
            .unwrap()
            .into_iter()
            .find(|t| t.id == id)
            .unwrap();
        assert_eq!(commands(&t, "v4")[0], "dig @192.0.2.53 a.example");
        t.host = "a.example;reboot".into();
        assert!(commands(&t, "v4").is_empty());
        assert!(!plain("-oProxyCommand=x"));
    }
}
