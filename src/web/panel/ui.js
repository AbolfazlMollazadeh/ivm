"use strict";
// Shared by every page: icons, small components, the compact table, charts,
// times and the API client. No inline style attributes (CSP): sizes and
// positions that depend on data are applied with CSSOM in UI.hydrate().
window.UI=(()=>{
const iconPaths={
more:'M12 5.5v.01M12 12v.01M12 18.5v.01',search:'M4 11a7 7 0 1 0 14 0 7 7 0 1 0-14 0M16 16l5 5',
home:'M3 3h7v7H3z M14 3h7v7h-7z M3 14h7v7H3z M14 14h7v7h-7z',
server:'M3 3h18v7H3zM3 14h18v7H3zM7 6.5h1M7 17.5h1',
agents:'M3 3h7v7H3z M14 14h7v7h-7z M6 10v7h8 M10 6h7v8',
network:'M2 12a10 10 0 1 0 20 0 10 10 0 1 0-20 0M2 12h20M12 2q-9 10 0 20q9-10 0-20',
panels:'M3 4h18v16H3z M3 9h18M9 9v11M6 6.5h.2M9 6.5h.2',
subs:'M9 15l6-6M9 8l3-3a5 5 0 0 1 7 7l-3 3M15 16l-3 3a5 5 0 0 1-7-7l3-3',
alerts:'M4 17h16l-2-4V9a6 6 0 0 0-12 0v4zM10 20q2 3 4 0M12 2v1',
bot:'M2 11L22 3l-4 18-7-5-4 3v-6l11-7-8 9 1 1',
settings:'M10 2h4l1 3 3 1 2-1 2 4-2 2v2l2 2-2 4-3-1-2 1-1 3h-4l-1-3-2-1-3 1-2-4 2-2v-2L2 9l2-4 3 1 2-1zM8 12a4 4 0 1 0 8 0 4 4 0 1 0-8 0',
theme:'M8 12a4 4 0 1 0 8 0 4 4 0 1 0-8 0M12 2v2m0 16v2M2 12h2m16 0h2M5 5l1 1m12 12 1 1M5 19l1-1M18 6l1-1',
exit:'M10 3H4v18h6M10 12h12l-5-5m5 5-5 5',menu:'M3 6h18M3 12h18M3 18h18',next:'M9 6l6 6-6 6',back:'M15 6l-6 6 6 6',add:'M12 5v14M5 12h14',pause:'M8 6v12M16 6v12',play:'M7 4l12 8-12 8z',close:'M5 5l14 14M5 19L19 5',trend:'M2 12h5l3-8 4 16 3-8h5',user:'M3 21v-2q0-5 7-5t7 5v2M6 7a4 4 0 1 0 8 0 4 4 0 1 0-8 0M17 4q6 3 0 6m1 4q4 1 4 6',arrow:'M6 18L18 6M6 6h12v12',clock:'M2 12a10 10 0 1 0 20 0 10 10 0 1 0-20 0M12 6v6l4 2',warn:'M12 3L2 20h20zM12 9v4m0 3v.2',refresh:'M20 5v5h-5M4 19v-5h5M5 9a7.5 7.5 0 0 1 14-1l1 2M4 14l1 2a7.5 7.5 0 0 0 14-1',filter:'M3 7h6m4 0h8M3 17h10m4 0h4M9 7a2 2 0 1 0 4 0 2 2 0 1 0-4 0M13 17a2 2 0 1 0 4 0 2 2 0 1 0-4 0',
check:'M5 12l5 5 9-10',copy:'M8 8h12v12H8zM4 16V4h12',trash:'M4 7h16M9 7V4h6v3M6 7l1 13h10l1-13',edit:'M4 20h4L19 9l-4-4L4 16zM13 7l4 4',info:'M2 12a10 10 0 1 0 20 0 10 10 0 1 0-20 0M12 11v6m0-10v.2',key:'M14 10a5 5 0 1 0-4 4l1 1h2v2h2v2h3v-3l-4-4z',shield:'M12 2l8 3v6c0 5-3.5 9-8 11-4.5-2-8-6-8-11V5z',download:'M12 3v12m-5-5 5 5 5-5M4 20h16'};
const ic=k=>k?'<svg class="ic" aria-hidden="true" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round"><path d="'+(iconPaths[k]||iconPaths.info)+'"/></svg>':'';
const logo='<svg class="logo" viewBox="0 0 33 27" aria-hidden="true"><path fill="#f3a819" d="M0 26l5-12h6L6 26z"/><path fill="#ffc33c" d="M9 26l8-18h6l-8 18z"/><path fill="#ffe185" d="M18 26L28 1h5L24 26z"/></svg>';
const brand='<a class="brand" href="#home" aria-label="IVM home">'+logo+'IVM</a>';
const esc=s=>String(s??'').replaceAll('&','&amp;').replaceAll('<','&lt;').replaceAll('>','&gt;').replaceAll('"','&quot;').replaceAll("'",'&#39;');

const NAMES={germany:'de',deutschland:'de',frankfurt:'de',berlin:'de',netherlands:'nl',holland:'nl',amsterdam:'nl',finland:'fi',helsinki:'fi',turkey:'tr',turkiye:'tr',istanbul:'tr',france:'fr',paris:'fr',sweden:'se',stockholm:'se','united states':'us',usa:'us','new york':'us',america:'us','united kingdom':'gb',england:'gb',london:'gb',uk:'gb',iran:'ir',tehran:'ir',russia:'ru',moscow:'ru',canada:'ca',japan:'jp',tokyo:'jp',singapore:'sg',poland:'pl',warsaw:'pl',austria:'at',vienna:'at',switzerland:'ch',zurich:'ch',italy:'it',milan:'it',spain:'es',madrid:'es',ukraine:'ua',kazakhstan:'kz',armenia:'am',georgia:'ge',lithuania:'lt',latvia:'lv',estonia:'ee',czech:'cz',prague:'cz',romania:'ro',hungary:'hu',bulgaria:'bg',norway:'no',denmark:'dk',belgium:'be',ireland:'ie',dublin:'ie',portugal:'pt',india:'in','hong kong':'hk',korea:'kr',seoul:'kr',australia:'au',brazil:'br',emirates:'ae',uae:'ae',dubai:'ae',israel:'il',saudi:'sa',qatar:'qa',azerbaijan:'az',greece:'gr',luxembourg:'lu',indonesia:'id',china:'cn'};
// Country code from a name: a flag emoji first, then a country or city word.
function cc(name){
  const s=String(name||'');const m=[...s].filter(ch=>{const c=ch.codePointAt(0);return c>=0x1F1E6&&c<=0x1F1FF});
  if(m.length>=2)return m.slice(0,2).map(ch=>String.fromCharCode(ch.codePointAt(0)-0x1F1E6+97)).join('');
  const low=s.toLowerCase();for(const k of Object.keys(NAMES).sort((a,b)=>b.length-a.length))if(new RegExp('(^|[^a-z])'+k+'([^a-z]|$)').test(low))return NAMES[k];
  return '';
}
// The visible name without a leading flag emoji.
const plain=name=>String(name||'').replace(/^(?:[\u{1F1E6}-\u{1F1FF}]{2}\s*)+/u,'').trim()||String(name||'');
// The country as a small code; the drawing of a flag says nothing more.
const flag=k=>k?'<span class="cc">'+esc(k.toUpperCase())+'</span>':'';
const flagOf=name=>flag(cc(name));

// Small components (prototype markup).
const attrs=a=>a?' '+a:'';
const btn=(a,t,i='',cl='')=>'<button type="button" class="btn '+cl+'"'+attrs(a)+'>'+ic(i)+t+'</button>';
const sq=(a,i,t)=>'<button type="button" class="btn square" title="'+t+'" aria-label="'+t+'"'+attrs(a)+'>'+ic(i)+'</button>';
const chip=(t,c='mint',bg='')=>'<span class="chip '+c+' '+bg+'"><i class="point"></i>'+t+'</span>';
const title=(x,y='')=>'<div class="between"><h2>'+x+'</h2>'+y+'</div>';
const tabs=(a,v,attr)=>'<div class="tabs" role="group">'+a.map(x=>{const val=typeof x==='string'?x:x[0],lab=typeof x==='string'?x:x[1];return '<button type="button" '+attr(val)+' aria-pressed="'+(v===val)+'" class="'+(v===val?'active':'')+'">'+lab+'</button>'}).join('')+'</div>';
function row(h,icon,t,sub,v='',extra='',lead=''){return '<a class="row" href="#'+h+'">'+lead+(icon?'<span class="mark">'+ic(icon)+'</span>':'')+'<span class="grow"><b class="clip">'+t+'</b>'+(sub?'<small class="clip">'+sub+'</small>':'')+'</span>'+extra+v+ic('next')+'</a>'}
const stack=html=>'<div class="stack">'+html+'</div>',box=(html,cl='')=>'<section class="card pad '+cl+'">'+html+'</section>',rows=html=>'<div class="rows">'+html+'</div>';
const stats=a=>rows(a.map(([x,v])=>'<div class="row between statsRow"><span class="muted">'+x+'</span><b>'+v+'</b></div>').join(''));
const setting=(a,t,v)=>'<button type="button" class="row"'+attrs(a)+'><b class="grow">'+t+'</b><small>'+v+'</small>'+ic('next')+'</button>';
const toggle=(a,t,v,on)=>'<button type="button" class="row" role="switch" aria-checked="'+!!on+'"'+attrs(a)+'><span class="grow"><b>'+t+'</b>'+(v?'<small>'+v+'</small>':'')+'</span><i class="switch '+(on?'on':'')+'"></i></button>';
const back=(h,t)=>'<a class="flex mini backlink" href="#'+h+'">'+ic('back')+t+'</a>';
const note=(t,c='nwarn')=>'<div class="notice '+c+'"><span class="mark">'+ic(c==='nok'?'check':c==='nunk'?'info':'warn')+'</span><div class="grow">'+t+'</div></div>';
const empty=(icon,t,sub,more='')=>'<div class="empty">'+ic(icon)+'<b>'+t+'</b>'+(sub?'<p>'+sub+'</p>':'')+more+'</div>';
const menu=(a,label)=>sq(a+' aria-haspopup="menu" aria-expanded="false"','more','Actions for '+esc(label));

// The one list every page uses. cols: [title, class]; rows: {id, href, name,
// sub, cells, menu, attrs}. Below 1180 px a row becomes two lines, and an
// empty cell ("—") takes no space there.
function table(kind,label,cols,rows,flat){
  return '<div class="'+(flat?'':'card ')+'tbl t-'+kind+'" role="table" aria-label="'+label+'"><div class="tr th" role="row">'+cols.map(c=>'<span role="columnheader">'+c[0]+(c[2]?hint(c[2]):'')+'</span>').join('')+'<span></span></div><div class="tb" role="rowgroup" data-keyed>'
    +rows.map(r=>'<div class="tr" role="row" data-v="'+esc(r.id)+'" '+(r.attrs||'')+'><span role="cell" class="c-name">'+(r.href?'<a href="'+r.href+'">':'<span>')+'<b class="clip">'+(r.lead||'')+r.name+'</b>'+(r.sub?'<small class="clip">'+r.sub+'</small>':'')+(r.href?'</a>':'</span>')+'</span>'
      +r.cells.map((c,i)=>'<span role="cell" class="c-'+cols[i+1][1]+(c==='—'?' none':'')+'">'+c+'</span>').join('')+'<span role="cell" class="c-menu">'+(r.menu||'')+'</span></div>').join('')+'</div></div>'}
// Technical words in plain English. hint() puts a small "?" next to a word;
// words() lists every known word that appears in a text.
const WORDS={
  states:['What the states mean',['Healthy, Online, Working: the last check succeeded.','Degraded: it works, but clearly worse than usual.','Failing: the last check did not succeed.','Offline: the server no longer reports to IVM.','Waiting: added, but there is no result yet.','Stale: the last result is too old to rely on.','Unknown: it could not be measured, so IVM does not guess.','Not supported: this check cannot run from there.','Paused: you switched it off.']],
  latency:['Response time','How long an answer takes to come back, also called latency or ping time. 1000 ms is one second. Lower is better; far away servers are always slower.',/latency|response time|round.trip/i],
  availability:['Availability','The share of checks that succeeded. 100% means that every check worked. Times without a measurement are not counted.',/availability/i],
  loss:['Packet loss','Data travels in small pieces called packets. Loss is the share that never arrives. Even 2% can make calls stutter and downloads slow.',/packet loss|lost packets|packets? (?:get )?lost/i],
  jitter:['Jitter','How much the response time jumps around. High jitter makes calls and games uneven, even when the average looks fine.',/jitter/i],
  mtu:['MTU','The largest piece of data that fits through a connection. If it is set too high in a VPN, small messages work but pages or downloads hang.',/\bP?MTU\b/],
  tls:['TLS','The encryption behind https:// and many VPN types. Both sides first agree on keys (the handshake), and the server proves its identity with a certificate.',/\bTLS\b|handshake/i],
  cert:['Certificate','The proof that a server is what it claims to be. It has an end date and must be renewed before that day.',/certificate/i],
  dns:['DNS','The phone book of the Internet. It turns a name such as example.com into the address of a server.',/\bDNS\b|resolver/i],
  tcp:['TCP','The most common way to open a connection. The other side confirms that it is there before any data is sent.',/\bTCP\b/],
  udp:['UDP','A way to send data without confirming a connection first. Some networks slow it down or block it.',/\bUDP\b/],
  quic:['QUIC','A newer, faster kind of encrypted connection that runs over UDP. Hysteria2 and TUIC use it.',/\bQUIC\b/],
  icmp:['Ping','A small message that asks a server to answer. Some servers ignore it on purpose.',/\bICMP\b|\bping\b|echo repl/i],
  retrans:['Retransmissions','Data that had to be sent again because it did not arrive. Many of them mean a bad or overloaded connection.',/retransmi/i],
  congestion:['Congestion','More traffic than a line can carry, like a traffic jam. Everything gets slower until the load drops.',/congest/i],
  port:['Port','A numbered door of a server. Each service listens at its own port; websites use 443.',/\bports?\b/i],
  route:['Route','The chain of networks between two servers. Each stop on the way is called a hop.',/\broute|\bhops?\b/i],
  firewall:['Firewall','A filter that decides which connections a server or network lets through.',/firewall/i],
  sni:['Server name','The name a client asks for when it opens an encrypted connection, also called SNI. Some networks filter by this name.',/\bSNI\b|server name/],
  load:['Load','How many programs want to run at once. A load above the number of processor cores means that some of them have to wait.',/\bload average|\bload\b/i],
  swap:['Swap','Disk space used when memory is full. It is much slower, so a lot of swap in use slows the server down.',/\bswap\b/i],
  proxy:['Proxy','A server in between that passes your connection on.',/\bproxy\b/i],
  monitor:['Monitor','Something IVM checks for you again and again, such as a website or a server.'],
  source:['Source','The server that runs the checks: this one, or a node you connected. The same destination can work from one source and fail from another.'],
  mother:['Mother server','The server IVM and this dashboard run on. Nodes are other servers that report to it.'],
  token:['API token','A long password that a program uses instead of your own. You create it in the settings of the panel.'],
};
// What an incident is about: a node by its name, everything else with the
// server that measured it.
const where=i=>i.rule?.startsWith('agent_')&&i.source?i.source:i.resource+(i.source?', checked from '+i.source:'');
const hint=k=>'<button type="button" class="hint" data-word="'+k+'" aria-label="What is this? '+esc(WORDS[k][0])+'"></button>';
const words=text=>{const l=Object.values(WORDS).filter(w=>w[2]?.test(text));return l.length?'<h3>Words used here</h3><dl class="words">'+l.map(w=>'<dt>'+esc(w[0])+'</dt><dd>'+esc(w[1])+'</dd>').join('')+'</dl>':''};
let tip=null,tipOf='';
function untip(){tip?.remove();tip=null;tipOf=''}
document.addEventListener('click',e=>{const b=e.target.closest?.('[data-word]'),k=b?.dataset.word,again=tipOf===k;
  if(tip&&!tip.contains(e.target))untip();if(!b)return;e.preventDefault();e.stopPropagation();if(again)return;
  const w=WORDS[k];tipOf=k;tip=document.createElement('div');tip.className='tip';tip.setAttribute('role','status');
  tip.innerHTML='<b>'+esc(w[0])+'</b>'+(Array.isArray(w[1])?w[1].map(x=>{const i=x.indexOf(':');return '<p><b>'+esc(x.slice(0,i))+'</b>'+esc(x.slice(i))+'</p>'}).join(''):'<p>'+esc(w[1])+'</p>');
  (b.closest('dialog')||document.body).append(tip);const r=b.getBoundingClientRect(),W=document.documentElement.clientWidth,h=tip.offsetHeight;
  tip.style.left=Math.max(10,Math.min(W-tip.offsetWidth-10,r.left-20))+'px';tip.style.top=(r.bottom+h+12>innerHeight&&r.top>h+12?r.top-h-6:Math.min(r.bottom+6,Math.max(8,innerHeight-h-8)))+'px'},true);
document.addEventListener('keydown',e=>{if(tip&&e.key==='Escape'){e.preventDefault();e.stopPropagation();untip()}},true);
addEventListener('scroll',()=>untip(),true);addEventListener('hashchange',untip);
// Progress of something that takes a few steps: each step is marked only
// when the server has confirmed it.
function flow(host,t){
  host.innerHTML='<div class="flow" role="status"><b>'+t+'</b><ol class="steps"></ol><div class="lines"></div></div>';
  const el=host.firstElementChild,ol=el.querySelector('ol'),end=(state,t,lines=[])=>{el.dataset.state=state;el.firstElementChild.innerHTML=t;el.lastElementChild.innerHTML=lines.filter(Boolean).map(x=>'<p>'+x+'</p>').join('');for(const li of ol.querySelectorAll('.run'))li.className=state;return f};
  const f={el,step(t,ok){let li=[...ol.children].find(x=>x.dataset.t===t);if(!li){li=document.createElement('li');li.dataset.t=t;li.textContent=t;ol.append(li)}li.className=ok===true?'ok':ok===false?'bad':'run';return f},ok:(t,l)=>end('ok',t,l),fail:(t,l)=>end('bad',t,l)};return f}
const problem=(t,title='')=>t?'<span class="prob clip" title="'+esc(title||t)+'">'+esc(t)+'</span>':'—';

// ---- API ---------------------------------------------------------------------
let csrf='';
async function api(method,path,body){
  const h={Accept:'application/json'},f=(p,o)=>fetch(p,{credentials:'same-origin',cache:'no-store',...(o.method&&o.method!=='GET'?{}:{signal:AbortSignal.timeout(15000)}),...o});
  const out=()=>{csrf='';document.dispatchEvent(new CustomEvent('ivm-session-expired'));throw new Error('signed out')};
  if(method!=='GET'){
    if(!csrf){const r=await f('api/v1/session',{headers:h});if(r.status===401)out();csrf=(await r.json()).csrf||''}
    h['X-CSRF-Token']=csrf;h['Content-Type']='application/json'}
  const r=await f(path,{method,headers:h,body:body===undefined?undefined:JSON.stringify(body)});
  if(r.status===401&&!path.startsWith('api/v1/auth/'))out();
  if(r.status===403)csrf='';
  let j={},bad=false;try{j=await r.json()}catch{bad=true}
  return {status:r.status,ok:r.ok,body:j,bad};
}
// The body of a GET, or an error: a page never shows a failed read as data.
async function get(path){const r=await api('GET',path);if(!r.ok||r.bad)throw Object.assign(new Error(r.body.error||'HTTP '+r.status),{status:r.status});return r.body}

// ---- times and numbers ---------------------------------------------------------
const TZ='ivm-tz';
const tz=()=>{let v='';try{v=localStorage.getItem(TZ)||''}catch{}if(!v)try{v=Intl.DateTimeFormat().resolvedOptions().timeZone}catch{}return v||'UTC'};
const setTz=v=>{try{v?localStorage.setItem(TZ,v):localStorage.removeItem(TZ)}catch{}};
const span=ms=>{const s=Math.max(0,Math.round(ms/1000));if(s<60)return s+' s';const m=Math.round(s/60);if(m<60)return m+' min';const h=Math.floor(m/60);return h<48?h+' h'+(m%60&&h<10?' '+m%60+' min':''):Math.round(h/24)+' d'};
const ago=ms=>ms==null?'never':Date.now()-ms<5000?'just now':span(Date.now()-ms)+' ago';
const ms=v=>v==null||!Number.isFinite(v)?'—':v<1?'<1 ms':(v<10?+v.toFixed(1):Math.round(v))+' ms';
const pct=(v,k)=>v==null||!Number.isFinite(v)?'—':(k!=null?v.toFixed(k):v===100||v===0?v:v>=99.95||v<.05?v.toFixed(2):v.toFixed(v>=99?2:v<10?1:0))+'%';
const mbps=bps=>{if(!Number.isFinite(bps))return '—';const v=bps*8/1e6;return (v>=10?Math.round(v):v>=.1||v===0?+v.toFixed(1):v.toFixed(2))+' Mbps'};
const bytes=n=>{if(!Number.isFinite(n))return '—';const u=['B','KB','MB','GB','TB'];let i=0;while(n>=1024&&i<u.length-1){n/=1024;i++}return n.toFixed(i>1?1:0)+' '+u[i]};
const count=n=>Number.isFinite(n)?n.toLocaleString('en-US'):'—';
const uptime=v=>{if(!Number.isFinite(v))return '—';const d=Math.floor(v/86400),h=Math.floor(v/3600)%24,m=Math.floor(v/60)%60;return d?d+' d '+h+' h':h?h+' h '+m+' min':m+' min'};

// Charts. A gap (null) ends the line; missing observations are never
// connected or filled in.
let uid=0;
function graph(arrays,colors,big=false,draw=true,opt={}){
  const W=big?620:180,H=big?176:53,values=arrays.flat().filter(x=>x!=null&&Number.isFinite(x));
  if(!values.length)return '<svg class="'+(big?'':'spark')+' empty" viewBox="0 0 '+W+' '+H+'" preserveAspectRatio="none" aria-hidden="true"><path d="M0 '+(H-1)+'h'+W+'" stroke="var(--line)" vector-effect="non-scaling-stroke"/></svg>';
  const max=Math.max(...values),min=Math.min(...values);
  // Small charts keep the prototype's adaptive scale with a floor relative to
  // the value, so normal jitter is not exaggerated into dramatic swings.
  const lo=opt.lo??(big?0:Math.max(0,min-Math.max((max-min)*.52+3,max*.15))),hi=opt.hi??(big?niceTop(max):max+Math.max(3,(max-min)*.12,max*.05));
  let s='';if(big)for(let i=0;i<=4;i++)s+='<path d="M0 '+H*i/4+'h'+W+'" stroke="var(--line)" stroke-width="1" vector-effect="non-scaling-stroke"'+(i<4?' opacity=".55"':'')+'/>';
  arrays.forEach((v,z)=>{let c=colors[z],g='ug'+(++uid);
    s+='<defs><linearGradient id="'+g+'" x1="0" x2="0" y1="0" y2="1"><stop stop-color="'+c+'" stop-opacity="'+(big?.18:.14)+'"/><stop offset="1" stop-color="'+c+'" stop-opacity=".005"/></linearGradient></defs>';
    let path='',first=0,px,py;const n=Math.max(2,v.length);
    v.forEach((a,i)=>{if(a==null||!Number.isFinite(a))return;let x=+(W*i/(n-1)).toFixed(2),y=+((hi-a)/((hi-lo)||1)*H).toFixed(2);if(!path)first=x;if(path){let dx=(x-px)*.31;path+='C'+(px+dx).toFixed(2)+' '+py+' '+(x-dx).toFixed(2)+' '+y+' '+x+' '+y}else path='M'+x+' '+y;px=x;py=y;
      if(v[i+1]==null||!Number.isFinite(v[i+1])){
        if(path.indexOf('C')<0)path+='h.01';
        s+='<path d="'+path+'V'+H+'H'+first+'Z" fill="url(#'+g+')"/><path class="'+(draw?'stroke':'')+'" pathLength="1" d="'+path+'" stroke="'+c+'" stroke-width="'+(big?1.8:1.5)+'" vector-effect="non-scaling-stroke" fill="none" stroke-linecap="round" stroke-linejoin="round"/>';
        // The newest value gets one plain dot; round caps stay round even in
        // a stretched SVG. Small charts end without a mark.
        if(big&&i===v.length-1)s+='<path d="M'+x+' '+y+'h.01" stroke="'+c+'" vector-effect="non-scaling-stroke" stroke-linecap="round" stroke-width="6"/>';
        path=''}})});
  return '<svg class="'+(big?'':'spark')+'" viewBox="0 0 '+W+' '+H+'" preserveAspectRatio="none" aria-hidden="true">'+s+'</svg>';
}
function niceTop(max){if(!(max>0))return 1;const step=max>100?20:max>10?5:max>1?1:max>.1?.1:.01;return Math.ceil(max*1.12/step)*step||step}
const plots={};
// Labels for the top and middle grid lines, on the same scale as graph().
function yAxis(sets,unit,opt){const v=sets.flat().filter(Number.isFinite);if(!v.length)return '';const hi=opt.hi??niceTop(Math.max(...v)),lo=opt.lo??0;
  const f=x=>opt.fmt?opt.fmt(x):String(+x.toFixed(Math.abs(x)>=20?0:Math.abs(x)>=1?1:2));return '<div class="yax" aria-hidden="true"><span>'+esc(f(hi))+' '+esc(unit)+'</span><span>'+esc(f((hi+lo)/2))+'</span></div>'}
const zone=()=>tz();
function time(n=Date.now(),date=false,sec=false){try{return new Intl.DateTimeFormat('en-GB',{timeZone:tz(),hour:'2-digit',minute:'2-digit',...(sec?{second:'2-digit'}:{}),...(date?{day:'2-digit',month:'short'}:{})}).format(n)}catch{return new Date(n).toLocaleTimeString()}}
// Big inspectable chart. times[i] is the timestamp of sets[*][i]; marks are
// {from,to} incident windows shown as red bands.
function plot(key,sets,times,unit,opt={}){
  // Detail views can have hours of empty history before a new node's
  // first report. Keep internal gaps, trailing downtime and incident bands.
  let note='';
  if(!opt.marks?.length){
    const first=times.findIndex((_,i)=>sets.some(a=>Number.isFinite(a[i])));
    if(first>times.length*.12){
      const offset=Math.min(first,Math.max(0,times.length-8));
      if(offset){
        times=times.slice(offset);sets=sets.map(a=>a.slice(offset));
        note='<small class="plotNote">First sample · '+esc(time(times[first-offset],true))+'</small>';
      }
    }
  }
  const colors=opt.colors||['var(--chart)','var(--blue)'];plots[key]={sets,times,unit,fmt:opt.fmt,labels:opt.labels};
  const end=times.at(-1)??Date.now(),start=times[0]??end,span=Math.max(1,end-start);
  const marks=(opt.marks||[]).filter(m=>(m.to??end)>=start&&m.from<=end).map(m=>'<div class="pmark" data-l="'+Math.max(0,(m.from-start)/span)+'" data-w="'+Math.max(.004,(Math.min(m.to??end,end)-Math.max(m.from,start))/span)+'" title="'+esc(m.label||'Incident')+'"></div>').join('');
  // Striped bands where no sample exists between the first and last real
  // one: a gap stays visible as a gap, never drawn as a line or zero.
  const has=i=>sets.some(a=>Number.isFinite(a[i]));let first=-1,last=-1;for(let i=0;i<times.length;i++)if(has(i)){if(first<0)first=i;last=i}
  let gaps='';const step=times.length>1?(times[1]-times[0]):0;
  for(let i=first+1;first>=0&&i<last;i++){if(has(i))continue;let j=i;while(j<last&&!has(j))j++;const a=times[i-1],b=times[j];if(!(opt.marks||[]).some(m=>m.from<=times[i]&&(m.to??end)>=times[j-1]))gaps+='<div class="gapband" data-l="'+Math.max(0,(a-start)/span)+'" data-w="'+Math.max(.004,(b-a)/span)+'" title="No data '+esc(time(times[i],false))+' – '+esc(time(times[j-1]+step,false))+'"></div>';i=j}
  return note+'<div class="plotwrap"><div class="plot" tabindex="0" role="img" aria-label="'+esc(opt.label||'Chart')+'. Inspect with left and right arrows" data-plot="'+key+'">'+graph(sets,colors,true,opt.draw!==false,opt)+yAxis(sets,unit,opt)+gaps+marks+'<div class="overlay"></div></div></div><div class="scale">'+[0,1,2,3,4].map(i=>{let t=start+span*i/4;return '<span>'+(span>=36*36e5?new Intl.DateTimeFormat('en-GB',{day:'numeric',month:'short',timeZone:tz()}).format(t):time(t,span>=23*36e5&&(i===0||i===4),span<300000))+'</span>'}).join('')+'</div>';
}
function inspect(el,p){
  const P=plots[el.dataset.plot];if(!P)return;p=Math.max(0,Math.min(p,1));const {sets,times,unit,fmt,labels}=P,n=sets[0].length;if(!n)return;
  const j=Math.round(p*(n-1)),f=v=>v==null||!Number.isFinite(v)?'No data':(fmt?fmt(v):(Math.abs(v)>=100?Math.round(v):+v.toFixed(v>=10?1:2)))+' '+unit;
  el.dataset.pos=p;const ov=el.querySelector('.overlay');
  ov.innerHTML='<div class="guide"></div><div class="bubble"><small>'+(times[j]!=null?time(times[j],true):'—')+'</small>'+sets.map((a,i)=>'<div class="'+(i?'tblue':'tgold')+'">'+(labels?labels[i]+' ':sets.length===1?'':i?'↑ ':'↓ ')+f(a[j])+'</div>').join('')+'</div>';
  ov.firstChild.style.left=100*j/Math.max(1,n-1)+'%';ov.lastChild.style.left=Math.max(0,Math.min(el.clientWidth-145,j/Math.max(1,n-1)*el.clientWidth-70))+'px';
}

// Stored history → evenly spaced buckets; a missing bucket is null (a gap),
// never interpolated. fields: property names or functions of a point.
function dense(d,fields){const sets=fields.map(()=>[]),times=[];if(!d||!d.step_ms)return {times,sets};const m=new Map((d.points||[]).map(p=>[p.t,p]));
  const phase=(d.points?.[0]?.t??0)%d.step_ms; // some histories start their buckets at the range, not at the clock
  for(let t=Math.floor((d.from_ms-phase)/d.step_ms)*d.step_ms+phase;t<=d.to_ms;t+=d.step_ms){times.push(t);const p=m.get(t);fields.forEach((f,i)=>{const v=p?(typeof f==='function'?f(p):p[f]):null;sets[i].push(Number.isFinite(v)?v:null)})}return {times,sets}}
// Contiguous buckets matching bad(p) → incident bands for plot().
function bands(d,bad,label){const out=[];let cur=null;for(const p of (d?.points||[])){if(bad(p)){if(cur&&p.t-cur.to<=d.step_ms)cur.to=p.t+d.step_ms;else{cur={from:p.t,to:p.t+d.step_ms,label};out.push(cur)}}}return out}
const RANGES=['6H','12H','24H','7D','30D'];
// Apply data-driven geometry with CSSOM (no inline style attributes).
function hydrate(root=document){
  for(const m of root.querySelectorAll('.pmark[data-l],.gapband[data-l]')){m.style.left=100*m.dataset.l+'%';m.style.width=100*m.dataset.w+'%';m.removeAttribute('data-l')}
}
document.addEventListener('keydown',e=>{let el=e.target.closest?.('.plot');if(el&&['ArrowRight','ArrowLeft'].includes(e.key)){e.preventDefault();inspect(el,+(el.dataset.pos||.5)+(e.key==='ArrowRight'?.02:-.02))}if(el&&e.key==='Escape')el.querySelector('.overlay').innerHTML=''});
document.addEventListener('pointerdown',e=>{const el=e.target.closest('.plot');if(el){inspect(el,(e.clientX-el.getBoundingClientRect().left)/el.clientWidth)}else document.querySelectorAll('.plot .overlay').forEach(x=>x.innerHTML='')});
document.addEventListener('pointermove',e=>{const el=e.target.closest('.plot');if(el&&(e.buttons||e.pointerType==='mouse'))inspect(el,(e.clientX-el.getBoundingClientRect().left)/el.clientWidth)});
document.addEventListener('pointerout',e=>{if(e.pointerType==='mouse'){const el=e.target.closest('.plot');if(el&&!el.contains(e.relatedTarget)){const o=el.querySelector('.overlay');if(o)o.innerHTML=''}}});
const inspecting=()=>!!document.querySelector('.plot .guide');
return {ic,logo,brand,esc,cc,plain,flag,flagOf,btn,sq,chip,title,tabs,row,stack,box,rows,stats,setting,toggle,back,note,empty,menu,table,where,hint,words,flow,problem,graph,plot,inspect,dense,bands,RANGES,hydrate,time,zone,tz,setTz,span,ago,ms,pct,mbps,bytes,count,uptime,api,get,inspecting};
})();
