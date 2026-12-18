//! Configuration loading and validation. Unknown keys and out-of-range values
//! are rejected with a clear corrective message; IVM never starts on a
//! partially understood configuration.

use crate::domain::ObserverId;
use serde::{Deserialize, Serialize};
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::time::Duration;

pub const DEFAULT_CONFIG_PATH: &str = "/etc/ivm/config.toml";
pub const ENV_CONFIG: &str = "IVM_CONFIG";
pub const ENV_LOG: &str = "IVM_LOG";

#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    #[error("configuration file {path} not found; run `ivm init` or pass --config")]
    NotFound { path: PathBuf },
    #[error("cannot read configuration file {path}: {source}")]
    Read {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("configuration file {path} is invalid: {message}")]
    Parse { path: PathBuf, message: String },
    #[error("invalid configuration value `{field}`: {message}")]
    Invalid {
        field: &'static str,
        message: String,
    },
    #[error("invalid environment variable {name}: {message}")]
    Env { name: &'static str, message: String },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    pub observer: ObserverConfig,
    #[serde(default)]
    pub paths: PathsConfig,
    #[serde(default)]
    pub collection: CollectionConfig,
    #[serde(default)]
    pub runtime: RuntimeConfig,
    #[serde(default)]
    pub logging: LoggingConfig,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ObserverConfig {
    /// Stable identifier for this observation point.
    pub id: ObserverId,
    /// Human-readable location label, for example "Mother server (Tehran)".
    pub label: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PathsConfig {
    pub state_dir: PathBuf,
    /// Root of the proc filesystem. Only tests should change this.
    pub proc_root: PathBuf,
}

impl Default for PathsConfig {
    fn default() -> Self {
        Self {
            state_dir: PathBuf::from("/var/lib/ivm"),
            proc_root: PathBuf::from("/proc"),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CollectionConfig {
    pub host_interval_secs: u64,
    pub host_deadline_ms: u64,
}

impl Default for CollectionConfig {
    fn default() -> Self {
        Self {
            host_interval_secs: 10,
            host_deadline_ms: 2_000,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RuntimeConfig {
    /// Maximum simultaneously running lightweight collector jobs.
    pub max_inflight_light: usize,
    /// Upper bound on graceful shutdown before remaining work is aborted.
    pub shutdown_grace_ms: u64,
}

impl Default for RuntimeConfig {
    fn default() -> Self {
        Self {
            max_inflight_light: 4,
            shutdown_grace_ms: 5_000,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LogFormat {
    Text,
    Json,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LoggingConfig {
    pub level: String,
    pub format: LogFormat,
}

impl Default for LoggingConfig {
    fn default() -> Self {
        Self {
            level: "info".into(),
            format: LogFormat::Text,
        }
    }
}

pub const LOG_LEVELS: [&str; 5] = ["error", "warn", "info", "debug", "trace"];

impl Config {
    pub fn host_interval(&self) -> Duration {
        Duration::from_secs(self.collection.host_interval_secs)
    }
    pub fn host_deadline(&self) -> Duration {
        Duration::from_millis(self.collection.host_deadline_ms)
    }
    pub fn database_path(&self) -> PathBuf {
        self.paths.state_dir.join("ivm.db")
    }
    pub fn key_path(&self) -> PathBuf {
        self.paths.state_dir.join("keys").join("master.key")
    }

    /// A safe starting configuration written by `ivm init`.
    pub fn example(state_dir: &Path) -> Self {
        Self {
            observer: ObserverConfig {
                id: ObserverId::new("mother").expect("static id is valid"),
                label: "Mother server".into(),
            },
            paths: PathsConfig {
                state_dir: state_dir.to_path_buf(),
                proc_root: PathBuf::from("/proc"),
            },
            collection: CollectionConfig::default(),
            runtime: RuntimeConfig::default(),
            logging: LoggingConfig::default(),
        }
    }

    pub fn parse(path: &Path, text: &str) -> Result<Self, ConfigError> {
        let cfg: Config = toml::from_str(text).map_err(|e| ConfigError::Parse {
            path: path.to_path_buf(),
            message: e.message().to_string(),
        })?;
        cfg.validate()?;
        Ok(cfg)
    }

    pub fn load(path: &Path) -> Result<Self, ConfigError> {
        let text = match std::fs::read_to_string(path) {
            Ok(t) => t,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                return Err(ConfigError::NotFound {
                    path: path.to_path_buf(),
                });
            }
            Err(e) => {
                return Err(ConfigError::Read {
                    path: path.to_path_buf(),
                    source: e,
                });
            }
        };
        Self::parse(path, &text)
    }

    pub fn to_toml(&self) -> String {
        toml::to_string_pretty(self).expect("config serializes")
    }

    pub fn validate(&self) -> Result<(), ConfigError> {
        let label = self.observer.label.trim();
        if label.is_empty() || label.chars().count() > 80 || label.chars().any(char::is_control) {
            return Err(ConfigError::Invalid {
                field: "observer.label",
                message: "must be 1-80 printable characters".into(),
            });
        }
        if !self.paths.state_dir.is_absolute() {
            return Err(ConfigError::Invalid {
                field: "paths.state_dir",
                message: "must be an absolute path".into(),
            });
        }
        if !self.paths.proc_root.is_absolute() {
            return Err(ConfigError::Invalid {
                field: "paths.proc_root",
                message: "must be an absolute path".into(),
            });
        }
        let c = &self.collection;
        if !(1..=3600).contains(&c.host_interval_secs) {
            return Err(ConfigError::Invalid {
                field: "collection.host_interval_secs",
                message: "must be between 1 and 3600".into(),
            });
        }
        if c.host_deadline_ms < 10 || c.host_deadline_ms >= c.host_interval_secs * 1000 {
            return Err(ConfigError::Invalid {
                field: "collection.host_deadline_ms",
                message: "must be at least 10 and shorter than the interval".into(),
            });
        }
        if !(1..=64).contains(&self.runtime.max_inflight_light) {
            return Err(ConfigError::Invalid {
                field: "runtime.max_inflight_light",
                message: "must be between 1 and 64".into(),
            });
        }
        if !(100..=60_000).contains(&self.runtime.shutdown_grace_ms) {
            return Err(ConfigError::Invalid {
                field: "runtime.shutdown_grace_ms",
                message: "must be between 100 and 60000".into(),
            });
        }
        if !LOG_LEVELS.contains(&self.logging.level.as_str()) {
            return Err(ConfigError::Invalid {
                field: "logging.level",
                message: format!("must be one of {}", LOG_LEVELS.join(", ")),
            });
        }
        Ok(())
    }
}

/// Environment inputs IVM reads, validated up front so an invalid inherited
/// environment produces a clear error instead of surprising behaviour.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct EnvInputs {
    pub config_path: Option<PathBuf>,
    pub log_level: Option<String>,
}

impl EnvInputs {
    pub fn from_process() -> Result<Self, ConfigError> {
        Self::from_values(std::env::var_os(ENV_CONFIG), std::env::var_os(ENV_LOG))
    }

    pub fn from_values(
        config: Option<OsString>,
        log: Option<OsString>,
    ) -> Result<Self, ConfigError> {
        let config_path = match config {
            None => None,
            Some(v) => {
                let s = v.into_string().map_err(|_| ConfigError::Env {
                    name: ENV_CONFIG,
                    message: "is not valid UTF-8".into(),
                })?;
                if s.is_empty() {
                    return Err(ConfigError::Env {
                        name: ENV_CONFIG,
                        message: "is empty".into(),
                    });
                }
                let p = PathBuf::from(s);
                if !p.is_absolute() {
                    return Err(ConfigError::Env {
                        name: ENV_CONFIG,
                        message: "must be an absolute path".into(),
                    });
                }
                Some(p)
            }
        };
        let log_level = match log {
            None => None,
            Some(v) => {
                let s = v.into_string().map_err(|_| ConfigError::Env {
                    name: ENV_LOG,
                    message: "is not valid UTF-8".into(),
                })?;
                let s = s.trim().to_ascii_lowercase();
                if !LOG_LEVELS.contains(&s.as_str()) {
                    return Err(ConfigError::Env {
                        name: ENV_LOG,
                        message: format!("must be one of {}", LOG_LEVELS.join(", ")),
                    });
                }
                Some(s)
            }
        };
        Ok(Self {
            config_path,
            log_level,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base() -> String {
        Config::example(Path::new("/var/lib/ivm")).to_toml()
    }

    #[test]
    fn example_round_trips() {
        let c = Config::parse(Path::new("x"), &base()).expect("valid");
        assert_eq!(c, Config::example(Path::new("/var/lib/ivm")));
    }

    #[test]
    fn minimal_config_uses_defaults() {
        let c = Config::parse(Path::new("x"), "[observer]\nid = \"m1\"\nlabel = \"M\"\n")
            .expect("valid");
        assert_eq!(c.collection.host_interval_secs, 10);
        assert_eq!(c.paths.state_dir, PathBuf::from("/var/lib/ivm"));
    }

    #[test]
    fn rejects_unknown_keys_and_bad_values() {
        let p = Path::new("x");
        assert!(matches!(
            Config::parse(p, &format!("{}\nsurprise = 1\n", base())),
            Err(ConfigError::Parse { .. })
        ));
        assert!(matches!(
            Config::parse(p, "[observer]\nid = \"Bad Id\"\nlabel = \"M\"\n"),
            Err(ConfigError::Parse { .. })
        ));
        let bad_interval = base().replace("host_interval_secs = 10", "host_interval_secs = 0");
        assert!(matches!(
            Config::parse(p, &bad_interval),
            Err(ConfigError::Invalid {
                field: "collection.host_interval_secs",
                ..
            })
        ));
        let bad_deadline = base().replace("host_deadline_ms = 2000", "host_deadline_ms = 10000");
        assert!(matches!(
            Config::parse(p, &bad_deadline),
            Err(ConfigError::Invalid {
                field: "collection.host_deadline_ms",
                ..
            })
        ));
        let rel = base().replace("state_dir = \"/var/lib/ivm\"", "state_dir = \"relative\"");
        assert!(matches!(
            Config::parse(p, &rel),
            Err(ConfigError::Invalid {
                field: "paths.state_dir",
                ..
            })
        ));
        let lvl = base().replace("level = \"info\"", "level = \"loud\"");
        assert!(matches!(
            Config::parse(p, &lvl),
            Err(ConfigError::Invalid {
                field: "logging.level",
                ..
            })
        ));
    }

    #[test]
    fn shipped_example_config_is_valid() {
        let c = Config::parse(
            Path::new("ivm.example.toml"),
            include_str!("../config/ivm.example.toml"),
        )
        .expect("valid");
        assert_eq!(c, Config::example(Path::new("/var/lib/ivm")));
    }

    #[test]
    fn missing_file_is_reported() {
        let e = Config::load(Path::new("/nonexistent/ivm/config.toml")).unwrap_err();
        assert!(matches!(e, ConfigError::NotFound { .. }));
        assert!(e.to_string().contains("ivm init"));
    }

    #[test]
    fn env_inputs_validate() {
        use std::os::unix::ffi::OsStringExt;
        assert_eq!(
            EnvInputs::from_values(None, None).unwrap(),
            EnvInputs::default()
        );
        assert!(EnvInputs::from_values(Some("relative.toml".into()), None).is_err());
        assert!(EnvInputs::from_values(Some("".into()), None).is_err());
        assert!(EnvInputs::from_values(Some(OsString::from_vec(vec![0x2f, 0xff])), None).is_err());
        assert!(EnvInputs::from_values(None, Some("verbose".into())).is_err());
        let ok =
            EnvInputs::from_values(Some("/etc/ivm/c.toml".into()), Some(" DEBUG ".into())).unwrap();
        assert_eq!(ok.log_level.as_deref(), Some("debug"));
    }
}
