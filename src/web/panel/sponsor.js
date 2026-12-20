"use strict";
// Sponsor slot on the Overview. Exactly one banner at most:
//  - an operator's own enabled sponsorship (Settings > Advanced) wins;
//  - otherwise the built-in INMAPP banner, unless switched off.
// The INMAPP banner is local motion graphics (SVG + CSS, logo served from
// this origin): no tracker, no external script, no redirect. It links to
// https://t.me/inmapp in a new tab only when clicked. The 14-second cycle
// pauses when off screen, when the tab is hidden, with the pause button, and
// is static under reduced motion. Illustrations carry no measurements.
(()=>{
const by=id=>document.getElementById(id);
const esc=x=>String(x??'').replace(/[&<>"']/g,c=>({'&':'&amp;','<':'&lt;','>':'&gt;','"':'&quot;',"'":'&#39;'}[c]));
let cache=null,at=0,userPaused=false,io=null;
const URL_INMAPP='https://t.me/inmapp';
const SCENES=[
  ['INMAPP','Network Intelligence'],
  ['Explore BGP Routes','ASN & Prefix Intelligence'],
  ['Monitor Networks','Hosting & Internet Providers'],
  ['International Bandwidth','Peak-Hour Performance'],
  ['Discover INMAPP','Open Telegram Bot ↗ · @inmapp'],
];
// Illustrative art only: positions and shapes, no values.
const ART=`<svg class="inmart" viewBox="0 0 420 160" preserveAspectRatio="xMaxYMid meet" aria-hidden="true">
<defs><linearGradient id="inmSweep" x1="0" x2="1"><stop offset="0" class="g0"/><stop offset=".5" class="g1"/><stop offset="1" class="g0"/></linearGradient>
<linearGradient id="inmArea" x1="0" x2="0" y1="0" y2="1"><stop offset="0" class="a0"/><stop offset="1" class="a1"/></linearGradient></defs>
<g class="paths"><path d="M0 128C80 120 120 60 210 70S340 30 420 40" pathLength="100"/><path d="M0 150C100 140 160 110 240 112S360 80 420 92" pathLength="100"/><path class="sig" d="M0 128C80 120 120 60 210 70S340 30 420 40" pathLength="100"/><path class="sig b" d="M0 150C100 140 160 110 240 112S360 80 420 92" pathLength="100"/></g>
<g class="sc s1"><rect class="sweep" x="-160" y="0" width="160" height="160" fill="url(#inmSweep)"/><circle class="ring" cx="330" cy="80" r="44"/><circle class="ring r2" cx="330" cy="80" r="58"/><g transform="translate(316 64)" class="bars3"><rect x="0" y="18" width="7" height="14" rx="2"/><rect x="11" y="9" width="7" height="23" rx="2"/><rect x="22" y="0" width="7" height="32" rx="2"/></g></g>
<g class="sc s2"><path class="rt" d="M240 110L300 60L370 90L330 130Z M300 60L360 30M240 110L210 60" pathLength="100"/>
<g class="as"><circle cx="240" cy="110" r="9"/><circle cx="300" cy="60" r="11"/><circle cx="370" cy="90" r="9"/><circle cx="330" cy="130" r="7"/><circle cx="360" cy="30" r="6"/><circle cx="210" cy="60" r="6"/></g>
<text x="300" y="64" class="ast">AS</text><text x="240" y="114" class="ast sm">AS</text><text x="370" y="94" class="ast sm">AS</text></g>
<g class="sc s3"><circle class="wave" cx="320" cy="84" r="16"/><circle class="wave w2" cx="320" cy="84" r="16"/><circle class="core" cx="320" cy="84" r="7"/>
<g class="sat"><circle cx="250" cy="50" r="4"/><circle cx="392" cy="56" r="4"/><circle cx="270" cy="134" r="4"/><circle cx="386" cy="126" r="4"/><circle cx="232" cy="96" r="3"/></g>
<path class="spoke" d="M320 84L250 50M320 84L392 56M320 84L270 134M320 84L386 126M320 84L232 96" pathLength="100"/></g>
<g class="sc s4"><path class="bwa" d="M200 140L200 112C230 108 245 92 270 96S310 60 340 64S380 40 410 46L410 140Z" fill="url(#inmArea)"/><path class="bwl" d="M200 112C230 108 245 92 270 96S310 60 340 64S380 40 410 46" pathLength="100"/>
<g class="bwb"><rect x="214" y="120" width="10" height="20" rx="2"/><rect x="236" y="110" width="10" height="30" rx="2"/><rect x="258" y="116" width="10" height="24" rx="2"/><rect x="280" y="100" width="10" height="40" rx="2"/><rect x="302" y="92" width="10" height="48" rx="2"/><rect x="324" y="104" width="10" height="36" rx="2"/><rect x="346" y="86" width="10" height="54" rx="2"/><rect x="368" y="80" width="10" height="60" rx="2"/></g></g>
<g class="sc s5"><circle class="tg" cx="330" cy="80" r="34"/><path class="plane" d="M311 80l38-15-7 34-10-9-7 6-1-10z M317 81l25-11-13 15"/><circle class="ring" cx="330" cy="80" r="48"/></g>
</svg>`;
function inmapp(){
  return `<div class="inmwrap" id="inmWrap"><a class="inm" href="${URL_INMAPP}" target="_blank" rel="noopener noreferrer sponsored" aria-label="INMAPP, network intelligence. Open the @inmapp Telegram bot (opens in a new tab). Sponsored.">
${ART}<img class="inmlogo" src="inmapp.jpg" width="240" height="240" alt="" decoding="async">
<span class="inmtext" aria-hidden="true">${SCENES.map(([a,b],i)=>`<span class="sc t${i+1}"><b>${esc(a)}</b><small>${esc(b)}</small></span>`).join('')}</span>
<span class="inmcta" aria-hidden="true">@inmapp <i>↗</i></span><span class="inmtag">Sponsored</span></a>
<button class="inmpause" type="button" aria-pressed="false" aria-label="Pause sponsor animation"><svg viewBox="0 0 24 24" aria-hidden="true"><path d="M8 5v14m8-14v14"/></svg></button></div>`;
}
function custom(s){
  return `<div class="inmwrap custom"><a class="inm own" href="${esc(s.url)}" target="_blank" rel="noopener noreferrer nofollow sponsored">
${s.has_logo?'<img class="inmlogo" src="api/v1/sponsor/logo" alt="" width="64" height="64">':''}<span class="inmtext"><span class="sc static"><b>${esc(s.name)}</b><small>${esc(s.description||'')}</small></span></span><span class="inmcta" aria-hidden="true">↗</span><span class="inmtag">Sponsored</span></a></div>`;
}
function setPaused(){
  const w=by('inmWrap');if(!w)return;
  const off=w.dataset.offscreen==='1'||document.hidden||userPaused;
  w.classList.toggle('paused',off);
  const b=w.querySelector('.inmpause');if(b){b.setAttribute('aria-pressed',String(userPaused));b.setAttribute('aria-label',userPaused?'Play sponsor animation':'Pause sponsor animation');
    b.firstElementChild.innerHTML=userPaused?'<path d="M7 4v16l13-8z"/>':'<path d="M8 5v14m8-14v14"/>'}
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
  if(slot._last===html)return;slot._last=html;slot.innerHTML=html;
  const w=by('inmWrap');if(!w)return;
  w.querySelector('.inmpause').onclick=()=>{userPaused=!userPaused;setPaused()};
  io?.disconnect();
  io=new IntersectionObserver(es=>{for(const e of es){w.dataset.offscreen=e.isIntersecting?'0':'1';setPaused()}},{threshold:.05});
  io.observe(w);setPaused();
}
document.addEventListener('visibilitychange',setPaused);
document.addEventListener('ivm-render',e=>{if(e.detail==='home')mount()});
document.addEventListener('ivm-sponsor-changed',()=>{cache=null;mount()});
if(by('sponsorSlot'))mount();
})();
