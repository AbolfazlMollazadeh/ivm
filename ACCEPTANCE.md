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

## Release-candidate audit (2026-12-19, `phase-8/completion`, 1.0.0-rc.1)

Machine-readable form of this rc.1 audit (a historical snapshot): [`acceptance.json`](acceptance.json). Status words:
IMPLEMENTED, LOCALLY VERIFIED (tests in this sandbox), INTEGRATION VERIFIED
(against independent software, e.g. `shoes`, Pebble, kernel peers in CI),
LIVE VERIFIED (real external systems), PARTIALLY IMPLEMENTED, BLOCKED,
NOT IMPLEMENTED, UNSUPPORTED WITH EXPLANATION.

Environment: Ubuntu 24.04 container, 2 vCPU Xeon 2.3 GHz, rustc 1.97.0
(MSRV 1.89 declared; the exact 1.89.0 toolchain cannot be downloaded here),
Chrome via Playwright. GitHub Actions: every job blocked by account billing
since 2026-12-19 ("recent account payments have failed"); this is an
infrastructure state, not a test result. No job was re-triggered.

Local gate: `cargo fmt --check`; `cargo clippy --all-targets -D warnings`
(default and `test-hooks`); `cargo test` **179 passed, 0 failed, 1 ignored**
(the ignored test needs a kernel WireGuard peer, CI job
`wireguard-kernel`); with `test-hooks` **182 passed**; `cargo deny check`
clean (one documented, non-applicable ignore). Browser (Chrome, real
binary): dashboard 14/14, panels 21/21, alerts and settings 21/21,
subscriptions 15/15, login 25/25, server and network 11/11 = **107/107**.
Repeats: interop 10/10, WireGuard 10/10, panic safety 10/10 and 10/10
under full CPU load, dashboard (incl. logout navigation) 10/10.

### Phase status
| Phase | Status | Remaining |
|-------|--------|-----------|
| 1 Core engine | LOCALLY VERIFIED | Multi-day soak |
| 2 Install and access | LOCALLY VERIFIED (installer verification, tamper and wrong-key refusal, dry run); systemd install/upgrade/rollback INTEGRATION VERIFIED in CI before the billing block | Live Let's Encrypt; current CI run |
| 3 Server and network | LOCALLY VERIFIED | IPv6 paths on a dual-stack host; long windows |
| 4 Panels | IMPLEMENTED for 13/13 targets, LOCALLY VERIFIED against fixtures in upstream response shapes | Live reads (0/13) need authorized panels |
| 5 Subscriptions | 9/9 families implemented; 8 INTEGRATION VERIFIED vs `shoes`; WireGuard LOCALLY VERIFIED vs a same-library responder; JSON/YAML/WireGuard/pasted imports LOCALLY VERIFIED | Kernel WireGuard peer (CI job ready); live feeds |
| 6 Alerts and Telegram | LOCALLY VERIFIED against a Bot API simulation | Live Telegram delivery (api.telegram.org unreachable here) |
| 7 Web dashboard | LOCALLY VERIFIED (107 browser checks, screenshots) | - |
| 8 Hardening and release | IMPLEMENTED: security review, cargo-deny, reproducible amd64 build (identical binary hash from a clean rebuild), SBOM, license notices, signed-package path, draft-release workflow | arm64 artifact (no cross toolchain here), owner release key, CI run |

### Panels (13) — live-verified 0 of 13
| ID | Target | Status |
|----|--------|--------|
| T01 | X-UI 0.3.x (vaxilu) | IMPLEMENTED, LOCALLY VERIFIED (tag 0.3.2 contract); 1.x UNSUPPORTED WITH EXPLANATION |
| T02 | 3X-UI | IMPLEMENTED, LOCALLY VERIFIED (2.x session, v3 token) |
| T03 | MHSanaei / Sanaei | alias of T02 |
| T04 | Rebecca | IMPLEMENTED (Marzban-compatible path), LOCALLY VERIFIED |
| T05 | PasarGuard | IMPLEMENTED, LOCALLY VERIFIED |
| T06 | Marzneshin | IMPLEMENTED, LOCALLY VERIFIED |
| T07 | Marzban | IMPLEMENTED, LOCALLY VERIFIED |
| T08 | Hiddify Manager | IMPLEMENTED, LOCALLY VERIFIED |
| T09 | Remnawave | IMPLEMENTED, LOCALLY VERIFIED |
| T10 | Alireza X-UI | IMPLEMENTED, LOCALLY VERIFIED |
| T11 | S-UI | IMPLEMENTED, LOCALLY VERIFIED (online count, host, core; user totals not read: they require credential-bearing data) |
| T12 | H-UI | IMPLEMENTED, LOCALLY VERIFIED |
| T13 | Generic REST | IMPLEMENTED, LOCALLY VERIFIED |
Additional families investigated (V2Board, XBoard, SSPanel-UIM): no node
monitoring contract; use T13. See docs/PANEL-COMPATIBILITY.md.

### Protocols (9)
| ID | Family | Status |
|----|--------|--------|
| F01 | VLESS | INTEGRATION VERIFIED (TCP+TLS); REALITY/Vision not in the controlled set |
| F02 | VMess | INTEGRATION VERIFIED (TCP, WebSocket) |
| F03 | Trojan | INTEGRATION VERIFIED |
| F04 | Shadowsocks | INTEGRATION VERIFIED (aes-256-gcm); 2022 parsed only |
| F05 | Hysteria2 | INTEGRATION VERIFIED (IVM client vs shoes) |
| F06 | TUIC v5 | INTEGRATION VERIFIED (IVM client vs shoes) |
| F07 | WireGuard | LOCALLY VERIFIED (boringtun + smoltcp vs same-library responder: verified, wrong key, wrong PSK, closed port, reserved bytes); kernel-peer test written, BLOCKED (needs root netns: CI) |
| F08 | SOCKS5 | INTEGRATION VERIFIED (user/password) |
| F09 | HTTP(S) proxy | INTEGRATION VERIFIED (HTTP CONNECT with auth) |

### Performance (release build, this container, 2 vCPU)
| Scenario | Duration | Avg CPU (one core) | Peak 5 s CPU | Peak RSS | Threads | FDs | Disk |
|----------|----------|--------------------|--------------|----------|---------|-----|------|
| 3 targets (ICMP, TCP, HTTP) every 10 s, host every 10 s, dashboard polled every 5 s | 304 s | 0.141 % | 0.4 % | 35.8 MB | 6 | 14 | 208 KB DB + 2.9 MB WAL |
| same + one pasted subscription with 2000 configurations | 304 s | 0.289 % | 0.99 % | 42.1 MB | 6 | 14 | 1.5 MB DB + 4.0 MB WAL |
Binary 15.5 MB. Not measured: multi-day stability, many concurrent panels,
concurrent configuration tests at scale. `GET /api/v1/subscriptions`
returns every configuration (no paging): fine at 2000, a known scaling
limit beyond that.

### Release artifacts (local, amd64)
`ivm-v1.0.0-rc.1-linux-amd64.tar.gz` built by `packaging/build-release.sh`
from commit c83e2aa, signed with a **throwaway test key** to exercise the
path (not published, not a release key): signature and hashes verified,
installer dry run passed, a modified file and a wrong key were refused.
Binary SHA-256 `21b11e3a…5215a` reproduced exactly by a clean rebuild.
The local binary requires GLIBC 2.39 (built on Ubuntu 24.04); published
builds must come from Ubuntu 22.04 (release workflow). arm64: BLOCKED here.

## Public launch preparation (2026-12-19)

| Item | Status | Evidence |
|------|--------|----------|
| Root `install.sh` one-line bootstrap | LOCALLY VERIFIED | `bash -n`, ShellCheck clean; `tests/installer/run.sh` 30/30 through `bash <(…)` against a local HTTPS stand-in for GitHub; interactive `/dev/tty` prompts verified in a pty (transcript rendered as `assets/screenshots/installation.png`) |
| Pinned-key signature check, checksum, safe extraction | LOCALLY VERIFIED | tampered, truncated, unsigned, foreign-key and symlink archives refused; nothing installed by a refused run |
| Stable by default, release candidates only by explicit choice; no silent downgrade | LOCALLY VERIFIED | installer tests |
| Update / reinstall / repair / rollback / uninstall / purge / offline | LOCALLY VERIFIED (without systemd) | installer tests; systemd start and auto-switch-back not exercised here (no systemd in the sandbox) |
| Bundled protocol test engine (`shoes` 0.3.2, MIT) | LOCALLY VERIFIED | built from the checksum-pinned crate with glibc floor 2.31; interop tests pass with this build; linked at `/usr/lib/ivm/shoes` by the package installer |
| glibc 2.31 floor (cargo-zigbuild) | IMPLEMENTED | highest symbol GLIBC_2.30 for `ivm` and `shoes`; executed on Ubuntu 24.04 only |
| arm64 artifact | BLOCKED | no aarch64 Rust standard library or container registry reachable from this sandbox |
| `sudo ivm` header and submenus, `ivm setup`, terminal Telegram setup | LOCALLY VERIFIED (menu, header, wizard in a pty); Telegram setup BLOCKED (api.telegram.org unreachable) | `console::tests`, pty runs |
| README.md, README_FA.md, banners, screenshots | IMPLEMENTED | real lab captures (`tests/browser/readme-shots.mjs` with synthetic data) |
| Secret and privacy audit | DONE | `docs/PUBLIC-LAUNCH-AUDIT.md` |
| Rust gate | LOCALLY VERIFIED | 182 tests (185 with test-hooks) passed, clippy `-D warnings`, cargo-deny clean |
| Public installation from GitHub | NOT YET POSSIBLE | needs the public repository, the owner's release key pinned, and a published signed release |

Resource re-measurement with the glibc-2.31 release build (2026-12-19, same
container, 5 min each): 3 checks — 0.147 % avg CPU, 0.39 % peak (5 s),
35.8 MB RSS, 6 threads, 14 FDs; with 2,000 imported (untested)
configurations — 0.317 % avg, 1.19 % peak, 42.5 MB, 6 threads, 14 FDs,
1.5 MB DB + 4.0 MB WAL. Installer tests ran concurrently during part of the
first run.

## v1.0 product polish (2026-12-20, `claude/confident-faraday-k42pzj`)

Environment: this container (2 vCPU), Chromium via Playwright, debug builds, synthetic data
only (documentation address ranges, lab CA, throw-away access code).

| Area | Evidence | Result |
|---|---|---|
| Rust | `cargo fmt --check`, `cargo clippy --all-targets -D warnings`, `cargo test` | clean; 215 passed, 1 ignored (needs network namespaces) |
| Overview false-healthy | `tests/browser/overview.mjs`: waiting, inconclusive, unsupported, unknown, stale results; open incident; HTTP 500, invalid JSON, timeout, alerts 503, empty install | 27/27 |
| Browser suites | `tests/browser/run.sh` (dashboard 19, overview 27, perf 7, panels 18, monitoring 40, alerts 27, subs 37, login 29, server 23) | 227/227, exit 0 |
| Performance | `tests/browser/perf.mjs` with 300 route-mocked cards | first render 153 ms, refresh keeps DOM, heap 7.5 → 11.1 MB, scroll p95 16.8 ms, hidden tab schedules 0 frames |
| Widths/themes | 320/375/390/393/430/768/1024/1440 × dark/light × 9 pages | 144 renders, no overflow, no page errors |
| Upgrade rc.1 → current | rc.1 release binary creates state (feed, monitor, own sponsor card switched off, legacy 6-digit PIN); current binary starts on it | 7/7: code still signs in, feeds/configs/monitors/sponsor kept, INMAPP stays off, traffic API works |
| Upgrade rc.2 → current | same with the published rc.2 binary (checksum verified) and an 8-digit code | 7/7 |
| Installer lint | `shellcheck` 0.12.0 on `install.sh packaging/*.sh tests/installer/run.sh` | clean (was the cause of the failing CI installer job) |
| Recordings/screens | `docs/evidence/v1.0-polish/` | reviewed; defects found and fixed: hidden forms stayed visible under connection animations, loopback latency shown as "0 ms", duplicate import reported as success, Telegram pill said "Waiting" after pairing |

Simulated, not live: VPN panel (loopback PasarGuard-compatible fake), Telegram Bot API (loopback
fake, test-hooks build), subscription feeds (synthetic). Not verified here: WebKit/Safari, real
phones, systemd hosts, public ACME, live Telegram, live panels.

## Approved IVM-UI integration (v1.0.0-rc.3)

| Requirement | Result |
|---|---|
| Design matches IVM-UI.html at 320–1440 px, both themes | Side-by-side sheets in `docs/evidence/v1.0-ui/compare/` |
| No demo data, labels or artificial delays | Verified in dashboard.mjs ("no demo or sample content") and by review |
| Motion only after backend confirmation; reduced motion respected | Recordings in `docs/evidence/v1.0-ui/recordings/`; login and fx tests |
| Charts: ranges 6H–30D, gaps kept, spikes kept | monitor/resource/node history tests; `history_tests` |
| Overview bugs (false-healthy states) stay fixed | overview.mjs 27/27 |
| Browser suite | 248 checks, all passing (dashboard, overview, perf 300 cards, panels, monitoring, alerts, subs, login, server/network) |
| Rust | fmt, clippy `-D warnings`, 193 + 10 + 15 tests passing |
| Not verified here | Open Telegram on a physical iPhone Safari, live Telegram/panels, install on a real Ubuntu 22.04 host, owner signing |

## v1.0.4 (2026-12-21, `claude/confident-faraday-k42pzj`)

Ubuntu 24.04 amd64 container, Chromium, synthetic data and local servers only.

| Check | Result |
|-------|--------|
| `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings` | clean |
| `cargo test --locked` | 258 passed, 1 ignored |
| Browser suites (13, `tests/browser/`) | 436 of 436 checks; `perf` alone, because parallel load distorts its timing |
| Every page at 320, 375, 390, 430, 768, 1024 and 1440 px, dark and light, reduced motion (`layout.mjs`) | 29 of 29 (included above) |
| Pairing, heartbeat, repair and reconnect (`tests/agents/e2e.sh`) | 21 of 21 |
| ACME against Pebble (`tests/acme/pebble.sh`, test-hooks build) | 17 of 17 |
| Installer with a package signed by a throwaway key (`tests/installer/run.sh`) | 30 of 30 |
| Upgrade from the published v1.0.3 package (signature checked) | login code, monitors, subscription, configurations, sponsor choice and history kept |

Not tested: Safari/WebKit, real phones, live VPN panels, live Telegram
delivery, public Let's Encrypt, arm64 hosts.

## v1.0.5 (2026-12-22)

v1.0.4 plus the Telegram bot changes from pull request #30.

| Check | Result |
|-------|--------|
| `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings` | clean |
| `cargo test --locked` | 266 passed, 1 ignored |
| CI on `main` at `fc2e179` (tests, browser, installer, arm64 cross build) | 14 of 14 jobs |

The Telegram tests use a local fake Bot API. Not tested: live Telegram
delivery, Safari/WebKit, real phones, live VPN panels.

## v1.0.6 (2026-12-22)

Hotfix for panel access, certificates and server node pairing.

| Check | Result |
|-------|--------|
| `cargo test --locked` | 272 passed, 1 ignored |
| `tests/agents/trust.sh` (real Mother and node processes; own CA, Pebble CA, private CA, self-signed, expired; IP address and domain) | 42 of 42 |
| The same script with v1.0.5 | reproduces the reported `cert_untrusted` for IP address and domain |
| `tests/acme/pebble.sh` (issue, renew, roll back, failures) | 17 of 17 |
| `tests/agents/e2e.sh` | 21 of 21 |
| `tests/installer/systemd-containers.sh` (upgrade from the published v1.0.5, fresh install, port 443) | 29 of 29 each on Ubuntu 22.04 and 24.04 |

Debian 12 runs in CI. Not tested: a certificate from the public Let's Encrypt
service (needs a public address), a firewall or NAT in front of the server, real
SSH tunnels, live VPN panels, live Telegram delivery, arm64 hosts.

## v1.0.7 (2026-12-24)

State: **ready, waiting for the approval of the owner**. Scope and gates are in
[docs/V1.0.7-SCOPE.md](docs/V1.0.7-SCOPE.md); measurements are in
[docs/V1.0.7-RESOURCES.md](docs/V1.0.7-RESOURCES.md). Not executed, and not
claimed: 72-hour endurance (waived by the owner; 90 minutes were run), a real or virtual MikroTik router, arm64 hardware, live VPN panels, a public
certificate authority, live Telegram delivery, Safari.
