#!/bin/sh
# Remove IVM units and binaries. Configuration (/etc/ivm) and data
# (/var/lib/ivm) are KEPT unless --purge is given. --purge removes only
# IVM-owned paths and the ivm system user.
set -eu
PURGE=0
[ "${1:-}" = "--purge" ] && PURGE=1
[ "$(id -u)" -eq 0 ] || { echo "run as root" >&2; exit 1; }

if [ -d /run/systemd/system ] && command -v systemctl >/dev/null 2>&1; then
  systemctl disable --now ivm.service ivm-renew.timer >/dev/null 2>&1 || true
  rm -f /etc/systemd/system/ivm.service /etc/systemd/system/ivm-renew.service /etc/systemd/system/ivm-renew.timer
  rm -f /etc/systemd/system/ivm.service.d/10-ivm-port.conf
  rmdir /etc/systemd/system/ivm.service.d 2>/dev/null || true
  systemctl daemon-reload || true
fi
rm -f /usr/local/bin/ivm
rm -rf /usr/local/lib/ivm /usr/local/share/doc/ivm
rm -f /usr/lib/ivm/shoes
rmdir /usr/lib/ivm 2>/dev/null || true
echo "Removed IVM service and binaries."

if [ "$PURGE" -eq 1 ]; then
  rm -rf /etc/ivm /var/lib/ivm
  if id ivm >/dev/null 2>&1; then userdel ivm 2>/dev/null || true; fi
  echo "Purged /etc/ivm, /var/lib/ivm and the ivm user."
else
  echo "Kept /etc/ivm and /var/lib/ivm. Run again with --purge to delete them."
fi
