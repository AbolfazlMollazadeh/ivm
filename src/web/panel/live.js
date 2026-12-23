"use strict";
// This file replaces preview.js at build time. No sample fallback.
// Same-origin adapter contract. Map the real IVM response in normalize().
window.IVMFeed=(()=>{
 let deliver,state,ctrl,next,range=300,errors=0,stopped=false,seq=0;
 const finite=x=>Number.isFinite(x)&&x>=0?x:null;
 const cleanText=x=>typeof x==='string'?x.slice(0,90):'';
 const cleanStatus=x=>['ok','warning','down','unknown','stale'].includes(x)?x:'unknown';
 const list=x=>Array.isArray(x)?x.slice(0,64):[];
 const group=x=>list(x).map(a=>({name:cleanText(a.name),ms:finite(a.ms),online:finite(a.online),status:cleanStatus(a.status),history:list(a.history).slice(-18).map(x=>[1,0].includes(x)?x:null)}));
 function normalize(data){
   if(!data||data.range!==range||!Number.isSafeInteger(data.at)||data.at>Date.now()+30000||data.at<1||!(data.interval>=1&&data.interval<=3600&&Number.isFinite(data.interval)))throw Error('Missing snapshot or invalid clock');
   const out={at:data.at,range,interval:data.interval,host:cleanText(data.host),status:cleanStatus(data.status),server_status:cleanStatus(data.server_status),telegram:cleanStatus(data.telegram),capacity:cleanStatus(data.capacity),
   panels:group(data.panels),feeds:group(data.feeds),events:list(data.events).filter(e=>['down','recover'].includes(e.kind)&&Number.isSafeInteger(e.at)).map(e=>({name:cleanText(e.name),kind:e.kind,at:e.at})),
   history:(Array.isArray(data.history)?data.history:[]).slice(-400).map(x=>({at:finite(x.at),rx:finite(x.rx),tx:finite(x.tx)}))};
   for(const k of ['cpu','ram','ping','loss'])out[k]=list(data[k]).slice(-30).map(finite);
   for(const k of ['online','uptime','disk','alerts'])out[k]=finite(data[k]);
   if(Date.now()-out.at>Math.max(10000,out.interval*3000)){
     out.status=out.server_status=out.telegram=out.capacity='stale';
     for(const a of [...out.panels,...out.feeds])a.status='stale';
   }
   return out;
 }
 async function refresh(r=range,reset){
   if(stopped)return;
   range=r;if(reset)errors=0;clearTimeout(next);ctrl?.abort();const id=++seq;
   if(document.hidden)return;
   const ac=ctrl=new AbortController();const timeout=setTimeout(()=>ac.abort(),7000);
   try{
     const res=await fetch('api/v1/overview?range='+range,{method:'GET',mode:'same-origin',credentials:'same-origin',redirect:'error',cache:'no-store',signal:ac.signal,headers:{Accept:'application/json'}});
     if(id!==seq)return;
     if([401,403].includes(res.status)){stopped=true;state('unauth');window.dispatchEvent(new Event('ivm-session-expired'));return}
     if(res.status===429)errors=4;
     if(!res.ok||!res.headers.get('Content-Type')?.includes('application/json'))throw Error('Unavailable');
     const reader=res.body.getReader(),dec=new TextDecoder();let size=0,body='';
     while(true){let {done,value}=await reader.read();if(done)break;size+=value.length;
       if(size>524288){await reader.cancel();throw Error('Response limit')}body+=dec.decode(value,{stream:true})}
     if(id!==seq)return;
     const snapshot=normalize(JSON.parse(body+dec.decode()));errors=0;deliver(snapshot)
   }catch{if(id===seq){errors++;state('offline')}}
   finally{clearTimeout(timeout);if(id===seq&&!stopped&&!document.hidden)next=setTimeout(()=>refresh(),Math.min(30000,2000*2**Math.min(errors,4)))}
 }
 document.addEventListener('visibilitychange',()=>{if(document.hidden){seq++;clearTimeout(next);ctrl?.abort()}});
 return {init(cb,onState,seconds){deliver=cb;state=onState;refresh(seconds)},refresh};
})();
