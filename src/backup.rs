//! Backup, verification and restore (Phase 8), plus release rollback.
//!
//! A backup is one file (mode 0600) containing a consistent SQLite snapshot
//! (`VACUUM INTO`), the configuration, both key files and the web
//! certificate and key. Every entry carries a SHA-256; restore verifies the
//! whole archive before touching anything, keeps the replaced files as
//! `*.pre-restore`, and swaps each file atomically. Backups contain the
//! master key: store them like the key itself.

use std::io::Write;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use sha2::Digest;

use crate::config::Config;

const MAGIC: &[u8] = b"IVM-BACKUP-1\n";
const MAX_ENTRY: u64 = 2 << 30;

#[derive(Debug, thiserror::Error)]
pub enum BackupError {
    #[error("{0}")]
    Io(String),
    #[error("not an IVM backup or damaged: {0}")]
    Invalid(String),
    #[error("checksum mismatch for {0}; nothing was restored")]
    Checksum(String),
    #[error("{0}")]
    Refused(String),
}

impl From<std::io::Error> for BackupError {
    fn from(e: std::io::Error) -> Self {
        BackupError::Io(e.to_string())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Entry {
    /// Logical name: database, config, key, pepper, cert, cert_key.
    pub name: String,
    pub sha256: String,
    pub len: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Manifest {
    pub ivm_version: String,
    pub schema_version: i64,
    pub created_ms: i64,
    pub observer: String,
    pub entries: Vec<Entry>,
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn targets(cfg: &Config, config_path: &Path) -> Vec<(&'static str, PathBuf)> {
    let mut v = vec![
        ("config", config_path.to_path_buf()),
        ("key", cfg.key_path()),
        ("pepper", cfg.pepper_path()),
    ];
    if cfg.web.cert_path.is_file() && cfg.web.key_path.is_file() {
        v.push(("cert", cfg.web.cert_path.clone()));
        v.push(("cert_key", cfg.web.key_path.clone()));
    }
    v
}

/// Create a backup at `out`. The database snapshot is consistent even
/// while the engine runs (SQLite `VACUUM INTO`).
pub fn create(cfg: &Config, config_path: &Path, out: &Path) -> Result<Manifest, BackupError> {
    if out.exists() {
        return Err(BackupError::Refused(format!(
            "{} already exists",
            out.display()
        )));
    }
    let tmpdir = std::env::temp_dir().join(format!("ivm-backup-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmpdir);
    std::fs::create_dir_all(&tmpdir)?;
    let snap = tmpdir.join("db.sqlite");
    let res = (|| {
        let conn = rusqlite::Connection::open_with_flags(
            cfg.database_path(),
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
        )
        .map_err(|e| BackupError::Io(format!("database: {e}")))?;
        conn.execute("VACUUM INTO ?1", [snap.to_string_lossy().as_ref()])
            .map_err(|e| BackupError::Io(format!("snapshot: {e}")))?;
        let schema: i64 = conn
            .query_row(
                "SELECT COALESCE(MAX(version), 0) FROM schema_migrations",
                [],
                |r| r.get(0),
            )
            .unwrap_or(0);
        let mut files: Vec<(&str, PathBuf)> = vec![("database", snap.clone())];
        files.extend(targets(cfg, config_path));
        let mut entries = Vec::new();
        let mut blobs = Vec::new();
        for (name, path) in files {
            let data = std::fs::read(&path)
                .map_err(|e| BackupError::Io(format!("{name} ({}): {e}", path.display())))?;
            entries.push(Entry {
                name: name.into(),
                sha256: hex(&sha2::Sha256::digest(&data)),
                len: data.len() as u64,
            });
            blobs.push(data);
        }
        let m = Manifest {
            ivm_version: env!("CARGO_PKG_VERSION").into(),
            schema_version: schema,
            created_ms: crate::domain::UnixMillis::now().0,
            observer: cfg.observer.id.as_str().into(),
            entries,
        };
        use std::os::unix::fs::OpenOptionsExt;
        let tmp_out = out.with_extension("partial");
        let mut f = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&tmp_out)?;
        let mj = serde_json::to_vec(&m).map_err(|e| BackupError::Io(e.to_string()))?;
        f.write_all(MAGIC)?;
        f.write_all(&(mj.len() as u64).to_be_bytes())?;
        f.write_all(&mj)?;
        for b in &blobs {
            f.write_all(&(b.len() as u64).to_be_bytes())?;
            f.write_all(b)?;
        }
        f.sync_all()?;
        std::fs::rename(&tmp_out, out)?;
        Ok(m)
    })();
    let _ = std::fs::remove_dir_all(&tmpdir);
    res
}

/// Read and verify every checksum. Returns the manifest and the contents.
pub fn read_verified(path: &Path) -> Result<(Manifest, Vec<Vec<u8>>), BackupError> {
    let data = std::fs::read(path)?;
    let rest = data
        .strip_prefix(MAGIC)
        .ok_or_else(|| BackupError::Invalid("missing header".into()))?;
    let mut pos = 0usize;
    let take_len = |pos: &mut usize| -> Result<usize, BackupError> {
        let b = rest
            .get(*pos..*pos + 8)
            .ok_or_else(|| BackupError::Invalid("truncated".into()))?;
        *pos += 8;
        let n = u64::from_be_bytes(b.try_into().unwrap_or([0; 8]));
        if n > MAX_ENTRY {
            return Err(BackupError::Invalid("entry too large".into()));
        }
        Ok(n as usize)
    };
    let mlen = take_len(&mut pos)?;
    let mj = rest
        .get(pos..pos + mlen)
        .ok_or_else(|| BackupError::Invalid("truncated manifest".into()))?;
    pos += mlen;
    let m: Manifest =
        serde_json::from_slice(mj).map_err(|e| BackupError::Invalid(e.to_string()))?;
    let mut blobs = Vec::new();
    for e in &m.entries {
        let n = take_len(&mut pos)?;
        let b = rest
            .get(pos..pos + n)
            .ok_or_else(|| BackupError::Invalid(format!("{} truncated", e.name)))?;
        pos += n;
        if n as u64 != e.len || hex(&sha2::Sha256::digest(b)) != e.sha256 {
            return Err(BackupError::Checksum(e.name.clone()));
        }
        blobs.push(b.to_vec());
    }
    if pos != rest.len() {
        return Err(BackupError::Invalid("trailing data".into()));
    }
    for need in ["database", "config", "key", "pepper"] {
        if !m.entries.iter().any(|e| e.name == need) {
            return Err(BackupError::Invalid(format!("missing {need}")));
        }
    }
    Ok((m, blobs))
}

fn engine_running() -> bool {
    std::process::Command::new("systemctl")
        .args(["is-active", "--quiet", "ivm.service"])
        .status()
        .is_ok_and(|s| s.success())
}

/// Restore into the locations of the current configuration. Refuses while
/// the service runs and when the backup is newer than this binary's schema.
pub fn restore(cfg: &Config, config_path: &Path, path: &Path) -> Result<Manifest, BackupError> {
    let (m, blobs) = read_verified(path)?;
    let known = crate::storage::migrations::MIGRATIONS
        .last()
        .map_or(0, |x| x.version);
    if m.schema_version > known {
        return Err(BackupError::Refused(format!(
            "the backup has database schema {} but this IVM supports up to {known}; install a newer IVM first",
            m.schema_version
        )));
    }
    if engine_running() {
        return Err(BackupError::Refused(
            "stop the service first: sudo systemctl stop ivm".into(),
        ));
    }
    let mut dest: Vec<(&str, PathBuf)> = vec![("database", cfg.database_path())];
    dest.extend(targets(cfg, config_path));
    if !m.entries.iter().any(|e| e.name == "cert") {
        dest.retain(|d| d.0 != "cert" && d.0 != "cert_key");
    }
    for (e, data) in m.entries.iter().zip(blobs) {
        let Some((_, to)) = dest.iter().find(|d| d.0 == e.name) else {
            if e.name == "cert" || e.name == "cert_key" {
                continue;
            }
            return Err(BackupError::Invalid(format!("unknown entry {}", e.name)));
        };
        // Keep the replaced file's mode; new files get a safe default.
        let mode = {
            use std::os::unix::fs::PermissionsExt;
            let default = if matches!(e.name.as_str(), "key" | "pepper" | "cert_key" | "database") {
                0o600
            } else {
                0o640
            };
            std::fs::metadata(to).map_or(default, |m| m.permissions().mode() & 0o777)
        };
        if let Some(parent) = to.parent() {
            std::fs::create_dir_all(parent)?;
        }
        if to.exists() {
            std::fs::copy(to, to.with_extension("pre-restore"))?;
        }
        if e.name == "database" {
            for side in ["-wal", "-shm"] {
                let mut s = to.as_os_str().to_owned();
                s.push(side);
                let _ = std::fs::remove_file(PathBuf::from(s));
            }
        }
        use std::os::unix::fs::OpenOptionsExt;
        let tmp = to.with_extension("restore-tmp");
        let _ = std::fs::remove_file(&tmp);
        let mut f = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(mode)
            .open(&tmp)?;
        f.write_all(&data)?;
        f.sync_all()?;
        // Keep the owner of the file being replaced (or of its directory),
        // so the service account can still open what root restored.
        {
            use std::os::unix::fs::MetadataExt;
            let owner = std::fs::metadata(to)
                .or_else(|_| std::fs::metadata(to.parent().unwrap_or(Path::new("/"))));
            if let Ok(md) = owner {
                std::os::unix::fs::chown(&tmp, Some(md.uid()), Some(md.gid()))?;
            }
        }
        std::fs::rename(&tmp, to)?;
    }
    Ok(m)
}

// ------------------------------------------------------------- releases

pub const PREFIX: &str = "/usr/local/lib/ivm";

/// Installed releases (directory names) and the current one.
pub fn releases(prefix: &Path) -> Result<(Vec<String>, Option<String>), BackupError> {
    let mut v: Vec<String> = std::fs::read_dir(prefix.join("releases"))?
        .flatten()
        .filter(|e| e.path().join("ivm").is_file())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    v.sort();
    let current = std::fs::read_link(prefix.join("current"))
        .ok()
        .and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()));
    Ok((v, current))
}

/// Point `current` at another installed release atomically.
pub fn rollback(prefix: &Path, to: &str) -> Result<String, BackupError> {
    let (all, current) = releases(prefix)?;
    if !all.iter().any(|r| r == to) {
        return Err(BackupError::Refused(format!(
            "release {to} is not installed; installed: {}",
            all.join(", ")
        )));
    }
    if current.as_deref() == Some(to) {
        return Err(BackupError::Refused(format!(
            "{to} is already the current release"
        )));
    }
    let tmp = prefix.join("current.rollback");
    let _ = std::fs::remove_file(&tmp);
    std::os::unix::fs::symlink(format!("releases/{to}"), &tmp)?;
    std::fs::rename(&tmp, prefix.join("current"))?;
    Ok(current.unwrap_or_default())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backup_roundtrip_detects_tampering_and_restores_atomically() {
        let d = tempfile::tempdir().unwrap();
        let cfgp = d.path().join("c.toml");
        crate::app::init(&cfgp, Some(&d.path().join("state"))).unwrap();
        let cfg = Config::load(&cfgp).unwrap();
        // Something to find again after restore.
        {
            let db = crate::storage::Db::open(
                &cfg.database_path(),
                crate::storage::OpenMode::ReadWriteMigrate,
            )
            .unwrap();
            crate::settings::put(db.connection(), "probe", &"before").unwrap();
        }
        let out = d.path().join("b.ivmbak");
        let m = create(&cfg, &cfgp, &out).unwrap();
        assert!(m.schema_version >= 7 && m.entries.len() >= 4);
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            std::fs::metadata(&out).unwrap().permissions().mode() & 0o777,
            0o600
        );
        assert!(create(&cfg, &cfgp, &out).is_err(), "never overwrite");
        // Change state, then restore.
        {
            let db = crate::storage::Db::open(
                &cfg.database_path(),
                crate::storage::OpenMode::ReadWriteMigrate,
            )
            .unwrap();
            crate::settings::put(db.connection(), "probe", &"after").unwrap();
        }
        let key_before = std::fs::read(cfg.key_path()).unwrap();
        restore(&cfg, &cfgp, &out).unwrap();
        let db = crate::storage::Db::open(
            &cfg.database_path(),
            crate::storage::OpenMode::ReadWriteMigrate,
        )
        .unwrap();
        assert_eq!(
            crate::settings::get::<String>(db.connection(), "probe")
                .unwrap()
                .as_deref(),
            Some("before")
        );
        assert_eq!(std::fs::read(cfg.key_path()).unwrap(), key_before);
        assert!(cfg.database_path().with_extension("pre-restore").exists());
        let mode = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&cfg.key_path()), 0o600, "key mode kept");
        // Tampering is detected before anything is touched.
        let mut b = std::fs::read(&out).unwrap();
        let n = b.len();
        b[n - 3] ^= 0xff;
        let bad = d.path().join("bad.ivmbak");
        std::fs::write(&bad, &b).unwrap();
        assert!(matches!(read_verified(&bad), Err(BackupError::Checksum(_))));
        std::fs::write(&bad, &b[..n / 2]).unwrap();
        assert!(read_verified(&bad).is_err());
        std::fs::write(&bad, b"hello").unwrap();
        assert!(matches!(read_verified(&bad), Err(BackupError::Invalid(_))));
    }

    #[test]
    fn rollback_switches_between_installed_releases() {
        let d = tempfile::tempdir().unwrap();
        for v in ["0.1.0", "0.2.0"] {
            std::fs::create_dir_all(d.path().join("releases").join(v)).unwrap();
            std::fs::write(d.path().join("releases").join(v).join("ivm"), b"x").unwrap();
        }
        std::os::unix::fs::symlink("releases/0.2.0", d.path().join("current")).unwrap();
        assert_eq!(
            releases(d.path()).unwrap(),
            (
                vec!["0.1.0".to_string(), "0.2.0".into()],
                Some("0.2.0".into())
            )
        );
        assert_eq!(rollback(d.path(), "0.1.0").unwrap(), "0.2.0");
        assert_eq!(releases(d.path()).unwrap().1.as_deref(), Some("0.1.0"));
        assert!(rollback(d.path(), "0.1.0").is_err());
        assert!(rollback(d.path(), "9.9.9").is_err());
    }
}
