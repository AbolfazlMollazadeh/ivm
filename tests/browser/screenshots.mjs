// README screenshots from a real IVM build in a controlled lab: every
// value comes from the running engine; the panel is a local server in the
// 3X-UI response shape with synthetic users, targets are local services.
// Usage: node tests/browser/screenshots.mjs <base-url> <out-dir> <tls-dir> <http-port> [wait-s]
import { createRequire } from 'node:module';
import fs from 'node:fs';
import https from 'node:https';
const require = createRequire(import.meta.url);
const { chromium } = require('playwright');

const [base, outDir, tlsDir, httpPort, waitS = '150'] = process.argv.slice(2);
fs.mkdirSync(outDir, { recursive: true });
const tls = { cert: fs.readFileSync(`${tlsDir}/server.pem`), key: fs.readFileSync(`${tlsDir}/server.key`) };
const caPem = fs.readFileSync(`${tlsDir}/lab-ca.pem`, 'utf8');

// Lab panel in the 3X-UI response shape (synthetic users only).
const now = Date.now();
const clients = Array.from({ length: 48 }, (_, i) => ({
  id: i + 1, inboundId: 1 + (i % 3), email: `user-${String(i + 1).padStart(2, '0')}`, enable: i % 11 !== 0,
  up: (i * 7919) % 900000000, down: (i * 104729) % 9000000000, total: i % 9 === 0 ? 1000 : 0,
  expiryTime: i % 13 === 0 ? now - 86400000 : 0,
}));
const LIST = { success: true, obj: [0, 1, 2].map((n) => ({ id: n + 1, remark: `lab-${n + 1}`, enable: true,
  up: clients.filter((c) => c.inboundId === n + 1).reduce((a, c) => a + c.up, 0),
  down: clients.filter((c) => c.inboundId === n + 1).reduce((a, c) => a + c.down, 0),
  clientStats: clients.filter((c) => c.inboundId === n + 1) })) };
const BASE = '/lab/';
const fake = https.createServer(tls, (req, res) => {
  let body = ''; req.on('data', (c) => (body += c));
  req.on('end', () => {
    const send = (code, obj, headers = {}) => { res.writeHead(code, { 'Content-Type': 'application/json', ...headers }); res.end(JSON.stringify(obj)); };
    const rel = req.url.startsWith(BASE) ? req.url.slice(BASE.length) : null;
    if (rel === 'login') return send(200, { success: true }, { 'Set-Cookie': '3x-ui=lab; Path=/; HttpOnly' });
    if (!(req.headers.cookie || '').includes('3x-ui=lab')) return send(404, {});
    if (rel === 'panel/api/inbounds/list') return send(200, LIST);
    if (rel === 'panel/api/inbounds/onlines') return send(200, { success: true, obj: clients.slice(0, 14).map((c) => c.email) });
    if (rel === 'panel/api/server/status') return send(200, { success: true, obj: { cpu: 11.2, mem: { current: 1.3e9, total: 4e9 }, xray: { state: 'running', version: '25.3.6' } } });
    send(404, {});
  });
});
await new Promise((r) => fake.listen(0, '127.0.0.1', r));
const panelUrl = `https://127.0.0.1:${fake.address().port}${BASE}`;

const browser = await chromium.launch({ channel: 'chrome', headless: true });
const ctx = await browser.newContext({ ignoreHTTPSErrors: true, viewport: { width: 1440, height: 900 }, colorScheme: 'dark', deviceScaleFactor: 1 });
const p = await ctx.newPage();
await p.goto(base + '/login');
await p.waitForTimeout(800);
await p.screenshot({ path: `${outDir}/login.png` });
for (const d of '01258947') await p.keyboard.press(d);
await p.waitForURL(base + '/', { timeout: 20000 });
const csrf = (await (await p.request.get(base + '/api/v1/session')).json()).csrf;
const post = (u, d) => p.request.post(base + u, { data: d, headers: { 'X-CSRF-Token': csrf, Origin: new URL(base).origin } });
await post('/api/v1/settings/internal-ranges', { cidrs: ['127.0.0.0/8'], approve: true });
const T = (name, protocol, port, path, group) => post('/api/v1/targets', { name, group, protocol, host: '127.0.0.1', port, path, expect: null, families: 'v4', interval_s: 10, timeout_ms: 2000, approved: true });
await T('Gateway (ICMP)', 'icmp', null, null, 'domestic');
await T('Panel port (TCP)', 'tcp', Number(httpPort), null, 'domestic');
await T('Status page (HTTP)', 'http', Number(httpPort), '/', 'international');
const pr = await post('/api/v1/panels', { kind: '3x-ui', name: 'Lab 3X-UI', url: panelUrl, auth: 'password', username: 'reader', password: 'lab-only', ca_pem: caPem, interval_s: 60, approve: true });
console.log('panel', pr.status());
const sub = ['vless', 'trojan', 'hysteria2'].map((s, i) => s === 'vless'
  ? `vless://b831381d-6324-4d53-ad4f-8cda48b3081${i}@node${i}.example.com:443?security=tls&sni=node${i}.example.com`
  : `${s}://lab-only@node${i}.example.com:443?sni=node${i}.example.com`).join('\n');
console.log('subscription', (await post('/api/v1/subscriptions', { content: sub, name: 'Lab list', approve: true })).status());
console.log(`collecting for ${waitS} s`);
await p.waitForTimeout(Number(waitS) * 1000);

const shot = async (act, file, opts = {}) => {
  await p.click(`#side nav [data-act="${act}"]`);
  await p.waitForTimeout(2500);
  await p.screenshot({ path: `${outDir}/${file}`, ...opts });
};
await p.click('#side nav [data-act="home"]');
await p.waitForTimeout(3000);
await p.screenshot({ path: `${outDir}/overview.png` });
await shot('server', 'network.png', { fullPage: false });
await p.evaluate(() => window.scrollTo(0, 0));
await shot('panels', 'panels.png');
await shot('subs', 'subscriptions.png');
await shot('alerts', 'alerts.png');
await shot('settings', 'settings.png');
await p.click('#bar [data-act="bot"]').catch(() => {});
await p.waitForTimeout(1500);
await p.screenshot({ path: `${outDir}/telegram.png` });
await p.keyboard.press('Escape');
await p.setViewportSize({ width: 390, height: 844 });
await p.click('#bar [data-act="home"]').catch(() => {});
await p.waitForTimeout(2500);
await p.screenshot({ path: `${outDir}/mobile.png` });
await browser.close();
fake.close();
console.log('done');
