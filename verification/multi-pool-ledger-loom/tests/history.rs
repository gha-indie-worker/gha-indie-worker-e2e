//! Bounded Loom refinement of actual ledger: two reserves and a concurrent snapshot.
use loom::{sync::{Arc,atomic::{AtomicUsize,Ordering}},thread};
use multi_pool_ledger_loom::Ledger;
#[derive(Clone,Copy,Debug)]
enum Event { Reserve(usize,bool), Snapshot([u64;2]) }
#[derive(Clone,Copy,Debug)]
struct Record { start:usize,end:usize,event:Event }
fn tick(c:&AtomicUsize)->usize { c.fetch_add(1,Ordering::SeqCst) }
fn linearizable(records:[Record;3],req:[[u64;2];2])->bool {
 for perm in [[0,1,2],[0,2,1],[1,0,2],[1,2,0],[2,0,1],[2,1,0]] {
  let mut pos=[0;3];for (i,&j) in perm.iter().enumerate(){pos[j]=i;}
  if (0..3).any(|a|(0..3).any(|b|records[a].end<records[b].start&&pos[a]>pos[b])){continue;}
  let mut used=[0u64;2];let mut legal=true;
  for j in perm {match records[j].event {
   Event::Reserve(i,accepted)=>{let fits=(0..2).all(|p|used[p]+req[i][p]<=2);if fits!=accepted{legal=false;break;}if fits{for p in 0..2{used[p]+=req[i][p];}}},
   Event::Snapshot(value)=>{if used!=value{legal=false;break;}}
  }}
  if legal{return true;}
 }false
}
fn explore(req:[[u64;2];2]){
 let mut builder=loom::model::Builder::new();
 builder.preemption_bound=Some(2);
 builder.max_branches=2000;
 builder.check(move||{
  let l=Arc::new(Ledger::<2,2>::new([2,2]));
  let c=Arc::new(AtomicUsize::new(0));
  let mut threads=Vec::new();
  for i in 0..2 {let l=l.clone();let c=c.clone();threads.push(thread::spawn(move||{
   let start=tick(&c);
   let result=l.reserve([Some(req[i][0]),Some(req[i][1])]);
   let accepted=match result{Ok(_r)=>true,Err(multi_pool_ledger_loom::LedgerError::Exhausted)=>false,Err(e)=>panic!("unexpected {e:?}")};
   // Dropping a receipt does not refund; this model intentionally retains debt.
   let end=tick(&c);Record{start,end,event:Event::Reserve(i,accepted)}
  }));}
  let start=tick(&c);let value=l.used().unwrap();let end=tick(&c);
  let a=threads.remove(0).join().unwrap();let b=threads.remove(0).join().unwrap();
  let history=[a,b,Record{start,end,event:Event::Snapshot(value)}];
  assert!(linearizable(history,req),"nonlinearizable {history:?}");
  let mut final_expected=[0;2];for rec in [a,b]{if let Event::Reserve(i,true)=rec.event{for p in 0..2{final_expected[p]+=req[i][p];}}}
  assert_eq!(l.used().unwrap(),final_expected);
 });
}
#[test]fn overlapping_reserve_and_snapshot(){explore([[2,1],[1,2]]);}
#[test]fn disjoint_reserve_and_snapshot(){explore([[2,0],[0,2]]);}
#[test]fn oracle_rejects_torn_and_future_snapshots(){
 let a=Record{start:0,end:1,event:Event::Reserve(0,true)};
 let b=Record{start:4,end:5,event:Event::Reserve(1,true)};
 for value in [[0,0],[2,2],[1,0]] {
  assert!(!linearizable([a,b,Record{start:2,end:3,event:Event::Snapshot(value)}],[[2,0],[0,2]]));
 }
 assert!(linearizable([a,b,Record{start:2,end:3,event:Event::Snapshot([2,0])}],[[2,0],[0,2]]));
}
