//! Diagnostics on demand: route trace, packet size, DNS, server name,
//! IPv4 against IPv6, and latency under load.
//!
//! An operator starts each one; none runs by itself. It runs on this server
//! or on a node. A node only knows this fixed list and checks every value
//! again itself, so the Mother cannot make it run anything else.

pub mod run;

use crate::domain::UnixMillis;
use crate::probes::Family;
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex};
use tokio_util::sync::CancellationToken;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    /// Loss and delay of every router on the way.
    Route,
    /// Largest packet the path carries.
    Mtu,
    /// The same name at several resolvers.
    Dns,
    /// The same address with different TLS server names.
    ServerName,
    /// The same destination over IPv4 and IPv6.
    Families,
    /// Throughput, and what it does to latency. Causes traffic.
    Load,
}

impl Kind {
    pub const ALL: [Kind; 6] = [
        Kind::Route,
        Kind::Mtu,
        Kind::Dns,
        Kind::ServerName,
        Kind::Families,
        Kind::Load,
    ];
    pub fn as_str(self) -> &'static str {
        match self {
            Kind::Route => "route",
            Kind::Mtu => "mtu",
            Kind::Dns => "dns",
            Kind::ServerName => "server_name",
            Kind::Families => "families",
            Kind::Load => "load",
        }
    }
    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|k| k.as_str() == s)
    }
}

/// Largest traffic of one load test, both directions together.
pub const MAX_LOAD_MB: u32 = 200;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Params {
    pub host: String,
    #[serde(default)]
    pub port: Option<u16>,
    #[serde(default = "v4")]
    pub family: String,
    /// Packets per hop of a route trace.
    #[serde(default)]
    pub rounds: Option<u32>,
    /// Load test: where to download from and upload to.
    #[serde(default)]
    pub download: Option<String>,
    #[serde(default)]
    pub upload: Option<String>,
    /// Traffic the operator agreed to, in megabytes.
    #[serde(default)]
    pub max_mb: Option<u32>,
}

fn v4() -> String {
    "v4".into()
}

impl Params {
    pub fn family(&self) -> Family {
        if self.family == "v6" {
            Family::V6
        } else {
            Family::V4
        }
    }

    /// The same check on the Mother and, again, on the node.
    pub fn validate(&self, kind: Kind) -> Result<(), &'static str> {
        if !crate::targets::host_ok(&self.host)
            || self.host.contains('@')
            || self.host.starts_with('-')
        {
            return Err("enter a host name or an IP address");
        }
        if !matches!(self.family.as_str(), "v4" | "v6") {
            return Err("the address family must be v4 or v6");
        }
        if let Ok(ip) = self.host.parse::<std::net::IpAddr>() {
            if crate::probes::forbidden(&ip) {
                return Err("this address is never measured");
            }
            if matches!(kind, Kind::Dns | Kind::ServerName | Kind::Families) {
                return Err("this diagnosis needs a host name, not an address");
            }
        }
        if self.port == Some(0) {
            return Err("the port must be between 1 and 65535");
        }
        if self.rounds.is_some_and(|r| !(1..=30).contains(&r)) {
            return Err("rounds must be between 1 and 30");
        }
        if kind == Kind::Load {
            if self.download.is_none() && self.upload.is_none() {
                return Err("enter a download or an upload address");
            }
            for u in [&self.download, &self.upload].into_iter().flatten() {
                run::load_url(u)?;
            }
            if !self.max_mb.is_some_and(|m| (1..=MAX_LOAD_MB).contains(&m)) {
                return Err("agree to a traffic limit between 1 and 200 MB");
            }
        } else if self.download.is_some() || self.upload.is_some() || self.max_mb.is_some() {
            return Err("only a load test takes addresses and a traffic limit");
        }
        Ok(())
    }
}

/// A task as a node receives it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Task {
    pub id: i64,
    pub kind: Kind,
    pub params: Params,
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

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Report {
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

impl Report {
    /// A report received from a node is shown as text and kept small.
    fn bounded(mut self) -> Self {
        fn t(s: &mut String, max: usize) {
            *s = crate::redact::redact(s)
                .chars()
                .filter(|c| !c.is_control())
                .take(max)
                .collect();
        }
        t(&mut self.summary, 400);
        for v in [&mut self.measured, &mut self.estimated] {
            v.truncate(30);
            for (a, b) in v {
                t(a, 80);
                t(b, 200);
            }
        }
        self.head.truncate(10);
        self.head.iter_mut().for_each(|x| t(x, 60));
        self.rows.truncate(40);
        for r in &mut self.rows {
            r.truncate(10);
            r.iter_mut().for_each(|x| t(x, 200));
        }
        for v in [&mut self.notes, &mut self.missing] {
            v.truncate(12);
            v.iter_mut().for_each(|x| t(x, 400));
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

// ------------------------------------------------------------------- store

#[derive(Debug, Clone, Serialize)]
pub struct View {
    pub id: i64,
    pub agent_id: Option<i64>,
    pub target_id: Option<i64>,
    pub kind: String,
    pub subject: String,
    pub state: String,
    pub params: serde_json::Value,
    pub report: Option<Report>,
    pub error: Option<String>,
    pub created_ms: i64,
    pub finished_ms: Option<i64>,
}

/// Waiting and running tasks per source.
const MAX_OPEN: i64 = 5;
/// Diagnoses kept, and as many benchmarks of configurations.
const KEEP: i64 = 300;
/// Longest wait for a report before a task counts as lost.
const LOST_MS: i64 = 6 * 60_000;

const COLS: &str =
    "id, agent_id, target_id, kind, subject, state, params, result, created_ms, finished_ms";

fn view(r: &rusqlite::Row<'_>) -> rusqlite::Result<View> {
    let state: String = r.get(5)?;
    let result: Option<String> = r.get(7)?;
    let done = state == "done";
    Ok(View {
        id: r.get(0)?,
        agent_id: r.get(1)?,
        target_id: r.get(2)?,
        kind: r.get(3)?,
        subject: r.get(4)?,
        params: serde_json::from_str(&r.get::<_, String>(6)?).unwrap_or_default(),
        report: result
            .as_deref()
            .filter(|_| done)
            .and_then(|s| serde_json::from_str(s).ok()),
        error: result.filter(|_| !done),
        state,
        created_ms: r.get(8)?,
        finished_ms: r.get(9)?,
    })
}

/// Expire lost tasks and drop old ones.
fn tidy(c: &Connection, now: i64) -> rusqlite::Result<()> {
    c.execute(
        "UPDATE diagnostics SET state = 'failed', result = 'no report arrived in time', finished_ms = ?1
         WHERE state IN ('queued', 'running') AND created_ms < ?2",
        params![now, now - LOST_MS],
    )?;
    c.execute(
        "DELETE FROM diagnostics WHERE id IN (SELECT id FROM
           (SELECT id, ROW_NUMBER() OVER (PARTITION BY kind = 'config' ORDER BY id DESC) AS n FROM diagnostics)
         WHERE n > ?1)",
        [KEEP],
    )?;
    Ok(())
}

/// Diagnoses; benchmarks of configurations are listed with those.
pub fn list(c: &Connection, now: UnixMillis) -> rusqlite::Result<Vec<View>> {
    list_kind(c, now, "kind <> ?1", crate::bench::KIND)
}

pub(crate) fn list_kind(
    c: &Connection,
    now: UnixMillis,
    filter: &'static str,
    arg: &str,
) -> rusqlite::Result<Vec<View>> {
    tidy(c, now.0)?;
    c.prepare(&format!(
        "SELECT {COLS} FROM diagnostics WHERE {filter} ORDER BY id DESC LIMIT 100"
    ))?
    .query_map([arg], view)?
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

/// Record a task. The caller has validated it.
pub fn create(
    c: &Connection,
    agent: Option<i64>,
    target: Option<i64>,
    kind: Kind,
    p: &Params,
    now: UnixMillis,
) -> Result<i64, String> {
    let text = serde_json::to_string(p).unwrap_or_default();
    insert(c, agent, target, kind.as_str(), &p.host, &text, now)
}

pub(crate) fn insert(
    c: &Connection,
    agent: Option<i64>,
    target: Option<i64>,
    kind: &str,
    subject: &str,
    p: &str,
    now: UnixMillis,
) -> Result<i64, String> {
    let e = |e: rusqlite::Error| e.to_string();
    tidy(c, now.0).map_err(e)?;
    let open: i64 = c
        .query_row(
            "SELECT COUNT(*) FROM diagnostics WHERE state IN ('queued', 'running') AND agent_id IS ?1",
            [agent],
            |r| r.get(0),
        )
        .map_err(e)?;
    if open >= MAX_OPEN {
        return Err("too many diagnoses are waiting for this source; let them finish first".into());
    }
    c.execute(
        "INSERT INTO diagnostics(agent_id, target_id, kind, subject, state, params, created_ms) VALUES (?1, ?2, ?3, ?4, 'queued', ?5, ?6)",
        params![agent, target, kind, subject, p, now.0],
    )
    .map_err(e)?;
    Ok(c.last_insert_rowid())
}

/// Compare a finished route with the previous one from the same source to the
/// same destination. Only hops that answered both times count: a silent
/// router says nothing about the path.
fn compare_route(
    c: &Connection,
    agent: Option<i64>,
    id: i64,
    new: &mut Report,
) -> rusqlite::Result<()> {
    let dest = |r: &Report| {
        let d = r.measured.iter().find(|m| m.0 == "Destination");
        d.map(|m| m.1.clone()).unwrap_or_default()
    };
    let to = dest(new);
    let old = c
        .prepare_cached(
            "SELECT o.finished_ms, o.result FROM diagnostics o JOIN diagnostics n ON n.id = ?1
             WHERE n.kind = 'route' AND o.kind = 'route' AND o.state = 'done' AND o.id < n.id
               AND o.agent_id IS ?2 AND o.subject = n.subject ORDER BY o.id DESC LIMIT 10",
        )?
        .query_map(params![id, agent], |r| {
            Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?))
        })?
        .collect::<Result<Vec<_>, _>>()?
        .into_iter()
        .filter_map(|(t, s)| Some((t, serde_json::from_str::<Report>(&s).ok()?)))
        .find(|(_, r)| dest(r).contains(':') == to.contains(':') && !dest(r).is_empty());
    let Some((at, old)) = old else {
        return Ok(());
    };
    let hops = |r: &Report| -> HashMap<String, String> {
        r.rows
            .iter()
            .filter(|x| x.len() > 1 && x[1].contains(['.', ':']))
            .map(|x| (x[0].clone(), x[1].clone()))
            .collect()
    };
    let (a, b) = (hops(&old), hops(new));
    let mut both = 0;
    let mut diff: Vec<(u32, String)> = Vec::new();
    for (ttl, now) in &b {
        let Some(was) = a.get(ttl) else { continue };
        both += 1;
        if !now.split(", ").any(|x| was.split(", ").any(|y| x == y)) {
            let n = ttl.parse().unwrap_or(0);
            diff.push((n, format!("hop {ttl} was {was}, now {now}")));
        }
    }
    diff.sort_unstable();
    let when = i64::max(0, (UnixMillis::now().0 - at) / 60_000);
    let ago = match when {
        0..=1 => "a minute ago".to_string(),
        2..=119 => format!("{when} minutes ago"),
        120..=2879 => format!("{} hours ago", when / 60),
        _ => format!("{} days ago", when / 1440),
    };
    let moved = dest(&old) != to;
    let text = if both == 0 {
        "no hop answered both times".to_string()
    } else if diff.is_empty() && !moved {
        format!("same path as {ago} ({both} hops compared)")
    } else if diff.is_empty() {
        format!("same path as {ago}, other destination address")
    } else {
        format!("{} of {both} hops differ from {ago}", diff.len())
    };
    new.measured
        .push(("Compared with the last route".into(), text));
    if !diff.is_empty() {
        let list: Vec<_> = diff.iter().take(4).map(|d| d.1.clone()).collect();
        new.notes.push(format!(
            "The path changed: {}. Routes change in normal operation and packets can take several paths at once; it matters only if loss or latency changed with it.",
            list.join("; ")
        ));
    }
    Ok(())
}

/// Store a result, once, for a task of this source that is still open.
pub fn finish(
    c: &Connection,
    agent: Option<i64>,
    r: TaskResult,
    now: UnixMillis,
) -> rusqlite::Result<bool> {
    let (state, text) = match r.report {
        Ok(x) => {
            let mut x = x.bounded();
            compare_route(c, agent, r.id, &mut x)?;
            ("done", serde_json::to_string(&x).unwrap_or_default())
        }
        Err(m) => (
            "failed",
            m.chars().filter(|c| !c.is_control()).take(300).collect(),
        ),
    };
    Ok(c.execute(
        "UPDATE diagnostics SET state = ?3, result = ?4, finished_ms = ?5 WHERE id = ?1 AND agent_id IS ?2 AND state IN ('queued', 'running')",
        params![r.id, agent, state, text, now.0],
    )? == 1)
}

pub fn cancel(c: &Connection, id: i64, now: UnixMillis) -> rusqlite::Result<bool> {
    let n = c.execute(
        "UPDATE diagnostics SET state = 'cancelled', finished_ms = ?2 WHERE id = ?1 AND state IN ('queued', 'running')",
        params![id, now.0],
    )?;
    if let Some(t) = running().get(&id) {
        t.cancel();
    }
    Ok(n == 1)
}

pub fn delete(c: &Connection, id: i64) -> rusqlite::Result<bool> {
    Ok(c.execute(
        "DELETE FROM diagnostics WHERE id = ?1 AND state NOT IN ('queued', 'running')",
        [id],
    )? == 1)
}

/// Open tasks of a node. It starts new ones and stops those that vanished.
pub fn open_tasks(c: &Connection, agent: i64, now: UnixMillis) -> rusqlite::Result<Vec<Task>> {
    tidy(c, now.0)?;
    c.execute(
        "UPDATE diagnostics SET state = 'running' WHERE agent_id = ?1 AND state = 'queued'",
        [agent],
    )?;
    let v = c
        .prepare_cached(
            "SELECT id, kind, params FROM diagnostics WHERE agent_id = ?1 AND state = 'running' ORDER BY id",
        )?
        .query_map([agent], |r| {
            Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(v.into_iter()
        .filter_map(|(id, k, p)| {
            Some(Task {
                id,
                kind: Kind::parse(&k)?,
                params: serde_json::from_str(&p).ok()?,
            })
        })
        .collect())
}

// ----------------------------------------------------------- on this server

static RUNNING: LazyLock<Mutex<HashMap<i64, CancellationToken>>> = LazyLock::new(Mutex::default);

fn running() -> std::sync::MutexGuard<'static, HashMap<i64, CancellationToken>> {
    RUNNING
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// One at a time, so that tests do not disturb each other.
static TURN: LazyLock<Arc<tokio::sync::Semaphore>> =
    LazyLock::new(|| Arc::new(tokio::sync::Semaphore::new(1)));

/// Run a task until it ends or is cancelled, with a fixed limit.
pub async fn perform(t: Task, stop: CancellationToken) -> TaskResult {
    limited(
        t.id,
        async move {
            t.params.validate(t.kind)?;
            run::run(&t).await
        },
        stop,
    )
    .await
}

async fn limited(
    id: i64,
    work: impl Future<Output = Result<Report, String>>,
    stop: CancellationToken,
) -> TaskResult {
    let report = tokio::select! {
        () = stop.cancelled() => Err("cancelled".into()),
        r = async {
            let _turn = TURN.acquire().await;
            tokio::time::timeout(std::time::Duration::from_secs(150), work).await
        } => r.unwrap_or_else(|_| Err("the diagnosis took too long".into())),
    };
    TaskResult { id, report }
}

/// Start a task on this server; `store` receives its result.
pub fn start<F>(t: Task, store: F)
where
    F: FnOnce(TaskResult) + Send + 'static,
{
    let id = t.id;
    let work = async move {
        t.params.validate(t.kind)?;
        run::run(&t).await
    };
    spawn(id, work, store);
}

pub(crate) fn spawn<W, F>(id: i64, work: W, store: F)
where
    W: Future<Output = Result<Report, String>> + Send + 'static,
    F: FnOnce(TaskResult) + Send + 'static,
{
    let stop = CancellationToken::new();
    running().insert(id, stop.clone());
    tokio::spawn(async move {
        let r = limited(id, work, stop).await;
        let _ = tokio::task::spawn_blocking(move || store(r)).await;
        running().remove(&id);
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::{Db, OpenMode};

    fn p(host: &str) -> Params {
        serde_json::from_value(serde_json::json!({ "host": host })).unwrap()
    }

    #[test]
    fn tasks_belong_to_one_source_and_end_once() {
        let d = tempfile::tempdir().unwrap();
        let db = Db::open(&d.path().join("d.db"), OpenMode::ReadWriteMigrate).unwrap();
        let c = db.connection();
        c.execute_batch("INSERT INTO agents(id, name, token_hash, created_ms) VALUES (1,'a',x'01',1),(2,'b',x'02',1);").unwrap();
        let now = UnixMillis(1_000_000);
        let id = create(c, Some(1), None, Kind::Route, &p("example.com"), now).unwrap();
        assert!(open_tasks(c, 2, now).unwrap().is_empty());
        let t = open_tasks(c, 1, now).unwrap();
        assert_eq!((t.len(), t[0].id, t[0].kind), (1, id, Kind::Route));
        let r = |id| TaskResult {
            id,
            report: Ok(Report {
                summary: "x ".repeat(5000),
                rows: vec![vec!["\u{1b}[31m".into(); 99]; 99],
                ..Default::default()
            }),
        };
        assert!(
            !finish(c, Some(2), r(id), now).unwrap(),
            "another node's task"
        );
        assert!(finish(c, Some(1), r(id), now).unwrap());
        assert!(!finish(c, Some(1), r(id), now).unwrap(), "only once");
        let v = get(c, id).unwrap().unwrap();
        let rep = v.report.unwrap();
        assert_eq!(
            (
                v.state.as_str(),
                rep.summary.len(),
                rep.rows.len(),
                rep.rows[0].len()
            ),
            ("done", 400, 40, 10)
        );
        assert!(!rep.rows[0][0].contains('\u{1b}'));
        // Cancelled tasks disappear from the node's list; lost ones fail.
        let a = create(c, Some(1), None, Kind::Mtu, &p("example.com"), now).unwrap();
        assert!(cancel(c, a, now).unwrap());
        assert!(open_tasks(c, 1, now).unwrap().is_empty());
        for _ in 0..MAX_OPEN {
            create(c, Some(1), None, Kind::Mtu, &p("example.com"), now).unwrap();
        }
        assert!(create(c, Some(1), None, Kind::Mtu, &p("example.com"), now).is_err());
        assert!(create(c, None, None, Kind::Mtu, &p("example.com"), now).is_ok());
        let later = UnixMillis(now.0 + LOST_MS + 1);
        assert!(
            list(c, later)
                .unwrap()
                .iter()
                .all(|v| v.finished_ms.is_some())
        );
    }

    #[test]
    fn a_route_is_compared_with_the_last_one_from_the_same_source() {
        let d = tempfile::tempdir().unwrap();
        let db = Db::open(&d.path().join("d.db"), OpenMode::ReadWriteMigrate).unwrap();
        let c = db.connection();
        c.execute_batch("INSERT INTO agents(id, name, token_hash, created_ms) VALUES (1,'a',x'01',1),(2,'b',x'02',1);").unwrap();
        let run = |agent, hops: &[&str]| {
            let now = UnixMillis::now();
            let id = create(c, Some(agent), None, Kind::Route, &p("example.com"), now).unwrap();
            let report = Report {
                measured: vec![("Destination".into(), "192.0.2.9".into())],
                rows: hops
                    .iter()
                    .enumerate()
                    .map(|(i, h)| vec![(i + 1).to_string(), (*h).to_string()])
                    .collect(),
                ..Default::default()
            };
            let r = TaskResult {
                id,
                report: Ok(report),
            };
            assert!(finish(c, Some(agent), r, now).unwrap());
            let r = get(c, id).unwrap().unwrap().report.unwrap();
            (r.measured.get(1).map(|m| m.1.clone()), r.notes)
        };
        let first = ["10.0.0.1", "198.51.100.1, 198.51.100.2", "192.0.2.9"];
        assert_eq!(run(1, &first), (None, vec![]), "nothing to compare with");
        // A silent hop and one of several shared routers are no change.
        let (t, notes) = run(1, &["no answer", "198.51.100.2", "192.0.2.9"]);
        assert_eq!(t.unwrap(), "same path as a minute ago (2 hops compared)");
        assert!(notes.is_empty());
        let (t, notes) = run(1, &["10.0.0.1", "203.0.113.7", "192.0.2.9"]);
        assert_eq!(t.unwrap(), "1 of 2 hops differ from a minute ago");
        assert!(notes[0].contains("hop 2 was 198.51.100.2, now 203.0.113.7"));
        // Another server takes another path by nature.
        assert_eq!(run(2, &["10.9.9.9", "192.0.2.9"]).0, None);
    }

    #[test]
    fn parameters_are_checked() {
        assert!(p("example.com").validate(Kind::Route).is_ok());
        for bad in ["", "169.254.169.254", "a b", "-x", "http://x/"] {
            assert!(p(bad).validate(Kind::Route).is_err(), "{bad}");
        }
        assert!(p("192.0.2.1").validate(Kind::Dns).is_err());
        let mut l = p("example.com");
        l.download = Some("https://example.com/file".into());
        assert!(l.validate(Kind::Load).is_err(), "no agreed limit");
        assert!(l.validate(Kind::Route).is_err());
        l.max_mb = Some(25);
        assert!(l.validate(Kind::Load).is_ok());
        l.max_mb = Some(5000);
        assert!(l.validate(Kind::Load).is_err());
        for u in [
            "http://example.com/",
            "https://user:pw@example.com/",
            "https://169.254.169.254/",
            "file:///etc/passwd",
        ] {
            l.max_mb = Some(5);
            l.download = Some(u.into());
            assert!(l.validate(Kind::Load).is_err(), "{u}");
        }
    }
}
