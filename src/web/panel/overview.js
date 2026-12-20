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
const RULE={host_cpu:'CPU pressure',host_memory:'Low memory',host_disk:'Disk almost full',host_io:'Disk I/O pressure',check_failure:'Monitor unreachable',packet_loss:'Packet loss',panel_read:'Panel connection lost',node_down:'Node disconnected',node_traffic:'Node traffic drop',nodes_multi:'Several nodes down',subscription_refresh:'Subscription refresh failing',config_failure:'Configuration failing',certificate:'Certificate renewal due',notification_queue:'Notification queue stuck'};
// Which overview source already shows an incident of this rule.
const SHOWN_BY={node_down:'node',node_traffic:'node',nodes_multi:'node',panel_read:'panel',config_failure:'config'};

// Pure model (exported for tests): all inputs are get() results.
function model(panels,lists,subs,inc,now=Date.now()){
  const items=[],down=[];let nOn=0,nAll=0,pBad=0;
  if(!panels.ok)down.push({name:'VPN panels',err:panels.err});
  for(const {x,l} of lists){
    if(x.state!=='ok'||(l?.ok&&l.data.panel_ok===false)){pBad++;items.push({rank:0,src:'panel',cls:'bad',title:`${esc(x.panel.name)} not answering`,text:'Panel API unreachable · node states unknown until it answers',href:`#panels/panel/${x.panel.id}`,act:'View panel'});continue}
    if(!l?.ok){down.push({name:esc(x.panel.name)+' nodes',err:l?.err||'network'});continue}
    for(const n of l.data.nodes||[]){nAll++;if(n.state==='online')nOn++}
    items.push(...nodeItems(x.panel,l.data));
  }
  let cOn=0,cAll=0,cUn=0;const cBad=[];
  if(!subs.ok)down.push({name:'Subscriptions',err:subs.err});
  for(const s of subs.ok?subs.data.subscriptions||[]:[])for(const c of s.configs||[]){
    if(c.config.removed_ms!=null||!s.subscription.enabled)continue;cAll++;
    const st=cfgState(c,s,now);if(st==='ok')cOn++;else if(st==='bad')cBad.push(c);else cUn++}
  if(cBad.length){const c=cBad[0],nm=c.config.name||c.config.label;
    items.push({rank:2,src:'config',cls:'bad',title:cBad.length>1?`${cBad.length} configurations failing`:`${esc(T.stripFlag(nm)||nm)} failing`,text:c.health?.last_success_ms?`last success ${T.ago(c.health.last_success_ms)}`:'no successful test yet',href:cBad.length>1?'#subs':`#subs/config/${encodeURIComponent(c.config.id)}`,act:cBad.length>1?'View configurations':'View configuration'})}
  if(!inc.ok)down.push({name:'Alerts',err:inc.err});
  const openInc=(inc.ok?inc.data.incidents||[]:[]).filter(i=>i.incident.state==='open');
  const srcs=new Set(items.filter(i=>i.rank<3).map(i=>i.src));
  for(const x of openInc){const i=x.incident,shown=SHOWN_BY[i.rule];if(shown&&srcs.has(shown))continue;
    items.push({rank:i.severity==='critical'?0:2,src:'incident',cls:i.severity==='critical'?'bad':'warn',title:esc(RULE[i.rule]||i.rule),text:`${esc(i.resource)} · open since ${T.when(i.opened_ms)} · ${esc(x.code||'')}`,href:'#alerts',act:'View alert'})}
  for(const f of down)items.push({rank:1,src:'api',cls:'warn',title:`${f.name} unavailable`,text:`The dashboard API ${WHY[f.err]||'failed'} · state unknown, not assumed healthy`,href:'#',act:'Retry',retry:true});
  items.sort((a,b)=>a.rank-b.rank||(b.at||0)-(a.at||0));
  const active=items.filter(i=>i.rank<3),recent=items.filter(i=>i.rank===3);
  const monitored=nAll+cAll;
  const healthy=!active.length&&!down.length&&!cUn&&monitored>0;
  return {items,active,recent,nOn,nAll,pBad,cOn,cAll,cUn,cBad,openInc,down,healthy,monitored,
    panelsOk:panels.ok,panelCount:panels.ok?(panels.data.panels||[]).length:null,subsOk:subs.ok,incOk:inc.ok,
    availability:subs.ok?subs.data.availability_30d:null};
}

function paint(m){
  const lead=m.active[0];
  const total=[m.nAll?`${fmt(m.nOn)} of ${fmt(m.nAll)} nodes online`:'',m.cAll?`${fmt(m.cOn)} of ${fmt(m.cAll)} configurations working`:''].filter(Boolean).join(' · ');
  let head;
  if(lead){
    head=`<a class="attnlead ${lead.cls}" href="${lead.href}" ${lead.retry?'data-ovretry':''}><i class="sico s-${lead.cls}" aria-hidden="true">!</i><div><small class="attnk">${m.active.length>1?`${m.active.length} active incidents · most important`:'Needs attention'}</small><b>${lead.title}</b><small>${lead.text}</small></div><span class="attnact">${lead.act} ›</span></a>`;
  }else if(m.healthy){
    head=`<div class="attnlead ok slim"><i class="sico s-ok" aria-hidden="true">✓</i><div><b>All monitored services working</b><small>${total}</small></div></div>`;
  }else if(m.cUn){
    head=`<div class="attnlead unk slim"><i class="sico s-unk" aria-hidden="true">·</i><div><b>No active incident · ${fmt(m.cUn)} result${m.cUn>1?'s':''} not confirmed yet</b><small>${total||'Waiting for the first verified test.'}</small></div></div>`;
  }else{
    head=`<div class="attnlead unk slim"><i class="sico s-unk" aria-hidden="true">·</i><div><b>Nothing monitored yet</b><small>Connect a VPN panel or add a subscription to start monitoring.</small></div></div>`;
  }
  const rest=[...m.active.slice(lead?1:0),...m.recent];
  const n=m.active.length,hist=m.recent.length;
  const label=rest.length?(n>1?`View all ${n} incidents`:`View recent history (${hist})`):'';
  const list=rest.length?`<div class="attnwrap" ${expanded?'':'hidden'} id="attnAll"><ul class="attnmore">${rest.map(i=>`<li><a href="${i.href}" ${i.retry?'data-ovretry':''}><i class="dot ${i.cls}" aria-hidden="true"></i><span class="grow"><b>${i.title}</b><small>${i.text}</small></span><span aria-hidden="true">›</span></a></li>`).join('')}</ul></div>`:'';
  const btn=label?`<button class="attntoggle" data-ovtoggle data-label="${esc(label)}" aria-expanded="${expanded}" aria-controls="attnAll"><span>${expanded?'Hide incidents':label}</span> <i aria-hidden="true">›</i></button>`:'';
  const html=head+btn+list;
  const el=by('attn');if(el._last!==html){el._last=html;el.innerHTML=html}
  const svc=by('ovServices');
  if(svc){
    const rowH=(href,title,val,cls,sub)=>`<a class="row" href="${href}"><span class="grow"><b>${title}</b>${sub?`<small>${sub}</small>`:''}</span><bdi class="rate ${cls}">${val}</bdi><span class="caret" aria-hidden="true">›</span></a>`;
    const nodesSub=!m.panelsOk?'Panel data unavailable':m.pBad?`${m.pBad} panel${m.pBad>1?'s':''} not answering`:m.panelCount?`${m.panelCount} panel${m.panelCount>1?'s':''}`:'No panel connected';
    const cfgSub=!m.subsOk?'Subscription data unavailable':[m.availability!=null?`30-day availability ${T.pct(m.availability,2)}`:'',m.cUn?`${fmt(m.cUn)} not confirmed`:''].filter(Boolean).join(' · ');
    const h=rowH('#panels','VPN nodes',m.nAll?`${fmt(m.nOn)} <span class="dim">of ${fmt(m.nAll)}</span>`:'—',m.pBad||!m.panelsOk?'red':m.nAll&&m.nOn<m.nAll?'warn':m.nAll?'mint':'',nodesSub)
      +rowH('#subs','Configurations',m.cAll?`${fmt(m.cOn)} <span class="dim">of ${fmt(m.cAll)}</span>`:'—',m.cBad.length||!m.subsOk?'red':m.cAll&&m.cOn===m.cAll?'mint':m.cAll?'warn':'',cfgSub)
      +rowH('#alerts','Open alerts',m.incOk?fmt(m.openInc.length):'—',!m.incOk?'warn':m.openInc.length?'red':'mint',m.incOk?'':'Alert data unavailable');
    if(svc._last!==h){svc._last=h;svc.innerHTML=h}
  }
}
async function load(){
  const my=++seq;ctrl?.abort();const ac=ctrl=new AbortController();
  const [panels,subs,inc]=await Promise.all([get('api/v1/panels',ac.signal),get('api/v1/subscriptions',ac.signal),get('api/v1/incidents',ac.signal)]);
  const enabled=panels.ok?(panels.data.panels||[]).filter(x=>x.panel.enabled!==false):[];
  const lists=await Promise.all(enabled.map(x=>x.state!=='ok'?{x,l:null}:get(`api/v1/panels/${x.panel.id}/nodes`,ac.signal).then(l=>({x,l}))));
  if(my!==seq||!by('attn'))return;
  if([panels,subs,inc,...lists.map(z=>z.l||{})].some(r=>r.err==='cancel'))return;
  paint(model(panels,lists,subs,inc));
}
function loop(){clearTimeout(timer);if(!by('attn'))return;if(!document.hidden)load().catch(()=>{});timer=setTimeout(loop,15000)}
document.addEventListener('click',e=>{
  const t=e.target.closest('[data-ovtoggle]');
  if(t){expanded=!expanded;const w=by('attnAll');if(!w)return;t.setAttribute('aria-expanded',String(expanded));
    t.firstElementChild.textContent=expanded?'Hide incidents':t.dataset.label;
    const fx=window.IVMFx,still=fx?.reduced();
    if(expanded){w.hidden=false;if(!still)w.animate([{height:'0px',opacity:0},{height:w.scrollHeight+'px',opacity:1}],{duration:260,easing:'cubic-bezier(.2,.75,.25,1)'})}
    else if(still)w.hidden=true;else w.animate([{height:w.scrollHeight+'px',opacity:1},{height:'0px',opacity:0}],{duration:200,easing:'ease-in'}).finished.then(()=>{if(!expanded)w.hidden=true});
    by('attn')._last=null;return}
  if(e.target.closest('[data-ovretry]')){e.preventDefault();loop()}
});
document.addEventListener('ivm-render',e=>{clearTimeout(timer);if(e.detail==='home')loop()});
document.addEventListener('visibilitychange',()=>{if(!document.hidden&&by('attn'))loop()});
window.IVMOverview={model,cfgState};
if(by('attn'))loop();
})();
