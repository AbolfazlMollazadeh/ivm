"use strict";
// Overview: the most important active problem first, with the rest behind
// "View all N incidents"; otherwise a truthful summary. Each item links to
// the affected node, configuration or alert with its time range.
//
// Health rules (regression-tested in tests/browser/overview.mjs):
//  - Only verified, fresh results count as working. Waiting, inconclusive,
//    unsupported, unknown and stale results are "not confirmed", never healthy.
//  - Open incidents always count, even when the live data looks fine; an
//    incident already shown through its node/config/panel is not repeated.
//  - A failed request (timeout, HTTP error, invalid response, network) is
//    reported as "unavailable", never as "No panel connected" or healthy.
(()=>{
const by=id=>document.getElementById(id);
const T=window.Timeline;
const esc=x=>String(x??'').replace(/[&<>"']/g,c=>({'&':'&amp;','<':'&lt;','>':'&gt;','"':'&quot;',"'":'&#39;'}[c]));
const fmt=n=>n==null?'—':Number(n).toLocaleString('en-US');
let timer=0,seq=0,ctrl=null,expanded=false;
// {ok:true,data} | {ok:false,err:'timeout'|'http'|'invalid'|'network',status}
async function get(path,signal){
  const ac=new AbortController(),to=setTimeout(()=>ac.abort('timeout'),8000);
  signal?.addEventListener('abort',()=>ac.abort('cancel'));
  try{
    const r=await fetch(path,{credentials:'same-origin',cache:'no-store',headers:{Accept:'application/json'},signal:ac.signal});
    if(r.status===401){document.dispatchEvent(new CustomEvent('ivm-session-expired'));return {ok:false,err:'auth'}}
    if(!r.ok)return {ok:false,err:'http',status:r.status};
    let data;try{data=await r.json()}catch{return {ok:false,err:'invalid'}}
    if(!data||typeof data!=='object')return {ok:false,err:'invalid'};
    return {ok:true,data};
  }catch{return {ok:false,err:ac.signal.reason==='timeout'?'timeout':ac.signal.aborted?'cancel':'network'}}
  finally{clearTimeout(to)}
}
const WHY={timeout:'did not answer in time',http:'returned an error',invalid:'sent an unreadable response',network:'could not be reached',auth:'needs sign-in'};
const H=36e5,RANGE_MS={'6h':6*H,'12h':12*H,'24h':24*H,'7d':168*H};
function nodeLink(pid,n,e){
  const q=new URLSearchParams();
  if(e){const end=e.end_ms??Date.now(),len=end-e.start_ms,r=Object.keys(RANGE_MS).find(k=>RANGE_MS[k]>=len*1.5+2*H)||'7d';
    if(r!=='24h')q.set('r',r);const to=Math.round(e.start_ms+len/2+RANGE_MS[r]/2);if(to<Date.now()-6e4)q.set('end',to);q.set('ev',e.kind+':'+e.start_ms)}
  const s=q.toString();return `#panels/panel/${pid}/node/${encodeURIComponent(n.id)}${s?'?'+s:''}`;
}
// Service health: paired server nodes (v1 design). Only real heartbeats count.
function agentRow(r){
  if(!r||r.err==='pending')return U.row('agents','agents','Server nodes','Loading…',U.chip('—','muted'));
  if(!r.ok)return U.row('agents','agents','Server nodes','Node data unavailable',U.chip('—','warn'));
  const a=r.data.agents||[],on=a.filter(x=>x.state==='online').length,off=a.filter(x=>x.state==='offline').length;
  return U.row('agents','agents','Server nodes',a.length?(off?`${off} without heartbeat`:'Paired agents'):'No node paired',U.chip(a.length?`${on} online`:'—',!a.length?'muted':off?'bad':'mint'));
}
function nodeItems(p,list){
  const out=[];
  for(const n of list.nodes||[]){
    const nm=esc(T.stripFlag(n.name)||n.name),fl=T.flag(n.name),name=(fl?fl+' ':'')+nm;
    const open=n.latest_event&&n.latest_event.end_ms==null?n.latest_event:null;
    if(n.state!=='online'||open?.kind==='offline'){
      const since=open?.kind==='offline'?open.start_ms:n.last_online_ms;
      out.push({rank:0,src:'node',cls:'bad',title:`${name} offline`,text:since?`since ${T.when(since)}${open?.last_ok_ms?` · last seen online ${T.when(open.last_ok_ms)}`:''} · ${T.dur(Date.now()-since)} so far`:'reported offline by the panel',href:nodeLink(p.id,n,open),act:'View node'});
    }else if(open?.kind==='traffic_drop'){
      out.push({rank:1,src:'node',cls:'warn',title:`${name} download ${Math.round(open.change_pct??0)}%`,text:`${T.mbps(open.value_bps)}, usually ${T.mbps(open.baseline?.bps)} · since ${T.when(open.start_ms)}`,href:nodeLink(p.id,n,open),act:'View node'});
    }else if(n.latest_event&&Date.now()-n.latest_event.end_ms<36*H){
      const e=n.latest_event;
      out.push({rank:3,src:'node',cls:'ok',title:`${name} recovered`,text:e.kind==='offline'?`at ${T.when(e.end_ms)} after ${T.dur(e.observed_ms??(e.end_ms-e.start_ms))} observed offline`:`download back at ${T.when(e.end_ms)} after a ${T.dur(e.end_ms-e.start_ms)} drop`,href:nodeLink(p.id,n,e),act:'See what happened',at:e.end_ms});
    }
  }
  return out;
}
// Config result → 'ok' | 'bad' | 'unconfirmed' (waiting, inconclusive,
// unsupported, unknown outcome or stale).
function cfgState(c,s,now){
  const h=c.health||{},o=h.last_outcome;
  if(!o||['waiting','inconclusive','unsupported','unknown'].includes(o))return 'unconfirmed';
  const iv=(s.subscription.test_interval_s||300)*1000;
  if(h.last_attempt_ms!=null&&now-h.last_attempt_ms>Math.max(3*iv,15*60e3))return 'unconfirmed';
  return o==='verified'?'ok':'bad';
}
const RULE={host_cpu:'CPU pressure',host_memory:'Low memory',host_disk:'Disk almost full',host_io:'Disk I/O pressure',check_failure:'Destination unreachable',packet_loss:'Packet loss',panel_read:'Panel connection lost',node_down:'Node disconnected',node_traffic:'Node traffic drop',nodes_multi:'Several nodes down',subscription_refresh:'Subscription refresh failing',config_failure:'Configuration failing',certificate:'Certificate renewal due',notification_queue:'Notification queue stuck',agent_offline:'Server node offline',source_network:'Network of a server',check_unstable:'Monitor answers only sometimes',latency:'Latency above usual',jitter:'Jitter above usual',target_certificate:'Destination certificate expires',host_oom:'Process killed for lack of memory',host_reboot:'Server restarted',host_steal:'CPU taken by the hypervisor',host_inodes:'Inodes almost used up',host_disk_latency:'Slow disk',host_bandwidth:'Network link near its limit',host_net_errors:'Network interface errors',host_net_drops:'Packets dropped by the interface',host_retrans:'Many TCP retransmissions',host_listen_drops:'Incoming connections refused',host_udp_errors:'UDP packets lost in this server',host_conntrack:'Connection table almost full',host_ports:'Local ports almost used up',host_tcp_memory:'TCP memory almost used up',host_files:'Open files near the limit',host_gateway:'Default gateway does not answer',host_link:'Network interface is down'};
// Which overview source already shows an incident of this rule.
const SHOWN_BY={node_down:'node',node_traffic:'node',nodes_multi:'node',panel_read:'panel',config_failure:'config'};

// Pure model (exported for tests): all inputs are get() results.
function model(panels,lists,subs,inc,now=Date.now()){
  const items=[],down=[],P=r=>r?.err==='pending',old=[];let nOn=0,nAll=0,nOff=0,pBad=0,pend=P(panels)||P(subs)||P(inc);
  for(const r of [panels,subs,inc])if(r?.failed)old.push(r.at);
  const since=r=>r?.failed?` · showing data from ${T.when(r.at)}`:'';
  if(panels.failed)down.push({name:'VPN panels',err:panels.failed,note:since(panels)});
  if(!panels.ok&&!P(panels))down.push({name:'VPN panels',err:panels.err});
  for(const {x,l} of lists){
    // A paused panel is neither answering nor failing.
    if(x.state==='disabled'||x.panel.enabled===false)continue;
    if(x.state!=='ok'||(l?.ok&&l.data.panel_ok===false)){pBad++;items.push({rank:0,src:'panel',cls:'bad',title:`${esc(x.panel.name)} not answering`,text:'Panel API unreachable · node states unknown until it answers',href:`#panels/panel/${x.panel.id}`,act:'View panel'});continue}
    if(l?.failed)old.push(l.at);
    if(!l?.ok){if(P(l))pend=true;else down.push({name:esc(x.panel.name)+' nodes',err:l?.err||'network'});continue}
    // Paused nodes are not counted; unknown/connecting are never "offline".
    for(const n of l.data.nodes||[]){if(n.state==='disabled')continue;nAll++;if(n.state==='online')nOn++;else if(n.state==='offline')nOff++}
    items.push(...nodeItems(x.panel,l.data));
  }
  let cOn=0,cAll=0,cUn=0;const cBad=[];
  if(subs.failed)down.push({name:'Subscriptions',err:subs.failed,note:since(subs)});
  if(!subs.ok&&!P(subs))down.push({name:'Subscriptions',err:subs.err});
  for(const s of subs.ok?subs.data.subscriptions||[]:[])for(const c of s.configs||[]){
    if(c.config.removed_ms!=null||!s.subscription.enabled)continue;cAll++;
    const st=cfgState(c,s,now);if(st==='ok')cOn++;else if(st==='bad')cBad.push(c);else cUn++}
  if(cBad.length){const c=cBad[0],nm=c.config.name||c.config.label;
    items.push({rank:2,src:'config',cls:'bad',title:cBad.length>1?`${cBad.length} configurations failing`:`${esc(T.stripFlag(nm)||nm)} failing`,text:c.health?.last_success_ms?`last success ${T.ago(c.health.last_success_ms)}`:'no successful test yet',href:cBad.length>1?'#subs':`#subs/config/${encodeURIComponent(c.config.id)}`,act:cBad.length>1?'View configurations':'View configuration'})}
  if(inc.failed)down.push({name:'Alerts',err:inc.failed,note:since(inc)});
  if(!inc.ok&&!P(inc))down.push({name:'Alerts',err:inc.err});
  const openInc=(inc.ok?inc.data.incidents||[]:[]).filter(i=>i.incident.state==='open');
  const srcs=new Set(items.filter(i=>i.rank<3).map(i=>i.src));
  for(const x of openInc){const i=x.incident,shown=SHOWN_BY[i.rule];if(shown&&srcs.has(shown))continue;
    items.push({rank:i.severity==='critical'?0:2,src:'incident',cls:i.severity==='critical'?'bad':'warn',title:esc(RULE[i.rule]||i.rule),text:`${esc(i.resource)} · open since ${T.when(i.opened_ms)} · ${esc(x.code||'')}`,href:'#alerts',act:'View alert'})}
  for(const f of down)items.push({rank:1,src:'api',cls:'warn',title:`${f.name} unavailable`,text:`The dashboard API ${WHY[f.err]||'failed'} · state unknown, not assumed healthy${f.note||''}`,href:'#',act:'Retry',retry:true});
  items.sort((a,b)=>a.rank-b.rank||(b.at||0)-(a.at||0));
  const active=items.filter(i=>i.rank<3),recent=items.filter(i=>i.rank===3);
  const monitored=nAll+cAll;
  const healthy=!pend&&!active.length&&!down.length&&!cUn&&monitored>0;
  return {panelsFailed:!!panels.failed,subsFailed:!!subs.failed,incFailed:!!inc.failed,pend,oldest:old.length?Math.min(...old):null,panelsPend:P(panels),subsPend:P(subs),incPend:P(inc),items,active,recent,nOn,nAll,nOff,pBad,cOn,cAll,cUn,cBad,openInc,down,healthy,monitored,
    panelsOk:panels.ok,panelCount:panels.ok?(panels.data.panels||[]).filter(x=>x.panel.enabled!==false&&x.state!=='disabled').length:null,subsOk:subs.ok,incOk:inc.ok,
    availability:subs.ok?subs.data.availability_30d:null};
}

const U=window.UI;
// Monitors: a target counts as working only with a fresh successful result.
function monState(x){const f=(x.families||[]).find(f=>f.latest)||{},o=f.latest?.outcome;return !x.target.enabled?'paused':o==='ok'?'ok':o==='failed'?'bad':'unconfirmed'}
function paint(m,tg,lists){
  const lead=m.active[0],n=m.active.length,hist=m.recent.length;
  const total=[m.nAll?`${fmt(m.nOn)} of ${fmt(m.nAll)} nodes online`:'',m.cAll?`${fmt(m.cOn)} of ${fmt(m.cAll)} configurations working`:''].filter(Boolean).join(' · ');
  const rest=[...m.active.slice(lead?1:0),...m.recent];
  const label=rest.length?(n>1?`View all ${n} incidents`:`View recent history (${hist})`):'';
  const short=n>1?`${n} alerts`:`Recent (${hist})`;
  const toggle=label?`<button type="button" class="chip ${lead?.cls==='bad'?'bad':lead?'warn':'muted'} attntoggle" data-ovtoggle data-label="${esc(short)}" aria-label="${esc(label)}" aria-expanded="${expanded}" aria-controls="attnAll"><span>${expanded?'Hide':short}</span>${U.ic('next')}</button>`:'';
  let head;
  if(lead){
    head=`<div class="notice ${lead.cls==='bad'?'':'nwarn'} attnlead ${lead.cls}"${m.pend?' aria-busy="true"':''}><span class="mark">${U.ic('warn')}</span><a class="grow" href="${lead.href}" ${lead.retry?'data-ovretry':''}><b>${String(lead.title).replace(/[\u{1F1E6}-\u{1F1FF}]{2}\s*/gu,"")}</b><small>${lead.text}</small></a>${toggle||`<a class="chip ${lead.cls==='bad'?'bad':'warn'}" href="${lead.href}">${lead.act} ${U.ic('next')}</a>`}</div>`;
  }else if(m.pend){
    head=`<div class="notice nunk attnlead unk slim" aria-busy="true"><span class="mark">${U.ic('clock')}</span><div class="grow"><b>Checking services…</b><small>Fresh results appear as each source answers.</small></div>${toggle}</div>`;
  }else if(m.healthy){
    head=`<div class="notice nok attnlead ok slim"><span class="mark">${U.ic('check')}</span><div class="grow"><b>All monitored services working</b><small>${total}</small></div>${toggle}</div>`;
  }else if(m.cUn){
    head=`<div class="notice nunk attnlead unk slim"><span class="mark">${U.ic('clock')}</span><div class="grow"><b>No active incident · ${fmt(m.cUn)} result${m.cUn>1?'s':''} not confirmed yet</b><small>${total||'Waiting for the first verified test.'}</small></div>${toggle}</div>`;
  }else{
    head=`<div class="notice nunk attnlead unk slim"><span class="mark">${U.ic('info')}</span><div class="grow"><b>Nothing monitored yet</b><small>Connect a VPN panel or add a subscription to start monitoring.</small></div>${toggle}</div>`;
  }
  const list=rest.length?`<div class="attnwrap card" ${expanded?'':'hidden'} id="attnAll"><div class="rows">${rest.map(i=>`<a class="row" href="${i.href}" ${i.retry?'data-ovretry':''}><span class="grow"><b class="clip">${i.title}</b><small class="clip">${i.text}</small></span>${U.chip(i.cls==='ok'?'Recovered':i.cls==='bad'?'Down':'Attention',i.cls==='ok'?'mint':i.cls==='bad'?'bad':'warn')}${U.ic('next')}</a>`).join('')}</div></div>`:'';
  const html=head+list;
  const el=by('attn');if(el._last!==html){el._last=html;el.innerHTML=html}
  const svc=by('ovServices');
  if(svc){
    const wait='Loading…';
    const nodesSub=m.panelsPend?wait:m.panelsFailed||!m.panelsOk?'Panel data unavailable':m.pBad?`${m.pBad} panel${m.pBad>1?'s':''} not answering`:m.nAll?(m.nOff?`${m.nOff} offline`:m.nAll-m.nOn?`${m.nAll-m.nOn} state unknown`:'All online'):m.panelCount?'No nodes reported yet':'No panel connected';
    const cfgSub=m.subsPend?wait:m.subsFailed||!m.subsOk?'Subscription data unavailable':!m.cAll?'No configuration yet':[m.cBad.length?`${m.cBad.length} down`:'',m.cUn?`${fmt(m.cUn)} not confirmed`:'',m.availability!=null?`30d ${T.pct(m.availability,2)}`:''].filter(Boolean).join(' · ')||'All working';
    const panelSub=m.panelsPend?wait:m.panelsFailed||!m.panelsOk?'Panel data unavailable':m.panelCount?(m.pBad?`${m.pBad} not answering`:'Reading panel APIs'):'No panel connected';
    let mon='—',monCls='muted',monSub='Monitor data unavailable';
    if(tg.err==='pending')monSub=wait;
    if(tg.ok){const ts=(tg.data.targets||[]);const st=ts.map(monState),on=st.filter(x=>x==='ok').length,bad=st.filter(x=>x==='bad').length,un=st.filter(x=>x==='unconfirmed').length,act=ts.filter(x=>x.target.enabled).length;
      mon=act?`${fmt(on)} / ${fmt(act)}`:'—';monCls=!act?'muted':bad?'bad':un?'warn':'mint';monSub=!ts.length?'No monitor yet':[bad?`${bad} failing`:'',un?`${un} not confirmed`:''].filter(Boolean).join(' · ')||'All checks passing'}
    const cnt=(v,c)=>U.chip(v,c);
    const h=U.row('panels','panels','VPN panels',panelSub,m.panelsOk&&m.panelCount!=null?cnt(m.pBad?`${fmt(m.panelCount-m.pBad)} / ${fmt(m.panelCount)}`:`${fmt(m.panelCount)} connected`,!m.panelsOk||m.pBad?'bad':m.panelCount?'mint':'muted'):cnt('—','muted'))
      +U.row('panels','network','VPN nodes',nodesSub,cnt(m.nAll?`${fmt(m.nOn)} / ${fmt(m.nAll)}`:'—',m.pBad||!m.panelsOk?'bad':m.nAll&&m.nOn<m.nAll?'warn':m.nAll?'mint':'muted'))
      +agentRow(R.ag)
      +U.row('subs','subs','Configurations',cfgSub,cnt(m.cAll?`${fmt(m.cOn)} / ${fmt(m.cAll)}`:'—',m.cBad.length||!m.subsOk?'bad':m.cAll&&m.cOn===m.cAll?'mint':m.cAll?'warn':'muted'))
      +U.row('network','trend','Monitors',monSub,cnt(mon,monCls))
      +U.row('alerts','alerts','Open alerts',m.incOk&&!m.incFailed?(m.openInc.length?'Needs attention':'No open alert'):'Alert data unavailable',cnt(m.incOk?fmt(m.openInc.length):'—',!m.incOk?'warn':m.openInc.length?'bad':'mint'));
    const age=m.oldest?`<p class="small ovage">Some values are from ${U.time(m.oldest)} · retrying</p>`:'';
    const h2=h+age;
    if(svc._last!==h2){svc._last=h2;svc.innerHTML=h2}
  }
  const nb=by('ovNodes');
  if(nb){
    const all=[];for(const {x,l} of lists)if(l?.ok)for(const nd of l.data.nodes||[])all.push({p:x.panel,n:nd});
    const rank=z=>z.n.state!=='online'?0:z.n.open_event==='traffic_drop'?1:2;
    all.sort((a,b)=>rank(a)-rank(b)||(b.n.down_bps||0)-(a.n.down_bps||0));
    const h=!all.length&&m.pend?'<p class="small empty" aria-busy="true">Loading nodes…</p>':!all.length?`<p class="small empty">${m.panelsOk?(m.panelCount?'No node reported by the connected panels yet.':'Connect a VPN panel to see its nodes here.'):'Node data unavailable.'}</p>`:all.slice(0,3).map(({p,n})=>{
      const off=n.state!=='online',slow=!off&&n.open_event==='traffic_drop',name=T.stripFlag(n.name)||n.name;
      const since=off?(n.latest_event&&n.latest_event.end_ms==null?n.latest_event.start_ms:n.last_online_ms):null;
      const sub=off?(since?`Offline for ${T.dur(Date.now()-since)}`:'Reported offline'):n.down_bps!=null?`${T.mbps(n.down_bps)} ↓`:'No traffic reading';
      const tr=(n.trend||[]).map(v=>v==null?null:Number(v));
      return U.row(nodeLink(p.id,n),'',esc(name),sub,U.chip(off?'Offline':slow?'Slow':'Online',off?'bad':slow?'warn':'mint'),tr.some(v=>v!=null)?U.spark(tr,off?'var(--red)':slow?'var(--orange)':'var(--chart)'):'',U.flagOf(n.name)).replace('href="#'+'#','href="#')}).join('');
    if(nb._last!==h){nb._last=h;nb.innerHTML=h}
  }
  const rb=by('ovRecovery');
  if(rb){const r=m.recent[0];
    const h=r?`<a class="card pad between recovery" href="${r.href}"><div><small>Latest recovery</small><b>${r.title.replace(/ recovered$/,'').replace(/[\u{1F1E6}-\u{1F1FF}]{2}\s*/gu,"")} · ${esc(r.text)}</b></div>${U.ic('next')}</a>`:'';
    if(rb._last!==h){rb._last=h;rb.innerHTML=h}}
}
// Progressive load: every widget paints as soon as its own request answers.
// Node lists start right after the panel list (at most 4 at a time). A
// running load is never aborted by the 15 s loop (no starvation); a resume
// or retry cancels it and starts over. The last good result of each source
// is kept (with its time) when a later request fails.
const R={lists:new Map()};let busy=false,paintT=0;
const PENDING={ok:false,err:'pending'};
function keep(prev,r){const at=Date.now();
  if(r.ok)return {...r,at};
  if(prev?.ok&&r.err!=='auth')return {...prev,failed:r.err};
  return {...r,at}}
// Strip values for a panel source: only fresh, successful reads are summed.
function scopeStrip(panels){
  const st=by('ovStrip');if(!st)return;let sc='host';try{sc=localStorage.getItem('ivm-ov-scope')||'host'}catch{}
  if(sc==='host')return;
  const all=panels.ok?(panels.data.panels||[]).filter(x=>x.panel.enabled!==false):[];
  const chosen=sc==='all'?all:all.filter(x=>String(x.panel.id)===sc);
  const name=sc==='all'?'All panels':chosen[0]?.panel.name||'Panel removed';
  const put=(id,v)=>{const e=by(id);if(e&&e.textContent!==v)e.textContent=v};
  put('scopeName',name);
  const fresh=chosen.filter(x=>x.state==='ok'&&x.snapshot),sum=f=>{const v=fresh.map(f).filter(n=>n!=null);return v.length?v.reduce((a,b)=>a+b,0):null};
  const f=n=>n==null?'—':fmt(n),on=sum(x=>x.snapshot.nodes?.connected),tot=sum(x=>x.snapshot.nodes?.total);
  put('p-online',panels.err==='pending'?'…':f(sum(x=>x.snapshot.users?.online)));
  put('p-active',panels.err==='pending'?'…':f(sum(x=>x.snapshot.users?.active)));
  put('p-nodes',tot==null?'—':`${f(on)} / ${f(tot)}`);
  const s=by('scopeState');if(s){const h=!panels.ok?'':!chosen.length?U.chip(sc==='all'?'No panel connected':'Not found','muted'):fresh.length<chosen.length?U.chip(`${fresh.length} of ${chosen.length} answering`,'warn'):U.chip(sc==='all'&&chosen.length>1?'Combined':'Connected','mint');if(s._h!==h){s._h=h;s.innerHTML=h}}
}
window.IVMOv={panels:()=>{const p=R.panels;return p?.ok?(p.data.panels||[]).filter(x=>x.panel.enabled!==false).map(x=>({id:x.panel.id,name:x.panel.name,kind:x.kind_label})):[]}};
document.addEventListener('ivm-scope',()=>repaint());
function repaint(){if(paintT)return;paintT=requestAnimationFrame(()=>{paintT=0;if(!by('attn'))return;
  const panels=R.panels||PENDING,enabled=panels.ok?(panels.data.panels||[]).filter(x=>x.panel.enabled!==false):[];
  scopeStrip(panels);
  const lists=enabled.map(x=>({x,l:x.state!=='ok'?null:R.lists.get(x.panel.id)||PENDING}));
  paint(model(panels,lists,R.subs||PENDING,R.inc||PENDING),R.tg||PENDING,lists)})}
async function load(force){
  if(busy&&!force)return;
  const my=++seq;ctrl?.abort();const ac=ctrl=new AbortController();busy=true;
  const take=(k,r)=>{if(my!==seq||r.err==='cancel')return;R[k]=keep(R[k],r);repaint()};
  const nodes=async r=>{if(!r.ok)return;
    const q=(r.data.panels||[]).filter(x=>x.panel.enabled!==false&&x.state==='ok');
    const work=async()=>{for(let x;(x=q.shift());){const l=await get(`api/v1/panels/${x.panel.id}/nodes`,ac.signal);
      if(my!==seq||l.err==='cancel')return;R.lists.set(x.panel.id,keep(R.lists.get(x.panel.id),l));repaint()}};
    await Promise.all([work(),work(),work(),work()])};
  try{await Promise.all([
    get('api/v1/panels',ac.signal).then(r=>{take('panels',r);return nodes(r)}),
    get('api/v1/subscriptions',ac.signal).then(r=>take('subs',r)),
    get('api/v1/incidents',ac.signal).then(r=>take('inc',r)),
    get('api/v1/targets?range=1d',ac.signal).then(r=>take('tg',r)),
    get('api/v1/agents',ac.signal).then(r=>take('ag',r))])}
  finally{if(my===seq)busy=false}
}
function loop(force){clearTimeout(timer);if(!by('attn'))return;if(!document.hidden)load(force).catch(()=>{});timer=setTimeout(loop,15000)}
document.addEventListener('click',e=>{
  const t=e.target.closest('[data-ovtoggle]');
  if(t){expanded=!expanded;const w=by('attnAll');if(!w)return;t.setAttribute('aria-expanded',String(expanded));
    t.firstElementChild.textContent=expanded?'Hide':t.dataset.label;t.classList.toggle('open',expanded);
    const fx=window.IVMFx,still=fx?.reduced();
    if(expanded){w.hidden=false;if(!still)w.animate([{height:'0px',opacity:0},{height:w.scrollHeight+'px',opacity:1}],{duration:260,easing:'cubic-bezier(.2,.75,.25,1)'})}
    else if(still)w.hidden=true;else w.animate([{height:w.scrollHeight+'px',opacity:1},{height:'0px',opacity:0}],{duration:200,easing:'ease-in'}).finished.then(()=>{if(!expanded)w.hidden=true});
    by('attn')._last=null;return}
  if(e.target.closest('[data-ovretry]')){e.preventDefault();loop(true)}
});
document.addEventListener('ivm-render',e=>{clearTimeout(timer);if(e.detail==='home'){repaint();loop()}});
document.addEventListener('ivm-resume',()=>{if(by('attn'))loop(true)});
window.IVMOverview={model,cfgState};
if(by('attn'))loop();
})();
