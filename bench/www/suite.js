// Every test does a fixed amount of work with a fixed seed, so all browsers do exactly the same thing.
const box=document.getElementById('box');let sink=0;
const rng=s=>()=>{s=(Math.imul(s,1664525)+1013904223)|0;return(s>>>0)/4294967296};
const tests={
  js_sort_objects(){const r=rng(1),a=[];for(let i=0;i<120000;i++)a.push({k:r()*1e6|0,n:'item'+(r()*1e5|0)});
    a.sort((x,y)=>x.k-y.k||(x.n<y.n?-1:x.n>y.n?1:0));const m=new Map();for(const o of a)m.set(o.n,(m.get(o.n)||0)+o.k);sink+=m.size},
  js_numbers(){const n=200,a=new Float64Array(n*n),b=new Float64Array(n*n),c=new Float64Array(n*n),r=rng(2);
    for(let i=0;i<n*n;i++){a[i]=r();b[i]=r()}
    for(let i=0;i<n;i++)for(let k=0;k<n;k++){const v=a[i*n+k];for(let j=0;j<n;j++)c[i*n+j]+=v*b[k*n+j]}
    for(let z=0;z<6;z++)for(let i=0;i<n*n;i++)c[i]=Math.sqrt(Math.abs(Math.sin(c[i])+z));sink+=c[7]},
  js_json_text(){const r=rng(3),a=[];for(let i=0;i<15000;i++)a.push({id:i,name:'user '+(r()*1e6|0),tags:['a'+i,'b'+(i%9)],v:r()});
    for(let z=0;z<3;z++){const t=JSON.stringify(a);sink+=JSON.parse(t).length;sink+=(t.match(/user \d+5"/g)||[]).length;sink+=t.replace(/tags/g,'labels').length}},
  dom_build(){const f=document.createDocumentFragment();for(let i=0;i<6000;i++){const e=document.createElement('div');e.className='r';
      e.innerHTML='<b>Row '+i+'</b><i>Some text for row '+i+'</i><span class="d"></span>';f.appendChild(e)}
    box.replaceChildren(f);sink+=box.offsetHeight},
  dom_update(){const k=box.children;for(let z=0;z<12;z++){for(let i=z;i<k.length;i+=4){k[i].style.paddingLeft=(8+(z*i)%30)+'px';k[i].firstChild.textContent='Row '+(i*z)}
      sink+=box.offsetHeight;sink+=box.querySelectorAll('.r:nth-child(3n) i').length}},
  canvas_draw(){const c=document.createElement('canvas');c.width=1000;c.height=700;const g=c.getContext('2d',{willReadFrequently:true}),r=rng(5);
    for(let i=0;i<9000;i++){g.fillStyle='hsla('+(r()*360|0)+',70%,50%,.5)';g.beginPath();g.arc(r()*1000,r()*700,4+r()*26,0,6.283);g.fill();if(i%30===0)g.fillText('test '+i,r()*900,r()*700)}
    sink+=g.getImageData(0,0,1000,700).data[999]}
};
async function scrollTest(){
  box.id='s';box.scrollTop=0;await sleep(300);const f=[];let last=0;
  await new Promise(done=>{const step=t=>{if(last)f.push(t-last);last=t;box.scrollTop+=45;f.length<300?requestAnimationFrame(step):done()};requestAnimationFrame(step)});
  const m=median(f),s=[...f].sort((a,b)=>a-b);
  return{scroll_fps:1000/(f.reduce((a,b)=>a+b)/f.length),scroll_slow_pct:100*f.filter(x=>x>m*1.5).length/f.length,scroll_p95_ms:s[Math.floor(s.length*.95)]};
}
(async()=>{
  try{
    await sleep(1500);const out={};
    for(const[name,fn]of Object.entries(tests)){
      fn();await sleep(60);const t=[];
      for(let i=0;i<7;i++){const a=performance.now();fn();t.push(performance.now()-a);await sleep(40)}
      out[name]=median(t);
    }
    Object.assign(out,await scrollTest());out.hidden=document.hidden;
    await post('suite',out);
  }catch(e){await post('suite',{error:String(e)})}
  location.replace('article.html?mode=load&i=0&run='+run);
})();
