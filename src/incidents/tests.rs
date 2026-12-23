use super::messages::{Lang, Style, render};
use super::rules::{Profile, evaluate, run_verdict};
use super::*;
use crate::storage::{Db, OpenMode};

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
    let sig = evaluate(db.connection(), "obs", now, 10, &Profile::default(), None).unwrap();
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
            && en.contains("Coverage 100%")
            && en.contains("INC-42")
            && en.contains("Suggestion")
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
        options: Default::default(),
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
        let sig: Vec<_> = evaluate(db.connection(), "obs", now, 10, &Profile::default(), None)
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
