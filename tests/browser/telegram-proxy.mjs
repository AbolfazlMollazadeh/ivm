// Telegram Bot > Connection in a real browser, against a local fake Bot API
// and local mock proxies. Needs an engine built with `--features test-hooks`
// that was started with IVM_TEST_TELEGRAM_API=https://127.0.0.1:<API_PORT>.
// Usage: node telegram-proxy.mjs <base> <evidence> <server.pem> <server.key> <api-port>
import { createRequire } from 'node:module';
import https from 'node:https';
import net from 'node:net';
import fs from 'node:fs';
const { chromium } = createRequire(import.meta.url)('playwright');
const [BASE, EV, CERT, KEY, API_PORT] = process.argv.slice(2);
const checks = []; const check = (n, ok, d = '') => { checks.push(!!ok); console.log(`${ok ? 'PASS' : 'FAIL'} ${n}${d ? ' — ' + d : ''}`) };

const api = https.createServer({ cert: fs.readFileSync(CERT), key: fs.readFileSync(KEY) }, (q, r) => { r.setHeader('Content-Type', 'application/json'); r.end(JSON.stringify({ ok: true, result: { id: 1, is_bot: true, username: 'ivm_test_bot' } })) });
await new Promise(r => api.listen(+API_PORT, '127.0.0.1', r));
const viaProxy = new Set(), seen = [];
api.on('connection', s => { seen.push(s.remotePort) });
// SOCKS5 with user name and password.
let delay = 0;
const socks = net.createServer(async s => {
  s.on('error', () => {});
  const it = s[Symbol.asyncIterator](); const rd = async () => (await it.next()).value ?? Buffer.alloc(0);
  await rd(); s.write(Buffer.from([5, 2]));
  const a = await rd(), u = a.subarray(2, 2 + a[1]).toString(), p = a.subarray(3 + a[1]).toString();
  if (u !== 'ivm' || p !== 'browser-secret') { s.end(Buffer.from([1, 1])); return }
  s.write(Buffer.from([1, 0])); const c = await rd();
  if (delay) await new Promise(r => setTimeout(r, delay));
  const port = c.readUInt16BE(c.length - 2), up = net.connect(port, '127.0.0.1');
  up.on('error', () => s.destroy());
  up.on('connect', () => { viaProxy.add(up.localPort); s.write(Buffer.from([5, 0, 0, 1, 0, 0, 0, 0, 0, 0])); up.pipe(s) });
  for (;;) { const { value, done } = await it.next().catch(() => ({ done: true })); if (done) break; up.write(value) }
  up.end();
});
await new Promise(r => socks.listen(0, '127.0.0.1', r));
const PORT = socks.address().port;

const b = await chromium.launch({ channel: 'chrome', headless: true }); const ctx = await b.newContext({ ignoreHTTPSErrors: true, viewport: { width: 1280, height: 900 } });
const page = await ctx.newPage(); const errors = []; page.on('pageerror', e => errors.push(e.message));
const bodies = []; page.on('response', async r => { if (r.url().includes('/telegram')) bodies.push(await r.text().catch(() => '')) });
try {
  await page.goto(BASE + '/'); await page.fill('input', '01258947'); await page.keyboard.press('Enter');
  await page.waitForSelector('#side .nav'); await page.goto(BASE + '/#bot'); await page.waitForSelector('#pxForm', { state: 'attached' });
  const stored = () => page.evaluate(async () => (await (await fetch('api/v1/telegram')).json()).proxy);
  const line = () => page.locator('details[data-k=proxy] > summary').innerText();
  check('existing installations use the direct connection', /: direct$/.test(await line()) && !(await stored()));
  check('proxy fields stay out of sight until they are needed', !(await page.isVisible('#pxForm [name=host]')));
  await page.click('details[data-k=proxy] > summary');
  check('opening the section shows the fields', await page.isVisible('#pxForm [name=host]'));
  await page.click('[data-px=test]');
  check('an empty form is explained in place', (await page.locator('#pxState').innerText()).includes('host name') && await page.getAttribute('#pxForm [name=host]', 'aria-invalid') === 'true');
  const state = t => page.waitForFunction(t => document.querySelector('#pxState')?.innerText.includes(t), t, { timeout: 15000 }).then(() => true, () => false);
  const idle = () => page.waitForSelector('#pxForm:not([aria-busy])');
  // A pasted URL fills the fields.
  await page.evaluate(p => { const i = document.querySelector('#pxForm [name=host]'); i.focus(); const d = new DataTransfer(); d.setData('text', 'socks5://ivm:wrong@127.0.0.1:' + p); i.dispatchEvent(new ClipboardEvent('paste', { clipboardData: d, bubbles: true, cancelable: true })) }, PORT);
  check('a pasted proxy URL fills the fields', await page.inputValue('#pxForm [name=port]') === String(PORT) && await page.inputValue('#pxForm [name=username]') === 'ivm' && await page.inputValue('#pxForm [name=kind]') === 'socks5');
  await page.click('[data-px=test]'); check('wrong credentials are named', await state('Proxy sign-in failed')); await idle();
  await page.screenshot({ path: EV + '/tgproxy-auth.png' });
  await page.fill('#pxForm [name=password]', 'browser-secret'); delay = 500;
  await page.click('[data-px=test]'); check('the running step is shown', await state('Testing the proxy'));
  check('then Telegram is contacted', await state('Telegram through the proxy'));
  check('success shows the measured latency and that nothing is saved', await state('not saved yet') && /\d ms to Telegram/.test(await page.locator('#pxState').innerText()) && !(await stored())); await idle();
  delay = 0;
  await page.fill('#pxForm [name=port]', '1'); await page.click('#pxForm [type=submit]');
  check('an unreachable proxy is not saved', await state('Proxy not reachable')); await idle();
  await page.reload(); await page.waitForSelector('#pxForm', { state: 'attached' });
  check('nothing was stored by the failed save', /: direct$/.test(await line()) && !(await stored()));
  await page.click('details[data-k=proxy] > summary'); await page.selectOption('#pxForm [name=kind]', 'socks5');
  await page.fill('#pxForm [name=host]', '127.0.0.1'); await page.fill('#pxForm [name=port]', String(PORT));
  await page.fill('#pxForm [name=username]', 'ivm'); await page.fill('#pxForm [name=password]', 'browser-secret');
  await page.click('#pxForm [type=submit]'); check('a working proxy is saved', await state('Saved.')); await idle();
  await page.reload(); await page.waitForSelector('#pxForm');
  check('the proxy is remembered and shown as in use', /through a proxy/.test(await line()) && (await stored()).enabled === true && /never falls back/.test(await page.locator('#pxForm').innerText()));
  check('the password is never sent back', await page.inputValue('#pxForm [name=password]') === '' && !bodies.some(x => x.includes('browser-secret')));
  await page.click('[data-px=test]'); check('the stored password is used for the same proxy', await state('The proxy works')); await idle();
  await page.fill('#pxForm [name=username]', 'other'); await page.click('[data-px=test]'); check('but not for another account', await state('Proxy sign-in failed')); await idle();
  const direct = seen.filter(p => !viaProxy.has(p)).length;
  check('Telegram was never contacted directly', seen.length > 0 && direct === 0, `${direct} direct`);
  for (const w of [320, 390, 768]) { await page.setViewportSize({ width: w, height: 800 }); check(`no sideways scrolling at ${w}px`, await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)) }
  await page.setViewportSize({ width: 390, height: 844 }); await page.locator('#tgProxy').scrollIntoViewIfNeeded(); await page.locator('#tgProxy').screenshot({ path: EV + '/tgproxy-390.png' });
  await page.click('[data-px=remove]'); await page.click('#sheet [data-act=askyes]');
  await page.waitForFunction(() => /: direct$/.test(document.querySelector('details[data-k=proxy] > summary').innerText), null, { timeout: 15000 });
  check('removing asks first and returns to direct', !(await stored()));
  check('no script errors', !errors.length, errors.join(' | '));
} catch (e) { check('completed', false, e.message.slice(0, 300)); await page.screenshot({ path: EV + '/tgproxy-error.png' }) }
await b.close(); api.closeAllConnections(); api.close(); socks.close();
const bad = checks.filter(x => !x).length; console.log(`${checks.length - bad} passed, ${bad} failed`); process.exit(bad ? 1 : 0);
