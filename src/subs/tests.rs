use super::*;
use crate::storage::OpenMode;

const U: &str = "b831381d-6324-4d53-ad4f-8cda48b30811";

fn db() -> (tempfile::TempDir, Arc<Mutex<Db>>, Arc<MasterKey>) {
    let d = tempfile::tempdir().unwrap();
    let db = Db::open(&d.path().join("ivm.db"), OpenMode::ReadWriteMigrate).unwrap();
    (
        d,
        Arc::new(Mutex::new(db)),
        Arc::new(MasterKey::from_bytes([3; 32])),
    )
}

fn feed(lines: &[String]) -> parse::Parsed {
    parse::parse_feed(lines.join("\n").as_bytes()).unwrap()
}

#[test]
fn reconcile_adds_removes_returns_and_seals() {
    let (dir, db, key) = db();
    let id = add(
        &mut lock(&db),
        &key,
        "Main",
        "https://sub.example.com/api/sub?token=SECRET-TOKEN",
        3600,
        600,
    )
    .unwrap();
    let a = format!("vless://{U}@a.example.com:443?security=tls");
    let b = "trojan://tr-SECRET@b.example.com:443".to_string();
    let r = reconcile(
        &mut lock(&db),
        &key,
        id,
        &feed(&[a.clone(), b.clone()]),
        UnixMillis(1000),
    )
    .unwrap();
    assert_eq!(
        r,
        Reconciled {
            added: 2,
            ..Default::default()
        }
    );
    let r = reconcile(
        &mut lock(&db),
        &key,
        id,
        &feed(std::slice::from_ref(&a)),
        UnixMillis(2000),
    )
    .unwrap();
    assert_eq!(
        r,
        Reconciled {
            removed: 1,
            unchanged: 1,
            ..Default::default()
        }
    );
    assert_eq!(
        configs(lock(&db).connection(), Some(id), false)
            .unwrap()
            .len(),
        1
    );
    assert_eq!(
        configs(lock(&db).connection(), Some(id), true)
            .unwrap()
            .len(),
        2,
        "history kept"
    );
    let r = reconcile(&mut lock(&db), &key, id, &feed(&[a, b]), UnixMillis(3000)).unwrap();
    assert_eq!(
        r,
        Reconciled {
            returned: 1,
            unchanged: 1,
            ..Default::default()
        }
    );
    // Material is sealed and the view never exposes it.
    let rows = configs(lock(&db).connection(), Some(id), false).unwrap();
    let tr = rows.iter().find(|r| r.family == "trojan").unwrap();
    let m = config_material(&lock(&db), &key, tr).unwrap();
    assert_eq!(m.secret, "tr-SECRET");
    let json = serde_json::to_string(&rows).unwrap();
    assert!(
        !json.contains("SECRET") && !json.contains("example.com"),
        "{json}"
    );
    let subs = serde_json::to_string(&list(lock(&db).connection()).unwrap()).unwrap();
    assert!(
        !subs.contains("SECRET-TOKEN") && subs.contains("….example.com"),
        "{subs}"
    );
    drop(db);
    let raw = std::fs::read(dir.path().join("ivm.db")).unwrap();
    for needle in [&b"SECRET-TOKEN"[..], b"tr-SECRET"] {
        assert!(
            !raw.windows(needle.len()).any(|w| w == needle),
            "stored in clear text"
        );
    }
}

#[test]
fn failed_or_empty_refresh_never_erases_membership() {
    let (_d, db, key) = db();
    let id = add(
        &mut lock(&db),
        &key,
        "F",
        "https://s.example.com/x",
        3600,
        600,
    )
    .unwrap();
    reconcile(
        &mut lock(&db),
        &key,
        id,
        &feed(&[format!("vless://{U}@a.example.com:443")]),
        UnixMillis(1),
    )
    .unwrap();
    assert!(parse::parse_feed(b"").is_err());
    record_fetch_error(
        lock(&db).connection(),
        id,
        "parse failed: empty",
        UnixMillis(2),
    )
    .unwrap();
    assert_eq!(
        configs(lock(&db).connection(), Some(id), false)
            .unwrap()
            .len(),
        1
    );
    let s = &list(lock(&db).connection()).unwrap()[0];
    assert_eq!(
        (s.last_ok_ms, s.last_fetch_ms, s.last_error.as_deref()),
        (Some(1), Some(2), Some("parse failed: empty"))
    );
}

#[test]
fn health_availability_coverage_and_recovery() {
    let (_d, db, key) = db();
    let id = add(
        &mut lock(&db),
        &key,
        "H",
        "https://s.example.com/x",
        3600,
        600,
    )
    .unwrap();
    reconcile(
        &mut lock(&db),
        &key,
        id,
        &feed(&[format!("vless://{U}@a.example.com:443")]),
        UnixMillis(1),
    )
    .unwrap();
    let cid = configs(lock(&db).connection(), Some(id), false).unwrap()[0]
        .id
        .clone();
    let mk = |o: Outcome, ms: Option<f64>| TestResult {
        outcome: o,
        stage: if o == Outcome::Verified { 5 } else { 3 },
        reason: "r".into(),
        timings: crate::proxytest::Timings {
            request_ms: ms,
            ..Default::default()
        },
        cert_unverified: false,
        engine: "e".into(),
        bound: None,
    };
    let c = lock(&db);
    for (t, o) in [
        (10, Outcome::Verified),
        (20, Outcome::HandshakeFailed),
        (30, Outcome::Inconclusive),
        (40, Outcome::Verified),
    ] {
        record_test(c.connection(), &cid, UnixMillis(t), &mk(o, Some(t as f64))).unwrap();
    }
    let h = health(c.connection(), &cid, 50, 1000).unwrap();
    assert_eq!(h.availability_pct, Some(200.0 / 3.0));
    assert_eq!(h.coverage_pct, Some(75.0));
    assert_eq!(
        (h.last_recovery_ms, h.last_success_ms, h.latency_ms),
        (Some(40), Some(40), Some(40.0))
    );
    assert!(h.failed_stage.is_none());
}

#[test]
fn removal_deletes_sealed_material() {
    let (_d, db, key) = db();
    let id = add(
        &mut lock(&db),
        &key,
        "R",
        "https://s.example.com/x",
        3600,
        600,
    )
    .unwrap();
    reconcile(
        &mut lock(&db),
        &key,
        id,
        &feed(&[format!("vless://{U}@a.example.com:443")]),
        UnixMillis(1),
    )
    .unwrap();
    assert!(remove(&mut lock(&db), id).unwrap());
    let n: i64 = lock(&db)
        .connection()
        .query_row(
            "SELECT COUNT(*) FROM secrets WHERE purpose LIKE 'subscription%'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(n, 0);
    assert!(matches!(
        add(
            &mut lock(&db),
            &key,
            "x",
            "http://plain.example.com/",
            3600,
            600
        ),
        Err(SubError::Invalid(_))
    ));
}

#[tokio::test]
async fn pasted_configurations_are_sealed_and_refresh_without_network() {
    let (_d, db, key) = db();
    let text = format!(
        "vless://{U}@a.example.com:443?security=tls\n[not a config]\ntrojan://pw@b.example.com:443"
    );
    assert!(matches!(
        add_inline(&mut lock(&db), &key, "P", "nothing usable", 600),
        Err(SubError::Invalid(_))
    ));
    let id = add_inline(&mut lock(&db), &key, "P", &text, 600).unwrap();
    // Sealed: the plaintext is not in the database file's tables.
    let leaked: i64 = lock(&db)
        .connection()
        .query_row(
            "SELECT COUNT(*) FROM subscriptions WHERE host_hint LIKE '%example%'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(leaked, 0);
    let sub = list(lock(&db).connection())
        .unwrap()
        .into_iter()
        .find(|s| s.id == id)
        .unwrap();
    assert_eq!(sub.host_hint, "pasted");
    let (parsed, rec) = refresh(&db, &key, &sub).await.unwrap();
    assert_eq!((parsed.configs.len(), parsed.issues.len()), (2, 1));
    assert_eq!(rec.added, 2);
    let big = "x".repeat(MAX_INLINE_BYTES + 1);
    assert!(add_inline(&mut lock(&db), &key, "Q", &big, 600).is_err());
}
