# Panel compatibility

IVM reads panels with **documented read-only operations only** (plus the
sign-in that issues a session or token). Each adapter has a fixed operation
allowlist (shown in the dashboard catalog), no redirects are followed,
answers are size- and time-limited, and private or loopback addresses need
the owner's approval. Fields a panel does not expose stay "not reported",
never zero, and each "online" count keeps the panel's own definition.

Status meanings: **Controlled** = adapter written from the upstream source
or documented API and tested against fixtures in that exact response shape;
**Live** = read from a real panel with authorized credentials. No panel is
live-verified yet.

| ID | Panel | Adapter | Sign-in | Metrics read | Online definition | Status |
|----|-------|---------|---------|--------------|-------------------|--------|
| T01 | X-UI (vaxilu) 0.3.x | `x-ui` | form session | inbound traffic, host CPU/memory, Xray state/version | not exposed | Controlled (tag 0.3.2 source). Existing connections only: no longer offered for new panels. 1.x rewrite not covered |
| T02 | 3X-UI | `3x-ui` | form session (2.x; v3 with CSRF token) or scoped API token (v3) | users by status, online, inbound traffic, host, Xray | connected now (online list) | Controlled |
| T03 | MHSanaei / Sanaei | `3x-ui` | as T02 | as T02 | as T02 | Alias of T02 |
| T04 | Rebecca | `rebecca` (Marzban path) | OAuth2 form or token | users by status, online, bandwidth, host, core, nodes | Rebecca online window | Controlled (Go source) |
| T05 | PasarGuard | `pasarguard` | OAuth2 form or token | users by status, online, bandwidth, host, nodes (names/status only; node addresses are entered by the operator, see note) | last 2 minutes | Controlled |
| T06 | Marzneshin | `marzneshin` | OAuth2 form or token | total, active, on hold, expired, limited, online, node health (sudo) | last 30 seconds | Controlled |
| T07 | Marzban | `marzban` | OAuth2 form or token | users by status, online (newer releases), bandwidth, host, core, nodes (sudo) | Marzban online window | Controlled |
| T08 | Hiddify Manager | `hiddify` | `Hiddify-API-Key` (admin UUID); address includes the admin proxy path | total users, online, host (super admin) | last 5 minutes | Controlled |
| T09 | Remnawave | `remnawave` | API token (Bearer) | users by status, online, memory, nodes | last 30 seconds | Controlled |
| T10 | Alireza X-UI | `alireza-x-ui` | form session | as T02 under `/xui/API/` | connected now | Controlled |
| T11 | S-UI | `s-ui` | API token (`Token` header, apiv2) | online count, CPU, memory, sing-box state | last 10-second stats cycle | Controlled |
| T12 | H-UI | `h-ui` | JSON sign-in or token | online now, Hysteria2 state/version, host CPU/memory | users online now | Controlled |
| T14 | VPN-UI (Sir-MmD/vpn-ui) | `vpn-ui` (3X-UI dialect) | form session only (API answers 404 without a session) | as T02 | connected now | Controlled (source read 2026-12-20; upstream identity inferred, see note) |
| T15 | MikroTik RouterOS v6 and v7 | `mikrotik` | read-only account over API-SSL (8729) | CPU, memory, storage, uptime, version, model, temperature, interfaces with speed, errors and drops, VPN connections and peers, PPP and Hotspot sessions, API response time | not a user panel: no user count | **Experimental**, mock-tested only; see [MIKROTIK.md](MIKROTIK.md) |
| T13 | Generic REST | `generic` | token (Bearer or named header) | reviewed JSON Pointer mapping over ≤4 GET paths | as declared | Controlled |

PasarGuard node addresses: `api/nodes/simple` returns id, name, status and
core only. The endpoints that include `address` (`api/nodes`, `api/node/{id}`)
also return each node's `api_key` and `server_ca`, so IVM does not call them.
Operators can enter a node's address on its page (Node location); IVM uses it
only for the offline country lookup and never connects to it.

VPN-UI note: several projects use the name. IVM's adapter targets Sir-MmD/vpn-ui,
which describes itself as an enhanced 3X-UI 2.9.3 and keeps its `panel/api`
routes. An unrelated OpenVPN panel also named VPN UI is not supported.

Route check against current upstream sources (2026-12-20): every adapter's
paths were compared with the routers on each project's default branch.
All matched except 3X-UI main (module `mhsanaei/3x-ui/v3`), whose sign-in now
requires the public `GET csrf-token` value in `X-CSRF-Token` and whose online
list moved to `POST panel/api/clients/onlines`. IVM now does both, and falls
back to the 2.x behaviour when those routes are absent. Rebecca's source now
lives on its `master` branch (Go); the Marzban-compatible routes are unchanged.

Upstream revisions read: PasarGuard 2b75db1 (2026-11-03), Marzneshin d3b25e2
(2025-10-03), Rebecca adbb0f9 (2026-12-17), Remnawave 6853666 (2026-11-14),
Hiddify Panel 256a7aa (2026-12-16), S-UI 83b8ee7 (2026-12-19), H-UI 05f51b4
(2026-11-07), X-UI tag 0.3.2.

## Not counted as separate engines
MHSanaei is the 3X-UI maintainer (alias). Rebecca keeps Marzban's admin API
and shares its code path with a flavor. PasarGuard and Marzneshin descend
from Marzban but have different APIs and their own adapters.

## Investigated, not implemented
V2Board, XBoard and SSPanel-UIM are subscription/billing front ends rather
than node panels; their admin APIs expose orders and users, not node
health, and no authorized monitoring contract was identified. Use the
generic adapter with a reviewed mapping if needed.

## What a live verification needs
A read-only (or least-privilege) account on a panel you own, the panel's
release number, and a successful Test & Connect; the result is recorded per
release line.
