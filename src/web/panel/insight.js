"use strict";
// What the monitors mean: quality of a monitor and the likely cause of a
// problem, on-demand diagnoses, interface and stack readings per source, and
// the default monitors of new nodes. Shows stored results only; a value that
// was not measured is shown as missing, never as zero.
window.IVMInsight=(()=>{
const U=window.UI,by=id=>document.getElementById(id),esc=U.esc,ic=U.ic;
const PROTO={icmp:'Ping',tcp:'TCP',udp:'UDP',dns:'DNS',http:'HTTP',https:'HTTPS',tls:'TLS',quic:'QUIC',http2:'HTTP/2',http3:'HTTP/3',websocket:'WebSocket',doh:'DNS over HTTPS',dot:'DNS over TLS',doq:'DNS over QUIC',ntp:'NTP',ssh:'SSH',stun:'STUN'};
let csrf='';
async function api(method,path,body){
  const h={'Accept':'application/json'};
  if(method!=='GET'){if(!csrf)csrf=(await(await fetch('api/v1/session',{credentials:'same-origin',cache:'no-store'})).json()).csrf||'';h['X-CSRF-Token']=csrf;h['Content-Type']='application/json'}
  const r=await fetch(path,{method,headers:h,credentials:'same-origin',cache:'no-store',body:body?JSON.stringify(body):undefined});
  if(r.status===401){csrf='';document.dispatchEvent(new CustomEvent('ivm-session-expired'));throw new Error('signed out')}
  let j={};try{j=await r.json()}catch{}
  return {status:r.status,body:j};
}
const ago=v=>{if(!v)return 'never';const s=Math.max(0,Math.round((Date.now()-v)/1000));return s<60?s+' s ago':s<3600?Math.round(s/60)+' min ago':s<172800?Math.round(s/3600)+' h ago':Math.round(s/86400)+' d ago'};
const ms=v=>v==null?'—':v<1?'<1 ms':(v<10?v.toFixed(1):Math.round(v))+' ms';
const num=(v,d=1)=>String(+v.toFixed(Math.abs(v)>=100?0:d));
const note=t=>'<div class="notice nwarn"><span class="mark">'+ic('warn')+'</span><span class="grow">'+t+'</span></div>';
const list=(t,a)=>a?.length?'<h3>'+t+'</h3><ul class="plain">'+a.map(x=>'<li>'+esc(x)+'</li>').join('')+'</ul>':'';

// ---- state of a monitor, as the server judged it -----------------------------
const WHY={loss:'Packet loss',latency:'Slower than usual',jitter:'Unsteady latency',intermittent:'Answers only sometimes',certificate:'Certificate expires soon'};
function because(q){if(!q)return [];
  return (q.why||[]).map(w=>w==='loss'&&q.loss?'Packet loss '+num(q.loss.pct)+'%: '+q.loss.lost+' of '+q.loss.sent+' packets in '+Math.round(q.loss.window_s/60)+' min'
    :w==='latency'&&q.latency?'Latency '+ms(q.latency.now)+(q.latency.usual!=null?', usually '+ms(q.latency.usual):', above the limit of '+ms(q.latency.limit))
    :w==='jitter'&&q.jitter?'Jitter '+ms(q.jitter.now)+(q.jitter.usual!=null?', usually '+ms(q.jitter.usual):', above the limit of '+ms(q.jitter.limit))
    :w==='intermittent'&&q.success_pct!=null?'Only '+num(q.success_pct,0)+'% of recent checks succeeded'
    :w==='certificate'&&q.cert_days!=null?'The certificate expires in '+Math.max(0,Math.floor(q.cert_days))+' days':WHY[w]||w)}
const LAYER={ok:['check','mint','Works'],failed:['warn','bad','Fails here'],not_reached:['clock','muted','Not reached'],not_measured:['info','muted','Not measured']};
const cmd=c=>'<div class="ncmdrow"><code class="grow">'+esc(c)+'</code>'+U.sq('data-ins="copy" data-c="'+esc(c)+'"','copy','Copy command')+'</div>';
function explain(e,from){if(!e)return '';
  const conf={high:'High confidence',medium:'Medium confidence',low:'Low confidence'}[String(e.confidence||'').toLowerCase()]||'';
  return '<section class="card pad autopsy">'+U.title('What is wrong',conf?'<span class="tag">'+conf+'</span>':'')
    +(e.layers?.length?'<ol class="layers" aria-label="Path to the destination">'+e.layers.map(l=>{const s=LAYER[l.state]||LAYER.not_measured;return '<li class="'+s[1]+'"><i>'+ic(s[0])+'</i><b>'+esc(l.name)+'</b><small>'+s[2]+'</small></li>'}).join('')+'</ol>':'')
    +(e.component?'<p class="ink"><b>'+esc(e.component)+'</b></p>':'')+(e.likely_cause?'<p><b class="ink">Likely cause:</b> '+esc(e.likely_cause)+'</p>':'')
    +list('Evidence',e.evidence)+list('Could also be',e.alternatives)+list('Not measured',e.missing)
    +(e.steps?.length?'<h3>Next steps</h3><ol class="plain">'+e.steps.map(x=>'<li>'+esc(x)+'</li>').join('')+'</ol>':'')
    +(e.commands?.length?'<h3>Check by hand on '+esc(from)+'</h3><p class="small">These commands only read or measure.</p>'+e.commands.map(cmd).join(''):'')+'</section>'}
// Quality part of a monitor's page. The page is redrawn; the opened list stays.
let moreStats=false;document.addEventListener('toggle',e=>{if(e.target.matches?.('[data-qmore]')&&e.target.isConnected)moreStats=e.target.open},true);
function quality(d,x,from){
  if(!d)return '';const q=d.quality||{},b=q.baseline,l=q.loss,y=d.day||{},hour=h=>{const t=new Date();t.setUTCHours(h,0,0,0);return U.time(t.getTime())};
  const rows=[['Usual latency',b?ms(b.ms)+' <small class="inl">from '+b.checks+' checks</small>':'<small class="inl">needs 30 successful checks</small>'],
    ...(l?[['Packet loss, '+Math.round(l.window_s/60)+' min',num(l.pct)+'% <small class="inl">true rate likely '+num(l.low)+'–'+num(l.high)+'%</small>']]:[]),
    ...(q.cert_days!=null?[['Certificate',q.cert_days<0?'expired':Math.floor(q.cert_days)+' days left']]:[])];
  const more=[...(y.p50!=null?[['24 h: half below',ms(y.p50)],['24 h: 95% below',ms(y.p95)],['24 h: 99% below',ms(y.p99)]]:[]),
    ...(b?.jitter_ms!=null?[['Usual jitter',ms(b.jitter_ms)]]:[]),
    ...(q.success_pct!=null?[['Recent checks answered',num(q.success_pct,0)+'%']]:[])];
  const w=because(q);
  return U.box(U.title('Quality')+(w.length?'<ul class="plain warnlist">'+w.map(t=>'<li>'+esc(t)+'</li>').join('')+'</ul>':'')+U.stats(rows)+(more.length?'<details class="ivm-more" data-qmore'+(moreStats?' open':'')+'><summary>More statistics</summary>'+U.stats(more)+'</details>':'')
    +(d.recurring?.length?'<h3>Slower at the same time each day</h3><ul class="plain">'+d.recurring.map(r=>'<li>Around '+esc(hour(r.hour_utc))+': '+ms(r.ms)+' instead of '+ms(r.usual_ms)+', on '+r.days+' days</li>').join('')+'</ul><p class="small">A repeated busy hour often means a shared link is full at that time. This is a pattern, not proof.</p>':''));
}

// ---- readings of a source ------------------------------------------------------
const bits=v=>v>=1e9?num(v/1e9,2)+' Gbps':v>=1e6?num(v/1e6)+' Mbps':num(v/1e3)+' kbps',bytes=v=>v>=2**30?num(v/2**30)+' GB':v>=2**20?num(v/2**20)+' MB':num(v/1024)+' KB';
const P=v=>num(v)+'%',S=v=>num(v,2)+'/s',N=v=>Math.round(v).toLocaleString('en');
const READ=[['Interface',[['rx_bps','Download',v=>bits(v*8)],['tx_bps','Upload',v=>bits(v*8)],['net_util_pct','Link used',P],['net_up','Link',v=>v>0?'Up':'Down'],['net_speed_mbps','Link speed',v=>N(v)+' Mbps'],['rx_pps','Packets in',S],['tx_pps','Packets out',S],['net_errors_ps','Errors',S],['net_drops_ps','Drops',S],['gateway_ok','Gateway',v=>v>0?'Answers':'Silent']]],
  ['Connections',[['tcp_established','Open TCP',N],['tcp_retrans_pct','TCP sent again',P],['tcp_resets_ps','TCP resets',S],['tcp_failed_ps','Failed connections',S],['tcp_timeouts_ps','TCP timeouts',S],['listen_drops_ps','Refused, queue full',S],['udp_errors_ps','UDP errors',S],['conntrack','Tracked connections',N]]],
  ['Limits in use',[['conntrack_pct','Connection table',P],['tcp_ports_pct','Local ports',P],['tcp_mem_pct','TCP memory',P],['files_pct','Open files',P]]]];
const DEEP=[['cpu_steal','CPU taken by the hypervisor',P],['cpu_iowait','CPU waiting for disk',P],['cpu_psi','Waiting for CPU',P],['mem_psi','Waiting for memory',P],['io_psi','Waiting for disk',P],['disk_latency_ms','Disk latency',ms],['disk_util_pct','Disk busy',P],['inode_pct','Inodes used',P],['oom_kills','Killed for lack of memory',N],['ivm_cpu_pct','IVM: CPU',P],['ivm_rss','IVM: memory',bytes]];
const ALLR=[...READ.flatMap(g=>g[1]),...DEEP];
const KEY=['rx_bps','tx_bps','net_util_pct','gateway_ok','tcp_established','tcp_retrans_pct'].map(k=>ALLR.find(r=>r[0]===k));
function readings(s){const n=s.now||{},off=s.state!=='online';
  const cell=([k,t,f])=>n[k]==null?'<div class="rd none"><small>'+t+'</small><b>Not available</b></div>':'<button type="button" class="rd" data-ins="chart" data-src="'+s.id+'" data-k="'+k+'"><small>'+t+'</small><b>'+esc(f(n[k]))+'</b></button>';
  if(!Object.keys(n).length)return '<p class="mnone">'+(s.id&&s.version&&!s.extended?'This node runs IVM '+esc(s.version)+'. Update it to 1.0.7 or newer to see these values.':'No reading has arrived yet.')+'</p>';
  return (off?'<p class="small warnline">Last values from '+ago(s.last_ms)+'; this source is not reporting now.</p>':'')+'<div class="rds key">'+KEY.map(cell).join('')+'</div>'
    +'<details class="ivm-more" data-all="'+s.id+'"><summary>All interface and connection values</summary>'+READ.map(([t,l])=>[t,l.filter(r=>!KEY.includes(r))]).map(([t,l])=>'<h3>'+t+'</h3><div class="rds">'+l.map(cell).join('')+'</div>').join('')+'</details>'
    +'<details class="ivm-more" data-deep="'+s.id+'"><summary>System pressure and IVM itself</summary><div class="rds">'+DEEP.map(cell).join('')+'</div></details><p class="small">Select a value for its history. “Not available” means this system does not offer the value; it does not mean zero.</p>'}
let ch=null;
async function chart(){const c=ch,[,t,f]=ALLR.find(r=>r[0]===c.k),r=await api('GET','api/v1/sources/'+c.src+'/history?key='+c.k+'&range='+c.range.toLowerCase()).catch(()=>null);
  const el=by('insChart');if(ch!==c||!el)return;const d=r?.status===200?r.body:null,D=U.dense(d,['v']);
  el.innerHTML=U.histBox('<h2>'+t+'</h2>',c.range,v=>'data-insr="'+v+'"','',D.sets[0].some(Number.isFinite)?U.plot('ins',[D.sets[0]],D.times,'',{draw:false,fmt:f,label:t}):'<p class="mnone">'+(d?'No reading in this range.':'History could not be loaded.')+'</p>',d?.from_ms,d?.to_ms);U.hydrate(el)}

// ---- diagnoses -----------------------------------------------------------------
const KIND={route:['Route and loss','Loss and delay of every router on the way, and where loss begins.','network'],mtu:['Packet size','The largest packet the path carries, and black holes that swallow larger ones.','trend'],
  dns:['DNS comparison','The answers of several resolvers, and whether the addresses prove the name.','search'],server_name:['Server name','The same address with this and a neutral TLS name, to see if the name is the cause.','shield'],
  config:['Configuration benchmark','','download'],families:['IPv4 and IPv6','The same service over both address families.','refresh'],load:['Speed under load','Throughput, and how much latency rises while data flows. Uses traffic.','download']};
const V={good:['Good','mint'],warning:['Attention','warn'],bad:['Problem','bad'],unknown:['No verdict','muted']};
let diags=[],benches=[];
async function loadDiags(){const r=await api('GET','api/v1/diagnostics').catch(()=>null);if(r?.status===200)diags=r.body.diagnostics||[];return diags}
const dstate=d=>d.state==='done'?V[d.report?.verdict]||V.unknown:{queued:['Waiting','muted'],running:['Running','muted'],failed:['Failed','bad'],cancelled:['Cancelled','muted'],lost:['No report','warn']}[d.state]||[d.state,'muted'];
const open=d=>d.state==='queued'||d.state==='running';
const drow=d=>{const [t,c]=dstate(d);return U.brow('data-ins="report" data-v="'+d.id+'"',(KIND[d.kind]||[])[2]||'trend',esc((KIND[d.kind]||[d.kind])[0])+' · '+esc(d.subject),esc(ago(d.created_ms))+(d.report?.summary?' · '+esc(d.report.summary):d.error?' · '+esc(d.error):''),U.chip(t,c))};
function diagnoses(s){const mine=diags.filter(d=>(d.agent_id||0)===s.id),old=s.id&&s.version&&!s.extended;
  return (old?'<p class="mnone">This node runs IVM '+esc(s.version)+'. Update it to 1.0.7 or newer to run diagnoses from it.</p>':'<div class="dkinds">'+Object.entries(KIND).filter(k=>k[0]!=='config').map(([k,[t,d,i]])=>'<button type="button" class="dkind" data-ins="new" data-k="'+k+'" data-src="'+s.id+'"'+(s.state!=='online'?' disabled':'')+'>'+ic(i)+'<span><b>'+t+'</b><small>'+d+'</small></span></button>').join('')+'</div>')
    +(mine.length?'<h3>Earlier results</h3><div class="rows" data-keyed>'+mine.slice(0,8).map(drow).join('')+'</div>':'<p class="small">A diagnosis runs once, when you start it. Nothing has been run from here yet.</p>')}
const table=(h,r)=>r?.length?'<div class="dtable" tabindex="0" role="region" aria-label="Measured values"><table><thead><tr>'+h.map(x=>'<th scope="col">'+esc(x)+'</th>').join('')+'</tr></thead><tbody>'+r.map(x=>'<tr>'+x.map(y=>'<td>'+esc(y)+'</td>').join('')+'</tr>').join('')+'</tbody></table></div>':'';
function report(d){const [t,c]=dstate(d),r=d.report;
  return '<div class="between"><div class="grow"><b class="ink">'+esc(d.subject)+'</b><small>From '+esc(srcName(d.agent_id||0))+' · '+esc(U.time(d.created_ms,true,true))+'</small></div>'+U.chip(t,c,'bg')+'</div>'
    +(open(d)?'<p class="mnone"><span class="busyline"></span>'+(d.agent_id?'The node starts this with its next report, within half a minute.':'Measuring…')+'</p>'+U.btn('data-ins="cancel" data-v="'+d.id+'"','Stop','close','wide')
      :(r?'<p class="ink dsum">'+esc(r.summary)+'</p>'+table(r.head,r.rows)+(r.measured?.length?'<h3>Measured</h3>'+U.stats(r.measured.map(m=>[esc(m[0]),esc(m[1])])):'')+(r.estimated?.length?'<h3>Estimated from it</h3>'+U.stats(r.estimated.map(m=>[esc(m[0]),esc(m[1])])):'')+list('How to read this',r.notes)+list('Not known',r.missing)
        :'<p class="mnone">'+esc(d.error||(d.state==='cancelled'?'Stopped before it finished.':'The source sent no report. It may have gone offline.'))+'</p>')
      +'<div class="flex mdelbtns">'+U.btn('data-ins="again" data-v="'+d.id+'"','Run again','refresh')+U.btn('data-ins="drop" data-v="'+d.id+'"','Delete','trash')+'</div>')}
let shown=0;
async function show(id){shown=id;IVMApp.show(benches.some(x=>x.id===id)||by('benchForm')?'Benchmark':'Diagnosis','<div id="insReport"><p class="mnone">Loading…</p></div>');
  while(shown===id&&by('insReport')){const g=await api('GET','api/v1/diagnostics/'+id).catch(()=>null),d=g?.status===200?g.body:g?.status===404?null:{id,state:'running',subject:'',created_ms:Date.now(),kind:''},el=by('insReport');if(!el||shown!==id)return;
    const h=d?report(d):'<p class="mnone">This diagnosis was deleted.</p>';if(el._h!==h){el._h=h;el.innerHTML=h}
    if(!d||!open(d))break;await new Promise(f=>setTimeout(f,1500))}
  await loadDiags();window.IVMMonitors?.repaint?.();if(bcfg)loadBench()}
const SPEED={download:'https://speed.cloudflare.com/__down?bytes=50000000',upload:'https://speed.cloudflare.com/__up'};
let ctx={};
function ask(o){ctx=o;const opt=(a,v)=>a.map(([k,t])=>'<option value="'+esc(k)+'"'+(String(k)===String(v)?' selected':'')+'>'+esc(t)+'</option>').join(''),p=o.params||{};
  IVMApp.show('New diagnosis','<form id="insForm" novalidate autocomplete="off"><div class="fgrid"><div class="fl"><span class="lab">Diagnosis</span><select name="kind">'+opt(Object.entries(KIND).filter(k=>k[0]!=='config').map(([k,v])=>[k,v[0]]),o.kind)+'</select></div>'
    +'<div class="fl"><span class="lab">Run from</span><select name="src">'+opt(sources.filter(s=>s.state==='online'&&(!s.id||s.extended)).map(s=>[s.id,s.name]),o.src||0)+'</select></div></div><p class="small" data-what></p>'
    +'<label class="fl"><span class="lab">Destination</span><input name="host" spellcheck="false" autocapitalize="off" maxlength="253" data-examples="example.com" value="'+esc(p.host||'')+'" aria-describedby="insErr"></label>'
    +'<div class="fgrid"><div class="fl" data-for="route mtu dns server_name load"><span class="lab">Address family</span><select name="family">'+opt([['v4','IPv4'],['v6','IPv6']],p.family||'v4')+'</select></div>'
    +'<label class="fl" data-for="dns server_name families"><span class="lab">Port of the service</span><input name="port" inputmode="numeric" maxlength="5" value="'+esc(p.port||443)+'"></label>'
    +'<div class="fl" data-for="route"><span class="lab">Packets per router</span><select name="rounds">'+opt([[5,'5, quick'],[10,'10'],[30,'30, better loss rate']],p.rounds||10)+'</select></div></div>'
    +'<div data-for="load"><label class="fl"><span class="lab">Download from <em>https, optional</em></span><input name="download" spellcheck="false" maxlength="500" value="'+esc(p.download??(p.host?'':SPEED.download))+'"></label>'
    +'<label class="fl"><span class="lab">Upload to <em>https, optional</em></span><input name="upload" spellcheck="false" maxlength="500" value="'+esc(p.upload??(p.host?'':SPEED.upload))+'"></label>'
    +'<div class="fl"><span class="lab">Use at most</span><select name="max_mb">'+opt([[10,'10 MB'],[25,'25 MB'],[50,'50 MB'],[100,'100 MB'],[200,'200 MB']],p.max_mb||25)+'</select></div></div>'
    +'<p class="small" data-traffic></p><p class="ferr" id="insErr" role="alert"></p><button class="btn primary wide" type="submit">Start</button><small class="center">Only test destinations you are allowed to test. IVM does not scan and does not change anything.</small></form>');
  const f=by('insForm');for(const [k,t] of [['kind','Diagnosis'],['src','Run from'],['family','Address family'],['rounds','Packets per router'],['max_mb','Use at most']])IVMPop.select(f.elements[k],t);form(f)}
function form(f){const k=f.elements.kind.value;f.querySelector('[data-what]').textContent=KIND[k][1];for(const e of f.querySelectorAll('[data-for]'))e.hidden=!e.dataset.for.split(' ').includes(k);
  f.querySelector('[data-traffic]').textContent=k==='load'?'This uses up to '+f.elements.max_mb.value+' MB of traffic and fills the connection for up to 20 seconds. Users of this server may notice it.':'This sends only a few small packets.'}
async function start(f){const v=k=>f.elements[k].value.trim(),k=v('kind'),has=n=>!f.elements[n].closest('[data-for]').hidden,b=f.querySelector('[type=submit]'),params={host:v('host')},src=+v('src');
  if(has('family'))params.family=v('family');if(has('port'))params.port=+v('port')||0;if(has('rounds'))params.rounds=+v('rounds');
  if(k==='load'){if(v('download'))params.download=v('download');if(v('upload'))params.upload=v('upload');params.max_mb=+v('max_mb')}
  if(!params.host){by('insErr').textContent='Enter a host name or an IP address.';f.elements.host.focus();return}
  b.disabled=true;const r=await api('POST','api/v1/diagnostics',{kind:k,params,agent_id:src||null,target_id:ctx.target||null,approved:true}).catch(()=>null);if(!f.isConnected)return;b.disabled=false;
  if(r?.status===202)return show(r.body.id);const m=r?.body.message||'IVM could not be reached. Try again.';by('insErr').textContent=m[0].toUpperCase()+m.slice(1)+'.'}
// Diagnoses that fit a monitor.
function forMonitor(x){const t=x.target,name=!/^[\d.]+$|:/.test(t.host.split('@')[0]);
  return U.box(U.title('Diagnose')+'<p class="small">Runs once from '+esc(srcName(t.agent_id||0))+'.</p><div class="flex wrap dbtns">'+['route','mtu',...(name?['dns','families',...(t.protocol==='icmp'?[]:['server_name'])]:[])].map(k=>U.btn('data-ins="target" data-k="'+k+'" data-id="'+t.id+'"',KIND[k][0],KIND[k][2])).join('')+'</div>')}

// ---- benchmark of a VPN configuration ---------------------------------------------
let bcfg='',bplan=null;
const benchUrls=p=>'<label class="fl"><span class="lab">Download from <em>https, optional</em></span><input name="download" spellcheck="false" maxlength="500" value="'+esc(p?p.download||'':SPEED.download)+'"></label><label class="fl"><span class="lab">Upload to <em>same server, optional</em></span><input name="upload" spellcheck="false" maxlength="500" value="'+esc(p?p.upload||'':SPEED.upload)+'"></label>';
const sel=(n,l,v)=>'<select name="'+n+'">'+l.map(([k,t])=>'<option value="'+k+'"'+(String(k)===String(v)?' selected':'')+'>'+t+'</option>').join('')+'</select>';
const MB=[[10,'10 MB'],[25,'25 MB'],[50,'50 MB'],[100,'100 MB'],[200,'200 MB']];
function benchHtml(){const s=bplan?.schedule;
  return '<div class="between cardHead"><h2>Quality benchmark</h2>'+U.btn('data-ins="bench"','Run benchmark','play')+'</div><p class="small">Measures connection time, throughput, latency under load and breaks with real traffic. It runs only when you start it or schedule it, and only from the Mother server.</p>'
    +(benches.length?'<div class="rows" data-keyed>'+benches.slice(0,6).map(d=>{const [t,c]=dstate(d);return U.brow('data-ins="report" data-v="'+d.id+'"','trend',esc(d.report?.rows?.length>1?d.report.rows.slice(1).map(r=>r[0]+' '+r[1]).join(' · '):d.report?.summary||d.error||t),esc(ago(d.created_ms))+(d.report?.summary?' · '+esc(d.report.summary):''),U.chip(t,c))}).join('')+'</div>':'<p class="mnone">No benchmark has run yet.</p>')
    +'<div class="between setting"><span class="grow"><b>Repeat</b><small>'+(s?'Every '+s.every_h+' h, up to '+s.params.max_mb+' MB each; all benchmarks together up to '+s.daily_mb+' MB a day':'Off')+'</small></span>'+U.btn('data-ins="bplan"',s?'Change':'Schedule','clock')+'</div>'}
async function loadBench(){const id=bcfg,r=await api('GET','api/v1/configs/'+encodeURIComponent(id)+'/benchmarks').catch(()=>null);if(id!==bcfg||r?.status!==200)return;benches=r.body.benchmarks;bplan=r.body;const el=by('cfgBench');if(el){const h=benchHtml();if(el._h!==h){el._h=h;el.innerHTML=h}}}
function bench(id){if(bcfg!==id){bcfg=id;benches=[];bplan=null}const el=by('cfgBench');if(!el)return;if(!el._h)el.innerHTML=el._h=benchHtml();loadBench()}
function askBench(plan){const s=bplan?.schedule,last=benches.find(b=>b.params?.max_mb)?.params,p=plan&&s?s.params:last;
  IVMApp.show(plan?'Repeat this benchmark':'Run benchmark','<form id="benchForm" novalidate autocomplete="off" data-plan="'+(plan?1:'')+'">'+benchUrls(p)
    +'<div class="fl"><span class="lab">Use at most</span>'+sel('max_mb',MB,p?.max_mb||25)+'</div>'
    +(plan?'<div class="fgrid"><div class="fl"><span class="lab">Repeat</span>'+sel('every_h',[[6,'Every 6 hours'],[12,'Every 12 hours'],[24,'Every day'],[168,'Every week']],s?.every_h||bplan?.every_h||24)+'</div><div class="fl"><span class="lab">All benchmarks, per day</span>'+sel('daily_mb',[[100,'100 MB'],[250,'250 MB'],[500,'500 MB'],[1000,'1 GB'],[5000,'5 GB']],s?.daily_mb||bplan?.daily_mb||250)+'</div></div><p class="small">Interval and daily limit apply to all scheduled benchmarks.</p>':'')
    +'<p class="small" data-traffic></p><p class="ferr" id="insErr" role="alert"></p><button class="btn primary wide" type="submit">'+(plan?'Save schedule':'Start')+'</button>'+(plan&&s?U.btn('data-ins="bstop"','Stop repeating','close','wide'):'')+'<small class="center">Use only a server that you may test against. Your VPN provider may count this traffic.</small></form>');
  const f=by('benchForm');for(const [k,t] of [['max_mb','Use at most'],['every_h','Repeat'],['daily_mb','Per day']])if(f.elements[k])IVMPop.select(f.elements[k],t);benchNote(f)}
function benchNote(f){const m=+f.elements.max_mb.value,h=+f.elements.every_h?.value;f.querySelector('[data-traffic]').textContent='Expected traffic: up to '+m+' MB'+(h?' per run, about '+Math.min(Math.round(m*24/h),+f.elements.daily_mb.value)+' MB a day at most':'')+'. The VPN server carries it twice, in and out. The connection is full for up to 20 seconds.'}
async function sendBench(f,off){const v=k=>f?.elements[k]?.value.trim()||null,plan=off||f.dataset.plan,b=f?.querySelector('[type=submit]'),body=off?{enabled:false}:{download:v('download'),upload:v('upload'),max_mb:+v('max_mb')};
  if(plan&&!off)Object.assign(body,{enabled:true,every_h:+v('every_h'),daily_mb:+v('daily_mb')});if(!plan)body.approved=true;if(b)b.disabled=true;
  const r=await api(plan?'PUT':'POST','api/v1/configs/'+encodeURIComponent(bcfg)+(plan?'/benchmark-schedule':'/benchmarks'),body).catch(()=>null);if(b)b.disabled=false;
  if(r?.status===202)return show(r.body.id);if(r?.status===200){by('sheet').close();return loadBench()}
  const m=r?.body.message||'IVM could not be reached. Try again.';if(by('insErr'))by('insErr').textContent=m[0].toUpperCase()+m.slice(1)+'.'}

// ---- quality of a whole source ---------------------------------------------------
function sourceQuality(s,items,all,head){
  const on=items.filter(x=>x.target.enabled),bad=on.filter(x=>['degraded','failed'].includes(x.state));
  const line=x=>{const f=x.families.find(f=>f.quality?.state===x.state)||x.families[0]||{},w=because(f.quality);return U.row('network/'+x.target.id,'',esc(x.target.name),esc(w.join(' · ')||(x.state==='failed'?head(x):'')),U.chip(x.state==='failed'?'Failing':'Degraded',x.state==='failed'?'bad':'warn'))};
  const q=x=>x.families.map(f=>f.quality).find(q=>q?.baseline)||null;
  // The same destination measured from several places.
  const key=x=>[x.target.protocol,x.target.host,x.target.port,x.target.path].join('|'),m=new Map();for(const x of all)if(q(x))(m.get(key(x))||m.set(key(x),[]).get(key(x))).push(x);
  const cmp=on.filter(x=>q(x)&&(m.get(key(x))||[]).length>1).slice(0,12).map(x=>{const mine=q(x).baseline.ms,o=m.get(key(x)).filter(y=>y!==x).map(y=>({n:srcName(y.target.agent_id||0),v:q(y).baseline.ms})).sort((a,b)=>a.v-b.v);return [x.target.name,ms(mine),o.slice(0,3).map(y=>y.n+' '+ms(y.v)).join(', ')]});
  const base=on.filter(q).length;
  return (bad.length?'<div class="rows">'+bad.map(line).join('')+'</div>':'<p class="mnone">'+(on.length?'Nothing is worse than usual here.':'No active monitor runs from here.')+'</p>')
    +(cmp.length?'<h3>Usual latency compared with other sources</h3>'+table(['Monitor','From here','From elsewhere'],cmp)+'<p class="small">If only one source is slow, look at that source’s network. If all are, look at the destination.</p>':'')
    +(on.length?'<p class="small">'+base+' of '+on.length+' monitors have enough history (30 successful checks) to know what is usual. Until then only failures and packet loss are judged.</p>':'')}

// ---- sources ---------------------------------------------------------------------
let sources=[{id:0,name:'Mother server',state:'online',now:{},incidents:{}}];
async function load(){const [a]=await Promise.all([api('GET','api/v1/sources').catch(()=>null),loadDiags()]);if(a?.status===200)sources=a.body.sources.map(s=>s.id?s:{...s,name:'Mother server',label:s.name});return sources}
const srcName=id=>sources.find(s=>s.id===id)?.name||(id?'Removed node':'Mother server');

// ---- default monitors --------------------------------------------------------------
let prof=null;
async function renderProvision(msg=''){const el=by('provision');if(!el)return;const r=await api('GET','api/v1/provision').catch(()=>null);if(r?.status!==200||!by('provision'))return;prof=r.body;
  const p=prof.profile,iv=[[30,'30 s'],[60,'1 min'],[300,'5 min'],[900,'15 min']];
  el.innerHTML='<p class="small">A new node gets these monitors when it pairs. Changes also reach nodes that already have them, except monitors you edited, paused or deleted.</p>'
    +U.toggle('data-ins="ptoggle"','Create for new nodes','',p.enabled)+'<form id="provForm" class="prows">'+p.items.map((i,n)=>'<div class="row"><label class="row tgl"><span class="grow"><b class="clip">'+esc(i.name)+'</b><small class="clip">'+esc((PROTO[i.protocol]||i.protocol)+' · '+i.host)+'</small></span><input type="checkbox" role="switch" name="on'+n+'" aria-label="'+esc(i.name)+'"'+(i.enabled?' checked':'')+'><i class="switch" aria-hidden="true"></i></label><select name="iv'+n+'" aria-label="Interval of '+esc(i.name)+'">'+(iv.some(x=>x[0]===i.interval_s)?iv:[...iv,[i.interval_s,i.interval_s+' s']]).map(([v,t])=>'<option value="'+v+'"'+(v===i.interval_s?' selected':'')+'>'+t+'</option>').join('')+'</select></div>').join('')
    +'<div class="flex wrap mdelbtns"><button class="btn primary" type="submit">Save</button>'+U.btn('data-ins="preset"','Restore default profile','refresh')+'</div></form><p class="small" role="status" id="pres">'+esc(msg)+'</p>'}
const told=d=>[d.created&&d.created+' created',d.updated&&d.updated+' updated',d.left_edited&&d.left_edited+' edited by you, unchanged',d.left_deleted&&d.left_deleted+' deleted by you, not created again',d.already&&d.already+' existed already'].filter(Boolean).join(', ')||'nothing to change';
async function save(p){const r=await api('PUT','api/v1/provision',p).catch(()=>null);renderProvision(r?.status===200?'Saved: '+told(r.body.applied)+'.':r?.body.message||'Not saved. Try again.')}
async function provide(id,restore){const r=await api('POST','api/v1/provision/'+id,{restore}).catch(()=>null);IVMApp.toast(r?.status===200?'Default monitors: '+told(r.body.applied):r?.body.message||'IVM could not be reached. Try again.');window.IVMMonitors?.refresh?.()}
function askProvide(s){IVMApp.show('Default monitors','<p class="ink"><b>'+esc(s.name)+'</b></p><p>Adds IVM’s small standard checks (ping, DNS, HTTPS, HTTP/3 and clock) against several public providers. Your own monitors stay as they are.</p><p>“Restore” also brings back default monitors that you deleted, edited or paused here.</p><div class="flex mdelbtns">'+U.btn('data-ins="provide" data-src="'+s.id+'"','Add missing','add','primary')+U.btn('data-ins="provide" data-restore data-src="'+s.id+'"','Restore all','refresh')+'</div>')}

document.addEventListener('submit',e=>{const f=e.target;if(f.id==='benchForm'){e.preventDefault();sendBench(f)}if(f.id==='insForm'){e.preventDefault();start(f)}
  if(f.id==='provForm'){e.preventDefault();const p=prof.profile;save({...p,items:p.items.map((i,n)=>({...i,enabled:f.elements['on'+n].checked,interval_s:+f.elements['iv'+n].value}))})}});
document.addEventListener('change',e=>{if(e.target.form?.id==='benchForm')benchNote(e.target.form);if(e.target.form?.id==='insForm')form(e.target.form)});
document.addEventListener('click',async e=>{
  const g=e.target.closest('[data-insr]');if(g&&ch){ch={...ch,range:g.dataset.insr};return chart()}
  const b=e.target.closest('[data-ins]');if(!b)return;const a=b.dataset.ins,id=+b.dataset.v,d=diags.find(x=>x.id===id);
  if(a==='copy'){try{await navigator.clipboard.writeText(b.dataset.c);IVMApp.toast('Command copied')}catch{getSelection().selectAllChildren(b.parentElement.querySelector('code'))}return}
  if(a==='chart'){ch={src:b.dataset.src,k:b.dataset.k,range:'24H'};IVMApp.show(srcName(+b.dataset.src),'<div id="insChart"><p class="mnone">Loading…</p></div>');return chart()}
  if(a==='new')return ask({kind:b.dataset.k,src:+b.dataset.src});
  if(a==='target'){const x=window.IVMMonitors?.find(b.dataset.id);if(!x)return;const t=x.target,web=['http','https','http2','http3','websocket','doh'].includes(t.protocol);return ask({kind:b.dataset.k,src:t.agent_id||0,target:t.id,params:{host:t.host.split('@')[0],family:t.families==='v6'?'v6':'v4',port:t.port||(web?443:undefined)}})}
  if(a==='report')return show(id);
  if(a==='bench'||a==='bplan')return askBench(a==='bplan');
  if(a==='bstop')return sendBench(null,true);
  if(a==='cancel'){b.disabled=true;await api('POST','api/v1/diagnostics/'+id+'/cancel').catch(()=>null);return show(id)}
  if(a==='drop'){await api('DELETE','api/v1/diagnostics/'+id).catch(()=>null);shown=0;by('sheet').close();await loadDiags();if(bcfg)loadBench();window.IVMMonitors?.repaint?.();return}
  if(a==='again'&&!d){const x=benches.find(x=>x.id===id);if(x)return askBench(false)}
  if(a==='again'&&d)return ask({kind:d.kind,src:d.agent_id||0,target:d.target_id,params:d.params});
  if(a==='provide'){by('sheet').close();return provide(b.dataset.src,b.hasAttribute('data-restore'))}
  if(a==='ptoggle')return save({...prof.profile,enabled:!prof.profile.enabled});
  if(a==='preset')return save(prof.defaults);
});
document.addEventListener('ivm-render',e=>{if(e.detail==='settings')renderProvision().catch(()=>{})});
if(by('provision'))renderProvision().catch(()=>{});
return {bench,PROTO,api,load,list:()=>sources,srcName,because,explain,quality,readings,diagnoses,sourceQuality,forMonitor,askProvide};
})();
