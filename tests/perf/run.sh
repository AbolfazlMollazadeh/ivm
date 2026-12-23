#!/bin/bash
# Resource use of a Mother (dashboard on) and one server node with monitors,
# measured on this machine. Fails when a limit is exceeded. Runs without
# internet access and with throwaway keys; takes a little over a minute.
#
#   unshare -n tests/perf/run.sh IVM-BINARY [SECONDS]
set -eu
B=$(readlink -f "$1") T=${2:-60}
W=$(mktemp -d); M='' N='' V=''
trap 'kill $N $M $V 2>/dev/null || true; wait 2>/dev/null || true; rm -rf "$W"' EXIT
export NO_PROXY=127.0.0.1 no_proxy=127.0.0.1
ip link set lo up
echo "0 2147483647" >/proc/sys/net/ipv4/ping_group_range 2>/dev/null || true
PIN=01258947 O=https://127.0.0.1:20911 P=/IvmPerfLab0001
j() { python3 -c "import json,sys; d=json.load(sys.stdin); print($1)"; }
mkdir "$W/www"; echo ok >"$W/www/index.html"
python3 -m http.server 8004 --bind 127.0.0.1 --directory "$W/www" >/dev/null 2>&1 & V=$!
"$B" --config "$W/m.toml" init --state-dir "$W/m" >/dev/null
"$B" --config "$W/m.toml" web setup --bind 127.0.0.1 --port 20911 --public-host 127.0.0.1 \
  --allow 127.0.0.1/32 --tls lab --panel-path "${P#/}" --yes >/dev/null 2>&1
printf '%s\n%s\n' $PIN $PIN | script -qec "$B --config $W/m.toml auth reset --custom" /dev/null >/dev/null
"$B" --config "$W/m.toml" run 2>"$W/m.log" & M=$!
req() { curl -s --cacert "$W/m/tls/lab-ca.pem" -b "$W/jar" -c "$W/jar" -H "Origin: $O" -H 'Content-Type: application/json' "$@"; }
for _ in $(seq 50); do req -o /dev/null "$O$P/" && break; sleep 0.2; done
CS=$(req -X POST "$O$P/api/v1/auth/login" -d "{\"pin\":\"$PIN\"}" | j "d['csrf']")
api() { req -X "$1" -H "X-CSRF-Token: $CS" "$O$P/api/v1/$2" ${3:+-d "$3"}; }
R=$(api POST agents/pair '{"name":"perf"}')
"$B" --config "$W/n.toml" init --state-dir "$W/n" >/dev/null
JOIN=$(j "d['join']" <<<"$R" | sed "s#^sudo ivm#$B --config $W/n.toml#")
j "d['code']" <<<"$R" | bash -c "$JOIN --code-stdin" >/dev/null
"$B" --config "$W/n.toml" run 2>"$W/n.log" & N=$!
sleep 3
A=$(api GET agents | j "d['agents'][0]['id']")
for who in null "$A"; do
  for t in icmp:127.0.0.1:null icmp:127.0.0.2:null tcp:127.0.0.1:8004 http:127.0.0.1:8004 https:127.0.0.1:20911 tls:127.0.0.1:20911; do
    IFS=: read -r proto host port <<<"$t"
    api POST targets "{\"name\":\"$t\",\"group\":\"custom\",\"protocol\":\"$proto\",\"host\":\"$host\",\"port\":$port,\"path\":null,\"expect\":null,\"families\":\"v4\",\"interval_s\":10,\"timeout_ms\":2000,\"approved\":true,\"agent_id\":$who}" >/dev/null
  done
done
sleep 12
python3 - "$M" "$N" "$T" "$W" "$B" <<'PY'
import os, sqlite3, subprocess, sys, time
m, n, secs, w, binary = int(sys.argv[1]), int(sys.argv[2]), int(sys.argv[3]), sys.argv[4], sys.argv[5]
def tree(p):
    kids = subprocess.run(["ps", "-o", "pid=", "--ppid", str(p)], capture_output=True, text=True).stdout.split()
    return [p] + [x for k in kids for x in tree(int(k))]
def field(p, name):
    for l in open(f"/proc/{p}/status"):
        if l.startswith(name + ":"): return int(l.split()[1]) / 1024
    return 0.0
def cpu(p): f = open(f"/proc/{p}/stat").read().rsplit(")", 1)[1].split(); return (int(f[11]) + int(f[12])) / os.sysconf("SC_CLK_TCK")
def written(p):
    try: return int(next(l for l in open(f"/proc/{p}/io") if l.startswith("write_bytes")).split()[1])
    except (OSError, StopIteration): return 0
def db(d):  # pages in use; the write-ahead log grows and shrinks on its own
    c = sqlite3.connect(f"file:{w}/{d}/ivm.db?mode=ro", uri=True); g = lambda x: c.execute("PRAGMA " + x).fetchone()[0]
    return (g("page_count") - g("freelist_count")) * g("page_size")
def lo(): return int(next(l for l in open("/proc/net/dev") if l.strip().startswith("lo:")).split(":")[1].split()[0])
who = {"Mother": (m, "m", 64), "Node": (n, "n", 20)}
a = {k: (cpu(p), written(p), db(d)) for k, (p, d, _) in who.items()}; l0 = lo(); t0 = time.time(); peak = dict.fromkeys(who, 0.0)
while time.time() - t0 < secs:
    for k, (p, _, _) in who.items():
        peak[k] = max(peak[k], sum(field(x, "VmRSS") for x in tree(p)))
    time.sleep(1)
took = time.time() - t0; bad = []
size = os.path.getsize(binary) / 1e6
print(f"binary {size:.1f} MB; loopback traffic {(lo() - l0) / took / 1000:.1f} kB/s; window {took:.0f} s")
print(f"{'':8}{'memory now':>12}{'peak in window':>16}{'peak ever':>12}{'limit':>8}{'CPU of 1 core':>15}{'disk writes':>13}{'database':>14}  anonymous/file")
for k, (p, d, limit) in who.items():
    now = sum(field(x, "VmRSS") for x in tree(p)); c, wr, dbs = a[k]; pct = 100 * (cpu(p) - c) / took
    print(f"{k:8}{now:9.1f} MB{peak[k]:13.1f} MB{field(p, 'VmHWM'):9.1f} MB{limit:5} MB{pct:14.2f}%{(written(p) - wr) / took * 60 / 1e6:8.2f} MB/min{(db(d) - dbs) / took * 1440 * 60 / 1e6:6.0f} MB/day  {field(p, 'RssAnon'):.1f}/{field(p, 'RssFile'):.1f} MB")
    if peak[k] > limit: bad.append(f"{k} uses {peak[k]:.1f} MB, more than {limit} MB")
    if pct > 5: bad.append(f"{k} uses {pct:.1f}% of a core, more than 5%")
if size > 40: bad.append(f"binary is larger than 40 MB")
for b in bad: print("FAIL ", b)
sys.exit(1 if bad else 0)
PY
