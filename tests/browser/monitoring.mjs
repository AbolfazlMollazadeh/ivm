// The 3 AM investigation, end to end on a phone viewport: a fake PasarGuard
// panel (synthetic), 30 days of seeded history (tests/fixtures/seed_history.py)
// and the real UI: VPN Panels > Main > Nodes > Germany 01, its outage,
// range control, metric switch, keyboard and touch inspection, gaps.
// Usage: node tests/browser/monitoring.mjs <base-url> <evidence-dir> <ivm.db> [--serve]
import { createRequire } from 'node:module';
import fs from 'node:fs';
import path from 'node:path';
import { execFileSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';
import { startFakePanel } from './fakepanel.mjs';
import { signIn } from './signin.mjs';
const require = createRequire(import.meta.url);
const { chromium, devices } = require('playwright');

const [base, outDir, db, mode] = process.argv.slice(2);
fs.mkdirSync(outDir, { recursive: true });
const here = path.dirname(fileURLToPath(import.meta.url));
const results = [];
const check = (name, ok, detail = '') => { results.push({ name, ok: !!ok, detail }); console.log(`${ok ? 'PASS' : 'FAIL'} ${name}${detail ? ' — ' + detail : ''}`); };
const fake = await startFakePanel();

const browser = await chromium.launch({ headless: true, channel: 'chrome' });
const ctx = await browser.newContext({ ...devices['iPhone 13'], ignoreHTTPSErrors: true, colorScheme: 'dark' });
await ctx.addInitScript(() => { try { localStorage.setItem('ivm-tz', 'Asia/Tehran'); } catch {} });
const p = await ctx.newPage();
const errors = [];
p.on('pageerror', (e) => errors.push(String(e)));
await p.goto(base + '/login');
await signIn(p, base);
const csrf = (await (await p.request.get(base + '/api/v1/session')).json()).csrf;
const H = { 'X-CSRF-Token': csrf, Origin: new URL(base).origin };
await p.request.post(base + '/api/v1/settings/internal-ranges', { data: { cidrs: ['127.0.0.0/8'], approve: true }, headers: H });
// An earlier suite step may have left panels behind (panels.mjs connects its
// own "Main" against a fake that keeps answering). They are removed so this
// story runs on its own panel only; a live read landing after the seed would
// otherwise overwrite the seeded recent window and race the checks.
const list0 = await (await p.request.get(base + '/api/v1/panels')).json();
for (const x of list0.panels) {
  const d = await p.request.delete(`${base}/api/v1/panels/${x.panel.id}`, { headers: H });
  check(`leftover panel "${x.panel.name}" removed before the story`, d.ok(), String(d.status()));
}
// The longest read interval keeps scheduled reads out of the seeded window;
// the connect itself still performs the first live read.
const r = await p.request.post(base + '/api/v1/panels', { headers: H, data: { kind: 'pasarguard', name: 'Main', url: `https://127.0.0.1:${fake.port}/`, auth: 'password', username: 'reader', password: 'synthetic-pass', interval_s: 3600, ca_pem: fake.caPem, approve: true } });
const j = await r.json();
check('panel connects through the API', r.status() === 201 && j.nodes?.nodes_total === 7, JSON.stringify(j));
const pid = j.id;
const seed = JSON.parse(execFileSync('python3', [path.join(here, '../fixtures/seed_history.py'), db, String(pid)], { encoding: 'utf8' }));
check('fixture seeded', seed.samples > 50000, `${seed.samples} samples, incident at ${new Date(seed.anchor_ms).toISOString()}`);

if (mode === '--serve') { console.log(`serving fake panel on ${fake.port}; panel id ${pid}`); await browser.close(); await new Promise(() => {}); }

const shot = async (n) => { await p.waitForTimeout(900); await p.screenshot({ path: path.join(outDir, n), fullPage: false }); };
const one = async (sel) => (await p.locator(sel).innerText()).replace(/\s+/g, ' ');
await p.goto(base + '/#panels');
await p.waitForSelector('.t-panels .tb .tr');
const line = (await p.locator('.t-panels .tb').textContent()).replace(/\s+/g, ' '); // phones hide the count, not the problem
check('panels list: 5 of 7 nodes online, the outage in words', /5 \/ 7/.test(line) && /2 nodes offline/.test(await one('.t-panels .tb')), line);
await shot('m01-panels-list.png');
await p.click('.t-panels .tb .tr a');
await p.waitForSelector('a.notice[href$="/nodes"]');
await p.click('a.notice[href$="/nodes"]');
await p.waitForSelector('.t-pnodes .tb .tr');
check('nodes tab in the address bar', /#panels\/panel\/\d+\/nodes$/.test(p.url()));
const names = await p.$$eval('.t-pnodes .c-name b', (b) => b.map((x) => x.lastChild.textContent));
check('affected nodes come first', ['Finland 01', 'France 01'].includes(names[0]) && ['Finland 01', 'France 01'].includes(names[1]) && names[2] === 'Turkey 01', names.join(', '));
const tk = (await p.locator('.t-pnodes .tb .tr', { hasText: 'Turkey 01' }).innerText()).replace(/\s+/g, ' ');
check('a traffic drop is a problem of a node that is online', /Online/.test(tk) && /Traffic -\d+% against usual/.test(tk), tk);
await shot('m02-nodes.png');

const t0 = Date.now();
await p.click('.t-pnodes .tb .tr:has-text("Germany 01") a');
await p.waitForSelector('.histplot .plot svg');
check('node page opens with chart', true, `${Date.now() - t0} ms`);
check('the chart is in the first screen', await p.evaluate(() => document.querySelector('.histplot .plot').getBoundingClientRect().top < innerHeight));
const ev = await p.$$eval('#page .tline li', (l) => l.map((x) => x.innerText.replace(/\s+/g, ' ')));
check('events: the outage with its length and the last good observation, in the chosen time zone', ev.some((x) => /Offline for 12 min.*Last seen online .*03:11.*03:12/.test(x)), ev.join(' | '));
check('events: the traffic drop before it, with the usual value and no verdict', ev.some((x) => /Traffic dropped.*From a usual 8\d Mbps to 20 Mbps.*does not prove a fault.*03:05/.test(x)), ev.join(' | '));
check('drop and outage are separate events, newest first', ev.findIndex((x) => /Offline for 12/.test(x)) < ev.findIndex((x) => /03:05/.test(x)));
check('the outage is marked on the chart', (await p.$$('.histplot .pmark')).length >= 1);
await shot('m03-node-24h.png');
// Keyboard inspection
await p.focus('.histplot .plot');
await p.keyboard.press('ArrowLeft'); await p.keyboard.press('ArrowRight');
const tip = await one('.histplot .bubble');
check('keyboard inspection shows date, time and both directions', /\d{2} \w{3},? \d\d:\d\d/.test(tip) && /Download [\d.]+ Mbps/.test(tip) && /Upload [\d.]+ Mbps/.test(tip), tip);
await p.keyboard.press('Escape');
check('Escape ends the inspection', (await p.locator('.histplot .bubble').count()) === 0);
// Touch inspection
const box = await p.locator('.histplot .plot').boundingBox();
await p.touchscreen.tap(box.x + box.width * 0.97, box.y + 60);
check('tap shows a tooltip inside the viewport', await p.evaluate(() => { const t = document.querySelector('.histplot .bubble'); if (!t) return false; const r = t.getBoundingClientRect(); return r.left >= 0 && r.right <= innerWidth; }));
await p.touchscreen.tap(box.x + 20, box.y - 200 > 0 ? box.y - 200 : 5);
// Range control
for (const [label, hours] of [['1H', 1], ['6H', 6], ['7D', 168], ['30D', 720], ['24H', 24]]) {
  const t1 = Date.now();
  const resp = p.waitForResponse((r) => r.url().includes('/history?') && r.status() === 200);
  await p.click(`[data-range="${label}"]`);
  const body = await (await resp).json();
  await p.waitForFunction((n) => document.querySelector('.histplot .plot') && document.querySelector('[data-range][aria-pressed=true]').dataset.range === n, label);
  const labels = await p.$$eval('.scale span', (t) => t.map((x) => x.textContent));
  check(`${label}: queries its own window, labels unique, points bounded`, Math.abs(body.to - body.from - hours * 3600e3) < 120e3 && new Set(labels).size === labels.length && body.buckets.length <= 400, `${body.buckets.length} points, ${Date.now() - t1} ms, ${labels.join(' ')}`);
  if (label === '30D') {
    check('30D keeps the 12-minute outage visible', await p.$$eval('.histplot .pmark', (m) => m.some((e) => e.getBoundingClientRect().width >= 1)));
    check('30D keeps raw transition times', body.events.some((e) => e.kind === 'offline' && e.last_ok_ms && e.observed_ms === 12 * 60e3));
    await shot('m05-node-30d.png');
  }
}
// Metric switch keeps the range
await p.click('[data-range="7D"]'); await p.waitForSelector('[data-range="7D"][aria-pressed=true]');
await p.click('[data-pnm=cpu]');
check('metric switch keeps the range', (await p.getAttribute('[data-range="7D"]', 'aria-pressed')) === 'true' && (await p.getAttribute('[data-pnm=cpu]', 'aria-pressed')) === 'true' && /%/.test(await p.locator('.yax').innerText()));
await shot('m06-node-cpu-7d.png');
// Other scenarios
const api = async (u) => (await p.request.get(base + u)).json();
const nodes = (await api(`/api/v1/panels/${pid}/nodes`)).nodes;
const nid = (n) => nodes.find((x) => x.name === n).id;
const g2 = await api(`/api/v1/panels/${pid}/nodes/${nid('Germany 02')}/history`);
check('insufficient baseline: no drop is invented', !g2.events.some((e) => e.kind === 'traffic_drop') && g2.buckets.every((b) => b.base == null));
const tr = await api(`/api/v1/panels/${pid}/nodes/${nid('Turkey 01')}/history`);
check('Turkey 01: open traffic drop detected', tr.events.some((e) => e.kind === 'traffic_drop' && e.end_ms == null));
const now = Date.now();
const sw = await api(`/api/v1/panels/${pid}/nodes/${nid('Sweden 01')}/history?from=${now - 3 * 864e5}&to=${now}`);
const gapB = sw.buckets.filter((b) => b.t >= seed.gap[0] && b.t + sw.bucket_ms <= seed.gap[1]);
check('missing observations stay missing (no zero traffic)', gapB.length === 0 && sw.stats.coverage_pct < 95, `coverage ${sw.stats.coverage_pct?.toFixed(1)}%`);
await p.goto(`${base}/#panels/panel/${pid}/node/${encodeURIComponent(nid('Sweden 01'))}`);
await p.click('[data-pnm=down_avg]'); await p.click('[data-range="7D"]');
await p.waitForSelector('.histplot .gapband', { timeout: 10000 }).catch(() => {});
check('and are drawn as a gap', (await p.locator('.histplot .gapband').count()) >= 1);
const outage = (await api(`/api/v1/panels/${pid}/nodes/${nid('Germany 01')}/history?from=${now - 3 * 864e5}&to=${now}`)).events.filter((e) => e.kind === 'panel_unreachable');
check('panel outage shows as panel unreachable, not node offline', outage.length === 1);
await p.goto(`${base}/#panels/panel/${pid}/node/${encodeURIComponent(nid('Germany 01'))}`);
await p.waitForFunction(() => /The panel did not answer/.test(document.querySelector('#page').innerText), null, { timeout: 10000 }).catch(() => {});
check('and the page says that the node state was unknown then', /The panel did not answer.*state of the node was unknown/.test(await one('#page')));
await p.click('.backlink'); await p.waitForSelector('.t-pnodes .tb .tr');
check('the back link returns to the nodes list', /\/nodes$/.test(p.url()));
await p.reload(); await p.waitForSelector('.t-pnodes .tb .tr');
check('a reload keeps the page', /\/nodes$/.test(p.url()));
// Panel history and Overview.
await p.goto(`${base}/#panels/panel/${pid}/history`); await p.waitForSelector('.histplot .plot svg', { timeout: 10000 });
for (const m of ['lat', 'host']) { await p.click(`[data-pmetric=${m}]`); await p.waitForSelector(`[data-pmetric=${m}][aria-pressed=true]`); check(`panel history: ${m}`, (await p.locator('.histplot .plot').count()) === 1); }
await p.goto(base + '/#home');
await p.waitForFunction(() => /5 of 7 VPN nodes online/.test(document.querySelector('#avail')?.innerText || ''), null, { timeout: 20000 });
check('overview leads with the problem, not a green summary', (await p.getAttribute('#verdict', 'data-state')) === 'nwarn' && /not working|active problem/.test(await one('#verdict')), await one('#verdict'));
check('no page errors', errors.length === 0, errors.join(' | '));

await browser.close();
fake.close();
const failed = results.filter((r) => !r.ok);
console.log(`${results.length - failed.length}/${results.length} passed`);
process.exit(failed.length ? 1 : 0);
