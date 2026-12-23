"use strict";
// Diagnostics. Diagnose is one action for a monitor, a configuration or a node. The server
// runs the checks that fit and answers with one report: what is wrong, the
// most likely cause, how certain that is, the evidence and what to do. The
// single tools below it measure one thing each; the history lists both.
(()=>{
const U=window.UI,A=window.IVMApp,by=id=>document.getElementById(id),esc=U.esc,ic=U.ic;
// Never worded as a fact: even strong evidence only makes a cause very likely.
const CONF={high:['Very likely: the measurements point to it','mint'],medium:['Probable, not proven','warn'],low:['Only a possibility','muted']};
// Why a problem matters, by alert rule. Possible effects, not claims.
const IMPACT={check_failure:'Everything that depends on this destination probably does not work right now.',check_unstable:'It works only some of the time, so people may notice interruptions.',packet_loss:'Lost data has to be sent again. Pages load slowly; calls and games may stutter.',latency:'Everything that uses this connection may feel slower.',jitter:'Calls, games and video may stutter.',
  agent_offline:'IVM cannot check anything from this server, and other services on it may be down too.',agent_restart:'Checks from this node paused for a moment. Repeated restarts point to a fault.',agent_clock:'With a wrong clock, times in reports are wrong and secure connections can fail.',source_network:'The destinations may be fine: the server that checks them has a problem with its own connection.',
  host_cpu:'Everything on this server may respond slowly, including VPN connections.',host_memory:'If memory runs out, the system stops programs, possibly the VPN.',host_disk:'When the disk is full, services can stop and IVM can no longer store results.',host_inodes:'When this limit is reached, no new file can be created, even with free space left.',host_io:'Programs wait for the disk, so the server may respond slowly.',
  node_down:'Users of this VPN node probably cannot connect through it.',nodes_multi:'Users of these VPN nodes probably cannot connect through them.',node_traffic:'Fewer users may be reaching this node. Low traffic alone does not prove a fault.',panel_read:'IVM cannot see the users and nodes of this panel. The VPN itself may still work.',subscription_refresh:'New or changed configurations are not picked up. The last list is still tested.',
  config_failure:'People who use this configuration probably cannot connect.',config_server:'People whose configurations use this server probably cannot connect.',config_degraded:'People who use this configuration may have a slow or unstable connection.',certificate:'After the end date, browsers warn about this dashboard or refuse to open it.',target_certificate:'After the end date, browsers and apps refuse to connect to this destination.',notification_queue:'You may not be getting alerts in Telegram.'};
const LAYER={ok:['check','mint','Works'],failed:['warn','bad','Fails here'],not_reached:['clock','muted','Not reached'],not_measured:['info','muted','Not measured']};
const list=(t,a,tag='ul')=>a?.length?'<h3>'+t+'</h3><'+tag+' class="plain">'+a.map(x=>'<li>'+esc(x)+'</li>').join('')+'</'+tag+'>':'';
const cmd=c=>'<div class="cmd"><code>'+esc(c)+'</code>'+U.sq('data-copy="'+esc(c)+'"','copy','Copy command')+'</div>';
const layers=l=>l?.length?'<ol class="layers" aria-label="Steps on the way">'+l.map(x=>{const s=LAYER[x.state]||LAYER.not_measured;return '<li class="'+s[1]+'"><i>'+ic(s[0])+'</i><b>'+esc(x.name)+'</b><small>'+s[2]+'</small></li>'}).join('')+'</ol>':'';
const conf=e=>CONF[String(e?.confidence||'').toLowerCase()]||['Not known','muted'];
// The short part everyone needs. `problem` is optional (an alert has a title).
function brief(e,{what='',impact=''}={}){
  e=e||{};const c=conf(e),cause=e.likely_cause||'',steps=e.steps||[];
  return '<dl class="report">'+(what?'<dt>What happened</dt><dd>'+esc(what)+'</dd>':'')+(impact?'<dt>Why it matters</dt><dd>'+esc(impact)+'</dd>':'')
    +'<dt>Most likely cause</dt><dd>'+(cause?esc(cause):'Not known from the measurements so far.')+'</dd>'
    +'<dt>How sure IVM is</dt><dd>'+U.chip(cause?c[0]:'Unknown',cause?c[1]:'muted')+'</dd>'
    +(steps.length?'<dt>What to do</dt><dd>'+(steps.length>1?'<ol class="plain">'+steps.slice(0,3).map(x=>'<li>'+esc(x)+'</li>').join('')+'</ol>':esc(steps[0]))+'</dd>':'')+'</dl>'}
// Everything else, closed by default.
function more(e,{steps=[],key='more',from=''}={}){
  e=e||{};const pair=a=>(a||[]).map(([k,v])=>'<div class="between"><small>'+esc(k)+'</small><b>'+esc(v)+'</b></div>').join('');
  const s=steps.map(x=>'<li class="'+({good:'mint',warning:'warn',bad:'bad'}[x.verdict]||'muted')+'"><i class="point"></i><div class="grow"><b>'+esc(x.title)+'</b><small>'+esc(x.summary||'')+'</small>'+(x.measured?.length||x.rows?.length||x.estimated?.length?'<div class="facts">'+pair(x.measured)+pair((x.estimated||[]).map(([k,v])=>[k+' (estimate)',v]))+'</div>':'')
      +(x.rows?.length?'<div class="scroll"><table><tr>'+(x.head||[]).map(t=>'<th>'+esc(t)+'</th>').join('')+'</tr>'+x.rows.map(r=>'<tr>'+r.map(c=>'<td>'+esc(c)+'</td>').join('')+'</tr>').join('')+'</table></div>':'')+(x.notes||[]).map(t=>'<small>'+esc(t)+'</small>').join('')+'</div></li>').join('');
  const facts=list('Evidence',e.evidence),plain=facts+list('Could also be',e.alternatives)+list('Not measured',[...(e.missing||[]),...steps.flatMap(x=>x.missing||[])]);
  const body=layers(e.layers)+(s?'<h3>What was checked</h3><ol class="checked">'+s+'</ol>':'')+plain+list('Further steps',(e.steps||[]).slice(3))
    +(e.commands?.length?'<h3>Check by hand'+(from?' on '+esc(from):'')+'</h3><p class="small">These commands only read or measure. They change nothing.</p>'+e.commands.map(cmd).join(''):'');
  const said=[plain,e.likely_cause,...(e.steps||[]),...steps.map(x=>x.title+' '+(x.summary||''))].join(' ');
  return body?'<details class="more" data-k="'+esc(key)+'"><summary>Evidence and technical details</summary>'+body+U.words(said)+'</details>':''}

let run=0;
const HEAD={good:['nok','No problem found'],warning:['nwarn',''],bad:['nwarn crit',''],unknown:['nunk','']};
function report(v,o){
  const r=v.report,e=r.explanation||{},good=r.verdict==='good',h=HEAD[r.verdict]||HEAD.unknown,p=good?h[1]:r.problem||'The cause could not be determined';
  const s=r.steps||[],sum=s.find(x=>x.verdict===r.verdict)?.summary||'';
  return U.note('<b>'+esc(p)+'</b><small>'+esc(o.name)+' · '+U.time(v.finished_ms||Date.now(),false,true)+'</small>',h[0])
    +(good?'<p>'+esc([r.problem,sum||'Every check that fits this item succeeded.'].filter(Boolean).join(' '))+'</p>':brief(e,{impact:r.verdict==='bad'?IMPACT[{monitor:'check_failure',config:'config_failure'}[o.kind]]||'':''}))+more(e,{steps:s,key:'diag',from:o.from})
    +'<div class="flex actions">'+U.btn('data-act="close"','Close')+U.btn('data-diag-again','Diagnose again','refresh','primary')+'</div>'}
async function open(o){
  const my=++run,mine=()=>my===run&&by('diag');
  A.show('Diagnose',`<div id="diag"><p class="small">${esc(o.name)}</p><div class="working" role="status"><i></i><b id="diagT">Starting…</b><small id="diagS">This takes up to a minute and changes nothing.</small><div id="diagX"></div></div></div>`,()=>{run++});
  const again=()=>{const b=document.querySelector('[data-diag-again]');if(b)b.onclick=()=>open(o)};
  const fail=(t,s)=>{if(mine()){by('diag').innerHTML=U.note('<b>'+t+'</b><small>'+s+'</small>')+'<div class="flex actions">'+U.btn('data-act="close"','Close')+U.btn('data-diag-again','Try again','refresh','primary')+'</div>';again()}};
  try{
    const r=await U.api('POST','api/v1/diagnose',{kind:o.kind,subject:String(o.subject),...(o.family?{family:o.family}:{})});if(!mine())return;
    if(r.status===409||r.status===429)return fail('Another diagnosis is running','Wait until it has finished, then try again.');
    if(!r.ok)return fail('The diagnosis could not start',esc(r.body.message||'IVM did not accept the request.'));
    const t0=Date.now(),x=by('diagX');x.innerHTML=U.btn('','Stop','close');x.firstChild.onclick=e=>{e.target.disabled=true;U.api('POST','api/v1/diagnose/'+r.body.id+'/cancel').catch(()=>{})};
    for(;;){
      await new Promise(f=>setTimeout(f,1200));if(!mine())return;
      let v;try{v=await U.get('api/v1/diagnose/'+r.body.id)}catch{if(Date.now()-t0>120000)return fail('IVM could not be reached','The result appears here again when you open it later.');continue}
      if(!mine())return;
      if(v.state==='done'&&v.report){by('diag').innerHTML=report(v,o);again();A.run();return}
      if(v.state==='failed'||v.state==='done')return fail(/stopped/.test(v.error||'')?'Stopped':'No result',esc(v.error||'The diagnosis ended without a result.'));
      by('diagT').textContent=v.state==='queued'?(o.from?'Waiting for '+o.from:'Waiting to start'):'Checking each step…';
      by('diagS').textContent=Math.round((Date.now()-t0)/1000)+' s · at most 90 s, nothing is changed';
      if(Date.now()-t0>150000)return fail('No result','The server that runs the checks did not answer in time.');
    }}catch{fail('IVM could not be reached','Nothing was checked.')}
}
document.addEventListener('click',e=>{const b=e.target.closest('[data-diag]');if(b)open({kind:b.dataset.diag,subject:b.dataset.sub,name:b.dataset.name,from:b.dataset.from||''})});
const button=(kind,sub,name,from='',cl='primary')=>U.btn('data-diag="'+kind+'" data-sub="'+esc(sub)+'" data-name="'+esc(name)+'" data-from="'+esc(from)+'"','Diagnose','search',cl);

// ---- single tools ---------------------------------------------------------------
// Each one measures exactly what its name says, once, when Run is pressed.
const TOOL={ping:['Ping & loss','Does it answer, how fast, and does data get lost?'],mtu:['MTU','The largest packet that gets through'],dns:['DNS','Which address does a name lead to?'],route:['Route','The stops on the way, with their loss'],
  tcp:['TCP port','Does a service accept connections?'],tls:['TLS & certificate','Encryption, server name and certificate'],quic:['QUIC','Does the faster kind of web connection work?'],compare:['IPv4 / IPv6','Does it work over both?']};
const ABOUT={ping:'Sends a few small packets and waits for the answers. If this source may not send ping, the time to open a TCP connection is measured instead, and the result says so.',mtu:'Sends packets of different sizes that must not be split, and finds the largest one that is answered. It only measures: no setting is changed.',dns:'Asks one DNS server for one kind of entry.',route:'Finds the routers between the source and the destination. A stop that does not answer is normal; only loss that continues to the last stop matters.',
  tcp:'Opens a connection and closes it again. Nothing is sent.',tls:'Agrees on encryption like a browser does, and checks the certificate. The check is never switched off.',quic:'Makes a real QUIC connection. No answer can also mean that UDP is blocked on the way.',compare:'Looks up both kinds of address and tries to connect over each one.'};
const PORTS=['tcp','tls','quic','compare'];
let src=null,mons=[],vals={},ser=0,job=null,auto='',polling=0;
const fl=(l,i)=>'<label class="fl"><span class="lab">'+l+'</span>'+i+'</label>';
const inp=(k,ph,v,m='')=>'<input name="'+k+'" autocomplete="off" spellcheck="false" autocapitalize="off" placeholder="'+ph+'" value="'+esc(v??'')+'"'+m+'>';
const sel=(k,l,v)=>'<select name="'+k+'">'+l.map(([a,t,off])=>'<option value="'+esc(a)+'"'+(String(a)===String(v??'')?' selected':'')+(off?' disabled':'')+'>'+esc(t)+'</option>').join('')+'</select>';
const cur=t=>TOOL[t]?t:U.pref('tool','ping');
function form(t){
  const v=vals,S=src.sources.map(x=>[x.id??'',x.name+(x.ok?'':' ('+x.why+')'),!x.ok]),dns=t==='dns',num=' inputmode="numeric"';
  const list=[...new Map(mons.map(m=>[String(m.target.host).split('@')[0],m.target.name])).entries()].slice(0,60);
  const more=[dns?'':fl('IP version',sel('family',[['','Automatic'],['v4','IPv4'],['v6','IPv6']],'')),t==='tls'||t==='quic'?fl('Server name (SNI) <em>if different</em>',inp('sni','example.com',v.sni))+fl('Protocol inside (ALPN) <em>optional</em>',inp('alpn',t==='quic'?'h3':'h2','')):'',
    t==='mtu'?fl('Smallest packet, bytes',inp('min','1200','',num))+fl('Largest packet, bytes',inp('max','1500','',num)):t==='ping'?fl('Packets, 1 to 50',inp('count','10','',num)):['tcp','tls','quic'].includes(t)?fl('Attempts',inp('count','3','',num)):''];
  if(t==='compare')more[0]='';
  return '<form id="tf-'+t+'-'+ser+'" class="tform" data-tool="'+t+'" data-keep novalidate><div class="fgrid">'+fl(dns?'Name to look up':'Destination',inp('target',dns?'example.com':'example.com or 192.0.2.10',v.target,' list="tl" maxlength="253" inputmode="url"'))+fl('Measured from'+U.hint('source'),sel('source',S,v.source))
    +(PORTS.includes(t)?fl('Port',inp('port','443',v.port,num)):'')+(dns?fl('Kind of entry',sel('record',['A','AAAA','CNAME','MX','TXT','NS'].map(x=>[x,x]),'A'))+fl('Ask this DNS server',sel('resolver',[['','The one the source uses'],...src.resolvers.map(x=>[x.ip,x.name+' ('+x.ip+')'])],'')):'')
    +(t==='route'?fl('Method',sel('count',[['1','Once (traceroute)'],['5','5 rounds with loss (like MTR)'],['15','15 rounds with loss (like MTR)']],'5')):'')+'</div><datalist id="tl">'+list.map(([h,n])=>'<option value="'+esc(h)+'">'+esc(n)+'</option>').join('')+'</datalist>'
    +(more.join('')?'<details class="more"><summary>Advanced</summary><div class="fgrid">'+more.join('')+'</div></details>':'')+'<p class="ferr" role="alert"></p><div class="run"><small>Runs once. Test only what you are allowed to test.</small><button class="btn primary" type="submit">'+ic('play')+'Run '+TOOL[t][0].replace('&','&amp;')+'</button></div></form>'}
const LOOK={good:['nok','Works'],warning:['nwarn','Needs a look'],bad:['nwarn crit','Problem'],unknown:['nunk','No clear result']};
const pairs=(a,e)=>(a||[]).map(([k,v])=>[esc(k)+(e?' <em>(estimate)</em>':''),esc(v)]);
// One finished tool run: what was measured, where, and what it means.
function toolReport(v,name){
  const r=v.report,s=r.steps?.[0]||{},l=LOOK[r.verdict]||LOOK.unknown,[k,...to]=v.subject.split(' ');
  const said=[s.title,s.summary,...(s.notes||[]),...(s.measured||[]).map(x=>x[0])].join(' ');
  return '<div class="stack" id="toolOut" data-verdict="'+esc(r.verdict)+'">'+U.note('<b>'+esc(r.problem||s.summary||l[1])+'</b><small>'+l[1]+' · '+esc((TOOL[k]||[k])[0])+' to '+esc(to.join(' '))+' from '+esc(name||'the Mother server')+' · '+U.time(v.created_ms,true,true)+', took '+U.span((v.finished_ms||v.created_ms)-v.created_ms)+'</small>',l[0])
    +(s.summary&&s.summary!==r.problem?'<p>'+esc(s.summary)+'</p>':'')+(s.measured?.length||s.estimated?.length?U.stats([...pairs(s.measured),...pairs(s.estimated,1)]):'')
    +(s.rows?.length?'<div class="scroll"><table><tr>'+(s.head||[]).map(t=>'<th>'+esc(t)+'</th>').join('')+'</tr>'+s.rows.map(r=>'<tr>'+r.map(c=>'<td>'+esc(c)+'</td>').join('')+'</tr>').join('')+'</table></div>':'')
    +list('What this means',s.notes)+list('Not measured',s.missing)+'<details class="more" data-k="tw"><summary>Words used here</summary>'+U.words(said).replace(/^<h3>.*?<\/h3>/,'')+'</details></div>'}
const where=id=>src?.sources.find(x=>String(x.id??'')===String(id??''))?.name||'a node';
function output(t){
  if(!job||job.tool!==t)return '<p class="small">'+esc(ABOUT[t])+'</p>';
  const at=esc(job.target)+' from '+esc(where(job.source));
  if(job.v?.report)return toolReport(job.v,where(job.source))+'<div class="flex">'+U.btn('data-tool-act="again"','Run again','refresh')+'<a class="mini" href="#network/history/tests">Earlier results</a></div>';
  if(job.err)return '<div id="toolOut" data-verdict="'+(job.stopped?'stopped':'error')+'">'+U.note('<b>'+(job.stopped?'Stopped':'No result')+'</b><small>'+esc(job.err)+'</small>',job.stopped?'nunk':'nwarn')+'</div><div class="flex">'+U.btn('data-tool-act="again"','Try again','refresh')+'</div>';
  const s=Math.round((Date.now()-job.t0)/1000);
  return '<div class="stack" id="toolRun" role="status"><b>'+(job.state==='queued'?'Waiting for '+esc(where(job.source)):'Measuring '+at)+'…</b><progress max="75" value="'+Math.min(74,s)+'"></progress><div class="run"><small>'+s+' s, at most 75 s'+(job.source?' after the node picks it up':'')+'</small>'+U.btn('data-tool-act="stop"',job.stopping?'Stopping…':'Stop','close')+'</div></div>'}
function tools(tool){
  const t=cur(tool);if(!src)return '<div class="card skel"></div>';
  const N=src.sources.filter(x=>x.id!=null),w=mons.filter(m=>m.target.enabled),o=(k,v,t)=>'<option value="'+k+':'+v+'"'+(auto===k+':'+v?' selected':'')+'>'+esc(t)+'</option>';
  return U.box('<div class="between wrap"><div class="grow"><h2>Automatic Diagnose</h2><small>Runs the checks that fit, then names the most likely cause and the next step.</small></div>'+(w.length||N.length?'<div class="flex wrap"><select class="pick" id="autoSub" aria-label="What to diagnose">'+(w.length?'<optgroup label="Monitors">'+w.map(m=>o('monitor',m.target.id,m.target.name+(m.source?.kind==='node'?' · '+m.source.name:''))).join('')+'</optgroup>':'')+(N.length?'<optgroup label="Nodes">'+N.map(x=>o('node',x.id,x.name)).join('')+'</optgroup>':'')+'</select>'+U.btn('data-tool-act="auto"','Diagnose','search','primary')+'</div>':'<a class="btn" href="#network">Add a monitor first</a>')+'</div>','auto')
    +'<div class="toolbox"><nav class="toolset" aria-label="Single tools">'+Object.entries(TOOL).map(([k,[n,d]])=>'<a class="tool'+(k===t?' active':'')+'" href="#network/diagnostics/'+k+'"'+(k===t?' aria-current="page"':'')+'><b>'+n.replace('&','&amp;')+'</b><small>'+d+'</small></a>').join('')+'</nav>'
    +'<section class="card pad" id="toolCard"><h2>'+TOOL[t][0].replace('&','&amp;')+(U.known(t)?U.hint(t):'')+'</h2>'+form(t)+'<div id="toolArea">'+output(t)+'</div></section></div>'}
async function loadTools(monitors){
  mons=monitors||[];if(A.path()[1])U.setPref('tool',cur(A.path()[1]));if(!src||Date.now()-src.at>3e4){src=await U.get('api/v1/tools');src.at=Date.now()}
  if(vals.target==null){const m=mons.find(x=>x.state==='failed')||mons[0];fill(m)}
  if(job&&!job.v&&!job.err)poll()}
function fill(m){const t=m?.target;vals=t?{target:String(t.host).split('@')[0],port:t.port||'',source:t.agent_id??'',sni:t.options?.sni||''}:{target:'',source:''};ser++}
const here=()=>A.route()==='network'&&A.path()[0]==='diagnostics'&&!document.hidden;
async function start(f){
  const E=f.elements,t=f.dataset.tool,g=k=>E[k]?.value.trim()||'',er=f.querySelector('.ferr'),run={tool:t,target:g('target')};er.textContent='';
  const bad=(k,m)=>{er.textContent=m;E[k]?.focus()};if(!run.target)return bad('target','Enter a destination, for example example.com.');
  for(const k of ['port','count','min','max'])if(g(k)){if(!/^\d{1,5}$/.test(g(k)))return bad(k,'Enter a whole number.');run[k]=+g(k)}
  for(const k of ['family','sni','alpn','resolver','record'])if(g(k))run[k]=g(k);if(PORTS.includes(t)&&!run.port)run.port=443;
  const source=g('source')?+g('source'):null;vals={...vals,target:run.target,source:source??'',port:run.port||vals.port||''};
  if(job&&!job.v&&!job.err)return bad('target','Another test is still running. Stop it first or wait.');
  const b=f.querySelector('[type=submit]');b.disabled=true;
  const r=await U.api('POST','api/v1/tools',{source,run}).catch(()=>null);b.disabled=false;
  if(r?.status!==202)return bad('target',r?String(r.body.message||'IVM did not accept these settings.').replace(/^./,c=>c.toUpperCase())+(r.status===429?'':'.').replace('..','.'):'IVM could not be reached. Nothing was started.');
  job={id:r.body.id,tool:t,target:run.target,source,t0:Date.now(),state:'queued'};A.paint(true);poll()}
// Asks for the result while the page is open; the run itself continues on
// the server and appears in the history in any case.
async function poll(){
  const j=job,my=++polling;
  while(job===j&&my===polling&&here()&&!j.v&&!j.err){
    let v=null;try{v=await U.get('api/v1/diagnose/'+j.id)}catch(e){if(e.status===404)j.err='The result is no longer stored.'}
    if(v){j.state=v.state;if(v.state==='done'&&v.report)j.v=v;else if(v.state==='failed'||v.state==='done'){j.stopped=/stopped/.test(v.error||'');j.err=j.stopped?'You stopped this test. Nothing was changed.':String(v.error||'The test ended without a result.').replace(/^./,c=>c.toUpperCase())}}
    if(!j.v&&!j.err&&Date.now()-j.t0>3e5)j.err='The source did not answer in time. Check that it is online, then try again.';
    if(here())A.paint();if(j.v||j.err)return;await new Promise(f=>setTimeout(f,1000))}}

// ---- history ----------------------------------------------------------------------
let hist=null,hkey='',hq='',hsrc='',hst='',hmore=20,ht=0;
const WHAT=[['incidents','Problems'],['availability','Availability'],['tests','Tests and diagnoses']];
const STATUS={incidents:[['','Any status'],['open','Active'],['resolved','Recovered']],availability:[['','All monitors'],['below','Below 99%']],tests:[['','Any result'],['good','Works'],['warning','Needs a look'],['bad','Problem'],['unknown','No clear result'],['failed','Failed or stopped']]};
const hk=w=>[w,U.range(),hq,hsrc,hst].join('|'),since=()=>Date.now()-U.hours()*36e5;
async function loadHistory(w,monitors){
  if(!src)src={...await U.get('api/v1/tools'),at:Date.now()};const k=hk(w);
  if(w==='tests'){const r=await U.get('api/v1/runs?'+new URLSearchParams({since:since(),...(hq&&{q:hq}),...(hsrc&&{source:hsrc}),...(hst&&{status:hst})}));if(k===hk(w)&&!(hkey===k&&hist?.more_loaded)){hist=r;hkey=k}}
  else if(w==='availability'){const r=U.range()==='24H'?{targets:monitors}:await U.get('api/v1/targets?range='+U.range().toLowerCase());if(k===hk(w)){hist=r;hkey=k}}
  else{const r=await U.get('api/v1/incidents');if(k===hk(w)){hist=r;hkey=k}}}
const srcName=()=>hsrc===''?'':hsrc==='mother'?'':where(hsrc);
function history(w){
  const o=(l,v)=>l.map(([a,t])=>'<option value="'+esc(a)+'"'+(String(a)===v?' selected':'')+'>'+esc(t)+'</option>').join('');
  const bar='<div class="between wrap">'+'<nav class="tabs" aria-label="What to show">'+WHAT.map(([k,t])=>'<a href="#network/history/'+k+'" class="'+(k===w?'active':'')+'"'+(k===w?' aria-current="page"':'')+'>'+t+'</a>').join('')+'</nav>'+U.ranges()+'</div>'
    +'<div class="tools"><label class="search" id="hqBox" data-keep><span class="sr">Search</span>'+ic('search')+'<input type="search" id="hq" autocomplete="off" spellcheck="false" placeholder="Search" value="'+esc(hq)+'"></label><select id="hsrc" aria-label="Source">'+o([['','All sources'],...(src?.sources||[]).map(x=>[x.id??'mother',x.name])],hsrc)+'</select><select id="hst" aria-label="Status">'+o(STATUS[w],hst)+'</select></div>';
  return bar+(hkey!==hk(w)?'<div class="card skel"></div>':{incidents,availability,tests}[w]())}
const none=(t,s)=>U.box(U.empty('clock',t,s));
const has=(...a)=>a.join(' ').toLowerCase().includes(hq.trim().toLowerCase());
function incidents(){
  const L=(hist.incidents||[]).filter(x=>{const i=x.incident,s=x.subject?.kind;return (s==='monitor'||s==='node'||i.rule.startsWith('source_'))&&(i.state==='open'||(i.resolved_ms||0)>=since())&&(!hst||(hst==='open')===(i.state==='open'))&&(!hsrc||(i.source||'')===srcName())&&has(x.title,i.resource,i.source||'')}).sort((a,b)=>b.incident.opened_ms-a.incident.opened_ms);
  return L.length?U.box('<div class="rows">'+L.slice(0,hmore).map(x=>{const i=x.incident,on=i.state==='open';return '<a class="row ev" href="#alerts/'+i.id+'"><i class="point '+(on?i.severity==='critical'?'bad':'warn':'mint')+'"></i><span class="grow"><b class="clip">'+esc(x.title)+'</b><small class="clip">'+esc(U.where(i))+(x.cause?' · '+esc(x.cause):'')+'</small></span><small>'+(on?'Active for '+U.span(Date.now()-i.opened_ms):'Recovered after '+U.span(i.resolved_ms-i.opened_ms))+'<br>'+U.time(i.opened_ms,true)+'</small></a>'}).join('')+'</div>'+(L.length>hmore?U.btn('data-tool-act="more"','Show more','','wide'):'')):none('No problem in this range','Problems of monitors and nodes appear here, also after they are over.')}
function availability(){
  const L=(hist.targets||[]).filter(x=>(!hsrc||String(x.target.agent_id??'mother')===hsrc)&&has(x.target.name,x.target.host)).flatMap(x=>x.families.filter(f=>f.latest||x.families.length===1).map(f=>({x,f,v:f.coverage?.availability_pct}))).filter(r=>!hst||r.v<99).sort((a,b)=>(a.v??101)-(b.v??101));
  return L.length?U.table('avail','Availability',[['Monitor','name'],['Availability','bar','availability'],['Share','num'],['Measured'+U.hint('measured'),'gap'],['Last success','seen']],L.slice(0,hmore).map(({x,f,v})=>{const c=f.coverage||{};return {id:x.target.id+f.family,href:'#network/'+x.target.id,name:esc(x.target.name),sub:esc(x.source?.kind==='node'?x.source.name:'Mother server')+(x.families.length>1?' · '+(f.family==='v6'?'IPv6':'IPv4'):''),cells:[v!=null?'<svg class="avail" viewBox="0 0 100 6" preserveAspectRatio="none" aria-hidden="true"><path class="off" d="M0 0H100V6H0z"/><path class="on" d="M0 0H'+v.toFixed(2)+'V6H0z"/></svg>':'—',v!=null?U.pct(v):'—',c.coverage_pct!=null?U.pct(Math.min(100,c.coverage_pct),0)+' of the time':'—',f.last_success_ms?U.ago(f.last_success_ms):'—']}}))+(L.length>hmore?U.btn('data-tool-act="more"','Show more','','wide'):''):none(hst||hq||hsrc?'Nothing matches':'No monitor yet','')}
function tests(){
  const L=hist.runs||[];if(!L.length)return none(hq||hsrc||hst?'Nothing matches':'No test in this range','Tests and diagnoses you start are listed here. They never run by themselves.');
  return U.table('runs','Tests',[['Destination','name'],['Test','kind'],['Result','status'],['When','when']],L.map(r=>{const k=r.subject.split(' ')[0],tool=r.kind==='tool',s=r.state==='done'?LOOK[r.verdict]||LOOK.unknown:r.state==='failed'?['nunk',/stopped/.test(r.text||'')?'Stopped':'Failed']:['nunk','Running'],c={nok:'mint',nwarn:'warn','nwarn crit':'bad'}[s[0]]||'muted';
    return {id:r.id,name:'<button type="button" class="lnk" data-run="'+r.id+'">'+esc(r.name||r.subject)+'</button>',sub:esc('from '+(r.source||'the Mother server')+(r.text&&r.state==='done'?' · '+r.text:'')),cells:[esc(tool?(TOOL[k]||[k])[0]:'Diagnose'),U.chip(s[1],c),U.time(r.created_ms,true)]}}))
    +(hist.more?U.btn('data-tool-act="older"','Show older','','wide'):'')}
async function reopen(id){
  const r=(hist?.runs||[]).find(x=>x.id===id);let v;try{v=await U.get('api/v1/diagnose/'+id)}catch{return A.toast('The result could not be loaded')}
  const t=v.kind==='tool';A.show(t?esc((TOOL[v.subject.split(' ')[0]]||['Test'])[0]):'Diagnose',v.report?(t?toolReport(v,r?.source)+'<div class="flex actions">'+U.btn('data-act="close"','Close')+'</div>':report(v,{kind:v.kind,name:r?.name||'',from:r?.source||''})):U.note('<b>'+(v.state==='failed'?/stopped/.test(v.error||'')?'Stopped':'No result':'Still running')+'</b><small>'+esc(v.error||'Open it again in a moment.')+'</small>','nunk'));
  const b=document.querySelector('#sheet [data-diag-again]');if(b)b.onclick=()=>open({kind:v.kind,subject:v.subject,name:r?.name||'',from:r?.source||''})}
document.addEventListener('submit',e=>{const f=e.target;if(f.classList.contains('tform')){e.preventDefault();start(f)}});
document.addEventListener('change',e=>{const i=e.target.id;if(i==='autoSub')auto=e.target.value;if(i==='hsrc'||i==='hst'){if(i==='hsrc')hsrc=e.target.value;else hst=e.target.value;hmore=20;A.paint(true);A.run()}});
document.addEventListener('input',e=>{if(e.target.id==='hq'){hq=e.target.value;hmore=20;clearTimeout(ht);ht=setTimeout(()=>{A.paint(true);A.run()},300)}});
document.addEventListener('click',async e=>{let b;if((b=e.target.closest('[data-run]')))return reopen(+b.dataset.run);if(!(b=e.target.closest('[data-tool-act]')))return;const a=b.dataset.toolAct;
  if(a==='auto'){const [k,id]=(by('autoSub').value||'').split(':'),o=by('autoSub').selectedOptions[0]?.textContent||'',m=mons.find(x=>String(x.target.id)===id);auto=k+':'+id;return open({kind:k,subject:id,name:k==='monitor'?m?.target.name||o:o,from:k==='node'?o:m?.source?.kind==='node'?m.source.name:''})}
  if(a==='again'){job=null;return document.querySelector('.tform')?.requestSubmit()}
  if(a==='stop'&&job){job.stopping=true;A.paint(true);await U.api('POST','api/v1/diagnose/'+job.id+'/cancel').catch(()=>{});return poll()}
  if(a==='more'){hmore+=20;return A.paint(true)}
  if(a==='older'){const l=hist.runs,k=hkey,r=await U.get('api/v1/runs?'+new URLSearchParams({since:since(),before:l.at(-1).id,...(hq&&{q:hq}),...(hsrc&&{source:hsrc}),...(hst&&{status:hst})})).catch(()=>null);if(r&&k===hkey){hist={runs:[...l,...r.runs],more:r.more,more_loaded:true};A.paint(true)}}});

window.IVMDiag={impact:k=>IMPACT[k]||'',open,button,brief,more,cmd,conf,tools,loadTools,history,loadHistory,WHAT,enter(w){if(!hist||A.path()[1]!==w)hmore=20;if(!STATUS[w]?.some(x=>x[0]===hst))hst='';if(hist?.more_loaded)hist=null,hkey=''},
  // Opens the tools with the destination and source of a monitor.
  use(m,tool='ping'){fill(m);job=null;location.hash='#network/diagnostics/'+tool}};
})();
