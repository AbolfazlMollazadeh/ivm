// End-to-end VPN Panels flow through the real UI against a local fake
// PasarGuard panel (synthetic data, private CA, non-default port), on an
// iPhone-sized viewport: Connect Panel, URL correction, panel page, nodes.
// Usage: node tests/browser/panels.mjs <base-url> <evidence-dir>
import { createRequire } from 'node:module';
import fs from 'node:fs';
import https from 'node:https';
import os from 'node:os';
import path from 'node:path';
import { execFileSync } from 'node:child_process';
import { signIn } from './signin.mjs';
const require = createRequire(import.meta.url);
const { chromium, devices } = require('playwright');

const [base, outDir] = process.argv.slice(2);
fs.mkdirSync(outDir, { recursive: true });
const results = [];
const check = (name, ok, detail = '') => { results.push({ name, ok: !!ok, detail }); console.log(`${ok ? 'PASS' : 'FAIL'} ${name}${detail ? ' — ' + detail : ''}`); };

const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'ivm-fake-pg-'));
const ssl = (...a) => execFileSync('openssl', a, { cwd: dir, stdio: 'pipe' });
ssl('req', '-x509', '-newkey', 'ec', '-pkeyopt', 'ec_paramgen_curve:P-256', '-nodes', '-keyout', 'ca.key', '-out', 'ca.pem', '-days', '2', '-subj', '/CN=IVM test panel CA', '-addext', 'basicConstraints=critical,CA:TRUE', '-addext', 'keyUsage=critical,keyCertSign');
ssl('req', '-newkey', 'ec', '-pkeyopt', 'ec_paramgen_curve:P-256', '-nodes', '-keyout', 'srv.key', '-out', 'srv.csr', '-subj', '/CN=127.0.0.1');
fs.writeFileSync(path.join(dir, 'ext'), 'subjectAltName=IP:127.0.0.1\nextendedKeyUsage=serverAuth\n');
ssl('x509', '-req', '-in', 'srv.csr', '-CA', 'ca.pem', '-CAkey', 'ca.key', '-CAcreateserial', '-out', 'srv.pem', '-days', '2', '-extfile', 'ext');
const caPem = fs.readFileSync(path.join(dir, 'ca.pem'), 'utf8');

// Synthetic nodes: 5 of 7 connected.
const NODES = [['Germany 01', 'connected'], ['Netherlands 01', 'connected'], ['Finland 01', 'error'], ['Turkey 01', 'connected'], ['Germany 02', 'connected'], ['France 01', 'error'], ['Sweden 01', 'connected']]
  // Synthetic addresses: one public literal IP (offline GeoIP), one host name
  // (never resolved for location); the rest report no address.
  .map(([name, status], i) => ({ id: i + 1, name, status, core_config_id: 1, ...(i === 0 ? { address: '1.0.0.7' } : i === 1 ? { address: 'nl.node.example' } : {}) }));
const seen = [];
const fake = https.createServer({ key: fs.readFileSync(path.join(dir, 'srv.key')), cert: fs.readFileSync(path.join(dir, 'srv.pem')) }, (req, res) => {
  let body = '';
  req.on('data', (c) => { body += c; });
  req.on('end', () => {
    seen.push(`${req.method} ${req.url}`);
    const send = (code, obj) => { res.writeHead(code, { 'Content-Type': 'application/json' }); res.end(JSON.stringify(obj)); };
    if (req.method === 'POST' && req.url === '/api/admin/token') return body.includes('username=reader') ? send(200, { access_token: 'synthetic-token', token_type: 'bearer' }) : send(401, { detail: 'Incorrect username or password' });
    if (req.headers.authorization !== 'Bearer synthetic-token') return send(401, { detail: 'Not authenticated' });
    if (req.url === '/api/system') return send(200, { version: '5.6.0', uptime_seconds: 86400, mem_total: 8e9, mem_used: 5.6e9, disk_total: 4e10, disk_used: 3.7e10, cpu_cores: 4, cpu_usage: 30.2, total_user: 1200, online_users: 64, active_users: 230, on_hold_users: 90, disabled_users: 3, expired_users: 500, limited_users: 150, incoming_bandwidth: 5e12, outgoing_bandwidth: 6e13 });
    if (req.url === '/api/nodes/simple') return send(200, { nodes: NODES, total: NODES.length });
    if (req.url === '/api/nodes/realtime_stats') return send(200, Object.fromEntries(NODES.map((n) => [n.id, n.status === 'connected' ? { mem_total: 4e9, mem_used: 1.5e9, cpu_cores: 2, cpu_usage: 10 + n.id, incoming_bandwidth_speed: 1e6, outgoing_bandwidth_speed: 9e6, uptime: 3600 * n.id } : null])));
    return send(404, { detail: 'Not Found' });
  });
});
await new Promise((r) => fake.listen(0, '127.0.0.1', r));
const port = fake.address().port;

const browser = await chromium.launch({ channel: 'chrome', headless: true });
const ctx = await browser.newContext({ ...devices['iPhone 13'], ignoreHTTPSErrors: true, colorScheme: 'dark' });
const p = await ctx.newPage();
const errors = [];
p.on('pageerror', (e) => errors.push(String(e)));
await p.goto(base + '/login');
await signIn(p, base);
await p.waitForSelector('#side nav', { state: 'attached' });
const csrf0 = (await (await p.request.get(base + '/api/v1/session')).json()).csrf;
const approve = await p.request.post(base + '/api/v1/settings/internal-ranges', { data: { cidrs: ['127.0.0.0/8'], approve: true }, headers: { 'X-CSRF-Token': csrf0, Origin: new URL(base).origin } });
check('owner approves loopback for the lab panel', approve.status() === 200);

const nodeRow = (n) => p.locator('.t-pnodes .tb .tr', { hasText: n });
await p.goto(base + '/#panels');
await p.waitForSelector('#page [data-pn=add]');
check('empty panels page offers one action', (await p.locator('#page button').count()) === 1 && /No VPN panel connected/.test(await p.locator('#page').innerText()));
check('no permanent connection form on the panels page', await p.locator('#pform').count() === 0);
await p.screenshot({ path: path.join(outDir, 'panels-empty-iphone.png') });
await p.click('#page [data-pn=add]');
await p.waitForSelector('#pform');
check('advanced settings start collapsed', !(await p.locator('#pform details').getAttribute('open')));
await p.selectOption('#pform [name=kind]', 'remnawave');
check('Remnawave accepts only an API token', await p.isVisible('#pform [name=token]') &&
  !(await p.isVisible('#pform [name=username]')) && !(await p.isVisible('#pform [name=password]')));
// Auth controls follow the backend's capabilities: a token typed for a
// token-only panel must not survive a switch to the password-only Alireza X-UI.
await p.selectOption('#pform [name=kind]', 's-ui');
check('token-only S-UI offers only an API token', await p.locator('#pform [data-auth=token]').isVisible() && !(await p.locator('#pform [data-auth=password]').isVisible()));
await p.fill('#pform [name=token]', 'synthetic-sui-token');
const kindOpts = await p.locator('#pform [name=kind] option').evaluateAll((os) => os.map((o) => o.value));
check('legacy X-UI is not offered; VPN-UI is', !kindOpts.includes('x-ui') && kindOpts.includes('vpn-ui') && kindOpts.length === 12, kindOpts.join(','));
await p.selectOption('#pform [name=kind]', 'alireza-x-ui');
const az = await p.$eval('#pform', (f) => ({ tok: f.token.value, auth: f.auth.value, setHidden: f.querySelector('[data-authset]').hidden, tokHidden: f.querySelector('[data-auth=token]').hidden, pwVisible: !f.querySelector('[data-auth=password]').hidden }));
check('switching S-UI -> Alireza: password only, token cleared and not selectable', az.tok === '' && az.auth === 'password' && az.tokHidden && az.setHidden && az.pwVisible, JSON.stringify(az));
await p.selectOption('#pform [name=kind]', 'pasarguard');
await p.fill('#pform [name=name]', 'Main');
await p.fill('#pform [name=url]', `https://127.0.0.1:${port}/dashboard/#/admins`);
await p.waitForFunction(() => /will use/.test(document.querySelector('[data-urlnote]')?.textContent || ''), null, { timeout: 5000 });
check('dashboard URL correction is explained before sign-in', (await p.locator('[data-urlnote]').innerText()).includes(`https://127.0.0.1:${port}/`));
check('no credential sent while previewing the URL', seen.length === 0, seen.join(','));
await p.fill('#pform [name=username]', 'reader');
await p.fill('#pform [name=password]', 'synthetic-only');
await p.click('#pform details summary');
check('the read-only requests are listed before connecting', /GET api\/system/.test(await p.locator('[data-ops]').innerText()), await p.locator('[data-ops]').innerText());
await p.fill('#pform [name=ca_pem]', caPem);
await p.screenshot({ path: path.join(outDir, 'panels-connect-iphone.png'), fullPage: true });
await p.click('#pform button[type=submit]');
// /dashboard/ may be a legitimate base path: IVM asks before sending anything.
await p.waitForSelector('#presult [data-pbase]', { timeout: 5000 });
check('ambiguous base path is confirmed before credentials are sent', seen.length === 0, seen.join(','));
// A wrong account first: the failing stage is named and nothing is stored.
await p.fill('#pform [name=username]', 'nobody');
await p.click('#presult [data-pbase]');
await p.waitForSelector('#presult .flow[data-state=bad]', { timeout: 15000 });
const bad = await p.locator('#presult').innerText();
check('a refused sign-in names the stage and the fix', /Sign-in failed/.test(bad) && /Check the user name/.test(bad) && (await p.locator('#presult .steps li').evaluateAll((l) => l.map((e) => e.className).join())) === 'ok,bad' && !bad.includes('synthetic-only'), bad.replace(/\n/g, ' '));
check('nothing is stored after a refused sign-in', (await (await p.request.get(base + '/api/v1/panels')).json()).panels.length === 0);
await p.fill('#pform [name=username]', 'reader');
await p.click('#pform button[type=submit]');
await p.waitForFunction(() => /^#panels\/panel\/\d+$/.test(location.hash), null, { timeout: 15000 });
check('a confirmed connection opens the panel and says what was found', /Panel connected · 7 nodes found/.test(await p.locator('#toast').innerText()));
check('the sign-in went to the API base, not /dashboard/', seen.includes('POST /api/admin/token') && !seen.some((x) => x.includes('/dashboard')), seen.join(','));
check('node keys are never requested', !seen.some((s) => s === 'GET /api/nodes' || /\/api\/node\/\d/.test(s)));
await p.waitForSelector('a.notice[href$="/nodes"]', { timeout: 15000 });
const over = (await p.locator('#page').innerText()).replace(/\s+/g, ' ');
check('panel page: users, nodes and the open problem', /Users online 64/.test(over) && /Active users 230/.test(over) && /Nodes online 5 \/ 7/.test(over) && /2 nodes offline/.test(over), over.slice(0, 300));
await p.click('a.notice[href$="/nodes"]');
await p.waitForSelector('.t-pnodes .tb .tr', { timeout: 15000 });
check('the problem leads to the nodes', /#panels\/panel\/\d+\/nodes/.test(p.url()), p.url());
const rows = await p.locator('.t-pnodes .tb .tr').count();
check('all seven nodes are listed individually', rows === 7, String(rows));
const st = await p.locator('.t-pnodes .c-status').allInnerTexts();
check('node states: 5 online, 2 not', st.filter((x) => /Online/.test(x)).length === 5 && st.length === 7, st.join(','));
const order = await p.locator('.t-pnodes .c-name b').evaluateAll((a) => a.map((x) => x.textContent));
check('affected nodes first', /Finland|France/.test(order[0]) && /Finland|France/.test(order[1]), order.join(','));
await p.screenshot({ path: path.join(outDir, 'panel-nodes-iphone.png'), fullPage: true });
// Node location: GeoIP of the node's own IP, a manual override, and back.
const place = async () => (await p.locator('details[data-k=node]').innerText()).replace(/\s+/g, ' ');
await nodeRow('Germany 01').locator('a').click();
await p.click('details[data-k=node] summary');
check('the node page says where the location comes from', /Location US \(from its IP address\)/.test(await place()), await place());
const setCc = async (cc) => { await p.click('[data-pn=geo]'); await p.fill('#geoForm [name=cc]', cc); await p.click('#geoForm [type=submit]'); };
await setCc('Germany'.slice(0, 1));
await p.waitForFunction(() => /two-letter/.test(document.querySelector('#geoErr')?.textContent || ''));
check('an invalid country code is explained', true);
await p.click('#sheet [data-act=close]');
await setCc('DE');
await p.waitForFunction(() => /DE \(set by you\)/.test(document.querySelector('details[data-k=node]')?.innerText || ''), null, { timeout: 8000 });
check('manual country saved and shown', true);
await setCc('');
await p.waitForFunction(() => /US \(from its IP address\)/.test(document.querySelector('details[data-k=node]')?.innerText || ''), null, { timeout: 8000 });
check('location can return to automatic', true);
check('no request reached the node or panel for the location', !seen.some((s) => /location|1\.0\.0\.7/.test(s)), seen.slice(-5).join(','));
await p.click('.backlink'); await p.waitForSelector('.t-pnodes .tb .tr');
await nodeRow('Netherlands 01').locator('a').click();
await p.click('details[data-k=node] summary');
check('a node without a usable address has no invented location', /Location Unknown/.test(await place()), await place());
// Panel settings: Sync now reads at once; a second request is rate limited.
await p.goto(base + '/#panels/panel/1/settings');
await p.waitForSelector('#page [data-pn=sync]', { timeout: 10000 });
const readsBefore = seen.filter((x) => x === 'GET /api/system').length;
await p.click('#page [data-pn=sync]');
await p.waitForFunction(() => /Synced just now|did not answer|Requested/.test(document.getElementById('psync')?.textContent || ''), null, { timeout: 25000 });
check('Sync now reads the panel at once', /Synced just now/.test(await p.locator('#psync').innerText()) && seen.filter((x) => x === 'GET /api/system').length > readsBefore, await p.locator('#psync').innerText());
await p.click('#page [data-pn=sync]');
await p.waitForFunction(() => /Try again in/.test(document.getElementById('psync')?.textContent || ''), null, { timeout: 8000 });
check('a second Sync now within 30 s is refused with a wait time', true);
check('settings never show the stored credentials', !/reader|synthetic-only/.test(await p.locator('#page').innerText()) && !/synthetic-only/.test(await (await p.request.get(base + '/api/v1/panels')).text()));
await p.goto(base + '/#home');
await p.waitForFunction(() => /VPN nodes[\s\S]*5 \/ 7/.test(document.querySelector('#avail')?.innerText || ''), null, { timeout: 20000 });
check('Overview counts the panel\u2019s nodes', true);
await p.goto(base + '/#panels');
await p.waitForSelector('.t-panels .tb .tr');
const list = (await p.locator('.t-panels .tb').innerText()).replace(/\s+/g, ' ');
const cells = await p.locator('.t-panels .tb').textContent();
check('the list never hides a node outage behind a green badge', /Connected/.test(list) && /5 \/ 7/.test(cells) && /2 nodes offline/.test(list), list);
// Measure the settled page, not a transition in flight.
await p.waitForFunction(() => document.getAnimations().every((a) => a.playState !== 'running'), null, { timeout: 5000 }).catch(() => {});
const overflow = await p.evaluate(() => document.documentElement.scrollWidth - document.documentElement.clientWidth);
check('no horizontal overflow on iPhone', overflow <= 0, String(overflow));
await p.screenshot({ path: path.join(outDir, 'panels-list-iphone.png'), fullPage: true });
await p.evaluate(() => IVMTheme.set('light')); await p.reload();
await p.waitForSelector('.t-panels .tb .tr', { timeout: 8000 });
await p.screenshot({ path: path.join(outDir, 'panels-list-iphone-light.png'), fullPage: true });
check('no page errors', errors.length === 0, errors.join(' | '));
await browser.close();
fake.close();
fs.writeFileSync(path.join(outDir, 'panels-results.json'), JSON.stringify(results, null, 2));
const failed = results.filter((r) => !r.ok);
console.log(`\n${results.length - failed.length}/${results.length} panel checks passed`);
process.exit(failed.length ? 1 : 0);
