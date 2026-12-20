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
await p.keyboard.type('01258947', { delay: 15 });
await p.waitForURL(base + '/', { timeout: 10000 });
const csrf = (await (await p.request.get(base + '/api/v1/session')).json()).csrf;
const post = (u, d) => p.request.post(base + u, { data: d, headers: { 'X-CSRF-Token': csrf, Origin: new URL(base).origin } });
const t = await post('/api/v1/targets', { name: 'Closed local port', group: 'custom', protocol: 'tcp', host: '127.0.0.1', port: 9, interval_s: 10, timeout_ms: 2000, families: 'v4', approved: true });
check('failing target added', t.status() === 201, String(t.status()));

// Settings: thresholds, Telegram, sponsor.
await p.click('#side nav [data-act="settings"]');
check('settings start as short grouped rows (nothing expanded)', (await p.locator('#view details.setrow[open]').count()) === 0 && (await p.locator('#view .two > .stack > section.card').count()) === 4);
await p.click('details.setrow:has(#thresholds) summary');
await p.waitForSelector('#thform');
await p.fill('#thform [name=cpu_recover_pct]', '95');
await p.click('#thform button[type=submit]');
await p.waitForSelector('#thres .ivm-warn');
check('thresholds: recovery above opening is refused', /recovery thresholds must be below/.test(await p.locator('#thres').innerText()));
await p.fill('#thform [name=cpu_recover_pct]', '70');
await p.click('#thform button[type=submit]');
await p.waitForFunction(() => /Saved/.test(document.querySelector('#thres')?.innerText || ''));
check('thresholds saved', true);
// Telegram Bot page: manual setup path (no network to Telegram here).
await p.click('#side nav [data-act="bot"]');
await p.waitForSelector('#tgpair');
await p.click('#tgSetup details.ivm-more summary');
await p.fill('#tgform [name=token]', '123456:SYNTHETIC-TOKEN-VALUE');
await p.fill('#tgform [name=chat_id]', '424242');
await p.click('#tgform button[type=submit]');
await p.waitForFunction(() => /ivm-warn|Delivered/.test(document.querySelector('#tgres')?.innerHTML || ''), null, { timeout: 40000 });
const tg = await p.locator('#tgres').innerText();
check('Telegram setup reports the real failure (no network to Telegram here)', /unreachable|refused|rejected/i.test(tg), tg);
check('token never echoed', !tg.includes('SYNTHETIC') && !(await (await p.request.get(base + '/api/v1/telegram')).text()).includes('SYNTHETIC'));
check('nothing stored after a failed setup', (await (await p.request.get(base + '/api/v1/telegram')).json()).settings === null);
// Pairing: the token is checked on the server before any code is issued.
await p.fill('#tgpair [name=token]', '123456:SYNTHETIC-TOKEN-VALUE');
await p.click('#tgpair button[type=submit]');
await p.waitForFunction(() => /ivm-warn/.test(document.querySelector('#tgres')?.innerHTML || ''), null, { timeout: 40000 });
check('pairing refuses to start when the token cannot be verified', /unreachable|refused|rejected/i.test(await p.locator('#tgres').innerText()) && (await (await p.request.get(base + '/api/v1/telegram/pair')).json()).state === 'none');
check('pairing token never echoed', !(await p.locator('#tgSetup').innerText()).includes('SYNTHETIC'));
await p.click('#side nav [data-act="settings"]');
await p.waitForSelector('details.setrow');
await p.click('details.setrow:has(#sponsor) summary');
await p.click('details.setrow:has(#sysinfo) summary');
await p.waitForSelector('#spform');
check('own sponsor card off by default (INMAPP banner switch on), editor collapsed', !(await p.isChecked('#spform [name=enabled]')) && await p.locator('#spform [name=name]').isHidden() && (await p.getAttribute('[data-aact=inmapp]', 'aria-pressed')) === 'true');
await p.waitForSelector('#sysinfo dl');
const sys = await p.locator('#sysinfo').innerText();
check('no outdated terminal menu references', !/sudo ivm<\/code> ›|› Settings ›/.test(await p.locator('#sysinfo').innerHTML()));
check('system card shows version, sampling interval and retention', /IVM \d+\.\d+\.\d+[\s\S]*every \d+ s[\s\S]*raw samples: 7 days/.test(sys), sys.replace(/\s+/g, ' ').slice(0, 160));
// Refused: a script link.
await p.check('#spform [name=enabled]');
check('editor appears once enabled, with the approved contact', await p.locator('#spform [name=name]').isVisible() && /@aqabolbol/.test(await p.locator('#sponsor').innerText()));
await p.fill('#spform [name=name]', 'Example Hosting');
await p.fill('#spform [name=url]', 'javascript:alert(1)');
await p.click('#spform button[type=submit]');
await p.waitForFunction(() => /https/.test(document.querySelector('#spres')?.innerText || ''));
check('sponsor link must be https', /only https/.test(await p.locator('#spres').innerText()));
const png1 = Buffer.from('iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==', 'base64');
fs.writeFileSync(`${outDir}/sp.png`, png1);
await p.fill('#spform [name=url]', 'https://example.com/ivm');
await p.fill('#spform [name=description]', 'Synthetic sponsor for the test');
await p.setInputFiles('#spform [name=logo]', `${outDir}/sp.png`);
await p.click('#spform button[type=submit]');
await p.waitForFunction(() => /Saved/.test(document.querySelector('#spres')?.innerText || ''));
const prev = p.locator('#sppreview a');
check('sponsor preview links safely', (await prev.getAttribute('rel')) === 'noopener noreferrer nofollow sponsored' && (await prev.getAttribute('target')) === '_blank');
check('sponsor logo served from this origin', (await p.locator('#sppreview img').getAttribute('src')).startsWith('api/v1/sponsor/logo') && (await (await p.request.get(base + '/api/v1/sponsor/logo')).headers())['content-type'] === 'image/png');
fs.unlinkSync(`${outDir}/sp.png`);
await p.screenshot({ path: `${outDir}/settings-1280.png`, fullPage: true });

// Alerts: wait for the real incident.
await p.click('#side nav [data-act="alerts"]');
await p.waitForSelector('#incList');
const t0 = Date.now();
while (Date.now() - t0 < 150000) {
  if (/Target unreachable/.test(await p.locator('#incList').innerText())) break;
  await p.waitForTimeout(3000);
  await p.click('#side nav [data-act="alerts"]');
  await p.waitForTimeout(500);
}
const inc = await p.locator('#incList').innerText();
check('sustained target failure opened one incident', /INC-\d+ · Target unreachable[\s\S]*Closed local port \(IPv4\)[\s\S]*Open/.test(inc) && (inc.match(/Target unreachable/g) || []).length === 1, `after ${Math.round((Date.now() - t0) / 1000)} s`);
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
check('delivery state shown as pending (Telegram not set up)', /Pending\s+\d+/.test(await p.locator('#deliv').innerText()) && !/^Delivered\s+\d+/m.test(await p.locator('#deliv').innerText()));
await p.screenshot({ path: `${outDir}/alerts-1280.png`, fullPage: true });
await p.click('#side nav [data-act="home"]');
const openN = (await (await p.request.get(base + '/api/v1/incidents')).json()).incidents.filter((x) => x.incident.state === 'open').length;
await p.waitForFunction((n) => new RegExp('Open alerts\\D*' + n + '\\b').test(document.querySelector('#ovServices')?.innerText || ''), openN, { timeout: 20000 });
check('home shows the open alert count from real incidents', true);
await p.waitForSelector('#sponsorSlot .ad.own', { timeout: 8000 });
check('enabled own sponsor card replaces the INMAPP banner on the Overview (one banner)', (await p.$$('#sponsorSlot .ad')).length === 1 && /Example Hosting/.test(await p.locator('#sponsorSlot').innerText()) && !/INMAPP/.test(await p.locator('#sponsorSlot').innerText()));
await p.click('#side nav [data-act="alerts"]');
await p.waitForTimeout(500);
check('sponsor content stays off other pages (saved data kept)', !(await p.evaluate(() => document.body.innerText)).includes('Example Hosting') && (await (await p.request.get(base + '/api/v1/sponsor')).json()).name === 'Example Hosting');
check('no page errors (CSP-clean)', errors.length === 0, errors.join(' | '));
await p.setViewportSize({ width: 390, height: 860 });
await p.click('#side nav [data-act="alerts"]').catch(() => {});
await p.waitForTimeout(400);
check('alerts page: no horizontal page overflow at 390px', !(await p.evaluate(() => document.documentElement.scrollWidth > window.innerWidth + 1)));
await browser.close();
fs.writeFileSync(`${outDir}/alerts-results.json`, JSON.stringify({ base, browser: 'Chrome (Playwright, headless)', results }, null, 2));
const failed = results.filter((r) => !r.ok);
console.log(`\n${results.length - failed.length}/${results.length} checks passed`);
process.exit(failed.length ? 1 : 0);
