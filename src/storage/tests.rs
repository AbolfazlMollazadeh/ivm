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

#[test]
fn udp_migration_keeps_targets_and_their_history() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("t.db");
    let before: Vec<Migration> = MIGRATIONS
        .iter()
        .filter(|m| m.version < 10)
        .cloned()
        .collect();
    {
        let db = Db::open_with(&path, OpenMode::ReadWriteMigrate, &before).unwrap();
        let c = db.connection();
        c.execute_batch(
            "INSERT INTO targets VALUES (1,'t','custom','tcp','example.com',443,NULL,NULL,'both',60,5000,1,1,1);
             INSERT INTO target_schedule VALUES (1,60,1,1);",
        )
        .unwrap();
        assert!(c.execute("INSERT INTO targets VALUES (2,'u','custom','udp','example.com',9,NULL,NULL,'both',60,5000,1,1,1)", []).is_err());
    }
    let db = Db::open(&path, OpenMode::ReadWriteMigrate).unwrap();
    let c = db.connection();
    let n: i64 = c
        .query_row(
            "SELECT COUNT(*) FROM target_schedule WHERE target_id = 1",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(n, 1, "the rebuild must not cascade-delete history");
    c.execute("INSERT INTO targets VALUES (2,'u','custom','udp','example.com',9,NULL,NULL,'both',60,5000,1,1,1,NULL,'{}')", []).unwrap();
    let fk: i64 = c
        .query_row("SELECT COUNT(*) FROM pragma_foreign_key_check", [], |r| {
            r.get(0)
        })
        .unwrap();
    assert_eq!(fk, 0);
    let on: i64 = c
        .query_row("PRAGMA foreign_keys", [], |r| r.get(0))
        .unwrap();
    assert_eq!(on, 1, "foreign keys are back on after migrating");
}

/// The v1.0.6 schema (13) with a node, its monitors and results.
#[test]
fn upgrade_from_1_0_6_keeps_nodes_monitors_and_results() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("t.db");
    let before: Vec<Migration> = MIGRATIONS
        .iter()
        .filter(|m| m.version <= 13)
        .cloned()
        .collect();
    {
        let db = Db::open_with(&path, OpenMode::ReadWriteMigrate, &before).unwrap();
        db.connection()
            .execute_batch(
                "INSERT INTO agents VALUES (7,'edge',x'00','h','1.0.6','192.0.2.1',1,2);
                 INSERT INTO agent_samples(agent_id, ts_ms, cpu_pct) VALUES (7, 5, 12.5);
                 INSERT INTO targets VALUES (1,'a','international','icmp','192.0.2.9',NULL,NULL,NULL,'v4',60,5000,0,1,1,NULL);
                 INSERT INTO targets VALUES (2,'b','custom','https','example.com',443,'/x','2xx|ok','both',30,4000,1,1,1,7);
                 INSERT INTO target_schedule VALUES (1,60,0,1),(2,30,1,1);
                 INSERT INTO check_results(target_id, family, slot_start_ms, ts_ms, outcome, stage, sent, received) VALUES (1,'v4',60000,60001,'ok','icmp',5,4);
                 INSERT INTO incidents(key, rule, resource, severity, state, opened_ms, open_evidence, last_evidence, policy_version) VALUES ('check:o:2:v4','check_failure','b (IPv4)','critical','open',9,'{}','{}',1);",
            )
            .unwrap();
    }
    let db = Db::open(&path, OpenMode::ReadWriteMigrate).unwrap();
    let c = db.connection();
    let t = crate::targets::list(c).unwrap();
    assert_eq!(t.len(), 2);
    let b = t.iter().find(|t| t.id == 2).unwrap();
    assert_eq!((b.agent_id, b.interval_s, b.enabled), (Some(7), 30, true));
    assert_eq!(b.expect.as_deref(), Some("2xx|ok"));
    assert!(b.retired.is_none());
    assert!(!t.iter().find(|t| t.id == 1).unwrap().enabled);
    let r = crate::targets::latest_results(c, 1).unwrap();
    assert_eq!(
        (r[0].sent, r[0].received, r[0].facts.is_none()),
        (Some(5), Some(4), true)
    );
    let count = |sql: &str| c.query_row(sql, [], |r| r.get::<_, i64>(0)).unwrap();
    assert_eq!(count("SELECT COUNT(*) FROM target_schedule"), 2);
    assert_eq!(
        count("SELECT COUNT(*) FROM agent_samples WHERE cpu_pct = 12.5"),
        1
    );
    assert_eq!(
        count("SELECT COUNT(*) FROM incidents WHERE state = 'open'"),
        1
    );
    assert_eq!(count("SELECT COUNT(*) FROM pragma_foreign_key_check"), 0);
    // Removing the node still removes its monitors.
    c.execute("DELETE FROM agents WHERE id = 7", []).unwrap();
    assert_eq!(count("SELECT COUNT(*) FROM targets"), 1);
    // Late results of a removed monitor must not reach a new one.
    c.execute_batch(
        "INSERT INTO agents(name, token_hash, created_ms) VALUES ('again', x'09', 1);
         INSERT INTO targets(name, grp, protocol, host, families, interval_s, timeout_ms, enabled, approved_at_ms, created_ms)
         VALUES ('new', 'custom', 'icmp', '192.0.2.9', 'v4', 60, 2000, 1, 1, 1);",
    )
    .unwrap();
    assert_eq!(count("SELECT MAX(id) FROM agents"), 8);
    assert_eq!(count("SELECT MAX(id) FROM targets"), 3);
}

/// Monitor types of preview builds are paused with their history, never
/// converted or deleted.
#[test]
fn retired_monitor_types_are_paused_and_kept() {
    let d = tempfile::tempdir().unwrap();
    let path = d.path().join("ivm.db");
    drop(Db::open(&path, OpenMode::ReadWriteMigrate).unwrap());
    {
        // As a preview build with schema 14 left it.
        let c = rusqlite::Connection::open(&path).unwrap();
        c.execute_batch(
            "DROP TABLE routes; DROP TABLE route_watches; DELETE FROM schema_migrations WHERE version = 15;
             INSERT INTO targets(id, name, grp, protocol, host, port, options, families, interval_s, timeout_ms, enabled, approved_at_ms, created_ms) VALUES
               (1, 'a', 'custom', 'quic', '192.0.2.1', 443, '{\"alpn\":\"h3\"}', 'v4', 60, 2000, 1, 1, 1),
               (2, 'b', 'custom', 'dns', 'example.com', NULL, '{\"record\":\"MX\"}', 'v4', 60, 2000, 1, 1, 1),
               (3, 'c', 'custom', 'icmp', '192.0.2.3', NULL, '{}', 'v4', 60, 2000, 1, 1, 1);
             INSERT INTO target_schedule(target_id, interval_s, enabled, effective_from_ms) SELECT id, 60, 1, 1 FROM targets;
             INSERT INTO check_results(target_id, family, slot_start_ms, ts_ms, outcome, stage) VALUES (1,'v4',60000,60001,'ok','quic');",
        )
        .unwrap();
    }
    let db = Db::open(&path, OpenMode::ReadWriteMigrate).unwrap();
    let c = db.connection();
    let t = crate::targets::list(c).unwrap();
    let on: Vec<(i64, bool, Option<&str>)> = t
        .iter()
        .map(|t| (t.id, t.enabled, t.retired.as_deref()))
        .collect();
    assert_eq!(
        on,
        [
            (1, false, Some("QUIC")),
            (2, false, Some("DNS")),
            (3, true, None)
        ]
    );
    let n: i64 = c
        .query_row("SELECT COUNT(*) FROM check_results", [], |r| r.get(0))
        .unwrap();
    assert_eq!(n, 1, "the history stays");
    let stored: String = c
        .query_row("SELECT options FROM targets WHERE id = 1", [], |r| r.get(0))
        .unwrap();
    assert!(stored.contains("h3"), "the settings stay");
}
