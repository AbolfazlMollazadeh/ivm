//! Six-digit PIN parsing, normalization and setup policy (A01).
//!
//! Digit mapping, identical in CLI, browser and server:
//! * ASCII `0`-`9` (U+0030-U+0039)
//! * Persian (Extended Arabic-Indic) `۰`-`۹` (U+06F0-U+06F9)
//! * Arabic-Indic `٠`-`٩` (U+0660-U+0669)
//!
//! Each maps to the ASCII digit of the same value. Anything else, including
//! whitespace, signs and other Unicode digits, is rejected. Exactly six
//! digits are required; longer input is rejected, never truncated.

use crate::redact::SecretString;
use crate::secrets::random_bytes;

pub const PIN_LEN: usize = 6;

/// A validated PIN: exactly six ASCII digits, leading zeros preserved.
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
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum PinFormatError {
    #[error("the access PIN must be exactly six digits")]
    WrongLength,
    #[error("the access PIN may contain digits only")]
    NotDigits,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum PinPolicyError {
    #[error("all six digits are the same")]
    Repeated,
    #[error("the digits form a simple sequence")]
    Sequential,
    #[error("this PIN is too common")]
    Common,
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

/// Parse untrusted input into a PIN. No trimming: surrounding whitespace is
/// an error, so what the operator typed is exactly what is checked.
pub fn parse(input: &str) -> Result<Pin, PinFormatError> {
    let mut out = String::with_capacity(PIN_LEN);
    for (i, c) in input.chars().enumerate() {
        if i >= PIN_LEN {
            return Err(PinFormatError::WrongLength);
        }
        out.push(normalize_digit(c).ok_or(PinFormatError::NotDigits)?);
    }
    if out.len() != PIN_LEN {
        return Err(PinFormatError::WrongLength);
    }
    Ok(Pin(SecretString::new(out)))
}

const COMMON: &[&str] = &[
    "123123", "121212", "112233", "111222", "131313", "102030", "101010", "202020", "123321",
    "654456", "159753", "147258", "258369", "147369", "159357", "696969", "520520", "100200",
    "000123", "123000", "098765", "135790", "246810", "007007", "999000", "000999", "110110",
    "212121", "232323", "313131",
];

/// Setup policy: reject repeated, sequential (with wraparound, both
/// directions) and common PINs. Applied when a PIN is set, not at login.
pub fn check_policy(pin: &Pin) -> Result<(), PinPolicyError> {
    let d: Vec<u8> = pin.as_str().bytes().map(|b| b - b'0').collect();
    if d.iter().all(|&x| x == d[0]) {
        return Err(PinPolicyError::Repeated);
    }
    let step_up = d.windows(2).all(|w| w[1] == (w[0] + 1) % 10);
    let step_down = d.windows(2).all(|w| (w[1] + 1) % 10 == w[0]);
    if step_up || step_down {
        return Err(PinPolicyError::Sequential);
    }
    if COMMON.contains(&pin.as_str()) {
        return Err(PinPolicyError::Common);
    }
    Ok(())
}

/// Generate a uniformly random PIN from the OS CSPRNG that passes policy.
pub fn generate() -> Result<Pin, crate::secrets::SecretError> {
    // 4_294_000_000 is the largest multiple of 1_000_000 below 2^32.
    const LIMIT: u32 = 4_294_000_000;
    loop {
        let v = u32::from_le_bytes(random_bytes::<4>()?);
        if v >= LIMIT {
            continue;
        }
        let pin = Pin(SecretString::new(format!("{:06}", v % 1_000_000)));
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
        assert_eq!(parse("000417").unwrap().as_str(), "000417");
    }

    #[test]
    fn persian_and_arabic_indic_digits_map_to_ascii() {
        assert_eq!(parse("۰۱۲۵۸۹").unwrap().as_str(), "012589");
        assert_eq!(parse("٠١٢٥٨٩").unwrap().as_str(), "012589");
        assert_eq!(parse("0۱2٥8۹").unwrap().as_str(), "012589");
    }

    #[test]
    fn exactly_six_digits_no_truncation() {
        for bad in ["", "1", "12345", "1234567", "12345678", "1234567890123"] {
            assert_eq!(
                parse(bad).unwrap_err(),
                PinFormatError::WrongLength,
                "{bad}"
            );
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
        ] {
            assert!(parse(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn policy() {
        for p in [
            "000000", "999999", "123456", "234567", "890123", "987654", "543210", "109876",
            "123123", "112233",
        ] {
            assert!(check_policy(&parse(p).unwrap()).is_err(), "{p}");
        }
        for p in ["012589", "730416", "481593"] {
            assert!(check_policy(&parse(p).unwrap()).is_ok(), "{p}");
        }
    }

    #[test]
    fn generated_pins_are_valid_and_varied() {
        let mut seen = std::collections::HashSet::new();
        for _ in 0..200 {
            let p = generate().unwrap();
            assert_eq!(p.as_str().len(), 6);
            assert!(check_policy(&p).is_ok());
            seen.insert(p.as_str().to_string());
        }
        assert!(seen.len() > 190);
    }

    #[test]
    fn debug_never_shows_digits() {
        assert_eq!(format!("{:?}", parse("012589").unwrap()), "Pin([REDACTED])");
    }
}
