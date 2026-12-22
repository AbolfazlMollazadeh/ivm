"use strict";
// Telegram Bot > Connection: reach Telegram directly or through a proxy.
// The stored password is never sent back to this page; every state and every
// latency shown here comes from a real request made by the server.
(()=>{
const U=window.UI,by=id=>document.getElementById(id),esc=U.esc;
const KINDS=[['socks5h','SOCKS5h'],['socks5','SOCKS5'],['http','HTTP'],['https','HTTPS']];
const HELP={socks5h:'The proxy looks up the Telegram address. Best where DNS is filtered on this server.',socks5:'This server looks up the Telegram address, then connects through the proxy.',http:'HTTP CONNECT. The proxy login is sent without encryption between this server and the proxy.',https:'HTTP CONNECT inside TLS. The proxy needs a publicly trusted certificate.'};
const FAIL={proxy_auth:['Proxy authentication failed','Check the user name and password.'],proxy_timeout:['Proxy connection timed out','Check the host, the port and the firewall of the proxy.'],dns:['DNS resolution failed','Check the host name, or use SOCKS5h if this server cannot look up Telegram.'],proxy_unreachable:['Proxy not reachable','Nothing accepted the connection. Check the host and the port.'],proxy_tls:['Proxy certificate not accepted','Use a proxy with a publicly trusted certificate, or another proxy type.'],proxy_protocol:['Not a proxy of this type','Something answered, but not as this proxy type.'],proxy_refused:['The proxy could not reach Telegram','The proxy works but did not open a connection to Telegram.'],telegram_unavailable:['Telegram API unavailable','The proxy works, but Telegram did not answer through it.'],invalid_token:['Invalid bot token','The proxy works. Telegram rejected the stored bot token.'],test_running:['Another test is running','Wait a few seconds and try again.'],proxy_settings:['Stored proxy cannot be used','Enter the proxy and its password again.']};
let csrf='',cfg=null,mode='direct',kind='socks5h',seq=0;
async function api(method,path,body){
  const h={'Accept':'application/json'};
  if(method!=='GET'){
    if(!csrf)csrf=(await(await fetch('api/v1/session',{credentials:'same-origin',cache:'no-store'})).json()).csrf||'';
    h['X-CSRF-Token']=csrf;h['Content-Type']='application/json';
  }
  const r=await fetch(path,{method,headers:h,credentials:'same-origin',cache:'no-store',body:body?JSON.stringify(body):undefined});
  if(r.status===401){document.dispatchEvent(new CustomEvent('ivm-session-expired'));throw new Error('signed out')}
  let j={};try{j=await r.json()}catch{}
  return {ok:r.ok,status:r.status,body:j};
}
const active=()=>!!cfg?.enabled;
const endpoint=c=>(c.host.includes(':')?'['+c.host+']':c.host)+':'+c.port;
function fields(){
  const c=cfg||{};
  return `<div class="seglabel" id="pxKindL">Proxy type</div>
    <div class="tabs full" role="group" aria-labelledby="pxKindL">${KINDS.map(([v,l])=>`<button type="button" data-px="kind" data-v="${v}" aria-pressed="${v===kind}" class="${v===kind?'active':''}">${l}</button>`).join('')}</div>
    <p class="small" id="pxHelp">${HELP[kind]}</p>
    <div class="pxgrid">
      <label>Proxy host<input name="host" autocomplete="off" autocapitalize="off" spellcheck="false" inputmode="url" value="${esc(c.host||'')}" placeholder="proxy.example"></label>
      <label>Proxy port<input name="port" autocomplete="off" inputmode="numeric" maxlength="5" value="${esc(c.port||'')}" placeholder="1080"></label>
      <label>Username (optional)<input name="username" autocomplete="off" autocapitalize="off" spellcheck="false" value="${esc(c.username||'')}"></label>
      <label>Password (optional)<input name="password" type="password" data-secret autocomplete="new-password" placeholder="${c.has_password?'Stored · leave empty to keep':''}"></label>
    </div>`;
}
function paint(){
  const el=by('tgProxy');if(!el)return;
  const state=active()?U.chip('Proxy','mint'):U.chip('Direct','muted');
  el.innerHTML=U.box(U.title('Connection to Telegram',state)
    +`<p class="small">Only Telegram traffic uses this setting. ${active()?'IVM never falls back to a direct connection while the proxy is on.':''}</p>
    <form id="pxForm" autocomplete="off" novalidate>
      <div class="seglabel" id="pxModeL">Connection mode</div>
      <div class="tabs full" role="group" aria-labelledby="pxModeL">${[['direct','Direct'],['proxy','Proxy']].map(([v,l])=>`<button type="button" data-px="mode" data-v="${v}" aria-pressed="${v===mode}" class="${v===mode?'active':''}">${l}</button>`).join('')}</div>
      <div class="reveal ${mode==='proxy'?'open':''}"><div ${mode==='proxy'?'':'inert'}>${fields()}</div></div>
      <div id="pxState" role="status" aria-live="polite"></div>
      <div class="flex wrap pxbtns">${mode==='proxy'
        ?U.btn('data-px="test"','Test connection','refresh')+U.btn('data-px="save"','Save settings','check','primary')
        :active()?U.btn('data-px="off"','Use direct connection','check','primary'):''}${cfg?U.btn('data-px="remove"','Remove proxy','trash','danger'):''}</div>
    </form>`);
}
// steps: [label, state(run|ok|fail), detail]
function progress(steps,note=''){
  const el=by('pxState');if(!el)return;
  el.innerHTML='<ul class="steps">'+steps.map(([l,s,d])=>`<li class="${s}"><i aria-hidden="true"></i><span>${esc(l)}</span>${d?`<small>${esc(d)}</small>`:''}</li>`).join('')+'</ul>'+(note?`<p class="small">${esc(note)}</p>`:'');
}
const ms=v=>Number.isFinite(v)?(v<10?v.toFixed(1):Math.round(v))+' ms':'';
function failure(r,done){
  const code=r.body.code||r.body.error,[t,d]=FAIL[code]||['Not connected',r.body.message||'The server did not accept the request.'];
  progress([...done,[t,'fail']],code==='invalid_proxy'?'':d);
}
function input(){
  const f=by('pxForm'),bad=(n,m)=>{f[n].setAttribute('aria-invalid','true');f[n].focus();progress([[m,'fail']]);return null};
  for(const n of ['host','port','username','password'])f[n].removeAttribute('aria-invalid');
  const host=f.host.value.trim(),port=+f.port.value,username=f.username.value.trim(),password=f.password.value;
  if(!host)return bad('host','Enter the proxy host name or IP address');
  if(/[\/@\s]/.test(host))return bad('host','Enter only the host name or IP address');
  if(!Number.isInteger(port)||port<1||port>65535)return bad('port','The port must be between 1 and 65535');
  if(password&&!username)return bad('username','Enter the user name for this password');
  return {kind,host,port,username,...(password?{password}:{})};
}
async function busy(run){
  const f=by('pxForm'),all=[...f.elements],my=++seq;
  all.forEach(x=>x.disabled=true);f.setAttribute('aria-busy','true');
  try{await run(()=>my===seq&&f.isConnected)}
  catch{if(f.isConnected)progress([['IVM did not answer','fail']],'Check your connection to this dashboard.')}
  finally{all.forEach(x=>x.disabled=false);f.removeAttribute('aria-busy')}
}
async function check(b,live){
  progress([['Testing proxy','run']]);
  const t=await api('POST','api/v1/telegram/proxy/test',{...b,step:'tunnel'});
  if(!live())return null;
  if(!t.ok){failure(t,[]);return null}
  const proxy=['Proxy connected','ok',ms(t.body.tunnel_ms)];
  progress([proxy,['Connecting to Telegram','run']]);
  return proxy;
}
async function test(b){await busy(async live=>{
  const proxy=await check(b,live);if(!proxy)return;
  const r=await api('POST','api/v1/telegram/proxy/test',b);if(!live())return;
  if(!r.ok)return failure(r,[proxy]);
  const p=r.body.report;
  progress([proxy,['Connected successfully','ok',ms(p.telegram_ms)]],p.state==='reachable'?'Telegram was reached. No bot token is stored yet.':'Not saved yet.');
})}
async function save(b){await busy(async live=>{
  const proxy=await check(b,live);if(!proxy)return;
  const r=await api('PUT','api/v1/telegram/proxy',b);if(!live())return;
  if(!r.ok)return failure(r,[proxy]);
  cfg=r.body.proxy;paint();
  progress([proxy,r.body.report?['Connected successfully','ok',ms(r.body.report.telegram_ms)]:['Invalid bot token','fail']],r.body.report?'Saved. All Telegram traffic now uses this proxy.':'Saved. The proxy works; set up the bot again with a valid token.');
  window.IVMFx?.confirm('Telegram proxy saved');
})}
document.addEventListener('click',e=>{
  const b=e.target.closest('[data-px]');if(!b||b.disabled)return;const a=b.dataset.px;
  if(a==='mode'){if(mode===b.dataset.v)return;mode=b.dataset.v;paint();by('pxForm').querySelector('[data-px=mode][aria-pressed=true]').focus({preventScroll:true});return}
  if(a==='kind'){kind=b.dataset.v;for(const x of b.parentElement.children){const on=x===b;x.setAttribute('aria-pressed',on);x.classList.toggle('active',on)}by('pxHelp').textContent=HELP[kind];return}
  if(a==='test'||a==='save'){const v=input();if(v)(a==='test'?test:save)(v);return}
  if(a==='off')return busy(async live=>{const r=await api('PATCH','api/v1/telegram/proxy',{enabled:false});if(!live())return;if(!r.ok)return failure(r,[]);cfg.enabled=false;paint();progress([['Telegram is reached directly','ok']],'The proxy settings are kept and can be turned on again.')});
  if(a==='remove'){if(!confirm(active()?'Remove the proxy and its password? Telegram will be reached directly.':'Remove the stored proxy and its password?'))return;
    return busy(async live=>{const r=await api('DELETE','api/v1/telegram/proxy');if(!live())return;if(!r.ok)return failure(r,[]);cfg=null;mode='direct';paint();progress([['Proxy removed','ok']])})}
});
// A pasted proxy URL (socks5://user:pass@host:port) is split into the fields.
document.addEventListener('paste',e=>{
  const f=e.target.form;if(f?.id!=='pxForm'||e.target.name!=='host')return;
  const m=/^(socks5h?|https?):\/\/(?:([^:@\/\s]*)(?::([^@\/\s]*))?@)?(\[[^\]]+\]|[^:\/\s]+):(\d{1,5})\/?$/i.exec((e.clipboardData?.getData('text')||'').trim());
  if(!m)return;e.preventDefault();
  const dec=s=>{try{return decodeURIComponent(s||'')}catch{return s||''}};
  f.querySelector(`[data-px=kind][data-v="${m[1].toLowerCase()}"]`)?.click();
  f.host.value=m[4].replace(/^\[|\]$/g,'');f.port.value=m[5];f.username.value=dec(m[2]);f.password.value=dec(m[3]);
});
document.addEventListener('submit',e=>{if(e.target.id==='pxForm'){e.preventDefault();e.target.querySelector('[data-px=save],[data-px=off]')?.click()}});
async function load(){
  const el=by('tgProxy');if(!el)return;
  const r=await api('GET','api/v1/telegram');if(!r.ok||!by('tgProxy'))return;
  cfg=r.body.proxy||null;mode=active()?'proxy':'direct';kind=cfg?.kind||'socks5h';paint();
}
document.addEventListener('ivm-render',e=>{if(e.detail==='bot')load().catch(()=>{})});
if(by('tgProxy'))load().catch(()=>{});
})();
