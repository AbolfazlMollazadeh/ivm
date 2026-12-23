"use strict";
// Subscriptions: a two-column board of configuration cards (latency,
// average, trend, 24 h availability strip), a page per configuration with
// its history and outages, and a page per subscription link with its feed
// health. Subscription URLs and configuration secrets never reach the page.
(()=>{
const by=id=>document.getElementById(id),U=window.UI;
const T=window.Timeline;
const esc=x=>String(x??'').replace(/[&<>"']/g,c=>({'&':'&amp;','<':'&lt;','>':'&gt;','"':'&quot;',"'":'&#39;'}[c]));
const fmt=n=>n==null?'—':Number(n).toLocaleString('en-US');
const ms=v=>v==null||!isFinite(v)?'—':Math.round(v)+' ms';
const ccFlag=cc=>cc&&/^[A-Z]{2}$/.test(cc)?String.fromCodePoint(...[...cc].map(c=>0x1F1A5+c.charCodeAt(0))):'';
// Outcome → [class, short label, group]
function status(h,paused,testing){
  if(testing)return ['','Testing','testing'];
  if(paused)return ['unknown','Paused','paused'];
  const o=h?.last_outcome,r=(h?.last_reason||'').toLowerCase();
  if(!o||o==='waiting')return ['unknown','Waiting','waiting'];
  if(o==='verified')return h.latency_ms>1500?['iswarn','Slow','degraded']:['isok','Working','working'];
  if(o==='unsupported')return ['unknown','Unsupported','unsupported'];
  if(o==='inconclusive')return ['unknown','Inconclusive','degraded'];
  if(r.includes('timeout')||r.includes('timed out'))return ['isbad','Timeout','failed'];
  if(r.includes('tls')||r.includes('certificate'))return ['isbad','TLS failed','failed'];
  if(o==='handshake_failed')return ['isbad','Auth failed','failed'];
  if(o==='resolve_failed'||o==='transport_failed')return ['isbad','No connection','failed'];
  if(o==='traffic_failed')return ['isbad','No traffic','failed'];
  return ['isbad','Failed','failed'];
}
const CC={isok:'mint',iswarn:'warn',isbad:'bad'};
const pill=([c,l],bg='')=>U.chip(esc(l),CC[c]||'muted',bg);
const BAR={up:'ok',ok:'ok',degraded:'slow',partial:'slow',down:'down',failed:'down'};
const mini=([c,l])=>`<span class="mstate ${c}"><i aria-hidden="true"></i>${esc(l)}</span>`;
let csrf='',data=null,timer=0,busy=false,destOpen=false,showFilters=false,showSources=false;
let view='board',hist=null,q={r:'24h',end:null,ev:null},reveal=true,feed=null;
let progress=null;
const testing=new Set();
const filt={q:'',sub:'',proto:'',cc:'',st:'',sort:'failed'};
try{Object.assign(filt,JSON.parse(sessionStorage.getItem('ivm-subs-filter')||'{}'))}catch{}
const saveFilt=()=>{try{sessionStorage.setItem('ivm-subs-filter',JSON.stringify(filt))}catch{}};
async function token(){if(csrf)return csrf;const r=await fetch('api/v1/session',{credentials:'same-origin',cache:'no-store'});if(r.status===401){document.dispatchEvent(new CustomEvent('ivm-session-expired'));throw new Error('signed out')}csrf=(await r.json()).csrf||'';return csrf}
async function api(method,path,body){
  const h={'Accept':'application/json'};
  if(method!=='GET'){h['X-CSRF-Token']=await token();h['Content-Type']='application/json'}
  const r=await fetch(path,{method,headers:h,credentials:'same-origin',cache:'no-store',body:body?JSON.stringify(body):undefined});
  if(r.status===401){document.dispatchEvent(new CustomEvent('ivm-session-expired'));throw new Error('signed out')}
  let j={};try{j=await r.json()}catch{}
  return {status:r.status,body:j};
}
const root=()=>by('subsView');

// --------------------------------------------------------------- routing
// #subs · #subs/add · #subs/config/<id>?r=&end=&ev= · #subs/feed/<id>
const RANGES=[['6h',6*36e5,'6H'],['12h',12*36e5,'12H'],['24h',864e5,'24H'],['7d',7*864e5,'7D'],['30d',30*864e5,'30D']];
function hashFor(){
  if(view==='add')return '#subs/add';
  if(view.startsWith('config:')||view.startsWith('feed:')){const [k,id]=view.split(':');const p=new URLSearchParams();
    if(q.r!=='24h')p.set('r',q.r);if(q.end)p.set('end',q.end);if(q.ev)p.set('ev',q.ev);const s=p.toString();return `#subs/${k}/${encodeURIComponent(id)}${s?'?'+s:''}`}
  return '#subs';
}
function fromHash(){
  const [path,qs]=location.hash.split('?');const p=new URLSearchParams(qs||'');
  const m=path.match(/^#subs\/(config|feed)\/([^/?]+)$/);
  if(m){q={r:RANGES.some(x=>x[0]===p.get('r'))?p.get('r'):'24h',end:+p.get('end')||null,ev:p.get('ev')||null};return m[1]+':'+decodeURIComponent(m[2])}
  return path==='#subs/add'?'add':'board';
}
// Navigation inside Subscriptions. With a shared element (the card's trend
// line) the card grows into the detail chart (View Transition); Back
// returns the chart to its card. Otherwise a directional entrance.
let morph=false;
function go(v,shared){window.IVMNav?.save();
  const before=IVMFx.depth(location.hash);
  const apply=()=>{view=v;q={r:'24h',end:null,ev:null};hist=null;feed=null;reveal=!shared;morph=!!shared;
    const h=hashFor();if(location.hash!==h)history.pushState(null,'',h);if(root())root().innerHTML='';draw(true);morph=false;window.scrollTo(0,0);load()};
  const dir=Math.sign(IVMFx.depth(hashFor0(v))-before);
  if(shared&&document.startViewTransition&&!IVMFx.reduced())IVMFx.swap(apply,{shared,dir});else{apply();IVMFx.enter(root(),dir)}}
function hashFor0(v){const was=view;view=v;const h=hashFor();view=was;return h}
function replaceHash(){const h=hashFor();if(location.hash!==h)history.replaceState(history.state,'',h)}

// ----------------------------------------------------------------- board
function rows(){
  if(!data)return [];
  const out=[];
  for(const x of data.subscriptions)for(const c of x.configs){if(c.config.removed_ms!=null)continue;
    const cfg=c.config,paused=!x.subscription.enabled,st=status(c.health,paused,testing.has(cfg.id));
    out.push({cfg,h:c.health,card:c.card||{},sub:x.subscription,st})}
  return out;
}
function protoOf(fam){const f=(data?.families||[]).find(f=>f.id===fam);return f?f.label:fam}
const RANK={failed:0,degraded:1,testing:2,waiting:3,working:4,unsupported:5,paused:6};
function shown(){
  const v=rows().filter(r=>(!filt.q||((r.cfg.name||'')+' '+r.cfg.label+' '+r.sub.name).toLowerCase().includes(filt.q))&&(!filt.sub||String(r.sub.id)===filt.sub)&&(!filt.proto||r.cfg.family===filt.proto)&&(!filt.cc||r.cfg.country===filt.cc)&&(!filt.st||r.st[2]===filt.st));
  const lat=r=>r.h?.latency_ms??Infinity;
  if(filt.sort==='fast')v.sort((a,b)=>lat(a)-lat(b));
  if(filt.sort==='slow')v.sort((a,b)=>(b.h?.latency_ms??-1)-(a.h?.latency_ms??-1));
  if(filt.sort==='failed')v.sort((a,b)=>RANK[a.st[2]]-RANK[b.st[2]]||(b.st[0]==='iswarn')-(a.st[0]==='iswarn'));
  return v;
}
const nameOf=c=>c.name||c.label;
function banner(all){
  const work=all.filter(r=>r.h?.last_outcome==='verified'&&r.st[2]!=='paused').length,slow=all.filter(r=>r.st[0]==='iswarn'||r.st[2]==='degraded').length;
  const failed=all.filter(r=>r.st[2]==='failed').length,other=Math.max(0,all.length-work-failed-(slow-all.filter(r=>r.st[0]==='iswarn').length));
  const tested=work+failed,waiting=all.filter(r=>['waiting','testing'].includes(r.st[2])).length;
  const fast=work-all.filter(r=>r.st[0]==='iswarn').length,inc=slow-all.filter(r=>r.st[0]==='iswarn').length;
  const head=!tested?(waiting?`Testing ${fmt(all.length)} configurations`:'No configuration tested yet'):`${fmt(work)} of ${fmt(all.length)} working`;
  const sub=[all.filter(r=>r.st[0]==='iswarn').length&&`${all.filter(r=>r.st[0]==='iswarn').length} slow`,failed&&`${failed} down`,inc&&`${inc} unclear`].filter(Boolean).join(' · ')||(tested&&!failed?'All tested configurations working':'');
  const a=data.availability_30d;
  return `<button type="button" class="card pad between summary sbanner" data-sact="filters" aria-label="Filter configurations" role="status"><div class="flex">${U.donut([fast,all.filter(r=>r.st[0]==='iswarn').length,failed,Math.max(0,all.length-fast-all.filter(r=>r.st[0]==='iswarn').length-failed)],fmt(work))}<div><b>${head}</b><span class="small">${esc(sub)}</span></div></div>${a!=null?`<div class="end"><span class="tag">30d uptime</span>${U.stat(T.pct(a,2))}</div>`:''}</button>`;
}
function card(r){
  const c=r.cfg,k=r.card,h=r.h||{},nm=nameOf(c),clean=T.stripFlag(nm)||nm;
  const ok=h.last_outcome==='verified'&&r.st[2]!=='paused',bad=r.st[2]==='failed',col=bad?'var(--red)':r.st[0]==='iswarn'?'var(--orange)':r.st[0]==='isok'?'var(--chart)':'var(--dim)';
  const big=ok&&h.latency_ms!=null?U.stat(Math.round(h.latency_ms),'ms'):bad?U.stat('<span class="bad">Offline</span>'):U.stat('—');
  const sub=ok?`Avg ${ms(k.avg_ms_24h)}`:h.last_success_ms?`Last OK ${T.ago(h.last_success_ms)}`:'No success yet';
  const enough=(k.known_24h||0)>=3,sp=(k.spark||[]).map(v=>v==null?null:Number(v));
  return `<a class="card tile ccard2" href="#subs/config/${encodeURIComponent(c.id)}" data-sact="config" data-v="${esc(c.id)}" aria-label="${esc(clean)}: ${esc(r.st[1])}${ok&&h.latency_ms!=null?', '+Math.round(h.latency_ms)+' ms':''}">
    <div class="between"><div class="flex">${c.country?U.flag(c.country.toLowerCase()):U.flagOf(nm)}<b class="clip" title="${esc(clean)}">${esc(clean)}</b></div>${U.ic('next')}</div>
    ${pill(r.st)}${big}<small>${esc(sub)}</small>
    ${sp.some(v=>v!=null)?U.spark(sp,col):U.graph([[]],[col])}
    ${U.bars((k.strip||[]).map(x=>BAR[x]||'none'))}
    <div class="between small">Uptime 24h<b class="ink">${enough?T.pct(k.uptime_24h):'—'}</b></div></a>`;
}
function destLine(){
  const d=data.destination,m=data.destination_mode,pre=(data.destination_presets||[]).find(p=>p.id===m);
  const label=m==='automatic'?'Automatic (lightweight HTTPS check)':pre?pre.label:'Custom';
  return `<div class="destline"><div class="between small"><span>Test destination · ${esc(label)}${m==='custom'?` · ${esc(d.url)}`:''}</span><button type="button" class="mini" data-sact="dest" aria-expanded="${destOpen}">${destOpen?'Close':'Change destination'}</button></div>
  ${destOpen?`<form id="dform" class="ivm-form" novalidate>
    <fieldset><legend>Destination</legend>
    <label class="inline"><input type="radio" name="mode" value="auto" ${m==='automatic'?'checked':''}> Automatic (default)</label>
    ${(data.destination_presets||[]).slice(1).map(p=>`<label class="inline"><input type="radio" name="mode" value="${esc(p.id)}" ${m===p.id?'checked':''}> ${esc(p.label)}</label>`).join('')}
    <label class="inline"><input type="radio" name="mode" value="custom" ${m==='custom'?'checked':''}> Custom HTTPS URL</label></fieldset>
    <div data-custom ${m==='custom'?'':'hidden'}><label>HTTPS URL<input name="url" inputmode="url" spellcheck="false" autocapitalize="off" value="${m==='custom'?esc(d.url):''}" data-examples="https://example.com/health"></label>
    <details class="ivm-more"><summary>Response validation</summary><label>Expected status<input name="status" inputmode="numeric" value="${m==='custom'?d.expect_status:200}"></label><label>Expected text (optional)<input name="marker" value="${m==='custom'?esc(d.marker||''):''}"></label><label class="inline"><input type="checkbox" name="echo" ${m==='custom'&&d.echo_nonce?'checked':''}> Echoes the <code>ivm-test</code> value</label></details></div>
    <p class="note">Each test sends one small HTTPS request through the configuration to this destination. No subscription URL, credential or configuration data is sent.</p>
    <div class="controls"><button class="primary" type="submit">Save</button>${m!=='automatic'?'<button type="button" class="secondary" data-sact="cleardest">Restore default</button>':''}</div></form>`:''}</div>`;
}
function opts(list,cur){return list.map(([v,l])=>`<option value="${esc(v)}" ${String(cur)===String(v)?'selected':''}>${esc(l)}</option>`).join('')}
function filters(all){
  const protos=[...new Set(all.map(r=>r.cfg.family))].map(f=>[f,protoOf(f)]),ccs=[...new Set(all.map(r=>r.cfg.country).filter(Boolean))];
  return `<div class="filters"><input type="search" name="q" placeholder="Search" value="${esc(filt.q)}" aria-label="Search configurations">
    <select name="sub" aria-label="Subscription"><option value="">All subscriptions</option>${opts(data.subscriptions.map(x=>[x.subscription.id,x.subscription.name]),filt.sub)}</select>
    <select name="proto" aria-label="Protocol"><option value="">All protocols</option>${opts(protos,filt.proto)}</select>
    ${ccs.length?`<select name="cc" aria-label="Country"><option value="">All countries</option>${opts(ccs.map(c=>[c,ccFlag(c)+' '+c]),filt.cc)}</select>`:''}
    <select name="st" aria-label="Status"><option value="">All states</option>${opts([['working','Working'],['failed','Failed'],['degraded','Slow or inconclusive'],['waiting','Waiting'],['unsupported','Unsupported'],['paused','Paused']],filt.st)}</select>
    <select name="sort" aria-label="Sort">${opts([['failed','Problems first'],['default','Feed order'],['fast','Fastest first'],['slow','Slowest first']],filt.sort)}</select></div>`;
}
function sources(){
  return '<div class="rows">'+data.subscriptions.map(x=>{const s=x.subscription,n=x.configs.filter(c=>c.config.removed_ms==null).length;
    const st=!s.enabled?['unknown','Paused']:s.last_error?['isbad','Refresh failing']:['isok','Active'];
    return `<button type="button" class="row" data-sact="feed" data-v="${s.id}"><span class="mark">${U.ic('subs')}</span><span class="grow"><b class="clip">${esc(s.name)}</b><small class="clip">${fmt(n)} configuration${n===1?'':'s'} · refreshed ${T.ago(s.last_ok_ms)}${s.parse_issues?` · ${s.parse_issues} unreadable`:''}</small></span>${pill(st)}${U.ic('next')}</button>`}).join('')+'</div>';
}
function progressHtml(){
  const p=progress;if(!p)return '';
  const pc=p.total?Math.round(p.done/p.total*20)*5:100;
  const imp=p.imported?`${fmt(p.total)} configuration${p.total===1?'':'s'}${p.issues?` · ${p.issues} line(s) unreadable`:''}`:'';
  if(p.phase==='testing')return `<div class="sbanner progress" role="status"><span class="flex"><span class="okmini" aria-hidden="true">✓</span><span><b>${p.imported?'Subscription imported':'Testing all configurations'}</b> <span class="dim">${imp}</span></span></span><span class="flex small"><i class="spin" aria-hidden="true"></i>Testing ${fmt(p.done)} of ${fmt(p.total)}${p.done?` · ${fmt(p.ok)} working · ${fmt(p.bad)} failed`:''}</span><span class="bar" aria-hidden="true"><i class="w${pc}"></i></span></div>`;
  return `<div class="sbanner ${p.ok?p.bad?'iswarn':'isok':'isbad'}" role="status"><span class="flex"><i class="sico" aria-hidden="true">${p.ok?'✓':'!'}</i><span><b>${p.ok?`${fmt(p.ok)} configuration${p.ok>1?'s':''} working`:'No configuration working'}</b>${p.bad||p.inc?` <span class="dim">· ${fmt(p.bad)} failed${p.inc?` · ${p.inc} inconclusive`:''}</span>`:''}</span></span><span class="flex">${p.bad?'<button class="link" data-sact="showfailed">Show failed</button>':''}<button class="icon sm" data-sact="dismiss" aria-label="Dismiss">✕</button></span>${p.imported?`<small class="imported">Subscription imported ${imp}</small>`:''}</div>`;
}
const ICO_F='<svg class="i" viewBox="0 0 24 24" aria-hidden="true"><path d="M4 6h16M7 12h10M10 18h4"/></svg>';
const ICO_L='<svg class="i" viewBox="0 0 24 24" aria-hidden="true"><path d="M10 13.5a5 5 0 0 0 7.3.4l3-3a5 5 0 0 0-7.1-7.1l-1.6 1.5 M14 10.5a5 5 0 0 0-7.3-.4l-3 3a5 5 0 0 0 7.1 7.1l1.6-1.5"/></svg>';
function boardView(){
  const all=rows(),list=shown();
  const nf=['sub','proto','cc','st'].filter(k=>filt[k]).length+(filt.q?1:0)+(filt.sort!=='failed'?1:0);
  const tb=`<div class="flex wrap toolbar">${U.btn('data-sact="add"','Add Subscription','add','primary')}${all.length?U.btn(`data-sact="testall" ${busy?'disabled':''}`,busy?'Testing…':'Test All','refresh'):''}${all.length?`<div class="right flex"><button type="button" class="btn square tbtn ${nf?'on':''}" data-sact="filters" aria-expanded="${showFilters}" title="Filter and sort" aria-label="Filter and sort${nf?` (${nf} active)`:''}">${U.ic('filter')}${nf?`<span class="badge2">${nf}</span>`:''}</button><button type="button" class="btn square tbtn" data-sact="sources" aria-expanded="${showSources}" title="Manage sources" aria-label="Subscription links">${U.ic('subs')}</button></div>`:''}</div>`;
  if(!data.subscriptions.length)return U.stack(tb+progressHtml()+U.box(U.title('No subscription yet')+'<p class="small">Add a subscription link or paste configurations. IVM tests each one through its own connection and shows which work.</p>'+destLine()));
  return U.stack(banner(all)+tb+progressHtml()
    +(showFilters?`<section class="card pad fcard">${filters(all)}</section>`:'')
    +(showSources?U.box(U.title('Subscription links')+sources()):'')
    +(nf&&list.length<all.length?U.btn('data-sact="clearf"',`Showing ${list.length} of ${all.length} · Clear filter`,'close'):'')
    +`<div class="cards cgrid" data-keyed>${list.map(card).join('')}</div>`
    +(!list.length?`<p class="small">No configuration matches. <button type="button" class="link" data-sact="clearf">Clear filters</button></p>`:'')
    +destLine()+(!data.engine.installed?'<div class="notice nwarn"><span class="mark">'+U.ic('warn')+'</span><span class="grow">The test engine is not installed, so VLESS, VMess, Trojan, Shadowsocks, SOCKS5 and HTTP configurations cannot be tested.</span></div>':''));
}

// ---------------------------------------------------------------- add
function addView(){
  return `<div class="pagehead"><a class="flex mini backlink" href="#subs" data-sact="go" data-v="board">${U.ic('back')}Subscriptions</a><h1>Add Subscription</h1></div>
  <section class="card pad full narrow"><form id="sform" class="ivm-form" autocomplete="off" novalidate>
    <fieldset><legend>Source</legend><div class="seg radios"><label><input type="radio" name="src" value="url" checked><span>Subscription link</span></label><label><input type="radio" name="src" value="paste"><span>Paste configurations</span></label></div></fieldset>
    <label data-src="url">Subscription link<input name="url" inputmode="url" spellcheck="false" autocapitalize="off" autocomplete="off" data-examples="https://sub.example.com/sub/your-token"><small>Stored encrypted. Never shown again or logged.</small></label>
    <label data-src="paste" hidden>Configurations<textarea name="content" rows="5" spellcheck="false" autocomplete="off" placeholder="One share link per line, or sing-box / Xray JSON, Clash YAML, WireGuard .conf"></textarea></label>
    <label>Name (optional)<input name="name" maxlength="48"></label>
    <details class="ivm-more"><summary>Advanced</summary>
      <label data-src="url">Refresh the link<select name="interval_s"><option value="900">Every 15 minutes</option><option value="3600" selected>Every hour</option><option value="21600">Every 6 hours</option></select></label>
      <label>Test each configuration<select name="test_interval_s"><option value="300">Every 5 minutes</option><option value="900" selected>Every 15 minutes</option><option value="3600">Every hour</option></select></label>
    </details>
    <div class="controls"><button class="primary" type="submit">Import &amp; test</button><button type="button" class="link" data-sact="go" data-v="board">Cancel</button></div>
  </form><div id="sresult" role="status" aria-live="polite"></div></section>`;
}

// --------------------------------------------------------- config page
function windowOf(){const r=RANGES.find(x=>x[0]===q.r)||RANGES[2];const to=q.end||Date.now();return {span:r[1],from:to-r[1],to,live:!q.end}}
function rangeBar(){
  const w=windowOf(),today=new Date(T.localDayStart(Date.now())+12*36e5),dv=new Date(T.localDayStart(w.to-1)+12*36e5),iso=d=>d.toISOString().slice(0,10);
  return `<div class="ctrl"><div class="tabs ranges" role="group" aria-label="Time range">${RANGES.map(([k,,l])=>`<button type="button" data-sact="range" data-v="${k}" aria-pressed="${q.r===k}" class="${q.r===k?'active':''}">${l}</button>`).join('')}</div>
  <div class="ctrlrow"><div class="flex winnav"><div class="seg win"><button data-sact="shift" data-v="-1" aria-label="Previous window">‹</button><label class="datepick"><input type="date" class="sdate" max="${iso(today)}" value="${iso(dv)}" aria-label="Show the window on this date"><span aria-hidden="true">${esc(w.live?'Live':T.day(w.to-1)+' '+T.hm(w.to))}</span></label><button data-sact="shift" data-v="1" aria-label="Next window" ${w.live?'disabled':''}>›</button></div>${w.live?'':'<button class="link live" data-sact="live">Back to live</button>'}</div></div></div>`;
}
function findCfg(id){for(const x of data?.subscriptions||[])for(const c of x.configs)if(c.config.id===id)return {x,c};return null}
function cfgHeadline(h,st){
  const s=h.stats||{},os=h.outages||[],open=os.find(o=>o.end_ms==null);
  if(!s.tests)return ['unknown','No tests in this range'];
  if(open)return ['bad',`Failing since ${T.when(open.start_ms)}${open.last_ok_ms?` · last success ${T.when(open.last_ok_ms)}`:''}`];
  const last=os.at(-1);
  if(last&&Date.now()-last.end_ms<6*36e5)return ['ok',`Recovered at ${T.when(last.end_ms)} after ${T.dur(last.end_ms-last.start_ms)} failing`];
  if(s.last_outcome==='verified')return ['ok',`Working · ${ms(s.latency_now)} now, ${ms(s.latency_avg)} on average`];
  if(st[2]==='degraded')return ['unknown',`Last test inconclusive: ${s.last_reason||''}`];
  return ['unknown',st[1]];
}
function outageList(h){
  const os=(h.outages||[]).slice().reverse(),p=h.stats?.precision_ms;
  if(!os.length)return `<p class="note">${h.stats?.known?'No outage in this range.':'No completed tests in this range.'}</p>`;
  return '<ol class="evlist">'+os.map(o=>{const k='offline:'+o.start_ms,sel=q.ev===k;
    return `<li class="ev-bad${sel?' sel':''}"><details data-ev="${k}" ${sel?'open':''}><summary><span class="evdot" aria-hidden="true"></span><span class="grow"><b>${o.end_ms?`Failed for ${T.dur(o.end_ms-o.start_ms)}`:'Failing'}</b><small>${T.when(o.start_ms)} – ${o.end_ms?T.when(o.end_ms):'ongoing'} · ${fmt(o.failures)} failed test${o.failures>1?'s':''}</small></span><span class="pill ${o.end_ms?'isok':'isbad'}">${o.end_ms?'Recovered':'Ongoing'}</span></summary>
    <ol class="steps">${o.last_ok_ms?`<li><time>${T.hm(o.last_ok_ms)}</time><span>Last successful test</span></li>`:''}<li><time>${T.hm(o.start_ms)}</time><span>First failed test: ${esc(o.reason)}</span></li>${o.end_ms?`<li><time>${T.hm(o.end_ms)}</time><span>First successful test again</span></li>`:''}</ol>
    <div class="evidence"><p class="note">Tests run every ${p?T.dur(p):'few minutes'}, so the failure began between ${o.last_ok_ms?T.hm(o.last_ok_ms):'an unknown time'} and ${T.hm(o.start_ms)}. Inconclusive results (for example, when the test destination itself was unreachable) neither start nor end an outage.</p></div>
    <p class="next"><b>Next:</b> ${o.end_ms?'If it repeats at the same time of day, compare with the server’s logs.':'Check the server behind this configuration, then use Test now.'}</p>
    <div class="controls"><button class="secondary" data-sact="evfocus" data-v="${k}">Show on chart</button></div></details></li>`}).join('')+'</ol>';
}
function configView(){
  const id=view.slice(7),f=findCfg(id),h=hist?.history;
  if(!data||(!f&&!hist))return `<div class="pagehead"><a class="flex mini backlink" href="#subs" data-sact="go" data-v="board">${U.ic('back')}Subscriptions</a></div><section class="card pad full"><p class="note">${data&&!f?'This configuration is no longer in its subscription.':'Loading…'}</p></section>`;
  const c=f?.c.config||hist.config,sub=f?.x.subscription,st=status(f?.c.health,sub&&!sub.enabled,testing.has(id));
  const nm=nameOf(c),fl=ccFlag(c.country)||T.flag(nm),clean=T.stripFlag(nm)||nm;
  const [cls,text]=h?cfgHeadline(h,st):['unknown','Loading…'];
  const s=h?.stats||{},enough=(s.known||0)>=3;
  return `<div class="nodepage" id="cfgPage">
  <div class="pagehead"><a class="flex mini backlink" href="#subs" data-sact="go" data-v="board">${U.ic('back')}Subscriptions</a>
  <div class="between"><h2 class="ell flex" title="${esc(clean)}">${fl?`<span class="nflag" aria-hidden="true">${fl}</span>`:''}${esc(clean)}</h2>${pill(st)}</div>
  <small class="dim">${esc(protoOf(c.family))} · ${esc(c.transport)} · <button class="link inl" data-sact="feed" data-v="${c.sub_id}">${esc(sub?.name||hist?.subscription?.name||'subscription')}</button></small></div>
  <section class="card pad full nodemain">
    <p class="notice headline h-${cls}" role="status"><i class="sico s-${cls}" aria-hidden="true">${cls==='ok'?'✓':cls==='bad'?'!':'·'}</i><span>${esc(text)}</span></p>
    ${destLine()}
    ${rangeBar()}
    <div class="tlegend"><span class="lg gold"><span><i></i>Latency <b>${ms(s.latency_now)}</b></span><small>avg ${ms(s.latency_avg)} · P95 ${ms(s.latency_p95)}</small></span></div>
    <div id="cChart" data-keep class="tlwrap${morph?' vtshared':''}">${h?'':'<div class="tlskel" aria-hidden="true"></div>'}</div>
    <div class="kfacts"><span><small>Availability</small><b>${enough?T.pct(s.availability_pct):'—'}</b><small>${fmt(s.known)} completed tests</small></span><span><small>Last success</small><b>${s.last_success_ms?T.when(s.last_success_ms):'—'}</b><small>${s.last_success_ms?T.ago(s.last_success_ms):''}</small></span><span><small>Failures</small><b>${fmt(s.failures)}</b>${s.inconclusive?`<small>${fmt(s.inconclusive)} inconclusive</small>`:''}</span><span><small>Longest outage</small><b>${s.longest_outage_ms?T.dur(s.longest_outage_ms):(h?.outages||[]).some(o=>!o.end_ms)?'ongoing':h?'none':'—'}</b>${s.last_recovery_ms?`<small>recovered ${T.when(s.last_recovery_ms)}</small>`:''}</span></div>
  </section>
  <section class="card pad full"><div class="between cardHead"><h2>Outages</h2><button class="secondary" data-sact="test" data-v="${esc(id)}" ${testing.has(id)?'disabled':''}>${testing.has(id)?'Testing…':'Test now'}</button></div>${h?outageList(h):'<p class="note">Loading…</p>'}</section>
  <section class="card pad full" id="cfgBench" data-keep></section>
  <section class="card pad full only"><details class="ivm-more"><summary>Details</summary><dl class="ivm-kv"><dt>Protocol</dt><dd>${esc(protoOf(c.family))}</dd><dt>Transport</dt><dd>${esc(c.transport)}</dd><dt>Label</dt><dd>${esc(c.label)}</dd><dt>Test interval</dt><dd>${s.precision_ms?'every '+T.dur(s.precision_ms):'—'}</dd><dt>Coverage</dt><dd>${T.pct(s.coverage_pct)}</dd>${s.last_reason?`<dt>Last result</dt><dd>${esc(s.last_reason)}</dd>`:''}${f?.c.health?.cert_unverified?'<dt>Note</dt><dd class="ivm-warn">This configuration does not verify the server certificate.</dd>':''}<dt>Traffic</dt><dd>Not measured per configuration</dd></dl></details></section></div>`;
}
function cfgChart(){
  const el=by('cChart'),h=hist?.history;if(!el||!h)return;
  const evs=(h.outages||[]).map(o=>({kind:'offline',start_ms:o.start_ms,end_ms:o.end_ms,steps:[]}));
  const prec=h.stats?.precision_ms||6e5;
  T.render(el,{from:h.from,to:h.to,now:hist.now,width:h.bucket_ms,buckets:h.buckets,events:evs,selected:q.ev?[q.ev]:[],reveal,
    label:'Latency over the selected range',
    series:[{key:'lat',cls:'gold',area:true,get:b=>b.lat_avg}],band:h.bucket_ms>prec?{lo:b=>b.lat_min,hi:b=>b.lat_max}:null,fmt:v=>Math.round(v)+'',
    emptyText:'No successful tests in this range',
    onEvent:e=>{q.ev=T.key(e);replaceHash();draw(true)},
    tip:b=>`<div class="tt-h">${T.wday(b.t)} · ${T.hm(b.t)}${h.bucket_ms>prec?'–'+T.hm(b.t+h.bucket_ms):''} <span class="dim">${esc(T.zone(b.t))}</span></div><div class="gold">${b.lat_avg!=null?Math.round(b.lat_avg)+' ms':'no successful test'}</div>${b.lat_max!=null&&b.lat_max!==b.lat_min?`<div class="dim">range ${Math.round(b.lat_min)}–${Math.round(b.lat_max)} ms</div>`:''}<div class="tt-s s-${b.state}">${b.ok} ok · ${b.bad} failed${b.n-b.ok-b.bad?` · ${b.n-b.ok-b.bad} inconclusive`:''}</div>`});
  reveal=false;
}

// ----------------------------------------------------------- feed page
function feedView(){
  const id=+view.slice(5),x=data?.subscriptions.find(s=>s.subscription.id===id);
  if(!x)return `<div class="pagehead"><a class="flex mini backlink" href="#subs" data-sact="go" data-v="board">${U.ic('back')}Subscriptions</a></div><section class="card pad full"><p class="note">${data?'This subscription was removed.':'Loading…'}</p></section>`;
  const s=x.subscription,f=feed,st=f?.stats||{},n=x.configs.filter(c=>c.config.removed_ms==null).length;
  const work=x.configs.filter(c=>c.config.removed_ms==null&&c.health?.last_outcome==='verified').length;
  const state=!s.enabled?['unknown','Paused']:s.last_error?['isbad','Refresh failing']:['isok','Refreshing'];
  const fails=(f?.fetches||[]).filter(r=>!r.ok).slice(-6).reverse();
  return `<div class="nodepage">
  <div class="pagehead"><a class="flex mini backlink" href="#subs" data-sact="go" data-v="board">${U.ic('back')}Subscriptions</a><div class="between"><h2 class="ell flex">${esc(s.name)}</h2>${pill(state)}</div><small class="dim">${esc(s.host_hint||'pasted configurations')} · refreshed every ${T.dur(s.interval_s*1000)}</small></div>
  <section class="card pad full nodemain">
    <p class="notice headline h-${s.last_error?'bad':'ok'}" role="status"><i class="sico s-${s.last_error?'bad':'ok'}" aria-hidden="true">${s.last_error?'!':'✓'}</i><span>${s.last_error?`Refresh failing: ${esc(s.last_error)}. Showing the last valid list from ${T.when(s.last_ok_ms)}.`:`Last refreshed ${T.when(s.last_ok_ms)} · ${fmt(n)} configurations, ${fmt(work)} working`}</span></p>
    ${rangeBar()}
    <div class="tlegend"><span class="lg gold"><span><i></i>Working share</span><small>of configurations tested in each period</small></span></div>
    <div id="fChart" data-keep class="tlwrap">${f?'':'<div class="tlskel" aria-hidden="true"></div>'}</div>
    <div class="kfacts"><span><small>Refresh success</small><b>${T.pct(st.success_pct)}</b><small>${fmt(st.fetches)} refreshes</small></span><span><small>Last successful fetch</small><b>${s.last_ok_ms?T.when(s.last_ok_ms):'—'}</b><small>${T.ago(s.last_ok_ms)}</small></span><span><small>Configurations</small><b>${fmt(n)}</b><small>${s.duplicates?fmt(s.duplicates)+' duplicates merged':''}</small></span><span><small>Unreadable lines</small><b>${fmt(s.parse_issues)}</b></span></div>
  </section>
  ${fails.length?`<section class="card pad full"><h2>Failed refreshes</h2><ol class="evlist">${fails.map(r=>`<li class="ev-bad"><div class="evrow"><span class="evdot" aria-hidden="true"></span><span class="grow"><b>${T.when(r.ts)}</b><small>${esc(r.error||'failed')}</small></span></div></li>`).join('')}</ol><p class="note">The configurations from the last successful refresh stay in place and keep being tested.</p></section>`:''}
  <section class="card pad full"><h2>Manage</h2><div class="controls" data-sid="${s.id}"><button class="secondary" data-sact="refresh">Refresh now</button><button class="secondary" data-sact="${s.enabled?'disable':'enable'}">${s.enabled?'Pause':'Resume'}</button><button class="secondary danger" data-sact="remove">Remove</button></div><p class="note">Feed health is separate from configuration health: a failing refresh does not mark configurations offline.</p></section></div>`;
}
function feedChart(){
  const el=by('fChart'),f=feed;if(!el||!f)return;
  const evs=[];let open=null;
  for(const r of f.fetches){if(!r.ok&&!open)open={kind:'panel_unreachable',start_ms:r.ts,end_ms:null,steps:[]};else if(r.ok&&open){open.end_ms=r.ts;evs.push(open);open=null}}
  if(open)evs.push(open);
  const b=f.working.map(w=>({t:w.t,n:w.tested,state:w.working===w.tested?'up':w.working?'degraded':'down',v:w.tested?w.working/w.tested*100:null,w}));
  T.render(el,{from:f.from,to:f.to,width:f.bucket_ms,buckets:b,events:evs,reveal,ymax:100,ycap:100,label:'Working share of configurations',
    series:[{key:'v',cls:'gold',area:true,get:x=>x.v}],fmt:v=>Math.round(v)+'%',emptyText:'No completed tests in this range',
    tip:x=>`<div class="tt-h">${T.wday(x.t)} · ${T.hm(x.t)}–${T.hm(x.t+f.bucket_ms)} <span class="dim">${esc(T.zone(x.t))}</span></div><div class="gold">${x.w.working} of ${x.w.tested} working</div>`});
  reveal=false;
}

// ---------------------------------------------------------------- wiring
let pending=false;
// A redraw while the operator types in a form would discard the input.
function draw(force){
  const el=root();if(!el)return;
  if(!force&&document.activeElement?.closest('#subsView form, #subsView .filters')){pending=true;return}
  if(view==='add'&&by('sform')&&!force)return;
  pending=false;
  if(!data&&view!=='add'){el.innerHTML='<section class="card pad"><div class="skel tlskel"></div></section>';return}
  const y=window.scrollY;
  const html=view==='add'?addView():view.startsWith('config:')?configView():view.startsWith('feed:')?feedView():boardView();
  if(!force&&el.firstElementChild)IVMFx.patch(el,html);else el.innerHTML=html;
  U.hydrate(el);cfgChart();feedChart();if(view.startsWith('config:'))window.IVMInsight?.bench(view.slice(7));
  if(view==='add'||destOpen)document.dispatchEvent(new CustomEvent('ivm-examples'));
  if(Math.abs(window.scrollY-y)>2)window.scrollTo(0,y);
  window.IVMNav?.restore();
}
async function load(){
  const w=windowOf();
  if(view.startsWith('config:')){const id=view.slice(7);
    try{const r=await api('GET',`api/v1/configs/${encodeURIComponent(id)}/history?from=${Math.round(w.from)}&to=${Math.round(w.to)}`);if(r.status===200&&view==='config:'+id){hist=r.body;draw()}}catch{}}
  if(view.startsWith('feed:')){const id=view.slice(5);
    try{const r=await api('GET',`api/v1/subscriptions/${id}/history?from=${Math.round(w.from)}&to=${Math.round(w.to)}`);if(r.status===200&&view==='feed:'+id){feed=r.body;draw()}}catch{}}
}
async function refresh(){
  clearTimeout(timer);if(!root())return;
  if(!document.hidden){try{const r=await api('GET','api/v1/subscriptions');if(r.status===200){data=r.body;draw();if(!q.end)await load()}}catch{}}
  timer=setTimeout(refresh,20000);
}
async function testOne(id){testing.add(id);draw();try{return (await api('POST',`api/v1/configs/${encodeURIComponent(id)}/test`)).body?.result}finally{testing.delete(id)}}
const pause=ms=>new Promise(r=>setTimeout(r,IVMFx.reduced()?0:ms));
async function testAll(ids,imported){
  if(busy)return;busy=true;
  ids=ids||shown().filter(r=>r.sub.enabled&&r.st[2]!=='unsupported').map(r=>r.cfg.id);
  progress={phase:'testing',total:ids.length,done:0,ok:0,bad:0,inc:0,imported:!!imported,issues:imported?.issues};draw(true);
  let i=0;const worker=async()=>{while(i<ids.length){const id=ids[i++];const r=await testOne(id);progress.done++;
    if(r?.outcome==='verified')progress.ok++;else if(r&&['inconclusive','waiting','unsupported'].includes(r.outcome))progress.inc++;else if(r)progress.bad++;draw()}};
  try{await Promise.all([worker(),worker(),worker()])}finally{busy=false;progress.phase='done';await refresh();draw(true);if(progress.total)IVMFx.confirm('Network test completed',progress.ok?'ok':'fail',`${fmt(progress.ok)} working · ${fmt(progress.bad)} failed${progress.inc?` · ${fmt(progress.inc)} inconclusive`:''}`)}
}
document.addEventListener('input',e=>{const f=e.target.closest('#subsView .filters');if(!f)return;filt[e.target.name]=e.target.name==='q'?e.target.value.trim().toLowerCase():e.target.value;saveFilt();
  const p=e.target.selectionStart;draw(true);const n=root().querySelector(`.filters [name=${e.target.name}]`);if(n){n.focus();if(p!=null&&n.setSelectionRange)try{n.setSelectionRange(p,p)}catch{}}});
document.addEventListener('change',e=>{
  if(e.target.classList?.contains('sdate')&&e.target.value&&root()?.contains(e.target)){const [y,m,d]=e.target.value.split('-').map(Number);const start=T.localDayStart(Date.UTC(y,m-1,d,12)),w=windowOf();
    q.end=w.span<=864e5?start+w.span:start+864e5;if(q.end>=Date.now()-6e4)q.end=null;q.ev=null;replaceHash();reveal=true;load();return}
  if(e.target.name==='src'&&e.target.form?.id==='sform')for(const el of e.target.form.querySelectorAll('[data-src]'))el.hidden=el.dataset.src!==e.target.form.src.value;
  if(e.target.name==='mode'&&e.target.form?.id==='dform')e.target.form.querySelector('[data-custom]').hidden=e.target.value!=='custom';
});
document.addEventListener('submit',async e=>{
  if(e.target.id==='sform'){
    e.preventDefault();if(busy)return;const f=e.target,b=f.querySelector('button[type=submit]');b.disabled=true;
    const L=IVMFx.link(by('sresult'),{kind:'subs',to:'Subscription',title:'Importing…'}).step('Importing subscription…');
    try{
      const paste=f.src.value==='paste';
      const r=await api('POST','api/v1/subscriptions',{url:paste?'':f.url.value.trim(),content:paste?f.content.value:null,name:f.name.value.trim()||null,interval_s:+f.interval_s.value,test_interval_s:+f.test_interval_s.value,approve:true});
      if(r.status===201){const x=r.body;document.activeElement?.blur();await refresh();
        const cs=(data.subscriptions.find(s=>s.subscription.id===x.id)?.configs||[]).filter(c=>c.config.removed_ms==null),ids=cs.map(c=>c.config.id);
        const fams={};for(const c of cs)fams[protoOf(c.config.family)]=(fams[protoOf(c.config.family)]||0)+1;
        if(!cs.length){const n=x.configs||0;L.step('Importing subscription…',true).step(`Reading configurations · ${fmt(n)} found`,true).fail({title:n?'No new configurations':'No configurations found',lines:[n?`All ${fmt(n)} configuration${n===1?' is':'s are'} already monitored by another subscription.`:'The feed was saved but contains no readable configuration.','Nothing new to test.']});await refresh();draw();return}
        L.step('Importing subscription…',true).step(`Reading configurations · ${fmt(cs.length)} found`,true);
        L.step('Identifying supported protocols · '+Object.entries(fams).map(([k,n])=>`${esc(k)} ${n}`).join(' · '),true);
        L.step('Starting connectivity tests',true).ok({title:`${fmt(cs.length)} configuration${cs.length===1?'':'s'} imported`,lines:['Import succeeded · connectivity is tested next']});
        await pause(900);view='board';history.pushState(null,'','#subs');reveal=true;draw(true);
        testAll(ids,{issues:x.issues?.length||0});return}
      L.step('Importing subscription…',false).fail({title:'Not imported',lines:[`<b>${esc(r.body.message||r.body.error||'Not added.')}</b>`,'Check the link or the pasted text and try again. Nothing was saved.']});
    }catch(err){L.fail({title:'Not imported',lines:[esc(err.message)]})}finally{if(b.isConnected)b.disabled=false}
  }else if(e.target.id==='dform'){
    e.preventDefault();const f=e.target,m=f.mode.value;let r;
    if(m==='auto')r=await api('DELETE','api/v1/settings/test-destination');
    else if(m==='custom')r=await api('POST','api/v1/settings/test-destination',{url:f.url.value.trim(),expect_status:+f.status.value||200,marker:f.marker.value.trim()||null,echo_nonce:f.echo.checked,approve:true});
    else r=await api('POST','api/v1/settings/test-destination',{preset:m,approve:true});
    if(r.status!==200){f.insertAdjacentHTML('beforeend',`<p class="note ivm-warn">${esc(r.body.message||r.body.error)}</p>`);return}
    destOpen=false;document.activeElement?.blur();refresh();
  }
});
document.addEventListener('toggle',e=>{const d=e.target;if(d.dataset?.ev&&root()?.contains(d)&&d.open){q.ev=d.dataset.ev;replaceHash()}},true);
document.addEventListener('click',async e=>{
  const b=e.target.closest('[data-sact]');if(!b||!root()?.contains(b))return;const act=b.dataset.sact,v=b.dataset.v;if(b.tagName==='A')e.preventDefault();
  if(act==='go')return go(v);
  if(act==='add')return go('add');
  if(act==='config')return go('config:'+v,b.querySelector('.cspark'));
  if(act==='feed')return go('feed:'+v);
  if(act==='filters'){showFilters=!showFilters;draw(true);return}
  if(act==='sources'){showSources=!showSources;draw(true);return}
  if(act==='clearf'){Object.assign(filt,{q:'',sub:'',proto:'',cc:'',st:'',sort:'failed'});saveFilt();draw(true);return}
  if(act==='showfailed'){filt.st='failed';saveFilt();progress=null;draw(true);return}
  if(act==='dismiss'){progress=null;draw(true);return}
  if(act==='dest'){destOpen=!destOpen;draw(true);return}
  if(act==='testall')return testAll();
  if(act==='cleardest'){await api('DELETE','api/v1/settings/test-destination');destOpen=false;b.blur();return refresh()}
  if(act==='range'){const w=windowOf();q.r=v;if(q.end){q.end=w.from+RANGES.find(x=>x[0]===v)[1];if(q.end>=Date.now()-6e4)q.end=null}replaceHash();reveal=true;draw(true);return load()}
  if(act==='shift'){const w=windowOf();let end=w.to+(+v)*w.span;if(end>=Date.now()-6e4)end=null;q.end=end;q.ev=null;replaceHash();reveal=true;draw(true);return load()}
  if(act==='live'){q.end=null;q.ev=null;replaceHash();reveal=true;draw(true);return load()}
  if(act==='evfocus'){q.ev=v;replaceHash();draw(true);T.focusTime(by('cChart'),+v.split(':')[1]);by('cChart')?.scrollIntoView({block:'center',behavior:'smooth'});return}
  if(act==='test'){const was=findCfg(v)?.c.health?.last_outcome;const r=await testOne(v);await refresh();
    if(r?.outcome==='verified')IVMFx.confirm(was&&was!=='verified'?'Configuration recovered':'Test passed','ok',r.latency_ms!=null?Math.round(r.latency_ms)+' ms':'');
    else if(r)IVMFx.confirm(r.outcome==='inconclusive'?'Test inconclusive':'Test failed','fail',r.reason||'');return}
  const id=b.closest('[data-sid]')?.dataset.sid;if(!id)return;
  if(act==='remove'){if(!confirm('Remove this subscription and its test history from IVM?'))return;await api('DELETE','api/v1/subscriptions/'+encodeURIComponent(id));await refresh();return go('board')}
  if(act==='refresh'){b.disabled=true;b.textContent='Refreshing…';const r=await api('POST',`api/v1/subscriptions/${encodeURIComponent(id)}/refresh`);
    if(r.status!==200){IVMFx.confirm('Refresh failed','fail','The last valid configurations stay in place');b.insertAdjacentHTML('afterend',`<p class="note ivm-warn">${esc(r.body.message||'Refresh failed.')} The last valid configurations stay in place.</p>`)}
    else IVMFx.confirm('Subscription refreshed')}
  else await api('POST',`api/v1/subscriptions/${encodeURIComponent(id)}/${act}`);
  refresh();
});
document.addEventListener('focusout',()=>setTimeout(()=>{if(pending&&!document.activeElement?.closest('#subsView form, #subsView .filters'))draw()},0));
window.addEventListener('popstate',()=>{if(!root()||!location.hash.startsWith('#subs'))return;
  const prev=view,next=fromHash(),chart=by('cChart');
  const apply=()=>{view=next;hist=null;feed=null;reveal=!chart;root().innerHTML='';draw(true);
    if(chart&&prev.startsWith('config:'))document.querySelector(`.ccard2[data-v="${CSS.escape(prev.slice(7))}"] .cspark`)?.classList.add('vtshared');load()};
  const dir=prev.startsWith('config:')||prev.startsWith('feed:')||prev==='add'?-1:next==='board'?0:1;
  if(chart&&next==='board'&&document.startViewTransition&&!IVMFx.reduced())IVMFx.swap(apply,{shared:chart,dir});else{apply();IVMFx.enter(root(),dir)}});
let rz=0;window.addEventListener('resize',()=>{clearTimeout(rz);rz=setTimeout(()=>{cfgChart();feedChart()},120)});
document.addEventListener('ivm-render',e=>{if(e.detail!=='subs'){clearTimeout(timer);return}destOpen=false;view=fromHash();draw(true);refresh()});
if(root()){view=fromHash();draw(true);refresh()}
})();
