import assert from 'node:assert/strict';
import {createMultiPoolReservationLedger as make} from '../src/multi-pool-reservation-ledger-v1.mjs';
// Single event-loop domain. Reentry and microtask order, not shared-worker memory.
for(let round=0;round<128;round++){
 const l=make([3n,5n],1),foreign=make([3n,5n],1);
 const stale=l.reserve([1n,2n]);assert(stale);assert(l.acknowledgeReclaim(stale));
 const request=[3n,5n];let reads=0;
 Object.defineProperty(request,0,{get(){
   reads++;assert.equal(l.acknowledgeReclaim(stale),false);
   assert.deepEqual(l.snapshot(),[0n,0n]);return 3n;
 }});
 const next=l.reserve(request);assert(next);assert.equal(reads,1);
 assert.notEqual(next,stale);
 await Promise.all([
   Promise.resolve().then(()=>{assert.equal(l.acknowledgeReclaim(stale),false);assert.deepEqual(l.snapshot(),[3n,5n]);}),
   Promise.resolve().then(()=>{assert.equal(foreign.acknowledgeReclaim(next),false);assert.deepEqual(foreign.snapshot(),[0n,0n]);})
 ]);
 assert.equal(l.reserve([0n,0n]),null);
 assert.equal(l.acknowledgeReclaim(next),true);
 assert.equal(l.acknowledgeReclaim(stale),false);
 assert.deepEqual(l.snapshot(),[0n,0n]);
}
console.log('MULTIPOOL_STALE_SUCCESSOR_PASS rounds=128');
