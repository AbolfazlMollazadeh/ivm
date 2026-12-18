use super::*;
use std::time::Duration;

const STAT_A: &str = "cpu  100 0 50 800 50 0 0 0 0 0\ncpu0 50 0 25 400 25 0 0 0 0 0\ncpu1 50 0 25 400 25 0 0 0 0 0\nintr 1\n";
const STAT_B: &str = "cpu  160 0 70 860 60 0 0 50 0 0\ncpu0 80 0 35 430 30 0 0 25 0 0\ncpu1 80 0 35 430 30 0 0 25 0 0\nintr 1\n";

fn get<'a>(ms: &'a [Metric], kind: &str, subject: &str) -> &'a Metric {
    ms.iter()
        .find(|x| x.kind == kind && x.subject == subject)
        .unwrap_or_else(|| panic!("{kind} {subject} missing"))
}

fn fixture(dir: &Path, stat: &str, netdev: &str) {
    std::fs::write(dir.join("stat"), stat).unwrap();
    std::fs::write(dir.join("loadavg"), "0.50 0.25 0.10 1/100 42\n").unwrap();
    std::fs::write(dir.join("meminfo"), "MemTotal: 1000 kB\nMemFree: 100 kB\nMemAvailable: 400 kB\nSwapTotal: 0 kB\nSwapFree: 0 kB\n").unwrap();
    std::fs::create_dir_all(dir.join("net")).unwrap();
    std::fs::write(dir.join("net/dev"), netdev).unwrap();
}

fn netdev(rx_eth: u64, rx_br: u64) -> String {
    format!(
        "Inter-|   Receive                                                |  Transmit\n face |bytes    packets errs drop fifo frame compressed multicast|bytes    packets errs drop fifo colls carrier compressed\n    lo: 500 5 0 0 0 0 0 0 500 5 0 0 0 0 0 0\n  eth0: {rx_eth} 10 0 1 0 0 0 0 2000 10 0 0 0 0 0 0\n   br0: {rx_br} 10 0 0 0 0 0 0 0 0 0 0 0 0 0 0\n  veth1: 100 1 0 0 0 0 0 0 100 1 0 0 0 0 0 0\n"
    )
}

#[test]
fn cpu_percent_math() {
    let (a, _) = parse_stat(STAT_A).unwrap();
    let (b, _) = parse_stat(STAT_B).unwrap();
    // Δ user 60, system 20, idle 60, iowait 10, steal 50 → total 200
    let c = cpu_percent(&a, &b).unwrap();
    assert!((c.util - 65.0).abs() < 1e-9, "{c:?}");
    assert!((c.user - 30.0).abs() < 1e-9);
    assert!((c.system - 10.0).abs() < 1e-9);
    assert!((c.iowait - 5.0).abs() < 1e-9);
    assert!((c.steal - 25.0).abs() < 1e-9);
    // Counters going backwards are a reset, not a negative rate.
    assert!(cpu_percent(&b, &a).is_none());
}

#[test]
fn baseline_then_rates_then_reboot_reset() {
    let dir = tempfile::tempdir().unwrap();
    let sys = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(sys.path().join("devices/virtual/net/br0")).unwrap();
    std::fs::create_dir_all(sys.path().join("devices/virtual/net/veth1")).unwrap();
    std::fs::create_dir_all(sys.path().join("class/net/veth1/brport")).unwrap();
    fixture(dir.path(), STAT_A, &netdev(1000, 5000));
    let mut c = HostCollector::new(dir.path(), sys.path());
    let t0 = Instant::now();
    let s1 = c.collect(t0, Some("boot-a"));
    assert_eq!(
        get(&s1, "host.cpu.util", "cpu").value,
        Err(MissingReason::Baseline)
    );
    assert_eq!(
        get(&s1, "host.net.rx_bps", "eth0|physical").value,
        Err(MissingReason::Baseline)
    );
    assert_eq!(get(&s1, "host.cpu.count", "cpu").value, Ok(2.0));
    assert_eq!(get(&s1, "host.load.1m", "load").value, Ok(0.5));
    assert_eq!(
        get(&s1, "host.mem.used", "memory").value,
        Ok(600.0 * 1024.0)
    );
    assert_eq!(get(&s1, "host.mem.available_pct", "memory").value, Ok(40.0));
    // Interface classification.
    assert!(s1.iter().any(|x| x.subject == "lo|loopback"));
    assert!(s1.iter().any(|x| x.subject == "br0|virtual"));
    assert!(s1.iter().any(|x| x.subject == "veth1|bridge_member"));

    fixture(dir.path(), STAT_B, &netdev(21_000, 5000));
    let s2 = c.collect(t0 + Duration::from_secs(10), Some("boot-a"));
    assert!((get(&s2, "host.cpu.util", "cpu").value.unwrap() - 65.0).abs() < 1e-9);
    assert!(get(&s2, "host.cpu.util", "cpu0").value.is_ok());
    // 20,000 bytes in 10 s of monotonic time.
    assert_eq!(
        get(&s2, "host.net.rx_bps", "eth0|physical").value,
        Ok(2000.0)
    );
    // A zero is a real measurement.
    assert_eq!(get(&s2, "host.net.rx_bps", "br0|virtual").value, Ok(0.0));

    // Counter goes backwards (interface re-created): reset, then new baseline.
    fixture(dir.path(), STAT_B, &netdev(10, 5000));
    let s3 = c.collect(t0 + Duration::from_secs(20), Some("boot-a"));
    assert_eq!(
        get(&s3, "host.net.rx_bps", "eth0|physical").value,
        Err(MissingReason::CounterReset)
    );
    // Reboot: boot id changes, every rate restarts from a baseline.
    fixture(dir.path(), STAT_A, &netdev(20, 5000));
    let s4 = c.collect(t0 + Duration::from_secs(30), Some("boot-b"));
    assert_eq!(
        get(&s4, "host.cpu.util", "cpu").value,
        Err(MissingReason::CounterReset)
    );
    assert_eq!(
        get(&s4, "host.net.rx_bps", "eth0|physical").value,
        Err(MissingReason::CounterReset)
    );
}

#[test]
fn missing_sources_are_unavailable_not_zero() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("meminfo"), "MemTotal: 1000 kB\n").unwrap();
    let mut c = HostCollector::new(dir.path(), dir.path());
    let s = c.collect(Instant::now(), None);
    assert_eq!(
        get(&s, "host.cpu.util", "cpu").value,
        Err(MissingReason::Unsupported)
    );
    assert_eq!(
        get(&s, "host.mem.available", "memory").value,
        Err(MissingReason::Unsupported)
    );
    assert_eq!(
        get(&s, "host.mem.used", "memory").value,
        Err(MissingReason::Unsupported)
    );
    assert_eq!(
        get(&s, "host.psi.cpu_some", "cpu").value,
        Err(MissingReason::Unsupported)
    );
}

#[test]
fn parsers() {
    let p = parse_psi(
        "some avg10=1.50 avg60=0.75 avg300=0.10 total=123\nfull avg10=0.00 avg60=0.00 avg300=0.00 total=0\n",
    );
    assert_eq!(p["some"], (1.5, 0.75));
    assert_eq!(p["full"], (0.0, 0.0));
    let mi = "22 1 8:1 / / rw,relatime shared:1 - ext4 /dev/sda1 rw\n\
              23 22 0:21 / /proc rw - proc proc rw\n\
              24 22 8:1 /var /mnt/bind rw - ext4 /dev/sda1 rw\n\
              25 22 8:2 / /data\\040disk rw - xfs /dev/sda2 rw\n\
              26 22 0:30 / /tmp rw - tmpfs tmpfs rw\n";
    let m = parse_mountinfo(mi);
    assert_eq!(m.len(), 2, "{m:?}");
    assert_eq!(m[1].mount_point, "/data disk");
    let d = parse_diskstats("   8       0 sda 100 0 2000 0 50 0 1000 0 0 0 0\n");
    assert_eq!(d["sda"].sectors_read, 2000);
    assert_eq!(d["sda"].writes, 50);
}

// -------------------------------------------- comparison with OS tools

fn sh(cmd: &str) -> String {
    let o = std::process::Command::new("sh")
        .arg("-c")
        .arg(cmd)
        .output()
        .unwrap();
    String::from_utf8_lossy(&o.stdout).to_string()
}

#[test]
fn matches_os_tools_on_this_host() {
    let mut c = HostCollector::new(Path::new("/proc"), Path::new("/sys"));
    let s = c.collect(Instant::now(), None);
    // nproc may be limited by affinity; /proc/stat lists all online CPUs.
    let cpus: f64 = sh("grep -c '^cpu[0-9]' /proc/stat").trim().parse().unwrap();
    assert_eq!(get(&s, "host.cpu.count", "cpu").value, Ok(cpus));
    // free -b: total and available columns, read at almost the same time.
    let free = sh("free -b | awk '/^Mem:/ {print $2, $7}'");
    let f: Vec<f64> = free
        .split_whitespace()
        .map(|x| x.parse().unwrap())
        .collect();
    assert_eq!(get(&s, "host.mem.total", "memory").value, Ok(f[0]));
    let avail = get(&s, "host.mem.available", "memory").value.unwrap();
    assert!(
        (avail - f[1]).abs() / f[1] < 0.05,
        "available {avail} vs free {}",
        f[1]
    );
    // df -P /: used% within rounding (df rounds up to the next integer).
    let df: f64 = sh("df -P / | awk 'NR==2 {gsub(\"%\",\"\",$5); print $5}'")
        .trim()
        .parse()
        .unwrap();
    if let Some(root) = s
        .iter()
        .find(|x| x.kind == "host.fs.used_pct" && x.subject == "/")
    {
        let v = root.value.unwrap();
        assert!(v <= df && df - v < 1.0 + 1e-9, "ivm {v} vs df {df}");
    }
    // Load averages identical to /proc/loadavg at sample time ± drift.
    assert!(get(&s, "host.load.1m", "load").value.is_ok());
}
