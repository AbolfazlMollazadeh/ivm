# Configuration

`/etc/ivm/config.toml` holds what the engine needs before it can open its
database. Unknown keys are rejected; `sudo ivm diagnose` validates the file.
Everything else (checks, panels, subscriptions, thresholds, Telegram,
maintenance windows, sponsor) is stored in the database and edited in the
dashboard.

| Section | Key | Default | Meaning |
|---------|-----|---------|---------|
| observer | `id`, `label` | `mother`, `Mother server` | identity shown in the dashboard and alerts |
| paths | `state_dir` | `/var/lib/ivm` | database, keys (`keys/` 0700), certificates, backups |
| collection | `host_interval_secs` | 10 | server sampling interval, 1-3600 (`sudo ivm` → 10) |
| collection | `host_deadline_ms` | 2000 | per-sample deadline, shorter than the interval |
| collection | `default_monitors` | true | add the nine standard monitors once to this server and to each node; `false` adds none. Existing monitors are never changed |
| runtime | `max_inflight_light` | 4 | concurrent lightweight collector jobs |
| runtime | `shutdown_grace_ms` | 5000 | bound on graceful shutdown |
| logging | `level`, `format` | `info`, `text` | `IVM_LOG` overrides the level |
| web | `enabled`, `bind`, `port`, `public_host` | off | dashboard listener; Host/Origin must match `public_host` |
| web | `allowed_sources`, `allow_internet` | localhost | source CIDRs; `0.0.0.0/0` needs `allow_internet = true` |
| web | `panel_path` | empty (served at `/`) | secret URL segment (8-64 of `A-Z a-z 0-9 - _`); only `/<panel_path>/…` is served, everything else is 404. `sudo ivm web enable` generates one |
| web | `tls_mode`, `cert_path`, `key_path` | `lab` | `acme`, `import` or `lab` |

Use `sudo ivm web setup …` or the menu rather than editing `[web]` by hand.

## In the dashboard
* **Network › Manage checks** — targets (ICMP/TCP/DNS/HTTP/HTTPS), groups
  and per-target intervals. Internal addresses need explicit approval.
* **Panels** — Test & Connect, refresh interval, enable/disable, remove.
* **Subscriptions** — feeds (URL or pasted), refresh and test intervals,
  the test destination you control, approved internal ranges.
* **Alerts** — acknowledgement, silence, maintenance windows.
* **Settings** — Telegram, alert thresholds, sponsor card, system facts.

## Retention
Raw samples 7 days, 5-minute rollups 30 days, hourly rollups 365 days;
check, panel and configuration results 30 days; removed items keep history
until their retention ends.
