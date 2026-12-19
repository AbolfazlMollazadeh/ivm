"use strict";
// Alerts (incidents, acknowledgement, silence, delivery states) and the
// Settings additions (Telegram, alert thresholds, sponsor slot).
(()=>{
const by=id=>document.getElementById(id);
const esc=x=>String(x??'').replace(/[&<>"']/g,c=>({'&':'&amp;','<':'&lt;','>':'&gt;','"':'&quot;',"'":'&#39;'}[c]));
const ago=ms=>{if(!ms)return '—';const s=Math.max(0,Math.round((Date.now()-ms)/1000));return s<60?s+' s ago':s<3600?Math.round(s/60)+' min ago':s<172800?Math.round(s/3600)+' h ago':Math.round(s/86400)+' d ago'};
const dur=ms=>{const m=Math.max(1,Math.round(ms/60000));return m<60?m+' min':m<2880?Math.floor(m/60)+' h '+(m%60)+' min':Math.floor(m/1440)+' d'};
const RULE={host_cpu:'CPU pressure',host_memory:'Low memory',host_disk:'Disk almost full',host_io:'Disk I/O pressure',check_failure:'Target unreachable',packet_loss:'Packet loss',panel_read:'Panel connection lost',node_down:'Node disconnected',node_traffic:'Node traffic drop',nodes_multi:'Several nodes down',subscription_refresh:'Subscription refresh failing',config_failure:'Configuration failing',certificate:'Certificate renewal due',notification_queue:'Notification queue stuck'};
const DSTATE={pending:'Pending',delivered:'Delivered',expired:'Expired',uncertain:'Uncertain (may have been delivered)',failed:'Failed',dropped:'Dropped (queue full)',grouped:'Delivered in a summary'};
let csrf='',timer=0;
async function token(){if(csrf)return csrf;const r=await fetch('api/v1/session',{credentials:'same-origin',cache:'no-store'});if(r.status===401){document.dispatchEvent(new CustomEvent('ivm-session-expired'));throw new Error('signed out')}csrf=(await r.json()).csrf||'';return csrf}
async function api(method,path,body){const h={'Accept':'application/json'};if(method!=='GET'){h['X-CSRF-Token']=await token();h['Content-Type']='application/json'}const r=await fetch(path,{method,headers:h,credentials:'same-origin',cache:'no-store',body:body?JSON.stringify(body):undefined});if(r.status===401){document.dispatchEvent(new CustomEvent('ivm-session-expired'));throw new Error('signed out')}let j={};try{j=await r.json()}catch{}return {status:r.status,body:j}}

function ev(e){if(!e)return '';const p=[];if(e.detail)p.push(esc(e.detail));if(e.value!=null)p.push(`${esc(e.value)} ${esc(e.unit)} (threshold ${esc(e.threshold)})`);if(e.coverage_pct!=null)p.push(`coverage ${esc(e.coverage_pct)}%, ${e.observations} observations`);return p.join(' · ')}

async function renderIncidents(){
  const el=by('incList'),dv=by('deliv');if(!el)return;
  const r=await api('GET','api/v1/incidents');if(r.status!==200)return;
  const list=r.body.incidents;
  const open=list.filter(x=>x.incident.state==='open');
  el.innerHTML=`<h2>Incidents</h2><p class="note">${open.length?open.length+' open':'No open incidents'}. Opening requires sustained evidence with enough coverage; missing data never closes an incident.</p>`+
  (list.length?'<div class="ivm-table"><table><thead><tr><th>Incident</th><th>State</th><th>Evidence</th><th>Duration</th><th></th></tr></thead><tbody>'+list.slice(0,60).map(x=>{const i=x.incident,isOpen=i.state==='open';
    const silenced=i.silence_until_ms&&i.silence_until_ms>Date.now();
    return `<tr data-iid="${i.id}"><td><b>${esc(x.code)}</b> ${esc(RULE[i.rule]||i.rule)}<small>${esc(i.resource)} · ${esc(i.severity)}</small></td>
    <td><span class="pill ${isOpen?'isbad':'isok'}"><i class="dot ${isOpen?'':'go'}"></i>${isOpen?'Open':'Resolved'}</span>${i.ack_ms?'<small>acknowledged '+ago(i.ack_ms)+'</small>':''}${silenced?'<small>silenced until '+new Date(i.silence_until_ms).toLocaleTimeString('en-US',{hour:'2-digit',minute:'2-digit'})+'</small>':''}</td>
    <td>${ev(isOpen?i.last_evidence:(i.recover_evidence||i.last_evidence))}${i.open_evidence?.next_check&&isOpen?'<small>Next check: '+esc(i.open_evidence.next_check)+'</small>':''}</td>
    <td>${dur((i.resolved_ms||Date.now())-i.opened_ms)}<small>opened ${ago(i.opened_ms)}</small></td>
    <td>${isOpen?`${i.ack_ms?'':'<button data-aact="ack">Acknowledge</button>'} <button data-aact="silence">Silence 1 h</button>`:''}</td></tr>`}).join('')+'</tbody></table></div>':'');
  if(dv){const d=r.body.delivery||{};const rows=r.body.outbox.slice(0,12);
    dv.innerHTML=`<h2>Notification delivery</h2><p class="note">${Object.keys(d).length?Object.entries(d).map(([k,v])=>`${esc(DSTATE[k]||k)}: ${v}`).join(' · '):'Nothing queued yet.'}</p><p class="note">Delivery over the Internet cannot be guaranteed exactly once. A timeout after sending is marked uncertain and is not resent. If this server is off or isolated, it cannot alert anyone; the gap is shown when it returns.</p>`+
    (rows.length?'<ul>'+rows.map(o=>`<li>${esc(o.kind)}${o.incident_id?' · INC-'+o.incident_id:''} — ${esc(DSTATE[o.state]||o.state)} ${o.delivered_ms?ago(o.delivered_ms):ago(o.created_ms)}${o.last_error?' · '+esc(o.last_error):''}</li>`).join('')+'</ul>':'')}
}

async function renderTelegram(){
  const el=by('tgSetup');if(!el)return;
  const r=await api('GET','api/v1/telegram');if(r.status!==200)return;
  const s=r.body.settings,st=r.body.status;
  el.innerHTML=`<h2>Telegram notifications</h2>
  ${s?`<p class="note"><span class="pill ${st?.state==='ok'?'isok':st?.state?'isbad':'unknown'}"><i class="dot ${st?.state==='ok'?'go':''}"></i>${st?.state==='ok'?'Connected':st?.state==='conflict'?'Conflict':st?.state==='error'?'Delivery problem':'Waiting'}</span> @${esc(s.bot_username)} · chat ${esc(s.chat_id)}${st?.detail&&st.state!=='ok'?'<br>'+esc(st.detail):''}${st?.last_delivery_ms?'<br>Last delivery '+ago(st.last_delivery_ms):''}</p>`:'<p class="note">Two fields: the bot token from @BotFather and your numeric Telegram ID (send any message to @MyIDBot or a similar bot to see it). Then open your bot and send /start once.</p>'}
  <form id="tgform" class="ivm-form" autocomplete="off" novalidate>
    <label>Bot token<input name="token" type="password" spellcheck="false" placeholder="${r.body.token_stored?'Stored — leave empty to keep':'123456:ABC…'}"><small>Stored encrypted; never shown again.</small></label>
    <label>Your numeric Telegram ID<input name="chat_id" inputmode="numeric" value="${s?esc(s.chat_id):''}"></label>
    <label>Message language<select name="language"><option value="en" ${s?.language!=='fa'?'selected':''}>English</option><option value="fa" ${s?.language==='fa'?'selected':''}>Persian</option></select></label>
    <label class="inline"><input type="checkbox" name="humor" ${s?.humor?'checked':''}> Persian Humor Mode (adds one light line after the facts)</label>
    <label class="inline"><input type="checkbox" name="milestones" ${s?.milestones!==false?'checked':''}> Healthy milestones (1 h … 30 days without incidents)</label>
    <label class="inline"><input type="checkbox" name="digest" ${s?.daily_digest?'checked':''}> Daily summary</label>
    <label>Time zone for message times<select name="timezone">${[['','Automatic (Tehran for Persian, UTC for English)'],['Asia/Tehran','Asia/Tehran (UTC+03:30)'],['UTC','UTC'],['Asia/Dubai','Asia/Dubai (UTC+04:00)'],['Europe/Istanbul','Europe/Istanbul (UTC+03:00)'],['Asia/Kabul','Asia/Kabul (UTC+04:30)']].map(([v,l])=>`<option value="${v}" ${(s?.timezone||'')===v?'selected':''}>${l}</option>`).join('')}</select></label>
    <label>Send the daily summary after (UTC)<select name="digest_hour">${Array.from({length:24},(_,h)=>`<option value="${h}" ${(s?.digest_hour_utc??5)===h?'selected':''}>${String(h).padStart(2,'0')}:00 UTC</option>`).join('')}</select></label>
    <div class="controls"><button class="primary" type="submit">${s?'Save and send test':'Connect and send test'}</button>${s?'<button type="button" data-aact="tgtest">Queue test</button><button type="button" data-aact="tgoff">Turn off</button>':''}</div>
  </form><div id="tgres" role="status" aria-live="polite"></div>
  <p class="note">The bot answers only your private chat, read-only: /menu /status /server /network /panels /nodes /subs /alerts /today /help. Menus use buttons, updated in place.</p>`;
}

const PF=[['cpu_open_pct','CPU opens at (%)'],['cpu_recover_pct','CPU recovers below (%)'],['mem_open_available_pct','Memory opens at available (%)'],['mem_recover_available_pct','Memory recovers above available (%)'],['disk_open_pct','Disk opens at used (%)'],['disk_recover_pct','Disk recovers below (%)'],['loss_open_pct','Packet loss opens at (%)'],['loss_recover_pct','Packet loss recovers below (%)'],['check_failures_to_open','Failed checks to open'],['config_failures_to_open','Failed configuration tests to open'],['panel_failures_to_open','Failed panel reads to open']];
async function renderThresholds(){
  const el=by('thresholds');if(!el)return;
  const r=await api('GET','api/v1/settings/alerts');if(r.status!==200)return;const p=r.body.profile;
  el.innerHTML=`<h2>Alert thresholds</h2><p class="note">Sustained windows need at least 80% coverage and 3 observations. Recovery uses its own lower threshold to avoid flapping. Policy version ${esc(r.body.policy_version)}.</p>
  <form id="thform" class="ivm-form" novalidate>${PF.map(([k,l])=>`<label>${l}<input name="${k}" inputmode="decimal" value="${esc(p[k])}"></label>`).join('')}
  <div class="controls"><button class="primary" type="submit">Save thresholds</button><button type="button" data-aact="thdefault">Restore defaults</button></div></form><div id="thres" role="status"></div>`;
  el._defaults=r.body.defaults;el._profile=p;
}
const pad=n=>String(n).padStart(2,'0');
const localInput=ms=>{const d=new Date(ms);return `${d.getFullYear()}-${pad(d.getMonth()+1)}-${pad(d.getDate())}T${pad(d.getHours())}:${pad(d.getMinutes())}`};
async function renderMaint(){
  const el=by('maint');if(!el)return;
  const r=await api('GET','api/v1/maintenance');if(r.status!==200)return;
  const now=Date.now(),w=r.body.windows;
  el.innerHTML=`<h2>Maintenance windows</h2><p class="note">${r.body.active?'<b>Maintenance is active.</b> ':''}During a window, collection continues, new incidents are not opened and incident messages are not sent. Times use your local time zone.</p>
  ${w.length?'<ul>'+w.map(x=>`<li data-wid="${x.id}">${new Date(x.start_ms).toLocaleString('en-US')} – ${new Date(x.end_ms).toLocaleString('en-US')}${x.note?' · '+esc(x.note):''}${x.start_ms<=now&&x.end_ms>now?' · <b>active</b>':''} <button data-aact="wdel">Remove</button></li>`).join('')+'</ul>':''}
  <form id="mform" class="ivm-form" novalidate><label>Starts<input type="datetime-local" name="start" value="${localInput(now+5*60000)}"></label><label>Ends<input type="datetime-local" name="end" value="${localInput(now+65*60000)}"></label><label>Note (optional)<input name="note" maxlength="120"></label><div class="controls"><button class="primary" type="submit">Plan window</button></div></form><div id="mres" role="status"></div>`;
}
const REL='noopener noreferrer nofollow sponsored';
function sponsorCard(s,bust){
  const logo=s.has_logo?`<img class="sp-logo" alt="" width="48" height="48" src="api/v1/sponsor/logo?v=${bust||0}">`:'';
  const name=s.url?`<a href="${esc(s.url)}" rel="${REL}" target="_blank">${esc(s.name)}</a>`:esc(s.name);
  return `<div class="sp-card">${logo}<div><small>Sponsored</small><b>${name}</b>${s.description?`<p class="note">${esc(s.description)}</p>`:''}</div></div>`;
}
let spBust=0;
async function renderSponsorSlot(){
  const el=by('sponsorSlot');if(!el)return;
  const r=await api('GET','api/v1/sponsor');if(r.status!==200||!r.body.enabled){el.hidden=true;return}
  el.innerHTML=sponsorCard(r.body,spBust);el.hidden=false;
}
async function renderSponsor(){
  const el=by('sponsor');if(!el)return;
  const r=await api('GET','api/v1/sponsor');if(r.status!==200)return;const s=r.body;
  el.innerHTML=`<h2>Sponsorship</h2>
  <p class="note">Optional card on the Overview page. Nothing is loaded from or sent to sponsors: the logo is stored on this server, there is no script and no tracking. Sponsorship contact: <a href="https://t.me/aqabolbol" rel="noopener noreferrer nofollow" target="_blank">@aqabolbol</a>.</p>
  <form id="spform" class="ivm-form" autocomplete="off" novalidate>
    <label class="inline"><input type="checkbox" name="enabled" ${s.enabled?'checked':''}> Show the sponsor card</label>
    <label>Name<input name="name" maxlength="48" value="${esc(s.name)}"></label>
    <label>Description<input name="description" maxlength="160" value="${esc(s.description)}"></label>
    <label>Link (https only, optional)<input name="url" inputmode="url" spellcheck="false" value="${esc(s.url)}" placeholder="https://example.com"></label>
    <label>Logo (PNG, JPEG or WebP, up to 64 KiB)<input name="logo" type="file" accept="image/png,image/jpeg,image/webp"></label>
    ${s.has_logo?'<label class="inline"><input type="checkbox" name="droplogo"> Remove the current logo</label>':''}
    <div class="controls"><button class="primary" type="submit">Save</button></div>
  </form><div id="spres" role="status" aria-live="polite"></div>
  <h3>Preview</h3><div id="sppreview">${s.name?sponsorCard(s,spBust):'<p class="note">No sponsor configured.</p>'}</div>`;
}
async function renderSysinfo(){
  const el=by('sysinfo');if(!el)return;
  const r=await api('GET','api/v1/settings');if(r.status!==200)return;const s=r.body,c=s.web?.certificate;
  el.innerHTML=`<h2>System</h2><dl class="ivm-kv">
  <dt>Version</dt><dd>IVM ${esc(s.version)}</dd>
  <dt>Dashboard</dt><dd><bdi>${esc(s.web?.origin||'')}</bdi> · TLS ${esc(s.web?.tls_mode||'')}</dd>
  ${c?`<dt>Certificate</dt><dd>${esc((c.subject_alt_names||[]).join(', '))} · issuer ${esc(c.issuer)} · expires ${esc(c.not_after)}</dd>`:''}
  <dt>Session</dt><dd>idle expiry ${esc(s.session?.idle_expires_at||'')}</dd>
  <dt>Server refresh interval</dt><dd>every ${esc(String(s.monitoring?.host_interval_secs??'—'))} s (change with <code>sudo ivm</code> › Settings › Server Refresh Interval)</dd>
  <dt>Retention</dt><dd>${(s.retention||[]).map(x=>esc(x.what)+': '+esc(x.keep)).join(' · ')}</dd>
  <dt>Access recovery</dt><dd><code>${esc(s.recovery||'')}</code></dd>
  <dt>Diagnostics</dt><dd><code>sudo ivm diagnose</code></dd></dl>`;
}

document.addEventListener('submit',async e=>{
  const f=e.target;
  if(f.id==='tgform'){e.preventDefault();const b=f.querySelector('button[type=submit]');b.disabled=true;by('tgres').innerHTML='<p class="note">Verifying the bot and sending a test message…</p>';
    try{const r=await api('POST','api/v1/telegram',{token:f.token.value.trim()||null,chat_id:Number(f.chat_id.value),language:f.language.value,humor:f.humor.checked,milestones:f.milestones.checked,daily_digest:f.digest.checked,digest_hour_utc:+f.digest_hour.value,timezone:f.timezone.value,approve:true});
      by('tgres').innerHTML=r.status===200?`<p class="note"><span class="pill isok"><i class="dot go"></i>Delivered</span> Test message ${esc(r.body.test_message_id)} sent by @${esc(r.body.bot)}.</p>`:`<p class="note ivm-warn">${esc(r.body.message||r.body.error)}</p>`;
      if(r.status===200)setTimeout(renderTelegram,600)}finally{b.disabled=false}}
  if(f.id==='mform'){e.preventDefault();const r=await api('POST','api/v1/maintenance',{start_ms:new Date(f.start.value).getTime(),end_ms:new Date(f.end.value).getTime(),note:f.note.value.trim()});
    if(r.status===201)renderMaint();else by('mres').innerHTML=`<p class="note ivm-warn">${esc(r.body.message||r.body.error)}</p>`}
  if(f.id==='spform'){e.preventDefault();const b=f.querySelector('button[type=submit]');b.disabled=true;
    try{let logo=null;const file=f.logo.files[0];
      if(file){if(file.size>65536){by('spres').innerHTML='<p class="note ivm-warn">The logo is larger than 64 KiB.</p>';return}
        logo=await new Promise((ok,no)=>{const fr=new FileReader();fr.onload=()=>ok(String(fr.result).split(',')[1]||'');fr.onerror=no;fr.readAsDataURL(file)})}
      else if(f.droplogo?.checked)logo='';
      const r=await api('POST','api/v1/sponsor',{enabled:f.enabled.checked,name:f.name.value,description:f.description.value,url:f.url.value,logo});
      if(r.status===200){spBust=Date.now();await renderSponsor();by('spres').innerHTML='<p class="note">Saved.</p>'}
      else by('spres').innerHTML=`<p class="note ivm-warn">${esc(r.body.message||r.body.error)}</p>`}
    finally{b.disabled=false}}
  if(f.id==='thform'){e.preventDefault();const p={...by('thresholds')._profile};for(const[k]of PF)p[k]=Number(f[k].value);
    const r=await api('POST','api/v1/settings/alerts',p);by('thres').innerHTML=r.status===200?'<p class="note">Saved. New thresholds apply from the next evaluation.</p>':`<p class="note ivm-warn">${esc(r.body.message||r.body.error)}</p>`}
});
document.addEventListener('click',async e=>{
  const b=e.target.closest('[data-aact]');if(!b)return;const a=b.dataset.aact;
  if(a==='tgtest'){await api('POST','api/v1/telegram/test');by('tgres').innerHTML='<p class="note">Queued. See Alerts › Notification delivery for the result.</p>';return}
  if(a==='tgoff'){if(!confirm('Turn off Telegram notifications and delete the stored token?'))return;await api('DELETE','api/v1/telegram');return renderTelegram()}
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
  if(e.detail==='settings'){renderTelegram().catch(()=>{});renderThresholds().catch(()=>{});renderSponsor().catch(()=>{});renderSysinfo().catch(()=>{})}
  if(e.detail==='home')renderSponsorSlot().catch(()=>{});
});
})();
