'use strict';
// Production session glue for the dashboard: sign-out, session expiry and
// PIN reset all end on the existing six-digit sign-in page.
(() => {
  const toLogin = () => { try { sessionStorage.clear(); } catch { /* storage unavailable */ } location.replace('/login'); };
  window.addEventListener('ivm-session-expired', toLogin);
  document.addEventListener('click', async (e) => {
    const b = e.target.closest('[data-act="logout"]');
    if (!b) return;
    e.preventDefault(); e.stopImmediatePropagation();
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
