"use strict";
// Alerts (incidents, acknowledgement, silence, delivery states) and the
// Settings additions (Telegram, alert thresholds, sponsor slot).
(()=>{
const by=id=>document.getElementById(id),U=window.UI;
const esc=x=>String(x??'').replace(/[&<>"']/g,c=>({'&':'&amp;','<':'&lt;','>':'&gt;','"':'&quot;',"'":'&#39;'}[c]));
const ago=ms=>{if(!ms)return '—';const s=Math.max(0,Math.round((Date.now()-ms)/1000));return s<60?s+' s ago':s<3600?Math.round(s/60)+' min ago':s<172800?Math.round(s/3600)+' h ago':Math.round(s/86400)+' d ago'};
const dur=ms=>{const m=Math.max(1,Math.round(ms/60000));return m<60?m+' min':m<2880?Math.floor(m/60)+' h '+(m%60)+' min':Math.floor(m/1440)+' d'};
const RULE={host_cpu:'CPU pressure',host_memory:'Low memory',host_disk:'Disk almost full',host_io:'Disk I/O pressure',check_failure:'Destination unreachable',packet_loss:'Packet loss',panel_read:'Panel connection lost',node_down:'Node disconnected',node_traffic:'Node traffic drop',nodes_multi:'Several nodes down',subscription_refresh:'Subscription refresh failing',config_failure:'Configuration failing',certificate:'Certificate renewal due',notification_queue:'Notification queue stuck'};
let titles={};const title=k=>RULE[k]||titles[k]||k;
const DSTATE={pending:'Pending',delivered:'Delivered',expired:'Expired',uncertain:'Uncertain (may have been delivered)',failed:'Failed',dropped:'Dropped (queue full)',grouped:'Delivered in a summary'};
let csrf='',timer=0;
async function token(){if(csrf)return csrf;const r=await fetch('api/v1/session',{credentials:'same-origin',cache:'no-store'});if(r.status===401){document.dispatchEvent(new CustomEvent('ivm-session-expired'));throw new Error('signed out')}csrf=(await r.json()).csrf||'';return csrf}
async function api(method,path,body){const h={'Accept':'application/json'};if(method!=='GET'){h['X-CSRF-Token']=await token();h['Content-Type']='application/json'}const r=await fetch(path,{method,headers:h,credentials:'same-origin',cache:'no-store',body:body?JSON.stringify(body):undefined});if(r.status===401){document.dispatchEvent(new CustomEvent('ivm-session-expired'));throw new Error('signed out')}let j={};try{j=await r.json()}catch{}return {status:r.status,body:j}}

function ev(e){if(!e)return '';const p=[];if(e.detail)p.push(esc(e.detail));if(e.value!=null)p.push(`${esc(e.value)} ${esc(e.unit)} (threshold ${esc(e.threshold)})`);if(e.coverage_pct!=null)p.push(`coverage ${esc(e.coverage_pct)}%, ${e.observations} observations`);return p.join(' · ')}

// The count beside Alerts changed: the list must not say otherwise.
document.addEventListener('ivm-alerts',()=>{if(by('incList'))renderIncidents().catch(()=>{})});
let amode='open';
async function renderIncidents(){
  const el=by('incList'),dv=by('deliv');if(!el)return;
  if(!Object.keys(titles).length){const q=await api('GET','api/v1/settings/alerts');if(q.status===200)names(q.body)}
  const r=await api('GET','api/v1/incidents');if(r.status!==200)return;
  const list=r.body.incidents,open=list.filter(x=>x.incident.state==='open'),done=list.filter(x=>x.incident.state!=='open');
  const shown=(amode==='open'?open:done).slice(0,60);
  const rowsH=shown.map(x=>{const i=x.incident,isOpen=i.state==='open',silenced=i.silence_until_ms&&i.silence_until_ms>Date.now();
    const sub=[i.source&&'On '+esc(i.source),esc(i.resource),ev(isOpen?i.last_evidence:(i.recover_evidence||i.last_evidence)),(isOpen?'open for ':'lasted ')+dur((i.resolved_ms||Date.now())-i.opened_ms)+' · opened '+ago(i.opened_ms),i.ack_ms&&'acknowledged '+ago(i.ack_ms),silenced&&'silenced until '+U.time(i.silence_until_ms),isOpen&&i.open_evidence?.next_check&&'Next check: '+esc(i.open_evidence.next_check)].filter(Boolean).join(' · ');
    const acts=isOpen?`<span class="flex rowacts">${i.ack_ms?'':U.btn('data-aact="ack"','Acknowledge','check')}${U.btn('data-aact="silence"','Silence 1 h','pause')}</span>`:'';
    return `<div class="row incrow" data-iid="${i.id}">${U.cc(i.resource)?U.flagOf(i.resource):`<span class="mark">${U.ic('warn')}</span>`}<span class="grow"><b class="clip">${esc(x.code)} · ${esc(title(i.rule))}</b><small class="clip" title="${sub.replace(/<[^>]+>/g,'')}">${sub}</small></span>${acts}${U.chip(isOpen?(i.severity==='critical'?'Open':'Open'):'Recovered',isOpen?(i.severity==='warning'?'warn':'bad'):'mint')}</div>${i.explanation?`<details class="incwhy" data-v="w${i.id}"><summary>${esc(i.explanation.likely_cause?'Likely cause: '+i.explanation.likely_cause:'What to check')}</summary>${window.IVMInsight?.explain(i.explanation,i.source||'the Mother server')||''}</details>`:''}`}).join('');
  const html=U.stack(U.tabs([['open','Open'],['recovered','Recovered']],amode,v=>'data-aact="amode" data-v="'+v+'"')
    +U.box(U.title(amode==='open'?(open.length?`${open.length} active incident${open.length>1?'s':''}`:'No open incidents'):'Recent recoveries')+(shown.length?U.rows(rowsH):`<p class="small">${amode==='open'?'Nothing needs attention.':'No recovered incident yet.'}</p>`)+'<p class="small">Opening requires sustained evidence with enough coverage; missing data never closes an incident.</p>')
    +U.btn('data-act="thresholds"','Alert thresholds','settings','wide'));
  if(el._h!==html){const was=[...el.querySelectorAll('details[open]')].map(d=>d.dataset.v);el._h=html;el.innerHTML=html;for(const d of el.querySelectorAll('details'))d.open=was.includes(d.dataset.v)}
  if(dv){const d=r.body.delivery||{},rows=r.body.outbox.slice(0,12);
    const h=U.title('Notification delivery')+(Object.keys(d).length?U.stats(Object.entries(d).map(([k,v])=>[esc(DSTATE[k]||k),v])):'<p class="small">Nothing queued yet.</p>')
      +(rows.length?U.rows(rows.map(o=>`<div class="row"><span class="grow"><b class="clip">${esc(o.kind)}${o.incident_id?' · INC-'+o.incident_id:''}</b><small>${o.delivered_ms?ago(o.delivered_ms):ago(o.created_ms)}${o.last_error?' · '+esc(o.last_error):''}</small></span>${U.chip(esc(DSTATE[o.state]||o.state),o.state==='delivered'?'mint':o.state==='failed'?'bad':'muted')}</div>`).join('')):'')
      +'<p class="small">Delivery over the Internet cannot be guaranteed exactly once. A timeout after sending is marked uncertain and is not resent. If this server is off or isolated, it cannot alert anyone; the gap is shown when it returns.</p>';
    if(dv._h!==h){dv._h=h;dv.innerHTML=h}}
}
// ------------------------------------------------------- Telegram Bot
// One page: status, pairing (token verified on the server, an expiring
// one-time code, owner confirms the chat), preferences, test message and a
// preview of the bot's real menu screens. The token is never shown again.
const BOTNAME=/^[A-Za-z0-9_]{5,32}$/;
let tg=null,pair=null,pairTimer=0,prevScreen='m:home';
// Neutral choices: UTC and fixed offsets; a stored name stays selectable.
const OFFS=['-10:00','-09:00','-08:00','-07:00','-06:00','-05:00','-04:00','-03:00','+00:00','+01:00','+02:00','+03:00','+03:30','+04:00','+04:30','+05:00','+05:30','+06:00','+07:00','+08:00','+09:00','+10:00','+12:00'];
function tzs(cur){const m=-new Date().getTimezoneOffset(),mine=(m<0?'-':'+')+String(Math.floor(Math.abs(m)/60)).padStart(2,'0')+':'+String(Math.abs(m)%60).padStart(2,'0'),l=[['','Automatic, by message language'],['UTC','UTC'],...[...new Set([...OFFS,mine])].filter(o=>o!=='+00:00').sort((a,b)=>parseFloat(a.replace(':','.'))-parseFloat(b.replace(':','.'))).map(o=>[o,'UTC'+o+(o===mine?' · this browser now':'')])];
  if(cur&&!l.some(x=>x[0]===cur))l.push([cur,cur]);return l}
function prefsForm(s){return `<form id="tgprefs" novalidate>
    <label>Message language<select name="language"><option value="en" ${s?.language!=='fa'?'selected':''}>English</option><option value="fa" ${s?.language==='fa'?'selected':''}>Persian</option></select></label>
    <label>Time zone for message times<select name="timezone">${tzs(s?.timezone).map(([v,l])=>`<option value="${v}" ${(s?.timezone||'')===v?'selected':''}>${l}</option>`).join('')}</select></label>
    <label class="row tgl"><span class="grow"><b>Healthy milestones</b><small>1 h … 30 days without incidents</small></span><input type="checkbox" role="switch" name="milestones" ${s?.milestones!==false?'checked':''}><i class="switch" aria-hidden="true"></i></label>
    <label class="row tgl"><span class="grow"><b>Daily report</b><small>Server and service health</small></span><input type="checkbox" role="switch" name="digest" ${s?.daily_digest?'checked':''}><i class="switch" aria-hidden="true"></i></label>
    <label>Daily summary after<select name="digest_hour">${Array.from({length:24},(_,h)=>`<option value="${h}" ${(s?.digest_hour_utc??5)===h?'selected':''}>${String(h).padStart(2,'0')}:00 UTC</option>`).join('')}</select></label>
    <label class="row tgl"><span class="grow"><b>Persian humor line</b><small>After the facts, Persian messages only</small></span><input type="checkbox" role="switch" name="humor" ${s?.humor?'checked':''}><i class="switch" aria-hidden="true"></i></label>
    ${s?'<button class="btn primary wide" type="submit">Save preferences</button>':''}</form>`}
const prefsOf=f=>({language:f.language.value,humor:f.humor.checked,milestones:f.milestones.checked,daily_digest:f.digest.checked,digest_hour_utc:+f.digest_hour.value,timezone:f.timezone.value});
function botLink(name){return BOTNAME.test(name||'')?`https://t.me/${name}`:null}
// A plain link tapped by the user: opens Telegram on iOS Safari and Android
// (no window.open after an await, which mobile browsers block).
function linkRow(url,label){return url?`<div class="flex wrap tgbtns"><a class="btn primary" href="${esc(url)}" target="_blank" rel="noopener noreferrer">${U.ic('bot')}${esc(label)}</a>${U.btn(`data-aact="copy" data-v="${esc(url)}"`,'Copy link','copy')}</div>`:'<p class="note ivm-warn">The bot has no valid username, so no link can be offered.</p>'}
function pairHtml(){
  const p=pair;
  if(!p||p.state==='none')return `<form id="tgpair" class="ivm-form" autocomplete="off" novalidate>
    <label>Bot token<input name="token" type="password" data-secret spellcheck="false" autocomplete="off" placeholder="${tg?.token_stored?'Stored — leave empty to use it':'From @BotFather'}"><small>Checked by this server with Telegram, then stored encrypted. Never shown again.</small></label>
    <div class="controls"><button class="primary" type="submit">Verify bot</button></div></form>`;
  if(p.state==='expired')return `<p class="note ivm-warn">The pairing code expired. Nothing was saved.</p><div class="controls"><button class="primary" data-aact="pairagain">Start again</button></div>`;
  const left=Math.max(0,Math.round((p.expires_ms-Date.now())/60000));
  if(p.state==='waiting')return `<ol class="tgsteps"><li><b>Bot verified:</b> @${esc(p.bot)}</li><li>Open the bot from the phone you want alerts on and press <b>Start</b>${linkRow(p.link,'Open @'+p.bot)}<small>Or send this code to the bot: <b class="tnum">${esc(p.code)}</b> · expires in ${left} min</small></li><li class="dim"><span class="busyline"></span>Waiting for the code…</li></ol><div class="controls"><button class="link" data-aact="paircancel">Cancel</button></div>`;
  return `<div class="tgfound"><p><b>Message received from ${esc(p.chat?.name)}</b><br><span class="dim">Only this private chat will receive alerts and can use the bot.</span></p>
    <details class="ivm-more"><summary>Message preferences</summary>${prefsForm(null)}</details>
    <div class="controls"><button class="primary" data-aact="pairok">Yes, this is me — connect</button><button class="secondary" data-aact="paircancel">Not me</button></div></div>`;
}
async function renderTelegram(){
  const el=by('tgSetup');if(!el)return;
  const r=await api('GET','api/v1/telegram');if(r.status!==200)return;tg=r.body;
  if(!pair){const q=await api('GET','api/v1/telegram/pair');pair=q.status===200?q.body:null}
  const s=tg.settings,st=tg.status;
  const pillCls=st?.state==='ok'?'isok':st?.state?'isbad':'unknown',pillTxt=st?.state==='ok'?'Connected':st?.state==='conflict'?'Conflict':st?.state==='error'?'Delivery problem':(s?.chat_id?'Paired · not checked yet':'Waiting');
  const head=(t,p,chip)=>`<div class="center"><div class="botpic">${U.ic('bot')}</div><h2>${t}</h2><p>${p}</p>${chip||''}</div>`;
  el.innerHTML=U.stack('<div class="two">'+(s?U.box(head('@'+esc(s.bot_username),`Paired with private chat ${'•'.repeat(4)}${esc(String(s.chat_id).slice(-3))}${st?.last_delivery_ms?' · last delivery '+ago(st.last_delivery_ms):''}`,U.chip(pillTxt,pillCls==='isok'?'mint':pillCls==='isbad'?'bad':'muted','bg'))
      +(st?.detail&&st.state!=='ok'?`<div class="notice"><span class="mark">${U.ic('warn')}</span><span class="grow">${esc(st.detail)}</span></div>`:'')
      +linkRow(botLink(s.bot_username),'Open Telegram')
      +`<div class="flex wrap tgbtns">${U.btn('data-aact="tgtest"','Send test message','bot')}${U.btn('data-aact="tgoff"','Disconnect','close','danger')}</div><div id="tgres" role="status" aria-live="polite"></div>`)
    :U.box(head('Connect Telegram','Get notified when a node goes offline or performance drops.')+`<div id="tgpairbox">${pairHtml()}</div><div id="tgres" role="status" aria-live="polite"></div>
      <details class="ivm-more"><summary>Enter the chat ID manually instead</summary><form id="tgform" autocomplete="off" novalidate>
      <label>Bot token<input name="token" type="password" data-secret spellcheck="false" autocomplete="off"></label><label>Numeric Telegram ID of your private chat<input name="chat_id" inputmode="numeric"></label>
      <button class="btn wide" type="submit">Connect and send test</button></form></details>`))
    +U.box(U.title('Notification preview','<span class="tag">Real bot text</span>')+'<div class="tgprev" id="tgprev" aria-live="polite"></div><p class="small">Nothing is sent. The bot answers only the paired private chat, read-only. Tokens, passwords, panel paths and subscription links never appear in messages.</p>')+'</div>'
    +(s?U.box(U.title('Notifications')+prefsForm(s)+'<div id="tgpres" role="status"></div>'):''));
  preview(prevScreen);
  if(pair?.state==='waiting')pollPair();
}
async function preview(screen){
  const el=by('tgprev');if(!el)return;prevScreen=screen;
  const lang=tg?.settings?.language==='fa'?'fa':'en';
  const r=await api('GET','api/v1/telegram/preview?screen='+encodeURIComponent(screen)+'&lang='+lang);if(r.status!==200||!by('tgprev'))return;
  el.innerHTML=`<div class="tgmsg" dir="auto"><small class="tglabel">Bot · ${esc(screen==='m:home'?'/menu':screen)}</small><pre>${esc(r.body.text)}</pre></div><div class="tgkb">${r.body.buttons.map(row=>`<div>${row.map(b=>`<button type="button" data-aact="tgscreen" data-v="${esc(b.data)}">${esc(b.text)}</button>`).join('')}</div>`).join('')}</div>`;
}
function pollPair(){clearTimeout(pairTimer);pairTimer=setTimeout(async()=>{if(!by('tgpairbox')||document.hidden){if(by('tgpairbox'))pollPair();return}
  const q=await api('GET','api/v1/telegram/pair');if(q.status!==200)return;const was=pair?.state;pair=q.body;
  if(pair.state!==was){by('tgpairbox').innerHTML=pairHtml();const L=tgLink();
    if(L&&pair.state==='found'){L.step('Waiting for pairing…',true).step('Confirming chat…').title('Confirm this chat')}
    if(L&&pair.state==='expired'){L.step('Waiting for pairing…',false).fail({title:'Pairing code expired',lines:['Nothing was saved.']})}}
  if(pair.state==='waiting')pollPair()},3000)}
// Telegram connection sequence (IVMFx.link). Steps advance only on real
// answers: token check, pairing message received, confirmed test message.
let tgL=null;
function tgLink(){let h=by('tglink');const box=by('tgpairbox');if(!h&&box){h=document.createElement('div');h.id='tglink';box.before(h)}if(!h)return null;
  if(!tgL||!tgL.el.isConnected)tgL=IVMFx.link(h,{kind:'telegram',to:'Telegram'});return tgL}
function tgDone(r){const L=tgLink();
  if(L){L.step('Confirming chat…',true);L.ok({title:'Telegram connected',lines:['<b>@'+esc(r.body.bot)+'</b>','Notifications enabled',r.body.test_message_id?'Test message delivered':'']});setTimeout(renderTelegram,2600)}
  else{by('tgSetup').innerHTML=`<section class="card full">${okAnim('Telegram connected','@'+r.body.bot+(r.body.test_message_id?' · test message delivered':''))}</section>`;setTimeout(renderTelegram,1800)}
  window.IVMFx?.confirm('Bot paired','ok','@'+r.body.bot)}
function okAnim(title,sub){return `<div class="okanim" role="status"><svg viewBox="0 0 64 64" width="64" height="64" aria-hidden="true"><path class="okpath" d="M6 40 L20 40 L26 24 L34 52 L40 32 L58 32"/><circle class="okring" cx="32" cy="32" r="18"/><path class="okcheck" d="M24 32l6 6 11-12"/></svg><b>${esc(title)}</b><span class="dim">${esc(sub)}</span></div>`}

const PF=[['cpu_open_pct','CPU opens at (%)'],['cpu_recover_pct','CPU recovers below (%)'],['mem_open_available_pct','Memory opens at available (%)'],['mem_recover_available_pct','Memory recovers above available (%)'],['disk_open_pct','Disk opens at used (%)'],['disk_recover_pct','Disk recovers below (%)'],['loss_open_pct','Packet loss opens at (%)'],['loss_recover_pct','Packet loss recovers below (%)'],['check_failures_to_open','Failed checks to open'],['config_failures_to_open','Failed configuration tests to open'],['panel_failures_to_open','Failed panel reads to open']];
async function renderThresholds(){
  const el=by('thresholds');if(!el)return;
  const r=await api('GET','api/v1/settings/alerts');if(r.status!==200)return;const p=r.body.profile;
  el.innerHTML=`<p class="note">An alert opens only after a sustained window with enough observations, and closes at its own lower threshold, so it does not flap. Policy ${esc(r.body.policy_version)}.</p>
  <form id="thform" novalidate>${PF.map(([k,l])=>`<label>${l}<input name="${k}" inputmode="decimal" value="${esc(p[k])}"></label>`).join('')}
  <div class="flex wrap">${U.btn('type="submit"','Save thresholds','check','primary').replace('type="button" ','')}${U.btn('data-aact="thdefault"','Restore defaults','refresh')}</div></form><div id="thres" role="status"></div>`;
  el._defaults=r.body.defaults;el._profile=p;names(r.body);el._rules=r.body;
  el.insertAdjacentHTML('beforeend','<details class="ivm-more" id="ruleBox"><summary>All alert rules, per server</summary><div id="ruleEd"></div></details>');rules('');
}
function names(b){for(const x of b.rules||[])titles[x.id]=x.title;for(const x of b.switches||[])titles[x[0]]=x[1]}
// Every rule can be switched off or given its own limits, for all servers or
// for one. An empty limit follows the setting for all servers.
const LEGACY={host_cpu:['cpu_open_pct','cpu_recover_pct'],host_memory:['mem_open_available_pct','mem_recover_available_pct'],host_disk:['disk_open_pct','disk_recover_pct']};
let scope='';
function rules(sc,msg=''){const el=by('ruleEd'),B=by('thresholds')._rules;if(!el)return;scope=sc;const p=B.profile.rules||{},at=k=>p[k+(sc?'@'+sc:'')]||{},all=k=>p[k]||{};
  const S=[['','All servers'],['mother','Mother server'],...(window.IVMInsight?.list()||[]).filter(s=>s.id).map(s=>[String(s.id),s.name])],own=['panel_read','node_down','nodes_multi','node_traffic','subscription_refresh','config_failure','certificate','notification_queue'];
  const lim=(x,w)=>{const L=LEGACY[x.id],i=w==='open'?0:1,base=all(x.id)[w]??(L?B.profile[L[i]]:x[w]);return sc||!L?`<label><small>${w==='open'?'Opens '+(x.up?'above':'below'):'Closes '+(x.up?'below':'above')}</small><input name="${w}:${x.id}" inputmode="decimal" placeholder="${esc(sc?base:x[w])}" value="${esc(at(x.id)[w]??'')}"></label>`:`<label><small>${w==='open'?'Opens':'Closes'}</small><input disabled value="${esc(base)}" title="Change it in the fields above"></label>`};
  const row=(k,t,u,x)=>{const on=at(k).enabled??all(k).enabled??true;return `<div class="rulerow"><label class="row tgl"><span class="grow"><b>${esc(t)}</b>${u?`<small>${esc(u)}</small>`:''}</span><input type="checkbox" role="switch" name="on:${k}" aria-label="${esc(t)}"${on?' checked':''}><i class="switch" aria-hidden="true"></i></label>${x&&x.unit!=='reachable'&&x.unit!=='up'?`<div class="rlim">${lim(x,'open')}${lim(x,'recover')}</div>`:''}</div>`};
  el.innerHTML=`<form id="ruleForm" novalidate><label>Applies to<select name="scope">${S.map(([v,t])=>`<option value="${esc(v)}"${v===sc?' selected':''}>${esc(t)}</option>`).join('')}</select></label>${sc?'<p class="small">Empty limits follow the setting for all servers.</p>':''}${B.rules.map(x=>row(x.id,x.title,x.unit==='reachable'||x.unit==='up'?'':x.unit,x)).join('')}${B.switches.filter(x=>!sc||!own.includes(x[0])).map(x=>row(x[0],x[1])).join('')}<div class="flex wrap mdelbtns"><button class="btn primary" type="submit">Save rules</button></div></form><p class="small" role="status">${esc(msg)}</p>`}
async function saveRules(f){const B=by('thresholds')._rules,p={...B.profile,rules:{...(B.profile.rules||{})}},sc=scope;
  for(const i of f.querySelectorAll('[name^="on:"]')){const id=i.name.slice(3),k=id+(sc?'@'+sc:''),o={},base=sc?(p.rules[id]?.enabled??true):true;if(i.checked!==base)o.enabled=i.checked;
    for(const w of ['open','recover']){const v=f.elements[w+':'+id]?.value.trim();if(v){if(!Number.isFinite(+v)){rules(sc,title(id)+': enter a number.');return}o[w]=+v}}
    if(Object.keys(o).length)p.rules[k]=o;else delete p.rules[k]}
  const r=await api('POST','api/v1/settings/alerts',p);if(r.status===200){B.profile=p;by('thresholds')._profile=p}rules(sc,r.status===200?'Saved. The rules apply from the next evaluation.':r.body.message||'Not saved. Try again.')}
document.addEventListener('change',e=>{if(e.target.name==='scope'&&e.target.form?.id==='ruleForm')rules(e.target.value)});
document.addEventListener('submit',e=>{if(e.target.id==='ruleForm'){e.preventDefault();saveRules(e.target)}});
const pad=n=>String(n).padStart(2,'0');
const localInput=ms=>{const d=new Date(ms);return `${d.getFullYear()}-${pad(d.getMonth()+1)}-${pad(d.getDate())}T${pad(d.getHours())}:${pad(d.getMinutes())}`};
async function renderMaint(){
  const el=by('maint');if(!el)return;
  const r=await api('GET','api/v1/maintenance');if(r.status!==200)return;
  const now=Date.now(),w=r.body.windows;
  el.innerHTML=`${U.title('Maintenance windows',r.body.active?U.chip('Active','warn'):'')}<p class="small">During a window, collection continues, new incidents are not opened and incident messages are not sent. Times use your local time zone.</p>
  ${w.length?U.rows(w.map(x=>`<div class="row" data-wid="${x.id}"><span class="grow"><b class="clip">${new Date(x.start_ms).toLocaleString('en-GB',{dateStyle:'medium',timeStyle:'short'})} – ${new Date(x.end_ms).toLocaleString('en-GB',{dateStyle:'medium',timeStyle:'short'})}</b><small>${x.note?esc(x.note):'No note'}${x.start_ms<=now&&x.end_ms>now?' · active now':''}</small></span>${U.btn('data-aact="wdel"','Remove','trash')}</div>`).join('')):''}
  <form id="mform" class="mform" novalidate><label>Starts<input type="datetime-local" name="start" value="${localInput(now+5*60000)}"></label><label>Ends<input type="datetime-local" name="end" value="${localInput(now+65*60000)}"></label><label>Note (optional)<input name="note" maxlength="120"></label><button class="btn primary wide" type="submit">Plan window</button></form><div id="mres" role="status"></div>`;
}
const REL='noopener noreferrer nofollow sponsored';
function sponsorCard(s,bust){
  const logo=s.has_logo?`<img class="sp-logo" alt="" width="48" height="48" src="api/v1/sponsor/logo?v=${bust||0}">`:'';
  const name=s.url?`<a href="${esc(s.url)}" rel="${REL}" target="_blank">${esc(s.name)}</a>`:esc(s.name);
  return `<div class="sp-card">${logo}<div><small>Sponsored</small><b>${name}</b>${s.description?`<p class="note">${esc(s.description)}</p>`:''}</div></div>`;
}
let spBust=0;
async function renderSponsor(){
  const el=by('sponsor');if(!el)return;
  const r=await api('GET','api/v1/sponsor');if(r.status!==200)return;const s=r.body;
  el.innerHTML=`<form id="spform" class="ivm-form" autocomplete="off" novalidate>
    <label class="inline"><input type="checkbox" name="enabled" ${s.enabled?'checked':''}> Show my own sponsor card instead</label>
    <div data-spfields ${s.enabled?'':'hidden'}>
    <p class="note">Your card replaces the INMAPP banner on the Overview; two banners are never shown together. The logo is stored on this server; nothing is loaded from or sent to sponsors. Contact: <a href="https://t.me/aqabolbol" rel="noopener noreferrer nofollow" target="_blank">@aqabolbol</a>.</p>
    <label>Name<input name="name" maxlength="48" value="${esc(s.name)}"></label>
    <label>Description<input name="description" maxlength="160" value="${esc(s.description)}"></label>
    <label>Link (https only, optional)<input name="url" inputmode="url" spellcheck="false" value="${esc(s.url)}"></label>
    <label>Logo (PNG, JPEG or WebP, up to 64 KiB)<input name="logo" type="file" accept="image/png,image/jpeg,image/webp"></label>
    ${s.has_logo?'<label class="inline"><input type="checkbox" name="droplogo"> Remove the current logo</label>':''}
    <div id="sppreview">${s.name?sponsorCard(s,spBust):''}</div></div>
    <div class="controls"><button class="secondary" type="submit">Save</button></div>
  </form><div id="spres" role="status" aria-live="polite"></div>`;
}
document.addEventListener('change',e=>{if(e.target.name==='enabled'&&e.target.form?.id==='spform')e.target.form.querySelector('[data-spfields]').hidden=!e.target.checked});
async function renderSysinfo(){
  const el=by('sysinfo');if(!el)return;
  const r=await api('GET','api/v1/settings');if(r.status!==200)return;const s=r.body,c=s.web?.certificate;
  el.innerHTML=`<dl class="ivm-kv">
  <dt>Version</dt><dd>IVM ${esc(s.version)}</dd>
  <dt>Dashboard</dt><dd><bdi>${esc(s.web?.origin||'')}</bdi> · TLS ${esc(s.web?.tls_mode||'')}</dd>
  ${c?`<dt>Certificate</dt><dd>${esc((c.subject_alt_names||[]).join(', '))} · issuer ${esc(c.issuer)} · expires ${esc(String(c.not_after).slice(0,10))}</dd>`:''}
  <dt>Session</dt><dd>signs out after inactivity · now until ${esc(String(s.session?.idle_expires_at||'').replace('T',' ').slice(0,16))} UTC</dd>
  <dt>Server sampling</dt><dd>every ${esc(String(s.monitoring?.host_interval_secs??'—'))} s</dd>
  <dt>Retention</dt><dd>${(s.retention||[]).map(x=>esc(x.what)+': '+esc(x.keep)).join(' · ')}</dd>
  <dt>Access recovery</dt><dd><code>${esc(s.recovery||'')}</code></dd>
  <dt>Diagnostics</dt><dd><code>sudo ivm diagnose</code></dd></dl>`;
}

document.addEventListener('submit',async e=>{
  const f=e.target;
  if(f.id==='tgform'){e.preventDefault();const b=f.querySelector('button[type=submit]');b.disabled=true;by('tgres').innerHTML='<p class="note busyline">Verifying the bot and sending a test message…</p>';
    try{const r=await api('POST','api/v1/telegram',{token:f.token.value.trim()||null,chat_id:Number(f.chat_id.value),approve:true});
      if(r.status===200)tgDone(r)
      else by('tgres').innerHTML=`<p class="note ivm-warn">${esc(r.body.message||r.body.error)}. Check the token and the ID, then try again.</p>`}finally{if(b.isConnected)b.disabled=false}}
  if(f.id==='tgpair'){e.preventDefault();const b=f.querySelector('button[type=submit]');b.disabled=true;by('tgres').innerHTML='';
    tgL=null;const L=tgLink();L?.title('Connecting to Telegram…').step('Connecting to Telegram…');
    try{const r=await api('POST','api/v1/telegram/pair',{token:f.token.value.trim()||null,approve:true});f.token.value='';
      if(r.status===200){pair=r.body;L?.step('Connecting to Telegram…',true).step('Verifying bot… @'+r.body.bot,true).step('Waiting for pairing…').title('Waiting for pairing…');by('tgpairbox').innerHTML=pairHtml();pollPair()}
      else{L?.step('Connecting to Telegram…',true).step('Verifying bot…',false).fail({title:'Bot not verified',lines:[esc(r.body.message||r.body.error)]});by('tgres').innerHTML=`<p class="note ivm-warn">${esc(r.body.message||r.body.error)}. Copy the token again from @BotFather and retry.</p>`}}
    catch(x){L?.fail({title:'Telegram not reachable',lines:[esc(x.message)]})}finally{if(b.isConnected)b.disabled=false}}
  if(f.id==='tgprefs'){e.preventDefault();const r=await api('POST','api/v1/telegram',{...prefsOf(f),chat_id:tg.settings.chat_id,approve:true});
    IVMFx.confirm(r.status===200?'Settings saved':'Not saved',r.status===200?'ok':'fail');by('tgpres').innerHTML=r.status===200?'<p class="note">Saved. A test message confirmed delivery.</p>':`<p class="note ivm-warn">${esc(r.body.message||r.body.error)}</p>`}
  if(f.id==='mform'){e.preventDefault();const r=await api('POST','api/v1/maintenance',{start_ms:new Date(f.start.value).getTime(),end_ms:new Date(f.end.value).getTime(),note:f.note.value.trim()});
    if(r.status===201)renderMaint();else by('mres').innerHTML=`<p class="note ivm-warn">${esc(r.body.message||r.body.error)}</p>`}
  if(f.id==='spform'){e.preventDefault();const b=f.querySelector('button[type=submit]');b.disabled=true;
    try{let logo=null;const file=f.logo.files[0];
      if(file){if(file.size>65536){by('spres').innerHTML='<p class="note ivm-warn">The logo is larger than 64 KiB.</p>';return}
        logo=await new Promise((ok,no)=>{const fr=new FileReader();fr.onload=()=>ok(String(fr.result).split(',')[1]||'');fr.onerror=no;fr.readAsDataURL(file)})}
      else if(f.droplogo?.checked)logo='';
      const r=await api('POST','api/v1/sponsor',{enabled:f.enabled.checked,name:f.name.value,description:f.description.value,url:f.url.value,logo});
      if(r.status===200){spBust=Date.now();await renderSponsor();by('spres').innerHTML='<p class="note">Saved.</p>';IVMFx.confirm('Sponsorship saved');document.dispatchEvent(new CustomEvent('ivm-sponsor-changed'))}
      else by('spres').innerHTML=`<p class="note ivm-warn">${esc(r.body.message||r.body.error)}</p>`}
    finally{b.disabled=false}}
  if(f.id==='thform'){e.preventDefault();const p={...by('thresholds')._profile};for(const[k]of PF)p[k]=Number(f[k].value);
    const r=await api('POST','api/v1/settings/alerts',p);IVMFx.confirm(r.status===200?'Thresholds updated':'Thresholds not saved',r.status===200?'ok':'fail');by('thres').innerHTML=r.status===200?'<p class="note">Saved. New thresholds apply from the next evaluation.</p>':`<p class="note ivm-warn">${esc(r.body.message||r.body.error)}</p>`}
});
document.addEventListener('click',async e=>{
  const b=e.target.closest('[data-aact]');if(!b)return;const a=b.dataset.aact;
  if(a==='tgtest'){b.disabled=true;const r=await api('POST','api/v1/telegram/test');b.disabled=false;if(r.status<300)IVMFx.confirm('Test message queued','ok','Delivery is shown once Telegram confirms it');by('tgres').innerHTML=r.status<300?'<p class="note">Test message queued. It is marked delivered under Alerts › Notification delivery only after Telegram confirms it.</p>':`<p class="note ivm-warn">${esc(r.body.message||r.body.error)}</p>`;return}
  if(a==='copy'){const v=b.dataset.v;try{await navigator.clipboard.writeText(v);b.textContent='Copied'}catch{const i=document.createElement('input');i.value=v;i.readOnly=true;b.replaceWith(i);i.select()}setTimeout(()=>{if(b.isConnected)b.textContent='Copy link'},1600);return}
  if(a==='tgscreen'){preview(b.dataset.v);return}
  if(a==='amode'){amode=b.dataset.v;renderIncidents();return}
  if(a==='paircancel'||a==='pairagain'){clearTimeout(pairTimer);if(a==='paircancel')await api('DELETE','api/v1/telegram/pair');pair={state:'none'};by('tgpairbox').innerHTML=pairHtml();return}
  if(a==='pairok'){b.disabled=true;const f=by('tgSetup').querySelector('#tgprefs');by('tgres').innerHTML='<p class="note busyline">Sending a test message to this chat…</p>';
    const r=await api('POST','api/v1/telegram/pair/confirm',{...(f?prefsOf(f):{}),chat_id:0,approve:true});
    if(r.status===200){clearTimeout(pairTimer);pair=null;tgDone(r)}
    else{b.disabled=false;tgLink()?.step('Confirming chat…',false).fail({title:'Not confirmed',lines:[esc(r.body.message||r.body.error)]});by('tgres').innerHTML=`<p class="note ivm-warn">${esc(r.body.message||r.body.error)}</p>`}return}
  if(a==='tgoff'){if(!confirm('Disconnect the bot and delete the stored token?'))return;await api('DELETE','api/v1/telegram');pair=null;return renderTelegram()}
  if(a==='thdefault'){const d=by('thresholds')._defaults;const r=await api('POST','api/v1/settings/alerts',d);if(r.status===200)renderThresholds();return}
  if(a==='wdel'){const w=b.closest('[data-wid]')?.dataset.wid;if(w){await api('DELETE','api/v1/maintenance/'+encodeURIComponent(w));renderMaint()}return}
  const id=b.closest('[data-iid]')?.dataset.iid;if(!id)return;
  if(a==='ack')await api('POST',`api/v1/incidents/${encodeURIComponent(id)}/ack`);
  if(a==='silence')await api('POST',`api/v1/incidents/${encodeURIComponent(id)}/silence`,{minutes:60});
  renderIncidents();
});
document.addEventListener('ivm-render',e=>{
  clearTimeout(timer);
  if(e.detail==='alerts'){renderMaint().catch(()=>{});const loop=()=>{renderIncidents().catch(()=>{});timer=setTimeout(loop,15000)};loop()}
  if(e.detail==='bot')renderTelegram().catch(()=>{});
  if(e.detail==='settings'){renderThresholds().catch(()=>{});renderSponsor().catch(()=>{});renderSysinfo().catch(()=>{})}
});
})();
