const N=600,W='lorem local page text that is long enough to wrap over several lines and make the layout engine work'.split(' ');
let h='';for(let i=0;i<N;i++){h+='<div class="card">'+(i%50===0?'<img src="img/p'+(i/50)+'.jpg?run='+run+'&i='+(q.get('i')||q.get('n'))+'" alt="">':'')+
 '<h3>Item '+i+'</h3><p>';for(let j=0;j<45;j++)h+=W[(i*7+j*3)%W.length]+' ';h+='</p><div class="c"><span>'+i+'</span><span>local</span><a href="#'+i+'">link</a></div></div>'}
document.getElementById('list').innerHTML=h;
document.getElementById('side').innerHTML=Array.from({length:300},(_,i)=>'<div class="c"><span>'+i+'</span>Side item '+i+'</div>').join('');
