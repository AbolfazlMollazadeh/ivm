"use strict";
// Canvas line chart for live values (the historical charts use timeline.js).
const Graphics=(()=>{
const TAU=2*Math.PI;
const fade=(c,x)=>c+Math.max(0,Math.min(255,Math.round(x*255))).toString(16).padStart(2,'0');
function setup(cv){
 const d=Math.min(2,window.devicePixelRatio||1),w=cv.clientWidth,h=cv.clientHeight;
 if(!w||!h)return null;
 if(cv.width!==Math.round(w*d)||cv.height!==Math.round(h*d)){cv.width=Math.round(w*d);cv.height=Math.round(h*d)}
 const g=cv.getContext('2d');g.setTransform(d,0,0,d,0,0);g.clearRect(0,0,w,h);return [g,w,h];
}
function plot(cv,series,colors,labels,hover,focus){
 const s=setup(cv);if(!s)return;let [c,w,h]=s;const mini=!labels;
 const left=mini?2:43,bottom=mini?h-3:h-26,top=mini?5:12,right=w-(mini?4:9);
 const vals=series.flat().filter(Number.isFinite),min=mini?Math.min(...vals,Infinity):0,max=Math.max(...vals,mini?1:.05);
 let lo=mini?Math.max(0,min-(max-min)*.22-.3):0;
 // Smallest readable step whose 4 gridlines cover the peak (+10%): low traffic is not drawn flat.
 let step=[.025,.05,.1,.25,.5,1,2,5,10,20,25,50,100,250,500,1000,2500,5000,10000].find(s=>s*4>=max*1.1)||Math.ceil(max/4);
 let hi=mini?max+.32:Math.ceil(max/(step*4))*step*4;
 const y=v=>bottom-(v-lo)/(hi-lo)*(bottom-top);
 const n=series[0].length,x=i=>left+i/Math.max(1,n-1)*(right-left);
 const css=getComputedStyle(document.documentElement);const muted=css.getPropertyValue('--dim'),line=css.getPropertyValue('--line');
 if(!mini&&n){
 c.font='12px IV,sans-serif';c.fillStyle=muted;c.textBaseline='middle';c.textAlign='right';
 for(let j=0;j<5;j++){let v=hi*j/4;c.fillText(v>=10000?(v/1000).toFixed(0)+"k":String(+v.toFixed(3)),left-7,y(v));c.strokeStyle=line;c.setLineDash([3,5]);c.beginPath();c.moveTo(left,y(v));c.lineTo(right,y(v));c.stroke()}c.setLineDash([]);
 let div=Math.max(2,Math.min(5,Math.floor((right-left)/(labels[0]?.length>5?96:64))));
 let prevL=null;for(let j=0;j<=div;j++){let i=Math.round(j*(n-1)/div);if(labels[i]===prevL)continue;prevL=labels[i];c.textAlign=j===0?'left':j===div?'right':'center';c.fillText(labels[i],x(i),h-7)}
 }
 if(!vals.length||!Number.isFinite(lo))return null;let endPt=null;
 for(let k=series.length-1;k>=0;k--){
 let a=series[k],col=colors[k],start=null;
 let gr=c.createLinearGradient(0,top,0,bottom);gr.addColorStop(0,fade(col,k?.18:.26));gr.addColorStop(1,fade(col,0));
 for(let i=0;i<n;i++){if(!Number.isFinite(a[i]))continue;
 if(start===null){c.beginPath();c.moveTo(x(i),y(a[i]));start=i}
 else{let mid=(x(i)+x(i-1))/2;c.bezierCurveTo(mid,y(a[i-1]),mid,y(a[i]),x(i),y(a[i]))}
 if(!Number.isFinite(a[i+1])){
 c.strokeStyle=col;c.lineWidth=mini?1.65:2.1;c.lineJoin='round';c.lineCap='round';c.stroke();
 c.lineTo(x(i),bottom);c.lineTo(x(start),bottom);c.closePath();c.fillStyle=gr;c.fill();
 if(i===n-1&&k===0)endPt={x:x(i),y:y(a[i])};if((i===n-1&&focus)||i===start){c.beginPath();c.arc(x(i),y(a[i]),mini?2.45:3.65,0,TAU);c.fillStyle=col;c.fill();if(!mini){c.beginPath();c.arc(x(i),y(a[i]),7.5,0,TAU);c.fillStyle=fade(col,.18);c.fill()}}
 start=null;
 }}}
 if(!mini&&hover!=null&&n){
 let i=Math.max(0,Math.min(n-1,Math.round((hover-left)/(right-left)*(n-1))));
 c.strokeStyle=muted;c.beginPath();c.moveTo(x(i),top);c.lineTo(x(i),bottom);c.stroke();
 const dark=document.documentElement.dataset.mode!=='light';
 let bx=Math.max(0,Math.min(w-158,x(i)+(x(i)<w*.6?10:-168)));c.fillStyle=dark?'#1c1d22f2':'#fffffff2';c.strokeStyle=line;c.beginPath();c.roundRect(bx,6,158,76,10);c.fill();c.stroke();c.textAlign='left';c.fillStyle=dark?'#f9f9fa':'#13151a';c.font='600 12px IV,sans-serif';c.fillText(labels[i],bx+12,21);
 c.font='12px IV,sans-serif';
 for(let k=0;k<2;k++){c.fillStyle=colors[k];c.fillRect(bx+12,38+20*k,8,8);c.fillStyle=dark?'#e6e7ea':'#2a2d33';let v=series[k][i];c.fillText((k?'Upload  ':'Download  ')+(Number.isFinite(v)?v.toFixed(1)+' Mbps':'—'),bx+26,42+20*k)}
 }
 return endPt;
}
return {plot}
})();
