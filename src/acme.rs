//! Automatic certificates over ACME (I05): HTTP-01 issuance for IP and DNS
//! identifiers, renewal scheduling from the certificate's real validity,
//! verify-before-install, rollback to the previous certificate, and a
//! persistent failure record for expiry monitoring.
//!
//! Runs only from the root CLI (`ivm tls acme`, `ivm tls renew`, normally
//! via `ivm-renew.timer`), never inside the HTTP process. The engine picks
//! up a valid replacement through its certificate hot-reload.

use crate::config::{AcmeConfig, Config};
use crate::domain::UnixMillis;
use crate::redact::SecretString;
use crate::secrets::{MasterKey, SecretStore};
use crate::storage::{Db, OpenMode};
use crate::tls::{self, CertSummary};
use instant_acme::{
    Account, AccountCredentials, ChallengeType, Identifier, NewAccount, NewOrder, OrderStatus,
    RetryPolicy,
};
use serde::{Deserialize, Serialize};
use std::net::{IpAddr, SocketAddr};
use std::path::{Path, PathBuf};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

const ACCOUNT_SECRET: &str = "acme/account";
const ACCOUNT_PURPOSE: &str = "acme.account";
/// Renew once two thirds of the lifetime have passed (Let's Encrypt's
/// guidance); for a 160-hour certificate that leaves about 53 hours.
pub const RENEW_AT_FRACTION: f64 = 2.0 / 3.0;
/// Maximum time for one complete issuance attempt.
pub const ISSUE_TIMEOUT: Duration = Duration::from_secs(180);

#[derive(Debug, thiserror::Error)]
pub enum AcmeError {
    #[error("ACME is not configured (web.acme missing)")]
    NotConfigured,
    #[error("the CA's terms of service must be accepted explicitly (--agree-tos)")]
    TermsNotAccepted,
    #[error(
        "HTTP-01 needs port {port} on this host, but it is in use ({detail}). IVM never stops another service. Free the port, or let that web server forward http://<this host>/.well-known/acme-challenge/ to 127.0.0.1:8089 and add --http-port 8089, or import a certificate."
    )]
    PortBusy { port: u16, detail: String },
    #[error("ACME server error: {0}")]
    Server(String),
    #[error("challenge for {identifier} was not validated: {detail}")]
    ChallengeFailed { identifier: String, detail: String },
    #[error("issued certificate failed verification and was NOT installed: {0}")]
    Verify(#[from] tls::TlsError),
    #[error("ACME attempt timed out after {0:?}")]
    Timeout(Duration),
    #[error("cannot store account or certificate: {0}")]
    Store(String),
    #[error("no previous certificate is available for rollback")]
    NoPrevious,
}

impl From<instant_acme::Error> for AcmeError {
    fn from(e: instant_acme::Error) -> Self {
        let text = crate::redact::redact(&e.to_string()).into_owned();
        AcmeError::Server(explain_server_error(text))
    }
}

/// Transport failures from the HTTP client read as "client error (Connect)";
/// say what that means for the operator.
fn explain_server_error(text: String) -> String {
    if text.contains("(Connect)") {
        format!(
            "could not connect to the ACME directory; check the URL, DNS and outbound HTTPS ({text})"
        )
    } else if text.contains("acme:error:connection") {
        format!(
            "the CA could not reach the HTTP-01 responder on this host; the challenge port (80 for public CAs) must be reachable from the Internet and forwarded to IVM ({text})"
        )
    } else if text.contains("acme:error:dns") {
        format!(
            "the CA could not resolve the name; its A (and AAAA) records must exist and point to this server ({text})"
        )
    } else if text.contains("acme:error:unauthorized") {
        format!(
            "another web server answered the check on port 80, so the name or port 80 leads somewhere else; compare the A and AAAA records with this server's addresses ({text})"
        )
    } else if text.contains("acme:error:caa") {
        format!(
            "a CAA record of the domain forbids this CA; allow letsencrypt.org or remove it ({text})"
        )
    } else if text.contains("acme:error:rateLimited") {
        format!(
            "the CA's limit is reached (too many failures or certificates recently); wait until the time given here ({text})"
        )
    } else if text.contains("acme:error:rejectedIdentifier") {
        format!("the CA does not issue certificates for this name or address ({text})")
    } else {
        text
    }
}

/// Name of the program listening on a local TCP port, when `ss` shows it.
pub fn port_owner(port: u16) -> Option<String> {
    let o = std::process::Command::new("ss")
        .args(["-H", "-ltnp", &format!("sport = :{port}")])
        .output()
        .ok()?;
    let t = String::from_utf8_lossy(&o.stdout).to_string();
    let n = t.split("((\"").nth(1)?.split('"').next()?;
    Some(n.to_string())
}

fn port_busy(port: u16, e: &std::io::Error) -> AcmeError {
    AcmeError::PortBusy {
        port,
        detail: match port_owner(port) {
            Some(p) => format!("by {p}"),
            None => e.to_string(),
        },
    }
}

/// Persistent renewal state, shown by `ivm diagnose` and Settings.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct AcmeState {
    pub last_attempt_ms: Option<i64>,
    pub last_success_ms: Option<i64>,
    pub consecutive_failures: u32,
    pub last_error: Option<String>,
    pub not_before_ms: Option<i64>,
    pub not_after_ms: Option<i64>,
}

pub fn state_path(cfg: &Config) -> PathBuf {
    cfg.paths.state_dir.join("tls/acme-state.json")
}

pub fn load_state(cfg: &Config) -> AcmeState {
    std::fs::read(state_path(cfg))
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

fn save_state(cfg: &Config, s: &AcmeState) -> Result<(), AcmeError> {
    let p = state_path(cfg);
    if let Some(d) = p.parent() {
        std::fs::create_dir_all(d).map_err(|e| AcmeError::Store(e.to_string()))?;
    }
    let tmp = p.with_extension("tmp");
    std::fs::write(&tmp, serde_json::to_vec_pretty(s).unwrap_or_default())
        .map_err(|e| AcmeError::Store(e.to_string()))?;
    std::fs::rename(&tmp, &p).map_err(|e| AcmeError::Store(e.to_string()))
}

/// When the current certificate should be renewed.
pub fn renew_due_at(not_before_ms: i64, not_after_ms: i64) -> i64 {
    let life = (not_after_ms - not_before_ms).max(0) as f64;
    not_before_ms + (life * RENEW_AT_FRACTION) as i64
}

/// Back-off after failures: 2^n minutes, capped at 6 hours.
pub fn retry_after_failures(n: u32) -> Duration {
    Duration::from_secs(60 * 2u64.saturating_pow(n.min(16)).min(360))
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub enum Decision {
    /// Not due yet; renew at this time.
    NotDue { renew_at_ms: i64 },
    /// Due (or forced, or no valid certificate installed).
    Due,
    /// Waiting before the next attempt after failures.
    BackingOff { retry_at_ms: i64 },
}

pub fn decide(cfg: &Config, now: UnixMillis, force: bool) -> Decision {
    if force {
        return Decision::Due;
    }
    let st = load_state(cfg);
    if st.consecutive_failures > 0 {
        let retry_at = st.last_attempt_ms.unwrap_or(0)
            + retry_after_failures(st.consecutive_failures).as_millis() as i64;
        if now.0 < retry_at {
            return Decision::BackingOff {
                retry_at_ms: retry_at,
            };
        }
    }
    match tls::load_and_verify(
        &cfg.web.cert_path,
        &cfg.web.key_path,
        &cfg.web.public_host,
        now,
    ) {
        Ok((_, s)) => {
            // The installed certificate is the source of truth: after a
            // rollback or a manual import the saved state may describe
            // another certificate.
            let at = renew_due_at(s.not_before_ms, s.not_after_ms);
            if now.0 >= at {
                Decision::Due
            } else {
                Decision::NotDue { renew_at_ms: at }
            }
        }
        Err(_) => Decision::Due,
    }
}

fn identifier(host: &str) -> Identifier {
    match host.parse::<IpAddr>() {
        Ok(ip) => Identifier::Ip(ip),
        Err(_) => Identifier::Dns(host.to_ascii_lowercase()),
    }
}

/// Temporary HTTP-01 responder. Serves only
/// `/.well-known/acme-challenge/<token>` and stops when dropped.
struct Http01 {
    stop: tokio_util::sync::CancellationToken,
}

impl Http01 {
    async fn start(port: u16, token: String, key_auth: String) -> Result<Self, AcmeError> {
        let mut listeners = Vec::new();
        let v4 = tokio::net::TcpListener::bind(SocketAddr::from(([0, 0, 0, 0], port))).await;
        match v4 {
            Ok(l) => listeners.push(l),
            Err(e) => return Err(port_busy(port, &e)),
        }
        // IPv6 is optional (the host may have no IPv6 or a dual-stack socket).
        if let Ok(l) = std::net::TcpListener::bind(SocketAddr::from(([0u16; 8], port)))
            && l.set_nonblocking(true).is_ok()
            && let Ok(l) = tokio::net::TcpListener::from_std(l)
        {
            listeners.push(l);
        }
        let stop = tokio_util::sync::CancellationToken::new();
        let path = format!("/.well-known/acme-challenge/{token}");
        for l in listeners {
            let stop = stop.clone();
            let path = path.clone();
            let body = key_auth.clone();
            tokio::spawn(async move {
                loop {
                    let (mut s, _) = tokio::select! {
                        () = stop.cancelled() => return,
                        r = l.accept() => match r { Ok(x) => x, Err(_) => continue },
                    };
                    let path = path.clone();
                    let body = body.clone();
                    tokio::spawn(async move {
                        let mut buf = vec![0u8; 2048];
                        let n = match tokio::time::timeout(Duration::from_secs(5), s.read(&mut buf))
                            .await
                        {
                            Ok(Ok(n)) => n,
                            _ => return,
                        };
                        let req = String::from_utf8_lossy(&buf[..n]);
                        let target = req
                            .lines()
                            .next()
                            .and_then(|l| l.split_whitespace().nth(1))
                            .unwrap_or("");
                        let resp = if target == path {
                            format!(
                                "HTTP/1.1 200 OK\r\nContent-Type: application/octet-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                                body.len()
                            )
                        } else {
                            "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_string()
                        };
                        let _ = s.write_all(resp.as_bytes()).await;
                    });
                }
            });
        }
        Ok(Self { stop })
    }
}

impl Drop for Http01 {
    fn drop(&mut self) {
        self.stop.cancel();
    }
}

#[derive(Serialize, Deserialize)]
struct StoredAccount {
    directory_url: String,
    credentials: AccountCredentials,
}

/// The connection to the CA: HTTPS with a verified certificate only, HTTP/1.1,
/// one connection per request.
struct CaClient(std::sync::Arc<rustls::RootCertStore>);

const CA_CONNECT: Duration = Duration::from_secs(20);
const CA_ANSWER: Duration = Duration::from_secs(60);

type CaAnswer = Result<instant_acme::BytesResponse, instant_acme::Error>;

impl instant_acme::HttpClient for CaClient {
    fn request(
        &self,
        req: http::Request<instant_acme::BodyWrapper<bytes::Bytes>>,
    ) -> std::pin::Pin<Box<dyn Future<Output = CaAnswer> + Send>> {
        let roots = self.0.clone();
        Box::pin(async move {
            ca_request(roots, req)
                .await
                .map(Into::into)
                .map_err(instant_acme::Error::Other)
        })
    }
}

async fn ca_request(
    roots: std::sync::Arc<rustls::RootCertStore>,
    mut req: http::Request<instant_acme::BodyWrapper<bytes::Bytes>>,
) -> Result<http::Response<hyper::body::Incoming>, Box<dyn std::error::Error + Send + Sync>> {
    let uri = req.uri().clone();
    if uri.scheme_str() != Some("https") {
        return Err("the CA must be reached over HTTPS".into());
    }
    let authority = uri.authority().ok_or("the address of the CA has no host")?;
    let host = authority.host().trim_matches(['[', ']']).to_string();
    let tls = rustls::ClientConfig::builder_with_provider(tls::provider())
        .with_safe_default_protocol_versions()?
        .with_root_certificates(roots)
        .with_no_client_auth();
    let tls = tokio_rustls::TlsConnector::from(std::sync::Arc::new(tls));
    let name = rustls::pki_types::ServerName::try_from(host.clone())?;
    let connect = async {
        let to = (host.as_str(), authority.port_u16().unwrap_or(443));
        tls.connect(name, tokio::net::TcpStream::connect(to).await?)
            .await
    };
    let stream = tokio::time::timeout(CA_CONNECT, connect)
        .await
        .map_err(|_| "(Connect) timed out")?
        .map_err(|e| format!("(Connect) {e}"))?;
    let (mut send, conn) =
        hyper::client::conn::http1::handshake(hyper_util::rt::TokioIo::new(stream)).await?;
    tokio::spawn(conn);
    let value = http::HeaderValue::from_str(authority.as_str())?;
    req.headers_mut().insert(http::header::HOST, value);
    *req.uri_mut() = uri.path_and_query().map_or("/", |p| p.as_str()).parse()?;
    Ok(tokio::time::timeout(CA_ANSWER, send.send_request(req))
        .await
        .map_err(|_| "the CA did not answer in time")??)
}

async fn account(acme: &AcmeConfig, cfg: &Config, key: &MasterKey) -> Result<Account, AcmeError> {
    let builder = || -> Result<instant_acme::AccountBuilder, AcmeError> {
        Ok(match &acme.ca_root {
            Some(root) => {
                use rustls::pki_types::{CertificateDer, pem::PemObject};
                let bad = |e: String| AcmeError::Server(format!("ca_root: {e}"));
                let mut roots = rustls::RootCertStore::empty();
                for c in CertificateDer::pem_file_iter(root).map_err(|e| bad(e.to_string()))? {
                    roots
                        .add(c.map_err(|e| bad(e.to_string()))?)
                        .map_err(|e| bad(e.to_string()))?;
                }
                Account::builder_with_http(Box::new(CaClient(roots.into())))
            }
            None => {
                Account::builder_with_http(Box::new(CaClient(crate::probes::tls_roots().into())))
            }
        })
    };
    let mut db = Db::open(&cfg.database_path(), OpenMode::ReadWriteMigrate)
        .map_err(|e| AcmeError::Store(e.to_string()))?;
    let store = SecretStore { key };
    // The stored record names its directory; an account is reused only
    // with the same CA directory.
    if let Ok(saved) = store.get(&db, ACCOUNT_SECRET)
        && let Ok(rec) = serde_json::from_str::<StoredAccount>(saved.expose())
        && rec.directory_url == acme.directory_url
        && let Ok(a) = builder()?.from_credentials(rec.credentials).await
    {
        return Ok(a);
    }
    if !acme.agree_tos {
        return Err(AcmeError::TermsNotAccepted);
    }
    let contact: Vec<String> = acme
        .contact
        .iter()
        .map(|c| {
            if c.contains(':') {
                c.clone()
            } else {
                format!("mailto:{c}")
            }
        })
        .collect();
    let contact_refs: Vec<&str> = contact.iter().map(String::as_str).collect();
    let (acct, creds) = builder()?
        .create(
            &NewAccount {
                contact: &contact_refs,
                terms_of_service_agreed: true,
                only_return_existing: false,
            },
            acme.directory_url.clone(),
            None,
        )
        .await?;
    let json = serde_json::to_string(&StoredAccount {
        directory_url: acme.directory_url.clone(),
        credentials: creds,
    })
    .map_err(|e| AcmeError::Store(e.to_string()))?;
    store
        .put(
            &mut db,
            ACCOUNT_SECRET,
            ACCOUNT_PURPOSE,
            &SecretString::new(json),
        )
        .map_err(|e| AcmeError::Store(e.to_string()))?;
    Ok(acct)
}

/// Obtain a certificate and return (chain PEM, key PEM). Does not install.
async fn obtain(cfg: &Config, key: &MasterKey) -> Result<(String, SecretString), AcmeError> {
    let acme = cfg.web.acme.as_ref().ok_or(AcmeError::NotConfigured)?;
    // Before anything is ordered: a busy port cannot succeed, and failed
    // attempts count against the CA's limits.
    if let Err(e) = tokio::net::TcpListener::bind(("0.0.0.0", acme.http_port)).await {
        return Err(port_busy(acme.http_port, &e));
    }
    let acct = account(acme, cfg, key).await?;
    let ids = [identifier(&cfg.web.public_host)];
    // IP certificates require the short-lived profile at Let's Encrypt;
    // use it automatically when the CA offers it and none is configured.
    let offered: Vec<String> = acct.profiles().map(|p| p.name.to_string()).collect();
    let profile = acme.profile.clone().or_else(|| {
        (matches!(ids[0], Identifier::Ip(_)) && offered.iter().any(|p| p == "shortlived"))
            .then(|| "shortlived".to_string())
    });
    let mut new = NewOrder::new(&ids);
    if let Some(p) = profile.as_deref() {
        new = new.profile(p);
    }
    let mut order = acct.new_order(&new).await?;
    let mut responders = Vec::new();
    {
        let mut auths = order.authorizations();
        while let Some(a) = auths.next().await {
            let mut a = a?;
            if a.status == instant_acme::AuthorizationStatus::Valid {
                continue;
            }
            let mut ch =
                a.challenge(ChallengeType::Http01)
                    .ok_or_else(|| AcmeError::ChallengeFailed {
                        identifier: cfg.web.public_host.clone(),
                        detail: "the CA offered no http-01 challenge".into(),
                    })?;
            let token = ch.token.clone();
            let key_auth = ch.key_authorization().as_str().to_string();
            responders.push(Http01::start(acme.http_port, token, key_auth).await?);
            ch.set_ready().await?;
        }
    }
    // Public CAs validate from several places; that can take over 30 s.
    let polled = order
        .poll_ready(&RetryPolicy::new().timeout(Duration::from_secs(90)))
        .await;
    drop(responders);
    if !matches!(polled, Ok(OrderStatus::Ready)) {
        // The authorization says why; the order often only says "invalid".
        let mut why = Vec::new();
        let mut auths = order.authorizations();
        while let Some(Ok(mut a)) = auths.next().await {
            if let Ok(st) = a.refresh().await {
                why.extend(
                    st.challenges
                        .iter()
                        .filter_map(|c| c.error.as_ref())
                        .map(ToString::to_string),
                );
            }
        }
        if why.is_empty() {
            match polled {
                Ok(s) => why.push(format!("order status {s:?}")),
                Err(e) => return Err(e.into()),
            }
        }
        return Err(AcmeError::ChallengeFailed {
            identifier: cfg.web.public_host.clone(),
            detail: explain_server_error(crate::redact::redact(&why.join("; ")).into_owned()),
        });
    }
    let key_pem = SecretString::new(order.finalize().await?);
    let chain = order
        .poll_certificate(&RetryPolicy::new().timeout(Duration::from_secs(60)))
        .await?;
    Ok((chain, key_pem))
}

fn write_atomic(p: &Path, data: &[u8], mode: u32) -> std::io::Result<()> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    if let Some(d) = p.parent() {
        std::fs::create_dir_all(d)?;
    }
    let tmp = p.with_extension("acme-new");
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

fn prev(p: &Path) -> PathBuf {
    let mut s = p.as_os_str().to_owned();
    s.push(".prev");
    PathBuf::from(s)
}

/// Verify (SAN, validity, key match) BEFORE touching the live files, keep
/// the previous pair for rollback, then swap atomically.
pub fn install(
    cfg: &Config,
    chain_pem: &str,
    key_pem: &SecretString,
) -> Result<CertSummary, AcmeError> {
    let chain: Vec<_> = crate::pem::certs(&mut chain_pem.as_bytes())
        .collect::<Result<_, _>>()
        .map_err(|e| tls::TlsError::Parse(e.to_string()))?;
    if chain.is_empty() {
        return Err(tls::TlsError::Parse("empty certificate chain".into()).into());
    }
    let key = crate::pem::private_key(&mut key_pem.expose().as_bytes())
        .map_err(|e| tls::TlsError::Parse(e.to_string()))?
        .ok_or_else(|| tls::TlsError::Parse("no private key".into()))?;
    let (_, summary) = tls::verify(chain, key, &cfg.web.public_host, UnixMillis::now())?;
    let (c, k) = (&cfg.web.cert_path, &cfg.web.key_path);
    if c.exists() && k.exists() {
        let _ = std::fs::copy(k, prev(k));
        let _ = std::fs::copy(c, prev(c));
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(prev(k), std::fs::Permissions::from_mode(0o600));
    }
    write_atomic(k, key_pem.expose().as_bytes(), 0o600)
        .map_err(|e| AcmeError::Store(e.to_string()))?;
    write_atomic(c, chain_pem.as_bytes(), 0o644).map_err(|e| AcmeError::Store(e.to_string()))?;
    Ok(summary)
}

/// Restore the previous certificate if it is still valid for the host.
pub fn rollback(cfg: &Config) -> Result<CertSummary, AcmeError> {
    let (pc, pk) = (prev(&cfg.web.cert_path), prev(&cfg.web.key_path));
    if !pc.exists() || !pk.exists() {
        return Err(AcmeError::NoPrevious);
    }
    let (_, summary) = tls::load_and_verify(&pc, &pk, &cfg.web.public_host, UnixMillis::now())?;
    let read = |p: &Path| std::fs::read(p).map_err(|e| AcmeError::Store(e.to_string()));
    let (key, cert) = (read(&pk)?, read(&pc)?);
    write_atomic(&cfg.web.key_path, &key, 0o600).map_err(|e| AcmeError::Store(e.to_string()))?;
    write_atomic(&cfg.web.cert_path, &cert, 0o644).map_err(|e| AcmeError::Store(e.to_string()))?;
    let mut state = load_state(cfg);
    state.not_before_ms = Some(summary.not_before_ms);
    state.not_after_ms = Some(summary.not_after_ms);
    save_state(cfg, &state)?;
    Ok(summary)
}

#[derive(Debug, Clone, Serialize)]
pub struct Outcome {
    pub decision: Decision,
    pub issued: Option<CertSummary>,
    pub state: AcmeState,
}

/// Issue or renew if due. On failure the installed certificate is left
/// untouched and the failure is recorded for monitoring and back-off.
pub async fn renew(cfg: &Config, key: &MasterKey, force: bool) -> Result<Outcome, AcmeError> {
    let now = UnixMillis::now();
    let decision = decide(cfg, now, force);
    let mut state = load_state(cfg);
    if decision != Decision::Due {
        return Ok(Outcome {
            decision,
            issued: None,
            state,
        });
    }
    state.last_attempt_ms = Some(now.0);
    let result = match tokio::time::timeout(ISSUE_TIMEOUT, obtain(cfg, key)).await {
        Err(_) => Err(AcmeError::Timeout(ISSUE_TIMEOUT)),
        Ok(r) => r.and_then(|(chain, k)| install(cfg, &chain, &k)),
    };
    match result {
        Ok(s) => {
            state.last_success_ms = Some(UnixMillis::now().0);
            state.consecutive_failures = 0;
            state.last_error = None;
            state.not_after_ms = Some(s.not_after_ms);
            state.not_before_ms =
                Some(crate::tls::not_before_ms(&cfg.web.cert_path).unwrap_or(now.0));
            save_state(cfg, &state)?;
            Ok(Outcome {
                decision,
                issued: Some(s),
                state,
            })
        }
        Err(e) => {
            state.consecutive_failures = state.consecutive_failures.saturating_add(1);
            state.last_error = Some(crate::redact::redact(&e.to_string()).into_owned());
            save_state(cfg, &state)?;
            Err(e)
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn connect_failures_are_explained() {
        let t = super::explain_server_error("client error (Connect)".into());
        assert!(t.starts_with("could not connect to the ACME directory"));
        assert_eq!(
            super::explain_server_error("rateLimited".into()),
            "rateLimited"
        );
    }

    use super::*;

    #[tokio::test]
    async fn an_unreachable_or_untrusted_ca_is_explained() {
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let at = l.local_addr().unwrap();
        for open in [true, false] {
            let accept = async {
                if open {
                    drop(l.accept().await);
                }
                std::future::pending::<()>().await
            };
            let url = if open {
                format!("https://{at}/dir")
            } else {
                "https://127.0.0.1:1/dir".to_string()
            };
            let ask = Account::builder_with_http(Box::new(CaClient(
                rustls::RootCertStore::empty().into(),
            )))
            .create(
                &NewAccount {
                    contact: &[],
                    terms_of_service_agreed: true,
                    only_return_existing: false,
                },
                url,
                None,
            );
            let e = tokio::select! { r = ask => r.err().unwrap(), () = accept => unreachable!() };
            let text = AcmeError::from(e).to_string();
            assert!(
                text.contains("could not connect to the ACME directory"),
                "{text}"
            );
        }
    }

    #[test]
    fn renewal_timing() {
        // 160-hour certificate: renew after ~106.7 h, leaving ~53.3 h.
        let h = 3_600_000;
        let at = renew_due_at(0, 160 * h);
        assert!((at - 106 * h - 2_400_000).abs() < 1000, "{at}");
        // 90-day certificate: renew at day 60.
        assert_eq!(renew_due_at(0, 90 * 86_400_000), 60 * 86_400_000);
        assert_eq!(retry_after_failures(1), Duration::from_secs(120));
        assert_eq!(retry_after_failures(30), Duration::from_secs(6 * 3600));
    }

    #[test]
    fn identifiers() {
        assert!(matches!(identifier("192.0.2.10"), Identifier::Ip(_)));
        assert!(matches!(identifier("2001:db8::10"), Identifier::Ip(_)));
        assert!(
            matches!(identifier("Monitor.Example.com"), Identifier::Dns(d) if d == "monitor.example.com")
        );
    }

    #[test]
    fn install_refuses_wrong_name_and_keeps_live_files() {
        let dir = tempfile::tempdir().unwrap();
        let mut cfg = Config::example(dir.path());
        cfg.web.public_host = "192.0.2.10".into();
        tls::generate_lab(
            &dir.path().join("live"),
            "192.0.2.10",
            &cfg.web.cert_path,
            &cfg.web.key_path,
        )
        .unwrap();
        let before = std::fs::read(&cfg.web.cert_path).unwrap();
        // A certificate for another name must never be installed.
        let other = dir.path().join("other");
        tls::generate_lab(
            &other,
            "192.0.2.99",
            &other.join("c.pem"),
            &other.join("k.pem"),
        )
        .unwrap();
        let chain = std::fs::read_to_string(other.join("c.pem")).unwrap();
        let key = SecretString::new(std::fs::read_to_string(other.join("k.pem")).unwrap());
        assert!(matches!(
            install(&cfg, &chain, &key),
            Err(AcmeError::Verify(_))
        ));
        assert_eq!(std::fs::read(&cfg.web.cert_path).unwrap(), before);
        // A valid replacement is installed and the old pair kept for rollback.
        let good = dir.path().join("good");
        tls::generate_lab(
            &good,
            "192.0.2.10",
            &good.join("c.pem"),
            &good.join("k.pem"),
        )
        .unwrap();
        let chain = std::fs::read_to_string(good.join("c.pem")).unwrap();
        let key = SecretString::new(std::fs::read_to_string(good.join("k.pem")).unwrap());
        install(&cfg, &chain, &key).unwrap();
        assert_ne!(std::fs::read(&cfg.web.cert_path).unwrap(), before);
        rollback(&cfg).unwrap();
        assert_eq!(std::fs::read(&cfg.web.cert_path).unwrap(), before);
    }
}
