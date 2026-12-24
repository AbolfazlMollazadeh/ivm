<p align="center">
  <a href="https://abolfazlmollazadeh.github.io/ivm/"><picture>
    <source media="(prefers-reduced-motion: reduce) and (max-width: 600px)" srcset="assets/readme/hero-mobile-still.webp">
    <source media="(prefers-reduced-motion: reduce)" srcset="assets/readme/hero-still.webp">
    <source media="(max-width: 600px)" srcset="assets/readme/hero-mobile.webp">
    <img src="assets/readme/hero.webp" width="720" alt="IVM，Intelligent VPN Monitor：先展示桌面端仪表盘，再展示手机端">
  </picture></a>
</p>

<p align="center"><a href="https://abolfazlmollazadeh.github.io/ivm/"><b>▶ 在线演示</b></a><br><sub>模拟数据，无需安装</sub></p>

<p align="center">
  <a href="https://github.com/AbolfazlMollazadeh/ivm/releases/latest"><img src="https://img.shields.io/github/v/release/AbolfazlMollazadeh/ivm?style=flat&amp;logo=github&amp;logoColor=F5D98E&amp;label=release&amp;labelColor=24262C&amp;color=3A3D45" alt="Latest release"></a>
  <a href="https://github.com/AbolfazlMollazadeh/ivm/stargazers"><img src="https://img.shields.io/github/stars/AbolfazlMollazadeh/ivm?style=flat&amp;logo=github&amp;logoColor=F5D98E&amp;label=stars&amp;labelColor=24262C&amp;color=3A3D45" alt="GitHub stars"></a>
  <a href="https://github.com/AbolfazlMollazadeh/ivm/releases"><img src="https://img.shields.io/github/downloads/AbolfazlMollazadeh/ivm/total?style=flat&amp;logo=linux&amp;logoColor=F5D98E&amp;label=downloads&amp;labelColor=24262C&amp;color=3A3D45" alt="Release file downloads"></a>
  <a href="LICENSE"><img src="https://img.shields.io/github/license/AbolfazlMollazadeh/ivm?style=flat&amp;logo=gnu&amp;logoColor=F5D98E&amp;label=license&amp;labelColor=24262C&amp;color=3A3D45" alt="License"></a>
  <a href="https://github.com/AbolfazlMollazadeh/ivm/actions/workflows/ci.yml?query=branch%3Amain"><img src="https://img.shields.io/github/actions/workflow/status/AbolfazlMollazadeh/ivm/ci.yml?branch=main&amp;event=push&amp;style=flat&amp;logo=githubactions&amp;logoColor=F5D98E&amp;label=build&amp;labelColor=24262C" alt="Build status of main"></a>
</p>

<p align="center"><a href="README.md">English</a> · <a href="README_FA.md">فارسی</a> · <a href="README_RU.md">Русский</a> · <b>简体中文</b></p>

IVM 是一款轻量、可自行部署的开源监控工具，用于监控 Linux 服务器、网络、VPN 面板和订阅配置。

<a id="install"></a>

## 🚀 快速开始

### 安装

```bash
bash <(curl -fsSL https://raw.githubusercontent.com/AbolfazlMollazadeh/ivm/main/install.sh)
```

1. 在服务器上运行安装命令。
2. 出现 **Enable Web Panel?** 时输入 **Y**。
3. 打开 **Panel URL**，输入 **Login Code**。

### 更新

```bash
bash <(curl -fsSL https://raw.githubusercontent.com/AbolfazlMollazadeh/ivm/main/install.sh) --action update
```

### 打开管理菜单

```bash
sudo ivm
```

**支持的系统：** Ubuntu 22.04 / 24.04 和 Debian 12 / 13，amd64。

> **安全提示：** 面板接受来自任何地址的连接，并由登录码保护。您可以[按 IP 限制访问](docs/INSTALL.md#after-installing)。没有公共证书时，浏览器会显示警告。

<a id="features"></a>

## ✨ 功能

| 功能 | 说明 |
| :--- | :--- |
| 🖥️ **服务器监控** | CPU、内存、磁盘、流量和运行时间，含历史记录。 |
| 🌐 **网络监控** | ICMP、TCP、UDP、DNS、HTTP 和 HTTPS 检测。 |
| 📡 **分布式节点** | 从多个位置检测同一目标。 |
| 📉 **质量下降检测** | 发现异常的延迟、抖动和丢包。 |
| ⚠️ **中断风险检测** | 显示可能出现连接问题的早期迹象。 |
| 🛠️ **网络诊断** | MTU 探测、路由分析和路由变化检测。 |
| 🔌 **网关监控** | 发现默认网关的连接问题。 |
| 📊 **网络容量** | 已知链路速率时，显示带宽使用与饱和情况。 |
| 🛡️ **VPN 面板** | 以只读方式监控用户、流量和面板状态。 |
| 🔗 **订阅** | 用真实请求测试每个 VPN 配置。 |
| 📶 **MikroTik** | 实验性功能：只读监控 RouterOS v6 和 v7。 |
| 🔔 **智能告警** | 故障发生和恢复时通知您。 |
| ✈️ **Telegram 机器人** | 通知、每日摘要和当前状态。 |
| 🎨 **Web 仪表盘** | 桌面和手机上的实时图表，支持深色与浅色主题。 |
| 💾 **备份与恢复** | 备份、恢复和更新回滚。 |

## 🧩 兼容性

### VPN 面板

| 分组 | 面板 |
| :--- | :--- |
| **X-UI** | 3X-UI, Alireza X-UI |
| **Marzban 系列** | Marzban, Marzneshin, PasarGuard, Rebecca |
| **其他面板** | Remnawave, Hiddify Manager, S-UI, H-UI, VPN-UI |
| **自定义** | 通用 REST 适配器 |

### VPN 协议

| 类型 | 协议 |
| :--- | :--- |
| **加密代理** | VLESS, VMess, Trojan, Shadowsocks |
| **QUIC** | Hysteria2, TUIC v5 |
| **隧道** | WireGuard |
| **标准代理** | SOCKS5, HTTP(S) |

### MikroTik RouterOS（实验性）

支持 RouterOS v6 和 v7，只读。已使用模拟路由器测试，尚未在真实 RouterOS 设备上测试。

详情：[面板](docs/PANEL-COMPATIBILITY.md) · [协议](docs/PROTOCOL-COMPATIBILITY.md) · [MikroTik](docs/MIKROTIK.md)

## 📊 性能

| 指标 | v1.0.7 实测结果 |
| :--- | :--- |
| 主服务器内存 | **约 13 MB** |
| 节点内存 | **约 12 MB** |
| 程序大小 | **14.2 MB** |
| 高负载 CPU 占用 | **单核的 0.42–0.43%** |
| 高负载下丢失的结果 | **0** |

在 4 核 amd64 机器上的实验室测试。内存为轻负载下的数值；高负载指 106 个监控项，每 10 秒检测一次。实际结果可能不同。[完整报告](docs/V1.0.7-RESOURCES.md)

<a id="documentation"></a>

## 📖 文档

| 主题 | 指南 |
| :--- | :--- |
| **安装配置** | [安装与更新](docs/INSTALL.md) · [配置](docs/CONFIGURATION.md) |
| **监控** | [网络监控](docs/MONITORING.md) · [VPN 面板](docs/PANEL-COMPATIBILITY.md) · [节点](docs/OPERATIONS.md#server-nodes) · [Telegram](docs/TELEGRAM.md) |
| **运维** | [备份与恢复](docs/BACKUP-RESTORE.md) · [故障排除](docs/TROUBLESHOOTING.md) |
| **参考** | [性能](docs/V1.0.7-RESOURCES.md) · [截图](docs/SCREENSHOTS.md) · [更新日志](CHANGELOG.md) |

详细文档目前为英文。

<a id="security"></a>

## 🔒 安全

- 自行部署，不含遥测。
- 已保存的凭据经过加密。
- 只读取面板和路由器的数据，不做任何修改。
- 版本经过签名，安装程序会验证签名。
- 默认监控项每分钟访问一次 Google、Cloudflare、GitHub 和公共 DNS 服务，可随时暂停或删除。

发布密钥指纹（DER 公钥的 SHA-256）：

`324064988d516df6f0a25898e240cbccfab44d1b71367583e750361e81abc8da`

私下报告漏洞：[安全策略](SECURITY.md)。

## 🤝 社区与许可证

<p align="center">
  <a href="https://t.me/INMLABS"><b>INM LABS</b></a> · <a href="https://t.me/inmapp"><b>INMAPP</b></a> · <a href="SUPPORT.md">支持</a> · <a href="CONTRIBUTING.md">参与贡献</a> · <a href="https://t.me/aqabolbol">赞助</a> · <a href="LICENSE">AGPL-3.0 许可证</a>
</p>
