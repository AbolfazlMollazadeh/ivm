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
await p.focus('#pin-input');
await p.keyboard.type('01258947', { delay: 15 });
await p.waitForURL(base + '/', { timeout: 10000 });
// Owner approves loopback as an internal range (API, same session).
const csrf = (await (await p.request.get(base + '/api/v1/session')).json()).csrf;
const post = (u, d) => p.request.post(base + u, { data: d, headers: { 'X-CSRF-Token': csrf, Origin: new URL(base).origin } });
check('owner-approved internal range accepted', (await post('/api/v1/settings/internal-ranges', { cidrs: ['127.0.0.0/8'], approve: true })).status() === 200);

await p.click('#bar nav [data-act="subs"]');
await p.waitForSelector('#subsView [data-sact=add]');
check('default destination is automatic', /Test destination:\s*Automatic/.test(await p.locator('#subsView').innerText()));
await p.click('#subsView [data-sact=add]');
// A local echo destination instead of the public default (no internet here).
await p.fill('#sform [name=url]', feedUrl);
await p.click('#sform button[type=submit]');
await p.waitForFunction(() => /Added|could not|failed/i.test(document.querySelector('#sresult')?.innerText || ''), null, { timeout: 30000 });
const added = await p.locator('#sresult').innerText();
check('feed fetched and parsed (2 configurations, 1 unparsed line)', /2 configuration\(s\) \(base64\)[\s\S]*1 line\(s\) could not be parsed/.test(added), added);
await p.waitForSelector('#subsView .ccard');
const listText = await p.locator('#subsView .clist').innerText();
check('original configuration names shown, no secrets', /Customer-A/.test(listText) && /Customer-B/.test(listText) && !/SECRET|synthetic|127\.0\.0\.1/.test(listText), listText);
// Switch to a custom (local) destination, then test everything.
await p.click('#subsView [data-sact=dest]');
await p.check('#dform [name=mode][value=custom]');
await p.fill('#dform [name=url]', `https://127.0.0.1:${dest.address().port}/probe`);
await p.click('#dform details summary');
await p.fill('#dform [name=marker]', 'ivm-ok');
await p.check('#dform [name=echo]');
await p.click('#dform button[type=submit]');
await p.waitForFunction(() => /Test destination:\s*Custom/.test(document.querySelector('#subsView')?.innerText || ''));
check('custom destination saved', true);
hits = 0;
await p.click('#subsView [data-sact=testall]');
await p.waitForFunction(() => { const t = document.querySelector('#subsView .clist')?.innerText || ''; return /Working/.test(t) && /Connection failed|Timeout|Authentication failed|No traffic/.test(t) && !/Testing/.test(t); }, null, { timeout: 60000 });
const after = await p.locator('#subsView .clist').innerText();
check('working configuration verified end to end', /Customer-A[\s\S]*Working/.test(after) && hits >= 1, `destination hits ${hits}`);
check('broken configuration shown as failed', /Customer-B[\s\S]*(Connection failed|Timeout)/.test(after), after);
await p.locator('#subsView .ccard', { hasText: 'Customer-A' }).locator('[data-sact=open]').click();
check('certificate-not-verified flag shown for insecure configuration', /does not verify the server certificate/.test(await p.locator('#subsView .cdetail').innerText()));
await p.selectOption('#subsView .filters [name=st]', 'failed');
check('state filter', (await p.locator('#subsView .ccard').count()) === 1 && /Customer-B/.test(await p.locator('#subsView .clist').innerText()));
await p.selectOption('#subsView .filters [name=st]', '');
const api = await (await p.request.get(base + '/api/v1/subscriptions')).text();
check('API never returns feed URL or credentials', !/SECRET123|synthetic-trojan/.test(api));
await p.screenshot({ path: `${outDir}/subs-1280.png`, fullPage: true });
// Home shows configuration health.
await p.click('#bar nav [data-act="home"]');
await p.waitForFunction(() => /1\s*\/\s*2/.test(document.querySelector('#services')?.innerText || ''), null, { timeout: 20000 });
check('home service health counts verified configurations', true);
// Broken feed keeps membership.
feedLines.length = 0;
await p.click('#bar nav [data-act="subs"]');
await p.waitForSelector('#subsView [data-sact=refresh]');
p.once('dialog', (d) => d.accept());
await p.click('#subsView [data-sact=refresh]');
await p.waitForFunction(() => /Refresh failing/.test(document.querySelector('#subsView')?.innerText || ''), null, { timeout: 20000 });
check('empty feed keeps the previous configurations', (await p.locator('#subsView .ccard').count()) === 2);
// Pasted import: sing-box JSON, recognized automatically, nothing fetched.
await p.click('#subsView [data-sact=add]');
await p.check('#sform [name=src][value=paste]');
check('paste mode shows the text area and hides the URL', await p.locator('#sform [name=content]').isVisible() && await p.locator('#sform [name=url]').isHidden());
await p.fill('#sform [name=name]', 'Pasted');
await p.fill('#sform [name=content]', JSON.stringify({ outbounds: [{ type: 'trojan', tag: 'Paste-1', server: 't.example.com', server_port: 443, password: 'synthetic-paste' }, { type: 'direct' }] }));
await p.click('#sform button[type=submit]');
await p.waitForFunction(() => /Added|could not|failed|invalid/i.test(document.querySelector('#sresult')?.innerText || ''), null, { timeout: 20000 });
check('pasted sing-box JSON imported', /1 configuration\(s\) \(sing-box-json\)/.test(await p.locator('#sresult').innerText()), await p.locator('#sresult').innerText());
check('pasted credentials never returned', !(await (await p.request.get(base + '/api/v1/subscriptions')).text()).includes('synthetic-paste'));
check('no page errors (CSP-clean)', errors.length === 0, errors.join(' | '));
await p.setViewportSize({ width: 390, height: 860 });
await p.waitForTimeout(300);
check('subscriptions page: no horizontal page overflow at 390px', !(await p.evaluate(() => document.documentElement.scrollWidth > window.innerWidth + 1)));
await p.screenshot({ path: `${outDir}/subs-390.png`, fullPage: true });

await browser.close();
srv.kill('SIGKILL'); dest.close(); feed.close();
fs.rmSync(dir, { recursive: true, force: true });
fs.writeFileSync(`${outDir}/subs-results.json`, JSON.stringify({ base, browser: 'Chrome (Playwright, headless)', engine: 'shoes 0.3.2 (server and worker)', results }, null, 2));
const failed = results.filter((r) => !r.ok);
console.log(`\n${results.length - failed.length}/${results.length} checks passed`);
process.exit(failed.length ? 1 : 0);
