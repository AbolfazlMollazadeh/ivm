//! Read-only adapters: Remnawave, Hiddify Manager and S-UI.
//!
//! Remnawave (remnawave/backend at 6853666, 2026-11-14; `libs/contract`):
//! * POST api/auth/login exchanges username/password for response.accessToken.
//!   Both that session token and operator-provided API tokens are sent as
//!   `Authorization: Bearer` (JWT strategy, `fromAuthHeaderAsBearerToken`).
//! * `GET api/system/stats`: memory, uptime, `users.statusCounts`
//!   (ACTIVE, DISABLED, LIMITED, EXPIRED), `users.totalUsers`,
//!   `onlineStats.onlineNow` (online in the last 30 seconds).
//! * `GET api/nodes`: `{response: [{isConnected, isDisabled, ...}]}`.
//!
//! Hiddify Manager (hiddify/HiddifyPanel at 256a7aa, 2026-12-16):
//! * The address must include the admin proxy path; the admin UUID is the
//!   API key, sent in the `Hiddify-API-Key` header.
//! * `GET api/v2/admin/server_status/`: `usage_history.total.users`,
//!   `usage_history.m5.online` (online in the last 5 minutes); host stats
//!   under `stats.system` only for the super admin.
//!
//! S-UI (alireza0/s-ui at 83b8ee7, 2026-12-19; `api/apiV2Handler.go`):
//! * API token created in the panel, sent in the `Token` header (`apiv2`).
//! * `GET apiv2/status?r=cpu,mem,sbd`: CPU %, memory, sing-box state.
//! * `GET apiv2/onlines`: names of users with traffic in the last stats
//!   cycle (10 s); IVM counts them and keeps no names.

use std::collections::HashMap;

use serde::Deserialize;

use super::http::{Allowed, Body, Client};
use super::{Nodes, PanelError, RemoteHost, Snapshot, Users, json};

pub const ALLOWED_REMNAWAVE: &[Allowed] = &[
    Allowed {
        method: "POST",
        path: "api/auth/login",
        semantics: "sign in with username and password",
    },
    Allowed {
        method: "GET",
        path: "api/system/stats",
        semantics: "read system and user statistics (scope stats:read)",
    },
    Allowed {
        method: "GET",
        path: "api/nodes",
        semantics: "read node connection state",
    },
];

pub const ALLOWED_HIDDIFY: &[Allowed] = &[Allowed {
    method: "GET",
    path: "api/v2/admin/server_status/",
    semantics: "read user totals, recent online counts and (super admin) host stats",
}];

pub const ALLOWED_SUI: &[Allowed] = &[
    Allowed {
        method: "GET",
        path: "apiv2/status?r=cpu,mem,sbd",
        semantics: "read CPU, memory and sing-box state",
    },
    Allowed {
        method: "GET",
        path: "apiv2/onlines",
        semantics: "read the online user list (only its length is kept)",
    },
];

fn first_status(s: u16, what: &str) -> Result<(), PanelError> {
    match s {
        200 => Ok(()),
        401 => Err(PanelError::BadCredentials),
        403 => Err(PanelError::Forbidden(what.into())),
        404 => Err(PanelError::Unsupported(format!(
            "no {what} endpoint at this address"
        ))),
        s => Err(PanelError::Transport(format!("{what} answered HTTP {s}"))),
    }
}

fn pct(used: Option<f64>, total: Option<f64>) -> Option<f64> {
    match (used, total) {
        (Some(u), Some(t)) if t > 0.0 && u.is_finite() => Some(u / t * 100.0),
        _ => None,
    }
}

// ---------------------------------------------------------------- Remnawave

#[derive(Deserialize)]
struct RwEnvelope<T> {
    response: T,
}

#[derive(Deserialize)]
struct RwStats {
    memory: Option<RwMem>,
    users: RwUsers,
    #[serde(rename = "onlineStats")]
    online: Option<RwOnline>,
}

#[derive(Deserialize)]
struct RwMem {
    total: Option<f64>,
    used: Option<f64>,
}

#[derive(Deserialize)]
struct RwUsers {
    #[serde(rename = "statusCounts")]
    status_counts: HashMap<String, u64>,
    #[serde(rename = "totalUsers")]
    total_users: u64,
}

#[derive(Deserialize)]
struct RwOnline {
    #[serde(rename = "onlineNow")]
    online_now: u64,
}

/// Remnawave node fields read for monitoring and location; nothing else.
#[derive(Deserialize)]
struct RwNode {
    uuid: Option<String>,
    name: Option<String>,
    address: Option<String>,
    #[serde(rename = "isConnected")]
    is_connected: bool,
    #[serde(rename = "isConnecting", default)]
    is_connecting: bool,
    #[serde(rename = "isDisabled", default)]
    is_disabled: bool,
    #[serde(rename = "countryCode")]
    country_code: Option<String>,
    #[serde(rename = "xrayVersion")]
    xray_version: Option<String>,
}

pub async fn login_remnawave(
    c: &mut Client,
    username: &str,
    password: &crate::redact::SecretString,
) -> Result<crate::redact::SecretString, PanelError> {
    #[derive(Deserialize)]
    struct Login {
        #[serde(rename = "accessToken")]
        token: String,
    }
    let r = c
        .send(
            "POST",
            "api/auth/login",
            Body::JsonFields(vec![
                ("username", crate::redact::SecretString::new(username)),
                ("password", password.clone()),
            ]),
        )
        .await?;
    if r.status.as_u16() != 201 {
        first_status(r.status.as_u16(), "Remnawave sign-in")?;
    }
    let reply: RwEnvelope<Login> = json(&r.body, "Remnawave sign-in")?;
    let token = reply.response.token;
    if token.is_empty() || !token.bytes().all(|b| b.is_ascii_graphic()) {
        return Err(PanelError::SchemaDrift(
            "Invalid Remnawave sign-in token".into(),
        ));
    }
    Ok(crate::redact::SecretString::new(token))
}

pub async fn collect_remnawave(c: &mut Client, cached_login: bool) -> Result<Snapshot, PanelError> {
    let r = c.send("GET", "api/system/stats", Body::Empty).await?;
    if cached_login && r.status.as_u16() == 401 {
        return Err(PanelError::SessionExpired);
    }
    first_status(r.status.as_u16(), "system statistics")?;
    let s: RwEnvelope<RwStats> = json(&r.body, "system statistics")?;
    let s = s.response;
    let get = |k: &str| s.users.status_counts.get(k).copied();
    let mut snap = Snapshot {
        users: Users {
            total: Some(s.users.total_users),
            active: get("ACTIVE"),
            disabled: get("DISABLED"),
            expired: get("EXPIRED"),
            limited: get("LIMITED"),
            on_hold: None,
            online: s.online.as_ref().map(|o| o.online_now),
        },
        online_window: s
            .online
            .as_ref()
            .map(|_| "online in the last 30 seconds (Remnawave onlineNow)".into()),
        ..Snapshot::default()
    };
    snap.remote_host = s.memory.as_ref().map(|m| RemoteHost {
        cpu_pct: None,
        mem_pct: pct(m.used, m.total),
        source: "reported by Remnawave about its own host (/api/system/stats)".into(),
        ..RemoteHost::default()
    });
    let r = c.send("GET", "api/nodes", Body::Empty).await?;
    match r.status.as_u16() {
        200 => 'arm: {
            let Some(n) =
                super::opt_json::<RwEnvelope<Vec<RwNode>>>(&r.body, "nodes", &mut snap.unavailable)
            else {
                break 'arm;
            };
            let total = n.response.len() as u64;
            snap.node_list = n
                .response
                .into_iter()
                .filter_map(|n| {
                    let id = n.uuid.clone().filter(|u| !u.is_empty()).or_else(|| {
                        super::stable_node_id(None, n.name.as_deref(), n.address.as_deref())
                    })?;
                    // Paused nodes are not offline; a node the panel cannot
                    // reach yet is connecting.
                    let state = if n.is_disabled {
                        "disabled"
                    } else if n.is_connected {
                        "online"
                    } else if n.is_connecting {
                        "connecting"
                    } else {
                        "offline"
                    };
                    Some(super::NodeInfo {
                        name: n.name.clone().unwrap_or_else(|| id.clone()),
                        id,
                        state: state.into(),
                        address: n.address.filter(|a| !a.trim().is_empty()),
                        core_version: n.xray_version.filter(|v| !v.is_empty()),
                        country: n
                            .country_code
                            .filter(|c| {
                                c.len() == 2
                                    && c.chars().all(|c| c.is_ascii_alphabetic())
                                    && c != "XX"
                            })
                            .map(|c| c.to_ascii_uppercase()),
                        ..super::NodeInfo::default()
                    })
                })
                .collect();
            snap.nodes = Some(Nodes {
                total,
                connected: super::online_count(&snap.node_list),
            });
        }
        401 => return Err(PanelError::BadCredentials),
        403 => snap
            .unavailable
            .push("nodes: the API token lacks the nodes read scope".into()),
        404 | 405 => snap
            .unavailable
            .push("nodes: not exposed by this release".into()),
        s => snap
            .unavailable
            .push(format!("nodes: partial, the panel answered HTTP {s}")),
    }
    for f in [
        "on_hold: Remnawave has no on-hold status",
        "cpu: Remnawave reports core count only",
        "traffic: lifetime bytes are reported as text per node set; not mapped",
        "panel version: not reported by these endpoints",
    ] {
        snap.unavailable.push(f.into());
    }
    Ok(snap)
}

// ------------------------------------------------------------------ Hiddify

#[derive(Deserialize)]
struct HdStatus {
    #[serde(default)]
    stats: HdStats,
    usage_history: HdHistory,
}

#[derive(Deserialize, Default)]
struct HdStats {
    system: Option<HdSystem>,
}

#[derive(Deserialize)]
struct HdSystem {
    cpu_percent: Option<f64>,
    ram_used: Option<f64>,
    ram_total: Option<f64>,
}

#[derive(Deserialize)]
struct HdHistory {
    m5: HdBucket,
    total: HdTotal,
}

#[derive(Deserialize)]
struct HdBucket {
    online: u64,
}

#[derive(Deserialize)]
struct HdTotal {
    users: u64,
}

pub async fn collect_hiddify(c: &mut Client) -> Result<Snapshot, PanelError> {
    let r = c
        .send("GET", "api/v2/admin/server_status/", Body::Empty)
        .await?;
    first_status(r.status.as_u16(), "server status")?;
    let s: HdStatus = json(&r.body, "server status")?;
    let mut snap = Snapshot {
        users: Users {
            total: Some(s.usage_history.total.users),
            online: Some(s.usage_history.m5.online),
            ..Users::default()
        },
        online_window: Some("online in the last 5 minutes (Hiddify usage_history.m5)".into()),
        ..Snapshot::default()
    };
    match s.stats.system {
        Some(h) => {
            snap.remote_host = Some(RemoteHost {
                cpu_pct: h.cpu_percent.filter(|v| v.is_finite()),
                mem_pct: pct(h.ram_used, h.ram_total),
                source: "reported by Hiddify about its own host (server_status)".into(),
                ..RemoteHost::default()
            })
        }
        None => snap
            .unavailable
            .push("host resources: shown to the super admin only".into()),
    }
    for f in [
        "active, disabled, expired, limited, on_hold: not in this endpoint",
        "traffic: Hiddify reports daily usage totals, not up/down counters",
        "nodes, panel version: not in this endpoint",
    ] {
        snap.unavailable.push(f.into());
    }
    Ok(snap)
}

// --------------------------------------------------------------------- S-UI

#[derive(Deserialize)]
struct SuiMsg<T> {
    success: bool,
    obj: Option<T>,
}

#[derive(Deserialize)]
struct SuiStatus {
    cpu: Option<f64>,
    mem: Option<SuiUsage>,
    sbd: Option<SuiSbd>,
}

#[derive(Deserialize)]
struct SuiUsage {
    current: Option<f64>,
    total: Option<f64>,
}

#[derive(Deserialize)]
struct SuiSbd {
    running: Option<bool>,
}

#[derive(Deserialize)]
struct SuiOnlines {
    #[serde(default)]
    user: Option<Vec<serde_json::Value>>,
}

pub async fn collect_sui(c: &mut Client) -> Result<Snapshot, PanelError> {
    let r = c
        .send("GET", "apiv2/status?r=cpu,mem,sbd", Body::Empty)
        .await?;
    first_status(r.status.as_u16(), "status")?;
    let m: SuiMsg<SuiStatus> = json(&r.body, "status")?;
    // An unknown or deleted token is answered 200 with success=false.
    let Some(st) = m.obj.filter(|_| m.success) else {
        return Err(PanelError::BadCredentials);
    };
    let mut snap = Snapshot {
        remote_host: Some(RemoteHost {
            cpu_pct: st.cpu.filter(|v| v.is_finite()),
            mem_pct: st.mem.as_ref().and_then(|m| pct(m.current, m.total)),
            source: "reported by S-UI about its own host (apiv2/status)".into(),
            ..RemoteHost::default()
        }),
        core_running: st.sbd.and_then(|s| s.running),
        ..Snapshot::default()
    };
    let r = c.send("GET", "apiv2/onlines", Body::Empty).await?;
    first_status(r.status.as_u16(), "online list")?;
    let m: SuiMsg<SuiOnlines> = json(&r.body, "online list")?;
    if !m.success {
        return Err(PanelError::BadCredentials);
    }
    // S-UI (Go) serialises an empty online list as `"user": null`, so a null
    // list inside the object is zero; a missing object is unknown, not zero.
    match m.obj {
        Some(o) => {
            snap.users.online = Some(o.user.map_or(0, |u| u.len() as u64));
            snap.online_window =
                Some("users with traffic in the last 10-second stats cycle (S-UI)".into());
        }
        None => snap
            .unavailable
            .push("online: partial, the online list had no data object".into()),
    }
    snap.unavailable.push(
        "user totals and status counts: only exposed with client credentials, which IVM does not request"
            .into(),
    );
    snap.unavailable
        .push("traffic, nodes, panel version: not read".into());
    Ok(snap)
}

// -------------------------------------------------------------------- H-UI

/// H-UI (jonssonyan/h-ui at 05f51b4, 2026-11-07; `router/`, `controller/`,
/// `model/vo`): every answer is HTTP 200 with `{code, type, message, data}`,
/// `code` 20000 on success. Sign-in `POST hui/auth/login` with JSON
/// `{username, pass}` returns `data.accessToken` (Bearer). Reads:
/// `GET hui/monitor/monitorSystem` (CPU, memory, disk %, H-UI version) and
/// `GET hui/monitor/monitorHysteria2` (`userTotal` = users online now per
/// Hysteria2's traffic-stats API, `version`, `running`).
pub const ALLOWED_HUI: &[Allowed] = &[
    Allowed {
        method: "POST",
        path: "hui/auth/login",
        semantics: "sign-in (controller/account.go Login); issues a token only",
    },
    Allowed {
        method: "GET",
        path: "hui/monitor/monitorSystem",
        semantics: "read panel host CPU, memory and version",
    },
    Allowed {
        method: "GET",
        path: "hui/monitor/monitorHysteria2",
        semantics: "read Hysteria2 state and online user count",
    },
];

#[derive(Deserialize)]
struct HuiResult<T> {
    code: i64,
    data: Option<T>,
}

#[derive(Deserialize)]
struct HuiJwt {
    #[serde(rename = "accessToken")]
    access_token: String,
}

#[derive(Deserialize)]
struct HuiSystem {
    #[serde(rename = "huiVersion")]
    version: Option<String>,
    #[serde(rename = "cpuPercent")]
    cpu: Option<f64>,
    #[serde(rename = "memPercent")]
    mem: Option<f64>,
}

#[derive(Deserialize)]
struct HuiHy2 {
    #[serde(rename = "userTotal")]
    user_total: Option<u64>,
    version: Option<String>,
    running: Option<bool>,
}

const HUI_OK: i64 = 20000;
const HUI_UNAUTHORIZED: i64 = 50401;
const HUI_FORBIDDEN: i64 = 50403;

/// H-UI answers HTTP 200 with an envelope code, but a reverse proxy or an
/// expired JWT filter can answer with a plain HTTP status first.
fn hui_http(status: u16, what: &str) -> Result<(), PanelError> {
    match status {
        200 => Ok(()),
        401 => Err(PanelError::SessionExpired),
        403 => Err(PanelError::Forbidden(what.into())),
        404 => Err(PanelError::Unsupported(format!(
            "{what}: not found at this address; check the web context path"
        ))),
        s => Err(PanelError::Transport(format!("{what} answered HTTP {s}"))),
    }
}

fn hui_code(code: i64, what: &str) -> Result<(), PanelError> {
    match code {
        HUI_OK => Ok(()),
        HUI_UNAUTHORIZED => Err(PanelError::SessionExpired),
        HUI_FORBIDDEN => Err(PanelError::Forbidden(what.into())),
        _ => Err(PanelError::SchemaDrift(format!(
            "{what}: panel error code {code}"
        ))),
    }
}

pub async fn login_hui(
    c: &mut Client,
    username: &str,
    password: &crate::redact::SecretString,
) -> Result<crate::redact::SecretString, PanelError> {
    let r = c
        .send(
            "POST",
            "hui/auth/login",
            Body::JsonFields(vec![
                ("username", crate::redact::SecretString::new(username)),
                ("pass", password.clone()),
            ]),
        )
        .await?;
    match r.status.as_u16() {
        200 => {}
        404 => {
            return Err(PanelError::Unsupported(
                "no H-UI sign-in at this address; check the web context path".into(),
            ));
        }
        s => return Err(PanelError::Transport(format!("sign-in answered HTTP {s}"))),
    }
    let res: HuiResult<HuiJwt> = json(&r.body, "sign-in")?;
    match (res.code, res.data) {
        (HUI_OK, Some(j)) if !j.access_token.is_empty() => {
            Ok(crate::redact::SecretString::new(&j.access_token))
        }
        (HUI_OK, _) => Err(PanelError::SchemaDrift("sign-in without a token".into())),
        _ => Err(PanelError::BadCredentials),
    }
}

pub async fn collect_hui(c: &mut Client) -> Result<Snapshot, PanelError> {
    let r = c
        .send("GET", "hui/monitor/monitorSystem", Body::Empty)
        .await?;
    hui_http(r.status.as_u16(), "system monitor")?;
    let res: HuiResult<HuiSystem> = json(&r.body, "system monitor")?;
    hui_code(res.code, "system monitor")?;
    let sys = res
        .data
        .ok_or_else(|| PanelError::SchemaDrift("system monitor without data".into()))?;
    let mut snap = Snapshot {
        version: sys.version.filter(|v| !v.is_empty()),
        remote_host: Some(RemoteHost {
            cpu_pct: sys.cpu.filter(|v| v.is_finite()),
            mem_pct: sys.mem.filter(|v| v.is_finite()),
            source: "reported by H-UI about its own host (monitorSystem)".into(),
            ..RemoteHost::default()
        }),
        ..Snapshot::default()
    };
    let r = c
        .send("GET", "hui/monitor/monitorHysteria2", Body::Empty)
        .await?;
    let hy2 = match r.status.as_u16() {
        // An older H-UI without the Hysteria2 monitor: the field is
        // unavailable, the panel itself answered.
        404 | 405 => Err(PanelError::SchemaDrift(
            "route not exposed by this release".into(),
        )),
        st => {
            hui_http(st, "Hysteria2 monitor")?;
            let res: HuiResult<HuiHy2> = json(&r.body, "Hysteria2 monitor")?;
            hui_code(res.code, "Hysteria2 monitor").map(|()| res.data)
        }
    };
    match hy2 {
        Ok(data) => {
            if let Some(h) = data {
                snap.users.online = h.user_total;
                snap.core_version = h.version.filter(|v| !v.is_empty());
                snap.core_running = h.running;
                if snap.users.online.is_some() {
                    snap.online_window =
                        Some("users online now (Hysteria2 traffic-stats API via H-UI)".into());
                }
            }
        }
        // The Hysteria2 stats API may be off or the core stopped: the field
        // is unavailable, the panel itself answered. Auth errors still fail.
        Err(PanelError::SchemaDrift(m)) => snap
            .unavailable
            .push(format!("online, core: {m} (Hysteria2 stats unavailable)")),
        Err(e) => return Err(e),
    }
    snap.unavailable
        .push("user totals and status counts, traffic, nodes: not read".into());
    Ok(snap)
}

#[cfg(test)]
mod status_tests {
    use super::*;

    #[test]
    fn hui_http_status_and_envelope_codes_are_distinct() {
        assert_eq!(hui_http(401, "x"), Err(PanelError::SessionExpired));
        assert!(matches!(hui_http(403, "x"), Err(PanelError::Forbidden(_))));
        assert!(matches!(
            hui_http(404, "x"),
            Err(PanelError::Unsupported(_))
        ));
        assert!(matches!(hui_http(502, "x"), Err(PanelError::Transport(_))));
        assert_eq!(hui_http(200, "x"), Ok(()));
        assert_eq!(
            hui_code(HUI_UNAUTHORIZED, "x"),
            Err(PanelError::SessionExpired)
        );
        assert!(matches!(
            hui_code(HUI_FORBIDDEN, "x"),
            Err(PanelError::Forbidden(_))
        ));
        // A token API: invalid token (401) vs missing endpoint (404).
        assert_eq!(first_status(401, "x"), Err(PanelError::BadCredentials));
        assert!(matches!(
            first_status(404, "x"),
            Err(PanelError::Unsupported(_))
        ));
    }
}
