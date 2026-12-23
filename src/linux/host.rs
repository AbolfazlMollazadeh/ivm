//! Host resource collection from procfs/sysfs (M01).
//!
//! Sources and calculations (documented for the operator):
//! * CPU: `/proc/stat` jiffy counters. Utilization over an interval is
//!   `100 * (Δtotal - Δidle - Δiowait) / Δtotal`, where total is
//!   user+nice+system+idle+iowait+irq+softirq+steal (guest time is already
//!   included in user/nice). user% = (user+nice), system% = (system+irq+
//!   softirq), plus iowait% and steal%. Per core the same.
//! * Load: `/proc/loadavg` (1, 5, 15 min). Visible CPUs: `cpuN` lines.
//! * Memory: `/proc/meminfo`. Used = MemTotal - MemAvailable. Available is
//!   reported as-is (it is not "free" memory). Without MemAvailable the
//!   value is unavailable, never estimated.
//! * Filesystems: `/proc/self/mountinfo` + statvfs; one entry per device.
//! * Block devices: `/proc/diskstats` (sectors are 512 bytes by kernel ABI).
//! * Network: `/proc/net/dev`; virtual if `/sys/devices/virtual/net/<if>`
//!   exists; bridge members have `/sys/class/net/<if>/brport`.
//! * Pressure: `/proc/pressure/{cpu,memory,io}` (PSI), avg10/avg60.
//!
//! Rates are counter deltas divided by elapsed monotonic time. The first
//! reading is a baseline. A smaller counter, a changed boot id or a changed
//! device identity starts a new baseline instead of producing a rate.

pub mod stack;

use super::read_small;
use crate::domain::{MissingReason, Unit};
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::time::Instant;

/// One collected value (or the reason it is missing).
#[derive(Debug, Clone, PartialEq)]
pub struct Metric {
    pub kind: &'static str,
    pub subject: String,
    pub unit: Unit,
    pub value: Result<f64, MissingReason>,
    pub source: &'static str,
}

fn m(
    kind: &'static str,
    subject: impl Into<String>,
    unit: Unit,
    value: Result<f64, MissingReason>,
    source: &'static str,
) -> Metric {
    Metric {
        kind,
        subject: subject.into(),
        unit,
        value,
        source,
    }
}

fn io_reason(e: &std::io::Error) -> MissingReason {
    match e.kind() {
        std::io::ErrorKind::NotFound => MissingReason::Unsupported,
        std::io::ErrorKind::PermissionDenied => MissingReason::PermissionDenied,
        _ => MissingReason::CollectorFailed,
    }
}

// ------------------------------------------------------------------ parsing

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct CpuTimes {
    pub user: u64,
    pub nice: u64,
    pub system: u64,
    pub idle: u64,
    pub iowait: u64,
    pub irq: u64,
    pub softirq: u64,
    pub steal: u64,
}

impl CpuTimes {
    pub fn total(&self) -> u64 {
        self.user
            + self.nice
            + self.system
            + self.idle
            + self.iowait
            + self.irq
            + self.softirq
            + self.steal
    }
}

/// Parse `/proc/stat` into the aggregate and per-core counters.
pub fn parse_stat(text: &str) -> Option<(CpuTimes, BTreeMap<u32, CpuTimes>)> {
    let mut total = None;
    let mut cores = BTreeMap::new();
    for line in text.lines() {
        let mut f = line.split_ascii_whitespace();
        let Some(name) = f.next() else { continue };
        if !name.starts_with("cpu") {
            continue;
        }
        let v: Vec<u64> = f.take(8).map(|x| x.parse().unwrap_or(0)).collect();
        if v.len() < 4 {
            return None;
        }
        let g = |i: usize| v.get(i).copied().unwrap_or(0);
        let t = CpuTimes {
            user: g(0),
            nice: g(1),
            system: g(2),
            idle: g(3),
            iowait: g(4),
            irq: g(5),
            softirq: g(6),
            steal: g(7),
        };
        if name == "cpu" {
            total = Some(t);
        } else if let Ok(n) = name[3..].parse::<u32>() {
            cores.insert(n, t);
        }
    }
    total.map(|t| (t, cores))
}

/// Percentages between two readings. `None` if a counter went backwards
/// (reset) or no time elapsed.
pub fn cpu_percent(prev: &CpuTimes, cur: &CpuTimes) -> Option<CpuPercent> {
    let d = |a: u64, b: u64| b.checked_sub(a);
    let user = d(prev.user, cur.user)? + d(prev.nice, cur.nice)?;
    let system =
        d(prev.system, cur.system)? + d(prev.irq, cur.irq)? + d(prev.softirq, cur.softirq)?;
    let idle = d(prev.idle, cur.idle)?;
    let iowait = d(prev.iowait, cur.iowait)?;
    let steal = d(prev.steal, cur.steal)?;
    let total = user + system + idle + iowait + steal;
    if total == 0 {
        return None;
    }
    let p = |x: u64| 100.0 * x as f64 / total as f64;
    Some(CpuPercent {
        util: p(total - idle - iowait),
        user: p(user),
        system: p(system),
        iowait: p(iowait),
        steal: p(steal),
    })
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CpuPercent {
    pub util: f64,
    pub user: f64,
    pub system: f64,
    pub iowait: f64,
    pub steal: f64,
}

pub fn parse_meminfo(text: &str) -> HashMap<String, u64> {
    text.lines()
        .filter_map(|l| {
            let (k, rest) = l.split_once(':')?;
            let mut it = rest.split_ascii_whitespace();
            let n: u64 = it.next()?.parse().ok()?;
            let mult = match it.next() {
                Some("kB") => 1024,
                None => 1,
                Some(_) => return None,
            };
            Some((k.to_string(), n * mult))
        })
        .collect()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NetDev {
    pub rx_bytes: u64,
    pub rx_packets: u64,
    pub rx_errs: u64,
    pub rx_drop: u64,
    pub tx_bytes: u64,
    pub tx_packets: u64,
    pub tx_errs: u64,
    pub tx_drop: u64,
}

pub fn parse_net_dev(text: &str) -> BTreeMap<String, NetDev> {
    text.lines()
        .skip(2)
        .filter_map(|l| {
            let (name, rest) = l.split_once(':')?;
            let v: Vec<u64> = rest
                .split_ascii_whitespace()
                .map(|x| x.parse().unwrap_or(0))
                .collect();
            if v.len() < 16 {
                return None;
            }
            Some((
                name.trim().to_string(),
                NetDev {
                    rx_bytes: v[0],
                    rx_packets: v[1],
                    rx_errs: v[2],
                    rx_drop: v[3],
                    tx_bytes: v[8],
                    tx_packets: v[9],
                    tx_errs: v[10],
                    tx_drop: v[11],
                },
            ))
        })
        .collect()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiskStat {
    pub dev: (u32, u32),
    pub reads: u64,
    pub sectors_read: u64,
    pub writes: u64,
    pub sectors_written: u64,
}

pub fn parse_diskstats(text: &str) -> BTreeMap<String, DiskStat> {
    text.lines()
        .filter_map(|l| {
            let f: Vec<&str> = l.split_ascii_whitespace().collect();
            if f.len() < 10 {
                return None;
            }
            let n = |i: usize| f[i].parse::<u64>().ok();
            Some((
                f[2].to_string(),
                DiskStat {
                    dev: (f[0].parse().ok()?, f[1].parse().ok()?),
                    reads: n(3)?,
                    sectors_read: n(5)?,
                    writes: n(7)?,
                    sectors_written: n(9)?,
                },
            ))
        })
        .collect()
}

/// PSI line: `some avg10=1.23 avg60=0.50 avg300=0.10 total=12345`.
pub fn parse_psi(text: &str) -> HashMap<&'static str, (f64, f64)> {
    let mut out = HashMap::new();
    for line in text.lines() {
        let mut it = line.split_ascii_whitespace();
        let kind = match it.next() {
            Some("some") => "some",
            Some("full") => "full",
            _ => continue,
        };
        let mut a10 = None;
        let mut a60 = None;
        for kv in it {
            if let Some(v) = kv.strip_prefix("avg10=") {
                a10 = v.parse().ok();
            } else if let Some(v) = kv.strip_prefix("avg60=") {
                a60 = v.parse().ok();
            }
        }
        if let (Some(a), Some(b)) = (a10, a60) {
            out.insert(kind, (a, b));
        }
    }
    out
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mount {
    pub dev: (u32, u32),
    pub mount_point: String,
    pub fs_type: String,
}

const PSEUDO_FS: &[&str] = &[
    "proc",
    "sysfs",
    "devtmpfs",
    "devpts",
    "tmpfs",
    "cgroup",
    "cgroup2",
    "securityfs",
    "pstore",
    "debugfs",
    "tracefs",
    "configfs",
    "fusectl",
    "mqueue",
    "hugetlbfs",
    "bpf",
    "autofs",
    "binfmt_misc",
    "rpc_pipefs",
    "nsfs",
    "efivarfs",
    "ramfs",
    "squashfs",
    "fuse.lxcfs",
    "fuse.snapfuse",
];

/// Real filesystems from mountinfo, one per device (first mount wins).
pub fn parse_mountinfo(text: &str) -> Vec<Mount> {
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    for line in text.lines() {
        let Some((left, right)) = line.split_once(" - ") else {
            continue;
        };
        let l: Vec<&str> = left.split(' ').collect();
        let r: Vec<&str> = right.split(' ').collect();
        if l.len() < 5 || r.is_empty() {
            continue;
        }
        let Some((maj, min)) = l[2].split_once(':') else {
            continue;
        };
        let (Ok(maj), Ok(min)) = (maj.parse(), min.parse()) else {
            continue;
        };
        let fs_type = r[0].to_string();
        if PSEUDO_FS.contains(&fs_type.as_str()) {
            continue;
        }
        let mp = unescape_octal(l[4]);
        if mp.starts_with("/proc")
            || mp.starts_with("/sys")
            || mp.starts_with("/dev")
            || mp.starts_with("/run")
        {
            continue;
        }
        if seen.insert((maj, min)) {
            out.push(Mount {
                dev: (maj, min),
                mount_point: mp,
                fs_type,
            });
        }
    }
    out
}

fn unescape_octal(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'\\'
            && i + 3 < b.len()
            && b[i + 1..i + 4].iter().all(|c| (b'0'..=b'7').contains(c))
        {
            out.push((b[i + 1] - b'0') * 64 + (b[i + 2] - b'0') * 8 + (b[i + 3] - b'0'));
            i += 4;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

// ------------------------------------------------------------- collector

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NetKind {
    Physical,
    Virtual,
    Loopback,
    BridgeMember,
}

impl NetKind {
    pub fn as_str(self) -> &'static str {
        match self {
            NetKind::Physical => "physical",
            NetKind::Virtual => "virtual",
            NetKind::Loopback => "loopback",
            NetKind::BridgeMember => "bridge_member",
        }
    }
}

pub fn classify_interface(sys_root: &Path, name: &str) -> NetKind {
    if name == "lo" {
        return NetKind::Loopback;
    }
    if sys_root
        .join("class/net")
        .join(name)
        .join("brport")
        .exists()
    {
        return NetKind::BridgeMember;
    }
    if sys_root.join("devices/virtual/net").join(name).exists() {
        return NetKind::Virtual;
    }
    NetKind::Physical
}

struct Prev<T> {
    value: T,
    at: Instant,
    boot_id: Option<String>,
}

/// Stateful collector holding counter baselines between samples.
pub struct HostCollector {
    proc_root: PathBuf,
    sys_root: PathBuf,
    cpu: Option<Prev<(CpuTimes, BTreeMap<u32, CpuTimes>)>>,
    net: HashMap<String, Prev<NetDev>>,
    disk: HashMap<String, Prev<DiskStat>>,
    stack: stack::Stack,
}

impl HostCollector {
    pub fn new(proc_root: &Path, sys_root: &Path) -> Self {
        Self {
            proc_root: proc_root.to_path_buf(),
            sys_root: sys_root.to_path_buf(),
            cpu: None,
            net: HashMap::new(),
            disk: HashMap::new(),
            stack: stack::Stack::default(),
        }
        .stack_period(std::time::Duration::from_secs(60))
    }

    /// Collect one sample at monotonic time `now` with kernel `boot_id`.
    pub fn collect(&mut self, now: Instant, boot_id: Option<&str>) -> Vec<Metric> {
        let mut out = Vec::new();
        self.cpu(now, boot_id, &mut out);
        self.load(&mut out);
        self.memory(&mut out);
        self.filesystems(&mut out);
        self.disks(now, boot_id, &mut out);
        self.network(now, boot_id, &mut out);
        self.pressure(&mut out);
        self.stack(now, boot_id, &mut out);
        out
    }

    fn read(&self, rel: &str) -> std::io::Result<String> {
        read_small(&self.proc_root.join(rel), 1 << 20)
    }

    fn cpu(&mut self, now: Instant, boot: Option<&str>, out: &mut Vec<Metric>) {
        const SRC: &str = "/proc/stat";
        let parsed = match self.read("stat") {
            Ok(t) => parse_stat(&t).ok_or(MissingReason::ParseError),
            Err(e) => Err(io_reason(&e)),
        };
        let (total, cores) = match parsed {
            Ok(x) => x,
            Err(r) => {
                out.push(m("host.cpu.util", "cpu", Unit::Percent, Err(r), SRC));
                return;
            }
        };
        out.push(m(
            "host.cpu.count",
            "cpu",
            Unit::Count,
            Ok(cores.len() as f64),
            SRC,
        ));
        let prev = self.cpu.take();
        let fresh = |r: MissingReason| {
            vec![
                m("host.cpu.util", "cpu", Unit::Percent, Err(r), SRC),
                m("host.cpu.user", "cpu", Unit::Percent, Err(r), SRC),
                m("host.cpu.system", "cpu", Unit::Percent, Err(r), SRC),
                m("host.cpu.iowait", "cpu", Unit::Percent, Err(r), SRC),
                m("host.cpu.steal", "cpu", Unit::Percent, Err(r), SRC),
            ]
        };
        match &prev {
            Some(p) if p.boot_id.as_deref() == boot => match cpu_percent(&p.value.0, &total) {
                Some(c) => {
                    out.push(m("host.cpu.util", "cpu", Unit::Percent, Ok(c.util), SRC));
                    out.push(m("host.cpu.user", "cpu", Unit::Percent, Ok(c.user), SRC));
                    out.push(m(
                        "host.cpu.system",
                        "cpu",
                        Unit::Percent,
                        Ok(c.system),
                        SRC,
                    ));
                    out.push(m(
                        "host.cpu.iowait",
                        "cpu",
                        Unit::Percent,
                        Ok(c.iowait),
                        SRC,
                    ));
                    out.push(m("host.cpu.steal", "cpu", Unit::Percent, Ok(c.steal), SRC));
                    for (n, t) in &cores {
                        let v = p
                            .value
                            .1
                            .get(n)
                            .and_then(|pt| cpu_percent(pt, t))
                            .map(|c| c.util)
                            .ok_or(MissingReason::Baseline);
                        out.push(m("host.cpu.util", format!("cpu{n}"), Unit::Percent, v, SRC));
                    }
                }
                None => out.extend(fresh(MissingReason::CounterReset)),
            },
            Some(_) => out.extend(fresh(MissingReason::CounterReset)),
            None => out.extend(fresh(MissingReason::Baseline)),
        }
        self.cpu = Some(Prev {
            value: (total, cores),
            at: now,
            boot_id: boot.map(str::to_string),
        });
    }

    fn load(&self, out: &mut Vec<Metric>) {
        const SRC: &str = "/proc/loadavg";
        match self.read("loadavg") {
            Ok(t) => {
                let f: Vec<Option<f64>> = t
                    .split_ascii_whitespace()
                    .take(3)
                    .map(|x| x.parse().ok())
                    .collect();
                for (i, k) in ["host.load.1m", "host.load.5m", "host.load.15m"]
                    .into_iter()
                    .enumerate()
                {
                    let v = f.get(i).copied().flatten().ok_or(MissingReason::ParseError);
                    out.push(m(k, "load", Unit::Count, v, SRC));
                }
            }
            Err(e) => out.push(m(
                "host.load.1m",
                "load",
                Unit::Count,
                Err(io_reason(&e)),
                SRC,
            )),
        }
    }

    fn memory(&self, out: &mut Vec<Metric>) {
        const SRC: &str = "/proc/meminfo";
        let info = match self.read("meminfo") {
            Ok(t) => parse_meminfo(&t),
            Err(e) => {
                out.push(m(
                    "host.mem.available",
                    "memory",
                    Unit::Bytes,
                    Err(io_reason(&e)),
                    SRC,
                ));
                return;
            }
        };
        let get = |k: &str| {
            info.get(k)
                .map(|v| *v as f64)
                .ok_or(MissingReason::Unsupported)
        };
        let total = get("MemTotal");
        let avail = get("MemAvailable");
        out.push(m("host.mem.total", "memory", Unit::Bytes, total, SRC));
        out.push(m("host.mem.available", "memory", Unit::Bytes, avail, SRC));
        let used = match (total, avail) {
            (Ok(t), Ok(a)) => Ok(t - a),
            (Err(r), _) | (_, Err(r)) => Err(r),
        };
        out.push(m("host.mem.used", "memory", Unit::Bytes, used, SRC));
        let pct = match (total, avail) {
            (Ok(t), Ok(a)) if t > 0.0 => Ok(100.0 * a / t),
            (Err(r), _) | (_, Err(r)) => Err(r),
            _ => Err(MissingReason::ParseError),
        };
        out.push(m(
            "host.mem.available_pct",
            "memory",
            Unit::Percent,
            pct,
            SRC,
        ));
        let st = get("SwapTotal");
        let sf = get("SwapFree");
        out.push(m("host.swap.total", "swap", Unit::Bytes, st, SRC));
        out.push(m(
            "host.swap.used",
            "swap",
            Unit::Bytes,
            match (st, sf) {
                (Ok(t), Ok(f)) => Ok(t - f),
                (Err(r), _) | (_, Err(r)) => Err(r),
            },
            SRC,
        ));
    }

    fn filesystems(&self, out: &mut Vec<Metric>) {
        const SRC: &str = "statvfs(/proc/self/mountinfo)";
        let mounts = match self.read("self/mountinfo") {
            Ok(t) => parse_mountinfo(&t),
            Err(e) => {
                out.push(m(
                    "host.fs.used_pct",
                    "/",
                    Unit::Percent,
                    Err(io_reason(&e)),
                    SRC,
                ));
                return;
            }
        };
        for mt in mounts {
            match rustix::fs::statvfs(mt.mount_point.as_str()) {
                Ok(s) => {
                    let frsize = if s.f_frsize > 0 {
                        s.f_frsize
                    } else {
                        s.f_bsize
                    };
                    let size = (s.f_blocks * frsize) as f64;
                    let free_user = (s.f_bavail * frsize) as f64;
                    let free_root = (s.f_bfree * frsize) as f64;
                    let used = size - free_root;
                    if size <= 0.0 {
                        continue;
                    }
                    // Same definition as df: used / (used + available to users).
                    let denom = used + free_user;
                    out.push(m(
                        "host.fs.size",
                        mt.mount_point.clone(),
                        Unit::Bytes,
                        Ok(size),
                        SRC,
                    ));
                    out.push(m(
                        "host.fs.used",
                        mt.mount_point.clone(),
                        Unit::Bytes,
                        Ok(used),
                        SRC,
                    ));
                    out.push(m(
                        "host.fs.free",
                        mt.mount_point.clone(),
                        Unit::Bytes,
                        Ok(free_user),
                        SRC,
                    ));
                    out.push(m(
                        "host.fs.used_pct",
                        mt.mount_point.clone(),
                        Unit::Percent,
                        if denom > 0.0 {
                            Ok(100.0 * used / denom)
                        } else {
                            Err(MissingReason::ParseError)
                        },
                        SRC,
                    ));
                }
                Err(e) => {
                    let r = if e == rustix::io::Errno::ACCESS || e == rustix::io::Errno::PERM {
                        MissingReason::PermissionDenied
                    } else {
                        MissingReason::SourceUnavailable
                    };
                    out.push(m(
                        "host.fs.used_pct",
                        mt.mount_point,
                        Unit::Percent,
                        Err(r),
                        SRC,
                    ));
                }
            }
        }
    }

    fn disks(&mut self, now: Instant, boot: Option<&str>, out: &mut Vec<Metric>) {
        const SRC: &str = "/proc/diskstats";
        let stats = match self.read("diskstats") {
            Ok(t) => parse_diskstats(&t),
            Err(_) => return, // not exposed (e.g. some containers): no block metrics
        };
        let mut next = HashMap::new();
        for (name, cur) in stats {
            // Whole disks only (partitions are counted inside their disk).
            if !self.sys_root.join("block").join(&name).exists()
                || name.starts_with("loop")
                || name.starts_with("ram")
            {
                continue;
            }
            let prev = self.disk.remove(&name);
            let rates = rate_pair(
                prev.as_ref()
                    .map(|p| (&p.value, p.at, p.boot_id.as_deref())),
                &cur,
                now,
                boot,
                |p, c| {
                    if p.dev != c.dev {
                        return None; // device replaced: new baseline
                    }
                    Some([
                        c.sectors_read.checked_sub(p.sectors_read)? as f64 * 512.0,
                        c.sectors_written.checked_sub(p.sectors_written)? as f64 * 512.0,
                        c.reads.checked_sub(p.reads)? as f64,
                        c.writes.checked_sub(p.writes)? as f64,
                    ])
                },
            );
            let kinds = [
                ("host.disk.read_bps", Unit::BytesPerSecond),
                ("host.disk.write_bps", Unit::BytesPerSecond),
                ("host.disk.read_iops", Unit::Count),
                ("host.disk.write_iops", Unit::Count),
            ];
            for (i, (k, u)) in kinds.into_iter().enumerate() {
                out.push(m(k, name.clone(), u, rates.map(|r| r[i]), SRC));
            }
            next.insert(
                name,
                Prev {
                    value: cur,
                    at: now,
                    boot_id: boot.map(str::to_string),
                },
            );
        }
        self.disk = next;
    }

    fn network(&mut self, now: Instant, boot: Option<&str>, out: &mut Vec<Metric>) {
        const SRC: &str = "/proc/net/dev";
        let devs = match self.read("net/dev") {
            Ok(t) => parse_net_dev(&t),
            Err(e) => {
                out.push(m(
                    "host.net.rx_bps",
                    "net",
                    Unit::BytesPerSecond,
                    Err(io_reason(&e)),
                    SRC,
                ));
                return;
            }
        };
        let mut next = HashMap::new();
        for (name, cur) in devs {
            let kind = classify_interface(&self.sys_root, &name);
            let prev = self.net.remove(&name);
            let rates = rate_pair(
                prev.as_ref()
                    .map(|p| (&p.value, p.at, p.boot_id.as_deref())),
                &cur,
                now,
                boot,
                |p, c| {
                    Some([
                        c.rx_bytes.checked_sub(p.rx_bytes)? as f64,
                        c.tx_bytes.checked_sub(p.tx_bytes)? as f64,
                        (c.rx_errs.checked_sub(p.rx_errs)? + c.tx_errs.checked_sub(p.tx_errs)?)
                            as f64,
                        (c.rx_drop.checked_sub(p.rx_drop)? + c.tx_drop.checked_sub(p.tx_drop)?)
                            as f64,
                    ])
                },
            );
            let subject = format!("{name}|{}", kind.as_str());
            out.push(m(
                "host.net.rx_bps",
                subject.clone(),
                Unit::BytesPerSecond,
                rates.map(|r| r[0]),
                SRC,
            ));
            out.push(m(
                "host.net.tx_bps",
                subject.clone(),
                Unit::BytesPerSecond,
                rates.map(|r| r[1]),
                SRC,
            ));
            out.push(m(
                "host.net.errors_ps",
                subject.clone(),
                Unit::Count,
                rates.map(|r| r[2]),
                SRC,
            ));
            out.push(m(
                "host.net.drops_ps",
                subject,
                Unit::Count,
                rates.map(|r| r[3]),
                SRC,
            ));
            next.insert(
                name,
                Prev {
                    value: cur,
                    at: now,
                    boot_id: boot.map(str::to_string),
                },
            );
        }
        self.net = next;
    }

    fn pressure(&self, out: &mut Vec<Metric>) {
        for (res, kinds) in [
            ("cpu", [("some", "host.psi.cpu_some")].as_slice()),
            (
                "memory",
                [("some", "host.psi.mem_some"), ("full", "host.psi.mem_full")].as_slice(),
            ),
            (
                "io",
                [("some", "host.psi.io_some"), ("full", "host.psi.io_full")].as_slice(),
            ),
        ] {
            let text = self.read(&format!("pressure/{res}"));
            for (which, kind) in kinds {
                let v = match &text {
                    Ok(t) => parse_psi(t)
                        .get(which)
                        .map(|(a10, _)| *a10)
                        .ok_or(MissingReason::Unsupported),
                    Err(e) => Err(io_reason(e)),
                };
                out.push(m(kind, res, Unit::Percent, v, "/proc/pressure (avg10)"));
            }
        }
    }
}

/// Compute per-second rates from two counter readings, or the reason no
/// rate exists (baseline, reset, reboot, zero elapsed time).
fn rate_pair<T, const N: usize>(
    prev: Option<(&T, Instant, Option<&str>)>,
    cur: &T,
    now: Instant,
    boot: Option<&str>,
    delta: impl Fn(&T, &T) -> Option<[f64; N]>,
) -> Result<[f64; N], MissingReason> {
    let Some((p, at, pboot)) = prev else {
        return Err(MissingReason::Baseline);
    };
    if pboot != boot {
        return Err(MissingReason::CounterReset);
    }
    let dt = now.saturating_duration_since(at).as_secs_f64();
    if dt <= 0.0 {
        return Err(MissingReason::Baseline);
    }
    let d = delta(p, cur).ok_or(MissingReason::CounterReset)?;
    Ok(d.map(|x| x / dt))
}

#[cfg(test)]
mod tests;
