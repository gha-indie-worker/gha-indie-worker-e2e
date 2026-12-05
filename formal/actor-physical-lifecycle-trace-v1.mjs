// Proposed v1 reference: complete trusted linearized traces, fixed scalar pool,
// one serial execution context and receipt per actor incarnation. Parts are
// abstract units, not bytes. Not a guest/runtime/allocator instrumentation proof.
// Run: node formal/actor-physical-lifecycle-trace-v1.mjs --self-test
// Or: node formal/actor-physical-lifecycle-trace-v1.mjs < trace.json (object with capacity and events).
import {readFileSync} from "node:fs";
function checkTrace(capacity, events) {
  // Reference checker for trusted, complete, linearized event traces.
  // One receipt per actor incarnation; one serial execution context.
  const receipts = new Map(), incarnations = new Map();
  let charged = 0;
  const require = (ok, message) => { if (!ok) throw new Error(message); };
  const id = v => typeof v === "string" && /^[A-Za-z0-9_-]+$/.test(v);
  const positive = v => Number.isSafeInteger(v) && v > 0;
  const fields = {
    reserve:["actor","generation","units"], allocate:["part"], publish:[],
    claim:["epoch","carrier"], suspend:["epoch","carrier"],
    pin:["epoch","carrier","loan"], unpin:["loan"],
    close:["reason"], retire:["epoch","carrier"],
    release_begin:[], free:["part"], release_end:[], settle:[]
  };
  require(positive(capacity) && Array.isArray(events), "invalid trace envelope");
  for (const e of events) {
    require(e && Object.hasOwn(fields,e.op) && id(e.receipt), "invalid event");
    const keys = ["op","receipt",...fields[e.op]];
    require(Object.keys(e).length === keys.length && keys.every(k => Object.hasOwn(e,k)), "event schema mismatch");
    if (e.op === "reserve") {
      require(!receipts.has(e.receipt) && id(e.actor) && positive(e.generation) &&
        positive(e.units) && e.units <= capacity - charged, "reservation denied");
      const prior = incarnations.get(e.actor);
      require(!prior || (prior.settled && e.generation > prior.generation), "incarnation overlap or replay");
      const r = {generation:e.generation, units:e.units, parts:new Set(), pins:new Set(),
        issued:new Set(), published:false, closed:false, running:null, epoch:0,
        releasing:false, released:false, settled:false};
      charged += e.units; receipts.set(e.receipt,r); incarnations.set(e.actor,r);
      continue;
    }
    const r = receipts.get(e.receipt);
    require(r && !r.settled, "unknown or settled receipt");
    const owner = () => r.running !== null && r.running === e.carrier && r.epoch === e.epoch;
    switch(e.op) {
      case "allocate":
        require(!r.closed && !r.published && id(e.part) && !r.parts.has(e.part) && r.parts.size < r.units, "allocation denied");
        r.parts.add(e.part); break;
      case "publish":
        require(!r.closed && !r.published && r.parts.size > 0, "publication denied");
        r.published=true; break;
      case "claim":
        require(r.published && !r.closed && r.running===null && id(e.carrier) &&
          positive(e.epoch) && e.epoch===r.epoch+1, "claim denied");
        r.running=e.carrier; r.epoch=e.epoch; break;
      case "suspend":
        require(!r.closed && owner(), "suspension denied");
        r.running=null; break;
      case "pin":
        require(!r.closed && owner() && id(e.loan) && !r.issued.has(e.loan), "pin denied");
        r.pins.add(e.loan); r.issued.add(e.loan); break;
      case "unpin":
        require(r.pins.delete(e.loan), "invalid pin retirement"); break;
      case "close":
        require(!r.closed && ["normal","stop","cancel","panic","raise","rollback"].includes(e.reason) &&
          (e.reason==="rollback" ? !r.published : r.published), "closure denied");
        r.closed=true; break;
      case "retire":
        require(r.closed && owner(), "execution retirement denied");
        r.running=null; break;
      case "release_begin":
        require(r.closed && r.running===null && r.pins.size===0 && !r.releasing && !r.released, "release before quiescence");
        r.releasing=true; break;
      case "free":
        require(r.releasing && r.parts.delete(e.part), "invalid physical free"); break;
      case "release_end":
        require(r.releasing && r.parts.size===0, "physical backing still owned");
        r.releasing=false; r.released=true; break;
      case "settle":
        require(r.released && !r.releasing && r.parts.size===0 && r.running===null && r.pins.size===0, "premature settlement");
        r.settled=true; charged-=r.units; break;
    }
    require(charged>=0 && charged<=capacity, "accounting invariant");
  }
  require(receipts.size>0 && charged===0 && [...receipts.values()].every(r=>r.settled), "incomplete lifecycle");
  return {receipts:receipts.size,events:events.length};
}
function selfTest() {
  const e=(op,extra={},receipt="r")=>({op,receipt,...extra});
  const reserve=(actor="a",generation=1,units=2,receipt="r")=>e("reserve",{actor,generation,units},receipt);
  const part=e("allocate",{part:"p"});
  const pub=e("publish");
  const claim=(epoch,carrier)=>e("claim",{epoch,carrier});
  const suspend=(epoch,carrier)=>e("suspend",{epoch,carrier});
  const retire=(epoch,carrier)=>e("retire",{epoch,carrier});
  const close=reason=>e("close",{reason});
  const begin=e("release_begin"), free=e("free",{part:"p"}), end=e("release_end"), settle=e("settle");
  const pin=e("pin",{epoch:1,carrier:"w1",loan:"io"}), unpin=e("unpin",{loan:"io"});
  const prefix=[reserve(),part,pub,claim(1,"w1"),pin,suspend(1,"w1"),claim(2,"w2")];
  const suffix=[retire(2,"w2"),unpin,begin,free,end,settle];
  const good=[...prefix,close("stop"),...suffix];
  const positives=[
    ...["normal","stop","cancel","panic","raise"].map(reason=>[...prefix,close(reason),...suffix]),
    [reserve(),part,close("rollback"),begin,free,end,settle],
    [reserve(),close("rollback"),begin,end,settle],
    [reserve(),part,pub,close("stop"),begin,free,end,settle],
    [...good,...[reserve("a",2,2,"r2"),part,pub,close("normal"),begin,free,end,settle].map(x=>({...x,receipt:"r2"}))]
  ];
  for(const t of positives) checkTrace(2,t);
  const mutations={
    empty_trace:[],
    early_refund:[...good.slice(0,-4),settle,...good.slice(-4)],
    missing_unpin:good.filter(x=>x.op!=="unpin"),
    missing_retire:good.filter(x=>x.op!=="retire"),
    missing_free:good.filter(x=>x.op!=="free"),
    stale_claim:good.map(x=>x.op==="claim"&&x.epoch===2?{...x,epoch:1}:x),
    wrong_carrier:good.map(x=>x.op==="retire"?{...x,carrier:"w1"}:x),
    duplicate_settle:[...good,settle],
    duplicate_free:[...good.slice(0,-2),free,end,settle],
    incomplete:good.slice(0,-1),
    claim_after_close:[...good.slice(0,8),claim(3,"w3"),...good.slice(8)],
    overlapping_incarnation:[reserve(),reserve("a",2,1,"r2"),...good.slice(1)],
    stale_incarnation:[...good,reserve("a",1,1,"r2")],
    peer_early_admission:[...good.slice(0,-2),reserve("b",1,1,"r2"),...good.slice(-2)],
    duplicate_unpin:[...good.slice(0,-4),unpin,...good.slice(-4)],
    duplicate_pin:[...good.slice(0,5),pin,...good.slice(5)],
    unknown_field:good.map((x,i)=>i===0?{...x,extra:1}:x),
    unknown_event:[...good,e("unrecognized")],
    release_end_early:[...good.slice(0,-3),end,free,settle]
  };
  const expected={"early_refund":"premature settlement","missing_unpin":"release before quiescence","missing_retire":"release before quiescence","missing_free":"physical backing still owned","stale_claim":"claim denied","wrong_carrier":"execution retirement denied","duplicate_settle":"unknown or settled receipt","duplicate_free":"invalid physical free","incomplete":"incomplete lifecycle","claim_after_close":"claim denied","overlapping_incarnation":"incarnation overlap or replay","stale_incarnation":"incarnation overlap or replay","peer_early_admission":"reservation denied","duplicate_unpin":"invalid pin retirement","duplicate_pin":"pin denied","unknown_field":"event schema mismatch","unknown_event":"invalid event","release_end_early":"physical backing still owned","empty_trace":"incomplete lifecycle"};
  const detected={};
  for(const [name,t] of Object.entries(mutations)) {
    try {checkTrace(name==="overlapping_incarnation"?3:2,t);}
    catch(err) {if(err.message!==expected[name])throw new Error('wrong rejection for '+name+': '+err.message);detected[name]=err.message;continue;}
    throw new Error("undetected mutation "+name);
  }
  // Exhaust every interleaving of two independent, short rollback traces.
  // Each reserves one unit; both may overlap under capacity two.
  const a=[reserve("a",1,1,"a"),part,close("rollback"),begin,free,end,settle].map(x=>({...x,receipt:"a"}));
  const b=a.map(x=>({...x,receipt:"b",...(x.op==="reserve"?{actor:"b"}:{})}));
  let interleavings=0;
  function shuffle(i,j,t) {
    if(i===a.length&&j===b.length){checkTrace(2,t);interleavings++;return;}
    if(i<a.length)shuffle(i+1,j,[...t,a[i]]);
    if(j<b.length)shuffle(i,j+1,[...t,b[j]]);
  }
  shuffle(0,0,[]);
  if(interleavings!==3432)throw new Error("interleaving coverage drift");
  return {positive:positives.length,interleavings,mutations:Object.keys(detected).length,detected};
}
if (process.argv.length === 3 && process.argv[2] === "--self-test") {
  console.log(JSON.stringify(selfTest()));
} else if (process.argv.length === 2) {
  const trace = JSON.parse(readFileSync(0,"utf8"));
  if (!trace || Object.keys(trace).length !== 2 || !Object.hasOwn(trace,"capacity") || !Object.hasOwn(trace,"events")) throw new Error("invalid envelope");
  console.log(JSON.stringify(checkTrace(trace.capacity,trace.events)));
} else throw new Error("unexpected arguments");
