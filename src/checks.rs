//! Scheduling of monitor checks, the same on the Mother and on a server node.
//!
//! Each check has a fixed place in its interval, so many monitors do not
//! start together; the number of running checks is bounded, and what is due
//! beyond that waits its turn, longest wait first, instead of losing its slot. A check that cannot be measured from this
//! server (no IPv6, no ICMP permission) is tried less often.

use crate::domain::UnixMillis;
use crate::probes::{CheckOutcome, CheckResult, Family, TargetSpec};
use crate::targets::{Families, slot_start};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use tokio_util::sync::CancellationToken;

/// Checks that run at the same time.
pub const PARALLEL: usize = 8;
/// First checks after a start or a new monitor are spread over this time.
const FIRST_SPREAD_MS: i64 = 4_000;
/// Not measurable this often in a row: only every [`SLOW_FACTOR`]th slot.
const UNKNOWN_RUN: u32 = 3;
pub const SLOW_FACTOR: i64 = 5;

pub struct Item {
    pub id: i64,
    pub interval_s: u32,
    pub families: Families,
    pub spec: TargetSpec,
}

/// A finished check. `slot` is the scheduled slot it belongs to.
pub struct Finished {
    pub id: i64,
    pub slot: i64,
    pub started: UnixMillis,
    pub result: CheckResult,
}

#[derive(Default)]
struct Key {
    first_seen: i64,
    done: Option<i64>,
    /// Running or waiting for its turn.
    running: bool,
    unknown: u32,
}

pub struct Runner {
    permits: Arc<tokio::sync::Semaphore>,
    keys: Mutex<HashMap<(i64, Family), Key>>,
    shutdown: CancellationToken,
}

/// Fixed place of a check inside its interval: the first half, at most 30 s,
/// so that its result always belongs to the same slot.
fn place(id: i64, fam: Family, span_ms: i64) -> i64 {
    let n = (id as u64) * 2 + u64::from(fam == Family::V6);
    // Golden-ratio steps: neighbours land far apart.
    ((n.wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 32) as i64 * span_ms) >> 32
}

impl Key {
    /// The slot to run now, if any.
    fn due(&self, id: i64, fam: Family, interval_s: u32, now: i64) -> Option<i64> {
        let step = i64::from(interval_s) * 1000;
        let slot = slot_start(UnixMillis(now), interval_s);
        match self.done {
            _ if self.running => None,
            None => (now >= self.first_seen + place(id, fam, FIRST_SPREAD_MS)).then_some(slot),
            Some(d) => {
                let every = if self.unknown >= UNKNOWN_RUN {
                    SLOW_FACTOR
                } else {
                    1
                };
                let wait = place(id, fam, (step / 2).min(30_000));
                (slot >= d + step * every && now >= slot + wait).then_some(slot)
            }
        }
    }
}

impl Runner {
    pub fn new(shutdown: CancellationToken) -> Arc<Self> {
        Arc::new(Self {
            permits: Arc::new(tokio::sync::Semaphore::new(PARALLEL)),
            keys: Mutex::default(),
            shutdown,
        })
    }

    fn keys(&self) -> std::sync::MutexGuard<'_, HashMap<(i64, Family), Key>> {
        self.keys
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Run these checks at the next opportunity, whatever their schedule.
    pub fn forget(&self, id: i64) {
        self.keys().retain(|k, v| k.0 != id || v.running);
    }

    /// Start what is due. `store` receives each result on a blocking thread.
    pub fn start<F>(self: &Arc<Self>, items: Vec<Item>, now: UnixMillis, store: F)
    where
        F: Fn(Finished) + Clone + Send + 'static,
    {
        let mut due = Vec::new();
        {
            let mut keys = self.keys();
            keys.retain(|k, v| v.running || items.iter().any(|i| i.id == k.0));
            for (n, i) in items.iter().enumerate() {
                for &fam in i.families.list() {
                    let k = keys.entry((i.id, fam)).or_insert_with(|| Key {
                        first_seen: now.0,
                        ..Key::default()
                    });
                    if let Some(slot) = k.due(i.id, fam, i.interval_s, now.0) {
                        due.push((k.done.unwrap_or(i64::MIN), n, fam, slot));
                    }
                }
            }
        }
        due.sort_by_key(|d| d.0);
        for (_, n, fam, slot) in due {
            let (id, spec) = (items[n].id, items[n].spec.clone());
            if let Some(k) = self.keys().get_mut(&(id, fam)) {
                k.running = true;
            }
            let (me, store) = (self.clone(), store.clone());
            let step = i64::from(items[n].interval_s) * 1000;
            let queued = std::time::Instant::now();
            tokio::spawn(async move {
                // The semaphore is fair: first come, first served.
                let _permit = me.permits.acquire().await;
                let started = UnixMillis::now();
                // After a wait into a later slot the result belongs there.
                let late = i64::try_from(queued.elapsed().as_millis()).unwrap_or(0);
                let slot = slot + (now.0 + late - slot).div_euclid(step) * step;
                let result = tokio::select! {
                    () = me.shutdown.cancelled() => None,
                    r = crate::probes::check(&spec, fam) => Some(r),
                };
                let unknown = result
                    .as_ref()
                    .is_some_and(|r| r.outcome == CheckOutcome::Unknown);
                if let Some(result) = result {
                    let f = Finished {
                        id,
                        slot,
                        started,
                        result,
                    };
                    let _ = tokio::task::spawn_blocking(move || store(f)).await;
                }
                if let Some(k) = me.keys().get_mut(&(id, fam)) {
                    k.running = false;
                    k.done = Some(slot);
                    k.unknown = if unknown { k.unknown + 1 } else { 0 };
                }
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checks_are_spread_and_each_slot_runs_once() {
        let step = 60_000;
        let base = 1_700_000_040_000 / step * step;
        let mut starts = Vec::new();
        for id in 1..=8 {
            let k = Key {
                done: Some(base - step),
                ..Key::default()
            };
            let at = (0..60)
                .map(|s| base + s * 1000)
                .find(|t| k.due(id, Family::V4, 60, *t).is_some())
                .unwrap();
            assert_eq!(k.due(id, Family::V4, 60, at), Some(base));
            assert!(at - base <= 31_000, "within the first half");
            starts.push(at);
        }
        starts.sort_unstable();
        starts.dedup();
        assert!(starts.len() >= 7, "spread: {starts:?}");

        // Done for this slot, running, or not measurable: not started.
        let late = base + 59_000;
        let done = Key {
            done: Some(base),
            ..Key::default()
        };
        assert_eq!(done.due(1, Family::V4, 60, late), None);
        let slow = |ago: i64| Key {
            done: Some(base - ago * step),
            unknown: UNKNOWN_RUN,
            ..Key::default()
        };
        assert_eq!(slow(4).due(1, Family::V6, 60, late), None);
        assert_eq!(slow(5).due(1, Family::V6, 60, late), Some(base));
        // A new monitor runs within seconds, not after a full interval.
        let new = Key {
            first_seen: base + 40_000,
            ..Key::default()
        };
        assert!(new.due(3, Family::V4, 3600, base + 44_000).is_some());
    }

    #[tokio::test]
    async fn more_checks_than_run_at_once_keep_every_slot() {
        // 60 monitors of ten seconds, looked at every five seconds like the
        // service does; only eight run at the same time.
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = l.local_addr().unwrap().port();
        tokio::spawn(async move { while l.accept().await.is_ok() {} });
        let r = Runner::new(CancellationToken::new());
        let got: Arc<Mutex<HashMap<i64, Vec<i64>>>> = Arc::default();
        let base = 1_700_000_000_000;
        for tick in 0..10 {
            let items = (1..=60)
                .map(|id| Item {
                    id,
                    interval_s: 10,
                    families: Families::V4,
                    spec: TargetSpec {
                        protocol: crate::probes::Protocol::Tcp,
                        host: "127.0.0.1".into(),
                        port: Some(port),
                        path: None,
                        expect: None,
                        timeout: std::time::Duration::from_millis(500),
                        options: Default::default(),
                    },
                })
                .collect();
            let got = got.clone();
            r.start(items, UnixMillis(base + 765 + tick * 5000), move |f| {
                got.lock().unwrap().entry(f.id).or_default().push(f.slot)
            });
            tokio::time::sleep(std::time::Duration::from_millis(400)).await;
        }
        let got = got.lock().unwrap();
        assert_eq!(got.len(), 60);
        for (id, slots) in got.iter() {
            assert!(slots.len() >= 4, "{id}: {slots:?}");
            assert!(
                slots.windows(2).all(|w| w[1] - w[0] == 10_000),
                "{id}: {slots:?}"
            );
        }
    }

    #[tokio::test]
    async fn slow_checks_do_not_starve_the_others() {
        // Ten silent destinations and one that answers; eight permits.
        let silent = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = silent.local_addr().unwrap().port();
        let item = |id: i64, expect: Option<&str>| Item {
            id,
            interval_s: 10,
            families: Families::V4,
            spec: TargetSpec {
                protocol: crate::probes::Protocol::Tcp,
                host: "127.0.0.1".into(),
                port: Some(port),
                path: None,
                expect: expect.map(Into::into),
                timeout: std::time::Duration::from_millis(300),
                options: Default::default(),
            },
        };
        let r = Runner::new(CancellationToken::new());
        let got: Arc<Mutex<Vec<i64>>> = Arc::default();
        let base = 1_700_000_000_000;
        for tick in 0..4 {
            let items = (1..=11)
                .map(|id| item(id, (id < 11).then_some("never")))
                .collect();
            let got = got.clone();
            r.start(items, UnixMillis(base + tick * 3000), move |f| {
                got.lock().unwrap().push(f.id)
            });
            tokio::time::sleep(std::time::Duration::from_millis(450)).await;
        }
        let ids: std::collections::HashSet<i64> = got.lock().unwrap().iter().copied().collect();
        assert_eq!(ids.len(), 11, "{ids:?}");
    }
}
