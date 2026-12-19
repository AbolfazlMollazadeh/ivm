// A local fake PasarGuard panel with synthetic data, served over HTTPS with
// a throwaway private CA. Used by the browser tests; never a real panel.
import fs from 'node:fs';
import https from 'node:https';
import os from 'node:os';
import path from 'node:path';
import { execFileSync } from 'node:child_process';

// name, status, download Mbps, upload Mbps
export const NODES = [
  ['Germany 01', 'connected', 78, 9.4], ['Netherlands 01', 'connected', 55, 6], ['Finland 01', 'error', 0, 0],
  ['Turkey 01', 'connected', 15, 1.8], ['Germany 02', 'connected', 45, 5], ['France 01', 'error', 0, 0], ['Sweden 01', 'connected', 30, 3],
].map(([name, status, down, up], i) => ({ id: i + 1, name, status, down, up }));

export async function startFakePanel() {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'ivm-fake-pg-'));
  const ssl = (...a) => execFileSync('openssl', a, { cwd: dir, stdio: 'pipe' });
  ssl('req', '-x509', '-newkey', 'ec', '-pkeyopt', 'ec_paramgen_curve:P-256', '-nodes', '-keyout', 'ca.key', '-out', 'ca.pem', '-days', '2', '-subj', '/CN=IVM test panel CA', '-addext', 'basicConstraints=critical,CA:TRUE', '-addext', 'keyUsage=critical,keyCertSign');
  ssl('req', '-newkey', 'ec', '-pkeyopt', 'ec_paramgen_curve:P-256', '-nodes', '-keyout', 'srv.key', '-out', 'srv.csr', '-subj', '/CN=127.0.0.1');
  fs.writeFileSync(path.join(dir, 'ext'), 'subjectAltName=IP:127.0.0.1\nextendedKeyUsage=serverAuth\n');
  ssl('x509', '-req', '-in', 'srv.csr', '-CA', 'ca.pem', '-CAkey', 'ca.key', '-CAcreateserial', '-out', 'srv.pem', '-days', '2', '-extfile', 'ext');
  const caPem = fs.readFileSync(path.join(dir, 'ca.pem'), 'utf8');
  const state = { down: false, seen: [] };
  const server = https.createServer({ key: fs.readFileSync(path.join(dir, 'srv.key')), cert: fs.readFileSync(path.join(dir, 'srv.pem')) }, (req, res) => {
    let body = '';
    req.on('data', (c) => { body += c; });
    req.on('end', () => {
      state.seen.push(`${req.method} ${req.url}`);
      if (state.down) { res.destroy(); return; }
      const send = (code, obj) => { res.writeHead(code, { 'Content-Type': 'application/json' }); res.end(JSON.stringify(obj)); };
      if (req.method === 'POST' && req.url === '/api/admin/token') return body.includes('username=reader') ? send(200, { access_token: 'synthetic-token', token_type: 'bearer' }) : send(401, { detail: 'Incorrect username or password' });
      if (req.headers.authorization !== 'Bearer synthetic-token') return send(401, { detail: 'Not authenticated' });
      if (req.url === '/api/system') return send(200, { version: '5.6.0', uptime_seconds: 86400, mem_total: 8e9, mem_used: 5.6e9, disk_total: 4e10, disk_used: 3.7e10, cpu_cores: 4, cpu_usage: 30.2, total_user: 1200, online_users: 64, active_users: 230, on_hold_users: 90, disabled_users: 3, expired_users: 500, limited_users: 150, incoming_bandwidth: 5e12, outgoing_bandwidth: 6e13 });
      if (req.url === '/api/nodes/simple') return send(200, { nodes: NODES.map(({ id, name, status }) => ({ id, name, status, core_config_id: 1 })), total: NODES.length });
      if (req.url === '/api/nodes/realtime_stats') return send(200, Object.fromEntries(NODES.map((n) => [n.id, n.status === 'connected' ? { mem_total: 4e9, mem_used: 1.5e9, cpu_cores: 2, cpu_usage: 10 + n.id, incoming_bandwidth_speed: Math.round(n.up * 125000), outgoing_bandwidth_speed: Math.round(n.down * 125000), uptime: 3600 * n.id } : null])));
      return send(404, { detail: 'Not Found' });
    });
  });
  await new Promise((r) => server.listen(0, '127.0.0.1', r));
  return { port: server.address().port, caPem, state, close: () => server.close() };
}
