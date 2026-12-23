"use strict";
// Settings: appearance, monitoring, access and system. Each row opens one
// small dialog; nothing here is needed for daily use.
(()=>{
const U=window.UI,A=window.IVMApp,by=id=>document.getElementById(id),esc=U.esc;
let al=null,mw=null,sub=null,sys=null,geo=null;
const j=p=>U.get(p).catch(()=>null);
const dest=()=>!sub?'—':sub.destination_mode==='automatic'?'Automatic':sub.destination_mode==='custom'?'Custom':(sub.destination_presets||[]).find(p=>p.id===sub.destination_mode)?.label||'—';
A.page('settings',{ready:()=>!!sys,async load(){[sys,al,mw,sub,geo]=await Promise.all([U.get('api/v1/settings'),j('api/v1/settings/alerts'),j('api/v1/maintenance'),j('api/v1/subscriptions'),j('api/v1/geoip')])},
  html(_,st){
    if(!sys)return st.failed?A.lost('The settings'):'';const same=al&&JSON.stringify(al.profile)===JSON.stringify(al.defaults),w=(mw?.windows||[]).length;
    const S=(k,t,v)=>U.setting('data-set="'+k+'"',t,v),g=(t,x)=>U.box('<h2>'+t+'</h2><div class="rows">'+x+'</div>');
    return '<div class="cols">'+g('Appearance','<div class="row"><b class="grow">Theme</b>'+U.tabs([['system','System'],['light','Light'],['dark','Dark']],IVMTheme.pref(),v=>'data-theme-pref="'+v+'"')+'</div>'+S('zone','Time zone',esc(U.tz())))
      +g('Alerts',U.setting('data-goto="bot"','Telegram messages','Open')+S('maint','Pause alerts during maintenance',mw?.active?'Active now':w?w+' planned':'None'))
      +g('Access',S('code','Access code','Change')+S('backup','Backup','Create')+U.setting('data-act="logout"','Sign out','This browser'))
      +g('System',S('about','About this server','IVM '+esc(sys.version)))+'</div>'
      +'<details class="card pad more" data-k="adv"><summary>Advanced settings</summary><p class="small">The defaults fit most servers. Change these only if you have a reason.</p><div class="rows">'+S('limits','When alerts open',al?(same?'Default':'Changed'):'—')+S('dest','Website used to test VPN configurations',esc(dest()))+(geo?S('geo','Countries of nodes',geo.auto_update?'Updated automatically':'Manual'):'')+'</div></details>'}});

const F=(l,i)=>'<label class="fl"><span class="lab">'+l+'</span>'+i+'</label>',save=(t='Save')=>'<div id="setRes" role="alert"></div><button class="btn primary wide" type="submit">'+t+'</button>';
const say=(t,c)=>{const e=by('setRes');if(e)e.innerHTML=U.note(esc(t),c)};
const PF=[['CPU use above, %','cpu_open_pct','cpu_recover_pct'],['Free memory below, %','mem_open_available_pct','mem_recover_available_pct'],['Disk use above, %','disk_open_pct','disk_recover_pct'],['Packet loss above, %','loss_open_pct','loss_recover_pct']],PN=[['Failed checks in a row of a monitor','check_failures_to_open'],['Failed tests in a row of a configuration','config_failures_to_open'],['Failed reads in a row of a VPN panel','panel_failures_to_open']];
const pad=n=>String(n).padStart(2,'0'),local=ms=>{const d=new Date(ms);return d.getFullYear()+'-'+pad(d.getMonth()+1)+'-'+pad(d.getDate())+'T'+pad(d.getHours())+':'+pad(d.getMinutes())};
const ZONES=['UTC','Europe/London','Europe/Berlin','Europe/Istanbul','Europe/Moscow','Asia/Dubai','Asia/Tehran','Asia/Kolkata','Asia/Singapore','Asia/Shanghai','Asia/Tokyo','Australia/Sydney','America/New_York','America/Chicago','America/Los_Angeles','America/Sao_Paulo'];
const SHEET={
  zone(){let own='';try{own=localStorage.getItem('ivm-tz')||''}catch{}const all=[...new Set([...(own?[own]:[]),...ZONES])];
    A.show('Time zone','<form data-setf="zone">'+F('Charts and event times','<select name="tz"><option value="">Same as this browser</option>'+all.map(z=>'<option'+(z===own?' selected':'')+'>'+esc(z)+'</option>').join('')+'</select>')+save()+'</form>')},
  limits(){if(!al)return;const p=al.profile,I=k=>'<input name="'+k+'" inputmode="decimal" aria-label="'+k.replace(/_/g,' ')+'" value="'+esc(p[k])+'">';
    A.show('When alerts open','<form data-setf="limits" novalidate><p class="small">An alert opens when a value stays past the first limit, and ends when it is back at the second. Stricter limits mean more messages; looser ones mean that you hear about problems later.</p><div class="limits"><span></span><small>Opens</small><small>Ends</small>'+PF.map(([l,a,b])=>'<span>'+l+'</span>'+I(a)+I(b)).join('')+PN.map(([l,k])=>'<span>'+l+'</span><div class="two">'+I(k)+'</div>').join('')+'</div>'+save()+U.btn('data-set="limits-default"','Restore defaults','','wide')+'</form>')},
  maint(){const now=Date.now(),W=mw?.windows||[];
    A.show('Pause alerts during maintenance','<p class="small">Plan this before you restart or update something. Checks continue, but no alert opens and no message is sent, <b>also not for a real outage in that time</b>.</p>'+(W.length?'<div class="rows">'+W.map(x=>'<div class="row"><span class="grow"><b>'+U.time(x.start_ms,true)+' to '+U.time(x.end_ms,true)+'</b><small>'+esc(x.note||'')+(x.start_ms<=now&&x.end_ms>now?' Active now':'')+'</small></span>'+U.sq('data-set="wdel" data-id="'+esc(x.id)+'"','trash','Remove')+'</div>').join('')+'</div>':'')
      +'<form data-setf="maint" novalidate><div class="fgrid">'+F('Starts','<input type="datetime-local" name="start" value="'+local(now+3e5)+'">')+F('Ends','<input type="datetime-local" name="end" value="'+local(now+39e5)+'">')+'</div>'+F('Note <em>optional</em>','<input name="note" maxlength="120">')+save('Pause alerts')+'</form>')},
  dest(){if(!sub)return;const m=sub.destination_mode,d=sub.destination,c=m==='custom';
    A.show('Website used to test VPN configurations','<form data-setf="dest" novalidate><p class="small">To test a configuration, IVM sends one small HTTPS request through it to this address. Automatic is right for almost everyone; a page that is down makes every test unclear. No subscription link, credential or configuration data is sent.</p>'+F('Destination','<select name="mode"><option value="auto">Automatic</option>'+(sub.destination_presets||[]).slice(1).map(p=>'<option value="'+esc(p.id)+'"'+(m===p.id?' selected':'')+'>'+esc(p.label)+'</option>').join('')+'<option value="custom"'+(c?' selected':'')+'>Custom HTTPS address</option></select>')
      +'<div data-custom'+(c?'':' hidden')+'>'+F('HTTPS address','<input name="url" inputmode="url" spellcheck="false" autocapitalize="off" placeholder="https://example.com/health" value="'+(c?esc(d.url):'')+'">')+'<div class="fgrid">'+F('Expected status','<input name="status" inputmode="numeric" value="'+(c?d.expect_status:200)+'">')+F('Expected text <em>optional</em>','<input name="marker" value="'+(c?esc(d.marker||''):'')+'">')+'</div></div>'+save()+'</form>')},
  code(){A.show('Change access code','<form data-setf="code" autocomplete="off"><p class="small">This is the code you sign in with. Every browser, including this one, is signed out afterwards.</p>'+F('Current code','<input name="current" type="password" inputmode="numeric" autocomplete="current-password" required>')+F('New code, 8 to 32 digits','<input name="new" type="password" inputmode="numeric" autocomplete="new-password" pattern="[0-9]{8,32}" required>')+F('Repeat the new code','<input name="again" type="password" inputmode="numeric" autocomplete="new-password" required>')+save('Change code')+'</form>')},
  backup(){A.show('Backup','<form data-setf="backup"><p>Writes a copy of the database, configuration, keys and certificates to the backups folder of the server. It is not downloaded through the browser, because it contains the master key.</p>'+save('Create backup now')+'</form>')},
  about(){const s=sys,c=s.web?.certificate;A.show('About this server',U.stats([['Version','IVM '+esc(s.version)],['Name',esc(s.observer?.label)],['Dashboard',esc(s.web?.origin||'')],...(c?[['Certificate','Expires '+esc(String(c.not_after).slice(0,10))],['Issued by',esc(c.issuer)]]:[]),['Measures every',(s.monitoring?.host_interval_secs??'—')+' s'],...(s.retention||[]).map(x=>[esc(x.what[0].toUpperCase()+x.what.slice(1)),esc(x.keep)])])+'<h3>In the terminal</h3>'+IVMDiag.cmd(s.recovery||'sudo ivm auth reset')+IVMDiag.cmd('sudo ivm diagnose'))},
  geo(){const g=geo;A.show('Countries of nodes','<p class="small">IVM looks up the country of a node in a table on this server. No address is sent anywhere.</p><div class="rows">'+U.toggle('data-set="geo-auto"','Update the table automatically','Daily, only signed releases',g.auto_update)+U.toggle('data-set="geo-dns"','Look up host names of nodes','A DNS query; IVM never connects to the address',g.resolve_hostnames)+'</div>'+U.stats([['Table',esc(g.package+' '+g.version)],['Last check',g.running?'Running':g.last_check_ms?U.ago(g.last_check_ms)+(g.last_error?', failed':''):'Never']])+U.btn('data-set="geo-check"','Check for an update','refresh','wide'))},
};
const reopen=async k=>{await A.run();if(by('sheet').open)SHEET[k]()};
const SAVE={
  async zone(f){U.setTz(f.tz.value);by('sheet').close();A.paint(true)},
  async limits(f){const p={...al.profile};for(const k of [...PF.flatMap(x=>x.slice(1)),...PN.map(x=>x[1])]){const v=Number(f.elements[k].value);if(!f.elements[k].value.trim()||!Number.isFinite(v))return say('Enter a number in every field.');p[k]=v}return post('api/v1/settings/alerts',p,'Limits saved')},
  async maint(f){const r=await U.api('POST','api/v1/maintenance',{start_ms:new Date(f.start.value).getTime(),end_ms:new Date(f.end.value).getTime(),note:f.note.value.trim()});if(!r.ok)return say(r.body.message||'The window could not be planned.');A.toast('Maintenance planned');return reopen('maint')},
  async dest(f){const m=f.mode.value,p='api/v1/settings/test-destination',r=m==='auto'?await U.api('DELETE',p):await U.api('POST',p,m==='custom'?{url:f.url.value.trim(),expect_status:+f.status.value||200,marker:f.marker.value.trim()||null,echo_nonce:sub.destination_mode==='custom'&&!!sub.destination.echo_nonce,approve:true}:{preset:m,approve:true});done(r,'Test destination saved')},
  async code(f){if(f.new.value!==f.again.value)return say('The new codes do not match.');const r=await U.api('POST','api/v1/auth/code',{current:f.current.value,new:f.new.value});
    if(r.ok){A.toast('Access code changed. Signing out…');by('sheet').close();setTimeout(()=>location.replace('login'),1400);return}say(r.status===401?'The current code is not correct.':r.status===429?'Too many attempts. Try again in '+(r.body.retry_after_seconds||60)+' s.':r.body.message||'The code was not changed.')},
  async backup(){const r=await U.api('POST','api/v1/backup');say(r.ok?'Saved as '+r.body.file+' in '+r.body.directory+'.':r.body.message||'The backup was not written.',r.ok?'nok':undefined);if(r.ok)A.toast('Backup created')},
};
function done(r,t){if(!r.ok)return say(r.body.message||'Not saved. Try again.');by('sheet').close();A.toast(t);A.run()}
const post=async(p,b,t)=>done(await U.api('POST',p,b),t);
document.addEventListener('submit',async e=>{const k=e.target.dataset.setf;if(!k)return;e.preventDefault();const f=e.target,b=f.querySelector('[type=submit]');b.disabled=true;by('setRes').innerHTML='';try{await SAVE[k](f)}catch{say('IVM could not be reached. Nothing was changed.')}finally{if(b.isConnected)b.disabled=false}});
document.addEventListener('change',e=>{if(e.target.name==='mode'&&e.target.form?.dataset.setf==='dest')e.target.form.querySelector('[data-custom]').hidden=e.target.value!=='custom'});
document.addEventListener('click',async e=>{let b;
  if((b=e.target.closest('[data-theme-pref]'))){IVMTheme.set(b.dataset.themePref,b);return A.paint(true)}
  if((b=e.target.closest('[data-goto]')))return void(location.hash='#'+b.dataset.goto);
  if(!(b=e.target.closest('[data-set]')))return;const k=b.dataset.set;
  if(SHEET[k])return SHEET[k]();
  if(k==='limits-default')return A.ask('Restore the default limits','<p>Your own limits are replaced. This cannot be undone.</p>','Restore defaults',async()=>{const r=await U.api('POST','api/v1/settings/alerts',al.defaults);if(!r.ok)return r.body.message||'Not saved. Try again.';A.toast('Defaults restored');A.run()});
  if(k==='wdel'){const id=b.dataset.id;return A.ask('Remove this pause','<p>Alerts open and are sent again as usual during that time.</p>','Remove pause',async()=>{const r=await U.api('DELETE','api/v1/maintenance/'+encodeURIComponent(id));if(!r.ok)return 'It could not be removed. Try again.';A.toast('Pause removed');A.run()})}
  if(k==='geo-check'){const r=await U.api('POST','api/v1/geoip/check').catch(()=>null);A.toast(r?.status===202?'Checking for an update':'The check could not start');return setTimeout(()=>reopen('geo'),3000)}
  if(k==='geo-auto'||k==='geo-dns'){const r=await U.api('PUT','api/v1/geoip',{[k==='geo-auto'?'auto_update':'resolve_hostnames']:b.getAttribute('aria-checked')!=='true'}).catch(()=>null);if(!r?.ok)A.toast('Not saved. Try again');return reopen('geo')}
});
})();
