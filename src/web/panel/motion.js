"use strict";
// Small motion helpers shared by every page:
//  - Example typer: an empty, unfocused field with data-examples="a|b|c"
//    shows its examples typed and erased in the placeholder, one field at a
//    time. Display only: the value is never touched, nothing is submitted or
//    probed. Password fields never animate; reduced motion shows the first
//    example statically.
//  - IVMNav: remembers the scroll position of each history entry and puts it
//    back on Back/Forward once the page has content.
(()=>{
const reduced=()=>window.matchMedia('(prefers-reduced-motion: reduce)').matches||document.documentElement.classList.contains('noMotion');
let cur=null,ex=[],k=0,pos=0,phase='type',timer=0;
const examples=el=>String(el.dataset.examples||'').split('|').filter(Boolean);
function eligible(el){
  if(!el.isConnected||el.type==='password'||el.dataset.secret!=null||el.disabled)return false;
  if(el.value||document.activeElement===el)return false;
  const r=el.getBoundingClientRect();return r.width>0&&r.bottom>0&&r.top<innerHeight;
}
function settle(el){if(!el)return;const e=examples(el);el.placeholder=document.activeElement===el||el.value?'':(e[0]||'')}
function pick(){
  const all=[...document.querySelectorAll('input[data-examples]')];
  for(const el of all)if(el!==cur)settle(el);
  return all.find(eligible)||null;
}
function step(){
  clearTimeout(timer);
  if(document.hidden){timer=setTimeout(step,1000);return}
  if(!cur||!eligible(cur)||examples(cur).join('|')!==ex.join('|')){
    const was=cur;cur=pick();if(was&&was!==cur)settle(was);
    if(!cur){timer=setTimeout(step,1200);return}
    ex=examples(cur);k=0;pos=0;phase='type';
  }
  if(reduced()){cur.placeholder=ex[0]||'';timer=setTimeout(step,1500);return}
  const word=ex[k%ex.length]||'';let wait=60;
  if(phase==='type'){pos++;if(pos>=word.length){pos=word.length;phase='hold';wait=1700}else wait=48+Math.random()*40}
  else if(phase==='hold'){phase='erase';wait=30}
  else if(phase==='erase'){pos-=2;if(pos<=0){pos=0;phase='type';k++;wait=520}else wait=22}
  cur.placeholder=word.slice(0,pos);
  timer=setTimeout(step,wait);
}
function stop(el){if(el===cur){el.placeholder='';cur=null}setTimeout(step,50)}
document.addEventListener('focusin',e=>{if(e.target.matches?.('input[data-examples]'))stop(e.target)});
document.addEventListener('input',e=>{if(e.target.matches?.('input[data-examples]'))stop(e.target)});
document.addEventListener('paste',e=>{if(e.target.matches?.('input[data-examples]'))stop(e.target)});
document.addEventListener('focusout',e=>{if(e.target.matches?.('input[data-examples]')){settle(e.target);setTimeout(step,300)}});
document.addEventListener('ivm-examples',()=>{cur=null;setTimeout(step,60)});
document.addEventListener('ivm-render',()=>{cur=null;setTimeout(step,200)});
document.addEventListener('visibilitychange',()=>{if(!document.hidden)step()});
window.addEventListener('scroll',()=>{if(cur&&!eligible(cur)){settle(cur);cur=null;setTimeout(step,200)}},{passive:true});
setTimeout(step,400);

let wantY=null;
window.IVMNav={
  save(){try{history.replaceState({...(history.state||{}),y:scrollY},'',location.href)}catch{}},
  restore(){if(wantY==null)return;const y=wantY;
    if(document.documentElement.scrollHeight-innerHeight>=y-4){wantY=null;scrollTo(0,y)}},
};
window.addEventListener('popstate',e=>{wantY=e.state?.y??0;requestAnimationFrame(()=>IVMNav.restore())});
if('scrollRestoration' in history)history.scrollRestoration='manual';
})();
