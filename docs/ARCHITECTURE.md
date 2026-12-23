# IVM architecture

This note records decisions and module boundaries (spec E01, E02). It is updated when a boundary changes.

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
| `cli`, `menu`, `cli_i18n` | Commands, bilingual root menu (`sudo ivm`), recovery. | 1, 2 |
| `ops`     | Privileged operator actions: PIN reset, TLS, web setup, systemd, local HTTPS check. Never runs in the HTTP process. | 2 |
| `auth`    | PIN normalization/policy, Argon2id verifier with pepper, persistent rate limits, opaque sessions, CSRF. | 2 |
| `tls`     | Certificate load/verify (SAN, validity, key match), restricted lab CA, hot reload keeping the previous certificate. | 2 |
| `web`     | HTTPS listener (source allowlist before TLS, connection and handshake bounds), request guard, API, bundled UI. | 2 |
| `linux::host` | CPU, load, memory, swap, filesystems (statvfs via rustix), block I/O, interfaces, PSI with counter baselines. | 3 |
| `history` | Series dictionary, raw samples, 5-min/hourly rollups with counts, retention, range queries, availability/coverage. | 3 |
| `probes`  | The probe engine: 17 monitor types over shared DNS, TLS (rustls, OS trust store) and QUIC code, route tracing and transfers. Every result has an outcome, a layer and a reason. | 3, 1.0.7 |
| `targets`, `jobs` | Approved targets, schedule history, per-slot results; host metrics, maintenance and check dispatch. | 3 |
| `checks`  | One scheduler for the Mother and nodes: fixed place in the interval, at most 8 in flight, less often when not measurable. | 1.0.7 |
| `quality` | Loss with its range, baselines, degradation, monitor states. | 1.0.7 |
| `autopsy` | Failing layer, supporting evidence, likely causes with confidence, next steps. | 1.0.7 |
| `diagnose` | Diagnoses on request: route, MTU, DNS, server name, address families, load. Queue per source, results from nodes. | 1.0.7 |
| `provision` | Default monitors for nodes and the ledger that protects manual changes. | 1.0.7 |
| `incidents` | Rules, grouping under a server-wide cause, alert profile, outbox. | 4, 1.0.7 |
| `agents`, `node` | Pairing, reports and work lists of server nodes; features are negotiated by release. | 1.0+ |
| `bench`   | Opt-in benchmarks of configurations through the test tunnel, on the Mother only. | 1.0.7 |
| `analysis` | Capacity (sustained/spike/insufficient) and diagnosis rules with confidence. | 3 |
| `panels`, `subs`, `proxytest`, `telegram` | Panel adapters, subscriptions, tests through a configuration, the bot. | 4-6 |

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
"1.89"` (raised from 1.85 with owner approval to take the SQLite and `time`
security fixes) keeps the graph on 1.89-compatible releases. Current direct dependencies: clap, chacha20poly1305,
getrandom, regex, rusqlite (bundled SQLite), serde, serde_json, thiserror,
time, tokio, tokio-util, toml, tracing, tracing-appender, tracing-subscriber,
zeroize. SBOM generation is a Phase 8 deliverable.

## Web access (Phase 2)

* One process: the web listener runs inside `ivm run` when `web.enabled`.
  A bind or certificate failure is logged and the engine keeps monitoring.
  The PIN reset and all host changes run in the root CLI, not in the HTTP
  process; the engine notices a reset through the verifier generation.
* Accept loop: peer checked against `web.allowed_sources` (IPv4-mapped IPv6
  normalized) **before** the TLS handshake; at most 64 connections; 10 s
  handshake and header timeouts; HTTP/1.1 only. Plaintext on this port only gets a
  redirect to HTTPS. A separate, time-limited HTTP listener exists only while the
  operator has switched on `ivm web http` (127.0.0.1 unless confirmed public).
* Guard on every request: forwarded headers rejected (no proxy trust),
  `Host` must equal `public_host:port`, non-GET requests need the exact
  `Origin` and `application/json`, 8 KiB body limit, strict CSP, `no-store`,
  HSTS, no CORS headers.
* Login: budgets reserved atomically in SQLite (`BEGIN IMMEDIATE`) before
  any hashing; malformed input counts; one Argon2id hash at a time; the
  session is issued only if the verifier generation is unchanged.
* Sessions: 256-bit random token in a `__Host-` cookie (Secure, HttpOnly,
  SameSite=Strict); only SHA-256 hashes stored; 30 min idle, 8 h absolute,
  at most 5 active. The CSRF token is derived from the session token so a
  reloaded page can obtain it from `/api/v1/session`.
* Live updates use bounded polling (10 s) instead of a stream; every poll
  re-validates the session, so revocation applies on the next request.

## Open decisions recorded in Phase 2

| Decision | Current choice | Why / next step |
|----------|----------------|-----------------|
| rustls crypto provider | `ring` (deprecated upstream in favour of `aws-lc-rs` for post-quantum key exchange) | `aws-lc-rs` needs CMake and a C toolchain on build hosts. Re-evaluate in Phase 8. |
| Release build host / libc | Not decided | A build on Ubuntu 24.04 needs GLIBC 2.39 and is refused on Ubuntu 22.04 (2.35) and Debian 12 (2.36). Build releases on the oldest target or use musl. Phase 8. |
| ACME (Let's Encrypt) | **Not implemented** | Import and restricted lab CA work. ACME needs a reviewed client crate, a public test host and staging runs (I05). Next Phase 2 follow-up. |
| Event stream | Polling | Spec allows bounded polling (E04). |
| Ubuntu 22.04 systemd | No `RestartSteps` | systemd 249 lacks it; bounded by `StartLimitBurst=5` in 300 s instead. |
