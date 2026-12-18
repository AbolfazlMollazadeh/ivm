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
use super::{Nodes, PanelError, RemoteHost, Snapshot, Traffic, Users, json};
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
}

#[derive(Deserialize)]
struct Core {
    version: Option<String>,
    started: Option<bool>,
}

#[derive(Deserialize)]
struct Node {
    status: Option<String>,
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
        404 => {
            return Err(PanelError::Unsupported(
                "no Marzban token endpoint at this address; check the base path".into(),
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
    for (name, v) in [
        ("disabled", sys.users_disabled),
        ("expired", sys.users_expired),
        ("limited", sys.users_limited),
        ("on_hold", sys.users_on_hold),
        ("online", sys.online_users),
    ] {
        if v.is_none() {
            snap.unavailable
                .push(format!("{name}: not reported by this Marzban release"));
        }
    }
    if sys.online_users.is_some() {
        snap.online_window = Some("online_users as defined by Marzban /api/system".into());
    }
    if let (Some(i), Some(o)) = (sys.incoming_bandwidth, sys.outgoing_bandwidth) {
        snap.traffic = Some(Traffic {
            up_bytes: i,
            down_bytes: o,
            scope: "Marzban system bandwidth counters (incoming = up, outgoing = down)".into(),
        });
    }
    let mem_pct = match (sys.mem_used, sys.mem_total) {
        (Some(u), Some(t)) if t > 0 => Some(u as f64 / t as f64 * 100.0),
        _ => None,
    };
    snap.remote_host = Some(RemoteHost {
        cpu_pct: sys.cpu_usage.filter(|v| v.is_finite()),
        mem_pct,
        source: "reported by Marzban about its own host (/api/system)".into(),
    });

    let r = c.send("GET", "api/core", Body::Empty).await?;
    match r.status.as_u16() {
        200 => {
            let core: Core = json(&r.body, "core")?;
            snap.core_version = core.version;
            snap.core_running = core.started;
        }
        401 => return Err(PanelError::SessionExpired),
        403 | 404 => snap
            .unavailable
            .push("core: not readable with this account".into()),
        s => return Err(PanelError::Transport(format!("core answered HTTP {s}"))),
    }

    let r = c.send("GET", "api/nodes", Body::Empty).await?;
    match r.status.as_u16() {
        200 => {
            let nodes: Vec<Node> = json(&r.body, "nodes")?;
            snap.nodes = Some(Nodes {
                total: nodes.len() as u64,
                connected: nodes
                    .iter()
                    .filter(|n| n.status.as_deref() == Some("connected"))
                    .count() as u64,
            });
        }
        401 => return Err(PanelError::SessionExpired),
        403 => snap
            .unavailable
            .push("nodes: listing nodes needs a sudo admin".into()),
        404 => snap
            .unavailable
            .push("nodes: not exposed by this release".into()),
        s => return Err(PanelError::Transport(format!("nodes answered HTTP {s}"))),
    }
    Ok(snap)
}
