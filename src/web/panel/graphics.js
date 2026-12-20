"use strict";
// Original schematic coastlines for the decorative activity globe.
const Graphics=(()=>{
const shapes=[
[-17,15,-16,26,-9,30,-5,36,9,37,11,34,19,32,25,32,32,31,34,24,39,14,44,11,51,12,48,5,42,-2,40,-10,41,-16,34,-23,34,-26,28,-33,19,-35,16,-28,12,-16,13,-8,8,2,9,5,2,6,-5,5,-11,6],
[-10,36,-9,43,-2,44,-4,48,6,52,10,55,14,54,23,55,27,60,21,65,16,56,7,58,8,63,20,70,30,71,41,66,34,68,42,69,55,67,65,68,68,73,78,72,97,77,114,73,124,73,135,72,147,72,161,69,175,69,179,65,162,60,163,58,156,51,153,59,139,54,136,47,130,41,128,35,125,34,124,40,118,38,122,31,119,23,109,20,105,19,109,12,105,9,100,14,104,2,102,2,96,16,93,20,89,22,82,16,78,7,74,14,72,21,66,25,58,25,55,27,51,28,48,30,51,25,56,25,60,22,55,17,44,12,39,21,36,29,33,31,35,36,27,37,27,42,34,42,40,43,37,46,32,45,28,44,24,40,22,36,19,41,16,44,13,45,17,40,15,37,12,42,8,44,3,43,0,39,-4,36],
[44,-15,50,-13,49,-20,45,-26,43,-24],[129,31,135,35,141,42,144,44,144,39,140,35,136,32],
[111,-6,109,1,118,7,119,0,115,-5],[95,6,103,1,106,-6,100,-3],[106,-6,114,-7,114,-9,108,-8],
[113,-22,115,-18,123,-14,131,-12,137,-15,143,-11,153,-26,149,-37,144,-39,135,-34,129,-31,116,-35],
[-6,50,-4,54,-7,57,-4,59,-2,56,1,52],[-11,51,-8,55,-6,54,-6,52],[-25,63,-23,67,-13,66,-14,64],
[-54,60,-62,65,-68,74,-54,81,-25,83,-17,77,-23,70,-42,60],
[-81,8,-74,12,-64,10,-55,5,-47,-1,-35,-6,-40,-20,-50,-29,-60,-39,-67,-55,-73,-50,-71,-30,-78,-12,-81,-4],
[-166,66,-144,70,-125,69,-113,75,-81,71,-62,61,-54,48,-64,45,-74,40,-81,26,-89,29,-96,25,-90,20,-79,9,-84,8,-104,19,-118,32,-125,49,-143,60,-161,59],
[79,10,82,9,81,5,80,6], [48,42,51,45,54,41,54,37,49,38]
];
const R=Math.PI/180, TAU=2*Math.PI;
function inside(x,y,poly){let inP=false;for(let i=0,j=poly.length-2;i<poly.length;j=i,i+=2){if((poly[i+1]>y)!=(poly[j+1]>y)&&x<(poly[j]-poly[i])*(y-poly[i+1])/(poly[j+1]-poly[i+1])+poly[i])inP=!inP}return inP}
let pts;
function earthData(){
 if(pts)return pts;pts=[];
 for(let y=-60;y<=83;y+=1.38){let cs=Math.cos(y*R);for(let x=-180;x<180;x+=1.38/cs)if(shapes.some(p=>inside(x,y,p)))pts.push([Math.sin(x*R)*cs,Math.cos(x*R)*cs,Math.sin(y*R)])}
 return pts
}
const fade=(c,x)=>c+Math.max(0,Math.min(255,Math.round(x*255))).toString(16).padStart(2,'0');
function setup(cv){
 const d=Math.min(2,window.devicePixelRatio||1),w=cv.clientWidth,h=cv.clientHeight;
 if(!w||!h)return null;
 if(cv.width!==Math.round(w*d)||cv.height!==Math.round(h*d)){cv.width=Math.round(w*d);cv.height=Math.round(h*d)}
 const g=cv.getContext('2d');g.setTransform(d,0,0,d,0,0);g.clearRect(0,0,w,h);return [g,w,h];
}
function globe(cv,t,active,rtl){
 const shape=setup(cv);if(!shape)return;const [c,w,h]=shape,compact=w<460;
 const r=Math.min(w*(compact?.4:.35),h*.86),cx=w*(compact?.53:.54),cy=h*.69,theta=R*(42+16*Math.sin(.11*t)),s=Math.sin(theta),co=Math.cos(theta),lat=24*R;
 const sl=Math.sin(lat),cl=Math.cos(lat);
 const proj=(x,y)=>{const a=x*R-theta,b=y*R,z=Math.cos(a)*Math.cos(b);return [Math.sin(a)*Math.cos(b)*r,(sl*z-cl*Math.sin(b))*r,cl*z+sl*Math.sin(b)]}
 c.save();c.translate(cx,cy);c.rotate(-.16);
 function disk(x,y,a,color){c.beginPath();c.arc(x,y,a,0,TAU);c.fillStyle=color;c.fill()}
 function glow(x,y,r,color,alpha){let gr=c.createRadialGradient(x,y,0,x,y,r);gr.addColorStop(0,fade(color,alpha));gr.addColorStop(1,fade(color,0));disk(x,y,r,gr)}
 let rad=c.createRadialGradient(0,0,r*.78,0,0,r*1.35);
 for(let [f,a] of [[0,0],[.32,.08],[.39,.24],[.45,.09],[1,0]])rad.addColorStop(f,fade('#ffb219',a));
 disk(0,0,r*1.35,rad);glow(-.68*r,-.68*r,r*.69,'#ffb30c',.19);
 for(let i=0;i<3;i++){c.beginPath();c.arc(0,0,r*(1.09+i*.105),0,TAU);c.setLineDash(i===1?[1,6]:[]);c.strokeStyle=fade('#ffbf38',i===1?.4:.13);c.stroke()}c.setLineDash([]);
 for(let k=0;k<110;k++){const a=k*2.347+t*.02,rad=r*(1.07+((k*107)%97)/74);disk(Math.sin(a)*rad,Math.cos(a)*rad,.55+k%3*.15,fade('#ffda6d',.25+.22*Math.sin(k+t)))}
 let bg=c.createRadialGradient(-r*.34,-r*.55,0,0,0,r);bg.addColorStop(0,'#37270f');bg.addColorStop(.7,'#171510');bg.addColorStop(.94,'#17130c');bg.addColorStop(1,'#54380d');disk(0,0,r,bg);c.strokeStyle='#ffcb6299';c.lineWidth=1;c.stroke();
 c.save();c.clip();c.lineWidth=.6;c.strokeStyle='#f6bc4728';
 for(let i=0;i<34;i++){c.beginPath();let line=false;for(let j=0;j<=140;j++){const [x,y,z]=i<23?proj(i*16,j*180/140-90):proj(j*360/140,(i-28)*15);
 if(z>0){if(line)c.lineTo(x,y);else c.moveTo(x,y)}line=z>0}c.stroke()}
 const ps=earthData(),sz=Math.max(.65,r*.0057);
 for(let k=0;k<ps.length;k++){let [a,b,y]=ps[k],u=a*s+b*co,z=cl*u+sl*y;if(z<=0)continue;let x=(a*co-b*s)*r,v=(sl*u-cl*y)*r;
 c.fillStyle=k%6===0?'#ffe09b':'#fdb830';c.globalAlpha=(.23+z*.55)*(k%9===1?.57:1);c.beginPath();c.arc(x,v,sz*(.67+.34*z),0,TAU);c.fill()}
 c.globalAlpha=1;c.restore();
 const start=proj(51.4,35.7);
 for(const [k,[a,b,high]] of [[-13,41,.37],[76,12,.3],[10,54,.36],[102,49,.33],[12,7,.25],[112,6,.45],[-1,27,.24],[77,58,.28]].entries()){
 const end=proj(a,b);if(end[2]<0)continue;
 let x=(start[0]+end[0])*.5,y=Math.min(start[1],end[1])-r*high;
 c.beginPath();c.moveTo(...start.slice(0,2));c.quadraticCurveTo(x,y,end[0],end[1]);c.lineWidth=compact?.79:1.04;c.strokeStyle=active?'#ffcd607f':'#9d968455';c.stroke();
 function along(u){return [0,1].map(i=>(1-u)*(1-u)*start[i]+2*(1-u)*u*(i?y:x)+u*u*end[i])}
 if(active){let u=(t*(.26+.021*k)+k*.38)%1;if(k%2===0)u=1-u;
 let pt=along(u);glow(...pt,7,'#ffd344',.9);disk(...pt,1.4,'#fff6ca')}
 glow(end[0],end[1],10,'#ffc252',.66);disk(end[0],end[1],2,'#ffdf84')
 }
 glow(start[0],start[1],24,'#ffab00',.96);disk(start[0],start[1],3.7,'#fff9d1');
 c.beginPath();c.arc(start[0],start[1],7+3*(1+Math.sin(3*t)),0,TAU);c.strokeStyle='#ffcf70aa';c.stroke();
 c.restore()
}
function plot(cv,series,colors,labels,hover,focus){
 const s=setup(cv);if(!s)return;let [c,w,h]=s;const mini=!labels;
 const left=mini?2:43,bottom=mini?h-3:h-26,top=mini?5:12,right=w-(mini?4:9);
 const vals=series.flat().filter(Number.isFinite),min=mini?Math.min(...vals,Infinity):0,max=Math.max(...vals,1);
 let lo=mini?Math.max(0,min-(max-min)*.22-.3):0;
 let step=max>600?250:max>280?100:max>140?50:max>55?20:max>24?10:max>6?5:1;
 let hi=mini?max+.32:Math.ceil(max/(step*4))*step*4;
 const y=v=>bottom-(v-lo)/(hi-lo)*(bottom-top);
 const n=series[0].length,x=i=>left+i/Math.max(1,n-1)*(right-left);
 const css=getComputedStyle(document.documentElement);const muted=css.getPropertyValue('--dim'),line=css.getPropertyValue('--line');
 if(!mini&&n){
 c.font='12px IV,sans-serif';c.fillStyle=muted;c.textBaseline='middle';c.textAlign='right';
 for(let j=0;j<5;j++){let v=hi*j/4;c.fillText(v>=10000?(v/1000).toFixed(0)+"k":String(v),left-7,y(v));c.strokeStyle=line;c.setLineDash([3,5]);c.beginPath();c.moveTo(left,y(v));c.lineTo(right,y(v));c.stroke()}c.setLineDash([]);
 let div=Math.max(2,Math.min(5,Math.floor((right-left)/(labels[0]?.length>5?81:59))));
 let prevL=null;for(let j=0;j<=div;j++){let i=Math.round(j*(n-1)/div);if(labels[i]===prevL)continue;prevL=labels[i];c.textAlign=j===0?'left':j===div?'right':'center';c.fillText(labels[i],x(i),h-7)}
 }
 if(!vals.length||!Number.isFinite(lo))return;
 for(let k=series.length-1;k>=0;k--){
 let a=series[k],col=colors[k],start=null;
 let gr=c.createLinearGradient(0,top,0,bottom);gr.addColorStop(0,fade(col,k?.18:.26));gr.addColorStop(1,fade(col,0));
 for(let i=0;i<n;i++){if(!Number.isFinite(a[i]))continue;
 if(start===null){c.beginPath();c.moveTo(x(i),y(a[i]));start=i}
 else{let mid=(x(i)+x(i-1))/2;c.bezierCurveTo(mid,y(a[i-1]),mid,y(a[i]),x(i),y(a[i]))}
 if(!Number.isFinite(a[i+1])){
 c.strokeStyle=col;c.lineWidth=mini?1.65:2.1;c.lineJoin='round';c.lineCap='round';c.stroke();
 c.lineTo(x(i),bottom);c.lineTo(x(start),bottom);c.closePath();c.fillStyle=gr;c.fill();
 if((i===n-1&&focus)||i===start){c.beginPath();c.arc(x(i),y(a[i]),mini?2.45:3.65,0,TAU);c.fillStyle=col;c.fill();if(!mini){c.beginPath();c.arc(x(i),y(a[i]),7.5,0,TAU);c.fillStyle=fade(col,.18);c.fill()}}
 start=null;
 }}}
 if(!mini&&hover!=null&&n){
 let i=Math.max(0,Math.min(n-1,Math.round((hover-left)/(right-left)*(n-1))));
 c.strokeStyle=muted;c.beginPath();c.moveTo(x(i),top);c.lineTo(x(i),bottom);c.stroke();
 let bx=Math.max(0,Math.min(w-140,x(i)+(x(i)<w*.6?8:-148)));c.fillStyle='#212226';c.beginPath();c.roundRect(bx,6,140,74,10);c.fill();c.textAlign='left';c.fillStyle='#f9f9fa';c.font='bold 12px IV,sans-serif';c.fillText(labels[i],bx+10,20);
 for(let k=0;k<2;k++){c.fillStyle=k?'#b9c9ed':'#ffce5a';let v=series[k][i];c.fillText((k?'TX   ':'RX   ')+(Number.isFinite(v)?v.toFixed(1)+' Mbps':'—'),bx+10,42+20*k)}
 }
}
return {globe,plot}
})();
