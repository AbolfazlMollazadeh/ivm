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
import { signIn } from './signin.mjs';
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
await signIn(p, base);

const row = (n) => p.locator('.t-nodes .tb .tr', { hasText: n });
const agents = async () => (await p.request.get(base + '/api/v1/agents')).json();
const menu = async (n, item) => { await row(n).locator('.c-menu button').click(); await p.click(`.pop:not([inert]) [role=menuitem]:has-text("${item}")`); };
check('Nodes is in the navigation', await p.locator('#side a[href="#agents"]').count() === 1);
await p.waitForSelector('#avail, #start', { timeout: 15000 });
check('Overview does not claim nodes that do not exist', await p.evaluate(() => document.querySelector('#start') ? !!document.querySelector('#start a[href="#agents"]') : /Servers\s*1 \/ 1 online/.test(document.querySelector('#avail').innerText)), await p.locator('#page').innerText());
await p.goto(base + '/#agents');
await p.waitForSelector('#page [data-nd=join]');
check('empty Nodes page: only this server, and what a node is for', (await p.locator('.t-nodes .tb .tr').count()) === 1 && /Mother server/.test(await row('Mother server').innerText()) && /No other server is connected/.test(await p.locator('#page').innerText()));
await p.click('#page [data-nd=join]');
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
const steps = () => p.locator('#ndSteps li').evaluateAll((l) => l.map((e) => e.className + ':' + e.textContent).join(' | '));
check('nothing is claimed before the command is used', /^run:Waiting for the command to run/.test(await steps()) && !/(^| )ok:/.test(await steps()), await steps());
await p.click('[data-nd=copy]');
const first = await clip();
const CODE = /--code-stdin <<< '([2-9A-HJ-NP-Z]{5}-[2-9A-HJ-NP-Z]{5})'/;
execFileSync('bash', ['-n'], { input: first });
check('one command installs if needed and joins with pinned CA', CODE.test(first) && first.includes('install.sh') && first.includes('--node --yes') && /--ca-sha256 [0-9a-f]{64}/.test(first));
check('one copy action, code hidden from view', await p.locator('[data-nd=copy]').count() === 1 && !(await p.innerText('#sheet')).includes(first.match(CODE)[1]));
await p.click('[data-nd=show]');
check('Show reveals the same command', (await p.textContent('#ndCmd')) === first);
await p.click('#ndBtns [data-act=close]');
await p.waitForSelector('.t-nodes [data-wait]');
check('closing the sheet keeps the request waiting', /Edge 01/.test(await p.innerText('.t-nodes [data-wait]')) && /Waiting/.test(await p.innerText('.t-nodes [data-wait]')));
await menu('Edge 01', 'Show command');
check('the command can be shown again in this page', (await p.textContent('#ndCmd')) === first);
await p.click('#ndBtns [data-act=close]');
check('the code is in no browser storage', !(await p.evaluate(() => JSON.stringify(localStorage) + JSON.stringify(sessionStorage) + document.cookie)).includes(first.match(CODE)[1]));
// After a reload the command cannot be shown again, only replaced.
await p.reload(); await p.waitForSelector('.t-nodes [data-wait]');
await row('Edge 01').locator('.c-menu button').click();
check('a reload forgets the command', !/Show command/.test((await p.locator('.pop [role=menuitem]').allInnerTexts()).join('|')));
await p.click('.pop:not([inert]) [role=menuitem]:has-text("New command")');
await p.waitForSelector('[data-nd=copy]'); await p.click('[data-nd=copy]');
const join = await clip(), code = join.match(CODE)[1];
check('a new command replaces the old one', join !== first && (await agents()).pending.length === 1);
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
  const online = () => p.waitForFunction(() => document.querySelectorAll('#ndSteps li.ok').length === 2, null, { timeout: 45000 });
  await online();
  check('the sheet confirms only the real first report', /Edge 01 is connected/.test(await p.innerText('#ndNotice')) && (await agents()).agents[0].state === 'online', await steps());
  check('the used command is no longer on the page', !(await p.isVisible('#ndSetup')) && !(await p.textContent('#sheet')).includes(code));
  await p.screenshot({ path: path.join(outDir, 'node-connected.png') });
  await p.click('#ndBtns button[data-act=close]');
  await p.waitForFunction(() => /Online/.test(document.querySelector('.t-nodes [data-agent]')?.textContent || ''), null, { timeout: 15000 });
  check('nothing is waiting to join any more', !(await p.locator('.t-nodes [data-wait]').count()));
  await p.waitForFunction(() => / ms/.test(document.querySelector('.t-nodes [data-agent] .c-num')?.textContent || ''), null, { timeout: 75000 });
  const text = (await p.locator('.t-nodes [data-agent]').innerText()).replace(/\s+/g, ' ');
  check('one row: name, status, measured latency, last seen, no problem', /Edge 01/.test(text) && /Online/.test(text) && / ms/.test(text) && /(\d+ s ago|just now)/.test(text) && /—$/.test(text.trim()), text);
  await row('Edge 01').locator('.c-menu button').click();
  const its = (await p.locator('.pop:not([inert]) [role=menuitem]').allInnerTexts()).join('|');
  check('row menu: diagnose, monitors, rename, reconnect, remove', ['Diagnose', 'Show its monitors', 'Rename', 'Reconnect', 'Remove node'].every((x) => its.includes(x)), its);
  await p.keyboard.press('Escape'); await p.waitForTimeout(200);
  await menu('Edge 01', 'Rename');
  await p.fill('#ndRename [name=name]', ''); await p.click('#ndRename button[type=submit]');
  check('an empty name is refused', /Enter a name/.test(await p.innerText('#ndErrR')));
  await p.fill('#ndRename [name=name]', 'Edge 02'); await p.click('#ndRename button[type=submit]');
  await row('Edge 02').waitFor();
  // Reconnect: a new command for the same node; nothing is added.
  await menu('Edge 02', 'Reconnect');
  await p.click('#ndForm button[type=submit]'); await p.waitForSelector('[data-nd=copy]'); await p.click('[data-nd=copy]');
  const c2 = (await clip()).match(CODE)[1];
  execFileSync(joinExec[0], [...joinExec.slice(1), '--config', `${w}/c.toml`, 'node', 'join', '--server', server, '--ca-sha256', pin, '--code-stdin'], { input: c2 + '\n', encoding: 'utf8' });
  // An installed node restarts its service itself after joining.
  await new Promise((f) => { node.once('exit', f); node.kill('SIGTERM'); }); node = start();
  await online();
  const again = (await agents()).agents;
  check('reconnecting keeps the same node', again.length === 1 && again[0].name === 'Edge 02');
  await p.click('#ndBtns button[data-act=close]');
  // Withdraw.
  await p.click('#page [data-nd=join]'); await p.fill('#ndForm [name=name]', 'Never'); await p.fill('#ndForm [name=ip]', '192.0.2.4'); await p.click('#ndForm button[type=submit]');
  await p.waitForSelector('[data-nd=copy]'); await p.click('#sheet [data-act=close]'); await p.waitForSelector('.t-nodes [data-wait]');
  await menu('Never', 'Withdraw'); await p.click('[data-act=askyes]');
  await p.waitForFunction(() => !document.querySelector('.t-nodes [data-wait]'), null, { timeout: 8000 });
  check('a pending request can be withdrawn', !(await agents()).pending.length);
  // Detail.
  await row('Edge 02').locator('a').first().click();
  await p.waitForSelector('#page .tline', { timeout: 10000 });
  await p.click('details[data-k=about] summary');
  const det = (await p.locator('#page').innerText()).replace(/\s+/g, ' ');
  check('connection history shows recorded events only', /Paired/.test(det) && !/Went offline/.test(det));
  check('node page: state, address, resources, details', /Online/.test(det) && /127\.0\.0\.1/.test(det) && /CPU [\d.]+%/.test(det) && /Memory [\d.]+%/.test(det) && /Disk space in use [\d.]+%/.test(det) && /IVM version \d/.test(det) && /Counts as offline after \d+ s/.test(det), det.slice(0, 700));
  await p.screenshot({ path: path.join(outDir, 'node-detail.png') });
  await p.click('#page [data-diag=node]');
  await p.waitForSelector('#diag [data-diag-again]', { timeout: 100000 });
  const dg = (await p.innerText('#diag')).replace(/\s+/g, ' ');
  check('Diagnose works for a node', /No problem found|Most likely cause/.test(dg) && !/could not|No result/.test(dg), dg.slice(0, 400));
  await p.click('#sheet [data-act=close] >> nth=0');
  // A monitor that runs on this node.
  await p.click('#page [data-net=add]'); await p.waitForSelector('#nform');
  check('dialog heading does not take focus', await p.locator('#sheetTitle').evaluate(el => !el.hasAttribute('tabindex') && el !== document.activeElement && getComputedStyle(el).outlineStyle === 'none'));
  await p.waitForFunction(() => document.querySelector('#nform [name=src]')?.selectedOptions[0]?.textContent === 'Edge 02', null, { timeout: 8000 });
  check('Add monitor on a node page selects that node', true);
  await p.click('#sheet [data-act=close]');
} finally {
  node.kill('SIGTERM');
}
// Without reports the node goes offline by itself, with its reason in the list.
await p.goto(base + '/#agents');
await p.waitForFunction(() => document.querySelector('.t-nodes [data-agent]')?.dataset.state === 'offline', null, { timeout: 150000 });
const gone = (await p.locator('.t-nodes [data-agent]').innerText()).replace(/\s+/g, ' ');
check('a silent node is shown offline with the time since its last report', /Offline/.test(gone) && /No report for/.test(gone) && !/ ms/.test(gone), gone);
// Remove on the Mother.
await menu('Edge 02', 'Remove node');
check('removing asks first', /access stops at once/.test(await p.innerText('#sheet')) && (await agents()).agents.length === 1);
await p.click('[data-act=askyes]');
await p.waitForFunction(() => /No other server is connected/.test(document.querySelector('#page')?.textContent || ''), null, { timeout: 10000 });
check('removing the node empties the list', (await agents()).agents.length === 0);
// Settings → Location data: table version, both switches (default on), save.
await p.click('#side a[href="#settings"]');
await p.click('details[data-k=adv] summary'); await p.click('[data-set=geo]');
await p.waitForSelector('[data-set=geo-dns]');
const geo = await p.locator('#sheet').innerText();
check('location data shows the table and both switches on', /iptoasn-country 2\.3\.\d+/.test(geo) && (await p.getAttribute('[data-set=geo-auto]', 'aria-checked')) === 'true' && (await p.getAttribute('[data-set=geo-dns]', 'aria-checked')) === 'true', geo.replace(/\s+/g, ' ').slice(0, 160));
await p.click('[data-set=geo-dns]');
await p.waitForFunction(() => document.querySelector('[data-set=geo-dns]')?.getAttribute('aria-checked') === 'false', null, { timeout: 5000 }).catch(() => {});
const g2 = await (await p.request.get(base + '/api/v1/geoip')).json();
check('turning host-name resolution off is saved', g2.resolve_hostnames === false && g2.auto_update === true);
await p.click('[data-set=geo-dns]');
await p.waitForFunction(() => document.querySelector('[data-set=geo-dns]')?.getAttribute('aria-checked') === 'true', null, { timeout: 5000 });
check('no page or console errors', errors.length === 0, errors.join(' | '));
fs.rmSync(w, { recursive: true, force: true });
await browser.close();
const passed = results.filter((r) => r.ok).length;
console.log(`${passed}/${results.length} passed`);
process.exit(passed === results.length ? 0 : 1);
