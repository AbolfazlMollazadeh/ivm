// Alerts and Settings through the real UI: a real failing target opens a
// real incident (3 consecutive failures, evaluated every 30 s), which can be
// acknowledged and silenced; thresholds validate; Telegram setup errors are
// shown without echoing the token; the sponsor slot shows the approved contact.
// Usage: node tests/browser/alerts.mjs <base-url> <evidence-dir>
import { createRequire } from 'node:module';
import fs from 'node:fs';
const require = createRequire(import.meta.url);
const { chromium } = require('playwright');

const [base, outDir] = process.argv.slice(2);
fs.mkdirSync(outDir, { recursive: true });
const results = [];
const check = (name, ok, detail = '') => { results.push({ name, ok: !!ok, detail }); console.log(`${ok ? 'PASS' : 'FAIL'} ${name}${detail ? ' — ' + detail : ''}`); };

const browser = await chromium.launch({ channel: 'chrome', headless: true, args: ['--disable-background-networking', '--disable-component-update'] });
const ctx = await browser.newContext({ ignoreHTTPSErrors: true, viewport: { width: 1280, height: 900 }, colorScheme: 'dark' });
const p = await ctx.newPage();
const errors = [];
p.on('pageerror', (e) => errors.push(String(e)));
await p.goto(base + '/login');
await p.focus('#pin-input');
await p.keyboard.type('012589', { delay: 15 });
await p.waitForURL(base + '/', { timeout: 10000 });
const csrf = (await (await p.request.get(base + '/api/v1/session')).json()).csrf;
const post = (u, d) => p.request.post(base + u, { data: d, headers: { 'X-CSRF-Token': csrf, Origin: base } });
const t = await post('/api/v1/targets', { name: 'Closed local port', group: 'custom', protocol: 'tcp', host: '127.0.0.1', port: 9, interval_s: 10, timeout_ms: 2000, families: 'v4', approved: true });
check('failing target added', t.status() === 201, String(t.status()));

// Settings: thresholds, Telegram, sponsor.
await p.click('#bar nav [data-act="settings"]');
await p.waitForSelector('#thform');
await p.fill('#thform [name=cpu_recover_pct]', '95');
await p.click('#thform button[type=submit]');
await p.waitForSelector('#thres .ivm-warn');
check('thresholds: recovery above opening is refused', /recovery thresholds must be below/.test(await p.locator('#thres').innerText()));
await p.fill('#thform [name=cpu_recover_pct]', '70');
await p.click('#thform button[type=submit]');
await p.waitForFunction(() => /Saved/.test(document.querySelector('#thres')?.innerText || ''));
check('thresholds saved', true);
await p.fill('#tgform [name=token]', '123456:SYNTHETIC-TOKEN-VALUE');
await p.fill('#tgform [name=chat_id]', '424242');
await p.click('#tgform button[type=submit]');
await p.waitForFunction(() => /ivm-warn|Delivered/.test(document.querySelector('#tgres')?.innerHTML || ''), null, { timeout: 40000 });
const tg = await p.locator('#tgres').innerText();
check('Telegram setup reports the real failure (no network to Telegram here)', /unreachable|refused|rejected/i.test(tg), tg);
check('token never echoed', !tg.includes('SYNTHETIC') && !(await (await p.request.get(base + '/api/v1/telegram')).text()).includes('SYNTHETIC'));
check('nothing stored after a failed setup', (await (await p.request.get(base + '/api/v1/telegram')).json()).settings === null);
check('sponsor slot shows only the approved contact', /no sponsor[\s\S]*@aqabolbol/i.test(await p.locator('#sponsor').innerText()));
await p.screenshot({ path: `${outDir}/settings-1280.png`, fullPage: true });

// Alerts: wait for the real incident.
await p.click('#bar nav [data-act="alerts"]');
await p.waitForSelector('#incList');
const t0 = Date.now();
while (Date.now() - t0 < 150000) {
  if (/Target unreachable/.test(await p.locator('#incList').innerText())) break;
  await p.waitForTimeout(3000);
  await p.click('#bar nav [data-act="alerts"]');
  await p.waitForTimeout(500);
}
const inc = await p.locator('#incList').innerText();
check('sustained target failure opened one incident', /INC-\d+ Target unreachable[\s\S]*Closed local port \(IPv4\)[\s\S]*Open/.test(inc) && (inc.match(/Target unreachable/g) || []).length === 1, `after ${Math.round((Date.now() - t0) / 1000)} s`);
check('evidence and next check shown', /consecutive failed checks[\s\S]*Next check/.test(inc));
await p.click('#incList [data-aact=ack]');
await p.waitForFunction(() => /acknowledged/.test(document.querySelector('#incList')?.innerText || ''));
await p.click('#incList [data-aact=silence]');
await p.waitForFunction(() => /silenced until/.test(document.querySelector('#incList')?.innerText || ''));
check('acknowledge and silence recorded separately', true);
await p.waitForSelector('#mform');
await p.click('#mform button[type=submit]');
await p.waitForSelector('#maint [data-wid]');
check('maintenance window planned from the Alerts page', /Remove/.test(await p.locator('#maint').innerText()));
await p.click('#maint [data-aact=wdel]');
await p.waitForFunction(() => !document.querySelector('#maint [data-wid]'));
check('maintenance window removed', true);
check('delivery state shown as pending (Telegram not set up)', /Pending: 1/.test(await p.locator('#deliv').innerText()));
await p.screenshot({ path: `${outDir}/alerts-1280.png`, fullPage: true });
await p.click('#bar nav [data-act="home"]');
await p.waitForFunction(() => /Open alerts\s*1/.test(document.querySelector('#services')?.innerText || ''), null, { timeout: 20000 });
check('home shows the open alert count from real incidents', true);
check('no page errors (CSP-clean)', errors.length === 0, errors.join(' | '));
await p.setViewportSize({ width: 390, height: 860 });
await p.click('#bar nav [data-act="alerts"], #drop [data-act="alerts"]').catch(() => {});
await p.waitForTimeout(400);
check('alerts page: no horizontal page overflow at 390px', !(await p.evaluate(() => document.documentElement.scrollWidth > window.innerWidth + 1)));
await browser.close();
fs.writeFileSync(`${outDir}/alerts-results.json`, JSON.stringify({ base, browser: 'Chrome (Playwright, headless)', results }, null, 2));
const failed = results.filter((r) => !r.ok);
console.log(`\n${results.length - failed.length}/${results.length} checks passed`);
process.exit(failed.length ? 1 : 0);
