//! Trusted host-only trace adapter for actual scoped native backing and admission.
//! Rust uses its state admission Gate; Cranelift uses its continuation Fence.
//! Only serial admitted turns are modeled; this is not compiler or scheduler wiring.
use std::alloc::{GlobalAlloc,Layout,System};
use std::cell::Cell;
#[allow(dead_code)]
#[path="../src/multi_pool_reservation_ledger_v1.rs"]
mod multi_pool_reservation_ledger_v1;
#[allow(dead_code)]
#[path="../src/multi_pool_scoped_allocation_v1.rs"]
mod multi_pool_scoped_allocation_v1;
use multi_pool_reservation_ledger_v1::Ledger;
use multi_pool_scoped_allocation_v1::{ScopedAllocation,AllocationError};
#[cfg(backend_rs)]
#[allow(dead_code)]
#[path="../src/state_admission.rs"]
mod state_admission;
#[cfg(backend_cranelift)]
#[allow(dead_code)]
#[path="../src/select_continuation_fence.rs"]
mod select_continuation_fence;

type L=Ledger<2,3>;
const CHARGE:[u64;2]=[4,3];
const FULL:[u64;2]=[u64::MAX;2];
const PEER:[u64;2]=[u64::MAX-4,u64::MAX-3];
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
enum Observation { None, Reserve, Alloc(usize), Fail, Denied, Free(usize) }
#[derive(Clone,Copy)]
struct Probe {
    ledger:*const L, fail:usize, attempts:usize, events:[Observation;12], count:usize, bad:bool,
}
const OFF:Probe=Probe{ledger:std::ptr::null(),fail:0,attempts:0,events:[Observation::None;12],count:0,bad:false};
impl Probe {
    fn event(&mut self,e:Observation){
        if self.count==self.events.len(){self.bad=true;return;}
        self.events[self.count]=e;self.count+=1;
    }
    // The guard borrows the ledger across each synchronous observed allocator interval.
    fn charged(&mut self) {
        if !self.ledger.is_null() { self.bad |= unsafe{(&*self.ledger).used()!=Ok(FULL)}; }
    }
    fn part(&mut self,n:usize)->usize {
        match n {4=>0,3=>1,_=>{self.bad=true;2}}
    }
    fn peer_denied(&mut self){
        // The actual scope must retain both resource pools even within deallocation.
        let l=unsafe{&*self.ledger};
        let denied0=l.reserve([Some(1),None]).is_err();
        let denied1=l.reserve([None,Some(1)]).is_err();
        self.bad |= !denied0 || !denied1;
        self.event(Observation::Denied);
    }
}
thread_local!{static PROBE:Cell<Probe>=const{Cell::new(OFF)};}
struct Allocator;
#[global_allocator] static ALLOCATOR:Allocator=Allocator;
fn before(l:Layout)->bool {
    PROBE.try_with(|c|{
        let mut p=c.get();if p.ledger.is_null(){return false;}
        p.charged();
        if p.attempts==0{p.event(Observation::Reserve);}
        p.attempts+=1;
        let part=p.part(l.size());
        p.bad|=part+1!=p.attempts;
        let fail=p.attempts==p.fail;
        if fail{p.event(Observation::Fail);}
        c.set(p);fail
    }).unwrap_or(false)
}
fn after(ptr:*mut u8,l:Layout){
    let _=PROBE.try_with(|c|{
        let mut p=c.get();if p.ledger.is_null(){return;}
        if ptr.is_null(){p.bad=true;}else{let i=p.part(l.size());p.event(Observation::Alloc(i));}
        c.set(p);
    });
}
unsafe impl GlobalAlloc for Allocator {
    unsafe fn alloc(&self,l:Layout)->*mut u8 {
        if before(l){return std::ptr::null_mut();}
        let ptr=unsafe{System.alloc(l)};after(ptr,l);ptr
    }
    unsafe fn alloc_zeroed(&self,l:Layout)->*mut u8{
        if before(l){return std::ptr::null_mut();}
        let ptr=unsafe{System.alloc_zeroed(l)};after(ptr,l);ptr
    }
    unsafe fn dealloc(&self,ptr:*mut u8,l:Layout){
        let _=PROBE.try_with(|c|{
            let mut p=c.get();if p.ledger.is_null(){return;}
            p.charged();p.peer_denied();c.set(p);
        });
        unsafe{System.dealloc(ptr,l)};
        let _=PROBE.try_with(|c|{
            let mut p=c.get();if p.ledger.is_null(){return;}
            p.charged();let i=p.part(l.size());p.event(Observation::Free(i));c.set(p);
        });
    }
}
struct Armed<'a>(std::marker::PhantomData<&'a L>);
impl<'a> Armed<'a>{
    fn start(l:&'a L,fail:usize)->Self{
        PROBE.with(|c|{assert!(c.get().ledger.is_null());c.set(Probe{ledger:l,fail,..OFF});});
        Self(std::marker::PhantomData)
    }
    fn stop(self)->Probe{PROBE.with(|c|c.replace(OFF))}
}
impl Drop for Armed<'_>{fn drop(&mut self){PROBE.with(|c|c.set(OFF));}}

#[cfg(backend_rs)]
mod admission {
    use super::state_admission::{Admission,Error,Gate,Mode,Ticket};
    pub struct TurnGate(Gate<1>);
    pub type Token=Ticket;
    impl TurnGate {
        pub fn new()->Self{Self(Gate::with_identity(1,1,1))}
        pub fn register(&mut self,id:u64)->Token{match self.0.request(id,Mode::Write).unwrap(){Admission::Granted(t)=>t,_=>panic!("expected grant")}}
        pub fn start(&mut self,t:&Token)->bool{self.0.start(*t).is_ok()}
        pub fn check_access(&self,t:&Token){assert_eq!(self.0.authorize_access(*t,t.continuation,Mode::Write),Ok(()))}
        pub fn check_running_cancel(&mut self,t:&Token){assert_eq!(self.0.cancel(*t),Err(Error::RunningNeedsCompletion))}
        pub fn close(&mut self){self.0.begin_retire()}
        pub fn ready(&self)->bool{self.0.quiescent()}
        pub fn finish(&mut self,t:&Token){self.0.finish(*t).unwrap();assert_eq!(self.0.finish(*t),Err(Error::StaleTicket))}
        pub fn unstarted(&self)->usize{let s=self.0.snapshot();s.granted+s.queued}
    }
}
#[cfg(backend_cranelift)]
mod admission {
    use super::select_continuation_fence::{Fence,Ticket,Execution};
    pub struct TurnGate { fence:Fence, active:Option<Execution> }
    pub type Token=Ticket;
    impl TurnGate {
        pub fn new()->Self{Self{fence:Fence::new(1,1).unwrap(),active:None}}
        pub fn register(&mut self,_id:u64)->Token{self.fence.register(1).unwrap()}
        pub fn start(&mut self,t:&Token)->bool{
            if self.active.is_some(){return false;}
            self.active=self.fence.claim(t);self.active.is_some()
        }
        pub fn check_access(&self,_t:&Token){assert_eq!(self.fence.counts(),(0,1));assert_eq!(self.active.as_ref().unwrap().generation(),1)}
        pub fn check_running_cancel(&mut self,t:&Token){assert!(!t.close());assert_eq!(self.fence.counts(),(0,1))}
        pub fn close(&mut self){assert!(self.fence.close())}
        pub fn ready(&self)->bool{self.fence.retirement_ready()}
        pub fn finish(&mut self,_t:&Token){drop(self.active.take().expect("running execution"));assert_eq!(self.fence.counts(),(0,0))}
        pub fn unstarted(&self)->usize{self.fence.counts().0}
    }
}
struct Trace{events:Vec<String>}
impl Trace{
    fn event(&mut self,op:&str,extra:&str){self.for_receipt(op,"r",extra);}
    fn for_receipt(&mut self,op:&str,receipt:&str,extra:&str){
        self.events.push(format!("{{\"op\":\"{op}\",\"receipt\":\"{receipt}\"{extra}}}"));
    }
    fn observed(&mut self,p:Probe){
        assert!(!p.bad);
        for obs in &p.events[..p.count]{
            match obs{
                Observation::Reserve=>self.event("reserve",",\"actor\":\"a\",\"generation\":\"1\",\"charge\":[\"4\",\"3\"]"),
                Observation::Alloc(i)=>self.event("allocate",&format!(",\"pool\":{i},\"bytes\":\"{}\"",CHARGE[*i])),
                Observation::Fail=>{self.event("close",",\"reason\":\"rollback\"");self.event("release_begin","")},
                Observation::Free(i)=>self.event("free",&format!(",\"pool\":{i},\"bytes\":\"{}\"",CHARGE[*i])),
                Observation::Denied=>{
                    self.for_receipt("capacity_denied","probe",",\"charge\":[\"1\",\"0\"]");
                    self.for_receipt("capacity_denied","probe",",\"charge\":[\"0\",\"1\"]");
                },
                Observation::None=>panic!("missing observation"),
            }
        }
    }
    fn execution(&mut self,op:&str,epoch:u64){self.event(op,&format!(",\"epoch\":\"{epoch}\",\"carrier\":\"w1\""))}
}
fn main(){
    let mode=std::env::args().nth(1).expect("case required");
    assert!(matches!(mode.as_str(),"running"|"unstarted"|"handoff"|"fail1"|"fail2"));
    let fail=match mode.as_str(){"fail1"=>1,"fail2"=>2,_=>0};
    let l=L::new(FULL);
    let peer=l.reserve(PEER.map(Some)).unwrap();
    let mut gate=admission::TurnGate::new();
    let mut trace=Trace{events:Vec::new()};
    trace.for_receipt("reserve","peer",",\"actor\":\"peer\",\"generation\":\"18446744073709551615\",\"charge\":[\"18446744073709551611\",\"18446744073709551612\"]");
    let guard=Armed::start(&l,fail);
    let result=ScopedAllocation::new(&l,CHARGE.map(Some));
    let measured=guard.stop();
    if fail!=0 {
        assert_eq!(result.err(),Some(AllocationError::BackingUnavailable));
        assert_eq!(gate.unstarted(),0);
        let expected=if fail==1{&[Observation::Reserve,Observation::Fail][..]}
          else{&[Observation::Reserve,Observation::Alloc(0),Observation::Fail,Observation::Denied,Observation::Free(0)][..]};
        assert_eq!(&measured.events[..measured.count],expected);
        trace.observed(measured);
    }else{
        assert_eq!(&measured.events[..measured.count],&[Observation::Reserve,Observation::Alloc(0),Observation::Alloc(1)]);
        trace.observed(measured);
        let mut scope=result.unwrap();
        let first=gate.register(1);
        assert_eq!(gate.unstarted(),1);trace.event("publish","");
        if mode=="unstarted"{
            gate.close();assert!(!gate.start(&first));assert!(gate.ready());
            trace.event("close",",\"reason\":\"stop\"");
        }else{
            assert!(gate.start(&first));trace.execution("claim",1);
            gate.check_access(&first);
            scope.data_mut(0).unwrap()[0]=42;
            assert_eq!(scope.data(0).unwrap()[0],42);
            gate.check_running_cancel(&first);
            let epoch=if mode=="handoff"{
                gate.finish(&first);trace.execution("suspend",1);
                let second=gate.register(2);
                assert!(!gate.start(&first));assert!(gate.start(&second));
                trace.execution("claim",2);
                gate.check_access(&second);assert_eq!(scope.data(0).unwrap()[0],42);
                gate.close();trace.event("close",",\"reason\":\"stop\"");
                assert!(!gate.ready()&&!gate.start(&second));
                assert_eq!(l.used(),Ok(FULL));gate.finish(&second);2
            }else{
                gate.close();trace.event("close",",\"reason\":\"stop\"");
                assert!(!gate.ready()&&!gate.start(&first));
                assert_eq!(l.used(),Ok(FULL));gate.finish(&first);1
            };
            trace.execution("retire",epoch);
        }
        assert!(gate.ready());
        assert_eq!(l.used(),Ok(FULL));trace.event("release_begin","");
        let guard=Armed::start(&l,0);drop(scope);let released=guard.stop();
        assert_eq!(&released.events[..released.count],&[Observation::Denied,Observation::Free(0),Observation::Denied,Observation::Free(1)]);
        trace.observed(released);
    }
    assert_eq!(l.used(),Ok(PEER));trace.event("release_end","");trace.event("settle","");
    let probe=l.reserve(CHARGE.map(Some)).unwrap();l.acknowledge_reclaim(&probe).unwrap();
    assert_eq!(l.used(),Ok(PEER));
    trace.for_receipt("close","peer",",\"reason\":\"rollback\"");
    trace.for_receipt("release_begin","peer","");
    trace.for_receipt("release_end","peer","");
    l.acknowledge_reclaim(&peer).unwrap();trace.for_receipt("settle","peer","");
    assert_eq!(l.used(),Ok([0,0]));
    println!("{{\"version\":2,\"capacity\":[\"18446744073709551615\",\"18446744073709551615\"],\"events\":[{}]}}",trace.events.join(","));
}
