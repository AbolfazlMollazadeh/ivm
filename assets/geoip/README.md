# Offline country table

`country-v4.bin` and `country-v6.bin` are built by `tools/geoip_build.py` from
the iptoasn-country data published as `@ip-location-db/iptoasn-country`
(version 2.3.2026061719), licensed PDDL-1.0 (public domain dedication).

IVM uses them to suggest a country for a panel node from the node's address:
the address the panel reports or, when the panel reports none, one the
operator enters. Lookups are local. A host name is resolved through the
system's DNS resolver (a DNS query only; IVM never connects to the address),
which can be turned off under Settings > Location data. Private or reserved
addresses have no country. Operators can override the country per node.

Automatic updates (Settings > Location data, on by default): once a day IVM
asks registry.npmjs.org for the latest release of the package. A newer
release is installed only if the registry's ECDSA P-256 signature over
`name@version:integrity` verifies with the registry key pinned in
`src/geoip/update.rs`, the tarball's SHA-512 matches that integrity, and the
rebuilt table passes structural and sanity checks. It is stored under
`<state_dir>/geoip/`; the embedded table stays the fallback.

Manual refresh of the embedded table: download the package tarball from the
npm registry, then
`python3 -I tools/geoip_build.py <ipv4-num.csv> <ipv6-num.csv> assets/geoip`
and update `EMBEDDED_VERSION` in `src/geoip.rs`.
