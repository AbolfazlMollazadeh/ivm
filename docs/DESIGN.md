# IVM design direction

Initial direction for owner review (spec A04, U01-U03). No UI exists yet; the
login and authenticated uptime view are Phase 2.

* **Identity:** plain "IVM" wordmark until the owner approves a logo. No old
  or rejected logos, no stock dashboards, no marketing copy.
* **Palette:** dark ink / navy-charcoal surfaces with restrained cool blue-teal
  highlights; a light theme and system preference. Status always carries text
  next to colour.
* **Type:** system font stack bundled locally (no remote fonts). Tabular
  numerals for metrics; PIN digits always left-to-right, including in RTL.
* **Languages:** full English (LTR) and Persian (RTL) in dashboard, setup, CLI,
  bot and guides. Persian and Arabic-Indic digits map to ASCII before PIN
  validation on client and server.
* **States:** loading, empty, stale, unavailable, unsupported, denied, error
  and retry are first-class views. Gaps stay gaps; disconnected panels never
  turn green.
* **Motion:** login motion per A04 (curved dot travel 200-320 ms, wrong-PIN
  scatter 650-850 ms), reduced-motion alternative, nothing decorative that
  carries information.
* **Six destinations only:** Overview, Server & Network, VPN Panels,
  Subscriptions, Alerts & Telegram, Settings.
