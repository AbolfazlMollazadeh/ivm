<p align="center">
  <a href="https://abolfazlmollazadeh.github.io/ivm/"><picture>
    <source media="(prefers-reduced-motion: reduce) and (max-width: 600px)" srcset="assets/readme/hero-mobile-still.webp">
    <source media="(prefers-reduced-motion: reduce)" srcset="assets/readme/hero-still.webp">
    <source media="(max-width: 600px)" srcset="assets/readme/hero-mobile.webp">
    <img src="assets/readme/hero.webp" width="800" alt="IVM, Intelligent VPN Monitor: the dashboard on a desktop and on a phone">
  </picture></a>
</p>

<p align="center"><a href="https://abolfazlmollazadeh.github.io/ivm/"><b>Live Demo →</b></a></p>

<p align="center">
  <a href="https://github.com/AbolfazlMollazadeh/ivm/releases/latest"><img src="https://img.shields.io/github/v/release/AbolfazlMollazadeh/ivm?style=flat&amp;logo=github&amp;logoColor=F5D98E&amp;label=release&amp;labelColor=24262C&amp;color=3A3D45" alt="Latest release"></a>
  <a href="https://github.com/AbolfazlMollazadeh/ivm/stargazers"><img src="https://img.shields.io/github/stars/AbolfazlMollazadeh/ivm?style=flat&amp;logo=github&amp;logoColor=F5D98E&amp;label=stars&amp;labelColor=24262C&amp;color=3A3D45" alt="GitHub stars"></a>
  <a href="https://github.com/AbolfazlMollazadeh/ivm/releases"><img src="https://img.shields.io/github/downloads/AbolfazlMollazadeh/ivm/total?style=flat&amp;logo=linux&amp;logoColor=F5D98E&amp;label=downloads&amp;labelColor=24262C&amp;color=3A3D45" alt="Release file downloads"></a>
  <a href="LICENSE"><img src="https://img.shields.io/github/license/AbolfazlMollazadeh/ivm?style=flat&amp;logo=gnu&amp;logoColor=F5D98E&amp;label=license&amp;labelColor=24262C&amp;color=3A3D45" alt="License"></a>
  <a href="https://github.com/AbolfazlMollazadeh/ivm/actions/workflows/ci.yml?query=branch%3Amain"><img src="https://img.shields.io/github/actions/workflow/status/AbolfazlMollazadeh/ivm/ci.yml?branch=main&amp;event=push&amp;style=flat&amp;logo=githubactions&amp;logoColor=F5D98E&amp;label=CI&amp;labelColor=24262C" alt="CI on main"></a>
</p>

<p align="center"><b>English</b> · <a href="README_FA.md">فارسی</a> · <a href="README_RU.md">Русский</a> · <a href="README_ZH.md">简体中文</a></p>

IVM is a lightweight, self-hosted, open-source monitor for Linux servers, network quality, VPN panels, distributed nodes and subscription configurations.

It shows what is slow, what is failing and where the problem starts. Everything runs on your own server, with no cloud account.

<a id="install"></a>

## 🚀 Quick Start

Run this over SSH on the server that will host the dashboard:

```bash
bash <(curl -fsSL https://raw.githubusercontent.com/AbolfazlMollazadeh/ivm/main/install.sh)
```

Answer **Y** at **Enable Web Panel?**, open the printed **Panel URL** and sign in with the **Login Code**, which is shown only once.

**Requirements:** Ubuntu 22.04 or 24.04, or Debian 12 or 13, on amd64, with systemd and root access.

> **Access:** the quick setup accepts connections from any address and protects them with the login code. To allow only your own addresses, run `sudo ivm` and open **Settings → Advanced Web Settings → IP Restrictions**. IVM never changes your firewall.
>
> Without a domain, IVM uses its own HTTPS certificate, so your browser shows a warning.

To update, run the command below. It makes a backup first and returns to the previous version if the new one does not start. All options are in the [installation guide](docs/INSTALL.md).

```bash
bash <(curl -fsSL https://raw.githubusercontent.com/AbolfazlMollazadeh/ivm/main/install.sh) --action update
```

<a id="features"></a>

## ✨ Features

**Servers and nodes**

- CPU, memory, disk, traffic and uptime of each server, with history.
- Extra servers join as nodes with one command, so you can test a destination from several places.
- Gateway checks, and link saturation when the link speed is known.

**Network**

- Ping, TCP, UDP, DNS, HTTP and HTTPS monitors with latency and packet loss.
- Early signs of degradation and outage risk, shown separately from a confirmed outage.
- MTU discovery, route analysis and a history of route changes.

**VPN services**

- Users, traffic and node health of your VPN panels, read-only.
- Subscription health, tested with a real request through each configuration.

**Alerts and dashboard**

- Telegram notifications, a daily summary and a read-only bot menu.
- A responsive dashboard with dark and light themes.

## Compatibility

- **Panels:** 3X-UI, Alireza X-UI, Marzban, Marzneshin, PasarGuard, Rebecca, Remnawave, Hiddify Manager, S-UI, H-UI, VPN-UI and a generic REST adapter. [Details and test status](docs/PANEL-COMPATIBILITY.md)
- **Protocols:** VLESS, VMess, Trojan, Shadowsocks, Hysteria2, TUIC v5, WireGuard, SOCKS5 and HTTP(S) proxy. [Supported variants](docs/PROTOCOL-COMPATIBILITY.md)
- **Routers (Experimental):** MikroTik RouterOS v6 and v7, read-only. Tested with a simulated router only, not yet on a real device. [Setup](docs/MIKROTIK.md)

## Preview

The [live demo](https://abolfazlmollazadeh.github.io/ivm/) is the full v1.0.7 dashboard with sample data, and needs no installation. More pictures are in the [screenshot gallery](docs/SCREENSHOTS.md).

<p align="center"><img src="assets/readme/network-detail.webp" width="720" alt="Latency history of one monitor, with sample data"></p>

## Performance

In our lab, on a 4-core amd64 machine with a light load, IVM used about 13 MB of memory on the main server and 12 MB on a node. Signing in briefly raises this to about 31 MB. The program is 14.2 MB. Your results will vary. [Method, all results and limits](docs/V1.0.7-RESOURCES.md)

<a id="documentation"></a>

## 📖 Documentation

- [Installation and updates](docs/INSTALL.md)
- [Configuration](docs/CONFIGURATION.md)
- [Network monitoring](docs/MONITORING.md)
- [VPN panels](docs/PANEL-COMPATIBILITY.md)
- [Nodes, operation and backup](docs/OPERATIONS.md)
- [Telegram](docs/TELEGRAM.md)
- [Performance](docs/V1.0.7-RESOURCES.md)
- [Troubleshooting](docs/TROUBLESHOOTING.md)
- [Changelog](CHANGELOG.md)

<a id="security"></a>

## 🔒 Security

- Your data stays on your server. IVM has no telemetry.
- Stored credentials are encrypted, and the service runs without root rights.
- IVM only reads from panels and routers. It never changes them.
- The standard monitors contact Google, Cloudflare, GitHub and public DNS services once a minute. You can pause or delete them.
- Every release is signed, and the installer rejects a package that fails verification.

Release key fingerprint (SHA-256 of the DER public key):

`324064988d516df6f0a25898e240cbccfab44d1b71367583e750361e81abc8da`

Please report vulnerabilities privately, as described in the [security policy](SECURITY.md).

<a id="community"></a>

## 🤝 Community and License

- [INM LABS](https://t.me/INMLABS): news and releases
- [INMAPP](https://t.me/inmapp): BGP, ASN and network tools in Telegram
- Help: [support](SUPPORT.md) and [contributing](CONTRIBUTING.md)
- Sponsorship: [@aqabolbol](https://t.me/aqabolbol)

IVM is free software under the [AGPL-3.0 license](LICENSE).

<p align="center"><a href="https://t.me/INMLABS"><img src="assets/readme/inmlabs.webp" width="220" alt="INM LABS"></a></p>
