#!/usr/bin/env bash
# Installation and upgrade under a real systemd, as root on a disposable
# machine (see systemd-containers.sh for Ubuntu 22.04, 24.04 and Debian 12).
# Upgrades the published release to the package under test, then installs that
# package fresh. No outside request except the download of the old release.
#
# Usage: tests/installer/systemd.sh <unpacked-package-dir> <trust-root.pub> <old-tag> <evidence-dir>
set -uo pipefail
ROOT=$(cd "$(dirname "$0")/../.." && pwd); PKG=$(realpath "$1"); TRUST=$(realpath "$2"); OLD=$3; EV=$4; mkdir -p "$EV"
IP=$(hostname -I | awk '{print $1}'); DOM=panel.ivm-test.example; NEW=$(sed -n 's/.*"version": "\(.*\)".*/\1/p' "$PKG/manifest.json" | head -1)
pass=0; fail=0; J=$(mktemp -d)
check() { if [ "$2" = 0 ]; then echo "PASS $1"; pass=$((pass + 1)); else echo "FAIL $1${3:+ — $3}"; fail=$((fail + 1)); fi; }
json() { python3 -c 'import sys,json;d=json.load(sys.stdin);print(eval(sys.argv[1]))' "$1"; }
plain() { sed 's/\x1b\[[0-9;]*m//g; s/[\xe2][\x80\x81][\x8e\xa6-\xa9]//g'; }
url() { ivm web url; }
ca() { echo /var/lib/ivm/tls/lab-ca.pem; }
req() { local m=$1 p=$2; shift 2; curl -s --cacert "$(ca)" -b "$J/jar" -c "$J/jar" -H "Origin: $(url | cut -d/ -f1-3)" -H 'Content-Type: application/json' -H "X-CSRF-Token: $(cat "$J/csrf" 2>/dev/null)" -X "$m" "$(url)$p" "$@"; }
login() { rm -f "$J"/*; req POST api/v1/auth/login -d "{\"pin\":\"$1\"}" | json 'd["csrf"]' >"$J/csrf" 2>/dev/null; }
code_of() { plain <"$1" | sed -n 's/.*Login Code[^0-9]*\([0-9]\{10\}\).*/\1/p' | head -1; }
restart() { systemctl reset-failed ivm; systemctl restart ivm; }   # not a crash
wait_up() { for _ in $(seq 40); do req GET api/v1/session 2>/dev/null | grep -q authenticated && return 0; sleep 0.5; done; return 1; }
online() { for _ in $(seq 60); do req GET api/v1/agents | json "any(a['state']=='online' and a['last_seen_ms']>$1 for a in d['agents'])" 2>/dev/null | grep -q True && return 0; sleep 1; done; return 1; }

# ---- upgrade
# Without outside access: IVM_OLD_DIR holds that release's downloaded files.
SRC=(--version "$OLD"); [ -n "${IVM_OLD_DIR:-}" ] && SRC=(--offline "$IVM_OLD_DIR")
bash "$ROOT/install.sh" "${SRC[@]}" --yes --no-setup >"$EV/01-old.txt" 2>&1; check "published $OLD installs" $? "$(tail -3 "$EV/01-old.txt")"
ivm web enable --host "$IP" --yes >"$EV/02-old-enable.txt" 2>&1; C=$(code_of "$EV/02-old-enable.txt")
login "$C"; [ -s "$J/csrf" ]; check "$OLD: sign-in works" $?
req POST api/v1/targets -d '{"name":"Keep me","group":"custom","protocol":"tcp","host":"127.0.0.1","port":22,"path":null,"expect":null,"families":"v4","interval_s":60,"timeout_ms":2000,"approved":true}' >/dev/null
P=$(req POST api/v1/agents/pair -d '{"name":"Self"}')
json 'd["code"]' <<<"$P" | bash -c "$(json 'd["join"]' <<<"$P" | sed 's/^sudo //') --code-stdin" >/dev/null 2>&1; restart; wait_up
online 0; check "$OLD: a node is connected" $?
cp /etc/ivm/config.toml "$EV/config.before"; U=$(url)
bash "$PKG/install.sh" --trust-root "$TRUST" >"$EV/03-upgrade.txt" 2>&1; check "upgrade to $NEW" $? "$(tail -3 "$EV/03-upgrade.txt")"
[ "$(ivm --version)" = "ivm $NEW" ] && wait_up; check "$NEW is running" $?
cmp -s /etc/ivm/config.toml "$EV/config.before" && [ "$(url)" = "$U" ]; check "configuration and address unchanged" $?
NOW=$(($(date +%s) * 1000)); login "$C"; [ -s "$J/csrf" ]; check "the login code still works" $?
req GET api/v1/targets | grep -q "Keep me"; check "monitors are still there" $?
online "$NOW"; check "the node is online again without pairing" $?
FP=$(sha256sum <"$(ca)"); L=$(sha256sum </var/lib/ivm/tls/server.pem)
ivm tls renew --force >"$EV/04-renew.txt" 2>&1 && [ "$(sha256sum <"$(ca)")" = "$FP" ] && [ "$(sha256sum </var/lib/ivm/tls/server.pem)" != "$L" ]; check "the certificate is re-issued from the CA made by $OLD" $? "$(cat "$EV/04-renew.txt")"
restart; wait_up; NOW=$(($(date +%s) * 1000)); online "$NOW"; check "the node accepts the re-issued certificate after a restart" $?
systemctl start ivm-renew.service && systemctl is-active -q ivm-renew.timer; check "the renewal service and timer work" $?
ivm tls check >"$EV/05-check.txt" 2>&1; check "tls check finds no problem" $? "$(cat "$EV/05-check.txt")"

# ---- HTTP only on request
! ss -Hltn | grep -q ":7781 "; check "no HTTP listener after the upgrade" $?
ivm web http on --minutes 5 >"$EV/06-http.txt" 2>&1 && ss -Hltn | grep -q "127.0.0.1:7781 " && curl -s "http://127.0.0.1:7781/$(url | cut -d/ -f4)/api/v1/session" | grep -q authenticated
check "temporary HTTP access on 127.0.0.1" $? "$(cat "$EV/06-http.txt")"
ivm web http off >/dev/null; sleep 3; ! ss -Hltn | grep -q ":7781 "; check "and off again" $?

# ---- port 443 (the service is unprivileged)
SETUP=(web setup --bind 0.0.0.0 --public-host "$IP" --allow 0.0.0.0/0 --allow-internet --tls lab --yes)
ivm "${SETUP[@]}" --port 443 >"$EV/07-443.txt" 2>&1; wait_up && url | grep -qv ":443" && ss -Hltnp | grep -q ':443 .*ivm'; check "panel on port 443, opened without a port in the address" $? "$(tail -4 "$EV/07-443.txt")"
login "$C"; [ -s "$J/csrf" ]; check "port 443: sign-in" $?
P=$(req POST api/v1/agents/pair -d '{"name":"P443"}')
json 'd["code"]' <<<"$P" | bash -c "$(json 'd["join"]' <<<"$P" | sed 's/^sudo //') --code-stdin" >"$EV/07b-join.txt" 2>&1; check "port 443: a node pairs" $? "$(cat "$EV/07b-join.txt")"
[ "$(ps -o user= -C ivm | sort -u)" = ivm ]; check "still running as the ivm user" $?
ivm "${SETUP[@]}" --port 7780 >/dev/null 2>&1; wait_up && [ ! -e /etc/systemd/system/ivm.service.d ]; check "back on 7780 without the extra permission" $?

# ---- fresh installation: IP address, then a domain
/usr/local/lib/ivm/uninstall.sh --purge >/dev/null 2>&1 </dev/null || bash "$PKG/uninstall.sh" --purge >/dev/null 2>&1; [ ! -d /var/lib/ivm ]; check "purged" $?
bash "$PKG/install.sh" --trust-root "$TRUST" >"$EV/08-fresh.txt" 2>&1; check "fresh installation" $? "$(tail -3 "$EV/08-fresh.txt")"
ivm web enable --install --host "$IP" --yes >"$EV/09-ip.txt" 2>&1; wait_up; check "IP address: the panel answers" $?
plain <"$EV/09-ip.txt" | grep -q "$(url)" && grep -q "Local HTTPS check passed" "$EV/09-ip.txt"; check "IP address: the printed address is the working one" $? "$(plain <"$EV/09-ip.txt")"
login "$(code_of "$EV/09-ip.txt")"; [ -s "$J/csrf" ]; check "IP address: sign-in with the printed code" $?
echo "127.0.0.1 $DOM" >>/etc/hosts
ivm web enable --host "$DOM" --no-acme --yes >"$EV/10-domain.txt" 2>&1; wait_up && url | grep -q "https://$DOM:"; check "domain: the panel answers" $? "$(plain <"$EV/10-domain.txt")"
login "$(code_of "$EV/09-ip.txt")"; [ -s "$J/csrf" ]; check "domain: sign-in" $?
[ "$(curl -s -o /dev/null -w '%{http_code} %{redirect_url}' "$(url | sed 's/^https/http/')login")" = "307 $(url)login" ]; check "domain: http:// leads to https://" $?
bash "$PKG/uninstall.sh" --purge >/dev/null 2>&1
echo "$pass passed, $fail failed" | tee "$EV/summary.txt"
[ "$fail" = 0 ]
