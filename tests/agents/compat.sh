#!/bin/bash
# A Mother and a server node of given releases, in a network without
# internet access: pairing, a check on the node, "test now", and diagnoses
# where they are measured. Features appear only where both sides have them. Everything runs on loopback with throwaway keys.
#
#   unshare -n tests/agents/compat.sh MOTHER-BINARY NODE-BINARY
set -eu
# No standard monitors: tests never contact public servers. Releases before
# 1.0.7 have none and do not know the setting.
quiet() { grep -q ^default_monitors "$2" && return; case "$("$1" --version)" in *" 1.0."[0-6]) ;; *) sed -i '/^\[collection\]/a default_monitors = false' "$2" ;; esac; }
MB=$1 NB=$2
[ "$(ip -o link | wc -l)" -le 1 ] || ! ip route show default | grep -q . || { echo "run this under: unshare -n" >&2; exit 2; }
W=$(mktemp -d); M='' N='' V=''
trap 'kill $N $M $V 2>/dev/null || true; wait 2>/dev/null || true; rm -rf "$W"' EXIT
export NO_PROXY=127.0.0.1 no_proxy=127.0.0.1
ip link set lo up
echo "0 2147483647" >/proc/sys/net/ipv4/ping_group_range 2>/dev/null || true
PIN=01258947 O=https://127.0.0.1:20911 B=/IvmCompatLab01
fails=0
ok() { echo "ok    $1"; }
no() { echo "FAIL  $1"; fails=$((fails + 1)); }
is() { if [ "$2" = "$3" ]; then ok "$1"; else no "$1: got '$2', expected '$3'"; fi; }
j() { python3 -c "import json,sys; d=json.load(sys.stdin); print($1)" 2>/dev/null || echo error; }
has() { "$1" --version | python3 -c 'import sys,re; v=tuple(map(int,re.search(r"(\d+)\.(\d+)\.(\d+)",sys.stdin.read()).groups())); print(int(v>=(1,0,7)))'; }

python3 -m http.server 8004 --bind 127.0.0.1 --directory "$W" >/dev/null 2>&1 & V=$!
"$MB" --config "$W/m.toml" init --state-dir "$W/m" >/dev/null; quiet "$MB" "$W/m.toml"
"$MB" --config "$W/m.toml" web setup --bind 127.0.0.1 --port 20911 --public-host 127.0.0.1 \
  --allow 127.0.0.1/32 --tls lab --panel-path "${B#/}" --yes >/dev/null 2>&1
printf '%s\n%s\n' $PIN $PIN | script -qec "$MB --config $W/m.toml auth reset --custom" /dev/null >/dev/null
"$MB" --config "$W/m.toml" run 2>"$W/m.log" & M=$!
CA=$W/m/tls/lab-ca.pem
req() { curl -s --cacert "$CA" -b "$W/jar" -c "$W/jar" -H "Origin: $O" -H 'Content-Type: application/json' "$@"; }
for _ in $(seq 50); do req -o /dev/null "$O$B/" && break; sleep 0.2; done
CS=$(req -X POST "$O$B/api/v1/auth/login" -d "{\"pin\":\"$PIN\"}" | j "d['csrf']")
api() { req -X "$1" -H "X-CSRF-Token: $CS" "$O$B/api/v1/$2" ${3:+-d "$3"}; }
until_is() { # name, seconds, expected, command...
  local n=$1 s=$2 want=$3 got=''; shift 3
  for _ in $(seq $((s * 2))); do got=$("$@"); [ "$got" = "$want" ] && break; sleep 0.5; done
  is "$n" "$got" "$want"
}

P=$(api POST agents/pair '{"name":"compat"}')
"$NB" --config "$W/n.toml" init --state-dir "$W/n" >/dev/null; quiet "$NB" "$W/n.toml"
JOIN=$(j "d['join']" <<<"$P" | sed "s#^sudo ivm#$NB --config $W/n.toml#")
j "d['code']" <<<"$P" | bash -c "$JOIN --code-stdin" >/dev/null || no "pairing"
"$NB" --config "$W/n.toml" run 2>"$W/n.log" & N=$!
node() { api GET agents | j "d['agents'][0]['$1']"; }
until_is "node is online" 20 online node state
A=$(node id)
new_m=$(has "$MB") new_n=$(has "$NB")

T=$(api POST targets "{\"name\":\"web\",\"group\":\"custom\",\"protocol\":\"http\",\"host\":\"127.0.0.1\",\"port\":8004,\"path\":null,\"expect\":null,\"families\":\"v4\",\"interval_s\":60,\"timeout_ms\":2000,\"approved\":true,\"agent_id\":$A}" | j "d['id']")
latest() { api GET targets | j "[x['families'][0]['latest'] for x in d['targets'] if x['target']['id']==$T][0]$1"; }
until_is "a check runs on the node" 75 ok latest "['outcome']"

if [ "$new_m" = 1 ]; then
  is "a new node has only the monitors that were added" "$(api GET targets | j "sum(x['target']['agent_id']==$A for x in d['targets'])")" 1
  is "quality is reported" "$(api GET "targets/$T/quality" | j "d['state'] in ('healthy','waiting')")" True
  ask() { api POST diagnose "{\"kind\":\"$1\",\"subject\":\"$2\"}"; }
  view() { api GET "diagnose/$1" | j "d$2"; }
  D=$(ask monitor "$T")
  if [ "$new_n" = 1 ]; then
    t=$(latest "['ts_ms']")
    is "test now is accepted" "$(api POST "targets/$T/run" | j "d['queued']")" True
    # shellcheck disable=SC2329 # called by until_is
    newer() { latest "['ts_ms']>$t"; }
    until_is "test now runs before its schedule" 50 True newer
    id=$(j "d['id']" <<<"$D")
    until_is "a diagnosis runs on the node" 50 "done" view "$id" "['state']"
    is "its report says good" "$(view "$id" "['report']['verdict']")" good
    # The service of the monitor stops: the node finds the reason itself.
    kill "$V"
    id=$(ask monitor "$T" | j "d['id']")
    until_is "a failure is diagnosed on the node" 80 "done" view "$id" "['state']"
    is "its report names the cause" "$(view "$id" "['report']['explanation']['cause']")" port_closed
  else
    is "a diagnosis is refused for an old node" "$(j "'update IVM' in d['message']" <<<"$D")" True
  fi
  L=$(api POST targets '{"name":"here","group":"custom","protocol":"tcp","host":"127.0.0.1","port":20911,"path":null,"expect":null,"families":"v4","interval_s":60,"timeout_ms":2000,"approved":true}' | j "d['id']")
  id=$(ask monitor "$L" | j "d['id']")
  until_is "a diagnosis runs on the Mother" 30 "done" view "$id" "['state']"
fi
is "the node is still online" "$(node state)" online
if grep -iE 'panick|heartbeat (was )?refused' "$W/m.log" "$W/n.log"; then no "clean logs"; else ok "clean logs"; fi
exit $((fails > 0))
