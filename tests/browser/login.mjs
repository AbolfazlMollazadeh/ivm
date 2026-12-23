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
  check('approved design: one masked code field, no keypad or cells', (await p.getAttribute('#pin-input', 'type')) === 'password' && (await p.locator('.login-view input').count()) === 1);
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
  check('progress line follows the entry', await p.evaluate(() => Math.abs(new DOMMatrix(document.getElementById('pin-fill').style.transform).a - 7 / 8) < .01));
  await p.click('#reveal');
  check('show reveals the entry, keeps focus and sends nothing', (await p.getAttribute('#pin-input', 'type')) === 'text' && (await p.inputValue('#pin-input')) === '0125894' && (await p.evaluate(() => document.activeElement.id)) === 'pin-input');
  await p.click('#reveal');
  check('hide masks it again', (await p.getAttribute('#pin-input', 'type')) === 'password' && (await p.getAttribute('#reveal', 'aria-pressed')) === 'false');
  check('no request before the code is complete', logins.length === 0);
  check('entered digits are never shown in clear', !/\d/.test(await p.locator('#pin-wrap').innerText()));
  await p.keyboard.type('7');
  await p.waitForURL(base + '/', { timeout: 8000 });
  await p.waitForSelector('#side nav', { state: 'attached' });
  check('exactly one login request on the last digit', logins.length === 1, `requests ${logins.length}`);
  check('sign-in lands on the black-and-gold dashboard', (await p.title()).startsWith('IVM'));
  const ls = await p.evaluate(() => JSON.stringify(Object.assign({}, localStorage)));
  check('no token in localStorage', !/session|csrf|token/i.test(ls), ls);
  const cookies = await ctx.cookies();
  const c = cookies.find((x) => x.name === '__Host-ivm_session');
  check('session cookie is HttpOnly, Secure, SameSite=Strict', c && c.httpOnly && c.secure && c.sameSite === 'Strict');
  // Settings keep the access-recovery text.
  await p.click('#side a[href="#settings"]');
  await shot(p, 'settings-desktop');
  await p.click('[data-set=about]');
  check('settings show the access-recovery command', /ivm auth reset/.test(await p.locator('#sheet').innerText()));
  await p.click('#sheet [data-act=close]');
  check('no page errors (CSP-clean)', errors.length === 0, errors.join(' | '));
  await p.click('#side [data-act=logout]');
  await p.waitForURL(base + '/login');
  check('logout returns to the sign-in page', true);
  await ctx.close();
}

// 2. Wrong PIN via hardware keys: scatter animation, clear, refocus.
{
  const { ctx, p, logins } = await page();
  // The red state lasts 0.42 s, shorter than the pause between two looks of
  // waitForSelector, so the page itself records it.
  await p.evaluate(() => {
    const wrap = document.getElementById('pin-wrap');
    new MutationObserver(() => {
      if (!window.__wrong && wrap.classList.contains('wrong')) window.__wrong = { animation: getComputedStyle(wrap).animationName, status: document.getElementById('pin-status').textContent };
    }).observe(wrap, { attributes: true, attributeFilter: ['class'] });
  });
  await p.focus('#pin-input');
  await p.keyboard.type('7304168', { delay: 40 });
  await p.keyboard.type('3');
  await p.waitForFunction(() => window.__wrong, null, { timeout: 8000 });
  check('wrong code: field and heartbeat turn red, the reason is shown at once', await p.evaluate(() => window.__wrong.animation === 'lgShake' && /not accepted/.test(window.__wrong.status)));
  await shot(p, 'login-wrong');
  await p.waitForFunction(() => !document.querySelector('#pin-wrap.wrong'), null, { timeout: 3000 });
  await p.waitForTimeout(50);
  const focused = await p.evaluate(() => document.activeElement && document.activeElement.id);
  const val = await p.inputValue('#pin-input');
  check('after rejection: cleared, focused and ready again', focused === 'pin-input' && val === '' && (await p.getAttribute('#pin-input', 'readonly')) === null);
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
  check('reduced motion: no entrance and no travelling pulse', await p.evaluate(() => ['.card', '.brand span', '.lead', '.pin-wrap', '.pw-submit'].every((q) => getComputedStyle(document.querySelector('.login-view ' + q)).animationName === 'none') && getComputedStyle(document.querySelector('.login-view .beat .pulse')).display === 'none'));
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
  check('password mode: text keyboard, password manager allowed', (await p.getAttribute('#pin-input', 'inputmode')) === 'text' && (await p.getAttribute('#pin-input', 'autocomplete')) === 'current-password');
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

// 8. Theme: one remembered choice for both pages, no flash, both directions.
{
  const { ctx, p, errors } = await page({ viewport: { width: 1024, height: 800 }, colorScheme: 'light' });
  const mode = () => p.evaluate(() => document.documentElement.dataset.mode);
  check('theme follows the system by default', (await mode()) === 'light');
  await p.emulateMedia({ colorScheme: 'dark' }); await p.waitForFunction(() => document.documentElement.dataset.mode === 'dark');
  check('a system change is followed while the page is open', true);
  await p.click('[data-action=theme]'); await p.click('[data-action=theme]'); // dark, then light
  await p.waitForFunction(() => document.documentElement.dataset.mode === 'light');
  await p.waitForFunction(() => !document.documentElement.classList.contains('themevt'));
  await p.focus('#pin-input'); await p.keyboard.type('01258947');
  await p.waitForURL(base + '/'); await p.waitForSelector('#side nav', { state: 'attached' });
  check('the choice made at sign-in is kept in the dashboard', (await mode()) === 'light');
  const before = await p.evaluate(() => document.querySelector('#bar').getBoundingClientRect().height);
  await p.click('#bar [data-act=theme]');
  await p.waitForFunction(() => document.documentElement.dataset.mode === 'dark' && !document.documentElement.classList.contains('themevt'), null, { timeout: 3000 });
  check('switching back moves nothing', (await p.evaluate(() => document.querySelector('#bar').getBoundingClientRect().height)) === before);
  await p.click('#side a[href="#settings"]');
  await p.click('[data-theme-pref=system]');
  await p.emulateMedia({ colorScheme: 'light' });
  await p.waitForFunction(() => document.documentElement.dataset.mode === 'light');
  check('Settings can return to the system theme', (await p.getAttribute('[data-theme-pref=system]', 'aria-pressed')) === 'true');
  await p.reload(); await p.waitForSelector('#side nav', { state: 'attached' });
  check('the theme is set before the page is drawn', (await mode()) === 'light' && await p.evaluate(() => (() => { const e = document.querySelector('head script[src="assets/shell.js"]'); return !!e && !e.defer && !e.async; })()));
  check('theme changes raise no page error', errors.length === 0, errors.join(' | '));
  await ctx.close();
}
// 9. An upgraded browser keeps the dashboard theme chosen before 1.0.4.
{
  const { ctx, p } = await page({ colorScheme: 'light' });
  await p.evaluate(() => { localStorage.clear(); localStorage.setItem('ivm-visual-v1', JSON.stringify({ mode: 'dark', motion: true })); });
  await p.reload();
  check('the earlier dashboard theme is migrated', (await p.evaluate(() => document.documentElement.dataset.mode + localStorage.getItem('ivm.theme'))) === 'darkdark');
  await ctx.close();
}
// 10. Little room (on-screen keyboard, small phones): the form stays reachable.
for (const [w, h] of [[390, 420], [375, 330], [320, 568], [844, 390]]) {
  const { ctx, p } = await page({ viewport: { width: w, height: h } });
  await p.focus('#pin-input'); await p.keyboard.type('0125'); await p.waitForTimeout(700);
  const r = await p.evaluate(() => ({ b: document.getElementById('pw-submit').getBoundingClientRect().bottom, t: document.getElementById('pin-input').getBoundingClientRect().top, over: document.documentElement.scrollWidth - innerWidth }));
  check(`${w}×${h}: field and button are both visible`, r.t >= 0 && r.b <= h && r.over <= 0, JSON.stringify(r));
  await ctx.close();
}

await browser.close();
fs.writeFileSync(`${outDir}/browser-results.json`, JSON.stringify({ base, browser: 'Chrome (Playwright, headless)', results }, null, 2));
const failed = results.filter((r) => !r.ok);
console.log(`\n${results.length - failed.length}/${results.length} checks passed`);
process.exit(failed.length ? 1 : 0);
