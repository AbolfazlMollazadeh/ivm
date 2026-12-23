"use strict";
// The dashboard shell: navigation, one router and one refresh loop for every
// page, the live status in the header, dialogs and toasts. A page only says
// how to load its data and how to turn it into markup:
//   IVMApp.page(route, {title, every, load(path, first), html(path), after(path, first)})
// Values are stored results from the server; missing data stays missing.
(()=>{
const by=id=>document.getElementById(id),U=window.UI,esc=U.esc;
const NAV=[['home','Overview'],['server','Server'],['agents','Nodes'],['network','Network'],['panels','VPN Panels'],['subs','Subscriptions'],['alerts','Alerts'],['bot','Telegram'],['settings','Settings']];
const names=Object.fromEntries(NAV),pages={};
// The scripts of a page are loaded when it is opened for the first time.
const FILES={home:['overview'],server:['overview'],agents:['nodes','diagnose','network'],network:['network','diagnose','overview'],panels:['panels','overview'],subs:['subs','diagnose','overview'],alerts:['alerts','diagnose'],bot:['telegram'],settings:['settings','diagnose']},got=new Map();
const script=f=>got.get(f)||got.set(f,new Promise((ok,no)=>{const s=document.createElement('script');s.src=f+'.js';s.onload=ok;s.onerror=()=>{got.delete(f);s.remove();no(Error('not loaded'))};document.head.append(s)})).get(f);
const here=r=>pages[r]&&FILES[r].every(f=>got.get(f)===true);
const scripts=r=>here(r)?null:Promise.all(FILES[r].map(f=>got.get(f)===true?0:script(f).then(()=>got.set(f,true))));
let route='',path=[],seq=0,timer=0,shown='',failed=false,loaded=false;

// ---- header status ---------------------------------------------------------------
// One small request says whether the monitoring behind the page is alive.
let tone='',live=null,liveAt=0,liveErr=false,feedT=0,feeding=null;
let slow=0;
const status=()=>{if(slow&&live&&!liveErr)return ['Updating','muted','Reading the newest values'];if(liveErr||!live)return live||liveErr?['Offline','bad','The dashboard cannot reach IVM. Values on the page are from earlier']:['Connecting','muted',''];
  const age=Date.now()-live.at,old=age>Math.max(60000,live.interval*4000);
  return [old?'Stale':'Live',old?'warn':'mint','The newest measurement is from '+U.ago(live.at)+'.',U.ago(live.at)]};
function feed(){return feeding||=(async()=>{
  const late=setTimeout(()=>{slow=1;paintStatus()},700);
  try{live=await U.get('api/v1/overview');liveAt=Date.now();liveErr=false}
  // Nothing measured yet is not an outage.
  catch(e){liveErr=e.status!==503}
  finally{feeding=null;slow=0;clearTimeout(late)}
  paintStatus();clearTimeout(feedT);feedT=setTimeout(()=>{if(!document.hidden)feed()},route==='home'||route==='server'?Math.max(10000,Math.min(30000,(live?.interval||10)*1000)):30000)})()}
function paintStatus(){
  const m=by('mode');if(m){const [t,c,sub,at]=status();if(c!==tone){tone=c;if(route==='home'&&loaded)paint()}m.className='chip '+c;m.title=sub;m.innerHTML='<i class="pulse"></i>'+t+(at?'<small>'+at+'</small>':'')}
  const n=by('navAlerts');if(n){const a=live?.alerts||0;n.hidden=!a;if(n.textContent!==String(a)){n.textContent=a;if(route==='alerts')run()}}
}

// ---- router ------------------------------------------------------------------------
const parse=()=>{const p=location.hash.slice(1).split('?')[0].split('/').map(x=>{try{return decodeURIComponent(x)}catch{return x}});return names[p[0]]?p:['home']};
function frame(){
  document.title='IVM • '+names[route];
  by('side').innerHTML=U.brand+'<nav aria-label="Main">'+NAV.map(([k,t])=>'<a class="nav'+(k===route?' active':'')+'" href="#'+k+'"'+(k===route?' aria-current="page"':'')+'>'+U.ic(k)+t+(k==='alerts'?'<span class="right navnum" id="navAlerts" hidden></span>':'')+'</a>').join('')+'</nav><button type="button" class="nav bottom" data-act="logout">'+U.ic('exit')+'Sign out</button>';
  by('bar').innerHTML='<h1>'+names[route]+'</h1><div class="flex"><span id="mode" role="status"></span>'+U.sq('data-act="theme"','theme','Switch theme')+'<span class="mobile">'+U.sq('data-act="menu" aria-expanded="false" aria-controls="side"','menu','Navigation')+'</span></div>';
  paintStatus();
}
function go(animate=true){
  const was=route,deep=path.length,p=parse(),same=p.join('/')===path.join('/');if(same&&loaded)return;
  U.cancel();route=p[0];path=p.slice(0);loaded=false;failed=false;shown='';
  if(was!==route)frame();document.body.classList.remove('menu');
  const v=by('view');v.dataset.page=route;v.innerHTML='<div id="page" class="stack" aria-live="polite"></div>';
  begin(was!==route);
  // Animating the lasting #view instead can leave everything in it unclickable
  // in Chromium after a dialog was closed.
  if(animate)window.IVMFx?.enter(by('page'),was===route?(path.length>=deep?1:-1):0);
  window.IVMPop?.close?.();
}
// Starts the page as soon as its scripts are there.
function begin(fresh){
  const r=route,go=()=>{pages[route]?.enter?.(path.slice(1),fresh);paint(true);run(true)},wait=scripts(r);if(!wait)return go();
  by('page').innerHTML='<div class="card skel" aria-busy="true"></div>';
  wait.then(()=>{if(route===r)go()},()=>{if(route===r){by('page').innerHTML=lost('This page','A part of the dashboard could not be loaded.').replace('</section>',U.btn('data-act="reopen"','Try again','refresh')+'</section>')}})}
async function run(first){
  clearTimeout(timer);const my=++seq,g=pages[route];if(!here(route))return;
  if(!document.hidden||first){
    let e=false;try{await g.load?.(path.slice(1),first)}catch{e=true}
    if(my!==seq)return;failed=e;loaded=true;paint(first)}
  if(g.every)timer=setTimeout(run,g.every);
}
function paint(first){
  const el=by('page'),g=pages[route];if(!el||!here(route)||(U.inspecting()&&!first))return;
  const h=(failed&&g.ready?.(path.slice(1))?'<p class="small warnline" role="status">The last update failed. Showing earlier values.</p>':'')+(g.html(path.slice(1),{first,failed,loaded})||'<div class="card skel" aria-busy="true"></div>');
  if(h!==shown){shown=h;const open=new Set([...el.querySelectorAll('details[data-k][open]')].map(d=>d.dataset.k));
    if(el.firstElementChild&&window.IVMFx?.patch)IVMFx.patch(el,h);else el.innerHTML=h;
    for(const d of el.querySelectorAll('details[data-k]'))if(open.has(d.dataset.k))d.open=true;
  }
  g.after?.(path.slice(1),first);
  if(loaded)window.IVMNav?.restore?.();
}
const lost=(what,t='The dashboard could not reach IVM. This page retries by itself.')=>U.box(U.empty('warn',what+' could not be loaded',t));

// ---- dialogs and toasts --------------------------------------------------------------
const sheet=by('sheet');let onclose=null,toastT=0;
function show(t,body,close){
  if(sheet.open)onclose?.();onclose=close||null;
  sheet.innerHTML='<div class="between"><h2 id="sheetTitle">'+t+'</h2>'+U.sq('data-act="close"','close','Close')+'</div><div id="sheetBody">'+body+'</div>';
  if(!sheet.open)sheet.showModal();
}
sheet.onclose=()=>{const f=onclose;onclose=null;sheet.innerHTML='';f?.()};
sheet.onclick=e=>{if(e.target===sheet){const b=sheet.getBoundingClientRect();if(e.clientY<b.top||e.clientY>b.bottom||e.clientX<b.left||e.clientX>b.right)sheet.close()}};
function toast(m){const t=by('toast');t.textContent=m;t.classList.add('visible');clearTimeout(toastT);toastT=setTimeout(()=>t.classList.remove('visible'),2700)}
// A question before something that cannot be undone.
function ask(t,text,label,fn){
  show(t,text+'<div id="askErr" role="alert"></div><div class="flex actions">'+U.btn('data-act="close"','Cancel')+U.btn('data-act="askyes"',label,'','danger')+'</div>');
  sheet.querySelector('[data-act=askyes]').onclick=async e=>{e.target.disabled=true;let m;try{m=await fn()}catch{m='IVM could not be reached. Nothing was changed.'}
    if(m){by('askErr').innerHTML=U.note(esc(m));e.target.disabled=false}else if(sheet.open)sheet.close()}}
async function copy(b){const v=b.dataset.copy,t=b.querySelector('.lbl');try{await navigator.clipboard.writeText(v);toast('Copied')}catch{const c=b.parentElement.querySelector('code');if(c)getSelection().selectAllChildren(c);toast('This browser blocked copying. Copy the selected text.')}if(t)t.textContent='Copied'}

// ---- events ------------------------------------------------------------------------------
document.addEventListener('keydown',e=>{if(e.key==='Escape')document.body.classList.remove('menu')});
document.addEventListener('click',e=>{
  const c=e.target.closest('[data-copy]');if(c){copy(c);return}
  const a=e.target.closest('a[href^="#"]');if(a){if(sheet.open)sheet.close();window.IVMNav?.save?.();if(a.getAttribute('href')===location.hash)document.body.classList.remove('menu');else setTimeout(()=>scrollTo(0,0))}
  const g=e.target.closest('[data-range]');if(g){U.setRange(g.dataset.range);paint(true);return void run(true)}
  const b=e.target.closest('[data-act]');if(!b)return;const k=b.dataset.act;
  if(k==='menu'){const on=document.body.classList.toggle('menu');b.setAttribute('aria-expanded',String(on))}
  if(k==='close')sheet.close();
  if(k==='theme')IVMTheme.toggle(b);
  if(k==='reopen')begin(true);
});
window.addEventListener('hashchange',()=>go());
let hiddenAt=0,resumeT=0;
// After a long pause the session is checked before earlier data is shown.
function resume(cached){
  if(cached&&!hiddenAt)hiddenAt=1;
  clearTimeout(resumeT);resumeT=setTimeout(async()=>{
    if(document.hidden)return;const long=hiddenAt&&Date.now()-hiddenAt>5*60e3,r=document.documentElement;hiddenAt=0;
    if(long){r.classList.add('resuming');try{const s=await fetch('api/v1/session',{credentials:'same-origin',cache:'no-store'});if([401,403].includes(s.status)){location.replace('login');return}}catch{}r.classList.remove('resuming')}
    feed();run();document.dispatchEvent(new CustomEvent('ivm-resume'))},40)}
document.addEventListener('visibilitychange',()=>{if(document.hidden){hiddenAt=Date.now();clearTimeout(timer);clearTimeout(feedT)}else resume()});
window.addEventListener('pageshow',e=>{if(e.persisted)resume(true)});
window.addEventListener('online',()=>resume());
try{if(sessionStorage.getItem('ivm-glide')){sessionStorage.removeItem('ivm-glide');if(!matchMedia('(prefers-reduced-motion: reduce)').matches){const r=document.documentElement;r.classList.add('glide');setTimeout(()=>r.classList.remove('glide'),400)}}}catch{}

window.IVMApp={page:(r,g)=>{pages[r]=g},show,ask,toast,lost,run,paint,feed,live:()=>live,
  // The Overview and the Server page use the snapshot of the header.
  snapshot:async()=>{if(!live||Date.now()-liveAt>4000)await feed();if(liveErr)throw Error('offline');return live},
  // Whether the newest snapshot can be trusted as the state right now.
  current:()=>!!live&&!liveErr&&Date.now()-live.at<=Math.max(60000,live.interval*4000),
  route:()=>route,path:()=>path.slice(1)};
document.addEventListener('DOMContentLoaded',()=>{go(false);if(!feeding)feed();setInterval(()=>{if(!document.hidden)paintStatus()},5000)});
})();
