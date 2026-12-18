//! Protected secret storage. Reversible integration secrets (panel passwords,
//! bot tokens, subscription URLs) are sealed with XChaCha20-Poly1305 using a
//! machine-local master key kept outside the database (E06). The PIN verifier
//! is one-way and handled separately in the auth module.

use crate::domain::UnixMillis;
use crate::redact::SecretString;
use crate::storage::{Db, SecretRecord, StorageError};
use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};
use std::io::Write;
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use zeroize::Zeroizing;

pub const KEY_LEN: usize = 32;
pub const NONCE_LEN: usize = 24;
/// Current key version. Rotation increments this and re-seals records.
pub const KEY_VERSION: i64 = 1;

#[derive(Debug, thiserror::Error)]
pub enum SecretError {
    #[error("master key {path} is missing; run `ivm init` (or restore the key from your backup)")]
    MissingKey { path: PathBuf },
    #[error(
        "master key {path} has unsafe permissions {mode:o}; it must not be readable by group or others"
    )]
    UnsafePermissions { path: PathBuf, mode: u32 },
    #[error("master key {path} is malformed (expected {KEY_LEN} bytes)")]
    MalformedKey { path: PathBuf },
    #[error("master key {path} already exists; refusing to overwrite")]
    KeyExists { path: PathBuf },
    #[error("key file error on {path}: {source}")]
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("random number generator failed")]
    Rng,
    #[error("secret {id} could not be decrypted (wrong key, wrong purpose or tampered record)")]
    Decrypt { id: String },
    #[error("secret {id} was sealed with key version {found}, which is not available")]
    UnknownKeyVersion { id: String, found: i64 },
    #[error("secret {id} not found")]
    NotFound { id: String },
    #[error(transparent)]
    Storage(#[from] StorageError),
}

/// The machine-local master key. Wiped from memory on drop.
pub struct MasterKey {
    bytes: Zeroizing<[u8; KEY_LEN]>,
}

impl std::fmt::Debug for MasterKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("MasterKey([REDACTED])")
    }
}

pub fn random_bytes<const N: usize>() -> Result<[u8; N], SecretError> {
    let mut b = [0u8; N];
    getrandom::getrandom(&mut b).map_err(|_| SecretError::Rng)?;
    Ok(b)
}

impl MasterKey {
    /// Create a new key file with mode 0600 inside a 0700 directory. Fails if
    /// the file already exists so an existing key is never replaced.
    pub fn create(path: &Path) -> Result<Self, SecretError> {
        let io = |source| SecretError::Io {
            path: path.to_path_buf(),
            source,
        };
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(io)?;
            std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700)).map_err(io)?;
        }
        let bytes = Zeroizing::new(random_bytes::<KEY_LEN>()?);
        let mut f = match std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(path)
        {
            Ok(f) => f,
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                return Err(SecretError::KeyExists {
                    path: path.to_path_buf(),
                });
            }
            Err(e) => return Err(io(e)),
        };
        f.write_all(&bytes[..]).map_err(io)?;
        f.sync_all().map_err(io)?;
        Ok(Self { bytes })
    }

    pub fn load(path: &Path) -> Result<Self, SecretError> {
        let io = |source| SecretError::Io {
            path: path.to_path_buf(),
            source,
        };
        let meta = match std::fs::metadata(path) {
            Ok(m) => m,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                return Err(SecretError::MissingKey {
                    path: path.to_path_buf(),
                });
            }
            Err(e) => return Err(io(e)),
        };
        let mode = meta.permissions().mode() & 0o777;
        if mode & 0o077 != 0 {
            return Err(SecretError::UnsafePermissions {
                path: path.to_path_buf(),
                mode,
            });
        }
        let raw = Zeroizing::new(std::fs::read(path).map_err(io)?);
        if raw.len() != KEY_LEN {
            return Err(SecretError::MalformedKey {
                path: path.to_path_buf(),
            });
        }
        let mut bytes = Zeroizing::new([0u8; KEY_LEN]);
        bytes.copy_from_slice(&raw);
        Ok(Self { bytes })
    }

    pub fn load_or_create(path: &Path) -> Result<(Self, bool), SecretError> {
        match Self::load(path) {
            Ok(k) => Ok((k, false)),
            Err(SecretError::MissingKey { .. }) => Ok((Self::create(path)?, true)),
            Err(e) => Err(e),
        }
    }

    /// Raw key bytes, for crate-internal keyed primitives (the PIN pepper).
    pub(crate) fn expose_bytes(&self) -> &[u8; KEY_LEN] {
        &self.bytes
    }

    #[cfg(test)]
    pub fn from_bytes(b: [u8; KEY_LEN]) -> Self {
        Self {
            bytes: Zeroizing::new(b),
        }
    }

    fn cipher(&self) -> XChaCha20Poly1305 {
        XChaCha20Poly1305::new((&*self.bytes).into())
    }

    fn aad(id: &str, purpose: &str, version: i64) -> Vec<u8> {
        format!("ivm-secret:v{version}:{purpose}:{id}").into_bytes()
    }

    /// Seal a secret bound to its id and purpose.
    pub fn seal(
        &self,
        id: &str,
        purpose: &str,
        plaintext: &SecretString,
    ) -> Result<SecretRecord, SecretError> {
        let nonce = random_bytes::<NONCE_LEN>()?;
        let aad = Self::aad(id, purpose, KEY_VERSION);
        let ciphertext = self
            .cipher()
            .encrypt(
                XNonce::from_slice(&nonce),
                Payload {
                    msg: plaintext.expose().as_bytes(),
                    aad: &aad,
                },
            )
            .map_err(|_| SecretError::Decrypt { id: id.to_string() })?;
        Ok(SecretRecord {
            id: id.to_string(),
            purpose: purpose.to_string(),
            key_version: KEY_VERSION,
            nonce: nonce.to_vec(),
            ciphertext,
            created: UnixMillis::now(),
        })
    }

    pub fn open(&self, rec: &SecretRecord) -> Result<SecretString, SecretError> {
        if rec.key_version != KEY_VERSION {
            return Err(SecretError::UnknownKeyVersion {
                id: rec.id.clone(),
                found: rec.key_version,
            });
        }
        if rec.nonce.len() != NONCE_LEN {
            return Err(SecretError::Decrypt { id: rec.id.clone() });
        }
        let aad = Self::aad(&rec.id, &rec.purpose, rec.key_version);
        let plain = Zeroizing::new(
            self.cipher()
                .decrypt(
                    XNonce::from_slice(&rec.nonce),
                    Payload {
                        msg: &rec.ciphertext,
                        aad: &aad,
                    },
                )
                .map_err(|_| SecretError::Decrypt { id: rec.id.clone() })?,
        );
        let s =
            std::str::from_utf8(&plain).map_err(|_| SecretError::Decrypt { id: rec.id.clone() })?;
        Ok(SecretString::new(s))
    }
}

/// Store and retrieve sealed secrets.
pub struct SecretStore<'a> {
    pub key: &'a MasterKey,
}

impl SecretStore<'_> {
    pub fn put(
        &self,
        db: &mut Db,
        id: &str,
        purpose: &str,
        value: &SecretString,
    ) -> Result<(), SecretError> {
        let rec = self.key.seal(id, purpose, value)?;
        db.put_secret(&rec)?;
        Ok(())
    }

    pub fn get(&self, db: &Db, id: &str) -> Result<SecretString, SecretError> {
        let rec = db
            .get_secret(id)?
            .ok_or_else(|| SecretError::NotFound { id: id.to_string() })?;
        self.key.open(&rec)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::OpenMode;

    const CANARY: &str = "CANARY-panel-password-7f3a";

    #[test]
    fn create_load_and_refuse_overwrite() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("keys/master.key");
        let k1 = MasterKey::create(&p).unwrap();
        assert!(matches!(
            MasterKey::create(&p),
            Err(SecretError::KeyExists { .. })
        ));
        let k2 = MasterKey::load(&p).unwrap();
        assert_eq!(*k1.bytes, *k2.bytes);
        let mode = std::fs::metadata(&p).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
        let dmode = std::fs::metadata(p.parent().unwrap())
            .unwrap()
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(dmode, 0o700);
        assert_eq!(format!("{k1:?}"), "MasterKey([REDACTED])");
    }

    #[test]
    fn missing_malformed_and_exposed_keys_are_refused() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("master.key");
        assert!(matches!(
            MasterKey::load(&p),
            Err(SecretError::MissingKey { .. })
        ));
        std::fs::write(&p, b"short").unwrap();
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o600)).unwrap();
        assert!(matches!(
            MasterKey::load(&p),
            Err(SecretError::MalformedKey { .. })
        ));
        std::fs::write(&p, [7u8; KEY_LEN]).unwrap();
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o644)).unwrap();
        assert!(matches!(
            MasterKey::load(&p),
            Err(SecretError::UnsafePermissions { .. })
        ));
    }

    #[test]
    fn seal_open_round_trip_and_binding() {
        let k = MasterKey::from_bytes([1u8; KEY_LEN]);
        let rec = k
            .seal("panel/1", "panel.password", &SecretString::new(CANARY))
            .unwrap();
        assert!(
            !rec.ciphertext
                .windows(CANARY.len())
                .any(|w| w == CANARY.as_bytes())
        );
        assert_eq!(k.open(&rec).unwrap().expose(), CANARY);
        // Moving a ciphertext to another id or purpose fails authentication.
        let mut moved = rec.clone();
        moved.id = "panel/2".into();
        assert!(matches!(k.open(&moved), Err(SecretError::Decrypt { .. })));
        let mut repurposed = rec.clone();
        repurposed.purpose = "telegram.token".into();
        assert!(k.open(&repurposed).is_err());
        let mut tampered = rec.clone();
        tampered.ciphertext[0] ^= 1;
        assert!(k.open(&tampered).is_err());
        let other = MasterKey::from_bytes([2u8; KEY_LEN]);
        assert!(other.open(&rec).is_err());
        let mut future = rec;
        future.key_version = 9;
        assert!(matches!(
            k.open(&future),
            Err(SecretError::UnknownKeyVersion { .. })
        ));
    }

    #[test]
    fn plaintext_never_reaches_database_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("t.db");
        let k = MasterKey::from_bytes([3u8; KEY_LEN]);
        {
            let mut db = Db::open(&path, OpenMode::ReadWriteMigrate).unwrap();
            let store = SecretStore { key: &k };
            store
                .put(
                    &mut db,
                    "telegram",
                    "telegram.token",
                    &SecretString::new(CANARY),
                )
                .unwrap();
            assert_eq!(store.get(&db, "telegram").unwrap().expose(), CANARY);
            assert!(matches!(
                store.get(&db, "absent"),
                Err(SecretError::NotFound { .. })
            ));
            db.connection()
                .execute_batch("PRAGMA wal_checkpoint(TRUNCATE)")
                .unwrap();
        }
        for entry in std::fs::read_dir(dir.path()).unwrap() {
            let bytes = std::fs::read(entry.unwrap().path()).unwrap();
            assert!(!bytes.windows(CANARY.len()).any(|w| w == CANARY.as_bytes()));
        }
    }
}
