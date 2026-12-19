"use strict";
// Network monitors (ICMP, TCP, DNS, HTTP, HTTPS) and server resources in the
// unified dashboard. Monitors are destinations the operator adds; IVM never
// scans or discovers targets by itself.
(()=>{
const by=id=>document.getElementById(id);
const esc=x=>String(x??'').replace(/[&<>"']/g,c=>({'&':'&amp;','<':'&lt;','>':'&gt;','"':'&quot;',"'":'&#39;'}[c]));
const bytes=n=>{if(n==null)return '—';const u=['B','KB','MB','GB','TB'];let i=0,v=Number(n);while(v>=1024&&i<u.length-1){v/=1024;i++}return v.toFixed(i?1:0)+' '+u[i]};
const ago=ms=>{if(!ms)return 'never';const s=Math.max(0,Math.round((Date.now()-ms)/1000));return s<60?s+' s ago':s<3600?Math.round(s/60)+' min ago':Math.round(s/3600)+' h ago'};
const OUT={ok:['isok','Working'],failed:['isbad','Failing'],unknown:['unknown','Inconclusive']};
const PROTO={icmp:['ICMP ping',false],tcp:['TCP connect',true],dns:['DNS',false],http:['HTTP',true],https:['HTTPS',true]};
const DEFPORT={tcp:443,http:80,https:443};
let csrf='',timer=0,formOpen=false,running=false,lastList=[];
async function token(){if(csrf)return csrf;const r=await fetch('api/v1/session',{credentials:'same-origin',cache:'no-store'});if(r.status===401){document.dispatchEvent(new CustomEvent('ivm-session-expired'));throw new Error('signed out')}csrf=(await r.json()).csrf||'';return csrf}
async function api(method,path,body){
  const h={'Accept':'application/json'};
  if(method!=='GET'){h['X-CSRF-Token']=await token();h['Content-Type']='application/json'}
  const r=await fetch(path,{method,headers:h,credentials:'same-origin',cache:'no-store',body:body?JSON.stringify(body):undefined});
  if(r.status===401){document.dispatchEvent(new CustomEvent('ivm-session-expired'));throw new Error('signed out')}
  let j={};try{j=await r.json()}catch{}
  return {status:r.status,body:j};
}
const pill=o=>{const [c,l]=OUT[o]||['unknown','Waiting for first check'];return `<span class="pill ${c}"><i class="dot ${c==='isok'?'go':''}"></i>${esc(l)}</span>`};

function monitorRow(x){
  const t=x.target,f=x.families.find(f=>f.latest)||x.families[0]||{},r=f.latest||{};
  const lat=r.rtt_avg_ms??r.latency_ms;
  const extra=[];
  if(r.sent)extra.push(`loss ${Math.round((1-(r.received||0)/r.sent)*100)}%`);
  if(r.jitter_ms!=null)extra.push(`jitter ${r.jitter_ms.toFixed(1)} ms`);
  if(r.detail)extra.push(esc(r.detail));
  if(r.reason&&r.outcome!=='ok')extra.push(esc(r.reason.replace(/_/g,' ')));
  const cov=f.coverage?.availability_pct;
  return `<div class="mrow" data-tid="${t.id}"><div class="grow"><b class="ell">${esc(t.name)}</b><small>${esc(PROTO[t.protocol]?.[0]||t.protocol)} · ${esc(t.host)}${t.port?':'+t.port:''} · ${esc(t.group)} · every ${t.interval_s<60?t.interval_s+' s':Math.round(t.interval_s/60)+' min'}</small><small>${extra.join(' · ')}${f.last_success_ms?' · last success '+ago(f.last_success_ms):''}${cov!=null?' · '+cov.toFixed(1)+'% available':''}</small></div>
  <div class="mright">${t.enabled?pill(r.outcome):'<span class="pill unknown">Paused</span>'}<b>${lat!=null?Math.round(lat)+' ms':'—'}</b><span class="controls">${t.enabled?'<button class="secondary" data-nact="run">Test</button>':''}<button class="secondary" data-nact="${t.enabled?'disable':'enable'}">${t.enabled?'Pause':'Resume'}</button><button class="secondary" data-nact="remove">Remove</button></span></div></div>`;
}
function groups(list){
  const g={};for(const x of list){(g[x.target.group]??=[]).push(x)}
  return Object.entries(g).map(([k,v])=>{const ok=v.filter(x=>x.families.some(f=>f.latest?.outcome==='ok')).length;
    return `<div class="kpi"><small>${esc(k[0].toUpperCase()+k.slice(1))}</small><b>${ok} / ${v.length}</b><span class="dim">working</span></div>`}).join('');
}
function form(){
  return `<form id="nform" class="ivm-form" autocomplete="off" novalidate>
    <label>IP address or domain<input name="host" required spellcheck="false" autocapitalize="off" placeholder="example.com"></label>
    <label>Protocol<select name="protocol">${Object.entries(PROTO).map(([k,[l]])=>`<option value="${k}"${k==='tcp'?' selected':''}>${l}</option>`).join('')}</select></label>
    <label data-port>Port<input name="port" inputmode="numeric" value="443"></label>
    <label>Name (optional)<input name="name" maxlength="48"></label>
    <label>Check every<select name="interval_s"><option value="30">30 seconds</option><option value="60" selected>1 minute</option><option value="300">5 minutes</option></select></label>
    <details class="ivm-more"><summary>Advanced settings</summary>
      <label>Group<select name="group"><option value="international">International</option><option value="domestic">Domestic</option><option value="custom">Custom</option></select></label>
      <label data-path hidden>Path<input name="path" value="/"></label>
      <label>Expected (HTTP status, text, or DNS address)<input name="expect"></label>
      <label>Address family<select name="families"><option value="both">IPv4 and IPv6</option><option value="v4">IPv4</option><option value="v6">IPv6</option></select></label>
      <label>Timeout<select name="timeout_ms"><option value="2000">2 s</option><option value="5000" selected>5 s</option><option value="10000">10 s</option></select></label>
    </details>
    <p class="note">Only add destinations you are allowed to test. Checks run from this server.</p>
    <div class="controls"><button class="primary" type="submit">Add Monitor</button><button type="button" class="link" data-nact="cancel">Cancel</button></div>
    <div id="nresult" role="status"></div></form>`;
}
function applyProto(f){const p=f.protocol.value;f.querySelector('[data-port]').hidden=!PROTO[p][1];f.querySelector('[data-path]').hidden=!['http','https'].includes(p);if(DEFPORT[p])f.port.value=DEFPORT[p]}

async function renderMonitors(){
  const el=by('netMonitors');if(!el)return;
  const r=await api('GET','api/v1/targets?range=1d');if(r.status!==200||!by('netMonitors'))return;
  const list=r.body.targets||[];lastList=list;
  const body=list.length?`<div class="kpis">${groups(list)}</div><div class="mlist">${list.map(monitorRow).join('')}</div>`:'<p class="note">No monitors yet. Add a destination to measure latency, packet loss and availability over time.</p>';
  const html=`<div class="between cardHead"><h2>Monitors</h2><span class="controls">${list.some(x=>x.target.enabled)?`<button class="secondary" data-nact="runall"${running?' disabled':''}>${running?'Testing…':'Run Test'}</button>`:''}<button class="primary" data-nact="add">+ Add Monitor</button></span></div>${formOpen?form():''}${body}`;
  if(formOpen&&el.querySelector('#nform'))el.querySelector('.mlist')?.replaceWith(Object.assign(document.createElement('div'),{className:'mlist',innerHTML:list.map(monitorRow).join('')}));
  else{el.innerHTML=html;if(formOpen)applyProto(by('nform'))}
}
// Filesystem kinds have one row per mount point: the root file system is shown.
const latest=(rows,k)=>(k.startsWith('host.fs.')?rows.find(x=>x.kind===k&&x.subject==='/'):null)?.value??rows.find(x=>x.kind===k)?.value;
async function renderServer(){
  const el=by('serverRes');if(!el)return;
  const r=await api('GET','api/v1/server');if(r.status!==200||!by('serverRes'))return;
  const L=r.body.latest||[],v=k=>latest(L,k);
  const memT=v('host.mem.total'),memA=v('host.mem.available'),fsS=v('host.fs.size'),fsU=v('host.fs.used'),fsF=v('host.fs.free'),swT=v('host.swap.total'),swU=v('host.swap.used');
  const box=(t,main,sub)=>`<div class="kpi"><small>${t}</small><b>${main}</b><span class="dim">${sub}</span></div>`;
  const pc=(a,b)=>a!=null&&b?(a/b*100).toFixed(1)+'% used':'';
  const load=[v('host.load.1m'),v('host.load.5m'),v('host.load.15m')];
  const warn=(r.body.capacity||[]).filter(c=>c.severity==='warning');
  el.innerHTML=`<div class="between cardHead"><h2>Resources</h2><span class="dim">${esc(r.body.observer?.label||'')}</span></div><div class="kpis">
    ${box('CPU',v('host.cpu.util')!=null?v('host.cpu.util').toFixed(1)+'%':'—',v('host.cpu.count')?v('host.cpu.count')+' cores':'')}
    ${box('Memory',memT?`${bytes(memT-memA)} / ${bytes(memT)}`:'—',memT?`${pc(memT-memA,memT)} · ${bytes(memA)} available`:'')}
    ${box('Swap',swT?`${bytes(swU)} / ${bytes(swT)}`:'none',swT?pc(swU,swT):'')}
    ${box('Disk (/)',fsS?`${bytes(fsU)} / ${bytes(fsS)}`:'—',fsS?`${pc(fsU,fsU+fsF)} · ${bytes(fsF)} free`:'')}
    ${box('Disk I/O',v('host.disk.read_bps')!=null?`${bytes(v('host.disk.read_bps'))}/s read`:'—',v('host.disk.write_bps')!=null?`${bytes(v('host.disk.write_bps'))}/s write`:'')}
    ${box('Network',v('host.net.rx_bps')!=null?`↓ ${(v('host.net.rx_bps')*8/1e6).toFixed(1)} Mbps`:'—',v('host.net.tx_bps')!=null?`↑ ${(v('host.net.tx_bps')*8/1e6).toFixed(1)} Mbps`:'')}
    ${box('Load average',load.every(x=>x!=null)?load.map(x=>x.toFixed(2)).join(' · '):'—','1 · 5 · 15 min')}
  </div>${warn.length?'<h3>Warnings</h3>'+warn.map(c=>`<p class="note ivm-warn"><b>${esc(c.subject)}</b>: ${esc(c.finding)}<br>${esc(c.next_check)}</p>`).join(''):'<p class="note">No sustained resource pressure.</p>'}`;
}
async function refresh(){
  clearTimeout(timer);if(!by('netMonitors')&&!by('serverRes'))return;
  try{await Promise.all([renderMonitors(),renderServer()])}catch{}
  timer=setTimeout(refresh,20000);
}
document.addEventListener('change',e=>{if(e.target.form?.id==='nform'&&e.target.name==='protocol')applyProto(e.target.form)});
document.addEventListener('submit',async e=>{
  if(e.target.id!=='nform')return;e.preventDefault();const f=e.target,b=f.querySelector('button[type=submit]');
  const host=f.host.value.trim();if(!host){by('nresult').innerHTML='<p class="note ivm-warn">Enter an IP address or domain.</p>';return}
  const p=f.protocol.value,port=PROTO[p][1]?+f.port.value:null;
  if(PROTO[p][1]&&!(port>=1&&port<=65535)){by('nresult').innerHTML='<p class="note ivm-warn">Enter a port from 1 to 65535.</p>';return}
  b.disabled=true;
  const r=await api('POST','api/v1/targets',{name:f.name.value.trim()||host,group:f.group.value,protocol:p,host,port,path:['http','https'].includes(p)?f.path.value.trim()||'/':null,expect:f.expect.value.trim()||null,families:f.families.value,interval_s:+f.interval_s.value,timeout_ms:+f.timeout_ms.value,approved:true});
  b.disabled=false;
  if(r.status===201){formOpen=false;by('netMonitors').innerHTML='';refresh()}
  else by('nresult').innerHTML=`<p class="note ivm-warn">${esc(r.body.message||r.body.error||'Not added.')}</p>`;
});
document.addEventListener('click',async e=>{
  const b=e.target.closest('[data-nact]');if(!b)return;const a=b.dataset.nact;
  if(a==='add'){formOpen=true;by('netMonitors').innerHTML='';return renderMonitors()}
  if(a==='cancel'){formOpen=false;by('netMonitors').innerHTML='';return renderMonitors()}
  if(a==='runall'){if(running)return;running=true;renderMonitors();
    try{for(const x of lastList.filter(x=>x.target.enabled))await api('POST',`api/v1/targets/${x.target.id}/run`)}finally{running=false;renderMonitors()}return}
  const id=b.closest('[data-tid]')?.dataset.tid;if(!id)return;
  if(a==='run'){b.disabled=true;b.textContent='Testing…';const r=await api('POST',`api/v1/targets/${id}/run`);if(r.status===429)alert('This monitor was tested a moment ago. Try again in a few seconds.');return renderMonitors()}
  if(a==='remove'){if(!confirm('Remove this monitor and its history?'))return;await api('DELETE','api/v1/targets/'+id)}
  else await api('POST',`api/v1/targets/${id}/${a}`);
  renderMonitors();
});
document.addEventListener('ivm-render',e=>{if(!['network','server'].includes(e.detail)){clearTimeout(timer);return}formOpen=false;refresh()});
// The dashboard may render this page before this script loads.
if(by('netMonitors')||by('serverRes'))refresh();
})();
