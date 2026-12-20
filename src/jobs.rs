//! Engine jobs for host metrics, history maintenance and target checks.

use crate::config::Config;
use crate::domain::UnixMillis;
use crate::history::{self, SeriesCache};
use crate::linux::host::HostCollector;
use crate::linux::uptime;
use crate::probes::Family;
use crate::runtime::{JobCtx, JobError, JobFn};
use crate::storage::Db;
use crate::targets;
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::Semaphore;
use tokio_util::sync::CancellationToken;

/// Maximum ordinary in-flight network checks (E05).
pub const MAX_INFLIGHT_CHECKS: usize = 4;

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

pub fn maintenance_job(db: Arc<Mutex<Db>>) -> JobFn {
    Arc::new(move |_ctx: JobCtx| {
        let db = db.clone();
        Box::pin(async move {
            let r = tokio::task::spawn_blocking(move || {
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

/// Dispatches due target checks with bounded concurrency. One run per
/// target, family and slot; a check still running is never started again;
/// a slot that could not start in time is missed (and shows as lost
/// coverage) rather than queued.
pub struct TargetRunner {
    db: Arc<Mutex<Db>>,
    permits: Arc<Semaphore>,
    running: Mutex<HashSet<(i64, Family)>>,
    done: Mutex<HashMap<(i64, Family), i64>>,
    shutdown: CancellationToken,
}

impl TargetRunner {
    pub fn new(db: Arc<Mutex<Db>>, shutdown: CancellationToken) -> Arc<Self> {
        Arc::new(Self {
            db,
            permits: Arc::new(Semaphore::new(MAX_INFLIGHT_CHECKS)),
            running: Mutex::new(HashSet::new()),
            done: Mutex::new(HashMap::new()),
            shutdown,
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
        let list = tokio::task::spawn_blocking(move || targets::list(lock(&db).connection()))
            .await
            .map_err(|e| JobError(e.to_string()))?
            .map_err(|e| JobError(e.to_string()))?;
        let now = UnixMillis::now();
        // Checks assigned to an agent run there and arrive with its heartbeat.
        for t in list
            .into_iter()
            .filter(|t| t.enabled && t.agent_id.is_none())
        {
            let slot = targets::slot_start(now, t.interval_s);
            for &fam in t.families.list() {
                let key = (t.id, fam);
                if lock(&self.done).get(&key).is_some_and(|d| *d >= slot)
                    || lock(&self.running).contains(&key)
                {
                    continue;
                }
                let Ok(permit) = self.permits.clone().try_acquire_owned() else {
                    return Ok(());
                };
                lock(&self.running).insert(key);
                let me = self.clone();
                let spec = t.spec();
                let id = t.id;
                tokio::spawn(async move {
                    let _permit = permit;
                    let hard = spec.timeout + Duration::from_secs(2);
                    let result = tokio::select! {
                        () = me.shutdown.cancelled() => None,
                        r = tokio::time::timeout(hard, crate::probes::check(&spec, fam)) => Some(r.unwrap_or_else(|_| crate::probes::CheckResult::fail(fam, "check", "timeout"))),
                    };
                    if let Some(r) = result {
                        let db = me.db.clone();
                        let _ = tokio::task::spawn_blocking(move || {
                            targets::record(lock(&db).connection(), id, slot, &r, UnixMillis::now())
                        })
                        .await;
                        lock(&me.done).insert(key, slot);
                    }
                    lock(&me.running).remove(&key);
                });
            }
        }
        Ok(())
    }
}

/// Evaluates incident rules and healthy milestones every 30 s (N01, N02).
pub fn incidents_job(cfg: &Config, db: Arc<Mutex<Db>>) -> JobFn {
    let observer = cfg.observer.label.clone();
    let interval = i64::try_from(cfg.collection.host_interval_secs).unwrap_or(10);
    let cfg = cfg.clone();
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
                let signals = crate::incidents::rules::evaluate(
                    g.connection(),
                    cfg.observer.id.as_str(),
                    now.0,
                    interval,
                    &profile,
                    cert,
                )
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
