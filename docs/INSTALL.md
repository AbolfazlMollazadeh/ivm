# Installing IVM

## Requirements
* Linux with systemd: Ubuntu 22.04, Ubuntu 24.04 or Debian 12, amd64 or arm64.
* Root access, a correct clock, 100 MiB free under `/usr/local` and `/var/lib`.
* `sha256sum`, `openssl`, `useradd`, `install` (present on these systems).
* A package whose GLIBC requirement your OS meets. Release builds target
  GLIBC 2.31 (cargo-zigbuild), so one build serves Ubuntu 22.04/24.04 and
  Debian 12/13; the installer checks and refuses a mismatch.

## One-line installation (recommended)
```bash
bash <(curl -fsSL https://raw.githubusercontent.com/AbolfazlMollazadeh/ivm/main/install.sh)
```
The bootstrap installer detects the system, downloads the newest stable
release for your architecture from GitHub Releases, verifies `SHA256SUMS`
with the Ed25519 release key pinned inside the installer (never with a key
downloaded next to the release), checks the package hash, refuses archives
with links or unsafe paths, runs the package installer and checks the
service. Release candidates are installed only with `--prerelease` or an
interactive "yes". Run the same command again to update, reinstall,
repair, roll back or uninstall. Options: `--help`.

To read it first:
```bash
curl -fsSLo ivm-install.sh https://raw.githubusercontent.com/AbolfazlMollazadeh/ivm/main/install.sh
sudo bash ivm-install.sh --dry-run && sudo bash ivm-install.sh
```

Offline: download the tarball, `SHA256SUMS` and `SHA256SUMS.sig` on
another machine, copy them into one directory and run
`sudo bash ivm-install.sh --offline DIR`.

## From a signed release
1. Download for your architecture: `ivm-v<version>-linux-<arch>.tar.gz`,
   `SHA256SUMS`, `SHA256SUMS.sig` and `RELEASE-KEY.pub`. Compare the key's
   fingerprint with the one published in the repository README.
2. Verify, unpack, preview, install:
   ```sh
   openssl pkeyutl -verify -rawin -pubin -inkey RELEASE-KEY.pub -in SHA256SUMS -sigfile SHA256SUMS.sig
   sha256sum --ignore-missing -c SHA256SUMS
   tar -xzf ivm-v<version>-linux-amd64.tar.gz && cd ivm-v<version>-linux-amd64
   sudo ./install.sh --dry-run --trust-root ../RELEASE-KEY.pub
   sudo ./install.sh --trust-root ../RELEASE-KEY.pub
   ```
   The installer verifies the package signature and every file hash before
   changing anything, creates the unprivileged `ivm` user, installs the
   binary under `/usr/local/lib/ivm/releases/<version>` (linked from
   `/usr/local/bin/ivm`), `ivm.service` and the `ivm-renew.timer`, and
   starts the engine. No inbound port is opened until you enable the web
   panel. Updates keep the existing panel settings; an older panel can be
   moved to the automatic public setup with Web Panel › Quick Setup.

## Building a package yourself
On a build machine with Rust 1.89 or newer (build on the oldest OS you
will install on, because of GLIBC):
```sh
packaging/build-dev-package.sh        # development signature, for testing the path
# or, with your own Ed25519 key kept outside the repository:
packaging/build-release.sh --target amd64 --sign-key /secure/ivm-release.key
```

## After installing
* The installer and the `ivm` command line are English only (`--lang en` is still accepted).
* **Enable Web Panel? [Y/n]** configures the dashboard automatically: detected
  public IP, port 7780 (or the next free port), a random secret path, a
  ten-digit login code shown once, a local HTTPS certificate and access from
  all IP addresses. Later: `sudo ivm` › **Web Panel** › **Install Web Panel**, or
  `sudo ivm web enable`. IVM never changes your firewall; it tells you when
  ufw or firewalld blocks the port.
* Without questions, for a public IP address or a domain that points here:
  add `--host ADDRESS --yes` to the install command. IVM then requests a
  Let's Encrypt certificate, which needs port 80 to be reachable. If that fails
  it says why and keeps its own certificate; see
  [HTTPS and certificates](TROUBLESHOOTING.md#https-and-certificates).
* `sudo ivm` › Settings › Advanced Web Settings › **IP Restrictions** limits access to your networks
  or to localhost; **Certificate** switches to Let's Encrypt or an imported
  certificate.
* `sudo ivm auth reset` prints a new ten-digit login code once
  (`--custom` sets a password).
* Add checks, panels and subscriptions in the dashboard; set up Telegram in
  Settings.

Files: configuration `/etc/ivm/config.toml` (root:ivm 0640), data and keys
`/var/lib/ivm` (ivm:ivm, keys 0600), logs in the journal
(`journalctl -u ivm`).

## Upgrade, rollback, uninstall
* Upgrade: run the newer package's `install.sh`. It first writes and
  verifies a backup in `/var/lib/ivm/backups/` and stops if that fails.
* Rollback: `sudo ivm release rollback <version>` (or menu 5 › Roll Back).
* Uninstall: `sudo /usr/local/lib/ivm/uninstall.sh` keeps data;
  `--purge` also deletes `/var/lib/ivm` and `/etc/ivm` (the `sudo ivm` menu asks for confirmation first).
