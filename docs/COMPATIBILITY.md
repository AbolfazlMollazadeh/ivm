# Compatibility matrix

Every row starts at PLANNED. A row advances only with evidence recorded in
ACCEPTANCE.md (spec P02, P04, V02, Q02). Verified count: panels **0 / 13**,
protocol families **0 / 9**, OS pairs **0 / 8**.

## Panels (Phase 4)

| ID | Target | Canonical upstream | Tested version | Auth | Fixture | Integration | Live | Next step |
|----|--------|--------------------|----------------|------|---------|-------------|------|-----------|
| T01 | X-UI | unresolved | - | - | - | - | - | Identify original project and release in scope |
| T02 | 3X-UI | unresolved | - | - | - | - | - | Map documented versions to metrics |
| T03 | MHSanaei/Sanaei | unresolved | - | - | - | - | - | Decide alias vs distinct variant |
| T04 | Rebecca | unresolved | - | - | - | - | - | Find canonical project and API |
| T05 | Pasarguard | unresolved | - | - | - | - | - | Aggregates and permissions model |
| T06 | Marzneshin | unresolved | - | - | - | - | - | Readable service and node fields |
| T07 | Marzban | unresolved | - | - | - | - | - | Active vs online user fields |
| T08 | Hiddify Manager | unresolved | - | - | - | - | - | API versions and auth |
| T09 | Remnawave | unresolved | - | - | - | - | - | Read scopes for traffic and users |
| T10 | Alireza X-UI | unresolved | - | - | - | - | - | Fork differences |
| T11 | S-UI | unresolved | - | - | - | - | - | Release and session flow |
| T12 | H-UI | unresolved | - | - | - | - | - | Metrics and units |
| T13 | Generic API Adapter | IVM | - | - | - | - | - | Declarative schema design |

## Protocol families (Phase 5)

| ID | Family | Variants | Runtime | Parse | Traffic proof | Status |
|----|--------|----------|---------|-------|---------------|--------|
| F01 | VLESS | - | - | - | - | PLANNED |
| F02 | VMess | - | - | - | - | PLANNED |
| F03 | Trojan | - | - | - | - | PLANNED |
| F04 | Shadowsocks | - | - | - | - | PLANNED |
| F05 | Hysteria2 | - | - | - | - | PLANNED |
| F06 | TUIC | - | - | - | - | PLANNED |
| F07 | WireGuard | - | - | - | - | PLANNED |
| F08 | SOCKS5 | - | - | - | - | PLANNED |
| F09 | HTTP(S) proxy | - | - | - | - | PLANNED |

## OS and architecture (Q02)

| OS | AMD64 | ARM64 |
|----|-------|-------|
| Ubuntu 22.04 | Planned (CI build and test configured) | Planned |
| Ubuntu 24.04 | Planned (local dev build and tests ran; not an install test) | Planned |
| Debian 12 | Planned | Planned |
| Debian 13 | Planned | Planned |
