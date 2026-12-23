"use strict";
// Alerts: one list of incidents. Each one says what happened, to what, the
// probable cause and what to do; the rest opens on request.
(()=>{
const U=window.UI,A=window.IVMApp,by=id=>document.getElementById(id),esc=U.esc;
let list=null,mode='open',jump='';
const PAGE={monitor:'network',config:'subs/config',node:'agents',panel:'panels/panel',feed:'subs/feed',subs:'subs',telegram:'bot',server:'server'};
function item(x){
  const i=x.incident,open=i.state==='open',s=x.subject||{},href=PAGE[s.kind]+(s.id?'/'+s.id:''),silent=open&&i.silence_until_ms>Date.now(),e=i.explanation||{steps:x.action?[x.action]:[]};
  const ev=open?i.last_evidence:(i.recover_evidence||i.last_evidence),facts=[ev?.detail,ev?.value!=null?'Measured '+ev.value+' '+(ev.unit||''):''].filter(Boolean);
  const E={...e,evidence:e.evidence?.length?e.evidence:facts,likely_cause:x.cause||e.likely_cause};
  return '<details class="card inc" data-k="i'+i.id+'" data-iid="'+i.id+'" data-state="'+i.state+'"'+(jump===String(i.id)?' open':'')+'><summary><i class="point '+(!open?'mint':i.severity==='critical'?'bad':'warn')+'"></i><span class="grow"><b>'+esc(x.title)+'</b><small>'+esc(U.where(i))+'</small>'+(open&&x.cause?'<small class="cause">'+esc(x.cause)+'</small>':'')+'</span>'
    +(silent?'<span class="chip muted">Muted</span>':open&&i.ack_ms?'<span class="chip muted">Seen</span>':'')+(open?'<span class="sev '+(i.severity==='critical'?'bad':'warn')+'">'+(i.severity==='critical'?'Critical':'Warning')+'</span>':'')+'<time>'+(open?U.span(Date.now()-i.opened_ms):U.ago(i.resolved_ms))+'</time></summary><div class="stack incbody">'
    +IVMDiag.brief(E,{what:x.title+': '+U.where(i)+'.',impact:open?IVMDiag.impact(i.rule):''})+IVMDiag.more(E,{key:'m'+i.id,from:i.source||'the Mother server'})
    +'<p class="small">Started '+U.time(i.opened_ms,true)+(open?'':' · recovered '+U.time(i.resolved_ms,true)+' after '+U.span(i.resolved_ms-i.opened_ms))+(silent?' · no messages until '+U.time(i.silence_until_ms,true):'')+' · '+esc(x.code)+'</p>'
    +'<div class="flex wrap">'+(open&&['monitor','config','node'].includes(s.kind)?IVMDiag.button(s.kind,s.id,i.resource,i.source||''):'')+(open&&!i.ack_ms?U.btn('data-inc="ack"','Mark as seen','check'):'')+(open&&!silent?U.btn('data-inc="silence"','Mute for 1 hour','pause'):'')+'<a class="btn" href="#'+href+'">Open its page</a></div></div></details>'}
A.page('alerts',{every:15000,ready:()=>!!list,enter(p){jump=p[0]||''},async load(){list=(await U.get('api/v1/incidents')).incidents||[];const j=jump&&list.find(x=>String(x.incident.id)===jump);if(j&&j.incident.state!=='open'&&mode==='open')mode='recovered'},
  html(_,st){
    if(!list)return st.failed?A.lost('The alerts'):'';
    const count=list.filter(x=>x.incident.state==='open'&&!x.incident.parent_id).length,open=list.filter(x=>x.incident.state==='open'),done=list.filter(x=>x.incident.state!=='open'),L=(mode==='open'?open:done).slice(0,60);
    // Results of one shared cause stay inside it instead of filling the list.
    const own=L.filter(x=>!x.incident.parent_id||!L.some(y=>y.incident.id===x.incident.parent_id)),kids=id=>L.filter(x=>x.incident.parent_id===id);
    return '<div class="between">'+U.tabs([['open','Active'+(count?' '+count:'')],['recovered','Recovered']],mode,v=>'data-imode="'+v+'"')+'</div><div class="stack" id="incList" data-keyed>'+own.map(x=>'<div data-v="'+x.incident.id+'">'+item(x)+(kids(x.incident.id).length?'<details class="more kids" data-k="k'+x.incident.id+'"><summary>'+kids(x.incident.id).length+' affected</summary><div class="stack">'+kids(x.incident.id).map(item).join('')+'</div></details>':'')+'</div>').join('')+'</div>'
      +(own.length?'':U.box(mode==='open'?U.empty('check','No active problem','When something breaks, it appears here with the likely cause and what to do.'):U.empty('clock','No recovered problem yet','')))}
  ,after(){if(!jump)return;const el=document.querySelector('[data-iid="'+CSS.escape(jump)+'"]');if(el){el.open=true;el.scrollIntoView({block:'center'});jump=''}}});
document.addEventListener('click',async e=>{let b;
  if((b=e.target.closest('[data-imode]'))){mode=b.dataset.imode;return A.paint(true)}
  if(!(b=e.target.closest('[data-inc]')))return;const id=b.closest('[data-iid]').dataset.iid,a=b.dataset.inc;b.disabled=true;
  const r=await U.api('POST','api/v1/incidents/'+id+'/'+a,a==='silence'?{minutes:60}:undefined).catch(()=>null);
  A.toast(r?.ok?(a==='ack'?'Marked as seen':'No messages about this for 1 hour'):'The change could not be saved. Try again');A.run()});
})();
