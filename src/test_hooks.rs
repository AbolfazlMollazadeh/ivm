//! Test-only jobs, compiled only with `--features test-hooks`. Release builds
//! never include this module.

use crate::domain::TaskId;
use crate::runtime::{JobFn, JobSpec, Scheduler};
use std::sync::Arc;
use std::time::Duration;

/// `IVM_TEST_PANIC_JOB=1` adds a job that panics every 200 ms with a payload
/// containing a synthetic secret canary, to prove containment and redaction.
/// `IVM_TEST_LOG_FLOOD=1` adds a job that logs 2,000 lines every 100 ms.
pub fn add_jobs(s: &mut Scheduler) {
    if std::env::var_os("IVM_TEST_PANIC_JOB").is_some() {
        let run: JobFn = Arc::new(|_ctx| {
            Box::pin(async {
                panic!("synthetic panic token=CANARY-PANIC-SECRET-1234");
            })
        });
        s.add(JobSpec {
            id: TaskId::new("test.panic").expect("static"),
            interval: Duration::from_millis(200),
            offset: Duration::from_millis(50),
            deadline: Duration::from_millis(100),
            run,
        });
    }
    if std::env::var_os("IVM_TEST_LOG_FLOOD").is_some() {
        let run: JobFn = Arc::new(|_ctx| {
            Box::pin(async {
                for i in 0..2_000 {
                    tracing::warn!(
                        i,
                        "synthetic log flood line with padding ............................................"
                    );
                    // Jobs of the engine give their thread back; without this
                    // two floods can hold both threads past the shutdown.
                    if i % 50 == 49 {
                        tokio::task::yield_now().await;
                    }
                }
                Ok(())
            })
        });
        s.add(JobSpec {
            id: TaskId::new("test.flood").expect("static"),
            interval: Duration::from_millis(100),
            offset: Duration::from_millis(10),
            deadline: Duration::from_millis(90),
            run,
        });
    }
}
