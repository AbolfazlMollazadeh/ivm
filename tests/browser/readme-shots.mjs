// README screenshots: the real dashboard on a throwaway instance filled by
// tests/browser/demo-data.py. Readings of the machine that takes the pictures
// (CPU, disks, traffic) and the Telegram pairing are replaced by sample values
// on their way to the page, so nothing about a real host is shown.
// Usage: node tests/browser/readme-shots.mjs <base-url> <out-dir> [login-code] [names…]
import { createRequire } from 'node:module';
import fs from 'node:fs';
const require = createRequire(import.meta.url);
const { chromium } = require('playwright');
const [base, out, code = '01258947', ...only] = process.argv.slice(2);
fs.mkdirSync(out, { recursive: true });

const now = Date.now(), GB = 1024 ** 3;
const jitter = t => { const x = Math.sin(Math.floor(t / 1e4) * 12.9898) * 43758.5453; return (x - Math.floor(x)) * 2 - 1; };
const wave = (t, mid, amp, noise = .035) => mid * (1 + amp * Math.sin(t / 13.75e6 - 1.2) + amp * .15 * Math.sin(t / 1.9e6) + noise * jitter(t));
const rx = t => wave(t, 56, .3), tx = t => wave(t + 4e6, 21, .3);
const LATEST = { 'host.cpu.util|cpu': 23.4, 'host.cpu.count|cpu': 4, 'host.load.1m|load': .84, 'host.load.5m|load': .91, 'host.load.15m|load': .88,
  'host.mem.total|memory': 8 * GB, 'host.mem.available|memory': 4.7 * GB, 'host.mem.used|memory': 3.3 * GB, 'host.mem.available_pct|memory': 58.8,
  'host.swap.total|swap': 2 * GB, 'host.swap.used|swap': .1 * GB, 'host.fs.size|/': 80 * GB, 'host.fs.used|/': 34 * GB, 'host.fs.free|/': 46 * GB, 'host.fs.used_pct|/': 42.5,
  'host.disk.read_bps|vda': 1.2e6, 'host.disk.write_bps|vda': 3.4e6 };
function sample(url, d) {
  const u = new URL(url), path = u.pathname.split('/api/v1/')[1];
  if (path === 'overview') {
    d.history = d.history.map((_, i, a) => { const at = now - (a.length - 1 - i) * 10e3; return { at, rx: rx(at), tx: tx(at) }; });
    const line = (a, mid, amp) => a.map((_, i) => wave(now - (a.length - i) * 10e3, mid, 0, amp));
    Object.assign(d, { cpu: line(d.cpu, 23, .12), ram: line(d.ram, 41, .01), disk: 42.5, uptime: 18.4 * 86400, ping: line(d.ping, 9, .05), status: d.status });
  } else if (path === 'traffic') {
    d.points = d.points.map(p => ({ ...p, rx: rx(p.t), tx: tx(p.t), rx_max: rx(p.t) * 1.08, tx_max: tx(p.t) * 1.08 }));
  } else if (path === 'server') {
    d.latest = d.latest.filter(x => !/^\/.+|^vd[b-z]|zram|^ifb/.test(x.subject)).map(x => ({ ...x, reason: LATEST[x.kind + '|' + x.subject] ? null : x.reason, value: LATEST[x.kind + '|' + x.subject] ?? (x.kind.endsWith('net.rx_bps') ? 7.1e6 : x.kind.endsWith('net.tx_bps') ? 2.6e6 : x.value) }));
    d.capacity = [];
  } else if (path === 'server/history') {
    const mid = { cpu: 23, memory: 41, disk: 42.5, swap: 5 }[u.searchParams.get('res')] ?? 30, step = d.step_ms, amp = mid === 42.5 ? .005 : mid === 23 ? .3 : .05;
    d.points = []; for (let t = d.from_ms; t <= d.to_ms; t += step) { const v = wave(t, mid, amp, amp / 14); d.points.push({ t, v, max: v * 1.06 }); }
  } else if (path === 'telegram') {
    d.token_stored = true;
    d.settings = { enabled: true, chat_id: 100000482, language: 'en', humor: false, milestones: true, bot_username: 'example_ivm_bot', daily_digest: true, digest_hour_utc: 5, timezone: 'UTC' };
    d.status = { state: 'ok', detail: '', at_ms: now - 4000, last_delivery_ms: now - 47 * 60e3 };
    d.proxy = { enabled: true, kind: 'socks5h', host: 'proxy.example.net', port: 1080, username: 'ivm', has_password: true };
  }
  return d;
}

const browser = await chromium.launch({ channel: 'chrome', headless: true });
async function open(width, height, scheme = 'dark') {
  const ctx = await browser.newContext({ ignoreHTTPSErrors: true, viewport: { width, height }, deviceScaleFactor: 2, colorScheme: scheme, ...(width < 600 ? { isMobile: true, hasTouch: true } : {}) });
  const p = await ctx.newPage();
  p.on('pageerror', e => { console.error('page error:', e.message); process.exitCode = 1; });
  await p.route(/\/api\/v1\/(overview|traffic|server|telegram)([/?].*)?$/, async r => {
    if (r.request().method() !== 'GET') return r.continue();
    const x = await r.fetch(); let j; try { j = await x.json(); } catch { return r.fulfill({ response: x }); }
    await r.fulfill({ response: x, json: x.ok() ? sample(r.request().url(), j) : j });
  });
  return { ctx, p };
}
async function login(p) {
  await p.goto(base + '/login'); await p.waitForTimeout(700); await p.fill('#pin-input', code); await p.waitForURL(base + '/');
}
const go = async (p, hash, wait = 2200) => { await p.goto(base + '/#' + hash); await p.waitForTimeout(wait); };
const want = n => !only.length || only.includes(n);
const shot = async (p, name, opt = {}) => { await p.mouse.move(0, 0); await p.screenshot({ path: `${out}/${name}.png`, ...opt }); console.log(name); };
const range = async (p, v) => { await p.click(`[data-act=trange][data-v="${v}"]`); await p.waitForTimeout(1300); };

// The page lists monitors below the server that measures them.
const network = async p => { await go(p, 'network'); const b = p.locator('.srcb', { hasText: 'Frankfurt edge' }); if (await b.getAttribute('aria-expanded') !== 'true') await b.click(); const m = p.locator('.srcb', { hasText: 'Mother server' }); if (await m.getAttribute('aria-expanded') === 'true') await m.click(); await p.waitForTimeout(1200); };
const desktop = {
  overview: async p => { await go(p, 'home'); await range(p, '24H'); },
  server: async p => { await go(p, 'server'); await range(p, '24H'); },
  network,
  'network-detail': async p => { await network(p); await p.locator('text=Public API').first().click(); await p.waitForTimeout(2200); },
  nodes: p => go(p, 'agents'),
  pairing: async p => {
    await go(p, 'agents'); await p.click('#agentsView [data-nd=join]'); await p.waitForTimeout(500);
    await p.fill('#ndForm [name=name]', 'Amsterdam edge'); await p.fill('#ndForm [name=ip]', '192.0.2.44'); await p.click('#ndForm button[type=submit]');
    await p.waitForSelector('[data-nd=copy]'); await p.click('[data-nd=copy]'); await p.waitForTimeout(1300);
  },
  panels: p => go(p, 'panels'),
  'panel-node': p => go(p, 'panels/panel/1/node/3', 2800),
  subscriptions: p => go(p, 'subs'),
  telegram: p => go(p, 'bot'),
  proxy: async p => { await go(p, 'bot'); await p.locator('#tgProxy').evaluate(e => e.scrollIntoView({ block: 'center' })); await p.waitForTimeout(500); },
  alerts: p => go(p, 'alerts'),
  settings: p => go(p, 'settings'),
};
// Pairing leaves a waiting request behind, so it is photographed last.
const jobs = Object.keys(desktop).filter(n => n !== 'pairing' && want(n)), pages = [];
for (let i = 0; i < Math.min(3, jobs.length); i++) pages.push((async () => {
  const { ctx, p } = await open(1440, 900); await login(p);
  for (let n; (n = jobs.shift());) { await desktop[n](p); await shot(p, n); }
  await ctx.close();
})());
await Promise.all(pages);
if (want('login')) { const { ctx, p } = await open(1440, 900); await p.goto(base + '/login'); await p.waitForTimeout(1200); await shot(p, 'login'); await ctx.close(); }
if (want('mobile')) {
  const { ctx, p } = await open(390, 844); await login(p);
  for (const [n, h] of [['overview', 'home'], ['network', 'network'], ['nodes', 'agents'], ['subscriptions', 'subs']]) { await (h === 'network' ? network(p) : go(p, h)); if (h === 'home') await range(p, '24H'); await shot(p, 'mobile-' + n); }
  await ctx.close();
}
if (want('pairing')) { const { ctx, p } = await open(1440, 900); await ctx.grantPermissions(['clipboard-read', 'clipboard-write']); await login(p); await desktop.pairing(p); await shot(p, 'pairing'); await ctx.close(); }
await browser.close();
