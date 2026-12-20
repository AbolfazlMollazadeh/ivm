//! Offline country lookup for node addresses.
//!
//! The table is built from the public-domain (PDDL-1.0) iptoasn-country data
//! (`@ip-location-db/iptoasn-country`) and embedded in the binary: a lookup
//! sends nothing anywhere. [`update`] can replace it at run time with a newer
//! release of the same package, but only after the npm registry's signature
//! over the package integrity and the tarball's SHA-512 both verify.
//!
//! Private, reserved and documentation ranges have no country. Host names
//! are resolved through the system resolver only when the operator allows it
//! (on by default): a DNS query, never a connection to the address.

use std::collections::{HashMap, HashSet, VecDeque};
use std::net::IpAddr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, RwLock};

pub mod update;

static V4: &[u8] = include_bytes!("../assets/geoip/country-v4.bin");
static V6: &[u8] = include_bytes!("../assets/geoip/country-v6.bin");
/// Package version the embedded table was built from.
pub const EMBEDDED_VERSION: &str = "2.3.2026061719";

/// A table loaded from disk after an automatic update.
pub struct Loaded {
    pub v4: Vec<u8>,
    pub v6: Vec<u8>,
    pub version: String,
}

static ACTIVE: RwLock<Option<Arc<Loaded>>> = RwLock::new(None);

fn active() -> Option<Arc<Loaded>> {
    ACTIVE.read().unwrap_or_else(|e| e.into_inner()).clone()
}

/// Replace the in-memory table (already validated).
pub fn install(t: Loaded) {
    *ACTIVE.write().unwrap_or_else(|e| e.into_inner()) = Some(Arc::new(t));
}

/// Version of the table in use.
pub fn version() -> String {
    active().map_or_else(|| EMBEDDED_VERSION.to_string(), |t| t.version.clone())
}

/// Check a table's structure: record sizes, sorted boundaries, country codes,
/// plausible size, and a few stable allocations.
pub fn validate(v4: &[u8], v6: &[u8]) -> Result<(), String> {
    for (t, w, min) in [(v4, 4usize, 100_000usize), (v6, 8, 20_000)] {
        let rec = w + 2;
        if !t.len().is_multiple_of(rec) {
            return Err("table size is not a whole number of records".into());
        }
        let n = t.len() / rec;
        if !(min..=8_000_000).contains(&n) {
            return Err(format!("table has an implausible {n} entries"));
        }
        let mut prev: Option<u64> = None;
        for i in 0..n {
            let mut b = [0u8; 8];
            b[..w].copy_from_slice(&t[i * rec..i * rec + w]);
            let start = u64::from_le_bytes(b);
            if prev.is_some_and(|p| p >= start) {
                return Err("table boundaries are not sorted".into());
            }
            prev = Some(start);
            let cc = &t[i * rec + w..(i + 1) * rec];
            if cc != b"--" && !cc.iter().all(u8::is_ascii_uppercase) {
                return Err("table has an invalid country code".into());
            }
        }
    }
    // Long-standing allocations of large networks (AS15169, AS13335).
    for (ip, cc) in [("8.8.8.8", "US"), ("2001:4860:4860::8888", "US")] {
        let a: IpAddr = ip.parse().expect("static");
        let got = match a {
            IpAddr::V4(x) => search(v4, 4, u64::from(u32::from(x))),
            IpAddr::V6(x) => search(v6, 8, (u128::from(x) >> 64) as u64),
        };
        if got.as_deref() != Some(cc) {
            return Err(format!("sanity lookup of {ip} gave {got:?}"));
        }
    }
    Ok(())
}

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
    let t = active();
    let (v4, v6) = t.as_deref().map_or((V4, V6), |t| (&t.v4[..], &t.v6[..]));
    match ip {
        IpAddr::V4(a) => search(v4, 4, u64::from(u32::from(a))),
        IpAddr::V6(a) => match a.to_ipv4_mapped() {
            Some(m) => search(v4, 4, u64::from(u32::from(m))),
            None => search(v6, 8, (u128::from(a) >> 64) as u64),
        },
    }
}

/// The literal IP address in a node address such as `203.0.113.5`,
/// `[2001:db8::1]:443` or `203.0.113.5:8443`; host names give `None`.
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

/// The DNS host name in a node address (`node.example.com`,
/// `https://node.example.com:443/x`), when it is a syntactically valid
/// public-looking name. Literal IPs and single labels give `None`.
pub fn host_name(address: &str) -> Option<String> {
    if literal_ip(address).is_some() {
        return None;
    }
    let a = address.trim();
    let a = a.split_once("://").map_or(a, |(_, r)| r);
    let a = a.split(['/', '?', '#']).next()?;
    let a = a.rsplit_once('@').map_or(a, |(_, h)| h);
    let h = match a.rsplit_once(':') {
        Some((h, p)) if p.chars().all(|c| c.is_ascii_digit()) => h,
        _ => a,
    };
    let h = h.trim_end_matches('.').to_ascii_lowercase();
    let labels: Vec<&str> = h.split('.').collect();
    let ok = h.len() <= 253
        && labels.len() >= 2
        && labels.iter().all(|l| {
            !l.is_empty()
                && l.len() <= 63
                && !l.starts_with('-')
                && !l.ends_with('-')
                && l.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
        })
        && !labels.last()?.chars().all(|c| c.is_ascii_digit())
        && !matches!(
            *labels.last()?,
            "local" | "localhost" | "internal" | "lan" | "home" | "arpa"
        );
    ok.then_some(h)
}

/// What is known about a node host name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HostLookup {
    /// Resolution is turned off in Settings.
    Disabled,
    /// Queued; the background job resolves it within a minute.
    Pending,
    /// First public address the name resolves to.
    Resolved(IpAddr),
    /// The name does not resolve, or only to private addresses.
    Failed(&'static str),
}

struct Cached {
    result: HostLookup,
    expires_ms: i64,
}

#[derive(Default)]
struct Resolver {
    cache: HashMap<String, Cached>,
    queue: VecDeque<String>,
    queued: HashSet<String>,
}

static RESOLVE: AtomicBool = AtomicBool::new(true);
static RESOLVER: Mutex<Option<Resolver>> = Mutex::new(None);
const CACHE_MAX: usize = 1024;
const OK_TTL_MS: i64 = 6 * 3_600_000;
const FAIL_TTL_MS: i64 = 30 * 60_000;

fn now_ms() -> i64 {
    crate::domain::UnixMillis::now().0
}

pub fn set_resolve_hostnames(on: bool) {
    RESOLVE.store(on, Ordering::Relaxed);
    if !on {
        *RESOLVER.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }
}

pub fn resolve_hostnames() -> bool {
    RESOLVE.load(Ordering::Relaxed)
}

/// The cached answer for `host`, queueing it for resolution when unknown or
/// stale. Never blocks and never sends anything itself.
pub fn lookup_host(host: &str) -> HostLookup {
    if !resolve_hostnames() {
        return HostLookup::Disabled;
    }
    let mut g = RESOLVER.lock().unwrap_or_else(|e| e.into_inner());
    let r = g.get_or_insert_with(Resolver::default);
    let now = now_ms();
    if let Some(c) = r.cache.get(host)
        && c.expires_ms > now
    {
        return c.result.clone();
    }
    if r.queued.len() < 256 && r.queued.insert(host.to_string()) {
        r.queue.push_back(host.to_string());
    }
    r.cache
        .get(host)
        .map_or(HostLookup::Pending, |c| c.result.clone())
}

/// Resolve up to `max` queued names (DNS only, 3 s each).
pub async fn resolve_pending(max: usize) {
    for _ in 0..max {
        if !resolve_hostnames() {
            return;
        }
        let next = {
            let mut g = RESOLVER.lock().unwrap_or_else(|e| e.into_inner());
            g.as_mut().and_then(|r| r.queue.pop_front())
        };
        let Some(host) = next else { return };
        let res = tokio::time::timeout(
            std::time::Duration::from_secs(3),
            tokio::net::lookup_host((host.as_str(), 443)),
        )
        .await;
        let result = match res {
            Ok(Ok(addrs)) => {
                let all: Vec<IpAddr> = addrs.map(|a| a.ip()).collect();
                match all.iter().copied().find(|a| is_public(*a)) {
                    Some(ip) => HostLookup::Resolved(ip),
                    None if all.is_empty() => HostLookup::Failed("host name does not resolve"),
                    None => HostLookup::Failed("host name resolves only to private addresses"),
                }
            }
            Ok(Err(_)) => HostLookup::Failed("host name does not resolve"),
            Err(_) => HostLookup::Failed("DNS lookup timed out"),
        };
        store_resolution(&host, result);
    }
}

fn store_resolution(host: &str, result: HostLookup) {
    let ttl = if matches!(result, HostLookup::Resolved(_)) {
        OK_TTL_MS
    } else {
        FAIL_TTL_MS
    };
    let mut g = RESOLVER.lock().unwrap_or_else(|e| e.into_inner());
    let r = g.get_or_insert_with(Resolver::default);
    r.queued.remove(host);
    if r.cache.len() >= CACHE_MAX {
        let now = now_ms();
        r.cache.retain(|_, c| c.expires_ms > now);
        if r.cache.len() >= CACHE_MAX {
            r.cache.clear();
        }
    }
    r.cache.insert(
        host.to_string(),
        Cached {
            result,
            expires_ms: now_ms() + ttl,
        },
    );
}

#[cfg(test)]
pub(crate) fn seed_resolution(host: &str, ip: IpAddr) {
    store_resolution(host, HostLookup::Resolved(ip));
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

    #[test]
    fn host_names_are_extracted_conservatively() {
        assert_eq!(
            host_name("Node.Example.com:443").as_deref(),
            Some("node.example.com")
        );
        assert_eq!(
            host_name("https://n1.example.net/x").as_deref(),
            Some("n1.example.net")
        );
        for a in [
            "203.0.113.5",
            "[2001:db8::1]:443",
            "localhost",
            "printer.local",
            "a..b",
            "-x.example",
            "x.123",
            "",
        ] {
            assert_eq!(host_name(a), None, "{a}");
        }
    }

    #[test]
    fn the_embedded_table_passes_validation() {
        validate(V4, V6).unwrap();
        assert!(validate(&V4[..V4.len() - 1], V6).is_err());
        let mut bad = V4.to_vec();
        bad[4] = b'x';
        assert!(validate(&bad, V6).is_err());
    }
}
