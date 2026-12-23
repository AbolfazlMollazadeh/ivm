# Network monitoring

How IVM measures, what each result proves, and what it does not.

One probe engine and one scheduler serve this server (the Mother) and every
server node. A node receives its list of checks from the Mother over its own
outgoing HTTPS connection; it opens no port.

## Monitor types

A monitor is **OK** only when the reply in the third column arrived and was
valid. An open port or a sent packet alone never counts for a higher layer.

| Type | Default port | Success means | Also measured |
| --- | --- | --- | --- |
| ICMP | - | Echo replies that match our token | Loss, latency, jitter |
| TCP | set | Connection accepted; optionally a request and the expected reply | Connect time |
| UDP | set | A validated reply: DNS answer, echo of our nonce, or your request and expected text | Loss, latency, jitter |
| DNS | 53 | Answer to our own question; optionally the expected record | Record values, response code |
| HTTP | 80 | A complete HTTP response with the expected status and text | Time to first byte |
| HTTPS | 443 | The same, with a verified certificate | TLS time, certificate days |
| TLS | 443 | Handshake with a verified certificate for the name | TLS version, ALPN, certificate |
| QUIC | 443 | QUIC handshake with a verified certificate | Handshake time, ALPN |

Certificates are always verified; there is no option to skip it. Each monitor
can use IPv4, IPv6 or both, which are measured and shown separately. Link-local
and cloud metadata addresses are always refused. Private addresses are allowed,
because monitoring them is a normal use.

Nodes older than 1.0.7 do not know TLS and QUIC monitors, which appear as
**Not supported** for them until the node is updated.

## Scheduling

- Each check has its own fixed place in its interval, so checks do not start
  together. At most eight run at a time; the one that waited longest goes first.
- Every check has a deadline. Results are stored per time slot, never twice.
- A check that cannot be measured from a server (no IPv6, no ICMP permission)
  is tried at every fifth slot after three attempts. Failing checks keep their
  interval, so recovery is seen at once.
- Nodes keep results while the Mother is unreachable and deliver them later.

## States

| State | Meaning |
| --- | --- |
| Healthy | Measured recently, no sign below |
| Degraded | Works, with loss, high latency or jitter, intermittent failures or a certificate about to expire |
| Failing | The last measured result failed |
| Not supported | Cannot be measured from this server |
| Unknown | The check ran without a usable result |
| Stale | No result for three intervals although the server is connected |
| Server offline | The node that measures it does not report |
| Maintenance, Paused | Set by you |
| Waiting | No result yet |

Missing data is never shown as healthy.

**Loss** is judged on at least 20 packets over several checks, with its
statistical range, so that one lost packet raises nothing.

**Latency and jitter** are compared with the usual value of the same monitor:
the median of the last seven days without the newest two hours, once there are
30 successful checks. Degraded means that the median and four of five of the
newest checks (at least five) exceed the usual value by half, by five times the
usual spread, and by 25 ms (jitter: 20 ms). One slow answer changes nothing.

## Incidents

An incident says what happened, where, the most likely cause, how certain that
is, the evidence, and what to do. Technical details, such as the failing layer
and what was not measured, are one click further.

- **Confirmed**: a measurement shows the cause itself.
- **Probable**: the evidence supports this cause more than others.
- **Suspected**: possible, with little evidence.

Causes are wording for evidence. IVM does not claim to know who or what
interrupted a connection.

Failures that belong together become one incident: all destinations of one
server, all nodes of one panel, or all configurations of one VPN server. The
others are listed below it and send no messages of their own. A node counts as
offline after three minutes without a heartbeat; its monitors then show
**Unknown** and raise no incidents.

Opening and recovery limits differ, so an incident does not flap. The limits
for CPU, memory, disk space and latency are under **Settings > Alert
thresholds**. IVM watches other causes in the background and shows them only
when they matter: disk waits, used-up inodes, a full connection table, a full
network link, processor time taken by the host, processes killed for lack of
memory, restarts and a wrong clock.

## Diagnose

**Diagnose** is one button on a monitor, a node and a VPN configuration. It
repeats what failed, finds the first failing layer, and then measures only what
can explain that failure. It never changes anything. The same report format is
used for incidents.

| Subject | Where it runs | What it can measure |
| --- | --- | --- |
| Monitor | On the server that measures it | The check itself, name resolution compared between resolvers, the route, packet size, TLS with another server name, the other IP version |
| Server node | On the Mother | The node's last reports, the other nodes, and whether its last address still answers |
| VPN configuration | On the Mother only | The test through the configuration, name, port, TLS with its server name, WebSocket path, clock, packet size, and the other configurations on the same server |

- One diagnosis or tool runs at a time for each server, for at most 90 seconds.
- A node receives only the number of a monitor it already runs. It never
  receives a VPN configuration.
- Reports never contain passwords, keys, user IDs, secret paths or
  subscription addresses.

**What a diagnosis cannot tell**

- Whether a VPN server refuses a user because the account expired or because it
  was removed, unless the subscription states its own expiry or used traffic.
- Whether REALITY keys are wrong or the target site changed: both look the same
  from outside. The report says so.
- Who drops packets on the way. Silent routers are normal, and the way back can
  differ from the way there.

## Single tools

**Network → Diagnostics** starts with the automatic diagnosis of a monitor.
Below it, each tool can run alone, from the Mother or a node. Starting one
never starts another, and none runs by itself.

| Tool | Answers | Note |
| --- | --- | --- |
| Ping & loss | Loss, response time, jitter | Without permission for ICMP it opens TCP connections and says so; that is not packet loss |
| MTU | Largest packet that passes, and the MSS that fits | Needs answers to ICMP echo; without them it reports the size as unknown |
| DNS | Answer, time and differences between resolvers | |
| Route | Routers on the way, and where answers end | Silent routers are normal |
| TCP port | Open, refused or silent | |
| TLS & certificate | Version, name, chain and expiry | |
| QUIC | Whether UDP and QUIC reach the server | Silence can be a filter or a missing service; the result says that it cannot tell |
| IPv4 / IPv6 | Which one works and is faster | |

- A result names the source, the destination, the time, what was measured and
  what it means. "Not measured" lists what could not be found out.
- A running test can be stopped. Ten tests can start per minute.
- An address inside a private network can be tested when a running monitor of
  the same source uses it. This keeps the tools from exploring a network.
- **History** keeps the last 500 results for up to 90 days, together with incidents and availability.

## Charts

Overview, Network, Subscriptions, VPN Panels, Server and Nodes share one range:
1H, 6H, 24H, 7D or 30D. A gap in a line means that nothing was measured. A
range that is only partly covered says since when there are values. The speed
of a panel comes from the difference of two counter readings; a counter that
starts again is left out. A panel without a traffic counter is named, never
counted as zero. Charts of an offline node end at its last report.

## Resources

Six monitors per server at the default interval, dashboard on, one node:

| | v1.0.6 | v1.0.7 | Limit |
| --- | --- | --- | --- |
| Mother, memory | 17.6 MB | 12.9 MB | 64 MB |
| Mother, highest value after a sign-in | 35.0 MB | 30.8 MB | 64 MB |
| Node, memory | 16.4 MB | 12.1 MB | 20 MB |
| CPU of one core, Mother / node | 0.08 / 0.05% | 0.08 / 0.05% | 5% |
| Database of the Mother | 35 MB/day | 12 MB/day | - |
| Program size | 21.3 MB | 14.0 MB | 40 MB |

Memory of the test engine for some configurations is extra and exists only
while such a check runs. Full detail is kept for seven days, five-minute values
for 30 days and hourly values for a year. All loads, targets and the method:
[V1.0.7-RESOURCES.md](V1.0.7-RESOURCES.md).
