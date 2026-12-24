"use strict";
// VPN Panels: list, one page per panel, one page per node, Connect Panel and
// the supported-panels list. Credentials are sent once over the
// authenticated session; the API never returns them. Every number shown
// comes from the panel's own read-only API or from IVM's stored samples.
(()=>{
const by=id=>document.getElementById(id),U=window.UI;
const T=window.Timeline;
const esc=x=>String(x??'').replace(/[&<>"']/g,c=>({'&':'&amp;','<':'&lt;','>':'&gt;','"':'&quot;',"'":'&#39;'}[c]));
const fmt=n=>n==null?'—':Number(n).toLocaleString('en-US');
const bytes=n=>{if(n==null)return '—';const u=['B','KB','MB','GB','TB','PB'];let i=0,v=Number(n);while(v>=1024&&i<u.length-1){v/=1024;i++}return v.toFixed(i?1:0)+' '+u[i]};
const pct=v=>v==null||!isFinite(v)?'—':v.toFixed(v>=99.95?0:1)+'%';
const dur=s=>T.dur(s*1000);
const ago=ms=>T.ago(ms);
const hm=ms=>T.hm(ms);
const STATE={ok:['isok','Connected'],stale:['','Stale'],failed:['isbad','Not connected'],pending:['unknown','Waiting'],disabled:['unknown','Paused']};
const NODE={online:['isok','Online'],offline:['isbad','Offline'],error:['isbad','Error'],connecting:['iswarn','Connecting'],limited:['iswarn','Limited'],disabled:['unknown','Paused'],unknown:['unknown','Unknown']};
const CC={isok:'mint',iswarn:'warn',isbad:'bad'};
const pill=([c,l],bg='')=>U.chip(l,CC[c]||'muted',bg);
const trends=new Map();// panel id → {at, online[]} from stored reads
const RANGES=[[3600,'1h'],[21600,'6h'],[86400,'24h'],[604800,'7d'],[2592000,'30d']];
const NRANGES=[['6h',6*36e5,'6H'],['12h',12*36e5,'12H'],['24h',864e5,'24H'],['7d',7*864e5,'7D'],['30d',30*864e5,'30D']];
let csrf='',data=null,detail=null,view='list',tab='overview',range=86400,busy=false,timer=0,loadGen=0,detailErr='';
let nodes=null,nodesFor=0,filter='all';
let hist=null,histKey='',nq={r:'24h',end:null,m:'tp',ev:null},openEv=new Set(),reveal=true;

async function token(){
  if(csrf)return csrf;
  const r=await fetch('api/v1/session',{credentials:'same-origin',cache:'no-store'});
  if(r.status===401){document.dispatchEvent(new CustomEvent('ivm-session-expired'));throw new Error('signed out')}
  csrf=(await r.json()).csrf||'';return csrf;
}
async function api(method,path,body){
  const h={'Accept':'application/json'};
  if(method!=='GET'){h['X-CSRF-Token']=await token();h['Content-Type']='application/json'}
  const r=await fetch(path,{method,headers:h,credentials:'same-origin',cache:'no-store',body:body?JSON.stringify(body):undefined});
  if(r.status===401){document.dispatchEvent(new CustomEvent('ivm-session-expired'));throw new Error('signed out')}
  let j={};try{j=await r.json()}catch{}
  return {status:r.status,body:j};
}
const root=()=>by('panelsView');

// ------------------------------------------------------------- routing
// #panels · #panels/connect · #panels/compat · #panels/panel/3[/nodes]
// #panels/panel/3/node/<id>?r=24h&end=<ms>&m=tp&ev=<kind:start>
function hashFor(v){
  if(v==='list')return '#panels';
  if(v==='connect'||v==='compat')return '#panels/'+v;
  if(v.startsWith('panel:'))return '#panels/panel/'+v.split(':')[1]+(tab!=='overview'?'/'+tab:'');
  if(v.startsWith('node:')){const [,p,...n]=v.split(':');const q=new URLSearchParams();
    if(nq.r!=='24h')q.set('r',nq.r);if(nq.end)q.set('end',nq.end);if(nq.m!=='tp')q.set('m',nq.m);if(nq.ev)q.set('ev',nq.ev);
    const qs=q.toString();return `#panels/panel/${p}/node/${encodeURIComponent(n.join(':'))}${qs?'?'+qs:''}`}
  return '#panels';
}
function fromHash(){
  const h=location.hash,[path,qs]=h.split('?');
  let m=path.match(/^#panels\/panel\/(\d+)\/node\/([^/?]+)$/);
  if(m){const q=new URLSearchParams(qs||'');
    nq={r:NRANGES.some(x=>x[0]===q.get('r'))?q.get('r'):'24h',end:+q.get('end')||null,m:['tp','cpu','mem'].includes(q.get('m'))?q.get('m'):'tp',ev:q.get('ev')||null};
    let id;try{id=decodeURIComponent(m[2])}catch{id=m[2]}return 'node:'+m[1]+':'+id}
  m=path.match(/^#panels\/panel\/(\d+)(?:\/(overview|nodes|traffic|users|history|settings))?$/);
  if(m){tab=m[2]||'overview';return 'panel:'+m[1]}
  m=path.match(/^#panels\/(connect|compat)$/);
  return m?m[1]:'list';
}
function go(v,t){
  if(window.IVMNav)IVMNav.save();
  const same=v===view;view=v;
  if(v.startsWith('panel:')){tab=t||'overview';if(!same)detail=null}
  if(v.startsWith('node:')){nq={r:nq.r||'24h',end:null,m:'tp',ev:null};hist=null;histKey='';openEv=new Set();reveal=true}
  const h=hashFor(v);const dir=Math.sign(IVMFx.depth(h)-IVMFx.depth(location.hash));if(location.hash!==h)history.pushState(null,'',h);
  by('nodePage')?.remove();
  draw();if(!same)IVMFx.enter(root(),dir);load();window.scrollTo(0,0);
}
function replaceHash(){const h=hashFor(view);if(location.hash!==h)history.replaceState(history.state,'',h)}

// ------------------------------------------------------------- list view
function nodeCounts(x){const n=x.snapshot?.nodes;return n?{on:n.connected,all:n.total}:null}
// Totals come only from panels whose newest read succeeded and is fresh:
// stale, failed and paused snapshots are shown on their cards, not summed.
function fresh(x){return x.state==='ok'&&!!x.snapshot}
function banner(){
  const ps=data.panels,good=ps.filter(fresh),ok=good.length,active=ps.filter(x=>x.state!=='disabled').length;
  const sum=f=>{const v=good.map(f).filter(x=>x!=null);return v.length?v.reduce((a,b)=>a+b,0):null};
  const on=sum(x=>x.snapshot.nodes?.connected),all=sum(x=>x.snapshot.nodes?.total),users=sum(x=>x.snapshot.users?.online);
  const bad=ok<active,nodeBad=all!=null&&on<all,paused=ps.length-active;
  const cls=bad?'isbad':nodeBad?'iswarn':'isok';
  const head=!active?'All panels paused':bad?`${active-ok} of ${active} panels not connected`:nodeBad?`${fmt(on)} of ${fmt(all)} nodes online`:active===1?'Panel connected':`All ${active} panels connected`;
  const cover=bad&&ok?`totals from ${ok} of ${active} panels`:'';
  const right=[all!=null&&!nodeBad?`${fmt(on)} of ${fmt(all)} nodes online`:'',users!=null?`${fmt(users)} users online`:'',cover,paused?`${paused} paused`:''].filter(Boolean).join(' · ');
  return `<div id="psum" class="notice ${cls==='isok'?'nok':cls==='iswarn'?'nwarn':''}" role="status"><span class="mark">${U.ic(cls==='isok'?'check':'warn')}</span><span class="grow"><b>${head}</b>${right?`<small>${right}</small>`:''}</span></div>`;
}
function card(x){
  const p=x.panel,s=x.snapshot,u=s?.users||{},last=x.recent?.at(-1),nc=nodeCounts(x);
  const nodeBad=nc&&nc.on<nc.all&&x.state==='ok';
  const st=nodeBad?['iswarn',`${nc.all-nc.on} node${nc.all-nc.on>1?'s':''} offline`]:(STATE[x.state]||STATE.pending),tr=trends.get(p.id)?.online;
  return `<a class="card pad stack pcard" href="#panels/panel/${p.id}" data-pact="open" data-id="${p.id}">${U.title(esc(p.name),pill(st,'bg'))}
    <small>${esc(x.kind_label)} · API ${last?.latency_ms!=null?Math.round(last.latency_ms)+' ms':'—'} · synced ${ago(x.last_ok_ms)}</small>
    ${s?.device?deviceNums(s):s?`<div class="panelNums"><div><small>Online</small>${U.stat(fmt(u.online))}</div><div><small>Active</small>${U.stat(fmt(u.active))}</div><div><small>Nodes up</small>${U.stat(nc?fmt(nc.on)+' / '+fmt(nc.all):'—')}</div></div>`:'<p>Collecting history</p>'}
    ${tr&&tr.filter(v=>v!=null).length>1?U.spark(tr):''}
    ${x.last_error&&(x.state!=='ok'||x.last_error.kind==='persistence')?`<p class="small bad">${esc(x.last_error.message||x.last_error.kind)}</p>`:''}
    <div class="between mini">View panel ${U.ic('next')}</div></a>`;
}
// A router: load, memory and what it is, instead of users and nodes.
const isIf=id=>String(id).startsWith('if:');
function deviceNums(s){const h=s.remote_host||{},d=s.device;
  return `<div class="panelNums"><div><small>CPU</small>${U.stat(pct(h.cpu_pct))}</div><div><small>Memory</small>${U.stat(pct(h.mem_pct))}</div><div><small>Uptime</small>${U.stat(h.uptime_s!=null?dur(h.uptime_s):'—')}</div></div>${d.model?`<small>${esc(d.model)}${d.uplinks?.length?' · internet over '+esc(d.uplinks.join(', ')):''}</small>`:''}`}
// Online-users trend per panel from stored reads, refetched whenever the
// panel's newest read changes (not on a fixed timer that hides new samples).
async function loadTrends(){if(!data)return;let changed=false;
  for(const x of data.panels){const c=trends.get(x.panel.id),last=x.recent?.at(-1)?.ts_ms??0;if(c&&c.last===last)continue;
    try{const r=await api('GET',`api/v1/panels/${x.panel.id}/history?range=86400`);
      if(r.status===200)trends.set(x.panel.id,{last,online:(r.body.series||[]).map(p=>p.online??null)});
      else trends.set(x.panel.id,{last:-1,online:c?.online,err:true});changed=true}
    catch{trends.set(x.panel.id,{last:-1,online:c?.online,err:true});changed=true}}
  if(changed&&view==='list')draw()}
function listView(){
  if(!data)return '<section class="card pad full"><div class="skel tlskel"></div></section>';
  const nOk=data.panels.filter(fresh).length,n=data.panels.length;
  const head=`<div class="between"><span class="muted">${nOk===n?`${n} connected`:`${nOk} of ${n} connected`}</span>${U.btn('data-pact="go" data-v="connect"','Connect Panel','add','primary')}</div>`;
  if(!data.panels.length)return U.stack(head+U.box(U.title('No panel connected')+`<p class="small">IVM reads users, nodes and traffic with a read-only account and never changes the panel.</p><div class="flex wrap">${U.btn('data-pact="go" data-v="connect"','Connect Panel','add','primary')}${U.btn('data-pact="go" data-v="compat"','Supported panels','info')}</div>`));
  return U.stack(head+banner()+`<div class="rack pcards">${data.panels.map(card).join('')}</div><div>${U.btn('data-pact="go" data-v="compat"',`Supported panels (${data.catalog_total})`,'info')}</div>`);
}

// ----------------------------------------------------------- panel view
function series(key){return (detail?.series||[]).map(p=>p[key]??null)}
function labels(){return (detail?.series||[]).map(p=>hm(p.t))}
// Throughput is computed by the server from every stored read before the
// series is thinned, so resets, gaps and peaks are not lost here.
function rates(key){return (detail?.series||[]).map(p=>p[key+'_mbps']??null)}
function chartBox(id,title,legend=''){return `<section class="card pad full">${U.title(title,legend)}<div class="histplot" id="${id}"></div></section>`}
function kv(rows){return U.stats(rows.filter(r=>r).map(([k,v,t])=>[k,v+(t?`<small>${esc(t)}</small>`:'')]))}
function routerTab(x,s){
  const d=s.device,h=s.remote_host||{},last=detail.series.at(-1),na='Not available',use=(v,a,b)=>v==null?na:pct(v)+(b?` · ${bytes(a)} / ${bytes(b)}`:'');
  const sum=a=>a.reduce((n,p)=>n+p[1],0),up=(d.vpn||[]).filter(v=>v.state==='up').length;
  return `<section class="card pad half"><h2>Router</h2>${kv([['Status',pill(STATE[x.state]||STATE.pending)],['Model',d.model?esc(d.model):na],d.identity&&['Name',esc(d.identity)],['RouterOS',s.version?esc(s.version):na],['Uptime',h.uptime_s!=null?dur(h.uptime_s):na],['24 h availability',detail.reads>=12?pct(detail.availability_24h):`collecting · ${fmt(detail.reads)} reads`]])}${x.last_error&&(x.state!=='ok'||x.last_error.kind==='persistence')?`<p class="note ivm-warn"><b>${esc(x.last_error.message||'')}</b><br>${esc(x.last_error.action||'')}</p>`:''}</section>
  <section class="card pad half"><h2>Resources</h2>${kv([['CPU',use(h.cpu_pct)],['Memory',use(h.mem_pct,h.mem_used,h.mem_total)],['Storage',h.disk_total?use(h.disk_used/h.disk_total*100,h.disk_used,h.disk_total):na],['Temperature',d.temperature_c!=null?Math.round(d.temperature_c)+' °C':na],['API response',last?.lat!=null?Math.round(last.lat)+' ms':'—']])}</section>
  <section class="card pad half"><h2>Internet traffic</h2>${s.traffic?kv([['Interface',esc(d.uplinks.join(', '))],['Download',bytes(s.traffic.down_bytes)],['Upload',bytes(s.traffic.up_bytes)]])+'<p class="note">Counted by the router since it started. Speed over time is under Traffic.</p>':'<p class="note">IVM found no interface that carries the default route.</p>'}</section>
  <section class="card pad half"><h2>Sessions</h2>${kv([['PPP sessions',d.ppp?fmt(sum(d.ppp)):na],['Hotspot users',d.hotspot!=null?fmt(d.hotspot):na],['VPN connections',d.vpn?.length?`${up} of ${d.vpn.length} up`:'None']])}</section>
  ${s.unavailable?.length?`<section class="card pad full"><details class="ivm-more"><summary>Not available from this router (${s.unavailable.length})</summary><ul>${s.unavailable.map(v=>`<li>${esc(v)}</li>`).join('')}</ul></details></section>`:''}`;
}
const LINK={up:['isok','Up'],down:['isbad','Down'],idle:['unknown','Idle'],disabled:['unknown','Off'],unknown:['unknown','Unknown']};
function interfacesTab(pid,s){
  const a=s.device.interfaces||[];
  if(!a.length)return '<section class="card pad full"><p class="note">The router did not report its interfaces, or the account may not read them.</p></section>';
  const line=i=>[esc(i.kind),i.down_bps!=null?`${T.mbps(i.down_bps)} ↓ ${T.mbps(i.up_bps)} ↑`:'',i.errors?`${fmt(i.errors)} errors`:'',i.drops?`${fmt(i.drops)} drops`:'',s.device.uplinks?.includes(i.name)?'internet':''].filter(Boolean).join(' · ');
  return `<section class="card pad full nlist">${U.title('Interfaces',`<small>${a.filter(i=>i.state==='up').length} of ${a.length} up</small>`)}
    <div class="rows nrows">${a.map(i=>i.tracked?U.brow(`data-pact="nodepage" data-id="${pid}" data-v="${esc('if:'+i.name)}"`,'',esc(i.name),line(i),pill(LINK[i.state]||LINK.unknown)):`<div class="row"><span class="grow"><b class="clip">${esc(i.name)}</b><small class="clip">${line(i)}</small></span>${pill(LINK[i.state]||LINK.unknown)}</div>`).join('')}</div>
    <p class="note">Open an interface to see its traffic over time.${a.some(i=>!i.tracked&&i.state!=='disabled')?' IVM keeps the history of the first 16.':''}${s.device.more_interfaces?` ${fmt(s.device.more_interfaces)} more are not listed.`:''} Errors and drops are counted by the router since it started.</p></section>`;
}
function linksTab(s){
  const d=s.device,v=d.vpn||[];
  return `<section class="card pad half"><h2>VPN connections</h2>${v.length?`<div class="rows">${v.map(l=>`<div class="row"><span class="grow"><b class="clip">${esc(l.name)}</b><small class="clip">${esc(l.kind)}${l.handshake_s!=null?` · last handshake ${dur(l.handshake_s)} ago`:''}</small></span>${pill(LINK[l.state]||LINK.unknown)}</div>`).join('')}</div>${v.some(l=>l.state==='idle')?'<p class="note">Idle: no WireGuard handshake in the last 3 minutes. The peer may be off, or just not sending anything.</p>':''}`:'<p class="note">No VPN connections on this router, or the account may not read them.</p>'}</section>
  <section class="card pad half"><h2>Sessions</h2>${kv([...(d.ppp?(d.ppp.length?d.ppp.map(([k,n])=>[esc(k),fmt(n)]):[['PPP sessions','0']]):[['PPP sessions','Not available']]),['Hotspot users',d.hotspot!=null?fmt(d.hotspot):'Not available']])}</section>`;
}
function overviewTab(x,s){
  if(s?.device)return routerTab(x,s);
  const u=s?.users||{},h=s?.remote_host,last=detail.series.at(-1);
  const users=[['Online',u.online],['Active',u.active],['Total',u.total],['Disabled',u.disabled],['Expired',u.expired],['Data limit reached',u.limited],['On hold',u.on_hold]].filter(r=>r[1]!=null);
  const res=[];
  if(h){if(h.cpu_pct!=null)res.push(['CPU',pct(h.cpu_pct)]);
    if(h.mem_pct!=null)res.push(['Memory',pct(h.mem_pct)+(h.mem_total?` · ${bytes(h.mem_used)} / ${bytes(h.mem_total)}`:'')]);
    if(h.disk_total)res.push(['Disk',pct(h.disk_used/h.disk_total*100)+` · ${bytes(h.disk_used)} / ${bytes(h.disk_total)}`]);
    if(h.uptime_s!=null)res.push(['Uptime',dur(h.uptime_s)])}
  return `<section class="card pad half"><h2>Connection</h2>${kv([['Status',pill(STATE[x.state]||STATE.pending)],['API response',last?.lat!=null?Math.round(last.lat)+' ms':'—'],['Last sync',ago(x.last_ok_ms)],['24 h availability',detail.reads>=12?pct(detail.availability_24h):`collecting · ${fmt(detail.reads)} reads`],s?.version&&['Panel version',esc(s.version)],(s?.core_version||s?.core_running!=null)&&['Core',esc(s.core_version||'')+(s.core_running==null?'':s.core_running?' · running':' · stopped')]])}${x.last_error&&(x.state!=='ok'||x.last_error.kind==='persistence')?`<p class="note ivm-warn"><b>${esc(x.last_error.message||'')}</b><br>${esc(x.last_error.action||'')}</p>`:''}</section>
  <section class="card pad half"><h2>Users</h2>${users.length?kv(users.map(([k,v])=>[k,fmt(v)])):'<p class="note">No user counts reported.</p>'}${s?.online_window?`<p class="note">Online means ${esc(s.online_window)}.</p>`:''}</section>
  <section class="card pad half"><h2>Traffic volume</h2>${s?.traffic?kv([['Upload',bytes(s.traffic.up_bytes)],['Download',bytes(s.traffic.down_bytes)],['Total',bytes(s.traffic.up_bytes+s.traffic.down_bytes)]])+`<p class="note">${esc(s.traffic.scope)}. Panel-wide totals, not per node.</p>`:'<p class="note">This panel does not report traffic totals.</p>'}</section>
  <section class="card pad half"><h2>Panel host</h2>${res.length?kv(res)+`<p class="note">The panel's server, not this IVM server.</p>`:'<p class="note">This panel does not report its own host resources.</p>'}</section>
  ${s?.unavailable?.length?`<section class="card pad full"><details class="ivm-more"><summary>Not reported by this panel (${s.unavailable.length})</summary><ul>${s.unavailable.map(v=>`<li>${esc(v)}</li>`).join('')}</ul></details></section>`:''}`;
}
// A node needs attention when the panel says it is down, its traffic is in
// an open drop, or its state is unclear.
function severity(n){if(['offline','error'].includes(n.state))return 0;if(n.open_event==='traffic_drop')return 1;if(n.state!=='online')return 2;return 3}
function nodeLine(n){
  const e=n.latest_event;
  if(['offline','error'].includes(n.state))return e?.kind==='offline'&&!e.end_ms?`<span class="red">Offline since ${T.when(e.start_ms)}</span>${e.last_ok_ms?` · last seen ${T.when(e.last_ok_ms)}`:''}`:`<span class="red">${esc(n.message||'Offline')}</span>`;
  if(n.open_event==='traffic_drop'&&e)return `<span class="warn">Traffic ${e.change_pct!=null?Math.round(e.change_pct)+'%':'down'} since ${T.when(e.start_ms)}</span>`;
  if(e&&e.end_ms&&Date.now()-e.end_ms<6*36e5)return `Recovered ${T.when(e.end_ms)}`;
  if(n.samples_24h<12)return `Collecting · ${fmt(n.samples_24h)} samples`;
  return `${T.pct(n.availability_24h)} online · 24h`;
}
// Location: operator override, the panel's own country, or offline GeoIP of
// the node's literal IP. Never the panel's address.
const LOCSRC={manual:'Manual',panel:'Panel',geoip:'GeoIP',unknown:'Unknown IP'};
const ISO='AD AE AF AG AL AM AO AR AT AU AZ BA BB BD BE BF BG BH BI BJ BN BO BR BS BT BW BY BZ CA CD CF CG CH CI CL CM CN CO CR CU CV CY CZ DE DJ DK DM DO DZ EC EE EG ER ES ET FI FJ FM FR GA GB GD GE GH GM GN GQ GR GT GW GY HK HN HR HT HU ID IE IL IN IQ IR IS IT JM JO JP KE KG KH KI KM KN KP KR KW KZ LA LB LC LI LK LR LS LT LU LV LY MA MC MD ME MG MH MK ML MM MN MO MR MT MU MV MW MX MY MZ NA NE NG NI NL NO NP NR NZ OM PA PE PG PH PK PL PS PT PW PY QA RO RS RU RW SA SB SC SD SE SG SI SK SL SM SN SO SR SS ST SV SY SZ TD TG TH TJ TL TM TN TO TR TT TV TW TZ UA UG US UY UZ VA VC VE VN VU WS YE ZA ZM ZW'.split(' ');
let regionNames=null;try{regionNames=new Intl.DisplayNames(['en'],{type:'region'})}catch{}
const cname=c=>{try{return regionNames?.of(c)||c}catch{return c}};
const nodeFlag=n=>n.location?.country?U.flag(n.location.country.toLowerCase()):U.flagOf(n.name);
function nodeRow(n,pid){
  const nm=T.stripFlag(n.name)||n.name,[c,l]=NODE[n.state]||NODE.unknown,slow=n.state==='online'&&n.open_event==='traffic_drop';
  const tr=(n.trend||[]).map(v=>v==null?null:Number(v)),col=c==='isbad'?'var(--red)':slow?'var(--orange)':'var(--chart)';
  return U.brow(`data-pact="nodepage" data-id="${pid}" data-v="${esc(n.id)}" aria-label="${esc(nm)}, ${esc(l)}"`,'',esc(nm),nodeLine(n)+(n.down_bps!=null&&c!=='isbad'?' · '+T.mbps(n.down_bps)+' ↓':'')+(n.location?' · '+LOCSRC[n.location.source]:''),U.chip(slow?'Slow':l,slow?'warn':CC[c]||'muted'),tr.some(v=>v!=null)?U.spark(tr,col):'',nodeFlag(n)).replace('class="row"','class="row nrow"');
}
function nodesTab(pid,s){
  if(!nodes||nodesFor!==pid)return '<section class="card pad full"><p class="note">Loading nodes…</p></section>';
  const list=nodes.nodes.slice().sort((a,b)=>severity(a)-severity(b)||String(a.name).localeCompare(b.name,'en',{numeric:true}));
  if(!list.length)return `<section class="card pad full"><p class="note">${s?.nodes?'This panel reports node counts but not individual nodes.':'This panel does not report its nodes, or the account cannot read them.'}</p></section>`;
  const on=list.filter(n=>n.state==='online').length,probs=list.filter(n=>severity(n)<3);
  const shown=filter==='problems'?probs:list;
  const stale=nodes.panel_ok===false;
  return `<section class="card pad full nlist">
    ${U.title('Nodes',`<div class="tabs" role="group" aria-label="Filter nodes"><button type="button" data-pact="nfilter" data-v="all" class="${filter==='all'?'active':''}" aria-pressed="${filter==='all'}">All ${list.length}</button><button type="button" data-pact="nfilter" data-v="problems" class="${filter==='problems'?'active':''}" aria-pressed="${filter==='problems'}" ${probs.length?'':'disabled'}>Problems ${probs.length}</button></div>`)}<small class="${on<list.length?'warn':''}">${on} of ${list.length} online</small>
    ${stale?`<p class="note ivm-warn">The panel is not answering. Node states below are from ${T.when(nodes.observed_ms)} and may be out of date; no node alerts are raised meanwhile.</p>`:''}
    <div class="rows nrows">${shown.map(n=>nodeRow(n,pid)).join('')||'<p class="note">No node needs attention.</p>'}</div>
    <p class="note">State comes from the panel. Throughput is the panel's per-node rate.</p></section>`;
}
// "Show on Overview" makes this panel the Overview's source (stored in this
// browser, same setting as the Overview's source picker).
const pinned=id=>{try{return localStorage.getItem('ivm-ov-scope')===String(id)}catch{return false}};
let syncMsg='';
function settingsTab(x){
  const p=x.panel;
  return `<section class="card pad full"><h2>Connection settings</h2>${kv([['Type',esc(x.kind_label)],['Address',esc(p.address)],['Sign-in',p.auth==='token'?'API token':'User name and password'],['Refresh',`every ${Math.round(p.interval_s/60)} min`],p.private_ca&&['Certificate','private CA']])}
  <div class="controls">${p.enabled?`<button class="secondary" data-pact="sync" data-id="${p.id}">Sync now</button>`:''}<button class="secondary" data-pact="pin" data-id="${p.id}" aria-pressed="${pinned(p.id)}">${pinned(p.id)?'Shown on Overview':'Show on Overview'}</button></div>
  <p class="small" id="psync" role="status">${esc(syncMsg)}</p>
  <div class="controls"><button class="secondary" data-pact="${p.enabled?'disable':'enable'}" data-id="${p.id}">${p.enabled?'Pause reads':'Resume reads'}</button><button class="secondary danger" data-pact="remove" data-id="${p.id}">Remove connection</button></div>
  <p class="note">Removing the connection deletes it from IVM only. The panel is not changed.</p></section>`;
}
function detailView(){
  const id=+view.split(':')[1],x=data?.panels.find(p=>p.panel.id===id);
  if(!x)return `<div class="pagehead"><a class="flex mini backlink" href="#panels" data-pact="go" data-v="list">${U.ic('back')}VPN Panels</a></div><section class="card pad full"><p class="note">${data?'This panel is not connected.':'Loading…'}</p></section>`;
  const s=detail?.latest||x.snapshot,nc=nodeCounts(x);
  const dev=s?.device;
  const tabs=dev?[['overview','Overview'],['nodes','Interfaces'],['traffic','Traffic'],['users','VPN & sessions'],['history','History'],['settings','Settings']]:[['overview','Overview'],['nodes','Nodes'],['traffic','Traffic'],['users','Users'],['history','History'],['settings','Settings']];
  let body='<section class="card pad full"><div class="skel tlskel"></div></section>';
  const wait=body;
  if(tab==='nodes')body=dev?(detail?interfacesTab(id,s):wait):nodesTab(id,s);
  else if(tab==='settings')body=settingsTab(x);
  else if(!detail&&detailErr)body=`<section class="card pad full"><p class="note ivm-warn">${esc(detailErr)}</p><button type="button" class="secondary" data-pact="retry">Retry</button></section>`;
  else if(detail){
    if(tab==='overview')body=overviewTab(x,s);
    if(tab==='traffic'&&dev)body=s.traffic?chartBox('c-traffic','Internet traffic','<span class="dim">Mbps</span>')+`<p class="note">Speed over ${esc(dev.uplinks.join(', '))}, from the router's counters between two readings. After a restart the next reading starts anew.</p>`:'<section class="card pad full"><p class="note">IVM found no interface that carries the default route. Open an interface to see its traffic.</p></section>';
    else if(tab==='traffic')body=s?.traffic?chartBox('c-traffic','Panel throughput','<span class="dim">Mbps, all nodes</span>')+'<p class="note">Computed from the change in the panel’s cumulative counters between reads; a counter reset is skipped. This is the whole panel, not one node.</p>':'<section class="card pad full"><p class="note">This panel does not report traffic counters.</p></section>';
    if(tab==='users')body=dev?linksTab(s):chartBox('c-online','Online users')+chartBox('c-active','Active users');
    if(tab==='history')body=chartBox('c-lat','API response time','<span class="dim">ms</span>')+chartBox('c-res',dev?'CPU and memory':'Panel host CPU and memory','<span class="dim">%</span>')+eventsBox(x);
  }
  const nodeBad=nc&&nc.on<nc.all&&x.state==='ok';
  return `<div class="stack"><a class="flex mini backlink" href="#panels" data-pact="go" data-v="list">${U.ic('back')}VPN Panels</a>${U.title(esc(x.panel.name),pill(STATE[x.state]||STATE.pending,'bg'))}<small>${esc(x.kind_label)}${s?.version?' '+esc(s.version):''} · synced ${ago(x.last_ok_ms)}</small>
  ${nodeBad&&tab!=='nodes'?`<button type="button" class="notice nwarn" data-pact="tab" data-v="nodes"><span class="mark">${U.ic('warn')}</span><span class="grow"><b>${fmt(nc.on)} of ${fmt(nc.all)} nodes online</b></span><span class="chip warn">View nodes ${U.ic('next')}</span></button>`:''}
  <div class="tabline"><div class="tabs" role="tablist">${tabs.map(([k,l])=>`<button type="button" role="tab" aria-selected="${tab===k}" class="${tab===k?'active':''}" data-pact="tab" data-v="${k}">${l}</button>`).join('')}</div></div>
  ${['traffic','history'].concat(dev?[]:'users').includes(tab)?`<div class="switcher"><span class="small dim">Range</span><div class="tabs" role="group">${RANGES.map(([v,l])=>`<button type="button" data-pact="range" data-v="${v}" class="${range===v?'active':''}" aria-pressed="${range===v}">${l.toUpperCase()}</button>`).join('')}</div></div>`:''}
  ${detail&&detailErr?`<p class="small ivm-warn">${esc(detailErr)} Showing the previous result.</p>`:''}
  ${detail&&['traffic','users','history'].includes(tab)?`<p class="small dim newdata">${firstReading(x)}</p>`:''}
  <div class="two pagegrid">${body}</div></div>`;
}
// Connection events in the range: each change between answering and not
// answering, from stored reads (newest first).
function eventsBox(x){
  const ser=detail?.series||[],ev=[];let prev=null;
  for(const p of ser){if(prev!==null&&p.ok!==prev)ev.push({t:p.t,ok:p.ok,err:p.err});prev=p.ok}
  const last=x.recent?.at(-1);
  const rows=ev.slice(-8).reverse().map(e=>`<div class="row"><span class="grow"><b>${e.ok?'Answering again':'Stopped answering'}</b><small>${esc(T.when(e.t))}${e.err?' · '+esc(String(e.err).replace(/_/g,' ')):''}</small></span>${U.chip(e.ok?'Recovered':'Failed',e.ok?'mint':'bad')}</div>`).join('');
  return `<section class="card pad full">${U.title('Events')}${kv([['Latest sync',x.last_ok_ms?ago(x.last_ok_ms):'never'],['Session',last?(last.ok?'Connected':'Not connected'):'—'],['Reads in range',fmt(detail.reads)]])}${rows?`<div class="rows">${rows}</div>`:'<p class="note">No connection changes in this range.</p>'}</section>`;
}
// Honest sample status: the first reading cannot produce a rate yet.
function firstReading(x){
  const last=x.recent?.at(-1)?.ts_ms,due=last&&x.panel.enabled?last+x.panel.interval_s*1000:null;
  const nx=due?` · next reading due ${due<=Date.now()?'now':hm(due)}`:'';
  if((detail.reads||0)<2)return `First reading saved. Waiting for the next sample to calculate throughput${nx}.`;
  const gaps=(detail.series||[]).filter(p=>p.gap).length;
  return `Updated ${ago(last)}${gaps?` · striped interval · ${gaps} sample${gaps>1?'s':''} missing`:''}${nx}`;
}
function charts(){
  if(!detail)return;const T0=(detail.series||[]).map(p=>p.t);
  const put=(id,sets,unit,labels,colors)=>{const c=by(id);if(!c||U.inspecting())return;
    c.innerHTML=sets.some(a=>a.some(Number.isFinite))?U.plot(id,sets,T0,unit,{labels,colors,draw:false,label:id}):'<p class="empty small">No data in this range yet.</p>';U.hydrate(c)};
  put('c-online',[series('online')],'users');put('c-active',[series('active')],'users');
  put('c-lat',[series('lat')],'ms');put('c-res',[series('cpu'),series('mem')],'%',['CPU','Memory']);
  put('c-traffic',[rates('down'),rates('up')],'Mbps');
}
// ------------------------------------------------------------- node page
const nodeIds=()=>{const [,p,...n]=view.split(':');return [+p,n.join(':')]};
function windowOf(){const r=NRANGES.find(x=>x[0]===nq.r)||NRANGES[2];const to=nq.end||Date.now();return {span:r[1],from:to-r[1],to,live:!nq.end}}
// Merge overlapping events into incidents; each keeps its own steps.
function incidents(evs){
  const list=evs.slice().sort((a,b)=>a.start_ms-b.start_ms),out=[];
  for(const e of list){const end=e.end_ms??Infinity,g=out.at(-1);
    if(g&&e.start_ms<=g.end+10*60000){g.events.push(e);g.end=Math.max(g.end,end)}else out.push({events:[e],start:e.start_ms,end})}
  for(const g of out){g.open=g.end===Infinity;g.key=T.key(g.events[0]);g.keys=g.events.map(T.key);
    g.steps=g.events.flatMap(e=>e.steps.map(s=>({...s,ev:e}))).sort((a,b)=>a.ts-b.ts);
    g.kinds=new Set(g.events.map(e=>e.kind))}
  return out.reverse();
}
function stepText(s){
  const e=s.ev;
  switch(s.what){
    case 'drop':return `Download fell from a usual ${T.mbps(e.baseline?.bps)} to ${T.mbps(e.value_bps)}, down ${Math.abs(Math.round(e.change_pct??0))}%`;
    case 'last_ok':return 'Last successful observation before the outage';
    case 'offline':return 'First observed offline';
    case 'online':return 'First observed online again';
    case 'restored':return `Download returned to ${T.mbps(s.bps??e.recovered_bps)}`;
    case 'panel_lost':return 'Panel API stopped answering; node state unknown';
    case 'panel_back':return 'Panel API answering again';
  }
  return esc(s.what);
}
function incTitle(g){
  const off=g.events.find(e=>e.kind==='offline'),drop=g.events.find(e=>e.kind==='traffic_drop');
  if(off)return off.end_ms==null?'Offline':`Offline for ${T.dur(off.observed_ms)}`;
  if(drop)return `Traffic drop ${Math.round(drop.change_pct??0)}%`;
  return 'Panel API unreachable';
}
function incKind(g){return g.kinds.has('offline')?'bad':g.kinds.has('traffic_drop')?'warn':'unknown'}
function headline(h){
  const evs=(h.events||[]).filter(e=>e.kind!=='panel_unreachable');
  const st=h.stats||{};
  if(!st.samples)return ['unknown','No observations in this range'];
  if(st.samples<12&&!evs.length)return ['unknown',`Collecting data · ${fmt(st.samples)} samples so far`];
  const openOff=evs.find(e=>e.kind==='offline'&&e.end_ms==null),openDrop=evs.find(e=>e.kind==='traffic_drop'&&e.end_ms==null);
  if(openOff)return ['bad',`Offline since ${T.when(openOff.start_ms)}${openOff.last_ok_ms?` · last seen online ${T.when(openOff.last_ok_ms)}`:''}`];
  if(openDrop)return ['warn',`Download at ${T.mbps(openDrop.value_bps)}, usually ${T.mbps(openDrop.baseline?.bps)} (${Math.round(openDrop.change_pct)}%) since ${T.when(openDrop.start_ms)}`];
  // Most recent finished incident: a disconnect outranks a drop inside it.
  const g=incidents(evs)[0];
  if(g){const off=g.events.find(e=>e.kind==='offline');
    if(off)return ['ok',`Recovered at ${T.when(off.end_ms)} after ${T.dur(off.observed_ms)} observed offline`];
    const d=g.events[0];return ['ok',`Download recovered at ${T.when(d.end_ms)} after a ${T.dur(d.end_ms-d.start_ms)} drop`]}
  return ['ok','No incidents in this range'];
}
function evidence(e,prec){
  const p=prec||60000,P=T.dur(p);
  if(e.kind==='offline'){
    const lo=e.observed_ms,hi=e.observed_ms!=null?e.observed_ms+p:null;
    return `<dl class="ivm-kv">${[e.last_ok_ms!=null&&['Last successful observation',T.wday(e.last_ok_ms)+' · '+T.hms(e.last_ok_ms)],['First observed offline',T.wday(e.start_ms)+' · '+T.hms(e.start_ms)],e.end_ms!=null&&['First observed online again',T.wday(e.end_ms)+' · '+T.hms(e.end_ms)],lo!=null&&['Observed offline',`${T.dur(lo)} (at most ${T.dur(hi)})`],['Sampling',`every ${P}`]].filter(Boolean).map(([k,v])=>`<dt>${k}</dt><dd>${v}</dd>`).join('')}</dl>
    <p class="note">The exact moment it went down lies between ${e.last_ok_ms!=null?T.hm(e.last_ok_ms):'an unknown time'} and ${T.hm(e.start_ms)}${e.end_ms!=null?`; it came back between ${T.hm(e.end_ms-p)} and ${T.hm(e.end_ms)}`:''}. IVM does not guess what happened between samples.</p>`;
  }
  if(e.kind==='traffic_drop'){
    const b=e.baseline||{},th=hist?.thresholds||{};
    return `<dl class="ivm-kv"><dt>Usual download</dt><dd>${T.mbps(b.bps)}<small>${b.basis==='time_of_day'?`median of ${fmt(b.samples)} samples at this time of day over ${b.days} days`:`median of the ${fmt(b.samples)} samples before the drop`}</small></dd>
    <dt>During the drop</dt><dd>${T.mbps(e.value_bps)} (${Math.round(e.change_pct??0)}%)</dd>
    ${e.end_ms!=null?`<dt>Recovered</dt><dd>${T.when(e.end_ms)} · ${T.mbps(e.recovered_bps)}</dd>`:''}
    <dt>Rule</dt><dd>Below ${Math.round((th.drop_ratio??.5)*100)}% of usual and at least ${th.min_drop_mbps??5} Mbps lower for ${th.persist_samples??3} samples; recovered at ${Math.round((th.recover_ratio??.8)*100)}% of usual</dd></dl>
    <p class="note">Lower traffic alone does not prove throttling or a fault: it can be low demand. The panel ${e.steps.some(s=>s.what==='offline')?'also reported the node offline':'reported the node online when the drop began'}.</p>`;
  }
  return `<p class="note">IVM could not read the panel between ${T.when(e.start_ms)} and ${e.end_ms!=null?T.when(e.end_ms):'now'}, so node states for that time are unknown. No node alerts are raised while the panel is unreachable.</p>`;
}
// The page of a node also shows the interface of a router.
const routerWords=(id,t)=>isIf(id)?t.replace(/\bPanel( API)?\b/g,'Router').replace(/\bpanel\b/g,'router').replace(/\bnode\b/g,'interface'):t;
function nextAction(g){
  if(isIf(nodeIds()[1])&&g.kinds.has('offline'))return 'Check the cable, the modem or the far end of this link, and the log of the router.';
  if(g.kinds.has('offline')){const off=g.events.find(e=>e.kind==='offline');return g.open?'Check the node service and its server. The panel reports it offline.':'If it repeats, check the node server’s logs between '+T.hm(off.last_ok_ms??off.start_ms)+' and '+T.hm(off.start_ms)+'.'}
  if(g.kinds.has('traffic_drop'))return 'Compare with other nodes on this panel. If all dropped together, the cause is likely upstream; add a direct monitor under Network to measure reachability.';
  return 'Check that the panel is running and reachable from this server.';
}
function eventList(h){
  const gs=incidents(h.events||[]);
  if(!gs.length)return `<p class="note">${h.stats?.samples?'No incidents in this range.':'No observations in this range.'}</p>`;
  return '<ol class="evlist">'+gs.map(g=>{const sel=nq.ev&&g.keys.includes(nq.ev);
    return `<li class="ev-${incKind(g)}${sel?' sel':''}"><details data-ev="${esc(g.key)}" ${openEv.has(g.key)||sel?'open':''}>
    <summary><span class="evdot" aria-hidden="true"></span><span class="grow"><b>${incTitle(g)}</b><small>${T.when(g.start)} – ${g.open?'ongoing':T.when(g.end)}${g.open?'':' · '+T.dur(g.end-g.start)}</small></span><span class="pill ${g.open?(incKind(g)==='bad'?'isbad':'iswarn'):'isok'}">${g.open?'Ongoing':'Recovered'}</span></summary>
    <ol class="steps">${g.steps.map(s=>`<li><time>${T.hm(s.ts)}</time><span>${stepText(s)}</span></li>`).join('')}</ol>
    ${g.events.map(e=>`<div class="evidence"><h4>${e.kind==='offline'?'Disconnect':e.kind==='traffic_drop'?'Traffic drop':'Panel outage'} · evidence</h4>${evidence(e,h.stats?.precision_ms)}</div>`).join('')}
    <p class="next"><b>Next:</b> ${nextAction(g)}</p>
    <div class="controls"><button class="secondary" data-pact="evfocus" data-v="${esc(g.key)}">Show on chart</button><button class="link" data-pact="evzoom" data-v="${esc(g.key)}">Zoom to ${T.hm(g.start)}</button></div>
    </details></li>`}).join('')+'</ol>';
}
const METRICS={tp:'Traffic',cpu:'CPU',mem:'Memory'};
function legend(h){
  const st=h.stats||{},n=v=>{const t=T.mbps(v,false);return t};
  if(nq.m==='tp')return `<div class="legend"><div><small><span class="accent">↙</span> Download</small>${U.stat(n(st.down_now),'Mbps')}<small>avg ${T.mbps(st.down_avg,false)} · peak ${T.mbps(st.down_peak,false)}${(h.buckets||[]).some(b=>b.base!=null)?' · <i class="dash"></i> usual':''}</small></div><div><small><span class="tblue">↗</span> Upload</small>${U.stat(n(st.up_now),'Mbps')}<small>avg ${T.mbps(st.up_avg,false)} · peak ${T.mbps(st.up_peak,false)}</small></div></div>`;
  const k=nq.m==='cpu'?'cpu':'mem_pct',v=(h.buckets||[]).map(b=>b[k]).filter(x=>x!=null);
  return `<div class="legend"><div><small>${METRICS[nq.m]}</small>${U.stat(v.length?Math.round(v.at(-1)):'—','%')}<small>avg ${v.length?pct(v.reduce((a,b)=>a+b,0)/v.length):'—'} · peak ${v.length?pct(Math.max(...v)):'—'}</small></div></div>`;
}

// A bucket where fewer samples arrived than the sampling rate promises keeps
// its gap visible even when every sample in it was healthy.
function gappy(b,h,prec){if(b.state!=='up'||h.bucket_ms<=prec)return false;const end=Math.min(b.t+h.bucket_ms,h.now),start=Math.max(b.t,h.stats?.first_ms??b.t);return end>start&&b.n*prec<0.9*(end-start)}
function tip(h){
  const prec=h.stats?.precision_ms||60000;
  return b=>{
    const w=h.bucket_ms,t0=b.t,t1=b.t+w,stName={up:'Online',down:'Offline',partial:'Partly offline',degraded:'Degraded',paused:'Paused',unknown:'Unknown'}[b.state]||b.state;
    let vals='';
    if(nq.m==='tp'){vals=`<div><span class="gold">↓ ${T.mbps(b.down_avg)}</span> <span class="cool">↑ ${T.mbps(b.up_avg)}</span></div>`;
      if(w>prec&&b.down_min!=null)vals+=`<div class="dim">range ${T.mbps(b.down_min,false)}–${T.mbps(b.down_max)}</div>`;
      if(b.base!=null&&b.down_avg!=null){const c=(b.down_avg-b.base)/b.base*100;vals+=`<div class="dim">usual ${T.mbps(b.base)} · ${c>=0?'+':''}${Math.round(c)}%</div>`}}
    else{const v=nq.m==='cpu'?b.cpu:b.mem_pct;vals=`<div class="gold">${METRICS[nq.m]} ${pct(v)}</div>`}
    const g=gappy(b,h,prec);
    return `<div class="tt-h">${T.wday(t0)} · ${T.hm(t0)}${w>prec?'–'+T.hm(t1):''} <span class="dim">${esc(T.zone(t0))}</span></div>${vals}<div class="tt-s s-${b.state}">${stName}<span class="dim"> · ${b.n} sample${b.n>1?'s':''}${g?' · some observations missing':''}</span></div>`;
  };
}
function nodeSkeleton(){
  return `<div id="nodePage" class="nodepage stack">
  <div class="stack" id="nHead"></div>
  <div class="notice headline" id="nSum" role="status"></div>
  <section class="card pad full nodemain">
    <div class="between wrap"><div class="tabs" role="tablist" aria-label="Metric" id="nMetric"></div><div class="tabs ranges" role="group" aria-label="Time range" id="nRange"></div></div>
    <div class="flex winnav small" id="nWin"></div>
    <div id="nLegend"></div>
    <div id="nChart" class="tlwrap"></div>
    <div class="small hint">Drag to inspect · <span id="nZone"></span></div>
    <div class="kfacts" id="nFacts"></div>
  </section>
  <section class="card pad full">${U.title('Event history','<small id="nEvCount"></small>')}<div id="nEvents"></div></section>
  <section class="card pad full" id="nGeo" hidden></section>
  <section class="card pad full only"><details class="ivm-more" id="nDetails"><summary>Node details</summary><div id="nTech"></div></details></section></div>`;
}
let geoOpen=false,geoMsg='';
function geoForm(n){
  const el=by('nGeo');if(!el)return;el.hidden=!geoOpen;if(!geoOpen)return;
  const L=n?.location;
  if(!L){set('nGeo',`${U.title('Node location')}<p class="note">The location appears after the panel reports this node.</p>`);return}
  const addrLine=L.address?`Address · ${esc(L.address)} (${L.address_source==='operator'?'entered here':'from the panel'})`:'Address · not reported by the panel';
  const ipLine=L.ip?`Node IP · ${esc(L.ip)}${L.resolved_from?' (DNS of '+esc(L.resolved_from)+')':''}`:`Node IP · unavailable${L.ip_note?' · '+esc(L.ip_note):''}`;
  const geoLine=L.geoip?`GeoIP · ${esc(cname(L.geoip))} (offline table)`:L.panel_country?`Panel · ${esc(cname(L.panel_country))}`:`GeoIP · ${L.ip?esc(L.ip_note||'no country'):'needs a public node IP'}`;
  const opts=ISO.map(c=>[c,cname(c)]).sort((a,b)=>a[1].localeCompare(b[1])).map(([c,t])=>`<option value="${c}" ${L.manual===c?'selected':''}>${esc(t)}</option>`).join('');
  set('nGeo',`${U.title('Node location',L.country?U.flag(L.country.toLowerCase()):'')}
    <div class="method small">${addrLine}<br>${ipLine}<br>${geoLine}</div>
    <form id="geoForm" class="ivm-form"><label>Country<select name="cc"><option value="">Automatic · Node IP</option>${opts}</select></label>
    <label>Node address<input name="addr" maxlength="255" spellcheck="false" autocapitalize="off" autocomplete="off" value="${esc(L.operator_address||'')}" placeholder="203.0.113.10 or node.example.com"><small>Used only when the panel does not report one. IVM never connects to it; a host name is looked up in DNS for its country.</small></label>
    <div class="controls"><button type="submit" class="primary">Save</button><button type="button" class="secondary" data-pact="geoclose">Close</button></div>
    <p class="small" role="status">${esc(geoMsg)}</p></form>
    <p class="note">Stored on this server only. Nothing is sent to the panel or the node.</p>`);
}
function set(id,html){const el=by(id);if(el&&el._h!==html){el._h=html;el.innerHTML=html}}
function fillNode(){
  if(!by('nodePage'))return;
  const [pid,nid]=nodeIds(),x=data?.panels.find(p=>p.panel.id===pid),h=hist,w=windowOf();
  const name=h?.node?.name||nodes?.nodes?.find(n=>n.id===nid)?.name||nid,fl=T.flag(name),nm=T.stripFlag(name)||name;
  const live=nodes?.nodes?.find(n=>n.id===nid),state=live?.state||h?.node?.state||'unknown';
  const lastTs=h?.last?.ts;
  geoForm(live||h?.node);
  set('nHead',`<a class="flex mini backlink" href="#panels/panel/${pid}/nodes" data-pact="go" data-v="panel:${pid}" data-t="nodes">${U.ic('back')}${esc(x?.panel.name||h?.panel?.name||'Panel')} · ${isIf(nid)?'Interfaces':'Nodes'}</a>
    ${U.title(`<span class="flex">${isIf(nid)?'':live?nodeFlag(live):U.flagOf(name)}<span class="clip" title="${esc(nm)}">${esc(nm)}</span></span>`,pill(NODE[state]||NODE.unknown,'bg')+(isIf(nid)?'':U.btn('data-pact="geo"','IP location','network')))}
    <small class="dim">${lastTs?`Last observed ${T.when(lastTs)} · ${ago(lastTs)}`:'No observation yet'}${nodes?.panel_ok===false?' · <span class="warn">panel not answering</span>':''}</small>`);
  const [cls,text]=h?headline(h):['unknown','Loading…'];
  set('nSum',`<span class="mark">${U.ic(cls==='ok'?'trend':cls==='unknown'?'info':'warn')}</span><span class="grow">${esc(text)}</span>`);
  by('nSum').className='notice headline h-'+cls+' '+({ok:'nok',warn:'nwarn',unknown:'nunk'}[cls]||'');set('nZone',esc(T.zone(Date.now())));
  const today=new Date(T.localDayStart(Date.now())+12*36e5),dv=new Date(T.localDayStart(w.to-1)+12*36e5);
  const iso=d=>d.toISOString().slice(0,10);
  set('nRange',NRANGES.map(([k,,l])=>`<button type="button" data-pact="nrange" data-v="${k}" aria-pressed="${nq.r===k}" class="${nq.r===k?'active':''}">${l}</button>`).join(''));
  set('nWin',`<div class="seg win"><button data-pact="nshift" data-v="-1" aria-label="Previous window">‹</button>
    <label class="datepick"><input type="date" id="nDate" max="${iso(today)}" value="${iso(dv)}" aria-label="Show the window on this date"><span aria-hidden="true">${esc(w.live?'Live':T.day(w.to-1)+' '+T.hm(w.to))}</span></label>
    <button data-pact="nshift" data-v="1" aria-label="Next window" ${w.live?'disabled':''}>›</button></div>
    ${w.live?'':'<button class="link live" data-pact="nlive">Back to live</button>'}`);
  const hasCpu=h?.buckets?.some(b=>b.cpu!=null),hasMem=h?.buckets?.some(b=>b.mem_pct!=null);
  by('nMetric').hidden=isIf(nid);
  set('nMetric',Object.entries(METRICS).map(([k,l])=>{const dis=h&&((k==='cpu'&&!hasCpu)||(k==='mem'&&!hasMem));return `<button type="button" role="tab" data-pact="nmetric" data-v="${k}" aria-selected="${nq.m===k}" class="${nq.m===k?'active':''}" ${dis?'disabled title="Not reported by this panel"':''}>${l}</button>`}).join(''));
  if(!h){set('nLegend','');set('nChart','<div class="tlskel" aria-hidden="true"></div>');set('nEvents','<p class="note">Loading…</p>');return}
  set('nLegend',legend(h));
  const evs=(h.events||[]),selKeys=nq.ev?(incidents(evs).find(g=>g.keys.includes(nq.ev))?.keys||[nq.ev]):[];
  const prec=h.stats?.precision_ms||6e4;
  const cfg={from:h.from,to:h.to,now:h.now,width:h.bucket_ms,buckets:h.buckets,events:evs,selected:selKeys,reveal,strip:b=>gappy(b,h,prec)?'gap':b.state,
    label:`${nm} ${METRICS[nq.m]} from ${T.when(h.from)} to ${T.when(h.to)}`,tip:tip(h),
    onEvent:e=>selectEvent(T.key(e),true)};
  if(nq.m==='tp')Object.assign(cfg,{series:[{key:'down',cls:'gold',area:true,get:b=>b.down_avg==null?null:b.down_avg*8/1e6},{key:'up',cls:'cool',get:b=>b.up_avg==null?null:b.up_avg*8/1e6}],
    band:h.bucket_ms>(h.stats?.precision_ms||6e4)?{lo:b=>b.down_min==null?null:b.down_min*8/1e6,hi:b=>b.down_max==null?null:b.down_max*8/1e6}:null,
    base:b=>b.base==null?null:b.base*8/1e6,fmt:v=>v>=10?Math.round(v)+'':v.toFixed(v<1?1:0),emptyText:'No throughput reported in this range'});
  else{const k=nq.m==='cpu'?'cpu':'mem_pct';Object.assign(cfg,{series:[{key:k,cls:'gold',area:true,get:b=>b[k]}],ymax:100,fmt:v=>Math.round(v)+'%'})}
  const ch=by('nChart');ch._h=null;T.render(ch,cfg);reveal=false;
  const st=h.stats||{},enough=st.samples>=12;
  set('nFacts',`<span><small>Availability</small><b>${enough?T.pct(st.availability_pct):'—'}</b>${enough?'':'<small>collecting</small>'}</span><span><small>Coverage</small><b>${T.pct(st.coverage_pct)}</b><small>${fmt(st.samples)} samples${st.precision_ms?' · every '+T.dur(st.precision_ms):''}</small></span><span><small>Offline observed</small><b>${st.offline_observed_ms?T.dur(st.offline_observed_ms):enough?'none':'—'}</b></span><span><small>Last online</small><b>${st.last_online_ms?T.when(st.last_online_ms):'—'}</b></span>`);
  const n=incidents(evs).length;set('nEvCount',n?`${n} in this range`:'');
  set('nEvents',routerWords(nid,eventList(h)));
  const nd=h.node||{};
  by('nDetails').closest('section').hidden=isIf(nid);
  set('nTech',kv([['Node ID',`<code>${esc(nd.id)}</code>`],['Panel state',esc(nd.state)],nd.message&&['Panel message',esc(nd.message)],nd.core_version&&['Core version',esc(nd.core_version)],nd.node_version&&['Node version',esc(nd.node_version)],nd.uptime_s!=null&&['Node uptime',dur(nd.uptime_s)],nd.mem_total&&['Memory',`${bytes(nd.mem_used)} / ${bytes(nd.mem_total)}`],['Time zone',esc(T.tz())],['Window',`${T.date(h.from)} ${T.hm(h.from)} – ${T.date(h.to)} ${T.hm(h.to)}`],['Points',`${fmt(h.buckets.length)} × ${T.dur(h.bucket_ms)}`],['Sampling',st.precision_ms?`every ${T.dur(st.precision_ms)} (median spacing)`:'—']])+'<p class="note">States come from the panel’s API; IVM does not contact the node directly and never reads node keys. Throughput is the panel’s per-node rate; volume totals stay at panel level.</p>');
}
function selectEvent(k,scroll){
  nq.ev=k;replaceHash();
  const g=incidents(hist?.events||[]).find(g=>g.keys.includes(k));
  if(g)openEv.add(g.key);
  fillNode();
  if(g){T.focusTime(by('nChart'),g.start);
    if(scroll)by('nEvents')?.querySelector(`[data-ev="${CSS.escape(g.key)}"]`)?.closest('li')?.scrollIntoView({block:'nearest',behavior:'smooth'})}
}
async function loadNode(){
  const [pid,nid]=nodeIds(),w=windowOf(),k=`${pid}|${nid}|${nq.r}|${nq.end||'live'}`;
  if(histKey!==k){hist=null;histKey=k;reveal=true}
  if(!isIf(nid)&&(!nodes||nodesFor!==pid))loadNodes(pid);
  try{const r=await api('GET',`api/v1/panels/${pid}/nodes/${encodeURIComponent(nid)}/history?from=${Math.round(w.from)}&to=${Math.round(w.to)}`);
    if(histKey!==k||!view.startsWith('node:'))return;
    if(r.status===200){hist=r.body;fillNode()}
    else if(r.status===404){set('nSum','<span>This node is not reported by the panel and has no stored history.</span>');set('nChart','');set('nEvents','')}
  }catch{}
}
async function loadNodes(pid){
  try{const r=await api('GET',`api/v1/panels/${pid}/nodes`);if(r.status===200){nodes=r.body;nodesFor=pid;
    if(view==='panel:'+pid&&tab==='nodes')draw();else if(view.startsWith('node:'))fillNode()}}catch{}
}

// ---------------------------------------------------------- connect view
const KINDS=[
  ['pasarguard','PasarGuard',0,'The panel’s root address, without /dashboard/#/.'],
  ['marzban','Marzban',0,'The panel’s root address, without /dashboard/.'],
  ['marzneshin','Marzneshin',0,'The panel’s root address, without /dashboard/. Node details need a sudo admin.'],
  ['rebecca','Rebecca',0,'The panel’s root address, without /dashboard/.'],
  ['3x-ui','3X-UI / MHSanaei',0,'Include the web base path if you set one in the panel, without /panel/.'],
  ['alireza-x-ui','Alireza X-UI',0,'Include the web base path if you set one in the panel, without /panel/.'],
  ['vpn-ui','VPN-UI (3X-UI based)',0,'Include the web base path if you set one. Password sign-in only.'],
  ['remnawave','Remnawave',0,'The panel’s root address, without /auth/login. Create the API token in Remnawave settings.'],
  ['hiddify','Hiddify Manager',1,'Include the admin proxy path; the key is the admin UUID.'],
  ['s-ui','S-UI',1,'Include the web path if you set one. Create the API token in S-UI settings.'],
  ['h-ui','H-UI',0,'Include the web context path if you set one.'],
  ['mikrotik','MikroTik RouterOS (experimental)',0,'The address of the router, as an IP address or a name. RouterOS v6 and v7. Experimental: not yet tested with a real router.'],
  ['generic','Generic API',1,'The API’s base address. IVM sends only the GET requests in your mapping.'],
];
const PATH_EXAMPLES={
  '3x-ui':'your-path','alireza-x-ui':'your-path','vpn-ui':'your-path',
  'hiddify':'admin-proxy-path','h-ui':'context-path','s-ui':'your-path'
};
// Commands for the router's terminal. IVM shows them and never sends them.
const ROUTER_SETUP=`<p class="note">Run these in the terminal of the router. Replace the words in capitals. IVM does not change the router itself.</p>
<p class="small">1. An account that may only read:</p><pre class="cmd">/user group add name=ivm-read policy=read,api
/user add name=ivm group=ivm-read address=IVM-SERVER-IP password=LONG-PASSWORD</pre>
<p class="small">2. A certificate for the encrypted API:</p><pre class="cmd">/certificate add name=ivm-api common-name=ROUTER-ADDRESS days-valid=1825
/certificate sign ivm-api
/ip service set api-ssl certificate=ivm-api address=IVM-SERVER-IP/32 disabled=no</pre>
<p class="small">3. Export the certificate, download the .crt file under Files and paste its text under Advanced:</p><pre class="cmd">/certificate export-certificate ivm-api type=pem</pre>
<p class="note">Allow TCP port 8729 from the IVM server only. IVM accepts exactly the certificate you paste, or one issued by it.</p>`;
const routerUrl=f=>{const h=f.url.value.trim().replace(/^[a-z][a-z0-9+.-]*:\/\//i,'').replace(/\/+$/,'');if(!h)return '';
  const v6=/^[0-9a-f:]*:[0-9a-f:]*:[0-9a-f:.]*$/i.test(h),host=v6?'['+h+']':h;
  return 'https://'+(!v6&&/:\d+$/.test(h)?host:host+':'+(f.port.value.trim()||'8729'))};
const urlOf=f=>f.kind.value==='mikrotik'?routerUrl(f):f.url.value.trim();
function connectView(){
  return `<div class="pagehead"><a class="flex mini backlink" href="#panels" data-pact="go" data-v="list">${U.ic('back')}VPN Panels</a><h1>Connect Panel</h1></div>
  <section class="card pad full narrow" id="pcard"><form id="pform" class="ivm-form" autocomplete="off" novalidate>
    <label>Panel type<select name="kind">${KINDS.map(([v,l])=>`<option value="${v}">${l}</option>`).join('')}</select></label>
    <label>Name<input name="name" maxlength="48" required placeholder="Main"></label>
    <label><span data-urllabel>Panel address</span><input name="url" inputmode="url" spellcheck="false" autocapitalize="off" autocomplete="off" required><small data-kindhint></small></label><small class="urlnote" data-urlnote role="status"></small>
    <div data-router hidden><label>API-SSL port<input name="port" inputmode="numeric" maxlength="5" value="8729"></label></div>
    <fieldset data-authset><legend>Sign in with</legend><div class="seg radios"><label><input type="radio" name="auth" value="password" checked><span>Password</span></label><label><input type="radio" name="auth" value="token"><span>API token</span></label></div></fieldset>
    <div data-auth="password"><label>User name<input name="username" autocomplete="off" autocapitalize="off" spellcheck="false"></label><label>Password<input name="password" type="password" autocomplete="new-password"></label></div>
    <div data-auth="token" hidden><label>API token<input name="token" type="password" autocomplete="off" spellcheck="false"></label></div>
    <div data-router hidden><button type="button" class="link" data-pact="mtsetup">How to prepare the router</button></div>
    <details class="ivm-more"><summary>Advanced</summary>
      <label>Refresh<select name="interval_s"><option value="60">Every minute</option><option value="300" selected>Every 5 minutes</option><option value="900">Every 15 minutes</option></select></label>
      <label><span data-calabel>Private CA certificate (PEM)</span><textarea name="ca_pem" rows="3" spellcheck="false" placeholder="-----BEGIN CERTIFICATE-----"></textarea></label>
      <div data-generic hidden><label>Mapping (JSON)<textarea name="spec" rows="6" spellcheck="false"></textarea></label></div>
    </details>
    <p class="note" data-router hidden>Use an account that may only read. IVM sends only sign-in and “print” commands, and only over a verified encrypted connection.</p>
    <p class="note" data-panel>Use a read-only account. IVM never changes users, nodes or settings, and sends credentials only to this address.</p>
    <div class="controls"><button class="primary" type="submit">Test &amp; Connect</button><button type="button" class="link" data-pact="go" data-v="compat">Supported panels</button></div>
  </form><div id="presult" role="status" aria-live="polite"></div></section>`;
}
// Sign-in methods come from the backend catalog (auth_modes per adapter);
// the KINDS flag is only a fallback before the list has loaded. Switching
// to an adapter that does not accept a method clears that method's fields,
// so a token typed for S-UI is never kept (or sent) for Alireza X-UI.
function authModes(kind){
  const c=(data?.catalog||[]).find(x=>x.adapter===kind&&Array.isArray(x.auth));
  if(c)return c.auth;
  const k=KINDS.find(x=>x[0]===kind);return k?.[2]?['token']:['password','token'];
}
function applyKind(f){
  const k=KINDS.find(x=>x[0]===f.kind.value)||KINDS[0],modes=authModes(k[0]);
  f.querySelector('[data-generic]').hidden=k[0]!=='generic';
  const mt=k[0]==='mikrotik';
  for(const e of f.querySelectorAll('[data-router]'))e.hidden=!mt;
  f.querySelector('[data-panel]').hidden=mt;
  f.querySelector('[data-urllabel]').textContent=mt?'Router address':'Panel address';
  f.querySelector('[data-calabel]').textContent=mt?'Certificate of the router, or of its CA (PEM)':'Private CA certificate (PEM)';
  f.querySelector('[data-authset]').hidden=modes.length<2;
  for(const r of f.querySelectorAll('input[name=auth]')){const ok=modes.includes(r.value);r.disabled=!ok;r.closest('label').hidden=!ok}
  if(!modes.includes(f.auth.value))f.auth.value=modes[0];
  if(!modes.includes('token'))f.token.value='';
  if(!modes.includes('password')){f.username.value='';f.password.value=''}
  const path=PATH_EXAMPLES[k[0]],hint=f.querySelector('[data-kindhint]');
  f.url.placeholder=mt?'192.0.2.1 or router.example.com':'https://panel.example.com'+(path?'/'+path+'/':'');
  hint.textContent=k[3];
  for(const d of f.querySelectorAll('[data-auth]'))d.hidden=d.dataset.auth!==f.auth.value;
}
let normTimer=0;
async function normalize(f){
  const note=f.querySelector('[data-urlnote]'),url=urlOf(f);
  if(!url){note.textContent='';return null}
  try{const r=await api('POST','api/v1/panels/normalize',{kind:f.kind.value,url});
    if(r.status!==200)return null;
    note.innerHTML=r.body.error?`<span class="ivm-warn">${esc(r.body.error)}</span>`:[r.body.changed?`IVM will use <b>${esc(r.body.url)}</b> (${esc(r.body.notes.join('; '))}).`:'',r.body.suggested?`This address ${esc(r.body.suggest_note)}: <b>${esc(r.body.suggested)}</b>? You will be asked before anything is sent.`:''].filter(Boolean).join('<br>');
    return r.body;
  }catch{return null}
}
const HINT={bad_credentials:'Check the user name and password, or the token.',insufficient_scope:'The account can sign in but cannot read statistics. Give it read permission.',unsupported_version:'Check the panel type and the address: it must be the panel’s API base, not a dashboard page.',certificate:'The panel’s certificate is not trusted. Fix it, or add its private CA under Advanced.',timeout:'The panel did not answer in time. Check that it is running and reachable from this server.',transport:'IVM could not connect. Check the address, port and firewall.',redirect:'The address redirects. Enter the final address.',invalid_url:'Check the address: https://host[:port]/base-path/.',schema_drift:'The panel answered in an unexpected format. Check the panel type.',refused:'The address is on a network IVM does not contact.'};
// Stage that failed, from the backend's error kind (stages are only marked
// done when the response proves them: a 201 means all four happened).
const STAGES=['Connecting to panel','Authenticating','Reading statistics','Discovering nodes'];
const FAILED_AT={certificate:0,timeout:0,transport:0,redirect:0,invalid_url:0,refused:0,bad_credentials:1,insufficient_scope:2,unsupported_version:2,schema_drift:2};
// What went wrong, in two or three words, before the explanation.
const FAILURE={bad_credentials:'Invalid credentials',insufficient_scope:'Insufficient permissions',unsupported_version:'Unsupported panel or version',schema_drift:'Unexpected answer',certificate:'TLS certificate not trusted',timeout:'The panel did not answer in time',transport:'Panel not reachable',redirect:'The address redirects',invalid_url:'Address not valid',refused:'Address not allowed'};
const ROUTER_HINT={certificate:'Paste the certificate of the router, or of its CA, under Advanced. If the router has none yet, see “How to prepare the router”.',insufficient_scope:'Give the group of the account the policies read and api.',transport:'IVM could not connect. Check that the service api-ssl is on, its port, and that its address list and the firewall allow this server.',timeout:'The router did not answer in time. Check the address, the port and the firewall.',schema_drift:'This is not the encrypted RouterOS API. Check the port of the service api-ssl.',refused:'The address is private. Approve its range under Settings first.'};
const FAILREASON={path:'Incorrect API path',permission:'Insufficient permissions',rate_limited:'Too many requests',timeout:'The panel did not answer in time'};
const wait=ms=>new Promise(r=>setTimeout(r,window.IVMFx?.reduced()?0:ms));
async function connect(f){
  if(busy)return;busy=true;const btn=f.querySelector('button[type=submit]');btn.disabled=true;
  const out=by('presult');out.innerHTML='';
  // The corrected address is shown before any credential is sent.
  const nb=await normalize(f);
  if(nb?.error){out.innerHTML=`<p class="note ivm-warn"><b>${esc(nb.error)}</b><br>${esc(HINT.invalid_url)}</p>`;busy=false;btn.disabled=false;return}
  // Ambiguous path: never guess. Ask before any credential is sent.
  if(nb?.suggested&&f.dataset.keep!==nb.url){
    out.innerHTML=`<div class="notice nwarn"><span class="mark">${U.ic('warn')}</span><div class="grow"><b>Which address is the panel’s API base?</b><small>${esc(nb.url)} ${esc(nb.suggest_note)}. Nothing has been sent yet.</small><span class="controls"><button type="button" class="primary" data-pact="usebase" data-v="${esc(nb.suggested)}">Use ${esc(nb.suggested)}</button><button type="button" class="link" data-pact="keepbase" data-v="${esc(nb.url)}">Keep ${esc(nb.url)}</button></span></div></div>`;
    busy=false;btn.disabled=false;return}
  const b={kind:f.kind.value,name:f.name.value.trim(),url:nb?.url||urlOf(f),auth:f.auth.value,interval_s:+f.interval_s.value,ca_pem:f.ca_pem.value.trim()||null,spec:f.kind.value==='generic'?f.spec.value.trim():null,approve:true};
  if(b.auth==='password'){b.username=f.username.value.trim();b.password=f.password.value}else b.token=f.token.value.trim();
  let host=by('plink');if(!host){host=document.createElement('div');host.id='plink';f.before(host)}
  f.hidden=true;host.scrollIntoView({block:'center',behavior:IVMFx.reduced()?'auto':'smooth'});
  const mt=b.kind==='mikrotik',ST=mt?['Connecting to router','Authenticating','Reading the router']:STAGES;
  const L=IVMFx.link(host,{kind:'panel',to:b.name||(mt?'Router':'Panel'),title:'Connecting to '+(b.name||(mt?'the router':'the panel'))}).step(ST[0]+'…');
  try{
    const r=await api('POST','api/v1/panels',b);
    if(r.status===201){
      const n=r.body.nodes?.nodes_total,name=r.body.name||b.name;
      L.step(ST[0]+'…',true);for(const st of ST.slice(1)){L.step(st+'…',null);await wait(160);L.step(st+'…',true)}
      L.ok({title:'Connection successful',lines:[`<b>${esc(name)}</b>`,mt?'The router answers':n!=null?`${fmt(n)} node${n===1?'':'s'} discovered`:'Node list not provided by this panel','Monitoring started',`<span class="controls"><button class="primary" data-pact="go" data-v="panel:${r.body.id}" data-t="${mt?'overview':'nodes'}">${mt?'View router':'View nodes'}</button><button class="link" data-pact="go" data-v="list">All panels</button></span>`]});
      f.reset();data=null;refresh();return}
    const er=r.body.error||{};
    const msg=typeof er==='object'?er.message:r.body.message||er;
    const at={connect:0,auth:1,read:2,nodes:3}[er.stage]??FAILED_AT[er.kind]??0;
    for(let i=0;i<at;i++)L.step(ST[i]+'…',true);
    L.step(ST[Math.min(at,ST.length-1)]+'…',false);
    const why={path:'The address answered, but this API path was not found (HTTP 404 or an unexpected page). Check the panel type and the web base path. Authentication has not been confirmed.',permission:HINT.insufficient_scope,rate_limited:'The panel is limiting requests (HTTP 429). Wait a minute and try again.',timeout:HINT.timeout}[er.reason];
    L.fail({title:FAILREASON[er.reason]||FAILURE[er.kind]||'Not connected',lines:[`<b>${esc(msg||'The panel did not accept the connection.')}</b>`,esc((mt&&ROUTER_HINT[er.kind])||why||HINT[er.kind]||er.action||'Check the details and try again.')]});
    out.innerHTML=r.body.operations?.length?`<details class="ivm-more"><summary>Requests sent (${r.body.operations.length})</summary><ul>${r.body.operations.map(o=>`<li><code>${esc(o.method)} ${esc(o.path)}</code> → ${o.status??'no answer'}</li>`).join('')}</ul></details>`:'';
    f.hidden=false;
  }catch(e){L.step(ST[0]+'…',false);L.fail({title:'Not connected',lines:[esc(e.message)]});f.hidden=false}
  finally{busy=false;if(btn.isConnected)btn.disabled=false}
}

// ------------------------------------------------------------ compat view
function compatView(){
  return `<div class="pagehead"><a class="flex mini backlink" href="#panels" data-pact="go" data-v="list">${U.ic('back')}VPN Panels</a><h1>Supported panels</h1></div>
  <section class="card pad full">${data?`<p class="note">Adapters are built from each panel’s published API. Live-verified: ${data.verified_live} of ${data.catalog_total}.</p><div class="ivm-cat">${data.catalog.map(c=>`<details><summary>${esc(c.name)} <span class="pill ${c.adapter?'':'unknown'}">${c.adapter?'Supported':'Not yet'}</span></summary><p class="note">${esc(c.evidence)}</p>${c.operations?'<p class="note">Read-only requests:</p><ul>'+c.operations.map(o=>`<li><code>${esc(o.method)} ${esc(o.path)}</code> — ${esc(o.semantics)}</li>`).join('')+'</ul>':''}</details>`).join('')}</div>`:'<p class="note">Loading…</p>'}</section>`;
}

// ------------------------------------------------------------------ wiring
function draw(){
  const el=root();if(!el)return;
  if(view.startsWith('node:')){if(!by('nodePage'))el.innerHTML=nodeSkeleton();fillNode();window.IVMNav?.restore();return}
  if(view==='connect'&&(by('pform')||by('pcard')))return; // never wipe a form being filled
  const y=window.scrollY;
  const html=view==='connect'?connectView():view==='compat'?compatView():view.startsWith('panel:')?detailView():listView();
  if(view!=='connect'&&el.firstElementChild&&el.dataset.v===view)IVMFx.patch(el,html);else el.innerHTML=html;el.dataset.v=view;
  if(view==='connect'){const f=by('pform');applyKind(f);window.IVMPop?.select(f.kind,'Panel type');document.dispatchEvent(new CustomEvent('ivm-examples'))}
  charts();
  if(Math.abs(window.scrollY-y)>2)window.scrollTo(0,y);
  window.IVMNav?.restore();
}
async function load(){
  if(view.startsWith('node:'))return loadNode();
  if(!view.startsWith('panel:'))return;
  const id=+view.split(':')[1];
  if(tab==='nodes'&&!data?.panels.find(p=>p.panel.id===id)?.snapshot?.device)return loadNodes(id);
  // Only the newest request for this panel AND range may paint.
  const gen=++loadGen,want=range;
  try{const r=await api('GET',`api/v1/panels/${id}/history?range=${want}`);
    if(gen!==loadGen||view!=='panel:'+id||range!==want)return;
    if(r.status===200){detail=r.body;detailErr=''}else detailErr=`History could not be loaded (HTTP ${r.status}).`;draw()}
  catch(e){if(gen===loadGen){detailErr='History could not be loaded: '+(e.message||'network error');draw()}}
}
async function refresh(){
  clearTimeout(timer);if(!root())return;
  if(document.hidden){timer=setTimeout(refresh,30000);return}
  try{const r=await api('GET','api/v1/panels');if(r.status===200){data=r.body;if(view==='connect'&&by('pform'))applyKind(by('pform'));
    if(view==='list'||view==='compat'||view.startsWith('panel:'))draw();
    if(view==='list')loadTrends();
    if(view.startsWith('node:')){const [pid,nid]=nodeIds();if(!isIf(nid))await loadNodes(pid);if(!nq.end)await loadNode();else fillNode()}
    else await load()}}catch{}
  timer=setTimeout(refresh,15000);
}
document.addEventListener('change',e=>{
  if(e.target.id==='nDate'&&e.target.value){const [y,m,d]=e.target.value.split('-').map(Number);
    // Midnight of that date in the chosen time zone.
    const start=T.localDayStart(Date.UTC(y,m-1,d,12)),w=windowOf();
    nq.end=w.span<=864e5?start+w.span:start+864e5;if(nq.end>=Date.now()-6e4)nq.end=null;nq.ev=null;replaceHash();fillNode();loadNode();return}
  const f=e.target.form;if(f?.id!=='pform')return;
  if(e.target.name==='kind'){applyKind(f);normalize(f)}
  if(e.target.name==='auth'){for(const d of f.querySelectorAll('[data-auth]'))d.hidden=d.dataset.auth!==f.auth.value;
    if(f.auth.value==='token')f.password.value='';else f.token.value=''}});
document.addEventListener('input',e=>{if(e.target.form?.id==='pform'&&e.target.name==='url'){clearTimeout(normTimer);normTimer=setTimeout(()=>normalize(e.target.form),450)}});
document.addEventListener('submit',e=>{if(e.target.id==='pform'){e.preventDefault();connect(e.target)}
  if(e.target.id==='geoForm'){e.preventDefault();saveGeo(e.target)}});
async function saveGeo(f){
  const [pid,nid]=nodeIds(),cc=f.cc.value||null,addr=f.addr.value.trim()||null;geoMsg='Saving…';fillNode();
  try{const r=await api('PUT',`api/v1/panels/${pid}/nodes/${encodeURIComponent(nid)}/location`,{country:cc,address:addr});
    geoMsg=r.status===200?(cc?`Saved · ${cname(cc)} (manual)`:'Saved · automatic from the node IP'):r.status===400?'Not saved: enter an IP address or a public host name.':`Not saved (HTTP ${r.status}).`;
    if(r.status===200){await loadNodes(pid);await loadNode()}}
  catch(e){geoMsg='Not saved: '+(e.message||'network error')}
  fillNode()}
document.addEventListener('toggle',e=>{const d=e.target;if(d.dataset?.ev){d.open?openEv.add(d.dataset.ev):openEv.delete(d.dataset.ev)}},true);
document.addEventListener('click',async e=>{
  const b=e.target.closest('[data-pact]');if(!b||!root()?.contains(b))return;
  const act=b.dataset.pact,v=b.dataset.v;if(b.tagName==='A')e.preventDefault();
  if(act==='go')return go(v,b.dataset.t);
  if(act==='mtsetup')return window.IVMApp.show('Prepare the router',ROUTER_SETUP);
  if(act==='usebase'||act==='keepbase'){const f=by('pform');if(!f)return;if(act==='usebase'){f.url.value=v;}f.dataset.keep=act==='keepbase'?v:'';by('presult').innerHTML='';return connect(f)}
  if(act==='open')return go('panel:'+b.dataset.id);
  if(act==='nodepage')return go('node:'+b.dataset.id+':'+v);
  if(act==='tab'){tab=v;replaceHash();draw();return load()}
  if(act==='nfilter'){filter=v;draw();return}
  if(act==='pin'){const id=b.dataset.id;try{localStorage.setItem('ivm-ov-scope',pinned(id)?'host':String(id))}catch{}draw();return}
  if(act==='sync'){const id=b.dataset.id;syncMsg='Reading the panel…';draw();
    try{const r=await api('POST',`api/v1/panels/${id}/sync`);
      if(r.status===202){const before=data?.panels.find(p=>p.panel.id===+id)?.recent?.at(-1)?.ts_ms||0;
        for(let i=0;i<20;i++){await new Promise(ok=>setTimeout(ok,1000));const q=await api('GET','api/v1/panels');if(q.status===200){data=q.body;const x=data.panels.find(p=>p.panel.id===+id),t=x?.recent?.at(-1)?.ts_ms||0;if(t>before){syncMsg=x.recent.at(-1).ok?'Synced just now.':'The panel did not answer: '+(x.last_error?.message||'see Connection');break}}}
        if(syncMsg==='Reading the panel…')syncMsg='Requested. The result appears with the next reading.'}
      else syncMsg=r.body.message||`Not synced (HTTP ${r.status}).`}
    catch(e){syncMsg='Not synced: '+(e.message||'network error')}
    draw();load();return}
  if(act==='geo'){geoOpen=!geoOpen;geoMsg='';fillNode();if(geoOpen)by('nGeo')?.scrollIntoView({block:'nearest'});return}
  if(act==='geoclose'){geoOpen=false;fillNode();return}
  if(act==='retry'){detailErr='';draw();return load()}
  if(act==='range'){range=+v;detail=null;draw();return load()}
  if(act==='nrange'){const w=windowOf();nq.r=v;if(nq.end){const span=NRANGES.find(x=>x[0]===v)[1];nq.end=w.from+span;if(nq.end>=Date.now()-6e4)nq.end=null}replaceHash();fillNode();return loadNode()}
  if(act==='nshift'){const w=windowOf();let end=w.to+(+v)*w.span;if(end>=Date.now()-6e4)end=null;nq.end=end;nq.ev=null;replaceHash();fillNode();return loadNode()}
  if(act==='nlive'){nq.end=null;nq.ev=null;replaceHash();fillNode();return loadNode()}
  if(act==='nmetric'){nq.m=v;replaceHash();reveal=true;fillNode();return}
  if(act==='evfocus'){selectEvent(v,false);by('nChart')?.scrollIntoView({block:'center',behavior:'smooth'});return}
  if(act==='evzoom'){const g=incidents(hist?.events||[]).find(g=>g.keys.includes(v));if(!g)return;
    const end=g.open?Date.now():g.end,len=end-g.start,r=NRANGES.find(x=>x[1]>=len*1.5)||NRANGES[4];
    nq.r=r[0];let to=Math.round(g.start+len/2+r[1]/2);if(to>=Date.now()-6e4)to=null;nq.end=to;nq.ev=g.key;replaceHash();fillNode();await loadNode();
    by('nChart')?.scrollIntoView({block:'center',behavior:'smooth'});return}
  const id=b.dataset.id;if(!id)return;
  if(act==='remove'){if(!confirm('Remove this panel connection from IVM? The panel itself is not changed.'))return;await api('DELETE','api/v1/panels/'+encodeURIComponent(id));await refresh();return go('list')}
  if(act==='enable'||act==='disable'){await api('POST',`api/v1/panels/${encodeURIComponent(id)}/${act}`);refresh()}
});
window.addEventListener('popstate',()=>{if(root()&&location.hash.startsWith('#panels')){const v=fromHash();const dir=Math.sign(String(v).length-String(view).length);view=v;detail=null;hist=null;histKey='';by('nodePage')?.remove();by('pform')&&(root().innerHTML='');draw();IVMFx.enter(root(),dir);load()}});
let rz=0;window.addEventListener('resize',()=>{clearTimeout(rz);rz=setTimeout(()=>{charts();if(view.startsWith('node:')&&by('nChart'))fillNode()},120)});
document.addEventListener('ivm-render',e=>{
  if(e.detail!=='panels'){clearTimeout(timer);return}
  view=fromHash();draw();refresh();
});
if(root()){view=fromHash();draw();refresh()}
})();
