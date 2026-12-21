// Regression test for sheet focus styling. Run: node tests/browser/focus-styles.mjs
// No running IVM server is required: the fixture uses the production styles
// and representative sheet markup, with synthetic values only.
import { createRequire } from 'node:module';
import { fileURLToPath } from 'node:url';
import path from 'node:path';
import assert from 'node:assert/strict';
const require = createRequire(import.meta.url);
const { chromium } = require('playwright');
const here = path.dirname(fileURLToPath(import.meta.url));
const panel = path.resolve(here, '../../src/web/panel');
const browser = await chromium.launch({ headless: true, ...(process.env.CHROMIUM_PATH ? { executablePath: process.env.CHROMIUM_PATH } : { channel: 'chrome' }), args: ['--no-sandbox'] });
try {
  for (const width of [390, 1200]) for (const mode of ['dark', 'light']) {
    const page = await browser.newPage({ viewport: { width, height: 844 }, reducedMotion: 'reduce' });
    await page.setContent(`<!doctype html><html data-mode="${mode}"><body>
      <dialog id="sheet" aria-labelledby="sheetTitle"><div class="between"><h2 id="sheetTitle">Add monitor</h2><button class="btn square">Close</button></div>
      <div class="sheetbody"><form id="nform"><div>Protocol<div class="monitorChoices"><button type="button" aria-pressed="true">TCP connect</button><button type="button" aria-pressed="false">HTTP</button></div></div>
      <label>Host and port<input name="host" placeholder="example.com:443"></label></form>
      <form id="other" class="ivm-form"><label>Other<input name="other"></label><label>Choice<select><option>One</option></select></label><label>Note<textarea></textarea></label></form>
      <form id="ndForm" class="ivm-form"><div class="nodeFields"><label>Node name<input name="name" placeholder="Iran 02"></label></div></form></div></dialog>
      <script>document.getElementById('sheet').showModal()</script></body></html>`);
    await page.addStyleTag({ path: path.join(panel, 'style.css') });
    await page.addStyleTag({ path: path.join(panel, 'ui.css') });
    const style = s => page.locator(s).evaluate(el => { const c = getComputedStyle(el); return { outline: c.outlineStyle, width: c.outlineWidth, border: c.borderTopColor, dim: c.getPropertyValue('--dim').trim(), decoration: c.textDecorationLine }; });
    assert.equal(await page.locator("#sheetTitle").evaluate(el => el.hasAttribute("tabindex") || el === document.activeElement), false, "title stays outside the focus order");
    assert.equal((await style('#sheetTitle')).outline, 'none', 'dialog heading has no box');
    for (const selector of ['#nform input', '#other input', '#other select', '#other textarea']) {
      await page.locator(selector).focus();
      const c = await style(selector);
      assert.equal(c.outline, 'none', `${selector}: no second focus outline`);
      const dim = await page.evaluate(() => { const e=document.createElement('div'); e.style.color='var(--dim)'; document.body.append(e); const c=getComputedStyle(e).color; e.remove(); return c; });
      assert.equal(c.border, dim, `${selector}: focus border remains visible`);
    }
    await page.locator('#ndForm input').focus();
    assert.equal((await style('#ndForm input')).outline, 'none', 'node field has no inset ring');
    assert.notEqual(await page.locator('#ndForm label').evaluate(el => getComputedStyle(el).backgroundColor),
      await page.locator('.nodeFields').evaluate(el => getComputedStyle(el).backgroundColor), 'focused row is distinct');
    await page.locator('#nform button[aria-pressed=true]').focus();
    const selected = await style('#nform button[aria-pressed=true]');
    assert.equal(selected.outline, 'none', 'selected choice has no duplicate focus ring');
    assert.match(selected.decoration, /underline/, 'selected choice keeps visible keyboard focus');
    await page.locator('#nform button[aria-pressed=false]').focus();
    assert.equal((await style('#nform button[aria-pressed=false]')).outline, 'solid', 'unselected choice keeps keyboard focus ring');
    console.log(`PASS ${mode} ${width}px`);
    await page.close();
  }
} finally { await browser.close(); }
