# Changelog

All notable changes to IVM (Intelligent VPN Monitor). Versions follow
[Semantic Versioning](https://semver.org/).

## [1.0.7] - Unreleased

A calmer dashboard, and an explanation for each problem: what broke, the most likely cause, how certain that is, the evidence, and what to do.

### Added
- **Diagnose**: one button on monitors, server nodes and VPN configurations. It finds the first layer that fails, measures only what can explain it, and reports cause, confidence, evidence and next steps. It changes nothing.
- Incidents carry the same report. Failures with a shared cause become one incident instead of many messages.
- Incidents for a server node that goes offline, with what it reported before, and for its CPU, memory, disk and I/O.
- Charts on every page for 1 hour to 30 days: response time, jitter, loss, availability, configuration health, panel traffic, and CPU, memory, disk and network of every server. Gaps, partial data and unsupported values are shown as such.
- **Network** has three tabs: Monitors, Diagnostics and History. Diagnostics has eight tools that run alone, from the Mother or a node: ping and loss, MTU, DNS, route, TCP port, TLS, QUIC, and IPv4 against IPv6. History keeps past incidents, availability and test results.
- TLS and QUIC monitors.
- A monitor learns its usual latency and jitter and reports a lasting deviation. Loss is judged over enough packets.
- Background evidence: processor time taken by the host, processes killed for lack of memory, inodes, connection table, link use, disk waits, wrong clocks and restarts. It appears only when it explains a problem.

### Fixed
- Heavy packet loss was shown as healthy, and the loss rule could not open at the default interval.
- Ping lost its packet counts when it reached its deadline.
- A valid HTTP answer on a kept-open connection was reported as a timeout, and an answer that is not HTTP counted as success.
- A DNS answer for another name was accepted, and a shortened one was reported as no answer.
- Incidents did not name the server that measured, and stayed open after a monitor was deleted or paused.
- The block on cloud metadata addresses could be passed by writing them inside an IPv6 address.
- A monitor created right after another was deleted could receive the last
  results and the schedule of the deleted one. Numbers of monitors, diagnoses
  and nodes are no longer used twice.
- An outage that began inside a ping check could open a packet loss incident as well.
- Monitors of a node with a short interval looked outdated between two reports.
- A server node skipped checks while it waited for a Mother that did not answer.
- A server node could take five minutes to report again after a longer connection loss; now at most one.
- Certificates of the built-in CA lacked the authority key identifier, so strict clients (Python 3.13, for example) refused them. New and renewed certificates have it; the CA and its pins stay.
- The Server page could show the packet loss, latency or trouble of a node as those of the Mother.
- The Alerts page could say that nothing is open for some seconds after an incident opened.
- All checks of a node started at the same moment.
- With many monitors, checks that were due together lost their turn instead of waiting: with 106 monitors every ten seconds, 1.0.6 stored fewer than one result in five, and a failing monitor could miss its alert.
- Loss, delay and jitter of one monitor opened up to three incidents; now one.
- The installer left a copy of itself in `/tmp` when it restarted with sudo.
- The Overview kept saying "Everything works" for some seconds after the connection to IVM was lost.
- After a dialog was closed, buttons on the next page could ignore clicks in Chromium-based browsers.

### Changed
- The dashboard is redesigned: charts first on the Overview, one compact list per page, problems first, technical details on request. A page loads only the files it needs.
- It speaks plain English. Every problem says what happened, why it matters, the most likely cause, how sure IVM is and what to do; evidence, commands and technical values open on request. A "?" explains words such as jitter or packet loss.
- Network lists monitors by the server that runs them, closed at first, and remembers which ones are open.
- A new installation shows the first steps, and Telegram is set up step by step. The address of a new server node is optional.
- Settings separates everyday choices from advanced ones and says what a change means. Restoring the alert limits, removing a planned pause and cancelling a node request ask first.
- Titles of incidents are plainer, for example "Slower than usual"; the rules behind them are the same.
- The program is a third smaller and uses less memory; see [MONITORING.md](docs/MONITORING.md#resources).
- Unchanged capacities and idle disks are stored once a minute instead of every ten seconds. Every measurement still counts for alerts.
- The command line and installer are in English only.

### Removed
- The sponsor card and INMAPP banner on the Overview (both links are now in Settings, About IVM), the preview of Telegram messages, decorative animations, flags and bundled fonts, rarely used filters and custom date ranges. Reasons and the full list: [V1.0.7-SIMPLIFICATION.md](docs/V1.0.7-SIMPLIFICATION.md). Stored data is not deleted.

### Upgrade note
- The database changes to schema 14 at the first start. Going back to 1.0.6 needs the backup that the installer takes before the update.
- Update the Mother first. Older nodes keep working and gain the new functions when they are updated.

## [1.0.6] - 2026-12-22

Hotfix for panel access, certificates and server node pairing. The dashboard design and the database are unchanged.

### Fixed
- Pairing a server node failed with `cert_untrusted` after the Mother had received its Let's Encrypt certificate: until its next restart it still put the fingerprint of its previous certificate into the command. The command now always matches the certificate being served.
- Nodes can also pair with a Mother that uses an imported private or self-signed certificate.
- A certificate that is "not valid yet" (a wrong clock) was reported as `cert_untrusted`. Pairing errors now name the cause and the repair.
- The server's own certificate expired after 90 days without renewal, and every new one replaced its CA, which disconnected paired nodes. It is now renewed automatically from the same CA.
- With an expired certificate the panel did not start again. It now starts, browsers warn, and server nodes still refuse it.
- A panel port below 1024 was accepted but could not be opened by the service, and on port 443 every browser was refused.
- Several setup changes within five minutes could reach the service's restart limit and leave the panel down.
- `sudo ivm web enable --host` failed when a certificate for another address was installed.
- The installer lost its options when it started itself again with sudo.
- The installer reported HTTPS as enabled even when its own check had failed.

### Added
- `sudo ivm tls check` finds out why HTTPS or a certificate request fails: DNS records, port 80, firewall, expiry, trust and renewal. A failed request prints the same findings and the CA's own reason.
- `sudo ivm web http on|off|status`: temporary access without HTTPS, for one hour by default, through an SSH tunnel. Public HTTP needs `--public` and a confirmation. It is never switched on by itself, and server nodes cannot use it.
- `http://` on the panel port redirects to the HTTPS address.
- Installer option `--host` for the panel's IP address or domain.

### Upgrade note
- Nodes paired before the Mother switched to another certificate need a new command once: Nodes > the node > Reconnect.

## [1.0.5] - 2026-12-22

Telegram bot only. The dashboard, database and installer are unchanged.

### Changed
- `/subs` and the Subscriptions button show one configuration at a time, with its status, last check, last success and 24-hour results, and buttons to the others.
- Latency is labelled "Request latency (last OK)". Percentages round down, and unknown results never count as passed.
- Two or more alerts delayed by an outage arrive as one message, grouped by type and recovery.

### Fixed
- An unanswered send of grouped alerts could deliver some of them twice.
- Configuration names that look like a link, credentials or a key are no longer shown in the bot.

## [1.0.4] - 2026-12-22

### Added
- Optional proxy for Telegram traffic (SOCKS5h, SOCKS5, HTTP, HTTPS) in the dashboard and in `sudo ivm`. While it is on, IVM never falls back to a direct connection.
- Edit monitors in place, with search, filters, an action menu and manual tests on the Network page.
- Nodes page with separate sections for the Mother server, server nodes and VPN panel nodes. Pair a node with one copied command, follow each step, replace or withdraw a waiting command, rename and reconnect.
- `ivm node status`, `ivm node logs` and `ivm node repair`.
- Theme setting: system, light or dark. New installations follow the system; an existing choice is kept.

### Changed
- New sign-in page, theme transition, dialogs and Connect Panel flow. Reduced motion is respected.
- Charts: axis labels, plain endpoints, no halos or dashed markers, and trends that start at the first reading.
- READMEs rewritten in English and Persian with current screenshots.

### Fixed
- A node paired as root could not read its own pairing file and never sent a heartbeat. The files now belong to the service account, and older installations are repaired at start.
- Node and configuration charts stayed empty until the next refresh.
- Alerts, Telegram Bot and Settings were incomplete when opened directly or reloaded.
- The header showed Offline before the first answer had arrived.
- Remaining yellow outlines and glows. The neutral keyboard focus stays.

## [1.0.3] - 2026-12-21

- Show node heartbeat timing and recorded sample gaps. Distinguish missing monitor results from successful checks.
- Use neutral focus indicators and keep connection animations inside their diagrams.
- Remnawave now requires an API token. Replace any saved password connection with a token.

## [1.0.2] - 2026-12-21

- Remove redundant focus outlines on panel dialog titles and form controls while preserving visible keyboard focus.

## [1.0.1] - 2026-12-21

- Pair a server node with one command and track the first heartbeat. The optional expected IP highlights mismatches.
- Sign in to Remnawave with a username and password or an API token.
- Improve mobile login and theme transitions, charts, network controls and panel URL hints.

## [1.0.0]

Version 1.0.0 is the first stable release. 1.0.0-rc.3 was never published;
its changes below ship as part of 1.0.0.

### Fixed (v1 panel fixes)
- Overview resumes after the tab or phone sleeps: one coalesced refresh on
  pageshow, visibility and network return, backoff reset, session re-check
  after five minutes hidden. Each source renders as soon as it answers; the
  last good values stay visible with a "showing data from" note.
- Panel connection: the URL path is kept, a known UI suffix is only offered
  for removal and an ambiguous path is confirmed before credentials are sent;
  a new "Web base path" field; auth modes come from the backend catalog and
  switching panel type clears incompatible secrets; failures report the stage
  and reason. Up to four permitted addresses are tried with the same TLS name.
- Persistence: a panel, its sealed secret and first sample are stored in one
  transaction; a reading that cannot be saved counts as a failure and is
  shown as a persistence error instead of being scheduled as a success.
- Correct data: online node counts come from node states; stable node ids
  without numeric ids; optional sub-reads mark a snapshot partial instead of
  failing it; traffic rates are computed per pair of readings with counter
  resets and gaps respected, then thinned by bucket peak; paused panels are
  excluded from totals; "N of M connected" coverage.
- Session and status codes: expired sessions (401) re-login, 403/404 are
  reported as forbidden or unsupported across 3x-ui, Hiddify, S-UI and
  Remnawave adapters.

### Added (v1 design)
- Overview source picker (Mother server or panel totals), traffic "new data"
  line, per-panel "Sync now" (rate limited, `POST /api/v1/panels/{id}/sync`)
  and "Show on Overview"; panel History tab with sync and session events.
- Node location: embedded offline GeoIP country table (ip-location-db,
  PDDL-1.0) for literal public IPs only (host names are never resolved), panel
  country when reported, and a manual override
  (`PUT /api/v1/panels/{id}/nodes/{node}/location`). The source is shown.
- Network: UDP DNS mode that only accepts a parsed answer to our own query,
  Google/Cloudflare resolver presets, "Check from" selector (Mother server;
  agents are not available yet), duplicate checks rejected with 409.
- Sign-in: GitHub link, entrance and leave motion (disabled with reduced
  motion).

### Earlier 1.0 work

### Changed (approved IVM-UI design, v1.0.0-rc.3)
- The dashboard is rebuilt on the owner-approved IVM-UI design: palette,
  typography, cards, desktop sidebar, mobile header menu, light/dark themes,
  two-column subscription tiles (also on iPhone widths), INMAPP banner on the
  Overview only, and the approved sign-in page ("Welcome back", one masked
  access-code field). All demo logic, labels and artificial delays from the
  prototype are excluded; every value comes from the IVM API.
- Detail pages for monitors (`#network/<id>`) and server resources
  (`#server/<cpu|memory|disk|swap>`) with 6H/12H/24H/7D/30D ranges; gaps stay
  gaps and failing buckets are marked, never smoothed away.

### Added
- `GET /api/v1/targets/{id}/history` and `GET /api/v1/server/history` (stored
  results only; empty buckets are omitted).
- `POST /api/v1/auth/code` (change the access code; current code required,
  CSRF, rate limited, signs out every session) and `POST /api/v1/backup`
  (local backup, once per minute) with "Access code changed" and "Backup
  completed" confirmations shown only after the server confirms.

### Fixed
- Connect Panel form had zero width on phones (legacy grid span).
- Subscription filters could be swapped by a live refresh while in use.
- Chart overlay error when the pointer left a chart without an overlay.


### Added (v1.0 product polish)
- Shared motion system: directional page transitions, card → detail
  shared-element morph (reversed on Back), press feedback, bottom sheets on
  phones, safe-area padding; everything respects reduced motion and pauses
  in hidden tabs.
- Connection animations driven by real results: panel Test & Connect
  (connecting, authenticating, reading statistics, discovering nodes),
  Telegram pairing ("Test message delivered" only after Telegram returns a
  message id), subscription import with real counts per protocol, and
  network monitors with an immediate first check (`POST
  /api/v1/targets/{id}/first`, once per monitor).
- Main traffic chart with 6H/12H/24H/7D/30D ranges from stored history
  (`GET /api/v1/traffic`), gaps kept as gaps, incident markers, crosshair
  and touch inspection with exact times.
- Overview: compact server strip replaces the globe and hero; "View all N
  incidents" expands the list; recovered incidents move to recent history.
- INMAPP sponsor banner (local logo, no trackers or external scripts,
  pauses offscreen and in hidden tabs, accessible pause control). Settings
  › Advanced › Sponsorship: on for fresh installs, an earlier saved
  opt-out is respected, an operator's own sponsor card replaces it.
- Live updates patch the page in place (forms, open details and inspected
  charts are kept); reconnecting/offline/stale states are shown.

### Fixed
- Overview could report "All systems healthy" while configuration results
  were waiting, inconclusive, unsupported, unknown or stale, while open
  incidents existed, or when one of its API calls failed. Regression
  suite: `tests/browser/overview.mjs`.
- Re-importing configurations already monitored by another feed reported
  "0 configurations imported" as success; it now says they are already
  monitored.
- Installer CI job: shellcheck findings in `install.sh`, packaging and the
  installer test.

## [1.0.0-rc.3] - not yet released

### Added
- Node monitoring: per-node history (30 days), a node page with 6H–30D
  ranges, previous/next and date navigation, touch and keyboard inspection,
  incident list with evidence and next action, and traffic-drop detection
  against a time-of-day baseline with separate recovery. Missing data is
  shown as missing, never as zero; panel outages never become node alerts.
- Overview leads with the most important active problem and links to the
  node and time range; recent recoveries stay listed.
- Subscriptions: two-column status board (latency, average, trend, 24 h
  availability strip), configuration and feed history pages, import →
  test → result states; a shared test-destination failure is inconclusive
  instead of marking every configuration offline.
- Telegram Bot page with server-side token check, expiring pairing code,
  owner confirmation, test message and a preview of the real bot screens.
- UDP monitors validated by a nonce echo; protocol examples in forms.
- Login intro animation (once, non-blocking, reduced-motion aware).

### Changed
- Settings are grouped rows; sponsorship moved to Advanced. CPU/RAM appear only on Server; raw values behind
  Details. Times follow the chosen time zone.
- Migrations run with foreign keys off and a foreign-key check per step.

- VPN Panels page: a summary, a card per panel and a detail page with tabs
  (overview, nodes, traffic, users, history, settings) over 1 h to 30 d.
  Panel-host figures are labelled separately from this server's, and traffic rates skip
  counter resets.
- Automatic node discovery for PasarGuard (`api/nodes/simple`, plus
  `api/nodes/realtime_stats` when permitted) and Marzban. Each node has a
  state, availability, downtime and change history. Node keys and
  certificates are never requested, and node addresses are never probed.
- Node alerts: a node goes down, recovers, or several nodes are down at once. No
  node alerts are raised while the panel itself is unreachable.
- Connect Panel screen: pasted dashboard addresses such as
  `https://example.com/dashboard/#/admins` are corrected to the API root
  and the correction is shown before credentials are sent. HTTP 404/405
  at sign-in explains the likely wrong address.
- Subscriptions: an automatic built-in test destination
  (`https://www.gstatic.com/generate_204`, strict TLS) with presets, custom
  URL and restore default; original configuration names and country
  flags; filters, sorting, Test All (three at a time) and per-configuration
  details.
- Network page with ICMP, TCP, DNS, HTTP and HTTPS monitors (+ Add Monitor,
  advanced options collapsed, Run Test for an immediate check of existing
  monitors, rate limited per monitor); Server page with absolute values next to
  percentages.
- Telegram: readable English and Persian messages with recovery messages,
  a time zone (Asia/Tehran by default for Persian) and technical details
  collapsed; an inline menu (`/menu`, `/panels`, `/nodes`, `/today`) that
  edits the same message and accepts buttons only from the owner's chat.

### Changed
- One dashboard navigation: Overview, Server, Network, VPN Panels,
  Subscriptions, Alerts, Telegram Bot, Settings. The legacy management
  page is gone (`/manage` redirects to Network). Mobile-first layout.
- Terminal: main menu 1 Web Panel, 2 Service, 3 Telegram Bot, 4 Backup &
  Restore, 5 Update, 6 Settings, 7 Uninstall; one-line header. The Web Panel menu has
  Install, Remove, Change Port, Change Panel Path and Change Access Code.
  Certificate, IP restrictions and bind address moved to Settings ›
  Advanced Web Settings; the sampling interval is Settings › Server
  Refresh Interval.
- Install Web Panel wizard: IP or domain, then address, port, path and
  access code with defaults, a summary confirmed before changes, and an
  optional Let's Encrypt certificate (IP certificates use the short-lived
  profile). Declining or failing keeps the local certificate and says so.
- Generated login codes have ten digits. Existing codes and passwords
  keep working.
- Remove Web Panel only turns the dashboard off, after confirmation.

### Fixed
- Pages opened directly by address (or reloaded) were blank.
- Desktop dashboard had no sign-out button after the menu change.
- Disk figures on the Server page now use the root file system, matching
  the overview.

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
