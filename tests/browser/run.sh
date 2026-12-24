#!/bin/bash
# Reproducible browser test: builds IVM, starts a throwaway instance with a
# lab certificate on 127.0.0.1, sets a known test PIN through the real
# `ivm auth reset --custom` terminal flow, and runs tests/browser/login.mjs.
# IVM_ONLY=subs.mjs (or a list) runs only those files.
# Requires: cargo, node with the `playwright` package resolvable through
# NODE_PATH, Google Chrome, and `script` (util-linux).
set -eu
# No standard monitors: tests never contact public servers. Releases before
# 1.0.7 have none and do not know the setting.
quiet() { grep -q ^default_monitors "$2" && return; case "$("$1" --version)" in *" 1.0."[0-6]) ;; *) sed -i '/^\[collection\]/a default_monitors = false' "$2" ;; esac; }
ROOT=$(cd "$(dirname "$0")/../.." && pwd)
EVIDENCE=${1:-"$ROOT/docs/evidence/phase-2"}
cd "$ROOT"
cargo build --locked
BIN="$ROOT/target/debug/ivm"
WORK=$(mktemp -d)
PORT=${IVM_BROWSER_PORT:-17780}
trap 'kill "$PID" 2>/dev/null || true; rm -rf "$WORK"' EXIT
export IVM_SHOES
ONLY=" ${IVM_ONLY:-} "
# Run one file unless IVM_ONLY leaves it out.
t() {
  case "$ONLY" in "  " | *" $1 "*) ;; *) echo "SKIP $1: not in IVM_ONLY"; return 0 ;; esac
  f=$1; shift
  node "tests/browser/$f" "$@"
}

"$BIN" --config "$WORK/c.toml" init --state-dir "$WORK/state" >/dev/null; quiet "$BIN" "$WORK/c.toml"
"$BIN" --config "$WORK/c.toml" web setup --bind 127.0.0.1 --port "$PORT" --public-host 127.0.0.1 \
  --allow 127.0.0.1/32 --tls lab --panel-path IvmBrowserTest01 --yes >/dev/null
printf '01258947\n01258947\n' | script -qec "$BIN --config $WORK/c.toml auth reset --custom" /dev/null >/dev/null

# Test-only trust: the engine also trusts the throwaway lab CA so it can
# fetch the local feed and reach the local destination (subs.mjs).
cat /etc/ssl/certs/ca-certificates.crt "$WORK/state/tls/lab-ca.pem" > "$WORK/roots.pem" 2>/dev/null || cp "$WORK/state/tls/lab-ca.pem" "$WORK/roots.pem"
SSL_CERT_FILE="$WORK/roots.pem" "$BIN" --config "$WORK/c.toml" run 2>"$WORK/engine.log" &
PID=$!
i=0
until (exec 3<>"/dev/tcp/127.0.0.1/$PORT") 2>/dev/null; do
  i=$((i + 1)); [ $i -gt 100 ] && { cat "$WORK/engine.log"; exit 1; }; sleep 0.1
done
t focus-styles.mjs "https://127.0.0.1:$PORT/IvmBrowserTest01" "$EVIDENCE"
t dashboard.mjs "https://127.0.0.1:$PORT/IvmBrowserTest01" "$EVIDENCE"
t overview.mjs "https://127.0.0.1:$PORT/IvmBrowserTest01" "$EVIDENCE"
t perf.mjs "https://127.0.0.1:$PORT/IvmBrowserTest01" "$EVIDENCE" 300
t panels.mjs "https://127.0.0.1:$PORT/IvmBrowserTest01" "$EVIDENCE"
t router.mjs "https://127.0.0.1:$PORT/IvmBrowserTest01" "$EVIDENCE"
t network-tools.mjs "https://127.0.0.1:$PORT/IvmBrowserTest01" "$EVIDENCE"
t monitoring.mjs "https://127.0.0.1:$PORT/IvmBrowserTest01" "$EVIDENCE" "$WORK/state/ivm.db"
t alerts.mjs "https://127.0.0.1:$PORT/IvmBrowserTest01" "$EVIDENCE"
t layout.mjs "https://127.0.0.1:$PORT/IvmBrowserTest01" "$EVIDENCE"
t nodes.mjs "https://127.0.0.1:$PORT/IvmBrowserTest01" "$EVIDENCE" "$BIN"
# Subscriptions end to end (needs the pinned test engine: IVM_SHOES).
if [ -n "${IVM_SHOES:-}" ] && [ -x "$IVM_SHOES" ]; then
  T="$WORK/state/tls"
  t subs.mjs "https://127.0.0.1:$PORT/IvmBrowserTest01" "$EVIDENCE" "$T/lab-ca.pem" "$T/server.pem" "$T/server.key" "$IVM_SHOES"
else
  echo "SKIP subs.mjs: set IVM_SHOES to the pinned shoes binary"
fi
t login.mjs "https://127.0.0.1:$PORT/IvmBrowserTest01" "$EVIDENCE" "$BIN" "$WORK/c.toml"

# Server & Network page: needs an instance without targets, so a second
# throwaway instance is started after the first one is stopped.
kill "$PID" 2>/dev/null || true; wait "$PID" 2>/dev/null || true
W2="$WORK/second"; mkdir -p "$W2"
"$BIN" --config "$W2/c.toml" init --state-dir "$W2/state" >/dev/null; quiet "$BIN" "$W2/c.toml"
"$BIN" --config "$W2/c.toml" web setup --bind 127.0.0.1 --port "$PORT" --public-host 127.0.0.1 \
  --allow 127.0.0.1/32 --tls lab --panel-path IvmBrowserTest01 --yes >/dev/null
printf '01258947\n01258947\n' | script -qec "$BIN --config $W2/c.toml auth reset --custom" /dev/null >/dev/null
"$BIN" --config "$W2/c.toml" run 2>"$W2/engine.log" &
PID=$!
i=0
until (exec 3<>"/dev/tcp/127.0.0.1/$PORT") 2>/dev/null; do
  i=$((i + 1)); [ $i -gt 100 ] && { cat "$W2/engine.log"; exit 1; }; sleep 0.1
done
python3 -m http.server --bind 127.0.0.1 $((PORT + 1)) >/dev/null 2>&1 &
HTTP_PID=$!
trap 'kill "$PID" "$HTTP_PID" 2>/dev/null || true; rm -rf "$WORK"' EXIT
t server.mjs "https://127.0.0.1:$PORT/IvmBrowserTest01" "$EVIDENCE" $((PORT + 1))

# Telegram proxy: a test-hooks build talks to a local fake Bot API instead of
# Telegram (IVM_HOOKS_BIN; release builds have no such switch).
if [ -n "${IVM_HOOKS_BIN:-}" ] && [ -x "$IVM_HOOKS_BIN" ]; then
  kill "$PID" 2>/dev/null || true; wait "$PID" 2>/dev/null || true
  W3="$WORK/third"; mkdir -p "$W3"; API=$((PORT + 19))
  "$IVM_HOOKS_BIN" --config "$W3/c.toml" init --state-dir "$W3/state" >/dev/null; quiet "$IVM_HOOKS_BIN" "$W3/c.toml"
  "$IVM_HOOKS_BIN" --config "$W3/c.toml" web setup --bind 127.0.0.1 --port "$PORT" --public-host 127.0.0.1 \
    --allow 127.0.0.1/32 --tls lab --panel-path IvmBrowserTest01 --yes >/dev/null
  printf '01258947\n01258947\n' | script -qec "$IVM_HOOKS_BIN --config $W3/c.toml auth reset --custom" /dev/null >/dev/null
  SSL_CERT_FILE="$W3/state/tls/lab-ca.pem" IVM_TEST_TELEGRAM_API="https://127.0.0.1:$API" "$IVM_HOOKS_BIN" --config "$W3/c.toml" run 2>"$W3/engine.log" &
  PID=$!
  i=0
  until (exec 3<>"/dev/tcp/127.0.0.1/$PORT") 2>/dev/null; do
    i=$((i + 1)); [ $i -gt 100 ] && { cat "$W3/engine.log"; exit 1; }; sleep 0.1
  done
  t telegram-proxy.mjs "https://127.0.0.1:$PORT/IvmBrowserTest01" "$EVIDENCE" "$W3/state/tls/server.pem" "$W3/state/tls/server.key" "$API"
else
  echo "SKIP telegram-proxy.mjs: set IVM_HOOKS_BIN to a build with --features test-hooks"
fi
