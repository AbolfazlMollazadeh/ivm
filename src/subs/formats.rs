//! Structured subscription formats, converted to share URIs so that every
//! record goes through the same strict `parse_uri` validation:
//!
//! * sing-box JSON (`outbounds`, and `endpoints` for WireGuard, 1.11+)
//! * Xray JSON (`outbounds` with `protocol` + `settings`/`streamSettings`)
//! * Clash / Clash Meta (mihomo) YAML (`proxies`)
//! * WireGuard configuration files (`[Interface]` + `[Peer]`)
//!
//! Non-proxy entries (direct, block, dns, selector, urltest…) are skipped
//! silently; proxy entries that cannot be expressed become per-record
//! issues. YAML is read through the event parser with aliases refused and a
//! node budget, so anchor expansion cannot blow up memory.

use serde_json::{Map, Value};

/// Records found in a structured document: each is a share URI or the
/// reason it could not be expressed.
pub struct Converted {
    pub format: &'static str,
    pub records: Vec<Result<String, String>>,
}

const MAX_YAML_NODES: usize = 200_000;

/// Recognize and convert a structured feed. `None` = not a structured
/// format (the caller treats it as URI lines or base64).
pub fn convert(text: &str) -> Option<Result<Converted, &'static str>> {
    let t = text.trim();
    if t.starts_with("[Interface]") || t.contains("\n[Interface]") {
        return Some(Ok(Converted {
            format: "wireguard-conf",
            records: vec![wg_conf(t)],
        }));
    }
    if t.starts_with('{') || t.starts_with('[') {
        let v: Value = match serde_json::from_str(t) {
            Ok(v) => v,
            Err(_) => return Some(Err("invalid JSON")),
        };
        return Some(from_json(&v));
    }
    if t.starts_with("proxies:") || t.contains("\nproxies:") {
        return Some(match yaml_to_json(t) {
            Ok(v) => clash(&v),
            Err(e) => Err(e),
        });
    }
    None
}

fn from_json(v: &Value) -> Result<Converted, &'static str> {
    // A bare array of outbounds is accepted too.
    let outs = match v {
        Value::Array(a) => a.clone(),
        Value::Object(o) => o
            .get("outbounds")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default(),
        _ => vec![],
    };
    let endpoints = v
        .get("endpoints")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let xray = outs.iter().any(|o| o.get("protocol").is_some());
    let mut records = vec![];
    for o in &outs {
        let r = if xray { xray_out(o) } else { singbox_out(o) };
        if let Some(r) = r {
            records.push(r);
        }
    }
    for e in &endpoints {
        if let Some(r) = singbox_endpoint(e) {
            records.push(r);
        }
    }
    if outs.is_empty() && endpoints.is_empty() {
        return Err("JSON without outbounds");
    }
    Ok(Converted {
        format: if xray { "xray-json" } else { "sing-box-json" },
        records,
    })
}

// ------------------------------------------------------------- URI builder

fn enc(s: &str) -> String {
    let mut o = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-._~".contains(&b) {
            o.push(b as char);
        } else {
            o.push_str(&format!("%{b:02X}"));
        }
    }
    o
}

fn host(h: &str) -> String {
    if h.contains(':') && !h.starts_with('[') {
        format!("[{h}]")
    } else {
        h.to_string()
    }
}

struct U {
    scheme: &'static str,
    user: Option<String>,
    server: String,
    port: u64,
    q: Vec<(&'static str, String)>,
}

impl U {
    fn new(scheme: &'static str, server: &str, port: u64) -> Self {
        Self {
            scheme,
            user: None,
            server: server.to_string(),
            port,
            q: vec![],
        }
    }
    fn q(&mut self, k: &'static str, v: impl Into<String>) {
        let v = v.into();
        if !v.is_empty() {
            self.q.push((k, v));
        }
    }
    fn build(self) -> Result<String, String> {
        if self.server.is_empty() {
            return Err("missing server".into());
        }
        if self.port == 0 || self.port > 65535 {
            return Err("invalid port".into());
        }
        let user = self.user.map(|u| format!("{u}@")).unwrap_or_default();
        let q = self
            .q
            .iter()
            .map(|(k, v)| format!("{k}={}", enc(v)))
            .collect::<Vec<_>>()
            .join("&");
        Ok(format!(
            "{}://{user}{}:{}{}{q}",
            self.scheme,
            host(&self.server),
            self.port,
            if q.is_empty() { "" } else { "?" }
        ))
    }
}

fn s<'a>(v: &'a Value, k: &str) -> &'a str {
    v.get(k).and_then(Value::as_str).unwrap_or("")
}

fn n(v: &Value, k: &str) -> u64 {
    match v.get(k) {
        Some(Value::Number(x)) => x.as_u64().unwrap_or(0),
        Some(Value::String(x)) => x.parse().unwrap_or(0),
        _ => 0,
    }
}

fn b(v: &Value, k: &str) -> bool {
    match v.get(k) {
        Some(Value::Bool(x)) => *x,
        Some(Value::String(x)) => x == "true" || x == "1",
        _ => false,
    }
}

fn strs(v: Option<&Value>) -> Vec<String> {
    match v {
        Some(Value::Array(a)) => a
            .iter()
            .filter_map(|x| x.as_str().map(str::to_string))
            .collect(),
        Some(Value::String(x)) => x.split(',').map(|p| p.trim().to_string()).collect(),
        _ => vec![],
    }
}

fn vmess_uri(
    server: &str,
    port: u64,
    id: &str,
    scy: &str,
    aid: u64,
    q: &[(&str, String)],
) -> String {
    let get = |k: &str| {
        q.iter()
            .find(|(a, _)| *a == k)
            .map(|x| x.1.clone())
            .unwrap_or_default()
    };
    let j = serde_json::json!({
        "v": "2", "add": server, "port": port.to_string(), "id": id, "aid": aid.to_string(),
        "scy": scy, "net": if get("type").is_empty() { "tcp".to_string() } else { get("type") },
        "path": get("path"), "host": get("host"), "sni": get("sni"), "alpn": get("alpn"),
        "tls": if get("security") == "tls" { "tls" } else { "" },
    });
    use base64::Engine as _;
    format!(
        "vmess://{}",
        base64::engine::general_purpose::STANDARD.encode(j.to_string())
    )
}

fn ss_uri(server: &str, port: u64, method: &str, password: &str) -> Result<String, String> {
    use base64::Engine as _;
    if method.is_empty() || password.is_empty() {
        return Err("Shadowsocks needs method and password".into());
    }
    let ui =
        base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(format!("{method}:{password}"));
    U {
        user: Some(ui),
        ..U::new("ss", server, port)
    }
    .build()
}

// ----------------------------------------------------------------- sing-box

fn singbox_tls(o: &Value, u: &mut U, default_tls: bool) {
    let Some(t) = o.get("tls") else {
        if !default_tls {
            u.q("security", "none");
        }
        return;
    };
    if !b(t, "enabled") {
        u.q("security", "none");
        return;
    }
    u.q("sni", s(t, "server_name"));
    u.q("alpn", strs(t.get("alpn")).join(","));
    if b(t, "insecure") {
        u.q("insecure", "1");
    }
    match t.get("reality").filter(|r| b(r, "enabled")) {
        Some(r) => {
            u.q("security", "reality");
            u.q("pbk", s(r, "public_key"));
            u.q("sid", s(r, "short_id"));
        }
        None => u.q("security", "tls"),
    }
}

fn singbox_transport(o: &Value, u: &mut U) {
    if let Some(t) = o.get("transport") {
        let ty = s(t, "type");
        u.q("type", ty);
        if ty == "ws" {
            u.q("path", s(t, "path"));
            u.q("host", t.get("headers").map(|h| s(h, "Host")).unwrap_or(""));
        }
    }
}

fn singbox_out(o: &Value) -> Option<Result<String, String>> {
    let ty = s(o, "type");
    let (server, port) = (s(o, "server"), n(o, "server_port"));
    let r = match ty {
        "vless" => {
            let mut u = U::new("vless", server, port);
            u.user = Some(enc(s(o, "uuid")));
            u.q("flow", s(o, "flow"));
            singbox_transport(o, &mut u);
            singbox_tls(o, &mut u, false);
            u.build()
        }
        "vmess" => {
            let mut u = U::new("vmess", server, port);
            singbox_transport(o, &mut u);
            singbox_tls(o, &mut u, false);
            let sec = s(o, "security");
            Ok(vmess_uri(
                server,
                port,
                s(o, "uuid"),
                if sec.is_empty() { "auto" } else { sec },
                n(o, "alter_id"),
                &u.q,
            ))
        }
        "trojan" => {
            let mut u = U::new("trojan", server, port);
            u.user = Some(enc(s(o, "password")));
            singbox_transport(o, &mut u);
            singbox_tls(o, &mut u, false);
            u.build()
        }
        "shadowsocks" => {
            if !s(o, "plugin").is_empty() {
                return Some(Err("Shadowsocks plugins are not supported".into()));
            }
            ss_uri(server, port, s(o, "method"), s(o, "password"))
        }
        "hysteria2" => {
            let mut u = U::new("hysteria2", server, port);
            u.user = Some(enc(s(o, "password")));
            if let Some(ob) = o.get("obfs") {
                u.q("obfs", s(ob, "type"));
                u.q("obfs-password", s(ob, "password"));
            }
            if !strs(o.get("server_ports")).is_empty() {
                return Some(Err("port hopping is not supported".into()));
            }
            singbox_tls(o, &mut u, true);
            u.build()
        }
        "tuic" => {
            let mut u = U::new("tuic", server, port);
            u.user = Some(format!("{}:{}", enc(s(o, "uuid")), enc(s(o, "password"))));
            u.q("congestion_control", s(o, "congestion_control"));
            u.q("udp_relay_mode", s(o, "udp_relay_mode"));
            singbox_tls(o, &mut u, true);
            u.build()
        }
        "wireguard" => {
            // Legacy outbound form (sing-box < 1.11).
            let mut u = U::new("wireguard", server, port);
            u.user = Some(enc(s(o, "private_key")));
            u.q("publickey", s(o, "peer_public_key"));
            u.q("presharedkey", s(o, "pre_shared_key"));
            u.q("address", strs(o.get("local_address")).join(","));
            if n(o, "mtu") > 0 {
                u.q("mtu", n(o, "mtu").to_string());
            }
            u.q("reserved", reserved(o.get("reserved")));
            u.build()
        }
        "socks" => {
            if s(o, "version") == "4" || s(o, "version") == "4a" {
                return Some(Err("SOCKS4 is not supported; SOCKS5 only".into()));
            }
            let mut u = U::new("socks5", server, port);
            if !s(o, "username").is_empty() {
                u.user = Some(format!(
                    "{}:{}",
                    enc(s(o, "username")),
                    enc(s(o, "password"))
                ));
            }
            u.build()
        }
        "http" => {
            let tls = o.get("tls").is_some_and(|t| b(t, "enabled"));
            let mut u = U::new(if tls { "https" } else { "http" }, server, port);
            if !s(o, "username").is_empty() {
                u.user = Some(format!(
                    "{}:{}",
                    enc(s(o, "username")),
                    enc(s(o, "password"))
                ));
            }
            u.build()
        }
        "" | "direct" | "block" | "dns" | "selector" | "urltest" => return None,
        other => Err(format!("sing-box outbound type {other:?} is not supported")),
    };
    Some(r)
}

fn reserved(v: Option<&Value>) -> String {
    match v {
        Some(Value::Array(a)) => a
            .iter()
            .map(|x| x.as_u64().unwrap_or(0).to_string())
            .collect::<Vec<_>>()
            .join(","),
        Some(Value::String(x)) => x.clone(),
        _ => String::new(),
    }
}

fn singbox_endpoint(e: &Value) -> Option<Result<String, String>> {
    if s(e, "type") != "wireguard" {
        return None;
    }
    let peers = e
        .get("peers")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let Some(p) = peers.iter().find(|p| !s(p, "address").is_empty()) else {
        return Some(Err("WireGuard endpoint without a peer address".into()));
    };
    let mut u = U::new("wireguard", s(p, "address"), n(p, "port"));
    u.user = Some(enc(s(e, "private_key")));
    u.q("publickey", s(p, "public_key"));
    u.q("presharedkey", s(p, "pre_shared_key"));
    u.q("address", strs(e.get("address")).join(","));
    if n(e, "mtu") > 0 {
        u.q("mtu", n(e, "mtu").to_string());
    }
    u.q("reserved", reserved(p.get("reserved")));
    Some(u.build())
}

// --------------------------------------------------------------------- Xray

fn xray_stream(o: &Value, u: &mut U) {
    let Some(st) = o.get("streamSettings") else {
        return;
    };
    let net = s(st, "network");
    u.q("type", if net == "raw" { "tcp" } else { net });
    if net == "ws"
        && let Some(ws) = st.get("wsSettings")
    {
        u.q("path", s(ws, "path"));
        let h = s(ws, "host");
        let h = if h.is_empty() {
            ws.get("headers").map(|x| s(x, "Host")).unwrap_or("")
        } else {
            h
        };
        u.q("host", h);
    }
    match s(st, "security") {
        "tls" => {
            u.q("security", "tls");
            if let Some(t) = st.get("tlsSettings") {
                u.q("sni", s(t, "serverName"));
                u.q("alpn", strs(t.get("alpn")).join(","));
                if b(t, "allowInsecure") {
                    u.q("insecure", "1");
                }
            }
        }
        "reality" => {
            u.q("security", "reality");
            if let Some(r) = st.get("realitySettings") {
                u.q("sni", s(r, "serverName"));
                u.q("pbk", s(r, "publicKey"));
                u.q("sid", s(r, "shortId"));
            }
        }
        _ => u.q("security", "none"),
    }
}

fn xray_out(o: &Value) -> Option<Result<String, String>> {
    let proto = s(o, "protocol");
    let st = o.get("settings").cloned().unwrap_or(Value::Null);
    // vnext / servers lists, or the flat form of newer releases.
    let first = |list: &str| {
        st.get(list)
            .and_then(Value::as_array)
            .and_then(|a| a.first())
            .cloned()
            .unwrap_or_else(|| st.clone())
    };
    let r = match proto {
        "vless" | "vmess" => {
            let srv = first("vnext");
            let user = srv
                .get("users")
                .and_then(Value::as_array)
                .and_then(|a| a.first())
                .cloned()
                .unwrap_or_else(|| srv.clone());
            let (server, port) = (s(&srv, "address"), n(&srv, "port"));
            let mut u = U::new(
                if proto == "vless" { "vless" } else { "vmess" },
                server,
                port,
            );
            xray_stream(o, &mut u);
            if proto == "vless" {
                u.user = Some(enc(s(&user, "id")));
                u.q("flow", s(&user, "flow"));
                u.q("encryption", s(&user, "encryption"));
                u.build()
            } else {
                let sec = s(&user, "security");
                Ok(vmess_uri(
                    server,
                    port,
                    s(&user, "id"),
                    if sec.is_empty() { "auto" } else { sec },
                    n(&user, "alterId"),
                    &u.q,
                ))
            }
        }
        "trojan" => {
            let srv = first("servers");
            let mut u = U::new("trojan", s(&srv, "address"), n(&srv, "port"));
            u.user = Some(enc(s(&srv, "password")));
            xray_stream(o, &mut u);
            u.build()
        }
        "shadowsocks" => {
            let srv = first("servers");
            ss_uri(
                s(&srv, "address"),
                n(&srv, "port"),
                s(&srv, "method"),
                s(&srv, "password"),
            )
        }
        "socks" | "http" => {
            let srv = first("servers");
            let mut u = U::new(
                if proto == "socks" { "socks5" } else { "http" },
                s(&srv, "address"),
                n(&srv, "port"),
            );
            if let Some(us) = srv
                .get("users")
                .and_then(Value::as_array)
                .and_then(|a| a.first())
            {
                u.user = Some(format!("{}:{}", enc(s(us, "user")), enc(s(us, "pass"))));
            }
            if proto == "http"
                && o.get("streamSettings")
                    .is_some_and(|x| s(x, "security") == "tls")
            {
                u.scheme = "https";
            }
            u.build()
        }
        "wireguard" => {
            let peer = st
                .get("peers")
                .and_then(Value::as_array)
                .and_then(|a| a.first())
                .cloned()
                .unwrap_or(Value::Null);
            let (h, p) = match s(&peer, "endpoint").rsplit_once(':') {
                Some((h, p)) => (
                    h.trim_matches(['[', ']']).to_string(),
                    p.parse().unwrap_or(0),
                ),
                None => return Some(Err("WireGuard peer without endpoint".into())),
            };
            let mut u = U::new("wireguard", &h, p);
            u.user = Some(enc(s(&st, "secretKey")));
            u.q("publickey", s(&peer, "publicKey"));
            u.q("presharedkey", s(&peer, "preSharedKey"));
            u.q("address", strs(st.get("address")).join(","));
            if n(&st, "mtu") > 0 {
                u.q("mtu", n(&st, "mtu").to_string());
            }
            u.q("reserved", reserved(st.get("reserved")));
            u.build()
        }
        "" | "freedom" | "blackhole" | "dns" | "loopback" => return None,
        other => Err(format!("Xray protocol {other:?} is not supported")),
    };
    Some(r)
}

// -------------------------------------------------------------------- Clash

fn clash(v: &Value) -> Result<Converted, &'static str> {
    let proxies = v
        .get("proxies")
        .and_then(Value::as_array)
        .ok_or("Clash YAML without a proxies list")?;
    let records = proxies.iter().filter_map(clash_proxy).collect();
    Ok(Converted {
        format: "clash-yaml",
        records,
    })
}

fn clash_tls(p: &Value, u: &mut U, default_tls: bool) {
    let tls = p.get("tls").map(|_| b(p, "tls")).unwrap_or(default_tls);
    let sni = if s(p, "sni").is_empty() {
        s(p, "servername")
    } else {
        s(p, "sni")
    };
    u.q("sni", sni);
    u.q("alpn", strs(p.get("alpn")).join(","));
    if b(p, "skip-cert-verify") {
        u.q("insecure", "1");
    }
    if let Some(r) = p.get("reality-opts") {
        u.q("security", "reality");
        u.q("pbk", s(r, "public-key"));
        u.q("sid", s(r, "short-id"));
    } else {
        u.q("security", if tls { "tls" } else { "none" });
    }
}

fn clash_net(p: &Value, u: &mut U) {
    let net = s(p, "network");
    u.q("type", net);
    if net == "ws"
        && let Some(w) = p.get("ws-opts")
    {
        u.q("path", s(w, "path"));
        u.q("host", w.get("headers").map(|h| s(h, "Host")).unwrap_or(""));
    }
}

fn clash_proxy(p: &Value) -> Option<Result<String, String>> {
    let (server, port) = (s(p, "server"), n(p, "port"));
    let r = match s(p, "type") {
        "vless" => {
            let mut u = U::new("vless", server, port);
            u.user = Some(enc(s(p, "uuid")));
            u.q("flow", s(p, "flow"));
            clash_net(p, &mut u);
            clash_tls(p, &mut u, false);
            u.build()
        }
        "vmess" => {
            let mut u = U::new("vmess", server, port);
            clash_net(p, &mut u);
            clash_tls(p, &mut u, false);
            let c = s(p, "cipher");
            Ok(vmess_uri(
                server,
                port,
                s(p, "uuid"),
                if c.is_empty() { "auto" } else { c },
                n(p, "alterId"),
                &u.q,
            ))
        }
        "trojan" => {
            let mut u = U::new("trojan", server, port);
            u.user = Some(enc(s(p, "password")));
            clash_net(p, &mut u);
            clash_tls(p, &mut u, true);
            u.build()
        }
        "ss" => {
            if p.get("plugin").is_some() {
                return Some(Err("Shadowsocks plugins are not supported".into()));
            }
            ss_uri(server, port, s(p, "cipher"), s(p, "password"))
        }
        "hysteria2" => {
            if !s(p, "ports").is_empty() {
                return Some(Err("port hopping is not supported".into()));
            }
            let mut u = U::new("hysteria2", server, port);
            u.user = Some(enc(s(p, "password")));
            u.q("obfs", s(p, "obfs"));
            u.q("obfs-password", s(p, "obfs-password"));
            clash_tls(p, &mut u, true);
            u.build()
        }
        "tuic" => {
            if !s(p, "token").is_empty() {
                return Some(Err("TUIC v4 (token) is not supported; v5 only".into()));
            }
            let mut u = U::new("tuic", server, port);
            u.user = Some(format!("{}:{}", enc(s(p, "uuid")), enc(s(p, "password"))));
            u.q("congestion_control", s(p, "congestion-controller"));
            u.q("udp_relay_mode", s(p, "udp-relay-mode"));
            clash_tls(p, &mut u, true);
            u.build()
        }
        "wireguard" => {
            let mut u = U::new("wireguard", server, port);
            u.user = Some(enc(s(p, "private-key")));
            u.q("publickey", s(p, "public-key"));
            u.q("presharedkey", s(p, "pre-shared-key"));
            let mut addr = vec![];
            for k in ["ip", "ipv6"] {
                if !s(p, k).is_empty() {
                    addr.push(s(p, k).to_string());
                }
            }
            u.q("address", addr.join(","));
            if n(p, "mtu") > 0 {
                u.q("mtu", n(p, "mtu").to_string());
            }
            u.q("reserved", reserved(p.get("reserved")));
            u.build()
        }
        "socks5" => {
            let mut u = U::new("socks5", server, port);
            if !s(p, "username").is_empty() {
                u.user = Some(format!(
                    "{}:{}",
                    enc(s(p, "username")),
                    enc(s(p, "password"))
                ));
            }
            if b(p, "tls") {
                return Some(Err("SOCKS5 over TLS is not supported".into()));
            }
            u.build()
        }
        "http" => {
            let mut u = U::new(if b(p, "tls") { "https" } else { "http" }, server, port);
            if !s(p, "username").is_empty() {
                u.user = Some(format!(
                    "{}:{}",
                    enc(s(p, "username")),
                    enc(s(p, "password"))
                ));
            }
            u.build()
        }
        "direct" | "reject" | "dns" => return None,
        other => Err(format!("Clash proxy type {other:?} is not supported")),
    };
    Some(r)
}

// ------------------------------------------------------------ WireGuard INI

fn wg_conf(t: &str) -> Result<String, String> {
    let (mut section, mut iface, mut peer) = (String::new(), Map::new(), Map::new());
    let mut peers = 0;
    for line in t.lines() {
        let line = line.split('#').next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        if line.starts_with('[') {
            section = line.to_ascii_lowercase();
            if section == "[peer]" {
                peers += 1;
            }
            continue;
        }
        let Some((k, v)) = line.split_once('=') else {
            continue;
        };
        let (k, v) = (k.trim().to_ascii_lowercase(), Value::from(v.trim()));
        match section.as_str() {
            "[interface]" => {
                iface.insert(k, v);
            }
            "[peer]" if peers == 1 => {
                peer.insert(k, v);
            }
            _ => {}
        }
    }
    let (i, p) = (Value::Object(iface), Value::Object(peer));
    let ep = s(&p, "endpoint");
    let (h, port) = ep
        .rsplit_once(':')
        .map(|(h, p)| {
            (
                h.trim_matches(['[', ']']).to_string(),
                p.parse().unwrap_or(0),
            )
        })
        .ok_or("the [Peer] section has no Endpoint")?;
    let mut u = U::new("wireguard", &h, port);
    u.user = Some(enc(s(&i, "privatekey")));
    u.q("publickey", s(&p, "publickey"));
    u.q("presharedkey", s(&p, "presharedkey"));
    u.q("address", s(&i, "address").replace(' ', ""));
    u.q("mtu", s(&i, "mtu"));
    u.build()
}

// --------------------------------------------------------------------- YAML

/// Build a JSON value from YAML events. Aliases are refused (no anchor
/// expansion) and the number of nodes is bounded.
fn yaml_to_json(t: &str) -> Result<Value, &'static str> {
    use yaml_rust2::parser::{Event, MarkedEventReceiver, Parser};
    use yaml_rust2::scanner::{Marker, TScalarStyle};

    enum Frame {
        Seq(Vec<Value>),
        Map(Map<String, Value>, Option<String>),
    }
    struct R {
        stack: Vec<Frame>,
        root: Option<Value>,
        nodes: usize,
        err: Option<&'static str>,
    }
    impl R {
        fn push_value(&mut self, v: Value) {
            self.nodes += 1;
            if self.nodes > MAX_YAML_NODES {
                self.err.get_or_insert("YAML document too large");
                return;
            }
            match self.stack.last_mut() {
                Some(Frame::Seq(a)) => a.push(v),
                Some(Frame::Map(m, key)) => match key.take() {
                    None => match v {
                        Value::String(k) => *key = Some(k),
                        Value::Number(k) => *key = Some(k.to_string()),
                        Value::Bool(k) => *key = Some(k.to_string()),
                        _ => {
                            self.err.get_or_insert("unsupported YAML mapping key");
                        }
                    },
                    Some(k) => {
                        m.insert(k, v);
                    }
                },
                None => self.root = Some(v),
            }
        }
    }
    impl MarkedEventReceiver for R {
        fn on_event(&mut self, ev: Event, _m: Marker) {
            if self.err.is_some() {
                return;
            }
            match ev {
                Event::Alias(_) => {
                    self.err = Some("YAML aliases are not accepted");
                }
                Event::SequenceStart(..) => self.stack.push(Frame::Seq(vec![])),
                Event::MappingStart(..) => self.stack.push(Frame::Map(Map::new(), None)),
                Event::SequenceEnd => {
                    if let Some(Frame::Seq(a)) = self.stack.pop() {
                        self.push_value(Value::Array(a));
                    }
                }
                Event::MappingEnd => {
                    if let Some(Frame::Map(m, _)) = self.stack.pop() {
                        self.push_value(Value::Object(m));
                    }
                }
                Event::Scalar(v, style, _, _) => {
                    let val = if style != TScalarStyle::Plain {
                        Value::String(v)
                    } else if v == "true" {
                        Value::Bool(true)
                    } else if v == "false" {
                        Value::Bool(false)
                    } else if v == "~" || v == "null" {
                        Value::Null
                    } else if let Ok(i) = v.parse::<u64>() {
                        Value::from(i)
                    } else {
                        Value::String(v)
                    };
                    self.push_value(val);
                }
                _ => {}
            }
        }
    }
    let mut r = R {
        stack: vec![],
        root: None,
        nodes: 0,
        err: None,
    };
    let mut p = Parser::new_from_str(t);
    p.load(&mut r, false).map_err(|_| "invalid YAML")?;
    if let Some(e) = r.err {
        return Err(e);
    }
    r.root.ok_or("empty YAML document")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::subs::parse::{Family, parse_feed};

    const U: &str = "b831381d-6324-4d53-ad4f-8cda48b30811";

    fn fams(body: &str) -> (Vec<Family>, &'static str, usize) {
        let p = parse_feed(body.as_bytes()).unwrap();
        (
            p.configs.iter().map(|c| c.family).collect(),
            p.format,
            p.issues.len(),
        )
    }

    #[test]
    fn sing_box_json() {
        let j = serde_json::json!({"outbounds": [
            {"type":"vless","tag":"a","server":"v.example.com","server_port":443,"uuid":U,"flow":"xtls-rprx-vision",
             "tls":{"enabled":true,"server_name":"www.example.com","reality":{"enabled":true,"public_key":"pk","short_id":"0a"}}},
            {"type":"vmess","server":"m.example.com","server_port":443,"uuid":U,"security":"auto",
             "transport":{"type":"ws","path":"/w","headers":{"Host":"cdn.example.com"}},"tls":{"enabled":true,"server_name":"m.example.com"}},
            {"type":"trojan","server":"t.example.com","server_port":443,"password":"p@ss","tls":{"enabled":true}},
            {"type":"shadowsocks","server":"2001:db8::1","server_port":8388,"method":"2022-blake3-aes-128-gcm","password":"a2V5"},
            {"type":"hysteria2","server":"h.example.com","server_port":8443,"password":"x","tls":{"enabled":true,"server_name":"h.example.com"}},
            {"type":"tuic","server":"u.example.com","server_port":443,"uuid":U,"password":"pw","congestion_control":"bbr","tls":{"enabled":true,"alpn":["h3"]}},
            {"type":"socks","server":"s.example.com","server_port":1080,"username":"u","password":"p"},
            {"type":"http","server":"p.example.com","server_port":8080},
            {"type":"direct","tag":"direct"},
            {"type":"shadowtls","server":"x.example.com","server_port":443}
        ], "endpoints": [
            {"type":"wireguard","address":["10.0.0.2/32"],"private_key":"cHJpdmF0ZQ==","peers":[{"address":"w.example.com","port":51820,"public_key":"cHVibGlj"}]}
        ]});
        let (f, fmt, issues) = fams(&j.to_string());
        assert_eq!(fmt, "sing-box-json");
        assert_eq!(f.len(), 9, "{f:?}");
        assert_eq!(issues, 1, "shadowtls reported, direct skipped");
        assert!(f.contains(&Family::Wireguard) && f.contains(&Family::Shadowsocks));
        let p = parse_feed(j.to_string().as_bytes()).unwrap();
        let v = &p.configs[0];
        assert_eq!(v.transport_name(), "tcp+reality");
        assert_eq!(v.flow.as_deref(), Some("xtls-rprx-vision"));
        assert_eq!(p.configs[2].secret, "p@ss");
        assert_eq!(p.configs[3].server, "2001:db8::1");
    }

    #[test]
    fn xray_json() {
        let j = serde_json::json!({"outbounds": [
            {"protocol":"vless","settings":{"vnext":[{"address":"v.example.com","port":443,"users":[{"id":U,"encryption":"none","flow":"xtls-rprx-vision"}]}]},
             "streamSettings":{"network":"raw","security":"reality","realitySettings":{"serverName":"www.example.com","publicKey":"pk","shortId":"ab"}}},
            {"protocol":"vmess","settings":{"vnext":[{"address":"m.example.com","port":80,"users":[{"id":U,"alterId":0}]}]},
             "streamSettings":{"network":"ws","wsSettings":{"path":"/x","headers":{"Host":"h.example.com"}}}},
            {"protocol":"trojan","settings":{"servers":[{"address":"t.example.com","port":443,"password":"pw"}]},"streamSettings":{"security":"tls","tlsSettings":{"serverName":"t.example.com"}}},
            {"protocol":"shadowsocks","settings":{"servers":[{"address":"s.example.com","port":8388,"method":"aes-128-gcm","password":"pw"}]}},
            {"protocol":"wireguard","settings":{"secretKey":"cHJpdmF0ZQ==","address":["10.1.0.2/32"],"peers":[{"endpoint":"w.example.com:51820","publicKey":"cHVibGlj"}]}},
            {"protocol":"socks","settings":{"servers":[{"address":"k.example.com","port":1080,"users":[{"user":"a","pass":"b"}]}]}},
            {"protocol":"freedom","tag":"direct"},
            {"protocol":"vless","settings":{"vnext":[{"address":"g.example.com","port":443,"users":[{"id":U,"encryption":"mlkem768x25519plus"}]}]}}
        ]});
        let (f, fmt, issues) = fams(&j.to_string());
        assert_eq!(fmt, "xray-json");
        assert_eq!(f.len(), 6, "{f:?}");
        assert_eq!(
            issues, 1,
            "VLESS encryption is refused by the shared validator"
        );
    }

    #[test]
    fn clash_yaml() {
        let y = format!(
            "port: 7890\nproxies:\n  - name: a\n    type: vless\n    server: v.example.com\n    port: 443\n    uuid: {U}\n    tls: true\n    servername: www.example.com\n    reality-opts:\n      public-key: pk\n      short-id: 0a\n  - {{name: b, type: ss, server: s.example.com, port: 8388, cipher: aes-256-gcm, password: \"p:w\"}}\n  - name: c\n    type: hysteria2\n    server: h.example.com\n    port: 443\n    password: x\n    sni: h.example.com\n  - name: d\n    type: wireguard\n    server: w.example.com\n    port: 51820\n    ip: 10.0.0.2\n    private-key: cHJpdmF0ZQ==\n    public-key: cHVibGlj\n  - {{name: e, type: ss, server: o.example.com, port: 1, cipher: aes-128-gcm, password: p, plugin: obfs}}\n  - {{name: f, type: snell, server: x.example.com, port: 1}}\nproxy-groups: []\n"
        );
        let (f, fmt, issues) = fams(&y);
        assert_eq!(fmt, "clash-yaml");
        assert_eq!(
            f,
            [
                Family::Vless,
                Family::Shadowsocks,
                Family::Hysteria2,
                Family::Wireguard
            ]
        );
        assert_eq!(issues, 2);
    }

    #[test]
    fn yaml_aliases_and_budget_are_refused() {
        let bomb = "a: &a [x, x, x]\nb: &b [*a, *a, *a]\nproxies: [*b, *b]\n";
        assert!(parse_feed(bomb.as_bytes()).is_err());
        assert_eq!(
            yaml_to_json(bomb).unwrap_err(),
            "YAML aliases are not accepted"
        );
    }

    #[test]
    fn wireguard_conf_file() {
        let c = "[Interface]\nPrivateKey = cHJpdmF0ZQ==\nAddress = 10.8.0.2/32, fd00::2/128\nMTU = 1380\nDNS = 1.1.1.1\n\n[Peer]\nPublicKey = cHVibGlj\nPresharedKey = cHNr\nEndpoint = vpn.example.com:51820\nAllowedIPs = 0.0.0.0/0\n";
        let p = parse_feed(c.as_bytes()).unwrap();
        assert_eq!(p.format, "wireguard-conf");
        let w = &p.configs[0];
        assert_eq!(
            (w.family, w.server.as_str(), w.port),
            (Family::Wireguard, "vpn.example.com", 51820)
        );
        assert_eq!(
            w.extra.get("address").map(String::as_str),
            Some("10.8.0.2/32,fd00::2/128")
        );
        assert_eq!(w.extra.get("mtu").map(String::as_str), Some("1380"));
        assert!(
            parse_feed(b"[Interface]\nPrivateKey = x\n").is_err(),
            "no peer endpoint"
        );
    }
}
