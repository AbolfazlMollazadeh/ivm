#!/usr/bin/env python3
"""Seed synthetic monitoring history into a throwaway IVM database.

Synthetic data only. Usage: seed_history.py <ivm.db> <panel_id> [zone offset in minutes]

Scenarios (times in Asia/Tehran, UTC+03:30):
  Germany 01      1-minute samples for 30 days around a usual ~80 Mbps at
                  03:05; on the most recent 03:05 at least 70 minutes ago:
                  03:05 drop to 20 Mbps, 03:11 last good, 03:12-03:23
                  offline, 03:24 online at 30 Mbps, 03:29 back to 78 Mbps.
  Netherlands 01  healthy, 5-minute samples.
  Finland 01      offline for the last 2 hours.
  France 01       offline for the last 40 minutes.
  Turkey 01       an open traffic drop: 15 Mbps for 25 minutes, usually ~60.
  Germany 02      new node: 50 minutes of samples (insufficient baseline).
  Sweden 01       six hours with no observations yesterday (missing data).
  Panel outage    the panel API failed for 25 minutes two days ago; no node
                  samples exist for that window.
  Counter reset   hourly panel snapshots whose cumulative traffic counter
                  resets ten hours ago.
"""
import json, math, sqlite3, sys, time

DB, PANEL = sys.argv[1], int(sys.argv[2])
# The zone the test reads in, without daylight saving: +03:30 unless given.
ZONE = int(sys.argv[3]) * 60_000 if len(sys.argv) > 3 else 12600_000
MIN, H, D = 60_000, 3_600_000, 86_400_000
NOW = int(time.time() * 1000) - 90_000
c = sqlite3.connect(DB, timeout=30)
c.execute("PRAGMA busy_timeout=30000")
row = c.execute("SELECT snapshot FROM panel_reads WHERE panel_id=? AND ok=1 ORDER BY ts_ms DESC LIMIT 1", (PANEL,)).fetchone()
if not row:
    sys.exit("no successful read for this panel yet")
snap = json.loads(row[0])
ids = {n["name"]: n["id"] for n in snap.get("node_list", [])}

def local_hours(ts):
    return ((ts + ZONE) % D) / H

def mbps(v):
    return v * 1e6 / 8

def noise(ts, k):
    return 1 + 0.02 * math.sin(ts / 7_919_000 + k) + 0.015 * math.sin(ts / 1_300_000 + 2 * k)

def usual(ts, peak, k):
    # Daily pattern with its mean at ~03:05 local.
    return peak * (1 + 0.35 * math.cos(2 * math.pi * (local_hours(ts) - 21.0) / 24)) * noise(ts, k)

# Germany 01 incident anchor: the latest local 03:05 at least 70 min ago.
day0 = (NOW + ZONE) // D * D - ZONE
anchor = day0 + 3 * H + 5 * MIN
while anchor > NOW - 70 * MIN:
    anchor -= D
outage = (day0 - 2 * D + 14 * H, day0 - 2 * D + 14 * H + 25 * MIN)
gap = (day0 - D + 8 * H, day0 - D + 14 * H)

rows = []
def add(name, ts, state, down, up, cpu=None, mem=None):
    if name not in ids or outage[0] <= ts < outage[1]:
        return
    rows.append((PANEL, str(ids[name]), ts, state, down, up, cpu, mem[0] if mem else None, mem[1] if mem else None))

def series(name, step, start, peak, k, special=None):
    t = start - start % step
    while t <= NOW:
        r = special(t) if special else None
        if r is None:
            d = mbps(usual(t, peak, k))
            add(name, t, "online", d, d * 0.12, 18 + 6 * math.sin(t / 5_000_000 + k), (1.4e9 + 2e8 * math.sin(t / 9e6), 4e9))
        elif r != "skip":
            add(name, t, *r)
        t += step

def germany01(t):
    o = (t - anchor) // MIN
    if 0 <= o <= 6:
        return ("online", mbps(20), mbps(2.4), 9.0, (1.3e9, 4e9))
    if 7 <= o <= 18:
        return ("offline", None, None, None, None)
    if 19 <= o <= 23:
        return ("online", mbps(30), mbps(3.6), 12.0, (1.3e9, 4e9))
    if 24 <= o <= 40:
        return ("online", mbps(78), mbps(9.4), 20.0, (1.4e9, 4e9))
    return None

start = NOW - 30 * D
series("Germany 01", MIN, start, 80.6, 1, germany01)
series("Netherlands 01", 5 * MIN, start, 55, 2)
series("Finland 01", 5 * MIN, start, 40, 3, lambda t: ("offline", None, None, None, None) if t >= NOW - 2 * H else None)
series("France 01", 5 * MIN, start, 35, 4, lambda t: ("offline", None, None, None, None) if t >= NOW - 40 * MIN else None)
series("Turkey 01", MIN, NOW - 8 * D, 60, 5, lambda t: ("online", mbps(15), mbps(1.8), 11.0, (1.0e9, 4e9)) if t >= NOW - 25 * MIN else None)
series("Germany 02", MIN, NOW - 50 * MIN, 45, 6)
series("Sweden 01", 5 * MIN, start, 30, 7, lambda t: "skip" if gap[0] <= t < gap[1] else None)
c.executemany("INSERT OR REPLACE INTO node_samples(panel_id,node_id,ts_ms,state,down_bps,up_bps,cpu_pct,mem_used,mem_total) VALUES (?,?,?,?,?,?,?,?,?)", rows)

# Panel API outage two days ago.
c.executemany("INSERT OR REPLACE INTO panel_reads(panel_id,ts_ms,ok,error_kind,detail,latency_ms,snapshot) VALUES (?,?,0,'timeout','synthetic outage',NULL,NULL)",
              [(PANEL, t) for t in range(outage[0], outage[1], MIN)])
# Hourly snapshots with a cumulative counter reset ten hours ago.
reads, total = [], 4.0e12
for h in range(24, 0, -1):
    ts = NOW - h * H - 30_000
    total = 2.0e10 if h == 10 else total + 3.6e10
    s = dict(snap)
    s["traffic"] = dict(s.get("traffic") or {"scope": "All nodes"}, up_bytes=int(total * 0.1), down_bytes=int(total))
    reads.append((PANEL, ts, 40.0 + h, json.dumps(s)))
c.executemany("INSERT OR REPLACE INTO panel_reads(panel_id,ts_ms,ok,error_kind,detail,latency_ms,snapshot) VALUES (?,?,1,NULL,NULL,?,?)", reads)
c.commit()
print(json.dumps({"samples": len(rows), "anchor_ms": anchor, "outage": outage, "gap": gap, "nodes": ids}))
