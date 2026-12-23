"use strict";
// Shared by the sign-in page and the dashboard, and loaded before the first
// paint so neither page flashes the wrong theme.
//  - IVMTheme: one remembered preference (dark, light or system) for both
//    pages. A change is a circular reveal from the control that was used;
//    without View Transitions it is a short colour fade, and with reduced
//    motion it is instant.
//  - Visual viewport: --vvh is the height that is really visible and --kb the
//    part covered by an on-screen keyboard.
(()=>{
const root=document.documentElement,KEY='ivm.theme',OLD='ivm-visual-v1',PREFS=['dark','light','system'];
const light=matchMedia('(prefers-color-scheme: light)'),still=matchMedia('(prefers-reduced-motion: reduce)');
let pref='system';
function read(){
  try{
    // Before 1.0.4 the dashboard kept its own choice; it becomes the shared one.
    const old=JSON.parse(localStorage.getItem(OLD)||'null');
    if(old&&(old.mode==='dark'||old.mode==='light')){localStorage.setItem(KEY,old.mode);delete old.mode;localStorage.setItem(OLD,JSON.stringify(old))}
  }catch{}
  try{const v=localStorage.getItem(KEY);pref=PREFS.includes(v)?v:'system'}catch{}
}
const mode=()=>pref==='system'?(light.matches?'light':'dark'):pref;
function paint(){
  const m=mode();root.dataset.mode=m;root.dataset.theme=m;
  document.querySelectorAll('meta[name=theme-color]').forEach(e=>{e.content=m==='dark'?'#08090b':'#f5f5f3'});
}
function apply(){paint();document.dispatchEvent(new CustomEvent('ivm-theme',{detail:{pref,mode:mode()}}))}
let running=0;
function change(from){
  if(mode()===root.dataset.mode||still.matches||document.hidden){apply();return}
  const id=++running,done=()=>{if(id===running)root.classList.remove('themevt','themefade')};
  if(!document.startViewTransition){
    root.classList.add('themefade');void root.offsetWidth;apply();setTimeout(done,320);return}
  const r=from?.getBoundingClientRect?.(),w=innerWidth,h=innerHeight;
  const x=r&&r.width?r.left+r.width/2:w/2,y=r&&r.width?r.top+r.height/2:0;
  root.style.setProperty('--rx',x+'px');root.style.setProperty('--ry',y+'px');
  root.style.setProperty('--rr',Math.ceil(Math.hypot(Math.max(x,w-x),Math.max(y,h-y)))+'px');
  root.classList.remove('themefade');root.classList.add('themevt');
  try{const vt=document.startViewTransition(apply);vt.ready.catch(()=>{});vt.finished.finally(done)}catch{apply();done()}
}
read();paint();
light.addEventListener('change',()=>{if(pref==='system')change()});
addEventListener('storage',e=>{if(e.key===KEY){read();change()}});
window.IVMTheme={pref:()=>pref,mode,
  set(v,from){if(!PREFS.includes(v))return;pref=v;try{localStorage.setItem(KEY,v)}catch{}change(from)},
  toggle(from){this.set(mode()==='dark'?'light':'dark',from)}};

// A skipped page transition (tab hidden, slow page) is not an error.
for(const n of ['pageswap','pagereveal'])addEventListener(n,e=>{const vt=e.viewTransition;if(vt){for(const k of ['ready','finished','updateCallbackDone'])vt[k].catch(()=>{})}});

const vv=window.visualViewport;let queued=0;
function measure(){
  queued=0;const h=vv?vv.height*vv.scale:innerHeight,kb=vv?Math.max(0,Math.round(innerHeight-h-vv.offsetTop)):0;
  root.style.setProperty('--vvh',Math.round(h)+'px');
  root.style.setProperty('--kb',(kb>80?kb:0)+'px');
  root.classList.toggle('kb',innerHeight-h>120);
  root.classList.toggle('short',h<600);root.classList.toggle('tiny',h<420);
}
const plan=()=>{if(!queued)queued=requestAnimationFrame(measure)};
measure();vv?.addEventListener('resize',plan);vv?.addEventListener('scroll',plan);addEventListener('resize',plan);
})();
