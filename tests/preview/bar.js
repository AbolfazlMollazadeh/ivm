"use strict";
// The control of the preview. It is not part of the product.
(() => {
const P = window.IVMPreview, css = `
#pv{position:fixed;z-index:70;right:14px;bottom:14px;display:flex;flex-wrap:nowrap;align-items:center;gap:6px;max-width:calc(100vw - 28px);padding:6px 8px;border:1px dashed #8b93a3;border-radius:10px;background:#1c2027;color:#e9ecf2;font:12px/1.3 system-ui,sans-serif}
#pv b{white-space:nowrap;padding:0 4px;font-weight:600}#pv select,#pv button{width:auto;min-height:28px;padding:0 8px;border:1px solid #4a5160;border-radius:7px;background:#2a2f39;color:#e9ecf2;font:inherit;cursor:pointer}
#pv.min>:not(b,[data-pv=min]){display:none}#pvphone{position:fixed;inset:0;z-index:80;display:grid;place-items:center;background:#000b}#pvphone div{display:grid;gap:8px;justify-items:center}#pvphone iframe{width:390px;height:min(844px,calc(100vh - 70px));border:8px solid #2a2f39;border-radius:30px;background:#111}#pvphone button{padding:6px 14px;border-radius:8px;background:#2a2f39;color:#fff}
body{padding-bottom:64px}`;
const framed = window.top !== window && /[?&]phone\b/.test(location.search), direct = /^(file|https?):$/.test(location.protocol);
document.addEventListener('DOMContentLoaded', () => {
  const st = document.createElement('style'); st.textContent = css; document.head.append(st);
  const el = document.createElement('div'); el.id = 'pv'; el.setAttribute('role', 'region'); el.setAttribute('aria-label', 'Preview controls');
  el.innerHTML = '<b>Synthetic preview – not live measurements</b><select aria-label="Situation"><option value="mixed">Some problems, live</option><option value="healthy">Everything works</option><option value="outage">Large outage</option><option value="empty">New installation</option><option value="lost">Server not reachable</option></select><button type="button" data-pv="play" aria-pressed="true">Pause events</button>' + (direct && !framed ? '<button type="button" data-pv="phone">Phone size</button>' : '') + '<button type="button" data-pv="reset">Start over</button><button type="button" data-pv="min" aria-label="Fold the preview controls">–</button>';
  document.body.append(el); if (framed || innerWidth < 600) el.classList.add('min');
  el.querySelector('select').onchange = (e) => P.set(e.target.value);
  el.onclick = (e) => { const k = e.target.dataset.pv; if (k === 'min') { const m = el.classList.toggle('min'); e.target.textContent = m ? '+' : '–' }
    if (k === 'play') { const on = e.target.getAttribute('aria-pressed') !== 'true'; e.target.setAttribute('aria-pressed', on); e.target.textContent = on ? 'Pause events' : 'Resume events'; P.play(on) }
    if (k === 'reset') { el.querySelector('select').value = 'mixed'; P.reset() }
    if (k === 'phone') { const o = document.createElement('div'); o.id = 'pvphone'; o.innerHTML = '<div><iframe title="Phone size"></iframe><button type="button">Close</button></div>'; o.querySelector('iframe').src = location.href.split(/[?#]/)[0] + '?phone' + location.hash; o.querySelector('button').onclick = () => o.remove(); document.body.append(o) } };
  if (el.classList.contains('min')) el.querySelector('[data-pv=min]').textContent = '+';
});
// Links to a page also work where the file is shown inside another document.
window.addEventListener('click', (e) => { const a = e.target.closest?.('a[href^="#"]'); if (a && !e.defaultPrevented && !e.ctrlKey && !e.metaKey) { e.preventDefault(); if (location.hash !== a.getAttribute('href')) location.hash = a.getAttribute('href') } });
})();
