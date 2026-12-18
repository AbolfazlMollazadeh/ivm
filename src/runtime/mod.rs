//! Bounded, fair, deadline-aware job scheduling (E05).
//!
//! Rules implemented here:
//! * Monotonic scheduling: slot `n` of a job is due at
//!   `start + offset + n * interval` on the monotonic clock.
//! * No overlap: if a job's previous run is still active when a slot comes
//!   due, the slot is coalesced (counted, not queued).
//! * No backlog: if the scheduler falls behind, missed slots are counted and
//!   the job resumes at the next future slot.
//! * Fair admission: a gate bounds concurrent runs and admits the waiting
//!   job that ran least recently, so overload degrades to round-robin.
//!   Slots that come due while a run waits for admission are skipped and
//!   counted as expired; the pending run executes the newest slot.
//! * Deadline rule: completion **at or beyond** the deadline is a timeout.
//!   A timeout supersedes the run's generation, so a late commit is rejected.
//! * Panics are contained in the job's task and recorded as `Panicked`.
//! * Shutdown stops admission, cancels jobs and returns within a bound.

use crate::domain::TaskId;
use std::cmp::Reverse;
use std::collections::{BTreeMap, BinaryHeap};
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;
use tokio::sync::Mutex as AsyncMutex;
use tokio::task::JoinSet;
use tokio::time::{Instant, sleep_until};
use tokio_util::sync::CancellationToken;

mod gate;
pub use gate::{FairGate, Permit};

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{0}")]
pub struct JobError(pub String);

pub type JobFuture = Pin<Box<dyn Future<Output = Result<(), JobError>> + Send>>;
pub type JobFn = Arc<dyn Fn(JobCtx) -> JobFuture + Send + Sync>;

pub struct JobSpec {
    pub id: TaskId,
    pub interval: Duration,
    pub offset: Duration,
    pub deadline: Duration,
    pub run: JobFn,
}

/// Context handed to each run.
#[derive(Clone)]
pub struct JobCtx {
    pub task: TaskId,
    pub slot: u64,
    pub generation: u64,
    pub deadline_at: Instant,
    pub cancel: CancellationToken,
    current: Arc<AsyncMutex<u64>>,
}

/// Returned by [`JobCtx::commit_if_current`] when a result is late.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("result rejected: run was superseded, cancelled or past its deadline")]
pub struct Superseded;

impl JobCtx {
    /// Run `commit` only if this run is still the current generation, not
    /// cancelled and strictly before its deadline. The check and the commit
    /// happen under the same lock the scheduler takes to supersede a run, so a
    /// timed-out run can never commit afterwards. Call from blocking context.
    pub fn commit_if_current<T>(&self, commit: impl FnOnce() -> T) -> Result<T, Superseded> {
        let guard = self.current.blocking_lock();
        if *guard != self.generation
            || self.cancel.is_cancelled()
            || Instant::now() >= self.deadline_at
        {
            return Err(Superseded);
        }
        let out = commit();
        drop(guard);
        Ok(out)
    }

    /// Async variant for non-blocking commits.
    pub async fn commit_if_current_async<T>(
        &self,
        commit: impl FnOnce() -> T,
    ) -> Result<T, Superseded> {
        let guard = self.current.lock().await;
        if *guard != self.generation
            || self.cancel.is_cancelled()
            || Instant::now() >= self.deadline_at
        {
            return Err(Superseded);
        }
        let out = commit();
        drop(guard);
        Ok(out)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RunOutcome {
    Completed,
    Failed,
    TimedOut,
    Panicked,
    Cancelled,
    /// Slot came due while the previous run was still active.
    Coalesced,
    /// Slot came due while the previous run was still waiting for admission.
    Expired,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize)]
pub struct JobStats {
    pub completed: u64,
    pub failed: u64,
    pub timed_out: u64,
    pub panicked: u64,
    pub cancelled: u64,
    pub coalesced: u64,
    pub expired: u64,
    /// Slots skipped because the scheduler itself fell behind.
    pub missed_slots: u64,
    pub last: Option<RunOutcome>,
    pub last_error: Option<String>,
}

impl JobStats {
    fn record(&mut self, o: RunOutcome, err: Option<String>) {
        match o {
            RunOutcome::Completed => self.completed += 1,
            RunOutcome::Failed => self.failed += 1,
            RunOutcome::TimedOut => self.timed_out += 1,
            RunOutcome::Panicked => self.panicked += 1,
            RunOutcome::Cancelled => self.cancelled += 1,
            RunOutcome::Coalesced => self.coalesced += 1,
            RunOutcome::Expired => self.expired += 1,
        }
        self.last = Some(o);
        if err.is_some() {
            self.last_error = err;
        }
    }
}

pub type SharedStats = Arc<std::sync::Mutex<BTreeMap<TaskId, JobStats>>>;

fn record(stats: &SharedStats, task: &TaskId, o: RunOutcome, err: Option<String>) {
    let mut g = stats
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    g.entry(task.clone()).or_default().record(o, err);
    match o {
        RunOutcome::Completed | RunOutcome::Coalesced => {
            tracing::debug!(task = %task, outcome = ?o, "job")
        }
        RunOutcome::Cancelled => tracing::info!(task = %task, outcome = ?o, "job"),
        _ => tracing::warn!(task = %task, outcome = ?o, "job"),
    }
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct ShutdownReport {
    pub elapsed_ms: u128,
    pub in_flight_at_shutdown: usize,
    pub aborted_after_grace: usize,
}

struct JobState {
    /// True from the moment a slot is accepted until its run finishes.
    busy: AtomicBool,
    /// True once the pending run has been admitted (holds a permit).
    admitted: AtomicBool,
    /// Most recent slot that came due; a pending run executes this slot.
    latest_slot: AtomicU64,
    /// Gate sequence of the last admission, for fair ordering.
    last_admitted: AtomicU64,
    /// Current generation; bumped to supersede a timed-out run.
    current: Arc<AsyncMutex<u64>>,
}

pub struct Scheduler {
    jobs: Vec<Arc<JobSpec>>,
    max_inflight: usize,
    grace: Duration,
    stats: SharedStats,
}

impl Scheduler {
    pub fn new(max_inflight: usize, grace: Duration) -> Self {
        Self {
            jobs: Vec::new(),
            max_inflight: max_inflight.max(1),
            grace,
            stats: Arc::default(),
        }
    }

    pub fn add(&mut self, spec: JobSpec) {
        assert!(!spec.interval.is_zero(), "job interval must be positive");
        self.stats
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .entry(spec.id.clone())
            .or_default();
        self.jobs.push(Arc::new(spec));
    }

    pub fn stats(&self) -> SharedStats {
        self.stats.clone()
    }

    pub async fn run(self, shutdown: CancellationToken) -> ShutdownReport {
        let start = Instant::now();
        let gate = FairGate::new(self.max_inflight);
        let job_cancel = CancellationToken::new();
        let states: Vec<Arc<JobState>> = self
            .jobs
            .iter()
            .map(|_| {
                Arc::new(JobState {
                    busy: AtomicBool::new(false),
                    admitted: AtomicBool::new(false),
                    latest_slot: AtomicU64::new(0),
                    last_admitted: AtomicU64::new(0),
                    current: Arc::new(AsyncMutex::new(0)),
                })
            })
            .collect();
        let mut heap: BinaryHeap<Reverse<(Instant, u64, usize, u64)>> = BinaryHeap::new();
        let mut seq = 0u64;
        for (i, j) in self.jobs.iter().enumerate() {
            heap.push(Reverse((start + j.offset, seq, i, 0)));
            seq += 1;
        }
        let mut set: JoinSet<()> = JoinSet::new();

        loop {
            let Some(Reverse((due, ..))) = heap.peek().copied() else {
                shutdown.cancelled().await;
                break;
            };
            tokio::select! {
                biased;
                () = shutdown.cancelled() => break,
                Some(_) = set.join_next(), if !set.is_empty() => continue,
                () = sleep_until(due) => {}
            }
            let now = Instant::now();
            while let Some(Reverse((due, _, idx, slot))) = heap.peek().copied() {
                if due > now {
                    break;
                }
                heap.pop();
                let spec = &self.jobs[idx];
                let st = &states[idx];
                // Next slot: the first one strictly in the future; count skips.
                let base = start + spec.offset;
                let mut next_slot = slot + 1;
                let elapsed_slots =
                    now.saturating_duration_since(base).as_nanos() / spec.interval.as_nanos();
                let elapsed_slots = u64::try_from(elapsed_slots).unwrap_or(u64::MAX);
                if elapsed_slots >= next_slot {
                    let missed = elapsed_slots - slot;
                    if let Ok(mut g) = self.stats.lock() {
                        g.entry(spec.id.clone()).or_default().missed_slots += missed;
                    }
                    next_slot = elapsed_slots + 1;
                }
                let next_due = base + spec.interval * u32::try_from(next_slot).unwrap_or(u32::MAX);
                heap.push(Reverse((next_due, seq, idx, next_slot)));
                seq += 1;

                st.latest_slot.store(slot, Ordering::Release);
                if st.busy.swap(true, Ordering::AcqRel) {
                    // Pending or running already: never overlap, never queue.
                    let o = if st.admitted.load(Ordering::Acquire) {
                        RunOutcome::Coalesced
                    } else {
                        RunOutcome::Expired
                    };
                    record(&self.stats, &spec.id, o, None);
                    continue;
                }
                set.spawn(admit_and_run(
                    spec.clone(),
                    st.clone(),
                    gate.clone(),
                    job_cancel.clone(),
                    self.stats.clone(),
                ));
            }
        }

        // Shutdown: stop admission (loop exited), cancel jobs, reap within grace.
        let t0 = Instant::now();
        let in_flight = set.len();
        job_cancel.cancel();
        let deadline = t0 + self.grace;
        while !set.is_empty() {
            tokio::select! {
                _ = set.join_next() => {}
                () = sleep_until(deadline) => break,
            }
        }
        let aborted = set.len();
        set.abort_all();
        while set.join_next().await.is_some() {}
        let report = ShutdownReport {
            elapsed_ms: t0.elapsed().as_millis(),
            in_flight_at_shutdown: in_flight,
            aborted_after_grace: aborted,
        };
        tracing::info!(?report, "scheduler stopped");
        report
    }
}

async fn admit_and_run(
    spec: Arc<JobSpec>,
    st: Arc<JobState>,
    gate: FairGate,
    cancel: CancellationToken,
    stats: SharedStats,
) {
    struct Release(Arc<JobState>);
    impl Drop for Release {
        fn drop(&mut self) {
            self.0.admitted.store(false, Ordering::Release);
            self.0.busy.store(false, Ordering::Release);
        }
    }
    let _release = Release(st.clone());

    let permit = tokio::select! {
        biased;
        () = cancel.cancelled() => {
            record(&stats, &spec.id, RunOutcome::Cancelled, None);
            return;
        }
        p = gate.acquire(st.last_admitted.load(Ordering::Acquire)) => p,
    };
    st.last_admitted.store(permit.sequence, Ordering::Release);
    st.admitted.store(true, Ordering::Release);
    let slot = st.latest_slot.load(Ordering::Acquire);
    let current = st.current.clone();

    let generation = {
        let mut g = current.lock().await;
        *g += 1;
        *g
    };
    let deadline_at = Instant::now() + spec.deadline;
    let ctx = JobCtx {
        task: spec.id.clone(),
        slot,
        generation,
        deadline_at,
        cancel: cancel.child_token(),
        current: current.clone(),
    };
    let mut inner = tokio::spawn((spec.run)(ctx));

    enum Ended {
        Joined(Result<Result<(), JobError>, tokio::task::JoinError>),
        Deadline,
        Cancelled,
    }
    let ended = tokio::select! {
        biased;
        r = &mut inner => Ended::Joined(r),
        () = cancel.cancelled() => Ended::Cancelled,
        () = sleep_until(deadline_at) => Ended::Deadline,
    };
    let finished = Instant::now();
    let supersede = || async {
        let mut g = current.lock().await;
        if *g == generation {
            *g += 1;
        }
    };
    let (outcome, err) = match ended {
        Ended::Deadline => {
            inner.abort();
            supersede().await;
            (RunOutcome::TimedOut, None)
        }
        Ended::Cancelled => {
            inner.abort();
            supersede().await;
            (RunOutcome::Cancelled, None)
        }
        Ended::Joined(_) if finished >= deadline_at => {
            supersede().await;
            (RunOutcome::TimedOut, None)
        }
        Ended::Joined(Ok(Ok(()))) => (RunOutcome::Completed, None),
        Ended::Joined(Ok(Err(e))) => (
            RunOutcome::Failed,
            Some(crate::redact::redact(&e.0).into_owned()),
        ),
        Ended::Joined(Err(je)) if je.is_panic() => (RunOutcome::Panicked, None),
        Ended::Joined(Err(_)) => (RunOutcome::Cancelled, None),
    };
    drop(permit);
    record(&stats, &spec.id, outcome, err);
}

#[cfg(test)]
mod tests;
