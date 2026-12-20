// Overview regression suite: false-healthy states, incident collapse,
// server strip, sponsor banner. API answers are replaced per case with
// Playwright routing (synthetic data only), so each rule is tested on the
// real page code without depending on live probes.
// Usage: node tests/browser/overview.mjs <base-url> <evidence-dir>
import { createRequire } from 'node:module';
import fs from 'node:fs';
const require = createRequire(import.meta.url);
const { chromium } = require('playwright');

const [base, outDir] = process.argv.slice(2);
fs.mkdirSync(outDir, { recursive: true });
const results = [];
const check = (name, ok, detail = '') => { results.push({ name, ok: !!ok, detail }); console.log(`${ok ? 'PASS' : 'FAIL'} ${name}${detail ? ' — ' + detail : ''}`); };
const browser = await chromium.launch({ channel: 'chrome', headless: true });
const ctx = await browser.newContext({ ignoreHTTPSErrors: true, viewport: { width: 390, height: 844 }, colorScheme: 'dark' });
const p = await ctx.newPage();
const errors = [];
p.on('pageerror', (e) => errors.push(String(e)));
await p.goto(base + '/login');
await p.focus('#pin-input');
await p.keyboard.type('01258947', { delay: 15 });
await p.waitForURL(base + '/', { timeout: 10000 });

const now = Date.now();
const sub = (outcome, extra = {}) => ({ subscriptions: [{ subscription: { id: 1, enabled: true, test_interval_s: 300 }, configs: [{ config: { id: 'c1', name: 'Synthetic 01', removed_ms: null }, health: { last_outcome: outcome, last_attempt_ms: now - 60e3, last_success_ms: outcome === 'verified' ? now - 60e3 : null, ...extra } }] }], availability_30d: null });
const json = (body, status = 200) => ({ status, contentType: 'application/json', body: JSON.stringify(body) });
const NOPANELS = { panels: [] };
const NOINC = { incidents: [] };
let cfg = {};
await p.route('**/api/v1/panels', (r) => { const v = cfg.panels; if (v === 'timeout') return; if (typeof v === 'number') return r.fulfill(json({ error: 'x' }, v)); if (v === 'invalid') return r.fulfill({ status: 200, contentType: 'application/json', body: '{not json' }); return r.fulfill(json(v ?? NOPANELS)); });
await p.route('**/api/v1/subscriptions', (r) => r.fulfill(json(cfg.subs ?? { subscriptions: [] })));
await p.route('**/api/v1/incidents', (r) => { const v = cfg.inc; if (typeof v === 'number') return r.fulfill(json({ error: 'x' }, v)); return r.fulfill(json(v ?? NOINC)); });
await p.route('**/api/v1/panels/7/nodes', (r) => r.fulfill(json(cfg.nodes)));
async function scenario(c, wait = 1500) {
  cfg = c;
  await p.evaluate(() => { location.hash = '#settings'; });
  await p.waitForTimeout(150);
  await p.evaluate(() => { location.hash = ''; document.querySelector('[data-act=home]').click(); });
  await p.waitForSelector('#attn .attnlead', { timeout: 12000 });
  await p.waitForTimeout(wait);
  return p.evaluate(() => ({ lead: document.querySelector('#attn').innerText, svc: document.querySelector('#ovServices')?.innerText || '' }));
}
const HEALTHY = /All monitored services working|Everything monitored is working/;

// Bug 1: waiting / inconclusive / unsupported / unknown / stale are never healthy.
for (const o of ['waiting', 'inconclusive', 'unsupported', 'unknown']) {
  const r = await scenario({ subs: sub(o) });
  check(`config "${o}" is not reported as healthy`, !HEALTHY.test(r.lead) && /not confirmed/.test(r.lead) && /0\s*(of|\/)\s*1/.test(r.svc), r.lead.replace(/\n/g, ' | '));
}
{
  const r = await scenario({ subs: sub('verified', { last_attempt_ms: now - 3 * 3600e3 }) });
  check('stale verified result is not reported as healthy', !HEALTHY.test(r.lead) && /not confirmed/.test(r.lead), r.lead.replace(/\n/g, ' | '));
}
{
  const r = await scenario({ subs: sub('verified') });
  check('a fresh verified result is healthy', HEALTHY.test(r.lead) && /1 of 1 configurations working/.test(r.lead), r.lead.replace(/\n/g, ' | '));
}
// Bug 2: an open incident wins over healthy-looking live data, without duplicates.
{
  const inc = { incidents: [{ code: 'INC-9', incident: { id: 9, rule: 'host_disk', resource: 'host /', severity: 'warning', state: 'open', opened_ms: now - 600e3 } }] };
  const r = await scenario({ subs: sub('verified'), inc });
  check('open incident is reported even when live data is healthy', !HEALTHY.test(r.lead) && /Disk almost full/.test(r.lead), r.lead.replace(/\n/g, ' | '));
  check('services show the open alert count', /Open alerts\D*1\b/.test(r.svc), r.svc.replace(/\n/g, ' | '));
}
{
  const inc = { incidents: [{ code: 'INC-3', incident: { id: 3, rule: 'config_failure', resource: 'config c1', severity: 'warning', state: 'open', opened_ms: now - 600e3 } }] };
  const r = await scenario({ subs: sub('transport_failed'), inc });
  const n = (r.lead.match(/fail/gi) || []).length;
  check('incident already shown by its configuration is not repeated', /Synthetic 01 failing/.test(r.lead) && !/Configuration failing/.test(r.lead) && !/View all/.test(r.lead), `${n} · ` + r.lead.replace(/\n/g, ' | '));
}
// Bug 3: API failures are never "No panel connected" or healthy.
for (const [name, v] of [['HTTP 500', 500], ['invalid JSON', 'invalid'], ['timeout', 'timeout']]) {
  const r = await scenario({ panels: v, subs: sub('verified') }, v === 'timeout' ? 9500 : 1500);
  check(`panels API ${name} → unavailable, not "No panel connected"`, !/No panel connected/.test(r.svc) && /Panel data unavailable/.test(r.svc) && !HEALTHY.test(r.lead) && /VPN panels unavailable/.test(r.lead), r.lead.replace(/\n/g, ' | ') + ' || ' + r.svc.replace(/\n/g, ' | '));
}
{
  const r = await scenario({ inc: 503, subs: sub('verified') });
  check('alerts API failure → "Alerts unavailable", never healthy', /Alerts unavailable/.test(r.lead) && !HEALTHY.test(r.lead) && /Alert data unavailable/.test(r.svc), r.lead.replace(/\n/g, ' | '));
}
{
  const r = await scenario({});
  check('empty dataset says nothing is monitored (not healthy)', /Nothing monitored yet/.test(r.lead) && /No panel connected/.test(r.svc), r.lead.replace(/\n/g, ' | '));
}
// Panel unreachable while nodes list answers: node states unknown, not online.
{
  const panels = { panels: [{ panel: { id: 7, name: 'Synthetic panel', enabled: true }, state: 'ok' }] };
  const nodes = { panel_ok: true, nodes: [
    { id: 'a', name: 'Germany 01', state: 'online', last_online_ms: now, latest_event: null },
    { id: 'b', name: 'France 01', state: 'offline', last_online_ms: now - 900e3, latest_event: { kind: 'offline', start_ms: now - 900e3, end_ms: null, last_ok_ms: now - 960e3 } },
    { id: 'c', name: 'Turkey 01', state: 'online', last_online_ms: now, latest_event: { kind: 'traffic_drop', start_ms: now - 600e3, end_ms: null, value_bps: 1e6, baseline: { bps: 5e6 }, change_pct: -80 } },
    { id: 'd', name: 'Finland 01', state: 'online', last_online_ms: now, latest_event: { kind: 'offline', start_ms: now - 7200e3, end_ms: now - 6000e3, observed_ms: 720e3 } },
  ] };
  const r = await scenario({ panels, nodes, subs: sub('verified') });
  check("lead is the most important incident; the rest collapsed", /2 alerts/.test(r.lead) && /France 01 offline/.test(r.lead) && (await p.getAttribute('[data-ovtoggle]', 'aria-label')) === 'View all 2 incidents' && !(await p.isVisible('#attnAll')), r.lead.replace(/\n/g, ' | '));
  check('services: "3 of 4"-style counts, never a green panel badge over an outage', /3\s*(of|\/)\s*4/.test(r.svc), r.svc.replace(/\n/g, ' | '));
  await p.click('[data-ovtoggle]');
  await p.waitForTimeout(400);
  const list = await p.innerText('#attnAll');
  check('expanding shows the other incident and the recovered history', await p.isVisible('#attnAll') && /Turkey 01 download -80%/.test(list) && /Finland 01 recovered/.test(list), list.replace(/\n/g, ' | '));
  await p.screenshot({ path: `${outDir}/overview-incidents-expanded-390.png` });
  await p.click('[data-ovtoggle]');
  await p.waitForTimeout(400);
  check('collapsing hides the list again', !(await p.isVisible('#attnAll')));
}
// P0: four panels, one node endpoint hangs. Unrelated cards and the other
// panels' nodes must appear at once, without waiting for the slow one.
{
  const four = { panels: [21, 22, 23, 24].map((id) => ({ panel: { id, name: 'Synthetic ' + id, enabled: true }, state: 'ok' })) };
  const nodeOf = (id) => ({ panel_ok: true, nodes: [{ id: 'n' + id, name: 'Node ' + id, state: 'online', down_bps: 1e6, trend: [] }] });
  await p.route(/\/api\/v1\/panels\/2[1-4]\/nodes$/, (r) => { const id = Number(r.request().url().match(/panels\/(\d+)/)[1]); if (id === 22) return; return r.fulfill(json(nodeOf(id))); });
  cfg = { panels: four, subs: sub('verified') };
  await p.evaluate(() => { location.hash = '#settings'; });
  await p.waitForTimeout(150);
  const t0 = Date.now();
  await p.evaluate(() => { location.hash = ''; document.querySelector('[data-act=home]').click(); });
  await p.waitForFunction(() => /Node 21/.test(document.querySelector('#ovNodes')?.innerText || '') && /1\s*\/\s*1/.test(document.querySelector('#ovServices')?.innerText || ''), null, { timeout: 6000 }).catch(() => {});
  const ms = Date.now() - t0;
  const svc = await p.locator('#ovServices').innerText();
  check('hanging node endpoint: other cards and nodes appear without waiting', ms < 3000 && /Configurations[\s\S]*1\s*\/\s*1/.test(svc) && /Node 2[134]/.test(await p.locator('#ovNodes').innerText()), `${ms} ms`);
  check('no empty card while one source is still loading', (await p.locator('#ovNodes').innerText()).trim().length > 0 && (await p.locator('#attn').innerText()).trim().length > 0);
  await p.waitForTimeout(9000);
  check('the hanging panel is reported unavailable after its timeout', /Synthetic 22 nodes unavailable/.test(await p.locator('#attn').innerText() + await p.evaluate(() => document.querySelector('#attnAll')?.textContent || '')));
  await p.unroute(/\/api\/v1\/panels\/2[1-4]\/nodes$/);
}
// Server strip and sponsor banner (real API for sponsor).
await p.unrouteAll({ behavior: 'ignoreErrors' });
await p.evaluate(() => { location.hash = '#settings'; });
await p.waitForTimeout(200);
await p.evaluate(() => document.querySelector('[data-act=home]').click());
await p.waitForSelector('.card.strip');
const strip = await p.$eval('.card.strip', (e) => ({ h: e.getBoundingClientRect().height, t: e.innerText }));
check('compact server strip 55–110 px on mobile with users and uptime', strip.h >= 55 && strip.h <= 110 && /online users/i.test(strip.t) && /Uptime/.test(strip.t), `${Math.round(strip.h)}px`);
// Overview source picker: All panels sums only fresh panels; choice persists.
{
  const mk = (id, name, state, on, act, nOn, nAll) => ({ panel: { id, name, enabled: true }, kind_label: 'PasarGuard', state, snapshot: { users: { online: on, active: act }, nodes: { connected: nOn, total: nAll } }, recent: [] });
  await p.route(/\/api\/v1\/panels$/, (r) => r.fulfill({ json: { panels: [mk(31, 'Synthetic A', 'ok', 10, 40, 3, 4), mk(32, 'Synthetic B', 'ok', 5, 20, 2, 2), mk(33, 'Synthetic C', 'stale', 99, 99, 9, 9)], catalog: [], catalog_total: 0 } }));
  await p.route(/\/api\/v1\/panels\/3[1-3]\/nodes$/, (r) => r.fulfill({ json: { nodes: [], panel_ok: true } }));
  await p.reload();
  await p.waitForFunction(() => /Synthetic/.test(document.getElementById('ovServices')?.textContent + document.getElementById('attn')?.textContent + document.getElementById('ovNodes')?.textContent) || window.IVMOv?.panels().length === 3, null, { timeout: 10000 });
  await p.click('.card.strip [data-act=scope]');
  await p.waitForSelector('#sheet [data-act=scopepick][data-v=all]');
  check('picker lists All panels, each panel and the mother server', (await p.locator('#sheet [data-act=scopepick]').count()) === 5, String(await p.locator('#sheet [data-act=scopepick]').count()));
  await p.click('#sheet [data-act=scopepick][data-v=all]');
  await p.waitForFunction(() => document.getElementById('p-online')?.textContent === '15', null, { timeout: 8000 }).catch(() => {});
  const v = await p.$eval('.card.strip', (e) => ({ t: e.innerText, on: document.getElementById('p-online')?.textContent, nodes: document.getElementById('p-nodes')?.textContent, act: document.getElementById('p-active')?.textContent }));
  check('All panels: online, nodes up and active from fresh panels only (stale excluded)', v.on === '15' && v.nodes === '5 / 6' && v.act === '60' && /All panels/.test(v.t) && /2 of 3 answering/.test(v.t), JSON.stringify(v));
  await p.reload();
  await p.waitForSelector('.card.strip');
  check('source choice persists across reloads', /All panels/.test(await p.locator('.card.strip').innerText()));
  await p.click('.card.strip [data-act=scope]');
  await p.click('#sheet [data-act=scopepick][data-v="32"]');
  await p.waitForFunction(() => document.getElementById('p-online')?.textContent === '5', null, { timeout: 8000 }).catch(() => {});
  const one = await p.$eval('.card.strip', (e) => ({ t: e.innerText, on: document.getElementById('p-online')?.textContent, nodes: document.getElementById('p-nodes')?.textContent, act: document.getElementById('p-active')?.textContent }));
  check('one panel: only that panel is counted', one.on === '5' && one.nodes === '2 / 2' && one.act === '20' && /Synthetic B/.test(one.t) , JSON.stringify(one));
  await p.click('.card.strip [data-act=scope]');
  await p.click('#sheet [data-act=scopepick][data-v=host]');
  await p.waitForFunction(() => /Uptime/.test(document.querySelector('.card.strip')?.innerText || ''));
  // (CPU / RAM is the fourth cell, hidden on phones by the strip layout.)
  check('mother server source shows the server and its uptime again', /Mother server/.test(await p.locator('.card.strip').innerText()) && /Uptime/.test(await p.locator('.card.strip').innerText()) && await p.evaluate(() => localStorage.getItem('ivm-ov-scope')) === 'host');
  await p.unrouteAll({ behavior: 'ignoreErrors' });
}
check('globe and hero removed', (await p.$$('#earth, .hero')).length === 0);
await p.waitForSelector('#sponsorSlot .ad a', { timeout: 8000 });
const inm = await p.$eval('#sponsorSlot .ad a', (a) => ({ href: a.href, rel: a.rel, target: a.target, h: a.getBoundingClientRect().height, tag: a.querySelector('.tag')?.textContent, logo: a.querySelector('img')?.src }));
check('INMAPP banner on by default, links to https://t.me/inmapp in a new tab', inm.href === 'https://t.me/inmapp' && inm.target === '_blank' && /noopener/.test(inm.rel) && /sponsored/.test(inm.rel), JSON.stringify(inm));
check('banner height 120–155 px on mobile, labelled Sponsored, local logo', inm.h >= 120 && inm.h <= 155 && /Sponsored/i.test(inm.tag) && inm.logo.startsWith(base), `${Math.round(inm.h)}px`);
check('no pause buttons (banner or live header)', (await p.$$('[data-adpause], [data-act=pause], button#mode')).length === 0 && (await p.getAttribute('#mode', 'role')) === 'status');
await p.setViewportSize({ width: 390, height: 320 });
await p.evaluate(() => scrollTo(0, 5000));
await p.waitForTimeout(500);
const off = await p.$eval('#inmWrap', (w) => w.getBoundingClientRect().bottom < 0 && w.classList.contains('paused'));
await p.evaluate(() => scrollTo(0, 0));
await p.setViewportSize({ width: 390, height: 844 });
check('animation pauses when the banner is off screen', off);
// Exactly one banner: own sponsor card replaces INMAPP.
const csrf = (await (await p.request.get(base + '/api/v1/session')).json()).csrf;
const H = { 'X-CSRF-Token': csrf, Origin: new URL(base).origin };
await p.request.post(base + '/api/v1/sponsor', { data: { enabled: true, name: 'Synthetic sponsor', description: 'Test card', url: 'https://example.com/' }, headers: H });
await p.evaluate(() => document.dispatchEvent(new CustomEvent('ivm-sponsor-changed')));
await p.waitForTimeout(800);
check('own sponsor card shown instead of INMAPP (never two)', (await p.$$('#sponsorSlot .ad a')).length === 1 && (await p.$$('#sponsorSlot .ad.own')).length === 1);
await p.request.post(base + '/api/v1/sponsor', { data: { enabled: false, name: 'Synthetic sponsor', description: 'Test card', url: 'https://example.com/' }, headers: H });
const off2 = await p.request.post(base + '/api/v1/sponsor/inmapp', { data: { enabled: false }, headers: H });
await p.evaluate(() => document.dispatchEvent(new CustomEvent('ivm-sponsor-changed')));
await p.waitForTimeout(800);
check('switching INMAPP off hides the banner', off2.status() === 200 && (await p.$$('#sponsorSlot .ad a')).length === 0);
await p.request.post(base + '/api/v1/sponsor/inmapp', { data: { enabled: true }, headers: H });
check('no page errors', errors.length === 0, errors.join(' | '));

await browser.close();
const failed = results.filter((r) => !r.ok);
fs.writeFileSync(`${outDir}/overview-results.json`, JSON.stringify(results, null, 2));
console.log(`${results.length - failed.length}/${results.length} passed`);
process.exit(failed.length ? 1 : 0);
