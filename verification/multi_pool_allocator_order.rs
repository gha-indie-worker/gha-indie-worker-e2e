//! Test-only native allocator instrumentation of the actual scoped adapter.
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
#[path = "../src/multi_pool_reservation_ledger_v1.rs"]
mod multi_pool_reservation_ledger_v1;
#[path = "../src/multi_pool_scoped_allocation_v1.rs"]
mod multi_pool_scoped_allocation_v1;
use multi_pool_reservation_ledger_v1::Ledger;
use multi_pool_scoped_allocation_v1::{AllocationError, ScopedAllocation};

type L = Ledger<3,2>;
#[derive(Clone,Copy)]
struct Probe {
    ledger: *const L,
    expected: [u64;3],
    fail: usize,
    attempts: usize,
    allocs: usize,
    frees: usize,
    bytes: usize,
    bad: bool,
}
const OFF: Probe = Probe {
    ledger: std::ptr::null(), expected:[0;3], fail:0, attempts:0, allocs:0, frees:0, bytes:0, bad:false,
};
thread_local! { static PROBE: Cell<Probe> = const { Cell::new(OFF) }; }
struct Observed;
#[global_allocator]
static ALLOCATOR: Observed = Observed;

fn before_allocate() -> bool {
    PROBE.try_with(|c| {
        let mut p=c.get();
        if p.ledger.is_null() {return false;}
        // Pointer valid while a synchronous test scope is armed; no callback
        // escapes the current thread. Ledger uses preallocated mutex state.
        p.bad |= unsafe {(&*p.ledger).used()!=Ok(p.expected)};
        p.attempts+=1;
        let fail=p.attempts==p.fail;
        c.set(p);fail
    }).unwrap_or(false)
}
fn allocated(ptr:*mut u8,layout:Layout) {
    if ptr.is_null(){return;}
    let _=PROBE.try_with(|c| {
        let mut p=c.get();if p.ledger.is_null(){return;}
        p.allocs+=1;p.bytes+=layout.size();c.set(p);
    });
}
unsafe impl GlobalAlloc for Observed {
    unsafe fn alloc(&self,l:Layout)->*mut u8 {
        if before_allocate(){return std::ptr::null_mut();}
        let ptr=unsafe {System.alloc(l)};allocated(ptr,l);ptr
    }
    unsafe fn alloc_zeroed(&self,l:Layout)->*mut u8 {
        if before_allocate(){return std::ptr::null_mut();}
        let ptr=unsafe {System.alloc_zeroed(l)};allocated(ptr,l);ptr
    }
    unsafe fn dealloc(&self,ptr:*mut u8,l:Layout) {
        let _=PROBE.try_with(|c|{
            let mut p=c.get();if p.ledger.is_null(){return;}
            p.bad |= unsafe {(&*p.ledger).used()!=Ok(p.expected)};
            p.frees+=1;
            if let Some(n)=p.bytes.checked_sub(l.size()){p.bytes=n;}else{p.bad=true;}
            c.set(p);
        });
        unsafe {System.dealloc(ptr,l)}
    }
}

struct Armed<'a>(std::marker::PhantomData<&'a L>);
impl<'a> Armed<'a> {
    fn start(l:&'a L,expected:[u64;3],fail:usize)->Self {
        PROBE.with(|c|c.set(Probe{ledger:l,expected,fail,..OFF}));
        Self(std::marker::PhantomData)
    }
    fn stop(self)->Probe {PROBE.with(|c|c.replace(OFF))}
}
impl Drop for Armed<'_> {fn drop(&mut self){PROBE.with(|c|c.set(OFF));}}

#[test]
fn actual_allocator_observes_charge_until_last_free(){
    let mut cases=0;let mut successful=0;let mut rollbacks=0;let mut frees=0;
    for mask in 1u32..8 {for a in 1..=3u64 {for b in 1..=3u64 {for c in 1..=3u64 {for fail in 0..=3usize {
        let l=L::new([4;3]);let peer=l.reserve([Some(1);3]).unwrap();
        let ns=[a,b,c];
        let r=std::array::from_fn(|i|(mask&(1<<i)!=0).then_some(ns[i]));
        let charge=r.map(|x|x.unwrap_or(0)+1);
        let count=mask.count_ones() as usize;
        let guard=Armed::start(&l,charge,fail);
        let result=ScopedAllocation::new(&l,r);
        let outcome=match result {Ok(s)=>{drop(s);Ok(())},Err(e)=>Err(e)};
        let measured=guard.stop();
        let ok=fail==0||fail>count;
        assert_eq!(outcome,if ok{Ok(())}else{Err(AllocationError::BackingUnavailable)});
        assert!(!measured.bad);
        assert_eq!(measured.attempts,if ok{count}else{fail});
        assert_eq!(measured.allocs,if ok{count}else{fail-1});
        assert_eq!(measured.allocs,measured.frees);
        assert_eq!(measured.bytes,0);
        assert_eq!(l.used(),Ok([1;3]));
        l.acknowledge_reclaim(&peer).unwrap();
        assert_eq!(l.used(),Ok([0;3]));
        cases+=1;frees+=measured.frees;
        if ok{successful+=1}else{rollbacks+=1}
    }}}}}
    assert_eq!((cases,successful,rollbacks,frees),(756,432,324,810));
    println!("ALLOCATOR_ORDER_PASS cases={cases} success={successful} rollback={rollbacks} observed_frees={frees}");
}
