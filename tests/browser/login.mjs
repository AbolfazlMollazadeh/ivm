// Browser test of the real IVM login and authenticated view.
// Usage: node tests/browser/login.mjs <base-url> <evidence-dir> <ivm-binary> <config>
// Runs headless Chrome via Playwright against a running `ivm run`.
// Harness note: the lab CA is not installed in this throwaway browser profile,
// so the harness sets ignoreHTTPSErrors. The product never bypasses TLS.
import { createRequire } from 'node:module';
const require = createRequire(import.meta.url);
const { chromium, devices } = require('playwright'); // resolved via NODE_PATH
import { execFileSync } from 'node:child_process';
import fs from 'node:fs';

const [base, outDir, bin, cfg] = process.argv.slice(2);
fs.mkdirSync(outDir, { recursive: true });
const results = [];
const check = (name, ok, detail = '') => { results.push({ name, ok: !!ok, detail }); console.log(`${ok ? 'PASS' : 'FAIL'} ${name}${detail ? ' — ' + detail : ''}`); };
const resetPin = (pin) => execFileSync('script', ['-qec', `${bin} --config ${cfg} auth reset --custom`, '/dev/null'], { input: `${pin}\n${pin}\n` });

const browser = await chromium.launch({ channel: 'chrome', headless: true, args: ['--disable-background-networking', '--disable-component-update'] });

async function page(opts = {}) {
  const ctx = await browser.newContext({ ignoreHTTPSErrors: true, ...opts });
  const p = await ctx.newPage();
  const logins = [];
  p.on('request', (r) => { if (r.url().endsWith('/api/v1/auth/login')) logins.push(r); });
  const errors = [];
  p.on('pageerror', (e) => errors.push(String(e)));
  p.on('console', (m) => { if (m.type() === 'error') errors.push(m.text()); });
  await p.goto(base + '/');
  await p.waitForSelector('#login-view:not([hidden])');
  return { ctx, p, logins, errors };
}
const shot = (p, name) => p.screenshot({ path: `${outDir}/${name}.png`, fullPage: false });

// 1. Keypad entry: curved flights, one request, navigation to Overview.
resetPin('012589');
{
  const { ctx, p, logins, errors } = await page({ viewport: { width: 1280, height: 860 }, colorScheme: 'dark' });
  check('label "Access PIN" bound to the logical input', await p.getByLabel('Access PIN').count() === 1);
  check('six cells', await p.locator('.cell').count() === 6);
  await shot(p, 'login-desktop-dark-en');
  let maxDots = 0;
  for (const d of '01258') {
    await p.click(`#keypad button[data-k="${d}"]`);
    maxDots = Math.max(maxDots, await p.locator('.dot').count());
  }
  await p.waitForTimeout(140);
  await shot(p, 'login-desktop-entering');
  await p.click('#keypad button[data-k="9"]');
  check('masked dot flies from key to cell', maxDots >= 1, `max concurrent dots ${maxDots}`);
  const cellText = await p.locator('#cells').innerText();
  check('cells show no digits while masked', !/\d/.test(cellText));
  await p.waitForSelector('#app-view:not([hidden])', { timeout: 8000 });
  await p.waitForSelector('.metric');
  check('exactly one login request on digit six', logins.length === 1, `requests ${logins.length}`);
  const up = await p.locator('.metric').first().innerText();
  check('authenticated Overview shows real uptime', /\d+d \d+h/.test(up), up);
  const when = await p.locator('.kv dd').nth(1).innerText();
  check('sample time is formatted with a time zone, not raw ISO', !/T\d\d:\d\d/.test(when) && /UTC|GMT/.test(when), when);
  await shot(p, 'overview-desktop-dark-en');
  const ls = await p.evaluate(() => JSON.stringify(Object.assign({}, localStorage)));
  check('no token in localStorage', !/session|csrf|token/i.test(ls), ls);
  const cookies = await ctx.cookies();
  const c = cookies.find((x) => x.name === '__Host-ivm_session');
  check('session cookie is HttpOnly, Secure, SameSite=Strict', c && c.httpOnly && c.secure && c.sameSite === 'Strict');
  check('no page errors (CSP-clean)', errors.length === 0, errors.join(' | '));
  // Settings, then logout.
  await p.click('#nav a[data-page="settings"]');
  await p.waitForSelector('text=sudo ivm auth reset');
  await shot(p, 'settings-desktop-dark-en');
  await p.click('#logout');
  await p.waitForSelector('#login-view:not([hidden])');
  check('logout returns to login', true);
  await ctx.close();
}

// 2. Wrong PIN via hardware keys: scatter animation, clear, refocus.
{
  const { ctx, p, logins } = await page();
  await p.focus('#pin-input');
  await p.keyboard.type('73041', { delay: 40 });
  await p.keyboard.type('6');
  await p.waitForSelector('#pin-wrap.wrong', { timeout: 8000 });
  const glyphs = await p.locator('.glyph').count();
  await p.waitForTimeout(120);
  await shot(p, 'login-wrong-scatter');
  check('wrong PIN scatters six masked glyphs', glyphs === 6, `glyphs ${glyphs}`);
  await p.waitForFunction(() => !document.querySelector('#pin-wrap.wrong'), null, { timeout: 3000 });
  await p.waitForTimeout(50);
  const focused = await p.evaluate(() => document.activeElement && document.activeElement.id);
  const val = await p.inputValue('#pin-input');
  check('after rejection: cleared, focused, particles cleaned up', focused === 'pin-input' && val === '' && (await p.locator('.glyph').count()) === 0);
  check('wrong PIN: exactly one request', logins.length === 1);
  await ctx.close();
}

// 3. Paste, Persian digits, 7-digit paste refusal, key repeat.
{
  const { ctx, p, logins } = await page();
  await p.focus('#pin-input');
  await p.evaluate(() => { const i = document.querySelector('#pin-input'); i.value = '0125890'; i.dispatchEvent(new Event('input', { bubbles: true })); });
  await p.waitForTimeout(200);
  check('7-digit paste refused without truncation', logins.length === 0 && (await p.inputValue('#pin-input')) === '' && /six digits/.test(await p.locator('#pin-status').innerText()));
  await p.keyboard.insertText('۰۱۲۵۸۹');
  await p.waitForSelector('#app-view:not([hidden])', { timeout: 8000 });
  check('Persian digits paste fills all six and signs in once', logins.length === 1);
  await ctx.close();
}

// 4. Persian RTL layout, light theme, phone viewport, reduced motion.
{
  const iphone = devices['iPhone 13'];
  const { ctx, p } = await page({ ...iphone, colorScheme: 'light', reducedMotion: 'reduce' });
  await p.click('[data-action="lang"]');
  check('Persian switches document to RTL', (await p.evaluate(() => document.documentElement.dir)) === 'rtl');
  check('PIN cells stay left-to-right in RTL', (await p.getAttribute('#cells', 'dir')) === 'ltr');
  check('Persian label', (await p.locator('.pin-label').innerText()).includes('کد دسترسی'));
  check('phone: native keyboard suppressed when on-screen keypad is used', (await p.getAttribute('#pin-input', 'inputmode')) === 'none');
  await shot(p, 'login-phone-light-fa');
  for (const d of '01258') await p.tap(`#keypad button[data-k="${d}"]`);
  check('reduced motion: no flying dots', (await p.locator('.dot').count()) === 0);
  await p.tap('#keypad button[data-k="9"]');
  await p.waitForSelector('#app-view:not([hidden])', { timeout: 8000 });
  await p.waitForSelector('.metric');
  await shot(p, 'overview-phone-light-fa');
  const overflow = await p.evaluate(() => document.documentElement.scrollWidth > window.innerWidth + 1);
  check('phone overview has no horizontal overflow', !overflow);
  await ctx.close();
}

// 5. Rate limit (429) with SSH recovery message; then recover via root reset.
{
  const { ctx, p } = await page();
  // Keep entering wrong PINs until the server applies the limit (earlier
  // scenarios may already have used part of the 5-per-15-minutes budget).
  const wrongs = ['730416', '481593', '730417', '481594', '730418', '481595'];
  let limitedAfter = -1;
  for (let i = 0; i < wrongs.length; i++) {
    await p.focus('#pin-input');
    await p.keyboard.type(wrongs[i], { delay: 10 });
    await p.waitForFunction(() => /not accepted|Too many attempts/.test(document.querySelector('#pin-status').textContent), null, { timeout: 8000 });
    if (/Too many attempts/.test(await p.locator('#pin-status').innerText())) { limitedAfter = i; break; }
    await p.waitForFunction(() => !document.querySelector('#pin-wrap.wrong'), null, { timeout: 3000 });
  }
  check('server limits after at most five failures', limitedAfter >= 0 && limitedAfter <= 5, `limited on attempt ${limitedAfter + 1}`);
  await p.waitForFunction(() => /Too many attempts/.test(document.querySelector('#pin-status').textContent), null, { timeout: 8000 });
  const msg = await p.locator('#pin-status').innerText();
  check('429 explains the wait and SSH recovery', /Too many attempts/.test(msg) && /sudo ivm auth reset/.test(msg), msg);
  check('429 does not play the wrong-PIN animation', (await p.locator('#pin-wrap.wrong').count()) === 0);
  check('inputs disabled while limited', await p.locator('#keypad button[data-k="1"]').isDisabled());
  await shot(p, 'login-rate-limited');
  await ctx.close();
  resetPin('012589');
}

// 6. Offline: server unreachable gives a distinct message and no animation.
{
  const { ctx, p } = await page();
  await ctx.route('**/api/v1/auth/login', (r) => r.abort('connectionrefused'));
  await p.focus('#pin-input');
  await p.keyboard.type('012589', { delay: 10 });
  await p.waitForFunction(() => /Cannot reach IVM/.test(document.querySelector('#pin-status').textContent), null, { timeout: 8000 });
  check('offline: distinct message, no wrong animation, cleared', (await p.locator('#pin-wrap.wrong').count()) === 0 && (await p.inputValue('#pin-input')) === '');
  await ctx.route('**/api/v1/auth/login', (r) => r.fulfill({ status: 500, contentType: 'application/json', body: '{"error":"internal"}' }));
  await p.focus('#pin-input');
  await p.keyboard.type('012589', { delay: 10 });
  await p.waitForFunction(() => /had a problem/.test(document.querySelector('#pin-status').textContent), null, { timeout: 8000 });
  check('server error: distinct message', true);
  await ctx.close();
}

await browser.close();
fs.writeFileSync(`${outDir}/browser-results.json`, JSON.stringify({ base, browser: 'Chrome (Playwright, headless)', results }, null, 2));
const failed = results.filter((r) => !r.ok);
console.log(`\n${results.length - failed.length}/${results.length} checks passed`);
process.exit(failed.length ? 1 : 0);
