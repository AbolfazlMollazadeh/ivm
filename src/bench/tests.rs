use super::*;
use crate::storage::OpenMode;

fn p(id: u8, mb: u32) -> Params {
    Params {
        config: format!("{id:016x}"),
        download: Some("https://speed.example.com/down".into()),
        upload: Some("https://speed.example.com/up".into()),
        max_mb: mb,
    }
}

#[test]
fn only_bounded_benchmarks_to_one_https_server_are_accepted() {
    assert!(p(1, 25).validate().is_ok());
    // The addresses the form suggests.
    let mut x = p(1, 25);
    x.download = Some("https://speed.cloudflare.com/__down?bytes=50000000".into());
    x.upload = Some("https://speed.cloudflare.com/__up".into());
    assert_eq!(x.validate(), Ok(()));
    let (d, down, up) = x.endpoints().unwrap();
    assert_eq!((d.host.as_str(), d.port), ("speed.cloudflare.com", 443));
    assert_eq!(down.as_deref(), Some("/__down?bytes=50000000"));
    assert_eq!(up.as_deref(), Some("/__up"));
    let bad = |f: fn(&mut Params)| {
        let mut x = p(1, 25);
        f(&mut x);
        assert!(x.validate().is_err(), "{x:?}");
    };
    bad(|x| x.max_mb = 0);
    bad(|x| x.max_mb = MAX_MB + 1);
    bad(|x| x.config = "../../etc/passwd".into());
    bad(|x| x.download = Some("http://speed.example.com/down".into()));
    bad(|x| x.upload = Some("https://other.example.com/up".into()));
    bad(|x| {
        x.download = None;
        x.upload = None;
    });
    // Nodes know a fixed list of diagnoses; this is not one of them.
    assert!(crate::diagnose::Kind::parse(KIND).is_none());

    let s = |every_h, daily_mb, items| Schedule {
        items,
        every_h,
        daily_mb,
    };
    assert!(s(24, 100, vec![p(1, 25), p(2, 25)]).validate().is_ok());
    assert!(s(1, 100, vec![p(1, 25)]).validate().is_err());
    assert!(s(24, 20, vec![p(1, 25)]).validate().is_err());
    assert!(s(24, 100, vec![p(1, 25), p(1, 25)]).validate().is_err());
    assert!(Schedule::default().items.is_empty(), "off by default");
}

#[test]
fn schedules_run_one_at_a_time_within_the_daily_traffic() {
    let d = tempfile::tempdir().unwrap();
    let db = Db::open(&d.path().join("b.db"), OpenMode::ReadWriteMigrate).unwrap();
    let c = db.connection();
    let now = 1_800_000_000_000i64;
    assert_eq!(due(c, now).unwrap(), None);
    c.execute_batch(
        "PRAGMA foreign_keys = OFF;
         INSERT INTO sub_configs(id, sub_id, family, transport, first_seen_ms, last_seen_ms, secret_id)
         VALUES ('0000000000000001', 1, 'trojan', 'tcp', 1, 1, 's1'), ('0000000000000002', 1, 'trojan', 'tcp', 1, 1, 's2');",
    )
    .unwrap();
    set_schedule(
        c,
        &Schedule {
            items: vec![p(1, 60), p(2, 50), p(3, 1)],
            every_h: 6,
            daily_mb: 120,
        },
    )
    .unwrap();
    let run = |now: i64| -> Option<u8> {
        let x = due(c, now).unwrap()?;
        let text = serde_json::to_string(&x).unwrap();
        let id = diagnose::insert(c, None, None, KIND, "x", &text, UnixMillis(now)).unwrap();
        assert_eq!(due(c, now + 1).unwrap(), None, "one at a time");
        let r = TaskResult {
            id,
            report: Ok(Report::default()),
        };
        assert!(diagnose::finish(c, None, r, UnixMillis(now + 2)).unwrap());
        Some(x.config.as_bytes()[15] - b'0')
    };
    let h = 3_600_000;
    assert_eq!(run(now), Some(1));
    assert_eq!(run(now + h), Some(2), "a removed configuration is left out");
    assert_eq!(run(now + 2 * h), None, "neither is due");
    assert_eq!(run(now + 8 * h), None, "110 of 120 MB are used");
    assert_eq!(run(now + 24 * h + 1), Some(1), "the day has passed");
    assert_eq!(list(c, "0000000000000001").unwrap().len(), 2);
    assert!(
        diagnose::list(c, UnixMillis(now)).unwrap().is_empty(),
        "listed apart from the diagnoses"
    );
}
