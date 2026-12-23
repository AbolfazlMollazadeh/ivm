// Browser test of the black-and-gold dashboard served by the real Rust build.
// Usage: node tests/browser/dashboard.mjs <base-url> <evidence-dir>
// Harness note: the lab CA is not installed in this throwaway profile, so the
// harness sets ignoreHTTPSErrors. The product never bypasses TLS.
import { createRequire } from 'node:module';
import fs from 'node:fs';
import { signIn } from './signin.mjs';
const require = createRequire(import.meta.url);
const { chromium } = require('playwright'); // resolved via NODE_PATH

const [base, outDir] = process.argv.slice(2);
fs.mkdirSync(outDir, { recursive: true });
const results = [];
const check = (name, ok, detail = '') => { results.push({ name, ok: !!ok, detail }); console.log(`${ok ? 'PASS' : 'FAIL'} ${name}${detail ? ' — ' + detail : ''}`); };
const browser = await chromium.launch({ channel: 'chrome', headless: true, args: ['--disable-background-networking', '--disable-component-update'] });

async function signedIn(viewport) {
  const ctx = await browser.newContext({ ignoreHTTPSErrors: true, viewport, colorScheme: 'dark' });
  const p = await ctx.newPage();
  const errors = [];
  p.on('pageerror', (e) => errors.push(String(e)));
  p.on('console', (m) => { if (m.type() === 'error') errors.push(m.text()); });
  const overview = [];
  p.on('response', (r) => { if (r.url().includes('/api/v1/overview')) overview.push(r.status()); });
  await p.goto(base + '/');
  await p.waitForURL(base + '/login');
  await signIn(p, base);
  await p.waitForSelector('#side nav', { state: 'attached' });
  await p.waitForFunction(() => /Live/.test(document.querySelector('#mode')?.textContent || ''), null, { timeout: 15000 });
  await p.waitForTimeout(1200);
  return { ctx, p, errors, overview };
}

{
  const { ctx, p, errors, overview } = await signedIn({ width: 1440, height: 900 });
  check('unauthenticated "/" goes to sign-in, then dashboard loads live data', overview.includes(200), overview.join(','));
  const text = await p.evaluate(() => document.body.innerText);
  check('English only (no Arabic-script text), LTR', !/[\u0600-\u06FF]/.test(text) && (await p.evaluate(() => document.documentElement.dir)) === 'ltr');
  check('no demo or sample content', !/\bDemo\b|Sample incident|Simulate outage|sample data/i.test(text));
  check('no page errors (CSP-clean)', errors.length === 0, errors.join(' | '));
  await p.screenshot({ path: `${outDir}/dashboard-1440.png` });
  await p.waitForSelector('#verdict', { timeout: 15000 });
  check('overview starts with one sentence about the state', /Nothing is monitored yet|Everything works|not confirmed|active problem|not working|not known/i.test(await p.locator('#page > :first-child').innerText()));
  await p.click('#side a[href="#bot"]');
  await p.waitForSelector('#tgpair', { timeout: 10000 });
  check('bot token field is masked and carries no sample token', await p.evaluate(() => { const i = document.querySelector('#tgpair [name=token]'); return i.type === 'password' && i.value === '' && !/\d{6,}:/.test(i.placeholder); }));
  check('the page never asks for the dashboard code', (await p.locator('#view [name=pin], #view [name=current]').count()) === 0);
  await p.screenshot({ path: `${outDir}/dashboard-bot-1440.png` });
  // Sign out from the header menu.
  {
    const g = await p.evaluate(() => { const t = Date.now() - 6e5, ts = [0, 1, 2, 3, 4, 5].map((i) => t + i * 6e4); const d = document.createElement('div'); d.innerHTML = window.UI.chart('gaptest', { t: ts }, [{ n: 'Test', v: [1, 2, null, null, 5, 6] }], { unit: 'Mbps' }); document.body.append(d); const b = d.querySelectorAll('.gapband'); const r = { n: b.length, gap: b[0]?.getAttribute('d'), line: d.querySelector('.line').getAttribute('d'), fill: b[0] ? getComputedStyle(b[0]).fill : '' }; d.remove(); return r; });
    check('missing samples draw one shaded gap and a broken line, never a zero line', g.n === 1 && /^M1 0H4V100H1z$/.test(g.gap) && (g.line.match(/M/g) || []).length === 2 && !/[23] 100/.test(g.line) && g.fill !== 'none', JSON.stringify(g));
  }
  check('header navigation lists every page in order', (await p.locator('#side nav a').evaluateAll((a) => a.map((x) => x.getAttribute('href').slice(1)).join(','))) === 'home,server,agents,network,panels,subs,alerts,bot,settings');
  await p.click('#side [data-act="logout"]');
  await p.waitForURL(base + '/login', { timeout: 8000 });
  check('sign out from the header menu returns to sign-in', true);
  const back = await p.request.get(base + '/api/v1/overview');
  check('session invalidated after sign-out', back.status() === 401);
  await ctx.close();
}

// Session expiry while the dashboard is open ends on the sign-in page.
{
  const { ctx, p } = await signedIn({ width: 1024, height: 800 });
  await ctx.clearCookies();
  await p.waitForURL(base + '/login', { timeout: 40000 });
  check('session expiry redirects to sign-in', true);
  await ctx.close();
}

// Widths: no horizontal page overflow.
for (const w of [320, 390, 430, 1024]) {
  const { ctx, p } = await signedIn({ width: w, height: 860 });
  const over = await p.evaluate(() => document.documentElement.scrollWidth > window.innerWidth + 1);
  check(`no horizontal overflow at ${w}px`, !over);
  if (w === 390) await p.screenshot({ path: `${outDir}/dashboard-390.png`, fullPage: true });
  await ctx.close();
}

await browser.close();
fs.writeFileSync(`${outDir}/dashboard-results.json`, JSON.stringify({ base, browser: 'Chrome (Playwright, headless)', results }, null, 2));
const failed = results.filter((r) => !r.ok);
console.log(`\n${results.length - failed.length}/${results.length} checks passed`);
process.exit(failed.length ? 1 : 0);
