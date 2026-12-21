# Continue here: IVM v1.0.4

Branch `claude/confident-faraday-k42pzj`, based on `main` (v1.0.3) with PR #28
merged in. v1.0.4 is not tagged or released. The full requirements are the
owner's v1.0.4 brief.

## Done

- Node connection bug: `node.json` written by root is handed to the service
  account, unreadable credentials are reported instead of hidden, the first
  heartbeat follows within a second. `ivm node status|logs|repair`.
- Optional Telegram proxy (HTTP, HTTPS, SOCKS5, SOCKS5H) in dashboard and
  terminal; never falls back to a direct connection.
- Network page: summary, search, filters, table and phone rows, action menu,
  in-place editing, manual test, troubleshooting page.
- Nodes page: sections, cards, one-command pairing with real stages, waiting
  requests (show, replace, withdraw), rename, reconnect, connection log.
- Charts: axis labels, no dashed lines or halos, no false gaps.

## Next

1. Login, theme transition and motion; outline and glow audit; Connect Panel
   review; remaining chart pages.
2. READMEs with real screenshots, docs, changelogs, version 1.0.4.
3. Full test matrix, upgrade from v1.0.3, installer; pull request and CI.
4. Unsigned artifacts; the owner signs and publishes.

Synthetic data for screenshots: `tests/browser/demo-data.py`.
