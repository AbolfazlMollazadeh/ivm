"use strict";
// Overview: the most important active problem first (or a truthful healthy
// summary), each linked straight to the affected node, configuration or
// alert with its time range; then one compact list of services with real
// counts ("5 of 7 nodes online", never a green panel badge over an outage).
(()=>{
const by=id=>document.getElementById(id);
const T=window.Timeline;
const esc=x=>String(x??'').replace(/[&<>"']/g,c=>({'&':'&amp;','<':'&lt;','>':'&gt;','"':'&quot;',"'":'&#39;'}[c]));
const fmt=n=>n==null?'—':Number(n).toLocaleString('en-US');
let timer=0,seq=0;
async function get(path){
  const r=await fetch(path,{credentials:'same-origin',cache:'no-store',headers:{Accept:'application/json'}});
  if(r.status===401){document.dispatchEvent(new CustomEvent('ivm-session-expired'));throw new Error('signed out')}
  return r.ok?r.json():null;
}
const H=36e5,RANGE_MS={'6h':6*H,'12h':12*H,'24h':24*H,'7d':168*H};
// Link to a node page with a window that frames the event.
function nodeLink(pid,n,e){
  const q=new URLSearchParams();
  if(e){const end=e.end_ms??Date.now(),len=end-e.start_ms,r=Object.keys(RANGE_MS).find(k=>RANGE_MS[k]>=len*1.5+2*H)||'7d';
    if(r!=='24h')q.set('r',r);const to=Math.round(e.start_ms+len/2+RANGE_MS[r]/2);if(to<Date.now()-6e4)q.set('end',to);q.set('ev',e.kind+':'+e.start_ms)}
  const s=q.toString();return `#panels/panel/${pid}/node/${encodeURIComponent(n.id)}${s?'?'+s:''}`;
}
function nodeItems(p,list){
  const out=[];
  for(const n of list.nodes||[]){
    const nm=esc(T.stripFlag(n.name)||n.name),fl=T.flag(n.name);
    const name=(fl?fl+' ':'')+nm;
    if(!list.panel_ok)continue; // a panel outage is reported once, below
    const open=n.latest_event&&n.latest_event.end_ms==null?n.latest_event:null;
    if(n.state!=='online'||open?.kind==='offline'){
      const since=open?.kind==='offline'?open.start_ms:n.last_online_ms;
      out.push({rank:0,cls:'bad',title:`${name} offline`,text:since?`since ${T.when(since)}${open?.last_ok_ms?` · last seen online ${T.when(open.last_ok_ms)}`:''} · ${T.dur(Date.now()-since)} so far`:'reported offline by the panel',href:nodeLink(p.id,n,open),act:'View node'});
    }else if(open?.kind==='traffic_drop'){
      out.push({rank:1,cls:'warn',title:`${name} download ${Math.round(open.change_pct??0)}%`,text:`${T.mbps(open.value_bps)}, usually ${T.mbps(open.baseline?.bps)} · since ${T.when(open.start_ms)}`,href:nodeLink(p.id,n,open),act:'View node'});
    }else if(n.latest_event&&Date.now()-n.latest_event.end_ms<36*H){
      const e=n.latest_event;
      out.push({rank:3,cls:'ok',title:`${name} recovered`,text:e.kind==='offline'?`at ${T.when(e.end_ms)} after ${T.dur(e.observed_ms??(e.end_ms-e.start_ms))} observed offline`:`download back at ${T.when(e.end_ms)} after a ${T.dur(e.end_ms-e.start_ms)} drop`,href:nodeLink(p.id,n,e),act:'See what happened',at:e.end_ms});
    }
  }
  return out;
}
async function load(){
  const my=++seq;
  const [panels,subs,inc]=await Promise.all([get('api/v1/panels').catch(()=>null),get('api/v1/subscriptions').catch(()=>null),get('api/v1/incidents').catch(()=>null)]);
  const lists=await Promise.all((panels?.panels||[]).filter(x=>x.panel.enabled!==false).map(x=>get(`api/v1/panels/${x.panel.id}/nodes`).then(l=>({x,l})).catch(()=>({x,l:null}))));
  if(my!==seq||!by('attn'))return;
  const items=[];let nOn=0,nAll=0,pBad=0;
  for(const {x,l} of lists){
    if(x.state!=='ok'){pBad++;items.push({rank:0,cls:'bad',title:`${esc(x.panel.name)} not answering`,text:`Panel API unreachable · node states unknown until it answers`,href:`#panels/panel/${x.panel.id}`,act:'View panel'});continue}
    if(!l)continue;
    for(const n of l.nodes||[]){nAll++;if(n.state==='online')nOn++}
    items.push(...nodeItems(x.panel,l));
  }
  let cOn=0,cAll=0,cBad=[];
  for(const s of subs?.subscriptions||[])for(const c of s.configs){if(c.config.removed_ms!=null||!s.subscription.enabled)continue;cAll++;
    const o=c.health?.last_outcome;if(o==='verified')cOn++;else if(o&&!['waiting','inconclusive','unsupported'].includes(o))cBad.push(c)}
  if(cBad.length){const c=cBad[0],nm=c.config.name||c.config.label;
    items.push({rank:2,cls:'bad',title:cBad.length>1?`${cBad.length} configurations failing`:`${esc(T.stripFlag(nm)||nm)} failing`,text:c.health?.last_success_ms?`last success ${T.ago(c.health.last_success_ms)}`:'no successful test yet',href:cBad.length>1?'#subs':`#subs/config/${encodeURIComponent(c.config.id)}`,act:cBad.length>1?'View configurations':'View configuration'})}
  const openInc=(inc?.incidents||[]).filter(i=>i.incident.state==='open');
  items.sort((a,b)=>a.rank-b.rank||(b.at||0)-(a.at||0));
  const active=items.filter(i=>i.rank<3),recent=items.filter(i=>i.rank===3);
  const lead=active[0]||recent[0];
  const total=`${nAll?`${fmt(nOn)} of ${fmt(nAll)} nodes online`:''}${nAll&&cAll?' · ':''}${cAll?`${fmt(cOn)} of ${fmt(cAll)} configurations working`:''}`;
  const head=!lead?`<div class="attnlead ok"><i class="sico s-ok" aria-hidden="true">✓</i><div><b>${nAll||cAll?'Everything monitored is working':'Nothing to report yet'}</b><small>${total||'Connect a VPN panel or add a subscription to start monitoring.'}</small></div></div>`
    :`<a class="attnlead ${lead.cls}" href="${lead.href}"><i class="sico s-${lead.cls}" aria-hidden="true">${lead.cls==='ok'?'✓':'!'}</i><div><small class="attnk">${active.length?(active.length>1?`${active.length} problems · most important`:'Needs attention'):'Recent incident · now healthy'}</small><b>${lead.title}</b><small>${lead.text}</small></div><span class="attnact">${lead.act} ›</span></a>`;
  const more=[...active.slice(lead===active[0]?1:0,4),...recent.filter(i=>i!==lead).slice(0,2)];
  by('attn').innerHTML=head+(more.length?`<ul class="attnmore">${more.map(i=>`<li><a href="${i.href}"><i class="dot ${i.cls}" aria-hidden="true"></i><span class="grow"><b>${i.title}</b><small>${i.text}</small></span><span aria-hidden="true">›</span></a></li>`).join('')}</ul>`:'');
  const svc=by('ovServices');
  if(svc){
    const rowH=(href,title,val,cls,sub)=>`<a class="row" href="${href}"><span class="grow"><b>${title}</b>${sub?`<small>${sub}</small>`:''}</span><bdi class="rate ${cls}">${val}</bdi><span class="caret" aria-hidden="true">›</span></a>`;
    svc.innerHTML=
      rowH('#panels','VPN nodes',nAll?`${fmt(nOn)} <span class="dim">of ${fmt(nAll)}</span>`:'—',pBad?'red':nAll&&nOn<nAll?'warn':nAll?'mint':'',pBad?`${pBad} panel${pBad>1?'s':''} not answering`:(panels?.panels||[]).length?`${(panels.panels||[]).length} panel${panels.panels.length>1?'s':''}`:'No panel connected')
      +rowH('#subs','Configurations',cAll?`${fmt(cOn)} <span class="dim">of ${fmt(cAll)}</span>`:'—',cBad.length?'red':cAll&&cOn===cAll?'mint':'',subs?.availability_30d!=null?`30-day availability ${T.pct(subs.availability_30d,2)}`:'')
      +rowH('#alerts','Open alerts',fmt(openInc.length),openInc.length?'red':'mint','');
  }
}
function loop(){clearTimeout(timer);if(!by('attn'))return;if(!document.hidden)load().catch(()=>{});timer=setTimeout(loop,30000)}
document.addEventListener('ivm-render',e=>{clearTimeout(timer);if(e.detail==='home')loop()});
document.addEventListener('visibilitychange',()=>{if(!document.hidden&&by('attn'))loop()});
if(by('attn'))loop();
})();
