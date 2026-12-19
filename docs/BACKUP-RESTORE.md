# Backup and restore

A backup is one file (mode 0600) with a consistent database snapshot
(`VACUUM INTO`), the configuration, the keys and the web certificate. Every
entry carries a SHA-256; the file starts with `IVM-BACKUP-1`.

**It contains the master key.** Anyone with the file can decrypt the stored
panel credentials, feed URLs and Telegram token. Keep it like the key.

| Task | Command |
|------|---------|
| Create | `sudo ivm backup create [--out FILE]` (default `/var/lib/ivm/backups/ivm-<time>.ivmbak`) |
| Verify | `sudo ivm backup verify FILE` — checks every hash, changes nothing |
| Restore | `sudo systemctl stop ivm && sudo ivm backup restore FILE --yes && sudo systemctl start ivm` |
| Menu | `sudo ivm` → 7 |

Restore verifies the whole file first, refuses while `ivm.service` runs or
when the backup's database schema is newer than this binary, drops stale
`-wal`/`-shm` files, keeps every replaced file as `*.pre-restore`, and keeps
the original owners and modes.

## Upgrades
The installer creates and verifies `pre-upgrade-<time>.ivmbak` before it
changes anything; if that fails, nothing is installed. To undo an upgrade:
`sudo ivm release rollback <previous>`; if the older binary cannot open the
migrated database, restore the pre-upgrade backup as above.

## Evidence
Unit tests cover create/verify/restore, tampering, newer-schema refusal and
owner/mode preservation (`src/backup.rs`); the CI installer job exercises a
real upgrade with a pre-upgrade backup (not run since the GitHub billing
block — see ACCEPTANCE.md).
