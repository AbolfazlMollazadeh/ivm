<p align="center">
  <a href="https://abolfazlmollazadeh.github.io/ivm/"><picture>
    <source media="(max-width: 600px)" srcset="assets/readme/hero-mobile.webp">
    <img src="assets/readme/hero.webp" width="100%" alt="IVM — Intelligent VPN Monitor">
  </picture></a>
</p>

<p align="center"><a href="https://abolfazlmollazadeh.github.io/ivm/">在线演示</a></p>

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
    <img src="assets/readme/slogan.webp" width="100%" alt="不只是监控，更要弄清哪里出了问题。">
  </picture>
</p>

<h1 align="center">极致性能，<br>极简使用。</h1>

<p align="center">不只是监控，更要弄清哪里出了问题。</p>

<p align="center">自托管监控平台，覆盖 Linux 服务器、网络路径、VPN 面板与订阅配置。一个签名安装包，一个仪表盘，无需云端账号。</p>

<p align="center"><a href="README.md">English</a> · <a href="README_FA.md">فارسی</a> · <a href="README_RU.md">Русский</a> · <b>简体中文</b></p>

<p align="center"><a href="#install">安装</a> · <a href="#capabilities">功能</a> · <a href="#benchmarks">性能实测</a> · <a href="#documentation">文档</a></p>

<a id="install"></a>

## 快速安装

通过 SSH 在将要运行仪表盘的服务器上执行：

```bash
bash <(curl -fsSL https://raw.githubusercontent.com/AbolfazlMollazadeh/ivm/main/install.sh)
```

安装程序会下载最新稳定版安装包，校验签名与校验和，并以 systemd 服务启动 IVM。在 **Enable Web Panel?** 处输入 **Y**，打开显示的 **Panel URL**，用 **Login Code** 登录。

支持 amd64 架构的 Ubuntu 24.04（已测试）、22.04 或 Debian 12/13，需要 systemd 与 root 权限。[安装指南](docs/INSTALL.md)

> **重要：** 快速安装允许来自任意地址的连接，但必须登录。如需限制访问，请进入 `sudo ivm` → **Settings** → **Advanced Web Settings** → **IP Restrictions**。IVM 不会修改您的防火墙。

<a id="benchmarks"></a>

## 实测数据，而非承诺

在同一台 4 核 amd64 机器上同时实测，每种负载 60 秒，共两轮。

| | v1.0.6 | v1.0.7 |
| --- | --- | --- |
| 主服务器内存 | 18.6 MB | **12.6–12.7 MB** |
| 节点内存 | 17.6–17.7 MB | **11.8–11.9 MB** |
| 程序大小 | 21.3 MB | **14.2 MB** |
| CPU，106 个监控项，每 10 秒 | 0.17–0.18% | **0.42–0.43%** |
| 该负载下丢失的结果 | 87–90% | **无** |

v1.0.7 在高负载下占用更多 CPU，是因为它执行了每一次检测，而旧版本丢弃了其中大部分。CPU 为单核占比。90 分钟运行中内存稳定在 13.8 MB；未进行 72 小时测试。[方法与完整数据](docs/V1.0.7-RESOURCES.md)（英文）

<a id="capabilities"></a>

## IVM 监控什么

<p align="center"><img src="assets/readme/overview.webp" width="100%" alt="总览：未解决事件、流量与服务健康"></p>

<p align="center"><sub>所有截图均为真实仪表盘，数据为示例。</sub></p>

**服务器.** CPU、内存、磁盘、流量、运行时间与默认网关。仅在已知链路速率时才显示链路利用率。

**网络.** Ping、TCP、UDP、DNS、HTTP、HTTPS 检测，记录延迟、丢包与历史。每台服务器自带九个标准监控项。

**分布式节点.** 从多台服务器检测同一目标。每个节点只需一条命令即可配对，并由节点主动连接主服务器（Mother），不会有反向连接。

**VPN 面板.** 以只读方式访问面板，查看用户、流量与节点健康状况。

**订阅.** 通过每条配置发出真实的 HTTPS 请求，而不只是检查端口是否开放。

**告警与 Telegram.** 同一原因合并为一个事件，提供每日摘要与只读状态菜单。 [Telegram 指南](docs/TELEGRAM.md)

缺失的数据就是缺失。IVM 不会用连线掩盖空白，也不会把未测量的检测显示为正常。

<a id="early-warning"></a>

## 在故障发生之前

IVM 将每个监控项与其自身的常态值比较，并把早期征兆与已确认的中断严格区分。

| 状态 | 含义 |
| --- | --- |
| **Degraded** | 可用，但存在丢包，或延迟、抖动高于常态。 |
| **Outage risk** | 检测时好时坏。可能会中断，但目前尚未中断。 |
| **Failing** | 已确认：最近的检测均失败。事件中给出证据、可能原因与下一步建议。 |

各状态的判定方法见[网络监控](docs/MONITORING.md)（英文）。

<p align="center"><img src="assets/readme/network-detail.webp" width="100%" alt="单个监控项的延迟历史"></p>

- **MTU Discovery:** 找出无需分片即可到达目标的最大数据包。
- **Route Analysis:** 显示服务器与目标之间的各跳路由器，以及丢包和响应时间。
- **Route Changes:** 每 30 分钟检查一次路由，并保留简短的变更历史。

<a id="compatibility"></a>

## 面板、订阅与路由器

**面板：** 3X-UI、Alireza X-UI、Marzban、Rebecca、PasarGuard、Marzneshin、Remnawave、Hiddify Manager、S-UI、H-UI、VPN-UI，以及通用 REST 适配器。目前仅在受控服务器上测试，详见[兼容性矩阵](docs/PANEL-COMPATIBILITY.md)。

<p align="center"><img src="assets/readme/panels.webp" width="100%" alt="已连接的 VPN 面板"></p>

**订阅：** VLESS、VMess、Trojan、Shadowsocks、Hysteria2、TUIC v5、WireGuard、SOCKS5 与 HTTP/HTTPS 代理，均从您的服务器发起测试。[协议矩阵](docs/PROTOCOL-COMPATIBILITY.md)

**MikroTik RouterOS v6 与 v7（实验性）：** 通过加密 API 只读获取资源、接口、流量与 VPN 会话。目前仅用模拟路由器测试，尚未在真实设备上验证。[配置方法](docs/MIKROTIK.md)

<a id="operations"></a>

## 更新与故障排查

更新前会先创建并校验备份，保留设置与历史；若新版本无法启动，将自动恢复到之前的版本。

```bash
bash <(curl -fsSL https://raw.githubusercontent.com/AbolfazlMollazadeh/ivm/main/install.sh) --action update
```

<details>
<summary><b>快速解决</b></summary>

| 现象 | 处理方法 |
| --- | --- |
| 仪表盘无法打开 | 使用 `sudo ivm web url` 给出的完整地址，再检查防火墙与 IP 限制 |
| 忘记登录码 | `sudo ivm auth reset` |
| 证书或 HTTPS 问题 | `sudo ivm tls check` |
| 节点持续离线 | 在该节点上执行 `sudo ivm node status` |
| 其他问题 | `sudo ivm diagnose` |

</details>

[故障排查](docs/TROUBLESHOOTING.md) · [运维](docs/OPERATIONS.md) · [备份与恢复](docs/BACKUP-RESTORE.md)

<a id="security"></a>

## 安全与隐私

- 数据保存在您自己服务器的数据库中。IVM 不含任何遥测。
- 存储的凭据经过加密，服务以非特权用户运行。
- 对面板与路由器只读取，绝不修改。
- 发行版均经签名，安装程序拒绝未通过校验的安装包。 发布密钥指纹（DER 公钥的 SHA-256）：<br><code>324064988d516df6f0a25898e240cbccfab44d1b71367583e750361e81abc8da</code>
- 标准监控项每分钟访问一次 Google、Cloudflare、GitHub 与公共 DNS 服务，可随时暂停或删除。

私下报告漏洞：[安全策略](SECURITY.md)。

<a id="documentation"></a>

## 文档

详细文档提供英语与波斯语版本：[安装](docs/INSTALL.md) · [配置](docs/CONFIGURATION.md) · [网络监控](docs/MONITORING.md) · [架构](docs/ARCHITECTURE.md) · [Linux 兼容性](docs/COMPATIBILITY.md) · [更新日志](CHANGELOG.md) · [路线图](ROADMAP.md) · [参与贡献](CONTRIBUTING.md) · [支持](SUPPORT.md)

<p align="center">
  <a href="https://t.me/INMLABS"><picture>
    <source media="(prefers-reduced-motion: reduce)" srcset="assets/readme/inmlabs-still.webp">
    <img src="assets/readme/inmlabs.webp" width="100%" alt="INM LABS × IVM">
  </picture></a>
</p>

**[INM LABS](https://t.me/INMLABS)** 是 IVM 的大本营：新版本与公告均在其 Telegram 频道发布。

**[INMAPP](https://t.me/inmapp)** 将 BGP 路由、ASN 情报与网络监控带到 Telegram。

赞助联系：[@aqabolbol](https://t.me/aqabolbol)

<a id="license"></a>

## 许可证

[仅 GNU Affero 通用公共许可证 v3.0](LICENSE)。安装包内附第三方软件声明。
