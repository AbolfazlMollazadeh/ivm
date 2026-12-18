// Browser test of the Server & Network page against a running IVM instance.
// Usage: node tests/browser/server.mjs <base-url> <evidence-dir> <local-http-port> [wait-seconds]
// The operator workflow is exercised through the real UI: sign in, add
// checks with the form (approval required), wait for real results, inspect.
import { createRequire } from 'node:module';
import fs from 'node:fs';
const require = createRequire(import.meta.url);
const { chromium, devices } = require('playwright'); // resolved via NODE_PATH

const [base, outDir, httpPort, waitS = '75'] = process.argv.slice(2);
fs.mkdirSync(outDir, { recursive: true });
const results = [];
const check = (name, ok, detail = '') => { results.push({ name, ok: !!ok, detail }); console.log(`${ok ? 'PASS' : 'FAIL'} ${name}${detail ? ' — ' + detail : ''}`); };
const browser = await chromium.launch({ channel: 'chrome', headless: true, args: ['--disable-background-networking', '--disable-component-update'] });

async function signIn(ctxOpts) {
  const ctx = await browser.newContext({ ignoreHTTPSErrors: true, ...ctxOpts });
  const p = await ctx.newPage();
  const errors = [];
  p.on('pageerror', (e) => errors.push(String(e)));
  p.on('console', (m) => { if (m.type() === 'error') errors.push(m.text()); });
  await p.goto(base + '/');
  await p.waitForSelector('#login-view:not([hidden])');
  await p.focus('#pin-input');
  await p.keyboard.type('012589', { delay: 15 });
  await p.waitForSelector('#app-view:not([hidden])', { timeout: 10000 });
  return { ctx, p, errors };
}

const { ctx, p, errors } = await signIn({ viewport: { width: 1360, height: 1000 }, colorScheme: 'dark' });
await p.click('#nav a[data-page="server"]');
await p.waitForSelector('#targets h2');
check('empty state explains no discovery', /never scans or discovers/.test(await p.locator('#targets').innerText()));

async function addTarget(fields) {
  await p.locator('#tg-add summary').click();
  for (const [k, v] of Object.entries(fields)) {
    const el = p.locator(`#tg-form [name="${k}"]`);
    if ((await el.evaluate((e) => e.tagName)) === 'SELECT') await el.selectOption(v); else await el.fill(String(v));
  }
}

// Without approval the server refuses.
await addTarget({ name: 'Local web service', group: 'domestic', protocol: 'http', host: '127.0.0.1', port: httpPort, interval_s: 15, timeout_ms: 3000, families: 'v4' });
await p.click('#tg-form button[type="submit"]');
await p.waitForFunction(() => /approval/.test(document.querySelector('#tg-status').textContent));
check('a target cannot be added without explicit approval', true);
// The browser logs the expected 400 refusal above as a console error.
errors.splice(0, errors.length, ...errors.filter((e) => !/status of 400/.test(e)));
await p.check('#tg-form [name="approved"]');
await p.click('#tg-form button[type="submit"]');
await p.waitForFunction(() => document.querySelectorAll('#targets tbody tr').length === 1, null, { timeout: 8000 });

const more = [
  { name: 'Closed local port', group: 'custom', protocol: 'tcp', host: '127.0.0.1', port: '9', interval_s: 15, timeout_ms: 2000, families: 'v4' },
  { name: 'Loopback ICMP', group: 'custom', protocol: 'icmp', host: '127.0.0.1', interval_s: 15, timeout_ms: 2000, families: 'v4' },
  { name: 'Public resolver (TCP 53)', group: 'international', protocol: 'tcp', host: '9.9.9.9', port: '53', interval_s: 15, timeout_ms: 3000, families: 'v4' },
  { name: 'Public HTTPS', group: 'international', protocol: 'https', host: 'example.com', interval_s: 15, timeout_ms: 4000, families: 'both' },
];
for (const t of more) {
  await addTarget(t);
  await p.check('#tg-form [name="approved"]');
  const before = await p.locator('#targets tbody tr').count();
  await p.click('#tg-form button[type="submit"]');
  await p.waitForFunction((n) => document.querySelectorAll('#targets tbody tr').length > n, before, { timeout: 8000 });
}
check('five targets added through the form', (await p.locator('#targets tbody tr').count()) === 6, 'six rows: one target has two families');

console.log(`waiting ${waitS}s for real measurements…`);
await p.waitForTimeout(Number(waitS) * 1000);
await p.click('#nav a[data-page="overview"]');
await p.click('#nav a[data-page="server"]');
await p.waitForSelector('#targets tbody tr');
await p.waitForTimeout(1500);

const rowText = async (name) => (await p.locator('#targets tbody tr', { hasText: name }).first().innerText());
const local = await rowText('Local web service');
check('local HTTP service measured ok with status', /ok/.test(local) && /HTTP 200|response/.test(local), local.replace(/\s+/g, ' '));
const closed = await rowText('Closed local port');
check('closed port is a refusal, not a timeout', /refused/.test(closed), closed.replace(/\s+/g, ' '));
const icmp = await rowText('Loopback ICMP');
check('ICMP without permission is unknown with a reason', /unknown|ok/.test(icmp) && /(icmp_not_permitted|icmp_socket_unavailable|rtt)/.test(icmp), icmp.replace(/\s+/g, ' '));
check('availability and coverage shown with denominators', /\d+\/\d+/.test(local), '');
const cpu = await p.locator('.panel', { hasText: 'CPU' }).first().innerText();
check('CPU card shows a real percentage', /%/.test(cpu), cpu.split('\n').slice(0, 2).join(' '));
check('history chart drawn from stored samples', (await p.locator('#ch-cpu svg polyline, #ch-cpu svg circle').count()) >= 1);
check('no page errors', errors.length === 0, errors.join(' | '));
await p.screenshot({ path: `${outDir}/server-desktop-dark-en.png`, fullPage: true });
await p.click('#nav a[data-page="overview"]');
await p.waitForSelector('#ov-extra .panel');
await p.waitForTimeout(500);
await p.screenshot({ path: `${outDir}/overview-with-checks-desktop-dark-en.png`, fullPage: true });
await ctx.close();

// Phone, Persian, light.
const m = await signIn({ ...devices['iPhone 13'], colorScheme: 'light' });
await m.p.click('[data-action="lang"]').catch(() => {});
await m.p.evaluate(() => { localStorage.setItem('ivm.lang', 'fa'); });
await m.p.reload();
await m.p.waitForSelector('#app-view:not([hidden])');
await m.p.click('#nav a[data-page="server"]');
await m.p.waitForSelector('#targets tbody tr');
await m.p.waitForTimeout(1500);
const overflow = await m.p.evaluate(() => document.documentElement.scrollWidth > window.innerWidth + 1);
check('phone: page itself does not overflow (tables scroll inside)', !overflow);
await m.p.screenshot({ path: `${outDir}/server-phone-light-fa.png`, fullPage: false });
await m.ctx.close();

await browser.close();
fs.writeFileSync(`${outDir}/server-results.json`, JSON.stringify({ base, browser: 'Chrome (Playwright, headless)', results }, null, 2));
const failed = results.filter((r) => !r.ok);
console.log(`\n${results.length - failed.length}/${results.length} checks passed`);
process.exit(failed.length ? 1 : 0);
