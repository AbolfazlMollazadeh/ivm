/* IVM dashboard. Plain browser JavaScript, no external code, no CDN.
 * The PIN is never compared here: the server decides. Nothing secret is
 * stored in localStorage (only language and theme preferences). */
'use strict';
(() => {
  const PIN_LEN = 6;

  // ------------------------------------------------------------ i18n
  const T = {
    en: {
      'login.title': 'Sign in to IVM', 'login.label': 'Access PIN', 'login.hint': 'Enter your six-digit access code',
      'login.show': 'Show', 'login.hide': 'Hide', 'login.delete': 'Delete', 'login.verifying': 'Verifying…',
      'login.wrong': 'That PIN was not accepted. Try again.', 'login.accepted': 'Signed in.',
      'login.limited': 'Too many attempts. Try again in {t}. To recover now, run sudo ivm auth reset over SSH.',
      'login.timeout': 'The server did not answer in time. Check the connection and try again.',
      'login.network': 'Cannot reach IVM. Check your network or VPN, then try again.',
      'login.server': 'IVM had a problem ({code}). Try again, or check sudo ivm status over SSH.',
      'login.unprovisioned': 'No access PIN is set. Run sudo ivm auth reset over SSH.',
      'login.busy': 'IVM is busy verifying another attempt. Try again shortly.',
      'login.tooLong': 'The access PIN has exactly six digits.',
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
    fa: {
      'login.title': 'ورود به IVM', 'login.label': 'کد دسترسی', 'login.hint': 'کد دسترسی شش‌رقمی خود را وارد کنید',
      'login.show': 'نمایش', 'login.hide': 'پنهان', 'login.delete': 'حذف', 'login.verifying': 'در حال بررسی…',
      'login.wrong': 'این کد پذیرفته نشد. دوباره تلاش کنید.', 'login.accepted': 'وارد شدید.',
      'login.limited': 'تلاش‌ها بیش از حد مجاز بود. {t} دیگر دوباره تلاش کنید. برای بازیابی فوری، از طریق SSH دستور sudo ivm auth reset را اجرا کنید.',
      'login.timeout': 'سرور به‌موقع پاسخ نداد. اتصال را بررسی کنید و دوباره تلاش کنید.',
      'login.network': 'دسترسی به IVM ممکن نیست. شبکه یا VPN خود را بررسی کنید و دوباره تلاش کنید.',
      'login.server': 'IVM با مشکل روبه‌رو شد ({code}). دوباره تلاش کنید یا از طریق SSH دستور sudo ivm status را بررسی کنید.',
      'login.unprovisioned': 'هنوز کد دسترسی تنظیم نشده است. از طریق SSH دستور sudo ivm auth reset را اجرا کنید.',
      'login.busy': 'IVM در حال بررسی تلاش دیگری است. کمی بعد دوباره تلاش کنید.',
      'login.tooLong': 'کد دسترسی دقیقاً شش رقم دارد.',
      'nav.overview': 'نمای کلی', 'nav.server': 'سرور و شبکه', 'nav.panels': 'پنل‌های VPN', 'nav.subs': 'اشتراک‌ها',
      'nav.alerts': 'هشدارها و تلگرام', 'nav.settings': 'تنظیمات', 'nav.logout': 'خروج',
      'theme.system': 'پوسته: سیستم', 'theme.dark': 'پوسته: تیره', 'theme.light': 'پوسته: روشن',
      'ov.title': 'نمای کلی', 'ov.uptime': 'مدت روشن‌بودن سرور', 'ov.freshness': 'تازگی داده', 'ov.lastAttempt': 'آخرین تلاش',
      'ov.lastSuccess': 'آخرین موفقیت', 'ov.source': 'منبع', 'ov.scope': 'دامنه', 'ov.observer': 'نقطه مشاهده',
      'ov.every': 'هر {n} ثانیه', 'ov.ago': '{n} ثانیه پیش', 'ov.never': 'هرگز', 'ov.unavailable': 'در دسترس نیست ({r})',
      'ov.db': 'پایگاه داده', 'ov.schema': 'نسخه طرح {n}', 'ov.loading': 'در حال بارگذاری…', 'ov.error': 'وضعیت فعلاً در دسترس نیست. دوباره تلاش می‌شود.',
      'ov.next': 'گام بعد', 'ov.nextText': 'پایش منابع، شبکه، پنل‌ها و اشتراک‌ها در فازهای بعدی اضافه می‌شود. اینجا فقط اندازه‌گیری‌های واقعی نمایش داده می‌شود.',
      'state.fresh': 'تازه', 'state.stale': 'کهنه', 'state.missing': 'ناموجود', 'state.clock_skew': 'ناهماهنگی ساعت', 'state.ok': 'سالم', 'state.degraded': 'دچار افت',
      'soon': 'این صفحه هنوز در دسترس نیست. پس از پیاده‌سازی پایش مربوط، داده واقعی نمایش می‌دهد ({phase}).',
      'set.title': 'تنظیمات', 'set.language': 'زبان', 'set.theme': 'پوسته', 'set.system': 'سیستم', 'set.dark': 'تیره', 'set.light': 'روشن',
      'set.tls': 'گواهی', 'set.access': 'دسترسی', 'set.recovery': 'کد را فراموش کرده‌اید یا دسترسی قفل شده است؟ از طریق SSH اجرا کنید',
      'set.session': 'پایان نشست', 'set.version': 'نسخه', 'set.origin': 'نشانی', 'set.sources': 'مبدأهای مجاز',
      'set.expires': 'انقضا', 'set.san': 'نام‌ها', 'set.mode': 'نوع', 'set.mode.lab': 'مرجع آزمایشگاهی محدود', 'set.mode.import': 'واردشده',
      'units.d': 'روز', 'units.h': 'ساعت', 'units.m': 'دقیقه', 'units.s': 'ثانیه',
    },
  };
  const store = {
    get(k) { try { return localStorage.getItem('ivm.' + k); } catch { return null; } },
    set(k, v) { try { localStorage.setItem('ivm.' + k, v); } catch { /* storage unavailable */ } },
  };
  let lang = store.get('lang') === 'fa' ? 'fa' : 'en';
  let themePref = ['dark', 'light', 'system'].includes(store.get('theme')) ? store.get('theme') : 'system';
  const t = (k, vars) => {
    let s = (T[lang] && T[lang][k]) || T.en[k] || k;
    if (vars) for (const [a, b] of Object.entries(vars)) s = s.replace('{' + a + '}', String(b));
    return s;
  };
  // Numbers in the active locale (Persian digits in Persian).
  const num = (n) => new Intl.NumberFormat(lang === 'fa' ? 'fa-IR' : 'en-US', { useGrouping: false }).format(n);
  const $ = (s, r = document) => r.querySelector(s);
  const $$ = (s, r = document) => Array.from(r.querySelectorAll(s));
  const reduceMotion = () => window.matchMedia('(prefers-reduced-motion: reduce)').matches;

  function applyTheme() {
    const sys = window.matchMedia('(prefers-color-scheme: light)').matches ? 'light' : 'dark';
    document.documentElement.dataset.theme = themePref === 'system' ? sys : themePref;
    const b = $('[data-action="theme"]');
    if (b) b.textContent = t('theme.' + themePref);
  }
  function applyLang() {
    const html = document.documentElement;
    html.lang = lang;
    html.dir = lang === 'fa' ? 'rtl' : 'ltr';
    $$('[data-i18n]').forEach((el) => { el.textContent = t(el.dataset.i18n); });
    $$('[data-i18n-label]').forEach((el) => el.setAttribute('aria-label', t(el.dataset.i18nLabel)));
    const lb = $('[data-action="lang"]');
    if (lb) lb.textContent = lang === 'fa' ? 'English' : 'فارسی';
    document.title = 'IVM';
    applyTheme();
    if (login) login.refreshText();
  }
  window.matchMedia('(prefers-color-scheme: light)').addEventListener('change', applyTheme);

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
  function createLogin() {
    const input = $('#pin-input');
    const wrap = $('#pin-wrap');
    const cells = $$('.cell', wrap);
    const keypad = $('#keypad');
    const statusEl = $('#pin-status');
    const particles = $('#particles');
    const reveal = $('#reveal');
    let digits = '';          // logical value (mirrors input.value)
    let landed = 0;           // cells whose flight has settled
    let flights = [];         // active dot animations
    let revealed = false;
    let phase = 'ready';      // ready | verifying | wrong | limited | accepted
    let submitted = false;    // exactly one request per complete entry
    let limitTimer = null;
    let reqCtrl = null;
    const timers = new Set();
    const later = (fn, ms) => { const id = setTimeout(() => { timers.delete(id); fn(); }, ms); timers.add(id); return id; };
    const coarse = window.matchMedia('(pointer: coarse)').matches;
    // One keypad on phones: suppress the native keyboard when ours is used.
    input.inputMode = coarse ? 'none' : 'numeric';

    function setStatus(msg, cls) { statusEl.textContent = msg || ''; statusEl.className = 'status' + (cls ? ' ' + cls : ''); }
    function locked() { return phase === 'verifying' || phase === 'limited' || phase === 'accepted' || phase === 'wrong'; }
    function setLocked(v) {
      input.readOnly = v;
      $$('button', keypad).forEach((b) => { b.disabled = v; });
      wrap.setAttribute('aria-busy', phase === 'verifying' ? 'true' : 'false');
    }
    function render() {
      cells.forEach((c, i) => {
        const filled = i < landed && i < digits.length;
        c.classList.toggle('filled', filled);
        c.classList.toggle('revealed', filled && revealed);
        c.textContent = filled && revealed ? digits[i] : '';
        c.classList.toggle('active', i === Math.min(digits.length, PIN_LEN - 1) && !locked());
      });
    }
    function center(el) { const r = el.getBoundingClientRect(); return [r.left + r.width / 2, r.top + r.height / 2]; }
    function settle(i) {
      const c = cells[i];
      if (!c) return;
      c.classList.remove('settle', 'rise'); void c.offsetWidth; c.classList.add('settle');
    }
    function maybeSubmit() {
      if (digits.length === PIN_LEN && landed >= PIN_LEN && flights.length === 0 && !submitted && phase === 'ready') submit();
    }
    function land(i) { landed = Math.max(landed, i + 1); render(); settle(i); maybeSubmit(); }

    function flyFrom(btn, i) {
      // Masked dot travels on a gentle curve from key to cell (200-320 ms).
      const [x0, y0] = center(btn);
      const [x1, y1] = center(cells[i]);
      const dot = document.createElement('div');
      dot.className = 'dot';
      particles.appendChild(dot);
      const dur = 260;
      const lift = Math.min(90, Math.hypot(x1 - x0, y1 - y0) * 0.35);
      const cx = (x0 + x1) / 2 + (x1 > x0 ? -1 : 1) * lift * 0.3;
      const cy = Math.min(y0, y1) - lift;
      const f = { dot, raf: 0, i, done: false };
      const t0 = performance.now();
      const step = (now) => {
        if (f.done) return;
        const p = Math.min(1, (now - t0) / dur);
        const e = 1 - Math.pow(1 - p, 3);
        const x = (1 - e) * (1 - e) * x0 + 2 * (1 - e) * e * cx + e * e * x1;
        const y = (1 - e) * (1 - e) * y0 + 2 * (1 - e) * e * cy + e * e * y1;
        dot.style.transform = `translate(${x}px, ${y}px) scale(${1 + 0.25 * Math.sin(Math.PI * p)})`;
        if (p < 1) { f.raf = requestAnimationFrame(step); } else { finish(f, true); }
      };
      flights.push(f);
      f.raf = requestAnimationFrame(step);
    }
    function finish(f, landIt) {
      if (f.done) return;
      f.done = true;
      cancelAnimationFrame(f.raf);
      f.dot.remove();
      flights = flights.filter((x) => x !== f);
      if (landIt && f.i < digits.length) land(f.i); else { render(); maybeSubmit(); }
    }
    function cancelFlights() { flights.slice().forEach((f) => finish(f, false)); }

    function setDigits(next, source, btn) {
      const prev = digits;
      digits = next;
      input.value = next;
      if (next.length < prev.length) {
        // Deleting: drop flights for removed positions and un-land cells.
        flights.filter((f) => f.i >= next.length).forEach((f) => finish(f, false));
        landed = Math.min(landed, next.length);
        render();
        return;
      }
      for (let i = prev.length; i < next.length; i++) {
        if (source === 'key' && btn && !reduceMotion()) {
          flyFrom(btn, i);
        } else {
          landed = Math.max(landed, i + 1);
          if (!reduceMotion()) { const c = cells[i]; c.classList.remove('settle', 'rise'); void c.offsetWidth; c.classList.add(source === 'paste' ? 'settle' : 'rise'); }
        }
      }
      render();
      maybeSubmit();
    }

    function onInput() {
      if (locked()) { input.value = digits; return; }
      const raw = input.value;
      const out = [];
      for (const ch of raw) { const d = normDigit(ch); if (d !== null) out.push(d); }
      if (out.length > PIN_LEN) {
        // No truncation: refuse input longer than six digits.
        input.value = digits;
        setStatus(t('login.tooLong'), 'warn');
        return;
      }
      setStatus('');
      const next = out.join('');
      const pasted = next.length - digits.length > 1;
      setDigits(next, pasted ? 'paste' : 'type');
    }

    function press(k, btn) {
      if (locked()) return;
      setStatus('');
      if (k === 'del') { setDigits(digits.slice(0, -1), 'key'); return; }
      if (digits.length >= PIN_LEN) return;
      setDigits(digits + k, 'key', btn);
    }

    async function submit() {
      if (submitted) return;
      submitted = true;
      phase = 'verifying';
      setLocked(true);
      wrap.classList.add('verifying');
      setStatus(t('login.verifying'));
      render();
      reqCtrl = new AbortController();
      const r = await api('/api/v1/auth/login', { method: 'POST', body: { pin: digits }, signal: reqCtrl.signal, timeout: 15000 });
      reqCtrl = null;
      wrap.classList.remove('verifying');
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

    function clearEntry() {
      cancelFlights();
      digits = ''; landed = 0; input.value = ''; submitted = false;
    }
    function reset(msg, cls) {
      clearEntry();
      phase = 'ready';
      setLocked(false);
      wrap.classList.remove('wrong', 'accepted');
      setStatus(msg, cls);
      render();
      input.focus({ preventScroll: true });
    }
    function wrong() {
      phase = 'wrong';
      wrap.classList.add('wrong');
      setStatus(t('login.wrong'), 'bad');
      const done = () => { wrap.classList.remove('wrong'); reset(t('login.wrong'), 'bad'); };
      if (reduceMotion()) { later(done, 450); return; }
      // Scatter all six masked glyphs up and outward on distinct arcs.
      cells.forEach((c, i) => {
        const [x, y] = center(c);
        const g = document.createElement('div');
        g.className = 'glyph';
        particles.appendChild(g);
        const ang = (-150 + i * 24 + (Math.random() * 10 - 5)) * Math.PI / 180;
        const dist = 70 + Math.random() * 60;
        const dx = Math.cos(ang) * dist, dy = Math.sin(ang) * dist - 30;
        const rot = (i % 2 ? 1 : -1) * (120 + Math.random() * 200);
        const dur = 650 + Math.round(Math.random() * 200);
        const anim = g.animate([
          { transform: `translate(${x}px, ${y}px) rotate(0deg)`, opacity: 1 },
          { transform: `translate(${x + dx * 0.6}px, ${y + dy}px) rotate(${rot * 0.6}deg)`, opacity: 0.8, offset: 0.55 },
          { transform: `translate(${x + dx}px, ${y + dy + 40}px) rotate(${rot}deg)`, opacity: 0 },
        ], { duration: dur, easing: 'cubic-bezier(.2,.7,.3,1)', fill: 'forwards' });
        anim.onfinish = () => g.remove();
        anim.oncancel = () => g.remove();
      });
      cells.forEach((c) => { c.classList.remove('filled', 'revealed'); c.textContent = ''; });
      later(done, 860);
    }
    function accepted(data) {
      phase = 'accepted';
      wrap.classList.add('accepted');
      $('#check').classList.add('on');
      setStatus(t('login.accepted'), 'ok');
      const go = () => { clearEntry(); $('#check').classList.remove('on'); wrap.classList.remove('accepted'); phase = 'ready'; setLocked(false); showApp(data && data.csrf); };
      later(go, reduceMotion() ? 150 : 650);
    }
    function fmtWait(s) {
      const m = Math.floor(s / 60), sec = s % 60;
      return m > 0 ? `${num(m)} ${t('units.m')} ${num(sec)} ${t('units.s')}` : `${num(sec)} ${t('units.s')}`;
    }
    function limitedFor(seconds) {
      clearEntry();
      phase = 'limited';
      setLocked(true);
      render();
      let left = Math.max(1, Math.ceil(seconds));
      const tick = () => {
        if (left <= 0) { clearInterval(limitTimer); limitTimer = null; reset(''); return; }
        setStatus(t('login.limited', { t: fmtWait(left) }), 'warn');
        left -= 1;
      };
      tick();
      limitTimer = setInterval(tick, 1000);
    }

    // Events
    input.addEventListener('input', onInput);
    input.addEventListener('focus', () => wrap.classList.add('focused'));
    input.addEventListener('blur', () => wrap.classList.remove('focused'));
    input.addEventListener('keydown', (e) => {
      if (e.repeat && e.key !== 'Backspace') { e.preventDefault(); return; } // key repeat cannot add digits
      if (e.key === 'Enter') e.preventDefault(); // auto-submit only
    });
    keypad.addEventListener('pointerdown', (e) => {
      const b = e.target.closest('button[data-k]');
      if (!b || b.disabled) return;
      e.preventDefault(); // keep focus where it is; no double activation
      press(b.dataset.k, b);
    });
    keypad.addEventListener('click', (e) => {
      // Keyboard activation (Enter/Space on a focused key) arrives as click
      // with detail 0; pointer presses were handled on pointerdown.
      const b = e.target.closest('button[data-k]');
      if (b && e.detail === 0) press(b.dataset.k, b);
    });
    reveal.addEventListener('click', () => {
      revealed = !revealed;
      reveal.setAttribute('aria-pressed', String(revealed));
      reveal.textContent = t(revealed ? 'login.hide' : 'login.show');
      render();
    });
    document.addEventListener('visibilitychange', () => {
      if (document.visibilityState !== 'hidden') return;
      // Clean up particles, timers and requests while hidden.
      cancelFlights();
      $$('.glyph', particles).forEach((g) => g.remove());
      if (reqCtrl) { reqCtrl.abort(); }
      if (phase === 'verifying' || phase === 'wrong') { timers.forEach(clearTimeout); timers.clear(); phase = 'ready'; reset(''); }
    });

    return {
      show() { reset(''); },
      refreshText() {
        reveal.textContent = t(revealed ? 'login.hide' : 'login.show');
        if (phase === 'ready') setStatus('');
      },
      teardown() { cancelFlights(); timers.forEach(clearTimeout); timers.clear(); if (limitTimer) clearInterval(limitTimer); if (reqCtrl) reqCtrl.abort(); },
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
    if (!login) login = createLogin();
    login.show();
    applyLang();
  }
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
      return new Intl.DateTimeFormat(lang === 'fa' ? 'fa-IR' : 'en-GB', {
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
    const r = await api('/api/v1/overview');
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
    const r = await api('/api/v1/settings');
    if (currentPage !== 'settings') return;
    if (await handle401(r)) return;
    const d = r.data || {};
    const c = (d.web && d.web.certificate) || null;
    const btn = (attr, val, label, pressed) => `<button type="button" data-${attr}="${val}" aria-pressed="${pressed}">${esc(label)}</button>`;
    page.innerHTML = `
      <h1>${esc(t('set.title'))}</h1>
      <div class="grid">
        <section class="panel"><h2>${esc(t('set.language'))}</h2>
          <div class="select-row">${btn('set-lang', 'en', 'English', lang === 'en')}${btn('set-lang', 'fa', 'فارسی', lang === 'fa')}</div>
          <h2 class="sub">${esc(t('set.theme'))}</h2>
          <div class="select-row">${['system', 'dark', 'light'].map((m) => btn('set-theme', m, t('set.' + m), themePref === m)).join('')}</div>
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
    $$('[data-set-lang]', page).forEach((b) => b.addEventListener('click', () => { lang = b.dataset.setLang; store.set('lang', lang); applyLang(); renderSettings(); }));
    $$('[data-set-theme]', page).forEach((b) => b.addEventListener('click', () => { themePref = b.dataset.setTheme; store.set('theme', themePref); applyTheme(); renderSettings(); }));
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
      await api('/api/v1/auth/logout', { method: 'POST', body: {}, csrf });
      csrf = null;
      showLogin();
    });
    $('[data-action="lang"]').addEventListener('click', () => { lang = lang === 'fa' ? 'en' : 'fa'; store.set('lang', lang); applyLang(); });
    $('[data-action="theme"]').addEventListener('click', () => {
      themePref = { system: 'dark', dark: 'light', light: 'system' }[themePref];
      store.set('theme', themePref);
      applyTheme();
    });
  }

  async function boot() {
    applyLang();
    wire();
    const r = await api('/api/v1/session');
    if (r.status === 200 && r.data && r.data.authenticated) { showApp(r.data.csrf); } else { showLogin(); }
    applyLang();
  }
  // Deferred scripts (monitor.js) register first; boot after all have run.
  if (document.readyState === 'complete') boot(); else document.addEventListener('DOMContentLoaded', boot);
})();
