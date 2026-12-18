# Continuation checkpoint

* **Repository:** github.com/AbolfazlMollazadeh/ivm (private).
* **Merged so far (stacked):** #1 phase-1 -> `main`; #2 phase-2 -> `phase-1/foundation`;
  #3 phase-3 -> `phase-2/install-access`. Therefore `main` holds Phase 1 only.
* **Open PRs (CI green, GitHub: mergeable/clean):**
  * #5 `phase-2/install-access` -> `main`: brings approved Phases 2+3 into `main`.
  * #4 `phase-2/acme` -> `phase-2/install-access`: ACME issuance/renewal/rollback.
    After #5 merges, retarget #4 to `main`.
* **Owner decisions pending:** approval to run a locally built Pebble ACME
  test server on loopback (auto mode blocked it), or a public host for Let's
  Encrypt staging; merge of #5 and #4.
* **Verified on CI:** Rust 1.85.0 and stable 1.100, Ubuntu 22.04 build needs
  GLIBC 2.34 (Ubuntu 22.04 / Debian 12 compatible), real systemd install /
  restart / reinstall / uninstall / renewal timer on Ubuntu 22.04, Chrome suites.
* **Still open from Phases 1-3:** ACME live verification; TLS-ALPN-01 and
  DNS-01; external HTTPS test from another network; benchmark on a named
  reference host; owner UI review.
* **Next phase:** Phase 4 (P01-P04, T01-T13). Start by verifying canonical
  upstream repositories, documented read-only APIs, auth flows and versions
  for all 13 entries and recording them in docs/COMPATIBILITY.md; then the
  shared read-only adapter contract, Test & Connect, encrypted credentials,
  session refresh, the VPN Panels page, and the constrained generic adapter.
  Live compatibility needs an authorized test panel (3X-UI first).
* **Exact next command:**
  `git fetch origin && git checkout -b phase-4/panels origin/phase-2/acme && cargo test --locked --features test-hooks`
  Expected: 99 unit + 22 integration tests pass.
* **Known failures:** none in local or CI suites.
