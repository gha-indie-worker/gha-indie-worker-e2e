// Shared corpus, independent trace oracle, and actual Wasm host-ledger driver.
// The public implementation is supplied as an exact external source input.
import fs from 'node:fs';
import {once} from 'node:events';
import assert from 'node:assert/strict';
const mode=process.argv[2];
const say=async s=>{if(!process.stdout.write(s+'\n'))await once(process.stdout,'drain');};
if(mode==='generate'){
  let cases=0,steps=0;
  async function emit(n,m,ops){await say([n,m,...ops].join(' '));cases++;steps+=ops.length;}
  for(let word=0;word<17**4;word++){let x=word,ops=[];for(let i=0;i<4;i++){ops.push(x%17);x=Math.floor(x/17);}await emit(2,1,ops);}
  // Cancel before claim, during the physical handler, and after every confirmation.
  for(let n=1;n<=64;n++)for(let cut=0;cut<=2*n;cut++){
    const ops=Array.from({length:2*n},(_,i)=>i%2===0?0:2);
    ops.splice(cut,0,6,12,15,8);
    ops.push(13,8,13,1,3,9);
    await emit(n,1,ops);
  }
  // Quarantine while active: retains debt and blocks sibling cleanup, even after STOP.
  for(let n=1;n<=64;n++)await emit(n,1,[0,10,2,8,1,3,9,12,13,15,16]);
  // Empty cleanup, sibling completion, incorrect receipt and duplicate receipt.
  await emit(0,0,[0,1,8,9,8,12,15]);
  await emit(2,2,[0,4,1,2,0,13,2,8,1,5,3,1,14,3,9,12]);
  console.error(JSON.stringify({cases,steps}));
}else{
  assert(['oracle','wasm'].includes(mode));
  const Actual=mode==='wasm'?(await import('../../inputs/wasm/src/actor-task-lifecycle.mjs')).ActorTaskLedger:null;
  function oracle(n,m){
    const slots=[n,m].map(left=>({left,stage:left?'cleanup-ready':'done',cancel:false,active:null}));
    const last=[null,null],first=[null,null];
    const stop=()=>{for(const x of slots)if(x.stage!=='-')x.cancel=true;};
    function run(op){
      let i=op%2,s=slots[i],r='deny';
      if(op===12){stop();return 'ok';}
      if(op===13||op===14){i=op-13;s=slots[i];op=2+i;if(first[i]!==null&&s.stage==='cleaning'&&s.active===first[i]){s.left--;s.active=null;s.stage=s.left?'cleanup-ready':'done';return 'ok';}return 'deny';}
      if(op===15||op===16)return 'deny';
      if(s.stage==='-')return r;
      if(op<2&&s.stage==='cleanup-ready'&&!slots.some(x=>x.stage==='cleaning'||x.stage==='quarantined')){
        const ordinal=s.left-1;s.active={i,ordinal};last[i]=s.active;if(first[i]===null)first[i]=s.active;s.stage='cleaning';return 'o'+ordinal;
      }
      if(op===2||op===3||op===4||op===5){
        const ticket=last[op<4?i:1-i];
        if(s.stage==='cleaning'&&ticket===s.active){s.left--;s.active=null;s.stage=s.left?'cleanup-ready':'done';return 'ok';}
      }
      if(op===6||op===7){s.cancel=true;return 'ok';}
      if((op===8||op===9)&&s.stage==='done'){s.stage='-';return 'ok';}
      if((op===10||op===11)&&s.stage==='cleaning'&&last[i]===s.active){stop();s.active=null;s.stage='quarantined';return 'ok';}
      return r;
    }
    return {run,snapshot:()=>{const live=slots.filter(s=>s.stage!=='-').length;return [...slots.flatMap(s=>[s.stage,s.stage==='-'?'-':Number(s.cancel)]),live,Number(live===0)];}};
  }
  function actual(n,m){
    const l=new Actual({capacity:2}),ids=[l.admit(),l.admit()],last=[null,null],first=[null,null],live=[true,true];
    for(const [i,count] of [n,m].entries()){l.startOrResume(ids[i]);for(let j=0;j<count;j++)l.commitCleanup(ids[i],j);l.completeTurn(ids[i]);}
    function run(op){const i=op%2,id=ids[i];try{
      switch(op){
        case 0:case 1:{const t=l.claimCleanup(id);last[i]=t;if(first[i]===null)first[i]=t;return 'o'+t.ordinal;}
        case 2:case 3:if(last[i]===null)return 'deny';l.confirmCleanupTurnReturned(id,last[i]);break;
        case 4:case 5:if(last[1-i]===null)return 'deny';l.confirmCleanupTurnReturned(id,last[1-i]);break;
        case 6:case 7:l.requestCancel(id);break;
        case 8:case 9:l.retire(id);live[i]=false;break;
        case 10:case 11:if(last[i]===null)return 'deny';l.quarantineCleanupTurn(id,last[i]);break;
        case 12:l.stop();break;
        case 13:case 14:{const j=op-13;if(first[j]===null)return 'deny';l.confirmCleanupTurnReturned(ids[j],first[j]);break;}
        case 15:case 16:l.startOrResume(ids[op-15]);break;
        default:throw new TypeError('bad corpus opcode');
      }
      return 'ok';
    }catch(e){if(!(e instanceof Error)||e instanceof TypeError||e instanceof RangeError)throw e;return 'deny';}}
    return {run,snapshot:()=>[...ids.flatMap((id,i)=>live[i]?[l.stage(id),Number(l.isCancellationRequested(id))]:['-','-']),l.outstanding,Number(l.isQuiescent())]};
  }
  const rows=fs.readFileSync(0,'utf8').trimEnd().split('\n');
  let steps=0;
  for(let c=0;c<rows.length;c++){
    const [n,m,...ops]=rows[c].split(' ').map(Number);
    assert(Number.isInteger(n)&&n>=0&&n<=64&&Number.isInteger(m)&&m>=0&&m<=64);
    const l=(mode==='oracle'?oracle:actual)(n,m);
    for(let i=0;i<ops.length;i++){const op=ops[i];assert(Number.isInteger(op)&&op>=0&&op<=16);await say([c,i,op,l.run(op),...l.snapshot()].join(':'));steps++;}
  }
  console.error(JSON.stringify({mode,cases:rows.length,steps}));
}
