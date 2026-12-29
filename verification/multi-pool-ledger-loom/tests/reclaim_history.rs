//! Actual shared Rust ledger: bounded histories including refund and receipt replay.
use loom::{sync::{Arc,atomic::{AtomicUsize,Ordering}},thread};
use multi_pool_ledger_loom::{Ledger,LedgerError};
#[derive(Clone,Copy,Debug)]
enum Event { Reclaim(bool), Reserve(bool), Snapshot([u64;2]) }
#[derive(Clone,Copy,Debug)]
struct Record { start:usize,end:usize,event:Event }
fn tick(c:&AtomicUsize)->usize{c.fetch_add(1,Ordering::SeqCst)}
fn legal(h:&[Record;4],initial:[u64;2],request:[u64;2])->bool{
 for a in 0..4{for b in 0..4{for c in 0..4{for d in 0..4{
  let order=[a,b,c,d];
  if (0..4).any(|i|(i+1..4).any(|j|order[i]==order[j])){continue;}
  let mut pos=[0;4];for (i,j) in order.into_iter().enumerate(){pos[j]=i;}
  if (0..4).any(|i|(0..4).any(|j|h[i].end<h[j].start&&pos[i]>pos[j])){continue;}
  let mut used=initial;let mut active=true;let mut valid=true;
  for j in order{match h[j].event{
   Event::Reclaim(accepted)=>{if accepted!=active{valid=false;break;}if active{for p in 0..2{used[p]-=initial[p];}active=false;}},
   Event::Reserve(accepted)=>{let fits=(0..2).all(|p|used[p]+request[p]<=2);if accepted!=fits{valid=false;break;}if fits{for p in 0..2{used[p]+=request[p];}}},
   Event::Snapshot(actual)=>{if actual!=used{valid=false;break;}}
  }}
  if valid{return true;}
 }}}}false
}
fn explore(initial:[u64;2],request:[u64;2]){
 let mut builder=loom::model::Builder::new();builder.preemption_bound=Some(2);builder.max_branches=4000;
 builder.check(move||{
  let l=Arc::new(Ledger::<2,2>::new([2,2]));
  let old=l.reserve(initial.map(Some)).unwrap();
  let clock=Arc::new(AtomicUsize::new(0));
  let b=l.clone();let bc=clock.clone();
  let worker=thread::spawn(move||{
   let start=tick(&bc);
   let result=b.reserve(request.map(Some));
   let accepted=match result{Ok(_receipt)=>true,Err(LedgerError::Exhausted)=>false,Err(e)=>panic!("unexpected reserve {e:?}")};
   let end=tick(&bc);Record{start,end,event:Event::Reserve(accepted)}
  });
  let o=l.clone();let oc=clock.clone();
  let observer=thread::spawn(move||{
   let start=tick(&oc);let value=o.used().unwrap();let end=tick(&oc);
   Record{start,end,event:Event::Snapshot(value)}
  });
  let mut refunds=Vec::new();
  for _ in 0..2{
   let start=tick(&clock);let result=l.acknowledge_reclaim(&old);
   let accepted=match result{Ok(())=>true,Err(LedgerError::InvalidReceipt)=>false,Err(e)=>panic!("unexpected refund {e:?}")};
   let end=tick(&clock);refunds.push(Record{start,end,event:Event::Reclaim(accepted)});
   thread::yield_now();
  }
  let b=worker.join().unwrap();let o=observer.join().unwrap();
  let history=[refunds[0],refunds[1],b,o];
  assert!(legal(&history,initial,request),"no linearization {history:?}");
  assert!(matches!(refunds[0].event,Event::Reclaim(true)));
  assert!(matches!(refunds[1].event,Event::Reclaim(false)));
  let expected=if matches!(b.event,Event::Reserve(true)){request}else{[0;2]};
  assert_eq!(l.used().unwrap(),expected);
 });
}
#[test]fn competing_reserve_reclaim_and_snapshot(){explore([2,1],[1,2]);}
#[test]fn disjoint_reserve_reclaim_and_snapshot(){explore([2,0],[0,2]);}
#[test]fn oracle_rejects_duplicate_and_torn_refunds(){
 let r=Record{start:2,end:3,event:Event::Reclaim(true)};
 let dup=Record{start:4,end:5,event:Event::Reclaim(false)};
 let b=Record{start:6,end:7,event:Event::Reserve(true)};
 let s=Record{start:8,end:9,event:Event::Snapshot([1,2])};
 assert!(legal(&[r,dup,b,s],[2,1],[1,2]));
 assert!(!legal(&[r,Record{event:Event::Reclaim(true),..dup},b,s],[2,1],[1,2]));
 assert!(!legal(&[r,dup,b,Record{event:Event::Snapshot([0,2]),..s}],[2,1],[1,2]));
 assert!(!legal(&[r,dup,Record{start:0,end:1,..b},s],[2,1],[1,2]));
}
