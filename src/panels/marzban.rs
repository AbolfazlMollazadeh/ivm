//! Marzban (Gozargah/Marzban) read-only adapter.
//!
//! Contracts used (Marzban's OpenAPI document):
//! * `POST {base}api/admin/token`: OAuth2 password flow (form
//!   `grant_type=password`, `username`, `password`) returning a bearer
//!   `access_token`. Operators may instead paste an existing access token.
//! * `GET api/system`: version, CPU and memory of the panel host, user
//!   counts and cumulative bandwidth. Releases differ: `online_users` and
//!   the per-status counts exist only in newer releases and are optional.
//! * `GET api/core`: Xray core version and whether it started.
//! * `GET api/nodes`: node connection status (sudo admins only; a
//!   permission denial leaves the field unavailable).

use serde::Deserialize;

use super::http::{Allowed, Body, Client};
use super::{
    NodeInfo, Nodes, PanelError, RemoteHost, Snapshot, Traffic, Users, json, node_message,
    node_state, online_count, stable_node_id,
};
use crate::redact::SecretString;

pub const ALLOWED: &[Allowed] = &[
    Allowed {
        method: "POST",
        path: "api/admin/token",
        semantics: "documented OAuth2 password sign-in; issues a token only",
    },
    Allowed {
        method: "GET",
        path: "api/system",
        semantics: "read system and user statistics",
    },
    Allowed {
        method: "GET",
        path: "api/core",
        semantics: "read core version and state",
    },
    Allowed {
        method: "GET",
        path: "api/nodes",
        semantics: "read node list and connection status",
    },
];

#[derive(Deserialize)]
struct Token {
    access_token: String,
}

#[derive(Deserialize)]
struct System {
    version: Option<String>,
    mem_total: Option<u64>,
    mem_used: Option<u64>,
    cpu_usage: Option<f64>,
    total_user: Option<u64>,
    users_active: Option<u64>,
    online_users: Option<u64>,
    users_disabled: Option<u64>,
    users_expired: Option<u64>,
    users_limited: Option<u64>,
    users_on_hold: Option<u64>,
    incoming_bandwidth: Option<u64>,
    outgoing_bandwidth: Option<u64>,
    /// Rebecca reports memory as `{current, total, percent}`.
    memory: Option<Usage>,
}

#[derive(Deserialize)]
struct Usage {
    current: Option<u64>,
    total: Option<u64>,
}

#[derive(Deserialize)]
struct Core {
    version: Option<String>,
    started: Option<bool>,
}

/// `NodeResponse` (app/models/node.py): no secrets in this model.
#[derive(Deserialize)]
struct Node {
    id: Option<i64>,
    name: Option<String>,
    address: Option<String>,
    status: Option<String>,
    xray_version: Option<String>,
    message: Option<String>,
}

pub async fn login(
    c: &mut Client,
    username: &str,
    password: &SecretString,
) -> Result<SecretString, PanelError> {
    let r = c
        .send(
            "POST",
            "api/admin/token",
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
            return Err(PanelError::Unsupported(
                "no Marzban-compatible sign-in endpoint at this address; \
                 enter the panel's root address, without /dashboard/"
                    .into(),
            ));
        }
        s => return Err(PanelError::Transport(format!("sign-in answered HTTP {s}"))),
    }
    let t: Token = json(&r.body, "token")?;
    if t.access_token.is_empty() {
        return Err(PanelError::SchemaDrift("empty access token".into()));
    }
    Ok(SecretString::new(&t.access_token))
}

pub async fn collect(c: &mut Client) -> Result<Snapshot, PanelError> {
    collect_as(c, "Marzban").await
}

/// Marzban-compatible panels: Marzban itself and Rebecca (rebeccapanel/
/// Rebecca, a Go reimplementation that keeps Marzban's admin API: form
/// token at `api/admin/token`, `api/system` with the same user fields,
/// `api/core`, `api/nodes`; read from its `internal/app/api` source).
pub async fn collect_as(c: &mut Client, name: &str) -> Result<Snapshot, PanelError> {
    let r = c.send("GET", "api/system", Body::Empty).await?;
    match r.status.as_u16() {
        200 => {}
        401 => return Err(PanelError::SessionExpired),
        403 => return Err(PanelError::Forbidden("system statistics".into())),
        404 => {
            return Err(PanelError::Unsupported(
                "no /api/system at this address".into(),
            ));
        }
        s => return Err(PanelError::Transport(format!("system answered HTTP {s}"))),
    }
    let sys: System = json(&r.body, "system")?;
    if sys.total_user.is_none() && sys.users_active.is_none() {
        return Err(PanelError::SchemaDrift(
            "system statistics without user counts".into(),
        ));
    }
    let mut snap = Snapshot {
        version: sys.version.clone(),
        users: Users {
            total: sys.total_user,
            active: sys.users_active,
            disabled: sys.users_disabled,
            expired: sys.users_expired,
            limited: sys.users_limited,
            on_hold: sys.users_on_hold,
            online: sys.online_users,
        },
        ..Snapshot::default()
    };
    for (field, v) in [
        ("disabled", sys.users_disabled),
        ("expired", sys.users_expired),
        ("limited", sys.users_limited),
        ("on_hold", sys.users_on_hold),
        ("online", sys.online_users),
    ] {
        if v.is_none() {
            snap.unavailable
                .push(format!("{field}: not reported by this {name} release"));
        }
    }
    if sys.online_users.is_some() {
        snap.online_window = Some(format!("online_users as defined by {name} /api/system"));
    }
    if let (Some(i), Some(o)) = (sys.incoming_bandwidth, sys.outgoing_bandwidth) {
        snap.traffic = Some(Traffic {
            up_bytes: i,
            down_bytes: o,
            scope: format!("{name} system bandwidth counters (incoming = up, outgoing = down)"),
        });
    }
    let (used, total) = match &sys.memory {
        Some(m) if sys.mem_total.is_none() => (m.current, m.total),
        _ => (sys.mem_used, sys.mem_total),
    };
    let mem_pct = match (used, total) {
        (Some(u), Some(t)) if t > 0 => Some(u as f64 / t as f64 * 100.0),
        _ => None,
    };
    snap.remote_host = Some(RemoteHost {
        cpu_pct: sys.cpu_usage.filter(|v| v.is_finite()),
        mem_pct,
        source: format!("reported by {name} about its own host (/api/system)"),
        ..RemoteHost::default()
    });

    let r = c.send("GET", "api/core", Body::Empty).await?;
    match r.status.as_u16() {
        200 => 'arm: {
            let Some(core) = super::opt_json::<Core>(&r.body, "core", &mut snap.unavailable) else {
                break 'arm;
            };
            snap.core_version = core.version;
            snap.core_running = core.started;
        }
        401 => return Err(PanelError::SessionExpired),
        403 | 404 => snap
            .unavailable
            .push("core: not readable with this account".into()),
        s => snap
            .unavailable
            .push(format!("core: partial, the panel answered HTTP {s}")),
    }

    let r = c.send("GET", "api/nodes", Body::Empty).await?;
    match r.status.as_u16() {
        200 => 'arm: {
            let Some(nodes) = super::opt_json::<Vec<Node>>(&r.body, "nodes", &mut snap.unavailable)
            else {
                break 'arm;
            };
            let total = nodes.len() as u64;
            let mut unnamed = 0usize;
            snap.node_list = nodes
                .into_iter()
                .filter_map(|n| {
                    // A node with neither id, name nor address cannot be
                    // tracked across reads; it is counted but not listed.
                    let Some(id) = stable_node_id(n.id, n.name.as_deref(), n.address.as_deref())
                    else {
                        unnamed += 1;
                        return None;
                    };
                    Some(NodeInfo {
                        name: n.name.clone().unwrap_or_else(|| id.clone()),
                        id,
                        state: node_state(n.status.as_deref().unwrap_or("")).into(),
                        message: node_message(n.message),
                        address: n.address,
                        core_version: n.xray_version,
                        ..NodeInfo::default()
                    })
                })
                .collect();
            snap.nodes = Some(Nodes {
                total,
                connected: online_count(&snap.node_list),
            });
            if unnamed > 0 {
                snap.unavailable.push(format!(
                    "nodes: {unnamed} node(s) without id, name or address are counted but not listed"
                ));
            }
        }
        401 => return Err(PanelError::SessionExpired),
        403 => snap
            .unavailable
            .push("nodes: listing nodes needs a sudo admin".into()),
        404 => snap
            .unavailable
            .push("nodes: not exposed by this release".into()),
        s => snap
            .unavailable
            .push(format!("nodes: partial, the panel answered HTTP {s}")),
    }
    Ok(snap)
}
