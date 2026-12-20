use super::*;
use crate::storage::{Db, OpenMode};

fn db() -> (tempfile::TempDir, Db) {
    let d = tempfile::tempdir().unwrap();
    let db = Db::open(&d.path().join("t.db"), OpenMode::ReadWriteMigrate).unwrap();
    (d, db)
}

fn req(code: &str) -> JoinRequest {
    JoinRequest {
        code: code.into(),
        hostname: "edge-1".into(),
        version: "1.0.0".into(),
    }
}

fn target(db: &mut Db, agent: Option<i64>, host: &str) -> i64 {
    let t = targets::NewTarget {
        name: host.into(),
        group: targets::Group::Custom,
        protocol: Protocol::Tcp,
        host: host.into(),
        port: Some(443),
        path: None,
        expect: None,
        families: Families::V4,
        interval_s: 60,
        timeout_ms: 2000,
        approved: true,
        agent_id: agent,
    };
    targets::add(db.connection_mut(), &t, UnixMillis(0)).unwrap()
}

fn result(target_id: i64, ts: i64) -> AgentResult {
    AgentResult {
        target_id,
        family: "v4".into(),
        ts_ms: ts,
        outcome: CheckOutcome::Ok,
        stage: "connect".into(),
        reason: None,
        latency_ms: Some(12.5),
        rtt_min_ms: None,
        rtt_avg_ms: None,
        rtt_max_ms: None,
        jitter_ms: None,
        sent: None,
        received: None,
        detail: None,
    }
}

#[test]
fn codes_are_one_time_expire_and_tolerate_typing() {
    let (_d, mut db) = db();
    let now = UnixMillis(1_000_000);
    let (code, exp) = create_pairing(db.connection(), "Frankfurt 01", now).unwrap();
    assert_eq!(exp, now.0 + PAIRING_TTL_MS);
    assert_eq!(code.len(), 11);
    let typed = code.to_lowercase().replace('-', " ");
    let j = join(db.connection_mut(), &req(&typed), "198.51.100.4", now)
        .unwrap()
        .expect("joined");
    assert_eq!(j.name, "Frankfurt 01");
    assert!(
        join(db.connection_mut(), &req(&code), "198.51.100.4", now)
            .unwrap()
            .is_none(),
        "second use refused"
    );
    let (c2, _) = create_pairing(db.connection(), "Late", now).unwrap();
    let late = UnixMillis(now.0 + PAIRING_TTL_MS + 1);
    assert!(
        join(db.connection_mut(), &req(&c2), "198.51.100.5", late)
            .unwrap()
            .is_none(),
        "expired refused"
    );
    // Only hashes are stored.
    let n: i64 = db
        .connection()
        .query_row(
            "SELECT COUNT(*) FROM agents WHERE token_hash = ?1",
            [j.token.as_bytes()],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(n, 0);
    assert_eq!(authenticate(db.connection(), &j.token).unwrap(), Some(j.id));
    assert_eq!(
        authenticate(db.connection(), "x".repeat(43).as_str()).unwrap(),
        None
    );
    assert!(valid_name("").is_err() && valid_name(&"n".repeat(41)).is_err());
}

#[test]
fn heartbeat_stores_samples_and_only_own_results() {
    let (_d, mut db) = db();
    let now = UnixMillis(10_000_000);
    let (code, _) = create_pairing(db.connection(), "A", now).unwrap();
    let a = join(db.connection_mut(), &req(&code), "198.51.100.4", now)
        .unwrap()
        .unwrap();
    let (code2, _) = create_pairing(db.connection(), "B", now).unwrap();
    let b = join(db.connection_mut(), &req(&code2), "198.51.100.5", now)
        .unwrap()
        .unwrap();
    let mine = target(&mut db, Some(a.id), "one.example");
    let theirs = target(&mut db, Some(b.id), "two.example");
    let local = target(&mut db, None, "three.example");
    assert_eq!(
        assignments(db.connection(), a.id)
            .unwrap()
            .iter()
            .map(|x| x.id)
            .collect::<Vec<_>>(),
        vec![mine]
    );
    assert_eq!(list(db.connection(), now).unwrap()[0].state, "waiting");
    let hb = Heartbeat {
        hostname: "edge-1".into(),
        version: "1.0.0".into(),
        metrics: Metrics {
            cpu_pct: Some(19.0),
            mem_pct: Some(250.0),
            ..Default::default()
        },
        results: vec![
            result(mine, now.0 - 1000),
            result(theirs, now.0),
            result(local, now.0),
            result(mine, now.0 + 3_600_000),
        ],
    };
    assert_eq!(
        heartbeat(db.connection_mut(), a.id, &hb, "198.51.100.4", now).unwrap(),
        1
    );
    let v = list(db.connection(), now).unwrap();
    let av = v.iter().find(|x| x.id == a.id).unwrap();
    assert_eq!(av.state, "online");
    let s = av.latest.as_ref().unwrap();
    assert_eq!(s.cpu_pct, Some(19.0));
    assert_eq!(
        s.mem_pct, None,
        "impossible values are dropped, not clamped"
    );
    let stored: i64 = db
        .connection()
        .query_row("SELECT COUNT(*) FROM check_results", [], |r| r.get(0))
        .unwrap();
    assert_eq!(stored, 1);
    assert_eq!(
        state(Some(now.0), UnixMillis(now.0 + OFFLINE_AFTER_MS + 1)),
        "offline"
    );
    // Revoking removes the token, samples and the node's checks.
    assert!(remove(db.connection(), a.id, now).unwrap());
    assert_eq!(authenticate(db.connection(), &a.token).unwrap(), None);
    let left: i64 = db
        .connection()
        .query_row("SELECT COUNT(*) FROM targets WHERE id = ?1", [mine], |r| {
            r.get(0)
        })
        .unwrap();
    assert_eq!(left, 0);
}

#[test]
fn agent_checks_are_not_duplicates_of_mother_checks_and_need_a_paired_node() {
    let (_d, mut db) = db();
    let now = UnixMillis(1);
    let (code, _) = create_pairing(db.connection(), "A", now).unwrap();
    let a = join(db.connection_mut(), &req(&code), "198.51.100.4", now)
        .unwrap()
        .unwrap();
    target(&mut db, None, "same.example");
    target(&mut db, Some(a.id), "same.example");
    let t = targets::NewTarget {
        name: "x".into(),
        group: targets::Group::Custom,
        protocol: Protocol::Tcp,
        host: "x.example".into(),
        port: Some(443),
        path: None,
        expect: None,
        families: Families::V4,
        interval_s: 60,
        timeout_ms: 2000,
        approved: true,
        agent_id: Some(999),
    };
    assert!(targets::add(db.connection_mut(), &t, now).is_err());
}
