# Operating IVM

## Install
1. Download the release archive and its signature from a trusted source.
2. `tar xzf ivm-<version>-linux-<arch>.tar.gz && cd ivm-<version>-linux-<arch>`
3. Preview: `sudo ./install.sh --dry-run --trust-root <trusted-root.pub>`
4. Install: `sudo ./install.sh --trust-root <trusted-root.pub>`
   The installer verifies the signature and every file hash before changing
   anything, creates the `ivm` system user, installs `ivm.service` and the
   hourly `ivm-renew.timer`, and starts the engine (no web listener yet).
5. Web panel (optional): `sudo ivm menu` → 1, or
   `sudo ivm web setup --bind <ip> --port 8443 --public-host <ip-or-name> --allow <cidr> --tls acme --agree-tos --yes`
6. Access PIN: `sudo ivm auth reset` (six digits, entered in a terminal only).

Supported: Ubuntu 22.04/24.04 and Debian 12, amd64 and arm64 (glibc ≥ 2.34).

## Upgrade
Run the newer package's `install.sh` the same way. Before changing anything it
writes and verifies `/var/lib/ivm/backups/pre-upgrade-<time>.ivmbak`; if that
fails, nothing is installed. Database migrations run forward at the next start.

## Roll back
`sudo ivm release list` then `sudo ivm release rollback <version>` switches the
installed release atomically and restarts the service. If the older release
cannot open the newer database, stop the service and restore the pre-upgrade
backup: `sudo systemctl stop ivm && sudo ivm backup restore <file> --yes`.

## Backup and restore
* `sudo ivm backup create [--out FILE]` — consistent database snapshot,
  configuration, keys and web certificate in one 0600 file. **It contains the
  master key: store it like the key.**
* `sudo ivm backup verify FILE` — checks every SHA-256 without restoring.
* `sudo systemctl stop ivm && sudo ivm backup restore FILE --yes` — verifies
  first, refuses while the service runs or if the backup's schema is newer,
  keeps replaced files as `*.pre-restore`, keeps file owners.

## Uninstall
`sudo /usr/local/lib/ivm/uninstall.sh` keeps data; add `--purge` to delete
`/var/lib/ivm` and `/etc/ivm`.

## Troubleshooting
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
| Telegram unreachable | The server needs outbound HTTPS to api.telegram.org. Messages stay queued for 24 h. |
