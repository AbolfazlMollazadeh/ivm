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
use crate::redact::SecretString;
use crate::secrets::{MasterKey, SecretStore};
use crate::storage::Db;
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::{CertificateError, DigitallySignedStruct, SignatureScheme};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio_util::sync::CancellationToken;

pub const SECRET_ID: &str = "node.agent_token";
const PURPOSE: &str = "server node token";
const MAX_BUFFER: usize = 500;
const PARALLEL_CHECKS: usize = 8;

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
}

pub fn path(cfg: &Config) -> PathBuf {
    cfg.paths.state_dir.join("node.json")
}

fn status_path(cfg: &Config) -> PathBuf {
    cfg.paths.state_dir.join("node-status.json")
}

pub fn load(cfg: &Config) -> Option<NodeConfig> {
    serde_json::from_slice(&std::fs::read(path(cfg)).ok()?).ok()
}

pub fn status(cfg: &Config) -> Option<NodeStatus> {
    serde_json::from_slice(&std::fs::read(status_path(cfg)).ok()?).ok()
}

fn write_private(p: &std::path::Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::os::unix::fs::OpenOptionsExt;
    let tmp = p.with_extension("tmp");
    {
        let mut f = std::fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(0o600)
            .open(&tmp)?;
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

/// Trusts exactly one CA, identified by the SHA-256 of its certificate, which
/// the server presents in its chain. Signature, validity and host name are
/// verified by WebPKI against that CA as the only root.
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

fn client(server: &str, pin: Option<&str>) -> Result<Client, String> {
    let origin = Origin::parse(server).map_err(|e| e.to_string())?;
    let mut c = match pin {
        Some(p) => {
            let provider = crate::tls::provider();
            let tls = rustls::ClientConfig::builder_with_provider(provider.clone())
                .with_safe_default_protocol_versions()
                .map_err(|e| e.to_string())?
                .dangerous()
                .with_custom_certificate_verifier(Arc::new(PinnedAnchor {
                    pin: parse_pin(p)?,
                    provider,
                }))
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

fn explain(e: &PanelError) -> String {
    match e {
        PanelError::Certificate(c) => format!(
            "the Mother server's certificate was not accepted ({c}); copy the join command again from Nodes > Connect node"
        ),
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
            e => explain(&e),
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
    SecretStore { key }
        .put(db, SECRET_ID, PURPOSE, &SecretString::new(&reply.token))
        .map_err(|e| e.to_string())?;
    let nc = NodeConfig {
        server,
        id: reply.id,
        name: reply.name,
        ca_sha256: pin.map(|p| p.trim().to_ascii_lowercase()),
        joined_ms: UnixMillis::now().0,
    };
    write_private(
        &path(cfg),
        &serde_json::to_vec_pretty(&nc).unwrap_or_default(),
    )
    .map_err(|e| format!("cannot save the node settings: {e}"))?;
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
    }
}

// ------------------------------------------------------------------ runner

enum HbError {
    Revoked,
    Other(String),
}

async fn send_heartbeat(
    nc: &NodeConfig,
    token: &SecretString,
    hb: &Heartbeat,
) -> Result<HeartbeatReply, HbError> {
    let mut c = client(&nc.server, nc.ca_sha256.as_deref()).map_err(HbError::Other)?;
    c.bearer = Some(token.clone());
    let v = serde_json::to_value(hb).map_err(|e| HbError::Other(e.to_string()))?;
    let r = c
        .send("POST", "agent/v1/heartbeat", Body::Value(v))
        .await
        .map_err(|e| HbError::Other(explain(&e)))?;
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

/// Start the node loop when this server is paired. `None` otherwise.
pub fn spawn(
    cfg: &Config,
    db: Arc<Mutex<Db>>,
    key: Arc<MasterKey>,
    shutdown: CancellationToken,
) -> Option<tokio::task::JoinHandle<()>> {
    let nc = load(cfg)?;
    let token = match (SecretStore { key: &key }).get(&lock(&db), SECRET_ID) {
        Ok(t) => t,
        Err(e) => {
            tracing::error!(error = %e, "server node token unavailable; run: sudo ivm node join");
            return None;
        }
    };
    tracing::info!(node = nc.id, "server node: reporting to the Mother server");
    Some(tokio::spawn(run(cfg.clone(), nc, token, shutdown)))
}

async fn run(cfg: Config, nc: NodeConfig, token: SecretString, shutdown: CancellationToken) {
    let proc = std::path::Path::new("/proc");
    let mut collector = crate::linux::host::HostCollector::new(proc, std::path::Path::new("/sys"));
    let boot = crate::linux::uptime::collect(proc)
        .ok()
        .and_then(|u| u.boot_id);
    let _ = collector.collect(Instant::now(), boot.as_deref());
    let mut checks: Vec<Assignment> = Vec::new();
    let done: Arc<Mutex<HashMap<(i64, &'static str), i64>>> = Arc::default();
    let running: Arc<Mutex<HashSet<(i64, &'static str)>>> = Arc::default();
    let buffer: Arc<Mutex<VecDeque<AgentResult>>> = Arc::default();
    let permits = Arc::new(tokio::sync::Semaphore::new(PARALLEL_CHECKS));
    let mut next_hb = Instant::now() + Duration::from_secs(2);
    let mut backoff = Duration::from_secs(5);
    let mut st = status(&cfg).unwrap_or_default();
    loop {
        tokio::select! {
            () = shutdown.cancelled() => break,
            () = tokio::time::sleep(Duration::from_secs(1)) => {}
        }
        let now = UnixMillis::now();
        for a in &checks {
            let slot = crate::targets::slot_start(now, a.interval_s);
            for &fam in a.families.list() {
                let key = (a.id, fam.as_str());
                if lock(&done).get(&key).is_some_and(|d| *d >= slot)
                    || lock(&running).contains(&key)
                {
                    continue;
                }
                let Ok(permit) = permits.clone().try_acquire_owned() else {
                    break;
                };
                lock(&running).insert(key);
                let (spec, id) = (a.spec(), a.id);
                let (done, running, buffer, shutdown) = (
                    done.clone(),
                    running.clone(),
                    buffer.clone(),
                    shutdown.clone(),
                );
                tokio::spawn(async move {
                    let _permit = permit;
                    let hard = spec.timeout + Duration::from_secs(2);
                    let r = tokio::select! {
                        () = shutdown.cancelled() => None,
                        r = tokio::time::timeout(hard, crate::probes::check(&spec, fam)) =>
                            Some(r.unwrap_or_else(|_| crate::probes::CheckResult::fail(fam, "check", "timeout"))),
                    };
                    if let Some(r) = r {
                        let mut b = lock(&buffer);
                        if b.len() >= MAX_BUFFER {
                            b.pop_front();
                        }
                        b.push_back(AgentResult::from_check(id, UnixMillis::now().0, &r));
                        lock(&done).insert(key, slot);
                    }
                    lock(&running).remove(&key);
                });
            }
        }
        if Instant::now() < next_hb {
            continue;
        }
        let uptime = crate::linux::uptime::collect(proc)
            .ok()
            .map(|u| u.uptime_secs.max(0.0) as u64);
        let metrics = summarize(&collector.collect(Instant::now(), boot.as_deref()), uptime);
        let results: Vec<AgentResult> = lock(&buffer).drain(..).collect();
        let hb = Heartbeat {
            hostname: hostname(),
            version: env!("CARGO_PKG_VERSION").into(),
            metrics,
            results,
        };
        match send_heartbeat(&nc, &token, &hb).await {
            Ok(reply) => {
                let ids: HashSet<i64> = reply.checks.iter().map(|c| c.id).collect();
                lock(&done).retain(|k, _| ids.contains(&k.0));
                checks = reply.checks;
                next_hb = Instant::now()
                    + Duration::from_secs(u64::from(reply.interval_s.clamp(10, 300)));
                backoff = Duration::from_secs(5);
                st.last_ok_ms = Some(UnixMillis::now().0);
                st.checks = checks.len();
            }
            Err(e) => {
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
                        backoff = (backoff * 2).min(Duration::from_secs(300));
                        m
                    }
                };
                tracing::warn!(error = %msg, retry_s = backoff.as_secs(), "server node heartbeat failed");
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
