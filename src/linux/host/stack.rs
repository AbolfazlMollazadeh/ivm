//! Slower-moving host readings, taken once a minute on the Mother and with
//! every heartbeat on a node: inodes, link use, connection tracking and
//! memory kills. Each one feeds an alert or explains one. All from procfs and
//! sysfs without privileges; what a kernel, container or virtual link does
//! not offer is missing with a reason, never reported as zero.

use super::*;

type Counters = HashMap<String, u64>;

#[derive(Default)]
pub(super) struct Stack {
    pub period: std::time::Duration,
    prev: Option<Prev<Counters>>,
}

impl HostCollector {
    /// Take the slower readings at most once per `d` (default 60 s).
    pub fn stack_period(mut self, d: std::time::Duration) -> Self {
        self.stack.period = d;
        self
    }

    pub(super) fn stack(&mut self, now: Instant, boot: Option<&str>, out: &mut Vec<Metric>) {
        if let Some(p) = &self.stack.prev
            && now.saturating_duration_since(p.at) + std::time::Duration::from_secs(1)
                < self.stack.period
        {
            return;
        }
        let mut c: Counters = HashMap::new();
        if let Ok(t) = self.read("vmstat")
            && let Some(n) = t
                .lines()
                .find_map(|l| l.strip_prefix("oom_kill "))
                .and_then(|v| v.trim().parse().ok())
        {
            c.insert("oom_kill".into(), n);
        }
        if let Ok(t) = self.read("net/dev") {
            for (n, d) in parse_net_dev(&t) {
                if classify_interface(&self.sys_root, &n) == NetKind::Physical {
                    c.insert(format!("rx {n}"), d.rx_bytes);
                    c.insert(format!("tx {n}"), d.tx_bytes);
                }
            }
        }
        let prev = self.stack.prev.take();
        let p = prev.as_ref().filter(|p| p.boot_id.as_deref() == boot);
        let missing = if prev.is_some() {
            MissingReason::CounterReset
        } else {
            MissingReason::Baseline
        };
        let secs = p.map_or(1.0, |p| {
            now.saturating_duration_since(p.at).as_secs_f64().max(0.001)
        });
        // Growth of a counter, or why there is none.
        let delta = |k: &str| -> Result<f64, MissingReason> {
            let cur = c.get(k).ok_or(MissingReason::Unsupported)?;
            let old = p
                .ok_or(missing)?
                .value
                .get(k)
                .ok_or(MissingReason::Baseline)?;
            cur.checked_sub(*old)
                .map(|d| d as f64)
                .ok_or(MissingReason::CounterReset)
        };
        out.push(m(
            "host.mem.oom_kills",
            "memory",
            Unit::Count,
            delta("oom_kill"),
            "/proc/vmstat",
        ));
        for name in c.keys().filter_map(|k| k.strip_prefix("rx ")) {
            let f = self.sys_root.join("class/net").join(name).join("speed");
            // Virtual machines often report -1 or refuse to tell.
            let speed = read_small(&f, 64)
                .ok()
                .and_then(|s| s.trim().parse::<f64>().ok())
                .filter(|s| *s > 0.0)
                .ok_or(MissingReason::Unsupported);
            let util = speed.and_then(|s| {
                let busy = delta(&format!("rx {name}"))?.max(delta(&format!("tx {name}"))?);
                Ok((100.0 * busy * 8.0 / secs / (s * 1e6)).min(100.0))
            });
            out.push(m(
                "host.net.util_pct",
                name,
                Unit::Percent,
                util,
                "/sys/class/net",
            ));
        }
        self.conntrack(out);
        self.inodes(out);
        self.stack.prev = Some(Prev {
            value: c,
            at: now,
            boot_id: boot.map(str::to_string),
        });
    }

    fn conntrack(&self, out: &mut Vec<Metric>) {
        let num = |f: &str| -> Result<f64, MissingReason> {
            let t = self.read(f).map_err(|e| io_reason(&e))?;
            t.trim().parse().map_err(|_| MissingReason::ParseError)
        };
        let used = num("sys/net/netfilter/nf_conntrack_count").and_then(|n| {
            let max = num("sys/net/netfilter/nf_conntrack_max")?;
            Ok((100.0 * n / max.max(1.0)).min(100.0))
        });
        out.push(m(
            "host.conntrack.used_pct",
            "conntrack",
            Unit::Percent,
            used,
            "/proc/sys/net/netfilter",
        ));
    }

    fn inodes(&self, out: &mut Vec<Metric>) {
        let Ok(t) = self.read("self/mountinfo") else {
            return;
        };
        for mt in parse_mountinfo(&t) {
            let v = match rustix::fs::statvfs(mt.mount_point.as_str()) {
                // Some filesystems allocate inodes freely and report none.
                Ok(s) if s.f_files > 0 => {
                    let used = s.f_files.saturating_sub(s.f_ffree) as f64;
                    Ok(100.0 * used / (used + s.f_favail as f64).max(1.0))
                }
                Ok(_) => Err(MissingReason::Unsupported),
                Err(_) => Err(MissingReason::SourceUnavailable),
            };
            out.push(m(
                "host.fs.inodes_pct",
                mt.mount_point,
                Unit::Percent,
                v,
                "statvfs",
            ));
        }
    }
}

/// Not a disk made of other disks (device mapper, RAID) or of memory.
pub fn real_disk(name: &str) -> bool {
    !["dm-", "md", "zram", "nbd"]
        .iter()
        .any(|p| name.starts_with(p))
}

/// How several subjects become the one number a node reports.
#[derive(Clone, Copy)]
pub enum Fold {
    One,
    Max,
    /// All of them together.
    Sum,
}

/// Names of the further node metrics, in the order of the interface.
pub const EXTRA: &[(&str, &str, Fold)] = &[
    ("cpu_steal", "host.cpu.steal", Fold::One),
    ("oom_kills", "host.mem.oom_kills", Fold::One),
    ("io_psi", "host.psi.io_some", Fold::One),
    ("disk_max_pct", "host.fs.used_pct", Fold::Max),
    ("inode_pct", "host.fs.inodes_pct", Fold::Max),
    ("net_util_pct", "host.net.util_pct", Fold::Max),
    ("conntrack_pct", "host.conntrack.used_pct", Fold::One),
    ("disk_read_bps", "host.disk.read_bps", Fold::Sum),
    ("disk_write_bps", "host.disk.write_bps", Fold::Sum),
];

impl Fold {
    pub fn of(self, mut v: impl Iterator<Item = f64>) -> Option<f64> {
        match self {
            Fold::One => v.next(),
            Fold::Max => v.reduce(f64::max),
            Fold::Sum => v.reduce(|a, b| a + b),
        }
    }
}

/// The further readings of one sample as named numbers. What is missing is
/// left out.
pub fn extra(ms: &[Metric]) -> BTreeMap<String, f64> {
    EXTRA
        .iter()
        .filter_map(|(name, kind, fold)| {
            let x = fold.of(ms
                .iter()
                .filter(|m| m.kind == *kind && real_disk(&m.subject))
                .filter_map(|m| m.value.ok()))?;
            Some(((*name).to_string(), (x * 10.0).round() / 10.0))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn tree(d: &Path, kills: u64, rx: u64) {
        for x in [
            "proc/net",
            "proc/sys/net/netfilter",
            "sys/class/net/eth0/device",
        ] {
            std::fs::create_dir_all(d.join(x)).unwrap();
        }
        let w = |f: &str, s: String| std::fs::write(d.join(f), s).unwrap();
        w(
            "proc/vmstat",
            format!("nr_free_pages 9\noom_kill {kills}\n"),
        );
        w(
            "proc/net/dev",
            format!("h\nh\neth0: {rx} 10 0 0 0 0 0 0 2000 20 0 0 0 0 0 0\n"),
        );
        w("proc/sys/net/netfilter/nf_conntrack_count", "900\n".into());
        w("proc/sys/net/netfilter/nf_conntrack_max", "1000\n".into());
        w("sys/class/net/eth0/speed", "100\n".into());
    }

    #[test]
    fn rates_need_two_readings_and_survive_resets() {
        let d = tempfile::tempdir().unwrap();
        let mut c = HostCollector::new(&d.path().join("proc"), &d.path().join("sys"));
        let t = Instant::now();
        let at = |s: u64| t + Duration::from_secs(s);
        tree(d.path(), 4, 1000);
        let x = extra(&c.collect(at(0), Some("b")));
        assert_eq!(x["conntrack_pct"], 90.0);
        assert!(
            !x.contains_key("oom_kills") && !x.contains_key("net_util_pct"),
            "unknown, not zero"
        );
        // 375 MB in 60 s are half of 100 Mbit/s; one process was killed.
        tree(d.path(), 5, 375_001_000);
        assert!(
            extra(&c.collect(at(10), Some("b"))).is_empty(),
            "once a minute"
        );
        let x = extra(&c.collect(at(60), Some("b")));
        assert_eq!((x["oom_kills"], x["net_util_pct"]), (1.0, 50.0));
        // Counters start again after a reboot or a reset.
        tree(d.path(), 0, 5);
        let x = extra(&c.collect(at(120), Some("b")));
        assert!(!x.contains_key("oom_kills") && !x.contains_key("net_util_pct"));
        tree(d.path(), 9, 9000);
        assert!(!extra(&c.collect(at(180), Some("other"))).contains_key("oom_kills"));
        // A virtual link without a speed has no share in use.
        std::fs::write(d.path().join("sys/class/net/eth0/speed"), "-1\n").unwrap();
        assert!(!extra(&c.collect(at(240), Some("other"))).contains_key("net_util_pct"));
    }

    #[test]
    fn reads_this_kernel() {
        let mut c = HostCollector::new(Path::new("/proc"), Path::new("/sys"));
        c.collect(Instant::now(), None);
        let x = extra(&c.collect(Instant::now() + Duration::from_secs(60), None));
        assert!(x["disk_max_pct"] > 0.0, "{x:?}");
        assert!(x.keys().all(|k| k.len() <= 40));
    }
}
