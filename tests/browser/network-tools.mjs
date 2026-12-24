// The three network tools, gateway and link rows and early warnings in the
// real UI. The forms run against the real server; result shapes that need a
// real network are answered by the test (page.route) and named so.
// Usage: node tests/browser/network-tools.mjs <base-url> <evidence-dir>
import { createRequire } from 'node:module';
import fs from 'node:fs';
import path from 'node:path';
import { signIn } from './signin.mjs';
const require = createRequire(import.meta.url);
const { chromium } = require('playwright');

const [base, outDir] = process.argv.slice(2);
fs.mkdirSync(outDir, { recursive: true });
const results = [];
const check = (name, ok, detail = '') => { results.push({ name, ok: !!ok, detail }); console.log(`${ok ? 'PASS' : 'FAIL'} ${name}${!ok && detail ? ' — ' + detail : ''}`); };
const browser = await chromium.launch({ channel: 'chrome', headless: true });
const ctx = await browser.newContext({ viewport: { width: 1280, height: 900 }, ignoreHTTPSErrors: true, colorScheme: 'dark' });
const p = await ctx.newPage();
const errors = [];
p.on('pageerror', (e) => errors.push(String(e)));
await p.goto(base + '/login');
await signIn(p, base);
await p.waitForSelector('#side nav');
const headers = { 'X-CSRF-Token': (await (await p.request.get(base + '/api/v1/session')).json()).csrf, Origin: new URL(base).origin };
await p.request.post(base + '/api/v1/settings/internal-ranges', { data: { cidrs: ['127.0.0.0/8'], approve: true }, headers });
const shot = (n) => p.screenshot({ path: path.join(outDir, n + '.png') });
const close = async () => { await p.keyboard.press('Escape'); await p.waitForFunction(() => !document.getElementById('sheet').open); };
const sheet = () => p.locator('#sheet').innerText();

await p.goto(base + '/#network');
await p.waitForSelector('[data-ntool]');
const tools = await p.locator('[data-ntool]').evaluateAll((a) => a.map((b) => b.dataset.ntool));
check('exactly three tools, each opened on its own', tools.join() === 'mtu,route,routes', tools.join());
await shot('network-tools');

// Real server: input errors, a real run on loopback, following a route.
await p.click('[data-ntool=mtu]');
await p.click('#ntform [type=submit]');
check('an empty destination is explained', /Enter an IP address or a domain/.test(await sheet()));
await p.fill('#ntform [name=target]', 'https://example.com/x');
await p.click('#ntform [type=submit]');
await p.waitForFunction(() => /without a scheme/.test(document.getElementById('ntErr').textContent));
check('a URL is refused in words', true);
await p.fill('#ntform [name=target]', '127.0.0.1');
await p.click('#ntform [type=submit]');
await p.waitForSelector('#ntOut .ntres, #ntOut .notice', { timeout: 60000 });
let t = await sheet();
check('MTU discovery ends with a result or a reason', /From Mother server|No result/.test(t), t);
await shot('tool-mtu');
await close();
await p.click('[data-ntool=routes]');
await p.fill('#ntform [name=target]', '127.0.0.1');
await p.click('#ntform [type=submit]');
await p.waitForSelector('[data-ntwatch]', { timeout: 15000 });
await p.click('[data-ntwatch]');
await p.waitForSelector('[data-ntdel]');
await p.click('[data-ntdel]');
check('deleting route history asks first', /deletes the stored routes/.test(await sheet()) && (await (await p.request.get(base + '/api/v1/routes')).json()).routes.length === 1);
await p.click('[data-ntdel]');
await p.waitForFunction(() => /No route is followed yet/.test(document.getElementById('sheet').innerText), null, { timeout: 10000 });
check('a followed route can be removed', true);
await close();

// Shapes the test answers itself: a route with a silent hop, and history.
await p.route('**/api/v1/tools', (r) => r.request().method() === 'POST' ? r.fulfill({ status: 202, json: { id: 9 } }) : r.continue());
await p.route('**/api/v1/tools/9', (r) => r.fulfill({ json: { id: 9, subject: 'route example.com', state: 'done', report: { verdict: 'good', summary: 'The destination answers after 3 hops <b>x</b>.', measured: [['Destination', '203.0.113.9'], ['Loss at the destination', '0%']], estimated: [], head: ['Hop', 'Router', 'Loss', 'Best', 'Median', 'Worst'], rows: [['1', '192.0.2.1', '0%', '0.4 ms', '0.5 ms', '0.9 ms'], ['2', 'No answer', '', '', '', ''], ['3', '203.0.113.9', '0%', '11 ms', '12 ms', '14 ms']], notes: ['A silent router is not a fault while the destination answers.'], missing: ['The way back.'], path: [['192.0.2.1'], [], ['203.0.113.9']], reached: true } } }));
await p.click('[data-ntool=route]');
await p.fill('#ntform [name=target]', 'example.com');
await p.click('#ntform [type=submit]');
await p.waitForSelector('.nthops');
t = await sheet();
check('route steps are readable, text is never markup', /192\.0\.2\.1/.test(t) && /Median 0\.5 ms/.test(t) && t.includes('<b>x</b>'), t);
await p.click('#sheet .ntres summary');
check('limits of the measurement are stated', /silent router is not a fault/.test(await sheet()) && /Not measured: The way back/.test(await sheet()));
await shot('tool-route');
await close();
const now = Date.now(), route = (kind, h, ago, change) => ({ dest: '203.0.113.9', first_ms: now - ago, last_ms: now, seen: 12, reached: true, kind, change, hops: h });
await p.route('**/api/v1/routes', (r) => r.fulfill({ json: { routes: [{ id: 3, source: null, source_name: null, target: 'example.com', family: null, created_ms: now - 9e7, last_ms: now - 12e5, last_error: null, unconfirmed: false, routes: [route('changed', [['192.0.2.1'], ['198.51.100.7'], ['203.0.113.9']], 7.2e6, 'Hop 2 is now 198.51.100.7 instead of 198.51.100.3.'), route('first', [['192.0.2.1'], ['198.51.100.3'], ['203.0.113.9']], 9e7, null)] }] } }));
await p.click('[data-ntool=routes]');
await p.click('[data-ntwatch]');
t = await sheet();
check('route history shows what changed', /Route changed/.test(t) && /Hop 2 is now/.test(t) && /First route seen/.test(t) && /balance traffic/.test(t), t);
await shot('tool-route-changes');
await close();

// Early warnings of monitors, gateway and link.
await p.route('**/api/v1/targets?*', async (r) => { const q = await r.fetch(), j = await q.json(), mk = (id, name, warning, extra = {}) => ({ ...JSON.parse(JSON.stringify(j.targets[0] || base0)), target: { ...base0.target, id, name, ...extra }, warning, families: base0.families, source: { kind: 'mother' } }); await r.fulfill({ json: { range: '1d', targets: [mk(901, 'Steady', null), mk(902, 'Slower', 'degraded'), mk(903, 'Worsening', 'risk'), mk(904, 'Old type', null, { protocol: 'retired', retired: 'QUIC', enabled: false })] } }); });
const base0 = { target: { id: 1, name: 'x', group: 'custom', protocol: 'https', host: 'example.com', port: null, path: '/', expect: null, families: 'v4', interval_s: 60, timeout_ms: 5000, enabled: true, agent_id: null }, families: [{ family: 'v4', fresh: true, latest: { ts_ms: now, outcome: 'ok', latency_ms: 41, family: 'v4' }, coverage: { availability_pct: 99.9 } }], source: { kind: 'mother' }, warning: null };
await p.goto(base + '/#overview'); await p.goto(base + '/#network');
await p.waitForSelector('.mon[data-v="903"]');
const chip = (id) => p.locator(`.mon[data-v="${id}"] .mst`).innerText();
check('early warnings are told apart from failures', await chip(901) === 'Healthy' && await chip(902) === 'Degraded' && await chip(903) === 'Outage risk' && await p.locator('.msum [data-mstate=degraded] .stat').innerText() === '2');
check('a type no longer supported stays visible', await chip(904) === 'Not supported' && /QUIC/.test(await p.locator('.mon[data-v="904"]').innerText()));
await shot('network-warnings');
await p.goto(base + '/#network/903');
await p.waitForFunction(() => /No outage is confirmed/.test(document.getElementById('netMonitors').innerText));
check('a possible outage is not called one', true);
await shot('monitor-risk');

await p.goto(base + '/#server');
await p.waitForFunction(() => /Gateway/.test(document.getElementById('resMore')?.innerText || ''), null, { timeout: 15000 });
t = await p.locator('#resMore').innerText();
check('capacity is not invented', /Enter link speed|of [\d.]+ [MG]bps/.test(t), t);
await p.click('[data-ntlink]');
await p.fill('#ntlink [name=mbps]', '0');
await p.click('#ntlink [type=submit]');
check('an impossible speed is refused', /from 1 to 400000/.test(await sheet()));
await p.fill('#ntlink [name=mbps]', '500');
await p.click('#ntlink [type=submit]');
await p.waitForFunction(() => /500 Mbps/.test(document.getElementById('resMore').innerText), null, { timeout: 10000 });
check('a known speed is used', true);
await shot('server-network');
await p.click('[data-ntlink]');
await p.click('[data-ntlinkdel]');
await p.waitForFunction(() => !document.getElementById('sheet').open);
check('and can be removed', (await (await p.request.get(base + '/api/v1/network')).json()).sources[0].link.limit_from !== 'operator');

await p.setViewportSize({ width: 390, height: 844 });
for (const h of ['#network', '#server']) { await p.goto(base + '/' + h); await p.waitForTimeout(900); const w = await p.evaluate(() => { const d = document.documentElement, W = d.clientWidth; return d.scrollWidth <= W ? '' : [...document.querySelectorAll('#view *')].filter((e) => e.getBoundingClientRect().right > W + 1).slice(0, 6).map((e) => e.className + ' ' + Math.round(e.getBoundingClientRect().width)).join(' | '); }); check(`no sideways scrolling on a phone ${h}`, !w, w); }
await p.goto(base + '/#network'); await p.waitForSelector('[data-ntool=routes]'); await p.click('[data-ntool=routes]'); await p.waitForSelector('[data-ntwatch]'); await shot('tool-phone');
check('no page errors', errors.length === 0, errors.join(' | '));
await browser.close();
const failed = results.filter((r) => !r.ok);
console.log(`\n${results.length - failed.length}/${results.length} network tool checks passed`);
process.exit(failed.length ? 1 : 0);
