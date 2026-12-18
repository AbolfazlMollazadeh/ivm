# IVM acceptance ledger

Levels (spec Q05): PLANNED, IMPLEMENTED, FIXTURE-TESTED, INTEGRATION-TESTED,
LIVE-TESTED, OWNER-ACCEPTED, BLOCKED. A row keeps its highest verified level
and a separate blocker. Nothing here is LIVE-TESTED or OWNER-ACCEPTED yet.

## Evidence environment for Phase 1

* Revision: `2de00d5` (code), branch `phase-1/foundation`.
* Host: cloud development sandbox, Ubuntu 24.04.5 LTS, x86_64, 2 vCPU, 8 GiB.
  Not a named reference host and not an install target.
* Toolchain: rustc 1.97.0 stable. **Rust 1.85.0 could not be installed here**
  (static.rust-lang.org blocked by the sandbox network policy). CI runs it.
* Date: 2026-12-18 (UTC+03:30 operator time).

## Commands run (Phase 1)

| Command | Exit | Result |
|---------|------|--------|
| `cargo +stable fmt --all -- --check` | 0 | clean |
| `cargo +stable clippy --all-targets -- -D warnings` | 0 | clean |
| `cargo +stable test --features test-hooks` | 0 | 49 unit, 10 CLI, 3 panic-safety tests pass |
| integration tests repeated 3x | 0 | no flakes |
| `cargo metadata --locked` MSRV scan | 0 | 130 packages, none declares rust-version above 1.85 |
| `cargo build --release --locked` | 0 | 5,648,024 bytes, sha256 `60d5749f...bfd0c` (dev build, not a release artifact) |
| release `ivm run`, 60 s idle, 10 s interval | 0 | 0 CPU ticks in 60 s (< 0.017 % of a core), VmRSS 8.6 MiB, 5 threads |

## Phase 1 rows

| ID | Expected observable result | Path | Level | Evidence | Blocker / next check |
|----|----------------------------|------|-------|----------|----------------------|
| S01 | Product named IVM; binary `ivm`; AGPL-3.0 | Cargo.toml, LICENSE | IMPLEMENTED | files | Service user/unit names in Phase 2 |
| S02 | Engine works without web panel; no agents, no external DB | src/app.rs | INTEGRATION-TESTED | `engine_collects_and_stops_on_sigterm` | - |
| S05 | IVM opens no inbound listener and changes nothing outside its state dir | src/app.rs | IMPLEMENTED | no listener code exists | Re-verify with `ss` on install (Phase 2) |
| E01 | Rust 2024, unsafe forbidden, Tokio, SQLite WAL, migrations | Cargo.toml, src/storage | FIXTURE-TESTED | storage tests, `unsafe_code = "forbid"` | 1.85.0 run pending in CI |
| E01-msrv | Locked graph builds and tests on 1.85.0 | .github/workflows/ci.yml | BLOCKED | metadata scan only | Toolchain unavailable locally; needs CI run on GitHub |
| E02 | Domain independent of storage/web/transport | src/domain.rs | IMPLEMENTED | imports | - |
| E03-obs | Observation persisted with UTC time, slot, unit, outcome, duration, source, boot id | src/storage | FIXTURE-TESTED | `zero_and_missing_are_distinct_and_round_trip` | - |
| E03-zero | Missing differs from zero; reason always present when missing | migration CHECKs, src/domain.rs | FIXTURE-TESTED | `schema_rejects_inconsistent_rows`, `status_before_first_sample_reports_missing_not_zero` | - |
| E03-lastgood | Last good kept separate from failed latest attempt | src/storage | FIXTURE-TESTED | same test | - |
| E05-fair | Saturation cannot starve later jobs | src/runtime/gate.rs | FIXTURE-TESTED | `saturation_does_not_starve_later_jobs_and_never_overlaps`, gate tests | FIFO semaphore failed this test and was replaced |
| E05-overlap | No duplicate overlap; no backlog | src/runtime | FIXTURE-TESTED | `slow_job_is_coalesced...`, `pending_job_runs_once...`, `missed_slots_are_counted...` | - |
| E05-deadline | Completion at deadline is a timeout; late results rejected | src/runtime | FIXTURE-TESTED | `completion_exactly_at_deadline_is_a_timeout`, `stale_completion_after_timeout_cannot_commit` | - |
| E05-shutdown | Shutdown during pending work is bounded | src/runtime, src/cli.rs | INTEGRATION-TESTED | `shutdown_during_pending_work_is_bounded`, SIGTERM CLI test | - |
| E05-panic | Panicking job with full or closed stderr cannot hang the process | src/logging.rs | INTEGRATION-TESTED | `panic_safety.rs` (3 tests, real binary) | - |
| E06-secrets | Secrets sealed with AEAD under separate key; plaintext absent from DB files | src/secrets.rs | FIXTURE-TESTED | `plaintext_never_reaches_database_file` | Rotation in Phase 8 |
| E06-redact | Synthetic canaries redacted in logs, errors, panics | src/redact.rs | INTEGRATION-TESTED | `redacts_canaries`, `panicking_job_is_contained_and_redacted` | - |
| E06-keys | Missing/malformed/exposed key refused | src/secrets.rs | INTEGRATION-TESTED | `missing_master_key_blocks_engine_with_exit_5` | - |
| CFG | Invalid config and inherited env rejected | src/config.rs | INTEGRATION-TESTED | `invalid_config_is_rejected_with_exit_2`, `invalid_inherited_environment_is_rejected` | - |
| E06-perf | Idle CPU < 1 % core; light RSS < 64 MiB | release build | FIXTURE-TESTED (idle only, sandbox) | 60 s idle measurement above | Named reference host and light/stress loads in Phase 8 |

## Phase 2 evidence environment

* Branch `phase-2/install-access`; same sandbox host as Phase 1 (Ubuntu
  24.04 container, **no running systemd**, no public IP, no domain).
* Browser: Google Chrome via Playwright 1.63, headless, desktop 1280x860
  and iPhone 13 emulation. Harness sets `ignoreHTTPSErrors` because the lab
  CA is not installed in the throwaway profile; the product itself never
  bypasses TLS. Emulation is not a physical-device test.

## Phase 2 commands run

| Command | Exit | Result |
|---------|------|--------|
| `cargo fmt --check`, `cargo clippy --all-targets [--features test-hooks] -D warnings` | 0 | clean |
| `cargo test --locked --features test-hooks` | 0 | 72 unit, 10 CLI, 3 panic-safety, 9 web (real TLS) tests pass |
| `tests/browser/run.sh` | 0 | 28/28 browser checks pass; `docs/evidence/phase-2/browser-results.json` and screenshots |
| `packaging/build-dev-package.sh` | 0 | dev package; GLIBC requirement 2.39 (built on 24.04) |
| `install.sh` without trust root / wrong key / tampered binary / no systemd | 1 | refused before any change |
| `install.sh --skip-systemd` real install in the container | 0 | user `ivm`, dirs and modes as specified; engine runs as `ivm` |
| root `web setup` + `auth reset` beside the running `ivm` engine | 0 | DB/WAL/TLS files remain `ivm:ivm`; web listener starts after restart |
| `curl --cacert lab-ca.pem` login to installed instance | 0 | wrong PIN 401; right PIN 200 with `__Host-` Secure HttpOnly SameSite=Strict cookie; without CA: TLS verify failure (no bypass) |
| reinstall; `uninstall.sh`; `uninstall.sh --purge` | 0 | config preserved; data kept; purge removed only IVM paths and user |

## CI evidence (GitHub Actions, 2026-12-18)

| Check | Result | Evidence |
|-------|--------|----------|
| Rust 1.85.0 test + release build with `--locked` | PASS on phase-1, phase-2, phase-3 | Actions runs 50346479005, 50348471188, 50348544703 |
| Release binary GLIBC requirement when built on Ubuntu 22.04 | GLIBC_2.34 → runs on Ubuntu 22.04 (2.35), Debian 12 (2.36), Ubuntu 24.04, Debian 13 | `release-build` job output |
| Signed package + real systemd install on `ubuntu-22.04` runner: install, `is-active`, engine as `ivm`, status, no listener, reinstall preserving config, restart, uninstall, purge; tampered package refused | PASS | `package` job |
| Chrome login suite on CI | PASS after fixing `web setup` restarting a non-installed unit | run 50348471188 |

Release artifacts must be built on Ubuntu 22.04 (oldest planned target); a
build on 24.04 needs GLIBC 2.39 and is refused by the installer there.

## Phase 2 rows

| ID | Expected observable result | Level | Evidence | Blocker / next check |
|----|----------------------------|-------|----------|----------------------|
| I01-verify | Installer verifies signature and hashes before privileged changes; fails closed | INTEGRATION-TESTED | refusal runs above | Release signing key and published artifact (Phase 8) |
| I01-preflight | OS, arch, GLIBC, systemd, clock, free space, existing install | INTEGRATION-TESTED | refusal runs, dry run | Install on clean Ubuntu 22.04 VM: **BLOCKED** (no VM here); CI job prepared on `ubuntu-22.04` runner |
| I01-rerun | Reinstall preserves config | INTEGRATION-TESTED | reinstall run | systemd path in CI |
| I02 | Unprivileged `ivm` service, secure dirs, atomic release switch, engine-only has no listener | INTEGRATION-TESTED | install run, `engine_only_mode_opens_no_listener` | Real systemd start/restart/reboot: BLOCKED (no systemd); CI job prepared |
| I02-web-fail | Web failure leaves engine intact; port collision changes nothing | INTEGRATION-TESTED | `port_collision_leaves_engine_and_other_service_running` | - |
| I03 | Root menu 0-8, EN/FA, safe defaults, confirmations; `status --json`; `auth reset` | INTEGRATION-TESTED (CLI paths), IMPLEMENTED (interactive menu) | script(1) runs of reset paths; i18n unit test | Owner walkthrough of the interactive menu; items 6 and 7 show "not available" until Phase 8 |
| I04 | Web wizard: detect, interface/port/sources, Internet opt-in warning, cert, PIN preserved or provisioned, atomic config with rollback, final report | INTEGRATION-TESTED (non-interactive), IMPLEMENTED (interactive) | `web setup --yes` runs | External test from an allowed network: BLOCKED (no public host) |
| I05-import | Imported cert: chain, SAN, validity, key match; keep previous on failed replacement; hot reload | FIXTURE-TESTED | `tls` tests | External rotation test BLOCKED |
| I05-lab | Restricted, name-constrained lab CA as explicit alternative | INTEGRATION-TESTED | web tests, curl | - |
| I05-acme | HTTP-01 issuance for IP and DNS identifiers (instant-acme 0.8, ring), automatic `shortlived` profile for IPs when offered, account sealed in the secret store, verify-before-install (SAN, validity, key match), previous pair kept, `ivm tls rollback` (atomic, state follows), renewal at 2/3 of validity from the installed certificate, failure back-off, persistent state, `ivm diagnose` monitoring, root `ivm-renew.timer` (hourly) | INTEGRATION-TESTED against Pebble v2.7.0 (isolated, localhost) | `tests/acme/pebble.sh` 15/15, `docs/evidence/acme/` | Live Let's Encrypt staging needs a public IP or domain with port 80. TLS-ALPN-01 and DNS-01 not implemented. |
| A01 | Exactly six digits, leading zeros, Persian/Arabic-Indic mapping, no truncation, policy at setup, CSPRNG generation | INTEGRATION-TESTED | `pin` tests, `pin_formats_digits_and_lengths`, browser | - |
| A02 | Argon2id + pepper, one hash at a time, persistent atomic budgets, 429 + Retry-After, concurrency, clock jump, success keeps history, root recovery | INTEGRATION-TESTED | auth tests, `rate_limits_persist...`, `concurrent_attempts...` | Argon2 calibration on reference host |
| A03 | Opaque sessions, cookie flags, CSRF, Host/Origin, forwarded headers, body/content-type limits, CSP, no-store, revocation | INTEGRATION-TESTED | `login_session_csrf_and_logout`, `request_controls` | - |
| A04 | Original login: masked cells, reveal, keypad, curved dot flight, auto-submit once, scatter on rejection, check + navigate, limited/offline/server states, RTL, reduced motion, phone keypad | INTEGRATION-TESTED (Chrome emulation) | `docs/evidence/phase-2/*` | Physical phone, Safari/Firefox, screen reader: not tested. **Owner review pending** |
| U01-shell | Six destinations; Overview and Settings with real data; others state honestly they are not available yet | IMPLEMENTED | screenshots | Pages filled in Phases 3-7 |
| U02-shell | Web UI English-only, LTR, Manrope, dark/light/system, time zone and sample age (superseded EN/FA web requirement per IVM-Continue.txt; CLI/Telegram keep EN/FA) | INTEGRATION-TESTED (Chrome) | `login.mjs`, `dashboard.mjs` | - |

## Phase 3 evidence

Same sandbox host (container; outbound network restricted by the sandbox
proxy, so public targets fail here for environmental reasons). Commands:
`cargo test --locked --features test-hooks` (96 unit, 10 CLI, 3 panic, 9 web:
all pass), clippy clean, `tests/browser/server.mjs` 11/11 and
`tests/browser/run.sh` 28/28 in Chrome headless. Evidence:
`docs/evidence/phase-3/`.

| ID | Expected observable result | Level | Evidence | Blocker / next check |
|----|----------------------------|-------|----------|----------------------|
| M01 | CPU total/per-core/user/system/iowait/steal, load, CPU count, memory available vs used, swap, filesystems, block I/O rates, interfaces (physical/virtual/loopback/bridge member), PSI; counter baselines, reset and reboot handling; missing stays missing | INTEGRATION-TESTED | `linux::host` tests incl. `matches_os_tools_on_this_host` (nproc-equivalent, `free -b`, `df -P`), live UI | Comparison over a long window and on a VM with swap; container scope labelled "host" because no container marker exists here |
| M02 | Approved targets only; ICMP/TCP/DNS/HTTP/HTTPS with distinct refusal, timeout, DNS failure, no answer vs no response, TLS untrusted/name mismatch, HTTP status/marker; per-family results; family unavailable is unknown; ICMP without permission explained; loss and jitter definitions | INTEGRATION-TESTED | `probes` tests (local TCP/HTTP/TLS/DNS servers), browser workflow | IPv6 paths and real public targets from an unrestricted host |
| M03 | Raw 7 d, 5-min 30 d, hourly 365 d rollups with counts; gaps rendered as gaps; availability and coverage with denominators; 60-slot example; schedule changes; maintenance exclusion; one final outcome per slot | INTEGRATION-TESTED | `history` and `targets` tests, charts | Soak over a full retention cycle (Phase 8) |
| M04 | Diagnosis rules with facts, alternatives, confidence and next check; stale results ignored; no ISP/country/actor claims; inbound visibility note | FIXTURE-TESTED + live UI | `analysis` tests, screenshot | Field validation with real domestic/international controls |
| M05 | Sustained vs spike vs insufficient data with coverage ≥80% and ≥3 observations; CPU, steal, memory, disk, I/O pressure; practical next checks; no automatic actions | FIXTURE-TESTED | `spike_is_not_sustained` | Controlled load test on a VM |
| U01 Server & Network / Overview | Real resource cards, charts (1h/1d/7d/30d), tables, target form with explicit approval, enable/disable/remove local only, diagnosis, capacity; Overview pressure and reachability summaries with empty-state action | INTEGRATION-TESTED (Chrome) | `server.mjs` | Owner review pending |

Defects found and fixed during Phase 3: coverage could exceed eligible slots
for a target added mid-slot (eligibility now uses wall-aligned slots); full
-coverage-shortage was mislabelled as a "spike" (now "insufficient data").

All other requirement IDs (I06, U03, P01-P04, T01-T13, V01-V04, F01-F09,
N01-N05, Q01-Q07) are PLANNED.

## Phase 7 evidence: black-and-gold dashboard (IVM-Web-Panel.zip)

Same sandbox host. `cargo test --locked --features test-hooks` (99 unit,
10 CLI, 3 panic, 10 web: all pass), clippy clean on both feature sets,
`tests/browser/run.sh` (dashboard 14/14, login 25/25) and
`tests/browser/server.mjs` 11/11 in Chrome headless against the real Rust
build. Evidence: `docs/evidence/phase-7/`.

| ID | Expected observable result | Level | Evidence | Blocker / next check |
|----|----------------------------|-------|----------|----------------------|
| D01 | Supplied design served from the binary at `/` (globe, charts, motion, CSP-clean, local fonts); `/login` six-digit sign-in; `/manage` management console | INTEGRATION-TESTED (Chrome) | `dashboard_assets_and_overview_contract`, `dashboard.mjs` | Owner visual review |
| D02 | `GET /api/v1/overview?range=60\|300\|3600` from real samples only; 401 without session; 400 bad range; 503 until first sample; null gaps; fields without a source yet are null/[]/unknown and listed in `evidence` | INTEGRATION-TESTED | web test | Panels (Phase 4), feeds (Phase 5), Telegram/alerts (Phase 6) fill the remaining fields |
| D03 | No demo content in production: preview flag, sample incident, simulated fault and design-preview/ not shipped | INTEGRATION-TESTED | grep + `dashboard.mjs` text check | - |
| D04 | Nine bot commands answer from the same live snapshot; labelled as a preview, not a Telegram delivery | INTEGRATION-TESTED (Chrome) | `dashboard.mjs` | Real delivery in Phase 6 |
| D05 | Session expiry and sign-out return to `/login`; session revoked server-side | INTEGRATION-TESTED (Chrome) | `dashboard.mjs` | - |
| D06 | No horizontal overflow at 320/390/430/1024/1440 px; English-only text | INTEGRATION-TESTED (Chrome) | `dashboard.mjs`, screenshots | Physical phones, Safari/Firefox, screen reader not tested |

## Phase 4 evidence: read-only panel connections

Same sandbox host. `cargo test --locked --features test-hooks` (111 unit incl.
12 panel tests, 10 CLI, 3 panic, 11 web: all pass), clippy clean,
`tests/browser/run.sh` (dashboard 14/14, panels 16/16, login 25/25).
Controlled tests use a fake HTTPS panel speaking the documented contracts
with synthetic data. **No authorized live panel was read.** Evidence:
`docs/evidence/phase-4/`.

| ID | Expected observable result | Level | Evidence | Blocker / next check |
|----|----------------------------|-------|----------|----------------------|
| P01 | One-screen Test & Connect: HTTPS address with port and base path, password or token, optional private CA; validate destination and certificate, sign in, minimal read, preview (version, counts, unavailable fields, requests sent); save only after a successful test in the same request plus explicit approval; multiple panels; local removal changes nothing upstream | INTEGRATION-TESTED (controlled) | `panels_api_contract`, `panels.mjs`, `store_seals_credentials_and_removal_deletes_them` | Live read on an authorized owner panel |
| P02 | 13 catalog rows with status, evidence and next action; live-verified count reported (0 of 13) | IMPLEMENTED | `catalog_has_thirteen_rows_with_status`, Compatibility card | Resolve T01, T04-T06, T08-T13 identities and contracts |
| P03 | Per-adapter allowlist of named operations (refused before sending otherwise); distinct total/active/disabled/expired/limited/on-hold/online; online window labelled; traffic scope; remote host figures labelled with source, never derived from latency | FIXTURE-TESTED + controlled | `allowlist_refuses_unlisted_operations`, adapter tests | - |
| P04 | Bad credentials, expired session (one re-login, no loop), insufficient scope, certificate, timeout, throttling, schema drift, unsupported version, redirect refused; last good values kept with stale flag; never zero for missing; back-off; one hanging panel does not delay another | INTEGRATION-TESTED (controlled) | `failures_are_classified`, `xui_session_expiry_logs_in_once_and_never_loops`, `one_hanging_panel_does_not_delay_another`, `backoff_grows_and_caps` | Throttling and long outages against a real panel |
| T02/T03 | 3X-UI 2.x (session) and v3 (scoped Bearer token) | FIXTURE-TESTED | `xui_*` tests | Authorized live read per release line |
| T07 | Marzban, new and old releases (optional per-status counts, sudo-only nodes) | FIXTURE-TESTED | `marzban_new_and_old_releases` | Authorized live read |
| T01, T04-T06, T08-T13 | Explicit "no adapter" with missing evidence and next action | NOT IMPLEMENTED | catalog | See next actions |

## Phase 5 evidence: subscriptions and per-configuration proof

Sandbox host. `IVM_SHOES=… cargo test --locked --features test-hooks`
(125 unit, 10 CLI, 3 panic, 11 web: pass) including the controlled interop
run against independent `shoes` servers; `tests/browser/subs.mjs` 12/12
against the real build. CI job `protocol interop` builds the pinned engine.
**No customer or production feed was used.** Evidence:
`docs/evidence/phase-5/`, engine disclosure `docs/ENGINE.md`.

| ID | Expected observable result | Level | Evidence | Blocker / next check |
|----|----------------------------|-------|----------|----------------------|
| V01 | URL-only add (validated by a real fetch+parse, nothing stored on failure); HTTPS only, certificate checks, deadline, size limit, ≤3 HTTPS redirects re-checked by policy; plain and base64 feeds; size/record/field limits; opaque identities and dedupe; atomic reconcile (added/returned/removed/unchanged); removed items keep history; failed or empty refresh never erases membership; refresh age and parse issues shown; URL sealed | INTEGRATION-TESTED | `subs::tests`, `fetch::tests::urls`, `subs.mjs` | JSON/Clash formats reported as unsupported |
| V02 | 9 families parsed with transport/security/flow; unsupported variants explicit (alterId, encryption, plugins, port hopping, gRPC…); insecure flags preserved and reported | FIXTURE-TESTED | `parse::tests` | - |
| V03 | Stages with distinct outcomes; policy-checked resolution; transport connect; tunnel; HTTPS through the tunnel with per-test nonce (echo binding); teardown; healthy only after verified traffic; broken tunnel cannot reach the destination; unobservable timings stay unknown | INTEGRATION-TESTED (controlled) for VLESS(TLS), VMess(TCP, WS), Trojan, Shadowsocks, SOCKS5, HTTP, Hysteria2, TUIC | `proxytest::tests` | WireGuard: no engine (explicit unsupported). Live servers: not tested |
| V03 views | Anonymized label, protocol, transport, last success/attempt, failed stage, latency, availability, coverage, recovery; no URLs, UUIDs, keys or remarks in views, API or logs | INTEGRATION-TESTED | `subs.mjs`, `reconcile_adds_removes_returns_and_seals` | - |
| V04 | Engine disclosure, pinned version, resource limits, parent-death kill, cleanup, orphan reaping; address policy (metadata always refused; private only by owner approval) | INTEGRATION-TESTED | `docs/ENGINE.md`, `policy_and_unsupported_results_are_explicit` | Packaging of the engine into the .deb (Phase 8) |

## Phase 6 evidence: incidents, notifications and Telegram

Sandbox host. 133 unit (incl. lifecycle, outbox, milestones, messages and a
fake HTTPS Bot API), 10 CLI, 3 panic, 11 web: pass; clippy clean.
Browser: dashboard 14/14, panels 16/16, alerts 14/14, login 25/25.
**Telegram's real API is unreachable from this sandbox**; delivery and
commands were tested against a local fake Bot API only. Evidence:
`docs/evidence/phase-6/`.

| ID | Expected observable result | Level | Evidence | Blocker / next check |
|----|----------------------------|-------|----------|----------------------|
| N01 | Durable key; open needs window, observations, coverage; separate recovery threshold/window; unknown never opens or closes; one opening and one recovery; change and notification in one transaction; ack, silence independent | INTEGRATION-TESTED | `spike_quiet_sustained_opens_once_missing_keeps_open_recovers_once`, `target_failures_open_and_stale_results_do_not_recover`, `alerts.mjs` | Maintenance-window UI |
| N02 | Host CPU, memory, disk, I/O; target failure (missed slot breaks runs), ICMP loss (≥30 packets); panel reads; feed refresh; configuration failures; certificate; stuck queue; healthy milestones (≥95% coverage, fresh data, once per run, not "proof of uptime"); operator-adjustable profile with validation and policy version | INTEGRATION-TESTED (host, target, milestones), FIXTURE-TESTED (others) | `incidents::tests`, `alerts.mjs` | Daily digest, high-RTT baseline rule, DNS/TLS-specific rules, outbound-reachability direction rule |
| N03 | Two-field setup: getMe, refuses to take over a webhook, private chat only, real test message with delivery result; token sealed and never echoed; exact private sender+chat match; groups, forwards, edits, stale/replayed updates ignored silently; persisted offset; polling conflict reported; nine read-only commands in English and Persian | INTEGRATION-TESTED against a fake Bot API | `telegram::tests`, `alerts.mjs` | **Real test bot and chat: BLOCKED** (no route to api.telegram.org here). Owner can run the setup from Settings |
| N04 | Bounded outbox with unique event IDs, attempts, next retry, last safe error; exponential back-off with jitter; 429 retry_after honored; per-incident order; stale entries expire; old entries grouped into one summary; overflow drops milestones first and is visible; ambiguous timeout marked uncertain, never resent | INTEGRATION-TESTED | `outbox_order_silence_overflow_and_expiry`, `bot_commands_delivery_and_failures` | - |
| N05 | Professional English and Persian with severity, resource, observer, time, value, coverage, next check, incident ID; labels sanitized; opt-in Persian Humor Mode on its own line; the combined CPU+RAM joke only with both sustained incidents, labelled a joke | FIXTURE-TESTED | `messages_facts_languages_and_humor_rules` | Native-speaker review of the Persian copy |
| U-Alerts | Alerts page: incidents with evidence, next check, ack, silence, delivery states; Settings: Telegram, thresholds, sponsor slot (approved contact only, no tracking) | INTEGRATION-TESTED (Chrome) | `alerts.mjs` | - |

## Final audit (2026-12-19, branch `phase-8/completion`)

Sandbox gate: fmt and clippy clean; 167 Rust tests (unit, CLI, panic,
web) pass with the protocol engine present; browser suites in Chrome:
dashboard 14/14, panels 17/17, alerts 16/16, login 25/25, subscriptions
12/12, management 11/11. Previously intermittent tests repeated: panic
safety 12/12 + 10/10 under full CPU load; interop 12/12 + 20/20 under load;
dashboard 10/10.

### Phase status
| Phase | Status | Remaining |
|-------|--------|-----------|
| 1 Core engine | VERIFIED (tests, CI) | Long soak beyond 5 minutes |
| 2 Install and access | VERIFIED (systemd install/reinstall/uninstall in CI, ACME via Pebble) | Live Let's Encrypt; external HTTPS test from a public host |
| 3 Server and network | VERIFIED (tests, browser) | Comparison over long windows; IPv6 paths |
| 4 Panels | PARTIALLY IMPLEMENTED: 3X-UI, Sanaei (alias), Marzban, Alireza X-UI, Generic adapter; 0 of 13 live-verified | T01, T04, T05, T06, T08, T09, T11, T12 need upstream contracts; authorized live reads |
| 5 Subscriptions | PARTIALLY IMPLEMENTED: 8 of 9 families verified end to end against an independent engine | WireGuard (needs userspace tunnel engine); live feeds |
| 6 Alerts and Telegram | IMPLEMENTED, VERIFIED against a fake Bot API | Real Telegram delivery (api.telegram.org unreachable here) |
| 7 Web dashboard | IMPLEMENTED: six destinations on real data, English-only, design preserved | Monitoring intervals are edited in the config file, not the UI |
| 8 Hardening | PARTIALLY IMPLEMENTED: dependency review, security review, backup/restore/rollback, arm64 + Debian CI, docs | MSRV decision for two advisories; signed release artifacts and SBOM publication; long-run stability |

### Panels (13)
| ID | Target | Status |
|----|--------|--------|
| T01 | X-UI | NOT IMPLEMENTED (identity unresolved) |
| T02 | 3X-UI | IMPLEMENTED (2.x session, v3 token), controlled tests |
| T03 | MHSanaei/Sanaei | IMPLEMENTED as alias of T02 |
| T04 | Rebecca | NOT IMPLEMENTED (identity unresolved) |
| T05 | Pasarguard | NOT IMPLEMENTED (contract not found; Marzban adapter not certified) |
| T06 | Marzneshin | NOT IMPLEMENTED |
| T07 | Marzban | IMPLEMENTED, controlled tests |
| T08 | Hiddify Manager | NOT IMPLEMENTED |
| T09 | Remnawave | NOT IMPLEMENTED |
| T10 | Alireza X-UI | IMPLEMENTED from documented routes, controlled tests |
| T11 | S-UI | NOT IMPLEMENTED |
| T12 | H-UI | NOT IMPLEMENTED |
| T13 | Generic API Adapter | IMPLEMENTED, controlled tests (usable for unsupported panels with a reviewed mapping) |
Live-verified: 0 of 13.

### Protocols (9)
| ID | Family | Status |
|----|--------|--------|
| F01 | VLESS (TLS) | VERIFIED controlled (shoes worker vs shoes server) |
| F02 | VMess (TCP, WS) | VERIFIED controlled |
| F03 | Trojan | VERIFIED controlled |
| F04 | Shadowsocks | VERIFIED controlled |
| F05 | Hysteria2 | VERIFIED controlled (IVM client vs shoes server) |
| F06 | TUIC v5 | VERIFIED controlled (IVM client vs shoes server) |
| F07 | WireGuard | NOT IMPLEMENTED (explicit "unsupported" result) |
| F08 | SOCKS5 | VERIFIED controlled |
| F09 | HTTP(S) proxy | VERIFIED controlled |

### Performance (release build, sandbox container, 2 cores)
Idle start 15.4 MB RSS, 5 threads. With 3 targets every 10 s, host
metrics every 10 s and the dashboard polled every 10 s for 301 s: 0.15% of
one core, peak RSS 36.7 MB, 6 threads, database 208 KB + 3 MB WAL. Binary
14.6 MB. Not measured: multi-day soak, many panels/feeds.
