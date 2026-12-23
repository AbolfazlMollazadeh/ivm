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
const dest = https.createServer(tls, (req, res) => { if (req.url === '/up') { req.resume(); req.on('end', () => res.end('ok')); return; } if (req.url === '/down') { if (req.method === 'HEAD') return res.end(); res.end(Buffer.alloc(4e6)); return; } hits++; const n = new URL(req.url, 'https://x').searchParams.get('ivm-test') || ''; res.end(`ivm-ok ${n}`); });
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

await p.click('#side nav [data-act="subs"]');
await p.waitForSelector('#subsView [data-sact=add]');
const txt = () => p.locator('#subsView').innerText();
check('default destination is automatic', /Test destination\s*·?\s*Automatic/.test(await txt()));
// A local echo destination instead of the public default (no internet here).
await p.click('#subsView [data-sact=dest]');
await p.check('#dform [name=mode][value=custom]');
await p.fill('#dform [name=url]', `https://127.0.0.1:${dest.address().port}/probe`);
await p.click('#dform details summary');
await p.fill('#dform [name=marker]', 'ivm-ok');
await p.check('#dform [name=echo]');
await p.click('#dform button[type=submit]');
await p.waitForFunction(() => /Test destination\s*·?\s*Custom/.test(document.querySelector('#subsView')?.innerText || ''));
check('custom destination saved', true);
await p.click('#subsView [data-sact=add]');
check('add page has its own address', (await p.evaluate(() => location.hash)) === '#subs/add');
check('subscription link field is not a password field and shows an example', await p.evaluate(() => { const i = document.querySelector('#sform [name=url]'); return i.type !== 'password' && i.dataset.examples === 'https://sub.example.com/sub/your-token'; }));
hits = 0;
await p.fill('#sform [name=url]', feedUrl);
await p.click('#sform button[type=submit]');
// Import → automatic test → result, each stated separately.
await p.waitForFunction(() => /Subscription imported/.test(document.querySelector('#subsView')?.innerText || ''), null, { timeout: 30000 });
const imp = await txt();
check('"Subscription imported" with count and unreadable lines', /Subscription imported\s*2 configurations · 1 line\(s\) unreadable/.test(imp), imp.slice(0, 300));
check('automatic test starts after import', /Testing \d of 2/.test(imp) || /working/.test(imp));
await p.waitForFunction(() => { const t = document.querySelector('#subsView')?.innerText || ''; return /configurations? working/.test(t) && !/Testing \d+ of \d+/.test(t); }, null, { timeout: 60000 });
const done = await txt();
check('result banner: 1 working · 1 failed with a next action', /1 configuration working\s*· 1 failed/.test(done) && /Show failed/.test(done), done.slice(0, 400));
const cards = p.locator('#subsView .cgrid .ccard2');
check('two cards on the board', (await cards.count()) === 2);
const listText = await p.locator('#subsView .cgrid').innerText();
check('original configuration names shown, no secrets', /Customer-A/.test(listText) && /Customer-B/.test(listText) && !/SECRET|synthetic|127\.0\.0\.1/.test(listText), listText);
const a = await cards.filter({ hasText: 'Customer-A' }).innerText(), b = await cards.filter({ hasText: 'Customer-B' }).innerText();
check('working configuration verified end to end (latency in ms)', /Working/.test(a) && /\d+\s*ms/.test(a) && hits >= 1, `destination hits ${hits}; ${a.replace(/\n/g, ' ')}`);
check('broken configuration shown as failed', /Offline/.test(b) && /(No connection|Timeout|Failed)/.test(b), b.replace(/\n/g, ' '));
check('uptime label never claims 100% after one test', /Uptime 24h\s*—/.test(a), a.replace(/\n/g, ' '));
// Config page.
await cards.filter({ hasText: 'Customer-A' }).click();
await p.waitForSelector('#cChart svg', { timeout: 10000 });
check('config page has a deep link', /^#subs\/config\/[0-9a-f]{16}$/.test(await p.evaluate(() => location.hash)));
const cp = await txt();
check('config page: latency, P95, availability, last success, longest outage', /Latency/.test(cp) && /P95/.test(cp) && /Availability/.test(cp) && /Last success/.test(cp) && /Longest outage/.test(cp));
check('change test destination sits below the summary', await p.evaluate(() => { const h = document.querySelector('#cfgPage .headline'), d = document.querySelector('#cfgPage .destline'); return !!(h && d && (h.compareDocumentPosition(d) & Node.DOCUMENT_POSITION_FOLLOWING)); }));
await p.click('#subsView details.ivm-more summary');
await p.waitForFunction(() => document.querySelector('#subsView').innerText.includes('Transport'), null, { timeout: 3000 });
check('certificate-not-verified flag shown for insecure configuration', /does not verify the server certificate/.test(await txt()));
await p.click('#subsView [data-sact=range][data-v="7d"]');
check('range kept in the address', /r=7d/.test(await p.evaluate(() => location.hash)));
await p.reload();
await p.waitForSelector('#cChart svg', { timeout: 10000 });
check('config page restored after reload', /\[?7D/.test(await p.locator('#subsView [data-sact=range][aria-pressed=true]').innerText()));
await p.goBack();
await p.waitForSelector('#subsView .cgrid', { timeout: 10000 });
check('Back returns to the board', (await p.evaluate(() => location.hash)) === '#subs');
// Filters persist, collapsed by default.
check('filters collapsed by default', (await p.locator('#subsView .filters').count()) === 0);
await p.click('#subsView [data-sact=filters]');
await p.selectOption('#subsView .filters [name=st]', 'failed');
{ const g = await p.locator('#subsView .cgrid').textContent(); check('state filter', (await cards.count()) === 1 && /Customer-B/.test(g), g.replace(/\n/g, ' ')); }
await p.reload(); await p.waitForSelector('#subsView .cgrid .ccard2');
check('filter kept after reload', (await cards.count()) === 1);
await p.click('#subsView [data-sact=clearf]');
const api = await (await p.request.get(base + '/api/v1/subscriptions')).text();
check('API never returns feed URL or credentials', !/SECRET123|synthetic-trojan/.test(api));
await p.screenshot({ path: `${outDir}/subs-1280.png`, fullPage: true });
// Home shows configuration health.
await p.click('#side nav [data-act="home"]');
await p.waitForFunction(() => /1\s*(of|\/)\s*2/.test(document.querySelector('#ovServices')?.innerText || ''), null, { timeout: 20000 });
check('home service health counts verified configurations', true);
// Broken feed keeps membership; feed health is separate.
feedLines.length = 0;
await p.click('#side nav [data-act="subs"]');
await p.waitForSelector('#subsView [data-sact=sources]');
await p.click('#subsView [data-sact=sources]');
await p.click('#subsView [data-sact=feed]');
await p.waitForSelector('#subsView [data-sact=refresh]');
await p.click('#subsView [data-sact=refresh]');
await p.waitForFunction(() => /Refresh failing/.test(document.querySelector('#subsView')?.innerText || ''), null, { timeout: 20000 });
await p.waitForFunction(() => /Failed refreshes/.test(document.querySelector('#subsView').innerText), null, { timeout: 12000 }).catch(() => {});
check('feed page: failure explained, last valid list kept', /Showing the last valid list/.test(await txt()) && /Failed refreshes/.test(await txt()), (await txt()).slice(0, 600));
await p.click('#subsView [data-sact=go][data-v=board]');
await p.waitForSelector('#subsView .cgrid .ccard2');
await p.waitForFunction(() => document.querySelectorAll('#subsView .cgrid .ccard2').length === 2, null, { timeout: 5000 }).catch(() => {});
check('empty feed keeps the previous configurations, not marked offline', (await cards.count()) === 2 && /Working/.test(await cards.filter({ hasText: 'Customer-A' }).textContent()));
// Quality benchmark: manual, with the expected traffic shown first.
const cid = (await (await p.request.get(base + '/api/v1/subscriptions')).json()).subscriptions[0].configs.find((c) => /Customer-A/.test(c.config.name || c.config.label)).config.id;
await p.goto(`${base}/#subs/config/${cid}`); await p.evaluate((h) => { location.hash = h; }, `#subs/config/${cid}`);
await p.waitForSelector('#cfgBench [data-ins=bench]', { timeout: 15000 });
check('no benchmark runs by itself', /No benchmark has run yet/.test(await p.locator('#cfgBench').innerText()) && /Repeat\s*Off/.test(await p.locator('#cfgBench').innerText()));
await p.click('#cfgBench [data-ins=bench]'); await p.waitForSelector('#benchForm');
check('the expected traffic is stated before the start', /Expected traffic: up to 25 MB/.test(await p.locator('#benchForm').innerText()));
const du = `https://127.0.0.1:${dest.address().port}`;
await p.fill('#benchForm [name=download]', 'http://127.0.0.1/down'); await p.click('#benchForm [type=submit]');
await p.waitForFunction(() => document.querySelector('#insErr').textContent.length > 5);
check('plain HTTP is refused', true);
await p.fill('#benchForm [name=download]', du + '/down'); await p.fill('#benchForm [name=upload]', du + '/up'); await p.click('#benchForm [type=submit]');
await p.waitForSelector('#insReport .dsum', { timeout: 60000 });
const br = await p.locator('#insReport').innerText();
check('a benchmark measures both directions through the tunnel', /Every connection worked/.test(br) && /5 of 5/.test(br) && (br.match(/[\d.]+ Mbps/g) || []).length === 2, br.replace(/\n/g, ' '));
await p.screenshot({ path: `${outDir}/benchmark.png` });
await p.keyboard.press('Escape');
await p.waitForSelector('#cfgBench [data-ins=report]');
await p.click('#cfgBench [data-ins=bplan]'); await p.waitForSelector('#benchForm[data-plan="1"]');
await p.fill('#benchForm [name=download]', 'https://speed.cloudflare.com/__down?bytes=50000000'); await p.fill('#benchForm [name=upload]', 'https://speed.cloudflare.com/__up'); await p.click('#benchForm [type=submit]');
await p.waitForFunction(() => /Every 24 h/.test(document.querySelector('#cfgBench').innerText));
await p.click('#cfgBench [data-ins=bplan]'); await p.click('[data-ins=bstop]');
await p.waitForFunction(() => /Repeat\s*Off/.test(document.querySelector('#cfgBench').innerText));
check('repeating can be switched on and off', true);
await p.screenshot({ path: `${outDir}/benchmark-card.png`, fullPage: true });
await p.evaluate(() => { location.hash = '#subs'; });
// Pasted import: sing-box JSON, recognized automatically, nothing fetched.
await p.click('#subsView [data-sact=add]');
await p.click('#sform label:has(input[value=paste])');
check('paste mode shows the text area and hides the URL', await p.locator('#sform [name=content]').isVisible() && await p.locator('#sform [name=url]').isHidden());
await p.fill('#sform [name=name]', 'Pasted');
await p.fill('#sform [name=content]', JSON.stringify({ outbounds: [{ type: 'trojan', tag: 'Paste-1', server: 't.example.com', server_port: 443, password: 'synthetic-paste' }, { type: 'direct' }] }));
await p.click('#sform button[type=submit]');
await p.waitForFunction(() => /Subscription imported/.test(document.querySelector('#subsView')?.innerText || ''), null, { timeout: 20000 });
check('pasted sing-box JSON imported', /Subscription imported\s*1 configuration\b/.test(await txt()));
check('pasted credentials never returned', !(await (await p.request.get(base + '/api/v1/subscriptions')).text()).includes('synthetic-paste'));
check('no page errors (CSP-clean)', errors.length === 0, errors.join(' | '));
for (const w of [390, 375, 430]) {
  await p.setViewportSize({ width: w, height: 860 });
  await p.waitForTimeout(300);
  check(`${w}px: no horizontal overflow`, !(await p.evaluate(() => document.documentElement.scrollWidth > window.innerWidth + 1)));
  check(`${w}px: two equal cards per row, odd card left`, await p.evaluate(() => { const c = [...document.querySelectorAll('#subsView .cgrid .ccard2')].map((e) => e.getBoundingClientRect()); return c.length === 3 && Math.abs(c[0].top - c[1].top) < 1 && Math.abs(c[0].width - c[1].width) < 1 && c[2].top > c[0].top && Math.abs(c[2].left - c[0].left) < 1; }));
}
await p.screenshot({ path: `${outDir}/subs-390.png`, fullPage: true });

await browser.close();
srv.kill('SIGKILL'); dest.close(); feed.close();
fs.rmSync(dir, { recursive: true, force: true });
fs.writeFileSync(`${outDir}/subs-results.json`, JSON.stringify({ base, browser: 'Chrome (Playwright, headless)', engine: 'shoes 0.3.2 (server and worker)', results }, null, 2));
const failed = results.filter((r) => !r.ok);
console.log(`\n${results.length - failed.length}/${results.length} checks passed`);
process.exit(failed.length ? 1 : 0);
