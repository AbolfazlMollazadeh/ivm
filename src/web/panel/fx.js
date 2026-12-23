"use strict";
// Page transitions, incremental DOM updates and the scroll position of each
// history entry. Motion is short, runs once and respects reduced motion.
(()=>{
const reduced=()=>matchMedia('(prefers-reduced-motion: reduce)').matches;
// dir: 1 deeper, -1 back, 0 neutral.
function enter(root,dir=0){
  if(!root?.animate||reduced())return;
  root.animate([{opacity:0,transform:`translate(${dir*14}px,${dir?0:5}px)`},{opacity:1,transform:'none'}],{duration:200,easing:'cubic-bezier(.2,.75,.25,1)'});
}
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
  // Moving options into a list can change what it shows; the markup decides.
  if(a.tagName==='SELECT'&&a.innerHTML!==b.innerHTML){const v=a.value;a.replaceChildren(...b.childNodes);const w=a.querySelector('option[selected]')||[...a.options].find(o=>o.value===v)||a.options[0];if(w)w.selected=true;return}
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

window.IVMFx={reduced,enter,patch};

let wantY=null;
window.IVMNav={
  save(){try{history.replaceState({...(history.state||{}),y:scrollY},'',location.href)}catch{}},
  restore(){if(wantY==null)return;const y=wantY;
    if(document.documentElement.scrollHeight-innerHeight>=y-4){wantY=null;scrollTo(0,y)}},
};
addEventListener('popstate',e=>{wantY=e.state?.y??0;requestAnimationFrame(()=>IVMNav.restore())});
if('scrollRestoration' in history)history.scrollRestoration='manual';
})();
