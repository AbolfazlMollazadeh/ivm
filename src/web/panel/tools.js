"use strict";
// Three separate network tools (MTU, route, route changes) in the dialog of
// the shell, and the gateway and link rows of a server. Nothing runs until
// the operator starts it; every value shown was measured or is named as an
// estimate.
(()=>{
const U=window.UI,by=id=>document.getElementById(id),esc=U.esc,ic=U.ic;
let csrf='',run=0,sources=[],watches=[],net=null,netAt=0,wait=null;
const TOOL={mtu:['MTU discovery','Finds the largest packet that reaches a destination without being split.','Start'],
  route:['Route analysis','Shows the routers between a server and a destination, with loss and response time.','Start'],
  routes:['Route changes','Checks a route every 30 minutes and keeps a short history of how it changes.','Follow this route']};
const ago=v=>{if(!v)return 'never';const s=Math.max(0,Math.round((Date.now()-v)/1000));return s<60?s+' s ago':s<3600?Math.round(s/60)+' min ago':s<172800?Math.round(s/3600)+' h ago':Math.round(s/86400)+' d ago'};
async function token(){if(csrf)return csrf;const r=await fetch('api/v1/session',{credentials:'same-origin',cache:'no-store'});if(r.status===401){document.dispatchEvent(new CustomEvent('ivm-session-expired'));throw new Error('signed out')}csrf=(await r.json()).csrf||'';return csrf}
async function api(method,path,body){const h={'Accept':'application/json'};if(method!=='GET'){h['X-CSRF-Token']=await token();h['Content-Type']='application/json'}
  const r=await fetch(path,{method,headers:h,credentials:'same-origin',cache:'no-store',body:body?JSON.stringify(body):undefined});if(r.status===401){document.dispatchEvent(new CustomEvent('ivm-session-expired'));throw new Error('signed out')}
  let j={};try{j=await r.json()}catch{}return {status:r.status,body:j}}
const nap=ms=>new Promise(f=>setTimeout(f,ms));
const say=r=>r?.body.message?r.body.message.replace(/^./,c=>c.toUpperCase())+(/[.!?]$/.test(r.body.message)?'':'.'):'IVM could not be reached. Nothing was started.';

// ---- box on the Network page ------------------------------------------------
const box=()=>U.box(U.title('Tools')+'<div class="rows">'+Object.entries(TOOL).map(([k,t])=>U.brow('data-ntool="'+k+'"',k==='mtu'?'trend':k==='route'?'network':'refresh',t[0],t[1])).join('')+'</div>');

// ---- one dialog per tool ----------------------------------------------------
const form=k=>'<form id="ntform" data-k="'+k+'" autocomplete="off" novalidate><p class="small">'+TOOL[k][1]+'</p><div class="fl"><span class="lab">Measure from</span><select name="src"><option value="">Mother server</option></select></div>'
  +'<label class="fl"><span class="lab">Destination</span><input name="target" spellcheck="false" autocapitalize="off" autocorrect="off" inputmode="url" maxlength="253" data-examples="example.com" aria-describedby="ntErr"><small class="ferr" id="ntErr" role="alert"></small></label>'
  +'<button class="btn primary wide" type="submit">'+TOOL[k][2]+'</button></form><div id="ntOut" aria-live="polite"></div>';
async function open(k){
  run++;IVMApp.show(TOOL[k][0],form(k));const f=by('ntform'),sync=window.IVMPop?.select(f.elements.src,'Measure from');
  document.dispatchEvent(new CustomEvent('ivm-examples'));if(k==='routes')list();
  const r=await api('GET','api/v1/tools').catch(()=>null);if(r?.status!==200||!f.isConnected)return;sources=r.body.sources;
  f.elements.src.innerHTML=sources.map(s=>'<option value="'+(s.id??'')+'"'+(s.ok?'':' disabled data-sub="'+esc(s.why.replace(/^./,c=>c.toUpperCase()))+'"')+'>'+esc(s.name)+'</option>').join('');sync?.();
}
async function submit(f){
  const k=f.dataset.k,target=f.elements.target.value.trim(),source=f.elements.src.value?+f.elements.src.value:null,e=by('ntErr'),b=f.querySelector('[type=submit]');e.textContent='';
  if(!target){e.textContent='Enter an IP address or a domain.';return}
  b.disabled=true;
  if(k==='routes'){const r=await api('POST','api/v1/routes',{target,source}).catch(()=>null);b.disabled=false;if(r?.status===201){f.elements.target.value='';list()}else e.textContent=say(r);return}
  const my=++run,r=await api('POST','api/v1/tools',{source,run:{tool:k,target}}).catch(()=>null);
  if(my!==run||!f.isConnected)return;if(r?.status!==202){b.disabled=false;e.textContent=say(r);return}
  const id=r.body.id,from=sources.find(s=>s.id===source)?.name||'Mother server',out=by('ntOut'),t0=Date.now();
  out.innerHTML='<div class="ntwait"><b>Measuring from '+esc(from)+'</b><small id="ntT"></small>'+U.btn('data-ntstop="'+id+'"','Stop')+'</div>';
  const n=source!=null;
  while(my===run&&out.isConnected){
    by('ntT').textContent=Math.round((Date.now()-t0)/1000)+' s'+(n?' · the node starts with its next contact':k==='mtu'?' · usually under 30 s':' · usually under a minute');
    await nap(1000);if(document.hidden)continue;const v=await api('GET','api/v1/tools/'+id).catch(()=>null);if(my!==run||!out.isConnected)return;
    if(v?.status===200&&!['queued','running'].includes(v.body.state)){out.innerHTML=v.body.report?report(v.body.report,from):'<div class="notice"><span class="mark">'+ic('info')+'</span><span class="grow"><b>No result</b><small>'+esc(v.body.state==='cancelled'?'You stopped this measurement.':v.body.error||'The measurement did not finish.')+'</small></span></div>';break}
    if(v?.status===404){out.innerHTML='<p class="small">This measurement no longer exists.</p>';break}}
  if(my===run){b.disabled=false;b.textContent='Measure again'}
}
const TONE={good:['check','mint'],warning:['warn','warn'],bad:['warn','bad'],unknown:['info','muted']};
const li=a=>a.map(t=>'<li>'+esc(t)+'</li>').join('');
function report(r,from){const t=TONE[r.verdict]||TONE.unknown;
  return '<div class="ntres"><section class="card mstatecard '+t[1]+'"><span class="mark">'+ic(t[0])+'</span><div class="grow"><b>'+esc(r.summary)+'</b><small>From '+esc(from)+'</small></div></section>'
    +(r.measured.length?U.stats(r.measured.map(([k,v])=>[esc(k),esc(v)])):'')
    +(r.estimated.length?'<h3>Estimated</h3>'+U.stats(r.estimated.map(([k,v])=>[esc(k),esc(v)])):'')
    +(r.rows.length?hops(r):'')
    +(r.notes.length||r.missing.length?'<details class="ivm-more"><summary>What this does and does not show</summary><ul class="ntnotes">'+li(r.notes)+li(r.missing.map(m=>'Not measured: '+m))+'</ul></details>':'')+'</div>'}
// One line per step: number, router, and its other values in words.
const hops=r=>'<ol class="nthops">'+r.rows.map(x=>'<li><i>'+esc(x[0])+'</i><b>'+esc(x[1]||'—')+'</b><small>'+x.slice(2).map((v,i)=>v&&v!=='—'?esc(r.head[i+2]+' '+v):'').filter(Boolean).join(' · ')+'</small></li>').join('')+'</ol>';

// ---- followed routes --------------------------------------------------------
const WORD={first:'First route seen',changed:'Route changed',alternate:'Parallel path, balanced traffic',address:'Destination address changed'};
const path=h=>h.map((a,i)=>'<li><i>'+(i+1)+'</i><b>'+(a.length?a.map(esc).join('<br>'):'No answer')+'</b></li>').join('');
async function list(){
  const r=await api('GET','api/v1/routes').catch(()=>null),o=by('ntOut');if(!o||by('ntform')?.dataset.k!=='routes')return;
  if(r?.status!==200){o.innerHTML='<p class="small">The routes could not be loaded.</p>';return}watches=r.body.routes;
  o.innerHTML=watches.length?'<h3>Followed routes</h3><div class="rows">'+watches.map(w=>{const c=w.routes.find(x=>x.kind==='changed');
    return U.brow('data-ntwatch="'+w.id+'"','',esc(w.target),'From '+esc(w.source_name||'Mother server')+' · '+(w.last_ms?'checked '+ago(w.last_ms):'waiting for the first check'),U.chip(w.last_error?'Not checked':w.unconfirmed?'Confirming':c?'Changed '+ago(c.first_ms):w.routes.length?'Stable':'Waiting',w.last_error||w.unconfirmed?'warn':'muted'))}).join('')+'</div>':'<p class="small">No route is followed yet.</p>';
}
function watch(id){const w=watches.find(x=>x.id===id);if(!w)return;run++;
  IVMApp.show(esc(w.target),'<p class="small">From '+esc(w.source_name||'Mother server')+' · checked every 30 minutes'+(w.last_ms?', last '+ago(w.last_ms):'')+'</p>'
    +(w.last_error?'<p class="small warnline">The last check gave no route: '+esc(w.last_error)+'</p>':'')+(w.unconfirmed?'<p class="small">The last check saw a different route. It counts as a change once a second check confirms it.</p>':'')
    +(w.routes.length?w.routes.map((r,i)=>'<details class="ivm-more ntroute"'+(i?'':' open')+'><summary>'+esc(WORD[r.kind]||r.kind)+'<small>'+esc(U.time(r.first_ms,true,true))+' · seen '+r.seen+' time'+(r.seen===1?'':'s')+'</small></summary>'+(r.change?'<p class="small">'+esc(r.change)+'</p>':'')+'<ol class="nthops">'+path(r.hops)+'</ol>'+(r.reached?'':'<p class="small">The destination itself did not answer these probes. That alone is not an outage.</p>')+'</details>').join(''):'<p class="small">The first check has not finished yet.</p>')
    +'<p class="small">Different routers are normal: networks reroute and balance traffic. A silent router is not a fault while the destination answers.</p><p class="ferr" id="ntErrW" role="alert"></p><div class="flex mdelbtns">'+U.btn('data-ntcheck="'+id+'"','Check now','refresh')+U.btn('data-ntdel="'+id+'"','Stop following','trash','danger')+'</div>')}

// ---- gateway and link of one server (Server page, node page) -----------------
async function network(){if(!wait&&Date.now()-netAt>25000)wait=api('GET','api/v1/network').then(r=>{if(r.status===200){net=r.body.sources;netAt=Date.now()}}).catch(()=>{}).finally(()=>{wait=null});await wait;return net}
const GATE={answers:g=>'Answers'+(g.ms!=null?' · '+(g.ms<1?'<1':Math.round(g.ms))+' ms':''),silent:()=>'Does not answer ping',gone:()=>'<span class="bad">Unreachable</span>',no_route:()=>'No default route',unknown:()=>'Not measured'};
const mb=v=>v>=1000?(v/1000).toFixed(v%1000?1:0)+' Gbps':(v<10?+v.toFixed(1):Math.round(v))+' Mbps';
function rowsOf(id){const s=(net||[]).find(x=>x.id===id);if(!s)return [];const g=s.gateway,l=s.link||{};
  return [['Gateway',g?(GATE[g.state]||GATE.unknown)(g):'Not measured'],
    ['Link use',l.limit_mbps==null?'<button type="button" class="mini" data-ntlink="'+(id??'')+'">Enter link speed</button>':(l.used_pct!=null?l.used_pct+'% · '+mb(l.free_mbps)+' free':'Not measured')+' <button type="button" class="mini" data-ntlink="'+(id??'')+'" aria-label="Link speed '+mb(l.limit_mbps)+', change">of '+mb(l.limit_mbps)+'</button>']]}
function link(id){const s=(net||[]).find(x=>x.id===id),l=s?.link||{},own=l.limit_from==='operator';
  IVMApp.show('Link speed','<form id="ntlink" data-id="'+(id??'')+'" novalidate><p>The speed your provider gives '+esc(s?.name||'this server')+'. IVM uses it to show how full the link is and to warn before it is full. It never guesses this value.</p><label class="fl"><span class="lab">Speed in Mbps</span><input name="mbps" inputmode="decimal" maxlength="9" value="'+(own?l.limit_mbps:'')+'" aria-describedby="ntErrL"><small class="ferr" id="ntErrL" role="alert"></small></label>'
    +(l.limit_from==='interface'?'<p class="small">The network card reports '+mb(l.limit_mbps)+'. The provider may allow less.</p>':'')+'<div class="flex nbtns">'+(own?U.btn('data-ntlinkdel','Remove'):'')+'<button class="btn primary grow" type="submit">Save</button></div></form>')}
async function saveLink(f,mbps){const id=f.dataset.id?+f.dataset.id:null,r=await api('PUT','api/v1/network/link',{source:id,mbps}).catch(()=>null);
  if(r?.status===200){netAt=0;by('sheet').close();IVMApp.toast(mbps==null?'Link speed removed':'Link speed saved');await network();document.dispatchEvent(new CustomEvent('ivm-network'))}else by('ntErrL').textContent=say(r)}

document.addEventListener('submit',e=>{const f=e.target;if(f.id==='ntform'){e.preventDefault();submit(f)}
  if(f.id==='ntlink'){e.preventDefault();const v=+f.elements.mbps.value.trim().replace(',','.');if(!(v>=1&&v<=400000)){by('ntErrL').textContent='Enter a number from 1 to 400000.';return}saveLink(f,v)}});
document.addEventListener('click',async e=>{const q=s=>e.target.closest('['+s+']');let b;
  if((b=q('data-ntool')))return open(b.dataset.ntool);
  if((b=q('data-ntstop'))){b.disabled=true;return api('POST','api/v1/tools/'+b.dataset.ntstop+'/cancel').catch(()=>{})}
  if((b=q('data-ntwatch')))return watch(+b.dataset.ntwatch);
  if((b=q('data-ntlinkdel')))return saveLink(by('ntlink'),null);
  if((b=q('data-ntlink'))){e.preventDefault();return link(b.dataset.ntlink?+b.dataset.ntlink:null)}
  if((b=q('data-ntcheck'))){b.disabled=true;const r=await api('POST','api/v1/routes/'+b.dataset.ntcheck+'/check').catch(()=>null);if(r?.status<300){IVMApp.toast('Check started. The result appears here in about a minute.');open('routes')}else{b.disabled=false;by('ntErrW').textContent=say(r)}return}
  if((b=q('data-ntdel'))){if(!b.dataset.sure){b.dataset.sure='1';b.textContent='Delete its history';by('ntErrW').textContent='This stops the checks and deletes the stored routes.';return}
    const r=await api('DELETE','api/v1/routes/'+b.dataset.ntdel).catch(()=>null);if(r?.status===200){IVMApp.toast('Route no longer followed');open('routes')}else by('ntErrW').textContent=say(r)}
});
window.IVMTools={box,network,rows:rowsOf};
})();
