//! Read-only remote VPN panel connections (Phase 4: S03, P01-P04).
//!
//! One connection per panel, no agents on VPN nodes. Each adapter declares
//! its exact allowed operations (see [`http::Allowed`]); collection never
//! mutates upstream state. Distinct user counts stay distinct, unavailable
//! fields stay `None` (never zero), and a failed read keeps the last good
//! snapshot visible as stale with its age.

pub mod fastapi;
pub mod generic;
pub mod http;
pub mod marzban;
pub mod mikrotik;
pub mod nodehist;
pub mod tokenapi;
pub mod xui;

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};

use crate::domain::UnixMillis;
use crate::redact::SecretString;
use crate::secrets::{MasterKey, SecretStore};
use crate::storage::Db;

/// Why a read failed. Each kind maps to one corrective action (P04).
#[derive(Debug, Clone, thiserror::Error, PartialEq, Eq)]
pub enum PanelError {
    #[error("invalid panel address: {0}")]
    InvalidUrl(String),
    #[error("the panel rejected the credentials")]
    BadCredentials,
    #[error("the panel session expired and could not be renewed")]
    SessionExpired,
    #[error("the account lacks permission for {0}")]
    Forbidden(String),
    #[error("certificate problem: {0}")]
    Certificate(String),
    #[error("the panel did not answer in time")]
    Timeout,
    #[error("the panel is rate limiting requests")]
    Throttled,
    #[error("unexpected response format: {0}")]
    SchemaDrift(String),
    #[error("unsupported panel version or API: {0}")]
    Unsupported(String),
    #[error("connection failed: {0}")]
    Transport(String),
    #[error("the panel answered with a redirect; IVM does not follow redirects")]
    Redirect,
    #[error("refused by IVM policy: {0}")]
    Refused(String),
}

impl PanelError {
    pub fn kind(&self) -> &'static str {
        match self {
            Self::InvalidUrl(_) => "invalid_url",
            Self::BadCredentials => "bad_credentials",
            Self::SessionExpired => "session_expired",
            Self::Forbidden(_) => "insufficient_scope",
            Self::Certificate(_) => "certificate",
            Self::Timeout => "timeout",
            Self::Throttled => "throttled",
            Self::SchemaDrift(_) => "schema_drift",
            Self::Unsupported(_) => "unsupported_version",
            Self::Transport(_) => "transport",
            Self::Redirect => "redirect",
            Self::Refused(_) => "refused",
        }
    }

    /// The corrective action shown next to the failure.
    pub fn action(&self) -> &'static str {
        match self {
            Self::InvalidUrl(_) => {
                "Enter the complete HTTPS address including the port and base path."
            }
            Self::BadCredentials => "Recheck the user name and password or token.",
            Self::SessionExpired => "Recheck the credentials; the panel ended the session.",
            Self::Forbidden(_) => "Use an account with read access to these statistics.",
            Self::Certificate(_) => {
                "Fix the panel certificate or provide the panel's private CA file."
            }
            Self::Timeout | Self::Transport(_) => {
                "Check that the panel is running and reachable from this server."
            }
            Self::Throttled => "IVM backs off automatically; lengthen the refresh interval.",
            Self::SchemaDrift(_) | Self::Unsupported(_) => {
                "This panel version is not verified; report the version to the IVM maintainers."
            }
            Self::Redirect => "Enter the final panel address, including the base path.",
            Self::Refused(_) => "Use an address on an allowed network.",
        }
    }
}

/// Catalog of the targets (P02). `adapter` names the code path that may
/// read the target; it does not certify the target (see `evidence`).
#[derive(Debug, Clone, Copy, Serialize)]
pub struct CatalogEntry {
    pub id: &'static str,
    pub name: &'static str,
    pub kind: Option<PanelKind>,
    /// What is established about the upstream contract.
    pub evidence: &'static str,
    pub next_action: &'static str,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PanelKind {
    #[serde(rename = "3x-ui")]
    ThreeXui,
    Marzban,
    Generic,
    #[serde(rename = "alireza-x-ui")]
    AlirezaXui,
    #[serde(rename = "x-ui")]
    XuiLegacy,
    Rebecca,
    Pasarguard,
    Marzneshin,
    Remnawave,
    Hiddify,
    #[serde(rename = "s-ui")]
    SUi,
    #[serde(rename = "h-ui")]
    HUi,
    #[serde(rename = "vpn-ui")]
    VpnUi,
    Mikrotik,
}

/// Kinds offered for new connections, in display order. Legacy X-UI 0.3.x
/// is not offered any more; panels already stored with it keep working.
pub const KINDS: &[PanelKind] = &[
    PanelKind::ThreeXui,
    PanelKind::VpnUi,
    PanelKind::AlirezaXui,
    PanelKind::Marzban,
    PanelKind::Rebecca,
    PanelKind::Pasarguard,
    PanelKind::Marzneshin,
    PanelKind::Remnawave,
    PanelKind::Hiddify,
    PanelKind::SUi,
    PanelKind::HUi,
    PanelKind::Mikrotik,
    PanelKind::Generic,
];

/// Every kind a stored panel may carry.
pub const ALL_KINDS: &[PanelKind] = &[
    PanelKind::ThreeXui,
    PanelKind::VpnUi,
    PanelKind::XuiLegacy,
    PanelKind::AlirezaXui,
    PanelKind::Marzban,
    PanelKind::Rebecca,
    PanelKind::Pasarguard,
    PanelKind::Marzneshin,
    PanelKind::Remnawave,
    PanelKind::Hiddify,
    PanelKind::SUi,
    PanelKind::HUi,
    PanelKind::Mikrotik,
    PanelKind::Generic,
];

impl PanelKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::ThreeXui => "3x-ui",
            Self::Marzban => "marzban",
            Self::Generic => "generic",
            Self::AlirezaXui => "alireza-x-ui",
            Self::XuiLegacy => "x-ui",
            Self::Rebecca => "rebecca",
            Self::Pasarguard => "pasarguard",
            Self::Marzneshin => "marzneshin",
            Self::Remnawave => "remnawave",
            Self::Hiddify => "hiddify",
            Self::SUi => "s-ui",
            Self::HUi => "h-ui",
            Self::VpnUi => "vpn-ui",
            Self::Mikrotik => "mikrotik",
        }
    }
    pub fn parse(s: &str) -> Option<Self> {
        ALL_KINDS.iter().copied().find(|k| k.as_str() == s)
    }
    /// Only kinds that may be chosen for a new connection.
    pub fn parse_new(s: &str) -> Option<Self> {
        KINDS.iter().copied().find(|k| k.as_str() == s)
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::ThreeXui => "3X-UI (MHSanaei)",
            Self::Marzban => "Marzban (Gozargah)",
            Self::Generic => "Generic API (declarative mapping)",
            Self::AlirezaXui => "Alireza X-UI (alireza0/x-ui)",
            Self::XuiLegacy => "X-UI 0.3.x (vaxilu/x-ui)",
            Self::Rebecca => "Rebecca (Marzban-compatible API)",
            Self::Pasarguard => "PasarGuard",
            Self::Marzneshin => "Marzneshin",
            Self::Remnawave => "Remnawave",
            Self::Hiddify => "Hiddify Manager",
            Self::SUi => "S-UI (alireza0/s-ui)",
            Self::HUi => "H-UI (jonssonyan/h-ui)",
            Self::VpnUi => "VPN-UI (Sir-MmD/vpn-ui, 3X-UI based)",
            Self::Mikrotik => "MikroTik RouterOS (experimental)",
        }
    }
    pub fn allowed(self) -> &'static [http::Allowed] {
        match self {
            Self::ThreeXui | Self::VpnUi => xui::ALLOWED,
            Self::Marzban => marzban::ALLOWED,
            Self::Generic => &[],
            Self::AlirezaXui => xui::ALLOWED_ALIREZA,
            Self::XuiLegacy => xui::ALLOWED_LEGACY,
            Self::Rebecca => marzban::ALLOWED,
            Self::Pasarguard => fastapi::ALLOWED_PASARGUARD,
            Self::Marzneshin => fastapi::ALLOWED_MARZNESHIN,
            Self::Remnawave => tokenapi::ALLOWED_REMNAWAVE,
            Self::Hiddify => tokenapi::ALLOWED_HIDDIFY,
            Self::SUi => tokenapi::ALLOWED_SUI,
            Self::HUi => tokenapi::ALLOWED_HUI,
            Self::Mikrotik => mikrotik::READS,
        }
    }
    pub fn auth_modes(self) -> &'static [AuthMode] {
        match self {
            Self::ThreeXui => &[AuthMode::Password, AuthMode::Token],
            Self::Marzban => &[AuthMode::Password, AuthMode::Token],
            Self::Generic => &[AuthMode::Token],
            Self::AlirezaXui | Self::XuiLegacy | Self::VpnUi | Self::Mikrotik => {
                &[AuthMode::Password]
            }
            Self::Rebecca | Self::Pasarguard | Self::Marzneshin | Self::HUi => {
                &[AuthMode::Password, AuthMode::Token]
            }
            Self::Remnawave | Self::Hiddify | Self::SUi => &[AuthMode::Token],
        }
    }
    /// Header that carries the token when it is not `Authorization: Bearer`.
    pub fn token_header(self) -> Option<&'static str> {
        match self {
            Self::Hiddify => Some("Hiddify-API-Key"),
            Self::SUi => Some("Token"),
            _ => None,
        }
    }
}

pub const CATALOG: [CatalogEntry; 15] = [
    CatalogEntry {
        id: "T01",
        name: "X-UI",
        kind: Some(PanelKind::XuiLegacy),
        evidence: "Kept for panels already connected; not offered for new connections. Adapter for vaxilu/x-ui 0.3.x from the tagged 0.3.2 source: form login, POST xui/inbound/list, POST server/status. 0.3.x has no client accounts, so user counts stay unavailable. The 1.x rewrite (tags 1.0.0/1.0.1, December 2026) uses a different /api contract and is NOT covered. Controlled tests only.",
        next_action: "Confirm the installed line; a 1.x adapter needs a stable upstream API first.",
    },
    CatalogEntry {
        id: "T02",
        name: "3X-UI",
        kind: Some(PanelKind::ThreeXui),
        evidence: "Adapter from documented contracts: 2.x session login + /panel/api/inbounds/list, onlines; v3 scoped Bearer token + /panel/api/server/status (docs.sanaei.dev). Route check against main (internal/web/controller, 2026-12-20): v3 sign-in needs the public csrf-token first (sent as X-CSRF-Token) and the online list moved to POST panel/api/clients/onlines; both handled, older releases unchanged. Fixture and controlled integration tests. No authorized live read.",
        next_action: "Authorized read-only account on an owner panel for a live read per release line.",
    },
    CatalogEntry {
        id: "T03",
        name: "MHSanaei / Sanaei",
        kind: Some(PanelKind::ThreeXui),
        evidence: "Alias of T02: MHSanaei is the 3X-UI maintainer; docs.sanaei.dev documents 3X-UI. Same adapter, same evidence.",
        next_action: "Confirm with the owner that no separate Sanaei product is meant.",
    },
    CatalogEntry {
        id: "T04",
        name: "Rebecca",
        kind: Some(PanelKind::Rebecca),
        evidence: "rebeccapanel/Rebecca (Go reimplementation, adbb0f9, 2026-12-17) keeps the Marzban admin API: form or JSON token at api/admin/token, api/system (same user fields, memory as an object), api/core, api/nodes. Shares the Marzban code path with a Rebecca flavor; read from internal/app/api source. Controlled tests only.",
        next_action: "Authorized live read on an owner panel.",
    },
    CatalogEntry {
        id: "T05",
        name: "Pasarguard",
        kind: Some(PanelKind::Pasarguard),
        evidence: "Own adapter from PasarGuard/panel source (2b75db1, 2026-11-03): OAuth2 form token at api/admin/token, GET api/system (online = last 2 minutes), GET api/nodes/simple (no node keys). Controlled tests only.",
        next_action: "Authorized live read on an owner panel.",
    },
    CatalogEntry {
        id: "T06",
        name: "Marzneshin",
        kind: Some(PanelKind::Marzneshin),
        evidence: "Own adapter from marzneshin/marzneshin source (d3b25e2, 2025-10-03): OAuth2 form token at api/admins/token, GET api/system/stats/users (online = last 30 s), GET api/system/stats/nodes. Controlled tests only.",
        next_action: "Authorized live read on an owner panel.",
    },
    CatalogEntry {
        id: "T07",
        name: "Marzban",
        kind: Some(PanelKind::Marzban),
        evidence: "Adapter from the documented OpenAPI: OAuth2 password token, GET /api/system, /api/core, /api/nodes. Fixture and controlled integration tests. No authorized live read.",
        next_action: "Authorized read-only admin on an owner panel for a live read.",
    },
    CatalogEntry {
        id: "T08",
        name: "Hiddify Manager",
        kind: Some(PanelKind::Hiddify),
        evidence: "Adapter from hiddify/HiddifyPanel source (256a7aa, 2026-12-16): Hiddify-API-Key header (admin UUID), GET {proxy path}/api/v2/admin/server_status/ (total users, online in 5 min, host stats for the super admin). Controlled tests only.",
        next_action: "Authorized live read; consider the dashboard API for per-status counts.",
    },
    CatalogEntry {
        id: "T09",
        name: "Remnawave",
        kind: Some(PanelKind::Remnawave),
        evidence: "Adapter from remnawave/backend contract (6853666, 2026-11-14): API token as Bearer, GET api/system/stats (status counts, onlineNow = 30 s), GET api/nodes (isConnected). Controlled tests only.",
        next_action: "Authorized live read with a stats/nodes read-scoped token.",
    },
    CatalogEntry {
        id: "T10",
        name: "Alireza X-UI",
        kind: Some(PanelKind::AlirezaXui),
        evidence: "Separate adapter from the routes alireza0/x-ui documents in its README: session login, GET /xui/API/inbounds/, POST /xui/API/inbounds/onlines, GET /xui/API/server/status (same inbound model as 3X-UI). Controlled tests only.",
        next_action: "Authorized live read; compare with the panel's published OpenAPI for the installed release.",
    },
    CatalogEntry {
        id: "T11",
        name: "S-UI",
        kind: Some(PanelKind::SUi),
        evidence: "Adapter from alireza0/s-ui source (83b8ee7, 2026-12-19): apiv2 Token header, GET apiv2/status?r=cpu,mem,sbd and GET apiv2/onlines (count only). User totals need client data that carries credentials and are not read. Controlled tests only.",
        next_action: "Authorized live read with an API token.",
    },
    CatalogEntry {
        id: "T12",
        name: "H-UI",
        kind: Some(PanelKind::HUi),
        evidence: "Adapter from jonssonyan/h-ui source (05f51b4, 2026-11-07): JSON sign-in hui/auth/login (or a pasted token), GET hui/monitor/monitorSystem and monitorHysteria2 (online now, core state); HTTP 200 envelopes with code 20000. Controlled tests only.",
        next_action: "Authorized live read on an owner panel.",
    },
    CatalogEntry {
        id: "T13",
        name: "Generic API Adapter",
        kind: Some(PanelKind::Generic),
        evidence: "Implemented: reviewed declarative mapping (GET-only paths on the configured origin, JSON Pointer fields, type and size checks, token as bearer or named header). Controlled tests only.",
        next_action: "Write and review a mapping for the target panel, then run Test & Connect.",
    },
    CatalogEntry {
        id: "T14",
        name: "VPN-UI",
        kind: Some(PanelKind::VpnUi),
        evidence: "Upstream identified as Sir-MmD/vpn-ui (\"an enhanced version of 3X-UI 2.9.3\"), read from its source on 2026-12-20: form login (username, password, twoFactorCode), GET panel/api/inbounds/list, POST panel/api/inbounds/onlines, GET panel/api/server/status; the API answers 404 without a session. Session cookie only, so password sign-in only. Uses the 3X-UI adapter. Other projects named VPN UI (for example an OpenVPN panel) are not covered. Controlled tests only.",
        next_action: "Authorized read-only account on an owner VPN-UI panel for a live read.",
    },
    CatalogEntry {
        id: "T15",
        name: "MikroTik RouterOS (experimental)",
        kind: Some(PanelKind::Mikrotik),
        evidence: "Experimental. Adapter from MikroTik's documented API protocol (binary sentences over TLS, api-ssl on port 8729) for RouterOS v6 and v7, including the sign-in before 6.43. Sends only sign-in and print commands. Tested against a mock router; no reading of a real device yet.",
        next_action: "Read-only account on an owner router, one v6 and one v7, for a live read.",
    },
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AuthMode {
    Password,
    Token,
}

impl AuthMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Password => "password",
            Self::Token => "token",
        }
    }
}

/// Credentials as entered. Never logged, never returned by the API.
pub enum Credentials {
    Password {
        username: String,
        password: SecretString,
    },
    Token(SecretString),
}

impl Credentials {
    pub fn mode(&self) -> AuthMode {
        match self {
            Self::Password { .. } => AuthMode::Password,
            Self::Token(_) => AuthMode::Token,
        }
    }
    /// Sealed form: a JSON document stored only inside the secret store.
    fn seal_text(&self) -> SecretString {
        let v = match self {
            Self::Password { username, password } => {
                serde_json::json!({"u": username, "p": password.expose()})
            }
            Self::Token(t) => serde_json::json!({"t": t.expose()}),
        };
        SecretString::new(v.to_string())
    }
    fn unseal(s: &SecretString) -> Option<Self> {
        let v: serde_json::Value = serde_json::from_str(s.expose()).ok()?;
        if let Some(t) = v.get("t").and_then(|t| t.as_str()) {
            return Some(Self::Token(SecretString::new(t)));
        }
        Some(Self::Password {
            username: v.get("u")?.as_str()?.to_string(),
            password: SecretString::new(v.get("p")?.as_str()?),
        })
    }
}

/// Distinct user counts. `None` means the panel does not expose the field.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Users {
    pub total: Option<u64>,
    pub active: Option<u64>,
    pub disabled: Option<u64>,
    pub expired: Option<u64>,
    /// Data limit reached.
    pub limited: Option<u64>,
    pub on_hold: Option<u64>,
    /// Currently online, in the upstream's own window (see `online_window`).
    pub online: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Traffic {
    pub up_bytes: u64,
    pub down_bytes: u64,
    /// What the counters cover and when they reset upstream.
    pub scope: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Nodes {
    pub total: u64,
    pub connected: u64,
}

/// Resource figures the panel reports about ITS OWN host. Never derived from
/// IVM's latency to the panel.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct RemoteHost {
    pub cpu_pct: Option<f64>,
    pub mem_pct: Option<f64>,
    pub source: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mem_used: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mem_total: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub disk_used: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub disk_total: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub uptime_s: Option<u64>,
}

/// One node as the panel itself reports it. Only fields the panel's
/// read-only API returns are filled; node keys and certificates are never
/// requested. `state` is panel-reported connectivity, not a direct probe.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct NodeInfo {
    /// The panel's stable identifier (survives renames).
    pub id: String,
    pub name: String,
    /// online | connecting | offline | disabled | limited | unknown
    pub state: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub address: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub core_version: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub node_version: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cpu_pct: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mem_used: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mem_total: Option<u64>,
    /// Current throughput in bytes per second, as the node reports it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub up_bps: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub down_bps: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub uptime_s: Option<u64>,
    /// ISO country code the panel itself reports for the node (Remnawave).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub country: Option<String>,
}

/// Where a node is, and how IVM knows: the operator's override, the country
/// the panel itself reports, or offline GeoIP of the node's own literal IP.
/// The panel's address is never used in place of a node's.
pub fn node_location(
    conn: &Connection,
    panel: i64,
    n: &NodeInfo,
) -> Result<serde_json::Value, rusqlite::Error> {
    let row: Option<(Option<String>, Option<String>)> = conn
        .query_row(
            "SELECT country, address FROM node_locations WHERE panel_id = ?1 AND node_id = ?2",
            params![panel, n.id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    let (manual, op_address) = row.unwrap_or_default();
    // The panel's own report wins; the operator's address fills the gap.
    let (address, address_source) = match (&n.address, &op_address) {
        (Some(a), _) => (Some(a.clone()), "panel"),
        (None, Some(a)) => (Some(a.clone()), "operator"),
        _ => (None, "none"),
    };
    let literal = address.as_deref().and_then(crate::geoip::literal_ip);
    let host = address.as_deref().and_then(crate::geoip::host_name);
    let lookup = match (&literal, &host) {
        (None, Some(h)) => Some(crate::geoip::lookup_host(h)),
        _ => None,
    };
    let ip = literal.or(match lookup {
        Some(crate::geoip::HostLookup::Resolved(a)) => Some(a),
        _ => None,
    });
    let geo = ip.and_then(crate::geoip::country);
    let (country, source) = match (&manual, &n.country, &geo) {
        (Some(c), _, _) => (Some(c.clone()), "manual"),
        (None, Some(c), _) => (Some(c.clone()), "panel"),
        (None, None, Some(c)) => (Some(c.clone()), "geoip"),
        _ => (None, "unknown"),
    };
    let ip_note = match (address.as_deref(), literal, &lookup) {
        (None, _, _) => "not reported by the panel",
        (Some(_), None, None) => "not a valid IP address or public host name",
        (Some(_), None, Some(crate::geoip::HostLookup::Disabled)) => {
            "host name; resolution is turned off in Settings"
        }
        (Some(_), None, Some(crate::geoip::HostLookup::Pending)) => "host name; resolving",
        (Some(_), None, Some(crate::geoip::HostLookup::Failed(why))) => why,
        (Some(_), _, _) if ip.is_some_and(|a| !crate::geoip::is_public(a)) => {
            "private or reserved address"
        }
        (Some(_), _, _) if geo.is_none() => "no country in the offline table",
        _ => "",
    };
    Ok(serde_json::json!({
        "country": country,
        "source": source,
        "ip": ip.map(|a| a.to_string()),
        "address": address,
        "address_source": address_source,
        "operator_address": op_address,
        "resolved_from": if literal.is_none() { host } else { None },
        "geoip": geo,
        "panel_country": n.country,
        "manual": manual,
        "ip_note": ip_note,
    }))
}

/// Set or clear (`None`) the operator's country and address for a node.
/// `address` is `None` to keep the stored one, `Some(None)` to clear it.
pub fn set_node_location(
    conn: &Connection,
    panel: i64,
    node: &str,
    country: Option<&str>,
    address: Option<Option<&str>>,
    now: UnixMillis,
) -> Result<(), rusqlite::Error> {
    let keep: Option<String> = conn
        .query_row(
            "SELECT address FROM node_locations WHERE panel_id = ?1 AND node_id = ?2",
            params![panel, node],
            |r| r.get(0),
        )
        .optional()?
        .flatten();
    let address = match address {
        None => keep,
        Some(a) => a.map(str::to_string),
    };
    if country.is_none() && address.is_none() {
        conn.execute(
            "DELETE FROM node_locations WHERE panel_id = ?1 AND node_id = ?2",
            params![panel, node],
        )?;
    } else {
        conn.execute(
            "INSERT INTO node_locations(panel_id, node_id, country, address, updated_ms) VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(panel_id, node_id) DO UPDATE SET country = excluded.country, address = excluded.address, updated_ms = excluded.updated_ms",
            params![panel, node, country, address, now.0],
        )?;
    }
    Ok(())
}

/// Nodes counted as connected: exactly those whose state is `online`, so the
/// summary total always agrees with the per-node list.
pub fn online_count(nodes: &[NodeInfo]) -> u64 {
    nodes.iter().filter(|n| n.state == "online").count() as u64
}

/// A stable node identifier when the panel gives no numeric id: the name, or
/// the address, never the position in a list that can be reordered.
pub(crate) fn stable_node_id(
    id: Option<i64>,
    name: Option<&str>,
    address: Option<&str>,
) -> Option<String> {
    id.map(|v| v.to_string())
        .or_else(|| {
            name.filter(|n| !n.trim().is_empty())
                .map(|n| format!("name:{}", n.trim()))
        })
        .or_else(|| {
            address
                .filter(|a| !a.trim().is_empty())
                .map(|a| format!("addr:{}", a.trim()))
        })
}

/// Map an upstream node status word to IVM's states.
pub fn node_state(raw: &str) -> &'static str {
    match raw.to_ascii_lowercase().as_str() {
        "connected" | "healthy" | "online" | "active" => "online",
        "connecting" => "connecting",
        "error" | "unhealthy" | "disconnected" | "offline" => "offline",
        "disabled" => "disabled",
        "limited" => "limited",
        _ => "unknown",
    }
}

/// Short, single-line, redacted node message.
pub(crate) fn node_message(m: Option<String>) -> Option<String> {
    let m = m?;
    let t: String = m.split_whitespace().collect::<Vec<_>>().join(" ");
    if t.is_empty() {
        return None;
    }
    Some(crate::redact::redact(&t).chars().take(200).collect())
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Snapshot {
    pub version: Option<String>,
    pub core_version: Option<String>,
    pub core_running: Option<bool>,
    pub users: Users,
    pub online_window: Option<String>,
    pub traffic: Option<Traffic>,
    pub nodes: Option<Nodes>,
    pub remote_host: Option<RemoteHost>,
    /// Individual nodes, when the panel lists them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub node_list: Vec<NodeInfo>,
    /// What only a router reports.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub device: Option<mikrotik::Device>,
    /// Fields the panel did not provide in this read, with the reason.
    pub unavailable: Vec<String>,
}

/// A logged-in adapter session, reused across reads until it fails.
#[derive(Default)]
pub struct Session {
    pub cookie: Option<SecretString>,
    pub bearer: Option<SecretString>,
}

pub struct ReadOutcome {
    pub result: Result<Snapshot, PanelError>,
    pub ops: Vec<http::OpRecord>,
    pub latency_ms: f64,
}

/// Authenticate if needed, read once; on an expired session log in again
/// once (never a loop).
pub async fn read(
    kind: PanelKind,
    origin: &http::Origin,
    ca_pem: Option<&str>,
    creds: &Credentials,
    session: &mut Session,
    spec: Option<&generic::Spec>,
    allow_private: &[ipnet::IpNet],
) -> ReadOutcome {
    if kind == PanelKind::Mikrotik {
        return mikrotik::read_once(origin, ca_pem, creds, allow_private).await;
    }
    let t0 = Instant::now();
    if kind == PanelKind::Generic && spec.is_none() {
        return ReadOutcome {
            result: Err(PanelError::InvalidUrl(
                "the generic adapter needs a mapping".into(),
            )),
            ops: vec![],
            latency_ms: 0.0,
        };
    }
    let mut client = match http::Client::new(origin.clone(), ca_pem, kind.allowed()) {
        Ok(mut c) => {
            if let Some(s) = spec {
                c.get_paths = s.reads.clone();
            }
            c.allow_private = allow_private.to_vec();
            c
        }
        Err(e) => {
            return ReadOutcome {
                result: Err(e),
                ops: vec![],
                latency_ms: 0.0,
            };
        }
    };
    let mut result = Err(PanelError::SessionExpired);
    for attempt in 0..2 {
        let fresh = session.cookie.is_none() && session.bearer.is_none();
        if fresh {
            // Never replay an expired session's cookie or token into a new sign-in.
            client.cookie = None;
            client.bearer = None;
            client.api_header = None;
        }
        if fresh && let Err(e) = login(kind, &mut client, creds, session).await {
            result = Err(e);
            break;
        }
        client.cookie = session.cookie.clone();
        client.bearer = session.bearer.clone();
        if let Some(generic::Auth::Header { name }) = spec.map(|s| &s.auth) {
            client.api_header = client.bearer.take().map(|t| (name.clone(), t));
        } else if let Some(name) = kind.token_header() {
            client.api_header = client.bearer.take().map(|t| (name.to_string(), t));
        }
        result = match (kind, spec) {
            (PanelKind::ThreeXui | PanelKind::VpnUi, _) => xui::collect(&mut client).await,
            (PanelKind::Marzban, _) => marzban::collect(&mut client).await,
            (PanelKind::Generic, Some(s)) => generic::collect(&mut client, s).await,
            (PanelKind::AlirezaXui, _) => {
                xui::collect_routes(&mut client, &xui::ROUTES_ALIREZA).await
            }
            (PanelKind::XuiLegacy, _) => xui::collect_legacy(&mut client).await,
            (PanelKind::Rebecca, _) => marzban::collect_as(&mut client, "Rebecca").await,
            (PanelKind::Pasarguard, _) => fastapi::collect_pasarguard(&mut client).await,
            (PanelKind::Marzneshin, _) => fastapi::collect_marzneshin(&mut client).await,
            (PanelKind::Remnawave, _) => tokenapi::collect_remnawave(&mut client).await,
            (PanelKind::Hiddify, _) => tokenapi::collect_hiddify(&mut client).await,
            (PanelKind::SUi, _) => tokenapi::collect_sui(&mut client).await,
            (PanelKind::HUi, _) => tokenapi::collect_hui(&mut client).await,
            (PanelKind::Generic, None) => Err(PanelError::InvalidUrl("missing mapping".into())),
            (PanelKind::Mikrotik, _) => Err(PanelError::Refused("not an HTTP API".into())),
        };
        match &result {
            Err(PanelError::SessionExpired) if attempt == 0 && !fresh => {
                *session = Session::default();
            }
            Err(PanelError::SessionExpired) if matches!(creds, Credentials::Token(_)) => {
                result = Err(PanelError::BadCredentials);
                break;
            }
            _ => break,
        }
    }
    ReadOutcome {
        result,
        ops: std::mem::take(&mut client.log),
        latency_ms: http::elapsed_ms(t0),
    }
}

async fn login(
    kind: PanelKind,
    client: &mut http::Client,
    creds: &Credentials,
    session: &mut Session,
) -> Result<(), PanelError> {
    match (kind, creds) {
        (_, Credentials::Token(t)) => {
            session.bearer = Some(t.clone());
            Ok(())
        }
        (
            PanelKind::ThreeXui | PanelKind::AlirezaXui | PanelKind::XuiLegacy | PanelKind::VpnUi,
            Credentials::Password { username, password },
        ) => {
            session.cookie = Some(xui::login(client, username, password).await?);
            Ok(())
        }
        (PanelKind::Marzban | PanelKind::Rebecca, Credentials::Password { username, password }) => {
            session.bearer = Some(marzban::login(client, username, password).await?);
            Ok(())
        }
        (PanelKind::Pasarguard, Credentials::Password { username, password }) => {
            let t = fastapi::login(client, "api/admin/token", "PasarGuard", username, password);
            session.bearer = Some(t.await?);
            Ok(())
        }
        (PanelKind::Marzneshin, Credentials::Password { username, password }) => {
            let t = fastapi::login(client, "api/admins/token", "Marzneshin", username, password);
            session.bearer = Some(t.await?);
            Ok(())
        }
        (PanelKind::HUi, Credentials::Password { username, password }) => {
            session.bearer = Some(tokenapi::login_hui(client, username, password).await?);
            Ok(())
        }
        (
            PanelKind::Remnawave | PanelKind::Hiddify | PanelKind::SUi,
            Credentials::Password { .. },
        ) => Err(PanelError::InvalidUrl(
            "this panel is read with an API token".into(),
        )),
        (PanelKind::Mikrotik, _) => Err(PanelError::Refused("not an HTTP API".into())),
        (PanelKind::Generic, Credentials::Password { .. }) => Err(PanelError::InvalidUrl(
            "the generic adapter uses an API token".into(),
        )),
    }
}

/// Parse a JSON body, mapping malformed or unexpected shapes to schema drift.
/// Parse an optional sub-read: malformed data marks that metric unavailable
/// (the snapshot is then partial) instead of discarding the primary data.
pub(crate) fn opt_json<T: serde::de::DeserializeOwned>(
    body: &[u8],
    what: &str,
    unavailable: &mut Vec<String>,
) -> Option<T> {
    match json(body, what) {
        Ok(v) => Some(v),
        Err(e) => {
            unavailable.push(format!("{what}: partial, {e}"));
            None
        }
    }
}

pub(crate) fn json<T: serde::de::DeserializeOwned>(
    body: &[u8],
    what: &str,
) -> Result<T, PanelError> {
    serde_json::from_slice(body).map_err(|e| {
        PanelError::SchemaDrift(format!(
            "{what}: {}",
            e.to_string().chars().take(160).collect::<String>()
        ))
    })
}

// ------------------------------------------------------------------ storage

#[derive(Debug, Clone, Serialize)]
pub struct Panel {
    pub id: i64,
    pub kind: PanelKind,
    pub name: String,
    #[serde(skip)]
    pub origin: http::Origin,
    pub address: String,
    pub auth: AuthMode,
    #[serde(skip)]
    pub secret_id: String,
    #[serde(skip)]
    pub ca_pem: Option<String>,
    pub private_ca: bool,
    /// Generic adapter mapping (not secret).
    pub spec: Option<String>,
    pub enabled: bool,
    pub interval_s: u32,
    pub verified_version: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct StoredRead {
    pub ts_ms: i64,
    pub ok: bool,
    pub error_kind: Option<String>,
    pub detail: Option<String>,
    pub latency_ms: Option<f64>,
}

pub struct NewPanel {
    pub kind: PanelKind,
    pub name: String,
    pub url: String,
    pub ca_pem: Option<String>,
    pub interval_s: u32,
    pub creds: Credentials,
    /// Generic adapter mapping (JSON).
    pub spec: Option<String>,
}

impl NewPanel {
    /// The parsed mapping for the generic adapter.
    pub fn spec(&self) -> Result<Option<generic::Spec>, PanelError> {
        match (self.kind, self.spec.as_deref()) {
            (PanelKind::Generic, Some(t)) => generic::Spec::parse(t).map(Some),
            (PanelKind::Generic, None) => Err(PanelError::InvalidUrl(
                "the generic adapter needs a mapping".into(),
            )),
            _ => Ok(None),
        }
    }

    pub fn validate(&self) -> Result<http::Origin, PanelError> {
        self.spec()?;
        let n = self.name.trim();
        if n.is_empty() || n.chars().count() > 48 || n.chars().any(char::is_control) {
            return Err(PanelError::InvalidUrl(
                "name must be 1-48 printable characters".into(),
            ));
        }
        if !(30..=3600).contains(&self.interval_s) {
            return Err(PanelError::InvalidUrl(
                "refresh interval must be 30-3600 seconds".into(),
            ));
        }
        if !self.kind.auth_modes().contains(&self.creds.mode()) {
            return Err(PanelError::InvalidUrl("unsupported sign-in method".into()));
        }
        match &self.creds {
            Credentials::Password { username, password }
                if username.is_empty() || password.expose().is_empty() =>
            {
                return Err(PanelError::BadCredentials);
            }
            Credentials::Token(t) if t.expose().trim().is_empty() => {
                return Err(PanelError::BadCredentials);
            }
            _ => {}
        }
        if self.ca_pem.as_deref().is_some_and(|p| p.len() > 6 * 1024) {
            return Err(PanelError::InvalidUrl("CA file too large".into()));
        }
        let o = http::Origin::parse(&self.url)?;
        if self.kind == PanelKind::Mikrotik && o.base_path != "/" {
            return Err(PanelError::InvalidUrl(
                "enter only the host and the API-SSL port of the router".into(),
            ));
        }
        Ok(o)
    }
}

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error(transparent)]
    Sql(#[from] rusqlite::Error),
    #[error(transparent)]
    Secret(#[from] crate::secrets::SecretError),
    #[error("a panel named {0:?} already exists")]
    Duplicate(String),
}

/// Store a verified connection. Credentials are sealed before the row is
/// written; the secret and the row commit together.
pub fn add(
    db: &mut Db,
    key: &MasterKey,
    p: &NewPanel,
    origin: &http::Origin,
    version: Option<&str>,
    now: UnixMillis,
) -> Result<i64, StoreError> {
    atomic(db, |db| insert_panel(db, key, p, origin, version, now))
}

/// Run `f` inside a savepoint: everything it writes commits, or none of it.
fn atomic<T>(
    db: &mut Db,
    f: impl FnOnce(&mut Db) -> Result<T, StoreError>,
) -> Result<T, StoreError> {
    db.connection().execute_batch("SAVEPOINT panel_store")?;
    let r = f(db);
    let end = if r.is_ok() {
        "RELEASE panel_store"
    } else {
        "ROLLBACK TO panel_store; RELEASE panel_store"
    };
    db.connection().execute_batch(end)?;
    r
}

fn insert_panel(
    db: &mut Db,
    key: &MasterKey,
    p: &NewPanel,
    origin: &http::Origin,
    version: Option<&str>,
    now: UnixMillis,
) -> Result<i64, StoreError> {
    let exists: bool = db
        .connection()
        .query_row(
            "SELECT 1 FROM panels WHERE name = ?1",
            [p.name.trim()],
            |_| Ok(()),
        )
        .optional()?
        .is_some();
    if exists {
        return Err(StoreError::Duplicate(p.name.trim().into()));
    }
    let secret_id = format!("panel:{}", hex(&crate::secrets::random_bytes::<12>()?));
    SecretStore { key }.put(db, &secret_id, "panel-credentials", &p.creds.seal_text())?;
    let url = format!(
        "https://{}:{}{}",
        if origin.host.contains(':') {
            format!("[{}]", origin.host)
        } else {
            origin.host.clone()
        },
        origin.port,
        origin.base_path
    );
    db.connection().execute(
        "INSERT INTO panels(kind, name, base_url, auth, secret_id, ca_pem, enabled, interval_s, created_ms, verified_version, spec)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, 1, ?7, ?8, ?9, ?10)",
        params![
            p.kind.as_str(),
            p.name.trim(),
            url,
            p.creds.mode().as_str(),
            secret_id,
            p.ca_pem,
            p.interval_s,
            now.0,
            version,
            p.spec
        ],
    )?;
    Ok(db.connection().last_insert_rowid())
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

pub fn list(conn: &Connection) -> Result<Vec<Panel>, rusqlite::Error> {
    let mut st = conn.prepare(
        "SELECT id, kind, name, base_url, auth, secret_id, ca_pem, enabled, interval_s, verified_version, spec FROM panels ORDER BY id",
    )?;
    let rows = st.query_map([], |r| {
        Ok((
            r.get::<_, i64>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, String>(2)?,
            r.get::<_, String>(3)?,
            r.get::<_, String>(4)?,
            r.get::<_, String>(5)?,
            r.get::<_, Option<String>>(6)?,
            r.get::<_, i64>(7)? == 1,
            r.get::<_, i64>(8)?,
            r.get::<_, Option<String>>(9)?,
            r.get::<_, Option<String>>(10)?,
        ))
    })?;
    let mut out = Vec::new();
    for row in rows {
        let (id, kind, name, url, auth, secret_id, ca_pem, enabled, interval, ver, spec) = row?;
        let (Some(kind), Ok(origin)) = (PanelKind::parse(&kind), http::Origin::parse(&url)) else {
            continue;
        };
        out.push(Panel {
            id,
            kind,
            name,
            address: origin.display_masked(),
            origin,
            auth: if auth == "token" {
                AuthMode::Token
            } else {
                AuthMode::Password
            },
            secret_id,
            private_ca: ca_pem.is_some(),
            ca_pem,
            spec,
            enabled,
            interval_s: u32::try_from(interval).unwrap_or(300),
            verified_version: ver,
        });
    }
    Ok(out)
}

/// Store a verified connection together with its first reading: the sealed
/// secret, the panel row and the initial sample commit together or not at all.
pub fn add_with_first(
    db: &mut Db,
    key: &MasterKey,
    p: &NewPanel,
    origin: &http::Origin,
    version: Option<&str>,
    first: &ReadOutcome,
    now: UnixMillis,
) -> Result<i64, StoreError> {
    atomic(db, |db| {
        let id = insert_panel(db, key, p, origin, version, now)?;
        record(db.connection(), id, now, first)?;
        Ok(id)
    })
}

/// Remove the local connection and its sealed credentials. Nothing is sent
/// to the panel.
pub fn remove(db: &mut Db, id: i64) -> Result<bool, rusqlite::Error> {
    let tx = db.connection_mut().transaction()?;
    let secret: Option<String> = tx
        .query_row("SELECT secret_id FROM panels WHERE id = ?1", [id], |r| {
            r.get(0)
        })
        .optional()?;
    let Some(secret) = secret else {
        return Ok(false);
    };
    tx.execute("DELETE FROM node_locations WHERE panel_id = ?1", [id])?;
    tx.execute("DELETE FROM panels WHERE id = ?1", [id])?;
    tx.execute("DELETE FROM secrets WHERE id = ?1", [secret])?;
    tx.commit()?;
    Ok(true)
}

pub fn set_enabled(conn: &Connection, id: i64, on: bool) -> Result<bool, rusqlite::Error> {
    Ok(conn.execute(
        "UPDATE panels SET enabled = ?2 WHERE id = ?1",
        params![id, i64::from(on)],
    )? == 1)
}

/// Load the sealed credentials of a stored panel.
pub fn credentials(db: &Db, key: &MasterKey, p: &Panel) -> Result<Credentials, StoreError> {
    let s = SecretStore { key }.get(db, &p.secret_id)?;
    Credentials::unseal(&s).ok_or(StoreError::Secret(crate::secrets::SecretError::Decrypt {
        id: p.secret_id.clone(),
    }))
}

pub fn record(
    conn: &Connection,
    panel: i64,
    ts: UnixMillis,
    r: &ReadOutcome,
) -> Result<(), rusqlite::Error> {
    // A router: rates come from the reading before, and only the newest
    // reading keeps its long lists (the history of interfaces is in samples).
    let device = r.result.as_ref().ok().filter(|s| s.device.is_some());
    let mut before = None;
    let with_rates = match device {
        Some(s) => {
            let mut s = s.clone();
            before = last_good(conn, panel)?;
            mikrotik::rates(&mut s, before.as_ref(), ts.0);
            Some(s)
        }
        None => None,
    };
    let result = match &with_rates {
        Some(s) => Ok(s),
        None => r.result.as_ref(),
    };
    let (ok, kind, detail, snap) = match result {
        Ok(s) => (1, None, None, serde_json::to_string(s).ok()),
        Err(e) => (
            0,
            Some(e.kind()),
            Some(crate::redact::redact(&e.to_string()).into_owned()),
            None,
        ),
    };
    conn.execute(
        "INSERT OR REPLACE INTO panel_reads(panel_id, ts_ms, ok, error_kind, detail, latency_ms, snapshot)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        params![panel, ts.0, ok, kind, detail, r.latency_ms, snap],
    )?;
    if let Some((t, _)) = before.filter(|b| b.0 != ts.0) {
        conn.execute(
            "UPDATE panel_reads SET snapshot = json_remove(snapshot, '$.device.interfaces', '$.device.vpn') WHERE panel_id = ?1 AND ts_ms = ?2",
            params![panel, t],
        )?;
    }
    if let Ok(s) = result {
        conn.execute(
            "UPDATE panels SET verified_version = COALESCE(?2, verified_version) WHERE id = ?1",
            params![panel, s.version],
        )?;
        let mut st = conn.prepare_cached(
            "INSERT OR REPLACE INTO node_samples(panel_id, node_id, ts_ms, state, down_bps, up_bps, cpu_pct, mem_used, mem_total)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
        )?;
        for n in &s.node_list {
            st.execute(params![
                panel,
                n.id,
                ts.0,
                n.state,
                n.down_bps.map(|v| v as f64),
                n.up_bps.map(|v| v as f64),
                n.cpu_pct,
                n.mem_used.map(|v| v as f64),
                n.mem_total.map(|v| v as f64)
            ])?;
        }
        for i in s
            .device
            .iter()
            .flat_map(|d| &d.interfaces)
            .filter(|i| i.tracked)
        {
            st.execute(params![
                panel,
                mikrotik::sample_id(&i.name),
                ts.0,
                if i.state == "up" { "online" } else { "offline" },
                i.down_bps.map(|v| v as f64),
                i.up_bps.map(|v| v as f64),
                None::<f64>,
                None::<f64>,
                None::<f64>
            ])?;
        }
    }
    Ok(())
}

/// The newest successful snapshot and its time.
pub fn last_good(
    conn: &Connection,
    panel: i64,
) -> Result<Option<(i64, Snapshot)>, rusqlite::Error> {
    let row: Option<(i64, String)> = conn
        .query_row(
            "SELECT ts_ms, snapshot FROM panel_reads WHERE panel_id = ?1 AND ok = 1 ORDER BY ts_ms DESC LIMIT 1",
            [panel],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    Ok(row.and_then(|(t, s)| serde_json::from_str(&s).ok().map(|s| (t, s))))
}

pub fn recent_reads(
    conn: &Connection,
    panel: i64,
    n: u32,
) -> Result<Vec<StoredRead>, rusqlite::Error> {
    let mut st = conn.prepare(
        "SELECT ts_ms, ok, error_kind, detail, latency_ms FROM panel_reads WHERE panel_id = ?1 ORDER BY ts_ms DESC LIMIT ?2",
    )?;
    let mut v: Vec<StoredRead> = st
        .query_map(params![panel, n], |r| {
            Ok(StoredRead {
                ts_ms: r.get(0)?,
                ok: r.get::<_, i64>(1)? == 1,
                error_kind: r.get(2)?,
                detail: r.get(3)?,
                latency_ms: r.get(4)?,
            })
        })?
        .collect::<Result<_, _>>()?;
    v.reverse();
    Ok(v)
}

/// Correct an address copied from the browser into the API base the
/// adapter expects. Only the fragment and query are removed: the scheme,
/// host, port and the whole path stay, so credentials are never sent to a
/// different origin or path. See `suggest_base` for web-interface pages.
pub fn normalize_url(kind: PanelKind, url: &str) -> (String, Vec<&'static str>) {
    // Only changes that never alter which server path is addressed are made
    // automatically: the browser route after `#` and the query string are
    // never part of the API base. A path (even `/panel` or `/dashboard`) is
    // kept as typed: it can be a legitimate web base path or proxy prefix.
    let mut out = url.trim().to_string();
    let mut notes = Vec::new();
    if let Some(i) = out.find('#') {
        out.truncate(i);
        notes.push("removed the browser route after #");
    }
    if let Some(i) = out.find('?') {
        out.truncate(i);
        notes.push("removed the query string");
    }
    if kind == PanelKind::Mikrotik
        && let Some(host) = out
            .strip_prefix("https://")
            .map(|h| h.trim_end_matches('/'))
        && !host.is_empty()
        && !host.contains('/')
        && (host.ends_with(']') || !host.contains(':'))
    {
        out = format!("https://{host}:{}", mikrotik::PORT);
        notes.push("added the API-SSL port 8729");
    }
    (out, notes)
}

/// A suggested API base when the address ends with a known web-interface
/// page of this panel type (only a trailing suffix; everything before it,
/// such as a custom base path or proxy prefix, is kept). The caller must ask
/// before using it: `/panel/` can also be an operator's own base path.
pub fn suggest_base(kind: PanelKind, url: &str) -> Option<(String, &'static str)> {
    let rest = url.strip_prefix("https://")?;
    let slash = rest.find('/')?;
    let (authority, path) = (&rest[..slash], rest[slash..].trim_end_matches('/'));
    let suffixes: &[&str] = match kind {
        PanelKind::Pasarguard | PanelKind::Marzban | PanelKind::Marzneshin | PanelKind::Rebecca => {
            &["/dashboard", "/dashboard/login"]
        }
        PanelKind::ThreeXui | PanelKind::AlirezaXui | PanelKind::VpnUi => &[
            "/panel",
            "/panel/inbounds",
            "/panel/settings",
            "/panel/xray",
            "/panel/clients",
        ],
        PanelKind::XuiLegacy => &["/xui", "/xui/inbounds", "/xui/setting"],
        _ => &[],
    };
    let lower = path.to_ascii_lowercase();
    let s = suffixes
        .iter()
        .filter(|s| lower.ends_with(*s))
        .max_by_key(|s| s.len())?;
    let base = &path[..path.len() - s.len()];
    let note = if s.starts_with("/dashboard") {
        "ends with /dashboard (the web interface); the API is usually one level up"
    } else {
        "ends with a web-interface page; the API base is usually the part before it"
    };
    Some((format!("https://{authority}{base}/"), note))
}

/// One stored read with its snapshot, for history views.
pub struct HistoryPoint {
    pub ts_ms: i64,
    pub ok: bool,
    pub latency_ms: Option<f64>,
    pub error_kind: Option<String>,
    pub snapshot: Option<Snapshot>,
}

pub fn history(
    conn: &Connection,
    panel: i64,
    from_ms: i64,
) -> Result<Vec<HistoryPoint>, rusqlite::Error> {
    let mut st = conn.prepare(
        "SELECT ts_ms, ok, latency_ms, error_kind, snapshot FROM panel_reads
         WHERE panel_id = ?1 AND ts_ms >= ?2 ORDER BY ts_ms",
    )?;
    st.query_map(params![panel, from_ms], |r| {
        let snap: Option<String> = r.get(4)?;
        Ok(HistoryPoint {
            ts_ms: r.get(0)?,
            ok: r.get::<_, i64>(1)? == 1,
            latency_ms: r.get(2)?,
            error_kind: r.get(3)?,
            snapshot: snap.and_then(|s| serde_json::from_str(&s).ok()),
        })
    })?
    .collect()
}

/// A node state change seen between two successful panel reads.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct NodeChange {
    pub ts_ms: i64,
    pub from: String,
    pub to: String,
}

/// Per-node history derived from successful reads only: a failed panel read
/// says nothing about its nodes, so it neither counts as downtime nor
/// breaks a node's state run.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct NodeHistory {
    pub id: String,
    pub name: String,
    pub state: String,
    /// Share of observations with the node online, 0-100.
    pub availability: Option<f64>,
    pub observations: usize,
    pub last_online_ms: Option<i64>,
    pub changed_ms: Option<i64>,
    /// Start of the current non-online run, if the node is not online.
    pub down_since_ms: Option<i64>,
    /// Observed offline time in the window (between observations).
    pub downtime_ms: i64,
    pub changes: Vec<NodeChange>,
    /// Present in the newest read.
    pub present: bool,
}

pub fn node_history(points: &[HistoryPoint]) -> Vec<NodeHistory> {
    let mut map: Vec<NodeHistory> = Vec::new();
    let mut prev_ts: HashMap<String, i64> = HashMap::new();
    let mut newest_ids: Vec<String> = Vec::new();
    for p in points.iter().filter(|p| p.ok) {
        let Some(s) = &p.snapshot else { continue };
        newest_ids = s.node_list.iter().map(|n| n.id.clone()).collect();
        for n in &s.node_list {
            let i = match map.iter().position(|h| h.id == n.id) {
                Some(i) => i,
                None => {
                    map.push(NodeHistory {
                        id: n.id.clone(),
                        name: n.name.clone(),
                        state: n.state.clone(),
                        availability: None,
                        observations: 0,
                        last_online_ms: None,
                        changed_ms: None,
                        down_since_ms: None,
                        downtime_ms: 0,
                        changes: Vec::new(),
                        present: false,
                    });
                    map.len() - 1
                }
            };
            let h = &mut map[i];
            h.name.clone_from(&n.name);
            let online = n.state == "online";
            if h.observations > 0 && h.state != n.state {
                h.changes.push(NodeChange {
                    ts_ms: p.ts_ms,
                    from: h.state.clone(),
                    to: n.state.clone(),
                });
                h.changed_ms = Some(p.ts_ms);
            }
            if let Some(t) = prev_ts.get(&n.id)
                && h.state != "online"
                && h.state != "disabled"
            {
                h.downtime_ms += p.ts_ms - t;
            }
            if online {
                h.last_online_ms = Some(p.ts_ms);
                h.down_since_ms = None;
            } else if h.down_since_ms.is_none() && n.state != "disabled" {
                h.down_since_ms = Some(p.ts_ms);
            }
            h.state.clone_from(&n.state);
            let up = h.availability.unwrap_or(0.0) * h.observations as f64 / 100.0
                + f64::from(u8::from(online));
            h.observations += 1;
            h.availability = Some(up / h.observations as f64 * 100.0);
            prev_ts.insert(n.id.clone(), p.ts_ms);
        }
    }
    for h in &mut map {
        h.present = newest_ids.contains(&h.id);
        if h.changes.len() > 50 {
            h.changes.drain(..h.changes.len() - 50);
        }
    }
    map
}

/// Keep 31 days of read records and node samples (30 full days to inspect).
pub fn prune(conn: &Connection, now: UnixMillis) -> Result<usize, rusqlite::Error> {
    Ok(conn.execute(
        "DELETE FROM panel_reads WHERE ts_ms < ?1",
        [now.0 - 31 * 86_400_000],
    )? + conn.execute(
        "DELETE FROM node_samples WHERE ts_ms < ?1",
        [now.0 - 31 * 86_400_000],
    )?)
}

// ------------------------------------------------------------------ runner

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Back-off after consecutive failures: interval x 2^n, capped at one hour.
pub fn backoff(interval_s: u32, failures: u32) -> Duration {
    let base = u64::from(interval_s.max(30));
    Duration::from_secs((base << failures.min(6)).min(3600).max(base))
}

static PERSIST: Mutex<Option<HashMap<i64, (i64, String)>>> = Mutex::new(None);
/// Operator "Sync now" requests: panel id -> time requested (ms).
static SYNC: Mutex<Option<HashMap<i64, i64>>> = Mutex::new(None);
/// One manual read per panel per this many milliseconds, at most.
pub const SYNC_MIN_GAP_MS: i64 = 30_000;
static LAST_SYNC: Mutex<Option<HashMap<i64, i64>>> = Mutex::new(None);

/// Ask the collector to read `panel` at its next dispatch (within seconds).
/// Returns the milliseconds to wait when a manual read happened too
/// recently; a panel is never read more often than this on request.
pub fn request_sync(panel: i64, now: UnixMillis) -> Result<(), i64> {
    let mut last = lock(&LAST_SYNC);
    let last = last.get_or_insert_with(HashMap::new);
    if let Some(t) = last.get(&panel)
        && now.0 - t < SYNC_MIN_GAP_MS
    {
        return Err(SYNC_MIN_GAP_MS - (now.0 - t));
    }
    last.insert(panel, now.0);
    lock(&SYNC)
        .get_or_insert_with(HashMap::new)
        .insert(panel, now.0);
    Ok(())
}

fn take_sync(panel: i64) -> bool {
    lock(&SYNC)
        .as_mut()
        .is_some_and(|m| m.remove(&panel).is_some())
}

fn note_persist(panel: i64, err: Option<String>) {
    let mut m = lock(&PERSIST);
    let m = m.get_or_insert_with(HashMap::new);
    match err {
        Some(e) => {
            m.insert(panel, (UnixMillis::now().0, e));
        }
        None => {
            m.remove(&panel);
        }
    }
}

/// The last failure to save a reading of `panel`, if the newest attempt failed:
/// (time in ms, sanitized message).
pub fn persist_error(panel: i64) -> Option<(i64, String)> {
    lock(&PERSIST).as_ref().and_then(|m| m.get(&panel).cloned())
}

#[derive(Default)]
struct PanelState {
    session: Session,
    next_due: Option<Instant>,
    failures: u32,
    running: bool,
}

/// Reads each enabled panel on its own schedule in its own task, so one slow
/// or unreachable panel cannot delay another. Sessions live only in memory;
/// after a restart the first read logs in again.
pub struct PanelRunner {
    db: Arc<Mutex<Db>>,
    key: Arc<MasterKey>,
    state: Mutex<HashMap<i64, Arc<tokio::sync::Mutex<PanelState>>>>,
    shutdown: tokio_util::sync::CancellationToken,
}

impl PanelRunner {
    pub fn new(
        db: Arc<Mutex<Db>>,
        key: Arc<MasterKey>,
        shutdown: tokio_util::sync::CancellationToken,
    ) -> Arc<Self> {
        Arc::new(Self {
            db,
            key,
            state: Mutex::new(HashMap::new()),
            shutdown,
        })
    }

    pub fn job(self: Arc<Self>) -> crate::runtime::JobFn {
        Arc::new(move |_ctx: crate::runtime::JobCtx| {
            let me = self.clone();
            Box::pin(async move { me.dispatch().await })
        })
    }

    async fn dispatch(self: Arc<Self>) -> Result<(), crate::runtime::JobError> {
        let db = self.db.clone();
        let panels = tokio::task::spawn_blocking(move || list(lock(&db).connection()))
            .await
            .map_err(|e| crate::runtime::JobError(e.to_string()))?
            .map_err(|e| crate::runtime::JobError(e.to_string()))?;
        let ids: Vec<i64> = panels.iter().map(|p| p.id).collect();
        lock(&self.state).retain(|id, _| ids.contains(id));
        for p in panels.into_iter().filter(|p| p.enabled) {
            let st = lock(&self.state).entry(p.id).or_default().clone();
            let Ok(mut g) = st.clone().try_lock_owned() else {
                continue;
            };
            if g.running {
                continue;
            }
            let forced = take_sync(p.id);
            if !forced && g.next_due.is_some_and(|d| Instant::now() < d) {
                continue;
            }
            // First sight of this panel (start-up or just added): respect the
            // interval from its last stored read instead of reading at once.
            if !forced && g.next_due.is_none() {
                let db = self.db.clone();
                let id = p.id;
                let last = tokio::task::spawn_blocking(move || {
                    recent_reads(lock(&db).connection(), id, 1)
                })
                .await
                .ok()
                .and_then(Result::ok)
                .and_then(|v| v.last().map(|r| r.ts_ms));
                if let Some(ts) = last {
                    let age = u64::try_from(UnixMillis::now().0 - ts).unwrap_or(0);
                    let interval = u64::from(p.interval_s) * 1000;
                    if age < interval {
                        g.next_due = Some(Instant::now() + Duration::from_millis(interval - age));
                        continue;
                    }
                }
            }
            g.running = true;
            let me = self.clone();
            tokio::spawn(async move {
                let db = me.db.clone();
                let key = me.key.clone();
                let p2 = p.clone();
                let creds = tokio::task::spawn_blocking(move || credentials(&lock(&db), &key, &p2))
                    .await
                    .ok()
                    .and_then(Result::ok);
                let spec = p.spec.as_deref().and_then(|t| generic::Spec::parse(t).ok());
                let approved = crate::subs::env_from(lock(&me.db).connection()).allow_private;
                let outcome = match creds {
                    Some(c) => tokio::select! {
                        () = me.shutdown.cancelled() => None,
                        o = read(p.kind, &p.origin, p.ca_pem.as_deref(), &c, &mut g.session, spec.as_ref(), &approved) => Some(o),
                    },
                    None => Some(ReadOutcome {
                        result: Err(PanelError::Refused(
                            "stored credentials cannot be opened".into(),
                        )),
                        ops: vec![],
                        latency_ms: 0.0,
                    }),
                };
                if let Some(o) = outcome {
                    let ok = o.result.is_ok();
                    if let Err(e) = &o.result {
                        tracing::warn!(panel = %p.name, kind = e.kind(), "panel read failed");
                    }
                    let db = me.db.clone();
                    let id = p.id;
                    let saved = tokio::task::spawn_blocking(move || {
                        record(lock(&db).connection(), id, UnixMillis::now(), &o)
                    })
                    .await;
                    // A reading that could not be saved is not a success: the
                    // previous good data stays, the error is shown, and the
                    // next attempt backs off like any failure.
                    let saved = match saved {
                        Ok(Ok(())) => Ok(()),
                        Ok(Err(e)) => Err(crate::redact::redact(&e.to_string()).into_owned()),
                        Err(_) => Err("the storage task stopped".to_string()),
                    };
                    let ok = ok && saved.is_ok();
                    note_persist(id, saved.as_ref().err().cloned());
                    if let Err(e) = &saved {
                        tracing::warn!(panel = %p.name, "saving a panel reading failed: {e}");
                    }
                    g.failures = if ok { 0 } else { g.failures + 1 };
                    let wait = if ok {
                        Duration::from_secs(u64::from(p.interval_s))
                    } else {
                        backoff(p.interval_s, g.failures)
                    };
                    g.next_due = Some(Instant::now() + wait);
                }
                g.running = false;
            });
        }
        Ok(())
    }
}

#[cfg(test)]
fn http_form_for_tests(s: &str) -> String {
    http::form_encode(s)
}

#[cfg(test)]
mod tests;
