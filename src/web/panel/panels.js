"use strict";
// VPN panel connections: one-screen Test & Connect, connection health with
// stale values and corrective actions, and the 13-entry compatibility
// catalog. Credentials are sent once over the authenticated session and
// never shown again; the API never returns them.
(()=>{
const by=id=>document.getElementById(id);
const esc=x=>String(x??'').replace(/[&<>"']/g,c=>({'&':'&amp;','<':'&lt;','>':'&gt;','"':'&quot;',"'":'&#39;'}[c]));
const fmt=n=>n==null?'—':Number(n).toLocaleString('en-US');
const bytes=n=>{if(n==null)return '—';const u=['B','KB','MB','GB','TB','PB'];let i=0,v=Number(n);while(v>=1024&&i<u.length-1){v/=1024;i++}return v.toFixed(i?1:0)+' '+u[i]};
const ago=ms=>{if(!ms)return 'never';const s=Math.max(0,Math.round((Date.now()-ms)/1000));return s<60?s+' s ago':s<3600?Math.round(s/60)+' min ago':Math.round(s/3600)+' h ago'};
const STATE={ok:['isok','Connected'],stale:['','Stale'],failed:['isbad','Failing'],pending:['unknown','Waiting for first read'],disabled:['unknown','Disabled']};
let csrf='',data=null,tested=null,busy=false,timer=0;

async function token(){
  if(csrf)return csrf;
  const r=await fetch('/api/v1/session',{credentials:'same-origin',cache:'no-store'});
  if(r.status===401){document.dispatchEvent(new CustomEvent('ivm-session-expired'));throw new Error('signed out')}
  const j=await r.json();csrf=j.csrf||'';return csrf;
}
async function api(method,path,body){
  const h={'Accept':'application/json'};
  if(method!=='GET'){h['X-CSRF-Token']=await token();h['Content-Type']='application/json'}
  const r=await fetch(path,{method,headers:h,credentials:'same-origin',cache:'no-store',body:body?JSON.stringify(body):undefined});
  if(r.status===401){document.dispatchEvent(new CustomEvent('ivm-session-expired'));throw new Error('signed out')}
  let j={};try{j=await r.json()}catch{}
  return {status:r.status,body:j};
}

function users(u){
  const rows=[['Total',u.total],['Active',u.active],['Online now',u.online],['Disabled',u.disabled],['Expired',u.expired],['Data limit reached',u.limited],['On hold',u.on_hold]];
  return '<dl class="ivm-kv">'+rows.map(([k,v])=>`<dt>${k}</dt><dd>${v==null?'<span class="dim" title="Not reported by this panel">—</span>':fmt(v)}</dd>`).join('')+'</dl>';
}
function snapshotHtml(s,stale){
  if(!s)return '<p class="note">No successful read yet.</p>';
  let h=users(s.users||{});
  if(s.online_window)h+=`<p class="note">Online: ${esc(s.online_window)}.</p>`;
  const facts=[];
  if(s.traffic)facts.push(['Traffic',`↑ ${bytes(s.traffic.up_bytes)} · ↓ ${bytes(s.traffic.down_bytes)}`,s.traffic.scope]);
  if(s.nodes)facts.push(['Nodes',`${fmt(s.nodes.connected)} of ${fmt(s.nodes.total)} connected`,'']);
  if(s.version)facts.push(['Panel version',s.version,'']);
  if(s.core_version||s.core_running!=null)facts.push(['Core',(s.core_version||'version not reported')+(s.core_running==null?'':s.core_running?' · running':' · not running'),'']);
  if(s.remote_host)facts.push(['Panel host',`CPU ${s.remote_host.cpu_pct==null?'—':s.remote_host.cpu_pct.toFixed(1)+'%'} · Memory ${s.remote_host.mem_pct==null?'—':s.remote_host.mem_pct.toFixed(1)+'%'}`,s.remote_host.source]);
  if(facts.length)h+='<dl class="ivm-kv">'+facts.map(([k,v,t])=>`<dt>${k}</dt><dd title="${esc(t)}">${esc(v)}${t?`<small>${esc(t)}</small>`:''}</dd>`).join('')+'</dl>';
  if(s.unavailable?.length)h+=`<details class="ivm-more"><summary>Not available from this panel (${s.unavailable.length})</summary><ul>${s.unavailable.map(x=>`<li>${esc(x)}</li>`).join('')}</ul></details>`;
  if(stale)h='<p class="note ivm-warn">Showing the last good values. They are stale.</p>'+h;
  return h;
}

function renderConnections(){
  const el=by('panelConn');if(!el)return;
  if(!data){el.innerHTML='<h2>Panel connections</h2><p class="note">Loading…</p>';return}
  if(!data.panels.length){el.innerHTML='<h2>Panel connections</h2><p class="note">No panel connected. Use “Connect a panel” below. IVM reads each panel once per interval through its documented read-only API; nothing is installed on VPN nodes.</p>';return}
  el.innerHTML='<h2>Panel connections</h2>'+data.panels.map(x=>{
    const p=x.panel,[cls,label]=STATE[x.state]||['unknown','Unknown'];
    const err=x.last_error?`<p class="note ivm-warn"><b>${esc(x.last_error.message||x.last_error.kind)}</b><br>${esc(x.last_error.action)} <span class="dim">(${ago(x.last_error.at)})</span></p>`:'';
    return `<article class="ivm-panel" data-id="${p.id}">
      <div class="between"><div><b>${esc(p.name)}</b> <small class="dim">${esc(x.kind_label)} · ${esc(p.address)}${p.private_ca?' · private CA':''}</small></div><span class="pill ${cls}"><i class="dot ${cls==='isok'?'go':''}"></i>${label}</span></div>
      <p class="note">Last good read ${ago(x.last_ok_ms)} · every ${Math.round(p.interval_s/60)} min · ${p.auth==='token'?'API token':'user name and password'}</p>
      ${err}${snapshotHtml(x.snapshot,x.state==='stale'||x.state==='failed')}
      <div class="controls"><button data-pact="${p.enabled?'disable':'enable'}">${p.enabled?'Pause reads':'Resume reads'}</button><button data-pact="remove">Remove connection</button></div>
    </article>`}).join('');
}

function renderCatalog(){
  const el=by('panelCatalog');if(!el||!data)return;
  el.innerHTML=`<h2>Compatibility</h2><p class="note">Live-verified: <b>${data.verified_live}</b> of ${data.catalog_total}. An adapter built from documented contracts is not a live verification.</p>
  <div class="ivm-cat">${data.catalog.map(c=>`<details><summary><span class="dim">${esc(c.id)}</span> ${esc(c.name)} <span class="pill ${c.adapter?'':'unknown'}">${c.adapter?'Adapter: '+esc(c.adapter):'No adapter'}</span></summary><p class="note">${esc(c.evidence)}</p><p class="note"><b>Next:</b> ${esc(c.next_action)}</p>${c.operations?'<p class="note">Requests sent:</p><ul>'+c.operations.map(o=>`<li><code>${esc(o.method)} ${esc(o.path)}</code> — ${esc(o.semantics)}</li>`).join('')+'</ul>':''}</details>`).join('')}</div>`;
}

// [value, label, token only, hint]
const KINDS=[
  ['3x-ui','3X-UI / MHSanaei',0,'Address including the web base path. v3 panels can use a scoped API token.'],
  ['x-ui','X-UI 0.3.x (vaxilu)',0,'Legacy 0.3.x only. It has no client accounts, so user counts are not available.'],
  ['alireza-x-ui','Alireza X-UI',0,'Address including the web base path.'],
  ['marzban','Marzban',0,'Admin user name and password, or an access token.'],
  ['rebecca','Rebecca',0,'Admin user name and password, or an access token (Marzban-compatible API).'],
  ['pasarguard','PasarGuard',0,'Admin user name and password, or an access token.'],
  ['marzneshin','Marzneshin',0,'Admin user name and password, or an access token. Node counts need a sudo admin.'],
  ['remnawave','Remnawave',1,'Create an API token in Remnawave with read access to statistics and nodes.'],
  ['hiddify','Hiddify Manager',1,'Address must include the admin proxy path; the API key is the admin UUID.'],
  ['s-ui','S-UI',1,'Create an API token in S-UI settings.'],
  ['h-ui','H-UI',0,'Address including the web context path.'],
  ['generic','Generic API (declarative mapping)',1,'Reviewed GET-only mapping with an API token.'],
];
function applyKind(f){
  const k=KINDS.find(x=>x[0]===f.kind.value)||KINDS[0],g=k[0]==='generic',tokenOnly=!!k[2];
  f.querySelector('[data-generic]').hidden=!g;
  f.querySelector('[data-authset]').hidden=tokenOnly;
  if(tokenOnly)f.auth.value='token';
  f.querySelector('[data-kindhint]').textContent=k[3];
  for(const d of f.querySelectorAll('[data-auth]'))d.hidden=d.dataset.auth!==f.auth.value;
}
function renderForm(){
  const el=by('panelAdmin');if(!el||el.dataset.ready)return;
  el.dataset.ready='1';
  el.innerHTML=`<h2>Connect a panel</h2>
  <form id="pform" class="ivm-form" autocomplete="off" novalidate>
    <label>Panel type<select name="kind">${KINDS.map(([v,l])=>`<option value="${v}">${l}</option>`).join('')}</select></label>
    <p class="note" data-kindhint></p>
    <label>Name<input name="name" maxlength="48" required placeholder="Main panel"></label>
    <label>Panel address<input name="url" inputmode="url" spellcheck="false" required placeholder="https://panel.example.com:2053/base-path/"><small>The complete HTTPS address, including port and base path.</small></label>
    <div data-generic hidden><label>Mapping (JSON)<textarea name="spec" rows="8" spellcheck="false" placeholder='{"auth":{"kind":"bearer"},"reads":["api/stats"],"fields":{"total":{"read":0,"pointer":"/users/total"}}}'></textarea><small>GET-only paths relative to the address above, JSON Pointer fields (total, active, disabled, expired, limited, on_hold, online, up_bytes, down_bytes, nodes_total, nodes_connected, version, core_version). The token is sent as a bearer token or in one named header.</small></label></div>
    <fieldset data-authset><legend>Sign in with</legend><label class="inline"><input type="radio" name="auth" value="password" checked> User name and password</label><label class="inline"><input type="radio" name="auth" value="token"> API token</label></fieldset>
    <div data-auth="password"><label>User name<input name="username" autocomplete="off" spellcheck="false"></label><label>Password<input name="password" type="password" autocomplete="new-password"></label></div>
    <div data-auth="token" hidden><label>API token<input name="token" type="password" autocomplete="off" spellcheck="false"></label></div>
    <label>Refresh<select name="interval_s"><option value="60">Every minute</option><option value="300" selected>Every 5 minutes</option><option value="900">Every 15 minutes</option></select></label>
    <details class="ivm-more"><summary>Private certificate authority (optional)</summary><label>CA certificate (PEM)<textarea name="ca_pem" rows="4" spellcheck="false" placeholder="-----BEGIN CERTIFICATE-----"></textarea></label></details>
    <p class="note">Use an account with the least access that can read statistics. IVM only signs in and reads; it never changes users, inbounds or settings.</p>
    <div class="controls"><button class="primary" type="submit">Test &amp; Connect</button></div>
  </form>
  <div id="presult" role="status" aria-live="polite"></div>`;
  const f=by('pform');
  applyKind(f);
  f.addEventListener('change',e=>{
    if(e.target.name==='kind')applyKind(f);
    if(e.target.name==='auth'||e.target.name==='kind')for(const d of f.querySelectorAll('[data-auth]'))d.hidden=d.dataset.auth!==f.auth.value;
    if(e.target.name==='kind'||e.target.name==='auth'){tested=null}
  });
  f.addEventListener('input',()=>{if(tested){tested=null;by('presult').innerHTML='<p class="note">Changed. Test again before saving.</p>'}});
  f.addEventListener('submit',async e=>{
    e.preventDefault();if(busy)return;busy=true;
    const btn=f.querySelector('button[type=submit]');btn.disabled=true;
    by('presult').innerHTML='<p class="note">Checking the address, certificate and sign-in…</p>';
    const body=formBody(f);
    try{
      const r=await api('POST','/api/v1/panels/test',body);
      if(r.body.ok){
        tested=body;
        by('presult').innerHTML=`<p class="note"><span class="pill isok"><i class="dot go"></i>Connected</span> ${esc(r.body.kind_label)} at ${esc(r.body.address)} answered in ${Math.round(r.body.latency_ms)} ms.</p>${snapshotHtml(r.body.preview,false)}${opsHtml(r.body.operations)}<div class="controls"><button class="primary" data-pact="save">Save connection</button></div>`;
      }else{
        tested=null;const er=r.body.error||{};
        by('presult').innerHTML=`<p class="note ivm-warn"><b>${esc(er.message||'The test failed.')}</b><br>${esc(er.action||'')}</p>${opsHtml(r.body.operations)}`;
      }
    }catch(err){by('presult').innerHTML=`<p class="note ivm-warn">${esc(err.message)}</p>`}
    finally{busy=false;btn.disabled=false}
  });
}
function opsHtml(ops){
  if(!ops?.length)return '';
  return `<details class="ivm-more"><summary>Requests sent (${ops.length})</summary><ul>${ops.map(o=>`<li><code>${esc(o.method)} ${esc(o.path)}</code> → ${o.status??'no answer'}</li>`).join('')}</ul></details>`;
}
function formBody(f){
  const b={kind:f.kind.value,name:f.name.value.trim(),url:f.url.value.trim(),auth:f.auth.value,interval_s:Number(f.interval_s.value),ca_pem:f.ca_pem.value.trim()||null,spec:f.kind.value==='generic'?f.spec.value.trim():null};
  if(b.auth==='password'){b.username=f.username.value.trim();b.password=f.password.value}else b.token=f.token.value.trim();
  return b;
}

async function refresh(){
  clearTimeout(timer);
  if(!by('panelConn'))return;
  try{const r=await api('GET','/api/v1/panels');if(r.status===200){data=r.body;renderConnections();renderCatalog()}}catch{}
  timer=setTimeout(refresh,15000);
}

document.addEventListener('click',async e=>{
  const b=e.target.closest('[data-pact]');if(!b)return;
  const act=b.dataset.pact;
  if(act==='save'){
    if(!tested||busy)return;busy=true;b.disabled=true;
    try{
      const r=await api('POST','/api/v1/panels',{...tested,approve:true});
      if(r.status===201){
        const f=by('pform');f.reset();for(const d of f.querySelectorAll('[data-auth]'))d.hidden=d.dataset.auth!=='password';
        tested=null;by('presult').innerHTML='<p class="note"><span class="pill isok"><i class="dot go"></i>Saved</span> The connection was verified again and stored. Credentials are sealed on this server.</p>';
        refresh();
      }else{
        const er=r.body.error;by('presult').insertAdjacentHTML('beforeend',`<p class="note ivm-warn">${esc(typeof er==='object'?er.message:r.body.message||er||'Not saved.')}</p>`);
      }
    }finally{busy=false;b.disabled=false}
    return;
  }
  const id=b.closest('[data-id]')?.dataset.id;if(!id)return;
  if(act==='remove'){
    if(!confirm('Remove this panel connection from IVM? The panel itself is not changed.'))return;
    await api('DELETE','/api/v1/panels/'+encodeURIComponent(id));
  }else if(act==='enable'||act==='disable'){
    await api('POST',`/api/v1/panels/${encodeURIComponent(id)}/${act}`);
  }
  refresh();
});

document.addEventListener('ivm-render',e=>{
  if(e.detail!=='panels'){clearTimeout(timer);return}
  renderForm();renderConnections();renderCatalog();refresh();
});
})();
