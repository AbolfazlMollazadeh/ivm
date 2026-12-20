// Records the motion evidence videos (Chromium; synthetic data only).
// Usage: node tests/browser/record.mjs <base-url> <out-dir> <lab-ca.pem> <server.pem> <server.key> [scene...]
// The Telegram scene needs an instance built with `--features test-hooks`
// and started with IVM_TEST_TELEGRAM_API=https://127.0.0.1:<FAKE_TG_PORT>
// (loopback fake Bot API; no real Telegram traffic). FAKE_TG_PORT defaults
// to 17790. Every other scene uses the real API of the instance.
import { createRequire } from 'node:module';
import fs from 'node:fs';
import https from 'node:https';
import path from 'node:path';
import { execFileSync } from 'node:child_process';
import { startFakePanel } from './fakepanel.mjs';
const require = createRequire(import.meta.url);
const { chromium } = require('playwright');
const [base, out, caFile, certFile, keyFile, ...only] = process.argv.slice(2);
fs.mkdirSync(out, { recursive: true });
const want = (s) => !only.length || only.includes(s);
const browser = await chromium.launch({ headless: true });
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

async function scene(name, { width = 390, height = 844, theme = 'dark', login = true, tz = 'Asia/Tehran' }, fn) {
  if (!want(name)) return;
  const dir = fs.mkdtempSync(path.join(out, '.rec-'));
  const ctx = await browser.newContext({ viewport: { width, height }, deviceScaleFactor: 1, isMobile: width < 800, hasTouch: width < 800, ignoreHTTPSErrors: true, recordVideo: { dir, size: { width, height } } });
  await ctx.addInitScript(([t, z]) => { try { localStorage.setItem('ivm-tz', z); localStorage.setItem('ivm-visual-v1', JSON.stringify({ mode: t, motion: true })); } catch {} }, [theme, tz]);
  const p = await ctx.newPage();
  if (login) {
    await p.goto(base + '/login'); await p.focus('#pin-input'); await p.keyboard.type('01258947', { delay: 10 });
    await p.waitForURL(base + '/'); await sleep(1200);
  }
  try { await fn(p); } catch (e) { console.log(`scene ${name}: ${e.message}`); }
  await sleep(600);
  const v = p.video(); await ctx.close();
  const src = await v.path(), dst = path.join(out, `${name}.mp4`);
  execFileSync('ffmpeg', ['-y', '-loglevel', 'error', '-i', src, '-c:v', 'libx264', '-preset', 'veryfast', '-crf', '30', '-pix_fmt', 'yuv420p', '-movflags', '+faststart', '-an', dst]);
  fs.rmSync(dir, { recursive: true, force: true });
  console.log('recorded', dst, (fs.statSync(dst).size / 1024).toFixed(0) + ' KB');
}
const csrfOf = async (p) => (await (await p.request.get(base + '/api/v1/session')).json()).csrf;
const H = async (p) => ({ 'X-CSRF-Token': await csrfOf(p), Origin: new URL(base).origin });

await scene('01-login-intro', { login: false }, async (p) => {
  await p.goto(base + '/login'); await sleep(2600);
  await p.focus('#pin-input'); await p.keyboard.type('01258947', { delay: 120 });
  await p.waitForURL(base + '/'); await sleep(2500);
});
await scene('02-page-transitions', {}, async (p) => {
  for (const k of ['server', 'network', 'panels', 'subs']) { await p.click(`#bar [data-act=more]`); await sleep(300); await p.click(`#drop [data-act=${k}]`); await sleep(1300); }
  await p.waitForSelector('.ccard2'); await sleep(800);
  await p.locator('.ccard2').first().click(); await sleep(2200);
  await p.goBack(); await sleep(1800);
  await p.click('#bar [data-act=more]'); await sleep(300); await p.click('#drop [data-act=home]'); await sleep(1500);
});
if (want('03-panel-connect')) {
  const fake = await startFakePanel();
  await scene('03-panel-connect', {}, async (p) => {
    await p.request.post(base + '/api/v1/settings/internal-ranges', { data: { cidrs: ['127.0.0.0/8'], approve: true }, headers: await H(p) });
    await p.goto(base + '/#panels/connect'); await p.waitForSelector('#pform'); await sleep(800);
    await p.fill('#pform [name=name]', 'Edge panel'); await sleep(200);
    await p.type('#pform [name=url]', `https://127.0.0.1:${fake.port}/`, { delay: 25 });
    await p.fill('#pform [name=username]', 'reader'); await p.fill('#pform [name=password]', 'synthetic-only');
    await p.click('#pform details summary'); await p.fill('#pform [name=ca_pem]', fake.caPem);
    await p.click('#pform button[type=submit]');
    await p.waitForSelector('.fxlink[data-state=ok]', { timeout: 15000 }); await sleep(2600);
    await p.click('.fxlink [data-v^="panel:"]'); await sleep(2000);
  });
  fake.close();
}
if (want('04-telegram-pairing')) {
  // Loopback fake Bot API: getMe, getWebhookInfo, getUpdates (the pairing
  // message appears once the page shows its code), sendMessage.
  let code = null, sent = 0;
  const tg = https.createServer({ key: fs.readFileSync(keyFile), cert: fs.readFileSync(certFile) }, (req, res) => {
    let b = ''; req.on('data', (c) => { b += c; }); req.on('end', () => {
      const m = req.url.split('/').pop();
      const ok = (result) => { res.writeHead(200, { 'Content-Type': 'application/json' }); res.end(JSON.stringify({ ok: true, result })); };
      if (m === 'getMe') return ok({ id: 1, is_bot: true, username: 'ivm_demo_bot', first_name: 'IVM demo' });
      if (m === 'getWebhookInfo') return ok({ url: '' });
      if (m === 'getChat') return ok({ id: 1001, type: 'private', first_name: 'Synthetic operator' });
      if (m === 'getUpdates') return ok(code ? [{ update_id: 1, message: { message_id: 1, date: Math.floor(Date.now() / 1000), chat: { id: 1001, type: 'private', first_name: 'Synthetic operator' }, from: { id: 1001, first_name: 'Synthetic operator' }, text: '/start ' + code } }] : []);
      if (m === 'sendMessage') return ok({ message_id: 100 + ++sent });
      if (m === 'deleteWebhook' || m === 'setMyCommands') return ok(true);
      ok(true);
    });
  });
  await new Promise((r) => tg.listen(+(process.env.FAKE_TG_PORT || 17790), '127.0.0.1', r));
  await scene('04-telegram-pairing', {}, async (p) => {
    await p.goto(base + '/#bot'); await p.waitForSelector('#tgpair'); await sleep(900);
    await p.type('#tgpair [name=token]', '123456:SYNTHETIC-demo-token', { delay: 12 });
    await p.click('#tgpair button[type=submit]');
    await p.waitForFunction(() => /\b\d{8}\b/.test(document.querySelector('#tgpairbox')?.innerText || ''), null, { timeout: 15000 });
    code = (await p.innerText('#tgpairbox')).match(/\b(\d{8})\b/)[1];
    await p.waitForSelector('[data-aact=pairok]', { timeout: 20000 }); await sleep(1200);
    await p.click('[data-aact=pairok]');
    await p.waitForSelector('.fxlink[data-state=ok]', { timeout: 15000 }); await sleep(3200);
  });
  tg.close();
}
await scene('05-subscription-import', {}, async (p) => {
  const feed = execFileSync('python3', [path.resolve('tests/fixtures/seed_subs.py'), '--feed']).toString().replaceAll('192.0.2.', '198.51.100.');
  await p.goto(base + '/#subs/add'); await p.waitForSelector('#sform'); await sleep(700);
  await p.locator('#sform input[name=src][value=paste]').check({ force: true }).catch(() => p.click('#sform label:has(input[value=paste])'));
  await sleep(300); await p.fill('#sform [name=content]', feed); await p.fill('#sform [name=name]', 'Import demo ' + String(Date.now()).slice(-4));
  await p.click('#sform button[type=submit]');
  await p.waitForSelector('.sbanner.progress, .sbanner', { timeout: 20000 }).catch(() => {}); await sleep(9000);
});
await scene('06-network-monitor', {}, async (p) => {
  await p.goto(base + '/#network'); await p.waitForSelector('[data-nact=add]'); await sleep(700);
  await p.click('[data-nact=add]'); await sleep(600);
  await p.type('#nform [name=host]', new URL(base).host, { delay: 40 }); await p.fill('#nform [name=name]', 'Lab TCP');
  await p.click('#nform button[type=submit]');
  await p.waitForSelector('.fxlink[data-state=ok], .fxlink[data-state=fail]', { timeout: 20000 }); await sleep(3500);
});
await scene('07-live-chart', { width: 1440, height: 900 }, async (p) => { await p.evaluate(() => scrollTo(0, 380)); await sleep(16000); });
await scene('08-chart-inspection', {}, async (p) => {
  await p.goto(base + '/#subs'); await p.waitForSelector('.ccard2'); await p.locator('.ccard2').first().click();
  await p.waitForSelector('#cChart svg', { timeout: 15000 }); await sleep(900);
  const b = await p.locator('#cChart svg').boundingBox();
  await p.mouse.move(b.x + b.width * 0.2, b.y + b.height * 0.4);
  for (let i = 0; i <= 40; i++) { await p.mouse.move(b.x + b.width * (0.2 + i * 0.018), b.y + b.height * 0.4); await sleep(70); }
  await p.focus('#cChart'); for (let i = 0; i < 12; i++) { await p.keyboard.press('ArrowLeft'); await sleep(110); }
  await sleep(800);
  await p.click('[data-sact=range][data-v="7d"]'); await sleep(2200);
});
await scene('09-theme-switching', {}, async (p) => {
  for (let i = 0; i < 4; i++) { await p.click('#bar [data-act=theme]'); await sleep(1500); }
});
await scene('10-inmapp-banner', { width: 1440, height: 900 }, async (p) => {
  await p.waitForSelector('#inmWrap'); await p.locator('#inmWrap').scrollIntoViewIfNeeded(); await sleep(15000);
});
await scene('10-inmapp-banner-mobile', { width: 390, height: 844 }, async (p) => { await p.waitForSelector('#inmWrap'); await sleep(14500); });
await browser.close();
