"use strict";
// Nodes (v1 design): paired server nodes (IVM agents that report to this
// Mother server) and the nodes of connected VPN panels. A server node only
// connects out to the Mother: it sends heartbeats with its resources and the
// results of the network checks assigned to it. Every value shown here comes
// from those heartbeats; nothing is simulated.
(()=>{
const U=window.UI,by=id=>document.getElementById(id),esc=U.esc;
let csrf='',timer=0,range='24H',seq=0,pairing=null,metric='cpu_pct';
const METRICS=[['cpu_pct','CPU'],['mem_pct','Memory'],['disk_pct','Disk /'],['swap_pct','Swap']];
const STATE={online:['Online','mint'],offline:['Offline','bad'],waiting:['Waiting','muted']};
const ago=ms=>{if(!ms)return 'never';const s=Math.max(0,Math.round((Date.now()-ms)/1000));return s<60?s+' s ago':s<3600?Math.round(s/60)+' min ago':s<172800?Math.round(s/3600)+' h ago':Math.round(s/86400)+' d ago'};
const pct=v=>Number.isFinite(v)?(v<10?v.toFixed(1):Math.round(v))+'%':'—';
const mbps=v=>Number.isFinite(v)?(v*8/1e6).toFixed(2)+' Mbps':'—';
const up=v=>{if(!Number.isFinite(v))return '—';const d=Math.floor(v/86400),h=Math.floor(v/3600)%24,m=Math.floor(v/60)%60;return d?d+'d '+h+'h':h?h+'h '+m+'m':m+'m'};
async function token(){if(csrf)return csrf;const r=await fetch('api/v1/session',{credentials:'same-origin',cache:'no-store'});if(r.status===401){document.dispatchEvent(new CustomEvent('ivm-session-expired'));throw new Error('signed out')}csrf=(await r.json()).csrf||'';return csrf}
async function api(method,path,body){
  const h={'Accept':'application/json'};
  if(method!=='GET'){h['X-CSRF-Token']=await token();h['Content-Type']='application/json'}
  const r=await fetch(path,{method,headers:h,credentials:'same-origin',cache:'no-store',body:body?JSON.stringify(body):undefined});
  if(r.status===401){document.dispatchEvent(new CustomEvent('ivm-session-expired'));throw new Error('signed out')}
  let j={};try{j=await r.json()}catch{}
  return {status:r.status,body:j};
}
const sub=()=>{const [p,x]=location.hash.slice(1).split('?')[0].split('/');return p==='agents'?(/^\d+$/.test(x||'')?+x:null):undefined};
const root=()=>by('agentsView');
function paint(html){const el=root();if(!el||U.inspecting())return;if(el._h===html)return;el._h=html;el.innerHTML=html;U.hydrate(el)}
function heartbeat(a){return a.state==='waiting'?'Paired · waiting for the first heartbeat':a.state==='online'?'Heartbeat · '+ago(a.last_seen_ms):'No heartbeat · last '+ago(a.last_seen_ms)}
function nodeRow(a){const [t,c]=STATE[a.state]||STATE.waiting,l=a.latest||{};
  return '<a class="row" href="#agents/'+a.id+'" data-agent="'+a.id+'">'+U.flag(a.country?a.country.toLowerCase():'')+'<span class="grow"><b class="clip">'+esc(a.name)+'</b><small class="clip">'+esc(heartbeat(a))+(a.state==='online'&&Number.isFinite(l.cpu_pct)?' · CPU '+pct(l.cpu_pct)+' · Memory '+pct(l.mem_pct):'')+'</small></span>'+U.chip(t,c)+U.ic('next')+'</a>'}
async function list(){
  const [A,P]=await Promise.all([api('GET','api/v1/agents'),api('GET','api/v1/panels')]);
  if(sub()!==null)return;
  const ag=A.status===200?A.body.agents||[]:null,on=ag?ag.filter(a=>a.state==='online').length:0;
  const pn=P.status===200?(P.body.panels||[]).filter(x=>x.panel.enabled!==false):[];
  const nodes=ag==null?'<p class="empty small">Server nodes could not be loaded. '+U.btn('data-nd="retry"','Retry','refresh')+'</p>'
    :ag.length?U.rows(ag.map(nodeRow).join('')):'<p class="empty small">No server node is paired yet. Connect one to run network checks from another server and see its resources here.</p>';
  const panels=pn.length?U.rows(pn.map(x=>{const n=x.snapshot?.nodes;return U.row('panels/panel/'+x.panel.id+'/nodes','panels',esc(x.panel.name),esc(x.kind_label||''),n&&n.total!=null?U.chip((n.connected??'—')+' / '+n.total,n.connected===n.total?'mint':'warn'):U.chip('No data','muted'))}).join('')):'<p class="empty small">No VPN panel is connected.</p>';
  paint(U.stack('<div class="between">'+U.chip(ag?on+' online':'Unknown',ag&&on?'mint':'muted')+U.btn('data-nd="join"','Connect node','add','primary')+'</div>'
    +U.box(U.title('Server nodes')+'<p class="small">Run network checks from a paired server. Nodes only connect out to this server.</p>'+nodes)
    +U.box(U.title('Panel nodes',U.go('VPN Panels','panels'))+panels)));
}
function bucket(d,from,to,step,key){const m=new Map();for(const p of d){const v=p[key];if(!Number.isFinite(v))continue;const t=Math.floor(p.ts_ms/step)*step,c=m.get(t)||[0,0];c[0]+=v;c[1]++;m.set(t,c)}
  return {from_ms:from,to_ms:to,step_ms:step,points:[...m].map(([t,[s,n]])=>({t,v:s/n}))}}
async function detail(id){
  const my=++seq,r=range.toLowerCase();
  const [A,H]=await Promise.all([api('GET','api/v1/agents'),api('GET','api/v1/agents/'+id+'/history?range='+r)]);
  if(my!==seq||sub()!==id)return;
  const a=(A.body.agents||[]).find(x=>x.id===id);
  if(!a){paint(U.stack(U.back('agents','Nodes')+U.box('<p class="empty small">This node no longer exists.</p>')));return}
  const [t,c]=STATE[a.state]||STATE.waiting,l=a.latest||{},h=H.status===200?H.body:null;
  const d=h?bucket(h.points||[],h.from_ms,h.to_ms,h.step_ms,metric):null,D=U.dense(d,['v']);
  const chart=D.sets[0].some(Number.isFinite)?U.plot('agent',[D.sets[0]],D.times,'%',{hi:100,lo:0,label:esc(a.name)+' '+METRICS.find(m=>m[0]===metric)[1]+' usage'}):'<p class="empty small">No samples in this range yet.</p>';
  paint(U.stack(U.back('agents','Nodes')+U.title(U.flag(a.country?a.country.toLowerCase():'')+' '+esc(a.name),U.chip(t,c,'bg'))
    +U.histBox(U.tabs(METRICS,metric,v=>'data-ndm="'+v+'"'),range,v=>'data-ndr="'+v+'"','<div class="legend">'+U.stat(pct(l[metric]).replace('%',''),'%')+'</div>',chart,d?.from_ms,d?.to_ms)
    +'<div class="two">'+U.box(U.title('Node')+U.stats([['State',t],['Source','IVM agent'],['Last heartbeat',a.last_seen_ms?U.time(a.last_seen_ms,true)+' · '+ago(a.last_seen_ms):'Never'],['Host name',esc(a.hostname||'—')],['Connects from',esc(a.address||'—')],['Version',esc(a.version||'—')],['Network checks',String(a.checks)]]))
    +U.box(U.title('Resources',a.state==='online'?'':'<small class="dim">Last reported</small>')+U.stats([['CPU',pct(l.cpu_pct)],['Memory',pct(l.mem_pct)],['Disk /',pct(l.disk_pct)],['Swap',pct(l.swap_pct)],['Load (1 min)',Number.isFinite(l.load1)?l.load1.toFixed(2):'—'],['Download',mbps(l.rx_bps)],['Upload',mbps(l.tx_bps)],['Uptime',up(l.uptime_s)]]))+'</div>'
    +'<div class="flex wrap">'+U.btn('data-nd="checks"','Network checks','trend','primary')+U.btn('data-nd="remove" data-id="'+a.id+'"','Remove node','trash')+'</div>'));
}
function joinForm(){
  pairing=null;
  IVMApp.show('Connect server node','<form id="ndForm" class="ivm-form" autocomplete="off"><label>Node name<input name="name" required maxlength="40" placeholder="Iran 02"></label><small>The country is detected from the address the node connects from.</small><button class="btn primary" type="submit">Prepare pairing</button><p class="small" id="ndErr" role="alert"></p></form>');
  by('ndForm').onsubmit=async e=>{e.preventDefault();const f=e.target,b=f.querySelector('button');b.disabled=true;
    const r=await api('POST','api/v1/agents/pair',{name:f.name.value});b.disabled=false;
    if(r.status!==200){by('ndErr').textContent=r.body.message||'The pairing could not be prepared.';return}
    showPairing(f.name.value.trim(),r.body)};
}
function showPairing(name,p){
  const before=new Set();
  pairing={name,expires:p.expires_ms,known:before};
  api('GET','api/v1/agents').then(r=>{for(const a of r.body.agents||[])before.add(a.id)});
  const exp=U.time(p.expires_ms,false,false);
  IVMApp.show('Pair '+esc(name),'<p>On the remote server, run these commands as root. The second one asks for the one-time code.</p>'
   +'<div class="method"><b>1 · Install IVM as a server node</b> <small>(skip if IVM is already installed)</small><br><code id="ndInstall">'+esc(p.install)+'</code></div>'+U.btn('data-nd="copy" data-v="ndInstall"','Copy','copy')
   +'<div class="method"><b>2 · Pair</b><br><code id="ndJoin">'+esc(p.join)+'</code></div>'+U.btn('data-nd="copy" data-v="ndJoin"','Copy','copy')
   +'<div class="method"><b>One-time code</b><br><code class="paircode" id="ndCode">'+esc(p.code)+'</code><br>Works once and expires at '+esc(exp)+'. It is not shown again.</div>'
   +(p.pinned?'<p class="small">The join command pins this server\u2019s own certificate authority, so the node verifies it is talking to this server.</p>':'')
   +(p.restricted?'<p class="small warnline">This panel only accepts listed networks. Allow the node\u2019s address first (on this server: sudo ivm \u203a Web Panel \u203a IP restrictions), or the node cannot connect.</p>':'')
   +'<p class="small" id="ndWait" aria-live="polite">Waiting for the node to pair\u2026</p>');
  watch();
}
async function watch(){
  const p=pairing;if(!p||!by('ndWait'))return;
  if(Date.now()>p.expires){by('ndWait').textContent='The code expired. Prepare a new pairing.';pairing=null;return}
  const r=await api('GET','api/v1/agents');const n=(r.body.agents||[]).find(a=>!p.known.has(a.id)&&a.name===p.name);
  if(n&&by('ndWait')){by('ndWait').innerHTML=U.chip(n.state==='online'?'Node connected · heartbeat received':'Node paired · waiting for the first heartbeat',n.state==='online'?'mint':'muted');
    if(n.state==='online'){pairing=null;refresh();return}}
  setTimeout(watch,3000);
}
async function refresh(){clearTimeout(timer);if(!root())return;const s=sub();if(s===undefined)return;
  try{s===null?await list():await detail(s)}catch{}
  if(root()&&!document.hidden)timer=setTimeout(refresh,10000)}
document.addEventListener('click',async e=>{
  const m=e.target.closest('[data-ndm]');if(m){metric=m.dataset.ndm;return refresh()}
  const rr=e.target.closest('[data-ndr]');if(rr){range=rr.dataset.ndr;return refresh()}
  const b=e.target.closest('[data-nd]');if(!b)return;const a=b.dataset.nd;
  if(a==='join')return joinForm();
  if(a==='retry')return refresh();
  if(a==='checks'){location.hash='#network';return}
  if(a==='copy'){const t=by(b.dataset.v)?.textContent||'';return navigator.clipboard?.writeText(t).then(()=>IVMApp.toast('Copied')).catch(()=>IVMApp.toast('Select the text to copy'))||IVMApp.toast('Select the text to copy')}
  if(a==='remove'){if(!confirm('Remove this node? Its token stops working at once, and its network checks and history are deleted. The node itself is not changed; run "sudo ivm node leave" there.'))return;
    const r=await api('DELETE','api/v1/agents/'+b.dataset.id);if(r.status<300){IVMApp.toast('Node removed');location.hash='#agents'}else IVMApp.toast('The node could not be removed')}
});
window.addEventListener('hashchange',()=>{if(sub()!==undefined){const el=root();if(el)el._h='';refresh();window.scrollTo(0,0)}});
document.addEventListener('ivm-render',e=>{if(e.detail!=='agents'){clearTimeout(timer);return}refresh()});
document.addEventListener('visibilitychange',()=>{if(!document.hidden&&root())refresh()});
// Settings → Location data: GeoIP table version, verified automatic updates
// and DNS resolution of node host names (both switchable).
async function renderGeo(msg){
  const el=by('geoip');if(!el)return;
  const r=await api('GET','api/v1/geoip');if(r.status!==200)return;const g=r.body;
  const last=g.last_check_ms?ago(g.last_check_ms)+' · '+esc(g.last_error?'failed: '+g.last_error:g.last_result||''):'not checked yet';
  el.innerHTML=`<dl class="ivm-kv"><dt>Table</dt><dd>${esc(g.package)} ${esc(g.version)} · ${g.source==='embedded'?'built in':'updated'}</dd>
    <dt>Last check</dt><dd id="geoLast">${g.running?'checking…':last}</dd></dl>
    ${U.toggle('data-nact="geo-auto"','Update automatically','Daily; installs only releases signed by the npm registry (SHA-512 verified)',g.auto_update)}
    ${U.toggle('data-nact="geo-dns"','Resolve node host names','A DNS lookup for the country; IVM never connects to the address',g.resolve_hostnames)}
    <div class="controls"><button type="button" class="secondary" data-nact="geo-check">Check now</button></div>
    <p class="small" role="status">${esc(msg||'')}</p>`;
}
document.addEventListener('click',async e=>{
  const b=e.target.closest('[data-nact]');if(!b||!by('geoip')?.contains(b))return;
  const a=b.dataset.nact;
  if(a==='geo-check'){const r=await api('POST','api/v1/geoip/check');renderGeo(r.status===202?'Checking the registry…':'Could not start the check');setTimeout(()=>renderGeo(),4000);return}
  const on=b.getAttribute('aria-checked')!=='true',key=a==='geo-auto'?'auto_update':'resolve_hostnames';
  const r=await api('PUT','api/v1/geoip',{[key]:on});renderGeo(r.status===200?'Saved':'Not saved (HTTP '+r.status+')')});
document.addEventListener('ivm-render',e=>{if(e.detail==='settings')renderGeo().catch(()=>{})});
window.IVMNodes={list:async()=>{const r=await api('GET','api/v1/agents');return r.status===200?r.body.agents||[]:null}};
if(root())refresh();
})();
