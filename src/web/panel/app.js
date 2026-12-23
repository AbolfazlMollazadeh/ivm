"use strict";
// Dashboard shell and the Overview, Server and Settings pages, rendered with
// the approved IVM-UI design system (ui.js). All values are real: the live
// snapshot (/api/v1/overview via live.js) and stored history
// (/api/v1/traffic). Nothing is simulated; missing data stays missing.
(()=>{
const by=id=>document.getElementById(id),U=window.UI;
const media=window.matchMedia('(prefers-reduced-motion: reduce)');
let prefs={motion:true};
try{Object.assign(prefs,JSON.parse(localStorage.getItem('ivm-visual-v1'))||{})}catch{}
let prevRoute='home',route='home',range=300,trange='5m',paused=false,locked=false,open='';
let connected=false,last='',d={},painted={},animFrom=null,animEnd=0,users=[],lastOk=0,resuming=false,failed=false,freshT=0;
const motion=()=>prefs.motion&&!media.matches&&!paused;
const esc=U.esc;
const NAV=[['home','Overview'],['server','Server'],['agents','Nodes'],['network','Network'],['panels','VPN Panels'],['subs','Subscriptions'],['alerts','Alerts'],['bot','Telegram Bot'],['settings','Settings']];
const ROUTES=NAV.map(x=>x[0]),names=Object.fromEntries(NAV);
const num=(n,k=0)=>Number.isFinite(n)?n.toLocaleString('en-US',{minimumFractionDigits:k,maximumFractionDigits:k}):'—';
const p2=v=>String(v).padStart(2,'0');
// Uptime as in the approved design: "7d 03h", "5h 12m", "42m".
function uptime(v){if(!Number.isFinite(v))return '—';const dd=Math.floor(v/86400),h=Math.floor(v/3600)%24,m=Math.floor(v/60)%60;return dd?dd+'d '+p2(h)+'h':h?h+'h '+p2(m)+'m':m+'m'}
const state=()=>locked?'unauth':paused?'paused':resuming?'reconnecting':!connected?(d.at&&Date.now()-d.at<120000?'reconnecting':failed?'offline':'waiting'):!d.at?'waiting':Date.now()-d.at>Math.max(10000,d.interval*3000||0)?'stale':'live';
const fresh=()=>state()==='live';
const CHIP={live:['Live','mint'],paused:['Paused','muted'],reconnecting:['Reconnecting','warn'],offline:['Offline','bad'],stale:['Stale','warn'],waiting:['Waiting','muted'],unauth:['Sign in','bad']};
const health={ok:['Healthy','mint'],warning:['Degraded','warn'],down:['Down','bad'],unknown:['Unknown','muted'],stale:['Stale','muted']};
const decimals=v=>Number.isFinite(v)&&v>0&&v<.995?2:1;

function mountFrame(){
 prefs.motion=true;document.documentElement.classList.remove('noMotion');
 document.title='IVM • '+names[route];
 by('side').innerHTML=U.brand+'<nav aria-label="Main">'+NAV.map(([k,t],i)=>(i===0?'<div class="tag group">Monitor</div>':i===5?'<div class="tag group">Manage</div>':'')+'<a class="nav '+(k===route?'active':'')+'" href="#'+k+'" data-act="'+k+'"'+(k===route?' aria-current="page"':'')+'>'+U.ic(k)+t+(k==='alerts'?'<span class="right navnum" id="navAlerts" hidden></span>':'')+'</a>').join('')+'<span class="navind" aria-hidden="true"></span></nav><div class="bottom"><button type="button" class="nav" data-act="logout">'+U.ic('exit')+'Sign out</button><small class="sidever">IVM · Self-hosted monitoring</small></div>';
 by('bar').innerHTML='<div class="top"><div class="mobile">'+U.brand+'</div><h1>'+names[route]+'</h1><div class="flex"><span class="small clock" id="clock"></span><span id="mode" role="status"></span>'+U.sq('data-act="theme"','theme','Switch theme')+'<div class="mobile">'+U.sq('data-act="menu" aria-expanded="false" aria-controls="side"','menu','Navigation')+'</div></div></div>';
 last='';
}
// Sliding navigation indicator between the previous and the new page.
let indAt=null;
function navIndicator(animate){
 const nav=document.querySelector('#side nav'),a=nav?.querySelector('.nav.active'),ind=nav?.querySelector('.navind');if(!a||!ind)return;
 const to={y:a.offsetTop,h:a.offsetHeight};ind.style.transform='translateY('+to.y+'px)';ind.style.height=to.h+'px';
 if(animate&&indAt&&motion())ind.animate([{transform:'translateY('+indAt.y+'px)'},{transform:'translateY('+to.y+'px)'}],{duration:260,easing:'cubic-bezier(.3,.7,.2,1)'});
 indAt=to;
}
// Overview source (v1 design): the mother server, all panels or one panel.
// Stored in this browser; panel values come from the Overview's panel reads.
const scopeGet=()=>{try{return localStorage.getItem('ivm-ov-scope')||'host'}catch{return 'host'}};
function strip(){const sc=scopeGet(),host=sc==='host';
 const cell=(hl,hv,pl,pv)=>'<div><small><span data-sh'+(host?'':' hidden')+'>'+hl+'</span><span data-sp'+(host?' hidden':'')+'>'+pl+'</span></small><span data-sh'+(host?'':' hidden')+'>'+hv+'</span><span data-sp'+(host?' hidden':'')+'>'+pv+'</span></div>';
 return '<section class="card strip" id="ovStrip"><div><button type="button" class="scope" data-act="scope" aria-label="Change overview source" aria-haspopup="dialog">'+U.ic(host?'server':'panels')+'<span class="clip" id="scopeName">'+(host?'Mother server':'Panels')+'</span>'+U.ic('next')+'</button><span id="serverState"'+(host?'':' hidden')+'></span><span id="scopeState"'+(host?' hidden':'')+'></span></div>'
  +cell('Online users','<span class="between"><b class="stat" id="v-online">—</b><span class="sparkslot" id="usersSpark"></span></span>','Online users','<b class="stat" id="p-online">—</b>')
  +cell('Uptime','<span class="stat" id="uptime">—</span>','Nodes up','<span class="stat" id="p-nodes">—</span>')
  +cell('CPU / RAM','<span class="stat"><span id="v-cpu">—</span> / <span id="v-ram">—</span><em>%</em></span>','Active users','<span class="stat" id="p-active">—</span>')+'</section>'}
function scopeSheet(){const list=window.IVMOv?.panels()||[],sc=scopeGet();
 const opt=(v,ic,t,sub)=>'<button type="button" class="row" data-act="scopepick" data-v="'+esc(v)+'" aria-pressed="'+(sc===v)+'">'+U.ic(ic)+'<span class="grow"><b>'+t+'</b><small>'+sub+'</small></span>'+(sc===v?U.chip('Shown','mint'):'')+'</button>';
 show('Overview source','<div class="rows">'+opt('all','panels','All panels',list.length?list.length+' connected':'No panel connected')+list.map(x=>opt(String(x.id),'panels',esc(x.name),esc(x.kind))).join('')+opt('host','server','Mother server','Uptime, CPU and memory of this server')+'</div><p class="note">Saved in this browser only.</p>')}
const LIVE=[['1m',60],['5m',300],['1h',3600]],HIST=['6H','12H','24H','7D','30D'];
function traffic(all){const opts=[...LIVE.map(x=>x[0]),...(all?HIST:['24H','7D','30D'])];
 return '<section class="card pad trafficcard">'+U.title('Network traffic',U.tabs(opts,trange,v=>'data-act="trange" data-v="'+v+'"'))+U.duo('—','—','Mbps',['v-rx','v-tx'])+'<div id="traffic" class="trafficplot"></div><p class="small" id="trafficNote" hidden></p><p class="newdata" id="trafficNew" aria-live="polite"></p></section>'}
// Honest freshness line under the chart: when the newest sample was taken,
// and how many samples in the shown range are missing (drawn as gaps).
function trafficLine(times,vals){
 const el=by('trafficNew');if(!el)return;const real=vals.filter(v=>v!=null).length;
 if(real<2){el.textContent=real?'First reading saved. Waiting for the next sample to calculate throughput.':'';return}
 let last=null;for(let i=vals.length-1;i>=0;i--)if(vals[i]!=null){last=times[i];break}
 const miss=vals.length-real,age=last?Math.max(0,Math.round((Date.now()-last)/1000)):null;
 el.textContent=(age==null?'':age<10?'Updated just now':'Updated '+(age<120?age+' s':Math.round(age/60)+' min')+' ago')+(miss?' · Gaps · '+miss+' sample'+(miss>1?'s':'')+' missing':'');
}
function render(animate=false){
 mountFrame();let out='';
 if(route==='home')out=U.stack('<div id="attn" aria-live="polite"></div>'+strip()+'<div class="cols homeCols">'+traffic(false)+'<section class="card pad service">'+U.title('Service health')+'<div class="rows" id="ovServices"></div></section></div><div class="cols homeCols"><section class="card pad nodecard">'+U.title('Node activity',U.go('All nodes','panels'))+'<div class="rows" id="ovNodes"></div></section><div class="stack"><div id="ovRecovery"></div></div></div>');
 if(route==='server')out=U.stack('<div class="between">'+U.title('Mother server','<span id="serverState"></span>')+'</div><div class="cards" id="serverRes"></div><div class="cols">'+traffic(true)+U.box(U.title('System')+'<div id="resources"></div><div id="resMore"></div>')+'</div>');
 if(route==='network')out='<div id="netMonitors" aria-live="polite"></div>';
 if(route==='agents')out='<div id="agentsView" aria-live="polite"></div>';
 if(route==='bot')out=U.stack('<div id="tgSetup"></div><div id="tgProxy"></div>');
 if(route==='panels')out='<div id="panelsView"></div>';
 if(route==='subs')out='<div id="subsView"></div>';
 if(route==='alerts')out=U.stack('<div id="incList" aria-live="polite"></div><div class="two"><section class="card pad" id="deliv"></section><section class="card pad" id="maint"></section></div>');
 if(route==='settings')out=settingsPage();
 const v=by('view');v.dataset.page=route;
 v.innerHTML='<div class="screen'+(animate?'':' still1')+'">'+(route!=='home'?'<h1 class="mobile">'+names[route]+'</h1>':'')+out+'</div>';
 if(animate)window.IVMFx?.enter(v,Math.sign(ROUTES.indexOf(route)-ROUTES.indexOf(prevRoute)));prevRoute=route;
 navIndicator(animate);painted={};update();drawTraffic(true);
 if(route==='home'||route==='server'){if(HIST.includes(trange))loadHist()}
 U.hydrate(v);
 // Cards arrive with a short entrance once per page, not on later updates.
 v.classList.add('fresh');clearTimeout(freshT);freshT=setTimeout(()=>v.classList.remove('fresh'),1500);
 document.dispatchEvent(new CustomEvent('ivm-render',{detail:route}));
}
function settingsPage(){
 let auto='';try{auto=Intl.DateTimeFormat().resolvedOptions().timeZone}catch{}
 const tz=(()=>{try{return localStorage.getItem('ivm-tz')||''}catch{return ''}})()||auto||'UTC';
 const disc=(id,t,v)=>'<details class="setrow"><summary class="row"><b class="grow">'+t+'</b><small>'+v+'</small>'+U.ic('next')+'</summary><div class="setbody" id="'+id+'"></div></details>';
 return '<div class="two">'+U.stack(
   U.box(U.title('Appearance')+themeChoice()+U.setting('data-act="zone"','Time zone',esc(tz)))
  +U.box(U.title('Monitoring')+disc('thresholds','Alert thresholds','CPU, memory, disk, latency')+disc('provision','Default monitors','For new nodes')+U.setting('data-act="subs-dest"','Test destination','<span id="destVal">Subscriptions</span>')+U.setting('data-act="maint"','Maintenance windows','Pause alerts'))
 )+U.stack(
   U.box(U.title('Access')+U.setting('data-act="code"','Access code','Change')+U.setting('data-act="logout"','Sign out','This browser')+U.setting('data-act="backup"','Backup','Create now'))
  +U.box(U.title('System')+disc('sysinfo','About this server','Version, certificate, retention')+disc('geoip','Location data','GeoIP table, host names')+disc('sponsor','Sponsorship','Your own sponsor card')+U.setting('data-act="details"','Connection details','Dashboard data'))
 )+'</div>';
}
function put(id,v){const el=by(id);if(el&&el.textContent!==String(v))el.textContent=String(v)}
function html(id,v){const a=by(id);if(a&&a._last!==v){a._last=v;a.innerHTML=v}}
function update(){
 const s=state(),[ct,cc]=CHIP[s];
 const mode=by('mode');
 if(mode){const age=d.at&&s!=='live'&&s!=='paused'?' · '+Math.max(0,Math.round((Date.now()-d.at)/1000))+' s':'';
  mode.className='chip '+cc;mode.title=d.at?'Last update '+U.time(d.at,false,true):'No update yet';
  mode.setAttribute('aria-label',ct+(d.at?', last update '+U.time(d.at,false,true):''));
  const h='<i class="pulse"></i>'+ct+age;if(mode._h!==h){mode._h=h;mode.innerHTML=h}}
 put('clock',U.time()+' · '+U.zone());
 const na=by('navAlerts');if(na){na.hidden=!(d.alerts>0);put('navAlerts',num(d.alerts))}
 if(alertsSeen!==d.alerts){alertsSeen=d.alerts;document.dispatchEvent(new CustomEvent('ivm-alerts'))}
 const [ht,hc]=fresh()?health[d.server_status]||health.unknown:[CHIP[s][0],'muted'];html('serverState',U.chip(ht,hc));
 put('uptime',uptime(d.uptime));
 if(by('resources'))html('resources',U.stats([['Host',esc(d.host||'—')],['Uptime',uptime(d.uptime)],['Sampled every',d.interval?num(d.interval)+' s':'—'],['Latency (ICMP)',Number.isFinite(d.ping?.at(-1))?num(d.ping.at(-1))+' ms':'—'],['Packet loss',Number.isFinite(d.loss?.at(-1))?num(d.loss.at(-1),1)+' %':'—'],['Capacity',fresh()?U.chip((health[d.capacity]||health.unknown)[0],(health[d.capacity]||health.unknown)[1]):'—']]));
 if(by('usersSpark'))html('usersSpark',users.filter(Number.isFinite).length>1?U.spark(users):'');
 if(open==='details'&&by('sheetBody'))html('sheetBody',details());
 numbers(1);
 if(s!==last){last=s}
}
const keyVal=k=>k==='online'?d.online:k==='rx'||k==='tx'?d.history?.at(-1)?.[k]:d[k]?.at(-1);
// Animated numbers: values ease from the painted value to the new one.
function numbers(k){for(const key of ['online','rx','tx','cpu','ram']){
 const target=keyVal(key),v=painted[key];const val=Number.isFinite(v)&&Number.isFinite(target)?v+(target-v)*k:target;
 put('v-'+key,num(val,key==='online'?0:key==='cpu'||key==='ram'?0:decimals(target)));if(k===1)painted[key]=target}}
// Live traffic: real samples, gaps kept (null), never smoothed into values.
function drawTraffic(first){
 const el=by('traffic');if(!el||HIST.includes(trange))return;if(U.inspecting()&&!first)return;
 const h=d.history||[];
 if(!h.length){el.innerHTML='';trafficLine([],[]);const n=by('trafficNote');if(n){n.hidden=false;n.textContent=connected?'Waiting for the first traffic samples':'Traffic data unavailable'}return}
 const n=by('trafficNote');if(n)n.hidden=true;
 el.innerHTML=U.plot('main',[h.map(p=>p.rx),h.map(p=>p.tx)],h.map(p=>p.at),'Mbps',{draw:first&&motion(),label:'Download and upload, last '+trange});
 U.hydrate(el);trafficLine(h.map(p=>p.at),h.map(p=>p.rx));
}
// Stored history (6H-30D): /api/v1/traffic; alerts in the window are marked.
let histSeq=0,histData=null;
async function loadHist(){
 const el=by('traffic');if(!el||!HIST.includes(trange))return;const my=++histSeq,r=trange.toLowerCase();
 if(!histData||histData.r!==r)el.innerHTML='<div class="skel tlskel"></div>';
 try{
  const [a,b]=await Promise.all([fetch('api/v1/traffic?range='+r,{credentials:'same-origin',cache:'no-store'}),fetch('api/v1/incidents',{credentials:'same-origin',cache:'no-store'}).catch(()=>null)]);
  if(!a.ok)throw Error();const j=await a.json(),inc=b?.ok?await b.json().catch(()=>null):null;
  if(my!==histSeq||!by('traffic'))return;
  const reveal=histData?.r!==r;histData={r,j};const pts=j.points||[];
  const marks=(inc?.incidents||[]).map(x=>x.incident).filter(i=>(i.resolved_ms??j.to_ms)>=j.from_ms).map(i=>({from:i.opened_ms,to:i.resolved_ms,label:i.rule}));
  if(!pts.some(p=>p.rx!=null||p.tx!=null)){el.innerHTML='<p class="small empty">No traffic history in this range yet.</p>';trafficLine([],[]);return}
  const D=U.dense(j,['rx','tx']);
  el.innerHTML=U.plot('main',D.sets,D.times,'Mbps',{draw:reveal&&motion(),marks,label:'Download and upload, '+trange});trafficLine(D.times,D.sets[0]);
  const last=[...pts].reverse().find(p=>p.rx!=null);put('v-rx',last?num(last.rx,decimals(last.rx)):'—');put('v-tx',last?num(last.tx,decimals(last.tx)):'—');
  U.hydrate(el);
 }catch{if(my===histSeq&&by('traffic'))by('traffic').innerHTML='<p class="small empty">Traffic history is unavailable right now. Live values are not affected.</p>'}
}
let alertsSeen;
setInterval(()=>{if(HIST.includes(trange)&&!document.hidden&&by('traffic')&&!U.inspecting())loadHist()},60000);
function details(){return U.stats([['Host',esc(d.host||'—')],['Last update',d.at?U.time(d.at,true,true):'—'],['Sample interval',d.interval?num(d.interval)+' s':'—'],['Dashboard',CHIP[state()][0]],['Times shown in',esc(U.zone())]])+'<p class="small">The dashboard refreshes every few seconds; each source is measured at its own interval.</p>'}
function show(t,body){
 open=t==='Connection details'?'details':'';
 by('sheet').innerHTML='<div class="between"><h2 id="sheetTitle">'+t+'</h2>'+U.sq('data-act="close"','close','Close')+'</div><div id="sheetBody" class="sheetbody">'+body+'</div>';
 if(!by('sheet').open)by('sheet').showModal();
}
by('sheet').onclose=()=>{open=''};
by('sheet').onclick=e=>{if(e.target===by('sheet')){const b=e.target.getBoundingClientRect();if(e.clientY<b.top||e.clientY>b.bottom||e.clientX<b.left||e.clientX>b.right)e.target.close()}};
// Appearance: dark, light or the system's choice (shell.js remembers it).
const themeChoice=()=>'<div class="between setting themeset" id="themePref"><b>Theme</b>'+U.tabs(['System','Light','Dark'],{system:'System',light:'Light',dark:'Dark'}[IVMTheme.pref()],x=>'data-act="themepref" data-v="'+x.toLowerCase()+'"')+'</div>';
document.addEventListener('ivm-theme',()=>{const el=by('themePref');if(el)el.outerHTML=themeChoice();
 if(motion())by('bar').querySelector('[data-act=theme] svg')?.animate?.([{transform:'rotate(-45deg) scale(.8)'},{transform:'none'}],{duration:280,easing:'ease-out'})});
let toastId;
function toast(m){put('toast',m);by('toast').classList.add('visible');clearTimeout(toastId);toastId=setTimeout(()=>by('toast').classList.remove('visible'),2700)}
const ZONES=['UTC',...(Intl.supportedValuesOf?.('timeZone')||[]).filter(z=>z!=='UTC')];
function zoneSheet(){
 let auto='';try{auto=Intl.DateTimeFormat().resolvedOptions().timeZone}catch{}
 const cur=(()=>{try{return localStorage.getItem('ivm-tz')||''}catch{return ''}})();
 const zs=[...new Set([...(cur?[cur]:[]),...ZONES])];
 show('Time zone','<form id="zoneForm" class="ivm-form"><label>Charts and event times<select name="tz" id="tzsel"><option value="">Browser ('+esc(auto||'local')+')</option>'+zs.map(z=>'<option value="'+esc(z)+'" '+(z===cur?'selected':'')+'>'+esc(z)+'</option>').join('')+'</select></label><button class="btn primary" type="submit">Apply</button></form>');
}
function codeSheet(){
 show('Change access code','<form id="codeForm" class="ivm-form" autocomplete="off"><p>Every signed-in browser, including this one, is signed out afterwards. Sign in again with the new code.</p><label>Current code<input name="current" type="password" inputmode="numeric" autocomplete="current-password" required></label><label>New code · 8 to 32 digits<input name="new" type="password" inputmode="numeric" autocomplete="new-password" pattern="[0-9]{8,32}" required></label><label>Repeat the new code<input name="again" type="password" inputmode="numeric" autocomplete="new-password" required></label><p class="small bad" id="codeMsg" role="alert"></p><button class="btn primary" type="submit">Change code</button></form>');
}
function backupSheet(){
 show('Backup','<p>Writes an encrypted-at-rest copy of the database, configuration, keys and certificates to the server\'s <b>backups</b> folder. It is never downloaded through the browser because it contains the master key.</p><div id="bkResult"></div><button type="button" class="btn primary wide" data-act="backup-run">'+U.ic('download')+'Create backup now</button>');
}
async function csrf(){try{const r=await fetch('api/v1/session',{credentials:'same-origin',cache:'no-store'});return r.ok?(await r.json()).csrf:null}catch{return null}}
async function post(path,body){const t=await csrf();return fetch(path,{method:'POST',credentials:'same-origin',headers:{'Content-Type':'application/json','X-CSRF-Token':t||''},body:JSON.stringify(body||{})})}
document.addEventListener('submit',async e=>{
 if(e.target.id==='zoneForm'){e.preventDefault();window.Timeline?.setTz(e.target.tz.value);by('sheet').close();render();window.IVMFx?.confirm('Time zone updated','ok',e.target.tz.value||'Browser time zone');return}
 if(e.target.id==='codeForm'){e.preventDefault();const f=e.target,msg=by('codeMsg'),b=f.querySelector('button[type=submit]');
  if(f.new.value!==f.again.value){msg.textContent='The new codes do not match.';return}
  b.disabled=true;msg.textContent='';
  try{const r=await post('api/v1/auth/code',{current:f.current.value,new:f.new.value});const j=await r.json().catch(()=>({}));
   if(r.ok){by('sheet').close();window.IVMFx?.confirm('Access code changed','ok','Signing out every session…');setTimeout(()=>location.replace('login'),1600);return}
   msg.textContent=r.status===401?'The current code is not correct.':r.status===429?'Too many attempts. Try again in '+(j.retry_after_seconds||60)+' s.':j.message||'The code was not changed.';
  }catch{msg.textContent='The server could not be reached. Nothing was changed.'}finally{if(b.isConnected)b.disabled=false}
 }
});
document.addEventListener('keydown',e=>{if(e.key==='Escape')document.body.classList.remove('menu')});
document.addEventListener('click',ev=>{
 const b=ev.target.closest('[data-act]');if(!b){return}
 const k=b.dataset.act,v=b.dataset.v;
 if(k==='menu'){const on=document.body.classList.toggle('menu');document.querySelector('[data-act=menu][aria-expanded]')?.setAttribute('aria-expanded',String(on));return}
 if(b.closest('#side'))document.body.classList.remove('menu');
 if(k==='close'){by('sheet').close();return}
 if(ROUTES.includes(k)){ev.preventDefault();if(by('sheet').open)by('sheet').close();window.IVMNav?.save();route=k;const h='#'+k;
  const go=()=>{if(location.hash!==h)history.pushState(null,'',h);render(true);window.scrollTo(0,0)};go();return}
 if(k==='theme'){IVMTheme.toggle(b);return}
 if(k==='themepref'){IVMTheme.set(v,b);return}

 if(k==='trange'){if(v===trange)return;trange=v;b.parentNode.querySelectorAll('button').forEach(x=>{const on=x===b;x.classList.toggle('active',on);x.setAttribute('aria-pressed',String(on))});
  const live=LIVE.find(x=>x[0]===v);if(live){histSeq++;if(range!==live[1]){range=live[1];d={...d,history:[]};connected=false;refresh()}drawTraffic(true)}else loadHist();return}
 if(k==='details'){show('Connection details',details());return}
 if(k==='scope'){scopeSheet();return}
 if(k==='scopepick'){try{localStorage.setItem('ivm-ov-scope',v)}catch{}by('sheet').close();if(route!=='home'){location.hash='home';return}
  const st=by('ovStrip');if(st)st.outerHTML=strip();update();document.dispatchEvent(new CustomEvent('ivm-scope'));return}
 if(k==='zone'){zoneSheet();return}
 if(k==='code'){codeSheet();return}
 if(k==='backup'){backupSheet();return}
 if(k==='backup-run'){b.disabled=true;(async()=>{try{const r=await post('api/v1/backup');const j=await r.json().catch(()=>({}));
   if(r.ok){by('bkResult').innerHTML=U.stats([['File',esc(j.file)],['Folder',esc(j.directory)],['Entries',num(j.entries)]]);window.IVMFx?.confirm('Backup completed','ok',esc(j.file))}
   else{by('bkResult').innerHTML='<p class="bad">'+esc(j.message||'The backup was not written.')+'</p>';window.IVMFx?.confirm('Backup failed','fail',esc(j.message||''))}}
  catch{by('bkResult').innerHTML='<p class="bad">The server could not be reached.</p>'}finally{b.disabled=false}})();return}
 if(k==='subs-dest'){location.hash='#subs';setTimeout(()=>document.querySelector('[data-sact=dest]')?.click(),400);return}
 if(k==='thresholds'){route='settings';history.pushState(null,'','#settings');render(true);const d=by('thresholds')?.closest('details');if(d){d.open=true;d.scrollIntoView({block:'start',behavior:motion()?'smooth':'auto'})}return}
 if(k==='maint'){route='alerts';history.pushState(null,'','#alerts');render(true);setTimeout(()=>by('maint')?.scrollIntoView({block:'start',behavior:motion()?'smooth':'auto'}),200);return}
});
function receive(x){
 if(paused||!x||x.range!==range||!Number.isFinite(x.at)||d.at>x.at)return;
 const prev=d;connected=true;resuming=false;d=x;lastOk=Date.now();
 if(Number.isFinite(x.online)&&x.at!==prev.at){users.push(x.online);if(users.length>30)users.shift()}
 if(motion()&&Object.keys(painted).length){animFrom={...painted};animEnd=performance.now()+490;tick()}else painted={};
 update();drawTraffic(false);
}
function tick(){const run=now=>{if(!animEnd)return;const k=1-Math.pow(Math.min(1,Math.max(0,animEnd-now)/490),3);painted=animFrom;numbers(k);if(k>=1){animEnd=0;numbers(1)}else requestAnimationFrame(run)};requestAnimationFrame(run)}
function refresh(){window.IVMFeed?.refresh(range)}
// One revalidation for pageshow, visibility and online (coalesced): after a
// long background or a BFCache restore the session is checked before the
// earlier data is shown again; the old retry delay is skipped.
// Arriving from a confirmed sign-in: a short glide in, never a delay.
try{if(sessionStorage.getItem('ivm-glide')){sessionStorage.removeItem('ivm-glide');if(!matchMedia('(prefers-reduced-motion: reduce)').matches){const r=document.documentElement;r.classList.add('glide');setTimeout(()=>r.classList.remove('glide'),400)}}}catch{}
let hiddenAt=0,resumeT=0;
function resume(fromCache){
 if(fromCache&&!hiddenAt)hiddenAt=1;
 clearTimeout(resumeT);resumeT=setTimeout(async()=>{
  if(document.hidden)return;
  const long=hiddenAt&&Date.now()-hiddenAt>5*60e3;hiddenAt=0;resuming=true;update();
  if(long){const root=document.documentElement;root.classList.add('resuming');
   try{const r=await fetch('api/v1/session',{credentials:'same-origin',cache:'no-store',headers:{Accept:'application/json'}});
    if(r.status===401||r.status===403){location.replace('login');return}}catch{}
   root.classList.remove('resuming')}
  window.IVMFeed?.refresh(range,true);document.dispatchEvent(new CustomEvent('ivm-resume'))},40)}
document.addEventListener('visibilitychange',()=>{if(document.hidden)hiddenAt=Date.now();else resume()});
window.addEventListener('pageshow',e=>{if(e.persisted)resume(true)});
window.addEventListener('online',()=>resume());
{const h=location.hash.slice(1).split(/[/?]/)[0];if(ROUTES.includes(h))route=h}
window.addEventListener('popstate',()=>{const h=location.hash.slice(1).split(/[/?]/)[0]||'home';if(ROUTES.includes(h)&&h!==route){route=h;render(true)}});
window.addEventListener('resize',()=>navIndicator(false));
render();
// Opened directly on a page (reload, bookmark): the scripts after this one
// were not listening yet when the first render was announced.
document.addEventListener('DOMContentLoaded',()=>{if(['alerts','bot','settings'].includes(route))document.dispatchEvent(new CustomEvent('ivm-render',{detail:route}))},{once:true});
window.IVMFeed?.init(x=>receive(x),s=>{connected=false;failed=true;if(s==='unauth'){locked=true;paused=false;d={};painted={};by('sheet').close();render()}update()},range);
setInterval(()=>{if(!document.hidden)update()},1000);
window.IVMApp={toast,show,post,render:()=>render(true)};
})();
