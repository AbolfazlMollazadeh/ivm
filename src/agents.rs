//! Remote server agents ("server nodes"), Mother side and shared wire types.
//!
//! An agent is an IVM installation on another server that only connects
//! outward to the Mother server: it pairs once with a one-time code, then
//! sends a heartbeat with its resource summary and the results of the network
//! checks assigned to it, and receives its current check list in the reply.
//! The Mother never connects to an agent and never sends it commands.
//!
//! Secrets: the pairing code and the agent token are random, shown or sent
//! once, and stored here only as SHA-256 hashes. Revoking deletes the agent,
//! its samples and its checks; its token stops working at once.

use crate::domain::UnixMillis;
use crate::probes::{CheckOutcome, Protocol};
use crate::targets::{self, Families};
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;

/// Heartbeat period asked of every agent.
pub const HEARTBEAT_S: u32 = 30;
/// An agent is offline after this long without a heartbeat.
pub const OFFLINE_AFTER_MS: i64 = 3 * HEARTBEAT_S as i64 * 1000 + 15_000;
/// Pairing codes expire after 15 minutes.
pub const PAIRING_TTL_MS: i64 = 15 * 60_000;
const MAX_PENDING: i64 = 20;
const MAX_RESULTS: usize = 500;
const KEEP_SAMPLES_MS: i64 = 30 * 86_400_000;
/// Unambiguous alphabet (no 0/O, 1/I/L).
const CODE_ALPHABET: &[u8] = b"23456789ABCDEFGHJKMNPQRSTUVWXYZ";

#[derive(Debug, thiserror::Error)]
pub enum AgentError {
    #[error("{0}")]
    Invalid(&'static str),
    #[error("database error: {0}")]
    Sql(#[from] rusqlite::Error),
    #[error("random number generator unavailable")]
    Rng,
}

// ------------------------------------------------------------------ wire

/// Resource summary measured on the agent. Missing values stay missing.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Metrics {
    pub cpu_pct: Option<f64>,
    pub mem_pct: Option<f64>,
    pub disk_pct: Option<f64>,
    pub swap_pct: Option<f64>,
    pub load1: Option<f64>,
    pub rx_bps: Option<f64>,
    pub tx_bps: Option<f64>,
    pub uptime_s: Option<u64>,
    /// Further metrics by name; sent only to a Mother that announces
    /// [`EXTENDED`].
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub extra: BTreeMap<String, f64>,
}

/// Feature a Mother announces in its reply when it accepts the 1.0.7 fields.
/// Older releases refuse unknown fields, so a node must not send them first.
pub const EXTENDED: &str = "extended";
/// Round trip from the node to the Mother in ms, measured by the TCP connect
/// of its reports. One of [`Metrics::extra`].
pub const RTT: &str = "mother_rtt_ms";

/// One check outcome reported by an agent.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct AgentResult {
    pub target_id: i64,
    pub family: String,
    pub ts_ms: i64,
    pub outcome: CheckOutcome,
    pub stage: String,
    pub reason: Option<String>,
    pub latency_ms: Option<f64>,
    pub rtt_min_ms: Option<f64>,
    pub rtt_avg_ms: Option<f64>,
    pub rtt_max_ms: Option<f64>,
    pub jitter_ms: Option<f64>,
    pub sent: Option<u32>,
    pub received: Option<u32>,
    pub detail: Option<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub facts: BTreeMap<String, f64>,
}

impl AgentResult {
    pub fn from_check(target_id: i64, ts_ms: i64, r: &crate::probes::CheckResult) -> Self {
        Self {
            target_id,
            family: r.family.as_str().into(),
            ts_ms,
            outcome: r.outcome,
            stage: r.stage.into(),
            reason: r.reason.map(str::to_string),
            latency_ms: r.latency_ms,
            rtt_min_ms: r.rtt_min_ms,
            rtt_avg_ms: r.rtt_avg_ms,
            rtt_max_ms: r.rtt_max_ms,
            jitter_ms: r.jitter_ms,
            sent: r.sent,
            received: r.received,
            detail: r.detail.clone(),
            facts: r.facts.iter().map(|f| (f.0.to_string(), f.1)).collect(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Heartbeat {
    pub hostname: String,
    pub version: String,
    pub metrics: Metrics,
    #[serde(default)]
    pub results: Vec<AgentResult>,
    /// Finished diagnoses; only for a Mother that announces [`EXTENDED`].
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub done: Vec<crate::diagnose::TaskResult>,
    /// Clock, stops and interruptions; only for such a Mother, too.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub life: Option<LifeSigns>,
}

/// What a node says about itself, to explain silence and restarts later.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LifeSigns {
    pub time_ms: i64,
    /// The last report before an orderly stop.
    pub stopping: bool,
    /// The run before this one ended without a normal stop.
    pub crashed: bool,
    /// Why it could not report for a while, in its own words.
    pub outage: Option<String>,
}

/// A network check the agent should run.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Assignment {
    pub id: i64,
    pub protocol: Protocol,
    pub host: String,
    pub port: Option<u16>,
    pub path: Option<String>,
    pub expect: Option<String>,
    pub families: Families,
    pub interval_s: u32,
    pub timeout_ms: u32,
    #[serde(default, skip_serializing_if = "crate::probes::Options::is_empty")]
    pub options: crate::probes::Options,
}

impl Assignment {
    pub fn spec(&self) -> crate::probes::TargetSpec {
        crate::probes::TargetSpec {
            protocol: self.protocol,
            host: self.host.clone(),
            port: self.port,
            path: self.path.clone(),
            expect: self.expect.clone(),
            timeout: std::time::Duration::from_millis(u64::from(self.timeout_ms)),
            options: self.options.clone(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HeartbeatReply {
    pub interval_s: u32,
    #[serde(deserialize_with = "known_checks")]
    pub checks: Vec<Assignment>,
    #[serde(default)]
    pub features: Vec<String>,
    /// Diagnoses this node should have running; others are stopped.
    #[serde(default, deserialize_with = "known_tasks")]
    pub tasks: Vec<crate::diagnose::Task>,
    /// Checks to run now, whatever their schedule.
    #[serde(default)]
    pub run_now: Vec<i64>,
}

/// Tasks of a newer Mother that this release does not know are skipped.
fn known_tasks<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> Result<Vec<crate::diagnose::Task>, D::Error> {
    Ok(Vec::<serde_json::Value>::deserialize(d)?
        .into_iter()
        .filter_map(|v| serde_json::from_value(v).ok())
        .collect())
}

/// "Test now" for monitors of nodes, until their next heartbeat.
static RUN_NOW: std::sync::Mutex<BTreeMap<i64, Vec<i64>>> = std::sync::Mutex::new(BTreeMap::new());

pub fn run_soon(agent: i64, target: i64) {
    let mut m = RUN_NOW
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let v = m.entry(agent).or_default();
    if !v.contains(&target) && v.len() < 50 {
        v.push(target);
    }
}

pub fn take_run_now(agent: i64) -> Vec<i64> {
    RUN_NOW
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .remove(&agent)
        .unwrap_or_default()
}

/// Checks this release cannot read (a newer Mother's protocol types) are
/// skipped instead of refusing the whole list.
fn known_checks<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Vec<Assignment>, D::Error> {
    Ok(Vec::<serde_json::Value>::deserialize(d)?
        .into_iter()
        .filter_map(|v| serde_json::from_value(v).ok())
        .collect())
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct JoinRequest {
    pub code: String,
    pub hostname: String,
    pub version: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JoinReply {
    pub id: i64,
    pub name: String,
    pub token: String,
    pub interval_s: u32,
}

// ------------------------------------------------------------------ helpers

pub fn hash(secret: &str) -> Vec<u8> {
    Sha256::digest(secret.trim().as_bytes()).to_vec()
}

fn random_bytes<const N: usize>() -> Result<[u8; N], AgentError> {
    let mut b = [0u8; N];
    getrandom::getrandom(&mut b).map_err(|_| AgentError::Rng)?;
    Ok(b)
}

/// A one-time pairing code like `7KQ2M-XR4PT` (50 bits).
pub fn new_code() -> Result<String, AgentError> {
    let b = random_bytes::<10>()?;
    let mut s = String::with_capacity(11);
    for (i, x) in b.iter().enumerate() {
        if i == 5 {
            s.push('-');
        }
        // 256 % 31 bias is negligible for a 15-minute, rate-limited code.
        s.push(CODE_ALPHABET[usize::from(*x) % CODE_ALPHABET.len()] as char);
    }
    Ok(s)
}

/// Normalise what the operator typed: case, spaces and dashes do not matter.
pub fn normalize_code(s: &str) -> String {
    let c: String = s
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| c.to_ascii_uppercase())
        .collect();
    if c.len() == 10 {
        format!("{}-{}", &c[..5], &c[5..])
    } else {
        c
    }
}

fn new_token() -> Result<String, AgentError> {
    use base64::Engine;
    Ok(base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(random_bytes::<32>()?))
}

pub fn valid_name(n: &str) -> Result<String, AgentError> {
    let n = n.trim();
    if n.is_empty() || n.chars().count() > 40 || n.chars().any(char::is_control) {
        return Err(AgentError::Invalid(
            "Give the node a name of 1 to 40 characters.",
        ));
    }
    Ok(n.to_string())
}

fn clean_text(s: &str, max: usize) -> String {
    s.chars()
        .filter(|c| !c.is_control())
        .take(max)
        .collect::<String>()
        .trim()
        .to_string()
}

fn code_ok(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 40
        && s.bytes()
            .all(|b| b.is_ascii_lowercase() || b == b'_' || b.is_ascii_digit())
}

fn pct(v: Option<f64>) -> Option<f64> {
    v.filter(|x| x.is_finite() && (0.0..=100.0).contains(x))
}

fn nonneg(v: Option<f64>) -> Option<f64> {
    v.filter(|x| x.is_finite() && *x >= 0.0)
}

/// Named numbers of a node, checked and bounded.
fn numbers(m: &BTreeMap<String, f64>, max: usize) -> impl Iterator<Item = (&str, f64)> {
    m.iter()
        .filter(|(k, _)| code_ok(k))
        .take(max)
        .map(|(k, v)| (k.as_str(), *v))
}

// ------------------------------------------------------------------ store

/// A pairing that waits for its node. Never holds the code: only its hash
/// is stored, so a lost command is replaced, not shown again.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct PendingView {
    pub id: i64,
    pub name: String,
    pub created_ms: i64,
    pub expires_ms: i64,
    /// The existing node this pairing reconnects, if any.
    pub node: Option<i64>,
}

/// Pairings that reconnect an existing node: (pairing id, node id). Kept
/// beside the pairings, so no schema change is needed.
const REPAIRS: &str = "agent_repairs";

fn repairs(conn: &Connection) -> Result<Vec<(i64, i64)>, AgentError> {
    Ok(crate::settings::get(conn, REPAIRS)?.unwrap_or_default())
}

#[derive(Debug, Clone, PartialEq)]
pub struct NewPairing {
    pub id: i64,
    pub code: String,
    pub expires_ms: i64,
}

pub fn pending(conn: &Connection, now: UnixMillis) -> Result<Vec<PendingView>, AgentError> {
    let mut st = conn.prepare(
        "SELECT rowid, name, created_ms, expires_ms FROM agent_pairings WHERE expires_ms > ?1 ORDER BY created_ms",
    )?;
    let repairs = repairs(conn)?;
    let rows = st.query_map([now.0], |r| {
        let id = r.get(0)?;
        Ok(PendingView {
            id,
            node: repairs.iter().find(|x| x.0 == id).map(|x| x.1),
            name: r.get(1)?,
            created_ms: r.get(2)?,
            expires_ms: r.get(3)?,
        })
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// Withdraw a pairing: its code stops working at once.
pub fn withdraw(conn: &Connection, id: i64, now: UnixMillis) -> Result<bool, AgentError> {
    let n = conn.execute("DELETE FROM agent_pairings WHERE rowid = ?1", [id])?;
    if n > 0 {
        conn.execute(
            "INSERT INTO audit(at_ms, actor, action, subject, outcome) VALUES (?1, 'web', 'agent.withdraw', ?2, 'ok')",
            params![now.0, id.to_string()],
        )?;
    }
    Ok(n > 0)
}

/// Create a pairing for a new node; returns the code (shown once) and
/// expiry. `replaces` withdraws an earlier pairing in the same step, so the
/// old and the new command are never valid together. With `node`, joining
/// reconnects that node: it keeps its id, monitors and history, and gets a
/// new token, so whatever used the old one is signed out.
pub fn create_pairing(
    conn: &mut Connection,
    name: &str,
    replaces: Option<i64>,
    node: Option<i64>,
    now: UnixMillis,
) -> Result<NewPairing, AgentError> {
    let name = valid_name(name)?;
    let tx = conn.transaction()?;
    if let Some(n) = node {
        let known: bool = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM agents WHERE id = ?1)",
            [n],
            |r| r.get(0),
        )?;
        if !known {
            return Err(AgentError::Invalid("This node no longer exists."));
        }
    }
    tx.execute("DELETE FROM agent_pairings WHERE expires_ms <= ?1", [now.0])?;
    if let Some(old) = replaces {
        tx.execute("DELETE FROM agent_pairings WHERE rowid = ?1", [old])?;
    }
    let pending: i64 = tx.query_row("SELECT COUNT(*) FROM agent_pairings", [], |r| r.get(0))?;
    if pending >= MAX_PENDING {
        return Err(AgentError::Invalid(
            "Too many pairings are waiting; withdraw one or let them expire first.",
        ));
    }
    let code = new_code()?;
    let expires_ms = now.0 + PAIRING_TTL_MS;
    // Ids are not reused within the process: a page that still watches a
    // withdrawn pairing must not see the next one.
    static LAST: std::sync::atomic::AtomicI64 = std::sync::atomic::AtomicI64::new(0);
    let id = {
        use std::sync::atomic::Ordering::SeqCst;
        let prev = LAST.fetch_max(now.0, SeqCst);
        if prev >= now.0 {
            LAST.fetch_add(1, SeqCst) + 1
        } else {
            now.0
        }
    };
    tx.execute(
        "INSERT INTO agent_pairings(rowid, code_hash, name, created_ms, expires_ms) VALUES (?1, ?2, ?3, ?4, ?5)",
        params![id, hash(&code), name, now.0, expires_ms],
    )?;
    let mut map = repairs(&tx)?;
    let open: Vec<i64> = self::pending(&tx, now)?.iter().map(|p| p.id).collect();
    map.retain(|x| open.contains(&x.0));
    map.extend(node.map(|n| (id, n)));
    crate::settings::put(&tx, REPAIRS, &map)?;
    tx.execute(
        "INSERT INTO audit(at_ms, actor, action, subject, outcome) VALUES (?1, 'web', 'agent.pair', ?2, 'ok')",
        params![now.0, name],
    )?;
    tx.commit()?;
    Ok(NewPairing {
        id,
        code,
        expires_ms,
    })
}

/// Which node used a pairing (this process only; for the page that waits).
static JOINED: std::sync::Mutex<std::collections::VecDeque<(i64, i64, i64)>> =
    std::sync::Mutex::new(std::collections::VecDeque::new());

/// The node and the time it joined.
pub fn joined(pairing: i64) -> Option<(i64, i64)> {
    JOINED
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .iter()
        .find(|x| x.0 == pairing)
        .map(|x| (x.1, x.2))
}

pub fn rename(conn: &Connection, agent: i64, name: &str) -> Result<bool, AgentError> {
    let name = valid_name(name)?;
    Ok(conn.execute(
        "UPDATE agents SET name = ?2 WHERE id = ?1",
        params![agent, name],
    )? > 0)
}

/// Times without a heartbeat, newest first, from the stored samples. The
/// Mother only knows that nothing arrived, never why.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Gap {
    /// Last heartbeat before the gap.
    pub from_ms: i64,
    /// First heartbeat after it; none while it lasts.
    pub to_ms: Option<i64>,
}

pub fn gaps(
    conn: &Connection,
    agent: i64,
    from: i64,
    now: UnixMillis,
) -> Result<Vec<Gap>, AgentError> {
    let mut st = conn.prepare(
        "SELECT p, ts_ms FROM (SELECT ts_ms, LAG(ts_ms) OVER (ORDER BY ts_ms) p FROM agent_samples
            WHERE agent_id = ?1 AND ts_ms >= ?2) WHERE ts_ms - p > ?3 ORDER BY ts_ms DESC LIMIT 30",
    )?;
    let mut out: Vec<Gap> = st
        .query_map(params![agent, from, OFFLINE_AFTER_MS], |r| {
            Ok(Gap {
                from_ms: r.get(0)?,
                to_ms: Some(r.get(1)?),
            })
        })?
        .collect::<Result<_, _>>()?;
    let last: Option<i64> = conn
        .query_row(
            "SELECT last_seen_ms FROM agents WHERE id = ?1",
            [agent],
            |r| r.get(0),
        )
        .optional()?
        .flatten();
    if let Some(l) = last.filter(|l| now.0 - l > OFFLINE_AFTER_MS) {
        out.insert(
            0,
            Gap {
                from_ms: l,
                to_ms: None,
            },
        );
    }
    Ok(out)
}

/// Use a pairing code once. `None` when it is unknown or expired.
pub fn join(
    conn: &mut Connection,
    req: &JoinRequest,
    addr: &str,
    now: UnixMillis,
) -> Result<Option<JoinReply>, AgentError> {
    let tx = conn.transaction()?;
    let h = hash(&normalize_code(&req.code));
    let found: Option<(i64, String)> = tx
        .query_row(
            "SELECT rowid, name FROM agent_pairings WHERE code_hash = ?1 AND expires_ms > ?2",
            params![h, now.0],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    let Some((pairing, name)) = found else {
        return Ok(None);
    };
    tx.execute("DELETE FROM agent_pairings WHERE code_hash = ?1", [&h])?;
    let token = new_token()?;
    let hostname = clean_text(&req.hostname, 64);
    let version = clean_text(&req.version, 32);
    let again = repairs(&tx)?
        .into_iter()
        .find(|x| x.0 == pairing)
        .map(|x| x.1);
    let kept = match again {
        Some(id) => tx.execute(
            "UPDATE agents SET token_hash = ?2, hostname = ?3, version = ?4, last_addr = ?5 WHERE id = ?1",
            params![id, hash(&token), hostname, version, addr],
        )? > 0,
        None => false,
    };
    let id = match again {
        Some(id) if kept => id,
        // Reconnecting a node that was removed meanwhile must not bring its
        // identity back; the operator asked for that removal.
        Some(_) => return Ok(None),
        None => {
            tx.execute(
                "INSERT INTO agents(name, token_hash, hostname, version, last_addr, created_ms) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![name, hash(&token), hostname, version, addr, now.0],
            )?;
            tx.last_insert_rowid()
        }
    };
    tx.execute(
        "INSERT INTO audit(at_ms, actor, action, subject, outcome) VALUES (?1, 'agent', 'agent.join', ?2, 'ok')",
        params![now.0, id.to_string()],
    )?;
    tx.commit()?;
    {
        let mut j = JOINED
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        j.push_front((pairing, id, now.0));
        j.truncate(64);
    }
    Ok(Some(JoinReply {
        id,
        name,
        token,
        interval_s: HEARTBEAT_S,
    }))
}

/// The agent a bearer token belongs to.
pub fn authenticate(conn: &Connection, token: &str) -> Result<Option<i64>, AgentError> {
    if token.len() < 32 || token.len() > 128 {
        return Ok(None);
    }
    Ok(conn
        .query_row(
            "SELECT id FROM agents WHERE token_hash = ?1",
            [hash(token)],
            |r| r.get(0),
        )
        .optional()?)
}

/// When a node reports next. While someone tests from it, it asks for work
/// more often, so that only the first test waits for a usual report.
pub fn next_report_s(conn: &Connection, agent: i64, now: UnixMillis) -> Result<u32, AgentError> {
    let busy: bool = conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM diagnostics WHERE agent_id = ?1 AND created_ms > ?2)",
        params![agent, now.0 - 180_000],
        |r| r.get(0),
    )?;
    Ok(if busy { 10 } else { HEARTBEAT_S })
}

/// `1.0.7` or newer: understands every protocol type and the options.
pub fn is_extended(version: &str) -> bool {
    let mut n = version
        .split(['-', '+'])
        .next()
        .unwrap_or_default()
        .split('.')
        .map(|p| p.parse::<u32>().unwrap_or(0));
    let v = [(); 3].map(|()| n.next().unwrap_or(0));
    v >= [1, 0, 7]
}

/// The checks this node should run. A node before 1.0.7 gets only those it
/// can run as configured.
pub fn assignments(conn: &Connection, agent: i64) -> Result<Vec<Assignment>, AgentError> {
    let version: Option<String> = conn
        .query_row("SELECT version FROM agents WHERE id = ?1", [agent], |r| {
            r.get(0)
        })
        .optional()?
        .flatten();
    let all = is_extended(version.as_deref().unwrap_or_default());
    Ok(targets::list(conn)
        .map_err(|e| match e {
            targets::TargetError::Sql(e) => AgentError::Sql(e),
            _ => AgentError::Invalid("targets unavailable"),
        })?
        .into_iter()
        .filter(|t| t.enabled && t.agent_id == Some(agent))
        .filter(|t| all || (t.protocol.in_first_release() && t.options.is_empty()))
        .map(|t| Assignment {
            id: t.id,
            protocol: t.protocol,
            host: t.host,
            port: t.port,
            path: t.path,
            expect: t.expect,
            families: t.families,
            interval_s: t.interval_s,
            timeout_ms: t.timeout_ms,
            options: if all { t.options } else { Default::default() },
        })
        .collect())
}

/// Store a heartbeat: liveness, a resource sample (at most one per 10 s) and
/// the reported check results for checks that belong to this agent. Results
/// for other targets, unknown families or implausible times are dropped.
/// Returns how many results were stored.
pub fn heartbeat(
    conn: &mut Connection,
    agent: i64,
    hb: &Heartbeat,
    addr: &str,
    now: UnixMillis,
) -> Result<usize, AgentError> {
    if hb.results.len() > MAX_RESULTS {
        return Err(AgentError::Invalid("too many results in one heartbeat"));
    }
    let mine: std::collections::HashMap<i64, (u32, Families)> = assignments(conn, agent)?
        .into_iter()
        .map(|a| (a.id, (a.interval_s, a.families)))
        .collect();
    let tx = conn.transaction()?;
    let previous: Option<i64> = tx
        .query_row(
            "SELECT last_seen_ms FROM agents WHERE id = ?1",
            [agent],
            |r| r.get(0),
        )
        .optional()?
        .flatten();
    tx.execute(
        "UPDATE agents SET last_seen_ms = ?2, hostname = ?3, version = ?4, last_addr = ?5 WHERE id = ?1",
        params![
            agent,
            now.0,
            clean_text(&hb.hostname, 64),
            clean_text(&hb.version, 32),
            addr
        ],
    )?;
    let last: Option<i64> = tx
        .query_row(
            "SELECT MAX(ts_ms) FROM agent_samples WHERE agent_id = ?1",
            [agent],
            |r| r.get(0),
        )
        .optional()?
        .flatten();
    let stopping = hb.life.as_ref().is_some_and(|l| l.stopping);
    if !stopping && last.is_none_or(|t| now.0 - t >= 10_000) {
        let m = &hb.metrics;
        tx.execute(
            "INSERT OR REPLACE INTO agent_samples(agent_id, ts_ms, cpu_pct, mem_pct, disk_pct, swap_pct, load1, rx_bps, tx_bps, uptime_s, extra)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
            params![
                agent,
                now.0,
                pct(m.cpu_pct),
                pct(m.mem_pct),
                pct(m.disk_pct),
                pct(m.swap_pct),
                nonneg(m.load1),
                nonneg(m.rx_bps),
                nonneg(m.tx_bps),
                m.uptime_s.and_then(|u| i64::try_from(u).ok()),
                targets::facts_json(false, numbers(&m.extra, 40))
            ],
        )?;
        tx.execute(
            "DELETE FROM agent_samples WHERE agent_id = ?1 AND ts_ms < ?2",
            params![agent, now.0 - KEEP_SAMPLES_MS],
        )?;
    }
    if let Some(x) = &hb.life {
        let mut l = crate::diagnose::node::life(&tx, agent)?;
        // The report was on its way for a moment; seconds do not matter.
        l.clock_off_ms = Some((x.time_ms - now.0).clamp(-1 << 50, 1 << 50));
        l.stopped_ms = x.stopping.then_some(now.0);
        if x.crashed {
            l.crashed_ms = Some(now.0);
        }
        if let Some(o) = &x.outage {
            l.back_ms = Some(now.0);
            l.outage = Some(clean_text(&crate::redact::redact(o), 200));
        }
        tx.execute(
            "UPDATE agents SET life = ?2 WHERE id = ?1",
            params![agent, serde_json::to_string(&l).unwrap_or_default()],
        )?;
    }
    for d in hb.done.iter().take(10) {
        crate::diagnose::finish(&tx, Some(agent), d.clone(), now)?;
    }
    let mut stored = 0;
    for r in &hb.results {
        let Some((interval, fams)) = mine.get(&r.target_id) else {
            continue;
        };
        if !fams.list().iter().any(|f| f.as_str() == r.family)
            || r.ts_ms > now.0 + 60_000
            || r.ts_ms < now.0 - 3_600_000
            || !code_ok(&r.stage)
            || r.reason.as_deref().is_some_and(|x| !code_ok(x))
        {
            continue;
        }
        // The agent learns about an edited check with the reply to this
        // heartbeat: until then it still measured the old destination.
        let edited = targets::measured_from(&tx, r.target_id)
            .map_err(|_| AgentError::Invalid("targets unavailable"))?;
        if edited > 0 && r.ts_ms >= edited && previous.is_none_or(|p| p < edited) {
            continue;
        }
        let detail = r.detail.as_deref().map(|d| clean_text(d, 200));
        let row = targets::Row {
            family: &r.family,
            outcome: r.outcome.as_str(),
            stage: &r.stage,
            reason: r.reason.as_deref(),
            latency_ms: nonneg(r.latency_ms),
            rtt_min_ms: nonneg(r.rtt_min_ms),
            rtt_avg_ms: nonneg(r.rtt_avg_ms),
            rtt_max_ms: nonneg(r.rtt_max_ms),
            jitter_ms: nonneg(r.jitter_ms),
            sent: r.sent,
            received: r.received,
            detail: detail.as_deref(),
            facts: targets::facts_json(r.outcome.as_str() == "ok", numbers(&r.facts, 24)),
        };
        let slot = targets::slot_start(UnixMillis(r.ts_ms), *interval);
        targets::record_row(&tx, r.target_id, slot, &row, UnixMillis(r.ts_ms.min(now.0))).map_err(
            |e| match e {
                targets::TargetError::Sql(e) => AgentError::Sql(e),
                _ => AgentError::Invalid("result not stored"),
            },
        )?;
        stored += 1;
    }
    tx.commit()?;
    Ok(stored)
}

#[derive(Debug, Clone, Serialize)]
pub struct Sample {
    pub ts_ms: i64,
    pub cpu_pct: Option<f64>,
    pub mem_pct: Option<f64>,
    pub disk_pct: Option<f64>,
    pub swap_pct: Option<f64>,
    pub load1: Option<f64>,
    pub rx_bps: Option<f64>,
    pub tx_bps: Option<f64>,
    pub uptime_s: Option<i64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct AgentView {
    /// Round trip to the Mother in ms, measured by the node.
    pub latency_ms: Option<f64>,
    pub id: i64,
    pub name: String,
    pub hostname: Option<String>,
    pub version: Option<String>,
    /// The address the agent last connected from (shown to the operator; the
    /// Mother never connects to it).
    pub address: Option<String>,
    pub country: Option<String>,
    pub created_ms: i64,
    pub last_seen_ms: Option<i64>,
    /// online | offline | waiting (paired, no heartbeat yet)
    pub state: &'static str,
    pub latest: Option<Sample>,
    pub checks: i64,
    /// Open incidents that were measured by this node.
    pub problems: i64,
}

fn sample_row(r: &rusqlite::Row<'_>, o: usize) -> rusqlite::Result<Sample> {
    Ok(Sample {
        ts_ms: r.get(o)?,
        cpu_pct: r.get(o + 1)?,
        mem_pct: r.get(o + 2)?,
        disk_pct: r.get(o + 3)?,
        swap_pct: r.get(o + 4)?,
        load1: r.get(o + 5)?,
        rx_bps: r.get(o + 6)?,
        tx_bps: r.get(o + 7)?,
        uptime_s: r.get(o + 8)?,
    })
}

pub fn state(last_seen: Option<i64>, now: UnixMillis) -> &'static str {
    match last_seen {
        None => "waiting",
        Some(t) if now.0 - t <= OFFLINE_AFTER_MS => "online",
        Some(_) => "offline",
    }
}

pub fn list(conn: &Connection, now: UnixMillis) -> Result<Vec<AgentView>, AgentError> {
    let mut st = conn.prepare(
        "SELECT a.id, a.name, a.hostname, a.version, a.last_addr, a.created_ms, a.last_seen_ms,
                (SELECT COUNT(*) FROM targets t WHERE t.agent_id = a.id),
                s.ts_ms, s.cpu_pct, s.mem_pct, s.disk_pct, s.swap_pct, s.load1, s.rx_bps, s.tx_bps, s.uptime_s, s.extra,
                (SELECT COUNT(*) FROM incidents i WHERE i.state = 'open' AND i.parent_id IS NULL AND i.source = a.name)
         FROM agents a
         LEFT JOIN agent_samples s ON s.agent_id = a.id
              AND s.ts_ms = (SELECT MAX(ts_ms) FROM agent_samples WHERE agent_id = a.id)
         ORDER BY a.name COLLATE NOCASE, a.id",
    )?;
    let rows = st.query_map([], |r| {
        let last_seen: Option<i64> = r.get(6)?;
        let addr: Option<String> = r.get(4)?;
        let latest = match r.get::<_, Option<i64>>(8)? {
            Some(_) => Some(sample_row(r, 8)?),
            None => None,
        };
        let extra: Option<String> = r.get(17)?;
        Ok(AgentView {
            latency_ms: extra
                .and_then(|x| serde_json::from_str::<serde_json::Value>(&x).ok())
                .and_then(|x| x[RTT].as_f64()),
            id: r.get(0)?,
            name: r.get(1)?,
            hostname: r.get(2)?,
            version: r.get(3)?,
            country: addr
                .as_deref()
                .and_then(|a| a.parse().ok())
                .and_then(crate::geoip::country)
                .map(|c| c.to_string()),
            address: addr,
            created_ms: r.get(5)?,
            last_seen_ms: last_seen,
            state: state(last_seen, now),
            latest,
            checks: r.get(7)?,
            problems: r.get(18)?,
        })
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

pub fn history(
    conn: &Connection,
    agent: i64,
    from: i64,
    to: i64,
) -> Result<Vec<Sample>, AgentError> {
    let mut st = conn.prepare(
        "SELECT ts_ms, cpu_pct, mem_pct, disk_pct, swap_pct, load1, rx_bps, tx_bps, uptime_s
         FROM agent_samples WHERE agent_id = ?1 AND ts_ms >= ?2 AND ts_ms <= ?3 ORDER BY ts_ms",
    )?;
    let rows = st.query_map(params![agent, from, to], |r| sample_row(r, 0))?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// Revoke: the token stops working and the node's samples and checks go.
pub fn remove(conn: &Connection, agent: i64, now: UnixMillis) -> Result<bool, AgentError> {
    let n = conn.execute("DELETE FROM agents WHERE id = ?1", [agent])?;
    if n > 0 {
        conn.execute(
            "INSERT INTO audit(at_ms, actor, action, subject, outcome) VALUES (?1, 'web', 'agent.revoke', ?2, 'ok')",
            params![now.0, agent.to_string()],
        )?;
    }
    Ok(n > 0)
}

#[cfg(test)]
mod tests;
