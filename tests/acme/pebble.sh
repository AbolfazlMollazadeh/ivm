#!/usr/bin/env bash
# Isolated ACME integration run against a local Pebble (Let's Encrypt's test
# CA). Nothing leaves the host: Pebble listens on localhost, validates HTTP-01
# on 127.0.0.1:5002 and issues for the IP identifier 127.0.0.1.
#
# Usage: tests/acme/pebble.sh <pebble-binary> <pebble-source-dir> <evidence-dir>
# The source dir provides test/config/pebble-config.json and the minica root.
set -euo pipefail
# No standard monitors: tests never contact public servers. Releases before
# 1.0.7 have none and do not know the setting.
quiet() { grep -q ^default_monitors "$2" && return; case "$("$1" --version)" in *" 1.0."[0-6]) ;; *) sed -i '/^\[collection\]/a default_monitors = false' "$2" ;; esac; }
PEBBLE=$1; SRC=$2; EV=$3
BIN=${IVM_BIN:-$PWD/target/debug/ivm}
PORT=17790
WORK=$(mktemp -d); mkdir -p "$EV"
MINICA=$SRC/test/certs/pebble.minica.pem
PIDS=()
cleanup() { for p in "${PIDS[@]}"; do kill "$p" 2>/dev/null || true; done; rm -rf "$WORK"; }
trap cleanup EXIT
pass=0; fail=0
check() { if [ "$2" = 0 ]; then echo "PASS $1"; pass=$((pass+1)); else echo "FAIL $1"; fail=$((fail+1)); fi; }

start_pebble() {
  (cd "$SRC" && PEBBLE_VA_NOSLEEP=1 PEBBLE_WFE_NONCEREJECT=0 PEBBLE_AUTHZREUSE=0 \
    exec "$PEBBLE" -config test/config/pebble-config.json -strict >>"$WORK/pebble.log" 2>&1) &
  PEBBLE_PID=$!; PIDS+=("$PEBBLE_PID")
  for _ in $(seq 50); do curl -sf --cacert "$MINICA" https://localhost:14000/dir >/dev/null && return; sleep 0.2; done
  echo "pebble did not start"; exit 1
}
served() { echo | openssl s_client -connect 127.0.0.1:$PORT -servername 127.0.0.1 2>/dev/null | openssl x509 -noout -fingerprint -sha256 | cut -d= -f2; }
file_fp() { openssl x509 -in "$WORK/state/tls/server.pem" -noout -fingerprint -sha256 | cut -d= -f2; }
wait_served() { for _ in $(seq 30); do [ "$(served)" = "$1" ] && return 0; sleep 3; done; return 1; }

start_pebble
"$BIN" --config "$WORK/c.toml" init --state-dir "$WORK/state" >/dev/null; quiet "$BIN" "$WORK/c.toml"
SETUP=(web setup --bind 127.0.0.1 --port $PORT --public-host 127.0.0.1 --allow 127.0.0.1/32
  --tls acme --acme-directory https://localhost:14000/dir --agree-tos --contact ops@example.com
  --acme-ca-root "$MINICA" --yes)

# 1. Validation failure: IVM answers on 5003, Pebble validates on 5002.
set +e
"$BIN" --config "$WORK/c.toml" "${SETUP[@]}" --acme-http-port 5003 >"$EV/01-validation-failure.txt" 2>&1; rc=$?
set -e
[ $rc -ne 0 ] && [ ! -f "$WORK/state/tls/server.pem" ]; check "failed validation installs nothing (exit $rc)" $?

# 2. Issuance.
"$BIN" --config "$WORK/c.toml" "${SETUP[@]}" --acme-http-port 5002 >"$EV/02-issue.txt" 2>&1
curl -s --cacert "$MINICA" https://localhost:15000/roots/0 >"$WORK/root.pem"
openssl verify -CAfile "$WORK/root.pem" -untrusted "$WORK/state/tls/server.pem" "$WORK/state/tls/server.pem" >"$EV/03-verify.txt" 2>&1
check "issued chain verifies against the Pebble root" $?
openssl x509 -in "$WORK/state/tls/server.pem" -noout -issuer -ext subjectAltName -dates >>"$EV/03-verify.txt"
grep -q "IP Address:127.0.0.1" "$EV/03-verify.txt"; check "certificate carries the IP identifier" $?
"$BIN" --config "$WORK/c.toml" diagnose >"$EV/04-diagnose-fresh.txt" 2>&1 || true
grep -q "\[pass\] certificate" "$EV/04-diagnose-fresh.txt"; check "diagnose: fresh short-lived certificate is healthy" $?

"$BIN" --config "$WORK/c.toml" run 2>"$WORK/run.log" & PIDS+=($!)
for _ in $(seq 50); do (exec 3<>/dev/tcp/127.0.0.1/$PORT) 2>/dev/null && break; sleep 0.2; done
code=$(curl -s -o /dev/null -w '%{http_code}' --cacert "$WORK/root.pem" https://127.0.0.1:$PORT/login)
[ "$code" = 200 ]; check "served over HTTPS, verified with the Pebble root (HTTP $code)" $?
FIRST=$(served)

# 3. Renewal: not due, then forced, then hot reload.
"$BIN" --config "$WORK/c.toml" tls renew >"$EV/05-renew.txt" 2>&1
grep -q "Not due" "$EV/05-renew.txt"; check "renew is a no-op before two thirds of validity" $?
"$BIN" --config "$WORK/c.toml" tls renew --force >>"$EV/05-renew.txt" 2>&1
SECOND=$(file_fp); [ "$SECOND" != "$FIRST" ]; check "forced renewal installs a new certificate" $?
wait_served "$SECOND"; check "running service hot-reloads the renewed certificate" $?

# 4. Rollback restores the previous certificate and the renewal state.
printf 'y\n' | script -qec "$BIN --config $WORK/c.toml tls rollback" /dev/null >"$EV/06-rollback.txt" 2>&1
[ "$(file_fp)" = "$FIRST" ]; check "rollback restores the previous certificate" $?
wait_served "$FIRST"; check "running service hot-reloads the rolled-back certificate" $?
na=$(python3 -c "import json,sys;print(json.load(open(sys.argv[1]))['not_after_ms'])" "$WORK/state/tls/acme-state.json")
fna=$(( $(date -d "$(openssl x509 -in "$WORK/state/tls/server.pem" -noout -enddate | cut -d= -f2)" +%s) * 1000 ))
[ "$na" = "$fna" ]; check "renewal state follows the rolled-back certificate" $?

# 5. Failures keep the current certificate.
python3 -c "import socket,time;s=socket.socket();s.setsockopt(socket.SOL_SOCKET,socket.SO_REUSEADDR,1);s.bind(('0.0.0.0',5002));s.listen();time.sleep(120)" & SQ=$!; PIDS+=($SQ); sleep 0.5
set +e; "$BIN" --config "$WORK/c.toml" tls renew --force >"$EV/07-port-busy.txt" 2>&1; rc=$?; set -e
kill $SQ
[ $rc -ne 0 ] && [ "$(file_fp)" = "$FIRST" ]; check "HTTP-01 port in use: renewal fails, certificate kept (exit $rc)" $?
kill "$PEBBLE_PID"; sleep 0.5
set +e; "$BIN" --config "$WORK/c.toml" tls renew --force >"$EV/08-ca-down.txt" 2>&1; rc=$?; set -e
[ $rc -ne 0 ] && [ "$(file_fp)" = "$FIRST" ] && grep -q "could not connect to the ACME directory" "$EV/08-ca-down.txt"
check "ACME CA unreachable: explained failure, certificate kept (exit $rc)" $?
set +e; "$BIN" --config "$WORK/c.toml" tls renew >"$EV/09-backoff.txt" 2>&1; set -e
"$BIN" --config "$WORK/c.toml" diagnose >"$EV/10-diagnose-after-failures.txt" 2>&1 || true
grep -q "consecutive failures 2" "$EV/10-diagnose-after-failures.txt"; check "diagnose reports consecutive failures" $?
code=$(curl -s -o /dev/null -w '%{http_code}' --cacert "$WORK/root.pem" https://127.0.0.1:$PORT/login)
[ "$code" = 200 ]; check "service keeps serving after failed renewals" $?

sed -i "s#$WORK#<work>#g" "$EV"/*.txt
# 7. Automatic issuance during the first web installation (`web enable`, the
#    installer's step): no separate certificate step. Test builds only point it
#    at Pebble (IVM_TEST_ACME_*, compiled with --features test-hooks).
start_pebble  # stopped by the CA-down case above
W3="$WORK/auto"; mkdir -p "$W3"
# A non-loopback address of this host (web enable refuses loopback hosts).
HOSTIP=$(hostname -I | awk '{print $1}')
"$BIN" --config "$W3/c.toml" init --state-dir "$W3/state" >/dev/null; quiet "$BIN" "$W3/c.toml"
set +e
IVM_TEST_ACME_DIRECTORY=https://localhost:14000/dir IVM_TEST_ACME_CA_ROOT="$MINICA" IVM_TEST_ACME_HTTP_PORT=5003 \
  "$BIN" --config "$W3/c.toml" web enable --host "$HOSTIP" --yes >"$EV/11-auto-failure.txt" 2>&1; rc=$?
set -e
[ $rc = 0 ] && grep -q 'tls_mode = "lab"' "$W3/c.toml" && grep -q "NOT publicly trusted" "$EV/11-auto-failure.txt"
check "automatic issuance failure: panel enabled on its own certificate, said plainly (exit $rc)" $?
"$BIN" --config "$W3/c.toml" web disable >/dev/null 2>&1 || true
set +e
IVM_TEST_ACME_DIRECTORY=https://localhost:14000/dir IVM_TEST_ACME_CA_ROOT="$MINICA" IVM_TEST_ACME_HTTP_PORT=5002 \
  "$BIN" --config "$W3/c.toml" web enable --host "$HOSTIP" --yes >"$EV/12-auto-issue.txt" 2>&1; rc=$?
set -e
[ $rc = 0 ] && grep -q 'tls_mode = "acme"' "$W3/c.toml" && curl -s --cacert "$MINICA" https://localhost:15000/roots/0 >"$W3/root.pem" && openssl verify -CAfile "$W3/root.pem" -untrusted "$W3/state/tls/server.pem" "$W3/state/tls/server.pem" >/dev/null 2>&1
check "automatic issuance during web enable installs a trusted certificate (exit $rc)" $?
"$BIN" --config "$W3/c.toml" web enable --host "$HOSTIP" --yes --no-acme >/dev/null 2>&1 || true

echo "$pass passed, $fail failed" | tee "$EV/summary.txt"
[ $fail = 0 ]
