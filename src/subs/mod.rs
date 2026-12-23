//! Subscription monitoring (Phase 5: V01-V04).
//!
//! Feed freshness is independent of configuration tests. A failed or
//! ambiguous (empty) refresh never changes membership; a valid refresh
//! reconciles additions, re-appearances and removals in one transaction,
//! and removed items keep their history until retention.

pub mod fetch;
pub mod formats;
pub mod hist;
pub mod parse;

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};

use crate::domain::UnixMillis;
use crate::proxytest::{Destination, Env, Outcome, TestResult};
use crate::redact::SecretString;
use crate::secrets::{MasterKey, SecretStore};
use crate::storage::Db;
use parse::ProxyConfig;

pub const RETENTION_MS: i64 = 31 * 86_400_000;
pub const SETTING_DESTINATION: &str = "test_destination";
pub const SETTING_ALLOW_PRIVATE: &str = "allow_private";

/// Approved test destination as stored in settings.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DestinationSetting {
    pub url: String,
    pub expect_status: u16,
    pub marker: Option<String>,
    pub echo_nonce: bool,
}

impl DestinationSetting {
    pub fn destination(&self) -> Result<Destination, String> {
        Destination::parse(
            &self.url,
            self.expect_status,
            self.marker.clone(),
            self.echo_nonce,
        )
    }
}

/// Built-in connectivity-check endpoints. Both answer `204 No Content` with
/// an empty body to any client; they exist for exactly this purpose
/// (network connectivity detection) and are served with publicly trusted
/// certificates. The first is the automatic default.
pub const PRESETS: &[(&str, &str, &str, u16)] = &[
    (
        "google",
        "Google connectivity check",
        "https://www.gstatic.com/generate_204",
        204,
    ),
    (
        "cloudflare",
        "Cloudflare connectivity check",
        "https://cp.cloudflare.com/generate_204",
        204,
    ),
];

pub fn preset(id: &str) -> Option<DestinationSetting> {
    PRESETS
        .iter()
        .find(|p| p.0 == id)
        .map(|p| DestinationSetting {
            url: p.2.into(),
            expect_status: p.3,
            marker: None,
            echo_nonce: false,
        })
}

/// The destination tests use: the operator's choice, else the automatic
/// default. Returns the setting and its mode (automatic, preset id or
/// custom).
pub fn effective_destination(c: &Connection) -> rusqlite::Result<(DestinationSetting, String)> {
    let stored: Option<DestinationSetting> = crate::settings::get(c, SETTING_DESTINATION)?;
    Ok(match stored {
        None => (preset(PRESETS[0].0).expect("preset"), "automatic".into()),
        Some(d) => {
            let mode = PRESETS
                .iter()
                .find(|p| p.2 == d.url && d.marker.is_none() && !d.echo_nonce)
                .map_or("custom", |p| p.0);
            (d, mode.into())
        }
    })
}

/// The engine binary: `$IVM_SHOES`, else the packaged path.
pub fn engine_path() -> Option<std::path::PathBuf> {
    std::env::var_os("IVM_SHOES")
        .map(std::path::PathBuf::from)
        .or_else(|| Some("/usr/lib/ivm/shoes".into()))
        .filter(|p| p.is_file())
}

pub fn env_from(conn: &Connection) -> Env {
    let mut e = Env::system(engine_path());
    if let Ok(Some(v)) = crate::settings::get::<Vec<ipnet::IpNet>>(conn, SETTING_ALLOW_PRIVATE) {
        e.allow_private = v;
    }
    e
}

#[derive(Debug, Clone, Serialize)]
pub struct Subscription {
    pub id: i64,
    pub name: String,
    pub host_hint: String,
    pub interval_s: u32,
    pub test_interval_s: u32,
    pub enabled: bool,
    pub last_fetch_ms: Option<i64>,
    pub last_ok_ms: Option<i64>,
    pub last_error: Option<String>,
    pub last_format: Option<String>,
    pub parse_issues: i64,
    pub duplicates: i64,
    pub used_bytes: Option<i64>,
    pub total_bytes: Option<i64>,
    pub expire_ms: Option<i64>,
    #[serde(skip)]
    pub secret_id: String,
}

impl Subscription {
    pub fn plan(&self) -> crate::diagnose::config::Plan {
        crate::diagnose::config::Plan {
            used: self.used_bytes,
            total: self.total_bytes,
            expire_ms: self.expire_ms,
        }
    }
}

fn hex<const N: usize>() -> String {
    crate::secrets::random_bytes::<N>()
        .unwrap_or([0; N])
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn mask_host(h: &str) -> String {
    // Keep only the registrable tail: enough to recognize, not to reuse.
    let parts: Vec<&str> = h.split('.').collect();
    if h.parse::<std::net::IpAddr>().is_ok() || parts.len() <= 2 {
        return "…".into();
    }
    format!("….{}", parts[parts.len() - 2..].join("."))
}

#[derive(Debug, thiserror::Error)]
pub enum SubError {
    #[error(transparent)]
    Sql(#[from] rusqlite::Error),
    #[error(transparent)]
    Secret(#[from] crate::secrets::SecretError),
    #[error("a subscription named {0:?} already exists")]
    Duplicate(String),
    #[error("{0}")]
    Invalid(String),
}

/// Marker for a pasted source (configuration text instead of a feed URL),
/// stored sealed like a URL. It never leaves this host.
pub const INLINE: &str = "ivm-inline:\n";
pub const MAX_INLINE_BYTES: usize = 512 * 1024;

/// Add pasted configuration text (share URIs, JSON, Clash YAML or a
/// WireGuard file). Parsed now; nothing is stored when nothing is usable.
pub fn add_inline(
    db: &mut Db,
    key: &MasterKey,
    name: &str,
    content: &str,
    test_interval_s: u32,
) -> Result<i64, SubError> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > 48 || name.chars().any(char::is_control) {
        return Err(SubError::Invalid(
            "name must be 1-48 printable characters".into(),
        ));
    }
    if content.len() > MAX_INLINE_BYTES {
        return Err(SubError::Invalid(format!(
            "pasted text is larger than {MAX_INLINE_BYTES} bytes"
        )));
    }
    parse::parse_feed(content.as_bytes()).map_err(|e| SubError::Invalid(e.to_string()))?;
    if db
        .connection()
        .query_row(
            "SELECT 1 FROM subscriptions WHERE name = ?1",
            [name],
            |_| Ok(()),
        )
        .optional()?
        .is_some()
    {
        return Err(SubError::Duplicate(name.into()));
    }
    let sid = format!("sub:{}", hex::<12>());
    let sealed = SecretString::new(format!("{INLINE}{content}"));
    SecretStore { key }.put(db, &sid, "subscription-inline", &sealed)?;
    db.connection().execute(
        "INSERT INTO subscriptions(name, secret_id, host_hint, interval_s, test_interval_s, created_ms) VALUES (?1, ?2, 'pasted', 86400, ?3, ?4)",
        params![name, sid, test_interval_s.clamp(60, 86_400), UnixMillis::now().0],
    )?;
    Ok(db.connection().last_insert_rowid())
}

pub fn add(
    db: &mut Db,
    key: &MasterKey,
    name: &str,
    url: &str,
    interval_s: u32,
    test_interval_s: u32,
) -> Result<i64, SubError> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > 48 || name.chars().any(char::is_control) {
        return Err(SubError::Invalid(
            "name must be 1-48 printable characters".into(),
        ));
    }
    let host = fetch::validate(url).map_err(|e| SubError::Invalid(e.to_string()))?;
    if db
        .connection()
        .query_row(
            "SELECT 1 FROM subscriptions WHERE name = ?1",
            [name],
            |_| Ok(()),
        )
        .optional()?
        .is_some()
    {
        return Err(SubError::Duplicate(name.into()));
    }
    let sid = format!("sub:{}", hex::<12>());
    SecretStore { key }.put(db, &sid, "subscription-url", &SecretString::new(url.trim()))?;
    db.connection().execute(
        "INSERT INTO subscriptions(name, secret_id, host_hint, interval_s, test_interval_s, created_ms) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![name, sid, mask_host(&host), interval_s.clamp(300, 86_400), test_interval_s.clamp(60, 86_400), UnixMillis::now().0],
    )?;
    Ok(db.connection().last_insert_rowid())
}

pub fn list(c: &Connection) -> rusqlite::Result<Vec<Subscription>> {
    let mut st = c.prepare(
        "SELECT id, name, host_hint, interval_s, test_interval_s, enabled, last_fetch_ms, last_ok_ms, last_error, last_format, parse_issues, duplicates, secret_id, used_bytes, total_bytes, expire_ms FROM subscriptions ORDER BY id",
    )?;
    st.query_map([], |r| {
        Ok(Subscription {
            id: r.get(0)?,
            name: r.get(1)?,
            host_hint: r.get(2)?,
            interval_s: u32::try_from(r.get::<_, i64>(3)?).unwrap_or(3600),
            test_interval_s: u32::try_from(r.get::<_, i64>(4)?).unwrap_or(600),
            enabled: r.get::<_, i64>(5)? == 1,
            last_fetch_ms: r.get(6)?,
            last_ok_ms: r.get(7)?,
            last_error: r.get(8)?,
            last_format: r.get(9)?,
            parse_issues: r.get(10)?,
            duplicates: r.get(11)?,
            secret_id: r.get(12)?,
            used_bytes: r.get(13)?,
            total_bytes: r.get(14)?,
            expire_ms: r.get(15)?,
        })
    })?
    .collect()
}

/// Remove the feed, its configurations, their sealed material and history.
pub fn remove(db: &mut Db, id: i64) -> rusqlite::Result<bool> {
    let tx = db.connection_mut().transaction()?;
    let secrets: Vec<String> = {
        let mut st = tx.prepare(
            "SELECT secret_id FROM subscriptions WHERE id = ?1 UNION ALL SELECT secret_id FROM sub_configs WHERE sub_id = ?1",
        )?;
        st.query_map([id], |r| r.get(0))?
            .collect::<Result<_, _>>()?
    };
    if secrets.is_empty() {
        return Ok(false);
    }
    tx.execute("DELETE FROM subscriptions WHERE id = ?1", [id])?;
    for s in secrets {
        tx.execute("DELETE FROM secrets WHERE id = ?1", [s])?;
    }
    tx.commit()?;
    Ok(true)
}

pub fn set_enabled(c: &Connection, id: i64, on: bool) -> rusqlite::Result<bool> {
    Ok(c.execute(
        "UPDATE subscriptions SET enabled = ?2 WHERE id = ?1",
        params![id, i64::from(on)],
    )? == 1)
}

pub fn url(
    db: &Db,
    key: &MasterKey,
    s: &Subscription,
) -> Result<SecretString, crate::secrets::SecretError> {
    SecretStore { key }.get(db, &s.secret_id)
}

#[derive(Debug, Clone, Default, Serialize, PartialEq, Eq)]
pub struct Reconciled {
    pub added: usize,
    pub returned: usize,
    pub removed: usize,
    pub unchanged: usize,
}

/// Apply a valid refresh atomically. Never called for failed or empty feeds.
pub fn reconcile(
    db: &mut Db,
    key: &MasterKey,
    sub: i64,
    parsed: &parse::Parsed,
    now: UnixMillis,
) -> Result<Reconciled, SubError> {
    let mut rec = Reconciled::default();
    let sealed: Vec<(String, crate::storage::SecretRecord)> = parsed
        .configs
        .iter()
        .map(|c| {
            let sid = format!("cfg:{}", c.identity());
            let rec = key.seal(
                &sid,
                "subscription-config",
                &SecretString::new(serde_json::to_string(c).unwrap_or_default()),
            )?;
            Ok((sid, rec))
        })
        .collect::<Result<_, crate::secrets::SecretError>>()?;
    let tx = db.connection_mut().transaction()?;
    let existing: HashMap<String, Option<i64>> = {
        let mut st = tx.prepare("SELECT id, removed_ms FROM sub_configs WHERE sub_id = ?1")?;
        st.query_map([sub], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<Result<_, _>>()?
    };
    let mut present = HashSet::new();
    let mut groups: HashMap<&str, String> = HashMap::new();
    for (i, (c, (sid, sealed))) in parsed.configs.iter().zip(sealed).enumerate() {
        let name = parsed.names.get(i).cloned().flatten();
        let id = c.identity();
        present.insert(id.clone());
        let group = &*groups.entry(&c.server).or_insert_with(|| id.clone());
        match existing.get(&id) {
            None => {
                // The identity may belong to another feed: keep one row.
                let taken: bool = tx
                    .query_row("SELECT 1 FROM sub_configs WHERE id = ?1", [&id], |_| Ok(()))
                    .optional()?
                    .is_some();
                if taken {
                    continue;
                }
                tx.execute(
                    "INSERT INTO secrets(id, purpose, key_version, nonce, ciphertext, created_ms, rotated_ms) VALUES (?1, ?2, ?3, ?4, ?5, ?6, NULL)
                     ON CONFLICT(id) DO UPDATE SET nonce = excluded.nonce, ciphertext = excluded.ciphertext",
                    params![sid, sealed.purpose, sealed.key_version, sealed.nonce, sealed.ciphertext, now.0],
                )?;
                tx.execute(
                    "INSERT INTO sub_configs(id, sub_id, family, transport, secret_id, first_seen_ms, last_seen_ms, name, server_group) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?6, ?7, ?8)",
                    params![id, sub, serde_json::to_value(c.family).ok().and_then(|v| v.as_str().map(str::to_string)), c.transport_name(), sid, now.0, name, group],
                )?;
                rec.added += 1;
            }
            Some(removed) => {
                tx.execute(
                    "UPDATE sub_configs SET last_seen_ms = ?2, removed_ms = NULL, name = ?3, server_group = ?4 WHERE id = ?1",
                    params![id, now.0, name, group],
                )?;
                if removed.is_some() {
                    rec.returned += 1;
                } else {
                    rec.unchanged += 1;
                }
            }
        }
    }
    for (id, removed) in &existing {
        if !present.contains(id) && removed.is_none() {
            tx.execute(
                "UPDATE sub_configs SET removed_ms = ?2 WHERE id = ?1",
                params![id, now.0],
            )?;
            rec.removed += 1;
        }
    }
    tx.execute(
        "UPDATE subscriptions SET last_fetch_ms = ?2, last_ok_ms = ?2, last_error = NULL, last_format = ?3, parse_issues = ?4, duplicates = ?5 WHERE id = ?1",
        params![sub, now.0, parsed.format, parsed.issues.len() as i64, parsed.duplicates as i64],
    )?;
    tx.execute(
        "INSERT OR REPLACE INTO sub_fetches(sub_id, ts_ms, ok, configs, parse_issues, error) VALUES (?1, ?2, 1, ?3, ?4, NULL)",
        params![sub, now.0, present.len() as i64, parsed.issues.len() as i64],
    )?;
    tx.commit()?;
    Ok(rec)
}

pub fn record_fetch_error(
    c: &Connection,
    sub: i64,
    err: &str,
    now: UnixMillis,
) -> rusqlite::Result<()> {
    c.execute(
        "UPDATE subscriptions SET last_fetch_ms = ?2, last_error = ?3 WHERE id = ?1",
        params![sub, now.0, crate::redact::redact(err).into_owned()],
    )?;
    c.execute(
        "INSERT OR REPLACE INTO sub_fetches(sub_id, ts_ms, ok, configs, parse_issues, error) VALUES (?1, ?2, 0, NULL, NULL, ?3)",
        params![sub, now.0, crate::redact::redact(err).into_owned()],
    )?;
    Ok(())
}

/// Download, parse and reconcile one feed.
pub async fn refresh(
    db: &Arc<Mutex<Db>>,
    key: &Arc<MasterKey>,
    sub: &Subscription,
) -> Result<(parse::Parsed, Reconciled), String> {
    let (u, env) = {
        let g = lock(db);
        (
            url(&g, key, sub).map_err(|e| e.to_string())?,
            env_from(g.connection()),
        )
    };
    let now = UnixMillis::now();
    let fetched = match u.expose().strip_prefix(INLINE) {
        Some(text) => Ok(fetch::Feed {
            body: text.as_bytes().to_vec(),
            plan: Default::default(),
        }),
        None => fetch::get(u.expose(), &env, parse::MAX_FEED_BYTES).await,
    };
    let fetch::Feed { body, plan } = match fetched {
        Ok(b) => b,
        Err(e) => {
            let _ = record_fetch_error(
                lock(db).connection(),
                sub.id,
                &format!("fetch failed: {e}"),
                now,
            );
            return Err(format!("fetch failed: {e}"));
        }
    };
    let parsed = match parse::parse_feed(&body) {
        Ok(p) => p,
        Err(e) => {
            let _ = record_fetch_error(
                lock(db).connection(),
                sub.id,
                &format!("parse failed: {e}"),
                now,
            );
            return Err(format!("parse failed: {e}"));
        }
    };
    let mut g = lock(db);
    let rec = reconcile(&mut g, key, sub.id, &parsed, now).map_err(|e| e.to_string())?;
    let _ = g.connection().execute(
        "UPDATE subscriptions SET used_bytes = ?2, total_bytes = ?3, expire_ms = ?4 WHERE id = ?1",
        params![sub.id, plan.used, plan.total, plan.expire_ms],
    );
    Ok((parsed, rec))
}

#[derive(Debug, Clone, Serialize)]
pub struct ConfigRow {
    pub id: String,
    pub sub_id: i64,
    pub label: String,
    pub family: String,
    pub transport: String,
    pub removed_ms: Option<i64>,
    #[serde(skip)]
    pub secret_id: String,
    /// The share-link remark, when the feed provides one.
    pub name: Option<String>,
    /// Country from a flag in the name, when present.
    pub country: Option<String>,
    /// Same value: same server.
    #[serde(skip)]
    pub group: Option<String>,
}

pub fn configs(
    c: &Connection,
    sub: Option<i64>,
    include_removed: bool,
) -> rusqlite::Result<Vec<ConfigRow>> {
    let mut st = c.prepare(
        "SELECT id, sub_id, family, transport, removed_ms, secret_id, name, server_group FROM sub_configs
         WHERE (?1 IS NULL OR sub_id = ?1) AND (?2 = 1 OR removed_ms IS NULL) ORDER BY sub_id, first_seen_ms, id",
    )?;
    st.query_map(params![sub, i64::from(include_removed)], |r| {
        let id: String = r.get(0)?;
        let family: String = r.get(2)?;
        let fam =
            serde_json::from_value::<parse::Family>(serde_json::Value::String(family.clone())).ok();
        let name: Option<String> = r.get(6)?;
        Ok(ConfigRow {
            label: name.clone().unwrap_or_else(|| {
                format!(
                    "{} #{}",
                    fam.map_or("?", parse::Family::label),
                    &id[..6.min(id.len())]
                )
            }),
            country: name.as_deref().and_then(parse::flag_country),
            name,
            id,
            sub_id: r.get(1)?,
            family,
            transport: r.get(3)?,
            removed_ms: r.get(4)?,
            secret_id: r.get(5)?,
            group: r.get(7)?,
        })
    })?
    .collect()
}

pub fn config_material(db: &Db, key: &MasterKey, row: &ConfigRow) -> Option<ProxyConfig> {
    let s = SecretStore { key }.get(db, &row.secret_id).ok()?;
    serde_json::from_str(s.expose()).ok()
}

pub fn record_test(
    c: &Connection,
    config: &str,
    ts: UnixMillis,
    r: &TestResult,
) -> rusqlite::Result<()> {
    c.execute(
        "INSERT OR REPLACE INTO config_tests(config_id, ts_ms, outcome, stage, reason, resolve_ms, connect_ms, handshake_ms, request_ms, cert_unverified, engine, bound)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
        params![
            config, ts.0, r.outcome.as_str(), r.stage, r.reason, r.timings.resolve_ms, r.timings.connect_ms,
            r.timings.handshake_ms, r.timings.request_ms, i64::from(r.cert_unverified), r.engine, r.bound
        ],
    )?;
    Ok(())
}

#[derive(Debug, Clone, Serialize)]
pub struct StoredTest {
    pub ts_ms: i64,
    pub outcome: String,
    pub stage: i64,
    pub reason: String,
    pub request_ms: Option<f64>,
    pub handshake_ms: Option<f64>,
    pub cert_unverified: bool,
    pub engine: String,
}

pub fn recent_tests(c: &Connection, config: &str, n: u32) -> rusqlite::Result<Vec<StoredTest>> {
    let mut st = c.prepare(
        "SELECT ts_ms, outcome, stage, reason, request_ms, handshake_ms, cert_unverified, engine FROM config_tests WHERE config_id = ?1 ORDER BY ts_ms DESC LIMIT ?2",
    )?;
    let mut v: Vec<StoredTest> = st
        .query_map(params![config, n], |r| {
            Ok(StoredTest {
                ts_ms: r.get(0)?,
                outcome: r.get(1)?,
                stage: r.get(2)?,
                reason: r.get(3)?,
                request_ms: r.get(4)?,
                handshake_ms: r.get(5)?,
                cert_unverified: r.get::<_, i64>(6)? == 1,
                engine: r.get(7)?,
            })
        })?
        .collect::<Result<_, _>>()?;
    v.reverse();
    Ok(v)
}

/// Health summary for one configuration over `window_ms`: availability uses
/// known outcomes only as denominator; coverage = known / attempted.
#[derive(Debug, Clone, Serialize)]
pub struct Health {
    pub last_attempt_ms: Option<i64>,
    pub last_success_ms: Option<i64>,
    pub last_outcome: Option<String>,
    pub failed_stage: Option<i64>,
    pub last_reason: Option<String>,
    pub latency_ms: Option<f64>,
    pub availability_pct: Option<f64>,
    pub coverage_pct: Option<f64>,
    pub attempts: i64,
    /// Last transition from failing to verified.
    pub last_recovery_ms: Option<i64>,
    pub cert_unverified: bool,
}

/// What the last test says about a configuration now: "working", "failed" or
/// "unconfirmed" (not testable, no clear answer, or too old to count).
pub fn config_state(
    outcome: Option<&str>,
    at_ms: Option<i64>,
    test_interval_s: u32,
    now: i64,
) -> &'static str {
    let max_age = (i64::from(test_interval_s) * 3000).max(15 * 60_000);
    match (outcome, at_ms) {
        (None | Some("waiting" | "inconclusive" | "unsupported" | "unknown"), _) => "unconfirmed",
        (_, Some(t)) if now - t > max_age => "unconfirmed",
        (Some("verified"), _) => "working",
        _ => "failed",
    }
}

pub fn health(c: &Connection, config: &str, now: i64, window_ms: i64) -> rusqlite::Result<Health> {
    let rows: Vec<(i64, String, i64, String, Option<f64>, i64)> = {
        let mut st = c.prepare(
            "SELECT ts_ms, outcome, stage, reason, request_ms, cert_unverified FROM config_tests WHERE config_id = ?1 AND ts_ms >= ?2 ORDER BY ts_ms",
        )?;
        st.query_map(params![config, now - window_ms], |r| {
            Ok((
                r.get(0)?,
                r.get(1)?,
                r.get(2)?,
                r.get(3)?,
                r.get(4)?,
                r.get(5)?,
            ))
        })?
        .collect::<Result<_, _>>()?
    };
    let known: Vec<_> = rows
        .iter()
        .filter(|r| !matches!(r.1.as_str(), "inconclusive" | "waiting" | "unsupported"))
        .collect();
    let ok = known.iter().filter(|r| r.1 == "verified").count();
    let mut last_recovery = None;
    for w in known.windows(2) {
        if w[0].1 != "verified" && w[1].1 == "verified" {
            last_recovery = Some(w[1].0);
        }
    }
    let last = rows.last();
    let last_success: Option<i64> = c
        .query_row(
            "SELECT MAX(ts_ms) FROM config_tests WHERE config_id = ?1 AND outcome = 'verified'",
            [config],
            |r| r.get(0),
        )
        .optional()?
        .flatten();
    Ok(Health {
        last_attempt_ms: last.map(|r| r.0),
        last_success_ms: last_success,
        last_outcome: last.map(|r| r.1.clone()),
        failed_stage: last.filter(|r| r.1 != "verified").map(|r| r.2),
        last_reason: last.filter(|r| r.1 != "verified").map(|r| r.3.clone()),
        latency_ms: rows
            .iter()
            .rev()
            .find(|r| r.1 == "verified")
            .and_then(|r| r.4),
        availability_pct: (!known.is_empty()).then(|| ok as f64 * 100.0 / known.len() as f64),
        coverage_pct: (!rows.is_empty()).then(|| known.len() as f64 * 100.0 / rows.len() as f64),
        attempts: rows.len() as i64,
        last_recovery_ms: last_recovery,
        cert_unverified: last.is_some_and(|r| r.5 == 1),
    })
}

pub fn prune(c: &Connection, now: UnixMillis) -> rusqlite::Result<()> {
    c.execute(
        "DELETE FROM config_tests WHERE ts_ms < ?1",
        [now.0 - RETENTION_MS],
    )?;
    c.execute(
        "DELETE FROM sub_fetches WHERE ts_ms < ?1",
        [now.0 - RETENTION_MS],
    )?;
    let gone: Vec<String> = {
        let mut st = c.prepare(
            "SELECT secret_id FROM sub_configs WHERE removed_ms IS NOT NULL AND removed_ms < ?1",
        )?;
        st.query_map([now.0 - RETENTION_MS], |r| r.get(0))?
            .collect::<Result<_, _>>()?
    };
    for s in gone {
        c.execute("DELETE FROM sub_configs WHERE secret_id = ?1", [&s])?;
        c.execute("DELETE FROM secrets WHERE id = ?1", [&s])?;
    }
    Ok(())
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// At most this many configuration tests run at the same time.
pub const MAX_PARALLEL_TESTS: usize = 2;

/// Refreshes feeds and tests configurations on their schedules.
pub struct SubRunner {
    db: Arc<Mutex<Db>>,
    key: Arc<MasterKey>,
    permits: Arc<tokio::sync::Semaphore>,
    busy: Mutex<HashSet<String>>,
    next_fetch: Mutex<HashMap<i64, std::time::Instant>>,
    next_test: Mutex<HashMap<String, std::time::Instant>>,
    shutdown: tokio_util::sync::CancellationToken,
}

impl SubRunner {
    pub fn new(
        db: Arc<Mutex<Db>>,
        key: Arc<MasterKey>,
        shutdown: tokio_util::sync::CancellationToken,
    ) -> Arc<Self> {
        let orphans = crate::proxytest::shoes::reap_orphans();
        if orphans > 0 {
            tracing::warn!(
                count = orphans,
                "stopped orphaned test workers from a previous run"
            );
        }
        Arc::new(Self {
            db,
            key,
            permits: Arc::new(tokio::sync::Semaphore::new(MAX_PARALLEL_TESTS)),
            busy: Mutex::new(HashSet::new()),
            next_fetch: Mutex::new(HashMap::new()),
            next_test: Mutex::new(HashMap::new()),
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
        let (subs, dest) = tokio::task::spawn_blocking(move || {
            let g = lock(&db);
            let subs = list(g.connection())?;
            let dest = Some(effective_destination(g.connection())?.0);
            Ok::<_, rusqlite::Error>((subs, dest))
        })
        .await
        .map_err(|e| crate::runtime::JobError(e.to_string()))?
        .map_err(|e| crate::runtime::JobError(e.to_string()))?;
        let now = std::time::Instant::now();
        for s in subs.iter().filter(|s| s.enabled) {
            let key = format!("feed:{}", s.id);
            let due = lock(&self.next_fetch).get(&s.id).is_none_or(|t| now >= *t);
            if due && lock(&self.busy).insert(key.clone()) {
                let me = self.clone();
                let s = s.clone();
                tokio::spawn(async move {
                    let ok = refresh(&me.db, &me.key, &s).await.is_ok();
                    let wait = if ok {
                        s.interval_s
                    } else {
                        s.interval_s.min(900)
                    };
                    lock(&me.next_fetch).insert(
                        s.id,
                        std::time::Instant::now() + Duration::from_secs(u64::from(wait)),
                    );
                    lock(&me.busy).remove(&key);
                });
            }
        }
        // Configuration tests need a destination (V01): the operator's or
        // the automatic default.
        let Some(dest) = dest.and_then(|d| d.destination().ok()) else {
            return Ok(());
        };
        let db = self.db.clone();
        let rows =
            tokio::task::spawn_blocking(move || configs(lock(&db).connection(), None, false))
                .await
                .map_err(|e| crate::runtime::JobError(e.to_string()))?
                .map_err(|e| crate::runtime::JobError(e.to_string()))?;
        let intervals: HashMap<i64, u32> = subs
            .iter()
            .filter(|s| s.enabled)
            .map(|s| (s.id, s.test_interval_s))
            .collect();
        for row in rows {
            let Some(interval) = intervals.get(&row.sub_id).copied() else {
                continue;
            };
            if lock(&self.next_test).get(&row.id).is_some_and(|t| now < *t)
                || lock(&self.busy).contains(&row.id)
            {
                continue;
            }
            let Ok(permit) = self.permits.clone().try_acquire_owned() else {
                break;
            };
            lock(&self.busy).insert(row.id.clone());
            let me = self.clone();
            let dest = dest.clone();
            tokio::spawn(async move {
                let _p = permit;
                me.test_one(&row, &dest).await;
                lock(&me.next_test).insert(
                    row.id.clone(),
                    std::time::Instant::now() + Duration::from_secs(u64::from(interval)),
                );
                lock(&me.busy).remove(&row.id);
            });
        }
        Ok(())
    }

    async fn test_one(&self, row: &ConfigRow, dest: &Destination) -> Option<TestResult> {
        let (cfg, env) = {
            let g = lock(&self.db);
            (
                config_material(&g, &self.key, row),
                env_from(g.connection()),
            )
        };
        let r = match cfg {
            Some(c) => tokio::select! {
                () = self.shutdown.cancelled() => return None,
                r = crate::proxytest::run(&c, dest, &env) => {
                    crate::proxytest::guard_shared_destination(r, dest, &env).await
                }
            },
            None => TestResult {
                outcome: Outcome::Inconclusive,
                stage: 1,
                reason: "stored configuration cannot be opened".into(),
                timings: Default::default(),
                cert_unverified: false,
                engine: String::new(),
                bound: None,
            },
        };
        let _ = record_test(lock(&self.db).connection(), &row.id, UnixMillis::now(), &r);
        Some(r)
    }
}

/// Run one configuration test now (operator action).
pub async fn test_now(
    db: &Arc<Mutex<Db>>,
    key: &Arc<MasterKey>,
    config_id: &str,
) -> Option<TestResult> {
    let (row, dest, cfg, env) = {
        let g = lock(db);
        let row = configs(g.connection(), None, false)
            .ok()?
            .into_iter()
            .find(|r| r.id == config_id)?;
        let dest = effective_destination(g.connection()).ok().map(|d| d.0);
        let cfg = config_material(&g, key, &row);
        (row, dest, cfg, env_from(g.connection()))
    };
    let r = match (dest.and_then(|d| d.destination().ok()), cfg) {
        (Some(d), Some(c)) => {
            let r = crate::proxytest::run(&c, &d, &env).await;
            crate::proxytest::guard_shared_destination(r, &d, &env).await
        }
        (None, _) => TestResult {
            outcome: Outcome::Waiting,
            stage: 1,
            reason: "no approved test destination; traffic tests are waiting".into(),
            timings: Default::default(),
            cert_unverified: false,
            engine: String::new(),
            bound: None,
        },
        (_, None) => return None,
    };
    if r.outcome != Outcome::Waiting {
        let _ = record_test(lock(db).connection(), &row.id, UnixMillis::now(), &r);
    }
    Some(r)
}

#[cfg(test)]
mod tests;
