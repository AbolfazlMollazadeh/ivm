//! `/api/v1/panels`: one-screen Test & Connect (P01), list without secrets,
//! enable/disable and local removal.

use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use serde::Deserialize;
use serde_json::json;

use super::api::{AppState, err};
use crate::domain::UnixMillis;
use crate::panels::{self, Credentials, NewPanel, PanelError, PanelKind, Session};
use crate::redact::SecretString;

#[derive(Deserialize)]
pub struct Proposal {
    kind: String,
    name: String,
    url: String,
    auth: String,
    #[serde(default)]
    username: Option<String>,
    #[serde(default)]
    password: Option<String>,
    #[serde(default)]
    token: Option<String>,
    #[serde(default)]
    ca_pem: Option<String>,
    #[serde(default)]
    interval_s: Option<u32>,
    /// Generic adapter mapping (JSON text).
    #[serde(default)]
    spec: Option<String>,
    /// Explicit operator intent to store the verified connection.
    #[serde(default)]
    approve: bool,
}

impl Proposal {
    fn into_new(self) -> Result<(NewPanel, bool), PanelError> {
        let kind = PanelKind::parse_new(&self.kind)
            .ok_or_else(|| PanelError::InvalidUrl("choose a supported panel type".into()))?;
        let (url, _) = panels::normalize_url(kind, &self.url);
        let creds = match self.auth.as_str() {
            "password" => Credentials::Password {
                username: self.username.unwrap_or_default().trim().to_string(),
                password: SecretString::new(self.password.unwrap_or_default()),
            },
            "token" => Credentials::Token(SecretString::new(self.token.unwrap_or_default().trim())),
            _ => return Err(PanelError::InvalidUrl("choose a sign-in method".into())),
        };
        Ok((
            NewPanel {
                kind,
                name: self.name,
                url,
                ca_pem: self.ca_pem.filter(|p| !p.trim().is_empty()),
                interval_s: self.interval_s.unwrap_or(300),
                creds,
                spec: self.spec.filter(|s| !s.trim().is_empty()),
            },
            self.approve,
        ))
    }
}

/// Where a connection attempt stopped, from the requests actually made:
/// `connect` (no HTTP answer), `auth` (the sign-in request, or a token
/// refused on the first read), `read` or `nodes`. The UI marks only the
/// stages before it as done, so a 404 on the login route is never shown as a
/// successful sign-in.
pub fn failed_stage(e: &PanelError, ops: &[panels::http::OpRecord]) -> &'static str {
    let Some(last) = ops.last() else {
        return "connect";
    };
    if last.status.is_none() {
        return if ops.len() > 1
            && ops[..ops.len() - 1].iter().any(|o| is_signin(&o.path))
            && !is_signin(&last.path)
        {
            "read"
        } else {
            "connect"
        };
    }
    if is_signin(&last.path) {
        return "auth";
    }
    if matches!(e, PanelError::BadCredentials | PanelError::SessionExpired) {
        return "auth";
    }
    if last.path.contains("node") {
        "nodes"
    } else {
        "read"
    }
}
fn is_signin(path: &str) -> bool {
    let p = path.to_ascii_lowercase();
    p == "login" || p.ends_with("/login") || p.ends_with("/token") || p.contains("/auth/")
}
/// Why it stopped, in operator terms.
pub fn failed_reason(e: &PanelError, ops: &[panels::http::OpRecord]) -> &'static str {
    match e {
        PanelError::BadCredentials | PanelError::SessionExpired => "auth",
        PanelError::Forbidden(_) => "permission",
        PanelError::Timeout => "timeout",
        PanelError::Throttled => "rate_limited",
        PanelError::Certificate(_) => "certificate",
        _ if ops.last().and_then(|o| o.status) == Some(404) => "path",
        PanelError::Unsupported(_) | PanelError::SchemaDrift(_) | PanelError::Redirect => "path",
        _ => "transport",
    }
}

fn failure(status: StatusCode, e: &PanelError, ops: &[panels::http::OpRecord]) -> Response {
    (
        status,
        Json(json!({
            "ok": false,
            "error": {
                "kind": e.kind(),
                "stage": failed_stage(e, ops),
                "reason": failed_reason(e, ops),
                "message": crate::redact::redact(&e.to_string()),
                "action": e.action(),
            },
            "operations": ops,
        })),
    )
        .into_response()
}

/// Validate the destination and certificate, sign in, read once.
async fn probe(
    np: &NewPanel,
    approved: &[ipnet::IpNet],
) -> Result<(panels::http::Origin, panels::ReadOutcome), Response> {
    let origin = np
        .validate()
        .map_err(|e| failure(StatusCode::BAD_REQUEST, &e, &[]))?;
    let mut session = Session::default();
    let spec = np
        .spec()
        .map_err(|e| failure(StatusCode::BAD_REQUEST, &e, &[]))?;
    let out = panels::read(
        np.kind,
        &origin,
        np.ca_pem.as_deref(),
        &np.creds,
        &mut session,
        spec.as_ref(),
        approved,
    )
    .await;
    Ok((origin, out))
}

pub async fn test(
    State(st): State<AppState>,
    headers: HeaderMap,
    body: axum::body::Bytes,
) -> Response {
    if let Err(r) = st.require(&headers, true).await {
        return r;
    }
    let (np, _) = match serde_json::from_slice::<Proposal>(&body).map_err(|e| e.to_string()) {
        Ok(p) => match p.into_new() {
            Ok(x) => x,
            Err(e) => return failure(StatusCode::BAD_REQUEST, &e, &[]),
        },
        Err(m) => return failure(StatusCode::BAD_REQUEST, &PanelError::InvalidUrl(m), &[]),
    };
    let approved = st
        .with_db(|db| crate::subs::env_from(db.connection()).allow_private)
        .await
        .unwrap_or_default();
    let (origin, out) = match probe(&np, &approved).await {
        Ok(x) => x,
        Err(r) => return r,
    };
    match &out.result {
        Ok(snap) => Json(json!({
            "ok": true,
            "kind": np.kind.as_str(),
            "kind_label": np.kind.label(),
            "address": origin.display_masked(),
            "preview": snap,
            "operations": out.ops,
            "latency_ms": out.latency_ms,
        }))
        .into_response(),
        Err(e) => failure(StatusCode::UNPROCESSABLE_ENTITY, e, &out.ops),
    }
}

pub async fn create(
    State(st): State<AppState>,
    headers: HeaderMap,
    body: axum::body::Bytes,
) -> Response {
    if let Err(r) = st.require(&headers, true).await {
        return r;
    }
    let Some(key) = st.secret_key() else {
        return err(StatusCode::SERVICE_UNAVAILABLE, "unavailable");
    };
    let (np, approve) = match serde_json::from_slice::<Proposal>(&body).map_err(|e| e.to_string()) {
        Ok(p) => match p.into_new() {
            Ok(x) => x,
            Err(e) => return failure(StatusCode::BAD_REQUEST, &e, &[]),
        },
        Err(m) => return failure(StatusCode::BAD_REQUEST, &PanelError::InvalidUrl(m), &[]),
    };
    if !approve {
        return err(StatusCode::BAD_REQUEST, "approval_required");
    }
    // Save only after a successful validation in this same request.
    let approved = st
        .with_db(|db| crate::subs::env_from(db.connection()).allow_private)
        .await
        .unwrap_or_default();
    let (origin, out) = match probe(&np, &approved).await {
        Ok(x) => x,
        Err(r) => return r,
    };
    let snap = match out.result {
        Ok(s) => s,
        Err(e) => return failure(StatusCode::UNPROCESSABLE_ENTITY, &e, &out.ops),
    };
    let version = snap.version.clone();
    let summary = json!({
        "nodes_total": snap.nodes.as_ref().map(|n| n.total).or(Some(snap.node_list.len() as u64).filter(|n| *n > 0)),
        "nodes_online": snap.nodes.as_ref().map(|n| n.connected),
    });
    let name = np.name.clone();
    let ops = out.ops.clone();
    let latency = out.latency_ms;
    let r = st
        .with_db(move |db| {
            let first = panels::ReadOutcome {
                result: Ok(snap),
                ops,
                latency_ms: latency,
            };
            panels::add_with_first(
                db,
                &key,
                &np,
                &origin,
                version.as_deref(),
                &first,
                UnixMillis::now(),
            )
        })
        .await;
    match r {
        Some(Ok(id)) => (
            StatusCode::CREATED,
            Json(json!({ "id": id, "name": name, "nodes": summary })),
        )
            .into_response(),
        Some(Err(panels::StoreError::Duplicate(n))) => (
            StatusCode::CONFLICT,
            Json(json!({ "error": "duplicate", "message": format!("a panel named {n:?} already exists") })),
        )
            .into_response(),
        Some(Err(e)) => {
            tracing::warn!(kind = "panel_store", "saving a verified panel failed: {}", crate::redact::redact(&e.to_string()));
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({ "error": "persistence", "message": "The panel answered, but IVM could not save it. Nothing was stored; check free disk space and try again." })),
            )
                .into_response()
        }
        None => err(StatusCode::SERVICE_UNAVAILABLE, "unavailable"),
    }
}

/// Freshness of one panel, from its reads and interval.
fn state_of(
    p: &panels::Panel,
    last_ok: Option<i64>,
    latest: Option<&panels::StoredRead>,
    now: i64,
) -> &'static str {
    if !p.enabled {
        return "disabled";
    }
    match (latest, last_ok) {
        (None, _) => "pending",
        (Some(r), Some(t)) if r.ok && now - t <= i64::from(p.interval_s) * 3000 + 30_000 => "ok",
        (Some(_), Some(_)) => "stale",
        (Some(_), None) => "failed",
    }
}

pub(crate) fn summaries(
    conn: &rusqlite::Connection,
    now: i64,
) -> rusqlite::Result<Vec<serde_json::Value>> {
    let mut out = Vec::new();
    for p in panels::list(conn)? {
        let good = panels::last_good(conn, p.id)?;
        let recent = panels::recent_reads(conn, p.id, 18)?;
        let latest = recent.last();
        let state = state_of(&p, good.as_ref().map(|g| g.0), latest, now);
        let last_error = latest.filter(|r| !r.ok).map(|r| {
            let action = match r.error_kind.as_deref() {
                Some("bad_credentials") => PanelError::BadCredentials.action(),
                Some("session_expired") => PanelError::SessionExpired.action(),
                Some("insufficient_scope") => PanelError::Forbidden(String::new()).action(),
                Some("certificate") => PanelError::Certificate(String::new()).action(),
                Some("throttled") => PanelError::Throttled.action(),
                Some("schema_drift") | Some("unsupported_version") => {
                    PanelError::Unsupported(String::new()).action()
                }
                Some("redirect") => PanelError::Redirect.action(),
                _ => PanelError::Timeout.action(),
            };
            json!({ "kind": r.error_kind, "message": r.detail, "action": action, "at": r.ts_ms })
        });
        // A reading that answered but could not be saved outranks the older
        // stored error: the shown data is the last saved good reading.
        let last_error = match panels::persist_error(p.id) {
            Some((at, m)) => Some(json!({ "kind": "persistence", "message": m,
                "action": "IVM could not save the newest reading. Check free disk space; the last saved data is shown.", "at": at })),
            None => last_error,
        };
        let avail: Option<f64> = conn.query_row(
            "SELECT AVG(ok) * 100.0 FROM panel_reads WHERE panel_id = ?1 AND ts_ms >= ?2",
            rusqlite::params![p.id, now - 86_400_000],
            |r| r.get(0),
        )?;
        out.push(json!({
            "availability_24h": avail,
            "panel": p,
            "kind_label": p.kind.label(),
            "state": state,
            "last_ok_ms": good.as_ref().map(|g| g.0),
            // The long lists of a router are part of its own page only.
            "snapshot": good.map(|mut g| {
                if let Some(d) = &mut g.1.device {
                    d.interfaces.clear();
                    d.vpn.clear();
                }
                g.1
            }),
            "last_error": last_error,
            "recent": recent,
        }));
    }
    Ok(out)
}

pub async fn list(State(st): State<AppState>, headers: HeaderMap) -> Response {
    if let Err(r) = st.require(&headers, false).await {
        return r;
    }
    let now = UnixMillis::now().0;
    let r = st.with_db(move |db| summaries(db.connection(), now)).await;
    let catalog: Vec<_> = panels::CATALOG
        .iter()
        .map(|c| {
            json!({
                "id": c.id,
                "name": c.name,
                "adapter": c.kind.map(PanelKind::as_str),
                "auth": c.kind.map(|k| k.auth_modes()),
                "operations": c.kind.map(|k| k.allowed().iter().map(|a| json!({"method": a.method, "path": a.path, "semantics": a.semantics})).collect::<Vec<_>>()),
                "evidence": c.evidence,
                "next_action": c.next_action,
                "live_verified": false,
            })
        })
        .collect();
    match r {
        Some(Ok(p)) => Json(json!({
            "panels": p,
            "catalog": catalog,
            "verified_live": 0,
            "catalog_total": panels::CATALOG.len(),
        }))
        .into_response(),
        _ => err(StatusCode::SERVICE_UNAVAILABLE, "unavailable"),
    }
}

async fn toggle(st: AppState, headers: HeaderMap, id: i64, on: bool) -> Response {
    if let Err(r) = st.require(&headers, true).await {
        return r;
    }
    match st
        .with_db(move |db| panels::set_enabled(db.connection(), id, on))
        .await
    {
        Some(Ok(true)) => Json(json!({ "ok": true })).into_response(),
        Some(Ok(false)) => err(StatusCode::NOT_FOUND, "not_found"),
        _ => err(StatusCode::SERVICE_UNAVAILABLE, "unavailable"),
    }
}

pub async fn enable(
    State(st): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> Response {
    toggle(st, headers, id, true).await
}

pub async fn disable(
    State(st): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> Response {
    toggle(st, headers, id, false).await
}

/// Removes the local connection and its sealed credentials only.
pub async fn delete(
    State(st): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> Response {
    if let Err(r) = st.require(&headers, true).await {
        return r;
    }
    match st.with_db(move |db| panels::remove(db, id)).await {
        Some(Ok(true)) => Json(json!({ "ok": true, "upstream_changed": false })).into_response(),
        Some(Ok(false)) => err(StatusCode::NOT_FOUND, "not_found"),
        _ => err(StatusCode::SERVICE_UNAVAILABLE, "unavailable"),
    }
}

#[derive(Deserialize)]
pub struct NormalizeReq {
    kind: String,
    url: String,
}

/// Preview the address correction before any credential is sent.
pub async fn normalize(
    State(st): State<AppState>,
    headers: HeaderMap,
    Json(q): Json<NormalizeReq>,
) -> Response {
    if let Err(r) = st.require(&headers, true).await {
        return r;
    }
    let Some(kind) = PanelKind::parse(&q.kind) else {
        return err(StatusCode::BAD_REQUEST, "invalid_kind");
    };
    let (url, notes) = panels::normalize_url(kind, &q.url);
    let valid = panels::http::Origin::parse(&url)
        .err()
        .map(|e| e.to_string());
    let suggest = panels::suggest_base(kind, &url);
    Json(json!({
        "url": url,
        "changed": !notes.is_empty(),
        "notes": notes,
        "error": valid,
        "suggested": suggest.as_ref().map(|s| &s.0),
        "suggest_note": suggest.as_ref().map(|s| s.1),
    }))
    .into_response()
}

#[derive(Deserialize)]
pub struct HistoryQ {
    #[serde(default)]
    range: Option<i64>,
}

/// Per-pair throughput (Mbit/s) from cumulative byte counters, computed at
/// full resolution so thinning cannot hide a counter reset or a peak. A pair
/// whose newer counter is lower is a reset: no rate, and the point says so.
pub(crate) fn add_rates(v: &mut [serde_json::Value]) {
    let mut prev: Option<(i64, Option<u64>, Option<u64>)> = None;
    let mut scope = String::new();
    for p in v.iter_mut() {
        let t = p["t"].as_i64().unwrap_or(0);
        // Counters of something else (another internet interface of a router)
        // are not compared with the ones before.
        if let Some(s) = p["scope"].as_str()
            && s != scope
        {
            scope = s.to_string();
            prev = None;
        }
        let up = p["up"].as_u64();
        let down = p["down"].as_u64();
        let mut reset = false;
        let rate = |a: Option<u64>, b: Option<u64>, dt: f64, reset: &mut bool| match (a, b) {
            (Some(a), Some(b)) if b < a => {
                *reset = true;
                None
            }
            (Some(a), Some(b)) if dt > 0.0 => Some((b - a) as f64 / dt * 8.0 / 1e6),
            _ => None,
        };
        let (du, dd) = match prev {
            Some((pt, pu, pd)) => {
                let dt = (t - pt) as f64 / 1000.0;
                (rate(pu, up, dt, &mut reset), rate(pd, down, dt, &mut reset))
            }
            None => (None, None),
        };
        p["up_mbps"] = json!(du);
        p["down_mbps"] = json!(dd);
        p["reset"] = json!(reset);
        // A failed read keeps the previous counters, so the next pair spans
        // the gap honestly instead of starting over.
        if up.is_some() || down.is_some() {
            prev = Some((t, up, down));
        }
    }
}

/// Reduce to at most `n` points by time buckets. Gauges come from the last
/// point of each bucket; rates keep the bucket's peak; a reset or a failed
/// read anywhere in the bucket stays visible.
pub(crate) fn thin_series(v: &[serde_json::Value], n: usize) -> Vec<serde_json::Value> {
    if v.len() <= n || n == 0 {
        return v.to_vec();
    }
    let step = v.len() as f64 / n as f64;
    (0..n)
        .map(|i| {
            let a = (i as f64 * step) as usize;
            let b = if i + 1 == n {
                v.len()
            } else {
                (((i + 1) as f64 * step) as usize).max(a + 1)
            };
            let bucket = &v[a..b];
            let mut out = bucket[bucket.len() - 1].clone();
            for k in ["up_mbps", "down_mbps"] {
                let peak = bucket
                    .iter()
                    .filter_map(|p| p[k].as_f64())
                    .fold(None, |m: Option<f64>, x| Some(m.map_or(x, |m| m.max(x))));
                out[k] = json!(peak);
            }
            out["reset"] = json!(bucket.iter().any(|p| p["reset"] == json!(true)));
            if bucket.iter().any(|p| p["ok"] == json!(false)) {
                out["gap"] = json!(true);
            }
            out
        })
        .collect()
}

/// Panel detail: series from stored reads and per-node history.
pub async fn history(
    State(st): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Query(q): Query<HistoryQ>,
) -> Response {
    if let Err(r) = st.require(&headers, false).await {
        return r;
    }
    let range_s = q.range.unwrap_or(86_400).clamp(3600, 30 * 86_400);
    let now = UnixMillis::now().0;
    let r = st
        .with_db(move |db| {
            let c = db.connection();
            let p = panels::list(c)?.into_iter().find(|p| p.id == id);
            let pts = panels::history(c, id, now - range_s * 1000)?;
            let day = panels::history(c, id, now - 86_400_000)?;
            Ok::<_, rusqlite::Error>((p, pts, day))
        })
        .await;
    let Some(Ok((Some(p), pts, day))) = r else {
        return err(StatusCode::NOT_FOUND, "not_found");
    };
    let mut series: Vec<serde_json::Value> = pts
        .iter()
        .map(|h| {
            let s = h.snapshot.as_ref();
            json!({
                "t": h.ts_ms,
                "ok": h.ok,
                "lat": h.latency_ms,
                "err": h.error_kind,
                "online": s.and_then(|s| s.users.online),
                "active": s.and_then(|s| s.users.active),
                "up": s.and_then(|s| s.traffic.as_ref().map(|t| t.up_bytes)),
                "down": s.and_then(|s| s.traffic.as_ref().map(|t| t.down_bytes)),
                "scope": s.and_then(|s| s.device.as_ref().and(s.traffic.as_ref()).map(|t| t.scope.as_str())),
                "nodes_on": s.and_then(|s| s.nodes.as_ref().map(|n| n.connected)),
                "nodes": s.and_then(|s| s.nodes.as_ref().map(|n| n.total)),
                "cpu": s.and_then(|s| s.remote_host.as_ref().and_then(|h| h.cpu_pct)),
                "mem": s.and_then(|s| s.remote_host.as_ref().and_then(|h| h.mem_pct)),
            })
        })
        .collect();
    let avail_24h = if day.is_empty() {
        None
    } else {
        Some(day.iter().filter(|h| h.ok).count() as f64 / day.len() as f64 * 100.0)
    };
    let nodes = panels::node_history(&pts);
    let latest = pts
        .iter()
        .rev()
        .find(|h| h.ok)
        .and_then(|h| h.snapshot.clone());
    add_rates(&mut series);
    Json(json!({
        "panel": p,
        "kind_label": p.kind.label(),
        "range": range_s,
        "series": thin_series(&series, 360),
        "reads": pts.len(),
        "availability_24h": avail_24h,
        "latest": latest,
        "nodes": nodes,
    }))
    .into_response()
}

// ------------------------------------------------------------ node history

/// The panel's nodes now (from the newest successful read) with a 24-hour
/// download trend and availability from stored node samples.
pub async fn nodes(
    State(st): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> Response {
    use crate::panels::nodehist;
    if let Err(r) = st.require(&headers, false).await {
        return r;
    }
    let now = UnixMillis::now().0;
    let from = now - 86_400_000;
    let r = st
        .with_db(move |db| {
            let c = db.connection();
            let Some(p) = panels::list(c)?.into_iter().find(|p| p.id == id) else {
                return Ok(None);
            };
            let last = panels::last_good(c, id)?;
            let reads = nodehist::panel_failures(c, id, now - 3_600_000, now + 1)?;
            let mut rows = Vec::new();
            if let Some((ts, snap)) = &last {
                for n in &snap.node_list {
                    let s = nodehist::samples(c, id, &n.id, from - 8 * 86_400_000, now + 1)?;
                    let ev = nodehist::events(&s, &[], from, now + 1);
                    let stats = nodehist::stats(&s, from, now + 1, &ev);
                    let open = ev.iter().rev().find(|e| e.end_ms.is_none()).map(|e| e.kind);
                    let latest = ev
                        .iter()
                        .rev()
                        .find(|e| e.kind != "panel_unreachable")
                        .cloned();
                    rows.push(json!({
                        "id": n.id,
                        "name": n.name,
                        "state": n.state,
                        "message": n.message,
                        "down_bps": n.down_bps,
                        "up_bps": n.up_bps,
                        "cpu_pct": n.cpu_pct,
                        "location": panels::node_location(c, id, n)?,
                        "observed_ms": ts,
                        "trend": nodehist::trend(&s, from, now + 1, 48),
                        "availability_24h": stats.availability_pct,
                        "coverage_24h": stats.coverage_pct,
                        "samples_24h": stats.samples,
                        "last_online_ms": stats.last_online_ms,
                        "open_event": open,
                        "latest_event": latest,
                    }));
                }
            }
            let panel_ok = reads.last().map(|r| r.1);
            Ok::<_, rusqlite::Error>(Some((p, last.map(|l| l.0), rows, panel_ok)))
        })
        .await;
    match r {
        Some(Ok(Some((p, observed, rows, panel_ok)))) => Json(json!({
            "panel": { "id": p.id, "name": p.name, "kind": p.kind, "kind_label": p.kind.label(), "enabled": p.enabled },
            "panel_ok": panel_ok,
            "observed_ms": observed,
            "nodes": rows,
        }))
        .into_response(),
        Some(Ok(None)) => err(StatusCode::NOT_FOUND, "not_found"),
        _ => err(StatusCode::SERVICE_UNAVAILABLE, "unavailable"),
    }
}

#[derive(Deserialize)]
pub struct WindowQ {
    from: Option<i64>,
    to: Option<i64>,
}

/// One node over a window: chart buckets (gaps kept), events with their
/// raw observation times, and summary statistics.
pub async fn node_history(
    State(st): State<AppState>,
    headers: HeaderMap,
    Path((id, node)): Path<(i64, String)>,
    Query(q): Query<WindowQ>,
) -> Response {
    use crate::panels::nodehist;
    if let Err(r) = st.require(&headers, false).await {
        return r;
    }
    if node.len() > 128 {
        return err(StatusCode::BAD_REQUEST, "invalid_node");
    }
    let now = UnixMillis::now().0;
    let to = q.to.unwrap_or(now).min(now + 60_000);
    let from = q.from.unwrap_or(to - 86_400_000);
    if to - from < 3_600_000 || to - from > 31 * 86_400_000 {
        return err(StatusCode::BAD_REQUEST, "invalid_window");
    }
    let r = st
        .with_db(move |db| {
            let c = db.connection();
            let Some(p) = panels::list(c)?.into_iter().find(|p| p.id == id) else {
                return Ok(None);
            };
            let s = nodehist::samples(c, id, &node, from - 8 * 86_400_000, to)?;
            let reads = nodehist::panel_failures(c, id, from, to)?;
            let info = panels::last_good(c, id)?
                .and_then(|(_, snap)| snap.node_list.into_iter().find(|n| n.id == node));
            let loc = match &info {
                Some(n) => Some(panels::node_location(c, id, n)?),
                None => None,
            };
            Ok::<_, rusqlite::Error>(Some((p, s, reads, info.map(|n| (n, loc)), node)))
        })
        .await;
    let (p, s, reads, info, node) = match r {
        Some(Ok(Some(x))) => x,
        Some(Ok(None)) => return err(StatusCode::NOT_FOUND, "not_found"),
        _ => return err(StatusCode::SERVICE_UNAVAILABLE, "unavailable"),
    };
    if info.is_none() && !s.iter().any(|x| x.ts >= from) {
        return err(StatusCode::NOT_FOUND, "not_found");
    }
    let mut ev = nodehist::events(&s, &reads, from, to);
    let interface = node.strip_prefix("if:");
    if interface.is_some() {
        // Little traffic on an interface is no event.
        ev.retain(|e| e.kind != "traffic_drop");
    }
    let stats = nodehist::stats(&s, from, to, &ev);
    let width = nodehist::bucket_ms(to - from, stats.precision_ms.unwrap_or(60_000));
    let buckets = nodehist::buckets(&s, from, to, width, true);
    // The latest observation overall (even before the window) for "now".
    let last = s
        .last()
        .map(|x| json!({ "ts": x.ts, "state": x.state, "down_bps": x.down, "up_bps": x.up }));
    Json(json!({
        "panel": { "id": p.id, "name": p.name, "kind_label": p.kind.label() },
        "node": info.map(|(n, loc)| json!({ "id": n.id, "name": n.name, "state": n.state, "message": n.message,
            "core_version": n.core_version, "node_version": n.node_version, "cpu_pct": n.cpu_pct,
            "mem_used": n.mem_used, "mem_total": n.mem_total, "uptime_s": n.uptime_s, "location": loc }))
            .unwrap_or_else(|| json!({ "id": node, "name": interface.unwrap_or(&node),
                "state": s.last().filter(|_| interface.is_some()).map_or("unknown", |x| x.state.as_str()) })),
        "from": from,
        "to": to,
        "now": now,
        "bucket_ms": width,
        "buckets": buckets,
        "events": ev,
        "stats": stats,
        "last": last,
        "thresholds": {
            "drop_ratio": nodehist::DROP_RATIO, "recover_ratio": nodehist::RECOVER_RATIO,
            "min_drop_mbps": nodehist::MIN_DROP_BPS / nodehist::MBPS,
            "persist_samples": nodehist::PERSIST_SAMPLES, "persist_ms": nodehist::PERSIST_MS,
        },
    }))
    .into_response()
}

#[cfg(test)]
mod series_tests {
    use super::*;

    #[test]
    fn rates_are_computed_before_thinning_and_keep_resets_gaps_and_peaks() {
        // 1000 reads, 60 s apart, 1 MB/min download; one hidden counter reset
        // at 500, one failed read at 700 and one 50x burst at 801.
        let mut down: u64 = 0;
        let mut v: Vec<serde_json::Value> = (0..1000)
            .map(|i| {
                let ok = i != 700;
                if i == 500 {
                    down = 10;
                } else if i == 801 {
                    down += 50_000_000;
                } else {
                    down += 1_000_000;
                }
                json!({ "t": i64::from(i) * 60_000, "ok": ok, "up": ok.then_some(0u64),
                        "down": ok.then_some(down) })
            })
            .collect();
        add_rates(&mut v);
        let steady = 1_000_000.0 * 8.0 / 1e6 / 60.0;
        assert!((v[10]["down_mbps"].as_f64().unwrap() - steady).abs() < 1e-9);
        assert_eq!(v[500]["reset"], json!(true));
        assert!(
            v[500]["down_mbps"].is_null(),
            "no negative or fake rate at a reset"
        );
        assert!(v[700]["down_mbps"].is_null());
        // After the failed read the next pair spans both minutes honestly.
        let after_gap = v[701]["down_mbps"].as_f64().unwrap();
        assert!((after_gap - steady).abs() < 1e-9, "{after_gap}");
        let t = thin_series(&v, 360);
        assert_eq!(t.len(), 360);
        assert_eq!(t.last().unwrap()["t"], v[999]["t"]);
        assert_eq!(t.iter().filter(|p| p["reset"] == json!(true)).count(), 1);
        assert_eq!(t.iter().filter(|p| p["gap"] == json!(true)).count(), 1);
        let peak = t
            .iter()
            .filter_map(|p| p["down_mbps"].as_f64())
            .fold(0.0, f64::max);
        assert!(
            (peak - 50.0 * steady).abs() < 1e-9,
            "the burst survives thinning: {peak}"
        );
        // No thinned rate is ever negative.
        assert!(
            t.iter()
                .filter_map(|p| p["down_mbps"].as_f64())
                .all(|r| r >= 0.0)
        );
    }
}

#[derive(Deserialize)]
pub struct LocationBody {
    /// ISO 3166 alpha-2 code, or null for automatic (node IP).
    country: Option<String>,
    /// Absent: keep. Null or "": clear. Otherwise the node's IP or host name,
    /// used only when the panel does not report one. Never contacted.
    #[serde(default, deserialize_with = "present")]
    address: Option<Option<String>>,
}

fn present<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<Option<String>>, D::Error> {
    Ok(Some(Option::deserialize(d)?))
}

/// Set or clear the operator's country for one node. Local only: nothing is
/// sent to the panel or the node.
pub async fn set_location(
    State(st): State<AppState>,
    headers: HeaderMap,
    Path((id, node)): Path<(i64, String)>,
    Json(b): Json<LocationBody>,
) -> Response {
    if let Err(r) = st.require(&headers, true).await {
        return r;
    }
    let cc = match b
        .country
        .as_deref()
        .map(str::trim)
        .filter(|c| !c.is_empty())
    {
        None => None,
        Some(c) if c.len() == 2 && c.chars().all(|x| x.is_ascii_alphabetic()) => {
            Some(c.to_ascii_uppercase())
        }
        Some(_) => return err(StatusCode::BAD_REQUEST, "invalid_country"),
    };
    if node.is_empty() || node.len() > 200 {
        return err(StatusCode::BAD_REQUEST, "invalid_node");
    }
    let address = match b.address {
        None => None,
        Some(a) => match a.as_deref().map(str::trim).filter(|a| !a.is_empty()) {
            None => Some(None),
            Some(a)
                if a.len() <= 255
                    && (crate::geoip::literal_ip(a).is_some()
                        || crate::geoip::host_name(a).is_some()) =>
            {
                Some(Some(a.to_string()))
            }
            Some(_) => return err(StatusCode::BAD_REQUEST, "invalid_address"),
        },
    };
    let r = st
        .with_db(move |db| {
            let c = db.connection();
            if !panels::list(c)?.iter().any(|p| p.id == id) {
                return Ok(false);
            }
            panels::set_node_location(
                c,
                id,
                &node,
                cc.as_deref(),
                address.as_ref().map(|a| a.as_deref()),
                UnixMillis::now(),
            )?;
            Ok::<_, rusqlite::Error>(true)
        })
        .await;
    match r {
        Some(Ok(true)) => Json(json!({ "ok": true })).into_response(),
        Some(Ok(false)) => err(StatusCode::NOT_FOUND, "not_found"),
        _ => err(StatusCode::SERVICE_UNAVAILABLE, "unavailable"),
    }
}

/// "Sync now": the collector reads this panel within a few seconds, with the
/// same read-only requests as a scheduled read. At most once per 30 s.
pub async fn sync_now(
    State(st): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> Response {
    if let Err(r) = st.require(&headers, true).await {
        return r;
    }
    let r = st
        .with_db(move |db| {
            Ok::<_, rusqlite::Error>(
                panels::list(db.connection())?
                    .into_iter()
                    .find(|p| p.id == id)
                    .map(|p| p.enabled),
            )
        })
        .await;
    match r {
        Some(Ok(Some(true))) => match panels::request_sync(id, UnixMillis::now()) {
            Ok(()) => (StatusCode::ACCEPTED, Json(json!({ "ok": true }))).into_response(),
            Err(wait) => (
                StatusCode::TOO_MANY_REQUESTS,
                Json(json!({ "error": "rate_limited", "retry_after_ms": wait,
                    "message": format!("Synced moments ago. Try again in {} s.", (wait + 999) / 1000) })),
            )
                .into_response(),
        },
        Some(Ok(Some(false))) => err(StatusCode::CONFLICT, "paused"),
        Some(Ok(None)) => err(StatusCode::NOT_FOUND, "not_found"),
        _ => err(StatusCode::SERVICE_UNAVAILABLE, "unavailable"),
    }
}
