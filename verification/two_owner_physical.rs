//! Two simultaneous execution leases over actual scoped native Vec backing.
//! Immutable borrowed slices only: no concurrent mutable actor state claim.
#[allow(dead_code)]
#[path="../src/multi_pool_reservation_ledger_v1.rs"] mod multi_pool_reservation_ledger_v1;
#[allow(dead_code)]
#[path="../src/multi_pool_scoped_allocation_v1.rs"] mod multi_pool_scoped_allocation_v1;
#[allow(dead_code)]
#[path="../src/select_continuation_fence.rs"] mod select_continuation_fence;
use multi_pool_reservation_ledger_v1::Ledger;
use multi_pool_scoped_allocation_v1::ScopedAllocation;
use select_continuation_fence::{Fence,AdmissionError};
use std::{sync::{Barrier,mpsc},thread,time::Duration};
type L=Ledger<2,3>;
const FULL:[u64;2]=[4,3];
fn denied(l:&L){
    assert_eq!(l.used(),Ok(FULL));
    assert!(l.reserve([Some(1),None]).is_err());
    assert!(l.reserve([None,Some(1)]).is_err());
}
fn run(first:usize,early:bool,unwind:bool){
    let l=L::new(FULL);
    let f=Fence::new(1,3).unwrap();
    let mut backing=ScopedAllocation::new(&l,FULL.map(Some)).unwrap();
    backing.data_mut(0).unwrap()[0]=41;
    backing.data_mut(1).unwrap()[0]=42;
    let tickets=[f.register(1).unwrap(),f.register(1).unwrap()];
    let queued=f.register(1).unwrap();
    let ready=Barrier::new(3);
    let (tx0,rx0)=mpsc::channel::<()>();
    let (tx1,rx1)=mpsc::channel::<()>();
    thread::scope(|s|{
        let worker=|i:usize,rx:mpsc::Receiver<()>|{
            let result=std::panic::catch_unwind(std::panic::AssertUnwindSafe(||{
                let lease=f.claim(&tickets[i]).unwrap();
                assert_eq!(lease.generation(),1);
                let view=backing.data(i).unwrap();
                assert_eq!(view[0],41+i as u8);
                ready.wait();
                rx.recv_timeout(Duration::from_secs(5)).unwrap();
                assert_eq!(view[0],41+i as u8);
                if unwind&&i==first{std::panic::resume_unwind(Box::new(42u8));}
                drop(lease);
            }));
            if unwind&&i==first{assert_eq!(*result.unwrap_err().downcast::<u8>().unwrap(),42);}
            else{result.unwrap();}
        };
        let w0=s.spawn(move ||worker(0,rx0));
        let w1=s.spawn(move ||worker(1,rx1));
        ready.wait();
        assert_eq!(f.counts(),(1,2));
        assert!(matches!(f.register(1),Err(AdmissionError::Capacity)));
        assert_eq!(f.advance(1),Ok(false));
        assert!(f.claim(&tickets[0]).is_none()&&f.claim(&tickets[1]).is_none());
        denied(&l);
        if early{assert!(f.close()&&!f.retirement_ready());assert!(f.claim(&queued).is_none()&&!queued.close());}
        if first==0{tx0.send(()).unwrap();w0.join().unwrap();}
        else{tx1.send(()).unwrap();w1.join().unwrap();}
        assert_eq!(f.counts().1,1);assert!(!f.retirement_ready());denied(&l);
        if !early{assert!(f.close()&&!f.retirement_ready());assert!(f.claim(&queued).is_none()&&!queued.close());}
        assert!(matches!(f.register(1),Err(AdmissionError::Closed)));
        // The remaining scoped thread is joined by thread::scope.
        if first==0{tx1.send(()).unwrap();}else{tx0.send(()).unwrap();}
    });
    assert!(f.retirement_ready());assert_eq!(f.counts(),(0,0));denied(&l);
    drop(backing);
    assert_eq!(l.used(),Ok([0,0]));
    let next=l.reserve(FULL.map(Some)).unwrap();l.acknowledge_reclaim(&next).unwrap();
    assert_eq!(l.used(),Ok([0,0]));
}
#[cfg(retire_early)]
#[allow(dead_code)]
fn impossible_early_drop(){
    let l=L::new(FULL);
    let backing=ScopedAllocation::new(&l,FULL.map(Some)).unwrap();
    let view=backing.data(0).unwrap();
    thread::scope(|s|{
        s.spawn(||assert_eq!(view[0],0));
        drop(backing);
    });
}
fn main(){
    let mut cases=0;
    for _ in 0..32{for i in 0..2{for early in [false,true]{for unwind in [false,true]{run(i,early,unwind);cases+=1;}}}}
    assert_eq!(cases,256);
    println!("CRANELIFT_TWO_OWNER_PHYSICAL_PASS cases=256 unwind=128");
}
