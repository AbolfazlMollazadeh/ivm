// End-to-end panel onboarding through the real UI against a local fake
// 3X-UI 2.x panel (synthetic data, private CA, non-default port, base path).
// Usage: node tests/browser/panels.mjs <base-url> <evidence-dir>
import { createRequire } from 'node:module';
import fs from 'node:fs';
import https from 'node:https';
import os from 'node:os';
import path from 'node:path';
import { execFileSync } from 'node:child_process';
const require = createRequire(import.meta.url);
const { chromium } = require('playwright');

const [base, outDir] = process.argv.slice(2);
fs.mkdirSync(outDir, { recursive: true });
const results = [];
const check = (name, ok, detail = '') => { results.push({ name, ok: !!ok, detail }); console.log(`${ok ? 'PASS' : 'FAIL'} ${name}${detail ? ' — ' + detail : ''}`); };

// Private CA and server certificate for 127.0.0.1.
const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'ivm-fake-panel-'));
const ssl = (...a) => execFileSync('openssl', a, { cwd: dir, stdio: 'pipe' });
ssl('req', '-x509', '-newkey', 'ec', '-pkeyopt', 'ec_paramgen_curve:P-256', '-nodes', '-keyout', 'ca.key', '-out', 'ca.pem', '-days', '2', '-subj', '/CN=IVM test panel CA', '-addext', 'basicConstraints=critical,CA:TRUE', '-addext', 'keyUsage=critical,keyCertSign');
ssl('req', '-newkey', 'ec', '-pkeyopt', 'ec_paramgen_curve:P-256', '-nodes', '-keyout', 'srv.key', '-out', 'srv.csr', '-subj', '/CN=127.0.0.1');
fs.writeFileSync(path.join(dir, 'ext'), 'subjectAltName=IP:127.0.0.1\nextendedKeyUsage=serverAuth\n');
ssl('x509', '-req', '-in', 'srv.csr', '-CA', 'ca.pem', '-CAkey', 'ca.key', '-CAcreateserial', '-out', 'srv.pem', '-days', '2', '-extfile', 'ext');
const caPem = fs.readFileSync(path.join(dir, 'ca.pem'), 'utf8');

const BASE = '/x9k2/';
const seen = [];
let sessionGen = 1;
const LIST = { success: true, obj: [
  { id: 1, up: 2048, down: 8192, enable: true, clientStats: [
    { email: 'a', enable: true, up: 1, down: 1, total: 0, expiryTime: 0 },
    { email: 'b', enable: false, up: 0, down: 0, total: 0, expiryTime: 0 },
    { email: 'c', enable: true, up: 0, down: 0, total: 0, expiryTime: 1000 },
  ] },
] };
const fake = https.createServer({ key: fs.readFileSync(path.join(dir, 'srv.key')), cert: fs.readFileSync(path.join(dir, 'srv.pem')) }, (req, res) => {
  let body = '';
  req.on('data', (c) => { body += c; });
  req.on('end', () => {
    seen.push(`${req.method} ${req.url}`);
    const send = (code, obj, headers = {}) => { res.writeHead(code, { 'Content-Type': 'application/json', ...headers }); res.end(typeof obj === 'string' ? obj : JSON.stringify(obj)); };
    if (!req.url.startsWith(BASE)) return send(404, '404 page not found');
    const rel = req.url.slice(BASE.length);
    if (req.method === 'POST' && rel === 'login') {
      const ok = body.includes('username=reader') && body.includes('password=synthetic-only');
      return ok ? send(200, { success: true }, { 'Set-Cookie': `3x-ui=s${sessionGen}; Path=/; HttpOnly` }) : send(200, { success: false, msg: 'Invalid username or password' });
    }
    if ((req.headers.cookie || '') !== `3x-ui=s${sessionGen}`) return send(404, '404 page not found');
    if (req.method === 'GET' && rel === 'panel/api/inbounds/list') return send(200, LIST);
    if (req.method === 'POST' && rel === 'panel/api/inbounds/onlines') return send(200, { success: true, obj: ['a'] });
    if (req.method === 'GET' && rel === 'panel/api/server/status') return send(200, { success: true, obj: { cpu: 7.5, mem: { current: 1, total: 4 }, xray: { state: 'running', version: '25.3.6' } } });
    return send(404, '404 page not found');
  });
});
await new Promise((r) => fake.listen(0, '127.0.0.1', r));
const panelUrl = `https://127.0.0.1:${fake.address().port}${BASE}`;

const browser = await chromium.launch({ channel: 'chrome', headless: true, args: ['--disable-background-networking', '--disable-component-update'] });
const ctx = await browser.newContext({ ignoreHTTPSErrors: true, viewport: { width: 1280, height: 900 }, colorScheme: 'dark' });
const p = await ctx.newPage();
const errors = [];
p.on('pageerror', (e) => errors.push(String(e)));
await p.goto(base + '/login');
await p.focus('#pin-input');
await p.keyboard.type('01258947', { delay: 15 });
await p.waitForURL(base + '/', { timeout: 10000 });
await p.waitForSelector('#bar .topwrap');
const csrf0 = (await (await p.request.get(base + '/api/v1/session')).json()).csrf;
const approve = await p.request.post(base + '/api/v1/settings/internal-ranges', { data: { cidrs: ['127.0.0.0/8'], approve: true }, headers: { 'X-CSRF-Token': csrf0, Origin: new URL(base).origin } });
check('owner approves loopback for the lab panel', approve.status() === 200);
await p.click('#bar nav [data-act="panels"]');
await p.waitForSelector('#pform');
check('catalog shows 13 targets and 0 live-verified', /Live-verified: 0 of 13/.test(await p.locator('#panelCatalog').innerText()));
const kinds = await p.$$eval('#pform [name=kind] option', o => o.map(x => x.value));
check('panel type lists every adapter', ['3x-ui','x-ui','alireza-x-ui','marzban','rebecca','pasarguard','marzneshin','remnawave','hiddify','s-ui','h-ui','generic'].every(k => kinds.includes(k)), kinds.join(','));
await p.selectOption('#pform [name=kind]', 'remnawave');
check('token-only panel hides the password option', await p.locator('#pform [data-authset]').isHidden() && await p.locator('#pform [data-auth=token]').isVisible());
check('panel type shows its setup hint', /API token/.test(await p.locator('#pform [data-kindhint]').innerText()));
await p.selectOption('#pform [name=kind]', '3x-ui');
await p.check('#pform [name=auth][value=password]');
check('password panel restores the sign-in choice', await p.locator('#pform [data-authset]').isVisible() && await p.locator('#pform [data-auth=password]').isVisible());

const fill = async (password) => {
  await p.fill('#pform [name=name]', 'Lab panel');
  await p.fill('#pform [name=url]', panelUrl);
  await p.fill('#pform [name=username]', 'reader');
  await p.fill('#pform [name=password]', password);
};
// Wrong password, then without the private CA.
await fill('wrong');
await p.locator('#pform details.ivm-more summary').click();
await p.fill('#pform [name=ca_pem]', caPem);
await p.click('#pform button[type=submit]');
await p.waitForFunction(() => /rejected/.test(document.querySelector('#presult .ivm-warn')?.innerText || ''));
check('wrong password: rejected with corrective action', /rejected the credentials[\s\S]*Recheck/.test(await p.locator('#presult').innerText()));
check('no save offered after a failed test', (await p.locator('[data-pact=save]').count()) === 0);
await p.fill('#pform [name=ca_pem]', '');
await p.fill('#pform [name=password]', 'synthetic-only');
await p.click('#pform button[type=submit]');
await p.waitForFunction(() => /certificate problem/i.test(document.querySelector('#presult .ivm-warn')?.innerText || ''));
check('private CA required: certificate failure explained', /private CA/.test(await p.locator('#presult').innerText()));
// Correct test with the private CA.
await p.fill('#pform [name=ca_pem]', caPem);
await p.click('#pform button[type=submit]');
await p.waitForSelector('[data-pact=save]');
const preview = await p.locator('#presult').innerText();
check('preview shows distinct counts', /Total\s*3[\s\S]*Active\s*1[\s\S]*Online now\s*1[\s\S]*Disabled\s*1[\s\S]*Expired\s*1/.test(preview), preview.replace(/\s+/g, ' ').slice(0, 200));
check('preview marks unavailable fields as not reported', /On hold\s*—/.test(preview));
check('preview labels remote host source', /reported by 3X-UI about its own host/.test(preview));
await p.screenshot({ path: `${outDir}/panels-preview.png`, fullPage: true });
await p.click('[data-pact=save]');
await p.waitForSelector('.ivm-panel');
check('saved connection appears as connected', /Lab panel[\s\S]*Connected/.test(await p.locator('#panelConn').innerText()));
check('stored address masks the base path', (await p.locator('#panelConn').innerText()).includes('/…/') && !(await p.locator('#panelConn').innerText()).includes('x9k2'));
check('password field cleared after save', (await p.inputValue('#pform [name=password]')) === '');
const api = await p.request.get(base + '/api/v1/panels');
const body = await api.text();
check('API never returns credentials', !body.includes('synthetic-only') && !body.includes('x9k2'));
await p.screenshot({ path: `${outDir}/panels-connected.png`, fullPage: true });

// Requests that reached the panel are only the allowed reads.
const allowed = new Set(['POST login', 'GET panel/api/inbounds/list', 'POST panel/api/inbounds/onlines', 'GET panel/api/server/status']);
const bad = seen.filter((s) => !allowed.has(s.replace(BASE, '').replace(/^(\w+) \//, '$1 ')));
check('panel received only allowlisted operations', bad.length === 0, bad.join(', '));

// Home: service health and online count come from the panel.
await p.click('#bar nav [data-act="home"]');
await p.waitForFunction(() => /1\s*\/\s*1/.test(document.querySelector('#services')?.innerText || ''), null, { timeout: 15000 });
check('home service health counts the connected panel', true);

// Remove: local only.
await p.click('#bar nav [data-act="panels"]');
await p.waitForSelector('.ivm-panel');
p.once('dialog', (d) => d.accept());
const before = seen.length;
await p.click('.ivm-panel [data-pact=remove]');
await p.waitForFunction(() => !document.querySelector('.ivm-panel'));
check('remove deletes the local connection without contacting the panel', seen.length === before);
check('no page errors (CSP-clean)', errors.length === 0, errors.join(' | '));

for (const w of [390]) {
  await p.setViewportSize({ width: w, height: 860 });
  await p.waitForTimeout(300);
  const over = await p.evaluate(() => document.documentElement.scrollWidth > window.innerWidth + 1);
  check(`panels page: no horizontal overflow at ${w}px`, !over);
  await p.screenshot({ path: `${outDir}/panels-${w}.png`, fullPage: true });
}

await browser.close();
fake.close();
fs.rmSync(dir, { recursive: true, force: true });
fs.writeFileSync(`${outDir}/panels-results.json`, JSON.stringify({ base, browser: 'Chrome (Playwright, headless)', fake_panel: '3X-UI 2.x contract, synthetic data', results }, null, 2));
const failed = results.filter((r) => !r.ok);
console.log(`\n${results.length - failed.length}/${results.length} checks passed`);
process.exit(failed.length ? 1 : 0);
