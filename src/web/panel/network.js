"use strict";
// Network monitors (ICMP, TCP, UDP, DNS, HTTP, HTTPS), mother-server resources
// and their detail pages. Monitors are destinations the operator adds; IVM
// never scans or discovers targets by itself. Charts show stored results only.
(()=>{
const U=window.UI,by=id=>document.getElementById(id),esc=U.esc;
const bytes=n=>{if(n==null)return '—';const u=['B','KB','MB','GB','TB'];let i=0,v=Number(n);while(v>=1024&&i<u.length-1){v/=1024;i++}return v.toFixed(i?1:0)+' '+u[i]};
const ago=ms=>{if(!ms)return 'never';const s=Math.max(0,Math.round((Date.now()-ms)/1000));return s<60?s+' s ago':s<3600?Math.round(s/60)+' min ago':Math.round(s/3600)+' h ago'};
const PROTO={icmp:'ICMP ping',tcp:'TCP connect',udp:'UDP request/reply',dns:'DNS query',http:'HTTP',https:'HTTPS'};
const DEFPORT={tcp:443,udp:9000,http:80,https:443};
// Display-only examples per protocol (documentation addresses only). They
// animate in empty fields, disappear on focus and are never submitted.
const EX={icmp:['192.0.2.10','IP address or domain'],tcp:['example.com:443','Host and port'],udp:['echo.example.com:9000','Host and port of a reply service'],dns:['example.com','Name to query'],http:['http://example.com/health','URL'],https:['https://example.com/health','URL']};
const HINT={icmp:'Measures latency, loss and jitter with ping. No port needed.',tcp:'Opens a TCP connection; no data is sent.',udp:'Sends one small datagram with a random code. Only a reply that echoes it counts, so the destination must run an echo or reply service.',dns:'Asks the resolver for the name and checks that it answers.',http:'Requests the URL and checks the status code.',https:'Requests the URL over verified HTTPS and checks the status code.'};
// Provider presets (v1 design): they only fill the form; nothing is sent
// until the operator adds the monitor. "Custom" leaves the fields empty.
const PROVIDERS=['Google','Cloudflare','Custom'];
const PRESET={tcp:['www.google.com:443','www.cloudflare.com:443'],udp:['8.8.8.8:53','1.1.1.1:53'],icmp:['8.8.8.8','1.1.1.1'],dns:['www.google.com','www.cloudflare.com'],http:['http://www.google.com/','http://www.cloudflare.com/'],https:['https://www.google.com/','https://www.cloudflare.com/']};
const RESOLVER=['8.8.8.8','1.1.1.1'];
let preset=2;
const RES={cpu:'CPU',memory:'Memory',disk:'Disk /',swap:'Swap'};
let csrf='',timer=0,running=false,lastList=[],range='24H',server=null;
const sparks=new Map();// key → {at,data}
async function token(){if(csrf)return csrf;const r=await fetch('api/v1/session',{credentials:'same-origin',cache:'no-store'});if(r.status===401){document.dispatchEvent(new CustomEvent('ivm-session-expired'));throw new Error('signed out')}csrf=(await r.json()).csrf||'';return csrf}
async function api(method,path,body){
  const h={'Accept':'application/json'};
  if(method!=='GET'){h['X-CSRF-Token']=await token();h['Content-Type']='application/json'}
  const r=await fetch(path,{method,headers:h,credentials:'same-origin',cache:'no-store',body:body?JSON.stringify(body):undefined});
  if(r.status===401){document.dispatchEvent(new CustomEvent('ivm-session-expired'));throw new Error('signed out')}
  let j={};try{j=await r.json()}catch{}
  return {status:r.status,body:j};
}
// Sub-page from the hash: #network/<id> or #server/<resource>.
const sub=()=>{const [p,x]=location.hash.slice(1).split('?')[0].split('/');return p==='network'&&/^\d+$/.test(x||'')?{kind:'mon',id:+x}:p==='server'&&RES[x]?{kind:'res',res:x}:null};
const screen=()=>document.querySelector('#view .screen');
const fam=x=>x.families.find(f=>f.latest)||x.families[0]||{};
const lat=r=>r?.rtt_avg_ms??r?.latency_ms;
const ms=v=>v==null?'—':v<1?'&lt;1':Math.round(v);
function monState(x){const r=fam(x).latest;if(!x.target.enabled)return ['Paused','muted'];if(!r)return ['Waiting','muted'];
  if(r.outcome==='ok')return [ms(lat(r))+' ms','mint'];if(r.outcome==='failed')return ['Failing','bad'];return ['Inconclusive','warn']}
const every=s=>s<60?s+'s':Math.round(s/60)+' min';

// Sparks: 6 h of stored history per series, shared cache, fetched only for
// rows that are on screen, at most one request per series a minute.
// Slots use display:contents (no box), so their row or tile is observed.
const seen=new IntersectionObserver(es=>{for(const e of es)if(e.isIntersecting){seen.unobserve(e.target);e.target.querySelectorAll('[data-spark]').forEach(fill)}},{rootMargin:'200px'});
async function fill(el){const k=el.dataset.spark,c=sparks.get(k);
  if(c&&Date.now()-c.at<60000){draw(el,c.data);return}
  try{const r=await api('GET',k);if(r.status!==200)return;sparks.set(k,{at:Date.now(),data:r.body});document.querySelectorAll('[data-spark="'+CSS.escape(k)+'"]').forEach(e=>draw(e,r.body))}catch{}}
function draw(el,d){const D=U.dense(d,['v']);if(!D.sets[0].some(Number.isFinite)&&el.closest('.row')){el.innerHTML='';return}const bad=(d.points||[]).some(p=>p.fail&&!p.ok);el.innerHTML=U.graph([D.sets[0]],[bad?'var(--red)':'var(--chart)'])}
const sparkSlot=url=>'<span class="sparkslot" data-spark="'+esc(url)+'"></span>';
function observe(root){root.querySelectorAll('[data-spark]').forEach(e=>{const c=sparks.get(e.dataset.spark);if(c)draw(e,c.data);if(!c||Date.now()-c.at>=60000)seen.observe(e.closest('.row,.tile')||e.parentElement)})}

// ---- Network page ----
function monitorsHtml(list){
  const ok=list.filter(x=>x.target.enabled&&fam(x).latest?.outcome==='ok').length,on=list.filter(x=>x.target.enabled).length;
  const head='<div class="between toolbar">'+U.btn('data-nact="add"','Add Monitor','add','primary')+(on?U.btn('data-nact="runall"'+(running?' disabled':''),running?'Testing…':'Run tests','play'):'')+'</div>';
  const body=list.length?U.rows(list.map(x=>{const t=x.target,[c,cl]=monState(x),f=fam(x);
    return U.row('network/'+t.id,'trend',esc(t.name),esc(PROTO[t.protocol]||t.protocol)+' · '+esc(t.group)+' · every '+every(t.interval_s)+(t.agent_id?' · from node '+esc(nodeName(t.agent_id)):''),U.chip(c,cl),sparkSlot('api/v1/targets/'+t.id+'/history?range=6h&family='+(f.family||'v4')))}).join(''))
    :'<p class="empty small">No monitors yet. Add a destination to measure latency, packet loss and availability over time.</p>';
  return U.stack(head+U.box(U.title('Monitors',list.length?U.chip(ok+' / '+on+' working',ok===on?'mint':'warn'):'')+body));
}
async function renderMonitors(){
  const el=by('netMonitors');if(!el)return;
  const r=await api('GET','api/v1/targets?range=1d');if(r.status!==200||!by('netMonitors'))return;
  lastList=r.body.targets||[];const html=monitorsHtml(lastList);
  if(el._h!==html){el._h=html;if(el.firstElementChild&&window.IVMFx?.patch)IVMFx.patch(el,html);else el.innerHTML=html;U.hydrate(el)}
  observe(el);
}
// "Check from": the Mother server or a paired server node (v1 design).
let agents=[];
// Inline choices keep the form visible on mobile. Dispatch the same change
// event as the select so validation and preset handling stay in one place.
function choices(select){
  const group=document.createElement('div'),label=select.parentElement;
  group.className='monitorChoices';group.setAttribute('role','group');
  group.setAttribute('aria-label',label.firstChild.textContent.trim());
  select.tabIndex=-1;select.setAttribute('aria-hidden','true');select.className='choiceSource';
  label.after(group);
  const note=label.querySelector('small');
  if(note)group.after(note);
  function sync(){
    Array.from(group.children).forEach((button,i)=>button.setAttribute('aria-pressed',String(i===select.selectedIndex)));
  }
  select.addEventListener('change',sync);
  return ()=>{
    for(const option of Array.from(select.options).slice(group.childElementCount)){
      const b=document.createElement('button');b.type='button';b.textContent=option.textContent;
      b.onclick=()=>{select.value=option.value;select.dispatchEvent(new Event('change',{bubbles:true}))};
      group.append(b);
    }
    sync();
  };
}
async function sources(){
  const f=by('nform'),update=choices(f.src);
  choices(f.protocol)();update();
  const ls=await window.IVMNodes?.list?.().catch(()=>null);
  if(!f.isConnected||!ls)return;agents=ls;
  for(const a of ls){const o=document.createElement('option');o.value=a.id;o.textContent=a.name+(a.state==='online'?'':' ('+(a.state==='waiting'?'waiting for heartbeat':'offline')+')');f.src.append(o)}
  update();
  if(ls.length)by('nsrcNote').textContent='A server node runs the check itself and reports results with its heartbeat.'}
const nodeName=id=>(agents.find(a=>a.id===id)||{}).name||'#'+id;
function form(){
  preset=2;
  return `<form id="nform" autocomplete="off" novalidate>
    <div>Check from<select name="src"><option value="mother" selected>Mother server</option></select><small class="dim" id="nsrcNote">Checks run from this server. Pair a server under Nodes to check from there.</small></div>
    <div>Protocol<select name="protocol">${Object.entries(PROTO).map(([k,l])=>`<option value="${k}"${k==='tcp'?' selected':''}>${l}</option>`).join('')}</select></div>
    <div class="opts" role="group" aria-label="Destination preset">${PROVIDERS.map((p,i)=>`<button type="button" class="btn${i===preset?' primary':''}" data-npreset="${i}" aria-pressed="${i===preset}">${p}</button>`).join('')}</div>
    <label><span data-hostlabel>Host and port</span><input name="host" required spellcheck="false" autocapitalize="off" inputmode="url" data-examples="example.com:443"></label>
    <p class="small" data-hint></p>
    <label data-dns hidden>Resolver<input name="resolver" spellcheck="false" inputmode="decimal" data-examples="1.1.1.1"></label>
    <label data-udp hidden>Expected reply<select name="udpmode"><option value="dns">DNS over UDP</option><option value="echo" selected>Nonce echo</option></select><small class="dim" data-udphint></small></label>
    <label data-dns hidden>Record<select name="record"><option value="v4">A (IPv4)</option><option value="v6">AAAA (IPv6)</option></select></label>
    <label>Name (optional)<input name="name" maxlength="48"></label>
    <label>Check every<select name="interval_s"><option value="30">30 seconds</option><option value="60" selected>1 minute</option><option value="300">5 minutes</option></select></label>
    <details class="ivm-more"><summary>Advanced settings</summary>
      <label>Group<select name="group"><option value="international">International</option><option value="domestic">Domestic</option><option value="custom">Custom</option></select></label>
      <label data-expect>Expected (HTTP status or text, or DNS address)<input name="expect"></label>
      <label data-fam>Address family<select name="families"><option value="both">IPv4 and IPv6</option><option value="v4">IPv4</option><option value="v6">IPv6</option></select></label>
      <label>Timeout<select name="timeout_ms"><option value="2000">2 s</option><option value="5000" selected>5 s</option><option value="10000">10 s</option></select></label>
    </details>
    <p class="small">Only add destinations you are allowed to test. Checks run from the selected server.</p>
    <div id="nresult" role="status"></div>
    <button class="btn primary wide" type="submit">Add Monitor</button></form>`;
}
function applyProto(f){const p=f.protocol.value,dns=p==='dns',udp=p==='udp';
  f.host.dataset.examples=EX[p][0];f.querySelector('[data-hostlabel]').textContent=EX[p][1];f.querySelector('[data-hint]').textContent=udp?'Sends one small request. Only a validated reply counts, so the destination must run a reply service: a DNS server answering IVM\u2019s query, or an echo service returning IVM\u2019s random code.':HINT[p];
  for(const el of f.querySelectorAll('[data-dns]'))el.hidden=!dns;f.querySelector('[data-fam]').hidden=dns;
  f.querySelector('[data-udp]').hidden=!udp;f.querySelector('[data-expect]').hidden=udp;
  if(preset<2){f.host.value=PRESET[p][preset];if(dns)f.resolver.value=RESOLVER[preset];if(udp)f.udpmode.value='dns'}
  if(udp)f.querySelector('[data-udphint]').textContent=f.udpmode.value==='dns'?'The destination must be a DNS server; IVM asks it for example.com.':'The destination must run an echo or reply service.';
  for(const b of f.querySelectorAll('[data-npreset]')){const on=+b.dataset.npreset===preset;b.classList.toggle('primary',on);b.setAttribute('aria-pressed',on)}
  document.dispatchEvent(new CustomEvent('ivm-examples'))}
// "host:port", "[v6]:port" or a URL → parts; nothing is resolved here.
function parseHost(p,v){
  v=v.trim();
  if(p==='http'||p==='https'){let u;try{u=new URL(/^[a-z]+:\/\//i.test(v)?v:p+'://'+v)}catch{return {err:'Enter a URL such as '+EX[p][0]+'.'}}
    if(u.protocol!==p+':')return {err:`This URL uses ${u.protocol.slice(0,-1).toUpperCase()}; choose that protocol or change the URL.`};
    if(u.username||u.password)return {err:'Remove the user name or password from the URL.'};
    return {host:u.hostname.replace(/^\[|\]$/g,''),port:u.port?+u.port:DEFPORT[p],path:(u.pathname||'/')+u.search}}
  if(p==='tcp'||p==='udp'){const m=v.match(/^\[([^\]]+)\]:(\d+)$/)||v.match(/^([^:\s]+):(\d+)$/);
    if(!m)return {err:`Add the port, for example ${EX[p][0]}.`};const port=+m[2];if(!(port>=1&&port<=65535))return {err:'Ports range from 1 to 65535.'};return {host:m[1],port}}
  if(/[\s/:]/.test(v)&&!/^[0-9a-f:]+$/i.test(v))return {err:p==='dns'?'Enter only the name to query, such as example.com.':'Enter only an IP address or domain; ping uses no port.'};
  return {host:v,port:null};
}
const warnBox=t=>'<div class="notice nwarn"><span class="mark">'+U.ic('warn')+'</span><span class="grow">'+t+'</span></div>';

// ---- Server page ----
const latest=(rows,k)=>(k.startsWith('host.fs.')?rows.find(x=>x.kind===k&&x.subject==='/'):null)?.value??rows.find(x=>x.kind===k&&(x.subject==='cpu'||!k.startsWith('host.cpu.util')))?.value;
function resNow(b){const L=b?.latest||[],v=k=>latest(L,k);
  const memT=v('host.mem.total'),memA=v('host.mem.available'),fsU=v('host.fs.used'),fsF=v('host.fs.free'),swT=v('host.swap.total'),swU=v('host.swap.used'),cpu=v('host.cpu.util');
  return {v,cpu:[cpu,v('host.cpu.count')?v('host.cpu.count')+' cores':'Utilisation'],
    memory:[memT?(memT-memA)/memT*100:null,memT?bytes(memT-memA)+' of '+bytes(memT):'Not measured yet'],
    disk:[fsU!=null&&fsF!=null?fsU/(fsU+fsF)*100:null,fsU!=null?bytes(fsU)+' of '+bytes(fsU+fsF)+' usable':'Not measured yet'],
    swap:[swT?swU/swT*100:null,swT?bytes(swU)+' of '+bytes(swT):'No swap configured']}}
const pct=v=>v==null?'—':v<10?v.toFixed(1):Math.round(v);
async function renderServer(){
  const el=by('serverRes');if(!el)return;
  const r=await api('GET','api/v1/server');if(r.status!==200||!by('serverRes'))return;
  server=r.body;const n=resNow(server),v=n.v;
  const tiles=Object.entries(RES).map(([k,t])=>'<a class="card tile" href="#server/'+k+'">'+U.title(t,U.ic('next'))+U.stat(pct(n[k][0]),n[k][0]==null?'':'%')+'<small>'+esc(n[k][1])+'</small>'+sparkSlot('api/v1/server/history?res='+k+'&range=6h')+'</a>').join('');
  if(el._h!==tiles){el._h=tiles;el.innerHTML=tiles;U.hydrate(el)}observe(el);
  const load=[v('host.load.1m'),v('host.load.5m'),v('host.load.15m')],warn=(server.capacity||[]).filter(c=>c.severity==='warning');
  const more=U.stats([['Load · 1 / 5 / 15m',load.every(x=>x!=null)?load.map(x=>x.toFixed(2)).join(' / '):'—'],['Disk read',v('host.disk.read_bps')!=null?bytes(v('host.disk.read_bps'))+'/s':'—'],['Disk write',v('host.disk.write_bps')!=null?bytes(v('host.disk.write_bps'))+'/s':'—'],
    ['Network',v('host.net.rx_bps')!=null?'↓ '+(v('host.net.rx_bps')*8/1e6).toFixed(1)+' · ↑ '+(v('host.net.tx_bps')*8/1e6).toFixed(1)+' Mbps':'—'],['Observer',esc(server.observer?.label||'—')]])
    +(warn.length?warn.map(c=>warnBox('<b>'+esc(c.subject)+'</b> '+esc(c.finding)+'<small>'+esc(c.next_check)+'</small>')).join(''):'');
  const m=by('resMore');if(m&&m._h!==more){m._h=more;m.innerHTML=more}
}

// ---- Detail pages (monitor and resource) ----
let detailSeq=0;
async function renderDetail(first){
  const s=sub(),sc=screen();if(!s||!sc)return;const my=++detailSeq,r=range.toLowerCase();
  if(s.kind==='mon'){
    const [L,H]=await Promise.all([api('GET','api/v1/targets?range='+(r==='30d'?'30d':r==='7d'?'7d':'1d')),null]);
    const x=(L.body.targets||[]).find(x=>x.target.id===s.id);if(my!==detailSeq)return;
    if(!x){sc.innerHTML=U.stack(U.back('network','Network')+U.box('<p class="empty small">This monitor no longer exists.</p>'));return}
    const t=x.target,f=fam(x),h=await api('GET','api/v1/targets/'+t.id+'/history?range='+r+'&family='+(f.family||'v4'));if(my!==detailSeq||!screen())return;
    const d=h.status===200?h.body:null,D=U.dense(d,['v']),[c,cl]=monState(x),lr=f.latest||{};
    const marks=U.bands(d,p=>p.fail>0&&!p.ok,'Checks failed'),cov=f.coverage?.availability_pct;
    const points=d?.points||[],source=t.agent_id?nodeName(t.agent_id):'Mother server';
    const events=points.filter(p=>p.fail||p.unknown).slice(-8).reverse().map(p=>[U.time(p.t,true),
      [p.fail&&p.fail+' failed',p.unknown&&p.unknown+' unknown',p.ok&&p.ok+' passed'].filter(Boolean).join(' · ')]);
    const empty=!d?'Check history unavailable.':!points.length?'No checks recorded in this range.':'No latency readings in this range.';
    const hasChart=D.sets[0].some(Number.isFinite)||marks.length;
    const fams=x.families.length>1?U.tabs(x.families.map(z=>z.family),f.family,v=>'data-nfam="'+v+'"'):'';
    const extra=[];if(lr.sent)extra.push(['Packet loss',Math.round((1-(lr.received||0)/lr.sent)*100)+'%']);if(lr.jitter_ms!=null)extra.push(['Jitter',lr.jitter_ms.toFixed(1)+' ms']);if(lr.detail)extra.push(['Detail',esc(lr.detail)]);if(lr.reason&&lr.outcome!=='ok')extra.push(['Reason',esc(String(lr.reason).replace(/_/g,' '))]);
    const html=U.stack(U.back('network','Network')+U.title(esc(t.name),U.chip(c,cl,'bg'))
      +(hasChart?U.histBox('<h2>Latency</h2>',range,v=>'data-nrange="'+v+'"','<div class="legend">'+U.stat(ms(D.sets[0].filter(Number.isFinite).at(-1)),'ms')+'</div>',U.plot('mon',[D.sets[0]],D.times,'ms',{draw:first&&!IVMFx?.reduced?.(),marks,label:'Latency of '+t.name}),d?.from_ms,d?.to_ms)
        :U.box('<div class="between wrap"><h2>Latency</h2>'+U.tabs(U.RANGES,range,v=>'data-nrange="'+v+'"')+'</div>'+'<p class="small">'+empty+'</p>'))
      +'<div class="two">'+U.box(U.title('Event history')+'<p class="small">Check source · '+esc(source)+'</p>'+(events.length?U.stats(events):'<p class="small">'+(points.length?'No failed checks in this window.':empty)+'</p>'))
      +U.box(U.title('Monitor')+U.stats([['Protocol',esc(PROTO[t.protocol]||t.protocol)],['Destination',esc(t.host)+(t.port?':'+t.port:'')],['Group',esc(t.group)],['Checked every',every(t.interval_s)],['Last success',ago(f.last_success_ms)],['Availability',cov!=null?cov.toFixed(1)+'%':'—'],...extra])+fams)+'</div>'
      +'<div class="flex wrap" data-tid="'+t.id+'">'+(t.enabled?U.btn('data-nact="run"','Test now','play','primary'):'')+U.btn('data-nact="'+(t.enabled?'disable':'enable')+'"',t.enabled?'Pause':'Resume',t.enabled?'pause':'play')+U.btn('data-nact="remove"','Remove','trash')+'</div>');
    paint(sc,html);return}
  const [a,b]=await Promise.all([api('GET','api/v1/server/history?res='+s.res+'&range='+r),server?null:api('GET','api/v1/server')]);if(b?.status===200)server=b.body;if(my!==detailSeq||!screen())return;
  const d=a.status===200?a.body:null,D=U.dense(d,['v']),n=resNow(server)[s.res];
  const html=U.stack(U.back('server','Server')+U.title(RES[s.res],U.chip(n[0]==null?'No data':pct(n[0])+'%',n[0]==null?'muted':n[0]>=90?'bad':n[0]>=75?'warn':'mint','bg'))
    +U.histBox('<h2>Usage</h2>',range,v=>'data-nrange="'+v+'"','<div class="legend">'+U.stat(pct(n[0]),'%')+'</div>',D.sets[0].some(Number.isFinite)?U.plot('res',[D.sets[0]],D.times,'%',{draw:first&&!IVMFx?.reduced?.(),hi:100,lo:0,label:RES[s.res]+' usage'}):'<p class="empty small">No samples in this range yet.</p>',d?.from_ms,d?.to_ms)
    +U.box(U.title('Now')+U.stats([['Used',esc(n[1])],['Sampled',server?.sampled_at_ms?ago(server.sampled_at_ms):'—']])));
  paint(sc,html);
}
function paint(sc,html){if(U.inspecting())return;if(sc._h===html)return;sc._h=html;sc.innerHTML=html;U.hydrate(sc)}

async function refresh(first){
  if(window.IVMNodes&&(first||!agents.length))agents=(await IVMNodes.list().catch(()=>null))||agents;
  clearTimeout(timer);
  if(sub()){if(document.hidden){timer=setTimeout(refresh,15000);return}try{await renderDetail(first)}catch{}timer=setTimeout(refresh,30000);return}
  if(!by('netMonitors')&&!by('serverRes'))return;
  if(!document.hidden)try{await Promise.all([renderMonitors(),renderServer()])}catch{}
  timer=setTimeout(refresh,by('serverRes')?5000:15000);
}
document.addEventListener('change',e=>{if(e.target.form?.id==='nform'&&['protocol','udpmode'].includes(e.target.name))applyProto(e.target.form)});
document.addEventListener('input',e=>{const f=e.target.form;if(f?.id==='nform'&&(e.target.name==='host'||e.target.name==='resolver')&&preset<2){preset=2;for(const b of f.querySelectorAll('[data-npreset]')){const on=b.dataset.npreset==='2';b.classList.toggle('primary',on);b.setAttribute('aria-pressed',on)}}});
document.addEventListener('submit',async e=>{
  if(e.target.id!=='nform')return;e.preventDefault();const f=e.target,b=f.querySelector('button[type=submit]'),out=by('nresult');
  const p=f.protocol.value;if(!f.host.value.trim()){out.innerHTML=warnBox(`Enter ${EX[p][1].toLowerCase()}, for example ${EX[p][0]}.`);return}
  const x=parseHost(p,f.host.value);if(x.err){out.innerHTML=warnBox(esc(x.err));return}
  const res=f.resolver.value.trim();if(p==='dns'&&res&&!/^[0-9a-f.:]+$/i.test(res)){out.innerHTML=warnBox('The resolver must be an IP address, such as 1.1.1.1.');return}
  const host=p==='dns'&&res?`${x.host}@${res}`:x.host;
  const expect=p==='udp'?(f.udpmode.value==='dns'?'dns':null):(f.expect.value.trim()||null),families=p==='dns'?f.record.value:f.families.value;
  // The same check twice only doubles traffic (the server refuses it too).
  const agent=f.src.value==='mother'?null:+f.src.value;
  if(lastList.map(z=>z.target).some(t=>(t.agent_id??null)===agent&&t.protocol===p&&String(t.host).toLowerCase()===host.toLowerCase()&&(t.port??null)===(x.port??null)&&(t.path??null)===(x.path||null)&&(t.expect||null)===expect&&t.families===families)){out.innerHTML=warnBox('This check already exists');return}
  b.disabled=true;
  let nh=by('nlink');if(!nh){nh=document.createElement('div');nh.id='nlink';f.before(nh)}f.hidden=true;
  const L=IVMFx.link(nh,{kind:'monitor',to:x.host.length>18?x.host.slice(0,17)+'…':x.host,title:'Adding monitor…'}).step('Saving monitor…');
  const r=await api('POST','api/v1/targets',{name:f.name.value.trim()||x.host,group:f.group.value,protocol:p,host,port:x.port,path:x.path||null,expect,families,interval_s:+f.interval_s.value,timeout_ms:+f.timeout_ms.value,approved:true,agent_id:agent});
  b.disabled=false;
  if(r.status===201){
    L.step('Saving monitor…',true).step('First check…');
    const q=await api('POST',`api/v1/targets/${r.body.id}/first`).catch(()=>null);
    const rs=q?.body?.results||[],ok=rs.find(z=>z.outcome==='ok'),lab=`${String(p).toUpperCase()}${x.port?' · '+x.port:''}`;
    if(q?.status===202){L.step('First check…',true).ok({title:'Monitor added',lines:[esc(lab),'The server node runs it · first result with its next heartbeat']})}
    else if(q?.status===409){L.step('First check…',true).ok({title:'Monitor added',lines:[esc(lab),'Already checked by the scheduler · result in the list']})}
    else if(ok){L.step('First check…',true).ok({back:true,title:'Monitor added',lines:[esc(lab),ok.latency_ms!=null?`First response · <b>${ms(ok.latency_ms)} ms</b>`:'First response received']})}
    else{const f0=rs[0];L.step('First check…',false).fail({title:'Monitor added',lines:[esc(lab),f0?`${f0.outcome==='unknown'?'Result unknown':'Connection failed'}${f0.reason?' · '+esc(String(f0.reason).replace(/_/g,' ')):''}`:'First check not run','Retry scheduled at the next interval']})}
    setTimeout(()=>{if(by('nlink'))by('sheet').close();refresh()},2600)}
  else{f.hidden=false;nh.remove();out.innerHTML=warnBox(esc(r.body.message||r.body.error||'Check the details and try again.'))}
});
document.addEventListener('click',async e=>{
  const pb=e.target.closest('[data-npreset]');if(pb){const f=pb.closest('form');preset=+pb.dataset.npreset;if(preset===2){f.host.value='';f.resolver.value='';f.udpmode.value='echo'}applyProto(f);return}
  const rg=e.target.closest('[data-nrange]');if(rg){range=rg.dataset.nrange;return refresh(true)}
  const b=e.target.closest('[data-nact]');if(!b)return;const a=b.dataset.nact;
  if(a==='add'){IVMApp.show('Add monitor',form());applyProto(by('nform'));sources();return}
  if(a==='runall'){if(running)return;running=true;renderMonitors();
    try{for(const x of lastList.filter(x=>x.target.enabled))await api('POST',`api/v1/targets/${x.target.id}/run`)}finally{running=false;renderMonitors()}return}
  const id=b.closest('[data-tid]')?.dataset.tid;if(!id)return;
  if(a==='run'){b.disabled=true;b.lastChild.textContent='Testing…';const r=await api('POST',`api/v1/targets/${id}/run`);IVMApp.toast(r.status===429?'This monitor was tested a moment ago. Try again in a few seconds.':r.status<300?'Test finished':'Test could not run');sparks.clear();return refresh()}
  if(a==='remove'){if(!confirm('Remove this monitor and its history?'))return;const r=await api('DELETE','api/v1/targets/'+id);if(r.status<300){IVMApp.toast('Monitor removed');location.hash='#network'}return}
  const r=await api('POST',`api/v1/targets/${id}/${a}`);if(r.status<300)IVMApp.toast(a==='disable'?'Monitor paused':'Monitor resumed');refresh();
});
// Sub-pages share the route of their list; the shell re-renders the list.
let wasSub=!!sub();
window.addEventListener('hashchange',()=>{const s=sub(),p=location.hash.slice(1).split('/')[0];
  if(s){wasSub=true;range='24H';const sc=screen();if(sc&&window.IVMFx?.enter)IVMFx.enter(by('view'),1);if(sc)sc._h='';refresh(true);window.scrollTo(0,0);return}
  if(wasSub&&(p==='network'||p==='server')){wasSub=false;IVMApp.render()}});
document.addEventListener('ivm-render',e=>{if(!['network','server'].includes(e.detail)){clearTimeout(timer);return}if(sub()){wasSub=true;const sc=screen();if(sc)sc._h=''}refresh(true)});
document.addEventListener('visibilitychange',()=>{if(!document.hidden&&(sub()||by('netMonitors')||by('serverRes')))refresh()});
if(by('netMonitors')||by('serverRes'))refresh(true);
})();
