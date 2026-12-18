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
| PIN guessing, session theft, CSRF, forged proxy headers | Argon2id, persistent rate limits, opaque sessions, Origin/Host checks | Planned (Phase 2) |
| SSRF via panels, feeds, probes | Destination policy at resolve and connect time | Planned (Phases 3-5) |
| Malicious subscription feeds | Size/record limits, untrusted parsing, isolated workers | Planned (Phase 5) |
| Telegram spoofing / replay | Exact private sender+chat match, persisted update offset | Planned (Phase 6) |
| Compromised dependencies | Lockfile, `--locked` CI, small dependency set; SBOM and audit | Partial (SBOM Phase 8) |
| `unsafe` code | `unsafe_code = "forbid"` crate-wide | Implemented |
| Hidden telemetry | None exists; no outbound connections in Phase 1 | Implemented |
