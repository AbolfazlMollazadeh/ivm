// Network page: every monitor type through the form, monitors here and on a
// node, Diagnose on both, search, and the page of a failing monitor.
// Real engine, one real node, local services.
//   node network.mjs BASE EVIDENCE NODE-NAME CLOSED-PORT WEB-PORT
import { createRequire } from 'module';
import { mkdirSync } from 'fs';
const { chromium } = createRequire(import.meta.url)('playwright');
const [base, evidence, nodeName, closedPort, webPort] = process.argv.slice(2);
mkdirSync(evidence, { recursive: true });
let fail = 0;
const check = (n, ok, d = '') => { console.log(`${ok ? 'PASS' : 'FAIL'}  ${n}${d && !ok ? ' — ' + d : ''}`); if (!ok) fail++; };
const b = await chromium.launch(process.env.IVM_CHROME ? { executablePath: process.env.IVM_CHROME } : { channel: 'chrome' });
const errors = [];
async function open(opts) {
  const c = await b.newContext({ ignoreHTTPSErrors: true, reducedMotion: 'reduce', ...opts });
  const p = await c.newPage(); p.setDefaultTimeout(15000);
  p.on('pageerror', (e) => errors.push(e.stack));
  p.on('console', (m) => { if (m.type() === 'error' && !/status of 4\d\d/.test(m.text())) errors.push(m.text()); });
  await p.goto(base + '/'); await p.waitForSelector('input'); await p.locator('input').first().click();
  await p.keyboard.type('01258947'); await p.keyboard.press('Enter'); await p.waitForSelector('#side', { state: 'attached' });
  await p.goto(base + '/#network'); await p.waitForSelector('#page [data-net=add]'); return p;
}
const p = await open({ viewport: { width: 1360, height: 900 }, colorScheme: 'dark' });
const row = (n) => p.locator('.t-net .tb .tr', { hasText: n });
const count = () => p.locator('.t-net .tb .tr').count();
const shut = () => p.waitForFunction(() => !document.querySelector('#sheet').open, null, { timeout: 20000 });
const close = async () => { await p.click('#sheet [data-act=close] >> nth=0'); await shut(); };
// Rows are inside their source, which starts closed when there are several.
const unfold = async (p) => { await p.waitForTimeout(150); while (await p.locator('.ghead[aria-expanded=false]').count()) await p.locator('.ghead[aria-expanded=false]').first().click(); };
const pickType = async (k) => { if (!(await p.isVisible(`[data-mproto=${k}]`))) await p.click('#nform [data-types] summary'); await p.click(`[data-mproto=${k}]`); };
const cat = (n) => row(n).getAttribute('data-cat');
const text = async (s) => (await p.locator(s).innerText()).replace(/\s+/g, ' ');

check('a new node gets no monitors by itself', /Nothing is being checked yet/.test(await text('#page')));

// Every type can be entered; the form asks only what it needs.
const FORM = { icmp: ['127.0.0.2'], tcp: ['127.0.0.1', closedPort], udp: ['127.0.0.1', closedPort], dns: ['example.com'], http: [`http://127.0.0.1:${webPort}/`], https: [`https://127.0.0.1:${closedPort}/`], tls: ['127.0.0.1', closedPort], quic: ['127.0.0.1', closedPort] };
let added = 0; const refused = [];
await p.click('#page [data-net=add]'); await p.waitForSelector('#nform');
check('the form offers exactly the eight types', (await p.locator('[data-mproto]').evaluateAll((l) => l.map((e) => e.dataset.mproto).sort().join())) === Object.keys(FORM).sort().join());
check('three common types first, the others behind one step', (await p.locator('[data-mproto]:visible').evaluateAll((l) => l.map((e) => e.innerText).join())) === 'Website,Server,Port');
const shownFields = {};
for (const k of Object.keys(FORM)) { await pickType(k); shownFields[k] = await p.locator('#nform label.fl:visible, #nform input.port:visible').count(); }
check('a type shows only its own fields', shownFields.icmp === 3 && shownFields.http === 3 && shownFields.dns === 5 && shownFields.udp === 5 && shownFields.tcp === 4, JSON.stringify(shownFields));
await close();
async function add(k, name, from) {
  const [host, port] = FORM[k];
  await p.click('#page [data-net=add]'); await p.waitForSelector('#nform');
  await pickType(k); await p.fill('#nform [name=host]', host);
  if (port) await p.fill('#nform [name=port]', port);
  if (k === 'dns') await p.fill('#nform [name=resolver]', '127.0.0.1');
  if (from) { await p.waitForFunction((n) => [...document.querySelector('#nform [name=src]').options].some((o) => o.textContent === n), from); await p.selectOption('#nform [name=src]', { label: from }); }
  if (k === 'tls') { await p.click('#nform details:not([data-types]) summary'); await p.fill('#nform [name=sni]', 'edge.example.com'); await p.fill('#nform [name=alpn]', 'h2'); }
  await p.fill('#nform [name=name]', name); await p.click('#nform [type=submit]');
  const r = await Promise.race([shut().then(() => ''), p.waitForSelector('#nresult .notice, #nform [aria-invalid=true]', { timeout: 20000 }).then((e) => e.innerText())]).catch((e) => e.message);
  if (r === '') { await unfold(p); await row(name).waitFor(); return true; }
  refused.push(k + ': ' + r); await close(); return false;
}
for (const k of Object.keys(FORM)) if (await add(k, 'Type ' + (k === 'http' ? 'web' : k))) added++;
check('all 8 types can be added', added === 8, refused.join(' | '));
check('a monitor can run on the node', await add('http', 'Web from node', nodeName) && await add('tcp', 'Port from node', nodeName), refused.join(' | '));
await p.waitForFunction(() => ['Type web', 'Type tcp', 'Web from node', 'Port from node'].every((n) => /Healthy|Failing/.test([...document.querySelectorAll('.t-net .tb .tr')].find((e) => e.textContent.includes(n))?.textContent || '')), null, { timeout: 90000 });
check('an open HTTP service is online, a closed port offline, from both places', (await cat('Type web')) === 'online' && (await cat('Type tcp')) === 'offline' && (await cat('Web from node')) === 'online' && (await cat('Port from node')) === 'offline');
check('a closed UDP port is never online', (await cat('Type udp')) !== 'online' && (await cat('Type quic')) !== 'online');
const group = (n) => p.locator('.group', { has: p.locator('.ghead b', { hasText: n }) });
check('monitors are listed under the server that runs them', (await group(nodeName).locator('.tr', { hasText: 'Web from node' }).count()) === 1 && (await group('Mother server').locator('.tr', { hasText: 'Type web' }).count()) === 1 && (await group(nodeName).locator('.tb .tr').count()) === 2);
// Closed groups say enough; what is open is remembered.
await group(nodeName).locator('.ghead').click(); await p.waitForFunction((n) => [...document.querySelectorAll('.group')].find((e) => e.textContent.includes(n)).querySelector('.tb') === null, nodeName);
const closedGroup = await group(nodeName).innerText();
check('a closed source still names its problem', /2 monitors/.test(closedGroup) && /1 failing/.test(closedGroup) && /Port from node/.test(closedGroup), closedGroup);
await p.reload(); await p.waitForSelector('.group');
check('open and closed sources are remembered', (await group(nodeName).locator('.ghead').getAttribute('aria-expanded')) === 'false' && (await group('Mother server').locator('.ghead').getAttribute('aria-expanded')) === 'true');
await p.evaluate(() => IVMApp.run()); await p.waitForTimeout(400);
check('a refresh keeps them', (await group(nodeName).locator('.ghead').getAttribute('aria-expanded')) === 'false' && (await group('Mother server').locator('.tb').count()) === 1);
await unfold(p);
const order = await group('Mother server').locator('.t-net .tb .tr').evaluateAll((l) => l.map((e) => e.dataset.cat));
check('problems are listed first', order[0] === 'offline' && order.lastIndexOf('offline') < order.indexOf('online'), order.join(' '));
await p.screenshot({ path: evidence + '/network-dark.png', fullPage: true });

// Options survive an edit.
const stored = async (n) => (await p.evaluate(async () => (await (await fetch('api/v1/targets?range=1d')).json()).targets)).find((x) => x.target.name === n).target;
await row('Type tls').locator('.c-menu button').click(); await p.locator('.pop button', { hasText: 'Edit' }).click(); await p.waitForSelector('#nform');
check('an edit shows the stored options', (await p.inputValue('#nform [name=sni]')) === 'edge.example.com' && (await p.inputValue('#nform [name=alpn]')) === 'h2');
await p.selectOption('#nform [name=interval_s]', '300'); await p.click('#nform [type=submit]'); await shut();
const kept = await stored('Type tls');
check('saving keeps them', kept.interval_s === 300 && kept.options.sni === 'edge.example.com' && kept.options.alpn === 'h2', JSON.stringify(kept.options));

// Diagnose: one button, here and on the node through its next report.
async function diagnose(n) {
  await row(n).locator('a').first().click(); await p.waitForSelector('#monState');
  await p.click('#page [data-diag=monitor]'); await p.waitForSelector('#diag [data-diag-again]', { timeout: 100000 });
  await p.click('#diag details.more > summary').catch(() => {});
  const t = await text('#diag'); await p.screenshot({ path: `${evidence}/diagnose-${n.replace(/\W+/g, '-')}.png` });
  await close(); await p.goBack(); await p.waitForSelector('.t-net .tb .tr'); return t;
}
const here = await diagnose('Type tcp');
check('a diagnosis names problem, cause, confidence, evidence and solution', /Most likely cause/.test(here) && /How sure IVM is (Very likely|Probable|Only a possibility)/.test(here) && /Evidence/.test(here) && /What to do/.test(here) && /refused|nothing (accepts|listens)|closed/i.test(here), here.slice(0, 700));
check('it shows where the connection stops', /Network path Works/.test(here) && /Transport Fails here/.test(here), here.slice(0, 1200));
check('commands are offered as text and only read', /change nothing/.test(here) && !/systemctl (restart|stop)|iptables -[AID]|ufw (allow|deny|disable)|\brm /.test(here));
const there = await diagnose('Port from node');
check('the same diagnosis runs on the node', /Fails here/.test(there) && there.includes(nodeName), there.slice(0, 700));
const good = await diagnose('Type web');
check('a working monitor is not given a cause', /No problem found/.test(good) && !/Most likely cause/.test(good), good.slice(0, 300));

// Search and status.
await p.fill('#netQ', nodeName); await p.waitForFunction(() => document.querySelectorAll('.t-net .tb .tr').length === 2);
check('search finds monitors by their source', true);
await p.fill('#netQ', 'Type tls'); await p.waitForFunction(() => document.querySelectorAll('.t-net .tb .tr').length === 1); await p.fill('#netQ', '');
await p.selectOption('#netCat', 'online');
check('the status filter hides everything else', await p.locator('.t-net .tb .tr').evaluateAll((l) => l.length > 0 && l.every((e) => e.dataset.cat === 'online')));
await p.selectOption('#netCat', '');

// Failure page: the list leaves the details out, the page has them.
await row('Type tcp').locator('a').first().click(); await p.waitForSelector('#monState');
await p.waitForFunction(() => /Most likely cause/.test(document.querySelector('#monState').innerText), null, { timeout: 20000 });
const a = await text('#page');
check('a failing monitor explains itself', /Why it matters/.test(a) && /Most likely cause/.test(a) && /Evidence/.test(a) && /What to do/.test(a));
check('its page has what the list leaves out', /Availability/.test(a) && a.includes('127.0.0.1:' + closedPort) && (await p.locator('[data-range]').count()) === 5 && (await p.locator('#monChart, [id*=monChart]').count()) >= 1);
await p.screenshot({ path: evidence + '/network-explained.png', fullPage: true });

// The three tabs, and single tools here and on the node.
await p.goto(base + '/#network'); await p.waitForSelector('#netTabs');
check('Network has exactly three tabs', (await p.locator('#netTabs > *').allInnerTexts()).join() === 'Monitors,Diagnostics,History');
await p.click('#netTabs >> text=Diagnostics'); await p.waitForSelector('#toolCard');
check('eight tools, each on its own', (await p.locator('.tool b').allInnerTexts()).length === 8 && (await p.locator('.tform').count()) === 1 && (await p.locator('#autoSub option').count()) >= 10);
let posts = 0; p.on('request', (r) => { if (r.method() === 'POST' && /api\/v1\/(tools|diagnose)$/.test(r.url())) posts++; });
async function tool(k, target, from, more = {}) {
  await p.goto(`${base}/#network/diagnostics/${k}`); await p.waitForSelector(`#toolCard [data-tool=${k}]`);
  await p.fill('#toolCard [name=target]', target); await p.selectOption('#toolCard [name=source]', { label: from });
  for (const [n, v] of Object.entries(more)) await p.fill(`#toolCard [name=${n}]`, String(v));
  const before = posts, sent = p.waitForResponse((r) => /api\/v1\/tools$/.test(r.url()) && r.request().method() === 'POST'); await p.click('#toolCard [type=submit]'); await sent; await p.waitForTimeout(50); await p.waitForSelector('#toolOut', { timeout: 60000 });
  return { v: await p.getAttribute('#toolOut', 'data-verdict'), t: await text('#toolOut'), posts: posts - before };
}
for (const from of ['Mother server', nodeName]) {
  const open = await tool('tcp', '127.0.0.1', from, { port: webPort }), closed = await tool('tcp', '127.0.0.1', from, { port: closedPort });
  check(`TCP tool from ${from}: an open and a closed port`, open.v === 'good' && open.t.includes('from ' + from) && closed.v === 'bad' && /refused/.test(closed.t), open.t + closed.t);
  check(`${from}: one click starts one tool`, open.posts === 1 && closed.posts === 1);
}
const lo = await tool('mtu', '127.0.0.1', 'Mother server');
// Whether this machine lets a program send ping decides what can be known.
const icmp = await p.evaluate(async () => (await (await fetch('api/v1/tools')).json()).sources[0].icmp);
check('MTU tool: the size of the path, or honestly why it cannot be measured', /took/.test(lo.t) && (icmp ? lo.v === 'good' && /path MTU\) \d{4,5} bytes/.test(lo.t) : lo.v === 'unknown' && /may not send ICMP echo/.test(lo.t)), `icmp ${icmp}: ${lo.t}`);
const strange = await tool('ping', '10.255.255.1', nodeName);
check('a private address nobody approved is refused, not measured', strange.v === 'unknown' && /private network/.test(strange.t), strange.t);
await p.screenshot({ path: evidence + '/network-tools.png', fullPage: true });
await p.click('#netTabs >> text=History'); await p.click('#page >> text=Tests and diagnoses'); await p.waitForSelector('.t-runs .tb .tr');
const all = await p.locator('.t-runs .tb .tr').count(); await p.selectOption('#hsrc', { label: nodeName }); await p.waitForFunction((n) => document.querySelectorAll('.t-runs .tb .tr').length < n, all);
check('history: every run, by source, and each opens again', all >= 9 && (await p.locator('.t-runs .tb .tr').allInnerTexts()).every((t) => t.includes('from ' + nodeName)) && await p.locator('[data-run]').first().click().then(() => p.waitForSelector('#sheet #toolOut')).then(() => true));
await close(); await p.selectOption('#hsrc', '');
await p.click('#page >> text=Problems'); await p.waitForTimeout(500); check('history: problems of monitors', !/undefined/.test(await text('#page')));
await p.click('#page >> text=Availability'); await p.waitForSelector('.t-avail .tb .tr');
check('history: availability of every monitor', (await p.locator('.t-avail .tb .tr').count()) >= 10);

// Phone, light.
const m = await open({ viewport: { width: 390, height: 844 }, isMobile: true, hasTouch: true, colorScheme: 'light' });
await m.waitForSelector('.group'); check('sources are closed at first', (await m.locator('.t-net').count()) === 0 && (await m.locator('.ghead').first().boundingBox()).height >= 44); await unfold(m); await m.waitForSelector('.t-net .tb .tr');
const box = await m.locator('.t-net .tb .tr').first().boundingBox(); check('rows are compact and easy to touch', box.height >= 44 && box.height <= 96, String(box.height));
check('no sideways scrolling on a phone', (await m.evaluate(() => document.documentElement.scrollWidth)) <= 390);
check('status and latency are not cut off', await m.evaluate(() => [...document.querySelectorAll('.t-net .c-status, .t-net .c-num')].filter((e) => e.offsetParent).every((e) => e.scrollWidth <= e.clientWidth + 1)));
await m.screenshot({ path: evidence + '/network-phone.png' });
await m.click('#page [data-net=add]'); await m.waitForSelector('#nform');
check('the form fits a phone', await m.evaluate(() => { const s = document.querySelector('#sheet'); return s.scrollWidth <= s.clientWidth + 1; }));
check('no script errors', errors.length === 0, errors.join('\n'));
await b.close(); process.exit(fail ? 1 : 0);
