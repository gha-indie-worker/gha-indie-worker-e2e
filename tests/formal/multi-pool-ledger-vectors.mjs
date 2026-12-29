// Bounded independent receipt-map oracle; no hardware execution claim.
function explore(emit=null,mutant=0) {
 // Independent receipt-map model; test configuration: two slots, 2-bit amounts
 // and generations, caps (2,1), initial generation 1. Reset only in test replay.
 const initial={retired:[0,0],live:[null,null]};
 const key=s=>JSON.stringify(s);
 const totals=s=>[0,1].map(p=>s.live.reduce((a,r)=>a+(r?.charge[p]??0),0));
 const actions=[];
 for(let mask=0;mask<4;mask++)for(let a=0;a<4;a++)for(let b=0;b<4;b++)actions.push([1,mask,a,b,0,0]);
 for(let slot=0;slot<2;slot++)for(let gen=0;gen<4;gen++)actions.push([2,0,0,0,slot,gen]);
 actions.push([0,0,0,0,0,0]);
 function step(s,op) {
  const [kind,mask,a,b,slot,gen]=op,t=JSON.parse(key(s)),u=totals(s);
  let ok=0,issuedSlot=0,issuedGen=0;
  if(kind===1){
   const charge=[mask&1?a:0,mask&2?b:0];
   const i=s.live.findIndex((r,i)=>r===null&&(s.retired[i]<2||mutant===3));
   if(mask!==0&&i>=0&&charge[0]+u[0]<=2&&(mutant===1||charge[1]+u[1]<=1)){
    ok=1;issuedSlot=i;issuedGen=1+s.retired[i];
    t.live[i]={charge,gen:issuedGen};
   }
  }else if(kind===2){
   const r=s.live[slot];
   if(r&&(r.gen===gen||mutant===2)){ok=1;t.live[slot]=null;t.retired[slot]++;}
  }
  return {state:t,row:[...op,ok,issuedSlot,issuedGen,...totals(t)]};
 }
 const queue=[{s:initial,path:[]}],seen=new Set([key(initial)]);
 let transitions=0,admitted=0,refunded=0,denied=0,replayRows=0;
 for(let cursor=0;cursor<queue.length;cursor++){
  const {s,path}=queue[cursor];
  for(const op of actions){
   const {state:t,row}=step(s,op);transitions++;
   const u=totals(t);
   if(u[0]>2||u[1]>1||t.retired.some(x=>x>2)||t.live.some((r,i)=>r&&(r.gen!==t.retired[i]+1||r.gen>=3)))return {bad:"range/conservation/retirement",path,op};
   if(op[0]===2&&row[6]&&s.live[op[4]]?.gen!==op[5])return {bad:"stale receipt",path,op};
   if(row[6]){if(op[0]===1)admitted++;else refunded++;}else if(op[0])denied++;
   if(emit){emit([3,0,0,0,0,0,0,0,0,0,0]);for(const v of path)emit(v);emit(row);}
   replayRows+=path.length+2;
   const k=key(t);if(!seen.has(k)){seen.add(k);queue.push({s:t,path:[...path,row]});}
  }
 }
 return {states:queue.length,transitions,admitted,refunded,denied,replayRows};
}
const mode=process.argv[2];if(mode==='vectors'){const rows=[];const r=explore(row=>rows.push(row.join(' ')));process.stdout.write(rows.join('\n')+'\n');console.error(JSON.stringify(r));}else if(mode==='check'){const r=explore();const mutants=[1,2,3].map(m=>explore(null,m));if(mutants.some(x=>!x.bad))throw Error('surviving mutant');console.log(JSON.stringify({r,mutants}));}else throw Error('mode');
