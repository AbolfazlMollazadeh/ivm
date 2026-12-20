"use strict";
// IVM motion system, shared by every page.
//  - One animation scheduler (IVMFx.tick) instead of a loop per card; it stops
//    while the tab is hidden and when nothing is registered.
//  - Count-up for changing numbers, never replayed on an unchanged value.
//  - IVMFx.link(): the signature "connection" animation. Two endpoints and a
//    golden signal. It only shows success or failure when the caller reports
//    the backend's answer; stages shown are the real steps reported back.
//  - IVMFx.confirm(): compact confirmation with a drawn check (or a distinct
//    failure mark) for saves, tests, pairing and similar actions.
//  - IVMFx.enter(): directional page entrance with a short stagger; Back
//    plays it in reverse direction. IVMFx.swap() uses a same-document View
//    Transition where the browser has it (a card grows into its detail page).
// Reduced motion (system or Settings) turns all of it into instant changes.
(()=>{
const media=matchMedia('(prefers-reduced-motion: reduce)');
const reduced=()=>media.matches||document.documentElement.classList.contains('noMotion');
const esc=x=>String(x??'').replace(/[&<>"']/g,c=>({'&':'&amp;','<':'&lt;','>':'&gt;','"':'&quot;',"'":'&#39;'}[c]));
const ease=t=>1-Math.pow(1-t,3);

// ---- shared scheduler -------------------------------------------------------
const jobs=new Set();let raf=0;
function frame(now){raf=0;if(document.hidden)return;for(const j of [...jobs]){try{if(j(now)===false)jobs.delete(j)}catch{jobs.delete(j)}}if(jobs.size)raf=requestAnimationFrame(frame)}
function tick(fn){jobs.add(fn);if(!raf&&!document.hidden)raf=requestAnimationFrame(frame);return ()=>jobs.delete(fn)}
document.addEventListener('visibilitychange',()=>{if(!document.hidden&&jobs.size&&!raf)raf=requestAnimationFrame(frame)});

// ---- numbers ---------------------------------------------------------------
// el.textContent animates from the last shown value to `to`; fmt formats.
function count(el,to,fmt=v=>String(Math.round(v)),ms=520){
  if(!el)return;
  const from=el._fxv;el._fxv=to;
  if(!Number.isFinite(to)){el.textContent=fmt(to);return}
  if(!Number.isFinite(from)||from===to||reduced()||!el.isConnected){el.textContent=fmt(to);return}
  const t0=performance.now(),id=(el._fxid=(el._fxid||0)+1);
  tick(now=>{if(el._fxid!==id)return false;const k=Math.min(1,(now-t0)/ms);el.textContent=fmt(from+(to-from)*ease(k));return k<1});
}

// ---- connection animation ---------------------------------------------------
const GLYPH={
  ivm:'<path d="M-9 6-6.5-1h4L-5 6z M-3 6 1-5h4L1 6z M3 6 8.5-9h3L7 6z" class="fxbars"/>',
  panel:'<path d="M-8-6h16v12h-16z M-8-2h16 M-3-2v8" class="fxln"/>',
  telegram:'<path d="M-9-1 9-8 6 8-1 3-5 5-6 1z M-6 1 5-5-1 3" class="fxln"/>',
  subs:'<path d="M-2 2a4 4 0 0 0 6 .3l2.5-2.5a4 4 0 0 0-5.7-5.7L-.5-4.6 M2-2a4 4 0 0 0-6-.3l-2.5 2.5a4 4 0 0 0 5.7 5.7l1.3-1.3" class="fxln"/>',
  monitor:'<path d="M-9 0h4l2.5-6 4 12 2.5-6h5" class="fxln"/>',
};
const W=280,H=86,AX=44,BX=236,Y=40;
const PATH=`M${AX} ${Y} C ${AX+70} ${Y-30}, ${BX-70} ${Y-30}, ${BX} ${Y}`;
function link(host,o={}){
  const id='fx'+Math.random().toString(36).slice(2,8);
  host.innerHTML=`<div class="fxlink" data-state="run" role="status" aria-live="polite">
<svg class="fxsvg" viewBox="0 0 ${W} ${H}" aria-hidden="true"><defs><linearGradient id="${id}g" x1="0" x2="1"><stop offset="0" class="fxs1"/><stop offset=".5" class="fxs0"/><stop offset="1" class="fxs1"/></linearGradient><radialGradient id="${id}r"><stop offset="0" class="fxs2"/><stop offset=".35" class="fxs0"/><stop offset="1" class="fxs3"/></radialGradient></defs>
<path class="fxtrack" d="${PATH}"/><path class="fxwire" d="${PATH}" stroke="url(#${id}g)" pathLength="100"/>
<g class="fxend fxa" transform="translate(${AX} ${Y})"><circle r="19" class="fxdisc"/>${GLYPH.ivm}</g>
<g class="fxend fxb" transform="translate(${BX} ${Y})"><circle r="25" class="fxhalo"/><circle r="19" class="fxdisc"/><g class="fxglyph">${GLYPH[o.kind]||GLYPH.panel}</g><path class="fxcheck" d="M-7 0l5 5 9-10" pathLength="100"/><path class="fxcross" d="M-6-6 6 6M6-6-6 6" pathLength="100"/></g>
<circle class="fxpulse" r="9" fill="url(#${id}r)" cx="-50" cy="-50"/><circle class="fxpulse back" r="7" fill="url(#${id}r)" cx="-50" cy="-50"/>
<text class="fxlab" x="${AX}" y="${H-4}" text-anchor="middle">${esc(o.from||'IVM')}</text><text class="fxlab" x="${BX}" y="${H-4}" text-anchor="middle">${esc(o.to||'')}</text></svg>
<div class="fxmsg"><b class="fxtitle"></b><ol class="fxsteps"></ol><div class="fxlines"></div></div></div>`;
  const box=host.firstElementChild,svg=box.querySelector('svg'),path=svg.querySelector('.fxtrack'),
    [p1,p2]=svg.querySelectorAll('.fxpulse'),steps=box.querySelector('.fxsteps'),title=box.querySelector('.fxtitle'),lines=box.querySelector('.fxlines');
  const len=path.getTotalLength();let mode='run',t0=performance.now(),stop=null,ret=false;
  const at=(el,u)=>{const p=path.getPointAtLength(len*Math.max(0,Math.min(1,u)));el.setAttribute('cx',p.x);el.setAttribute('cy',p.y)};
  const hide=el=>{el.setAttribute('cx',-50);el.setAttribute('cy',-50)};
  function loop(now){
    if(!box.isConnected)return false;
    const t=(now-t0)/1000;
    if(mode==='run'){at(p1,(t%1.25)/1.1);hide(p2);return true}
    if(mode==='ok'){const k=Math.min(1,t/.5);at(p1,k);if(ret&&t>.5){const r=Math.min(1,(t-.5)/.5);at(p2,1-r);if(r>=1){hide(p1);hide(p2);return false}return true}if(k>=1&&!ret){hide(p1);return false}return true}
    if(mode==='fail'){const k=Math.min(1,t/.45);at(p1,k*.55);if(k>=1){hide(p1);return false}return true}
    return false;
  }
  const go=()=>{t0=performance.now();stop?.();if(reduced()){hide(p1);hide(p2);return}stop=tick(loop)};
  go();
  const api={el:box,
    title(t){title.textContent=t;return api},
    // A step: `done` true = confirmed by the backend; false = failed; null = in progress.
    step(text,done=null){
      let li=[...steps.children].find(x=>x.dataset.t===text);
      if(!li){li=document.createElement('li');li.dataset.t=text;li.textContent=text;steps.append(li)}
      li.className=done===true?'ok':done===false?'bad':'cur';return api},
    ok({title:t,lines:l=[],back=false}={}){mode='ok';ret=back;box.dataset.state='ok';if(t)title.textContent=t;
      steps.querySelectorAll('li.cur').forEach(li=>li.className='ok');
      lines.innerHTML=l.map((x,i)=>`<span class="fxline" data-i="${i}">${x}</span>`).join('');go();return api},
    fail({title:t,lines:l=[]}={}){mode='fail';box.dataset.state='fail';if(t)title.textContent=t;
      steps.querySelectorAll('li.cur').forEach(li=>li.className='bad');
      lines.innerHTML=l.map(x=>`<span class="fxline">${x}</span>`).join('');go();return api},
    run(t){mode='run';box.dataset.state='run';if(t)title.textContent=t;lines.innerHTML='';go();return api},
  };
  if(o.title)api.title(o.title);
  return api;
}

// ---- confirmations -----------------------------------------------------------
let cTimer=0;
function confirm(text,kind='ok',sub=''){
  let el=document.getElementById('fxconfirm');
  if(!el){el=document.createElement('div');el.id='fxconfirm';el.setAttribute('role','status');document.body.append(el)}
  el.className='fxconfirm '+kind;
  el.innerHTML=`<svg viewBox="0 0 24 24" aria-hidden="true"><circle cx="12" cy="12" r="10" pathLength="100"/>${kind==='ok'?'<path d="M7 12.5l3.2 3.2L17 9" pathLength="100"/>':'<path d="M8.5 8.5l7 7M15.5 8.5l-7 7" pathLength="100"/>'}</svg><span><b>${esc(text)}</b>${sub?`<small>${esc(sub)}</small>`:''}</span>`;
  requestAnimationFrame(()=>el.classList.add('in'));
  clearTimeout(cTimer);cTimer=setTimeout(()=>el.classList.remove('in'),kind==='ok'?2600:4200);
}

// ---- page transitions --------------------------------------------------------
// dir: 1 forward/deeper, -1 back/shallower, 0 neutral.
function enter(root,dir=0){
  if(!root||reduced())return;
  const dx=dir*18;
  root.animate([{opacity:0,transform:`translate(${dx}px,${dir?0:6}px) scale(${dir?1:.995})`},{opacity:1,transform:'none'}],{duration:260,easing:'cubic-bezier(.2,.75,.25,1)'});
  const kids=[...root.querySelectorAll(':scope > *, :scope > div > .card, .cgrid > *')].filter(x=>x.offsetParent).slice(0,10);
  kids.forEach((k,i)=>{if(i)k.animate([{opacity:0,transform:`translateY(10px)`},{opacity:1,transform:'none'}],{duration:280,delay:30+i*28,easing:'cubic-bezier(.2,.75,.25,1)',fill:'backwards'})});
}
// Run `update` (which re-renders) inside a View Transition when available.
// `shared` is an element in the old view to morph into the element of the
// new view that carries the same name.
function swap(update,{shared=null,dir=0}={}){
  document.documentElement.dataset.navdir=dir>0?'fwd':dir<0?'back':'';
  if(reduced()||!document.startViewTransition){update();return}
  if(shared)shared.classList.add('vtshared');
  try{const vt=document.startViewTransition(()=>{if(shared)shared.classList.remove('vtshared');update()});vt.finished.finally(()=>{document.documentElement.dataset.navdir='';document.querySelectorAll('.vtshared').forEach(e=>e.classList.remove('vtshared'))})}catch{update()}
}
// Navigation depth of a hash: "#subs" 1, "#subs/config/x" 3.
const depth=h=>(String(h||'').replace(/^#/,'').split('?')[0].split('/').filter(Boolean).length)||1;
let lastHash=location.hash;
function dirTo(h){const a=depth(lastHash),b=depth(h);lastHash=h;return b>a?1:b<a?-1:0}

// ---- incremental DOM updates ---------------------------------------------
// Replace only the children whose markup changed. Elements with data-keep and
// the same id survive (charts keep their inspection state); children of a
// [data-keyed] list are matched by data-v, so one card changing re-renders
// one card, not hundreds. Focus inside an unchanged node is untouched.
function patch(el,html){
  const t=document.createElement('template');t.innerHTML=html;
  sync(el,t.content);
}
function sync(a,b){
  const na=[...a.children],nb=[...b.children];
  const keyed=a.hasAttribute?.('data-keyed');
  if(keyed){
    const old=new Map(na.map(n=>[n.dataset.v,n]));let prev=null;
    for(const n of nb){let o=old.get(n.dataset.v);
      if(o){old.delete(n.dataset.v);if(o.outerHTML!==n.outerHTML){if(o.className!==n.className||o.tagName!==n.tagName||o.children.length!==n.children.length){o.replaceWith(n);o=n}else{sync(o,n);for(const at of n.attributes)if(o.getAttribute(at.name)!==at.value)o.setAttribute(at.name,at.value)}}}
      else o=n;
      const want=prev?prev.nextElementSibling:a.firstElementChild;if(want!==o)a.insertBefore(o,want);prev=o}
    for(const o of old.values())o.remove();return;
  }
  if(na.length!==nb.length||a.childNodes.length!==a.children.length||b.childNodes.length!==b.children.length){
    if(a.innerHTML!==b.innerHTML){const keep=na.filter(n=>n.hasAttribute('data-keep')&&n.id);a.replaceChildren(...b.childNodes);for(const k of keep){const nn=a.querySelector('#'+CSS.escape(k.id));if(nn)nn.replaceWith(k)}}
    return}
  na.forEach((o,i)=>{const n=nb[i];
    if(o.hasAttribute('data-keep')&&o.id&&o.id===n.id)return;
    if(o.outerHTML===n.outerHTML)return;
    if(o.tagName===n.tagName&&(o.hasAttribute('data-keyed')||o.children.length&&o.className===n.className&&o.id===n.id)){
      for(const at of [...o.attributes])if(!n.hasAttribute(at.name)&&at.name!=='open')o.removeAttribute(at.name);
      for(const at of n.attributes)if(o.getAttribute(at.name)!==at.value)o.setAttribute(at.name,at.value);
      sync(o,n)}
    else o.replaceWith(n)});
}

window.IVMFx={reduced,tick,count,link,confirm,enter,swap,depth,dirTo,patch};
})();
