// White-box boundary injection into an isolated copy, not a production API.
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
import {createHash} from 'node:crypto';
const bytes=readFileSync(process.argv[2]);
const sha=createHash('sha1').update(`blob ${bytes.length}\0`).update(bytes).digest('hex');
assert.equal(sha,'fc9709b260575562d2cc9aa76faaa6a2ce977043');
const source=bytes.toString('utf8'),anchor='generations[i]=1n;';
assert.equal(source.split(anchor).length,2);
const near=source.replace(anchor,'generations[i]=MAX-1n;');
async function load(s){return (await import('data:text/javascript;base64,'+Buffer.from(s).toString('base64'))).createMultiPoolReservationLedger;}
const MAX=(1n<<64n)-1n;
function check(make){
 const a=make([MAX,2n],2),b=make([MAX,2n],2);
 const r=a.reserve([MAX,1n]);assert(r);assert.deepEqual(a.snapshot(),[MAX,1n]);
 const peer=a.reserve([0n,1n]);assert(peer);assert.deepEqual(a.snapshot(),[MAX,2n]);
 assert.equal(a.reserve([0n,0n]),null);assert.equal(b.acknowledgeReclaim(r),false);
 assert.equal(a.acknowledgeReclaim(r),true);assert.deepEqual(a.snapshot(),[0n,1n]);
 assert.equal(a.reserve([0n,0n]),null,'retired slot reused');
 assert.equal(a.acknowledgeReclaim(r),false);assert.deepEqual(a.snapshot(),[0n,1n]);
 assert.equal(a.acknowledgeReclaim(peer),true);assert.deepEqual(a.snapshot(),[0n,0n]);
 assert.equal(a.reserve([0n,0n]),null,'exhausted inventory reused');
 assert.equal(a.acknowledgeReclaim(peer),false);assert.deepEqual(b.snapshot(),[0n,0n]);
}
check(await load(near));
for(const [old,replacement] of [['||generations[s]===MAX',''],['generations[s]++;','generations[s]=1n;']]){
 assert.equal(near.split(old).length,2);const make=await load(near.replace(old,replacement));
 assert.throws(()=>check(make),/retired slot reused/);console.log('RETIREMENT_MUTANT_DETECTED',old);
}
console.log('RETIREMENT_BOUNDARY_PASS slots=2 mutations=2');
