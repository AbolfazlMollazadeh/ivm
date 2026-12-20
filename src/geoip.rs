//! Offline country lookup for node addresses.
//!
//! The table is built by `tools/geoip_build.py` from the public-domain
//! (PDDL-1.0) iptoasn-country data and embedded in the binary: a lookup sends
//! nothing anywhere. Only literal public IP addresses are looked up; private,
//! reserved and documentation ranges, and host names, have no country.

use std::net::IpAddr;

static V4: &[u8] = include_bytes!("../assets/geoip/country-v4.bin");
static V6: &[u8] = include_bytes!("../assets/geoip/country-v6.bin");

fn search(table: &[u8], width: usize, key: u64) -> Option<String> {
    let rec = width + 2;
    let n = table.len() / rec;
    let start = |i: usize| {
        let mut b = [0u8; 8];
        b[..width].copy_from_slice(&table[i * rec..i * rec + width]);
        u64::from_le_bytes(b)
    };
    // Last entry whose start <= key.
    let (mut lo, mut hi) = (0usize, n);
    while lo < hi {
        let mid = (lo + hi) / 2;
        if start(mid) <= key {
            lo = mid + 1;
        } else {
            hi = mid;
        }
    }
    if lo == 0 {
        return None;
    }
    let cc = &table[(lo - 1) * rec + width..lo * rec];
    (cc != b"--" && cc.iter().all(u8::is_ascii_uppercase))
        .then(|| String::from_utf8_lossy(cc).into_owned())
}

/// Whether the address is publicly routable (a GeoIP answer means something).
pub fn is_public(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(a) => {
            let o = a.octets();
            !(a.is_private()
                || a.is_loopback()
                || a.is_link_local()
                || a.is_broadcast()
                || a.is_unspecified()
                || a.is_documentation()
                || o[0] == 0
                || (o[0] == 100 && (64..128).contains(&o[1]))
                || o[0] >= 224)
        }
        IpAddr::V6(a) => {
            let s = a.segments();
            !(a.is_loopback()
                || a.is_unspecified()
                || (s[0] & 0xfe00) == 0xfc00
                || (s[0] & 0xffc0) == 0xfe80
                || s[0] == 0x2001 && s[1] == 0x0db8
                || (s[0] & 0xff00) == 0xff00)
                && a.to_ipv4_mapped()
                    .is_none_or(|v4| is_public(IpAddr::V4(v4)))
        }
    }
}

/// ISO 3166 alpha-2 country of a public address, from the embedded table.
pub fn country(ip: IpAddr) -> Option<String> {
    if !is_public(ip) {
        return None;
    }
    match ip {
        IpAddr::V4(a) => search(V4, 4, u64::from(u32::from(a))),
        IpAddr::V6(a) => match a.to_ipv4_mapped() {
            Some(v4) => country(IpAddr::V4(v4)),
            None => search(V6, 8, (u128::from(a) >> 64) as u64),
        },
    }
}

/// The literal IP address in a node address such as `203.0.113.5`,
/// `[2001:db8::1]:443` or `203.0.113.5:8443`; host names give `None`
/// (they are never resolved for location).
pub fn literal_ip(address: &str) -> Option<IpAddr> {
    let a = address.trim();
    let a = a.split_once("://").map_or(a, |(_, r)| r);
    let a = a.split('/').next().unwrap_or(a);
    if let Ok(ip) = a.parse() {
        return Some(ip);
    }
    if let Some(rest) = a.strip_prefix('[') {
        return rest.split(']').next()?.parse().ok();
    }
    a.rsplit_once(':').and_then(|(h, _)| h.parse().ok())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lookups_match_the_source_ranges_and_skip_private_addresses() {
        // Rows from the source CSV: 1.0.0.0-1.0.0.255 US, 1.0.4.0-1.0.7.255 AU.
        assert_eq!(country("1.0.0.7".parse().unwrap()).as_deref(), Some("US"));
        assert_eq!(country("1.0.5.1".parse().unwrap()).as_deref(), Some("AU"));
        assert_eq!(
            country("1.0.2.1".parse().unwrap()),
            None,
            "gap between ranges"
        );
        for p in [
            "10.1.2.3",
            "192.168.1.1",
            "127.0.0.1",
            "100.64.0.1",
            "198.51.100.7",
            "::1",
            "fd00::1",
            "2001:db8::1",
        ] {
            assert_eq!(country(p.parse().unwrap()), None, "{p}");
        }
        assert_eq!(
            country("::ffff:1.0.0.7".parse().unwrap()).as_deref(),
            Some("US")
        );
        assert!(V4.len().is_multiple_of(6) && V6.len().is_multiple_of(10));
    }

    #[test]
    fn only_literal_addresses_are_located() {
        assert_eq!(literal_ip("203.0.113.5"), "203.0.113.5".parse().ok());
        assert_eq!(literal_ip("203.0.113.5:8443"), "203.0.113.5".parse().ok());
        assert_eq!(literal_ip("[2001:db8::1]:443"), "2001:db8::1".parse().ok());
        assert_eq!(literal_ip("2001:db8::1"), "2001:db8::1".parse().ok());
        assert_eq!(
            literal_ip("https://203.0.113.5:2096/path"),
            "203.0.113.5".parse().ok()
        );
        assert_eq!(literal_ip("node.example.com"), None);
        assert_eq!(literal_ip("node.example.com:443"), None);
    }
}
