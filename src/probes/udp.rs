//! UDP request and reply.
//!
//! UDP has no handshake: sending a datagram proves nothing. Only a reply that
//! matches the request counts.

use super::{Ctx, Done, Fail, LATE, Samples, TargetSpec, dns, icmp, ms};
use std::net::SocketAddr;
use std::time::{Duration, Instant};

/// `expect` value of a UDP monitor whose destination is a DNS server.
pub const UDP_DNS: &str = "dns";
/// The reserved example name asked in that mode (RFC 2606).
const UDP_DNS_NAME: &str = "example.com";

/// Send one request per sample and keep the reply that `valid` accepts.
/// `make` returns a request that differs per sample (nonce, transaction id).
async fn exchange(
    cx: &mut Ctx,
    addr: SocketAddr,
    plan: (usize, Duration),
    make: impl Fn() -> Result<Vec<u8>, Fail>,
    valid: impl Fn(&[u8], &[u8]) -> bool,
) -> Result<(), Fail> {
    let sock = icmp::datagram(addr, None).map_err(|e| match super::classify_connect(&e) {
        "family_unavailable" => Fail::unknown("connect", "family_unavailable"),
        "connect_error" => Fail::new("connect", "unreachable"),
        r => Fail::new("connect", r),
    })?;
    let (n, spacing) = plan;
    let mut sent: Vec<(Instant, Vec<u8>, Option<f64>)> = Vec::with_capacity(n);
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
                let mine = |x: &&mut (Instant, Vec<u8>, Option<f64>)| {
                    x.2.is_none() && valid(&x.1, &buf[..len])
                };
                match sent.iter_mut().find(mine) {
                    Some(x) => x.2 = Some(ms(x.0.elapsed())),
                    None => why = "unexpected_reply",
                }
            }
        }
    }
    let samples = Samples(sent.into_iter().map(|s| s.2).collect());
    let any = samples.0.iter().any(Option::is_some);
    cx.samples = Some(samples);
    if any {
        Ok(())
    } else {
        Err(Fail::new("response", why).detail(addr.to_string()))
    }
}

fn random<const N: usize>() -> Result<[u8; N], Fail> {
    crate::secrets::random_bytes::<N>().map_err(|_| Fail::unknown("request", "rng"))
}

/// Two contracts: a DNS server (an answer to our own question), or an echo of
/// our nonce.
pub(super) async fn check(spec: &TargetSpec, cx: &mut Ctx) -> Result<Done, Fail> {
    let addr = cx.resolve(&spec.host, spec.port()?).await?[0];
    let plan = icmp::schedule(spec, 3);
    let dns_mode = spec.expect.as_deref() == Some(UDP_DNS);
    let make = || {
        if dns_mode {
            let id = u16::from_be_bytes(random::<2>()?);
            return dns::encode_query(id, UDP_DNS_NAME, dns::TYPE_A)
                .map_err(|_| Fail::unknown("request", "encode"));
        }
        let nonce: String = random::<8>()?.iter().map(|b| format!("{b:02x}")).collect();
        Ok(format!("IVM-PROBE {nonce}\n").into_bytes())
    };
    let valid = |req: &[u8], reply: &[u8]| {
        if dns_mode {
            dns::parse_response(reply)
                .is_ok_and(|r| r.id.to_be_bytes() == req[..2] && r.answers(UDP_DNS_NAME, 1))
        } else {
            super::contains(reply, &req[10..26])
        }
    };
    exchange(cx, addr, plan, make, valid).await?;
    let rtts = cx.samples.as_ref().map(Samples::rtts).unwrap_or_default();
    let avg = rtts.iter().sum::<f64>() / rtts.len().max(1) as f64;
    super::done("response", avg, addr.to_string())
}
