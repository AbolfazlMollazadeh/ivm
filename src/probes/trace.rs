//! Hop-by-hop measurements without privileges: ICMP echo over datagram
//! sockets (UDP where echo is not permitted) with a hop limit, and the ICMP
//! errors that routers return, read from the socket's error queue.

use super::{Family, icmp::datagram, ms};
use nix::cmsg_space;
use nix::sys::socket::{
    ControlMessageOwned, MsgFlags, SockaddrStorage, recvmsg, setsockopt, sockopt,
};
use std::net::{IpAddr, SocketAddr};
use std::os::fd::AsRawFd;
use std::time::{Duration, Instant};
use tokio::io::Interest;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Reply {
    /// A router ended the packet's way at the hop limit.
    Hop(IpAddr, f64),
    /// The destination itself answered.
    Reached(IpAddr, f64),
    /// Someone reports that the destination cannot be reached.
    Refused(IpAddr, f64),
    /// Too large for a link; the link's size and who said so.
    TooBig(u32, Option<IpAddr>),
    Lost,
    /// This server could not send the packet.
    NotSent,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Icmp,
    Udp,
}

/// Which kind of packet this server may send.
pub fn kind(addr: IpAddr) -> Kind {
    let p = if addr.is_ipv4() {
        socket2::Protocol::ICMPV4
    } else {
        socket2::Protocol::ICMPV6
    };
    match datagram(SocketAddr::new(addr, 0), Some(p)) {
        Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied => Kind::Udp,
        _ => Kind::Icmp,
    }
}

const UDP_PORT: u16 = 33434;

/// One entry of the error queue.
fn queued(sock: &tokio::net::UdpSocket) -> std::io::Result<Option<(Raw, Option<IpAddr>)>> {
    sock.try_io(Interest::ERROR, || {
        let mut data = [0u8; 256];
        let mut iov = [std::io::IoSliceMut::new(&mut data)];
        let mut space = cmsg_space!(
            nix::libc::sock_extended_err,
            nix::libc::sockaddr_in6,
            nix::libc::sock_extended_err
        );
        let m = recvmsg::<SockaddrStorage>(
            sock.as_raw_fd(),
            &mut iov,
            Some(&mut space),
            MsgFlags::MSG_ERRQUEUE | MsgFlags::MSG_DONTWAIT,
        )
        .map_err(std::io::Error::from)?;
        for c in m.cmsgs().map_err(std::io::Error::from)? {
            let raw = |e: nix::libc::sock_extended_err| Raw {
                errno: e.ee_errno,
                origin: e.ee_origin,
                kind: e.ee_type,
                code: e.ee_code,
                info: e.ee_info,
            };
            match c {
                ControlMessageOwned::Ipv4RecvErr(e, a) => {
                    let ip = a
                        .map(|a| std::net::Ipv4Addr::from(u32::from_be(a.sin_addr.s_addr)))
                        .filter(|a| !a.is_unspecified());
                    return Ok(Some((raw(e), ip.map(IpAddr::V4))));
                }
                ControlMessageOwned::Ipv6RecvErr(e, a) => {
                    let ip = a
                        .map(|a| std::net::Ipv6Addr::from(a.sin6_addr.s6_addr))
                        .filter(|a| !a.is_unspecified());
                    return Ok(Some((raw(e), ip.map(IpAddr::V6))));
                }
                _ => {}
            }
        }
        Ok(None)
    })
}

struct Raw {
    errno: u32,
    /// 1: this server, 2: ICMP, 3: ICMPv6.
    origin: u8,
    kind: u8,
    code: u8,
    info: u32,
}

const EMSGSIZE: u32 = nix::libc::EMSGSIZE as u32;

/// Send one packet of `size` bytes (with the IP header) and wait for what
/// comes back. `ttl` 0 keeps the system's hop limit.
pub async fn one(addr: IpAddr, kind: Kind, ttl: u8, size: usize, wait: Duration) -> Reply {
    let v4 = addr.is_ipv4();
    let port = if kind == Kind::Udp {
        UDP_PORT + u16::from(ttl)
    } else {
        0
    };
    let proto = (kind == Kind::Icmp).then_some(if v4 {
        socket2::Protocol::ICMPV4
    } else {
        socket2::Protocol::ICMPV6
    });
    let Ok(sock) = datagram(SocketAddr::new(addr, port), proto) else {
        return Reply::NotSent;
    };
    let set = |ttl: i32| {
        if v4 {
            setsockopt(&sock, sockopt::Ipv4Ttl, &ttl)
        } else {
            setsockopt(&sock, sockopt::Ipv6Ttl, &ttl)
        }
    };
    if ttl > 0 && set(i32::from(ttl)).is_err() {
        return Reply::NotSent;
    }
    if !v4 {
        // Report a packet that does not fit instead of splitting it.
        let _ = setsockopt(&sock, sockopt::Ipv6DontFrag, &true);
    }
    let Ok(token) = crate::secrets::random_bytes::<8>() else {
        return Reply::NotSent;
    };
    let mut p = if kind == Kind::Icmp {
        vec![if v4 { 8 } else { 128 }, 0, 0, 0, 0, 0, 0, 1]
    } else {
        Vec::new()
    };
    p.extend_from_slice(&token);
    let head = if v4 { 20 } else { 40 } + if kind == Kind::Udp { 8 } else { 0 };
    p.resize(size.saturating_sub(head).max(p.len()), 0x49);
    let t0 = Instant::now();
    let until = tokio::time::Instant::from_std(t0 + wait);
    let sent = sock.send(&p).await;
    let mut buf = vec![0u8; 256];
    loop {
        // Errors first: they say more than the plain error of `recv`.
        match queued(&sock) {
            Ok(Some((e, from))) => {
                let t = ms(t0.elapsed());
                if e.errno == EMSGSIZE {
                    return Reply::TooBig(e.info, from);
                }
                let (exceeded, unreachable) = match e.origin {
                    2 => (e.kind == 11, e.kind == 3),
                    3 => (e.kind == 3, e.kind == 1),
                    _ => (false, false),
                };
                let Some(from) = from else { continue };
                if exceeded {
                    return Reply::Hop(from, t);
                }
                if unreachable {
                    let port_closed = kind == Kind::Udp && e.code == if v4 { 3 } else { 4 };
                    return if port_closed && from == addr {
                        Reply::Reached(from, t)
                    } else {
                        Reply::Refused(from, t)
                    };
                }
                continue;
            }
            Ok(None) => continue,
            Err(_) => {}
        }
        if let Err(e) = &sent {
            return if e.raw_os_error() == Some(nix::libc::EMSGSIZE) {
                Reply::TooBig(0, None)
            } else {
                Reply::NotSent
            };
        }
        match sock.try_recv(&mut buf) {
            Ok(n) => {
                let b = &buf[..n];
                let mine = match kind {
                    Kind::Icmp => {
                        b.first() == Some(&if v4 { 0 } else { 129 })
                            && b.get(8..16) == Some(&token[..])
                    }
                    Kind::Udp => true,
                };
                if mine {
                    return Reply::Reached(addr, ms(t0.elapsed()));
                }
                continue;
            }
            Err(e) if e.kind() != std::io::ErrorKind::WouldBlock => continue,
            Err(_) => {}
        }
        let ready = sock.ready(Interest::READABLE | Interest::ERROR);
        match tokio::time::timeout_at(until, ready).await {
            Ok(Ok(_)) => {}
            _ => return Reply::Lost,
        }
    }
}

/// One hop over all rounds.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Hop {
    pub ttl: u8,
    /// Several addresses: the path is shared between routers.
    pub addrs: Vec<IpAddr>,
    pub sent: u32,
    pub rtts: Vec<f64>,
    pub reached: bool,
    pub refused: bool,
}

impl Hop {
    pub fn loss_pct(&self) -> f64 {
        super::loss_pct(self.sent, self.rtts.len() as u32).unwrap_or(0.0)
    }
}

pub const MAX_HOPS: u8 = 30;

/// Trace the way to `addr` with `rounds` packets per hop, one round a
/// second. `on_round` tells the caller about progress.
pub async fn trace(addr: IpAddr, rounds: u32, max_hops: u8) -> (Kind, Vec<Hop>) {
    let kind = kind(addr);
    let max = max_hops.clamp(1, MAX_HOPS);
    let mut hops: Vec<Hop> = (1..=max)
        .map(|ttl| Hop {
            ttl,
            ..Hop::default()
        })
        .collect();
    for round in 0..rounds {
        let t0 = Instant::now();
        let mut set = tokio::task::JoinSet::new();
        for h in &hops {
            let ttl = h.ttl;
            set.spawn(async move {
                // Spread a little, so a router's error limit is not hit.
                tokio::time::sleep(Duration::from_millis(u64::from(ttl) * 10)).await;
                (
                    ttl,
                    one(addr, kind, ttl, 60, Duration::from_millis(1500)).await,
                )
            });
        }
        while let Some(Ok((ttl, r))) = set.join_next().await {
            let Some(h) = hops.iter_mut().find(|h| h.ttl == ttl) else {
                continue;
            };
            h.sent += 1;
            let mut heard = |a: IpAddr, t: f64| {
                if !h.addrs.contains(&a) && h.addrs.len() < 4 {
                    h.addrs.push(a);
                }
                h.rtts.push(t);
            };
            match r {
                Reply::Hop(a, t) => heard(a, t),
                Reply::Reached(a, t) => {
                    heard(a, t);
                    h.reached = true;
                }
                Reply::Refused(a, t) => {
                    heard(a, t);
                    h.refused = true;
                }
                Reply::NotSent => h.sent -= 1,
                Reply::Lost | Reply::TooBig(..) => {}
            }
        }
        // Later hops only repeat the destination.
        if let Some(end) = hops.iter().find(|h| h.reached || h.refused).map(|h| h.ttl) {
            hops.retain(|h| h.ttl <= end);
        }
        if round + 1 < rounds {
            tokio::time::sleep(Duration::from_secs(1).saturating_sub(t0.elapsed())).await;
        }
    }
    // Silence after the last answering hop says nothing per hop.
    let last = hops
        .iter()
        .rposition(|h| !h.rtts.is_empty())
        .map_or(0, |i| i + 1);
    hops.truncate((last + 1).min(hops.len()));
    if hops.last().is_some_and(|h| h.rtts.is_empty()) && last > 0 && hops[last - 1].reached {
        hops.truncate(last);
    }
    (kind, hops)
}

// --------------------------------------------------------------------- MTU

#[derive(Debug, Clone, PartialEq)]
pub struct Mtu {
    /// Size of this server's own link.
    pub local: u32,
    /// Largest packet that was answered.
    pub path: u32,
    /// The router that named the limit; `None`: nobody did.
    pub reported_by: Option<IpAddr>,
    /// Larger packets vanish without the message senders depend on.
    pub black_hole: bool,
}

/// Size of the link this server uses towards `addr`.
fn local_mtu(addr: IpAddr) -> Option<u32> {
    let s = std::net::UdpSocket::bind(if addr.is_ipv4() {
        "0.0.0.0:0"
    } else {
        "[::]:0"
    })
    .ok()?;
    s.connect((addr, 9)).ok()?;
    let me = s.local_addr().ok()?.ip();
    let name = nix::ifaddrs::getifaddrs().ok()?.find_map(|i| {
        let a = i.address?;
        let ip = match (a.as_sockaddr_in(), a.as_sockaddr_in6()) {
            (Some(v4), _) => IpAddr::V4(v4.ip()),
            (_, Some(v6)) => IpAddr::V6(v6.ip()),
            _ => return None,
        };
        (ip == me).then_some(i.interface_name)
    })?;
    std::fs::read_to_string(format!("/sys/class/net/{name}/mtu"))
        .ok()?
        .trim()
        .parse()
        .ok()
}

/// Measure the largest packet the path carries. `Err`: why it cannot be
/// measured.
pub async fn mtu(addr: IpAddr) -> Result<Mtu, &'static str> {
    if kind(addr) == Kind::Udp {
        return Err("this server may not send ICMP echo without privileges");
    }
    let base: u32 = if addr.is_ipv4() { 576 } else { 1280 };
    let local = local_mtu(addr).unwrap_or(1500).min(9216);
    // Three tries, so ordinary loss is not taken for a limit.
    let test = async |size: u32| {
        let mut r = Reply::Lost;
        for _ in 0..3 {
            r = one(
                addr,
                Kind::Icmp,
                0,
                size as usize,
                Duration::from_millis(1000),
            )
            .await;
            if r != Reply::Lost {
                break;
            }
        }
        r
    };
    if !matches!(test(base).await, Reply::Reached(..)) {
        return Err("the destination does not answer ICMP echo");
    }
    let mut out = Mtu {
        local,
        path: base,
        reported_by: None,
        black_hole: false,
    };
    let (mut low, mut high) = (base, local);
    let mut size = local;
    // Every message must lower the limit, so this ends.
    while size > low {
        match test(size).await {
            Reply::Reached(..) => {
                low = size;
                if size == high {
                    break;
                }
            }
            Reply::TooBig(m, by) => {
                // Sizes below the minimum are nonsense or an attack.
                high = if m >= base && m < size { m } else { size - 1 };
                if by.is_some() {
                    out.reported_by = by;
                }
                size = high;
                continue;
            }
            Reply::Lost => {
                out.black_hole = true;
                high = size - 1;
            }
            _ => return Err("the destination stopped answering"),
        }
        size = low + (high - low).div_ceil(2);
    }
    out.path = low;
    if out.reported_by.is_some() && !out.black_hole {
        return Ok(out);
    }
    out.black_hole &= low < local;
    Ok(out)
}

/// Echo requests every `every` until `stop`; answered round-trip times and
/// the number sent.
pub async fn ping_until(
    addr: IpAddr,
    every: Duration,
    stop: tokio_util::sync::CancellationToken,
) -> (Vec<f64>, u32) {
    let k = kind(addr);
    let mut set = tokio::task::JoinSet::new();
    let mut sent = 0;
    let mut tick = tokio::time::interval(every);
    loop {
        tokio::select! {
            () = stop.cancelled() => break,
            _ = tick.tick() => {
                sent += 1;
                set.spawn(one(addr, k, 0, 60, Duration::from_secs(2)));
            }
        }
    }
    let mut rtts = Vec::new();
    while let Some(r) = set.join_next().await {
        if let Ok(Reply::Reached(_, t)) = r {
            rtts.push(t);
        }
    }
    (rtts, sent)
}

/// First allowed address of a host in one family.
pub async fn address(host: &str, family: Family) -> Result<IpAddr, String> {
    let ip = match host.parse::<IpAddr>() {
        Ok(ip) => vec![ip],
        Err(_) => tokio::time::timeout(Duration::from_secs(5), tokio::net::lookup_host((host, 0)))
            .await
            .map_err(|_| "the name was not resolved in time".to_string())?
            .map_err(|_| "the name cannot be resolved".to_string())?
            .map(|a| a.ip())
            .collect(),
    };
    let mine: Vec<IpAddr> = ip.into_iter().filter(|i| family.matches(i)).collect();
    if mine.is_empty() {
        return Err(format!(
            "the destination has no {} address",
            if family == Family::V4 { "IPv4" } else { "IPv6" }
        ));
    }
    mine.into_iter()
        .find(|i| !super::forbidden(i))
        .ok_or_else(|| "this address is never measured".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn loopback_is_one_hop_with_the_link_size() {
        let lo: IpAddr = "127.0.0.1".parse().unwrap();
        let (_, h) = trace(lo, 2, 5).await;
        assert_eq!(h.len(), 1, "{h:?}");
        assert!(h[0].reached && h[0].addrs == [lo] && h[0].rtts.len() == 2);
        if kind(lo) == Kind::Icmp {
            let m = mtu(lo).await.unwrap();
            assert_eq!((m.path, m.black_hole), (m.local, false), "{m:?}");
        }
    }

    /// Needs the network of `tests/lab/run.sh` (private namespaces).
    #[tokio::test]
    #[ignore = "needs the network lab"]
    async fn lab_path() {
        let want = std::env::var("IVM_LAB_MTU").expect("set by the lab");
        let host = std::env::var("IVM_LAB_HOST").expect("set by the lab");
        let to: IpAddr = host.parse().unwrap();
        let (_, h) = trace(to, 3, 10).await;
        assert_eq!(h.len(), 2, "{h:?}");
        assert!(
            !h[0].reached && h[1].reached && h[0].addrs[0] != to,
            "{h:?}"
        );
        let m = mtu(to).await.unwrap();
        let hole = std::env::var("IVM_LAB_HOLE").is_ok();
        assert_eq!(m.path.to_string(), want, "{m:?}");
        assert_eq!(m.black_hole, hole, "{m:?}");
        assert_eq!(m.reported_by.is_some(), !hole, "{m:?}");
        println!("measured {m:?}");
    }
}
