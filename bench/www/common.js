const q=new URLSearchParams(location.search),run=q.get('run')||'none';
const sleep=ms=>new Promise(r=>setTimeout(r,ms));
const post=(name,data)=>fetch('/event?run='+run+'&name='+encodeURIComponent(name),{method:'POST',body:JSON.stringify(data||{}),cache:'no-store'});
const median=a=>{const s=[...a].sort((x,y)=>x-y),m=s.length>>1;return s.length%2?s[m]:(s[m-1]+s[m])/2};
