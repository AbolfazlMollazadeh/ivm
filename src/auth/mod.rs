//! Single-administrator access: PIN verifier, persistent rate limits and
//! opaque sessions (A01-A03).

pub mod pin;

use crate::domain::UnixMillis;
use crate::redact::SecretString;
use crate::secrets::{MasterKey, SecretError, random_bytes};
use argon2::password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString};
use argon2::{Algorithm, Argon2, Params, Version};
use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use pin::Pin;
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use sha2::{Digest, Sha256};
use std::net::IpAddr;
use std::time::Duration;

/// Argon2id parameters: OWASP Password Storage Cheat Sheet minimum
/// recommendation (m = 19 MiB, t = 2, p = 1). Recalibrate on the reference
/// host in Phase 8; changing them only affects newly set PINs.
pub const ARGON2_M_KIB: u32 = 19_456;
pub const ARGON2_T: u32 = 2;
pub const ARGON2_P: u32 = 1;
pub const PEPPER_VERSION: i64 = 1;

#[derive(Debug, thiserror::Error)]
pub enum AuthError {
    #[error("database error: {0}")]
    Sql(#[from] rusqlite::Error),
    #[error(transparent)]
    Secret(#[from] SecretError),
    #[error("password hashing failed")]
    Hash,
    #[error("no access PIN is set; run `sudo ivm auth reset`")]
    NoPin,
}

fn argon2(pepper: &MasterKey) -> Result<Argon2<'_>, AuthError> {
    let params =
        Params::new(ARGON2_M_KIB, ARGON2_T, ARGON2_P, None).map_err(|_| AuthError::Hash)?;
    Argon2::new_with_secret(
        pepper.expose_bytes(),
        Algorithm::Argon2id,
        Version::V0x13,
        params,
    )
    .map_err(|_| AuthError::Hash)
}

/// Hash a PIN into a PHC string, keyed with the machine-local pepper.
pub fn hash_pin(pin: &Pin, pepper: &MasterKey) -> Result<String, AuthError> {
    let salt_bytes = random_bytes::<16>()?;
    let salt = SaltString::encode_b64(&salt_bytes).map_err(|_| AuthError::Hash)?;
    Ok(argon2(pepper)?
        .hash_password(pin.as_str().as_bytes(), &salt)
        .map_err(|_| AuthError::Hash)?
        .to_string())
}

pub fn verify_pin(pin: &Pin, phc: &str, pepper: &MasterKey) -> Result<bool, AuthError> {
    let parsed = PasswordHash::new(phc).map_err(|_| AuthError::Hash)?;
    Ok(argon2(pepper)?
        .verify_password(pin.as_str().as_bytes(), &parsed)
        .is_ok())
}

/// Current verifier and its generation.
pub fn load_verifier(conn: &Connection) -> Result<Option<(String, i64)>, AuthError> {
    Ok(conn
        .query_row(
            "SELECT phc, generation FROM auth_verifier WHERE id = 1",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?)
}

pub fn current_generation(conn: &Connection) -> Result<Option<i64>, AuthError> {
    Ok(load_verifier(conn)?.map(|(_, g)| g))
}

/// Replace the verifier atomically: bump the generation, revoke every
/// session and clear the lockout, keeping attempt history for audit (A02).
pub fn set_pin(
    conn: &mut Connection,
    phc: &str,
    actor: &str,
    now: UnixMillis,
) -> Result<i64, AuthError> {
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let previous: Option<i64> = tx
        .query_row(
            "SELECT generation FROM auth_verifier WHERE id = 1",
            [],
            |r| r.get(0),
        )
        .optional()?;
    let generation = previous.unwrap_or(0) + 1;
    tx.execute(
        "INSERT INTO auth_verifier(id, phc, pepper_version, generation, updated_ms) VALUES (1, ?1, ?2, ?3, ?4)
         ON CONFLICT(id) DO UPDATE SET phc = excluded.phc, pepper_version = excluded.pepper_version,
           generation = excluded.generation, updated_ms = excluded.updated_ms",
        params![phc, PEPPER_VERSION, generation, now.0],
    )?;
    tx.execute("DELETE FROM sessions", [])?;
    tx.execute("UPDATE auth_attempts SET state = 'cleared' WHERE state IN ('pending', 'failed', 'malformed')", [])?;
    tx.execute(
        "INSERT INTO audit(at_ms, actor, action, subject, outcome) VALUES (?1, ?2, 'auth.pin_set', 'admin', 'ok')",
        params![now.0, actor],
    )?;
    tx.commit()?;
    Ok(generation)
}

// ---------------------------------------------------------------- rate limits

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    pub per_source: u32,
    pub global: u32,
    pub window: Duration,
    pub daily: u32,
    pub daily_window: Duration,
}

/// Proposed starting limits (A02), subject to security review.
pub const DEFAULT_LIMITS: Limits = Limits {
    per_source: 5,
    global: 5,
    window: Duration::from_secs(15 * 60),
    daily: 10,
    daily_window: Duration::from_secs(24 * 3600),
};

/// Maximum retained attempt rows; older rows are pruned first.
pub const MAX_ATTEMPT_ROWS: i64 = 10_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Admission {
    /// Budget reserved; finish the attempt with this id.
    Reserved(i64),
    /// Budget exhausted. Retry after this long.
    Limited { retry_after: Duration },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AttemptEnd {
    Failed,
    Malformed,
    Succeeded,
}

/// Rate-limit key for a peer address. IPv4-mapped IPv6 becomes IPv4; other
/// IPv6 addresses are grouped by /64, since a single host usually controls
/// a whole /64.
pub fn source_key(ip: IpAddr) -> String {
    match ip {
        IpAddr::V4(v4) => v4.to_string(),
        IpAddr::V6(v6) => match v6.to_ipv4_mapped() {
            Some(v4) => v4.to_string(),
            None => {
                let s = v6.segments();
                format!("{:x}:{:x}:{:x}:{:x}::/64", s[0], s[1], s[2], s[3])
            }
        },
    }
}

fn ms(d: Duration) -> i64 {
    i64::try_from(d.as_millis()).unwrap_or(i64::MAX)
}

/// Atomically check every budget and reserve one attempt before any hashing.
/// Rows timestamped in the future (a clock step backwards) still count.
pub fn reserve(
    conn: &mut Connection,
    source: &str,
    now: UnixMillis,
    l: &Limits,
) -> Result<Admission, AuthError> {
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let counted = "state IN ('pending', 'failed', 'malformed')";
    let times = |sql_filter: &str,
                 since: i64,
                 src: Option<&str>|
     -> Result<Vec<i64>, rusqlite::Error> {
        let sql = format!(
            "SELECT at_ms FROM auth_attempts WHERE {counted} AND at_ms > ?1 {sql_filter} ORDER BY at_ms ASC"
        );
        let mut st = tx.prepare(&sql)?;
        let rows = match src {
            Some(s) => st
                .query_map(params![since, s], |r| r.get(0))?
                .collect::<Result<Vec<i64>, _>>()?,
            None => st
                .query_map(params![since], |r| r.get(0))?
                .collect::<Result<Vec<i64>, _>>()?,
        };
        Ok(rows)
    };
    let win = ms(l.window);
    let day = ms(l.daily_window);
    let checks = [
        (
            times("AND source = ?2", now.0 - win, Some(source))?,
            l.per_source,
            win,
        ),
        (times("", now.0 - win, None)?, l.global, win),
        (times("", now.0 - day, None)?, l.daily, day),
    ];
    let mut retry_at: Option<i64> = None;
    for (rows, limit, window) in &checks {
        let limit = *limit as usize;
        if rows.len() >= limit {
            // The oldest (len - limit + 1) rows must age out first.
            let pivot = rows[rows.len() - limit];
            let at = pivot + window;
            retry_at = Some(retry_at.map_or(at, |r| r.max(at)));
        }
    }
    if let Some(at) = retry_at {
        tx.commit()?;
        let wait = u64::try_from((at - now.0).max(1_000)).unwrap_or(u64::MAX);
        return Ok(Admission::Limited {
            retry_after: Duration::from_millis(wait),
        });
    }
    tx.execute(
        "INSERT INTO auth_attempts(at_ms, source, state) VALUES (?1, ?2, 'pending')",
        params![now.0, source],
    )?;
    let id = tx.last_insert_rowid();
    // Bound stored history.
    tx.execute(
        "DELETE FROM auth_attempts WHERE id IN (SELECT id FROM auth_attempts ORDER BY id DESC LIMIT -1 OFFSET ?1)",
        params![MAX_ATTEMPT_ROWS],
    )?;
    tx.commit()?;
    Ok(Admission::Reserved(id))
}

pub fn finish(conn: &Connection, id: i64, end: AttemptEnd) -> Result<(), AuthError> {
    let state = match end {
        AttemptEnd::Failed => "failed",
        AttemptEnd::Malformed => "malformed",
        AttemptEnd::Succeeded => "succeeded",
    };
    conn.execute(
        "UPDATE auth_attempts SET state = ?2 WHERE id = ?1 AND state = 'pending'",
        params![id, state],
    )?;
    Ok(())
}

// ------------------------------------------------------------------ sessions

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SessionPolicy {
    pub idle: Duration,
    pub absolute: Duration,
    pub max_active: u32,
}

pub const DEFAULT_SESSION_POLICY: SessionPolicy = SessionPolicy {
    idle: Duration::from_secs(30 * 60),
    absolute: Duration::from_secs(8 * 3600),
    max_active: 5,
};

pub struct NewSession {
    pub token: SecretString,
    pub csrf: SecretString,
    pub absolute_end: UnixMillis,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionInfo {
    token_hash: Vec<u8>,
    csrf_hash: Vec<u8>,
    pub issued: UnixMillis,
    pub absolute_end: UnixMillis,
    pub idle_end: UnixMillis,
}

fn sha256(s: &str) -> Vec<u8> {
    Sha256::digest(s.as_bytes()).to_vec()
}

fn token() -> Result<SecretString, AuthError> {
    Ok(SecretString::new(
        URL_SAFE_NO_PAD.encode(random_bytes::<32>()?),
    ))
}

/// CSRF token derived from the (HttpOnly) session token, so a reloaded page
/// can obtain it again from `/api/v1/session` without storing it in clear.
/// Another origin can neither read the cookie nor compute this value.
pub fn csrf_for(session_token: &str) -> SecretString {
    let mut h = Sha256::new();
    h.update(b"ivm-csrf-v1\0");
    h.update(session_token.as_bytes());
    SecretString::new(URL_SAFE_NO_PAD.encode(h.finalize()))
}

pub fn create_session(
    conn: &mut Connection,
    generation: i64,
    source: &str,
    now: UnixMillis,
    p: &SessionPolicy,
) -> Result<NewSession, AuthError> {
    let t = token()?;
    let c = csrf_for(t.expose());
    let end = UnixMillis(now.0 + ms(p.absolute));
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    tx.execute(
        "INSERT INTO sessions(token_hash, csrf_hash, generation, issued_ms, last_seen_ms, absolute_end_ms, source)
         VALUES (?1, ?2, ?3, ?4, ?4, ?5, ?6)",
        params![sha256(t.expose()), sha256(c.expose()), generation, now.0, end.0, source],
    )?;
    // Bound active sessions: drop the oldest beyond the limit.
    tx.execute(
        "DELETE FROM sessions WHERE token_hash IN
           (SELECT token_hash FROM sessions ORDER BY issued_ms DESC, rowid DESC LIMIT -1 OFFSET ?1)",
        params![p.max_active],
    )?;
    tx.commit()?;
    Ok(NewSession {
        token: t,
        csrf: c,
        absolute_end: end,
    })
}

/// Validate a presented session token. Expired or revoked sessions are
/// deleted. Activity refreshes the idle timer.
pub fn validate_session(
    conn: &Connection,
    presented: &str,
    now: UnixMillis,
    p: &SessionPolicy,
) -> Result<Option<SessionInfo>, AuthError> {
    if presented.is_empty() || presented.len() > 128 {
        return Ok(None);
    }
    let h = sha256(presented);
    let row: Option<(Vec<u8>, i64, i64, i64, i64)> = conn
        .query_row(
            "SELECT csrf_hash, generation, issued_ms, last_seen_ms, absolute_end_ms FROM sessions WHERE token_hash = ?1",
            [&h],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
        )
        .optional()?;
    let Some((csrf_hash, generation, issued, last_seen, abs_end)) = row else {
        return Ok(None);
    };
    let current = current_generation(conn)?;
    let idle_end = last_seen + ms(p.idle);
    // A clock step backwards beyond the issue time also invalidates.
    let valid = current == Some(generation)
        && now.0 < abs_end
        && now.0 < idle_end
        && now.0 >= issued - 60_000;
    if !valid {
        conn.execute("DELETE FROM sessions WHERE token_hash = ?1", [&h])?;
        return Ok(None);
    }
    if now.0 - last_seen >= 15_000 {
        conn.execute(
            "UPDATE sessions SET last_seen_ms = ?2 WHERE token_hash = ?1",
            params![h, now.0],
        )?;
    }
    Ok(Some(SessionInfo {
        token_hash: h,
        csrf_hash,
        issued: UnixMillis(issued),
        absolute_end: UnixMillis(abs_end),
        idle_end: UnixMillis((now.0 + ms(p.idle)).min(abs_end)),
    }))
}

impl SessionInfo {
    /// Names this session where requests are counted; never leaves the process.
    pub fn key(&self) -> &[u8] {
        &self.token_hash
    }
    /// Constant-time CSRF comparison.
    pub fn csrf_matches(&self, presented: &str) -> bool {
        use subtle::ConstantTimeEq;
        !presented.is_empty() && sha256(presented).ct_eq(&self.csrf_hash).into()
    }
}

pub fn revoke_session(conn: &Connection, info: &SessionInfo) -> Result<(), AuthError> {
    conn.execute(
        "DELETE FROM sessions WHERE token_hash = ?1",
        [&info.token_hash],
    )?;
    Ok(())
}

/// Sign every browser out (the login code stays valid).
pub fn revoke_all_sessions(conn: &Connection) -> Result<usize, AuthError> {
    Ok(conn.execute("DELETE FROM sessions", [])?)
}

pub fn active_sessions(conn: &Connection) -> Result<i64, AuthError> {
    Ok(conn.query_row("SELECT COUNT(*) FROM sessions", [], |r| r.get(0))?)
}

#[cfg(test)]
mod tests;
