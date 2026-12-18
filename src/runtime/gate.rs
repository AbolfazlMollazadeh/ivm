//! Fair admission gate. Bounds concurrent runs and, when a slot frees, admits
//! the waiting job that was admitted least recently (ties go to the earliest
//! arrival). Under sustained overload this degrades to round-robin, so no job
//! can be starved by jobs that happen to queue earlier.

use std::sync::{Arc, Mutex, PoisonError};
use tokio::sync::oneshot;

struct Waiter {
    last_admitted: u64,
    arrival: u64,
    tx: oneshot::Sender<Permit>,
}

struct State {
    available: usize,
    waiters: Vec<Waiter>,
    arrivals: u64,
    admissions: u64,
}

#[derive(Clone)]
pub struct FairGate {
    state: Arc<Mutex<State>>,
}

/// Held while a job runs. Dropping it admits the next waiter.
pub struct Permit {
    gate: Option<FairGate>,
    /// Monotonic admission sequence number, used as the job's new
    /// `last_admitted` value.
    pub sequence: u64,
}

impl Drop for Permit {
    fn drop(&mut self) {
        if let Some(g) = self.gate.take() {
            g.release();
        }
    }
}

impl FairGate {
    pub fn new(capacity: usize) -> Self {
        Self {
            state: Arc::new(Mutex::new(State {
                available: capacity.max(1),
                waiters: Vec::new(),
                arrivals: 0,
                admissions: 0,
            })),
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Wait for admission. Cancel-safe: dropping the future forfeits the place
    /// in line and any permit already sent is returned to the gate.
    pub async fn acquire(&self, last_admitted: u64) -> Permit {
        let rx = {
            let mut s = self.lock();
            if s.available > 0 && s.waiters.is_empty() {
                s.available -= 1;
                s.admissions += 1;
                return Permit {
                    gate: Some(self.clone()),
                    sequence: s.admissions,
                };
            }
            let (tx, rx) = oneshot::channel();
            s.arrivals += 1;
            let arrival = s.arrivals;
            s.waiters.push(Waiter {
                last_admitted,
                arrival,
                tx,
            });
            rx
        };
        match rx.await {
            Ok(p) => p,
            // The gate only drops senders when handing permits over; a closed
            // channel cannot occur while `self` is alive.
            Err(_) => std::future::pending().await,
        }
    }

    fn release(&self) {
        let mut s = self.lock();
        loop {
            let Some(i) = s
                .waiters
                .iter()
                .enumerate()
                .min_by_key(|(_, w)| (w.last_admitted, w.arrival))
                .map(|(i, _)| i)
            else {
                s.available += 1;
                return;
            };
            let w = s.waiters.swap_remove(i);
            if w.tx.is_closed() {
                continue;
            }
            s.admissions += 1;
            let permit = Permit {
                gate: Some(self.clone()),
                sequence: s.admissions,
            };
            match w.tx.send(permit) {
                Ok(()) => return,
                Err(mut p) => {
                    // Receiver vanished between the check and the send:
                    // disarm so dropping it does not re-enter this lock.
                    p.gate = None;
                    continue;
                }
            }
        }
    }

    #[cfg(test)]
    pub fn available(&self) -> usize {
        self.lock().available
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[tokio::test(start_paused = true)]
    async fn least_recently_admitted_goes_first() {
        let g = FairGate::new(1);
        let held = g.acquire(0).await;
        let order = Arc::new(Mutex::new(Vec::new()));
        let mut hs = Vec::new();
        // Arrives first but was admitted recently (sequence 5).
        for (name, last) in [("recent", 5u64), ("never", 0u64), ("older", 2u64)] {
            let g = g.clone();
            let order = order.clone();
            hs.push(tokio::spawn(async move {
                let _p = g.acquire(last).await;
                order.lock().unwrap().push(name);
                tokio::time::sleep(Duration::from_millis(1)).await;
            }));
            tokio::task::yield_now().await;
        }
        drop(held);
        for h in hs {
            h.await.unwrap();
        }
        assert_eq!(*order.lock().unwrap(), vec!["never", "older", "recent"]);
        assert_eq!(g.available(), 1);
    }

    #[tokio::test(start_paused = true)]
    async fn cancelled_waiter_does_not_leak_capacity() {
        let g = FairGate::new(1);
        let held = g.acquire(0).await;
        let g2 = g.clone();
        let waiter = tokio::spawn(async move { g2.acquire(0).await });
        tokio::task::yield_now().await;
        waiter.abort();
        let _ = waiter.await;
        drop(held);
        assert_eq!(g.available(), 1);
        let _again = g.acquire(0).await;
        assert_eq!(g.available(), 0);
    }
}
