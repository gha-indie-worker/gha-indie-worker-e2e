// Finite reference model only; not production ownership admission.
function verifyTransitiveCallEffects() {
  // Abstract effect bits: WRITE=1, UNKNOWN=2; zero means proved read-only.
  // Each edge is an already resolved dependency for the same formal origin.
  // This is not a compiler call-graph extractor or a proof of source completeness.
  const check=(x,msg)=>{if(!x)throw Error(msg)};
  const N=3,WRITE=1,UNKNOWN=2;
  function closure(edges,direct,reverse=false,mutant=false) {
    const summaries=direct.slice(),order=reverse?[2,1,0]:[0,1,2];
    let changed=true,updates=0;
    while(changed){
      changed=false;
      for(const caller of order){
        let next=summaries[caller];
        for(const callee of order)if(edges[caller*N+callee])
          next|=mutant?direct[callee]:summaries[callee];
        if(next!==summaries[caller]){
          check((next|summaries[caller])===next,"nonmonotone effect");
          summaries[caller]=next;updates++;changed=true;
          check(updates<=2*N,"finite update bound");
        }
      }
    }
    return {summaries,updates};
  }
  // Independent oracle: enumerate reachable call targets, then collect effects.
  function paths(edges,direct,start) {
    const visited=new Set(),todo=[start];
    while(todo.length){
      const node=todo.pop();if(visited.has(node))continue;visited.add(node);
      for(let next=0;next<N;next++)if(edges[node*N+next])todo.push(next);
    }
    let result=0;for(const node of visited)result|=direct[node];return result;
  }
  function admit(effect,mut,writable,conflict){
    return !(effect&UNKNOWN)&&(!(effect&WRITE)||(mut&&writable))&&!conflict;
  }
  let configs=0,comparisons=0,admissions=0,unknownDenials=0,writeDenials=0,maxUpdates=0,mutantWitness=null;
  for(let g=0;g<512;g++){
    const edges=Array.from({length:9},(_,i)=>Boolean(g&(1<<i)));
    for(let d=0;d<64;d++){
      const direct=[d&3,(d>>2)&3,(d>>4)&3];
      const a=closure(edges,direct),b=closure(edges,direct,true);
      maxUpdates=Math.max(maxUpdates,a.updates,b.updates);
      const bad=closure(edges,direct,false,true);
      for(let caller=0;caller<N;caller++){
        const expected=paths(edges,direct,caller);
        check(a.summaries[caller]===expected&&b.summaries[caller]===expected,"transitive closure mismatch");
        comparisons+=2;
        if(!mutantWitness&&bad.summaries[caller]!==expected)mutantWitness={g,d,caller,expected,mutant:bad.summaries[caller]};
        for(const mut of [false,true])for(const writable of [false,true])for(const conflict of [false,true]){
          const accepted=admit(a.summaries[caller],mut,writable,conflict);
          if(expected&UNKNOWN){check(!accepted,"unknown effect admitted");unknownDenials++}
          if((expected&WRITE)&&!mut){check(!accepted,"implicit exclusive authority");writeDenials++}
          if(accepted)check(!conflict&&(!(expected&WRITE)||(mut&&writable)),"unsafe abstract admission");
          admissions++;
        }
      }
      configs++;
    }
  }
  check(configs===32768&&comparisons===196608&&admissions===786432&&mutantWitness&&maxUpdates<=6,"coverage");
  return {configs,comparisons,admissions,unknownDenials,writeDenials,maxUpdates,mutantWitness,scope:"three resolved call nodes, two effect bits, independent origin and conflict census assumed"};
}
console.log(JSON.stringify(verifyTransitiveCallEffects(),null,2));
