#!/bin/bash
# Runs network.mjs against a throwaway Mother and one paired node on
# loopback. Needs what run.sh needs, and python3 for a local web server.
set -eu
ROOT=$(cd "$(dirname "$0")/../.." && pwd); cd "$ROOT"
EVIDENCE=${1:-"$ROOT/target/browser-network"}
cargo build --locked
BIN=$ROOT/target/debug/ivm W=$(mktemp -d) PORT=${IVM_NETWORK_PORT:-17790} P=IvmBrowserNet001 PIDS=()
trap 'kill "${PIDS[@]}" 2>/dev/null || true; wait 2>/dev/null || true; rm -rf "$W"' EXIT
export NO_PROXY=127.0.0.1 no_proxy=127.0.0.1
"$BIN" --config "$W/m.toml" init --state-dir "$W/m" >/dev/null
"$BIN" --config "$W/m.toml" web setup --bind 127.0.0.1 --port "$PORT" --public-host 127.0.0.1 \
  --allow 127.0.0.1/32 --tls lab --panel-path $P --yes >/dev/null 2>&1
printf '01258947\n01258947\n' | script -qec "$BIN --config $W/m.toml auth reset --custom" /dev/null >/dev/null
mkdir "$W/www"; python3 -m http.server $((PORT + 1)) --bind 127.0.0.1 --directory "$W/www" >/dev/null 2>&1 & PIDS+=($!)
"$BIN" --config "$W/m.toml" run 2>"$W/m.log" & PIDS+=($!)
O=https://127.0.0.1:$PORT
req() { curl -s --cacert "$W/m/tls/lab-ca.pem" -b "$W/jar" -c "$W/jar" -H "Origin: $O" -H 'Content-Type: application/json' "$@"; }
for _ in $(seq 50); do req -o /dev/null "$O/$P/" && break; sleep 0.2; done
get() { python3 -c "import json,sys; print(json.load(sys.stdin)['$1'])"; }
CS=$(req -X POST "$O/$P/api/v1/auth/login" -d '{"pin":"01258947"}' | get csrf)
J=$(req -X POST -H "X-CSRF-Token: $CS" "$O/$P/api/v1/agents/pair" -d '{"name":"Edge One"}')
"$BIN" --config "$W/n.toml" init --state-dir "$W/n" >/dev/null
CMD=$(get join <<<"$J" | sed "s#^sudo ivm#$BIN --config $W/n.toml#")
# Joining needs root; a user namespace is enough for a throwaway directory.
AS=(); [ "$(id -u)" = 0 ] || AS=(unshare --user --map-root-user)
get code <<<"$J" | "${AS[@]}" bash -c "$CMD --code-stdin" >/dev/null
"$BIN" --config "$W/n.toml" run 2>"$W/n.log" & PIDS+=($!)
sleep 4
node tests/browser/network.mjs "$O/$P" "$EVIDENCE" "Edge One" 9 $((PORT + 1))
