//! SQLite storage: connection setup (WAL, foreign keys), versioned migrations
//! and repositories. All writes happen in transactions.

pub mod migrations;

pub use migrations::{MIGRATIONS, Migration};

use crate::domain::{
    MissingReason, Observation, ObserverId, Outcome, Reading, Scope, TaskId, Unit, UnixMillis,
};
use rusqlite::{Connection, OpenFlags, OptionalExtension, params};
use std::path::{Path, PathBuf};

#[derive(Debug, thiserror::Error)]
pub enum StorageError {
    #[error("database {path} does not exist; run `ivm init`")]
    NotInitialized { path: PathBuf },
    #[error("cannot open database {path}: {source}")]
    Open {
        path: PathBuf,
        source: rusqlite::Error,
    },
    #[error(
        "database schema version {found} is newer than this binary supports ({supported}); \
         install the matching or a newer IVM release, or restore a compatible backup"
    )]
    SchemaTooNew { found: i64, supported: i64 },
    #[error("migration {version} ({name}) failed and was rolled back: {source}")]
    MigrationFailed {
        version: i64,
        name: &'static str,
        source: rusqlite::Error,
    },
    #[error(
        "database schema is not up to date (version {found}, expected {expected}); restart the engine to migrate"
    )]
    SchemaOutdated { found: i64, expected: i64 },
    #[error("database error: {0}")]
    Sql(#[from] rusqlite::Error),
    #[error("stored record is corrupt: {0}")]
    Corrupt(String),
    #[error("filesystem error on {path}: {source}")]
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
}

pub struct Db {
    conn: Connection,
}

/// Open mode for the database.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OpenMode {
    /// Create if missing, apply pending migrations (engine, init).
    ReadWriteMigrate,
    /// Must exist; open read-only and require an up-to-date schema (status).
    ReadOnly,
}

impl Db {
    pub fn open(path: &Path, mode: OpenMode) -> Result<Self, StorageError> {
        Self::open_with(path, mode, MIGRATIONS)
    }

    /// Open with an explicit migration list (used by tests to simulate
    /// failures and newer schemas).
    pub fn open_with(
        path: &Path,
        mode: OpenMode,
        migrations: &[Migration],
    ) -> Result<Self, StorageError> {
        let conn = match mode {
            OpenMode::ReadOnly => {
                if !path.exists() {
                    return Err(StorageError::NotInitialized {
                        path: path.to_path_buf(),
                    });
                }
                Connection::open_with_flags(
                    path,
                    OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
                )
                .map_err(|source| StorageError::Open {
                    path: path.to_path_buf(),
                    source,
                })?
            }
            OpenMode::ReadWriteMigrate => {
                let existed = path.exists();
                let c = Connection::open(path).map_err(|source| StorageError::Open {
                    path: path.to_path_buf(),
                    source,
                })?;
                if !existed {
                    restrict_permissions(path)?;
                }
                c
            }
        };
        conn.busy_timeout(std::time::Duration::from_secs(5))?;
        conn.pragma_update(None, "foreign_keys", "ON")?;
        // 512 KiB instead of 2 MiB; the kernel caches the file anyway.
        conn.pragma_update(None, "cache_size", -512)?;
        if mode == OpenMode::ReadWriteMigrate {
            conn.pragma_update(None, "journal_mode", "WAL")?;
            conn.pragma_update(None, "synchronous", "NORMAL")?;
        }
        let mut db = Self { conn };
        let supported = migrations.last().map_or(0, |m| m.version);
        let found = db.schema_version()?;
        if found > supported {
            return Err(StorageError::SchemaTooNew { found, supported });
        }
        match mode {
            OpenMode::ReadWriteMigrate => db.migrate(migrations)?,
            OpenMode::ReadOnly if found < supported => {
                return Err(StorageError::SchemaOutdated {
                    found,
                    expected: supported,
                });
            }
            OpenMode::ReadOnly => {}
        }
        Ok(db)
    }

    pub fn schema_version(&self) -> Result<i64, StorageError> {
        let has_table: bool = self.conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='schema_migrations')",
            [],
            |r| r.get(0),
        )?;
        if !has_table {
            return Ok(0);
        }
        Ok(self.conn.query_row(
            "SELECT COALESCE(MAX(version), 0) FROM schema_migrations",
            [],
            |r| r.get(0),
        )?)
    }

    fn migrate(&mut self, migrations: &[Migration]) -> Result<(), StorageError> {
        self.conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS schema_migrations (
                version INTEGER PRIMARY KEY,
                name TEXT NOT NULL,
                applied_at_ms INTEGER NOT NULL
            ) STRICT;",
        )?;
        let current = self.schema_version()?;
        // Table rebuilds must not trigger ON DELETE CASCADE: foreign keys are
        // off while migrating and checked before each commit.
        self.conn.pragma_update(None, "foreign_keys", "OFF")?;
        let r = self.migrate_steps(migrations, current);
        self.conn.pragma_update(None, "foreign_keys", "ON")?;
        r
    }

    fn migrate_steps(
        &mut self,
        migrations: &[Migration],
        current: i64,
    ) -> Result<(), StorageError> {
        for m in migrations.iter().filter(|m| m.version > current) {
            let tx = self.conn.transaction()?;
            let result = tx.execute_batch(m.sql).and_then(|()| {
                let broken: i64 = tx.query_row("SELECT COUNT(*) FROM pragma_foreign_key_check", [], |r| r.get(0))?;
                if broken > 0 {
                    return Err(rusqlite::Error::SqliteFailure(
                        rusqlite::ffi::Error::new(rusqlite::ffi::SQLITE_CONSTRAINT_FOREIGNKEY),
                        Some(format!("{broken} foreign key violations")),
                    ));
                }
                tx.execute(
                    "INSERT INTO schema_migrations(version, name, applied_at_ms) VALUES (?1, ?2, ?3)",
                    params![m.version, m.name, UnixMillis::now().0],
                )
            });
            match result {
                Ok(_) => tx.commit()?,
                Err(source) => {
                    drop(tx); // rolls back
                    return Err(StorageError::MigrationFailed {
                        version: m.version,
                        name: m.name,
                        source,
                    });
                }
            }
        }
        Ok(())
    }

    pub fn integrity_check(&self) -> Result<bool, StorageError> {
        let s: String = self
            .conn
            .query_row("PRAGMA quick_check", [], |r| r.get(0))?;
        Ok(s == "ok")
    }

    pub fn upsert_observer(
        &self,
        id: &ObserverId,
        label: &str,
        scope: Scope,
        host_identity: Option<&str>,
        now: UnixMillis,
    ) -> Result<(), StorageError> {
        self.conn.execute(
            "INSERT INTO observers(id, label, scope, host_identity, first_seen_ms, last_seen_ms)
             VALUES (?1, ?2, ?3, ?4, ?5, ?5)
             ON CONFLICT(id) DO UPDATE SET label = excluded.label, scope = excluded.scope,
               host_identity = excluded.host_identity, last_seen_ms = excluded.last_seen_ms",
            params![id.as_str(), label, scope.as_str(), host_identity, now.0],
        )?;
        Ok(())
    }

    pub fn insert_observation(&mut self, o: &Observation) -> Result<i64, StorageError> {
        let tx = self.conn.transaction()?;
        let (value, reason) = match o.reading {
            Reading::Present { value } => (Some(value), None),
            Reading::Missing { reason } => (None, Some(reason.as_str())),
        };
        tx.execute(
            "INSERT INTO observations(observer_id, task_id, subject, kind, observed_at_ms, scheduled_slot,
                value, missing_reason, unit, outcome, duration_ms, source, boot_id)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)",
            params![
                o.observer.as_str(),
                o.task.as_str(),
                o.subject,
                o.kind,
                o.observed_at.0,
                i64::try_from(o.scheduled_slot).unwrap_or(i64::MAX),
                value,
                reason,
                o.unit.as_str(),
                o.outcome.as_str(),
                i64::try_from(o.duration_ms).unwrap_or(i64::MAX),
                o.source,
                o.boot_id,
            ],
        )?;
        let id = tx.last_insert_rowid();
        tx.execute(
            "UPDATE observers SET last_seen_ms = MAX(last_seen_ms, ?2) WHERE id = ?1",
            params![o.observer.as_str(), o.observed_at.0],
        )?;
        tx.commit()?;
        Ok(id)
    }

    /// Latest observation of `kind` for `subject`, regardless of outcome.
    pub fn latest_observation(
        &self,
        kind: &str,
        subject: &str,
    ) -> Result<Option<Observation>, StorageError> {
        self.query_one(
            "SELECT observer_id, task_id, subject, kind, observed_at_ms, scheduled_slot, value, missing_reason,
                    unit, outcome, duration_ms, source, boot_id
             FROM observations WHERE kind = ?1 AND subject = ?2
             ORDER BY observed_at_ms DESC, id DESC LIMIT 1",
            kind,
            subject,
        )
    }

    /// Latest successful observation, kept separate from a failed latest attempt.
    pub fn last_good_observation(
        &self,
        kind: &str,
        subject: &str,
    ) -> Result<Option<Observation>, StorageError> {
        self.query_one(
            "SELECT observer_id, task_id, subject, kind, observed_at_ms, scheduled_slot, value, missing_reason,
                    unit, outcome, duration_ms, source, boot_id
             FROM observations WHERE kind = ?1 AND subject = ?2 AND outcome = 'ok'
             ORDER BY observed_at_ms DESC, id DESC LIMIT 1",
            kind,
            subject,
        )
    }

    pub fn count_observations(&self, kind: &str) -> Result<i64, StorageError> {
        Ok(self.conn.query_row(
            "SELECT COUNT(*) FROM observations WHERE kind = ?1",
            [kind],
            |r| r.get(0),
        )?)
    }

    fn query_one(
        &self,
        sql: &str,
        kind: &str,
        subject: &str,
    ) -> Result<Option<Observation>, StorageError> {
        let row = self
            .conn
            .query_row(sql, params![kind, subject], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, i64>(4)?,
                    r.get::<_, i64>(5)?,
                    r.get::<_, Option<f64>>(6)?,
                    r.get::<_, Option<String>>(7)?,
                    r.get::<_, String>(8)?,
                    r.get::<_, String>(9)?,
                    r.get::<_, i64>(10)?,
                    r.get::<_, String>(11)?,
                    r.get::<_, Option<String>>(12)?,
                ))
            })
            .optional()?;
        let Some((
            observer,
            task,
            subject,
            kind,
            at,
            slot,
            value,
            reason,
            unit,
            outcome,
            dur,
            source,
            boot,
        )) = row
        else {
            return Ok(None);
        };
        let corrupt = |what: &str| StorageError::Corrupt(what.to_string());
        let reading = match (value, reason) {
            (Some(v), None) => Reading::Present { value: v },
            (None, Some(r)) => Reading::Missing {
                reason: MissingReason::parse(&r).ok_or_else(|| corrupt("missing_reason"))?,
            },
            _ => return Err(corrupt("value/missing_reason")),
        };
        Ok(Some(Observation {
            observer: ObserverId::new(observer).map_err(|_| corrupt("observer_id"))?,
            task: TaskId::new(task).map_err(|_| corrupt("task_id"))?,
            subject,
            kind,
            observed_at: UnixMillis(at),
            scheduled_slot: u64::try_from(slot).map_err(|_| corrupt("scheduled_slot"))?,
            reading,
            unit: Unit::parse(&unit).ok_or_else(|| corrupt("unit"))?,
            outcome: Outcome::parse(&outcome).ok_or_else(|| corrupt("outcome"))?,
            duration_ms: u64::try_from(dur).map_err(|_| corrupt("duration_ms"))?,
            source,
            boot_id: boot,
        }))
    }

    pub fn put_secret(&mut self, rec: &SecretRecord) -> Result<(), StorageError> {
        // A savepoint, so a caller can make the secret part of a larger
        // atomic write (it behaves as a transaction when used alone).
        let tx = self.conn.savepoint()?;
        tx.execute(
            "INSERT INTO secrets(id, purpose, key_version, nonce, ciphertext, created_ms, rotated_ms)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, NULL)
             ON CONFLICT(id) DO UPDATE SET purpose = excluded.purpose, key_version = excluded.key_version,
               nonce = excluded.nonce, ciphertext = excluded.ciphertext, rotated_ms = excluded.created_ms",
            params![rec.id, rec.purpose, rec.key_version, rec.nonce, rec.ciphertext, rec.created.0],
        )?;
        tx.execute(
            "INSERT INTO audit(at_ms, actor, action, subject, outcome) VALUES (?1, 'local', 'secret.put', ?2, 'ok')",
            params![rec.created.0, rec.id],
        )?;
        tx.commit()?;
        Ok(())
    }

    pub fn get_secret(&self, id: &str) -> Result<Option<SecretRecord>, StorageError> {
        Ok(self
            .conn
            .query_row(
                "SELECT id, purpose, key_version, nonce, ciphertext, created_ms FROM secrets WHERE id = ?1",
                [id],
                |r| {
                    Ok(SecretRecord {
                        id: r.get(0)?,
                        purpose: r.get(1)?,
                        key_version: r.get(2)?,
                        nonce: r.get(3)?,
                        ciphertext: r.get(4)?,
                        created: UnixMillis(r.get(5)?),
                    })
                },
            )
            .optional()?)
    }

    pub fn connection(&self) -> &Connection {
        &self.conn
    }

    pub fn connection_mut(&mut self) -> &mut Connection {
        &mut self.conn
    }
}

/// Encrypted secret as stored. Plaintext never touches the database.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SecretRecord {
    pub id: String,
    pub purpose: String,
    pub key_version: i64,
    pub nonce: Vec<u8>,
    pub ciphertext: Vec<u8>,
    pub created: UnixMillis,
}

fn restrict_permissions(path: &Path) -> Result<(), StorageError> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600)).map_err(|source| {
        StorageError::Io {
            path: path.to_path_buf(),
            source,
        }
    })
}

#[cfg(test)]
mod tests;
