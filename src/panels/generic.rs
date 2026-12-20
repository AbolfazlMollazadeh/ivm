//! T13: the constrained Generic API Adapter (P02).
//!
//! A reviewed, declarative mapping: up to four GET paths on the configured
//! origin (relative to its base path), and typed fields taken from the JSON
//! responses by JSON Pointer. No scripts, no request editor, no other
//! methods, no other origins, no redirects; responses are size-limited and
//! every value is type-checked. Authentication is an API token sent as a
//! bearer token or in one named header, to that origin only.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::http::{Body, Client};
use super::{Nodes, PanelError, Snapshot, Traffic};

pub const MAX_READS: usize = 4;
pub const FIELDS: &[&str] = &[
    "total",
    "active",
    "disabled",
    "expired",
    "limited",
    "on_hold",
    "online",
    "up_bytes",
    "down_bytes",
    "nodes_total",
    "nodes_connected",
    "version",
    "core_version",
];
const FORBIDDEN_HEADERS: &[&str] = &[
    "host",
    "cookie",
    "content-length",
    "content-type",
    "transfer-encoding",
    "connection",
    "authorization",
    "proxy-authorization",
    "upgrade",
    "te",
    "trailer",
    "keep-alive",
];

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Auth {
    Bearer,
    Header { name: String },
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Field {
    /// Index into `reads`.
    pub read: usize,
    /// RFC 6901 JSON Pointer, e.g. "/data/users/total".
    pub pointer: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Spec {
    pub auth: Auth,
    pub reads: Vec<String>,
    pub fields: BTreeMap<String, Field>,
    /// Text shown with "online" (the upstream's own definition).
    #[serde(default)]
    pub online_window: Option<String>,
}

fn path_ok(p: &str) -> bool {
    let (path, query) = p.split_once('?').unwrap_or((p, ""));
    !p.is_empty()
        && p.len() <= 256
        && !path.starts_with('/')
        && !path.contains("..")
        && !path.contains("//")
        && path
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "-._~/".contains(c))
        && query
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "-._~=&".contains(c))
}

impl Spec {
    pub fn parse(text: &str) -> Result<Self, PanelError> {
        if text.len() > 8 * 1024 {
            return Err(PanelError::InvalidUrl(
                "the mapping is larger than 8 KiB".into(),
            ));
        }
        let s: Spec = serde_json::from_str(text)
            .map_err(|e| PanelError::InvalidUrl(format!("mapping: {e}")))?;
        s.validate()?;
        Ok(s)
    }

    pub fn validate(&self) -> Result<(), PanelError> {
        let bad = |m: String| Err(PanelError::InvalidUrl(m));
        if self.reads.is_empty() || self.reads.len() > MAX_READS {
            return bad(format!("between 1 and {MAX_READS} read paths are allowed"));
        }
        for p in &self.reads {
            if !path_ok(p) {
                return bad(format!(
                    "read path {p:?} must be relative to the base path, without '..', and use plain characters"
                ));
            }
        }
        if let Auth::Header { name } = &self.auth {
            let n = name.to_ascii_lowercase();
            if name.is_empty()
                || name.len() > 40
                || !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
                || FORBIDDEN_HEADERS.contains(&n.as_str())
            {
                return bad(format!("header {name:?} cannot carry the token"));
            }
        }
        if self.fields.is_empty() {
            return bad("map at least one field".into());
        }
        for (k, f) in &self.fields {
            if !FIELDS.contains(&k.as_str()) {
                return bad(format!(
                    "unknown field {k:?}; allowed: {}",
                    FIELDS.join(", ")
                ));
            }
            if f.read >= self.reads.len() {
                return bad(format!(
                    "field {k:?} refers to read {} which does not exist",
                    f.read
                ));
            }
            if !f.pointer.starts_with('/') || f.pointer.len() > 256 {
                return bad(format!("field {k:?}: the pointer must start with '/'"));
            }
        }
        if self.online_window.as_ref().is_some_and(|w| w.len() > 120) {
            return bad("online window text is too long".into());
        }
        Ok(())
    }
}

fn number(v: &Value, name: &str) -> Result<u64, PanelError> {
    match v {
        Value::Number(n) => n
            .as_u64()
            .or_else(|| {
                n.as_f64()
                    .filter(|f| *f >= 0.0 && f.fract() == 0.0 && *f < 9.0e15)
                    .map(|f| f as u64)
            })
            .ok_or_else(|| {
                PanelError::SchemaDrift(format!("{name}: expected a non-negative integer"))
            }),
        _ => Err(PanelError::SchemaDrift(format!(
            "{name}: expected a number"
        ))),
    }
}

pub async fn collect(c: &mut Client, spec: &Spec) -> Result<Snapshot, PanelError> {
    let mut docs = Vec::with_capacity(spec.reads.len());
    for p in &spec.reads {
        let r = c.send("GET", p, Body::Empty).await?;
        match r.status.as_u16() {
            200 => {}
            401 => return Err(PanelError::BadCredentials),
            403 => return Err(PanelError::Forbidden(p.clone())),
            404 => {
                return Err(PanelError::Unsupported(format!(
                    "{p} does not exist on this panel"
                )));
            }
            s => return Err(PanelError::Transport(format!("{p} answered HTTP {s}"))),
        }
        docs.push(super::json::<Value>(&r.body, p)?);
    }
    let mut num: BTreeMap<&str, Option<u64>> = BTreeMap::new();
    let mut text: BTreeMap<&str, Option<String>> = BTreeMap::new();
    let mut snap = Snapshot::default();
    for name in FIELDS {
        let Some(f) = spec.fields.get(*name) else {
            if !matches!(*name, "nodes_connected" | "core_version") {
                snap.unavailable.push(format!("{name}: not mapped"));
            }
            continue;
        };
        let v = docs[f.read].pointer(&f.pointer);
        if v.is_none_or(Value::is_null) {
            snap.unavailable
                .push(format!("{name}: not present in the response"));
            continue;
        }
        let v = v.unwrap_or(&Value::Null);
        if matches!(*name, "version" | "core_version") {
            let s = match v {
                Value::String(s) => s.chars().filter(|c| !c.is_control()).take(64).collect(),
                Value::Number(n) => n.to_string(),
                _ => return Err(PanelError::SchemaDrift(format!("{name}: expected text"))),
            };
            text.insert(name, Some(s));
        } else {
            num.insert(name, Some(number(v, name)?));
        }
    }
    let n = |k: &str| num.get(k).copied().flatten();
    snap.users.total = n("total");
    snap.users.active = n("active");
    snap.users.disabled = n("disabled");
    snap.users.expired = n("expired");
    snap.users.limited = n("limited");
    snap.users.on_hold = n("on_hold");
    snap.users.online = n("online");
    if snap.users.online.is_some() {
        snap.online_window = Some(
            spec.online_window
                .clone()
                .unwrap_or_else(|| "as defined by the panel's API".into()),
        );
    }
    if let (Some(u), Some(d)) = (n("up_bytes"), n("down_bytes")) {
        snap.traffic = Some(Traffic {
            up_bytes: u,
            down_bytes: d,
            scope: "mapped counters as reported by the panel".into(),
        });
    }
    if let Some(t) = n("nodes_total") {
        snap.nodes = Some(Nodes {
            total: t,
            connected: n("nodes_connected").unwrap_or(0).min(t),
        });
        if n("nodes_connected").is_none() {
            snap.nodes = None;
            snap.unavailable
                .push("nodes: connected count not mapped".into());
        }
    }
    snap.version = text.get("version").cloned().flatten();
    snap.core_version = text.get("core_version").cloned().flatten();
    // A mapping that resolves no metric at all proves nothing about the panel:
    // reject it instead of reporting an empty but "connected" panel.
    let u = &snap.users;
    let any = [
        u.total, u.active, u.disabled, u.expired, u.limited, u.on_hold, u.online,
    ]
    .iter()
    .any(Option::is_some)
        || snap.traffic.is_some()
        || snap.nodes.is_some();
    if !any {
        return Err(PanelError::SchemaDrift(
            "the mapping returned no usable metric; check each pointer against the API response"
                .into(),
        ));
    }
    Ok(snap)
}
