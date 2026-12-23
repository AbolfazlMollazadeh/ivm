// Charts against a real instance: every range is really asked for, at three
// widths and in both themes; and the limits for what a page may load, keep and
// ask for. Real engine, real measurements of this machine.
//   node tests/browser/charts.mjs BASE EVIDENCE [BENCH-LABEL]
import { createRequire } from 'node:module';
import { mkdirSync } from 'node:fs';
import { signIn } from './signin.mjs';
const { chromium } = createRequire(import.meta.url)('playwright');
const [base, out, label] = process.argv.slice(2);
mkdirSync(out, { recursive: true });
let bad = 0;
const check = (n, ok, d = '') => { console.log(`${ok ? 'PASS' : 'FAIL'} ${n}${d !== '' ? ' — ' + d : ''}`); if (!ok) bad++; };
const b = await chromium.launch({ channel: 'chrome' });
const first = await b.newContext({ ignoreHTTPSErrors: true, viewport: { width: 1280, height: 900 }, colorScheme: 'dark' });
const p = await first.newPage(), errors = [];
const watch = (x) => { x.on('pageerror', (e) => errors.push(String(e))); x.on('response', (r) => { if (r.status() >= 400 && /api\/v1\/(charts|tools|runs)/.test(r.url())) errors.push(r.status() + ' ' + r.url()); }); };
await p.goto(base + '/login'); await signIn(p, base); watch(p);
// Two monitors, so that there is something to draw.
await p.evaluate(async () => {
  const csrf = (await (await fetch('api/v1/session')).json()).csrf, port = +location.port;
  for (const [name, protocol, path] of [['This dashboard', 'tcp', null], ['This server', 'icmp', null]]) await fetch('api/v1/targets', { method: 'POST', headers: { 'Content-Type': 'application/json', 'X-CSRF-Token': csrf }, body: JSON.stringify({ name, group: 'custom', protocol, host: '127.0.0.1', port: protocol === 'tcp' ? port : null, path, expect: null, families: 'v4', interval_s: 10, timeout_ms: 2000, approved: true, agent_id: null }) });
});
await p.waitForTimeout(12000);
const mon = await p.evaluate(async () => (await (await fetch('api/v1/targets?range=1d')).json()).targets[0].target.id);
const session = await first.storageState();
const RANGES = ['1H', '6H', '7D', '30D', '24H'], PAGES = ['home', 'server', 'network/' + mon, 'panels', 'subs', 'agents', 'network/history/availability'];
await Promise.all([[360, 780], [1280, 900], [1440, 900]].flatMap(([w, h]) => ['dark', 'light'].map((t) => [w, h, t])).map(async ([w, h, t]) => {
  const c = await b.newContext({ ignoreHTTPSErrors: true, viewport: { width: w, height: h }, colorScheme: t, storageState: session }), q = await c.newPage(); watch(q);
  const seen = []; q.on('request', (r) => { const m = /charts\?.*range=(\w+)/.exec(r.url()); if (m) seen.push(m[1]); });
  const problems = [];
  await q.goto(base + '/#home'); await q.waitForSelector('#page .plot');
  for (const r of RANGES) {
    await q.locator(`[data-range="${r}"]:visible`).first().click(); await q.waitForTimeout(500);
    if (await q.locator('[data-range][aria-pressed=true]').first().innerText() !== r) problems.push(r + ' is not marked');
  }
  if (!['1h', '6h', '7d', '30d'].every((r) => seen.includes(r))) problems.push('asked only for ' + [...new Set(seen)]);
  for (const page of PAGES) {
    await q.evaluate((x) => { location.hash = '#' + x; }, page); await q.waitForTimeout(700);
    const s = await q.evaluate(() => ({ over: document.documentElement.scrollWidth - innerWidth, n: document.querySelectorAll('*').length, wide: [...document.querySelectorAll('#page .plot svg')].filter((x) => x.viewBox.baseVal.width > 300).length, txt: document.querySelector('#page').innerText }));
    if (s.over > 0) problems.push(page + ' scrolls sideways by ' + s.over); if (s.n > 450) problems.push(page + ' has ' + s.n + ' elements'); if (s.wide) problems.push(page + ' draws too many values');
    if (/undefined|NaN|\[object/.test(s.txt)) problems.push(page + ' shows a raw value');
  }
  check(`${w} px, ${t}: five ranges and all pages`, !problems.length, problems.join('; '));
  if (w !== 1440) { await q.evaluate(() => { location.hash = '#home'; }); await q.waitForTimeout(500); await q.screenshot({ path: `${out}/charts-${w}-${t}.png`, fullPage: true }); }
  await c.close();
}));

// A status that arrives while the scripts of a page are still loading must not
// draw the page.
{
  const c = await b.newContext({ ignoreHTTPSErrors: true, storageState: session }), q = await c.newPage(); watch(q);
  await q.route('**/diagnose.js', async (r) => { await new Promise((x) => setTimeout(x, 1500)); await r.continue(); });
  await q.goto(base + '/#home'); await q.waitForSelector('#page .plot');
  for (const h of ['alerts', 'network/' + mon]) { await q.evaluate((x) => { location.hash = '#' + x; }, h); for (let i = 0; i < 5; i++) { await q.waitForTimeout(100); await q.evaluate(() => IVMApp.run(true)); } }
  await q.waitForSelector('#monState'); check('a page waits for all its scripts', errors.length === 0, errors.join('; ')); await c.close();
}

// What a page costs. Compressed or not, this counts what the browser received. The page of
// the sign-in is not used: this one has only ever shown the dashboard.
const own = await b.newContext({ ignoreHTTPSErrors: true, viewport: { width: 1280, height: 900 }, colorScheme: 'dark', storageState: session }), v = await own.newPage(); watch(v);
const c = await own.newCDPSession(v); await c.send('Network.enable'); await c.send('Performance.enable');
let n = 0, bytes = 0; c.on('Network.loadingFinished', (e) => { n++; bytes += e.encodedDataLength; });
const m = async () => Object.fromEntries((await c.send('Performance.getMetrics')).metrics.map((x) => [x.name, x.value]));
await c.send('Network.setCacheDisabled', { cacheDisabled: true });
// Playwright's own selector code would count as memory of the page (1.2 MB).
const drawnAt = () => v.evaluate(async () => { while (!document.querySelector('#page .plot')) await new Promise((x) => setTimeout(x, 5)); return Math.round(performance.now()); });
const drawn = []; let load = [0, 0];
for (let i = 0; i < 5; i++) { const a = [n, bytes]; await v.goto('about:blank'); await v.goto(base + '/#home'); drawn.push(await drawnAt()); await v.waitForTimeout(1500); load = [n - a[0], (bytes - a[1]) / 1000]; }
check('first opening of the Overview: at most 20 requests and 275 KB', load[0] <= 20 && load[1] <= 275, `${load[0]} requests, ${load[1].toFixed(0)} KB, drawn after ${drawn.sort((x, y) => x - y).join(', ')} ms`);
await c.send('Network.setCacheDisabled', { cacheDisabled: false });
await v.waitForTimeout(2000); const a = await m(), r0 = [n, bytes]; await v.waitForTimeout(60000); const z = await m(), rate = [n - r0[0], (bytes - r0[1]) / 1000];
await c.send('HeapProfiler.collectGarbage'); const g = await m(), dom = await v.evaluate(() => document.querySelectorAll('*').length), cpu = (z.TaskDuration - a.TaskDuration) / 60 * 100;
check('an open Overview: at most 7 requests and 16 KB in a minute', rate[0] <= 7 && rate[1] <= 16, `${rate[0]} requests, ${rate[1].toFixed(1)} KB`);
check('and at most 0.3% of a processor core, 2 MB and 450 elements', cpu <= 0.3 && g.JSHeapUsedSize <= 2e6 && dom <= 450, `${cpu.toFixed(2)}%, ${(g.JSHeapUsedSize / 1e6).toFixed(2)} MB, ${dom} elements`);
const tasks = await v.evaluate(async () => { const t = []; for (let i = 0; i < 20; i++) { const s = performance.now(); await IVMApp.run(true); t.push(performance.now() - s); await new Promise((x) => setTimeout(x, 50)); } return t.sort((x, y) => x - y); });
check('a refresh is done within 300 ms (p95)', tasks[18] < 300, `${tasks[9].toFixed(0)} ms median, ${tasks[18].toFixed(0)} ms p95`);
await v.evaluate(() => { Object.defineProperty(document, 'hidden', { configurable: true, get: () => true }); document.dispatchEvent(new Event('visibilitychange')); }); await v.waitForTimeout(500);
const h0 = [n, (await m()).TaskDuration]; await v.waitForTimeout(25000);
check('a hidden page asks for nothing and does nothing', n === h0[0] && (await m()).TaskDuration - h0[1] < 0.02, `${n - h0[0]} requests, ${(((await m()).TaskDuration - h0[1]) * 1000).toFixed(1)} ms of work`);
if (label) console.log(['BENCH', label, load[0], load[1].toFixed(0), rate[0], rate[1].toFixed(1), cpu.toFixed(2), (g.JSHeapUsedSize / 1e6).toFixed(2), dom, drawn[2], drawn[4], tasks[9].toFixed(0), tasks[18].toFixed(0)].join('\t'));
check('no script error and no refused chart', !errors.length, errors.slice(0, 5).join('; '));
await b.close(); process.exit(bad ? 1 : 0);
