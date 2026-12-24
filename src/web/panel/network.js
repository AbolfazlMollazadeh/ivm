"use strict";
// Mother-server resources and their detail pages. Charts show stored results
// only. (Network monitors live in monitors.js.)
(()=>{
const U=window.UI,by=id=>document.getElementById(id),esc=U.esc;
const bytes=n=>{if(n==null)return '—';const u=['B','KB','MB','GB','TB'];let i=0,v=Number(n);while(v>=1024&&i<u.length-1){v/=1024;i++}return v.toFixed(i?1:0)+' '+u[i]};
const ago=ms=>{if(!ms)return 'never';const s=Math.max(0,Math.round((Date.now()-ms)/1000));return s<60?s+' s ago':s<3600?Math.round(s/60)+' min ago':Math.round(s/3600)+' h ago'};
const RES={cpu:'CPU',memory:'Memory',disk:'Disk /',swap:'Swap'};
let timer=0,range='24H',server=null;
const sparks=new Map();// key → {at,data}
async function api(method,path){
  const r=await fetch(path,{method,headers:{'Accept':'application/json'},credentials:'same-origin',cache:'no-store'});
  if(r.status===401){document.dispatchEvent(new CustomEvent('ivm-session-expired'));throw new Error('signed out')}
  let j={};try{j=await r.json()}catch{}
  return {status:r.status,body:j};
}
// Sub-page from the hash: #server/<resource>.
const sub=()=>{const [p,x]=location.hash.slice(1).split('?')[0].split('/');return p==='server'&&RES[x]?{res:x}:null};
const screen=()=>document.querySelector('#view .screen');
const warnBox=t=>'<div class="notice nwarn"><span class="mark">'+U.ic('warn')+'</span><span class="grow">'+t+'</span></div>';

// Sparks: 6 h of stored history per series, shared cache, fetched only for
// rows that are on screen, at most one request per series a minute.
// Slots use display:contents (no box), so their row or tile is observed.
const seen=new IntersectionObserver(es=>{for(const e of es)if(e.isIntersecting){seen.unobserve(e.target);e.target.querySelectorAll('[data-spark]').forEach(fill)}},{rootMargin:'200px'});
async function fill(el){const k=el.dataset.spark,c=sparks.get(k);
  if(c&&Date.now()-c.at<60000){draw(el,c.data);return}
  try{const r=await api('GET',k);if(r.status!==200)return;sparks.set(k,{at:Date.now(),data:r.body});document.querySelectorAll('[data-spark="'+CSS.escape(k)+'"]').forEach(e=>draw(e,r.body))}catch{}}
function draw(el,d){const D=U.dense(d,['v']);if(!D.sets[0].some(Number.isFinite)&&el.closest('.row')){el.innerHTML='';return}const bad=(d.points||[]).some(p=>p.fail&&!p.ok);el.innerHTML=U.spark(D.sets[0],bad?'var(--red)':'var(--chart)')}
const sparkSlot=url=>'<span class="sparkslot" data-spark="'+esc(url)+'"></span>';
function observe(root){root.querySelectorAll('[data-spark]').forEach(e=>{const c=sparks.get(e.dataset.spark);if(c)draw(e,c.data);if(!c||Date.now()-c.at>=60000)seen.observe(e.closest('.row,.tile')||e.parentElement)})}

// ---- Server page ----
const latest=(rows,k)=>(k.startsWith('host.fs.')?rows.find(x=>x.kind===k&&x.subject==='/'):null)?.value??rows.find(x=>x.kind===k&&(x.subject==='cpu'||!k.startsWith('host.cpu.util')))?.value;
function resNow(b){const L=b?.latest||[],v=k=>latest(L,k);
  const memT=v('host.mem.total'),memA=v('host.mem.available'),fsU=v('host.fs.used'),fsF=v('host.fs.free'),swT=v('host.swap.total'),swU=v('host.swap.used'),cpu=v('host.cpu.util');
  return {v,cpu:[cpu,v('host.cpu.count')?v('host.cpu.count')+' cores':'Utilisation'],
    memory:[memT?(memT-memA)/memT*100:null,memT?bytes(memT-memA)+' of '+bytes(memT):'Not measured yet'],
    disk:[fsU!=null&&fsF!=null?fsU/(fsU+fsF)*100:null,fsU!=null?bytes(fsU)+' of '+bytes(fsU+fsF)+' usable':'Not measured yet'],
    swap:[swT?swU/swT*100:null,swT?bytes(swU)+' of '+bytes(swT):'No swap configured']}}
const pct=v=>v==null?'—':v<10?v.toFixed(1):Math.round(v);
async function renderServer(){
  window.IVMTools?.network();
  const el=by('serverRes');if(!el)return;
  const r=await api('GET','api/v1/server');if(r.status!==200||!by('serverRes'))return;
  server=r.body;const n=resNow(server),v=n.v;
  const tiles=Object.entries(RES).map(([k,t])=>'<a class="card tile" href="#server/'+k+'">'+U.title(t,U.ic('next'))+U.stat(pct(n[k][0]),n[k][0]==null?'':'%')+'<small>'+esc(n[k][1])+'</small>'+sparkSlot('api/v1/server/history?res='+k+'&range=6h')+'</a>').join('');
  if(el._h!==tiles){el._h=tiles;el.innerHTML=tiles;U.hydrate(el)}observe(el);
  const load=[v('host.load.1m'),v('host.load.5m'),v('host.load.15m')],warn=(server.capacity||[]).filter(c=>c.severity==='warning');
  const more=U.stats([['Load · 1 / 5 / 15m',load.every(x=>x!=null)?load.map(x=>x.toFixed(2)).join(' / '):'—'],['Disk read',v('host.disk.read_bps')!=null?bytes(v('host.disk.read_bps'))+'/s':'—'],['Disk write',v('host.disk.write_bps')!=null?bytes(v('host.disk.write_bps'))+'/s':'—'],
    ['Network',v('host.net.rx_bps')!=null?'↓ '+(v('host.net.rx_bps')*8/1e6).toFixed(1)+' · ↑ '+(v('host.net.tx_bps')*8/1e6).toFixed(1)+' Mbps':'—'],...(window.IVMTools?.rows(null)||[]),['Observer',esc(server.observer?.label||'—')]])
    +(warn.length?warn.map(c=>warnBox('<b>'+esc(c.subject)+'</b> '+esc(c.finding)+'<small>'+esc(c.next_check)+'</small>')).join(''):'');
  const m=by('resMore');if(m&&m._h!==more){m._h=more;m.innerHTML=more}
}

// ---- Resource detail ----
let detailSeq=0;
async function renderDetail(first){
  const s=sub(),sc=screen();if(!s||!sc)return;const my=++detailSeq,r=range.toLowerCase();
  const [a,b]=await Promise.all([api('GET','api/v1/server/history?res='+s.res+'&range='+r),server?null:api('GET','api/v1/server')]);if(b?.status===200)server=b.body;if(my!==detailSeq||!screen())return;
  const d=a.status===200?a.body:null,D=U.dense(d,['v']),n=resNow(server)[s.res];
  const html=U.stack(U.back('server','Server')+U.title(RES[s.res],U.chip(n[0]==null?'No data':pct(n[0])+'%',n[0]==null?'muted':n[0]>=90?'bad':n[0]>=75?'warn':'mint','bg'))
    +U.histBox('<h2>Usage</h2>',range,v=>'data-nrange="'+v+'"','<div class="legend">'+U.stat(pct(n[0]),'%')+'</div>',D.sets[0].some(Number.isFinite)?U.plot('res',[D.sets[0]],D.times,'%',{draw:first&&!IVMFx?.reduced?.(),hi:100,lo:0,label:RES[s.res]+' usage'}):'<p class="empty small">No samples in this range yet.</p>',d?.from_ms,d?.to_ms)
    +U.box(U.title('Now')+U.stats([['Used',esc(n[1])],['Sampled',server?.sampled_at_ms?ago(server.sampled_at_ms):'—']])));
  paint(sc,html);
}
function paint(sc,html){if(U.inspecting())return;if(sc._h===html)return;sc._h=html;sc.innerHTML=html;U.hydrate(sc)}

async function refresh(first){
  clearTimeout(timer);
  if(sub()){if(!document.hidden)try{await renderDetail(first)}catch{}timer=setTimeout(refresh,document.hidden?15000:30000);return}
  if(!by('serverRes'))return;
  if(!document.hidden)try{await renderServer()}catch{}
  timer=setTimeout(refresh,5000);
}
document.addEventListener('click',e=>{const rg=e.target.closest('[data-nrange]');if(rg){range=rg.dataset.nrange;refresh(true)}});
// Sub-pages share the route of their list; the shell re-renders the list.
let wasSub=!!sub();
window.addEventListener('hashchange',()=>{const s=sub(),p=location.hash.slice(1).split('/')[0];
  if(s){wasSub=true;range='24H';const sc=screen();if(sc&&window.IVMFx?.enter)IVMFx.enter(by('view'),1);if(sc)sc._h='';refresh(true);window.scrollTo(0,0);return}
  if(wasSub&&p==='server'){wasSub=false;IVMApp.render()}});
document.addEventListener('ivm-render',e=>{if(e.detail!=='server'){clearTimeout(timer);return}if(sub()){wasSub=true;const sc=screen();if(sc)sc._h=''}refresh(true)});
document.addEventListener('ivm-network',()=>refresh());
document.addEventListener('visibilitychange',()=>{if(!document.hidden&&(sub()||by('serverRes')))refresh()});
if(by('serverRes'))refresh(true);
})();
