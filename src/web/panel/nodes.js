"use strict";
// Nodes: this Mother server, the paired server nodes (IVM agents), pairings
// that still wait for their node, and the nodes of connected VPN panels,
// which are something else and only linked here. A server node only connects
// out to the Mother: it sends heartbeats with its resources and the results
// of the checks assigned to it. Every value and event comes from those.
(()=>{
const U=window.UI,by=id=>document.getElementById(id),esc=U.esc,ic=U.ic;
let csrf='',timer=0,range='24H',seq=0,metric='cpu_pct',agents=null,waiting=[],limit=0,joinedCard=0;
const METRICS=[['cpu_pct','CPU'],['mem_pct','Memory'],['disk_pct','Disk'],['swap_pct','Swap']];
const STATE={online:['Online','mint'],offline:['Offline','bad'],waiting:['No heartbeat yet','warn']};
const span=v=>{const s=Math.max(0,Math.round(v/1000));return s<60?s+' s':s<3600?Math.round(s/60)+' min':s<172800?Math.round(s/3600)+' h':Math.round(s/86400)+' d'};
const ago=ms=>ms?span(Date.now()-ms)+' ago':'never';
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
function paint(html){const el=root();if(!el||U.inspecting()||el._h===html)return;const old=el._h;el._h=html;
  if(old&&window.IVMFx?.patch)IVMFx.patch(el,html);else el.innerHTML=html;U.hydrate(el)}
// GeoIP country first, then a country or city in the name, else an icon.
const flag=a=>{const c=a.country?a.country.toLowerCase():U.cc(a.name);return c?U.flag(c):'<span class="nicon">'+ic('server')+'</span>'};
const get=id=>(agents||[]).find(a=>a.id===+id);

// ---- pairings that wait ------------------------------------------------------
// The Mother stores only the hash of a code. The command itself lives in this
// page's memory, never in browser storage; after a reload it can only be
// replaced by a new one.
const commands=new Map(),expectedIP=new Map();
function wipe(){commands.clear();expectedIP.clear();session=null}
window.addEventListener('pagehide',wipe);document.addEventListener('ivm-session-expired',wipe);
function address(value){
  const s=value.trim();
  if(/^(?:0|[1-9]\d{0,2})(?:\.(?:0|[1-9]\d{0,2})){3}$/.test(s)&&s.split('.').every(x=>+x<=255))return s;
  if(s.includes(':')&&/^[a-f\d:.]+$/i.test(s))try{return new URL('https://['+s+']/').hostname.slice(1,-1)}catch{}
  return '';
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
    // Nodes installed before 1.0.4 leave this file to root; newer ones hand
    // it to the service themselves, and then this finds nothing to do.
    'file=/var/lib/ivm/node.json',
    'if [ -f "$file" ] && [ ! -L "$file" ] && [ "$(stat -c %u:%a "$file")" = 0:600 ] && [ "$(systemctl show ivm -p User --value)" = ivm ]; then chown -h --from=root ivm:ivm "$file"; systemctl restart ivm; fi'
  ];
  return {host:new URL(m[1]).hostname,line:' ( '+cmd.join('; ')+' )'};
}

async function create(name,ip,{replaces=null,node=null}={}){
  const r=await api('POST','api/v1/agents/pair',{name,...(replaces?{replaces}:{}),...(node?{node}:{})});
  if(r.status!==200)throw Error(r.body.message||'IVM could not prepare the pairing. Try again.');
  if(replaces)commands.delete(replaces);
  const c={id:r.body.id,name,ip,node,expires:r.body.expires_ms,pinned:r.body.pinned,restricted:r.body.restricted,copied:false,...joinCommand(r.body)};
  commands.set(c.id,c);setTimeout(()=>{commands.delete(c.id);refresh()},Math.max(0,c.expires-Date.now()));return c;
}

// ---- the connect sheet -----------------------------------------------------------
let session=null;
const STEPS=[['created','Command created'],['copied','Command copied'],['paired','Node paired'],['beat','First heartbeat received']];
function diagram(name,ip,host=location.hostname){return `<div class="nlink" data-state="idle" id="ndMap"><div class="nend"><i>${ic('server')}</i><b id="ndLabel" class="clip">${esc(name)}</b><small id="ndIP" class="clip">${esc(ip||'Server node')}</small></div>
  <div class="nwire" aria-hidden="true"><s></s><u></u><svg viewBox="0 0 24 24"><circle cx="12" cy="12" r="11"/><path pathLength="1" d="M7 12.4l3.3 3.3L17 9"/></svg></div>
  <div class="nend"><i>${ic('server')}</i><b class="clip">Mother</b><small class="clip">${esc(host)}</small></div></div>`}
function connectForm(node){
  session=null;const a=node?get(node):null;
  IVMApp.show(a?'Reconnect node':'Connect node',diagram(a?.name||'Node',a?.address)+`<form id="ndForm" autocomplete="off" novalidate>
    ${a?'<p>Creates a new command for <b class="ink">'+esc(a.name)+'</b>. Its monitors and history stay. The current connection keeps working until the new command is used.</p>':''}
    <label class="fl"${a?' hidden':''}><span class="lab">Node name</span><input name="name" maxlength="40" aria-describedby="ndErrN" placeholder="Frankfurt edge" value="${esc(a?.name||'')}"><small class="ferr" id="ndErrN" role="alert"></small></label>
    <label class="fl"><span class="lab">Expected IP address of the server</span><input name="ip" maxlength="45" autocapitalize="off" autocorrect="off" spellcheck="false" aria-describedby="ndErr" placeholder="192.0.2.10" value="${esc(a?.address||'')}"><small class="ferr" id="ndErr" role="alert"></small></label>
    <p class="small">IVM compares it with the address the node connects from. It never connects to the node.</p>
    <button class="btn primary wide" type="submit">Create command</button></form>`);
  const f=by('ndForm'),b=f.querySelector('button'),er=(k,id,t)=>{by(id).textContent=t;t?f[k].setAttribute('aria-invalid','true'):f[k].removeAttribute('aria-invalid')};
  const name=f.elements.name,ip=f.elements.ip;
  f.oninput=()=>{by('ndLabel').textContent=name.value.trim()||'Node';by('ndIP').textContent=ip.value.trim()||'Server node';er('ip','ndErr','');name.removeAttribute('aria-invalid');by('ndErrN').textContent=''};
  f.onsubmit=async e=>{e.preventDefault();if(b.disabled)return;const n=name.value.trim(),i=address(ip.value);
    if(!n){name.setAttribute('aria-invalid','true');by('ndErrN').textContent='Enter a name for this node.';name.focus();return}
    if(!i){er('ip','ndErr','Enter a valid IPv4 or IPv6 address.');ip.focus();return}
    b.disabled=true;b.textContent='Creating…';
    try{const c=await create(n,i,{node:a?.id});if(f.isConnected&&by('sheet').open)showPairing(c);refresh()}
    catch(x){er('ip','ndErr',x.message||'IVM could not be reached. Try again.')}finally{b.disabled=false;b.textContent='Create command'}};
}
function showPairing(c,reveal=false){
  const copied=c.copied&&!reveal;
  IVMApp.show(c.node?'Reconnect '+esc(c.name):'Connect '+esc(c.name),diagram(c.name,c.ip,c.host)+`<p id="ndWait" role="status"></p>
    <div class="reveal${copied?'':' open'}" id="ndSetup"><div>
      <div class="ncmd"><code id="ndCmd"${reveal?'':' class="veiled"'}>${reveal?esc(c.line):'One command: installs IVM if needed, then pairs'}</code></div>
      ${U.btn('data-nd="copy"','Copy command','copy','primary wide')}
      <p class="small">Run it once in Bash as root on ${esc(c.name)}. It contains a one-time code, so do not share it. ${c.pinned?'It also pins the certificate of this server.':''}</p>
      ${c.restricted?'<p class="small warnline">This dashboard only accepts allowed addresses. Add '+esc(c.ip)+' under Web Panel in the terminal menu first.</p>':''}</div></div>
    <ol class="steps nsteps" id="ndSteps"></ol>
    <div id="ndNotice" class="small"></div>
    <div class="flex nbtns" id="ndBtns"></div>`);
  const s=session={c,stage:c.copied?'copied':'created',agent:null,since:0};
  s.show=()=>{const open=by('ndSetup')?.classList.toggle('open');stage(s);return open};
  stage(s);watch(s);
}
// Only the Mother's answers move the stages "paired" and "connected" on.
function stage(s,a){
  const map=by('ndMap');if(session!==s||!map)return;const c=s.c,st=s.stage,k=STEPS.findIndex(x=>x[0]===({created:'created',copied:'copied',paired:'paired',online:'beat'}[st]||''));
  map.dataset.state={created:'idle',copied:'waiting',paired:'paired',online:'online',expired:'off',gone:'off'}[st]||'off';
  const open=by('ndSetup')?.classList.contains('open');
  by('ndWait').textContent={created:'Ready to copy',copied:'Waiting for the remote server',paired:'Paired. Waiting for the first heartbeat',online:'Node connected',expired:'This command has expired',gone:'This command was withdrawn or replaced',lost:'IVM cannot be reached. Trying again'}[s.lost?'lost':st];
  by('ndSteps').innerHTML=STEPS.map(([key,t],i)=>{const done=i<=k,run=!done&&i===k+1&&!['expired','gone'].includes(st)&&st!=='created';return '<li class="'+(done?'ok':run?'run':'todo')+'"><i></i>'+(key==='paired'&&c.node?'Node reconnected':t)+'</li>'}).join('');
  let b='';
  if(st==='created')b='';
  if(st==='copied')b=U.btn('data-nd="show"',open?'Hide command':'Show command','copy')+U.btn('data-act="close"','Continue in background');
  if(st==='paired')b=U.btn('data-act="close"','Continue in background');
  if(st==='expired'||st==='gone')b=U.btn('data-nd="renew" data-id="'+c.id+'"','Create new command','refresh','primary');
  if(st==='online')b=U.btn('data-nd="open" data-id="'+a.id+'"','View node')+U.btn('data-act="close"','Done','check','primary');
  by('ndBtns').innerHTML=b;
  if(['paired','online','expired','gone'].includes(st)){by('ndSetup')?.classList.remove('open');const q=by('ndCmd');if(q)q.textContent=''}
  if(st==='paired')by('ndNotice').innerHTML=Date.now()-s.since>45000?'<p>Taking longer than usual. On the node, run <code>sudo ivm node status</code> to see why.</p>':'';
  if(st==='online'){const l=a.latest||{},diff=c.ip&&a.address&&address(a.address)!==c.ip;
    by('ndSteps').remove();by('ndLabel').textContent=a.name;by('ndIP').textContent=a.address||'';
    by('ndNotice').innerHTML='<div class="nfacts">'+[['Host name',a.hostname],['Version',a.version],['CPU',pct(l.cpu_pct)],['Memory',pct(l.mem_pct)]].map(([t,v])=>'<div><small>'+t+'</small><b class="clip">'+esc(v||'—')+'</b></div>').join('')+'</div>'+(diff?'<p class="warnline">It connects from '+esc(a.address)+', not from '+esc(c.ip)+'. This is normal behind NAT; otherwise check that this is the right server.</p>':'')}
}
async function watch(s){
  while(session===s&&by('ndMap')&&by('sheet').open){
    try{const before=s.stage;s.lost=false;
      if(!s.agent){const r=(await api('GET','api/v1/agents/pair/'+s.c.id)).body;
        if(r.state==='joined'){s.agent=r.agent_id;s.joined=r.joined_ms;s.since=Date.now();s.stage='paired';commands.delete(s.c.id);if(s.c.ip)expectedIP.set(r.agent_id,s.c.ip)}
        else if(r.state==='gone'){s.stage=Date.now()>=s.c.expires?'expired':'gone';commands.delete(s.c.id)}}
      if(s.agent){await load();const a=get(s.agent);if(a?.state==='online'&&a.last_seen_ms>=s.joined){s.stage='online';joinedCard=a.id;stage(s,a);refresh();return}}
      if(session!==s)return;if(before!==s.stage||s.stage==='paired')stage(s);if(['expired','gone'].includes(s.stage)){refresh();return}
    }catch{s.lost=true;if(session===s)stage(s)}
    await new Promise(f=>setTimeout(f,s.stage==='created'?3000:2000));
  }
}
async function copy(){
  const s=session;if(!s||!s.c.line)return;
  try{await navigator.clipboard.writeText(s.c.line);if(session!==s)return;s.c.copied=true;if(s.stage==='created')s.stage='copied';
    by('ndNotice').textContent='';by('ndSetup').classList.remove('open');stage(s);IVMApp.toast('Command copied')}
  catch{const q=by('ndCmd');q.classList.remove('veiled');q.textContent=s.c.line;getSelection().selectAllChildren(q);by('ndNotice').textContent='This browser blocked copying. The command is selected: copy it by hand.'}
}

// ---- list -------------------------------------------------------------------------
async function load(){const r=await api('GET','api/v1/agents');if(r.status!==200)throw Error('load');agents=r.body.agents||[];waiting=r.body.pending||[];limit=r.body.offline_after_ms||0}
const meter=(t,v,off)=>{const n=Number.isFinite(v);return '<div class="nmet"><small>'+t+'</small><b>'+pct(v)+'</b><div class="meter"><div class="'+(off||!n?'mu':v>=90?'mb':v>=75?'mw':'mg')+'" data-meter="'+(n?v:0)+'"></div></div></div>'};
function card(a){const [t,c]=STATE[a.state]||STATE.waiting,l=a.latest||{},off=a.state!=='online',exp=expectedIP.get(a.id),diff=exp&&a.address&&address(a.address)!==exp;
  return '<article class="card ncard" data-v="'+a.id+'" data-agent="'+a.id+'" data-state="'+a.state+'"><div class="between"><div class="flex grow">'+flag(a)+'<div class="grow"><a class="nname" href="#agents/'+a.id+'"><b class="clip">'+esc(a.name)+'</b></a><small class="clip">'+esc([a.address,a.hostname].filter(Boolean).join(' · ')||'No address yet')+'</small></div></div>'
    +'<span class="ntop">'+U.chip(t,c)+U.sq('data-nd="menu" data-id="'+a.id+'" aria-haspopup="menu" aria-expanded="false"','more','Actions for '+esc(a.name))+'</span></div>'
    +'<div class="nmets'+(off?' off':'')+'">'+meter('CPU',l.cpu_pct,off)+meter('Memory',l.mem_pct,off)+meter('Disk',l.disk_pct,off)+'</div>'
    +(diff?'<small class="warnline">Connects from '+esc(a.address)+', expected '+esc(exp)+'</small>':'')
    +'<div class="nfoot2"><span>'+(a.state==='waiting'?'Paired '+ago(a.created_ms):'Heartbeat '+ago(a.last_seen_ms))+'</span>'+(a.state==='online'?'<span>Up '+up(l.uptime_s)+'</span>':'')+'<span>'+a.checks+' monitor'+(a.checks===1?'':'s')+'</span>'+(a.version?'<span>v'+esc(a.version)+'</span>':'')+'</div></article>'}
function motherCard(o,s){const h=o?.host||s?.observer?.label||location.hostname,v=x=>Array.isArray(x)?x.at(-1):x;
  return '<article class="card ncard nmother"><div class="between"><div class="flex grow"><span class="mark">'+ic('server')+'</span><div class="grow"><a class="nname" href="#server"><b class="clip">'+esc(h)+'</b></a><small class="clip">'+esc(location.hostname)+'</small></div></div>'+(o?U.chip('Online','mint'):U.chip('Unknown','muted'))+'</div>'
    +'<div class="nmets">'+meter('CPU',v(o?.cpu))+meter('Memory',v(o?.ram))+meter('Disk',v(o?.disk))+'</div></article>'}
function waitRow(p){const c=commands.get(p.id);return '<div class="row nwait" data-v="w'+p.id+'"><span class="mark npulse">'+ic('clock')+'</span><span class="grow"><b class="clip">'+esc(p.name)+(p.node?' · reconnecting':'')+'</b><small>Valid until '+esc(U.time(p.expires_ms))+(c?'':' · the command was shown only once')+'</small></span><span class="flex nwb">'
  +(c?U.btn('data-nd="resume" data-id="'+p.id+'"','Show command','copy'):U.btn('data-nd="renew" data-id="'+p.id+'"','New command','refresh'))+U.sq('data-nd="wmenu" data-id="'+p.id+'" aria-haspopup="menu" aria-expanded="false"','more','Actions for '+esc(p.name))+'</span></div>'}
const head=(t,s,right='')=>'<div class="between nsec"><div><h2>'+t+'</h2><small>'+s+'</small></div>'+right+'</div>';
async function list(){
  const j=p=>api('GET',p).then(r=>r.status===200?r.body:null).catch(()=>null);
  let ok=true;const [,P,O]=await Promise.all([load().catch(()=>{ok=false}),j('api/v1/panels'),j('api/v1/overview?range=300')]);
  if(sub()!==null)return;
  const pn=(P?.panels||[]).filter(x=>x.panel.enabled!==false),on=(agents||[]).filter(a=>a.state==='online').length;
  const nodes=!ok&&!agents?U.box('<div class="mempty">'+ic('warn')+'<b>Nodes could not be loaded</b><p>The dashboard could not reach IVM. This page retries by itself.</p>'+U.btn('data-nd="retry"','Try again','refresh')+'</div>')
    :agents.length?'<div class="ngrid" data-keyed>'+agents.map(card).join('')+'</div>'
    :U.box('<div class="mempty">'+ic('agents')+'<b>No server node is paired yet</b><p>Connect another server to run network checks from there and see its resources here. One command does everything.</p>'+U.btn('data-nd="join"','Connect node','add','primary')+'</div>');
  paint(U.stack(head('Mother server','Runs this dashboard and collects all results')+motherCard(O)
    +(waiting.length?head('Waiting to join','These commands have not been used yet')+U.box('<div data-keyed>'+waiting.map(waitRow).join('')+'</div>','nwaits'):'')
    +head('Server nodes',agents?.length?on+' of '+agents.length+' online':'IVM on other servers',agents?.length?U.btn('data-nd="join"','Connect node','add','primary'):'')+nodes
    +head('VPN panel nodes','Managed by your VPN panels, not by IVM',U.go('VPN Panels','panels'))+U.box(pn.length?'<div class="rows">'+pn.map(x=>{const n=x.snapshot?.nodes;return U.row('panels/panel/'+x.panel.id+'/nodes','panels',esc(x.panel.name),esc(x.kind_label||''),n&&n.total!=null?U.chip((n.connected??'—')+' of '+n.total+' connected',n.connected===n.total?'mint':'warn'):U.chip('No data','muted'))}).join('')+'</div>':'<p class="small nnone">No VPN panel is connected.</p>')));
  if(joinedCard&&!by('sheet').open){const el=document.querySelector('.ncard[data-agent="'+joinedCard+'"]');joinedCard=0;if(el?.animate&&!window.IVMFx?.reduced?.())el.animate([{transform:'scale(.98)',borderColor:'var(--green)'},{transform:'none',borderColor:'var(--green)',offset:.5},{borderColor:'var(--line)'}],{duration:1100,easing:'ease-out'})}
}

// ---- detail ------------------------------------------------------------------------
function bucket(d,from,to,step,key){const m=new Map();for(const p of d){const v=p[key];if(!Number.isFinite(v))continue;const t=Math.floor(p.ts_ms/step)*step,c=m.get(t)||[0,0];c[0]+=v;c[1]++;m.set(t,c)}
  return {from_ms:from,to_ms:to,step_ms:step,points:[...m].map(([t,[s,n]])=>({t,v:s/n}))}}
const cmdRow=(c,t)=>'<div class="ncmdrow"><div class="grow"><code>'+esc(c)+'</code><small>'+t+'</small></div>'+U.sq('data-nd="cp" data-c="'+esc(c)+'"','copy','Copy command')+'</div>';
// What the Mother recorded: heartbeats that arrived, and times without any.
function log(a,h){
  if(!h)return '<p class="small">The history could not be loaded. This page retries by itself.</p>';
  const L=h.offline_after_ms,ev=[],at=(t,c,i,b,s='')=>ev.push({t,c,i,b,s});
  if(a.last_seen_ms)at(a.last_seen_ms,a.state==='online'?'mint':'muted','check',a.state==='online'?'Latest heartbeat received':'Last heartbeat received');
  for(const g of h.gaps||[]){if(g.to_ms)at(g.to_ms,'mint','refresh','Connection restored','After '+span(g.to_ms-g.from_ms)+' without a heartbeat.');
    at(g.from_ms+L,'bad','warn','Heartbeat threshold exceeded','Nothing had arrived for '+L/1000+' s since '+U.time(g.from_ms,true,true)+'.')}
  if(a.created_ms>=h.from_ms)at(a.created_ms,'muted','key','Node paired');
  ev.sort((x,y)=>y.t-x.t);
  if(!ev.length)return '<p class="small">No heartbeat was recorded in this range.</p>';
  return '<ol class="tline">'+ev.slice(0,14).map(e=>'<li><i class="'+e.c+'">'+ic(e.i)+'</i><div><div class="between"><b>'+e.b+'</b><time>'+esc(U.time(e.t,true,true))+'</time></div>'+(e.s?'<small>'+esc(e.s)+'</small>':'')+'</div></li>').join('')+'</ol>'
    +((h.gaps||[]).length?'':'<p class="small">No interruption in this range.</p>');
}
async function detail(id){
  const my=++seq,j=p=>api('GET',p).then(r=>r.status===200?r.body:null).catch(()=>null);let ok=true;
  const [,h,T]=await Promise.all([load().catch(()=>{ok=false}),j('api/v1/agents/'+id+'/history?range='+range.toLowerCase()),j('api/v1/targets?range=1d'),window.IVMTools?.network()]);
  if(my!==seq||sub()!==id)return;const a=get(id);
  if(!a){paint(U.stack(U.back('agents','Nodes')+U.box('<div class="mempty">'+ic('warn')+(ok?'<b>This node no longer exists</b><p>It was removed from this server.</p>':'<b>This node could not be loaded</b><p>The dashboard could not reach IVM. This page retries by itself.</p>')+'</div>')));return}
  const [t,c]=STATE[a.state]||STATE.waiting,l=a.latest||{},off=a.state!=='online',d=h?bucket(h.points||[],h.from_ms,h.to_ms,h.step_ms,metric):null,D=U.dense(d,['v']);
  const mons=(T?.targets||[]).filter(x=>x.target.agent_id===id);
  const S=a.state==='online'?['check','mint','Connected','Last heartbeat '+ago(a.last_seen_ms)+'. A heartbeat is expected every 30 s.']
    :a.state==='offline'?['warn','bad','No heartbeat for '+span(Date.now()-a.last_seen_ms),'Offline since '+U.time(a.last_seen_ms+limit,true,true)+', '+limit/1000+' s after the last heartbeat. The cause is unknown: the server may be off, its network may be down, or the IVM service may have stopped. Values below are the last ones reported.']
    :['clock','warn','Paired, but no heartbeat yet','The node has its credentials but has not reported. If this lasts longer than a minute, run the commands below on the node.'];
  const help=a.state==='online'?'':U.box('<h2>Find out why</h2><p class="small">Run these on '+esc(a.name)+'. The node keeps its own log of failed attempts, with the reason.</p>'+cmdRow('sudo ivm node status','Shows the pairing, the last heartbeat and the last error')+cmdRow('sudo ivm node logs','Lists recent connection events on the node')+cmdRow('sudo ivm node repair','Fixes the ownership of the pairing file and restarts the service'));
  const chart=D.sets[0].some(Number.isFinite)?'<div class="histplot">'+U.plot('agent',[D.sets[0]],D.times,'%',{hi:100,lo:0,draw:false,label:a.name+' '+METRICS.find(m=>m[0]===metric)[1]+' usage'})+'</div>':'<p class="mnone">'+(h?'No samples in this range.':'History could not be loaded.')+'</p>';
  paint(U.stack('<div class="mdhead">'+U.back('agents','Nodes')+'<div class="between wrap"><div class="flex grow">'+flag(a)+'<div class="grow"><h2 class="mdname">'+esc(a.name)+'</h2><small class="mdsub">'+esc([a.address,a.hostname].filter(Boolean).join(' · ')||'No address yet')+'</small></div></div><div class="flex mdacts">'+U.btn('data-nd="rename" data-id="'+id+'"','Edit name','edit')+(off?U.btn('data-nd="repair" data-id="'+id+'"','Reconnect','refresh'):'')+U.sq('data-nd="menu" data-id="'+id+'" aria-haspopup="menu" aria-expanded="false"','more','More actions')+'</div></div></div>'
    +'<section class="card mstatecard '+S[1]+'"><span class="mark">'+ic(S[0])+'</span><div class="grow"><b>'+esc(S[2])+'</b><small>'+esc(S[3])+'</small></div>'+U.chip(t,c,'bg')+'</section>'+help
    +U.box('<div class="between wrap">'+U.tabs(METRICS,metric,v=>'data-ndm="'+v+'"')+U.tabs(U.RANGES,range,v=>'data-ndr="'+v+'"')+'</div><div class="metrics">'+[['CPU',pct(l.cpu_pct)],['Memory',pct(l.mem_pct)],['Disk',pct(l.disk_pct)],['Swap',pct(l.swap_pct)],['Load',Number.isFinite(l.load1)?l.load1.toFixed(2):'—'],['Download',mbps(l.rx_bps)],['Upload',mbps(l.tx_bps)]].map(m=>'<div><small>'+m[0]+'</small><b>'+m[1]+'</b></div>').join('')+'</div>'+(off&&l.ts_ms?'<small>Last reported '+ago(l.ts_ms)+'</small>':'')+chart)
    +'<div class="cols mdcols"><section class="card pad" id="ndLog">'+U.title('Connection log')+'<div class="nodeLog">'+log(a,h)+'</div></section><div class="stack">'
    +U.box(U.title('Monitors',a.checks?'<a class="mini" href="#network" data-nd="checks" data-id="'+id+'">Show in Network</a>':'')+(mons.length?'<div class="rows">'+mons.slice(0,6).map(x=>'<a class="row" href="#network/'+x.target.id+'"><span class="grow"><b class="clip">'+esc(x.target.name)+'</b><small class="clip">'+esc(x.target.host.split('@')[0])+'</small></span>'+ic('next')+'</a>').join('')+'</div>'+(mons.length>6?'<small>'+(mons.length-6)+' more</small>':''):'<p class="small nnone">'+(T?'No monitor runs from this node. Choose it under "Check from" when you add or edit a monitor.':'Monitors could not be loaded.')+'</p>'))
    +U.box(U.title('About')+U.stats([['Connects from',esc(a.address||'—')],['Host name',esc(a.hostname||'—')],['Version',esc(a.version||'—')],['Uptime',off?'—':up(l.uptime_s)],...(off?[]:window.IVMTools?.rows(id)||[]),['Paired',U.time(a.created_ms,true)],['Offline after',limit/1000+' s without heartbeat']]))+'</div></div>'));
}

// ---- actions --------------------------------------------------------------------------
function rename(a){IVMApp.show('Edit name','<form id="ndRename" novalidate><label class="fl"><span class="lab">Node name</span><input name="name" maxlength="40" value="'+esc(a.name)+'" aria-describedby="ndErrR"><small class="ferr" id="ndErrR" role="alert"></small></label><button class="btn primary wide" type="submit">Save</button></form>');
  const f=by('ndRename');f.onsubmit=async e=>{e.preventDefault();const v=f.elements.name.value.trim();if(!v){by('ndErrR').textContent='Enter a name for this node.';return}
    const r=await api('PATCH','api/v1/agents/'+a.id,{name:v}).catch(()=>null);if(r?.status===200){by('sheet').close();IVMApp.toast('Name saved');refresh()}else by('ndErrR').textContent=r?.body.message||'The name could not be saved. Try again.'}}
function askRemove(a){IVMApp.show('Remove node','<p class="ink"><b>'+esc(a.name)+'</b><br><span class="muted">'+esc(a.address||'')+'</span></p><p>Its access stops at once. '+(a.checks?'<b class="ink">Its '+a.checks+' monitor'+(a.checks===1?'':'s')+' and their history are deleted too.</b> To keep them, move them to another source first. ':'')+'Nothing changes on the server itself; to leave there as well, run <code>sudo ivm node leave</code>.</p><p class="ferr" id="ndErrD" role="alert"></p><div class="flex mdelbtns">'+U.btn('data-act="close"','Cancel')+U.btn('data-nd="removeyes" data-id="'+a.id+'"','Remove node','trash','danger')+'</div>')}
function toMonitors(id){window.IVMMonitors?.source(id);location.hash='#network'}
async function renew(id){const p=waiting.find(x=>x.id===id),c=commands.get(id)||session?.c;if(!p&&!c)return connectForm();
  try{showPairing(await create(p?.name||c.name,c?.id===id?c.ip:get(p?.node)?.address||'',{replaces:id,node:p?.node??c?.node}));refresh()}catch(x){IVMApp.toast(x.message||'IVM could not be reached. Try again.')}}
async function withdraw(id){const r=await api('DELETE','api/v1/agents/pair/'+id).catch(()=>null);commands.delete(id);IVMApp.toast(r?.status===200?'Request withdrawn. Its command no longer works':r?.status===404?'This request was already used or has expired':'The request could not be withdrawn');refresh()}
async function refresh(){clearTimeout(timer);if(!root())return;const s=sub();if(s===undefined)return;
  try{s===null?await list():await detail(s)}catch{}
  clearTimeout(timer);if(root()&&!document.hidden)timer=setTimeout(refresh,waiting.length?5000:10000)}
document.addEventListener('click',async e=>{
  const m=e.target.closest('[data-ndm]');if(m){metric=m.dataset.ndm;return refresh()}
  const rr=e.target.closest('[data-ndr]');if(rr){range=rr.dataset.ndr;return refresh()}
  const b=e.target.closest('[data-nd]');if(!b)return;const a=b.dataset.nd,id=+b.dataset.id,n=get(id);
  if(a==='join')return connectForm();
  if(a==='copy')return copy();
  if(a==='show'){const q=by('ndCmd');q.classList.remove('veiled');q.textContent=session.c.line;session.show();return}
  if(a==='resume'){const c=commands.get(id);return c?showPairing(c,true):refresh()}
  if(a==='renew')return renew(id);
  if(a==='retry')return refresh();
  if(a==='open'){by('sheet').close();location.hash='#agents/'+id;return}
  if(a==='checks'){e.preventDefault();return toMonitors(id)}
  if(a==='rename'&&n)return rename(n);
  if(a==='repair'&&n)return connectForm(id);
  if(a==='cp'){try{await navigator.clipboard.writeText(b.dataset.c);IVMApp.toast('Command copied')}catch{getSelection().selectAllChildren(b.parentElement.querySelector('code'))}return}
  if(a==='wmenu')return IVMPop.open(b,[...(commands.has(id)?[{v:'renew',t:'New command',sub:'The current one stops working',icon:'refresh'}]:[]),{v:'withdraw',t:'Withdraw',icon:'close',danger:true}],v=>v==='renew'?renew(id):withdraw(id));
  if(a==='menu'&&n)return IVMPop.open(b,[...(sub()?[]:[{v:'details',t:'View details',icon:'info'},{v:'rename',t:'Edit name',icon:'edit'}]),{v:'log',t:'Connection log',icon:'clock'},{v:'mons',t:'Assigned monitors',sub:n.checks?'':'None yet',icon:'trend',off:!n.checks},{v:'repair',t:'Reconnect',sub:'New command, same node',icon:'refresh'},null,{v:'remove',t:'Remove node',icon:'trash',danger:true}],v=>{
    if(v==='details')location.hash='#agents/'+id;if(v==='rename')rename(n);if(v==='mons')toMonitors(id);if(v==='repair')connectForm(id);if(v==='remove')askRemove(n);
    if(v==='log'){const go=()=>by('ndLog')?.scrollIntoView({behavior:window.IVMFx?.reduced?.()?'auto':'smooth',block:'start'});if(sub()===id)go();else{location.hash='#agents/'+id;let k=0;const w=setInterval(()=>{if(by('ndLog')||++k>40){clearInterval(w);setTimeout(go,120)}},100)}}},{label:'Actions for '+n.name});
  if(a==='removeyes'){b.disabled=true;const r=await api('DELETE','api/v1/agents/'+id).catch(()=>null);
    if(r&&r.status<300){by('sheet').close();IVMApp.toast('Node removed');if(sub())location.hash='#agents';else refresh()}else{b.disabled=false;by('ndErrD').textContent='The node could not be removed. Try again.'}}
});
let was=sub();
window.addEventListener('hashchange',()=>{const s=sub();if(s===undefined){was=s;return}const el=root();if(!el)return;if(s!==was){el._h='';el.innerHTML='';window.scrollTo(0,0);if(was!==undefined)window.IVMFx?.enter(by('view'),s?1:-1);was=s}refresh()});
document.addEventListener('ivm-render',e=>{if(e.detail!=='agents'){clearTimeout(timer);return}was=sub();refresh()});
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
