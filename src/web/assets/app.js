/* IVM sign-in page. Plain browser JavaScript, no external code, no CDN.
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
      'theme.system': 'Theme: system', 'theme.dark': 'Theme: dark', 'theme.light': 'Theme: light',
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

  // ------------------------------------------------------------ page
  function showLogin() {
    $('#login-view').hidden = false;
    $('#login-view').classList.remove('leaving');
    if (!login) login = createLogin();
    login.show();
    applyLang();
  }
  window.addEventListener('pageshow', () => { const v = $('#login-view'); if (v) v.classList.remove('leaving'); });
  function wire() {
    $('[data-action="theme"]').addEventListener('click', (e) => {
      IVMTheme.set({ system: 'dark', dark: 'light', light: 'system' }[IVMTheme.pref()], e.currentTarget);
    });
  }

  async function boot() {
    applyLang();
    wire();
    const r = await api('api/v1/session');
    if (r.status === 200 && r.data && !r.data.authenticated) configureCredential(r.data.credential);
    if (r.status === 200 && r.data && r.data.authenticated) { location.replace('./'); return; }
    showLogin();
    applyLang();
  }
  boot();
})();
