# Configuration

`/etc/ivm/config.toml` holds what the engine needs before it can open its
database. Unknown keys are rejected; `sudo ivm diagnose` validates the file.
Everything else (checks, panels, subscriptions, thresholds, Telegram,
maintenance windows) is stored in the database and edited in the
dashboard.

| Section | Key | Default | Meaning |
|---------|-----|---------|---------|
| observer | `id`, `label` | `mother`, `Mother server` | identity shown in the dashboard and alerts |
| paths | `state_dir` | `/var/lib/ivm` | database, keys (`keys/` 0700), certificates, backups |
| collection | `host_interval_secs` | 10 | server sampling interval, 1-3600 (`sudo ivm` → 10) |
| collection | `host_deadline_ms` | 2000 | per-sample deadline, shorter than the interval |
| runtime | `max_inflight_light` | 4 | concurrent lightweight collector jobs |
| runtime | `shutdown_grace_ms` | 5000 | bound on graceful shutdown |
| logging | `level`, `format` | `info`, `text` | `IVM_LOG` overrides the level |
| web | `enabled`, `bind`, `port`, `public_host` | off | dashboard listener; Host/Origin must match `public_host` |
| web | `allowed_sources`, `allow_internet` | localhost | source CIDRs; `0.0.0.0/0` needs `allow_internet = true` |
| web | `panel_path` | empty (served at `/`) | secret URL segment (8-64 of `A-Z a-z 0-9 - _`); only `/<panel_path>/…` is served, everything else is 404. `sudo ivm web enable` generates one |
| web | `tls_mode`, `cert_path`, `key_path` | `lab` | `acme`, `import` or `lab` |

Use `sudo ivm web setup …` or the menu rather than editing `[web]` by hand.

## In the dashboard
* **Network** — monitors (ping, TCP, UDP, DNS, HTTP, HTTPS, TLS, QUIC) with
  their source server and interval. Internal addresses need explicit approval.
* **VPN Panels** — connect, test, refresh interval, turn off, remove.
* **Subscriptions** — links or pasted configurations, refresh and test
  intervals, approved internal ranges.
* **Alerts** — mark as seen, mute for one hour.
* **Telegram** — bot, language, daily summary, proxy.
* **Settings** — theme, time zone, access code, backup, alert pauses during
  maintenance; under *Advanced settings*: alert limits, the website used to
  test VPN configurations, countries of nodes.

### Sponsor and project links

Settings, **About IVM** can show who supports your installation. Nothing is
shown until you fill it in; no example, address or endorsement is built in.

1. Open *Settings*, *About IVM*, *Edit links*.
2. Enter a name. Text, link and logo are optional. Links must begin with
   `https://`; a logo is a PNG, JPEG or WebP up to 64 KB and is stored in IVM.
3. Turn on *Show the sponsor* and save.

*INMAPP link* in the same dialog shows or hides the small link to the Telegram
channel of the project. Both links open only when someone clicks them. The
dashboard never contacts them and counts nothing. Settings from earlier
versions are used again.

## Retention
Raw samples 7 days, 5-minute rollups 30 days, hourly rollups 365 days;
check, panel and configuration results 30 days; removed items keep history
until their retention ends.
