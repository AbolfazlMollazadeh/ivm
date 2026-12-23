// Overview rules, each tested on the real page code with one replaced answer
// of api/v1/overview (synthetic data only): a missing, stale or failed answer
// is never healthy, open problems come first and nothing is said twice.
// How the server counts is tested in Rust (src/web/panel.rs).
// Usage: node tests/browser/overview.mjs <base-url> <evidence-dir>
import { createRequire } from 'node:module';
import fs from 'node:fs';
import { signIn } from './signin.mjs';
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
await signIn(p, base);
await p.waitForLoadState('networkidle');

const now = () => Date.now();
const c = (total = 0, ok = total, bad = 0) => ({ total, ok, bad });
const answer = (x = {}) => ({ at: now(), interval: 10, host: 'synthetic', server_status: 'ok', uptime: 86400, cpu: 12, ram: 40, disk: 50, rx: 1, tx: 1, nodes: c(), panels: c(), vpn_nodes: c(), configs: c(), monitors: c(), online_users: null, alerts: 0, incidents: [], events: [], ...x });
const incident = (id, title, x = {}) => ({ incident: { id, rule: 'config_failure', resource: 'Synthetic ' + id, severity: 'warning', state: 'open', opened_ms: now() - 6e5, ...x }, code: 'INC-' + id, title, cause: 'The server refused the connection.', action: 'Check the service.' });
let reply = answer();
await p.route('**/api/v1/overview', (r) => {
  if (reply === 'timeout') return undefined;
  if (typeof reply === 'number') return r.fulfill({ status: reply, contentType: 'application/json', body: JSON.stringify({ error: reply === 503 ? 'no_samples_yet' : 'x' }) });
  return r.fulfill({ status: 200, contentType: 'application/json', body: reply === 'invalid' ? '{not json' : JSON.stringify(reply) });
});
const one = (s) => s.replace(/\s+/g, ' ').trim();
async function read(until = '#verdict, #page .empty', limit = 12000) {
  await p.waitForSelector(until, { timeout: limit });
  return p.evaluate(() => ({ all: document.querySelector('#page').innerText, lead: document.querySelector('#verdict')?.innerText || '', state: document.querySelector('#verdict')?.dataset.state || '', avail: document.querySelector('#avail')?.innerText || '', chip: document.querySelector('#mode').innerText }));
}
async function scenario(x, ...a) { reply = x; await p.goto(base + '/#home'); await p.reload(); return read(...a); }
const healthy = (r) => r.state === 'nok' || /Everything works/.test(r.all);

{
  const r = await scenario(answer({ configs: c(1, 1), nodes: c(2, 2) }));
  check('all confirmed: one healthy sentence', healthy(r) && /Servers 3 \/ 3 online/.test(one(r.avail)) && /1 \/ 1 working All working/.test(one(r.avail)) && /All online/.test(r.avail), one(r.lead));
}
{
  const r = await scenario(answer({ configs: c(3, 1) }));
  check('results that are not confirmed are never healthy', !healthy(r) && /2 results not confirmed/.test(r.lead) && /1 \/ 3/.test(r.avail) && /2 not confirmed/.test(r.avail), one(r.lead));
}
{
  const r = await scenario(answer({ configs: c(1, 1), at: now() - 3 * 3600e3 }));
  check('an old measurement is not healthy and says how old it is', !healthy(r) && /not known/.test(r.lead) && /3 h ago/.test(r.lead) && /Stale/.test(r.chip), one(r.lead + ' ' + r.chip));
}
{
  const r = await scenario(answer({ configs: c(2, 1, 1) }));
  check('a failing item without an alert is still named', r.state === 'nwarn' && /1 configuration not working/.test(r.lead), one(r.lead));
}
{
  const r = await scenario(answer({ configs: c(1, 1), alerts: 1, incidents: [incident(9, 'Disk almost full')], events: [{ id: 9, title: 'Disk almost full', resource: 'Synthetic 9', source: '', kind: 'opened', at: now() - 6e5, lasted_ms: null }] }));
  check('an open problem wins over healthy counts', !healthy(r) && /1 active problem/.test(r.lead) && /refused the connection/.test(r.all), one(r.lead));
  check('a problem is listed once', r.all.match(/Disk almost full/g).length === 1);
}
for (const [name, v, limit] of [['HTTP 500', 500], ['invalid JSON', 'invalid'], ['timeout', 'timeout', 25000]]) {
  const r = await scenario(v, '#page .empty', limit);
  check(`${name}: "could not be loaded", never healthy or empty`, !healthy(r) && /could not be loaded/.test(r.all) && !/Nothing is monitored/.test(r.all) && /Offline/.test(r.chip), one(r.all));
}
{
  await scenario(answer({ configs: c(1, 1) }));
  reply = 500;
  await p.waitForFunction(() => /Offline/.test(document.querySelector('#mode').innerText), null, { timeout: 30000 });
  await p.waitForFunction(() => document.querySelector('#verdict')?.dataset.state !== 'nok', null, { timeout: 15000 }).catch(() => {});
  const r = await read();
  check('an answer that stops coming withdraws "Everything works"', !healthy(r) && /The last measurement is from/.test(r.lead) && /not known/.test(r.lead), one(r.all.slice(0, 160)));
}
{
  const r = await scenario(503);
  check('a server that has just started says so', /Waiting for the first measurement/.test(r.all) && !/Offline/.test(r.chip), one(r.all));
}
{
  const r = await scenario(answer());
  check('an empty installation says nothing is monitored', /Nothing is monitored yet/.test(r.lead) && !healthy(r) && (await p.locator('#start a').count()) === 5 && !/All (working|online)/.test(r.all), one(r.all));
}
{
  const many = [1, 2, 3, 4, 5].map((i) => incident(i, 'Problem ' + i, i === 1 ? { severity: 'critical' } : {}));
  const r = await scenario(answer({ panels: c(1, 1), vpn_nodes: c(4, 2, 2), alerts: 8, incidents: many, events: [{ id: 77, title: 'Synthetic recovery', resource: 'Germany 01', source: '', kind: 'recovered', at: now() - 36e5, lasted_ms: 72e4 }] }));
  check('the server sends the most important problems; the rest is one link away', /8 active problems/.test(r.lead) && (await p.locator('.row.inc').count()) === 3 && (await p.locator('a.mini[href="#alerts"]').innerText()) === 'All 8');
  check('counts stay honest next to a connected panel', /VPN panels 1 \/ 1 connected 2 of 4 VPN nodes online/.test(one(r.avail)), one(r.avail));
  check('a problem opens its alert', await p.locator('.row.inc').first().click().then(() => p.evaluate(() => location.hash)) === '#alerts/1');
}
{
  const r = await scenario(answer({ alerts: 1, configs: c(2, 1, 1), incidents: [incident(1, 'Problem 1', { severity: 'critical' })], events: [{ id: 77, title: 'Synthetic recovery', resource: 'Germany 01', source: '', kind: 'recovered', at: now() - 36e5, lasted_ms: 72e4 }] }));
  check('a recovery is shown with its length', /Synthetic recovery · recovered/.test(r.all) && /lasted 12 min/.test(r.all));
  check('critical problems are marked on the verdict', await p.locator('#verdict.crit').count() === 1);
  await p.screenshot({ path: `${outDir}/overview-problems-390.png`, fullPage: true });
}
check('no advertising, globe or button that changes anything on the Overview', await scenario(answer({ nodes: c(1) })).then(() => p.evaluate(() => !document.querySelector('#page canvas, #page img') && [...document.querySelectorAll('#page button')].every((b) => b.dataset.range || b.dataset.ovm) && !document.querySelector('a[href^="https://t.me"]'))));
check('no page errors', errors.length === 0, errors.join(' | '));

await browser.close();
const failed = results.filter((r) => !r.ok);
fs.writeFileSync(`${outDir}/overview-results.json`, JSON.stringify(results, null, 2));
console.log(`${results.length - failed.length}/${results.length} passed`);
process.exit(failed.length ? 1 : 0);
