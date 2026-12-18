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

All other requirement IDs (I01-I06, A01-A04, U01-U03, M01-M05, P01-P04,
T01-T13, V01-V04, F01-F09, N01-N05, Q01-Q07) are PLANNED.
