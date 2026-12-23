/* IVM dashboard. Plain browser JavaScript, no external code, no CDN.
 * The PIN is never compared here: the server decides. Nothing secret is
 * stored in localStorage (only language and theme preferences). */
'use strict';
(() => {
  // Login credential: a numeric code of PIN_LEN digits, or a password.
  let PIN_LEN = 6;
  let PASSWORD = false;

  // ------------------------------------------------------------ i18n
  const T = {
    en: {
      'login.title': 'Welcome back', 'login.label': 'Enter your access code', 'login.hint': 'Enter your {n}-digit login code', 'login.labelPw': 'Password', 'login.hintPw': 'Enter your panel password', 'login.submit': 'Sign in',
      'login.show': 'Show', 'login.hide': 'Hide', 'login.delete': 'Delete', 'login.verifying': 'Verifying…',
      'login.wrong': 'That login was not accepted. Try again.', 'login.accepted': 'Signed in.',
      'login.limited': 'Too many attempts. Try again in {t}. To recover now, run sudo ivm auth reset over SSH.',
      'login.timeout': 'The server did not answer in time. Check the connection and try again.',
      'login.network': 'Cannot reach IVM. Check your network or VPN, then try again.',
      'login.server': 'IVM had a problem ({code}). Try again, or check sudo ivm status over SSH.',
      'login.unprovisioned': 'No login is set. Run sudo ivm auth reset over SSH.',
      'login.busy': 'IVM is busy verifying another attempt. Try again shortly.',
      'login.tooLong': 'The login code has exactly {n} digits.',
      'nav.overview': 'Overview', 'nav.server': 'Server & Network', 'nav.panels': 'VPN Panels', 'nav.subs': 'Subscriptions',
      'nav.alerts': 'Alerts & Telegram', 'nav.settings': 'Settings', 'nav.logout': 'Sign out',
      'theme.system': 'Theme: system', 'theme.dark': 'Theme: dark', 'theme.light': 'Theme: light',
      'ov.title': 'Overview', 'ov.uptime': 'Host uptime', 'ov.freshness': 'Freshness', 'ov.lastAttempt': 'Last attempt',
      'ov.lastSuccess': 'Last success', 'ov.source': 'Source', 'ov.scope': 'Scope', 'ov.observer': 'Observation point',
      'ov.every': 'every {n} s', 'ov.ago': '{n} s ago', 'ov.never': 'never', 'ov.unavailable': 'Unavailable ({r})',
      'ov.db': 'Database', 'ov.schema': 'schema v{n}', 'ov.loading': 'Loading…', 'ov.error': 'Status is unavailable right now. Retrying.',
      'ov.next': 'Next', 'ov.nextText': 'Resource, network, panel and subscription monitoring arrive in later phases. Only real measurements are shown here.',
      'state.fresh': 'fresh', 'state.stale': 'stale', 'state.missing': 'missing', 'state.clock_skew': 'clock skew', 'state.ok': 'ok', 'state.degraded': 'degraded',
      'soon': 'This page is not available yet. It will show real data once its monitoring is implemented ({phase}).',
      'set.title': 'Settings', 'set.language': 'Language', 'set.theme': 'Theme', 'set.system': 'System', 'set.dark': 'Dark', 'set.light': 'Light',
      'set.tls': 'Certificate', 'set.access': 'Access', 'set.recovery': 'Forgot the PIN or locked out? Over SSH, run',
      'set.session': 'Session ends', 'set.version': 'Version', 'set.origin': 'Address', 'set.sources': 'Allowed sources',
      'set.expires': 'Expires', 'set.san': 'Names', 'set.mode': 'Mode', 'set.mode.lab': 'restricted lab CA', 'set.mode.import': 'imported',
      'units.d': 'd', 'units.h': 'h', 'units.m': 'm', 'units.s': 's',
    },
  };
  const lang = 'en'; // the web panel is English-only (LTR)
  const t = (k, vars) => {
    let s = (T[lang] && T[lang][k]) || T.en[k] || k;
    if (vars) for (const [a, b] of Object.entries(vars)) s = s.replace('{' + a + '}', String(b));
    return s;
  };
  // Numbers in the active locale (Persian digits in Persian).
  const num = (n) => new Intl.NumberFormat('en-US', { useGrouping: false }).format(n);
  const $ = (s, r = document) => r.querySelector(s);
  const $$ = (s, r = document) => Array.from(r.querySelectorAll(s));
  const reduceMotion = () => window.matchMedia('(prefers-reduced-motion: reduce)').matches;

  function applyTheme() {
    const b = $('[data-action="theme"]');
    if (b) b.textContent = t('theme.' + IVMTheme.pref());
  }
  function applyLang() {
    const html = document.documentElement;
    html.lang = lang;
    html.dir = 'ltr';
    $$('[data-i18n]').forEach((el) => { el.textContent = t(el.dataset.i18n, { n: PIN_LEN }); });
    $$('[data-i18n-label]').forEach((el) => el.setAttribute('aria-label', t(el.dataset.i18nLabel)));
    document.title = 'IVM';
    applyTheme();
    if (login) login.refreshText();
  }
  document.addEventListener('ivm-theme', applyTheme);

  // Persian (U+06F0..) and Arabic-Indic (U+0660..) digits map to ASCII,
  // exactly as on the server. Anything else is not a digit.
  function normDigit(c) {
    const cp = c.codePointAt(0);
    if (cp >= 0x30 && cp <= 0x39) return c;
    if (cp >= 0x6f0 && cp <= 0x6f9) return String(cp - 0x6f0);
    if (cp >= 0x660 && cp <= 0x669) return String(cp - 0x660);
    return null;
  }

  async function api(path, opts = {}) {
    const ctrl = new AbortController();
    const timer = setTimeout(() => ctrl.abort('timeout'), opts.timeout || 12000);
    try {
      const headers = { Accept: 'application/json' };
      if (opts.body !== undefined) headers['Content-Type'] = 'application/json';
      if (opts.csrf) headers['X-CSRF-Token'] = opts.csrf;
      const r = await fetch(path, {
        method: opts.method || 'GET', headers, credentials: 'same-origin', cache: 'no-store',
        body: opts.body === undefined ? undefined : JSON.stringify(opts.body), signal: opts.signal || ctrl.signal,
      });
      let data = null;
      try { data = await r.json(); } catch { data = null; }
      return { status: r.status, data, retryAfter: r.headers.get('Retry-After') };
    } catch (e) {
      const timeout = ctrl.signal.aborted && ctrl.signal.reason === 'timeout';
      return { status: 0, error: timeout ? 'timeout' : (e && e.name === 'AbortError' ? 'aborted' : 'network') };
    } finally {
      clearTimeout(timer);
    }
  }

  // ------------------------------------------------------------ login
  let login = null;
  // Shape the sign-in form for the stored credential (from /api/v1/session).
  function configureCredential(c) {
    if (!c) return;
    const wrap = $('#pin-wrap');
    if (c.kind === 'password') {
      PASSWORD = true;
      wrap.classList.add('password');
      const input = $('#pin-input');
      input.type = 'password';
      input.autocomplete = 'current-password';
      $('[data-i18n="login.label"]').dataset.i18n = 'login.labelPw';
      $('#pin-hint').dataset.i18n = 'login.hintPw';
      return;
    }
    const n = Math.max(6, Math.min(32, Number(c.length) || 6));
    PIN_LEN = n;
    $('#pin-input').placeholder = '•'.repeat(n);
    $('#pin-input').classList.toggle('long', n > 10);
  }
  function createLogin() {
    const view = $('#login-view');
    const input = $('#pin-input');
    const wrap = $('#pin-wrap');
    const statusEl = $('#pin-status');
    const fill = $('#pin-fill');
    const reveal = $('#reveal');
    const button = $('#pw-submit');
    let digits = '';          // logical value (mirrors input.value)
    let phase = 'ready';      // ready | verifying | wrong | limited | accepted
    let limitTimer = null;
    let reqCtrl = null;
    const timers = new Set();
    const later = (fn, ms) => { const id = setTimeout(() => { timers.delete(id); fn(); }, ms); timers.add(id); return id; };
    input.inputMode = PASSWORD ? 'text' : 'numeric';

    function setStatus(msg, cls) {
      statusEl.textContent = msg || '';
      statusEl.className = 'status' + (cls ? ' ' + cls : '');
      statusEl.parentElement.classList.toggle('said', !!msg);
    }
    function setPhase(p) {
      phase = p;
      input.readOnly = p !== 'ready';
      wrap.setAttribute('aria-busy', String(p === 'verifying'));
      for (const c of ['verifying', 'wrong', 'accepted']) wrap.classList.toggle(c, p === c);
      view.dataset.phase = p;
      // Not `disabled`: the button keeps focus and the press is ignored.
      button.setAttribute('aria-disabled', String(p !== 'ready'));
      button.setAttribute('aria-label', t(p === 'verifying' ? 'login.verifying' : p === 'accepted' ? 'login.accepted' : 'login.submit'));
    }
    function progress() { fill.style.transform = `scaleX(${PASSWORD ? 0 : digits.length / PIN_LEN})`; }
    function setReveal(on) {
      input.type = on ? 'text' : 'password';
      reveal.setAttribute('aria-pressed', String(on));
      reveal.setAttribute('aria-label', t(on ? 'login.hide' : 'login.show'));
      reveal.title = t(on ? 'login.hide' : 'login.show');
    }
    function clearEntry() { digits = ''; input.value = ''; progress(); }

    function onInput() {
      if (phase !== 'ready') { input.value = digits; return; }
      // Typing during the entrance finishes it at once.
      view.classList.add('settled');
      if (PASSWORD) { digits = input.value; setStatus(''); return; }
      const next = Array.from(input.value).map(normDigit).filter((d) => d !== null).join('');
      if (next.length > PIN_LEN) {
        // No truncation: refuse input longer than the code.
        input.value = digits;
        setStatus(t('login.tooLong', { n: PIN_LEN }), 'warn');
        return;
      }
      setStatus('');
      digits = next;
      if (input.value !== next) input.value = next;
      progress();
      if (digits.length === PIN_LEN) submit(); // a complete code signs in by itself
    }

    async function submit() {
      if (phase !== 'ready') return; // exactly one request per entry
      setPhase('verifying');
      setStatus(t('login.verifying'));
      reqCtrl = new AbortController();
      const r = await api('api/v1/auth/login', { method: 'POST', body: { pin: digits }, signal: reqCtrl.signal, timeout: 15000 });
      reqCtrl = null;
      if (phase !== 'verifying') return; // hidden/unmounted meanwhile
      if (r.status === 200) return accepted(r.data);
      if (r.status === 401) return wrong();
      if (r.status === 429) return limitedFor(Number(r.retryAfter) || (r.data && r.data.retry_after_seconds) || 60);
      if (r.error === 'aborted') return reset('');
      if (r.status === 0) return reset(t(r.error === 'timeout' ? 'login.timeout' : 'login.network'), 'bad');
      if (r.status === 503 && r.data && r.data.error === 'not_provisioned') return reset(t('login.unprovisioned'), 'bad');
      if (r.status === 503 && r.data && r.data.error === 'busy') return reset(t('login.busy'), 'warn');
      return reset(t('login.server', { code: (r.data && r.data.error) || r.status }), 'bad');
    }

    function reset(msg, cls) {
      clearEntry();
      setPhase('ready');
      setStatus(msg, cls);
      input.focus({ preventScroll: true });
    }
    function wrong() {
      setPhase('wrong');
      setStatus(t('login.wrong'), 'bad');
      later(() => reset(t('login.wrong'), 'bad'), 420);
    }
    function accepted(data) {
      setPhase('accepted');
      setStatus(t('login.accepted'), 'ok');
      const go = () => {
        if (/\/login$/.test(location.pathname)) { location.replace('./'); return; }
        clearEntry(); setPhase('ready'); setStatus(''); showApp(data && data.csrf);
      };
      if (reduceMotion()) { go(); return; }
      // Browsers with cross-document transitions carry the logo into the
      // dashboard; others get a short exit here and a glide there.
      if (!('PageRevealEvent' in window)) {
        view.classList.add('leaving');
        try { sessionStorage.setItem('ivm-glide', '1'); } catch { /* private mode */ }
      }
      setTimeout(go, 260);
    }
    function fmtWait(s) {
      const m = Math.floor(s / 60), sec = s % 60;
      return m > 0 ? `${num(m)} ${t('units.m')} ${num(sec)} ${t('units.s')}` : `${num(sec)} ${t('units.s')}`;
    }
    function limitedFor(seconds) {
      clearEntry();
      setPhase('limited');
      const until = Date.now() + Math.max(1, Math.ceil(seconds)) * 1000;
      const tick = () => {
        const left = Math.ceil((until - Date.now()) / 1000);
        if (left <= 0) { clearInterval(limitTimer); limitTimer = null; reset(''); return; }
        setStatus(t('login.limited', { t: fmtWait(left) }), 'warn');
      };
      clearInterval(limitTimer);
      tick();
      limitTimer = setInterval(tick, 1000);
    }

    // Events
    input.addEventListener('input', onInput);
    input.addEventListener('keydown', (e) => {
      if (!PASSWORD && e.repeat && /^\d$/.test(e.key)) { e.preventDefault(); return; } // a held key adds one digit
      if (e.key === 'Enter') { e.preventDefault(); press(); }
    });
    function press() {
      if (phase !== 'ready') return;
      if (PASSWORD ? digits.length : digits.length === PIN_LEN) { submit(); return; }
      if (!PASSWORD) setStatus(t('login.hint', { n: PIN_LEN }), 'warn');
      input.focus();
    }
    // Keep the caret and the on-screen keyboard while using the controls.
    for (const b of [button, reveal]) b.addEventListener('pointerdown', (e) => { if (document.activeElement === input) e.preventDefault(); });
    button.addEventListener('click', press);
    reveal.addEventListener('click', () => {
      const on = input.type === 'password', at = input.selectionStart;
      setReveal(on);
      if (document.activeElement === input && at !== null) input.setSelectionRange(at, at);
    });
    document.addEventListener('visibilitychange', () => {
      if (document.visibilityState !== 'hidden') return;
      if (input.type === 'text') setReveal(false);
      if (reqCtrl) reqCtrl.abort();
      if (phase === 'verifying' || phase === 'wrong') { timers.forEach(clearTimeout); timers.clear(); reset(''); }
    });
    setReveal(false);

    return {
      show() { reset(''); },
      refreshText() { setReveal(input.type === 'text'); if (phase === 'ready') setStatus(''); },
    };
  }

  // ------------------------------------------------------------ app
  let csrf = null;
  let pollTimer = null;
  let currentPage = 'overview';
  const PHASE_OF = { panels: 'Phase 4', subs: 'Phase 5', alerts: 'Phase 6' };
  // Pages and Overview sections contributed by other bundled scripts.
  const pages = {};
  const overviewExtras = [];
  window.IVM = {
    t, num, esc: (s) => esc(s), api: (p, o) => api(p, o), fmtTime: (i) => fmtTime(i), $, $$,
    lang: () => lang, csrf: () => csrf, onUnauthorized: () => { csrf = null; showLogin(); },
    addStrings(dict) { for (const l of Object.keys(dict)) Object.assign(T[l], dict[l]); },
    registerPage(name, fn) { pages[name] = fn; },
    registerOverview(fn) { overviewExtras.push(fn); },
    current: () => currentPage,
  };

  function showLogin() {
    stopPolling();
    $('#app-view').hidden = true;
    $('#login-view').hidden = false;
    $('#login-view').classList.remove('leaving');
    if (!login) login = createLogin();
    login.show();
    applyLang();
  }
  window.addEventListener('pageshow', () => { const v = $('#login-view'); if (v) v.classList.remove('leaving'); });
  function showApp(token) {
    if (token) csrf = token;
    $('#login-view').hidden = true;
    $('#app-view').hidden = false;
    const page = (location.hash || '#overview').slice(1);
    navigate(Object.prototype.hasOwnProperty.call(PHASE_OF, page) || pages[page] || page === 'settings' || page === 'overview' ? page : 'overview');
  }
  function stopPolling() { if (pollTimer) { clearInterval(pollTimer); pollTimer = null; } }
  function esc(s) { return String(s == null ? '' : s).replace(/[&<>"']/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' }[c])); }
  function fmtDuration(sec) {
    sec = Math.max(0, Math.floor(sec));
    const d = Math.floor(sec / 86400), h = Math.floor((sec % 86400) / 3600), m = Math.floor((sec % 3600) / 60), s = sec % 60;
    const sep = lang === 'fa' ? ' ' : '';
    return [[d, 'd'], [h, 'h'], [m, 'm'], [s, 's']].map(([v, u]) => `${num(v)}${sep}${t('units.' + u)}`).join(' ');
  }
  function fmtTime(iso) {
    if (!iso) return t('ov.never');
    try {
      // dateStyle/timeStyle cannot be combined with timeZoneName, so list fields.
      return new Intl.DateTimeFormat('en-GB', {
        year: 'numeric', month: 'short', day: 'numeric', hour: '2-digit', minute: '2-digit', second: '2-digit', timeZoneName: 'short',
      }).format(new Date(iso));
    } catch { return iso; }
  }

  async function handle401(r) {
    if (r.status === 401) { csrf = null; showLogin(); return true; }
    return false;
  }

  async function renderOverview() {
    const page = $('#page');
    if (!page.dataset.loaded) page.innerHTML = `<h1>${esc(t('ov.title'))}</h1><p class="empty">${esc(t('ov.loading'))}</p>`;
    const r = await api('api/v1/status');
    if (currentPage !== 'overview') return;
    if (await handle401(r)) return;
    if (r.status !== 200 || !r.data) { page.innerHTML = `<h1>${esc(t('ov.title'))}</h1><p class="status bad">${esc(t('ov.error'))}</p>`; return; }
    const s = r.data.status, u = s.uptime;
    const value = u.value != null ? fmtDuration(u.value) : t('ov.unavailable', { r: u.missing_reason || '-' });
    page.dataset.loaded = '1';
    page.innerHTML = `
      <h1>${esc(t('ov.title'))} <span class="badge ${esc(s.state)}">${esc(t('state.' + s.state))}</span></h1>
      <div class="grid">
        <section class="panel" aria-labelledby="up-h">
          <h2 id="up-h">${esc(t('ov.uptime'))}</h2>
          <div class="metric">${esc(value)}</div>
          <dl class="kv">
            <dt>${esc(t('ov.freshness'))}</dt><dd><span class="badge ${esc(u.freshness)}">${esc(t('state.' + u.freshness))}</span></dd>
            <dt>${esc(t('ov.lastAttempt'))}</dt><dd>${esc(fmtTime(u.last_attempt_at))}${u.age_seconds != null ? ' · ' + esc(t('ov.ago', { n: num(Math.round(u.age_seconds)) })) : ''}</dd>
            <dt>${esc(t('ov.lastSuccess'))}</dt><dd>${esc(fmtTime(u.last_success_at))}</dd>
            <dt>${esc(t('ov.source'))}</dt><dd><span class="ltr">${esc(u.source)}</span> · ${esc(t('ov.every', { n: num(s.expected_interval_seconds) }))}</dd>
          </dl>
        </section>
        <section class="panel">
          <h2>${esc(t('ov.observer'))}</h2>
          <div class="metric">${esc(s.observer_label)}</div>
          <dl class="kv">
            <dt>ID</dt><dd class="ltr">${esc(s.observer_id)}</dd>
            <dt>${esc(t('ov.scope'))}</dt><dd>${esc(s.scope)}</dd>
            <dt>${esc(t('ov.db'))}</dt><dd>${esc(t('ov.schema', { n: num(s.schema_version) }))} · ${s.database_ok ? 'ok' : 'integrity failed'}</dd>
          </dl>
        </section>
      </div>
      <div id="ov-extra"></div>`;
    for (const fn of overviewExtras) { try { await fn($('#ov-extra')); } catch (e) { /* section shows its own error state */ } }
  }

  async function renderSettings() {
    const page = $('#page');
    const r = await api('api/v1/settings');
    if (currentPage !== 'settings') return;
    if (await handle401(r)) return;
    const d = r.data || {};
    const c = (d.web && d.web.certificate) || null;
    const btn = (attr, val, label, pressed) => `<button type="button" data-${attr}="${val}" aria-pressed="${pressed}">${esc(label)}</button>`;
    page.innerHTML = `
      <h1>${esc(t('set.title'))}</h1>
      <div class="grid">
        <section class="panel"><h2>${esc(t('set.theme'))}</h2>
          <div class="select-row">${['system', 'dark', 'light'].map((m) => btn('set-theme', m, t('set.' + m), IVMTheme.pref() === m)).join('')}</div>
        </section>
        <section class="panel"><h2>${esc(t('set.access'))}</h2>
          <dl class="kv">
            <dt>${esc(t('set.origin'))}</dt><dd class="ltr">${esc(d.web && d.web.origin)}</dd>
            <dt>${esc(t('set.sources'))}</dt><dd class="ltr">${esc(d.web && d.web.allowed_sources && d.web.allowed_sources.join(', '))}</dd>
            <dt>${esc(t('set.session'))}</dt><dd>${esc(fmtTime(d.session && d.session.idle_expires_at))}</dd>
          </dl>
          <p>${esc(t('set.recovery'))} <code>sudo ivm auth reset</code></p>
        </section>
        <section class="panel"><h2>${esc(t('set.tls'))}</h2>
          ${c ? `<dl class="kv">
            <dt>${esc(t('set.mode'))}</dt><dd>${esc(t('set.mode.' + (d.web.tls_mode || 'import')))}</dd>
            <dt>${esc(t('set.san'))}</dt><dd class="ltr">${esc(c.subject_alt_names.join(', '))}</dd>
            <dt>${esc(t('set.expires'))}</dt><dd>${esc(fmtTime(c.not_after))}</dd>
          </dl>` : '<p class="empty">-</p>'}
        </section>
        <section class="panel"><h2>${esc(t('set.version'))}</h2><div class="metric">${esc(d.version || '-')}</div></section>
      </div>`;
    $$('[data-set-theme]', page).forEach((b) => b.addEventListener('click', () => { IVMTheme.set(b.dataset.setTheme, b); renderSettings(); }));
  }

  function renderSoon(page) {
    $('#page').innerHTML = `<h1>${esc(t('nav.' + page))}</h1><section class="panel"><p class="empty">${esc(t('soon', { phase: PHASE_OF[page] }))}</p></section>`;
  }

  function navigate(page) {
    currentPage = page;
    stopPolling();
    $$('#nav a').forEach((a) => { if (a.dataset.page === page) a.setAttribute('aria-current', 'page'); else a.removeAttribute('aria-current'); });
    const p = $('#page');
    delete p.dataset.loaded;
    if (page === 'overview') { renderOverview(); pollTimer = setInterval(() => { if (document.visibilityState === 'visible') renderOverview(); }, 10000); }
    else if (page === 'settings') renderSettings();
    else if (pages[page]) { pages[page](); pollTimer = setInterval(() => { if (document.visibilityState === 'visible') pages[page](true); }, 15000); }
    else renderSoon(page);
    p.focus({ preventScroll: true });
  }

  function wire() {
    $$('#nav a').forEach((a) => a.addEventListener('click', (e) => { e.preventDefault(); history.replaceState(null, '', '#' + a.dataset.page); navigate(a.dataset.page); }));
    $('#logout').addEventListener('click', async () => {
      await api('api/v1/auth/logout', { method: 'POST', body: {}, csrf });
      csrf = null;
      location.replace('login');
    });
    $('[data-action="theme"]').addEventListener('click', (e) => {
      IVMTheme.set({ system: 'dark', dark: 'light', light: 'system' }[IVMTheme.pref()], e.currentTarget);
    });
  }

  async function boot() {
    applyLang();
    wire();
    const r = await api('api/v1/session');
    if (r.status === 200 && r.data && !r.data.authenticated) configureCredential(r.data.credential);
    if (r.status === 200 && r.data && r.data.authenticated) { if (/\/login$/.test(location.pathname)) { location.replace('./'); return; } showApp(r.data.csrf); } else { showLogin(); }
    applyLang();
  }
  // Deferred scripts (monitor.js) register first; boot after all have run.
  if (document.readyState === 'complete') boot(); else document.addEventListener('DOMContentLoaded', boot);
})();
