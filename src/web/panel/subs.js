"use strict";
// Subscriptions: configurations tested through each connection to an
// automatic (or chosen) connectivity-check destination. Subscription URLs
// and configuration secrets are never returned by the API.
(()=>{
const by=id=>document.getElementById(id);
const esc=x=>String(x??'').replace(/[&<>"']/g,c=>({'&':'&amp;','<':'&lt;','>':'&gt;','"':'&quot;',"'":'&#39;'}[c]));
const ago=ms=>{if(!ms)return 'never';const s=Math.max(0,Math.round((Date.now()-ms)/1000));return s<60?s+' s ago':s<3600?Math.round(s/60)+' min ago':s<172800?Math.round(s/3600)+' h ago':Math.round(s/86400)+' d ago'};
const pct=v=>v==null?'—':v.toFixed(v>=99.95||v<10?1:0)+'%';
const flag=cc=>cc&&/^[A-Z]{2}$/.test(cc)?String.fromCodePoint(...[...cc].map(c=>0x1F1A5+c.charCodeAt(0))):'';
// Outcome → [class, label, group]
function status(h,paused,testing){
  if(testing)return ['','Testing…','testing'];
  if(paused)return ['unknown','Paused','paused'];
  const o=h?.last_outcome,r=(h?.last_reason||'').toLowerCase();
  if(!o||o==='waiting')return ['unknown','Waiting for first test','waiting'];
  if(o==='verified')return h.latency_ms>1500?['','Working · slow','degraded']:['isok','Working','working'];
  if(o==='unsupported')return ['unknown','Unsupported configuration','unsupported'];
  if(r.includes('timeout')||r.includes('timed out'))return ['isbad','Timeout','failed'];
  if(r.includes('tls')||r.includes('certificate'))return ['isbad','TLS failed','failed'];
  if(o==='handshake_failed')return ['isbad','Authentication failed','failed'];
  if(o==='resolve_failed'||o==='transport_failed')return ['isbad','Connection failed','failed'];
  if(o==='traffic_failed')return ['isbad','No traffic through the connection','failed'];
  return ['unknown','Inconclusive','degraded'];
}
const pill=([c,l])=>`<span class="pill ${c}"><i class="dot ${c==='isok'?'go':''}"></i>${esc(l)}</span>`;
let notice='',csrf='',data=null,timer=0,busy=false,adding=false,destOpen=false,open=null;
const testing=new Set();
const filt={q:'',sub:'',proto:'',cc:'',st:'',sort:'default'};
async function token(){if(csrf)return csrf;const r=await fetch('api/v1/session',{credentials:'same-origin',cache:'no-store'});if(r.status===401){document.dispatchEvent(new CustomEvent('ivm-session-expired'));throw new Error('signed out')}csrf=(await r.json()).csrf||'';return csrf}
async function api(method,path,body){
  const h={'Accept':'application/json'};
  if(method!=='GET'){h['X-CSRF-Token']=await token();h['Content-Type']='application/json'}
  const r=await fetch(path,{method,headers:h,credentials:'same-origin',cache:'no-store',body:body?JSON.stringify(body):undefined});
  if(r.status===401){document.dispatchEvent(new CustomEvent('ivm-session-expired'));throw new Error('signed out')}
  let j={};try{j=await r.json()}catch{}
  return {status:r.status,body:j};
}
function rows(){
  if(!data)return [];
  const out=[];
  for(const x of data.subscriptions)for(const c of x.configs){if(c.config.removed_ms!=null)continue;
    const cfg=c.config,paused=!x.subscription.enabled,st=status(c.health,paused,testing.has(cfg.id));
    out.push({cfg,h:c.health,sub:x.subscription,st,proto:(cfg.label.match(/^[A-Za-z0-9]+/)||[''])[0]})}
  return out;
}
function protoOf(r){const f=(data.families||[]).find(f=>f.id===r.cfg.family);return f?f.label:r.cfg.family}
function shown(){
  let v=rows().filter(r=>(!filt.q||(r.cfg.label+' '+r.sub.name).toLowerCase().includes(filt.q))&&(!filt.sub||String(r.sub.id)===filt.sub)&&(!filt.proto||r.cfg.family===filt.proto)&&(!filt.cc||r.cfg.country===filt.cc)&&(!filt.st||r.st[2]===filt.st));
  const lat=r=>r.h?.latency_ms??Infinity;
  if(filt.sort==='fast')v.sort((a,b)=>lat(a)-lat(b));
  if(filt.sort==='slow')v.sort((a,b)=>(b.h?.latency_ms??-1)-(a.h?.latency_ms??-1));
  if(filt.sort==='failed')v.sort((a,b)=>(a.st[2]==='failed'?0:1)-(b.st[2]==='failed'?0:1));
  return v;
}
function kpis(all){
  const n=g=>all.filter(r=>r.st[2]===g).length,l=all.map(r=>r.h?.latency_ms).filter(x=>x!=null&&all.length);
  const k=(t,v)=>`<div class="kpi"><small>${t}</small><b>${v}</b></div>`;
  return `<div class="kpis">${k('Configurations',all.length)}${k('Working',n('working'))}${k('Failed',n('failed'))}${k('Degraded',n('degraded'))}${k('Waiting',n('waiting')+n('testing'))}${k('Unsupported',n('unsupported'))}${k('Average latency',l.length?Math.round(l.reduce((a,b)=>a+b,0)/l.length)+' ms':'—')}</div>`;
}
function destLine(){
  const d=data.destination,m=data.destination_mode,pre=(data.destination_presets||[]).find(p=>p.id===m);
  const label=m==='automatic'?'Automatic':pre?pre.label:'Custom';
  return `<div class="between destline"><span><span class="dim">Test destination:</span> <b>${esc(label)}</b>${m==='custom'?` <small class="dim">${esc(d.url)}</small>`:''}</span><button class="link" data-sact="dest">${destOpen?'Close':'Change destination'}</button></div>
  ${destOpen?`<form id="dform" class="ivm-form" novalidate>
    <fieldset><legend>Destination</legend>
    <label class="inline"><input type="radio" name="mode" value="auto" ${m==='automatic'?'checked':''}> Automatic (default)</label>
    ${(data.destination_presets||[]).slice(1).map(p=>`<label class="inline"><input type="radio" name="mode" value="${esc(p.id)}" ${m===p.id?'checked':''}> ${esc(p.label)}</label>`).join('')}
    <label class="inline"><input type="radio" name="mode" value="custom" ${m==='custom'?'checked':''}> Custom HTTPS URL</label></fieldset>
    <div data-custom ${m==='custom'?'':'hidden'}><label>HTTPS URL<input name="url" inputmode="url" spellcheck="false" autocapitalize="off" value="${m==='custom'?esc(d.url):''}" placeholder="https://check.example.com/ivm"></label>
    <details class="ivm-more"><summary>Response validation</summary><label>Expected status<input name="status" inputmode="numeric" value="${m==='custom'?d.expect_status:200}"></label><label>Expected text (optional)<input name="marker" value="${m==='custom'?esc(d.marker||''):''}"></label><label class="inline"><input type="checkbox" name="echo" ${m==='custom'&&d.echo_nonce?'checked':''}> Echoes the <code>ivm-test</code> value</label></details></div>
    <p class="note">Each test sends one small HTTPS request through the configuration to this destination, so the destination sees the configuration’s exit IP. Nothing else is sent: no subscription URL, credential or configuration data.</p>
    <div class="controls"><button class="primary" type="submit">Save</button>${m!=='automatic'?'<button type="button" class="secondary" data-sact="cleardest">Restore default</button>':''}</div></form>`:''}`;
}
function cfgCard(r){
  const h=r.h||{},c=r.cfg,isOpen=open===c.id;
  return `<div class="ccard" data-cid="${esc(c.id)}"><button class="crow" data-sact="open"><span class="grow"><b class="ell">${flag(c.country)?flag(c.country)+' ':''}${esc(c.label)}</b><small>${esc(protoOf(r))} · ${esc(c.transport)} · ${esc(r.sub.name)}</small></span><span class="cright">${pill(r.st)}<b>${h.latency_ms==null?'—':Math.round(h.latency_ms)+' ms'}</b></span></button>
  ${isOpen?`<div class="cdetail"><dl class="ivm-kv"><dt>Last success</dt><dd>${ago(h.last_success_ms)}</dd><dt>Availability (24 h)</dt><dd>${pct(h.availability_pct)} <small>coverage ${pct(h.coverage_pct)}</small></dd>${h.failed_stage?`<dt>Failure</dt><dd>stage ${h.failed_stage}: ${esc(h.last_reason||'')}</dd>`:''}${h.last_recovery_ms?`<dt>Recovered</dt><dd>${ago(h.last_recovery_ms)}</dd>`:''}${h.cert_unverified?'<dt>Note</dt><dd class="ivm-warn">This configuration does not verify the server certificate.</dd>':''}<dt>Test destination</dt><dd>${esc(data.destination.url)}</dd></dl><div class="controls"><button class="secondary" data-sact="test">Test now</button></div></div>`:''}</div>`;
}
function sources(){
  return data.subscriptions.map(x=>{const s=x.subscription;
    return `<div class="mrow" data-sid="${s.id}"><div class="grow"><b class="ell">${esc(s.name)}</b><small>${esc(s.host_hint||'pasted')} · ${x.configs.filter(c=>c.config.removed_ms==null).length} configurations · refreshed ${ago(s.last_ok_ms)}${s.parse_issues?` · ${s.parse_issues} unparsed`:''}</small>${s.last_error?`<small class="ivm-warn">${esc(s.last_error)}</small>`:''}</div><div class="mright">${s.enabled?(s.last_error?pill(['isbad','Refresh failing']):pill(['isok','Active'])):pill(['unknown','Paused'])}<span class="controls"><button class="secondary" data-sact="refresh">Refresh</button><button class="secondary" data-sact="${s.enabled?'disable':'enable'}">${s.enabled?'Pause':'Resume'}</button><button class="secondary" data-sact="remove">Remove</button></span></div></div>`}).join('');
}
function addForm(){
  return `<section class="card full"><h2>Add Subscription</h2><form id="sform" class="ivm-form" autocomplete="off" novalidate>
    <fieldset><legend>Source</legend><label class="inline"><input type="radio" name="src" value="url" checked> Subscription URL</label><label class="inline"><input type="radio" name="src" value="paste"> Paste configurations</label></fieldset>
    <label data-src="url">Subscription URL<input name="url" type="password" spellcheck="false" placeholder="https://…" autocomplete="off"><small>Stored encrypted; never shown again or logged.</small></label>
    <label data-src="paste" hidden>Configurations<textarea name="content" rows="5" spellcheck="false" autocomplete="off" placeholder="vless://… (one per line), sing-box / Xray JSON, Clash YAML or WireGuard .conf"></textarea></label>
    <label>Name (optional)<input name="name" maxlength="48"></label>
    <details class="ivm-more"><summary>Advanced settings</summary>
      <label data-src="url">Refresh subscription<select name="interval_s"><option value="900">Every 15 minutes</option><option value="3600" selected>Every hour</option><option value="21600">Every 6 hours</option></select></label>
      <label>Test each configuration<select name="test_interval_s"><option value="300">Every 5 minutes</option><option value="900" selected>Every 15 minutes</option><option value="3600">Every hour</option></select></label>
    </details>
    <div class="controls"><button class="primary" type="submit">Add Subscription</button><button type="button" class="link" data-sact="cancel">Cancel</button></div>
  </form><div id="sresult" role="status" aria-live="polite"></div></section>`;
}
function opts(list,cur){return list.map(([v,l])=>`<option value="${esc(v)}" ${String(cur)===String(v)?'selected':''}>${esc(l)}</option>`).join('')}
let pending=false;
// A redraw while the operator types in a form would discard the input.
function draw(force){
  const el=by('subsView');if(!el)return;
  if(!force&&document.activeElement?.closest('#subsView form')){pending=true;return}
  pending=false;
  if(!data){el.innerHTML='<h1>Subscriptions</h1><section class="card full"><p class="note">Loading…</p></section>';return}
  const all=rows(),list=shown();
  const head=`<div class="between pagehead"><h1>Subscriptions</h1><div class="controls"><button class="primary" data-sact="add">+ Add Subscription</button>${all.length?'<button class="secondary" data-sact="testall">Test All</button>':''}</div></div>`;
  if(!data.subscriptions.length){el.innerHTML=head+(adding?addForm():notice)+`<section class="card full empty"><h2>No subscription yet</h2><p class="note">Add a subscription URL or paste configurations. IVM tests each one automatically through the connection and shows which work.</p>${destLine()}</section>`;return}
  const protos=[...new Set(all.map(r=>r.cfg.family))].map(f=>[f,protoOf({cfg:{family:f}})]),ccs=[...new Set(all.map(r=>r.cfg.country).filter(Boolean))];
  const filters=`<div class="filters"><input type="search" name="q" placeholder="Search" value="${esc(filt.q)}" aria-label="Search configurations">
    <select name="sub" aria-label="Subscription"><option value="">All subscriptions</option>${opts(data.subscriptions.map(x=>[x.subscription.id,x.subscription.name]),filt.sub)}</select>
    <select name="proto" aria-label="Protocol"><option value="">All protocols</option>${opts(protos,filt.proto)}</select>
    ${ccs.length?`<select name="cc" aria-label="Country"><option value="">All countries</option>${opts(ccs.map(c=>[c,flag(c)+' '+c]),filt.cc)}</select>`:''}
    <select name="st" aria-label="Status"><option value="">All states</option>${opts([['working','Working'],['failed','Failed'],['degraded','Degraded'],['waiting','Waiting'],['unsupported','Unsupported'],['paused','Paused']],filt.st)}</select>
    <select name="sort" aria-label="Sort">${opts([['default','Default order'],['fast','Fastest first'],['slow','Slowest first'],['failed','Failed first']],filt.sort)}</select></div>`;
  const y=window.scrollY;
  el.innerHTML=head+(adding?addForm():notice)+`<section class="card full">${kpis(all)}${destLine()}</section>
  <section class="card full"><div class="between cardHead"><h2>Configurations</h2><span class="dim">${list.length} of ${all.length}</span></div>${filters}<div class="clist">${list.map(cfgCard).join('')||'<p class="note">No configuration matches.</p>'}</div>
  ${!data.engine.installed?'<p class="note ivm-warn">The test engine is not installed, so VLESS, VMess, Trojan, Shadowsocks, SOCKS5 and HTTP configurations cannot be tested.</p>':''}</section>
  <section class="card full"><h2>Sources</h2><div class="mlist">${sources()}</div></section>`;
  if(Math.abs(window.scrollY-y)>2)window.scrollTo(0,y);
}
async function refresh(){
  clearTimeout(timer);if(!by('subsView'))return;
  try{const r=await api('GET','api/v1/subscriptions');if(r.status===200){data=r.body;if(!document.activeElement?.closest('#subsView .filters'))draw()}}catch{}
  timer=setTimeout(refresh,20000);
}
async function testOne(id){testing.add(id);draw();try{await api('POST',`api/v1/configs/${encodeURIComponent(id)}/test`)}finally{testing.delete(id)}}
async function testAll(){
  if(busy)return;busy=true;const ids=shown().filter(r=>r.sub.enabled&&r.st[2]!=='unsupported').map(r=>r.cfg.id);
  let i=0;const worker=async()=>{while(i<ids.length){const id=ids[i++];await testOne(id)}};
  try{await Promise.all([worker(),worker(),worker()])}finally{busy=false;refresh()}
}
document.addEventListener('input',e=>{const f=e.target.closest('#subsView .filters');if(!f)return;filt[e.target.name]=e.target.name==='q'?e.target.value.trim().toLowerCase():e.target.value;
  const p=e.target.selectionStart;draw();const n=by('subsView').querySelector(`.filters [name=${e.target.name}]`);if(n){n.focus();if(p!=null&&n.setSelectionRange)n.setSelectionRange(p,p)}});
document.addEventListener('change',e=>{
  if(e.target.name==='src'&&e.target.form?.id==='sform')for(const el of e.target.form.querySelectorAll('[data-src]'))el.hidden=el.dataset.src!==e.target.form.src.value;
  if(e.target.name==='mode'&&e.target.form?.id==='dform')e.target.form.querySelector('[data-custom]').hidden=e.target.value!=='custom';
});
document.addEventListener('submit',async e=>{
  if(e.target.id==='sform'){
    e.preventDefault();if(busy)return;busy=true;const f=e.target,b=f.querySelector('button[type=submit]');b.disabled=true;
    by('sresult').innerHTML='<p class="note">Fetching and reading the subscription…</p>';
    try{
      const paste=f.src.value==='paste';
      const r=await api('POST','api/v1/subscriptions',{url:paste?'':f.url.value.trim(),content:paste?f.content.value:null,name:f.name.value.trim()||null,interval_s:+f.interval_s.value,test_interval_s:+f.test_interval_s.value,approve:true});
      if(r.status===201){const x=r.body;notice=`<p class="note" id="sresult" role="status"><span class="pill isok"><i class="dot go"></i>Added</span> ${x.configs} configuration(s) (${esc(x.format)})${x.duplicates?`, ${x.duplicates} duplicate(s) merged`:''}${x.issues?.length?`, ${x.issues.length} line(s) could not be parsed`:''}. Testing now…</p>`;adding=false;busy=false;document.activeElement?.blur();await refresh();draw(true);testAll();return}
      by('sresult').innerHTML=`<p class="note ivm-warn">${esc(r.body.message||r.body.error||'Not added.')}</p>`;
    }catch(err){by('sresult').innerHTML=`<p class="note ivm-warn">${esc(err.message)}</p>`}finally{busy=false;b.disabled=false}
  }else if(e.target.id==='dform'){
    e.preventDefault();const f=e.target,m=f.mode.value;let r;
    if(m==='auto')r=await api('DELETE','api/v1/settings/test-destination');
    else if(m==='custom')r=await api('POST','api/v1/settings/test-destination',{url:f.url.value.trim(),expect_status:+f.status.value||200,marker:f.marker.value.trim()||null,echo_nonce:f.echo.checked,approve:true});
    else r=await api('POST','api/v1/settings/test-destination',{preset:m,approve:true});
    if(r.status!==200){f.insertAdjacentHTML('beforeend',`<p class="note ivm-warn">${esc(r.body.message||r.body.error)}</p>`);return}
    destOpen=false;document.activeElement?.blur();refresh();
  }
});
document.addEventListener('click',async e=>{
  const b=e.target.closest('[data-sact]');if(!b||!b.closest('#subsView'))return;const act=b.dataset.sact;
  if(act==='add'){adding=true;notice='';draw(true);by('sform')?.url?.focus();return}
  if(act==='cancel'){adding=false;draw(true);return}
  if(act==='dest'){destOpen=!destOpen;draw(true);return}
  if(act==='testall')return testAll();
  if(act==='cleardest'){await api('DELETE','api/v1/settings/test-destination');destOpen=false;b.blur();return refresh()}
  const cid=b.closest('[data-cid]')?.dataset.cid;
  if(act==='open'){open=open===cid?null:cid;draw(true);return}
  if(act==='test'&&cid){await testOne(cid);return refresh()}
  const id=b.closest('[data-sid]')?.dataset.sid;if(!id)return;
  if(act==='remove'){if(!confirm('Remove this subscription and its test history from IVM?'))return;await api('DELETE','api/v1/subscriptions/'+encodeURIComponent(id))}
  else if(act==='refresh'){b.disabled=true;const r=await api('POST',`api/v1/subscriptions/${encodeURIComponent(id)}/refresh`);if(r.status!==200)alert(r.body.message||'Refresh failed.')}
  else await api('POST',`api/v1/subscriptions/${encodeURIComponent(id)}/${act}`);
  refresh();
});
document.addEventListener('focusout',()=>setTimeout(()=>{if(pending&&!document.activeElement?.closest('#subsView form'))draw()},0));
document.addEventListener('ivm-render',e=>{if(e.detail!=='subs'){clearTimeout(timer);return}adding=false;destOpen=false;draw();refresh()});
// The dashboard may render this page before this script loads.
if(by('subsView')){draw();refresh()}
})();
