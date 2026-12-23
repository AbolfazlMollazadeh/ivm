//! ICMP echo over an unprivileged datagram socket.
//!
//! Requests leave on schedule, whether or not earlier ones were answered, so
//! loss never makes a check longer; replies are matched by sequence number
//! and a random token in the payload.

use super::{Ctx, Done, Fail, Family, LATE, SAMPLES, SPACING, Samples, TargetSpec, ms};
use std::time::{Duration, Instant};

/// A connected, non-blocking socket that also reports ICMP errors.
pub(super) fn datagram(
    addr: std::net::SocketAddr,
    protocol: Option<socket2::Protocol>,
) -> std::io::Result<tokio::net::UdpSocket> {
    use nix::sys::socket::{setsockopt, sockopt};
    let s = socket2::Socket::new(
        socket2::Domain::for_address(addr),
        socket2::Type::DGRAM,
        protocol,
    )?;
    s.set_nonblocking(true)?;
    if addr.is_ipv4() {
        setsockopt(&s, sockopt::Ipv4RecvErr, &true)?;
    } else {
        setsockopt(&s, sockopt::Ipv6RecvErr, &true)?;
    }
    s.connect(&addr.into())?;
    tokio::net::UdpSocket::from_std(s.into())
}

/// Samples and spacing of one check; the last request leaves by half time.
pub(super) fn schedule(spec: &TargetSpec, default: u8) -> (usize, Duration) {
    let n = usize::from(spec.options.samples.unwrap_or(default).clamp(1, 20));
    let wanted = spec
        .options
        .spacing_ms
        .map_or(SPACING, |m| Duration::from_millis(u64::from(m)));
    (n, wanted.min(spec.timeout / 2 / n as u32))
}

pub(super) fn unreachable_reason(e: &std::io::Error) -> &'static str {
    match super::classify_connect(e) {
        "connect_error" => "unreachable",
        r => r,
    }
}

pub(super) async fn check(spec: &TargetSpec, cx: &mut Ctx) -> Result<Done, Fail> {
    let addr = cx.resolve(&spec.host, 0).await?[0];
    let v4 = cx.family == Family::V4;
    let sock = datagram(
        addr,
        Some(if v4 {
            socket2::Protocol::ICMPV4
        } else {
            socket2::Protocol::ICMPV6
        }),
    )
    .map_err(|e| match e.kind() {
        std::io::ErrorKind::PermissionDenied => Fail::unknown("icmp", "icmp_not_permitted")
            .detail("unprivileged ICMP is disabled on this server (net.ipv4.ping_group_range)"),
        std::io::ErrorKind::NetworkUnreachable | std::io::ErrorKind::HostUnreachable => {
            Fail::new("icmp", unreachable_reason(&e))
        }
        std::io::ErrorKind::AddrNotAvailable => Fail::unknown("icmp", "family_unavailable"),
        _ => Fail::unknown("icmp", "icmp_socket_unavailable"),
    })?;
    let token = crate::secrets::random_bytes::<16>().map_err(|_| Fail::unknown("icmp", "rng"))?;
    let (n, spacing) = schedule(spec, SAMPLES);
    let mut out: Vec<(Instant, Option<f64>)> = Vec::with_capacity(n);
    let mut error = None;
    let mut buf = [0u8; 256];
    let first = Instant::now();
    loop {
        let now = Instant::now();
        if out.len() < n && now >= first + spacing * out.len() as u32 {
            let seq = out.len() as u16;
            // Type, code, checksum and identifier (set by the kernel), sequence.
            let mut p = vec![if v4 { 8 } else { 128 }, 0, 0, 0, 0, 0];
            p.extend_from_slice(&seq.to_be_bytes());
            p.extend_from_slice(&token);
            p.extend_from_slice(&[0x49; 32]);
            out.push((Instant::now(), None));
            if let Err(e) = sock.send(&p).await {
                error = Some(e);
            }
            continue;
        }
        let answered = out.iter().filter(|s| s.1.is_some()).count();
        let until = if out.len() < n {
            first + spacing * out.len() as u32
        } else if answered == n {
            break;
        } else {
            out.last().map_or(cx.deadline, |s| s.0 + LATE)
        }
        .min(cx.deadline);
        if Instant::now() >= cx.deadline || (out.len() == n && Instant::now() >= until) {
            break;
        }
        match tokio::time::timeout_at(until.into(), sock.recv(&mut buf)).await {
            Err(_) => {}
            Ok(Err(e)) => error = Some(e),
            Ok(Ok(len)) => {
                let b = &buf[..len];
                let reply = b.first() == Some(&if v4 { 0 } else { 129 });
                if reply && b.get(8..24) == Some(&token[..]) {
                    let seq = usize::from(u16::from_be_bytes([b[6], b[7]]));
                    if let Some(s) = out.get_mut(seq)
                        && s.1.is_none()
                    {
                        s.1 = Some(ms(s.0.elapsed()));
                    }
                }
            }
        }
    }
    let samples = Samples(out.into_iter().map(|s| s.1).collect());
    let any = samples.0.iter().any(Option::is_some);
    cx.samples = Some(samples);
    if any {
        return Ok(Done {
            stage: "icmp",
            latency_ms: None,
            detail: Some(addr.ip().to_string()),
        });
    }
    Err(Fail::new(
        "icmp",
        error.as_ref().map_or("no_replies", unreachable_reason),
    )
    .detail(addr.ip().to_string()))
}
