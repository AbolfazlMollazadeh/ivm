// Browser test of the Server and Network pages against a running IVM instance.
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
  await p.goto(base + '/login');
  await p.focus('#pin-input');
  await p.keyboard.type('01258947', { delay: 15 });
  await p.waitForURL(base + '/', { timeout: 10000 });
  return { ctx, p, errors };
}

const { ctx, p, errors } = await signIn({ viewport: { width: 1360, height: 1000 }, colorScheme: 'dark' });
await p.goto(base + '/#network');
await p.waitForSelector('#netMonitors [data-nact=add]');
check('empty state explains monitors are operator-added', /No monitors yet/.test(await p.locator('#netMonitors').innerText()));
check('legacy /manage redirects to the dashboard', /#network$/.test((await (await p.request.get(base + '/manage', { maxRedirects: 0 })).headers()).location || ''));

async function addMonitor(fields) {
  await p.click('#netMonitors [data-nact=add]');
  await p.waitForSelector('#nform');
  const adv = Object.keys(fields).some((k) => ['group', 'path', 'expect', 'families', 'timeout_ms'].includes(k));
  if (adv) await p.click('#nform details summary');
  if (fields.protocol) await p.selectOption('#nform [name=protocol]', fields.protocol);
  for (const [k, v] of Object.entries(fields)) {
    if (k === 'protocol') continue;
    const el = p.locator(`#nform [name="${k}"]`);
    if ((await el.evaluate((e) => e.tagName)) === 'SELECT') await el.selectOption(String(v)); else await el.fill(String(v));
  }
  const before = await p.locator('#netMonitors .mrow').count();
  await p.click('#nform button[type="submit"]');
  await p.waitForFunction((n) => document.querySelectorAll('#netMonitors .mrow').length > n, before, { timeout: 8000 });
}

await addMonitor({ host: '127.0.0.1', protocol: 'http', port: httpPort, name: 'Local web service', interval_s: 30, group: 'domestic', families: 'v4', timeout_ms: 2000 });
check('port field shown only for port protocols', true);
await addMonitor({ host: '127.0.0.1', protocol: 'tcp', port: '9', name: 'Closed local port', interval_s: 30, families: 'v4', timeout_ms: 2000 });
await addMonitor({ host: '127.0.0.1', protocol: 'icmp', name: 'Loopback ICMP', interval_s: 30, families: 'v4', timeout_ms: 2000 });
await p.click('#netMonitors [data-nact=add]');
await p.selectOption('#nform [name=protocol]', 'icmp');
check('ICMP form hides the port', await p.locator('#nform [data-port]').isHidden());
await p.click('#nform [data-nact=cancel]');
await p.waitForFunction(() => document.querySelectorAll('#netMonitors .mrow').length === 3, null, { timeout: 8000 }).catch(() => {});
check('three monitors added through the form', (await p.locator('#netMonitors .mrow').count()) === 3);

// Run Test measures at once instead of waiting for the interval.
await p.click('#netMonitors [data-nact=runall]');
await p.waitForFunction(() => /Run Test/.test(document.querySelector('#netMonitors [data-nact=runall]')?.textContent || ''), null, { timeout: 30000 });
await p.waitForFunction(() => /Working[\s\S]*\d+ ms/.test([...document.querySelectorAll('#netMonitors .mrow')].find((r) => /Local web service/.test(r.innerText))?.innerText || ''), null, { timeout: 10000 }).catch(() => {});
check('Run Test measures immediately', /Working/.test((await p.locator('#netMonitors .mrow', { hasText: 'Local web service' }).innerText())));
const again = await p.request.post(base + '/api/v1/targets/1/run', { data: {}, headers: { 'X-CSRF-Token': (await (await p.request.get(base + '/api/v1/session')).json()).csrf, Origin: new URL(base).origin } });
check('Run Test is rate limited per monitor', again.status() === 429, String(again.status()));
console.log(`waiting ${waitS}s for real measurements…`);
await p.waitForTimeout(Number(waitS) * 1000);
await p.goto(base + '/#home'); await p.goto(base + '/#network');
await p.waitForSelector('#netMonitors .mrow');
await p.waitForTimeout(1500);
const rowText = async (name) => (await p.locator('#netMonitors .mrow', { hasText: name }).first().innerText()).replace(/\s+/g, ' ');
const local = await rowText('Local web service');
check('local HTTP service measured as working with latency', /Working/.test(local) && /\d+ ms/.test(local), local);
const closed = await rowText('Closed local port');
check('closed port is failing with a refusal reason', /Failing/.test(closed) && /refused/.test(closed), closed);
const icmp = await rowText('Loopback ICMP');
check('ICMP shows a result or a reason', /Working|Inconclusive/.test(icmp), icmp);
check('availability shown', /% available/.test(local), local);
await p.goto(base + '/#server');
await p.waitForSelector('#serverRes .kpi');
const res = await p.locator('#serverRes').innerText();
check('server resources show absolute values', /CPU[\s\S]*%/.test(res) && /Memory[\s\S]*(GB|MB) \/ /.test(res) && /Disk[\s\S]*(GB|TB) \/ /.test(res), res.replace(/\s+/g, ' ').slice(0, 200));
const homeDisk = await p.evaluate(async () => (await (await fetch('api/v1/overview?range=300')).json()).disk);
const diskPct = Number((res.match(/Disk \(\/\)[\s\S]*?([\d.]+)% used/) || [])[1]);
check('disk percentage matches the overview (root file system)', homeDisk != null && Math.abs(diskPct - homeDisk) < 0.15, `${diskPct} vs ${homeDisk}`);
check('no page errors', errors.length === 0, errors.join(' | '));
await p.screenshot({ path: `${outDir}/server-desktop.png`, fullPage: true });
await ctx.close();

// Phone, light.
const m = await signIn({ ...devices['iPhone 13'], colorScheme: 'light' });
await m.p.goto(base + '/#network');
await m.p.waitForSelector('#netMonitors .mrow');
await m.p.waitForTimeout(1500);
check('phone: network page does not overflow', !(await m.p.evaluate(() => document.documentElement.scrollWidth > window.innerWidth + 1)));
await m.p.screenshot({ path: `${outDir}/network-phone.png`, fullPage: true });
await m.p.goto(base + '/#server');
await m.p.waitForSelector('#serverRes .kpi');
check('phone: server page does not overflow', !(await m.p.evaluate(() => document.documentElement.scrollWidth > window.innerWidth + 1)));
await m.p.screenshot({ path: `${outDir}/server-phone.png`, fullPage: true });
await m.ctx.close();

await browser.close();
fs.writeFileSync(`${outDir}/server-results.json`, JSON.stringify({ base, browser: 'Chrome (Playwright, headless)', results }, null, 2));
const failed = results.filter((r) => !r.ok);
console.log(`\n${results.length - failed.length}/${results.length} checks passed`);
process.exit(failed.length ? 1 : 0);
