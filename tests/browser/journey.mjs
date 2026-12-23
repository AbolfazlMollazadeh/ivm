// The way of a new operator through the dashboard, without any manual: first
// sign-in, the first monitor, a second server, a problem from alert to answer,
// and Telegram. Real engine, a real node and a local stand-in for Telegram.
// Needs an engine built with `--features test-hooks`, see run.sh.
//   node journey.mjs BASE EVIDENCE BINARY server.pem server.key API-PORT WEB-PORT
import { createRequire } from 'node:module';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import https from 'node:https';
import net from 'node:net';
import { execFileSync, spawn } from 'node:child_process';
import { signIn } from './signin.mjs';
const { chromium } = createRequire(import.meta.url)('playwright');
const [base, out, bin, cert, key, apiPort, webPort] = process.argv.slice(2);
fs.mkdirSync(out, { recursive: true });
let bad = 0;
const check = (n, ok, d = '') => { console.log(`${ok ? 'PASS' : 'FAIL'} ${n}${d && !ok ? ' — ' + d : ''}`); if (!ok) bad++; };

// Telegram: the bot answers, and the operator presses Start with the code of the link.
const sent = []; let start = null;
const api = https.createServer({ cert: fs.readFileSync(cert), key: fs.readFileSync(key) }, async (q, r) => {
  let raw = ''; for await (const c of q) raw += c;
  const m = q.url.split('/').pop(), body = raw ? JSON.parse(raw) : {}, ok = (result) => { r.setHeader('Content-Type', 'application/json'); r.end(JSON.stringify({ ok: true, result })); };
  if (m === 'getMe') return ok({ id: 1, is_bot: true, username: 'ivm_test_bot' });
  if (m === 'getWebhookInfo') return ok({ url: '' });
  if (m === 'getChat') return ok({ id: body.chat_id, type: 'private' });
  if (m === 'getUpdates') return ok(start && body.offset <= 1 ? [{ update_id: 1, message: { message_id: 1, date: Math.floor(Date.now() / 1000), text: '/start ' + start, chat: { id: 42, type: 'private', first_name: 'Sam' }, from: { id: 42, first_name: 'Sam' } } }] : []);
  if (m === 'sendMessage') sent.push(body.text);
  return ok({ message_id: sent.length + 1 });
});
await new Promise((r) => api.listen(+apiPort, '127.0.0.1', r));
// A service that the operator will stop later.
let shop = net.createServer((s) => s.end()); await new Promise((r) => shop.listen(+webPort, '127.0.0.1', r));

const b = await chromium.launch({ channel: 'chrome', headless: true });
const ctx = await b.newContext({ ignoreHTTPSErrors: true, viewport: { width: 1280, height: 900 }, colorScheme: 'dark' });
await ctx.grantPermissions(['clipboard-read', 'clipboard-write'], { origin: new URL(base).origin });
const p = await ctx.newPage(); p.setDefaultTimeout(20000);
const errors = []; p.on('pageerror', (e) => errors.push(e.stack));
const text = async (s = '#page') => (await p.locator(s).innerText()).replace(/\s+/g, ' ');
const nav = (r) => p.click(`#side a[href="#${r}"]`);
const closed = () => p.waitForFunction(() => !document.querySelector('#sheet').open);
let node, dir;
try {
  // 1. First sign-in: the first page says what to do.
  await p.goto(base + '/login'); await signIn(p, base);
  await p.waitForSelector('#start');
  const first = await text();
  check('the first page explains the next steps', /Get started/.test(first) && /Add/.test(await text('#start')), first.slice(0, 400));
  check('nothing is called healthy before anything is checked', !/Everything works/.test(await text('#verdict')), await text('#verdict'));
  await p.screenshot({ path: `${out}/journey-1-start.png` });

  // 2. The first monitor, from the link on that page.
  await p.locator('#start a[href="#network"]').first().click(); await p.click('#page [data-net=add]'); await p.waitForSelector('#nform');
  await p.click('#nform [data-mproto=tcp]');
  await p.fill('#nform [name=host]', '127.0.0.1'); await p.fill('#nform [name=port]', webPort); await p.fill('#nform [name=name]', 'My service');
  await p.selectOption('#nform [name=interval_s]', '30');
  await p.click('#nform [type=submit]'); await closed();
  await p.waitForFunction(() => /Healthy/.test(document.querySelector('.t-net .tb .tr')?.innerText || ''));
  check('the first monitor shows its result without another step', /1 of 1 monitor healthy/.test(await text()), await text());

  // 3. A second server.
  await nav('agents'); await p.click('#page [data-nd=join]'); await p.fill('#ndForm [name=name]', 'Second server');
  await p.click('#ndForm [type=submit]'); await p.waitForSelector('[data-nd=copy]');
  check('the steps for the other server are listed in order', (await p.locator('#ndSetup ol li').count()) === 3 && /root/.test(await text('#ndSetup')));
  await p.click('[data-nd=copy]'); const cmd = await p.evaluate(() => navigator.clipboard.readText());
  dir = fs.mkdtempSync(path.join(os.tmpdir(), 'ivm-node-')); const c = ['--config', `${dir}/c.toml`];
  execFileSync(bin, [...c, 'init', '--state-dir', `${dir}/s`]);
  const root = process.getuid() === 0 ? [bin] : ['unshare', '-Ur', '--', bin];
  execFileSync(root[0], [...root.slice(1), ...c, 'node', 'join', '--server', cmd.match(/--server '([^']+)'/)[1], '--ca-sha256', cmd.match(/--ca-sha256 (\S+)/)[1], '--code-stdin'], { input: cmd.match(/<<< '([^']+)'/)[1] + '\n' });
  node = spawn(bin, [...c, 'run'], { stdio: 'ignore' });
  await p.waitForFunction(() => /is connected/.test(document.querySelector('#ndNotice')?.innerText || ''), null, { timeout: 45000 });
  check('the page says when the server is connected; its address was not needed', true);
  await p.click('#sheet [data-act=close] >> nth=0'); await closed();

  // 4. Telegram, from the token to the test message.
  await nav('bot'); await p.waitForSelector('#tgpair');
  check('the way to a bot is explained in steps', (await p.locator('#page .card ol li').count()) === 3 && /BotFather/.test(await text()) && !(await p.isVisible('#pxForm [name=host]')));
  await p.fill('#tgpair [name=token]', '123456:SYNTHETIC-TOKEN'); await p.click('#tgpair [type=submit]');
  const link = await p.waitForSelector('#page .card a[href*="start="]');
  start = new URL(await link.getAttribute('href')).searchParams.get('start');
  await p.click('[data-tg=ok]');
  await p.waitForFunction(() => /@ivm_test_bot/.test(document.querySelector('#page .card h2')?.innerText || ''));
  await p.click('[data-tg=test]'); await p.waitForFunction(() => /Delivered/.test(document.querySelector('#page').innerText), null, { timeout: 45000 });
  check('Telegram is connected and the test message is shown as delivered', /Test/i.test(await text()) && sent.length > 0, await text());
  await p.screenshot({ path: `${out}/journey-2-telegram.png` });

  // 5. The service stops: alert, reason, next step, in the browser and in Telegram.
  shop.close(); await nav('home');
  await p.waitForFunction(() => /My service/.test(document.querySelector('#actProb')?.innerText || document.querySelector('#page').innerText) && /What to do/.test(document.querySelector('#page').innerText), null, { timeout: 200000 });
  const home = await text();
  check('the first page names the problem and what to do', /My service/.test(home) && /What to do: /.test(home), home.slice(0, 600));
  await p.screenshot({ path: `${out}/journey-3-problem.png` });
  await nav('alerts'); const inc = p.locator('.inc', { hasText: 'My service' }); await inc.locator('> summary').click();
  const a = (await inc.innerText()).replace(/\s+/g, ' ');
  check('the alert answers what, why, how sure and what now', /What happened .*Why it matters .*Most likely cause .*How sure IVM is .*What to do 1/.test(a.replace(/What to do /, 'What to do 1')), a);
  check('technical evidence is one step away, not in the way', !(await inc.locator('.cmd').first().isVisible().catch(() => false)) && /Evidence and technical details/.test(a));
  await p.screenshot({ path: `${out}/journey-4-alert.png` });
  await inc.locator('a', { hasText: 'Open its page' }).click(); await p.waitForSelector('#monState'); await p.click('#page [data-diag=monitor]'); await p.waitForSelector('#diag [data-diag-again]', { timeout: 100000 });
  const d = await text('#diag');
  check('Diagnose confirms it and gives a step', /What to do/.test(d) && /How sure IVM is/.test(d), d.slice(0, 500));
  await p.click('#sheet [data-act=close] >> nth=0'); await closed();
  for (let i = 0; i < 60 && !sent.some((x) => /My service/.test(x)); i++) await p.waitForTimeout(1000);
  check('the same problem arrived in Telegram', sent.some((x) => /My service/.test(x)), sent.join(' | ').slice(0, 300));
  check('no message holds a secret', !sent.some((x) => /SYNTHETIC|IvmBrowserTest01/.test(x)));

  // 6. It works again: the operator sees that too.
  shop = net.createServer((s) => s.end()); await new Promise((r) => shop.listen(+webPort, '127.0.0.1', r));
  await nav('alerts'); await p.waitForFunction(() => !/My service/.test(document.querySelector('#page').innerText), null, { timeout: 200000 });
  await p.click('[data-imode=recovered]'); await p.waitForFunction(() => /My service/.test(document.querySelector('#page').innerText));
  check('the recovery is shown', true);

  // 7. Leaving nothing behind needs a yes each time.
  await nav('bot'); await p.click('[data-tg=off]'); check('disconnecting Telegram asks first', await p.locator('[data-act=askyes]').isVisible()); await p.click('[data-act=askyes]'); await p.waitForSelector('#tgpair');
  await nav('agents'); await p.locator('.t-nodes .tr', { hasText: 'Second server' }).locator('.c-menu button').click(); await p.locator('.pop:not([inert]) .danger, .pop:not([inert]) [role=menuitem]:last-child').last().click();
  check('removing a server asks first', await p.locator('[data-act=askyes]').isVisible()); await p.click('#sheet [data-act=close] >> nth=0');
} catch (e) { check('the journey ran to its end', false, e.stack); await p.screenshot({ path: `${out}/journey-stopped.png` }).catch(() => {}); }
check('no page errors', !errors.length, errors.join(' | '));
node?.kill(); await b.close(); api.closeAllConnections(); api.close(); shop.close(); if (dir) fs.rmSync(dir, { recursive: true, force: true });
process.exit(bad ? 1 : 0);
