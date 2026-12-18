use super::*;
use crate::secrets::KEY_LEN;
use crate::storage::{Db, OpenMode};

const MIN: i64 = 60_000;

fn db(dir: &tempfile::TempDir) -> Db {
    Db::open(&dir.path().join("a.db"), OpenMode::ReadWriteMigrate).unwrap()
}

fn pepper() -> MasterKey {
    MasterKey::from_bytes([9u8; KEY_LEN])
}

fn fail_n(conn: &mut Connection, source: &str, start: i64, n: usize) {
    for i in 0..n {
        match reserve(conn, source, UnixMillis(start + i as i64), &DEFAULT_LIMITS).unwrap() {
            Admission::Reserved(id) => finish(conn, id, AttemptEnd::Failed).unwrap(),
            Admission::Limited { .. } => panic!("limited too early at {i}"),
        }
    }
}

#[test]
fn hash_and_verify_with_pepper() {
    let p = pin::parse("012589").unwrap();
    let k = pepper();
    let phc = hash_pin(&p, &k).unwrap();
    assert!(phc.starts_with("$argon2id$v=19$m=19456,t=2,p=1$"), "{phc}");
    assert!(!phc.contains("012589"));
    assert!(verify_pin(&p, &phc, &k).unwrap());
    assert!(!verify_pin(&pin::parse("012588").unwrap(), &phc, &k).unwrap());
    // A different pepper (e.g. a stolen DB on another machine) cannot verify.
    assert!(!verify_pin(&p, &phc, &MasterKey::from_bytes([1u8; KEY_LEN])).unwrap());
    // Unique salt per hash.
    assert_ne!(phc, hash_pin(&p, &k).unwrap());
}

#[test]
fn per_source_limit_and_retry_after() {
    let dir = tempfile::tempdir().unwrap();
    let mut d = db(&dir);
    let c = d.connection_mut();
    let lim = Limits {
        global: 100,
        daily: 100,
        ..DEFAULT_LIMITS
    };
    for i in 0..5 {
        let Admission::Reserved(id) =
            reserve(c, "198.51.100.1", UnixMillis(1_000 + i), &lim).unwrap()
        else {
            panic!()
        };
        finish(c, id, AttemptEnd::Failed).unwrap();
    }
    match reserve(c, "198.51.100.1", UnixMillis(2_000), &lim).unwrap() {
        Admission::Limited { retry_after } => {
            // Oldest failure at 1_000 expires at 1_000 + 15 min.
            assert_eq!(
                retry_after,
                Duration::from_millis((1_000 + 15 * MIN - 2_000) as u64)
            );
        }
        a => panic!("{a:?}"),
    }
    // Another source is unaffected by the per-source budget.
    assert!(matches!(
        reserve(c, "198.51.100.2", UnixMillis(2_000), &lim).unwrap(),
        Admission::Reserved(_)
    ));
    // After the window passes, the first source may try again.
    assert!(matches!(
        reserve(c, "198.51.100.1", UnixMillis(1_001 + 15 * MIN), &lim).unwrap(),
        Admission::Reserved(_)
    ));
}

#[test]
fn global_and_daily_limits() {
    let dir = tempfile::tempdir().unwrap();
    let mut d = db(&dir);
    let c = d.connection_mut();
    for i in 0..5 {
        fail_n(c, &format!("203.0.113.{i}"), i * 1000, 1);
    }
    assert!(matches!(
        reserve(c, "203.0.113.99", UnixMillis(10_000), &DEFAULT_LIMITS).unwrap(),
        Admission::Limited { .. }
    ));
    // Spread 10 failures over a day: the 24 h cap applies.
    let dir2 = tempfile::tempdir().unwrap();
    let mut d2 = db(&dir2);
    let c2 = d2.connection_mut();
    for i in 0..10 {
        fail_n(c2, "203.0.113.7", i * 20 * MIN, 1);
    }
    match reserve(
        c2,
        "203.0.113.8",
        UnixMillis(10 * 20 * MIN),
        &DEFAULT_LIMITS,
    )
    .unwrap()
    {
        Admission::Limited { retry_after } => {
            assert!(retry_after > Duration::from_secs(3600), "{retry_after:?}")
        }
        a => panic!("{a:?}"),
    }
}

#[test]
fn success_does_not_erase_abuse_history() {
    let dir = tempfile::tempdir().unwrap();
    let mut d = db(&dir);
    let c = d.connection_mut();
    fail_n(c, "198.51.100.1", 0, 4);
    let Admission::Reserved(id) =
        reserve(c, "198.51.100.1", UnixMillis(100), &DEFAULT_LIMITS).unwrap()
    else {
        panic!()
    };
    finish(c, id, AttemptEnd::Succeeded).unwrap();
    // 4 failures still count: one more failure hits the limit.
    fail_n(c, "198.51.100.1", 200, 1);
    assert!(matches!(
        reserve(c, "198.51.100.1", UnixMillis(300), &DEFAULT_LIMITS).unwrap(),
        Admission::Limited { .. }
    ));
}

#[test]
fn limits_persist_across_restart_and_pending_counts() {
    let dir = tempfile::tempdir().unwrap();
    {
        let mut d = db(&dir);
        let c = d.connection_mut();
        fail_n(c, "198.51.100.1", 0, 3);
        // Two reservations left pending, as if the process crashed mid-hash.
        for _ in 0..2 {
            assert!(matches!(
                reserve(c, "198.51.100.1", UnixMillis(10), &DEFAULT_LIMITS).unwrap(),
                Admission::Reserved(_)
            ));
        }
    }
    let mut d = db(&dir);
    assert!(matches!(
        reserve(
            d.connection_mut(),
            "198.51.100.1",
            UnixMillis(20),
            &DEFAULT_LIMITS
        )
        .unwrap(),
        Admission::Limited { .. }
    ));
}

#[test]
fn concurrent_reservations_never_exceed_budget() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("a.db");
    Db::open(&path, OpenMode::ReadWriteMigrate).unwrap();
    let handles: Vec<_> = (0..16)
        .map(|i| {
            let path = path.clone();
            std::thread::spawn(move || {
                let mut d = Db::open(&path, OpenMode::ReadWriteMigrate).unwrap();
                matches!(
                    reserve(
                        d.connection_mut(),
                        &format!("198.51.100.{i}"),
                        UnixMillis(1_000),
                        &DEFAULT_LIMITS
                    )
                    .unwrap(),
                    Admission::Reserved(_)
                )
            })
        })
        .collect();
    let reserved = handles
        .into_iter()
        .map(|h| h.join().unwrap())
        .filter(|&b| b)
        .count();
    assert_eq!(reserved, 5, "global budget is 5 concurrent reservations");
}

#[test]
fn clock_jump_backwards_keeps_failures_counted() {
    let dir = tempfile::tempdir().unwrap();
    let mut d = db(&dir);
    let c = d.connection_mut();
    fail_n(c, "198.51.100.1", 10 * 3600 * 1000, 5);
    // Clock steps back 5 hours: the "future" failures still count.
    match reserve(
        c,
        "198.51.100.1",
        UnixMillis(5 * 3600 * 1000),
        &DEFAULT_LIMITS,
    )
    .unwrap()
    {
        Admission::Limited { retry_after } => assert!(retry_after >= Duration::from_secs(5 * 3600)),
        a => panic!("{a:?}"),
    }
}

#[test]
fn pin_reset_clears_lockout_and_revokes_sessions() {
    let dir = tempfile::tempdir().unwrap();
    let mut d = db(&dir);
    let c = d.connection_mut();
    let g1 = set_pin(c, "phc-1", "test", UnixMillis(0)).unwrap();
    let s = create_session(
        c,
        g1,
        "198.51.100.1",
        UnixMillis(1),
        &DEFAULT_SESSION_POLICY,
    )
    .unwrap();
    fail_n(c, "198.51.100.1", 2, 5);
    assert!(matches!(
        reserve(c, "198.51.100.1", UnixMillis(10), &DEFAULT_LIMITS).unwrap(),
        Admission::Limited { .. }
    ));
    let g2 = set_pin(c, "phc-2", "test", UnixMillis(20)).unwrap();
    assert_eq!(g2, g1 + 1);
    assert!(matches!(
        reserve(c, "198.51.100.1", UnixMillis(30), &DEFAULT_LIMITS).unwrap(),
        Admission::Reserved(_)
    ));
    assert_eq!(
        validate_session(c, s.token.expose(), UnixMillis(40), &DEFAULT_SESSION_POLICY).unwrap(),
        None
    );
    let history: i64 = c
        .query_row(
            "SELECT COUNT(*) FROM auth_attempts WHERE state = 'cleared'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(history, 5, "history kept for audit");
}

#[test]
fn session_lifecycle() {
    let dir = tempfile::tempdir().unwrap();
    let mut d = db(&dir);
    let c = d.connection_mut();
    let p = DEFAULT_SESSION_POLICY;
    let g = set_pin(c, "phc", "test", UnixMillis(0)).unwrap();
    let s = create_session(c, g, "198.51.100.1", UnixMillis(1_000), &p).unwrap();
    assert_eq!(s.csrf.expose(), csrf_for(s.token.expose()).expose());
    let info = validate_session(c, s.token.expose(), UnixMillis(2_000), &p)
        .unwrap()
        .unwrap();
    assert!(info.csrf_matches(s.csrf.expose()));
    assert!(!info.csrf_matches(""));
    assert!(!info.csrf_matches("forged"));
    // Activity every 20 minutes keeps it alive until the 8 h absolute limit.
    let mut t = 2_000;
    while t < 7 * 3600 * 1000 {
        t += 20 * MIN;
        assert!(
            validate_session(c, s.token.expose(), UnixMillis(t), &p)
                .unwrap()
                .is_some(),
            "t={t}"
        );
    }
    assert!(
        validate_session(c, s.token.expose(), UnixMillis(1_000 + 8 * 3600 * 1000), &p)
            .unwrap()
            .is_none()
    );

    // Idle timeout.
    let s2 = create_session(c, g, "x", UnixMillis(0), &p).unwrap();
    assert!(
        validate_session(c, s2.token.expose(), UnixMillis(30 * MIN), &p)
            .unwrap()
            .is_none()
    );
    // Logout revokes.
    let s3 = create_session(c, g, "x", UnixMillis(0), &p).unwrap();
    let i3 = validate_session(c, s3.token.expose(), UnixMillis(1), &p)
        .unwrap()
        .unwrap();
    revoke_session(c, &i3).unwrap();
    assert!(
        validate_session(c, s3.token.expose(), UnixMillis(2), &p)
            .unwrap()
            .is_none()
    );
    // Garbage tokens.
    assert!(
        validate_session(c, "", UnixMillis(2), &p)
            .unwrap()
            .is_none()
    );
    assert!(
        validate_session(c, &"a".repeat(500), UnixMillis(2), &p)
            .unwrap()
            .is_none()
    );
}

#[test]
fn active_sessions_are_bounded() {
    let dir = tempfile::tempdir().unwrap();
    let mut d = db(&dir);
    let c = d.connection_mut();
    let g = set_pin(c, "phc", "test", UnixMillis(0)).unwrap();
    let first = create_session(c, g, "x", UnixMillis(1), &DEFAULT_SESSION_POLICY).unwrap();
    for i in 0..10 {
        create_session(c, g, "x", UnixMillis(2 + i), &DEFAULT_SESSION_POLICY).unwrap();
    }
    assert_eq!(active_sessions(c).unwrap(), 5);
    assert!(
        validate_session(
            c,
            first.token.expose(),
            UnixMillis(100),
            &DEFAULT_SESSION_POLICY
        )
        .unwrap()
        .is_none()
    );
}

#[test]
fn source_keys() {
    assert_eq!(source_key("198.51.100.7".parse().unwrap()), "198.51.100.7");
    assert_eq!(
        source_key("::ffff:198.51.100.7".parse().unwrap()),
        "198.51.100.7"
    );
    assert_eq!(
        source_key("2001:db8:1:2:aaaa::1".parse().unwrap()),
        "2001:db8:1:2::/64"
    );
    assert_eq!(
        source_key("2001:db8:1:2:bbbb::9".parse().unwrap()),
        "2001:db8:1:2::/64"
    );
}
