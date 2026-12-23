#!/usr/bin/env bash
# Server node end to end on one host, synthetic only: a Mother instance (lab
# certificate, secret path) and a node instance pair with a one-time code,
# the node sends heartbeats and runs a TCP check the Mother assigned to it.
# Usage (as root): tests/agents/e2e.sh [evidence-dir]
set -uo pipefail
# No standard monitors: tests never contact public servers. Releases before
# 1.0.7 have none and do not know the setting.
quiet() { grep -q ^default_monitors "$2" && return; case "$("$1" --version)" in *" 1.0."[0-6]) ;; *) sed -i '/^\[collection\]/a default_monitors = false' "$2" ;; esac; }
BIN=${IVM_BIN:-$PWD/target/debug/ivm}
EV=${1:-$(mktemp -d)}; mkdir -p "$EV"
W=$(mktemp -d); PORT=17782; CODE=01258947
M="https://127.0.0.1:$PORT/IvmAgentTest01"; ORIGIN="https://127.0.0.1:$PORT"
PIDS=()
cleanup() { for p in "${PIDS[@]}"; do kill "$p" 2>/dev/null || true; done; rm -rf "$W"; }
trap cleanup EXIT
pass=0; fail=0
check() { if [ "$2" = 0 ]; then echo "PASS $1"; pass=$((pass+1)); else echo "FAIL $1${3:+ — $3}"; fail=$((fail+1)); fi; }

"$BIN" --config "$W/m.toml" init --state-dir "$W/m" >/dev/null; quiet "$BIN" "$W/m.toml"
"$BIN" --config "$W/m.toml" web setup --bind 127.0.0.1 --port $PORT --public-host 127.0.0.1 --allow 127.0.0.1/32 \
  --tls lab --panel-path IvmAgentTest01 --yes >/dev/null
printf '%s\n%s\n' $CODE $CODE | script -qec "$BIN --config $W/m.toml auth reset --custom" /dev/null >/dev/null
"$BIN" --config "$W/m.toml" run 2>"$W/m.log" & PIDS+=($!)
for _ in $(seq 50); do (exec 3<>/dev/tcp/127.0.0.1/$PORT) 2>/dev/null && break; sleep 0.2; done
CA="$W/m/tls/lab-ca.pem"
C=(curl -s --cacert "$CA" -b "$W/jar" -c "$W/jar" -H "Origin: $ORIGIN" -H 'Content-Type: application/json')
"${C[@]}" -X POST "$M/api/v1/auth/login" -d "{\"pin\":\"$CODE\"}" >/dev/null
CSRF=$("${C[@]}" "$M/api/v1/session" | python3 -c 'import sys,json;print(json.load(sys.stdin)["csrf"])')
api() { local m=$1 p=$2; shift 2; "${C[@]}" -X "$m" -H "X-CSRF-Token: $CSRF" "$M$p" "$@"; }

P=$(api POST /api/v1/agents/pair -d '{"name":"Edge 01"}'); echo "$P" | sed 's/"code":"[^"]*"/"code":"<redacted>"/' >"$EV/01-pair.json"
PCODE=$(echo "$P" | python3 -c 'import sys,json;print(json.load(sys.stdin)["code"])')
JOIN=$(echo "$P" | python3 -c 'import sys,json;print(json.load(sys.stdin)["join"])')
FP=$(echo "$JOIN" | sed -n 's/.*--ca-sha256 \([0-9a-f]*\).*/\1/p')
WANT=$(openssl x509 -in "$CA" -outform DER | sha256sum | cut -d' ' -f1)
[ "$FP" = "$WANT" ] && echo "$JOIN" | grep -q -- "--server '$M'"; check "join command names the server and pins the Mother CA" $?
[ "$(api GET /api/v1/agents | python3 -c 'import sys,json;print(len(json.load(sys.stdin)["agents"]))')" = 0 ]; check "a pairing alone adds no node" $?

"$BIN" --config "$W/n.toml" init --state-dir "$W/n" >/dev/null; quiet "$BIN" "$W/n.toml"
# As installed: root pairs, an unprivileged account runs the service.
SVC=nobody; chmod 711 "$W"; cp "$BIN" "$W/ivm"; chmod 755 "$W/ivm"; chmod 644 "$W/n.toml"; chown -R $SVC "$W/n"
svc() { setpriv --reuid "$SVC" --regid "$(id -g $SVC)" --clear-groups -- "$W/ivm" --config "$W/n.toml" "$@"; }
BAD=$(printf 'ab%.0s' $(seq 32))
echo "$PCODE" | "$BIN" --config "$W/n.toml" node join --server "$M" --ca-sha256 "$BAD" --code-stdin >"$EV/02-wrong-pin.txt" 2>&1
[ $? -ne 0 ] && grep -q "certificate was not accepted" "$EV/02-wrong-pin.txt" && [ ! -f "$W/n/node.json" ]; check "a wrong CA pin is refused before the code is sent" $?
echo "WRONG-CODE1" | "$BIN" --config "$W/n.toml" node join --server "$M" --ca-sha256 "$FP" --code-stdin >"$EV/03-wrong-code.txt" 2>&1
[ $? -ne 0 ] && grep -q "wrong, already used or expired" "$EV/03-wrong-code.txt"; check "a wrong code is refused" $?
echo "$PCODE" | "$BIN" --config "$W/n.toml" node join --server "$M" --ca-sha256 "$FP" --code-stdin >"$EV/04-join.txt" 2>&1
[ $? = 0 ] && grep -q 'Paired as "Edge 01"' "$EV/04-join.txt"; check "the node pairs with the one-time code" $?
[ "$(stat -c %a "$W/n/node.json")" = 600 ] && ! grep -q "token" "$W/n/node.json"; check "node settings are private and hold no token (sealed in the node database)" $?
[ "$(stat -c %U "$W/n/node.json" "$W"/n/ivm.db* | sort -u)" = $SVC ]; check "after pairing as root every node file belongs to the service account" $? "$(ls -l "$W/n")"
"$BIN" --config "$W/n2.toml" init --state-dir "$W/n2" >/dev/null; quiet "$BIN" "$W/n2.toml"
echo "$PCODE" | "$BIN" --config "$W/n2.toml" node join --server "$M" --ca-sha256 "$FP" --code-stdin >"$EV/05-reuse.txt" 2>&1
[ $? -ne 0 ]; check "the code cannot be used twice" $?

python3 -c "import socket,time;s=socket.socket();s.setsockopt(socket.SOL_SOCKET,socket.SO_REUSEADDR,1);s.bind(('127.0.0.1',17798));s.listen(50);time.sleep(600)" & PIDS+=($!)
AID=$(api GET /api/v1/agents | python3 -c 'import sys,json;print(json.load(sys.stdin)["agents"][0]["id"])')
T=$(api POST /api/v1/targets -d "{\"name\":\"From edge\",\"group\":\"custom\",\"protocol\":\"tcp\",\"host\":\"127.0.0.1\",\"port\":17798,\"path\":null,\"expect\":null,\"families\":\"v4\",\"interval_s\":10,\"timeout_ms\":2000,\"approved\":true,\"agent_id\":$AID}")
TID=$(echo "$T" | python3 -c 'import sys,json;print(json.load(sys.stdin)["id"])')
FC=$(api POST "/api/v1/targets/$TID/first" -o /dev/null -w '%{http_code}')
[ "$FC" = 202 ]; check "the Mother does not run a node's check itself (first check queued, HTTP $FC)" $?

# What 1.0.3 left behind: the service must say so, not claim "not paired".
chown root "$W/n/node.json"
"$BIN" --config "$W/n.toml" node status >"$EV/08a-misowned.txt" 2>&1; [ $? -ne 0 ] && grep -q "ivm node repair" "$EV/08a-misowned.txt"; check "node status names an unreadable pairing" $?
svc run 2>"$W/n.log" & NPID=$!; PIDS+=($NPID)
sleep 3; grep -q "node.json" "$W/n.log"; check "the service reports the unreadable pairing" $?
"$BIN" --config "$W/n.toml" node repair >"$EV/08b-repair.txt" 2>&1; [ "$(stat -c %U:%a "$W/n/node.json")" = $SVC:600 ]; check "node repair gives the pairing back, still private" $?
ok=1; for _ in $(seq 40); do
  S=$(api GET /api/v1/agents); echo "$S" >"$EV/06-agents.json"
  R=$(api GET "/api/v1/targets/$TID/history?range=6h")
  if echo "$S" | grep -q '"state":"online"' && echo "$S" | grep -q '"cpu_pct":[0-9]' && echo "$R" | grep -q '"ok":[1-9]'; then ok=0; break; fi
  sleep 2
done
echo "$R" >"$EV/07-target-history.json"
check "heartbeat: node online with CPU and memory, its check result stored on the Mother" $ok "$(tail -c 300 "$EV/06-agents.json")"
"$BIN" --config "$W/n.toml" node status >"$EV/08-status.txt" 2>&1; grep -q "Last heartbeat: 20" "$EV/08-status.txt"; check "node status shows the last heartbeat" $?
"$BIN" --config "$W/n.toml" node logs >"$EV/08c-logs.txt" 2>&1; grep -q " connected" "$EV/08c-logs.txt"; check "node logs show the connection" $?
[ "$(stat -c %U "$W/n/node-status.json")" = $SVC ]; check "the service writes its own status" $?
! grep -qiE "token|$PCODE" "$W/n.log" "$W/m.log"; check "neither log contains the code or token" $?

H=$(api GET "/api/v1/agents/$AID/history?range=6h" | python3 -c 'import sys,json;print(len(json.load(sys.stdin)["points"]))')
[ "$H" -ge 1 ]; check "resource history recorded ($H samples)" $?
api DELETE "/api/v1/agents/$AID" >/dev/null
sleep 33
"$BIN" --config "$W/n.toml" node status >"$EV/09-revoked.txt" 2>&1; grep -q "removed on the Mother" "$EV/09-revoked.txt"; check "after removal on the Mother the node's token stops working" $?
[ "$(api GET /api/v1/targets | grep -c "From edge")" = 0 ]; check "removing the node removes its checks" $?
unauth=$(curl -s -o /dev/null -w '%{http_code}' --cacert "$CA" -H "Origin: $ORIGIN" -H 'Content-Type: application/json' -X POST "$M/agent/v1/heartbeat" -d '{}')
[ "$unauth" = 401 ]; check "heartbeat without a token is refused (HTTP $unauth)" $?
echo "$pass passed, $fail failed" | tee "$EV/summary.txt"
[ $fail = 0 ]
