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

Not covered yet: WireGuard (needs a userspace tunnel engine), Hysteria2
obfuscation and certificate pinning, gRPC/HTTP-2/xHTTP transports. Each is
reported as an explicit `unsupported` result, never as healthy.
