"use strict";
// Diagnose: one action for a monitor, a configuration or a node. The server
// runs the checks that fit and answers with one report: what is wrong, the
// most likely cause, how certain that is, the evidence and what to do.
(()=>{
const U=window.UI,A=window.IVMApp,by=id=>document.getElementById(id),esc=U.esc,ic=U.ic;
const CONF={high:['Confirmed by measurements','mint'],medium:['Probable','warn'],low:['Suspected','muted']};
const LAYER={ok:['check','mint','Works'],failed:['warn','bad','Fails here'],not_reached:['clock','muted','Not reached'],not_measured:['info','muted','Not measured']};
const list=(t,a,tag='ul')=>a?.length?'<h3>'+t+'</h3><'+tag+' class="plain">'+a.map(x=>'<li>'+esc(x)+'</li>').join('')+'</'+tag+'>':'';
const cmd=c=>'<div class="cmd"><code>'+esc(c)+'</code>'+U.sq('data-copy="'+esc(c)+'"','copy','Copy command')+'</div>';
const layers=l=>l?.length?'<ol class="layers" aria-label="Steps on the way">'+l.map(x=>{const s=LAYER[x.state]||LAYER.not_measured;return '<li class="'+s[1]+'"><i>'+ic(s[0])+'</i><b>'+esc(x.name)+'</b><small>'+s[2]+'</small></li>'}).join('')+'</ol>':'';
const conf=e=>CONF[String(e?.confidence||'').toLowerCase()]||['Not known','muted'];
// The short part everyone needs. `problem` is optional (an alert has a title).
function brief(e,{problem='',evidence=true}={}){
  e=e||{};const c=conf(e),cause=e.likely_cause||'',steps=e.steps||[];
  return '<dl class="report">'+(problem?'<dt>Problem</dt><dd><b>'+esc(problem)+'</b></dd>':'')
    +'<dt>Most likely cause</dt><dd>'+(cause?esc(cause):'Not known from the measurements so far.')+'</dd>'
    +'<dt>Confidence</dt><dd>'+U.chip(cause?c[0]:'Unknown',cause?c[1]:'muted')+'</dd>'
    +(evidence&&e.evidence?.length?'<dt>Evidence</dt><dd><ul class="plain">'+e.evidence.slice(0,3).map(x=>'<li>'+esc(x)+'</li>').join('')+'</ul></dd>':'')
    +(steps.length?'<dt>Recommended solution</dt><dd>'+(steps.length>1?'<ol class="plain">'+steps.slice(0,3).map(x=>'<li>'+esc(x)+'</li>').join('')+'</ol>':esc(steps[0]))+'</dd>':'')+'</dl>'}
// Everything else, closed by default.
function more(e,{steps=[],key='more',from=''}={}){
  e=e||{};const pair=a=>(a||[]).map(([k,v])=>'<div class="between"><small>'+esc(k)+'</small><b>'+esc(v)+'</b></div>').join('');
  const s=steps.map(x=>'<li class="'+({good:'mint',warning:'warn',bad:'bad'}[x.verdict]||'muted')+'"><i class="point"></i><div class="grow"><b>'+esc(x.title)+'</b><small>'+esc(x.summary||'')+'</small>'+(x.measured?.length||x.rows?.length||x.estimated?.length?'<div class="facts">'+pair(x.measured)+pair((x.estimated||[]).map(([k,v])=>[k+' (estimate)',v]))+'</div>':'')
      +(x.rows?.length?'<div class="scroll"><table><tr>'+(x.head||[]).map(t=>'<th>'+esc(t)+'</th>').join('')+'</tr>'+x.rows.map(r=>'<tr>'+r.map(c=>'<td>'+esc(c)+'</td>').join('')+'</tr>').join('')+'</table></div>':'')+(x.notes||[]).map(t=>'<small>'+esc(t)+'</small>').join('')+'</div></li>').join('');
  const body=layers(e.layers)+(s?'<h3>What was checked</h3><ol class="checked">'+s+'</ol>':'')+list('More evidence',(e.evidence||[]).slice(3))+list('Could also be',e.alternatives)+list('Not measured',[...(e.missing||[]),...steps.flatMap(x=>x.missing||[])])+list('Further steps',(e.steps||[]).slice(3))
    +(e.commands?.length?'<h3>Check by hand'+(from?' on '+esc(from):'')+'</h3><p class="small">These commands only read or measure. They change nothing.</p>'+e.commands.map(cmd).join(''):'');
  return body?'<details class="more" data-k="'+esc(key)+'"><summary>Technical details</summary>'+body+'</details>':''}

let run=0;
const HEAD={good:['nok','No problem found'],warning:['nwarn',''],bad:['nwarn crit',''],unknown:['nunk','']};
function report(v,o){
  const r=v.report,e=r.explanation||{},good=r.verdict==='good',h=HEAD[r.verdict]||HEAD.unknown,p=good?h[1]:r.problem||'The cause could not be determined';
  const s=r.steps||[],sum=s.find(x=>x.verdict===r.verdict)?.summary||'';
  return U.note('<b>'+esc(p)+'</b><small>'+esc(o.name)+' · '+U.time(v.finished_ms||Date.now(),false,true)+'</small>',h[0])
    +(good?'<p>'+esc([r.problem,sum||'Every check that fits this item succeeded.'].filter(Boolean).join(' '))+'</p>':brief(e))+more(e,{steps:s,key:'diag',from:o.from})
    +'<div class="flex actions">'+U.btn('data-act="close"','Close')+U.btn('data-diag-again','Diagnose again','refresh','primary')+'</div>'}
async function open(o){
  const my=++run,mine=()=>my===run&&by('diag');
  A.show('Diagnose',`<div id="diag"><p class="small">${esc(o.name)}</p><div class="working" role="status"><i></i><b id="diagT">Starting…</b><small id="diagS">This takes up to a minute and changes nothing.</small></div></div>`,()=>{run++});
  const again=()=>{const b=document.querySelector('[data-diag-again]');if(b)b.onclick=()=>open(o)};
  const fail=(t,s)=>{if(mine()){by('diag').innerHTML=U.note('<b>'+t+'</b><small>'+s+'</small>')+'<div class="flex actions">'+U.btn('data-act="close"','Close')+U.btn('data-diag-again','Try again','refresh','primary')+'</div>';again()}};
  try{
    const r=await U.api('POST','api/v1/diagnose',{kind:o.kind,subject:String(o.subject),...(o.family?{family:o.family}:{})});if(!mine())return;
    if(r.status===409||r.status===429)return fail('Another diagnosis is running','Wait until it has finished, then try again.');
    if(!r.ok)return fail('The diagnosis could not start',esc(r.body.message||'IVM did not accept the request.'));
    const t0=Date.now();
    for(;;){
      await new Promise(f=>setTimeout(f,1200));if(!mine())return;
      let v;try{v=await U.get('api/v1/diagnose/'+r.body.id)}catch{if(Date.now()-t0>120000)return fail('IVM could not be reached','The result appears here again when you open it later.');continue}
      if(!mine())return;
      if(v.state==='done'&&v.report){by('diag').innerHTML=report(v,o);again();A.run();return}
      if(v.state==='failed'||v.state==='done')return fail('No result',esc(v.error||'The diagnosis ended without a result.'));
      by('diagT').textContent=v.state==='queued'?(o.from?'Waiting for '+o.from:'Waiting to start'):'Checking each step…';
      by('diagS').textContent=Math.round((Date.now()-t0)/1000)+' s · at most 90 s, nothing is changed';
      if(Date.now()-t0>150000)return fail('No result','The server that runs the checks did not answer in time.');
    }}catch{fail('IVM could not be reached','Nothing was checked.')}
}
document.addEventListener('click',e=>{const b=e.target.closest('[data-diag]');if(b)open({kind:b.dataset.diag,subject:b.dataset.sub,name:b.dataset.name,from:b.dataset.from||''})});
const button=(kind,sub,name,from='',cl='primary')=>U.btn('data-diag="'+kind+'" data-sub="'+esc(sub)+'" data-name="'+esc(name)+'" data-from="'+esc(from)+'"','Diagnose','search',cl);
window.IVMDiag={open,button,brief,more,cmd,conf};
})();
