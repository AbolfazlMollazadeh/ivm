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

fn pair(db: &mut Db, name: &str, now: UnixMillis) -> (String, i64) {
    let p = create_pairing(db.connection_mut(), name, None, None, now).unwrap();
    (p.code, p.expires_ms)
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
        options: Default::default(),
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
        facts: Default::default(),
    }
}

#[test]
fn codes_are_one_time_expire_and_tolerate_typing() {
    let (_d, mut db) = db();
    let now = UnixMillis(1_000_000);
    let (code, exp) = pair(&mut db, "Frankfurt 01", now);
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
    let (c2, _) = pair(&mut db, "Late", now);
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
    let (code, _) = pair(&mut db, "A", now);
    let a = join(db.connection_mut(), &req(&code), "198.51.100.4", now)
        .unwrap()
        .unwrap();
    let (code2, _) = pair(&mut db, "B", now);
    let b = join(db.connection_mut(), &req(&code2), "198.51.100.5", now)
        .unwrap()
        .unwrap();
    let mine = target(&mut db, Some(a.id), "one.example");
    let theirs = target(&mut db, Some(b.id), "two.example");
    let local = target(&mut db, None, "three.example");
    let given_ids: Vec<i64> = assignments(db.connection(), a.id)
        .unwrap()
        .iter()
        .map(|x| x.id)
        .collect();
    assert_eq!(given_ids, [mine]);
    assert_eq!(list(db.connection(), now).unwrap()[0].state, "waiting");
    let hb = Heartbeat {
        life: None,
        done: vec![],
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
    let (code, _) = pair(&mut db, "A", now);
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
        options: Default::default(),
    };
    assert!(targets::add(db.connection_mut(), &t, now).is_err());
}

#[test]
fn pending_pairings_can_be_withdrawn_or_replaced() {
    let (_d, mut db) = db();
    let now = UnixMillis(1_000_000);
    let a = create_pairing(db.connection_mut(), "Edge", None, None, now).unwrap();
    let b = create_pairing(db.connection_mut(), "Edge", Some(a.id), None, now).unwrap();
    assert_ne!(a.id, b.id);
    let p = pending(db.connection(), now).unwrap();
    assert_eq!(p.iter().map(|x| x.id).collect::<Vec<_>>(), [b.id]);
    // The replaced command stopped working; the new one is still good.
    let j = join(db.connection_mut(), &req(&a.code), "198.51.100.4", now).unwrap();
    assert!(j.is_none());
    assert_eq!(joined(b.id), None);
    let n = join(db.connection_mut(), &req(&b.code), "198.51.100.4", now)
        .unwrap()
        .unwrap();
    assert_eq!(joined(b.id), Some((n.id, now.0)));
    assert!(pending(db.connection(), now).unwrap().is_empty());

    let c = create_pairing(db.connection_mut(), "Other", None, None, now).unwrap();
    assert!(withdraw(db.connection(), c.id, now).unwrap());
    assert!(!withdraw(db.connection(), c.id, now).unwrap());
    let j = join(db.connection_mut(), &req(&c.code), "198.51.100.4", now).unwrap();
    assert!(j.is_none());

    assert!(rename(db.connection(), n.id, " Edge 02 ").unwrap());
    assert_eq!(list(db.connection(), now).unwrap()[0].name, "Edge 02");
    assert!(rename(db.connection(), n.id, "").is_err());
    assert!(!rename(db.connection(), 999, "x").unwrap());
}

#[test]
fn reconnecting_keeps_the_node_and_replaces_its_token() {
    let (_d, mut db) = db();
    let now = UnixMillis(1_000_000);
    let (code, _) = pair(&mut db, "Edge", now);
    let old = join(db.connection_mut(), &req(&code), "198.51.100.4", now)
        .unwrap()
        .unwrap();
    let monitor = target(&mut db, Some(old.id), "one.example");
    let p = create_pairing(db.connection_mut(), "Edge", None, Some(old.id), now).unwrap();
    assert_eq!(pending(db.connection(), now).unwrap()[0].node, Some(old.id));
    // The current token works until the new command is used.
    let auth = |db: &Db, t: &str| authenticate(db.connection(), t).unwrap();
    assert_eq!(auth(&db, &old.token), Some(old.id));
    let new = join(db.connection_mut(), &req(&p.code), "198.51.100.9", now)
        .unwrap()
        .unwrap();
    assert_eq!(new.id, old.id);
    assert_eq!(auth(&db, &old.token), None);
    assert_eq!(auth(&db, &new.token), Some(old.id));
    assert_eq!(list(db.connection(), now).unwrap().len(), 1);
    assert_eq!(assignments(db.connection(), old.id).unwrap()[0].id, monitor);

    // A node removed meanwhile does not come back.
    let p = create_pairing(db.connection_mut(), "Edge", None, Some(old.id), now).unwrap();
    remove(db.connection_mut(), old.id, now).unwrap();
    let j = join(db.connection_mut(), &req(&p.code), "198.51.100.9", now).unwrap();
    assert!(j.is_none());
    assert!(list(db.connection(), now).unwrap().is_empty());
    assert!(create_pairing(db.connection_mut(), "Edge", None, Some(old.id), now).is_err());
}

#[test]
fn gaps_and_edited_checks() {
    let (_d, mut db) = db();
    let t0 = 100_000_000;
    let (code, _) = pair(&mut db, "A", UnixMillis(t0));
    let a = join(
        db.connection_mut(),
        &req(&code),
        "198.51.100.4",
        UnixMillis(t0),
    )
    .unwrap()
    .unwrap();
    let mine = target(&mut db, Some(a.id), "one.example");
    let mut beat = |at: i64, results: Vec<AgentResult>| {
        let hb = Heartbeat {
            life: None,
            done: vec![],
            hostname: "e".into(),
            version: "1".into(),
            metrics: Metrics::default(),
            results,
        };
        heartbeat(
            db.connection_mut(),
            a.id,
            &hb,
            "198.51.100.4",
            UnixMillis(at),
        )
        .unwrap()
    };
    assert_eq!(
        beat(t0, vec![result(mine, t0)]),
        1,
        "first heartbeat counts"
    );
    beat(t0 + 30_000, vec![]);
    beat(t0 + 630_000, vec![]);
    let g = gaps(db.connection(), a.id, 0, UnixMillis(t0 + 640_000)).unwrap();
    assert_eq!(
        g,
        [Gap {
            from_ms: t0 + 30_000,
            to_ms: Some(t0 + 630_000)
        }]
    );
    let g = gaps(db.connection(), a.id, 0, UnixMillis(t0 + 900_000)).unwrap();
    assert_eq!((g.len(), g[0].to_ms), (2, None), "a gap that still lasts");

    // Edited at +650 s: the node hears about it at +660 s, so what it
    // reports then was still measured on the old destination.
    let mut t = targets::list(db.connection()).unwrap().remove(0);
    t.host = "two.example".into();
    let new = targets::NewTarget {
        name: t.name,
        group: t.group,
        protocol: t.protocol,
        host: t.host,
        port: t.port,
        path: None,
        expect: None,
        families: t.families,
        interval_s: 60,
        timeout_ms: 2000,
        approved: true,
        agent_id: Some(a.id),
        options: Default::default(),
    };
    let edit = UnixMillis(t0 + 650_000);
    targets::update(db.connection_mut(), mine, &new, true, edit).unwrap();
    let mut beat = |at: i64, results: Vec<AgentResult>| {
        let hb = Heartbeat {
            life: None,
            done: vec![],
            hostname: "e".into(),
            version: "1".into(),
            metrics: Metrics::default(),
            results,
        };
        heartbeat(
            db.connection_mut(),
            a.id,
            &hb,
            "198.51.100.4",
            UnixMillis(at),
        )
        .unwrap()
    };
    assert_eq!(beat(t0 + 660_000, vec![result(mine, t0 + 655_000)]), 0);
    assert_eq!(beat(t0 + 690_000, vec![result(mine, t0 + 685_000)]), 1);
}

#[test]
fn a_node_tells_about_stops_crashes_and_its_clock() {
    let d = tempfile::tempdir().unwrap();
    let mut db = Db::open(&d.path().join("d.db"), OpenMode::ReadWriteMigrate).unwrap();
    db.connection()
        .execute(
            "INSERT INTO agents(id, name, token_hash, created_ms) VALUES (1, 'a', x'01', 1)",
            [],
        )
        .unwrap();
    let mut say = |at: i64, l: LifeSigns| {
        let hb = Heartbeat {
            life: Some(l),
            done: vec![],
            hostname: "edge".into(),
            version: "1.0.7".into(),
            metrics: Metrics::default(),
            results: vec![],
        };
        heartbeat(db.connection_mut(), 1, &hb, "198.51.100.4", UnixMillis(at)).unwrap();
        crate::diagnose::node::life(db.connection(), 1).unwrap()
    };
    let l = say(
        1_000_000,
        LifeSigns {
            time_ms: 1_090_000,
            crashed: true,
            ..Default::default()
        },
    );
    assert_eq!(
        (l.clock_off_ms, l.crashed_ms, l.stopped_ms),
        (Some(90_000), Some(1_000_000), None)
    );
    let l = say(
        1_100_000,
        LifeSigns {
            time_ms: 1_100_000,
            stopping: true,
            ..Default::default()
        },
    );
    assert_eq!(
        (l.clock_off_ms, l.crashed_ms, l.stopped_ms),
        (Some(0), Some(1_000_000), Some(1_100_000))
    );
    let l = say(
        1_200_000,
        LifeSigns {
            time_ms: 1_200_000,
            outage: Some("cannot reach the Mother server (\u{1b}[31mtimed out)".into()),
            ..Default::default()
        },
    );
    assert_eq!((l.stopped_ms, l.back_ms), (None, Some(1_200_000)));
    assert!(!l.outage.unwrap().contains('\u{1b}'));
}

#[test]
fn a_node_reports_sooner_only_while_someone_tests_from_it() {
    let (_d, mut db) = db();
    let now = UnixMillis(1_000_000_000);
    let mut ids = Vec::new();
    for name in ["a", "b"] {
        let (code, _) = pair(&mut db, name, now);
        ids.push(
            join(db.connection_mut(), &req(&code), "192.0.2.1", now)
                .unwrap()
                .unwrap()
                .id,
        );
    }
    let c = db.connection();
    assert_eq!(next_report_s(c, ids[0], now).unwrap(), HEARTBEAT_S);
    c.execute(
        "INSERT INTO diagnostics(agent_id, kind, subject, state, params, created_ms) VALUES (?1, 'tool', 'ping x', 'done', '{}', ?2)",
        params![ids[0], now.0],
    )
    .unwrap();
    assert_eq!(next_report_s(c, ids[0], now).unwrap(), 10);
    assert_eq!(next_report_s(c, ids[1], now).unwrap(), HEARTBEAT_S);
    let later = UnixMillis(now.0 + 180_001);
    assert_eq!(next_report_s(c, ids[0], later).unwrap(), HEARTBEAT_S);
}
