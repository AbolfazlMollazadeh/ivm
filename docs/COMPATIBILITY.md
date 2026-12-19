# Compatibility matrix

Every row starts at PLANNED. A row advances only with evidence recorded in
ACCEPTANCE.md (spec P02, P04, V02, Q02). Live-verified count: panels
**0 / 13**, protocol families **0 / 9** (8 of 9 verified against independent
servers, WireGuard against a same-library responder), OS pairs **1 / 6**
locally (Ubuntu 24.04 amd64: build, tests, installer verification).

Panels: [PANEL-COMPATIBILITY.md](PANEL-COMPATIBILITY.md).
Protocols and import formats: [PROTOCOL-COMPATIBILITY.md](PROTOCOL-COMPATIBILITY.md).

## OS and architecture (Q02)

| OS | amd64 | arm64 |
|----|-------|-------|
| Ubuntu 22.04 | CI test job configured (not run since the billing block); release builds target its GLIBC 2.35 | CI cross build + QEMU job configured (not run) |
| Ubuntu 24.04 | Locally built, all tests and installer dry run/verification on this host | not built locally (no cross toolchain) |
| Debian 12 | CI container job configured (not run) | not built |

Local release build here needs GLIBC 2.39 (built on Ubuntu 24.04), so it
installs only on 24.04; the installer refuses older hosts. Published builds
must come from Ubuntu 22.04 (release workflow).
