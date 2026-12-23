"use strict";
// Network: every monitor in one list, and one page per monitor. Monitors are
// destinations the operator adds; IVM never scans or discovers targets by
// itself. Every value shown is a stored result.
(()=>{
const U=window.UI,A=window.IVMApp,by=id=>document.getElementById(id),esc=U.esc,ic=U.ic,ms=U.ms;
// The first three cover almost every need; the rest is for special cases.
const PROTO={icmp:'Ping',tcp:'TCP',udp:'UDP',dns:'DNS',http:'HTTP',https:'HTTPS',tls:'TLS',quic:'QUIC'};
const KIND={https:'Website',icmp:'Server',tcp:'Port',http:'HTTP',dns:'DNS',tls:'Certificate',quic:'QUIC',udp:'UDP'},COMMON=['https','icmp','tcp'];
// How a type is entered: a URL with this scheme, or a host and a port.
const SCHEME={http:'http',https:'https'},HOSTPORT=['tcp','udp','tls','quic'],DEFPORT={http:80,https:443,tls:443,quic:443};
const GROUP={international:'International',domestic:'Domestic',custom:'Custom'};
const EX={icmp:'192.0.2.10',tcp:'example.com',udp:'echo.example.com',dns:'example.com',http:'http://example.com/health',https:'https://example.com/health',tls:'example.com',quic:'example.com'};
const HINT={icmp:'Checks that a server answers a ping, and how fast and how reliably. Some servers ignore ping on purpose; use Port for those.',tcp:'Checks that a service accepts connections, for example a VPN or mail server. Nothing is sent to it.',udp:'Sends one small request. Only a valid reply counts, so the destination must run a DNS or echo service.',dns:'Checks that a name such as example.com can still be turned into an address.',http:'Opens a page without encryption (http://) and checks the answer.',https:'Opens the page like a browser does and checks the answer and the certificate. The right choice for most websites.',tls:'Checks the encrypted connection and tells you before the certificate runs out.',quic:'Checks the modern kind of connection that Hysteria2 and TUIC also use. It shows whether UDP gets through.'};
// Presets only fill the form; nothing is sent until the monitor is added.
const PRESET={Google:{icmp:'8.8.8.8',tcp:['www.google.com',443],udp:['8.8.8.8',53],dns:'www.google.com',http:'http://www.google.com/',https:'https://www.google.com/',tls:['www.google.com',443],quic:['www.google.com',443],resolver:'8.8.8.8'},
  Cloudflare:{icmp:'1.1.1.1',tcp:['www.cloudflare.com',443],udp:['1.1.1.1',53],dns:'www.cloudflare.com',http:'http://www.cloudflare.com/',https:'https://www.cloudflare.com/',tls:['www.cloudflare.com',443],quic:['cloudflare-quic.com',443],resolver:'1.1.1.1'},
  Quad9:{icmp:'9.9.9.9',udp:['9.9.9.9',53],dns:'example.com',resolver:'9.9.9.9'}};
let list=null,agents=[],range='24H',family='',one=null,q='',cat='';
// Which sources are open, remembered in this browser. A filter opens every
// source with a match without changing what is remembered.
const OPEN='ivm-net-open';let opened=new Set(),shut=new Set();try{opened=new Set(JSON.parse(localStorage.getItem(OPEN)||'[]').map(String))}catch{}

// ---- wording -------------------------------------------------------------------
const lat=r=>r?.rtt_avg_ms??r?.latency_ms;
const loss=(s,r)=>s?Math.round((1-(r||0)/s)*1000)/10:null;
const every=s=>U.span(s*1000);
const v6=h=>h.includes(':')?'['+h+']':h;
const dest=t=>{const [n,r]=String(t.host).split('@');if(SCHEME[t.protocol])return SCHEME[t.protocol]+'://'+v6(t.host)+(t.port&&t.port!==DEFPORT[t.protocol]?':'+t.port:'')+(t.path||'/');
  return t.protocol==='dns'?n+(r?' via '+r:''):t.port?v6(n)+':'+t.port:n};
const isNode=x=>x.source?.kind==='node',srcName=x=>isNode(x)?x.source.name||'Removed node':'Mother server';
// What a stored reason means: a short title and one sentence.
const WHY={
  timeout:['No answer in time','No answer arrived in the allowed time. It may be switched off or overloaded, or something on the way blocks the connection.'],
  refused:['Connection refused','The host answered but nothing accepts connections on this port. Check that the service is running.'],
  unreachable:['Unreachable','The network found no way to the destination. Its server or its provider may have an outage.'],
  dns_failure:['Name not found','The name could not be turned into an address (DNS), so no connection was tried.'],
  dns_timeout:['Name lookup timed out','The DNS server did not answer in time, so no connection was tried.'],
  no_replies:['No ping replies','No answer to the ping came back. Some servers and firewalls ignore ping on purpose.'],
  no_response:['No reply','The request was sent, but no reply came back.'],
  no_answer:['No address for this name','The DNS server answered, but it has no entry of this kind for the name.'],
  nxdomain:['Name does not exist','The DNS server says that this name does not exist. Check the spelling and whether the domain has expired.'],
  unexpected_answer:['Unexpected answer','A reply arrived but did not match what this monitor expects.'],
  malformed_response:['Unreadable reply','Something answered, but not in the expected language. Another service may use this port.'],
  unexpected_status:['Unexpected answer from the website','The server answered with a different status code than expected.'],
  marker_missing:['Expected text missing','The page loaded but did not contain the expected text.'],
  read_failed:['Connection dropped','The connection opened but closed before the answer was complete.'],
  write_failed:['Connection dropped','The connection opened but closed while the request was sent.'],
  send_failed:['Could not send','The request could not be sent to the destination.'],
  tls_timeout:['Secure connection timed out','The port is open, but the two sides did not finish agreeing on encryption (TLS) in time.'],
  tls_handshake_failed:['Secure connection failed','The port is open, but the two sides could not agree on encryption (TLS).'],
  cert_expired:['Certificate expired','The certificate of the destination has expired.'],
  cert_not_yet_valid:['Certificate not valid yet','The certificate starts in the future. Check the clocks on both servers.'],
  cert_name_mismatch:['Certificate for another name','The certificate was issued for a different host name.'],
  cert_untrusted:['Certificate not trusted','The certificate was not issued by a trusted authority.'],
  family_unavailable:['No IPv4 or IPv6 here','The destination or the source does not have this kind of address, so nothing was measured.'],
  reset:['Connection cut off','The connection opened and was then cut off by the server or something on the way.'],
  servfail:['DNS server has an error','The DNS server could not answer for this name.'],
  quic_no_answer:['No answer over QUIC','Nothing answered over UDP. The service may be off, or UDP is blocked on the way.'],
  tls_version:['No common encryption','The two sides support no common version of encryption (TLS).'],
  alpn_rejected:['Protocol not offered','The server does not offer the protocol that this monitor asks for (ALPN).'],
  icmp_not_permitted:['Ping not allowed here','The server that runs the check may not send pings. This says nothing about the destination. Use the type Port instead.'],
  icmp_send_failed:['Ping could not be sent','The server that runs the check could not send a ping. This says nothing about the destination.'],
  no_resolver:['No DNS server set','The server that runs the check has no DNS server configured.'],
  socket_failed:['Check could not start','The server that runs the check could not start it.'],
};
const why=r=>{const k=r?.reason;return WHY[k]||[k?String(k).replace(/_/g,' ').replace(/^./,c=>c.toUpperCase()):r?.outcome==='unknown'?'No result':'Check failed','']};
const ipv=f=>f==='v6'?'IPv6':'IPv4';
// Why a working monitor counts as degraded, in words with its numbers.
const slow=q=>(q?.why||[]).map(w=>w==='loss'&&q.loss?'Packet loss '+U.pct(q.loss.pct):w==='latency'&&q.latency?'Slow: '+ms(q.latency.now)+(q.latency.usual!=null?', usually '+ms(q.latency.usual):''):w==='jitter'&&q.jitter?'Unsteady: varies by '+ms(q.jitter.now)+(q.jitter.usual!=null?', usually '+ms(q.jitter.usual):''):w==='intermittent'&&q.success_pct!=null?'Only '+U.pct(q.success_pct,0)+' of recent checks succeeded':w==='certificate'&&q.cert_days!=null?'Certificate expires in '+Math.max(0,Math.floor(q.cert_days))+' days':'Worse than usual');

// The state of a monitor. `p` is the short problem for the list.
function state(x){
  const t=x.target,s=x.source||{},fams=x.families||[],got=fams.filter(f=>f.latest),f0=got[0];
  if(!t.enabled)return {cat:'paused',t:'Paused',c:'muted',head:'This monitor is paused',text:'No checks run while it is paused. Stored history stays available.',f:f0};
  if(isNode(x)&&s.state!=='online')return {cat:'unknown',t:'Unknown',c:'muted',p:s.state==='waiting'?'Node not connected yet':'Node offline',head:srcName(x)+(s.state==='waiting'?' has not connected yet':' is offline'),
    text:s.state==='waiting'?'The node is paired but has not reported, so this monitor has no results.':'The node that runs this check last reported '+U.ago(s.last_seen_ms)+'. The destination may be fine; nothing measures it right now.',f:f0};
  if(!got.length&&x.state==='unsupported')return {cat:'unknown',t:'Not supported',c:'muted',p:'Node needs an update',head:'The node cannot run this check yet',text:'Update IVM on '+srcName(x)+' to 1.0.7 or newer. Until then this check is not sent to it.'};
  if(!got.length)return {cat:'unknown',t:'Waiting',c:'muted',head:'Waiting for the first check',text:x.changed_ms?'The monitor was edited '+U.ago(x.changed_ms)+'. The first check of the new destination has not finished yet.':'No check has been recorded yet.'};
  const cur=x.state==='unsupported'?got:got.filter(f=>f.fresh);
  if(!cur.length)return {cat:'unknown',t:'Stale',c:'warn',p:'No recent check',head:'No recent check',text:'The last stored result is from '+U.ago(f0.latest.ts_ms)+'. A new one is expected every '+every(t.interval_s)+'.',f:f0};
  if(x.state==='maintenance')return {cat:'paused',t:'Maintenance',c:'muted',head:'A maintenance window is active',text:'Checks continue, but no alert is opened.',f:cur[0]};
  const w0=why(cur[0].latest);
  if(x.state==='unsupported')return {cat:'unknown',t:'Not supported',c:'muted',p:w0[0],head:'This check does not work from here',text:w0[1],f:cur[0]};
  const bad=cur.find(f=>f.latest.outcome==='failed'),ok=cur.find(f=>f.latest.outcome==='ok');
  if(bad){const w=why(bad.latest),v=ok?' over '+ipv(bad.family):'';return {cat:'offline',t:ok?'Partly failing':'Failing',c:'bad',p:w[0]+v,head:w[0]+v,text:w[1],f:bad}}
  const deg=cur.find(f=>f.quality?.state==='degraded');
  if(deg&&x.state==='degraded'){const b=slow(deg.quality);return {cat:'degraded',t:'Degraded',c:'warn',p:b[0],head:b[0]||'Worse than usual',text:b.slice(1).join('. '),f:deg}}
  if(ok)return {cat:'online',t:'Healthy',c:'mint',head:'Everything is fine',text:'',f:ok};
  return {cat:'unknown',t:'Unknown',c:'warn',p:w0[0],head:w0[0],text:w0[1],f:cur[0]};
}
const shown=x=>x.families.find(f=>f.latest?.outcome==='ok')||x.families.find(f=>f.latest)||x.families[0]||{};
const find=id=>(list||[]).find(x=>x.target.id===+id);

// ---- list ------------------------------------------------------------------------
const CATS=[['','All'],['problem','With a problem'],['online','Healthy'],['paused','Paused']],RANK=['offline','degraded','unknown','online','paused'];
const isProblem=s=>['offline','degraded','unknown'].includes(s.cat);
function match(x,s){const n=q.trim().toLowerCase();return (!n||(x.target.name+' '+dest(x.target)+' '+srcName(x)+' '+PROTO[x.target.protocol]+' '+KIND[x.target.protocol]).toLowerCase().includes(n))&&(!cat||(cat==='problem'?isProblem(s):s.cat===cat))}
function listHtml(_,st){
  if(!list)return st.failed?A.lost('The monitors'):'';
  const add=U.btn('data-net="add"','Add monitor','add','primary');
  if(!list.length)return U.box(U.empty('network','Nothing is being checked yet','Add a website, server or port. IVM checks it again and again and tells you when it stops working. It only checks what you add.',add));
  const L=list.map(x=>[x,state(x)]).filter(([x,s])=>match(x,s)).sort((a,b)=>RANK.indexOf(a[1].cat)-RANK.indexOf(b[1].cat)||a[0].target.name.localeCompare(b[0].target.name));
  const multi=new Set(list.map(x=>isNode(x)?x.source.id:'mother')).size>1;
  return '<div class="tools" id="netTools" data-keep><label class="search"><span class="sr">Search monitors</span>'+ic('search')+'<input type="search" id="netQ" autocomplete="off" spellcheck="false" placeholder="Search" value="'+esc(q)+'"></label><select id="netCat" aria-label="Status">'+CATS.map(([v,t])=>'<option value="'+v+'"'+(v===cat?' selected':'')+'>'+t+'</option>').join('')+'</select>'+add+'</div>'
    +'<p class="small" id="netSum">'+summary(list.map(state))+'</p>'
    +(!L.length?U.box(U.empty('filter','Nothing matches','',U.btn('data-net="clear"','Show all')))
      :multi?'<div class="stack" id="netGroups" data-keyed>'+groups(L)+'</div>':table(L));
}
const table=(L,flat)=>U.table('net','Monitors',[['Name','name'],['Status','status','states'],['Response time','num'],['Last 24 h','avail','availability'],['Problem','problem']],L.map(([x,s])=>{const t=x.target,f=shown(x),live=['online','degraded'].includes(s.cat)||s.t==='Partly failing',av=f.coverage?.availability_pct;
  return {id:t.id,href:'#network/'+t.id,name:esc(t.name),sub:(SCHEME[t.protocol]?'':KIND[t.protocol]+' · ')+esc(dest(t)),attrs:'data-cat="'+s.cat+'"',cells:[U.chip(s.t,s.c),live?ms(lat(f.latest)):'—',av!=null?U.pct(av):'—',U.problem(s.p||'')],menu:U.menu('data-net="menu" data-id="'+t.id+'"',t.name)}}),flat);
const plural=(n,t)=>n+' '+t+(n===1?'':'s');
function summary(S){const c=k=>S.filter(s=>s.cat===k).length,l=[[c('offline'),'failing'],[c('degraded'),'degraded'],[c('unknown'),'without a result'],[c('paused'),'paused']].filter(x=>x[0]);
  return c('online')+' of '+plural(S.length,'monitor')+' healthy'+l.map(x=>' · '+x[0]+' '+x[1]).join('')}
// One source with its monitors. Closed, it still says whether anything is
// wrong and what.
function groups(L){
  const G=new Map();for(const e of L){const k=isNode(e[0])?String(e[0].source.id):'mother';(G.get(k)||G.set(k,[]).get(k)).push(e)}
  const name=l=>srcName(l[0][0]),filter=!!(q.trim()||cat);
  return [...G].sort(([a,x],[b,y])=>(b==='mother')-(a==='mother')||name(x).localeCompare(name(y))).map(([k,l])=>{
    const S=l.map(e=>e[1]),n=c=>S.filter(s=>s.cat===c).length,off=isNode(l[0][0])&&l[0][0].source.state==='offline',on=filter?!shut.has(k):opened.has(k),bad=l.filter(([,s])=>isProblem(s)&&s.p);
    const [t,c]=off?['Offline','bad']:n('offline')?[n('offline')+' failing','bad']:n('degraded')?[n('degraded')+' degraded','warn']:n('unknown')?[n('unknown')+' unknown','warn']:n('online')?['Healthy','mint']:['Paused','muted'];
    const what=off?'No report from this node, so its monitors have no new results':bad.length?bad[0][0].target.name+': '+bad[0][1].p+(bad.length>1?' · '+(bad.length-1)+' more':''):'';
    return '<section class="card group" data-v="'+k+'"><button type="button" class="ghead" data-group="'+k+'" aria-expanded="'+on+'">'+ic('next')+'<span class="grow"><b class="clip">'+esc(name(l))+'</b><small class="clip">'+plural(l.length,'monitor')+(what?' · <span class="prob">'+esc(what)+'</span>':'')+'</small></span>'+U.chip(t,c)+'</button>'+(on?table(l,true):'')+'</section>'}).join('')
}

// ---- one monitor -------------------------------------------------------------------
// Checks run every interval_s: a bucket shorter than that is not a gap.
function regroup(d,interval){
  if(!d?.step_ms)return d;const k=Math.ceil(interval*1000/d.step_ms-.001);if(k<=1)return d;
  const step=k*d.step_ms,m=new Map();for(const p of d.points||[]){const t=Math.floor(p.t/step)*step,g=m.get(t)||m.set(t,{t,ok:0,fail:0,unknown:0,s:0,n:0}).get(t);g.ok+=p.ok||0;g.fail+=p.fail||0;g.unknown+=p.unknown||0;if(Number.isFinite(p.v)){g.s+=p.v;g.n++}}
  return {...d,step_ms:step,points:[...m.values()].map(g=>({...g,v:g.n?g.s/g.n:null}))}}
const words=a=>a.join(', ').replace(/, ([^,]*)$/,' and $1');
const metrics=a=>'<div class="metrics">'+a.filter(m=>m[1]!=null).map(m=>'<div><small>'+m[0]+'</small><b>'+m[1]+'</b></div>').join('')+'</div>';
function events(d){
  const ev=[];
  for(const r of d.runs||[]){const w=why(r),n=r.checks,m=n+' check'+(n>1?'s':'')+(r.to_ms>r.from_ms?' over '+U.span(r.to_ms-r.from_ms):'');ev.push(r.outcome==='ok'?[r.from_ms,'mint','Checks succeeded',m]:[r.from_ms,r.outcome==='failed'?'bad':'warn',w[0],m])}
  for(const c of d.changes||[])if(c.at_ms>=d.from_ms)ev.push([c.at_ms,'muted','Monitor edited','Changed: '+words(c.fields||[])]);
  let on=null;for(const s of [...(d.schedule||[])].sort((a,b)=>a.at_ms-b.at_ms)){if(!s.enabled&&on!==false)ev.push([s.at_ms,'muted','Monitor paused','']);if(s.enabled&&on===false)ev.push([s.at_ms,'muted','Monitor resumed','']);on=s.enabled}
  if(d.created_ms>=d.from_ms)ev.push([d.created_ms,'muted','Monitor added','']);
  return ev.sort((a,b)=>b[0]-a[0]).slice(0,12);
}
const evList=a=>'<ol class="tline">'+a.map(([t,c,b,s])=>'<li><i class="point '+c+'"></i><div class="grow"><b>'+esc(b)+'</b>'+(s?'<small>'+esc(s)+'</small>':'')+'</div><time>'+U.time(t,true)+'</time></li>').join('')+'</ol>';
function oneHtml([id],st){
  const x=find(id),back=U.back('network','Network');
  if(!list)return st.failed?back+A.lost('This monitor'):'';
  if(!x)return back+U.box(U.empty('warn','This monitor no longer exists','It was deleted, and its history with it.'));
  const t=x.target,s=state(x),D=one?.id===+id?one:null,fam=D?.fam||family||s.f?.family||shown(x).family||'v4',f=x.families.find(z=>z.family===fam)||{},n=D?.d?.stats||{},H=D&&regroup(D.h,t.interval_s);
  const total=(n.ok||0)+(n.failed||0)+(n.unknown||0),e=D?.ql?.explanation,bad=['offline','degraded'].includes(s.cat);
  const dn=U.dense(H,['v']),marks=U.bands(H,p=>p.fail>0&&!p.ok,'Checks failed'),has=dn.sets[0]?.some(Number.isFinite)||marks.length;
  const b=f.quality?.baseline;
  return back+'<div class="between wrap head"><div class="grow"><h2>'+esc(t.name)+'</h2><small>'+esc(dest(t))+' · checked from '+esc(srcName(x))+'</small></div><div class="flex">'+(t.enabled?IVMDiag.button('monitor',id,t.name,isNode(x)?srcName(x):''):U.btn('data-net="enable" data-id="'+id+'"','Resume','play','primary'))+U.menu('data-net="menu" data-id="'+id+'"',t.name)+'</div></div>'
    +'<section class="card pad stack" id="monState" data-cat="'+s.cat+'"><div class="between"><b>'+esc(s.head)+'</b>'+U.chip(s.t,s.c)+'</div>'+(s.text||s.f?'<p>'+esc(s.text||'Measured '+U.ago(s.f.latest.ts_ms)+'.')+'</p>':'')+(bad&&e?IVMDiag.brief(e,{impact:IVMDiag.impact(s.cat==='offline'?'check_failure':{loss:'packet_loss',latency:'latency',jitter:'jitter',intermittent:'check_unstable',certificate:'target_certificate'}[f.quality?.why?.[0]])})+IVMDiag.more(e,{from:srcName(x)}):'')+'</section>'
    +U.box('<div class="between wrap"><h2>Response time'+U.hint('latency')+'</h2><div class="flex wrap">'+(x.families.length>1?U.tabs(x.families.map(z=>[z.family,ipv(z.family)]),fam,v=>'data-nfam="'+v+'"'):'')+U.tabs(U.RANGES,range,v=>'data-nrange="'+v+'"')+'</div></div>'
      +metrics([['Now',f.fresh&&f.latest?.outcome==='ok'?ms(lat(f.latest)):'—'],['Average',n.avg_ms!=null?ms(n.avg_ms):'—'],['Availability'+U.hint('availability'),D?.d?.coverage?.availability_pct!=null?U.pct(D.d.coverage.availability_pct):'—'],['Packet loss'+U.hint('loss'),n.sent?U.pct(loss(n.sent,n.received)):null]])
      +(!D?'<div class="skel plotskel"></div>':!D.h?'<p class="mnone">History could not be loaded. This page retries by itself.</p>':has?'<div class="histplot">'+U.plot('mon',[dn.sets[0]],dn.times,'ms',{draw:false,marks,label:'Response time of '+t.name})+'</div>':'<p class="mnone">'+(total?'No check succeeded in this range, so there is no response time to draw.':'No check was recorded in this range.')+'</p>'))
    +(D?.d?U.box('<h2>History</h2>'+(total||D.d.runs?.length?evList(events(D.d)):'<p class="small">Nothing was recorded in this range.</p>')):'')
    +'<details class="card pad more" data-k="setup"><summary>Details</summary>'+U.stats([['Type',KIND[t.protocol]+' ('+PROTO[t.protocol]+')'],['Checked every',every(t.interval_s)],['Waits for an answer',t.timeout_ms/1000+' s'],...(t.expect&&t.protocol!=='udp'?[['Expects',esc(t.expect)]]:[]),['Usual response time',b?ms(b.ms)+' (from '+b.checks+' checks)':'Learning'],...(n.jitter_ms!=null?[['Jitter'+U.hint('jitter'),ms(n.jitter_ms)]]:[]),...(n.min_ms!=null?[['Lowest and highest',ms(n.min_ms)+' to '+ms(n.max_ms)]]:[]),...(total?[['Checks in this range',(n.ok||0)+' succeeded, '+(n.failed||0)+' failed'+(n.unknown?', '+n.unknown+' not measured':'')]]:[]),['Group',GROUP[t.group]||esc(t.group)]])+'</details>';
}
async function load([id],first){
  if(first)U.get('api/v1/agents').then(r=>{agents=r.agents||[]}).catch(()=>{});
  list=(await U.get('api/v1/targets?range=1d')).targets||[];
  const x=id&&find(id);if(!x)return;
  const fam=x.families.some(f=>f.family===family)?family:(state(x).f||shown(x)).family||'v4',r=range.toLowerCase(),g=p=>U.get('api/v1/targets/'+id+'/'+p).catch(()=>null);
  const [h,d,ql]=await Promise.all([g('history?range='+r+'&family='+fam),g('details?range='+r+'&family='+fam),g('quality?family='+fam)]);one={id:+id,fam,h,d,ql};
}
A.page('network',{every:10000,ready:()=>!!list,load,enter(p){if(!p[0]||one?.id!==+p[0]){one=null;family=''}},html:(p,s)=>p[0]?oneHtml(p,s):listHtml(p,s)});

// ---- actions ---------------------------------------------------------------------------
function menu(b,id){const x=find(id);if(!x)return;const t=x.target,on=t.enabled;
  IVMPop.open(b,[...(A.path()[0]?[]:[{v:'diag',t:'Diagnose',icon:'search',off:!on}]),{v:'run',t:'Check now',icon:'refresh',off:!on},{v:'edit',t:'Edit',icon:'edit'},{v:on?'disable':'enable',t:on?'Pause':'Resume',icon:on?'pause':'play'},null,{v:'remove',t:'Delete',icon:'trash',danger:true}],a=>act(a,x),{label:'Actions for '+t.name})}
async function act(a,x){
  const t=x.target;
  if(a==='diag')return IVMDiag.open({kind:'monitor',subject:t.id,name:t.name,from:isNode(x)?srcName(x):''});
  if(a==='edit')return openForm(x);
  if(a==='remove')return A.ask('Delete monitor','<p><b>'+esc(t.name)+'</b></p><p>Deletes the monitor and its stored history. This cannot be undone. To stop the checks and keep the history, pause it instead.</p>','Delete',async()=>{const r=await U.api('DELETE','api/v1/targets/'+t.id);if(!r.ok)return 'The monitor could not be deleted. Try again.';A.toast('Monitor deleted');if(A.path()[0])location.hash='#network';else A.run()});
  const r=await U.api('POST','api/v1/targets/'+t.id+'/'+a).catch(()=>null);
  A.toast(a==='run'?(r?.status===202?'The node checks it with its next report':r?.ok?'Checked':r?.status===429?'Checked a moment ago. Wait a few seconds':'The check could not run'):r?.ok?(a==='disable'?'Monitor paused':'Monitor resumed'):'The change could not be saved. Try again');A.run();
}

// ---- add and edit ----------------------------------------------------------------------
let editing=null,confirmed=false;
const opt=(l,v)=>l.map(([k,t,off])=>'<option value="'+esc(k)+'"'+(String(k)===String(v)?' selected':'')+'>'+esc(t+(off?' ('+off+')':''))+'</option>').join('');
// The current source stays listed even when the nodes are not loaded, so
// saving never moves a monitor by accident.
function sources(v){const st=a=>a.state==='online'?'':a.state==='waiting'?'not connected yet':'offline',l=[['mother','Mother server'],...agents.map(a=>[a.id,a.name,st(a)])],s=editing?.source;
  if(s?.kind==='node'&&!l.some(o=>String(o[0])===String(s.id)))l.push([s.id,srcName(editing),st(s)]);return opt(l,v)}
const field=(lab,input,at='',e='')=>'<label class="fl" '+at+'><span class="lab">'+lab+'</span>'+input+(e?'<small class="ferr" id="e-'+e+'" role="alert"></small>':'')+'</label>';
const types=l=>l.map(k=>'<button type="button" data-mproto="'+k+'">'+KIND[k]+'</button>').join('');
function form(t,from){
  const p=t?.protocol||'https',o=t?.options||{},[n,res]=String(t?.host||'').split('@');
  const iv=[[30,'30 seconds'],[60,'1 minute'],[300,'5 minutes'],[900,'15 minutes'],[3600,'1 hour']],to=[[2000,'2 seconds'],[5000,'5 seconds'],[10000,'10 seconds']];
  if(t&&!iv.some(x=>x[0]===t.interval_s))iv.push([t.interval_s,every(t.interval_s)]);if(t&&!to.some(x=>x[0]===t.timeout_ms))to.push([t.timeout_ms,t.timeout_ms+' ms']);
  return '<form id="nform" autocomplete="off" novalidate><span class="lab">What do you want to check?</span><div class="tabs protos" role="group" aria-label="Type">'+types(COMMON)+'</div><details class="more" data-types'+(COMMON.includes(p)?'':' open')+'><summary>Other types</summary><div class="tabs protos" role="group" aria-label="Other types">'+types(Object.keys(KIND).filter(k=>!COMMON.includes(k)))+'</div></details><input type="hidden" name="protocol" value="'+p+'"><p class="small" data-hint></p>'
    +'<div class="fl"><span class="between"><label class="lab" for="nHost" data-hostlabel></label><span class="flex presets">'+Object.keys(PRESET).map(k=>'<button type="button" class="mini" data-npreset="'+k+'">'+k+'</button>').join('')+'</span></span><div class="flex"><input class="grow" id="nHost" name="host" aria-describedby="e-host" spellcheck="false" autocapitalize="off" autocorrect="off" inputmode="url" maxlength="600" value="'+esc(t?(SCHEME[p]?dest(t):n):'')+'"><input class="port" name="port" data-port aria-label="Port" inputmode="numeric" maxlength="5" placeholder="Port" value="'+esc(SCHEME[p]?'':t?.port??'')+'"></div><small class="ferr" id="e-host" role="alert"></small></div>'
    +'<div class="fgrid">'+field('Check from'+U.hint('source'),'<select name="src">'+sources(t?.agent_id??from??'mother')+'</select>')+field('Check every','<select name="interval_s">'+opt(iv,t?.interval_s||60)+'</select>')
    +field('Ask this DNS server <em>optional</em>','<input name="resolver" spellcheck="false" inputmode="decimal" placeholder="1.1.1.1" value="'+esc(res||'')+'">','data-for="dns"','resolver')+field('Entry to look for','<select name="record">'+opt(['A','AAAA','CNAME','MX','TXT','NS'].map(x=>[x,x]),o.record||(t?.families==='v6'?'AAAA':'A'))+'</select>','data-for="dns"')
    +field('Reply that counts','<select name="udpmode">'+opt([['dns','DNS answer'],['echo','Echo of a random code']],t?.expect==='dns'?'dns':'echo')+'</select>','data-for="udp"')+'</div>'
    +field('Name <em>optional</em>','<input name="name" maxlength="60" value="'+esc(t?.name||'')+'">')
    +'<details class="more"><summary>Advanced</summary><div class="fgrid">'+field('<span data-explab></span> <em>optional</em>','<input name="expect" spellcheck="false" maxlength="200" value="'+esc(p==='udp'?'':t?.expect||'')+'">','data-for="http https dns"')
    +field('IP version','<select name="families">'+opt([['both','IPv4 and IPv6'],['v4','IPv4 only'],['v6','IPv6 only']],p==='dns'?'both':t?.families||'both')+'</select>','data-for="icmp tcp udp http https tls quic"')+field('Wait at most','<select name="timeout_ms">'+opt(to,t?.timeout_ms||5000)+'</select>')
    +field('Server name (SNI) <em>if different</em>','<input name="sni" spellcheck="false" maxlength="253" value="'+esc(o.sni||'')+'">','data-for="https tls quic"')+field('Protocol inside (ALPN) <em>optional</em>','<input name="alpn" spellcheck="false" maxlength="32" placeholder="h2, h3" value="'+esc(o.alpn||'')+'">','data-for="tls quic"')
    +field('Group','<select name="group">'+opt(Object.entries(GROUP),t?.group||'custom')+'</select>')+'</div></details><div id="nresult" role="alert"></div><button class="btn primary wide" type="submit">'+(t?'Save changes':'Add monitor')+'</button>'+(t?'':'<small class="center">Only add destinations you are allowed to test.</small>')+'</form>';
}
function openForm(x,from){
  editing=x||null;confirmed=false;A.show(x?'Edit monitor':'Add monitor',form(x?.target,from));const f=by('nform');applyProto(f,true);
  // Nodes may have changed since the page loaded.
  U.get('api/v1/agents').then(r=>{agents=r.agents||[];if(!f.isConnected)return;const s=f.elements.src,had=[...s.options].some(o=>o.value===String(from));s.innerHTML=sources(from&&!had?from:s.value)}).catch(()=>{});
}
function applyProto(f,first){
  const p=f.protocol.value;f.querySelector('[data-hostlabel]').textContent=p==='dns'?'Name':SCHEME[p]?'Address of the page':'IP address or name of the server';f.host.placeholder=EX[p];f.querySelector('[data-hint]').textContent=HINT[p];
  for(const e of f.querySelectorAll('[data-for]'))e.hidden=!e.dataset.for.split(' ').includes(p);
  f.port.hidden=!HOSTPORT.includes(p);f.port.placeholder=DEFPORT[p]||'Port';
  f.querySelector('[data-explab]').textContent=p==='dns'?'Expected record':'Expected response';f.expect.placeholder=p==='dns'?'192.0.2.10':'200, or text in the page';
  for(const b of f.querySelectorAll('[data-npreset]'))b.hidden=!PRESET[b.dataset.npreset][p];
  for(const b of f.querySelectorAll('[data-mproto]')){const on=b.dataset.mproto===p;b.classList.toggle('active',on);b.setAttribute('aria-pressed',on)}
  if(!first){err(f,'host','');err(f,'resolver','');if(f.dataset.preset)usePreset(f,f.dataset.preset)}
}
function usePreset(f,k){const p=f.protocol.value,v=PRESET[k][p];if(!v){delete f.dataset.preset;return}f.dataset.preset=k;
  f.host.value=Array.isArray(v)?v[0]:v;f.port.value=Array.isArray(v)?v[1]:'';if(p==='dns')f.resolver.value=PRESET[k].resolver;if(p==='udp')f.udpmode.value='dns';err(f,'host','')}
function err(f,k,t,at=k){const e=by('e-'+k),i=f.elements[at];if(e)e.textContent=t;if(t)i.setAttribute('aria-invalid','true');else{i.removeAttribute('aria-invalid');if(k==='host')f.port.removeAttribute('aria-invalid')}return null}
// "host:port" or "[v6]:port" pasted into the host field fills both fields.
function splitPort(f){if(!HOSTPORT.includes(f.protocol.value))return;const v=f.host.value.trim(),m=v.match(/^\[([^\]]+)\](?::(\d+))?$/)||v.match(/^([^:\s\/]+):(\d+)$/);if(m){f.host.value=m[1];if(m[2])f.port.value=m[2]}}
// Reads and checks the form; nothing is resolved or contacted here.
function read(f){
  splitPort(f);const p=f.protocol.value,v=f.host.value.trim(),web=!!SCHEME[p],opts=editing?.target.protocol===p?{...editing.target.options}:{},vis=n=>!f.elements[n].closest('[data-for]')?.hidden,set=(k,x)=>{if(x)opts[k]=x;else delete opts[k]};
  err(f,'host','');err(f,'resolver','');const bad=(t,at)=>err(f,'host',t,at);
  let host=v,port=null,path=null,expect=null,families=f.families.value;
  if(!v)return bad(web?'Enter an address, for example '+EX[p]+'.':p==='dns'?'Enter the name to look up.':'Enter an IP address or domain.');
  if(web){let u;try{u=new URL(/^[a-z][a-z0-9+.-]*:\/\//i.test(v)?v:SCHEME[p]+'://'+v)}catch{return bad('This is not a valid address. Example: '+EX[p])}
    if(u.protocol!==SCHEME[p]+':')return bad('This address starts with '+u.protocol+'// Choose that type, or change the address.');
    if(u.username||u.password)return bad('Remove the user name and password from the address.');
    host=u.hostname.replace(/^\[|\]$/g,'');port=u.port?+u.port:DEFPORT[p];path=(u.pathname||'/')+u.search}
  else if(v.includes('/'))return bad('Enter only the host, without a URL or path.');
  else if(/\s|@/.test(v)||v.includes(':')&&!/^[0-9a-f:.]+$/i.test(v))return bad(HOSTPORT.includes(p)?'This is not a valid host.':'Enter only the '+(p==='dns'?'name':'IP address or domain')+', without a port.');
  if(HOSTPORT.includes(p)){const n=f.port.value.trim()||String(DEFPORT[p]||'');if(!n)return bad('Add the port, from 1 to 65535.','port');if(!/^\d+$/.test(n)||+n<1||+n>65535)return bad('Ports range from 1 to 65535.','port');port=+n}
  if(p==='dns'){const r=f.resolver.value.trim(),rec=f.record.value;if(r&&!/^(\d{1,3}(\.\d{1,3}){3}|[0-9a-f:]*:[0-9a-f:.]*)$/i.test(r))return err(f,'resolver','The DNS server must be an IP address, such as 1.1.1.1.');if(r)host=v+'@'+r;
    families=rec==='AAAA'?'v6':'v4';set('record',rec==='A'||rec==='AAAA'?null:rec)}
  if(p==='udp')expect=f.udpmode.value==='dns'?'dns':null;else if(vis('expect'))expect=f.expect.value.trim()||null;
  for(const k of ['sni','alpn'])if(vis(k))set(k,f.elements[k].value.trim());
  return {name:f.elements.name.value.trim()||(p==='dns'?v:host),group:f.group.value,protocol:p,host,port,path,expect,families,interval_s:+f.interval_s.value,timeout_ms:+f.timeout_ms.value,approved:true,agent_id:f.src.value==='mother'?null:+f.src.value,options:opts}
}
async function submit(f){
  const t=read(f),out=by('nresult');out.innerHTML='';if(!t){f.querySelector('[aria-invalid=true]')?.focus();return}
  const b=f.querySelector('button[type=submit]'),label=editing?'Save changes':'Add monitor';b.disabled=true;b.textContent='Saving…';
  const r=await (editing?U.api('PUT','api/v1/targets/'+editing.target.id,{target:t,confirm_reset:confirmed}):U.api('POST','api/v1/targets',t)).catch(()=>null);
  if(!f.isConnected)return A.run();b.disabled=false;b.textContent=label;
  if(editing&&r?.status===409&&r.body.error==='confirm_reset'){confirmed=true;b.textContent='Save and start fresh';
    out.innerHTML='<div id="nreset">'+U.note('<b>This monitor will measure something else</b><small>You changed the '+esc(words(r.body.fields||[]))+'. The history stays visible, but the current state, averages and alerts start again with the new checks.</small>')+'</div>';return}
  if(r?.ok){by('sheet').close();A.toast(editing?(r.body.changed?'Monitor saved':'Nothing was changed'):'Monitor added');
    // The first check runs at once, so the list does not wait for the schedule.
    if(!editing)U.api('POST','api/v1/targets/'+r.body.id+'/first').catch(()=>{}).then(()=>A.run());return A.run()}
  out.innerHTML=U.note(esc(r?r.body.message||'IVM did not accept these settings. Check them and try again.':'IVM could not be reached. Nothing was saved.'));
}
const unconfirm=f=>{if(confirmed){confirmed=false;by('nresult').innerHTML='';f.querySelector('button[type=submit]').textContent='Save changes'}};
document.addEventListener('input',e=>{if(e.target.id==='netQ'){q=e.target.value;shut.clear();return A.paint(true)}const f=e.target.form;if(f?.id!=='nform')return;if(['host','port','resolver'].includes(e.target.name)){delete f.dataset.preset;err(f,e.target.name==='resolver'?'resolver':'host','')}unconfirm(f)});
document.addEventListener('change',e=>{if(e.target.id==='netCat'){cat=e.target.value;shut.clear();return A.paint(true)}if(e.target.form?.id==='nform')unconfirm(e.target.form)});
document.addEventListener('focusout',e=>{if(e.target.name==='host'&&e.target.form?.id==='nform')splitPort(e.target.form)});
document.addEventListener('submit',e=>{if(e.target.id==='nform'){e.preventDefault();submit(e.target)}});
document.addEventListener('click',e=>{const g=s=>e.target.closest(s);let b;
  if((b=g('[data-mproto]'))){const f=b.closest('form');if(f.protocol.value!==b.dataset.mproto){f.protocol.value=b.dataset.mproto;applyProto(f);unconfirm(f)}return}
  if((b=g('[data-npreset]'))){usePreset(b.closest('form'),b.dataset.npreset);unconfirm(b.closest('form'));return}
  if((b=g('[data-nrange]'))){range=b.dataset.nrange;return A.run(true)}
  if((b=g('[data-nfam]'))){family=b.dataset.nfam;return A.run(true)}
  if((b=g('[data-group]'))){const k=b.dataset.group;if(q.trim()||cat){shut.has(k)?shut.delete(k):shut.add(k)}else{opened.has(k)?opened.delete(k):opened.add(k);try{localStorage.setItem(OPEN,JSON.stringify([...opened]))}catch{}}return A.paint(true)}
  if(!(b=g('[data-net]')))return;const a=b.dataset.net;
  if(a==='add')return openForm(null,b.dataset.from);if(a==='menu')return menu(b,b.dataset.id);
  if(a==='clear'){q=cat='';shut.clear();by('netTools')?.remove();return A.paint(true)}
  if(a==='enable')act('enable',find(b.dataset.id));
});
window.IVMNetwork={state,dest,PROTO:KIND,search:v=>{q=v;cat='';shut.clear();location.hash='#network'}};
})();
