# Continuation checkpoint

## GitHub state (verified 2026-12-18)
* `main` = Phase 1 only (`b27b01e`, PR #1).
* `phase-2/install-access` = Phases 2 + 3 + ACME (`b0d1030`): #2 merged into
  `phase-1/foundation`, #3 and #4 merged into `phase-2/install-access`.
* **PR #5 (open): `phase-2/install-access` -> `main`** brings all of that into
  `main`. Owner merge pending. Nothing else is in a PR.
* `phase-7/web-panel` (this branch, based on `b0d1030`): adds the supplied
  web-panel design as an unserved reference under `design/web-panel/`
  (from IVM-Web-Panel.zip; design-preview/ deliberately NOT imported).

## Authoritative inputs
* IVM-Continue.txt section [01] (same product spec as IVM-From-Zero.txt plus
  the execution rules) and `design/web-panel/START-HERE.txt`.
* Web UI is now English-only, LTR, Manrope, charcoal + amber #FFBF24, globe.
  CLI, operator docs and Telegram keep English/Persian.

## Next task: integrate the web panel (D, START-HERE)
1. Serve `design/web-panel/web/*` from the Rust app as the authenticated
   dashboard at `/` (MIME: html, css, js, font/woff, text/plain for
   probe.txt). Keep CSP (assets are CSP-clean: no inline styles, local fonts),
   `__Host-` cookie, CSRF, Origin/Host checks, rate limits.
2. Sign-in: keep the existing six-digit animated login, English-only, restyled
   to the new palette, at `/login` (or as the unauthenticated state of `/`).
   Bind `ivm-session-expired` (live.js) to it. Add logout to the header menu
   (POST /api/v1/auth/logout with CSRF from /api/v1/session).
3. Remove from production app.js: the `preview` flag paths, "Sample incident"
   scenario card and sample-data wording. Never ship design-preview/preview.js.
4. Backend contract for live.js: `GET /api/v1/overview?range=60|300|3600`
   (current route returns `{status: …}`; move that to `/api/v1/status` and
   update tests). Field evidence available today:
   * REAL: at (newest sample), interval, range, host (observer label), uptime,
     disk (root fs used %), cpu/ram arrays (samples, oldest first, null gaps),
     history rx/tx Mbps (sum of physical interfaces only), capacity (analysis),
     events (down/recover transitions from check_results), ping/loss (from an
     ICMP target if configured, else nulls), status (freshness + capacity).
   * NOT YET AVAILABLE -> null/[]/unknown: online (panels, Phase 4), panels
     (Phase 4), feeds (Phase 5), telegram (Phase 6), alerts (Phase 6).
5. Preserve existing management functionality inside the new design's views:
   target add/enable/disable/remove with explicit approval, availability and
   coverage, diagnosis, capacity, TLS/session/recovery info in Settings.
6. Bot sheet: the nine commands must answer from the same snapshot and say
   scope and age; never present it as a Telegram delivery.
7. Tests: keep all existing tests (update browser suites to the new markup),
   add: fresh install, partial data, online -> stale -> recovered, known zero
   vs missing, session expiry, out-of-order responses, ranges, all bot
   commands, English-only text/aria, widths 320/390/430/1024/1440 without
   overflow. Screenshots from the real Rust build.

## Then
Phase 4 (13 panels), Phase 5 (9 protocol families), Phase 6 (incidents and
Telegram), Phase 7 completion, Phase 8 release work. Open blockers: live ACME
(Pebble run needs owner approval, or a public host for LE staging), external
HTTPS test, authorized 3X-UI panel, owned subscription endpoints, test bot.

## Exact next command
`git fetch origin && git checkout phase-7/web-panel && cargo test --locked --features test-hooks`
Expected: 99 unit + 22 integration tests pass (no code changed yet).
