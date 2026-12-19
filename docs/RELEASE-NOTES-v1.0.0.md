# IVM v1.0.0 — Intelligent VPN Monitor

IVM is a lightweight, self-hosted monitor for VPN operators. It runs on one
"mother" server, watches that host and the network, reads your VPN panels
through their read-only APIs, and proves that subscription configurations
actually carry traffic. Alerts go to a private Telegram bot. Written in Rust,
licensed AGPL-3.0.

> Draft for the v1.0.0 release page. Figures below are filled in from the
> verified release build; items marked *pending* are not yet verified.

## Highlights
- Server health: CPU, memory, disks, network, uptime, with history.
- Network quality: ICMP, TCP, DNS, HTTP(S) latency, loss, jitter, availability.
- 13 panel targets read-only, including 3X-UI, Marzban, PasarGuard,
  Marzneshin, Remnawave, Hiddify, S-UI, H-UI and a generic REST mapping.
- Subscription testing for VLESS, VMess, Trojan, Shadowsocks, Hysteria2,
  TUIC v5, WireGuard, SOCKS5 and HTTP(S): a configuration is healthy only
  after verified traffic through it.
- Incidents with hysteresis, maintenance windows, daily summary,
  English/Persian Telegram bot.
- Black-and-gold HTTPS dashboard with a six-digit PIN.

## Supported systems
Linux amd64 and arm64; Ubuntu 22.04, Ubuntu 24.04, Debian 12 (systemd).

## Install
```sh
# download the tarball for your architecture, SHA256SUMS, SHA256SUMS.sig, RELEASE-KEY.pub
openssl pkeyutl -verify -rawin -pubin -inkey RELEASE-KEY.pub -in SHA256SUMS -sigfile SHA256SUMS.sig
sha256sum --ignore-missing -c SHA256SUMS
tar -xzf ivm-v1.0.0-linux-amd64.tar.gz
sudo ./ivm-v1.0.0-linux-amd64/install.sh --trust-root RELEASE-KEY.pub
sudo ivm
```

## Checksums
See `SHA256SUMS` (signed). SBOM: `SBOM.json` (CycloneDX 1.5).

## Security notes
- Panels are read with documented read-only operations only; internal
  addresses need explicit owner approval.
- Credentials and feed URLs are sealed (XChaCha20-Poly1305) and redacted.
- Residual dependency note: RUSTSEC-2026-0620 does not apply to IVM builds.

## Known limitations
- Live compatibility with each panel family is *pending* authorized reads.
- WireGuard `reserved` (WARP) bytes, Hysteria2 obfuscation, gRPC/XHTTP
  transports are reported as unsupported, never as healthy.
- X-UI 1.x (December 2026 rewrite) is not covered.

## Upgrade
Run the new package's `install.sh`; it makes and verifies a backup first.
Roll back with `sudo ivm release rollback <version>`.

## License
AGPL-3.0-only. Third-party notices: `THIRD-PARTY-LICENSES.html`.
