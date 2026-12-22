#!/bin/sh
# IVM installer (local package). Run from an unpacked package directory:
#
#   sudo ./install.sh --trust-root /path/to/TRUSTED-KEY.pub
#
# The trust root must come from a channel you trust independently of the
# package (for development builds: the DEV-TRUST-ROOT.pub you generated).
# The installer verifies the Ed25519 signature on SHA256SUMS and every file
# hash BEFORE installing anything, and fails closed on any mismatch.
#
# Options:
#   --trust-root FILE   public key used to verify SHA256SUMS.sig (required)
#   --skip-systemd      install files and user only; do not enable/start the
#                       service (for hosts or containers without systemd)
#   --dry-run           run preflight and verification, change nothing
set -eu

PKG=$(cd "$(dirname "$0")" && pwd)
PREFIX=/usr/local/lib/ivm
BIN_LINK=/usr/local/bin/ivm
ETC=/etc/ivm
STATE=/var/lib/ivm
UNIT=/etc/systemd/system/ivm.service
TRUST=""
SKIP_SYSTEMD=0
DRY=0

say() { printf '%s\n' "$*"; }
die() { printf 'ivm-install: %s\n' "$*" >&2; exit 1; }

while [ $# -gt 0 ]; do
  case "$1" in
    --trust-root) TRUST=${2:-}; shift 2 ;;
    --skip-systemd) SKIP_SYSTEMD=1; shift ;;
    --dry-run) DRY=1; shift ;;
    *) die "unknown option: $1" ;;
  esac
done

# ------------------------------------------------------------- preflight
[ "$(id -u)" -eq 0 ] || die "run as root (sudo ./install.sh ...)"
[ -n "$TRUST" ] || die "--trust-root is required; refusing to install unverified files"
[ -f "$TRUST" ] || die "trust root $TRUST not found"
for c in sha256sum openssl useradd install; do
  command -v "$c" >/dev/null 2>&1 || die "required command missing: $c"
done

# shellcheck source=/dev/null
. /etc/os-release 2>/dev/null || die "cannot read /etc/os-release"
case "${ID:-}:${VERSION_ID:-}" in
  ubuntu:22.04|ubuntu:24.04|debian:12|debian:13) say "OS: $PRETTY_NAME (supported target)" ;;
  *) say "WARNING: $PRETTY_NAME is not a supported target (Ubuntu 22.04/24.04, Debian 12/13). Continuing." ;;
esac

VERSION=$(sed -n 's/.*"version": "\(.*\)".*/\1/p' "$PKG/manifest.json")
PKG_ARCH=$(sed -n 's/.*"arch": "\(.*\)".*/\1/p' "$PKG/manifest.json")
NEED_GLIBC=$(sed -n 's/.*"glibc_min": "\(.*\)".*/\1/p' "$PKG/manifest.json")
HOST_ARCH=$(uname -m)
[ "$PKG_ARCH" = "$HOST_ARCH" ] || die "package is for $PKG_ARCH but this host is $HOST_ARCH; use the matching package"

HOST_GLIBC=$(ldd --version 2>/dev/null | head -1 | grep -o '[0-9]\+\.[0-9]\+$' || true)
if [ -n "$NEED_GLIBC" ] && [ "$NEED_GLIBC" != "unknown" ] && [ -n "$HOST_GLIBC" ]; then
  lowest=$(printf '%s\n%s\n' "$NEED_GLIBC" "$HOST_GLIBC" | sort -V | head -1)
  [ "$lowest" = "$NEED_GLIBC" ] || die "binary needs GLIBC $NEED_GLIBC but host has $HOST_GLIBC; use a build for this OS (IVM never upgrades the host GLIBC)"
  say "GLIBC: host $HOST_GLIBC >= required $NEED_GLIBC"
fi

if [ "$SKIP_SYSTEMD" -eq 0 ]; then
  [ -d /run/systemd/system ] || die "systemd is not running; use --skip-systemd and supervise 'ivm run' yourself"
fi

YEAR=$(date -u +%Y)
[ "$YEAR" -ge 2025 ] || die "system clock looks wrong ($(date -u)); fix time before installing (certificates depend on it)"

for d in /usr/local /var/lib; do
  free=$(df -Pk "$d" | awk 'NR==2 {print $4}')
  [ "$free" -ge 102400 ] || die "less than 100 MiB free on $d"
done

if [ -e "$PREFIX/current" ]; then
  say "Existing installation: $(readlink "$PREFIX/current"); configuration and data will be preserved."
fi

# ---------------------------------------------- verify before installing
say "Verifying package signature with $TRUST"
openssl pkeyutl -verify -rawin -pubin -inkey "$TRUST" -in "$PKG/SHA256SUMS" -sigfile "$PKG/SHA256SUMS.sig" >/dev/null 2>&1 \
  || die "SIGNATURE VERIFICATION FAILED. Nothing was installed."
( cd "$PKG" && sha256sum --strict -c SHA256SUMS >/dev/null ) || die "FILE HASH MISMATCH. Nothing was installed."
say "Signature and hashes OK (version $VERSION, $PKG_ARCH)."
if grep -q '"channel": "development"' "$PKG/manifest.json"; then
  say "NOTE: this is a DEVELOPMENT package signed by a development trust root, not a published release."
fi

if [ "$DRY" -eq 1 ]; then
  say "Dry run: preflight and verification passed. No changes made."
  exit 0
fi

# ------------------------------------------------------------- backup
# An upgrade never starts without a verified backup of the existing data
# (database, configuration, keys, certificate). Restore with
# `ivm backup restore <file>`; roll back the binary with `ivm release rollback`.
if [ -x "$BIN_LINK" ] && [ -f "$ETC/config.toml" ] && [ -d "$STATE" ]; then
  install -d -m 0700 "$STATE/backups"
  BK="$STATE/backups/pre-upgrade-$(date -u +%Y%m%dT%H%M%SZ)-$$.ivmbak"
  if "$BIN_LINK" --config "$ETC/config.toml" backup create --out "$BK" >/dev/null 2>&1 \
     && "$BIN_LINK" --config "$ETC/config.toml" backup verify "$BK" >/dev/null 2>&1; then
    say "Pre-upgrade backup: $BK"
  elif ! "$BIN_LINK" --help 2>/dev/null | grep -q '^  backup'; then
    say "The installed IVM predates backups; continuing without a pre-upgrade backup"
  else
    die "Pre-upgrade backup failed. Nothing was installed."
  fi
fi

# ------------------------------------------------------------- install
if ! id ivm >/dev/null 2>&1; then
  useradd --system --home-dir "$STATE" --no-create-home --shell /usr/sbin/nologin ivm
  say "Created system user ivm"
fi

REL="$PREFIX/releases/$VERSION"
install -d -m 0755 "$PREFIX" "$PREFIX/releases"
rm -rf "$REL.new"
install -d -m 0755 "$REL.new"
install -m 0755 "$PKG/ivm" "$REL.new/ivm"
install -m 0644 "$PKG/manifest.json" "$REL.new/manifest.json"
# Protocol test engine (shoes, MIT) for subscription tests, per release.
if [ -f "$PKG/engine/shoes" ]; then
  install -d -m 0755 "$REL.new/engine"
  install -m 0755 "$PKG/engine/shoes" "$REL.new/engine/shoes"
  install -m 0644 "$PKG/engine/LICENSE-shoes" "$REL.new/engine/LICENSE-shoes"
else
  say "WARNING: this package has no protocol test engine; VLESS, VMess, Trojan, Shadowsocks, SOCKS5 and HTTP subscription tests will report 'engine not installed'."
fi
rm -rf "$REL"
mv "$REL.new" "$REL"
# Atomic switch of the current release; the previous one stays for rollback.
PREV=$(readlink "$PREFIX/current" 2>/dev/null || true)
ln -sfn "releases/$VERSION" "$PREFIX/current.new"
mv -T "$PREFIX/current.new" "$PREFIX/current"
ln -sfn "$PREFIX/current/ivm" "$BIN_LINK"
# The engine looks for the test engine at /usr/lib/ivm/shoes.
install -d -m 0755 /usr/lib/ivm
if [ -f "$PREFIX/current/engine/shoes" ]; then ln -sfn "$PREFIX/current/engine/shoes" /usr/lib/ivm/shoes; fi
[ -f "$PKG/ivm-install.sh" ] && install -m 0755 "$PKG/ivm-install.sh" "$PREFIX/ivm-install.sh"
install -m 0755 "$PKG/uninstall.sh" "$PREFIX/uninstall.sh"
install -d -m 0755 /usr/local/share/doc/ivm
install -m 0644 "$PKG/README.md" /usr/local/share/doc/ivm/README.md
[ -f "$PKG/README.fa.md" ] && install -m 0644 "$PKG/README.fa.md" /usr/local/share/doc/ivm/README.fa.md

install -d -m 0750 -o root -g ivm "$ETC"
install -d -m 0750 -o ivm -g ivm "$STATE"
"$BIN_LINK" --config "$ETC/config.toml" init --state-dir "$STATE" >/dev/null
chown root:ivm "$ETC/config.toml"
chmod 0640 "$ETC/config.toml"
chown -R ivm:ivm "$STATE"

if [ "$SKIP_SYSTEMD" -eq 0 ]; then
  install -m 0644 "$PKG/ivm.service" "$UNIT"
  install -m 0644 "$PKG/ivm-renew.service" /etc/systemd/system/ivm-renew.service
  install -m 0644 "$PKG/ivm-renew.timer" /etc/systemd/system/ivm-renew.timer
  systemctl daemon-reload
  systemctl enable ivm.service >/dev/null
  # Hourly check; a no-op unless ACME is configured and renewal is due.
  systemctl enable --now ivm-renew.timer >/dev/null
  systemctl reset-failed ivm.service 2>/dev/null || true   # earlier restarts do not count
  systemctl restart ivm.service
  started=0
  for _ in 1 2 3 4 5 6; do sleep 1; systemctl is-active --quiet ivm.service && started=1 && break; done
  if [ "$started" -eq 0 ]; then
    systemctl status ivm.service --no-pager || true
    if [ -n "$PREV" ] && [ "$PREV" != "releases/$VERSION" ] && [ -x "$PREFIX/$PREV/ivm" ]; then
      say "The new release did not start; switching back to $PREV."
      ln -sfn "$PREV" "$PREFIX/current.new" && mv -T "$PREFIX/current.new" "$PREFIX/current"
      systemctl restart ivm.service || true
      sleep 2
      if systemctl is-active --quiet ivm.service; then
        die "ivm.service did not start with $VERSION; the previous release ${PREV#releases/} is running again. If the database was migrated, restore the pre-upgrade backup (see 'ivm backup')."
      fi
    fi
    die "ivm.service did not start"
  fi
  say "ivm.service is running."
else
  say "Skipped systemd. Start the engine as the ivm user: runuser -u ivm -- ivm --config $ETC/config.toml run"
fi

say ""
say "Installed IVM $VERSION."
say "  Menu:        sudo ivm"
say "  Status:      sudo ivm status   (JSON: sudo ivm status --json)"
say "  Web panel:   optional, enable with sudo ivm > 1"
