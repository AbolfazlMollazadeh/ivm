# Continue: v1.0.0 remaining work

Branch `claude/confident-faraday-k42pzj`. Done: English-only CLI and automatic Let's Encrypt (Pebble 17/17), server nodes and agents (e2e 15/15), VPN-UI and removal of legacy X-UI from new connections, GeoIP (operator addresses, DNS lookup, signed updates), v1 UI (pause controls removed, gap bands), adapter route check (3X-UI v3 CSRF fix).

## Remaining
1. Test the rc.3 → 1.0.0 upgrade (`dist/rc3/` binary, 10-digit code) and rerun the rc.1 and rc.2 upgrades.
2. Full regression: fmt, clippy, cargo test, browser suite (`tests/browser/run.sh`), installer, Pebble, agents e2e.
3. CHANGELOG/README: nodes, VPN-UI, GeoIP updates, CLI, ACME.
4. Build unsigned artifacts: `packaging/build-release.sh --target amd64 --out DIR` (commit first) and push them to `release-staging/v1.0.0` (never main).
5. Open the PR to main (REST `gh api`). Do not merge.
6. Owner script `dist/ivm-v1.0.0-publish.sh`, modelled on `dist/ivm-rc3-publish.sh`: owner signs with the existing key, then tags and publishes.

## Blockers
- WebKit is not installed (Chromium only).
- No live panel reads; adapters were checked against upstream source only.
- PasarGuard node addresses: the API returns them only alongside node API keys, so the operator enters them.
