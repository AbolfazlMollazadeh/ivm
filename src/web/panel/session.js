'use strict';
// Production session glue for the dashboard: sign-out, session expiry and
// PIN reset all end on the existing six-digit sign-in page.
(() => {
  // Exactly one navigation: sign-out and a concurrent 401 from a poller must
  // not start two navigations (the second aborts the first).
  let leaving = false;
  const toLogin = () => {
    if (leaving) return;
    leaving = true;
    try { sessionStorage.clear(); } catch { /* storage unavailable */ }
    location.replace('/login');
  };
  // live.js signals on window; the page scripts signal on document.
  window.addEventListener('ivm-session-expired', toLogin);
  document.addEventListener('ivm-session-expired', toLogin);
  document.addEventListener('click', async (e) => {
    const b = e.target.closest('[data-act="logout"]');
    if (!b) return;
    e.preventDefault(); e.stopImmediatePropagation();
    if (leaving || b.disabled) return;
    b.disabled = true;
    try {
      const s = await fetch('/api/v1/session', { credentials: 'same-origin', cache: 'no-store' }).then((r) => r.json());
      if (s && s.csrf) {
        await fetch('/api/v1/auth/logout', { method: 'POST', credentials: 'same-origin', headers: { 'Content-Type': 'application/json', 'X-CSRF-Token': s.csrf }, body: '{}' });
      }
    } catch { /* the session is cleared server-side on expiry anyway */ }
    toLogin();
  }, true);
})();
