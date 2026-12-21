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
await p.waitForFunction(() => /Server nodes/.test(document.getElementById('ovServices')?.textContent || ''), null, { timeout: 15000 });
check('Overview service health lists server nodes honestly (none paired)', /Server nodes\s*No node paired/.test(await p.locator('#ovServices').innerText()));
await p.goto(base + '/#agents');
await p.waitForSelector('#agentsView [data-nd=join]');
check('empty Nodes page says no node is paired', /No server node is paired yet/.test(await p.locator('#agentsView').innerText()));
await p.click('#agentsView [data-nd=join]');
await p.fill('#ndForm [name=name]', 'Edge 01');
await p.fill('#ndForm [name=ip]', '999.0.0.1');
await p.click('#ndForm button[type=submit]');
check('reject invalid IP', !!(await p.textContent('#ndErr')));
await p.fill('#ndForm [name=ip]', '127.0.0.1');
await p.click('#ndForm button[type=submit]');
await p.click('[data-nd=copy]');
const join = await p.evaluate(() => navigator.clipboard.readText());
execFileSync('bash', ['-n'], {input: join});
const code = join.match(/--code-stdin <<< '([2-9A-HJ-NP-Z]{5}-[2-9A-HJ-NP-Z]{5})'/)?.[1];
check('one command installs if needed and joins with pinned CA', !!code && join.includes('install.sh') && join.includes('--node --yes') && /--ca-sha256 [0-9a-f]{64}/.test(join));
check('one copy action, code hidden from view', await p.locator('[data-nd=copy]').count() === 1 && !(await p.innerText('#sheet')).includes(code));

await p.waitForSelector('#ndConnecting');
check('copy opens connecting state', await p.isVisible('#ndConnecting') && !(await p.isVisible('#ndSetup')));
await p.keyboard.press('Escape');
await p.click('[data-nd=resume]');
check('waiting row reopens the same command', await p.textContent('.nodeCommand code') === join);
await p.click('[data-nd=copy]');
check('second copy is identical', (await p.evaluate(() => navigator.clipboard.readText())) === join);

// The node: a second local instance that runs the shown command.
const w = fs.mkdtempSync(path.join(os.tmpdir(), 'ivm-node-'));
execFileSync(bin, ['--config', `${w}/c.toml`, 'init', '--state-dir', `${w}/s`]);
const server = join.match(/--server '([^']+)'/)[1], pin = join.match(/--ca-sha256 (\S+)/)[1];
// Map only the test process to root inside a temporary user namespace.
const joinExec = process.getuid() === 0 ? [bin] : ['unshare', '-Ur', '--', bin];
const out = execFileSync(joinExec[0], [...joinExec.slice(1), '--config', `${w}/c.toml`, 'node', 'join', '--server', server, '--ca-sha256', pin, '--code-stdin'], { input: code + '\n', encoding: 'utf8' });
check('the node joins with the shown command and code', /Paired as "Edge 01"/.test(out), out.trim());
const node = spawn(bin, ['--config', `${w}/c.toml`, 'run'], { stdio: 'ignore' });
try {
  await p.waitForFunction(() => /Node connected · heartbeat received/.test(document.getElementById('ndWait')?.textContent || ''), null, { timeout: 30000 });
  check('the pairing sheet confirms the first heartbeat', true);
  await p.waitForSelector('[data-nd=resume]', {state:'detached'});
  check('used command is gone', !(await p.locator('#ndSetup').count()));
  await p.keyboard.press('Escape');
  await p.waitForFunction(() => /Online/.test(document.querySelector('#agentsView [data-agent]')?.textContent || ''), null, { timeout: 15000 });
  const row = await p.locator('#agentsView [data-agent]').innerText();
  check('node row: online, heartbeat age, CPU and memory', /Edge 01/.test(row) && /Heartbeat · \d+ s ago/.test(row) && /CPU [\d.]+%/.test(row) && /Memory [\d.]+%/.test(row), row.replace(/\n/g, ' '));
  await p.click('#agentsView [data-agent]');
  await p.waitForFunction(() => /IVM agent/.test(document.getElementById('agentsView')?.textContent || ''), null, { timeout: 10000 });
  const det = await p.locator('#agentsView').innerText();
  check('connection log shows the recorded heartbeat and server threshold', /Connection log/.test(det) && /Offline threshold/.test(det) && /Last heartbeat/.test(det));
  check('node page: state, source, host name, resources', /Online/.test(det) && /IVM agent/.test(det) && /Connects from\s*127\.0\.0\.1/.test(det) && /Disk \/\s*[\d.]+%/.test(det), det.slice(0, 300).replace(/\n/g, ' '));
  await p.screenshot({ path: path.join(outDir, 'node-detail.png') });
  // Network: check from the node.
  await p.goto(base + '/#network');
  await p.waitForSelector('#netMonitors [data-mact=add]:visible');
  await p.click('#netMonitors [data-mact=add]:visible');
  check('Add monitor heading does not take focus', await p.locator('#sheetTitle').evaluate(el => !el.hasAttribute('tabindex') && el !== document.activeElement && getComputedStyle(el).outlineStyle === 'none'));
  await p.waitForFunction(() => [...(document.querySelector('#nform [name=src]')?.options || [])].some((o) => o.textContent === 'Edge 01'), null, { timeout: 8000 });
  await p.click('[aria-label^="Check from"]'); await p.click('.pop [role=option]:has-text("Edge 01")');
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
await p.click('#agentsView [data-agent]');
await p.waitForSelector('#agentsView [data-nd=remove]');
p.once('dialog', (d) => d.accept());
await p.click('#agentsView [data-nd=remove]');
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
