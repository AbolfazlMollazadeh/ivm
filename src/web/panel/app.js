"use strict";
(()=>{
const by=id=>document.getElementById(id);
const preview=null,media=window.matchMedia('(prefers-reduced-motion: reduce)');
let prefs={mode:'dark',motion:true};
try{Object.assign(prefs,JSON.parse(localStorage.getItem('ivm-visual-v1'))||{})}catch{}
let prevRoute='home',hrange=null,route='home',range=300,paused=false,open='',hover=null,lines=[true,true],locked=false;
let connected=false,last='',d={},originData=null,animationEnd=0,tickAt=0,painted={},hoverAt=0;

const motion=()=>prefs.motion&&!media.matches&&!paused;
const esc=x=>String(x??'').replace(/[&<>"']/g,c=>({'&':'&amp;','<':'&lt;','>':'&gt;','"':'&quot;',"'":'&#39;'}[c]));
const glyphs={
network:'M22 12a10 10 0 1 1-20 0 10 10 0 0 1 20 0 M2 12h20 M12 2C5 8 5 16 12 22 19 16 19 8 12 2',
menu:'M3 6h18M3 12h18M3 18h18',
home:'M3 4a1 1 0 0 1 1-1h5a1 1 0 0 1 1 1v6H3z M14 3h7v7h-7z M3 14h7v7H3z M14 14h7v7h-7z',
server:'M5 3h14q2 0 2 2v4q0 1-2 1H5q-2 0-2-2V5q0-2 2-2z M5 14h14q2 0 2 2v3q0 2-2 2H5q-2 0-2-2v-3q0-2 2-2z M6.8 6.5h.3 M6.8 17.5h.3 M16 6.5h2 M16 17.5h2',
panels:'M5 4h14q2 0 2 2v12q0 2-2 2H5q-2 0-2-2V6q0-2 2-2z M3 9h18 M9 9v11 M6 6.5h.2',
subs:'M10 13.5a5 5 0 0 0 7.3.4l3-3a5 5 0 0 0-7.1-7.1l-1.6 1.5 M14 10.5a5 5 0 0 0-7.3-.4l-3 3a5 5 0 0 0 7.1 7.1l1.6-1.5',
alerts:'M5 9a7 7 0 0 1 14 0c0 5 2 6 2 8H3c0-2 2-3 2-8z M10 20q2 3 4 0',
settings:'M10 3l.6-1h3L15 5l2 .8 2.8-.5 1.7 2.8L20 11v2l1.5 2.9-1.7 2.8-2.8-.5-2 .8-1.4 3h-3L9 19l-2-.8-2.8.5-1.7-2.8L4 13v-2L2.5 8.1l1.7-2.8 2.8.5L9 5z M15.5 12a3.5 3.5 0 1 1-7 0 3.5 3.5 0 1 1 7 0',
sun:'M17 12a5 5 0 1 1-10 0 5 5 0 1 1 10 0 M12 2v2m0 16v2M2 12h2m16 0h2M4.93 4.93l1.42 1.42m11.3 11.3 1.42 1.42m0-14.14-1.42 1.42m-11.3 11.3-1.42 1.42',
moon:'M20 14A9 9 0 0 1 10 3a9 9 0 1 0 10 11z',
cpu:'M7 5h10q2 0 2 2v10q0 2-2 2H7q-2 0-2-2V7q0-2 2-2z M9 9h6v6H9z M9 2v3m6-3v3M9 19v3m6-3v3M2 9h3m-3 6h3m14-6h3m-3 6h3',
ram:'M2 6h20v11H2z M5 10v3m4-3v3m5-3v3m4-3v3M6 17v2m4-2v2m4-2v2m4-2v2',
ping:'M2 12h5l3-9 4.5 18 2.6-9h5',
loss:'M4 20v-3m5 3v-8m5 8V7m5 13V3',
clock:'M21 12a9 9 0 1 1-18 0 9 9 0 1 1 18 0 M12 6v6l4 2',
in:'M5 4l14 15M7 19h12V7',out:'M5 19 19 5M7 5h12v12',
caret:'M9 5l7 7-7 7',close:'M6 6l12 12M6 18 18 6',
telegram:'M3 11l18-8-3 18-7-6-4 2-1-4z M6 13l11-6-6 8',
more:'M5 12h.2m6.8 0h.2m6.8 0h.2',
pause:'M8 5v14m8-14v14',play:'M6 4v16l13-8z',globe:'M22 12a10 10 0 1 1-20 0 10 10 0 0 1 20 0 M2 12h20 M12 2C5 8 5 16 12 22 19 16 19 8 12 2',
check:'M4 12l5 5L20 6',info:'M21 12a9 9 0 1 1-18 0 9 9 0 1 1 18 0 M12 11v5m0-9v.4',
users:'M15 21v-2a5 5 0 0 0-5-5H7a5 5 0 0 0-5 5v2 M12.5 7a4 4 0 1 1-8 0 4 4 0 1 1 8 0 M17 4q6 3.5 0 7m1 4q4 1 4 6',
exit:'M10 3H4v18h6M10 12h12m-5-5 5 5-5 5'
};
glyphs.bot=glyphs.telegram;
const ico=(k,cl='')=>`<svg aria-hidden="true" class="i ${cl}" viewBox="0 0 24 24"><path d="${glyphs[k]||glyphs.info}"/></svg>`;
const brand=`<div class="brand"><svg viewBox="0 0 40 36" aria-hidden="true"><path fill="#ffb400" d="M1 31 6 17h8L9 31z"/><path fill="#ffc630" d="M12 31 20 9h8l-8 22z"/><path fill="#ffdb69" d="M23 31 34 1h6L31 31z"/></svg>IVM</div>`;
const names=()=>({home:'Overview',server:'Server',network:'Network',panels:'VPN Panels',subs:'Subscriptions',alerts:'Alerts',settings:'Settings',bot:'Telegram Bot',more:'Menu',cpu:'CPU',ram:'Memory',ping:'Latency',loss:'Loss'});
const num=(n,k=0)=>Number.isFinite(n)?n.toLocaleString('en-US',{minimumFractionDigits:k,maximumFractionDigits:k}):'—';
const p2=v=>String(v).padStart(2,'0');
const time=(at,sec=false)=>{if(!Number.isFinite(at))return '—';if(window.Timeline)return sec?Timeline.hms(at):Timeline.hm(at);const z=new Date(at);return [p2(z.getHours()),p2(z.getMinutes()),...(sec?[p2(z.getSeconds())]:[])].join(':')};
function uptime(v){if(!Number.isFinite(v))return '—';return (v>=86400?Math.floor(v/86400)+'d  ':'')+[p2(Math.floor(v/3600)%24),p2(Math.floor(v/60)%60),p2(Math.floor(v)%60)].join(':')}
const state=()=>locked?'unauth':paused?'paused':!connected?(d.at&&Date.now()-d.at<120000?'reconnecting':'offline'):!d.at?'waiting':Date.now()-d.at>Math.max(10000,d.interval*3000||0)?'stale':'live';
const fresh=()=>['demo','live'].includes(state());
const statuses=()=>({ok:'Healthy',warning:'Degraded',down:'Down',unknown:'Unknown',stale:'Stale',paused:'Paused',offline:'Offline',reconnecting:'Reconnecting…',unauth:'Sign in',waiting:'Waiting',live:'Live'});
function pill(s,txt){return `<span class="pill ${['ok','live'].includes(s)?'isok':['down','offline','unauth'].includes(s)?'isbad':['unknown','paused','waiting'].includes(s)?'unknown':''}"><i class="dot ${['ok','live','demo'].includes(s)&&fresh()?'go':''}"></i>${txt||statuses()[s]||statuses().unknown}</span>`}
const tool=(id,cont,lab)=>`<button class="icon" data-act="${id}" title="${lab}" aria-label="${lab}">${cont}</button>`;
const ROUTES=['home','server','network','panels','subs','alerts','bot','settings'];
const nav=(k,lbl)=>`<button data-act="${k}" class="tab ${route===k?'sel':''}" ${route===k?'aria-current="page"':''}>${ico(k)}${lbl||names()[k]}</button>`;
const metricKey=['cpu','ram','ping','loss'],kUnit=k=>k==='ping'?'ms':'%', decimals=(k,v)=>k==='ping'?0:(k==='rx'||k==='tx')&&Number.isFinite(v)&&v>0&&v<.995?2:1;
const keyVal=k=>k==='online'?d.online:k==='rx'||k==='tx'?d.history?.at(-1)?.[k]:d[k]?.at(-1);
const value=(k,v=k,unit=kUnit(k))=>`<bdi class="val"><strong id="v-${k}">${num(keyVal(v),decimals(v))}</strong><small>${unit}</small></bdi>`;
function mountFrame(){
 const root=document.documentElement;
 root.dataset.mode=prefs.mode;
 root.classList.toggle('noMotion',!prefs.motion);
 document.querySelector('[name=theme-color]').content=prefs.mode==='dark'?'#090a0c':'#f4f4f5';
 document.title='IVM | '+names()[route];
 by('bar').innerHTML=`<div class="topwrap"><button data-act="home" aria-label="IVM home">${brand}</button><nav aria-label="Main">${ROUTES.map(k=>nav(k)).join('')}</nav><div class="flex tools"><button id="mode" data-act="details">${pill(state())}</button>${tool('theme',ico(prefs.mode==='dark'?'sun':'moon'),'Switch theme')}${tool('logout',ico('exit'),'Sign out')}${tool('more',ico('menu'),'Menu')}</div></div><div id="drop" hidden><nav aria-label="Main menu">${ROUTES.map(k=>nav(k)).join('')}<button class="tab" data-act="logout">${ico('exit')}Sign out</button></nav></div>`;
 by('bar').querySelector('[data-act=more]').setAttribute('aria-expanded','false');
 by('foot').innerHTML=`<button class="update" data-act="details">${ico('clock')}${'Last sample'} <bdi id="timeStamp"></bdi></button><button data-act="pause">${ico(paused?'play':'pause')}${paused?'Resume display':'Pause display'}</button>`;
 last='';
}
// Moving tab indicator: slides from the previous tab to the selected one.
let indAt=null;
function tabIndicator(animate){
 const nav=document.querySelector('.topwrap nav'),t=nav?.querySelector('.tab.sel');if(!nav||!t||!nav.offsetWidth)return;
 const ind=document.createElement('span');ind.className='tabind';nav.append(ind);
 const to={x:t.offsetLeft,w:t.offsetWidth};ind.style.transform=`translateX(${to.x}px)`;ind.style.width=to.w+'px';
 if(animate&&indAt&&motion())ind.animate([{transform:`translateX(${indAt.x}px)`,width:indAt.w+'px'},{transform:`translateX(${to.x}px)`,width:to.w+'px'}],{duration:220,easing:'cubic-bezier(.3,.7,.2,1)'});
 indAt=to;
}
// Compact server strip (replaces the former globe hero): name, health,
// online users (prominent) and uptime; opens the Server page.
function strip(){return `<button class="srvstrip full" data-act="server" aria-label="Mother server: open the Server page">
<span class="ssid"><span class="ssico">${ico('server')}</span><span class="ssname"><b>Mother server</b><span id="serverState"></span></span></span>
<span class="ssusers"><bdi id="v-online" class="ssnum">${num(d.online)}</bdi><small>online users</small></span>
<span class="ssup"><small>Uptime</small><bdi id="uptime"></bdi></span>${ico('caret','caret')}</button>`}
const HR=['6h','12h','24h','7d','30d'];
function chart(){const hist=route==='home'||route==='server';return `<section class="card graph eight"><div class="between cardHead"><h2>${'Network traffic'}</h2><div class="range" role="group" aria-label="Time range">${hist?['live',...HR].map(r=>`<button data-act="hrange" data-v="${r}" aria-pressed="${r===(hrange||'live')}" class="${r===(hrange||'live')?'sel':''}">${r==='live'?'<i class="lvdot" aria-hidden="true"></i>Live':r.toUpperCase()}</button>`).join(''):''}</div></div>
<div class="legend">${['rx','tx'].map((k,i)=>`<button data-act="line" data-v="${i}" aria-pressed="${lines[i]}"><span class="${i?'cool':'gold'}">${ico(i?'out':'in')}</span>${i?'Upload':'Download'}${value(k,k,'Mbps')}</button>`).join('')}</div><div class="chartwrap" ${hrange?'hidden':''}><canvas class="chart" id="traffic" role="img" aria-label="${'Download and upload, live'}" tabindex="0"></canvas><i class="livepulse" id="livepulse" aria-hidden="true"></i></div><div id="trafficTl" class="tlwrap" ${hrange?'':'hidden'}></div><div id="nohistory" class="note" hidden></div></section>`}
function card(title,id,cols='half',extra=''){return `<section class="card ${cols}"><div class="between cardHead"><h2>${title}</h2>${extra}</div><div class="lineList" id="${id}"></div></section>`}
function row(k,icon,title,sub,content='',idx=''){return `<button class="row" data-act="${k}" data-v="${idx}"><span class="activeIcon">${ico(icon)}</span><span class="grow"><b class="ell">${title}</b>${sub?'<small>'+sub+'</small>':''}</span>${content}${/class="sw/.test(content)?'':ico('caret','caret')}</button>`}
function bars(history=[]){return '<span class="sparkbars" aria-hidden="true">'+history.slice(-18).map(x=>'<i class="'+(x===0?'x':x===1?'':'n')+'"></i>').join('')+'</span>'}
const noData=()=>`<p class="note">${'No data received'}</p>`;
function serviceRate(arr){if(!arr?.length||!fresh())return '—';let n=arr.filter(x=>x.status==='ok').length;return `<bdi class="rate ${n===arr.length?'mint':'gold'}">${n} <span class="dim">/ ${arr.length}</span></bdi>`}
const toggled=val=>`<span class="sw ${val?'on':''}" aria-hidden="true"></span>`;
function config(){return `<section class="card half"><h2>${names().settings}</h2>${row('theme','sun','Dark mode','',toggled(prefs.mode==='dark'))}${row('motion','ping','Motion',media.matches?'System reduced motion enabled':'',toggled(motion()))}${row('details','info','Connection details','')}</section>`}
const ZONES=['Asia/Tehran','UTC','Asia/Dubai','Europe/Istanbul','Asia/Kabul','Europe/Berlin','Europe/London','America/New_York'];
function settingsPage(){
 const cur=(()=>{try{return localStorage.getItem('ivm-tz')||''}catch{return ''}})();let auto='';try{auto=Intl.DateTimeFormat().resolvedOptions().timeZone}catch{}
 const zs=[...new Set([...(cur?[cur]:[]),...ZONES])];
 const tzSel=`<label class="row setsel"><span class="activeIcon">${ico('clock')}</span><span class="grow"><b>Time zone</b><small>Charts and event times</small></span><select id="tzsel" aria-label="Time zone"><option value="">Browser (${esc(auto||'local')})</option>${zs.map(z=>`<option value="${esc(z)}" ${z===cur?'selected':''}>${esc(z)}</option>`).join('')}</select></label>`;
 const disc=(id,icon,title,sub)=>`<details class="setrow"><summary class="row"><span class="activeIcon">${ico(icon)}</span><span class="grow"><b>${title}</b>${sub?`<small>${sub}</small>`:''}</span>${ico('caret','caret')}</summary><div class="setbody ivmx" id="${id}"></div></details>`;
 return `<section class="card full setgroup"><h2>Appearance</h2>${row('theme','sun','Dark mode','',toggled(prefs.mode==='dark'))}${row('motion','ping','Motion',media.matches?'Reduced by your system setting':'',toggled(motion()))}${tzSel}</section>
 <section class="card full setgroup"><h2>Alerts</h2>${disc('thresholds','alerts','Alert thresholds','When an alert opens and closes')}${row('alerts','clock','Maintenance windows','Pause new alerts during planned work')}${row('bot','telegram','Telegram Bot','Notifications and read-only commands')}</section>
 <section class="card full setgroup"><h2>Advanced</h2>${disc('sponsor','users','Sponsorship','INMAPP banner or your own sponsor card')}${disc('sysinfo','info','About this server','Version, certificate, session, retention, recovery')}${row('details','server','Connection details','')}</section>`;
}
function render(animate=false){
 mountFrame();const n=names();const recent=card('Events','eventList','half'),services=card('Service health','services','four services');
 
 const scenario='';
 let out='';
 if(route==='home')out='<div class="full attn" id="attn" aria-live="polite"></div>'+strip()+'<div class="full" id="sponsorSlot" hidden></div>'+chart()+'<section class="card four services"><div class="between cardHead"><h2>Services</h2></div><div class="lineList" id="ovServices"></div></section>';
 if(route==='server')out='<section class="card full ivmx" id="serverRes"></section>'+chart()+card('Host','resources','four');
 if(route==='network')out='<section class="card full ivmx" id="netMonitors" aria-live="polite"></section>'+recent;
 if(route==='bot')out='<div class="full stack" id="tgSetup"></div>';
 if(route==='panels')out='<div class="full" id="panelsView"></div>';
 if(route==='subs')out='<div class="full" id="subsView"></div>';
 if(route==='alerts')out='<section class="card full ivmx" id="incList" aria-live="polite"></section>'+recent+'<section class="card half ivmx" id="deliv"></section><section class="card half ivmx" id="maint"></section>';
 if(route==='settings')out=settingsPage();
 by('view').dataset.page=route;by('view').innerHTML=(['home','panels','subs'].includes(route)?'':'<h1 class="full">'+n[route]+'</h1>')+out;
 if(animate)window.IVMFx?.enter(by('view'),Math.sign(ROUTES.indexOf(route)-ROUTES.indexOf(prevRoute)));prevRoute=route;
 tabIndicator(animate);
 painted={};originData=null;animationEnd=0;update();wireGraph();draw(1);start();if(hrange)loadHist();
 document.dispatchEvent(new CustomEvent('ivm-render',{detail:route}));
}
function html(id,v){let a=by(id);if(a&&a._last!==v){a._last=v;const foc=a.contains(document.activeElement)?[...a.querySelectorAll('button')].indexOf(document.activeElement):-1;a.innerHTML=v;if(foc>=0)a.querySelectorAll('button')[foc]?.focus({preventScroll:true})}}
function put(id,v){const el=by(id);if(el&&el.textContent!==String(v))el.textContent=String(v)}
function summary(){
 return row('panels','panels','VPN panels','',serviceRate(d.panels))+row('subs','subs','Configurations','',serviceRate(d.feeds))+row('alerts','alerts','Open alerts','',`<bdi class="rate ${d.alerts?'red':''}">${num(d.alerts)}</bdi>`)+row('bot','telegram','Telegram bot','',pill(fresh()?d.telegram||'unknown':state(),fresh()&&d.telegram==='ok'?'Connected':null))
}
function dataRows(items,k,type){if(!items?.length)return noData();return items.map((item,i)=>row(k,type,esc(item.name),k==='panel'?num(item.online)+' '+'online':num(item.ms)+' ms',bars(item.history)+pill(fresh()?item.status:state()),i)).join('')}
function eventRows(){return d.events?.map((e,i)=>row('event',e.kind==='recover'?'check':'alerts',esc(e.name),e.kind==='recover'?'Connection restored':'Connection lost',`<bdi class="small">${time(e.at,true)}</bdi>`,i)).join('')||noData()}
function update(){
 const s=state(),ok=fresh(),n=names();
 html('mode',pill(s,null));
 document.querySelectorAll('.tab[data-act=alerts]').forEach(x=>x.classList.toggle('unread',!!d.alerts));
 put('host',d.host||'Host');
 html('serverState',pill(ok?d.status||'unknown':s,d.status==='ok'&&ok?'Online':null));
 put('timeStamp',time(d.at,true)+(d.at&&!['live','paused'].includes(s)?` · ${Math.round((Date.now()-d.at)/1000)} s ago`:''));updateClock();
 if(by('services'))html('services',summary());
 if(by('panelList'))html('panelList',dataRows(d.panels,'panel','panels'));
 if(by('feedList'))html('feedList',dataRows(d.feeds,'feed','subs'));
 if(by('eventList')){html('eventList',eventRows());by('eventList').closest('section').hidden=!d.events?.length}
 if(by('resources'))html('resources',row('details','server',esc(d.host||'—'),'',pill(ok?d.status:s))+row('details','clock','Uptime','',`<bdi id="uptime">${uptime(d.uptime)}</bdi>`)+row('capacity','ping','Capacity','',pill(ok?d.capacity:s)));
 void 0;
 if(by('nohistory')){by('nohistory').hidden=!!d.history?.length;put('nohistory','History unavailable')}
 if(open&&['panel','feed','event','details',...metricKey].includes(open)&&by('sheetBody'))html('sheetBody',details(open,selected));
 if(s!==last){last=s;draw(1)}
 numbers(1);
}
function updateClock(){put('uptime',uptime(Number.isFinite(d.uptime)?d.uptime+(fresh()?Math.min(Math.max(0,(Date.now()-d.at)/1000),d.interval||2):0):null))}
function numbers(k){for(let key of [...metricKey,'online','rx','tx']){
 const target=keyVal(key),v=painted[key];let actual=Number.isFinite(v)&&Number.isFinite(target)?v+(target-v)*k:target;
 put('v-'+key,num(actual,key==='online'?0:decimals(key,target)));
 if(k===1)painted[key]=target;
}}


function draw(k){
 const dark=prefs.mode==='dark',gold=dark?'#ffbf24':'#b27400',other=dark?'#9caacf':'#596d9e';
 const mix=(x,y)=>(Number.isFinite(x)&&Number.isFinite(y))?x*(1-k)+y*k:y;
 for(let key of metricKey){let cv=by('s-'+key);if(!cv)continue;const data=(d[key]||[]).map((v,i)=>mix(originData?.[key]?.[i],v));Graphics.plot(cv,[data],[gold],null,null,fresh())}
 if(by('detailTrend')&&metricKey.includes(open)){
 Graphics.plot(by('detailTrend'),[(d[open]||[]).map((v,i)=>mix(originData?.[open]?.[i],v))],[gold],null,null,fresh())}
 if(by('traffic')){
 let history=d.history||[];
 const ss=['rx','tx'].map((key,j)=>history.map((p,i)=>lines[j]?mix(originData?.history?.[i]?.[key],p[key]):null));
 const end=Graphics.plot(by('traffic'),ss,[gold,other],history.map(p=>time(p.at,range<=300)),hover,fresh());
 const lp=by('livepulse');if(lp){const on=!!end&&fresh()&&motion()&&lines[0];lp.classList.toggle('on',on);if(on){lp.style.left=end.x+'px';lp.style.top=end.y+'px'}}
 }
}
// Historical traffic (6H-30D): /api/v1/traffic, physical interfaces only;
// missing buckets stay gaps. Alerts opened in the window are marked.
let histSeq=0,histData=null;
async function loadHist(){
 const el=by('trafficTl');if(!el||!hrange)return;const my=++histSeq,r=hrange;
 if(!histData||histData.r!==r)el.innerHTML='<div class="skel tlskel"></div>';
 try{
  const [a,b]=await Promise.all([fetch('api/v1/traffic?range='+r,{credentials:'same-origin',cache:'no-store'}),fetch('api/v1/incidents',{credentials:'same-origin',cache:'no-store'}).catch(()=>null)]);
  if(!a.ok)throw Error();const j=await a.json(),inc=b?.ok?await b.json().catch(()=>null):null;
  if(my!==histSeq||!by('trafficTl'))return;
  const reveal=histData?.r!==r;histData={r,j};
  const evs=(inc?.incidents||[]).map(x=>x.incident).filter(i=>(i.resolved_ms??j.to_ms)>=j.from_ms).map(i=>({kind:i.severity==='critical'?'offline':'traffic_drop',start_ms:i.opened_ms,end_ms:i.resolved_ms,rule:i.rule}));
  const T=window.Timeline,f=v=>v==null?'—':(v>=100?Math.round(v):v.toFixed(1))+' Mbps';
  T.render(by('trafficTl'),{from:j.from_ms,to:j.to_ms,now:j.to_ms,width:j.step_ms,buckets:j.points,label:'Network traffic, '+r,reveal:reveal&&motion(),live:true,
   series:[{key:'rx',cls:'gold',area:true,get:b=>b.rx},{key:'tx',cls:'cool',area:true,get:b=>b.tx}],events:evs,
   fmt:v=>v>=1000?+(v/1000).toFixed(1)+'G':v>=10?Math.round(v)+'':String(+v.toFixed(v>=1?1:v>=.1?2:3)),
   strip:b=>b.rx==null&&b.tx==null?'unknown':'up',emptyText:'No traffic history in this range yet',
   tip:b=>`<b>${T.date(b.t)} · ${T.hm(b.t)}</b><span><i class="k gold"></i>Download ${f(b.rx)}</span><span><i class="k cool"></i>Upload ${f(b.tx)}</span>${b.rx_max!=null&&j.step_ms>60000?`<small>Peak ${f(b.rx_max)} down · ${f(b.tx_max)} up</small>`:''}<small>${T.zone(b.t)}</small>`});
 }catch{if(my===histSeq&&by('trafficTl'))by('trafficTl').innerHTML='<p class="note">Traffic history is unavailable right now. Live values are not affected.</p>'}
}
setInterval(()=>{if(hrange&&!document.hidden&&by('trafficTl'))loadHist()},60000);
function wireGraph(){
 let cv=by('traffic');if(!cv)return;
 const marker=e=>{hover=e.clientX-cv.getBoundingClientRect().left;draw(1)};
 cv.onpointermove=marker;cv.onpointerdown=marker;cv.onpointerleave=cv.onblur=()=>{hover=null;draw(1)};
 cv.onkeydown=e=>{if(['ArrowLeft','ArrowRight','Escape'].includes(e.key)){e.preventDefault();hover=e.key==='Escape'?null:Math.min(cv.clientWidth-9,Math.max(43,(hover??cv.clientWidth-9)+(e.key==='ArrowLeft'?-1:1)*(cv.clientWidth-52)/Math.max(1,(d.history?.length||2)-1)));draw(1)}}
}
let selected=0;
function detailGrid(entries){return '<div class="detail">'+entries.map(([a,b])=>`<div><small>${a}</small><b>${b}</b></div>`).join('')+'</div>'}
function details(k,i){
 const n=names(),stamp='<bdi>'+time(d.at,true)+'</bdi>';
 if(metricKey.includes(k)){
 const vv=(d[k]||[]).filter(Number.isFinite),fmt=v=>`<bdi>${num(v,decimals(k))} ${kUnit(k)}</bdi>`;
 return detailGrid([['Last value',fmt(keyVal(k))],['Mean',fmt(vv.reduce((a,b)=>a+b,0)/vv.length)],['Minimum',fmt(Math.min(...vv))],['Maximum',fmt(Math.max(...vv))]])+`<p class="note">${num(vv.length)} ${'valid samples'} · ${stamp} · ${statuses()[state()]}</p>`;
 }
 if(k==='details')return detailGrid([['Host','<bdi>'+esc(d.host||'—')+'</bdi>'],['Last reading',stamp],['Interval','<bdi>'+num(d.interval)+' s</bdi>'],['Data status',statuses()[state()]]])+`<p class="panelText">${'Times use the time zone chosen in Settings.'}</p>`;
 if(k==='event'){let e=d.events?.[i];return e?detailGrid([['Service',esc(e.name)],['Local time',time(e.at,true)]])+pill(e.kind==='recover'?'ok':'down',e.kind==='recover'?'Link restored':'Link lost'):noData()}
 let item=(k==='feed'?d.feeds:d.panels)?.[i];if(!item)return noData();
 return detailGrid([['Name',esc(item.name)],['State',statuses()[item.status]||'—'],[k==='feed'?'Response':'Online users',k==='feed'?num(item.ms)+' ms':num(item.online)],['Sampled',stamp]])+'<p class="note">'+statuses()[state()]+'</p>'
}
function show(k,i=0){
 const n=names();open=k;selected=i;
 const title=n[k]||({details:'Monitor details',panel:n.panels,feed:n.subs,event:'Event details'})[k];
 let content='';
 content=details(k,i);
 by('sheet').innerHTML=`<div class="between cardHead"><div class="flex"><h2 id="sheetTitle">${title}</h2></div>${tool('close',ico('close'),'Close')}</div><div id="sheetBody">${content}</div>`;
 if(!by('sheet').open)by('sheet').showModal();
 if(metricKey.includes(k)){
 const trend=document.createElement('canvas');trend.id='detailTrend';trend.setAttribute('aria-label',n[k]+' history');by('sheetBody').before(trend);draw(1)}
}
by('sheet').onclose=()=>{if(!by('sheet').open){open='';start()}};
by('sheet').onclick=e=>{if(e.target===by('sheet')){const b=e.target.getBoundingClientRect();if(e.clientY<b.top||e.clientY>b.bottom||e.clientX<b.left||e.clientX>b.right)e.target.close()}};
function save(){try{localStorage.setItem('ivm-visual-v1',JSON.stringify(prefs))}catch{}}
let toastId;
function toast(message){put('toast',message);by('toast').classList.add('visible');clearTimeout(toastId);toastId=setTimeout(()=>by('toast').classList.remove('visible'),2700)}
document.addEventListener('change',e=>{if(e.target.id==='tzsel'){window.Timeline?.setTz(e.target.value);update();toast('Times now shown in '+(e.target.value||'the browser time zone'))}});
function hideNav(){if(by('drop'))by('drop').hidden=true;document.querySelector('[data-act=more]')?.setAttribute('aria-expanded','false')}
document.addEventListener('keydown',e=>{if(e.key==='Escape')hideNav()});
document.addEventListener('click',ev=>{
 if(!ev.target.closest('[data-act=more]'))hideNav();
 let b=ev.target.closest('button[data-act]');if(!b)return;
 const k=b.dataset.act,v=b.dataset.v;
 if(k==='more'){
   const menu=by('drop');menu.hidden=!menu.hidden;b.setAttribute('aria-expanded',String(!menu.hidden));return;
 }
 if(by('sheet').open)by('sheet').close();
 if(k==='close')return;
 if(ROUTES.includes(k)){window.IVMNav?.save();route=k;hover=null;const h='#'+k;if(location.hash!==h)history.pushState(null,'',h);render(true);window.scrollTo(0,0);return}
 if(['details','panel','event','feed',...metricKey].includes(k)){show(k,Number(v)||0);return}
 if(k==='capacity'){show('details');return}
 if(k==='theme'||k==='motion'){
 if(k==='motion')prefs.motion=!prefs.motion;
 if(k==='theme')prefs.mode=prefs.mode==='dark'?'light':'dark';
 save();render(k!=='theme');return}
 if(k==='pause'){paused=!paused;mountFrame();if(!paused)refresh();update();draw(1);return}
 if(k==='line'){const i=+v;if(!lines[1-i]&&lines[i])return;lines[i]=!lines[i];b.setAttribute('aria-pressed',String(lines[i]));draw(1);return}
 if(k==='hrange'){const nv=v==='live'?null:v;if(nv===hrange)return;hrange=nv;
   b.parentNode.querySelectorAll('button').forEach(x=>{const on=x===b;x.classList.toggle('sel',on);x.setAttribute('aria-pressed',String(on))});
   const cw=document.querySelector('.chartwrap'),tl=by('trafficTl'),show=hrange?tl:cw;cw.hidden=!!hrange;tl.hidden=!hrange;
   if(motion())show.animate([{opacity:0,transform:'translateY(4px)'},{opacity:1,transform:'none'}],{duration:240,easing:'ease-out'});
   if(hrange)loadHist();else draw(1);return}
 if(k==='range'){range=+v;hover=null;paused=false;d={...d,history:[]};if(!preview)connected=false;refresh();render();return}
});
function receive(x){
 if(paused||!x||x.range!==range||!Number.isFinite(x.at)||d.at>x.at)return;
 connected=true;originData=d;d=x;animationEnd=motion()?performance.now()+490:0;
 const source=painted;painted={};update();if(animationEnd){painted=source;numbers(0)}else draw(1)
}
function refresh(){if(preview)receive(preview.snapshot(range));else window.IVMFeed?.refresh(range)}
let frame=0;
function loop(now){
 if(document.hidden)return;
 if(animationEnd){const ratio=motion()?1-Math.pow(Math.min(1,Math.max(0,animationEnd-now)/490),3):1;
 numbers(ratio);draw(ratio);if(ratio>=1)animationEnd=0}
 if(animationEnd)frame=requestAnimationFrame(loop);else frame=0
}
function start(){if(!frame&&!document.hidden)frame=requestAnimationFrame(loop)}
window.addEventListener('scroll',start,{passive:true});
document.addEventListener('visibilitychange',()=>{cancelAnimationFrame(frame);frame=0;if(!document.hidden){refresh();start()}});
let rz=0;window.addEventListener('resize',()=>{draw(1);clearTimeout(rz);rz=setTimeout(()=>{if(hrange&&histData&&by('trafficTl'))loadHist()},200)});
document.fonts.ready.then(()=>draw(1));
if(preview){d=preview.snapshot(range);connected=true}
{const h=location.hash.slice(1).split(/[/?]/)[0];if(ROUTES.includes(h))route=h}
window.addEventListener('popstate',()=>{const h=location.hash.slice(1).split(/[/?]/)[0]||'home';if(ROUTES.includes(h)&&h!==route){route=h;render(true)}});
render();start();
if(preview)setInterval(()=>{if(!document.hidden&&!paused){refresh();start()}},2000);
else window.IVMFeed?.init(x=>{receive(x);start()},s=>{
 connected=false;
 if(s==='unauth'){locked=true;paused=false;d={};originData=null;painted={};animationEnd=0;by('sheet').close();render()}
 update();
},range);
setInterval(()=>{if(document.hidden)return;
 if(state()!==last||state()!=="live")update();updateClock();
},1000);
})();

