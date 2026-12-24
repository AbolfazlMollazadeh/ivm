use super::*;
use crate::storage::{Db, OpenMode};
use report::Verdict;

const NOW: i64 = 1_700_000_000_000;

fn at(ms: i64) -> UnixMillis {
    UnixMillis(NOW + ms)
}

fn db() -> (tempfile::TempDir, Db) {
    let d = tempfile::tempdir().unwrap();
    let db = Db::open(&d.path().join("a.db"), OpenMode::ReadWriteMigrate).unwrap();
    db.connection()
        .execute_batch(&format!(
            "INSERT INTO agents(id, name, token_hash, created_ms, last_seen_ms) VALUES (1, 'A', x'01', 1, {NOW}), (2, 'B', x'02', 1, {NOW})"
        ))
        .unwrap();
    (d, db)
}

fn tool(v: serde_json::Value) -> Result<Tool, String> {
    let t: Tool = serde_json::from_value(v).map_err(|e| e.to_string())?;
    t.validate().map_err(String::from)?;
    Ok(t)
}

fn mtu(target: &str) -> Tool {
    tool(serde_json::json!({"tool": "mtu", "target": target})).unwrap()
}

/// A route of the given routers; empty: a silent hop.
fn path(dest: &str, hops: &[&str], reached: bool) -> Report {
    Report {
        verdict: Verdict::Good,
        measured: vec![("Destination".into(), dest.into())],
        path: hops
            .iter()
            .map(|h| h.split_whitespace().map(String::from).collect())
            .collect(),
        reached,
        ..refused("")
    }
}

#[test]
fn hostile_requests_are_refused() {
    let long = "a".repeat(300);
    for host in [
        "",
        " ",
        "a b",
        "example.com;id",
        "$(id)",
        "`id`",
        "-n example.com",
        "https://example.com",
        "example.com/x",
        "example.com:80",
        "a@b.example",
        "exämple.com",
        "\u{202e}example.com",
        "example.com\n",
        "a..b",
        "127.1",
        "2130706433",
        "0x7f000001",
        "10.0.0.0/24",
        "[::1]",
        long.as_str(),
    ] {
        for name in ["mtu", "route"] {
            let t = serde_json::json!({"tool": name, "target": host});
            assert!(tool(t).is_err(), "{host:?}");
        }
    }
    for bad in [
        serde_json::json!({"tool": "shell", "target": "example.com"}),
        serde_json::json!({"tool": "ping", "target": "example.com"}),
        serde_json::json!({"tool": "mtu", "target": "example.com", "port": 1}),
        serde_json::json!({"tool": "mtu", "target": "example.com", "family": "v5"}),
    ] {
        assert!(tool(bad.clone()).is_err(), "{bad}");
    }
}

#[test]
fn internal_addresses_are_recognised_in_every_form() {
    for ip in [
        "127.0.0.1",
        "10.1.2.3",
        "172.16.0.1",
        "192.168.1.1",
        "100.64.0.1",
        "169.254.169.254",
        "0.0.0.0",
        "::1",
        "fd00::1",
        "::ffff:10.0.0.1",
        "::ffff:127.0.0.1",
        "64:ff9b::a00:1",
        "2002:0a00:0001::1",
        "198.18.0.1",
    ] {
        assert!(internal(&ip.parse().unwrap()), "{ip}");
    }
    for ip in [
        "192.0.2.1",
        "1.1.1.1",
        "2001:db8::1",
        "::ffff:1.1.1.1",
        "2002:0101:0101::1",
    ] {
        assert!(!internal(&ip.parse().unwrap()), "{ip}");
    }
}

#[tokio::test]
async fn private_destinations_need_a_monitor() {
    let ask = |target: &str, known: &[&str]| {
        let known = known.iter().map(|k| (*k).to_string()).collect();
        let t = mtu(target);
        async move { run(1, t, known).await.report.unwrap() }
    };
    let r = ask("127.0.0.1", &[]).await;
    assert!(r.summary.contains("private network"), "{r:?}");
    assert!(r.measured.is_empty());
    let r = ask("127.0.0.1", &["127.0.0.1"]).await;
    assert!(!r.summary.contains("private network"), "{r:?}");
    // A name that leads to the inside is no way around it.
    let r = ask("localhost", &[]).await;
    assert!(r.summary.contains("private network"), "{r:?}");
    let r = ask("169.254.169.254", &["169.254.169.254"]).await;
    assert!(r.measured.is_empty(), "{r:?}");
}

#[test]
fn starts_are_limited_per_user_and_in_total() {
    let n = (0..30).filter(|_| admit(b"a")).count();
    assert_eq!(n, PER_USER);
    let all = (0..30u8).filter(|i| admit(&[b'x', *i])).count();
    assert_eq!(all, PER_SERVER - PER_USER);
}

#[test]
fn a_tool_goes_to_its_source_only_and_can_be_stopped() {
    let (_d, db) = db();
    let c = db.connection();
    let id = create(c, Some(1), &mtu("example.com"), None, at(0)).unwrap();
    assert_eq!(
        create(c, Some(1), &mtu("example.com"), None, at(5)).unwrap(),
        id,
        "pressed twice"
    );
    assert!(open_tasks(c, 2, at(10)).unwrap().is_empty());
    assert_eq!(open_tasks(c, 1, at(10)).unwrap()[0].id, id);
    let done = || TaskResult {
        id,
        report: Ok(path("192.0.2.1", &[], true)),
    };
    assert!(!finish(c, Some(2), done(), at(20)).unwrap(), "another node");
    assert!(!finish(c, None, done(), at(20)).unwrap(), "not this server");
    assert!(finish(c, Some(1), done(), at(20)).unwrap());
    assert!(!finish(c, Some(1), done(), at(30)).unwrap(), "only once");
    assert_eq!(get(c, id, at(30)).unwrap().unwrap().state, "done");

    let id = create(c, None, &mtu("example.org"), None, at(40)).unwrap();
    assert!(cancel(c, id, at(41)).unwrap() && !cancel(c, id, at(42)).unwrap());
    let v = get(c, id, at(42)).unwrap().unwrap();
    assert_eq!(v.error.as_deref(), Some("stopped by you"));
    // Lost ones end by themselves, and only a few wait at a time.
    let id = create(c, Some(2), &mtu("a.example"), None, at(50)).unwrap();
    for n in 1..MAX_OPEN {
        create(c, Some(2), &mtu(&format!("{n}.example")), None, at(50)).unwrap();
    }
    assert!(create(c, Some(2), &mtu("b.example"), None, at(51)).is_err());
    let v = get(c, id, at(51 + LOST_MS)).unwrap().unwrap();
    assert_eq!(v.state, "failed");
}

#[tokio::test]
async fn stopping_ends_the_measurement() {
    let (_d, db) = db();
    let id = create(db.connection(), None, &mtu("a.example"), None, at(0)).unwrap();
    let h = tokio::spawn(stoppable(id, std::future::pending()));
    while !running().contains_key(&id) {
        tokio::task::yield_now().await;
    }
    assert!(cancel(db.connection(), id, at(1)).unwrap());
    assert!(h.await.unwrap().is_none());
}

/// One measurement of route 1 at a time; returns kinds, newest first.
fn seen(c: &Connection, ms: i64, r: Result<Report, String>) -> Vec<String> {
    routes::observe(c, 1, r, NOW + ms).unwrap();
    let w = routes::list(c).unwrap().remove(0);
    w.routes.into_iter().map(|r| r.kind).collect()
}

fn follow(c: &Connection) {
    let w = serde_json::json!({"target": "example.com", "source": null});
    let w: routes::NewWatch = serde_json::from_value(w).unwrap();
    assert_eq!(routes::add(c, &w, at(0)).unwrap(), 1);
    assert!(routes::add(c, &w, at(0)).is_err(), "twice");
}

#[test]
fn a_route_change_needs_a_second_measurement() {
    let (_d, db) = db();
    let c = db.connection();
    follow(c);
    let a = ["10.0.0.1", "192.0.2.1", "192.0.2.2", "192.0.2.3", "1.1.1.1"];
    let b = [
        "10.0.0.1",
        "192.0.2.1",
        "198.51.100.2",
        "198.51.100.3",
        "1.1.1.1",
    ];
    let p = |h: &[&str]| Ok(path("1.1.1.1", h, true));
    assert_eq!(seen(c, 0, p(&a)), ["first"]);
    // Silent hops and one other router beside the known one are no change.
    let mut quiet = a;
    quiet[2] = "";
    assert_eq!(seen(c, 1000, p(&quiet)), ["first"]);
    let mut balanced = a;
    balanced[2] = "192.0.2.2 192.0.2.99";
    assert_eq!(seen(c, 2000, p(&balanced)), ["first"]);
    // Once is not enough, and the old path in between starts over.
    assert_eq!(seen(c, 3000, p(&b)), ["first"]);
    assert!(routes::list(c).unwrap()[0].unconfirmed);
    assert_eq!(seen(c, 4000, p(&a)), ["first"]);
    assert_eq!(seen(c, 5000, p(&b)), ["first"]);
    assert_eq!(seen(c, 6000, p(&b)), ["changed", "first"]);
    let w = routes::list(c).unwrap().remove(0);
    let change = w.routes[0].change.clone().unwrap();
    assert!(change.contains("hop 3"), "{change}");
    // Back within a day: the traffic alternates.
    seen(c, 7000, p(&a));
    assert_eq!(seen(c, 8000, p(&a))[0], "alternate");
}

#[test]
fn missing_answers_are_no_route_change() {
    let (_d, db) = db();
    let c = db.connection();
    follow(c);
    let a = ["10.0.0.1", "192.0.2.1", "1.1.1.1"];
    seen(c, 0, Ok(path("1.1.1.1", &a, true)));
    // Nothing answered, or the measurement failed: said, but no route.
    assert_eq!(
        seen(c, 1000, Ok(path("1.1.1.1", &["", ""], false))).len(),
        1
    );
    assert_eq!(seen(c, 2000, Err("no report".into())).len(), 1);
    let w = routes::list(c).unwrap().remove(0);
    assert_eq!(w.last_error.as_deref(), Some("no report"));
    // The destination stopped answering: the path itself is the same.
    let short = ["10.0.0.1", "192.0.2.1", "", ""];
    seen(c, 3000, Ok(path("1.1.1.1", &short, false)));
    let n = seen(c, 4000, Ok(path("1.1.1.1", &short, false)));
    assert_eq!(n, ["first"]);
    // The name has another address.
    let n = seen(c, 5000, Ok(path("1.0.0.1", &a, true)));
    assert_eq!(n, ["address", "first"]);
}

#[test]
fn followed_routes_are_measured_one_at_a_time_where_they_belong() {
    let (_d, db) = db();
    let c = db.connection();
    follow(c);
    let w = serde_json::json!({"target": "example.org", "source": 2});
    routes::add(c, &serde_json::from_value(w).unwrap(), at(1)).unwrap();
    let (run, agent, t) = routes::due(c, at(10)).unwrap().unwrap();
    assert_eq!((agent, t.target.as_str()), (None, "example.com"));
    let (other, agent, _) = routes::due(c, at(20)).unwrap().unwrap();
    assert_eq!(agent, Some(2));
    assert!(routes::due(c, at(30)).unwrap().is_none(), "not due again");
    assert!(get(c, run, at(30)).unwrap().is_none(), "no operator's test");
    let r = TaskResult {
        id: other,
        report: Ok(path("1.1.1.1", &["10.0.0.1", "1.1.1.1"], true)),
    };
    assert!(finish(c, Some(2), r, at(40)).unwrap());
    let l = routes::list(c).unwrap();
    assert_eq!((l[0].routes.len(), l[1].routes.len()), (0, 1));
    // A node that is away is asked later; removing a route ends it.
    c.execute("UPDATE agents SET last_seen_ms = 1", []).unwrap();
    routes::soon(c, 2, at(50)).unwrap();
    assert!(routes::due(c, at(60)).unwrap().is_none());
    assert!(routes::list(c).unwrap()[1].last_error.is_some());
    assert!(routes::remove(c, 2).unwrap());
    let left: i64 = c
        .query_row("SELECT COUNT(*) FROM routes", [], |r| r.get(0))
        .unwrap();
    assert_eq!(left, 0);
}
