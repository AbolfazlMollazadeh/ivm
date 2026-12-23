//! Engine jobs for host metrics, history maintenance and target checks.

use crate::config::Config;
use crate::domain::UnixMillis;
use crate::history::{self, SeriesCache};
use crate::linux::host::HostCollector;
use crate::linux::uptime;
use crate::runtime::{JobCtx, JobError, JobFn};
use crate::storage::Db;
use crate::targets;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use tokio_util::sync::CancellationToken;

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

pub fn host_metrics_job(cfg: &Config, db: Arc<Mutex<Db>>) -> JobFn {
    let proc_root = cfg.paths.proc_root.clone();
    let sys_root = if proc_root == std::path::Path::new("/proc") {
        std::path::PathBuf::from("/sys")
    } else {
        proc_root.join("../sys")
    };
    let state = Arc::new(Mutex::new((
        HostCollector::new(&proc_root, &sys_root),
        SeriesCache::default(),
    )));
    Arc::new(move |ctx: JobCtx| {
        let state = state.clone();
        let db = db.clone();
        let proc_root = proc_root.clone();
        Box::pin(async move {
            // On its own: a silent gateway takes a few seconds.
            let root = proc_root.clone();
            tokio::spawn(async move { crate::linux::gateway::refresh(&root).await });
            let r = tokio::task::spawn_blocking(move || {
                let boot = uptime::collect(&proc_root).ok().and_then(|s| s.boot_id);
                let ts = UnixMillis::now();
                let mut st = lock(&state);
                let (collector, cache) = &mut *st;
                let metrics = collector.collect(std::time::Instant::now(), boot.as_deref());
                let mut guard = lock(&db);
                ctx.commit_if_current(|| {
                    history::write_samples(guard.connection_mut(), cache, ts, &metrics)
                })
                .map_err(|e| JobError(e.to_string()))?
                .map(|_| ())
                .map_err(|e| JobError(e.to_string()))
            })
            .await;
            r.unwrap_or_else(|e| Err(JobError(format!("collector task failed: {e}"))))
        })
    })
}

pub fn maintenance_job(cfg: Config, db: Arc<Mutex<Db>>, idle: Arc<AtomicBool>) -> JobFn {
    Arc::new(move |_ctx: JobCtx| {
        let (cfg, db, idle) = (cfg.clone(), db.clone(), idle.clone());
        Box::pin(async move {
            let r = tokio::task::spawn_blocking(move || {
                idle.store(crate::node::reports_only(&cfg, &db), Ordering::Relaxed);
                let mut g = lock(&db);
                crate::panels::prune(g.connection(), UnixMillis::now())
                    .map_err(|e| JobError(e.to_string()))?;
                crate::subs::prune(g.connection(), UnixMillis::now())
                    .map_err(|e| JobError(e.to_string()))?;
                crate::incidents::prune(g.connection(), UnixMillis::now())
                    .map_err(|e| JobError(e.to_string()))?;
                history::maintain(g.connection_mut(), UnixMillis::now(), 50)
                    .map(|_| ())
                    .map_err(|e| JobError(e.to_string()))
            })
            .await;
            r.unwrap_or_else(|e| Err(JobError(format!("maintenance task failed: {e}"))))
        })
    })
}

/// Settings keys for GeoIP behaviour (both default on).
pub const GEOIP_AUTO_UPDATE: &str = "geoip.auto_update";
pub const GEOIP_RESOLVE: &str = "geoip.resolve_hostnames";

/// Apply the stored GeoIP settings to the in-memory switches.
pub fn load_geoip_settings(db: &Arc<Mutex<Db>>) {
    let g = lock(db);
    let r: Option<bool> = crate::settings::get(g.connection(), GEOIP_RESOLVE)
        .ok()
        .flatten();
    crate::geoip::set_resolve_hostnames(r.unwrap_or(true));
}

/// Resolves queued node host names (DNS only) and, once a day when allowed,
/// checks for a newer verified GeoIP table. The first check waits ten
/// minutes after start; a failed check is retried after six hours.
pub fn geoip_job(state_dir: std::path::PathBuf, db: Arc<Mutex<Db>>) -> JobFn {
    let started = UnixMillis::now().0;
    Arc::new(move |_ctx: JobCtx| {
        let (state_dir, db) = (state_dir.clone(), db.clone());
        Box::pin(async move {
            crate::geoip::resolve_pending(16).await;
            let auto: Option<bool> = {
                let g = lock(&db);
                crate::settings::get(g.connection(), GEOIP_AUTO_UPDATE)
                    .ok()
                    .flatten()
            };
            if !auto.unwrap_or(true) {
                return Ok(());
            }
            let now = UnixMillis::now().0;
            let st = crate::geoip::update::status();
            let due = match st.last_check_ms {
                None => now - started >= 10 * 60_000,
                Some(t) if st.last_error.is_some() => now - t >= 6 * 3_600_000,
                Some(t) => now - t >= crate::geoip::update::CHECK_EVERY_MS,
            };
            if due && !st.running {
                tokio::spawn(async move { crate::geoip::update::run_and_record(&state_dir).await });
            }
            Ok(())
        })
    })
}

/// Runs the checks assigned to the Mother itself.
pub struct TargetRunner {
    db: Arc<Mutex<Db>>,
    runner: Arc<crate::checks::Runner>,
}

impl TargetRunner {
    pub fn new(db: Arc<Mutex<Db>>, shutdown: CancellationToken) -> Arc<Self> {
        Arc::new(Self {
            db,
            runner: crate::checks::Runner::new(shutdown),
        })
    }

    pub fn job(self: Arc<Self>) -> JobFn {
        Arc::new(move |_ctx: JobCtx| {
            let me = self.clone();
            Box::pin(async move { me.dispatch().await })
        })
    }

    async fn dispatch(self: Arc<Self>) -> Result<(), JobError> {
        let db = self.db.clone();
        let route = tokio::task::spawn_blocking(move || {
            let g = lock(&db);
            let c = g.connection();
            let due = crate::nettools::routes::due(c, UnixMillis::now())?;
            Ok::<_, rusqlite::Error>(match due {
                // A node takes it with its next report.
                Some((id, None, t)) => Some((id, t, crate::nettools::known_hosts(c, None)?)),
                _ => None,
            })
        })
        .await
        .map_err(|e| JobError(e.to_string()))?
        .map_err(|e| JobError(e.to_string()))?;
        if let Some((id, tool, known)) = route {
            let db = self.db.clone();
            tokio::spawn(async move {
                let r = crate::nettools::run(id, tool, known).await;
                let _ = tokio::task::spawn_blocking(move || {
                    crate::nettools::finish(lock(&db).connection(), None, r, UnixMillis::now())
                })
                .await;
            });
        }
        let db = self.db.clone();
        let list = tokio::task::spawn_blocking(move || targets::list(lock(&db).connection()))
            .await
            .map_err(|e| JobError(e.to_string()))?
            .map_err(|e| JobError(e.to_string()))?;
        // Checks assigned to an agent run there and arrive with its heartbeat.
        let items = list
            .into_iter()
            .filter(|t| t.enabled && t.agent_id.is_none())
            .map(|t| crate::checks::Item {
                id: t.id,
                interval_s: t.interval_s,
                families: t.families,
                spec: t.spec(),
            })
            .collect();
        let db = self.db.clone();
        self.runner.start(items, UnixMillis::now(), move |f| {
            let _ = targets::record(
                lock(&db).connection(),
                f.id,
                f.slot,
                &f.result,
                f.started,
                UnixMillis::now(),
            );
        });
        Ok(())
    }
}

/// Evaluates incident rules and healthy milestones every 30 s (N01, N02).
pub fn incidents_job(cfg: &Config, db: Arc<Mutex<Db>>) -> JobFn {
    let observer = cfg.observer.label.clone();
    let interval = i64::try_from(cfg.collection.host_interval_secs).unwrap_or(10);
    let cfg = cfg.clone();
    let started = std::time::Instant::now();
    Arc::new(move |_ctx: JobCtx| {
        let db = db.clone();
        let observer = observer.clone();
        let cfg = cfg.clone();
        Box::pin(async move {
            tokio::task::spawn_blocking(move || {
                let cert = if cfg.web.enabled {
                    crate::ops::cert_summary(&cfg)
                        .ok()
                        .map(|c| (c.not_before_ms, c.not_after_ms))
                } else {
                    None
                };
                let mut g = lock(&db);
                let now = UnixMillis::now();
                let profile: crate::incidents::rules::Profile =
                    crate::settings::get(g.connection(), crate::incidents::rules::SETTING_PROFILE)
                        .ok()
                        .flatten()
                        .unwrap_or_default();
                let env = crate::incidents::rules::Env {
                    observer: cfg.observer.id.as_str(),
                    now: now.0,
                    interval_s: interval,
                    cert,
                    running_s: i64::try_from(started.elapsed().as_secs()).unwrap_or(0),
                };
                let signals = crate::incidents::rules::evaluate(g.connection(), &env, &profile)
                    .map_err(|e| JobError(e.to_string()))?;
                let a = crate::incidents::apply(g.connection_mut(), &observer, &signals, now)
                    .map_err(|e| JobError(e.to_string()))?;
                for id in &a.opened {
                    tracing::warn!(incident = id, "incident opened");
                }
                for id in &a.resolved {
                    tracing::info!(incident = id, "incident resolved");
                }
                crate::incidents::milestones(g.connection(), &observer, interval, now)
                    .map_err(|e| JobError(e.to_string()))?;
                let tg: Option<crate::telegram::Settings> =
                    crate::settings::get(g.connection(), crate::telegram::SETTING)
                        .ok()
                        .flatten();
                if let Some(s) = tg.filter(|s| s.enabled && s.daily_digest) {
                    crate::incidents::digest(
                        g.connection(),
                        &observer,
                        interval,
                        s.digest_hour_utc,
                        now,
                    )
                    .map_err(|e| JobError(e.to_string()))?;
                }
                Ok(())
            })
            .await
            .unwrap_or_else(|e| Err(JobError(format!("incident task failed: {e}"))))
        })
    })
}
