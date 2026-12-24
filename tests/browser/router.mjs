// MikroTik through the real UI against a mock router (tests/browser/routeros.mjs):
// connect form, certificate handling, overview, interfaces, charts, alerts.
// Usage: node tests/browser/router.mjs <base-url> <evidence-dir>
import { createRequire } from 'node:module';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { execFileSync } from 'node:child_process';
import { signIn } from './signin.mjs';
import { router } from './routeros.mjs';
const require = createRequire(import.meta.url);
const { chromium } = require('playwright');

const [base, outDir] = process.argv.slice(2);
fs.mkdirSync(outDir, { recursive: true });
const results = [];
const check = (name, ok, detail = '') => { results.push({ name, ok: !!ok, detail }); console.log(`${ok ? 'PASS' : 'FAIL'} ${name}${!ok && detail ? ' — ' + detail : ''}`); };
const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'ivm-mock-ros-'));
// Signed by itself, as a router does it.
execFileSync('openssl', ['req', '-x509', '-newkey', 'rsa:2048', '-nodes', '-keyout', 'k.pem', '-out', 'c.pem', '-days', '2', '-subj', '/CN=router'], { cwd: dir, stdio: 'pipe' });
const pem = (f) => fs.readFileSync(path.join(dir, f), 'utf8');
const { server, state } = router({ key: pem('k.pem'), cert: pem('c.pem') });
await new Promise((r) => server.listen(0, '127.0.0.1', r));
const port = server.address().port;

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

await p.goto(base + '/#panels/connect');
await p.waitForSelector('#pform');
await p.selectOption('#pform [name=kind]', 'mikrotik');
const form = await p.locator('#pform').innerText();
check('the form speaks of a router and its port', /Router address/.test(form) && /API-SSL port/.test(form) && !/Panel address/.test(form), form);
check('8729 is the port unless changed', await p.inputValue('#pform [name=port]') === '8729');
await p.click('#pform [data-pact=mtsetup]');
await p.waitForSelector('.cmd');
const setup = await p.locator('.cmd').allInnerTexts();
check('setup instructions create a read-only account and a certificate', /policy=read,api/.test(setup.join()) && /api-ssl certificate=/.test(setup.join()) && !/write|full/.test(setup.join()), setup.join());
await p.screenshot({ path: path.join(outDir, 'router-setup.png') });
await p.keyboard.press('Escape');
await p.fill('#pform [name=name]', 'Office router');
await p.fill('#pform [name=url]', '127.0.0.1');
await p.fill('#pform [name=port]', String(port));
await p.fill('#pform [name=username]', 'reader');
await p.fill('#pform [name=password]', 'synthetic-only');
await p.click('#pform button[type=submit]');
await p.waitForSelector('#panelsView .fxlink[data-state=fail]', { timeout: 15000 });
let t = await p.locator('#panelsView').innerText();
check('an unknown certificate is refused with the way out', /certificate/i.test(t) && /Paste the certificate of the router/.test(t), t);
check('no credentials were sent to it', !state.seen.length);
await p.click('#pform details summary');
await p.fill('#pform [name=ca_pem]', pem('c.pem'));
await p.screenshot({ path: path.join(outDir, 'router-connect.png'), fullPage: true });
await p.fill('#pform [name=password]', 'wrong');
await p.click('#pform button[type=submit]');
await p.waitForFunction(() => /Invalid credentials/.test(document.getElementById('panelsView').innerText), null, { timeout: 15000 });
check('a wrong password is named as such', true);
await p.fill('#pform [name=password]', 'synthetic-only');
await p.click('#pform button[type=submit]');
await p.waitForSelector('#panelsView .fxlink[data-state=ok] [data-v^="panel:"]', { timeout: 15000 });
await p.click('#panelsView .fxlink [data-v^="panel:"]');
await p.waitForFunction(() => /RB5009/.test(document.getElementById('panelsView').innerText), null, { timeout: 10000 });
const id = +p.url().match(/panel\/(\d+)/)[1];
t = await p.locator('#panelsView').innerText();
check('overview: model, version, load, memory, temperature', /RB5009UG\+S\+/.test(t) && /7\.16\.2/.test(t) && /14\.0%/.test(t) && /30\.0%/.test(t) && /47 °C/.test(t), t);
check('sessions are counted; what is missing is not zero', /PPP sessions\s*21/.test(t) && /Hotspot users\s*Not available/.test(t), t);
check('no panel words on a router', !/\bnodes?\b|users online|Panel host/i.test(t), t);
await p.screenshot({ path: path.join(outDir, 'router-overview.png'), fullPage: true });
const tab = async (k) => { await p.click(`#panelsView [data-pact=tab][data-v=${k}]`); await p.waitForTimeout(400); return p.locator('#panelsView').innerText(); };
t = await tab('nodes');
check('interfaces with errors and drops', /ether1/.test(t) && /2 errors/.test(t) && /14 drops/.test(t) && /4 of 5 up/.test(t), t);
check('names of dial-in users are never shown', !/secret-name/.test(t) && !/secret-name/.test(JSON.stringify(await (await p.request.get(base + `/api/v1/panels/${id}/history?range=3600`)).json())));
await p.screenshot({ path: path.join(outDir, 'router-interfaces.png'), fullPage: true });
t = await tab('users');
check('VPN connections: up and idle are told apart', /Phone[\s\S]*?Up/.test(t) && /Laptop[\s\S]*?Idle/.test(t) && /to-branch[\s\S]*?Up/.test(t), t);
await p.screenshot({ path: path.join(outDir, 'router-vpn.png'), fullPage: true });

// Further readings: speeds come from two of them.
const sync = async () => {
  const n = state.seen.filter((s) => s[0] === '/login').length;
  for (let i = 0; i < 40; i++) { const r = await p.request.post(base + `/api/v1/panels/${id}/sync`, { data: {}, headers }); if (r.status() === 202) break; await p.waitForTimeout(1000); }
  for (let i = 0; i < 20 && state.seen.filter((s) => s[0] === '/login').length === n; i++) await p.waitForTimeout(500);
  await p.waitForTimeout(800);
};
await sync();
state.wan = false;
await sync();
await p.goto(base + `/#panels/panel/${id}/node/${encodeURIComponent('if:ether1')}`);
await p.waitForFunction(() => /Offline|Down/.test(document.getElementById('nHead')?.textContent || ''), null, { timeout: 10000 }).catch(async () => { console.log('page: ' + await p.locator('#panelsView').innerText()); });
t = await p.locator('#nodePage').innerText();
check('an interface has its own history', /ether1/.test(t) && /Interfaces/.test(t) && /Mbps/.test(t), t);
check('it speaks of the router, not of a panel or node', !/\bpanel\b|\bnode\b|IP location/i.test(t), t);
await p.screenshot({ path: path.join(outDir, 'router-interface.png'), fullPage: true });
await sync();
let open = [];
for (let i = 0; i < 50 && !open.length; i++) { await p.waitForTimeout(1500); open = (await (await p.request.get(base + '/api/v1/incidents')).json()).incidents.filter((x) => (x.incident || x).rule === 'router_link'); }
check('a lost internet link raises one alert', open.length === 1 && /ether1 · Office router/.test((open[0].incident || open[0]).resource), JSON.stringify(open));
await p.goto(base + `/#panels/panel/${id}/traffic`);
await p.waitForTimeout(800);
t = await p.locator('#panelsView').innerText();
check('traffic without an internet link is explained', /no interface that carries the default route/.test(t), t);

await p.setViewportSize({ width: 390, height: 844 });
for (const k of ['', '/nodes', '/users', '/history']) {
  await p.goto(base + `/#panels/panel/${id}${k}`); await p.waitForTimeout(700);
  const wide = await p.evaluate(() => document.documentElement.scrollWidth - document.documentElement.clientWidth);
  check(`no sideways scrolling on a phone ${k || 'overview'}`, wide <= 0, String(wide));
}
await p.screenshot({ path: path.join(outDir, 'router-phone.png'), fullPage: true });
const cmds = [...new Set(state.seen.map((s) => s[0]))];
check('only sign-in and print commands were sent', cmds.every((c) => c === '/login' || c.endsWith('/print')), cmds.join());
check('no page errors', errors.length === 0, errors.join(' | '));
await browser.close();
server.close();
fs.rmSync(dir, { recursive: true, force: true });
const failed = results.filter((r) => !r.ok);
console.log(`\n${results.length - failed.length}/${results.length} router checks passed`);
process.exit(failed.length ? 1 : 0);
