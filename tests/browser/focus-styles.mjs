// Focus and outline audit of the running application.
// Every control reachable with Tab, on every page and in the main dialogs, in
// both themes, must show one neutral focus indicator: no gold ring, no glow,
// and no second outline around a field that already marks focus with its border.
// Usage: node tests/browser/focus-styles.mjs <base-url> <evidence-dir>
import { createRequire } from 'node:module';
import { formReady, signIn } from './signin.mjs';
const require = createRequire(import.meta.url);
const { chromium } = require('playwright');
const [base] = process.argv.slice(2);
let bad = 0;
const check = (name, ok, detail = '') => { if (!ok) bad++; console.log(`${ok ? 'PASS' : 'FAIL'} ${name}${detail ? ' — ' + detail : ''}`); };
const browser = await chromium.launch({ headless: true, channel: 'chrome' });

// Runs in the page: describe the focused element.
const probe = () => {
  const e = document.activeElement;
  if (!e || e === document.body) return null;
  const rgb = (c) => { const m = c.match(/[\d.]+/g); return m ? m.map(Number) : [0, 0, 0, 0]; };
  const see = (c) => { const v = rgb(c); return v.length < 4 || v[3] > 0.05; };
  // Warm and saturated, as the brand gold is in either theme.
  const gold = (c) => { const [r, g, b] = rgb(c); const k = r <= 1 && g <= 1 && b <= 1 ? 255 : 1; return see(c) && (r - b) * k > 60 && (r - b) > (r - g); };
  const boxes = [getComputedStyle(e), getComputedStyle(e, '::after'), getComputedStyle(e, '::before')];
  const next = e.nextElementSibling; if (/^(checkbox|radio)$/.test(e.type) && next) boxes.push(getComputedStyle(next));
  const label = e.closest('label'); if (label) boxes.push(getComputedStyle(label));
  const rings = boxes.filter((s) => s.outlineStyle !== 'none' && parseFloat(s.outlineWidth) > 0);
  const shadows = boxes.filter((s) => s.boxShadow !== 'none').map((s) => s.boxShadow);
  const own = boxes[0], field = /^(INPUT|SELECT|TEXTAREA)$/.test(e.tagName) && !/^(checkbox|radio)$/.test(e.type);
  const colours = [...rings.map((s) => s.outlineColor), ...shadows.map((s) => (s.match(/(rgba?|color)\([^)]*\)/) || [''])[0])];
  return {
    id: (e.id && '#' + e.id) || e.getAttribute('data-act') || e.getAttribute('aria-label') || e.className || e.tagName,
    text: (e.textContent || e.name || '').trim().slice(0, 24), field, rings: rings.length,
    gold: colours.some(gold) || (field && gold(own.borderTopColor)),
    marked: rings.length > 0 || shadows.some((s) => s.includes('inset')) || /underline/.test(own.textDecorationLine) || (field && see(own.borderTopColor)) || own.backgroundColor !== 'rgba(0, 0, 0, 0)',
    key: e.outerHTML.slice(0, 200),
  };
};
async function walk(p, where) {
  const seen = new Set(), wrong = [];
  let n = 0;
  for (let i = 0; i < 70; i++) {
    await p.keyboard.press('Tab');
    const s = await p.evaluate(probe);
    if (!s) continue;
    if (seen.has(s.key)) { if (n > 2) break; continue; }
    seen.add(s.key); n++;
    if (s.gold) wrong.push(`gold: ${s.id} ${s.text}`);
    if (s.field && s.rings) wrong.push(`second outline: ${s.id}`);
    if (s.rings > 1) wrong.push(`two rings: ${s.id}`);
    if (!s.marked) wrong.push(`no visible focus: ${s.id} ${s.text}`);
  }
  check(`${where}: ${n} controls, one neutral focus indicator each`, n > 0 && !wrong.length, wrong.join(' | '));
}
const headings = (p, where) => p.evaluate(() => [...document.querySelectorAll('h1,h2,h3,#sheetTitle')].filter((h) => h.offsetParent).filter((h) => { const s = getComputedStyle(h); return s.outlineStyle !== 'none' || s.boxShadow !== 'none' || h === document.activeElement; }).map((h) => h.textContent)).then((x) => check(`${where}: headings carry no box and take no focus`, !x.length, x.join('|')));

let state;
{ const ctx = await browser.newContext({ ignoreHTTPSErrors: true }); const p = await ctx.newPage();
  await p.goto(base + '/login'); await formReady(p); await walk(p, 'sign-in');
  await signIn(p, base); state = await ctx.storageState(); await ctx.close(); }

await Promise.all([['dark', 1280], ['light', 390]].map(async ([mode, width]) => {
  const ctx = await browser.newContext({ ignoreHTTPSErrors: true, storageState: state, viewport: { width, height: 860 }, colorScheme: mode, reducedMotion: 'reduce' });
  const p = await ctx.newPage(); p.setDefaultTimeout(8000);
  for (const page of ['home', 'server', 'agents', 'network', 'panels', 'subs', 'alerts', 'bot', 'settings']) {
    await p.goto(base + '/#' + page); await p.reload(); await p.waitForSelector('#page > :not(.skel)'); await p.waitForTimeout(500);
    await walk(p, `${mode} ${width} ${page}`); await headings(p, `${mode} ${page}`);
  }
  // Dialogs opened from their own buttons.
  for (const [page, button] of [['network', '#page [data-net=add]'], ['agents', '#page [data-nd=join]'], ['panels', '#page [data-pn=add]'], ['subs', '#page [data-sub=add]'], ['settings', '[data-set=limits]']]) {
    await p.goto(base + '/#' + page); await p.reload();
    const b = p.locator(button).first(); await p.waitForTimeout(300);
    if (!(await b.waitFor({ timeout: 8000, state: 'attached' }).then(() => true, () => false))) { check(`${mode} ${page}: dialog button found`, false); continue; }
    if (!(await b.isVisible())) await p.click('details[data-k=adv] summary');
    await b.click(); await p.waitForSelector('#sheet[open]');
    await headings(p, `${mode} ${page} dialog`); await walk(p, `${mode} ${page} dialog`);
  }
  await ctx.close();
}));
await browser.close();
process.exit(bad ? 1 : 0);
