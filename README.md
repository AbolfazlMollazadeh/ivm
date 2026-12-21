<p align="center">
  <img src="assets/banner.png" alt="IVM — Intelligent VPN Monitor" width="100%">
</p>

<h1 align="center">IVM — Intelligent VPN Monitor</h1>

<p align="center">
  <a href="https://github.com/AbolfazlMollazadeh/ivm/releases"><img src="https://img.shields.io/github/v/release/AbolfazlMollazadeh/ivm?label=release&color=D4AF37" alt="Latest release"></a>
  <a href="LICENSE"><img src="https://img.shields.io/github/license/AbolfazlMollazadeh/ivm?color=D4AF37" alt="License"></a>
  <img src="https://img.shields.io/badge/platform-Linux%20amd64-555" alt="Platforms">
  <a href="https://t.me/INMLABS"><img src="https://img.shields.io/badge/INM%20LABS-Telegram-1689ce?logo=telegram&amp;logoColor=white" alt="INM LABS on Telegram"></a>
</p>

<p align="center">Monitor your Linux servers, network connections, VPN panels and subscription configurations from one dashboard. Get alerts and recovery notices in Telegram.</p>

<p align="center">
  <a href="README_FA.md">راهنمای فارسی</a> ·
  <a href="https://github.com/AbolfazlMollazadeh/ivm/releases/latest">Latest release</a> ·
  <a href="#tour">Screenshots</a> ·
  <a href="#documentation">Documentation</a> ·
  <a href="https://t.me/INMLABS">INM LABS · Telegram</a>
</p>

## 1. Install IVM

Run these commands over SSH on the Linux server that will host the dashboard. **Ubuntu 24.04 LTS (amd64)** is the tested setup. You need systemd, `sudo`, at least 128 MB of RAM for IVM, 200 MiB of free disk space and HTTPS access to GitHub.

~~~bash
bash <(curl -fsSL https://raw.githubusercontent.com/AbolfazlMollazadeh/ivm/main/install.sh)
~~~

The installer downloads the latest stable package for your system, verifies its signature and checksum, then starts IVM as a systemd service. It uses a prebuilt package, so the server needs no Rust toolchain, Docker or Node.js.

<details>
<summary>Other Linux versions and installation options</summary>

- Releases currently ship a Linux amd64 package. Builds target glibc 2.31 or newer. Ubuntu 22.04 and Debian 12/13 have limited installation evidence, and arm64 packages are pending. See the [compatibility matrix](docs/COMPATIBILITY.md) and [release assets](https://github.com/AbolfazlMollazadeh/ivm/releases).
- Run the installer with `--help` for all options. Use `--version vX.Y.Z` to pick a release, `--prerelease` to allow a release candidate, or `--no-setup` to skip the dashboard prompt.
- To inspect the installer, save it locally and open it before running the verification preview.

~~~bash
curl -fsSLo ivm-install.sh https://raw.githubusercontent.com/AbolfazlMollazadeh/ivm/main/install.sh
less ivm-install.sh
sudo bash ivm-install.sh --dry-run
~~~

- For offline packages, manual signature verification or source builds, see the [installation guide](docs/INSTALL.md). The pinned release key fingerprint (SHA-256 of the DER public key) is `324064988d516df6f0a25898e240cbccfab44d1b71367583e750361e81abc8da`.

</details>

## 2. Open the dashboard

1. Answer **Y** at **Enable Web Panel?** during installation. You can also enable it later with `sudo ivm` → **Web Panel** → **Install Web Panel**.
2. Open the full **Panel URL** printed in the terminal, including the port and generated path. Save the **Login Code** shown during setup and enter it on the sign-in page.
3. Open **Overview** for system health and active incidents. Open **Server** for CPU, memory, disk and traffic.

> [!IMPORTANT]
> Quick setup allows connections from any IP address and requires sign-in. To limit access, open `sudo ivm` → **Settings** → **Advanced Web Settings** → **IP Restrictions**. IVM leaves firewall rules to you. If the dashboard cannot be reached, check the panel port (usually `7780`) and your allowed IPs.

Quick setup attempts to obtain a trusted Let's Encrypt certificate. The service uses a local certificate if the request fails. HTTP-01 validation requires inbound port `80`. To manage or import a certificate, open **Advanced Web Settings** → **Certificate**.

<details>
<summary>Installation, terminal menu and sign-in</summary>

<p align="center"><a href="assets/screenshots/installation.png"><img src="assets/screenshots/installation.png" alt="Installer" width="100%"></a></p>

<p align="center"><a href="assets/screenshots/terminal.png"><img src="assets/screenshots/terminal.png" alt="IVM menu" width="100%"></a></p>

<p align="center"><a href="assets/screenshots/login.png"><img src="assets/screenshots/login.png" alt="Sign in" width="100%"></a></p>

</details>

## 3. Choose what to monitor

| I want to… | Where to start |
| --- | --- |
| Watch the server IVM runs on | Open **Server** for CPU, RAM, swap, disk, uptime and network traffic. This starts automatically. |
| Check whether a host, port, DNS server or website responds | In **Network**, add an ICMP ping, TCP, UDP request/reply, DNS, HTTP or HTTPS check. Results include response time and, where applicable, packet loss and certificate status. |
| Watch users, traffic and VPN node health | Open **VPN Panels** → **Connect Panel**. Pick your panel type, enter its HTTPS base address and provide the API token or account supported by that panel. **Test & Connect** shows which metrics are available. |
| Check individual VPN configurations | In **Subscriptions**, add a subscription URL or paste configurations. Approve an HTTPS test destination you control, then use **Test All** or wait for the scheduled checks. |
| Run checks from another server | Open **Nodes** → **Connect node**. Run the generated pairing command on the remote server and wait for its first heartbeat. Use the paired node as a check source to see how a destination behaves from that network. |

IVM uses read-only panel operations to collect metrics. Pairing a **server node** is a separate, optional setup for remote server metrics and network checks. A successful subscription test means IVM sent an HTTPS request through the configuration from the test server. Results can vary across networks.

<details>
<summary>Supported VPN panels</summary>

3X-UI (MHSanaei), Alireza X-UI, Marzban, Rebecca, PasarGuard, Marzneshin, Remnawave, Hiddify Manager, S-UI, H-UI, VPN-UI (Sir-MmD) and a configurable Generic REST adapter. Legacy vaxilu X-UI 0.3.x is limited to existing connections.

User counts, traffic and node metrics depend on the panel and account. The [panel compatibility matrix](docs/PANEL-COMPATIBILITY.md) lists sign-in methods, available metrics, versions and controlled-test coverage. Live verification is pending. Prefer a read-scoped token where the panel supports one.

</details>

<details>
<summary>Supported subscription formats and protocols</summary>

- **Imports** — Subscription URLs, pasted share links, base64 feeds, sing-box or Xray JSON, Clash/Mihomo YAML and WireGuard `.conf` files. Limits are 2 MiB per feed, 512 KiB for pasted text and 2,000 configurations per feed.
- **Connection tests** — VLESS, VMess, Trojan, Shadowsocks, Hysteria2, TUIC v5, WireGuard, SOCKS5 and HTTP/HTTPS proxies. The [protocol compatibility matrix](docs/PROTOCOL-COMPATIBILITY.md) lists tested transports and gaps, including gRPC, XHTTP and HTTP/2.
- **Results** — IVM refreshes subscriptions on a schedule and keeps the previous list if refresh fails. A test shows latency and the stage that failed. Health history distinguishes failed tests from missing or inconclusive results.

</details>

<a id="tour"></a>

## Dashboard tour

These screenshots use sample data. Select an image to see it at full size.

### Overview · First start

Start with the Mother server. The first traffic reading needs two counter samples. Select a source to inspect a single panel or return to **All panels** for the combined view.

<p align="center"><a href="assets/guide/home.png"><img src="assets/guide/home.png" alt="Overview · First start" width="100%"></a></p>

### Network · Compare two locations

Open **Network → Add monitor**. Choose **Check from**, then the protocol and destination. For example, check the same HTTPS health URL from the Mother and a remote node. Give each check a distinct name and the same interval. Compare their latency and failures over the same time range.

<p align="center"><a href="assets/guide/network.png"><img src="assets/guide/network.png" alt="Network · Compare two locations" width="100%"></a></p>

### Nodes · Trace a missing heartbeat

1. Choose **Nodes → Connect node**. Enter a name and the expected outgoing IPv4 or IPv6 address.
2. Select **Create join command** and **Copy**. Run the entire command as root on the remote node. Keep it private. Reopen a pending command in the same tab under **Waiting to join**.
3. Wait for the first heartbeat. **Connection log** shows the last report, the offline threshold and gaps between retained samples. A missed heartbeat alone cannot identify the cause.

<p align="center"><a href="assets/guide/nodes.png"><img src="assets/guide/nodes.png" alt="Nodes · Trace a missing heartbeat" width="100%"></a></p>

On the remote node, compare the service log with the gap shown above.

~~~bash
sudo ivm node status
sudo journalctl -u ivm -n 50 --no-pager
~~~

### Monitor details · Read the timeline

**Waiting** means no result has arrived yet. Check the selected source and its last heartbeat. If the range is empty, widen it before drawing conclusions. A failed check has a recorded outcome in **Event history**.

<p align="center"><a href="assets/guide/waiting.png"><img src="assets/guide/waiting.png" alt="Monitor details · Read the timeline" width="100%"></a></p>

### VPN Panels · Connect the right API

**Remnawave** uses an API token with access to statistics and nodes. Enter the root URL without `/auth/login`. Replace any previous password connection with a token. For **PasarGuard**, omit `/dashboard/#/`. For **3X-UI**, include your configured web base path once. Check the discovered node count after connecting.

<p align="center"><a href="assets/screenshots/panels.png"><img src="assets/screenshots/panels.png" alt="VPN Panels · Connect the right API" width="100%"></a></p>

### Server · Investigate a spike

Match the time of a latency spike to CPU, memory, swap and disk readings. Use the same time window on both charts.

<p align="center"><a href="assets/guide/server.png"><img src="assets/guide/server.png" alt="Server · Investigate a spike" width="100%"></a></p>

### Subscriptions · Inspect a configuration

Add a private subscription URL, open a configuration and compare its latest check with its history. Keep links and configuration details out of public reports.

<p align="center"><a href="assets/screenshots/subscriptions.png"><img src="assets/screenshots/subscriptions.png" alt="Subscriptions · Inspect a configuration" width="100%"></a></p>

## 4. Get alerts in Telegram

1. Create a bot with **@BotFather** and copy its token.
2. In the dashboard, open **Telegram Bot**, paste the token and select **Verify bot**. Open the bot's private chat and press **Start**, then confirm **Yes, this is me — connect** in IVM.
3. Choose Persian or English in **Notifications**. You can also enable daily summaries or Persian Humor Mode. Send `/menu` to the bot to open the status menu.

To pair with a numeric Telegram ID, use **Enter the chat ID manually instead** on the **Telegram Bot** page.

In **Alerts**, review open incidents, acknowledge or silence them, and schedule maintenance windows. Alerts and recovery notices use separate thresholds so that a brief spike is less likely to trigger a notification. The bot's status commands are read-only. [Telegram setup and commands](docs/TELEGRAM.md)

<p align="center"><a href="assets/guide/bot.png"><img src="assets/guide/bot.png" alt="Telegram bot setup" width="100%"></a></p>

### Alerts · Follow an incident

Check the affected resource and start time. Acknowledge an incident to record that someone is handling it. For planned work, schedule a maintenance window.

<p align="center"><a href="assets/screenshots/alerts.png"><img src="assets/screenshots/alerts.png" alt="Alerts · Follow an incident" width="100%"></a></p>

## Manage IVM

Open the management menu with `sudo ivm`.

| Task | Menu or command |
| --- | --- |
| Manage the dashboard or Telegram | **Web Panel** or **Telegram Bot** |
| See service status, restart it or read logs | **Service** |
| Reset a lost login code | `sudo ivm auth reset` |
| Back up or restore the database and settings | **Backup & Restore** · [Backup guide](docs/BACKUP-RESTORE.md) |
| Update, repair or switch back to an installed release | **Update** · [Operations guide](docs/OPERATIONS.md) |
| Remove IVM | **Uninstall** keeps monitoring data by default. Purge removes it after confirmation. |

Updates back up and verify your data first, retain existing dashboard settings and switch back if the new service fails to start. Backups contain credentials and encryption keys, so store them securely. Startup settings are in `/etc/ivm/config.toml`, and IVM stores its data under `/var/lib/ivm`.

### Troubleshooting

| What you see | What to check |
| --- | --- |
| The dashboard will not open | Use the full printed URL, then check firewall and IP restrictions. |
| IVM reports a degraded service | Run `sudo ivm diagnose` or read recent logs with `sudo journalctl -u ivm -n 50`. |
| IVM refuses a panel address | Private addresses require approval. Approve only a range you control. |
| Subscription tests stay on Waiting | Approve a test destination you control in **Subscriptions**. |
| Alerts stop while the host is offline | An offline IVM host cannot send alerts. Its dashboard shows a gap after it reconnects. |

[More troubleshooting steps](docs/TROUBLESHOOTING.md)

### Settings · Update an existing installation

Use the **Update** menu in `sudo ivm` or run the following over SSH to request the latest stable release. Keep a backup before updating.

~~~bash
bash <(curl -fsSL https://raw.githubusercontent.com/AbolfazlMollazadeh/ivm/main/install.sh) --action update
~~~

<p align="center"><a href="assets/guide/settings.png"><img src="assets/guide/settings.png" alt="Settings · Update an existing installation" width="100%"></a></p>

## Documentation

| Topic | Guides |
| --- | --- |
| Install and operate | [Installation](docs/INSTALL.md) · [Configuration](docs/CONFIGURATION.md) · [Example configuration](config/ivm.example.toml) · [Operations](docs/OPERATIONS.md) |
| Compatibility | [Linux](docs/COMPATIBILITY.md) · [VPN panels](docs/PANEL-COMPATIBILITY.md) · [Protocols](docs/PROTOCOL-COMPATIBILITY.md) · [Test evidence](ACCEPTANCE.md) |
| Security | [Security policy](SECURITY.md) · [Security review](docs/SECURITY-REVIEW.md) · [Threat model](docs/THREAT-MODEL.md) |
| Project and contributions | [Architecture](docs/ARCHITECTURE.md) · [Roadmap](ROADMAP.md) · [Changelog](CHANGELOG.md) · [Release process](RELEASE.md) · [Contributing](CONTRIBUTING.md) · [Code of conduct](CODE_OF_CONDUCT.md) · [Support](SUPPORT.md) |

<details>
<summary>Data retention, security and resource use</summary>

- **History** — Raw samples for 7 days, five-minute summaries for 30 days and hourly summaries for 365 days. Availability is based on observed results, and charts show gaps in the data.
- **Security** — IVM runs under an unprivileged account. It stores credentials encrypted, redacts them from logs, rate-limits sign-in attempts and requires HTTPS for the dashboard. See the [security policy](SECURITY.md) for how to report a vulnerability privately.
- **Resource use** — A short test of v1.0.0-rc.1 recorded 35.8 MB peak memory with three active checks and an open dashboard, and 42.5 MB with 2,000 configurations also stored. The test did not run those configurations.

</details>

## License and credits

[GNU Affero General Public License v3.0 only](LICENSE). Release packages include third-party license notices.

IVM is part of the INM project family and builds on [Tokio](https://tokio.rs), [rustls](https://github.com/rustls/rustls), [SQLite](https://sqlite.org) via rusqlite, [boringtun](https://github.com/cloudflare/boringtun), [smoltcp](https://github.com/smoltcp-rs/smoltcp), [quinn](https://github.com/quinn-rs/quinn) and the [shoes](https://github.com/cfal/shoes) protocol test engine.

---

**Follow IVM** · [INM LABS on Telegram](https://t.me/INMLABS) · [Release history](CHANGELOG.md)
