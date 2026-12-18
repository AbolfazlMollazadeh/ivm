# Continuation checkpoint

* **Branches:** `main` (license + README), `phase-1/foundation`,
  `phase-2/install-access` (branched from phase 1). Last tested revision:
  head of `phase-2/install-access`.
* **Uncommitted work:** none.
* **GitHub:** not connected in this session (no linked account; workspace
  token invalid). The owner must link GitHub in claude.ai and create an
  empty `AbolfazlMollazadeh/ivm`. Then: push `main`, `phase-1/foundation`,
  `phase-2/install-access`; open PR phase-1 -> main and PR phase-2 ->
  phase-1 (or rebase phase-2 onto main after phase 1 merges).
* **Last completed:** Phase 2 local scope (see ACCEPTANCE.md). Open Phase 2
  items: ACME issuance/renewal (I05-acme), real systemd/VM install, external
  HTTPS test, owner review of login and menu.
* **Next phase:** Phase 3 (M01-M05): CPU, memory, storage, network and
  pressure collectors; approved targets with ICMP/TCP/DNS/HTTP/HTTPS
  checks; history, rollups, coverage; Overview and Server & Network pages.
* **Exact next command:**
  `git checkout -b phase-3/monitoring phase-2/install-access && cargo test --locked --features test-hooks`
  Expected: 94 Rust tests pass before Phase 3 edits.
* **Live access needed:** clean Ubuntu 22.04 VM with systemd and a public
  IP or domain (ACME staging, external HTTPS); later a 3X-UI test panel,
  owned subscription endpoints, a test Telegram bot and chat.
* **Known failures:** none in the local suite. Rollback point: end of
  `phase-1/foundation`.
