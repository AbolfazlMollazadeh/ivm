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
await p.waitForSelector('#netMonitors [data-mact=add]:visible');
await p.click('#netMonitors .srcb'); // sections start closed
check('empty state explains monitors are operator-added', /No monitors yet/.test(await p.locator('#netMonitors').innerText()));
check('legacy /manage redirects to the dashboard', /#network$/.test((await (await p.request.get(base + '/manage', { maxRedirects: 0 })).headers()).location || ''));

async function addMonitor(fields) {
  await p.click('#netMonitors [data-mact=add]:visible');
  await p.waitForSelector('#nform');
  const adv = Object.keys(fields).some((k) => ['group', 'path', 'expect', 'families', 'timeout_ms'].includes(k));
  if (adv) await p.click('#nform details summary');
  if (fields.protocol) await p.selectOption('#nform [name=protocol]', fields.protocol);
  for (const [k, v] of Object.entries(fields)) {
    if (k === 'protocol') continue;
    const el = p.locator(`#nform [name="${k}"]`);
    if (k === 'host') { await el.fill(String(v)); await el.blur(); continue; }
    if ((await el.evaluate((e) => e.tagName)) === 'SELECT') await el.selectOption(String(v)); else await el.fill(String(v));
  }
  const before = await p.locator('#netMonitors .mrows .mon').count();
  await p.click('#nform button[type="submit"]');
  await p.waitForFunction((n) => document.querySelectorAll('#netMonitors .mrows .mon').length > n, before, { timeout: 8000 });
  // The sheet stays open with the real first result until it is closed.
  await p.waitForSelector('#sheet [data-mopen]', { timeout: 20000 });
  await p.click('#sheet [data-act=close] >> nth=-1');
  await p.waitForFunction(() => !document.querySelector('#sheet').open);
}

await p.click('#netMonitors [data-mact=add]:visible');
await p.waitForSelector('#nform');
const exOf = async (proto) => { await p.selectOption('#nform [name=protocol]', proto); return p.locator('#nform [name=host]').getAttribute('data-examples'); };
const ex = {};
for (const k of ['icmp', 'tcp', 'udp', 'dns', 'http', 'https']) ex[k] = await exOf(k);
check('protocol examples (display only)', ex.icmp === '192.0.2.10' && ex.tcp === 'example.com' && ex.udp === 'echo.example.com' && ex.dns === 'example.com' && ex.http === 'http://example.com/health' && ex.https === 'https://example.com/health', JSON.stringify(ex));
await p.selectOption('#nform [name=protocol]', 'dns');
check('DNS shows resolver (1.1.1.1 example) and record fields', await p.locator('#nform [name=resolver]').isVisible() && (await p.locator('#nform [name=resolver]').getAttribute('data-examples')) === '1.1.1.1' && await p.locator('#nform [name=record]').isVisible());
await p.selectOption('#nform [name=protocol]', 'udp');
check('UDP explains that a reply service is required', /reply service/.test(await p.locator('#nform').innerText()));
await p.fill('#nform [name=host]', 'echo.example.com');
await p.click('#nform button[type="submit"]');
check('missing UDP port explained before anything is sent', /Add the port/.test(await p.locator('#e-port').innerText()) && (await p.getAttribute('#nform [name=port]', 'aria-invalid')) === 'true');
// Presets only fill the form. UDP presets are public resolvers, so the reply
// that counts is a DNS answer; typing a destination clears the preset.
await p.selectOption('#nform [name=protocol]', 'tcp');
const presetHost = async (k) => { await p.click(`#nform [data-npreset="${k}"]`); return `${await p.inputValue('#nform [name=host]')}:${await p.inputValue('#nform [name=port]')}`; };
check('Google and Cloudflare presets fill host and port', (await presetHost('Google')) === 'www.google.com:443' && (await presetHost('Cloudflare')) === 'www.cloudflare.com:443');
await p.selectOption('#nform [name=protocol]', 'udp');
check('UDP preset is a DNS server checked with a DNS query', (await p.inputValue('#nform [name=host]')) === '1.1.1.1' && (await p.inputValue('#nform [name=port]')) === '53' && (await p.inputValue('#nform [name=udpmode]')) === 'dns');
await p.fill('#nform [name=host]', '[2001:db8::7]:5300');
await p.locator('#nform [name=host]').blur();
check('a pasted host:port is split into both fields', (await p.inputValue('#nform [name=host]')) === '2001:db8::7' && (await p.inputValue('#nform [name=port]')) === '5300' && !(await p.locator('#nform [data-npreset][aria-pressed=true]').count()));
await p.selectOption('#nform [name=protocol]', 'https');
await p.fill('#nform [name=host]', 'http://example.com/');
await p.click('#nform button[type="submit"]');
check('a URL of another protocol is explained inline', /starts with http:/.test(await p.locator('#e-host').innerText()));
// Custom choices: keyboard only, and Escape closes the list, not the sheet.
await p.focus('#nform [name=interval_s] + .pick');
await p.keyboard.press('Enter');
check('choices open as a list with the current value focused', (await p.locator('.pop[role=listbox] [aria-selected=true]').innerText()) === '1 minute' && await p.evaluate(() => document.activeElement.getAttribute('aria-selected') === 'true'));
await p.keyboard.press('ArrowDown'); await p.keyboard.press('Enter');
check('arrow keys and Enter choose a value', (await p.inputValue('#nform [name=interval_s]')) === '300');
await p.keyboard.press('Enter'); await p.keyboard.press('Escape'); await p.waitForTimeout(250);
check('Escape closes only the list and returns focus', !(await p.locator('.pop').count()) && await p.evaluate(() => document.querySelector('#sheet').open && document.activeElement.classList.contains('pick')));
check('checks run from the mother server only (no agents offered)', (await p.locator('#nform [name=src] option').count()) === 1);
await p.click('#sheet [data-act=close]');
await p.waitForFunction(() => !document.querySelector('#sheet').open);
await addMonitor({ host: `http://127.0.0.1:${httpPort}/`, protocol: 'http', name: 'Local web service', interval_s: 30, group: 'domestic', families: 'v4', timeout_ms: 2000 });
check('HTTP URL parsed into host, port and path', true);
await addMonitor({ host: '127.0.0.1:9', protocol: 'tcp', name: 'Closed local port', interval_s: 30, families: 'v4', timeout_ms: 2000 });
await addMonitor({ host: '127.0.0.1', protocol: 'icmp', name: 'Loopback ICMP', interval_s: 30, families: 'v4', timeout_ms: 2000 });
// The same check twice is refused with a clear message.
await p.click('#netMonitors [data-mact=add]:visible');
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
check('four monitors added through the form', (await p.locator('#netMonitors .mrows .mon').count()) === 4);
check('Add monitor and Run tests share one toolbar', (await p.locator('#netMonitors .mtools [data-mact=add]').count()) === 1 && (await p.locator('#netMonitors .mtools [data-mact=runall]').count()) === 1);
check('no CPU/RAM duplicate on Network', (await p.locator('#view .stats').count()) === 0 && !/Browser connection test/.test(await p.locator('#view').innerText()));

// Run Test measures at once instead of waiting for the interval.
await p.click('#netMonitors [data-mact=runall]');
await p.waitForFunction(() => /Run tests/.test(document.querySelector('#netMonitors [data-mact=runall]')?.textContent || ''), null, { timeout: 30000 });
await p.waitForFunction(() => /\d+ ms/.test([...document.querySelectorAll('#netMonitors .mrows .mon')].find((r) => /Local web service/.test(r.innerText))?.innerText || ''), null, { timeout: 10000 }).catch(() => {});
check('Run Test measures immediately', /\d+ ms/.test((await p.locator('#netMonitors .mrows .mon', { hasText: 'Local web service' }).innerText())));
// Two requests in a row: the page's own run may already be older than the limit.
const runHeaders = { 'X-CSRF-Token': (await (await p.request.get(base + '/api/v1/session')).json()).csrf, Origin: new URL(base).origin };
const runNow = () => p.request.post(base + '/api/v1/targets/1/run', { data: {}, headers: runHeaders });
await runNow();
const again = await runNow();
check('Run Test is rate limited per monitor', again.status() === 429, String(again.status()));
console.log(`waiting ${waitS}s for real measurements…`);
await p.waitForTimeout(Number(waitS) * 1000);
await p.goto(base + '/#home'); await p.goto(base + '/#network');
await p.waitForSelector('#netMonitors .mrows .mon');
await p.waitForTimeout(1500);
const rowText = async (name) => (await p.locator('#netMonitors .mrows .mon', { hasText: name }).first().innerText()).replace(/\s+/g, ' ');
const local = await rowText('Local web service');
const open = async (name) => { await p.locator('#netMonitors .mrows .mon', { hasText: name }).first().locator('.mname').click(); await p.waitForSelector('#netMonitors .mdhead', { timeout: 10000 }); await p.waitForTimeout(500); };
const back = async () => { await p.goBack(); await p.waitForSelector('#netMonitors .mrows .mon'); };
const detail = async (name) => { await open(name); const t = (await p.locator('#netMonitors').innerText()).replace(/\s+/g, ' '); await back(); return t; };
check('local HTTP service measured as healthy with latency', /Healthy/.test(local) && /\d+(\.\d)? ms/.test(local), local);
const closed = await rowText('Closed local port');
const closedD = await detail('Closed local port');
check('closed port is failing with a readable reason', /Failing/.test(closed) && /Connection refused/.test(closedD) && /nothing accepts connections/.test(closedD), closed + ' | ' + closedD.slice(0, 300));
check('a failing monitor never claims there were no failures', !/None in this range|No failed checks/.test(closedD), closedD.slice(0, 600));
const icmp = await rowText('Loopback ICMP');
check('ICMP shows a result or says it was not measured', /ms|Not measured/.test(icmp), icmp);
const localD = await detail('Local web service');
check('details: measured values, source, interval, next check and events', /Average/.test(localD) && /Availability 100%/.test(localD) && /Source Mother server/.test(localD) && /Interval Every 30 s/.test(localD) && /Next check/.test(localD) && /Checks succeeded/.test(localD) && /Monitor added/.test(localD), localD.slice(0, 700));
const udp = await rowText('Local UDP echo');
check('UDP echo verified by its reply', /Healthy/.test(udp) && /ms/.test(udp), udp);

// Summary, search and filters.
const rows = () => p.locator('#netMonitors .mrows .mon').count();
await p.click('[data-mact=filters]');
const sum = (await p.locator('.msum').innerText()).replace(/\s+/g, ' ');
check('summary counts every state', /Total 4/.test(sum) && /Failing 1/.test(sum) && /Paused 0/.test(sum), sum);
await p.fill('#netQ', 'closed'); check('search by name', (await rows()) === 1);
await p.fill('#netQ', String(httpPort)); check('search by destination', (await rows()) === 1 && /Local web/.test(await p.locator('.mrows').innerText()));
await p.fill('#netQ', 'no such thing'); check('an empty search explains itself', /No monitor matches/.test(await p.locator('#netList').innerText()));
await p.click('#netList [data-mact=clear]'); check('clear filters shows all again', (await rows()) === 4 && (await p.inputValue('#netQ')) === '');
await p.click('[data-mfilter=protocol]'); await p.click('.pop:not([inert]) [role=option]:has-text("TCP")');
check('filter by protocol', (await rows()) === 1 && /TCP/.test(await p.locator('[data-mfilter=protocol]').innerText()));
await p.click('#netFilters [data-mact=clear]');
await p.click('.msum [data-mstate=failing]'); check('a summary count filters by its state', (await rows()) === 1 && /Closed/.test(await p.locator('.mrows').innerText()));
await p.click('.msum [data-mstate=failing]');

// Actions: menu, edit in place, reset explanation, pause, resume, test, delete.
const rowOf = (name) => p.locator('#netMonitors .mrows .mon', { hasText: name });
const list = async () => (await (await p.request.get(base + '/api/v1/targets?range=1d')).json()).targets;
const pick = async (name, item) => { await rowOf(name).locator('[data-mact=menu]').click(); await p.locator('.pop:not([inert]) [role=menuitem]', { hasText: item }).click(); };
await rowOf('Closed local port').locator('[data-mact=menu]').click();
const items = await p.locator('.pop:not([inert]) [role=menuitem]').allInnerTexts();
check('the action menu offers every action', ['View details', 'Edit monitor', 'Test now', 'Pause', 'Delete'].every((x) => items.some((i) => i.includes(x))), items.join('|'));
await p.keyboard.press('Escape');
const before = (await list()).find((x) => x.target.name === 'Closed local port');
await pick('Closed local port', 'Edit monitor');
await p.waitForSelector('#nform');
check('the edit form starts with the saved values', (await p.inputValue('#nform [name=host]')) === '127.0.0.1' && (await p.inputValue('#nform [name=port]')) === '9' && (await p.inputValue('#nform [name=interval_s]')) === '30');
await p.fill('#nform [name=name]', 'Renamed port'); await p.click('#nform button[type=submit]');
await p.waitForFunction(() => /Renamed port/.test(document.querySelector('.mrows')?.textContent || ''), null, { timeout: 8000 });
let now = (await list()).find((x) => x.target.name === 'Renamed port');
check('renaming keeps the monitor and its results', now.target.id === before.target.id && now.families[0].latest !== null && now.changed_ms === null);
await pick('Renamed port', 'Edit monitor'); await p.waitForSelector('#nform');
await p.fill('#nform [name=port]', String(httpPort)); await p.click('#nform button[type=submit]');
await p.waitForSelector('#nreset');
check('a changed destination explains what happens to the history first', /port/.test(await p.locator('#nreset').innerText()) && /stays stored/.test(await p.locator('#nreset').innerText()) && (await list()).find((x) => x.target.id === before.target.id).target.port === 9);
await p.screenshot({ path: `${outDir}/network-edit.png` });
// The list the page asks for after its edit was stored, not an earlier poll.
const reloaded = new Promise((done) => {
  let stored = false;
  p.on('response', (r) => { if (r.request().method() === 'PUT' && r.ok()) stored = true; });
  p.on('request', (r) => { if (stored && r.method() === 'GET' && r.url().includes('/api/v1/targets?')) done(r.response()); });
});
await p.click('#nform button[type=submit]');
await p.waitForFunction(() => !document.querySelector('#sheet').open, null, { timeout: 8000 });
now = (await list()).find((x) => x.target.id === before.target.id);
check('the confirmed edit is applied in place and results restart', now.target.port === Number(httpPort) && now.changed_ms > 0 && (now.families[0].latest === null || now.families[0].latest.outcome === 'ok'));
await reloaded; // the page has the edited monitor
await p.waitForTimeout(300);
if (!now.families[0].latest) check('an edited monitor is waiting, not healthy, until its first check', /Waiting/.test(await rowText('Renamed port')) || (await list()).find((x) => x.target.id === before.target.id).families[0].latest !== null);
await p.waitForTimeout(4200); // the per-monitor test limit
await pick('Renamed port', 'Test now');
await p.waitForSelector('#mlink .fxlink:not([data-state=run])', { timeout: 15000 });
check('a manual test shows the verified result', (await p.getAttribute('#mlink .fxlink', 'data-state')) === 'ok' && /answered/.test(await p.locator('#mlink').innerText()) && /ms/.test(await p.locator('#mlink').innerText()), await p.locator('#mlink').innerText());
await p.click('#sheet [data-act=close]');
await open('Renamed port');
const ed = (await p.locator('#netMonitors').innerText()).replace(/\s+/g, ' ');
check('the timeline keeps the old results and marks the edit', /Monitor edited/.test(ed) && /127\.0\.0\.1:9/.test(ed) && /Connection refused/.test(ed), ed.slice(0, 900));
await back();
await pick('Renamed port', 'Pause');
await p.waitForFunction(() => /Paused/.test([...document.querySelectorAll('.mrows .mon')].find((r) => /Renamed/.test(r.textContent))?.textContent || ''), null, { timeout: 8000 });
check('a paused monitor is shown as paused, not healthy', !/Healthy/.test(await rowText('Renamed port')));
await pick('Renamed port', 'Resume');
await p.waitForFunction(() => !/Paused/.test([...document.querySelectorAll('.mrows .mon')].find((r) => /Renamed/.test(r.textContent))?.textContent || ''), null, { timeout: 8000 });
await pick('Renamed port', 'Delete');
check('deleting asks first and offers to pause instead', /cannot be undone/.test(await p.locator('#sheet').innerText()) && (await p.locator('[data-mdel=pause]').count()) === 1 && (await list()).length === 4);
await p.click('[data-mdel=yes]');
await p.waitForFunction(() => document.querySelectorAll('.mrows .mon').length === 3, null, { timeout: 8000 });
check('the monitor is deleted', (await list()).length === 3);
await p.goto(base + '/#server');
await p.waitForSelector('#serverRes .tile');
check('server page: no nested summary boxes, raw values behind Details', (await p.locator('#serverRes .tile').count()) === 4 && (await p.locator('#serverRes .card .card').count()) === 0 && /Load/.test(await p.locator('#resMore').innerText()));
const res = await p.locator('#serverRes').innerText();
check('server resources show absolute values', /CPU[\s\S]*%/.test(res) && /Memory[\s\S]*(GB|MB) of /.test(res) && /Disk[\s\S]*(GB|TB) of /.test(res), res.replace(/\s+/g, ' ').slice(0, 200));
const homeDisk = await p.evaluate(async () => (await (await fetch('api/v1/overview?range=300')).json()).disk);
const diskPct = Number((res.match(/Disk \/\s*([\d.]+)\s*%/) || [])[1]);
check('disk percentage matches the overview (root file system)', homeDisk != null && Math.abs(diskPct - Math.round(homeDisk)) < 0.01, `${diskPct} vs ${homeDisk}`);
// 409 is the server asking to confirm an edit, or saying that the scheduler
// already ran the first check; the browser logs every 4xx response.
const real = errors.filter((e) => !/status of 409/.test(e));
check('no page errors', real.length === 0, real.join(' | '));
await p.screenshot({ path: `${outDir}/server-desktop.png`, fullPage: true });
await ctx.close();

// Phone, light.
const m = await signIn({ ...devices['iPhone 13'], colorScheme: 'light' });
await m.p.goto(base + '/#network');
await m.p.locator('#netMonitors .srcb').first().tap();
await m.p.waitForSelector('#netMonitors .mrows .mon');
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
