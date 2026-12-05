// Abstract finite reference model; NOT compiler refinement or weak-memory proof.
// Two scoped workers, four cells, two ownership epochs. Physical retirement is an explicit trusted event.
// Run: node formal/ownership-lock-elision-region-v1.mjs
function verify(){
  const assert=(b,m)=>{if(!b)throw Error(m)};
  const regions=[]; for(let lo=0;lo<4;lo++)for(let hi=lo+1;hi<=4;hi++)for(const mode of ["R","W"])regions.push({lo,hi,mode});
  const conflict=(a,b)=>a.lo<b.hi&&b.lo<a.hi&&(a.mode==="W"||b.mode==="W");
  const concrete=(a,b)=>Array.from({length:4},(_,i)=>i).some(i=>a.lo<=i&&i<a.hi&&b.lo<=i&&i<b.hi&&(a.mode==="W"||b.mode==="W"));
  const exec=(mem,op)=>{const m=mem.slice();const read=[];for(let i=op.lo;i<op.hi;i++){if(op.mode==="R")read.push(m[i]);else m[i]+=op.delta;}return {m,read};};
  let pairs=0,commutations=0;
  for(const a of regions)for(const b of regions){pairs++;assert(conflict(a,b)===concrete(a,b),"interval oracle mismatch");if(!conflict(a,b)){
    for(const da of [-1,1])for(const db of [-1,1]){const aa={...a,delta:da},bb={...b,delta:db},m=[1,2,3,4];const x=exec(m,aa),y=exec(x.m,bb),p=exec(m,bb),q=exec(p.m,aa);assert(JSON.stringify([y.m,x.read,y.read])===JSON.stringify([q.m,q.read,p.read]),"noncommuting admitted operations");commutations++;}
  }}
  const initial={epoch:0,slots:[null,null]};
  const explore=(mutant)=>{const seen=new Set(),queue=[initial];let edges=0,terminal=0;for(let k=0;k<queue.length;k++){const s=queue[k],key=JSON.stringify(s);if(seen.has(key))continue;seen.add(key);
    const live=s.slots.filter(Boolean);
    if(live.some(x=>x.epoch!==s.epoch)||live.length===2&&concrete(live[0],live[1]))return {violation:true,states:seen.size,edges};
    const add=t=>{edges++;if(!seen.has(JSON.stringify(t)))queue.push(t);};
    for(let i=0;i<2;i++){const slot=s.slots[i],other=s.slots[1-i];const set=v=>{const slots=s.slots.slice();slots[i]=v;add({...s,slots});};
      if(!slot){for(const r of regions){if(other&&!(mutant==="cancel-releases"&&other.cancelled)&&mutant!=="ignore-overlap"&&conflict(r,other))continue;set({...r,epoch:s.epoch,cancelled:false});}}
      else{if(!slot.cancelled)set({...slot,cancelled:true});set(null);}
    }
    if(s.epoch===0&&(live.length===0||mutant==="handoff-live"))add({...s,epoch:1});
    if(live.length===0&&s.epoch===1)terminal++;
  }return {violation:false,states:seen.size,edges,quiescentFinalStates:terminal};};
  const safe=explore("none");assert(!safe.violation,"safe transition invariant");
  const mutations={};for(const m of ["ignore-overlap","cancel-releases","handoff-live"]){mutations[m]=explore(m);assert(mutations[m].violation,"mutation survived "+m);}
  const eligible=p=>p.local&&p.completeEffects&&p.nonEscaping&&p.noReentry&&p.validRegion&&p.physicalRetirement&&p.handoffOrdered;
  const good={local:true,completeEffects:true,nonEscaping:true,noReentry:true,validRegion:true,physicalRetirement:true,handoffOrdered:true};
  assert(eligible(good),"positive eligibility");for(const k of Object.keys(good))assert(!eligible({...good,[k]:false}),"missing evidence accepted "+k);
  return {pairs,commutations,safe,mutations,eligibilityNegativeControls:Object.keys(good).length};
}
console.log(JSON.stringify(verify(), null, 2));
