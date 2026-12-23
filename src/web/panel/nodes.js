"use strict";
// Nodes: this Mother server and the servers paired with it. A node only
// connects out to the Mother: it reports its resources and the results of
// the checks assigned to it. Every value here comes from those reports.
(()=>{
const U=window.UI,A=window.IVMApp,by=id=>document.getElementById(id),esc=U.esc,ic=U.ic,pct=v=>Number.isFinite(v)?(v<10?+v.toFixed(1):Math.round(v))+'%':'—';
const STATE={online:['Online','mint'],offline:['Offline','bad'],waiting:['Waiting','warn']};
const METRICS=[['cpu_pct','CPU'],['mem_pct','Memory'],['disk_pct','Disk']];
let agents=null,waiting=[],limit=0,range='24H',metric='',hist=null,mons=null;
const get=id=>(agents||[]).find(a=>a.id===+id);
async function reload(){const r=await U.get('api/v1/agents');agents=r.agents||[];waiting=r.pending||[];limit=r.offline_after_ms||0}
// What needs attention on a node right now, in a few words.
function problem(a){
  if(a.state==='offline')return 'No report for '+U.span(Date.now()-a.last_seen_ms);
  if(a.state==='waiting')return 'Paired, waiting for its first report';
  const l=a.latest||{},hot=METRICS.filter(([k])=>l[k]>=90).map(([k,t])=>t+' '+pct(l[k]));
  return [a.problems&&a.problems+' monitor'+(a.problems>1?'s':'')+' failing',...hot].filter(Boolean).join(' · ')}

// ---- list ------------------------------------------------------------------------
function listHtml(st){
  if(!agents)return st.failed?A.lost('The nodes'):'';
  const o=A.live(),R=[];
  R.push({id:'mother',href:'#server',name:'Mother server',sub:'This server, with the dashboard',cells:[o?U.chip('Online','mint'):U.chip('Unknown','muted'),'—',o?U.ago(o.at):'—',U.problem(o?.server_status==='warning'?'Needs attention':'')],menu:''});
  for(const p of waiting)R.push({id:'w'+p.id,name:esc(p.name),sub:p.node?'Reconnecting':'Not joined yet',attrs:'data-wait="'+p.id+'"',cells:[U.chip('Waiting','warn'),'—','—',U.problem('Command valid until '+U.time(p.expires_ms))],menu:U.menu('data-nd="wmenu" data-id="'+p.id+'"',p.name)});
  const order=['offline','waiting','online'];
  for(const a of [...agents].sort((x,y)=>order.indexOf(x.state)-order.indexOf(y.state)||x.name.localeCompare(y.name))){const [t,c]=STATE[a.state]||STATE.waiting;
    R.push({id:a.id,href:'#agents/'+a.id,name:esc(U.plain(a.name)),sub:esc(a.address||a.hostname||''),lead:U.flag(a.country?.toLowerCase()||U.cc(a.name)),attrs:'data-agent="'+a.id+'" data-state="'+a.state+'"',cells:[U.chip(t,c),a.state==='online'?U.ms(a.latency_ms):'—',a.last_seen_ms?U.ago(a.last_seen_ms):'—',U.problem(problem(a))],menu:U.menu('data-nd="menu" data-id="'+a.id+'"',a.name)})}
  return '<div class="between"><p class="small">'+(agents.length?agents.filter(a=>a.state==='online').length+' of '+agents.length+' nodes online':'')+'</p>'+U.btn('data-nd="join"','Connect node','add','primary')+'</div>'
    +U.table('nodes','Nodes',[['Server','name'],['Status','status','states'],['Response time','num'],['Last seen','seen'],['Problem','problem']],R)
    +(agents.length||waiting.length?'':U.box(U.empty('agents','No other server is connected','This is optional. A second server shows whether a problem exists everywhere or only from one place.')));
}

// ---- detail ------------------------------------------------------------------------
function bucket(d,key){const m=new Map(),s=d.step_ms;for(const p of d.points||[]){const v=p[key];if(!Number.isFinite(v))continue;const t=Math.floor(p.ts_ms/s)*s,c=m.get(t)||[0,0];c[0]+=v;c[1]++;m.set(t,c)}
  return {from_ms:d.from_ms,to_ms:d.to_ms,step_ms:s,points:[...m].map(([t,[a,n]])=>({t,v:a/n}))}}
function log(a,h){const ev=[];
  for(const g of h.gaps||[]){if(g.to_ms)ev.push([g.to_ms,'mint','Connected again','After '+U.span(g.to_ms-g.from_ms)+' without a report']);ev.push([g.from_ms+h.offline_after_ms,'bad','Went offline','No report since '+U.time(g.from_ms,true)])}
  if(a.created_ms>=h.from_ms)ev.push([a.created_ms,'muted','Paired','']);
  ev.sort((x,y)=>y[0]-x[0]);
  return ev.length?'<ol class="tline">'+ev.slice(0,12).map(([t,c,b,s])=>'<li><i class="point '+c+'"></i><div class="grow"><b>'+b+'</b>'+(s?'<small>'+esc(s)+'</small>':'')+'</div><time>'+U.time(t,true)+'</time></li>').join('')+'</ol>':'<p class="small">No interruption in this range.</p>'}
function detail(id,st){
  const back=U.back('agents','Nodes'),a=get(id);if(!agents)return st.failed?back+A.lost('This node'):'';
  if(!a)return back+U.box(U.empty('warn','This node no longer exists','It was removed from this server.'));
  const [t,c]=STATE[a.state]||STATE.waiting,l=a.latest||{},off=a.state!=='online',h=hist?.id===a.id?hist.h:undefined,D=h?U.dense(bucket(h,metric||'cpu_pct'),['v']):null,M=(mons||[]).filter(x=>x.target.agent_id===a.id),N=window.IVMNetwork;
  const text=a.state==='online'?(problem(a)?problem(a)+'. Open the item below to see what to do.':'This node reports normally and has no problem.'):a.state==='offline'?'The last report arrived '+U.ago(a.last_seen_ms)+'. The server may be off, its network may be down, or the IVM service on it may have stopped. Check first that the server is on, then press Diagnose. The values below are the last ones it reported.':'The node has its credentials but has not reported. If this lasts longer than a minute, press Diagnose.';
  return back+'<div class="between wrap head"><div class="grow"><h2>'+U.flag(a.country?.toLowerCase()||U.cc(a.name))+esc(U.plain(a.name))+'</h2><small>'+esc([a.address,a.hostname].filter(Boolean).join(' · '))+'</small></div><div class="flex">'+IVMDiag.button('node',a.id,a.name,a.name)+U.menu('data-nd="menu" data-id="'+a.id+'"',a.name)+'</div></div>'
    +'<section class="card pad stack" id="nodeState" data-state="'+a.state+'"><div class="between"><b>'+(a.state==='online'?'Last report '+U.ago(a.last_seen_ms):a.state==='offline'?'Offline for '+U.span(Date.now()-a.last_seen_ms):'Waiting for the first report')+'</b>'+U.chip(t,c)+'</div><p>'+esc(text)+'</p></section>'
    +U.box('<div class="metrics pick4" role="group" aria-label="Resource">'+METRICS.map(([k,t])=>'<button type="button" data-ndm="'+k+'" aria-pressed="'+(k===metric)+'"><small>'+t+'</small><b class="'+(l[k]>=90?'bad':'')+'">'+pct(l[k])+'</b></button>').join('')+'<div><small>Network</small><b>'+(Number.isFinite(l.rx_bps)?'↓ '+U.mbps(l.rx_bps):'—')+'</b></div></div>'
      +(!metric?'<p class="small">Select a value to see its history.</p>':'<div class="between wrap charthead"><h3>'+METRICS.find(m=>m[0]===metric)[1]+'</h3>'+U.tabs(U.RANGES,range,v=>'data-ndr="'+v+'"')+'</div><div class="histplot">'+(h===undefined?'<div class="skel plotskel"></div>':!h?'<p class="mnone">History could not be loaded.</p>':D.sets[0].some(Number.isFinite)?U.plot('agent',[D.sets[0]],D.times,'%',{hi:100,lo:0,draw:false,label:a.name+' '+metric}):'<p class="mnone">No samples in this range.</p>')+'</div>'))
    +'<div class="cols">'+U.box('<h2>Checked from here</h2>'+(M.length?'<div class="rows">'+M.slice(0,8).map(x=>{const s=N.state(x);return U.row('network/'+x.target.id,'',esc(x.target.name),esc(s.p||N.PROTO[x.target.protocol]),U.chip(s.t,s.c))}).join('')+'</div>'+(M.length>8?'<button type="button" class="mini" data-nd="mons" data-id="'+a.id+'">All '+M.length+' monitors</button>':''):'<p class="small">None yet.</p>'+U.btn('data-net="add" data-from="'+a.id+'"','Add monitor','add')))+U.box('<h2>Connection to IVM</h2>'+(h?log(a,h):''))+'</div>'
    +'<details class="card pad more" data-k="about"><summary>Details</summary>'+U.stats([['Response time to the Mother server'+U.hint('latency'),off?'—':U.ms(a.latency_ms)],['Host name',esc(a.hostname||'—')],['IVM version',esc(a.version||'—')],['Uptime',off?'—':U.uptime(l.uptime_s)],['Load'+U.hint('load'),Number.isFinite(l.load1)?l.load1.toFixed(2):'—'],['Swap'+U.hint('swap'),pct(l.swap_pct)],['Upload',U.mbps(l.tx_bps)],['Paired',U.time(a.created_ms,true)],['Counts as offline after',limit/1000+' s without a report']])+'</details>';
}
A.page('agents',{every:10000,ready:()=>!!agents,enter(p){if(+p[0]!==hist?.id)hist=null},html:(p,s)=>p[0]?detail(p[0],s):listHtml(s),async load([id]){
  const j=p=>U.get(p).catch(()=>null);
  if(!id){await Promise.all([reload(),A.live()?0:A.snapshot().catch(()=>{})]);return}
  const [,h,t]=await Promise.all([reload(),j('api/v1/agents/'+id+'/history?range='+range.toLowerCase()),j('api/v1/targets?range=1d')]);hist={id:+id,h};mons=t?.targets||mons}});

// ---- pairing --------------------------------------------------------------------------
// The Mother stores only the hash of a code. The command itself lives in this
// page's memory, never in browser storage; after a reload it can only be
// replaced by a new one.
const commands=new Map();let session=null;
function wipe(){commands.clear();session=null}
addEventListener('pagehide',wipe);document.addEventListener('ivm-session-expired',wipe);
function address(value){
  const s=value.trim();
  if(/^(?:0|[1-9]\d{0,2})(?:\.(?:0|[1-9]\d{0,2})){3}$/.test(s)&&s.split('.').every(x=>+x<=255))return s;
  if(s.includes(':')&&/^[a-f\d:.]+$/i.test(s))try{return new URL('https://['+s+']/').hostname.slice(1,-1)}catch{}
  return '';
}
// Built from validated fields only, never from the operator's name or IP.
// Bash reads the code on stdin, not as an argument to ivm. The leading space
// also excludes this line from history on shells configured with ignorespace.
function joinCommand(p){
  const m=/^sudo ivm node join --server '(https:\/\/[a-zA-Z0-9.:[\]-]+\/[a-zA-Z0-9_./~-]*)'(?: --ca-sha256 ([a-f0-9]{64}))?$/.exec(p.join);
  if(!m||!!m[2]!==p.pinned||!/^[A-Z2-9]{5}-[A-Z2-9]{5}$/.test(p.code))throw Error('IVM returned an unexpected command. Nothing was shown.');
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
  return ' ( '+cmd.join('; ')+' )';
}
async function create(name,ip,{replaces=null,node=null}={}){
  const r=await U.api('POST','api/v1/agents/pair',{name,...(replaces?{replaces}:{}),...(node?{node}:{})});
  if(!r.ok)throw Error(r.body.message||'IVM could not prepare the pairing. Try again.');
  if(replaces)commands.delete(replaces);
  const c={id:r.body.id,name,ip,node,expires:r.body.expires_ms,pinned:r.body.pinned,restricted:r.body.restricted,line:joinCommand(r.body)};
  commands.set(c.id,c);setTimeout(()=>{commands.delete(c.id);A.run()},Math.max(0,c.expires-Date.now()));return c;
}
function connectForm(node){
  session=null;const a=node?get(node):null;
  A.show(a?'Reconnect node':'Connect node','<form id="ndForm" autocomplete="off" novalidate>'+(a?'<p>Creates a new command for <b>'+esc(a.name)+'</b>. Its monitors and history stay. The current connection keeps working until the new command is used.</p>':'<p>You need a second Linux server and its root password or key. IVM creates one command, you run it there, and this page shows when it worked.</p>')
    +'<label class="fl"'+(a?' hidden':'')+'><span class="lab">Name for this server</span><input name="name" maxlength="40" aria-describedby="ndErrN" placeholder="Frankfurt edge" value="'+esc(a?.name||'')+'"><small class="ferr" id="ndErrN" role="alert"></small></label>'
    +'<label class="fl"><span class="lab">IP address of the server <em>optional</em></span><input name="ip" maxlength="45" autocapitalize="off" autocorrect="off" spellcheck="false" aria-describedby="ndErr" placeholder="192.0.2.10" value="'+esc(a?.address||'')+'"><small class="ferr" id="ndErr" role="alert"></small></label>'
    +'<p class="small">If you enter the address, IVM tells you when a different server connects. It never connects to the node itself.</p><button class="btn primary wide" type="submit">Create command</button></form>');
  const f=by('ndForm'),b=f.querySelector('button'),er=(k,id,t)=>{by(id).textContent=t;t?f.elements[k].setAttribute('aria-invalid','true'):f.elements[k].removeAttribute('aria-invalid')};
  f.oninput=()=>{er('ip','ndErr','');er('name','ndErrN','')};
  f.onsubmit=async e=>{e.preventDefault();if(b.disabled)return;const n=f.elements.name.value.trim(),raw=f.elements.ip.value.trim(),i=address(raw);
    if(!n){er('name','ndErrN','Enter a name for this node.');f.elements.name.focus();return}
    if(raw&&!i){er('ip','ndErr','This is not a valid IP address. Correct it or leave the field empty.');f.elements.ip.focus();return}
    b.disabled=true;b.textContent='Creating…';
    try{const c=await create(n,i,{node:a?.id});if(f.isConnected&&by('sheet').open)showPairing(c);A.run()}
    catch(x){er('ip','ndErr',x.message||'IVM could not be reached. Try again.')}finally{b.disabled=false;b.textContent='Create command'}};
}
function showPairing(c,reveal=false){
  A.show(c.node?'Reconnect '+esc(c.name):'Connect '+esc(c.name),'<div id="ndSetup"><ol class="plain"><li>Sign in to <b>'+esc(c.name)+'</b> as root, for example with <code>ssh root@'+esc(c.ip.includes(':')?c.ip:c.ip||'server-address')+'</code>.</li><li>Copy this command, paste it there and press Enter. It installs IVM if needed and connects the server.</li><li>This window shows when the server is connected.</li></ol><div class="ncmd"><code id="ndCmd"'+(reveal?'':' class="veiled"')+'>'+(reveal?esc(c.line):'One command with a one-time code')+'</code></div>'
    +'<div class="flex">'+U.btn('data-nd="copy"','Copy command','copy','primary grow')+(reveal?'':U.btn('data-nd="show"','Show'))+'</div><p class="small">Do not share it: it contains a one-time code'+(c.pinned?' and the fingerprint of this dashboard':'')+'. Valid until '+U.time(c.expires)+'.</p>'
    +(c.restricted?'<p class="small warnline">This dashboard only accepts allowed addresses. First run <code>sudo ivm</code> on the Mother server, open Web Panel and allow '+esc(c.ip||'the address of the new server')+'.</p>':'')+'</div><ol class="steps" id="ndSteps"></ol><div id="ndNotice" class="small" role="status"></div><div class="flex actions" id="ndBtns"></div>',()=>{session=null});
  const s=session={c,stage:'created',agent:null,since:0};stage(s);watch(s);
}
const STEPS=[['paired','Node paired'],['online','First report received']];
// Only the Mother's answers move the stages "paired" and "online" on.
function stage(s,a){
  if(session!==s||!by('ndSteps'))return;const st=s.stage,over=st==='expired'||st==='gone',k=STEPS.findIndex(x=>x[0]===st);
  by('ndSteps').innerHTML=over?'':STEPS.map(([,t],i)=>'<li class="'+(i<=k?'ok':i===k+1?'run':'todo')+'">'+(i<=k?t:i===k+1?(i?'Waiting for the first report…':'Waiting for the command to run…'):t)+'</li>').join('');
  by('ndSetup').hidden=st!=='created';if(st!=='created')by('ndCmd').textContent='';
  const diff=a&&s.c.ip&&a.address&&address(a.address)!==s.c.ip;
  by('ndNotice').innerHTML=s.lost?'IVM cannot be reached. Trying again.':st==='expired'?U.note('This command has expired.'):st==='gone'?U.note('This command was withdrawn or replaced.'):st==='paired'&&Date.now()-s.since>45000?'Taking longer than usual. On the node, <code>sudo ivm node status</code> shows why.':st==='online'?U.note('<b>'+esc(a.name)+' is connected</b><small>'+esc(a.address||'')+(diff?'. You expected '+esc(s.c.ip)+'. This is normal behind NAT; otherwise check that this is the right server.':'')+'</small>',diff?'nwarn':'nok'):'';
  by('ndBtns').innerHTML=over?U.btn('data-nd="renew" data-id="'+s.c.id+'"','Create new command','refresh','primary'):st==='online'?'<a class="btn" href="#agents/'+a.id+'">View node</a>'+U.btn('data-act="close"','Done','check','primary'):U.btn('data-act="close"','Continue in background');
}
async function watch(s){
  while(session===s&&by('ndSteps')&&by('sheet').open){
    try{const before=s.stage;s.lost=false;
      if(!s.agent){const r=(await U.api('GET','api/v1/agents/pair/'+s.c.id)).body;
        if(r.state==='joined'){s.agent=r.agent_id;s.joined=r.joined_ms;s.since=Date.now();s.stage='paired';commands.delete(s.c.id)}
        else if(r.state==='gone'){s.stage=Date.now()>=s.c.expires?'expired':'gone';commands.delete(s.c.id)}}
      if(s.agent){await reload();const a=get(s.agent);if(a?.state==='online'&&a.last_seen_ms>=s.joined){s.stage='online';stage(s,a);A.run();return}}
      if(session!==s)return;if(before!==s.stage||s.stage==='paired')stage(s);if(['expired','gone'].includes(s.stage)){A.run();return}
    }catch{s.lost=true;if(session===s)stage(s)}
    await new Promise(f=>setTimeout(f,2500));
  }
}
const reveal=c=>{const q=by('ndCmd');q.classList.remove('veiled');q.textContent=c.line;return q};
async function copy(){const s=session;if(!s)return;
  try{await navigator.clipboard.writeText(s.c.line);A.toast('Command copied')}
  catch{getSelection().selectAllChildren(reveal(s.c));by('ndNotice').textContent='This browser blocked copying. The command is selected: copy it by hand.'}}

// ---- actions ---------------------------------------------------------------------------
function rename(a){A.show('Rename node','<form id="ndRename" novalidate><label class="fl"><span class="lab">Node name</span><input name="name" maxlength="40" value="'+esc(a.name)+'" aria-describedby="ndErrR"><small class="ferr" id="ndErrR" role="alert"></small></label><button class="btn primary wide" type="submit">Save</button></form>');
  const f=by('ndRename');f.onsubmit=async e=>{e.preventDefault();const v=f.elements.name.value.trim();if(!v){by('ndErrR').textContent='Enter a name for this node.';return}
    const r=await U.api('PATCH','api/v1/agents/'+a.id,{name:v}).catch(()=>null);if(r?.ok){by('sheet').close();A.toast('Name saved');A.run()}else by('ndErrR').textContent=r?.body.message||'The name could not be saved. Try again.'}}
const remove=a=>A.ask('Remove node','<p><b>'+esc(a.name)+'</b></p><p>Its access stops at once. '+(a.checks?'<b>Its '+a.checks+' monitor'+(a.checks===1?'':'s')+' and their history are deleted too.</b> To keep them, move them to another source first. ':'')+'Nothing changes on the server itself; to leave there as well, run <code>sudo ivm node leave</code>.</p>','Remove node',async()=>{const r=await U.api('DELETE','api/v1/agents/'+a.id);if(!r.ok)return 'The node could not be removed. Try again.';A.toast('Node removed');if(A.path()[0])location.hash='#agents';else A.run()});
async function renew(id){const p=waiting.find(x=>x.id===id),c=commands.get(id)||session?.c;if(!p&&!c)return connectForm();
  try{showPairing(await create(p?.name||c.name,c?.id===id?c.ip:get(p?.node)?.address||'',{replaces:id,node:p?.node??c?.node}));A.run()}catch(x){A.toast(x.message||'IVM could not be reached. Try again')}}
const withdraw=id=>A.ask('Cancel this connection request','<p>The command stops working at once. A server that is already connected is not affected.</p>','Cancel request',()=>withdrawn(id));
async function withdrawn(id){const r=await U.api('DELETE','api/v1/agents/pair/'+id).catch(()=>null);commands.delete(id);A.toast(r?.ok?'Withdrawn. The command no longer works':r?.status===404?'This request was already used or has expired':'The request could not be withdrawn');A.run()}
document.addEventListener('click',e=>{let b;
  if((b=e.target.closest('[data-ndm]'))){metric=metric===b.dataset.ndm?'':b.dataset.ndm;return A.paint(true)}
  if((b=e.target.closest('[data-ndr]'))){range=b.dataset.ndr;hist=null;A.paint(true);return A.run(true)}
  if(!(b=e.target.closest('[data-nd]')))return;const a=b.dataset.nd,id=+b.dataset.id,n=get(id),mons=()=>IVMNetwork.search(n.name);
  if(a==='join')connectForm();if(a==='copy')copy();if(a==='show')reveal(session.c);if(a==='renew')renew(id);if(a==='mons'&&n)mons();
  if(a==='wmenu')IVMPop.open(b,[...(commands.has(id)?[{v:'show',t:'Show command',icon:'copy'}]:[]),{v:'renew',t:'New command',sub:'The old one stops working',icon:'refresh'},{v:'withdraw',t:'Withdraw',icon:'close',danger:true}],v=>v==='show'?showPairing(commands.get(id),true):v==='renew'?renew(id):withdraw(id));
  if(a==='menu'&&n)IVMPop.open(b,[...(A.path()[0]?[]:[{v:'diag',t:'Diagnose',icon:'search'}]),{v:'mons',t:'Show its monitors',icon:'trend',off:!n.checks},{v:'rename',t:'Rename',icon:'edit'},{v:'repair',t:'Reconnect',sub:'New command, same node',icon:'refresh'},null,{v:'remove',t:'Remove node',icon:'trash',danger:true}],v=>v==='diag'?IVMDiag.open({kind:'node',subject:id,name:n.name,from:n.name}):v==='mons'?mons():v==='rename'?rename(n):v==='repair'?connectForm(id):remove(n),{label:'Actions for '+n.name});
});
})();
