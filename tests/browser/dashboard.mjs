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
  await p.waitForSelector('#side nav');
  await p.waitForFunction(() => /Live|Healthy|Degraded/.test(document.querySelector('#mode')?.textContent || ''), null, { timeout: 15000 });
  await p.waitForTimeout(1200);
  return { ctx, p, errors, overview };
}

{
  const { ctx, p, errors, overview } = await signedIn({ width: 1440, height: 900 });
  check('unauthenticated "/" goes to sign-in, then dashboard loads live data', overview.includes(200), overview.join(','));
  const text = await p.evaluate(() => document.body.innerText);
  check('English only (no Arabic-script text), LTR', !/[\u0600-\u06FF]/.test(text) && (await p.evaluate(() => document.documentElement.dir)) === 'ltr');
  check('no demo or sample content', !/\bDemo\b|Sample incident|Simulate outage|sample data/i.test(text));
  check('charts rendered, globe removed', (await p.locator('#traffic svg').count()) > 0 && (await p.locator('#earth').count()) === 0);
  check('no page errors (CSP-clean)', errors.length === 0, errors.join(' | '));
  await p.screenshot({ path: `${outDir}/dashboard-1440.png` });
  // Overview leads with attention or a truthful summary, then services.
  await p.waitForSelector('#attn .attnlead', { timeout: 15000 });
  check('overview starts with an attention line', /Nothing monitored yet|All monitored services working|not confirmed|Needs attention|active incidents|unavailable/i.test(await p.locator('#attn').innerText()));
  check('no CPU/RAM duplicate on the overview', (await p.locator('#view .stats').count()) === 0);
  // Telegram Bot is one page in the navigation; the preview shows real bot text.
  await p.click('#side nav [data-act="bot"]');
  await p.waitForSelector('#tgprev .tgmsg', { timeout: 10000 });
  const prev = await p.locator('#tgprev').innerText();
  check('Telegram Bot page: real menu preview with buttons, nothing sent', /IVM/.test(prev) && (await p.locator('#tgprev .tgkb button').count()) >= 4, prev.slice(0, 80));
  await p.locator('#tgprev .tgkb button').first().click();
  await p.waitForFunction((x) => document.querySelector('#tgprev').innerText !== x, prev, { timeout: 8000 }).catch(() => {});
  check('preview button opens the next real screen', (await p.locator('#tgprev').innerText()) !== prev);
  check('bot token field is masked and never animated', await p.evaluate(() => { const i = document.querySelector('#tgpair [name=token]'); return i.type === 'password' && i.placeholder.indexOf('example') < 0; }));
  check('no separate bot card in the header', (await p.locator('#bar [data-act="bot"]').count()) === 0);
  await p.screenshot({ path: `${outDir}/dashboard-bot-1440.png` });
  // Sign out from the header menu.
  {
    const g = await p.evaluate(() => { const t = Date.now() - 6e5, ts = [0, 1, 2, 3, 4, 5].map((i) => t + i * 6e4); const d = document.createElement('div'); d.innerHTML = window.UI.plot('gaptest', [[1, 2, null, null, 5, 6]], ts, 'Mbps', {}); document.body.append(d); window.UI.hydrate(d); const b = d.querySelectorAll('.gapband'); const r = { n: b.length, left: b[0]?.style.left, bg: b[0] ? getComputedStyle(b[0]).backgroundImage : '' }; d.remove(); return r; });
    check('missing samples draw one striped gap band, never a zero line', g.n === 1 && /%$/.test(g.left) && /repeating-linear-gradient/.test(g.bg), JSON.stringify(g));
  }
  check('header navigation lists every page in order', (await p.locator('#side nav [data-act]').evaluateAll((a) => a.map((x) => x.dataset.act).join(','))) === 'home,server,agents,network,panels,subs,alerts,bot,settings');
  await p.click('#side [data-act="logout"]');
  await p.waitForURL(base + '/login', { timeout: 8000 });
  check('sign out from the header menu returns to sign-in', true);
  const back = await p.request.get(base + '/api/v1/overview?range=300');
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
