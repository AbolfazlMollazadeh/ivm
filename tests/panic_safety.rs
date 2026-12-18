//! Panic and stderr-pressure tests. Require `--features test-hooks`, which
//! compiles deliberately misbehaving jobs into the test binary only.
#![cfg(feature = "test-hooks")]
#![allow(clippy::unwrap_used)]

mod common;
use common::*;
use std::io::Read;
use std::process::Stdio;
use std::time::Duration;

#[test]
fn panicking_job_is_contained_and_redacted() {
    let env = Env::init();
    let mut child = env
        .ivm()
        .arg("run")
        .env("IVM_TEST_PANIC_JOB", "1")
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    std::thread::sleep(Duration::from_millis(1_500));
    sigterm(&child);
    let status = wait_bounded(&mut child, Duration::from_secs(5));
    let mut err = String::new();
    child
        .stderr
        .take()
        .unwrap()
        .read_to_string(&mut err)
        .unwrap();
    assert!(status.success(), "{status:?}: {err}");
    assert!(err.contains("panic"), "{err}");
    assert!(
        !err.contains("CANARY-PANIC-SECRET-1234"),
        "secret leaked: {err}"
    );
    // Collection kept working beside the panicking job.
    let (code, v) = status_json(&env);
    assert_eq!(code, 0, "{v}");
}

#[test]
fn full_stderr_pipe_cannot_hang_the_engine() {
    // stderr is a pipe nobody reads: it fills after ~64 KiB and blocks writers.
    let env = Env::init();
    let mut child = env
        .ivm()
        .arg("run")
        .env("IVM_TEST_PANIC_JOB", "1")
        .env("IVM_TEST_LOG_FLOOD", "1")
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    std::thread::sleep(Duration::from_millis(3_000));
    // Collection still progressed while stderr was blocked.
    let (code, v) = status_json(&env);
    assert_eq!(code, 0, "{v}");
    sigterm(&child);
    // Bounded: log flush on exit waits at most ~1 s, runtime shutdown 2 s.
    let status = wait_bounded(&mut child, Duration::from_secs(8));
    assert!(status.code().is_some(), "{status:?}");
    drop(child.stderr.take());
}

#[test]
fn closed_stderr_cannot_crash_or_hang_the_engine() {
    let env = Env::init();
    let mut child = env
        .ivm()
        .arg("run")
        .env("IVM_TEST_PANIC_JOB", "1")
        .env("IVM_TEST_LOG_FLOOD", "1")
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    drop(child.stderr.take()); // reader gone: writes fail with EPIPE
    std::thread::sleep(Duration::from_millis(2_000));
    assert!(
        child.try_wait().unwrap().is_none(),
        "engine died with closed stderr"
    );
    let (code, v) = status_json(&env);
    assert_eq!(code, 0, "{v}");
    sigterm(&child);
    let status = wait_bounded(&mut child, Duration::from_secs(8));
    assert!(status.success(), "{status:?}");
}
