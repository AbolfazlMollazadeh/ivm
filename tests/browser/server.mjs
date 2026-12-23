// Browser test of the Server and Network pages against a running IVM instance.
// Usage: node tests/browser/server.mjs <base-url> <evidence-dir> <local-http-port> [wait-seconds]
// The operator workflow is exercised through the real UI: sign in, add
// checks with the form (approval required), wait for real results, inspect.
import { createRequire } from 'node:module';
import fs from 'node:fs';
import dgram from 'node:dgram';
import { signIn as enterCode } from './signin.mjs';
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
  await enterCode(p, base);
  return { ctx, p, errors };
}

const { ctx, p, errors } = await signIn({ viewport: { width: 1360, height: 1000 }, colorScheme: 'dark' });
await p.goto(base + '/#network');
await p.waitForSelector('#page [data-net=add]');
check('empty state explains monitors are operator-added', /Nothing is being checked yet/.test(await p.locator('#page').innerText()) && /only checks what you add/.test(await p.locator('#page').innerText()));
check('legacy /manage redirects to the dashboard', /#network$/.test((await (await p.request.get(base + '/manage', { maxRedirects: 0 })).headers()).location || ''));

const row = (name) => p.locator('.t-net .tb .tr', { hasText: name });
const count = () => p.locator('.t-net .tb .tr').count();
const form = async () => { await p.click('#page [data-net=add]'); await p.waitForSelector('#nform'); };
const closed = () => p.waitForFunction(() => !document.querySelector('#sheet').open, null, { timeout: 20000 });
const closeSheet = async () => { await p.click('#sheet [data-act=close]'); await closed(); };
const type = async (k) => { if (!(await p.isVisible(`#nform [data-mproto=${k}]`))) await p.click('#nform [data-types] summary'); await p.click(`#nform [data-mproto=${k}]`); };
const ADV = ['group', 'expect', 'families', 'timeout_ms', 'sni', 'alpn'];
async function addMonitor(fields) {
  const before = await count();
  await form();
  if (Object.keys(fields).some((k) => ADV.includes(k))) await p.click('#nform details:not([data-types]) summary');
  if (fields.protocol) await type(fields.protocol);
  for (const [k, v] of Object.entries(fields)) {
    if (k === 'protocol') continue;
    const el = p.locator(`#nform [name="${k}"]`);
    if (k === 'host') { await el.fill(String(v)); await el.blur(); continue; }
    if ((await el.evaluate((e) => e.tagName)) === 'SELECT') await el.selectOption(String(v)); else await el.fill(String(v));
  }
  await p.click('#nform button[type="submit"]');
  await closed();
  await p.waitForFunction((n) => document.querySelectorAll('.t-net .tb .tr').length > n, before, { timeout: 8000 });
}

await form();
const ex = {};
for (const k of ['icmp', 'tcp', 'udp', 'dns', 'http', 'https', 'tls', 'quic']) { await type(k); ex[k] = await p.getAttribute('#nform [name=host]', 'placeholder'); }
check('protocol examples are placeholders only', ex.icmp === '192.0.2.10' && ex.tcp === 'example.com' && ex.udp === 'echo.example.com' && ex.dns === 'example.com' && ex.http === 'http://example.com/health' && ex.https === 'https://example.com/health' && (await p.inputValue('#nform [name=host]')) === '', JSON.stringify(ex));
await type('dns');
check('DNS shows resolver (1.1.1.1 example) and record fields', await p.locator('#nform [name=resolver]').isVisible() && (await p.getAttribute('#nform [name=resolver]', 'placeholder')) === '1.1.1.1' && await p.locator('#nform [name=record]').isVisible());
await type('udp');
check('UDP explains that a reply service is required', /must run a DNS or echo service/.test(await p.locator('#nform').innerText()));
await p.fill('#nform [name=host]', 'echo.example.com');
await p.click('#nform button[type="submit"]');
check('missing UDP port explained before anything is sent', /Add the port/.test(await p.locator('#e-host').innerText()) && (await p.getAttribute('#nform [name=port]', 'aria-invalid')) === 'true');
// Presets only fill the form. UDP presets are public resolvers, so the reply
// that counts is a DNS answer; typing a destination clears the preset.
await type('tcp');
const presetHost = async (k) => { await p.click(`#nform [data-npreset="${k}"]`); return `${await p.inputValue('#nform [name=host]')}:${await p.inputValue('#nform [name=port]')}`; };
check('Google and Cloudflare presets fill host and port', (await presetHost('Google')) === 'www.google.com:443' && (await presetHost('Cloudflare')) === 'www.cloudflare.com:443');
await type('udp');
check('UDP preset is a DNS server checked with a DNS query', (await p.inputValue('#nform [name=host]')) === '1.1.1.1' && (await p.inputValue('#nform [name=port]')) === '53' && (await p.inputValue('#nform [name=udpmode]')) === 'dns');
await p.fill('#nform [name=host]', '[2001:db8::7]:5300');
await p.locator('#nform [name=host]').blur();
check('a pasted host:port is split into both fields', (await p.inputValue('#nform [name=host]')) === '2001:db8::7' && (await p.inputValue('#nform [name=port]')) === '5300');
await type('tcp');
check('typing a destination ends the preset', (await p.inputValue('#nform [name=host]')) === '2001:db8::7');
await type('https');
await p.fill('#nform [name=host]', 'http://example.com/');
await p.click('#nform button[type="submit"]');
check('a URL of another protocol is explained inline', /starts with http:/.test(await p.locator('#e-host').innerText()));
await p.fill('#nform [name=host]', 'https://user:synthetic@example.com/');
await p.click('#nform button[type="submit"]');
check('credentials in a URL are refused', /Remove the user name and password/.test(await p.locator('#e-host').innerText()));
check('checks run from the mother server only (no agents offered)', (await p.locator('#nform [name=src] option').count()) === 1);
check('nothing was saved or contacted by the refused forms', (await (await p.request.get(base + '/api/v1/targets?range=1d')).json()).targets.length === 0);
await closeSheet();
await addMonitor({ host: `http://127.0.0.1:${httpPort}/`, protocol: 'http', name: 'Local web service', interval_s: 30, group: 'domestic', families: 'v4', timeout_ms: 2000 });
{ const t = (await (await p.request.get(base + '/api/v1/targets?range=1d')).json()).targets[0].target; check('HTTP URL parsed into host, port and path', t.host === '127.0.0.1' && t.port === Number(httpPort) && t.path === '/' && t.group === 'domestic' && t.interval_s === 30, JSON.stringify(t)); }
await addMonitor({ host: '127.0.0.1:9', protocol: 'tcp', name: 'Closed local port', interval_s: 30, families: 'v4', timeout_ms: 2000 });
await addMonitor({ host: '127.0.0.1', protocol: 'icmp', name: 'Loopback ICMP', interval_s: 30, families: 'v4', timeout_ms: 2000 });
// The same check twice is refused with a clear message.
await form(); await p.click('#nform details:not([data-types]) summary'); await type('icmp');
await p.fill('#nform [name=host]', '127.0.0.1');
await p.selectOption('#nform [name=families]', 'v4');
await p.click('#nform button[type="submit"]');
await p.waitForSelector('#nresult .notice', { timeout: 8000 });
check('duplicate monitor rejected: "This check already exists"', /This check already exists/.test(await p.locator('#nresult').innerText()));
await closeSheet();
await addMonitor({ host: `127.0.0.1:${udpPort}`, protocol: 'udp', name: 'Local UDP echo', interval_s: 30, families: 'v4', timeout_ms: 2000 });
check('four monitors added through the form', (await count()) === 4);
check('the list has one toolbar: search, status, add', (await p.locator('#netTools > *').count()) === 3);

// Check now measures at once instead of waiting for the interval.
const list = async () => (await (await p.request.get(base + '/api/v1/targets?range=1d')).json()).targets;
const byName = async (n) => (await list()).find((x) => x.target.name === n);
const pick = async (name, item) => { await row(name).locator('.c-menu button').click(); await p.locator('.pop:not([inert]) [role=menuitem]', { hasText: item }).click(); };
await p.waitForFunction(() => /\d+ ms/.test([...document.querySelectorAll('.t-net .tb .tr')].find((r) => /Local web service/.test(r.innerText))?.innerText || ''), null, { timeout: 12000 });
check('a new monitor is measured at once', true);
await p.waitForTimeout(5200); // the per-monitor limit after its first check
const t1 = (await byName('Local web service')).families[0].latest.ts_ms;
await pick('Local web service', 'Check now');
await p.waitForFunction(() => /Checked/.test(document.querySelector('#toast').textContent), null, { timeout: 15000 });
check('Check now stores a new measurement', (await byName('Local web service')).families[0].latest.ts_ms > t1);
// Two requests in a row: the page's own run may already be older than the limit.
const runHeaders = { 'X-CSRF-Token': (await (await p.request.get(base + '/api/v1/session')).json()).csrf, Origin: new URL(base).origin };
const runNow = () => p.request.post(base + '/api/v1/targets/1/run', { data: {}, headers: runHeaders });
await runNow();
const again = await runNow();
check('Check now is rate limited per monitor', again.status() === 429, String(again.status()));
console.log(`waiting ${waitS}s for real measurements…`);
await p.waitForTimeout(Number(waitS) * 1000);
const rowText = async (name) => (await row(name).innerText()).replace(/\s+/g, ' ');
const open = async (name) => { await row(name).locator('a').first().click(); await p.waitForSelector('#monState', { timeout: 10000 }); await p.waitForFunction(() => !document.querySelector('#page .skel')); };
const back = async () => { await p.goBack(); await p.waitForSelector('.t-net .tb .tr'); };
const detail = async (name) => { await open(name); await p.click('details[data-k=setup] summary'); const t = (await p.locator('#page').innerText()).replace(/\s+/g, ' '); await back(); return t; };
const local = await rowText('Local web service');
check('local HTTP service: online, source, latency and availability in one row', /Healthy/.test(local) && /\d+(\.\d)? ms|<1 ms/.test(local) && /100%/.test(local), local);
const shut = await rowText('Closed local port'), shutD = await detail('Closed local port');
check('closed port is offline with a readable reason in the list', /Failing/.test(shut) && /Connection refused/.test(shut) && !/ ms/.test(shut), shut);
check('its page explains it', /nothing accepts connections/.test(shutD) && /Most likely cause/.test(shutD) && /How sure IVM is/.test(shutD) && /What to do/.test(shutD), shutD.slice(0, 500));
check('a failing monitor never claims there were no failures', !/Nothing was recorded|Everything is fine/.test(shutD));
const order = await p.locator('.t-net .tb .tr .c-status').allInnerTexts();
check('problems are listed first', /Failing/.test(order[0]) && /Healthy/.test(order.at(-1)), order.join('|'));
const icmp = await rowText('Loopback ICMP');
check('ICMP shows a result or says why there is none', / ms|Unknown|Not supported/.test(icmp), icmp);
const localD = await detail('Local web service');
check('details: measured values, source, interval and history', /Average/.test(localD) && /Availability 100%/.test(localD) && /checked from Mother server/.test(localD) && /Checked every 30 s/.test(localD) && /Checks succeeded/.test(localD) && /Monitor added/.test(localD), localD.slice(0, 700));
const udp = await rowText('Local UDP echo');
check('UDP echo verified by its reply', /Healthy/.test(udp) && /ms/.test(udp), udp);

// Search and status filter.
await p.fill('#netQ', 'closed'); check('search by name', (await count()) === 1);
await p.fill('#netQ', String(httpPort)); check('search by destination', (await count()) === 1 && /Local web/.test(await p.locator('.t-net .tb').innerText()));
await p.fill('#netQ', 'no such thing'); check('an empty search explains itself', /Nothing matches/.test(await p.locator('#page').innerText()));
await p.click('#page [data-net=clear]'); check('Show all resets the search', (await count()) === 4 && (await p.inputValue('#netQ')) === '');
await p.selectOption('#netCat', 'problem'); check('filter by problems', (await count()) >= 1 && /Closed/.test(await p.locator('.t-net .tb').innerText()) && !/Local web/.test(await p.locator('.t-net .tb').innerText()));
await p.selectOption('#netCat', '');

// Actions: menu, edit in place, reset explanation, pause, resume, delete.
await row('Closed local port').locator('.c-menu button').click();
const items = await p.locator('.pop:not([inert]) [role=menuitem]').allInnerTexts();
check('the action menu offers every action', ['Diagnose', 'Check now', 'Edit', 'Pause', 'Delete'].every((x) => items.some((i) => i.includes(x))) && items.length === 5, items.join('|'));
await p.keyboard.press('ArrowDown');
check('the menu works with the keyboard', /Check now/.test(await p.evaluate(() => document.activeElement.innerText)));
await p.keyboard.press('Escape'); await p.waitForTimeout(250);
check('Escape closes the menu and returns the focus', !(await p.locator('.pop').count()) && await p.evaluate(() => document.activeElement.closest('.c-menu') !== null));
const before = await byName('Closed local port');
await pick('Closed local port', 'Edit');
await p.waitForSelector('#nform');
check('the edit form starts with the saved values', (await p.inputValue('#nform [name=host]')) === '127.0.0.1' && (await p.inputValue('#nform [name=port]')) === '9' && (await p.inputValue('#nform [name=interval_s]')) === '30' && (await p.inputValue('#nform [name=timeout_ms]')) === '2000');
await p.fill('#nform [name=name]', 'Renamed port'); await p.click('#nform button[type=submit]');
await row('Renamed port').waitFor({ timeout: 8000 });
let now = await byName('Renamed port');
check('renaming keeps the monitor and its results', now.target.id === before.target.id && now.families[0].latest !== null && now.changed_ms === null);
await pick('Renamed port', 'Edit'); await p.waitForSelector('#nform');
await p.fill('#nform [name=port]', String(httpPort)); await p.click('#nform button[type=submit]');
await p.waitForSelector('#nreset');
check('a changed destination explains what happens to the history first', /port/.test(await p.locator('#nreset').innerText()) && /history stays/.test(await p.locator('#nreset').innerText()) && (await byName('Renamed port')).target.port === 9);
await p.screenshot({ path: `${outDir}/network-edit.png` });
await p.click('#nform button[type=submit]'); await closed();
now = await byName('Renamed port');
check('the confirmed edit is applied in place and results restart', now.target.id === before.target.id && now.target.port === Number(httpPort) && now.changed_ms > 0 && (now.families[0].latest === null || now.families[0].latest.ts_ms > now.changed_ms));
if (!now.families[0].latest) check('an edited monitor is waiting, not online, until its first check', !/Healthy/.test(await rowText('Renamed port')) || (await byName('Renamed port')).families[0].latest !== null);
await p.waitForTimeout(4200); // the per-monitor test limit
await pick('Renamed port', 'Check now');
await p.waitForFunction(() => /Healthy/.test([...document.querySelectorAll('.t-net .tb .tr')].find((r) => /Renamed/.test(r.textContent))?.textContent || ''), null, { timeout: 15000 });
check('a manual check shows the verified result', / ms/.test(await rowText('Renamed port')), await rowText('Renamed port'));
await open('Renamed port');
const ed = (await p.locator('#page').innerText()).replace(/\s+/g, ' ');
check('the history keeps the old results and marks the edit', /Monitor edited/.test(ed) && /Connection refused/.test(ed), ed.slice(0, 900));
await back();
await pick('Renamed port', 'Pause');
await p.waitForFunction(() => /Paused/.test([...document.querySelectorAll('.t-net .tb .tr')].find((r) => /Renamed/.test(r.textContent))?.textContent || ''), null, { timeout: 8000 });
check('a paused monitor is shown as paused, not online', !/Healthy/.test(await rowText('Renamed port')));
await pick('Renamed port', 'Resume');
await p.waitForFunction(() => !/Paused/.test([...document.querySelectorAll('.t-net .tb .tr')].find((r) => /Renamed/.test(r.textContent))?.textContent || ''), null, { timeout: 8000 });
check('a resumed monitor runs again', (await byName('Renamed port')).target.enabled === true);
await pick('Renamed port', 'Delete');
check('deleting asks first and offers to pause instead', /cannot be undone/.test(await p.locator('#sheet').innerText()) && /pause it instead/.test(await p.locator('#sheet').innerText()) && (await list()).length === 4);
await p.click('[data-act=askyes]');
await p.waitForFunction(() => document.querySelectorAll('.t-net .tb .tr').length === 3, null, { timeout: 8000 });
check('the monitor is deleted', (await list()).length === 3);

// Diagnose: one action, one report.
await open('Local web service');
await p.click('#page [data-diag=monitor]');
await p.waitForSelector('#diag [data-diag-again]', { timeout: 95000 });
const rep = (await p.locator('#diag').innerText()).replace(/\s+/g, ' ');
check('Diagnose on a working monitor reports no problem', /No problem found/.test(rep) && !/Most likely cause/.test(rep), rep.slice(0, 300));
await p.screenshot({ path: `${outDir}/diagnose-ok.png` });
await closeSheet();

// Server page.
await p.goto(base + '/#server');
await p.waitForSelector('[data-res=cpu]');
check('server page: four resources in plain words, no chart and no detail until asked', (await p.locator('[data-res]').count()) === 4 && (await p.locator('#page .card .card').count()) === 0 && (await p.locator('#page .plot').count()) === 0 && /This server|space|capacity|busy/i.test(await p.locator('#page').innerText()) && !/Swap/.test(await p.locator('#page').innerText()));
await p.click('details[data-k=host] summary');
const res = await p.locator('#page').innerText();
check('server resources show absolute values', /CPU[\s\S]*%/.test(res) && /Memory[\s\S]*(GB|MB) of /.test(res) && /Disk[\s\S]*(GB|TB) of /.test(res) && /Mbps/.test(res), res.replace(/\s+/g, ' ').slice(0, 200));
const homeDisk = (await (await p.request.get(base + '/api/v1/overview')).json()).disk;
const diskPct = Number((await p.locator('[data-res=disk] b').innerText()).replace('%', ''));
check('disk percentage matches the overview (root file system)', homeDisk != null && Math.abs(diskPct - homeDisk) <= (homeDisk < 10 ? 0.06 : 0.51), `${diskPct} vs ${homeDisk}`);
for (const k of ['memory', 'disk', 'net', 'cpu']) { await p.click(`[data-res=${k}]`); await p.waitForSelector('#page .plot', { timeout: 10000 }); }
check('every resource opens its stored history, one at a time', (await p.locator('#page .plot').count()) === 1);
check('the selected resource is marked', (await p.getAttribute('[data-res=cpu]', 'aria-pressed')) === 'true');
const svc = (await p.locator('#page').innerText()).split('Services')[1] || '';
check('service health names engine, certificate and Telegram', /Monitoring[\s\S]*Running/.test(svc) && /Web certificate[\s\S]*Expires in \d+ days/.test(svc) && /VPN test engine/.test(svc) && /Telegram alerts[\s\S]*Not set up/.test(svc), svc.replace(/\s+/g, ' '));
// 409 is the server asking to confirm an edit, or saying that the scheduler
// already ran the first check; 429 a second check too soon. The browser logs
// every 4xx response.
const real = errors.filter((e) => !/status of (409|429)/.test(e));
check('no page errors', real.length === 0, real.join(' | '));
await p.screenshot({ path: `${outDir}/server-desktop.png`, fullPage: true });
await ctx.close();

// Phone, light.
const m = await signIn({ ...devices['iPhone 13'], colorScheme: 'light' });
await m.p.goto(base + '/#network');
await m.p.waitForSelector('.t-net .tb .tr');
check('phone: network page does not overflow', !(await m.p.evaluate(() => document.documentElement.scrollWidth > window.innerWidth + 1)));
await m.p.screenshot({ path: `${outDir}/network-phone.png`, fullPage: true });
await m.p.goto(base + '/#server');
await m.p.waitForSelector('[data-res=cpu]');
check('phone: server page does not overflow', !(await m.p.evaluate(() => document.documentElement.scrollWidth > window.innerWidth + 1)));
await m.p.screenshot({ path: `${outDir}/server-phone.png`, fullPage: true });
await m.ctx.close();

await browser.close();
echo.close();
fs.writeFileSync(`${outDir}/server-results.json`, JSON.stringify({ base, browser: 'Chrome (Playwright, headless)', results }, null, 2));
const failed = results.filter((r) => !r.ok);
console.log(`\n${results.length - failed.length}/${results.length} checks passed`);
process.exit(failed.length ? 1 : 0);
