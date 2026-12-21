# Troubleshooting
| Symptom | Check |
|---------|-------|
| `ivm status` exits 4 (degraded) | `sudo ivm diagnose`; `journalctl -u ivm -n 50`. Stale data means the engine stopped collecting. |
| Web panel unreachable | Source must be inside `--allow`; the firewall is not changed by IVM; `sudo ss -ltnp | grep ivm`. |
| Forgot the PIN or locked out | `sudo ivm auth reset` clears budgets and sets a new PIN. |
| Certificate renewal failing | `sudo ivm diagnose` shows ACME state; HTTP-01 needs port 80 reachable; `sudo ivm tls rollback` restores the previous pair. |
| Panel shows "refused by IVM policy" | Its address is private or loopback: approve the range (`POST /api/v1/settings/internal-ranges`) only if it is yours. |
| Subscription tests "waiting" | Approve a test destination you control on the Subscriptions page. |
| Configuration "unsupported" | The variant is not testable (gRPC, Hysteria2 obfs, WARP reserved bytes…); it is never shown as healthy. |
| Telegram "conflict" | Another client or a webhook receives the bot's updates; IVM will not take it over. |
| Telegram unreachable | The server needs outbound HTTPS to api.telegram.org, or a [proxy](TELEGRAM.md#proxy). Messages stay queued for 24 h. |
| Server node paired but offline | On the node: `sudo ivm node status`, then `sudo ivm node logs`. `sudo ivm node repair` returns the pairing files to the service account and restarts it. |
| Panel read "schema drift" or "unsupported version" | The panel's release answers differently from the documented contract IVM uses; report the panel name and version. |
| Panel shows a field as "not reported" | The panel or account does not expose it; IVM never substitutes zero. |
| WireGuard test "handshake failed" | Wrong keys or pre-shared key, UDP blocked, or the peer is down: there was no authenticated handshake response. |
| Dashboard shows "stale" or "offline" | The page lost the engine; it reconnects by itself. Check `systemctl status ivm`. |
| Upgrade stopped at "pre-upgrade backup" | Free disk space under `/var/lib/ivm`, then run the installer again. Nothing was changed. |

Infrastructure versus application failures: a CI job that shows "not
started because of account payments" is a GitHub billing state, not a test
failure.
