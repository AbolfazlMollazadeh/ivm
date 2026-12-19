# Protocol test engine (V04 disclosure)

IVM itself, the supervisor and the Hysteria2/TUIC clients are Rust. For
VLESS, VMess, Trojan, Shadowsocks, SOCKS5 and HTTP(S) proxy tests IVM runs a
separate engine because implementing and maintaining those protocols and
their transports (TLS, REALITY, XTLS Vision, WebSocket) inside IVM would add
a large, security-sensitive surface.

| Item | Value |
|------|-------|
| Engine | `shoes` (https://github.com/cfal/shoes) |
| Version | 0.3.2 (pinned) |
| License | MIT (compatible with IVM's AGPL-3.0; shipped as a separate program) |
| Origin | crates.io, built with `cargo install shoes --version 0.3.2 --locked` (cargo verifies the crate checksum from the registry index) |
| Build checked here | x86_64, rustc 1.97 host toolchain: sha256 `a1650f6781db753d37b20cc73e076061482ab4b274a4c43fcf271eba775dd880` (builds are not reproducible across toolchains; the release pipeline pins and records its own artifact checksum) |
| Location | `/usr/lib/ivm/shoes` (packaged), or `$IVM_SHOES` |

Isolation of each test worker:
* generated configuration with exactly one SOCKS5 inbound on 127.0.0.1 and
  one route: the configuration under test, pinned to the IP that IVM
  resolved and approved. No direct outbound exists, so a broken tunnel can
  only fail (tested).
* `prlimit` (1 GiB address space, 256 files, no core dumps), `setpriv
  --pdeathsig KILL` (dies with IVM), empty environment, private 0700
  temporary directory with a 0600 configuration that is removed afterwards,
  hard deadline, kill on drop.
* orphan scan at start-up: leftover workers are killed and reported.

WireGuard (F07): `src/proxytest/wg.rs`. boringtun performs the Noise IK
handshake over a connected UDP socket to the policy-checked endpoint; the
authenticated handshake response is stage 3. smoltcp runs a userspace TCP/IP
stack on the interface address, so the HTTPS request (stage 4, nonce bound)
can only travel inside the tunnel: there is no direct route to fall back to.
No TUN device, no capabilities, no extra process. Limitations: the first
IPv4 interface address is used; WARP `reserved` bytes are reported as
unsupported; a destination host name is resolved locally (with the address
policy) and the IP is reached through the tunnel. The controlled test uses a
responder built from the same libraries (not independent); the CI job
`wireguard-kernel` runs against a Linux kernel WireGuard peer.

Not covered yet: Hysteria2
obfuscation and certificate pinning, gRPC/HTTP-2/xHTTP transports. Each is
reported as an explicit `unsupported` result, never as healthy.
