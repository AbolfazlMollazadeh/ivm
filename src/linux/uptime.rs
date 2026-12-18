//! Host uptime from `/proc/uptime` and boot identity from
//! `/proc/sys/kernel/random/boot_id`.
//!
//! Source: proc(5). The first field of `/proc/uptime` is seconds since boot,
//! including time spent in suspend, as a decimal with two fractional digits.

use super::read_small;
use crate::domain::MissingReason;
use std::path::Path;

pub const KIND: &str = "host.uptime";
pub const SOURCE: &str = "/proc/uptime";

#[derive(Debug, Clone, PartialEq)]
pub struct UptimeSample {
    pub uptime_secs: f64,
    pub boot_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{reason:?}: {detail}")]
pub struct CollectError {
    pub reason: MissingReason,
    pub detail: String,
}

/// Parse the contents of `/proc/uptime`.
pub fn parse_proc_uptime(text: &str) -> Result<f64, CollectError> {
    let bad = |detail: &str| CollectError {
        reason: MissingReason::ParseError,
        detail: detail.to_string(),
    };
    let mut fields = text.split_ascii_whitespace();
    let first = fields.next().ok_or_else(|| bad("empty"))?;
    let second = fields.next().ok_or_else(|| bad("expected two fields"))?;
    if fields.next().is_some() {
        return Err(bad("expected exactly two fields"));
    }
    let valid = |s: &str| {
        !s.is_empty()
            && s.bytes().all(|b| b.is_ascii_digit() || b == b'.')
            && s.matches('.').count() <= 1
    };
    if !valid(first) || !valid(second) {
        return Err(bad("non-numeric field"));
    }
    let v: f64 = first.parse().map_err(|_| bad("non-numeric uptime"))?;
    if !v.is_finite() || v < 0.0 {
        return Err(bad("out of range"));
    }
    Ok(v)
}

fn parse_boot_id(text: &str) -> Option<String> {
    let t = text.trim();
    let ok = t.len() == 36
        && t.bytes().enumerate().all(|(i, b)| match i {
            8 | 13 | 18 | 23 => b == b'-',
            _ => b.is_ascii_hexdigit(),
        });
    ok.then(|| t.to_ascii_lowercase())
}

/// Collect uptime and boot id from `proc_root` (normally `/proc`).
pub fn collect(proc_root: &Path) -> Result<UptimeSample, CollectError> {
    let path = proc_root.join("uptime");
    let text = read_small(&path, 256).map_err(|e| CollectError {
        reason: match e.kind() {
            std::io::ErrorKind::NotFound => MissingReason::SourceUnavailable,
            std::io::ErrorKind::PermissionDenied => MissingReason::PermissionDenied,
            _ => MissingReason::CollectorFailed,
        },
        detail: format!("{}: {}", path.display(), e.kind()),
    })?;
    let uptime_secs = parse_proc_uptime(&text)?;
    let boot_id = read_small(&proc_root.join("sys/kernel/random/boot_id"), 128)
        .ok()
        .and_then(|s| parse_boot_id(&s));
    Ok(UptimeSample {
        uptime_secs,
        boot_id,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_real_format() {
        assert_eq!(
            parse_proc_uptime("350735.47 234388.90\n").unwrap(),
            350735.47
        );
        assert_eq!(parse_proc_uptime("0.00 0.00\n").unwrap(), 0.0);
    }

    #[test]
    fn rejects_malformed() {
        for s in [
            "",
            "abc def",
            "1.0",
            "1.0 2.0 3.0",
            "-1.0 2.0",
            "1e9 2",
            "1..2 3",
            "inf 0",
        ] {
            let e = parse_proc_uptime(s).unwrap_err();
            assert_eq!(e.reason, MissingReason::ParseError, "{s:?}");
        }
    }

    #[test]
    fn boot_id_validation() {
        assert_eq!(
            parse_boot_id("0B1C2D3E-4F50-4A6B-8C7D-9E0F1A2B3C4D\n").as_deref(),
            Some("0b1c2d3e-4f50-4a6b-8c7d-9e0f1a2b3c4d")
        );
        assert_eq!(parse_boot_id("not-a-boot-id"), None);
    }

    #[test]
    fn missing_source_is_unavailable_not_zero() {
        let dir = tempfile::tempdir().unwrap();
        let e = collect(dir.path()).unwrap_err();
        assert_eq!(e.reason, MissingReason::SourceUnavailable);
    }

    #[test]
    fn fixture_proc_root() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("uptime"), "42.50 80.00\n").unwrap();
        std::fs::create_dir_all(dir.path().join("sys/kernel/random")).unwrap();
        std::fs::write(
            dir.path().join("sys/kernel/random/boot_id"),
            "0b1c2d3e-4f50-4a6b-8c7d-9e0f1a2b3c4d\n",
        )
        .unwrap();
        let s = collect(dir.path()).unwrap();
        assert_eq!(s.uptime_secs, 42.5);
        assert!(s.boot_id.is_some());
    }

    #[test]
    fn real_host_uptime_is_positive() {
        // Runs against this machine's real /proc. Skipped silently only if
        // /proc is not mounted (not expected on Linux CI).
        if let Ok(s) = collect(Path::new("/proc")) {
            assert!(s.uptime_secs > 0.0);
        }
    }
}
