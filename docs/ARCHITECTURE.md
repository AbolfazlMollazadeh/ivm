# IVM architecture

Status: Phase 1 foundation. This note records decisions and module
boundaries (spec E01, E02). It is updated when a boundary changes.

## Shape

One Rust package (`ivm`) producing one binary, `ivm`, used both as the engine
(`ivm run`, under `ivm.service` as the unprivileged `ivm` user) and as the
operator CLI. Crates are split only when compile time, testing or isolation
actually benefits (E02). Protocol workers (Phase 5) are the likely first split.

```
            +-------------------------- ivm run ---------------------------+
            |  app (wiring, startup/shutdown, signals)                      |
            |    runtime::Scheduler --FairGate--> jobs (bounded)            |
            |        linux::uptime  -> domain::Observation -> storage::Db   |
            |  logging (redacting, non-blocking, lossy) <- panic hook       |
            +---------------------------------------------------------------+
  ivm status / collect-once / init / config check  -> storage::Db (read-only for status)
```

## Modules

| Module    | Responsibility | Phase |
|-----------|----------------|-------|
| `domain`  | IDs, units, outcomes, missing reasons, freshness, observations. No I/O. | 1 |
| `config`  | TOML config with `deny_unknown_fields`, range validation, env validation (`IVM_CONFIG`, `IVM_LOG`). | 1 |
| `runtime` | Monotonic scheduling, fair admission (`FairGate`), coalescing, deadlines, generations, panic containment, bounded shutdown. | 1 |
| `linux`   | Host collectors. Phase 1: `/proc/uptime`, boot id, hostname. | 1, 3 |
| `storage` | SQLite (WAL, foreign keys, STRICT tables), versioned migrations, repositories. | 1+ |
| `secrets` | Master key file and XChaCha20-Poly1305 sealing of reversible secrets. | 1 |
| `redact`  | `SecretString` and pattern redaction for any outward text. | 1 |
| `logging` | `tracing` subscriber, redacting writer, lossy bounded queue, panic hook. | 1 |
| `cli`     | Commands. Root menu and bilingual prompts arrive in Phase 2. | 1, 2 |
| `probes`, `panels`, `subs`, `notify`, `web` | Not yet created. | 3-7 |

The domain module has no dependency on storage, web or transport. One set of
unit, outcome and reason names is shared by CLI, API and bot (E02).

## Runtime rules (E05)

* Slot `n` of a job is due at `start + offset + n * interval` (monotonic).
* A job never overlaps itself. A slot due while the job is **running** is
  counted as `coalesced`; a slot due while it is **waiting for admission** is
  counted as `expired`. The pending run executes the newest slot. No backlog.
* If the scheduler itself falls behind (stall, clock jump on a paused test
  clock), skipped slots are counted as `missed_slots` and not replayed.
* `FairGate` bounds concurrency and admits the waiter that was admitted least
  recently (ties: earliest arrival). Under overload this is round-robin.
  A FIFO semaphore was tried first; the saturation test showed it starved the
  third of three jobs (3 runs instead of ~10 in 30 s), so it was replaced.
* Deadline rule: completion **at or after** the deadline is `timed_out`.
  The run's generation is superseded under the same lock that
  `JobCtx::commit_if_current` holds, so a late result can never be committed.
* A panicking job is contained by its task and recorded as `panicked`.
* Shutdown: stop admission, cancel jobs, wait up to `shutdown_grace_ms`, then
  abort. The Tokio runtime is dropped with a 2 s bound so blocking threads
  cannot hold the process open.

## Storage

* `/var/lib/ivm/ivm.db`, mode 0600, WAL, `synchronous=NORMAL`, foreign keys.
* Each migration runs in one transaction with its `schema_migrations` row.
  A failing migration leaves the previous schema intact.
* A database newer than the binary is refused (`SchemaTooNew`) with the
  corrective action; `status` (read-only) refuses an outdated schema instead
  of migrating.
* Observations store either a value or a missing reason, never both, never
  neither (enforced by `CHECK`). `ok` outcomes always carry a value.
  The last good observation is queried separately from the latest attempt.

## Secrets

* `/var/lib/ivm/keys/master.key`: 32 random bytes from the OS RNG, file 0600,
  directory 0700, never overwritten, refused if group/other-readable.
* Records are sealed with XChaCha20-Poly1305; AAD binds key version, purpose
  and id, so a ciphertext cannot be moved to another record or purpose.
* The PIN verifier (Phase 2) is one-way (Argon2id) and stored separately.

## Exit codes

| Code | Meaning |
|------|---------|
| 0 | OK |
| 1 | Internal error (including work aborted after the shutdown grace) |
| 2 | Configuration, environment or usage error |
| 3 | Storage problem or not initialized |
| 4 | Degraded: data missing or stale |
| 5 | Master key missing, malformed or unsafe |

## Dependency policy

Every dependency must be maintained, permissively licensed or
AGPL-compatible, and justified. `Cargo.lock` is committed and CI builds with
`--locked`. Edition 2024 uses the MSRV-aware resolver, and `rust-version =
"1.85"` keeps the graph on 1.85-compatible releases; a metadata check showed no
locked package above 1.85. Current direct dependencies: clap, chacha20poly1305,
getrandom, regex, rusqlite (bundled SQLite), serde, serde_json, thiserror,
time, tokio, tokio-util, toml, tracing, tracing-appender, tracing-subscriber,
zeroize. SBOM generation is a Phase 8 deliverable.
