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
| HTTP/2 | 443 | HTTPS response over negotiated HTTP/2 | As HTTPS |
| HTTP/3 | 443 | Response over HTTP/3 on QUIC | As HTTPS |
| WebSocket | 443 | Upgrade, then an answer to Ping; optionally one message | Round trip |
| DoH | 443 | DNS answer over HTTPS | As DNS and HTTPS |
| DoT | 853 | DNS answer over TLS | As DNS and TLS |
| DoQ | 853 | DNS answer over QUIC | As DNS and QUIC |
| NTP | 123 | Valid server reply to our request | Clock offset, stratum |
| SSH | 22 | SSH identification line; IVM never signs in | Server version, key exchange offer |
| STUN | 3478 | Binding answer to our transaction | Type of address translation seen |

Certificates are always verified; there is no option to skip it. Each monitor
can use IPv4, IPv6 or both, which are measured and shown separately. Link-local
and cloud metadata addresses are always refused. Private addresses are allowed,
because monitoring them is a normal use.

Nodes older than 1.0.7 know the first six types. Others appear as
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
usual spread, and by 25 ms (jitter: 20 ms). Your own limits replace this.

## Incidents

An incident names the source server, the destination, the layer that failed,
the evidence, likely causes with a confidence, other explanations, what was not
measured, and read-only commands to run. Causes are wording for evidence; IVM
does not claim to know who or what interrupted a connection.

If most destinations of one server fail together, IVM opens one incident for
that server's connection and lists the others below it. A node counts as
offline after three minutes without a heartbeat; its monitors then show
**Server offline** and raise no incidents of their own.

Limits can be set for all servers or for one server under **Alerts > Rules**.
Opening and recovery limits differ, so an incident does not flap.

## Diagnoses

Diagnoses run when you ask, on this server or on a node, one at a time, with a
limit of 150 seconds. Each result separates measured from estimated values and
lists what is not known.

| Diagnosis | Method | Limits |
| --- | --- | --- |
| Route | Packets with growing hop limits, repeated for loss and latency per hop, compared with the last route from the same server | Silent routers are normal. The way back can differ. Loss at one hop that does not continue is not loss |
| MTU | Packets of different sizes that may not be split | Needs a destination that answers echo requests |
| DNS integrity | The same question to several resolvers over UDP, TCP and HTTPS; public addresses are tried with a verified certificate | Different answers are normal for large networks and are reported as such |
| Server name | TLS with the real name, another name and none, to the same address | Shows that behavior depends on the name, not who causes it |
| IPv4 and IPv6 | The same connection over both | Needs both families at this server |
| Speed and bufferbloat | Transfer to an address you enter while latency is measured | Uses real traffic up to the limit you accept. Depends on that server too |

## Default monitors for nodes

**Settings > Default monitors** holds one list for all nodes: ping, DNS, HTTPS,
HTTP/3 and clock checks against several independent public providers. A newly
paired node receives it automatically. Switch it off there, or change, add and
remove entries.

- Applying the list again changes nothing that is already correct.
- A monitor you edited on one node keeps your values. This is how one node gets
  its own settings.
- A monitor you deleted stays deleted, unless you choose to restore it.
- Nodes paired before 1.0.7 get nothing until you select **Apply**.

## Benchmarks of VPN configurations

**Subscriptions > a configuration > Quality benchmark** measures connection
time, throughput in both directions, breaks and stalls through the real tunnel.

- It runs only when you start it or switch on its schedule. The largest amount
  of traffic is stated first and is enforced (1-200 MB per run, a limit per day
  for all schedules). The VPN server carries that traffic twice.
- One runs at a time, with a time limit, and it can be cancelled.
- The test server is one you enter. It never receives the configuration, the
  subscription address or any credential.
- **Only this server runs it. Nodes cannot.** A node would need the credentials
  of the configuration. Sending these to another server needs a trust model that
  has not been decided, so there is no such option.

## Resources

Measured with `tests/perf/run.sh` on Linux amd64, release build, 12 monitors at
10 seconds (much denser than the default of 60), dashboard on, one node:

| | v1.0.6 | v1.0.7 | Limit |
| --- | --- | --- | --- |
| Mother, memory | 19.9 MB | 19.7 MB | 64 MB |
| Mother, highest value after start | 36.6 MB | 36.1 MB | 64 MB |
| Node, memory | 17.9 MB | 18.8 MB | 20 MB |
| CPU of one core, Mother / node | 0.13 / 0.10% | 0.20 / 0.14% | 5% |
| Program size | 21.3 MB | 20.9 MB | 40 MB |

Memory of the test engine for subscription checks is extra and exists only
while such a check runs. The new server measurements add history: on the test
machine, which has nine disks, the database of the Mother grew by about
61 MB a day at this density (35 MB with v1.0.6). Full detail is kept for seven
days, five-minute values for 30 days and hourly values for a year.
