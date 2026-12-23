"use strict";
// Subscriptions: every VPN configuration in one list, one page per
// configuration and one per subscription link. Subscription URLs and
// configuration secrets never reach this page.
(()=>{
const U=window.UI,A=window.IVMApp,by=id=>document.getElementById(id),esc=U.esc,ic=U.ic,n=U.count;
let data=null,hist=null,q='',cat='',sub='',all=false,job=null;const testing=new Set();
const proto=f=>(data?.families||[]).find(x=>x.id===f)?.label||f;
const live=x=>x.configs.filter(c=>c.config.removed_ms==null);
const rows=()=>(data?.subscriptions||[]).flatMap(x=>live(x).map(c=>({c:c.config,h:c.health||{},sub:x.subscription,s:state(c,x.subscription)})));
const find=id=>rows().find(r=>r.c.id===id);
const nameOf=c=>U.plain(c.name||c.label);
// What failed, from the stage the test reached; the full reason is a tooltip
// and part of the page of the configuration.
function failure(h){const r=(h.last_reason||'').toLowerCase(),tls=/tls|certificate/.test(r),time=/time(d )?out|deadline/.test(r);
  return {resolve_failed:'Server name not found',transport_failed:time?'Server does not answer':/refused/.test(r)?'Connection refused':'Server not reachable',handshake_failed:/certificate/.test(r)?'Certificate problem':tls?'Secure connection failed':'VPN sign-in failed',traffic_failed:'Connected, but no traffic'}[h.last_outcome]||(time?'Timed out':'Test failed')}
function state(x,s){const h=x.health||{},o=h.last_outcome;
  if(!s.enabled)return {cat:'paused',t:'Paused',c:'muted'};
  if(testing.has(x.config.id))return {cat:'unknown',t:'Checking',c:'muted'};
  if(x.state==='working')return h.latency_ms>1500?{cat:'problem',t:'Degraded',c:'warn',p:'Slow: '+U.ms(h.latency_ms)}:{cat:'online',t:'Working',c:'mint'};
  if(x.state==='failed')return {cat:'problem',t:'Failing',c:'bad',p:failure(h)};
  if(!o||o==='waiting')return {cat:'unknown',t:'Waiting',c:'muted'};
  if(o==='unsupported')return /not installed/.test(h.last_reason||'')?{cat:'unknown',t:'Not tested',c:'muted',p:'Test engine not installed'}:{cat:'unknown',t:'Not supported',c:'muted',p:'This protocol cannot be tested'};
  return o==='inconclusive'?{cat:'unknown',t:'Unknown',c:'warn',p:'Test website not reachable'}:{cat:'unknown',t:'Stale',c:'warn',p:'No recent result'}}

// Why a link could not be read, in words that lead to a next step.
const feedWhy=e=>{const c=/HTTP status (\d+)/.exec(e||'')?.[1];return !e?'It could not be read':/timed out/.test(e)?'The server behind the link did not answer in time':/not resolve/.test(e)?'The name in the link does not exist':/certificate/.test(e)?'The certificate behind the link is not valid':c?+c<500?'The link was refused ('+c+'). It may have been changed or removed':'The server behind the link has an error of its own ('+c+')':e};
const summary=R=>{const c=f=>R.filter(f).length,l=[[c(r=>r.s.t==='Failing'),'failing'],[c(r=>r.s.t==='Degraded'),'slow'],[c(r=>r.s.cat==='unknown'),'without a clear result'],[c(r=>r.s.cat==='paused'),'paused']].filter(x=>x[0]);return n(c(r=>r.s.cat==='online'||r.s.t==='Degraded'))+' of '+n(R.length)+' configurations work'+l.map(x=>' · '+n(x[0])+' '+x[1]).join('')};
// Exact counts of the current results; a slow configuration still works.
const counts=R=>{const c=f=>R.filter(f).length,un=r=>r.s.cat==='unknown',o=r=>r.h.last_outcome;const x={paused:c(r=>r.s.cat==='paused'),ok:c(r=>r.s.cat==='online'||r.s.t==='Degraded'),bad:c(r=>r.s.t==='Failing'),unsupported:c(r=>un(r)&&o(r)==='unsupported'),pending:c(r=>un(r)&&(!o(r)||o(r)==='waiting'||r.s.t==='Checking'))};
  x.total=R.length-x.paused;x.unknown=x.total-x.ok-x.bad-x.unsupported-x.pending;return x};
const lastTest=R=>Math.max(0,...R.map(r=>r.h.last_ms||r.h.last_success_ms||0));
function healthPane(R,q){const e=U.stored(q),h=e.v?.subs,O=window.IVMOverview,C=counts(R),tested=C.ok+C.bad,t=lastTest(R);
  return '<section class="card pad pane" id="subHealth"><div class="between wrap"><h2>Configuration health</h2>'+U.ranges()+'</div>'+U.older(e)+'<div class="duo even"><div class="stack">'+O.donut(C)+'<p class="small">'+n(tested)+' of '+n(C.total)+' have a clear result'+(t?' · last test '+U.ago(t):'')+'</p></div><div>'+(h?O.trend(h,'subs',true):U.pending(e))+'</div></div></section>'}
// ---- list ------------------------------------------------------------------------
const ALL={parts:'subs'};
const RANK=['problem','unknown','online','paused'],LIMIT=100;
function listHtml(st){
  if(!data)return st.failed?A.lost('The subscriptions'):'';
  const add=U.btn('data-sub="add"','Add subscription','add','primary');
  if(!data.subscriptions.length)return U.box(U.empty('subs','No subscription yet','Add a subscription link or paste configurations. IVM connects with each one like a phone does and shows which really work.',add));
  const R=rows(),k=q.trim().toLowerCase(),L=R.filter(r=>(!k||(nameOf(r.c)+' '+r.sub.name+' '+proto(r.c.family)+' '+(r.c.country||'')).toLowerCase().includes(k))&&(!cat||r.s.cat===cat)&&(!sub||String(r.sub.id)===sub)).sort((a,b)=>RANK.indexOf(a.s.cat)-RANK.indexOf(b.s.cat)||(b.s.c==='bad')-(a.s.c==='bad')),show=all?L:L.slice(0,LIMIT);
  const S=data.subscriptions.map(x=>x.subscription),err=S.filter(s=>s.enabled&&s.last_error),opt=(a,v)=>a.map(([x,t])=>'<option value="'+x+'"'+(String(x)===v?' selected':'')+'>'+esc(t)+'</option>').join('');
  return '<div class="tools" id="subTools" data-keep><label class="search"><span class="sr">Search configurations</span>'+ic('search')+'<input type="search" id="subQ" autocomplete="off" spellcheck="false" placeholder="Search" value="'+esc(q)+'"></label><select id="subCat" aria-label="Status">'+opt([['','All'],['problem','With a problem'],['online','Working'],['unknown','Unknown'],['paused','Paused']],cat)+'</select>'
    +U.btn('data-sub="links"','Links','subs')+add+'</div>'
    +healthPane(R,ALL)+(job?'<p class="small" role="status">Checked '+job.done+' of '+job.total+' configurations…</p>':R.length?'<p class="small" id="subSum">'+summary(R)+'</p>':'')
    +(err.length?U.note('<b>'+esc(err.length===1?err[0].name+' cannot be refreshed':err.length+' subscription links cannot be refreshed')+'</b><small>The last valid configurations stay in place and are still tested. <button type="button" class="mini" data-sub="links">Show links</button></small>'):'')
    +(data.engine.installed?'':U.note('The VPN test engine is not installed, so VLESS, VMess, Trojan, Shadowsocks, SOCKS5 and HTTP configurations cannot be tested.'))
    +(show.length?U.table('subs','VPN configurations',[['Configuration','name'],['Status','status','states'],['Response time','num'],['Successful tests','avail','availability'],['Last success','seen'],['Problem','problem']],show.map(r=>({id:r.c.id,href:'#subs/config/'+r.c.id,lead:U.flag(r.c.country?.toLowerCase()||U.cc(r.c.name)),name:esc(nameOf(r.c)),sub:esc(proto(r.c.family))+(S.length>1?' · '+esc(r.sub.name):''),attrs:'data-cat="'+r.s.cat+'"',cells:[U.chip(r.s.t,r.s.c),r.h.last_outcome==='verified'&&r.s.cat!=='paused'?U.ms(r.h.latency_ms):'—',r.h.attempts>=3&&r.h.availability_pct!=null?U.pct(r.h.availability_pct):'—',r.h.last_success_ms?U.ago(r.h.last_success_ms):'—',U.problem(r.s.p||'',r.h.last_reason||'')],menu:U.menu('data-sub="menu" data-id="'+esc(r.c.id)+'"',nameOf(r.c))})))
      :U.box(U.empty('filter',R.length?'No configuration matches':'No readable configuration in these links','',R.length?U.btn('data-sub="clear"','Show all'):'')))
    +(L.length>show.length?U.btn('data-sub="all"','Show all '+n(L.length)+' configurations','','wide'):'');
}

// ---- one configuration ----------------------------------------------------------------
function configHtml(id,st){
  const back=U.back('subs','Subscriptions'),r=find(id),D=hist?.id===id&&hist.range===U.range()?hist.x:null;
  if(!data)return st.failed?back+A.lost('This configuration'):'';
  if(!r)return back+U.box(U.empty('warn','This configuration is no longer in its subscription',''));
  const {c,h,s}=r,H=D?.history,x=H?.stats||{},lat=H?U.dense({from_ms:H.from,to_ms:H.to,step_ms:H.bucket_ms,points:H.buckets},['lat_avg','lat_max']):null,marks=(H?.outages||[]).map(o=>({from:o.start_ms,to:o.end_ms??H.to,label:'Not working'})),os=(H?.outages||[]).slice(-8).reverse();
  const bad=s.c==='bad',head=bad?s.p:s.cat==='online'?'This configuration works':s.p||(s.cat==='paused'?'The subscription is paused':s.t==='Checking'?'A test is running':'No test has finished yet');
  return back+'<div class="between wrap head"><div class="grow"><h2>'+U.flag(c.country?.toLowerCase()||U.cc(c.name))+esc(nameOf(c))+'</h2><small>'+esc(proto(c.family))+' · <a href="#subs/feed/'+r.sub.id+'">'+esc(r.sub.name)+'</a></small></div>'+(r.sub.enabled?IVMDiag.button('config',id,nameOf(c)):'')+'</div>'
    +'<section class="card pad stack" id="cfgState" data-cat="'+s.cat+'"><div class="between"><b>'+esc(head)+'</b>'+U.chip(s.t,s.c)+'</div><p>'+(s.cat==='online'?'Traffic passed through this configuration '+U.ago(h.last_success_ms)+'.':h.last_success_ms?'Last success '+U.ago(h.last_success_ms)+'.'+(bad?' Press Diagnose to find out where it stops.':''):'It has not worked since it was added.')+'</p>'+(h.cert_unverified?'<p class="small warnline">This configuration does not check that it talks to the right server (certificate check is off).</p>':'')+'</section>'
    +U.box('<div class="between wrap"><h2>Response time'+U.hint('latency')+'</h2>'+U.ranges()+'</div><div class="metrics">'+[['Now',s.cat==='online'||s.t==='Degraded'?U.ms(h.latency_ms):'—'],['Average',U.ms(x.latency_avg)],['Successful tests'+U.hint('availability'),x.known>=3?U.pct(x.availability_pct):'—'],['Failed tests',H?n(x.failures):'—']].map(m=>'<div><small>'+m[0]+'</small><b>'+m[1]+'</b></div>').join('')+'</div>'
      +(!D?'<div class="skel plotskel"></div>':D.failed?'<p class="mnone">History could not be loaded. This page retries by itself.</p>':U.chart('cfg',lat.g,[{n:'Response time',v:lat.c[0],max:lat.c[1]}],{unit:'ms',tall:true,marks,label:'Response time of '+nameOf(c),none:'No successful test in this range.'})))
    +(H?U.box('<h2>Outages</h2>'+(os.length?'<ol class="tline">'+os.map(o=>'<li><i class="point '+(o.end_ms?'muted':'bad')+'"></i><div class="grow"><b>'+(o.end_ms?'Not working for '+U.span(o.end_ms-o.start_ms):'Not working')+'</b><small>'+esc(o.reason||'')+'</small></div><time>'+U.time(o.start_ms,true)+'</time></li>').join('')+'</ol>':'<p class="small">'+(x.known?'None in this range.':'No completed test in this range.')+'</p>')):'')}

// ---- one link ----------------------------------------------------------------------------
function feedHtml(id,st){
  const back=U.back('subs','Subscriptions'),x=data?.subscriptions.find(s=>s.subscription.id===+id),f=hist?.id===id?hist.x:null;
  if(!data)return st.failed?back+A.lost('This subscription'):'';if(!x)return back+U.box(U.empty('warn','This subscription was removed',''));
  const s=x.subscription,pasted=s.host_hint==='pasted',L=live(x),work=L.filter(c=>c.state==='working').length,F=(f?.fetches||[]).filter(r=>!r.ok).slice(-6).reverse();
  return back+'<div class="between wrap head"><div class="grow"><h2>'+esc(s.name)+'</h2><small>'+(pasted?'Pasted configurations':s.host_hint==='…'?'Subscription link':'Link to '+esc(s.host_hint))+'</small></div><div class="flex">'+(s.enabled&&!pasted?U.btn('data-sub="refresh" data-id="'+id+'"','Refresh now','refresh'):'')+U.menu('data-sub="fmenu" data-id="'+id+'"',s.name)+'</div></div>'
    +'<section class="card pad stack"><div class="between"><b>'+(s.last_error?'The link cannot be refreshed':!s.enabled?'This subscription is paused':n(work)+' of '+n(L.length)+' configurations work')+'</b>'+U.chip(!s.enabled?'Paused':s.last_error?'Refresh failing':'Active',!s.enabled?'muted':s.last_error?'bad':'mint')+'</div>'+(s.last_error?'<p>'+esc(feedWhy(s.last_error))+'. The last valid list from '+U.time(s.last_ok_ms,true)+' stays in place and is still tested.</p>':'')+'</section>'
    +healthPane(rows().filter(r=>r.sub.id===s.id),{parts:'subs',sub:s.id})+U.box(U.stats([...(pasted?[['Added',U.ago(s.last_ok_ms)]]:[['Last refresh',U.ago(s.last_ok_ms)],['Refreshed every',U.span(s.interval_s*1000)]]),['Configurations',n(L.length)+(s.duplicates?' ('+n(s.duplicates)+' duplicates merged)':'')],['Unreadable lines',n(s.parse_issues||0)],...(pasted?[]:[['Successful refreshes, 30 days',f?.stats?U.pct(f.stats.success_pct):'—']])]))
    +(F.length?U.box('<h2>Failed refreshes</h2><ol class="tline">'+F.map(r=>'<li><i class="point bad"></i><div class="grow"><b>'+esc(feedWhy(r.error))+'</b></div><time>'+U.time(r.ts,true)+'</time></li>').join('')+'</ol>'):'')}
async function load([k,id]){
  const q=!id?ALL:k==='feed'?{parts:'subs',sub:+id}:null;[data]=await Promise.all([U.get('api/v1/subscriptions'),q&&U.history(q)]);if(!id)return;
  const to=Date.now(),h=k==='feed'?720:U.hours();
  const x=await U.get('api/v1/'+(k==='feed'?'subscriptions/':'configs/')+encodeURIComponent(id)+'/history?from='+(to-h*36e5)+'&to='+to).catch(()=>({failed:true}));hist={id,x,range:U.range()}}
A.page('subs',{every:15000,ready:()=>!!data,load,enter(p){if(hist?.id!==p[1])hist=null},html:([k,id],s)=>k==='config'?configHtml(id,s):k==='feed'?feedHtml(id,s):listHtml(s)});

// ---- adding --------------------------------------------------------------------------------
function addForm(){
  A.show('Add subscription','<form id="sform" autocomplete="off" novalidate><div class="tabs full" role="group" aria-label="Source"><button type="button" data-src="url" class="active" aria-pressed="true">Subscription link</button><button type="button" data-src="paste" aria-pressed="false">Paste configurations</button></div>'
    +'<label class="fl" data-for="url"><span class="lab">Subscription link</span><input name="url" inputmode="url" spellcheck="false" autocapitalize="off" autocomplete="off" placeholder="https://sub.example.com/sub/your-token"><small>Stored encrypted. Never shown again or logged.</small></label>'
    +'<label class="fl" data-for="paste" hidden><span class="lab">Configurations</span><textarea name="content" rows="5" spellcheck="false" autocomplete="off" placeholder="One share link per line, or sing-box / Xray JSON, Clash YAML, WireGuard .conf"></textarea></label>'
    +'<label class="fl"><span class="lab">Name <em>optional</em></span><input name="name" maxlength="48"></label><details class="more"><summary>Advanced</summary><div class="fgrid"><label class="fl" data-for="url"><span class="lab">Refresh the link</span><select name="interval_s"><option value="900">Every 15 minutes</option><option value="3600" selected>Every hour</option><option value="21600">Every 6 hours</option></select></label><label class="fl"><span class="lab">Test each configuration</span><select name="test_interval_s"><option value="300">Every 5 minutes</option><option value="900" selected>Every 15 minutes</option><option value="3600">Every hour</option></select></label></div></details>'
    +'<div id="sresult" role="alert"></div><button class="btn primary wide" type="submit">Add and test</button></form>');
  const f=by('sform');f.onsubmit=e=>{e.preventDefault();add(f)};
  for(const b of f.querySelectorAll('[data-src]'))b.onclick=()=>{for(const z of f.querySelectorAll('[data-src]')){z.classList.toggle('active',z===b);z.setAttribute('aria-pressed',z===b)}for(const l of f.querySelectorAll('[data-for]'))l.hidden=l.dataset.for!==b.dataset.src;f.dataset.src=b.dataset.src}}
async function add(f){
  const b=f.querySelector('[type=submit]'),paste=f.dataset.src==='paste',out=by('sresult');b.disabled=true;b.textContent='Importing…';out.innerHTML='';
  const r=await U.api('POST','api/v1/subscriptions',{url:paste?'':f.elements.url.value.trim(),content:paste?f.elements.content.value:null,name:f.elements.name.value.trim()||null,interval_s:+f.elements.interval_s.value,test_interval_s:+f.elements.test_interval_s.value,approve:true}).catch(()=>null);
  if(!f.isConnected)return A.run();b.disabled=false;b.textContent='Add and test';
  if(r?.status!==201){out.innerHTML=U.note('<b>'+esc(r?r.body.message||'Not added.':'IVM could not be reached.')+'</b><small>Nothing was saved. Check the link or the pasted text and try again.</small>');return}
  await A.run();const ids=rows().filter(x=>x.sub.id===r.body.id).map(x=>x.c.id),dup=(r.body.configs||0)-ids.length;
  by('sheet').close();A.toast(ids.length?n(ids.length)+' configuration'+(ids.length===1?'':'s')+' imported'+(r.body.issues?.length?', '+r.body.issues.length+' unreadable':''):dup>0?'All configurations are already monitored by another link':'The link contains no readable configuration');check(ids)}
// Tests run three at a time; each result comes from the server.
async function check(ids){
  if(job||!ids.length)return;job={total:ids.length,done:0};A.paint(true);const todo=[...ids];
  try{await Promise.all([0,1,2].map(async()=>{for(let id;id=todo.shift();){testing.add(id);await U.api('POST','api/v1/configs/'+encodeURIComponent(id)+'/test').catch(()=>{});testing.delete(id);job.done++;if(A.route()==='subs')A.paint()}}))}finally{job=null;testing.clear();if(A.route()==='subs')A.run()}}
function links(){
  A.show('Subscription links','<div class="rows">'+data.subscriptions.map(x=>{const s=x.subscription;return U.row('subs/feed/'+s.id,'',esc(s.name),n(live(x).length)+' configurations'+(s.host_hint==='pasted'?' · pasted':' · refreshed '+U.ago(s.last_ok_ms)),U.chip(!s.enabled?'Paused':s.last_error?'Refresh failing':'Active',!s.enabled?'muted':s.last_error?'bad':'mint'))}).join('')+'</div><div class="flex actions">'+U.btn('data-sub="testall"','Check all configurations','refresh')+'</div>')}
async function feedAct(a,id){
  if(a==='remove')return A.ask('Remove subscription','<p>Removes this link, its configurations and their history from IVM. The VPN service is not changed.</p>','Remove',async()=>{const r=await U.api('DELETE','api/v1/subscriptions/'+id);if(!r.ok)return 'It could not be removed. Try again.';A.toast('Subscription removed');location.hash='#subs'});
  const r=await U.api('POST','api/v1/subscriptions/'+id+'/'+a).catch(()=>null);
  A.toast(a==='refresh'?(r?.ok?'Subscription refreshed':'Refresh failed. The last valid configurations stay in place'):r?.ok?(a==='enable'?'Subscription resumed':'Subscription paused'):'The change could not be saved. Try again');A.run()}
document.addEventListener('input',e=>{if(e.target.id==='subQ'){q=e.target.value;A.paint(true)}});
document.addEventListener('change',e=>{if(e.target.id==='subCat'){cat=e.target.value;A.paint(true)}});
document.addEventListener('click',e=>{let b;
  if(!(b=e.target.closest('[data-sub]')))return;const a=b.dataset.sub,id=b.dataset.id;
  if(a==='add')addForm();if(a==='links')links();if(a==='all'){all=true;A.paint(true)}if(a==='refresh')feedAct('refresh',id);
  if(a==='clear'){q=cat='';by('subTools')?.remove();A.paint(true)}
  if(a==='testall'){by('sheet').close();check(rows().filter(r=>r.sub.enabled&&r.h.last_outcome!=='unsupported').map(r=>r.c.id))}
  if(a==='menu'){const r=find(id);if(r)IVMPop.open(b,[{v:'diag',t:'Diagnose',icon:'search',off:!r.sub.enabled},{v:'test',t:'Check now',icon:'refresh',off:!r.sub.enabled||!!job}],v=>v==='diag'?IVMDiag.open({kind:'config',subject:id,name:nameOf(r.c)}):check([id]),{label:'Actions for '+nameOf(r.c)})}
  if(a==='fmenu'){const s=data.subscriptions.find(x=>x.subscription.id===+id)?.subscription;if(s)IVMPop.open(b,[{v:s.enabled?'disable':'enable',t:s.enabled?'Pause':'Resume',icon:s.enabled?'pause':'play'},null,{v:'remove',t:'Remove',icon:'trash',danger:true}],v=>feedAct(v,id))}
});
})();
