// End-to-end subscription monitoring through the real UI.
// A local HTTPS feed lists one working Trojan configuration (served by an
// independent shoes server) and one broken one; the destination echoes the
// test nonce. Synthetic credentials only.
// Usage: node tests/browser/subs.mjs <base-url> <evidence-dir> <ca-pem> <cert> <key> <shoes>
// IVM must run with SSL_CERT_FILE containing <ca-pem> and IVM_SHOES=<shoes>.
import { createRequire } from 'node:module';
import fs from 'node:fs';
import https from 'node:https';
import os from 'node:os';
import path from 'node:path';
import { spawn } from 'node:child_process';
import net from 'node:net';
import { signIn } from './signin.mjs';
const require = createRequire(import.meta.url);
const { chromium } = require('playwright');

const [base, outDir, caFile, certFile, keyFile, shoes] = process.argv.slice(2);
fs.mkdirSync(outDir, { recursive: true });
const results = [];
const check = (name, ok, detail = '') => { results.push({ name, ok: !!ok, detail }); console.log(`${ok ? 'PASS' : 'FAIL'} ${name}${detail ? ' — ' + detail : ''}`); };
const tls = { key: fs.readFileSync(keyFile), cert: fs.readFileSync(certFile) };
const freePort = () => new Promise((r) => { const s = net.createServer(); s.listen(0, '127.0.0.1', () => { const p = s.address().port; s.close(() => r(p)); }); });

// Destination: echoes the nonce.
let hits = 0;
const dest = https.createServer(tls, (req, res) => { hits++; const n = new URL(req.url, 'https://x').searchParams.get('ivm-test') || ''; res.end(`ivm-ok ${n}`); });
await new Promise((r) => dest.listen(0, '127.0.0.1', r));
// Independent proxy server.
const trojanPort = await freePort();
const dead = await freePort();
const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'ivm-e2e-'));
fs.writeFileSync(path.join(dir, 's.json'), JSON.stringify([{ address: `127.0.0.1:${trojanPort}`, protocol: { type: 'tls', default_tls_target: { cert: certFile, key: keyFile, protocol: { type: 'trojan', password: 'synthetic-trojan' } } } }]));
const srv = spawn(shoes, ['--no-reload', '-t', '1', path.join(dir, 's.json')], { stdio: 'ignore' });
await new Promise((r) => setTimeout(r, 800));
// Feed (base64, as most panels serve it).
const feedLines = [
  `trojan://synthetic-trojan@127.0.0.1:${trojanPort}?sni=127.0.0.1&allowInsecure=1#Customer-A`,
  `trojan://synthetic-trojan@127.0.0.1:${dead}?sni=127.0.0.1#Customer-B`,
  'not a configuration',
];
const feed = https.createServer(tls, (req, res) => { res.end(Buffer.from(feedLines.join('\n')).toString('base64')); });
await new Promise((r) => feed.listen(0, '127.0.0.1', r));
const feedUrl = `https://127.0.0.1:${feed.address().port}/sub/token-SECRET123`;

const browser = await chromium.launch({ channel: 'chrome', headless: true, args: ['--disable-background-networking', '--disable-component-update'] });
const ctx = await browser.newContext({ ignoreHTTPSErrors: true, viewport: { width: 1280, height: 900 }, colorScheme: 'dark' });
const p = await ctx.newPage();
const errors = [];
p.on('pageerror', (e) => errors.push(String(e)));
await p.goto(base + '/login');
await signIn(p, base);
// Owner approves loopback as an internal range (API, same session).
const csrf = (await (await p.request.get(base + '/api/v1/session')).json()).csrf;
const post = (u, d) => p.request.post(base + u, { data: d, headers: { 'X-CSRF-Token': csrf, Origin: new URL(base).origin } });
check('owner-approved internal range accepted', (await post('/api/v1/settings/internal-ranges', { cidrs: ['127.0.0.0/8'], approve: true })).status() === 200);

const page = async () => (await p.locator('#page').innerText()).replace(/\s+/g, ' ');
const row = (n) => p.locator('.t-subs .tb .tr', { hasText: n });
const rows = () => p.locator('.t-subs .tb .tr').count();
const feedApi = async () => (await p.request.get(base + '/api/v1/subscriptions')).text();
// A local echo destination instead of the public default (no internet here).
await p.click('#side a[href="#settings"]');
await p.waitForFunction(() => /Automatic/.test(document.querySelector('[data-set=dest]')?.textContent || ''));
check('default destination is automatic', true);
await p.click('details[data-k=adv] summary'); await p.click('[data-set=dest]');
check('the test destination states what is sent', /one small HTTPS request/.test(await p.locator('#sheet').innerText()) && /No subscription link, credential or configuration data is sent/.test(await p.locator('#sheet').innerText()));
await p.selectOption('[data-setf=dest] [name=mode]', 'custom');
await p.fill('[data-setf=dest] [name=url]', 'http://127.0.0.1/probe');
await p.click('[data-setf=dest] [type=submit]');
await p.waitForSelector('#setRes .notice');
check('a plain HTTP destination is refused', /https/i.test(await p.locator('#setRes').innerText()), await p.locator('#setRes').innerText());
await p.fill('[data-setf=dest] [name=url]', `https://127.0.0.1:${dest.address().port}/probe`);
await p.fill('[data-setf=dest] [name=marker]', 'ivm-ok');
await p.click('[data-setf=dest] [type=submit]');
await p.waitForFunction(() => !document.querySelector('#sheet').open && /Custom/.test(document.querySelector('[data-set=dest]')?.textContent || ''));
check('custom destination saved', true);
await p.click('#side a[href="#subs"]');
await p.waitForSelector('#page [data-sub=add]');
await p.click('#page [data-sub=add]');
check('subscription link field is not a password field and shows an example', await p.evaluate(() => { const i = document.querySelector('#sform [name=url]'); return i.type !== 'password' && i.placeholder === 'https://sub.example.com/sub/your-token'; }));
await p.fill('#sform [name=url]', `https://127.0.0.1:${dead}/sub/token-SECRET123`);
await p.click('#sform [type=submit]');
await p.waitForSelector('#sresult .notice', { timeout: 30000 });
check('a link that does not answer is explained and not saved', /Nothing was saved/.test(await p.locator('#sresult').innerText()) && !/SECRET123/.test(await p.locator('#sresult').innerText()) && JSON.parse(await feedApi()).subscriptions.length === 0);
hits = 0;
await p.fill('#sform [name=url]', feedUrl);
await p.click('#sform [type=submit]');
// Import → automatic test → result, each stated separately.
await p.waitForFunction(() => /imported/.test(document.querySelector('#toast')?.innerText || ''), null, { timeout: 30000 });
check('import states count and unreadable lines', /2 configurations imported, 1 unreadable/.test(await p.locator('#toast').innerText()), await p.locator('#toast').innerText());
await p.waitForFunction(() => { const t = document.querySelector('.t-subs .tb')?.innerText || ''; return /Working/.test(t) && /Failing/.test(t) && !/Checking|Checked \d+ of/.test(document.querySelector('#page').innerText); }, null, { timeout: 60000 });
check('two rows, the broken one first', (await rows()) === 2 && /Customer-B/.test(await p.locator('.t-subs .tb .tr').first().innerText()));
const listText = await p.locator('.t-subs .tb').innerText();
check('original configuration names shown, no secrets', /Customer-A/.test(listText) && /Customer-B/.test(listText) && !/SECRET|synthetic|127\.0\.0\.1/.test(listText), listText);
const a = (await row('Customer-A').innerText()).replace(/\s+/g, ' '), b = (await row('Customer-B').innerText()).replace(/\s+/g, ' ');
check('working configuration verified end to end: protocol, latency, last success', /Trojan/.test(a) && /Working/.test(a) && /\d+ ms/.test(a) && /(ago|just now)/.test(a) && hits >= 1, `destination hits ${hits}; ${a}`);
check('broken configuration names its problem', /Failing — —/.test(b) && /Connection refused|Server not reachable/.test(b) && !/ ms/.test(b), b);
// Config page.
await row('Customer-A').locator('a').click();
await p.waitForSelector('#cfgState', { timeout: 10000 });
await p.waitForFunction(() => !document.querySelector('#page .skel'));
check('config page has a deep link', /^#subs\/config\/[0-9a-f]{16}$/.test(await p.evaluate(() => location.hash)));
const cp = await page();
check('config page: state, latency, availability, failures, outages', /This configuration works/.test(cp) && /Now \d+ ms/.test(cp) && /Average \d+ ms/.test(cp) && /Failed tests 0/.test(cp) && /Outages/.test(cp), cp.slice(0, 400));
check('availability never claims 100% after one test', /Successful tests —/.test(cp), cp);
check('certificate-not-verified flag shown for insecure configuration', /certificate check is off/.test(cp));
await p.click('[data-range="7D"]');
await p.waitForSelector('[data-range="7D"][aria-pressed=true]');
await p.reload(); await p.waitForSelector('#cfgState', { timeout: 10000 });
check('config page restored after reload', /Customer-A/.test(await page()));
await p.goto(base + '/#subs'); await p.waitForSelector('.t-subs .tb .tr');
// The broken one: root cause.
await row('Customer-B').locator('a').click(); await p.waitForSelector('#page [data-diag=config]');
await p.click('#page [data-diag=config]');
await p.waitForSelector('#diag [data-diag-again]', { timeout: 100000 });
await p.click('#diag details.more > summary').catch(() => {});
const dg = (await p.locator('#diag').innerText()).replace(/\s+/g, ' ');
check('Diagnose finds the first failing step of a configuration', /Most likely cause/.test(dg) && /Fails here/.test(dg) && /Not reached/.test(dg) && /What to do/.test(dg) && /refused|port/i.test(dg), dg.slice(0, 900));
check('the report shows no credential', !/synthetic-trojan|SECRET123/.test(dg));
await p.screenshot({ path: `${outDir}/diagnose-config.png` });
await p.click('#sheet [data-act=close] >> nth=0');
await p.goBack(); await p.waitForSelector('.t-subs .tb .tr');
// Search and status.
await p.selectOption('#subCat', 'problem');
check('state filter', (await rows()) === 1 && /Customer-B/.test(await p.locator('.t-subs .tb').innerText()));
await p.fill('#subQ', 'customer-a'); check('an empty result can be cleared', /No configuration matches/.test(await page()));
await p.click('#page [data-sub=clear]'); check('Show all resets both', (await rows()) === 2 && (await p.inputValue('#subQ')) === '');
const api = await feedApi();
check('API never returns feed URL or credentials', !/SECRET123|synthetic-trojan/.test(api));
await p.screenshot({ path: `${outDir}/subs-1280.png`, fullPage: true });
// Overview counts the configurations.
await p.click('#side a[href="#home"]');
await p.waitForFunction(() => /VPN configurations[\s\S]*1 \/ 2/.test(document.querySelector('#avail')?.innerText || ''), null, { timeout: 20000 });
check('Overview counts verified configurations', /1 not working/.test(await p.locator('#avail').innerText()));
// Broken feed keeps membership; feed health is separate.
feedLines.length = 0;
await p.click('#side a[href="#subs"]');
await p.click('#page [data-sub=links]');
await p.click('#sheet a[href^="#subs/feed/"]');
await p.waitForSelector('#page [data-sub=refresh]');
check('the link page shows neither the address nor the token of the link', /Subscription link/.test(await page()) && !/SECRET123|127\.0\.0\.1/.test(await page()), (await page()).slice(0, 200));
await p.click('#page [data-sub=refresh]');
await p.waitForFunction(() => /Refresh failing/.test(document.querySelector('#page')?.innerText || '') && /Failed refreshes/.test(document.querySelector('#page').innerText), null, { timeout: 20000 });
check('feed page: failure explained, last valid list kept', /stays in place and is still tested/.test(await page()), (await page()).slice(0, 600));
await p.click('.backlink');
await p.waitForSelector('.t-subs .tb .tr');
check('a broken link keeps the previous configurations and says so', (await rows()) === 2 && /Working/.test(await row('Customer-A').innerText()) && /cannot be refreshed/.test(await page()));
// Pasted import: sing-box JSON, recognized automatically, nothing fetched.
await p.click('#page [data-sub=add]');
await p.click('#sform [data-src=paste]');
check('paste mode shows the text area and hides the URL', await p.locator('#sform [name=content]').isVisible() && await p.locator('#sform [name=url]').isHidden());
await p.fill('#sform [name=name]', 'Pasted');
await p.fill('#sform [name=content]', JSON.stringify({ outbounds: [{ type: 'trojan', tag: 'Paste-1', server: 't.example.com', server_port: 443, password: 'synthetic-paste' }, { type: 'direct' }] }));
await p.click('#sform [type=submit]');
await row('Pasted').waitFor({ timeout: 20000 });
check('pasted sing-box JSON imported', (await rows()) === 3 && /Pasted/.test(await row('Pasted').innerText()));
check('pasted credentials never returned', !(await feedApi()).includes('synthetic-paste'));
await p.waitForFunction(() => !/Checked \d+ of/.test(document.querySelector('#page').innerText), null, { timeout: 60000 });
check('no page errors (CSP-clean)', errors.length === 0, errors.join(' | '));
for (const w of [390, 375, 430]) {
  await p.setViewportSize({ width: w, height: 860 });
  await p.waitForTimeout(300);
  check(`${w}px: no horizontal overflow`, !(await p.evaluate(() => document.documentElement.scrollWidth > window.innerWidth + 1)));
  check(`${w}px: one row below the other, all inside the screen`, await p.evaluate(() => { const c = [...document.querySelectorAll('.t-subs .tb .tr')].map((e) => e.getBoundingClientRect()); return c.length === 3 && c[1].top >= c[0].bottom - 1 && c[2].top >= c[1].bottom - 1 && c.every((r) => r.left >= 0 && r.right <= innerWidth); }));
}
await p.screenshot({ path: `${outDir}/subs-390.png`, fullPage: true });

await browser.close();
srv.kill('SIGKILL'); dest.close(); feed.close();
fs.rmSync(dir, { recursive: true, force: true });
fs.writeFileSync(`${outDir}/subs-results.json`, JSON.stringify({ base, browser: 'Chrome (Playwright, headless)', engine: 'shoes 0.3.2 (server and worker)', results }, null, 2));
const failed = results.filter((r) => !r.ok);
console.log(`\n${results.length - failed.length}/${results.length} checks passed`);
process.exit(failed.length ? 1 : 0);
