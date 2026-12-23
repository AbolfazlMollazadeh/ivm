//! WireGuard (F07) end-to-end test without a TUN device or privileges.
//!
//! * boringtun performs the Noise IK handshake over a UDP socket to the
//!   approved endpoint. A completed handshake (the peer's authenticated
//!   response) is the stage-3 evidence; without it the test fails closed.
//! * smoltcp provides a userspace TCP/IP stack on the tunnel address, so the
//!   stage-4 HTTPS request runs inside the tunnel. There is no other route:
//!   if the tunnel breaks, the request cannot reach the destination.
//! * The destination host must be an IP literal or is resolved locally
//!   (with the address policy) and then reached through the tunnel.

use std::collections::VecDeque;
use std::net::{IpAddr, SocketAddr};
use std::time::{Duration, Instant};

use base64::Engine as _;
use boringtun::noise::{Tunn, TunnResult};
use boringtun::x25519::{PublicKey, StaticSecret};
use smoltcp::iface::{Config, Interface, SocketHandle, SocketSet};
use smoltcp::phy::{self, ChecksumCapabilities, Device, DeviceCapabilities, Medium};
use smoltcp::socket::tcp;
use smoltcp::wire::{HardwareAddress, IpAddress, IpCidr};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::net::UdpSocket;

use super::{Destination, Env, Outcome, TestResult, Timings, https_request, ms};
use crate::subs::parse::ProxyConfig;

pub const MAX_PACKET: usize = 65535;

/// Parsed WireGuard parameters from a share link.
pub struct WgParams {
    pub private: [u8; 32],
    pub peer_public: [u8; 32],
    pub preshared: Option<[u8; 32]>,
    pub address: IpCidr,
    pub mtu: usize,
}

fn key(s: &str) -> Result<[u8; 32], String> {
    let s = s.trim().replace(' ', "+");
    let s = s.as_str();
    let v = base64::engine::general_purpose::STANDARD
        .decode(s)
        .or_else(|_| base64::engine::general_purpose::URL_SAFE.decode(s))
        .map_err(|_| "a WireGuard key is not valid base64".to_string())?;
    v.try_into()
        .map_err(|_| "a WireGuard key must be 32 bytes".to_string())
}

pub fn params(c: &ProxyConfig) -> Result<WgParams, String> {
    let address = c.extra.get("address").ok_or("missing interface address")?;
    // Several addresses may be listed; the first IPv4 one carries the test.
    let first = address
        .split(',')
        .map(str::trim)
        .find(|a| !a.contains(':'))
        .or_else(|| address.split(',').next())
        .unwrap_or("");
    let (ip, prefix) = first
        .split_once('/')
        .unwrap_or((first, if first.contains(':') { "128" } else { "32" }));
    let ip: IpAddr = ip
        .parse()
        .map_err(|_| "invalid interface address".to_string())?;
    let prefix: u8 = prefix
        .parse()
        .map_err(|_| "invalid interface prefix".to_string())?;
    let mtu = c
        .extra
        .get("mtu")
        .and_then(|m| m.parse().ok())
        .unwrap_or(1420usize)
        .clamp(576, 1500);
    if c.extra
        .get("reserved")
        .is_some_and(|r| !r.trim().is_empty() && r.trim() != "0,0,0")
    {
        return Err("WireGuard 'reserved' bytes (a WARP extension) are not supported".into());
    }
    Ok(WgParams {
        private: key(&c.secret)?,
        peer_public: key(c.extra.get("public_key").ok_or("missing peer public key")?)?,
        preshared: c
            .extra
            .get("presharedkey")
            .filter(|p| !p.is_empty())
            .map(|p| key(p))
            .transpose()?,
        address: IpCidr::new(IpAddress::from(ip), prefix),
        mtu,
    })
}

/// Packet queues between smoltcp and the tunnel.
pub struct Queues {
    pub rx: VecDeque<Vec<u8>>,
    pub tx: VecDeque<Vec<u8>>,
    pub mtu: usize,
}

pub struct Rx(Vec<u8>);
pub struct Tx<'a>(&'a mut VecDeque<Vec<u8>>);

impl phy::RxToken for Rx {
    fn consume<R, F: FnOnce(&[u8]) -> R>(self, f: F) -> R {
        f(&self.0)
    }
}

impl phy::TxToken for Tx<'_> {
    fn consume<R, F: FnOnce(&mut [u8]) -> R>(self, len: usize, f: F) -> R {
        let mut b = vec![0u8; len];
        let r = f(&mut b);
        self.0.push_back(b);
        r
    }
}

impl Device for Queues {
    type RxToken<'a> = Rx;
    type TxToken<'a> = Tx<'a>;
    fn capabilities(&self) -> DeviceCapabilities {
        let mut c = DeviceCapabilities::default();
        c.medium = Medium::Ip;
        c.max_transmission_unit = self.mtu;
        c.checksum = ChecksumCapabilities::default();
        c
    }
    fn receive(&mut self, _t: smoltcp::time::Instant) -> Option<(Rx, Tx<'_>)> {
        let p = self.rx.pop_front()?;
        Some((Rx(p), Tx(&mut self.tx)))
    }
    fn transmit(&mut self, _t: smoltcp::time::Instant) -> Option<Tx<'_>> {
        Some(Tx(&mut self.tx))
    }
}

/// One tunnel endpoint: a WireGuard session plus a userspace IP stack.
pub struct Endpoint {
    pub udp: UdpSocket,
    pub peer: Option<SocketAddr>,
    pub tunn: Tunn,
    pub dev: Queues,
    pub iface: Interface,
    pub sockets: SocketSet<'static>,
    t0: Instant,
}

impl Endpoint {
    pub fn new(
        udp: UdpSocket,
        peer: Option<SocketAddr>,
        tunn: Tunn,
        addrs: &[IpCidr],
        mtu: usize,
    ) -> Self {
        let mut dev = Queues {
            rx: VecDeque::new(),
            tx: VecDeque::new(),
            mtu,
        };
        let t0 = Instant::now();
        let mut iface = Interface::new(
            Config::new(HardwareAddress::Ip),
            &mut dev,
            smoltcp::time::Instant::from_millis(0),
        );
        iface.update_ip_addrs(|a| {
            for c in addrs {
                let _ = a.push(*c);
            }
        });
        for c in addrs {
            match c.address() {
                IpAddress::Ipv4(v4) => {
                    let _ = iface.routes_mut().add_default_ipv4_route(v4);
                }
                IpAddress::Ipv6(v6) => {
                    let _ = iface.routes_mut().add_default_ipv6_route(v6);
                }
            }
        }
        Self {
            udp,
            peer,
            tunn,
            dev,
            iface,
            sockets: SocketSet::new(vec![]),
            t0,
        }
    }

    fn now(&self) -> smoltcp::time::Instant {
        smoltcp::time::Instant::from_millis(self.t0.elapsed().as_millis() as i64)
    }

    async fn send(&self, b: &[u8]) {
        if let Some(p) = self.peer {
            let _ = self.udp.send_to(b, p).await;
        }
    }

    /// Feed one received datagram; returns true if it carried session data.
    pub async fn input(&mut self, from: SocketAddr, data: &[u8]) {
        if self.peer.is_none() {
            self.peer = Some(from);
        }
        if Some(from) != self.peer {
            return;
        }
        let mut out = vec![0u8; MAX_PACKET];
        let mut res_packet: Option<Vec<u8>> = None;
        let mut first = true;
        loop {
            let r = if first {
                self.tunn.decapsulate(None, data, &mut out)
            } else {
                self.tunn.decapsulate(None, &[], &mut out)
            };
            first = false;
            match r {
                TunnResult::WriteToNetwork(p) => {
                    let p = p.to_vec();
                    self.send(&p).await;
                }
                TunnResult::WriteToTunnelV4(p, _) | TunnResult::WriteToTunnelV6(p, _) => {
                    res_packet = Some(p.to_vec());
                    break;
                }
                TunnResult::Done | TunnResult::Err(_) => break,
            }
        }
        if let Some(p) = res_packet {
            self.dev.rx.push_back(p);
        }
    }

    /// Run smoltcp and send everything it produced through the tunnel.
    pub async fn flush(&mut self) {
        let now = self.now();
        self.iface.poll(now, &mut self.dev, &mut self.sockets);
        let mut out = vec![0u8; MAX_PACKET];
        while let Some(p) = self.dev.tx.pop_front() {
            if let TunnResult::WriteToNetwork(d) = self.tunn.encapsulate(&p, &mut out) {
                let d = d.to_vec();
                self.send(&d).await;
            }
        }
        if let TunnResult::WriteToNetwork(d) = self.tunn.update_timers(&mut out) {
            let d = d.to_vec();
            self.send(&d).await;
        }
    }

    pub fn handshake_done(&self) -> bool {
        self.tunn.time_since_last_handshake().is_some()
    }
}

/// Bridge one smoltcp TCP socket and a local byte stream until both sides
/// are closed or `deadline` passes.
pub async fn pump<S: AsyncRead + AsyncWrite + Unpin>(
    ep: &mut Endpoint,
    h: SocketHandle,
    mut local: S,
    deadline: Instant,
) {
    let mut udp_buf = vec![0u8; MAX_PACKET];
    let mut lbuf = vec![0u8; 16 * 1024];
    let mut local_eof = false;
    let mut local_shut = false;
    let mut pending: Vec<u8> = Vec::new();
    while Instant::now() < deadline {
        ep.flush().await;
        // smoltcp -> local
        let mut chunk = [0u8; 16 * 1024];
        let n = {
            let s = ep.sockets.get_mut::<tcp::Socket>(h);
            if s.can_recv() {
                s.recv_slice(&mut chunk).unwrap_or(0)
            } else {
                0
            }
        };
        if n > 0 && local.write_all(&chunk[..n]).await.is_err() {
            break;
        }
        // local -> smoltcp (data not yet accepted is kept in `pending`)
        if !pending.is_empty() {
            let s = ep.sockets.get_mut::<tcp::Socket>(h);
            if s.can_send() {
                let k = s.send_slice(&pending).unwrap_or(0);
                pending.drain(..k);
            }
        }
        let (state, may_recv) = {
            let s = ep.sockets.get_mut::<tcp::Socket>(h);
            (s.state(), s.may_recv())
        };
        if matches!(state, tcp::State::Closed | tcp::State::TimeWait)
            || (!may_recv && local_eof && pending.is_empty())
        {
            let _ = local.shutdown().await;
            break;
        }
        // Half-close towards the local side only once the peer sent FIN
        // (not while the connection is still being set up).
        let peer_fin = matches!(
            state,
            tcp::State::CloseWait | tcp::State::LastAck | tcp::State::Closing
        );
        if peer_fin && n == 0 && !local_shut {
            local_shut = true;
            let _ = local.shutdown().await;
        }
        let want_local = !local_eof
            && pending.is_empty()
            && matches!(state, tcp::State::Established | tcp::State::CloseWait);
        let delay = ep
            .iface
            .poll_delay(ep.now(), &ep.sockets)
            .map_or(Duration::from_millis(20), |d| {
                Duration::from_micros(d.total_micros())
            })
            .min(Duration::from_millis(20));
        tokio::select! {
            r = ep.udp.recv_from(&mut udp_buf) => {
                if let Ok((k, from)) = r {
                    let d = udp_buf[..k].to_vec();
                    ep.input(from, &d).await;
                }
            }
            r = local.read(&mut lbuf), if want_local => {
                match r {
                    Ok(0) | Err(_) => {
                        local_eof = true;
                        ep.sockets.get_mut::<tcp::Socket>(h).close();
                    }
                    Ok(k) => pending.extend_from_slice(&lbuf[..k]),
                }
            }
            () = tokio::time::sleep(delay) => {}
        }
    }
}

fn tunn(private: [u8; 32], peer: [u8; 32], psk: Option<[u8; 32]>, index: u32) -> Tunn {
    Tunn::new(
        StaticSecret::from(private),
        PublicKey::from(peer),
        psk,
        Some(25),
        index,
        None,
    )
}

pub async fn run(c: &ProxyConfig, server: SocketAddr, dest: &Destination, env: &Env) -> TestResult {
    let p = match params(c) {
        Ok(p) => p,
        Err(e) => return TestResult::new(Outcome::Unsupported, 1, e),
    };
    // Destination address: IP literal, or resolved locally with the policy.
    let dest_ip: IpAddr = match dest.host.parse() {
        Ok(ip) => ip,
        Err(_) => match super::resolve(&dest.host, dest.port, env).await {
            Ok(a) => a[0].ip(),
            Err(r) => {
                return TestResult {
                    reason: format!("destination: {}", r.reason),
                    ..r
                };
            }
        },
    };
    let bind: SocketAddr = if server.is_ipv6() {
        "[::]:0".parse().unwrap_or(server)
    } else {
        "0.0.0.0:0".parse().unwrap_or(server)
    };
    let udp = match UdpSocket::bind(bind).await {
        Ok(u) => u,
        Err(e) => return TestResult::new(Outcome::Inconclusive, 2, format!("UDP socket: {e}")),
    };
    // A connected socket only accepts datagrams from the endpoint and
    // reports ICMP port-unreachable as ConnectionRefused.
    if let Err(e) = udp.connect(server).await {
        return TestResult::new(
            Outcome::TransportFailed,
            2,
            format!("UDP connect failed: {}", e.kind()),
        );
    }
    let index = u32::from_le_bytes(crate::secrets::random_bytes::<4>().unwrap_or([1; 4])) >> 8;
    let mut ep = Endpoint::new(
        udp,
        Some(server),
        tunn(p.private, p.peer_public, p.preshared, index),
        &[p.address],
        p.mtu,
    );
    // Stage 2/3: handshake initiation and the peer's authenticated response.
    let t = Instant::now();
    let mut buf = vec![0u8; 2048];
    let mut udp_buf = vec![0u8; MAX_PACKET];
    let mut refused = false;
    for attempt in 0..3 {
        if let TunnResult::WriteToNetwork(d) =
            ep.tunn.format_handshake_initiation(&mut buf, attempt > 0)
        {
            let d = d.to_vec();
            if let Err(e) = ep.udp.send_to(&d, server).await {
                return TestResult::new(
                    Outcome::TransportFailed,
                    2,
                    format!("UDP send failed: {}", e.kind()),
                );
            }
        }
        let until = Instant::now() + Duration::from_millis(1700);
        while Instant::now() < until && !ep.handshake_done() {
            match tokio::time::timeout(until - Instant::now(), ep.udp.recv_from(&mut udp_buf)).await
            {
                Ok(Ok((k, from))) => {
                    let d = udp_buf[..k].to_vec();
                    ep.input(from, &d).await;
                }
                Ok(Err(e)) if e.kind() == std::io::ErrorKind::ConnectionRefused => {
                    refused = true;
                    break;
                }
                _ => {}
            }
        }
        if ep.handshake_done() || refused {
            break;
        }
    }
    if !ep.handshake_done() {
        return if refused {
            TestResult::new(
                Outcome::TransportFailed,
                2,
                "the endpoint port is closed (ICMP port unreachable)",
            )
        } else {
            TestResult::new(
                Outcome::HandshakeFailed,
                3,
                "no authenticated handshake response (wrong keys, blocked UDP or server down)",
            )
        };
    }
    let handshake_ms = ms(t);
    // Stage 4: TCP inside the tunnel, then HTTPS with the test nonce.
    // One request fits a small window; a throughput test needs a larger one.
    let window = if env.load.is_some() { 1 << 20 } else { 65536 };
    let mut sock = tcp::Socket::new(
        tcp::SocketBuffer::new(vec![0; window]),
        tcp::SocketBuffer::new(vec![0; window]),
    );
    sock.set_timeout(Some(smoltcp::time::Duration::from_secs(10)));
    let local_port = 49152 + (index % 16000) as u16;
    let ctx_ok = sock
        .connect(
            ep.iface.context(),
            (IpAddress::from(dest_ip), dest.port),
            local_port,
        )
        .is_ok();
    if !ctx_ok {
        return TestResult::new(
            Outcome::Unsupported,
            4,
            "the destination address family is not available inside this tunnel",
        );
    }
    let h = ep.sockets.add(sock);
    let (a, b) = tokio::io::duplex(64 * 1024);
    let t = Instant::now();
    let deadline = Instant::now() + env.deadline.saturating_sub(Duration::from_secs(2));
    // The request decides when the test is over; the pump only lives as
    // long as it is needed (a server that keeps the connection open must
    // not hold the test until its deadline).
    let req = https_request(a, dest, env);
    tokio::pin!(req);
    let res = tokio::select! {
        r = &mut req => r,
        () = pump(&mut ep, h, b, deadline) => req.await,
    };
    let timings = Timings {
        resolve_ms: None,
        connect_ms: None,
        handshake_ms: Some(handshake_ms),
        request_ms: Some(ms(t)),
    };
    match res {
        Ok(bound) => TestResult {
            outcome: Outcome::Verified,
            stage: 5,
            reason: "traffic verified through the tunnel".into(),
            timings,
            cert_unverified: false,
            engine: "ivm-wireguard (boringtun + smoltcp)".into(),
            bound: Some(bound),
        },
        Err(mut e) => {
            e.timings = timings;
            e
        }
    }
}
