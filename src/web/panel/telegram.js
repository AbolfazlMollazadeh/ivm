"use strict";
// Telegram: connect the bot, see whether messages arrive, choose what is
// sent and how Telegram is reached. The token and the proxy password are
// never sent back to this page.
(()=>{
const U=window.UI,A=window.IVMApp,by=id=>document.getElementById(id),esc=U.esc;
const BOT=/^[A-Za-z0-9_]{5,32}$/;
let tg=null,pair=null,msgs=null,titles=new Map();
const DS={pending:['Waiting to send','muted'],delivered:['Delivered','mint'],grouped:['Delivered in a summary','mint'],uncertain:['Not confirmed','warn'],failed:['Failed','bad'],expired:['Too old, not sent','muted'],dropped:['Dropped, queue full','warn']};
const KIND={open:'Problem',opened:'Problem',recovered:'Recovery',resolved:'Recovery',test:'Test message',digest:'Daily report',milestone:'Milestone'};
const link=(url,t)=>url?'<a class="btn primary" href="'+esc(url)+'" target="_blank" rel="noopener noreferrer">'+U.ic('bot')+esc(t)+'</a>':'';
const bot=n=>BOT.test(n||'')?'https://t.me/'+n:'';

function connect(){
  const p=pair;
  if(!p||p.state==='none'||p.state==='expired')return (p?.state==='expired'?U.note('The pairing code expired. Nothing was saved.'):'')+'<p>Get a message when something breaks and when it works again. This takes about two minutes.</p><ol class="plain"><li>Open <a href="https://t.me/BotFather" target="_blank" rel="noopener noreferrer">@BotFather</a> in Telegram and send it <b>/newbot</b>.</li><li>Choose a name. BotFather answers with a token, a long line with a colon in it.</li><li>Copy the token, paste it here and press Connect.</li></ol><form id="tgpair" autocomplete="off" novalidate><label class="fl"><span class="lab">Bot token</span><input name="token" type="password" spellcheck="false" autocomplete="off" placeholder="'+(tg.token_stored?'Stored. Leave empty to use it':'From @BotFather')+'"><small>Checked with Telegram, then stored encrypted. Never shown again.</small></label><div id="tgres" role="alert"></div><button class="btn primary" type="submit">Connect</button></form>'
    +'<details class="more" data-k="manual"><summary>Advanced · enter the chat ID by hand</summary><form id="tgform" autocomplete="off" novalidate><label class="fl"><span class="lab">Bot token</span><input name="token" type="password" spellcheck="false" autocomplete="off"></label><label class="fl"><span class="lab">Numeric Telegram ID of your private chat</span><input name="chat_id" inputmode="numeric"></label><button class="btn" type="submit">Connect and send a test</button></form></details>';
  if(p.state==='waiting')return '<ol class="steps"><li class="ok">The token works: @'+esc(p.bot)+'</li><li class="run">Open the bot and press Start, or send it the code <b class="tnum">'+esc(p.code)+'</b> within '+Math.max(1,Math.round((p.expires_ms-Date.now())/60000))+' min</li></ol><div class="flex wrap">'+link(p.link,'Open @'+p.bot)+U.btn('data-tg="cancel"','Cancel')+'</div>';
  return '<p><b>Message received from '+esc(p.chat?.name)+'.</b> Only this private chat will receive alerts and can use the bot.</p><div id="tgres" role="alert"></div><div class="flex wrap">'+U.btn('data-tg="ok"','This is me, connect','check','primary')+U.btn('data-tg="cancel"','Not me')+'</div>'}
function status(){
  const s=tg.settings,q=tg.status,[t,c]=q?.state==='ok'?['Connected','mint']:q?.state==='conflict'?['Bot used elsewhere','bad']:q?.state==='error'?['Not delivering','bad']:['Not checked yet','muted'];
  return '<div class="between"><div><h2>@'+esc(s.bot_username)+'</h2><small>'+(q?.last_delivery_ms?'Last message delivered '+U.ago(q.last_delivery_ms):'No message delivered yet')+'</small></div>'+U.chip(t,c)+'</div>'+(q?.detail&&q.state!=='ok'?U.note(esc(q.detail)):'')
    +'<div class="flex wrap">'+U.btn('data-tg="test"','Send test message','bot','primary')+(bot(s.bot_username)?'<a class="btn" href="'+bot(s.bot_username)+'" target="_blank" rel="noopener noreferrer">Open bot</a>':'')+U.btn('data-tg="off"','Disconnect','','danger')+'</div>'}
// Neutral choices: UTC and fixed offsets; a stored name stays selectable.
const OFFS=['-10:00','-09:00','-08:00','-07:00','-06:00','-05:00','-04:00','-03:00','+01:00','+02:00','+03:00','+03:30','+04:00','+04:30','+05:00','+05:30','+06:00','+07:00','+08:00','+09:00','+10:00','+12:00'];
function zones(cur){const l=[['','By message language'],['UTC','UTC'],...OFFS.map(o=>[o,'UTC'+o])];if(cur&&!l.some(x=>x[0]===cur))l.push([cur,cur]);return l}
const opts=(l,v)=>l.map(([k,t])=>'<option value="'+esc(k)+'"'+(k===v?' selected':'')+'>'+esc(t)+'</option>').join('');
const check=(n,t,s,on)=>'<label class="row tgl"><span class="grow"><b>'+t+'</b><small>'+s+'</small></span><input type="checkbox" role="switch" name="'+n+'"'+(on?' checked':'')+'><i class="switch" aria-hidden="true"></i></label>';
const prefs=s=>'<form id="tgprefs" class="stack" data-keep novalidate><h2>What you receive</h2><p class="small">Problems and recoveries are always sent. Choose what else you want.</p><div class="fgrid"><label class="fl"><span class="lab">Language</span><select name="language">'+opts([['en','English'],['fa','Persian']],s.language||'en')+'</select></label><label class="fl"><span class="lab">Time zone</span><select name="timezone">'+opts(zones(s.timezone),s.timezone||'')+'</select></label></div>'
  +'<div class="rows">'+check('digest','Daily report','Health of the server and services',s.daily_digest)+check('milestones','Good news','1 hour to 30 days without a problem',s.milestones!==false)+check('humor','Light remark','After the facts, in Persian messages only',s.humor)+'</div><label class="fl"><span class="lab">Send the daily report after</span><select name="digest_hour">'+opts(Array.from({length:24},(_,h)=>[String(h),String(h).padStart(2,'0')+':00 UTC']),String(s.digest_hour_utc??5))+'</select></label><button class="btn" type="submit">Save</button></form>';
const values=f=>f?{language:f.language.value,humor:f.humor.checked,milestones:f.milestones.checked,daily_digest:f.digest.checked,digest_hour_utc:+f.digest_hour.value,timezone:f.timezone.value}:{};
function html(_,st){
  if(!tg)return st.failed?A.lost('Telegram'):'';const s=tg.settings,L=(msgs||[]).slice(0,5);
  return U.box(s?status():'<h2>Connect Telegram</h2>'+connect(),'tgmain')
    +(s?U.box('<h2>Recent messages</h2>'+(L.length?'<div class="rows">'+L.map(o=>{const [t,c]=DS[o.state]||[o.state,'muted'];return '<div class="row"><span class="grow"><b class="clip">'+esc(KIND[o.kind]||o.kind.replace(/_/g,' ').replace(/^./,x=>x.toUpperCase()))+(o.incident_id?(titles.get(o.incident_id)?': '+esc(titles.get(o.incident_id)):' · INC-'+o.incident_id):'')+'</b><small class="clip">'+U.ago(o.delivered_ms||o.created_ms)+(o.last_error&&c==='bad'?' · '+esc(o.last_error):'')+'</small></span>'+U.chip(t,c)+'</div>'}).join('')+'</div>':'<p class="small">Nothing was sent yet.</p>'))+U.box(prefs(s)):'')
    +'<details class="card pad more" data-k="proxy"'+(tg.proxy?.enabled?' open':'')+'><summary>Advanced · connection to Telegram: '+(tg.proxy?.enabled?'through a proxy':'direct')+'</summary><div id="tgProxy" data-keep></div></details>'}
A.page('bot',{every:10000,ready:()=>!!tg,enter(){shown=''},async load(){
    const [t,p,i]=await Promise.all([U.get('api/v1/telegram'),U.get('api/v1/telegram/pair').catch(()=>null),U.get('api/v1/incidents').catch(()=>null)]);tg=t;pair=p;msgs=i?.outbox||msgs;if(i?.incidents)titles=new Map(i.incidents.map(x=>[x.incident.id,x.title+', '+U.where(x.incident)]));
    clearTimeout(soon);if(pair?.state==='waiting')soon=setTimeout(()=>{if(A.route()==='bot')A.run()},3000)},html,after:proxyPaint});
let soon=0;
const fail=r=>{const el=by('tgres');if(el)el.innerHTML=U.note(esc(r?r.body.message||r.body.error||'Not accepted.':'IVM could not be reached.'));else A.toast(r?.body.message||'Not accepted')};
async function send(f,path,body,done){const b=f?.querySelector('[type=submit]');if(b)b.disabled=true;const r=await U.api('POST',path,body).catch(()=>null);if(b?.isConnected)b.disabled=false;if(r?.ok){done(r.body);A.run()}else fail(r)}
document.addEventListener('submit',e=>{const f=e.target;if(!['tgpair','tgform','tgprefs'].includes(f.id))return;e.preventDefault();const token=f.elements.token?.value.trim()||null;
  if(f.id==='tgpair')send(f,'api/v1/telegram/pair',{token,approve:true},()=>f.reset());
  if(f.id==='tgform')send(f,'api/v1/telegram',{token,chat_id:Number(f.chat_id.value),approve:true},()=>A.toast('Telegram connected'));
  if(f.id==='tgprefs')send(f,'api/v1/telegram',{...values(f),chat_id:tg.settings.chat_id,approve:true},()=>A.toast('Saved'))});
document.addEventListener('click',async e=>{const b=e.target.closest('[data-tg]');if(!b)return;const a=b.dataset.tg;
  if(a==='test'){b.disabled=true;const r=await U.api('POST','api/v1/telegram/test').catch(()=>null);b.disabled=false;A.toast(r?.ok?'Test message queued':r?.body.message||'The test could not be sent');return A.run()}
  if(a==='cancel'){await U.api('DELETE','api/v1/telegram/pair').catch(()=>{});return A.run()}
  if(a==='ok')return send(null,'api/v1/telegram/pair/confirm',{chat_id:0,approve:true},()=>A.toast('Telegram connected'));
  if(a==='off')A.ask('Disconnect Telegram','<p>Deletes the stored token. No alerts are sent until a bot is connected again.</p>','Disconnect',async()=>{const r=await U.api('DELETE','api/v1/telegram');if(!r.ok)return 'It could not be disconnected. Try again.';A.run()})});

// ---- proxy ---------------------------------------------------------------------------------
const KINDS=[['socks5h','SOCKS5h'],['socks5','SOCKS5'],['http','HTTP'],['https','HTTPS']];
const HELP={socks5h:'The proxy looks up the Telegram address. Best where DNS is filtered on this server.',socks5:'This server looks up the Telegram address, then connects through the proxy.',http:'HTTP CONNECT. The proxy login is sent without encryption between this server and the proxy.',https:'HTTP CONNECT inside TLS. The proxy needs a publicly trusted certificate.'};
const FAIL={proxy_auth:['Proxy sign-in failed','Check the user name and password.'],proxy_timeout:['The proxy timed out','Check the host, the port and the firewall of the proxy.'],dns:['Name lookup failed','Check the host name, or use SOCKS5h if this server cannot look up Telegram.'],proxy_unreachable:['Proxy not reachable','Nothing accepted the connection. Check the host and the port.'],proxy_tls:['Proxy certificate not accepted','Use a proxy with a publicly trusted certificate, or another type.'],proxy_protocol:['Not a proxy of this type','Something answered, but not as this proxy type.'],proxy_refused:['The proxy could not reach Telegram','The proxy works but did not open a connection to Telegram.'],telegram_unavailable:['Telegram did not answer','The proxy works, but Telegram did not answer through it.'],invalid_token:['Bot token rejected','The proxy works. Telegram rejected the stored bot token.'],test_running:['Another test is running','Wait a few seconds and try again.'],proxy_settings:['Stored proxy cannot be used','Enter the proxy and its password again.']};
let shown='';
function proxyPaint(){
  const el=by('tgProxy'),c=tg?.proxy||{},key=JSON.stringify(tg?.proxy||null);if(!el||!tg||(shown===key&&el.firstChild))return;shown=key;
  el.innerHTML='<form id="pxForm" class="stack" autocomplete="off" novalidate><p class="small">'+(c.enabled?'IVM never falls back to a direct connection while the proxy is on.':'Most servers do not need this. Use a proxy only when Telegram is blocked for this server.')+'</p><div class="fgrid"><label class="fl"><span class="lab">Type</span><select name="kind">'+opts(KINDS,c.kind||'socks5h')+'</select></label><label class="fl"><span class="lab">Host</span><input name="host" autocomplete="off" autocapitalize="off" spellcheck="false" inputmode="url" value="'+esc(c.host||'')+'" placeholder="proxy.example"></label><label class="fl"><span class="lab">Port</span><input name="port" autocomplete="off" inputmode="numeric" maxlength="5" value="'+esc(c.port||'')+'" placeholder="1080"></label>'
    +'<label class="fl"><span class="lab">User name <em>optional</em></span><input name="username" autocomplete="off" autocapitalize="off" spellcheck="false" value="'+esc(c.username||'')+'"></label><label class="fl"><span class="lab">Password <em>optional</em></span><input name="password" type="password" autocomplete="new-password" placeholder="'+(c.has_password?'Stored. Leave empty to keep':'')+'"></label></div><p class="small" id="pxHelp">'+HELP[c.kind||'socks5h']+'</p><div id="pxState" role="status" aria-live="polite"></div>'
    +'<div class="flex wrap"><button class="btn primary" type="submit">Test and use proxy</button>'+U.btn('data-px="test"','Only test')+(c.enabled?U.btn('data-px="off"','Connect directly'):'')+(tg.proxy?U.btn('data-px="remove"','Remove proxy','','danger'):'')+'</div></form>'}
function input(){const f=by('pxForm'),bad=(k,m)=>{f[k].setAttribute('aria-invalid','true');f[k].focus();by('pxState').innerHTML=U.note(m);return null};
  for(const k of ['host','port','username','password'])f[k].removeAttribute('aria-invalid');const host=f.host.value.trim(),port=+f.port.value,username=f.username.value.trim(),password=f.password.value;
  if(!host)return bad('host','Enter the proxy host name or IP address.');if(/[\/@\s]/.test(host))return bad('host','Enter only the host name or IP address.');
  if(!Number.isInteger(port)||port<1||port>65535)return bad('port','The port must be between 1 and 65535.');if(password&&!username)return bad('username','Enter the user name for this password.');
  return {kind:f.kind.value,host,port,username,...(password?{password}:{})}}
async function busy(run){const f=by('pxForm'),all=[...f.elements];all.forEach(x=>x.disabled=true);f.setAttribute('aria-busy','true');try{await run()}catch{if(by('pxState'))by('pxState').innerHTML=U.note('IVM could not be reached.')}finally{all.forEach(x=>x.disabled=false);f.removeAttribute('aria-busy')}}
async function proxy(b,save){await busy(async()=>{
  const L=U.flow(by('pxState'),'Testing the proxy…').step('Proxy'),no=r=>{const [t,d]=FAIL[r.body.code||r.body.error]||['Not connected',r.body.message||''];L.fail(t,[esc(d)])};
  const t=await U.api('POST','api/v1/telegram/proxy/test',{...b,step:'tunnel'});if(!t.ok){L.step('Proxy',false);return no(t)}
  L.step('Proxy',true).step('Telegram through the proxy');const r=save?await U.api('PUT','api/v1/telegram/proxy',b):await U.api('POST','api/v1/telegram/proxy/test',b);
  if(!r.ok){L.step('Telegram through the proxy',false);return no(r)}
  const p=r.body.report;L.step('Telegram through the proxy',!!p).ok(save?(p?'Saved. All Telegram traffic now uses this proxy':'Saved. The proxy works, but the bot token was rejected'):'The proxy works. It is not saved yet',p?.telegram_ms!=null?[U.ms(p.telegram_ms)+' to Telegram']:[]);
  if(save){tg.proxy=r.body.proxy;shown=JSON.stringify(tg.proxy);A.toast('Telegram proxy saved')}})}
document.addEventListener('submit',e=>{if(e.target.id==='pxForm'){e.preventDefault();const v=input();if(v)proxy(v,true)}});
document.addEventListener('change',e=>{if(e.target.name==='kind'&&e.target.form?.id==='pxForm')by('pxHelp').textContent=HELP[e.target.value]});
document.addEventListener('click',e=>{const b=e.target.closest('[data-px]');if(!b)return;const a=b.dataset.px;
  if(a==='test'){const v=input();if(v)proxy(v,false)}
  if(a==='off')busy(async()=>{const r=await U.api('PATCH','api/v1/telegram/proxy',{enabled:false});A.toast(r.ok?'Telegram is reached directly':'Not changed');await A.run()});
  if(a==='remove')A.ask('Remove proxy','<p>Deletes the proxy and its password. Telegram is then reached directly.</p>','Remove',async()=>{const r=await U.api('DELETE','api/v1/telegram/proxy');if(!r.ok)return 'Not removed. Try again.';A.run()})});
// A pasted proxy URL (socks5://user:pass@host:port) is split into the fields.
document.addEventListener('paste',e=>{const f=e.target.form;if(f?.id!=='pxForm'||e.target.name!=='host')return;
  const m=/^(socks5h?|https?):\/\/(?:([^:@\/\s]*)(?::([^@\/\s]*))?@)?(\[[^\]]+\]|[^:\/\s]+):(\d{1,5})\/?$/i.exec((e.clipboardData?.getData('text')||'').trim());if(!m)return;e.preventDefault();
  const dec=s=>{try{return decodeURIComponent(s||'')}catch{return s||''}};f.kind.value=m[1].toLowerCase();f.host.value=m[4].replace(/^\[|\]$/g,'');f.port.value=m[5];f.username.value=dec(m[2]);f.password.value=dec(m[3])});
})();
