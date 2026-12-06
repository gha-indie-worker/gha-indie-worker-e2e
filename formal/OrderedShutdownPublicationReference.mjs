// Portable bounded reference, not a runtime or memory-model refinement proof.
// Each of four logical cleanup stages publishes one terminal outcome;
// arrival order may differ from logical stage order. Zero denotes success.
function require(ok,message){if(!ok)throw Error(message);}
function permutations(xs){if(!xs.length)return [[]];return xs.flatMap((v,i)=>permutations(xs.filter((_,j)=>i!==j)).map(p=>[v,...p]));}
const order=permutations([0,1,2,3]);
const eq=(a,b)=>JSON.stringify(a)===JSON.stringify(b);
function oracle(values){
  const failures=values.flatMap((id,stage)=>id===0?[]:[{id,stage}]);
  const primary=failures[0]?.id??0;
  return {primary,suppressed:failures.slice(1).filter(x=>x.id!==primary).map(x=>x.id),stages:failures.map(x=>x.stage),quarantine:failures.length>0};
}
function observe(values,schedule,mode=""){
  const slots=Array(4).fill(null),arrivals=[];
  let early=false;
  for(let k=0;k<schedule.length;k++){
    const stage=schedule[k],id=values[stage];
    require(slots[stage]===null,"duplicate terminal outcome");
    slots[stage]=id;arrivals.push(stage);
    if(mode==="early"&&id!==0&&k<3){early=true;break;}
  }
  if(slots.some(x=>x===null))return {pending:!early};
  const stages=(mode==="arrivalOrder"?arrivals:[0,1,2,3]).filter(i=>slots[i]!==0);
  const primary=slots[stages[0]]??0;
  const suppressed=stages.slice(1).filter(i=>mode==="selfSuppress"||slots[i]!==primary).map(i=>slots[i]);
  return {primary,suppressed,stages,quarantine:stages.length>0};
}
function publish(slots,index,outcome){
  if(!Number.isInteger(index)||index<0||index>=slots.length||!Number.isInteger(outcome)||outcome<0||outcome>3)return false;
  if(slots[index]!==null)return false;
  slots[index]=outcome;return true;
}
let vectors=0,schedules=0,prefixes=0,duplicateRejections=0,invalidRejections=0;
const mutants={arrivalOrder:0,early:0,selfSuppress:0};
for(let n=0;n<256;n++){
  const values=Array.from({length:4},(_,i)=>(n>>(2*i))&3),expected=oracle(values);vectors++;
  for(const schedule of order){
    require(eq(observe(values,schedule),expected),"final logical order mismatch");schedules++;
    for(let k=0;k<4;k++){require(eq(observe(values,schedule.slice(0,k)),{pending:true}),"premature completion");prefixes++;}
    for(const mutant of Object.keys(mutants))if(!eq(observe(values,schedule,mutant),expected))mutants[mutant]++;
    const slots=Array(4).fill(null);
    for(const stage of schedule){
      require(publish(slots,stage,values[stage]),"first publication rejected");
      const before=slots.slice();
      for(let outcome=0;outcome<4;outcome++){
        require(!publish(slots,stage,outcome)&&eq(slots,before),"duplicate mutated state");
        duplicateRejections++;
      }
    }
    for(const [i,v] of [[-1,0],[4,0],[0,-1],[0,4],[0,0.5],[0.5,0]]){
      const before=slots.slice();require(!publish(slots,i,v)&&eq(slots,before),"invalid publication changed state");invalidRejections++;
    }
  }
}
require(vectors===256&&schedules===6144&&prefixes===24576&&duplicateRejections===98304&&invalidRejections===36864,"incomplete enumeration");
require(Object.values(mutants).every(x=>x>0),"undetected mutation");
console.log(JSON.stringify({vectors,schedules,prefixes,duplicateRejections,invalidRejections,mutants}));
