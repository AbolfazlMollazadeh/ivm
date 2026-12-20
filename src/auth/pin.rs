//! Login credential parsing, normalization and setup policy (A01).
//!
//! A credential is either a numeric login code or a password.
//!
//! Digit mapping, identical in CLI, browser and server:
//! * ASCII `0`-`9` (U+0030-U+0039)
//! * Persian (Extended Arabic-Indic) `۰`-`۹` (U+06F0-U+06F9)
//! * Arabic-Indic `٠`-`٩` (U+0660-U+0669)
//!
//! Each maps to the ASCII digit of the same value. Input made only of
//! digits is a login code of 6 to 32 digits (six-digit PINs of earlier
//! releases keep working). Anything else is a password of 10 to 128
//! characters without control characters or surrounding whitespace. Input
//! is never trimmed or truncated.

use crate::redact::SecretString;
use crate::secrets::random_bytes;

/// Length of legacy PINs (still accepted at login).
pub const PIN_LEN: usize = 6;
/// Minimum length of a chosen login code.
pub const CODE_LEN: usize = 8;
/// Length of generated login codes.
pub const GENERATED_LEN: usize = 10;
pub const MAX_CODE_LEN: usize = 32;
pub const MIN_PASSWORD: usize = 10;
pub const MAX_PASSWORD: usize = 128;

/// A validated credential, digits already normalized to ASCII.
#[derive(Clone, PartialEq, Eq)]
pub struct Pin(SecretString);

impl std::fmt::Debug for Pin {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Pin([REDACTED])")
    }
}

impl Pin {
    pub fn as_str(&self) -> &str {
        self.0.expose()
    }
    pub fn is_code(&self) -> bool {
        self.as_str().bytes().all(|b| b.is_ascii_digit())
    }
    /// What the login page needs to render the right input. The length of
    /// a password is never revealed.
    pub fn kind(&self) -> CredentialKind {
        if self.is_code() {
            CredentialKind::Code {
                length: self.as_str().len(),
            }
        } else {
            CredentialKind::Password
        }
    }
}

/// Stored next to the verifier so the login page can show a keypad with the
/// right number of cells or a password field.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum CredentialKind {
    Code { length: usize },
    Password,
}

impl Default for CredentialKind {
    fn default() -> Self {
        Self::Code { length: PIN_LEN }
    }
}

/// Settings key holding the [`CredentialKind`] of the current verifier.
pub const KIND_SETTING: &str = "auth.credential_kind";

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum PinFormatError {
    #[error("a login code has 6 to 32 digits; a password has 10 to 128 characters")]
    WrongLength,
    #[error("the credential contains characters that are not allowed")]
    NotDigits,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum PinPolicyError {
    #[error("all digits are the same")]
    Repeated,
    #[error("the digits form a simple sequence")]
    Sequential,
    #[error("this code is too common")]
    Common,
    #[error("a new login code needs at least eight digits")]
    TooShort,
    #[error("the password is too simple")]
    Weak,
}

/// Map one character to an ASCII digit, per the table above.
pub fn normalize_digit(c: char) -> Option<char> {
    let v = match c {
        '0'..='9' => c as u32 - '0' as u32,
        '\u{06F0}'..='\u{06F9}' => c as u32 - 0x06F0,
        '\u{0660}'..='\u{0669}' => c as u32 - 0x0660,
        _ => return None,
    };
    char::from_digit(v, 10)
}

/// Parse untrusted input into a credential. No trimming: surrounding
/// whitespace is part of the input, so what was typed is what is checked.
pub fn parse(input: &str) -> Result<Pin, PinFormatError> {
    let n = input.chars().count();
    if n == 0 || n > MAX_PASSWORD {
        return Err(PinFormatError::WrongLength);
    }
    if input.chars().all(|c| normalize_digit(c).is_some()) {
        if !(PIN_LEN..=MAX_CODE_LEN).contains(&n) {
            return Err(PinFormatError::WrongLength);
        }
        return Ok(Pin(SecretString::new(
            input
                .chars()
                .filter_map(normalize_digit)
                .collect::<String>(),
        )));
    }
    if input.chars().any(char::is_control)
        || input.starts_with(char::is_whitespace)
        || input.ends_with(char::is_whitespace)
    {
        return Err(PinFormatError::NotDigits);
    }
    // Short input with a stray non-digit is a mistyped code, not a password.
    if n < MIN_PASSWORD {
        return Err(
            if n <= MAX_CODE_LEN && input.chars().any(|c| normalize_digit(c).is_some()) {
                PinFormatError::NotDigits
            } else {
                PinFormatError::WrongLength
            },
        );
    }
    Ok(Pin(SecretString::new(
        input
            .chars()
            .map(|c| normalize_digit(c).unwrap_or(c))
            .collect::<String>(),
    )))
}

const COMMON: &[&str] = &[
    "123123", "121212", "112233", "111222", "131313", "102030", "101010", "202020", "123321",
    "654456", "159753", "147258", "258369", "147369", "159357", "696969", "520520", "100200",
    "000123", "123000", "098765", "135790", "246810", "007007", "999000", "000999", "110110",
    "212121", "232323", "313131",
];

/// Setup policy, applied when a credential is set, not at login: codes
/// need at least eight digits that are not repeated, sequential (with
/// wraparound, both directions), mirrored halves or common; passwords need
/// some variety.
pub fn check_policy(pin: &Pin) -> Result<(), PinPolicyError> {
    if !pin.is_code() {
        let distinct: std::collections::HashSet<char> = pin.as_str().chars().collect();
        return if distinct.len() < 4 {
            Err(PinPolicyError::Weak)
        } else {
            Ok(())
        };
    }
    let d: Vec<u8> = pin.as_str().bytes().map(|b| b - b'0').collect();
    if d.iter().all(|&x| x == d[0]) {
        return Err(PinPolicyError::Repeated);
    }
    let step_up = d.windows(2).all(|w| w[1] == (w[0] + 1) % 10);
    let step_down = d.windows(2).all(|w| (w[1] + 1) % 10 == w[0]);
    if step_up || step_down {
        return Err(PinPolicyError::Sequential);
    }
    let h = d.len() / 2;
    if COMMON.contains(&pin.as_str()) || (d.len().is_multiple_of(2) && d[..h] == d[h..]) {
        return Err(PinPolicyError::Common);
    }
    if d.len() < CODE_LEN {
        return Err(PinPolicyError::TooShort);
    }
    Ok(())
}

/// Generate a uniformly random ten-digit login code from the OS CSPRNG
/// that passes policy.
pub fn generate() -> Result<Pin, crate::secrets::SecretError> {
    const MODULUS: u64 = 10_000_000_000;
    // Largest multiple of MODULUS that fits in u64.
    const LIMIT: u64 = u64::MAX - u64::MAX % MODULUS;
    loop {
        let v = u64::from_le_bytes(random_bytes::<8>()?);
        if v >= LIMIT {
            continue;
        }
        let pin = Pin(SecretString::new(format!("{:010}", v % MODULUS)));
        if check_policy(&pin).is_ok() {
            return Ok(pin);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn leading_zero_preserved() {
        assert_eq!(parse("012589").unwrap().as_str(), "012589");
        assert_eq!(parse("00041795").unwrap().as_str(), "00041795");
    }

    #[test]
    fn persian_and_arabic_indic_digits_map_to_ascii() {
        assert_eq!(parse("۰۱۲۵۸۹").unwrap().as_str(), "012589");
        assert_eq!(parse("٠١٢٥٨٩").unwrap().as_str(), "012589");
        assert_eq!(parse("0۱2٥8۹").unwrap().as_str(), "012589");
    }

    #[test]
    fn length_rules_no_truncation() {
        for bad in ["", "1", "12345", "123456789012345678901234567890123"] {
            assert_eq!(
                parse(bad).unwrap_err(),
                PinFormatError::WrongLength,
                "{bad}"
            );
        }
        for ok in ["123456", "12345678", "1234567890123"] {
            assert_eq!(parse(ok).unwrap().as_str(), ok);
        }
        for bad in [
            "12345a",
            " 123456",
            "123456 ",
            "12 456",
            "+12345",
            "12345\u{0967}",
            "１２３４５６",
            "12345\n",
            "secret pass\n",
            " leading-space-pw",
        ] {
            assert!(parse(bad).is_err(), "{bad:?}");
        }
        let pw = parse("correct horse battery").unwrap();
        assert!(!pw.is_code());
        assert_eq!(pw.kind(), CredentialKind::Password);
        assert_eq!(
            parse("۰۱۲۵۸۹۴۷").unwrap().kind(),
            CredentialKind::Code { length: 8 }
        );
    }

    #[test]
    fn policy() {
        for p in [
            "00000000",
            "12345678",
            "87654321",
            "90123456",
            "12341234",
            "730416",
            "1111111111",
            "aaaaaaaaaa",
            "abababababab",
            "123123",
        ] {
            assert!(check_policy(&parse(p).unwrap()).is_err(), "{p}");
        }
        for p in ["01258947", "73041682", "481593027", "Gold-Panel-2026"] {
            assert!(check_policy(&parse(p).unwrap()).is_ok(), "{p}");
        }
    }

    #[test]
    fn generated_codes_are_valid_and_varied() {
        let mut seen = std::collections::HashSet::new();
        for _ in 0..200 {
            let p = generate().unwrap();
            assert_eq!(p.as_str().len(), GENERATED_LEN);
            assert!(check_policy(&p).is_ok());
            seen.insert(p.as_str().to_string());
        }
        assert!(seen.len() > 195);
    }

    #[test]
    fn debug_never_shows_digits() {
        assert_eq!(format!("{:?}", parse("012589").unwrap()), "Pin([REDACTED])");
    }
}
