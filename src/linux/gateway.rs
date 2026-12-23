//! The default gateway of this server, looked at once a minute.
//!
//! One ping, and what the kernel knows about the gateway's hardware address.
//! Many gateways ignore ping: as long as they answer on the local network
//! (ARP), they are there. Only a gateway that does not even answer that, or
//! a default route that disappeared, is a gateway problem.

use crate::probes::trace::{self, Reply};
use std::net::Ipv4Addr;
use std::path::Path;
use std::sync::Mutex;
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    /// Answers ping.
    Answers = 1,
    /// Present on the local network, but ignores ping.
    Silent = 2,
    /// Does not answer on the local network either.
    Gone = 3,
    /// There is no default route.
    NoRoute = 4,
    /// The link has no gateway address, or nothing can be told about it.
    Unknown = 5,
}

impl State {
    pub fn of(v: f64) -> Self {
        match v as i64 {
            1 => Self::Answers,
            2 => Self::Silent,
            3 => Self::Gone,
            4 => Self::NoRoute,
            _ => Self::Unknown,
        }
    }
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Answers => "answers",
            Self::Silent => "silent",
            Self::Gone => "gone",
            Self::NoRoute => "no_route",
            Self::Unknown => "unknown",
        }
    }
    pub fn failed(self) -> bool {
        matches!(self, Self::Gone | Self::NoRoute)
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Reading {
    pub addr: Option<Ipv4Addr>,
    pub state: State,
    pub ms: Option<f64>,
}

/// Gateway and interface of the default route with the lowest metric.
/// `Some((None, _))`: a link without a gateway address.
fn default_route(table: &str) -> Option<(Option<Ipv4Addr>, String)> {
    table
        .lines()
        .skip(1)
        .filter_map(|l| {
            let f: Vec<&str> = l.split_whitespace().collect();
            let hex = |i: usize| u32::from_str_radix(f.get(i)?, 16).ok();
            let flags = hex(3)?;
            // Destination and mask zero, route up and not a reject route.
            (hex(1)? == 0 && hex(7)? == 0 && flags & 1 == 1 && flags & 0x200 == 0).then(|| {
                let gw = hex(2).unwrap_or(0);
                let metric: u32 = f[6].parse().unwrap_or(0);
                (metric, gw, f[0].to_string())
            })
        })
        .min_by_key(|r| r.0)
        .map(|(_, gw, dev)| {
            // Stored in network byte order.
            let a = Ipv4Addr::from(gw.to_ne_bytes());
            ((!a.is_unspecified()).then_some(a), dev)
        })
}

/// Whether the kernel has a valid hardware address: `None` without an entry.
fn neighbour(table: &str, gw: Ipv4Addr, dev: &str) -> Option<bool> {
    let gw = gw.to_string();
    table.lines().skip(1).find_map(|l| {
        let f: Vec<&str> = l.split_whitespace().collect();
        if f.first() != Some(&gw.as_str()) || f.last() != Some(&dev) {
            return None;
        }
        let flags = u32::from_str_radix(f.get(2)?.trim_start_matches("0x"), 16).ok()?;
        Some(flags & 2 != 0)
    })
}

async fn read(proc: &Path) -> Reading {
    let file = |n: &str| std::fs::read_to_string(proc.join(n));
    let r = |addr, state, ms| Reading { addr, state, ms };
    let Ok(routes) = file("net/route") else {
        return r(None, State::Unknown, None);
    };
    let Some((gw, dev)) = default_route(&routes) else {
        return r(None, State::NoRoute, None);
    };
    let Some(gw) = gw else {
        return r(None, State::Unknown, None);
    };
    // A second try, so that one lost packet says nothing.
    for _ in 0..2 {
        match trace::one(gw.into(), trace::Kind::Icmp, 0, 84, Duration::from_secs(1)).await {
            Reply::Reached(_, ms) => return r(Some(gw), State::Answers, Some(ms)),
            // Not permitted: a UDP packet still makes the kernel ask for the
            // hardware address.
            Reply::NotSent => {
                let wait = Duration::from_secs(1);
                if let Reply::Reached(_, ms) =
                    trace::one(gw.into(), trace::Kind::Udp, 0, 60, wait).await
                {
                    return r(Some(gw), State::Answers, Some(ms));
                }
            }
            _ => {}
        }
    }
    let state = match file("net/arp").ok().and_then(|t| neighbour(&t, gw, &dev)) {
        Some(true) => State::Silent,
        Some(false) => State::Gone,
        // No entry although packets were sent: a link without ARP.
        None => State::Unknown,
    };
    r(Some(gw), state, None)
}

static LATEST: Mutex<Option<(Instant, Reading)>> = Mutex::new(None);

fn lock() -> std::sync::MutexGuard<'static, Option<(Instant, Reading)>> {
    LATEST
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Look again, unless that happened within the last 50 seconds (this server
/// can be a Mother and a node at the same time).
pub async fn refresh(proc: &Path) {
    if lock().is_some_and(|l| l.0.elapsed() < Duration::from_secs(50)) {
        return;
    }
    let r = read(proc).await;
    *lock() = Some((Instant::now(), r));
}

/// The newest reading, if it is recent.
pub fn latest() -> Option<Reading> {
    lock()
        .filter(|l| l.0.elapsed() < Duration::from_secs(150))
        .map(|l| l.1)
}

#[cfg(test)]
mod tests {
    use super::*;

    const HEAD: &str = "Iface Destination Gateway Flags RefCnt Use Metric Mask MTU Window IRTT\n";

    /// As the kernel prints an address on this machine.
    fn hex(a: &str) -> String {
        let a: Ipv4Addr = a.parse().unwrap();
        format!("{:08X}", u32::from_ne_bytes(a.octets()))
    }

    #[test]
    fn the_default_route_with_the_lowest_metric_counts() {
        let (a, b, zero) = (hex("192.0.2.1"), hex("198.51.100.1"), hex("0.0.0.0"));
        let t = format!(
            "{HEAD}eth1 {zero} {b} 0003 0 0 200 {zero} 0 0 0\neth0 {zero} {a} 0003 0 0 100 {zero} 0 0 0\neth0 {a} {zero} 0001 0 0 0 FFFFFFFF 0 0 0\n"
        );
        assert_eq!(
            default_route(&t),
            Some((Some("192.0.2.1".parse().unwrap()), "eth0".into()))
        );
        let t = format!("{HEAD}ppp0 {zero} {zero} 0001 0 0 0 {zero} 0 0 0\n");
        assert_eq!(default_route(&t), Some((None, "ppp0".into())));
        assert_eq!(default_route(HEAD), None);
        // An unreachable route is no way out.
        let t = format!("{HEAD}* {zero} {zero} 0201 0 0 0 {zero} 0 0 0\n");
        assert_eq!(default_route(&t), None);
    }

    #[test]
    fn a_silent_gateway_with_a_hardware_address_is_there() {
        let t = "IP address HW type Flags HW address Mask Device\n192.0.2.1 0x1 0x2 02:00:00:00:00:01 * eth0\n192.0.2.2 0x1 0x0 00:00:00:00:00:00 * eth0\n";
        let ip = |s: &str| s.parse().unwrap();
        assert_eq!(neighbour(t, ip("192.0.2.1"), "eth0"), Some(true));
        assert_eq!(neighbour(t, ip("192.0.2.2"), "eth0"), Some(false));
        assert_eq!(neighbour(t, ip("192.0.2.1"), "eth1"), None);
        assert!(!State::Silent.failed() && State::Gone.failed());
    }

    #[tokio::test]
    async fn without_a_routing_table_nothing_is_claimed() {
        let d = tempfile::tempdir().unwrap();
        assert_eq!(read(d.path()).await.state, State::Unknown);
        std::fs::create_dir(d.path().join("net")).unwrap();
        std::fs::write(d.path().join("net/route"), HEAD).unwrap();
        assert_eq!(read(d.path()).await.state, State::NoRoute);
    }
}
