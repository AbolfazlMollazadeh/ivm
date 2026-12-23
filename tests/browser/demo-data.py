#!/usr/bin/env python3
"""Fill a throwaway IVM database with synthetic monitors, server nodes, VPN
panels, a subscription and traffic history.

For screenshots and layout checks only: every name and address is reserved for
documentation, and nothing here is ever measured. Stop the test instance's
real data directory from being used by mistake: the database must be empty.

usage: demo-data.py STATE_DIR [--keep SECONDS]
"""
import hashlib, json, math, random, sqlite3, sys, time

db = sqlite3.connect(f"{sys.argv[1]}/ivm.db", timeout=20)
keep = int(sys.argv[sys.argv.index("--keep") + 1]) if "--keep" in sys.argv else 0
if db.execute("SELECT (SELECT COUNT(*) FROM targets) + (SELECT COUNT(*) FROM agents) + (SELECT COUNT(*) FROM panels)").fetchone()[0]:
    sys.exit("refusing to run: this database already has monitors, nodes or panels")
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
    ("Website over HTTP/3", "international", "http3", "www.example.com", 443, "/", "200", 60, 1, 61, "ok"),
    ("Private resolver", "custom", "dot", "dns.example.net", 853, None, None, 60, 1, 28, "ok"),
    ("Tunnel relay", "custom", "stun", "relay.example.net", 3478, None, None, 60, 1, 17, "ok"),
]
for i, (name, host, addr, state, *_r) in enumerate(NODES, 1):
    db.execute("INSERT INTO agents(id,name,token_hash,hostname,version,last_addr,created_ms,last_seen_ms) VALUES(?,?,?,?,?,?,?,?)",
               (i, name, hashlib.sha256(name.encode()).digest(), host, "1.0.7", addr, T0 - 40 * DAY, T0))
for i, m in enumerate(MON, 1):
    db.execute("INSERT INTO targets(id,name,grp,protocol,host,port,path,expect,families,interval_s,timeout_ms,enabled,approved_at_ms,created_ms,agent_id) VALUES(?,?,?,?,?,?,?,?,?,?,5000,?,?,?,?)",
               (i, m[0], m[1], m[2], m[3], m[4], m[5], m[6], "v4", m[7], m[10] != "paused", T0 - 30 * DAY, T0 - 30 * DAY, m[8]))
    db.execute("INSERT INTO target_schedule VALUES(?,?,1,?)", (i, m[7], T0 - 30 * DAY))
    if m[10] == "paused":
        db.execute("INSERT INTO target_schedule VALUES(?,?,0,?)", (i, m[7], T0 - 5 * 3_600_000))
RESULT = 'target_id,family,slot_start_ms,ts_ms,outcome,stage,reason,latency_ms,rtt_min_ms,rtt_avg_ms,rtt_max_ms,jitter_ms,sent,received,detail'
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
    db.execute(f"INSERT OR IGNORE INTO check_results({RESULT}) VALUES({','.join('?' * 15)})", row)


def sample(i, n, t):
    if n[3] == "offline" and t > OFF:
        return
    w = lambda b, a: max(1, min(99, b + a * math.sin(t / 7.3e6 + i) + rnd.gauss(0, a * .3)))
    db.execute("INSERT OR IGNORE INTO agent_samples(agent_id,ts_ms,cpu_pct,mem_pct,disk_pct,swap_pct,load1,rx_bps,tx_bps,uptime_s) VALUES(?,?,?,?,?,?,?,?,?,?)",
               (i, t, w(n[4], 9), w(n[5], 4), n[6], 2, n[4] / 40, w(9, 4) * 1e6 / 8, w(4, 2) * 1e6 / 8, (t - T0 + 12 * DAY) // 1000))
    db.execute("UPDATE agents SET last_seen_ms=? WHERE id=?", (t, i))


for i, m in enumerate(MON, 1):
    step = m[7] * 1000
    for t in range(T0 - 2 * DAY, T0 + 1, step):
        result(i, m, t)
for i, n in enumerate(NODES, 1):
    for t in range(T0 - DAY, T0 + 1, 30_000):
        sample(i, n, t)


# ---- two panels with nodes, one subscription, and the server's own traffic
PANELS = [
    ("Main", "pasarguard", 71, [("Germany 01", 78, 0), ("Netherlands 01", 55, 1), ("Finland 01", 40, 2), ("Turkey 01", 32, 3), ("Sweden 01", 24, 4)]),
    ("Backup", "marzban", 23, [("France 01", 35, 5), ("Poland 01", 21, 6)]),
]
SUB = [("Customer-A", "vless", "tcp+reality", 88), ("Customer-B", "trojan", "ws+tls", 132), ("Customer-C", "vmess", "ws+tls", 0), ("Customer-D", "shadowsocks", "tcp", 64)]
day = lambda t, k: 1 + .38 * math.cos(2 * math.pi * ((t % DAY) / DAY - .82)) + .05 * math.sin(t / 2.9e6 + k) + .03 * math.sin(t / 7.1e5 + 2 * k)


def panel_read(pid, t, full=True):
    name, kind, online, nodes = PANELS[pid - 1]
    out = []
    for i, (nm, peak, k) in enumerate(nodes, 1):
        # One node has a short outage a few hours before "now".
        down = nm == "Finland 01" and T0 - 200 * 60_000 <= t < T0 - 176 * 60_000
        mb = peak * day(t, k) * (1 + rnd.gauss(0, .025))
        row = {"id": str(i), "name": nm, "state": "offline" if down else "online"}
        if not down:
            row |= {"cpu_pct": round(14 + 5 * math.sin(t / 5e6 + k), 1), "mem_used": int(1.5e9 + 2e8 * math.sin(t / 9e6 + k)), "mem_total": 4 * 10**9,
                    "up_bps": int(mb * 1e6 / 80), "down_bps": int(mb * 1e6 / 8), "uptime_s": 86400 * (9 + k)}
        out.append(row)
        db.execute("INSERT OR REPLACE INTO node_samples VALUES(?,?,?,?,?,?,?,?,?)",
                   (pid, str(i), t, row["state"], row.get("down_bps"), row.get("up_bps"), row.get("cpu_pct"), row.get("mem_used"), row.get("mem_total")))
    if not full:
        return
    total = 6.1e13 + (t - T0) / 1000 * sum(n[1] for n in nodes) * 1e6 / 8
    users = {"total": 1200 // pid, "active": 930 // pid, "disabled": 3, "expired": 180 // pid, "limited": 60 // pid, "on_hold": 27 // pid, "online": int(online * day(t, pid))}
    snap = {"version": "5.6.0" if pid == 1 else "0.8.4", "core_version": None, "core_running": None, "users": users, "online_window": "online in the last 2 minutes",
            "traffic": {"up_bytes": int(total / 9), "down_bytes": int(total), "scope": "All nodes"},
            "nodes": {"total": len(out), "connected": sum(n["state"] == "online" for n in out)},
            "remote_host": {"cpu_pct": 24.0, "mem_pct": 51.0, "source": "reported by the panel about its own host", "mem_used": 41 * 10**8, "mem_total": 8 * 10**9, "disk_used": 21 * 10**9, "disk_total": 60 * 10**9, "uptime_s": 86400 * 21},
            "node_list": out, "unavailable": []}
    db.execute("INSERT OR REPLACE INTO panel_reads VALUES(?,?,1,NULL,NULL,?,?)", (pid, t, 38 + 9 * pid + rnd.random() * 8, json.dumps(snap)))


for pid, (name, kind, _, _) in enumerate(PANELS, 1):
    db.execute("INSERT INTO panels(id,kind,name,base_url,auth,secret_id,interval_s,created_ms,verified_version) VALUES(?,?,?,?,'password',?,3600,?,?)",
               (pid, kind, name, f"https://panel{pid}.example.com/", f"demo-panel:{pid}", T0 - 30 * DAY, "5.6.0" if pid == 1 else "0.8.4"))
    for t in range(T0 - 30 * DAY, T0 - DAY, 15 * 60_000):
        panel_read(pid, t, False)
    for t in range(T0 - DAY, T0 + 1, 5 * 60_000):
        panel_read(pid, t)


def sub_test(i, t):
    cid, (_, _, _, ms) = f"{0xd3a0c5e1f2b40000 + i:016x}", SUB[i]
    bad = not ms or (i == 1 and T0 - 9 * 3600_000 < t < T0 - 8 * 3600_000)
    db.execute("INSERT OR REPLACE INTO config_tests VALUES(?,?,?,?,?,?,?,?,?,0,'shoes 0.3.2',?)",
               (cid, t, "transport_failed", 2, "TCP connect failed: connection refused", 3.1, None, None, None, None) if bad else
               (cid, t, "verified", 5, "traffic verified through the tunnel", 3.0, ms * .4, ms * .5, ms * day(t, i) + rnd.gauss(0, 4), "nonce echoed by the destination"))


db.execute("INSERT INTO subscriptions(id,name,secret_id,host_hint,interval_s,test_interval_s,enabled,created_ms,last_fetch_ms,last_ok_ms,last_format) VALUES(1,'Customers','demo-sub:1','feed.example.com',86400,86400,1,?,?,?,'base64')", (T0 - 9 * DAY, T0, T0))
db.execute("INSERT INTO sub_fetches VALUES(1,?,1,4,0,NULL)", (T0,))
for i, (label, family, transport, _) in enumerate(SUB):
    cid = f"{0xd3a0c5e1f2b40000 + i:016x}"
    db.execute("INSERT INTO sub_configs(id,sub_id,family,transport,secret_id,first_seen_ms,last_seen_ms,removed_ms,name) VALUES(?,1,?,?,?,?,?,NULL,?)", (cid, family, transport, "demo-cfg:" + cid, T0 - 9 * DAY, T0, label))
    for t in range(T0 - 2 * DAY, T0 + 1, 15 * 60_000):
        sub_test(i, t)

# The server's own throughput, stored under its real network interface.
for kind, peak in (("host.net.rx_bps", 46), ("host.net.tx_bps", 17)):
    row = db.execute("SELECT id FROM series WHERE kind=? AND subject LIKE '%|physical' ORDER BY id LIMIT 1", (kind,)).fetchone()
    if not row:
        continue
    first = db.execute("SELECT COALESCE(MIN(ts_ms),?) FROM samples WHERE series_id=?", (T0, row[0])).fetchone()[0]
    for t in range(T0 - 30 * DAY, first - 60_000, 60_000):
        v = peak * day(t, 1) * (1 + rnd.gauss(0, .05)) * 1e6 / 8
        if t > T0 - 7 * DAY:
            db.execute("INSERT OR IGNORE INTO samples VALUES(?,?,?,NULL)", (row[0], t, v))
        for b in (300, 3600):
            db.execute("INSERT INTO rollups VALUES(?,?,?,1,0,?,?,?) ON CONFLICT DO UPDATE SET n=n+1,sum=sum+excluded.sum,min=min(min,excluded.min),max=max(max,excluded.max)",
                       (row[0], b, t // (b * 1000) * b * 1000, v, v, v))
db.commit()
print("synthetic monitors, nodes, panels and subscription added", flush=True)
end = time.time() + keep
tick = 0
while time.time() < end:
    time.sleep(5)
    t = now()
    tick += 1
    for i, m in enumerate(MON, 1):
        result(i, m, t)
    for i, n in enumerate(NODES, 1):
        sample(i, n, t)
    if tick % 12 == 0:
        for pid in (1, 2):
            panel_read(pid, t)
        for i in range(len(SUB)):
            sub_test(i, t)
    db.commit()
