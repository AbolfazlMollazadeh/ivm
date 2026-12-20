<p align="center">
  <img src="assets/banner.png" alt="IVM — Intelligent VPN Monitor: server, network, VPN panel and subscription monitoring with a live black-and-gold dashboard" width="100%">
</p>

<h1 align="center">IVM — Intelligent VPN Monitor</h1>

<p align="center">
  Lightweight, self-hosted monitoring for VPN operators: your server, your network paths,
  your VPN panels and every subscription configuration — with a live web dashboard and Telegram alerts.
</p>

<p align="center">
  <b>English</b> · <a href="README_FA.md">فارسی</a>
</p>

<p align="center">
  <a href="https://github.com/AbolfazlMollazadeh/ivm/releases"><img src="https://img.shields.io/github/v/release/AbolfazlMollazadeh/ivm?include_prereleases&label=release&color=D4AF37" alt="Latest release"></a>
  <img src="https://img.shields.io/badge/dynamic/toml?url=https%3A%2F%2Fraw.githubusercontent.com%2FAbolfazlMollazadeh%2Fivm%2Fmain%2FCargo.toml&query=%24.package%5B%27rust-version%27%5D&label=Rust&prefix=%E2%89%A5%20&color=87621F&logo=rust" alt="Minimum Rust version">
  <a href="LICENSE"><img src="https://img.shields.io/github/license/AbolfazlMollazadeh/ivm?color=D4AF37" alt="License"></a>
  <img src="https://img.shields.io/badge/platform-Linux%20amd64-555" alt="Platforms">
  <a href="https://github.com/AbolfazlMollazadeh/ivm/stargazers"><img src="https://img.shields.io/github/stars/AbolfazlMollazadeh/ivm?color=F5D98E" alt="GitHub stars"></a>
  <a href="https://github.com/AbolfazlMollazadeh/ivm/releases"><img src="https://img.shields.io/github/downloads/AbolfazlMollazadeh/ivm/total?color=F5D98E&label=downloads" alt="Downloads"></a>
  <a href="https://github.com/AbolfazlMollazadeh/ivm/commits/main"><img src="https://img.shields.io/github/last-commit/AbolfazlMollazadeh/ivm?color=555" alt="Last commit"></a>
</p>

<p align="center">
  <a href="#quick-installation">Quick installation</a> ·
  <a href="#main-features">Features</a> ·
  <a href="#supported-vpn-panels">Panels</a> ·
  <a href="#supported-protocols">Protocols</a> ·
  <a href="#screenshots">Screenshots</a> ·
  <a href="#telegram-bot">Telegram</a> ·
  <a href="https://github.com/AbolfazlMollazadeh/ivm/releases">Releases</a> ·
  <a href="docs/TROUBLESHOOTING.md">Troubleshooting</a> ·
  <a href="SECURITY.md">Security</a> ·
  <a href="#documentation">Documentation</a> ·
  <a href="#license">License</a>
</p>

---

## Quick installation

```bash
bash <(curl -fsSL https://raw.githubusercontent.com/AbolfazlMollazadeh/ivm/main/install.sh)
```

One command on a fresh Ubuntu or Debian VPS. No Git, Rust, Docker or Node.js. The installer
downloads a prebuilt, **signed** release, verifies it, installs the service and offers to enable
the web panel automatically. Then open the menu:

```bash
sudo ivm
```

> **Release status:** IVM is at **1.0.0-rc.2**. The one-line installer installs signed releases
> from the [Releases page](https://github.com/AbolfazlMollazadeh/ivm/releases); until a stable
> release exists it tells you so and installs a release candidate only if you ask for it
> (`--prerelease`).

---

## Project overview

### What is IVM?

IVM runs on one Linux server — your "mother" server — and watches four things:

1. **The server itself** — CPU, memory, disk, network, uptime.
2. **Network paths** you choose — ICMP, TCP, DNS, HTTP and HTTPS checks.
3. **Your VPN panels** — users, online users, traffic and node health, read-only.
4. **Your subscriptions** — every configuration is actually connected through and tested.

Everything appears in a black-and-gold HTTPS dashboard protected by a login code or password, and
problems reach you through a private Telegram bot in English or Persian.

### Why use IVM?

- **Truthful health.** A configuration is healthy only after real traffic went through it.
  Missing data is shown as missing — never as zero or as an outage.
- **Nothing installed on your nodes.** IVM reads panels through their documented read-only
  APIs and changes nothing on them.
- **Small and quiet.** One Rust binary, SQLite, ~36–42 MB of memory in our measurements.
- **Safe by default.** No inbound port until you enable the dashboard; credentials are
  encrypted; releases are signed.

---

## Main features

<table>
<tr><th>Server monitoring</th><th>Network monitoring</th></tr>
<tr><td>

- CPU (total, per core, iowait, steal, pressure)
- Memory and swap
- Disks and inodes
- Network traffic per interface
- Uptime and system health
- Sustained-pressure detection
- Capacity recommendations

</td><td>

- ICMP ping: latency, jitter, packet loss
- TCP connect
- DNS resolution
- HTTP and HTTPS (status, TLS, certificate health)
- Availability and coverage
- History graphs (1 h to 30 days)
- IPv4 and IPv6 targets

</td></tr>
<tr><th>VPN panel monitoring</th><th>Subscription monitoring</th></tr>
<tr><td>

- Total, active, disabled, expired, limited users
- Online users (in each panel's own definition)
- Traffic counters
- Node health where the panel exposes it
- Panel response time and availability
- Incidents and recovery notices

</td><td>

- Subscription URL or pasted configurations
- Share links, base64, sing-box, Xray, Clash/Mihomo, WireGuard files
- End-to-end connection test per configuration
- Latency and failure stage (DNS, connect, handshake, traffic)
- Automatic refresh; previous set kept on failure
- Historical availability

</td></tr>
<tr><th colspan="2">Telegram and alerts</th></tr>
<tr><td colspan="2">

Instant alerts and recovery notices · thresholds with hysteresis · acknowledgement and silence ·
maintenance windows · daily summary · English or Persian · optional Persian Humor Mode ·
read-only bot commands.

</td></tr>
</table>

---

## Supported operating systems

| System | amd64 | arm64 |
|--------|:-----:|:-----:|
| Ubuntu 24.04 LTS | **Verified** (installer and package tests) | Planned (no build yet) |
| Ubuntu 22.04 LTS | Built for it (glibc ≥ 2.31); install test pending | Planned |
| Debian 12 | Built for it (glibc ≥ 2.31); install test pending | Planned |
| Debian 13 | Expected to work; not verified | Planned |

Evidence for each cell: [docs/COMPATIBILITY.md](docs/COMPATIBILITY.md). The installer checks
your system and refuses unsupported combinations instead of guessing.

## System requirements

- Linux with systemd, root access (`sudo`).
- 200 MB free disk space, 128 MB RAM for IVM itself.
- Outbound HTTPS to GitHub (for installation and updates).
- `curl`, `tar`, `openssl` — present on Ubuntu and Debian; the installer offers to install
  anything missing.

---

## Installation walkthrough

<details>
<summary><b>What the installer does, step by step</b></summary>

1. Detects the operating system, version, CPU architecture, systemd and glibc.
2. Checks tools and disk space; offers to install missing tools with `apt-get`.
3. Detects an existing IVM installation and its version.
4. Finds the latest **stable** release (release candidates only when you choose them).
5. Downloads the package for your architecture with bounded retries.
6. Verifies `SHA256SUMS` with the **pinned IVM release key** (Ed25519).
   Release key fingerprint (SHA-256 of the DER public key):
   `324064988d516df6f0a25898e240cbccfab44d1b71367583e750361e81abc8da`
7. Verifies the package checksum and refuses archives with links or unsafe paths.
8. Runs the verified package installer: creates the unprivileged `ivm` user, installs the
   binary, the protocol test engine and the systemd service, keeps your data.
9. Starts the service and checks that it runs.
10. Offers the setup wizard and prints a summary.

Every line you see corresponds to a real check; nothing is simulated.

</details>

<details>
<summary><b>Inspect the installer before running it</b></summary>

```bash
curl -fsSLo ivm-install.sh https://raw.githubusercontent.com/AbolfazlMollazadeh/ivm/main/install.sh
less ivm-install.sh
sudo bash ivm-install.sh --dry-run      # verify everything, change nothing
sudo bash ivm-install.sh
```

</details>

<details>
<summary><b>Installer options</b></summary>

| Option | Purpose |
|--------|---------|
| `--version v1.0.0` | Install an exact release |
| `--prerelease` | Allow a release candidate when no stable release exists |
| `--offline DIR` | Install from downloaded files (tarball, `SHA256SUMS`, `SHA256SUMS.sig`) |
| `--action update \| reinstall \| repair \| rollback \| uninstall \| purge` | Skip the menu |
| `--dry-run` | Check and verify only |
| `--no-setup` | Do not offer the setup wizard |

</details>

## First-run configuration

The installer and the `ivm` command line are in English. The installer asks **Enable Web Panel? [Y/n]**. Answering yes configures everything without
network questions:

* detects the server's public IP (interfaces, default route, then several HTTPS lookups
  behind NAT; never the SSH client's address; asks once only if all of them fail),
* picks the port (7780, or the next free one) and a random 16-character secret path,
* generates a ten-digit login code (shown once) and a local HTTPS certificate,
* opens the panel to all IP addresses (authentication, rate limits and CSRF protection
  always apply), restarts the service and checks HTTPS locally,
* requests a trusted Let's Encrypt certificate automatically (domain or public IP; IP
  certificates are short-lived and renewed by `ivm-renew.timer`). Let's Encrypt connects on
  port 80; if that fails, nothing else changes and the summary says the panel is on its own,
  not publicly trusted, certificate. `--no-acme` skips the request.

```
IVM — Installation Complete
  Service       Running
  Web Panel     Enabled
  Server IP     203.0.113.10
  Panel Port    7780
  Panel URL     https://203.0.113.10:7780/K9mPx7Qa2VrN8sLd/
  Login Code    4815930267
  Access        Public — all IPs
  HTTPS         Enabled (local certificate)
  Management    sudo ivm
```

IVM does not change the firewall; if ufw or firewalld blocks the port, the summary shows the
command to open it. Requests to `/` or a wrong path get a plain 404. Forgot the login code or
locked out? `sudo ivm auth reset`, or **Web Panel › Change Access Code**.

Existing installations are not changed by an update: a panel limited to certain networks
stays limited. **Settings › Advanced Web Settings › Quick Setup** switches an older panel to the detected public
address, public access and a secret path in one step.

## Terminal management menu

`sudo ivm` shows a one-line header, a compact live status (service, web panel, CPU, RAM and
uptime, monitoring) and a short menu. Screens are redrawn instead of scrolling, layouts adapt to 40-,
60- and 80-column terminals (iPhone SSH apps included) and `NO_COLOR` is respected.

| Menu | What it does |
|------|--------------|
| 1 Web Panel | Install, remove, change port, change panel path, change access code |
| 2 Service | Status, start, stop, restart, logs, start at boot, health and version, full check |
| 3 Telegram Bot | Set up, replace or turn off |
| 4 Backup & Restore | Create, verify, restore |
| 5 Update | Update, repair, roll back |
| 6 Settings | Language, server refresh interval, advanced web settings, setup wizard |
| 7 Uninstall | Keeps data unless you confirm deletion |

**Install Web Panel** asks *1. IP / 2. Domain / 0. Back*, then the address, port, panel path
and whether to keep the access code. Every question has a default (detected IP, a free port, a
random 16-character path, a new random ten-digit code). A summary is confirmed before anything
changes. Afterwards it offers a Let's Encrypt certificate, for a domain or for the IP address
(short-lived, about six days, renewed automatically). If you decline or the request fails, the panel
keeps the server's own certificate and says it is not publicly trusted. IVM never stops another
service to free port 80.
**Remove Web Panel** turns the dashboard off after confirmation. Monitoring, alerts and the bot keep
running, and the settings stay for a later installation.

**Settings › Advanced Web Settings**: *Certificate* (Let's Encrypt, import, local certificate,
renew, status), *IP Restrictions* (public, restricted networks, localhost only), *Bind Address &
Hostname*, *Restart Web Panel*.

Scripting: `sudo ivm web enable [--host H] [--yes] [--no-acme]`, `ivm web url`,
`sudo ivm web setup … --panel-path random`.

## Web dashboard

One navigation — **Overview, Server, Network, VPN Panels, Subscriptions, Alerts, Telegram Bot,
Settings** — on real data with live updates, stale and offline indicators, light and dark themes,
reduced-motion support and a mobile-first layout (320–430 px, safe areas, 44 px touch targets,
cards instead of tables; designed for iPhone Safari, tested in Chromium — WebKit not yet verified).

* **Overview**: the most important active incident first ("View all N incidents" expands the
  rest), a compact server strip that opens the Server page, the traffic chart (Live, 6H–30D with
  incident markers and touch inspection) and service health. It never reports healthy while any
  result is waiting, inconclusive, stale or unavailable.

* **VPN Panels**: a card per panel and a detail page with tabs (overview, nodes, traffic, users,
  history, settings) over 1 h, 6 h, 24 h, 7 d and 30 d. Panel-host figures are labelled as such,
  separate from this server. PasarGuard and Marzban nodes are discovered automatically, and each node has a
  status, history and alerts. Nodes are never alerted while the panel itself is unreachable, node
  keys are never requested and addresses returned by a panel are never probed.
  **+ Connect Panel** corrects pasted dashboard addresses (for example `…/dashboard/#/admins` →
  the panel root) and shows the correction before any credential is sent.
* **Subscriptions**: original configuration names, flags, protocol and transport, filters and
  sorting, Test All, and an automatic HTTPS test destination you can change.
* **Network**: ICMP, TCP, DNS, HTTP and HTTPS monitors with latency, loss, jitter and
  availability. **Server**: absolute values next to percentages. Sign-in uses an animated keypad for the login code, or a password field after a custom password is set.

## Screenshots

Captured from a real IVM build in a controlled lab: local test services and a lab panel with
synthetic users. No real customer data.

<table>
<tr>
<td><img src="assets/screenshots/overview.png" alt="Overview page: top incident, server strip, network traffic chart, INMAPP banner, service health and node activity"></td>
<td><img src="assets/screenshots/network.png" alt="Network page: monitors with protocol, interval, latency and trend"></td>
</tr>
<tr>
<td><img src="assets/screenshots/panels.png" alt="Panels page: a connected 3X-UI panel with total, active, online, disabled and expired users"></td>
<td><img src="assets/screenshots/subscriptions.png" alt="Subscriptions page: configurations with protocol, status and the test destination"></td>
</tr>
<tr>
<td><img src="assets/screenshots/alerts.png" alt="Alerts page: incidents, delivery history and maintenance windows"></td>
<td><img src="assets/screenshots/settings.png" alt="Settings page: appearance, monitoring, access and system groups"></td>
</tr>
<tr>
<td><img src="assets/screenshots/terminal.png" alt="sudo ivm terminal menu with the live status header"></td>
<td><img src="assets/screenshots/installation.png" alt="One-line installer output: detection, signature and checksum verification"></td>
</tr>
<tr>
<td><img src="assets/screenshots/login.png" alt="Sign-in page: Welcome back, masked access code field and Sign in button"></td>
<td align="center"><img src="assets/screenshots/mobile.png" alt="Overview on a phone" width="45%"></td>
</tr>
</table>

---

## Server monitoring

Reads `/proc` and the file systems of the host IVM runs on: CPU (per core, iowait, steal and
pressure), memory, swap, disks, inodes, network counters (with counter-reset handling),
uptime, kernel and OS. Short spikes are kept apart from sustained pressure, and capacity
advice says how confident it is. Remote panels never imply access to their servers' resources.

## Network monitoring

Checks you approve: ICMP (latency, jitter, loss), TCP, DNS, HTTP and HTTPS (status, TLS validation,
certificate expiry) for IPv4 and IPv6. Results distinguish local failure, DNS failure, TLS
failure, refused connections, timeouts and insufficient evidence; IVM never blames an ISP or
country without evidence.

## VPN panel monitoring

Connect a panel with **Panels › Connect a panel**: choose the type, enter the HTTPS address
(with port and base path), a read-only account or API token and, if needed, the panel's
private CA. **Test & Connect** shows exactly what IVM can read before anything is saved.
Each adapter is limited to its documented read operations, follows no redirects and needs
your approval for private addresses.

## Supported VPN panels

| Panel | Sign-in | Users | Online | Traffic | Nodes | Status |
|-------|---------|:-----:|:------:|:-------:|:-----:|--------|
| 3X-UI / MHSanaei | session or API token | ✓ | ✓ | ✓ | — | Controlled tests |
| X-UI (vaxilu 0.3.x) | session | — | — | ✓ | — | Controlled tests |
| Alireza X-UI | session | ✓ | ✓ | ✓ | — | Controlled tests |
| Marzban | password or token | ✓ | ✓ | ✓ | ✓ | Controlled tests |
| Rebecca | password or token | ✓ | ✓ | ✓ | ✓ | Controlled tests |
| PasarGuard | password or token | ✓ | ✓ | ✓ | ✓ | Controlled tests |
| Marzneshin | password or token | ✓ | ✓ | — | ✓ | Controlled tests |
| Remnawave | API token | ✓ | ✓ | — | ✓ | Controlled tests |
| Hiddify Manager | API key | total | ✓ | — | — | Controlled tests |
| S-UI | API token | — | ✓ | — | — | Controlled tests |
| H-UI | password or token | — | ✓ | — | — | Controlled tests |
| Generic REST API | token | mapped | mapped | mapped | mapped | Controlled tests |

"Controlled tests" means the adapter was written from the panel's source code and tested
against responses in its exact format. **No panel has been verified against a live
installation yet.** Online counts keep each panel's own definition (for example "last 30
seconds" or "last 2 minutes"). Details, versions, aliases and V2Board/XBoard/SSPanel status:
[docs/PANEL-COMPATIBILITY.md](docs/PANEL-COMPATIBILITY.md).

## Subscription monitoring

Add a subscription URL or paste configurations. IVM recognizes the format, removes
duplicates, gives each configuration an anonymous label (no remarks, keys or addresses in the
interface), refreshes on schedule and keeps the previous set if a refresh fails. Tests send
one HTTPS request through each configuration to a destination **you** control and approve.

## Supported protocols

| Protocol | Import | Connection test | Tested in the lab |
|----------|:------:|:---------------:|-------------------|
| VLESS | ✓ | ✓ | TCP + TLS |
| VMess | ✓ | ✓ | TCP, WebSocket |
| Trojan | ✓ | ✓ | TCP + TLS |
| Shadowsocks | ✓ | ✓ | AEAD (aes-256-gcm) |
| Hysteria2 | ✓ | ✓ | auth + TLS |
| TUIC v5 | ✓ | ✓ | v5 |
| WireGuard | ✓ | ✓ | handshake + in-tunnel HTTPS (userspace, no root) |
| SOCKS5 | ✓ | ✓ | user/password |
| HTTP / HTTPS proxy | ✓ | ✓ | HTTP CONNECT with auth |

Not supported (reported as "unsupported", never as healthy): gRPC, XHTTP and HTTP/2
transports, Hysteria2 obfuscation and port hopping, WARP `reserved` bytes, legacy VMess
(alterId > 0), Shadowsocks plugins. Live customer servers have not been tested.
Full matrix: [docs/PROTOCOL-COMPATIBILITY.md](docs/PROTOCOL-COMPATIBILITY.md).

## Supported configuration formats

Subscription URL · pasted text · share links (one per line) · standard and URL-safe base64 ·
sing-box JSON (outbounds and WireGuard endpoints) · Xray JSON · Clash and Clash Meta (Mihomo)
YAML · WireGuard `.conf` files · mixed lists. Limits: 2 MiB feeds, 512 KiB pasted text, 2,000
configurations per feed.

## Telegram bot

Create a bot with @BotFather, then connect it in **Settings › Telegram** or with
`sudo ivm` › 3. The bot answers only your private chat, read-only, with buttons
(English or Persian) that update the same message: `/menu` `/status` `/server` `/network`
`/panels` `/nodes` `/subs` `/alerts` `/today` `/help`.
It never runs commands on your server. Guide: [docs/TELEGRAM.md](docs/TELEGRAM.md).

## Alert and recovery system

Rules for CPU, memory, disk, I/O, unreachable targets, packet loss, panel reads, subscription
refreshes, failing configurations, certificate renewal and the notification queue. Incidents
open only after enough evidence and close after a separate recovery window (hysteresis), so a
single blip does not page you. Acknowledge or silence from the dashboard. Notifications are
queued durably and survive restarts.

## Persian Humor Mode

An optional setting for Persian messages: after the facts of an alert, the bot adds one
light-hearted line. Facts always come first; it is off by default.

## Historical monitoring

Raw samples for 7 days, 5-minute rollups for 30 days, hourly rollups for 365 days. Charts show
gaps as gaps. Availability and coverage are calculated only from real observations.

## Maintenance windows

Plan a window in **Alerts › Maintenance**; alerts inside it are suppressed and marked as
planned maintenance.

## Daily summaries

An optional daily Telegram summary at the hour you choose (UTC), plus "healthy milestone"
messages after long incident-free periods.

## Security and authentication

Login code (eight digits) or password hashed with Argon2id, persistent rate limits and lockout, short sessions, CSRF
protection, origin checks, a strict Content Security Policy, encrypted credentials
(XChaCha20-Poly1305), redacted logs, an unprivileged hardened systemd service, and an address
policy that refuses cloud metadata and private networks unless you approve them.
Review: [docs/SECURITY-REVIEW.md](docs/SECURITY-REVIEW.md).

## HTTPS and certificates

Let's Encrypt (ACME HTTP-01, automatic renewal with rollback), your own certificate, or a
restricted lab CA for private networks. `sudo ivm` › Settings › Advanced Web Settings › Certificate shows expiry and renews,
imports or rolls back.

## Backup and restore

```bash
sudo ivm backup create
sudo ivm backup verify /var/lib/ivm/backups/ivm-<time>.ivmbak
sudo systemctl stop ivm && sudo ivm backup restore FILE --yes && sudo systemctl start ivm
```

A backup contains the database, configuration, keys and certificate (keep it as safe as the
key). Guide: [docs/BACKUP-RESTORE.md](docs/BACKUP-RESTORE.md).

## Updating

Run the installation command again and choose **Update**, or use `sudo ivm` › 5:

```bash
bash <(curl -fsSL https://raw.githubusercontent.com/AbolfazlMollazadeh/ivm/main/install.sh) --action update
```

Before changing anything the installer makes and verifies a backup. If the new release does
not start, the previous one is switched back automatically.

## Rolling back

```bash
sudo ivm release list
sudo ivm release rollback <version>
```

## Uninstallation

```bash
bash <(curl -fsSL https://raw.githubusercontent.com/AbolfazlMollazadeh/ivm/main/install.sh) --action uninstall
```

Configuration and monitoring data are kept. To delete everything, use `--action purge` and
type `DELETE` when asked.

---

## Configuration reference

`/etc/ivm/config.toml` holds startup settings (paths, server interval, dashboard listener and
TLS). Everything else is configured in the dashboard. Reference:
[docs/CONFIGURATION.md](docs/CONFIGURATION.md) · example: [config/ivm.example.toml](config/ivm.example.toml).

## Resource consumption

Measured on a 2-vCPU Xeon (2.3 GHz) container with the 1.0.0-rc.1 release build (glibc 2.31 target), 5 minutes each:

| Scenario | Average CPU | Peak RSS | Threads |
|----------|:-----------:|:--------:|:-------:|
| 3 checks every 10 s + server metrics + dashboard open | 0.15 % of one core | 35.8 MB | 6 |
| Same + 2,000 imported configurations (stored, not tested) | 0.32 % of one core | 42.5 MB | 6 |

Importing 2,000 configurations is not the same as testing them: each test runs one short-lived
engine worker at a time per configuration interval. These are short measurements, not
guaranteed limits. Package binaries: `ivm` ≈ 13 MB, protocol test engine ≈ 15 MB.

## Troubleshooting

| Problem | Try |
|---------|-----|
| Dashboard unreachable | Your IP must be in the allowed sources; open the port in your firewall (IVM never changes it). |
| Forgot login code / locked out | `sudo ivm auth reset` |
| Status "degraded" | `sudo ivm diagnose`, `journalctl -u ivm -n 50` |
| Panel "refused by policy" | The address is private; approve the range only if it is yours. |
| Subscription tests "waiting" | Approve a test destination you control on the Subscriptions page. |

More: [docs/TROUBLESHOOTING.md](docs/TROUBLESHOOTING.md).

## Frequently asked questions

<details><summary>Do I need to install anything on my VPN nodes?</summary>
No. IVM runs on one server and reads panels through their APIs.</details>
<details><summary>Can IVM change users or settings on my panel?</summary>
No. Each adapter is restricted to read operations plus sign-in; anything else is refused before it is sent.</details>
<details><summary>Does a "healthy" configuration mean it works for my users?</summary>
It means a real HTTPS request went through that configuration from your server to your destination. Users on other networks may still see different results.</details>
<details><summary>Is my Telegram token or panel password visible anywhere?</summary>
No. They are stored encrypted, never shown again and redacted from logs.</details>
<details><summary>Does IVM open ports on my server?</summary>
Only the dashboard port, and only after you enable it, for the networks you allow.</details>

## Known limitations

- Panels are verified against their source code and controlled tests, not yet against live
  installations; X-UI 1.x is not covered.
- arm64 packages are planned but not yet built and verified.
- gRPC/XHTTP transports, Hysteria2 obfuscation and WARP `reserved` bytes are unsupported.
- A powered-off or isolated server cannot send alerts; the gap is shown when it returns.

## Roadmap

See [ROADMAP.md](ROADMAP.md): live verification per panel, arm64 packages, more transports,
additional observation points.

## Documentation

[Installation](docs/INSTALL.md) · [Configuration](docs/CONFIGURATION.md) ·
[Operations](docs/OPERATIONS.md) · [Backup and restore](docs/BACKUP-RESTORE.md) ·
[Troubleshooting](docs/TROUBLESHOOTING.md) · [Panels](docs/PANEL-COMPATIBILITY.md) ·
[Protocols](docs/PROTOCOL-COMPATIBILITY.md) · [Telegram](docs/TELEGRAM.md) ·
[Architecture](docs/ARCHITECTURE.md) · [Releasing](RELEASE.md) · [Changelog](CHANGELOG.md) ·
[Acceptance evidence](ACCEPTANCE.md)

## Contributing

Issues and pull requests are welcome — see [CONTRIBUTING.md](CONTRIBUTING.md) and the
[Code of Conduct](CODE_OF_CONDUCT.md). Questions: [SUPPORT.md](SUPPORT.md).

## Security reporting

Please report vulnerabilities privately — see [SECURITY.md](SECURITY.md).

## Sponsor information

The dashboard Overview shows one sponsor banner for **INMAPP** ([@inmapp](https://t.me/inmapp)).
Its logo ships inside IVM; the banner loads no third-party scripts, does no tracking and
pauses when it is off screen. Turn it off in **Settings › Advanced › Sponsorship**, or show
your own sponsor card instead (only one banner is ever shown). An installation upgraded with
sponsorship already switched off keeps it off. Sponsorship contact:
[@aqabolbol](https://t.me/aqabolbol) on Telegram.

## License

[GNU Affero General Public License v3.0 only](LICENSE). Release packages include the license
texts of all third-party components (`THIRD-PARTY-LICENSES.html`).

## Credits and acknowledgements

IVM is part of the INM project family. It builds on excellent open-source work, including
[Tokio](https://tokio.rs), [rustls](https://github.com/rustls/rustls),
[SQLite](https://sqlite.org) via rusqlite, [boringtun](https://github.com/cloudflare/boringtun),
[smoltcp](https://github.com/smoltcp-rs/smoltcp), [quinn](https://github.com/quinn-rs/quinn)
and the [shoes](https://github.com/cfal/shoes) proxy engine used for protocol tests.
