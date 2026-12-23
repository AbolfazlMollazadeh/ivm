"use strict";
// Shared by every page: icons, small components, the compact table, charts,
// times and the API client. No inline style attributes (CSP): sizes and
// positions that depend on data are applied with CSSOM.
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

// Small components (prototype markup).
const attrs=a=>a?' '+a:'';
const btn=(a,t,i='',cl='')=>'<button type="button" class="btn '+cl+'"'+attrs(a)+'>'+ic(i)+t+'</button>';
const sq=(a,i,t)=>'<button type="button" class="btn square" title="'+t+'" aria-label="'+t+'"'+attrs(a)+'>'+ic(i)+'</button>';
const chip=(t,c='mint',bg='')=>'<span class="chip '+c+' '+bg+'"><i class="point"></i>'+t+'</span>';
const tabs=(a,v,attr)=>'<div class="tabs" role="group">'+a.map(x=>{const val=typeof x==='string'?x:x[0],lab=typeof x==='string'?x:x[1];return '<button type="button" '+attr(val)+' aria-pressed="'+(v===val)+'" class="'+(v===val?'active':'')+'">'+lab+'</button>'}).join('')+'</div>';
function row(h,icon,t,sub,v='',extra='',lead=''){return '<a class="row" href="#'+h+'">'+lead+(icon?'<span class="mark">'+ic(icon)+'</span>':'')+'<span class="grow"><b class="clip">'+t+'</b>'+(sub?'<small class="clip">'+sub+'</small>':'')+'</span>'+extra+v+ic('next')+'</a>'}
const box=(html,cl='')=>'<section class="card pad '+cl+'">'+html+'</section>',rows=html=>'<div class="rows">'+html+'</div>';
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
  measured:['Measured','How much of this time IVM really has results for. The rest is not counted as good or bad.'],
  loss:['Packet loss','Data travels in small pieces called packets. Loss is the share that never arrives. Even 2% can make calls stutter and downloads slow.',/packet loss|lost packets|packets? (?:get )?lost/i],
  p95:['95% of checks','95 of 100 checks were at least this fast. A few very slow answers do not change it, unlike the highest value.'],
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
  ping:['Ping','A small message that asks a server to answer. Some servers ignore it on purpose. Loss is the share of messages without an answer.'],
  ttl:['Hop','One router between two servers. A hop that does not answer is normal; only loss that continues to the destination matters.'],
  monitor:['Monitor','Something IVM checks for you again and again, such as a website or a server.'],
  source:['Source','The server that runs the checks: this one, or a node you connected. The same destination can work from one source and fail from another.'],
  mother:['Mother server','The server IVM and this dashboard run on. Nodes are other servers that report to it.'],
  token:['API token','A long password that a program uses instead of your own. You create it in the settings of the panel.'],
};
// What an incident is about: a node by its name, everything else with the
// server that measured it.
const where=i=>i.rule?.startsWith('agent_')&&i.source?i.source:i.resource+(i.source?', checked from '+i.source:'');
const hint=k=>'<button type="button" class="hint" data-word="'+k+'" aria-label="What is this? '+esc(WORDS[k][0])+'"></button>';
const known=k=>!!WORDS[k];
const words=text=>{const l=Object.values(WORDS).filter(w=>w[2]?.test(text));return l.length?'<h3>Words used here</h3><dl class="words">'+l.map(w=>'<dt>'+esc(w[0])+'</dt><dd>'+esc(w[1])+'</dd>').join('')+'</dl>':''};
let tip=null,tipOf='',tipAt=null;
function untip(){tip?.remove();tip=null;tipOf=''}
document.addEventListener('click',e=>{const b=e.target.closest?.('[data-word]'),k=b?.dataset.word,again=tipOf===k;
  if(tip&&!tip.contains(e.target))untip();if(!b)return;e.preventDefault();e.stopPropagation();if(again)return;
  const w=WORDS[k];tipOf=k;tip=document.createElement('div');tip.className='tip';tip.setAttribute('role','status');
  tip.innerHTML='<b>'+esc(w[0])+'</b>'+(Array.isArray(w[1])?w[1].map(x=>{const i=x.indexOf(':');return '<p><b>'+esc(x.slice(0,i))+'</b>'+esc(x.slice(i))+'</p>'}).join(''):'<p>'+esc(w[1])+'</p>');
  (b.closest('dialog')||document.body).append(tip);const r=b.getBoundingClientRect();tipAt=[b,r.top];const W=document.documentElement.clientWidth,h=tip.offsetHeight;
  tip.style.left=Math.max(10,Math.min(W-tip.offsetWidth-10,r.left-20))+'px';tip.style.top=(r.bottom+h+12>innerHeight&&r.top>h+12?r.top-h-6:Math.min(r.bottom+6,Math.max(8,innerHeight-h-8)))+'px'},true);
document.addEventListener('keydown',e=>{if(tip&&e.key==='Escape'){e.preventDefault();e.stopPropagation();untip()}},true);
// The last event of a scroll that ended before the click must not close it.
addEventListener('scroll',()=>{if(tip&&Math.abs(tipAt[0].getBoundingClientRect().top-tipAt[1])>4)untip()},true);addEventListener('hashchange',untip);
// Progress of something that takes a few steps: each step is marked only
// when the server has confirmed it.
function flow(host,t){
  host.innerHTML='<div class="flow" role="status"><b>'+t+'</b><ol class="steps"></ol><div class="lines"></div></div>';
  const el=host.firstElementChild,ol=el.querySelector('ol'),end=(state,t,lines=[])=>{el.dataset.state=state;el.firstElementChild.innerHTML=t;el.lastElementChild.innerHTML=lines.filter(Boolean).map(x=>'<p>'+x+'</p>').join('');for(const li of ol.querySelectorAll('.run'))li.className=state;return f};
  const f={el,step(t,ok){let li=[...ol.children].find(x=>x.dataset.t===t);if(!li){li=document.createElement('li');li.dataset.t=t;li.textContent=t;ol.append(li)}li.className=ok===true?'ok':ok===false?'bad':'run';return f},ok:(t,l)=>end('ok',t,l),fail:(t,l)=>end('bad',t,l)};return f}
const problem=(t,title='')=>t?'<span class="prob clip" title="'+esc(title||t)+'">'+esc(t)+'</span>':'—';

// ---- API ---------------------------------------------------------------------
let csrf='';
async function api(method,path,body,signal){
  const h={Accept:'application/json'},f=(p,o)=>fetch(p,{credentials:'same-origin',cache:'no-store',...(o.method&&o.method!=='GET'?{}:{signal:signal?AbortSignal.any?.([signal,AbortSignal.timeout(20000)])||signal:AbortSignal.timeout(15000)}),...o});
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
async function get(path,signal){const r=await api('GET',path,undefined,signal);if(!r.ok||r.bad)throw Object.assign(new Error(r.body.error||'HTTP '+r.status),{status:r.status});return r.body}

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

// ---- charts --------------------------------------------------------------------
// One renderer for every chart. A null is a missing measurement: the line
// ends there and the time is shaded; nothing is connected or filled in.
// g: {from,step,n} or {t:[times]}; S: [{n:name,v:[…],max:[…]}].
function niceTop(max){if(!(max>0))return 1;const step=max>100?20:max>10?5:max>1?1:max>.1?.1:.01;return Math.ceil(max*1.12/step)*step||step}
const plots={},fin=Number.isFinite;
const num=v=>{const a=Math.abs(v);return String(a>=100?Math.round(v):+v.toFixed(a&&a<1?2:1))};
const val=(v,u)=>fin(v)?(u==='ms'?ms(v):num(v)+(u==='%'?'%':u?' '+u:'')):'No data';
const zone=()=>tz();
function time(n=Date.now(),date=false,sec=false){try{return new Intl.DateTimeFormat('en-GB',{timeZone:tz(),hour:'2-digit',minute:'2-digit',...(sec?{second:'2-digit'}:{}),...(date?{day:'2-digit',month:'short'}:{})}).format(n)}catch{return new Date(n).toLocaleTimeString()}}
function chart(key,g,S,o={}){
  const at=g.t?i=>g.t[i]:i=>g.from+i*g.step,n0=g.t?g.t.length:g.n,has=i=>S.some(s=>fin(s.v[i])),u=o.unit||'';
  let a=0,b=n0-1;while(a<n0&&!has(a))a++;const first=a;
  if(a>=n0&&!o.marks?.length)return '<p class="mnone">'+(o.none||'Nothing was measured in this range.')+'</p>';
  // Time before the first sample is said in words, not drawn as empty space.
  a=o.marks?.length||a<=n0*.12?0:Math.max(0,Math.min(a,n0-8));if(o.stop)while(b>a&&!has(b))b--;
  const n=b-a+1,t0=at(a),t1=at(b),x=t=>+Math.max(0,Math.min(n-1,(t-t0)/Math.max(1,t1-t0)*(n-1))).toFixed(2);S=S.map(s=>({...s,v:s.v.slice(a,b+1),max:s.max?.slice(a,b+1)}));
  const all=S.flatMap(s=>s.max?[...s.v,...s.max]:s.v).filter(fin),lo=o.lo??0,hi=o.hi??niceTop(Math.max(0,...all)),y=v=>+((hi-Math.max(lo,Math.min(hi,v)))/((hi-lo)||1)*100).toFixed(1);
  const W=Math.max(1,n-1),band=(l,c)=>l.length?'<path class="'+c+'" d="'+l.map(([p,q])=>'M'+p+' 0H'+Math.max(q,p+W*.004)+'V100H'+p+'z').join('')+'"/>':'';
  const marks=(o.marks||[]).filter(m=>(m.to??t1)>=t0&&m.from<=t1),gaps=[],ok=i=>S.some(s=>fin(s.v[i]));
  for(let i=Math.max(0,first-a);i<n;i++)if(!ok(i)){let j=i;while(j<n&&!ok(j))j++;if(!marks.some(m=>m.from<=at(a+i)&&(m.to??t1)>=at(a+j-1)))gaps.push([Math.max(0,i-1),Math.min(W,j)]);i=j}
  let svg='<path class="grid" d="M0 0H'+W+(o.small?'':'M0 50H'+W)+'M0 100H'+W+'"/>'+band(gaps,'gapband')+band(marks.map(m=>[x(m.from),x(m.to??t1)]),'pmark');
  S.forEach((s,z)=>{let line='',area='',peak='';for(let i=0;i<n;i++){if(!fin(s.v[i]))continue;let j=i,l='',up='';while(j<n&&fin(s.v[j])){l+=(j>i?' ':'')+j+' '+y(s.v[j]);if(s.max)up=j+' '+y(fin(s.max[j])?s.max[j]:s.v[j])+' '+up;j++}
      line+='M'+l+(j-i===1?'h.01':'');if(!z&&j-i>1)area+='M'+i+' 100L'+l+'V100z';if(up&&j-i>1)peak+='M'+l+'L'+up+'z';i=j}
    svg+=(area?'<path class="area" d="'+area+'"/>':'')+(peak?'<path class="peak p'+z+'" d="'+peak+'"/>':'')+'<path class="line s'+(s.c??z)+'" d="'+line+'"/>'});
  plots[key]={S,n,at:i=>at(a+i),u,marks};
  const v0=S[0].v.filter(fin),span=t1-t0,when=(t,i)=>span>=36*36e5?new Intl.DateTimeFormat('en-GB',{day:'numeric',month:'short',timeZone:tz()}).format(t):time(t,span>=23*36e5&&!i,span<3e5),k=o.ticks||5;
  const note=o.small?'':[first-a>0||a>0?'Recorded since '+time(at(first),true)+', so this is only part of the range.':'',o.note].filter(Boolean).join(' ');
  return '<div class="plot'+(o.small?' small':o.tall?' tall':'')+'" tabindex="0" role="img" aria-label="'+esc((o.label||'Chart')+'. '+(v0.length?S.map(s=>{const w=s.v.filter(fin);return w.length?(S.length>1?s.n+': ':'')+'last '+val(w.at(-1),u)+', lowest '+val(Math.min(...w),u)+', highest '+val(Math.max(...w,...(s.max||[]).filter(fin)),u):''}).filter(Boolean).join('. '):'No values')+'. Arrow keys read single values.')+'" data-plot="'+key+'"><svg viewBox="0 0 '+W+' 100" preserveAspectRatio="none" aria-hidden="true">'+svg+'</svg>'
    +(o.small?'':'<div class="yax" aria-hidden="true"><span>'+esc(val(hi,u))+'</span><span>'+esc(val((hi+lo)/2,u))+'</span><span>'+esc(lo||u==='%'?val(lo,u):'0')+'</span></div>')+'<div class="overlay" aria-live="polite"></div></div><div class="scale" aria-hidden="true">'+Array.from({length:k},(_,i)=>'<span>'+when(t0+span*i/(k-1),i)+'</span>').join('')+'</div>'+(note?'<small class="plotNote">'+esc(note)+'</small>':'');
}
const legend=S=>'<div class="legend">'+S.map((s,i)=>'<span><i class="key s'+(s.c??i)+'"></i>'+s.n+(s.h?hint(s.h):'')+'</span>').join('')+'</div>';
const facts=a=>'<dl class="cstats">'+a.filter(x=>x&&x[1]!=null).map(([k,v])=>'<div><dt>'+k+'</dt><dd>'+v+'</dd></div>').join('')+'</dl>';
// A chart in its own card.
const pane=(t,body,right='',at='')=>'<section class="card pad pane"'+(at?' '+at:'')+'><div class="between wrap"><h2>'+t+'</h2>'+right+'</div>'+body+'</section>';
// Shares of a whole: [label, count, class, link]. Always with exact counts.
function donut(L,big,sub){
  const total=L.reduce((a,x)=>a+x[1],0),on=L.filter(x=>x[1]);let p=0;const gap=on.length>1?1.2:0;
  return '<div class="donut"><svg viewBox="0 0 42 42" role="img" aria-label="'+esc(on.map(x=>x[0]+' '+x[1]).join(', '))+' of '+total+'">'+(total?on.map(x=>{const w=x[1]/total*100,s='<circle class="'+x[2]+'" cx="21" cy="21" r="17.5" pathLength="100" stroke-dasharray="'+Math.max(.6,w-gap).toFixed(2)+' 100" stroke-dashoffset="'+(-p).toFixed(2)+'"/>';p+=w;return s}).join(''):'<circle class="d-off" cx="21" cy="21" r="17.5"/>')+'<text x="21" y="21.5">'+big+'</text><text class="t2" x="21" y="26.5">'+esc(sub)+'</text></svg><ul>'
    +L.map(x=>'<li'+(x[1]?'':' class="zero"')+'><i class="key '+x[2]+'"></i>'+x[0]+'<b>'+count(x[1])+'</b></li>').join('')+'</ul></div>'}
function inspect(el,p){
  const P=plots[el.dataset.plot];if(!P?.n)return;p=Math.max(0,Math.min(p,1));const j=Math.round(p*(P.n-1)),t=P.at(j),m=P.marks.find(m=>m.from<=t+1&&(m.to??1/0)>=t);
  el.dataset.pos=p;const ov=el.querySelector('.overlay'),w=Math.min(190,el.clientWidth);
  ov.innerHTML='<div class="guide"></div><div class="bubble"><small>'+time(t,true)+'</small>'+P.S.map((s,i)=>'<div><i class="key s'+(s.c??i)+'"></i>'+s.n+' <b>'+val(s.v[j],P.u)+'</b>'+(s.max&&fin(s.max[j])&&s.max[j]>s.v[j]?'<small>peak '+val(s.max[j],P.u)+'</small>':'')+'</div>').join('')+(m?'<div class="bad">'+esc(m.label)+'</div>':'')+'</div>';
  const q=j/Math.max(1,P.n-1);ov.firstChild.style.left=100*q+'%';ov.lastChild.style.width=w+'px';ov.lastChild.style.left=Math.max(0,Math.min(el.clientWidth-w,q*el.clientWidth-w/2))+'px';
}
// Stored history → an even grid; a missing bucket is null, never a guess.
// fields: property names or functions of a point.
function dense(d,fields){const c=fields.map(()=>[]),t=[];if(!d?.step_ms)return {g:{t},c};const m=new Map((d.points||[]).map(p=>[p.t,p]));
  const phase=(d.points?.[0]?.t??0)%d.step_ms; // some histories start their buckets at the range, not at the clock
  for(let x=Math.floor((d.from_ms-phase)/d.step_ms)*d.step_ms+phase;x<=d.to_ms;x+=d.step_ms){t.push(x);const p=m.get(x);fields.forEach((f,i)=>{const v=p?(typeof f==='function'?f(p):p[f]):null;c[i].push(fin(v)?v:null)})}return {g:{t},c}}
// Steps of a grid where bad(k) holds → marks for chart().
function bands(g,bad,label){const out=[];for(let k=0;k<g.n;k++)if(bad(k)){const f=g.from+k*g.step,l=out.at(-1);if(l?.to===f)l.to+=g.step;else out.push({from:f,to:f+g.step,label})}return out}

// One range for all pages, remembered in this browser.
const RANGES=['1H','6H','24H','7D','30D'],HOURS={'1H':1,'6H':6,'24H':24,'7D':168,'30D':720};
const pref=(k,d)=>{try{return localStorage.getItem('ivm-'+k)??d}catch{return d}},setPref=(k,v)=>{try{localStorage.setItem('ivm-'+k,v)}catch{}};
let range=pref('range','24H');if(!HOURS[range])range='24H';
const ranges=()=>tabs(RANGES,range,v=>'data-range="'+v+'"');
// History of charts, one request for all charts of a page. It is asked for
// again only when a new step can exist; the last few answers are kept.
const kept=new Map();let flight=new AbortController();
const cancel=()=>{flight.abort();flight=new AbortController()};
const query=o=>'range='+range.toLowerCase()+Object.entries(o).filter(x=>x[1]!=null&&x[1]!=='').map(([k,v])=>'&'+k+'='+encodeURIComponent(v)).join('');
const stored=o=>kept.get(query(o))||{};
async function history(o){
  const q=query(o),e=kept.get(q)||{};if(e.next>Date.now())return e;if(e.wait)return e.wait;
  const sig=flight.signal;e.wait=(async()=>{
    try{const v=await get('api/v1/charts?'+q,sig),st=Math.min(...Object.values(v).map(x=>x?.step||1/0));Object.assign(e,{v,at:Date.now(),lost:false,next:Date.now()+Math.max(6e4,Math.min(st,6e5))-1500})}
    catch(x){if(sig.aborted)return e;Object.assign(e,{lost:true,gone:x.status===404,next:Date.now()+14e3})}
    finally{e.wait=null}
    return e})();
  kept.delete(q);kept.set(q,e);if(kept.size>8)kept.delete(kept.keys().next().value);return e.wait}
// What to show instead of a chart while there is none.
const pending=e=>e.v?'':e.lost?'<p class="mnone">History could not be loaded. This page retries by itself.</p>':'<div class="skel plotskel" aria-busy="true"></div>';
const older=e=>e.v&&e.lost?'<small class="warnline">Could not be refreshed. Drawn from data of '+ago(e.at)+'.</small>':'';
// The charts of a server: this one or a node. stop: end at the last sample.
function resources(e,key,{stop,extra=''}={}){
  const wait=pending(e);if(wait)return wait;const h=e.v[key],o={stop,ticks:3},no=c=>!h[c]?.some(fin);
  const last=c=>{const v=(h[c]||[]).filter(fin);return v.at(-1)},top=c=>{const v=[...(h[c]||[]),...(h[c+'_max']||[])].filter(fin);return v.length?Math.max(...v):null};
  const one=(t,c,u,x={})=>pane(t,no(c)?'<p class="mnone">'+(x.none||'Nothing was measured in this range.')+'</p>':chart(key+c,h,[{n:t,v:h[c],max:h[c+'_max']}],{...o,unit:u,label:t,...x}),'<span class="now">'+(no(c)?'':(stop?'last ':'')+'<b>'+val(last(c),u)+'</b> · highest '+val(top(c),u))+'</span>','data-pane="'+c+'"');
  const two=(t,a,b,na,nb,u,none)=>{const S=[{n:na,v:h[a]||[]},{n:nb,v:h[b]||[]}];return pane(t,no(a)&&no(b)?'<p class="mnone">'+none+'</p>':chart(key+a,h,S.map(s=>s.v.length?s:{...s,v:Array(h.n).fill(null)}),{...o,unit:u,label:t}),no(a)&&no(b)?'':legend(S),'data-pane="'+a+'"')};
  return older(e)+'<div class="panes">'+one('CPU','cpu','%',{lo:0,hi:100})+one('Memory','mem','%',{lo:0,hi:100})+two('Network','rx','tx','Received','Sent','Mbps','No network speed was measured in this range.')+one('Disk space in use','disk','%',{lo:0,hi:100})+two('Disk activity','read','write','Read','Written','MB/s','This server does not report disk activity.')+extra+'</div>'}
document.addEventListener('keydown',e=>{let el=e.target.closest?.('.plot');if(el&&['ArrowRight','ArrowLeft'].includes(e.key)){e.preventDefault();const s=1/Math.max(1,(plots[el.dataset.plot]?.n||50)-1);inspect(el,+(el.dataset.pos||.5)+(e.key==='ArrowRight'?1:-1)*Math.max(s,.01))}if(el&&e.key==='Escape')el.querySelector('.overlay').innerHTML=''});
const over=e=>e.target.closest?.('.plot'),point=(el,e)=>{const r=el.getBoundingClientRect();inspect(el,(e.clientX-r.left)/r.width)};
document.addEventListener('pointerdown',e=>{const el=over(e);if(el)point(el,e);else for(const x of document.querySelectorAll('.plot .overlay'))x.innerHTML=''});
document.addEventListener('pointermove',e=>{const el=over(e);if(el&&(e.buttons||e.pointerType==='mouse'))point(el,e)});
document.addEventListener('pointerout',e=>{if(e.pointerType==='mouse'){const el=over(e);if(el&&!el.contains(e.relatedTarget))el.querySelector('.overlay').innerHTML=''}});
const inspecting=()=>!!document.querySelector('.plot .guide');
return {ic,logo,brand,esc,cc,plain,flag,btn,sq,chip,tabs,row,box,stats,setting,toggle,back,note,empty,menu,table,where,hint,known,words,flow,problem,chart,legend,facts,pane,donut,inspect,dense,bands,ranges,range:()=>range,hours:()=>HOURS[range],setRange:v=>{if(HOURS[v]){range=v;setPref('range',v);cancel()}},pref,setPref,cancel,stored,history,pending,older,resources,val,time,zone,tz,setTz,span,ago,ms,pct,mbps,bytes,count,uptime,api,get,inspecting};
})();
