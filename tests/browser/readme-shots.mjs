// README screenshots: the production dashboard with the synthetic data of the
// preview, so nothing about a real host is shown.
// Usage: python3 tests/preview/build.py P.html && node tests/browser/readme-shots.mjs P.html OUT-DIR
import { createRequire } from 'node:module';
import fs from 'node:fs';
import path from 'node:path';
const { chromium } = createRequire(import.meta.url)('playwright');
const [file, out] = process.argv.slice(2);
fs.mkdirSync(out, { recursive: true });
const browser = await chromium.launch(process.env.IVM_CHROME ? { executablePath: process.env.IVM_CHROME } : { channel: 'chrome' });
async function open(width, height) {
  const ctx = await browser.newContext({ viewport: { width, height }, deviceScaleFactor: 2, colorScheme: 'dark', offline: true, ...(width < 600 ? { isMobile: true, hasTouch: true } : {}) });
  const p = await ctx.newPage();
  p.on('pageerror', e => { console.error('page error:', e.message); process.exitCode = 1; });
  await p.goto('file://' + path.resolve(file)); await p.waitForSelector('#verdict');
  await p.addStyleTag({ content: '#pv{display:none!important}body{padding-bottom:0!important}' });
  return p;
}
const go = async (p, hash) => { await p.evaluate(h => { location.hash = h; }, '#' + hash); await p.waitForTimeout(1200); };
const shot = async (p, name) => { await p.mouse.move(0, 0); await p.screenshot({ path: `${out}/${name}.png` }); console.log(name); };
const PAGES = { overview: 'home', server: 'server', network: 'network', 'network-detail': 'network/6', nodes: 'agents', panels: 'panels', 'panel-node': 'panels/panel/1/node/4', subscriptions: 'subs', telegram: 'bot', alerts: 'alerts', settings: 'settings' };
await Promise.all([
  (async () => {
    const p = await open(1280, 800);
    for (const [n, h] of Object.entries(PAGES)) { await go(p, h); await shot(p, n); }
    await go(p, 'network/4'); await p.click('#page [data-diag] >> nth=0'); await p.waitForSelector('[data-diag-again]'); await p.waitForTimeout(400); await shot(p, 'diagnose');
  })(),
  (async () => {
    const p = await open(390, 844);
    for (const [n, h] of [['overview', 'home'], ['network', 'network'], ['nodes', 'agents'], ['subscriptions', 'subs']]) { await go(p, h); await shot(p, 'mobile-' + n); }
  })(),
  (async () => {
    const p = await open(1280, 800);
    await go(p, 'agents'); await p.click('[data-nd=join]'); await p.fill('#ndForm [name=name]', 'Amsterdam edge'); await p.fill('#ndForm [name=ip]', '192.0.2.44'); await p.click('#ndForm [type=submit]');
    await p.waitForSelector('[data-nd=copy]'); await p.waitForTimeout(600); await shot(p, 'pairing');
  })(),
  (async () => {
    const p = await open(1280, 800);
    await p.click('[data-act=logout]'); await p.waitForSelector('#pin-input'); await p.waitForTimeout(1500); await p.addStyleTag({ content: '#pv{display:none!important}' }); await shot(p, 'login');
  })(),
]);
await browser.close();
