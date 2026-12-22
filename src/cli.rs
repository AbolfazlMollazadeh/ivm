//! Command-line interface. `sudo ivm` opens the bilingual root menu; the
//! subcommands below are the scriptable equivalents (I03).

use crate::app::{self, AppError, exit};
use crate::cli_i18n::Lang;
use crate::config::{Config, DEFAULT_CONFIG_PATH, EnvInputs};
use clap::{Parser, Subcommand};
use std::io::Write;
use std::path::PathBuf;
use tokio_util::sync::CancellationToken;

/// The only accepted `--lang` value: the command line and menus are English.
#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
pub enum CliLang {
    En,
}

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
    /// Accepted for compatibility with older scripts; the CLI is English only.
    #[arg(long, global = true, value_enum, hide = true)]
    pub lang: Option<CliLang>,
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
    /// First-run setup wizard: web panel, interval, Telegram (all optional).
    Setup,
    /// Pair this server with a Mother IVM as a server node, show or remove it.
    Node {
        #[command(subcommand)]
        action: NodeAction,
    },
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
pub enum NodeAction {
    /// Pair with a Mother server using the one-time code from Nodes > Connect node.
    Join {
        /// The Mother's panel address, as shown in Connect node.
        #[arg(long)]
        server: String,
        /// SHA-256 of the Mother's own CA certificate (shown in Connect node).
        #[arg(long, value_name = "HEX")]
        ca_sha256: Option<String>,
        /// Read the pairing code from standard input instead of prompting.
        #[arg(long)]
        code_stdin: bool,
    },
    /// Show the pairing and the last heartbeat.
    Status,
    /// Show this node's connection log (starts, failures, recoveries).
    Logs,
    /// Give the pairing files back to the service account and restart it.
    Repair,
    /// Forget the pairing on this server (remove it on the Mother as well).
    Leave,
}

#[derive(Debug, Subcommand)]
pub enum TlsAction {
    /// Show the configured certificate, its names and expiry.
    Show,
    /// Find out why HTTPS or a certificate request fails (changes nothing).
    Check,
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
    /// Renew the ACME certificate, or this server's own one, if due (run by
    /// ivm-renew.timer).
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
        /// Keep the server's own certificate: do not request Let's Encrypt.
        #[arg(long)]
        no_acme: bool,
    },
    /// Print the panel URL.
    Url,
    /// Temporary access without HTTPS, while a certificate problem is repaired.
    Http {
        #[command(subcommand)]
        action: HttpAction,
    },
    /// Configure and enable the web panel with explicit settings (scripting).
    Setup(Box<WebSetupArgs>),
    /// Disable the web panel. Monitoring continues.
    Disable,
}

#[derive(Debug, Subcommand)]
pub enum HttpAction {
    /// Open the panel over HTTP for a limited time: on 127.0.0.1 only, for an
    /// SSH tunnel, unless --public is given.
    On {
        /// Port (default: the first free one from 7781).
        #[arg(long)]
        port: Option<u16>,
        /// Ends by itself after this many minutes (at most 1440).
        #[arg(long, default_value_t = 60)]
        minutes: u32,
        /// Listen on the public address. NOT encrypted: the login code can be
        /// read on the way.
        #[arg(long)]
        public: bool,
        /// Confirm the risk of --public without a question.
        #[arg(long, requires = "public")]
        accept_risk: bool,
    },
    /// End the temporary access now.
    Off,
    /// Show whether it is on.
    Status,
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

    let lang = Lang::En;
    let Some(command) = cli.command else {
        return crate::menu::run(&config_path);
    };
    match command {
        Command::Menu => crate::menu::run(&config_path),
        Command::Setup => crate::console::setup(&config_path),
        Command::Node { action } => node_command(&config_path, action),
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
            action: WebAction::Http { action },
        } => crate::access::http_command(&config_path, action),
        Command::Web {
            action: WebAction::Disable,
        } => crate::menu::web_disable(&config_path),
        Command::Web {
            action:
                WebAction::Enable {
                    host,
                    yes,
                    install,
                    no_acme,
                },
        } => crate::webpanel::enable(
            &config_path,
            Lang::En,
            crate::webpanel::EnableOpts {
                host,
                assume_yes: yes,
                install,
                acme: !no_acme,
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

fn node_command(config_path: &std::path::Path, action: NodeAction) -> u8 {
    let cfg = match Config::load(config_path) {
        Ok(c) => c,
        Err(e) => return fail(&e.into()),
    };
    let open_db = || {
        crate::storage::Db::open(
            &cfg.database_path(),
            crate::storage::OpenMode::ReadWriteMigrate,
        )
        .map_err(|e| e.to_string())
    };
    match action {
        NodeAction::Status => {
            match crate::node::load(&cfg) {
                Err(e) => {
                    err(&e);
                    return exit::DEGRADED;
                }
                Ok(None) => out("This server is not paired with a Mother server.\n"),
                Ok(Some(n)) => {
                    let st = crate::node::status(&cfg).unwrap_or_default();
                    let when = |t: Option<i64>| {
                        t.map(|t| crate::domain::UnixMillis(t).to_rfc3339())
                            .unwrap_or_else(|| "never".into())
                    };
                    out(&format!(
                        "Server node \"{}\" (id {}) of the Mother server.\n  Certificate: {}\n  Last heartbeat: {}\n  Checks assigned: {}\n",
                        n.name,
                        n.id,
                        if n.ca_sha256.is_some() {
                            "pinned Mother CA"
                        } else {
                            "publicly trusted"
                        },
                        when(st.last_ok_ms),
                        st.checks
                    ));
                    if let Some(e) = st.last_error {
                        out(&format!("  Last error ({}): {e}\n", when(st.last_error_ms)));
                    }
                    if !crate::node::misowned(&cfg).is_empty() {
                        err(
                            "the service account cannot read the pairing files; run: sudo ivm node repair",
                        );
                        return exit::DEGRADED;
                    }
                }
            }
            exit::OK
        }
        NodeAction::Logs => {
            let st = crate::node::status(&cfg).unwrap_or_default();
            if st.events.is_empty() {
                out("No node connection events are recorded on this server.\n");
            }
            for e in &st.events {
                out(&format!(
                    "{}  {:<9}  {}\n",
                    crate::domain::UnixMillis(e.at_ms).to_rfc3339(),
                    e.kind,
                    e.detail.as_deref().unwrap_or("")
                ));
            }
            out("Service log: journalctl -u ivm.service -n 100 --no-pager\n");
            exit::OK
        }
        NodeAction::Repair => {
            if crate::ops::euid() != Some(0) {
                err("run: sudo ivm node repair");
                return exit::CONFIG;
            }
            let bad = crate::node::misowned(&cfg);
            crate::ops::restore_ownership(&cfg);
            for p in &bad {
                out(&format!("Repaired the owner of {}\n", p.display()));
            }
            if !crate::node::misowned(&cfg).is_empty() {
                err("the owner of the pairing files could not be changed");
                return exit::INTERNAL;
            }
            match crate::node::load(&cfg) {
                Ok(Some(_)) => {}
                Ok(None) => {
                    out("This server is not paired with a Mother server.\n");
                    return exit::OK;
                }
                Err(e) => {
                    err(&e);
                    return exit::DEGRADED;
                }
            }
            let since = crate::domain::UnixMillis::now().0;
            restart_note();
            first_heartbeat(&cfg, since)
        }
        NodeAction::Leave => {
            if crate::ops::euid() != Some(0) {
                err("run: sudo ivm node leave");
                return exit::CONFIG;
            }
            let db = match open_db() {
                Ok(d) => d,
                Err(e) => {
                    err(&e);
                    return exit::CONFIG;
                }
            };
            let left = crate::node::leave(&cfg, &db);
            drop(db);
            crate::ops::restore_ownership(&cfg);
            match left {
                Ok(true) => {
                    out(
                        "Pairing removed on this server. Remove the node on the Mother as well (Nodes > the node > Remove).\n",
                    );
                    restart_note();
                    exit::OK
                }
                Ok(false) => {
                    out("This server was not paired.\n");
                    exit::OK
                }
                Err(e) => {
                    err(&e);
                    exit::INTERNAL
                }
            }
        }
        NodeAction::Join {
            server,
            ca_sha256,
            code_stdin,
        } => {
            if crate::ops::euid() != Some(0) {
                err("run: sudo ivm node join --server ...");
                return exit::CONFIG;
            }
            let code = if code_stdin {
                let mut s = String::new();
                let _ = std::io::stdin().read_line(&mut s);
                s
            } else {
                match rpassword::prompt_password("One-time pairing code (hidden): ") {
                    Ok(s) => s,
                    Err(e) => {
                        err(&format!("cannot read the code: {e}"));
                        return exit::CONFIG;
                    }
                }
            };
            let key = match crate::secrets::MasterKey::load(&cfg.key_path()) {
                Ok(k) => k,
                Err(e) => {
                    err(&format!("master key unavailable ({e}); run: sudo ivm init"));
                    return exit::CONFIG;
                }
            };
            let mut db = match open_db() {
                Ok(d) => d,
                Err(e) => {
                    err(&e);
                    return exit::CONFIG;
                }
            };
            let rt = match tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
            {
                Ok(r) => r,
                Err(e) => {
                    err(&e.to_string());
                    return exit::INTERNAL;
                }
            };
            let joined = rt.block_on(crate::node::join(
                &cfg,
                &mut db,
                &key,
                &server,
                ca_sha256.as_deref(),
                &code,
            ));
            // Root opened the database: hand it back before the service starts.
            drop(db);
            crate::ops::restore_ownership(&cfg);
            match joined {
                Ok(n) => {
                    out(&format!(
                        "Paired as \"{}\". This server now reports its resources and runs the network checks the Mother assigns to it.\n",
                        n.name
                    ));
                    let since = crate::domain::UnixMillis::now().0;
                    restart_note();
                    first_heartbeat(&cfg, since)
                }
                Err(e) => {
                    err(&format!("pairing failed: {e}. Nothing was changed."));
                    exit::DEGRADED
                }
            }
        }
    }
}

/// Wait for the first heartbeat after `since`, so a pairing that cannot work
/// is noticed here and not later on the Mother. Only with the service.
fn first_heartbeat(cfg: &Config, since: i64) -> u8 {
    if !crate::ops::ivm_unit_installed() {
        return exit::OK;
    }
    out("Waiting for the first heartbeat ...\n");
    for _ in 0..30 {
        std::thread::sleep(std::time::Duration::from_secs(1));
        let st = crate::node::status(cfg).unwrap_or_default();
        if st.last_ok_ms.is_some_and(|t| t >= since) {
            out("Connected: the Mother server accepted the first heartbeat.\n");
            return exit::OK;
        }
        if st.last_error_ms.is_some_and(|t| t >= since)
            && let Some(e) = st.last_error
        {
            err(&format!(
                "paired, but the first heartbeat failed: {e}. The service keeps retrying; check: sudo ivm node logs"
            ));
            return exit::DEGRADED;
        }
    }
    err(
        "paired, but no heartbeat was sent within 30 seconds; check: sudo ivm node logs and journalctl -u ivm.service -n 50",
    );
    exit::DEGRADED
}

/// Restart the local IVM service so the node loop starts or stops.
fn restart_note() {
    if crate::ops::ivm_unit_installed() {
        match crate::ops::systemctl(&["restart", "ivm.service"]) {
            Ok(_) => out("Restarted ivm.service.\n"),
            Err(e) => err(&format!("restart ivm.service yourself ({e})")),
        }
    } else {
        out("Restart `ivm run` to apply.\n");
    }
}
