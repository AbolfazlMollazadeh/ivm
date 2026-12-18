use super::*;
use crate::domain::{Observation, ObserverId, Outcome, Reading, Scope, TaskId, Unit, UnixMillis};

fn obs(value: Reading, at: i64) -> Observation {
    Observation {
        observer: ObserverId::new("mother").unwrap(),
        task: TaskId::new("host.uptime").unwrap(),
        subject: "host".into(),
        kind: "host.uptime".into(),
        observed_at: UnixMillis(at),
        scheduled_slot: 0,
        outcome: if value.value().is_some() {
            Outcome::Ok
        } else {
            Outcome::Unavailable
        },
        reading: value,
        unit: Unit::Seconds,
        duration_ms: 1,
        source: "/proc/uptime".into(),
        boot_id: Some("boot-a".into()),
    }
}

fn fresh(dir: &tempfile::TempDir) -> Db {
    let db = Db::open(&dir.path().join("t.db"), OpenMode::ReadWriteMigrate).unwrap();
    db.upsert_observer(
        &ObserverId::new("mother").unwrap(),
        "M",
        Scope::Host,
        None,
        UnixMillis(1),
    )
    .unwrap();
    db
}

#[test]
fn fresh_database_and_repeat_open() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("t.db");
    {
        let db = Db::open(&path, OpenMode::ReadWriteMigrate).unwrap();
        assert_eq!(
            db.schema_version().unwrap(),
            MIGRATIONS.last().unwrap().version
        );
        assert!(db.integrity_check().unwrap());
    }
    // Reopening is idempotent and does not re-run migrations.
    let db = Db::open(&path, OpenMode::ReadWriteMigrate).unwrap();
    let n: i64 = db
        .connection()
        .query_row("SELECT COUNT(*) FROM schema_migrations", [], |r| r.get(0))
        .unwrap();
    assert_eq!(n, MIGRATIONS.len() as i64);
    let mode: String = db
        .connection()
        .query_row("PRAGMA journal_mode", [], |r| r.get(0))
        .unwrap();
    assert_eq!(mode, "wal");
    use std::os::unix::fs::PermissionsExt;
    let perm = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
    assert_eq!(perm, 0o600);
}

#[test]
fn read_only_requires_existing_database() {
    let dir = tempfile::tempdir().unwrap();
    let e = Db::open(&dir.path().join("none.db"), OpenMode::ReadOnly)
        .err()
        .unwrap();
    assert!(matches!(e, StorageError::NotInitialized { .. }));
}

#[test]
fn failed_migration_rolls_back_completely() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("t.db");
    Db::open(&path, OpenMode::ReadWriteMigrate).unwrap();
    let mut list: Vec<Migration> = MIGRATIONS.to_vec();
    list.push(Migration {
        version: 1000,
        name: "broken",
        sql: "CREATE TABLE half_done(x INTEGER); THIS IS NOT SQL;",
    });
    let e = Db::open_with(&path, OpenMode::ReadWriteMigrate, &list)
        .err()
        .unwrap();
    assert!(
        matches!(e, StorageError::MigrationFailed { version: 1000, .. }),
        "{e}"
    );
    let db = Db::open(&path, OpenMode::ReadWriteMigrate).unwrap();
    assert_eq!(
        db.schema_version().unwrap(),
        MIGRATIONS.last().unwrap().version
    );
    let exists: bool = db
        .connection()
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE name='half_done')",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert!(!exists, "partial migration must not survive");
}

#[test]
fn newer_schema_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("t.db");
    {
        let db = Db::open(&path, OpenMode::ReadWriteMigrate).unwrap();
        db.connection()
            .execute(
                "INSERT INTO schema_migrations VALUES (999, 'future', 0)",
                [],
            )
            .unwrap();
    }
    let e = Db::open(&path, OpenMode::ReadWriteMigrate).err().unwrap();
    assert!(matches!(e, StorageError::SchemaTooNew { found: 999, .. }));
    let e = Db::open(&path, OpenMode::ReadOnly).err().unwrap();
    assert!(matches!(e, StorageError::SchemaTooNew { .. }));
}

#[test]
fn outdated_schema_is_refused_read_only() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("t.db");
    Db::open_with(&path, OpenMode::ReadWriteMigrate, &[]).unwrap();
    let e = Db::open(&path, OpenMode::ReadOnly).err().unwrap();
    assert!(matches!(e, StorageError::SchemaOutdated { .. }));
}

#[test]
fn zero_and_missing_are_distinct_and_round_trip() {
    let dir = tempfile::tempdir().unwrap();
    let mut db = fresh(&dir);
    db.insert_observation(&obs(Reading::Present { value: 0.0 }, 10))
        .unwrap();
    let got = db
        .latest_observation("host.uptime", "host")
        .unwrap()
        .unwrap();
    assert_eq!(got.reading, Reading::Present { value: 0.0 });
    db.insert_observation(&obs(
        Reading::Missing {
            reason: MissingReason::PermissionDenied,
        },
        20,
    ))
    .unwrap();
    let got = db
        .latest_observation("host.uptime", "host")
        .unwrap()
        .unwrap();
    assert_eq!(
        got.reading,
        Reading::Missing {
            reason: MissingReason::PermissionDenied
        }
    );
    // last good is preserved separately from a failed latest attempt
    let good = db
        .last_good_observation("host.uptime", "host")
        .unwrap()
        .unwrap();
    assert_eq!(good.observed_at, UnixMillis(10));
}

#[test]
fn schema_rejects_inconsistent_rows() {
    let dir = tempfile::tempdir().unwrap();
    let db = fresh(&dir);
    let bad = db.connection().execute(
        "INSERT INTO observations(observer_id, task_id, subject, kind, observed_at_ms, scheduled_slot, value,
           missing_reason, unit, outcome, duration_ms, source) VALUES
           ('mother','t','host','k',1,0,NULL,NULL,'seconds','ok',0,'s')",
        [],
    );
    assert!(bad.is_err(), "value and reason both NULL must be rejected");
    let unknown_observer = db.connection().execute(
        "INSERT INTO observations(observer_id, task_id, subject, kind, observed_at_ms, scheduled_slot, value,
           missing_reason, unit, outcome, duration_ms, source) VALUES
           ('ghost','t','host','k',1,0,1.0,NULL,'seconds','ok',0,'s')",
        [],
    );
    assert!(unknown_observer.is_err(), "foreign key must be enforced");
}
