#!/usr/bin/env python3
"""Seed synthetic subscription test history into a throwaway IVM database.

Synthetic data only. Usage: seed_subs.py <ivm.db> <subscription_id>

The subscription must already hold the configurations named below (import
SYNTHETIC_FEED through the API first: every address is in the 192.0.2.0/24
documentation range). Existing tests for those configurations are replaced.

Scenarios (one test every 15 minutes unless noted):
  Germany 01     30 days, ~90 ms, one 45-minute outage yesterday.
  Amsterdam      30 days, ~60 ms, no outage.
  Helsinki       30 days, failing for the last 2 hours (open outage).
  Istanbul       30 days, slow (~1.7 s) for the last 6 hours.
  Paris          3 days only.
  Stockholm      two tests (collecting: no uptime percentage yet).
  New York       inconclusive for the last 90 minutes (destination did not
                 answer), otherwise working: never counted as an outage.
  Partial test   the latest "Test All" left Helsinki failed while the rest
                 worked (partial failure).
  Feed           hourly refreshes for 30 days; the last three failed, so the
                 last valid list stays in place.
"""
import json, math, sqlite3, sys, time

SYNTHETIC_FEED = "\n".join([
    "trojan://synthetic-pass@192.0.2.11:443?sni=example.com#🇩🇪 Germany 01",
    "trojan://synthetic-pass@192.0.2.12:443?sni=example.com#🇳🇱 Amsterdam",
    "trojan://synthetic-pass@192.0.2.13:443?sni=example.com#🇫🇮 Helsinki",
    "trojan://synthetic-pass@192.0.2.14:443?sni=example.com#🇹🇷 Istanbul",
    "trojan://synthetic-pass@192.0.2.15:443?sni=example.com#🇫🇷 Paris",
    "trojan://synthetic-pass@192.0.2.16:443?sni=example.com#🇸🇪 Stockholm",
    "trojan://synthetic-pass@192.0.2.17:443?sni=example.com#🇺🇸 New York",
])

if __name__ == "__main__" and len(sys.argv) == 2 and sys.argv[1] == "--feed":
    print(SYNTHETIC_FEED)
    sys.exit(0)

DB, SUB = sys.argv[1], int(sys.argv[2])
MIN, H, D = 60_000, 3_600_000, 86_400_000
STEP = 15 * MIN
NOW = int(time.time() * 1000) - 30_000
c = sqlite3.connect(DB, timeout=30)
c.execute("PRAGMA busy_timeout=30000")
ids = {n: i for i, n in c.execute("SELECT id, name FROM sub_configs WHERE sub_id=? AND removed_ms IS NULL", (SUB,))}

def wave(t, base, amp):
    # Deterministic jitter with a daily rhythm.
    return base + amp * math.sin(t / (6 * H)) + amp * 0.5 * math.sin(t / (37 * MIN))

def ok(t, lat):
    return (t, "verified", 4, "verified", lat)

def bad(t, reason="connection refused by the server"):
    return (t, "transport_failed", 1, reason, None)

def inc(t):
    return (t, "inconclusive", 4, "test destination did not answer IVM directly", None)

def series(start, fn):
    t = NOW - (NOW - start) // STEP * STEP
    out = []
    while t <= NOW:
        r = fn(t)
        if r:
            out.append(r)
        t += STEP
    return out

y = NOW - D
scen = {
    "🇩🇪 Germany 01": series(NOW - 30 * D, lambda t: bad(t) if y - 30 * MIN <= t < y + 15 * MIN else ok(t, wave(t, 90, 8))),
    "🇳🇱 Amsterdam": series(NOW - 30 * D, lambda t: ok(t, wave(t, 60, 5))),
    "🇫🇮 Helsinki": series(NOW - 30 * D, lambda t: bad(t, "timed out connecting to the server") if t > NOW - 2 * H else ok(t, wave(t, 110, 10))),
    "🇹🇷 Istanbul": series(NOW - 30 * D, lambda t: ok(t, wave(t, 1700, 120)) if t > NOW - 6 * H else ok(t, wave(t, 140, 12))),
    "🇫🇷 Paris": series(NOW - 3 * D, lambda t: ok(t, wave(t, 75, 6))),
    "🇸🇪 Stockholm": [ok(NOW - 20 * MIN, 82.0), ok(NOW - 5 * MIN, 79.0)],
    "🇺🇸 New York": series(NOW - 30 * D, lambda t: inc(t) if t > NOW - 90 * MIN else ok(t, wave(t, 180, 15))),
}
missing = [n for n in scen if n not in ids]
if missing:
    sys.exit(f"missing configurations: {missing}")
for name, rows in scen.items():
    cid = ids[name]
    c.execute("DELETE FROM config_tests WHERE config_id=?", (cid,))
    c.executemany(
        "INSERT INTO config_tests(config_id, ts_ms, outcome, stage, reason, request_ms, engine) VALUES (?,?,?,?,?,?, 'synthetic')",
        [(cid, t, o, s, r, lat) for (t, o, s, r, lat) in rows],
    )
c.execute("DELETE FROM sub_fetches WHERE sub_id=?", (SUB,))
fetches = []
t = NOW - 30 * D
while t <= NOW:
    failed = t > NOW - 3 * H
    fetches.append((SUB, t, 0 if failed else 1, None if failed else len(scen), None if failed else 0, "the link answered HTTP 502" if failed else None))
    t += H
c.executemany("INSERT INTO sub_fetches(sub_id, ts_ms, ok, configs, parse_issues, error) VALUES (?,?,?,?,?,?)", fetches)
last_ok = max(f[1] for f in fetches if f[2])
c.execute(
    "UPDATE subscriptions SET name='Synthetic feed', host_hint='sub.example.com', interval_s=3600, test_interval_s=900, last_fetch_ms=?, last_ok_ms=?, last_error='the link answered HTTP 502' WHERE id=?",
    (fetches[-1][1], last_ok, SUB),
)
c.commit()
print(json.dumps({"configs": {n: len(r) for n, r in scen.items()}, "fetches": len(fetches), "last_ok_ms": last_ok}))
