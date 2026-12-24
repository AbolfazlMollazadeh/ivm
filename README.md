<p align="center">
  <img src="assets/banner.png" alt="IVM — Intelligent VPN Monitor" width="100%">
</p>

<h1 align="center">IVM — Intelligent VPN Monitor</h1>

<p align="center">Self-hosted monitoring for Linux servers, network paths, VPN panels and subscription configurations.<br>One dashboard, honest history, and alerts in Telegram.</p>

<p align="center">
  <a href="https://github.com/AbolfazlMollazadeh/ivm/releases/latest"><img src="https://img.shields.io/github/v/release/AbolfazlMollazadeh/ivm?label=release&color=D4AF37" alt="Latest release"></a>
  <a href="https://github.com/AbolfazlMollazadeh/ivm/releases"><img src="https://img.shields.io/github/downloads/AbolfazlMollazadeh/ivm/total?label=Downloads&color=D4AF37" alt="Downloads"></a>
  <a href="LICENSE"><img src="https://img.shields.io/github/license/AbolfazlMollazadeh/ivm?color=D4AF37" alt="License"></a>
  <a href="#supported-systems"><img src="https://img.shields.io/badge/platform-Linux%20amd64-555" alt="Platform: Linux amd64"></a>
  <a href="https://t.me/INMLABS"><img src="https://img.shields.io/badge/Telegram-INM%20LABS-1689ce?logo=telegram&amp;logoColor=white" alt="INM LABS on Telegram"></a>
</p>

<p align="center">
  <b>English</b> · <a href="README_FA.md">فارسی</a>
</p>

<p align="center">
  Official Telegram channel: <a href="https://t.me/INMLABS"><b>t.me/INMLABS</b></a>
</p>

<p align="center">
  <a href="assets/screenshots/overview.png"><img src="assets/screenshots/overview.png" alt="IVM Overview: navigation, open incident, network traffic and service health" width="100%"></a>
</p>

<p align="center"><sub>Every screenshot shows the real dashboard with sample data.</sub></p>

<p align="center">
  <a href="#quick-installation">Install</a> ·
  <a href="#key-features">Features</a> ·
  <a href="#troubleshooting">Troubleshooting</a> ·
  <a href="#documentation">Documentation</a>
</p>

## Quick installation

Run this over SSH on the server that will host the dashboard:

```bash
bash <(curl -fsSL https://raw.githubusercontent.com/AbolfazlMollazadeh/ivm/main/install.sh)
```

The installer downloads the latest stable package, verifies its signature and checksums, and starts IVM as a systemd service. No Rust, Docker or Node.js is needed.

1. Answer **Y** at **Enable Web Panel?**, or enable it later with `sudo ivm` → **Web Panel**.
2. Open the printed **Panel URL**, including its port and path.
3. Sign in with the printed **Login Code**.

<p align="center"><a href="assets/screenshots/login.png"><img src="assets/screenshots/login.png" alt="Sign-in page" width="80%"></a></p>

> [!IMPORTANT]
> Quick setup accepts connections from any address and requires sign-in. To limit access, open `sudo ivm` → **Settings** → **Advanced Web Settings** → **IP Restrictions**. IVM never changes your firewall.

<details>
<summary>Installer options and inspection before running</summary>

| Option | Effect |
| --- | --- |
| `--version vX.Y.Z` | Install this exact release |
| `--prerelease` | Allow a release candidate |
| `--action A` | `install`, `update`, `reinstall`, `repair`, `rollback`, `uninstall` or `purge` |
| `--no-setup` | Skip the setup wizard |
| `--node` | Install as a server node without a dashboard |
| `--offline DIR` | Install from verified local files |
| `--dry-run` | Verify everything, change nothing |

```bash
curl -fsSLo ivm-install.sh https://raw.githubusercontent.com/AbolfazlMollazadeh/ivm/main/install.sh
less ivm-install.sh
sudo bash ivm-install.sh --dry-run
```

Manual verification and offline installation: [installation guide](docs/INSTALL.md). Release key fingerprint (SHA-256 of the DER public key):
`324064988d516df6f0a25898e240cbccfab44d1b71367583e750361e81abc8da`

</details>

## Key features

| Area | What you get |
| --- | --- |
| **Server** | CPU, memory, swap, disks, traffic, uptime, default gateway and capacity advice |
| **Network** | Ping, TCP, UDP, DNS, HTTP and HTTPS checks with latency, loss and events, and early warnings before an outage |
| **Network tools** | Path MTU, route analysis and route changes, from the Mother or a node |
| **Nodes** | Check the same destination from several servers, each paired with one command |
| **VPN panels** | Users, traffic and node health through read-only panel APIs; MikroTik routers (experimental) |
| **Subscriptions** | Real HTTPS requests through each configuration, not just an open port |
| **Alerts** | Incidents with separate opening and recovery conditions, silencing and maintenance windows |
| **Telegram** | Alerts, a daily summary and a read-only status menu, optionally through a proxy |

Gaps stay gaps: IVM never draws a line across missing data or counts an unmeasured check as a success.

## Architecture and deployment

IVM is one Rust service with an embedded SQLite database and an embedded dashboard.

```text
                        ┌────────────────────────────┐
  Browser ── HTTPS ───▶ │  Mother server (IVM)       │ ── HTTPS ─▶ VPN panel APIs
                        │  dashboard · checks · data │ ── tests ─▶ subscription configurations
  Server nodes ─ HTTPS ▶│  alerts                    │ ── HTTPS ─▶ Telegram (direct or proxy)
                        └────────────────────────────┘
```

- **Single server:** install IVM and monitor that server, your destinations and your panels.
- **With server nodes:** add other Linux servers as extra viewpoints. Nodes call the Mother; the Mother never opens connections to them.
- **Without a dashboard:** the engine and Telegram work without the web panel.

More in [Architecture](docs/ARCHITECTURE.md).

## Server monitoring

**Server** starts by itself. Open a tile for its history, and compare a latency spike with CPU, memory, disk and traffic over the same time range.

<p align="center"><a href="assets/screenshots/server.png"><img src="assets/screenshots/server.png" alt="Server page with resources and traffic" width="100%"></a></p>

## Network monitoring

Choose **Network** → **Add monitor**, then the protocol, the destination and the server to check from. Search, filter, edit, pause and test monitors from the same list.

<p align="center"><a href="assets/screenshots/network.png"><img src="assets/screenshots/network.png" alt="Network monitors with status, latency and trends" width="100%"></a></p>

Open a monitor for its latency history, events and the reason of the last failure. **Waiting** means that no result has arrived yet.

A new server starts with nine monitors: Google, Cloudflare and GitHub by HTTPS, and six public DNS services. Change, pause or delete them like any other. **Degraded** means slower or less reliable than usual; **Outage risk** means that failures come and go, not that the destination is down. What each type proves is described in [Network monitoring](docs/MONITORING.md).

<p align="center"><a href="assets/screenshots/network-detail.png"><img src="assets/screenshots/network-detail.png" alt="Latency history of one monitor" width="100%"></a></p>

## Remote server nodes

<p align="center"><a href="assets/screenshots/nodes.png"><img src="assets/screenshots/nodes.png" alt="Mother server, server nodes and VPN panel nodes" width="100%"></a></p>

1. Open **Nodes** → **Connect node** and enter a name and the node's outgoing address.
2. Copy the command and run it as root on the other server. It installs IVM if needed and pairs the node. The code works once and expires.
3. The dashboard shows each step until the first heartbeat arrives.

<p align="center"><a href="assets/screenshots/pairing.png"><img src="assets/screenshots/pairing.png" alt="Pairing a node, waiting for the remote server" width="100%"></a></p>

If a node goes quiet, run these on the node:

```bash
sudo ivm node status    # pairing and last heartbeat
sudo ivm node logs      # connection log
sudo ivm node repair    # fix ownership of the pairing files and restart
```

## VPN panel monitoring

Choose **VPN Panels** → **Connect Panel**, pick the type, enter its HTTPS address and the API token or account that the panel supports. **Test & Connect** checks the connection before anything is stored.

<p align="center"><a href="assets/screenshots/panels.png"><img src="assets/screenshots/panels.png" alt="Connected VPN panels" width="100%"></a></p>

Each panel node has its own history of traffic, CPU, memory and outages.

<p align="center"><a href="assets/screenshots/panel-node.png"><img src="assets/screenshots/panel-node.png" alt="Traffic history of a VPN panel node with an outage" width="100%"></a></p>

<p align="center"><a href="assets/screenshots/router.png"><img src="assets/screenshots/router.png" alt="MikroTik router with resources and connection state, sample data" width="100%"></a></p>

**Supported:** 3X-UI, Alireza X-UI, Marzban, Rebecca, PasarGuard, Marzneshin, Remnawave, Hiddify Manager, S-UI, H-UI, VPN-UI and a configurable Generic REST adapter. **MikroTik RouterOS** v6 and v7 is **experimental**: read through its encrypted API, tested with a simulated router only (see [MikroTik](docs/MIKROTIK.md)). **Remnawave** accepts an API token only. The [compatibility matrix](docs/PANEL-COMPATIBILITY.md) lists metrics, sign-in methods and what has been tested; tests so far used controlled servers.

## Subscription monitoring

Add a subscription URL or paste configurations. A successful test means that an HTTPS request went through the configuration **from your server**; users on other networks may see different results.

<p align="center"><a href="assets/screenshots/subscriptions.png"><img src="assets/screenshots/subscriptions.png" alt="Subscription configurations with latency and availability" width="100%"></a></p>

- **Tests:** VLESS, VMess, Trojan, Shadowsocks, Hysteria2, TUIC v5, WireGuard, SOCKS5 and HTTP/HTTPS proxies. See the [protocol matrix](docs/PROTOCOL-COMPATIBILITY.md) for transports and gaps.
- **Imports:** URLs, share links, base64, sing-box or Xray JSON, Clash/Mihomo YAML and WireGuard files.

## Telegram bot

1. Create a bot with **@BotFather** and copy its token.
2. In **Telegram Bot**, paste the token and choose **Verify bot**.
3. Press **Start** in the bot's private chat, then confirm in the dashboard.

Messages are available in English and Persian. Send `/menu` for a read-only status menu. The bot answers only the paired private chat. [Telegram guide](docs/TELEGRAM.md)

<p align="center"><a href="assets/screenshots/telegram.png"><img src="assets/screenshots/telegram.png" alt="Connected Telegram bot and message preview" width="100%"></a></p>

## Telegram proxy

If the server cannot reach Telegram, open **Telegram Bot** → **Connection to Telegram** → **Proxy**. SOCKS5h, SOCKS5, HTTP and HTTPS proxies are supported. The same settings are in `sudo ivm` → **Telegram Bot**.

- Only Telegram traffic uses the proxy.
- While it is on, IVM never falls back to a direct connection.
- The password is stored encrypted and never shown again.

<p align="center"><a href="assets/screenshots/proxy.png"><img src="assets/screenshots/proxy.png" alt="Telegram proxy settings" width="100%"></a></p>

## Alerts and incidents

**Alerts** lists open and recovered incidents with the affected resource, the reason and a next step. Acknowledge an incident, silence it for an hour, or plan a maintenance window. Thresholds are adjustable.

<p align="center"><a href="assets/screenshots/alerts.png"><img src="assets/screenshots/alerts.png" alt="Open incidents" width="100%"></a></p>

> [!NOTE]
> A server that is offline cannot send its own alerts. Its history shows the gap after it returns.

## Dashboard settings

Theme (system, light or dark), time zone, login code, backup, alert thresholds, maintenance windows and location data are in **Settings**.

<p align="center"><a href="assets/screenshots/settings.png"><img src="assets/screenshots/settings.png" alt="Dashboard settings" width="100%"></a></p>

The dashboard is built for phones too:

<p align="center">
  <img src="assets/screenshots/mobile-overview.png" alt="Overview on a phone" width="24%">
  <img src="assets/screenshots/mobile-network.png" alt="Network on a phone" width="24%">
  <img src="assets/screenshots/mobile-nodes.png" alt="Nodes on a phone" width="24%">
  <img src="assets/screenshots/mobile-subscriptions.png" alt="Subscriptions on a phone" width="24%">
</p>

## HTTPS and certificates

The dashboard is HTTPS only. Quick setup requests a Let's Encrypt certificate, which needs inbound port `80`, and renews it automatically. If that fails, IVM uses a local certificate and says so; browsers will show a warning. Import your own certificate or request a new one in `sudo ivm` → **Settings** → **Advanced Web Settings** → **Certificate**, or inspect the current one:

```bash
sudo ivm tls show
```

## Backup and restore

```bash
sudo ivm backup create
sudo ivm backup verify FILE
sudo systemctl stop ivm
sudo ivm backup restore FILE --yes
sudo systemctl start ivm
```

A backup contains the database, settings, certificate and the **master key**. Store it like a password. [Backup guide](docs/BACKUP-RESTORE.md)

## Update and rollback

```bash
bash <(curl -fsSL https://raw.githubusercontent.com/AbolfazlMollazadeh/ivm/main/install.sh) --action update
```

An update first writes and verifies a backup, keeps your settings and history, and returns to the previous version if the new one does not start. To go back later:

```bash
sudo ivm release list
sudo ivm release rollback VERSION
```

Server nodes are updated with the same command, run on the node. [Operations guide](docs/OPERATIONS.md)

## Troubleshooting

| What you see | What to do |
| --- | --- |
| The dashboard does not open | Use the full printed URL (`sudo ivm web url`), then check the firewall and IP restrictions |
| Lost login code | `sudo ivm auth reset` |
| Degraded service | `sudo ivm diagnose` or `sudo journalctl -u ivm -n 50` |
| A node stays offline | `sudo ivm node status` and `sudo ivm node logs` on the node |
| A panel address is refused | Private addresses need your approval; approve only ranges you control |
| Telegram cannot be reached | Test a proxy in **Telegram Bot** → **Connection to Telegram** |

[More solutions](docs/TROUBLESHOOTING.md)

## Supported systems

| System | amd64 | arm64 |
| --- | --- | --- |
| Ubuntu 24.04 LTS | Tested | No package yet |
| Ubuntu 22.04, Debian 12/13 | Limited evidence | No package yet |

Packages target glibc 2.31 or newer. See the [compatibility matrix](docs/COMPATIBILITY.md) for the evidence behind each row.

## Resource requirements

- systemd and root access for installation
- 200 MiB of free disk space for installation, plus room for history
- HTTPS access to GitHub for installation and updates

Raw samples are kept for 7 days, five-minute summaries for 30 days and hourly summaries for 365 days. Memory use depends on the number of checks, panels and configurations; the systemd unit limits it to 256 MB.

## Security

- The service runs as an unprivileged user; stored credentials are encrypted and redacted from logs.
- The dashboard needs a login code, limits sign-in attempts and uses a private path.
- Panel access is read-only, and destinations on private networks need approval.
- Releases are signed, and the installer refuses a package that does not verify.

Report a vulnerability privately as described in the [security policy](SECURITY.md). Background: [security review](docs/SECURITY-REVIEW.md) and [threat model](docs/THREAT-MODEL.md).

## Development and testing

Building needs Rust 1.89 or newer.

```bash
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
tests/browser/run.sh     # Node.js with Playwright and Chromium
```

See [Contributing](CONTRIBUTING.md) and the [test evidence](ACCEPTANCE.md).

## Documentation

| Topic | Guides |
| --- | --- |
| Use | [Installation](docs/INSTALL.md) · [Network monitoring](docs/MONITORING.md) · [Configuration](docs/CONFIGURATION.md) · [Operations](docs/OPERATIONS.md) · [Telegram](docs/TELEGRAM.md) · [Backup](docs/BACKUP-RESTORE.md) · [Troubleshooting](docs/TROUBLESHOOTING.md) |
| Compatibility | [Linux](docs/COMPATIBILITY.md) · [VPN panels](docs/PANEL-COMPATIBILITY.md) · [Protocols](docs/PROTOCOL-COMPATIBILITY.md) |
| Project | [Architecture](docs/ARCHITECTURE.md) · [Changelog](CHANGELOG.md) · [Roadmap](ROADMAP.md) · [Release process](RELEASE.md) · [Code of conduct](CODE_OF_CONDUCT.md) · [Support](SUPPORT.md) |

## License and credits

[GNU Affero General Public License v3.0 only](LICENSE). Packages include third-party license notices.

IVM is part of the INM project family and builds on [Tokio](https://tokio.rs), [rustls](https://github.com/rustls/rustls), [SQLite](https://sqlite.org) via rusqlite, [boringtun](https://github.com/cloudflare/boringtun), [smoltcp](https://github.com/smoltcp-rs/smoltcp), [quinn](https://github.com/quinn-rs/quinn) and the [shoes](https://github.com/cfal/shoes) protocol test engine.

## Community

News, releases and announcements are posted in the official Telegram channel.

<p align="center">
  <a href="https://t.me/INMLABS"><img src="https://img.shields.io/badge/Join%20INM%20LABS%20on%20Telegram-1689ce?style=for-the-badge&amp;logo=telegram&amp;logoColor=white" alt="Join INM LABS on Telegram"></a>
</p>
