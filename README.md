# IVM — Intelligent VPN Monitor

IVM is a lightweight, self-hosted monitor for VPN operators. It runs on one
Linux "mother" server and watches that host, the network paths you choose,
your VPN panels (read-only) and whether your subscription configurations
really carry traffic. Alerts go to a private Telegram bot. Written in Rust,
licensed AGPL-3.0. Persian guide: [README.fa.md](README.fa.md).

> **Status: release candidate 1.0.0-rc.1.** Feature complete; stable
> v1.0.0 waits for live verification and signed artifacts (see
> [RELEASE.md](RELEASE.md)). Download links will appear on the GitHub
> release page once a signed release exists; until then build a package
> yourself (below).

## Features

* **Server** — CPU (per core, iowait, steal, pressure), memory and swap,
  disks and inodes, interfaces and traffic, uptime, history with rollups and
  capacity advice. Missing data is shown as missing, never as zero.
* **Network** — ICMP, TCP, DNS, HTTP and HTTPS checks you authorize: latency,
  loss, jitter, availability, coverage, certificate health.
* **Panels (read-only)** — 3X-UI / MHSanaei, X-UI 0.3.x, Alireza X-UI,
  Marzban, Rebecca, PasarGuard, Marzneshin, Remnawave, Hiddify Manager,
  S-UI, H-UI and a reviewed generic REST mapping. Nothing is installed on
  VPN nodes and nothing on the panel is changed.
  See [docs/PANEL-COMPATIBILITY.md](docs/PANEL-COMPATIBILITY.md).
* **Subscriptions** — URL feeds or pasted text: share links, base64,
  sing-box/Xray JSON, Clash/Mihomo YAML, WireGuard files. Each configuration
  is tested end to end (VLESS, VMess, Trojan, Shadowsocks, Hysteria2, TUIC v5,
  WireGuard, SOCKS5, HTTP/HTTPS); it is healthy only after verified traffic.
  See [docs/PROTOCOL-COMPATIBILITY.md](docs/PROTOCOL-COMPATIBILITY.md).
* **Incidents** — thresholds with hysteresis, acknowledgement, silence,
  maintenance windows, durable notification queue, daily summary.
* **Telegram** — private read-only bot in English or Persian, optional
  Persian Humor Mode. See [docs/TELEGRAM.md](docs/TELEGRAM.md).
* **Dashboard** — black-and-gold HTTPS dashboard with a six-digit animated
  PIN login, live updates, panels, subscriptions, alerts and settings.
* **Operations** — `sudo ivm` menu in English and Persian, signed
  installer, verified backups, release rollback.

## Supported systems

Linux with systemd on amd64 or arm64: Ubuntu 22.04, Ubuntu 24.04, Debian 12.
The installer checks the OS, architecture and GLIBC and refuses a mismatch.
Details and evidence: [docs/COMPATIBILITY.md](docs/COMPATIBILITY.md).

## Install

Full guide: [docs/INSTALL.md](docs/INSTALL.md). In short, with a signed
package and its trusted public key:

```sh
tar -xzf ivm-v<version>-linux-amd64.tar.gz
sudo ./ivm-v<version>-linux-amd64/install.sh --trust-root RELEASE-KEY.pub
sudo ivm            # menu: 1 sets up the web dashboard, 2 sets the PIN
```

## First login

`sudo ivm` → 1 configures the dashboard (address, allowed sources, TLS) and
prints its URL; `sudo ivm auth reset` shows a new six-digit PIN once. Open
the URL and enter the PIN. Forgot it or locked out: `sudo ivm auth reset`.

## Everyday commands

| Command | Purpose |
|---------|---------|
| `sudo ivm` | Interactive menu (English / فارسی) |
| `sudo ivm status [--json]` | Engine state, freshness, database |
| `sudo ivm diagnose [--json]` | Config, database, clock, disk, certificate, service |
| `sudo ivm auth reset [--custom]` | New access PIN; signs out every session |
| `sudo ivm tls show` / `lab` / `acme …` / `renew` / `import …` / `rollback` | Certificates |
| `sudo ivm backup create` / `verify FILE` / `restore FILE --yes` | Backups |
| `sudo ivm release list` / `rollback VERSION` | Installed releases |

Exit codes: 0 ok, 1 internal, 2 configuration/usage, 3 storage, 4 degraded,
5 master key problem.

## Documentation

[Configuration](docs/CONFIGURATION.md) ·
[Operations](docs/OPERATIONS.md) ·
[Backup and restore](docs/BACKUP-RESTORE.md) ·
[Troubleshooting](docs/TROUBLESHOOTING.md) ·
[Security policy](SECURITY.md) ·
[Security review](docs/SECURITY-REVIEW.md) ·
[Architecture](docs/ARCHITECTURE.md) ·
[Releasing](RELEASE.md) ·
[Changelog](CHANGELOG.md) ·
[Contributing](CONTRIBUTING.md) ·
[Acceptance evidence](ACCEPTANCE.md)

## Known limitations

* Live compatibility with each panel family has not yet been verified
  against real panels (controlled tests only).
* Hysteria2 obfuscation, WARP `reserved` bytes, gRPC/XHTTP transports and
  X-UI 1.x are reported as unsupported, never as healthy.
* An isolated or powered-off server cannot alert anyone; the gap is shown
  when it returns.

## License

GNU Affero General Public License v3.0 only. Third-party notices ship in
each release as `THIRD-PARTY-LICENSES.html`.
