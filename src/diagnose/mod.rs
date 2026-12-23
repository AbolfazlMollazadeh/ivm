//! Diagnose: one operator action that finds the first failing layer.
//!
//! It repeats what failed, then measures only what can explain that failure
//! (path, packet size, name, server name) and compares the outcome with the
//! results of other monitors. Nothing runs by itself and nothing is changed.
//!
//! A monitor is diagnosed where it is measured: the Mother sends a node only
//! the number of a monitor it already runs. A single tool ([`tools`]) names
//! its destination; the node applies the same rules to it as the Mother and
//! refuses private addresses that none of its monitors use. VPN configurations are diagnosed on the Mother
//! only: their credentials never leave it.

pub mod config;
mod monitor;
pub mod node;
pub mod run;
pub mod tools;

pub use monitor::monitor;

use crate::autopsy::{self, Explanation};
use crate::domain::UnixMillis;
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};
use std::time::Duration;
use tokio_util::sync::CancellationToken;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Monitor,
    Config,
    Node,
    Tool,
}

impl Kind {
    pub fn as_str(self) -> &'static str {
        match self {
            Kind::Monitor => "monitor",
            Kind::Config => "config",
            Kind::Node => "node",
            Kind::Tool => "tool",
        }
    }
}

/// What a node is asked to do: diagnose one of its own monitors, or run one
/// tool (`target` is 0 then).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Task {
    pub id: i64,
    pub target: i64,
    pub family: String,
    /// Known quality problem: "loss" or "latency".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trouble: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool: Option<tools::Tool>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Verdict {
    Good,
    Warning,
    Bad,
    #[default]
    Unknown,
}

/// One measurement of a diagnosis.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Step {
    pub title: String,
    pub verdict: Verdict,
    pub summary: String,
    /// Measured values: label and value.
    pub measured: Vec<(String, String)>,
    /// Values derived from them; not measurements.
    pub estimated: Vec<(String, String)>,
    pub head: Vec<String>,
    pub rows: Vec<Vec<String>>,
    /// What the values mean and what they do not prove.
    pub notes: Vec<String>,
    pub missing: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Report {
    pub verdict: Verdict,
    /// What is wrong, in one sentence.
    pub problem: String,
    pub explanation: Explanation,
    pub steps: Vec<Step>,
}

impl Report {
    /// Add a measurement and use its result as evidence.
    fn add(&mut self, s: Step) {
        if !s.summary.is_empty() {
            self.explanation.evidence.push(s.summary.clone());
        }
        self.explanation.missing.extend(s.missing.iter().cloned());
        self.steps.push(s);
    }

    /// A report received from a node is shown as text and kept small.
    fn bounded(mut self) -> Self {
        fn t(s: &mut String, max: usize) {
            *s = crate::redact::redact(s)
                .chars()
                .filter(|c| !c.is_control())
                .take(max)
                .collect();
        }
        fn list(v: &mut Vec<String>, n: usize, max: usize) {
            v.truncate(n);
            v.iter_mut().for_each(|x| t(x, max));
        }
        t(&mut self.problem, 300);
        let e = &mut self.explanation;
        for x in [&mut e.component, &mut e.cause, &mut e.likely_cause] {
            t(x, 400);
        }
        e.layers.truncate(8);
        for l in &mut e.layers {
            t(&mut l.name, 40);
            t(&mut l.state, 20);
        }
        for v in [&mut e.evidence, &mut e.alternatives, &mut e.missing] {
            list(v, 12, 400);
        }
        // Written again by the Mother: a node cannot suggest commands.
        e.steps.clear();
        e.commands.clear();
        self.steps.truncate(6);
        for s in &mut self.steps {
            t(&mut s.title, 60);
            t(&mut s.summary, 400);
            for v in [&mut s.measured, &mut s.estimated] {
                v.truncate(12);
                for (a, b) in v {
                    t(a, 80);
                    t(b, 200);
                }
            }
            list(&mut s.head, 8, 60);
            s.rows.truncate(40);
            s.rows.iter_mut().for_each(|r| list(r, 8, 200));
            list(&mut s.notes, 8, 400);
            list(&mut s.missing, 8, 400);
        }
        self
    }
}

/// What a node sends back.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TaskResult {
    pub id: i64,
    /// `Err`: why there is no report.
    pub report: Result<Report, String>,
}

/// Longest diagnosis.
const LIMIT: Duration = Duration::from_secs(90);

/// One at a time, so that measurements do not disturb each other.
static TURN: LazyLock<tokio::sync::Semaphore> = LazyLock::new(|| tokio::sync::Semaphore::new(1));

/// Tools have their own turns: a long diagnosis does not hold them up, and
/// at most two run beside the monitors.
static TOOL_TURN: LazyLock<tokio::sync::Semaphore> =
    LazyLock::new(|| tokio::sync::Semaphore::new(2));

pub async fn tool(id: i64, t: tools::Tool, known: Vec<String>) -> TaskResult {
    let run = async {
        let _turn = TOOL_TURN.acquire().await;
        tools::run(&t, &known).await
    };
    TaskResult {
        id,
        report: tokio::time::timeout(tools::LIMIT, run)
            .await
            .map_err(|_| "the test took too long".to_string()),
    }
}

/// What runs on this server and can be stopped.
static RUNNING: LazyLock<Mutex<HashMap<i64, CancellationToken>>> = LazyLock::new(Mutex::default);

fn running() -> std::sync::MutexGuard<'static, HashMap<i64, CancellationToken>> {
    RUNNING
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Run `work` until it is done or [`cancel`] names it.
pub async fn stoppable(id: i64, work: impl Future<Output = TaskResult>) -> Option<TaskResult> {
    let stop = CancellationToken::new();
    running().insert(id, stop.clone());
    let r = tokio::select! {
        () = stop.cancelled() => None,
        r = work => Some(r),
    };
    running().remove(&id);
    r
}

/// Stop an open run. A node stops with its next report.
pub fn cancel(c: &Connection, id: i64, now: UnixMillis) -> rusqlite::Result<bool> {
    let n = c.execute(
        "UPDATE diagnostics SET state = 'failed', result = ?3, finished_ms = ?2
         WHERE id = ?1 AND state IN ('queued', 'running')",
        params![id, now.0, STOPPED],
    )?;
    if let Some(t) = running().remove(&id) {
        t.cancel();
    }
    Ok(n > 0)
}

pub async fn limited(id: i64, work: impl Future<Output = Report>) -> TaskResult {
    let run = async {
        let _turn = TURN.acquire().await;
        tokio::time::timeout(LIMIT, work).await
    };
    TaskResult {
        id,
        report: run
            .await
            .map_err(|_| "the diagnosis took too long".to_string()),
    }
}

// ------------------------------------------------------------------- store

#[derive(Debug, Clone, Serialize)]
pub struct View {
    pub id: i64,
    pub kind: String,
    pub subject: String,
    pub state: String,
    pub report: Option<Report>,
    pub error: Option<String>,
    pub created_ms: i64,
    pub finished_ms: Option<i64>,
}

/// Waiting and running diagnoses per source.
const MAX_OPEN: i64 = 5;
/// Diagnoses kept.
const KEEP: i64 = 500;
/// Longest wait for a report before a diagnosis counts as lost.
const LOST_MS: i64 = 4 * 60_000;
/// Runs older than this are dropped, too.
const KEEP_MS: i64 = 90 * 86_400_000;
/// The stored result of a run the operator stopped.
const STOPPED: &str = "stopped by you";

const COLS: &str = "id, kind, subject, state, result, created_ms, finished_ms";

fn view(r: &rusqlite::Row<'_>) -> rusqlite::Result<View> {
    let state: String = r.get(3)?;
    let result: Option<String> = r.get(4)?;
    let done = state == "done";
    Ok(View {
        id: r.get(0)?,
        kind: r.get(1)?,
        subject: r.get(2)?,
        report: result
            .as_deref()
            .filter(|_| done)
            .and_then(|s| serde_json::from_str(s).ok()),
        error: result.filter(|_| !done),
        state,
        created_ms: r.get(5)?,
        finished_ms: r.get(6)?,
    })
}

/// Expire lost diagnoses and drop old ones.
fn tidy(c: &Connection, now: i64) -> rusqlite::Result<()> {
    c.execute(
        "UPDATE diagnostics SET state = 'failed', result = 'no report arrived in time', finished_ms = ?1
         WHERE state IN ('queued', 'running') AND created_ms < ?2",
        params![now, now - LOST_MS],
    )?;
    c.execute(
        "DELETE FROM diagnostics WHERE id <= (SELECT MAX(id) FROM diagnostics) - ?1 OR created_ms < ?2",
        [KEEP, now - KEEP_MS],
    )?;
    Ok(())
}

/// The newest diagnoses of one thing.
pub fn list(
    c: &Connection,
    kind: &str,
    subject: &str,
    now: UnixMillis,
) -> rusqlite::Result<Vec<View>> {
    tidy(c, now.0)?;
    c.prepare(&format!(
        "SELECT {COLS} FROM diagnostics WHERE kind = ?1 AND subject = ?2 ORDER BY id DESC LIMIT 5"
    ))?
    .query_map([kind, subject], view)?
    .collect()
}

pub fn get(c: &Connection, id: i64) -> rusqlite::Result<Option<View>> {
    c.query_row(
        &format!("SELECT {COLS} FROM diagnostics WHERE id = ?1"),
        [id],
        view,
    )
    .optional()
}

/// Which finished and open runs a list shows.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Filter {
    /// "mother" or the number of a node.
    pub source: Option<String>,
    /// "tool", "monitor", "node", "config" or the name of a tool.
    pub kind: Option<String>,
    /// "open", "failed", or a verdict.
    pub status: Option<String>,
    pub q: Option<String>,
    pub since: Option<i64>,
    /// Only runs older than this number (the next page).
    pub before: Option<i64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Run {
    pub id: i64,
    pub kind: String,
    pub subject: String,
    /// The monitor, node or configuration by name; a tool's destination.
    pub name: Option<String>,
    /// The node that measured; `None`: this server.
    pub source: Option<String>,
    pub state: String,
    pub verdict: Option<String>,
    pub text: Option<String>,
    pub created_ms: i64,
    pub finished_ms: Option<i64>,
}

/// Runs on one page of the history.
pub const PAGE: i64 = 20;

/// Runs, newest first, without their reports.
pub fn runs(c: &Connection, f: &Filter, now: UnixMillis) -> rusqlite::Result<(Vec<Run>, bool)> {
    tidy(c, now.0)?;
    let like =
        f.q.as_deref()
            .map(str::trim)
            .filter(|q| !q.is_empty())
            .map(|q| {
                let q: String = q.chars().take(80).collect();
                let mut out = String::from("%");
                for ch in q.chars() {
                    if matches!(ch, '\\' | '%' | '_') {
                        out.push('\\');
                    }
                    out.push(ch);
                }
                out + "%"
            });
    let agent = f
        .source
        .as_deref()
        .filter(|s| !s.is_empty())
        .map(|s| s.parse().unwrap_or(0));
    let some = |x: &Option<String>| x.clone().filter(|x| !x.is_empty());
    let mut l = c
        .prepare_cached(
            "SELECT id, kind, subject, name, source, state, verdict, text, created_ms, finished_ms FROM (
               SELECT d.id, d.kind, d.subject, d.state, d.created_ms, d.finished_ms, IFNULL(d.agent_id, 0) agent,
                 CASE d.kind WHEN 'monitor' THEN t.name WHEN 'node' THEN n.name WHEN 'config' THEN IFNULL(s.name, s.family)
                      ELSE d.params ->> '$.tool.target' END name,
                 a.name source, d.params ->> '$.tool.tool' tool,
                 CASE d.state WHEN 'done' THEN d.result ->> 'verdict' END verdict,
                 CASE d.state WHEN 'done' THEN d.result ->> 'problem' ELSE d.result END text
               FROM diagnostics d LEFT JOIN agents a ON a.id = d.agent_id
                 LEFT JOIN targets t ON t.id = d.target_id
                 LEFT JOIN agents n ON d.kind = 'node' AND n.id = CAST(d.subject AS INTEGER)
                 LEFT JOIN sub_configs s ON d.kind = 'config' AND s.id = d.subject)
             WHERE (?1 IS NULL OR agent = ?1) AND (?2 IS NULL OR kind = ?2 OR tool = ?2)
               AND (?3 IS NULL OR (?3 = 'open' AND state IN ('queued', 'running')) OR state = ?3 OR verdict = ?3)
               AND (?4 IS NULL OR subject LIKE ?4 ESCAPE '\\' OR name LIKE ?4 ESCAPE '\\' OR text LIKE ?4 ESCAPE '\\')
               AND created_ms >= ?5 AND id < ?6 ORDER BY id DESC LIMIT ?7",
        )?
        .query_map(
            params![
                agent,
                some(&f.kind),
                some(&f.status),
                like,
                f.since.unwrap_or(0),
                f.before.unwrap_or(i64::MAX),
                PAGE + 1
            ],
            |r| {
                Ok(Run {
                    id: r.get(0)?,
                    kind: r.get(1)?,
                    subject: r.get(2)?,
                    name: r.get(3)?,
                    source: r.get(4)?,
                    state: r.get(5)?,
                    verdict: r.get(6)?,
                    text: r.get(7)?,
                    created_ms: r.get(8)?,
                    finished_ms: r.get(9)?,
                })
            },
        )?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let more = l.len() as i64 > PAGE;
    l.truncate(PAGE as usize);
    Ok((l, more))
}

/// Ports of one destination in ten minutes; more look like a port scan.
const MAX_PORTS: i64 = 5;

/// Where a diagnosis runs and what it is about.
pub struct New<'a> {
    pub kind: Kind,
    pub subject: &'a str,
    /// The node that measures; `None`: this server.
    pub agent: Option<i64>,
    pub target: Option<i64>,
    pub family: &'a str,
    pub trouble: Option<&'a str>,
    pub tool: Option<&'a tools::Tool>,
}

pub fn create(c: &Connection, n: &New<'_>, now: UnixMillis) -> Result<i64, String> {
    let e = |e: rusqlite::Error| e.to_string();
    tidy(c, now.0).map_err(e)?;
    let p = match n.tool {
        Some(t) => serde_json::json!({ "family": n.family, "tool": t }),
        None => serde_json::json!({ "family": n.family, "trouble": n.trouble }),
    }
    .to_string();
    // Pressing the button twice does not measure twice.
    let same: Option<i64> = c
        .query_row(
            "SELECT id FROM diagnostics WHERE state IN ('queued', 'running') AND kind = ?1 AND subject = ?2
               AND (kind <> 'tool' OR (params = ?3 AND agent_id IS ?4))",
            params![n.kind.as_str(), n.subject, p, n.agent],
            |r| r.get(0),
        )
        .optional()
        .map_err(e)?;
    if let Some(id) = same {
        return Ok(id);
    }
    let open: i64 = c
        .query_row(
            "SELECT COUNT(*) FROM diagnostics WHERE state IN ('queued', 'running') AND agent_id IS ?1",
            [n.agent],
            |r| r.get(0),
        )
        .map_err(e)?;
    if open >= MAX_OPEN {
        return Err("several diagnoses are running already; let them finish first".into());
    }
    if let Some(t) = n.tool {
        let ports: i64 = c
            .query_row(
                "SELECT COUNT(DISTINCT IFNULL(params ->> '$.tool.port', 443)) FROM diagnostics
                 WHERE kind = 'tool' AND created_ms > ?1 AND lower(params ->> '$.tool.target') = lower(?2)
                   AND IFNULL(params ->> '$.tool.port', 443) <> ?3",
                params![now.0 - 600_000, t.target, t.port()],
                |r| r.get(0),
            )
            .map_err(e)?;
        if ports >= MAX_PORTS {
            return Err(
                "five ports of this destination were tested in the last ten minutes; IVM does not scan ports"
                    .into(),
            );
        }
    }
    c.execute(
        "INSERT INTO diagnostics(agent_id, target_id, kind, subject, state, params, created_ms) VALUES (?1, ?2, ?3, ?4, 'queued', ?5, ?6)",
        params![n.agent, n.target, n.kind.as_str(), n.subject, p, now.0],
    )
    .map_err(e)?;
    let id = c.last_insert_rowid();
    c.execute(
        "INSERT INTO audit(at_ms, actor, action, subject, outcome) VALUES (?1, 'web', 'diagnose', ?2, 'ok')",
        params![now.0, format!("{} {}", n.kind.as_str(), n.subject)],
    )
    .map_err(e)?;
    Ok(id)
}

/// Compare a route with the one of the previous diagnosis of this monitor.
/// Only hops that answered both times count: a silent router says nothing.
fn compare_route(c: &Connection, id: i64, new: &mut Report) -> rusqlite::Result<()> {
    let hops = |r: &Report| -> HashMap<String, String> {
        let s = r.steps.iter().find(|s| s.title == "Route");
        s.iter()
            .flat_map(|s| &s.rows)
            .filter(|x| x.len() > 1 && x[1].contains(['.', ':']))
            .map(|x| (x[0].clone(), x[1].clone()))
            .collect()
    };
    let b = hops(new);
    if b.is_empty() {
        return Ok(());
    }
    let old = c
        .prepare_cached(
            "SELECT o.result FROM diagnostics o JOIN diagnostics n ON n.id = ?1
             WHERE o.kind = n.kind AND o.subject = n.subject AND o.state = 'done' AND o.id < n.id
               AND o.params ->> 'family' = n.params ->> 'family' ORDER BY o.id DESC LIMIT 5",
        )?
        .query_map([id], |r| r.get::<_, String>(0))?
        .collect::<Result<Vec<_>, _>>()?;
    let Some(a) = old
        .iter()
        .filter_map(|s| serde_json::from_str::<Report>(s).ok())
        .map(|r| hops(&r))
        .find(|h| !h.is_empty())
    else {
        return Ok(());
    };
    let both: Vec<_> = b.iter().filter_map(|(k, v)| Some((v, a.get(k)?))).collect();
    let moved = both
        .iter()
        .filter(|(now, was)| !now.split(", ").any(|x| was.split(", ").any(|y| x == y)))
        .count();
    if moved > 0 {
        new.explanation.evidence.push(format!(
            "{moved} of {} hops differ from the previous diagnosis. Routes also change in normal operation.",
            both.len()
        ));
    }
    Ok(())
}

/// Causes in the network that other monitors can place.
fn vague(cause: &str) -> bool {
    matches!(
        cause,
        "no_packets" | "connection_cut" | "tls_silent" | "app_slow" | "no_route" | "quic_blocked"
    )
}

/// Store a result, once, for a diagnosis of this source that is still open.
pub fn finish(
    c: &Connection,
    agent: Option<i64>,
    r: TaskResult,
    now: UnixMillis,
) -> rusqlite::Result<bool> {
    let row: Option<(Option<i64>, String)> = c
        .query_row(
            "SELECT target_id, IFNULL(params ->> 'family', 'v4') FROM diagnostics
             WHERE id = ?1 AND agent_id IS ?2 AND state IN ('queued', 'running')",
            params![r.id, agent],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    let Some((target, family)) = row else {
        return Ok(false);
    };
    let target = match target {
        Some(t) => crate::targets::list(c)
            .unwrap_or_default()
            .into_iter()
            .find(|x| x.id == t),
        None => None,
    };
    let (state, text) = match r.report {
        Ok(x) => {
            let mut x = if agent.is_some() { x.bounded() } else { x };
            if let Some(t) = target {
                let e = &mut x.explanation;
                e.component = t.name.clone();
                if x.verdict != Verdict::Good {
                    if autopsy::cause_text(&e.cause, false).is_none() {
                        e.cause = "unknown".into();
                    }
                    let failed = vague(&e.cause);
                    if failed {
                        let _ = autopsy::compare(c, &t, &family, true, e, now.0);
                    }
                    e.steps = autopsy::steps(&e.cause);
                    e.commands = autopsy::commands(&t, &family);
                }
                compare_route(c, r.id, &mut x)?;
            }
            ("done", serde_json::to_string(&x).unwrap_or_default())
        }
        Err(m) => (
            "failed",
            m.chars().filter(|c| !c.is_control()).take(300).collect(),
        ),
    };
    c.execute(
        "UPDATE diagnostics SET state = ?2, result = ?3, finished_ms = ?4 WHERE id = ?1",
        params![r.id, state, text, now.0],
    )?;
    Ok(true)
}

/// Open diagnoses of a node; it starts the ones it does not know yet.
pub fn open_tasks(c: &Connection, agent: i64, now: UnixMillis) -> rusqlite::Result<Vec<Task>> {
    tidy(c, now.0)?;
    c.execute(
        "UPDATE diagnostics SET state = 'running' WHERE agent_id = ?1 AND state = 'queued'",
        [agent],
    )?;
    c.prepare_cached(
        "SELECT id, IFNULL(target_id, 0), params ->> 'family', params ->> 'trouble', params ->> 'tool' FROM diagnostics
         WHERE agent_id = ?1 AND state = 'running' AND (target_id IS NOT NULL OR kind = 'tool') ORDER BY id",
    )?
    .query_map([agent], |r| {
        Ok(Task {
            id: r.get(0)?,
            target: r.get(1)?,
            family: r.get(2)?,
            trouble: r.get(3)?,
            tool: r
                .get::<_, Option<String>>(4)?
                .and_then(|s| serde_json::from_str(&s).ok()),
        })
    })?
    .collect()
}

#[cfg(test)]
mod tests;
