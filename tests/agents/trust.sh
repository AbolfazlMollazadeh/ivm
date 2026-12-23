#!/usr/bin/env bash
# Mother and server node trust, with real processes and real TLS on one host.
# Every command is taken from the Mother's own answer, as the panel shows it.
# Certificates: own CA, Let's Encrypt style (Pebble), imported private CA,
# single self-signed; Mothers by IP address and by domain. Also the plaintext
# redirect, the temporary HTTP access, renewal, expiry and reconnection.
#
# Usage (as root): tests/agents/trust.sh <pebble-binary> <pebble-source-dir> <evidence-dir>
set -uo pipefail
# No standard monitors: tests never contact public servers. Releases before
# 1.0.7 have none and do not know the setting.
quiet() { grep -q ^default_monitors "$2" && return; case "$("$1" --version)" in *" 1.0."[0-6]) ;; *) sed -i '/^\[collection\]/a default_monitors = false' "$2" ;; esac; }
if [ -z "${IVM_TRUST_NS:-}" ]; then
  # A private hosts file: the test domain exists for these processes only.
  export IVM_TRUST_NS=1; exec unshare -m "$0" "$@"
fi
PEBBLE=$(realpath "$1"); SRC=$(realpath "$2"); EV=$3; mkdir -p "$EV"
export NO_PROXY="127.0.0.1,localhost,mother.ivm-test.example" no_proxy="127.0.0.1,localhost,mother.ivm-test.example"
BIN=$(realpath "${IVM_BIN:-target/debug/ivm}")
W=$(mktemp -d); CODE=01258947; DOM=mother.ivm-test.example
MINICA=$SRC/test/certs/pebble.minica.pem
{ cat /etc/hosts; echo "127.0.0.1 $DOM"; } >"$W/hosts"; mount --bind "$W/hosts" /etc/hosts
trap 'kill $(cat "$W"/*.pid 2>/dev/null) 2>/dev/null; umount /etc/hosts 2>/dev/null; rm -rf "$W"' EXIT

check() { if [ "$2" = 0 ]; then echo "PASS $1"; else echo "FAIL $1${3:+ — $3}"; fi; }
json() { python3 -c 'import sys,json;d=json.load(sys.stdin);print(eval(sys.argv[1]))' "$1"; }
bg() { local n=$1; shift; "$@" 2>>"$W/$n.log" & echo $! >"$W/$n.pid"; }
up() { for _ in $(seq 75); do (exec 3<>"/dev/tcp/127.0.0.1/$1") 2>/dev/null && return 0; sleep 0.2; done; return 1; }
stop() { kill "$(cat "$W/$1.pid")" 2>/dev/null; while kill -0 "$(cat "$W/$1.pid")" 2>/dev/null; do sleep 0.1; done; }
served() { echo | openssl s_client -connect "127.0.0.1:$1" 2>/dev/null | openssl x509 -outform DER | sha256sum; }

# mother NAME HOST PORT: configured on its own CA and running
mother() {
  "$BIN" --config "$W/$1.toml" init --state-dir "$W/$1" >/dev/null; quiet "$BIN" "$W/$1.toml"
  "$BIN" --config "$W/$1.toml" web setup --bind 127.0.0.1 --port "$3" --public-host "$2" --allow 127.0.0.1/32 --allow 192.0.2.0/24 \
    --tls lab --panel-path IvmTrustTest01 --yes >"$EV/$1-setup.txt" 2>&1
  printf '%s\n%s\n' $CODE $CODE | script -qec "$BIN --config $W/$1.toml auth reset --custom" /dev/null >/dev/null
  start "$1" "$3"
}
start() { bg "$1" env SSL_CERT_FILE="$W/pebble-root.pem" "$BIN" --config "$W/$1.toml" run; up "$2"; }
# api NAME HOST PORT METHOD PATH [curl args]; -k: this is the operator's browser,
# only the node's own verification is under test.
api() {
  local n=$1 o="https://$2:$3" m=$4 p=$5; shift 5
  local c=(curl -sk -b "$W/$n.jar" -c "$W/$n.jar" -H "Origin: $o" -H 'Content-Type: application/json')
  if [ ! -f "$W/$n.csrf" ]; then
    "${c[@]}" -X POST "$o/IvmTrustTest01/api/v1/auth/login" -d "{\"pin\":\"$CODE\"}" | json 'd["csrf"]' >"$W/$n.csrf"
  fi
  "${c[@]}" -X "$m" -H "X-CSRF-Token: $(cat "$W/$n.csrf")" "$o/IvmTrustTest01$p" "$@"
}
pair() { api "$1" "$2" "$3" POST /api/v1/agents/pair -d "{\"name\":\"$4\"}"; }
# join NODE PAIR-JSON OUT: run the command of the Mother's answer as it is
join() {
  [ -f "$W/$1.toml" ] || "$BIN" --config "$W/$1.toml" init --state-dir "$W/$1" >/dev/null; quiet "$BIN" "$W/$1.toml"
  local cmd; cmd=$(json 'd["join"]' <<<"$2" | sed "s#^sudo ivm#$BIN --config $W/$1.toml#")
  json 'd["code"]' <<<"$2" | SSL_CERT_FILE="$W/pebble-root.pem" bash -c "$cmd --code-stdin" >"$EV/$3.txt" 2>&1
}
issue() { # issue NAME: a Pebble certificate into the running Mother
  "$BIN" --config "$W/$1.toml" tls acme --directory https://localhost:14000/dir --agree-tos --http-port 5002 --ca-root "$MINICA" >"$EV/$1-issue.txt" 2>&1
}
reloaded() { for _ in $(seq 70); do [ "$(served "$1")" != "$2" ] && return 0; sleep 1; done; return 1; }
online() { for _ in $(seq 45); do api "$1" "$2" "$3" GET /api/v1/agents | grep -q '"state":"online"' && return 0; sleep 1; done; return 1; }

(cd "$SRC" && PEBBLE_VA_NOSLEEP=1 PEBBLE_WFE_NONCEREJECT=0 exec "$PEBBLE" -config test/config/pebble-config.json >"$W/pebble.log" 2>&1) & echo $! >"$W/pebble.pid"
ready=1; for _ in $(seq 50); do curl -sf --cacert "$MINICA" https://localhost:14000/dir >/dev/null && ready=0 && break; sleep 0.2; done; [ $ready = 0 ] || { echo "pebble did not start"; tail -3 "$W/pebble.log"; exit 1; }
curl -s --cacert "$MINICA" https://localhost:15000/roots/0 >"$W/pebble-root.pem"

# ---- own CA, then a public certificate in the running service, per address kind
switch() { # switch NAME HOST PORT
  mother "$1" "$2" "$3"
  local old new f
  old=$(pair "$1" "$2" "$3" Before)
  join "$1-n1" "$(pair "$1" "$2" "$3" Own)" "$1-own-ca"; check "$2: own CA: node pairs with the pinned command" $? "$(cat "$EV/$1-own-ca.txt")"
  cp "$W/$1-n1/node.json" "$W/$1-n1.before"
  f=$(served "$3")
  (flock 9; issue "$1") 9>"$W/acme.lock"; check "$2: certificate issued by the ACME CA" $? "$(cat "$EV/$1-issue.txt")"
  reloaded "$3" "$f"; check "$2: running Mother presents the new certificate" $?
  new=$(pair "$1" "$2" "$3" After)
  [ "$(json 'd["pinned"]' <<<"$new")" = False ]; check "$2: public certificate: the command has no fingerprint" $?
  join "$1-n2" "$new" "$1-public"; check "$2: public certificate: node pairs" $? "$(cat "$EV/$1-public.txt")"
  join "$1-n1" "$old" "$1-outdated"; [ $? -ne 0 ] && grep -q "Nodes > Connect node" "$EV/$1-outdated.txt" && cmp -s "$W/$1-n1/node.json" "$W/$1-n1.before"
  check "$2: an outdated command is refused, says what to do, and leaves the pairing as it was" $? "$(cat "$EV/$1-outdated.txt")"
  bg "$1-n2" env SSL_CERT_FILE="$W/pebble-root.pem" "$BIN" --config "$W/$1-n2.toml" run
  online "$1" "$2" "$3"; check "$2: node is online over the public certificate" $?
}
ip_mother() { switch mip 127.0.0.1 17811; }
domain_mother() { switch mdom $DOM 17812; }

# ---- renewal of the own certificate, restarts, HTTP
own() {
  local p=17813 f r n
  mother mown 127.0.0.1 $p
  join mown-n "$(pair mown 127.0.0.1 $p Edge)" own-join
  bg mown-n "$BIN" --config "$W/mown-n.toml" run
  online mown 127.0.0.1 $p; check "own CA: node online" $?
  # Even if this system trusts the own CA, nodes elsewhere do not.
  stop mown; cat "$W/pebble-root.pem" "$W/mown/tls/lab-ca.pem" >"$W/store.pem"
  bg mown env SSL_CERT_FILE="$W/store.pem" "$BIN" --config "$W/mown.toml" run; up $p
  json 'd["join"]' <<<"$(pair mown 127.0.0.1 $p Store)" | grep -q -- --ca-sha256; check "own CA in the Mother's trust store: the command still pins it" $?
  f=$(served $p)
  "$BIN" --config "$W/mown.toml" tls renew >"$EV/own-renew.txt" 2>&1; grep -q "Not due" "$EV/own-renew.txt"; check "own certificate: renewal is a no-op when not due" $?
  "$BIN" --config "$W/mown.toml" tls renew --force >>"$EV/own-renew.txt" 2>&1
  stop mown; stop mown-n; start mown $p
  [ "$(served $p)" != "$f" ]; check "own certificate: re-issued" $?
  r=$(python3 -c 'import time;print(int(time.time()*1000))')
  bg mown-n "$BIN" --config "$W/mown-n.toml" run
  n=1; for _ in $(seq 45); do api mown 127.0.0.1 $p GET /api/v1/agents | json "d['agents'][0]['last_seen_ms']>$r" 2>/dev/null | grep -q True && { n=0; break; }; sleep 1; done
  check "both restarted after the renewal: node reconnects without pairing again" $n
  r=$(curl -s -o /dev/null -w '%{http_code} %{redirect_url}' -H 'Host: attacker.example' "http://127.0.0.1:$p/IvmTrustTest01/login?x=1")
  [ "$r" = "307 https://127.0.0.1:$p/IvmTrustTest01/login?x=1" ]; check "http:// on the HTTPS port redirects to the configured address" $? "$r"
  r=$(curl -skL -o /dev/null -w '%{http_code} %{num_redirects}' "http://127.0.0.1:$p/IvmTrustTest01/login"); [ "$r" = "200 1" ]; check "one redirect, no loop" $? "$r"

  # Temporary HTTP access
  local c=("$BIN" --config "$W/mown.toml" web http) h=17823 u
  u="http://127.0.0.1:$h/IvmTrustTest01"
  ! curl -s "$u/" >/dev/null; check "HTTP access is off by default" $?
  "${c[@]}" on --public --port $h </dev/null >"$EV/http-refused.txt" 2>&1; [ $? -ne 0 ] && grep -q "NOT encrypted" "$EV/http-refused.txt" && ! curl -s "$u/" >/dev/null
  check "public HTTP needs the explicit confirmation" $?
  "${c[@]}" on --port $h >"$EV/http-tunnel.txt" 2>&1; check "HTTP access for an SSH tunnel starts" $? "$(cat "$EV/http-tunnel.txt")"
  grep -q "ssh -N -L $h:127.0.0.1:$h" "$EV/http-tunnel.txt" && grep -qi "0100007F:$(printf %04X $h) 00000000:0000 0A" /proc/net/tcp && ! grep -qiE "00000000:$(printf %04X $h) 00000000:0000 0A" /proc/net/tcp; check "it listens on 127.0.0.1 only and prints the tunnel command" $?
  local a=(curl -s -b "$W/http.jar" -c "$W/http.jar" -H 'Content-Type: application/json')
  r=$("${a[@]}" -H "Origin: http://127.0.0.1:$h" -X POST "$u/api/v1/auth/login" -d "{\"pin\":\"$CODE\"}" | json 'd["csrf"]')
  "${a[@]}" "$u/api/v1/session" | grep -q '"authenticated":true' && "${a[@]}" "$u/api/v1/agents" | grep -q Edge; check "sign-in and panel data work through it" $?
  [ "$("${a[@]}" -o /dev/null -w '%{http_code}' -H 'Origin: http://attacker.example' -X POST "$u/api/v1/auth/login" -d '{"pin":"1"}')" = 403 ]; check "a foreign origin is refused" $?
  [ "$("${a[@]}" -o /dev/null -w '%{http_code}' -H 'Host: attacker.example' "$u/api/v1/session")" = 421 ]; check "a foreign host name is refused" $?
  [ "$("${a[@]}" -o /dev/null -w '%{http_code}' -H "Origin: http://127.0.0.1:$h" -X POST "$u/agent/v1/heartbeat" -d '{}')" = 403 ]; check "server nodes cannot use it" $?
  r=$("${a[@]}" -H "Origin: http://127.0.0.1:$h" -H "X-CSRF-Token: $r" -X POST "$u/api/v1/agents/pair" -d '{"name":"Via tunnel"}'); json 'd["join"]' <<<"$r" | grep -q "https://127.0.0.1:$p/"; check "a pairing command made through it still uses HTTPS" $?
  "${c[@]}" off >/dev/null; sleep 3; ! curl -s "$u/" >/dev/null; check "switched off: the port is closed" $?
  "${c[@]}" on --public --accept-risk --port $h >"$EV/http-public.txt" 2>&1; grep -q "NOT encrypted" "$EV/http-public.txt" && grep -q "auth reset" "$EV/http-public.txt"; check "public HTTP starts with the warning" $? "$(cat "$EV/http-public.txt")"
  r=$("${a[@]}" -H "Origin: http://127.0.0.1:$h" -X POST "$u/api/v1/auth/login" -d "{\"pin\":\"$CODE\"}" | json 'd["csrf"]')
  [ "$("${a[@]}" -o /dev/null -w '%{http_code}' -H "Origin: http://127.0.0.1:$h" -H "X-CSRF-Token: $r" -X POST "$u/api/v1/agents/pair" -d '{"name":"x"}')" = 403 ]; check "public HTTP hands out no pairing command" $?
  "${c[@]}" off >/dev/null; sleep 3
  [ "$(curl -sk -b "$W/mown.jar" "https://127.0.0.1:$p/IvmTrustTest01/api/v1/session" | json 'd["authenticated"]')" = False ]; check "ending public HTTP signs every browser out" $?
}

# ---- certificates brought by the operator, and an expired one
imported() {
  local p=17814 d="$W/imp" P r; mkdir -p "$d"
  mother mimp 127.0.0.1 $p; stop mimp
  local q=(-newkey ec -pkeyopt ec_paramgen_curve:P-256 -nodes)
  openssl req -x509 "${q[@]}" -days 30 -subj "/CN=Private CA" -keyout "$d/ca.key" -out "$d/ca.pem" -addext basicConstraints=critical,CA:TRUE 2>/dev/null
  openssl req "${q[@]}" -subj /CN=m -keyout "$d/s.key" -out "$d/s.csr" 2>/dev/null
  printf 'subjectAltName=IP:127.0.0.1\n' >"$d/ext"
  openssl x509 -req -in "$d/s.csr" -CA "$d/ca.pem" -CAkey "$d/ca.key" -CAcreateserial -days 30 -extfile "$d/ext" -out "$d/leaf.pem" 2>/dev/null
  cat "$d/leaf.pem" "$d/ca.pem" >"$d/chain.pem"
  openssl req -x509 "${q[@]}" -days 30 -subj /CN=self -addext subjectAltName=IP:127.0.0.1 -keyout "$d/self.key" -out "$d/self.pem" 2>/dev/null
  openssl req -x509 "${q[@]}" -subj /CN=old -addext subjectAltName=IP:127.0.0.1 -keyout "$d/old.key" -out "$d/old.pem" \
    -not_before 20250101000000Z -not_after 20250201000000Z 2>/dev/null ||
    openssl x509 -req -in <(openssl req -new -key "$d/s.key" -subj /CN=old) -signkey "$d/s.key" -days -1 -extfile "$d/ext" -out "$d/old.pem" 2>/dev/null && [ -f "$d/old.key" ] || cp "$d/s.key" "$d/old.key"
  "$BIN" --config "$W/mimp.toml" tls import --cert "$d/chain.pem" --key "$d/s.key" >/dev/null; start mimp $p
  join mimp-n1 "$(pair mimp 127.0.0.1 $p A)" import-ca; check "imported private CA: node pairs" $? "$(cat "$EV/import-ca.txt")"
  stop mimp; "$BIN" --config "$W/mimp.toml" tls import --cert "$d/self.pem" --key "$d/self.key" >/dev/null; start mimp $p
  P=$(pair mimp 127.0.0.1 $p B); join mimp-n2 "$P" import-self; check "single self-signed certificate: node pairs" $? "$(cat "$EV/import-self.txt")"
  # The same pin must not accept another certificate for the same address.
  P=$(pair mimp 127.0.0.1 $p C); stop mimp; "$BIN" --config "$W/mimp.toml" tls import --cert "$d/chain.pem" --key "$d/s.key" >/dev/null; start mimp $p
  ! join mimp-n3 "$P" import-other && [ ! -f "$W/mimp-n3/node.json" ]; check "another certificate than the pinned one is refused" $?
  P=$(pair mimp 127.0.0.1 $p D); stop mimp; cp "$d/old.pem" "$W/mimp/tls/server.pem"; cp "$d/old.key" "$W/mimp/tls/server.key"
  start mimp $p; check "expired certificate: the panel still answers after a restart" $? "$(tail -3 "$W/mimp.log")"
  r=$(pair mimp 127.0.0.1 $p E); grep -q "ivm tls check" <<<"$r"; check "expired certificate: no command is handed out, the repair is named" $? "$r"
  P=${P/$(json 'd["join"].split()[-1]' <<<"$P")/$(openssl x509 -in "$d/old.pem" -outform DER | sha256sum | cut -d' ' -f1)}
  ! join mimp-n4 "$P" expired && grep -q "it has expired" "$EV/expired.txt"; check "expired certificate: the node refuses it and says so" $? "$(cat "$EV/expired.txt")"
  "$BIN" --config "$W/mimp.toml" tls check >"$EV/expired-check.txt" 2>&1; [ $? -ne 0 ] && grep -q "certificate.*expired" "$EV/expired-check.txt"; check "tls check reports it" $? "$(cat "$EV/expired-check.txt")"
}

for t in ip_mother domain_mother own imported; do $t >"$W/$t.out" 2>&1 & P_=${P_:-}\ $!; done
wait $P_
cat "$W"/{ip_mother,domain_mother,own,imported}.out | tee "$EV/result.txt"
! grep -lE "$CODE|agent_token" "$W"/*.log; check "no log contains the login code" $? | tee -a "$EV/result.txt"
sed -i "s#$W#<work>#g" "$EV"/*.txt
fail=$(grep -c ^FAIL "$EV/result.txt"); echo "$(grep -c ^PASS "$EV/result.txt") passed, $fail failed" | tee "$EV/summary.txt"
[ "$fail" = 0 ]
