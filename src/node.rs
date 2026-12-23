//! This server as a paired "server node" of a Mother IVM (agent side).
//!
//! `ivm node join` uses a one-time pairing code once and stores the agent
//! token sealed with this host's master key. `ivm run` then sends a heartbeat
//! every 30 s: a resource summary and the results of the network checks the
//! Mother assigned, running those checks here with the same probes and
//! address policy as the Mother. The node only connects out; it accepts no
//! commands and never sends configuration, credentials or subscription data.
//!
//! TLS: with `--ca-sha256` the node trusts exactly that CA (the Mother's lab
//! CA, which the Mother sends in its chain); certificate and host-name checks
//! stay in force. Without it the system roots apply (a trusted certificate).

use crate::agents::{AgentResult, Assignment, Heartbeat, HeartbeatReply, JoinReply, Metrics};
use crate::config::Config;
use crate::domain::UnixMillis;
use crate::panels::PanelError;
use crate::panels::http::{Allowed, Body, Client, Origin};
use crate::probes::Family;
use crate::redact::SecretString;
use crate::secrets::{MasterKey, SecretStore};
use crate::storage::Db;
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::{CertificateError, DigitallySignedStruct, SignatureScheme};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio_util::sync::CancellationToken;

pub const SECRET_ID: &str = "node.agent_token";
const PURPOSE: &str = "server node token";
const MAX_BUFFER: usize = 500;

static OPS: &[Allowed] = &[
    Allowed {
        method: "POST",
        path: "agent/v1/join",
        semantics: "use a one-time pairing code",
    },
    Allowed {
        method: "POST",
        path: "agent/v1/heartbeat",
        semantics: "report resources and check results",
    },
];

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct NodeConfig {
    pub server: String,
    pub id: i64,
    pub name: String,
    pub ca_sha256: Option<String>,
    pub joined_ms: i64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct NodeStatus {
    pub last_ok_ms: Option<i64>,
    pub last_error: Option<String>,
    pub last_error_ms: Option<i64>,
    pub checks: usize,
    /// Connection log of this node, oldest first (state changes only, never
    /// secrets). Read with `ivm node logs`.
    #[serde(default)]
    pub events: VecDeque<NodeEvent>,
}

const MAX_EVENTS: usize = 100;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct NodeEvent {
    pub at_ms: i64,
    /// started | connected | failed | recovered | stopped
    pub kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

impl NodeStatus {
    /// Record a state change; a repeated failure with the same cause is
    /// logged once, so an outage does not push the history out.
    fn log(&mut self, kind: &str, detail: Option<String>) {
        let detail = detail.map(|d| crate::redact::redact(&d).into_owned());
        if kind == "failed"
            && self
                .events
                .back()
                .is_some_and(|e| e.kind == kind && e.detail == detail)
        {
            return;
        }
        self.events.push_back(NodeEvent {
            at_ms: UnixMillis::now().0,
            kind: kind.into(),
            detail,
        });
        while self.events.len() > MAX_EVENTS {
            self.events.pop_front();
        }
    }
}

pub fn path(cfg: &Config) -> PathBuf {
    cfg.paths.state_dir.join("node.json")
}

fn status_path(cfg: &Config) -> PathBuf {
    cfg.paths.state_dir.join("node-status.json")
}

/// The pairing of this server. `Ok(None)` means not paired; a pairing that
/// exists but cannot be read is an error, never "not paired".
pub fn load(cfg: &Config) -> Result<Option<NodeConfig>, String> {
    let p = path(cfg);
    let raw = match std::fs::read(&p) {
        Ok(r) => r,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => {
            return Err(format!(
                "cannot read {} ({e}); run: sudo ivm node repair",
                p.display()
            ));
        }
    };
    serde_json::from_slice(&raw).map(Some).map_err(|_| {
        format!(
            "{} is damaged; pair this server again with sudo ivm node join",
            p.display()
        )
    })
}

/// Pairing files that do not belong to the owner of the state directory:
/// the unprivileged service cannot open them.
pub fn misowned(cfg: &Config) -> Vec<PathBuf> {
    use std::os::unix::fs::MetadataExt;
    let Ok(dir) = std::fs::metadata(&cfg.paths.state_dir) else {
        return Vec::new();
    };
    files(cfg)
        .into_iter()
        .filter(|p| std::fs::metadata(p).is_ok_and(|m| m.uid() != dir.uid()))
        .collect()
}

/// Files of the pairing in the state directory.
pub fn files(cfg: &Config) -> Vec<PathBuf> {
    vec![path(cfg), status_path(cfg)]
}

pub fn status(cfg: &Config) -> Option<NodeStatus> {
    serde_json::from_slice(&std::fs::read(status_path(cfg)).ok()?).ok()
}

fn write_private(p: &std::path::Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
    let tmp = p.with_extension("tmp");
    let _ = std::fs::remove_file(&tmp);
    {
        let mut f = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&tmp)?;
        // `sudo ivm node join` runs as root, the service does not: the file
        // stays private (0600) and belongs to the state directory's owner.
        if crate::ops::euid() == Some(0)
            && let Some(dir) = p.parent()
        {
            let m = std::fs::metadata(dir)?;
            std::os::unix::fs::fchown(&f, Some(m.uid()), Some(m.gid()))?;
        }
        std::io::Write::write_all(&mut f, bytes)?;
        f.sync_all()?;
    }
    std::fs::rename(&tmp, p)
}

fn parse_pin(s: &str) -> Result<[u8; 32], String> {
    let h: String = s
        .trim()
        .trim_start_matches("sha256:")
        .chars()
        .filter(|c| *c != ':')
        .collect();
    if h.len() != 64 || !h.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("--ca-sha256 must be 64 hexadecimal characters".into());
    }
    let mut out = [0u8; 32];
    for (i, o) in out.iter_mut().enumerate() {
        *o = u8::from_str_radix(&h[2 * i..2 * i + 2], 16).map_err(|e| e.to_string())?;
    }
    Ok(out)
}

/// Trusts exactly one certificate, identified by its SHA-256, which the server
/// presents: normally its CA, verified by WebPKI as the only root (signature,
/// validity, host name). A Mother with a single self-signed certificate has no
/// CA to present; then the server certificate itself must be the pinned one,
/// and its validity and host name are checked here.
#[derive(Debug)]
struct PinnedAnchor {
    pin: [u8; 32],
    provider: Arc<rustls::crypto::CryptoProvider>,
}

impl ServerCertVerifier for PinnedAnchor {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        intermediates: &[CertificateDer<'_>],
        server_name: &ServerName<'_>,
        ocsp: &[u8],
        now: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        if Sha256::digest(end_entity.as_ref())[..] == self.pin {
            let bad = |e| rustls::Error::InvalidCertificate(e);
            use x509_parser::prelude::*;
            let (_, x) = X509Certificate::from_der(end_entity.as_ref())
                .map_err(|_| bad(CertificateError::BadEncoding))?;
            let t = i64::try_from(now.as_secs()).unwrap_or(i64::MAX);
            if t < x.validity().not_before.timestamp() {
                return Err(bad(CertificateError::NotValidYet));
            }
            if t >= x.validity().not_after.timestamp() {
                return Err(bad(CertificateError::Expired));
            }
            rustls::client::verify_server_name(
                &rustls::server::ParsedCertificate::try_from(end_entity)?,
                server_name,
            )?;
            return Ok(ServerCertVerified::assertion());
        }
        let anchor = intermediates
            .iter()
            .find(|c| Sha256::digest(c.as_ref())[..] == self.pin)
            .ok_or(rustls::Error::InvalidCertificate(
                CertificateError::UnknownIssuer,
            ))?;
        let mut roots = rustls::RootCertStore::empty();
        roots
            .add(anchor.clone().into_owned())
            .map_err(|e| rustls::Error::General(e.to_string()))?;
        rustls::client::WebPkiServerVerifier::builder_with_provider(
            Arc::new(roots),
            self.provider.clone(),
        )
        .build()
        .map_err(|e| rustls::Error::General(e.to_string()))?
        .verify_server_cert(end_entity, intermediates, server_name, ocsp, now)
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls12_signature(
            message,
            cert,
            dss,
            &self.provider.signature_verification_algorithms,
        )
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls13_signature(
            message,
            cert,
            dss,
            &self.provider.signature_verification_algorithms,
        )
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.provider
            .signature_verification_algorithms
            .supported_schemes()
    }
}

/// Verifier that trusts exactly the certificate with this SHA-256.
pub fn pinned(pin: &str) -> Result<Arc<dyn ServerCertVerifier>, String> {
    Ok(Arc::new(PinnedAnchor {
        pin: parse_pin(pin)?,
        provider: crate::tls::provider(),
    }))
}

fn client(server: &str, pin: Option<&str>) -> Result<Client, String> {
    let origin = Origin::parse(server).map_err(|e| e.to_string())?;
    let mut c = match pin {
        Some(p) => {
            let tls = rustls::ClientConfig::builder_with_provider(crate::tls::provider())
                .with_safe_default_protocol_versions()
                .map_err(|e| e.to_string())?
                .dangerous()
                .with_custom_certificate_verifier(pinned(p)?)
                .with_no_client_auth();
            Client::with_tls(origin, Arc::new(tls), OPS)
        }
        None => Client::new(origin, None, OPS).map_err(|e| e.to_string())?,
    };
    // The Mother address is the operator's own choice (it may be private).
    c.allow_private = vec![
        "0.0.0.0/0".parse().expect("net"),
        "::/0".parse().expect("net"),
    ];
    c.origin_header = Some(mother_origin(server));
    Ok(c)
}

/// `https://host:port` of the server URL (the Mother's CSRF guard wants it).
fn mother_origin(server: &str) -> String {
    let rest = server.trim().trim_start_matches("https://");
    let auth = rest.split('/').next().unwrap_or(rest);
    if auth.contains(':') && !auth.ends_with(']') {
        format!("https://{}", auth.to_ascii_lowercase())
    } else {
        format!("https://{}:443", auth.to_ascii_lowercase())
    }
}

fn explain(e: &PanelError, pinned: bool) -> String {
    match e {
        PanelError::Certificate(c) => {
            let what = match (c.as_str(), pinned) {
                ("cert_expired", _) => {
                    "it has expired. On the Mother run: sudo ivm tls renew --force, then sudo ivm tls check"
                }
                ("cert_not_yet_valid", _) => {
                    "it is not valid yet, so the clock of one server is wrong. Compare `date -u` on both, then try again"
                }
                ("cert_name_mismatch", _) => {
                    "it was issued for another address. On the Mother run: sudo ivm tls check"
                }
                (_, true) => {
                    "it does not match the fingerprint of this pairing: the Mother's certificate was replaced since, or something between the servers intercepts the connection. Create a new command on the Mother (Nodes > Connect node, or Reconnect on the node) and run it here; if that fails too, run on the Mother: sudo ivm tls check"
                }
                (_, false) => {
                    "it is not issued by an authority this server trusts. Create a new command on the Mother (Nodes > Connect node) and run it here; if that fails too, update the ca-certificates package here and run on the Mother: sudo ivm tls check"
                }
            };
            format!("the Mother server's certificate was not accepted ({c}): {what}")
        }
        PanelError::Timeout => "the Mother server did not answer in time".into(),
        PanelError::Transport(t) => format!("cannot reach the Mother server ({t})"),
        other => other.to_string(),
    }
}

fn hostname() -> String {
    crate::linux::hostname(std::path::Path::new("/proc")).unwrap_or_default()
}

/// Pair this server with a Mother. The code is used once.
pub async fn join(
    cfg: &Config,
    db: &mut Db,
    key: &MasterKey,
    server: &str,
    pin: Option<&str>,
    code: &str,
) -> Result<NodeConfig, String> {
    let server = server.trim().trim_end_matches('/').to_string();
    let mut c = client(&server, pin)?;
    let body = serde_json::json!({
        "code": crate::agents::normalize_code(code),
        "hostname": hostname(),
        "version": env!("CARGO_PKG_VERSION"),
    });
    let r = c
        .send("POST", "agent/v1/join", Body::Value(body))
        .await
        .map_err(|e| match e {
            PanelError::Throttled => "too many attempts; wait a few minutes and try again".into(),
            e => explain(&e, pin.is_some()),
        })?;
    match r.status.as_u16() {
        200 => {}
        401 => {
            return Err(
                "the code is wrong, already used or expired; create a new one under Nodes > Connect node"
                    .into(),
            );
        }
        403 | 421 => {
            return Err(
                "the Mother server refused the request; check that the server address is copied exactly"
                    .into(),
            );
        }
        404 => return Err("no IVM Mother server at this address (check the secret path)".into()),
        s => return Err(format!("the Mother server answered HTTP {s}")),
    }
    let reply: JoinReply = serde_json::from_slice(&r.body).map_err(|_| "unexpected answer")?;
    let store = SecretStore { key };
    let previous = store.get(db, SECRET_ID).ok();
    store
        .put(db, SECRET_ID, PURPOSE, &SecretString::new(&reply.token))
        .map_err(|e| e.to_string())?;
    let nc = NodeConfig {
        server,
        id: reply.id,
        name: reply.name,
        ca_sha256: pin.map(|p| p.trim().to_ascii_lowercase()),
        joined_ms: UnixMillis::now().0,
    };
    if let Err(e) = write_private(
        &path(cfg),
        &serde_json::to_vec_pretty(&nc).unwrap_or_default(),
    ) {
        // Settings and token belong together: keep an earlier pairing whole.
        if let Some(t) = previous {
            let _ = store.put(db, SECRET_ID, PURPOSE, &t);
        }
        return Err(format!("cannot save the node settings: {e}"));
    }
    let _ = std::fs::remove_file(status_path(cfg));
    Ok(nc)
}

/// Forget the pairing locally. The Mother keeps the node until it is removed
/// there (Nodes > the node > Remove).
pub fn leave(cfg: &Config, db: &Db) -> Result<bool, String> {
    let had = path(cfg).exists();
    let _ = std::fs::remove_file(path(cfg));
    let _ = std::fs::remove_file(status_path(cfg));
    db.connection()
        .execute("DELETE FROM secrets WHERE id = ?1", [SECRET_ID])
        .map_err(|e| e.to_string())?;
    Ok(had)
}

// ------------------------------------------------------------------ metrics

pub fn summarize(ms: &[crate::linux::host::Metric], uptime_s: Option<u64>) -> Metrics {
    let get = |k: &str, subj: &str| {
        ms.iter()
            .find(|m| m.kind == k && m.subject == subj)
            .and_then(|m| m.value.as_ref().ok().copied())
    };
    let net = |k: &str| {
        let phys: Vec<f64> = ms
            .iter()
            .filter(|m| m.kind == k && m.subject.ends_with("|physical"))
            .filter_map(|m| m.value.as_ref().ok().copied())
            .collect();
        (!phys.is_empty()).then(|| phys.iter().sum())
    };
    let swap = match (
        get("host.swap.used", "swap"),
        get("host.swap.total", "swap"),
    ) {
        (Some(u), Some(t)) if t > 0.0 => Some(u / t * 100.0),
        (_, Some(0.0)) => Some(0.0),
        _ => None,
    };
    Metrics {
        cpu_pct: get("host.cpu.util", "cpu"),
        mem_pct: get("host.mem.available_pct", "memory")
            .or_else(|| {
                ms.iter()
                    .find(|m| m.kind == "host.mem.available_pct")
                    .and_then(|m| m.value.as_ref().ok().copied())
            })
            .map(|a| (100.0 - a).clamp(0.0, 100.0)),
        disk_pct: get("host.fs.used_pct", "/"),
        swap_pct: swap,
        load1: get("host.load.1m", "load"),
        rx_bps: net("host.net.rx_bps"),
        tx_bps: net("host.net.tx_bps"),
        uptime_s,
        extra: crate::linux::host::stack::extra(ms),
    }
}

// ------------------------------------------------------------------ runner

type Task = std::pin::Pin<Box<dyn Future<Output = crate::diagnose::TaskResult> + Send>>;

enum HbError {
    Revoked,
    Other(String),
}

/// `c` lives as long as the node: a kept TLS session makes every report
/// after the first one much cheaper for both servers.
async fn send_heartbeat(
    c: &mut Client,
    pinned: bool,
    hb: &Heartbeat,
) -> Result<HeartbeatReply, HbError> {
    let v = serde_json::to_value(hb).map_err(|e| HbError::Other(e.to_string()))?;
    let r = c
        .send("POST", "agent/v1/heartbeat", Body::Value(v))
        .await
        .map_err(|e| HbError::Other(explain(&e, pinned)))?;
    match r.status.as_u16() {
        200 => serde_json::from_slice(&r.body)
            .map_err(|_| HbError::Other("unexpected heartbeat answer".into())),
        401 => Err(HbError::Revoked),
        s => Err(HbError::Other(format!(
            "the Mother server answered HTTP {s}"
        ))),
    }
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Read the pairing and its sealed token.
fn credentials(
    cfg: &Config,
    db: &Mutex<Db>,
    key: &MasterKey,
) -> Result<Option<(NodeConfig, SecretString)>, String> {
    let Some(nc) = load(cfg)? else {
        return Ok(None);
    };
    let token = SecretStore { key }
        .get(&lock(db), SECRET_ID)
        .map_err(|e| format!("server node token unavailable ({e}); run: sudo ivm node join"))?;
    Ok(Some((nc, token)))
}

/// Whether this server only reports to a Mother: paired, no web panel, and
/// nothing of its own to watch or tell. Then the local history would have no
/// reader. Anything unreadable counts as "no".
pub fn reports_only(cfg: &Config, db: &Mutex<Db>) -> bool {
    !cfg.web.enabled
        && matches!(load(cfg), Ok(Some(_)))
        && lock(db)
            .connection()
            .query_row(
                "SELECT NOT EXISTS(SELECT 1 FROM targets) AND NOT EXISTS(SELECT 1 FROM panels)
                    AND NOT EXISTS(SELECT 1 FROM subscriptions) AND NOT EXISTS(SELECT 1 FROM agents)
                    AND NOT EXISTS(SELECT 1 FROM settings WHERE key = 'telegram')",
                [],
                |r| r.get(0),
            )
            .unwrap_or(false)
}

/// Start the node loop when this server is paired. `None` otherwise. A
/// pairing that cannot be read is reported and retried, so repairing it does
/// not need a restart.
pub fn spawn(
    cfg: &Config,
    db: Arc<Mutex<Db>>,
    key: Arc<MasterKey>,
    shutdown: CancellationToken,
) -> Option<tokio::task::JoinHandle<()>> {
    let first = match credentials(cfg, &db, &key) {
        Ok(None) => return None,
        Ok(Some(c)) => Some(c),
        Err(e) => {
            tracing::error!(error = %e, "server node cannot start; retrying");
            None
        }
    };
    let cfg = cfg.clone();
    Some(tokio::spawn(async move {
        let mut ready = first;
        while ready.is_none() {
            tokio::select! {
                () = shutdown.cancelled() => return,
                () = tokio::time::sleep(Duration::from_secs(10)) => {}
            }
            match credentials(&cfg, &db, &key) {
                Ok(None) => return,
                Ok(c) => ready = c,
                Err(_) => {}
            }
        }
        if let Some((nc, token)) = ready {
            tracing::info!(node = nc.id, "server node: reporting to the Mother server");
            run(cfg, nc, token, shutdown).await;
        }
    }))
}

/// Start what is due; results wait in `buffer` for the next report.
fn start_checks(
    runner: &Arc<crate::checks::Runner>,
    checks: &[Assignment],
    buffer: &Arc<Mutex<VecDeque<AgentResult>>>,
) {
    let items = checks
        .iter()
        .map(|a| crate::checks::Item {
            id: a.id,
            interval_s: a.interval_s,
            families: a.families,
            spec: a.spec(),
        })
        .collect();
    let store = buffer.clone();
    runner.start(items, UnixMillis::now(), move |f| {
        let mut b = lock(&store);
        if b.len() >= MAX_BUFFER {
            b.pop_front();
        }
        // The start names the slot; the end could already be in the next.
        b.push_back(AgentResult::from_check(f.id, f.started.0, &f.result));
    });
}

async fn run(cfg: Config, nc: NodeConfig, token: SecretString, shutdown: CancellationToken) {
    let proc = std::path::Path::new("/proc");
    let mut collector = crate::linux::host::HostCollector::new(proc, std::path::Path::new("/sys"))
        .stack_period(Duration::ZERO);
    let boot = crate::linux::uptime::collect(proc)
        .ok()
        .and_then(|u| u.boot_id);
    let _ = collector.collect(Instant::now(), boot.as_deref());
    let pinned = nc.ca_sha256.is_some();
    let mut mother = match client(&nc.server, nc.ca_sha256.as_deref()) {
        Ok(c) => c,
        Err(e) => {
            tracing::error!(error = %e, "server node cannot start; run: sudo ivm node join");
            return;
        }
    };
    mother.bearer = Some(token);
    let mut checks: Vec<Assignment> = Vec::new();
    let runner = crate::checks::Runner::new(shutdown.clone());
    let mut extended = false;
    // Diagnoses by id: running ones can be stopped, finished ones wait here
    // until the Mother has them.
    let mut tasks: std::collections::HashMap<i64, CancellationToken> = Default::default();
    let (done_tx, mut done_rx) = tokio::sync::mpsc::unbounded_channel();
    let mut done: Vec<crate::diagnose::TaskResult> = Vec::new();
    // "Test now": checks whose next result is reported at once.
    let mut awaited: Vec<i64> = Vec::new();
    let buffer: Arc<Mutex<VecDeque<AgentResult>>> = Arc::default();
    let mut next_hb = Instant::now() + Duration::from_secs(1);
    let mut backoff = Duration::from_secs(5);
    let mut st = status(&cfg).unwrap_or_default();
    // The run before this one did not log its stop: it was killed or crashed.
    let mut life = crate::agents::LifeSigns {
        crashed: st.events.back().is_some_and(|e| e.kind != "stopped"),
        ..Default::default()
    };
    st.log("started", None);
    let mut failing: Option<bool> = None;
    loop {
        tokio::select! {
            () = shutdown.cancelled() => {
                if extended {
                    // So that the Mother knows it from a failure.
                    let hb = Heartbeat {
                        hostname: hostname(),
                        version: env!("CARGO_PKG_VERSION").into(),
                        metrics: Default::default(),
                        results: lock(&buffer).drain(..).collect(),
                        done: Vec::new(),
                        life: Some(crate::agents::LifeSigns {
                            time_ms: UnixMillis::now().0,
                            stopping: true,
                            ..life.clone()
                        }),
                    };
                    let bye = send_heartbeat(&mut mother, pinned, &hb);
                    let _ = tokio::time::timeout(Duration::from_millis(1500), bye).await;
                }
                st.log("stopped", None);
                let _ = write_private(
                    &status_path(&cfg),
                    &serde_json::to_vec(&st).unwrap_or_default(),
                );
                break;
            }
            () = tokio::time::sleep(Duration::from_secs(1)) => {}
        }
        start_checks(&runner, &checks, &buffer);
        while let Ok(r) = done_rx.try_recv() {
            done.push(r);
            // Someone waits for this one.
            if failing == Some(false) {
                next_hb = Instant::now();
            }
        }
        if failing == Some(false) && !awaited.is_empty() {
            let b = lock(&buffer);
            let before = awaited.len();
            awaited.retain(|id| !b.iter().any(|r| r.target_id == *id));
            if awaited.len() < before {
                next_hb = Instant::now();
            }
        }
        if Instant::now() < next_hb {
            continue;
        }
        let uptime = crate::linux::uptime::collect(proc)
            .ok()
            .map(|u| u.uptime_secs.max(0.0) as u64);
        let metrics = summarize(&collector.collect(Instant::now(), boot.as_deref()), uptime);
        let mut metrics = metrics;
        let mut results: Vec<AgentResult> = lock(&buffer).drain(..).collect();
        if !extended {
            metrics.extra.clear();
            for r in &mut results {
                r.facts.clear();
            }
        } else if let Some(ms) = mother.take_rtt_ms() {
            // Measured by the report before this one.
            metrics.extra.insert(crate::agents::RTT.into(), ms);
        }
        let hb = Heartbeat {
            hostname: hostname(),
            version: env!("CARGO_PKG_VERSION").into(),
            metrics,
            results,
            done: if extended { done.clone() } else { Vec::new() },
            life: extended.then(|| {
                life.time_ms = UnixMillis::now().0;
                life.clone()
            }),
        };
        // Checks go on while the Mother takes its time or cannot be reached.
        let reply = {
            let send = send_heartbeat(&mut mother, pinned, &hb);
            tokio::pin!(send);
            loop {
                tokio::select! {
                    r = &mut send => break r,
                    () = tokio::time::sleep(Duration::from_secs(1)) => start_checks(&runner, &checks, &buffer),
                }
            }
        };
        match reply {
            Ok(reply) => {
                if hb.life.is_some() {
                    life = Default::default();
                }
                extended = reply.features.iter().any(|f| f == crate::agents::EXTENDED);
                checks = reply.checks;
                awaited.retain(|id| checks.iter().any(|c| c.id == *id));
                next_hb = Instant::now()
                    + Duration::from_secs(u64::from(reply.interval_s.clamp(10, 300)));
                for id in &hb.done {
                    done.retain(|d| d.id != id.id);
                    tasks.remove(&id.id);
                }
                for id in reply.run_now.iter().take(50) {
                    runner.forget(*id);
                    if !awaited.contains(id) {
                        awaited.push(*id);
                    }
                }
                tasks.retain(|id, stop| {
                    let wanted = reply.tasks.iter().any(|t| t.id == *id);
                    if !wanted {
                        stop.cancel();
                    }
                    wanted
                });
                for t in reply.tasks.into_iter().take(10) {
                    let start = |work: Task| {
                        let stop = shutdown.child_token();
                        let (tx, token) = (done_tx.clone(), stop.clone());
                        tokio::spawn(async move {
                            tokio::select! {
                                () = token.cancelled() => {}
                                r = work => { let _ = tx.send(r); }
                            }
                        });
                        stop
                    };
                    if tasks.contains_key(&t.id) {
                        continue;
                    }
                    if let Some(tool) = t.tool {
                        // The node judges the destination by its own monitors
                        // and keeps its own limit.
                        let known = checks.iter().map(|c| c.host.clone()).collect();
                        let work: Task = if crate::diagnose::tools::admit(b"mother") {
                            Box::pin(crate::diagnose::tool(t.id, tool, known))
                        } else {
                            Box::pin(std::future::ready(crate::diagnose::TaskResult {
                                id: t.id,
                                report: Err("too many tests on this node in one minute".into()),
                            }))
                        };
                        tasks.insert(t.id, start(work));
                        continue;
                    }
                    // Only what this node measures anyway.
                    let own = checks.iter().find(|c| c.id == t.target);
                    let Some(a) = own.cloned() else { continue };
                    let work: Task = Box::pin(async move {
                        let f = if t.family == "v6" {
                            Family::V6
                        } else {
                            Family::V4
                        };
                        let both = a.families.list().len() > 1;
                        let spec = a.spec();
                        let work = crate::diagnose::monitor(&spec, f, both, t.trouble.as_deref());
                        crate::diagnose::limited(t.id, work).await
                    });
                    tasks.insert(t.id, start(work));
                }
                backoff = Duration::from_secs(5);
                st.last_ok_ms = Some(UnixMillis::now().0);
                st.checks = checks.len();
                match failing {
                    None => st.log("connected", None),
                    Some(true) => st.log("recovered", None),
                    Some(false) => {}
                }
                failing = Some(false);
            }
            Err(e) => {
                // The Mother may have been rolled back: ask again first.
                extended = false;
                // Unsent results go back to the front; the oldest drop first.
                {
                    let mut b = lock(&buffer);
                    for r in hb.results.into_iter().rev() {
                        if b.len() >= MAX_BUFFER {
                            break;
                        }
                        b.push_front(r);
                    }
                }
                let msg = match e {
                    HbError::Revoked => {
                        checks.clear();
                        backoff = Duration::from_secs(3600);
                        "this node was removed on the Mother server; pair again with sudo ivm node join".to_string()
                    }
                    HbError::Other(m) => {
                        // Long waits would show a healthy node as offline.
                        backoff = (backoff * 2).min(Duration::from_secs(60));
                        m
                    }
                };
                tracing::warn!(error = %msg, retry_s = backoff.as_secs(), "server node heartbeat failed");
                st.log("failed", Some(msg.clone()));
                life.outage = Some(msg.clone());
                failing = Some(true);
                st.last_error = Some(msg);
                st.last_error_ms = Some(UnixMillis::now().0);
                next_hb = Instant::now() + backoff;
            }
        }
        let _ = write_private(
            &status_path(&cfg),
            &serde_json::to_vec(&st).unwrap_or_default(),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unreadable_pairing_is_not_reported_as_unpaired() {
        let dir = tempfile::tempdir().unwrap();
        let cfg = Config::example(dir.path());
        assert_eq!(load(&cfg), Ok(None));
        std::fs::write(path(&cfg), b"{").unwrap();
        assert!(load(&cfg).unwrap_err().contains("damaged"));
        // Not readable at all (a directory fails for root as well).
        std::fs::remove_file(path(&cfg)).unwrap();
        std::fs::create_dir(path(&cfg)).unwrap();
        assert!(load(&cfg).unwrap_err().contains("ivm node repair"));
    }

    #[test]
    fn root_written_pairing_belongs_to_the_service_account() {
        use std::os::unix::fs::{MetadataExt, PermissionsExt};
        if crate::ops::euid() != Some(0) {
            return; // only root can hand a file to another account
        }
        let dir = tempfile::tempdir().unwrap();
        std::os::unix::fs::chown(dir.path(), Some(4242), Some(4343)).unwrap();
        let cfg = Config::example(dir.path());
        write_private(&path(&cfg), b"{}").unwrap();
        let m = std::fs::metadata(path(&cfg)).unwrap();
        assert_eq!((m.uid(), m.gid()), (4242, 4343));
        assert_eq!(m.permissions().mode() & 0o777, 0o600);
        assert!(misowned(&cfg).is_empty());
        // What v1.0.3 left behind: found and repaired, still private.
        std::os::unix::fs::chown(path(&cfg), Some(0), Some(0)).unwrap();
        assert_eq!(misowned(&cfg), vec![path(&cfg)]);
        crate::ops::restore_ownership(&cfg);
        assert!(misowned(&cfg).is_empty());
        let m = std::fs::metadata(path(&cfg)).unwrap();
        assert_eq!(m.permissions().mode() & 0o777, 0o600);
    }

    #[test]
    fn node_log_is_bounded_and_collapses_repeats() {
        let mut st = NodeStatus::default();
        for _ in 0..5 {
            st.log("failed", Some("timeout".into()));
        }
        assert_eq!(st.events.len(), 1);
        for _ in 0..300 {
            st.log("connected", None);
        }
        assert_eq!(st.events.len(), MAX_EVENTS);
    }

    #[test]
    fn pins_and_origins() {
        assert!(parse_pin("ab").is_err());
        let h = "AB".repeat(32);
        assert_eq!(parse_pin(&h).unwrap(), [0xab; 32]);
        assert_eq!(
            mother_origin("https://Mother.example:7780/Secret/"),
            "https://mother.example:7780"
        );
        assert_eq!(
            mother_origin("https://mother.example/x"),
            "https://mother.example:443"
        );
    }
}
