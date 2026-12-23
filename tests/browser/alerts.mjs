// Alerts and Settings through the real UI: a real failing target opens a
// real incident (3 consecutive failures, evaluated every 30 s), which can be
// acknowledged and silenced; thresholds validate; Telegram setup errors are
// shown without echoing the token.
// Usage: node tests/browser/alerts.mjs <base-url> <evidence-dir>
import { createRequire } from 'node:module';
import fs from 'node:fs';
import { signIn } from './signin.mjs';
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
await signIn(p, base);
const csrf = (await (await p.request.get(base + '/api/v1/session')).json()).csrf;
const post = (u, d) => p.request.post(base + u, { data: d, headers: { 'X-CSRF-Token': csrf, Origin: new URL(base).origin } });
const t = await post('/api/v1/targets', { name: 'Closed local port', group: 'custom', protocol: 'tcp', host: '127.0.0.1', port: 9, interval_s: 10, timeout_ms: 2000, families: 'v4', approved: true });
check('failing target added', t.status() === 201, String(t.status()));

// Settings: short rows, one dialog each.
await p.click('#side a[href="#settings"]');
await p.waitForSelector('[data-set=limits]', { state: 'attached' });
check('settings start as short grouped rows (no form open)', (await p.locator('#page form').count()) === 0 && (await p.locator('#page section.card').count()) === 5 && (await p.locator('#foot').count()) === 1);
check('expert settings stay closed until asked for', !(await p.isVisible('[data-set=limits]')) && await p.isVisible('[data-set=maint]'));
await p.click('details[data-k=adv] summary'); await p.click('[data-set=limits]');
await p.fill('[data-setf=limits] [name=cpu_recover_pct]', '95');
await p.click('[data-setf=limits] [type=submit]');
await p.waitForSelector('#setRes .notice');
check('thresholds: recovery above opening is refused', /recovery thresholds must be below/.test(await p.locator('#setRes').innerText()));
await p.fill('[data-setf=limits] [name=cpu_recover_pct]', '');
await p.click('[data-setf=limits] [type=submit]');
await p.waitForFunction(() => /number in every field/.test(document.querySelector('#setRes').innerText));
await p.fill('[data-setf=limits] [name=cpu_recover_pct]', '65');
await p.click('[data-setf=limits] [type=submit]');
await p.waitForFunction(() => !document.querySelector('#sheet').open && /Changed/.test(document.querySelector('[data-set=limits]').innerText));
const profile = async () => (await (await p.request.get(base + '/api/v1/settings/alerts')).json()).profile;
check('thresholds saved', (await profile()).cpu_recover_pct === 65);
await p.click('[data-set=limits]'); await p.click('[data-set=limits-default]');
check('restoring the defaults asks first', /cannot be undone/.test(await p.locator('#sheet').innerText()) && (await (await p.request.get(base + '/api/v1/settings/alerts')).json()).profile.cpu_recover_pct === 65); await p.click('[data-act=askyes]');
await p.waitForFunction(() => !document.querySelector('#sheet').open && /Default/.test(document.querySelector('[data-set=limits]').innerText));
check('defaults restored', (await profile()).cpu_recover_pct !== 65);
// Maintenance: planned, listed, removed.
await p.click('[data-set=maint]'); await p.click('[data-setf=maint] [type=submit]');
await p.waitForSelector('[data-set=wdel]');
check('maintenance window planned', (await (await p.request.get(base + '/api/v1/maintenance')).json()).windows.length === 1);
await p.click('[data-set=wdel]');
check('removing a pause asks first', (await (await p.request.get(base + '/api/v1/maintenance')).json()).windows.length === 1); await p.click('[data-act=askyes]');
await p.waitForFunction(() => !document.querySelector('#sheet').open && /None/.test(document.querySelector('[data-set=maint]').innerText));
check('maintenance window removed', (await (await p.request.get(base + '/api/v1/maintenance')).json()).windows.length === 0);
// About this server.
await p.click('[data-set=about]');
const sys = await p.locator('#sheet').innerText();
check('server details: version, sampling interval, retention and the real recovery command', /IVM \d+\.\d+\.\d+/.test(sys) && /Measures every\s*\d+ s/.test(sys) && /raw samples\s*7 days/i.test(sys) && /sudo ivm auth reset/.test(sys) && !/› Settings ›/.test(sys), sys.replace(/\s+/g, ' ').slice(0, 200));
await p.click('#sheet [data-act=close]');
await p.screenshot({ path: `${outDir}/settings-1280.png`, fullPage: true });

// Telegram: manual setup path (no network to Telegram here).
await p.click('#side a[href="#bot"]');
await p.waitForSelector('#tgpair');
await p.click('details[data-k=manual] summary');
await p.fill('#tgform [name=token]', '123456:SYNTHETIC-TOKEN-VALUE');
await p.fill('#tgform [name=chat_id]', '424242');
await p.click('#tgform [type=submit]');
await p.waitForFunction(() => document.querySelector('#tgres .notice') && !document.querySelector('#tgform [type=submit]').disabled, null, { timeout: 40000 });
const tg = await p.locator('#tgres').innerText();
check('Telegram setup reports the real failure (no network to Telegram here)', /unreachable|refused|rejected/i.test(tg), tg);
check('token never echoed', !tg.includes('SYNTHETIC') && !(await (await p.request.get(base + '/api/v1/telegram')).text()).includes('SYNTHETIC'));
check('nothing stored after a failed setup', (await (await p.request.get(base + '/api/v1/telegram')).json()).settings === null);
// Pairing: the token is checked on the server before any code is issued.
await p.evaluate(() => { document.querySelector('#tgres').innerHTML = ''; });
await p.fill('#tgpair [name=token]', '123456:SYNTHETIC-TOKEN-VALUE');
await p.click('#tgpair [type=submit]');
await p.waitForSelector('#tgres .notice', { timeout: 40000 });
check('pairing refuses to start when the token cannot be verified', /unreachable|refused|rejected/i.test(await p.locator('#tgres').innerText()) && (await (await p.request.get(base + '/api/v1/telegram/pair')).json()).state === 'none');
check('pairing token never echoed', !(await p.locator('#page').innerText()).includes('SYNTHETIC'));

// Alerts: wait for the real incident. The page refreshes by itself.
await p.click('#side a[href="#alerts"]');
await p.waitForSelector('#incList', { state: 'attached' });
const t0 = Date.now();
await p.waitForFunction(() => /Closed local port/.test(document.querySelector('#incList')?.innerText || ''), null, { timeout: 150000 });
const item = p.locator('.inc', { hasText: 'Closed local port' });
const title = await item.locator('> summary').innerText();
check('sustained target failure opened one incident', (await item.count()) === 1 && (await item.getAttribute('data-state')) === 'open' && /IPv4/.test(title), `after ${Math.round((Date.now() - t0) / 1000)} s: ${title.replace(/\s+/g, ' ')}`);
check('a closed alert already names the probable cause', (await item.locator('> summary .cause').innerText()).length > 10, await item.locator('> summary .cause').innerText());
await item.locator('> summary').click();
const body = (await item.innerText()).replace(/\s+/g, ' ');
check('an open alert says what, why, how sure and what to do', /What happened .*Why it matters .*Most likely cause .*How sure IVM is .*What to do /.test(body) && /INC-\d+/.test(body), body.slice(0, 500));
check('commands and alternatives stay closed until asked for', !(await item.locator('details.more').first().getAttribute('open')) && !(await item.locator('.cmd').first().isVisible().catch(() => false)));
await item.locator('[data-inc=ack]').click();
await p.waitForFunction(() => /Seen/.test(document.querySelector('.inc summary')?.innerText || ''));
await item.locator('[data-inc=silence]').click();
await p.waitForFunction(() => /Muted/.test(document.querySelector('.inc summary')?.innerText || ''));
const stored = (await (await p.request.get(base + '/api/v1/incidents')).json());
const mine = stored.incidents.find((x) => /Closed local port/.test(x.incident.resource)).incident;
check('acknowledge and silence recorded separately', mine.ack_ms > 0 && mine.silence_until_ms > Date.now() + 50 * 60e3 && mine.state === 'open');
check('the alert stays open while it is read and updated', (await item.getAttribute('open')) !== null);
check('messages wait while Telegram is not set up', !(stored.outbox || []).some((o) => o.state === 'delivered'));
await p.screenshot({ path: `${outDir}/alerts-1280.png`, fullPage: true });
await item.locator('a', { hasText: 'Open its page' }).click();
check('an alert leads to the affected monitor', /^#network\/\d+$/.test(await p.evaluate(() => location.hash)));
// Other alerts of this machine may open or close meanwhile, so the page is
// compared with the answer of the server at the same time. A shared cause and
// the incidents below it count once.
const shows = async (sel, text) => { for (let i = 0; i < 40; i++) { const n = (await (await p.request.get(base + '/api/v1/incidents')).json()).incidents.filter((x) => x.incident.state === 'open' && !x.incident.parent_id).length; const t = await p.locator(sel).first().innerText().catch(() => ''); if (n > 0 && text(n).test(t)) return true; await p.waitForTimeout(1000) } return false };
check('navigation shows the number of open problems', await shows('#navAlerts', (n) => new RegExp(`^${n}$`)));
await p.click('#side a[href="#home"]');
check('the Overview shows it too', await shows('#verdict', (n) => new RegExp(`^${n} active problem`)));
await p.goto(base + '/#alerts/' + mine.id); await p.reload();
await p.waitForSelector(`[data-iid="${mine.id}"][open]`);
check('a link to an alert opens it', true);
check('no page errors (CSP-clean)', errors.length === 0, errors.join(' | '));
await p.setViewportSize({ width: 390, height: 860 });
await p.waitForTimeout(400);
check('alerts page: no horizontal page overflow at 390px', !(await p.evaluate(() => document.documentElement.scrollWidth > window.innerWidth + 1)));
await browser.close();
fs.writeFileSync(`${outDir}/alerts-results.json`, JSON.stringify({ base, browser: 'Chrome (Playwright, headless)', results }, null, 2));
const failed = results.filter((r) => !r.ok);
console.log(`\n${results.length - failed.length}/${results.length} checks passed`);
process.exit(failed.length ? 1 : 0);
