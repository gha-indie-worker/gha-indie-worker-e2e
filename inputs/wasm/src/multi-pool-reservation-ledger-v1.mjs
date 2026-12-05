// Trusted host-only vector ledger. Single event-loop domain; no cross-worker
// shared-memory synchronization, guest authority, or physical-free attestation.
// Stage all input reads before inspecting or modifying the ledger: accessor
// reentry cannot invalidate a previously checked capacity or shared scratch.
const MAX=(1n<<64n)-1n;
const NativeArray=Array,NativeU64=BigUint64Array,NativeRangeError=RangeError;
const define=Object.defineProperty,freeze=Object.freeze,create=Object.create;
const safeInt=Number.isSafeInteger,isArray=Array.isArray;
const valid=x=>typeof x==='bigint'&&x>=0n&&x<=MAX;
export function createMultiPoolReservationLedger(capacities,capacity=2){
 if(!isArray(capacities)||!safeInt(capacity)||capacity<1||capacity>65536)
  throw new NativeRangeError('ledger dimensions');
 const pools=capacities.length;
 if(!safeInt(pools)||pools<1||pools>64||pools*capacity>1048576)
  throw new NativeRangeError('ledger dimensions');
 const caps=new NativeU64(pools),used=new NativeU64(pools),charges=new NativeU64(pools*capacity),generations=new NativeU64(capacity);
 const receipts=new NativeArray(capacity);
 for(let p=0;p<pools;p++){const v=capacities[p];if(!valid(v))throw new NativeRangeError('capacity');caps[p]=v;}
 for(let i=0;i<capacity;i++){define(receipts,i,{__proto__:null,value:null,writable:true});generations[i]=1n;}
 return freeze({
  reserve(request){
   if(!isArray(request)||request.length!==pools)return null;
   // Per-call staging (not shared scratch); no user callbacks after this loop.
   const debit=new NativeU64(pools);let any=false;
   for(let p=0;p<pools;p++){const v=request[p];if(v===null)continue;if(!valid(v))return null;any=true;debit[p]=v;}
   if(!any)return null;
   for(let p=0;p<pools;p++)if(debit[p]>caps[p]-used[p])return null;
   for(let s=0;s<capacity;s++){
    if(receipts[s]!==null||generations[s]===MAX)continue;
    const receipt=freeze(create(null));
    for(let p=0;p<pools;p++){charges[s*pools+p]=debit[p];used[p]+=debit[p];}
    receipts[s]=receipt;return receipt;
   }
   return null;
  },
  acknowledgeReclaim(receipt){
   if(receipt===null||typeof receipt!=='object')return false;
   for(let s=0;s<capacity;s++){
    if(receipts[s]!==receipt)continue;
    for(let p=0;p<pools;p++){const i=s*pools+p;used[p]-=charges[i];charges[i]=0n;}
    receipts[s]=null;generations[s]++;return true;
   }
   return false;
  },
  snapshot(){
   const out=new NativeArray(pools);
   for(let p=0;p<pools;p++)define(out,p,{__proto__:null,value:used[p],enumerable:true});
   return freeze(out);
  }
 });
}
