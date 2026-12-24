//! Redaction of secrets from any text that may reach logs, errors, panic
//! output or support bundles. Secret-bearing values are typed (`SecretString`)
//! so they never format themselves; this module is the second line of defence
//! for text that came from elsewhere, such as an upstream error message.

use regex_lite::Regex;
use std::borrow::Cow;
use std::fmt;
use std::sync::LazyLock;
use zeroize::Zeroize;

pub const REDACTED: &str = "[REDACTED]";

struct Rule {
    re: Regex,
    replacement: &'static str,
}

static RULES: LazyLock<Vec<Rule>> = LazyLock::new(|| {
    let rule = |pattern: &str, replacement: &'static str| Rule {
        re: Regex::new(pattern).expect("static redaction pattern compiles"),
        replacement,
    };
    vec![
        // Telegram bot tokens: <digits>:<35-ish url-safe chars>
        rule(r"\b\d{5,12}:[A-Za-z0-9_-]{30,}", "[REDACTED-BOT-TOKEN]"),
        // user:password@ or token@ in any URL authority
        rule(r"(?i)\b([a-z][a-z0-9+.-]*://)[^/@\s]+@", "${1}[REDACTED]@"),
        // Secret-looking query or key=value pairs
        rule(
            r"(?i)\b(token|access_token|api[_-]?key|key|password|passwd|pass|secret|auth|authorization|sig|signature|pin|session)=([^&\s]+)",
            "${1}=[REDACTED]",
        ),
        // Authorization headers
        rule(
            r"(?i)\b(bearer|basic)\s+[A-Za-z0-9._~+/=-]{8,}",
            "${1} [REDACTED]",
        ),
        // UUIDs (VLESS/VMess identities, panel tokens)
        rule(
            r"(?i)\b[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}\b",
            "[REDACTED-UUID]",
        ),
        // Proxy share links carry credentials in the authority or payload
        rule(
            r"(?i)\b(vless|vmess|trojan|ss|hysteria2|hy2|tuic|socks5?|wireguard|wg)://\S+",
            "${1}://[REDACTED]",
        ),
        // Long opaque base64/hex blobs
        rule(r"\b[A-Za-z0-9+/_-]{40,}={0,2}", "[REDACTED-BLOB]"),
    ]
});

/// Remove secret-looking material from `input`.
pub fn redact(input: &str) -> Cow<'_, str> {
    let mut out: Cow<'_, str> = Cow::Borrowed(input);
    for rule in RULES.iter() {
        if rule.re.is_match(&out) {
            out = Cow::Owned(rule.re.replace_all(&out, rule.replacement).into_owned());
        }
    }
    out
}

/// A secret string that never prints itself and is wiped on drop.
#[derive(Clone, PartialEq, Eq)]
pub struct SecretString(String);

impl SecretString {
    pub fn new(s: impl Into<String>) -> Self {
        Self(s.into())
    }
    /// Deliberate access to the secret value.
    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for SecretString {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(REDACTED)
    }
}

impl fmt::Display for SecretString {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(REDACTED)
    }
}

impl Drop for SecretString {
    fn drop(&mut self) {
        self.0.zeroize();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Synthetic canaries; none of these are real credentials.
    const BOT: &str = "123456789:AAH-synthetic-CANARY-token-abcdefghijklmnop";
    const UUID: &str = "0b1c2d3e-4f50-4a6b-8c7d-9e0f1a2b3c4d";

    #[test]
    fn redacts_canaries() {
        let cases = [
            format!("POST https://api.telegram.org/bot{BOT}/sendMessage failed"),
            "fetch https://admin:CanaryPass99@panel.example.com:2053/x".to_string(),
            "GET /sub?token=CANARYTOKEN42&x=1".to_string(),
            "Authorization: Bearer CANARYBEARERVALUE123".to_string(),
            format!("vless://{UUID}@203.0.113.7:443?security=reality#n"),
            format!("config id {UUID}"),
            "blob QUJDREVGR0hJSktMTU5PUFFSU1RVVldYWVphYmNkZWZnaGlqa2xtbm9w".to_string(),
        ];
        for c in &cases {
            let r = redact(c);
            for canary in [
                BOT,
                UUID,
                "CanaryPass99",
                "CANARYTOKEN42",
                "CANARYBEARERVALUE123",
                "QUJDREVG",
            ] {
                assert!(!r.contains(canary), "leaked {canary} in {r}");
            }
        }
    }

    #[test]
    fn leaves_ordinary_text_alone() {
        let s = "uptime 1234.5 seconds from /proc/uptime on host mother";
        assert!(matches!(redact(s), Cow::Borrowed(_)));
    }

    #[test]
    fn secret_string_never_formats() {
        let s = SecretString::new("CANARY-SECRET");
        assert_eq!(format!("{s} {s:?}"), "[REDACTED] [REDACTED]");
        assert_eq!(s.expose(), "CANARY-SECRET");
    }
}
