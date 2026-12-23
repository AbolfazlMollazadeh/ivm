"use strict";
// Overview: is everything all right, and if not, what is wrong. Counts come
// from one snapshot of the server; a stale or missing result is "not
// confirmed" there and never counts as working.
(()=>{
const U=window.UI,A=window.IVMApp,esc=U.esc,n=U.count;
let d=null;
const s=(k,one)=>n(k)+' '+one+(k===1?'':'s');
const START=[['subs','subs','Test your VPN','Add a subscription link. IVM checks that every configuration really connects.'],['panels','panels','Connect a VPN panel','See its nodes and users, and hear about it when a node goes down.'],['network','network','Watch a website or server','Get its response time and an alert when it stops answering.'],['agents','agents','Add another server','Check from a second place and watch that server too.'],['bot','bot','Get alerts in Telegram','A message when something breaks and when it works again.']];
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
const chip=c=>!c.total?'<span class="muted">—</span>':U.chip(n(c.ok)+' / '+n(c.total),c.bad?'bad':c.ok<c.total?'muted':'mint');
const line=(h,icon,t,c,sub)=>U.row(h,icon,t,sub??(!c.total?'None added':c.bad?n(c.bad)+' not working':c.ok<c.total?n(c.total-c.ok)+' not confirmed':'All working'),chip(c));
const part=(t,v)=>v==null?'':t+' '+Math.round(v)+'%';
function html(_,st){
  if(!d)return !st.loaded?'':failed?A.lost('The overview'):failed503();
  const [c,ic,t,sub]=verdict(d);
  const top=d.incidents.slice(0,3),inc=top.map(x=>{const i=x.incident;return '<a class="row inc" href="#alerts/'+i.id+'"><i class="point '+(i.severity==='critical'?'bad':'warn')+'"></i><span class="grow"><b class="clip">'+esc(x.title)+'</b><small class="clip">'+esc(U.where(i))+'</small>'+(x.cause?'<small class="cause">'+esc(x.cause)+'</small>':'')+(x.action?'<small class="do">What to do: '+esc(x.action)+'</small>':'')+'</span><small>'+U.span(Date.now()-i.opened_ms)+'</small></a>'}).join('');
  // An open problem is already in the list above it.
  const shown=new Set(top.map(x=>x.incident.id)),ev=d.events.filter(e=>e.kind==='recovered'||!shown.has(e.id)).map(e=>'<a class="row ev" href="#alerts/'+e.id+'"><i class="point '+(e.kind==='recovered'?'mint':'warn')+'"></i><span class="grow"><b class="clip">'+esc(e.title)+(e.kind==='recovered'?' · recovered':'')+'</b><small class="clip">'+esc(U.where(e))+(e.lasted_ms!=null?' · lasted '+U.span(e.lasted_ms):'')+'</small></span><small>'+U.ago(e.at)+'</small></a>').join('');
  const none=!(d.nodes.total+d.panels.total+d.configs.total+d.monitors.total);
  return '<section class="notice '+c+'" id="verdict" data-state="'+c.split(' ')[0]+'"><span class="mark">'+U.ic(ic)+'</span><div class="grow"><b>'+t+'</b><small>'+sub+'</small></div></section>'
    +(none?U.box('<h2>Get started</h2><p class="small">One of these is enough. This server itself is already being watched.</p><div class="rows" id="start">'+START.map(([h,i,t,x])=>U.row(h,i,t,x)).join('')+'</div>'):'')
    +'<div class="cols">'+U.box('<h2>What IVM watches</h2><div class="rows" id="avail">'
      +U.row('server','server',esc(d.host||'Mother server'),[part('CPU',d.cpu),part('memory',d.ram),part('disk',d.disk)].filter(Boolean).join(' · ')||'No measurement yet',U.chip(d.server_status==='ok'?'Healthy':'Needs attention',d.server_status==='ok'?'mint':'warn'))
      +line('agents','agents','Nodes',d.nodes)+line('panels','panels','VPN panels',d.panels)
      +(d.vpn_nodes.total?line('panels','network','VPN nodes',d.vpn_nodes):'')
      +line('subs','subs','VPN configurations',d.configs)+line('network','trend','Monitors',d.monitors)+'</div>')
    +'<div class="stack">'+(inc?U.box('<div class="between"><h2>Active problems</h2>'+(d.alerts>top.length?'<a class="mini" href="#alerts">All '+d.alerts+'</a>':'')+'</div><div class="rows">'+inc+'</div>'):'')
    +U.box('<h2>Recent events</h2>'+(ev?'<div class="rows">'+ev+'</div>':'<p class="small">Nothing else happened in the last three days.</p>'))+'</div></div>';
}
let failed=false;
const failed503=()=>U.box(U.empty('clock','Waiting for the first measurement','IVM has just started. This takes a few seconds.'));
A.page('home',{every:10000,ready:()=>!!d,async load(){failed=false;try{d=await A.snapshot()||d}catch(e){failed=true;throw e}},html});

// ---- server ------------------------------------------------------------------------------
const RES=[['cpu','CPU'],['memory','Memory'],['disk','Disk'],['net','Network']];
let v=null,h=null,res='',range='24H';
const of=(k,sub)=>(v?.latest||[]).find(x=>x.kind===k&&(!sub||x.subject===sub))?.value;
async function loadServer(){
  const r=range.toLowerCase(),hist=res==='net'?'api/v1/traffic?range='+r:'api/v1/server/history?res='+res+'&range='+r,key=res+r;
  [v]=await Promise.all([U.get('api/v1/server'),A.snapshot().then(x=>{d=x||d}).catch(()=>{}),res&&U.get(hist).then(x=>{h={key,x}}).catch(()=>{if(h?.key!==key)h={key,x:null}})]);
}
function chart(){
  const x=h?.key===res+range.toLowerCase()?h.x:undefined;if(x===undefined)return '<div class="skel plotskel"></div>';
  if(!x)return '<p class="mnone">History could not be loaded.</p>';
  const D=U.dense(x,res==='net'?['rx','tx']:['v']);
  if(!D.sets.some(a=>a.some(Number.isFinite)))return '<p class="mnone">No samples in this range yet.</p>';
  return res==='net'?'<div class="legend small"><span class="accent">↓ Download</span><span class="tblue">↑ Upload</span></div>'+U.plot('res',D.sets,D.times,'Mbps',{draw:false,label:'Network traffic'}):U.plot('res',D.sets,D.times,'%',{draw:false,hi:100,lo:0,label:RES.find(r=>r[0]===res)[1]+' usage'})}
A.page('server',{every:10000,ready:()=>!!v,enter(){h=null},load:loadServer,html(_,s){
  if(!v)return s.failed?A.lost('The server'):'';
  const mt=of('host.mem.total'),ma=of('host.mem.available'),fu=of('host.fs.used','/'),ff=of('host.fs.free','/'),cores=of('host.cpu.count'),cpu=of('host.cpu.util','cpu'),load=of('host.load.1m'),st=of('host.swap.total'),su=of('host.swap.used');
  const num=x=>x==null?'—':(x<10?x.toFixed(1):Math.round(x))+'%',mem=mt?(mt-ma)/mt*100:null,disk=fu!=null&&ff!=null?fu/(fu+ff)*100:null;
  const say=x=>x==null?'':x>=90?'Very high':x>=75?'High':'Normal';
  const M={cpu:[num(cpu),say(cpu),cpu],memory:[num(mem),say(mem),mem],disk:[num(disk),fu!=null?U.bytes(ff)+' free':'',disk],net:[d?.rx!=null?'↓ '+(+d.rx.toFixed(d.rx<10?1:0))+' Mbps':'—',d?.tx!=null?'↑ '+(+d.tx.toFixed(d.tx<10?1:0))+' Mbps':'']};
  const warn=(v.capacity||[]).filter(c=>c.severity==='warning'),old=v.sampled_at_ms&&Date.now()-v.sampled_at_ms>Math.max(60000,v.interval_seconds*4000);
  return U.box('<div class="between wrap"><div><h2>'+esc(v.observer?.label||'Mother server')+'</h2><small>Up '+U.uptime(d?.uptime)+'</small></div>'+U.chip(old?'Stale':warn.length||d?.server_status==='warning'?'Needs attention':'Healthy',old||warn.length||d?.server_status==='warning'?'warn':'mint')+'</div>'
    +'<p>'+(old?'The last measurement is from '+U.ago(v.sampled_at_ms)+'. The values below may be out of date.':warn.length?'Something here needs your attention. What to do is explained below.':d?.server_status==='warning'?'There is an open problem with this server. See <a href="#alerts">Alerts</a>.':cpu==null&&mem==null?'Waiting for the first measurement.':'This server has enough free capacity.')+'</p><div class="metrics pick4" role="group" aria-label="Resource">'+RES.map(([k,t])=>'<button type="button" data-res="'+k+'" aria-pressed="'+(k===res)+'"><small>'+t+'</small><b class="'+(M[k][2]>=90?'bad':'')+'">'+M[k][0]+'</b><small>'+esc(M[k][1])+'</small></button>').join('')+'</div>'
    +(res?'<div class="between wrap charthead"><h3>'+RES.find(r=>r[0]===res)[1]+'</h3>'+U.tabs(U.RANGES,range,x=>'data-srange="'+x+'"')+'</div><div class="histplot">'+chart()+'</div>':'<p class="small">Select a value to see its history.</p>'))
    +(warn.length?U.box('<h2>Needs attention</h2><div class="rows">'+warn.map(c=>'<div class="row"><i class="point warn"></i><span class="grow"><b>'+esc(c.subject)+' '+esc(c.finding)+'</b><small>'+esc(c.next_check)+'</small></span></div>').join('')+'</div>'):'')
    +U.box('<h2>Services</h2><div class="rows">'+services(old).map(([h,t,sub,c,x])=>U.row(h,'',t,sub,U.chip(x,c))).join('')+'</div>')
    +'<details class="card pad more" data-k="host"><summary>Detailed system values</summary>'+U.stats([['Processor cores',cores??'—'],['Load'+U.hint('load'),load!=null?load.toFixed(2):'—'],['Memory in use',mt?U.bytes(mt-ma)+' of '+U.bytes(mt):'—'],['Swap in use'+U.hint('swap'),st?U.bytes(su)+' of '+U.bytes(st):'None'],['Disk in use',fu!=null?U.bytes(fu)+' of '+U.bytes(fu+ff):'—'],['Running since',U.uptime(d?.uptime)],['Measured every',v.interval_seconds+' s']])+'</details>'}});
function services(old){
  const c=v.services||{},days=c.certificate_days;
  const T={ok:['Connected','mint'],error:['Not delivering','bad'],conflict:['Bot used elsewhere','bad'],off:['Not set up','muted'],waiting:['Not checked yet','muted']}[c.telegram]||['Unknown','muted'];
  return [['server','Monitoring','Measures this server every '+v.interval_seconds+' s',old?'warn':'mint',old?'Delayed':'Running'],
    ...(days!=null?[['settings','Web certificate',days<0?'Expired':'Expires in '+days+' days',days<0?'bad':days<14?'warn':'mint',days<0?'Expired':days<14?'Renew soon':'Valid']]:[]),
    ['subs','VPN test engine','Checks your configurations with a real connection',c.engine?'mint':'muted',c.engine?'Ready':'Not installed'],
    ['bot','Telegram alerts','Sends alerts to your chat',T[1],T[0]]]}
document.addEventListener('click',e=>{let b;
  if((b=e.target.closest('[data-res]'))){res=res===b.dataset.res?'':b.dataset.res;h=null;A.paint(true);A.run(true)}
  if((b=e.target.closest('[data-srange]'))){range=b.dataset.srange;h=null;A.paint(true);A.run(true)}});
window.IVMOverview={verdict};
})();
