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

## Addendum: v1.0.7 (2026-12-24)

| Change | Review |
|---|---|
| Network tools: `GET/POST /api/v1/tools`, `/tools/{id}`, `/tools/{id}/cancel`, `/api/v1/routes` | Session, and CSRF for changes. The operator may enter a destination: the name is checked, resolved once, every address passes the same block list as monitors, and all packets go to the checked address. Private addresses are refused unless a running monitor of the same source uses them. Ten starts a minute per session, twenty per server, one run at a time per source, 75 seconds, fixed packet limits. No ports, ranges or free text. At most ten followed routes, one measurement per 30 minutes each. |
| Tools on nodes | The Mother sends the named fields of one tool. The node validates them again with its own address policy and limits. Unknown fields are refused. |
| `GET /api/v1/network`, `PUT /api/v1/network/link` | Session and CSRF; one number within fixed bounds. |
| MikroTik adapter | API over TLS only; plain API (8728) is not offered. Sends `/login` and ten `print` commands from a fixed list, checked before sending. The certificate is verified, or must be the one the operator pasted, or issued by it. Password sealed like other panel credentials; errors never repeat what was sent. The old sign-in of RouterOS before 6.43 (MD5 challenge) is answered only inside the verified TLS connection. 25 seconds and 4 MB per reading; the same backoff as other panels. |
| Dependency `md-5` | Used for that challenge only. |
| Standard monitors | Contact nine public services once a minute per server. `default_monitors = false` turns them off. |
| Migration 15 | Pauses monitors of retired types; deletes only results of a diagnosis page that no release had. |
| Certificate requests (ACME) | Own small HTTPS client: HTTPS only, verified roots, one connection per request. Verified against the Pebble test CA, including refusal, renewal and rollback. |
| SQLite | Built without extension loading, full-text and geographic indexes. |
| Dashboard | CSP unchanged. Names from routers, panels, feeds and nodes are escaped; the browser suites try markup in them. |

No new high or critical findings.

## Not covered
No external penetration test, no fuzzing campaign beyond the bounded
truncation tests, no live panel/feed/Telegram endpoints (see ACCEPTANCE.md).
