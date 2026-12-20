//! Automatic GeoIP table updates.
//!
//! Once a day IVM asks the npm registry for the latest
//! `@ip-location-db/iptoasn-country` release. A newer release is installed
//! only when all of these hold:
//! 1. the registry's ECDSA P-256 signature over
//!    `<name>@<version>:<integrity>` verifies with the registry's public key
//!    pinned below (it does not depend on the TLS connection);
//! 2. the downloaded tarball's SHA-512 equals that signed integrity;
//! 3. the rebuilt table passes [`super::validate`].
//!
//! Anything else keeps the table in use (embedded or previously installed)
//! and records the reason. Only the registry is contacted; the request
//! carries no operator data.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use base64::Engine;
use serde::{Deserialize, Serialize};
use sha2::Digest;

use crate::panels::http::{Allowed, Body, Client, Origin};

pub const PACKAGE: &str = "@ip-location-db/iptoasn-country";
const META_PATH: &str = "@ip-location-db%2Fiptoasn-country/latest";
const TARBALL_PREFIX: &str = "@ip-location-db/iptoasn-country/-/iptoasn-country-";
/// npm registry signing key `SHA256:DhQ8wR5APBvFHLF/+Tc+AYvPOdTpcIDqOhxsBHRwC7U`
/// (https://registry.npmjs.org/-/npm/v1/keys), SubjectPublicKeyInfo DER.
const NPM_KEY_ID: &str = "SHA256:DhQ8wR5APBvFHLF/+Tc+AYvPOdTpcIDqOhxsBHRwC7U";
const NPM_KEY_SPKI: &str = "MFkwEwYHKoZIzj0CAQYIKoZIzj0DAQcDQgAEY6Ya7W++7aUPzvMTrezH6Ycx3c+HOKYCcNGybJZSCJq/fd7Qa8uuAKtdIkUQtQiEKERhAmE5lMMJhP8OkDOa2g==";
const NO_OPS: &[Allowed] = &[];
pub const CHECK_EVERY_MS: i64 = 24 * 3_600_000;
const TARBALL_LIMIT: usize = 32 * 1024 * 1024;
const UNPACKED_LIMIT: u64 = 96 * 1024 * 1024;

/// Last update attempt, for the Settings page.
#[derive(Debug, Clone, Default, Serialize)]
pub struct Status {
    pub last_check_ms: Option<i64>,
    pub last_result: Option<String>,
    pub last_error: Option<String>,
    pub running: bool,
}

pub static STATUS: Mutex<Status> = Mutex::new(Status {
    last_check_ms: None,
    last_result: None,
    last_error: None,
    running: false,
});

pub fn status() -> Status {
    STATUS.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

#[derive(Debug, Serialize, Deserialize)]
struct Meta {
    version: String,
    integrity: String,
    installed_ms: i64,
}

fn dir(state_dir: &Path) -> PathBuf {
    state_dir.join("geoip")
}

/// Numeric comparison of dotted versions (`2.3.2026061719`).
pub fn newer(candidate: &str, current: &str) -> bool {
    let p = |v: &str| -> Option<Vec<u64>> { v.split('.').map(|x| x.parse().ok()).collect() };
    match (p(candidate), p(current)) {
        (Some(a), Some(b)) => a > b,
        _ => false,
    }
}

/// Load a previously installed table at start-up, if it is valid and newer
/// than the embedded one.
pub fn load_installed(state_dir: &Path) {
    let d = dir(state_dir);
    let Ok(meta) = std::fs::read(d.join("meta.json")) else {
        return;
    };
    let Ok(meta) = serde_json::from_slice::<Meta>(&meta) else {
        return;
    };
    if !newer(&meta.version, super::EMBEDDED_VERSION) {
        return;
    }
    let (Ok(v4), Ok(v6)) = (
        std::fs::read(d.join("country-v4.bin")),
        std::fs::read(d.join("country-v6.bin")),
    ) else {
        return;
    };
    match super::validate(&v4, &v6) {
        Ok(()) => super::install(super::Loaded {
            v4,
            v6,
            version: meta.version,
        }),
        Err(e) => tracing::warn!(kind = "geoip", "installed table ignored: {e}"),
    }
}

/// Verify the registry signature over `name@version:integrity`.
pub fn verify_signature(
    version: &str,
    integrity: &str,
    sigs: &[RegistrySig],
) -> Result<(), String> {
    let spki = base64::engine::general_purpose::STANDARD
        .decode(NPM_KEY_SPKI)
        .map_err(|_| "bad pinned key".to_string())?;
    // P-256 SPKI: 26-byte algorithm header, then the 65-byte point.
    let point = spki
        .get(26..)
        .filter(|p| p.len() == 65)
        .ok_or("bad pinned key")?;
    let key =
        ring::signature::UnparsedPublicKey::new(&ring::signature::ECDSA_P256_SHA256_ASN1, point);
    let msg = format!("{PACKAGE}@{version}:{integrity}");
    let sig = sigs
        .iter()
        .find(|s| s.keyid == NPM_KEY_ID)
        .ok_or("no signature from the pinned npm registry key")?;
    let der = base64::engine::general_purpose::STANDARD
        .decode(&sig.sig)
        .map_err(|_| "signature is not base64".to_string())?;
    key.verify(msg.as_bytes(), &der)
        .map_err(|_| "npm registry signature does not verify".to_string())
}

/// `sha512-<base64>` equals the SHA-512 of `data`.
pub fn integrity_matches(integrity: &str, data: &[u8]) -> bool {
    let Some(b64) = integrity.strip_prefix("sha512-") else {
        return false;
    };
    let want = base64::engine::general_purpose::STANDARD
        .decode(b64)
        .unwrap_or_default();
    let got = sha2::Sha512::digest(data);
    want.len() == 64 && subtle::ConstantTimeEq::ct_eq(&got[..], &want[..]).into()
}

/// Extract the two `*-num.csv` files from the gzip tarball.
pub fn unpack(tgz: &[u8]) -> Result<(Vec<u8>, Vec<u8>), String> {
    let mut raw = Vec::new();
    flate2::read::GzDecoder::new(tgz)
        .take(UNPACKED_LIMIT + 1)
        .read_to_end(&mut raw)
        .map_err(|_| "tarball is not valid gzip".to_string())?;
    if raw.len() as u64 > UNPACKED_LIMIT {
        return Err("tarball unpacks to more than the size limit".into());
    }
    let (mut v4, mut v6) = (None, None);
    let mut off = 0usize;
    while off + 512 <= raw.len() {
        let h = &raw[off..off + 512];
        if h.iter().all(|&b| b == 0) {
            break;
        }
        let cstr = |b: &[u8]| {
            String::from_utf8_lossy(b.split(|&c| c == 0).next().unwrap_or(&[])).into_owned()
        };
        let name = cstr(&h[0..100]);
        let size_s = cstr(&h[124..136]);
        let size =
            usize::from_str_radix(size_s.trim(), 8).map_err(|_| "bad tar header".to_string())?;
        let body = off + 512;
        let end = body
            .checked_add(size)
            .filter(|e| *e <= raw.len())
            .ok_or("truncated tarball")?;
        if h[156] == b'0' || h[156] == 0 {
            match name.as_str() {
                "package/iptoasn-country-ipv4-num.csv" => v4 = Some(raw[body..end].to_vec()),
                "package/iptoasn-country-ipv6-num.csv" => v6 = Some(raw[body..end].to_vec()),
                _ => {}
            }
        }
        off = body + size.div_ceil(512) * 512;
    }
    match (v4, v6) {
        (Some(a), Some(b)) => Ok((a, b)),
        _ => Err("tarball lacks the numeric CSV files".into()),
    }
}

/// Build one family's table (same algorithm as `tools/geoip_build.py`).
pub fn build(csv: &[u8], bits: u32, keep: u32) -> Result<Vec<u8>, String> {
    let text = std::str::from_utf8(csv).map_err(|_| "CSV is not text".to_string())?;
    let mut rows: Vec<(u128, u128, [u8; 2])> = Vec::new();
    for line in text.lines().filter(|l| !l.trim().is_empty()) {
        let mut f = line.trim().split(',');
        let (Some(a), Some(b), Some(cc), None) = (f.next(), f.next(), f.next(), f.next()) else {
            return Err("CSV row has the wrong number of fields".into());
        };
        let a: u128 = a
            .parse()
            .map_err(|_| "CSV start is not a number".to_string())?;
        let b: u128 = b
            .parse()
            .map_err(|_| "CSV end is not a number".to_string())?;
        let cc = cc.to_ascii_uppercase();
        let cc: [u8; 2] = cc
            .as_bytes()
            .try_into()
            .map_err(|_| "CSV country is not 2 letters".to_string())?;
        if a > b || (bits < 128 && b >> bits != 0) {
            return Err("CSV range out of bounds".into());
        }
        rows.push((a >> (bits - keep), b >> (bits - keep), cc));
    }
    rows.sort();
    let mut out: Vec<(u128, [u8; 2])> = Vec::new();
    let mut end_prev: i128 = -1;
    for (a, b, cc) in rows {
        let (ai, bi) = (a as i128, b as i128);
        if ai > end_prev + 1 && out.last().is_some_and(|l| &l.1 != b"--") {
            out.push(((end_prev + 1) as u128, *b"--"));
        }
        let last = out.last().copied();
        if last.is_some_and(|l| l.1 == cc) && ai <= end_prev + 1 {
        } else if last.is_some_and(|l| l.0 == a) {
            *out.last_mut().expect("non-empty") = (a, cc);
        } else {
            out.push((a, cc));
        }
        end_prev = end_prev.max(bi);
    }
    if end_prev + 1 < (1i128 << keep) {
        out.push(((end_prev + 1) as u128, *b"--"));
    }
    let width = (keep / 8) as usize;
    let mut buf = Vec::with_capacity(out.len() * (width + 2));
    for (s, cc) in out {
        buf.extend_from_slice(&s.to_le_bytes()[..width]);
        buf.extend_from_slice(&cc);
    }
    Ok(buf)
}

#[derive(Debug, Deserialize)]
pub struct RegistrySig {
    pub keyid: String,
    pub sig: String,
}

#[derive(Deserialize)]
struct Dist {
    integrity: String,
    tarball: String,
    #[serde(default)]
    signatures: Vec<RegistrySig>,
}

#[derive(Deserialize)]
struct Latest {
    name: String,
    version: String,
    dist: Dist,
}

fn registry() -> (String, Option<String>) {
    #[cfg(feature = "test-hooks")]
    if let Ok(u) = std::env::var("IVM_TEST_GEOIP_REGISTRY") {
        return (u, std::env::var("IVM_TEST_GEOIP_CA").ok());
    }
    ("https://registry.npmjs.org/".into(), None)
}

/// A client for the registry that may send exactly one GET path.
fn client(base: &str, ca: Option<&str>, path: &str) -> Result<Client, String> {
    let origin = Origin::parse(base).map_err(|e| e.to_string())?;
    let mut c = Client::new(origin, ca, NO_OPS).map_err(|e| e.to_string())?;
    c.get_paths = vec![path.to_string()];
    #[cfg(feature = "test-hooks")]
    if ca.is_some() {
        c.allow_private = vec!["127.0.0.0/8".parse().expect("static")];
    }
    c.body_limit = TARBALL_LIMIT;
    c.timeout = std::time::Duration::from_secs(120);
    Ok(c)
}

/// A verified plan to download one release.
#[derive(Debug, PartialEq, Eq)]
pub struct Plan {
    pub version: String,
    pub integrity: String,
    /// Tarball path relative to the registry base.
    pub path: String,
}

/// Decide from registry metadata whether to update. `Ok(None)` means the
/// table in use is current. The signature is checked here, before anything
/// is downloaded.
pub fn plan(meta: &[u8], base: &str, current: &str) -> Result<Option<Plan>, String> {
    let l: Latest = serde_json::from_slice(meta)
        .map_err(|_| "registry metadata is not the expected JSON".to_string())?;
    if l.name != PACKAGE {
        return Err("registry metadata names another package".into());
    }
    if !newer(&l.version, current) {
        return Ok(None);
    }
    verify_signature(&l.version, &l.dist.integrity, &l.dist.signatures)?;
    let want = format!("{TARBALL_PREFIX}{}.tgz", l.version);
    let path = l
        .dist
        .tarball
        .strip_prefix(base)
        .filter(|p| *p == want)
        .ok_or("tarball URL is not the registry's own path for this version")?
        .to_string();
    Ok(Some(Plan {
        version: l.version,
        integrity: l.dist.integrity,
        path,
    }))
}

/// Verify, build, validate, save and activate a downloaded tarball.
pub fn install_tarball(state_dir: &Path, p: &Plan, tgz: &[u8]) -> Result<String, String> {
    if !integrity_matches(&p.integrity, tgz) {
        return Err("tarball SHA-512 does not match the signed integrity".into());
    }
    let (c4, c6) = unpack(tgz)?;
    let v4 = build(&c4, 32, 32)?;
    let v6 = build(&c6, 128, 64)?;
    super::validate(&v4, &v6)?;
    let meta = Meta {
        version: p.version.clone(),
        integrity: p.integrity.clone(),
        installed_ms: crate::domain::UnixMillis::now().0,
    };
    write_atomic(&dir(state_dir), &v4, &v6, &meta)
        .map_err(|e| format!("saving the table failed: {}", e.kind()))?;
    super::install(super::Loaded {
        v4,
        v6,
        version: p.version.clone(),
    });
    Ok(format!("installed {}", p.version))
}

/// Check the registry and install a newer verified table. Returns a short
/// result for the Settings page.
pub async fn check_now(state_dir: &Path) -> Result<String, String> {
    let (base, ca) = registry();
    let mut c = client(&base, ca.as_deref(), META_PATH)?;
    c.body_limit = 256 * 1024;
    let r = c
        .send("GET", META_PATH, Body::Empty)
        .await
        .map_err(|e| format!("registry: {e}"))?;
    if !r.status.is_success() {
        return Err(format!("registry answered HTTP {}", r.status.as_u16()));
    }
    let current = super::version();
    let Some(p) = plan(&r.body, &base, &current)? else {
        return Ok(format!("up to date ({current})"));
    };
    let mut c = client(&base, ca.as_deref(), &p.path)?;
    let r = c
        .send("GET", &p.path, Body::Empty)
        .await
        .map_err(|e| format!("download: {e}"))?;
    if !r.status.is_success() {
        return Err(format!("download answered HTTP {}", r.status.as_u16()));
    }
    let dir = state_dir.to_path_buf();
    tokio::task::spawn_blocking(move || install_tarball(&dir, &p, &r.body))
        .await
        .map_err(|_| "update task failed".to_string())?
}

fn write_atomic(dir: &Path, v4: &[u8], v6: &[u8], meta: &Meta) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    for (name, data) in [
        ("country-v4.bin", v4.to_vec()),
        ("country-v6.bin", v6.to_vec()),
        ("meta.json", serde_json::to_vec(meta).unwrap_or_default()),
    ] {
        let tmp = dir.join(format!(".{name}.tmp"));
        std::fs::write(&tmp, data)?;
        std::fs::rename(&tmp, dir.join(name))?;
    }
    Ok(())
}

/// Run one check and record the outcome.
pub async fn run_and_record(state_dir: &Path) {
    {
        let mut s = STATUS.lock().unwrap_or_else(|e| e.into_inner());
        if s.running {
            return;
        }
        s.running = true;
    }
    let r = check_now(state_dir).await;
    let mut s = STATUS.lock().unwrap_or_else(|e| e.into_inner());
    s.running = false;
    s.last_check_ms = Some(crate::domain::UnixMillis::now().0);
    match r {
        Ok(m) => {
            s.last_result = Some(m);
            s.last_error = None;
        }
        Err(e) => {
            tracing::warn!(kind = "geoip", "update check failed: {e}");
            s.last_error = Some(e);
        }
    }
}

#[cfg(test)]
mod tests;
