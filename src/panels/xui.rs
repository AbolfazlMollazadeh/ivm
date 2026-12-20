//! 3X-UI (MHSanaei/3x-ui) read-only adapter.
//!
//! Contracts used (documented by the project README for 2.x and by
//! docs.sanaei.dev for v3):
//! * 2.x: `POST {base}login` (form `username`, `password`) returns
//!   `{"success": bool}` and a session cookie. An API request without a valid
//!   session is answered with 404, which this adapter treats as an expired
//!   session.
//! * v3.0.2+: a scoped API token (Settings > Security > API Token) sent as
//!   `Authorization: Bearer`.
//! * `GET panel/api/inbounds/list`: inbounds with per-client `clientStats`.
//! * `POST panel/api/inbounds/onlines`: emails of clients online now. POST,
//!   but documented as a read ("Get online users"); body is empty JSON.
//! * `GET panel/api/server/status`: CPU, memory, Xray state of the panel host.

use serde::Deserialize;

use super::http::{Allowed, Body, Client};
use super::{PanelError, RemoteHost, Snapshot, Traffic, Users, json};
use crate::domain::UnixMillis;
use crate::redact::SecretString;

pub const ALLOWED: &[Allowed] = &[
    Allowed {
        method: "POST",
        path: "login",
        semantics: "documented session sign-in; creates only a login session",
    },
    Allowed {
        method: "GET",
        path: "panel/api/inbounds/list",
        semantics: "read inbounds and per-client counters",
    },
    Allowed {
        method: "POST",
        path: "panel/api/inbounds/onlines",
        semantics: "documented read of online client emails; changes nothing",
    },
    Allowed {
        method: "GET",
        path: "panel/api/server/status",
        semantics: "read panel host status",
    },
];

#[derive(Deserialize)]
struct Envelope<T> {
    success: bool,
    #[serde(default)]
    msg: Option<String>,
    obj: Option<T>,
}

#[derive(Deserialize)]
struct Inbound {
    #[serde(default)]
    up: u64,
    #[serde(default)]
    down: u64,
    #[serde(default, rename = "clientStats")]
    client_stats: Option<Vec<ClientStat>>,
}

#[derive(Deserialize)]
struct ClientStat {
    email: String,
    #[serde(default = "yes")]
    enable: bool,
    #[serde(default)]
    up: u64,
    #[serde(default)]
    down: u64,
    /// Data limit in bytes; 0 = unlimited.
    #[serde(default)]
    total: u64,
    /// Unix ms; 0 = never, negative = starts counting after first use.
    #[serde(default, rename = "expiryTime")]
    expiry_time: i64,
}

fn yes() -> bool {
    true
}

#[derive(Deserialize)]
struct Status {
    cpu: Option<f64>,
    mem: Option<Mem>,
    xray: Option<Xray>,
    #[serde(rename = "panelVersion")]
    panel_version: Option<String>,
}

#[derive(Deserialize)]
struct Mem {
    current: Option<f64>,
    total: Option<f64>,
}

#[derive(Deserialize)]
struct Xray {
    state: Option<String>,
    version: Option<String>,
}

pub async fn login(
    c: &mut Client,
    username: &str,
    password: &SecretString,
) -> Result<SecretString, PanelError> {
    let r = c
        .send(
            "POST",
            "login",
            Body::Form(vec![
                ("username", SecretString::new(username)),
                ("password", password.clone()),
            ]),
        )
        .await?;
    match r.status.as_u16() {
        200 => {}
        401 | 403 => return Err(PanelError::BadCredentials),
        404 => {
            return Err(PanelError::Unsupported(
                "no login endpoint at this base path; check the panel's web base path".into(),
            ));
        }
        s => return Err(PanelError::Transport(format!("login answered HTTP {s}"))),
    }
    let env: Envelope<serde_json::Value> = json(&r.body, "login")?;
    if !env.success {
        return Err(PanelError::BadCredentials);
    }
    if r.set_cookies.is_empty() {
        return Err(PanelError::SchemaDrift(
            "login succeeded without a session cookie".into(),
        ));
    }
    let _ = env.msg;
    Ok(SecretString::new(r.set_cookies.join("; ")))
}

fn check(status: u16, what: &str) -> Result<(), PanelError> {
    match status {
        200 => Ok(()),
        401 | 404 => Err(PanelError::SessionExpired),
        403 => Err(PanelError::Forbidden(what.into())),
        s => Err(PanelError::Transport(format!("{what} answered HTTP {s}"))),
    }
}

/// Route layout of a 3X-UI-family panel.
pub struct Routes {
    pub list: &'static str,
    pub onlines: &'static str,
    pub status: &'static str,
    pub name: &'static str,
}

pub const ROUTES_3XUI: Routes = Routes {
    list: "panel/api/inbounds/list",
    onlines: "panel/api/inbounds/onlines",
    status: "panel/api/server/status",
    name: "3X-UI",
};

/// alireza0/x-ui documents `/xui/API/inbounds/` (list), `/xui/API/inbounds/onlines`
/// and `/xui/API/server/status` with the same session login and inbound model.
pub const ROUTES_ALIREZA: Routes = Routes {
    list: "xui/API/inbounds/",
    onlines: "xui/API/inbounds/onlines",
    status: "xui/API/server/status",
    name: "Alireza X-UI",
};

pub const ALLOWED_ALIREZA: &[Allowed] = &[
    Allowed {
        method: "POST",
        path: "login",
        semantics: "documented session sign-in; creates only a login session",
    },
    Allowed {
        method: "GET",
        path: "xui/API/inbounds/",
        semantics: "read inbounds and per-client counters",
    },
    Allowed {
        method: "POST",
        path: "xui/API/inbounds/onlines",
        semantics: "documented read of online client emails; changes nothing",
    },
    Allowed {
        method: "GET",
        path: "xui/API/server/status",
        semantics: "read panel host status",
    },
];

pub async fn collect(c: &mut Client) -> Result<Snapshot, PanelError> {
    collect_routes(c, &ROUTES_3XUI).await
}

pub async fn collect_routes(c: &mut Client, routes: &Routes) -> Result<Snapshot, PanelError> {
    let r = c.send("GET", routes.list, Body::Empty).await?;
    check(r.status.as_u16(), "the inbound list")?;
    let env: Envelope<Vec<Inbound>> = json(&r.body, "inbound list")?;
    if !env.success {
        return Err(PanelError::SessionExpired);
    }
    let inbounds = env.obj.unwrap_or_default();
    let mut snap = Snapshot::default();
    let now = UnixMillis::now().0;
    let mut seen = std::collections::HashSet::new();
    let (mut disabled, mut expired, mut limited, mut active) = (0u64, 0u64, 0u64, 0u64);
    let (mut up, mut down) = (0u64, 0u64);
    for ib in &inbounds {
        up = up.saturating_add(ib.up);
        down = down.saturating_add(ib.down);
        for cs in ib.client_stats.iter().flatten() {
            if !seen.insert(cs.email.as_str()) {
                continue;
            }
            let is_expired = cs.expiry_time > 0 && cs.expiry_time <= now;
            let is_limited = cs.total > 0 && cs.up.saturating_add(cs.down) >= cs.total;
            if !cs.enable {
                disabled += 1;
            }
            if is_expired {
                expired += 1;
            }
            if is_limited {
                limited += 1;
            }
            if cs.enable && !is_expired && !is_limited {
                active += 1;
            }
        }
    }
    snap.users = Users {
        total: Some(seen.len() as u64),
        active: Some(active),
        disabled: Some(disabled),
        expired: Some(expired),
        limited: Some(limited),
        on_hold: None,
        online: None,
    };
    snap.traffic = Some(Traffic {
        up_bytes: up,
        down_bytes: down,
        scope: format!(
            "sum of inbound counters since their last reset in {}",
            routes.name
        ),
    });
    snap.unavailable.push(format!(
        "on_hold: {} has no on-hold status (delayed-start clients count as active)",
        routes.name
    ));

    // Online now. Older and newer releases differ; a missing route is an
    // unavailable field, not a failure.
    let r = c.send("POST", routes.onlines, Body::Json("{}")).await?;
    match r.status.as_u16() {
        200 => 'arm: {
            let Some(env) = super::opt_json::<Envelope<Vec<String>>>(
                &r.body,
                "online list",
                &mut snap.unavailable,
            ) else {
                break 'arm;
            };
            if env.success {
                let n = env.obj.unwrap_or_default().len() as u64;
                snap.users.online = Some(n);
                snap.online_window = Some(format!("connected now ({} online list)", routes.name));
            } else {
                snap.unavailable
                    .push("online: the panel refused the online list".into());
            }
        }
        401 => return Err(PanelError::SessionExpired),
        403 => snap
            .unavailable
            .push("online: insufficient permission".into()),
        404 | 405 => snap
            .unavailable
            .push("online: not exposed by this release".into()),
        s => snap
            .unavailable
            .push(format!("online: partial, the panel answered HTTP {s}")),
    }

    let r = c.send("GET", routes.status, Body::Empty).await?;
    match r.status.as_u16() {
        200 => 'arm: {
            let Some(env) = super::opt_json::<Envelope<Status>>(
                &r.body,
                "server status",
                &mut snap.unavailable,
            ) else {
                break 'arm;
            };
            if let Some(st) = env.obj.filter(|_| env.success) {
                let mem_pct = st.mem.as_ref().and_then(|m| match (m.current, m.total) {
                    (Some(c), Some(t)) if t > 0.0 => Some(c / t * 100.0),
                    _ => None,
                });
                snap.remote_host = Some(RemoteHost {
                    cpu_pct: st.cpu.filter(|v| v.is_finite()),
                    mem_pct,
                    source: format!(
                        "reported by {} about its own host ({})",
                        routes.name, routes.status
                    ),
                    ..RemoteHost::default()
                });
                snap.version = st.panel_version;
                if let Some(x) = st.xray {
                    snap.core_running = x.state.as_deref().map(|s| s == "running");
                    snap.core_version = x.version.filter(|v| !v.is_empty());
                }
            }
        }
        401 => return Err(PanelError::SessionExpired),
        403 => snap
            .unavailable
            .push("host status: insufficient permission".into()),
        404 | 405 => snap
            .unavailable
            .push("host status: not exposed by this release".into()),
        s => snap
            .unavailable
            .push(format!("host status: partial, the panel answered HTTP {s}")),
    }
    if snap.version.is_none() {
        snap.unavailable
            .push("panel version: not reported by this release".into());
    }
    Ok(snap)
}

/// Legacy X-UI (vaxilu/x-ui 0.3.x, the last release line before the 1.x
/// rewrite). Contract read from the tagged 0.3.2 source:
/// `POST login` (form), `POST xui/inbound/list` (returns the admin's
/// inbounds; read-only despite the method), `POST server/status`.
/// 0.3.x has no per-client accounts: inbounds are NOT users, so user counts
/// stay unavailable and only inbound traffic and host status are reported.
pub const ALLOWED_LEGACY: &[Allowed] = &[
    Allowed {
        method: "POST",
        path: "login",
        semantics: "session sign-in (web/controller/index.go); creates only a login session",
    },
    Allowed {
        method: "POST",
        path: "xui/inbound/list",
        semantics: "read the inbound list (web/controller/inbound.go getInbounds); changes nothing",
    },
    Allowed {
        method: "POST",
        path: "server/status",
        semantics: "read cached host status (web/controller/server.go status); changes nothing",
    },
];

pub async fn collect_legacy(c: &mut Client) -> Result<Snapshot, PanelError> {
    let r = c.send("POST", "xui/inbound/list", Body::Empty).await?;
    check(r.status.as_u16(), "the inbound list")?;
    let env: Envelope<Vec<Inbound>> = json(&r.body, "inbound list")?;
    if !env.success {
        return Err(PanelError::SessionExpired);
    }
    let inbounds = env.obj.unwrap_or_default();
    let mut snap = Snapshot::default();
    let (mut up, mut down) = (0u64, 0u64);
    for ib in &inbounds {
        up = up.saturating_add(ib.up);
        down = down.saturating_add(ib.down);
    }
    snap.traffic = Some(Traffic {
        up_bytes: up,
        down_bytes: down,
        scope: format!(
            "sum of {} inbound counters since their last reset (X-UI 0.3.x)",
            inbounds.len()
        ),
    });
    snap.unavailable.push(
        "users: X-UI 0.3.x has no client accounts (inbounds are not users); online: not exposed"
            .into(),
    );
    let r = c.send("POST", "server/status", Body::Empty).await?;
    match r.status.as_u16() {
        200 => 'arm: {
            let Some(env) = super::opt_json::<Envelope<Status>>(
                &r.body,
                "server status",
                &mut snap.unavailable,
            ) else {
                break 'arm;
            };
            if let Some(st) = env.obj.filter(|_| env.success) {
                let mem_pct = st.mem.as_ref().and_then(|m| match (m.current, m.total) {
                    (Some(c), Some(t)) if t > 0.0 => Some(c / t * 100.0),
                    _ => None,
                });
                snap.remote_host = Some(RemoteHost {
                    cpu_pct: st.cpu.filter(|v| v.is_finite()),
                    mem_pct,
                    source: "reported by X-UI about its own host (server/status)".into(),
                    ..RemoteHost::default()
                });
                if let Some(x) = st.xray {
                    snap.core_running = x.state.as_deref().map(|s| s == "running");
                    snap.core_version = x.version.filter(|v| !v.is_empty());
                }
            }
        }
        401 => return Err(PanelError::SessionExpired),
        404 | 405 => snap
            .unavailable
            .push("host status: not exposed by this release".into()),
        s => snap
            .unavailable
            .push(format!("host status: partial, the panel answered HTTP {s}")),
    }
    snap.unavailable
        .push("panel version: X-UI 0.3.x does not report it".into());
    Ok(snap)
}
