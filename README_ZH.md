<p align="center">
  <a href="https://abolfazlmollazadeh.github.io/ivm/"><picture>
    <source media="(prefers-reduced-motion: reduce) and (max-width: 600px)" srcset="assets/readme/hero-mobile-still.webp">
    <source media="(prefers-reduced-motion: reduce)" srcset="assets/readme/hero-still.webp">
    <source media="(max-width: 600px)" srcset="assets/readme/hero-mobile.webp">
    <img src="assets/readme/hero.webp" width="800" alt="IVM，Intelligent VPN Monitor：桌面端与手机端仪表盘">
  </picture></a>
</p>

<p align="center"><a href="https://abolfazlmollazadeh.github.io/ivm/"><b>在线演示 →</b></a></p>

<p align="center">
  <a href="https://github.com/AbolfazlMollazadeh/ivm/releases/latest"><img src="https://img.shields.io/github/v/release/AbolfazlMollazadeh/ivm?style=flat&amp;logo=github&amp;logoColor=F5D98E&amp;label=release&amp;labelColor=24262C&amp;color=3A3D45" alt="Latest release"></a>
  <a href="https://github.com/AbolfazlMollazadeh/ivm/stargazers"><img src="https://img.shields.io/github/stars/AbolfazlMollazadeh/ivm?style=flat&amp;logo=github&amp;logoColor=F5D98E&amp;label=stars&amp;labelColor=24262C&amp;color=3A3D45" alt="GitHub stars"></a>
  <a href="https://github.com/AbolfazlMollazadeh/ivm/releases"><img src="https://img.shields.io/github/downloads/AbolfazlMollazadeh/ivm/total?style=flat&amp;logo=linux&amp;logoColor=F5D98E&amp;label=downloads&amp;labelColor=24262C&amp;color=3A3D45" alt="Release file downloads"></a>
  <a href="LICENSE"><img src="https://img.shields.io/github/license/AbolfazlMollazadeh/ivm?style=flat&amp;logo=gnu&amp;logoColor=F5D98E&amp;label=license&amp;labelColor=24262C&amp;color=3A3D45" alt="License"></a>
  <a href="https://github.com/AbolfazlMollazadeh/ivm/actions/workflows/ci.yml?query=branch%3Amain"><img src="https://img.shields.io/github/actions/workflow/status/AbolfazlMollazadeh/ivm/ci.yml?branch=main&amp;event=push&amp;style=flat&amp;logo=githubactions&amp;logoColor=F5D98E&amp;label=CI&amp;labelColor=24262C" alt="CI on main"></a>
</p>

<p align="center"><a href="README.md">English</a> · <a href="README_FA.md">فارسی</a> · <a href="README_RU.md">Русский</a> · <b>简体中文</b></p>

IVM 是一款轻量、可自行部署的开源监控工具，用于监控 Linux 服务器、网络质量、VPN 面板、分布式节点和订阅配置。

它能告诉您哪里变慢、哪里出现故障，以及问题从何处开始。所有组件都运行在您自己的服务器上，无需云端账号。

<a id="install"></a>

## 🚀 快速开始

通过 SSH 在用于部署仪表盘的服务器上运行：

```bash
bash <(curl -fsSL https://raw.githubusercontent.com/AbolfazlMollazadeh/ivm/main/install.sh)
```

出现 **Enable Web Panel?** 时输入 **Y**，然后打开显示的 **Panel URL**，使用 **Login Code** 登录。登录码只显示一次。

**系统要求：** Ubuntu 22.04 / 24.04 或 Debian 12 / 13，amd64 架构，需要 systemd 和 root 权限。

> **访问控制：** 快速设置允许来自任何地址的连接，并通过登录码保护。如需仅允许自己的地址访问，请运行 `sudo ivm`，进入 **Settings → Advanced Web Settings → IP Restrictions**。IVM 不会修改您的防火墙。
>
> 没有域名时，IVM 使用自己的 HTTPS 证书，因此浏览器会显示警告。

更新时运行以下命令。更新前会自动备份；如果新版本无法启动，会恢复到之前的版本。全部选项见[安装指南](docs/INSTALL.md)。

```bash
bash <(curl -fsSL https://raw.githubusercontent.com/AbolfazlMollazadeh/ivm/main/install.sh) --action update
```

<a id="features"></a>

## ✨ 功能

**服务器与节点**

- 每台服务器的 CPU、内存、磁盘、流量和运行时间，并保留历史记录。
- 一条命令即可将其他服务器添加为节点，从多个位置检测同一目标。
- 网关检测；已知链路速率时，还可监控带宽是否饱和。

**网络**

- 支持 Ping、TCP、UDP、DNS、HTTP 和 HTTPS 监控，记录延迟与丢包。
- 提前提示质量下降和中断风险，并与已确认的中断分开显示。
- MTU 探测、路由分析和路由变化记录。

**VPN 服务**

- 以只读方式查看 VPN 面板的用户、流量和节点状态。
- 通过每个配置发送真实请求，检测订阅是否可用。

**告警与仪表盘**

- Telegram 通知、每日摘要和只读机器人菜单。
- 适配手机和桌面的仪表盘，支持深色与浅色主题。

## 兼容性

- **面板：** 3X-UI、Alireza X-UI、Marzban、Marzneshin、PasarGuard、Rebecca、Remnawave、Hiddify Manager、S-UI、H-UI、VPN-UI，以及通用 REST 适配器。[详情与测试状态](docs/PANEL-COMPATIBILITY.md)
- **协议：** VLESS、VMess、Trojan、Shadowsocks、Hysteria2、TUIC v5、WireGuard、SOCKS5 和 HTTP(S) 代理。[支持的类型](docs/PROTOCOL-COMPATIBILITY.md)
- **路由器（实验性，Experimental）：** MikroTik RouterOS v6 和 v7，只读。目前仅使用模拟路由器测试，尚未在真实设备上验证。[设置方法](docs/MIKROTIK.md)

## 界面预览

[在线演示](https://abolfazlmollazadeh.github.io/ivm/)提供完整的 v1.0.7 仪表盘和示例数据，无需安装。更多图片见[截图库](docs/SCREENSHOTS.md)。

<p align="center"><img src="assets/readme/network-detail.webp" width="720" alt="单个监控项的延迟历史（示例数据）"></p>

## 性能

在我们的实验环境中（4 核 amd64，轻负载），IVM 在主服务器上占用约 13 MB 内存，在节点上占用约 12 MB。登录时会短暂升至约 31 MB。程序大小为 14.2 MB。实际结果会因环境而异。[测试方法、全部结果与限制](docs/V1.0.7-RESOURCES.md)

<a id="documentation"></a>

## 📖 文档

详细文档目前为英文。

- [安装与更新](docs/INSTALL.md)
- [配置](docs/CONFIGURATION.md)
- [网络监控](docs/MONITORING.md)
- [VPN 面板](docs/PANEL-COMPATIBILITY.md)
- [节点、运维与备份](docs/OPERATIONS.md)
- [Telegram](docs/TELEGRAM.md)
- [性能](docs/V1.0.7-RESOURCES.md)
- [故障排除](docs/TROUBLESHOOTING.md)
- [更新日志](CHANGELOG.md)

<a id="security"></a>

## 🔒 安全

- 数据保存在您自己的服务器上，IVM 不含遥测。
- 已保存的凭据经过加密，服务不以 root 权限运行。
- IVM 只读取面板和路由器的数据，不会做任何修改。
- 默认监控项每分钟访问一次 Google、Cloudflare、GitHub 和公共 DNS 服务，可随时暂停或删除。
- 每个版本都经过签名，安装程序会拒绝未通过验证的安装包。

发布密钥指纹（DER 公钥的 SHA-256）：

`324064988d516df6f0a25898e240cbccfab44d1b71367583e750361e81abc8da`

如发现安全漏洞，请按照[安全策略](SECURITY.md)私下报告。

<a id="community"></a>

## 🤝 社区与许可证

- [INM LABS](https://t.me/INMLABS)：新闻与版本发布
- [INMAPP](https://t.me/inmapp)：Telegram 中的 BGP、ASN 与网络工具
- 帮助与参与：[支持](SUPPORT.md)、[贡献指南](CONTRIBUTING.md)
- 赞助联系：[@aqabolbol](https://t.me/aqabolbol)

IVM 是自由软件，采用 [AGPL-3.0 许可证](LICENSE)。

<p align="center"><a href="https://t.me/INMLABS"><img src="assets/readme/inmlabs.webp" width="220" alt="INM LABS"></a></p>
