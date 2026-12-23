//! Slower-moving host readings, taken once a minute on the Mother and with
//! every heartbeat on a node: inodes, disk latency, interface state, the TCP
//! and UDP stack, sockets, connection tracking, the default gateway, memory
//! kills and IVM's own use. All from procfs and sysfs without privileges.
//! No packet contents and no client addresses are read or kept.
//!
//! * Retransmission rate: `RetransSegs / OutSegs` of `/proc/net/snmp`.
//! * Disk latency: time spent by completed requests divided by their number;
//!   utilization: time with at least one request in flight.
//! * Gateway: the kernel's neighbour entry of the IPv4 default gateway. It
//!   tells whether the gateway answers on the link, not whether it forwards.
//! * What a kernel, container or virtual link does not offer is missing with
//!   a reason; it is never reported as zero.

use super::*;

/// Counters of `/proc/net/snmp`, `/proc/net/netstat` and `/proc/net/snmp6`
/// as `Tcp.OutSegs`, `TcpExt.ListenDrops`, `Udp6InErrors`.
pub fn parse_stack(snmp: &str) -> HashMap<String, u64> {
    let mut out = HashMap::new();
    let mut lines = snmp.lines().peekable();
    while let Some(h) = lines.next() {
        if let Some((group, names)) = h.split_once(':') {
            let Some((g, v)) = lines.peek().and_then(|l| l.split_once(':')) else {
                continue;
            };
            if g != group {
                continue;
            }
            for (n, v) in names
                .split_ascii_whitespace()
                .zip(v.split_ascii_whitespace())
            {
                // Some gauges are signed; they are not used.
                if let Ok(v) = v.parse() {
                    out.insert(format!("{group}.{n}"), v);
                }
            }
            lines.next();
        } else if let [n, v] = h.split_ascii_whitespace().collect::<Vec<_>>()[..]
            && let Ok(v) = v.parse()
        {
            out.insert(n.to_string(), v);
        }
    }
    out
}

/// Default IPv4 gateway of `/proc/net/route`: (interface, address).
pub fn parse_gateway(route: &str) -> Option<(String, std::net::Ipv4Addr)> {
    route
        .lines()
        .skip(1)
        .filter_map(|l| {
            let f: Vec<&str> = l.split_ascii_whitespace().collect();
            let hex = |i: usize| u32::from_str_radix(f.get(i)?, 16).ok();
            // Destination 0, mask 0, flags up and gateway.
            (hex(1)? == 0 && hex(7)? == 0 && hex(3)? & 3 == 3).then_some(())?;
            let metric: u32 = f.get(6)?.parse().ok()?;
            let gw = std::net::Ipv4Addr::from(hex(2)?.to_ne_bytes());
            Some((metric, f[0].to_string(), gw))
        })
        .min_by_key(|g| g.0)
        .map(|(_, i, a)| (i, a))
}

/// Whether the neighbour table holds a complete entry for `gw`.
/// `None`: no entry (idle, or a link without ARP).
pub fn arp_state(arp: &str, gw: std::net::Ipv4Addr) -> Option<bool> {
    let gw = gw.to_string();
    arp.lines().skip(1).find_map(|l| {
        let f: Vec<&str> = l.split_ascii_whitespace().collect();
        (*f.first()? == gw).then_some(())?;
        let flags = u32::from_str_radix(f.get(2)?.trim_start_matches("0x"), 16).ok()?;
        Some(flags & 2 != 0)
    })
}

/// Reads, writes, milliseconds spent on both, milliseconds busy.
fn disk_times(text: &str) -> HashMap<String, [u64; 3]> {
    text.lines()
        .filter_map(|l| {
            let f: Vec<&str> = l.split_ascii_whitespace().collect();
            let n = |i: usize| f.get(i)?.parse::<u64>().ok();
            Some((
                f.get(2)?.to_string(),
                [n(3)? + n(7)?, n(6)? + n(10)?, n(12)?],
            ))
        })
        .collect()
}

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
        for f in ["net/snmp", "net/netstat", "net/snmp6"] {
            if let Ok(t) = self.read(f) {
                c.extend(parse_stack(&t));
            }
        }
        if let Ok(t) = self.read("vmstat") {
            c.extend(parse_stack(&t).into_iter().filter(|(k, _)| k == "oom_kill"));
        }
        if let Ok(t) = self.read("net/dev") {
            for (n, d) in parse_net_dev(&t) {
                if classify_interface(&self.sys_root, &n) == NetKind::Physical {
                    *c.entry("rx_packets".into()).or_default() += d.rx_packets;
                    *c.entry("tx_packets".into()).or_default() += d.tx_packets;
                    c.insert(format!("rx {n}"), d.rx_bytes);
                    c.insert(format!("tx {n}"), d.tx_bytes);
                }
            }
        }
        if let Ok(t) = self.read("diskstats") {
            for (n, v) in disk_times(&t) {
                if self.sys_root.join("block").join(&n).exists()
                    && !n.starts_with("loop")
                    && !n.starts_with("ram")
                {
                    for (k, v) in ["ios", "ms", "busy"].iter().zip(v) {
                        c.insert(format!("{k} {n}"), v);
                    }
                }
            }
        }
        // Fields 14 and 15 of our own stat line, after the command name.
        if let Ok(t) = self.read("self/stat")
            && let Some((_, rest)) = t.rsplit_once(')')
        {
            let f: Vec<&str> = rest.split_ascii_whitespace().collect();
            if let (Some(Ok(u)), Some(Ok(s))) = (
                f.get(11).map(|x| x.parse::<u64>()),
                f.get(12).map(|x| x.parse::<u64>()),
            ) {
                c.insert("own_cpu".into(), u + s);
            }
        }

        let prev = self.stack.prev.take();
        let p = prev
            .as_ref()
            .filter(|p| p.boot_id.as_deref() == boot)
            .map(|p| {
                (
                    &p.value,
                    now.saturating_duration_since(p.at).as_secs_f64().max(0.001),
                )
            });
        let missing = if prev.is_some() {
            MissingReason::CounterReset
        } else {
            MissingReason::Baseline
        };
        // Growth of a counter, or why there is none.
        let delta = |k: &str| -> Result<f64, MissingReason> {
            let cur = c.get(k).ok_or(MissingReason::Unsupported)?;
            let (p, _) = p.ok_or(missing)?;
            let old = p.get(k).ok_or(MissingReason::Baseline)?;
            cur.checked_sub(*old)
                .map(|d| d as f64)
                .ok_or(MissingReason::CounterReset)
        };
        let secs = p.map_or(1.0, |p| p.1);
        let rate = |k: &str| delta(k).map(|d| d / secs);
        let sum = |ks: &[&str]| -> Result<f64, MissingReason> {
            let v: Vec<_> = ks.iter().map(|k| rate(k)).collect();
            match v.iter().flatten().copied().reduce(|a, b| a + b) {
                Some(s) => Ok(s),
                None => Err(v.into_iter().find_map(Result::err).unwrap_or(missing)),
            }
        };
        const SNMP: &str = "/proc/net/snmp";
        const EXT: &str = "/proc/net/netstat";
        let n = Unit::Count;
        out.push(m(
            "host.tcp.established",
            "tcp",
            n,
            c.get("Tcp.CurrEstab")
                .map(|v| *v as f64)
                .ok_or(MissingReason::Unsupported),
            SNMP,
        ));
        // With fewer segments the rate would be noise.
        let retrans = match (delta("Tcp.OutSegs"), delta("Tcp.RetransSegs")) {
            (Ok(o), Ok(r)) if o >= 200.0 => Ok((100.0 * r / o).min(100.0)),
            (Ok(_), Ok(_)) => Err(MissingReason::SourceUnavailable),
            (Err(e), _) | (_, Err(e)) => Err(e),
        };
        out.push(m(
            "host.tcp.retrans_pct",
            "tcp",
            Unit::Percent,
            retrans,
            SNMP,
        ));
        for (kind, keys, src) in [
            (
                "host.tcp.resets_ps",
                &["Tcp.EstabResets", "Tcp.OutRsts"][..],
                SNMP,
            ),
            ("host.tcp.failed_ps", &["Tcp.AttemptFails"], SNMP),
            ("host.tcp.timeouts_ps", &["TcpExt.TCPTimeouts"], EXT),
            ("host.tcp.listen_drops_ps", &["TcpExt.ListenDrops"], EXT),
            (
                "host.udp.errors_ps",
                &[
                    "Udp.InErrors",
                    "Udp.SndbufErrors",
                    "Udp6InErrors",
                    "Udp6SndbufErrors",
                ],
                SNMP,
            ),
            ("host.net.rx_pps", &["rx_packets"], "/proc/net/dev"),
            ("host.net.tx_pps", &["tx_packets"], "/proc/net/dev"),
        ] {
            out.push(m(kind, "all", n, sum(keys), src));
        }
        out.push(m(
            "host.mem.oom_kills",
            "memory",
            n,
            delta("oom_kill"),
            "/proc/vmstat",
        ));

        let disks: Vec<String> = c
            .keys()
            .filter_map(|k| k.strip_prefix("ios ").map(str::to_string))
            .collect();
        for d in disks {
            let (ios, ms) = (delta(&format!("ios {d}")), delta(&format!("ms {d}")));
            let lat = match (ios, ms) {
                (Ok(i), Ok(t)) if i >= 1.0 => Ok(t / i),
                (Ok(_), Ok(_)) => Err(MissingReason::SourceUnavailable),
                (Err(e), _) | (_, Err(e)) => Err(e),
            };
            const SRC: &str = "/proc/diskstats";
            out.push(m(
                "host.disk.latency_ms",
                d.clone(),
                Unit::Milliseconds,
                lat,
                SRC,
            ));
            let busy = rate(&format!("busy {d}")).map(|b| (b / 10.0).min(100.0));
            out.push(m("host.disk.util_pct", d, Unit::Percent, busy, SRC));
        }

        self.links(&c, &rate, out);
        self.limits(out);
        self.inodes(out);
        self.gateway(out);
        let ticks = 100.0; // USER_HZ, fixed by the kernel ABI
        out.push(m(
            "ivm.cpu_pct",
            "ivm",
            Unit::Percent,
            rate("own_cpu").map(|t| 100.0 * t / ticks),
            "/proc/self/stat",
        ));
        let rss = self
            .read("self/status")
            .map_err(|e| io_reason(&e))
            .and_then(|t| {
                parse_meminfo(&t)
                    .get("VmRSS")
                    .map(|v| *v as f64)
                    .ok_or(MissingReason::Unsupported)
            });
        out.push(m("ivm.rss", "ivm", Unit::Bytes, rss, "/proc/self/status"));
        self.stack.prev = Some(Prev {
            value: c,
            at: now,
            boot_id: boot.map(str::to_string),
        });
    }

    fn links(
        &self,
        c: &Counters,
        rate: &dyn Fn(&str) -> Result<f64, MissingReason>,
        out: &mut Vec<Metric>,
    ) {
        const SRC: &str = "/sys/class/net";
        for name in c.keys().filter_map(|k| k.strip_prefix("rx ")) {
            let dir = self.sys_root.join("class/net").join(name);
            let read = |f: &str| read_small(&dir.join(f), 64).map(|s| s.trim().to_string());
            let up = match read("operstate").as_deref() {
                Ok("up") => Ok(1.0),
                Ok("down" | "lowerlayerdown" | "notpresent" | "dormant") => Ok(0.0),
                Ok(_) => Err(MissingReason::Unsupported),
                Err(e) => Err(io_reason(e)),
            };
            out.push(m("host.net.up", name, Unit::Count, up, SRC));
            // Virtual machines often report -1 or refuse to tell.
            let speed = read("speed")
                .ok()
                .and_then(|s| s.parse::<f64>().ok())
                .filter(|s| *s > 0.0)
                .ok_or(MissingReason::Unsupported);
            out.push(m("host.net.speed_mbps", name, Unit::Count, speed, SRC));
            let util = speed.and_then(|s| {
                let busy = rate(&format!("rx {name}"))?.max(rate(&format!("tx {name}"))?);
                Ok((100.0 * busy * 8.0 / (s * 1e6)).min(100.0))
            });
            out.push(m("host.net.util_pct", name, Unit::Percent, util, SRC));
        }
    }

    /// Kernel limits as the share in use.
    fn limits(&self, out: &mut Vec<Metric>) {
        let num = |f: &str, i: usize| -> Result<f64, MissingReason> {
            let t = self.read(f).map_err(|e| io_reason(&e))?;
            t.split_ascii_whitespace()
                .nth(i)
                .and_then(|x| x.parse().ok())
                .ok_or(MissingReason::ParseError)
        };
        let share = |a: Result<f64, MissingReason>, b: Result<f64, MissingReason>| match (a, b) {
            (Ok(a), Ok(b)) if b > 0.0 => Ok((100.0 * a / b).min(100.0)),
            (Err(e), _) | (_, Err(e)) => Err(e),
            _ => Err(MissingReason::Unsupported),
        };
        let used = num("sys/net/netfilter/nf_conntrack_count", 0);
        const CT: &str = "/proc/sys/net/netfilter";
        out.push(m("host.conntrack.used", "conntrack", Unit::Count, used, CT));
        out.push(m(
            "host.conntrack.used_pct",
            "conntrack",
            Unit::Percent,
            share(used, num("sys/net/netfilter/nf_conntrack_max", 0)),
            CT,
        ));
        out.push(m(
            "host.files.used_pct",
            "files",
            Unit::Percent,
            share(num("sys/fs/file-nr", 0), num("sys/fs/file-nr", 2)),
            "/proc/sys/fs/file-nr",
        ));
        let stat = self.read("net/sockstat");
        let field = |line: &str, name: &str| -> Result<f64, MissingReason> {
            let t = stat.as_ref().map_err(io_reason)?;
            let l = t
                .lines()
                .find_map(|l| l.strip_prefix(line))
                .ok_or(MissingReason::Unsupported)?;
            let mut w = l.split_ascii_whitespace();
            w.find(|x| *x == name).ok_or(MissingReason::Unsupported)?;
            w.next()
                .and_then(|x| x.parse().ok())
                .ok_or(MissingReason::ParseError)
        };
        const SRC: &str = "/proc/net/sockstat";
        out.push(m(
            "host.tcp.time_wait",
            "tcp",
            Unit::Count,
            field("TCP:", "tw"),
            SRC,
        ));
        out.push(m(
            "host.tcp.mem_pct",
            "tcp",
            Unit::Percent,
            share(field("TCP:", "mem"), num("sys/net/ipv4/tcp_mem", 2)),
            SRC,
        ));
        // Local ports: connections in use against the ephemeral range. One
        // destination can use them all, so this is an upper estimate.
        let range = match (
            num("sys/net/ipv4/ip_local_port_range", 0),
            num("sys/net/ipv4/ip_local_port_range", 1),
        ) {
            (Ok(a), Ok(b)) => Ok(b - a + 1.0),
            (Err(e), _) | (_, Err(e)) => Err(e),
        };
        let busy = match (field("TCP:", "inuse"), field("TCP:", "tw")) {
            (Ok(a), Ok(b)) => Ok(a + b),
            (Err(e), _) | (_, Err(e)) => Err(e),
        };
        out.push(m(
            "host.tcp.ports_pct",
            "tcp",
            Unit::Percent,
            share(busy, range),
            SRC,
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

    fn gateway(&self, out: &mut Vec<Metric>) {
        let v = match (self.read("net/route"), self.read("net/arp")) {
            (Ok(r), Ok(a)) => match parse_gateway(&r) {
                Some((_, gw)) => match arp_state(&a, gw) {
                    Some(ok) => Ok(f64::from(u8::from(ok))),
                    None => Err(MissingReason::SourceUnavailable),
                },
                None => Err(MissingReason::Unsupported),
            },
            (Err(e), _) | (_, Err(e)) => Err(io_reason(&e)),
        };
        out.push(m(
            "host.net.gateway",
            "gateway",
            Unit::Count,
            v,
            "/proc/net/arp",
        ));
    }
}

/// How several subjects become the one number a node reports.
#[derive(Clone, Copy)]
pub enum Fold {
    One,
    Max,
    Min,
    Sum,
}

/// Names of the further node metrics, in the order of the interface.
pub const EXTRA: &[(&str, &str, Fold)] = &[
    ("cpu_count", "host.cpu.count", Fold::One),
    ("cpu_iowait", "host.cpu.iowait", Fold::One),
    ("cpu_steal", "host.cpu.steal", Fold::One),
    ("cpu_psi", "host.psi.cpu_some", Fold::One),
    ("load5", "host.load.5m", Fold::One),
    ("load15", "host.load.15m", Fold::One),
    ("mem_total", "host.mem.total", Fold::One),
    ("mem_available", "host.mem.available", Fold::One),
    ("mem_psi", "host.psi.mem_some", Fold::One),
    ("oom_kills", "host.mem.oom_kills", Fold::One),
    ("io_psi", "host.psi.io_some", Fold::One),
    ("disk_max_pct", "host.fs.used_pct", Fold::Max),
    ("inode_pct", "host.fs.inodes_pct", Fold::Max),
    ("disk_latency_ms", "host.disk.latency_ms", Fold::Max),
    ("disk_util_pct", "host.disk.util_pct", Fold::Max),
    ("disk_read_bps", "host.disk.read_bps", Fold::Sum),
    ("disk_write_bps", "host.disk.write_bps", Fold::Sum),
    ("net_up", "host.net.up", Fold::Max),
    ("net_speed_mbps", "host.net.speed_mbps", Fold::Max),
    ("net_util_pct", "host.net.util_pct", Fold::Max),
    ("rx_pps", "host.net.rx_pps", Fold::One),
    ("tx_pps", "host.net.tx_pps", Fold::One),
    ("net_errors_ps", "host.net.errors_ps", Fold::Sum),
    ("net_drops_ps", "host.net.drops_ps", Fold::Sum),
    ("tcp_established", "host.tcp.established", Fold::One),
    ("tcp_retrans_pct", "host.tcp.retrans_pct", Fold::One),
    ("tcp_resets_ps", "host.tcp.resets_ps", Fold::One),
    ("tcp_failed_ps", "host.tcp.failed_ps", Fold::One),
    ("tcp_timeouts_ps", "host.tcp.timeouts_ps", Fold::One),
    ("listen_drops_ps", "host.tcp.listen_drops_ps", Fold::One),
    ("tcp_time_wait", "host.tcp.time_wait", Fold::One),
    ("tcp_mem_pct", "host.tcp.mem_pct", Fold::One),
    ("tcp_ports_pct", "host.tcp.ports_pct", Fold::One),
    ("udp_errors_ps", "host.udp.errors_ps", Fold::One),
    ("conntrack", "host.conntrack.used", Fold::One),
    ("conntrack_pct", "host.conntrack.used_pct", Fold::One),
    ("files_pct", "host.files.used_pct", Fold::One),
    ("gateway_ok", "host.net.gateway", Fold::Min),
    ("ivm_cpu_pct", "ivm.cpu_pct", Fold::One),
    ("ivm_rss", "ivm.rss", Fold::One),
];

impl Fold {
    pub fn of(self, mut v: impl Iterator<Item = f64>) -> Option<f64> {
        match self {
            Fold::One => v.next(),
            Fold::Max => v.reduce(f64::max),
            Fold::Min => v.reduce(f64::min),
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
            let v = ms
                .iter()
                // Counters of loopback and virtual links repeat traffic.
                .filter(|m| {
                    m.kind == *kind
                        && (!m.subject.contains('|') || m.subject.ends_with("|physical"))
                })
                .filter_map(|m| m.value.ok());
            let x = fold.of(v)?;
            Some(((*name).to_string(), (x * 1000.0).round() / 1000.0))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn parses_kernel_tables() {
        let s = parse_stack(
            "Tcp: RtoAlgorithm MaxConn OutSegs RetransSegs\nTcp: 1 -1 1000 25\nUdp6InErrors                     \t7\n",
        );
        assert_eq!(s["Tcp.OutSegs"], 1000);
        assert_eq!(s["Udp6InErrors"], 7);
        assert!(!s.contains_key("Tcp.MaxConn"));
        let route = "Iface\tDestination\tGateway\tFlags\tRefCnt\tUse\tMetric\tMask\n\
            eth1\t00000000\t010200C0\t0003\t0\t0\t200\t00000000\n\
            eth0\t00000000\tFE0200C0\t0003\t0\t0\t100\t00000000\n\
            eth0\t000200C0\t00000000\t0001\t0\t0\t100\t00FFFFFF\n";
        #[cfg(target_endian = "little")]
        assert_eq!(
            parse_gateway(route),
            Some(("eth0".into(), "192.0.2.254".parse().unwrap()))
        );
        assert_eq!(parse_gateway("Iface\n"), None);
        let arp = "IP address HW type Flags HW address Mask Device\n\
            192.0.2.254 0x1 0x2 aa:bb * eth0\n192.0.2.1 0x1 0x0 00:00 * eth0\n";
        assert_eq!(arp_state(arp, "192.0.2.254".parse().unwrap()), Some(true));
        assert_eq!(arp_state(arp, "192.0.2.1".parse().unwrap()), Some(false));
        assert_eq!(arp_state(arp, "192.0.2.9".parse().unwrap()), None);
    }

    fn tree(d: &Path, out_segs: u64, retrans: u64, ios: u64, ms: u64) {
        let p = d.join("proc");
        for x in [
            "proc/net",
            "proc/self",
            "proc/sys/net/netfilter",
            "sys/block/vda",
            "sys/class/net/eth0",
        ] {
            std::fs::create_dir_all(d.join(x)).unwrap();
        }
        let w = |f: &str, s: String| std::fs::write(p.join(f), s).unwrap();
        w(
            "net/snmp",
            format!(
                "Tcp: CurrEstab OutSegs RetransSegs EstabResets OutRsts\nTcp: 12 {out_segs} {retrans} 0 0\n"
            ),
        );
        w(
            "diskstats",
            format!("253 0 vda {ios} 0 0 {ms} 0 0 0 0 0 500 0\n"),
        );
        w(
            "net/dev",
            "h\nh\neth0: 1000 10 0 0 0 0 0 0 2000 20 0 0 0 0 0 0\n".into(),
        );
        w("sys/net/netfilter/nf_conntrack_count", "900\n".into());
        w("sys/net/netfilter/nf_conntrack_max", "1000\n".into());
        std::fs::write(d.join("sys/class/net/eth0/operstate"), "up\n").unwrap();
        std::fs::write(d.join("sys/class/net/eth0/speed"), "-1\n").unwrap();
    }

    #[test]
    fn rates_need_two_readings_and_survive_resets() {
        let d = tempfile::tempdir().unwrap();
        let mut c = HostCollector::new(&d.path().join("proc"), &d.path().join("sys"));
        let t = Instant::now();
        let at = |s: u64| t + Duration::from_secs(s);
        tree(d.path(), 1000, 10, 100, 1000);
        let first = extra(&c.collect(at(0), Some("b")));
        assert_eq!(first["tcp_established"], 12.0);
        assert_eq!(first["conntrack_pct"], 90.0);
        assert_eq!(first["net_up"], 1.0);
        for k in [
            "tcp_retrans_pct",
            "net_speed_mbps",
            "gateway_ok",
            "udp_errors_ps",
            "oom_kills",
        ] {
            assert!(!first.contains_key(k), "{k} is unknown, not zero");
        }
        tree(d.path(), 2000, 60, 150, 2000);
        assert!(
            !extra(&c.collect(at(10), Some("b"))).contains_key("tcp_established"),
            "once a minute"
        );
        let x = extra(&c.collect(at(60), Some("b")));
        assert_eq!((x["tcp_retrans_pct"], x["disk_latency_ms"]), (5.0, 20.0));
        // Counters start again after a reboot or a reset.
        tree(d.path(), 100, 1, 5, 9);
        let x = extra(&c.collect(at(120), Some("b")));
        assert!(!x.contains_key("tcp_retrans_pct") && !x.contains_key("disk_latency_ms"));
        tree(d.path(), 9000, 1, 5, 9);
        assert!(!extra(&c.collect(at(180), Some("other"))).contains_key("tcp_retrans_pct"));
    }

    #[test]
    fn reads_this_kernel() {
        let mut c = HostCollector::new(Path::new("/proc"), Path::new("/sys"));
        c.collect(Instant::now(), None);
        let x = extra(&c.collect(Instant::now() + Duration::from_secs(60), None));
        assert!(x["ivm_rss"] > 1e6 && x["mem_total"] > 0.0, "{x:?}");
        assert!(x.len() <= 48 && x.keys().all(|k| k.len() <= 40));
    }
}
