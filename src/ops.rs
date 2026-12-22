//! Privileged operator actions used by the CLI and the root menu: PIN reset,
//! certificate management, web setup and host service control. None of this
//! runs inside the HTTP process (E02).

use crate::app::AppError;
use crate::auth::{self, pin};
use crate::config::{Config, ConfigError, TlsMode};
use crate::domain::UnixMillis;
use crate::redact::SecretString;
use crate::secrets::MasterKey;
use crate::storage::{Db, OpenMode};
use crate::tls::{self, CertSummary};
use std::path::{Path, PathBuf};

/// Effective user id, read from procfs (no unsafe code needed).
pub fn euid() -> Option<u32> {
    let s = std::fs::read_to_string("/proc/self/status").ok()?;
    s.lines()
        .find_map(|l| l.strip_prefix("Uid:"))
        .and_then(|v| v.split_whitespace().nth(1))
        .and_then(|v| v.parse().ok())
}

/// After root touched files in the state directory (SQLite may create WAL
/// and SHM files), give them back to the state directory's owner so the
/// unprivileged service can still open them.
pub fn restore_ownership(cfg: &Config) {
    use std::os::unix::fs::MetadataExt;
    if euid() != Some(0) {
        return;
    }
    let Ok(meta) = std::fs::metadata(&cfg.paths.state_dir) else {
        return;
    };
    let (uid, gid) = (meta.uid(), meta.gid());
    if uid == 0 {
        return;
    }
    let db = cfg.database_path();
    let mut paths = vec![
        db.clone(),
        db.with_extension("db-wal"),
        db.with_extension("db-shm"),
    ];
    paths.extend(crate::node::files(cfg));
    let tls_dir = cfg.paths.state_dir.join("tls");
    if let Ok(rd) = std::fs::read_dir(&tls_dir) {
        paths.push(tls_dir.clone());
        paths.extend(rd.filter_map(|e| e.ok().map(|e| e.path())));
    }
    for p in paths {
        // Never through a link: only the entry itself is handed over.
        if p.symlink_metadata().is_ok() {
            let _ = std::os::unix::fs::lchown(&p, Some(uid), Some(gid));
        }
    }
}

/// Write the configuration atomically, keeping a `.bak` of the previous one.
pub fn write_config(path: &Path, cfg: &Config) -> Result<(), AppError> {
    use std::io::Write;
    use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
    cfg.validate()?;
    let io = |e: std::io::Error| AppError::Io(format!("cannot write {}: {e}", path.display()));
    let mode = std::fs::metadata(path)
        .map(|m| m.permissions().mode() & 0o777)
        .unwrap_or(0o640);
    if path.exists() {
        std::fs::copy(path, path.with_extension("toml.bak")).map_err(io)?;
    }
    let tmp = path.with_extension("toml.tmp");
    let _ = std::fs::remove_file(&tmp);
    let mut f = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(mode)
        .open(&tmp)
        .map_err(io)?;
    f.write_all(cfg.to_toml().as_bytes()).map_err(io)?;
    f.sync_all().map_err(io)?;
    // Keep group ownership (root:ivm) of the original file.
    if let Ok(m) = std::fs::metadata(path) {
        use std::os::unix::fs::MetadataExt;
        let _ = std::os::unix::fs::chown(&tmp, Some(m.uid()), Some(m.gid()));
    }
    std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(mode)).map_err(io)?;
    std::fs::rename(&tmp, path).map_err(io)
}

#[derive(Debug)]
pub enum NewPin {
    Generated(pin::Pin),
    Custom,
}

/// Replace the PIN verifier: works whether the service runs or not. Revokes
/// all sessions and clears the lockout (A02).
pub fn reset_pin(cfg: &Config, choice: Option<pin::Pin>) -> Result<NewPin, AppError> {
    let pepper = MasterKey::load(&cfg.pepper_path())?;
    let (pin, generated) = match choice {
        Some(p) => (p, false),
        None => (pin::generate()?, true),
    };
    let phc = auth::hash_pin(&pin, &pepper).map_err(|e| AppError::Internal(e.to_string()))?;
    let mut db = Db::open(&cfg.database_path(), OpenMode::ReadWriteMigrate)?;
    auth::set_pin(db.connection_mut(), &phc, "root-cli", UnixMillis::now())
        .map_err(|e| AppError::Internal(e.to_string()))?;
    crate::settings::put(db.connection(), pin::KIND_SETTING, &pin.kind())
        .map_err(|e| AppError::Internal(e.to_string()))?;
    drop(db);
    restore_ownership(cfg);
    Ok(if generated {
        NewPin::Generated(pin)
    } else {
        NewPin::Custom
    })
}

/// Kind of the stored credential (a six-digit code when never recorded).
pub fn credential_kind(cfg: &Config) -> Option<pin::CredentialKind> {
    let db = Db::open(&cfg.database_path(), OpenMode::ReadOnly).ok()?;
    auth::load_verifier(db.connection()).ok()??;
    Some(
        crate::settings::get(db.connection(), pin::KIND_SETTING)
            .ok()
            .flatten()
            .unwrap_or_default(),
    )
}

pub fn pin_is_set(cfg: &Config) -> Result<bool, AppError> {
    let db = Db::open(&cfg.database_path(), OpenMode::ReadWriteMigrate)?;
    let set = auth::load_verifier(db.connection())
        .map_err(|e| AppError::Internal(e.to_string()))?
        .is_some();
    drop(db);
    restore_ownership(cfg);
    Ok(set)
}

/// Read a custom PIN twice from the terminal without echo.
pub fn prompt_custom_pin(prompt1: &str, prompt2: &str) -> Result<pin::Pin, String> {
    let a = SecretString::new(rpassword::prompt_password(prompt1).map_err(|e| e.to_string())?);
    let b = SecretString::new(rpassword::prompt_password(prompt2).map_err(|e| e.to_string())?);
    if a != b {
        return Err("mismatch".into());
    }
    let p = pin::parse(a.expose()).map_err(|e| e.to_string())?;
    pin::check_policy(&p).map_err(|e| e.to_string())?;
    Ok(p)
}

pub fn tls_dir(cfg: &Config) -> PathBuf {
    cfg.paths.state_dir.join("tls")
}

pub fn cert_summary(cfg: &Config) -> Result<CertSummary, tls::TlsError> {
    tls::load_and_verify(
        &cfg.web.cert_path,
        &cfg.web.key_path,
        &cfg.web.public_host,
        UnixMillis::now(),
    )
    .map(|(_, s)| s)
}

/// Generate a restricted lab CA and server certificate for `public_host`.
pub fn tls_lab(cfg: &mut Config) -> Result<tls::LabFiles, AppError> {
    let dir = tls_dir(cfg);
    let files = tls::generate_lab(
        &dir,
        &cfg.web.public_host,
        &cfg.web.cert_path,
        &cfg.web.key_path,
    )
    .map_err(|e| AppError::Internal(e.to_string()))?;
    cfg.web.tls_mode = TlsMode::Lab;
    restore_ownership(cfg);
    Ok(files)
}

/// Re-issue the lab server certificate at two thirds of its life. The CA
/// stays, so browsers and server nodes that trust it notice nothing.
/// `Ok(None)`: not due.
pub fn renew_lab(cfg: &Config, force: bool) -> Result<Option<CertSummary>, AppError> {
    if !force
        && let Ok(s) = cert_summary(cfg)
        && UnixMillis::now().0 < crate::acme::renew_due_at(s.not_before_ms, s.not_after_ms)
    {
        return Ok(None);
    }
    tls_lab(&mut cfg.clone())?;
    cert_summary(cfg)
        .map(Some)
        .map_err(|e| AppError::Internal(e.to_string()))
}

/// The service runs without privileges and cannot open a port below 1024.
/// For such a panel port (443, for example) it gets that single capability
/// through a systemd drop-in; for any other port the drop-in is removed.
pub fn low_port_permission(port: u16) -> Result<(), String> {
    if !ivm_unit_installed() || euid() != Some(0) {
        return Ok(());
    }
    let dir = Path::new("/etc/systemd/system/ivm.service.d");
    let file = dir.join("10-ivm-port.conf");
    let io = |e: std::io::Error| format!("cannot update {}: {e}", file.display());
    let want = "# Written by IVM: the panel port is below 1024.\n[Service]\nCapabilityBoundingSet=CAP_NET_BIND_SERVICE\nAmbientCapabilities=CAP_NET_BIND_SERVICE\n";
    if port < 1024 {
        if std::fs::read_to_string(&file).is_ok_and(|s| s == want) {
            return Ok(());
        }
        std::fs::create_dir_all(dir).map_err(io)?;
        atomic_write(&file, want.as_bytes(), 0o644).map_err(io)?;
    } else {
        if !file.exists() {
            return Ok(());
        }
        std::fs::remove_file(&file).map_err(io)?;
        let _ = std::fs::remove_dir(dir);
    }
    systemctl(&["daemon-reload"]).map(drop)
}

/// Verify an operator certificate for `public_host`, then install copies.
pub fn tls_import(cfg: &mut Config, cert: &Path, key: &Path) -> Result<CertSummary, AppError> {
    let (_, summary) = tls::load_and_verify(cert, key, &cfg.web.public_host, UnixMillis::now())
        .map_err(|e| {
            AppError::Config(ConfigError::Invalid {
                field: "web.cert_path",
                message: e.to_string(),
            })
        })?;
    let dir = tls_dir(cfg);
    let io = |e: std::io::Error| AppError::Io(format!("cannot install certificate: {e}"));
    std::fs::create_dir_all(&dir).map_err(io)?;
    let c = std::fs::read(cert).map_err(io)?;
    let k = zeroize::Zeroizing::new(std::fs::read(key).map_err(io)?);
    atomic_write(&cfg.web.key_path, &k, 0o600).map_err(io)?;
    atomic_write(&cfg.web.cert_path, &c, 0o644).map_err(io)?;
    cfg.web.tls_mode = TlsMode::Import;
    restore_ownership(cfg);
    Ok(summary)
}

fn atomic_write(p: &Path, data: &[u8], mode: u32) -> std::io::Result<()> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    let tmp = p.with_extension("new");
    let _ = std::fs::remove_file(&tmp);
    let mut f = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(mode)
        .open(&tmp)?;
    f.write_all(data)?;
    f.sync_all()?;
    std::fs::rename(&tmp, p)
}

/// Can we bind this address right now? (Detects port conflicts without
/// touching the other service.)
pub fn port_free(bind: std::net::IpAddr, port: u16) -> Result<(), String> {
    std::net::TcpListener::bind((bind, port))
        .map(drop)
        .map_err(|e| e.to_string())
}

// -------------------------------------------------------------- systemd

pub fn systemd_available() -> bool {
    Path::new("/run/systemd/system").exists() && which("systemctl").is_some()
}

/// True when systemd runs here AND the ivm.service unit is installed. A
/// host with systemd but without the unit (development, CI, a container
/// supervising `ivm run` itself) must not get a restart attempt.
/// `ivm.service` is active under systemd.
pub fn service_active() -> bool {
    systemctl(&["is-active", "ivm.service"]).is_ok_and(|s| s.trim() == "active")
}

pub fn ivm_unit_installed() -> bool {
    systemd_available()
        && std::process::Command::new("systemctl")
            .args([
                "list-unit-files",
                "ivm.service",
                "--no-legend",
                "--no-pager",
            ])
            .output()
            .map(|o| String::from_utf8_lossy(&o.stdout).contains("ivm.service"))
            .unwrap_or(false)
}

pub fn which(cmd: &str) -> Option<PathBuf> {
    std::env::var_os("PATH")?
        .to_str()?
        .split(':')
        .map(|d| Path::new(d).join(cmd))
        .find(|p| p.is_file())
}

pub fn systemctl(args: &[&str]) -> Result<String, String> {
    if !systemd_available() {
        return Err(
            "systemd is not running on this host; manage `ivm run` with your service supervisor"
                .into(),
        );
    }
    if args == ["restart", "ivm.service"] {
        // An operator's restart is not a crash: several changes in a row must
        // not reach the unit's start limit and leave the service down.
        let _ = std::process::Command::new("systemctl")
            .args(["reset-failed", "ivm.service"])
            .output();
    }
    let out = std::process::Command::new("systemctl")
        .args(args)
        .output()
        .map_err(|e| e.to_string())?;
    let text =
        String::from_utf8_lossy(&out.stdout).to_string() + &String::from_utf8_lossy(&out.stderr);
    if out.status.success() || args.first() == Some(&"status") {
        Ok(text)
    } else {
        Err(text)
    }
}

pub fn journal(lines: u32) -> Result<String, String> {
    if which("journalctl").is_none() {
        return Err("journalctl is not available".into());
    }
    let out = std::process::Command::new("journalctl")
        .args([
            "-u",
            "ivm.service",
            "-n",
            &lines.to_string(),
            "--no-pager",
            "-o",
            "short-iso",
        ])
        .output()
        .map_err(|e| e.to_string())?;
    // Logs are redacted at the source; redact again in case of foreign lines.
    Ok(crate::redact::redact(&String::from_utf8_lossy(&out.stdout)).into_owned())
}

// --------------------------------------------------------- local HTTPS check

/// Fetch `/api/v1/session` over TLS from the local listener, trusting only
/// the issuer certificates in the configured chain. A pass proves the local
/// path only; reachability from outside needs a test from another network.
pub fn local_https_check(cfg: &Config) -> Result<String, String> {
    use std::io::{Read, Write};
    use std::sync::Arc;
    let (chain, _) =
        tls::load_pem(&cfg.web.cert_path, &cfg.web.key_path).map_err(|e| e.to_string())?;
    // The same rule as a server node: the system roots for a publicly trusted
    // chain, else exactly the topmost certificate of the installed chain.
    let b = rustls::ClientConfig::builder_with_provider(tls::provider())
        .with_safe_default_protocol_versions()
        .map_err(|e| e.to_string())?;
    let client = match tls::pin_for(&chain, &cfg.web.public_host) {
        None => b
            .with_root_certificates(crate::probes::tls_roots())
            .with_no_client_auth(),
        Some(p) => b
            .dangerous()
            .with_custom_certificate_verifier(crate::node::pinned(&p)?)
            .with_no_client_auth(),
    };
    let name = rustls::pki_types::ServerName::try_from(cfg.web.public_host.clone())
        .map_err(|e| e.to_string())?;
    let connect_ip = if cfg.web.bind.is_unspecified() {
        if cfg.web.bind.is_ipv4() {
            std::net::IpAddr::from([127, 0, 0, 1])
        } else {
            std::net::IpAddr::from([0u16, 0, 0, 0, 0, 0, 0, 1])
        }
    } else {
        cfg.web.bind
    };
    let addr = std::net::SocketAddr::new(connect_ip, cfg.web.port);
    let tcp = std::net::TcpStream::connect_timeout(&addr, std::time::Duration::from_secs(5))
        .map_err(|e| format!("connect {addr}: {e}"))?;
    tcp.set_read_timeout(Some(std::time::Duration::from_secs(5)))
        .ok();
    let conn = rustls::ClientConnection::new(Arc::new(client), name).map_err(|e| e.to_string())?;
    let mut s = rustls::StreamOwned::new(conn, tcp);
    let req = format!(
        "GET {}/api/v1/session HTTP/1.1\r\nHost: {}\r\nAccept: application/json\r\nConnection: close\r\n\r\n",
        cfg.web.base_prefix(),
        cfg.web.authority()
    );
    s.write_all(req.as_bytes())
        .map_err(|e| format!("TLS/write: {e}"))?;
    let mut buf = Vec::new();
    let _ = s.read_to_end(&mut buf);
    let text = String::from_utf8_lossy(&buf);
    let status = text.lines().next().unwrap_or("").to_string();
    if status.contains(" 200 ") {
        Ok(status)
    } else {
        Err(format!("unexpected response: {status}"))
    }
}
