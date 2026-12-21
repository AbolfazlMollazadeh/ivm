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
await p.focus('#pin-input');
await p.keyboard.type('01258947', { delay: 15 });
await p.waitForURL(base + '/', { timeout: 10000 });
await p.waitForSelector('#side nav');
const csrf0 = (await (await p.request.get(base + '/api/v1/session')).json()).csrf;
const approve = await p.request.post(base + '/api/v1/settings/internal-ranges', { data: { cidrs: ['127.0.0.0/8'], approve: true }, headers: { 'X-CSRF-Token': csrf0, Origin: new URL(base).origin } });
check('owner approves loopback for the lab panel', approve.status() === 200);

await p.goto(base + '/#panels');
await p.waitForSelector('#panelsView [data-v=connect]');
check('empty panels page offers one Connect Panel action', await p.locator('#panelsView [data-v=connect]').first().isVisible());
check('no permanent connection form on the panels page', await p.locator('#pform').count() === 0);
await p.screenshot({ path: path.join(outDir, 'panels-empty-iphone.png') });
await p.locator('#panelsView [data-v=connect]').first().click();
await p.waitForSelector('#pform');
check('advanced settings start collapsed', !(await p.locator('#pform details').getAttribute('open')));
await p.selectOption('#pform [name=kind]', 'remnawave');
const authChoice = (method) => p.locator('#pform [name=auth][value=' + method + '] + span');
check('Remnawave offers password and API token', await authChoice('password').isVisible() && await authChoice('token').isVisible());
await authChoice('password').click();
await p.fill('#pform [name=password]', 'synthetic-password');
await authChoice('token').click();
check('Remnawave token mode clears password', await p.isVisible('#pform [name=token]') && !(await p.inputValue('#pform [name=password]')));
await p.fill('#pform [name=token]', 'synthetic-token');
await authChoice('password').click();
check('Remnawave password mode clears token', await p.isVisible('#pform [name=username]') && await p.isVisible('#pform [name=password]') && !(await p.inputValue('#pform [name=token]')));
// Auth controls follow the backend's capabilities: a token typed for a
// token-only panel must not survive a switch to the password-only Alireza X-UI.
await p.selectOption('#pform [name=kind]', 's-ui');
check('token-only S-UI offers only an API token', await p.locator('#pform [data-auth=token]').isVisible() && !(await p.locator('#pform [data-auth=password]').isVisible()));
await p.fill('#pform [name=token]', 'synthetic-sui-token');
const kindOpts = await p.locator('#pform [name=kind] option').evaluateAll((os) => os.map((o) => o.value));
check('legacy X-UI is not offered; VPN-UI is', !kindOpts.includes('x-ui') && kindOpts.includes('vpn-ui'), kindOpts.join(','));
await p.selectOption('#pform [name=kind]', 'alireza-x-ui');
const az = await p.$eval('#pform', (f) => ({ tok: f.token.value, auth: f.auth.value, tokDisabled: f.querySelector('input[name=auth][value=token]').disabled, setHidden: f.querySelector('[data-authset]').hidden, pwVisible: !f.querySelector('[data-auth=password]').hidden }));
check('switching S-UI -> Alireza: password only, token cleared and not selectable', az.tok === '' && az.auth === 'password' && az.tokDisabled && az.setHidden && az.pwVisible, JSON.stringify(az));
await p.selectOption('#pform [name=kind]', 'pasarguard');
await p.fill('#pform [name=name]', 'Main');
await p.fill('#pform [name=url]', `https://127.0.0.1:${port}/dashboard/#/admins`);
await p.waitForFunction(() => /will use/.test(document.querySelector('[data-urlnote]')?.textContent || ''), null, { timeout: 5000 });
check('dashboard URL correction is explained before sign-in', (await p.locator('[data-urlnote]').innerText()).includes(`https://127.0.0.1:${port}/`));
check('no credential sent while previewing the URL', seen.length === 0, seen.join(','));
await p.fill('#pform [name=username]', 'reader');
await p.fill('#pform [name=password]', 'synthetic-only');
await p.click('#pform details summary');
await p.fill('#pform [name=ca_pem]', caPem);
await p.screenshot({ path: path.join(outDir, 'panels-connect-iphone.png'), fullPage: true });
await p.click('#pform button[type=submit]');
// /dashboard/ may be a legitimate base path: IVM asks before sending anything.
await p.waitForSelector('#pcard [data-pact=usebase]', { timeout: 5000 });
check('ambiguous base path is confirmed before credentials are sent', seen.length === 0, seen.join(','));
await p.click('#pcard [data-pact=usebase]');
// The connection animation runs while the request is in flight, without
// claiming success; success only after the backend confirmed the panel.
await p.waitForSelector('#panelsView .fxlink', { timeout: 5000 });
const running = await p.$eval('#panelsView .fxlink', (e) => e.dataset.state);
await p.waitForSelector('#panelsView .fxlink[data-state=ok] [data-v^="panel:"]', { timeout: 15000 });
const okText = await p.locator('#panelsView .fxlink').innerText();
check('connection animation: running first, then success with name and node count', ['run', 'ok'].includes(running) && /Connection successful/.test(okText) && /Main/.test(okText) && /7 nodes discovered/.test(okText) && /Monitoring started/.test(okText), okText.replace(/\n/g, ' '));
check('all four stages confirmed', (await p.$$('#panelsView .fxsteps li.ok')).length === 4);
check('the sign-in went to the API base, not /dashboard/', seen.includes('POST /api/admin/token'), seen.join(','));
check('node keys are never requested', !seen.some((s) => s === 'GET /api/nodes' || /\/api\/node\/\d/.test(s)));
await p.click('#panelsView .fxlink [data-v^="panel:"]');
await p.waitForSelector('#panelsView .nrow', { timeout: 15000 });
check('"View nodes" opens the panel\u2019s nodes', /#panels\/panel\/\d+\/nodes/.test(p.url()), p.url());
const rows = await p.locator('#panelsView .nrow').count();
check('all seven nodes are listed individually', rows === 7, String(rows));
const nodesText = await p.locator('#panelsView').innerText();
check('node count: 5 of 7 online', /5 of 7/.test(nodesText), nodesText.slice(0, 200));
const order = await p.locator('#panelsView .nrow b').evaluateAll((a) => a.map((x) => x.textContent));
check('affected nodes first', /Finland|France/.test(order[0]) && /Finland|France/.test(order[1]), order.join(','));
await p.screenshot({ path: path.join(outDir, 'panel-nodes-iphone.png'), fullPage: true });
// Node location: GeoIP of the node's own IP, a manual override, and back.
const sub = async (nm) => p.locator('#panelsView .nrow', { hasText: nm }).innerText();
check('node rows say where the location comes from', /GeoIP/.test(await sub('Germany 01')) && /Unknown IP/.test(await sub('Netherlands 01')), (await sub('Germany 01')) + ' | ' + (await sub('Netherlands 01')));
await p.locator('#panelsView .nrow', { hasText: 'Germany 01' }).click();
await p.waitForSelector('#nHead [data-pact=geo]', { timeout: 10000 });
await p.click('#nHead [data-pact=geo]');
await p.waitForSelector('#geoForm');
const method = await p.locator('#nGeo .method').innerText();
check('location form shows the node IP and offline GeoIP country', /Node IP · 1\.0\.0\.7/.test(method) && /GeoIP · United States/.test(method), method);
await p.selectOption('#geoForm [name=cc]', 'DE');
await p.click('#geoForm button[type=submit]');
await p.waitForFunction(() => /Saved · Germany/.test(document.querySelector('#nGeo')?.textContent || ''), null, { timeout: 8000 });
await p.waitForFunction(() => document.querySelector('#geoForm [name=cc]')?.value === 'DE', null, { timeout: 8000 });
check('manual country saved and shown', true);
await p.selectOption('#geoForm [name=cc]', '');
await p.click('#geoForm button[type=submit]');
await p.waitForFunction(() => /automatic from the node IP/.test(document.querySelector('#nGeo')?.textContent || ''), null, { timeout: 8000 });
check('location can return to automatic', await p.$eval('#geoForm [name=cc]', (s) => s.value === ''));
check('no request reached the node or panel for the location', !seen.some((s) => /location|1\.0\.0\.7/.test(s)), seen.slice(-5).join(','));
await p.goBack();
// Panel settings: Sync now reads at once; a second request is rate limited.
await p.goto(base + '/#panels/panel/1/settings');
await p.waitForSelector('#panelsView [data-pact=sync]', { timeout: 10000 });
const readsBefore = seen.filter((x) => x === 'GET /api/system').length;
await p.click('#panelsView [data-pact=sync]');
await p.waitForFunction(() => /Synced just now|did not answer|Requested/.test(document.getElementById('psync')?.textContent || ''), null, { timeout: 25000 });
check('Sync now reads the panel at once', /Synced just now/.test(await p.locator('#psync').innerText()) && seen.filter((x) => x === 'GET /api/system').length > readsBefore, await p.locator('#psync').innerText());
await p.click('#panelsView [data-pact=sync]');
await p.waitForFunction(() => /Try again in/.test(document.getElementById('psync')?.textContent || ''), null, { timeout: 8000 });
check('a second Sync now within 30 s is refused with a wait time', true);
await p.click('#panelsView [data-pact=pin]');
check('Show on Overview makes this panel the Overview source', await p.evaluate(() => localStorage.getItem('ivm-ov-scope')) === '1' && /Shown on Overview/.test(await p.locator('#panelsView [data-pact=pin]').innerText()));
await p.goto(base + '/#home');
await p.waitForFunction(() => /Main/.test(document.getElementById('scopeName')?.textContent || ''), null, { timeout: 10000 });
check('Overview strip follows the pinned panel', /Nodes up/.test(await p.locator('.card.strip').innerText()));
await p.evaluate(() => localStorage.setItem('ivm-ov-scope', 'host'));
await p.goto(base + '/#panels');
await p.waitForSelector('#psum');
const list = await p.locator('#panelsView').innerText();
check('summary never hides a node outage behind a green badge', /5 of 7 nodes online/.test(list) && /2 nodes offline/.test(list), list.slice(0, 300));
// Measure the settled page, not a view transition in flight.
await p.waitForFunction(() => document.getAnimations().every((a) => a.playState !== 'running'), null, { timeout: 5000 }).catch(() => {});
const overflow = await p.evaluate(() => document.documentElement.scrollWidth - document.documentElement.clientWidth);
check('no horizontal overflow on iPhone', overflow <= 0, String(overflow));
await p.screenshot({ path: path.join(outDir, 'panels-list-iphone.png'), fullPage: true });
await p.locator('#panelsView [data-v=compat]').click();
await p.waitForSelector('.ivm-cat');
check('supported panels have their own view', (await p.locator('.ivm-cat details').count()) === 14);
for (const mode of ['light']) {
  await p.goto(base + '/#panels');
  await p.evaluate(() => { localStorage.setItem('ivm-visual-v1', JSON.stringify({ mode: 'light', motion: true })); });
  await p.reload();
  await p.waitForSelector('#psum', { timeout: 8000 });
  await p.screenshot({ path: path.join(outDir, `panels-list-iphone-${mode}.png`), fullPage: true });
}
check('no page errors', errors.length === 0, errors.join(' | '));
await browser.close();
fake.close();
fs.writeFileSync(path.join(outDir, 'panels-results.json'), JSON.stringify(results, null, 2));
const failed = results.filter((r) => !r.ok);
console.log(`\n${results.length - failed.length}/${results.length} panel checks passed`);
process.exit(failed.length ? 1 : 0);
