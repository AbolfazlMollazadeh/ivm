# IVM threat model

Scope: single-operator monitor on one Linux host (spec E06). Updated per phase.
"Status" says what exists today, not what is planned.

| Threat | Mitigation | Status |
|--------|------------|--------|
| Secrets in logs, panics, errors | Typed `SecretString` that never formats; regex redaction (bot tokens, URL userinfo, `key=`/`token=` pairs, bearer, UUIDs, share links, long blobs) on every log line and panic payload; synthetic canary tests | Implemented, fixture-tested |
| Secrets at rest | XChaCha20-Poly1305 with a separate machine-local key; AAD binds id/purpose/version; DB file 0600, key 0600/dir 0700 | Implemented, fixture-tested |
| Loss of the master key | Engine refuses to start (exit 5) instead of silently re-keying; backup/restore design keeps keys separate from archives (Phase 8) | Partial |
| Key rotation | Key version stored per record; rotation command | Planned (Phase 8) |
| Malformed configuration / environment | Unknown keys rejected; ranges validated; non-UTF-8 or relative `IVM_CONFIG`, unknown `IVM_LOG` rejected (exit 2) | Implemented, tested |
| Host exhaustion by IVM | Bounded admission, no overlap, no backlog, deadlines, lossy bounded log queue | Implemented, tested |
| Stuck stderr / journald | Logging goes through a bounded lossy queue on its own thread; panic hook never writes stderr directly | Implemented, tested with full and closed pipes |
| Failed migration / downgrade | Per-migration transaction; newer schema refused | Implemented, tested |
| Late results after timeout | Generation supersession under the commit lock | Implemented, tested |
| PIN guessing (1,000,000 values) | Restricted sources by default, separate Internet opt-in with warning, 5/source and 5/global per 15 min, 10 per 24 h, persisted, reserved before hashing; residual risk documented | Implemented, integration-tested |
| Offline verifier attack (stolen DB) | Argon2id m=19 MiB t=2 p=1 keyed with a separate pepper file; a DB alone cannot be brute-forced without the pepper | Implemented, fixture-tested; params need calibration on the reference host |
| Account-wide lockout of the owner | Root `ivm auth reset` works with the service stopped or running, clears the lockout, keeps audit history | Implemented, integration-tested |
| Session theft / fixation | Fresh random token per login, `__Host-` Secure HttpOnly SameSite=Strict cookie, hashed at rest, idle/absolute expiry, revoked by reset | Implemented, integration-tested |
| CSRF / cross-origin | Exact Origin check on mutations, CSRF header on logout, JSON-only, no CORS | Implemented, integration-tested |
| Forged proxy headers | Any Forwarded / X-Forwarded-* / X-Real-IP header is rejected; peer address from the socket only | Implemented, integration-tested |
| Host header attacks / DNS rebinding | Host must equal configured `public_host:port` | Implemented, integration-tested |
| Invalid certificates | Key match, SAN, validity checked before use; reload keeps the previous valid certificate; no bypass instructions | Implemented, fixture-tested |
| Tampered installer payload | Ed25519 signature over SHA256SUMS and per-file hashes verified before any change; fails closed | Implemented, tested locally (development trust root only) |
| SSRF via panels, feeds, probes | Destination policy at resolve and connect time | Planned (Phases 3-5) |
| Malicious subscription feeds | Size/record limits, untrusted parsing, isolated workers | Planned (Phase 5) |
| Telegram spoofing / replay | Exact private sender+chat match, persisted update offset | Planned (Phase 6) |
| Compromised dependencies | Lockfile, `--locked` CI, small dependency set; SBOM and audit | Partial (SBOM Phase 8) |
| `unsafe` code | `unsafe_code = "forbid"` crate-wide | Implemented |
| Hidden telemetry | None exists; no outbound connections in Phase 1 | Implemented |

## Network tools and routers (1.0.7)

| Threat | Control |
| --- | --- |
| A monitor or tool reaches cloud metadata | Link-local and metadata addresses, also written inside an IPv6 address, are refused after every name resolution, and the checked address is the one connected to, so a changed DNS answer does not help. Redirects are reported, never followed |
| A tool floods a destination | On request only, one at a time per source, ten starts a minute for each session, bounded packets, 75 seconds; there is no throughput test |
| A stolen session maps a private network with the tools | Private, loopback and shared addresses are refused after name resolution unless a running monitor of that source uses the destination; metadata addresses always. No ranges can be entered, and starts are limited |
| A compromised node reports false results | It can only answer its own open tasks and monitors, once; text is stripped of control characters, redacted and shortened. It cannot start work or read other nodes' data |
| A compromised Mother gives a node harmful work | The node validates every task itself, refuses the same addresses for every check, and accepts no commands |
| A compromised IVM changes a router | The recommended account may only read, from the address of IVM; the adapter has no command that writes |
| Someone between IVM and the router reads the password | TLS with a verified or explicitly trusted certificate; there is no switch to skip it and no plain API |
| A hostile router answers without end | Limits for words, rows, bytes and time of a reading |
| Configuration credentials leak through nodes | Configurations are tested on the Mother only; the node protocol has no field for them |
