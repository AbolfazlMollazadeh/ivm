# Continuation checkpoint

* **Branch / last tested revision:** `phase-1/foundation` at `2de00d5`
  (code) plus documentation commits.
* **Uncommitted work:** none.
* **Last completed task:** Phase 1 foundation. All local Phase 1 exit tests
  pass on stable; 1.85.0 is pending CI.
* **GitHub:** not connected in this session. The repository
  `AbolfazlMollazadeh/ivm` must be created empty by the owner and GitHub
  linked in claude.ai. Then push `main` and every `phase-*` branch and open
  one PR per phase.
* **Next phase:** Phase 2 (I01-I05, A01-A04, U01-U02 shell): installer
  preflight, `ivm` system user, systemd unit, root menu (EN/FA), PIN
  provisioning with Argon2id, rate limits, sessions, HTTPS on 7780, login UI.
* **Exact next command:**
  `git checkout -b phase-2/install-access phase-1/foundation && cargo test --features test-hooks`
  Expected: all Phase 1 tests pass before Phase 2 edits.
* **Live access still needed (later phases):** a clean Ubuntu 22.04 VM with
  root, a public IP or domain for ACME, an authorized 3X-UI test panel, a
  synthetic subscription with owned endpoints, a test Telegram bot and chat.
* **Known failures / rollback point:** none known. Rollback point `a5df4d5`.
