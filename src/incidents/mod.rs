//! Incidents, rules and the notification outbox (Phase 6: N01, N02, N04).
//!
//! Every rule yields, per resource, one of: bad (opening evidence met),
//! good (recovery evidence met, with its own lower threshold or window), or
//! unknown. Unknown never opens or closes anything, so missing or stale data
//! keeps an open incident open. An incident change and its notification are
//! written in the same transaction; at most one incident per key is open.

pub mod messages;
pub mod resources;
pub mod rules;

use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};

use crate::autopsy::Explanation;
use crate::domain::UnixMillis;

/// Version of the rule policy recorded with each incident.
pub const POLICY_VERSION: i64 = 1;
/// Bound on pending notifications (N04).
pub const OUTBOX_MAX_PENDING: i64 = 500;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Evidence {
    pub value: Option<f64>,
    pub unit: String,
    pub threshold: String,
    pub window_s: i64,
    pub observations: usize,
    pub coverage_pct: Option<f64>,
    pub detail: String,
    pub next_check: String,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Verdict {
    Bad(Evidence),
    Good(Evidence),
    /// Nothing measures this any more, for the given reason. The incident
    /// ends without claiming a recovery.
    Ended(String),
    /// Another incident says more about the same thing. This one ends
    /// without a message.
    Replaced(String),
    Unknown,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Signal {
    /// rule:observer:resource
    pub key: String,
    pub rule: &'static str,
    /// Sanitized label (no secrets, no customer names).
    pub resource: String,
    pub severity: &'static str,
    pub verdict: Verdict,
    /// Display name of the node that measured it; `None` for this server.
    pub source: Option<String>,
    /// Key of a wider incident that explains this one.
    pub parent: Option<String>,
    pub explanation: Option<Explanation>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Incident {
    pub id: i64,
    pub key: String,
    pub rule: String,
    pub resource: String,
    pub severity: String,
    pub state: String,
    pub opened_ms: i64,
    pub resolved_ms: Option<i64>,
    pub open_evidence: Evidence,
    pub last_evidence: Evidence,
    pub recover_evidence: Option<Evidence>,
    pub ack_ms: Option<i64>,
    pub silence_until_ms: Option<i64>,
    /// The node that measured it; `None` for this server.
    pub source: Option<String>,
    pub parent_id: Option<i64>,
    pub explanation: Option<Explanation>,
}

impl Incident {
    pub fn code(&self) -> String {
        format!("INC-{}", self.id)
    }
}

fn ev(s: &str) -> Evidence {
    serde_json::from_str(s).unwrap_or(Evidence {
        value: None,
        unit: String::new(),
        threshold: String::new(),
        window_s: 0,
        observations: 0,
        coverage_pct: None,
        detail: String::new(),
        next_check: String::new(),
    })
}

fn row(r: &rusqlite::Row<'_>) -> rusqlite::Result<Incident> {
    Ok(Incident {
        id: r.get(0)?,
        key: r.get(1)?,
        rule: r.get(2)?,
        resource: r.get(3)?,
        severity: r.get(4)?,
        state: r.get(5)?,
        opened_ms: r.get(6)?,
        resolved_ms: r.get(7)?,
        open_evidence: ev(&r.get::<_, String>(8)?),
        last_evidence: ev(&r.get::<_, String>(9)?),
        recover_evidence: r.get::<_, Option<String>>(10)?.map(|s| ev(&s)),
        ack_ms: r.get(11)?,
        silence_until_ms: r.get(12)?,
        source: r.get(13)?,
        parent_id: r.get(14)?,
        explanation: r
            .get::<_, Option<String>>(15)?
            .and_then(|s| serde_json::from_str(&s).ok()),
    })
}

/// Short English name of what a rule detects.
pub fn title(rule: &str) -> &'static str {
    messages::rule_name(rule, messages::Lang::En)
}

/// What an incident is about, read from its key: the kind and id the
/// dashboard links to (monitor, config, node), or the page
/// that shows it (panel, feed, subs, server).
pub fn subject(key: &str) -> (&'static str, Option<String>) {
    let parts: Vec<&str> = key.split(':').collect();
    let (kind, last) = (parts[0], parts.last().copied().unwrap_or(""));
    if let Some(id) = last.strip_prefix("agent-") {
        return ("node", Some(id.into()));
    }
    match (kind, parts.as_slice()) {
        // The observer is the second part; a monitor ends with its family.
        (_, [.., id, "v4" | "v6"]) => ("monitor", Some((*id).into())),
        ("panel" | "nodes", [_, _, id]) => ("panel", Some((*id).into())),
        ("node" | "nodetraffic", [_, _, panel, ..]) => ("panel", Some((*panel).into())),
        ("feed", [_, _, id]) => ("feed", Some((*id).into())),
        ("configs" | "cserver", _) => ("subs", None),
        ("queue", _) => ("telegram", None),
        (_, [_, _, id]) if id.len() == 16 && id.bytes().all(|b| b.is_ascii_hexdigit()) => {
            ("config", Some((*id).into()))
        }
        _ => ("server", None),
    }
}

/// An incident as the dashboard shows it: what happened, why, what to do.
pub fn view(i: &Incident) -> serde_json::Value {
    let e = i.explanation.as_ref();
    let action = e
        .and_then(|e| e.steps.first().cloned())
        .or_else(|| messages::advice(&i.rule, messages::Lang::En).map(Into::into));
    let (kind, id) = subject(&i.key);
    serde_json::json!({
        "subject": { "kind": kind, "id": id },
        "incident": i, "code": i.code(), "title": title(&i.rule), "action": action,
        "cause": e.and_then(|e| crate::autopsy::cause_text(&e.cause, false)),
    })
}

/// Reachable monitors with an open warning: `degraded`, or `risk` when an
/// outage is possible. A confirmed outage has its own state.
pub fn warnings(c: &Connection) -> rusqlite::Result<std::collections::HashMap<i64, &'static str>> {
    let mut st = c.prepare_cached(
        "SELECT key, rule FROM incidents WHERE state = 'open' AND rule IN ('outage_risk', 'packet_loss', 'latency', 'jitter')",
    )?;
    let mut out = std::collections::HashMap::new();
    let rows = st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
    for row in rows {
        let (key, rule) = row?;
        let ("monitor", Some(id)) = subject(&key) else {
            continue;
        };
        let Ok(id) = id.parse() else { continue };
        if rule == "outage_risk" {
            out.insert(id, "risk");
        } else {
            out.entry(id).or_insert("degraded");
        }
    }
    Ok(out)
}

const COLS: &str = "id, key, rule, resource, severity, state, opened_ms, resolved_ms, open_evidence, last_evidence, recover_evidence, ack_ms, silence_until_ms, source, parent_id, explanation";

pub fn list(c: &Connection, open_only: bool, limit: u32) -> rusqlite::Result<Vec<Incident>> {
    let sql = format!(
        "SELECT {COLS} FROM incidents WHERE (?1 = 0 OR state = 'open') ORDER BY state = 'open' DESC, opened_ms DESC LIMIT ?2"
    );
    let mut st = c.prepare(&sql)?;
    st.query_map(params![i64::from(open_only), limit], row)?
        .collect()
}

pub fn get(c: &Connection, id: i64) -> rusqlite::Result<Option<Incident>> {
    c.query_row(
        &format!("SELECT {COLS} FROM incidents WHERE id = ?1"),
        [id],
        row,
    )
    .optional()
}

/// What a notification carries: facts only; wording is chosen at send time.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Payload {
    pub kind: String,
    pub incident: Option<String>,
    pub rule: String,
    pub resource: String,
    pub severity: String,
    pub observer: String,
    pub at_ms: i64,
    pub opened_ms: Option<i64>,
    pub evidence: Option<Evidence>,
    /// Milestone duration (seconds) or other kind-specific number.
    pub number: Option<i64>,
    pub text: Option<String>,
    /// The server that measured it, by display name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub explanation: Option<Explanation>,
}

/// Enqueue a notification. The caller decides the transaction.
pub fn enqueue(
    c: &Connection,
    event_id: &str,
    incident: Option<i64>,
    p: &Payload,
    next_ms: i64,
) -> rusqlite::Result<bool> {
    let pending: i64 = c.query_row(
        "SELECT COUNT(*) FROM outbox WHERE state = 'pending'",
        [],
        |r| r.get(0),
    )?;
    if pending >= OUTBOX_MAX_PENDING {
        // Overflow: drop the oldest non-incident (milestone/summary) entry,
        // else the oldest entry, and record it as dropped.
        c.execute(
            "UPDATE outbox SET state = 'dropped', last_error = 'queue full' WHERE id = (
               SELECT id FROM outbox WHERE state = 'pending' ORDER BY incident_id IS NOT NULL, id LIMIT 1)",
            [],
        )?;
    }
    // Incident messages created during planned maintenance are recorded but
    // not sent (collection and incident history continue).
    let quiet = incident.is_some() && in_maintenance(c, p.at_ms)?;
    let n = c.execute(
        "INSERT OR IGNORE INTO outbox(event_id, incident_id, kind, created_ms, payload, state, next_ms, last_error) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        params![
            event_id,
            incident,
            p.kind,
            p.at_ms,
            serde_json::to_string(p).unwrap_or_default(),
            if quiet { "expired" } else { "pending" },
            next_ms,
            quiet.then_some("planned maintenance")
        ],
    )?;
    Ok(n == 1)
}

#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize)]
pub struct Applied {
    pub opened: Vec<i64>,
    pub resolved: Vec<i64>,
    /// Closed because nothing measures them any more.
    pub ended: Vec<i64>,
}

/// Openings of one key within an hour after which its messages wait.
const FLAPS: i64 = 3;
const FLAP_WAIT_MS: i64 = 900_000;

struct Open {
    id: i64,
    opened_ms: i64,
    silence: Option<i64>,
    parent: Option<i64>,
    rule: String,
    severity: String,
}

fn open_of(c: &Connection, key: &str) -> rusqlite::Result<Option<Open>> {
    c.prepare_cached(
        "SELECT id, opened_ms, silence_until_ms, parent_id, rule, severity FROM incidents WHERE key = ?1 AND state = 'open'",
    )?
    .query_row([key], |r| {
        Ok(Open {
            id: r.get(0)?,
            opened_ms: r.get(1)?,
            silence: r.get(2)?,
            parent: r.get(3)?,
            rule: r.get(4)?,
            severity: r.get(5)?,
        })
    })
    .optional()
}

/// Set aside a queued message; the incident list still shows everything.
fn set_aside(c: &Connection, incident: i64, why: &str) -> rusqlite::Result<usize> {
    c.execute(
        "UPDATE outbox SET state = 'grouped', last_error = ?2 WHERE incident_id = ?1 AND state = 'pending'",
        params![incident, why],
    )
}

/// Whether the operator was told about the incident.
fn told(c: &Connection, incident: i64) -> rusqlite::Result<bool> {
    c.query_row(
        "SELECT EXISTS(SELECT 1 FROM outbox WHERE incident_id = ?1 AND kind = 'open' AND (state IN ('pending', 'delivered') OR (state = 'grouped' AND delivered_ms IS NOT NULL)))",
        [incident],
        |r| r.get(0),
    )
}

/// Apply signals: open, update evidence, resolve or end. Each change and its
/// notification commit together.
pub fn apply(
    c: &mut Connection,
    observer: &str,
    signals: &[Signal],
    now: UnixMillis,
) -> rusqlite::Result<Applied> {
    let mut out = Applied::default();
    let tx = c.transaction()?;
    let maint = in_maintenance(&tx, now.0)?;
    // Wide incidents first, so the single ones can refer to them.
    let order = signals
        .iter()
        .filter(|s| s.parent.is_none())
        .chain(signals.iter().filter(|s| s.parent.is_some()));
    for s in order {
        let open = open_of(&tx, &s.key)?;
        let parent = match &s.parent {
            Some(k) => open_of(&tx, k)?.map(|p| p.id),
            None => None,
        };
        let payload = |kind: &str, id: i64, opened: i64, e: Option<&Evidence>| Payload {
            kind: kind.into(),
            incident: Some(format!("INC-{id}")),
            rule: s.rule.into(),
            resource: s.resource.clone(),
            severity: s.severity.into(),
            observer: observer.into(),
            at_ms: now.0,
            opened_ms: Some(opened),
            evidence: e.cloned(),
            number: None,
            text: None,
            source: s.source.clone(),
            explanation: s.explanation.clone(),
        };
        let why = s
            .explanation
            .as_ref()
            .and_then(|e| serde_json::to_string(e).ok());
        match (&s.verdict, open) {
            (Verdict::Bad(_), None) if maint => {}
            (Verdict::Bad(e), None) => {
                let recent: i64 = tx.query_row(
                    "SELECT COUNT(*) FROM incidents WHERE key = ?1 AND opened_ms > ?2",
                    params![s.key, now.0 - 3_600_000],
                    |r| r.get(0),
                )?;
                let j = serde_json::to_string(e).unwrap_or_default();
                tx.execute(
                    "INSERT INTO incidents(key, rule, resource, severity, state, opened_ms, open_evidence, last_evidence, policy_version, source, parent_id, explanation)
                     VALUES (?1, ?2, ?3, ?4, 'open', ?5, ?6, ?6, ?7, ?8, ?9, ?10)",
                    params![s.key, s.rule, s.resource, s.severity, now.0, j, POLICY_VERSION, s.source, parent, why],
                )?;
                let id = tx.last_insert_rowid();
                // One that keeps coming and going waits a while; if it ends
                // before that, nothing is sent.
                let next = now.0 + if recent >= FLAPS { FLAP_WAIT_MS } else { 0 };
                enqueue(
                    &tx,
                    &format!("inc-{id}-open"),
                    Some(id),
                    &payload("open", id, now.0, Some(e)),
                    next,
                )?;
                if let Some(p) = parent {
                    set_aside(&tx, id, &format!("part of INC-{p}"))?;
                }
                out.opened.push(id);
            }
            (Verdict::Bad(e), Some(o)) => {
                tx.execute(
                    "UPDATE incidents SET last_evidence = ?2, explanation = COALESCE(?3, explanation) WHERE id = ?1",
                    params![o.id, serde_json::to_string(e).unwrap_or_default(), why],
                )?;
                // The wide incident ended and this one did not: it is a
                // problem of its own and is reported now.
                if let Some(p) = o.parent {
                    let over: bool = tx.query_row(
                        "SELECT NOT EXISTS(SELECT 1 FROM incidents WHERE id = ?1 AND state = 'open')",
                        [p],
                        |r| r.get(0),
                    )?;
                    if over {
                        tx.execute(
                            "UPDATE incidents SET parent_id = NULL WHERE id = ?1",
                            [o.id],
                        )?;
                        enqueue(
                            &tx,
                            &format!("inc-{}-alone", o.id),
                            Some(o.id),
                            &payload("open", o.id, o.opened_ms, Some(e)),
                            now.0,
                        )?;
                    }
                }
            }
            (Verdict::Good(e), Some(o)) => {
                tx.execute(
                    "UPDATE incidents SET state = 'resolved', resolved_ms = ?2, recover_evidence = ?3 WHERE id = ?1",
                    params![o.id, now.0, serde_json::to_string(e).unwrap_or_default()],
                )?;
                let waiting: bool = tx.query_row(
                    "SELECT EXISTS(SELECT 1 FROM outbox WHERE incident_id = ?1 AND kind = 'open' AND state = 'pending' AND attempts = 0 AND next_ms > ?2)",
                    params![o.id, now.0],
                    |r| r.get(0),
                )?;
                if waiting && o.silence.is_none() {
                    set_aside(&tx, o.id, "recovered before it was sent")?;
                }
                if told(&tx, o.id)? {
                    // A silenced incident's recovery waits with its opening.
                    let next = o.silence.filter(|t| *t > now.0).unwrap_or(now.0);
                    enqueue(
                        &tx,
                        &format!("inc-{}-recover", o.id),
                        Some(o.id),
                        &payload("recover", o.id, o.opened_ms, Some(e)),
                        next,
                    )?;
                }
                out.resolved.push(o.id);
            }
            (Verdict::Ended(why) | Verdict::Replaced(why), Some(o)) => {
                let e = Evidence {
                    detail: why.clone(),
                    ..ev("")
                };
                tx.execute(
                    "UPDATE incidents SET state = 'resolved', resolved_ms = ?2, recover_evidence = ?3 WHERE id = ?1",
                    params![o.id, now.0, serde_json::to_string(&e).unwrap_or_default()],
                )?;
                let unsent = set_aside(&tx, o.id, why)?;
                if matches!(s.verdict, Verdict::Ended(_)) && unsent == 0 && told(&tx, o.id)? {
                    let mut p = payload("ended", o.id, o.opened_ms, Some(&e));
                    p.rule = o.rule;
                    p.severity = o.severity;
                    enqueue(&tx, &format!("inc-{}-ended", o.id), Some(o.id), &p, now.0)?;
                }
                out.ended.push(o.id);
            }
            _ => {}
        }
    }
    tx.commit()?;
    Ok(out)
}

pub fn acknowledge(c: &Connection, id: i64, now: UnixMillis) -> rusqlite::Result<bool> {
    Ok(c.execute(
        "UPDATE incidents SET ack_ms = COALESCE(ack_ms, ?2) WHERE id = ?1",
        params![id, now.0],
    )? == 1)
}

/// Delay delivery for this incident until `until` (collection continues).
pub fn silence(c: &Connection, id: i64, until: i64) -> rusqlite::Result<bool> {
    let n = c.execute(
        "UPDATE incidents SET silence_until_ms = ?2 WHERE id = ?1",
        params![id, until],
    )?;
    c.execute(
        "UPDATE outbox SET next_ms = MAX(next_ms, ?2) WHERE incident_id = ?1 AND state = 'pending'",
        params![id, until],
    )?;
    Ok(n == 1)
}

#[derive(Debug, Clone, Serialize)]
pub struct OutboxRow {
    pub id: i64,
    pub event_id: String,
    pub incident_id: Option<i64>,
    pub kind: String,
    pub created_ms: i64,
    pub state: String,
    pub attempts: i64,
    pub next_ms: i64,
    pub last_error: Option<String>,
    pub delivered_ms: Option<i64>,
    #[serde(skip)]
    pub payload: String,
}

pub fn outbox(c: &Connection, limit: u32) -> rusqlite::Result<Vec<OutboxRow>> {
    let mut st = c.prepare(
        "SELECT id, event_id, incident_id, kind, created_ms, state, attempts, next_ms, last_error, delivered_ms, payload FROM outbox ORDER BY id DESC LIMIT ?1",
    )?;
    st.query_map([limit], |r| {
        Ok(OutboxRow {
            id: r.get(0)?,
            event_id: r.get(1)?,
            incident_id: r.get(2)?,
            kind: r.get(3)?,
            created_ms: r.get(4)?,
            state: r.get(5)?,
            attempts: r.get(6)?,
            next_ms: r.get(7)?,
            last_error: r.get(8)?,
            delivered_ms: r.get(9)?,
            payload: r.get(10)?,
        })
    })?
    .collect()
}

/// Due entries in send order. Per incident, an entry waits while an older
/// entry of the same incident is still pending (ordering, N04).
pub fn due(c: &Connection, now: i64, limit: u32) -> rusqlite::Result<Vec<OutboxRow>> {
    let mut st = c.prepare(
        "SELECT o.id, o.event_id, o.incident_id, o.kind, o.created_ms, o.state, o.attempts, o.next_ms, o.last_error, o.delivered_ms, o.payload
         FROM outbox o WHERE o.state = 'pending' AND o.next_ms <= ?1
           AND NOT EXISTS (SELECT 1 FROM outbox p WHERE p.incident_id = o.incident_id AND p.state = 'pending' AND p.id < o.id)
         ORDER BY o.id LIMIT ?2",
    )?;
    st.query_map(params![now, limit], |r| {
        Ok(OutboxRow {
            id: r.get(0)?,
            event_id: r.get(1)?,
            incident_id: r.get(2)?,
            kind: r.get(3)?,
            created_ms: r.get(4)?,
            state: r.get(5)?,
            attempts: r.get(6)?,
            next_ms: r.get(7)?,
            last_error: r.get(8)?,
            delivered_ms: r.get(9)?,
            payload: r.get(10)?,
        })
    })?
    .collect()
}

pub fn mark(
    c: &Connection,
    id: i64,
    state: &str,
    err: Option<&str>,
    next_ms: Option<i64>,
    now: i64,
) -> rusqlite::Result<()> {
    c.execute(
        "UPDATE outbox SET state = ?2, attempts = attempts + 1, last_error = ?3, next_ms = COALESCE(?4, next_ms),
           delivered_ms = CASE WHEN ?2 IN ('delivered', 'grouped') THEN ?5 ELSE delivered_ms END WHERE id = ?1",
        params![id, state, err.map(|e| crate::redact::redact(e).into_owned()), next_ms, now],
    )?;
    Ok(())
}

/// Entries older than this are not sent individually any more.
pub const STALE_MS: i64 = 24 * 3_600_000;

/// Expire stale pending entries (stale reminders are suppressed).
pub fn expire(c: &Connection, now: i64) -> rusqlite::Result<usize> {
    c.execute(
        "UPDATE outbox SET state = 'expired', last_error = 'older than 24 hours' WHERE state = 'pending' AND created_ms < ?1",
        [now - STALE_MS],
    )
}

pub fn prune(c: &Connection, now: UnixMillis) -> rusqlite::Result<()> {
    c.execute(
        "DELETE FROM outbox WHERE state != 'pending' AND created_ms < ?1",
        [now.0 - 30 * 86_400_000],
    )?;
    c.execute(
        "DELETE FROM incidents WHERE state = 'resolved' AND resolved_ms < ?1",
        [now.0 - 365 * 86_400_000],
    )?;
    Ok(())
}

// ------------------------------------------------------------ milestones

pub const MILESTONES_S: [i64; 8] = [
    3600,
    6 * 3600,
    12 * 3600,
    86_400,
    3 * 86_400,
    7 * 86_400,
    15 * 86_400,
    30 * 86_400,
];
pub const SETTING_RUN: &str = "healthy_run";

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct HealthyRun {
    pub start_ms: i64,
    pub sent: Vec<i64>,
}

/// Healthy-run milestones (N02): once per run; eligibility requires no open
/// incident, fresh data and at least 95% known coverage of host samples over
/// the run. Only the largest newly reached milestone is sent.
pub fn milestones(
    c: &Connection,
    observer: &str,
    interval_s: i64,
    now: UnixMillis,
) -> rusqlite::Result<Option<i64>> {
    let open: i64 = c.query_row(
        "SELECT COUNT(*) FROM incidents WHERE state = 'open'",
        [],
        |r| r.get(0),
    )?;
    let last_resolved: Option<i64> =
        c.query_row("SELECT MAX(resolved_ms) FROM incidents", [], |r| r.get(0))?;
    let mut run: HealthyRun = crate::settings::get(c, SETTING_RUN)?.unwrap_or_default();
    if open > 0 {
        if run.start_ms != 0 {
            crate::settings::put(c, SETTING_RUN, &HealthyRun::default())?;
        }
        return Ok(None);
    }
    let start = last_resolved.unwrap_or(0).max(run.start_ms);
    if run.start_ms == 0 || start > run.start_ms {
        run = HealthyRun {
            start_ms: if run.start_ms == 0 && last_resolved.is_none() {
                now.0
            } else {
                start
            },
            sent: vec![],
        };
        crate::settings::put(c, SETTING_RUN, &run)?;
    }
    let elapsed_s = (now.0 - run.start_ms) / 1000;
    let Some(&m) = MILESTONES_S
        .iter()
        .rev()
        .find(|m| elapsed_s >= **m && !run.sent.contains(m))
    else {
        return Ok(None);
    };
    let vals = crate::analysis::window_values(c, "host.cpu.util", "cpu", run.start_ms)?;
    let known = vals.iter().flatten().count() as f64;
    let expected = (elapsed_s / interval_s.max(1)).max(1) as f64;
    let coverage = (known / expected * 100.0).min(100.0);
    let fresh: Option<i64> = c.query_row(
        "SELECT MAX(x.ts_ms) FROM samples x JOIN series s ON s.id = x.series_id WHERE s.kind = 'host.cpu.util'",
        [],
        |r| r.get(0),
    )?;
    if coverage < 95.0 || fresh.is_none_or(|t| now.0 - t > interval_s * 3000 + 5000) {
        return Ok(None);
    }
    for x in MILESTONES_S.iter().filter(|x| **x <= m) {
        if !run.sent.contains(x) {
            run.sent.push(*x);
        }
    }
    crate::settings::put(c, SETTING_RUN, &run)?;
    let p = Payload {
        kind: "milestone".into(),
        incident: None,
        rule: "healthy_run".into(),
        resource: "monitoring".into(),
        severity: "info".into(),
        observer: observer.into(),
        at_ms: now.0,
        opened_ms: Some(run.start_ms),
        evidence: Some(Evidence {
            value: Some(coverage),
            unit: "%".into(),
            threshold: ">= 95% coverage".into(),
            window_s: elapsed_s,
            observations: known as usize,
            coverage_pct: Some(coverage),
            detail: String::new(),
            next_check: String::new(),
        }),
        number: Some(m),
        text: None,
        source: None,
        explanation: None,
    };
    enqueue(
        c,
        &format!("milestone-{}-{m}", run.start_ms),
        None,
        &p,
        now.0,
    )?;
    Ok(Some(m))
}

#[cfg(test)]
mod tests;

// ------------------------------------------------------------ maintenance

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Window {
    pub id: i64,
    pub start_ms: i64,
    pub end_ms: i64,
    pub note: String,
}

pub fn windows(c: &Connection, from_ms: i64) -> rusqlite::Result<Vec<Window>> {
    let mut st = c.prepare(
        "SELECT id, start_ms, end_ms, note FROM maintenance WHERE end_ms > ?1 ORDER BY start_ms",
    )?;
    st.query_map([from_ms], |r| {
        Ok(Window {
            id: r.get(0)?,
            start_ms: r.get(1)?,
            end_ms: r.get(2)?,
            note: r.get(3)?,
        })
    })?
    .collect()
}

pub fn in_maintenance(c: &Connection, at: i64) -> rusqlite::Result<bool> {
    Ok(c.query_row(
        "SELECT COUNT(*) FROM maintenance WHERE start_ms <= ?1 AND end_ms > ?1",
        [at],
        |r| r.get::<_, i64>(0),
    )? > 0)
}

/// Plan a maintenance window: at most 7 days long, ending in the future.
pub fn add_window(
    c: &Connection,
    start_ms: i64,
    end_ms: i64,
    note: &str,
    now: i64,
) -> Result<i64, String> {
    let note: String = note.chars().filter(|c| !c.is_control()).take(120).collect();
    if end_ms <= start_ms || end_ms <= now {
        return Err("the window must end after it starts and in the future".into());
    }
    if end_ms - start_ms > 7 * 86_400_000 {
        return Err("a window can last at most 7 days".into());
    }
    c.execute(
        "INSERT INTO maintenance(start_ms, end_ms, note) VALUES (?1, ?2, ?3)",
        params![start_ms, end_ms, note.trim()],
    )
    .map_err(|e| e.to_string())?;
    Ok(c.last_insert_rowid())
}

pub fn delete_window(c: &Connection, id: i64) -> rusqlite::Result<bool> {
    Ok(c.execute("DELETE FROM maintenance WHERE id = ?1", [id])? == 1)
}

// ------------------------------------------------------------ daily digest

pub const SETTING_DIGEST_DAY: &str = "digest_last_day";

/// Queue the daily digest once per UTC day after `hour_utc`. Facts only:
/// incidents opened and resolved in the last 24 h, open now, coverage of
/// host samples and verified configurations.
pub fn digest(
    c: &Connection,
    observer: &str,
    interval_s: i64,
    hour_utc: u8,
    now: UnixMillis,
) -> rusqlite::Result<bool> {
    let day = now.0 / 86_400_000;
    let hour = (now.0 % 86_400_000) / 3_600_000;
    if hour < i64::from(hour_utc.min(23)) {
        return Ok(false);
    }
    if crate::settings::get::<i64>(c, SETTING_DIGEST_DAY)?.is_some_and(|d| d >= day) {
        return Ok(false);
    }
    let from = now.0 - 86_400_000;
    let opened: i64 = c.query_row(
        "SELECT COUNT(*) FROM incidents WHERE opened_ms >= ?1",
        [from],
        |r| r.get(0),
    )?;
    let resolved: i64 = c.query_row(
        "SELECT COUNT(*) FROM incidents WHERE resolved_ms >= ?1",
        [from],
        |r| r.get(0),
    )?;
    let open: i64 = c.query_row(
        "SELECT COUNT(*) FROM incidents WHERE state = 'open'",
        [],
        |r| r.get(0),
    )?;
    let samples = crate::analysis::window_values(c, "host.cpu.util", "cpu", from)?
        .iter()
        .flatten()
        .count() as f64;
    let coverage = (samples / (86_400.0 / interval_s.max(1) as f64) * 100.0).min(100.0);
    let (tested, verified): (i64, i64) = c.query_row(
        "SELECT COUNT(DISTINCT config_id), COUNT(DISTINCT CASE WHEN outcome = 'verified' THEN config_id END) FROM config_tests WHERE ts_ms >= ?1",
        [from],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    crate::settings::put(c, SETTING_DIGEST_DAY, &day)?;
    let text = format!("{opened}|{resolved}|{open}|{coverage:.1}|{verified}|{tested}");
    let p = Payload {
        kind: "digest".into(),
        incident: None,
        rule: "digest".into(),
        resource: "daily".into(),
        severity: "info".into(),
        observer: observer.into(),
        at_ms: now.0,
        opened_ms: None,
        evidence: None,
        number: None,
        text: Some(text),
        source: None,
        explanation: None,
    };
    enqueue(c, &format!("digest-{day}"), None, &p, now.0)
}
