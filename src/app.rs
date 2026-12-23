//! Configuration, dependency wiring, startup, the engine loop and status.

use crate::config::{Config, ConfigError};
use crate::domain::{
    Freshness, MissingReason, Observation, Outcome, Reading, Scope, TaskId, Unit, UnixMillis,
};
use crate::linux::{self, uptime};
use crate::runtime::{JobCtx, JobError, JobFn, JobSpec, Scheduler, ShutdownReport};
use crate::secrets::{MasterKey, SecretError};
use crate::storage::{Db, OpenMode, StorageError};
use serde::Serialize;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio_util::sync::CancellationToken;

/// Process exit codes. Shared by every CLI command and documented in README.
pub mod exit {
    pub const OK: u8 = 0;
    pub const INTERNAL: u8 = 1;
    pub const CONFIG: u8 = 2;
    pub const STORAGE: u8 = 3;
    pub const DEGRADED: u8 = 4;
    pub const KEY: u8 = 5;
}

#[derive(Debug, thiserror::Error)]
pub enum AppError {
    #[error(transparent)]
    Config(#[from] ConfigError),
    #[error(transparent)]
    Storage(#[from] StorageError),
    #[error(transparent)]
    Secret(#[from] SecretError),
    #[error("{0}")]
    Io(String),
    #[error("internal error: {0}")]
    Internal(String),
}

impl AppError {
    pub fn exit_code(&self) -> u8 {
        match self {
            AppError::Config(_) => exit::CONFIG,
            AppError::Storage(_) => exit::STORAGE,
            AppError::Secret(SecretError::Storage(_)) => exit::STORAGE,
            AppError::Secret(_) => exit::KEY,
            AppError::Io(_) => exit::STORAGE,
            AppError::Internal(_) => exit::INTERNAL,
        }
    }
}

pub fn detect_scope() -> Scope {
    let markers = ["/.dockerenv", "/run/.containerenv"];
    if markers.iter().any(|p| Path::new(p).exists()) {
        return Scope::Container;
    }
    Scope::Host
}

/// `ivm init`: create state directory, master key, database and (if absent)
/// a configuration file. Existing configuration, key and data are preserved.
pub fn init(config_path: &Path, state_dir: Option<&Path>) -> Result<InitReport, AppError> {
    let io = |what: &str, p: &Path, e: std::io::Error| {
        AppError::Io(format!("{what} {}: {e}", p.display()))
    };
    let (cfg, wrote_config) = match Config::load(config_path) {
        Ok(c) => (c, false),
        Err(ConfigError::NotFound { .. }) => {
            let dir = state_dir
                .map(Path::to_path_buf)
                .unwrap_or_else(|| PathBuf::from("/var/lib/ivm"));
            if !dir.is_absolute() {
                return Err(ConfigError::Invalid {
                    field: "paths.state_dir",
                    message: "must be an absolute path".into(),
                }
                .into());
            }
            let cfg = Config::example(&dir);
            if let Some(parent) = config_path.parent() {
                std::fs::create_dir_all(parent).map_err(|e| io("cannot create", parent, e))?;
            }
            write_new_file(config_path, cfg.to_toml().as_bytes(), 0o640)
                .map_err(|e| io("cannot write", config_path, e))?;
            (cfg, true)
        }
        Err(e) => return Err(e.into()),
    };
    std::fs::create_dir_all(&cfg.paths.state_dir)
        .map_err(|e| io("cannot create", &cfg.paths.state_dir, e))?;
    set_mode(&cfg.paths.state_dir, 0o750)
        .map_err(|e| io("cannot secure", &cfg.paths.state_dir, e))?;
    let (_, created_key) = MasterKey::load_or_create(&cfg.key_path())?;
    MasterKey::load_or_create(&cfg.pepper_path())?;
    let db = Db::open(&cfg.database_path(), OpenMode::ReadWriteMigrate)?;
    db.upsert_observer(
        &cfg.observer.id,
        &cfg.observer.label,
        detect_scope(),
        linux::hostname(&cfg.paths.proc_root).as_deref(),
        UnixMillis::now(),
    )?;
    Ok(InitReport {
        config_path: config_path.to_path_buf(),
        wrote_config,
        created_key,
        schema_version: db.schema_version()?,
        state_dir: cfg.paths.state_dir.clone(),
    })
}

#[derive(Debug, Serialize)]
pub struct InitReport {
    pub config_path: PathBuf,
    pub wrote_config: bool,
    pub created_key: bool,
    pub schema_version: i64,
    pub state_dir: PathBuf,
}

fn set_mode(p: &Path, mode: u32) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(p, std::fs::Permissions::from_mode(mode))
}

fn write_new_file(p: &Path, bytes: &[u8], mode: u32) -> std::io::Result<()> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    let mut f = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(mode)
        .open(p)?;
    f.write_all(bytes)?;
    f.sync_all()
}

/// Open everything the engine needs, failing early with a precise error.
pub struct Engine {
    pub cfg: Config,
    pub db: Arc<Mutex<Db>>,
    pub _key: Arc<MasterKey>,
    pub pepper: Arc<MasterKey>,
    pub scope: Scope,
    /// The configuration file, for web backups (None in tests).
    pub config_path: Option<std::path::PathBuf>,
}

impl Engine {
    pub fn open(cfg: Config) -> Result<Self, AppError> {
        let key = MasterKey::load(&cfg.key_path())?;
        let pepper = MasterKey::load(&cfg.pepper_path())?;
        let db = Db::open(&cfg.database_path(), OpenMode::ReadWriteMigrate)?;
        let scope = detect_scope();
        db.upsert_observer(
            &cfg.observer.id,
            &cfg.observer.label,
            scope,
            linux::hostname(&cfg.paths.proc_root).as_deref(),
            UnixMillis::now(),
        )?;
        Ok(Self {
            cfg,
            db: Arc::new(Mutex::new(db)),
            _key: Arc::new(key),
            pepper: Arc::new(pepper),
            scope,
            config_path: None,
        })
    }

    /// Collect uptime once and persist it. Returns the stored observation.
    pub fn collect_uptime_once(&self, slot: u64) -> Result<Observation, AppError> {
        let o = uptime_observation(&self.cfg, slot);
        let mut db = self
            .db
            .lock()
            .map_err(|_| AppError::Internal("database lock poisoned".into()))?;
        note_reboot(&db, &o);
        db.insert_observation(&o)?;
        Ok(o)
    }

    pub fn build_scheduler(&self, shutdown: CancellationToken) -> Scheduler {
        let mut s = Scheduler::new(
            self.cfg.runtime.max_inflight_light,
            Duration::from_millis(self.cfg.runtime.shutdown_grace_ms),
        );
        s.add(JobSpec {
            id: TaskId::new(uptime::KIND).expect("static id"),
            interval: self.cfg.host_interval(),
            offset: Duration::ZERO,
            deadline: self.cfg.host_deadline(),
            run: uptime_job(self.cfg.clone(), self.db.clone()),
        });
        // Checked again by the maintenance job, so work added later starts
        // within a minute.
        let idle = Arc::new(AtomicBool::new(crate::node::reports_only(
            &self.cfg, &self.db,
        )));
        let unless_idle = |run: JobFn| -> JobFn {
            let idle = idle.clone();
            Arc::new(move |ctx: JobCtx| {
                if idle.load(Ordering::Relaxed) {
                    return Box::pin(async { Ok(()) });
                }
                run(ctx)
            })
        };
        s.add(JobSpec {
            id: TaskId::new("host.metrics").expect("static id"),
            interval: self.cfg.host_interval(),
            offset: Duration::from_millis(250),
            deadline: self.cfg.host_deadline(),
            run: unless_idle(crate::jobs::host_metrics_job(&self.cfg, self.db.clone())),
        });
        s.add(JobSpec {
            id: TaskId::new("history.maintain").expect("static id"),
            interval: Duration::from_secs(60),
            offset: Duration::from_secs(5),
            deadline: Duration::from_secs(30),
            run: crate::jobs::maintenance_job(self.cfg.clone(), self.db.clone(), idle.clone()),
        });
        s.add(JobSpec {
            id: TaskId::new("targets.dispatch").expect("static id"),
            interval: Duration::from_secs(5),
            offset: Duration::from_millis(500),
            deadline: Duration::from_secs(4),
            run: unless_idle(
                crate::jobs::TargetRunner::new(self.db.clone(), shutdown.clone()).job(),
            ),
        });
        s.add(JobSpec {
            id: TaskId::new("incidents.evaluate").expect("static id"),
            interval: Duration::from_secs(30),
            offset: Duration::from_secs(7),
            deadline: Duration::from_secs(20),
            run: unless_idle(crate::jobs::incidents_job(&self.cfg, self.db.clone())),
        });
        s.add(JobSpec {
            id: TaskId::new("subs.dispatch").expect("static id"),
            interval: Duration::from_secs(5),
            offset: Duration::from_millis(1250),
            deadline: Duration::from_secs(4),
            run: unless_idle(
                crate::subs::SubRunner::new(self.db.clone(), self._key.clone(), shutdown.clone())
                    .job(),
            ),
        });
        s.add(JobSpec {
            id: TaskId::new("panels.dispatch").expect("static id"),
            interval: Duration::from_secs(5),
            offset: Duration::from_millis(750),
            deadline: Duration::from_secs(4),
            run: unless_idle(
                crate::panels::PanelRunner::new(
                    self.db.clone(),
                    self._key.clone(),
                    shutdown.clone(),
                )
                .job(),
            ),
        });
        s.add(JobSpec {
            id: TaskId::new("geoip.maintain").expect("static id"),
            interval: Duration::from_secs(20),
            offset: Duration::from_secs(3),
            deadline: Duration::from_secs(15),
            run: unless_idle(crate::jobs::geoip_job(
                self.cfg.paths.state_dir.clone(),
                self.db.clone(),
            )),
        });
        #[cfg(feature = "test-hooks")]
        crate::test_hooks::add_jobs(&mut s);
        s
    }

    /// Run until `shutdown` is cancelled.
    pub async fn run(self, shutdown: CancellationToken) -> ShutdownReport {
        tracing::info!(
            observer = %self.cfg.observer.id,
            scope = self.scope.as_str(),
            interval_s = self.cfg.collection.host_interval_secs,
            version = env!("CARGO_PKG_VERSION"),
            "engine started"
        );
        crate::geoip::update::load_installed(&self.cfg.paths.state_dir);
        crate::jobs::load_geoip_settings(&self.db);
        // A server that only reports to a Mother measures what that one asks.
        if self.cfg.collection.default_monitors && self.cfg.web.enabled {
            let mut g = self
                .db
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            match crate::targets::defaults::seed(g.connection_mut(), None, UnixMillis::now()) {
                Ok(0) => {}
                Ok(n) => tracing::info!(monitors = n, "standard monitors added"),
                Err(e) => tracing::warn!(error = %e, "standard monitors not added"),
            }
        }
        let scheduler = self.build_scheduler(shutdown.clone());
        // The optional web listener. A failure here is reported and leaves
        // the engine running (I02): monitoring never depends on the panel.
        let web = if self.cfg.web.enabled {
            let state =
                crate::web::AppState::new(self.cfg.clone(), self.db.clone(), self.pepper.clone());
            state.set_secret_key(self._key.clone());
            if let Some(p) = &self.config_path {
                state.set_config_path(p.clone());
            }
            let web = match crate::web::WebServer::bind(self.cfg.clone(), state.clone()).await {
                Ok(server) => {
                    state.set_cert(server.cert());
                    Some(tokio::spawn(server.serve(shutdown.clone())))
                }
                Err(e) => {
                    tracing::error!(error = %e, "web panel not started; the engine continues without it");
                    None
                }
            };
            // Temporary HTTP access, only while the operator has switched it
            // on. It also works when the HTTPS listener above could not start.
            tokio::spawn(crate::web::plain::supervise(
                self.cfg.clone(),
                state,
                shutdown.clone(),
            ));
            web
        } else {
            None
        };
        // Telegram delivery and the private bot (idle until configured).
        let bot = crate::telegram::Bot::new(
            self.db.clone(),
            self._key.clone(),
            self.cfg.observer.label.clone(),
            i64::try_from(self.cfg.collection.host_interval_secs).unwrap_or(10),
            shutdown.clone(),
        );
        let bot_task = tokio::spawn(bot.run());
        // A paired server node reports to its Mother (idle otherwise).
        let node_task = crate::node::spawn(
            &self.cfg,
            self.db.clone(),
            self._key.clone(),
            shutdown.clone(),
        );
        let report = scheduler.run(shutdown).await;
        if let Some(h) = node_task {
            let _ = tokio::time::timeout(Duration::from_secs(2), h).await;
        }
        let _ = tokio::time::timeout(Duration::from_secs(2), bot_task).await;
        if let Some(h) = web {
            let _ = tokio::time::timeout(Duration::from_secs(5), h).await;
        }
        report
    }
}

fn uptime_observation(cfg: &Config, slot: u64) -> Observation {
    let started = std::time::Instant::now();
    let observed_at = UnixMillis::now();
    let result = uptime::collect(&cfg.paths.proc_root);
    let duration_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
    let (reading, outcome, boot_id) = match result {
        Ok(s) => (
            Reading::Present {
                value: s.uptime_secs,
            },
            Outcome::Ok,
            s.boot_id,
        ),
        Err(e) => {
            tracing::warn!(reason = e.reason.as_str(), detail = %e.detail, "uptime collection failed");
            let outcome = match e.reason {
                MissingReason::PermissionDenied
                | MissingReason::SourceUnavailable
                | MissingReason::Unsupported => Outcome::Unavailable,
                _ => Outcome::Failed,
            };
            (Reading::Missing { reason: e.reason }, outcome, None)
        }
    };
    Observation {
        observer: cfg.observer.id.clone(),
        task: TaskId::new(uptime::KIND).expect("static id"),
        subject: "host".into(),
        kind: uptime::KIND.into(),
        observed_at,
        scheduled_slot: slot,
        reading,
        unit: Unit::Seconds,
        outcome,
        duration_ms,
        source: uptime::SOURCE.into(),
        boot_id,
    }
}

fn note_reboot(db: &Db, o: &Observation) {
    if let (Ok(Some(prev)), Some(cur)) = (
        db.last_good_observation(&o.kind, &o.subject),
        o.boot_id.as_deref(),
    ) && prev.boot_id.as_deref().is_some_and(|p| p != cur)
    {
        tracing::info!(previous_sample = %prev.observed_at.to_rfc3339(), "reboot boundary detected (boot id changed)");
    }
}

fn uptime_job(cfg: Config, db: Arc<Mutex<Db>>) -> JobFn {
    Arc::new(move |ctx: JobCtx| {
        let cfg = cfg.clone();
        let db = db.clone();
        Box::pin(async move {
            let ctx2 = ctx.clone();
            let res = tokio::task::spawn_blocking(move || {
                let o = uptime_observation(&cfg, ctx2.slot);
                let mut guard = db
                    .lock()
                    .map_err(|_| JobError("database lock poisoned".into()))?;
                note_reboot(&guard, &o);
                ctx2.commit_if_current(|| guard.insert_observation(&o))
                    .map_err(|e| JobError(e.to_string()))?
                    .map(|_| ())
                    .map_err(|e| JobError(e.to_string()))
            })
            .await;
            match res {
                Ok(r) => r,
                Err(e) => Err(JobError(format!("collector task failed: {e}"))),
            }
        })
    })
}

#[derive(Debug, Clone, Serialize)]
pub struct MetricStatus {
    pub freshness: Freshness,
    pub value: Option<f64>,
    pub unit: Unit,
    pub missing_reason: Option<MissingReason>,
    pub outcome: Option<Outcome>,
    pub last_attempt_at: Option<String>,
    pub age_seconds: Option<f64>,
    pub last_success_at: Option<String>,
    pub source: &'static str,
}

#[derive(Debug, Clone, Serialize)]
pub struct Status {
    pub version: &'static str,
    pub state: &'static str,
    pub observer_id: String,
    pub observer_label: String,
    pub scope: Scope,
    pub schema_version: i64,
    pub database_ok: bool,
    pub expected_interval_seconds: u64,
    pub uptime: MetricStatus,
    pub checked_at: String,
}

impl Status {
    pub fn exit_code(&self) -> u8 {
        if self.state == "ok" {
            exit::OK
        } else {
            exit::DEGRADED
        }
    }
}

/// Read-only status built from the database. Works whether or not the
/// engine is running; freshness tells the operator if collection stalled.
pub fn status(cfg: &Config) -> Result<Status, AppError> {
    let db = Db::open(&cfg.database_path(), OpenMode::ReadOnly)?;
    let latest = db.latest_observation(uptime::KIND, "host")?;
    let good = db.last_good_observation(uptime::KIND, "host")?;
    // Read the clock after the rows: a sample committed by the running
    // engine between "now" and the query would otherwise look like it came
    // from the future and be reported as clock skew.
    let now = UnixMillis::now();
    let freshness = Freshness::classify(
        good.as_ref().map(|o| o.observed_at),
        now,
        cfg.host_interval(),
    );
    let (missing_reason, value) = match (&latest, &good) {
        (None, _) => (Some(MissingReason::NotYetCollected), None),
        (Some(l), _) if l.outcome != Outcome::Ok => (
            match l.reading {
                Reading::Missing { reason } => Some(reason),
                Reading::Present { .. } => None,
            },
            None,
        ),
        (Some(l), _) => (None, l.reading.value()),
    };
    let database_ok = db.integrity_check()?;
    let healthy = database_ok && freshness == Freshness::Fresh && missing_reason.is_none();
    Ok(Status {
        version: env!("CARGO_PKG_VERSION"),
        state: if healthy { "ok" } else { "degraded" },
        observer_id: cfg.observer.id.to_string(),
        observer_label: cfg.observer.label.clone(),
        scope: detect_scope(),
        schema_version: db.schema_version()?,
        database_ok,
        expected_interval_seconds: cfg.collection.host_interval_secs,
        uptime: MetricStatus {
            freshness,
            value,
            unit: Unit::Seconds,
            missing_reason,
            outcome: latest.as_ref().map(|o| o.outcome),
            last_attempt_at: latest.as_ref().map(|o| o.observed_at.to_rfc3339()),
            age_seconds: latest
                .as_ref()
                .and_then(|o| o.observed_at.age_at(now))
                .map(|d| (d.as_millis() as f64) / 1000.0),
            last_success_at: good.as_ref().map(|o| o.observed_at.to_rfc3339()),
            source: uptime::SOURCE,
        },
        checked_at: now.to_rfc3339(),
    })
}

pub fn render_status_text(s: &Status) -> String {
    let mut out = String::new();
    let line = |out: &mut String, k: &str, v: String| out.push_str(&format!("{k:<22}{v}\n"));
    line(&mut out, "IVM", format!("{} ({})", s.version, s.state));
    line(
        &mut out,
        "Observer",
        format!("{} — {}", s.observer_id, s.observer_label),
    );
    line(&mut out, "Scope", s.scope.as_str().to_string());
    line(
        &mut out,
        "Database",
        format!(
            "schema v{}, {}",
            s.schema_version,
            if s.database_ok {
                "integrity ok"
            } else {
                "INTEGRITY FAILED"
            }
        ),
    );
    let u = &s.uptime;
    let value = match (u.value, u.missing_reason) {
        (Some(v), _) => format_duration(v),
        (None, Some(r)) => format!("unavailable ({})", r.as_str()),
        (None, None) => "unavailable".into(),
    };
    line(&mut out, "Host uptime", value);
    line(&mut out, "  freshness", u.freshness.as_str().to_string());
    line(
        &mut out,
        "  last attempt",
        match (&u.last_attempt_at, u.age_seconds) {
            (Some(t), Some(a)) => format!("{t} ({a:.1}s ago)"),
            (Some(t), None) => format!("{t} (in the future: check clock)"),
            _ => "never".into(),
        },
    );
    line(
        &mut out,
        "  last success",
        u.last_success_at.clone().unwrap_or_else(|| "never".into()),
    );
    line(
        &mut out,
        "  source",
        format!("{} every {}s", u.source, s.expected_interval_seconds),
    );
    out
}

fn format_duration(secs: f64) -> String {
    let total = secs.max(0.0) as u64;
    let (d, h, m, s) = (
        total / 86_400,
        total % 86_400 / 3600,
        total % 3600 / 60,
        total % 60,
    );
    format!("{d}d {h:02}h {m:02}m {s:02}s ({secs:.2} s)")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn setup() -> (tempfile::TempDir, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let cfg_path = dir.path().join("etc/config.toml");
        let state = dir.path().join("state");
        init(&cfg_path, Some(&state)).unwrap();
        (dir, cfg_path)
    }

    #[test]
    fn init_is_idempotent_and_preserves_config() {
        let (dir, cfg_path) = setup();
        let edited = std::fs::read_to_string(&cfg_path)
            .unwrap()
            .replace("Mother server", "Edited label");
        std::fs::write(&cfg_path, edited).unwrap();
        let r = init(&cfg_path, Some(&dir.path().join("elsewhere"))).unwrap();
        assert!(!r.wrote_config && !r.created_key);
        assert_eq!(
            Config::load(&cfg_path).unwrap().observer.label,
            "Edited label"
        );
    }

    #[test]
    fn status_reports_missing_before_first_sample_then_fresh() {
        let (_dir, cfg_path) = setup();
        let cfg = Config::load(&cfg_path).unwrap();
        let s = status(&cfg).unwrap();
        assert_eq!(s.uptime.freshness, Freshness::Missing);
        assert_eq!(
            s.uptime.missing_reason,
            Some(MissingReason::NotYetCollected)
        );
        assert_eq!(s.exit_code(), exit::DEGRADED);
        let engine = Engine::open(cfg.clone()).unwrap();
        let o = engine.collect_uptime_once(0).unwrap();
        assert_eq!(o.outcome, Outcome::Ok);
        let s = status(&cfg).unwrap();
        assert_eq!(s.uptime.freshness, Freshness::Fresh);
        assert!(s.uptime.value.unwrap() > 0.0);
        assert_eq!(s.exit_code(), exit::OK);
    }

    #[test]
    fn unavailable_source_is_recorded_with_reason() {
        let (dir, cfg_path) = setup();
        let mut cfg = Config::load(&cfg_path).unwrap();
        let fake_proc = dir.path().join("emptyproc");
        std::fs::create_dir_all(&fake_proc).unwrap();
        cfg.paths.proc_root = fake_proc;
        let engine = Engine::open(cfg.clone()).unwrap();
        let o = engine.collect_uptime_once(0).unwrap();
        assert_eq!(o.outcome, Outcome::Unavailable);
        assert_eq!(
            o.reading,
            Reading::Missing {
                reason: MissingReason::SourceUnavailable
            }
        );
        let s = status(&cfg).unwrap();
        assert_eq!(s.uptime.value, None);
        assert_eq!(
            s.uptime.missing_reason,
            Some(MissingReason::SourceUnavailable)
        );
        assert_eq!(s.state, "degraded");
    }

    #[test]
    fn engine_requires_key() {
        let (_dir, cfg_path) = setup();
        let cfg = Config::load(&cfg_path).unwrap();
        std::fs::remove_file(cfg.key_path()).unwrap();
        let e = Engine::open(cfg).err().unwrap();
        assert!(matches!(
            e,
            AppError::Secret(SecretError::MissingKey { .. })
        ));
        assert_eq!(e.exit_code(), exit::KEY);
    }

    #[test]
    fn duration_format() {
        assert_eq!(format_duration(90061.5), "1d 01h 01m 01s (90061.50 s)");
    }
}
