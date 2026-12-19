"use strict";
// VPN Panels: summary, one card per panel, a detail page per panel with its
// nodes and history, a Connect Panel screen and the supported-panels list.
// Credentials are sent once over the authenticated session; the API never
// returns them. Every number shown comes from the panel's own read-only API.
(()=>{
const by=id=>document.getElementById(id);
const esc=x=>String(x??'').replace(/[&<>"']/g,c=>({'&':'&amp;','<':'&lt;','>':'&gt;','"':'&quot;',"'":'&#39;'}[c]));
const fmt=n=>n==null?'—':Number(n).toLocaleString('en-US');
const bytes=n=>{if(n==null)return '—';const u=['B','KB','MB','GB','TB','PB'];let i=0,v=Number(n);while(v>=1024&&i<u.length-1){v/=1024;i++}return v.toFixed(i?1:0)+' '+u[i]};
const rate=n=>n==null?'—':(n*8/1e6).toFixed(n*8>=1e7?0:1)+' Mbps';
const pct=v=>v==null||!isFinite(v)?'—':v.toFixed(v>=99.95?2:1)+'%';
const dur=s=>{s=Math.max(0,Math.round(s));return s<60?s+' s':s<3600?Math.round(s/60)+' min':s<86400?Math.floor(s/3600)+' h '+Math.round(s%3600/60)+' min':Math.floor(s/86400)+' d '+Math.round(s%86400/3600)+' h'};
const ago=ms=>ms?dur((Date.now()-ms)/1000)+' ago':'never';
const hm=ms=>{const d=new Date(ms);return String(d.getHours()).padStart(2,'0')+':'+String(d.getMinutes()).padStart(2,'0')};
const STATE={ok:['isok','Connected'],stale:['','Stale'],failed:['isbad','Not connected'],pending:['unknown','Waiting'],disabled:['unknown','Paused']};
const NODE={online:['isok','Online'],offline:['isbad','Offline'],connecting:['','Connecting'],limited:['','Limited'],disabled:['unknown','Disabled'],unknown:['unknown','Unknown']};
const pill=([c,l])=>`<span class="pill ${c}"><i class="dot ${c==='isok'?'go':''}"></i>${l}</span>`;
const RANGES=[[3600,'1h'],[21600,'6h'],[86400,'24h'],[604800,'7d'],[2592000,'30d']];
let csrf='',data=null,detail=null,view='list',tab='overview',range=86400,node=null,busy=false,timer=0;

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
function go(v){view=v;node=null;if(v.startsWith('panel:')){tab='overview';detail=null}
  const h=v==='list'?'#panels':'#panels/'+v.replace(':','/');if(location.hash!==h)history.pushState(null,'',h);draw();load();window.scrollTo(0,0)}
function fromHash(){const m=location.hash.match(/^#panels\/(panel)\/(\d+)$|^#panels\/(connect|compat)$/);return m?(m[1]?'panel:'+m[2]:m[3]):'list'}

// ------------------------------------------------------------- list view
function kpi(label,value,sub=''){return `<div class="kpi"><small>${label}</small><b>${value}</b>${sub?`<span class="dim">${sub}</span>`:''}</div>`}
function summary(){
  const ps=data.panels,good=ps.filter(x=>x.snapshot);
  const sum=f=>{const v=good.map(f).filter(x=>x!=null);return v.length?v.reduce((a,b)=>a+b,0):null};
  const nodesOn=sum(x=>x.snapshot.nodes?.connected),nodesAll=sum(x=>x.snapshot.nodes?.total);
  const traffic=sum(x=>x.snapshot.traffic?x.snapshot.traffic.up_bytes+x.snapshot.traffic.down_bytes:null);
  return `<div class="kpis">${kpi('Connected panels',`${ps.filter(x=>x.state==='ok').length} / ${ps.length}`)}${kpi('Total users',fmt(sum(x=>x.snapshot.users?.total)))}${kpi('Online users',fmt(sum(x=>x.snapshot.users?.online)))}${kpi('Healthy nodes',nodesAll==null?'—':fmt(nodesOn))}${kpi('Offline nodes',nodesAll==null?'—':fmt(nodesAll-nodesOn))}${kpi('Total traffic',traffic==null?'—':bytes(traffic),'as reported by the panels')}</div>`;
}
function card(x){
  const p=x.panel,s=x.snapshot,u=s?.users||{},last=x.recent?.at(-1);
  const bars='<span class="sparkbars" aria-hidden="true">'+(x.recent||[]).slice(-18).map(r=>`<i class="${r.ok?'':'x'}"></i>`).join('')+'</span>';
  const traffic=s?.traffic?bytes(s.traffic.up_bytes+s.traffic.down_bytes):'—';
  return `<button class="card pcard" data-pact="open" data-id="${p.id}">
    <div class="between"><div class="grow"><b class="ell">${esc(p.name)}</b><small class="dim">${esc(x.kind_label)}</small></div>${pill(STATE[x.state]||STATE.pending)}</div>
    <div class="pgrid"><div><small>Online</small><b>${fmt(u.online)}</b></div><div><small>Active</small><b>${fmt(u.active)}</b></div><div><small>Nodes</small><b>${s?.nodes?fmt(s.nodes.connected)+' / '+fmt(s.nodes.total):'—'}</b></div><div><small>Traffic</small><b>${traffic}</b></div></div>
    <div class="between pfoot"><span class="dim">API ${last?.latency_ms!=null?Math.round(last.latency_ms)+' ms':'—'} · synced ${ago(x.last_ok_ms)} · 24 h ${pct(x.availability_24h)}</span>${bars}</div>
    ${x.last_error&&x.state!=='ok'?`<p class="note ivm-warn">${esc(x.last_error.message||x.last_error.kind)}</p>`:''}
  </button>`;
}
function listView(){
  if(!data)return '<section class="card full"><p class="note">Loading…</p></section>';
  const head=`<div class="between pagehead"><h1>VPN Panels</h1><button class="primary" data-pact="go" data-v="connect">+ Connect Panel</button></div>`;
  if(!data.panels.length)return head+`<section class="card full empty"><h2>No panel connected</h2><p class="note">Connect a panel to see its users, nodes and traffic. IVM signs in with a read-only account and never changes anything on the panel or its nodes.</p><div class="controls"><button class="primary" data-pact="go" data-v="connect">+ Connect Panel</button><button class="secondary" data-pact="go" data-v="compat">Supported panels</button></div></section>`;
  return head+`<section class="card full">${summary()}</section><div class="pcards">${data.panels.map(card).join('')}</div><div class="controls"><button class="link" data-pact="go" data-v="compat">Supported panels (${data.catalog_total})</button></div>`;
}

// ----------------------------------------------------------- detail view
function series(key){return (detail?.series||[]).map(p=>p[key]??null)}
function labels(){return (detail?.series||[]).map(p=>hm(p.t))}
// Cumulative counters → bytes per second; a drop is a counter reset.
function rates(key){const s=detail?.series||[];return s.map((p,i)=>{if(!i)return null;const a=s[i-1][key],b=p[key];if(a==null||b==null||b<a)return null;const dt=(p.t-s[i-1].t)/1000;return dt>0?(b-a)/dt*8/1e6:null})}
function chartBox(id,title,legend=''){return `<section class="card full"><div class="between cardHead"><h2>${title}</h2>${legend}</div><canvas class="chart" id="${id}"></canvas></section>`}
function kv(rows){return '<dl class="ivm-kv">'+rows.filter(r=>r).map(([k,v,t])=>`<dt>${k}</dt><dd>${v}${t?`<small>${esc(t)}</small>`:''}</dd>`).join('')+'</dl>'}
function overviewTab(x,s){
  const u=s?.users||{},h=s?.remote_host,last=detail.series.at(-1);
  const users=[['Online',u.online],['Active',u.active],['Total',u.total],['Disabled',u.disabled],['Expired',u.expired],['Data limit reached',u.limited],['On hold',u.on_hold]].filter(r=>r[1]!=null);
  const res=[];
  if(h){if(h.cpu_pct!=null)res.push(['CPU',pct(h.cpu_pct)]);
    if(h.mem_pct!=null)res.push(['Memory',pct(h.mem_pct)+(h.mem_total?` · ${bytes(h.mem_used)} / ${bytes(h.mem_total)}`:'')]);
    if(h.disk_total)res.push(['Disk',pct(h.disk_used/h.disk_total*100)+` · ${bytes(h.disk_used)} / ${bytes(h.disk_total)}`]);
    if(h.uptime_s!=null)res.push(['Uptime',dur(h.uptime_s)])}
  return `<section class="card half"><h2>Connection</h2>${kv([['Status',pill(STATE[x.state]||STATE.pending)],['API response',last?.lat!=null?Math.round(last.lat)+' ms':'—'],['Last sync',ago(x.last_ok_ms)],['24 h availability',pct(detail.availability_24h)],s?.version&&['Panel version',esc(s.version)],(s?.core_version||s?.core_running!=null)&&['Core',esc(s.core_version||'')+(s.core_running==null?'':s.core_running?' · running':' · stopped')]])}${x.last_error&&x.state!=='ok'?`<p class="note ivm-warn"><b>${esc(x.last_error.message||'')}</b><br>${esc(x.last_error.action||'')}</p>`:''}</section>
  <section class="card half"><h2>Users</h2><div class="pgrid">${users.map(([k,v])=>`<div><small>${k}</small><b>${fmt(v)}</b></div>`).join('')||'<p class="note">No user counts reported.</p>'}</div>${s?.online_window?`<p class="note">Online means ${esc(s.online_window)}.</p>`:''}</section>
  <section class="card half"><h2>Traffic</h2>${s?.traffic?kv([['Upload',bytes(s.traffic.up_bytes)],['Download',bytes(s.traffic.down_bytes)],['Total',bytes(s.traffic.up_bytes+s.traffic.down_bytes)]])+`<p class="note">${esc(s.traffic.scope)}. Cumulative counters, not live speed.</p>`:'<p class="note">This panel does not report traffic totals.</p>'}</section>
  <section class="card half"><h2>Panel host</h2>${res.length?kv(res)+`<p class="note">${esc(h.source)}. This is the panel's server, not this IVM server.</p>`:'<p class="note">This panel does not report its own host resources.</p>'}</section>
  ${s?.unavailable?.length?`<section class="card full"><details class="ivm-more"><summary>Not reported by this panel (${s.unavailable.length})</summary><ul>${s.unavailable.map(v=>`<li>${esc(v)}</li>`).join('')}</ul></details></section>`:''}`;
}
function nodeRow(n,live){
  const sub=n.down_since_ms?`down for ${dur((Date.now()-n.down_since_ms)/1000)}`:n.state==='online'?`${pct(n.availability)} available`:'';
  const extra=live?.cpu_pct!=null?` · CPU ${pct(live.cpu_pct)}`:'';
  return `<button class="row" data-pact="node" data-v="${esc(n.id)}"><span class="grow"><b class="ell">${esc(n.name)}</b><small>${sub}${extra}${n.present?'':' · no longer listed'}</small></span>${pill(NODE[n.state]||NODE.unknown)}</button>`;
}
function nodesTab(s){
  const list=detail.nodes||[];
  if(!list.length)return `<section class="card full"><p class="note">${s?.nodes?'This panel reports node counts but not individual nodes.':'This panel does not report its nodes, or the account cannot read them.'}</p></section>`;
  const on=list.filter(n=>n.present&&n.state==='online').length,present=list.filter(n=>n.present).length;
  const live=id=>s?.node_list?.find(n=>n.id===id);
  return `<section class="card full"><div class="between cardHead"><h2>Nodes</h2><b class="rate">${on} / ${present} online</b></div><div class="lineList">${list.map(n=>nodeRow(n,live(n.id))).join('')}</div>
  <p class="note">States are reported by the panel. They are not a direct network test of the node.</p></section>${chartBox('c-nodes','Nodes online')}`;
}
function nodeDetail(s){
  const n=detail.nodes.find(x=>x.id===node);if(!n)return '';
  const live=s?.node_list?.find(x=>x.id===node)||{};
  const res=[];
  if(live.cpu_pct!=null)res.push(['CPU',pct(live.cpu_pct)]);
  if(live.mem_total)res.push(['Memory',pct(live.mem_used/live.mem_total*100)+` · ${bytes(live.mem_used)} / ${bytes(live.mem_total)}`]);
  if(live.up_bps!=null)res.push(['Throughput',`↑ ${rate(live.up_bps)} · ↓ ${rate(live.down_bps)}`]);
  if(live.uptime_s!=null)res.push(['Node uptime',dur(live.uptime_s)]);
  if(live.core_version)res.push(['Core version',esc(live.core_version)]);
  if(live.node_version)res.push(['Node version',esc(live.node_version)]);
  return `<section class="card full ndetail"><div class="between cardHead"><h2>${esc(n.name)}</h2><button class="icon" data-pact="node" data-v="" aria-label="Close">✕</button></div>
  ${kv([['Status',pill(NODE[n.state]||NODE.unknown)],['Node ID',esc(n.id)],live.address&&['Address',esc(live.address)],['Last seen online',n.last_online_ms?ago(n.last_online_ms):'not in this range'],['Last status change',n.changed_ms?ago(n.changed_ms):'none in this range'],n.down_since_ms&&['Current downtime',dur((Date.now()-n.down_since_ms)/1000)],['Downtime in range',dur(n.downtime_ms/1000)],['Availability',pct(n.availability)+` · ${n.observations} reads`],live.message&&['Latest message',esc(live.message)]])}
  ${res.length?'<h3>Resources</h3>'+kv(res):'<p class="note">This panel does not report CPU, memory or traffic for individual nodes.</p>'}
  ${n.changes.length?'<h3>Recent changes</h3><ul class="timeline">'+n.changes.slice().reverse().slice(0,12).map(c=>`<li><b>${hm(c.ts_ms)}</b> ${esc((NODE[c.from]||NODE.unknown)[1])} → ${esc((NODE[c.to]||NODE.unknown)[1])}</li>`).join('')+'</ul>':''}</section>`;
}
function settingsTab(x){
  const p=x.panel;
  return `<section class="card full"><h2>Connection settings</h2>${kv([['Type',esc(x.kind_label)],['Address',esc(p.address)],['Sign-in',p.auth==='token'?'API token':'User name and password'],['Refresh',`every ${Math.round(p.interval_s/60)} min`],p.private_ca&&['Certificate','private CA']])}
  <div class="controls"><button class="secondary" data-pact="${p.enabled?'disable':'enable'}" data-id="${p.id}">${p.enabled?'Pause reads':'Resume reads'}</button><button class="secondary danger" data-pact="remove" data-id="${p.id}">Remove connection</button></div>
  <p class="note">Removing the connection deletes it from IVM only. The panel is not changed.</p></section>`;
}
function detailView(){
  const id=+view.split(':')[1],x=data?.panels.find(p=>p.panel.id===id);
  if(!x)return `<div class="pagehead"><button class="link" data-pact="go" data-v="list">‹ VPN Panels</button></div><section class="card full"><p class="note">${data?'This panel is not connected.':'Loading…'}</p></section>`;
  const s=detail?.latest||x.snapshot;
  const tabs=[['overview','Overview'],['nodes','Nodes'],['traffic','Traffic'],['users','Users'],['history','History'],['settings','Settings']];
  let body='<section class="card full"><p class="note">Loading…</p></section>';
  if(detail){
    if(tab==='overview')body=overviewTab(x,s);
    if(tab==='nodes')body=(node?nodeDetail(s):'')+nodesTab(s);
    if(tab==='traffic')body=s?.traffic?chartBox('c-traffic','Throughput (from counters)','<span class="dim">Mbps</span>')+'<p class="note">Speeds are computed from the change of the panel’s cumulative counters between reads; a counter reset is skipped.</p>':'<section class="card full"><p class="note">This panel does not report traffic counters.</p></section>';
    if(tab==='users')body=chartBox('c-online','Online users')+chartBox('c-active','Active users');
    if(tab==='history')body=chartBox('c-lat','API response time','<span class="dim">ms</span>')+chartBox('c-res','Panel host CPU and memory','<span class="dim">%</span>')+`<p class="note">${fmt(detail.reads)} reads in this range.</p>`;
    if(tab==='settings')body=settingsTab(x);
  }
  return `<div class="pagehead"><button class="link" data-pact="go" data-v="list">‹ VPN Panels</button><div class="between"><h1 class="ell">${esc(x.panel.name)}</h1>${pill(STATE[x.state]||STATE.pending)}</div><small class="dim">${esc(x.kind_label)}${s?.version?' '+esc(s.version):''}</small></div>
  <div class="tabs" role="tablist">${tabs.map(([k,l])=>`<button role="tab" aria-selected="${tab===k}" class="${tab===k?'sel':''}" data-pact="tab" data-v="${k}">${l}</button>`).join('')}</div>
  ${['traffic','users','history','nodes'].includes(tab)?`<div class="range">${RANGES.map(([v,l])=>`<button data-pact="range" data-v="${v}" class="${range===v?'sel':''}" aria-pressed="${range===v}">${l}</button>`).join('')}</div>`:''}
  <div class="grid">${body}</div>`;
}
function charts(){
  if(!detail||!window.Graphics)return;
  const dark=document.documentElement.dataset.mode==='dark',gold=dark?'#ffbf24':'#b27400',cool=dark?'#9caacf':'#596d9e',L=labels();
  const plot=(id,ss,cs)=>{const c=by(id);if(c)Graphics.plot(c,ss,cs,L,null,true)};
  plot('c-online',[series('online')],[gold]);plot('c-active',[series('active')],[gold]);
  plot('c-lat',[series('lat')],[gold]);plot('c-res',[series('cpu'),series('mem')],[gold,cool]);
  plot('c-traffic',[rates('down'),rates('up')],[gold,cool]);plot('c-nodes',[series('nodes_on')],[gold]);
}

// ---------------------------------------------------------- connect view
const KINDS=[
  ['pasarguard','PasarGuard',0,'The panel’s root address, e.g. https://panel.example.com/ (not /dashboard/).'],
  ['marzban','Marzban',0,'The panel’s root address, without /dashboard/.'],
  ['marzneshin','Marzneshin',0,'Node details need a sudo admin.'],
  ['rebecca','Rebecca',0,'Marzban-compatible API.'],
  ['3x-ui','3X-UI / MHSanaei',0,'Include the web base path, e.g. https://panel.example.com:2053/secret/.'],
  ['alireza-x-ui','Alireza X-UI',0,'Include the web base path.'],
  ['x-ui','X-UI 0.3.x (vaxilu)',0,'User counts are not available on 0.3.x.'],
  ['remnawave','Remnawave',1,'Create a read-only API token in Remnawave.'],
  ['hiddify','Hiddify Manager',1,'Include the admin proxy path; the key is the admin UUID.'],
  ['s-ui','S-UI',1,'Create an API token in S-UI settings.'],
  ['h-ui','H-UI',0,'Include the web context path.'],
  ['generic','Generic API',1,'Reviewed GET-only mapping with an API token.'],
];
function connectView(){
  return `<div class="pagehead"><button class="link" data-pact="go" data-v="list">‹ VPN Panels</button><h1>Connect Panel</h1></div>
  <section class="card full narrow"><form id="pform" class="ivm-form" autocomplete="off" novalidate>
    <label>Panel type<select name="kind">${KINDS.map(([v,l])=>`<option value="${v}">${l}</option>`).join('')}</select><small data-kindhint></small></label>
    <label>Panel name<input name="name" maxlength="48" required placeholder="Main"></label>
    <label>Panel URL<input name="url" inputmode="url" spellcheck="false" autocapitalize="off" required placeholder="https://panel.example.com/"><small data-urlnote></small></label>
    <fieldset data-authset><legend>Sign in with</legend><label class="inline"><input type="radio" name="auth" value="password" checked> User name and password</label><label class="inline"><input type="radio" name="auth" value="token"> API token</label></fieldset>
    <div data-auth="password"><label>User name<input name="username" autocomplete="off" autocapitalize="off" spellcheck="false"></label><label>Password<input name="password" type="password" autocomplete="new-password"></label></div>
    <div data-auth="token" hidden><label>API token<input name="token" type="password" autocomplete="off" spellcheck="false"></label></div>
    <details class="ivm-more"><summary>Advanced settings</summary>
      <label>Refresh<select name="interval_s"><option value="60">Every minute</option><option value="300" selected>Every 5 minutes</option><option value="900">Every 15 minutes</option></select></label>
      <label>Private CA certificate (PEM)<textarea name="ca_pem" rows="3" spellcheck="false" placeholder="-----BEGIN CERTIFICATE-----"></textarea></label>
      <div data-generic hidden><label>Mapping (JSON)<textarea name="spec" rows="6" spellcheck="false"></textarea></label></div>
    </details>
    <p class="note">Use an account that can only read statistics. IVM never changes users, nodes or settings.</p>
    <div class="controls"><button class="primary" type="submit">Test &amp; Connect</button><button type="button" class="link" data-pact="go" data-v="compat">Supported panels</button></div>
  </form><div id="presult" role="status" aria-live="polite"></div></section>`;
}
function applyKind(f){
  const k=KINDS.find(x=>x[0]===f.kind.value)||KINDS[0],tokenOnly=!!k[2];
  f.querySelector('[data-generic]').hidden=k[0]!=='generic';
  f.querySelector('[data-authset]').hidden=tokenOnly;
  if(tokenOnly)f.auth.value='token';
  f.querySelector('[data-kindhint]').textContent=k[3];
  for(const d of f.querySelectorAll('[data-auth]'))d.hidden=d.dataset.auth!==f.auth.value;
}
let normTimer=0;
async function normalize(f){
  const note=f.querySelector('[data-urlnote]'),url=f.url.value.trim();
  if(!url){note.textContent='';return}
  try{const r=await api('POST','api/v1/panels/normalize',{kind:f.kind.value,url});
    if(r.status!==200)return;
    note.innerHTML=r.body.error?`<span class="ivm-warn">${esc(r.body.error)}</span>`:r.body.changed?`IVM will use <b>${esc(r.body.url)}</b> (${esc(r.body.notes.join('; '))}). Same server, so credentials stay on it.`:'';
  }catch{}
}
const HINT={bad_credentials:'Check the user name and password, or the token.',insufficient_scope:'The account can sign in but cannot read statistics. Give it read permission.',unsupported_version:'Check the panel type and the address: it must be the panel’s API base, not a dashboard page.',certificate:'The panel’s certificate is not trusted. Fix it, or add its private CA under Advanced settings.',timeout:'The panel did not answer in time. Check that it is running and reachable from this server.',transport:'IVM could not connect. Check the address, port and firewall.',redirect:'The address redirects. Enter the final address.',invalid_url:'Check the address: https://host[:port]/base-path/.',schema_drift:'The panel answered in an unexpected format. Check the panel type.',refused:'The address is on a network IVM does not contact.'};
async function connect(f){
  if(busy)return;busy=true;const btn=f.querySelector('button[type=submit]');btn.disabled=true;
  const out=by('presult');out.innerHTML='<p class="note">Checking the address, certificate and sign-in…</p>';
  const b={kind:f.kind.value,name:f.name.value.trim(),url:f.url.value.trim(),auth:f.auth.value,interval_s:+f.interval_s.value,ca_pem:f.ca_pem.value.trim()||null,spec:f.kind.value==='generic'?f.spec.value.trim():null,approve:true};
  if(b.auth==='password'){b.username=f.username.value.trim();b.password=f.password.value}else b.token=f.token.value.trim();
  try{
    const r=await api('POST','api/v1/panels',b);
    if(r.status===201){f.reset();await refresh();go('panel:'+r.body.id);return}
    const er=r.body.error||{};
    const msg=typeof er==='object'?er.message:r.body.message||er;
    out.innerHTML=`<p class="note ivm-warn"><b>${esc(msg||'Not connected.')}</b><br>${esc(HINT[er.kind]||er.action||'')}</p>${r.body.operations?.length?`<details class="ivm-more"><summary>Requests sent (${r.body.operations.length})</summary><ul>${r.body.operations.map(o=>`<li><code>${esc(o.method)} ${esc(o.path)}</code> → ${o.status??'no answer'}</li>`).join('')}</ul></details>`:''}`;
  }catch(e){out.innerHTML=`<p class="note ivm-warn">${esc(e.message)}</p>`}
  finally{busy=false;btn.disabled=false}
}

// ------------------------------------------------------------ compat view
function compatView(){
  return `<div class="pagehead"><button class="link" data-pact="go" data-v="list">‹ VPN Panels</button><h1>Supported panels</h1></div>
  <section class="card full">${data?`<p class="note">Adapters are built from each panel’s published API. Live-verified: ${data.verified_live} of ${data.catalog_total}.</p><div class="ivm-cat">${data.catalog.map(c=>`<details><summary>${esc(c.name)} <span class="pill ${c.adapter?'':'unknown'}">${c.adapter?'Supported':'Not yet'}</span></summary><p class="note">${esc(c.evidence)}</p>${c.operations?'<p class="note">Read-only requests:</p><ul>'+c.operations.map(o=>`<li><code>${esc(o.method)} ${esc(o.path)}</code> — ${esc(o.semantics)}</li>`).join('')+'</ul>':''}</details>`).join('')}</div>`:'<p class="note">Loading…</p>'}</section>`;
}

// ------------------------------------------------------------------ wiring
function draw(){
  const el=root();if(!el)return;
  const y=window.scrollY;
  el.innerHTML=view==='connect'?connectView():view==='compat'?compatView():view.startsWith('panel:')?detailView():listView();
  if(view==='connect'){const f=by('pform');applyKind(f)}
  charts();
  if(Math.abs(window.scrollY-y)>2)window.scrollTo(0,y);
}
async function load(){
  if(!view.startsWith('panel:'))return;
  const id=view.split(':')[1];
  try{const r=await api('GET',`api/v1/panels/${id}/history?range=${range}`);if(r.status===200&&view==='panel:'+id){detail=r.body;draw()}}catch{}
}
async function refresh(){
  clearTimeout(timer);if(!root())return;
  try{const r=await api('GET','api/v1/panels');if(r.status===200){data=r.body;if(view!=='connect')draw();await load()}}catch{}
  timer=setTimeout(refresh,30000);
}
document.addEventListener('change',e=>{const f=e.target.form;if(f?.id!=='pform')return;
  if(e.target.name==='kind'){applyKind(f);normalize(f)}
  if(e.target.name==='auth')for(const d of f.querySelectorAll('[data-auth]'))d.hidden=d.dataset.auth!==f.auth.value});
document.addEventListener('input',e=>{if(e.target.form?.id==='pform'&&e.target.name==='url'){clearTimeout(normTimer);normTimer=setTimeout(()=>normalize(e.target.form),450)}});
document.addEventListener('submit',e=>{if(e.target.id==='pform'){e.preventDefault();connect(e.target)}});
document.addEventListener('click',async e=>{
  const b=e.target.closest('[data-pact]');if(!b)return;
  const act=b.dataset.pact,v=b.dataset.v;
  if(act==='go')return go(v);
  if(act==='open')return go('panel:'+b.dataset.id);
  if(act==='tab'){tab=v;node=null;draw();return}
  if(act==='range'){range=+v;detail=null;draw();return load()}
  if(act==='node'){node=v||null;draw();if(node)by('panelsView').querySelector('.ndetail')?.scrollIntoView({block:'start',behavior:'smooth'});return}
  const id=b.dataset.id;if(!id)return;
  if(act==='remove'){if(!confirm('Remove this panel connection from IVM? The panel itself is not changed.'))return;await api('DELETE','api/v1/panels/'+encodeURIComponent(id));await refresh();return go('list')}
  if(act==='enable'||act==='disable'){await api('POST',`api/v1/panels/${encodeURIComponent(id)}/${act}`);refresh()}
});
window.addEventListener('popstate',()=>{if(root()){view=fromHash();detail=null;draw();load()}});
window.addEventListener('resize',()=>charts());
document.addEventListener('ivm-render',e=>{
  if(e.detail!=='panels'){clearTimeout(timer);return}
  view=fromHash();draw();refresh();
});
// The dashboard may render this page before this script loads.
if(root()){view=fromHash();draw();refresh()}
})();
