use super::*;
use crate::autopsy::Confidence;
use crate::probes::{Family, Options, Protocol, TargetSpec};
use crate::storage::{Db, OpenMode};

const MIN: i64 = 60_000;
const T: i64 = 1_800_000_000_000;

fn db() -> (tempfile::TempDir, Db) {
    let d = tempfile::tempdir().unwrap();
    let db = Db::open(&d.path().join("d.db"), OpenMode::ReadWriteMigrate).unwrap();
    (d, db)
}

fn monitors(c: &Connection) {
    c.execute_batch(
        "INSERT INTO agents(id, name, token_hash, created_ms) VALUES (1,'a',x'01',1),(2,'b',x'02',1);
         INSERT INTO targets(id, name, grp, protocol, host, port, families, interval_s, timeout_ms, enabled, approved_at_ms, created_ms, agent_id)
         VALUES (1,'One','custom','tcp','one.example',443,'v4',60,3000,1,1,1,1),(2,'Two','custom','tcp','two.example',443,'v4',60,3000,1,1,1,2);",
    )
    .unwrap();
}

fn new(agent: i64) -> New<'static> {
    New {
        kind: Kind::Monitor,
        subject: if agent == 1 { "1" } else { "2" },
        agent: Some(agent),
        target: Some(agent),
        family: "v4",
        trouble: None,
        tool: None,
    }
}

fn report(cause: &str, hops: &[&str]) -> Report {
    let mut r = Report {
        verdict: Verdict::Bad,
        problem: "x ".repeat(5000),
        steps: vec![Step {
            title: "Route".into(),
            rows: hops
                .iter()
                .enumerate()
                .map(|(i, h)| vec![(i + 1).to_string(), (*h).to_string()])
                .collect(),
            ..Default::default()
        }],
        ..Default::default()
    };
    autopsy::set(&mut r.explanation, cause, Confidence::Low);
    r.explanation.commands = vec!["rm -rf /".into()];
    r.explanation.evidence = vec!["\u{1b}[31mred".into(); 50];
    r
}

#[test]
fn a_diagnosis_belongs_to_one_node_and_ends_once() {
    let (_d, db) = db();
    let c = db.connection();
    monitors(c);
    let now = UnixMillis(T);
    let id = create(c, &new(1), now).unwrap();
    assert_eq!(create(c, &new(1), now).unwrap(), id, "pressed twice");
    assert!(open_tasks(c, 2, now).unwrap().is_empty());
    let t = open_tasks(c, 1, now).unwrap();
    assert_eq!((t.len(), t[0].id, t[0].target), (1, id, 1));
    let r = |id| TaskResult {
        id,
        report: Ok(report("port_closed", &["\u{1b}[31m"; 99])),
    };
    assert!(
        !finish(c, Some(2), r(id), now).unwrap(),
        "another node's task"
    );
    assert!(
        !finish(c, None, r(id), now).unwrap(),
        "not this server's task"
    );
    assert!(finish(c, Some(1), r(id), now).unwrap());
    assert!(!finish(c, Some(1), r(id), now).unwrap(), "only once");
    let v = get(c, id).unwrap().unwrap();
    let rep = v.report.unwrap();
    assert_eq!(
        (v.state.as_str(), rep.problem.len(), rep.steps[0].rows.len()),
        ("done", 300, 40)
    );
    let e = rep.explanation;
    assert!(e.evidence.len() <= 13 && !e.evidence[0].contains('\u{1b}'));
    // A node cannot make the Mother suggest its own commands or steps.
    assert!(e.commands.iter().all(|c| !c.contains("rm ")) && !e.steps.is_empty());
    assert_eq!(e.component, "One");
    // An unknown cause is not shown as one.
    let id = create(c, &new(1), now).unwrap();
    let r = TaskResult {
        id,
        report: Ok(report("made_up", &[])),
    };
    finish(c, Some(1), r, now).unwrap();
    assert_eq!(
        get(c, id)
            .unwrap()
            .unwrap()
            .report
            .unwrap()
            .explanation
            .cause,
        "unknown"
    );
    // No answer: it ends as failed instead of waiting forever.
    let id = create(c, &new(2), now).unwrap();
    list(c, "monitor", "2", UnixMillis(T + LOST_MS + 1)).unwrap();
    assert_eq!(get(c, id).unwrap().unwrap().state, "failed");
}

#[test]
fn a_changed_route_is_evidence_only_between_answering_hops() {
    let (_d, db) = db();
    let c = db.connection();
    monitors(c);
    let run = |agent, hops: &[&str]| {
        let id = create(c, &new(agent), UnixMillis(T)).unwrap();
        let mut rep = report("port_closed", hops);
        rep.explanation.evidence.clear();
        let r = TaskResult {
            id,
            report: Ok(rep),
        };
        assert!(finish(c, Some(agent), r, UnixMillis(T)).unwrap());
        get(c, id)
            .unwrap()
            .unwrap()
            .report
            .unwrap()
            .explanation
            .evidence
    };
    let first = ["10.0.0.1", "198.51.100.1, 198.51.100.2", "192.0.2.9"];
    assert!(run(1, &first).is_empty(), "nothing to compare with");
    assert!(run(1, &["no answer", "198.51.100.2", "192.0.2.9"]).is_empty());
    let e = run(1, &["10.0.0.1", "203.0.113.7", "192.0.2.9"]);
    assert!(e[0].starts_with("1 of 2 hops differ"), "{e:?}");
    assert!(
        run(2, &["10.9.9.9", "192.0.2.9"]).is_empty(),
        "another node"
    );
}

// ------------------------------------------------------------- one monitor

fn spec(protocol: Protocol, port: u16) -> TargetSpec {
    TargetSpec {
        protocol,
        host: "127.0.0.1".into(),
        port: Some(port),
        path: None,
        expect: None,
        timeout: Duration::from_millis(700),
        options: Options::default(),
    }
}

async fn listener(close: bool) -> u16 {
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = l.local_addr().unwrap().port();
    tokio::spawn(async move {
        let mut keep = Vec::new();
        while let Ok((s, _)) = l.accept().await {
            if !close {
                keep.push(s);
            }
        }
    });
    port
}

async fn ask(p: Protocol, port: u16) -> Report {
    monitor(&spec(p, port), Family::V4, false, None).await
}

#[tokio::test]
async fn the_first_failing_layer_decides_the_cause() {
    let state = |r: &Report, n: &str| {
        let l = r.explanation.layers.iter().find(|l| l.name == n).unwrap();
        l.state.clone()
    };
    let open = listener(false).await;
    let r = ask(Protocol::Tcp, open).await;
    assert_eq!(
        (r.verdict, r.explanation.cause.as_str()),
        (Verdict::Good, ""),
        "{r:?}"
    );
    assert!(
        r.steps.is_empty(),
        "nothing else is measured without a problem"
    );

    let gone = {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        l.local_addr().unwrap().port()
    };
    let r = ask(Protocol::Https, gone).await;
    assert_eq!(
        (r.verdict, r.explanation.cause.as_str()),
        (Verdict::Bad, "port_closed")
    );
    assert!(
        r.steps.is_empty(),
        "the server itself refused: no route needed"
    );
    assert_eq!(
        (
            state(&r, "Network path"),
            state(&r, "Transport"),
            state(&r, "Encryption")
        ),
        ("ok".into(), "failed".into(), "not_reached".into())
    );

    // TCP works and TLS gets no answer: path and size are measured.
    let r = ask(Protocol::Tls, open).await;
    assert_eq!(r.explanation.cause, "tls_silent", "{r:?}");
    assert_eq!(
        (state(&r, "Transport"), state(&r, "Encryption")),
        ("ok".into(), "failed".into())
    );
    assert!(r.steps.iter().any(|s| s.title == "Route"));
    assert!(!r.explanation.evidence.is_empty() && !r.problem.is_empty());

    // The service answers with an error: the network is not blamed.
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = l.local_addr().unwrap().port();
    tokio::spawn(async move {
        while let Ok((mut s, _)) = l.accept().await {
            use tokio::io::{AsyncReadExt, AsyncWriteExt};
            let _ = s.read(&mut [0u8; 1024]).await;
            let _ = s
                .write_all(b"HTTP/1.1 503 Busy\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
                .await;
        }
    });
    let r = ask(Protocol::Http, port).await;
    assert_eq!(r.explanation.cause, "app_error", "{r:?}");
    assert!(r.steps.is_empty());
}

#[tokio::test]
async fn an_address_that_must_not_be_measured_is_refused() {
    let mut s = spec(Protocol::Http, 80);
    s.host = "169.254.169.254".into();
    let r = monitor(&s, Family::V4, false, None).await;
    assert!(r.steps.is_empty() && r.verdict != Verdict::Good, "{r:?}");
}

// ------------------------------------------------------------- silent nodes

/// Node 1 was last seen at T; `sample` are its last values.
fn silent(c: &Connection, sample: &str, checks_ok: &[bool]) {
    monitors(c);
    c.execute("UPDATE agents SET last_seen_ms = ?1 WHERE id = 1", [T])
        .unwrap();
    c.execute_batch(&format!(
        "INSERT INTO agent_samples(agent_id, ts_ms, cpu_pct, mem_pct, disk_pct, uptime_s, extra) VALUES (1, {}, {sample});",
        T - 1000
    ))
    .unwrap();
    for (i, ok) in checks_ok.iter().enumerate() {
        let at = T - 10_000 * (i as i64 + 1);
        let o = if *ok { "ok" } else { "failed" };
        c.execute(
            "INSERT INTO check_results(target_id, family, slot_start_ms, ts_ms, outcome, stage) VALUES (1, 'v4', ?1, ?1, ?2, 'connect')",
            params![at, o],
        )
        .unwrap();
    }
}

fn cause(c: &Connection) -> (String, Confidence, String) {
    let e = node::explain(c, 1, T).unwrap();
    assert!(!e.steps.is_empty() && !e.missing.is_empty() && !e.likely_cause.is_empty());
    (e.cause, e.confidence.unwrap(), e.evidence.join("; "))
}

const FINE: &str = "12.0, 40.0, 50.0, 864000, '{\"oom_kills\":0,\"disk_max_pct\":50}'";

#[test]
fn a_healthy_node_that_goes_silent_has_no_invented_cause() {
    let (_d, db) = db();
    silent(db.connection(), FINE, &[true; 5]);
    let (code, conf, ev) = cause(db.connection());
    assert_eq!((code.as_str(), conf), ("node_silent", Confidence::Low));
    assert!(
        ev.contains("CPU 12%, memory 40%, disk 50%, running for 10 d"),
        "{ev}"
    );
    assert!(ev.contains("5 of 5 checks"), "{ev}");
}

#[test]
fn what_a_node_reported_last_points_at_the_cause() {
    for (sample, checks, want) in [
        (
            "50.0, 98.0, 50.0, 1000, '{}'",
            &[true; 5][..],
            "node_memory",
        ),
        (
            "50.0, 70.0, 50.0, 1000, '{\"oom_kills\":1}'",
            &[true; 5],
            "node_memory",
        ),
        (
            "50.0, 70.0, 20.0, 1000, '{\"disk_max_pct\":100}'",
            &[true; 5],
            "node_disk",
        ),
        (FINE, &[false, false, false, true, true], "node_network"),
    ] {
        let (_d, db) = db();
        silent(db.connection(), sample, checks);
        assert_eq!(cause(db.connection()).0, want, "{sample}");
    }
}

#[test]
fn an_announced_stop_and_a_shared_silence_are_recognized() {
    let (_d, d1) = db();
    let c = d1.connection();
    silent(c, FINE, &[]);
    c.execute(
        "UPDATE agents SET last_seen_ms = ?1 WHERE id = 2",
        [T + 5_000],
    )
    .unwrap();
    let (code, conf, _) = cause(c);
    assert_eq!(
        (code.as_str(), conf),
        ("nodes_all_silent", Confidence::Medium)
    );
    // The other one goes on: the cause is this node's.
    c.execute(
        "UPDATE agents SET last_seen_ms = ?1 WHERE id = 2",
        [T + 10 * MIN],
    )
    .unwrap();
    let (code, _, ev) = cause(c);
    assert_eq!(code, "node_silent");
    assert!(ev.contains("1 other node still reports"), "{ev}");
    c.execute(
        "UPDATE agents SET life = ?1 WHERE id = 1",
        [r#"{"stopped_ms":5}"#],
    )
    .unwrap();
    let (code, conf, _) = cause(c);
    assert_eq!((code.as_str(), conf), ("node_stopped", Confidence::High));
}

#[tokio::test]
async fn a_silent_node_whose_address_answers_has_a_service_problem() {
    let (_d, db) = db();
    let c = db.connection();
    silent(c, FINE, &[true; 5]);
    c.execute("UPDATE agents SET last_addr = '127.0.0.1' WHERE id = 1", [])
        .unwrap();
    let s = node::subject(c, 1, UnixMillis(T + 10 * MIN)).unwrap();
    let r = node::diagnose(s).await;
    assert_eq!(
        (r.verdict, r.explanation.cause.as_str()),
        (Verdict::Bad, "node_service"),
        "{r:?}"
    );
    assert!(r.explanation.alternatives[0].contains("router in front"));
    // It reports: nothing is measured, nothing is wrong.
    c.execute(
        "UPDATE agents SET last_seen_ms = ?1 WHERE id = 1",
        [T + 10 * MIN],
    )
    .unwrap();
    let r = node::diagnose(node::subject(c, 1, UnixMillis(T + 10 * MIN)).unwrap()).await;
    assert_eq!((r.verdict, r.steps.len()), (Verdict::Good, 0));
}

fn tool(port: u16) -> tools::Tool {
    serde_json::from_value(
        serde_json::json!({ "tool": "tcp", "target": "Web.example", "port": port }),
    )
    .unwrap()
}

fn start(c: &Connection, agent: Option<i64>, t: &tools::Tool, now: i64) -> Result<i64, String> {
    let n = New {
        kind: Kind::Tool,
        subject: &t.subject(),
        agent,
        target: None,
        family: "auto",
        trouble: None,
        tool: Some(t),
    };
    create(c, &n, UnixMillis(now))
}

#[test]
fn a_tool_goes_to_its_source_only_and_can_be_stopped() {
    let (_d, db) = db();
    let c = db.connection();
    monitors(c);
    let now = UnixMillis(T);
    let id = start(c, Some(1), &tool(443), T).unwrap();
    assert_eq!(
        start(c, Some(1), &tool(443), T).unwrap(),
        id,
        "pressed twice"
    );
    let other = start(c, None, &tool(443), T).unwrap();
    assert_ne!(other, id, "another source is another test");
    assert!(open_tasks(c, 2, now).unwrap().is_empty());
    let t = open_tasks(c, 1, now).unwrap();
    assert_eq!((t.len(), t[0].target), (1, 0));
    assert_eq!(t[0].tool.as_ref(), Some(&tool(443)));
    // A node of an earlier build of this release would skip it.
    assert!(serde_json::to_value(&t[0]).unwrap()["tool"]["tool"] == "tcp");
    assert!(cancel(c, id, now).unwrap());
    assert!(!cancel(c, id, now).unwrap());
    assert!(
        open_tasks(c, 1, now).unwrap().is_empty(),
        "the node stops it"
    );
    let late = TaskResult {
        id,
        report: Ok(Report::default()),
    };
    assert!(!finish(c, Some(1), late, now).unwrap(), "too late");
    assert_eq!(
        get(c, id).unwrap().unwrap().error.as_deref(),
        Some("stopped by you")
    );
}

#[tokio::test]
async fn stopping_ends_the_measurement() {
    let (_d, db) = db();
    let c = db.connection();
    // What runs is known by its number for the whole process: not one that a
    // test beside this one uses with its own database.
    c.execute(
        "INSERT INTO sqlite_sequence(name, seq) VALUES ('diagnostics', 777000)",
        [],
    )
    .unwrap();
    let id = start(c, None, &tool(1), T).unwrap();
    let work = stoppable(id, std::future::pending());
    tokio::pin!(work);
    assert!(futures_poll(work.as_mut()).await.is_none(), "still running");
    cancel(c, id, UnixMillis(T)).unwrap();
    let r = tokio::time::timeout(Duration::from_secs(5), work)
        .await
        .unwrap();
    assert!(r.is_none());
}

async fn futures_poll<T>(f: std::pin::Pin<&mut impl Future<Output = T>>) -> Option<T> {
    tokio::time::timeout(Duration::from_millis(20), f)
        .await
        .ok()
}

#[test]
fn testing_many_ports_of_one_destination_is_refused() {
    let (_d, db) = db();
    let c = db.connection();
    for p in 1..=5 {
        let id = start(c, None, &tool(p), T).unwrap();
        cancel(c, id, UnixMillis(T)).unwrap();
    }
    assert!(start(c, None, &tool(6), T).unwrap_err().contains("scan"));
    assert!(start(c, None, &tool(5), T).is_ok(), "one of the five again");
    assert!(start(c, None, &tool(7), T + 11 * MIN).is_ok(), "later");
}

#[test]
fn earlier_runs_are_filtered_and_paged() {
    let (_d, db) = db();
    let c = db.connection();
    monitors(c);
    let now = UnixMillis(T);
    let m = create(c, &new(1), now).unwrap();
    let done = TaskResult {
        id: m,
        report: Ok(report("port_closed", &[])),
    };
    finish(c, Some(1), done, now).unwrap();
    for i in 0..25 {
        let id = start(c, None, &tool(443), T + i).unwrap();
        cancel(c, id, UnixMillis(T + i)).unwrap();
    }
    let f = |v: serde_json::Value| -> Filter { serde_json::from_value(v).unwrap() };
    let get = |v| runs(c, &f(v), now).unwrap();
    let (a, more) = get(serde_json::json!({}));
    assert_eq!((a.len(), more), (20, true));
    let (b, more) = get(serde_json::json!({ "before": a[19].id }));
    assert_eq!((b.len(), more), (6, false));
    let (x, _) = get(serde_json::json!({ "source": "1" }));
    assert_eq!(
        (x.len(), x[0].name.as_deref(), x[0].source.as_deref()),
        (1, Some("One"), Some("a"))
    );
    assert_eq!(x[0].verdict.as_deref(), Some("bad"));
    assert_eq!(
        get(serde_json::json!({ "source": "mother", "kind": "tcp" }))
            .0
            .len(),
        20
    );
    assert_eq!(get(serde_json::json!({ "status": "bad" })).0.len(), 1);
    assert_eq!(get(serde_json::json!({ "q": "web.EXAMPLE" })).0.len(), 20);
    assert_eq!(
        get(serde_json::json!({ "q": "100%" })).0.len(),
        0,
        "no wildcard"
    );
    assert_eq!(get(serde_json::json!({ "since": T + 20 })).0.len(), 5);
    assert_eq!(get(serde_json::json!({ "q": "' OR 1=1 --" })).0.len(), 0);
}
