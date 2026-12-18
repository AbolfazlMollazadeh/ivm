//! Command-line interface. Phase 1 provides `init`, `run`, `status`,
//! `collect-once` and `config check`. The interactive root menu, bilingual
//! prompts and recovery commands arrive in Phase 2.

use crate::app::{self, AppError, exit};
use crate::config::{Config, DEFAULT_CONFIG_PATH, EnvInputs};
use clap::{Parser, Subcommand};
use std::io::Write;
use std::path::PathBuf;
use tokio_util::sync::CancellationToken;

#[derive(Debug, Parser)]
#[command(
    name = "ivm",
    version,
    about = "IVM — Intelligent VPN Monitor",
    disable_help_subcommand = true
)]
pub struct Cli {
    /// Configuration file (default: $IVM_CONFIG or /etc/ivm/config.toml).
    #[arg(long, global = true, value_name = "PATH")]
    pub config: Option<PathBuf>,
    #[command(subcommand)]
    pub command: Command,
}

#[derive(Debug, Subcommand)]
pub enum Command {
    /// Create state directory, master key, database and a default config.
    /// Existing configuration, key and data are preserved.
    Init {
        /// State directory used when writing a new configuration.
        #[arg(long, value_name = "DIR")]
        state_dir: Option<PathBuf>,
    },
    /// Run the monitoring engine in the foreground (used by ivm.service).
    Run,
    /// Show engine status from stored observations.
    Status {
        /// Machine-readable JSON output.
        #[arg(long)]
        json: bool,
    },
    /// Collect and store one host uptime observation now.
    CollectOnce,
    /// Configuration utilities.
    Config {
        #[command(subcommand)]
        action: ConfigAction,
    },
}

#[derive(Debug, Subcommand)]
pub enum ConfigAction {
    /// Validate the configuration file and exit.
    Check,
}

/// Write to stdout without panicking if stdout is closed.
fn out(s: &str) {
    let mut o = std::io::stdout().lock();
    let _ = o.write_all(s.as_bytes());
    let _ = o.flush();
}

fn err(s: &str) {
    let _ = writeln!(
        std::io::stderr().lock(),
        "ivm: {}",
        crate::redact::redact(s)
    );
}

fn fail(e: &AppError) -> u8 {
    err(&e.to_string());
    e.exit_code()
}

pub fn main_with(cli: Cli) -> u8 {
    let env = match EnvInputs::from_process() {
        Ok(e) => e,
        Err(e) => return fail(&e.into()),
    };
    let config_path = cli
        .config
        .clone()
        .or_else(|| env.config_path.clone())
        .unwrap_or_else(|| PathBuf::from(DEFAULT_CONFIG_PATH));

    match cli.command {
        Command::Init { state_dir } => match app::init(&config_path, state_dir.as_deref()) {
            Ok(r) => {
                out(&format!(
                    "IVM initialized.\n  config:     {} ({})\n  state dir:  {}\n  master key: {}\n  schema:     v{}\n",
                    r.config_path.display(),
                    if r.wrote_config {
                        "created"
                    } else {
                        "kept existing"
                    },
                    r.state_dir.display(),
                    if r.created_key {
                        "created"
                    } else {
                        "kept existing"
                    },
                    r.schema_version,
                ));
                exit::OK
            }
            Err(e) => fail(&e),
        },
        Command::Config {
            action: ConfigAction::Check,
        } => match Config::load(&config_path) {
            Ok(_) => {
                out(&format!("{}: OK\n", config_path.display()));
                exit::OK
            }
            Err(e) => fail(&e.into()),
        },
        Command::Status { json } => {
            let cfg = match Config::load(&config_path) {
                Ok(c) => c,
                Err(e) => return fail(&e.into()),
            };
            match app::status(&cfg) {
                Ok(s) => {
                    if json {
                        out(&(serde_json::to_string_pretty(&s).unwrap_or_default() + "\n"));
                    } else {
                        out(&app::render_status_text(&s));
                    }
                    s.exit_code()
                }
                Err(e) => {
                    if json {
                        let v = serde_json::json!({
                            "version": env!("CARGO_PKG_VERSION"),
                            "state": "error",
                            "exit_code": e.exit_code(),
                            "error": crate::redact::redact(&e.to_string()),
                        });
                        out(&(v.to_string() + "\n"));
                    }
                    fail(&e)
                }
            }
        }
        Command::CollectOnce => {
            let cfg = match Config::load(&config_path) {
                Ok(c) => c,
                Err(e) => return fail(&e.into()),
            };
            let engine = match app::Engine::open(cfg) {
                Ok(e) => e,
                Err(e) => return fail(&e),
            };
            match engine.collect_uptime_once(0) {
                Ok(o) => {
                    out(&format!(
                        "{} {} {:?} ({})\n",
                        o.observed_at.to_rfc3339(),
                        o.kind,
                        o.reading,
                        o.outcome.as_str()
                    ));
                    if o.outcome == crate::domain::Outcome::Ok {
                        exit::OK
                    } else {
                        exit::DEGRADED
                    }
                }
                Err(e) => fail(&e),
            }
        }
        Command::Run => run_engine(&config_path, env.log_level.as_deref()),
    }
}

fn run_engine(config_path: &std::path::Path, env_level: Option<&str>) -> u8 {
    let cfg = match Config::load(config_path) {
        Ok(c) => c,
        Err(e) => return fail(&e.into()),
    };
    let level = env_level.unwrap_or(&cfg.logging.level).to_string();
    let guard = crate::logging::init(&level, cfg.logging.format);
    let runtime = match tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .max_blocking_threads(4)
        .thread_name("ivm-rt")
        .enable_all()
        .build()
    {
        Ok(r) => r,
        Err(e) => return fail(&AppError::Internal(format!("cannot start runtime: {e}"))),
    };
    let engine = match app::Engine::open(cfg) {
        Ok(e) => e,
        Err(e) => {
            tracing::error!(error = %e, "startup failed");
            drop(guard);
            return fail(&e);
        }
    };
    let code = runtime.block_on(async move {
        let shutdown = CancellationToken::new();
        let s2 = shutdown.clone();
        tokio::spawn(async move {
            wait_for_signal().await;
            tracing::info!("shutdown requested");
            s2.cancel();
        });
        let report = engine.run(shutdown).await;
        if report.aborted_after_grace > 0 {
            exit::INTERNAL
        } else {
            exit::OK
        }
    });
    runtime.shutdown_timeout(std::time::Duration::from_secs(2));
    drop(guard);
    code
}

async fn wait_for_signal() {
    use tokio::signal::unix::{SignalKind, signal};
    match (
        signal(SignalKind::terminate()),
        signal(SignalKind::interrupt()),
    ) {
        (Ok(mut term), Ok(mut int)) => {
            tokio::select! {
                _ = term.recv() => {}
                _ = int.recv() => {}
            }
        }
        _ => {
            let _ = tokio::signal::ctrl_c().await;
        }
    }
}
