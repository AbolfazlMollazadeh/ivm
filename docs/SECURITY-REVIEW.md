# Security review (Phase 8)

Scope: the source on `phase-8/completion`, its locked dependency graph and
the installer. Method: code review of trust boundaries, automated
`cargo-deny` (RustSec, licenses, sources), tests listed in ACCEPTANCE.md.

## Findings and actions
| # | Finding | Severity | Action |
|---|---------|----------|--------|
| 1 | `hickory-proto` 0.24: 11 RustSec advisories (panics, amplification, O(n²) encoding; DNSSEC items not used) | High for a probe parsing hostile replies | **Fixed**: replaced by a bounded in-house DNS codec (`src/probes/dns.rs`) with hostile-input tests |
| 2 | `rustls-pemfile` unmaintained (RUSTSEC-2025-0134) | Low | **Fixed**: `rustls-pki-types` PEM decoding |
| 3 | Panel connections allowed loopback/private targets without approval (V04) | Medium (SSRF toward local services) | **Fixed**: same policy as feeds and proxies; test proves nothing is sent |
| 4 | Bundled SQLite CVE-2026-119375 (RUSTSEC-2026-0459) | Low: needs a crafted db+wal pair in IVM's private state dir; restore drops -wal | **Fixed**: owner approved MSRV 1.89; rusqlite 0.44 bundles SQLite ≥ 3.54 |
| 5 | `time` RFC 2822 parsing DoS (RUSTSEC-2026-0009) | Not reachable (IVM never parses RFC 2822) | **Fixed**: time 0.3.55 |
| 6 | Status snapshot reported clock skew for a sample committed mid-read | Low (false "degraded") | **Fixed** |
| 7 | Dashboard session-expiry events from page scripts were ignored | Low (stale page after expiry) | **Fixed** |
| 8 | `curve25519-dalek` 4.1.3 AVX-512 backend miscomputes scalar multiplication (RUSTSEC-2026-0620); pulled in by boringtun 0.7 for WireGuard | Not reachable: 4.x selects AVX-512 only on nightly; IVM builds on stable and `.cargo/config.toml` forces the serial backend | **Accepted with documented ignore** in `deny.toml`; no 4.x fix exists. Remove when boringtun moves to curve25519-dalek ≥ 5.1. Residual risk: a third party rebuilding on nightly with its own RUSTFLAGS overriding the config |
| 9 | WireGuard tester could fall back to a direct route | Design check | **Not possible**: the in-tunnel HTTPS request runs over a userspace smoltcp socket whose only egress is the boringtun session; tests prove failed tunnels never reach the destination |

## Controls verified by tests
* All `/api/v1` handlers that take a session require it; mutations require
  CSRF, Origin and Host checks; JSON content type; body limit (web tests).
* Secrets sealed with XChaCha20-Poly1305: panel credentials, subscription
  URLs and configuration material, Telegram token, ACME account. Tests scan
  the database file for plaintext (panels, subscriptions).
* No secrets in logs, API responses or alert texts (browser and unit tests
  search for synthetic secrets).
* Panel access is read-only by construction (per-adapter operation
  allowlist, refused before sending); generic mappings are GET-only.
* Protocol workers: one route, no direct outbound, prlimit, parent-death
  kill, private temp dir, orphan reaping; broken tunnels fail closed.
* Telegram: exact private chat and sender, no forwarded/edited/stale
  commands, no webhook takeover, read-only commands.
* Project code: `unsafe_code = "forbid"`.

## Addendum: v1.0 product polish (2026-12-20)

| Change | Review |
|---|---|
| `GET /api/v1/traffic?range=` | Session required; read-only; range is an allow-listed enum; returns aggregated rates only. |
| `POST /api/v1/targets/{id}/first` | Session + CSRF; runs once, only while the monitor has no result (409 otherwise), so it cannot be used to generate traffic beyond the normal schedule; same address policy as scheduled checks. |
| Telegram API override | Only in builds with the `test-hooks` feature, only for `https://127.0.0.1:` URLs; release builds do not contain it. Used for the loopback pairing recording. |

No new high or critical findings.

## Addendum: approved IVM-UI integration (2026-12-20)

| Change | Review |
|---|---|
| `GET /api/v1/targets/{id}/history`, `GET /api/v1/server/history` | Session required; read-only; `range` and `res` are allow-listed enums; unknown target id → 404; return stored aggregates only (no hosts beyond what the monitor list already shows). |
| `POST /api/v1/auth/code` | Session + CSRF; `deny_unknown_fields`; current code verified (401 `invalid_pin`) under the login rate limiter (429); weak codes refused (422); success revokes every session; codes are never logged or echoed. |
| `POST /api/v1/backup` | Session + CSRF; writes only to the configured backup directory; returns the file name and directory, never contents; one per 60 s (429). |
| Sign-in | Access code field is `type=password` (no digits shown); same login endpoint, limiter and cookie flags. |
| Prototype code | Demo data, "Live demo" labels, the demo code hint and artificial delays were not imported; CSP stays `script-src 'self'; style-src 'self'` (no inline styles). |

No new high or critical findings.

## Addendum: v1.0.7 (2026-12-23)

| Change | Review |
|---|---|
| `POST /api/v1/diagnose`, `GET /api/v1/diagnose/{id}` | Session + CSRF; accepts a kind and the number of something that already exists, never an address; one at a time per server, at most five waiting, 90 seconds. |
| Diagnosis on nodes | The Mother sends the number of a monitor the node already runs. The node applies its own address policy again. |
| Diagnosis of configurations | On the Mother only. Reports leave out server address, path, user ID, keys and passwords (`src/diagnose/config.rs`, test `a_report_never_contains_a_secret`). |
| Certificate requests (ACME) | Own small HTTPS client: HTTPS only, verified roots, one connection per request. Verified against the Pebble test CA, including refusal, renewal and rollback. |
| Single tools: `GET/POST /api/v1/tools`, `POST /api/v1/diagnose/{id}/cancel`, `GET /api/v1/runs` | Session, and CSRF for changes. The operator may enter a public destination, so this is the one place that accepts an address: names are checked before use, every resolved address passes the same block list as monitors, and the checked address is the one connected to. An address inside a private network is refused unless a running monitor of the same source already uses that destination. Ten starts per minute for a session and twenty for the server, one run at a time per source, 75 seconds, fixed limits for packets and attempts. No port ranges, address ranges or free text. |
| Tools on nodes | The Mother sends the named fields of one tool. The node validates them again, applies its own address policy with its own monitors, and has its own limit. Unknown fields are refused. While an operator tests from a node, it reports every 10 instead of 30 seconds for three minutes. |
| `GET /api/v1/charts` | Session; ranges are a fixed list; unknown monitors, links, panels and nodes answer 404; at most 300 values per line; read only. |
| Sponsor and INMAPP link in Settings | Shown only when the operator filled it in. HTTPS links only, a raster logo up to 64 KB served from IVM itself, no request to the linked page. |
| SQLite | Built without extension loading, full-text and geographic indexes. |
| Removed | Benchmarks, load test, default monitors and free text dialogues: the only features that could send large traffic. |
| Dashboard | CSP unchanged. Names from panels, feeds and nodes are escaped; the browser suites try markup in them. |

No new high or critical findings.

## Not covered
No external penetration test, no fuzzing campaign beyond the bounded
truncation tests, no live panel/feed/Telegram endpoints (see ACCEPTANCE.md).
