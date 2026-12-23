// Network page by source: sections, parts, all protocol types in the form,
// a diagnosis on the Mother and one on a node, readings, default monitors
// and per-server alert rules. Real engine, one real node, local services.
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
  await p.goto(base + '/#network'); await p.waitForSelector('#netList .src'); return p;
}
const p = await open({ viewport: { width: 1360, height: 900 }, colorScheme: 'dark' });
const src = (n) => p.locator('#netList .src', { hasText: n });
const part = (n, k) => src(n).locator(`[data-mpart=${k}]`).click();
const close = async () => { await p.keyboard.press('Escape'); await p.waitForFunction(() => !document.querySelector('#sheet').open); };

check('one section per source, by display name', (await p.locator('#netList .src').count()) === 2 && (await src('Mother server').count()) === 1 && (await src(nodeName).count()) === 1);
const expanded = (pg, n) => pg.locator('#netList .src', { hasText: n }).locator('.srcb').getAttribute('aria-expanded');
check('every section is closed at first', (await expanded(p, 'Mother server')) === 'false' && (await expanded(p, nodeName)) === 'false' && (await p.locator('.mon, .srctabs, #netPanel:visible').count()) === 0);
await p.waitForFunction((n) => /\d+ monitors/.test([...document.querySelectorAll('.srcb')].find((e) => e.textContent.includes(n)).innerText), nodeName);
const lineOf = async (n) => (await src(n).locator('.srcb').innerText()).replace(/\s+/g, ' ').trim();
check('a closed section shows name, status, number of monitors and incidents only', /^Mother server Online 0 monitors No incidents$/.test(await lineOf('Mother server')) && new RegExp('^' + nodeName + ' (Healthy|Degraded|Failing|No result yet) \\d+ monitors (No incidents|\\d+ incidents?)$').test(await lineOf(nodeName)), await lineOf('Mother server') + ' | ' + await lineOf(nodeName));
await p.screenshot({ path: evidence + '/network-closed.png' });
await src(nodeName).locator('.srcb').click();
check('a new node has its default monitors', (await src(nodeName).locator('.mrows .mon').count()) >= 10);
await p.reload(); await p.waitForSelector('#netList .src');
check('open sections survive a reload', (await expanded(p, nodeName)) === 'true' && (await expanded(p, 'Mother server')) === 'false');
await src('Mother server').locator('.srcb').click();

// Every protocol type can be entered; the form asks only what it needs.
const FORM = { icmp: ['127.0.0.2'], tcp: ['127.0.0.1', closedPort], udp: ['127.0.0.1', closedPort], dns: ['example.com'], http: [`http://127.0.0.1:${webPort}/`], https: [`https://127.0.0.1:${closedPort}/`], tls: ['127.0.0.1', closedPort], quic: ['127.0.0.1', closedPort], http2: [`https://127.0.0.1:${closedPort}/`], http3: [`https://127.0.0.1:${closedPort}/`], websocket: [`ws://127.0.0.1:${webPort}/s`], doh: [`https://127.0.0.1:${closedPort}`], dot: ['127.0.0.1', closedPort], doq: ['127.0.0.1', closedPort], ntp: ['127.0.0.1', closedPort], ssh: ['127.0.0.1', webPort], stun: ['127.0.0.1', closedPort] };
let added = 0; const refused = [];
for (const [k, [host, port]] of Object.entries(FORM)) {
  await p.click('#netTools [data-mact=add]'); await p.waitForSelector('#nform');
  await p.click(`[data-mproto=${k}]`); await p.fill('#nform [name=host]', host);
  if (port) await p.fill('#nform [name=port]', port);
  if (k === 'dns') await p.fill('#nform [name=resolver]', '127.0.0.1');
  if (k === 'udp') { await p.selectOption('#nform [name=udpmode]', 'text', { force: true }); await p.fill('#nform [name=send]', 'ping'); await p.fill('#nform [name=expect]', 'pong'); }
  await p.fill('#nform [name=name]', 'Type ' + k); await p.click('#nform [type=submit]');
  const r = await Promise.race([p.waitForSelector('#sheet [data-mopen]', { timeout: 20000 }).then(() => ''), p.waitForSelector('#nresult .notice, #nform [aria-invalid=true]', { timeout: 20000 }).then((e) => e.innerText())]).catch((e) => e.message);
  if (process.env.IVM_VERBOSE) console.log('  ', k, r || 'added', Math.round(performance.now()) + ' ms');
  if (r === '') added++; else refused.push(k + ': ' + r);
  await close();
}
check('all 17 protocol types can be added', added === 17, refused.join(' | '));
const cat = (n) => p.locator('.mon', { hasText: n }).first().getAttribute('data-cat');
await p.waitForTimeout(500);
check('an open HTTP service is healthy, a web server is no SSH server', (await cat('Type http')) === 'healthy' && (await cat('Type ssh')) === 'failing');
check('a closed UDP port is never healthy', (await cat('Type udp')) !== 'healthy' && (await cat('Type quic')) === 'failing');

// Options survive an edit.
await p.locator('.mon', { hasText: 'Type udp' }).locator('[data-mact=menu]').click(); await p.locator('.pop button', { hasText: 'Edit monitor' }).click(); await p.waitForSelector('#nform');
check('an edit shows the stored options', (await p.inputValue('#nform [name=send]')) === 'ping' && (await p.inputValue('#nform [name=expect]')) === 'pong');
await p.locator('#nform summary').click(); await p.fill('#nform [name=warn_ms]', '99999'); await p.click('#nform [type=submit]');
check('a limit out of range is explained', /1 to 60000/.test(await p.locator('#e-adv').innerText()));
await close();

// Diagnoses: here, and on the node through its next report.
async function diagnose(n, limit) {
  await part(n, 'diagnoses'); await src(n).locator('[data-ins=new][data-k=route]').click();
  await p.fill('#insForm [name=host]', '127.0.0.1'); await p.click('#insForm [type=submit]');
  await p.waitForSelector('.dsum', { timeout: limit }); const t = await p.locator('#insReport').innerText(); await close(); return t;
}
const [here, there] = [await diagnose('Mother server', 20000), await diagnose(nodeName, 60000)];
check('a route diagnosis runs on the Mother', /From Mother server/.test(here) && /answers after 1 hop with 0% loss/.test(here));
check('a route diagnosis runs on the node', there.includes('From ' + nodeName) && /answers after 1 hop/.test(there));
check('results are kept per source', (await src('Mother server').locator('[data-ins=report]').count()) === 1 && (await src(nodeName).locator('[data-ins=report]').count()) === 1);
await src('Mother server').locator('[data-ins=new][data-k=load]').click();
check('a load test states its traffic first', /up to 25 MB/.test(await p.locator('#insForm').innerText()));
await p.fill('#insForm [name=host]', '127.0.0.1'); await p.fill('#insForm [name=download]', 'http://example.com/'); await p.fill('#insForm [name=upload]', ''); await p.click('#insForm [type=submit]');
await p.waitForFunction(() => /https/.test(document.querySelector('#insErr').textContent));
check('a load test refuses plain HTTP', true); await close();

await part('Mother server', 'traffic');
const t = await src('Mother server').locator('.srcpart').innerText();
await p.screenshot({ path: evidence + '/network-traffic.png' });
check('the readings start with six values, the rest on request', (await src('Mother server').locator('.srcpart .rd:visible').count()) === 6);
await src('Mother server').locator('[data-all] summary').click(); await p.waitForTimeout(11000);
check('the opened list stays open while values update', (await src('Mother server').locator('.srcpart .rd:visible').count()) > 20 && /TCP resets/.test(await src('Mother server').locator('.srcpart').innerText()));
check('readings show values, and missing ones as not available', /Open TCP\s*\d/.test(t) && !/NaN|undefined|null/.test(t));
await src('Mother server').locator('.rd[data-k=tcp_established]').click(); await p.waitForSelector('#insChart .plot, #insChart .mnone');
check('a reading opens its history', true); await close();
await part('Mother server', 'quality');
check('the quality part lists what is wrong', /Failing/.test(await src('Mother server').locator('.srcpart').innerText()));
await p.screenshot({ path: evidence + '/network-quality.png' });
await part('Mother server', 'monitors'); await part(nodeName, 'monitors');

// Search opens matching sections and hides the others.
await p.fill('#netQ', 'Type ssh'); await p.waitForFunction(() => document.querySelectorAll('.mrows .mon').length === 1);
check('search shows matching sources only', (await p.locator('#netList .src').count()) === 1);
await src('Mother server').locator('.srcb').click(); check('a section can be closed during a search', (await p.locator('.mon').count()) === 0);
await p.fill('#netQ', ''); await p.waitForFunction(() => document.querySelectorAll('#netList .src').length === 2);
check('a search does not change what is remembered', (await expanded(p, 'Mother server')) === 'true');
await src('Mother server').locator('.srcb').click(); await p.fill('#netQ', 'Type ssh'); await p.waitForFunction(() => document.querySelectorAll('.mrows .mon').length === 1);
check('a search opens matches of closed sections', true); await p.fill('#netQ', ''); await p.waitForFunction(() => document.querySelectorAll('#netList .src').length === 2); await src('Mother server').locator('.srcb').click();

await p.click('[data-mact=filters]'); check('filters open on request', (await p.locator('#netFilters button').count()) >= 5 && (await p.locator('.msum button').count()) === 6); await p.waitForTimeout(300); await p.screenshot({ path: evidence + '/network-filters.png' });

await p.click('[data-msort]'); await p.locator('.pop button, .pop [role=option]', { hasText: 'Status, worst first' }).click();
const order = await src('Mother server').locator('.mon[data-cat]').evaluateAll((l) => l.map((e) => e.dataset.cat));
check('sorting puts failing monitors first', order[0] === 'failing' && order.lastIndexOf('failing') < order.indexOf('healthy'), order.join(' '));

// Failure page: likely cause with evidence, and diagnoses that fit.
await p.locator('.mon', { hasText: 'Type ssh' }).locator('.mname').click(); await p.waitForSelector('.autopsy');
const a = await p.locator('.autopsy').innerText();
check('a failing monitor explains itself', /Likely cause/.test(a) && /Evidence/.test(a) && /Next steps/.test(a));
check('its page has what the list leaves out', /Availability/.test(await p.locator('#netMonitors').innerText()) && /127\.0\.0\.1/.test(await p.locator('.mdsub').innerText()) && (await p.locator('[data-mrange]').count()) >= 5);
await p.screenshot({ path: evidence + '/network-explained.png', fullPage: true });

// Keyboard: arrows move between the parts.
await p.goto(base + '/#network'); await p.waitForSelector('#netList .src');
await src('Mother server').locator('[data-mpart=monitors]').focus(); await p.keyboard.press('ArrowRight');
check('arrow keys switch parts and keep the focus', await p.evaluate(() => document.activeElement.dataset.mpart === 'diagnoses' && document.activeElement.getAttribute('aria-selected') === 'true'));
await part('Mother server', 'monitors');
await p.screenshot({ path: evidence + '/network-dark.png', fullPage: true });

// Default monitors: a deleted one stays deleted until it is restored.
const mine = () => src(nodeName).locator('.mrows .mon');
const n0 = await mine().count();
await src(nodeName).locator('.mon', { hasText: 'Ping Quad9' }).locator('[data-mact=menu]').click(); await p.locator('.pop button', { hasText: 'Delete' }).click(); await p.click('[data-mdel=yes]');
await p.waitForFunction(([s, n]) => [...document.querySelectorAll('.src')].find((e) => e.textContent.includes(s)).querySelectorAll('.mrows .mon').length === n, [nodeName, n0 - 1]);
const provide = async (all) => { await src(nodeName).locator('[data-smenu]').click(); await p.locator('.pop button', { hasText: 'Default monitors' }).click(); await p.click(all ? '[data-ins=provide][data-restore]' : '[data-ins=provide]:not([data-restore])'); await p.waitForFunction(() => /Default monitors:/.test(document.querySelector('#toast').textContent)); const t = await p.locator('#toast').innerText(); await p.waitForTimeout(900); return t; };
const t1 = await provide(false);
check('adding again does not recreate a deleted monitor', /1 deleted by you/.test(t1) && (await mine().count()) === n0 - 1, t1);
await p.evaluate(() => { document.querySelector('#toast').textContent = ''; });
await provide(true); check('restoring brings it back', (await mine().count()) === n0);

// Alert rules per server.
await p.goto(base + '/#settings'); await p.waitForSelector('#ruleBox', { state: 'attached' });
await p.evaluate(() => { document.getElementById('thresholds').closest('details').open = true; document.getElementById('ruleBox').open = true; });
await p.selectOption('#ruleForm [name=scope]', { label: nodeName }); await p.fill('#ruleForm [name="open:host_cpu"]', '97'); await p.click('#ruleForm [type=submit]');
await p.waitForFunction(() => /Saved/.test(document.querySelector('#ruleEd').textContent));
const own = await p.inputValue('#ruleForm [name="open:host_cpu"]'); await p.selectOption('#ruleForm [name=scope]', 'mother');
const other = p.locator('#ruleForm [name="open:host_cpu"]');
check('a node can have its own limit; other servers keep the common one', own === '97' && (await other.inputValue()) === '' && (await other.getAttribute('placeholder')) === '90');
await p.evaluate(() => { document.getElementById('provision').closest('details').open = true; });
await p.waitForSelector('#provForm'); await p.click('#provForm [type=submit]');
await p.waitForFunction(() => /^Saved: /.test(document.querySelector('#pres')?.textContent || ''));
check('the default profile can be saved', true);

// Signing out and in again keeps the preference: it is no session data.
await p.click('[data-act=logout]'); await p.waitForSelector('input'); await p.locator('input').first().click();
await p.keyboard.type('01258947'); await p.keyboard.press('Enter'); await p.waitForSelector('#side', { state: 'attached' });
await p.goto(base + '/#network'); await p.waitForSelector('#netList .src');
check('open sections are remembered after signing in again', (await expanded(p, 'Mother server')) === 'true' && (await expanded(p, nodeName)) === 'true');
await src('Mother server').locator('.srcb').click(); await p.reload(); await p.waitForSelector('#netList .src');
check('and so is closing one', (await expanded(p, 'Mother server')) === 'false');

// Phone, light.
const m = await open({ viewport: { width: 390, height: 844 }, isMobile: true, hasTouch: true, colorScheme: 'light' });
check('another browser starts closed', (await expanded(m, 'Mother server')) === 'false' && (await expanded(m, nodeName)) === 'false');
const box = await m.locator('.srcb').first().boundingBox(); check('closed sections are compact and easy to touch', box.height >= 44 && box.height <= 76, String(box.height));
await m.screenshot({ path: evidence + '/network-phone-closed.png' });
await m.locator('.srcb', { hasText: 'Mother server' }).tap();
check('no sideways scrolling on a phone', (await m.evaluate(() => document.documentElement.scrollWidth)) <= 390);
check('names, status and latency are not cut off', await m.evaluate(() => [...document.querySelectorAll('.mon .mst, .mon .mlat, .srcb small')].every((e) => e.scrollWidth <= e.clientWidth + 1)));
await m.screenshot({ path: evidence + '/network-phone.png' });
await m.click('#netTools [data-mact=add]'); await m.waitForSelector('#nform');
check('the form fits a phone', await m.evaluate(() => { const s = document.querySelector('#sheet'); return s.scrollWidth <= s.clientWidth + 1; }));
check('no script errors', errors.length === 0, errors.join('\n'));
await b.close(); process.exit(fail ? 1 : 0);
