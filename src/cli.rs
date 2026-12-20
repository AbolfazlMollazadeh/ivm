//! Command-line interface. `sudo ivm` opens the bilingual root menu; the
//! subcommands below are the scriptable equivalents (I03).

use crate::app::{self, AppError, exit};
use crate::cli_i18n::Lang;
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
    /// Language for interactive prompts.
    #[arg(long, global = true, value_enum)]
    pub lang: Option<Lang>,
    /// Without a subcommand, `ivm` opens the interactive root menu.
    #[command(subcommand)]
    pub command: Option<Command>,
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
    /// Access PIN recovery (works when the web panel is locked or stopped).
    Auth {
        #[command(subcommand)]
        action: AuthAction,
    },
    /// Web certificate management.
    Tls {
        #[command(subcommand)]
        action: TlsAction,
    },
    /// Optional web panel setup.
    Web {
        #[command(subcommand)]
        action: WebAction,
    },
    /// Check service health, clock, disk, database, certificate and freshness.
    Diagnose {
        #[arg(long)]
        json: bool,
    },
    /// Open the interactive root menu.
    Menu,
    /// Show or set the saved menu language (en or fa).
    Language { value: Option<String> },
    /// First-run setup wizard: web panel, interval, Telegram (all optional).
    Setup,
    /// Back up, verify or restore the database, configuration, keys and
    /// web certificate (the backup contains the master key: keep it safe).
    Backup {
        #[command(subcommand)]
        action: BackupAction,
    },
    /// List installed releases or roll back to a previous one.
    Release {
        #[command(subcommand)]
        action: ReleaseAction,
    },
}

#[derive(Debug, Subcommand)]
pub enum BackupAction {
    /// Write a consistent backup file (mode 0600).
    Create {
        /// Output file (default: <state>/backups/ivm-<time>.ivmbak).
        #[arg(long)]
        out: Option<PathBuf>,
    },
    /// Check a backup file's checksums without restoring.
    Verify { file: PathBuf },
    /// Restore a backup (stop the service first). Replaced files are kept as *.pre-restore.
    Restore {
        file: PathBuf,
        #[arg(long)]
        yes: bool,
    },
}

#[derive(Debug, Subcommand)]
pub enum ReleaseAction {
    /// Show installed releases and the current one.
    List,
    /// Switch the current release to an installed one and restart the service.
    Rollback {
        version: String,
        #[arg(long)]
        yes: bool,
    },
}

#[derive(Debug, Subcommand)]
pub enum AuthAction {
    /// Replace the access PIN, sign out every session and clear the lockout.
    Reset {
        /// Enter a custom PIN (twice, hidden) instead of generating one.
        #[arg(long)]
        custom: bool,
    },
}

#[derive(Debug, Subcommand)]
pub enum TlsAction {
    /// Show the configured certificate, its names and expiry.
    Show,
    /// Generate a restricted lab CA and server certificate for web.public_host.
    Lab,
    /// Obtain a certificate automatically from an ACME CA (Let's Encrypt)
    /// using HTTP-01 on a temporary listener (port 80 by default).
    Acme {
        /// ACME directory URL (default: Let's Encrypt production).
        #[arg(long)]
        directory: Option<String>,
        /// Use the Let's Encrypt staging directory (untrusted test certificates).
        #[arg(long)]
        staging: bool,
        /// Accept the CA's terms of service (required).
        #[arg(long)]
        agree_tos: bool,
        /// Contact e-mail for the ACME account (optional).
        #[arg(long)]
        contact: Option<String>,
        /// Port for the HTTP-01 responder. Public CAs always validate on 80.
        #[arg(long, default_value_t = 80)]
        http_port: u16,
        /// Certificate profile (IP addresses use "shortlived" automatically).
        #[arg(long)]
        profile: Option<String>,
        /// Extra trust root for the ACME directory (test CAs only).
        #[arg(long)]
        ca_root: Option<PathBuf>,
    },
    /// Renew the ACME certificate if due (run by ivm-renew.timer).
    Renew {
        /// Renew now even if not due.
        #[arg(long)]
        force: bool,
        #[arg(long)]
        json: bool,
    },
    /// Restore the previous certificate (kept by each ACME installation).
    Rollback,
    /// Verify and install an operator certificate chain and key.
    Import {
        #[arg(long)]
        cert: PathBuf,
        #[arg(long)]
        key: PathBuf,
    },
}

#[derive(Debug, Subcommand)]
pub enum WebAction {
    /// Enable the web panel automatically: public address, port, secret
    /// path, login code and HTTPS. Asks for confirmation unless --yes.
    Enable {
        /// Public IP or domain for the URL (skips automatic detection).
        #[arg(long)]
        host: Option<String>,
        #[arg(long)]
        yes: bool,
        /// Show the installation summary (used by the installer).
        #[arg(long, hide = true)]
        install: bool,
    },
    /// Print the panel URL.
    Url,
    /// Configure and enable the web panel with explicit settings (scripting).
    Setup(Box<WebSetupArgs>),
    /// Disable the web panel. Monitoring continues.
    Disable,
}

#[derive(Debug, clap::Args)]
pub struct WebSetupArgs {
    /// Interface address to bind (an address of this host).
    #[arg(long)]
    pub bind: std::net::IpAddr,
    #[arg(long, default_value_t = 7780)]
    pub port: u16,
    /// IP address or DNS name used in the dashboard URL.
    #[arg(long)]
    pub public_host: String,
    /// Allowed source network (CIDR). Repeat for several.
    #[arg(long = "allow", required = true)]
    pub allow: Vec<ipnet::IpNet>,
    /// Accept exposing the login to the whole Internet.
    #[arg(long)]
    pub allow_internet: bool,
    /// Secret URL path for the panel (8-64 of A-Z a-z 0-9 - _);
    /// `random` generates one. Omit to keep the current path.
    #[arg(long)]
    pub panel_path: Option<String>,
    /// `lab`, `import` or `acme`.
    #[arg(long, value_parser = ["lab", "import", "acme"])]
    pub tls: String,
    /// ACME directory URL (default: Let's Encrypt production).
    #[arg(long)]
    pub acme_directory: Option<String>,
    /// Use the Let's Encrypt staging directory.
    #[arg(long)]
    pub acme_staging: bool,
    /// Accept the ACME CA's terms of service.
    #[arg(long)]
    pub agree_tos: bool,
    /// ACME account contact e-mail (optional).
    #[arg(long)]
    pub contact: Option<String>,
    /// HTTP-01 responder port (public CAs validate on 80).
    #[arg(long, default_value_t = 80)]
    pub acme_http_port: u16,
    /// Extra trust root for the ACME directory (test CAs only).
    #[arg(long)]
    pub acme_ca_root: Option<PathBuf>,
    #[arg(long)]
    pub cert: Option<PathBuf>,
    #[arg(long)]
    pub key: Option<PathBuf>,
    /// Apply without asking for confirmation.
    #[arg(long)]
    pub yes: bool,
}

#[derive(Debug, Subcommand)]
pub enum ConfigAction {
    /// Validate the configuration file and exit.
    Check,
}

/// Write to stdout without panicking if stdout is closed.
pub(crate) fn out(s: &str) {
    let mut o = std::io::stdout().lock();
    let _ = o.write_all(s.as_bytes());
    let _ = o.flush();
}

pub(crate) fn err(s: &str) {
    let _ = writeln!(
        std::io::stderr().lock(),
        "ivm: {}",
        crate::redact::redact(s)
    );
}

pub(crate) fn fail(e: &AppError) -> u8 {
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

    let lang = cli.lang.unwrap_or(Lang::En);
    let Some(command) = cli.command else {
        return crate::menu::run(&config_path, cli.lang);
    };
    match command {
        Command::Menu => crate::menu::run(&config_path, cli.lang),
        Command::Setup => crate::console::setup(&config_path, cli.lang),
        Command::Backup { action } => crate::menu::backup_command(&config_path, action),
        Command::Release { action } => crate::menu::release_command(action),
        Command::Auth {
            action: AuthAction::Reset { custom },
        } => crate::menu::auth_reset(&config_path, lang, custom),
        Command::Tls { action } => crate::menu::tls_command(&config_path, action),
        Command::Web {
            action: WebAction::Setup(a),
        } => crate::menu::web_setup_noninteractive(&config_path, lang, *a),
        Command::Web {
            action: WebAction::Disable,
        } => crate::menu::web_disable(&config_path),
        Command::Web {
            action: WebAction::Enable { host, yes, install },
        } => crate::webpanel::enable(
            &config_path,
            crate::tui::resolve_lang(&config_path, cli.lang),
            crate::webpanel::EnableOpts {
                host,
                assume_yes: yes,
                install,
            },
        ),
        Command::Web {
            action: WebAction::Url,
        } => match crate::config::Config::load(&config_path) {
            Ok(c) if c.web.enabled => {
                out(&format!("{}\n", c.web.url()));
                app::exit::OK
            }
            Ok(_) => {
                err("the web panel is not enabled");
                app::exit::DEGRADED
            }
            Err(e) => fail(&e.into()),
        },
        Command::Language { value } => match value {
            None => {
                out(&format!(
                    "{}\n",
                    match crate::tui::saved_lang(&config_path) {
                        Some(Lang::Fa) => "fa",
                        Some(Lang::En) => "en",
                        None => "unset",
                    }
                ));
                app::exit::OK
            }
            Some(v) => match crate::tui::parse_lang(&v) {
                Some(l) => match crate::tui::save_lang(&config_path, l) {
                    Ok(()) => app::exit::OK,
                    Err(e) => {
                        err(&format!("cannot save the language: {e}"));
                        app::exit::CONFIG
                    }
                },
                None => {
                    err("use en or fa");
                    app::exit::CONFIG
                }
            },
        },
        Command::Diagnose { json } => crate::menu::diagnose(&config_path, json),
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
    let mut engine = match app::Engine::open(cfg) {
        Ok(e) => e,
        Err(e) => {
            tracing::error!(error = %e, "startup failed");
            drop(guard);
            return fail(&e);
        }
    };
    engine.config_path = Some(config_path.to_path_buf());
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
