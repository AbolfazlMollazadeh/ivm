//! Slower-moving host readings, taken once a minute on the Mother and with
//! every heartbeat on a node: use of the network link, and the gateway. All
//! from procfs and sysfs without privileges; what a kernel, container or
//! virtual link does not offer is missing with a reason, never reported as
//! zero.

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
            out.push(m(
                "host.net.speed_mbps",
                name,
                Unit::Count,
                speed,
                "/sys/class/net",
            ));
        }
        if let Some(g) = crate::linux::gateway::latest() {
            let mut add = |kind: &'static str, unit, v: f64| {
                out.push(m(kind, "gateway", unit, Ok(v), "/proc/net/route"));
            };
            add("host.gw.state", Unit::Count, f64::from(g.state as u8));
            if let Some(a) = g.addr {
                add("host.gw.addr", Unit::Count, f64::from(u32::from(a)));
            }
            if let Some(ms) = g.ms {
                add("host.gw.rtt_ms", Unit::Milliseconds, ms);
            }
        }
        self.stack.prev = Some(Prev {
            value: c,
            at: now,
            boot_id: boot.map(str::to_string),
        });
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
}

/// Names of the further node metrics, in the order of the interface.
pub const EXTRA: &[(&str, &str, Fold)] = &[
    ("cpu_steal", "host.cpu.steal", Fold::One),
    ("io_psi", "host.psi.io_some", Fold::One),
    ("disk_max_pct", "host.fs.used_pct", Fold::Max),
    ("net_util_pct", "host.net.util_pct", Fold::Max),
    ("net_speed_mbps", "host.net.speed_mbps", Fold::Max),
    ("gw_state", "host.gw.state", Fold::One),
    ("gw_addr", "host.gw.addr", Fold::One),
    ("gw_ms", "host.gw.rtt_ms", Fold::One),
];

impl Fold {
    pub fn of(self, mut v: impl Iterator<Item = f64>) -> Option<f64> {
        match self {
            Fold::One => v.next(),
            Fold::Max => v.reduce(f64::max),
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

    fn tree(d: &Path, rx: u64) {
        for x in ["proc/net", "sys/class/net/eth0/device"] {
            std::fs::create_dir_all(d.join(x)).unwrap();
        }
        let w = |f: &str, s: String| std::fs::write(d.join(f), s).unwrap();
        w(
            "proc/net/dev",
            format!("h\nh\neth0: {rx} 10 0 0 0 0 0 0 2000 20 0 0 0 0 0 0\n"),
        );
        w("sys/class/net/eth0/speed", "100\n".into());
    }

    #[test]
    fn rates_need_two_readings_and_survive_resets() {
        let d = tempfile::tempdir().unwrap();
        let mut c = HostCollector::new(&d.path().join("proc"), &d.path().join("sys"));
        let t = Instant::now();
        let at = |s: u64| t + Duration::from_secs(s);
        tree(d.path(), 1000);
        let x = extra(&c.collect(at(0), Some("b")));
        assert_eq!(x["net_speed_mbps"], 100.0);
        assert!(!x.contains_key("net_util_pct"), "unknown, not zero");
        // 375 MB in 60 s are half of 100 Mbit/s.
        tree(d.path(), 375_001_000);
        assert!(
            !extra(&c.collect(at(10), Some("b"))).contains_key("net_util_pct"),
            "once a minute"
        );
        let x = extra(&c.collect(at(60), Some("b")));
        assert_eq!(x["net_util_pct"], 50.0);
        // Counters start again after a reboot or a reset.
        tree(d.path(), 5);
        assert!(!extra(&c.collect(at(120), Some("b"))).contains_key("net_util_pct"));
        // A virtual link without a speed has no share in use.
        tree(d.path(), 9000);
        std::fs::write(d.path().join("sys/class/net/eth0/speed"), "-1\n").unwrap();
        let x = extra(&c.collect(at(180), Some("b")));
        assert!(!x.contains_key("net_util_pct") && !x.contains_key("net_speed_mbps"));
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
