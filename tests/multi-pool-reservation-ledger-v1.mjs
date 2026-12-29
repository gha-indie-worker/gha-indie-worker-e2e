import fs from 'node:fs';
import assert from 'node:assert/strict';
import {once} from 'node:events';
import {createMultiPoolReservationLedger as make} from '../src/multi-pool-reservation-ledger-v1.mjs';
const MAX=(1n<<64n)-1n;
const req=[[null,null,null],[0n,null,null],[MAX,3n,null],[1n,0n,0n],[null,3n,null],[1n,2n,3n],[null,1n,5n]];
let cases=0,steps=0;
for(const line of fs.readFileSync(0,'utf8').trimEnd().split('\n')){
 const l=make([MAX,4n,5n]),foreign=make([MAX,4n,5n]),handles=[],ops=line.split(' ').map(Number),rows=[];
 assert(ops.length>0&&ops.length<=6);
 for(const [j,op] of ops.entries()){
  assert(Number.isInteger(op)&&op>=0&&op<20);
  let ok=false;
  if(op<7){handles[j]=l.reserve(req[op]);ok=handles[j]!==null;}
  else if(op<13)ok=l.acknowledgeReclaim(handles[op-7]);
  else if(op<19)ok=foreign.acknowledgeReclaim(handles[op-13]);
  else ok=true;
  assert.deepEqual(foreign.snapshot(),[0n,0n,0n]);rows.push([cases,j,op,Number(ok),...l.snapshot()].join(':'));
 }
 if(!process.stdout.write(rows.join('\n')+'\n'))await once(process.stdout,'drain');
 cases++;steps+=ops.length;
}
assert.equal(cases,164100);assert.equal(steps,664600);
const caps=[1n,1n];const l=make(caps);caps[0]=0n;
for(const bad of [[],[null,null],[1,0n],[-1n,0n],[MAX+1n,0n],[undefined,0n]])assert.equal(l.reserve(bad),null);
assert.deepEqual(l.snapshot(),[0n,0n]);
let nested;const r=[0n,1n];Object.defineProperty(r,0,{get(){nested=l.reserve([1n,1n]);return 1n;}});
assert.equal(l.reserve(r),null);assert(nested);assert.deepEqual(l.snapshot(),[1n,1n]);
assert(l.acknowledgeReclaim(nested));assert(!l.acknowledgeReclaim(nested));assert.deepEqual(l.snapshot(),[0n,0n]);
const bad=[0n,0n];Object.defineProperty(bad,1,{get(){throw Error('input failed');}});
assert.throws(()=>l.reserve(bad),/input failed/);assert.deepEqual(l.snapshot(),[0n,0n]);
const receipt=l.reserve([0n,0n]);assert(receipt);assert(!l.acknowledgeReclaim(Object.freeze(Object.create(null))));
const snap=l.snapshot();assert(Object.isFrozen(snap));assert.throws(()=>{snap[0]=9n;},TypeError);
assert(l.acknowledgeReclaim(receipt));
for(const [c,n] of [[[],2],[[0n],0],[Array(65).fill(0n),1],[Array(64).fill(0n),65536],[[MAX+1n],1]])assert.throws(()=>make(c,n),RangeError);
console.error('MULTIPOOL_JS_CONTROLS_PASS reentry=1 invalid=6 snapshot=1');
