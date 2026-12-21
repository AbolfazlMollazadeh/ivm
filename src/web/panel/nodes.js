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
  const expected=expectedIP.get(a.id);
  const mismatch=expected&&a.address&&address(a.address)!==expected;
  return '<a class="row" href="#agents/'+a.id+'" data-agent="'+a.id+'">'+U.flag(a.country?a.country.toLowerCase():'')+'<span class="grow"><b class="clip">'+esc(a.name)+'</b><small class="clip">'+esc(heartbeat(a))+(a.state==='online'&&Number.isFinite(l.cpu_pct)?' · CPU '+pct(l.cpu_pct)+' · Memory '+pct(l.mem_pct):'')+'</small>'+(mismatch?'<small class="warnline">Expected '+esc(expected)+' · Reported '+esc(a.address)+'</small>':'')+'</span>'+U.chip(t,c)+U.ic('next')+'</a>'}
// Keep one-time commands in this page's memory only, never in browser storage.
const pending=new Map(),expectedIP=new Map();
let nextPair=0;
function forget(item){
  item.line='';
  clearTimeout(item.timeout);
  pending.delete(item.key);
  if(pairing?.item===item)by('ndSetup')?.remove();
}
function pendingRows(agents){
  let rows='';
  for(const item of pending.values()){
    const joined=agents?.find(a=>!item.known.has(a.id)&&a.name===item.name);
    if(joined)expectedIP.set(joined.id,item.ip);
    if(joined||Date.now()>=item.expires){forget(item);continue}
    rows+='<div class="pendingNode"><div><b>'+esc(item.name)+'</b><small>'+esc(item.ip)+' · Until '+esc(U.time(item.expires,false,false))+'</small></div>'
      +U.btn('data-nd="resume" data-id="'+item.key+'"','View command','copy')+'</div>';
  }
  return rows?U.box(U.title('Waiting to join')+rows):'';
}
function resetPending(){
  expectedIP.clear();
  for(const item of pending.values())forget(item);
  pairing=null;
  by('ndSetup')?.remove();
}
window.addEventListener('pagehide',resetPending);
document.addEventListener('ivm-session-expired',resetPending);
async function list(){
  const [A,P]=await Promise.all([api('GET','api/v1/agents'),api('GET','api/v1/panels')]);
  if(sub()!==null)return;
  const ag=A.status===200?A.body.agents||[]:null,on=ag?ag.filter(a=>a.state==='online').length:0;
  const pn=P.status===200?(P.body.panels||[]).filter(x=>x.panel.enabled!==false):[];
  const waiting=pendingRows(ag);
  const nodes=ag==null?'<p class="empty small">Server nodes could not be loaded. '+U.btn('data-nd="retry"','Retry','refresh')+'</p>'
    :ag.length?U.rows(ag.map(nodeRow).join('')):'<p class="empty small">No server node is paired yet. Connect one to run network checks from another server and see its resources here.</p>';
  const panels=pn.length?U.rows(pn.map(x=>{const n=x.snapshot?.nodes;return U.row('panels/panel/'+x.panel.id+'/nodes','panels',esc(x.panel.name),esc(x.kind_label||''),n&&n.total!=null?U.chip((n.connected??'—')+' / '+n.total,n.connected===n.total?'mint':'warn'):U.chip('No data','muted'))}).join('')):'<p class="empty small">No VPN panel is connected.</p>';
  paint(U.stack('<div class="between">'+U.chip(ag?on+' online':'Unknown',ag&&on?'mint':'muted')+U.btn('data-nd="join"','Connect node','add','primary')+'</div>'
    +waiting
    +U.box(U.title('Server nodes')+'<p class="small">Run network checks from a paired server. Nodes only connect out to this server.</p>'+nodes)
    +U.box(U.title('Panel nodes',U.go('VPN Panels','panels'))+panels)));
}
function bucket(d,from,to,step,key){const m=new Map();for(const p of d){const v=p[key];if(!Number.isFinite(v))continue;const t=Math.floor(p.ts_ms/step)*step,c=m.get(t)||[0,0];c[0]+=v;c[1]++;m.set(t,c)}
  return {from_ms:from,to_ms:to,step_ms:step,points:[...m].map(([t,[s,n]])=>({t,v:s/n}))}}
function connectionLog(a,h){
  const offline=a.state==='offline',limit=h?.offline_after_ms;
  const rows=[];
  if(a.last_seen_ms)rows.push(['Last heartbeat',U.time(a.last_seen_ms,true,true)]);
  if(limit)rows.push(['Offline threshold',limit/1000+' s']);
  if(a.created_ms)rows.push(['Paired',U.time(a.created_ms,true,true)]);
  const points=h?.points||[],gaps=[];
  for(let i=points.length-1;i>0&&gaps.length<5;i--){
    const start=points[i-1].ts_ms,end=points[i].ts_ms;
    if(end-start>limit)gaps.push('<li><time>'+U.time(start,true,true)+' – '+U.time(end,true,true)+'</time>Gap between samples · '+Math.round((end-start)/1000)+' s</li>');
  }
  const status=offline?'No heartbeat for '+ago(a.last_seen_ms).replace(/ ago$/,'')+'. The cause is unknown. Check the IVM service and its logs on the node.':
    a.state==='waiting'?'Paired. The Mother server has not received a heartbeat yet.':'Last heartbeat received '+ago(a.last_seen_ms)+'.';
  return U.box(U.title('Connection log')+'<div class="nodeLog"><p class="'+(offline?'bad':'muted')+'">'+esc(status)+'</p>'
    +(offline||a.state==='waiting'?'<code>sudo journalctl -u ivm -n 50 --no-pager</code>':'')
    +U.stats(rows)+'<small>Sample history · '+esc(range)+'</small>'
    +(gaps.length?'<ol>'+gaps.join('')+'</ol>':'<p class="small">'+(!limit?'History unavailable.':points.length<2?'Not enough samples to compare.':'No gaps over the offline threshold between recorded samples.')+'</p>')+'</div>');
}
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
    +connectionLog(a,h)
    +U.histBox(U.tabs(METRICS,metric,v=>'data-ndm="'+v+'"'),range,v=>'data-ndr="'+v+'"','<div class="legend">'+U.stat(pct(l[metric]).replace('%',''),'%')+'</div>',chart,d?.from_ms,d?.to_ms)
    +'<div class="two">'+U.box(U.title('Node')+U.stats([['State',t],['Source','IVM agent'],['Last heartbeat',a.last_seen_ms?U.time(a.last_seen_ms,true)+' · '+ago(a.last_seen_ms):'Never'],['Host name',esc(a.hostname||'—')],['Connects from',esc(a.address||'—')],['Version',esc(a.version||'—')],['Network checks',String(a.checks)]]))
    +U.box(U.title('Resources',a.state==='online'?'':'<small class="dim">Last reported</small>')+U.stats([['CPU',pct(l.cpu_pct)],['Memory',pct(l.mem_pct)],['Disk /',pct(l.disk_pct)],['Swap',pct(l.swap_pct)],['Load (1 min)',Number.isFinite(l.load1)?l.load1.toFixed(2):'—'],['Download',mbps(l.rx_bps)],['Upload',mbps(l.tx_bps)],['Uptime',up(l.uptime_s)]]))+'</div>'
    +'<div class="flex wrap">'+U.btn('data-nd="checks"','Network checks','trend','primary')+U.btn('data-nd="remove" data-id="'+a.id+'"','Remove node','trash')+'</div>'));
}
function address(value){
  const s=value.trim();
  if(/^(?:0|[1-9]\d{0,2})(?:\.(?:0|[1-9]\d{0,2})){3}$/.test(s)&&s.split('.').every(x=>+x<=255))return s;
  if(s.includes(':')&&/^[a-f\d:.]+$/i.test(s))try{return new URL('https://['+s+']/').hostname.slice(1,-1)}catch{}
  return '';
}
function diagram(name,ip,host=location.hostname){
  return `<div class="nodeLink">
    <div><i>${U.ic('server')}</i><b id="ndLabel">${esc(name)}</b><small id="ndIP">${esc(ip)}</small></div>
    <div class="wire" aria-hidden="true"></div>
    <div><i>${U.ic('server')}</i><b>Mother</b><small>${esc(host)}</small></div>
  </div>`;
}
function joinForm(){
  pairing=null;
  IVMApp.show('Connect server node',diagram('Node','—')+`
    <form id="ndForm" class="ivm-form" autocomplete="off">
      <div class="nodeFields">
        <label>Node name<input name="name" required maxlength="40" placeholder="Iran 02"></label>
        <label>Server IP<input name="ip" required maxlength="45" autocapitalize="off" spellcheck="false" placeholder="203.0.113.8"></label>
      </div>
      <small>We’ll compare this IP with the node’s outgoing address on connection.</small>
      <button class="btn primary" type="submit">Create join command</button>
      <p class="small" id="ndErr" role="alert"></p>
    </form>`);
  const f=by('ndForm'),b=f.querySelector('button'),error=by('ndErr');
  f.oninput=()=>{
    by('ndLabel').textContent=f.name.value.trim()||'Node';
    by('ndIP').textContent=f.ip.value.trim()||'—';
    error.textContent='';
  };
  f.onsubmit=async e=>{
    e.preventDefault();
    if(b.disabled)return;
    const name=f.name.value.trim(),ip=address(f.ip.value);
    if(!name||!ip){error.textContent='Enter a name and a valid IPv4 or IPv6 address.';return}
    if([...pending.values()].some(item=>item.name===name)){
      error.textContent='This name already has a command. Open Waiting to join to view it.';return;
    }
    b.disabled=f.name.disabled=f.ip.disabled=true;
    try{
      const current=await api('GET','api/v1/agents');
      if(!Array.isArray(current.body.agents))throw Error();
      const known=new Set(current.body.agents.map(a=>a.id));
      if(!f.closest('dialog[open]'))return;
      const r=await api('POST','api/v1/agents/pair',{name});
      if(!f.closest('dialog[open]'))return;
      if(r.status!==200){error.textContent=r.body.message||'Could not prepare pairing.';return}
      const item={key:++nextPair,name,ip,known,expires:r.body.expires_ms,pinned:r.body.pinned,
        restricted:r.body.restricted,...joinCommand(r.body)};
      pending.set(item.key,item);
      item.timeout=setTimeout(()=>{forget(item);refresh()},Math.max(0,item.expires-Date.now()));
      showPairing(item);
      refresh();
    }catch{error.textContent='Could not prepare a join command. Please retry.'}
    finally{b.disabled=f.name.disabled=f.ip.disabled=false}
  };
}
// Build from validated fields only. Never interpolate the operator's name or IP.
// Bash reads the code on stdin, not as an argument to ivm. The leading space
// also excludes this line from history on shells configured with ignorespace.
function joinCommand(p){
  const m=/^sudo ivm node join --server '(https:\/\/[a-zA-Z0-9.:[\]-]+\/[a-zA-Z0-9_./~-]*)'(?: --ca-sha256 ([a-f0-9]{64}))?$/.exec(p.join);
  if(!m||!!m[2]!==p.pinned||!/^[A-Z2-9]{5}-[A-Z2-9]{5}$/.test(p.code))throw Error();
  const url='https://raw.githubusercontent.com/AbolfazlMollazadeh/ivm/main/install.sh';
  const cmd=[
    'set -eo pipefail',
    'if (( EUID != 0 )); then echo "Run in Bash as root" >&2; exit 1; fi',
    'if ! command -v ivm >/dev/null; then installer=$(curl -fsSL '+url+'); bash -s -- --node --yes <<< "$installer"; fi',
    "ivm node join --server '"+m[1]+"'"+(m[2]?' --ca-sha256 '+m[2]:'')+" --code-stdin <<< '"+p.code+"'",
    'file=/var/lib/ivm/node.json',
    'if [ -f "$file" ] && [ ! -L "$file" ] && [ "$(stat -c %u:%a "$file")" = 0:600 ] && [ "$(systemctl show ivm -p User --value)" = ivm ]; then chown -h --from=root ivm:ivm "$file"; systemctl restart ivm; fi'
  ];
  return {host:new URL(m[1]).hostname,line:' ( '+cmd.join('; ')+' )'};
}
function showPairing(p,reveal=false){
  const {name,ip,host,known}=p;
  IVMApp.show('Join '+esc(name),diagram(name,ip,host)+`
    <div id="ndWait" role="status">Waiting for the command</div>
    <p id="ndConnecting" class="small" hidden>Command copied. Run it on the node. You can reopen it from Waiting to join in this tab.</p>
    <div id="ndSetup">
      <p>Paste once in Bash as root on the node. IVM installs if missing.</p>
      <div class="nodeCommand"><code>Install &amp; join · ${esc(host)}</code>
      ${U.btn('data-nd="copy"','Copy','copy')}</div>
      <small>Contains a private one-time code. Keep it out of shell history. Expires at ${esc(U.time(p.expires,false,false))}.</small>
      ${p.pinned?'<small>Mother CA fingerprint pinned.</small>':''}
      ${p.restricted?'<small class="warnline">Allow this node’s address in Web Panel IP restrictions before joining.</small>':''}
    </div><p id="ndNotice" class="small"></p>`);
  const sheet=by('sheet'),map=sheet.querySelector('.nodeLink'),wait=by('ndWait'),setup=by('ndSetup');
  if(reveal)setup.querySelector('code').textContent=p.line;
  const connecting=by('ndConnecting');
  sheet.scrollTop=0;
  const session=pairing={item:p,copied(){
    map.dataset.state='pending';
    wait.textContent='Connecting…';
    setup.hidden=true;
    setup.querySelector('code').textContent='';
    connecting.hidden=false;
    by('ndNotice').textContent='';
  }};
  let poll,id;
  function clear(){
    clearTimeout(poll);
    setup.remove();connecting.remove();
    if(pairing===session)pairing=null;
  }
  sheet.addEventListener('close',clear,{once:true});
  async function watch(){
    if(session!==pairing||!wait.isConnected||!sheet.open)return clear();
    try{
      const r=await api('GET','api/v1/agents');
      if(session!==pairing||!wait.isConnected||!sheet.open)return clear();
      const n=r.body.agents?.find(a=>id!=null?a.id===id:!known.has(a.id)&&a.name===name);
      if(n){
        id=n.id;expectedIP.set(id,ip);forget(p);setup.remove();connecting.remove();
        map.dataset.state='pending';
        wait.textContent='Paired · waiting for the first heartbeat';
        if(n.state==='online'&&n.last_seen_ms){
          map.dataset.state='online';
          wait.textContent='Node connected · heartbeat received';
          if(n.address&&address(n.address)!==ip)by('ndNotice').textContent='Reported IP '+n.address+' differs from '+ip+'. Check the node or its NAT address.';
          clear();refresh();return;
        }
      }
      if(id==null&&Date.now()>=p.expires){
        wait.textContent='Command expired. Create a new pairing.';map.dataset.state='expired';return clear();
      }
    }catch{wait.textContent='Rechecking connection…'}
    poll=setTimeout(watch,3000);
  }
  watch();
}
async function refresh(){clearTimeout(timer);if(!root())return;const s=sub();if(s===undefined)return;
  try{s===null?await list():await detail(s)}catch{}
  if(root()&&!document.hidden)timer=setTimeout(refresh,10000)}
document.addEventListener('click',async e=>{
  const m=e.target.closest('[data-ndm]');if(m){metric=m.dataset.ndm;return refresh()}
  const rr=e.target.closest('[data-ndr]');if(rr){range=rr.dataset.ndr;return refresh()}
  const b=e.target.closest('[data-nd]');if(!b)return;const a=b.dataset.nd;
  if(a==='join')return joinForm();
  if(a==='resume'){
    const item=pending.get(+b.dataset.id);
    if(item?.line&&Date.now()<item.expires)return showPairing(item,true);
    return refresh();
  }
  if(a==='retry')return refresh();
  if(a==='checks'){location.hash='#network';return}
  if(a==='copy'){
    const session=pairing;
    if(!session?.item.line||Date.now()>=session.item.expires)return;
    try{await navigator.clipboard.writeText(session.item.line);if(pairing===session&&session.item.line)session.copied()}
    catch{
      if(pairing!==session||!session.item.line||!b.isConnected)return;
      const code=b.previousElementSibling;
      code.textContent=session.item.line;
      window.getSelection().selectAllChildren(code);
      by('ndNotice').textContent='Clipboard unavailable. Copy the selected command manually.';
    }
    return;
  }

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
