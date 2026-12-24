//! The network tools: path MTU, route, and route changes ([`routes`]).
//!
//! Each tool is one measurement on request, from this server or from a node.
//! Whoever measures checks the request again and resolves the name itself,
//! once: every packet of the run goes to that one address, so a name cannot
//! point somewhere else in the middle of it. Private addresses are measured
//! only when a monitor of the same source already uses them, because that is
//! how an operator approves them. Everything is bounded: packets, sizes,
//! hops, time and runs a minute. Nothing is changed on any server.

pub mod report;
pub mod routes;

use crate::domain::UnixMillis;
use crate::probes::{Family, trace};
use report::{Report, bounded, refused};
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr};
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};
use tokio_util::sync::CancellationToken;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Name {
    Mtu,
    Route,
}

impl Name {
    pub fn as_str(self) -> &'static str {
        match self {
            Name::Mtu => "mtu",
            Name::Route => "route",
        }
    }
}

/// One request, as the dashboard and a node receive it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Tool {
    pub tool: Name,
    pub target: String,
    /// `None`: IPv4 if the destination has it, else IPv6.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub family: Option<Family>,
}

/// Rounds of a route measurement: packets sent to each hop.
const ROUNDS: u32 = 5;
/// Longest run, including a wait for the run before it.
const LIMIT: Duration = Duration::from_secs(75);

impl Tool {
    /// Short text for lists: the tool and its destination.
    pub fn subject(&self) -> String {
        format!("{} {}", self.tool.as_str(), self.target)
    }

    pub fn validate(&self) -> Result<(), &'static str> {
        let t = &self.target;
        if !t.is_ascii() {
            return Err(
                "enter an international name in its technical form, which starts with xn--",
            );
        }
        let ip = t.parse::<IpAddr>().is_ok();
        let number = |l: &str| l.starts_with("0x") || l.bytes().all(|b| b.is_ascii_digit());
        if t.contains('@')
            || !crate::targets::host_ok(t)
            // "127.1" or "0x7f000001" would be read as an address.
            || (!ip && t.trim_end_matches('.').rsplit('.').next().is_none_or(number))
        {
            return Err("enter only an IP address or a name, without a scheme, path or port");
        }
        Ok(())
    }
}

/// Addresses inside someone's own network.
pub fn internal(ip: &IpAddr) -> bool {
    let v4 = |a: Ipv4Addr| {
        let o = a.octets();
        a.is_private()
            || a.is_loopback()
            || a.is_link_local()
            || o[0] == 0
            || o[0] == 100 && o[1] & 0xc0 == 64
            || o[0] == 198 && o[1] & 0xfe == 18
    };
    match ip {
        IpAddr::V4(a) => v4(*a),
        IpAddr::V6(a) => {
            let s = a.segments();
            let inside = |i: usize| {
                let [w, x] = s[i].to_be_bytes();
                let [y, z] = s[i + 1].to_be_bytes();
                v4(Ipv4Addr::new(w, x, y, z))
            };
            a.is_loopback()
                || a.is_unspecified()
                || s[0] & 0xfe00 == 0xfc00
                // IPv4 inside IPv6: mapped, compatible, NAT64 and 6to4.
                || (s[..5] == [0; 5] && matches!(s[5], 0 | 0xffff) && inside(6))
                || (s[..6] == [0x64, 0xff9b, 0, 0, 0, 0] && inside(6))
                || (s[0] == 0x64 && s[1] == 0xff9b && s[2] == 1)
                || (s[0] == 0x2002 && inside(1))
        }
    }
}

/// The one address of a run.
async fn resolve(t: &Tool, f: Family, known: &[String]) -> Result<IpAddr, String> {
    let ip = trace::address(&t.target, f).await?;
    let host = |k: &String| {
        let k = k.split('@').next().unwrap_or(k);
        k.eq_ignore_ascii_case(&t.target) || k.parse() == Ok(ip)
    };
    if internal(&ip) && !known.iter().any(host) {
        return Err(
            "this address is inside a private network; only a running monitor of this source approves it"
                .into(),
        );
    }
    Ok(ip)
}

// ------------------------------------------------------------------ limits

/// Starts of the last minute: who asked, when.
static STARTS: Mutex<Vec<(Vec<u8>, Instant)>> = Mutex::new(Vec::new());
const PER_USER: usize = 10;
const PER_SERVER: usize = 20;

/// Count a start; `false` when there were too many in the last minute.
pub fn admit(who: &[u8]) -> bool {
    let mut l = STARTS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let now = Instant::now();
    l.retain(|s| now.duration_since(s.1) < Duration::from_secs(60));
    if l.len() >= PER_SERVER || l.iter().filter(|s| s.0 == who).count() >= PER_USER {
        return false;
    }
    l.push((who.to_vec(), now));
    true
}

// ------------------------------------------------------------------- running

/// At most two runs beside the monitors.
static TURN: LazyLock<tokio::sync::Semaphore> = LazyLock::new(|| tokio::sync::Semaphore::new(2));

async fn measure(t: &Tool, known: &[String]) -> Report {
    if let Err(e) = t.validate() {
        return refused(e);
    }
    let f = t.family;
    let ip = match resolve(t, f.unwrap_or(Family::V4), known).await {
        Err(e4) if f.is_none() => resolve(t, Family::V6, known).await.map_err(|_| e4),
        r => r,
    };
    match (ip, t.tool) {
        (Err(e), _) => refused(e),
        (Ok(ip), Name::Mtu) => report::mtu(ip).await,
        (Ok(ip), Name::Route) => report::route(ip, ROUNDS).await,
    }
}

/// Run one tool here. `known`: hosts of the monitors of this source.
pub async fn run(id: i64, t: Tool, known: Vec<String>) -> TaskResult {
    let work = async {
        let _turn = TURN.acquire().await;
        measure(&t, &known).await
    };
    TaskResult {
        id,
        report: tokio::time::timeout(LIMIT, work)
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

// ------------------------------------------------------------------- store

/// What a node is asked to do.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Task {
    pub id: i64,
    pub tool: Tool,
}

/// What a node sends back.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TaskResult {
    pub id: i64,
    /// `Err`: why there is no report.
    pub report: Result<Report, String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct View {
    pub id: i64,
    pub subject: String,
    /// queued, running, done, failed
    pub state: String,
    pub report: Option<Report>,
    pub error: Option<String>,
    pub created_ms: i64,
    pub finished_ms: Option<i64>,
}

/// Waiting and running tests per source.
const MAX_OPEN: i64 = 5;
/// Finished tests kept, so that a closed page can still read its result.
const KEEP: i64 = 50;
/// Longest wait for a report before a test counts as lost.
const LOST_MS: i64 = 4 * 60_000;

/// Expire lost tests and drop old ones.
fn tidy(c: &Connection, now: i64) -> rusqlite::Result<()> {
    c.execute(
        "UPDATE route_watches SET last_error = 'the source sent no measurement in time' WHERE id IN
           (SELECT CAST(subject AS INTEGER) FROM diagnostics WHERE kind = 'watch' AND created_ms < ?1)",
        [now - LOST_MS],
    )?;
    c.execute(
        "DELETE FROM diagnostics WHERE kind = 'watch' AND created_ms < ?1",
        [now - LOST_MS],
    )?;
    c.execute(
        "UPDATE diagnostics SET state = 'failed', result = 'no report arrived in time', finished_ms = ?1
         WHERE state IN ('queued', 'running') AND created_ms < ?2",
        params![now, now - LOST_MS],
    )?;
    c.execute(
        "DELETE FROM diagnostics WHERE id <= (SELECT MAX(id) FROM diagnostics) - ?1",
        [KEEP],
    )?;
    Ok(())
}

pub fn get(c: &Connection, id: i64, now: UnixMillis) -> rusqlite::Result<Option<View>> {
    tidy(c, now.0)?;
    c.query_row(
        "SELECT id, subject, state, result, created_ms, finished_ms FROM diagnostics WHERE id = ?1 AND kind = 'tool'",
        [id],
        |r| {
            let state: String = r.get(2)?;
            let result: Option<String> = r.get(3)?;
            let done = state == "done";
            Ok(View {
                id: r.get(0)?,
                subject: r.get(1)?,
                report: result
                    .as_deref()
                    .filter(|_| done)
                    .and_then(|s| serde_json::from_str(s).ok()),
                error: result.filter(|_| !done),
                state,
                created_ms: r.get(4)?,
                finished_ms: r.get(5)?,
            })
        },
    )
    .optional()
}

/// Queue one run. `watch`: the route it observes; otherwise an operator's
/// request, which is written to the audit log.
pub fn create(
    c: &Connection,
    agent: Option<i64>,
    t: &Tool,
    watch: Option<i64>,
    now: UnixMillis,
) -> Result<i64, String> {
    let e = |e: rusqlite::Error| e.to_string();
    tidy(c, now.0).map_err(e)?;
    let p = serde_json::to_string(t).unwrap_or_default();
    let (kind, subject) = match watch {
        Some(w) => ("watch", w.to_string()),
        None => ("tool", t.subject()),
    };
    // Pressing the button twice does not measure twice.
    let same: Option<i64> = c
        .query_row(
            "SELECT id FROM diagnostics WHERE state IN ('queued', 'running') AND kind = ?1 AND subject = ?2
               AND params = ?3 AND agent_id IS ?4",
            params![kind, subject, p, agent],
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
            [agent],
            |r| r.get(0),
        )
        .map_err(e)?;
    if open >= MAX_OPEN {
        return Err("several tests are running already; let them finish first".into());
    }
    c.execute(
        "INSERT INTO diagnostics(agent_id, kind, subject, state, params, created_ms) VALUES (?1, ?2, ?3, 'queued', ?4, ?5)",
        params![agent, kind, subject, p, now.0],
    )
    .map_err(e)?;
    let id = c.last_insert_rowid();
    if watch.is_none() {
        c.execute(
            "INSERT INTO audit(at_ms, actor, action, subject, outcome) VALUES (?1, 'web', 'tool.run', ?2, 'ok')",
            params![now.0, subject],
        )
        .map_err(e)?;
    }
    Ok(id)
}

/// Stop an open run. A node stops with its next report.
pub fn cancel(c: &Connection, id: i64, now: UnixMillis) -> rusqlite::Result<bool> {
    let n = c.execute(
        "UPDATE diagnostics SET state = 'failed', result = 'stopped by you', finished_ms = ?2
         WHERE id = ?1 AND kind = 'tool' AND state IN ('queued', 'running')",
        params![id, now.0],
    )?;
    if n > 0
        && let Some(t) = running().remove(&id)
    {
        t.cancel();
    }
    Ok(n > 0)
}

/// Store a result, once, for an open run of this source.
pub fn finish(
    c: &Connection,
    agent: Option<i64>,
    r: TaskResult,
    now: UnixMillis,
) -> rusqlite::Result<bool> {
    let row: Option<(String, String)> = c
        .query_row(
            "SELECT kind, subject FROM diagnostics
             WHERE id = ?1 AND agent_id IS ?2 AND state IN ('queued', 'running')",
            params![r.id, agent],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    let Some((kind, subject)) = row else {
        return Ok(false);
    };
    let report = match r.report {
        Ok(x) if agent.is_some() => Ok(bounded(x)),
        Ok(x) => Ok(x),
        Err(m) => Err(m.chars().filter(|c| !c.is_control()).take(300).collect()),
    };
    if kind == "watch" {
        c.execute("DELETE FROM diagnostics WHERE id = ?1", [r.id])?;
        routes::observe(c, subject.parse().unwrap_or(0), report, now.0)?;
        return Ok(true);
    }
    let (state, text) = match report {
        Ok(x) => ("done", serde_json::to_string(&x).unwrap_or_default()),
        Err(m) => ("failed", m),
    };
    c.execute(
        "UPDATE diagnostics SET state = ?2, result = ?3, finished_ms = ?4 WHERE id = ?1",
        params![r.id, state, text, now.0],
    )?;
    Ok(true)
}

/// Open runs of a node; it starts the ones it does not know yet.
pub fn open_tasks(c: &Connection, agent: i64, now: UnixMillis) -> rusqlite::Result<Vec<Task>> {
    tidy(c, now.0)?;
    c.execute(
        "UPDATE diagnostics SET state = 'running' WHERE agent_id = ?1 AND state = 'queued'",
        [agent],
    )?;
    let l: Vec<(i64, String)> = c
        .prepare_cached(
            "SELECT id, params FROM diagnostics WHERE agent_id = ?1 AND state = 'running' ORDER BY id",
        )?
        .query_map([agent], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<Result<_, _>>()?;
    Ok(l.into_iter()
        .filter_map(|(id, p)| {
            Some(Task {
                id,
                tool: serde_json::from_str(&p).ok()?,
            })
        })
        .collect())
}

/// Hosts that the monitors of a source already use.
pub fn known_hosts(c: &Connection, agent: Option<i64>) -> rusqlite::Result<Vec<String>> {
    c.prepare_cached("SELECT host FROM targets WHERE enabled = 1 AND agent_id IS ?1")?
        .query_map([agent], |r| r.get(0))?
        .collect()
}

#[cfg(test)]
mod tests;
