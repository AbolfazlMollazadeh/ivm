"use strict";
// Network: every monitor in one list, and one page per monitor. Monitors are
// destinations the operator adds; IVM never scans or discovers targets by
// itself. Every value shown is a stored result.
(()=>{
const U=window.UI,A=window.IVMApp,by=id=>document.getElementById(id),esc=U.esc,ic=U.ic,ms=U.ms;
const PROTO={icmp:'Ping',tcp:'TCP',udp:'UDP',dns:'DNS',http:'HTTP',https:'HTTPS',tls:'TLS',quic:'QUIC'};
// How a type is entered: a URL with this scheme, or a host and a port.
const SCHEME={http:'http',https:'https'},HOSTPORT=['tcp','udp','tls','quic'],DEFPORT={http:80,https:443,tls:443,quic:443};
const GROUP={international:'International',domestic:'Domestic',custom:'Custom'};
const EX={icmp:'192.0.2.10',tcp:'example.com',udp:'echo.example.com',dns:'example.com',http:'http://example.com/health',https:'https://example.com/health',tls:'example.com',quic:'example.com'};
const HINT={icmp:'Measures latency, loss and jitter with ping.',tcp:'Opens a TCP connection. No data is sent.',udp:'Sends one small request. Only a valid reply counts, so the destination must run a reply service.',dns:'Asks the resolver for the name.',http:'Requests the URL and checks the response.',https:'Requests the URL over verified HTTPS and checks the response.',tls:'Completes a TLS handshake and checks the certificate and its expiry.',quic:'Completes a QUIC handshake over UDP and checks the certificate.'};
// Presets only fill the form; nothing is sent until the monitor is added.
const PRESET={Google:{icmp:'8.8.8.8',tcp:['www.google.com',443],udp:['8.8.8.8',53],dns:'www.google.com',http:'http://www.google.com/',https:'https://www.google.com/',tls:['www.google.com',443],quic:['www.google.com',443],resolver:'8.8.8.8'},
  Cloudflare:{icmp:'1.1.1.1',tcp:['www.cloudflare.com',443],udp:['1.1.1.1',53],dns:'www.cloudflare.com',http:'http://www.cloudflare.com/',https:'https://www.cloudflare.com/',tls:['www.cloudflare.com',443],quic:['cloudflare-quic.com',443],resolver:'1.1.1.1'},
  Quad9:{icmp:'9.9.9.9',udp:['9.9.9.9',53],dns:'example.com',resolver:'9.9.9.9'}};
let list=null,agents=[],range='24H',family='',one=null,q='',cat='';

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
  icmp_send_failed:['Ping could not be sent','The source server was not able to send ping. This says nothing about the destination.'],
  no_resolver:['No resolver','The source server has no DNS resolver configured.'],
  socket_failed:['Check could not start','The source server could not open a socket.'],
};
const why=r=>{const k=r?.reason;return WHY[k]||[k?String(k).replace(/_/g,' ').replace(/^./,c=>c.toUpperCase()):r?.outcome==='unknown'?'No result':'Check failed','']};
const ipv=f=>f==='v6'?'IPv6':'IPv4';
// Why a working monitor counts as degraded, in words with its numbers.
const slow=q=>(q?.why||[]).map(w=>w==='loss'&&q.loss?'Packet loss '+U.pct(q.loss.pct):w==='latency'&&q.latency?'Latency '+ms(q.latency.now)+(q.latency.usual!=null?', usually '+ms(q.latency.usual):''):w==='jitter'&&q.jitter?'Jitter '+ms(q.jitter.now)+(q.jitter.usual!=null?', usually '+ms(q.jitter.usual):''):w==='intermittent'&&q.success_pct!=null?'Only '+U.pct(q.success_pct,0)+' of recent checks succeeded':w==='certificate'&&q.cert_days!=null?'Certificate expires in '+Math.max(0,Math.floor(q.cert_days))+' days':'Worse than usual');

// The state of a monitor. `p` is the short problem for the list.
function state(x){
  const t=x.target,s=x.source||{},fams=x.families||[],got=fams.filter(f=>f.latest),f0=got[0];
  if(!t.enabled)return {cat:'paused',t:'Paused',c:'muted',head:'This monitor is paused',text:'No checks run while it is paused. Stored history stays available.',f:f0};
  if(isNode(x)&&s.state!=='online')return {cat:'unknown',t:'Unknown',c:'warn',p:s.state==='waiting'?'Node not connected yet':'Node offline',head:srcName(x)+(s.state==='waiting'?' has not connected yet':' is offline'),
    text:s.state==='waiting'?'The node is paired but has not reported, so this monitor has no results.':'The node that runs this check last reported '+U.ago(s.last_seen_ms)+'. The destination may be fine; nothing measures it right now.',f:f0};
  if(!got.length&&x.state==='unsupported')return {cat:'unknown',t:'Unknown',c:'muted',p:'Node needs an update',head:'The node cannot run this check yet',text:'Update IVM on '+srcName(x)+' to 1.0.7 or newer. Until then this check is not sent to it.'};
  if(!got.length)return {cat:'unknown',t:'Waiting',c:'muted',head:'Waiting for the first check',text:x.changed_ms?'The monitor was edited '+U.ago(x.changed_ms)+'. The first check of the new destination has not finished yet.':'No check has been recorded yet.'};
  const cur=x.state==='unsupported'?got:got.filter(f=>f.fresh);
  if(!cur.length)return {cat:'unknown',t:'Unknown',c:'warn',p:'No recent check',head:'No recent check',text:'The last stored result is from '+U.ago(f0.latest.ts_ms)+'. A new one is expected every '+every(t.interval_s)+'.',f:f0};
  if(x.state==='maintenance')return {cat:'paused',t:'Maintenance',c:'muted',head:'A maintenance window is active',text:'Checks continue, but no alert is opened.',f:cur[0]};
  const w0=why(cur[0].latest);
  if(x.state==='unsupported')return {cat:'unknown',t:'Unknown',c:'muted',p:w0[0],head:'This check does not work from here',text:w0[1],f:cur[0]};
  const bad=cur.find(f=>f.latest.outcome==='failed'),ok=cur.find(f=>f.latest.outcome==='ok');
  if(bad){const w=why(bad.latest),v=ok?' over '+ipv(bad.family):'';return {cat:'offline',t:ok?'Partly offline':'Offline',c:'bad',p:w[0]+v,head:w[0]+v,text:w[1],f:bad}}
  const deg=cur.find(f=>f.quality?.state==='degraded');
  if(deg&&x.state==='degraded'){const b=slow(deg.quality);return {cat:'degraded',t:'Degraded',c:'warn',p:b[0],head:b[0]||'Worse than usual',text:b.slice(1).join('. '),f:deg}}
  if(ok)return {cat:'online',t:'Online',c:'mint',head:'The last check succeeded',text:'',f:ok};
  return {cat:'unknown',t:'Unknown',c:'warn',p:w0[0],head:w0[0],text:w0[1],f:cur[0]};
}
const shown=x=>x.families.find(f=>f.latest?.outcome==='ok')||x.families.find(f=>f.latest)||x.families[0]||{};
const find=id=>(list||[]).find(x=>x.target.id===+id);

// ---- list ------------------------------------------------------------------------
const CATS=[['','All'],['problem','With a problem'],['online','Online'],['paused','Paused']],RANK=['offline','degraded','unknown','online','paused'];
const isProblem=s=>['offline','degraded','unknown'].includes(s.cat);
function match(x,s){const n=q.trim().toLowerCase();return (!n||(x.target.name+' '+dest(x.target)+' '+srcName(x)+' '+PROTO[x.target.protocol]).toLowerCase().includes(n))&&(!cat||(cat==='problem'?isProblem(s):s.cat===cat))}
function listHtml(_,st){
  if(!list)return st.failed?A.lost('The monitors'):'';
  const add=U.btn('data-net="add"','Add monitor','add','primary');
  if(!list.length)return U.box(U.empty('network','No monitor yet','Add a destination to measure its latency and availability over time, from this server or from a node. IVM only checks what you add.',add));
  const L=list.map(x=>[x,state(x)]).filter(([x,s])=>match(x,s)).sort((a,b)=>RANK.indexOf(a[1].cat)-RANK.indexOf(b[1].cat)||a[0].target.name.localeCompare(b[0].target.name));
  return '<div class="tools" id="netTools" data-keep><label class="search"><span class="sr">Search monitors</span>'+ic('search')+'<input type="search" id="netQ" autocomplete="off" spellcheck="false" placeholder="Search" value="'+esc(q)+'"></label><select id="netCat" aria-label="Status">'+CATS.map(([v,t])=>'<option value="'+v+'"'+(v===cat?' selected':'')+'>'+t+'</option>').join('')+'</select>'+add+'</div>'
    +(L.length?U.table('net','Monitors',[['Monitor','name'],['Source','source'],['Status','status'],['Latency','num'],['Availability','avail'],['Problem','problem']],L.map(([x,s])=>{const t=x.target,f=shown(x),live=['online','degraded'].includes(s.cat)||s.t==='Partly offline',av=f.coverage?.availability_pct;
      return {id:t.id,href:'#network/'+t.id,name:esc(t.name),sub:PROTO[t.protocol]+' · '+esc(dest(t)),attrs:'data-cat="'+s.cat+'"',cells:[esc(srcName(x)),U.chip(s.t,s.c),live?ms(lat(f.latest)):'—',av!=null?U.pct(av):'—',U.problem(s.p||'')],menu:U.menu('data-net="menu" data-id="'+t.id+'"',t.name)}}))
      :U.box(U.empty('filter','No monitor matches','',U.btn('data-net="clear"','Show all'))));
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
  return back+'<div class="between wrap head"><div class="grow"><h2>'+esc(t.name)+'</h2><small>'+PROTO[t.protocol]+' · '+esc(dest(t))+' · from '+esc(srcName(x))+'</small></div><div class="flex">'+(t.enabled?IVMDiag.button('monitor',id,t.name,isNode(x)?srcName(x):''):U.btn('data-net="enable" data-id="'+id+'"','Resume','play','primary'))+U.menu('data-net="menu" data-id="'+id+'"',t.name)+'</div></div>'
    +'<section class="card pad stack" id="monState" data-cat="'+s.cat+'"><div class="between"><b>'+esc(s.head)+'</b>'+U.chip(s.t,s.c)+'</div>'+(s.text||s.f?'<p>'+esc(s.text||'Measured '+U.ago(s.f.latest.ts_ms)+'.')+'</p>':'')+(bad&&e?IVMDiag.brief(e)+IVMDiag.more(e,{from:srcName(x)}):'')+'</section>'
    +U.box('<div class="between wrap"><h2>Latency</h2><div class="flex wrap">'+(x.families.length>1?U.tabs(x.families.map(z=>[z.family,ipv(z.family)]),fam,v=>'data-nfam="'+v+'"'):'')+U.tabs(U.RANGES,range,v=>'data-nrange="'+v+'"')+'</div></div>'
      +metrics([['Current',f.fresh&&f.latest?.outcome==='ok'?ms(lat(f.latest)):'—'],['Average',n.avg_ms!=null?ms(n.avg_ms):'—'],['Availability',D?.d?.coverage?.availability_pct!=null?U.pct(D.d.coverage.availability_pct):'—'],['Packet loss',n.sent?U.pct(loss(n.sent,n.received)):null]])
      +(!D?'<div class="skel plotskel"></div>':!D.h?'<p class="mnone">History could not be loaded. This page retries by itself.</p>':has?'<div class="histplot">'+U.plot('mon',[dn.sets[0]],dn.times,'ms',{draw:false,marks,label:'Latency of '+t.name})+'</div>':'<p class="mnone">'+(total?'No check succeeded in this range, so there is no latency to draw.':'No check was recorded in this range.')+'</p>'))
    +(D?.d?U.box('<h2>History</h2>'+(total||D.d.runs?.length?evList(events(D.d)):'<p class="small">Nothing was recorded in this range.</p>')):'')
    +'<details class="card pad more" data-k="setup"><summary>Details</summary>'+U.stats([['Checked every',every(t.interval_s)],['Timeout',t.timeout_ms/1000+' s'],...(t.expect&&t.protocol!=='udp'?[['Expects',esc(t.expect)]]:[]),['Usual latency',b?ms(b.ms)+' (from '+b.checks+' checks)':'Learning'],...(n.jitter_ms!=null?[['Jitter',ms(n.jitter_ms)]]:[]),...(n.min_ms!=null?[['Lowest and highest',ms(n.min_ms)+' to '+ms(n.max_ms)]]:[]),...(total?[['Checks in this range',(n.ok||0)+' succeeded, '+(n.failed||0)+' failed'+(n.unknown?', '+n.unknown+' not measured':'')]]:[]),['Group',GROUP[t.group]||esc(t.group)]])+'</details>';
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
function form(t,from){
  const p=t?.protocol||'https',o=t?.options||{},[n,res]=String(t?.host||'').split('@');
  const iv=[[30,'30 seconds'],[60,'1 minute'],[300,'5 minutes'],[900,'15 minutes'],[3600,'1 hour']],to=[[2000,'2 seconds'],[5000,'5 seconds'],[10000,'10 seconds']];
  if(t&&!iv.some(x=>x[0]===t.interval_s))iv.push([t.interval_s,every(t.interval_s)]);if(t&&!to.some(x=>x[0]===t.timeout_ms))to.push([t.timeout_ms,t.timeout_ms+' ms']);
  return '<form id="nform" autocomplete="off" novalidate><div class="tabs protos" role="group" aria-label="Type">'+Object.entries(PROTO).map(([k,l])=>'<button type="button" data-mproto="'+k+'">'+l+'</button>').join('')+'</div><input type="hidden" name="protocol" value="'+p+'"><p class="small" data-hint></p>'
    +'<div class="fl"><span class="between"><label class="lab" for="nHost" data-hostlabel></label><span class="flex presets">'+Object.keys(PRESET).map(k=>'<button type="button" class="mini" data-npreset="'+k+'">'+k+'</button>').join('')+'</span></span><div class="flex"><input class="grow" id="nHost" name="host" aria-describedby="e-host" spellcheck="false" autocapitalize="off" autocorrect="off" inputmode="url" maxlength="600" value="'+esc(t?(SCHEME[p]?dest(t):n):'')+'"><input class="port" name="port" data-port aria-label="Port" inputmode="numeric" maxlength="5" placeholder="Port" value="'+esc(SCHEME[p]?'':t?.port??'')+'"></div><small class="ferr" id="e-host" role="alert"></small></div>'
    +'<div class="fgrid">'+field('Check from','<select name="src">'+sources(t?.agent_id??from??'mother')+'</select>')+field('Check every','<select name="interval_s">'+opt(iv,t?.interval_s||60)+'</select>')
    +field('Resolver <em>optional</em>','<input name="resolver" spellcheck="false" inputmode="decimal" placeholder="1.1.1.1" value="'+esc(res||'')+'">','data-for="dns"','resolver')+field('Record type','<select name="record">'+opt(['A','AAAA','CNAME','MX','TXT','NS'].map(x=>[x,x]),o.record||(t?.families==='v6'?'AAAA':'A'))+'</select>','data-for="dns"')
    +field('Reply that counts','<select name="udpmode">'+opt([['dns','DNS answer'],['echo','Echo of a random code']],t?.expect==='dns'?'dns':'echo')+'</select>','data-for="udp"')+'</div>'
    +field('Name <em>optional</em>','<input name="name" maxlength="60" value="'+esc(t?.name||'')+'">')
    +'<details class="more"><summary>Advanced</summary><div class="fgrid">'+field('<span data-explab></span> <em>optional</em>','<input name="expect" spellcheck="false" maxlength="200" value="'+esc(p==='udp'?'':t?.expect||'')+'">','data-for="http https dns"')
    +field('Address family','<select name="families">'+opt([['both','IPv4 and IPv6'],['v4','IPv4 only'],['v6','IPv6 only']],p==='dns'?'both':t?.families||'both')+'</select>','data-for="icmp tcp udp http https tls quic"')+field('Timeout','<select name="timeout_ms">'+opt(to,t?.timeout_ms||5000)+'</select>')
    +field('TLS server name <em>if different</em>','<input name="sni" spellcheck="false" maxlength="253" value="'+esc(o.sni||'')+'">','data-for="https tls quic"')+field('Application protocol <em>optional</em>','<input name="alpn" spellcheck="false" maxlength="32" placeholder="h2, h3" value="'+esc(o.alpn||'')+'">','data-for="tls quic"')
    +field('Group','<select name="group">'+opt(Object.entries(GROUP),t?.group||'custom')+'</select>')+'</div></details><div id="nresult" role="alert"></div><button class="btn primary wide" type="submit">'+(t?'Save changes':'Add monitor')+'</button>'+(t?'':'<small class="center">Only add destinations you are allowed to test.</small>')+'</form>';
}
function openForm(x,from){
  editing=x||null;confirmed=false;A.show(x?'Edit monitor':'Add monitor',form(x?.target,from));const f=by('nform');applyProto(f,true);
  // Nodes may have changed since the page loaded.
  U.get('api/v1/agents').then(r=>{agents=r.agents||[];if(!f.isConnected)return;const s=f.elements.src,had=[...s.options].some(o=>o.value===String(from));s.innerHTML=sources(from&&!had?from:s.value)}).catch(()=>{});
}
function applyProto(f,first){
  const p=f.protocol.value;f.querySelector('[data-hostlabel]').textContent=p==='icmp'?'IP address or domain':p==='dns'?'Name to query':SCHEME[p]?'URL':'Host';f.host.placeholder=EX[p];f.querySelector('[data-hint]').textContent=HINT[p];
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
  if(!v)return bad(web?'Enter a URL, for example '+EX[p]+'.':p==='dns'?'Enter the name to query.':'Enter an IP address or domain.');
  if(web){let u;try{u=new URL(/^[a-z][a-z0-9+.-]*:\/\//i.test(v)?v:SCHEME[p]+'://'+v)}catch{return bad('This is not a valid URL. Example: '+EX[p])}
    if(u.protocol!==SCHEME[p]+':')return bad('This URL starts with '+u.protocol+'// Choose that type, or change the URL.');
    if(u.username||u.password)return bad('Remove the user name and password from the URL.');
    host=u.hostname.replace(/^\[|\]$/g,'');port=u.port?+u.port:DEFPORT[p];path=(u.pathname||'/')+u.search}
  else if(v.includes('/'))return bad('Enter only the host, without a URL or path.');
  else if(/\s|@/.test(v)||v.includes(':')&&!/^[0-9a-f:.]+$/i.test(v))return bad(HOSTPORT.includes(p)?'This is not a valid host.':'Enter only the '+(p==='dns'?'name':'IP address or domain')+', without a port.');
  if(HOSTPORT.includes(p)){const n=f.port.value.trim()||String(DEFPORT[p]||'');if(!n)return bad('Add the port, from 1 to 65535.','port');if(!/^\d+$/.test(n)||+n<1||+n>65535)return bad('Ports range from 1 to 65535.','port');port=+n}
  if(p==='dns'){const r=f.resolver.value.trim(),rec=f.record.value;if(r&&!/^(\d{1,3}(\.\d{1,3}){3}|[0-9a-f:]*:[0-9a-f:.]*)$/i.test(r))return err(f,'resolver','The resolver must be an IP address, such as 1.1.1.1.');if(r)host=v+'@'+r;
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
document.addEventListener('input',e=>{if(e.target.id==='netQ'){q=e.target.value;return A.paint(true)}const f=e.target.form;if(f?.id!=='nform')return;if(['host','port','resolver'].includes(e.target.name)){delete f.dataset.preset;err(f,e.target.name==='resolver'?'resolver':'host','')}unconfirm(f)});
document.addEventListener('change',e=>{if(e.target.id==='netCat'){cat=e.target.value;return A.paint(true)}if(e.target.form?.id==='nform')unconfirm(e.target.form)});
document.addEventListener('focusout',e=>{if(e.target.name==='host'&&e.target.form?.id==='nform')splitPort(e.target.form)});
document.addEventListener('submit',e=>{if(e.target.id==='nform'){e.preventDefault();submit(e.target)}});
document.addEventListener('click',e=>{const g=s=>e.target.closest(s);let b;
  if((b=g('[data-mproto]'))){const f=b.closest('form');if(f.protocol.value!==b.dataset.mproto){f.protocol.value=b.dataset.mproto;applyProto(f);unconfirm(f)}return}
  if((b=g('[data-npreset]'))){usePreset(b.closest('form'),b.dataset.npreset);unconfirm(b.closest('form'));return}
  if((b=g('[data-nrange]'))){range=b.dataset.nrange;return A.run(true)}
  if((b=g('[data-nfam]'))){family=b.dataset.nfam;return A.run(true)}
  if(!(b=g('[data-net]')))return;const a=b.dataset.net;
  if(a==='add')return openForm(null,b.dataset.from);if(a==='menu')return menu(b,b.dataset.id);
  if(a==='clear'){q=cat='';by('netTools')?.remove();return A.paint(true)}
  if(a==='enable')act('enable',find(b.dataset.id));
});
window.IVMNetwork={state,dest,PROTO,search:v=>{q=v;cat='';location.hash='#network'}};
})();
