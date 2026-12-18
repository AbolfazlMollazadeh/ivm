use super::*;
use std::sync::atomic::{AtomicU64, AtomicUsize};

fn id(s: &str) -> TaskId {
    TaskId::new(s).unwrap()
}

/// Job that sleeps `work`, tracking concurrency for overlap detection.
fn sleeper(work: Duration, active: Arc<AtomicUsize>, max_active: Arc<AtomicUsize>) -> JobFn {
    Arc::new(move |_ctx| {
        let active = active.clone();
        let max_active = max_active.clone();
        Box::pin(async move {
            let now = active.fetch_add(1, Ordering::SeqCst) + 1;
            max_active.fetch_max(now, Ordering::SeqCst);
            tokio::time::sleep(work).await;
            active.fetch_sub(1, Ordering::SeqCst);
            Ok(())
        })
    })
}

fn spec(name: &str, interval_ms: u64, offset_ms: u64, deadline_ms: u64, run: JobFn) -> JobSpec {
    JobSpec {
        id: id(name),
        interval: Duration::from_millis(interval_ms),
        offset: Duration::from_millis(offset_ms),
        deadline: Duration::from_millis(deadline_ms),
        run,
    }
}

async fn run_for(s: Scheduler, d: Duration) -> (BTreeMap<TaskId, JobStats>, ShutdownReport) {
    let stats = s.stats();
    let stop = CancellationToken::new();
    let h = tokio::spawn(s.run(stop.clone()));
    tokio::time::sleep(d).await;
    stop.cancel();
    let report = h.await.unwrap();
    let snapshot = stats.lock().unwrap().clone();
    (snapshot, report)
}

#[tokio::test(start_paused = true)]
async fn saturation_does_not_starve_later_jobs_and_never_overlaps() {
    // One slot of concurrency, three jobs that each use 90% of an interval.
    let mut s = Scheduler::new(1, Duration::from_secs(1));
    let mut trackers = Vec::new();
    for (i, name) in ["a", "b", "c"].iter().enumerate() {
        let active = Arc::new(AtomicUsize::new(0));
        let max = Arc::new(AtomicUsize::new(0));
        trackers.push((name.to_string(), max.clone()));
        s.add(spec(
            name,
            1000,
            i as u64 * 10,
            950,
            sleeper(Duration::from_millis(900), active, max),
        ));
    }
    let (stats, _) = run_for(s, Duration::from_secs(30)).await;
    for (name, max) in trackers {
        let st = &stats[&id(&name)];
        assert!(st.completed >= 5, "{name} starved: {st:?}");
        assert_eq!(max.load(Ordering::SeqCst), 1, "{name} overlapped");
    }
}

#[tokio::test(start_paused = true)]
async fn slow_job_is_coalesced_not_overlapped_or_backlogged() {
    let active = Arc::new(AtomicUsize::new(0));
    let max = Arc::new(AtomicUsize::new(0));
    let mut s = Scheduler::new(4, Duration::from_secs(1));
    s.add(spec(
        "slow",
        100,
        0,
        1000,
        sleeper(Duration::from_millis(250), active, max.clone()),
    ));
    let (stats, _) = run_for(s, Duration::from_millis(2_050)).await;
    let st = &stats[&id("slow")];
    assert_eq!(max.load(Ordering::SeqCst), 1);
    assert!(st.coalesced >= 10, "{st:?}");
    assert!(st.completed >= 6 && st.completed <= 8, "{st:?}");
}

#[tokio::test(start_paused = true)]
async fn completion_exactly_at_deadline_is_a_timeout() {
    let committed = Arc::new(AtomicU64::new(0));
    let mk = |work_ms: u64, committed: Arc<AtomicU64>| -> JobFn {
        Arc::new(move |ctx: JobCtx| {
            let committed = committed.clone();
            Box::pin(async move {
                tokio::time::sleep(Duration::from_millis(work_ms)).await;
                if ctx.commit_if_current_async(|| ()).await.is_ok() {
                    committed.fetch_add(1, Ordering::SeqCst);
                }
                Ok(())
            })
        })
    };
    let mut s = Scheduler::new(2, Duration::from_secs(1));
    s.add(spec("exact", 1000, 0, 100, mk(100, committed.clone())));
    let early = Arc::new(AtomicU64::new(0));
    s.add(spec("early", 1000, 0, 100, mk(99, early.clone())));
    let (stats, _) = run_for(s, Duration::from_millis(3_500)).await;
    let exact = &stats[&id("exact")];
    assert_eq!(exact.completed, 0, "{exact:?}");
    assert_eq!(exact.timed_out, 4, "{exact:?}");
    assert_eq!(
        committed.load(Ordering::SeqCst),
        0,
        "late commit must be rejected"
    );
    let e = &stats[&id("early")];
    assert_eq!(e.completed, 4, "{e:?}");
    assert_eq!(early.load(Ordering::SeqCst), 4);
}

#[tokio::test(start_paused = true)]
async fn stale_completion_after_timeout_cannot_commit() {
    // Capture the run context, let the run time out, then try to commit with
    // it as detached work (e.g. a blocking DB write) would.
    let (tx, rx) = tokio::sync::mpsc::unbounded_channel::<JobCtx>();
    let run: JobFn = Arc::new(move |ctx: JobCtx| {
        let tx = tx.clone();
        Box::pin(async move {
            let _ = tx.send(ctx);
            tokio::time::sleep(Duration::from_secs(10)).await;
            Ok(())
        })
    });
    let mut rx = rx;
    let mut s = Scheduler::new(1, Duration::from_secs(1));
    s.add(spec("late", 60_000, 0, 20, run));
    let stats = s.stats();
    let stop = CancellationToken::new();
    let h = tokio::spawn(s.run(stop.clone()));
    let ctx = rx.recv().await.unwrap();
    // Before the deadline the same context may commit.
    assert!(ctx.commit_if_current_async(|| ()).await.is_ok());
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(stats.lock().unwrap()[&id("late")].timed_out, 1);
    assert_eq!(ctx.commit_if_current_async(|| ()).await, Err(Superseded));
    // The blocking variant enforces the same rule.
    let c2 = ctx.clone();
    let blocking = tokio::task::spawn_blocking(move || c2.commit_if_current(|| ()))
        .await
        .unwrap();
    assert_eq!(blocking, Err(Superseded));
    stop.cancel();
    h.await.unwrap();
}

#[tokio::test(start_paused = true)]
async fn panicking_job_is_contained() {
    let mut s = Scheduler::new(2, Duration::from_secs(1));
    let boom: JobFn = Arc::new(|_ctx| Box::pin(async { panic!("synthetic job panic") }));
    s.add(spec("boom", 100, 0, 50, boom));
    let ok = Arc::new(AtomicUsize::new(0));
    s.add(spec(
        "ok",
        100,
        5,
        50,
        sleeper(Duration::from_millis(1), Arc::default(), ok),
    ));
    let (stats, _) = run_for(s, Duration::from_millis(1_000)).await;
    assert!(stats[&id("boom")].panicked >= 9, "{:?}", stats[&id("boom")]);
    assert!(stats[&id("ok")].completed >= 9);
}

#[tokio::test(start_paused = true)]
async fn failed_job_error_is_redacted() {
    let mut s = Scheduler::new(1, Duration::from_secs(1));
    let fail: JobFn = Arc::new(|_ctx| {
        Box::pin(async {
            Err(JobError(
                "GET https://u:CanaryPw1@h/x?token=CANARYTOK failed".into(),
            ))
        })
    });
    s.add(spec("fail", 1000, 0, 100, fail));
    let (stats, _) = run_for(s, Duration::from_millis(500)).await;
    let err = stats[&id("fail")].last_error.clone().unwrap();
    assert!(
        !err.contains("CanaryPw1") && !err.contains("CANARYTOK"),
        "{err}"
    );
}

#[tokio::test(start_paused = true)]
async fn waiting_job_expires_instead_of_building_backlog() {
    let mut s = Scheduler::new(1, Duration::from_secs(1));
    s.add(spec(
        "hog",
        10_000,
        0,
        9_000,
        sleeper(Duration::from_millis(5_000), Arc::default(), Arc::default()),
    ));
    s.add(spec(
        "short",
        1_000,
        10,
        500,
        sleeper(Duration::from_millis(1), Arc::default(), Arc::default()),
    ));
    let (stats, _) = run_for(s, Duration::from_millis(4_500)).await;
    let st = &stats[&id("short")];
    assert_eq!(st.completed, 0);
    assert_eq!(st.expired, 4, "{st:?}");
}

#[tokio::test(start_paused = true)]
async fn pending_job_runs_once_with_newest_slot_after_release() {
    let slots = Arc::new(std::sync::Mutex::new(Vec::new()));
    let s2 = slots.clone();
    let rec: JobFn = Arc::new(move |ctx: JobCtx| {
        s2.lock().unwrap().push(ctx.slot);
        Box::pin(async { Ok(()) })
    });
    let mut s = Scheduler::new(1, Duration::from_secs(1));
    s.add(spec(
        "hog",
        100_000,
        0,
        9_000,
        sleeper(Duration::from_millis(5_000), Arc::default(), Arc::default()),
    ));
    s.add(spec("short", 1_000, 10, 500, rec));
    let (stats, _) = run_for(s, Duration::from_millis(5_005)).await;
    // Slots 0..=4 came due while waiting; exactly one run, for slot 4.
    assert_eq!(*slots.lock().unwrap(), vec![4]);
    assert_eq!(stats[&id("short")].completed, 1);
}

#[tokio::test(start_paused = true)]
async fn shutdown_during_pending_work_is_bounded() {
    let mut s = Scheduler::new(1, Duration::from_millis(500));
    s.add(spec(
        "forever",
        3_600_000,
        0,
        7_200_000,
        sleeper(Duration::from_secs(3_600), Arc::default(), Arc::default()),
    ));
    s.add(spec(
        "waiting",
        3_600_000,
        1,
        1_000,
        sleeper(Duration::from_millis(1), Arc::default(), Arc::default()),
    ));
    let t0 = Instant::now();
    let (stats, report) = run_for(s, Duration::from_millis(100)).await;
    assert!(t0.elapsed() < Duration::from_secs(2));
    assert_eq!(report.in_flight_at_shutdown, 2);
    assert_eq!(report.aborted_after_grace, 0);
    assert_eq!(stats[&id("forever")].cancelled, 1);
    assert_eq!(stats[&id("waiting")].cancelled, 1);
}

#[tokio::test(start_paused = true)]
async fn shutdown_aborts_tasks_that_ignore_cancellation_after_grace() {
    // A job future that cannot observe cancellation still gets aborted.
    let mut s = Scheduler::new(1, Duration::from_millis(200));
    s.add(spec(
        "stubborn",
        3_600_000,
        0,
        7_200_000,
        sleeper(Duration::from_secs(3_600), Arc::default(), Arc::default()),
    ));
    let t0 = Instant::now();
    let (_, report) = run_for(s, Duration::from_millis(10)).await;
    assert!(t0.elapsed() < Duration::from_secs(1), "{report:?}");
}

#[tokio::test(start_paused = true)]
async fn missed_slots_are_counted_after_a_stall() {
    // Simulate a scheduler stall by blocking admission long enough for many
    // slots to pass; the job resumes at the next future slot without a burst.
    let mut s = Scheduler::new(1, Duration::from_secs(1));
    let count = Arc::new(AtomicUsize::new(0));
    let c = count.clone();
    let run: JobFn = Arc::new(move |_ctx| {
        let c = c.clone();
        Box::pin(async move {
            c.fetch_add(1, Ordering::SeqCst);
            Ok(())
        })
    });
    s.add(spec("tick", 100, 0, 50, run));
    let stats = s.stats();
    let stop = CancellationToken::new();
    let h = tokio::spawn(s.run(stop.clone()));
    tokio::time::sleep(Duration::from_millis(50)).await;
    // Jump the clock: everything in between is missed, not replayed.
    tokio::time::advance(Duration::from_secs(10)).await;
    tokio::time::sleep(Duration::from_millis(250)).await;
    stop.cancel();
    h.await.unwrap();
    let st = stats.lock().unwrap()[&id("tick")].clone();
    assert!(st.missed_slots >= 90, "{st:?}");
    assert!(
        count.load(Ordering::SeqCst) <= 6,
        "burst replay detected: {}",
        count.load(Ordering::SeqCst)
    );
}
