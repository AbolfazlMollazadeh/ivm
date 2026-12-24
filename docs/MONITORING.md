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

Certificates are always verified; there is no option to skip it. Each monitor
can use IPv4, IPv6 or both, which are measured and shown separately. Link-local
and cloud metadata addresses are always refused. Private addresses are allowed,
because monitoring them is a normal use.

### Standard monitors

Each server, the Mother and every node, starts with nine monitors, once a minute:

| Name | Destination | Type |
| --- | --- | --- |
| Google, Cloudflare, GitHub | google.com, cloudflare.com, github.com | HTTPS with certificate check |
| Google DNS Primary, Secondary | 8.8.8.8, 8.8.4.4 | DNS question for example.com |
| Cloudflare DNS Primary, Secondary | 1.1.1.1, 1.0.0.1 | DNS question for example.com |
| Quad9 DNS | 9.9.9.9 | DNS question for example.com |
| OpenDNS | 208.67.222.222 | DNS question for example.com |

They are added once per server. A destination that is already monitored there
is not added again, and one that you change, pause or delete stays that way.
`default_monitors = false` in the configuration adds none.

### Retired types

IVM runs the six types above. No published release had others. A monitor of
another type from a preview build is paused with the note **Not supported**;
its settings and history stay. Edit it into one of the six types or delete it.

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
| Degraded | Works, with loss, or latency or jitter above its usual value |
| Outage risk | Checks fail and succeed in turn. The destination may go down; it is not down |
| Failing | Confirmed: the last checks failed |
| Waiting | No result yet, or no fresh one |
| Source offline | The node that measures it does not report |
| Not supported | Cannot be measured from this server |
| Paused | Set by you |

Missing data is never shown as healthy.

**Loss** is judged on at least 20 packets over several checks, with its
statistical range, so that one lost packet raises nothing.

**Latency and jitter** are compared with the usual value of the same monitor:
the median of the last seven days without the newest two hours, once there are
30 successful checks. Degraded means that the median and four of five of the
newest checks (at least five) exceed the usual value by half, by five times the
usual spread, and by 25 ms (jitter: 20 ms). One slow answer changes nothing.

**Outage risk** needs three failures in the last six checks with successes in
between, or 30% failures in ten or more. It ends after six successes in a row.
An open outage, loss or latency incident of the same monitor replaces it, so
one problem sends one message. IVM does not predict: it reports a pattern that
it has measured.

## Incidents

An incident says what happened, where, what was measured and what to check
next. Causes are wording for evidence. IVM does not claim to know who or what
interrupted a connection.

- **One destination** fails: an incident for that monitor.
- **All destinations of one server** fail: one incident for its network
  connection, after a failed gateway check with the gateway as the cause.
- **A node** is offline after three minutes without a heartbeat. Its monitors
  then wait and raise no incidents.
- **CPU, memory, disk space, disk waits** of the Mother and every node.

Opening and recovery limits differ, so an incident does not flap.

## Gateway

Every server looks at its own default gateway once a minute: one ping, and
whether the gateway answers on the local network. Many gateways ignore ping.
That is shown as **Does not answer ping** and is no incident. An incident opens only
when the gateway does not answer on the local network either, or when the
default route is gone, for three minutes. If the gateway answers and
destinations fail, the fault is further away.

## Network capacity

**Server** and the page of a node show the traffic and, when the speed of the
link is known, how much of it is used. The speed is what the network card
reports, or what you enter under **Link use**. Virtual servers often report
nothing: then IVM shows traffic without a percentage. After a day of readings,
traffic far above the usual busy times is reported as well.

## Network tools

Three buttons on the **Network** page. Each one runs alone, from the Mother or
a node. None starts by itself, and none changes a system.

| Tool | Answers | Limits |
| --- | --- | --- |
| MTU Discovery | The largest packet that reaches the destination, compared with the network card, and the TCP segment that fits (calculated) | Needs answers to ping; without them the size stays unknown. The way back can differ |
| Route Analysis | The routers on the way, loss and response time at each, and where answers end | Silent routers are normal. Loss at one router that does not continue behind it is no fault |
| Route changes | Follows up to ten routes, measured every 30 minutes; keeps the last 20 paths of each | A change counts after a second measurement. Silent routers and balanced traffic are not changes. A change is shown, never alerted |

- "Not measured" lists what could not be found out.
- A running test can be stopped. Ten tests can start per minute.
- An address inside a private network can be tested when a running monitor of
  the same source uses it. This keeps the tools from exploring a network.

## Resources

Six monitors per server every minute, dashboard on, one node, two rounds:

| | v1.0.5 | v1.0.6 | v1.0.7 | Limit |
| --- | --- | --- | --- | --- |
| Mother, memory | 18.7 to 19.2 MB | 18.6 MB | 12.6 to 12.7 MB | 64 MB |
| Mother, highest value after a sign-in | 36.2 to 36.7 MB | 36.3 to 36.5 MB | 30.6 MB | 64 MB |
| Node, memory | 17.8 MB | 17.6 to 17.7 MB | 11.8 to 11.9 MB | 20 MB |
| Mother, CPU of one core | 0.08% | 0.08 to 0.10% | 0.08 to 0.10% | 5% |
| Node, CPU of one core | 0.08 to 0.10% | 0.10% | 0.07 to 0.08% | 5% |
| Database of the Mother | 35 MB/day | 35 MB/day | 12 MB/day | - |
| Program | 21.3 MB | 21.3 MB | 14.2 MB | 40 MB |

Memory of the test engine for some configurations is extra and exists only
while such a check runs. Full detail is kept for seven days, five-minute values
for 30 days and hourly values for a year. All loads and the method:
[V1.0.7-RESOURCES.md](V1.0.7-RESOURCES.md).
