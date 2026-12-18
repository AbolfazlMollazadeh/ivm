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

## Next
0. PR #7 (ACME Pebble run) is open separately.
1. Pebble ACME run (owner authorized isolated local runs): Pebble v2.7.0 is
   built at /tmp/pebble-bin (source /tmp/pebble; rebuild with Go if the
   sandbox was reset). Record issuance, `ivm tls renew --force`, rollback and
   failure evidence in `docs/evidence/acme/`, update I05-acme.
2. Phase 4 (13 panels, fills `online`/`panels`), Phase 5 (9 protocol
   families, `feeds`), Phase 6 (incidents, outbox, Telegram, `telegram`/
   `alerts`), Phase 8 release work. Never merge or release without approval.

## Exact next command
`git fetch origin && git checkout phase-7/web-panel && cargo test --locked --features test-hooks && NODE_PATH=$(npm root -g) tests/browser/run.sh /tmp/ev`
Expected (phase-4/panels): 111 unit + 24 integration tests; browser 14/14, 16/16, 25/25.
