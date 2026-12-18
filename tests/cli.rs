#![allow(clippy::unwrap_used)]
//! End-to-end tests of the real `ivm` binary (Phase 1 exit tests).

mod common;
use common::*;
use std::process::Stdio;
use std::time::Duration;

#[test]
fn status_before_first_sample_reports_missing_not_zero() {
    let env = Env::init();
    let (code, v) = status_json(&env);
    assert_eq!(code, 4, "{v}");
    assert_eq!(v["state"], "degraded");
    assert_eq!(v["uptime"]["freshness"], "missing");
    assert_eq!(v["uptime"]["missing_reason"], "not_yet_collected");
    assert!(v["uptime"]["value"].is_null());
}

#[test]
fn real_uptime_survives_restart() {
    let env = Env::init();
    let out = env.ivm().arg("collect-once").output().unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    // A separate process (a "restart") reads the persisted observation.
    let (code, v) = status_json(&env);
    assert_eq!(code, 0, "{v}");
    let stored = v["uptime"]["value"].as_f64().unwrap();
    let real: f64 = std::fs::read_to_string("/proc/uptime")
        .unwrap()
        .split_whitespace()
        .next()
        .unwrap()
        .parse()
        .unwrap();
    assert!(
        stored > 0.0 && stored <= real,
        "stored {stored} vs real {real}"
    );
    assert!(real - stored < 60.0);
    assert_eq!(v["uptime"]["freshness"], "fresh");
    assert_eq!(v["uptime"]["source"], "/proc/uptime");
}

#[test]
fn engine_collects_and_stops_on_sigterm() {
    let env = Env::init();
    let mut child = env
        .ivm()
        .arg("run")
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    std::thread::sleep(Duration::from_millis(2_600));
    sigterm(&child);
    let status = wait_bounded(&mut child, Duration::from_secs(5));
    let mut err = String::new();
    std::io::Read::read_to_string(child.stderr.as_mut().unwrap(), &mut err).unwrap();
    assert!(status.success(), "exit {status:?}: {err}");
    assert!(
        err.contains("engine started") && err.contains("scheduler stopped"),
        "{err}"
    );
    let (code, v) = status_json(&env);
    assert_eq!(code, 0, "{v}");
    // Two or three samples in 2.6 s at a 1 s interval; verify via the DB.
    let db = rusqlite_count(&env);
    assert!((2..=4).contains(&db), "observations: {db}");
}

fn rusqlite_count(env: &Env) -> i64 {
    // Count through the library's read-only path to avoid a second SQL dep.
    let cfg = ivm::config::Config::load(&env.config).unwrap();
    let db =
        ivm::storage::Db::open(&cfg.database_path(), ivm::storage::OpenMode::ReadOnly).unwrap();
    db.count_observations("host.uptime").unwrap()
}

#[test]
fn second_engine_start_repeats_safely() {
    let env = Env::init();
    for _ in 0..2 {
        let mut child = env
            .ivm()
            .arg("run")
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        std::thread::sleep(Duration::from_millis(1_200));
        sigterm(&child);
        assert!(wait_bounded(&mut child, Duration::from_secs(5)).success());
    }
    assert!(rusqlite_count(&env) >= 2);
}

#[test]
fn invalid_config_is_rejected_with_exit_2() {
    let env = Env::init();
    std::fs::write(
        &env.config,
        "[observer]\nid = \"m\"\nlabel = \"M\"\nunknown_key = 1\n",
    )
    .unwrap();
    for args in [vec!["config", "check"], vec!["status"], vec!["run"]] {
        let out = env.ivm().args(&args).output().unwrap();
        assert_eq!(out.status.code(), Some(2), "{args:?}");
        assert!(
            String::from_utf8_lossy(&out.stderr).contains("invalid"),
            "{args:?}"
        );
    }
}

#[test]
fn missing_config_points_to_init() {
    let dir = tempfile::tempdir().unwrap();
    let out = cmd(&dir.path().join("absent.toml"))
        .arg("status")
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&out.stderr).contains("ivm init"));
}

#[test]
fn invalid_inherited_environment_is_rejected() {
    let env = Env::init();
    let mut c = std::process::Command::new(BIN);
    c.arg("status").env("IVM_CONFIG", "relative/config.toml");
    let out = c.output().unwrap();
    assert_eq!(out.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&out.stderr).contains("IVM_CONFIG"));

    let out = env
        .ivm()
        .arg("status")
        .env("IVM_LOG", "chatty")
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&out.stderr).contains("IVM_LOG"));

    // IVM_CONFIG is honoured when valid.
    let mut c = std::process::Command::new(BIN);
    c.args(["config", "check"])
        .env("IVM_CONFIG", &env.config)
        .env_remove("IVM_LOG");
    assert!(c.output().unwrap().status.success());
}

#[test]
fn missing_master_key_blocks_engine_with_exit_5() {
    let env = Env::init();
    let cfg = ivm::config::Config::load(&env.config).unwrap();
    std::fs::remove_file(cfg.key_path()).unwrap();
    let out = env.ivm().arg("run").output().unwrap();
    assert_eq!(out.status.code(), Some(5));
    assert!(String::from_utf8_lossy(&out.stderr).contains("master key"));
}

#[test]
fn uninitialized_database_reports_exit_3_in_json() {
    let env = Env::init();
    let cfg = ivm::config::Config::load(&env.config).unwrap();
    std::fs::remove_file(cfg.database_path()).unwrap();
    let (code, v) = status_json(&env);
    assert_eq!(code, 3);
    assert_eq!(v["state"], "error");
    assert!(v["error"].as_str().unwrap().contains("ivm init"));
}

#[test]
fn status_survives_closed_stdout() {
    let env = Env::init();
    let mut child = env
        .ivm()
        .arg("status")
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    drop(child.stdout.take());
    let s = wait_bounded(&mut child, Duration::from_secs(5));
    // Degraded (4) because no sample exists; crucially, no panic (101).
    assert_eq!(s.code(), Some(4));
}
