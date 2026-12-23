"use strict";
// IVM design system: the presentation helpers of the approved IVM-UI.html,
// fed with real data. No inline style attributes (CSP): sizes and positions
// that depend on data are applied with CSSOM in UI.hydrate().
window.UI=(()=>{
const iconPaths={
more:'M12 5.5v.01M12 12v.01M12 18.5v.01',search:'M4 11a7 7 0 1 0 14 0 7 7 0 1 0-14 0M16 16l5 5',
home:'M3 3h7v7H3z M14 3h7v7h-7z M3 14h7v7H3z M14 14h7v7h-7z',
server:'M3 3h18v7H3zM3 14h18v7H3zM7 6.5h1M7 17.5h1',
agents:'M3 3h7v7H3z M14 14h7v7h-7z M6 10v7h8 M10 6h7v8',
network:'M2 12a10 10 0 1 0 20 0 10 10 0 1 0-20 0M2 12h20M12 2q-9 10 0 20q9-10 0-20',
panels:'M3 4h18v16H3z M3 9h18M9 9v11M6 6.5h.2M9 6.5h.2',
subs:'M9 15l6-6M9 8l3-3a5 5 0 0 1 7 7l-3 3M15 16l-3 3a5 5 0 0 1-7-7l3-3',
alerts:'M4 17h16l-2-4V9a6 6 0 0 0-12 0v4zM10 20q2 3 4 0M12 2v1',
bot:'M2 11L22 3l-4 18-7-5-4 3v-6l11-7-8 9 1 1',
settings:'M10 2h4l1 3 3 1 2-1 2 4-2 2v2l2 2-2 4-3-1-2 1-1 3h-4l-1-3-2-1-3 1-2-4 2-2v-2L2 9l2-4 3 1 2-1zM8 12a4 4 0 1 0 8 0 4 4 0 1 0-8 0',
theme:'M8 12a4 4 0 1 0 8 0 4 4 0 1 0-8 0M12 2v2m0 16v2M2 12h2m16 0h2M5 5l1 1m12 12 1 1M5 19l1-1M18 6l1-1',
exit:'M10 3H4v18h6M10 12h12l-5-5m5 5-5 5',menu:'M3 6h18M3 12h18M3 18h18',next:'M9 6l6 6-6 6',back:'M15 6l-6 6 6 6',add:'M12 5v14M5 12h14',pause:'M8 6v12M16 6v12',play:'M7 4l12 8-12 8z',close:'M5 5l14 14M5 19L19 5',trend:'M2 12h5l3-8 4 16 3-8h5',user:'M3 21v-2q0-5 7-5t7 5v2M6 7a4 4 0 1 0 8 0 4 4 0 1 0-8 0M17 4q6 3 0 6m1 4q4 1 4 6',arrow:'M6 18L18 6M6 6h12v12',clock:'M2 12a10 10 0 1 0 20 0 10 10 0 1 0-20 0M12 6v6l4 2',warn:'M12 3L2 20h20zM12 9v4m0 3v.2',refresh:'M20 5v5h-5M4 19v-5h5M5 9a7.5 7.5 0 0 1 14-1l1 2M4 14l1 2a7.5 7.5 0 0 0 14-1',filter:'M3 7h6m4 0h8M3 17h10m4 0h4M9 7a2 2 0 1 0 4 0 2 2 0 1 0-4 0M13 17a2 2 0 1 0 4 0 2 2 0 1 0-4 0',
check:'M5 12l5 5 9-10',copy:'M8 8h12v12H8zM4 16V4h12',trash:'M4 7h16M9 7V4h6v3M6 7l1 13h10l1-13',edit:'M4 20h4L19 9l-4-4L4 16zM13 7l4 4',info:'M2 12a10 10 0 1 0 20 0 10 10 0 1 0-20 0M12 11v6m0-10v.2',key:'M14 10a5 5 0 1 0-4 4l1 1h2v2h2v2h3v-3l-4-4z',shield:'M12 2l8 3v6c0 5-3.5 9-8 11-4.5-2-8-6-8-11V5z',download:'M12 3v12m-5-5 5 5 5-5M4 20h16'};
const ic=k=>k?'<svg class="ic" aria-hidden="true" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round"><path d="'+(iconPaths[k]||iconPaths.info)+'"/></svg>':'';
const logo='<svg class="logo" viewBox="0 0 33 27" aria-hidden="true"><path fill="#f3a819" d="M0 26l5-12h6L6 26z"/><path fill="#ffc33c" d="M9 26l8-18h6l-8 18z"/><path fill="#ffe185" d="M18 26L28 1h5L24 26z"/></svg>';
const brand='<a class="brand" href="#home" data-act="home" aria-label="IVM home">'+logo+'IVM</a>';
const esc=s=>String(s??'').replaceAll('&','&amp;').replaceAll('<','&lt;').replaceAll('>','&gt;').replaceAll('"','&quot;').replaceAll("'",'&#39;');

// Flags: the prototype's drawings, extended with simple stripe flags.
const H=(...c)=>({h:c}),V=(...c)=>({v:c});
const STRIPES={de:H('#30333a','#f04450','#ffd443'),nl:H('#ea455b','#fff','#2665cf'),ru:H('#fff','#2a59c9','#e5394a'),at:H('#e5394a','#fff','#e5394a'),ir:H('#2b9a52','#fff','#e5394a'),hu:H('#e5394a','#fff','#2b9a52'),bg:H('#fff','#2b9a52','#e5394a'),lt:H('#f2c12e','#2b9a52','#e5394a'),ee:H('#2f6fd1','#30333a','#fff'),ua:H('#2f6fd1','#ffd443'),pl:H('#fff','#e5394a'),id:H('#e5394a','#fff'),am:H('#e5394a','#2f6fd1','#f2a62e'),lv:H('#9e3039','#fff','#9e3039'),lu:H('#e5394a','#fff','#3fa3e0'),
 fr:V('#2054c4','#fff','#f34253'),it:V('#2b9a52','#fff','#e5394a'),ie:V('#2b9a52','#fff','#f28c2e'),be:V('#30333a','#ffd443','#e5394a'),ro:V('#2f4fb0','#ffd443','#e5394a'),es:H('#c8303a','#ffc436','#ffc436','#c8303a'),ae:V('#e5394a'),in:H('#f2933a','#fff','#2b9a52'),kz:H('#3fb3d9'),sg:H('#e5394a','#fff'),ca:V('#e5394a','#fff','#e5394a'),ch:H('#e5394a'),jp:H('#fff'),gb:H('#2a3f8f'),no:H('#e5394a'),dk:H('#e5394a'),hk:H('#e5394a'),cn:H('#e5394a'),tr:H('#ec263c'),se:H('#0769a6'),fi:H('#fff'),us:H('#fff'),pt:V('#2b9a52','#e5394a','#e5394a'),cz:H('#fff','#e5394a'),ge:H('#fff'),az:H('#3fb3d9','#e5394a','#2b9a52'),gr:H('#2f6fd1','#fff','#2f6fd1','#fff','#2f6fd1'),il:H('#fff','#2f6fd1','#fff'),sa:H('#2b8a4a'),qa:V('#fff','#8a1538','#8a1538'),kr:H('#fff'),au:H('#2a3f8f'),br:H('#2b9a52')};
const NAMES={germany:'de',deutschland:'de',frankfurt:'de',berlin:'de',netherlands:'nl',holland:'nl',amsterdam:'nl',finland:'fi',helsinki:'fi',turkey:'tr',turkiye:'tr',istanbul:'tr',france:'fr',paris:'fr',sweden:'se',stockholm:'se','united states':'us',usa:'us','new york':'us',america:'us','united kingdom':'gb',england:'gb',london:'gb',uk:'gb',iran:'ir',tehran:'ir',russia:'ru',moscow:'ru',canada:'ca',japan:'jp',tokyo:'jp',singapore:'sg',poland:'pl',warsaw:'pl',austria:'at',vienna:'at',switzerland:'ch',zurich:'ch',italy:'it',milan:'it',spain:'es',madrid:'es',ukraine:'ua',kazakhstan:'kz',armenia:'am',georgia:'ge',lithuania:'lt',latvia:'lv',estonia:'ee',czech:'cz',prague:'cz',romania:'ro',hungary:'hu',bulgaria:'bg',norway:'no',denmark:'dk',belgium:'be',ireland:'ie',dublin:'ie',portugal:'pt',india:'in','hong kong':'hk',korea:'kr',seoul:'kr',australia:'au',brazil:'br',emirates:'ae',uae:'ae',dubai:'ae',israel:'il',saudi:'sa',qatar:'qa',azerbaijan:'az',greece:'gr',luxembourg:'lu',indonesia:'id',china:'cn'};
// Country code from a name: a flag emoji first, then a country or city word.
function cc(name){
  const s=String(name||'');const m=[...s].filter(ch=>{const c=ch.codePointAt(0);return c>=0x1F1E6&&c<=0x1F1FF});
  if(m.length>=2)return m.slice(0,2).map(ch=>String.fromCharCode(ch.codePointAt(0)-0x1F1E6+97)).join('');
  const low=s.toLowerCase();for(const k of Object.keys(NAMES).sort((a,b)=>b.length-a.length))if(new RegExp('(^|[^a-z])'+k+'([^a-z]|$)').test(low))return NAMES[k];
  return '';
}
// The visible name without a leading flag emoji.
const plain=name=>String(name||'').replace(/^(?:[\u{1F1E6}-\u{1F1FF}]{2}\s*)+/u,'').trim()||String(name||'');
function flag(k){
  if(!k)return '<svg class="flag noflag" viewBox="0 0 18 12" aria-hidden="true"><rect width="18" height="12" rx="2" fill="var(--lift)"/></svg>';
  const f=STRIPES[k];let s='';
  if(f?.h)s=f.h.map((c,i)=>'<rect y="'+(i*12/f.h.length)+'" width="18" height="'+(12/f.h.length+.05)+'" fill="'+c+'"/>').join('');
  else if(f?.v)s=f.v.map((c,i)=>'<rect x="'+(i*18/f.v.length)+'" width="'+(18/f.v.length+.05)+'" height="12" fill="'+c+'"/>').join('');
  if(k==='fr')s='<path fill="#fff" d="M0 0h18v12H0z"/><path fill="#2054c4" d="M0 0h6v12H0z"/><path fill="#f34253" d="M12 0h6v12h-6z"/>';
  if(k==='se'||k==='fi')s='<rect width="18" height="12" fill="'+(k==='fi'?'white':'#0769a6')+'"/><path stroke="'+(k==='fi'?'#215aa3':'#ffce37')+'" stroke-width="2.6" d="M6 0v12M0 6h18"/>';
  if(k==='no'||k==='dk')s='<rect width="18" height="12" fill="#e5394a"/><path stroke="#fff" stroke-width="'+(k==='no'?3.2:2.4)+'" d="M6 0v12M0 6h18"/>'+(k==='no'?'<path stroke="#2a3f8f" stroke-width="1.6" d="M6 0v12M0 6h18"/>':'');
  if(k==='tr')s='<rect width="18" height="12" fill="#ec263c"/><circle cx="7" cy="6" r="4" fill="white"/><circle cx="8" cy="6" r="3.2" fill="#ec263c"/><path fill="white" d="M12 4l.5 1.4H14l-1.2 1 .5 1.6-1.3-1-1.4 1 .5-1.6-1.2-1h1.6z"/>';
  if(k==='us')s='<rect width="18" height="12" fill="white"/><path stroke="#d53951" d="M0 .5h18M0 2.3h18M0 4.1h18M0 5.9h18M0 7.7h18M0 9.5h18M0 11.4h18"/><rect width="8" height="6.5" fill="#324883"/><path stroke="white" stroke-dasharray="1 1" d="M1 1.4h6M1 3.2h6M1 5h6"/>';
  if(k==='gb'||k==='au')s='<rect width="18" height="12" fill="#2a3f8f"/><path stroke="#fff" stroke-width="2.4" d="M0 0l18 12M18 0L0 12"/><path stroke="#e5394a" stroke-width=".9" d="M0 0l18 12M18 0L0 12"/><path stroke="#fff" stroke-width="3.6" d="M9 0v12M0 6h18"/><path stroke="#e5394a" stroke-width="2" d="M9 0v12M0 6h18"/>';
  if(k==='ch')s='<rect width="18" height="12" fill="#e5394a"/><path stroke="#fff" stroke-width="2" d="M9 3v6M6 6h6"/>';
  if(k==='jp'||k==='kr')s='<rect width="18" height="12" fill="#fff"/><circle cx="9" cy="6" r="3.4" fill="'+(k==='jp'?'#e5394a':'#2f6fd1')+'"/>'+(k==='kr'?'<path fill="#e5394a" d="M5.6 6a3.4 3.4 0 0 1 6.8 0z"/>':'');
  if(k==='ca')s='<rect width="18" height="12" fill="#fff"/><rect width="4.5" height="12" fill="#e5394a"/><rect x="13.5" width="4.5" height="12" fill="#e5394a"/><path fill="#e5394a" d="M9 2.6l1 2 1.4-.4-.6 2 1.2.5L9 9.2 6 6.7l1.2-.5-.6-2 1.4.4z"/>';
  if(k==='ae')s='<rect width="18" height="4" fill="#2b9a52"/><rect y="4" width="18" height="4" fill="#fff"/><rect y="8" width="18" height="4" fill="#30333a"/><rect width="5" height="12" fill="#e5394a"/>';
  if(k==='cn'||k==='hk'||k==='sa'||k==='br'||k==='kz')s+='<circle cx="'+(k==='cn'?4:9)+'" cy="'+(k==='cn'?4:6)+'" r="'+(k==='cn'?1.9:2.6)+'" fill="'+(k==='br'?'#ffd443':k==='kz'?'#ffd443':'#fff')+'"/>';
  if(k==='ge')s+='<path stroke="#e5394a" stroke-width="2.2" d="M9 0v12M0 6h18"/>';
  if(k==='il')s+='<path fill="none" stroke="#2f6fd1" stroke-width=".7" d="M9 3.4l2.2 3.9H6.8zM9 8.6L6.8 4.7h4.4z"/>';
  if(k==='cz')s+='<path fill="#2a59c9" d="M0 0l8 6-8 6z"/>';
  if(!s)return '<svg class="flag noflag" viewBox="0 0 18 12" aria-label="'+esc(k.toUpperCase())+'"><rect width="18" height="12" rx="2" fill="var(--lift)"/><text x="9" y="8.4" font-size="5.6" text-anchor="middle" fill="var(--dim)" font-weight="700">'+esc(k.toUpperCase())+'</text></svg>';
  return '<svg class="flag" viewBox="0 0 18 12" preserveAspectRatio="none" aria-hidden="true">'+s+'</svg>';
}
const flagOf=name=>flag(cc(name));

// Small components (prototype markup).
const attrs=a=>a?' '+a:'';
const btn=(a,t,i='',cl='')=>'<button type="button" class="btn '+cl+'"'+attrs(a)+'>'+ic(i)+t+'</button>';
const sq=(a,i,t)=>'<button type="button" class="btn square" title="'+t+'" aria-label="'+t+'"'+attrs(a)+'>'+ic(i)+'</button>';
const chip=(t,c='mint',bg='')=>'<span class="chip '+c+' '+bg+'"><i class="point"></i>'+t+'</span>';
const title=(x,y='')=>'<div class="between"><h2>'+x+'</h2>'+y+'</div>';
const go=(t,h)=>'<a class="mini" href="#'+h+'">'+t+' ↗</a>';
const stat=(v,u='',id='')=>'<div class="stat"><span'+(id?' id="'+id+'"':'')+'>'+v+'</span> <em>'+u+'</em></div>';
const tabs=(a,v,attr)=>'<div class="tabs" role="group">'+a.map(x=>{const val=typeof x==='string'?x:x[0],lab=typeof x==='string'?x:x[1];return '<button type="button" '+attr(val)+' aria-pressed="'+(v===val)+'" class="'+(v===val?'active':'')+'">'+lab+'</button>'}).join('')+'</div>';
function row(h,icon,t,sub,v='',extra='',lead=''){return '<a class="row" href="#'+h+'">'+lead+(icon?'<span class="mark">'+ic(icon)+'</span>':'')+'<span class="grow"><b class="clip">'+t+'</b>'+(sub?'<small class="clip">'+sub+'</small>':'')+'</span>'+extra+v+ic('next')+'</a>'}
function brow(a,icon,t,sub,v='',extra='',lead=''){return '<button type="button" class="row"'+attrs(a)+'>'+lead+(icon?'<span class="mark">'+ic(icon)+'</span>':'')+'<span class="grow"><b class="clip">'+t+'</b>'+(sub?'<small class="clip">'+sub+'</small>':'')+'</span>'+extra+v+ic('next')+'</button>'}
const stack=html=>'<div class="stack">'+html+'</div>',box=(html,cl='')=>'<section class="card pad '+cl+'">'+html+'</section>',rows=html=>'<div class="rows">'+html+'</div>';
const stats=a=>rows(a.map(([x,v])=>'<div class="row between statsRow"><span class="muted">'+x+'</span><b>'+v+'</b></div>').join(''));
const setting=(a,t,v)=>'<button type="button" class="row"'+attrs(a)+'><b class="grow">'+t+'</b><small>'+v+'</small>'+ic('next')+'</button>';
const toggle=(a,t,v,on)=>'<button type="button" class="row" role="switch" aria-checked="'+!!on+'"'+attrs(a)+'><span class="grow"><b>'+t+'</b>'+(v?'<small>'+v+'</small>':'')+'</span><i class="switch '+(on?'on':'')+'"></i></button>';
const back=(h,t)=>'<a class="flex mini backlink" href="#'+h+'">'+ic('back')+t+'</a>';
const notice=(h,t,sub,right,cl='')=>'<a class="notice '+cl+'" href="'+h+'"><span class="mark">'+ic('warn')+'</span><div class="grow"><b>'+t+'</b><small>'+sub+'</small></div>'+right+'</a>';
// Uptime segments: 'ok'|'slow'|'down'|'none' per slot.
const bars=a=>'<div class="bars" aria-hidden="true">'+a.map(x=>'<i class="b-'+(x||'none')+'"></i>').join('')+'</div>';
const donut=(parts,center)=>'<span class="donut" data-donut="'+parts.join(',')+'"><b>'+center+'</b></span>';

// Charts. A gap (null) ends the line; missing observations are never
// connected or filled in.
let uid=0;
function graph(arrays,colors,big=false,draw=true,opt={}){
  const W=big?620:180,H=big?176:53,values=arrays.flat().filter(x=>x!=null&&Number.isFinite(x));
  if(!values.length)return '<svg class="'+(big?'':'spark')+' empty" viewBox="0 0 '+W+' '+H+'" preserveAspectRatio="none" aria-hidden="true"><path d="M0 '+(H-1)+'h'+W+'" stroke="var(--line)" vector-effect="non-scaling-stroke"/></svg>';
  const max=Math.max(...values),min=Math.min(...values);
  // Small charts keep the prototype's adaptive scale with a floor relative to
  // the value, so normal jitter is not exaggerated into dramatic swings.
  const lo=opt.lo??(big?0:Math.max(0,min-Math.max((max-min)*.52+3,max*.15))),hi=opt.hi??(big?niceTop(max):max+Math.max(3,(max-min)*.12,max*.05));
  let s='';if(big)for(let i=0;i<=4;i++)s+='<path d="M0 '+H*i/4+'h'+W+'" stroke="var(--line)" stroke-width="1" vector-effect="non-scaling-stroke"'+(i<4?' opacity=".55"':'')+'/>';
  arrays.forEach((v,z)=>{let c=colors[z],g='ug'+(++uid);
    s+='<defs><linearGradient id="'+g+'" x1="0" x2="0" y1="0" y2="1"><stop stop-color="'+c+'" stop-opacity="'+(big?.18:.14)+'"/><stop offset="1" stop-color="'+c+'" stop-opacity=".005"/></linearGradient></defs>';
    let path='',first=0,px,py;const n=Math.max(2,v.length);
    v.forEach((a,i)=>{if(a==null||!Number.isFinite(a))return;let x=+(W*i/(n-1)).toFixed(2),y=+((hi-a)/((hi-lo)||1)*H).toFixed(2);if(!path)first=x;if(path){let dx=(x-px)*.31;path+='C'+(px+dx).toFixed(2)+' '+py+' '+(x-dx).toFixed(2)+' '+y+' '+x+' '+y}else path='M'+x+' '+y;px=x;py=y;
      if(v[i+1]==null||!Number.isFinite(v[i+1])){
        if(path.indexOf('C')<0)path+='h.01';
        s+='<path d="'+path+'V'+H+'H'+first+'Z" fill="url(#'+g+')"/><path class="'+(draw?'stroke':'')+'" pathLength="1" d="'+path+'" stroke="'+c+'" stroke-width="'+(big?1.8:1.5)+'" vector-effect="non-scaling-stroke" fill="none" stroke-linecap="round" stroke-linejoin="round"/>';
        // The newest value gets one plain dot; round caps stay round even in
        // a stretched SVG. Small charts end without a mark.
        if(big&&i===v.length-1)s+='<path d="M'+x+' '+y+'h.01" stroke="'+c+'" vector-effect="non-scaling-stroke" stroke-linecap="round" stroke-width="6"/>';
        path=''}})});
  return '<svg class="'+(big?'':'spark')+'" viewBox="0 0 '+W+' '+H+'" preserveAspectRatio="none" aria-hidden="true">'+s+'</svg>';
}
function niceTop(max){if(!(max>0))return 1;const step=max>100?20:max>10?5:max>1?1:max>.1?.1:.01;return Math.ceil(max*1.12/step)*step||step}
// Small trend lines are redrawn with every reading, so they never animate.
// They start at the first reading, so a new server's trend is not squeezed
// against the right edge; later gaps stay gaps.
const spark=(a,c='var(--chart)')=>{const f=a.findIndex(v=>v!=null&&Number.isFinite(v));return graph([f>0?a.slice(f):a],[c],false,false)};
const plots={};
// Labels for the top and middle grid lines, on the same scale as graph().
function yAxis(sets,unit,opt){const v=sets.flat().filter(Number.isFinite);if(!v.length)return '';const hi=opt.hi??niceTop(Math.max(...v)),lo=opt.lo??0;
  const f=x=>opt.fmt?opt.fmt(x):String(+x.toFixed(Math.abs(x)>=20?0:Math.abs(x)>=1?1:2));return '<div class="yax" aria-hidden="true"><span>'+esc(f(hi))+' '+esc(unit)+'</span><span>'+esc(f((hi+lo)/2))+'</span></div>'}
const zone=()=>window.Timeline?.zoneName?.()||Intl.DateTimeFormat().resolvedOptions().timeZone||'UTC';
function time(n=Date.now(),date=false,sec=false){try{return new Intl.DateTimeFormat('en-GB',{timeZone:window.Timeline?.tz?.()||undefined,hour:'2-digit',minute:'2-digit',...(sec?{second:'2-digit'}:{}),...(date?{day:'2-digit',month:'short'}:{})}).format(n)}catch{return new Date(n).toLocaleTimeString()}}
// Big inspectable chart. times[i] is the timestamp of sets[*][i]; marks are
// {from,to} incident windows shown as red bands.
function plot(key,sets,times,unit,opt={}){
  // Detail views can have hours of empty history before a new node's
  // first report. Keep internal gaps, trailing downtime and incident bands.
  let note='';
  if(['mon','agent','res'].includes(key)&&!opt.marks?.length){
    const first=times.findIndex((_,i)=>sets.some(a=>Number.isFinite(a[i])));
    if(first>times.length*.12){
      const offset=Math.min(first,Math.max(0,times.length-8));
      if(offset){
        times=times.slice(offset);sets=sets.map(a=>a.slice(offset));
        note='<small class="plotNote">First sample · '+esc(time(times[first-offset],true))+'</small>';
      }
    }
  }
  const colors=opt.colors||['var(--chart)','var(--blue)'];plots[key]={sets,times,unit,fmt:opt.fmt,labels:opt.labels};
  const end=times.at(-1)??Date.now(),start=times[0]??end,span=Math.max(1,end-start);
  const marks=(opt.marks||[]).filter(m=>(m.to??end)>=start&&m.from<=end).map(m=>'<div class="pmark" data-l="'+Math.max(0,(m.from-start)/span)+'" data-w="'+Math.max(.004,(Math.min(m.to??end,end)-Math.max(m.from,start))/span)+'" title="'+esc(m.label||'Incident')+'"></div>').join('');
  // Striped bands where no sample exists between the first and last real
  // one: a gap stays visible as a gap, never drawn as a line or zero.
  const has=i=>sets.some(a=>Number.isFinite(a[i]));let first=-1,last=-1;for(let i=0;i<times.length;i++)if(has(i)){if(first<0)first=i;last=i}
  let gaps='';const step=times.length>1?(times[1]-times[0]):0;
  for(let i=first+1;first>=0&&i<last;i++){if(has(i))continue;let j=i;while(j<last&&!has(j))j++;const a=times[i-1],b=times[j];if(!(opt.marks||[]).some(m=>m.from<=times[i]&&(m.to??end)>=times[j-1]))gaps+='<div class="gapband" data-l="'+Math.max(0,(a-start)/span)+'" data-w="'+Math.max(.004,(b-a)/span)+'" title="No data '+esc(time(times[i],false))+' – '+esc(time(times[j-1]+step,false))+'"></div>';i=j}
  return note+'<div class="plotwrap"><div class="plot" tabindex="0" role="img" aria-label="'+esc(opt.label||'Chart')+'. Inspect with left and right arrows" data-plot="'+key+'">'+graph(sets,colors,true,opt.draw!==false,opt)+yAxis(sets,unit,opt)+gaps+marks+'<div class="overlay"></div></div></div><div class="scale">'+[0,1,2,3,4].map(i=>{let t=start+span*i/4;return '<span>'+(span>=36*36e5?new Intl.DateTimeFormat('en-GB',{day:'numeric',month:'short',timeZone:window.Timeline?.tz?.()||undefined}).format(t):time(t,span>=23*36e5&&(i===0||i===4),span<300000))+'</span>'}).join('')+'</div>';
}
function inspect(el,p){
  const P=plots[el.dataset.plot];if(!P)return;p=Math.max(0,Math.min(p,1));const {sets,times,unit,fmt,labels}=P,n=sets[0].length;if(!n)return;
  const j=Math.round(p*(n-1)),f=v=>v==null||!Number.isFinite(v)?'No data':(fmt?fmt(v):(Math.abs(v)>=100?Math.round(v):+v.toFixed(v>=10?1:2)))+' '+unit;
  el.dataset.pos=p;const ov=el.querySelector('.overlay');
  ov.innerHTML='<div class="guide"></div><div class="bubble"><small>'+(times[j]!=null?time(times[j],true):'—')+'</small>'+sets.map((a,i)=>'<div class="'+(i?'tblue':'tgold')+'">'+(labels?labels[i]+' ':sets.length===1?'':i?'↑ ':'↓ ')+f(a[j])+'</div>').join('')+'</div>';
  ov.firstChild.style.left=100*j/Math.max(1,n-1)+'%';ov.lastChild.style.left=Math.max(0,Math.min(el.clientWidth-145,j/Math.max(1,n-1)*el.clientWidth-70))+'px';
}

// Stored history → evenly spaced buckets; a missing bucket is null (a gap),
// never interpolated. fields: property names or functions of a point.
function dense(d,fields){const sets=fields.map(()=>[]),times=[];if(!d||!d.step_ms)return {times,sets};const m=new Map((d.points||[]).map(p=>[p.t,p]));
  for(let t=Math.floor(d.from_ms/d.step_ms)*d.step_ms;t<=d.to_ms;t+=d.step_ms){times.push(t);const p=m.get(t);fields.forEach((f,i)=>{const v=p?(typeof f==='function'?f(p):p[f]):null;sets[i].push(Number.isFinite(v)?v:null)})}return {times,sets}}
// Contiguous buckets matching bad(p) → incident bands for plot().
function bands(d,bad,label){const out=[];let cur=null;for(const p of (d?.points||[])){if(bad(p)){if(cur&&p.t-cur.to<=d.step_ms)cur.to=p.t+d.step_ms;else{cur={from:p.t,to:p.t+d.step_ms,label};out.push(cur)}}}return out}
const RANGES=['6H','12H','24H','7D','30D'];
// Detail chart card (prototype layout): heading or metric tabs, ranges, window, legend, plot.
function histBox(left,range,attr,legend,inner,from,to){return box('<div class="between wrap">'+left+tabs(RANGES,range,attr)+'</div><div class="small histspan">'+(from?time(from,true)+' – '+time(to,true):'')+'</div>'+legend+'<div class="histplot">'+inner+'</div><div class="small hint">Drag to inspect · '+esc(zone())+'</div>')}
const duo=(a,b,u,ids=['',''])=>'<div class="legend"><div><small><span class="accent">↙</span> Download</small>'+stat(a??'—',u,ids[0])+'</div><div><small><span class="tblue">↗</span> Upload</small>'+stat(b??'—',u,ids[1])+'</div></div>';

// Apply data-driven geometry with CSSOM (no inline style attributes).
function hydrate(root=document){
  for(const d of root.querySelectorAll('[data-donut]')){const p=d.dataset.donut.split(',').map(Number),t=p.reduce((a,b)=>a+b,0)||1;let acc=0;const cs=['var(--green)','var(--orange)','var(--red)','var(--dim)'];
    d.style.background='conic-gradient('+p.map((x,i)=>{const a=acc;acc+=x;return cs[i]+' '+(100*a/t)+'% '+(100*acc/t)+'%'}).join(',')+')';d.removeAttribute('data-donut')}
  for(const m of root.querySelectorAll('.pmark[data-l],.gapband[data-l]')){m.style.left=100*m.dataset.l+'%';m.style.width=100*m.dataset.w+'%';m.removeAttribute('data-l')}
  for(const m of root.querySelectorAll('[data-meter]')){m.style.width=Math.max(0,Math.min(100,+m.dataset.meter))+'%';m.removeAttribute('data-meter')}
  root.querySelectorAll('.tile').forEach((t,i)=>{if(!t.dataset.d){t.dataset.d=1;t.style.animationDelay=Math.min(i,16)*25+'ms'}});
}
document.addEventListener('keydown',e=>{let el=e.target.closest?.('.plot');if(el&&['ArrowRight','ArrowLeft'].includes(e.key)){e.preventDefault();inspect(el,+(el.dataset.pos||.5)+(e.key==='ArrowRight'?.02:-.02))}if(el&&e.key==='Escape')el.querySelector('.overlay').innerHTML=''});
document.addEventListener('pointerdown',e=>{const el=e.target.closest('.plot');if(el){inspect(el,(e.clientX-el.getBoundingClientRect().left)/el.clientWidth)}else document.querySelectorAll('.plot .overlay').forEach(x=>x.innerHTML='')});
document.addEventListener('pointermove',e=>{const el=e.target.closest('.plot');if(el&&(e.buttons||e.pointerType==='mouse'))inspect(el,(e.clientX-el.getBoundingClientRect().left)/el.clientWidth)});
document.addEventListener('pointerout',e=>{if(e.pointerType==='mouse'){const el=e.target.closest('.plot');if(el&&!el.contains(e.relatedTarget)){const o=el.querySelector('.overlay');if(o)o.innerHTML=''}}});
const inspecting=()=>!!document.querySelector('.plot .guide');
return {ic,logo,brand,esc,cc,plain,flag,flagOf,btn,sq,chip,title,go,stat,tabs,row,brow,stack,box,rows,stats,setting,toggle,back,notice,bars,donut,graph,spark,plot,inspect,duo,dense,bands,RANGES,histBox,hydrate,time,zone,inspecting,niceTop};
})();
