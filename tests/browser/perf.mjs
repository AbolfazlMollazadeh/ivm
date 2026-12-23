// Performance check with hundreds of configuration cards (synthetic data
// served through Playwright routing; nothing is probed). Measures first
// render, an incremental refresh, scroll frame times, heap growth over
// repeated refreshes and long tasks.
// Usage: node tests/browser/perf.mjs <base-url> <evidence-dir> [cards]
import { createRequire } from 'node:module';
import fs from 'node:fs';
import { signIn } from './signin.mjs';
const require = createRequire(import.meta.url);
const { chromium } = require('playwright');
const [base, outDir, nArg] = process.argv.slice(2);
const N = +(nArg || 300);
fs.mkdirSync(outDir, { recursive: true });
const results = [];
const check = (name, ok, detail = '') => { results.push({ name, ok: !!ok, detail }); console.log(`${ok ? 'PASS' : 'FAIL'} ${name}${detail ? ' — ' + detail : ''}`); };
const browser = await chromium.launch({ channel: 'chrome', headless: true });
const ctx = await browser.newContext({ ignoreHTTPSErrors: true, viewport: { width: 390, height: 844 } });
const p = await ctx.newPage();
const errors = [];
p.on('pageerror', (e) => errors.push(String(e)));
await p.goto(base + '/login');
await signIn(p, base);

const now = Date.now();
let tick = 0;
const NAMES = ['Germany', 'Netherlands', 'Finland', 'France', 'Sweden', 'Turkey', 'Poland', 'Austria'];
function feed() {
  tick++;
  const configs = [];
  for (let i = 0; i < N; i++) {
    const bad = i % 17 === 0, slow = i % 11 === 0;
    const spark = Array.from({ length: 24 }, (_, h) => (bad && h > 20 ? null : 60 + ((i * 7 + h * 13 + tick) % 40)));
    const strip = spark.map((v, h) => (v == null ? 'down' : slow && h > 18 ? 'degraded' : 'up'));
    configs.push({ config: { id: 'p' + i, name: `${NAMES[i % 8]} ${String(i).padStart(3, '0')}`, label: 'x', family: 'vless', country: null, removed_ms: null },
      health: { last_outcome: bad ? 'transport_failed' : 'verified', last_attempt_ms: now, last_success_ms: now - (bad ? 7200e3 : 0), latency_ms: bad ? null : 60 + ((i + tick) % 40), attempts: 30 },
      card: { spark, strip, avg_ms_24h: 75, uptime_24h: bad ? 91.7 : 100, known_24h: 24 } });
  }
  return { subscriptions: [{ subscription: { id: 1, name: 'Synthetic', enabled: true, test_interval_s: 300, interval_s: 3600 }, configs, fetches: [] }], families: [{ id: 'vless', label: 'VLESS' }], availability_30d: 99.5, engine: { installed: true }, destination: null, destination_mode: 'auto', destination_presets: [] };
}
await p.route('**/api/v1/subscriptions', (r) => r.fulfill({ status: 200, contentType: 'application/json', body: JSON.stringify(feed()) }));
const cdp = await ctx.newCDPSession(p);
await cdp.send('Performance.enable');
await p.evaluate(() => { window.__long = 0; new PerformanceObserver((l) => { for (const e of l.getEntries()) window.__long = Math.max(window.__long, e.duration); }).observe({ type: 'longtask', buffered: true }); });

const t0 = Date.now();
await p.evaluate(() => { location.hash = '#subs'; document.querySelector('[data-act=subs]').click(); });
await p.waitForFunction((n) => document.querySelectorAll('.ccard2').length === n, N, { timeout: 20000 });
const first = Date.now() - t0;
check(`first render of ${N} cards`, first < 3000, `${first} ms incl. request`);

// Incremental refresh: only changed cards are replaced; an untouched node survives.
await p.evaluate(() => { window.__mark = document.querySelector('.cgrid'); });
const heap0 = (await cdp.send('Runtime.getHeapUsage')).usedSize;
await p.waitForTimeout(21000); // one scheduled refresh cycle (20 s)
const same = await p.evaluate(() => window.__mark === document.querySelector('.cgrid'));
check('scheduled refresh updates cards in place (grid node kept)', same);
await p.evaluate(() => window.gc && window.gc());
const heap1 = (await cdp.send('Runtime.getHeapUsage')).usedSize;
const growth = (heap1 - heap0) / 1048576;
check('heap growth over refreshes stays small', growth < 15, `${(heap0 / 1048576).toFixed(1)} → ${(heap1 / 1048576).toFixed(1)} MB`);

// Scroll smoothness: frame intervals during a programmatic scroll.
const frames = await p.evaluate(async () => {
  const ds = []; let last = performance.now(), y = 0; const max = document.documentElement.scrollHeight;
  await new Promise((res) => { function f(t) { ds.push(t - last); last = t; y += 120; scrollTo(0, y); if (y < max && ds.length < 240) requestAnimationFrame(f); else res(); } requestAnimationFrame(f); });
  ds.sort((a, b) => a - b); return { p50: ds[ds.length >> 1], p95: ds[Math.floor(ds.length * 0.95)], n: ds.length };
});
check('scroll frames (p95) under 50 ms with all cards', frames.p95 < 50, JSON.stringify(frames));
const m = Object.fromEntries((await cdp.send('Performance.getMetrics')).metrics.map((x) => [x.name, x.value]));
const longest = await p.evaluate(() => window.__long);
check('no long task over 400 ms', longest < 400, `${Math.round(longest)} ms; nodes ${m.Nodes}; layout ${m.LayoutDuration?.toFixed(2)} s; script ${m.ScriptDuration?.toFixed(2)} s`);
// Hidden tab: no animation frames are scheduled.
const hiddenFrames = await p.evaluate(async () => {
  Object.defineProperty(document, 'hidden', { configurable: true, get: () => true });
  document.dispatchEvent(new Event('visibilitychange'));
  // A number change (0.5 s) that began while visible may finish first.
  await new Promise((r) => setTimeout(r, 700));
  let n = 0; const orig = window.requestAnimationFrame; window.requestAnimationFrame = (f) => { n++; return orig(f); };
  await new Promise((r) => setTimeout(r, 1500)); window.requestAnimationFrame = orig; return n;
});
check('hidden tab schedules no animation frames', hiddenFrames === 0, `${hiddenFrames}`);
check('no page errors', errors.length === 0, errors.join(' | '));
await browser.close();
fs.writeFileSync(`${outDir}/perf-results.json`, JSON.stringify({ cards: N, first_ms: first, heap_mb: [heap0 / 1048576, heap1 / 1048576], frames, longest_task_ms: longest, metrics: m, results }, null, 2));
const failed = results.filter((r) => !r.ok);
console.log(`${results.length - failed.length}/${results.length} passed`);
process.exit(failed.length ? 1 : 0);
