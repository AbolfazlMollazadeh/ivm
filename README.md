<p align="center">
  <a href="https://abolfazlmollazadeh.github.io/ivm/"><picture>
    <source media="(max-width: 600px)" srcset="assets/readme/hero-mobile.webp">
    <img src="assets/readme/hero.webp" width="100%" alt="IVM — Intelligent VPN Monitor">
  </picture></a>
</p>

<p align="center"><a href="https://abolfazlmollazadeh.github.io/ivm/">Live Demo</a></p>

<p align="center">
  <a href="https://github.com/AbolfazlMollazadeh/ivm/releases/latest"><img height="28" src="https://img.shields.io/github/v/release/AbolfazlMollazadeh/ivm?style=for-the-badge&amp;logo=github&amp;logoColor=F5D98E&amp;label=release&amp;labelColor=24262C&amp;color=3A3D45" alt="Latest release"></a>
  <a href="https://github.com/AbolfazlMollazadeh/ivm/stargazers"><img height="28" src="https://img.shields.io/github/stars/AbolfazlMollazadeh/ivm?style=for-the-badge&amp;logo=github&amp;logoColor=F5D98E&amp;label=stars&amp;labelColor=24262C&amp;color=3A3D45" alt="GitHub stars"></a>
  <a href="https://github.com/AbolfazlMollazadeh/ivm/releases"><img height="28" src="https://img.shields.io/github/downloads/AbolfazlMollazadeh/ivm/total?style=for-the-badge&amp;logo=linux&amp;logoColor=F5D98E&amp;label=downloads&amp;labelColor=24262C&amp;color=3A3D45" alt="Downloads"></a>
  <a href="LICENSE"><img height="28" src="https://img.shields.io/github/license/AbolfazlMollazadeh/ivm?style=for-the-badge&amp;logo=gnu&amp;logoColor=F5D98E&amp;label=license&amp;labelColor=24262C&amp;color=3A3D45" alt="License"></a>
  <a href="https://github.com/AbolfazlMollazadeh/ivm/actions/workflows/ci.yml"><img height="28" src="https://img.shields.io/github/actions/workflow/status/AbolfazlMollazadeh/ivm/ci.yml?branch=main&amp;style=for-the-badge&amp;logo=githubactions&amp;logoColor=F5D98E&amp;label=build&amp;labelColor=24262C&amp;color=3A3D45" alt="CI"></a>
</p>

<p align="center">
  <picture>
    <source media="(prefers-reduced-motion: reduce)" srcset="assets/readme/slogan-still.webp">
    <img src="assets/readme/slogan.webp" width="100%" alt="Don’t just monitor. Understand what broke.">
  </picture>
</p>

<h1 align="center">Maximum performance.<br>Minimal complexity.</h1>

<p align="center">Self-hosted monitoring for Linux servers, network paths, VPN panels and subscription configurations. One signed package, one dashboard, no cloud account.</p>

<p align="center"><b>English</b> · <a href="README_FA.md">فارسی</a> · <a href="README_RU.md">Русский</a> · <a href="README_ZH.md">简体中文</a></p>

<p align="center"><a href="#install">Install</a> · <a href="#capabilities">Capabilities</a> · <a href="#benchmarks">Benchmarks</a> · <a href="#documentation">Documentation</a></p>

<a id="install"></a>

## Quick installation

Run this over SSH on the server that will host the dashboard:

```bash
bash <(curl -fsSL https://raw.githubusercontent.com/AbolfazlMollazadeh/ivm/main/install.sh)
```

The installer downloads the latest stable package, verifies its signature and checksums, and starts IVM as a systemd service. Answer **Y** at **Enable Web Panel?**, open the printed **Panel URL** and sign in with the **Login Code**.

Ubuntu 24.04 (tested), 22.04 or Debian 12/13 on amd64, with systemd and root access. [Installation guide](docs/INSTALL.md)

> **Important:** Quick setup accepts connections from any address and requires sign-in. Limit access under `sudo ivm` → **Settings** → **Advanced Web Settings** → **IP Restrictions**. IVM never changes your firewall.

<a id="benchmarks"></a>

## Measured, not promised

Measured side by side on one 4-core amd64 machine, 60 seconds per load, two rounds.

| | v1.0.6 | v1.0.7 |
| --- | --- | --- |
| Mother memory | 18.6 MB | **12.6–12.7 MB** |
| Node memory | 17.6–17.7 MB | **11.8–11.9 MB** |
| Program size | 21.3 MB | **14.2 MB** |
| CPU, 106 monitors every 10 s | 0.17–0.18% | **0.42–0.43%** |
| Results lost at that load | 87–90% | **none** |

v1.0.7 uses more CPU at the heavy load because it runs every check; earlier versions dropped most of them. CPU is a share of one core. A 90-minute run stayed level at 13.8 MB; no 72-hour run was made. [Method and all numbers](docs/V1.0.7-RESOURCES.md)

<a id="capabilities"></a>

## What IVM watches

<p align="center"><img src="assets/readme/overview.webp" width="100%" alt="Overview: open incident, traffic and service health"></p>

<p align="center"><sub>Every screenshot shows the real dashboard with sample data.</sub></p>

**Servers.** CPU, memory, disks, traffic, uptime and the default gateway. Link use is shown only when the link speed is known.

**Network.** Ping, TCP, UDP, DNS, HTTP and HTTPS checks with latency, loss and history. Nine standard monitors are ready on every server.

**Distributed nodes.** Check the same destination from several servers. Each node is paired with one command and calls the Mother server; nothing connects back to it.

**VPN panels.** Users, traffic and node health through read-only panel access.

**Subscriptions.** A real HTTPS request through every configuration, not just an open port.

**Alerts and Telegram.** One incident per shared cause, a daily summary and a read-only status menu. [Telegram guide](docs/TELEGRAM.md)

Missing data stays missing. IVM never draws a line across a gap and never shows an unmeasured check as healthy.

<a id="early-warning"></a>

## Before it breaks

IVM compares each monitor with its own usual values and keeps an early sign apart from a confirmed outage.

| State | What it means |
| --- | --- |
| **Degraded** | It works, but with loss, or with latency or jitter above its usual value. |
| **Outage risk** | Checks fail and succeed in turn. It may go down; it is not down. |
| **Failing** | Confirmed: the last checks failed. The incident shows the evidence, a likely cause and a next step. |

How each state is decided: [Network monitoring](docs/MONITORING.md).

<p align="center"><img src="assets/readme/network-detail.webp" width="100%" alt="Latency history of one monitor"></p>

- **MTU Discovery:** Finds the largest packet that reaches a destination without being split.
- **Route Analysis:** Shows the routers between a server and a destination, with loss and response time.
- **Route Changes:** Checks a route every 30 minutes and keeps a short history of how it changes.

<a id="compatibility"></a>

## Panels, subscriptions, routers

**Panels:** 3X-UI, Alireza X-UI, Marzban, Rebecca, PasarGuard, Marzneshin, Remnawave, Hiddify Manager, S-UI, H-UI, VPN-UI and a Generic REST adapter. Tests so far used controlled servers; see the [compatibility matrix](docs/PANEL-COMPATIBILITY.md).

<p align="center"><img src="assets/readme/panels.webp" width="100%" alt="Connected VPN panels"></p>

**Subscriptions:** VLESS, VMess, Trojan, Shadowsocks, Hysteria2, TUIC v5, WireGuard, SOCKS5 and HTTP/HTTPS proxies, tested from your server. [Protocol matrix](docs/PROTOCOL-COMPATIBILITY.md)

**MikroTik RouterOS v6 and v7 (Experimental):** resources, interfaces, traffic and VPN sessions, read-only over the encrypted API. Tested with a simulated router only, not yet with a real one. [Setup](docs/MIKROTIK.md)

<a id="operations"></a>

## Update and troubleshoot

An update first writes and verifies a backup, keeps your settings and history, and returns to the previous version if the new one does not start.

```bash
bash <(curl -fsSL https://raw.githubusercontent.com/AbolfazlMollazadeh/ivm/main/install.sh) --action update
```

<details>
<summary><b>Quick fixes</b></summary>

| What you see | What to do |
| --- | --- |
| The dashboard does not open | Use the full address from `sudo ivm web url`, then check firewall and IP restrictions |
| Lost login code | `sudo ivm auth reset` |
| Certificate or HTTPS problem | `sudo ivm tls check` |
| A node stays offline | `sudo ivm node status` on the node |
| Anything else | `sudo ivm diagnose` |

</details>

[Troubleshooting](docs/TROUBLESHOOTING.md) · [Operations](docs/OPERATIONS.md) · [Backup and restore](docs/BACKUP-RESTORE.md)

<a id="security"></a>

## Security and privacy

- Your data stays in a database on your own server. IVM has no telemetry.
- Stored credentials are encrypted, and the service runs as an unprivileged user.
- Panels and routers are only read, never changed.
- Releases are signed; the installer refuses a package that does not verify. Release key fingerprint (SHA-256 of the DER public key):<br><code>324064988d516df6f0a25898e240cbccfab44d1b71367583e750361e81abc8da</code>
- The standard monitors contact Google, Cloudflare, GitHub and public DNS services once a minute. Pause or delete them at any time.

Report a vulnerability privately: [security policy](SECURITY.md).

<a id="documentation"></a>

## Documentation

[Installation](docs/INSTALL.md) · [Configuration](docs/CONFIGURATION.md) · [Network monitoring](docs/MONITORING.md) · [Architecture](docs/ARCHITECTURE.md) · [Linux compatibility](docs/COMPATIBILITY.md) · [Changelog](CHANGELOG.md) · [Roadmap](ROADMAP.md) · [Contributing](CONTRIBUTING.md) · [Support](SUPPORT.md)

<p align="center">
  <a href="https://t.me/INMLABS"><picture>
    <source media="(prefers-reduced-motion: reduce)" srcset="assets/readme/inmlabs-still.webp">
    <img src="assets/readme/inmlabs.webp" width="100%" alt="INM LABS × IVM">
  </picture></a>
</p>

**[INM LABS](https://t.me/INMLABS)** is the home of IVM: releases and announcements appear in its Telegram channel.

**[INMAPP](https://t.me/inmapp)** brings BGP routes, ASN intelligence and network monitoring to Telegram.

Sponsorship contact: [@aqabolbol](https://t.me/aqabolbol)

<a id="license"></a>

## License

[GNU Affero General Public License v3.0 only](LICENSE). Packages include the notices of third-party software.
