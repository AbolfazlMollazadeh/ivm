// Opens the preview from disk without a network and uses every page and the
// new functions. Usage: node tests/preview/test.mjs PREVIEW.html|SITE-DIR|https://URL/ [SCREENSHOT-DIR]
// A SITE-DIR is served under /ivm/ the way GitHub Pages does it.
import { createRequire } from 'node:module'; import fs from 'node:fs'; import path from 'node:path'; import http from 'node:http';
const { chromium } = createRequire(import.meta.url)('playwright');
const [file, shots] = process.argv.slice(2), web = /^https?:/.test(file), site = web || fs.statSync(file).isDirectory(); let url = web ? file : 'file://' + path.resolve(file); if (shots) fs.mkdirSync(shots, { recursive: true });
const MIME = { html: 'text/html; charset=utf-8', js: 'text/javascript; charset=utf-8', css: 'text/css; charset=utf-8', svg: 'image/svg+xml', woff: 'font/woff', woff2: 'font/woff2' };
if (site && !web) { const srv = http.createServer((q, a) => { let f = decodeURIComponent(q.url.split('?')[0]); f = f.startsWith('/ivm/') ? path.join(file, f.slice(5) || 'index.html') : ''; if (f && !fs.existsSync(f) && fs.existsSync(f + '.html')) f += '.html';
  if (!f || !fs.existsSync(f)) { a.writeHead(404).end(); return } a.writeHead(200, { 'Content-Type': MIME[path.extname(f).slice(1)] || 'application/octet-stream' }).end(fs.readFileSync(f)) }); await new Promise((d) => srv.listen(0, '127.0.0.1', d)); srv.unref(); url = `http://127.0.0.1:${srv.address().port}/ivm/` }
const own = (u) => /^(file|data|blob|about):/.test(u) || (site && u.startsWith(url) && !u.includes('/api/'));
let bad = 0, n = 0; const check = (t, ok, d = '') => { n++; if (!ok) bad++; console.log((ok ? 'PASS ' : 'FAIL ') + t + (ok ? '' : ' — ' + String(d).slice(0, 1200))) };
const b = await chromium.launch(process.env.IVM_CHROME ? { executablePath: process.env.IVM_CHROME } : { channel: 'chrome' });
const PAGES = ['overview', 'server', 'server/cpu', 'agents', 'agents/3', 'agents/1', 'network', 'network/4', 'network/9', 'network/23', 'panels', 'panels/connect', 'panels/panel/1', 'panels/panel/1/nodes', 'panels/panel/1/traffic', 'panels/panel/1/users', 'panels/panel/1/history', 'panels/panel/1/settings', 'panels/panel/1/node/4', 'panels/panel/3', 'panels/panel/4', 'panels/panel/4/nodes', 'panels/panel/4/traffic', 'panels/panel/4/users', 'panels/panel/4/history', 'panels/panel/4/node/if%3Aether1', 'subs', 'subs/feed/1', 'subs/config/a1c0de0000000003', 'alerts', 'bot', 'settings'];
async function open(w, h, scheme = 'dark') {
  const c = await b.newContext({ viewport: { width: w, height: h }, colorScheme: scheme, offline: !site, isMobile: w < 600, hasTouch: w < 600, deviceScaleFactor: shots ? 2 : 1 }), p = await c.newPage(); p.errs = [];
  p.on('pageerror', (e) => p.errs.push(e.message)); p.on('console', (m) => { if (m.type() === 'error') p.errs.push(m.text()) }); p.on('request', (r) => { if (!own(r.url())) p.errs.push('request ' + r.url()) });
  await p.goto(url); await p.waitForSelector('#side nav', { state: 'attached' }); await p.waitForTimeout(900); if (site) { p.on('response', (r) => { if (r.status() >= 400) p.errs.push(r.status() + ' ' + r.url()) }) } return p;
}
const controls = async (p) => { if (site && await p.locator('#pvbox').isHidden()) await p.click('[data-pv=open]') };
const go = async (p, h) => { await p.evaluate((x) => { location.hash = x }, '#' + h); await p.waitForTimeout(850) };
const text = (p, s = '#view') => p.locator(s).innerText();
const clean = async (p, name) => { const u = await p.evaluate(() => IVMPreview.unknown.join('; ')); check(`${name}: no error, no request, no missing answer`, !p.errs.length && !u, p.errs.join('; ') + u); await p.context().close() };
async function tour(w, h, scheme, pages, part) {
  const p = await open(w, h, scheme), name = `${w}-${scheme}`;
  for (const x of pages) { await go(p, x); const t = await text(p).catch(() => ''), wide = await p.evaluate(() => document.documentElement.scrollWidth - innerWidth);
    check(`${name} ${x}`, t.length > 60 && !/undefined|\bNaN\b|could not be loaded|no longer exists|Loading…/.test(t) && wide <= 0 && !(await p.locator('#view .skel').count()), `${wide} ${t}`);
    if (shots) await p.screenshot({ path: `${shots}/${x.replace(/\W+/g, '-')}-${name}.png` }) }
  await clean(p, name + ' part ' + part);
}
async function use() {
  const p = await open(1360, 900), sel = async (v) => { await controls(p); await p.selectOption('#pv select', v) };
  await controls(p); check('labelled as a preview with synthetic data', /Synthetic preview – not live measurements|Sample data, nothing is measured/.test(await text(p, '#pv')));
  await sel('healthy'); await p.waitForTimeout(3500); await go(p, 'network'); check('everything works: no failing monitor', await text(p, '.msum [data-mstate=failing] .stat') === '0');
  await sel('mixed'); await go(p, 'agents'); await go(p, 'network');
  check('early warnings and failures are told apart', /Outage risk/.test(await text(p)) && /Degraded/.test(await text(p)) && /Failing/.test(await text(p)));
  check('the nine standard destinations', await p.locator('.mon[data-v]').evaluateAll((l) => l.filter((e) => /google\.com|cloudflare\.com|github\.com|@|via (8\.8\.|1\.[10]\.|9\.9\.|208\.)/.test(e.innerText)).length) === 9, await text(p));
  await p.fill('#netQ', 'mail'); await p.waitForTimeout(200); check('search', await p.locator('.mon[data-v]').count() === 1); await p.fill('#netQ', '');
  await p.click('[data-mact=add] >> nth=0'); await p.fill('#nform [name=host]', '192.0.2.99'); await p.fill('#nform [name=port]', '443'); await p.click('#nform [type=submit]'); await p.waitForSelector('[data-mopen]', { timeout: 15000 }); await p.click('#sheet [data-act=close] >> nth=0'); check('a monitor can be added', /192\.0\.2\.99/.test(await text(p)));
  for (const [k, want] of [['mtu', /1420 bytes/], ['route', /after 5 hops/]]) { await p.click(`[data-ntool=${k}]`); await p.fill('#ntform [name=target]', 'www.example.com'); await p.click('#ntform [type=submit]'); await p.waitForSelector('.ntres', { timeout: 12000 }); check('tool ' + k, want.test(await text(p, '#sheet'))); if (shots) await p.screenshot({ path: `${shots}/tool-${k}.png` }); await p.click('#sheet [data-act=close] >> nth=0') }
  await p.click('[data-ntool=routes]'); await p.click('[data-ntwatch]'); check('route changes', /Route changed/.test(await text(p, '#sheet')) && /instead of/.test(await text(p, '#sheet'))); await p.click('#sheet [data-act=close] >> nth=0');
  await go(p, 'server'); await p.waitForFunction(() => /Gateway/.test(document.getElementById('resMore').innerText), null, { timeout: 9000 }); check('gateway and link use', /Answers/.test(await text(p, '#resMore')) && /200 Mbps/.test(await text(p, '#resMore')));
  for (const r of ['24H', '7D', '30D']) { await p.click(`#view [data-act] >> text="${r}"`); await p.waitForTimeout(700); check('traffic ' + r, await p.locator('#view svg path').count() > 3) }
  await go(p, 'panels/panel/4'); check('router: values, and what is missing is not zero', /RB5009/.test(await text(p)) && /Hotspot users\s*Not available/.test(await text(p)));
  await go(p, 'panels/connect'); await p.selectOption('#pform [name=kind]', 'mikrotik'); await p.click('[data-pact=mtsetup]'); check('router instructions', /policy=read,api/.test(await text(p, '#sheet'))); await p.click('#sheet [data-act=close] >> nth=0');
  await p.fill('#pform [name=name]', 'Branch router'); await p.fill('#pform [name=url]', '198.51.100.1'); await p.fill('#pform [name=username]', 'reader'); await p.fill('#pform [name=password]', 'x'); await p.click('#pform [type=submit]'); await p.waitForSelector('.fxlink[data-state=ok]', { timeout: 12000 }); check('a router can be connected', true);
  await go(p, 'alerts'); await p.waitForSelector('.incrow'); const c = await p.locator('.incrow').count(); await p.locator('.incrow', { hasText: 'Mail server' }).locator('[data-aact=ack]').click(); const acked = await p.waitForFunction(() => /acknowledged/.test(document.getElementById('view').innerText), null, { timeout: 9000 }).then(() => true, () => false); check('an alert can be acknowledged', c > 3 && acked, `${c} rows ${await text(p)}`);
  await go(p, 'settings'); await p.click('[data-act=themepref][data-v=light]'); await p.waitForTimeout(500); check('light theme', await p.evaluate(() => document.documentElement.dataset.mode) === 'light');
  await clean(p, 'use');
}
async function other() {
  const p = await open(1360, 900); await controls(p); await p.selectOption('#pv select', 'empty'); await p.waitForTimeout(3000); for (const x of ['overview', 'agents', 'network', 'panels', 'subs', 'alerts', 'bot']) { await go(p, x); const t = await text(p); check('new installation: ' + x, t.length > 40 && !/undefined|NaN/.test(t), t); if (shots) await p.screenshot({ path: `${shots}/empty-${x}.png` }) }
  await controls(p); await p.selectOption('#pv select', 'lost'); await go(p, 'overview'); await p.waitForFunction(() => /Offline|Reconnecting/.test(document.querySelector('#bar').innerText), null, { timeout: 15000 }); check('a lost server is not shown as live', true);
  await controls(p); await p.click('[data-pv=reset]'); await p.waitForFunction(() => /Live/.test(document.querySelector('#bar').innerText), null, { timeout: 40000 }); check('start over', true);
  if (!site) { await p.click('[data-pv=phone]'); await p.frameLocator('#pvphone iframe').locator('#view .card').first().waitFor(); check('phone size', true); if (shots) await p.screenshot({ path: `${shots}/phone.png` }); await p.click('#pvphone button') }
  await p.click('#side [data-act=logout]'); await p.waitForSelector('#pin-input', { timeout: 9000 }); if (shots) await p.screenshot({ path: `${shots}/login.png` }); await p.fill('#pin-input', '12345678'); await p.waitForSelector('#side nav', { timeout: 15000 }); check('sign out and in', true);
  await clean(p, 'other situations');
}
const half = Math.ceil(PAGES.length / 2), jobs = [use(), other()]; for (const [w, h, s] of [[1360, 900, 'dark'], [390, 844, 'light'], [1360, 900, 'light'], [390, 844, 'dark']]) jobs.push(tour(w, h, s, PAGES.slice(0, half), 1), tour(w, h, s, PAGES.slice(half), 2));
for (const r of await Promise.allSettled(jobs)) if (r.status === 'rejected') check('finished', false, r.reason.stack);
await b.close(); console.log(`${n - bad}/${n} preview checks passed`); process.exit(bad ? 1 : 0);
