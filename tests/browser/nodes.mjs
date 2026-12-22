// Nodes page end to end: the operator pairs a real server node through the UI
// (Connect node), the node process (a second local IVM instance, synthetic)
// joins with the shown code and sends heartbeats; the page shows it online
// with real resources, Network can check from it, and removing works.
// Usage: node tests/browser/nodes.mjs <base-url> <evidence-dir> <ivm-binary>
import { createRequire } from 'node:module';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { execFileSync, spawn } from 'node:child_process';
const require = createRequire(import.meta.url);
const { chromium } = require('playwright');

const [base, outDir, bin] = process.argv.slice(2);
fs.mkdirSync(outDir, { recursive: true });
const results = [];
const check = (name, ok, detail = '') => { results.push({ name, ok: !!ok, detail }); console.log(`${ok ? 'PASS' : 'FAIL'} ${name}${detail ? ' — ' + detail : ''}`); };
const browser = await chromium.launch({ channel: 'chrome', headless: true });
const ctx = await browser.newContext({ ignoreHTTPSErrors: true, viewport: { width: 1280, height: 900 }, colorScheme: 'dark' });
await ctx.grantPermissions(['clipboard-read', 'clipboard-write'], { origin: new URL(base).origin });
const p = await ctx.newPage();
const errors = [];
p.on('pageerror', (e) => errors.push(String(e)));
p.on('console', (m) => { if (m.type() === 'error') errors.push(m.text()); });
await p.goto(base + '/login');
await p.focus('#pin-input');
await p.keyboard.type('01258947', { delay: 15 });
await p.waitForURL(base + '/', { timeout: 10000 });

check('Nodes is in the navigation', await p.locator('#side a[href="#agents"]').count() === 1);
// The row says "Loading…" until the first answer.
await p.waitForFunction(() => /Server nodes(?!\s*Loading)/.test(document.getElementById('ovServices')?.textContent || ''), null, { timeout: 15000 });
check('Overview service health lists server nodes honestly (none paired)', /Server nodes\s*No node paired/.test(await p.locator('#ovServices').innerText()));
await p.goto(base + '/#agents');
await p.waitForSelector('#agentsView [data-nd=join]');
check('empty Nodes page says no node is paired', /No server node is paired yet/.test(await p.locator('#agentsView').innerText()));
check('Mother, server nodes and VPN panel nodes are separate sections', (await p.locator('#agentsView .nsec h2').allInnerTexts()).join('|') === 'Mother server|Server nodes|VPN panel nodes');
await p.click('#agentsView [data-nd=join]');
await p.click('#ndForm button[type=submit]');
check('a missing name is explained at the field', /name/.test(await p.textContent('#ndErrN')));
await p.fill('#ndForm [name=name]', 'Edge 01');
await p.fill('#ndForm [name=ip]', '999.0.0.1');
await p.click('#ndForm button[type=submit]');
check('reject invalid IP', !!(await p.textContent('#ndErr')));
await p.fill('#ndForm [name=ip]', '127.0.0.1');
await p.click('#ndForm button[type=submit]');
await p.waitForSelector('[data-nd=copy]');
const clip = () => p.evaluate(() => navigator.clipboard.readText());
const wait = () => p.innerText('#ndWait');
check('nothing is claimed before the command is used', (await p.getAttribute('#ndMap', 'data-state')) === 'idle' && /Ready to copy/.test(await wait()));
await p.click('[data-nd=copy]');
const first = await clip();
const CODE = /--code-stdin <<< '([2-9A-HJ-NP-Z]{5}-[2-9A-HJ-NP-Z]{5})'/;
execFileSync('bash', ['-n'], { input: first });
check('one command installs if needed and joins with pinned CA', CODE.test(first) && first.includes('install.sh') && first.includes('--node --yes') && /--ca-sha256 [0-9a-f]{64}/.test(first));
check('one copy action, code hidden from view', await p.locator('[data-nd=copy]').count() === 1 && !(await p.innerText('#sheet')).includes(first.match(CODE)[1]));
await p.waitForTimeout(450);
check('copying folds the command away and shows the connection', (await p.getAttribute('#ndMap', 'data-state')) === 'waiting' && /Waiting for the remote server/.test(await wait()) && (await p.locator('#ndSetup').evaluate((e) => e.offsetHeight)) < 4);
await p.click('[data-nd=show]'); await p.waitForTimeout(400);
check('Show command brings the same command back', (await p.textContent('#ndCmd')) === first && (await p.locator('#ndSetup').evaluate((e) => e.offsetHeight)) > 60);
await p.click('#ndBtns [data-act=close]');
await p.waitForSelector('#agentsView .nwait [data-nd=resume]');
check('closing the sheet keeps the request waiting', /Edge 01/.test(await p.innerText('#agentsView .nwait')));
check('the code is in no browser storage', !(await p.evaluate(() => JSON.stringify(localStorage) + JSON.stringify(sessionStorage) + document.cookie)).includes(first.match(CODE)[1]));
// After a reload the command cannot be shown again, only replaced.
await p.reload(); await p.waitForSelector('#agentsView .nwait [data-nd=renew]');
await p.click('#agentsView .nwait [data-nd=renew]');
await p.waitForSelector('[data-nd=copy]'); await p.click('[data-nd=copy]');
const join = await clip(), code = join.match(CODE)[1];
check('a new command replaces the old one', join !== first && (await (await p.request.get(base + '/api/v1/agents')).json()).pending.length === 1);
const oldTry = await p.request.post(base + '/agent/v1/join', { data: { code: first.match(CODE)[1], hostname: 'x', version: '1' } });
check('the replaced command no longer works', oldTry.status() >= 400, String(oldTry.status()));

// The node: a second local instance that runs the shown command.
const w = fs.mkdtempSync(path.join(os.tmpdir(), 'ivm-node-'));
execFileSync(bin, ['--config', `${w}/c.toml`, 'init', '--state-dir', `${w}/s`]);
const server = join.match(/--server '([^']+)'/)[1], pin = join.match(/--ca-sha256 (\S+)/)[1];
// Map only the test process to root inside a temporary user namespace.
const joinExec = process.getuid() === 0 ? [bin] : ['unshare', '-Ur', '--', bin];
const out = execFileSync(joinExec[0], [...joinExec.slice(1), '--config', `${w}/c.toml`, 'node', 'join', '--server', server, '--ca-sha256', pin, '--code-stdin'], { input: code + '\n', encoding: 'utf8' });
check('the node joins with the shown command and code', /Paired as "Edge 01"/.test(out), out.trim());
const start = () => spawn(bin, ['--config', `${w}/c.toml`, 'run'], { stdio: 'ignore' });
let node = start();
try {
  const seen = [];
  await p.waitForFunction(() => { const s = document.getElementById('ndMap')?.dataset.state; (window.__st ||= []).at(-1) !== s && window.__st.push(s); return s === 'online'; }, null, { timeout: 30000, polling: 100 });
  seen.push(...await p.evaluate(() => window.__st));
  check('the sheet confirms only the real first heartbeat', /Node connected/.test(await wait()) && /Host name/.test(await p.innerText('#ndNotice')), seen.join(' > '));
  await p.screenshot({ path: path.join(outDir, 'node-connected.png') });
  await p.click('#ndBtns [data-act=close]');
  await p.waitForFunction(() => /Online/.test(document.querySelector('#agentsView [data-agent]')?.textContent || ''), null, { timeout: 15000 });
  check('nothing is waiting to join any more', !(await p.locator('.nwait').count()));
  const row = await p.locator('#agentsView [data-agent]').innerText();
  check('node card: online, heartbeat age, resources, version', /Edge 01/.test(row) && /Heartbeat \d+ s ago/.test(row) && /CPU\s*[\d.]+%/.test(row) && /Memory\s*[\d.]+%/.test(row) && /0 monitors/.test(row) && /v\d/.test(row), row.replace(/\n/g, ' '));
  // Card menu: rename.
  await p.click('#agentsView [data-agent] [data-nd=menu]');
  const its = (await p.locator('.pop:not([inert]) [role=menuitem]').allInnerTexts()).join('|');
  check('card menu: details, name, log, monitors, reconnect, remove', ['View details', 'Edit name', 'Connection log', 'Assigned monitors', 'Reconnect', 'Remove node'].every((x) => its.includes(x)), its);
  await p.click('.pop:not([inert]) [role=menuitem]:has-text("Edit name")');
  await p.fill('#ndRename [name=name]', 'Edge 02'); await p.click('#ndRename button');
  await p.waitForFunction(() => /Edge 02/.test(document.querySelector('#agentsView [data-agent]')?.textContent || ''));
  // Reconnect: a new command for the same node; nothing is added.
  await p.click('#agentsView [data-agent] [data-nd=menu]'); await p.click('.pop:not([inert]) [role=menuitem]:has-text("Reconnect")');
  await p.click('#ndForm button[type=submit]'); await p.waitForSelector('[data-nd=copy]'); await p.click('[data-nd=copy]');
  const c2 = (await clip()).match(CODE)[1];
  execFileSync(joinExec[0], [...joinExec.slice(1), '--config', `${w}/c.toml`, 'node', 'join', '--server', server, '--ca-sha256', pin, '--code-stdin'], { input: c2 + '\n', encoding: 'utf8' });
  // An installed node restarts its service itself after joining.
  await new Promise((f) => { node.once('exit', f); node.kill('SIGTERM'); }); node = start();
  await p.waitForFunction(() => document.getElementById('ndMap')?.dataset.state === 'online', null, { timeout: 45000 });
  const again = (await (await p.request.get(base + '/api/v1/agents')).json()).agents;
  check('reconnecting keeps the same node', again.length === 1 && again[0].name === 'Edge 02');
  await p.click('#ndBtns [data-act=close]');
  // Withdraw.
  await p.click('#agentsView [data-nd=join]'); await p.fill('#ndForm [name=name]', 'Never'); await p.fill('#ndForm [name=ip]', '192.0.2.4'); await p.click('#ndForm button[type=submit]');
  await p.waitForSelector('[data-nd=copy]'); await p.click('#sheet [data-act=close]'); await p.waitForSelector('.nwait');
  await p.click('.nwait [data-nd=wmenu]'); await p.click('.pop:not([inert]) [role=menuitem]:has-text("Withdraw")');
  await p.waitForFunction(() => !document.querySelector('.nwait'), null, { timeout: 8000 });
  check('a pending request can be withdrawn', !(await (await p.request.get(base + '/api/v1/agents')).json()).pending.length);
  await p.click('#agentsView [data-agent] .nname');
  await p.waitForSelector('#ndLog .tline', { timeout: 10000 });
  const det = await p.locator('#agentsView').innerText();
  check('connection log shows recorded events only', /Latest heartbeat received/.test(det) && /Node paired/.test(det) && !/threshold exceeded/.test(det));
  check('node page: state, address, resources', /Online/.test(det) && /Connects from\s*127\.0\.0\.1/.test(det) && /Disk\s*[\d.]+%/.test(det) && /Offline after\s*\d+ s/.test(det), det.slice(0, 300).replace(/\n/g, ' '));
  await p.screenshot({ path: path.join(outDir, 'node-detail.png') });
  // Network: check from the node.
  await p.goto(base + '/#network');
  await p.waitForSelector('#netMonitors [data-mact=add]:visible');
  await p.click('#netMonitors [data-mact=add]:visible');
  check('Add monitor heading does not take focus', await p.locator('#sheetTitle').evaluate(el => !el.hasAttribute('tabindex') && el !== document.activeElement && getComputedStyle(el).outlineStyle === 'none'));
  await p.waitForFunction(() => [...(document.querySelector('#nform [name=src]')?.options || [])].some((o) => o.textContent === 'Edge 02'), null, { timeout: 8000 });
  await p.click('[aria-label^="Check from"]'); await p.click('.pop [role=option]:has-text("Edge 02")');
  check('Check from selects the paired node', (await p.inputValue('#nform [name=src]')) !== 'mother');
  await p.click('[aria-label="Protocol"] button:has-text("DNS")');
  check('inline DNS choice shows record type', await p.isVisible('#nform [name=record]'));
  await p.keyboard.press('Escape');
} finally {
  node.kill('SIGTERM');
}
// Remove on the Mother.
await p.goto(base + '/#agents');
await p.waitForSelector('#agentsView [data-agent]');
await p.click('#agentsView [data-agent] [data-nd=menu]');
await p.click('.pop:not([inert]) [role=menuitem]:has-text("Remove node")');
check('removing asks first', /access stops at once/.test(await p.innerText('#sheet')) && (await (await p.request.get(base + '/api/v1/agents')).json()).agents.length === 1);
await p.click('[data-nd=removeyes]');
await p.waitForFunction(() => /No server node is paired yet/.test(document.getElementById('agentsView')?.textContent || ''), null, { timeout: 10000 });
check('removing the node empties the list', true);
// Settings → Location data: table version, both switches (default on), save.
await p.evaluate(() => { location.hash = '#settings'; });
await p.click('details.setrow:has(#geoip) summary');
await p.waitForSelector('#geoip [data-nact=geo-dns]');
const geo = await p.locator('#geoip').innerText();
check('location data shows the table and both switches on', /iptoasn-country 2\.3\.\d+ · built in/.test(geo) && (await p.getAttribute('#geoip [data-nact=geo-auto]', 'aria-checked')) === 'true' && (await p.getAttribute('#geoip [data-nact=geo-dns]', 'aria-checked')) === 'true', geo.replace(/\s+/g, ' ').slice(0, 160));
await p.click('#geoip [data-nact=geo-dns]');
await p.waitForFunction(() => document.querySelector('#geoip [data-nact=geo-dns]')?.getAttribute('aria-checked') === 'false', null, { timeout: 5000 }).catch(() => {});
const g2 = await (await p.request.get(base + '/api/v1/geoip')).json();
check('turning host-name resolution off is saved', g2.resolve_hostnames === false && g2.auto_update === true);
await p.click('#geoip [data-nact=geo-dns]');
check('no page or console errors', errors.length === 0, errors.join(' | '));
fs.rmSync(w, { recursive: true, force: true });
await browser.close();
const passed = results.filter((r) => r.ok).length;
console.log(`${passed}/${results.length} passed`);
process.exit(passed === results.length ? 0 : 1);
