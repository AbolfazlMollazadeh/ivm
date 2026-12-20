"use strict";
// Sponsor slot on the Overview (the only page with a promotion). Exactly one
// banner at most:
//  - an operator's own enabled sponsorship (Settings > Sponsorship) wins;
//  - otherwise the built-in INMAPP banner, unless switched off.
// The approved IVM-UI banner: local logo served from this origin, CSS/SVG
// motion only, no tracker, no external script, no redirect. The whole banner
// links to https://t.me/inmapp except its pause button. Topic lines rotate
// every 3.5 s only while the banner is visible, the tab is shown, motion is
// allowed and the visitor has not paused it.
(()=>{
const by=id=>document.getElementById(id),U=window.UI,esc=U.esc;
let cache=null,at=0,userPaused=false,io=null,slide=0,timer=0,visible=true;
const URL_INMAPP='https://t.me/inmapp';
const SLIDES=['Explore BGP routes<br>and ASN insights','Monitor networks<br>and hosting providers','Check international bandwidth<br>during peak hours','Network intelligence<br>inside Telegram'];
const signals=()=>'<svg viewBox="0 0 400 150" preserveAspectRatio="none" aria-hidden="true">'+[0,1,2,3,4,5].map(x=>'<path d="M110 '+(60+x*20)+' Q210 '+(156-x*23)+' 248 '+(92-x*9)+' T400 '+(x*33)+'" class="signal" stroke="#fdb53f" stroke-opacity=".46" stroke-dasharray="2 7 28 7 2 58" fill="none" stroke-width=".8"/>').join('')+'</svg>';
const pauseBtn=()=>U.sq('data-adpause aria-pressed="'+userPaused+'"',userPaused?'play':'pause',userPaused?'Play promotion animation':'Pause promotion animation');
function inmapp(){
  return '<div class="ad" id="inmWrap">'+signals()+'<a target="_blank" rel="noopener noreferrer sponsored" href="'+URL_INMAPP+'" aria-label="INMAPP: BGP routes, ASN intelligence and network monitoring in Telegram. Opens @inmapp in a new tab. Sponsored."><img src="inmapp.jpg" width="320" height="320" alt="" decoding="async"><div class="flex"><b class="adTitle">INMAPP</b><span class="tag">Sponsored</span></div><div class="adline" aria-hidden="true">'+SLIDES[slide]+'</div><span class="mini">@inmapp ↗</span></a>'+pauseBtn()+'</div>';
}
function custom(s){
  return '<div class="ad own" id="inmWrap">'+signals()+'<a target="_blank" rel="noopener noreferrer nofollow sponsored" href="'+esc(s.url)+'">'+(s.has_logo?'<img src="api/v1/sponsor/logo" width="106" height="106" alt="">':'')+'<div class="flex"><b class="adTitle">'+esc(s.name)+'</b><span class="tag">Sponsored</span></div><div class="adline">'+esc(s.description||'')+'</div><span class="mini">Open ↗</span></a>'+pauseBtn()+'</div>';
}
const still=()=>window.matchMedia('(prefers-reduced-motion: reduce)').matches||document.documentElement.classList.contains('noMotion');
function setPaused(){
  const w=by('inmWrap');if(!w)return;
  w.classList.toggle('paused',!visible||document.hidden||userPaused);
  const b=w.querySelector('[data-adpause]');if(b&&b.getAttribute('aria-pressed')!==String(userPaused))b.outerHTML=pauseBtn();
}
function rotate(){
  clearInterval(timer);
  timer=setInterval(()=>{const w=by('inmWrap');if(!w){clearInterval(timer);return}
    if(w.classList.contains('own')||userPaused||!visible||document.hidden||still())return;
    slide=(slide+1)%SLIDES.length;const l=w.querySelector('.adline');if(l)l.innerHTML='<div class="pop">'+SLIDES[slide]+'</div>'},3500);
}
async function mount(){
  const slot=by('sponsorSlot');if(!slot)return;
  if(!cache||Date.now()-at>60000){
    try{const r=await fetch('api/v1/sponsor',{credentials:'same-origin',cache:'no-store',headers:{Accept:'application/json'}});cache=r.ok?await r.json():null;at=Date.now()}catch{cache=null}
  }
  if(!by('sponsorSlot'))return;
  const s=cache;
  const html=!s?'':s.enabled&&s.name&&s.url?custom(s):s.inmapp?inmapp():'';
  slot.hidden=!html;
  if(slot._last===html&&slot.firstChild)return;slot._last=html;slot.innerHTML=html;
  const w=by('inmWrap');if(!w)return;
  io?.disconnect();
  io=new IntersectionObserver(es=>{for(const e of es){visible=e.isIntersecting;setPaused()}},{threshold:.05});
  io.observe(w);setPaused();rotate();
}
document.addEventListener('click',e=>{const b=e.target.closest('[data-adpause]');if(!b)return;e.preventDefault();e.stopPropagation();userPaused=!userPaused;setPaused()},true);
document.addEventListener('visibilitychange',setPaused);
document.addEventListener('ivm-render',e=>{if(e.detail==='home')mount();else{clearInterval(timer);io?.disconnect()}});
document.addEventListener('ivm-sponsor-changed',()=>{cache=null;mount()});
if(by('sponsorSlot'))mount();
})();
