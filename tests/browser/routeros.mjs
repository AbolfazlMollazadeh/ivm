// A mock MikroTik router: the RouterOS API protocol over TLS, with synthetic
// answers in the shape of RouterOS v7. Not a real device.
import tls from 'node:tls';

const word = (s) => {
  const b = Buffer.from(s), n = b.length;
  const h = n < 0x80 ? [n] : n < 0x4000 ? [(n >> 8) | 0x80, n & 255] : [(n >> 16) | 0xc0, (n >> 8) & 255, n & 255];
  return Buffer.concat([Buffer.from(h), b]);
};
const sentence = (words) => Buffer.concat([...words.map(word), Buffer.from([0])]);
// Complete sentences at the start of a buffer, and the rest.
function parse(b) {
  const out = []; let at = 0, words = [], done = 0;
  while (at < b.length) {
    let n = b[at], skip = 1;
    if (n >= 0xc0) { if (at + 2 >= b.length) break; n = ((n & 0x1f) << 16) | (b[at + 1] << 8) | b[at + 2]; skip = 3; } else if (n >= 0x80) { if (at + 1 >= b.length) break; n = ((n & 0x3f) << 8) | b[at + 1]; skip = 2; }
    if (at + skip + n > b.length) break;
    if (n === 0) { out.push(words); words = []; done = at + 1; at += 1; } else { words.push(b.subarray(at + skip, at + skip + n).toString()); at += skip + n; }
  }
  return [out, b.subarray(done)];
}

export function router({ key, cert, user = 'reader', password = 'synthetic-only' }) {
  const state = { seen: [], wan: true, rx: 4e12, tx: 6e11, t: Date.now(), started: Date.now() - 12 * 864e5 };
  const answers = (cmd) => {
    const now = Date.now(), s = (now - state.t) / 1000; state.t = now; state.rx += s * 5e6; state.tx += s * 6e5;
    const up = Math.floor((now - state.started) / 1000), iface = (name, type, running, rx, tx, more = {}) => ({ name, type, running, disabled: false, 'rx-byte': Math.floor(rx), 'tx-byte': Math.floor(tx), 'rx-error': 0, 'tx-error': 0, 'rx-drop': 0, 'tx-drop': 0, 'link-downs': 1, ...more });
    return {
      '/system/resource/print': [{ uptime: `${Math.floor(up / 86400)}d${up % 86400}s`, version: '7.16.2 (stable)', 'cpu-load': 14, 'free-memory': 700e6, 'total-memory': 1e9, 'free-hdd-space': 90e6, 'total-hdd-space': 128e6, 'architecture-name': 'arm64', 'board-name': 'RB5009UG+S+' }],
      '/system/identity/print': [{ name: 'office-router' }],
      '/system/routerboard/print': [{ routerboard: true, model: 'RB5009UG+S+' }],
      '/system/health/print': [{ name: 'cpu-temperature', value: 47, type: 'C' }],
      '/interface/print': [iface('ether1', 'ether', state.wan, state.rx, state.tx, { 'rx-error': 2, 'rx-drop': 14 }), iface('ether2', 'ether', true, 9e11, 3e12), iface('ether3', 'ether', false, 0, 0), iface('bridge', 'bridge', true, 9e11, 3e12), iface('to-branch', 'l2tp-out', true, 3e9, 2e9), iface('<pppoe-secret-name>', 'pppoe-in', true, 1, 1)],
      '/ip/route/print': state.wan ? [{ gateway: '192.0.2.1', 'immediate-gw': '192.0.2.1%ether1' }] : [],
      '/ppp/active/print': [...Array(18).fill({ service: 'pppoe' }), ...Array(3).fill({ service: 'l2tp' })],
      '/interface/wireguard/peers/print': [{ '.id': '*1', interface: 'wg0', comment: 'Phone', disabled: false, 'last-handshake': '48s' }, { '.id': '*2', interface: 'wg0', comment: 'Laptop', disabled: false, 'last-handshake': '2h11m' }],
      '/ip/ipsec/active-peers/print': [],
    }[cmd];
  };
  const server = tls.createServer({ key, cert }, (c) => {
    let rest = Buffer.alloc(0), inside = false;
    c.on('error', () => {});
    c.on('data', (d) => {
      const [list, r] = parse(Buffer.concat([rest, d])); rest = r;
      for (const s of list) {
        state.seen.push(s);
        const send = (...w) => c.write(sentence(w));
        if (s[0] === '/login') {
          inside = s.includes('=name=' + user) && s.includes('=password=' + password);
          if (!inside) send('!trap', '=message=invalid user name or password (6)');
          send('!done');
        } else if (!inside) { send('!fatal', 'not logged in'); c.end(); } else if (s[0] === '/ip/hotspot/active/print') { send('!trap', '=message=no such command prefix'); send('!done'); } else {
          for (const row of answers(s[0]) || []) send('!re', ...Object.entries(row).map(([k, v]) => `=${k}=${v}`));
          send('!done');
        }
      }
    });
  });
  return { server, state };
}
