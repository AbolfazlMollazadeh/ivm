"use strict";
// Subscriptions: URL-only onboarding, the approved test destination, and
// per-configuration health. Views show anonymized labels only.
(()=>{
const by=id=>document.getElementById(id);
const esc=x=>String(x??'').replace(/[&<>"']/g,c=>({'&':'&amp;','<':'&lt;','>':'&gt;','"':'&quot;',"'":'&#39;'}[c]));
const ago=ms=>{if(!ms)return 'never';const s=Math.max(0,Math.round((Date.now()-ms)/1000));return s<60?s+' s ago':s<3600?Math.round(s/60)+' min ago':s<172800?Math.round(s/3600)+' h ago':Math.round(s/86400)+' d ago'};
const pct=v=>v==null?'—':v.toFixed(v>=99.95||v<10?1:0)+'%';
const OUT={verified:['isok','Verified'],handshake_failed:['isbad','Handshake failed'],traffic_failed:['isbad','Traffic failed'],transport_failed:['isbad','Transport failed'],resolve_failed:['isbad','Resolve failed'],unsupported:['unknown','Unsupported'],inconclusive:['unknown','Inconclusive'],waiting:['unknown','Waiting']};
let csrf='',data=null,timer=0,busy=false;
async function token(){if(csrf)return csrf;const r=await fetch('/api/v1/session',{credentials:'same-origin',cache:'no-store'});if(r.status===401){document.dispatchEvent(new CustomEvent('ivm-session-expired'));throw new Error('signed out')}csrf=(await r.json()).csrf||'';return csrf}
async function api(method,path,body){
  const h={'Accept':'application/json'};
  if(method!=='GET'){h['X-CSRF-Token']=await token();h['Content-Type']='application/json'}
  const r=await fetch(path,{method,headers:h,credentials:'same-origin',cache:'no-store',body:body?JSON.stringify(body):undefined});
  if(r.status===401){document.dispatchEvent(new CustomEvent('ivm-session-expired'));throw new Error('signed out')}
  let j={};try{j=await r.json()}catch{}
  return {status:r.status,body:j};
}
function pill(o){const [c,l]=OUT[o]||['unknown','Not tested yet'];return `<span class="pill ${c}"><i class="dot ${c==='isok'?'go':''}"></i>${l}</span>`}

function renderDest(){
  const el=by('subsDest');if(!el||!data)return;
  const d=data.destination;
  el.innerHTML=`<h2>Test destination</h2>
  <p class="note">Traffic tests send one small HTTPS request through each configuration to a destination you control. ${d?'':'<b>No destination is approved yet, so tests are waiting.</b>'}</p>
  ${d?`<dl class="ivm-kv"><dt>Address</dt><dd>${esc(d.url)}</dd><dt>Expected</dt><dd>HTTP ${d.expect_status}${d.marker?' · contains “'+esc(d.marker)+'”':''}${d.echo_nonce?' · echoes the test nonce':''}</dd></dl>`:''}
  <form id="dform" class="ivm-form" novalidate>
    <label>HTTPS address you control<input name="url" inputmode="url" spellcheck="false" value="${esc(d?.url||'')}" placeholder="https://check.example.com/ivm"></label>
    <label>Expected status<input name="status" inputmode="numeric" value="${d?.expect_status||200}"></label>
    <label>Expected text in the response (optional)<input name="marker" value="${esc(d?.marker||'')}"></label>
    <label class="inline"><input type="checkbox" name="echo" ${d?.echo_nonce?'checked':''}> The destination echoes the <code>ivm-test</code> value</label>
    <div class="controls"><button class="primary" type="submit">${d?'Update destination':'Approve destination'}</button>${d?'<button type="button" data-sact="cleardest">Remove</button>':''}</div>
  </form>
  <p class="note">Engine: ${esc(data.engine.name)} ${data.engine.installed?'installed':'<b>not installed</b> (VLESS, VMess, Trojan, Shadowsocks, SOCKS5 and HTTP tests are unavailable)'} · Hysteria2 and TUIC use IVM's own clients · WireGuard uses a built-in userspace tunnel (boringtun + smoltcp).</p>`;
}

function renderList(){
  const el=by('subsList');if(!el)return;
  if(!data){el.innerHTML='<h2>Configurations</h2><p class="note">Loading…</p>';return}
  if(!data.subscriptions.length){el.innerHTML='<h2>Configurations</h2><p class="note">No subscription yet. Add one below with just its URL.</p>';return}
  el.innerHTML='<h2>Configurations</h2>'+data.subscriptions.map(x=>{
    const s=x.subscription;
    const head=`<div class="between"><div><b>${esc(s.name)}</b> <small class="dim">${esc(s.host_hint)} · ${s.last_format||'—'} · refreshed ${ago(s.last_ok_ms)}${s.parse_issues?` · ${s.parse_issues} unparsed line(s)`:''}${s.duplicates?` · ${s.duplicates} duplicate(s)`:''}</small></div><span class="pill ${s.enabled?(s.last_error?'':'isok'):'unknown'}"><i class="dot ${s.enabled&&!s.last_error?'go':''}"></i>${s.enabled?(s.last_error?'Refresh failing':'Active'):'Paused'}</span></div>`;
    const err=s.last_error?`<p class="note ivm-warn">${esc(s.last_error)} <span class="dim">(${ago(s.last_fetch_ms)}). The previous configurations are kept.</span></p>`:'';
    const rows=x.configs.map(c=>{const h=c.health,cfg=c.config;const removed=cfg.removed_ms!=null;
      return `<tr${removed?' class="dim"':''}><td><b>${esc(cfg.label)}</b><small>${esc(cfg.transport)}${removed?' · removed '+ago(cfg.removed_ms):''}${h.cert_unverified?' · <span class="ivm-warn">certificate not verified by this configuration</span>':''}</small></td>
      <td>${pill(h.last_outcome)}${h.failed_stage?`<small>stage ${h.failed_stage}: ${esc(h.last_reason||'')}</small>`:''}</td>
      <td>${h.latency_ms==null?'—':Math.round(h.latency_ms)+' ms'}</td><td>${pct(h.availability_pct)}<small>coverage ${pct(h.coverage_pct)}</small></td>
      <td>${ago(h.last_success_ms)}<small>${h.last_recovery_ms?'recovered '+ago(h.last_recovery_ms):''}</small></td>
      <td>${removed?'':`<button data-sact="test" data-cid="${esc(cfg.id)}">Test now</button>`}</td></tr>`}).join('');
    return `<article class="ivm-panel" data-sid="${s.id}">${head}${err}
      <div class="ivm-table"><table><thead><tr><th>Configuration</th><th>Last result</th><th>Latency</th><th>Availability (24 h)</th><th>Last success</th><th></th></tr></thead><tbody>${rows||'<tr><td colspan="6" class="note">No configurations.</td></tr>'}</tbody></table></div>
      <div class="controls"><button data-sact="refresh">Refresh now</button><button data-sact="${s.enabled?'disable':'enable'}">${s.enabled?'Pause':'Resume'}</button><button data-sact="remove">Remove</button></div></article>`}).join('');
}

function renderAdmin(){
  const el=by('subsAdmin');if(!el||el.dataset.ready)return;el.dataset.ready='1';
  el.innerHTML=`<h2>Add subscription</h2>
  <form id="sform" class="ivm-form" autocomplete="off" novalidate>
    <fieldset><legend>Source</legend><label class="inline"><input type="radio" name="src" value="url" checked> Subscription URL</label><label class="inline"><input type="radio" name="src" value="paste"> Paste configurations</label></fieldset>
    <label data-src="url">Subscription URL<input name="url" type="password" spellcheck="false" placeholder="https://…" autocomplete="off"><small>Stored encrypted. It is never shown again or written to logs.</small></label>
    <label data-src="paste" hidden>Configurations<textarea name="content" rows="6" spellcheck="false" autocomplete="off" placeholder="vless://…  (one per line), sing-box or Xray JSON, Clash / Mihomo YAML, or a WireGuard .conf"></textarea><small>Stored encrypted on this server. Formats are recognized automatically.</small></label>
    <label>Name (optional)<input name="name" maxlength="48"></label>
    <label data-src="url">Refresh<select name="interval_s"><option value="900">Every 15 minutes</option><option value="3600" selected>Every hour</option><option value="21600">Every 6 hours</option></select></label>
    <label>Test each configuration<select name="test_interval_s"><option value="300">Every 5 minutes</option><option value="900" selected>Every 15 minutes</option><option value="3600">Every hour</option></select></label>
    <div class="controls"><button class="primary" type="submit">Fetch &amp; Add</button></div>
  </form><div id="sresult" role="status" aria-live="polite"></div>`;
}

function showSrc(f){for(const el of f.querySelectorAll('[data-src]'))el.hidden=el.dataset.src!==f.src.value}
document.addEventListener('change',e=>{if(e.target.name==='src'&&e.target.form?.id==='sform')showSrc(e.target.form)});

async function refresh(){
  clearTimeout(timer);if(!by('subsList'))return;
  try{const r=await api('GET','/api/v1/subscriptions');if(r.status===200){data=r.body;renderDest();renderList()}}catch{}
  timer=setTimeout(refresh,20000);
}

document.addEventListener('submit',async e=>{
  if(e.target.id==='sform'){
    e.preventDefault();if(busy)return;busy=true;const f=e.target,b=f.querySelector('button[type=submit]');b.disabled=true;
    by('sresult').innerHTML='<p class="note">Fetching and checking the feed…</p>';
    try{
      const paste=f.src.value==='paste';
      const r=await api('POST','/api/v1/subscriptions',{url:paste?'':f.url.value.trim(),content:paste?f.content.value:null,name:f.name.value.trim()||null,interval_s:+f.interval_s.value,test_interval_s:+f.test_interval_s.value,approve:true});
      if(r.status===201){f.reset();showSrc(f);by('sresult').innerHTML=`<p class="note"><span class="pill isok"><i class="dot go"></i>Added</span> ${r.body.configs} configuration(s) (${esc(r.body.format)})${r.body.duplicates?`, ${r.body.duplicates} duplicate(s) merged`:''}${r.body.issues?.length?`, ${r.body.issues.length} line(s) could not be parsed`:''}.</p>`;refresh()}
      else by('sresult').innerHTML=`<p class="note ivm-warn">${esc(r.body.message||r.body.error||'Not added.')}</p>`;
    }catch(err){by('sresult').innerHTML=`<p class="note ivm-warn">${esc(err.message)}</p>`}finally{busy=false;b.disabled=false}
  }else if(e.target.id==='dform'){
    e.preventDefault();const f=e.target;
    const r=await api('POST','/api/v1/settings/test-destination',{url:f.url.value.trim(),expect_status:+f.status.value||200,marker:f.marker.value.trim()||null,echo_nonce:f.echo.checked,approve:true});
    if(r.status!==200)f.insertAdjacentHTML('beforeend',`<p class="note ivm-warn">${esc(r.body.message||r.body.error)}</p>`);else refresh();
  }
});
document.addEventListener('click',async e=>{
  const b=e.target.closest('[data-sact]');if(!b)return;const act=b.dataset.sact;
  if(act==='cleardest'){await api('DELETE','/api/v1/settings/test-destination');return refresh()}
  if(act==='test'){b.disabled=true;b.textContent='Testing…';const r=await api('POST',`/api/v1/configs/${encodeURIComponent(b.dataset.cid)}/test`);b.textContent=r.body.result?(OUT[r.body.result.outcome]||['','Done'])[1]:'Failed';setTimeout(refresh,400);return}
  const id=b.closest('[data-sid]')?.dataset.sid;if(!id)return;
  if(act==='remove'){if(!confirm('Remove this subscription and its test history from IVM?'))return;await api('DELETE','/api/v1/subscriptions/'+encodeURIComponent(id))}
  else if(act==='refresh'){b.disabled=true;const r=await api('POST',`/api/v1/subscriptions/${encodeURIComponent(id)}/refresh`);if(r.status!==200)alert(r.body.message||'Refresh failed.')}
  else await api('POST',`/api/v1/subscriptions/${encodeURIComponent(id)}/${act}`);
  refresh();
});
document.addEventListener('ivm-render',e=>{if(e.detail!=='subs'){clearTimeout(timer);return}renderAdmin();renderDest();renderList();refresh()});
})();
