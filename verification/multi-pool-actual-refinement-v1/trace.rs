//! Actual multi-pool ledger adapter for Rust and Cranelift. No guest execution.
#[path = "../../inputs/rs/src/multi_pool_reservation_ledger_v1.rs"]
mod actual;
use actual::{Ledger,Receipt,LedgerError};
use std::io::{self,BufRead,Write};
type L=Ledger<3,2>;
fn main()->io::Result<()> {
 let req=[[None,None,None],[Some(0),None,None],[Some(u64::MAX),Some(3),None],[Some(1),Some(0),Some(0)],[None,Some(3),None],[Some(1),Some(2),Some(3)],[None,Some(1),Some(5)]];
 let mut out=io::BufWriter::new(io::stdout().lock());
 for (c,line) in io::stdin().lock().lines().enumerate(){
  let line=line?;let l=L::new([u64::MAX,4,5]);let foreign=L::new([u64::MAX,4,5]);
  let mut handles:[Option<Receipt<'_,3,2>>;6]=std::array::from_fn(|_|None);
  for(j,op)in line.split_whitespace().map(|s|s.parse::<usize>().expect("opcode")).enumerate(){
   assert!(j<6);
   let ok=match op{
    0..=6=>match l.reserve(req[op]){Ok(r)=>{handles[j]=Some(r);true},Err(LedgerError::EmptySelection|LedgerError::Exhausted)=>false,Err(e)=>panic!("unexpected reserve {e:?}")},
    7..=18=>{let (target,idx)=if op<13{(&l,op-7)}else{(&foreign,op-13)};
     match &handles[idx]{None=>false,Some(r)=>match target.acknowledge_reclaim(r){Ok(())=>true,Err(LedgerError::InvalidReceipt)=>false,Err(e)=>panic!("unexpected reclaim {e:?}")}}
    },
    19=>true,_=>panic!("invalid opcode")
   };
   assert_eq!(foreign.used(),Ok([0;3]));
   let [a,b,z]=l.used().expect("snapshot");
   writeln!(out,"{c}:{j}:{op}:{}:{a}:{b}:{z}",u8::from(ok))?;
  }
 }out.flush()
}
