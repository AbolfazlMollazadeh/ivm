// Every page at seven widths in both themes: no sideways scrolling, no
// control outside the screen, no script error; and nothing animates with
// reduced motion. Works best on an instance filled by demo-data.py.
// Usage: node tests/browser/layout.mjs <base-url> <evidence-dir> [login-code]
import { createRequire } from 'node:module';
const require = createRequire(import.meta.url);
const { chromium } = require('playwright');
const [base, , code = '01258947'] = process.argv.slice(2);
const ROUTES = ['home', 'server', 'agents', 'network', 'network/1', 'agents/1', 'panels', 'panels/panel/1', 'panels/panel/1/nodes', 'panels/panel/1/history', 'panels/panel/1/node/3', 'subs', 'subs/feed/1', 'alerts', 'bot', 'settings'];
let bad = 0, n = 0;
const check = (name, ok, detail = '') => { n++; if (!ok) bad++; console.log(`${ok ? 'PASS' : 'FAIL'} ${name}${detail ? ' — ' + detail : ''}`); };
const browser = await chromium.launch({ channel: 'chrome', headless: true });
const first = await browser.newContext({ ignoreHTTPSErrors: true }), l = await first.newPage();
await l.goto(base + '/login'); await l.fill('#pin-input', code); await l.waitForURL(base + '/');
const storageState = await first.storageState(); await first.close();
const jobs = [320, 375, 390, 430, 768, 1024, 1440].flatMap(w => ['dark', 'light'].map(t => [w, t]));
async function worker() {
  for (let j; (j = jobs.shift());) {
    const [width, colorScheme] = j, wrong = [], errors = [];
    const ctx = await browser.newContext({ ignoreHTTPSErrors: true, storageState, viewport: { width, height: 844 }, colorScheme, hasTouch: width < 800 });
    const p = await ctx.newPage(); p.on('pageerror', e => errors.push(e.message)); await p.goto(base + '/');
    for (const r of ROUTES) {
      await p.evaluate(h => { location.hash = h; }, r); await p.waitForTimeout(900);
      const x = await p.evaluate(() => {
        const W = document.documentElement.clientWidth, out = [];
        if (document.documentElement.scrollWidth > W + 1) out.push('page ' + document.documentElement.scrollWidth);
        for (const e of document.querySelectorAll('#view button, #view a, #view input, #view select, #bar button')) {
          const b = e.getBoundingClientRect(); if (!b.width || !b.height || e.closest('.sr, [inert]')) continue;
          let clip = false; for (let q = e.parentElement; q; q = q.parentElement) if (/auto|scroll/.test(getComputedStyle(q).overflowX)) { clip = true; break; }
          if (!clip && (b.right > W + 1 || b.left < -1)) out.push((e.textContent.trim() || e.name || e.className).slice(0, 24));
        }
        return out;
      });
      if (x.length) wrong.push(r + ': ' + x.slice(0, 4).join(', '));
    }
    check(`${width}px ${colorScheme}: every page fits`, !wrong.length, wrong.join(' | '));
    check(`${width}px ${colorScheme}: no script errors`, !errors.length, errors.slice(0, 3).join(' | '));
    await ctx.close();
  }
}
await Promise.all([worker(), worker(), worker()]);
const ctx = await browser.newContext({ ignoreHTTPSErrors: true, storageState, viewport: { width: 390, height: 844 }, reducedMotion: 'reduce' }), p = await ctx.newPage(), moving = [];
await p.goto(base + '/');
for (const r of ROUTES) { await p.evaluate(h => { location.hash = h; }, r); await p.waitForTimeout(500); const a = await p.evaluate(() => document.getAnimations().filter(x => x.playState === 'running').map(x => (x.animationName || x.transitionProperty) + ' ' + (x.effect.target?.className?.baseVal ?? x.effect.target?.className))); if (a.length) moving.push(r + ': ' + a.slice(0, 3)); }
check('nothing animates with reduced motion', !moving.length, moving.join(' | '));
await browser.close();
console.log(`${n - bad}/${n} passed`); process.exit(bad ? 1 : 0);
