#!/usr/bin/env python3
"""Fill a throwaway IVM database with synthetic monitors and server nodes.

For screenshots and layout checks only: every name and address is reserved for
documentation, and nothing here is ever measured. Stop the test instance's
real data directory from being used by mistake: the database must be empty.

usage: demo-data.py STATE_DIR [--keep SECONDS]
"""
import hashlib, math, random, sqlite3, sys, time

db = sqlite3.connect(f"{sys.argv[1]}/ivm.db", timeout=20)
keep = int(sys.argv[sys.argv.index("--keep") + 1]) if "--keep" in sys.argv else 0
if db.execute("SELECT (SELECT COUNT(*) FROM targets) + (SELECT COUNT(*) FROM agents)").fetchone()[0]:
    sys.exit("refusing to run: this database already has monitors or nodes")
rnd = random.Random(7)
now = lambda: int(time.time() * 1000)
T0, DAY = now(), 86_400_000

NODES = [  # name, host name, address, state, cpu, mem, disk
    ("Frankfurt edge", "fra-edge", "192.0.2.10", "online", 18, 46, 38),
    ("Helsinki relay", "hel-relay", "198.51.100.24", "online", 32, 61, 54),
    ("Istanbul gateway", "ist-gw", "203.0.113.77", "offline", 24, 52, 71),
]
MON = [  # name, group, protocol, host, port, path, expect, interval, node, base latency, mode
    ("Website", "international", "https", "www.example.com", 443, "/", "200", 60, 1, 84, "ok"),
    ("Public API", "international", "https", "api.example.com", 443, "/health", "200", 60, 1, 46, "ok"),
    ("Frankfurt gateway", "international", "icmp", "192.0.2.1", None, None, None, 60, 1, 12, "ok"),
    ("Mail server", "custom", "tcp", "mail.example.net", 587, None, None, 60, 2, 31, "failing"),
    ("Resolver", "domestic", "dns", "example.com@192.0.2.53", None, None, None, 60, 2, 9, "ok"),
    ("Backup storage", "custom", "tcp", "storage.example.org", 22, None, None, 300, 2, 58, "flaky"),
    ("Istanbul upstream", "domestic", "icmp", "203.0.113.1", None, None, None, 60, 3, 22, "ok"),
    ("Old landing page", "custom", "http", "old.example.org", 80, "/", None, 300, 1, 120, "paused"),
]
for i, (name, host, addr, state, *_r) in enumerate(NODES, 1):
    db.execute("INSERT INTO agents(id,name,token_hash,hostname,version,last_addr,created_ms,last_seen_ms) VALUES(?,?,?,?,?,?,?,?)",
               (i, name, hashlib.sha256(name.encode()).digest(), host, "1.0.4", addr, T0 - 40 * DAY, T0))
for i, m in enumerate(MON, 1):
    db.execute("INSERT INTO targets(id,name,grp,protocol,host,port,path,expect,families,interval_s,timeout_ms,enabled,approved_at_ms,created_ms,agent_id) VALUES(?,?,?,?,?,?,?,?,?,?,5000,?,?,?,?)",
               (i, m[0], m[1], m[2], m[3], m[4], m[5], m[6], "v4", m[7], m[10] != "paused", T0 - 30 * DAY, T0 - 30 * DAY, m[8]))
    db.execute("INSERT INTO target_schedule VALUES(?,?,1,?)", (i, m[7], T0 - 30 * DAY))
    if m[10] == "paused":
        db.execute("INSERT INTO target_schedule VALUES(?,?,0,?)", (i, m[7], T0 - 5 * 3_600_000))
OFF = T0 - 47 * 60_000  # when the offline node and the failing monitor stopped


def result(i, m, t):
    name, _g, proto, *_x = m
    mode, base, step = m[10], m[9], m[7] * 1000
    slot = t - t % step
    if (mode == "paused" and t > T0 - 5 * 3_600_000) or (m[8] == 3 and t > OFF):
        return
    v = base * (1 + .16 * math.sin(slot / 9.1e6 + i) + .08 * math.sin(slot / 1.7e6)) + rnd.gauss(0, base * .05)
    if rnd.random() < .006:
        v *= 1.8
    bad = (mode == "failing" and t > OFF) or (mode == "flaky" and (slot // 1000) % 40_000 < 1500)
    row = [i, "v4", slot, slot + 400]
    if bad:
        why = ("refused", "connect", "Connection refused (os error 111)") if mode == "failing" else ("timeout", "connect", None)
        row += ["failed", why[1], why[0]] + [None] * 7 + [why[2]]
    elif proto == "icmp":
        got = 5 if rnd.random() > .01 else 4
        row += ["ok", "reply", None, None, v * .94, v, v * 1.09, abs(rnd.gauss(0, base * .05)), 5, got, None]
    else:
        row += ["ok", "response", None, v] + [None] * 7
    db.execute(f"INSERT OR IGNORE INTO check_results VALUES({','.join('?' * 15)})", row)


def sample(i, n, t):
    if n[3] == "offline" and t > OFF:
        return
    w = lambda b, a: max(1, min(99, b + a * math.sin(t / 7.3e6 + i) + rnd.gauss(0, a * .3)))
    db.execute("INSERT OR IGNORE INTO agent_samples VALUES(?,?,?,?,?,?,?,?,?,?)",
               (i, t, w(n[4], 9), w(n[5], 4), n[6], 2, n[4] / 40, w(9, 4) * 1e6 / 8, w(4, 2) * 1e6 / 8, (t - T0 + 12 * DAY) // 1000))
    db.execute("UPDATE agents SET last_seen_ms=? WHERE id=?", (t, i))


for i, m in enumerate(MON, 1):
    step = m[7] * 1000
    for t in range(T0 - 2 * DAY, T0 + 1, step):
        result(i, m, t)
for i, n in enumerate(NODES, 1):
    for t in range(T0 - DAY, T0 + 1, 30_000):
        sample(i, n, t)
db.commit()
print("synthetic monitors and nodes added", flush=True)
end = time.time() + keep
while time.time() < end:
    time.sleep(5)
    t = now()
    for i, m in enumerate(MON, 1):
        result(i, m, t)
    for i, n in enumerate(NODES, 1):
        sample(i, n, t)
    db.commit()
