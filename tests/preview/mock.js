"use strict";
// Synthetic answers for the interactive preview. The page around it is the
// production dashboard; only its requests end here instead of at a server.
// Every name, address and reading is invented (RFC 2606 and RFC 5737). No
// request leaves the page and nothing is measured.
(() => {
const T0 = Date.now(), MIN = 6e4, H = 36e5, D = 864e5, GB = 1024 ** 3;
const now = () => Date.now();
const rnd = (seed) => { const x = Math.sin(seed * 12.9898) * 43758.5453; return x - Math.floor(x); };
const wave = (t, mid, amp, seed = 1, noise = .04) => mid * (1 + amp * Math.sin(t / 13.75e6 + seed) + amp * .2 * Math.sin(t / 1.9e6 + seed) + noise * (rnd(Math.floor(t / 3e4) + seed * 97) * 2 - 1));
const clone = (x) => JSON.parse(JSON.stringify(x));
const RANGE = { '6h': 6, '12h': 12, '24h': 24, '7d': 168, '30d': 720 };

// ---- the invented installation ---------------------------------------------------
let scenario = 'mixed', offline = false, nextId = 100;
const live = { api: null, edge: T0 + 25e3 };       // what the live simulation changes
let agents, targets, panels, subs, feeds, settings, windows, tg, proxy, pairs, pairing, diags, acks, silences, geo, dest, tests;
function reset() {
  live.api = null; live.edge = now() + 25e3; acks = {}; silences = {}; pairs = []; pairing = null; diags = {}; tests = {};
  agents = [
    { id: 1, name: 'Frankfurt edge', hostname: 'fra-edge', address: '192.0.2.10', cpu: 19, mem: 46, disk: 38, rx: 1.4e6, tx: .8e6 },
    { id: 2, name: 'Helsinki relay', hostname: 'hel-relay', address: '198.51.100.24', cpu: 34, mem: 61, disk: 54, rx: 1.3e6, tx: .7e6 },
    { id: 3, name: 'Singapore gateway', hostname: 'sin-gw', address: '203.0.113.77', cpu: 27, mem: 56, disk: 71, rx: .7e6, tx: .4e6, down: 47 * MIN },
    { id: 4, name: 'Virginia edge', hostname: 'iad-edge', address: '192.0.2.61', cpu: 12, mem: 39, disk: 29, rx: .9e6, tx: .5e6, back: true },
  ];
  const m = (id, name, protocol, host, port, base, agent_id, mode = 'ok', x = {}) => ({ id, name, protocol, host, port, base, agent_id, mode, group: 'custom', path: ['http', 'https'].includes(protocol) ? '/' : null, expect: null, families: 'v4', interval_s: 60, timeout_ms: 5000, enabled: mode !== 'paused', options: {}, created: T0 - 30 * D, ...x });
  targets = [
    m(1, 'Website', 'https', 'www.example.com', 443, 84, null),
    m(2, 'Public API', 'https', 'api.example.com', 443, 46, 1, 'api', { path: '/health', expect: '200' }),
    m(3, 'Frankfurt gateway', 'icmp', '192.0.2.1', null, 12, 1),
    m(4, 'Mail server', 'tcp', 'mail.example.net', 587, 31, 2, 'refused'),
    m(5, 'Resolver', 'dns', 'example.com@192.0.2.53', null, 9, 2),
    m(6, 'Storage gateway', 'icmp', '198.51.100.90', null, 41, 2, 'slow'),
    m(7, 'Singapore upstream', 'icmp', '203.0.113.1', null, 22, 3),
    m(8, 'Old landing page', 'http', 'old.example.org', 80, 120, 1, 'paused'),
    m(9, 'Website certificate', 'tls', 'www.example.com', 443, 61, null),
    m(10, 'Web over QUIC', 'quic', 'www.example.org', 443, 17, 1),
    m(11, 'Relay health', 'tcp', 'relay.example.net', 443, 28, 4),
  ];
  const n = (id, name, cc, down, mem, st = 'online') => ({ id, name, cc, down, mem, st });
  panels = [
    { id: 1, name: 'Main', kind: 'pasarguard', label: 'PasarGuard', version: '5.6.0', address: 'https://panel1.example.com:443/', total: 1200, active: 930, online: 87, enabled: true,
      nodes: [n('1', 'Germany 01', 'DE', 12.7e6, .4), n('2', 'Germany 02', 'DE', 9.4e6, .37), n('3', 'Finland 01', 'FI', 6.3e6, .33), n('4', 'France 01', 'FR', 7.9e6, .42, 'offline'), n('5', 'Netherlands 01', 'NL', 10.8e6, .51)] },
    { id: 2, name: 'Backup', kind: '3x-ui', label: '3X-UI', version: '3.0.2', address: 'https://panel2.example.net:2053/base/', total: 240, active: 201, online: 28, enabled: true,
      nodes: [n('1', 'Sweden 01', 'SE', 4.1e6, .3), n('2', 'Canada 01', 'CA', 3.2e6, .28)] },
  ];
  feeds = [{ id: 1, name: 'Customers', host: 'feed.example.com', added: T0 - 60 * D }, { id: 2, name: 'Test accounts', host: 'pasted', added: T0 - 4 * D }];
  const c = (id, sub, name, family, transport, base, mode = 'ok', since = 0) => ({ id, sub, name, family, transport, base, mode, since });
  subs = [
    c('a1c0de0000000001', 1, 'Customer-A', 'vless', 'tcp+reality', 104), c('a1c0de0000000002', 1, 'Customer-B', 'trojan', 'tcp+tls', 88),
    c('a1c0de0000000003', 1, 'Customer-C', 'vmess', 'ws+tls', 121, 'port', 82 * MIN), c('a1c0de0000000004', 1, 'Customer-D', 'hysteria2', 'quic', 63),
    c('a1c0de0000000005', 1, 'Customer-E', 'vless', 'tcp+reality', 97, 'auth', 3.2 * H), c('a1c0de0000000006', 2, 'Test-TUIC', 'tuic', 'quic', 71),
    c('a1c0de0000000007', 2, 'Test-WG', 'wireguard', 'udp', 58), c('a1c0de0000000008', 2, 'Test-SS', 'shadowsocks', 'tcp', 76),
  ];
  const profile = { check_failures_to_open: 3, check_successes_to_recover: 2, config_failures_to_open: 3, cpu_open_pct: 90, cpu_recover_pct: 75, disk_open_pct: 90, disk_recover_pct: 85, io_open_pct: 20, loss_open_pct: 10, loss_recover_pct: 3, mem_open_available_pct: 10, mem_recover_available_pct: 15, panel_failures_to_open: 3 };
  settings = { profile: { ...profile }, defaults: profile }; windows = [];
  tg = { token_stored: true, settings: { enabled: true, chat_id: 100000482, language: 'en', humor: false, milestones: true, bot_username: 'example_ivm_bot', daily_digest: true, digest_hour_utc: 5, timezone: 'UTC' } }; proxy = null;
  geo = { auto_update: true, resolve_hostnames: true, package: '@ip-location-db/iptoasn-country', version: '2.3.2026061719', source: 'embedded', running: false, last_check_ms: T0 - 7 * H, last_error: null, last_result: 'up to date' };
  dest = { mode: 'automatic', d: { echo_nonce: false, expect_status: 204, marker: null, url: 'https://www.gstatic.com/generate_204' } };
}
reset();

// ---- state of everything at one moment ------------------------------------------------
const bad = () => scenario !== 'healthy', outage = () => scenario === 'outage';
const edgeBack = () => !bad() || now() >= live.edge;
const agentDown = (a) => a.back ? (edgeBack() ? 0 : now() - (live.edge - 9 * MIN)) : a.down && bad() ? now() - (T0 - a.down) : 0;
const agentState = (a) => a.fresh && now() < a.fresh ? 'waiting' : agentDown(a) ? 'offline' : 'online';
const mode = (t) => !t.enabled ? 'paused' : t.mode === 'api' ? (outage() ? 'timeout' : live.api ? 'timeout' : 'ok') : t.mode === 'paused' ? 'ok' : bad() ? (outage() && t.agent_id === 1 ? 'timeout' : t.mode) : 'ok';
const since = (t) => t.mode === 'api' ? live.api || T0 - 6 * MIN : t.mode === 'slow' ? T0 - 38 * MIN : t.mode === 'refused' ? T0 - 81 * MIN : T0 - 6 * MIN;
const failed = (t) => ['refused', 'timeout'].includes(mode(t));
const lat = (t, at) => wave(at, t.base, .1, t.id, .06) * (mode(t) === 'slow' && at > since(t) ? 3.4 : 1);
const cfgMode = (c) => bad() ? c.mode : 'ok';
const nodeState = (p, n) => bad() && (n.st === 'offline' || outage() && p.id === 1) ? 'offline' : 'online';

const REASON = { refused: ['refused', 'connect', 'Connection refused (os error 111)'], timeout: ['timeout', 'connect', 'no answer within 5 s'] };
function result(t, at) {
  const f = failed(t) && at > since(t), r = f ? REASON[mode(t)] : [null, 'response', null], v = f ? null : lat(t, at), p = t.protocol === 'icmp';
  return { family: 'v4', ts_ms: at, slot_start_ms: at - at % (t.interval_s * 1e3), outcome: f ? 'failed' : 'ok', stage: r[1], reason: r[0], detail: r[2], facts: null, latency_ms: p ? null : v, rtt_avg_ms: p ? v : null, jitter_ms: p && !f ? t.base * .06 : null, sent: p ? 5 : null, received: p ? f ? 0 : 5 : null };
}
function source(t) {
  const a = t.agent_id && agents.find((x) => x.id === t.agent_id);
  return a ? { kind: 'node', id: a.id, name: a.name, state: agentState(a), last_seen_ms: now() - agentDown(a) - 9e3 } : { kind: 'mother', id: null, name: 'Mother server', state: 'online', last_seen_ms: now() - 4e3 };
}
const coverage = (pct) => ({ availability_pct: pct, coverage_pct: 99.93, eligible_slots: 1441, known_slots: 1440, failed_slots: Math.round(1440 * (100 - pct) / 100), successful_slots: Math.round(1440 * pct / 100), maintenance_excluded_ms: 0, method: 'wall-aligned slots per schedule segment' });
const avail = (t) => failed(t) ? 100 - Math.min(99, (now() - since(t)) / D * 100) : t.id === 6 ? 99.86 : 100;
function quality(t) {
  const m = mode(t), f = failed(t), v = lat(t, now());
  return { state: f ? 'failed' : m === 'slow' ? 'degraded' : 'healthy', why: m === 'slow' ? ['latency'] : [], success_pct: f ? 0 : 100, loss: t.protocol === 'icmp' ? { pct: 0, window_s: 600 } : null, jitter: null, cert_days: t.protocol === 'tls' || t.protocol === 'https' ? 61 : null,
    baseline: { checks: 2791, ms: t.base, ms_spread: t.base * .16, jitter_ms: null, jitter_spread: null }, latency: f ? null : { checks: 10, now: v, usual: t.base, limit: t.base * 1.8 + 25, trend: m === 'slow' ? 'rising' : 'normal', window_s: 579 } };
}
function targetView(t) {
  const s = source(t), up = s.state === 'online', at = up ? now() - (now() % 5e4) - 2e3 : s.last_seen_ms, fresh = up && t.enabled;
  const has = !t.firstAt || now() > t.firstAt;
  return { target: { id: t.id, name: t.name, group: t.group, protocol: t.protocol, host: t.host, port: t.port, path: t.path, expect: t.expect, families: t.families, interval_s: t.interval_s, timeout_ms: t.timeout_ms, enabled: t.enabled, agent_id: t.agent_id, options: t.options },
    source: s, changed_ms: t.changed || null, next_ms: now() + 3e4, state: !t.enabled ? 'paused' : !up ? 'unknown' : failed(t) ? 'failed' : quality(t).state,
    families: has ? [{ family: 'v4', fresh, latest: result(t, at), last_success_ms: failed(t) ? since(t) : at, coverage: coverage(avail(t)), quality: quality(t) }] : [] };
}

// ---- incidents, with the wording of the engine ---------------------------------------------
const L = (...a) => a.map(([name, state]) => ({ name, state }));
const NET = (i, ...n) => L(...n.map((x, k) => [x, k < i ? 'ok' : k === i ? 'failed' : 'not_reached']));
const VPN = (i) => NET(i, 'Server name', 'Connection to the server', 'VPN sign-in', 'Traffic through the tunnel', 'Destination');
const why = (cause, confidence, likely_cause, evidence, steps, x = {}) => ({ component: '', cause, confidence, likely_cause, evidence, steps, layers: [], alternatives: [], missing: [], commands: [], ...x });
const clock = (ms) => new Date(ms).toISOString().slice(11, 16) + ' UTC';
const E = {
  refused: () => why('port_closed', 'high', 'The server is reachable, but nothing listens on this port or a firewall rejects it.', ['Failed at connect: refused (Connection refused (os error 111))', '1 of 3 destinations of this source fail'], ['Check that the service runs and listens on this port.', 'Check the firewall on the destination.'], { layers: NET(2, 'Name resolution', 'Network path', 'Transport'), missing: ['The same check from a second source'], commands: ['ping -4 -c 20 mail.example.net', 'nc -4 -vz -w 5 mail.example.net 587'] }),
  timeout: () => why('port_filtered', 'medium', 'The server is reachable, but this port gets no answer: a firewall drops it, or the service is not running.', ['Failed at connect: timeout', 'The server answers ping', 'The website on the same network still answers from the Mother server'], ['Check that the service runs and listens on this port.', 'Allow the port in the firewall of the server and of its provider.'], { layers: NET(2, 'Name resolution', 'Network path', 'Transport', 'TLS', 'Application'), alternatives: ['The service is overloaded and accepts no new connections'], commands: ['ping -4 -c 20 api.example.com', 'nc -4 -vz -w 5 api.example.com 443', 'curl -4 -sS -o /dev/null -w "%{http_code} %{time_total}s\\n" https://api.example.com/health'] }),
  slow: () => why('delay_single', 'low', 'Only this destination became slower: a changed route, congestion on it, or a busy server.', ['Latency ' + Math.round(lat(targets.find((x) => x.id === 6), now())) + ' ms, usually 41 ms, for 38 minutes', '2 other destinations of this source are as fast as usual'], ['Press Diagnose to measure the path while the problem lasts.', 'Compare with another source.'], { alternatives: ['A changed route', 'A busy destination server'], missing: ['The way back from the destination'], commands: ['ping -4 -c 20 198.51.100.90', 'traceroute -n 198.51.100.90'] }),
  silent: (a) => why('node_silent', 'low', 'The node server is down, its IVM service stopped, or it cannot reach this server.', ['Last report at ' + clock(now() - agentDown(a)) + ': CPU ' + a.cpu + '%, memory ' + a.mem + '%, disk ' + a.disk + '%', 'Its monitors succeeded in the last five minutes before', agents.filter((x) => agentState(x) === 'online').length + ' other nodes still report'], ['Check the node server with its provider or over SSH.', 'Check the service on it: systemctl status ivm', "Check that it still reaches this server's address and port."], { alternatives: ['The server is off or restarting', 'Its network or a firewall blocks the way to this server', 'The IVM service on it stopped'], missing: ['Its state since then: a silent node cannot be measured'], commands: ['systemctl status ivm --no-pager', 'sudo ivm node status', 'journalctl -u ivm -n 50 --no-pager'] }),
  port: () => why('vpn_port_closed', 'high', 'The VPN server is reachable, but no service listens on the port of this configuration.', ['Last test: TCP connect failed: connection refused'], ['Start the VPN service on the server.', 'Check that its port is still the one in this configuration.'], { layers: VPN(1) }),
  auth: () => why('vpn_auth', 'medium', 'The VPN server answers but does not accept this configuration: the user was removed or disabled, or its settings changed.', ['TCP and TLS succeed, but no tunnel opens', 'Another configuration on the same server works', 'REALITY passes unknown clients on to the site it imitates, so TLS succeeds even when the key or short ID is wrong'], ['Check in the panel that this user exists and is active.', 'Refresh the subscription to get the current settings.'], { layers: VPN(2), alternatives: ['The VPN server accepts the user but cannot reach the test destination'] }),
  node: () => why('panel_node', 'medium', 'The panel lost its connection to this node: the node server or its VPN service is down, or the way between them is blocked.', ['The panel reports this node as offline', 'The other 4 nodes of the panel are online'], ['Check that the node server and its VPN service run.', 'Check the port between the panel and the node.']),
  nodes: () => why('panel_nodes', 'medium', 'Something the nodes share: the panel server, its network, or a certificate all nodes use.', ['All 5 nodes went offline within one minute', 'The panel itself still answers'], ['Check the panel server and its network first.']),
  source: () => why('source_network', 'high', 'The connection of the source server itself, since most of its destinations fail together.', ['3 of 3 destinations of this source fail', 'The same website still answers from the Mother server'], ["Check the source server's network interface, gateway and firewall.", 'Look for a provider notice or a changed route.', 'Compare the start time with other alerts of this server.'], { commands: ['ip -br address', 'ip route', 'ping -c 5 192.0.2.1'] }),
  disk: () => why('host_disk', 'medium', 'Files fill the filesystem; logs and old packages are common.', ['Between 86 and 91 % used over 10 minutes'], ['Find what grows. IVM never deletes files.'], { commands: ['df -h', 'du -xh --max-depth=2 / 2>/dev/null | sort -h | tail -n 20'] }),
};
const incident = (id, key, title, resource, rule, severity, opened, subject, e, x = {}) => ({ id, title, code: 'INC-' + id, action: e.steps[0], cause: e.likely_cause, subject,
  incident: { id, key, rule, resource, severity, source: null, state: 'open', opened_ms: opened, resolved_ms: null, parent_id: null, recover_evidence: null, ...x, ack_ms: acks[id] || null, silence_until_ms: silences[id] || null, explanation: e,
    last_evidence: { detail: x.detail || '3 failures in a row', value: null, unit: '', threshold: '', observations: 3, coverage_pct: null, window_s: 0, next_check: e.steps[0] }, open_evidence: null } });
function incidents() {
  const out = [], sub = (kind, id = null) => ({ kind, id });
  if (bad()) {
    const a3 = agents.find((a) => a.id === 3), a4 = agents.find((a) => a.id === 4), t = (id) => targets.find((x) => x.id === id && x.enabled);
    if (outage()) {
      out.push(incident(71, 'source:agent-1', 'Most destinations unreachable', 'Network of the source', 'source_network', 'critical', T0 - 6 * MIN, sub('node', '1'), E.source(), { source: 'Frankfurt edge' }));
      for (const x of targets.filter((x) => x.agent_id === 1 && x.enabled)) out.push(incident(71 + x.id * 10, 'check:' + x.id, 'Destination unreachable', x.name + ' (IPv4)', 'check_failure', 'warning', T0 - 6 * MIN + 2e4, sub('monitor', String(x.id)), { ...E.timeout(), likely_cause: E.source().likely_cause, steps: E.source().steps, commands: [] }, { source: 'Frankfurt edge', parent_id: 71 }));
      out.push(incident(72, 'nodes:1', 'Several nodes down', 'Panel Main', 'nodes_multi', 'critical', T0 - 4 * MIN, sub('panel', '1'), E.nodes()));
    } else if (live.api && t(2) && now() - live.api > 6e3) out.push(incident(60, 'check:2', 'Destination unreachable', 'Public API (IPv4)', 'check_failure', 'critical', live.api, sub('monitor', '2'), E.timeout(), { source: 'Frankfurt edge' }));
    if (a4 && !edgeBack()) out.push(incident(58, 'agent:4', 'Server node offline', 'Server node', 'agent_offline', 'critical', live.edge - 9 * MIN, sub('node', '4'), E.silent(a4), { source: a4.name }));
    if (a3) out.push(incident(52, 'agent:3', 'Server node offline', 'Server node', 'agent_offline', 'critical', T0 - 45 * MIN, sub('node', '3'), E.silent(a3), { source: a3.name }));
    if (t(4)) out.push(incident(49, 'check:4', 'Destination unreachable', 'Mail server (IPv4)', 'check_failure', 'critical', T0 - 78 * MIN, sub('monitor', '4'), E.refused(), { source: 'Helsinki relay' }));
    if (t(6)) out.push(incident(54, 'latency:6', 'Slower than usual', 'Storage gateway (IPv4)', 'latency', 'warning', T0 - 33 * MIN, sub('monitor', '6'), E.slow(), { source: 'Helsinki relay' }));
    if (subs.some((c) => c.mode === 'port')) out.push(incident(48, 'config:3', 'Configuration failing', 'Customer-C', 'config_failure', 'warning', T0 - 80 * MIN, sub('config', 'a1c0de0000000003'), E.port()));
    if (subs.some((c) => c.mode === 'auth')) out.push(incident(45, 'config:5', 'Configuration failing', 'Customer-E', 'config_failure', 'warning', T0 - 3.1 * H, sub('config', 'a1c0de0000000005'), E.auth()));
    if (!outage() && panels.some((p) => p.id === 1)) out.push(incident(50, 'node:1:4', 'Node disconnected', 'France 01', 'node_down', 'warning', T0 - 66 * MIN, sub('panel', '1'), E.node()));
  }
  const done = (id, title, resource, opened, lasted, subject, e, x = {}) => { const i = incident(id, 'past:' + id, title, resource, 'check_failure', 'warning', opened, subject, e, x); i.incident.state = 'resolved'; i.incident.resolved_ms = opened + lasted; return i };
  const past = [done(41, 'Disk almost full', 'Disk /', T0 - 21 * H, 95 * MIN, sub('server'), E.disk()), done(37, 'VPN panel cannot be read', 'Panel Backup', T0 - 29 * H, 14 * MIN, sub('panel', '2'), why('panel_unreachable', 'medium', 'The panel does not answer: it is stopped, its server is down, or a firewall blocks this server.', ['3 failed reads in a row: timeout'], ['Check that the panel service runs on its server.', "Allow this server's address in the panel's firewall."])), done(33, 'Destination unreachable', 'Website (IPv4)', T0 - 52 * H, 7 * MIN, sub('monitor', '1'), E.timeout())];
  if (bad() && edgeBack()) { const a = agents.find((x) => x.id === 4); if (a) past.unshift(done(58, 'Server node offline', 'Server node', live.edge - 9 * MIN, 9 * MIN, sub('node', '4'), E.silent(a), { source: a.name })) }
  if (live.gone) past.unshift(done(60, 'Destination unreachable', 'Public API (IPv4)', live.gone[0], live.gone[1] - live.gone[0], sub('monitor', '2'), E.timeout(), { source: 'Frankfurt edge' }));
  out.sort((a, b) => (a.incident.severity === 'critical' ? 0 : 1) - (b.incident.severity === 'critical' ? 0 : 1) || b.incident.opened_ms - a.incident.opened_ms);
  return { open: out, past };
}

// ---- answers ------------------------------------------------------------------------------------
const cpu = (t) => wave(t, 23, .3, 2, .12), ram = (t) => wave(t, 41, .03, 3, .01), disk = (t) => 42.5 + (t - T0) / D * .3, rx = (t) => wave(t, 56, .3, 4), tx = (t) => wave(t, 21, .3, 5);
const counts = (total, ok, badN) => ({ total, ok, bad: badN });
function agentView(a) {
  const s = agentState(a), at = now() - agentDown(a) - 9e3;
  const p = s === 'waiting' ? null : { ts_ms: at, cpu_pct: wave(at, a.cpu, .2, a.id, .1), mem_pct: wave(at, a.mem, .04, a.id, .02), disk_pct: a.disk, swap_pct: 2, load1: a.cpu / 40, rx_bps: wave(at, a.rx, .3, a.id), tx_bps: wave(at, a.tx, .3, a.id), uptime_s: a.back && edgeBack() ? Math.max(30, (now() - live.edge) / 1e3) : 1038891 };
  return { id: a.id, name: a.name, hostname: a.hostname, address: a.address, country: null, version: '1.0.7', created_ms: T0 - 40 * D, state: s, last_seen_ms: s === 'waiting' ? null : at, latency_ms: s === 'online' ? wave(now(), [0, 18, 31, 165, 92][a.id] || 24, .08, a.id) : null, latest: p, checks: targets.filter((t) => t.agent_id === a.id).length, problems: s === 'online' ? targets.filter((t) => t.agent_id === a.id && failed(t)).length : 0 };
}
function health(c) {
  const m = cfgMode(c), at = tests[c.id] || now() - (now() % (15 * MIN)) - 4e3, f = m !== 'ok';
  return { attempts: 96, availability_pct: f ? 100 - c.since / D * 100 : 100, coverage_pct: 100, cert_unverified: false, failed_stage: f ? (m === 'port' ? 2 : 3) : null, last_attempt_ms: at, last_outcome: m === 'port' ? 'transport_failed' : f ? 'handshake_failed' : 'verified', last_reason: m === 'port' ? 'TCP connect failed: connection refused' : m === 'auth' ? 'tunnel closed after the sign-in' : null, last_recovery_ms: null, last_success_ms: f ? T0 - c.since : at, latency_ms: f ? null : wave(at, c.base, .1, c.base) };
}
const cfgBase = (c) => ({ id: c.id, sub_id: c.sub, name: c.name, label: c.name, family: c.family, transport: c.transport, country: null, removed_ms: null });
const cfgView = (c) => ({ config: cfgBase(c), health: health(c), state: cfgMode(c) === 'ok' ? 'working' : 'failed' });
const feedView = (f) => ({ id: f.id, name: f.name, host_hint: f.host, enabled: !f.paused, interval_s: 86400, test_interval_s: 900, last_fetch_ms: T0 - 5 * H, last_ok_ms: f.host === 'pasted' ? f.added : T0 - 5 * H, last_error: null, last_format: 'base64', parse_issues: 0, duplicates: 0, used_bytes: f.id === 1 ? 312 * GB : null, total_bytes: f.id === 1 ? 1024 * GB : null, expire_ms: f.id === 1 ? T0 + 41 * D : null });
const nodeLive = (p, n) => { const on = nodeState(p, n) === 'online'; return { id: n.id, name: n.name, state: on ? 'online' : 'offline', cpu_pct: on ? wave(now(), 12, .2, +n.id) : null, mem_total: 4e9, mem_used: 4e9 * n.mem, down_bps: on ? wave(now(), n.down, .25, +n.id) : null, up_bps: on ? wave(now(), n.down / 10, .25, +n.id) : null, uptime_s: on ? 777600 : null } };
const panelBase = (p) => ({ id: p.id, name: p.name, kind: p.kind, address: p.address, auth: 'password', enabled: p.enabled, interval_s: 300, private_ca: false, spec: null, verified_version: p.version });
function snapshot(p) {
  const l = p.nodes.map((n) => nodeLive(p, n));
  return { version: p.version, core_version: null, core_running: null, unavailable: [], online_window: 'online in the last 2 minutes', node_list: l, nodes: { total: l.length, connected: l.filter((n) => n.state === 'online').length }, users: { total: p.total, active: p.active, online: Math.round(wave(now(), p.online, .1, p.id)), disabled: 3, expired: Math.round(p.total * .15), limited: Math.round(p.total * .05), on_hold: 27 },
    traffic: { down_bytes: 6.1e13 / p.id, up_bytes: 6.8e12 / p.id, scope: 'All nodes' }, remote_host: { cpu_pct: 24, mem_pct: 51, mem_total: 8e9, mem_used: 4.1e9, disk_total: 6e10, disk_used: 2.1e10, uptime_s: 1814400, source: 'reported by the panel about its own host' } };
}
const panelRead = (p) => p.synced || now() - now() % (5 * MIN) - 2e3;
const panelView = (p) => ({ panel: panelBase(p), kind_label: p.label, state: p.enabled ? 'ok' : 'paused', availability_24h: p.id === 2 ? 99.3 : 100, last_error: null, last_ok_ms: panelRead(p), snapshot: snapshot(p), recent: Array.from({ length: 18 }, (_, i) => ({ ts_ms: panelRead(p) - (17 - i) * 5 * MIN, ok: true, detail: null, error_kind: null, latency_ms: wave(T0 - i * 5 * MIN, 54, .1, p.id) })) });
const location_ = (n) => ({ address: null, address_source: 'none', country: n.cc, geoip: null, ip: null, ip_note: 'not reported by the panel', manual: n.cc, operator_address: null, panel_country: null, resolved_from: null, source: 'manual' });
const span = (r) => ({ to: now(), from: now() - (RANGE[r] || 24) * H });
function buckets(from, to, make) { const n = 96, step = Math.max(MIN, Math.ceil((to - from) / n / MIN) * MIN), out = []; for (let t = from - from % step; t <= to; t += step) out.push(make(t)); return { step, out } }
const OPS = { pasarguard: [['POST', 'api/admin/token'], ['GET', 'api/system'], ['GET', 'api/nodes/simple'], ['GET', 'api/nodes/realtime_stats']], '3x-ui': [['POST', 'login'], ['GET', 'panel/api/server/status'], ['GET', 'panel/api/inbounds/list'], ['POST', 'panel/api/inbounds/onlines']] };

function report(kind, id) {
  const good = (component, problem, steps = []) => ({ verdict: 'good', problem, steps, explanation: { component, cause: '', likely_cause: '', confidence: null, layers: [], evidence: [], alternatives: [], missing: [], steps: [], commands: [] } });
  const step = (title, verdict, summary, measured = [], x = {}) => ({ title, verdict, summary, measured, ...x });
  const wrong = (verdict, problem, e, steps) => ({ verdict, problem, explanation: e, steps });
  if (kind === 'monitor') {
    const t = targets.find((x) => String(x.id) === id); if (!t) return null; const m = mode(t);
    if (outage() && t.agent_id === 1) return wrong('bad', 'The check fails: no answer in time.', { ...E.source(), layers: NET(1, 'Name resolution', 'Network path', 'Transport') }, [step('The check itself', 'bad', 'No answer within 5 s.'), step('Route', 'bad', 'No hop after the gateway answers.', [['Hops that answered', '1']], { missing: ['The path back; it can differ from the path there'] })]);
    if (m === 'refused') return wrong('bad', 'The check fails: the connection is refused.', E.refused(), [step('The check itself', 'bad', 'The server refuses the connection.', [['Refused after', '31 ms']]), step('Ping', 'good', 'The server answers ping.', [['Latency', '30 ms'], ['Loss', '0%']])]);
    if (m === 'timeout') return wrong('bad', 'The check fails: no answer in time.', E.timeout(), [step('The check itself', 'bad', 'No answer within 5 s.'), step('Ping', 'good', 'The server answers ping.', [['Latency', '46 ms'], ['Loss', '0%']]), step('Route', 'good', 'The destination answers after 9 hops with 0% loss.', [], { missing: ['The path back; it can differ from the path there'] })]);
    if (m === 'slow') return wrong('warning', 'The destination answers slower than usual.', { ...E.slow(), confidence: 'medium', likely_cause: E.slow().likely_cause, evidence: [E.slow().evidence[0], 'The delay appears at hop 6 and stays until the destination', '2 other destinations of this source are as fast as usual'] }, [step('Ping', 'warning', 'Every reply arrives, but late.', [['Latency', '139 ms'], ['Usual', '41 ms'], ['Loss', '0%']]), step('Route', 'warning', 'The delay grows at hop 6.', [], { head: ['Hop', 'Address', 'Latency', 'Loss'], rows: [['1', '198.51.100.1', '1 ms', '0%'], ['4', '203.0.113.9', '18 ms', '0%'], ['6', '203.0.113.42', '131 ms', '0%'], ['9', '198.51.100.90', '139 ms', '0%']], missing: ['The path back; it can differ from the path there'] })]);
    return good(t.name, 'The check succeeds now.', [step('The check itself', 'good', 'The destination answers as expected.', [['Latency', Math.round(lat(t, now())) + ' ms']])]);
  }
  if (kind === 'config') {
    const c = subs.find((x) => x.id === id); if (!c) return null; const m = cfgMode(c);
    if (m === 'port') return wrong('bad', 'The configuration does not work.', E.port(), [step('Test through the tunnel', 'bad', 'TCP connect failed: connection refused.'), step('Ping', 'good', 'The VPN server answers ping.', [['Loss', '0%']])]);
    if (m === 'auth') return wrong('bad', 'The configuration does not work.', E.auth(), [step('Test through the tunnel', 'bad', 'The tunnel is closed right after the sign-in.'), step('TLS with the configured server name', 'good', 'The server completes TLS with the configured server name.')]);
    return good(c.name, 'The configuration works now.', [step('Test through the tunnel', 'good', 'Traffic passes the tunnel; one request takes ' + Math.round(c.base) + ' ms')]);
  }
  const a = agents.find((x) => String(x.id) === id); if (!a) return null;
  if (outage() && a.id === 1) return wrong('warning', 'The node reports, but most of its monitors fail.', E.source(), []);
  if (agentState(a) !== 'offline') return good(a.name, 'The node reports normally.');
  return wrong('bad', 'The node has not reported since ' + clock(now() - agentDown(a)) + '.', why('node_unreachable', 'medium', 'The node server does not answer from here either: it is off, or its network is down.', [...E.silent(a).evidence, 'The address of the last connection does not answer ping'], ['Check the server in the console of its provider.', 'Look for a provider notice about its network.'], { alternatives: ['The server runs, but its firewall drops ping'], missing: E.silent(a).missing, commands: E.silent(a).commands }), [step('Ping to the last known address', 'bad', 'No reply to 5 packets.', [['Loss', '100%']]), step('Other nodes', 'good', 'The other nodes still report, so this server is reachable.')]);
}

const ok = (body, status = 200) => ({ status, body }), no = (status, message, error = 'invalid') => ({ status, body: { error, message } });
const R = [];
const on = (method, path, fn) => R.push([method, new RegExp('^' + path.replace(/:id/g, '([^/]+)') + '$'), fn]);
on('GET', 'session', () => ok(offlineLogin() ? { authenticated: false, credential: { kind: 'digits', length: 8 } } : { authenticated: true, csrf: 'preview', idle_expires_at: new Date(now() + H).toISOString(), absolute_expires_at: new Date(now() + 8 * H).toISOString() }));
const offlineLogin = () => window.IVMPreviewPage === 'login';
on('POST', 'auth/login', (_, b) => /^\d{8,32}$/.test(b?.pin || '') ? ok({ authenticated: true, csrf: 'preview' }) : no(401, 'Wrong code', 'invalid_credentials'));
on('POST', 'auth/logout', () => ok({}));
on('POST', 'auth/code', (_, b) => /^\d{8,32}$/.test(b.new) ? ok({}) : no(400, 'Use 8 to 32 digits.'));
on('GET', 'overview', () => {
  const { open, past } = incidents(), top = open.filter((x) => !x.incident.parent_id), A = agents.map(agentState), M = targets.filter((t) => t.enabled), pn = panels.flatMap((p) => p.nodes.map((n) => nodeState(p, n))), t = now();
  const src = (x) => source(x).state === 'online', C = subs.map(cfgMode), T = t - 4e3;
  return ok({ at: T, interval: 10, host: 'Mother server', server_status: 'ok', uptime: 18.4 * 86400 + (t - T0) / 1e3, cpu: cpu(T), ram: ram(T), disk: disk(T), rx: rx(T), tx: tx(T), online_users: 115,
    nodes: counts(A.length, A.filter((s) => s === 'online').length, A.filter((s) => s === 'offline').length), panels: counts(panels.length, panels.filter((p) => p.enabled).length, 0), vpn_nodes: counts(pn.length, pn.filter((s) => s === 'online').length, pn.filter((s) => s !== 'online').length),
    configs: counts(C.length, C.filter((m) => m === 'ok').length, C.filter((m) => m !== 'ok').length), monitors: counts(M.length, M.filter((x) => src(x) && !failed(x)).length, M.filter((x) => src(x) && failed(x)).length),
    alerts: top.length, incidents: top.slice(0, 5), events: [...past.map((x) => ({ id: x.incident.id, title: x.title, resource: x.incident.resource, source: x.incident.source, kind: 'recovered', at: x.incident.resolved_ms, lasted_ms: x.incident.resolved_ms - x.incident.opened_ms })), ...top.map((x) => ({ id: x.incident.id, title: x.title, resource: x.incident.resource, source: x.incident.source, kind: 'opened', at: x.incident.opened_ms, lasted_ms: null }))].filter((e) => t - e.at < 3 * D).sort((a, b) => b.at - a.at).slice(0, 6) });
});
on('GET', 'server', () => {
  const t = now() - 4e3, v = (kind, subject, value, unit = 'percent') => ({ kind, subject, value, unit, reason: null, ts_ms: t }), mt = 8 * GB;
  return ok({ freshness: 'fresh', interval_seconds: 10, sampled_at_ms: t, observer: { id: 'mother', label: 'Mother server', scope: 'host' }, services: { certificate_days: 61, engine: true, telegram: tg.settings ? 'ok' : 'off' }, capacity: [],
    latest: [v('host.cpu.util', 'cpu', cpu(t)), v('host.cpu.count', 'cpu', 4), v('host.load.1m', 'load', .84), v('host.mem.total', 'memory', mt), v('host.mem.available', 'memory', mt * (1 - ram(t) / 100)), v('host.fs.used', '/', 80 * GB * disk(t) / 100), v('host.fs.free', '/', 80 * GB * (1 - disk(t) / 100)), v('host.swap.total', 'swap', 2 * GB), v('host.swap.used', 'swap', .1 * GB)] });
});
on('GET', 'server/history', (_, __, q) => { const { from, to } = span(q.get('range')), f = { cpu, memory: ram, disk }[q.get('res')] || cpu, b = buckets(from, to, (t) => ({ t, v: f(t), max: f(t) * 1.08 })); return ok({ from_ms: from, to_ms: to, step_ms: b.step, points: b.out }) });
on('GET', 'traffic', (_, __, q) => { const { from, to } = span(q.get('range')), b = buckets(from, to, (t) => ({ t, rx: rx(t), tx: tx(t), rx_max: rx(t) * 1.08, tx_max: tx(t) * 1.08 })); return ok({ from_ms: from, to_ms: to, step_ms: b.step, points: b.out }) });
on('GET', 'incidents', () => { const { open, past } = incidents(), all = [...open, ...past]; return ok({ incidents: all, delivery: { pending: 0 }, outbox: tg.settings ? [...(tg.sent || []), ...all.filter((x) => !x.incident.parent_id).flatMap((x) => [...(x.incident.resolved_ms ? [{ id: 'r' + x.id, incident_id: x.incident.id, kind: 'recovered', state: 'delivered', attempts: 1, created_ms: x.incident.resolved_ms, delivered_ms: x.incident.resolved_ms + 900, last_error: null }] : []), { id: 'o' + x.id, incident_id: x.incident.id, kind: 'open', state: 'delivered', attempts: 1, created_ms: x.incident.opened_ms, delivered_ms: x.incident.opened_ms + 900, last_error: null }])].sort((a, b) => b.created_ms - a.created_ms) : [] }) });
on('POST', 'incidents/:id/ack', ([id]) => { acks[id] = now(); return ok({}) });
on('POST', 'incidents/:id/silence', ([id], b) => { silences[id] = now() + (b?.minutes || 60) * MIN; return ok({}) });
// monitors
on('GET', 'targets', () => ok({ range: '1d', targets: targets.map(targetView) }));
const T = (id) => targets.find((x) => String(x.id) === id);
on('GET', 'targets/:id/history', ([id], _, q) => { const t = T(id); if (!t) return no(404, 'Not found'); const { from, to } = span(q.get('range')), s = source(t), end = s.state === 'online' ? to : s.last_seen_ms, stop = t.enabled ? end : T0 - 5 * H, b = buckets(from, to, (at) => { const f = failed(t) && at > since(t), n = at <= stop; return { t: at, ok: n && !f ? 5 : 0, fail: n && f ? 5 : 0, unknown: 0, v: n && !f ? lat(t, at) : null, max: n && !f ? lat(t, at) * 1.12 : null } }); return ok({ family: 'v4', from_ms: from, to_ms: to, step_ms: b.step, points: b.out }) });
on('GET', 'targets/:id/details', ([id], _, q) => { const t = T(id); if (!t) return no(404, 'Not found'); const { from, to } = span(q.get('range')), f = failed(t), s = since(t), r = f ? REASON[mode(t)] : null, run = (outcome, a, b, x = {}) => ({ outcome, from_ms: a, to_ms: b, checks: Math.max(1, Math.round((b - a) / 1e3 / t.interval_s)), detail: null, reason: null, stage: 'response', ...x }), fail = f ? run('failed', s, to, { reason: r[0], stage: r[1], detail: r[2] }) : null;
  return ok({ family: 'v4', from_ms: from, to_ms: to, created_ms: t.created, changes: [], schedule: [], coverage: coverage(avail(t)), last_success_ms: f ? s : to - 2e4, last_failure: fail, runs: fail ? [fail, run('ok', from, s)] : [run('ok', from, to)], stats_from_ms: from, stats: { ok: f ? 1358 : 1440, failed: f ? 82 : 0, unknown: 0, avg_ms: t.base, min_ms: t.base * .8, max_ms: t.base * (mode(t) === 'slow' ? 4 : 1.4), jitter_ms: t.protocol === 'icmp' ? t.base * .06 : null, sent: t.protocol === 'icmp' ? 7200 : null, received: t.protocol === 'icmp' ? 7196 : null } }) });
on('GET', 'targets/:id/quality', ([id]) => { const t = T(id); if (!t) return no(404, 'Not found'); const m = mode(t), e = m === 'refused' ? E.refused() : m === 'timeout' ? E.timeout() : m === 'slow' ? E.slow() : why('unknown', 'low', 'The measurements do not point to one cause.', [], [], {}); return ok({ family: 'v4', state: quality(t).state, quality: quality(t), commands: e.commands, day: { checks: 1440, p50: t.base, p95: t.base * 1.2, p99: t.base * 1.4 }, explanation: { ...e, component: t.name } }) });
on('POST', 'targets', (_, b) => { const t = { ...b, id: nextId++, base: 25 + rnd(nextId) * 60, mode: 'ok', enabled: true, created: now(), firstAt: now() + 2500 }; targets.push(t); return ok({ id: t.id }, 201) });
on('PUT', 'targets/:id', ([id], b) => { const t = T(id); if (!t) return no(404, 'Not found'); const n = b.target, moved = ['protocol', 'host', 'port', 'path'].filter((k) => (n[k] ?? null) !== (t[k] ?? null)); if (moved.length && !b.confirm_reset) return { status: 409, body: { error: 'confirm_reset', fields: moved } }; Object.assign(t, n, moved.length ? { mode: 'ok', changed: now(), firstAt: now() + 2500 } : {}); return ok({ changed: true }) });
on('DELETE', 'targets/:id', ([id]) => { targets = targets.filter((t) => String(t.id) !== id); return ok({}) });
on('POST', 'targets/:id/(run|first|check|enable|disable|pause|resume|remove|delete)', ([id, a]) => { const t = T(id); if (!t) return no(404, 'Not found'); if (a === 'enable' || a === 'resume') { t.enabled = true; if (t.mode === 'paused') t.mode = 'ok' } if (a === 'disable' || a === 'pause') t.enabled = false; if (a === 'remove' || a === 'delete') targets = targets.filter((x) => x !== t); return ok({ accepted: true }, a === 'check' ? 202 : 200) });
// nodes
on('GET', 'agents', () => ok({ agents: agents.map(agentView), heartbeat_s: 30, offline_after_ms: 105000, pending: pairs.filter((p) => !p.joined).map((p) => ({ id: p.id, name: p.name, created_ms: p.at, expires_ms: p.at + 15 * MIN })) }));
const AG = (id) => agents.find((x) => String(x.id) === id);
on('GET', 'agents/:id/history', ([id], _, q) => { const a = AG(id); if (!a) return no(404, 'Not found'); const { from, to } = span(q.get('range')), gone = agentDown(a), end = to - gone, was = a.back && edgeBack() ? [live.edge - 9 * MIN, live.edge] : null; const b = buckets(from, end, (t) => ({ ts_ms: t, cpu_pct: wave(t, a.cpu, .2, a.id, .1), mem_pct: wave(t, a.mem, .04, a.id, .02), disk_pct: a.disk, swap_pct: 2, load1: a.cpu / 40, rx_bps: wave(t, a.rx, .3, a.id), tx_bps: wave(t, a.tx, .3, a.id), uptime_s: 1e6 }));
  return ok({ range: q.get('range'), from_ms: from, to_ms: to, step_ms: b.step, expected_ms: 30000, offline_after_ms: 105000, gaps: gone ? [{ from_ms: end, to_ms: null }] : was && bad() ? [{ from_ms: was[0], to_ms: was[1] }] : [], points: b.out }) });
on('POST', 'agents/pair', (_, b) => { const p = { id: 'p' + nextId++, name: b.name, node: b.node, at: now(), seen: 0 }; pairs = pairs.filter((x) => x.id !== b.replaces).concat(p); return ok({ id: p.id, code: 'PREVW-SAMPL', expires_ms: p.at + 15 * MIN, pinned: false, restricted: false, join: "sudo ivm node join --server 'https://monitor.example.com/preview'" }) });
on('GET', 'agents/pair/:id', ([id]) => { const p = pairs.find((x) => x.id === id); if (!p) return ok({ state: 'gone' }); if (!p.joined && now() - p.at > 9e3) { p.joined = now(); const a = p.node && AG(String(p.node)); if (a) { delete a.down; delete a.back; p.agent = a.id } else { p.agent = nextId++; agents.push({ id: p.agent, name: p.name, hostname: 'new-node', address: '192.0.2.44', cpu: 9, mem: 31, disk: 22, rx: 2e5, tx: 1e5, fresh: now() + 5e3 }) } } return ok(p.joined ? { state: 'joined', agent_id: p.agent, joined_ms: p.joined - 2e4 } : { state: 'waiting' }) });
on('DELETE', 'agents/pair/:id', ([id]) => { pairs = pairs.filter((p) => p.id !== id); return ok({}) });
on('PATCH', 'agents/:id', ([id], b) => { AG(id).name = b.name; return ok({}) });
on('DELETE', 'agents/:id', ([id]) => { agents = agents.filter((a) => String(a.id) !== id); targets = targets.filter((t) => String(t.agent_id) !== id); return ok({}) });
// panels
const P = (id) => panels.find((p) => String(p.id) === id);
on('GET', 'panels', () => ok({ panels: panels.map(panelView), catalog: Object.entries(OPS).map(([adapter, o]) => ({ adapter, name: adapter, auth: ['password', 'token'], operations: o.map(([method, path]) => ({ method, path, semantics: '' })) })), catalog_total: 14, verified_live: 0 }));
on('GET', 'panels/:id/history', ([id], _, q) => { const p = P(id); if (!p) return no(404, 'Not found'); const s = +q.get('range') || 86400, to = now(), v = snapshot(p), b = buckets(to - s * 1e3, to, (t) => ({ t, ok: true, err: null, reset: false, lat: wave(t, 54, .1, p.id), online: Math.round(wave(t, p.online, .25, p.id)), active: p.active, cpu: wave(t, 24, .2, 3), mem: 51, nodes: v.nodes.total, nodes_on: t > T0 - 66 * MIN ? v.nodes.connected : v.nodes.total, down: 6e13, up: 6.5e12, down_mbps: wave(t, 229, .3, 2), up_mbps: wave(t, 25, .3, 2) }));
  return ok({ panel: panelBase(p), kind_label: p.label, range: s, reads: 288, availability_24h: 100, latest: v, series: b.out, nodes: p.nodes.map((n) => { const on = nodeState(p, n) === 'online'; return { id: n.id, name: n.name, state: on ? 'online' : 'offline', present: true, availability: on ? 100 : 95.4, observations: 288, changes: [], changed_ms: null, down_since_ms: on ? null : T0 - 66 * MIN, downtime_ms: on ? 0 : now() - T0 + 66 * MIN, last_online_ms: on ? panelRead(p) : T0 - 66 * MIN } }) }) });
const nodeEvent = (p, n) => nodeState(p, n) === 'online' ? null : { kind: 'offline', start_ms: T0 - 66 * MIN, end_ms: null, last_ok_ms: T0 - 71 * MIN, observed_ms: now() - T0 + 66 * MIN, steps: [{ ts: T0 - 71 * MIN, what: 'last_ok' }, { ts: T0 - 66 * MIN, what: 'offline' }] };
on('GET', 'panels/:id/nodes', ([id]) => { const p = P(id); if (!p) return no(404, 'Not found'); return ok({ panel: { id: p.id, name: p.name, kind: p.kind, kind_label: p.label, enabled: p.enabled }, panel_ok: true, observed_ms: panelRead(p), nodes: p.nodes.map((n) => { const e = nodeEvent(p, n), l = nodeLive(p, n); return { ...l, message: null, availability_24h: e ? 95.4 : 100, coverage_24h: 100, samples_24h: 288, observed_ms: panelRead(p), last_online_ms: e ? T0 - 71 * MIN : panelRead(p), latest_event: e, open_event: e, location: location_(n), trend: Array.from({ length: 48 }, (_, i) => wave(T0 - (47 - i) * 30 * MIN, n.down, .25, +n.id)) } }) }) });
on('GET', 'panels/:id/nodes/:id/history', ([id, nid], _, q) => { const p = P(id), n = p?.nodes.find((x) => x.id === nid); if (!n) return no(404, 'Not found'); const from = +q.get('from'), to = +q.get('to'), e = nodeEvent(p, n), l = nodeLive(p, n), b = buckets(from, to, (t) => { const up = !e || t < e.start_ms, v = wave(t, n.down, .25, +n.id); return { t, n: 3, state: up ? 'up' : 'down', cpu: up ? 12 : null, mem_pct: up ? n.mem * 100 : null, base: n.down, down_avg: up ? v : null, down_max: up ? v * 1.1 : null, down_min: up ? v * .9 : null, up_avg: up ? v / 10 : null, up_max: up ? v / 9 : null } });
  return ok({ now: now(), from, to, bucket_ms: b.step, buckets: b.out, events: e ? [e] : [], panel: { id: p.id, name: p.name, kind_label: p.label }, node: { ...l, core_version: null, node_version: null, message: null, location: location_(n) }, last: { state: l.state, ts: panelRead(p), down_bps: l.down_bps, up_bps: l.up_bps }, stats: { state: l.state, availability_pct: e ? 95.4 : 100, coverage_pct: 100, samples: 288, precision_ms: b.step, first_ms: from, last_ms: panelRead(p), last_online_ms: e ? T0 - 71 * MIN : panelRead(p), offline_observed_ms: e ? now() - e.start_ms : 0, down_now: l.down_bps, up_now: l.up_bps, down_avg: n.down, up_avg: n.down / 10, down_peak: n.down * 1.3, up_peak: n.down / 8 } }) });
on('PUT', 'panels/:id/nodes/:id/location', ([id, nid], b) => { const n = P(id).nodes.find((x) => x.id === nid); if (b.country && !/^[A-Z]{2}$/.test(b.country)) return no(400, 'Use a two-letter country code.'); n.cc = b.country || null; return ok({}) });
on('POST', 'panels/normalize', (_, b) => { try { const u = new URL(b.url); if (u.protocol !== 'https:') return ok({ error: 'Use https://' }); return ok({ url: u.origin + u.pathname.replace(/\/?$/, '/'), changed: false, notes: [] }) } catch { return ok({ error: 'This is not a valid address.' }) } });
on('POST', 'panels', (_, b) => { if (!b.token && !b.password) return { status: 422, body: { error: { stage: 'auth', kind: 'bad_credentials', message: 'the panel rejected the credentials' } } }; const p = { id: nextId++, name: b.name || 'New panel', kind: b.kind, label: { pasarguard: 'PasarGuard', '3x-ui': '3X-UI', marzban: 'Marzban' }[b.kind] || b.kind, version: '1.0.0', address: b.url, total: 40, active: 31, online: 6, enabled: true, nodes: [{ id: '1', name: 'Node 01', cc: null, down: 2e6, mem: .3, st: 'online' }] }; panels.push(p); return ok({ id: p.id, nodes: { nodes_total: 1 } }, 201) });
on('POST', 'panels/:id/(sync|enable|disable)', ([id, a]) => { const p = P(id); if (a === 'sync') { setTimeout(() => { p.synced = now() }, 1500); return ok({}, 202) } p.enabled = a === 'enable'; return ok({}) });
on('DELETE', 'panels/:id', ([id]) => { panels = panels.filter((p) => String(p.id) !== id); return ok({}) });
// subscriptions
const FAM = [['vless', 'VLESS'], ['vmess', 'VMess'], ['trojan', 'Trojan'], ['shadowsocks', 'Shadowsocks'], ['hysteria2', 'Hysteria2'], ['tuic', 'TUIC'], ['wireguard', 'WireGuard'], ['socks5', 'SOCKS5'], ['http', 'HTTP(S) proxy']].map(([id, label]) => ({ id, label, engine: 'built in' }));
on('GET', 'subscriptions', () => ok({ destination: dest.d, destination_mode: dest.mode, destination_presets: [{ id: 'google', label: 'Google connectivity check', url: 'https://www.gstatic.com/generate_204' }, { id: 'cloudflare', label: 'Cloudflare connectivity check', url: 'https://cp.cloudflare.com/generate_204' }], engine: { installed: true, name: 'shoes 0.3.2' }, families: FAM, subscriptions: feeds.map((f) => ({ subscription: feedView(f), configs: subs.filter((c) => c.sub === f.id).map(cfgView) })) }));
on('POST', 'subscriptions', (_, b) => { if (!b.content && !/^https:\/\/\S+\.\S+/.test(b.url)) return no(400, 'Enter an https:// link.'); const f = { id: nextId++, name: b.name || 'Feed ' + nextId, host: b.content ? 'pasted' : new URL(b.url).hostname, added: now() }; feeds.push(f); subs.push({ id: 'b0' + String(nextId).padStart(14, '0'), sub: f.id, name: 'Imported-1', family: 'vless', transport: 'tcp+tls', base: 90, mode: 'ok', since: 0 }); return ok({ id: f.id, configs: 1, duplicates: 0, issues: [], format: 'base64', reconciled: { added: 1, removed: 0, returned: 0, unchanged: 0 } }, 201) });
on('POST', 'subscriptions/:id/(refresh|enable|disable)', ([id, a]) => { const f = feeds.find((x) => String(x.id) === id); if (a !== 'refresh') f.paused = a === 'disable'; return ok({ configs: subs.filter((c) => c.sub === f.id).length, issues: [], reconciled: { added: 0, removed: 0, returned: 0, unchanged: 1 } }) });
on('DELETE', 'subscriptions/:id', ([id]) => { feeds = feeds.filter((f) => String(f.id) !== id); subs = subs.filter((c) => String(c.sub) !== id); return ok({}) });
on('GET', 'subscriptions/:id/history', ([id], _, q) => { const n = subs.filter((c) => String(c.sub) === id), from = +q.get('from'), to = +q.get('to'); return ok({ from, to, bucket_ms: D, fetches: Array.from({ length: 6 }, (_, i) => ({ ts: T0 - 5 * H - i * D, ok: i !== 3, configs: i === 3 ? null : n.length, error: i === 3 ? 'timed out' : null, parse_issues: 0 })), stats: { fetches: 30, failures: 1, success_pct: 96.7, last_ok_ms: T0 - 5 * H, parse_issues: 0 }, working: [] }) });
on('POST', 'configs/:id/test', ([id]) => { tests[id] = now(); const c = subs.find((x) => x.id === id), h = health(c); return ok({ result: { outcome: h.last_outcome, reason: h.last_reason, stage: 5, timings: {} } }) });
on('GET', 'configs/:id/history', ([id], _, q) => { const c = subs.find((x) => x.id === id); if (!c) return no(404, 'Not found'); const from = +q.get('from'), to = +q.get('to'), f = cfgMode(c) !== 'ok', s = T0 - c.since, h = health(c), b = buckets(from, to, (t) => { const d = f && t > s, v = wave(t, c.base, .1, c.base); return { t, n: 1, ok: d ? 0 : 1, bad: d ? 1 : 0, state: d ? 'down' : 'up', lat_avg: d ? null : v, lat_min: d ? null : v, lat_max: d ? null : v } });
  return ok({ now: now(), config: cfgBase(c), subscription: { id: c.sub, name: feeds.find((x) => x.id === c.sub)?.name, test_interval_s: 900 }, history: { from, to, bucket_ms: b.step, buckets: b.out, outages: f ? [{ start_ms: s, end_ms: null, observed_ms: now() - s, reason: h.last_reason }] : [], stats: { tests: 96, known: 96, inconclusive: 0, failures: f ? Math.round((now() - s) / 15 / MIN) : 0, availability_pct: h.availability_pct, coverage_pct: 100, last_outcome: h.last_outcome, last_reason: h.last_reason, last_test_ms: h.last_attempt_ms, last_success_ms: h.last_success_ms, last_recovery_ms: null, latency_now: h.latency_ms, latency_avg: c.base, latency_p95: c.base * 1.2, longest_outage_ms: f ? now() - s : null, precision_ms: b.step } } }) });
// diagnoses
on('POST', 'diagnose', (_, b) => { const id = nextId++; diags[id] = { at: now(), ...b }; return ok({ id }, 202) });
on('GET', 'diagnose/:id', ([id]) => { const d = diags[id]; if (!d) return no(404, 'Not found'); const age = now() - d.at; if (age < 4200) return ok({ id: +id, state: age < 900 ? 'queued' : 'running', report: null, error: null }); d.report ||= report(d.kind, d.subject); return ok({ id: +id, kind: d.kind, subject: d.subject, state: d.report ? 'done' : 'failed', report: d.report, error: d.report ? null : 'The item no longer exists.', created_ms: d.at, finished_ms: d.at + 4200 }) });
// Telegram
on('GET', 'telegram', () => ok({ ...clone(tg), sent: undefined, proxy, status: tg.settings ? { state: 'ok', detail: '', at_ms: now() - 4e3, last_delivery_ms: (tg.sent?.[0]?.created_ms) || incidents().open[0]?.incident.opened_ms || T0 - 20 * H } : null }));
on('POST', 'telegram', (_, b) => { if (!tg.settings && !b.token) return no(400, 'Enter the bot token.'); tg.token_stored = true; tg.settings = { enabled: true, bot_username: 'example_ivm_bot', language: 'en', humor: false, milestones: true, daily_digest: true, digest_hour_utc: 5, timezone: 'UTC', ...tg.settings, ...b, token: undefined, approve: undefined }; return ok({}) });
on('DELETE', 'telegram', () => { tg = { token_stored: false, settings: null }; pairing = null; return ok({}) });
on('POST', 'telegram/test', () => { (tg.sent ||= []).unshift({ id: 't' + nextId++, incident_id: null, kind: 'test', state: 'delivered', attempts: 1, created_ms: now(), delivered_ms: now(), last_error: null }); return ok({}, 202) });
on('GET', 'telegram/pair', () => { if (!pairing) return ok({ state: 'none' }); if (now() - pairing.at > 7e3) return ok({ state: 'claimed', bot: 'example_ivm_bot', chat: { name: 'Example operator' } }); return ok({ state: 'waiting', bot: 'example_ivm_bot', code: '000000', link: null, expires_ms: pairing.at + 10 * MIN }) });
on('POST', 'telegram/pair', (_, b) => { if (!b.token && !tg.token_stored) return no(400, 'Enter the bot token.'); pairing = { at: now() }; return ok({}) });
on('DELETE', 'telegram/pair', () => { pairing = null; return ok({}) });
on('POST', 'telegram/pair/confirm', () => { pairing = null; tg = { token_stored: true, settings: { enabled: true, chat_id: 100000482, language: 'en', humor: false, milestones: true, bot_username: 'example_ivm_bot', daily_digest: true, digest_hour_utc: 5, timezone: 'UTC' } }; return ok({}) });
on('POST', 'telegram/proxy/test', () => ok({ report: { proxy_ms: 38, telegram_ms: 121 } }));
on('PUT', 'telegram/proxy', (_, b) => { proxy = { enabled: true, kind: b.kind, host: b.host, port: b.port, username: b.username, has_password: !!b.password }; return ok({ proxy, report: { proxy_ms: 38, telegram_ms: 121 } }) });
on('PATCH', 'telegram/proxy', (_, b) => { proxy.enabled = b.enabled; return ok({}) });
on('DELETE', 'telegram/proxy', () => { proxy = null; return ok({}) });
// settings
on('GET', 'settings', () => ok({ version: '1.0.7', recovery: 'sudo ivm auth reset', monitoring: { host_interval_secs: 10 }, observer: { id: 'mother', label: 'Mother server' }, retention: [['raw samples', '7 days'], ['5-minute rollups', '30 days'], ['hourly rollups', '365 days'], ['check, panel and configuration results', '30 days']].map(([what, keep]) => ({ what, keep })), web: { origin: 'https://monitor.example.com', bind: '0.0.0.0', tls_mode: 'acme', allowed_sources: [], certificate: { issuer: 'Synthetic example CA', not_after: new Date(T0 + 61 * D).toISOString() } } }));
on('GET', 'settings/alerts', () => ok({ ...clone(settings), policy_version: 1, rules: [] }));
on('POST', 'settings/alerts', (_, b) => { if (b.cpu_open_pct <= b.cpu_recover_pct) return no(400, 'CPU must close below the value at which it opens.'); settings.profile = { ...b }; return ok({}) });
on('GET', 'maintenance', () => ok({ active: windows.some((w) => w.start_ms <= now() && w.end_ms > now()), windows }));
on('POST', 'maintenance', (_, b) => { if (!(b.end_ms > b.start_ms)) return no(400, 'The end must be after the start.'); windows.push({ id: 'w' + nextId++, ...b }); return ok({}) });
on('DELETE', 'maintenance/:id', ([id]) => { windows = windows.filter((w) => w.id !== id); return ok({}) });
on('POST', 'settings/test-destination', (_, b) => { if (b.preset) dest = { mode: b.preset, d: { ...dest.d } }; else if (!/^https:\/\//.test(b.url)) return no(400, 'Use an https:// address.'); else dest = { mode: 'custom', d: { url: b.url, expect_status: b.expect_status, marker: b.marker, echo_nonce: false } }; return ok({}) });
on('DELETE', 'settings/test-destination', () => { dest = { mode: 'automatic', d: { echo_nonce: false, expect_status: 204, marker: null, url: 'https://www.gstatic.com/generate_204' } }; return ok({}) });
on('GET', 'geoip', () => ok({ ...geo }));
on('PUT', 'geoip', (_, b) => { Object.assign(geo, b); return ok({}) });
on('POST', 'geoip/check', () => { geo.last_check_ms = now(); return ok({}, 202) });
on('POST', 'backup', () => ok({ file: 'ivm-preview-example.tar', directory: '/var/lib/ivm/backups' }));

// ---- every request ends here --------------------------------------------------------------------
const unknown = [];
window.fetch = async (path, o = {}) => {
  const u = new URL(String(path), 'https://preview.invalid/'), m = (o.method || 'GET').toUpperCase(), p = u.pathname.replace(/^\/(.*\/)?api\/v1\//, '');
  await new Promise((f) => setTimeout(f, 60 + Math.random() * 90));
  if (offline && !p.startsWith('session')) throw new TypeError('Preview: IVM cannot be reached');
  let a = null;
  for (const [mm, re, fn] of R) { const x = mm === m && p.match(re); if (x) { let b; try { b = o.body ? JSON.parse(o.body) : undefined } catch {} a = fn(x.slice(1).map(decodeURIComponent), b, u.searchParams); break } }
  if (!a) { unknown.push(m + ' ' + p); a = no(404, 'Not part of the preview') }
  return new Response(JSON.stringify(a.body), { status: a.status, headers: { 'Content-Type': 'application/json' } });
};
window.EventSource = window.WebSocket = window.XMLHttpRequest = undefined; if (navigator.sendBeacon) navigator.sendBeacon = () => false;

// ---- live simulation: one monitor fails and recovers -------------------------------------------------
let play = true;
setInterval(() => { if (!play || scenario !== 'mixed') return; const t = (now() - T0) % 15e4; if (t > 45e3 && t < 105e3) { live.api ||= now() - 2e3; live.gone = null } else if (live.api) { live.gone = [live.api, now()]; live.api = null } }, 1000);
window.IVMPreview = { unknown, get scenario() { return scenario }, set(s) { scenario = s === 'lost' ? scenario : s; offline = s === 'lost'; if (!offline) { live.api = null; live.gone = null; live.edge = now() + 25e3 } window.IVMApp?.feed(); window.IVMApp?.run(true) }, reset() { reset(); offline = false; scenario = 'mixed'; window.IVMApp?.feed(); window.IVMApp?.run(true) }, play(v) { play = v },
  nav(to) { location.hash = to === 'login' ? '#login' : '#home'; location.reload() } };
})();
