// V2 reference, trusted complete linearized traces; one serial execution context,
// one receipt per incarnation, one exact backing per positive pool, no zero-only receipt.
// Decimal strings encode uint64 without rounding. No runtime/guest or RSS theorem.
// CLI: node formal/actor-physical-lifecycle-vector-v2.mjs --self-test or JSON on stdin.
import {readFileSync} from "node:fs";
function checkVectorTrace(t) {
  const require=(b,m)=>{if(!b)throw Error(m)};
  const U=(1n<<64n)-1n;
  const exact=(x,keys)=>x&&typeof x==="object"&&!Array.isArray(x)&&Object.keys(x).length===keys.length&&keys.every(k=>Object.hasOwn(x,k));
  const id=x=>typeof x==="string"&&/^[A-Za-z0-9_-]{1,64}$/.test(x);
  const u=x=>{require(typeof x==="string"&&/^(0|[1-9][0-9]{0,19})$/.test(x),"noncanonical uint64");const n=BigInt(x);require(n<=U,"uint64 overflow");return n};
  require(exact(t,["version","capacity","events"])&&t.version===2&&Array.isArray(t.capacity)&&t.capacity.length>=1&&t.capacity.length<=64&&Array.isArray(t.events)&&t.events.length>0&&t.events.length<=100000,"invalid envelope");
  const cap=t.capacity.map(u), used=cap.map(()=>0n), receipts=new Map(), actors=new Map();
  const vector=x=>{require(Array.isArray(x)&&x.length===cap.length,"vector width");return x.map(u)};
  const schema={reserve:["actor","generation","charge"],allocate:["pool","bytes"],publish:[],claim:["epoch","carrier"],suspend:["epoch","carrier"],pin:["epoch","carrier","loan"],unpin:["loan"],close:["reason"],retire:["epoch","carrier"],release_begin:[],free:["pool","bytes"],release_end:[],settle:[],capacity_denied:["charge"]};
  const zero=x=>x.every(n=>n===0n);
  for(const e of t.events){
    require(e&&Object.hasOwn(schema,e.op)&&exact(e,["op","receipt",...schema[e.op]])&&id(e.receipt),"event schema");
    if(e.op==="capacity_denied"){
      const q=vector(e.charge);require(!zero(q)&&q.some((n,i)=>n>cap[i]-used[i]),"false capacity denial");continue;
    }
    if(e.op==="reserve"){
      const g=u(e.generation),q=vector(e.charge);require(id(e.actor)&&g>0n&&!receipts.has(e.receipt)&&!zero(q),"invalid reservation");
      const old=actors.get(e.actor);require(!old||(old.settled&&g>old.g),"incarnation overlap or replay");
      require(q.every((n,i)=>n<=cap[i]-used[i]),"pool capacity exceeded");
      const r={g,q,live:cap.map(()=>0n),allocated:new Set(),pins:new Set(),issued:new Set(),epoch:0n,carrier:null,published:false,closed:false,releasing:false,released:false,settled:false};
      q.forEach((n,i)=>used[i]+=n);receipts.set(e.receipt,r);actors.set(e.actor,r);continue;
    }
    const r=receipts.get(e.receipt);require(r&&!r.settled,"unknown or settled receipt");
    const owner=()=>id(e.carrier)&&r.carrier===e.carrier&&r.epoch===u(e.epoch);
    const part=()=>{require(Number.isInteger(e.pool)&&e.pool>=0&&e.pool<cap.length,"invalid pool");const n=u(e.bytes);require(n>0n&&n===r.q[e.pool],"physical size mismatch");return n};
    switch(e.op){
      case "allocate": {const n=part();require(!r.closed&&!r.published&&!r.allocated.has(e.pool),"allocation denied");r.allocated.add(e.pool);r.live[e.pool]=n;break;}
      case "publish":require(!r.closed&&!r.published&&r.live.every((n,i)=>n===r.q[i]),"incomplete publication");r.published=true;break;
      case "claim":{const n=u(e.epoch);require(r.published&&!r.closed&&r.carrier===null&&id(e.carrier)&&r.epoch<U&&n===r.epoch+1n,"claim denied");r.carrier=e.carrier;r.epoch=n;break;}
      case "suspend":require(!r.closed&&owner(),"suspension denied");r.carrier=null;break;
      case "pin":require(!r.closed&&owner()&&id(e.loan)&&!r.issued.has(e.loan),"pin denied");r.issued.add(e.loan);r.pins.add(e.loan);break;
      case "unpin":require(r.pins.delete(e.loan),"invalid pin retirement");break;
      case "close":require(!r.closed&&["normal","stop","cancel","panic","raise","rollback"].includes(e.reason)&&(e.reason==="rollback"?!r.published:r.published),"closure denied");r.closed=true;break;
      case "retire":require(r.closed&&owner(),"execution retirement denied");r.carrier=null;break;
      case "release_begin":require(r.closed&&r.carrier===null&&r.pins.size===0&&!r.releasing&&!r.released,"release before quiescence");r.releasing=true;break;
      case "free":{const n=part();require(r.releasing&&r.live[e.pool]===n,"invalid physical free");r.live[e.pool]=0n;break;}
      case "release_end":require(r.releasing&&zero(r.live),"physical backing still owned");r.releasing=false;r.released=true;break;
      case "settle":require(r.released&&!r.releasing&&zero(r.live)&&r.carrier===null&&r.pins.size===0,"premature settlement");r.settled=true;r.q.forEach((n,i)=>used[i]-=n);break;
    }
    require(used.every((n,i)=>n>=0n&&n<=cap[i]),"accounting invariant");
  }
  require(receipts.size>0&&zero(used)&&[...receipts.values()].every(r=>r.settled),"incomplete lifecycle");
  return {receipts:receipts.size,events:t.events.length};
}
function selfTest(){
  const M="18446744073709551615",H="9007199254740992";
  const e=(op,extra={},receipt="r")=>({op,receipt,...extra});
  const res=(charge=["4","3"],generation="1",receipt="r",actor="a")=>e("reserve",{actor,generation,charge},receipt);
  const a=(pool,bytes)=>e("allocate",{pool,bytes});
  const f=(pool,bytes)=>e("free",{pool,bytes});
  const close=reason=>e("close",{reason});
  const claim=(epoch,carrier)=>e("claim",{epoch,carrier});
  const start=[res(),a(0,"4"),a(1,"3"),e("publish"),claim("1","x")];
  const end=[close("stop"),e("retire",{epoch:"1",carrier:"x"}),e("release_begin"),f(0,"4"),f(1,"3"),e("release_end"),e("settle")];
  const good=[...start,...end];
  const trace=(events,capacity=["4","3"])=>({version:2,capacity,events});
  const rollback=(q,g="1",r="r",actor="a")=>[res(q,g,r,actor),close("rollback"),e("release_begin"),e("release_end"),e("settle")].map(x=>({...x,receipt:r}));
  const positives=[trace(good),trace([...start,e("pin",{epoch:"1",carrier:"x",loan:"l"}),e("suspend",{epoch:"1",carrier:"x"}),claim("2","y"),close("cancel"),e("retire",{epoch:"2",carrier:"y"}),e("unpin",{loan:"l"}),...end.slice(2)]),trace([...good.slice(0,-1),e("capacity_denied",{charge:["1","0"]},"probe"),e("settle")]),trace(rollback([M,M],M),[M,M]),trace([...rollback([H,"0"],H),...rollback([M,"0"],M,"r2")],[M,M]),trace([res(),a(0,"4"),close("rollback"),e("release_begin"),f(0,"4"),e("release_end"),e("settle")]),trace(rollback(["0","3"]))];
  for(const t of positives)checkVectorTrace(t);
  const cases=[
    ["aggregate_overadmit",trace([res(["5","0"]),...end]),"pool capacity exceeded"],
    ["numeric_alias",trace([res([4,"3"]),...end]),"noncanonical uint64"],
    ["leading_zero",trace([res(["04","3"]),...end]),"noncanonical uint64"],
    ["overflow",trace([res(["18446744073709551616","0"]),...end],[M,M]),"uint64 overflow"],
    ["bad_width",trace([res(["4"]),...end]),"vector width"],
    ["wrong_part",trace(good.map(x=>x.op==="allocate"&&x.pool===0?{...x,bytes:"3"}:x)),"physical size mismatch"],
    ["partial_publish",trace(good.filter(x=>!(x.op==="allocate"&&x.pool===1))),"incomplete publication"],
    ["early_refund",trace([...good.slice(0,-5),e("settle"),...good.slice(-5)]),"premature settlement"],
    ["wrong_free",trace(good.map(x=>x.op==="free"&&x.pool===0?{...x,pool:1}:x)),"physical size mismatch"],
    ["missing_free",trace(good.filter(x=>!(x.op==="free"&&x.pool===1))),"physical backing still owned"],
    ["duplicate_settle",trace([...good,e("settle")]),"unknown or settled receipt"],
    ["stale_generation",trace([...rollback(["4","3"],M),...rollback(["4","3"],M,"r2")]),"incarnation overlap or replay"],
    ["false_denial",trace([e("capacity_denied",{charge:["1","0"]},"probe"),...good]),"false capacity denial"],
    ["zero_reservation",trace(rollback(["0","0"])),"invalid reservation"],
    ["extra_field",trace(good.map((x,i)=>i===0?{...x,extra:1}:x)),"event schema"],
    ["missing_retire",trace(good.filter(x=>x.op!=="retire")),"release before quiescence"],
    ["unknown_pool",trace(good.map(x=>x.op==="allocate"&&x.pool===0?{...x,pool:2}:x)),"invalid pool"],
    ["empty",trace([]),"invalid envelope"],
    ["incomplete",trace(good.slice(0,-1)),"incomplete lifecycle"],
    ["stale_claim",trace([...start,e("suspend",{epoch:"1",carrier:"x"}),claim("1","y"),...end]),"claim denied"],
  ];
  for(const [name,t,want] of cases){let error;try{checkVectorTrace(t)}catch(e){error=e.message}if(error!==want)throw Error(name+": "+error+" expected "+want)}
  const left=rollback(["4","0"],"1","a","a"),right=rollback(["0","3"],"1","b","b");
  let shuffles=0;
  function walk(i,j,t){if(i===left.length&&j===right.length){checkVectorTrace(trace(t));shuffles++;return}if(i<left.length)walk(i+1,j,[...t,left[i]]);if(j<right.length)walk(i,j+1,[...t,right[j]])}
  walk(0,0,[]);if(shuffles!==252)throw Error("census");
  return {positive:positives.length,negative:cases.length,interleavings:shuffles};
}
if(process.argv.length===3&&process.argv[2]==="--self-test")console.log(JSON.stringify(selfTest()));
else if(process.argv.length===2)console.log(JSON.stringify(checkVectorTrace(JSON.parse(readFileSync(0,"utf8")))));
else throw Error("unexpected arguments");
