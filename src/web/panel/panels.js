"use strict";
// VPN Panels: the connected panels, one page per panel and one per panel
// node. Credentials are sent once over the signed-in session; the API never
// returns them. Every number comes from the panel's own read-only API.
(()=>{
const U=window.UI,A=window.IVMApp,by=id=>document.getElementById(id),esc=U.esc,n=U.count;
const STATE={ok:['Connected','mint'],stale:['Stale','warn'],failed:['Not connected','bad'],pending:['Waiting','muted'],disabled:['Paused','muted']};
const NODE={online:['Online','mint'],offline:['Offline','bad'],error:['Error','bad'],connecting:['Connecting','warn'],limited:['Limited','warn'],disabled:['Paused','muted'],unknown:['Unknown','muted']};
let data=null,nodes=null,hist=null,nh=null,metric='lat',sel=U.pref('panel',''),nm='down_avg',syncing='';
const get=id=>data?.panels.find(p=>p.panel.id===+id);
const down=s=>['offline','error'].includes(s);
function problem(x){const c=x.snapshot?.nodes;
  if(x.state==='failed'||x.state==='stale')return x.last_error?.message||'The panel does not answer';
  if(x.last_error?.kind==='persistence')return x.last_error.message;
  if(x.state==='ok'&&c&&c.connected<c.total)return (c.total-c.connected)+' node'+(c.total-c.connected>1?'s':'')+' offline';return ''}
const about=x=>x?.last_ok_ms?'Last answer '+U.ago(x.last_ok_ms)+(x.last_error&&x.state!=='ok'?' · '+esc(x.last_error.message||'the panel does not answer'):''):'No answer yet';
const pick=()=>sel&&get(sel)?sel:data?.panels.length===1?String(data.panels[0].panel.id):'';
function trafficPane(){const p=pick(),e=U.stored({parts:'traffic',panel:p}),h=e.v?.traffic,O=window.IVMOverview,x=get(p),u=x?.snapshot?.users,all=data.panels.map(q=>({id:q.panel.id,name:q.panel.name}));
  return U.pane('VPN traffic','<small>'+(x?about(x):'Added up over the connected panels')+' · counted by the panel, not the traffic of this server</small>'+U.older(e)+(h?O.traffic(h,'pn-traffic',p):U.pending(e))
    +(x&&h?.online?.some(Number.isFinite)?'<h3>Users online</h3>'+U.chart('pn-users',h,[{n:'Users online',v:h.online}],{ticks:5,label:'Users online'})+(u?U.facts([['Online now',n(u.online)],['Active',u.active!=null?n(u.active):null],['Users in total',u.total!=null?n(u.total):null]]):''):''),'<div class="flex wrap">'+(all.length>1?O.panelPick({panels:all},p,'pnPick'):'')+U.ranges()+'</div>','id="pnTraffic"')}
function listHtml(st){
  if(!data)return st.failed?A.lost('The VPN panels'):'';const add=U.btn('data-pn="add"','Connect panel','add','primary');
  if(!data.panels.length)return U.box(U.empty('panels','No VPN panel connected','IVM shows the nodes and users of your panel and tells you when a node goes down. It only reads and never changes the panel.',add));
  return trafficPane()+'<div class="between"><p class="small">'+data.panels.filter(x=>x.state==='ok').length+' of '+data.panels.length+' connected</p>'+add+'</div>'
    +U.table('panels','VPN panels',[['Panel','name'],['Status','status','states'],['Nodes online','num'],['Users online','users'],['Last read','seen'],['Problem','problem']],data.panels.map(x=>{const [t,c]=STATE[x.state]||STATE.pending,s=x.snapshot,p=x.panel;
      return {id:p.id,href:'#panels/panel/'+p.id,name:esc(p.name),sub:esc(x.kind_label),cells:[U.chip(t,c),s?.nodes?n(s.nodes.connected)+' / '+n(s.nodes.total):'—',s?.users?.online!=null?n(s.users.online):'—',x.last_ok_ms?U.ago(x.last_ok_ms):'—',U.problem(problem(x))],menu:U.menu('data-pn="menu" data-id="'+p.id+'"',p.name)}}))}

// ---- one panel -------------------------------------------------------------------------
function panelHtml(id,tab,st){
  const back=U.back('panels','VPN Panels'),x=get(id);if(!data)return st.failed?back+A.lost('This panel'):'';
  if(!x)return back+U.box(U.empty('warn','This panel is not connected',''));
  const [t,c]=STATE[x.state]||STATE.pending,p=x.panel,s=x.snapshot,T=[['overview','Overview'],['nodes','Nodes'],['history','History'],['settings','Settings']];
  const body={overview,nodes:nodesTab,history:historyTab,settings}[tab](x,s,id);
  return back+'<div class="between wrap head"><div class="grow"><h2>'+esc(p.name)+'</h2><small>'+esc(x.kind_label)+(s?.version?' '+esc(s.version):'')+' · read '+U.ago(x.last_ok_ms)+'</small></div>'+U.chip(t,c)+'</div>'
    +'<nav class="tabs" aria-label="Panel">'+T.map(([k,l])=>'<a href="#panels/panel/'+id+(k==='overview'?'':'/'+k)+'" class="'+(k===tab?'active':'')+'"'+(k===tab?' aria-current="page"':'')+'>'+l+'</a>').join('')+'</nav>'+body}
const num=(k,v)=>'<div><small>'+k+'</small><b>'+v+'</b></div>',up=s=>s?.nodes?n(s.nodes.connected)+' / '+n(s.nodes.total):'—';
function overview(x,s,id){
  const u=s?.users||{},h=s?.remote_host,e=x.last_error&&x.state!=='ok'?x.last_error:null,pb=problem(x);
  const more=[...[['Users in total',u.total],['Disabled',u.disabled],['Expired',u.expired],['Data limit reached',u.limited],['On hold',u.on_hold]].filter(r=>r[1]!=null).map(([k,v])=>[k,n(v)]),...(s?.traffic?[['Uploaded',U.bytes(s.traffic.up_bytes)],['Downloaded',U.bytes(s.traffic.down_bytes)]]:[]),
    ...(h?[h.cpu_pct!=null&&['Panel server CPU',U.pct(h.cpu_pct)],h.mem_pct!=null&&['Panel server memory',U.pct(h.mem_pct)],h.disk_total&&['Panel server disk',U.pct(h.disk_used/h.disk_total*100)],h.uptime_s!=null&&['Panel server uptime',U.uptime(h.uptime_s)]].filter(Boolean):[]),...(s?.core_running!=null?[['VPN core',(s.core_version?esc(s.core_version)+' · ':'')+(s.core_running?'running':'stopped')]]:[])];
  const q=U.stored({parts:'traffic',panel:id}),tr=q.v?.traffic,O=window.IVMOverview;
  return (e?U.note('<b>'+esc(e.message||'The panel does not answer')+'</b><small>'+esc(e.action||'')+'</small>'):pb?'<a class="notice nwarn" href="#panels/panel/'+x.panel.id+'/nodes"><span class="mark">'+U.ic('warn')+'</span><div class="grow"><b>'+esc(pb)+'</b><small>Show the nodes</small></div></a>':s?.core_running===false?U.note('<b>The VPN core is stopped</b><small>The panel answers, but reports that its core is not running.</small>'):'')
    +U.box(s?'<div class="metrics">'+num('Users online',n(u.online))+num('Active users',n(u.active))+num('Nodes online',up(s))+num('Panel available, 24 h'+U.hint('availability'),x.availability_24h!=null?U.pct(x.availability_24h):'—')+'</div>'+(s.online_window?'<p class="small">Online means '+esc(s.online_window)+'.</p>':''):'<p class="small">Waiting for the first answer of the panel.</p>')
    +U.pane('Traffic',U.older(q)+(tr?O.traffic(tr,'pn-one',id):U.pending(q)),U.ranges(),'id="pnTraffic"')+(tr?.online?.some(Number.isFinite)?U.pane('Users online',U.chart('pn-on',tr,[{n:'Users online',v:tr.online}],{label:'Users online'})):'')
    +(more.length?'<details class="card pad more" data-k="pdetails"><summary>Details</summary>'+U.stats(more)+'</details>':'')}
const nodeProblem=v=>{const e=v.latest_event;return down(v.state)?v.message||(e?.kind==='offline'&&!e.end_ms?'Offline since '+U.time(e.start_ms,true):'Offline'):v.open_event==='traffic_drop'&&e?'Traffic '+Math.round(e.change_pct??0)+'% against usual':''};
function nodesTab(x,s,id){
  if(nodes?.id!==id)return '<div class="card skel"></div>';const N=nodes.x;if(!N)return A.lost('The nodes');
  if(!N.nodes.length)return U.box(U.empty('agents',s?.nodes?'This panel reports how many nodes it has, but not which':'This panel does not report its nodes',''));
  const rank=v=>down(v.state)?0:v.open_event?1:v.state!=='online'?2:3;
  return (N.panel_ok===false?U.note('The panel is not answering. These states are from '+U.time(N.observed_ms,true)+' and may be out of date.'):'')
    +U.table('pnodes','Nodes of the panel',[['Node','name'],['Status','status'],['Traffic','num'],['Online, 24 h','avail'],['Problem','problem']],[...N.nodes].sort((a,b)=>rank(a)-rank(b)||String(a.name).localeCompare(b.name,'en',{numeric:true})).map(v=>{const [t,c]=NODE[v.state]||NODE.unknown;
      return {id:v.id,href:'#panels/panel/'+id+'/node/'+encodeURIComponent(v.id),lead:U.flag(v.location?.country?.toLowerCase()||U.cc(v.name)),name:esc(U.plain(v.name)),sub:esc(v.address||''),cells:[U.chip(t,c),v.down_bps!=null&&!down(v.state)?U.mbps(v.down_bps):'—',v.samples_24h>=12?U.pct(v.availability_24h):'—',U.problem(nodeProblem(v))]}}))}
const METRIC={lat:['Response time',['lat'],'ms'],host:['Panel server',['cpu','mem'],'%']};
function historyTab(x,s,id){
  const h=hist?.id===id&&hist.r===U.range()?hist.x:undefined,[t,keys,unit]=METRIC[metric];let body='<div class="skel plotskel"></div>',ev='';
  if(h===null)body='<p class="mnone">History could not be loaded. This page retries by itself.</p>';
  if(h){const S=h.series||[],sets=keys.map(k=>S.map(p=>p[k]??null));const C=sets.map((v,i)=>({n:keys.length>1?['CPU','Memory'][i]:t,v}));body=sets.some(a=>a.some(Number.isFinite))?(keys.length>1?U.legend(C):'')+U.chart('panel',{t:S.map(p=>p.t)},C,{unit,label:t,tall:true}):'<p class="mnone">'+(S.length<2?'Collecting the first samples.':'This panel does not report this.')+'</p>';
    let prev=null;const L=[];for(const p of S){if(prev!==null&&p.ok!==prev)L.push(p);prev=p.ok}
    ev=U.box('<h2>Connection to the panel</h2>'+(L.length?'<ol class="tline">'+L.slice(-8).reverse().map(p=>'<li><i class="point '+(p.ok?'mint':'bad')+'"></i><div class="grow"><b>'+(p.ok?'Answering again':'Stopped answering')+'</b>'+(p.err?'<small>'+esc(String(p.err).replace(/_/g,' '))+'</small>':'')+'</div><time>'+U.time(p.t,true)+'</time></li>').join('')+'</ol>':'<p class="small">No interruption in this range.</p>'))}
  return U.box('<div class="between wrap">'+U.tabs(Object.entries(METRIC).map(([k,v])=>[k,v[0]]),metric,v=>'data-pmetric="'+v+'"')+U.ranges()+'</div><div class="histplot">'+body+'</div>')+ev}
function settings(x,s,id){const p=x.panel;
  return U.box(U.stats([['Type',esc(x.kind_label)],['Address',esc(p.address)],['Sign-in',p.auth==='token'?'API token':'User name and password'],['Read every',U.span(p.interval_s*1000)],...(p.private_ca?[['Certificate','Private CA']]:[])])
    +'<div class="flex wrap">'+(p.enabled?U.btn('data-pn="sync" data-id="'+id+'"','Read now','refresh'):'')+U.btn('data-pn="'+(p.enabled?'disable':'enable')+'" data-id="'+id+'"',p.enabled?'Pause':'Resume',p.enabled?'pause':'play')+U.btn('data-pn="remove" data-id="'+id+'"','Remove','trash','danger')+'</div><p class="small" id="psync" role="status">'+esc(syncing)+'</p>')}

// ---- one panel node ---------------------------------------------------------------------
const rate=v=>U.mbps(v);
function events(h){return (h.events||[]).slice(-10).reverse().map(e=>{const open=e.end_ms==null,dur=open?'':U.span(e.end_ms-e.start_ms);
  const [c,t,s]=e.kind==='offline'?['bad',open?'Offline':'Offline for '+dur,e.last_ok_ms?'Last seen online '+U.time(e.last_ok_ms,true):'']:e.kind==='traffic_drop'?['warn','Traffic dropped'+(open?'':' for '+dur),'From a usual '+rate(e.baseline?.bps)+' to '+rate(e.value_bps)+'. Low traffic alone does not prove a fault.']:['muted','The panel did not answer'+(open?'':' for '+dur),'The state of the node was unknown.'];
  return '<li><i class="point '+(open?c:'muted')+'"></i><div class="grow"><b>'+t+'</b><small>'+esc(s)+'</small></div><time>'+U.time(e.start_ms,true)+'</time></li>'}).join('')}
function nodeHtml(id,nid,st){
  const back=U.back('panels/panel/'+id+'/nodes',esc(get(id)?.panel.name||'Panel')+' nodes'),h=nh?.key===id+'|'+nid+U.range()?nh.x:undefined,v=(nodes?.id===id?nodes.x?.nodes:null)?.find(x=>x.id===nid)||h?.node;
  if(!v)return h===null?back+U.box(U.empty('warn','This node is not reported by the panel','')):st.failed?back+A.lost('This node'):'';
  const [t,c]=NODE[v.state]||NODE.unknown,pb=nodeProblem(v),M=[['down_avg','Traffic'],['cpu','CPU'],['mem_pct','Memory']].filter(([k])=>k==='down_avg'||h?.buckets?.some(b=>b[k]!=null)),x=h?.stats||{},Lo=v.location;
  let plot='<div class="skel plotskel"></div>';
  if(h){const F=nm==='down_avg'?[b=>b.down_avg==null?null:b.down_avg*8/1e6,b=>b.up_avg==null?null:b.up_avg*8/1e6]:[nm],D=U.dense({from_ms:h.from,to_ms:h.to,step_ms:h.bucket_ms,points:h.buckets},F),L=D.c.map((v,i)=>({n:nm!=='down_avg'?M.find(m=>m[0]===nm)[1]:i?'Upload':'Download',v})),marks=(h.events||[]).filter(e=>e.kind==='offline').map(e=>({from:e.start_ms,to:e.end_ms??h.to,label:'Offline'}));
    plot=(L.length>1?U.legend(L):'')+U.chart('pnode',D.g,L,{unit:nm==='down_avg'?'Mbps':'%',tall:true,marks,label:v.name,none:'Not reported in this range.'})}
  return back+'<div class="between wrap head"><div class="grow"><h2>'+U.flag(Lo?.country?.toLowerCase()||U.cc(v.name))+esc(U.plain(v.name))+'</h2><small>'+esc(v.address||'')+'</small></div>'+U.chip(t,c)+'</div>'
    +(pb?U.note('<b>'+esc(pb)+'</b><small>'+(down(v.state)?'The panel reports it. Check the node service and its server.':'Compare with the other nodes. If all dropped together, the cause is likely outside this node.')+'</small>'):'')
    +U.box('<div class="between wrap">'+U.tabs(M,nm,k=>'data-pnm="'+k+'"')+U.ranges()+'</div><div class="metrics">'+num('Download now',rate(x.down_now))+num('Upload now',rate(x.up_now))+num('Online',x.samples>=12?U.pct(x.availability_pct):'—')+num('Last online',x.last_online_ms?U.ago(x.last_online_ms):'—')+'</div><div class="histplot">'+plot+'</div>')
    +(h?U.box('<h2>Events</h2>'+(events(h)?'<ol class="tline">'+events(h)+'</ol>':'<p class="small">None in this range.</p>')):'')
    +'<details class="card pad more" data-k="node"><summary>Details</summary>'+U.stats([['Location',Lo?.country?esc(Lo.country)+' ('+({manual:'set by you',panel:'from the panel',geoip:'from its IP address'}[Lo.source]||'unknown')+')':'Unknown'],...(v.core_version?[['VPN core',esc(v.core_version)]]:[]),...(v.node_version?[['Node version',esc(v.node_version)]]:[]),...(v.uptime_s!=null?[['Uptime',U.uptime(v.uptime_s)]]:[])])+U.btn('data-pn="geo" data-id="'+id+'" data-v="'+esc(nid)+'"','Set location','edit')+'<p class="small">States and traffic come from the panel. IVM does not contact the node itself.</p></details>'}
function geo(id,nid){const L=(nodes?.x?.nodes||[]).find(x=>x.id===nid)?.location||{};
  A.show('Node location','<form id="geoForm" novalidate><label class="fl"><span class="lab">Country code <em>empty for automatic</em></span><input name="cc" maxlength="2" autocapitalize="characters" autocomplete="off" placeholder="DE" value="'+esc(L.manual||'')+'"></label><label class="fl"><span class="lab">Node address <em>if the panel does not report one</em></span><input name="addr" maxlength="255" spellcheck="false" autocapitalize="off" autocomplete="off" placeholder="203.0.113.10" value="'+esc(L.operator_address||'')+'"><small>Used only to look up the country. IVM never connects to it.</small></label><p class="ferr" id="geoErr" role="alert"></p><button class="btn primary wide" type="submit">Save</button></form>');
  const f=by('geoForm');f.onsubmit=async e=>{e.preventDefault();const r=await U.api('PUT','api/v1/panels/'+id+'/nodes/'+encodeURIComponent(nid)+'/location',{country:f.cc.value.trim().toUpperCase()||null,address:f.addr.value.trim()||null}).catch(()=>null);
    if(r?.ok){by('sheet').close();A.toast('Location saved');A.run()}else by('geoErr').textContent=r?.status===400?'Enter a two-letter country code and an IP address or public host name.':'Not saved. Try again.'}}

// ---- page ----------------------------------------------------------------------------------
const TABS=['nodes','history','settings'],tabOf=t=>TABS.includes(t)?t:'overview';
async function load([k,id,t,nid]){
  const j=p=>U.get(p).catch(()=>null),jobs=[U.get('api/v1/panels').then(async r=>{data=r;if(!k&&r.panels.length)await U.history({parts:'traffic',panel:pick()})})];
  if(k==='panel'&&!t)jobs.push(U.history({parts:'traffic',panel:id}));
  if(k==='panel'&&(t==='nodes'||t==='node'))jobs.push(j('api/v1/panels/'+id+'/nodes').then(x=>{nodes={id,x}}));
  if(k==='panel'&&t==='history')jobs.push(j('api/v1/panels/'+id+'/history?range='+U.hours()*3600).then(x=>{hist={id,x,r:U.range()}}));
  if(t==='node'){const to=Date.now();jobs.push(j('api/v1/panels/'+id+'/nodes/'+encodeURIComponent(nid)+'/history?from='+(to-U.hours()*36e5)+'&to='+to).then(x=>{nh={key:id+'|'+nid+U.range(),x}}))}
  await Promise.all(jobs)}
A.page('panels',{every:15000,ready:()=>!!data,load,enter(p,fresh){if(fresh)syncing='';nh=null;hist=null},html:([k,id,t,nid],s)=>k==='panel'?(t==='node'?nodeHtml(id,nid,s):panelHtml(id,tabOf(t),s)):listHtml(s)});

// ---- connecting -------------------------------------------------------------------------------
const KINDS=[
  ['pasarguard','PasarGuard',0,'The panel’s root address, without /dashboard/#/.'],['marzban','Marzban',0,'The panel’s root address, without /dashboard/.'],
  ['marzneshin','Marzneshin',0,'The panel’s root address, without /dashboard/. Node details need a sudo admin.'],['rebecca','Rebecca',0,'The panel’s root address, without /dashboard/.'],
  ['3x-ui','3X-UI / MHSanaei',0,'Include the web base path if you set one in the panel, without /panel/.','your-path'],['alireza-x-ui','Alireza X-UI',0,'Include the web base path if you set one in the panel, without /panel/.','your-path'],
  ['vpn-ui','VPN-UI (3X-UI based)',0,'Include the web base path if you set one. Password sign-in only.','your-path'],['remnawave','Remnawave',0,'The panel’s root address, without /auth/login. Create the API token in Remnawave settings.'],
  ['hiddify','Hiddify Manager',1,'Include the admin proxy path; the key is the admin UUID.','admin-proxy-path'],['s-ui','S-UI',1,'Include the web path if you set one. Create the API token in S-UI settings.','your-path'],
  ['h-ui','H-UI',0,'Include the web context path if you set one.','context-path'],['generic','Generic API',1,'The API’s base address. IVM sends only the GET requests in your mapping.'],
];
// Sign-in methods come from the backend catalog; the KINDS flag is only a
// fallback before the list has loaded.
const authModes=k=>(data?.catalog||[]).find(x=>x.adapter===k&&Array.isArray(x.auth))?.auth||(KINDS.find(x=>x[0]===k)?.[2]?['token']:['password','token']);
function connectForm(){
  A.show('Connect panel','<form id="pform" autocomplete="off" novalidate><label class="fl"><span class="lab">Panel type</span><select name="kind">'+KINDS.map(([v,l])=>'<option value="'+v+'">'+l+'</option>').join('')+'</select></label>'
    +'<label class="fl"><span class="lab">Panel address</span><input name="url" inputmode="url" spellcheck="false" autocapitalize="off" autocomplete="off" required><small data-kindhint></small></label><p class="small" data-urlnote role="status"></p>'
    +'<div class="tabs full" role="group" aria-label="Sign in with" data-authset><button type="button" data-pauth="password">User name and password</button><button type="button" data-pauth="token">API token</button></div><input type="hidden" name="auth" value="password">'
    +'<div class="fgrid" data-auth="password"><label class="fl"><span class="lab">User name</span><input name="username" autocomplete="off" autocapitalize="off" spellcheck="false"></label><label class="fl"><span class="lab">Password</span><input name="password" type="password" autocomplete="new-password"></label></div><label class="fl" data-auth="token" hidden><span class="lab">API token'+U.hint('token')+'</span><input name="token" type="password" autocomplete="off" spellcheck="false"></label><label class="fl"><span class="lab">Name <em>optional</em></span><input name="name" maxlength="48"></label>'
    +'<details class="more"><summary>Advanced</summary><label class="fl"><span class="lab">Read the panel</span><select name="interval_s"><option value="60">Every minute</option><option value="300" selected>Every 5 minutes</option><option value="900">Every 15 minutes</option></select></label><label class="fl"><span class="lab">Own certificate authority (PEM) <em>only if the panel uses one</em></span><textarea name="ca_pem" rows="3" spellcheck="false" placeholder="-----BEGIN CERTIFICATE-----"></textarea></label><label class="fl" data-generic hidden><span class="lab">Mapping (JSON)</span><textarea name="spec" rows="6" spellcheck="false"></textarea></label><div data-ops></div></details>'
    +'<p class="small">Use a read-only account. IVM never changes the panel, and sends the credentials only to this address.</p><div id="presult" role="status" aria-live="polite"></div><button class="btn primary wide" type="submit">Test and connect</button></form>');
  const f=by('pform');applyKind(f);f.onsubmit=e=>{e.preventDefault();connect(f)};let t=0;
  f.addEventListener('input',e=>{if(e.target.name==='url'){clearTimeout(t);t=setTimeout(()=>normalize(f),450)}});
  f.elements.kind.onchange=()=>{applyKind(f);normalize(f)};
  for(const b of f.querySelectorAll('[data-pauth]'))b.onclick=()=>setAuth(f,b.dataset.pauth)}
// Changing the method clears the fields of the other one, so a token typed
// for one panel type is never kept or sent for another.
function setAuth(f,m){f.elements.auth.value=m;for(const d of f.querySelectorAll('[data-auth]'))d.hidden=d.dataset.auth!==m;for(const b of f.querySelectorAll('[data-pauth]')){const on=b.dataset.pauth===m;b.classList.toggle('active',on);b.setAttribute('aria-pressed',on)}
  if(m==='token')f.elements.password.value=f.elements.username.value='';else f.elements.token.value=''}
function applyKind(f){
  const k=KINDS.find(x=>x[0]===f.elements.kind.value)||KINDS[0],modes=authModes(k[0]),ops=(data?.catalog||[]).find(x=>x.adapter===k[0])?.operations;
  f.querySelector('[data-generic]').hidden=k[0]!=='generic';if(k[0]==='generic')f.querySelector('details').open=true;f.querySelector('[data-authset]').hidden=modes.length<2;
  setAuth(f,modes.includes(f.elements.auth.value)?f.elements.auth.value:modes[0]);
  f.elements.url.placeholder='https://panel.example.com'+(k[4]?'/'+k[4]+'/':'');f.querySelector('[data-kindhint]').textContent=k[3];
  f.querySelector('[data-ops]').innerHTML=ops?.length?'<span class="lab">Read-only requests IVM sends</span><ul class="plain">'+ops.map(o=>'<li><code>'+esc(o.method)+' '+esc(o.path)+'</code></li>').join('')+'</ul>':''}
async function normalize(f){
  const note=f.querySelector('[data-urlnote]'),url=f.elements.url.value.trim();note.textContent='';if(!url)return null;
  const r=await U.api('POST','api/v1/panels/normalize',{kind:f.elements.kind.value,url}).catch(()=>null);if(!r?.ok)return null;const b=r.body;
  note.innerHTML=b.error?'<span class="warnline">'+esc(b.error)+'</span>':b.changed?'IVM will use <b>'+esc(b.url)+'</b> ('+esc(b.notes.join('; '))+').':'';return b}
const FAIL={bad_credentials:['Sign-in failed','Check the user name and password, or the token.'],insufficient_scope:['Not enough permissions','The account can sign in but cannot read statistics. Give it read permission.'],unsupported_version:['Unsupported panel or version','Check the panel type. Then copy the address you use to sign in to the panel, without the part after its path.'],certificate:['The panel’s certificate is not trusted','Install a valid certificate on the panel. If it uses its own certificate authority, add that under Advanced.'],timeout:['The panel did not answer in time','Check that it is running and reachable from this server.'],transport:['Panel not reachable','Check the address and port, that the panel is running, and that its firewall allows this server.'],redirect:['The address leads somewhere else','Open the panel in your browser and copy the address shown after it has loaded.'],invalid_url:['Address not valid','Enter it like https://panel.example.com:2053/your-path/.'],schema_drift:['Unexpected answer','The panel answered in an unexpected format. Check the panel type.'],refused:['Address not allowed','The address is on a network IVM does not contact.'],
  path:['Panel not found at this address','Something answered, but not this panel. Check the panel type and the path after the domain.'],permission:['Not enough permissions','Give the account read permission.'],rate_limited:['Too many requests','The panel is limiting requests. Wait a minute and try again.']};
const STAGES=['Connecting to the panel','Signing in','Reading statistics','Finding nodes'],AT={connect:0,auth:1,read:2,nodes:3},KAT={bad_credentials:1,insufficient_scope:2,unsupported_version:2,schema_drift:2};
async function connect(f){
  const b=f.querySelector('[type=submit]'),out=by('presult'),E=f.elements;if(b.disabled)return;b.disabled=true;out.innerHTML='';
  try{
    // The corrected address is shown, and an ambiguous one is asked about,
    // before any credential is sent.
    const nb=await normalize(f);if(nb?.error){out.innerHTML=U.note('<b>'+esc(nb.error)+'</b><small>'+FAIL.invalid_url[1]+'</small>');return}
    if(nb?.suggested&&f.dataset.keep!==nb.url){out.innerHTML=U.note('<b>Which address belongs to the panel?</b><small>'+esc(nb.url)+' '+esc(nb.suggest_note)+'. Nothing has been sent yet.</small><div class="flex wrap">'+U.btn('data-pbase="'+esc(nb.suggested)+'"','Use '+esc(nb.suggested),'','primary')+U.btn('data-pkeep="'+esc(nb.url)+'"','Keep '+esc(nb.url))+'</div>');return}
    const d={kind:E.kind.value,name:E.name.value.trim()||(KINDS.find(x=>x[0]===E.kind.value)?.[1]||'Panel').replace(/ \(.*|\s*\/.*/,''),url:nb?.url||E.url.value.trim(),auth:E.auth.value,interval_s:+E.interval_s.value,ca_pem:E.ca_pem.value.trim()||null,spec:E.kind.value==='generic'?E.spec.value.trim():null,approve:true};
    if(d.auth==='password'){d.username=E.username.value.trim();d.password=E.password.value}else d.token=E.token.value.trim();
    const L=U.flow(out,'Connecting…').step(STAGES[0]),r=await U.api('POST','api/v1/panels',d).catch(()=>null);if(!f.isConnected)return A.run();
    if(r?.status===201){f.reset();const c=r.body.nodes?.nodes_total;A.toast('Panel connected'+(c!=null?' · '+c+' node'+(c===1?'':'s')+' found':''));by('sheet').close();location.hash='#panels/panel/'+r.body.id;return A.run()}
    const er=r?.body.error||{},o=typeof er==='object'?er:{message:r.body.message||er},at=AT[o.stage]??KAT[o.kind]??0,w=FAIL[o.reason]||FAIL[o.kind];
    for(let i=0;i<at;i++)L.step(STAGES[i],true);L.step(STAGES[at],false).fail(r?w?.[0]||'Not connected':'IVM could not be reached',['<b>'+esc(o.message||'Nothing was saved.')+'</b>',esc(w?.[1]||o.action||'')]);
  }finally{if(b.isConnected)b.disabled=false}}

async function act(a,id){
  if(a==='remove')return A.ask('Remove panel','<p>Removes the connection and its history from IVM. The panel itself is not changed.</p>','Remove',async()=>{const r=await U.api('DELETE','api/v1/panels/'+id);if(!r.ok)return 'It could not be removed. Try again.';A.toast('Panel removed');if(A.path()[0])location.hash='#panels';else A.run()});
  if(a==='sync'){const was=get(id)?.recent?.at(-1)?.ts_ms||0;syncing='Reading the panel…';A.paint();
    const r=await U.api('POST','api/v1/panels/'+id+'/sync').catch(()=>null);
    if(r?.status!==202)syncing=r?.body.message||'The panel could not be read. Try again.';
    else for(let i=0;i<20&&syncing==='Reading the panel…';i++){await new Promise(f=>setTimeout(f,1000));await A.run();const x=get(id),l=x?.recent?.at(-1);if(l?.ts_ms>was)syncing=l.ok?'Read just now.':'The panel did not answer: '+(x.last_error?.message||'')}
    if(syncing==='Reading the panel…')syncing='Requested. The result appears in a moment.';A.toast(syncing);return A.paint()}
  const r=await U.api('POST','api/v1/panels/'+id+'/'+a).catch(()=>null);A.toast(r?.ok?(a==='enable'?'Panel resumed':'Panel paused'):'The change could not be saved. Try again');A.run()}
document.addEventListener('change',e=>{if(e.target.id==='pnPick'){sel=e.target.value;U.setPref('panel',sel);U.cancel();A.paint(true);A.run()}});
document.addEventListener('click',e=>{const g=s=>e.target.closest(s);let b;
  if((b=g('[data-pmetric]'))){metric=b.dataset.pmetric;return A.paint(true)}
  if((b=g('[data-pnm]'))){nm=b.dataset.pnm;return A.paint(true)}
  if((b=g('[data-pbase]'))){const f=by('pform');f.elements.url.value=b.dataset.pbase;return connect(f)}
  if((b=g('[data-pkeep]'))){const f=by('pform');f.dataset.keep=b.dataset.pkeep;return connect(f)}
  if(!(b=g('[data-pn]')))return;const a=b.dataset.pn,id=b.dataset.id,x=get(id);
  if(a==='add')return connectForm();if(a==='geo')return geo(id,b.dataset.v);
  if(a==='menu'&&x){const on=x.panel.enabled;return IVMPop.open(b,[{v:'sync',t:'Read now',icon:'refresh',off:!on},{v:on?'disable':'enable',t:on?'Pause':'Resume',icon:on?'pause':'play'},null,{v:'remove',t:'Remove',icon:'trash',danger:true}],v=>act(v,id),{label:'Actions for '+x.panel.name})}
  act(a,id)});
})();
