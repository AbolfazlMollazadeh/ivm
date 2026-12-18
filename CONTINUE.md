# Continuation checkpoint

## GitHub state (verified 2026-12-18)
* `main` = Phases 1-3 + ACME (PR #5 merged, `1d05801`). PRs #1-#5 merged.
* `phase-7/web-panel`: main merged in (`3612674`), then the dashboard
  integration (this commit). PR into `main` open; owner merge pending.

## Authoritative inputs
IVM-Continue.txt [01]-[12], `design/web-panel/START-HERE.txt`. Web UI is
English-only, LTR, Manrope, black + gold #FFBF24. CLI, docs and Telegram keep
English/Persian.

## Done in this branch
* `src/web/panel/` = production copy of the design (demo paths removed,
  `session.js` binds expiry + sign-out). `src/web/panel.rs` serves it and
  implements `/api/v1/overview` from real samples (see ACCEPTANCE D01-D06).
* Old console moved to `/login` + `/manage`, English-only, new palette;
  its status endpoint is now `/api/v1/status`.
* Tests: `tests/web.rs` contract test, `tests/browser/dashboard.mjs` (in
  `run.sh`), `login.mjs` and `server.mjs` updated.

## Phase 4 (branch `phase-4/panels`, stacked on `phase-7/web-panel`)
* `src/panels/`: constrained HTTPS client (allowlist, no redirects, size and
  time limits), 3X-UI (2.x session + v3 token) and Marzban adapters, sealed
  credentials, `panels`/`panel_reads` (migration 4), `PanelRunner` (one task
  per panel, back-off), catalog of 13.
* `/api/v1/panels` (list, test, create with approve, enable/disable, delete);
  overview `panels` and `online` now real. UI: `src/web/panel/panels.js`.
* Remaining for Phase 4: research and adapters for T01, T04-T06, T08-T12,
  the constrained generic adapter (T13), authorized live reads.

## Phase 5 (branch `phase-5/subscriptions`, based on #9)
* `src/subs/` (parse, fetch, store, `SubRunner`), `src/proxytest/` (stages
  2-5, `shoes` worker, own Hysteria2/TUIC clients), `src/settings.rs`,
  migration 5, `/api/v1/subscriptions…`, `/api/v1/settings/test-destination`,
  `/api/v1/settings/internal-ranges`, UI `src/web/panel/subs.js`.
* Engine for local runs: `cargo install shoes --version 0.3.2 --locked --root /tmp/engine/root`
  then `IVM_SHOES=/tmp/engine/root/bin/shoes`.
* Remaining Phase 5: WireGuard engine (boringtun + userspace TCP), Hysteria2
  obfs/pinning, packaging the engine.

## Phase 6 (branch `phase-6/incidents-telegram`, based on `phase-5/subscriptions`)
* `src/incidents/` (rules, lifecycle, outbox, milestones, messages EN/FA +
  humor), `src/telegram.rs` (client, sender, private bot, 9 commands),
  migration 6, `/api/v1/incidents…`, `/api/v1/telegram…`,
  `/api/v1/settings/alerts`, UI `src/web/panel/alerts.js` (Alerts page and
  Settings: Telegram, thresholds, sponsor).
* Remaining: daily digest, maintenance-window UI, high-RTT and DNS/TLS
  rules, real Telegram test (needs network access to api.telegram.org).

## Next
0. PR #9 must be merged first: PR #8 landed on `phase-7/web-panel`, not main.
1. Pebble ACME run (owner authorized isolated local runs): Pebble v2.7.0 is
   built at /tmp/pebble-bin (source /tmp/pebble; rebuild with Go if the
   sandbox was reset). Record issuance, `ivm tls renew --force`, rollback and
   failure evidence in `docs/evidence/acme/`, update I05-acme.
2. Phase 4 (13 panels, fills `online`/`panels`), Phase 5 (9 protocol
   families, `feeds`), Phase 6 (incidents, outbox, Telegram, `telegram`/
   `alerts`), Phase 8 release work. Never merge or release without approval.

## PR chain (verified 2026-12-18; never merge without owner approval)
* #9  `phase-4/panels-to-main` -> main: brings Phase 4 (#8 merged into
  `phase-7/web-panel` after #6 had landed, so it never reached main).
* #10 `phase-5/subscriptions` -> main (contains #9).
* #11 `phase-6/incidents-telegram` -> main (contains #9 and #10).
  Merging #11 alone brings Phases 4-6. New work branches from
  `phase-6/incidents-telegram` and targets `main` directly; never stack a
  PR on another feature branch again.

## Remaining work, in order
1. Phase 4: adapters T01, T04-T06, T08-T12 need upstream contract research
   (identity, version, auth, read endpoints) before code; T13 constrained
   generic adapter (declarative origin + read ops + typed field mapping,
   size/type limits, no scripts). Pattern: `src/panels/xui.rs`, catalog in
   `src/panels/mod.rs`, fake-server tests in `src/panels/tests.rs`.
2. Phase 5: WireGuard engine (boringtun + userspace TCP), Hysteria2 obfs and
   pinning, ship `shoes` in the package (`/usr/lib/ivm/shoes`).
3. Phase 6: daily digest, maintenance-window UI/API, high-RTT/DNS/TLS rules.
4. Phase 7: audit the six destinations for leftover design-only controls
   (probe card, bot sheet copy), Network page per-target detail, settings
   for monitoring intervals; keep English-only and the design.
5. Phase 8: regression, `cargo audit`/license review/SBOM, memory/CPU
   budget measurement, install/upgrade/rollback and backup/restore tests,
   Debian 12 + Ubuntu 22.04/24.04, amd64 + arm64 builds (cross or CI
   matrix), release candidate notes. No release or tag without approval.

## Exact next command
`git fetch origin && git checkout phase-6/incidents-telegram && cargo install shoes --version 0.3.2 --locked --root /tmp/engine/root && IVM_SHOES=/tmp/engine/root/bin/shoes cargo test --locked --features test-hooks && NODE_PATH=$(npm root -g) tests/browser/run.sh /tmp/ev`
Expected: 133 unit + 24 integration tests; browser 14/14, 16/16, 14/14, 25/25.
