//! Shared domain vocabulary: identifiers, units, outcomes, freshness and
//! observations. This module has no dependency on storage, web or transport,
//! so the CLI, API and bot all use the same definitions (E02).

use serde::{Deserialize, Serialize};
use std::fmt;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// Error returned when an identifier fails validation.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("invalid {kind} identifier: {reason}")]
pub struct IdError {
    pub kind: &'static str,
    pub reason: &'static str,
}

fn validate_id(kind: &'static str, s: &str) -> Result<(), IdError> {
    if s.is_empty() {
        return Err(IdError {
            kind,
            reason: "must not be empty",
        });
    }
    if s.len() > 64 {
        return Err(IdError {
            kind,
            reason: "must be at most 64 bytes",
        });
    }
    if !s.bytes().all(|b| {
        b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'.' || b == b'_'
    }) {
        return Err(IdError {
            kind,
            reason: "may contain only a-z, 0-9, '-', '.' and '_'",
        });
    }
    if !s.as_bytes()[0].is_ascii_alphanumeric() {
        return Err(IdError {
            kind,
            reason: "must start with a letter or digit",
        });
    }
    Ok(())
}

macro_rules! id_type {
    ($name:ident, $kind:literal) => {
        #[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
        #[serde(try_from = "String", into = "String")]
        pub struct $name(String);

        impl $name {
            pub fn new(s: impl Into<String>) -> Result<Self, IdError> {
                let s = s.into();
                validate_id($kind, &s)?;
                Ok(Self(s))
            }
            pub fn as_str(&self) -> &str {
                &self.0
            }
        }
        impl TryFrom<String> for $name {
            type Error = IdError;
            fn try_from(s: String) -> Result<Self, IdError> {
                Self::new(s)
            }
        }
        impl From<$name> for String {
            fn from(v: $name) -> String {
                v.0
            }
        }
        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(&self.0)
            }
        }
    };
}

id_type!(ObserverId, "observer");
id_type!(TaskId, "task");

/// Milliseconds since the Unix epoch, UTC. Wall-clock time is only used for
/// labelling records; all scheduling uses the monotonic clock (E05).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct UnixMillis(pub i64);

impl UnixMillis {
    pub fn now() -> Self {
        Self::from_system_time(SystemTime::now())
    }
    pub fn from_system_time(t: SystemTime) -> Self {
        match t.duration_since(UNIX_EPOCH) {
            Ok(d) => Self(i64::try_from(d.as_millis()).unwrap_or(i64::MAX)),
            Err(e) => Self(-i64::try_from(e.duration().as_millis()).unwrap_or(i64::MAX)),
        }
    }
    /// Age relative to `now`. Negative ages (a clock step backwards) are
    /// reported as `None` instead of being clamped to zero.
    pub fn age_at(self, now: UnixMillis) -> Option<Duration> {
        let d = now.0.checked_sub(self.0)?;
        u64::try_from(d).ok().map(Duration::from_millis)
    }
    /// RFC 3339 rendering in UTC.
    pub fn to_rfc3339(self) -> String {
        let nanos = i128::from(self.0) * 1_000_000;
        match time::OffsetDateTime::from_unix_timestamp_nanos(nanos) {
            Ok(t) => t
                .format(&time::format_description::well_known::Rfc3339)
                .unwrap_or_else(|_| format!("{}ms", self.0)),
            Err(_) => format!("{}ms", self.0),
        }
    }
}

/// Units shared by every interface. Persisted as their string form.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Unit {
    Seconds,
    Milliseconds,
    Bytes,
    BytesPerSecond,
    Percent,
    Count,
}

impl Unit {
    pub const fn as_str(self) -> &'static str {
        match self {
            Unit::Seconds => "seconds",
            Unit::Milliseconds => "milliseconds",
            Unit::Bytes => "bytes",
            Unit::BytesPerSecond => "bytes_per_second",
            Unit::Percent => "percent",
            Unit::Count => "count",
        }
    }
    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "seconds" => Unit::Seconds,
            "milliseconds" => Unit::Milliseconds,
            "bytes" => Unit::Bytes,
            "bytes_per_second" => Unit::BytesPerSecond,
            "percent" => Unit::Percent,
            "count" => Unit::Count,
            _ => return None,
        })
    }
}

/// Result state of one collection attempt.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    /// A value was measured.
    Ok,
    /// The source exists but the measurement could not be taken.
    Failed,
    /// The metric is not available on this host (denied, unsupported, missing).
    Unavailable,
    /// The attempt reached or passed its deadline.
    TimedOut,
}

impl Outcome {
    pub const fn as_str(self) -> &'static str {
        match self {
            Outcome::Ok => "ok",
            Outcome::Failed => "failed",
            Outcome::Unavailable => "unavailable",
            Outcome::TimedOut => "timed_out",
        }
    }
    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "ok" => Outcome::Ok,
            "failed" => Outcome::Failed,
            "unavailable" => Outcome::Unavailable,
            "timed_out" => Outcome::TimedOut,
            _ => return None,
        })
    }
}

/// Why a value is missing. A missing value always carries a reason and is
/// never confused with a measured zero (E03).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MissingReason {
    NotYetCollected,
    PermissionDenied,
    Unsupported,
    SourceUnavailable,
    ParseError,
    CollectorFailed,
    TimedOut,
    /// First reading of a counter: a rate needs a second sample.
    Baseline,
    /// Counter went backwards, the host rebooted or the device changed.
    CounterReset,
}

impl MissingReason {
    pub const fn as_str(self) -> &'static str {
        match self {
            MissingReason::NotYetCollected => "not_yet_collected",
            MissingReason::PermissionDenied => "permission_denied",
            MissingReason::Unsupported => "unsupported",
            MissingReason::SourceUnavailable => "source_unavailable",
            MissingReason::ParseError => "parse_error",
            MissingReason::CollectorFailed => "collector_failed",
            MissingReason::TimedOut => "timed_out",
            MissingReason::Baseline => "baseline",
            MissingReason::CounterReset => "counter_reset",
        }
    }
    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "not_yet_collected" => MissingReason::NotYetCollected,
            "permission_denied" => MissingReason::PermissionDenied,
            "unsupported" => MissingReason::Unsupported,
            "source_unavailable" => MissingReason::SourceUnavailable,
            "parse_error" => MissingReason::ParseError,
            "collector_failed" => MissingReason::CollectorFailed,
            "timed_out" => MissingReason::TimedOut,
            "baseline" => MissingReason::Baseline,
            "counter_reset" => MissingReason::CounterReset,
            _ => return None,
        })
    }
}

/// A measured value or the reason it is missing.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum Reading {
    Present { value: f64 },
    Missing { reason: MissingReason },
}

impl Reading {
    pub fn value(&self) -> Option<f64> {
        match self {
            Reading::Present { value } => Some(*value),
            Reading::Missing { .. } => None,
        }
    }
}

/// Freshness is computed from sample age and expected interval, and is kept
/// independent of whether the last attempt succeeded (E03).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Freshness {
    /// Last sample is younger than the stale threshold.
    Fresh,
    /// A sample exists but is older than the stale threshold.
    Stale,
    /// No sample exists.
    Missing,
    /// The sample is timestamped in the future relative to this host's clock.
    ClockSkew,
}

/// A sample is stale when older than this many expected intervals.
pub const STALE_AFTER_INTERVALS: u32 = 3;

impl Freshness {
    pub fn classify(last: Option<UnixMillis>, now: UnixMillis, interval: Duration) -> Self {
        let Some(last) = last else {
            return Freshness::Missing;
        };
        match last.age_at(now) {
            None => Freshness::ClockSkew,
            Some(age) if age > interval * STALE_AFTER_INTERVALS => Freshness::Stale,
            Some(_) => Freshness::Fresh,
        }
    }
    pub const fn as_str(self) -> &'static str {
        match self {
            Freshness::Fresh => "fresh",
            Freshness::Stale => "stale",
            Freshness::Missing => "missing",
            Freshness::ClockSkew => "clock_skew",
        }
    }
}

/// Scope of an observation: what the observer can actually see (S04).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Scope {
    /// The Linux host IVM runs on.
    Host,
    /// A container namespace, which may hide host-wide values.
    Container,
}

impl Scope {
    pub const fn as_str(self) -> &'static str {
        match self {
            Scope::Host => "host",
            Scope::Container => "container",
        }
    }
}

/// One persisted observation (E03).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Observation {
    pub observer: ObserverId,
    pub task: TaskId,
    /// What was observed, for example `host`.
    pub subject: String,
    /// Metric kind, for example `host.uptime`.
    pub kind: String,
    pub observed_at: UnixMillis,
    /// Index of the scheduled slot that produced this sample.
    pub scheduled_slot: u64,
    pub reading: Reading,
    pub unit: Unit,
    pub outcome: Outcome,
    pub duration_ms: u64,
    /// Documented source, for example `/proc/uptime`.
    pub source: String,
    /// Kernel boot identifier at sample time, used to detect reboots.
    pub boot_id: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_validate() {
        assert!(ObserverId::new("mother-1").is_ok());
        assert!(ObserverId::new("").is_err());
        assert!(ObserverId::new("Mother").is_err());
        assert!(ObserverId::new("-x").is_err());
        assert!(ObserverId::new("a".repeat(65)).is_err());
        assert!(TaskId::new("host.uptime").is_ok());
        assert!(TaskId::new("bad id").is_err());
    }

    #[test]
    fn freshness_distinguishes_missing_stale_and_skew() {
        let i = Duration::from_secs(10);
        let now = UnixMillis(1_000_000);
        assert_eq!(Freshness::classify(None, now, i), Freshness::Missing);
        assert_eq!(
            Freshness::classify(Some(UnixMillis(995_000)), now, i),
            Freshness::Fresh
        );
        // exactly 3 intervals old is still fresh; strictly older is stale
        assert_eq!(
            Freshness::classify(Some(UnixMillis(970_000)), now, i),
            Freshness::Fresh
        );
        assert_eq!(
            Freshness::classify(Some(UnixMillis(969_999)), now, i),
            Freshness::Stale
        );
        assert_eq!(
            Freshness::classify(Some(UnixMillis(1_000_001)), now, i),
            Freshness::ClockSkew
        );
    }

    #[test]
    fn zero_is_a_value_not_missing() {
        let r = Reading::Present { value: 0.0 };
        assert_eq!(r.value(), Some(0.0));
        let m = Reading::Missing {
            reason: MissingReason::NotYetCollected,
        };
        assert_eq!(m.value(), None);
    }

    #[test]
    fn unit_and_outcome_round_trip() {
        for u in [
            Unit::Seconds,
            Unit::Milliseconds,
            Unit::Bytes,
            Unit::BytesPerSecond,
            Unit::Percent,
            Unit::Count,
        ] {
            assert_eq!(Unit::parse(u.as_str()), Some(u));
        }
        for o in [
            Outcome::Ok,
            Outcome::Failed,
            Outcome::Unavailable,
            Outcome::TimedOut,
        ] {
            assert_eq!(Outcome::parse(o.as_str()), Some(o));
        }
    }

    #[test]
    fn rfc3339_rendering() {
        assert_eq!(UnixMillis(0).to_rfc3339(), "1970-01-01T00:00:00Z");
    }
}
