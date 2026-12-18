# Continuation checkpoint

* **Branches:** `main` (license + README) <- `phase-1/foundation` <-
  `phase-2/install-access` <- `phase-3/monitoring` (each branched from the
  previous). Last tested revision: head of `phase-3/monitoring`.
* **Uncommitted work:** none.
* **GitHub:** not connected in this session (no linked account; workspace
  token invalid). Owner action: link GitHub in claude.ai, create an empty
  `AbolfazlMollazadeh/ivm`. Then push all four branches and open PRs
  phase-1 -> main, phase-2 -> phase-1, phase-3 -> phase-2 (retarget each
  to main after the previous merges).
* **Completed locally:** Phase 1, Phase 2 (except ACME and live/VM tests),
  Phase 3 (local scope). See ACCEPTANCE.md.
* **Open from earlier phases:** I05 ACME issuance/renewal; real systemd
  install on Ubuntu 22.04 (CI job prepared); external HTTPS test; Rust
  1.85.0 run (CI job prepared); release build host / GLIBC decision; owner
  review of login, menu and pages.
* **Next phase:** Phase 4 (P01-P04, T01-T13): research canonical upstream
  projects and documented read-only APIs for all 13 panel entries, shared
  adapter contract, Test & Connect, encrypted credentials, session refresh,
  VPN Panels page. Needs an authorized 3X-UI test instance for live proof.
* **Exact next command:**
  `git checkout -b phase-4/panels phase-3/monitoring && cargo test --locked --features test-hooks`
  Expected: 118 Rust tests pass.
* **Live access needed:** Ubuntu 22.04 VM with systemd and public IP/domain;
  authorized panel instances (3X-UI first); owned subscription endpoints;
  test Telegram bot and private chat.
* **Known failures:** none in the local suites. Rollback point: end of
  `phase-2/install-access`.
