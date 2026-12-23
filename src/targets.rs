//! Operator-approved targets: storage, validation, scheduling and results.

use crate::domain::UnixMillis;
use crate::history::{Coverage, Segment, coverage};
use crate::probes::{CheckOutcome, CheckResult, Family, Options, Protocol, TargetSpec};
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Group {
    Domestic,
    International,
    Custom,
}

impl Group {
    pub fn as_str(self) -> &'static str {
        match self {
            Group::Domestic => "domestic",
            Group::International => "international",
            Group::Custom => "custom",
        }
    }
    fn parse(s: &str) -> Group {
        match s {
            "domestic" => Group::Domestic,
            "international" => Group::International,
            _ => Group::Custom,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Families {
    V4,
    V6,
    Both,
}

impl Families {
    pub fn list(self) -> &'static [Family] {
        match self {
            Families::V4 => &[Family::V4],
            Families::V6 => &[Family::V6],
            Families::Both => &[Family::V4, Family::V6],
        }
    }
    fn as_str(self) -> &'static str {
        match self {
            Families::V4 => "v4",
            Families::V6 => "v6",
            Families::Both => "both",
        }
    }
    fn parse(s: &str) -> Families {
        match s {
            "v4" => Families::V4,
            "v6" => Families::V6,
            _ => Families::Both,
        }
    }
}

/// A new target as submitted by the operator.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NewTarget {
    pub name: String,
    pub group: Group,
    pub protocol: Protocol,
    pub host: String,
    pub port: Option<u16>,
    pub path: Option<String>,
    pub expect: Option<String>,
    pub families: Families,
    pub interval_s: u32,
    pub timeout_ms: u32,
    /// The operator explicitly approves checking this destination.
    pub approved: bool,
    /// Run the check from this paired agent instead of the Mother server.
    #[serde(default)]
    pub agent_id: Option<i64>,
    #[serde(default)]
    pub options: Options,
}

#[derive(Debug, Clone, Serialize)]
pub struct Target {
    pub id: i64,
    pub name: String,
    pub group: Group,
    pub protocol: Protocol,
    pub host: String,
    pub port: Option<u16>,
    pub path: Option<String>,
    pub expect: Option<String>,
    pub families: Families,
    pub interval_s: u32,
    pub timeout_ms: u32,
    pub enabled: bool,
    /// `None`: checked by the Mother server; otherwise by this agent.
    pub agent_id: Option<i64>,
    pub options: Options,
}

impl Target {
    /// A result is on time until this age: three intervals, and for a node also
    /// the time until its next report.
    pub fn fresh_ms(&self) -> i64 {
        i64::from(self.interval_s) * 3000 + self.report_ms()
    }

    /// How long a node may hold a result before it reports.
    pub fn report_ms(&self) -> i64 {
        match self.agent_id {
            Some(_) => i64::from(crate::agents::HEARTBEAT_S) * 1000,
            None => 0,
        }
    }

    pub fn spec(&self) -> TargetSpec {
        TargetSpec {
            protocol: self.protocol,
            host: self.host.clone(),
            port: self.port,
            path: self.path.clone(),
            expect: self.expect.clone(),
            timeout: Duration::from_millis(u64::from(self.timeout_ms)),
            options: self.options.clone(),
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum TargetError {
    #[error("{0}")]
    Invalid(&'static str),
    #[error("this check already exists")]
    Duplicate(i64),
    #[error("database error: {0}")]
    Sql(#[from] rusqlite::Error),
}

pub fn host_ok(h: &str) -> bool {
    let name = h.split_once('@').map_or(h, |(n, _)| n);
    !name.is_empty()
        && name.len() <= 253
        && (name.parse::<std::net::IpAddr>().is_ok()
            || name.trim_end_matches('.').split('.').all(|l| {
                !l.is_empty()
                    && l.len() <= 63
                    && l.bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
            }))
}

impl NewTarget {
    pub fn validate(&self) -> Result<(), TargetError> {
        use TargetError::Invalid;
        if !self.approved {
            return Err(Invalid(
                "explicit approval is required before IVM checks a destination",
            ));
        }
        let n = self.name.trim();
        if n.is_empty() || n.chars().count() > 60 || n.chars().any(char::is_control) {
            return Err(Invalid("name must be 1-60 printable characters"));
        }
        if !host_ok(&self.host) {
            return Err(Invalid("host must be an IP address or a DNS name"));
        }
        if let Ok(ip) = self.host.parse::<std::net::IpAddr>()
            && crate::probes::forbidden(&ip)
        {
            return Err(Invalid(
                "this address is never checked (metadata, link-local, unspecified or multicast)",
            ));
        }
        if self.host.contains('@') && self.protocol != Protocol::Dns {
            return Err(Invalid("name@resolver form is only for DNS targets"));
        }
        if matches!(self.protocol, Protocol::Tcp | Protocol::Udp) && self.port.is_none() {
            return Err(Invalid("TCP and UDP monitors need a port"));
        }
        if self.port == Some(0) {
            return Err(Invalid("port must be 1-65535"));
        }
        if let Some(p) = &self.path
            && (!p.starts_with('/')
                || p.len() > 512
                || p.chars().any(|c| c.is_control() || c == ' '))
        {
            return Err(Invalid("path must start with / and contain no spaces"));
        }
        if self.protocol == Protocol::Udp {
            let echo_or_dns = self
                .expect
                .as_deref()
                .is_none_or(|e| e == crate::probes::UDP_DNS);
            if self.options.send.is_none() && !echo_or_dns {
                return Err(Invalid(
                    "without a text to send, a UDP monitor expects a DNS answer (\"dns\") or an echo (empty)",
                ));
            }
            // Any datagram would count as an answer otherwise.
            if self.options.send.is_some() && self.expect.as_deref().is_none_or(str::is_empty) {
                return Err(Invalid("say what the UDP reply must contain"));
            }
        }
        if let Some((_, r)) = self.host.split_once('@') {
            match r.parse::<std::net::IpAddr>() {
                Ok(ip) if !crate::probes::forbidden(&ip) => {}
                _ => {
                    return Err(Invalid(
                        "the resolver after @ must be an allowed IP address",
                    ));
                }
            }
        }
        self.options.validate().map_err(Invalid)?;
        if self.expect.as_ref().is_some_and(|e| e.len() > 200) {
            return Err(Invalid("expected value is too long"));
        }
        if !(10..=3600).contains(&self.interval_s) {
            return Err(Invalid("interval must be 10-3600 seconds"));
        }
        if !(100..=30_000).contains(&self.timeout_ms)
            || u64::from(self.timeout_ms) >= u64::from(self.interval_s) * 1000
        {
            return Err(Invalid(
                "timeout must be 100-30000 ms and shorter than the interval",
            ));
        }
        Ok(())
    }
}

fn options_json(o: &Options) -> String {
    serde_json::to_string(o).unwrap_or_else(|_| "{}".into())
}

/// The same check twice only doubles the traffic; reject it. Also refuses a
/// server node that is not paired. `except` is the monitor being edited.
fn acceptable(tx: &Connection, t: &NewTarget, except: Option<i64>) -> Result<(), TargetError> {
    let dup: Option<i64> = tx
        .query_row(
            "SELECT id FROM targets WHERE protocol = ?1 AND lower(host) = lower(?2) AND port IS ?3
               AND path IS ?4 AND IFNULL(expect, '') = IFNULL(?5, '') AND families = ?6 AND agent_id IS ?7 AND id IS NOT ?8 AND options = ?9 LIMIT 1",
            params![
                t.protocol.as_str(),
                t.host.trim(),
                t.port,
                t.path,
                t.expect,
                t.families.as_str(),
                t.agent_id,
                except,
                options_json(&t.options)
            ],
            |r| r.get(0),
        )
        .optional()?;
    if let Some(id) = dup {
        return Err(TargetError::Duplicate(id));
    }
    if let Some(a) = t.agent_id {
        let known: Option<i64> = tx
            .query_row("SELECT id FROM agents WHERE id = ?1", [a], |r| r.get(0))
            .optional()?;
        if known.is_none() {
            return Err(TargetError::Invalid("this server node is not paired"));
        }
    }
    Ok(())
}

pub fn add(conn: &mut Connection, t: &NewTarget, now: UnixMillis) -> Result<i64, TargetError> {
    t.validate()?;
    let tx = conn.transaction()?;
    acceptable(&tx, t, None)?;
    tx.execute(
        "INSERT INTO targets(name, grp, protocol, host, port, path, expect, families, interval_s, timeout_ms, enabled, approved_at_ms, created_ms, agent_id, options)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, 1, ?11, ?11, ?12, ?13)",
        params![
            t.name.trim(),
            t.group.as_str(),
            t.protocol.as_str(),
            t.host.trim(),
            t.port,
            t.path,
            t.expect,
            t.families.as_str(),
            t.interval_s,
            t.timeout_ms,
            now.0,
            t.agent_id,
            options_json(&t.options)
        ],
    )?;
    let id = tx.last_insert_rowid();
    crate::settings::delete(&tx, &changes_key(id))?;
    tx.execute(
        "INSERT INTO target_schedule(target_id, interval_s, enabled, effective_from_ms) VALUES (?1, ?2, 1, ?3)",
        params![id, t.interval_s, now.0],
    )?;
    tx.execute(
        "INSERT INTO audit(at_ms, actor, action, subject, outcome) VALUES (?1, 'web', 'target.add', ?2, 'ok')",
        params![now.0, id.to_string()],
    )?;
    tx.commit()?;
    Ok(id)
}

/// One edit of a monitor, kept with its history.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Change {
    pub at_ms: i64,
    pub fields: Vec<String>,
    /// The monitor measures something else since then: earlier results stay
    /// stored, but no longer count for its state, averages or alerts.
    pub resets: bool,
    /// What was measured before, for example "TCP example.com:443".
    pub before: String,
}

const MAX_CHANGES: usize = 20;

fn changes_key(id: i64) -> String {
    format!("target_changes:{id}")
}

pub fn changes(conn: &Connection, id: i64) -> Result<Vec<Change>, TargetError> {
    Ok(crate::settings::get(conn, &changes_key(id))?.unwrap_or_default())
}

/// Results before this time measured another destination (0: none).
pub fn measured_from(conn: &Connection, id: i64) -> Result<i64, TargetError> {
    Ok(changes(conn, id)?
        .iter()
        .rev()
        .find(|c| c.resets)
        .map_or(0, |c| c.at_ms))
}

impl Target {
    /// "TCP example.com:443", "HTTPS example.com:443/health".
    pub fn describe(&self) -> String {
        let port = self.port.map_or(String::new(), |p| format!(":{p}"));
        format!(
            "{} {}{port}{}",
            self.protocol.as_str().to_uppercase(),
            self.host,
            self.path.as_deref().unwrap_or("")
        )
    }

    /// Changed fields, and whether the results stop being comparable.
    pub fn diff(&self, t: &NewTarget) -> (Vec<&'static str>, bool) {
        let some = |s: &Option<String>| s.clone().unwrap_or_default();
        let list = [
            ("protocol", self.protocol != t.protocol, true),
            (
                "destination",
                !self.host.eq_ignore_ascii_case(t.host.trim()),
                true,
            ),
            ("port", self.port != t.port, true),
            ("path", some(&self.path) != some(&t.path), true),
            (
                "expected answer",
                some(&self.expect) != some(&t.expect),
                true,
            ),
            ("source", self.agent_id != t.agent_id, true),
            (
                "request",
                self.options.request() != t.options.request(),
                true,
            ),
            (
                "sampling and thresholds",
                self.options != t.options && self.options.request() == t.options.request(),
                false,
            ),
            // Results are stored per address family: these stay comparable.
            ("address family", self.families != t.families, false),
            ("name", self.name != t.name.trim(), false),
            ("group", self.group != t.group, false),
            ("interval", self.interval_s != t.interval_s, false),
            ("timeout", self.timeout_ms != t.timeout_ms, false),
        ];
        let changed: Vec<_> = list.iter().filter(|x| x.1).collect();
        (
            changed.iter().map(|x| x.0).collect(),
            changed.iter().any(|x| x.2),
        )
    }
}

#[derive(Debug, PartialEq)]
pub enum Edited {
    NotFound,
    Unchanged,
    Saved,
    /// Not applied: the operator must accept that results restart.
    NeedsConfirm(Vec<String>),
}

/// Edit a monitor in place: its id, history and schedule history stay.
pub fn update(
    conn: &mut Connection,
    id: i64,
    t: &NewTarget,
    confirmed: bool,
    now: UnixMillis,
) -> Result<Edited, TargetError> {
    t.validate()?;
    let tx = conn.transaction()?;
    let Some(old) = list(&tx)?.into_iter().find(|x| x.id == id) else {
        return Ok(Edited::NotFound);
    };
    acceptable(&tx, t, Some(id))?;
    let (fields, resets) = old.diff(t);
    if fields.is_empty() {
        return Ok(Edited::Unchanged);
    }
    let fields: Vec<String> = fields.into_iter().map(String::from).collect();
    if resets && !confirmed {
        let measured: bool = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM check_results WHERE target_id = ?1)",
            [id],
            |r| r.get(0),
        )?;
        if measured {
            return Ok(Edited::NeedsConfirm(fields));
        }
    }
    tx.execute(
        "UPDATE targets SET name = ?2, grp = ?3, protocol = ?4, host = ?5, port = ?6, path = ?7, expect = ?8,
            families = ?9, interval_s = ?10, timeout_ms = ?11, agent_id = ?12, approved_at_ms = ?13, options = ?14 WHERE id = ?1",
        params![
            id,
            t.name.trim(),
            t.group.as_str(),
            t.protocol.as_str(),
            t.host.trim(),
            t.port,
            t.path,
            t.expect,
            t.families.as_str(),
            t.interval_s,
            t.timeout_ms,
            t.agent_id,
            now.0,
            options_json(&t.options)
        ],
    )?;
    if old.interval_s != t.interval_s {
        tx.execute(
            "INSERT OR REPLACE INTO target_schedule(target_id, interval_s, enabled, effective_from_ms) VALUES (?1, ?2, ?3, ?4)",
            params![id, t.interval_s, old.enabled, now.0],
        )?;
    }
    let mut all = changes(&tx, id)?;
    all.push(Change {
        at_ms: now.0,
        fields,
        resets,
        before: old.describe(),
    });
    // Drop the oldest, but never the one that says what is measured now.
    while all.len() > MAX_CHANGES {
        let keep = all.iter().rposition(|c| c.resets);
        all.remove(usize::from(keep == Some(0)));
    }
    crate::settings::put(&tx, &changes_key(id), &all)?;
    tx.execute(
        "INSERT INTO audit(at_ms, actor, action, subject, outcome) VALUES (?1, 'web', 'target.edit', ?2, 'ok')",
        params![now.0, id.to_string()],
    )?;
    tx.commit()?;
    Ok(Edited::Saved)
}

pub fn set_enabled(
    conn: &mut Connection,
    id: i64,
    enabled: bool,
    now: UnixMillis,
) -> Result<bool, TargetError> {
    let tx = conn.transaction()?;
    let interval: Option<i64> = tx
        .query_row("SELECT interval_s FROM targets WHERE id = ?1", [id], |r| {
            r.get(0)
        })
        .optional()?;
    let Some(interval) = interval else {
        return Ok(false);
    };
    tx.execute(
        "UPDATE targets SET enabled = ?2 WHERE id = ?1",
        params![id, enabled],
    )?;
    tx.execute(
        "INSERT OR REPLACE INTO target_schedule(target_id, interval_s, enabled, effective_from_ms) VALUES (?1, ?2, ?3, ?4)",
        params![id, interval, enabled, now.0],
    )?;
    tx.commit()?;
    Ok(true)
}

/// Remove the local target and its history. Never touches anything remote.
pub fn remove(conn: &Connection, id: i64) -> Result<bool, TargetError> {
    crate::settings::delete(conn, &changes_key(id))?;
    Ok(conn.execute("DELETE FROM targets WHERE id = ?1", [id])? > 0)
}

pub fn list(conn: &Connection) -> Result<Vec<Target>, TargetError> {
    let mut st = conn.prepare(
        "SELECT id, name, grp, protocol, host, port, path, expect, families, interval_s, timeout_ms, enabled, agent_id, options FROM targets ORDER BY grp, name",
    )?;
    let rows = st.query_map([], |r| {
        Ok(Target {
            id: r.get(0)?,
            name: r.get(1)?,
            group: Group::parse(&r.get::<_, String>(2)?),
            protocol: Protocol::parse(&r.get::<_, String>(3)?).unwrap_or(Protocol::Tcp),
            host: r.get(4)?,
            port: r.get(5)?,
            path: r.get(6)?,
            expect: r.get(7)?,
            families: Families::parse(&r.get::<_, String>(8)?),
            interval_s: r.get(9)?,
            timeout_ms: r.get(10)?,
            enabled: r.get::<_, i64>(11)? == 1,
            agent_id: r.get(12)?,
            options: serde_json::from_str(&r.get::<_, String>(13)?).unwrap_or_default(),
        })
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// Wall-clock-aligned slot start for an interval.
pub fn slot_start(now: UnixMillis, interval_s: u32) -> i64 {
    let i = i64::from(interval_s) * 1000;
    now.0.div_euclid(i) * i
}

/// One stored outcome, borrowed: from a local check or an agent's report.
pub struct Row<'a> {
    pub family: &'a str,
    pub outcome: &'a str,
    pub stage: &'a str,
    pub reason: Option<&'a str>,
    pub latency_ms: Option<f64>,
    pub rtt_min_ms: Option<f64>,
    pub rtt_avg_ms: Option<f64>,
    pub rtt_max_ms: Option<f64>,
    pub jitter_ms: Option<f64>,
    pub sent: Option<u32>,
    pub received: Option<u32>,
    pub detail: Option<&'a str>,
    /// JSON object of named numbers.
    pub facts: Option<String>,
}

/// Facts as stored; `None` without any.
pub fn facts_json<'a>(f: impl Iterator<Item = (&'a str, f64)>) -> Option<String> {
    let m: serde_json::Map<String, serde_json::Value> = f
        .filter(|x| x.1.is_finite())
        .map(|(k, v)| (k.to_string(), v.into()))
        .collect();
    (!m.is_empty()).then(|| serde_json::Value::Object(m).to_string())
}

impl CheckResult {
    pub fn row(&self) -> Row<'_> {
        Row {
            family: self.family.as_str(),
            outcome: self.outcome.as_str(),
            stage: self.stage,
            reason: self.reason,
            latency_ms: self.latency_ms,
            rtt_min_ms: self.rtt_min_ms,
            rtt_avg_ms: self.rtt_avg_ms,
            rtt_max_ms: self.rtt_max_ms,
            jitter_ms: self.jitter_ms,
            sent: self.sent,
            received: self.received,
            detail: self.detail.as_deref(),
            facts: facts_json(self.facts.iter().copied()),
        }
    }
}

/// Store the final outcome for a slot (a retry replaces, never adds). A
/// check that `started` before the monitor was edited is dropped: it
/// measured the previous destination.
pub fn record(
    conn: &Connection,
    target: i64,
    slot: i64,
    r: &CheckResult,
    started: UnixMillis,
    now: UnixMillis,
) -> Result<(), TargetError> {
    if measured_from(conn, target)? > started.0 {
        return Ok(());
    }
    record_row(conn, target, slot, &r.row(), now)
}

pub fn record_row(
    conn: &Connection,
    target: i64,
    slot: i64,
    r: &Row<'_>,
    now: UnixMillis,
) -> Result<(), TargetError> {
    conn.execute(
        "INSERT INTO check_results(target_id, family, slot_start_ms, ts_ms, outcome, stage, reason, latency_ms, rtt_min_ms, rtt_avg_ms,
            rtt_max_ms, jitter_ms, sent, received, detail, facts)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16)
         ON CONFLICT(target_id, family, slot_start_ms) DO UPDATE SET ts_ms = excluded.ts_ms, outcome = excluded.outcome,
            stage = excluded.stage, reason = excluded.reason, latency_ms = excluded.latency_ms, rtt_min_ms = excluded.rtt_min_ms,
            rtt_avg_ms = excluded.rtt_avg_ms, rtt_max_ms = excluded.rtt_max_ms, jitter_ms = excluded.jitter_ms,
            sent = excluded.sent, received = excluded.received, detail = excluded.detail,
            facts = excluded.facts",
        params![
            target,
            r.family,
            slot,
            now.0,
            r.outcome,
            r.stage,
            r.reason,
            r.latency_ms,
            r.rtt_min_ms,
            r.rtt_avg_ms,
            r.rtt_max_ms,
            r.jitter_ms,
            r.sent,
            r.received,
            r.detail,
            r.facts
        ],
    )?;
    Ok(())
}

#[derive(Debug, Clone, Serialize)]
pub struct StoredResult {
    pub family: String,
    pub slot_start_ms: i64,
    pub ts_ms: i64,
    pub outcome: String,
    pub stage: String,
    pub reason: Option<String>,
    pub latency_ms: Option<f64>,
    pub rtt_avg_ms: Option<f64>,
    pub jitter_ms: Option<f64>,
    pub sent: Option<i64>,
    pub received: Option<i64>,
    pub detail: Option<String>,
    pub facts: Option<serde_json::Value>,
}

/// Latest result per family of what the monitor measures now.
pub fn latest_results(conn: &Connection, target: i64) -> Result<Vec<StoredResult>, TargetError> {
    let since = measured_from(conn, target)?;
    let mut st = conn.prepare(
        "SELECT family, slot_start_ms, ts_ms, outcome, stage, reason, latency_ms, rtt_avg_ms, jitter_ms, sent, received, detail, facts
         FROM check_results c WHERE target_id = ?1 AND ts_ms >= ?2
           AND slot_start_ms = (SELECT MAX(slot_start_ms) FROM check_results WHERE target_id = c.target_id AND family = c.family)",
    )?;
    let rows = st.query_map([target, since], |r| {
        Ok(StoredResult {
            family: r.get(0)?,
            slot_start_ms: r.get(1)?,
            ts_ms: r.get(2)?,
            outcome: r.get(3)?,
            stage: r.get(4)?,
            reason: r.get(5)?,
            latency_ms: r.get(6)?,
            rtt_avg_ms: r.get(7)?,
            jitter_ms: r.get(8)?,
            sent: r.get(9)?,
            received: r.get(10)?,
            detail: r.get(11)?,
            facts: r
                .get::<_, Option<String>>(12)?
                .and_then(|f| serde_json::from_str(&f).ok()),
        })
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// Last successful check per family, kept separate from the latest attempt.
pub fn last_success(
    conn: &Connection,
    target: i64,
    family: &str,
    since: i64,
) -> Result<Option<i64>, TargetError> {
    Ok(conn.query_row(
        "SELECT MAX(ts_ms) FROM check_results WHERE target_id = ?1 AND family = ?2 AND outcome = 'ok' AND ts_ms >= ?3",
        params![target, family, since],
        |r| r.get(0),
    )?)
}

/// Measured values of one window. Averages cover successful checks only;
/// loss comes from the packets that were really sent.
#[derive(Debug, Clone, Default, Serialize, PartialEq)]
pub struct Stats {
    pub ok: i64,
    pub failed: i64,
    pub unknown: i64,
    pub avg_ms: Option<f64>,
    pub min_ms: Option<f64>,
    pub max_ms: Option<f64>,
    pub jitter_ms: Option<f64>,
    pub sent: Option<i64>,
    pub received: Option<i64>,
}

pub fn stats(
    conn: &Connection,
    target: i64,
    family: &str,
    from: i64,
) -> Result<Stats, TargetError> {
    Ok(conn.query_row(
        "SELECT IFNULL(SUM(outcome = 'ok'), 0), IFNULL(SUM(outcome = 'failed'), 0), IFNULL(SUM(outcome = 'unknown'), 0),
                AVG(CASE WHEN outcome = 'ok' THEN COALESCE(rtt_avg_ms, latency_ms) END),
                MIN(CASE WHEN outcome = 'ok' THEN COALESCE(rtt_min_ms, latency_ms) END),
                MAX(CASE WHEN outcome = 'ok' THEN COALESCE(rtt_max_ms, latency_ms) END),
                AVG(CASE WHEN outcome = 'ok' THEN jitter_ms END), SUM(sent), SUM(received)
           FROM check_results WHERE target_id = ?1 AND family = ?2 AND ts_ms >= ?3",
        params![target, family, from],
        |r| {
            Ok(Stats {
                ok: r.get(0)?,
                failed: r.get(1)?,
                unknown: r.get(2)?,
                avg_ms: r.get(3)?,
                min_ms: r.get(4)?,
                max_ms: r.get(5)?,
                jitter_ms: r.get(6)?,
                sent: r.get(7)?,
                received: r.get(8)?,
            })
        },
    )?)
}

/// Consecutive checks with the same outcome and reason.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Run {
    pub from_ms: i64,
    pub to_ms: i64,
    pub outcome: String,
    pub stage: String,
    pub reason: Option<String>,
    pub detail: Option<String>,
    pub checks: i64,
}

/// Newest first; what changed and when, from stored results only.
pub fn runs(
    conn: &Connection,
    target: i64,
    family: &str,
    from: i64,
    limit: i64,
) -> Result<Vec<Run>, TargetError> {
    let mut st = conn.prepare(
        "WITH r AS (SELECT slot_start_ms s, ts_ms, outcome, stage, reason, detail,
                    LAG(outcome || ':' || IFNULL(reason, '')) OVER (ORDER BY slot_start_ms) p
                FROM check_results WHERE target_id = ?1 AND family = ?2 AND ts_ms >= ?3),
              g AS (SELECT *, SUM(p IS NULL OR p != outcome || ':' || IFNULL(reason, '')) OVER (ORDER BY s) n FROM r)
         SELECT MIN(ts_ms), MAX(ts_ms), outcome, stage, reason, detail, COUNT(*) FROM g GROUP BY n ORDER BY n DESC LIMIT ?4",
    )?;
    let rows = st.query_map(params![target, family, from, limit], |r| {
        Ok(Run {
            from_ms: r.get(0)?,
            to_ms: r.get(1)?,
            outcome: r.get(2)?,
            stage: r.get(3)?,
            reason: r.get(4)?,
            detail: r.get(5)?,
            checks: r.get(6)?,
        })
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// Availability and coverage for one target and family over a window.
pub fn target_coverage(
    conn: &Connection,
    target: i64,
    family: &str,
    window: (i64, i64),
) -> Result<Coverage, TargetError> {
    let mut st = conn.prepare("SELECT interval_s, enabled, effective_from_ms FROM target_schedule WHERE target_id = ?1 ORDER BY effective_from_ms")?;
    let schedule: Vec<Segment> = st
        .query_map([target], |r| {
            Ok(Segment {
                interval_ms: r.get::<_, i64>(0)? * 1000,
                enabled: r.get::<_, i64>(1)? == 1,
                from_ms: r.get(2)?,
            })
        })?
        .collect::<Result<_, _>>()?;
    let mut st = conn
        .prepare("SELECT start_ms, end_ms FROM maintenance WHERE end_ms > ?1 AND start_ms < ?2")?;
    let maint: Vec<(i64, i64)> = st
        .query_map(params![window.0, window.1], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<Result<_, _>>()?;
    let mut st = conn.prepare(
        "SELECT slot_start_ms, outcome FROM check_results WHERE target_id = ?1 AND family = ?2 AND slot_start_ms >= ?3 AND slot_start_ms < ?4 AND outcome != 'unknown'",
    )?;
    let slots: Vec<(i64, bool)> = st
        .query_map(params![target, family, window.0, window.1], |r| {
            Ok((r.get(0)?, r.get::<_, String>(1)? == "ok"))
        })?
        .collect::<Result<_, _>>()?;
    // A target created mid-window is only eligible from its first schedule.
    Ok(coverage(window, &schedule, &maint, &slots))
}

/// Was this outcome a measured target result (not a collector problem)?
pub fn is_known(o: CheckOutcome) -> bool {
    o != CheckOutcome::Unknown
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::{Db, OpenMode};

    fn nt() -> NewTarget {
        NewTarget {
            name: "Cloud DNS".into(),
            group: Group::International,
            protocol: Protocol::Tcp,
            host: "192.0.2.1".into(),
            port: Some(53),
            path: None,
            expect: None,
            families: Families::Both,
            interval_s: 60,
            timeout_ms: 2000,
            approved: true,
            agent_id: None,
            options: Default::default(),
        }
    }

    #[test]
    fn editing_keeps_the_monitor_and_its_history() {
        let dir = tempfile::tempdir().unwrap();
        let mut db = Db::open(&dir.path().join("t.db"), OpenMode::ReadWriteMigrate).unwrap();
        let c = db.connection_mut();
        let at = UnixMillis;
        let id = add(c, &nt(), at(1_000)).unwrap();
        let other = add(
            c,
            &NewTarget {
                port: Some(54),
                ..nt()
            },
            at(1_000),
        )
        .unwrap();
        let ok = CheckResult::ok(Family::V4, "connect", 12.0);
        record(c, id, 60_000, &ok, at(60_000), at(60_100)).unwrap();

        // A new name or interval needs no confirmation and resets nothing.
        let renamed = NewTarget {
            name: "Renamed".into(),
            interval_s: 30,
            ..nt()
        };
        assert_eq!(
            update(c, id, &renamed, false, at(70_000)).unwrap(),
            Edited::Saved
        );
        assert_eq!(measured_from(c, id).unwrap(), 0);
        assert_eq!(
            update(c, id, &renamed, false, at(70_001)).unwrap(),
            Edited::Unchanged
        );
        let n: i64 = c
            .query_row(
                "SELECT COUNT(*) FROM target_schedule WHERE target_id = ?1",
                [id],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(n, 2, "the old interval still explains the old slots");

        // Another destination: explained first, applied only when accepted.
        let moved = NewTarget {
            host: "192.0.2.9".into(),
            ..renamed.clone()
        };
        assert_eq!(
            update(c, id, &moved, false, at(80_000)).unwrap(),
            Edited::NeedsConfirm(vec!["destination".into()])
        );
        assert_eq!(
            list(c).unwrap().iter().find(|t| t.id == id).unwrap().host,
            "192.0.2.1"
        );
        assert_eq!(
            update(c, id, &moved, true, at(80_000)).unwrap(),
            Edited::Saved
        );
        assert_eq!(measured_from(c, id).unwrap(), 80_000);
        assert_eq!(
            changes(c, id).unwrap().last().unwrap().before,
            "TCP 192.0.2.1:53"
        );
        // The old result is kept, but not used for the new destination.
        assert_eq!(stats(c, id, "v4", 0).unwrap().ok, 1);
        assert!(latest_results(c, id).unwrap().is_empty());
        assert_eq!(stats(c, id, "v4", 80_000).unwrap(), Stats::default());
        assert_eq!(last_success(c, id, "v4", 80_000).unwrap(), None);
        // A check that was running during the edit is dropped.
        record(c, id, 90_000, &ok, at(79_000), at(90_100)).unwrap();
        assert!(latest_results(c, id).unwrap().is_empty());
        record(c, id, 90_000, &ok, at(90_000), at(90_100)).unwrap();
        assert_eq!(stats(c, id, "v4", 80_000).unwrap().ok, 1);

        // Duplicates, bad values and unknown monitors are refused.
        let same = NewTarget {
            port: Some(54),
            ..nt()
        };
        assert!(matches!(
            update(c, id, &same, true, at(95_000)),
            Err(TargetError::Duplicate(x)) if x == other
        ));
        assert!(
            update(
                c,
                id,
                &NewTarget {
                    interval_s: 1,
                    ..moved.clone()
                },
                true,
                at(95_000)
            )
            .is_err()
        );
        assert_eq!(
            update(c, 999, &moved, true, at(95_000)).unwrap(),
            Edited::NotFound
        );

        // The change log is bounded and keeps the reset; removing clears it.
        for i in 0..40i64 {
            let t = NewTarget {
                name: format!("n{i}"),
                ..moved.clone()
            };
            update(c, id, &t, false, at(100_000 + i)).unwrap();
        }
        assert_eq!(changes(c, id).unwrap().len(), MAX_CHANGES);
        assert_eq!(measured_from(c, id).unwrap(), 80_000);
        remove(c, id).unwrap();
        assert!(changes(c, id).unwrap().is_empty());
    }

    #[test]
    fn runs_group_equal_results_newest_first() {
        let dir = tempfile::tempdir().unwrap();
        let mut db = Db::open(&dir.path().join("t.db"), OpenMode::ReadWriteMigrate).unwrap();
        let c = db.connection_mut();
        let at = UnixMillis;
        let id = add(c, &nt(), at(0)).unwrap();
        let ok = CheckResult::ok(Family::V4, "connect", 5.0);
        let bad = CheckResult::fail(Family::V4, "connect", "refused");
        for (i, r) in [&ok, &ok, &bad, &bad, &bad, &ok].into_iter().enumerate() {
            let t = 60_000 * (i as i64 + 1);
            record(c, id, t, r, at(t), at(t)).unwrap();
        }
        let r = runs(c, id, "v4", 0, 10).unwrap();
        assert_eq!(
            r.iter()
                .map(|x| (x.outcome.as_str(), x.checks))
                .collect::<Vec<_>>(),
            [("ok", 1), ("failed", 3), ("ok", 2)]
        );
        assert_eq!((r[1].from_ms, r[1].to_ms), (180_000, 300_000));
        assert_eq!(r[1].reason.as_deref(), Some("refused"));
        let s = stats(c, id, "v4", 0).unwrap();
        assert_eq!((s.ok, s.failed, s.avg_ms), (3, 3, Some(5.0)));
    }

    #[test]
    fn validation() {
        assert!(nt().validate().is_ok());
        assert!(
            NewTarget {
                approved: false,
                ..nt()
            }
            .validate()
            .is_err()
        );
        assert!(
            NewTarget {
                host: "169.254.169.254".into(),
                ..nt()
            }
            .validate()
            .is_err()
        );
        assert!(NewTarget { port: None, ..nt() }.validate().is_err());
        assert!(
            NewTarget {
                interval_s: 5,
                ..nt()
            }
            .validate()
            .is_err()
        );
        assert!(
            NewTarget {
                timeout_ms: 60_000,
                ..nt()
            }
            .validate()
            .is_err()
        );
        assert!(
            NewTarget {
                host: "bad host".into(),
                ..nt()
            }
            .validate()
            .is_err()
        );
        assert!(
            NewTarget {
                host: "a.example@192.0.2.53".into(),
                ..nt()
            }
            .validate()
            .is_err()
        );
        assert!(
            NewTarget {
                host: "a.example@192.0.2.53".into(),
                protocol: Protocol::Dns,
                ..nt()
            }
            .validate()
            .is_ok()
        );
    }

    #[test]
    fn one_outcome_per_slot_and_coverage() {
        let dir = tempfile::tempdir().unwrap();
        let mut db = Db::open(&dir.path().join("t.db"), OpenMode::ReadWriteMigrate).unwrap();
        let c = db.connection_mut();
        let id = add(c, &nt(), UnixMillis(0)).unwrap();
        let mk = |o: CheckOutcome| CheckResult {
            family: Family::V4,
            outcome: o,
            stage: "connect",
            reason: None,
            latency_ms: Some(1.0),
            rtt_min_ms: None,
            rtt_avg_ms: None,
            rtt_max_ms: None,
            jitter_ms: None,
            sent: None,
            received: None,
            detail: None,
            facts: vec![],
        };
        // A failure then a retry success in the same slot: one final outcome.
        record(
            c,
            id,
            0,
            &mk(CheckOutcome::Failed),
            UnixMillis(1),
            UnixMillis(1),
        )
        .unwrap();
        record(
            c,
            id,
            0,
            &mk(CheckOutcome::Ok),
            UnixMillis(2),
            UnixMillis(2),
        )
        .unwrap();
        record(
            c,
            id,
            60_000,
            &mk(CheckOutcome::Failed),
            UnixMillis(60_001),
            UnixMillis(60_001),
        )
        .unwrap();
        record(
            c,
            id,
            120_000,
            &mk(CheckOutcome::Unknown),
            UnixMillis(120_001),
            UnixMillis(120_001),
        )
        .unwrap();
        let cov = target_coverage(c, id, "v4", (0, 600_000)).unwrap();
        assert_eq!(
            (cov.eligible_slots, cov.known_slots, cov.successful_slots),
            (10, 2, 1)
        );
        assert_eq!(cov.availability_pct, Some(50.0));
        assert_eq!(cov.coverage_pct, Some(20.0));
        assert_eq!(latest_results(c, id).unwrap()[0].outcome, "unknown");
        assert_eq!(last_success(c, id, "v4", 0).unwrap(), Some(2));
        // Disabling stops eligibility from that time on.
        set_enabled(c, id, false, UnixMillis(300_000)).unwrap();
        let cov = target_coverage(c, id, "v4", (0, 600_000)).unwrap();
        assert_eq!(cov.eligible_slots, 5);
        assert!(remove(c, id).unwrap());
        assert!(list(c).unwrap().is_empty());
    }

    #[test]
    fn the_same_check_twice_is_rejected_and_udp_modes_are_validated() {
        let dir = tempfile::tempdir().unwrap();
        let mut db = Db::open(&dir.path().join("t.db"), OpenMode::ReadWriteMigrate).unwrap();
        let id = add(db.connection_mut(), &nt(), UnixMillis(1)).unwrap();
        let again = NewTarget {
            name: "Other name".into(),
            ..nt()
        };
        assert!(
            matches!(add(db.connection_mut(), &again, UnixMillis(2)), Err(TargetError::Duplicate(d)) if d == id)
        );
        // A different port, family or protocol is a different check.
        assert!(
            add(
                db.connection_mut(),
                &NewTarget {
                    port: Some(443),
                    ..nt()
                },
                UnixMillis(3)
            )
            .is_ok()
        );
        assert!(
            add(
                db.connection_mut(),
                &NewTarget {
                    families: Families::V4,
                    ..nt()
                },
                UnixMillis(4)
            )
            .is_ok()
        );
        let udp = NewTarget {
            protocol: Protocol::Udp,
            ..nt()
        };
        assert!(
            add(db.connection_mut(), &udp, UnixMillis(5)).is_ok(),
            "nonce echo"
        );
        let dns = NewTarget {
            expect: Some("dns".into()),
            ..udp.clone()
        };
        assert!(
            add(db.connection_mut(), &dns, UnixMillis(6)).is_ok(),
            "DNS over UDP is its own check"
        );
        assert!(
            NewTarget {
                expect: Some("pong".into()),
                ..udp
            }
            .validate()
            .is_err()
        );
    }
}
