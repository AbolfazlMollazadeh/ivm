"use strict";
// Shared time formatting (in the operator's chosen time zone), flags,
// sparklines and the interactive timeline chart used by node,
// configuration and feed pages. The chart draws only what was observed:
// gaps stay empty, unknown periods stay gray, and a bucket's state is the
// worst state seen inside it, so an outage is never averaged away.
const Timeline=(()=>{
const esc=x=>String(x??'').replace(/[&<>"']/g,c=>({'&':'&amp;','<':'&lt;','>':'&gt;','"':'&quot;',"'":'&#39;'}[c]));
const TZK='ivm-tz';
const MIN=60000,H=3600000,D=86400000;
function tz(){let v='';try{v=localStorage.getItem(TZK)||''}catch{}if(!v)try{v=Intl.DateTimeFormat().resolvedOptions().timeZone}catch{}
  try{new Intl.DateTimeFormat('en-GB',{timeZone:v||'UTC'});return v||'UTC'}catch{return 'UTC'}}
function setTz(v){try{v?localStorage.setItem(TZK,v):localStorage.removeItem(TZK)}catch{}cache={}}
let cache={};
function f(opts){const k=tz()+JSON.stringify(opts);return cache[k]||(cache[k]=new Intl.DateTimeFormat('en-GB',{timeZone:tz(),hourCycle:'h23',...opts}))}
const hm=ms=>f({hour:'2-digit',minute:'2-digit'}).format(ms);
const hms=ms=>f({hour:'2-digit',minute:'2-digit',second:'2-digit'}).format(ms);
const day=ms=>f({day:'numeric',month:'short'}).format(ms);
const wday=ms=>f({weekday:'short',day:'numeric'}).format(ms);
const date=ms=>f({weekday:'short',day:'numeric',month:'short',year:'numeric'}).format(ms);
const zone=ms=>{try{return f({timeZoneName:'short'}).formatToParts(ms).find(p=>p.type==='timeZoneName')?.value||tz()}catch{return tz()}};
// "03:05" today, "Sat 19 · 03:05" otherwise; always unambiguous.
function when(ms,now=Date.now()){if(ms==null)return '—';const same=day(ms)===day(now);return same?hm(ms):wday(ms)+' · '+hm(ms)}
function offset(ms){const p={};for(const x of f({year:'numeric',month:'numeric',day:'numeric',hour:'numeric',minute:'numeric',second:'numeric'}).formatToParts(ms))p[x.type]=+x.value;
  return Date.UTC(p.year,p.month-1,p.day,p.hour%24,p.minute,p.second)-Math.floor(ms/1000)*1000}
function localDayStart(ms){const o=offset(ms);return Math.floor((ms+o)/D)*D-o}
const dur=ms=>{if(ms==null)return '—';const s=Math.max(0,Math.round(ms/1000));if(s<60)return s+' s';const m=Math.round(s/60);if(m<60)return m+' min';const h=Math.floor(m/60);if(h<24)return h+' h'+(m%60?' '+m%60+' min':'');return Math.floor(h/24)+' d'+(h%24?' '+h%24+' h':'')};
const ago=ms=>ms==null?'never':Date.now()-ms<45000?'just now':dur(Date.now()-ms)+' ago';
const mbps=(bps,unit=true)=>{if(bps==null||!isFinite(bps))return '—';const v=bps*8/1e6;return (v>=100?Math.round(v):v>=10?v.toFixed(0):v.toFixed(1))+(unit?' Mbps':'')};
const pct=(v,k)=>v==null||!isFinite(v)?'—':v.toFixed(k??(v>=99.95||v<=0.05?0:v>=99?2:1))+'%';

// Flags only from an explicit flag emoji or an unambiguous country name.
const COUNTRIES={germany:'DE',deutschland:'DE',france:'FR',netherlands:'NL',holland:'NL',finland:'FI',sweden:'SE',norway:'NO',denmark:'DK',poland:'PL',austria:'AT',switzerland:'CH',italy:'IT',spain:'ES',portugal:'PT','united kingdom':'GB',england:'GB',ireland:'IE',belgium:'BE',luxembourg:'LU',czechia:'CZ',romania:'RO',bulgaria:'BG',hungary:'HU',greece:'GR',turkey:'TR','türkiye':'TR',russia:'RU',ukraine:'UA',estonia:'EE',latvia:'LV',lithuania:'LT',iran:'IR',armenia:'AM',georgia:'GE',azerbaijan:'AZ',kazakhstan:'KZ',uae:'AE','united arab emirates':'AE',qatar:'QA',bahrain:'BH',oman:'OM','saudi arabia':'SA',israel:'IL',india:'IN',singapore:'SG',japan:'JP',korea:'KR','hong kong':'HK',taiwan:'TW',china:'CN',vietnam:'VN',thailand:'TH',malaysia:'MY',indonesia:'ID',australia:'AU',canada:'CA','united states':'US',usa:'US',mexico:'MX',brazil:'BR',argentina:'AR',chile:'CL','south africa':'ZA',iceland:'IS',moldova:'MD',serbia:'RS',cyprus:'CY'};
function flag(name){
  const s=String(name||'');const m=s.match(/[\u{1F1E6}-\u{1F1FF}]{2}/u);if(m)return m[0];
  const low=s.toLowerCase();
  for(const [k,c] of Object.entries(COUNTRIES))if(new RegExp('(^|[^a-z])'+k+'([^a-z]|$)').test(low))return String.fromCodePoint(...[...c].map(x=>0x1F1A5+x.charCodeAt(0)));
  return '';
}
const stripFlag=s=>String(s||'').replace(/[\u{1F1E6}-\u{1F1FF}]{2}\s*/u,'');

// Trend line for cards. Null values leave gaps (never zero). Scale is
// adaptive but honest: the visible range is at least a quarter of the peak,
// so a 2 ms wobble is not blown up into a cliff, while real spikes keep
// their height. `states` (aligned slots) adds red failure and amber
// degraded markers without recolouring the rest of the history.
function spark(vals,{w=96,h=28,cls='spark',fill=true,label='',states=null,end=true}={}){
  const v=(vals||[]).map(x=>x==null||!isFinite(x)?null:+x);const good=v.filter(x=>x!=null);
  const n=v.length,dx=w/(n-1||1),f=q=>q.toFixed(1);
  let marks='';
  if(states)states.forEach((st,i)=>{const cx=Math.min(w-1.5,Math.max(1.5,i*dx));
    if(st==='down'||st==='partial')marks+=`<path class="fm" d="M${f(cx)} ${h-5}v4"/>`;
    else if(st==='degraded')marks+=`<path class="dm" d="M${f(Math.max(0,cx-dx/2))} ${h-.8}H${f(Math.min(w,cx+dx/2))}"/>`});
  if(good.length<2)return `<svg class="${cls} empty" viewBox="0 0 ${w} ${h}" aria-hidden="true"><path class="l0" d="M0 ${h-1.5}H${w}" />${marks}</svg>`;
  const max=Math.max(...good),min=Math.min(...good),pad=Math.max((max-min)*.5,max*.25,1);
  const lo=Math.max(0,min-pad),hi=max+(max-lo)*.14,k=(h-6)/((hi-lo)||1);
  const runs=[];let run=[];
  v.forEach((x,i)=>{if(x==null){if(run.length)runs.push(run);run=[];return}run.push([i*dx,h-3-(x-lo)*k])});if(run.length)runs.push(run);
  const curve=p=>{if(p.length<3)return 'M'+p.map(q=>f(q[0])+' '+f(q[1])).join('L');const m=[],t=[];
    for(let i=0;i<p.length-1;i++)m[i]=(p[i+1][1]-p[i][1])/dx;t[0]=m[0];t[p.length-1]=m.at(-1);
    for(let i=1;i<p.length-1;i++)t[i]=m[i-1]*m[i]<=0?0:2/(1/m[i-1]+1/m[i]);
    let d='M'+f(p[0][0])+' '+f(p[0][1]);for(let i=0;i<p.length-1;i++){const hh=dx/3;d+=`C${f(p[i][0]+hh)} ${f(p[i][1]+t[i]*hh)} ${f(p[i+1][0]-hh)} ${f(p[i+1][1]-t[i+1]*hh)} ${f(p[i+1][0])} ${f(p[i+1][1])}`}return d};
  const d=runs.map(curve).join('');
  const a=fill?runs.filter(r=>r.length>1).map(r=>curve(r)+`L${f(r.at(-1)[0])} ${h}L${f(r[0][0])} ${h}Z`).join(''):'';
  const last=v[n-1]!=null?[(n-1)*dx,h-3-(v[n-1]-lo)*k]:null;
  return `<svg class="${cls}" viewBox="0 0 ${w} ${h}" preserveAspectRatio="none" ${label?`role="img" aria-label="${esc(label)}"`:'aria-hidden="true"'}>${a?`<path class="a" fill="url(#ivmSparkFill)" d="${a}"/>`:''}<path class="l" d="${d}"/>${marks}${end&&last?`<path class="e" d="M${f(last[0]-.01)} ${f(last[1])}h.01"/>`:''}</svg>`;
}
// Segmented availability strip: one segment per slot, worst state wins.
function strip(segs,{cls='ustrip',label=''}={}){
  return `<span class="${cls}" ${label?`role="img" aria-label="${esc(label)}"`:'aria-hidden="true"'}>`+(segs||[]).map(s=>`<i class="s-${esc(s||'unknown')}"></i>`).join('')+'</span>';
}

// ------------------------------------------------------------------ ticks
const STEPS=[15*MIN,30*MIN,H,2*H,3*H,4*H,6*H,12*H,D,2*D,3*D,7*D];
function ticks(from,to,px){
  const span=to-from,want=Math.max(2,Math.floor(px/74));
  let step=STEPS.find(s=>span/s<=want)||7*D;
  if(span>36*H&&step<D)step=D; // never repeat a clock time across days
  const out=[];
  if(step<D){const o=offset(from);let t=Math.ceil((from+o)/step)*step-o;
    for(;t<to;t+=step){const oo=offset(t);const tt=t+(o-oo);if(tt<=from)continue;out.push([tt,localDayStart(tt)===tt?day(tt):hm(tt)])}}
  else{let t=localDayStart(from)+D;const n=Math.round(step/D);let i=0;
    for(;t<to;t=localDayStart(t+D+2*H),i++){if(i%n)continue;out.push([t,span<=8*D?wday(t):day(t)])}}
  return out;
}
function nice(v){if(!(v>0))return 1;const e=Math.pow(10,Math.floor(Math.log10(v))),m=v/e;return ([1,1.2,1.5,2,2.5,3,4,5,6,8,10].find(x=>m<=x+1e-9))*e}

// ------------------------------------------------------------------ chart
// cfg: {from,to,width,buckets,series:[{key,label,cls,get(b),area}],band:{lo,hi},
//       base(b),unit,fmt(v),events,selected,onEvent(ev),tip(b),reveal,strip:(b)=>state,emptyText}
let GID=0;
function render(el,cfg){
  if(!el)return;
  const st=el._tl||(el._tl={sel:null,pinned:false,keyed:false});
  st.cfg=cfg;
  const W=Math.max(260,el.clientWidth||320),compact=W<520;
  const PH=compact?168:212,TOP=10,L=compact?34:42,R=8,SH=9,SG=8,XH=22;
  const H2=TOP+PH+SG+SH+XH;
  const {from,to,buckets=[]}=cfg,span=to-from;
  const x=t=>L+(t-from)/span*(W-L-R);
  const bw=cfg.width||MIN;
  let max=0;
  for(const b of buckets){for(const s of cfg.series){const v=s.get(b);if(v!=null&&v>max)max=v}
    if(cfg.band){const v=cfg.band.hi(b);if(v!=null&&v>max)max=v}if(cfg.base){const v=cfg.base(b);if(v!=null&&v>max)max=v}}
  if(cfg.ymax)max=Math.max(max,cfg.ymax);
  const top=cfg.ycap&&max<=cfg.ycap?cfg.ycap:nice(max*1.08||1),y=v=>TOP+PH-(v/top)*PH;
  const fmt=cfg.fmt||(v=>String(Math.round(v)));
  // Runs of consecutive buckets; a missing bucket or a time gap breaks the
  // line (missing data is never drawn as zero or bridged).
  const runs=get=>{const out=[];let run=[],prev=null;for(const b of buckets){const v=get(b);
    if(v==null||(prev!=null&&b.t-prev>bw*1.01)){if(run.length)out.push(run);run=[]}
    if(v!=null)run.push([x(b.t+bw/2),y(v)]);prev=v==null?null:b.t}if(run.length)out.push(run);return out};
  // Monotone cubic (Fritsch-Carlson): smooth, but never overshoots a real
  // value, so spikes and dips keep their true height.
  const curve=pts=>{const n=pts.length,f=v=>v.toFixed(1);if(n<3||n>900)return 'M'+pts.map(p=>f(p[0])+' '+f(p[1])).join('L');
    const dx=[],m=[],t=[];for(let i=0;i<n-1;i++){dx[i]=pts[i+1][0]-pts[i][0];m[i]=(pts[i+1][1]-pts[i][1])/(dx[i]||1)}
    t[0]=m[0];t[n-1]=m[n-2];for(let i=1;i<n-1;i++)t[i]=m[i-1]*m[i]<=0?0:(3*(dx[i-1]+dx[i]))/((2*dx[i]+dx[i-1])/m[i-1]+(dx[i]+2*dx[i-1])/m[i]);
    let d='M'+f(pts[0][0])+' '+f(pts[0][1]);for(let i=0;i<n-1;i++){const h=dx[i]/3;d+=`C${f(pts[i][0]+h)} ${f(pts[i][1]+t[i]*h)} ${f(pts[i+1][0]-h)} ${f(pts[i+1][1]-t[i+1]*h)} ${f(pts[i+1][0])} ${f(pts[i+1][1])}`}return d};
  const path=get=>runs(get).map(curve).join('');
  const area=get=>runs(get).map(r=>curve(r)+`L${r.at(-1)[0].toFixed(1)} ${y(0).toFixed(1)}L${r[0][0].toFixed(1)} ${y(0).toFixed(1)}Z`).join('');
  const bandPath=()=>{let d='',up=[],dn=[];const flush=()=>{if(up.length>1)d+='M'+up.map(p=>p.join(' ')).join('L')+'L'+dn.reverse().map(p=>p.join(' ')).join('L')+'Z';up=[];dn=[]};
    let prev=null;for(const b of buckets){const hi=cfg.band.hi(b),lo=cfg.band.lo(b);if(hi==null||lo==null||(prev!=null&&b.t-prev>bw*1.01))flush();if(hi!=null&&lo!=null){const px=x(b.t+bw/2).toFixed(1);up.push([px,y(hi).toFixed(1)]);dn.push([px,y(lo).toFixed(1)])}prev=hi==null?null:b.t}flush();return d};
  // availability strip with explicit gray for unobserved time
  let stripSvg=`<rect class="s-unknown" x="${L}" y="${TOP+PH+SG}" width="${W-L-R}" height="${SH}" rx="2"/>`;
  for(const b of buckets){const s=cfg.strip?cfg.strip(b):b.state;if(!s||s==='unknown')continue;const x0=x(b.t),x1=Math.min(x(Math.min(to,b.t+bw)),W-R);
    const w=Math.max(s==='up'||s==='paused'?x1-x0:2,x1-x0);stripSvg+=`<rect class="s-${s}" x="${x0.toFixed(1)}" y="${TOP+PH+SG}" width="${w.toFixed(1)}" height="${SH}"/>`}
  // event bands and markers
  let evSvg='';
  for(const e of cfg.events||[]){const s=Math.max(from,e.start_ms),en=Math.min(to,e.end_ms??cfg.now??to);if(en<from||s>to)continue;
    const k=key(e),sel=[].concat(cfg.selected||[]).includes(k),x0=x(s),x1=Math.max(x0+2,x(en));
    evSvg+=`<rect class="ev ev-${e.kind}${sel?' sel':''}" x="${x0.toFixed(1)}" y="${TOP}" width="${(x1-x0).toFixed(1)}" height="${PH}"/>`;
    if(e.start_ms>=from)evSvg+=`<path class="evm ev-${e.kind}${sel?' sel':''}" d="M${x0.toFixed(1)} ${TOP-1}v${PH+1}"/>`}
  const yt=[0,top/2,top].map(v=>`<g class="yt"><path d="M${L} ${y(v).toFixed(1)}H${W-R}"/><text x="${L-6}" y="${(y(v)+4).toFixed(1)}">${esc(fmt(v))}</text></g>`).join('');
  const xt=ticks(from,to,W-L-R).map(([t,l])=>`<text x="${x(t).toFixed(1)}" y="${H2-5}">${esc(l)}</text>`).join('');
  const gid='tg'+(st.gid||(st.gid=++GID));
  const defs=`<defs>${cfg.series.filter(s=>s.area).map((s,k)=>`<linearGradient id="${gid}${k}" x1="0" x2="0" y1="0" y2="1"><stop offset="0" class="gs0 ${s.cls}"/><stop offset="1" class="gs1 ${s.cls}"/></linearGradient>`).join('')}</defs>`;
  let ai=0;
  // A value with no neighbour has no line; it is shown as a point.
  const alone=s=>runs(s.get).filter(r=>r.length===1).map(r=>`<circle class="pt ${s.cls}" cx="${r[0][0].toFixed(1)}" cy="${r[0][1].toFixed(1)}" r="1.8"/>`).join('');
  const lines=cfg.series.map(s=>(s.area?`<path class="ar ${s.cls}" fill="url(#${gid}${ai++})" d="${area(s.get)}"/>`:'')+`<path class="ln ${s.cls}" d="${path(s.get)}"/>`+alone(s)).join('');
  // Live endpoint: one plain dot on the newest real point when it is recent.
  let ends='';
  if(cfg.live&&buckets.length){const lb=buckets.at(-1);if(to-(lb.t+bw)<=bw*2)for(const s of cfg.series){const v=s.get(lb);if(v!=null)ends+=`<g class="tlend ${s.cls}" transform="translate(${x(lb.t+bw/2).toFixed(1)} ${y(v).toFixed(1)})"><circle r="3"/></g>`}}
  const band=cfg.band?`<path class="band" d="${bandPath()}"/>`:'';
  const base=cfg.base?`<path class="base" d="${path(cfg.base)}"/>`:'';
  const empty=!buckets.length?`<text class="emptyT" x="${(W+L)/2}" y="${TOP+PH/2}">${esc(cfg.emptyText||'No observations in this range')}</text>`:'';
  const label=cfg.label||'Timeline chart';
  el.classList.add('tl');
  el.innerHTML=`<svg class="tlsvg" width="${W}" height="${H2}" viewBox="0 0 ${W} ${H2}" role="img" aria-label="${esc(label)}">
    <g class="grid">${yt}</g>${evSvg}${defs}<g class="plot${cfg.reveal?' tlin':''}">${band}${base}${lines}${ends}</g>${stripSvg}<g class="xt">${xt}</g>${empty}
    <g class="cross off"><path class="cx" d="M0 ${TOP}V${TOP+PH+SG+SH}"/>${cfg.series.map(s=>`<circle class="dotc ${s.cls}" r="3.6"/>`).join('')}</g></svg>
    <div class="tltip" role="status" aria-live="${st.keyed?'polite':'off'}" hidden></div>`;
  el.tabIndex=0;el.setAttribute('aria-label',label+'. Use left and right arrow keys to inspect values.');
  st.geo={W,L,R,TOP,PH,SG,SH,x,y,span,bw};
  const svg=el.firstElementChild;
  const nearest=px=>{if(!buckets.length)return -1;const t=from+(px-L)/(W-L-R)*span-bw/2;let lo=0,hi=buckets.length-1;
    while(lo<hi){const m=(lo+hi)>>1;if(buckets[m].t<t)lo=m+1;else hi=m}if(lo>0&&Math.abs(buckets[lo-1].t-t)<Math.abs(buckets[lo].t-t))lo--;return lo};
  const show=i=>{
    const g=svg.querySelector('.cross'),tip=el.querySelector('.tltip');
    if(i<0||i==null||!buckets[i]){g.classList.add('off');tip.hidden=true;st.sel=null;return}
    const b=buckets[i],cx=x(b.t+bw/2);st.sel=b.t;
    g.classList.remove('off');g.querySelector('.cx').setAttribute('transform',`translate(${cx.toFixed(1)} 0)`);
    g.querySelectorAll('circle').forEach((c,k)=>{const v=cfg.series[k].get(b);c.style.display=v==null?'none':'';if(v!=null){c.setAttribute('cx',cx);c.setAttribute('cy',y(v))}});
    tip.innerHTML=cfg.tip?cfg.tip(b):'';tip.hidden=false;
    const tw=tip.offsetWidth,left=Math.max(0,Math.min(W-tw,cx-tw/2));tip.style.left=left+'px';
  };
  st.show=show;
  // keep the inspected point across live redraws
  if(st.sel!=null){const i=buckets.findIndex(b=>b.t===st.sel);if(i>=0)show(i);else st.sel=null}
  let down=false,sx=0,sy=0,moved=false;
  const px=e=>e.clientX-svg.getBoundingClientRect().left;
  const inStrip=e=>{const r=svg.getBoundingClientRect(),yy=e.clientY-r.top;return yy>=TOP+PH+SG-6&&yy<=TOP+PH+SG+SH+8};
  svg.onpointerdown=e=>{down=true;moved=false;sx=e.clientX;sy=e.clientY;if(e.pointerType==='mouse')show(nearest(px(e)))};
  svg.onpointermove=e=>{if(e.pointerType==='mouse'&&!st.pinned){show(nearest(px(e)));return}
    if(!down)return;if(Math.abs(e.clientX-sx)>6&&Math.abs(e.clientX-sx)>Math.abs(e.clientY-sy)){moved=true;st.pinned=true;show(nearest(px(e)))}};
  svg.onpointerup=e=>{if(!down)return;down=false;const t=from+(px(e)-L)/(W-L-R)*span;
    if(!moved){
      const hit=(cfg.events||[]).filter(ev=>t>=ev.start_ms-bw&&t<=(ev.end_ms??cfg.now??to)+bw);
      if(inStrip(e)&&hit.length&&cfg.onEvent){cfg.onEvent(pick(hit));return}
      st.pinned=e.pointerType!=='mouse';show(nearest(px(e)))}};
  svg.onpointercancel=()=>{down=false};
  svg.onpointerleave=e=>{if(e.pointerType==='mouse'&&!st.pinned)show(-1)};
  el.onkeydown=e=>{const n=buckets.length;if(!n)return;let i=st.sel==null?-1:buckets.findIndex(b=>b.t===st.sel);
    const step=e.shiftKey?10:1;
    if(e.key==='ArrowLeft')i=i<0?n-1:Math.max(0,i-step);else if(e.key==='ArrowRight')i=i<0?n-1:Math.min(n-1,i+step);
    else if(e.key==='Home')i=0;else if(e.key==='End')i=n-1;
    else if(e.key==='Escape'){st.pinned=false;show(-1);return}
    else if(e.key==='Enter'&&i>=0&&cfg.onEvent){const t=buckets[i].t;const hit=(cfg.events||[]).filter(ev=>t+bw>=ev.start_ms&&t<=(ev.end_ms??to));if(hit.length)cfg.onEvent(pick(hit));return}
    else return;
    e.preventDefault();st.keyed=true;el.querySelector('.tltip').setAttribute('aria-live','polite');st.pinned=true;show(i)};
  el.onblur=()=>{st.keyed=false};
  if(!el._outside){el._outside=true;document.addEventListener('pointerdown',e=>{if(el.isConnected&&!el.contains(e.target)&&el._tl?.pinned){el._tl.pinned=false;el._tl.show?.(-1)}})}
}
const RANK={offline:0,traffic_drop:1,panel_unreachable:2};
const pick=list=>list.slice().sort((a,b)=>(RANK[a.kind]??3)-(RANK[b.kind]??3))[0];
const key=e=>e.kind+':'+e.start_ms;
function clear(el){if(el?._tl){el._tl.pinned=false;el._tl.show?.(-1)}}
function focusTime(el,t){const st=el?._tl;if(!st?.cfg)return;const i=st.cfg.buckets.findIndex(b=>b.t+st.cfg.width>t);if(i>=0){st.pinned=true;st.show(i)}}
return {tz,setTz,hm,hms,day,wday,date,zone,when,dur,ago,mbps,pct,flag,stripFlag,spark,strip,ticks,render,key,clear,focusTime,localDayStart,esc};
})();
window.Timeline=Timeline;
