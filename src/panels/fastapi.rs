//! PasarGuard and Marzneshin read-only adapters (FastAPI panels descended
//! from Marzban with their own, different admin APIs).
//!
//! PasarGuard (PasarGuard/panel, contract read from `app/routers` and
//! `app/models` at upstream commit 2b75db1, 2026-11-03):
//! * `POST api/admin/token`: OAuth2 password form, returns `access_token`.
//! * `GET api/system`: `SystemStats` = resource stats (version, uptime,
//!   memory, CPU) + user stats (`total_user`, `online_users` = online in the
//!   last 2 minutes, `active_users`, `on_hold_users`, `disabled_users`,
//!   `expired_users`, `limited_users`, `incoming_bandwidth`,
//!   `outgoing_bandwidth`).
//! * `GET api/nodes/simple`: id, name and status only (the full node list
//!   carries node API keys, which IVM never requests).
//!
//! Marzneshin (marzneshin/marzneshin at d3b25e2, 2025-10-03):
//! * `POST api/admins/token`: OAuth2 password form.
//! * `GET api/system/stats/users`: total, active, on_hold, expired, limited,
//!   online (`online_at` within the last 30 seconds).
//! * `GET api/system/stats/nodes`: total, healthy, unhealthy (sudo admins).

use serde::Deserialize;

use super::http::{Allowed, Body, Client};
use super::{
    NodeInfo, Nodes, PanelError, RemoteHost, Snapshot, Traffic, Users, json, node_state,
    online_count,
};
use crate::redact::SecretString;

pub const ALLOWED_PASARGUARD: &[Allowed] = &[
    Allowed {
        method: "POST",
        path: "api/admin/token",
        semantics: "OAuth2 password sign-in (app/routers/admin.py); issues a token only",
    },
    Allowed {
        method: "GET",
        path: "api/system",
        semantics: "read system resource and user statistics",
    },
    Allowed {
        method: "GET",
        path: "api/nodes/simple",
        semantics: "read node names and status only (no node keys)",
    },
    Allowed {
        method: "GET",
        path: "api/nodes/realtime_stats",
        semantics: "read per-node CPU, memory, throughput and uptime (no node keys)",
    },
];

pub const ALLOWED_MARZNESHIN: &[Allowed] = &[
    Allowed {
        method: "POST",
        path: "api/admins/token",
        semantics: "OAuth2 password sign-in (app/routes/admin.py); issues a token only",
    },
    Allowed {
        method: "GET",
        path: "api/system/stats/users",
        semantics: "read user counts by status",
    },
    Allowed {
        method: "GET",
        path: "api/system/stats/nodes",
        semantics: "read node health counts",
    },
];

#[derive(Deserialize)]
struct Token {
    access_token: String,
}

/// OAuth2 password form sign-in shared by both panels.
pub async fn login(
    c: &mut Client,
    path: &'static str,
    name: &str,
    username: &str,
    password: &SecretString,
) -> Result<SecretString, PanelError> {
    let r = c
        .send(
            "POST",
            path,
            Body::Form(vec![
                ("grant_type", SecretString::new("password")),
                ("username", SecretString::new(username)),
                ("password", password.clone()),
            ]),
        )
        .await?;
    match r.status.as_u16() {
        200 => {}
        401 | 403 | 422 => return Err(PanelError::BadCredentials),
        404 | 405 => {
            return Err(PanelError::Unsupported(format!(
                "the {name} sign-in endpoint is not at this address (HTTP {}); \
                 enter the panel's root address, without /dashboard/",
                r.status.as_u16()
            )));
        }
        s => return Err(PanelError::Transport(format!("sign-in answered HTTP {s}"))),
    }
    let t: Token = json(&r.body, "token")?;
    if t.access_token.is_empty() {
        return Err(PanelError::SchemaDrift("empty access token".into()));
    }
    Ok(SecretString::new(&t.access_token))
}

fn first_status(s: u16, what: &str) -> Result<(), PanelError> {
    match s {
        200 => Ok(()),
        401 => Err(PanelError::SessionExpired),
        403 => Err(PanelError::Forbidden(what.into())),
        404 => Err(PanelError::Unsupported(format!(
            "no {what} endpoint at this address"
        ))),
        s => Err(PanelError::Transport(format!("{what} answered HTTP {s}"))),
    }
}

#[derive(Deserialize)]
struct PgSystem {
    version: Option<String>,
    uptime_seconds: Option<u64>,
    disk_total: Option<u64>,
    disk_used: Option<u64>,
    mem_total: Option<u64>,
    mem_used: Option<u64>,
    cpu_usage: Option<f64>,
    total_user: u64,
    online_users: Option<u64>,
    active_users: Option<u64>,
    on_hold_users: Option<u64>,
    disabled_users: Option<u64>,
    expired_users: Option<u64>,
    limited_users: Option<u64>,
    incoming_bandwidth: Option<u64>,
    outgoing_bandwidth: Option<u64>,
}

#[derive(Deserialize)]
struct PgNodes {
    nodes: Vec<PgNode>,
}

#[derive(Deserialize)]
struct PgNode {
    id: i64,
    name: String,
    status: String,
    /// The node's own address as the panel stores it, when the release
    /// includes it in the simple listing. Never replaced by the panel's IP.
    #[serde(default)]
    address: Option<String>,
}

/// `NodeRealtimeStats` (app/models/stats.py).
#[derive(Deserialize)]
struct PgNodeStats {
    mem_total: Option<u64>,
    mem_used: Option<u64>,
    cpu_usage: Option<f64>,
    incoming_bandwidth_speed: Option<u64>,
    outgoing_bandwidth_speed: Option<u64>,
    uptime: Option<u64>,
}

pub async fn collect_pasarguard(c: &mut Client) -> Result<Snapshot, PanelError> {
    let r = c.send("GET", "api/system", Body::Empty).await?;
    first_status(r.status.as_u16(), "system statistics")?;
    let s: PgSystem = json(&r.body, "system")?;
    let mut snap = Snapshot {
        version: s.version.clone(),
        users: Users {
            total: Some(s.total_user),
            active: s.active_users,
            disabled: s.disabled_users,
            expired: s.expired_users,
            limited: s.limited_users,
            on_hold: s.on_hold_users,
            online: s.online_users,
        },
        online_window: s
            .online_users
            .map(|_| "online in the last 2 minutes (PasarGuard /api/system)".into()),
        ..Snapshot::default()
    };
    if let (Some(i), Some(o)) = (s.incoming_bandwidth, s.outgoing_bandwidth) {
        snap.traffic = Some(Traffic {
            up_bytes: i,
            down_bytes: o,
            scope: "PasarGuard system bandwidth counters (incoming = up, outgoing = down)".into(),
        });
    }
    let mem_pct = match (s.mem_used, s.mem_total) {
        (Some(u), Some(t)) if t > 0 => Some(u as f64 / t as f64 * 100.0),
        _ => None,
    };
    snap.remote_host = Some(RemoteHost {
        cpu_pct: s.cpu_usage.filter(|v| v.is_finite()),
        mem_pct,
        source: "reported by PasarGuard about its own host (/api/system)".into(),
        mem_used: s.mem_used,
        mem_total: s.mem_total,
        disk_used: s.disk_used,
        disk_total: s.disk_total,
        uptime_s: s.uptime_seconds,
    });
    let r = c.send("GET", "api/nodes/simple", Body::Empty).await?;
    match r.status.as_u16() {
        200 => 'arm: {
            let Some(n) = super::opt_json::<PgNodes>(&r.body, "nodes", &mut snap.unavailable)
            else {
                break 'arm;
            };
            snap.node_list = n
                .nodes
                .into_iter()
                .map(|n| NodeInfo {
                    id: n.id.to_string(),
                    name: n.name,
                    state: node_state(&n.status).into(),
                    address: n.address.filter(|a| !a.trim().is_empty()),
                    ..NodeInfo::default()
                })
                .collect();
            snap.nodes = Some(Nodes {
                total: snap.node_list.len() as u64,
                connected: online_count(&snap.node_list),
            });
        }
        401 => return Err(PanelError::SessionExpired),
        403 => snap
            .unavailable
            .push("nodes: this admin lacks the nodes read permission".into()),
        404 | 405 => snap
            .unavailable
            .push("nodes: not exposed by this release".into()),
        s => snap
            .unavailable
            .push(format!("nodes: partial, the panel answered HTTP {s}")),
    }
    if !snap.node_list.is_empty() {
        let r = c
            .send("GET", "api/nodes/realtime_stats", Body::Empty)
            .await?;
        match r.status.as_u16() {
            200 => 'arm: {
                let Some(stats) = super::opt_json::<
                    std::collections::HashMap<String, Option<PgNodeStats>>,
                >(
                    &r.body, "node statistics", &mut snap.unavailable
                ) else {
                    break 'arm;
                };
                for n in &mut snap.node_list {
                    if let Some(Some(st)) = stats.get(&n.id) {
                        n.cpu_pct = st.cpu_usage.filter(|v| v.is_finite());
                        n.mem_used = st.mem_used;
                        n.mem_total = st.mem_total;
                        // Incoming to the node = upload from users.
                        n.up_bps = st.incoming_bandwidth_speed;
                        n.down_bps = st.outgoing_bandwidth_speed;
                        n.uptime_s = st.uptime;
                    }
                }
            }
            401 => return Err(PanelError::SessionExpired),
            403 => snap
                .unavailable
                .push("node resources: this admin lacks the nodes stats permission".into()),
            404 | 405 => snap
                .unavailable
                .push("node resources: not exposed by this release".into()),
            s => snap
                .unavailable
                .push(format!("node resources: answered HTTP {s}")),
        }
    }
    snap.unavailable
        .push("core: PasarGuard has no single core state endpoint".into());
    Ok(snap)
}

#[derive(Deserialize)]
struct MzUsers {
    total: u64,
    active: Option<u64>,
    on_hold: Option<u64>,
    expired: Option<u64>,
    limited: Option<u64>,
    online: Option<u64>,
}

#[derive(Deserialize)]
struct MzNodes {
    total: u64,
    healthy: u64,
}

pub async fn collect_marzneshin(c: &mut Client) -> Result<Snapshot, PanelError> {
    let r = c.send("GET", "api/system/stats/users", Body::Empty).await?;
    first_status(r.status.as_u16(), "user statistics")?;
    let u: MzUsers = json(&r.body, "user statistics")?;
    let mut snap = Snapshot {
        users: Users {
            total: Some(u.total),
            active: u.active,
            disabled: None,
            expired: u.expired,
            limited: u.limited,
            on_hold: u.on_hold,
            online: u.online,
        },
        online_window: u
            .online
            .map(|_| "online in the last 30 seconds (Marzneshin)".into()),
        ..Snapshot::default()
    };
    snap.unavailable
        .push("disabled: Marzneshin does not report a disabled count".into());
    let r = c.send("GET", "api/system/stats/nodes", Body::Empty).await?;
    match r.status.as_u16() {
        200 => 'arm: {
            let Some(n) =
                super::opt_json::<MzNodes>(&r.body, "node statistics", &mut snap.unavailable)
            else {
                break 'arm;
            };
            snap.nodes = Some(Nodes {
                total: n.total,
                connected: n.healthy,
            });
        }
        401 => return Err(PanelError::SessionExpired),
        403 => snap
            .unavailable
            .push("nodes: node statistics need a sudo admin".into()),
        404 | 405 => snap
            .unavailable
            .push("nodes: not exposed by this release".into()),
        s => snap
            .unavailable
            .push(format!("nodes: partial, the panel answered HTTP {s}")),
    }
    for f in [
        "panel version: not reported by these endpoints",
        "traffic: Marzneshin reports traffic only as a dated series",
        "host resources: not exposed by Marzneshin",
    ] {
        snap.unavailable.push(f.into());
    }
    Ok(snap)
}
