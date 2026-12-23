// Opens the preview from disk without a network and uses every page and
// control. Usage: node tests/preview/test.mjs PREVIEW.html [SCREENSHOT-DIR]
import { createRequire } from 'node:module'; import fs from 'node:fs'; import path from 'node:path';
const { chromium } = createRequire(import.meta.url)('playwright');
const [file, shots] = process.argv.slice(2), url = 'file://' + path.resolve(file); if (shots) fs.mkdirSync(shots, { recursive: true });
let bad = 0, n = 0; const check = (t, ok, d = '') => { n++; if (!ok) bad++; console.log((ok ? 'PASS ' : 'FAIL ') + t + (ok ? '' : ' — ' + String(d).slice(0, 1500))) };
const b = await chromium.launch(process.env.IVM_CHROME ? { executablePath: process.env.IVM_CHROME } : { channel: 'chrome' });
const PAGES = ['home', 'server', 'agents', 'agents/3', 'agents/1', 'network', 'network/4', 'network/6', 'network/diagnostics', 'network/diagnostics/mtu', 'network/history', 'network/history/availability', 'network/history/tests', 'panels', 'panels/panel/1', 'panels/panel/1/history', 'panels/panel/1/nodes', 'panels/panel/1/node/4', 'subs', 'subs/feed/1', 'subs/config/a1c0de0000000003', 'alerts', 'bot', 'settings'];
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
  check('labelled as a preview with synthetic data', /Synthetic preview – not live measurements/.test(await text(p, '#pv')));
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
  await go(p, 'agents/3'); check('an offline node says that its values are old', /These charts end at/.test(await text(p))); await go(p, 'bot'); await p.click('[data-tg=test]'); await p.waitForTimeout(500); check('Telegram test is listed', /Test message/.test(await text(p)));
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
      while (w.nextNode()) { const e = w.currentNode.parentElement; if (!e.checkVisibility() || e.closest('.c-name small, code, .tool b, .tform [type=submit], .t-runs, .t-avail .c-name') || e.parentElement.querySelector('.hint') || e.querySelector('.hint')) continue; out.push(w.currentNode.textContent) } return out })) if (re.test(x)) found.push(h + ': ' + x) }
  check('no unexplained technical word in the default view', !found.length, [...new Set(found)].join(' | '));
  await go(p, 'server'); const q = p.locator('#page .hint:visible').first(); await q.click();
  await p.evaluate(() => document.dispatchEvent(new Event('scroll'))); check('"?" explains a word and Escape closes it', (await text(p, '.tip')).length > 40); await p.keyboard.press('Escape'); await p.waitForTimeout(100); check('the explanation is gone', !(await p.locator('.tip').count()));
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
// Charts: what is asked for, what is drawn, and when nothing happens.
const charts = async () => {
  const f = await open(390, 844), cut = [];
  for (const h of ['home', 'network', 'network/diagnostics', 'network/diagnostics/compare', 'network/diagnostics/tls', 'subs', 'panels', 'agents/1', 'settings']) { await go(f, h); cut.push(...await f.evaluate((h) => [...document.querySelectorAll('#page .btn')].filter((e) => e.offsetParent && e.scrollWidth > e.clientWidth + 1).map((e) => h + ': ' + e.innerText), h)) }
  check('the text of every button fits on a phone', !cut.length, cut.join('; ')); await f.context().close();
  const p = await open(1280, 900);
  await p.evaluate(() => { const f = window.fetch; window.asked = []; window.slow = 0; window.fetch = async (u, o) => { asked.push(String(u)); const r = f(u, o); if (window.slow && /charts/.test(u)) { const w = window.slow; window.slow = 0; await new Promise((x) => setTimeout(x, w)) } return r } });
  const last = () => p.evaluate(() => asked.filter((x) => /charts/.test(x)).at(-1) || ''), pressed = () => p.locator('[data-range][aria-pressed=true]').innerText();
  check('the usual range is 24 hours', await pressed() === '24H');
  const seen = new Set();
  for (const r of ['1H', '6H', '7D', '30D', '24H']) { await p.click(`[data-range="${r}"]`); await p.waitForTimeout(450); seen.add(await p.locator('#ovNet .scale').innerText());
    check(`${r}: asked for and drawn`, await pressed() === r && await p.evaluate((x) => asked.some((u) => u.includes('range=' + x)) || x === '24h', r.toLowerCase()) && await p.locator('#page .plot').count() >= 6, await last()) }
  check('every range has its own time scale', seen.size === 5, [...seen].join('|'));
  await p.evaluate(() => { window.slow = 1500 }); await p.click('[data-range="6H"]'); await p.waitForTimeout(100); await p.click('[data-range="7D"]'); await p.waitForTimeout(2200);
  check('a late answer never replaces the chosen range', await pressed() === '7D' && new Set((await p.locator('#ovNet .scale span').allInnerTexts())).size >= 4 && !/\d\d:\d\d/.test(await p.locator('#ovNet .scale span').nth(1).innerText()));
  await go(p, 'server'); check('the range is the same on every page', await pressed() === '7D'); await go(p, 'home'); await p.click('[data-range="24H"]');
  const hi = await p.evaluate(async () => { const m = (await (await fetch('api/v1/charts?range=24h&parts=monitor&monitor=1')).json()).monitor; return m && m.max >= Math.max(...m.ms_max.filter((x) => x != null)) }); check('the highest value is the peak of the chart', hi);
  await p.selectOption('#ovMon', '6'); await p.waitForTimeout(500);
  check('another monitor: asked for, named with its source', /monitor=6/.test(await last()) && /Storage gateway.*Helsinki relay/s.test(await text(p, '#ovNet')) && /Jitter/.test(await text(p, '#ovNet')), await text(p, '#ovNet'));
  await p.selectOption('#ovMon', '4'); await p.waitForTimeout(500); check('an outage is marked', await p.locator('#ovNet .pmark').count() === 1);
  await p.click('[data-ovm=loss]'); await p.waitForTimeout(300); check('packet loss of a monitor that cannot measure it is not zero', !/\b0%/.test(await text(p, '#ovNet')) && /has no packet loss/.test(await text(p, '#ovNet')), await text(p, '#ovNet')); await p.click('[data-ovm=ms]');
  const pie = await p.evaluate(async () => { const c = (await (await fetch('api/v1/overview')).json()).configs, li = [...document.querySelectorAll('#ovSubs .donut li b')].map((x) => +x.textContent); return { c, li, arcs: [...document.querySelectorAll('#ovSubs circle')].map((x) => parseFloat(x.getAttribute('stroke-dasharray'))) } });
  check('the donut shows exact counts that add up', pie.li.reduce((a, x) => a + x, 0) === pie.c.total && pie.li[0] === pie.c.ok && pie.li[1] === pie.c.bad && pie.arcs.length === pie.li.filter(Boolean).length && pie.arcs.every((x) => x > 0), JSON.stringify(pie));
  check('missing traffic is a gap, a panel without traffic is named', await p.locator('#ovVpn .gapband').count() === 1 && /Not included: Legacy/.test(await text(p, '#ovVpn')) && /2 of 3 panels/.test(await text(p, '#ovVpn')));
  await p.selectOption('#ovPan', '3'); await p.waitForTimeout(500); check('unsupported is said, not drawn as zero', /not supported by this panel/i.test(await text(p, '#ovVpn')) && !await p.locator('#ovVpn .plot').count(), await text(p, '#ovVpn')); await p.selectOption('#ovPan', '');
  await p.waitForTimeout(400); await p.focus('#ovVpn .plot'); await p.keyboard.press('ArrowLeft'); check('the keyboard reads values with units', /Download [\d.]+ Mbps/.test(await text(p, '#ovVpn .bubble'))); await p.keyboard.press('Escape');
  check('charts say in words what they show', (await p.locator('#page .plot').evaluateAll((l) => l.map((x) => x.getAttribute('aria-label')))).every((t) => /last .*lowest .*highest /.test(t)));
  check('no more than 300 values and 450 elements', await p.evaluate(() => [...document.querySelectorAll('#page .plot svg')].every((x) => x.viewBox.baseVal.width <= 300) && document.querySelectorAll('*').length <= 460), String(await p.evaluate(() => document.querySelectorAll('*').length)));
  for (const [i, h] of [[0, 'agents'], [1, 'panels'], [2, 'subs'], [3, 'network']]) { await go(p, 'home'); await p.locator('.kpi').nth(i).click(); await p.waitForTimeout(150); check('tile opens ' + h, await p.evaluate(() => location.hash) === '#' + h) }
  await go(p, 'agents/3'); check('the charts of an offline node end at its last report', /These charts end at/.test(await text(p, '.frozen')) && await p.locator('#page .plot').count() >= 5 && /last \d/.test(await text(p, '[data-pane=cpu] .now')));
  await go(p, 'home'); await p.waitForTimeout(300);
  await p.evaluate(() => { asked.length = 0; Object.defineProperty(document, 'hidden', { configurable: true, get: () => true }); document.dispatchEvent(new Event('visibilitychange')) }); await p.waitForTimeout(24000);
  check('a hidden page asks for nothing', await p.evaluate(() => asked.length) === 0, await p.evaluate(() => asked.join(' ')));
  await p.evaluate(() => { Object.defineProperty(document, 'hidden', { configurable: true, get: () => false }); document.dispatchEvent(new Event('visibilitychange')) }); await p.waitForTimeout(900); check('and continues when it is shown', await p.evaluate(() => asked.some((x) => /overview/.test(x))));
  await p.emulateMedia({ reducedMotion: 'reduce' }); check('reduced motion: nothing moves', await p.evaluate(() => [...document.querySelectorAll('*')].every((e) => parseFloat(getComputedStyle(e).transitionDuration) <= .001 && parseFloat(getComputedStyle(e).animationDuration) <= .001)));
  check('charts: no error', !p.errs.length, p.errs.join('; ')); await p.context().close();
};
// Opening every page again and again must not keep anything.
const leaks = async () => {
  const p = await open(1280, 900), c = await p.context().newCDPSession(p); await p.click('[data-pv=play]'); await c.send('Performance.enable');
  const m = async () => { await c.send('HeapProfiler.collectGarbage'); return Object.fromEntries((await c.send('Performance.getMetrics')).metrics.map((x) => [x.name, x.value])) };
  const round = async () => { for (const h of ['server', 'agents/1', 'network', 'network/6', 'panels', 'subs', 'home']) { await p.evaluate((x) => { location.hash = x }, h); await p.waitForTimeout(330) } };
  await round(); await round(); const a = await m(); for (let i = 0; i < 10; i++) await round(); const z = await m();
  check('70 page changes leave nothing behind', z.JSHeapUsedSize - a.JSHeapUsedSize < 1.5e6 && z.JSEventListeners - a.JSEventListeners <= 5 && z.Nodes - a.Nodes < 400, `heap ${(a.JSHeapUsedSize / 1e6).toFixed(2)} to ${(z.JSHeapUsedSize / 1e6).toFixed(2)} MB, listeners ${a.JSEventListeners} to ${z.JSEventListeners}, nodes ${a.Nodes} to ${z.Nodes}`); await p.context().close();
};
// Every tool by hand, from this server and a node; stopping; and the way of
// someone who has never seen this page.
const tools = async () => {
  const p = await open(1280, 900), out = () => p.waitForSelector('#toolOut', { timeout: 9000 }).then(() => p.getAttribute('#toolOut', 'data-verdict'));
  await go(p, 'network'); await p.click('#netTabs >> text=Diagnostics'); await p.waitForSelector('#toolCard');
  check('one tab, one form, one main action each', await p.locator('.tform').count() === 1 && await p.locator('.tool').count() === 8 && await p.inputValue('#toolCard [name=target]') !== '');
  for (const t of ['ping', 'mtu', 'dns', 'route', 'tcp', 'tls', 'quic', 'compare']) { await go(p, 'network/diagnostics/' + t); const src = { mtu: '1', quic: '2', compare: '1', ping: '4' }[t]; await p.fill('#toolCard [name=target]', 'www.example.com'); if (src && !await p.locator(`#toolCard [name=source] option[value="${src}"]`).isDisabled()) await p.selectOption('#toolCard [name=source]', src);
    await p.click('#toolCard [type=submit]'); await p.waitForSelector('#toolRun'); const v = await out(), o = await text(p, '#toolOut'); check(`tool ${t}: result, source, time and meaning`, /good|warning|bad/.test(v) && / from .*took \d/s.test(o) && !/undefined/.test(o), v + o) }
  await go(p, 'network/diagnostics/tls'); await p.fill('#toolCard [name=target]', 'www.example.com'); await p.selectOption('#toolCard [name=source]', ''); await p.click('#toolCard details summary'); await p.fill('#toolCard [name=sni]', 'wrong.example.com'); await p.click('#toolCard [type=submit]'); check('a wrong server name is a problem with an explanation', await out() === 'bad' || (await p.waitForTimeout(4500), await p.getAttribute('#toolOut', 'data-verdict')) === 'bad', await text(p, '#toolArea'));
  await go(p, 'network/diagnostics/route'); await p.click('#toolCard [type=submit]'); await p.waitForSelector('#toolRun'); await p.click('[data-tool-act=stop]'); check('a test can be stopped', await out() === 'stopped' && /You stopped this test/.test(await text(p, '#toolOut')));
  await p.click('[data-tool-act=again]'); await p.waitForSelector('#toolRun'); check('and started again', await out() === 'good');
  await p.fill('#toolCard [name=target]', 'https://example.com/x'); await p.click('#toolCard [type=submit]'); await p.waitForTimeout(400); check('a wrong destination is explained in place', /only an IP address or a name/.test(await text(p, '.ferr')));
  await p.click('#netTabs >> text=History'); await p.waitForTimeout(400); await p.click('text=Tests and diagnoses'); await p.waitForSelector('.t-runs .tr'); const n = await p.locator('.t-runs .tb .tr').count(); await p.fill('#hq', 'mail.example.net'); await p.waitForTimeout(900); const one = await p.locator('.t-runs .tb .tr').count();
  await p.click('[data-run] >> nth=0'); await p.waitForTimeout(500); check('history: search, and an earlier result opens again', n > 8 && one === 1 && /Port 587 accepted no connection/.test(await text(p, '#sheet')), `${n} ${one}`); await p.click('#sheet [data-act=close] >> nth=0');
  await go(p, 'network/history'); await p.fill('#hq', ''); await p.waitForTimeout(500); await p.selectOption('#hst', 'resolved'); await p.click('[data-range="7D"]'); await p.waitForTimeout(600); check('history: past problems by status and range', /Recovered after/.test(await text(p)) && !/Active for/.test(await text(p)), await text(p));
  await p.selectOption('#pv select', 'empty'); await p.waitForTimeout(500); await go(p, 'home'); await p.click('#start a[href="#network"]'); await p.waitForTimeout(400); await p.click('[data-net=add] >> nth=0'); await p.fill('#nform [name=host]', '192.0.2.99'); await p.click('#nform [type=submit]'); await p.waitForTimeout(3500); await p.evaluate(() => IVMApp.run()); await p.waitForTimeout(400); if (await p.locator('.t-net .tr').count() === 0) await p.click('.ghead >> nth=0'); check('from an empty page to the first healthy monitor in four clicks', /Healthy/.test(await text(p)), await text(p));
  check('tools: no error', !p.errs.length, p.errs.join('; ')); await p.context().close();
};
const live = async () => { const p = await open(1360, 900); await p.waitForFunction(() => /Public API/.test(document.querySelector('#page').innerText), null, { timeout: 75000 }); check('live: a new failure appears by itself', true); await p.context().close() };
const r = await Promise.allSettled([tour(1360, 900, 'dark'), tour(1360, 900, 'light'), tour(390, 844, 'dark'), tour(390, 844, 'light'), use(), live(), dialogs(), markup(), widths(), words(), charts(), leaks(), tools()]); for (const x of r) if (x.status === 'rejected') check('ran to its end', false, x.reason?.message);
await b.close(); console.log(`${n - bad}/${n} passed`); process.exit(bad ? 1 : 0);
