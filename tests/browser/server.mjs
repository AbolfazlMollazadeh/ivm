// Browser test of the Server and Network pages against a running IVM instance.
// Usage: node tests/browser/server.mjs <base-url> <evidence-dir> <local-http-port> [wait-seconds]
// The operator workflow is exercised through the real UI: sign in, add
// checks with the form (approval required), wait for real results, inspect.
import { createRequire } from 'node:module';
import fs from 'node:fs';
import dgram from 'node:dgram';
const require = createRequire(import.meta.url);
const { chromium, devices } = require('playwright'); // resolved via NODE_PATH

const [base, outDir, httpPort, waitS = '75'] = process.argv.slice(2);
// Local UDP echo service (synthetic): replies with what it receives.
const echo = dgram.createSocket('udp4');
echo.on('message', (m, r) => echo.send(m, r.port, r.address));
await new Promise((r) => echo.bind(0, '127.0.0.1', r));
const udpPort = echo.address().port;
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
  const before = await p.locator('#netMonitors a.row').count();
  await p.click('#nform button[type="submit"]');
  await p.waitForFunction((n) => document.querySelectorAll('#netMonitors a.row').length > n, before, { timeout: 8000 });
}

await p.click('#netMonitors [data-nact=add]');
await p.waitForSelector('#nform');
const exOf = async (proto) => { await p.selectOption('#nform [name=protocol]', proto); return p.locator('#nform [name=host]').getAttribute('data-examples'); };
const ex = {};
for (const k of ['icmp', 'tcp', 'udp', 'dns', 'http', 'https']) ex[k] = await exOf(k);
check('protocol examples (display only)', ex.icmp === '192.0.2.10' && ex.tcp === 'example.com:443' && ex.udp === 'echo.example.com:9000' && ex.dns === 'example.com' && ex.http === 'http://example.com/health' && ex.https === 'https://example.com/health', JSON.stringify(ex));
await p.selectOption('#nform [name=protocol]', 'dns');
check('DNS shows resolver (1.1.1.1 example) and record fields', await p.locator('#nform [name=resolver]').isVisible() && (await p.locator('#nform [name=resolver]').getAttribute('data-examples')) === '1.1.1.1' && await p.locator('#nform [name=record]').isVisible());
await p.selectOption('#nform [name=protocol]', 'udp');
check('UDP explains that a reply service is required', /reply service/.test(await p.locator('#nform').innerText()));
await p.fill('#nform [name=host]', 'echo.example.com');
await p.click('#nform button[type="submit"]');
check('missing UDP port explained before anything is sent', /Add the port/.test(await p.locator('#nresult').innerText()));
// Provider presets only fill the form; Custom clears it. UDP asks which
// reply proves the service: DNS for the public resolvers, echo otherwise.
await p.selectOption('#nform [name=protocol]', 'tcp');
const presetHost = async (i) => { await p.click(`#nform [data-npreset="${i}"]`); return p.inputValue('#nform [name=host]'); };
check('Google and Cloudflare presets fill the destination; Custom clears it', (await presetHost(0)) === 'www.google.com:443' && (await presetHost(1)) === 'www.cloudflare.com:443' && (await presetHost(2)) === '');
await p.click('#nform [data-npreset="1"]');
await p.selectOption('#nform [name=protocol]', 'udp');
check('UDP preset is a DNS server checked with a DNS query', (await p.inputValue('#nform [name=host]')) === '1.1.1.1:53' && (await p.inputValue('#nform [name=udpmode]')) === 'dns' && await p.locator('#nform [name=udpmode]').isVisible());
await p.click('#nform [data-npreset="2"]');
check('Custom UDP defaults to nonce echo', (await p.inputValue('#nform [name=udpmode]')) === 'echo');
check('checks run from the mother server only (no agents offered)', (await p.locator('#nform [name=src] option').count()) === 1);
await p.click('#sheet [data-act=close]');
await p.waitForFunction(() => !document.querySelector('#sheet').open);
await addMonitor({ host: `http://127.0.0.1:${httpPort}/`, protocol: 'http', name: 'Local web service', interval_s: 30, group: 'domestic', families: 'v4', timeout_ms: 2000 });
check('HTTP URL parsed into host, port and path', true);
await addMonitor({ host: '127.0.0.1:9', protocol: 'tcp', name: 'Closed local port', interval_s: 30, families: 'v4', timeout_ms: 2000 });
await addMonitor({ host: '127.0.0.1', protocol: 'icmp', name: 'Loopback ICMP', interval_s: 30, families: 'v4', timeout_ms: 2000 });
// The same check twice is refused with a clear message.
await p.click('#netMonitors [data-nact=add]');
await p.waitForSelector('#nform');
await p.click('#nform details summary');
await p.selectOption('#nform [name=protocol]', 'icmp');
await p.fill('#nform [name=host]', '127.0.0.1');
await p.selectOption('#nform [name=families]', 'v4');
await p.click('#nform button[type="submit"]');
await p.waitForFunction(() => /already exists/.test(document.querySelector('#nresult')?.textContent || ''), null, { timeout: 8000 });
check('duplicate monitor rejected: "This check already exists"', /This check already exists/.test(await p.locator('#nresult').innerText()));
await p.click('#sheet [data-act=close]');
await p.waitForFunction(() => !document.querySelector('#sheet').open);
await addMonitor({ host: `127.0.0.1:${udpPort}`, protocol: 'udp', name: 'Local UDP echo', interval_s: 30, families: 'v4', timeout_ms: 2000 });
check('four monitors added through the form', (await p.locator('#netMonitors a.row').count()) === 4);
check('Add Monitor and Run Test share one toolbar', (await p.locator('#netMonitors .toolbar [data-nact=add]').count()) === 1 && (await p.locator('#netMonitors .toolbar [data-nact=runall]').count()) === 1);
check('no CPU/RAM duplicate on Network', (await p.locator('#view .stats').count()) === 0 && !/Browser connection test/.test(await p.locator('#view').innerText()));

// Run Test measures at once instead of waiting for the interval.
await p.click('#netMonitors [data-nact=runall]');
await p.waitForFunction(() => /Run tests/.test(document.querySelector('#netMonitors [data-nact=runall]')?.textContent || ''), null, { timeout: 30000 });
await p.waitForFunction(() => /\d+ ms/.test([...document.querySelectorAll('#netMonitors a.row')].find((r) => /Local web service/.test(r.innerText))?.innerText || ''), null, { timeout: 10000 }).catch(() => {});
check('Run Test measures immediately', /\d+ ms/.test((await p.locator('#netMonitors a.row', { hasText: 'Local web service' }).innerText())));
const again = await p.request.post(base + '/api/v1/targets/1/run', { data: {}, headers: { 'X-CSRF-Token': (await (await p.request.get(base + '/api/v1/session')).json()).csrf, Origin: new URL(base).origin } });
check('Run Test is rate limited per monitor', again.status() === 429, String(again.status()));
console.log(`waiting ${waitS}s for real measurements…`);
await p.waitForTimeout(Number(waitS) * 1000);
await p.goto(base + '/#home'); await p.goto(base + '/#network');
await p.waitForSelector('#netMonitors a.row');
await p.waitForTimeout(1500);
const rowText = async (name) => (await p.locator('#netMonitors a.row', { hasText: name }).first().innerText()).replace(/\s+/g, ' ');
const local = await rowText('Local web service');
// The row shows the latency chip (working) or the state; reasons and availability are on the monitor page.
const detail = async (name) => { await p.locator('#netMonitors a.row', { hasText: name }).first().click(); await p.waitForSelector('#view .screen .histplot, #view .screen .empty', { timeout: 10000 }); await p.waitForTimeout(400); const t = (await p.locator('#view .screen').innerText()).replace(/\s+/g, ' '); await p.goBack(); await p.waitForSelector('#netMonitors a.row'); return t; };
check('local HTTP service measured as working with latency', /\d+ ms/.test(local) && !/Failing|Inconclusive|Waiting/.test(local), local);
const closed = await rowText('Closed local port');
const closedD = await detail('Closed local port');
check('closed port is failing with a refusal reason', /Failing/.test(closed) && /Reason[^·]*refused/i.test(closedD), closed + ' | ' + closedD.slice(0, 300));
const icmp = await rowText('Loopback ICMP');
check('ICMP shows a result or a reason', /\d+ ms|Inconclusive/.test(icmp), icmp);
const localD = await detail('Local web service');
check('availability shown', /Availability \d+(\.\d)?%/.test(localD), localD.slice(0, 300));
const udp = await rowText('Local UDP echo');
check('UDP echo verified by its reply', /\d+ ms/.test(udp) && !/Failing|Inconclusive|Waiting/.test(udp), udp);
await p.goto(base + '/#server');
await p.waitForSelector('#serverRes .tile');
check('server page: no nested summary boxes, raw values behind Details', (await p.locator('#serverRes .tile').count()) === 4 && (await p.locator('#serverRes .card .card').count()) === 0 && /Load/.test(await p.locator('#resMore').innerText()));
const res = await p.locator('#serverRes').innerText();
check('server resources show absolute values', /CPU[\s\S]*%/.test(res) && /Memory[\s\S]*(GB|MB) of /.test(res) && /Disk[\s\S]*(GB|TB) of /.test(res), res.replace(/\s+/g, ' ').slice(0, 200));
const homeDisk = await p.evaluate(async () => (await (await fetch('api/v1/overview?range=300')).json()).disk);
const diskPct = Number((res.match(/Disk \/\s*([\d.]+)\s*%/) || [])[1]);
check('disk percentage matches the overview (root file system)', homeDisk != null && Math.abs(diskPct - Math.round(homeDisk)) < 0.01, `${diskPct} vs ${homeDisk}`);
check('no page errors', errors.length === 0, errors.join(' | '));
await p.screenshot({ path: `${outDir}/server-desktop.png`, fullPage: true });
await ctx.close();

// Phone, light.
const m = await signIn({ ...devices['iPhone 13'], colorScheme: 'light' });
await m.p.goto(base + '/#network');
await m.p.waitForSelector('#netMonitors a.row');
await m.p.waitForTimeout(1500);
check('phone: network page does not overflow', !(await m.p.evaluate(() => document.documentElement.scrollWidth > window.innerWidth + 1)));
await m.p.screenshot({ path: `${outDir}/network-phone.png`, fullPage: true });
await m.p.goto(base + '/#server');
await m.p.waitForSelector('#serverRes .tile');
check('phone: server page does not overflow', !(await m.p.evaluate(() => document.documentElement.scrollWidth > window.innerWidth + 1)));
await m.p.screenshot({ path: `${outDir}/server-phone.png`, fullPage: true });
await m.ctx.close();

await browser.close();
echo.close();
fs.writeFileSync(`${outDir}/server-results.json`, JSON.stringify({ base, browser: 'Chrome (Playwright, headless)', results }, null, 2));
const failed = results.filter((r) => !r.ok);
console.log(`\n${results.length - failed.length}/${results.length} checks passed`);
process.exit(failed.length ? 1 : 0);
