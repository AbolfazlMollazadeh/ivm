# Offline country table

`country-v4.bin` and `country-v6.bin` are built by `tools/geoip_build.py` from
the iptoasn-country data published as `@ip-location-db/iptoasn-country`
(version 2.3.2026061719), licensed PDDL-1.0 (public domain dedication).

IVM uses them only to suggest a country for a panel node from the node's own
literal public IP address. Lookups are local: nothing is sent anywhere. Host
names are not resolved for this purpose, and private or reserved addresses
have no country. Operators can override the country per node.

Refresh: download the package tarball from the npm registry, then
`python3 -I tools/geoip_build.py <ipv4-num.csv> <ipv6-num.csv> assets/geoip`.
