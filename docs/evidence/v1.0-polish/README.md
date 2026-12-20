# v1.0 product polish — visual evidence

Everything here was captured in Chromium (Playwright) against a local debug build,
using **synthetic data only**: lab TLS certificate, the documentation address ranges
(192.0.2.0/24, 198.51.100.0/24), invented node and feed names and a throw-away access
code. No real panel, server, Telegram bot or subscription was contacted.

## Videos (`video/`)

| File | What it shows | Source of the data |
|---|---|---|
| 01-login-intro | Code entry, verified check, Overview entrance | local instance |
| 02-page-transitions | Directional page transitions, card → detail shared-element morph and reverse | local instance, synthetic feed |
| 03-panel-connect | Test & Connect stages → "Connection successful · 7 nodes discovered · Monitoring started" | **simulated** PasarGuard-compatible panel on loopback (tests/browser/fakepanel.mjs) |
| 04-telegram-pairing | Verify bot → pairing code → chat confirmed → "Telegram connected" | **simulated** Bot API on 127.0.0.1 (test-hooks build only; release builds cannot redirect the API) |
| 05-subscription-import | Paste import → counts per protocol → testing progress → result | synthetic feed in 198.51.100.0/24 (all tests fail by design: unroutable) |
| 06-network-monitor | Add TCP monitor → first check → "Monitor added · First response" | loopback TCP target |
| 07-live-chart | Live traffic chart, 1440 px | the container's own interfaces (idle, near zero) |
| 08-chart-inspection | Crosshair/touch inspection, ranges 6H–30D | seeded history |
| 09-theme-switching | Dark ↔ light | local instance |
| 10-inmapp-banner(-mobile) | Full 14 s INMAPP cycle, desktop and 390 px | local logo, no external requests |

## Screenshots (`screens/`)

Overview (mobile, desktop), subscriptions grid, configuration history, node monitoring,
network, Telegram setup, panel connection, settings — dark, plus light variants.

## Width / theme sweep

320, 375, 390, 393, 430, 768, 1024, 1440 px × dark/light × 9 pages = 144 renders:
no horizontal overflow, no page errors.

## Not covered here

WebKit/Safari (not installed in this environment), real phones, a live Telegram bot,
real VPN panels and a publicly trusted certificate. These remain owner verification items
(see RELEASE.md).
