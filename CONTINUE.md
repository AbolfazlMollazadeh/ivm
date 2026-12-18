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

## Next
1. Pebble ACME run (owner authorized isolated local runs): Pebble v2.7.0 is
   built at /tmp/pebble-bin (source /tmp/pebble; rebuild with Go if the
   sandbox was reset). Record issuance, `ivm tls renew --force`, rollback and
   failure evidence in `docs/evidence/acme/`, update I05-acme.
2. Phase 4 (13 panels, fills `online`/`panels`), Phase 5 (9 protocol
   families, `feeds`), Phase 6 (incidents, outbox, Telegram, `telegram`/
   `alerts`), Phase 8 release work. Never merge or release without approval.

## Exact next command
`git fetch origin && git checkout phase-7/web-panel && cargo test --locked --features test-hooks && NODE_PATH=$(npm root -g) tests/browser/run.sh /tmp/ev`
Expected: 99 unit + 23 integration tests pass; browser 14/14 and 25/25.
