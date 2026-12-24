#!/bin/bash
# One measurement of a Mother and its nodes under a named load, as one line of
# tab-separated values, to compare IVM versions under identical conditions.
# Runs without internet access and with throwaway keys.
#
#   unshare -n tests/perf/compare.sh IVM-BINARY LABEL idle|normal|high|many|nodes|configs|failures|tools [SECONDS]
#
# tools: 106 monitors while single tools run, from the Mother and the node in turn
set -eu
# No standard monitors: tests never contact public servers. Releases before
# 1.0.7 have none and do not know the setting.
quiet() { grep -q ^default_monitors "$2" && return; case "$("$1" --version)" in *" 1.0."[0-6]) ;; *) sed -i '/^\[collection\]/a default_monitors = false' "$2" ;; esac; }
B=$(readlink -f "$1") LABEL=$2 LOAD=$3 T=${4:-60}
W=$(mktemp -d); PIDS=(); trap 'kill "${PIDS[@]}" 2>/dev/null || true; wait 2>/dev/null || true; rm -rf "$W"' EXIT
export NO_PROXY=127.0.0.1 no_proxy=127.0.0.1 MALLOC_ARENA_MAX=1
ip link set lo up; echo "0 2147483647" >/proc/sys/net/ipv4/ping_group_range 2>/dev/null || true
PIN=01258947 O=https://127.0.0.1:20911 P=/IvmPerfLab0001
j() { python3 -c "import json,sys; d=json.load(sys.stdin); print($1)"; }
mkdir "$W/www"; echo ok >"$W/www/index.html"
# The usual five waiting connections of http.server overflow when many checks start together.
python3 -c 'import functools, http.server as h, sys
h.ThreadingHTTPServer.request_queue_size = 512
h.ThreadingHTTPServer(("0.0.0.0", 8004), functools.partial(h.SimpleHTTPRequestHandler, directory=sys.argv[1])).serve_forever()' "$W/www" >/dev/null 2>&1 & PIDS+=($!)
"$B" --config "$W/m.toml" init --state-dir "$W/m" >/dev/null; quiet "$B" "$W/m.toml"
"$B" --config "$W/m.toml" web setup --bind 127.0.0.1 --port 20911 --public-host 127.0.0.1 --allow 127.0.0.1/32 --tls lab --panel-path "${P#/}" --yes >/dev/null 2>&1
printf '%s\n%s\n' $PIN $PIN | script -qec "$B --config $W/m.toml auth reset --custom" /dev/null >/dev/null
export SSL_CERT_FILE="$W/m/tls/lab-ca.pem"
"$B" --config "$W/m.toml" run 2>"$W/m.log" & M=$!; PIDS+=("$M")
req() { curl -s --cacert "$W/m/tls/lab-ca.pem" -b "$W/jar" -c "$W/jar" -H "Origin: $O" -H 'Content-Type: application/json' "$@"; }
for _ in $(seq 50); do req -o /dev/null "$O$P/" && break; sleep 0.2; done
START=$(awk '/VmHWM/{print $2/1024}' "/proc/$M/status")
CS=$(req -X POST "$O$P/api/v1/auth/login" -d "{\"pin\":\"$PIN\"}" | j "d['csrf']")
api() { req -X "$1" -H "X-CSRF-Token: $CS" "$O$P/api/v1/$2" ${3:+-d "$3"}; }
NODES=1; [ "$LOAD" != nodes ] || NODES=5
for i in $(seq $NODES); do
  R=$(api POST agents/pair "{\"name\":\"n$i\"}"); "$B" --config "$W/n$i.toml" init --state-dir "$W/n$i" >/dev/null; quiet "$B" "$W/n$i.toml"
  JOIN=$(j "d['join']" <<<"$R" | sed "s#^sudo ivm#$B --config $W/n$i.toml#"); j "d['code']" <<<"$R" | bash -c "$JOIN --code-stdin" >/dev/null
  "$B" --config "$W/n$i.toml" run 2>"$W/n$i.log" & PIDS+=($!); [ "$i" -gt 1 ] || N=$!
done
sleep 3
EVERY=60; case $LOAD in high | many | failures | tools) EVERY=10 ;; esac
add() { # source protocol host port
  local path=null; [ "$2" != https ] || path="\"$P/\""
  api POST targets "{\"name\":\"$2-$3-$4\",\"group\":\"custom\",\"protocol\":\"$2\",\"host\":\"$3\",\"port\":$4,\"path\":$path,\"expect\":null,\"families\":\"v4\",\"interval_s\":$EVERY,\"timeout_ms\":2000,\"approved\":true,\"agent_id\":$1}" >/dev/null
}
if [ "$LOAD" != idle ]; then
  for who in null $(api GET agents | j "' '.join(str(a['id']) for a in d['agents'])"); do
    if [ "$LOAD" = failures ]; then for p in 9 10 11 12 13 14; do add "$who" tcp 127.0.0.1 $p; done
    else add "$who" icmp 127.0.0.1 null; add "$who" icmp 127.0.0.2 null; add "$who" tcp 127.0.0.1 8004; add "$who" http 127.0.0.1 8004; add "$who" https 127.0.0.1 20911; add "$who" tcp 127.0.0.1 20911; fi
  done
fi
if [ "$LOAD" = many ] || [ "$LOAD" = tools ]; then for p in $(seq 100); do add null tcp "127.0.1.$p" 8004; done; fi
if [ "$LOAD" = configs ]; then
  python3 - >"$W/feed.json" <<'PY'
import json
links = "\n".join(f"hysteria2://synthetic-{i}@192.0.2.{i % 250 + 1}:443?sni=vpn{i}.example.com#Config-{i}" for i in range(200))
print(json.dumps({"url": "", "content": links, "name": "lab", "interval_s": 86400, "test_interval_s": 60, "approve": True}))
PY
  req -X POST -H "X-CSRF-Token: $CS" "$O$P/api/v1/subscriptions" -d @"$W/feed.json" >/dev/null
fi
sleep 12
if [ "$LOAD" = tools ]; then
  A=$(api GET agents | j "d['agents'][0]['id']")
  (while :; do for t in mtu route; do for who in null "$A"; do
    api POST tools "{\"source\":$who,\"run\":{\"tool\":\"$t\",\"target\":\"127.0.0.1\"}}" >/dev/null || true; sleep 6.2; done; done; done) & PIDS+=($!)
fi
python3 - "$M" "$N" "$T" "$W" "$LABEL" "$LOAD" "$B" "$START" <<'PY'
import os, sqlite3, statistics, sys, time
m, n, secs = map(int, sys.argv[1:4]); w, label, load, binary, start = sys.argv[4:]
def st(p, k): return next(int(l.split()[1]) / 1024 for l in open(f"/proc/{p}/status") if l.startswith(k + ":"))
def pss(p): return next(int(l.split()[1]) / 1024 for l in open(f"/proc/{p}/smaps_rollup") if l.startswith("Pss:"))
def cpu(p): f = open(f"/proc/{p}/stat").read().rsplit(")", 1)[1].split(); return (int(f[11]) + int(f[12])) / os.sysconf("SC_CLK_TCK")
def wr(p): return next(int(l.split()[1]) for l in open(f"/proc/{p}/io") if l.startswith("write_bytes"))
def db(d):
    c = sqlite3.connect(f"file:{w}/{d}/ivm.db?mode=ro", uri=True); g = lambda x: c.execute("PRAGMA " + x).fetchone()[0]
    return (g("page_count") - g("freelist_count")) * g("page_size")
def lo(): return int(next(l for l in open("/proc/net/dev") if l.strip().startswith("lo:")).split(":")[1].split()[0])
P = {"mother": (m, "m"), "node": (n, "n1")}; a = {k: (cpu(p), wr(p), db(d)) for k, (p, d) in P.items()}; l0, t0 = lo(), time.time(); rss = {k: [] for k in P}
while time.time() - t0 < secs:
    for k, (p, _) in P.items(): rss[k].append(st(p, "VmRSS"))
    time.sleep(1)
took = time.time() - t0; begin = int(t0 * 1000)
c = sqlite3.connect(f"file:{w}/m/ivm.db?mode=ro", uri=True)
# Slots without a result: between the first and the last one of each monitor,
# and everything of a monitor without any. One slot at each end may be under
# way. Nodes deliver theirs with a delay, so only the Mother is counted.
now = int(time.time() * 1000)
got, missed = 0, 0
for t, every in c.execute("SELECT id, interval_s * 1000 FROM targets WHERE agent_id IS NULL").fetchall():
    slots = {r[0] for r in c.execute("SELECT slot_start_ms FROM check_results WHERE target_id = ? AND ts_ms >= ?", (t, begin - every))}
    due = range((begin // every + 1) * every, now - every - 5000, every)
    got += len(slots)
    lost = [x for x in due if x not in slots]
    missed += len(lost)
    if lost:
        print(f"monitor {t} has no result for", *(f"{(x - begin) / 1000:.0f} s" for x in lost), file=sys.stderr)
if missed:  # did the whole machine stand still, or only these monitors?
    ts = sorted(r[0] for r in c.execute("SELECT ts_ms FROM check_results WHERE ts_ms >= ?", (begin,)))
    gaps = sorted(((y - x, x - begin) for x, y in zip(ts, ts[1:])), reverse=True)[:3]
    print("longest pauses between any two results:", *(f"{g} ms at {at / 1000:.0f} s" for g, at in gaps), file=sys.stderr)
wrong = c.execute("SELECT COUNT(*) FROM check_results WHERE ts_ms >= ? AND (outcome = 'ok') <> ?", (begin, load != "failures")).fetchone()[0]
for row in c.execute("SELECT t.name, r.outcome, r.stage, r.reason, r.latency_ms, r.ts_ms - ? FROM check_results r JOIN targets t ON t.id = r.target_id WHERE r.ts_ms >= ? AND (r.outcome = 'ok') <> ? LIMIT 5", (begin, begin, load != "failures")):
    print("wrong result:", *row, file=sys.stderr)
for k, (p, d) in P.items():
    print("\t".join(str(x) for x in [label, load, k, f"{statistics.median(rss[k]):.1f}", f"{pss(p):.1f}", f"{st(p, 'RssAnon'):.1f}", f"{max(rss[k]):.1f}", f"{st(p, 'VmHWM'):.1f}", f"{float(start):.1f}" if k == "mother" else "-", f"{100 * (cpu(p) - a[k][0]) / took:.2f}", int(st(p, "Threads") * 1024), len(os.listdir(f"/proc/{p}/fd")), f"{(wr(p) - a[k][1]) / took * 60 / 1e6:.2f}", f"{(db(d) - a[k][2]) / took * 86400 / 1e6:.0f}", f"{(lo() - l0) / took / 1000:.1f}", f"{missed}/{missed + got}" if k == "mother" else "-", wrong if k == "mother" else "-", f"{os.path.getsize(binary) / 1e6:.1f}"]))
PY
