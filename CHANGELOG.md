# Changelog

All notable changes to IVM (Intelligent VPN Monitor). Versions follow
[Semantic Versioning](https://semver.org/).

## [Unreleased]

## [1.0.0-rc.2] - 2026-12-19

### Changed
- Redesigned terminal UI (`sudo ivm`): IVM logo, compact status, short
  menus, mobile-width layouts, language asked once and saved.
- One-step web panel setup (`ivm web enable`, offered by the installer):
  detected public IP, secret panel path, 8-digit login code, HTTPS,
  public access. New Web Panel menu; custom passwords.
- Dashboard served only under its panel path; root returns 404.
- Release checksums also cover the shoes SBOM and license file.

### Fixed
- Local HTTPS check failing with source restrictions; pre-upgrade backup
  name collision.


### Added
- One-line bootstrap installer (`install.sh`): signed-release discovery,
  pinned-key verification, safe extraction, update/reinstall/repair/
  rollback/uninstall, offline mode, English/Persian, setup wizard offer.
- `ivm setup` first-run wizard; `sudo ivm` status header and grouped
  submenus; Telegram setup from the terminal.
- Release packages bundle the `shoes` protocol test engine with its
  license, notices and SBOM; binaries target glibc 2.31.
- Complete Persian README, banners, screenshots, community files,
  installer acceptance tests, public launch audit.

### Fixed
- Packages did not install the protocol test engine, so VLESS, VMess,
  Trojan, Shadowsocks, SOCKS5 and HTTP tests reported "engine not
  installed" on fresh installations.
- A failed start after an upgrade now switches back to the previous
  release automatically.

## [1.0.0-rc.1] - unreleased (release candidate)

First feature-complete candidate for v1.0.0. Not a stable release: the
stable gates that need live systems or CI are listed in `RELEASE.md`.

### Engine and storage
- Rust (MSRV 1.89), Tokio, fair bounded scheduler with per-job deadlines,
  panic containment, monotonic timing and clock-jump detection.
- SQLite (WAL, STRICT tables, migrations 1-7), XChaCha20-Poly1305 sealed
  secrets, Argon2id PIN hashing, redaction of credentials in logs.

### Installation and management
- Signed package installer (Ed25519 over SHA256SUMS), dedicated service
  account, systemd unit, GLIBC and architecture checks, verified
  pre-upgrade backup, `ivm release rollback`, uninstall with optional purge.
- Bilingual (English/Persian) `sudo ivm` menu: web panel, PIN reset, TLS,
  service control and boot start, diagnostics, update/rollback,
  backup/restore, health and version, monitoring interval, uninstall.
- `ivm backup create|verify|restore` with per-entry SHA-256, owner and
  mode preservation and refusal while the service runs.

### Monitoring
- Host CPU (per core, iowait, steal, PSI), memory, swap, disks and inodes,
  interfaces with counter-reset handling, uptime, kernel and OS.
- ICMP, TCP, DNS (bounded in-house codec), HTTP(S) checks with
  latency, loss, jitter, availability and coverage; missing data is never
  shown as zero or as an outage.
- History with raw samples (7 d), 5-minute (30 d) and hourly (365 d)
  rollups, capacity recommendations and confidence classification.

### VPN panels (read-only)
- Adapters for all 13 catalog targets: 3X-UI (2.x session, v3 token),
  MHSanaei (alias), X-UI 0.3.x, Alireza X-UI, Marzban, Rebecca, PasarGuard,
  Marzneshin, Remnawave, Hiddify Manager, S-UI, H-UI and a reviewed generic
  REST mapping. Per-adapter operation allowlists, no redirects, size and
  time limits, owner approval for internal addresses.

### Subscriptions and protocol tests
- Feeds as URL or pasted text: share links (plain or base64), sing-box and
  Xray JSON, Clash/Mihomo YAML (aliases refused) and WireGuard files.
- End-to-end tests per configuration with a per-test nonce: VLESS, VMess,
  Trojan, Shadowsocks (incl. 2022), SOCKS5 and HTTP(S) via the pinned
  `shoes` engine; Hysteria2 and TUIC v5 via IVM's QUIC clients; WireGuard
  via boringtun with a userspace TCP/IP stack (no TUN, no root).

### Incidents and notifications
- Rules with hysteresis, thresholds from the dashboard, acknowledgement,
  silence, maintenance windows, durable outbox with uncertain-delivery
  handling, healthy milestones and a daily summary.
- Private read-only Telegram bot in English or Persian with optional
  Persian Humor Mode.

### Dashboard
- Black-and-gold HTTPS dashboard with the six-digit animated PIN login,
  live data with stale and offline indicators, panels, subscriptions,
  alerts, settings (Telegram, thresholds, sponsor, system) and a strict CSP.

### Security
- Dependency review with cargo-deny: no open advisories except
  RUSTSEC-2026-0620 (curve25519-dalek AVX-512 backend), which is not
  compiled into IVM (see `docs/SECURITY-REVIEW.md`, finding 8).
