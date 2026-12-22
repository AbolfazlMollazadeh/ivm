"use strict";
// Small anchored lists used everywhere instead of native drop-downs:
//  - IVMPop.open(anchor, items, onPick, {role, label}): an action menu
//    (role "menu") or a choice list (role "listbox").
//  - IVMPop.select(select): shows a native <select> as a matching button.
//    The select stays the source of truth, so form code only reads its value.
// Keyboard: arrows, Home/End, type-ahead, Enter/Space, Escape, Tab.
(()=>{
const U=window.UI,esc=U.esc;
let box=null,anchor=null,done=null,typed='',typedAt=0;
const items=()=>box?[...box.querySelectorAll('[data-i]:not([disabled])')]:[];
function close(focus){
  if(!box)return;const b=box,a=anchor;box=anchor=done=null;
  a?.setAttribute('aria-expanded','false');
  if(focus&&a?.isConnected)a.focus({preventScroll:true});
  if(window.IVMFx?.reduced?.()||!b.animate){b.remove();return}
  b.inert=true;b.animate([{opacity:1},{opacity:0,transform:'scale(.98)'}],{duration:110,easing:'ease-in'}).finished.finally(()=>b.remove());
}
function place(){
  if(!box||!anchor?.isConnected){close();return}
  const r=anchor.getBoundingClientRect(),v=window.visualViewport,vh=v?v.height+v.offsetTop:innerHeight,vw=document.documentElement.clientWidth;
  const list=box.getAttribute('role')==='listbox';
  box.style.minWidth=(list?r.width:176)+'px';box.style.maxHeight='';
  const h=box.scrollHeight+2,below=vh-r.bottom-14,above=r.top-14,up=h>below&&above>below;
  box.style.maxHeight=Math.max(120,Math.min(360,up?above:below))+'px';
  const w=box.offsetWidth,hh=box.offsetHeight;
  box.style.left=Math.max(8,Math.min(vw-w-8,list?r.left:r.right-w))+'px';
  box.style.top=(up?r.top-hh-6:r.bottom+6)+'px';
  box.style.transformOrigin=(up?'bottom ':'top ')+(list?'left':'right');
}
// items: {v,t,sub,icon,on,danger,off} or null for a separator.
function open(a,list,pick,{role='menu',label=''}={}){
  const again=anchor===a;close();if(again)return;
  anchor=a;done=pick;box=document.createElement('div');box.className='pop';
  box.setAttribute('role',role);if(label)box.setAttribute('aria-label',label);
  const opt=role==='listbox';
  box.innerHTML=list.map((x,i)=>x?'<button type="button" tabindex="-1" data-i="'+i+'" role="'+(opt?'option':'menuitem')+'"'+(opt?' aria-selected="'+!!x.on+'"':'')+(x.off?' disabled':'')+(x.danger?' class="bad"':'')+'>'+(x.icon?U.ic(x.icon):'')+'<span class="grow"><b>'+esc(x.t)+'</b>'+(x.sub?'<small>'+esc(x.sub)+'</small>':'')+'</span>'+(opt&&x.on?U.ic('check'):'')+'</button>':'<hr>').join('');
  box._list=list;(a.closest('dialog')||document.body).append(box);
  a.setAttribute('aria-expanded','true');place();
  if(!window.IVMFx?.reduced?.())box.animate?.([{opacity:0,transform:'scale(.97)'},{opacity:1,transform:'none'}],{duration:160,easing:'cubic-bezier(.2,.75,.25,1)'});
  (box.querySelector('[aria-selected=true]')||items()[0])?.focus({preventScroll:true});
  box.querySelector('[aria-selected=true]')?.scrollIntoView({block:'nearest'});
}
function choose(b){const x=box._list[+b.dataset.i],f=done;close(true);f?.(x.v)}
document.addEventListener('click',e=>{if(!box)return;const b=e.target.closest('.pop [data-i]');
  if(b){e.preventDefault();e.stopPropagation();choose(b);return}
  if(!box.contains(e.target)&&!anchor?.contains(e.target))close()},true);
document.addEventListener('keydown',e=>{
  if(!box)return;const l=items(),i=l.indexOf(document.activeElement),k=e.key;
  const go=n=>{e.preventDefault();l[(n+l.length)%l.length]?.focus()};
  if(k==='Escape'){e.preventDefault();e.stopPropagation();close(true)}
  else if(k==='ArrowDown')go(i+1);else if(k==='ArrowUp')go(i<0?-1:i-1);else if(k==='Home')go(0);else if(k==='End')go(-1);
  else if(k==='Tab')close(true);
  else if(k.length===1&&k!==' '&&!e.ctrlKey&&!e.metaKey){const now=Date.now();typed=(now-typedAt<700?typed:'')+k.toLowerCase();typedAt=now;l.find(b=>b.textContent.trim().toLowerCase().startsWith(typed))?.focus()}
},true);
// A dialog must not close when Escape only closes the list on top of it.
document.addEventListener('cancel',e=>{if(box){e.preventDefault();close(true)}},true);
window.addEventListener('resize',()=>box&&place());
window.addEventListener('hashchange',()=>close());
document.addEventListener('scroll',e=>{if(box&&!box.contains(e.target))place()},true);

function select(sel,label){
  const b=document.createElement('button');b.type='button';b.className='pick';
  b.setAttribute('aria-haspopup','listbox');b.setAttribute('aria-expanded','false');
  sel.classList.add('choiceSource');sel.tabIndex=-1;sel.setAttribute('aria-hidden','true');sel.after(b);
  const sync=()=>{const o=sel.selectedOptions[0];b.innerHTML='<span class="grow clip">'+esc(o?.textContent||'')+'</span>'+(o?.dataset.sub?'<small>'+esc(o.dataset.sub)+'</small>':'')+U.ic('next');b.setAttribute('aria-label',label+': '+(o?.textContent||''));b.disabled=sel.disabled};
  b.onclick=()=>open(b,[...sel.options].map(o=>({v:o.value,t:o.textContent,sub:o.dataset.sub,on:o.selected,off:o.disabled})),v=>{if(sel.value===v)return;sel.value=v;sel.dispatchEvent(new Event('change',{bubbles:true}))},{role:'listbox',label});
  b.onkeydown=e=>{if(e.key==='ArrowDown'||e.key==='ArrowUp'){e.preventDefault();b.click()}};
  sel.addEventListener('change',sync);sync();return sync;
}
window.IVMPop={open,close,select,isOpen:()=>!!box};
})();
