#!/usr/bin/env python3
"""Build IVM's embedded country table from the public-domain (PDDL-1.0)
iptoasn-country CSVs of @ip-location-db/iptoasn-country.

Usage: python3 -I tools/geoip_build.py <ipv4-num.csv> <ipv6-num.csv> <out-dir>

Format (little endian), one file per family:
  v4: repeated [start:u32][cc:2 bytes]   cc "--" = no country from here on
  v6: repeated [start:u64 (top 64 bits)][cc:2 bytes]
Entries are sorted boundaries; a lookup takes the last start <= address.
"""
import sys

def build(path, bits, keep):
    rows = []
    for line in open(path, encoding="ascii"):
        a, b, cc = line.strip().split(",")
        a, b = int(a) >> (bits - keep), int(b) >> (bits - keep)
        rows.append((a, b, cc.upper()))
    rows.sort()
    out = []  # (start, cc)
    end_prev = -1
    for a, b, cc in rows:
        if a > end_prev + 1 and out and out[-1][1] != "--":
            out.append((end_prev + 1, "--"))
        if out and out[-1][1] == cc and a <= end_prev + 1:
            pass
        elif out and out[-1][0] == a:
            out[-1] = (a, cc)
        else:
            out.append((a, cc))
        end_prev = max(end_prev, b)
    if end_prev + 1 < (1 << keep):
        out.append((end_prev + 1, "--"))
    return out

def write(path, entries, width):
    with open(path, "wb") as f:
        for s, cc in entries:
            f.write(s.to_bytes(width, "little"))
            f.write(cc.encode("ascii")[:2])

v4 = build(sys.argv[1], 32, 32)
v6 = build(sys.argv[2], 128, 64)
write(sys.argv[3] + "/country-v4.bin", v4, 4)
write(sys.argv[3] + "/country-v6.bin", v6, 8)
print(len(v4), len(v6))
