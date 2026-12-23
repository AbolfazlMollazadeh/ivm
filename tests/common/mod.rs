#![allow(dead_code)]

use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output};
use std::time::{Duration, Instant};

pub const BIN: &str = env!("CARGO_BIN_EXE_ivm");

pub struct Env {
    pub dir: tempfile::TempDir,
    pub config: PathBuf,
}

impl Env {
    /// `ivm init` into a temporary directory, then set a 1 s interval.
    pub fn init() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let config = dir.path().join("etc/config.toml");
        let out = cmd(&config)
            .args(["init", "--state-dir"])
            .arg(dir.path().join("state"))
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "init failed: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        let text = std::fs::read_to_string(&config).unwrap();
        let text = text
            .replace("host_interval_secs = 10", "host_interval_secs = 1")
            .replace("host_deadline_ms = 2000", "host_deadline_ms = 500")
            // Tests never contact public servers.
            .replace("[collection]", "[collection]\ndefault_monitors = false")
            .replace("shutdown_grace_ms = 5000", "shutdown_grace_ms = 500");
        std::fs::write(&config, text).unwrap();
        Self { dir, config }
    }

    pub fn ivm(&self) -> Command {
        cmd(&self.config)
    }
}

pub fn cmd(config: &Path) -> Command {
    let mut c = Command::new(BIN);
    c.arg("--config").arg(config);
    c.env_remove("IVM_CONFIG").env_remove("IVM_LOG");
    c
}

pub fn status_json(env: &Env) -> (i32, serde_json::Value) {
    let out: Output = env.ivm().args(["status", "--json"]).output().unwrap();
    let v: serde_json::Value = serde_json::from_slice(&out.stdout)
        .unwrap_or_else(|e| panic!("bad json ({e}): {}", String::from_utf8_lossy(&out.stdout)));
    (out.status.code().unwrap_or(-1), v)
}

pub fn sigterm(child: &Child) {
    let ok = Command::new("kill")
        .args(["-TERM", &child.id().to_string()])
        .status()
        .unwrap();
    assert!(ok.success());
}

/// Wait for exit, failing the test if it takes longer than `limit`.
pub fn wait_bounded(child: &mut Child, limit: Duration) -> std::process::ExitStatus {
    let t0 = Instant::now();
    loop {
        if let Some(s) = child.try_wait().unwrap() {
            return s;
        }
        if t0.elapsed() > limit {
            let _ = child.kill();
            panic!("process did not exit within {limit:?}");
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}
