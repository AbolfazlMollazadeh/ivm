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
        "redirected",
        "The server sends visitors to another address, which this monitor does not follow.",
        "سرور به آدرس دیگری هدایت می‌کند که این مانیتور دنبال نمی‌کند.",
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

fn set(e: &mut Explanation, code: &str, c: Confidence) {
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
fn used(t: &Target) -> Vec<usize> {
    use Protocol::*;
    let name = t.protocol != Dns && t.host.parse::<std::net::IpAddr>().is_err();
    let rest: &[usize] = match t.protocol {
        Icmp => &[1],
        Tcp if t.options.send.is_none() && t.expect.is_none() => &[1, 2],
        Tcp | Http | Ssh => &[1, 2, 4],
        Udp | Dns | Ntp | Stun => &[1, 4],
        Tls | Quic => &[1, 2, 3],
        Websocket if t.options.plain == Some(true) => &[1, 2, 4],
        Https | Http2 | Http3 | Websocket | Doh | Dot | Doq => &[1, 2, 3, 4],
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
        ("ping", "no_replies") => 1,
        _ => 4,
    }
}

fn layers(t: &Target, outcome: &str, stage: &str, reason: &str) -> Vec<Layer> {
    let bad = (outcome == "failed").then(|| failed_layer(stage, reason));
    used(t)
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
fn plain(s: &str) -> bool {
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
    let curl = |scheme: &str, more: &str| {
        format!(
            "curl -{f} -sS -o /dev/null {more}-w '%{{http_code}} %{{http_version}} %{{time_total}}s\\n' --max-time 10 {scheme}://{url_host}:{port}/"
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
        Http => out.extend([tcp(), curl("http", "")]),
        Websocket if t.options.plain == Some(true) => out.extend([tcp(), curl("http", "")]),
        Https | Websocket | Doh => out.extend([tls(), curl("https", "")]),
        Http2 => out.extend([tls(), curl("https", "--http2 ")]),
        Tls | Dot => out.extend([tcp(), tls()]),
        // The usual curl has no HTTP/3, so only the TCP side is offered.
        Quic | Http3 | Doq => out.push(tcp()),
        Ntp => out = vec!["timedatectl status".into()],
        Ssh => out.extend([tcp(), format!("ssh-keyscan -{f} -p {port} -T 5 {host}")]),
        Stun => {}
    }
    out
}

fn why(stage: &str, reason: &str, tcp_answers: Option<bool>) -> (&'static str, Confidence) {
    use Confidence::*;
    match (stage, reason) {
        ("resolve", _) => ("name_resolution", High),
        (_, "nxdomain") => ("name_missing", High),
        (
            _,
            "servfail"
            | "refused_query"
            | "rcode_error"
            | "no_response"
            | "doq_error"
            | "tcp_fallback_failed",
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
        (
            _,
            "not_tls" | "not_ssh" | "malformed_response" | "not_a_dns_answer" | "upgrade_invalid"
            | "upgrade_refused" | "ssh_version",
        ) => ("not_expected_protocol", High),
        (_, "http2_not_negotiated" | "alpn_not_negotiated" | "alpn_rejected" | "tls_version") => {
            ("protocol_version", High)
        }
        (_, "tls_timeout") => ("tls_silent", Medium),
        (_, "reset" | "closed_early" | "disconnected" | "quic_closed" | "write_failed") => {
            ("connection_cut", Medium)
        }
        ("tls" | "quic", _) => ("tls_refused", Medium),
        (_, "redirect_elsewhere" | "redirect_to_plain_http" | "too_many_redirects") => {
            ("redirected", High)
        }
        (_, "timeout" | "no_banner" | "body_incomplete" | "no_pong") => ("app_slow", Medium),
        (
            _,
            "unexpected_status" | "marker_missing" | "unexpected_reply" | "http3_error"
            | "ntp_refused" | "ntp_unsynchronized" | "stun_error" | "no_mapped_address"
            | "no_key_exchange",
        ) => ("app_error", High),
        _ => ("unknown", Low),
    }
}

/// Steps that follow from a cause.
fn steps(code: &str) -> Vec<String> {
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
            "Run a route trace from the source to see where answers stop or slow down.",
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
        "not_expected_protocol" => &[
            "Check that the port belongs to the expected service.",
            "A captive portal or proxy may answer instead.",
        ],
        "app_error" | "redirected" => &[
            "Open the address and compare the answer with what the monitor expects.",
            "Check the application log.",
        ],
        "app_slow" => &[
            "Check the load and log of the application.",
            "Raise the timeout only if slow answers are normal.",
        ],
        "loss_shared" | "delay_shared" => &[
            "Check the source server's bandwidth, load and interface errors.",
            "Measure latency under load from this source.",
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
    let all = latest(c, now)?;
    let mut e = Explanation {
        component: t.name.clone(),
        layers: layers(t, &outcome, &stage, &reason),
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
    if outcome == "failed" {
        if !up.is_empty() {
            e.evidence
                .push(format!("Reachable at the same time from {}", list(&up)));
        }
        if !down.is_empty() {
            e.evidence
                .push(format!("Also failing from {}", list(&down)));
        }
        if network && !up.is_empty() && down.is_empty() {
            set(&mut e, "path_from_source", Confidence::Medium);
        } else if network && up.is_empty() && !down.is_empty() {
            set(
                &mut e,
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
    if outcome == "failed" && s.hosts > 1 {
        e.evidence.push(format!(
            "{} of {} destinations of this source fail",
            s.failing, s.hosts
        ));
        if s.shared() && (network || e.cause == "path_from_source" || e.cause == "name_resolution")
        {
            set(
                &mut e,
                "source_network",
                if s.failing == s.hosts {
                    Confidence::High
                } else {
                    Confidence::Medium
                },
            );
        }
    } else if outcome == "failed" {
        e.missing
            .push("Another destination measured from this source".into());
    }
    // The other address family.
    if let Some(o) = all.iter().find(|l| l.id == t.id && l.family != family) {
        let fam = |f: &str| if f == "v4" { "IPv4" } else { "IPv6" };
        if outcome == "failed" && o.ok {
            e.evidence.push(format!(
                "{} works, only {} fails",
                fam(&o.family),
                fam(family)
            ));
            e.alternatives.push(format!(
                "The {} address or route of the destination is wrong",
                fam(family)
            ));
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
    e.steps = steps(&e.cause);
    e.commands = commands(t, family);
    Ok(Some(e))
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
        layers: layers(t, "ok", "", ""),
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
        .push("A route trace taken while the problem lasts".into());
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
            ("upgrade", "upgrade_refused"),
            ("response", "no_banner"),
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
