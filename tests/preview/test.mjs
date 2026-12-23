// Opens the preview from disk without a network and uses every page and
// control. Usage: node tests/preview/test.mjs PREVIEW.html [SCREENSHOT-DIR]
import { createRequire } from 'node:module'; import fs from 'node:fs'; import path from 'node:path';
const { chromium } = createRequire(import.meta.url)('playwright');
const [file, shots] = process.argv.slice(2), url = 'file://' + path.resolve(file); if (shots) fs.mkdirSync(shots, { recursive: true });
let bad = 0, n = 0; const check = (t, ok, d = '') => { n++; if (!ok) bad++; console.log((ok ? 'PASS ' : 'FAIL ') + t + (ok ? '' : ' — ' + String(d).slice(0, 1500))) };
const b = await chromium.launch(process.env.IVM_CHROME ? { executablePath: process.env.IVM_CHROME } : { channel: 'chrome' });
const PAGES = ['home', 'server', 'agents', 'agents/3', 'agents/1', 'network', 'network/4', 'network/6', 'panels', 'panels/panel/1', 'panels/panel/1/history', 'panels/panel/1/nodes', 'panels/panel/1/node/4', 'subs', 'subs/feed/1', 'subs/config/a1c0de0000000003', 'alerts', 'bot', 'settings'];
async function open(w, h, scheme = 'dark') {
  const c = await b.newContext({ viewport: { width: w, height: h }, colorScheme: scheme, offline: true, isMobile: w < 600, hasTouch: w < 600, deviceScaleFactor: shots ? 2 : 1 }), p = await c.newPage(); p.errs = [];
  p.on('pageerror', (e) => p.errs.push(e.message)); p.on('console', (m) => { if (m.type() === 'error') p.errs.push(m.text()) }); p.on('request', (r) => { if (!/^(file|data|blob|about):/.test(r.url())) p.errs.push('request ' + r.url()) });
  await p.goto(url); await p.waitForSelector('#verdict'); return p;
}
const go = async (p, h) => { await p.evaluate((x) => { location.hash = x }, '#' + h); await p.waitForTimeout(650) };
const text = (p, s = '#page') => p.locator(s).innerText();
async function tour(w, h, scheme) {
  const p = await open(w, h, scheme), name = `${w}-${scheme}`;
  for (const x of PAGES) { await go(p, x); const t = await text(p).catch(() => ''); const wide = await p.evaluate(() => document.documentElement.scrollWidth - innerWidth);
    check(`${name} ${x}`, t.length > 60 && !/undefined|\bNaN\b|could not be loaded|failed\. Showing/.test(t) && wide <= 0 && !(await p.locator('#page .skel').count()), `${wide} ${t}`);
    if (shots) await p.screenshot({ path: `${shots}/${name}-${x.replace(/\//g, '_')}.png` }) }
  check(`${name}: no error, no request, no missing answer`, !p.errs.length && !(await p.evaluate(() => IVMPreview.unknown.length)), p.errs.join('; ') + await p.evaluate(() => IVMPreview.unknown.join('; '))); await p.context().close();
}
async function use() {
  const p = await open(1360, 900), sel = (s) => p.selectOption('#pv select', s);
  check('labelled as a preview with synthetic data', /PREVIEW · synthetic data/.test(await text(p, '#pv')));
  await sel('healthy'); await p.waitForSelector('#verdict[data-state=nok]'); check('everything works', /Everything works/.test(await text(p, '#verdict')));
  await sel('lost'); await p.waitForTimeout(500); check('server not reachable: never shown as healthy', !/Everything works/.test(await text(p, '#verdict')) && /Offline/.test(await text(p, '#mode')), await text(p, '#verdict'));
  await sel('outage'); await p.waitForTimeout(600); await go(p, 'alerts'); check('one shared cause groups its results', await p.locator('#incList .kids').count() === 1);
  await sel('mixed'); await p.click('[data-pv=play]');
  for (const [h, want] of [['network/4', /nothing listens on this port/], ['network/6', /changed route/], ['agents/3', /does not answer from here either/], ['subs/config/a1c0de0000000005', /does not accept this configuration/], ['network/1', /No problem found/]]) {
    await go(p, h); await p.click('#page [data-diag] >> nth=0'); await p.waitForSelector('[data-diag-again]', { timeout: 15000 }); const t = await text(p, '#sheet');
    check('Diagnose ' + h, want.test(t) && (/No problem/.test(t) || /How sure IVM is/.test(t) && /Evidence/.test(t) && /What to do/.test(t)), t); await p.click('#sheet [data-act=close] >> nth=0'); }
  await go(p, 'network'); await p.fill('#netQ', 'mail'); await p.waitForTimeout(100); check('search opens the matching source', await p.locator('.t-net .tb .tr').count() === 1); await p.fill('#netQ', '');
  await p.click('[data-net=add] >> nth=0'); await p.fill('#nform [name=host]', '192.0.2.99'); await p.click('#nform [type=submit]'); await p.waitForTimeout(3500); await p.evaluate(() => IVMApp.run()); await p.click('.ghead >> nth=0'); await p.waitForTimeout(400); check('a monitor can be added and answers', /192\.0\.2\.99/.test(await text(p)), await text(p));
  await go(p, 'alerts'); const c = await p.locator('#incList .inc').count(); await p.locator('#incList .inc > summary').first().click(); await p.locator('[data-inc=ack]').first().click(); await p.waitForTimeout(700); check('an alert can be marked as seen', c > 3 && /Seen/.test(await text(p)), c);
  await p.click('[data-imode=recovered]'); check('recovered alerts', await p.locator('#incList .inc').count() >= 3);
  await go(p, 'agents'); await p.click('[data-nd=join]'); await p.fill('#ndForm [name=name]', 'Paris edge'); await p.fill('#ndForm [name=ip]', '192.0.2.44'); await p.click('#ndForm [type=submit]'); await p.click('[data-nd=show]'); check('pairing shows no real code', /PREVW-SAMPL/.test(await text(p, '#ndCmd'))); await p.waitForSelector('#ndNotice .nok', { timeout: 30000 }); check('a new node connects', /is connected/.test(await text(p, '#ndNotice'))); await p.click('#sheet [data-act=close] >> nth=0');
  await go(p, 'agents/3'); check('an offline node says that its values are old', /last ones it reported/.test(await text(p))); await go(p, 'bot'); await p.click('[data-tg=test]'); await p.waitForTimeout(500); check('Telegram test is listed', /Test message/.test(await text(p)));
  await go(p, 'settings'); for (const k of ['zone', 'limits', 'maint', 'dest', 'code', 'backup', 'about', 'geo']) { if (!(await p.isVisible(`#page [data-set=${k}]`))) await p.click('details[data-k=adv] summary'); await p.click(`#page [data-set=${k}]`); check('settings: ' + k, (await text(p, '#sheetBody')).length > 40); await p.click('#sheet [data-act=close] >> nth=0') }
  await p.click('[data-theme-pref=light]'); await p.waitForTimeout(700); check('light theme', await p.evaluate(() => document.documentElement.dataset.mode) === 'light');
  check('no error, no request, no missing answer', !p.errs.length && !(await p.evaluate(() => IVMPreview.unknown.length)), p.errs.join('; ') + await p.evaluate(() => IVMPreview.unknown.join('; ')));
  await p.click('#side [data-act=logout]'); await p.waitForSelector('#pin-input'); if (shots) await p.screenshot({ path: `${shots}/login.png` }); await p.fill('#pin-input', '12345678'); await p.waitForSelector('#verdict', { timeout: 10000 }); check('sign out and sign in', true);
  await p.click('[data-pv=phone]'); const f = p.frameLocator('#pvphone iframe'); await f.locator('#verdict').waitFor(); check('phone size', true); if (shots) await p.screenshot({ path: `${shots}/phone.png` }); await p.context().close();
}
// Pictures of an open dialog are taken apart from the use of the page: in
// headless Chromium such a picture can leave the page behind it unclickable.
const dialogs = async () => { if (shots) await Promise.all(['network/4', 'network/6', 'agents/3', 'subs/config/a1c0de0000000005', 'network/1'].map(async (h) => { const p = await open(1360, 900); await go(p, h); await p.click('#page [data-diag] >> nth=0'); await p.waitForSelector('[data-diag-again]', { timeout: 15000 }); await p.screenshot({ path: `${shots}/diagnose-${h.replace(/\//g, '_')}.png` }); await p.context().close() })) };
// Nothing of a list is cut off at any width between a phone and a desktop.
const widths = async () => {
  const p = await open(1360, 900), cut = [];
  for (const h of ['network', 'subs', 'agents', 'panels', 'panels/panel/1/nodes']) { await go(p, h); for (const g of await p.locator('.ghead').all()) await g.click();
    for (const w of [320, 600, 761, 900, 1024, 1180, 1181, 1200, 1360]) { await p.setViewportSize({ width: w, height: 900 }); await p.waitForTimeout(60);
      if (await p.evaluate(() => [...document.querySelectorAll('.tb .tr')].some((r) => [...r.children].some((e) => { const b = e.getBoundingClientRect(); return b.width && b.right > r.getBoundingClientRect().right + 1 })) || document.documentElement.scrollWidth > innerWidth)) cut.push(h + ' at ' + w) } }
  check('lists show every column at every width', !cut.length, cut.join(', ')); await p.context().close();
};
// Lists and explanations are readable without knowing protocols: technical
// words appear only next to their "?" or behind a closed detail.
const words = async () => {
  const p = await open(1360, 900), found = [];
  const re = /\b(TLS|SSL|SNI|ALPN|MTU|RTT|ICMP|UDP|jitter|handshakes?|resolver|retransmi\w+|timed? ?outs?|thresholds?|percentile|payload|heartbeat|SERVFAIL|NXDOMAIN|INC-\d+)\b/i;
  for (const h of PAGES) { await go(p, h);
    for (const x of await p.evaluate(() => { const out = [], w = document.createTreeWalker(document.querySelector('#page'), NodeFilter.SHOW_TEXT);
      while (w.nextNode()) { const e = w.currentNode.parentElement; if (!e.checkVisibility() || e.closest('.c-name small, code') || e.parentElement.querySelector('.hint') || e.querySelector('.hint')) continue; out.push(w.currentNode.textContent) } return out })) if (re.test(x)) found.push(h + ': ' + x) }
  check('no unexplained technical word in the default view', !found.length, [...new Set(found)].join(' | '));
  await go(p, 'server'); await p.click('details[data-k=host] summary'); const q = p.locator('#page .hint:visible').first(); await q.click();
  check('"?" explains a word and Escape closes it', (await text(p, '.tip')).length > 40); await p.keyboard.press('Escape'); await p.waitForTimeout(100); check('the explanation is gone', !(await p.locator('.tip').count()));
  await p.context().close();
};
// Names and texts from panels, feeds, nodes and destinations are data. The
// preview allows inline scripts, so unescaped markup would really run here.
const markup = async () => {
  const p = await open(1360, 900);
  await p.evaluate(() => { const f = window.fetch, bad = '<img src=x onerror="window.ran=1">', keys = /^(name|label|host|hostname|reason|remark|location|country|version|summary|problem|likely_cause|component|cause_text|title|detail|username|note|evidence|steps|alternatives|missing)$/;
    const dirty = (v, k) => Array.isArray(v) ? v.map((x) => dirty(x, k)) : v && typeof v === 'object' ? Object.fromEntries(Object.entries(v).map(([a, b]) => [a, dirty(b, a)])) : typeof v === 'string' && keys.test(k) ? bad + v : v;
    window.fetch = async (...a) => { const r = await f(...a), t = await r.text(); let j; try { j = JSON.parse(t) } catch { return new Response(t, r) } return new Response(JSON.stringify(dirty(j, '')), { status: r.status, headers: r.headers }) } });
  let seen = 0;
  for (const x of PAGES) { await go(p, x); await p.waitForTimeout(200); seen += await p.evaluate(() => document.getElementById('page').textContent.includes('<img src=x')) }
  await go(p, 'network/4'); await p.click('#page [data-diag] >> nth=0'); await p.waitForTimeout(3500);
  check('markup in names and texts stays text', seen > 8 && await p.evaluate(() => !window.ran && !document.querySelector('img[src=x]')), `${seen} pages showed it`);
  await p.context().close();
};
const live = async () => { const p = await open(1360, 900); await p.waitForFunction(() => /Public API/.test(document.querySelector('#page').innerText), null, { timeout: 75000 }); check('live: a new failure appears by itself', true); await p.context().close() };
const r = await Promise.allSettled([tour(1360, 900, 'dark'), tour(1360, 900, 'light'), tour(390, 844, 'dark'), tour(390, 844, 'light'), use(), live(), dialogs(), markup(), widths(), words()]); for (const x of r) if (x.status === 'rejected') check('ran to its end', false, x.reason?.message);
await b.close(); console.log(`${n - bad}/${n} passed`); process.exit(bad ? 1 : 0);
