// Abstract finite-state reference, not VM/compiler execution or a concurrency proof.
// Two unequal resource weights, two concurrent tickets, two epochs, separate
// logical cancellation, quiescence and physical reclamation. Atomic operations
// and authenticated physical reclaim notifications are assumptions.
function verify() {
 const W=[1,3], MAX_EPOCH=2, fresh=e=>({epoch:e,issued:0,retired:0,charged:4,published:false,items:W.map(()=>({phase:0,id:0,cancelled:false}))});
 const actions=[{op:"publish"},{op:"restart"}];
 for(let i=0;i<2;i++){actions.push({op:"issue",i});for(let e=0;e<=3;e++)for(let id=0;id<=3;id++)for(const op of ["cancel","quiet","reclaim"])actions.push({op,i,e,id});}
 const key=s=>JSON.stringify(s);
 function step(s,a,m){
  const t=JSON.parse(key(s)), x=t.items[a.i];
  if(a.op==="restart"&&s.published&&s.epoch<MAX_EPOCH)return fresh(s.epoch+1);
  if(s.published)return t;
  if(a.op==="publish"&&(s.items.every(x=>x.phase===3)||m==="earlyPublish")){t.published=true;return t;}
  if(!x)return t;
  if(a.op==="issue"&&x.phase===0){x.phase=1;x.id=++t.issued;return t;}
  const same=(m==="ignoreEpoch"||a.e===s.epoch)&&(m==="ignoreTicket"||a.id===x.id);
  if(!same)return t;
  if(a.op==="cancel"&&x.phase===1){if(!x.cancelled&&m==="cancelRefund")t.charged-=W[a.i];x.cancelled=true;}
  if(a.op==="quiet"&&x.phase===1){x.phase=2;if(m==="quietRefund")t.charged-=W[a.i];}
  if(a.op==="reclaim"&&(x.phase===2||(m==="earlyReclaim"&&x.phase===1)||(m==="duplicateReclaim"&&x.phase===3))){x.phase=3;t.retired++;if(m!=="missingRefund")t.charged-=W[a.i];}
  return t;
 }
 function invariant(s){
  const live=s.items.filter(x=>x.phase===1||x.phase===2), retired=s.items.filter(x=>x.phase===3), ids=s.items.filter(x=>x.phase!==0).map(x=>x.id).sort((a,b)=>a-b);
  if(s.issued!==live.length+retired.length||s.retired!==retired.length||ids.some((id,i)=>id!==i+1))throw Error("ticket conservation");
  if(s.charged!==s.items.reduce((n,x,i)=>n+(x.phase===3?0:W[i]),0)||s.charged<0)throw Error("weighted resource conservation");
  if(s.published&&(s.charged!==0||live.length||s.retired!==2))throw Error("premature publication");
 }
 function explore(m){
  const start=fresh(1), q=[start], seen=new Set([key(start)]), witnesses=new Set();let edges=0;
  for(let k=0;k<q.length;k++){const s=q[k];invariant(s);for(const a of actions){
   const t=step(s,a,m);invariant(t);edges++;
   const x=s.items[a.i], matched=x&&a.e===s.epoch&&a.id===x.id;
   if(x&&["cancel","quiet","reclaim"].includes(a.op)&&!matched&&key(s)!==key(t))throw Error("stale receipt mutated state");
   if(a.op==="reclaim"&&x&&x.phase!==2&&key(s)!==key(t))throw Error("physical reclaim without quiescence or duplicate");
   if(s.epoch!==t.epoch)witnesses.add("restart");
   if(s.published)witnesses.add("publication");
   if(x?.phase===1&&a.op==="cancel"&&matched&&!s.published)witnesses.add("cancel");
   if(x?.phase===2&&a.op==="reclaim"&&matched&&!s.published)witnesses.add("reclaim");
   if(s.items.every(x=>x.phase===1))witnesses.add("two_outstanding");
   if(s.items.some(x=>x.phase===2)&&s.items.some(x=>x.phase===1))witnesses.add("mixed_phases");
   const h=key(t);if(!seen.has(h)){seen.add(h);q.push(t);}
  }}
  if(witnesses.size!==6)throw Error("missing witness");
  return {states:q.length,transitions:edges,witnesses:[...witnesses].sort()};
 }
 const baseline=explore(null), mutants={};
 for(const m of ["ignoreEpoch","ignoreTicket","cancelRefund","quietRefund","earlyReclaim","duplicateReclaim","missingRefund","earlyPublish"]){let failure;try{explore(m)}catch(e){failure=e.message}if(!failure)throw Error("surviving mutation "+m);mutants[m]=failure;}
 return {baseline,mutants};
}
const result = verify();
const expected = {"baseline":{"states":186,"transitions":18600,"witnesses":["cancel","mixed_phases","publication","reclaim","restart","two_outstanding"]},"mutants":{"ignoreEpoch":"stale receipt mutated state","ignoreTicket":"stale receipt mutated state","cancelRefund":"weighted resource conservation","quietRefund":"weighted resource conservation","earlyReclaim":"physical reclaim without quiescence or duplicate","duplicateReclaim":"ticket conservation","missingRefund":"weighted resource conservation","earlyPublish":"premature publication"}};
if (JSON.stringify(result) !== JSON.stringify(expected)) throw Error("unexpected model coverage");
console.log(JSON.stringify(result));
