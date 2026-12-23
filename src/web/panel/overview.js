"use strict";
// Overview: does everything work, what changed and what needs attention. The
// counts come from one snapshot of the server, the charts from one request
// for stored history. A stale or missing result is "not confirmed" and never
// counts as working.
(()=>{
const U=window.UI,A=window.IVMApp,esc=U.esc,n=U.count,fin=Number.isFinite;
let d=null,mons=null,metric=U.pref('ov-metric','ms'),mon=U.pref('ov-mon',''),pan=U.pref('ov-panel','');
const s=(k,one)=>n(k)+' '+one+(k===1?'':'s');
const START=[['subs','subs','Test your VPN','Add a subscription link. IVM checks that every configuration really connects.'],['panels','panels','Connect a VPN panel','See its nodes, users and traffic, and hear about it when a node goes down.'],['network','network','Watch a website or server','Get its response time and an alert when it stops answering.'],['agents','agents','Add another server','Check from a second place and watch that server too.'],['bot','bot','Get alerts in Telegram','A message when something breaks and when it works again.']];
// The one sentence of the page.
function verdict(d){
  const K=[['nodes','node'],['panels','VPN panel'],['vpn_nodes','VPN node'],['configs','configuration'],['monitors','monitor']];
  const total=K.reduce((a,[k])=>a+d[k].total,0),bad=K.filter(([k])=>d[k].bad),open=K.reduce((a,[k])=>a+d[k].total-d[k].ok-d[k].bad,0);
  const critical=d.incidents.some(i=>i.incident.severity==='critical');
  if(d.alerts)return ['nwarn'+(critical?' crit':''),'warn',s(d.alerts,'active problem'),bad.map(([k,t])=>s(d[k].bad,t)+' not working').join(' · ')||'The cause and the next step are below.'];
  if(bad.length)return ['nwarn','warn',bad.map(([k,t])=>s(d[k].bad,t)+' not working').join(' · '),'An alert opens if this lasts.'];
  // Earlier values never count as a healthy present.
  if(!A.current())return ['nunk','clock','The state right now is not known','The last measurement is from '+U.ago(d.at)+'.'];
  if(!total)return ['nunk','info','Nothing is monitored yet','Choose below what IVM should watch for you.'];
  if(open)return ['nunk','clock','No active problem',s(open,'result')+' not confirmed yet'];
  return ['nok','check','Everything works','Every node, configuration and monitor answered its last check.'];
}
const kpi=(h,t,c,does,sub,warn)=>'<a class="kpi" href="#'+h+'"><span>'+t+'</span><b>'+(c.total?n(c.ok)+' <i>/ '+n(c.total)+' '+does+'</i>':'—')+'</b>'+U.chip(sub||(!c.total?'None added':c.bad?n(c.bad)+' not working':c.ok<c.total?n(c.total-c.ok)+' not confirmed':'All '+does),c.bad?'bad':sub&&warn?'warn':!c.total||c.ok<c.total?'muted':'mint')+'</a>';

// ---- charts ------------------------------------------------------------------------
// The monitor that is drawn: the last choice, else one that fails, else the first.
const chosen=()=>{if(!mons?.length)return null;return mons.find(x=>String(x.target.id)===mon)||mons.find(x=>x.state==='failing'||x.state==='offline')||mons[0]};
function ask(){const m=chosen(),p=['host',d?.configs.total&&'subs',d?.panels.total&&'traffic',m&&'monitor'].filter(Boolean);return {parts:p.join(','),monitor:m?.target.id,panel:d?.panels.total?pan:''}}
const setup=(icon,t,sub,h,b)=>U.empty(icon,t,sub,'<a class="btn" href="#'+h+'">'+b+'</a>');
const METRIC=[['ms','Response time'],['loss','Packet loss'],['up','Availability']];
function drawMonitor(h,key,m,label){
  const S=m==='ms'?[{n:'Response time',v:h.ms,max:h.ms_max},...(h.jitter.some(fin)?[{n:'Jitter',v:h.jitter,h:'jitter'}]:[])]:m==='loss'?[{n:'Packet loss',v:h.loss}]:[{n:'Availability',v:h.up}],marks=U.bands(h,k=>h.up[k]!=null&&h.up[k]<50,'Checks failed'),t=h.ok+h.failed;
  return (m==='loss'&&!h.sent?'<p class="mnone">This type of check opens one connection at a time, so it has no packet loss. Choose a Ping monitor for that.</p>':U.chart(key,h,S,{unit:m==='ms'?'ms':'%',tall:true,marks,label:label+', '+METRIC.find(x=>x[0]===m)[1],none:'No check was recorded in this range.',...(m==='up'?{lo:0,hi:100}:{})}))
    +'<div class="between wrap">'+U.facts([['Average',U.ms(h.avg)],['95% of checks within'+U.hint('p95'),h.p95!=null?U.ms(h.p95):null],['Lowest and highest',h.min!=null?U.ms(h.min)+' to '+U.ms(h.max):null],['Availability'+U.hint('availability'),t?U.pct(h.ok/t*100)+' of '+s(t,'check'):'—'],['Packet loss'+U.hint('loss'),h.sent?U.pct((h.sent-Math.min(h.received,h.sent))/h.sent*100):null]])+(m==='ms'&&S.length>1?U.legend(S):'')+'</div>'}
function network(e){
  const x=chosen(),N=window.IVMNetwork;
  if(!d.monitors.total)return U.pane('Network performance',setup('network','No destination is checked yet','Add a website, server or port to see its response time, loss and availability here.','network','Add a monitor'),'','id="ovNet"');
  const by=new Map();for(const m of mons||[]){const k=m.source?.kind==='node'?m.source.name||'Removed node':'Mother server';(by.get(k)||by.set(k,[]).get(k)).push(m)}
  const src=x?.source?.kind==='node'?x.source.name:'the Mother server';
  const sel=x?'<select class="pick" id="ovMon" aria-label="Monitor">'+[...by].map(([k,l])=>'<optgroup label="'+esc(k)+'">'+l.map(m=>'<option value="'+m.target.id+'"'+(m===x?' selected':'')+'>'+esc(m.target.name)+(by.size>1?' · '+esc(k):'')+'</option>').join('')+'</optgroup>').join('')+'</select>':'';
  const h=e.v?.monitor;
  return U.pane('Network performance','<div class="between wrap"><small>'+(x?'<a href="#network/'+x.target.id+'">'+esc(x.target.name)+'</a>, checked from '+esc(src):'')+'</small>'+U.tabs(METRIC,metric,v=>'data-ovm="'+v+'"')+'</div>'+(h?drawMonitor(h,'ov-net',metric,x.target.name):U.pending(mons&&!x?{v:1}:e)),sel,'id="ovNet"')}
const share=(a,b)=>a.map((v,i)=>v==null||!(v+b[i])?null:v/(v+b[i])*100);
// Exact counts of configurations; paused ones are not part of the total.
const donut=c=>U.donut([['Working',c.ok,'d-ok'],['Failed',c.bad,'d-bad'],['Not tested yet',c.pending??c.total-c.ok-c.bad,'d-wait'],['Unclear result',c.unknown||0,'d-warn'],['Not supported',c.unsupported||0,'d-off'],['Paused',c.paused||0,'d-pause']],n(c.ok),'of '+n(c.total)+' work');
function trend(h,key,tall){const t=h.tests,all=t.ok+t.failed;return '<div class="between"><b class="small">Successful tests</b><span class="now">'+(all?'<b>'+U.pct(t.ok/all*100)+'</b> of '+n(all)+(t.unclear?' · '+n(t.unclear)+' unclear':''):'No finished test')+'</span></div>'+U.chart(key,h,[{n:'Successful tests',v:share(h.ok,h.failed)}],{unit:'%',lo:0,hi:100,small:!tall,ticks:tall?5:3,label:'Successful configuration tests',none:'No test finished in this range.'})}
function health(e){
  const f=d.feeds||{total:0,bad:0};
  if(!d.configs.total&&!d.configs.paused)return U.pane('Subscription health',f.total?U.empty('subs','No readable configuration','The subscription links contain nothing that can be tested.'):setup('subs','No subscription yet','IVM connects with every configuration and shows which really work.','subs','Add a subscription'),'','id="ovSubs"');
  const h=e.v?.subs;return U.pane('Subscription health',donut(d.configs)+(h?trend(h,'ov-subs'):U.pending(d.configs.total?e:{v:1})),'<a class="mini" href="#subs">'+s(f.total,'link')+(f.bad?', '+n(f.bad)+' failing':'')+'</a>','id="ovSubs"')}
// Traffic of VPN panels, with what is and is not part of it.
function traffic(h,key,sel){
  if(!h)return '';const P=h.panels,yes=P.filter(p=>p.supported),no=P.filter(p=>p.supported===false),wait=P.filter(p=>p.supported==null),S=[{n:'Download',v:h.down},{n:'Upload',v:h.up}];
  const names=l=>l.length>2?s(l.length,'panel'):l.map(p=>p.name).join(' and ');
  if(!yes.length)return no.length?'<p class="mnone">Not supported by '+(P.length===1?'this panel':'these panels')+': no traffic counter is reported.</p>':'<p class="mnone">Waiting for the first answer of '+(P.length===1?'the panel':'the panels')+'.</p>';
  const note=[no.length&&'Not included: '+names(no)+', which '+(no.length===1?'does':'do')+' not report traffic.',wait.length&&'No answer yet from '+names(wait)+'.',h.resets&&'A counter started again '+(h.resets===1?'once':h.resets+' times')+'; that step is left out.',h.failed&&n(h.failed)+' of '+n(h.reads)+' reads failed.'].filter(Boolean).join(' ');
  return U.chart(key,h,S,{unit:'Mbps',tall:true,label:'VPN traffic',note,none:'Two readings are needed before a speed can be shown.'})+'<div class="between wrap">'+U.facts([['Downloaded',U.bytes(h.down_bytes)],['Uploaded',U.bytes(h.up_bytes)],['Total in '+U.range(),U.bytes(h.down_bytes+h.up_bytes)],['Covers',P.length>1&&!sel?yes.length+' of '+s(P.length,'panel'):null]])+U.legend(S)+'</div>'}
const panelPick=(h,v,id)=>(h?.panels||[]).length>1||v?'<select class="pick" id="'+id+'" aria-label="Panel"><option value="">All panels</option>'+(h?.all||h?.panels||[]).map(p=>'<option value="'+p.id+'"'+(String(p.id)===String(v)?' selected':'')+'>'+esc(p.name)+'</option>').join('')+'</select>':'';
let names=null;
function vpn(e){
  if(!d.panels.total)return U.pane('VPN traffic',setup('panels','No VPN panel connected','Connect a panel to see its upload and download over time. IVM only reads it.','panels','Connect a panel'),'','id="ovVpn"');
  const h=e.v?.traffic;if(h&&!pan)names=h.panels;
  const one=pan&&h?.panels[0]?.name;
  return U.pane('VPN traffic','<small>'+(one?'Users of '+esc(one):'Users of all connected panels')+', not the traffic of this server</small>'+(h?traffic(h,'ov-vpn',pan):U.pending(e)),panelPick(h&&{panels:h.panels,all:names||h.panels},pan,'ovPan'),'id="ovVpn"')}
function resources(e){
  const h=e.v?.host,w=U.pending(e),one=(t,v,S,u,x={})=>'<div><div class="between"><small>'+t+'</small><span class="now">'+v+'</span></div>'+(w||U.chart('ov-'+t,h,S,{unit:u,small:true,ticks:2,label:t,...x}))+'</div>',b=v=>'<b>'+(v==null?'—':Math.round(v)+'%')+'</b>',P={lo:0,hi:100},sp=v=>v==null?'—':U.val(v,'');
  return U.pane('Mother server'+(d.host&&d.host!=='Mother server'?': '+esc(d.host):''),'<div class="quad">'+one('CPU',b(d.cpu),[{n:'CPU',v:h?.cpu,max:h?.cpu_max}],'%',P)+one('Memory',b(d.ram),[{n:'Memory',v:h?.mem}],'%',P)+one('Disk space',b(d.disk),[{n:'Disk space',v:h?.disk}],'%',P)+one('Network','<b>↓ '+sp(d.rx)+' ↑ '+sp(d.tx)+'</b> Mbps',[{n:'Received',v:h?.rx},{n:'Sent',v:h?.tx}],'Mbps')+'</div>','<a class="mini" href="#server">'+(d.server_status==='ok'?'Details':'Needs attention')+'</a>','id="ovRes"')}

const SURE={high:'Very likely cause',medium:'Probable cause',low:'Possible cause'};
function problems(){
  const top=d.incidents.slice(0,3),inc=top.map(x=>{const i=x.incident,w=SURE[String(i.explanation?.confidence||'').toLowerCase()]||'Possible cause';return '<a class="row inc" href="#alerts/'+i.id+'"><i class="point '+(i.severity==='critical'?'bad':'warn')+'"></i><span class="grow"><b class="clip">'+esc(x.title)+'</b><small class="clip">'+'For '+U.span(Date.now()-i.opened_ms)+' · '+esc(U.where(i))+'</small>'+(x.cause?'<small class="cause">'+w+': '+esc(x.cause)+'</small>':'')+(x.action?'<small class="do">What to do: '+esc(x.action)+'</small>':'')+'</span></a>'}).join('');
  // An open problem is already in the list above it.
  const shown=new Set(top.map(x=>x.incident.id)),ev=d.events.filter(e=>e.kind==='recovered'||!shown.has(e.id)).slice(0,Math.max(0,3-top.length)).map(e=>'<a class="row ev" href="#alerts/'+e.id+'"><i class="point '+(e.kind==='recovered'?'mint':'warn')+'"></i><span class="grow"><b class="clip">'+esc(e.title)+(e.kind==='recovered'?' · recovered':'')+'</b><small class="clip">'+esc(U.where(e))+(e.lasted_ms!=null?' · lasted '+U.span(e.lasted_ms):'')+'</small></span><small>'+U.ago(e.at)+'</small></a>').join('');
  return U.pane(inc?'Active problems':'Recent events',inc||ev?'<div class="rows">'+inc+ev+'</div>':'<p class="small">No problem in the last three days.</p>','<a class="mini" href="#alerts">'+(d.alerts>top.length?'All '+d.alerts:'Alerts')+'</a>','id="ovInc"')}

function html(_,st){
  if(!d)return !st.loaded?'':failed?A.lost('The overview'):U.box(U.empty('clock','Waiting for the first measurement','IVM has just started. This takes a few seconds.'));
  const [c,ic,t,sub]=verdict(d),none=!(d.nodes.total+d.panels.total+d.configs.total+d.monitors.total),e=U.stored(ask());
  const up=d.server_status==='ok',srv={total:d.nodes.total+1,ok:d.nodes.ok+1,bad:d.nodes.bad};
  return '<div class="lead"><div class="'+c+'" id="verdict" data-state="'+c.split(' ')[0]+'">'+U.ic(ic)+'<div><b>'+t+'</b><small>'+sub+'</small></div></div>'+U.ranges()+'</div>'+U.older(e)
    +(none?U.box('<h2>Get started</h2><p class="small">One of these is enough. This server itself is already being watched.</p><div class="rows" id="start">'+START.map(([h,i,t,x])=>U.row(h,i,t,x)).join('')+'</div>')+resources(e)
      :'<div class="kpis" id="avail">'+kpi(d.nodes.total?'agents':'server','Servers',srv,'online',!up&&!d.nodes.bad?'This server needs attention':'',true)+kpi('panels','VPN panels',d.panels,'connected',d.panels.bad||!d.vpn_nodes.total?'':n(d.vpn_nodes.ok)+' of '+s(d.vpn_nodes.total,'VPN node')+' online',d.vpn_nodes.ok<d.vpn_nodes.total)+kpi('subs','VPN configurations',d.configs,'working')+kpi('network','Monitors',d.monitors,'healthy')+'</div>'
      +'<div class="duo">'+network(e)+health(e)+'</div><div class="duo">'+vpn(e)+problems()+'</div>'+resources(e));
}
let failed=false;
A.page('home',{every:10000,ready:()=>!!d,async load(_,first){
  failed=false;try{d=await A.snapshot()||d}catch(e){failed=true;throw e}
  if(!d)return;
  const pick=async()=>{mons=(await U.get('api/v1/targets?range=1d').catch(()=>null))?.targets?.filter(x=>x.target.enabled)||mons};
  if(!d.monitors.total)mons=null;else if(first||mons?.length!==d.monitors.total)await pick();
  const e=await U.history(ask());
  // A panel or monitor chosen earlier may be gone.
  if(e.gone){pan=mon='';if(d.monitors.total)await pick();await U.history(ask())}
},html});

// ---- server ------------------------------------------------------------------------------
let v=null;
const of=(k,sub)=>(v?.latest||[]).find(x=>x.kind===k&&(!sub||x.subject===sub))?.value,HOST={parts:'host,io'};
A.page('server',{every:10000,ready:()=>!!v,async load(){[v]=await Promise.all([U.get('api/v1/server'),A.snapshot().then(x=>{d=x||d}).catch(()=>{}),U.history(HOST)])},html(_,s){
  if(!v)return s.failed?A.lost('The server'):'';
  const mt=of('host.mem.total'),ma=of('host.mem.available'),fu=of('host.fs.used','/'),ff=of('host.fs.free','/'),cores=of('host.cpu.count'),cpu=of('host.cpu.util','cpu'),load=of('host.load.1m'),st=of('host.swap.total'),su=of('host.swap.used'),p=v.process||{};
  const warn=(v.capacity||[]).filter(c=>c.severity==='warning'),old=v.sampled_at_ms&&Date.now()-v.sampled_at_ms>Math.max(60000,v.interval_seconds*4000),e=U.stored(HOST);
  const own=U.pane('IVM itself','<small>What this program uses, already part of the values of the server</small>'+U.stats([['Memory',p.memory!=null?U.bytes(p.memory):'—'],['CPU, average since start',p.cpu_pct!=null?U.pct(p.cpu_pct):'—'],['Running for',U.uptime(p.uptime)]]),'','id="own"');
  return '<div class="lead"><div id="srvState"><div class="flex"><h2>'+esc(v.observer?.label||'Mother server')+'</h2>'+U.chip(old?'Stale':warn.length||d?.server_status==='warning'?'Needs attention':'Healthy',old||warn.length||d?.server_status==='warning'?'warn':'mint')+'</div><small>'+(old?'The last measurement is from '+U.ago(v.sampled_at_ms)+'. The values below may be out of date.':warn.length?'Something here needs your attention. What to do is explained below.':d?.server_status==='warning'?'There is an open problem with this server. See <a href="#alerts">Alerts</a>.':cpu==null&&mt==null?'Waiting for the first measurement.':'Up '+U.uptime(d?.uptime)+' · measured '+U.ago(v.sampled_at_ms))+'</small></div>'+U.ranges()+'</div>'
    +(warn.length?U.box('<h2>Needs attention</h2><div class="rows">'+warn.map(c=>'<div class="row"><i class="point warn"></i><span class="grow"><b>'+esc(c.subject)+' '+esc(c.finding)+'</b><small>'+esc(c.next_check)+'</small></span></div>').join('')+'</div>'):'')
    +U.resources(e,'host',{extra:own})
    +'<div class="cols">'+U.box('<h2>Services</h2><div class="rows">'+services(old).map(([h,t,sub,c,x])=>U.row(h,'',t,sub,U.chip(x,c))).join('')+'</div>')
    +U.box('<h2>Exact values</h2>'+U.stats([['Processor cores',cores??'—'],['Load'+U.hint('load'),load!=null?load.toFixed(2):'—'],['Memory in use',mt?U.bytes(mt-ma)+' of '+U.bytes(mt):'—'],['Swap in use'+U.hint('swap'),st?U.bytes(su)+' of '+U.bytes(st):'None'],['Disk in use',fu!=null?U.bytes(fu)+' of '+U.bytes(fu+ff):'—'],['Disk space left',ff!=null?U.bytes(ff):'—'],['Measured every',v.interval_seconds+' s']]))+'</div>'}});
function services(old){
  const c=v.services||{},days=c.certificate_days;
  const T={ok:['Connected','mint'],error:['Not delivering','bad'],conflict:['Bot used elsewhere','bad'],off:['Not set up','muted'],waiting:['Not checked yet','muted']}[c.telegram]||['Unknown','muted'];
  return [['server','Monitoring','Measures this server every '+v.interval_seconds+' s',old?'warn':'mint',old?'Delayed':'Running'],
    ...(days!=null?[['settings','Web certificate',days<0?'Expired':'Expires in '+days+' days',days<0?'bad':days<14?'warn':'mint',days<0?'Expired':days<14?'Renew soon':'Valid']]:[]),
    ['subs','VPN test engine','Checks your configurations with a real connection',c.engine?'mint':'muted',c.engine?'Ready':'Not installed'],
    ['bot','Telegram alerts','Sends alerts to your chat',T[1],T[0]]]}
const redraw=()=>{U.cancel();A.paint(true);A.run()};
document.addEventListener('change',e=>{
  if(e.target.id==='ovMon'){mon=e.target.value;U.setPref('ov-mon',mon);redraw()}
  if(e.target.id==='ovPan'){pan=e.target.value;U.setPref('ov-panel',pan);redraw()}});
document.addEventListener('click',e=>{const b=e.target.closest('[data-ovm]');if(b){metric=b.dataset.ovm;U.setPref('ov-metric',metric);A.paint(true)}});
window.IVMOverview={verdict,monitor:drawMonitor,METRIC,donut,trend,traffic,panelPick,SURE};
})();
