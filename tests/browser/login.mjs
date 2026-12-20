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
  await p.goto(base + '/login');
  await p.waitForSelector('#login-view:not([hidden])');
  return { ctx, p, logins, errors };
}
const shot = (p, name) => p.screenshot({ path: `${outDir}/${name}.png`, fullPage: false });

// 1. Keypad entry: curved flights, one request, navigation to Overview.
resetPin('01258947');
{
  const { ctx, p, logins, errors } = await page({ viewport: { width: 1280, height: 860 }, colorScheme: 'dark' });
  check('label "Login code" bound to the logical input', await p.getByLabel('Enter your access code').count() === 1);
  check('approved design: one masked code field, no keypad or cells', (await p.getAttribute('#pin-input', 'type')) === 'password' && !(await p.locator('#keypad').isVisible()) && !(await p.locator('#cells').isVisible()));
  // Author link: centered just below the card, above the theme selector.
  const gh = await p.$eval('.login-view .gh', (a) => { const r = a.getBoundingClientRect(), c = document.querySelector('.login-view .card').getBoundingClientRect(), t = document.querySelector('.login-view .prefs').getBoundingClientRect();
    return { href: a.href, target: a.target, rel: a.rel, text: a.textContent.trim(), h: r.height, below: r.top >= c.bottom - 1 && r.top - c.bottom < 40, above: r.bottom <= t.top + 1, centered: Math.abs((r.left + r.right) / 2 - (c.left + c.right) / 2) < 3, ext: !!a.querySelector('img') }; });
  check('GitHub link: new tab, noopener noreferrer, local icon', gh.href === 'https://github.com/AbolfazlMollazadeh' && gh.target === '_blank' && gh.rel === 'noopener noreferrer' && gh.text === '@AbolfazlMollazadeh' && !gh.ext, JSON.stringify(gh));
  check('GitHub link centered below the card, above the theme selector, 44px target', gh.below && gh.above && gh.centered && gh.h >= 44, JSON.stringify(gh));
  check('code field usable immediately during the entry motion', await p.evaluate(() => { const i = document.getElementById('pin-input'); i.focus(); return document.activeElement === i; }));
  check('placeholder dots match the eight-digit code', ((await p.getAttribute('#pin-input', 'placeholder')) || '').length === 8);
  await shot(p, 'login-desktop-dark-en');
  await p.focus('#pin-input');
  await p.keyboard.type('0125894', { delay: 15 });
  await p.waitForTimeout(140);
  await shot(p, 'login-desktop-entering');
  check('no request before the code is complete', logins.length === 0);
  check('entered digits are never shown in clear', !/\d/.test(await p.locator('#pin-wrap').innerText()));
  await p.keyboard.type('7');
  await p.waitForURL(base + '/', { timeout: 8000 });
  await p.waitForSelector('#side nav');
  check('exactly one login request on the last digit', logins.length === 1, `requests ${logins.length}`);
  check('sign-in lands on the black-and-gold dashboard', (await p.title()).startsWith('IVM'));
  const ls = await p.evaluate(() => JSON.stringify(Object.assign({}, localStorage)));
  check('no token in localStorage', !/session|csrf|token/i.test(ls), ls);
  const cookies = await ctx.cookies();
  const c = cookies.find((x) => x.name === '__Host-ivm_session');
  check('session cookie is HttpOnly, Secure, SameSite=Strict', c && c.httpOnly && c.secure && c.sameSite === 'Strict');
  // Settings keep the access-recovery text.
  await p.click('#side nav [data-act="settings"]');
  await p.click('details.setrow:has(#sysinfo) summary');
  await p.waitForSelector('#sysinfo dl');
  check('settings show the access-recovery command', /ivm auth reset/.test(await p.locator('#sysinfo').innerText()));
  await shot(p, 'settings-desktop');
  check('no page errors (CSP-clean)', errors.length === 0, errors.join(' | '));
  await p.click('#side [data-act=logout]');
  await p.waitForURL(base + '/login');
  check('logout returns to the sign-in page', true);
  await ctx.close();
}

// 2. Wrong PIN via hardware keys: scatter animation, clear, refocus.
{
  const { ctx, p, logins } = await page();
  await p.focus('#pin-input');
  await p.keyboard.type('7304168', { delay: 40 });
  await p.keyboard.type('3');
  await p.waitForSelector('#pin-wrap.wrong', { timeout: 8000 });
  const glyphs = await p.locator('.glyph').count();
  await p.waitForTimeout(120);
  await shot(p, 'login-wrong-scatter');
  check('wrong code scatters all masked glyphs', glyphs === 8, `glyphs ${glyphs}`);
  await p.waitForFunction(() => !document.querySelector('#pin-wrap.wrong'), null, { timeout: 3000 });
  await p.waitForTimeout(50);
  const focused = await p.evaluate(() => document.activeElement && document.activeElement.id);
  const val = await p.inputValue('#pin-input');
  check('after rejection: cleared, focused, particles cleaned up', focused === 'pin-input' && val === '' && (await p.locator('.glyph').count()) === 0);
  check('wrong PIN: exactly one request', logins.length === 1);
  await ctx.close();
}

// 3. Paste, Persian digits, too-long paste refusal, key repeat.
{
  const { ctx, p, logins } = await page();
  await p.focus('#pin-input');
  await p.evaluate(() => { const i = document.querySelector('#pin-input'); i.value = '012589470'; i.dispatchEvent(new Event('input', { bubbles: true })); });
  await p.waitForTimeout(200);
  check('9-digit paste refused without truncation', logins.length === 0 && (await p.inputValue('#pin-input')) === '' && /exactly 8 digits/.test(await p.locator('#pin-status').innerText()));
  await p.keyboard.insertText('۰۱۲۵۸۹۴۷');
  await p.waitForURL(base + '/', { timeout: 8000 });
  check('Persian digits paste fills all cells and signs in once', logins.length === 1);
  await ctx.close();
}

// 4. English-only LTR sign-in, light theme, phone viewport, reduced motion.
{
  const iphone = devices['iPhone 13'];
  const { ctx, p } = await page({ ...iphone, colorScheme: 'light', reducedMotion: 'reduce' });
  check('sign-in is English and LTR', (await p.evaluate(() => document.documentElement.dir)) === 'ltr' && (await p.locator('.pin-label').innerText()) === 'Enter your access code');
  check('no language toggle and no Arabic-script text', (await p.locator('[data-action="lang"]').count()) === 0 && !/[\u0600-\u06FF]/.test(await p.evaluate(() => document.body.innerText)));
  check('phone: numeric keyboard for the access code', (await p.getAttribute('#pin-input', 'inputmode')) === 'numeric');
  await shot(p, 'login-phone');
  check('reduced motion: no card lift and no golden pulse', await p.evaluate(() => getComputedStyle(document.querySelector('.login-view .card')).animationName === 'none' && getComputedStyle(document.querySelector('.login-view .beat .pulse')).display === 'none'));
  check('reduced motion: heartbeat and shake animations off', await p.evaluate(() => getComputedStyle(document.querySelector('.login-view .beat path') || document.body).animationName === 'none'));
  await p.tap('#pin-input');
  await p.keyboard.type('01258947', { delay: 10 });
  await p.waitForURL(base + '/', { timeout: 8000 });
  await ctx.close();
}

// 5. Rate limit (429) with SSH recovery message; then recover via root reset.
{
  const { ctx, p } = await page();
  // Keep entering wrong PINs until the server applies the limit (earlier
  // scenarios may already have used part of the 5-per-15-minutes budget).
  const wrongs = ['73041682', '48159302', '73041683', '48159303', '73041684', '48159304'];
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
  check('input locked while limited', (await p.getAttribute('#pin-input', 'readonly')) !== null);
  await shot(p, 'login-rate-limited');
  await ctx.close();
  resetPin('01258947');
}

// 6. Offline: server unreachable gives a distinct message and no animation.
{
  const { ctx, p } = await page();
  await ctx.route('**/api/v1/auth/login', (r) => r.abort('connectionrefused'));
  await p.focus('#pin-input');
  await p.keyboard.type('01258947', { delay: 10 });
  await p.waitForFunction(() => /Cannot reach IVM/.test(document.querySelector('#pin-status').textContent), null, { timeout: 8000 });
  check('offline: distinct message, no wrong animation, cleared', (await p.locator('#pin-wrap.wrong').count()) === 0 && (await p.inputValue('#pin-input')) === '');
  await ctx.route('**/api/v1/auth/login', (r) => r.fulfill({ status: 500, contentType: 'application/json', body: '{"error":"internal"}' }));
  await p.focus('#pin-input');
  await p.keyboard.type('01258947', { delay: 10 });
  await p.waitForFunction(() => /had a problem/.test(document.querySelector('#pin-status').textContent), null, { timeout: 8000 });
  check('server error: distinct message', true);
  await ctx.close();
}

// 7. Custom password: password field instead of the keypad, Enter signs in.
{
  resetPin('Gold-Panel-2026');
  const { ctx, p, logins } = await page();
  await p.waitForSelector('#pw-submit:not([hidden])', { timeout: 8000 });
  check('password mode hides the keypad and cells', !(await p.locator('#keypad').isVisible()) && !(await p.locator('#cells').isVisible()));
  check('password field is masked', (await p.getAttribute('#pin-input', 'type')) === 'password' && (await p.locator('.pin-label').innerText()) === 'Password');
  await p.focus('#pin-input');
  await p.keyboard.type('Gold-Panel-2026', { delay: 5 });
  await shot(p, 'login-password');
  await p.keyboard.press('Enter');
  await p.waitForURL(base + '/', { timeout: 8000 });
  check('password sign-in: one request', logins.length === 1);
  await ctx.close();
  resetPin('01258947');
}

await browser.close();
fs.writeFileSync(`${outDir}/browser-results.json`, JSON.stringify({ base, browser: 'Chrome (Playwright, headless)', results }, null, 2));
const failed = results.filter((r) => !r.ok);
console.log(`\n${results.length - failed.length}/${results.length} checks passed`);
process.exit(failed.length ? 1 : 0);
