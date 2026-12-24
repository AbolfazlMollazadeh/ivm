// The 3 AM investigation, end to end on a phone viewport: a fake PasarGuard
// panel (synthetic), 30 days of seeded history (tests/fixtures/seed_history.py)
// and the real UI: VPN Panels > Main > Nodes > Germany 01, its incident,
// range control, metric switch, keyboard and touch inspection, deep links.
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
// The incident happens at 03:05 local time and must lie well inside the last
// 24 hours, so around that hour the story is told in another zone.
const utcH = new Date().getUTCHours();
const [zone, offsetMin] = utcH >= 22 || utcH < 3 ? ['Asia/Tokyo', 540] : ['Asia/Tehran', 210];
await ctx.addInitScript((z) => { try { localStorage.setItem('ivm-tz', z); } catch {} }, zone);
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
const seed = JSON.parse(execFileSync('python3', [path.join(here, '../fixtures/seed_history.py'), db, String(pid), String(offsetMin)], { encoding: 'utf8' }));
check('fixture seeded', seed.samples > 50000, `${seed.samples} samples, incident at ${new Date(seed.anchor_ms).toISOString()}`);

if (mode === '--serve') { console.log(`serving fake panel on ${fake.port}; panel id ${pid}`); await browser.close(); await new Promise(() => {}); }

const shot = async (n) => { await p.waitForTimeout(900); await p.screenshot({ path: path.join(outDir, n), fullPage: false }); };
await p.goto(base + '/#panels');
await p.waitForSelector('#psum');
const banner = await p.textContent('#psum');
check('panels list: banner says 5 of 7 nodes online', /5 of 7 nodes online/.test(banner), banner.trim());
check('panel card never hides node outage behind green', /2 nodes offline/.test(await p.textContent('.pcard')));
await shot('m01-panels-list.png');
await p.click('.pcard');
await p.waitForSelector('#panelsView .notice[data-v=nodes]');
await p.click('#panelsView .notice[data-v=nodes]');
await p.waitForSelector('.nrow');
check('nodes tab in the address bar', /#panels\/panel\/\d+\/nodes$/.test(p.url()));
const names = await p.$$eval('.nrow .grow b', (b) => b.map((x) => x.textContent));
check('affected nodes come first', ['Finland 01', 'France 01'].includes(names[0]) && ['Finland 01', 'France 01'].includes(names[1]) && names[2] === 'Turkey 01', names.join(', '));
check('every node row has a trend line', (await p.$$('.nrow svg.spark:not(.empty)')).length >= 5);
await shot('m02-nodes.png');
await p.click('[data-pact=nfilter][data-v=problems]');
check('problem filter shows only affected nodes', (await p.$$('.nrow')).length === 3);
await p.click('[data-pact=nfilter][data-v=all]');

const t0 = Date.now();
await p.click('.nrow:has-text("Germany 01")');
await p.waitForSelector('#nChart svg.tlsvg');
await p.waitForFunction(() => /Recovered|Offline|Download|No incidents/.test(document.getElementById('nSum').textContent));
check('node page opens with chart', true, `${Date.now() - t0} ms`);
await p.waitForTimeout(900);
check('the first drawing of the chart is visible', await p.evaluate(() => { for (let e = document.querySelector('#nChart .ln'); e && e.id !== 'view'; e = e.parentElement) if (+getComputedStyle(e).opacity < 0.99) return false; return true; }));
const sum = await p.textContent('#nSum');
check('summary: recovered at 03:24 after 12 min observed offline', /Recovered at (\w+ \d+ · )?03:24 after 12 min observed offline/.test(sum), sum.trim());
const geo = await p.evaluate(() => { const c = document.getElementById('nChart').getBoundingClientRect(); const s = document.getElementById('nSum').getBoundingClientRect(); return { chartTop: c.top, chartBottom: c.bottom, vh: innerHeight, sumBottom: s.bottom }; });
check('main chart sits directly below the summary, in the first viewport', geo.chartTop < geo.vh && geo.chartTop - geo.sumBottom < 200, JSON.stringify(geo));
await shot('m03-node-24h.png');
const steps = await p.$$eval('.evlist .steps li', (l) => l.map((x) => x.querySelector('time').textContent + ' ' + x.querySelector('span').textContent));
const want = [/03:05 Download fell from a usual 8\d Mbps to 20 Mbps, down 7\d%/, /03:11 Last successful observation before the outage/, /03:12 First observed offline/, /03:24 First observed online again/, /03:29 Download returned to 78 Mbps/];
check('drop, disconnect and recovery are distinct steps', want.every((re) => steps.some((s) => re.test(s))), steps.slice(0, 6).join(' | '));
// Select the incident, then refresh: the selection must come back.
const inc = p.locator('.evlist > li').filter({ hasText: 'Offline for 12 min' }).first();
await inc.locator('summary').click();
await inc.locator('[data-pact=evfocus]').click();
await p.waitForFunction(() => /ev=/.test(location.hash));
check('selecting an incident puts it in the address', /ev=/.test(p.url()));
check('selected incident is highlighted on the chart', (await p.$$('#nChart .ev.sel')).length >= 1);
check('the crosshair moves to the incident', await p.isVisible('#nChart .tltip'));
await shot('m04-incident.png');
await p.reload();
await p.waitForSelector('.evlist li.sel details[open]');
check('selected incident restored after a refresh', true);
// Evidence and sampling precision
const ev = await p.textContent('.evlist li.sel');
check('evidence names the observation window and sampling', /between 03:11 and 03:12/.test(ev) && /every 1 min/.test(ev), '');
check('drop evidence shows the baseline comparison', /median of \d+ samples at this time of day/.test(ev));
// Keyboard inspection
await p.focus('#nChart');
await p.keyboard.press('End');
await p.keyboard.press('ArrowLeft');
const tip = await p.textContent('#nChart .tltip');
check('keyboard inspection shows date, time and time zone', tip.includes(offsetMin === 540 ? 'GMT+9' : 'GMT+3:30') && /\d\d:\d\d/.test(tip), tip.replace(/\s+/g, ' '));
// Touch inspection
await p.keyboard.press('Escape');
const box = await p.locator('#nChart svg').boundingBox();
await p.touchscreen.tap(box.x + box.width * 0.5, box.y + 60);
check('tap shows a tooltip pinned inside the viewport', await p.evaluate(() => { const t = document.querySelector('#nChart .tltip'); if (!t || t.hidden) return false; const r = t.getBoundingClientRect(); return r.left >= 0 && r.right <= innerWidth; }));
// Range control
for (const [k, label] of [['6h', '6H'], ['12h', '12H'], ['7d', '7D'], ['30d', '30D'], ['24h', '24H']]) {
  const t1 = Date.now();
  const resp = p.waitForResponse((r) => r.url().includes('/history?') && r.status() === 200);
  await p.click(`[data-pact=nrange][data-v="${k}"]`);
  const body = await (await resp).json();
  await p.waitForFunction((n) => document.querySelectorAll('#nChart .xt text').length > 0 && document.querySelector('[data-pact=nrange][aria-pressed=true]').dataset.v === n, k);
  const labels = await p.$$eval('#nChart .xt text', (t) => t.map((x) => x.textContent));
  const span = body.to - body.from;
  const expect = { '6h': 6, '12h': 12, '24h': 24, '7d': 168, '30d': 720 }[k] * 3600e3;
  check(`${label}: queries its own window, labels unique, points bounded`, Math.abs(span - expect) < 120e3 && new Set(labels).size === labels.length && body.buckets.length <= 400, `${body.buckets.length} points, ${Date.now() - t1} ms, ${labels.join(' ')}`);
  if (k === '30d') {
    check('30D keeps the 12-minute outage visible', (await p.$$('#nChart rect.s-down, #nChart rect.s-partial')).length >= 1);
    check('30D keeps the 25-minute panel outage visible as missing data', (await p.$$('#nChart rect.s-gap')).length >= 1);
    check('30D keeps raw transition times', body.events.some((e) => e.kind === 'offline' && e.last_ok_ms && e.observed_ms === 12 * 60e3));
    await shot('m05-node-30d.png');
  }
}
// Metric switch keeps the range
await p.click('[data-pact=nrange][data-v="7d"]');
await p.waitForFunction(() => /r=7d/.test(location.hash));
await p.click('[data-pact=nmetric][data-v=cpu]');
check('metric switch keeps the range', /r=7d/.test(p.url()) && /m=cpu/.test(p.url()));
await shot('m06-node-cpu-7d.png');
// History navigation
await p.click('[data-pact=nshift][data-v="-1"]');
await p.waitForSelector('[data-pact=nlive]');
check('previous window shows Back to live', true);
await p.click('[data-pact=nlive]');
await p.waitForFunction(() => !document.querySelector('[data-pact=nlive]'));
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
const outage = (await api(`/api/v1/panels/${pid}/nodes/${nid('Germany 01')}/history?from=${now - 3 * 864e5}&to=${now}`)).events.filter((e) => e.kind === 'panel_unreachable');
check('panel outage shows as panel unreachable, not node offline', outage.length === 1);
// Back returns to the nodes list
await p.goBack();
await p.waitForSelector('.nrow');
check('Back returns to the nodes list', /\/nodes$/.test(p.url()));
// Overview → the recent incident → that node and time range.
await p.goto(base + '/#home');
await p.waitForSelector('#attn a', { timeout: 15000 });
// Sources answer independently; read once every source has answered.
await p.waitForFunction(() => !document.querySelector('#view [aria-busy=true]'), null, { timeout: 15000 });
const lead0 = await p.locator('#attn').innerText();
check('history is collapsed behind "View all"', /View all \d+ incidents|View recent history/.test(await p.getAttribute('[data-ovtoggle]', 'aria-label')) && !/Germany 01 recovered/.test(lead0), lead0.slice(0, 160));
await p.click('[data-ovtoggle]');
await p.waitForTimeout(400);
const attn = await p.locator('#attn').innerText();
check('overview leads with an active problem, not a green summary', (await p.locator('#attn .attnlead.bad, #attn .attnlead.warn').count()) === 1 && (await p.locator('#attn .nok').count()) === 0 && /offline/.test(attn.split('\n').slice(0, 3).join(' ')), attn.slice(0, 120));
check('overview lists the recent Germany 01 incident', /Germany 01 recovered\s*at (\w{3} \d+ · )?03:24 after 12 min observed offline/.test(attn), attn);
await p.locator('#attn a', { hasText: 'Germany 01 recovered' }).click();
await p.waitForSelector('#nChart svg', { timeout: 15000 });
const h = await p.evaluate(() => location.hash);
check('the overview link opens that node with the incident selected', /\/node\/[^?]+\?.*ev=offline%3A\d+|\/node\/[^?]+\?.*ev=offline:\d+/.test(h) && (await p.locator('.evlist li.sel, .evlist .sel').count()) >= 1, h);
check('the linked window contains the incident', /end=\d+/.test(h) || !/r=/.test(h));
check('no page errors', errors.length === 0, errors.join(' | '));

await browser.close();
fake.close();
const failed = results.filter((r) => !r.ok);
console.log(`${results.length - failed.length}/${results.length} passed`);
process.exit(failed.length ? 1 : 0);
