// Records short motion previews of the dashboard on a throwaway instance
// filled by tests/browser/demo-data.py (synthetic data only). Needs ffmpeg.
// Usage: node tests/browser/record.mjs <base-url> <out-dir> [login-code] [scene…]
import { createRequire } from 'node:module';
import { execFileSync } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
const require = createRequire(import.meta.url);
const { chromium } = require('playwright');
const [base, out, code = '01258947', ...only] = process.argv.slice(2);
fs.mkdirSync(out, { recursive: true });
const sleep = ms => new Promise(r => setTimeout(r, ms));
const go = async (p, hash, ms = 1400) => { await p.evaluate(h => { location.hash = h; }, hash); await sleep(ms); };

const scenes = {
  login: async p => {
    await p.goto(base + '/login'); await sleep(1500);
    await p.locator('#pin-input').pressSequentially('11111111', { delay: 60 }); await sleep(2000);
    await p.locator('#pin-input').pressSequentially(code, { delay: 90 }); await p.waitForURL(base + '/'); await sleep(2200);
  },
  navigation: async p => { for (const h of ['server', 'agents', 'network', 'panels', 'subs', 'home']) await go(p, h); },
  theme: async p => { for (let i = 0; i < 4; i++) { await p.click('header [data-act=theme], .top [data-act=theme]'); await sleep(1100); } },
  'node-pairing': async p => {
    await go(p, 'agents'); await p.click('#agentsView [data-nd=join]'); await sleep(700);
    await p.locator('#ndForm [name=name]').pressSequentially('Amsterdam edge', { delay: 45 }); await p.fill('#ndForm [name=ip]', '192.0.2.44');
    await p.click('#ndForm button[type=submit]'); await p.waitForSelector('[data-nd=copy]'); await sleep(900);
    await p.click('[data-nd=copy]'); await sleep(3600); await p.click('#ndBtns [data-act=close]'); await sleep(900);
  },
  charts: async p => { await go(p, 'server'); for (const v of ['6H', '24H', '7D', '30D']) { await p.click(`[data-act=trange][data-v="${v}"]`); await sleep(1200); } },
};
const browser = await chromium.launch({ channel: 'chrome', headless: true });
async function record(name, width, height) {
  const dir = fs.mkdtempSync(path.join(out, '.rec-')), phone = width < 600;
  const opt = { ignoreHTTPSErrors: true, viewport: { width, height }, colorScheme: 'dark', isMobile: phone, hasTouch: phone };
  let state;
  if (name !== 'login') { const c = await browser.newContext(opt), p = await c.newPage(); await p.goto(base + '/login'); await p.fill('#pin-input', code); await p.waitForURL(base + '/'); state = await c.storageState(); await c.close(); }
  const ctx = await browser.newContext({ ...opt, storageState: state, recordVideo: { dir, size: { width, height } } });
  await ctx.grantPermissions(['clipboard-read', 'clipboard-write']);
  const p = await ctx.newPage(); if (state) { await p.goto(base + '/'); await sleep(1200); }
  await scenes[name](p);
  const v = p.video(); await ctx.close();
  const dst = path.join(out, `${name}${phone ? '-phone' : ''}.mp4`);
  execFileSync('ffmpeg', ['-y', '-loglevel', 'error', '-i', await v.path(), '-vf', 'scale=trunc(iw/2)*2:trunc(ih/2)*2', '-c:v', 'libx264', '-crf', '24', '-pix_fmt', 'yuv420p', '-movflags', '+faststart', dst]);
  fs.rmSync(dir, { recursive: true, force: true }); console.log(dst, Math.round(fs.statSync(dst).size / 1024) + ' KB');
}
// One after another: parallel recordings drop frames.
for (const n of Object.keys(scenes).filter(n => !only.length || only.includes(n))) await record(n, ...(n === 'login' || n === 'node-pairing' ? [390, 844] : [1280, 800]));
await browser.close();
