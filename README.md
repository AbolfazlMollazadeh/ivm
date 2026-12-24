<p align="center">
  <a href="https://abolfazlmollazadeh.github.io/ivm/"><picture>
    <source media="(prefers-reduced-motion: reduce) and (max-width: 600px)" srcset="assets/readme/hero-mobile-still.webp">
    <source media="(prefers-reduced-motion: reduce)" srcset="assets/readme/hero-still.webp">
    <source media="(max-width: 600px)" srcset="assets/readme/hero-mobile.webp">
    <img src="assets/readme/hero.webp" width="720" alt="IVM, Intelligent VPN Monitor: the dashboard on a desktop, then on a phone">
  </picture></a>
</p>

<p align="center"><a href="https://abolfazlmollazadeh.github.io/ivm/"><b>▶ Live Demo</b></a><br><sub>simulated data, no installation</sub></p>

<p align="center">
  <a href="https://github.com/AbolfazlMollazadeh/ivm/releases/latest"><img src="https://img.shields.io/github/v/release/AbolfazlMollazadeh/ivm?style=flat&amp;logo=github&amp;logoColor=F5D98E&amp;label=release&amp;labelColor=24262C&amp;color=3A3D45" alt="Latest release"></a>
  <a href="https://github.com/AbolfazlMollazadeh/ivm/stargazers"><img src="https://img.shields.io/github/stars/AbolfazlMollazadeh/ivm?style=flat&amp;logo=github&amp;logoColor=F5D98E&amp;label=stars&amp;labelColor=24262C&amp;color=3A3D45" alt="GitHub stars"></a>
  <a href="https://github.com/AbolfazlMollazadeh/ivm/releases"><img src="https://img.shields.io/github/downloads/AbolfazlMollazadeh/ivm/total?style=flat&amp;logo=linux&amp;logoColor=F5D98E&amp;label=downloads&amp;labelColor=24262C&amp;color=3A3D45" alt="Release file downloads"></a>
  <a href="LICENSE"><img src="https://img.shields.io/github/license/AbolfazlMollazadeh/ivm?style=flat&amp;logo=gnu&amp;logoColor=F5D98E&amp;label=license&amp;labelColor=24262C&amp;color=3A3D45" alt="License"></a>
  <a href="https://github.com/AbolfazlMollazadeh/ivm/actions/workflows/ci.yml?query=branch%3Amain"><img src="https://img.shields.io/github/actions/workflow/status/AbolfazlMollazadeh/ivm/ci.yml?branch=main&amp;event=push&amp;style=flat&amp;logo=githubactions&amp;logoColor=F5D98E&amp;label=build&amp;labelColor=24262C" alt="Build status of main"></a>
</p>

<p align="center"><b>English</b> · <a href="README_FA.md">فارسی</a> · <a href="README_RU.md">Русский</a> · <a href="README_ZH.md">简体中文</a></p>

IVM is a lightweight, self-hosted, open-source monitor for Linux servers, networks, VPN panels and subscription configurations.

<a id="install"></a>

## 🚀 Quick Start

### Install

```bash
bash <(curl -fsSL https://raw.githubusercontent.com/AbolfazlMollazadeh/ivm/main/install.sh)
```

1. Run the install command on your server.
2. Answer **Y** to **Enable Web Panel?**
3. Open the **Panel URL** and enter the **Login Code**.

### Update

```bash
bash <(curl -fsSL https://raw.githubusercontent.com/AbolfazlMollazadeh/ivm/main/install.sh) --action update
```

### Open management menu

```bash
sudo ivm
```

**Supported systems:** Ubuntu 22.04 / 24.04 and Debian 12 / 13, amd64.

> **Security:** the panel accepts connections from any address and is protected by the login code. You can [restrict access by IP](docs/INSTALL.md#after-installing). Without a public certificate, your browser shows a warning.

<a id="features"></a>

## ✨ Features

| Feature | Description |
| :--- | :--- |
| 🖥️ **Server Monitoring** | CPU, RAM, disk, traffic and uptime, with history. |
| 🌐 **Network Monitoring** | ICMP, TCP, UDP, DNS, HTTP and HTTPS checks. |
| 📡 **Distributed Nodes** | Check the same destination from several locations. |
| 📉 **Degradation Detection** | Finds unusual latency, jitter and packet loss. |
| ⚠️ **Outage Risk Detection** | Shows early warning signs of possible connection problems. |
| 🛠️ **Network Diagnostics** | MTU discovery, route analysis and route change detection. |
| 🔌 **Gateway Monitoring** | Detects problems with the default gateway. |
| 📊 **Network Capacity** | Bandwidth use and saturation, when the link speed is known. |
| 🛡️ **VPN Panels** | Users, traffic and panel health, read-only. |
| 🔗 **Subscriptions** | Tests each VPN configuration with a real request. |
| 📶 **MikroTik** | Experimental, read-only monitoring of RouterOS v6 and v7. |
| 🔔 **Smart Alerts** | Notifies you when an incident starts and when it ends. |
| ✈️ **Telegram Bot** | Notifications, daily summary and current status. |
| 🎨 **Web Dashboard** | Live charts on desktop and phone, dark and light themes. |
| 💾 **Backup & Recovery** | Backup, restore and rollback of updates. |

## 🧩 Compatibility

### VPN panels

| Group | Panels |
| :--- | :--- |
| **X-UI** | 3X-UI, Alireza X-UI |
| **Marzban family** | Marzban, Marzneshin, PasarGuard, Rebecca |
| **Other panels** | Remnawave, Hiddify Manager, S-UI, H-UI, VPN-UI |
| **Custom** | Generic REST adapter |

### VPN protocols

| Type | Protocols |
| :--- | :--- |
| **Encrypted proxy** | VLESS, VMess, Trojan, Shadowsocks |
| **QUIC** | Hysteria2, TUIC v5 |
| **Tunnel** | WireGuard |
| **Standard proxy** | SOCKS5, HTTP(S) |

### MikroTik RouterOS (Experimental)

RouterOS v6 and v7, read-only. Tested with simulated routers, not with real RouterOS devices.

Details: [panels](docs/PANEL-COMPATIBILITY.md) · [protocols](docs/PROTOCOL-COMPATIBILITY.md) · [MikroTik](docs/MIKROTIK.md)

## 📊 Performance

| Metric | Measured in v1.0.7 |
| :--- | :--- |
| Mother server memory | **About 13 MB** |
| Node memory | **About 12 MB** |
| Program size | **14.2 MB** |
| CPU under heavy load | **0.42–0.43% of one core** |
| Missed results under heavy load | **0** |

Lab test on a 4-core amd64 machine. Memory is for a light load; heavy load means 106 monitors every 10 seconds. Your results may differ. [Full report](docs/V1.0.7-RESOURCES.md)

<a id="documentation"></a>

## 📖 Documentation

| Topic | Guides |
| :--- | :--- |
| **Setup** | [Installation and updates](docs/INSTALL.md) · [Configuration](docs/CONFIGURATION.md) |
| **Monitoring** | [Network monitoring](docs/MONITORING.md) · [VPN panels](docs/PANEL-COMPATIBILITY.md) · [Nodes](docs/OPERATIONS.md#server-nodes) · [Telegram](docs/TELEGRAM.md) |
| **Operation** | [Backup and recovery](docs/BACKUP-RESTORE.md) · [Troubleshooting](docs/TROUBLESHOOTING.md) |
| **Reference** | [Performance](docs/V1.0.7-RESOURCES.md) · [Screenshots](docs/SCREENSHOTS.md) · [Changelog](CHANGELOG.md) |

<a id="security"></a>

## 🔒 Security

- Self-hosted, with no telemetry.
- Stored credentials are encrypted.
- Panels and routers are only read, never changed.
- Releases are signed, and the installer verifies them.
- The standard monitors contact Google, Cloudflare, GitHub and public DNS services every minute. You can pause or delete them.

Release key fingerprint (SHA-256 of the DER public key):

`324064988d516df6f0a25898e240cbccfab44d1b71367583e750361e81abc8da`

Report vulnerabilities privately: [security policy](SECURITY.md).

## 🤝 Community and License

<p align="center">
  <a href="https://t.me/INMLABS"><b>INM LABS</b></a> · <a href="https://t.me/inmapp"><b>INMAPP</b></a> · <a href="SUPPORT.md">Support</a> · <a href="CONTRIBUTING.md">Contributing</a> · <a href="https://t.me/aqabolbol">Sponsorship</a> · <a href="LICENSE">AGPL-3.0 License</a>
</p>
