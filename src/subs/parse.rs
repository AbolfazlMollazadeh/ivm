//! Subscription feed and share-URI parsing (V01, V02).
//!
//! Downloaded material is untrusted data: it is never executed, and every
//! decode is bounded (size, record count, field length). Parsing a URI only
//! proves that parsing succeeded; whether IVM can test a variant is decided
//! separately and reported explicitly.

use std::collections::BTreeMap;

use base64::Engine as _;
use serde::{Deserialize, Serialize};

pub const MAX_FEED_BYTES: usize = 2 * 1024 * 1024;
pub const MAX_DECODED_BYTES: usize = 4 * 1024 * 1024;
pub const MAX_RECORDS: usize = 2000;
pub const MAX_FIELD: usize = 2048;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, PartialOrd, Ord)]
#[serde(rename_all = "lowercase")]
pub enum Family {
    Vless,
    Vmess,
    Trojan,
    Shadowsocks,
    Hysteria2,
    Tuic,
    Wireguard,
    Socks5,
    Http,
}

impl Family {
    pub const ALL: [Family; 9] = [
        Self::Vless,
        Self::Vmess,
        Self::Trojan,
        Self::Shadowsocks,
        Self::Hysteria2,
        Self::Tuic,
        Self::Wireguard,
        Self::Socks5,
        Self::Http,
    ];
    pub fn id(self) -> &'static str {
        match self {
            Self::Vless => "F01",
            Self::Vmess => "F02",
            Self::Trojan => "F03",
            Self::Shadowsocks => "F04",
            Self::Hysteria2 => "F05",
            Self::Tuic => "F06",
            Self::Wireguard => "F07",
            Self::Socks5 => "F08",
            Self::Http => "F09",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Vless => "VLESS",
            Self::Vmess => "VMess",
            Self::Trojan => "Trojan",
            Self::Shadowsocks => "Shadowsocks",
            Self::Hysteria2 => "Hysteria2",
            Self::Tuic => "TUIC",
            Self::Wireguard => "WireGuard",
            Self::Socks5 => "SOCKS5",
            Self::Http => "HTTP(S) proxy",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Transport {
    Tcp,
    Ws {
        path: String,
        host: Option<String>,
    },
    Quic,
    Udp,
    /// Parsed but not supported by IVM's test engine (grpc, h2, xhttp…).
    Other {
        name: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Security {
    None,
    Tls {
        sni: Option<String>,
        alpn: Vec<String>,
        /// The configuration itself disables certificate verification. IVM
        /// reports this on every result and never turns it on by itself.
        insecure: bool,
    },
    Reality {
        sni: String,
        public_key: String,
        short_id: String,
    },
}

/// One configuration from a feed. Secret fields are kept only inside the
/// sealed store; views use [`ProxyConfig::label`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProxyConfig {
    pub family: Family,
    pub server: String,
    pub port: u16,
    /// UUID, password, pre-shared or private key, depending on the family.
    pub secret: String,
    /// User name (SOCKS/HTTP), TUIC UUID.
    pub user: Option<String>,
    /// Shadowsocks cipher, VMess security.
    pub method: Option<String>,
    pub transport: Transport,
    pub security: Security,
    /// VLESS flow (e.g. xtls-rprx-vision).
    pub flow: Option<String>,
    /// Family-specific options (WireGuard peer key and address, Hysteria2
    /// obfuscation…), kept verbatim for the engine and for explicit
    /// "unsupported option" results.
    pub extra: BTreeMap<String, String>,
}

impl ProxyConfig {
    /// Opaque local identity: stable across refreshes, reveals nothing.
    pub fn identity(&self) -> String {
        use sha2::Digest;
        let canon = serde_json::to_vec(self).unwrap_or_default();
        let h = sha2::Sha256::digest(&canon);
        h[..8].iter().map(|b| format!("{b:02x}")).collect()
    }
    /// Anonymized label for views, logs and alerts.
    pub fn label(&self) -> String {
        format!("{} #{}", self.family.label(), &self.identity()[..6])
    }
    pub fn transport_name(&self) -> String {
        let t = match &self.transport {
            Transport::Tcp => "tcp".to_string(),
            Transport::Ws { .. } => "ws".into(),
            Transport::Quic => "quic".into(),
            Transport::Udp => "udp".into(),
            Transport::Other { name } => name.clone(),
        };
        let s = match &self.security {
            Security::None => "",
            Security::Tls { .. } => "+tls",
            Security::Reality { .. } => "+reality",
        };
        format!("{t}{s}")
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ParseIssue {
    pub line: usize,
    pub reason: String,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct Parsed {
    pub configs: Vec<ProxyConfig>,
    /// Display name of each configuration (its share-link remark), in the
    /// same order as `configs`. Not part of the identity.
    pub names: Vec<Option<String>>,
    pub issues: Vec<ParseIssue>,
    pub duplicates: usize,
    pub format: &'static str,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum FeedError {
    #[error("the feed is larger than {MAX_FEED_BYTES} bytes")]
    TooLarge,
    #[error("unsupported feed format: {0}")]
    UnsupportedFormat(&'static str),
    #[error("the feed is empty or contains no recognizable configuration")]
    Empty,
    #[error("the feed has more than {MAX_RECORDS} records")]
    TooManyRecords,
}

fn b64(s: &str) -> Option<Vec<u8>> {
    let t: String = s.chars().filter(|c| !c.is_whitespace()).collect();
    let t = t.trim_end_matches('=');
    let engines = [
        base64::engine::general_purpose::STANDARD_NO_PAD,
        base64::engine::general_purpose::URL_SAFE_NO_PAD,
    ];
    engines.iter().find_map(|e| e.decode(t).ok())
}

/// Parse a whole feed body: plain URI lines or a base64 block of them.
pub fn parse_feed(body: &[u8]) -> Result<Parsed, FeedError> {
    if body.len() > MAX_FEED_BYTES {
        return Err(FeedError::TooLarge);
    }
    let text = String::from_utf8_lossy(body);
    let trimmed = text.trim_start_matches('\u{feff}').trim();
    if trimmed.is_empty() {
        return Err(FeedError::Empty);
    }
    if let Some(conv) = super::formats::convert(trimmed) {
        let conv = conv.map_err(FeedError::UnsupportedFormat)?;
        return finish(
            conv.format,
            conv.records
                .into_iter()
                .enumerate()
                .map(|(i, r)| (i + 1, r)),
        );
    }
    let (lines, format) = if trimmed.contains("://") {
        (trimmed.to_string(), "plain")
    } else {
        match b64(trimmed) {
            Some(d) if d.len() <= MAX_DECODED_BYTES => {
                (String::from_utf8_lossy(&d).into_owned(), "base64")
            }
            Some(_) => return Err(FeedError::TooLarge),
            None => return Err(FeedError::Empty),
        }
    };
    let records = lines
        .lines()
        .enumerate()
        .map(|(i, l)| (i + 1, l.trim()))
        .filter(|(_, l)| !(l.is_empty() || l.starts_with('#') || l.starts_with("//")))
        .map(|(i, l)| (i, Ok(l.to_string())));
    finish(format, records)
}

/// Validate records (share URIs, or reasons they could not be expressed)
/// with the one strict parser, dropping duplicates.
fn finish(
    format: &'static str,
    records: impl Iterator<Item = (usize, Result<String, String>)>,
) -> Result<Parsed, FeedError> {
    let mut out = Parsed {
        format,
        ..Parsed::default()
    };
    let mut seen = std::collections::HashSet::new();
    for (n, (line, rec)) in records.enumerate() {
        if n >= MAX_RECORDS {
            return Err(FeedError::TooManyRecords);
        }
        let name = rec.as_ref().ok().and_then(|u| share_name(u));
        match rec.and_then(|u| parse_uri(&u)) {
            Ok(c) => {
                if seen.insert(c.identity()) {
                    out.configs.push(c);
                    out.names.push(name);
                } else {
                    out.duplicates += 1;
                }
            }
            Err(reason) => out.issues.push(ParseIssue { line, reason }),
        }
    }
    if out.configs.is_empty() {
        return Err(FeedError::Empty);
    }
    Ok(out)
}

/// Percent-decoding; refuses malformed escapes and over-long values.
fn pct(s: &str) -> Result<String, String> {
    if s.len() > MAX_FIELD {
        return Err("field too long".into());
    }
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'%' => {
                let h = b
                    .get(i + 1..i + 3)
                    .and_then(|h| std::str::from_utf8(h).ok())
                    .and_then(|h| u8::from_str_radix(h, 16).ok())
                    .ok_or("malformed percent escape")?;
                out.push(h);
                i += 3;
            }
            c => {
                out.push(c);
                i += 1;
            }
        }
    }
    String::from_utf8(out).map_err(|_| "invalid UTF-8".into())
}

struct Uri {
    scheme: String,
    userinfo: Option<String>,
    host: String,
    port: Option<u16>,
    query: BTreeMap<String, String>,
}

/// scheme://[userinfo@]host[:port][/path][?query][#fragment]
fn split_uri(s: &str) -> Result<Uri, String> {
    if s.len() > MAX_FIELD * 4 {
        return Err("record too long".into());
    }
    let (scheme, rest) = s.split_once("://").ok_or("not a URI")?;
    let rest = rest.split('#').next().unwrap_or("");
    let (before_q, query) = match rest.split_once('?') {
        Some((a, q)) => (a, q),
        None => (rest, ""),
    };
    let authority = before_q.split('/').next().unwrap_or("");
    let (userinfo, hostport) = match authority.rsplit_once('@') {
        Some((u, h)) => (Some(u.to_string()), h),
        None => (None, authority),
    };
    let (host, port) = if let Some(v6) = hostport.strip_prefix('[') {
        let end = v6.find(']').ok_or("unclosed IPv6 bracket")?;
        let p = v6[end + 1..].strip_prefix(':');
        (v6[..end].to_string(), p)
    } else {
        match hostport.rsplit_once(':') {
            Some((h, p)) => (h.to_string(), Some(p)),
            None => (hostport.to_string(), None),
        }
    };
    let port = match port {
        Some(p) if p.contains(',') || p.contains('-') => {
            return Err("port ranges (port hopping) are not supported".into());
        }
        Some(p) => Some(
            p.parse::<u16>()
                .ok()
                .filter(|p| *p != 0)
                .ok_or("invalid port")?,
        ),
        None => None,
    };
    let mut q = BTreeMap::new();
    for kv in query.split('&').filter(|x| !x.is_empty()) {
        let (k, v) = kv.split_once('=').unwrap_or((kv, ""));
        q.insert(pct(k)?.to_ascii_lowercase(), pct(&v.replace('+', "%20"))?);
    }
    let host = pct(&host)?;
    if host.is_empty()
        || !(host.parse::<std::net::IpAddr>().is_ok()
            || host
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '.' || c == '_'))
    {
        return Err("invalid server address".into());
    }
    Ok(Uri {
        scheme: scheme.to_ascii_lowercase(),
        userinfo,
        host,
        port,
        query: q,
    })
}

fn tls_from(q: &BTreeMap<String, String>, default_tls: bool) -> Result<Security, String> {
    let sec = q.get("security").map(String::as_str);
    let insecure = [
        "allowinsecure",
        "insecure",
        "allow_insecure",
        "skip-cert-verify",
    ]
    .iter()
    .any(|k| {
        q.get(*k)
            .is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("true"))
    });
    let alpn = q
        .get("alpn")
        .map(|a| {
            a.split(',')
                .map(|x| x.trim().to_string())
                .filter(|x| !x.is_empty())
                .collect()
        })
        .unwrap_or_default();
    let sni = q
        .get("sni")
        .or_else(|| q.get("peer"))
        .filter(|s| !s.is_empty())
        .cloned();
    Ok(match sec {
        Some("reality") => Security::Reality {
            sni: sni.ok_or("REALITY requires sni")?,
            public_key: q.get("pbk").cloned().ok_or("REALITY requires pbk")?,
            short_id: q.get("sid").cloned().unwrap_or_default(),
        },
        Some("tls") => Security::Tls {
            sni,
            alpn,
            insecure,
        },
        Some("none") | Some("") => Security::None,
        None if default_tls => Security::Tls {
            sni,
            alpn,
            insecure,
        },
        None => Security::None,
        Some(other) => return Err(format!("unknown security {other:?}")),
    })
}

fn transport_from(q: &BTreeMap<String, String>) -> Transport {
    match q.get("type").map(String::as_str).unwrap_or("tcp") {
        "tcp" | "" | "raw" => Transport::Tcp,
        "ws" => Transport::Ws {
            path: q.get("path").cloned().unwrap_or_else(|| "/".into()),
            host: q.get("host").filter(|h| !h.is_empty()).cloned(),
        },
        other => Transport::Other { name: other.into() },
    }
}

fn need_port(u: &Uri) -> Result<u16, String> {
    u.port.ok_or_else(|| "missing port".into())
}

fn base(family: Family, u: &Uri, secret: String) -> Result<ProxyConfig, String> {
    if secret.is_empty() {
        return Err("missing credential".into());
    }
    if secret.len() > MAX_FIELD {
        return Err("credential too long".into());
    }
    Ok(ProxyConfig {
        family,
        server: u.host.to_ascii_lowercase(),
        port: need_port(u)?,
        secret,
        user: None,
        method: None,
        transport: Transport::Tcp,
        security: Security::None,
        flow: None,
        extra: BTreeMap::new(),
    })
}

fn is_uuid(s: &str) -> bool {
    s.len() == 36
        && s.chars().enumerate().all(|(i, c)| {
            if [8, 13, 18, 23].contains(&i) {
                c == '-'
            } else {
                c.is_ascii_hexdigit()
            }
        })
}

/// The remark of a share link (`#name`, or VMess `ps`), cleaned for
/// display: printable, single line, at most 60 characters.
pub fn share_name(uri: &str) -> Option<String> {
    let raw = if uri
        .get(..8)
        .is_some_and(|p| p.eq_ignore_ascii_case("vmess://"))
    {
        let body = uri[8..].split('#').next().unwrap_or("");
        let v: serde_json::Value = serde_json::from_slice(&b64(body)?).ok()?;
        v.get("ps")?.as_str()?.to_string()
    } else {
        let frag = uri.split_once('#')?.1;
        pct(frag).unwrap_or_else(|_| frag.to_string())
    };
    let clean: String = raw
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .filter(|c| !matches!(c, '<' | '>' | '`'))
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let clean: String = clean.chars().take(60).collect();
    (!clean.is_empty()).then_some(clean)
}

/// ISO country code from the first flag emoji in a name, if any.
pub fn flag_country(name: &str) -> Option<String> {
    let ri: Vec<char> = name
        .chars()
        .skip_while(|c| !('\u{1F1E6}'..='\u{1F1FF}').contains(c))
        .take(2)
        .collect();
    if ri.len() == 2 && ri.iter().all(|c| ('\u{1F1E6}'..='\u{1F1FF}').contains(c)) {
        Some(
            ri.iter()
                .map(|c| char::from(b'A' + (*c as u32 - 0x1F1E6) as u8))
                .collect(),
        )
    } else {
        None
    }
}

/// Parse one share URI.
pub fn parse_uri(s: &str) -> Result<ProxyConfig, String> {
    let scheme = s.split("://").next().unwrap_or("").to_ascii_lowercase();
    match scheme.as_str() {
        "vmess" => return parse_vmess(s),
        "ss" => return parse_ss(s),
        _ => {}
    }
    let u = split_uri(s)?;
    let user = u.userinfo.as_deref().map(pct).transpose()?;
    match u.scheme.as_str() {
        "vless" => {
            let id = user.ok_or("missing UUID")?;
            if !is_uuid(&id) {
                return Err("VLESS id is not a UUID".into());
            }
            if let Some(e) = u
                .query
                .get("encryption")
                .filter(|e| !e.is_empty() && *e != "none")
            {
                return Err(format!("VLESS encryption {e:?} is not supported"));
            }
            let mut c = base(Family::Vless, &u, id)?;
            c.transport = transport_from(&u.query);
            c.security = tls_from(&u.query, false)?;
            c.flow = u.query.get("flow").filter(|f| !f.is_empty()).cloned();
            Ok(c)
        }
        "trojan" => {
            let mut c = base(Family::Trojan, &u, user.ok_or("missing password")?)?;
            c.transport = transport_from(&u.query);
            c.security = tls_from(&u.query, true)?;
            Ok(c)
        }
        "hysteria2" | "hy2" => {
            let mut c = base(Family::Hysteria2, &u, user.ok_or("missing auth")?)?;
            c.transport = Transport::Quic;
            c.security = tls_from(&u.query, true)?;
            for k in ["obfs", "obfs-password", "pinsha256"] {
                if let Some(v) = u.query.get(k) {
                    c.extra.insert(k.into(), v.clone());
                }
            }
            Ok(c)
        }
        "tuic" => {
            let ui = user.ok_or("missing uuid:password")?;
            let (id, pw) = ui.split_once(':').ok_or("TUIC needs uuid:password")?;
            if !is_uuid(id) {
                return Err("TUIC id is not a UUID".into());
            }
            let mut c = base(Family::Tuic, &u, pw.to_string())?;
            c.user = Some(id.to_string());
            c.transport = Transport::Quic;
            c.security = tls_from(&u.query, true)?;
            for k in ["congestion_control", "udp_relay_mode"] {
                if let Some(v) = u.query.get(k) {
                    c.extra.insert(k.into(), v.clone());
                }
            }
            Ok(c)
        }
        "wireguard" | "wg" => {
            let key = user.ok_or("missing private key")?;
            let mut c = base(Family::Wireguard, &u, key)?;
            c.transport = Transport::Udp;
            let pk = u
                .query
                .get("publickey")
                .or_else(|| u.query.get("peer_public_key"))
                .ok_or("missing peer public key")?;
            c.extra.insert("public_key".into(), pk.clone());
            for k in ["address", "presharedkey", "reserved", "mtu"] {
                if let Some(v) = u.query.get(k) {
                    c.extra.insert(k.into(), v.clone());
                }
            }
            if !c.extra.contains_key("address") {
                return Err("missing interface address".into());
            }
            Ok(c)
        }
        "socks" | "socks5" => {
            let mut c = base(Family::Socks5, &u, String::from("-"))?;
            if let Some(ui) = user {
                // v2rayN encodes "user:pass" in base64.
                let ui = if ui.contains(':') {
                    ui
                } else {
                    b64(&ui)
                        .and_then(|d| String::from_utf8(d).ok())
                        .ok_or("invalid SOCKS credentials")?
                };
                let (n, p) = ui.split_once(':').ok_or("invalid SOCKS credentials")?;
                c.user = Some(n.into());
                c.secret = p.into();
            }
            Ok(c)
        }
        "http" | "https" => {
            let mut c = base(Family::Http, &u, String::from("-"))?;
            if let Some(ui) = user {
                let (n, p) = ui.split_once(':').ok_or("invalid HTTP proxy credentials")?;
                c.user = Some(n.into());
                c.secret = p.into();
            }
            if u.scheme == "https" {
                c.security = Security::Tls {
                    sni: u.query.get("sni").cloned(),
                    alpn: vec![],
                    insecure: false,
                };
            }
            Ok(c)
        }
        other => Err(format!("unsupported scheme {other:?}")),
    }
}

fn parse_vmess(s: &str) -> Result<ProxyConfig, String> {
    let body = s.split_once("://").map(|x| x.1).unwrap_or("");
    let body = body.split('#').next().unwrap_or("");
    let raw = b64(body).ok_or("VMess link is not base64 JSON")?;
    if raw.len() > MAX_FIELD * 4 {
        return Err("record too long".into());
    }
    let v: serde_json::Value =
        serde_json::from_slice(&raw).map_err(|_| "VMess link is not JSON")?;
    let st = |k: &str| match v.get(k) {
        Some(serde_json::Value::String(s)) => s.clone(),
        Some(serde_json::Value::Number(n)) => n.to_string(),
        _ => String::new(),
    };
    let id = st("id");
    if !is_uuid(&id) {
        return Err("VMess id is not a UUID".into());
    }
    if !matches!(st("aid").as_str(), "" | "0") {
        return Err("legacy VMess (alterId > 0) is not supported; AEAD only".into());
    }
    let mut q = BTreeMap::new();
    q.insert("type".to_string(), st("net"));
    q.insert("path".to_string(), st("path"));
    q.insert("host".to_string(), st("host"));
    q.insert("sni".to_string(), st("sni"));
    q.insert("alpn".to_string(), st("alpn"));
    let tls = st("tls");
    q.insert(
        "security".to_string(),
        if tls == "tls" {
            "tls".into()
        } else {
            "none".into()
        },
    );
    let host = st("add");
    let u = Uri {
        scheme: "vmess".into(),
        userinfo: None,
        host: host.to_ascii_lowercase(),
        port: st("port").parse().ok().filter(|p| *p != 0),
        query: q.clone(),
    };
    if host.is_empty() {
        return Err("invalid server address".into());
    }
    let mut c = base(Family::Vmess, &u, id)?;
    c.transport = transport_from(&q);
    c.security = tls_from(&q, false)?;
    let scy = st("scy");
    c.method = Some(if scy.is_empty() || scy == "auto" {
        "auto".into()
    } else {
        scy
    });
    Ok(c)
}

fn parse_ss(s: &str) -> Result<ProxyConfig, String> {
    let body = s.split_once("://").map(|x| x.1).unwrap_or("");
    let body = body.split('#').next().unwrap_or("");
    let (main, query) = body.split_once('?').unwrap_or((body, ""));
    let main = main.trim_end_matches('/');
    if query.split('&').any(|kv| kv.starts_with("plugin=")) {
        return Err("Shadowsocks plugins are not supported".into());
    }
    // SIP002 (userinfo@host:port) or legacy base64(method:password@host:port).
    let full = if main.contains('@') {
        let (ui, hp) = main.rsplit_once('@').ok_or("invalid ss link")?;
        let ui = if ui.contains(':') {
            pct(ui)?
        } else {
            String::from_utf8(b64(ui).ok_or("invalid ss user info")?)
                .map_err(|_| "invalid UTF-8")?
        };
        format!("{ui}@{hp}")
    } else {
        String::from_utf8(b64(main).ok_or("invalid ss link")?).map_err(|_| "invalid UTF-8")?
    };
    let (ui, hp) = full.rsplit_once('@').ok_or("invalid ss link")?;
    let (method, password) = ui.split_once(':').ok_or("invalid ss user info")?;
    let u = split_uri(&format!("ss://{hp}"))?;
    let mut c = base(Family::Shadowsocks, &u, password.to_string())?;
    c.method = Some(method.to_ascii_lowercase());
    Ok(c)
}

#[cfg(test)]
mod tests {
    use super::*;
    const U: &str = "b831381d-6324-4d53-ad4f-8cda48b30811";

    #[test]
    fn all_nine_families_parse() {
        let vmess = base64::engine::general_purpose::STANDARD.encode(
            serde_json::json!({"v":"2","ps":"Customer A","add":"v.example.com","port":"443","id":U,"aid":"0","net":"ws","path":"/w","host":"cdn.example.com","tls":"tls","sni":"v.example.com"}).to_string(),
        );
        let ss_user = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode("aes-256-gcm:pw1");
        let cases = [
            (format!("vless://{U}@1.2.3.4:443?type=tcp&security=reality&sni=www.example.com&pbk=AbC&sid=0a&flow=xtls-rprx-vision#Alice"), Family::Vless, "tcp+reality"),
            (format!("vmess://{vmess}"), Family::Vmess, "ws+tls"),
            ("trojan://p%40ss@t.example.com:443?sni=t.example.com#x".into(), Family::Trojan, "tcp+tls"),
            (format!("ss://{ss_user}@[2001:db8::1]:8388#y"), Family::Shadowsocks, "tcp"),
            ("hysteria2://auth@h.example.com:8443/?sni=h.example.com&obfs=salamander&obfs-password=x".into(), Family::Hysteria2, "quic+tls"),
            (format!("tuic://{U}:pw@u.example.com:443?alpn=h3&congestion_control=bbr"), Family::Tuic, "quic+tls"),
            ("wireguard://cHJpdmF0ZQ%3D%3D@w.example.com:51820?publickey=cHVibGlj&address=10.0.0.2/32".into(), Family::Wireguard, "udp"),
            ("socks://dTpw@s.example.com:1080".into(), Family::Socks5, "tcp"),
            ("https://u:p@p.example.com:8443".into(), Family::Http, "tcp+tls"),
        ];
        for (uri, fam, tr) in cases {
            let c = parse_uri(&uri).unwrap_or_else(|e| panic!("{uri}: {e}"));
            assert_eq!(c.family, fam, "{uri}");
            assert_eq!(c.transport_name(), tr, "{uri}");
        }
        let t = parse_uri("trojan://p%40ss@t.example.com:443").unwrap();
        assert_eq!(t.secret, "p@ss");
        let s = parse_uri("socks://dTpw@s.example.com:1080").unwrap();
        assert_eq!((s.user.as_deref(), s.secret.as_str()), (Some("u"), "p"));
        let ss = parse_uri(&format!("ss://{ss_user}@[2001:db8::1]:8388")).unwrap();
        assert_eq!(
            (ss.method.as_deref(), ss.secret.as_str(), ss.server.as_str()),
            (Some("aes-256-gcm"), "pw1", "2001:db8::1")
        );
    }

    #[test]
    fn share_names_and_flags() {
        assert_eq!(
            share_name(&format!(
                "vless://{U}@1.2.3.4:443?security=tls#%F0%9F%87%A9%F0%9F%87%AA%20Germany%2001"
            ))
            .as_deref(),
            Some("🇩🇪 Germany 01")
        );
        assert_eq!(flag_country("🇩🇪 Germany 01").as_deref(), Some("DE"));
        assert_eq!(flag_country("Germany"), None);
        assert_eq!(share_name("trojan://p@h.example.com:443"), None);
        let vm = format!(
            "vmess://{}",
            base64::Engine::encode(
                &base64::engine::general_purpose::STANDARD,
                serde_json::json!({"ps":"NL 1\n","add":"a"}).to_string()
            )
        );
        assert_eq!(share_name(&vm).as_deref(), Some("NL 1"));
    }

    #[test]
    fn labels_never_carry_remarks_or_secrets() {
        let c = parse_uri(&format!(
            "vless://{U}@1.2.3.4:443?security=tls#Customer%20Name"
        ))
        .unwrap();
        let l = c.label();
        assert!(l.starts_with("VLESS #") && !l.contains("Customer") && !l.contains("b831"));
        // The remark is not part of the identity: renaming does not duplicate.
        let d = parse_uri(&format!("vless://{U}@1.2.3.4:443?security=tls#Other")).unwrap();
        assert_eq!(c.identity(), d.identity());
    }

    #[test]
    fn unsupported_variants_are_explicit() {
        for (uri, why) in [
            (
                format!("vless://{U}@h.example.com:443?encryption=aes"),
                "encryption",
            ),
            (
                "ss://YWVzLTI1Ni1nY206cHc@h.example.com:1?plugin=obfs-local".into(),
                "plugin",
            ),
            ("hy2://a@h.example.com:443,8443".into(), "port"),
            ("foo://x@h.example.com:1".into(), "scheme"),
            (format!("vless://{U}@h.example.com"), "port"),
            ("trojan://@h.example.com:443".into(), "credential"),
            ("vless://not-a-uuid@h.example.com:443".into(), "UUID"),
            ("vless://x@bad host:443".into(), "address"),
        ] {
            let e = parse_uri(&uri).unwrap_err();
            assert!(e.contains(why), "{uri}: {e}");
        }
        let v = base64::engine::general_purpose::STANDARD.encode(format!(
            r#"{{"add":"a.example.com","port":443,"id":"{U}","aid":"64"}}"#
        ));
        assert!(
            parse_uri(&format!("vmess://{v}"))
                .unwrap_err()
                .contains("alterId")
        );
        // gRPC parses but is marked as another transport (tested explicitly later).
        let g = parse_uri(&format!(
            "vless://{U}@h.example.com:443?type=grpc&security=tls"
        ))
        .unwrap();
        assert_eq!(
            g.transport,
            Transport::Other {
                name: "grpc".into()
            }
        );
    }

    #[test]
    fn feeds_plain_base64_partial_and_limits() {
        let lines = format!(
            "vless://{U}@a.example.com:443\ngarbage line\n\ntrojan://pw@b.example.com:443\nvless://{U}@a.example.com:443#dup\n"
        );
        let p = parse_feed(lines.as_bytes()).unwrap();
        assert_eq!(
            (p.configs.len(), p.duplicates, p.issues.len(), p.format),
            (2, 1, 1, "plain")
        );
        assert_eq!(p.issues[0].line, 2);
        let enc = base64::engine::general_purpose::STANDARD.encode(&lines);
        let p = parse_feed(enc.as_bytes()).unwrap();
        assert_eq!((p.configs.len(), p.format), (2, "base64"));
        assert_eq!(parse_feed(b"   ").unwrap_err(), FeedError::Empty);
        assert_eq!(
            parse_feed(b"nothing useful here!").unwrap_err(),
            FeedError::Empty
        );
        assert!(matches!(
            parse_feed(b"{\"outbounds\":[]}"),
            Err(FeedError::UnsupportedFormat(_))
        ));
        // Clash YAML is read now; a proxy without a type yields no config.
        assert_eq!(
            parse_feed(b"port: 7890\nproxies:\n  - name: a").unwrap_err(),
            FeedError::Empty
        );
        assert_eq!(
            parse_feed(&vec![b'a'; MAX_FEED_BYTES + 1]).unwrap_err(),
            FeedError::TooLarge
        );
        let many: String = (0..=MAX_RECORDS)
            .map(|i| format!("trojan://p{i}@h.example.com:443\n"))
            .collect();
        assert_eq!(
            parse_feed(many.as_bytes()).unwrap_err(),
            FeedError::TooManyRecords
        );
    }
}
