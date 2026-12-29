// Independent BigInt oracle and shared deterministic resource histories.
import fs from 'node:fs';
import {once} from 'node:events';
import assert from 'node:assert/strict';
const MAX=(1n<<64n)-1n, cap=[MAX,4n,5n];
const requests=[[null,null,null],[0n,null,null],[MAX,3n,null],[1n,0n,0n],[null,3n,null],[1n,2n,3n],[null,1n,5n]];
const output=async s=>{if(!process.stdout.write(s+'\n'))await once(process.stdout,'drain');};
let cases=0,steps=0;
async function emit(ops){await output(ops.join(' '));cases++;steps+=ops.length;}
if(process.argv[2]==='generate'){
 for(let w=0;w<20**4;w++){let x=w,ops=[];for(let j=0;j<4;j++){ops.push(x%20);x=Math.floor(x/20);}await emit(ops);}
 let rng=0x5a7c91e3;for(let k=0;k<4096;k++){let ops=[];for(let j=0;j<6;j++){rng=(Math.imul(rng,1664525)+1013904223)>>>0;ops.push(rng%20);}await emit(ops);}
 for(const ops of [[2,6,7,1,7,10],[1,1,1,7,1,7],[2,13,7,3,10,19],[5,6,7,6,8,10]])await emit(ops);
}else{
 assert.equal(process.argv[2],'oracle');
 for(const line of fs.readFileSync(0,'utf8').trimEnd().split('\n')){
  const ops=line.split(' ').map(Number),used=[0n,0n,0n],handles=[],active=new Map();let out=[];
  assert(ops.length>0&&ops.length<=6);
  for(const [j,op] of ops.entries()){
   assert(Number.isInteger(op)&&op>=0&&op<20);let ok=false;
   if(op<7){const r=requests[op];if(r.some(x=>x!==null)&&active.size<2&&r.every((x,i)=>x===null||used[i]+x<=cap[i])){
     const charge=r.map(x=>x??0n);active.set(j,charge);handles[j]=j;for(let i=0;i<3;i++)used[i]+=charge[i];ok=true;
   }}else if(op<13){const id=handles[op-7];if(active.has(id)){const c=active.get(id);for(let i=0;i<3;i++)used[i]-=c[i];active.delete(id);ok=true;}}
   else if(op===19)ok=true; // 13..18 present a receipt to a distinct ledger.
   out.push([cases,j,op,Number(ok),...used].join(':'));
  }
  await output(out.join('\n'));cases++;steps+=ops.length;
 }
}
console.error(JSON.stringify({cases,steps}));
