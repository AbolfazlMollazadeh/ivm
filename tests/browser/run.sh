#!/bin/bash
# Reproducible browser test: builds IVM, starts a throwaway instance with a
# lab certificate on 127.0.0.1, sets a known test PIN through the real
# `ivm auth reset --custom` terminal flow, and runs tests/browser/login.mjs.
# Requires: cargo, node with the `playwright` package resolvable through
# NODE_PATH, Google Chrome, and `script` (util-linux).
set -eu
ROOT=$(cd "$(dirname "$0")/../.." && pwd)
EVIDENCE=${1:-"$ROOT/docs/evidence/phase-2"}
cd "$ROOT"
cargo build --locked
BIN="$ROOT/target/debug/ivm"
WORK=$(mktemp -d)
PORT=${IVM_BROWSER_PORT:-17780}
trap 'kill "$PID" 2>/dev/null || true; rm -rf "$WORK"' EXIT

"$BIN" --config "$WORK/c.toml" init --state-dir "$WORK/state" >/dev/null
"$BIN" --config "$WORK/c.toml" web setup --bind 127.0.0.1 --port "$PORT" --public-host 127.0.0.1 \
  --allow 127.0.0.1/32 --tls lab --yes >/dev/null
printf '012589\n012589\n' | script -qec "$BIN --config $WORK/c.toml auth reset --custom" /dev/null >/dev/null

"$BIN" --config "$WORK/c.toml" run 2>"$WORK/engine.log" &
PID=$!
i=0
until (exec 3<>"/dev/tcp/127.0.0.1/$PORT") 2>/dev/null; do
  i=$((i + 1)); [ $i -gt 100 ] && { cat "$WORK/engine.log"; exit 1; }; sleep 0.1
done
node tests/browser/dashboard.mjs "https://127.0.0.1:$PORT" "$EVIDENCE"
node tests/browser/panels.mjs "https://127.0.0.1:$PORT" "$EVIDENCE"
node tests/browser/alerts.mjs "https://127.0.0.1:$PORT" "$EVIDENCE"
node tests/browser/login.mjs "https://127.0.0.1:$PORT" "$EVIDENCE" "$BIN" "$WORK/c.toml"
