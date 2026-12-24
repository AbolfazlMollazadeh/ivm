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

### From 1.0.6 to 1.0.7

The database changes to a new schema once, at the first start. The installer
takes a backup before. Settings, history, panels, pairings and certificates
stay. Update the Mother first, then the nodes: older nodes keep working with
their existing monitors, and gain the network tools and the gateway check when
they are updated.

At the first start each server gets the standard monitors it does not already
have ([MONITORING.md](MONITORING.md#standard-monitors)). To prevent that, put
`default_monitors = false` under `[collection]` in `/etc/ivm/config.toml`
before the update. A monitor of a type that 1.0.7 does not run is paused and
kept with its history; see
[Retired types](MONITORING.md#retired-types).

To go back, restore the backup from before the update. 1.0.6 refuses the new
database rather than damaging it:

```bash
sudo ivm release rollback 1.0.6
sudo systemctl stop ivm
sudo ivm backup restore /var/lib/ivm/backups/pre-upgrade-<time>.ivmbak --yes
sudo systemctl start ivm
```

Measurements made after the update are not in that backup.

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

## Server nodes
On a node: `sudo ivm node status` (pairing, last heartbeat), `sudo ivm node
logs` (starts, failures, recoveries), `sudo ivm node repair` (ownership of the
pairing files, then restart) and `sudo ivm node leave` (forget the pairing;
remove the node on the Mother as well). A node is updated with the installer,
like the Mother.

## Troubleshooting
See [TROUBLESHOOTING.md](TROUBLESHOOTING.md).
