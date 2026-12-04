//! Trusted host-only durable scheduling queues inside a Wasmtime tenant Store.
//! Not a guest ABI, persistent message log, distributed lease, or OS sandbox.
#![allow(dead_code)]

use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::atomic::{AtomicU64, Ordering};

// Tickets are host-local capabilities. Generations alone are insufficient:
// independent registries can allocate the same tenant generation. Never reuse
// an issuer ID, even after its queue is dropped. No cross-process authority.
static NEXT_ISSUER: AtomicU64 = AtomicU64::new(1);
fn allocate_issuer(counter: &AtomicU64) -> Result<u64, &'static str> {
    let mut current = counter.load(Ordering::Relaxed);
    loop {
        if current == 0 { return Err("queue issuer exhausted"); }
        let next = current.checked_add(1).ok_or("queue issuer exhausted")?;
        match counter.compare_exchange_weak(current, next, Ordering::Relaxed, Ordering::Relaxed) {
            Ok(_) => return Ok(current),
            Err(observed) => current = observed,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct ActorKey { id: u64, incarnation: u64 }
impl ActorKey {
    pub(crate) fn host_issued(id: u64, incarnation: u64) -> Result<Self, &'static str> {
        if id == 0 || incarnation == 0 { return Err("invalid actor identity"); }
        Ok(Self { id, incarnation })
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Ticket {
    issuer: u64, generation: u64, lock_id: u64, sequence: u64, operation_id: u64, actor: ActorKey,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Snapshot {
    pub(crate) locks: usize, pub(crate) entries: usize,
    pub(crate) bytes: usize, pub(crate) running_actors: usize,
    pub(crate) accepting: bool,
}
#[derive(Clone, Copy, Debug)]
pub(crate) struct Limits {
    pub(crate) max_locks: usize, pub(crate) max_entries: usize,
    pub(crate) max_per_lock: usize, pub(crate) max_bytes: usize,
}
impl Default for Limits {
    fn default() -> Self { Self {max_locks: 1024, max_entries: 8192,
        max_per_lock: 128, max_bytes: 16 * 1024 * 1024} }
}
#[derive(Clone)]
struct Entry { ticket: Ticket, bytes: usize, claimed: bool }
pub(crate) struct DurableLockQueues {
    issuer: u64,
    generation: u64,
    limits: Limits,
    lanes: HashMap<u64, VecDeque<Entry>>,
    operations: HashSet<u64>,
    running: HashSet<ActorKey>,
    next_seq: u64,
    entries: usize,
    bytes: usize,
    accepting: bool,
}
impl DurableLockQueues {
    pub(crate) fn new(generation: u64, limits: Limits) -> Result<Self, &'static str> {
        if generation == 0 || limits.max_locks == 0 || limits.max_entries == 0 ||
           limits.max_per_lock == 0 || limits.max_bytes == 0 {
            return Err("invalid durable queue limits");
        }
        let issuer = allocate_issuer(&NEXT_ISSUER)?;
        Ok(Self { issuer, generation, limits, lanes: HashMap::new(),
            operations: HashSet::new(), running: HashSet::new(),
            next_seq: 1, entries: 0, bytes: 0, accepting: true })
    }
    pub(crate) fn enqueue(&mut self, actor: ActorKey, lock_id: u64,
        operation_id: u64, bytes: usize) -> Result<(Ticket, bool), &'static str> {
        if lock_id == 0 || operation_id == 0 || bytes == 0 { return Err("invalid queue input"); }
        if !self.accepting { return Err("quiescing"); }
        if self.operations.contains(&operation_id) { return Err("duplicate pending operation"); }
        let existing = self.lanes.get(&lock_id);
        if self.entries >= self.limits.max_entries ||
           self.limits.max_bytes.checked_sub(self.bytes).is_none_or(|room| bytes > room) ||
           (existing.is_none() && self.lanes.len() >= self.limits.max_locks) ||
           existing.is_some_and(|lane| lane.len() >= self.limits.max_per_lock) {
            return Err("queue quota exceeded");
        }
        let next = self.next_seq.checked_add(1).ok_or("sequence exhausted")?;
        let ticket = Ticket {issuer:self.issuer,generation:self.generation,lock_id,
            sequence:self.next_seq,operation_id,actor};
        let lane = self.lanes.entry(lock_id).or_default();
        let head = lane.is_empty();
        lane.push_back(Entry {ticket, bytes, claimed:false});
        self.operations.insert(operation_id);
        self.next_seq = next;
        self.entries += 1;
        self.bytes += bytes;
        Ok((ticket,head))
    }
    fn head(&self, t: Ticket) -> Result<&Entry, &'static str> {
        if t.issuer != self.issuer || t.generation != self.generation { return Err("foreign ticket"); }
        let entry = self.lanes.get(&t.lock_id).and_then(|q|q.front())
            .ok_or("missing FIFO head")?;
        if entry.ticket != t { return Err("not FIFO head"); }
        Ok(entry)
    }
    pub(crate) fn claim(&mut self, t: Ticket) -> Result<bool, &'static str> {
        if !self.accepting { return Err("claims closed"); }
        if self.head(t)?.claimed { return Err("already claimed"); }
        if self.running.contains(&t.actor) { return Ok(false); }
        self.running.insert(t.actor);
        self.lanes.get_mut(&t.lock_id).ok_or("missing lane")?
            .front_mut().ok_or("missing head")?.claimed = true;
        Ok(true)
    }
    // Authenticate accounting before any removal or actor-lease release.
    // Corrupt bookkeeping is not an ordinary cancellation or successful drain.
    fn validate_removal(&self, entry: &Entry) -> Result<(), &'static str> {
        if self.entries == 0 || self.bytes < entry.bytes ||
            !self.operations.contains(&entry.ticket.operation_id) {
            return Err("inconsistent queue accounting");
        }
        Ok(())
    }
    fn remove_head(&mut self, t: Ticket) -> Option<Ticket> {
        let lane = self.lanes.get_mut(&t.lock_id).expect("validated head");
        let popped = lane.pop_front().expect("validated entry");
        self.operations.remove(&popped.ticket.operation_id);
        self.entries -= 1;
        self.bytes -= popped.bytes;
        let next = lane.front().map(|entry|entry.ticket);
        if lane.is_empty() { self.lanes.remove(&t.lock_id); }
        next
    }
    pub(crate) fn finish(&mut self,t:Ticket)->Result<Option<Ticket>, &'static str>{
        let entry = self.head(t)?;
        if !entry.claimed { return Err("unclaimed finish"); }
        self.validate_removal(entry)?;
        if !self.running.remove(&t.actor) { return Err("not running"); }
        Ok(self.remove_head(t))
    }
    pub(crate) fn cancel_head(&mut self,t:Ticket)->Result<Option<Ticket>, &'static str>{
        let entry = self.head(t)?;
        if entry.claimed { return Err("running head cannot cancel"); }
        self.validate_removal(entry)?;
        Ok(self.remove_head(t))
    }
    pub(crate) fn cancel_waiter(&mut self,t:Ticket)->Result<(), &'static str>{
        if t.issuer != self.issuer || t.generation != self.generation { return Err("foreign ticket"); }
        let lane=self.lanes.get(&t.lock_id).ok_or("unknown lane")?;
        let position=lane.iter().position(|entry|entry.ticket==t).ok_or("unknown ticket")?;
        if position==0 { return Err("head is not a waiter"); }
        let entry=lane.get(position).ok_or("missing waiter")?;
        if entry.claimed { return Err("claimed waiter"); }
        self.validate_removal(entry)?;
        let lane=self.lanes.get_mut(&t.lock_id).ok_or("unknown lane")?;
        let popped=lane.remove(position).ok_or("missing waiter")?;
        self.operations.remove(&popped.ticket.operation_id);
        self.entries-=1;
        self.bytes-=popped.bytes;
        Ok(())
    }
    pub(crate) fn has_actor(&self,actor:ActorKey)->bool {
        self.lanes.values().any(|lane|lane.iter().any(|entry|entry.ticket.actor==actor))
    }
    pub(crate) fn quiesce(&mut self) { self.accepting=false; }
    pub(crate) fn drained(&self)->bool {
        !self.accepting && self.entries == 0 && self.bytes == 0 &&
            self.lanes.is_empty() && self.operations.is_empty() && self.running.is_empty()
    }
    pub(crate) fn snapshot(&self)->Snapshot {
        Snapshot {locks:self.lanes.len(),entries:self.entries,bytes:self.bytes,
            running_actors:self.running.len(),accepting:self.accepting}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn actor(id:u64)->ActorKey { ActorKey::host_issued(id,1).unwrap() }
    #[test]
    fn fifo_actor_nonreentrancy_and_tenant_fencing() {
        let mut a=DurableLockQueues::new(11, Limits::default()).unwrap();
        let mut b=DurableLockQueues::new(12, Limits::default()).unwrap();
        let (t1,h1)=a.enqueue(actor(1),7,1,2).unwrap();
        let (t2,h2)=a.enqueue(actor(1),7,2,2).unwrap();
        let (t3,h3)=a.enqueue(actor(1),9,3,2).unwrap();
        let (foreign,_)=b.enqueue(actor(1),7,1,2).unwrap();
        assert!(h1 && !h2 && h3);
        assert!(a.claim(foreign).is_err());
        assert!(a.claim(t2).is_err());
        assert!(a.finish(t1).is_err());
        assert_eq!(a.claim(t1),Ok(true));
        assert_eq!(a.claim(t3),Ok(false));
        assert_eq!(a.finish(t1),Ok(Some(t2)));
        assert_eq!(a.claim(t3),Ok(true));
        assert_eq!(a.claim(t2),Ok(false));
        assert_eq!(a.finish(t3),Ok(None));
        assert_eq!(a.claim(t2),Ok(true));
        assert_eq!(a.finish(t2),Ok(None));
        assert!(a.claim(t1).is_err());
    }
    #[test]
    fn equal_generation_independent_queues_reject_every_foreign_operation() {
        let mut a = DurableLockQueues::new(1, Limits::default()).unwrap();
        let mut b = DurableLockQueues::new(1, Limits::default()).unwrap();
        let (ah, _) = a.enqueue(actor(1), 7, 1, 2).unwrap();
        let (aw, _) = a.enqueue(actor(2), 7, 2, 3).unwrap();
        let (bh, _) = b.enqueue(actor(1), 7, 1, 2).unwrap();
        let (bw, _) = b.enqueue(actor(2), 7, 2, 3).unwrap();
        assert_ne!(ah, bh);
        assert_ne!(aw, bw);
        let before = b.snapshot();
        assert!(b.claim(ah).is_err());
        assert!(b.cancel_head(ah).is_err());
        assert!(b.cancel_waiter(aw).is_err());
        assert_eq!(b.snapshot(), before);
        assert_eq!(b.claim(bh), Ok(true));
        let claimed = b.snapshot();
        assert!(b.finish(ah).is_err());
        assert_eq!(b.snapshot(), claimed);
        assert_eq!(b.finish(bh), Ok(Some(bw)));
        assert_eq!(b.cancel_head(bw), Ok(None));
        assert_eq!(a.cancel_waiter(aw), Ok(()));
        assert_eq!(a.cancel_head(ah), Ok(None));
        a.quiesce(); b.quiesce();
        assert!(a.drained() && b.drained());
        drop(a);
        let mut successor = DurableLockQueues::new(1, Limits::default()).unwrap();
        let (fresh, _) = successor.enqueue(actor(1), 7, 1, 2).unwrap();
        assert_ne!(ah, fresh);
        assert!(successor.claim(ah).is_err());
        assert_eq!(successor.cancel_head(fresh), Ok(None));
    }

    #[test]
    fn issuer_allocator_is_atomic_and_never_wraps() {
        let counter = AtomicU64::new(1);
        let issued = std::thread::scope(|scope| {
            let workers: Vec<_> = (0..8).map(|_| {
                let c = &counter;
                scope.spawn(move || (0..256).map(|_| allocate_issuer(c).unwrap()).collect::<Vec<_>>())
            }).collect();
            workers.into_iter().flat_map(|w| w.join().unwrap()).collect::<HashSet<_>>()
        });
        assert_eq!(issued.len(), 2048);
        assert_eq!(counter.load(Ordering::Relaxed), 2049);
        let exhausted = AtomicU64::new(u64::MAX - 1);
        assert_eq!(allocate_issuer(&exhausted), Ok(u64::MAX - 1));
        assert_eq!(allocate_issuer(&exhausted), Err("queue issuer exhausted"));
        assert_eq!(exhausted.load(Ordering::Relaxed), u64::MAX);
        let zero = AtomicU64::new(0);
        assert!(allocate_issuer(&zero).is_err());
        assert_eq!(zero.load(Ordering::Relaxed), 0);
    }

    #[test]
    fn concurrent_issuer_exhaustion_is_absorbing() {
        // Local counter, never reset the process-wide identity namespace.
        // Align with the native LLVM/Forge two-final-identities boundary test.
        let counter = AtomicU64::new(u64::MAX - 2);
        let ready = std::sync::Barrier::new(8);
        let results = std::thread::scope(|scope| {
            let workers: Vec<_> = (0..8).map(|_| {
                let (c, b) = (&counter, &ready);
                scope.spawn(move || {
                    b.wait();
                    allocate_issuer(c)
                })
            }).collect();
            workers.into_iter().map(|w| w.join().unwrap()).collect::<Vec<_>>()
        });
        let mut successes: Vec<_> = results.iter().filter_map(|r| r.as_ref().ok().copied()).collect();
        successes.sort_unstable();
        assert_eq!(successes, vec![u64::MAX - 2, u64::MAX - 1]);
        assert_eq!(results.iter().filter(|r| **r == Err("queue issuer exhausted")).count(), 6);
        for _ in 0..64 {
            assert_eq!(allocate_issuer(&counter), Err("queue issuer exhausted"));
            assert_eq!(counter.load(Ordering::Relaxed), u64::MAX);
        }
    }

    #[test]
    fn every_ticket_field_is_authenticated_without_ledger_mutation() {
        // Independently perturb exactly one full-width identity field at a time.
        // This is a trusted host test; guest code cannot construct these tickets.
        fn altered(mut t: Ticket, field: usize) -> Ticket {
            const HIGH: u64 = 1u64 << 63;
            match field {
                0 => t.issuer ^= HIGH,
                1 => t.generation ^= HIGH,
                2 => t.lock_id ^= HIGH,
                3 => t.sequence ^= HIGH,
                4 => t.operation_id ^= HIGH,
                5 => t.actor.id ^= HIGH,
                6 => t.actor.incarnation ^= HIGH,
                _ => unreachable!(),
            }
            t
        }
        fn state(q: &DurableLockQueues) -> (Snapshot, u64, HashSet<u64>,
            HashSet<ActorKey>, Vec<(Ticket, usize, bool)>) {
            (q.snapshot(), q.next_seq, q.operations.clone(), q.running.clone(),
                q.lanes[&7].iter().map(|e| (e.ticket, e.bytes, e.claimed)).collect())
        }
        for field in 0..7 {
            let mut q = DurableLockQueues::new(1, Limits::default()).unwrap();
            let (head, _) = q.enqueue(actor(1), 7, 1, 2).unwrap();
            let (waiter, _) = q.enqueue(actor(2), 7, 2, 3).unwrap();
            let bad_head = altered(head, field);
            let bad_waiter = altered(waiter, field);
            let before = state(&q);
            assert!(q.claim(bad_head).is_err(), "claim field {field}");
            assert_eq!(state(&q), before);
            assert!(q.cancel_head(bad_head).is_err(), "cancel head field {field}");
            assert_eq!(state(&q), before);
            assert!(q.cancel_waiter(bad_waiter).is_err(), "cancel waiter field {field}");
            assert_eq!(state(&q), before);
            assert_eq!(q.claim(head), Ok(true));
            let claimed = state(&q);
            assert!(q.finish(bad_head).is_err(), "finish field {field}");
            assert_eq!(state(&q), claimed);
            assert_eq!(q.finish(head), Ok(Some(waiter)));
            assert_eq!(q.cancel_head(waiter), Ok(None));
            q.quiesce();
            assert!(q.drained());
        }
    }

    #[test]
    fn corrupt_accounting_and_replayed_tickets_are_denied() {
        let mut q = DurableLockQueues::new(42, Limits::default()).unwrap();
        let (original, _) = q.enqueue(actor(1), 1, 1, 1).unwrap();
        q.cancel_head(original).unwrap();
        let (replacement, _) = q.enqueue(actor(1), 1, 1, 1).unwrap();
        assert_ne!(original, replacement);
        assert!(q.claim(original).is_err());
        assert!(q.cancel_head(original).is_err());
        assert!(q.finish(original).is_err());
        assert_eq!(q.claim(replacement), Ok(true));
        q.quiesce();
        assert!(!q.drained());
        q.finish(replacement).unwrap();
        assert!(q.drained());
        q.bytes = 1;
        assert!(!q.drained());
        q.bytes = 0;
        q.operations.insert(1);
        assert!(!q.drained());
        q.operations.clear();
        q.lanes.insert(1, VecDeque::new());
        assert!(!q.drained());
        q.lanes.clear();
        assert!(q.drained());
        let mut q = DurableLockQueues::new(43, Limits::default()).unwrap();
        q.bytes = usize::MAX;
        let before = q.snapshot();
        assert!(q.enqueue(actor(1), 1, 1, 1).is_err());
        assert_eq!(q.snapshot(), before);
        q.bytes = 0;
        q.next_seq = u64::MAX;
        let before = q.snapshot();
        assert!(q.enqueue(actor(1), 1, 1, 1).is_err());
        assert_eq!(q.snapshot(), before);
    }
    #[test]
    fn removals_validate_before_mutating_or_releasing_actor() {
        for action in 0..3 {
            for corrupt in 0..3 {
                let mut q = DurableLockQueues::new(11, Limits::default()).unwrap();
                let (head, _) = q.enqueue(actor(1), 1, 1, 2).unwrap();
                let (waiter, _) = q.enqueue(actor(2), 1, 2, 3).unwrap();
                let selected = if action == 2 { waiter } else { head };
                if action == 0 { assert_eq!(q.claim(head), Ok(true)); }
                match corrupt {
                    0 => q.bytes = 0,
                    1 => q.entries = 0,
                    _ => { q.operations.remove(&selected.operation_id); }
                }
                let before = q.snapshot();
                let operations = q.operations.clone();
                let running = q.running.clone();
                let fifo: Vec<_> = q.lanes[&1].iter().map(|e| (e.ticket, e.bytes, e.claimed)).collect();
                let result = match action {
                    0 => q.finish(head).map(|_| ()),
                    1 => q.cancel_head(head).map(|_| ()),
                    _ => q.cancel_waiter(waiter)
                };
                assert_eq!(result, Err("inconsistent queue accounting"));
                assert_eq!(q.snapshot(), before);
                assert_eq!(q.operations, operations);
                assert_eq!(q.running, running);
                assert_eq!(q.lanes[&1].iter().map(|e| (e.ticket,e.bytes,e.claimed)).collect::<Vec<_>>(), fifo);
            }
        }
    }
    #[test]
    fn quotas_cancellation_shutdown_and_separate_actors() {
        let mut q=DurableLockQueues::new(2,Limits{
            max_locks:2,max_entries:3,max_per_lock:2,max_bytes:6}).unwrap();
        let (a,_)=q.enqueue(actor(1),1,1,4).unwrap();
        assert!(q.enqueue(actor(1),2,2,4).is_err());
        let (b,_)=q.enqueue(actor(2),2,2,1).unwrap();
        assert_eq!(q.claim(a),Ok(true));
        assert_eq!(q.claim(b),Ok(true));
        assert!(q.cancel_head(a).is_err());
        assert_eq!(q.snapshot().running_actors,2);
        assert_eq!(q.finish(a),Ok(None)); assert_eq!(q.finish(b),Ok(None));
        let (x,_)=q.enqueue(actor(1),1,5,1).unwrap();
        let (y,_)=q.enqueue(actor(1),1,6,1).unwrap();
        q.cancel_waiter(y).unwrap();
        q.quiesce();
        assert!(q.claim(x).is_err());
        assert_eq!(q.cancel_head(x),Ok(None));
        assert!(q.drained());
    }
}
