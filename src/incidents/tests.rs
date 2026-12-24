use super::messages::{Lang, Style, render};
use super::rules::{Profile, evaluate, run_verdict};
use super::*;
use crate::storage::{Db, OpenMode};

fn env(now: i64) -> super::rules::Env<'static> {
    super::rules::Env {
        observer: "obs",
        now,
        interval_s: 10,
        cert: None,
        running_s: 100_000,
    }
}

fn db() -> (tempfile::TempDir, Db) {
    let d = tempfile::tempdir().unwrap();
    let db = Db::open(&d.path().join("ivm.db"), OpenMode::ReadWriteMigrate).unwrap();
    (d, db)
}

/// Write CPU samples every 10 s from `from` to `to` (exclusive) at `v`
/// (None = no sample written: a gap).
fn cpu(c: &Connection, from: i64, to: i64, v: Option<f64>) {
    c.execute("INSERT OR IGNORE INTO series(kind, subject, unit, source) VALUES ('host.cpu.util', 'cpu', '%', 't')", []).unwrap();
    let sid: i64 = c
        .query_row(
            "SELECT id FROM series WHERE kind = 'host.cpu.util'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    let mut t = from;
    while t < to {
        if let Some(v) = v {
            c.execute(
                "INSERT OR REPLACE INTO samples(series_id, ts_ms, value) VALUES (?1, ?2, ?3)",
                params![sid, t, v],
            )
            .unwrap();
        }
        t += 10_000;
    }
}

fn step(db: &mut Db, now: i64) -> Applied {
    let sig = evaluate(db.connection(), &env(now), &Profile::default()).unwrap();
    let cpu: Vec<_> = sig.into_iter().filter(|s| s.rule == "host_cpu").collect();
    apply(db.connection_mut(), "Observer A", &cpu, UnixMillis(now)).unwrap()
}

#[test]
fn spike_quiet_sustained_opens_once_missing_keeps_open_recovers_once() {
    let (_d, mut db) = db();
    let t0 = 1_000_000_000_000i64;
    // 5 minutes normal, then a 20 s spike: quiet.
    cpu(db.connection(), t0, t0 + 300_000, Some(40.0));
    cpu(db.connection(), t0 + 300_000, t0 + 320_000, Some(99.0));
    cpu(db.connection(), t0 + 320_000, t0 + 400_000, Some(40.0));
    assert_eq!(step(&mut db, t0 + 400_000), Applied::default());
    // Sustained 6 minutes at 95%: opens once, stays open on later checks.
    cpu(db.connection(), t0 + 400_000, t0 + 760_000, Some(95.0));
    let a = step(&mut db, t0 + 760_000);
    assert_eq!(a.opened.len(), 1);
    assert_eq!(
        step(&mut db, t0 + 770_000),
        Applied::default(),
        "no second opening"
    );
    // Samples stop for 10 minutes: unknown, still open, no recovery.
    assert_eq!(step(&mut db, t0 + 1_360_000), Applied::default());
    assert_eq!(list(db.connection(), true, 10).unwrap().len(), 1);
    // 80% is between thresholds (above 75% recovery): still open.
    cpu(db.connection(), t0 + 1_360_000, t0 + 1_600_000, Some(80.0));
    assert_eq!(step(&mut db, t0 + 1_600_000), Applied::default());
    // Below 75% for 3 minutes: recovers once.
    cpu(db.connection(), t0 + 1_600_000, t0 + 1_800_000, Some(30.0));
    let a = step(&mut db, t0 + 1_800_000);
    assert_eq!(a.resolved.len(), 1);
    assert_eq!(step(&mut db, t0 + 1_810_000), Applied::default());
    let ob = outbox(db.connection(), 10).unwrap();
    let kinds: Vec<_> = ob.iter().rev().map(|o| o.kind.as_str()).collect();
    assert_eq!(kinds, ["open", "recover"]);
    let inc = &list(db.connection(), false, 10).unwrap()[0];
    assert_eq!(inc.state, "resolved");
    assert!(inc.recover_evidence.as_ref().unwrap().coverage_pct.unwrap() >= 80.0);
}

#[test]
fn consecutive_runs_and_missed_slots() {
    assert_eq!(run_verdict(&[Some(false); 3], 3, 2), Some(false));
    assert_eq!(
        run_verdict(&[Some(false), None, Some(false), Some(false)], 3, 2),
        None,
        "missed slot breaks the run"
    );
    assert_eq!(
        run_verdict(&[Some(true), Some(true), Some(false)], 3, 2),
        Some(true)
    );
    assert_eq!(run_verdict(&[Some(true), None], 3, 2), None);
}

#[test]
fn outbox_order_silence_overflow_and_expiry() {
    let (_d, mut db) = db();
    let e = Evidence {
        value: Some(1.0),
        unit: "%".into(),
        threshold: ">= 1".into(),
        window_s: 60,
        observations: 3,
        coverage_pct: Some(100.0),
        detail: String::new(),
        next_check: String::new(),
    };
    let sig = |v: Verdict| Signal {
        key: "k".into(),
        rule: "host_cpu",
        resource: "CPU".into(),
        severity: "warning",
        verdict: v,
        source: None,
        parent: None,
        explanation: None,
    };
    let a = apply(
        db.connection_mut(),
        "o",
        &[sig(Verdict::Bad(e.clone()))],
        UnixMillis(1000),
    )
    .unwrap();
    let id = a.opened[0];
    assert!(silence(db.connection(), id, 50_000).unwrap());
    apply(
        db.connection_mut(),
        "o",
        &[sig(Verdict::Good(e.clone()))],
        UnixMillis(2000),
    )
    .unwrap();
    // Silenced: nothing due before the silence ends, and then in order.
    assert!(due(db.connection(), 10_000, 10).unwrap().is_empty());
    let d = due(db.connection(), 60_000, 10).unwrap();
    assert_eq!(d.len(), 1, "the recovery waits for the opening");
    assert_eq!(d[0].kind, "open");
    mark(db.connection(), d[0].id, "delivered", None, None, 60_000).unwrap();
    assert_eq!(due(db.connection(), 60_000, 10).unwrap()[0].kind, "recover");
    // Duplicate event ids are ignored.
    let p = Payload {
        kind: "test".into(),
        incident: None,
        rule: String::new(),
        resource: String::new(),
        severity: "info".into(),
        observer: "o".into(),
        at_ms: 1,
        opened_ms: None,
        evidence: None,
        number: None,
        text: None,
        source: None,
        explanation: None,
    };
    assert!(enqueue(db.connection(), "dup", None, &p, 0).unwrap());
    assert!(!enqueue(db.connection(), "dup", None, &p, 0).unwrap());
    // Overflow drops the oldest non-incident entry.
    for i in 0..OUTBOX_MAX_PENDING + 2 {
        enqueue(db.connection(), &format!("m{i}"), None, &p, 0).unwrap();
    }
    let pending: i64 = db
        .connection()
        .query_row(
            "SELECT COUNT(*) FROM outbox WHERE state = 'pending'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert!(pending <= OUTBOX_MAX_PENDING);
    let dropped: i64 = db
        .connection()
        .query_row(
            "SELECT COUNT(*) FROM outbox WHERE state = 'dropped'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert!(dropped >= 2);
    let still: i64 = db
        .connection()
        .query_row(
            "SELECT COUNT(*) FROM outbox WHERE kind = 'recover' AND state = 'pending'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(still, 1, "incident notifications are kept over milestones");
    // Stale entries expire instead of being sent a day late.
    assert!(expire(db.connection(), 2 + STALE_MS + 1).unwrap() > 0);
}

#[test]
fn milestones_need_coverage_and_fresh_data() {
    let (_d, mut db) = db();
    let t0 = 1_000_000_000_000i64;
    // First call starts the run.
    assert_eq!(
        milestones(db.connection(), "o", 10, UnixMillis(t0)).unwrap(),
        None
    );
    // One hour with a 20-minute gap: coverage ~67%, no milestone.
    cpu(db.connection(), t0, t0 + 2_400_000, Some(20.0));
    cpu(
        db.connection(),
        t0 + 3_600_000 - 10_000,
        t0 + 3_600_000,
        Some(20.0),
    );
    assert_eq!(
        milestones(db.connection(), "o", 10, UnixMillis(t0 + 3_600_000)).unwrap(),
        None
    );
    // Fill the gap: 1 hour milestone, sent once.
    cpu(db.connection(), t0 + 2_400_000, t0 + 3_600_000, Some(20.0));
    assert_eq!(
        milestones(db.connection(), "o", 10, UnixMillis(t0 + 3_600_000)).unwrap(),
        Some(3600)
    );
    assert_eq!(
        milestones(db.connection(), "o", 10, UnixMillis(t0 + 3_610_000)).unwrap(),
        None
    );
    // An open incident resets the run.
    let e = Evidence {
        value: None,
        unit: String::new(),
        threshold: String::new(),
        window_s: 0,
        observations: 0,
        coverage_pct: None,
        detail: String::new(),
        next_check: String::new(),
    };
    apply(
        db.connection_mut(),
        "o",
        &[Signal {
            key: "x".into(),
            rule: "host_cpu",
            resource: "CPU".into(),
            severity: "warning",
            verdict: Verdict::Bad(e),
            source: None,
            parent: None,
            explanation: None,
        }],
        UnixMillis(t0 + 3_700_000),
    )
    .unwrap();
    assert_eq!(
        milestones(db.connection(), "o", 10, UnixMillis(t0 + 3_800_000)).unwrap(),
        None
    );
    let run: HealthyRun = crate::settings::get(db.connection(), SETTING_RUN)
        .unwrap()
        .unwrap();
    assert_eq!(run, HealthyRun::default());
}

#[test]
fn messages_facts_languages_and_humor_rules() {
    let e = Evidence {
        value: Some(96.5),
        unit: "%".into(),
        threshold: ">= 90".into(),
        window_s: 300,
        observations: 30,
        coverage_pct: Some(100.0),
        detail: String::new(),
        next_check: "Inspect busy processes.".into(),
    };
    let p = Payload {
        kind: "open".into(),
        incident: Some("INC-42".into()),
        rule: "host_cpu".into(),
        resource: "CPU".into(),
        severity: "warning".into(),
        observer: "Observer A".into(),
        at_ms: 1_700_000_000_000,
        opened_ms: Some(1_700_000_000_000),
        evidence: Some(e),
        number: None,
        text: None,
        source: None,
        explanation: None,
    };
    let en = render(
        &p,
        &Style {
            lang: Lang::En,
            humor: true,
            tz_min: 0,
        },
        true,
    );
    assert!(
        en.starts_with("🔥 CPU under sustained load")
            && en.contains("CPU usage: 96.5%")
            && en.contains("INC-42")
            && en.contains("Action: Check which processes")
    );
    assert!(
        !en.chars().any(|c| ('\u{0600}'..='\u{06ff}').contains(&c)),
        "humor is Persian-only and English stays English"
    );
    let fa = render(
        &p,
        &Style {
            lang: Lang::Fa,
            humor: false,
            tz_min: 0,
        },
        true,
    );
    assert!(
        fa.contains("پردازنده") && fa.contains("96.5") && !fa.contains("افرانت"),
        "no joke without Humor Mode"
    );
    let fun = render(
        &p,
        &Style {
            lang: Lang::Fa,
            humor: true,
            tz_min: 0,
        },
        true,
    );
    assert!(
        fun.contains("۴۰۰ گیگی افرانت") && fun.contains("شوخی است"),
        "combined joke with both sustained"
    );
    assert!(fun.contains("96.5"), "the joke never replaces measurements");
    let single = render(
        &p,
        &Style {
            lang: Lang::Fa,
            humor: true,
            tz_min: 0,
        },
        false,
    );
    assert!(
        !single.contains("افرانت"),
        "only one resource high: no combined joke"
    );
    let mut disk = p.clone();
    disk.rule = "host_disk".into();
    assert!(
        !render(
            &disk,
            &Style {
                lang: Lang::Fa,
                humor: true,
                tz_min: 0,
            },
            true
        )
        .contains("افرانت")
    );
    let rec = Payload {
        kind: "recover".into(),
        at_ms: p.at_ms + 12 * 60_000,
        ..p.clone()
    };
    assert!(
        render(
            &rec,
            &Style {
                lang: Lang::En,
                humor: false,
                tz_min: 0,
            },
            false
        )
        .contains("Problem lasted: 12 min")
    );
    assert_eq!(messages::sanitize("<b>evil</b>`x`"), "bevil/bx");
}

#[test]
fn target_failures_open_and_stale_results_do_not_recover() {
    let (_d, mut db) = db();
    let t = crate::targets::NewTarget {
        name: "Closed port".into(),
        group: crate::targets::Group::Custom,
        protocol: crate::probes::Protocol::Tcp,
        host: "127.0.0.1".into(),
        port: Some(9),
        path: None,
        expect: None,
        families: crate::targets::Families::V4,
        interval_s: 10,
        timeout_ms: 2000,
        approved: true,
        agent_id: None,
    };
    let id = crate::targets::add(db.connection_mut(), &t, UnixMillis(0)).unwrap();
    let put = |c: &Connection, slot: i64, outcome: &str| {
        c.execute(
            "INSERT INTO check_results(target_id, family, slot_start_ms, ts_ms, outcome, stage) VALUES (?1, 'v4', ?2, ?2, ?3, 'connect')",
            params![id, slot, outcome],
        )
        .unwrap();
    };
    let t0 = 1_000_000_000_000i64;
    for i in 0..3 {
        put(db.connection(), t0 + i * 10_000, "failed");
    }
    let run = |db: &mut Db, now: i64| {
        let sig: Vec<_> = evaluate(db.connection(), &env(now), &Profile::default())
            .unwrap()
            .into_iter()
            .filter(|s| s.rule == "check_failure")
            .collect();
        apply(db.connection_mut(), "o", &sig, UnixMillis(now)).unwrap()
    };
    // 8 s after the latest slot started (more than half an interval).
    assert_eq!(run(&mut db, t0 + 28_000).opened.len(), 1);
    // Collection stops: stale, the incident stays open.
    assert!(run(&mut db, t0 + 600_000).resolved.is_empty());
    // Two fresh successes recover it.
    put(db.connection(), t0 + 600_000, "ok");
    put(db.connection(), t0 + 610_000, "ok");
    assert_eq!(run(&mut db, t0 + 615_000).resolved.len(), 1);
}

#[test]
fn maintenance_quiets_new_incidents_and_digest_runs_once_a_day() {
    let (_d, mut db) = db();
    let e = Evidence {
        value: None,
        unit: String::new(),
        threshold: String::new(),
        window_s: 0,
        observations: 0,
        coverage_pct: None,
        detail: String::new(),
        next_check: String::new(),
    };
    let sig = |k: &str, v: Verdict| Signal {
        key: k.into(),
        rule: "host_cpu",
        resource: "CPU".into(),
        severity: "warning",
        verdict: v,
        source: None,
        parent: None,
        explanation: None,
    };
    apply(
        db.connection_mut(),
        "o",
        &[sig("a", Verdict::Bad(e.clone()))],
        UnixMillis(1_000),
    )
    .unwrap();
    assert!(add_window(db.connection(), 5_000, 50_000, "kernel upgrade", 4_000).is_ok());
    assert!(add_window(db.connection(), 10, 5, "x", 0).is_err());
    assert!(add_window(db.connection(), 0, 8 * 86_400_000, "x", 0).is_err());
    let a = apply(
        db.connection_mut(),
        "o",
        &[
            sig("b", Verdict::Bad(e.clone())),
            sig("a", Verdict::Good(e.clone())),
        ],
        UnixMillis(10_000),
    )
    .unwrap();
    assert!(
        a.opened.is_empty(),
        "no new incidents during planned maintenance"
    );
    assert_eq!(a.resolved.len(), 1, "recovery is still recorded");
    let ob = outbox(db.connection(), 10).unwrap();
    let rec = ob.iter().find(|o| o.kind == "recover").unwrap();
    assert_eq!(
        (rec.state.as_str(), rec.last_error.as_deref()),
        ("expired", Some("planned maintenance"))
    );
    assert_eq!(
        apply(
            db.connection_mut(),
            "o",
            &[sig("b", Verdict::Bad(e))],
            UnixMillis(60_000)
        )
        .unwrap()
        .opened
        .len(),
        1
    );
    let day = 20_000 * 86_400_000i64;
    assert!(!digest(db.connection(), "o", 10, 5, UnixMillis(day + 3_600_000)).unwrap());
    assert!(digest(db.connection(), "o", 10, 5, UnixMillis(day + 6 * 3_600_000)).unwrap());
    assert!(!digest(db.connection(), "o", 10, 5, UnixMillis(day + 7 * 3_600_000)).unwrap());
    let d = outbox(db.connection(), 1).unwrap().remove(0);
    let p: Payload = serde_json::from_str(&d.payload).unwrap();
    let txt = render(
        &p,
        &Style {
            lang: Lang::En,
            humor: false,
            tz_min: 0,
        },
        false,
    );
    assert!(
        txt.starts_with("📈 Daily summary") && txt.contains("Open now"),
        "{txt}"
    );
}

// --------------------------------------------------------- 1.0.7 rules

const MIN: i64 = 60_000;
const T1: i64 = 1_700_000_000_000;

fn node(db: &Db, id: i64, name: &str, seen: i64) {
    db.connection()
        .execute(
            "INSERT INTO agents(id, name, token_hash, version, created_ms, last_seen_ms) VALUES (?1, ?2, ?3, '1.0.7', 1, ?4)",
            params![id, name, vec![id as u8], seen],
        )
        .unwrap();
}

fn monitor(db: &mut Db, name: &str, host: &str, agent: Option<i64>) -> i64 {
    let t: crate::targets::NewTarget = serde_json::from_value(serde_json::json!({
        "name": name, "group": "custom", "protocol": "icmp", "host": host, "families": "v4",
        "interval_s": 60, "timeout_ms": 5000, "approved": true, "agent_id": agent
    }))
    .unwrap();
    crate::targets::add(db.connection_mut(), &t, UnixMillis(0)).unwrap()
}

fn result(db: &Db, id: i64, at: i64, got: i64, ms: f64) {
    let ok = got > 0;
    db.connection()
        .execute(
            "INSERT OR REPLACE INTO check_results(target_id, family, slot_start_ms, ts_ms, outcome, stage, reason, rtt_avg_ms, jitter_ms, sent, received)
             VALUES (?1, 'v4', ?2, ?2, ?3, 'icmp', ?4, ?5, 1.0, 10, ?6)",
            params![id, at, if ok { "ok" } else { "failed" }, (!ok).then_some("no_replies"), ok.then_some(ms), got],
        )
        .unwrap();
}

fn round(db: &mut Db, now: i64, p: &Profile) -> Applied {
    let sig = evaluate(db.connection(), &env(now), p).unwrap();
    apply(db.connection_mut(), "Mother", &sig, UnixMillis(now)).unwrap()
}

fn open_rules(db: &Db) -> Vec<(String, Option<String>)> {
    let mut v: Vec<_> = list(db.connection(), true, 50)
        .unwrap()
        .into_iter()
        .map(|i| (i.rule, i.source))
        .collect();
    v.sort();
    v
}

fn queue(db: &Db) -> Vec<(String, String, String)> {
    let mut v = outbox(db.connection(), 50).unwrap();
    v.reverse();
    v.into_iter()
        .map(|o| {
            let p: Payload = serde_json::from_str(&o.payload).unwrap();
            (o.kind, p.rule, o.state)
        })
        .collect()
}

#[test]
fn alerts_name_the_source_and_deleted_monitors_end_theirs() {
    let (_d, mut db) = db();
    node(&db, 1, "Edge A", T1);
    node(&db, 2, "Edge B", T1);
    let a = monitor(&mut db, "Resolver", "192.0.2.1", Some(1));
    let b = monitor(&mut db, "Resolver", "192.0.2.1", Some(2));
    for i in 0..3 {
        for id in [a, b] {
            result(&db, id, T1 + i * MIN, 0, 0.0);
        }
    }
    let now = T1 + 2 * MIN + 5000;
    db.connection()
        .execute("UPDATE agents SET last_seen_ms = ?1", [now])
        .unwrap();
    let p = Profile::default();
    assert_eq!(round(&mut db, now, &p).opened.len(), 2);
    let texts: Vec<String> = outbox(db.connection(), 10)
        .unwrap()
        .iter()
        .map(|o| {
            render(
                &serde_json::from_str(&o.payload).unwrap(),
                &Style::default(),
                false,
            )
        })
        .collect();
    assert_ne!(texts[0], texts[1]);
    assert!(
        texts.iter().any(|t| t.contains("Node: Edge A")),
        "{texts:?}"
    );
    assert!(
        texts
            .iter()
            .all(|t| t.contains("Probable cause:") && t.contains("Action:")),
        "{texts:?}"
    );
    assert!(
        texts.iter().all(|t| !t.contains("192.0.2.1")),
        "no addresses in messages"
    );

    // Deleting one monitor ends its incident, and only its own.
    db.connection()
        .execute(
            "UPDATE outbox SET state = 'delivered', delivered_ms = 1",
            [],
        )
        .unwrap();
    db.connection()
        .execute("DELETE FROM targets WHERE id = ?1", [a])
        .unwrap();
    let r = round(&mut db, now + 1000, &p);
    assert_eq!((r.ended.len(), r.resolved.len()), (1, 0));
    assert_eq!(
        open_rules(&db),
        [("check_failure".to_string(), Some("Edge B".to_string()))]
    );
    let last = &outbox(db.connection(), 1).unwrap()[0];
    let text = render(
        &serde_json::from_str(&last.payload).unwrap(),
        &Style::default(),
        false,
    );
    assert!(
        text.contains("the monitor was deleted") && text.contains("not a recovery"),
        "{text}"
    );
    // So does pausing.
    db.connection()
        .execute("UPDATE targets SET enabled = 0", [])
        .unwrap();
    assert_eq!(round(&mut db, now + 2000, &p).ended.len(), 1);
    assert!(open_rules(&db).is_empty());
}

#[test]
fn an_offline_node_alerts_once_and_does_not_fail_its_destinations() {
    let (_d, mut db) = db();
    node(&db, 1, "Edge A", T1);
    let id = monitor(&mut db, "X", "192.0.2.1", Some(1));
    for i in 0..5 {
        result(&db, id, T1 - i * MIN, 10, 20.0);
    }
    let p = Profile::default();
    round(&mut db, T1 + 100_000, &p);
    assert!(open_rules(&db).is_empty());
    let r = round(&mut db, T1 + 200_000, &p);
    assert_eq!(r.opened.len(), 1);
    round(&mut db, T1 + 3_600_000, &p);
    assert_eq!(
        open_rules(&db),
        [("agent_offline".to_string(), Some("Edge A".to_string()))]
    );
    // The Mother was down itself: nothing is known about the node yet.
    let (_d2, mut other) = self::db();
    node(&other, 1, "Edge A", T1);
    let e = super::rules::Env {
        running_s: 20,
        ..env(T1 + 3_600_000)
    };
    let sig = evaluate(other.connection(), &e, &p).unwrap();
    assert!(
        apply(other.connection_mut(), "M", &sig, UnixMillis(T1))
            .unwrap()
            .opened
            .is_empty()
    );
    // It reports again.
    db.connection()
        .execute("UPDATE agents SET last_seen_ms = ?1", [T1 + 3_650_000])
        .unwrap();
    assert_eq!(round(&mut db, T1 + 3_660_000, &p).resolved.len(), 1);
    let o = outbox(db.connection(), 1).unwrap();
    let text = render(
        &serde_json::from_str(&o[0].payload).unwrap(),
        &Style::default(),
        false,
    );
    assert!(
        text.contains("back online") && text.contains("Edge A"),
        "{text}"
    );
}

#[test]
fn node_resources_alert_like_those_of_this_server() {
    let (_d, mut db) = db();
    let now = T1 + 40 * MIN;
    node(&db, 1, "Edge A", now);
    node(&db, 2, "Edge B", now);
    for i in 0..80 {
        let at = T1 + i * 30_000;
        for (a, cpu) in [(1, 97.0), (2, 60.0)] {
            db.connection()
                .execute(
                    "INSERT INTO agent_samples(agent_id, ts_ms, cpu_pct, mem_pct, disk_pct, uptime_s, extra) VALUES (?1, ?2, ?3, 95.0, 50.0, 100000, ?4)",
                    params![a, at, cpu, if a == 1 { "{\"net_util_pct\":96.0,\"net_speed_mbps\":1000}" } else { "{}" }],
                )
                .unwrap();
        }
    }
    let p = Profile::default();
    round(&mut db, now, &p);
    let s = |r: &str, n: &str| (r.to_string(), Some(n.to_string()));
    assert_eq!(
        open_rules(&db),
        [
            s("host_bandwidth", "Edge A"),
            s("host_cpu", "Edge A"),
            s("host_memory", "Edge A"),
            s("host_memory", "Edge B"),
        ],
        "missing values open nothing"
    );
    // The operator knows better how fast the link is: the alert about the
    // reported speed ends, and nothing is measured as traffic yet.
    crate::capacity::enter(db.connection(), Some(1), Some(1000.0)).unwrap();
    for i in 80..95 {
        db.connection().execute("INSERT INTO agent_samples(agent_id, ts_ms, rx_bps, tx_bps) VALUES (1, ?1, 5e6, 1e6)", [T1 + i * 30_000]).unwrap();
    }
    round(&mut db, T1 + 95 * 30_000, &p);
    assert!(!open_rules(&db).contains(&s("host_bandwidth", "Edge A")));
}

#[test]
fn heavy_loss_and_slower_answers_open_at_the_default_interval() {
    let (_d, mut db) = db();
    let lossy = monitor(&mut db, "Lossy", "192.0.2.1", None);
    let slow = monitor(&mut db, "Slow", "192.0.2.2", None);
    let fine = monitor(&mut db, "Fine", "192.0.2.3", None);
    for i in 0..200 {
        let at = T1 + i * MIN;
        let bad = i >= 180;
        result(&db, lossy, at, if bad { 6 } else { 10 }, 20.0);
        result(&db, slow, at, 10, if bad { 180.0 } else { 40.0 });
        result(&db, fine, at, 10, 40.0 + (i % 7) as f64);
    }
    let p = Profile::default();
    round(&mut db, T1 + 199 * MIN + 5000, &p);
    let open = list(db.connection(), true, 10).unwrap();
    let mut names: Vec<_> = open
        .iter()
        .map(|i| (i.rule.as_str(), i.resource.as_str()))
        .collect();
    names.sort_unstable();
    assert_eq!(
        names,
        [("latency", "Slow (IPv4)"), ("packet_loss", "Lossy (IPv4)")]
    );
    let e = open.iter().find(|i| i.rule == "latency").unwrap();
    assert_eq!(e.open_evidence.value, Some(180.0));
    assert!(e.open_evidence.detail.contains("usually 40 ms"));
    assert!(!e.explanation.as_ref().unwrap().steps.is_empty());
    for i in 200..215 {
        let at = T1 + i * MIN;
        result(&db, lossy, at, 10, 20.0);
        result(&db, slow, at, 10, 41.0);
        result(&db, fine, at, 10, 41.0);
    }
    assert_eq!(round(&mut db, T1 + 214 * MIN + 5000, &p).resolved.len(), 2);
}

#[test]
fn loss_and_delay_of_one_monitor_are_one_incident() {
    let (_d, mut db) = db();
    let id = monitor(&mut db, "Bad path", "192.0.2.1", None);
    let p = Profile::default();
    let mut at = T1;
    let mut add = |db: &Db, n: i64, got: i64, ms: f64| {
        for _ in 0..n {
            result(db, id, at, got, ms);
            at += MIN;
        }
        at - MIN + 5000
    };
    add(&db, 180, 10, 40.0);
    let now = add(&db, 20, 6, 180.0);
    round(&mut db, now, &p);
    round(&mut db, now + 30_000, &p);
    let rules = |db: &Db| -> Vec<String> { open_rules(db).into_iter().map(|r| r.0).collect() };
    assert_eq!(rules(&db), ["packet_loss"]);
    // The loss ends, the delay stays: now that is told.
    let now = add(&db, 15, 10, 180.0);
    round(&mut db, now, &p);
    round(&mut db, now + 30_000, &p);
    assert_eq!(rules(&db), ["latency"]);
}

#[test]
fn an_outage_beginning_inside_a_check_is_no_separate_loss() {
    let (_d, mut db) = db();
    let id = monitor(&mut db, "Dead", "192.0.2.1", None);
    let p = Profile::default();
    for i in 0..12 {
        let at = T1 + i * MIN;
        let got = match i {
            0..=3 => 10,
            4 => 2,
            _ => 0,
        };
        result(&db, id, at, got, 20.0);
        if i > 4 {
            round(&mut db, at + 5000, &p);
        }
    }
    let rules: Vec<_> = open_rules(&db).into_iter().map(|r| r.0).collect();
    assert_eq!(rules, ["check_failure"]);
}

#[test]
fn a_shared_cause_is_told_once_and_a_remaining_problem_is_told_after_it() {
    let (_d, mut db) = db();
    let ids: Vec<i64> = (1..=4)
        .map(|i| monitor(&mut db, &format!("D{i}"), &format!("192.0.2.{i}"), None))
        .collect();
    let set = |db: &Db, from: i64, to: i64, got: &[i64]| {
        for i in from..to {
            for (id, g) in ids.iter().zip(got) {
                result(db, *id, T1 + i * MIN, *g, 20.0);
            }
        }
    };
    set(&db, 0, 3, &[0, 0, 0, 0]);
    let p = Profile::default();
    round(&mut db, T1 + 2 * MIN + 5000, &p);
    assert_eq!(
        list(db.connection(), true, 10).unwrap().len(),
        5,
        "all are listed"
    );
    let sent = |db: &Db| {
        queue(db)
            .into_iter()
            .filter(|q| q.2 == "pending")
            .map(|q| (q.0, q.1))
            .collect::<Vec<_>>()
    };
    let s = |k: &str, r: &str| (k.to_string(), r.to_string());
    assert_eq!(sent(&db), [s("open", "source_network")]);
    // The connection returns, one destination stays down.
    set(&db, 3, 6, &[10, 10, 10, 0]);
    round(&mut db, T1 + 5 * MIN + 5000, &p);
    round(&mut db, T1 + 5 * MIN + 35_000, &p);
    assert_eq!(
        sent(&db),
        [
            s("open", "source_network"),
            s("recover", "source_network"),
            s("open", "check_failure")
        ]
    );
    assert_eq!(open_rules(&db).len(), 1);
}

#[test]
fn an_outage_is_one_message_although_checks_run_at_different_moments() {
    let (_d, mut db) = db();
    let ids: Vec<i64> = (1..=5)
        .map(|i| monitor(&mut db, &format!("D{i}"), &format!("192.0.2.{i}"), None))
        .collect();
    let p = Profile::default();
    let sent = |db: &Db| {
        queue(db)
            .into_iter()
            .filter(|q| q.2 == "pending")
            .map(|q| (q.0, q.1))
            .collect::<Vec<_>>()
    };
    for i in 0..5 {
        for (n, id) in ids.iter().enumerate() {
            // Everything fails from minute 2 on, one monitor after another.
            let at = T1 + i * MIN + n as i64 * 5_000;
            result(&db, *id, at, if i < 2 { 10 } else { 0 }, 20.0);
            round(&mut db, at + 1_000, &p);
        }
    }
    assert_eq!(
        sent(&db),
        [("open".to_string(), "source_network".to_string())]
    );
    assert_eq!(list(db.connection(), true, 10).unwrap().len(), 6);
    // One failing destination alone never looks like the source.
    let (_d, mut db) = self::db();
    let a = monitor(&mut db, "A", "192.0.2.1", None);
    let b = monitor(&mut db, "B", "192.0.2.2", None);
    let c = monitor(&mut db, "C", "192.0.2.3", None);
    for i in 0..5 {
        result(&db, a, T1 + i * MIN, 0, 20.0);
        result(&db, b, T1 + i * MIN, 10, 20.0);
        result(&db, c, T1 + i * MIN, if i == 4 { 0 } else { 10 }, 20.0);
        round(&mut db, T1 + i * MIN + 1_000, &p);
    }
    assert_eq!(
        sent(&db),
        [("open".to_string(), "check_failure".to_string())]
    );
}

#[test]
fn a_flapping_monitor_does_not_flood() {
    let (_d, mut db) = db();
    let sig = |v| {
        vec![Signal {
            key: "k".into(),
            rule: "check_failure",
            resource: "R".into(),
            severity: "critical",
            verdict: v,
            source: None,
            parent: None,
            explanation: None,
        }]
    };
    let e = || ev("");
    for i in 0..5 {
        let t = T1 + i * 4 * MIN;
        apply(
            db.connection_mut(),
            "o",
            &sig(Verdict::Bad(e())),
            UnixMillis(t),
        )
        .unwrap();
        apply(
            db.connection_mut(),
            "o",
            &sig(Verdict::Good(e())),
            UnixMillis(t + MIN),
        )
        .unwrap();
    }
    let q = queue(&db);
    assert_eq!(q.iter().filter(|q| q.2 == "pending").count(), 6, "{q:?}");
    assert_eq!(
        list(db.connection(), false, 10).unwrap().len(),
        5,
        "all are recorded"
    );
}

#[test]
fn new_rules_have_wording_in_both_languages() {
    for id in super::resources::RULES.iter().map(|r| r.id).chain([
        "agent_offline",
        "agent_degraded",
        "outage_risk",
        "gateway",
        "host_traffic",
        "source_network",
        "check_failure",
        "packet_loss",
        "latency",
        "jitter",
        "panel_read",
        "node_down",
        "nodes_multi",
        "node_traffic",
        "router_link",
        "subscription_refresh",
        "config_failure",
        "config_server",
        "certificate",
        "notification_queue",
    ]) {
        for (lang, other) in [(Lang::En, "Issue"), (Lang::Fa, "مشکل")] {
            let p = Payload {
                kind: "open".into(),
                incident: Some("INC-1".into()),
                rule: id.into(),
                resource: "CPU".into(),
                severity: "warning".into(),
                observer: "Mother".into(),
                at_ms: T1,
                opened_ms: Some(T1),
                evidence: Some(ev("")),
                number: None,
                text: None,
                source: Some("Edge A".into()),
                explanation: None,
            };
            let t = render(
                &p,
                &Style {
                    lang,
                    ..Default::default()
                },
                false,
            );
            assert!(!t.lines().next().unwrap().ends_with(other), "{id}: {t}");
        }
    }
}

// ------------------------------------------------- VPN configurations, nodes

/// One feed with configurations `(id, server)`.
fn feed(c: &Connection, configs: &[(&str, &str)]) {
    c.execute_batch(
        "INSERT INTO subscriptions(id, name, secret_id, host_hint, interval_s, test_interval_s, created_ms) VALUES (1, 'Feed', 's', 'h', 3600, 300, 1);",
    )
    .unwrap();
    for (id, server) in configs {
        c.execute(
            "INSERT INTO sub_configs(id, sub_id, family, transport, secret_id, first_seen_ms, last_seen_ms, name, server_group) VALUES (?1, 1, 'vless', 'tcp', ?1, 1, 1, ?1, ?2)",
            [id, server],
        )
        .unwrap();
    }
}

fn vpn(c: &Connection, id: &str, at: i64, outcome: &str, reason: &str, ms: Option<f64>) {
    c.execute(
        "INSERT INTO config_tests(config_id, ts_ms, outcome, stage, reason, request_ms, cert_unverified, engine) VALUES (?1, ?2, ?3, 3, ?4, ?5, 0, 'x')",
        params![id, at, outcome, reason, ms],
    )
    .unwrap();
}

fn pending(db: &Db) -> Vec<(String, String)> {
    queue(db)
        .into_iter()
        .filter(|q| q.2 == "pending")
        .map(|q| (q.0, q.1))
        .collect()
}

#[test]
fn configurations_of_one_dead_server_are_one_incident() {
    let (_d, mut db) = db();
    feed(
        db.connection(),
        &[("a1", "A"), ("a2", "A"), ("a3", "A"), ("b1", "B")],
    );
    let p = Profile::default();
    for i in 0..5 {
        for (n, id) in ["a1", "a2", "a3", "b1"].iter().enumerate() {
            let at = T1 + i * 5 * MIN + n as i64 * 20_000;
            if *id == "b1" || i == 0 {
                vpn(db.connection(), id, at, "verified", "", Some(100.0));
            } else {
                vpn(
                    db.connection(),
                    id,
                    at,
                    "transport_failed",
                    "TCP connect timed out",
                    None,
                );
            }
            round(&mut db, at + 1000, &p);
        }
    }
    assert_eq!(
        pending(&db),
        [("open".to_string(), "config_server".to_string())]
    );
    let open = list(db.connection(), true, 10).unwrap();
    assert_eq!(open.len(), 4, "each one is still listed");
    let wide = open.iter().find(|i| i.rule == "config_server").unwrap();
    let e = wide.explanation.as_ref().unwrap();
    assert_eq!(e.cause, "vpn_server_shared");
    assert!(open.iter().filter(|i| i.parent_id == Some(wide.id)).count() == 3);
}

#[test]
fn one_failing_user_does_not_blame_the_server() {
    let (_d, mut db) = db();
    feed(db.connection(), &[("a1", "A"), ("a2", "A"), ("a3", "A")]);
    let p = Profile::default();
    for i in 0..4 {
        let at = T1 + i * 5 * MIN;
        vpn(
            db.connection(),
            "a1",
            at,
            "handshake_failed",
            "the tunnel could not be established (worker reply 1)",
            None,
        );
        for id in ["a2", "a3"] {
            vpn(db.connection(), id, at, "verified", "", Some(100.0));
        }
        round(&mut db, at + 1000, &p);
    }
    let open = list(db.connection(), true, 10).unwrap();
    assert_eq!(open.len(), 1);
    let e = open[0].explanation.as_ref().unwrap();
    assert_eq!(
        (open[0].rule.as_str(), e.cause.as_str()),
        ("config_failure", "vpn_auth")
    );
    assert!(
        e.evidence.iter().any(|x| x.starts_with("2 of 2 other")),
        "{e:?}"
    );
    // The subscription itself says that it is over.
    db.connection()
        .execute("UPDATE subscriptions SET expire_ms = ?1", [T1])
        .unwrap();
    round(&mut db, T1 + 15 * MIN + 2000, &p);
    let open = list(db.connection(), true, 10).unwrap();
    assert_eq!(open[0].explanation.as_ref().unwrap().cause, "vpn_expired");
}

#[test]
fn failures_on_all_servers_blame_this_server() {
    let (_d, mut db) = db();
    let ids = ["a", "b", "c"];
    feed(db.connection(), &ids.map(|i| (i, i)));
    let p = Profile::default();
    for i in 0..4 {
        for (n, id) in ids.iter().enumerate() {
            let at = T1 + i * 5 * MIN + n as i64 * 30_000;
            let (o, r) = if i == 0 {
                ("verified", "")
            } else {
                ("transport_failed", "TCP connect timed out")
            };
            vpn(db.connection(), id, at, o, r, None);
            round(&mut db, at + 1000, &p);
        }
    }
    assert_eq!(
        pending(&db),
        [("open".to_string(), "config_server".to_string())]
    );
    let open = list(db.connection(), true, 10).unwrap();
    let wide = open.iter().find(|i| i.rule == "config_server").unwrap();
    assert_eq!(wide.explanation.as_ref().unwrap().cause, "vpn_all_down");
    // An unfinished or impossible test says nothing about a configuration.
    let (_d, mut db) = self::db();
    feed(db.connection(), &ids.map(|i| (i, i)));
    for i in 0..5 {
        for id in ids {
            vpn(
                db.connection(),
                id,
                T1 + i * 5 * MIN,
                "inconclusive",
                "engine",
                None,
            );
        }
        round(&mut db, T1 + i * 5 * MIN + 1000, &p);
    }
    assert!(open_rules(&db).is_empty());
}

#[test]
fn restarts_and_a_wrong_clock_of_a_node_are_told() {
    let (_d, mut db) = db();
    node(&db, 1, "Edge A", T1);
    let p = Profile::default();
    let life = |db: &Db, s: &str, at: i64| {
        db.connection()
            .execute(
                "UPDATE agents SET life = ?1, last_seen_ms = ?2",
                params![s, at],
            )
            .unwrap();
    };
    life(&db, r#"{"clock_off_ms":3000}"#, T1);
    round(&mut db, T1 + 1000, &p);
    assert!(open_rules(&db).is_empty());
    life(
        &db,
        &format!(r#"{{"clock_off_ms":-300000,"crashed_ms":{T1}}}"#),
        T1,
    );
    round(&mut db, T1 + 1000, &p);
    let mut r: Vec<_> = open_rules(&db).into_iter().map(|r| r.0).collect();
    r.sort();
    assert_eq!(r, ["agent_degraded"], "one incident for one node");
    let open = list(db.connection(), true, 10).unwrap();
    let e = &open[0].explanation.as_ref().unwrap().evidence;
    assert!(e.iter().any(|e| e.contains("300 s behind")), "{e:?}");
    assert!(e.iter().any(|e| e.contains("normal stop")), "{e:?}");
    life(
        &db,
        &format!(r#"{{"clock_off_ms":100,"crashed_ms":{T1}}}"#),
        T1 + 16 * MIN,
    );
    round(&mut db, T1 + 16 * MIN, &p);
    assert!(open_rules(&db).is_empty());
}

#[test]
fn missing_reports_degrade_a_node_before_it_is_offline() {
    let (_d, mut db) = db();
    let p = Profile::default();
    let mut at = T1;
    // Every second report of the last minutes is missing.
    for _ in 0..12 {
        at += 60_000;
        db.connection()
            .execute(
                "INSERT INTO agents(id, name, token_hash, created_ms, last_seen_ms) VALUES (1, 'Edge A', x'01', 1, ?1)
                 ON CONFLICT(id) DO UPDATE SET last_seen_ms = ?1",
                [at],
            )
            .unwrap();
        db.connection()
            .execute(
                "INSERT INTO agent_samples(agent_id, ts_ms) VALUES (1, ?1)",
                [at],
            )
            .unwrap();
    }
    round(&mut db, at + 1000, &p);
    assert_eq!(open_rules(&db)[0].0, "agent_degraded");
    for _ in 0..32 {
        at += 30_000;
        db.connection()
            .execute(
                "INSERT INTO agent_samples(agent_id, ts_ms) VALUES (1, ?1)",
                [at],
            )
            .unwrap();
    }
    db.connection()
        .execute("UPDATE agents SET last_seen_ms = ?1", [at])
        .unwrap();
    round(&mut db, at + 1000, &p);
    assert!(open_rules(&db).is_empty());
}

#[test]
fn a_possible_outage_is_not_a_confirmed_one() {
    let (_d, mut db) = db();
    let id = monitor(&mut db, "Shaky", "192.0.2.1", None);
    let p = Profile::default();
    let mut at = T1;
    let mut check = |db: &mut Db, ok: bool| {
        at += MIN;
        result(db, id, at, if ok { 10 } else { 0 }, 20.0);
        round(db, at + 1000, &p);
        open_rules(db).into_iter().map(|r| r.0).collect::<Vec<_>>()
    };
    for _ in 0..8 {
        assert!(check(&mut db, true).is_empty());
    }
    // Two failures say nothing yet.
    check(&mut db, false);
    assert!(check(&mut db, false).is_empty());
    check(&mut db, true);
    assert_eq!(check(&mut db, false), ["outage_risk"]);
    let w = super::warnings(db.connection()).unwrap();
    assert_eq!(w.get(&id), Some(&"risk"));
    let i = &list(db.connection(), true, 10).unwrap()[0];
    assert_eq!(i.severity, "warning");
    assert_eq!(queue(&db)[0].0, "open");
    // Confirmed: the possible outage ends without a message of its own.
    check(&mut db, false);
    assert_eq!(check(&mut db, false), ["check_failure"]);
    assert!(super::warnings(db.connection()).unwrap().is_empty());
    let kinds: Vec<_> = queue(&db).into_iter().map(|q| q.1).collect();
    assert_eq!(
        kinds.iter().filter(|k| *k == "ended").count(),
        0,
        "{kinds:?}"
    );
    // And it recovers.
    for _ in 0..3 {
        check(&mut db, true);
    }
    assert!(!open_rules(&db).iter().any(|r| r.0 == "check_failure"));
}

#[test]
fn a_dead_gateway_explains_the_outage_behind_it() {
    let (_d, mut db) = db();
    let p = Profile::default();
    node(&db, 1, "Edge A", T1 + 20 * MIN);
    let gw = |db: &Db, at: i64, state: i64| {
        db.connection()
            .execute(
                "INSERT OR REPLACE INTO agent_samples(agent_id, ts_ms, extra) VALUES (1, ?1, json_object('gw_state', ?2))",
                params![at, state],
            )
            .unwrap();
    };
    // Ignoring ping is no failure.
    for i in 0..8 {
        gw(&db, T1 + i * 30_000, 2);
    }
    round(&mut db, T1 + 7 * 30_000, &p);
    assert!(open_rules(&db).is_empty());
    let ids: Vec<i64> = (1..=4)
        .map(|n| monitor(&mut db, "M", &format!("192.0.2.{n}"), Some(1)))
        .collect();
    for i in 8..18 {
        gw(&db, T1 + i * 30_000, 3);
        for id in &ids {
            if i % 2 == 0 {
                result(&db, *id, T1 + i * 30_000, 0, 1.0);
            }
        }
    }
    round(&mut db, T1 + 17 * 30_000, &p);
    let sent: Vec<_> = queue(&db)
        .into_iter()
        .filter(|q| q.2 == "pending")
        .collect();
    assert_eq!(sent.len(), 1, "one message for one cause: {sent:?}");
    let l = list(db.connection(), true, 20).unwrap();
    assert!(l.iter().any(|i| i.rule == "gateway"));
    assert!(
        l.iter()
            .any(|i| i.rule == "source_network" && i.parent_id.is_some())
    );
}

/// An IPv6-only server or a closed network has no IPv4 default route at all.
#[test]
fn a_server_that_never_had_a_gateway_did_not_lose_one() {
    let (_d, mut db) = db();
    let p = Profile::default();
    node(&db, 1, "Edge A", T1 + 60 * MIN);
    let gw = |db: &Db, i: i64, state: i64| {
        db.connection()
            .execute(
                "INSERT OR REPLACE INTO agent_samples(agent_id, ts_ms, extra) VALUES (1, ?1, json_object('gw_state', ?2))",
                params![T1 + i * 30_000, state],
            )
            .unwrap();
    };
    for i in 0..12 {
        gw(&db, i, 4);
    }
    round(&mut db, T1 + 11 * 30_000, &p);
    assert!(open_rules(&db).is_empty());
    for i in 12..14 {
        gw(&db, i, 1);
    }
    for i in 14..24 {
        gw(&db, i, 4);
    }
    round(&mut db, T1 + 23 * 30_000, &p);
    // A route that was there and went.
    let open: Vec<String> = open_rules(&db).into_iter().map(|r| r.0).collect();
    assert_eq!(open, ["gateway"]);
}

/// The dashboard links an alert to what it is about, from its key alone.
#[test]
fn an_incident_knows_what_it_is_about() {
    let of = |k: &str| {
        let (kind, id) = super::subject(k);
        format!("{kind}/{}", id.unwrap_or_default())
    };
    for (key, want) in [
        ("target:mother:12:v4", "monitor/12"),
        ("target:agent-3:12:v6", "monitor/12"),
        ("panel:mother:2", "panel/2"),
        ("nodes:mother:2", "panel/2"),
        ("node:mother:2:abc", "panel/2"),
        ("nodetraffic:mother:2:abc", "panel/2"),
        ("feed:mother:4", "feed/4"),
        ("config:mother:0123456789abcdef", "config/0123456789abcdef"),
        ("configs:mother", "subs/"),
        ("queue:telegram", "telegram/"),
        ("host_cpu:mother", "server/"),
        ("host_cpu:agent-3", "node/3"),
        ("something:new:7", "server/"),
    ] {
        assert_eq!(of(key), want, "{key}");
    }
}
