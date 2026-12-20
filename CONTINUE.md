# Continuation checkpoint

Last updated 2026-12-20 (v1 panel fixes and design, version 1.0.0 in Cargo.toml; not signed or published).

## Repository state
* Work branch `claude/confident-faraday-k42pzj` (not merged; no PR opened for this round).
* Published pre-releases: v1.0.0-rc.1, v1.0.0-rc.2 (owner-signed; rc.2 signature verified
  against the pinned key, fingerprint `324064…abc8da`).
* Branch `release-staging/v1.0.0-rc.2` could not be deleted from here (owner action).
* GitHub Actions runs again on `main`: all jobs green except the one-line installer
  job, which failed on shellcheck findings only — fixed on this branch.

## Done in this round
Motion system (`fx.js`), connection animations for panels/Telegram/subscriptions/
monitors, traffic history chart 6H–30D, Overview server strip and incident list,
INMAPP banner and sponsorship setting, live in-place updates, Overview false-healthy
fixes, performance test with 300 cards, recordings and screenshots
(`docs/evidence/v1.0-polish/`), release-gate reconciliation (RELEASE.md).

## Latest results
cargo fmt/clippy -D warnings clean; cargo test 215 passed (1 ignored: needs network
namespaces); browser suites + perf (see ACCEPTANCE.md); upgrade rc.1 → current and
rc.2 → current 7/7 each; width/theme sweep 144 renders without overflow or errors.

## Waiting on the owner
1. Review/merge of the branch; re-run CI on `main` to confirm the installer job.
2. Live verification or an explicit deferral decision for: real panels, real feeds,
   a real Telegram bot, public ACME, Safari/WebKit and real phones (gate 11).
3. Tag, sign and publish the next release (owner only).
4. Delete `release-staging/v1.0.0-rc.2`.

## Still blocked here
No WebKit, no systemd host, no access to api.telegram.org or real panels.
