"use strict";
// The Demo button of the live demo. It is not part of the product.
(() => {
const P = window.IVMPreview, login = window.IVMPreviewPage === 'login', el = document.createElement('div');
el.id = 'pv'; el.setAttribute('role', 'region'); el.setAttribute('aria-label', 'Demo');
el.innerHTML = '<div id="pvbox" hidden><p>' + (login ? 'This is a demo. Any 8 digits sign you in.' : 'Sample data, nothing is measured. What you enter never leaves this page.') + '</p>'
  + (login ? '' : '<label>Situation<select><option value="mixed">Some problems</option><option value="healthy">Everything works</option><option value="outage">Large outage</option><option value="empty">New installation</option><option value="lost">Server not reachable</option></select></label><div><button type="button" data-pv="play" aria-pressed="false">Pause events</button><button type="button" data-pv="reset">Start over</button></div>')
  + '</div><button type="button" data-pv="open" aria-expanded="false" aria-controls="pvbox">Demo</button>';
document.body.append(el);
const box = el.querySelector('#pvbox'), sel = el.querySelector('select'), opener = el.querySelector('[data-pv=open]');
const show = (on) => { box.hidden = !on; opener.setAttribute('aria-expanded', on) };
if (sel) sel.onchange = () => P.set(sel.value);
el.onclick = (e) => { const b = e.target.closest('[data-pv]'), k = b?.dataset.pv; if (k === 'open') show(box.hidden);
  if (k === 'play') { const paused = b.getAttribute('aria-pressed') !== 'true'; b.setAttribute('aria-pressed', paused); b.textContent = paused ? 'Resume events' : 'Pause events'; P.play(!paused) }
  if (k === 'reset') { sel.value = 'mixed'; P.reset() } };
document.addEventListener('pointerdown', (e) => { if (!el.contains(e.target)) show(false) });
document.addEventListener('keydown', (e) => { if (e.key === 'Escape' && !box.hidden) { show(false); opener.focus() } });
})();
