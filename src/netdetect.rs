//! Find the address browsers should use to reach this server.
//!
//! Order: the source address of the default route when it is public, then
//! public addresses on real network interfaces, then (behind NAT) public
//! IP discovery over HTTPS from several independent providers, IPv6 only
//! when no IPv4 address is found. Loopback, private, link-local, CGNAT,
//! documentation and container or tunnel interfaces are never chosen, and
//! the SSH client's address is never consulted. Every step is bounded.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, UdpSocket};
use std::process::Command;
use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    DefaultRoute,
    Interface,
    External,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Detected {
    pub ip: IpAddr,
    pub source: Source,
}

/// Globally routable unicast address, by the IANA special-purpose tables.
pub fn is_public(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => is_public_v4(v4),
        IpAddr::V6(v6) => match v6.to_ipv4_mapped() {
            Some(v4) => is_public_v4(v4),
            None => is_public_v6(v6),
        },
    }
}

fn is_public_v4(ip: Ipv4Addr) -> bool {
    let o = ip.octets();
    !(ip.is_unspecified()
        || ip.is_loopback()
        || ip.is_private()
        || ip.is_link_local()
        || ip.is_broadcast()
        || ip.is_documentation()
        || ip.is_multicast()
        || o[0] == 0
        || (o[0] == 100 && (64..128).contains(&o[1])) // CGNAT
        || (o[0] == 192 && o[1] == 0 && o[2] == 0) // IETF protocol assignments
        || (o[0] == 198 && (18..20).contains(&o[1])) // benchmarking
        || o[0] >= 240)
}

fn is_public_v6(ip: Ipv6Addr) -> bool {
    let s = ip.segments();
    // Global unicast 2000::/3, minus documentation 2001:db8::/32.
    (s[0] & 0xe000) == 0x2000 && !(s[0] == 0x2001 && s[1] == 0x0db8)
}

const VIRTUAL_PREFIXES: &[&str] = &[
    "lo",
    "docker",
    "br-",
    "veth",
    "virbr",
    "cni",
    "flannel",
    "cali",
    "tun",
    "tap",
    "wg",
    "tailscale",
    "zt",
    "kube",
    "lxc",
    "lxd",
    "vmnet",
    "vboxnet",
    "podman",
    "weave",
    "dummy",
    "ipsec",
    "ppp",
];

fn virtual_iface(name: &str) -> bool {
    VIRTUAL_PREFIXES.iter().any(|p| name.starts_with(p))
}

/// Parse `ip -o addr show` output into (interface, address) pairs.
pub fn parse_ip_addr(text: &str) -> Vec<(String, IpAddr)> {
    let mut v = Vec::new();
    for line in text.lines() {
        let f: Vec<&str> = line.split_whitespace().collect();
        let (Some(name), Some(pos)) = (
            f.get(1),
            f.iter().position(|w| *w == "inet" || *w == "inet6"),
        ) else {
            continue;
        };
        let Some(addr) = f.get(pos + 1).and_then(|a| a.split('/').next()) else {
            continue;
        };
        if line.contains(" deprecated") || line.contains(" tentative") {
            continue;
        }
        if let Ok(ip) = addr.parse::<IpAddr>() {
            v.push((
                name.trim_end_matches(':')
                    .split('@')
                    .next()
                    .unwrap_or("")
                    .to_string(),
                ip,
            ));
        }
    }
    v
}

/// Public addresses on real interfaces (IPv4 first).
pub fn public_interface_addrs(pairs: &[(String, IpAddr)]) -> Vec<IpAddr> {
    let mut v: Vec<IpAddr> = pairs
        .iter()
        .filter(|(n, ip)| !virtual_iface(n) && is_public(*ip))
        .map(|(_, ip)| *ip)
        .collect();
    v.sort_by_key(|ip| ip.is_ipv6());
    v.dedup();
    v
}

/// Source address the kernel would use for the default route. A UDP
/// "connect" sends no packet.
fn route_source(v6: bool) -> Option<IpAddr> {
    let (bind, dst): (SocketAddr, SocketAddr) = if v6 {
        (
            "[::]:0".parse().ok()?,
            "[2001:4860:4860::8888]:53".parse().ok()?,
        )
    } else {
        ("0.0.0.0:0".parse().ok()?, "8.8.8.8:53".parse().ok()?)
    };
    let s = UdpSocket::bind(bind).ok()?;
    s.connect(dst).ok()?;
    Some(s.local_addr().ok()?.ip())
}

fn interface_pairs() -> Vec<(String, IpAddr)> {
    Command::new("ip")
        .args(["-o", "addr", "show", "scope", "global"])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| parse_ip_addr(&String::from_utf8_lossy(&o.stdout)))
        .unwrap_or_default()
}

const PROVIDERS: &[&str] = &[
    "https://api.ipify.org",
    "https://checkip.amazonaws.com",
    "https://ipv4.icanhazip.com",
    "https://ifconfig.me/ip",
];
const PROVIDERS_V6: &[&str] = &["https://api6.ipify.org", "https://ipv6.icanhazip.com"];

fn fetch_ip(url: &str, v6: bool, timeout: Duration) -> Option<IpAddr> {
    let o = Command::new("curl")
        .args([
            if v6 { "-6" } else { "-4" },
            "-fsS",
            "--proto",
            "=https",
            "--max-time",
            &timeout.as_secs().max(1).to_string(),
            "--max-filesize",
            "128",
            url,
        ])
        .output()
        .ok()
        .filter(|o| o.status.success())?;
    let t = String::from_utf8_lossy(&o.stdout);
    let ip: IpAddr = t.trim().parse().ok()?;
    (is_public(ip) && ip.is_ipv6() == v6).then_some(ip)
}

/// Ask independent providers; accept an address two of them agree on, or
/// the only answer when just one provider responds.
fn external(v6: bool) -> Option<IpAddr> {
    let list = if v6 { PROVIDERS_V6 } else { PROVIDERS };
    let mut seen: Vec<IpAddr> = Vec::new();
    for u in list {
        if let Some(ip) = fetch_ip(u, v6, Duration::from_secs(4)) {
            if seen.contains(&ip) {
                return Some(ip);
            }
            seen.push(ip);
        }
    }
    (seen.len() == 1).then(|| seen[0])
}

/// Run the detection. `allow_external` permits the HTTPS discovery step.
pub fn detect(allow_external: bool) -> Option<Detected> {
    let pairs = interface_pairs();
    let iface = public_interface_addrs(&pairs);
    for v6 in [false, true] {
        if let Some(ip) = route_source(v6).filter(|ip| is_public(*ip)) {
            return Some(Detected {
                ip,
                source: Source::DefaultRoute,
            });
        }
        if let Some(ip) = iface.iter().find(|ip| ip.is_ipv6() == v6) {
            return Some(Detected {
                ip: *ip,
                source: Source::Interface,
            });
        }
        if allow_external && let Some(ip) = external(v6) {
            return Some(Detected {
                ip,
                source: Source::External,
            });
        }
    }
    None
}

/// Text for a browser URL: IPv6 in brackets.
pub fn url_host(ip: IpAddr) -> String {
    match ip {
        IpAddr::V6(v6) => format!("[{v6}]"),
        IpAddr::V4(v4) => v4.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ip(s: &str) -> IpAddr {
        s.parse().unwrap()
    }

    #[test]
    fn public_classification() {
        for p in [
            "203.0.114.10",
            "178.105.50.225",
            "8.8.8.8",
            "2a01:4f8:1c1c:e9c9::1",
        ] {
            assert!(is_public(ip(p)), "{p}");
        }
        for n in [
            "127.0.0.1",
            "0.0.0.0",
            "10.1.2.3",
            "172.17.0.1",
            "192.168.1.5",
            "100.64.0.1",
            "169.254.1.1",
            "203.0.113.10",
            "198.18.0.1",
            "255.255.255.255",
            "::1",
            "fe80::1",
            "fd00::1",
            "2001:db8::1",
            "::",
            "::ffff:10.0.0.1",
        ] {
            assert!(!is_public(ip(n)), "{n}");
        }
    }

    #[test]
    fn interfaces_skip_virtual_and_private() {
        let text = "\
2: eth0    inet 178.105.50.225/32 metric 100 scope global dynamic eth0\\       valid_lft 85000sec
2: eth0    inet6 2a01:4f8:1c1c:e9c9::1/64 scope global \\       valid_lft forever
3: docker0    inet 172.17.0.1/16 brd 172.17.255.255 scope global docker0\\       valid_lft forever
4: wg0    inet 5.6.7.8/24 scope global wg0\\       valid_lft forever
5: ens4    inet 10.0.0.4/24 scope global ens4\\       valid_lft forever
6: veth12@if5    inet 9.9.9.9/32 scope global veth12\\       valid_lft forever";
        let pairs = parse_ip_addr(text);
        assert_eq!(pairs.len(), 6);
        assert_eq!(
            public_interface_addrs(&pairs),
            vec![ip("178.105.50.225"), ip("2a01:4f8:1c1c:e9c9::1")]
        );
    }

    #[test]
    fn ipv6_urls_use_brackets() {
        assert_eq!(url_host(ip("2a01:4f8::1")), "[2a01:4f8::1]");
        assert_eq!(url_host(ip("178.105.50.225")), "178.105.50.225");
    }
}
