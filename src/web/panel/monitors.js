"use strict";
// Network monitors of all protocol types: the list by source, the add and
// edit form, manual tests and the troubleshooting page of one monitor.
// Monitors are destinations the operator adds; IVM never scans or discovers
// targets by itself. Every value and event shown is a stored result.
(()=>{
const U=window.UI,by=id=>document.getElementById(id),esc=U.esc,ic=U.ic;
const I=window.IVMInsight,PROTO=I.PROTO;
// How each type is entered: a URL with this scheme, or host and port.
const SCHEME={http:'http',https:'https',http2:'https',http3:'https',doh:'https',websocket:'wss'},HOSTPORT=['tcp','udp','tls','quic','dot','doq','ntp','ssh','stun'];
const CERT=['https','http2','http3','websocket','tls','quic','doh','dot','doq'],LOOKUP=['dns','doh','dot','doq'],SAMPLES=['icmp','udp','ntp','stun','websocket'];
const GROUP={international:'International',domestic:'Domestic',custom:'Custom'};
// Display-only examples (documentation addresses). Never submitted.
const EX={icmp:'192.0.2.10',tcp:'example.com',udp:'echo.example.com',dns:'example.com',http:'http://example.com/health',https:'https://example.com/health',tls:'example.com',quic:'example.com',http2:'https://example.com/',http3:'https://example.com/',websocket:'wss://example.com/socket',doh:'https://dns.example.com/dns-query',dot:'dns.example.com',doq:'dns.example.com',ntp:'time.example.com',ssh:'server.example.com',stun:'stun.example.com'};
const LABEL=p=>p==='icmp'?'IP address or domain':p==='dns'?'Name to query':SCHEME[p]?'URL':'Host';
const HINT={icmp:'Measures latency, loss and jitter with ping.',tcp:'Opens a TCP connection; no data is sent unless you add some.',udp:'Sends one small request. Only a validated reply counts, so the destination must run a reply service.',dns:'Asks the resolver for the name and checks that it answers.',http:'Requests the URL and checks the response.',https:'Requests the URL over verified HTTPS and checks the response.',
  tls:'Completes a TLS handshake and checks the certificate and its expiry.',quic:'Completes a QUIC handshake over UDP and checks the certificate.',http2:'Requests the URL and requires HTTP/2.',http3:'Requests the URL over HTTP/3 (QUIC).',websocket:'Opens a WebSocket and measures ping and pong.',doh:'Asks a resolver over HTTPS.',dot:'Asks a resolver over TLS, port 853.',doq:'Asks a resolver over QUIC, port 853.',ntp:'Asks a time server and compares the clock of the source.',ssh:'Reads the server’s SSH greeting. It never signs in.',stun:'Asks a STUN server for the public address of the source.'};
const DEFPORT={http:80,https:443,http2:443,http3:443,websocket:443,doh:443,tls:443,quic:443,dot:853,doq:853,ntp:123,ssh:22,stun:3478};
// Presets only fill the form; nothing is sent until the monitor is added.
const PRESET={Google:{icmp:'8.8.8.8',tcp:['www.google.com',443],udp:['8.8.8.8',53],dns:'www.google.com',http:'http://www.google.com/',https:'https://www.google.com/',tls:['www.google.com',443],quic:['www.google.com',443],http2:'https://www.google.com/',http3:'https://www.google.com/',doh:'https://dns.google/dns-query',dot:['dns.google',853],ntp:['time.google.com',123],stun:['stun.l.google.com',19302],resolver:'8.8.8.8'},
  Cloudflare:{icmp:'1.1.1.1',tcp:['www.cloudflare.com',443],udp:['1.1.1.1',53],dns:'www.cloudflare.com',http:'http://www.cloudflare.com/',https:'https://www.cloudflare.com/',tls:['www.cloudflare.com',443],quic:['cloudflare-quic.com',443],http2:'https://www.cloudflare.com/',http3:'https://cloudflare-quic.com/',doh:'https://cloudflare-dns.com/dns-query',dot:['one.one.one.one',853],ntp:['time.cloudflare.com',123],stun:['stun.cloudflare.com',3478],resolver:'1.1.1.1'},
  Quad9:{icmp:'9.9.9.9',udp:['9.9.9.9',53],dns:'example.com',doh:'https://dns.quad9.net/dns-query',dot:['dns.quad9.net',853],resolver:'9.9.9.9'}};
let csrf='',timer=0,list=null,failed=false,running=false,agents=[],range='24H',family='',seq=0,moreEvents=false;
const none={q:'',protocol:'',source:'',state:'',group:''};let filter={...none},showFilters=false;

async function token(){if(csrf)return csrf;const r=await fetch('api/v1/session',{credentials:'same-origin',cache:'no-store'});if(r.status===401){document.dispatchEvent(new CustomEvent('ivm-session-expired'));throw new Error('signed out')}csrf=(await r.json()).csrf||'';return csrf}
async function api(method,path,body){
  const h={'Accept':'application/json'};
  if(method!=='GET'){h['X-CSRF-Token']=await token();h['Content-Type']='application/json'}
  const r=await fetch(path,{method,headers:h,credentials:'same-origin',cache:'no-store',body:body?JSON.stringify(body):undefined});
  if(r.status===401){document.dispatchEvent(new CustomEvent('ivm-session-expired'));throw new Error('signed out')}
  let j={};try{j=await r.json()}catch{}
  return {status:r.status,body:j};
}
const sub=()=>{const [p,x]=location.hash.slice(1).split('?')[0].split('/');return p==='network'&&/^\d+$/.test(x||'')?+x:null};
const root=()=>by('netMonitors');
const reduced=()=>window.IVMFx?.reduced?.();

// ---- wording ----------------------------------------------------------------
const ago=v=>{if(!v)return 'never';const s=Math.max(0,Math.round((Date.now()-v)/1000));return s<60?s+' s ago':s<3600?Math.round(s/60)+' min ago':s<172800?Math.round(s/3600)+' h ago':Math.round(s/86400)+' d ago'};
const span=s=>s<60?s+' s':s<3600?Math.round(s/60)+' min':s<172800?Math.round(s/3600)+' h':Math.round(s/86400)+' d';
const lat=r=>r?.rtt_avg_ms??r?.latency_ms;
const ms=v=>v==null?'—':v<1?'<1 ms':(v<10?v.toFixed(1):Math.round(v))+' ms';
const pct=v=>v==null?'—':(v===100||v===0?v:v.toFixed(v>=99.95||v<.05?2:1))+'%';
const loss=(s,r)=>s?Math.round((1-(r||0)/s)*1000)/10:null;
const dest=t=>{const [n,r]=String(t.host).split('@');if(SCHEME[t.protocol]){const v6=t.host.includes(':');return (t.options?.plain?'ws':SCHEME[t.protocol])+'://'+(v6?'['+t.host+']':t.host)+(t.port&&t.port!==DEFPORT[t.protocol]?':'+t.port:'')+(t.path||'/')}
  return t.protocol==='dns'?n+(r?' via '+r:''):t.port?(n.includes(':')?'['+n+']':n)+':'+t.port:n};
const srcName=x=>x.source?.kind==='node'?x.source.name||'Removed node':'Mother server';
// What a stored reason means, in one short title and one sentence.
const WHY={
  timeout:['Timed out','No answer arrived within the timeout. The destination may be down, or something on the path drops the traffic.'],
  refused:['Connection refused','The host answered but nothing accepts connections on this port. Check that the service is running.'],
  unreachable:['Unreachable','The network reported that there is no route to the destination.'],
  dns_failure:['DNS failure','The name could not be resolved, so no connection was tried.'],
  dns_timeout:['DNS timed out','The resolver did not answer in time, so no connection was tried.'],
  no_replies:['No ping replies','No echo reply came back. Some hosts and firewalls ignore ping.'],
  no_response:['No reply','The request was sent, but no reply came back.'],
  no_answer:['No DNS answer','The resolver answered without an address for this name and record type.'],
  nxdomain:['Name does not exist','The resolver says this name does not exist.'],
  unexpected_answer:['Unexpected answer','A reply arrived but did not match what this monitor expects.'],
  malformed_response:['Unreadable reply','A reply arrived that does not follow the protocol.'],
  unexpected_status:['Unexpected HTTP status','The server answered with a different status code than expected.'],
  marker_missing:['Expected text missing','The page loaded but did not contain the expected text.'],
  read_failed:['Connection dropped','The connection opened but closed before the answer was complete.'],
  write_failed:['Connection dropped','The connection opened but closed while the request was sent.'],
  send_failed:['Could not send','The request could not be sent to the destination.'],
  tls_timeout:['TLS timed out','The port is open, but the TLS handshake did not finish in time.'],
  tls_handshake_failed:['TLS handshake failed','The port is open, but no secure connection could be negotiated.'],
  cert_expired:['Certificate expired','The TLS certificate of the destination has expired.'],
  cert_not_yet_valid:['Certificate not valid yet','The TLS certificate starts in the future. Check the clocks on both servers.'],
  cert_name_mismatch:['Certificate for another name','The TLS certificate was issued for a different host name.'],
  cert_untrusted:['Certificate not trusted','The TLS certificate was not issued by a trusted authority.'],
  family_unavailable:['No address of this family','The destination or the source has no address of this family (IPv4 or IPv6), so nothing was measured.'],
  icmp_send_failed:['Ping could not be sent','The source server was not allowed or able to send ping. This says nothing about the destination.'],
  no_resolver:['No resolver','The source server has no DNS resolver configured.'],
  socket_failed:['Check could not start','The source server could not open a socket.'],
};
const why=(r)=>{const k=r?.reason,w=WHY[k];return w||[k?String(k).replace(/_/g,' ').replace(/^./,c=>c.toUpperCase()):r?.outcome==='unknown'?'No result':'Check failed','']};

// The state of a monitor: cat is one of the five summary states.
function state(x){
  const t=x.target,s=x.source||{},fams=x.families||[],got=fams.filter(f=>f.latest);
  const pick=f=>f&&{f,r:f.latest};
  if(!t.enabled)return {cat:'paused',t:'Paused',c:'muted',icon:'pause',head:'This monitor is paused',text:'No checks run while it is paused. Stored history stays available.',...pick(got[0])};
  if(s.kind==='node'&&s.state!=='online')return {cat:'waiting',t:s.state==='waiting'?'Source waiting':'Source offline',c:'warn',icon:'agents',head:srcName(x)+(s.state==='waiting'?' has not connected yet':' is offline'),
    text:(s.state==='waiting'?'The node is paired but has not sent its first heartbeat, so this monitor has no results.':'The node that runs this check stopped reporting'+(s.last_seen_ms?' '+ago(s.last_seen_ms):'')+'. The destination may be fine; nothing measures it right now.'),...pick(got[0])};
  if(!got.length&&x.state==='unsupported')return {cat:'waiting',t:'Needs update',c:'muted',icon:'info',head:'The node cannot run this check yet',text:'Update IVM on '+srcName(x)+' to 1.0.7 or newer. Until then this check is not sent to it.'};
  if(!got.length)return {cat:'waiting',t:'Waiting',c:'muted',icon:'clock',head:'Waiting for the first check',text:x.changed_ms?'The monitor was edited '+ago(x.changed_ms)+'. The first check of the new destination has not finished yet.':'No check has been recorded yet.'};
  const cur=x.state==='unsupported'?got:got.filter(f=>f.fresh);
  if(!cur.length)return {cat:'waiting',t:'No recent check',c:'warn',icon:'clock',head:'No recent check',text:'The last stored result is from '+ago(got[0].latest.ts_ms)+'. New results are expected every '+span(t.interval_s)+'.',...pick(got[0])};
  if(x.state==='maintenance')return {cat:'waiting',t:'Maintenance',c:'muted',icon:'pause',head:'A maintenance window is active',text:'Checks continue, but no alert is opened.',...pick(cur[0])};
  if(x.state==='unsupported'){const w=why(cur[0].latest);return {cat:'waiting',t:'Not available',c:'muted',icon:'info',head:'This check does not work from here',text:w[1]||'The source cannot run this type of check.',...pick(cur[0])}}
  const bad=cur.find(f=>f.latest.outcome==='failed'),ok=cur.find(f=>f.latest.outcome==='ok');
  if(bad){const w=why(bad.latest);return {cat:'failing',t:ok?ipv(bad.family)+' failing':'Failing',c:'bad',icon:'warn',head:w[0]+(ok?' over '+ipv(bad.family):''),text:w[1],...pick(bad)}}
  const deg=cur.find(f=>f.quality?.state==='degraded');
  if(deg&&x.state==='degraded'){const b=I.because(deg.quality);return {cat:'degraded',t:'Degraded',c:'warn',icon:'warn',head:b[0]||'Worse than usual',text:b.slice(1).join('. '),...pick(deg)}}
  if(ok)return {cat:'healthy',t:'Healthy',c:'mint',icon:'check',head:'The last check succeeded',text:'',...pick(ok)};
  const w=why(cur[0].latest);return {cat:'waiting',t:'Not measured',c:'warn',icon:'info',head:w[0],text:w[1],...pick(cur[0])};
}
const ipv=f=>f==='v6'?'IPv6':'IPv4';
// The family whose numbers a row shows: a working one first.
const shown=x=>x.families.find(f=>f.latest?.outcome==='ok')||x.families.find(f=>f.latest)||x.families[0]||{};

// ---- sparks: 6 h of stored history, one request per series a minute -------
const sparks=new Map();
const seen=new IntersectionObserver(es=>{for(const e of es)if(e.isIntersecting){seen.unobserve(e.target);fill(e.target)}},{rootMargin:'160px'});
// Checks run every interval_s: a bucket shorter than that is not a gap. For
// sparks, buckets are also widened to about 48 averages.
function regroup(d,interval,max=0){
  if(!d?.step_ms)return d;const w=Math.max(interval*1000,max?(d.to_ms-d.from_ms)/max:0),k=Math.ceil(w/d.step_ms-.001);if(k<=1)return d;
  const step=k*d.step_ms,m=new Map();for(const p of d.points||[]){const t=Math.floor(p.t/step)*step,g=m.get(t)||m.set(t,{t,ok:0,fail:0,unknown:0,s:0,n:0}).get(t);g.ok+=p.ok||0;g.fail+=p.fail||0;g.unknown+=p.unknown||0;if(Number.isFinite(p.v)){g.s+=p.v;g.n++}}
  return {...d,step_ms:step,points:[...m.values()].map(g=>({...g,v:g.n?g.s/g.n:null}))}}
function sparkSvg(d,x,draw){const D=U.dense(regroup(d,x.target.interval_s,48),['v']);if(D.sets[0].filter(Number.isFinite).length<2)return '';return U.graph([D.sets[0]],[state(x).cat==='failing'?'var(--red)':'var(--chart)'],false,draw)}
async function fill(el){const k=el.dataset.spark;
  try{const r=await api('GET',k);if(r.status!==200)return;const first=!sparks.has(k);const x=find(el.closest('[data-tid]')?.dataset.tid);if(!x)return;sparks.set(k,{at:Date.now(),html:sparkSvg(r.body,x,false)});if(!el.isConnected)el=document.querySelector('[data-spark="'+CSS.escape(k)+'"]');if(el)el.innerHTML=first?sparkSvg(r.body,x,true):sparks.get(k).html}catch{}}
const spark=x=>{const k='api/v1/targets/'+x.target.id+'/history?range=6h&family='+(shown(x).family||'v4');return '<span class="mspark" data-spark="'+esc(k)+'" aria-hidden="true">'+(sparks.get(k)?.html||'')+'</span>'};
function observe(){for(const e of document.querySelectorAll('#netList [data-spark]')){const c=sparks.get(e.dataset.spark);if(!c||Date.now()-c.at>60000)seen.observe(e)}}

// ---- list -------------------------------------------------------------------
const CATS=[['','Total',''],['healthy','Healthy','mint'],['degraded','Degraded','warn'],['failing','Failing','bad'],['waiting','Waiting','warn'],['paused','Paused','muted']];
const active=()=>['protocol','source','state','group'].filter(k=>filter[k]).length;
const srcKey=x=>x.source?.kind==='node'?String(x.source.id):'mother';
function matches(x){const t=x.target,q=filter.q.trim().toLowerCase();
  return (!q||t.name.toLowerCase().includes(q)||dest(t).toLowerCase().includes(q))&&(!filter.protocol||t.protocol===filter.protocol)&&(!filter.source||srcKey(x)===filter.source)&&(!filter.group||t.group===filter.group)&&(!filter.state||state(x).cat===filter.state)}
function shell(){
  return '<div id="netTop"></div><div id="netTools" class="mtools"><label class="msearch"><span class="sr">Search by name or destination</span>'+ic('search')+'<input id="netQ" type="search" autocomplete="off" spellcheck="false" placeholder="Search" title="Search by name or destination" value="'+esc(filter.q)+'"></label>'
    +U.btn('data-mact="filters" aria-expanded="'+showFilters+'" aria-controls="netFilters"','<span class="lbl">Filters</span><i class="cnt" id="netFn" hidden></i>','filter','mfbtn')
    +U.btn('data-mact="runall"','<span class="lbl">Run tests</span>','play','mrun')+U.btn('data-mact="add"','<span>Add<span class="lbl2"> monitor</span></span>','add','primary')+'</div>'
    +'<div id="netFilters" class="mfilters'+(showFilters?' open':'')+'"></div><div id="netList"></div>';
}
function options(k){const L=list||[],n=f=>L.filter(f).length;
  if(k==='protocol')return Object.entries(PROTO).map(([v,t])=>({v,t,n:n(x=>x.target.protocol===v)})).filter(o=>o.n||filter[k]===o.v);
  if(k==='group')return Object.entries(GROUP).map(([v,t])=>({v,t,n:n(x=>x.target.group===v)})).filter(o=>o.n||filter[k]===o.v);
  if(k==='state')return CATS.slice(1).map(([v,t])=>({v,t,n:n(x=>state(x).cat===v)}));
  const m=new Map([['mother',{v:'mother',t:'Mother server',n:0}]]);for(const x of L){const v=srcKey(x);if(!m.has(v))m.set(v,{v,t:srcName(x),n:0});m.get(v).n++}
  for(const a of agents)if(!m.has(String(a.id)))m.set(String(a.id),{v:String(a.id),t:a.name,n:0});return [...m.values()]}
const FN={protocol:'Protocol',source:'Source',state:'Status',group:'Group'};
const SORT=[['','Name'],['state','Status, worst first'],['latency','Latency, slowest first'],['loss','Packet loss, highest first'],['up','Availability, lowest first']],WORST=['failing','degraded','waiting','healthy','paused'];
let sortBy='';
// Monitors without the value come last; equal ones stay in name order.
function sorted(L){if(!sortBy)return L;const v=x=>{const f=shown(x),r=f.latest,n=sortBy==='state'?WORST.indexOf(state(x).cat):sortBy==='latency'?(r?.outcome==='ok'&&lat(r)!=null?-lat(r):null):sortBy==='loss'?(l=>l==null?null:-l)(loss(r?.sent,r?.received)):f.coverage?.availability_pct;return Number.isFinite(n)?n:Infinity};
  return L.map(x=>[v(x),x]).sort((a,b)=>a[0]===b[0]?0:a[0]-b[0]).map(a=>a[1])}
function filtersHtml(){
  return Object.keys(FN).map(k=>{const o=filter[k]&&options(k).find(o=>o.v===filter[k]);
    return '<button type="button" class="pick mini2'+(filter[k]?' on':'')+'" data-mfilter="'+k+'" aria-haspopup="listbox" aria-expanded="false" aria-label="'+FN[k]+': '+esc(o?o.t:'All')+'"><span class="grow clip">'+(o?esc(o.t):FN[k])+'</span>'+ic('next')+'</button>'}).join('')
    +'<button type="button" class="pick mini2'+(sortBy?' on':'')+'" data-msort aria-haspopup="listbox" aria-expanded="false"><span class="grow clip">Sort: '+SORT.find(s=>s[0]===sortBy)[1].split(',')[0]+'</span>'+ic('next')+'</button>'
    +(active()||filter.q?'<button type="button" class="mini clearf" data-mact="clear">Clear filters</button>':'')}
function topHtml(){const n=c=>(list||[]).filter(x=>!c||state(x).cat===c).length;
  return '<div class="card msum" role="group" aria-label="Monitors by status">'+CATS.map(([k,t,c])=>{const v=n(k);return '<button type="button" data-mstate="'+k+'" aria-pressed="'+(filter.state===k)+'"><small>'+t+'</small><b class="stat '+(v&&k?c:'')+'">'+v+'</b></button>'}).join('')+'</div>'}
function rowHtml(x){const t=x.target,s=state(x),f=shown(x),r=f.latest,l=loss(r?.sent,r?.received),cov=f.coverage?.availability_pct,val=s.cat==='healthy'||s.cat==='degraded';
  const cell=(k,label,v,unit='')=>'<span class="'+k+'"><span class="sr">'+label+' </span>'+v+(unit&&v!=='—'?'<i class="u"> '+unit+'</i>':'')+'</span>';
  return '<div class="mon" role="listitem" data-v="'+t.id+'" data-tid="'+t.id+'" data-cat="'+s.cat+'">'
    +'<a class="mname" href="#network/'+t.id+'" title="'+esc(t.name)+'"><b class="clip">'+esc(t.name)+'</b></a>'
    +'<span class="mdest clip" title="'+esc(dest(t))+'">'+esc(dest(t))+'</span>'
    +'<span class="mmeta"><span class="mproto">'+PROTO[t.protocol]+'</span></span>'
    +'<span class="mst">'+U.chip(esc(s.t),s.c)+'</span>'
    +cell('mlat','Latency',esc(val?ms(lat(r)):'—'))+cell('mloss','Packet loss',l==null||!val&&s.cat!=='failing'?'—':l+'%','loss')+cell('mavail','Availability, 24 hours',pct(cov),'up')
    +spark(x)+'<span class="mlast">'+(r?ago(r.ts_ms):'Not checked yet')+'</span>'
    +'<span class="macts">'+U.sq('data-mact="edit"','edit','Edit '+esc(t.name))+U.sq('data-mact="menu" aria-haspopup="menu" aria-expanded="false"','more','Actions for '+esc(t.name))+'</span></div>'}
function listHtml(){
  if(!list)return failed?U.box('<div class="mempty">'+ic('warn')+'<b>Monitors could not be loaded</b><p>The dashboard could not reach IVM. Your monitors keep running; this page retries by itself.</p></div>'):'<div class="card skel mskel"></div>';
  const some=sorted(list.filter(matches)),busy=active()||filter.q.trim();
  if(list.length&&!some.length)return U.box('<div class="mempty">'+ic('filter')+'<b>No monitor matches</b><p>'+list.length+' monitor'+(list.length>1?'s are':' is')+' hidden by the search or filters.</p>'+U.btn('data-mact="clear"','Clear filters')+'</div>');
  const S=[...I.list()];for(const x of list)if(x.source?.kind==='node'&&!S.some(s=>s.id===x.source.id))S.push({id:x.source.id,name:srcName(x),state:x.source.state,now:{},incidents:{}});
  return (failed?'<p class="small warnline">The last update failed. Showing earlier results.</p>':'')+'<div class="srcs" data-keyed>'+S.map(s=>sourceHtml(s,some.filter(x=>srcId(x)===s.id),busy)).join('')+'</div>'}
const srcId=x=>x.source?.kind==='node'?x.source.id:0;
const HEAD='<div class="mon mhead" aria-hidden="true"><span class="mname">Monitor</span><span class="mdest">Destination</span><span class="mmeta"><span class="mproto">Protocol</span></span><span class="mst">Status</span><span class="mlat">Latency</span><span class="mloss">Loss</span><span class="mavail">24 h up</span><span class="mspark">6 hours</span><span class="mlast">Checked</span><span class="macts"></span></div>';
const PARTS=[['monitors','Protocol monitoring'],['diagnoses','Network diagnostics'],['traffic','Interface and traffic'],['quality','Quality intelligence']];
// Which sections are open, and the part each one shows; kept for this tab.
let ui={open:{0:true},part:{}};try{ui={...ui,...JSON.parse(sessionStorage.getItem('ivm-net')||'{}')}}catch{}
const keep=()=>{try{sessionStorage.setItem('ivm-net',JSON.stringify(ui))}catch{}};
const isOpen=(s,items,busy)=>busy?items.length>0&&ui.open[s.id]!==0:!!ui.open[s.id];
function sourceHtml(s,L,busy){
  if(busy&&!L.length)return '';
  const all=list.filter(x=>srcId(x)===s.id),c={};for(const x of all){const k=state(x).cat;c[k]=(c[k]||0)+1}
  const on=isOpen(s,L,busy),part=busy?'monitors':ui.part[s.id]||'monitors',inc=s.incidents?.open||0,off=s.state!=='online';
  const chip=off?U.chip(s.state==='waiting'?'Waiting':'Offline',s.state==='waiting'?'warn':'bad'):c.failing?U.chip(c.failing+' failing','bad'):c.degraded?U.chip(c.degraded+' degraded','warn'):c.healthy?U.chip('Healthy','mint'):U.chip(all.length?'No result yet':'No monitors','muted');
  const n=(k,t,cl)=>'<span class="'+(c[k]?cl:'')+'"><b>'+(c[k]||0)+'</b> '+t+'</span>';
  const sum=off?(s.state==='waiting'?'Paired, no report yet':'No report since '+ago(s.last_ms)+'; its destinations may be fine'):n('healthy','healthy','mint')+n('degraded','degraded','warn')+n('failing','failing','bad')+(c.waiting?n('waiting','not measured',''):'');
  return '<section class="card src'+(on?' on':'')+'" data-v="s'+s.id+'" data-src="'+s.id+'"><div class="srch"><button type="button" class="srcb" data-msrc="'+s.id+'" aria-expanded="'+on+'" aria-controls="src'+s.id+'"><span class="mark">'+ic(s.id?'agents':'server')+'</span><span class="grow"><b class="clip">'+esc(s.name)+'</b><small class="srcsum">'+sum+'</small></span>'
    +(inc?'<span class="srcinc" title="Open incidents of this source">'+ic('alerts')+inc+'<span class="sr"> open incident'+(inc>1?'s':'')+'</span></span>':'')+'<small class="srclast">'+(off?'':'Updated '+ago(s.last_ms))+'</small>'+chip+ic('next')+'</button>'+U.sq('data-smenu="'+s.id+'" aria-haspopup="menu" aria-expanded="false"','more','Actions for '+esc(s.name))+'</div>'
    +'<div class="srcbody" id="src'+s.id+'"'+(on?'':' hidden')+'>'+(!on?'':'<div class="srctabs" role="tablist" aria-label="'+esc(s.name)+'">'+PARTS.map(([k,t])=>'<button type="button" role="tab" data-mpart="'+k+'" aria-selected="'+(k===part)+'">'+t+'</button>').join('')+'</div><div class="srcpart" data-part="'+part+'" role="tabpanel">'
      +(part==='diagnoses'?I.diagnoses(s):part==='traffic'?I.readings(s):part==='quality'?I.sourceQuality(s,all,list,x=>state(x).head)
        :L.length?'<div class="mlist">'+HEAD+'<div class="mrows" role="list" aria-label="Monitors of '+esc(s.name)+'" data-keyed>'+L.map(rowHtml).join('')+'</div></div>'
        :'<div class="mempty">'+ic('trend')+'<b>No monitors yet</b><p>'+(s.id?'Add your own destination, or start with IVM’s small default checks.':'Add a destination to measure its latency, packet loss and availability over time.')+' IVM only checks what you add.</p><div class="flex wrap mcenter">'+U.btn('data-mact="add" data-from="'+s.id+'"','Add monitor','add','primary')+U.btn('data-sprov="'+s.id+'"','Default monitors','check')+'</div></div>')+'</div>')+'</div></section>'}
const put=(el,h)=>{if(!el||el._h===h)return;el._h=h;if(el.firstElementChild&&window.IVMFx?.patch)IVMFx.patch(el,h);else el.innerHTML=h};
const cats=new Map();
function paintList(){
  const el=root();if(!el||sub())return;
  if(!by('netList')){el.innerHTML='<div class="stack">'+shell()+'</div>'}
  put(by('netTop'),topHtml());put(by('netFilters'),filtersHtml());put(by('netList'),listHtml());
  const none1=!list?.length;by('netTools').hidden=none1;by('netFilters').hidden=none1;by('netTop').hidden=none1;U.hydrate(by('netList'));
  const n=active(),c=by('netFn');if(c){c.hidden=!n;c.textContent=n}
  const run=document.querySelector('#netTools [data-mact=runall]');if(run){run.hidden=!(list||[]).some(x=>x.target.enabled);run.disabled=running;run.querySelector('.lbl').textContent=running?'Testing…':'Run tests'}
  // Motion follows real changes only: a new row, or a row whose state changed.
  for(const r of document.querySelectorAll('#netList .mrows .mon')){const id=r.dataset.v,was=cats.get(id),now=r.dataset.cat;
    if(!reduced()&&r.animate){
      if(was===undefined&&cats.size)r.animate([{opacity:0,transform:'translateY(8px)'},{opacity:1,transform:'none'}],{duration:300,easing:'cubic-bezier(.2,.75,.25,1)'});
      else if(was&&was!==now)r.animate([{backgroundColor:'color-mix(in srgb,var('+(now==='healthy'?'--green':now==='failing'?'--red':'--dim')+') 16%,transparent)'},{backgroundColor:'transparent'}],{duration:900,easing:'ease-out'})}}
  cats.clear();for(const x of list||[])cats.set(String(x.target.id),state(x).cat);
  observe();
}
async function load(){
  try{const [r]=await Promise.all([api('GET','api/v1/targets?range=1d'),I.load().catch(()=>{})]);if(r.status!==200)throw 0;list=r.body.targets||[];failed=false}catch{failed=true}
}
const find=id=>(list||[]).find(x=>x.target.id===+id);

// ---- actions ----------------------------------------------------------------
function menu(b,id){const x=find(id);if(!x)return;const t=x.target,on=t.enabled;
  IVMPop.open(b,[...(sub()?[]:[{v:'details',t:'View details',icon:'trend'}]),{v:'edit',t:'Edit monitor',icon:'edit'},{v:'run',t:'Test now',icon:'play',off:!on},{v:on?'disable':'enable',t:on?'Pause':'Resume',icon:on?'pause':'play'},null,{v:'remove',t:'Delete',icon:'trash',danger:true}],a=>act(a,id),{label:'Actions for '+t.name})}
async function act(a,id){
  const x=find(id);if(!x)return;
  if(a==='details'){location.hash='#network/'+id;return}
  if(a==='edit')return openForm(x);
  if(a==='run')return test(x);
  if(a==='remove')return askRemove(x);
  const r=await api('POST','api/v1/targets/'+id+'/'+a).catch(()=>null);
  IVMApp.toast(r?.status===200?(a==='disable'?'Monitor paused':'Monitor resumed'):'The change could not be saved. Try again.');refresh();
}
function askRemove(x){const t=x.target;
  IVMApp.show('Delete monitor','<p class="ink"><b>'+esc(t.name)+'</b><br><span class="muted">'+esc(dest(t))+'</span></p><p>Deletes the monitor and its stored history. This cannot be undone. To stop the checks and keep the history, pause it instead.</p><div id="mdel" role="alert"></div><div class="flex mdelbtns">'+(t.enabled?U.btn('data-mdel="pause" data-tid="'+t.id+'"','Pause instead','pause'):'')+U.btn('data-mdel="yes" data-tid="'+t.id+'"','Delete','trash','danger')+'</div>')}
async function remove(id){
  const r=await api('DELETE','api/v1/targets/'+id).catch(()=>null);
  if(!r||r.status>=300){by('mdel').innerHTML=note('The monitor could not be deleted. Try again.');return}
  by('sheet').close();IVMApp.toast('Monitor deleted');
  if(sub()){location.hash='#network';return}
  const el=document.querySelector('#netList .mon[data-v="'+id+'"]');
  if(el?.animate&&!reduced()){el.style.overflow='hidden';await el.animate([{height:el.offsetHeight+'px',opacity:1},{height:'0px',opacity:0,paddingTop:0,paddingBottom:0}],{duration:240,easing:'ease-in-out'}).finished.catch(()=>{});el.remove()}
  cats.delete(String(id));refresh();
}
const note=t=>'<div class="notice nwarn"><span class="mark">'+ic('warn')+'</span><span class="grow">'+t+'</span></div>';

// ---- one manual test, shown as it happens -----------------------------------
// The signal runs only while the request is open; the outcome is drawn only
// from the stored result the server returned.
const short=s=>s.length>20?s.slice(0,19)+'…':s;
function line(r,both){const w=why(r);return r.outcome==='ok'?(both?ipv(r.family)+' · ':'')+'<b>'+esc(ms(lat(r)))+'</b>'+(r.sent?' · '+loss(r.sent,r.received)+'% loss':''):(both?ipv(r.family)+' · ':'')+'<b>'+esc(w[0])+'</b>'}
async function runInto(host,x,path,title){
  const t=x.target,node=x.source?.kind==='node',from=srcName(x),since=Date.now();
  const L=IVMFx.link(host,{kind:'monitor',from:short(from),to:short(t.host.split('@')[0]),title:title||'Testing…'});
  const s1=(node?'Waiting for ':'Checking from ')+from;
  L.step(s1);
  const done=rs=>{const ok=rs.some(r=>r.outcome==='ok'),bad=rs.find(r=>r.outcome==='failed'),both=rs.length>1;sparks.clear();
    if(ok&&!bad){L.step(s1,true).ok({back:true,title:title?'Monitor added':'Destination answered',lines:rs.filter(r=>r.outcome==='ok').map(r=>line(r,both))});return}
    const w=why(bad||rs[0]);L.step(s1,!!bad&&!ok||false).fail({title:bad?(ok?'One address family failed':w[0]):'Not measured',lines:[...rs.map(r=>line(r,both)),...(w[1]?['<span class="muted">'+esc(w[1])+'</span>']:[])]})};
  const r=await api('POST','api/v1/targets/'+t.id+'/'+path).catch(()=>null);
  if(!host.isConnected){refresh();return}
  if(r?.status===200&&r.body.results?.length)done(r.body.results);
  else if(r?.status===202){
    if(x.source.state!=='online'){L.step(s1,false).fail({title:x.source.state==='waiting'?'Node not connected yet':'Node is offline',lines:[esc(from)+' runs this check and is not reporting. The result appears when it is back.']});refresh();return}
    // The node reports with its heartbeat; wait for a result newer than now.
    for(let i=0;i<30&&host.isConnected;i++){await new Promise(f=>setTimeout(f,3000));await load();const y=find(t.id),rs=(y?.families||[]).map(f=>f.latest).filter(z=>z&&z.ts_ms>since);if(rs.length&&rs.length===y.families.length){done(rs.map(z=>z));break}
      if(i===29)L.step(s1,false).fail({title:'No result yet',lines:['The node has not reported this check yet. It keeps running on schedule.']})}}
  else if(r?.status===429)L.step(s1,false).fail({title:'Tested a moment ago',lines:['Wait a few seconds, then test again.']});
  else if(r?.status===409)L.step(s1,true).ok({title:'Monitor added',lines:['The scheduler already ran the first check. Its result is in the list.']});
  else L.step(s1,false).fail({title:'Test could not run',lines:['IVM did not accept the request. Nothing was measured.']});
  await refresh();
}
function test(x){
  IVMApp.show('Test now','<p class="mtest"><b>'+esc(x.target.name)+'</b><small class="clip">'+PROTO[x.target.protocol]+' · '+esc(dest(x.target))+'</small></p><div id="mlink"></div>');
  return runInto(by('mlink'),x,'run');
}

// ---- add / edit form ----------------------------------------------------------
let editing=null,confirmed=false,touched=false;
const opt=(l,v)=>l.map(([k,t,s])=>'<option value="'+k+'"'+(String(k)===String(v)?' selected':'')+(s?' data-sub="'+esc(s)+'"':'')+'>'+esc(t)+'</option>').join('');
// "Check from" choices. The current source stays listed even when the node
// list is not loaded, so saving never moves a monitor by accident.
function sourceOpts(v){const st=a=>a.state==='online'?'':a.state==='waiting'?'Not connected yet':'Offline',l=[['mother','Mother server'],...agents.map(a=>[a.id,a.name,st(a)])];
  const s=editing?.source;if(s?.kind==='node'&&!l.some(o=>String(o[0])===String(s.id)))l.push([s.id,srcName(editing),st(s)]);return opt(l,v)}
function form(t){
  const p=t?.protocol||'tcp',web=!!SCHEME[p],o=t?.options||{},[n,res]=String(t?.host||'').split('@');
  const iv=[[30,'30 seconds'],[60,'1 minute'],[300,'5 minutes'],[900,'15 minutes'],[3600,'1 hour']],to=[[2000,'2 seconds'],[5000,'5 seconds'],[10000,'10 seconds']];
  if(t&&!iv.some(x=>x[0]===t.interval_s))iv.push([t.interval_s,'Every '+span(t.interval_s)]);
  if(t&&!to.some(x=>x[0]===t.timeout_ms))to.push([t.timeout_ms,t.timeout_ms+' ms']);

  return `<form id="nform" autocomplete="off" novalidate><div class="nbody">
  <div class="fl"><span class="lab">Check from</span><select name="src">${sourceOpts(t?.agent_id??'mother')}</select></div>
  <div class="fl"><span class="lab">Protocol</span><select name="protocol" class="choiceSource" tabindex="-1" aria-hidden="true">${opt(Object.entries(PROTO),p)}</select>
    <div class="tabs full protos" role="group" aria-label="Protocol">${Object.entries(PROTO).map(([k,l])=>`<button type="button" data-mproto="${k}" title="${l}">${{doh:'DoH',dot:'DoT',doq:'DoQ'}[k]||l}</button>`).join('')}</div><small class="hintline" data-hint></small></div>
  <div class="fl"><span class="between"><span class="lab" data-hostlabel id="nhl"></span><span class="presets">${Object.keys(PRESET).map(k=>`<button type="button" class="mini" data-npreset="${k}">${k}</button>`).join('')}</span></span>
    <div class="hostrow"><input name="host" aria-labelledby="nhl" aria-describedby="e-host" spellcheck="false" autocapitalize="off" autocorrect="off" inputmode="url" maxlength="600" value="${esc(t?(web?dest(t):n):'')}">
    <input name="port" data-port aria-label="Port" aria-describedby="e-port" inputmode="numeric" maxlength="5" placeholder="Port" value="${esc(web?'':t?.port??'')}"></div>
    <small class="ferr" id="e-host" role="alert"></small><small class="ferr" id="e-port" role="alert"></small></div>
  <div class="fgrid"><label class="fl" data-for="dns"><span class="lab">Resolver</span><input name="resolver" spellcheck="false" inputmode="decimal" data-examples="1.1.1.1" aria-describedby="e-resolver" value="${esc(res||'')}"></label>
    <label class="fl" data-for="doh dot doq"><span class="lab">Name to look up</span><input name="query" spellcheck="false" maxlength="253" aria-describedby="e-query" value="${esc(o.query||'example.com')}"></label>
    <div class="fl" data-for="dns doh dot doq"><span class="lab">Record type</span><select name="record">${opt([['A','A (IPv4)'],['AAAA','AAAA (IPv6)'],['CNAME','CNAME'],['MX','MX'],['TXT','TXT'],['NS','NS']],o.record||(t?.families==='v6'?'AAAA':'A'))}</select></div><small class="ferr" id="e-resolver" role="alert"></small><small class="ferr" id="e-query" role="alert"></small></div>
  <div class="fl" data-for="udp"><span class="lab">Reply that counts</span><select name="udpmode">${opt([['dns','DNS answer','A DNS server'],['echo','Echo of a random code','An echo service'],['text','Reply to my own text','Any other service']],t?(o.send?'text':t.expect==='dns'?'dns':'echo'):'echo')}</select></div>
  <label class="fl" data-for="tcp udp websocket" data-send><span class="lab">Text to send <em>optional</em></span><input name="send" spellcheck="false" maxlength="512" aria-describedby="e-expect" value="${esc(o.send||'')}"></label>
  <div class="fl" data-for="http https http2 http3 tcp udp websocket dns doh dot doq" data-expect><label><span class="lab" data-explab></span><input name="expect" spellcheck="false" maxlength="200" value="${esc(p==='udp'&&!o.send?'':t?.expect||'')}"></label><small class="ferr" id="e-expect" role="alert"></small></div>
  <div class="fgrid"><label class="fl"><span class="lab">Name <em>optional</em></span><input name="name" maxlength="60" value="${esc(t?.name||'')}"></label>
    <div class="fl"><span class="lab">Group</span><select name="group">${opt(Object.entries(GROUP),t?.group||'international')}</select></div></div>
  <div class="fl"><span class="lab">Check every</span><select name="interval_s">${opt(iv,t?.interval_s||60)}</select></div>
  <details class="ivm-more"><summary>Advanced</summary><div class="fgrid">
    <div class="fl" data-fam><span class="lab">Address family</span><select name="families">${opt([['both','IPv4 and IPv6'],['v4','IPv4 only'],['v6','IPv6 only']],p==='dns'?'both':t?.families||'both')}</select></div>
    <div class="fl"><span class="lab">Timeout</span><select name="timeout_ms">${opt(to,t?.timeout_ms||5000)}</select></div>
    <label class="fl" data-for="${SAMPLES.join(' ')}"><span class="lab">Packets per check <em>1–20</em></span><input name="samples" inputmode="numeric" maxlength="2" placeholder="Default" value="${esc(o.samples??'')}"></label>
    <label class="fl" data-for="${CERT.join(' ')}"><span class="lab">TLS server name <em>if different</em></span><input name="sni" spellcheck="false" maxlength="253" value="${esc(o.sni||'')}"></label>
    <label class="fl" data-for="tls quic"><span class="lab">Application protocol <em>optional</em></span><input name="alpn" spellcheck="false" maxlength="32" placeholder="h2, h3" value="${esc(o.alpn||'')}"></label></div>
    <label class="row tgl" data-for="http https http2 http3"><span class="grow"><b>Follow redirects</b><small>On the same host, at most five</small></span><input type="checkbox" role="switch" name="follow"${o.follow?' checked':''}><i class="switch" aria-hidden="true"></i></label>
    <label class="row tgl" data-for="dns"><span class="grow"><b>Ask over TCP</b><small>Instead of UDP</small></span><input type="checkbox" role="switch" name="tcp"${o.tcp?' checked':''}><i class="switch" aria-hidden="true"></i></label>
    <label class="row tgl" data-for="ssh"><span class="grow"><b>Also read the key exchange</b><small>Still never signs in</small></span><input type="checkbox" role="switch" name="handshake"${o.handshake?' checked':''}><i class="switch" aria-hidden="true"></i></label>
    <p class="small mthr">Show as degraded above these values. Left empty, IVM compares with what is usual for this monitor.</p><div class="fgrid">
    <label class="fl"><span class="lab">Latency, ms</span><input name="warn_ms" inputmode="numeric" maxlength="5" value="${esc(o.warn_ms??'')}"></label>
    <label class="fl" data-for="${SAMPLES.join(' ')}"><span class="lab">Packet loss, %</span><input name="warn_loss_pct" inputmode="numeric" maxlength="3" value="${esc(o.warn_loss_pct??'')}"></label>
    <label class="fl" data-for="${SAMPLES.join(' ')}"><span class="lab">Jitter, ms</span><input name="warn_jitter_ms" inputmode="numeric" maxlength="5" value="${esc(o.warn_jitter_ms??'')}"></label>
    <label class="fl" data-for="${CERT.join(' ')}"><span class="lab">Certificate, days left</span><input name="warn_cert_days" inputmode="numeric" maxlength="3" placeholder="14" value="${esc(o.warn_cert_days??'')}"></label></div>
    <small class="ferr" id="e-adv" role="alert"></small><p class="small">Alert thresholds apply to all monitors. <a class="mini" href="#settings" data-act="settings">Change them in Settings</a></p></details>
  </div><div class="nfoot"><div id="nresult" role="alert"></div><div class="flex nbtns"><button class="btn primary grow" type="submit">${t?'Save changes':'Add monitor'}</button></div>${t?'':'<small class="center">Only add destinations you are allowed to test.</small>'}</div></form>`;
}
function openForm(x,from){
  editing=x||null;confirmed=false;touched=!!x;
  IVMApp.show(x?'Edit monitor':'Add monitor',form(x?.target));
  const f=by('nform');if(from)f.elements.src.value=String(from);const name={src:'Check from',record:'Record type',udpmode:'Reply that counts',group:'Group',interval_s:'Check every',families:'Address family',timeout_ms:'Timeout'};
  const syncs={};for(const k in name)syncs[k]=IVMPop.select(f.elements[k],name[k]);
  applyProto(f,true);
  // Nodes may have changed since the page loaded.
  window.IVMNodes?.list?.().then(ls=>{if(!ls)return;agents=ls;if(!f.isConnected)return;const s=f.elements.src,v=s.value;
    s.innerHTML=sourceOpts(v);syncs.src()}).catch(()=>{});
}
function applyProto(f,first){
  const p=f.protocol.value,show=(q,on)=>f.querySelectorAll(q).forEach(e=>e.hidden=!on);
  f.querySelector('[data-hostlabel]').textContent=LABEL(p);f.host.dataset.examples=EX[p];f.querySelector('[data-hint]').textContent=HINT[p];
  for(const e of f.querySelectorAll('[data-for]'))e.hidden=!e.dataset.for.split(' ').includes(p);
  show('[data-port]',HOSTPORT.includes(p));show('[data-fam]',!LOOKUP.includes(p)||p!=='dns');f.port.placeholder=DEFPORT[p]||'Port';
  const own=p!=='udp'||f.udpmode.value==='text';if(p==='udp'){show('[data-send]',own);show('[data-expect]',own)}
  f.querySelector('[data-explab]').innerHTML=SCHEME[p]&&!['doh','websocket'].includes(p)?'Expected response <em>optional</em>':LOOKUP.includes(p)?'Expected record <em>optional</em>':'Reply must contain'+(p==='udp'?'':' <em>optional</em>');
  f.expect.placeholder=SCHEME[p]&&!['doh','websocket'].includes(p)?'Status such as 200, or text in the page':LOOKUP.includes(p)?'For example 192.0.2.10':'';
  for(const b of f.querySelectorAll('[data-npreset]'))b.hidden=!PRESET[b.dataset.npreset][p];
  for(const b of f.querySelectorAll('[data-mproto]')){const on=b.dataset.mproto===p;b.classList.toggle('active',on);b.setAttribute('aria-pressed',on)}
  if(!first){for(const k of ['host','port','resolver'])err(f,k,'');by('nresult').innerHTML='';
    const pr=f.dataset.preset;if(pr)usePreset(f,pr);
    if(!reduced())f.querySelectorAll('.nbody>.fl:not([hidden]),.nbody>.fgrid:not([hidden])').forEach((e,i)=>{if(i>1)e.animate?.([{opacity:.35,transform:'translateY(4px)'},{opacity:1,transform:'none'}],{duration:200,easing:'ease-out'})})}
  document.dispatchEvent(new CustomEvent('ivm-examples'));
}
function usePreset(f,k){const p=f.protocol.value,v=PRESET[k][p];if(!v){delete f.dataset.preset;return markPreset(f)}f.dataset.preset=k;
  f.host.value=Array.isArray(v)?v[0]:v;f.port.value=Array.isArray(v)?v[1]:'';
  if(p==='dns')f.resolver.value=PRESET[k].resolver;if(p==='udp'){f.udpmode.value='dns';f.udpmode.dispatchEvent(new Event('change'))}
  err(f,'host','');err(f,'port','');markPreset(f)}
function markPreset(f){for(const b of f.querySelectorAll('[data-npreset]'))b.setAttribute('aria-pressed',b.dataset.npreset===f.dataset.preset)}
function err(f,k,t){const e=by('e-'+k),i=f.elements[k];if(e)e.textContent=t;if(!i)return !t;if(t)i.setAttribute('aria-invalid','true');else i.removeAttribute('aria-invalid');return !t}
// "host:port" or "[v6]:port" pasted into the host field fills both fields.
function splitPort(f){const p=f.protocol.value;if(!HOSTPORT.includes(p))return;const m=f.host.value.trim().match(/^\[([^\]]+)\](?::(\d+))?$/)||f.host.value.trim().match(/^([^:\s\/]+):(\d+)$/);if(m){f.host.value=m[1];if(m[2])f.port.value=m[2]}}
// Reads and checks the form; nothing is resolved or contacted here.
function read(f){
  splitPort(f);const p=f.protocol.value,v=f.host.value.trim(),bad=(k,t)=>{err(f,k,t);return null};
  for(const k of ['host','port','resolver','query','expect','adv'])err(f,k,'');
  const web=!!SCHEME[p],opts=editing?.target.protocol===p?{...editing.target.options}:{},vis=n=>!f.elements[n].closest('[data-for]')?.hidden,set=(k,x)=>{if(x==null||x===''||x===false)delete opts[k];else opts[k]=x};
  let host=v,port=null,path=null,expect=null,families=f.families.value;
  if(!v)return bad('host',web?'Enter a URL, for example '+EX[p]+'.':p==='dns'?'Enter the name to query.':'Enter an IP address or domain.');
  if(web){
    let u;try{u=new URL(/^[a-z][a-z0-9+.-]*:\/\//i.test(v)?v:SCHEME[p]+'://'+v)}catch{return bad('host','This is not a valid URL. Example: '+EX[p])}
    const plain=p==='websocket'&&u.protocol==='ws:';if(u.protocol!==SCHEME[p]+':'&&!plain)return bad('host','This URL starts with '+u.protocol+'// Choose that protocol, or change the URL.');
    if(u.username||u.password)return bad('host','Remove the user name and password from the URL.');
    host=u.hostname.replace(/^\[|\]$/g,'');port=u.port?+u.port:plain?80:DEFPORT[p];path=(u.pathname||'/')+u.search;if(p==='doh'&&path==='/')path='/dns-query';if(p==='websocket')set('plain',plain)}
  else if(/^[a-z][a-z0-9+.-]*:\/\//i.test(v)||v.includes('/'))return bad('host','Enter only the host, without a URL or path.');
  else if(/\s/.test(v)||v.includes('@')||v.includes(':')&&!/^[0-9a-f:.]+$/i.test(v))return bad('host',p==='icmp'||p==='dns'?'Enter only the '+(p==='dns'?'name':'IP address or domain')+', without a port.':'This is not a valid host.');
  if(HOSTPORT.includes(p)){const n=f.port.value.trim()||String(DEFPORT[p]||'');if(!n)return bad('port','Add the port, from 1 to 65535.');if(!/^\d+$/.test(n)||+n<1||+n>65535)return bad('port','Ports range from 1 to 65535.');port=+n}
  if(vis('expect'))expect=f.expect.value.trim()||null;
  if(p==='dns'){const r=f.resolver.value.trim();if(r&&!/^(\d{1,3}(\.\d{1,3}){3}|[0-9a-f:]*:[0-9a-f:.]*)$/i.test(r))return bad('resolver','The resolver must be an IP address, such as 1.1.1.1.');if(r)host=v+'@'+r}
  if(LOOKUP.includes(p)){const rec=f.record.value;if(p==='dns'){families=rec==='AAAA'?'v6':'v4';set('record',rec==='A'||rec==='AAAA'?null:rec)}
    else{set('record',rec==='A'?null:rec);const q=f.query.value.trim();if(!/^[a-z0-9_-]+(\.[a-z0-9_-]+)*\.?$/i.test(q))return bad('query','Enter the name to look up.');set('query',q)}}
  if(p==='udp'){const m=f.udpmode.value;if(m!=='text'){expect=m==='dns'?'dns':null;set('send',null)}else if(!f.send.value||!expect)return bad('expect','Enter the text to send and what the reply must contain.')}
  if(vis('send'))set('send',f.send.value);
  for(const [k,lo,hi,t] of [['samples',1,20,'Packets per check'],['warn_ms',1,60000,'Latency'],['warn_loss_pct',1,100,'Packet loss'],['warn_jitter_ms',1,60000,'Jitter'],['warn_cert_days',1,365,'Certificate days']])if(vis(k)){const n=f.elements[k].value.trim();if(n&&(!/^\d+$/.test(n)||+n<lo||+n>hi)){f.querySelector('details').open=true;return bad('adv',t+' must be a number from '+lo+' to '+hi+'.')}set(k,n?+n:null)}
  for(const k of ['sni','alpn'])if(vis(k))set(k,f.elements[k].value.trim());
  for(const k of ['follow','tcp','handshake'])if(vis(k))set(k,f.elements[k].checked);
  const agent=f.src.value==='mother'?null:+f.src.value;
  return {name:f.elements.name.value.trim()||(p==='dns'?v:host),group:f.group.value,protocol:p,host,port,path,expect,families,interval_s:+f.interval_s.value,timeout_ms:+f.timeout_ms.value,approved:true,agent_id:agent,options:opts}
}
const words=a=>a.join(', ').replace(/, ([^,]*)$/,' and $1');
async function submit(f){
  const t=read(f),out=by('nresult');out.innerHTML='';
  if(!t){f.querySelector('[aria-invalid=true]')?.focus();return}
  const b=f.querySelector('button[type=submit]'),label=editing?'Save changes':'Add monitor';b.disabled=true;b.textContent='Saving…';
  const r=await (editing?api('PUT','api/v1/targets/'+editing.target.id,{target:t,confirm_reset:confirmed}):api('POST','api/v1/targets',t)).catch(()=>null);
  if(!f.isConnected){refresh();return}
  b.disabled=false;b.textContent=label;
  if(editing&&r?.status===409&&r.body.error==='confirm_reset'){
    confirmed=true;b.textContent='Save and start fresh';
    out.innerHTML='<div class="notice nwarn" id="nreset"><span class="mark">'+ic('info')+'</span><span class="grow"><b>This monitor will measure something else</b><small>You changed the '+esc(words(r.body.fields||[]))+'. The history so far stays stored and visible, but the current state, averages, availability and alerts start again with the new checks.</small></span></div>';return}
  if(editing&&r?.status===200){by('sheet').close();if(r.body.changed){sparks.clear();window.IVMFx?.confirm('Monitor saved','ok',t.name)}else IVMApp.toast('Nothing was changed');await refresh(true);return}
  if(!editing&&r?.status===201){
    by('sheetTitle').textContent='Adding monitor';const body=by('sheetBody');body.innerHTML='<div id="nlink"></div>';await load();paintList();
    const x=find(r.body.id)||{target:{...t,id:r.body.id},source:{kind:t.agent_id==null?'mother':'node'}};
    await runInto(by('nlink'),x,'first','Monitor saved. First check…');
    if(by('nlink')){by('sheetTitle').textContent='Monitor added';body.insertAdjacentHTML('beforeend','<div class="flex nbtns"><button type="button" class="btn grow" data-mopen="'+r.body.id+'">View details</button><button type="button" class="btn primary grow" data-act="close">Done</button></div>')}
    return}
  out.innerHTML=note(esc(r?r.body.message||'IVM did not accept these settings. Check them and try again.':'IVM could not be reached. Nothing was saved.'));
}

// ---- details -------------------------------------------------------------------
const when=v=>U.time(v,true,true);
function timeline(d,x){
  const ev=[];const both=x.families.length>1;
  for(const r of d.runs||[]){const w=why(r),n=r.checks,forT=r.to_ms>r.from_ms?span(Math.round((r.to_ms-r.from_ms)/1000)):'';
    ev.push(r.outcome==='ok'?{at:r.from_ms,c:'mint',i:'check',t:'Checks succeeded',s:n+' check'+(n>1?'s':'')+' in a row'+(forT?' over '+forT:'')}
      :r.outcome==='failed'?{at:r.from_ms,c:'bad',i:'warn',t:w[0],s:w[1],m:n+' check'+(n>1?'s':'')+(forT?' over '+forT:''),d:r.detail}
      :{at:r.from_ms,c:'warn',i:'info',t:w[0],s:w[1],m:n+' check'+(n>1?'s':'')+(forT?' over '+forT:''),d:r.detail})}
  for(const c of d.changes||[])if(c.at_ms>=d.from_ms)ev.push({at:c.at_ms,c:'muted',i:'edit',t:'Monitor edited',s:'Changed: '+words(c.fields||[])+(c.resets?'. Measured '+c.before+' before; results restart here.':'.')});
  let on=null;for(const s of [...(d.schedule||[])].sort((a,b)=>a.at_ms-b.at_ms)){if(!s.enabled&&on!==false)ev.push({at:s.at_ms,c:'muted',i:'pause',t:'Monitor paused',s:''});if(s.enabled&&on===false)ev.push({at:s.at_ms,c:'muted',i:'play',t:'Monitor resumed',s:''});on=s.enabled}
  if(d.created_ms>=d.from_ms)ev.push({at:d.created_ms,c:'muted',i:'add',t:'Monitor added',s:''});
  ev.sort((a,b)=>b.at-a.at);const cut=moreEvents?ev:ev.slice(0,8);
  if(!ev.length)return '<p class="small">No check was recorded in this range, so there is nothing to show.</p>';
  return '<ol class="tline">'+cut.map(e=>'<li><i class="'+e.c+'">'+ic(e.i)+'</i><div><div class="between"><b>'+esc(e.t)+'</b><time>'+esc(when(e.at))+'</time></div>'+(e.s?'<small>'+esc(e.s)+'</small>':'')+(e.m?'<small>'+esc(e.m)+'</small>':'')+(e.d?'<code>'+esc(e.d)+'</code>':'')+'</div></li>').join('')+'</ol>'+(ev.length>cut.length?'<button type="button" class="mini" data-mact="events">Show '+(ev.length-cut.length)+' earlier events</button>':'');
}
async function renderDetail(first){
  const id=sub(),el=root();if(!id||!el)return;const my=++seq;
  await load();if(my!==seq||!root())return;const x=find(id);
  if(!x){paint(el,U.stack(U.back('network','Network')+U.box('<div class="mempty">'+ic('warn')+(list&&!failed?'<b>This monitor no longer exists</b><p>It was deleted. Its history was deleted with it.</p>':'<b>This monitor could not be loaded</b><p>The dashboard could not reach IVM. This page retries by itself.</p>')+'</div>')));return}
  const t=x.target,s=state(x),fam=x.families.some(f=>f.family===family)?family:(s.f||shown(x)).family||'v4',f=x.families.find(z=>z.family===fam)||{},r=range.toLowerCase();
  const get=p=>api('GET',p).then(z=>z.status===200?z.body:null).catch(()=>null);
  const [h,d,ql]=await Promise.all([get('api/v1/targets/'+id+'/history?range='+r+'&family='+fam),get('api/v1/targets/'+id+'/details?range='+r+'&family='+fam),get('api/v1/targets/'+id+'/quality?family='+fam)]);if(my!==seq||sub()!==id)return;
  const last=f.latest,st=d?.stats||{},H=regroup(h,t.interval_s),D=U.dense(H,['v']),marks=U.bands(H,p=>p.fail>0&&!p.ok,'Checks failed'),n=(st.ok||0)+(st.failed||0)+(st.unknown||0);
  const lossV=st.sent?loss(st.sent,st.received):null,cov=d?.coverage?.availability_pct;
  const M=[['Current latency',last?.outcome==='ok'&&f.fresh?ms(lat(last)):null],['Average',st.avg_ms!=null?ms(st.avg_ms):null],['Minimum',st.min_ms!=null?ms(st.min_ms):null],['Maximum',st.max_ms!=null?ms(st.max_ms):null],['Packet loss',lossV!=null?lossV+'%':null],['Jitter',st.jitter_ms!=null?ms(st.jitter_ms):null],['Availability',cov!=null?pct(cov):null]].filter(m=>m[1]!=null);
  const chart=D.sets[0].some(Number.isFinite)||marks.length;
  const lf=d?.last_failure,tabsR=U.tabs(U.RANGES,range,v=>'data-mrange="'+v+'"');
  const head='<div class="mdhead">'+U.back('network','Network')+'<div class="between wrap"><div class="grow"><h2 class="mdname">'+esc(t.name)+'</h2><small class="mdsub">'+esc(dest(t))+'</small></div><div class="flex mdacts" data-tid="'+id+'">'+(t.enabled?U.btn('data-mact="run"','Test now','play','primary'):U.btn('data-mact="enable"','Resume','play','primary'))+U.btn('data-mact="edit"','Edit','edit')+U.sq('data-mact="menu" aria-haspopup="menu" aria-expanded="false"','more','More actions')+'</div></div></div>';
  const state1='<section class="card mstatecard '+s.c+'" data-cat="'+s.cat+'"><span class="mark">'+ic(s.icon)+'</span><div class="grow"><b>'+esc(s.head)+'</b><small>'+esc(s.text||(s.r?'Measured '+ago(s.r.ts_ms)+' from '+srcName(x)+'.':''))+'</small>'+(s.cat==='failing'&&s.r?.detail?'<code>'+esc(s.r.detail)+'</code>':'')+'</div>'+U.chip(esc(s.t),s.c,'bg')+'</section>';
  const path='<div class="mpath '+s.cat+'" aria-hidden="true"><span>'+ic(x.source?.kind==='node'?'agents':'server')+'<b class="clip">'+esc(srcName(x))+'</b></span><i></i><span>'+ic('trend')+'<b class="clip">'+esc(t.host.split('@')[0])+'</b></span></div>';
  const chartBox=U.box('<div class="between wrap"><h2>Latency</h2><div class="flex wrap">'+(x.families.length>1?U.tabs(x.families.map(z=>[z.family,ipv(z.family)]),fam,v=>'data-mfam="'+v+'"'):'')+tabsR+'</div></div>'
    +(M.length?'<div class="metrics">'+M.map(m=>'<div><small>'+m[0]+'</small><b>'+esc(m[1])+'</b></div>').join('')+'</div>':'')
    +(!h?'<p class="mnone">History could not be loaded. This page retries by itself.</p>':chart?'<div class="histplot">'+U.plot('mon',[D.sets[0]],D.times,'ms',{draw:first&&!reduced(),marks,label:'Latency of '+t.name})+'</div>':'<p class="mnone">'+(n?'No check succeeded in this range, so there is no latency to draw.':'No check was recorded in this range.')+'</p>')
    +(n?'<small class="mcount">'+[st.ok&&st.ok+' succeeded',st.failed&&st.failed+' failed',st.unknown&&st.unknown+' not measured'].filter(Boolean).join(' · ')+(d.stats_from_ms>d.from_ms+1000?' · since the edit on '+esc(U.time(d.stats_from_ms,true)):'')+'</small>':''));
  const conf=U.box(U.title('Setup')+U.stats([['Source',esc(srcName(x))],['Destination',esc(dest(t))],['Protocol',PROTO[t.protocol]],...(t.options?.query?[['Looks up',esc(t.options.query)]]:[]),...(t.expect&&(t.protocol!=='udp'||t.options?.send)?[['Expects',esc(t.expect)]]:t.protocol==='udp'?[['Expects',t.expect==='dns'?'DNS answer':'Echo of a random code']]:[]),['Group',GROUP[t.group]||esc(t.group)],['Interval','Every '+span(t.interval_s)],
    ['Next check',!t.enabled?'Paused':x.next_ms?(x.next_ms>Date.now()?'in '+span(Math.max(1,Math.round((x.next_ms-Date.now())/1000))):'due now'):'—'],['Last success',f.last_success_ms?ago(f.last_success_ms):'Never'],['Last failure',lf?ago(lf.to_ms):n?'None in this range':'—'],...(lf?[['Latest error',esc(why(lf)[0])]]:[])]));
  const trouble=['failing','degraded'].includes(s.cat);
  paint(el,U.stack(head+state1+path+(trouble&&ql?.explanation?I.explain(ql.explanation,srcName(x)):'')+chartBox+'<div class="cols mdcols">'+I.quality(ql,x)+(t.enabled?I.forMonitor(x):'')+'</div>'+'<div class="cols mdcols">'+U.box(U.title('Events')+(d?timeline(d,x):'<p class="small">Events could not be loaded.</p>'))+conf+'</div>'));
}
function paint(el,h){if(U.inspecting()||el._d===h)return;el._d=h;el.innerHTML=h;U.hydrate(el)}

// ---- loop and events --------------------------------------------------------------
async function refresh(first){
  clearTimeout(timer);if(!root())return;
  if(first&&window.IVMNodes?.list)IVMNodes.list().then(l=>{if(l)agents=l}).catch(()=>{});
  if(!document.hidden||first){if(sub())await renderDetail(first);else{if(!by('netList'))paintList();await load();paintList()}}
  clearTimeout(timer);timer=setTimeout(refresh,sub()?20000:10000);
}
function reset(){const e=root();if(e){e.innerHTML='';e._d=e._h=null}}
document.addEventListener('input',e=>{
  if(e.target.id==='netQ'){filter.q=e.target.value;paintList();return}
  const f=e.target.form;if(f?.id!=='nform')return;
  if(['send','query'].includes(e.target.name)){err(f,'expect','');err(f,'query','')}
  if(['host','port','resolver'].includes(e.target.name)){delete f.dataset.preset;markPreset(f);err(f,e.target.name,'')}
  if(confirmed){confirmed=false;by('nresult').innerHTML='';f.querySelector('button[type=submit]').textContent='Save changes'}});
document.addEventListener('focusout',e=>{if(e.target.name==='host'&&e.target.form?.id==='nform')splitPort(e.target.form)});
document.addEventListener('change',e=>{const f=e.target.form;if(f?.id!=='nform')return;if(e.target.name==='protocol')applyProto(f);if(e.target.name==='udpmode')applyProto(f,true);
  if(confirmed){confirmed=false;by('nresult').innerHTML='';f.querySelector('button[type=submit]').textContent='Save changes'}});
document.addEventListener('submit',e=>{if(e.target.id==='nform'){e.preventDefault();submit(e.target)}});
// Tests run a few at a time; a node answers with its next report.
async function runAll(which){if(running)return;running=true;paintList();
  try{const q=list.filter(x=>x.target.enabled&&which(x));await Promise.all([0,1,2,3].map(async()=>{for(let x;x=q.shift();)await api('POST','api/v1/targets/'+x.target.id+'/run')}));await load()}catch{}finally{running=false;sparks.clear();paintList()}
  if(list?.some(x=>x.source?.kind==='node'&&which(x)))IVMApp.toast('Nodes test after their next report, within half a minute')}
document.addEventListener('click',async e=>{
  const q=s=>e.target.closest(s);let b;
  if((b=q('[data-mproto]'))){const f=b.closest('form');if(f.protocol.value!==b.dataset.mproto){f.protocol.value=b.dataset.mproto;f.protocol.dispatchEvent(new Event('change',{bubbles:true}))}return}
  if((b=q('[data-npreset]'))){usePreset(b.closest('form'),b.dataset.npreset);return}
  if((b=q('[data-mopen]'))){by('sheet').close();location.hash='#network/'+b.dataset.mopen;return}
  if((b=q('[data-mdel]'))){const id=b.dataset.tid;b.disabled=true;if(b.dataset.mdel==='pause'){by('sheet').close();return act('disable',id)}await remove(id);b.disabled=false;return}
  if((b=q('[data-mstate]'))){filter.state=filter.state===b.dataset.mstate?'':b.dataset.mstate;paintList();return}
  if((b=q('[data-mfilter]'))){const k=b.dataset.mfilter;IVMPop.open(b,[{v:'',t:'All',on:!filter[k]},...options(k).map(o=>({v:o.v,t:o.t,sub:String(o.n),on:filter[k]===o.v}))],v=>{filter[k]=v;paintList()},{role:'listbox',label:FN[k]});return}
  if((b=q('[data-mrange]'))){range=b.dataset.mrange;return renderDetail(true)}
  if((b=q('[data-msort]'))){IVMPop.open(b,SORT.map(([v,t])=>({v,t,on:sortBy===v})),v=>{sortBy=v;paintList()},{role:'listbox',label:'Sort'});return}
  if((b=q('[data-mfam]'))){family=b.dataset.mfam;return renderDetail(true)}
  if((b=q('[data-msrc]'))){const id=b.dataset.msrc,on=b.getAttribute('aria-expanded')==='true';ui.open[id]=on?0:true;keep();paintList();return}
  if((b=q('[data-mpart]'))){ui.part[b.closest('[data-src]').dataset.src]=b.dataset.mpart;keep();paintList();return}
  if((b=q('[data-sprov]'))){const s=I.list().find(s=>s.id===+b.dataset.sprov);if(s)I.askProvide(s);return}
  if((b=q('[data-smenu]'))){const s=I.list().find(s=>s.id===+b.dataset.smenu);if(!s)return;
    return IVMPop.open(b,[{v:'add',t:'Add monitor',icon:'add'},{v:'run',t:'Test all now',icon:'play',off:!list.some(x=>x.target.enabled&&srcId(x)===s.id)},{v:'prov',t:'Default monitors',icon:'check'},{v:'page',t:s.id?'Open node':'Open server',icon:'info'}],v=>{
      if(v==='add')openForm(null,s.id||null);if(v==='prov')I.askProvide(s);if(v==='page')location.hash=s.id?'#agents/'+s.id:'#server';if(v==='run')runAll(x=>srcId(x)===s.id)},{label:'Actions for '+s.name})}
  b=q('[data-mact]');if(!b)return;const a=b.dataset.mact;
  if(a==='add')return openForm(null,b.dataset.from!=='0'&&b.dataset.from);
  if(a==='filters'){showFilters=!showFilters;by('netFilters').classList.toggle('open',showFilters);b.setAttribute('aria-expanded',showFilters);return}
  if(a==='clear'){filter={...none};const i=by('netQ');if(i)i.value='';paintList();return}
  if(a==='events'){moreEvents=true;return renderDetail()}
  if(a==='runall')return runAll(matches);
  const id=b.closest('[data-tid]')?.dataset.tid;if(!id)return;
  if(a==='menu')return menu(b,id);
  act(a,id);
});
let was=sub();
window.addEventListener('hashchange',()=>{const s=sub(),p=location.hash.slice(1).split('/')[0];
  if(p!=='network'){was=null;return}
  if(s!==was){was=s;reset();family='';moreEvents=false;range='24H';if(s)window.scrollTo(0,0);if(window.IVMFx?.enter)IVMFx.enter(by('view'),s?1:-1);refresh(true)}});
document.addEventListener('ivm-render',e=>{if(e.detail!=='network'){clearTimeout(timer);return}was=sub();cats.clear();refresh(true)});
document.addEventListener('visibilitychange',()=>{if(!document.hidden&&root())refresh()});
window.IVMMonitors={source(id){filter={...none,source:String(id)}},find,refresh:()=>refresh(true),repaint(){if(!sub())paintList()}};
document.addEventListener('keydown',e=>{const t=e.target.closest?.('.srctabs [role=tab]');if(t&&['ArrowRight','ArrowLeft'].includes(e.key)){const l=[...t.parentElement.children],n=l[(l.indexOf(t)+(e.key==='ArrowRight'?1:l.length-1))%l.length],k=n.dataset.mpart,src=t.closest('[data-src]').dataset.src;n.click();document.querySelector('[data-src="'+src+'"] [data-mpart="'+k+'"]')?.focus()}});
if(root())refresh(true);
})();
