//! UDP request and reply, NTP and STUN.
//!
//! UDP has no handshake: sending a datagram proves nothing. Every type here
//! counts only a reply that its own validator accepts.

use super::{Ctx, Done, Fail, LATE, Samples, TargetSpec, dns, icmp, ms};
use std::net::{IpAddr, SocketAddr};
use std::time::{Duration, Instant};

/// `expect` value of a UDP monitor whose destination is a DNS server.
pub const UDP_DNS: &str = "dns";
/// The reserved example name asked in that mode (RFC 2606).
const UDP_DNS_NAME: &str = "example.com";

/// Send one request per sample and keep the reply that `valid` accepts.
/// `make` returns a request that differs per sample (nonce, transaction id).
async fn exchange<T>(
    cx: &mut Ctx,
    addr: SocketAddr,
    plan: (usize, Duration),
    make: impl Fn() -> Result<Vec<u8>, Fail>,
    valid: impl Fn(&[u8], &[u8], Instant) -> Result<T, &'static str>,
) -> Result<(T, tokio::net::UdpSocket), Fail> {
    let sock = icmp::datagram(addr, None).map_err(|e| match super::classify_connect(&e) {
        "family_unavailable" => Fail::unknown("connect", "family_unavailable"),
        "connect_error" => Fail::new("connect", "unreachable"),
        r => Fail::new("connect", r),
    })?;
    let (n, spacing) = plan;
    let mut sent: Vec<(Instant, Vec<u8>, Option<f64>)> = Vec::with_capacity(n);
    let mut best: Option<(f64, T)> = None;
    let mut why = "no_reply";
    let mut buf = [0u8; 2048];
    let first = Instant::now();
    loop {
        let now = Instant::now();
        if sent.len() < n && now >= first + spacing * sent.len() as u32 {
            let msg = make()?;
            if let Err(e) = sock.send(&msg).await {
                why = icmp::unreachable_reason(&e);
            }
            sent.push((Instant::now(), msg, None));
            continue;
        }
        let answered = sent.iter().filter(|s| s.2.is_some()).count();
        let until = if sent.len() < n {
            first + spacing * sent.len() as u32
        } else if answered == n {
            break;
        } else if n == 1 {
            cx.deadline
        } else {
            sent.last().map_or(cx.deadline, |s| s.0 + LATE)
        }
        .min(cx.deadline);
        if Instant::now() >= until && sent.len() == n || Instant::now() >= cx.deadline {
            break;
        }
        match tokio::time::timeout_at(until.into(), sock.recv(&mut buf)).await {
            Err(_) => {}
            // An ICMP error for one of our datagrams (port unreachable).
            Ok(Err(e)) => why = icmp::unreachable_reason(&e),
            Ok(Ok(len)) => {
                let mut wrong = "unexpected_reply";
                for s in sent.iter_mut().filter(|s| s.2.is_none()) {
                    match valid(&s.1, &buf[..len], s.0) {
                        Ok(v) => {
                            let rtt = ms(s.0.elapsed());
                            s.2 = Some(rtt);
                            if best.as_ref().is_none_or(|b| rtt < b.0) {
                                best = Some((rtt, v));
                            }
                            wrong = "";
                            break;
                        }
                        Err(e) => wrong = e,
                    }
                }
                if !wrong.is_empty() && sent.iter().any(|s| s.2.is_none()) {
                    why = wrong;
                }
            }
        }
    }
    cx.samples = Some(Samples(sent.into_iter().map(|s| s.2).collect()));
    match best {
        Some((_, v)) => Ok((v, sock)),
        None => Err(Fail::new("response", why).detail(addr.to_string())),
    }
}

fn answered(cx: &Ctx, detail: String) -> Result<Done, Fail> {
    let rtts = cx.samples.as_ref().map(Samples::rtts).unwrap_or_default();
    Ok(Done {
        stage: "response",
        latency_ms: Some(rtts.iter().sum::<f64>() / rtts.len().max(1) as f64),
        detail: Some(detail),
    })
}

fn random<const N: usize>() -> Result<[u8; N], Fail> {
    crate::secrets::random_bytes::<N>().map_err(|_| Fail::unknown("request", "rng"))
}

/// Three contracts: a DNS server (an answer to our own question), a custom
/// request whose reply contains `expect`, or an echo of our nonce.
pub(super) async fn check(spec: &TargetSpec, cx: &mut Ctx) -> Result<Done, Fail> {
    let addr = cx.resolve(&spec.host, spec.port()?).await?[0];
    let plan = icmp::schedule(spec, 3);
    let dns_mode = spec.expect.as_deref() == Some(UDP_DNS);
    let custom = spec.options.send.clone();
    let expect = spec.expect.clone().unwrap_or_default();
    let make = || {
        if dns_mode {
            let id = u16::from_be_bytes(random::<2>()?);
            return dns::encode_query(id, UDP_DNS_NAME, dns::TYPE_A)
                .map_err(|_| Fail::unknown("request", "encode"));
        }
        if let Some(c) = &custom {
            return Ok(super::text::unescape(c));
        }
        let nonce: String = random::<8>()?.iter().map(|b| format!("{b:02x}")).collect();
        Ok(format!("IVM-PROBE {nonce}\n").into_bytes())
    };
    let valid = |req: &[u8], reply: &[u8], _| {
        let ok = if dns_mode {
            dns::parse_response(reply)
                .is_ok_and(|r| r.id.to_be_bytes() == req[..2] && r.answers(UDP_DNS_NAME, 1))
        } else if custom.is_some() {
            super::text::contains(reply, &super::text::unescape(&expect))
        } else {
            super::text::contains(reply, &req[10..26])
        };
        if ok { Ok(()) } else { Err("unexpected_reply") }
    };
    exchange(cx, addr, plan, make, valid).await?;
    answered(cx, addr.to_string())
}

// -------------------------------------------------------------------- NTP

/// Seconds between the NTP era (1900) and the Unix epoch.
const NTP_UNIX: f64 = 2_208_988_800.0;

fn ntp_time(b: &[u8]) -> f64 {
    let word = |i: usize| f64::from(u32::from_be_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]));
    let s = word(0) + word(4) / 4_294_967_296.0;
    // Era 1 starts in 2036: small values are after it.
    if s < NTP_UNIX { s + 4_294_967_296.0 } else { s }
}

fn unix_now() -> f64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0.0, |d| d.as_secs_f64())
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Clock {
    /// Server clock minus this server's clock, in ms.
    offset_ms: f64,
    stratum: u8,
    root_dispersion_ms: f64,
    leap: u8,
}

/// Validate a server reply to `req` and compute the clock offset from the
/// four timestamps of RFC 5905.
fn ntp_reply(req: &[u8], b: &[u8], sent_at: f64, now: f64) -> Result<Clock, &'static str> {
    if b.len() < 48 {
        return Err("malformed_response");
    }
    // The server returns our (random) transmit timestamp as origin.
    if b[24..32] != req[40..48] {
        return Err("unexpected_reply");
    }
    if b[0] & 7 != 4 || !(1..=4).contains(&((b[0] >> 3) & 7)) {
        return Err("malformed_response");
    }
    match b[1] {
        0 => return Err("ntp_refused"),
        1..=15 => {}
        _ => return Err("ntp_unsynchronized"),
    }
    let leap = b[0] >> 6;
    if leap == 3 || b[40..48] == [0; 8] {
        return Err("ntp_unsynchronized");
    }
    let (rx, tx) = (
        ntp_time(&b[32..40]) - NTP_UNIX,
        ntp_time(&b[40..48]) - NTP_UNIX,
    );
    let disp = u32::from_be_bytes([b[8], b[9], b[10], b[11]]);
    Ok(Clock {
        offset_ms: ((rx - sent_at) + (tx - now)) / 2.0 * 1000.0,
        stratum: b[1],
        root_dispersion_ms: f64::from(disp) / 65_536.0 * 1000.0,
        leap,
    })
}

/// Reads the clock of a time server. The local clock is never changed.
pub(super) async fn ntp(spec: &TargetSpec, cx: &mut Ctx) -> Result<Done, Fail> {
    let addr = cx.resolve(&spec.host, spec.port()?).await?[0];
    let make = || {
        let mut m = vec![0u8; 48];
        m[0] = 0x23; // version 4, client
        // Random instead of the real time: a reply must return it, and the
        // server learns nothing about this clock.
        m[40..48].copy_from_slice(&random::<8>()?);
        Ok(m)
    };
    let valid = |req: &[u8], b: &[u8], at: Instant| {
        let now = unix_now();
        ntp_reply(req, b, now - at.elapsed().as_secs_f64(), now)
    };
    let mut plan = icmp::schedule(spec, 1);
    // Public time servers ask clients not to send bursts.
    plan.0 = plan.0.min(4);
    let (c, _) = exchange(cx, addr, plan, make, valid).await?;
    cx.fact("clock_offset", c.offset_ms);
    cx.fact("stratum", f64::from(c.stratum));
    cx.fact("root_dispersion", c.root_dispersion_ms);
    let leap = if c.leap > 0 {
        ", leap second announced"
    } else {
        ""
    };
    answered(
        cx,
        format!(
            "stratum {}, clock offset {:+.1} ms{leap}",
            c.stratum, c.offset_ms
        ),
    )
}

// ------------------------------------------------------------------- STUN

const COOKIE: [u8; 4] = [0x21, 0x12, 0xa4, 0x42];

/// The reflexive address in a Binding success response to `req` (RFC 8489).
fn stun_reply(req: &[u8], b: &[u8]) -> Result<SocketAddr, &'static str> {
    if b.len() < 20 || b[4..20] != req[4..20] {
        return Err("unexpected_reply");
    }
    match [b[0], b[1]] {
        [1, 1] => {}
        [1, 0x11] => return Err("stun_error"),
        _ => return Err("unexpected_reply"),
    }
    let len = usize::from(u16::from_be_bytes([b[2], b[3]]));
    let mut rest = b.get(20..20 + len).ok_or("malformed_response")?;
    let mut plain = None;
    while rest.len() >= 4 {
        let kind = u16::from_be_bytes([rest[0], rest[1]]);
        let n = usize::from(u16::from_be_bytes([rest[2], rest[3]]));
        let v = rest.get(4..4 + n).ok_or("malformed_response")?;
        if matches!(kind, 0x0020 | 0x0001) && matches!((n, v.get(1)), (8, Some(1)) | (20, Some(2)))
        {
            let mask: &[u8] = if kind == 0x0020 {
                &req[4..20]
            } else {
                &[0; 16]
            };
            let port = u16::from_be_bytes([v[2] ^ mask[0], v[3] ^ mask[1]]);
            let ip: Vec<u8> = v[4..].iter().zip(mask).map(|(a, m)| a ^ m).collect();
            let ip = match <[u8; 4]>::try_from(&ip[..]) {
                Ok(a) => IpAddr::from(a),
                Err(_) => {
                    IpAddr::from(<[u8; 16]>::try_from(&ip[..]).map_err(|_| "malformed_response")?)
                }
            };
            if kind == 0x0020 {
                return Ok(SocketAddr::new(ip, port));
            }
            plain = Some(SocketAddr::new(ip, port));
        }
        rest = rest.get(4 + n.div_ceil(4) * 4..).unwrap_or(&[]);
    }
    plain.ok_or("no_mapped_address")
}

/// A public address is shown only by its network part.
fn masked(ip: IpAddr) -> String {
    match ip {
        IpAddr::V4(a) => format!("{}.{}.x.x", a.octets()[0], a.octets()[1]),
        IpAddr::V6(a) => format!("{:x}:{:x}::x", a.segments()[0], a.segments()[1]),
    }
}

pub(super) async fn stun(spec: &TargetSpec, cx: &mut Ctx) -> Result<Done, Fail> {
    let addr = cx.resolve(&spec.host, spec.port()?).await?[0];
    let make = || {
        let mut m = vec![0, 1, 0, 0];
        m.extend_from_slice(&COOKIE);
        m.extend_from_slice(&random::<12>()?);
        Ok(m)
    };
    let plan = icmp::schedule(spec, 3);
    let (mapped, sock) = exchange(cx, addr, plan, make, |req, b, _| stun_reply(req, b)).await?;
    // One server shows whether addresses are translated, not which NAT it is.
    let local = sock.local_addr().ok();
    let nat = local.is_some_and(|l| l.ip() != mapped.ip());
    cx.fact("nat", f64::from(u8::from(nat)));
    cx.fact(
        "port_preserved",
        f64::from(u8::from(local.is_some_and(|l| l.port() == mapped.port()))),
    );
    answered(
        cx,
        format!(
            "seen as {}, {}",
            masked(mapped.ip()),
            if nat {
                "behind address translation"
            } else {
                "no address translation"
            }
        ),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ntp_offset_and_refusals() {
        let mut req = vec![0u8; 48];
        req[0] = 0x23;
        req[40..48].copy_from_slice(&[9, 8, 7, 6, 5, 4, 3, 2]);
        let mut r = vec![0u8; 48];
        (r[0], r[1]) = (0x24, 2);
        r[24..32].copy_from_slice(&req[40..48]);
        // Server clock: 1_700_000_000.5 on receive and transmit.
        let ts = (1_700_000_000u64 + 2_208_988_800) as u32;
        for at in [32, 40] {
            r[at..at + 4].copy_from_slice(&ts.to_be_bytes());
            r[at + 4..at + 8].copy_from_slice(&0x8000_0000u32.to_be_bytes());
        }
        // Local clock 2 s behind, 100 ms round trip.
        let c = ntp_reply(&req, &r, 1_699_999_998.45, 1_699_999_998.55).unwrap();
        assert!((c.offset_ms - 2000.0).abs() < 0.1, "{c:?}");
        assert_eq!(c.stratum, 2);
        for (at, v, why) in [
            (24, 0, "unexpected_reply"),
            (0, 0x23, "malformed_response"),
            (0, 0xe4, "ntp_unsynchronized"),
            (1, 0, "ntp_refused"),
            (1, 16, "ntp_unsynchronized"),
        ] {
            let mut bad = r.clone();
            bad[at] = v;
            assert_eq!(ntp_reply(&req, &bad, 0.0, 0.0), Err(why));
        }
        assert_eq!(
            ntp_reply(&req, &r[..47], 0.0, 0.0),
            Err("malformed_response")
        );
    }

    #[test]
    fn stun_mapped_addresses() {
        // RFC 5769, 2.2 and 2.3: sample IPv4 and IPv6 responses (address
        // attribute only).
        let mut req = vec![0, 1, 0, 0];
        req.extend_from_slice(&COOKIE);
        req.extend_from_slice(&[
            0xb7, 0xe7, 0xa7, 0x01, 0xbc, 0x34, 0xd6, 0x86, 0xfa, 0x87, 0xdf, 0xae,
        ]);
        let reply = |attr: &[u8]| {
            let mut r = vec![1, 1, 0, attr.len() as u8];
            r.extend_from_slice(&req[4..20]);
            r.extend_from_slice(attr);
            r
        };
        let v4 = reply(&[0, 0x20, 0, 8, 0, 1, 0xa1, 0x47, 0xe1, 0x12, 0xa6, 0x43]);
        assert_eq!(
            stun_reply(&req, &v4),
            Ok("192.0.2.1:32853".parse().unwrap())
        );
        let v6 = reply(&[
            0, 0x20, 0, 20, 0, 2, 0xa1, 0x47, 0x01, 0x13, 0xa9, 0xfa, 0xa5, 0xd3, 0xf1, 0x79, 0xbc,
            0x25, 0xf4, 0xb5, 0xbe, 0xd2, 0xb9, 0xd9,
        ]);
        assert_eq!(
            stun_reply(&req, &v6),
            Ok("[2001:db8:1234:5678:11:2233:4455:6677]:32853"
                .parse()
                .unwrap())
        );
        let mut other = v4.clone();
        other[19] ^= 1;
        assert_eq!(stun_reply(&req, &other), Err("unexpected_reply"));
        assert_eq!(stun_reply(&req, &reply(&[])), Err("no_mapped_address"));
        assert_eq!(stun_reply(&req, &v4[..26]), Err("malformed_response"));
        for n in 0..v6.len() {
            assert!(stun_reply(&req, &v6[..n]).is_err());
        }
        assert_eq!(masked("192.0.2.1".parse().unwrap()), "192.0.x.x");
    }
}
