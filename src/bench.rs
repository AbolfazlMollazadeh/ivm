//! Quality benchmark of a VPN configuration: set-up time, throughput in both
//! directions, latency while data flows, breaks, and how often a connection
//! succeeds.
//!
//! It runs only when the operator starts it or switches a schedule on, one at
//! a time, within the agreed traffic, and always on this server: credentials
//! of configurations are never given to nodes. Results are stored next to
//! the diagnoses, as reports.

use crate::diagnose::{self, Report, TaskResult, Verdict};
use crate::domain::UnixMillis;
use crate::probes::percentile;
use crate::proxytest::load::{Load, Measured, Way};
use crate::proxytest::{Destination, Env, Outcome, TestResult};
use crate::secrets::MasterKey;
use crate::storage::Db;
use crate::subs::parse::ProxyConfig;
use rusqlite::{Connection, params};
use serde::{Deserialize, Serialize};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// Kind under which results are stored. Not a `diagnose::Kind`, so a node
/// can never be asked for one.
pub const KIND: &str = "config";
/// Connections made besides the transfer, for the success rate.
const TRIES: usize = 4;
/// Longest time of one direction.
const TIME: Duration = Duration::from_secs(10);
pub const MAX_MB: u32 = 200;
const SETTING: &str = "config_benchmarks";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Params {
    pub config: String,
    #[serde(default)]
    pub download: Option<String>,
    #[serde(default)]
    pub upload: Option<String>,
    /// Most traffic, both directions together, in megabytes.
    pub max_mb: u32,
}

impl Params {
    /// The endpoints on the one destination both directions use.
    fn endpoints(&self) -> Result<(Destination, Option<String>, Option<String>), String> {
        let parse = |u: &Option<String>| {
            u.as_deref()
                .map(|u| {
                    diagnose::run::load_url(u).map(|(host, port, path)| Destination {
                        host,
                        port,
                        path,
                        expect_status: 200,
                        marker: None,
                        echo_nonce: false,
                    })
                })
                .transpose()
        };
        let (d, u) = (parse(&self.download)?, parse(&self.upload)?);
        if let (Some(a), Some(b)) = (&d, &u)
            && (&a.host, a.port) != (&b.host, b.port)
        {
            return Err("download and upload must use the same server".into());
        }
        let (dp, up) = (
            d.as_ref().map(|x| x.path.clone()),
            u.as_ref().map(|x| x.path.clone()),
        );
        let dest = d.or(u).ok_or("enter a download or an upload address")?;
        Ok((dest, dp, up))
    }

    pub fn validate(&self) -> Result<(), String> {
        if self.config.len() != 16 || !self.config.chars().all(|c| c.is_ascii_hexdigit()) {
            return Err("this configuration does not exist".into());
        }
        if !(1..=MAX_MB).contains(&self.max_mb) {
            return Err(format!(
                "agree to a traffic limit between 1 and {MAX_MB} MB"
            ));
        }
        self.endpoints().map(|_| ())
    }
}

/// Repeated benchmarks. Off until the operator switches it on.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Schedule {
    /// Each configuration with its own addresses and limit.
    pub items: Vec<Params>,
    pub every_h: u32,
    /// Most traffic of all scheduled runs in 24 hours, in megabytes.
    pub daily_mb: u32,
}

impl Schedule {
    pub fn validate(&self) -> Result<(), String> {
        if self.items.is_empty() {
            return Ok(());
        }
        if self.items.len() > 20 {
            return Err("at most 20 configurations can be scheduled".into());
        }
        if !(6..=168).contains(&self.every_h) {
            return Err("repeat every 6 to 168 hours".into());
        }
        if !(1..=5000).contains(&self.daily_mb) {
            return Err("the daily limit must be between 1 and 5000 MB".into());
        }
        for (i, p) in self.items.iter().enumerate() {
            p.validate()?;
            if p.max_mb > self.daily_mb {
                return Err("one run may not exceed the daily limit".into());
            }
            if self.items[..i].iter().any(|x| x.config == p.config) {
                return Err("a configuration is listed twice".into());
            }
        }
        Ok(())
    }
}

pub fn schedule(c: &Connection) -> rusqlite::Result<Schedule> {
    Ok(crate::settings::get(c, SETTING)?.unwrap_or_default())
}

pub fn set_schedule(c: &Connection, s: &Schedule) -> rusqlite::Result<()> {
    crate::settings::put(c, SETTING, s)
}

// ------------------------------------------------------------------ report

fn ms(v: Option<f64>) -> String {
    v.map_or("-".into(), |v| format!("{v:.0} ms"))
}

fn report(p: &Params, tries: &[TestResult], last: &TestResult, m: &Measured, moved: u64) -> Report {
    let all: Vec<&TestResult> = tries.iter().chain([last]).collect();
    let ok = |r: &&&TestResult| r.outcome == Outcome::Verified;
    // Tests that say nothing about the configuration do not count.
    let known = all.iter().filter(|r| r.outcome.is_known()).count();
    let good = all.iter().filter(ok).count();
    let med = |f: fn(&TestResult) -> Option<f64>| {
        let v: Vec<f64> = all.iter().filter(ok).filter_map(|r| f(r)).collect();
        percentile(&v, 50.0)
    };
    let mut r = Report {
        head: ["Direction", "Throughput", "Data", "Latency", "Steady"]
            .map(String::from)
            .to_vec(),
        ..Default::default()
    };
    let idle = percentile(&m.idle_ms, 50.0);
    r.rows.push(vec![
        "Idle".into(),
        "-".into(),
        "-".into(),
        ms(idle),
        "-".into(),
    ]);
    let (mut broken, mut worst) = (Vec::new(), None::<f64>);
    let mut line = |name: &str, w: &Option<Way>| {
        let Some(w) = w else { return };
        let loaded = percentile(&w.loaded_ms, 50.0);
        r.rows.push(vec![
            name.into(),
            w.mbps.map_or("-".into(), |v| format!("{v:.1} Mbps")),
            format!("{:.1} MB", w.bytes as f64 / 1e6),
            ms(loaded),
            w.steady_pct().map_or("-".into(), |v| format!("{v:.0}%")),
        ]);
        if let (Some(i), Some(l)) = (idle, loaded) {
            worst = Some(worst.unwrap_or(0.0).max(l - i));
        }
        if let Some(e) = &w.broken {
            broken.push(format!("{name}: {e}"));
        }
        if w.stall_s() >= 1.0 {
            broken.push(format!("{name}: no data for {:.1} s", w.stall_s()));
        }
    };
    line("Upload", &m.up);
    line("Download", &m.down);
    r.measured = vec![(
        "Connections that worked".into(),
        format!("{good} of {known}"),
    )];
    for (name, v) in [
        ("TCP or QUIC connection", med(|r| r.timings.connect_ms)),
        ("Protocol handshake", med(|r| r.timings.handshake_ms)),
        ("TLS to the destination through the tunnel", m.tls_ms),
        ("First answer through the tunnel", m.ttfb_ms),
    ] {
        match v {
            Some(v) => r.measured.push((name.into(), ms(Some(v)))),
            None if name.starts_with("TLS") || name.starts_with("First") => {}
            None => r
                .missing
                .push(format!("{name}: this engine does not report it separately")),
        }
    }
    r.measured.push((
        "Breaks and stalls".into(),
        if broken.is_empty() {
            "none".into()
        } else {
            broken.join("; ")
        },
    ));
    r.measured.push((
        "Traffic used by the transfers".into(),
        format!("{:.1} of at most {} MB", moved as f64 / 1e6, p.max_mb),
    ));
    let data = m.up.iter().chain(&m.down).any(|w| w.bytes > 0);
    if data && !m.parallel {
        r.missing.push(
            "Latency under load: this destination answers one request at a time (HTTP/1.1)".into(),
        );
    }
    let fails: Vec<&str> = all
        .iter()
        .filter(|r| r.outcome.is_known() && r.outcome != Outcome::Verified)
        .map(|r| r.reason.as_str())
        .collect();
    (r.verdict, r.summary) = if known == 0 {
        (
            Verdict::Unknown,
            format!("The configuration could not be tested: {}.", last.reason),
        )
    } else if good == 0 {
        (
            Verdict::Bad,
            format!("No connection worked: {}.", fails[fails.len() - 1]),
        )
    } else if good < known {
        (
            Verdict::Bad,
            format!(
                "{} of {known} connections failed: {}.",
                known - good,
                fails[fails.len() - 1]
            ),
        )
    } else if !data {
        (
            Verdict::Warning,
            "The configuration connects, but no data could be moved.".into(),
        )
    } else if !broken.is_empty() {
        (
            Verdict::Warning,
            "The configuration works, but a transfer broke or stalled.".into(),
        )
    } else {
        (
            Verdict::Good,
            "Every connection worked and no transfer broke.".into(),
        )
    };
    if let Some(d) = worst {
        r.notes.push(format!("Requests on the busy connection waited up to {d:.0} ms longer than on the idle one. They share its queues, also those inside IVM and the test server, so this alone does not prove a full link."));
    }
    r.notes.push("Throughput is what this server reached through the tunnel at this moment. The test destination, both servers and other traffic limit it, so it is no statement about the maximum.".into());
    r.notes.push(
        "Users connect from other networks; their path to the VPN server can be better or worse."
            .into(),
    );
    r
}

/// Bytes of content that stay within the agreed traffic with the overhead of
/// TLS, HTTP and data already on its way when the transfer stops.
fn budget(mb: u32) -> u64 {
    u64::from(mb) * 940_000
}

/// Measure one configuration.
pub async fn run(
    p: &Params,
    cfg: &ProxyConfig,
    probe: Option<&Destination>,
    env: &Env,
) -> Result<Report, String> {
    let (dest, down, up) = p.endpoints()?;
    crate::proxytest::supported(cfg, env)?;
    let mut tries = Vec::new();
    if let Some(d) = probe {
        for _ in 0..TRIES {
            let r = crate::proxytest::run(cfg, d, env).await;
            tries.push(crate::proxytest::guard_shared_destination(r, d, env).await);
            tokio::time::sleep(Duration::from_millis(300)).await;
        }
    }
    let load = Load::new(down, up, budget(p.max_mb), TIME);
    let env = Env {
        load: Some(load.clone()),
        deadline: TIME * 2 + Duration::from_secs(20),
        ..env.clone()
    };
    let last = crate::proxytest::run(cfg, &dest, &env).await;
    Ok(report(p, &tries, &last, &load.measured(), load.moved()))
}

// ------------------------------------------------------------------- store

pub fn list(c: &Connection, config: &str) -> rusqlite::Result<Vec<diagnose::View>> {
    diagnose::list_kind(
        c,
        UnixMillis::now(),
        "kind = 'config' AND json_extract(params, '$.config') = ?1",
        config,
    )
}

/// Megabytes scheduled runs were allowed to use in the last 24 hours.
fn used_mb(c: &Connection, now: i64) -> rusqlite::Result<i64> {
    c.query_row(
        "SELECT COALESCE(SUM(json_extract(params, '$.max_mb')), 0) FROM diagnostics WHERE kind = 'config' AND created_ms > ?1 AND created_ms <= ?2",
        params![now - 86_400_000, now],
        |r| r.get(0),
    )
}

/// The next scheduled run, if one is due and its traffic fits the day.
fn due(c: &Connection, now: i64) -> rusqlite::Result<Option<Params>> {
    let s = schedule(c)?;
    if s.items.is_empty() || s.validate().is_err() {
        return Ok(None);
    }
    let open: i64 = c.query_row(
        "SELECT COUNT(*) FROM diagnostics WHERE state IN ('queued', 'running') AND agent_id IS NULL",
        [],
        |r| r.get(0),
    )?;
    if open > 0 {
        return Ok(None);
    }
    let used = used_mb(c, now)?;
    let mut best: Option<(i64, &Params)> = None;
    for p in &s.items {
        let last: i64 = c.query_row(
            "SELECT COALESCE(MAX(created_ms), 0) FROM diagnostics WHERE kind = 'config' AND json_extract(params, '$.config') = ?1",
            [&p.config],
            |r| r.get(0),
        )?;
        let exists: bool = c.query_row(
            "SELECT EXISTS(SELECT 1 FROM sub_configs WHERE id = ?1 AND removed_ms IS NULL)",
            [&p.config],
            |r| r.get(0),
        )?;
        if exists
            && now - last >= i64::from(s.every_h) * 3_600_000
            && used + i64::from(p.max_mb) <= i64::from(s.daily_mb)
            && best.is_none_or(|b| last < b.0)
        {
            best = Some((last, p));
        }
    }
    Ok(best.map(|b| b.1.clone()))
}

fn lock(db: &Mutex<Db>) -> std::sync::MutexGuard<'_, Db> {
    db.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Record and start a run. Returns its id.
pub fn start(db: &Arc<Mutex<Db>>, key: &Arc<MasterKey>, p: Params) -> Result<i64, String> {
    p.validate()?;
    let g = lock(db);
    let c = g.connection();
    let row = crate::subs::configs(c, None, false)
        .map_err(|e| e.to_string())?
        .into_iter()
        .find(|r| r.id == p.config)
        .ok_or("this configuration does not exist")?;
    let cfg = crate::subs::config_material(&g, key, &row)
        .ok_or("the stored configuration cannot be opened")?;
    let env = crate::subs::env_from(c);
    crate::proxytest::supported(&cfg, &env)?;
    let probe = crate::subs::effective_destination(c)
        .ok()
        .and_then(|d| d.0.destination().ok());
    let text = serde_json::to_string(&p).unwrap_or_default();
    let id = diagnose::insert(c, None, None, KIND, &row.label, &text, UnixMillis::now())?;
    drop(g);
    let db = db.clone();
    diagnose::spawn(
        id,
        async move { run(&p, &cfg, probe.as_ref(), &env).await },
        move |r: TaskResult| {
            let _ = diagnose::finish(lock(&db).connection(), None, r, UnixMillis::now());
        },
    );
    Ok(id)
}

/// Looks for due scheduled benchmarks.
pub fn job(db: Arc<Mutex<Db>>, key: Arc<MasterKey>) -> crate::runtime::JobFn {
    Arc::new(move |_| {
        let (db, key) = (db.clone(), key.clone());
        Box::pin(async move {
            let err = |e: String| crate::runtime::JobError(e);
            let d = db.clone();
            let next = tokio::task::spawn_blocking(move || {
                due(lock(&d).connection(), UnixMillis::now().0)
            })
            .await
            .map_err(|e| err(e.to_string()))?
            .map_err(|e| err(e.to_string()))?;
            let Some(p) = next else { return Ok(()) };
            let config = p.config.clone();
            let (d, k) = (db.clone(), key.clone());
            let rt = tokio::runtime::Handle::current();
            let r = tokio::task::spawn_blocking(move || {
                let _in = rt.enter();
                start(&d, &k, p)
            })
            .await
            .map_err(|e| err(e.to_string()))?;
            if let Err(m) = r {
                // Recorded as a failed run, so it is not tried again before
                // its next turn.
                tracing::info!(config, reason = m, "scheduled benchmark did not start");
                let g = lock(&db);
                let now = UnixMillis::now();
                let text = serde_json::json!({ "config": config, "max_mb": 0 }).to_string();
                if let Ok(id) = diagnose::insert(g.connection(), None, None, KIND, "", &text, now) {
                    let _ = diagnose::finish(
                        g.connection(),
                        None,
                        TaskResult { id, report: Err(m) },
                        now,
                    );
                }
            }
            Ok(())
        })
    })
}

#[cfg(test)]
mod tests;
