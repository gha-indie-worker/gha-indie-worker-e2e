//! Owner-thread-only host stdio admission substrate. No guest ABI, sink thread,
//! or scheduler authority: the trusted owner must validate the live execution
//! generation and deliver readiness only on that execution's scheduler.
#![forbid(unsafe_code)]
use std::collections::VecDeque;
use std::sync::atomic::{AtomicU64, Ordering};
static NEXT_DESCRIPTOR: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Owner {
    pub execution: u64,
    pub generation: u64,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Ticket {
    descriptor: u64,
    id: u64,
    owner: Owner,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SinkTicket { descriptor: u64, id: u64 }
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Error {
    InvalidOwner, Oversize, Quota, Closed, SinkFailed, Exhausted, Stale,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Admission {
    Accepted,
    Pending(Ticket),
}
struct Record {
    id: u64,
    text: String,
}
struct Pending {
    ticket: Ticket,
    text: String,
}
struct Ready {
    ticket: Ticket,
    result: Result<(), Error>,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Accounting {
    pub accepted_records: usize,
    pub accepted_bytes: usize,
    pub pending_records: usize,
    pub pending_bytes: usize,
    pub retained_receipts: usize,
}
/// One descriptor. Caller must serialize access on its runtime owner lane.
pub struct BufferedStdio {
    records: VecDeque<Record>,
    pending: VecDeque<Pending>,
    ready: VecDeque<Ready>,
    active: Option<(u64, usize)>,
    accepted_bytes: usize,
    pending_bytes: usize,
    max_records: usize,
    max_bytes: usize,
    max_waiters: usize,
    max_pending: usize,
    next: u64,
    descriptor: u64,
    sealed: bool,
    failure: Option<Error>,
}
impl BufferedStdio {
    pub fn new(max_records: usize, max_bytes: usize, max_waiters: usize, max_pending: usize) -> Result<Self, Error> {
        if !(1..=1024).contains(&max_records) || !(1..=4_194_304).contains(&max_bytes)
            || !(1..=64).contains(&max_waiters) || !(1..=1_048_576).contains(&max_pending) {
            return Err(Error::Quota);
        }
        let mut last = NEXT_DESCRIPTOR.load(Ordering::Relaxed);
        let descriptor = loop {
            let next = last.checked_add(1).ok_or(Error::Exhausted)?;
            match NEXT_DESCRIPTOR.compare_exchange_weak(last, next, Ordering::Relaxed, Ordering::Relaxed) {
                Ok(_) => break next,
                Err(observed) => last = observed,
            }
        };
        Ok(Self {
            records: VecDeque::new(), pending: VecDeque::new(), ready: VecDeque::new(),
            active: None, accepted_bytes: 0, pending_bytes: 0,
            max_records, max_bytes, max_waiters, max_pending,
            next: 0, descriptor, sealed: false, failure: None,
        })
    }
    pub fn accounting(&self) -> Accounting {
        Accounting {
            accepted_records: self.records.len() + usize::from(self.active.is_some()),
            accepted_bytes: self.accepted_bytes, pending_records: self.pending.len(),
            pending_bytes: self.pending_bytes, retained_receipts: self.ready.len(),
        }
    }
    fn fits(&self, bytes: usize) -> bool {
        self.accounting().accepted_records < self.max_records
            && bytes <= self.max_bytes - self.accepted_bytes
    }
    fn id(&mut self) -> Result<u64, Error> {
        self.next = self.next.checked_add(1).ok_or(Error::Exhausted)?;
        Ok(self.next)
    }
    fn commit(&mut self, id: u64, text: String) {
        self.accepted_bytes += text.len();
        self.records.push_back(Record { id, text });
    }
    fn promote(&mut self) {
        if self.sealed || self.failure.is_some() { return; }
        while self.pending.front().is_some_and(|p| self.fits(p.text.len())) {
            let p = self.pending.pop_front().expect("checked head");
            self.pending_bytes -= p.text.len();
            self.commit(p.ticket.id, p.text);
            self.ready.push_back(Ready { ticket: p.ticket, result: Ok(()) });
        }
    }
    /// Trusted owner fast path: false means temporary pressure without a
    /// queued record, receipt, ID consumption or ownership transfer.
    /// The caller must use owned pending admission rather than spin.
    pub fn try_admit_immediate(&mut self, owner: Owner, text: &str) -> Result<bool, Error> {
        if owner.execution == 0 || owner.generation == 0 { return Err(Error::InvalidOwner); }
        if let Some(e) = self.failure { return Err(e); }
        if self.sealed { return Err(Error::Closed); }
        if text.len() > 65_536 || text.len() > self.max_bytes { return Err(Error::Oversize); }
        if !self.pending.is_empty() || !self.fits(text.len()) { return Ok(false); }
        let id = self.id()?;
        self.commit(id, text.to_owned());
        Ok(true)
    }
    /// String is borrowed until admission succeeds; copy only after budgets
    /// are checked. Rust str already guarantees well-formed UTF-8.
    pub fn admit(&mut self, owner: Owner, text: &str) -> Result<Admission, Error> {
        if owner.execution == 0 || owner.generation == 0 { return Err(Error::InvalidOwner); }
        if let Some(e) = self.failure { return Err(e); }
        if self.sealed { return Err(Error::Closed); }
        if text.len() > 65_536 || text.len() > self.max_bytes { return Err(Error::Oversize); }
        if self.pending.is_empty() && self.fits(text.len()) {
            let id = self.id()?;
            self.commit(id, text.to_owned());
            return Ok(Admission::Accepted);
        }
        // Pending AND unconsumed ready receipts share one bound, preventing
        // abandoned scheduler wakeups from growing the host queue.
        if self.pending.len() + self.ready.len() >= self.max_waiters
            || text.len() > self.max_pending - self.pending_bytes {
            return Err(Error::Quota);
        }
        let ticket = Ticket { descriptor: self.descriptor, id: self.id()?, owner };
        self.pending_bytes += text.len();
        self.pending.push_back(Pending { ticket, text: text.to_owned() });
        Ok(Admission::Pending(ticket))
    }
    pub fn take_ready(&mut self, owner: Owner, ticket: Ticket) -> Result<Option<Result<(), Error>>, Error> {
        if ticket.owner != owner { return Err(Error::Stale); }
        if let Some(i) = self.ready.iter().position(|r| r.ticket == ticket) {
            return Ok(Some(self.ready.remove(i).expect("checked receipt").result));
        }
        if self.pending.iter().any(|p| p.ticket == ticket) { return Ok(None); }
        Err(Error::Stale)
    }
    /// Cancellation can win only before commitment. It cannot retract output.
    pub fn cancel(&mut self, owner: Owner, ticket: Ticket) -> bool {
        if ticket.owner != owner { return false; }
        let Some(i) = self.pending.iter().position(|p| p.ticket == ticket) else { return false; };
        let p = self.pending.remove(i).expect("checked waiter");
        self.pending_bytes -= p.text.len();
        self.promote();
        true
    }
    /// Trusted retirement of the exact generation. Previously committed
    /// output remains accepted, but abandoned readiness cannot resume it.
    pub fn retire(&mut self, owner: Owner) {
        self.pending.retain(|p| {
            if p.ticket.owner == owner { self.pending_bytes -= p.text.len(); false } else { true }
        });
        self.ready.retain(|r| r.ticket.owner != owner);
        self.promote();
    }
    /// Transfer a single record to the trusted independent sink. Its charge
    /// remains live until finish_sink, including during physical writes.
    pub fn take_sink(&mut self) -> Option<(SinkTicket, String)> {
        if self.active.is_some() || self.failure.is_some() { return None; }
        let record = self.records.pop_front()?;
        self.active = Some((record.id, record.text.len()));
        Some((SinkTicket { descriptor: self.descriptor, id: record.id }, record.text))
    }
    pub fn finish_sink(&mut self, ticket: SinkTicket, success: bool) -> Result<(), Error> {
        let Some((active, bytes)) = self.active else { return Err(Error::Stale); };
        if ticket.descriptor != self.descriptor || active != ticket.id { return Err(Error::Stale); }
        self.active = None;
        self.accepted_bytes -= bytes;
        if !success { self.abort(); return Err(Error::SinkFailed); }
        self.promote();
        Ok(())
    }
    pub fn seal(&mut self) {
        self.sealed = true;
        while let Some(p) = self.pending.pop_front() {
            self.pending_bytes -= p.text.len();
            self.ready.push_back(Ready { ticket: p.ticket, result: Err(Error::Closed) });
        }
    }
    /// Active sink payload remains charged until the actual sink exit. No
    /// further records may start; physical bytes cannot be retracted.
    pub fn abort(&mut self) {
        if self.failure.is_some() { return; }
        self.failure = Some(Error::SinkFailed);
        self.sealed = true;
        while let Some(p) = self.pending.pop_front() {
            self.pending_bytes -= p.text.len();
            self.ready.push_back(Ready { ticket: p.ticket, result: Err(Error::SinkFailed) });
        }
        self.records.clear();
        self.accepted_bytes = self.active.map_or(0, |(_, bytes)| bytes);
    }
    pub fn drained(&self) -> bool { self.active.is_none() && self.records.is_empty() }
}

#[cfg(test)]
mod tests {
    use super::*;
    const A: Owner = Owner { execution: 1, generation: 1 };
    const B: Owner = Owner { execution: 1, generation: 2 };
    fn ticket(value: Admission) -> Ticket {
        match value { Admission::Pending(t) => t, _ => panic!("expected pending") }
    }
    #[test]
    fn fifo_capacity_cancel_and_exact_generation() {
        let mut q = BufferedStdio::new(4, 4, 4, 8).unwrap();
        assert_eq!(q.admit(A, "123"), Ok(Admission::Accepted));
        let (id, text) = q.take_sink().unwrap();
        assert_eq!(text, "123");
        let a = ticket(q.admit(A, "XX").unwrap());
        let b = ticket(q.admit(B, "Y").unwrap());
        assert_eq!(q.take_ready(B, b), Ok(None));
        assert!(!q.cancel(B, a));
        assert!(q.cancel(A, a));
        assert_eq!(q.take_ready(A, b), Err(Error::Stale));
        assert_eq!(q.take_ready(B, b), Ok(Some(Ok(()))));
        assert_eq!(q.take_ready(B, b), Err(Error::Stale));
        assert!(!q.cancel(B, b));
        assert_eq!(q.accounting().accepted_bytes, 4);
        assert_eq!(q.finish_sink(SinkTicket { id: id.id + 1, ..id }, true), Err(Error::Stale));
        q.finish_sink(id, true).unwrap();
        let (id, text) = q.take_sink().unwrap();
        assert_eq!(text, "Y");
        q.finish_sink(id, true).unwrap();
        assert!(q.drained());
    }
    #[test]
    fn ready_receipts_and_waiting_share_budget() {
        let mut q = BufferedStdio::new(1, 4, 1, 4).unwrap();
        q.admit(A, "éé").unwrap();
        let a = ticket(q.admit(A, "x").unwrap());
        let (id, _) = q.take_sink().unwrap();
        q.finish_sink(id, true).unwrap();
        assert_eq!(q.admit(B, "y"), Err(Error::Quota));
        q.retire(A);
        assert_eq!(q.take_ready(A, a), Err(Error::Stale));
        let b = ticket(q.admit(B, "y").unwrap());
        q.retire(A);
        assert_eq!(q.take_ready(B, b), Ok(None));
        let (id, _) = q.take_sink().unwrap();
        q.finish_sink(id, true).unwrap();
        assert_eq!(q.take_ready(B, b), Ok(Some(Ok(()))));
    }
    #[test]
    fn abort_retains_inflight_charge_and_rejects_pending() {
        let mut q = BufferedStdio::new(1, 4, 2, 4).unwrap();
        q.admit(A, "éé").unwrap();
        let (id, _) = q.take_sink().unwrap();
        let a = ticket(q.admit(A, "x").unwrap());
        q.abort();
        assert_eq!(q.take_ready(A, a), Ok(Some(Err(Error::SinkFailed))));
        assert_eq!(q.accounting().accepted_bytes, 4);
        assert!(!q.drained());
        assert_eq!(q.admit(A, "y"), Err(Error::SinkFailed));
        q.finish_sink(id, true).unwrap();
        assert!(q.drained());
        assert_eq!(q.accounting().accepted_bytes, 0);
        assert_eq!(q.finish_sink(id, true), Err(Error::Stale));
    }
    #[test]
    fn receipt_cannot_cross_descriptors() {
        let mut a = BufferedStdio::new(1, 4, 2, 4).unwrap();
        let mut b = BufferedStdio::new(1, 4, 2, 4).unwrap();
        a.admit(A, "x").unwrap(); b.admit(A, "x").unwrap();
        let ta = ticket(a.admit(A, "a").unwrap());
        let tb = ticket(b.admit(A, "b").unwrap());
        assert_ne!(ta, tb);
        assert!(!b.cancel(A, ta));
        assert_eq!(b.take_ready(A, ta), Err(Error::Stale));
        assert_eq!(b.take_ready(A, tb), Ok(None));
        let (sa, _) = a.take_sink().unwrap();
        let (sb, _) = b.take_sink().unwrap();
        assert_eq!(b.finish_sink(sa, true), Err(Error::Stale));
        b.finish_sink(sb, true).unwrap();
        a.finish_sink(sa, true).unwrap();
    }
    #[test]
    fn seal_and_limits() {
        let mut q = BufferedStdio::new(1, 4, 2, 2).unwrap();
        assert_eq!(q.admit(A, "😀x"), Err(Error::Oversize));
        q.admit(A, "x").unwrap();
        let a = ticket(q.admit(A, "yy").unwrap());
        assert_eq!(q.admit(B, "z"), Err(Error::Quota));
        q.seal();
        assert_eq!(q.take_ready(A, a), Ok(Some(Err(Error::Closed))));
        assert_eq!(q.admit(B, "z"), Err(Error::Closed));
        let (id, text) = q.take_sink().unwrap();
        assert_eq!(text, "x");
        q.finish_sink(id, true).unwrap();
        assert!(q.drained());
    }
    #[test]
    fn immediate_path_preserves_fifo_and_zero_byte_active_capacity() {
        let mut q = BufferedStdio::new(2, 4, 2, 4).unwrap();
        assert_eq!(q.try_admit_immediate(A, ""), Ok(true));
        let (active, text) = q.take_sink().unwrap();
        assert!(text.is_empty());
        assert_eq!(q.try_admit_immediate(A, ""), Ok(true));
        let before = q.accounting();
        let next = q.next;
        for _ in 0..128 {
            assert_eq!(q.try_admit_immediate(B, "x"), Ok(false));
        }
        assert_eq!(q.accounting(), before);
        assert_eq!(q.next, next);
        let b = ticket(q.admit(B, "B").unwrap());
        assert_eq!(q.try_admit_immediate(A, "C"), Ok(false));
        q.finish_sink(active, true).unwrap();
        assert_eq!(q.take_ready(B, b), Ok(Some(Ok(()))));
        let (empty, text) = q.take_sink().unwrap();
        assert!(text.is_empty());
        q.finish_sink(empty, true).unwrap();
        let (last, text) = q.take_sink().unwrap();
        assert_eq!(text, "B");
        q.finish_sink(last, true).unwrap();
        assert!(q.drained());
        assert_eq!(q.accounting().accepted_bytes, 0);
    }
    #[test]
    fn immediate_path_does_not_consume_receipts_and_preserves_terminal_errors() {
        let mut q = BufferedStdio::new(1, 65_536, 1, 4).unwrap();
        let max = "😀".repeat(16_384);
        assert_eq!(q.try_admit_immediate(A, &max), Ok(true));
        assert_eq!(q.try_admit_immediate(A, &(max + "x")), Err(Error::Oversize));
        let a = ticket(q.admit(A, "a").unwrap());
        let (id, _) = q.take_sink().unwrap();
        q.finish_sink(id, true).unwrap();
        let (id, _) = q.take_sink().unwrap();
        q.finish_sink(id, true).unwrap();
        assert_eq!(q.accounting().retained_receipts, 1);
        assert_eq!(q.try_admit_immediate(B, "b"), Ok(true));
        assert_eq!(q.take_ready(A, a), Ok(Some(Ok(()))));
        q.seal();
        assert_eq!(q.try_admit_immediate(A, ""), Err(Error::Closed));
        q.abort();
        assert_eq!(q.try_admit_immediate(A, ""), Err(Error::SinkFailed));
    }

}


// Finite refinement check of the actual owner-lane queue, not a guest scheduler
// proof. The reference tracks logical records and one active sink separately.
#[cfg(test)]
mod bounded_refinement {
    use super::*;
    const A: Owner = Owner { execution: 1, generation: 1 };
    const B: Owner = Owner { execution: 2, generation: 1 };
    const TEXT: [&str; 2] = ["x", "é"];
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    enum State { Pending, Queued, Active, Done, Cancelled, Failed }
    #[derive(Debug)]
    struct Entry {
        owner: Owner,
        text: &'static str,
        state: State,
        ticket: Option<Ticket>,
        receipt: Option<Result<(), Error>>,
    }
    struct Model {
        entries: Vec<Entry>,
        active: Option<(usize, SinkTicket)>,
        sealed: bool,
        failed: bool,
    }
    impl Model {
        fn count(&self, state: State) -> usize {
            self.entries.iter().filter(|e| e.state == state).count()
        }
        fn bytes(&self, state: State) -> usize {
            self.entries.iter().filter(|e| e.state == state).map(|e| e.text.len()).sum()
        }
        fn accepted(&self) -> usize { self.count(State::Queued) + self.count(State::Active) }
        fn accepted_bytes(&self) -> usize { self.bytes(State::Queued) + self.bytes(State::Active) }
        fn receipts(&self) -> usize { self.entries.iter().filter(|e| e.receipt.is_some()).count() }
        fn fits(&self, n: usize) -> bool { self.accepted() < 2 && self.accepted_bytes() + n <= 3 }
        fn promote(&mut self) {
            if self.sealed || self.failed { return; }
            while let Some(i) = self.entries.iter().position(|e| e.state == State::Pending) {
                if !self.fits(self.entries[i].text.len()) { break; }
                self.entries[i].state = State::Queued;
                self.entries[i].receipt = Some(Ok(()));
            }
        }
        fn close(&mut self, failed: bool) {
            if failed && self.failed { return; }
            self.sealed = true;
            self.failed |= failed;
            for e in &mut self.entries {
                if e.state == State::Pending {
                    e.state = State::Failed;
                    e.receipt = Some(Err(if failed { Error::SinkFailed } else { Error::Closed }));
                } else if failed && e.state == State::Queued {
                    e.state = State::Failed;
                }
            }
        }
        fn assert_matches(&self, q: &BufferedStdio) {
            assert_eq!(q.accounting(), Accounting {
                accepted_records: self.accepted(),
                accepted_bytes: self.accepted_bytes(),
                pending_records: self.count(State::Pending),
                pending_bytes: self.bytes(State::Pending),
                retained_receipts: self.receipts(),
            });
            assert_eq!(q.drained(), self.accepted() == 0);
            assert_eq!(q.records.iter().map(|e| e.text.as_str()).collect::<Vec<_>>(),
                self.entries.iter().filter(|e| e.state == State::Queued).map(|e| e.text).collect::<Vec<_>>());
            assert_eq!(q.pending.iter().map(|e| (e.ticket, e.text.as_str())).collect::<Vec<_>>(),
                self.entries.iter().filter(|e| e.state == State::Pending).map(|e| (e.ticket.unwrap(), e.text)).collect::<Vec<_>>());
            for e in &self.entries {
                if let Some(r) = e.receipt {
                    assert!(q.ready.iter().any(|x| Some(x.ticket) == e.ticket && x.result == r));
                }
            }
            assert_eq!(q.sealed, self.sealed);
            assert_eq!(q.failure.is_some(), self.failed);
            assert!(q.accounting().accepted_records <= 2 && q.accounting().accepted_bytes <= 3);
            assert!(q.accounting().pending_records + q.accounting().retained_receipts <= 2);
            assert!(q.accounting().pending_bytes <= 3);
        }
    }
    fn replay_actions(actions: impl IntoIterator<Item=usize>) {
        let mut q = BufferedStdio::new(2, 3, 2, 3).unwrap();
        let mut m = Model { entries: Vec::new(), active: None, sealed: false, failed: false };
        for op in actions {
            match op {
                0 | 1 => {
                    let owner = if op == 0 { A } else { B };
                    let text = TEXT[op];
                    let result = q.admit(owner, text);
                    if m.failed { assert_eq!(result, Err(Error::SinkFailed)); }
                    else if m.sealed { assert_eq!(result, Err(Error::Closed)); }
                    else if m.count(State::Pending) == 0 && m.fits(text.len()) {
                        assert_eq!(result, Ok(Admission::Accepted));
                        m.entries.push(Entry { owner, text, state: State::Queued, ticket: None, receipt: None });
                    } else if m.count(State::Pending) + m.receipts() >= 2 || m.bytes(State::Pending) + text.len() > 3 {
                        assert_eq!(result, Err(Error::Quota));
                    } else {
                        let Ok(Admission::Pending(ticket)) = result else { panic!("expected pending") };
                        m.entries.push(Entry { owner, text, state: State::Pending, ticket: Some(ticket), receipt: None });
                    }
                }
                2 => {
                    let result = q.take_sink();
                    let next = m.entries.iter().position(|e| e.state == State::Queued);
                    if m.active.is_some() || m.failed || next.is_none() { assert!(result.is_none()); }
                    else {
                        let i = next.unwrap();
                        let (ticket, text) = result.unwrap();
                        assert_eq!(text, m.entries[i].text);
                        m.entries[i].state = State::Active;
                        m.active = Some((i, ticket));
                    }
                }
                3 | 4 => if let Some((i, ticket)) = m.active.take() {
                    let success = op == 3;
                    assert_eq!(q.finish_sink(ticket, success), if success { Ok(()) } else { Err(Error::SinkFailed) });
                    m.entries[i].state = if success { State::Done } else { State::Failed };
                    if success { m.promote(); } else { m.close(true); }
                    assert_eq!(q.finish_sink(ticket, success), Err(Error::Stale));
                },
                5 => if let Some(i) = m.entries.iter().position(|e| e.state == State::Pending) {
                    let e = &m.entries[i];
                    assert!(!q.cancel(if e.owner == A { B } else { A }, e.ticket.unwrap()));
                    assert!(q.cancel(e.owner, e.ticket.unwrap()));
                    m.entries[i].state = State::Cancelled;
                    m.promote();
                },
                6 => {
                    q.retire(A);
                    for e in &mut m.entries {
                        if e.owner == A {
                            if e.state == State::Pending { e.state = State::Cancelled; }
                            e.receipt = None;
                        }
                    }
                    m.promote();
                }
                7 => {
                    if let Some(i) = m.entries.iter().position(|e| e.receipt.is_some()) {
                        let e = &mut m.entries[i];
                        let t = e.ticket.unwrap();
                        assert_eq!(q.take_ready(if e.owner == A { B } else { A }, t), Err(Error::Stale));
                        assert_eq!(q.take_ready(e.owner, t), Ok(e.receipt.take()));
                        assert_eq!(q.take_ready(e.owner, t), Err(Error::Stale));
                    }
                }
                8 => { q.seal(); m.close(false); }
                9 => { q.abort(); m.close(true); }
                _ => unreachable!(),
            }
            m.assert_matches(&q);
        }
    }
    #[test]
    fn exhaustive_actual_queue_refinement() {
        // 100,000 length-five histories include every shorter prefix.
        // Each action is checked against the reference and concrete budgets.
        for mut code in 0..100_000 { replay_actions((0..5).map(|_| { let op=code%10;code/=10;op })); }
        println!("100000 bounded histories / 500000 transition comparisons");
    }
    #[test]
    fn exhaustive_depth_six() {
        for mut code in 0..1_000_000 { replay_actions((0..6).map(|_| { let op=code%10;code/=10;op })); }
        println!("1000000 depth-six histories / 6000000 transition comparisons");
    }
    #[test]
    fn deterministic_long_nonterminal_histories() {
        // Fixed seeds, no dependency on wall clock or machine randomness.
        // Exclude early seal/abort so real queue/receipt states keep evolving.
        // Inject terminal cases near the end, and exercise post-close actions.
        for seed in 1..=4096u64 {
            let mut state=seed;
            let mut next=||{
                state ^= state << 13;
                state ^= state >> 7;
                state ^= state << 17;
                state
            };
            let mut ops=Vec::with_capacity(128);
            for i in 0..128 {
                let n=next();
                let op=if i==112 { 8+(n%2) as usize }
                    else if i<112 { (n%8) as usize }
                    else { (n%10) as usize };
                ops.push(op);
            }
            replay_actions(ops);
        }
        println!("4096 seeded length-128 histories / 524288 transition comparisons");
    }
}


#[cfg(test)]
mod fast_path_refinement {
    use super::*;
    const A: Owner=Owner{execution:1,generation:1};
    const B: Owner=Owner{execution:1,generation:2};
    // Semantic snapshot intentionally excludes descriptor identity, but includes
    // every mutable per-descriptor field relevant to the admission operation.
    fn snap(q:&BufferedStdio)->(Accounting,u64,bool,Option<Error>,Vec<(u64,String)>,Vec<(u64,Owner,String)>,Vec<(u64,Owner,Result<(),Error>)>,Option<(u64,usize)>) {
        (q.accounting(),q.next,q.sealed,q.failure,
         q.records.iter().map(|r|(r.id,r.text.clone())).collect(),
         q.pending.iter().map(|p|(p.ticket.id,p.ticket.owner,p.text.clone())).collect(),
         q.ready.iter().map(|r|(r.ticket.id,r.ticket.owner,r.result)).collect(),
         q.active)
    }
    fn prepare(n:usize,b:usize,w:usize,p:usize,mut code:usize)->BufferedStdio {
        let mut q=BufferedStdio::new(n,b,w,p).unwrap();
        let mut active=None;
        for _ in 0..4 {
            match code%8 {
                0=>{let _=q.admit(A,"");},
                1=>{let _=q.admit(B,"x");},
                2=>{let _=q.admit(A,"é");},
                3=>{if active.is_none(){active=q.take_sink().map(|(t,_)|t);}},
                4=>{if let Some(t)=active.take(){let _=q.finish_sink(t,true);}},
                5=>q.retire(A),
                6=>q.seal(),
                7=>q.abort(),
                _=>unreachable!()
            }
            code/=8;
        }
        q
    }
    #[test]
    fn exhaustive_immediate_refines_regular_admission() {
        let mut count=0;
        for n in 1..=2 { for b in 1..=3 { for w in 1..=2 { for p in 1..=2 {
            for history in 0..4096 {
                for text in ["","x","é","xyz"] {
                    let mut fast=prepare(n,b,w,p,history);
                    let mut regular=prepare(n,b,w,p,history);
                    let before=snap(&fast);
                    assert_eq!(before,snap(&regular));
                    let result=fast.try_admit_immediate(B,text);
                    let slow=regular.admit(B,text);
                    match result {
                        Ok(true)=>{assert_eq!(slow,Ok(Admission::Accepted));assert_eq!(snap(&fast),snap(&regular));},
                        Ok(false)=>{assert!(matches!(slow,Ok(Admission::Pending(_))|Err(Error::Quota)));assert_eq!(snap(&fast),before);},
                        Err(e)=>{assert_eq!(slow,Err(e));assert_eq!(snap(&fast),before);}
                    }
                    count+=1;
                }
            }
        }}}}
        assert_eq!(count,393216);
        println!("{count} concrete fast-path refinement comparisons");
    }
    #[test]
    fn exact_descriptor_generation_and_exhaustion_controls() {
        let mut a=BufferedStdio::new(1,2,2,2).unwrap();
        let mut b=BufferedStdio::new(1,2,2,2).unwrap();
        for q in [&mut a,&mut b] {assert_eq!(q.admit(A,"x"),Ok(Admission::Accepted));}
        let Ok(Admission::Pending(ta))=a.admit(A,"y") else {panic!()};
        let Ok(Admission::Pending(tb))=b.admit(A,"y") else {panic!()};
        assert_ne!(ta,tb);
        let before=snap(&b);
        assert!(!b.cancel(A,ta));assert_eq!(b.take_ready(A,ta),Err(Error::Stale));
        assert!(!b.cancel(B,tb));assert_eq!(b.take_ready(B,tb),Err(Error::Stale));
        assert_eq!(snap(&b),before);
        let (sa,_)=a.take_sink().unwrap();let (sb,_)=b.take_sink().unwrap();
        let before=snap(&b);assert_eq!(b.finish_sink(sa,true),Err(Error::Stale));assert_eq!(snap(&b),before);
        b.finish_sink(sb,true).unwrap();
        let mut q=BufferedStdio::new(1,2,1,2).unwrap();
        q.next=u64::MAX;
        let before=snap(&q);
        assert_eq!(q.try_admit_immediate(A,"x"),Err(Error::Exhausted));assert_eq!(snap(&q),before);
        assert_eq!(q.admit(A,"x"),Err(Error::Exhausted));assert_eq!(snap(&q),before);
        assert_eq!(q.admit(Owner{execution:0,generation:1},"x"),Err(Error::InvalidOwner));assert_eq!(snap(&q),before);
        assert_eq!(q.try_admit_immediate(A,"xyz"),Err(Error::Oversize));assert_eq!(snap(&q),before);
    }
}


#[cfg(test)]
mod immediate_boundary_refinement {
    use super::*;
    const A: Owner = Owner { execution: 1, generation: 1 };

    #[test]
    fn pressure_defers_id_exhaustion_until_owned_admission() {
        let mut q = BufferedStdio::new(1, 2, 2, 2).unwrap();
        assert_eq!(q.admit(A, "x"), Ok(Admission::Accepted));
        q.next = u64::MAX;
        let before = q.accounting();
        assert_eq!(q.try_admit_immediate(A, "y"), Ok(false));
        assert_eq!(q.admit(A, "y"), Err(Error::Exhausted));
        assert_eq!(q.accounting(), before);
        assert_eq!(q.next, u64::MAX);
        assert!(q.pending.is_empty() && q.ready.is_empty());
        let (ticket, bytes) = q.take_sink().unwrap();
        assert_eq!(bytes, "x");
        q.finish_sink(ticket, true).unwrap();
        let before = q.accounting();
        assert_eq!(q.try_admit_immediate(A, "y"), Err(Error::Exhausted));
        assert_eq!(q.admit(A, "y"), Err(Error::Exhausted));
        assert_eq!(q.accounting(), before);
        assert!(q.drained());
    }

    #[test]
    fn retained_receipt_counts_against_waiter_budget() {
        let mut q = BufferedStdio::new(1, 2, 1, 2).unwrap();
        assert_eq!(q.admit(A, "x"), Ok(Admission::Accepted));
        let Ok(Admission::Pending(waiter)) = q.admit(A, "y") else { panic!("expected pending"); };
        let (sink, bytes) = q.take_sink().unwrap();
        assert_eq!(bytes, "x");
        q.finish_sink(sink, true).unwrap();
        let before = q.accounting();
        let id = q.next;
        assert_eq!(before.retained_receipts, 1);
        assert_eq!(q.try_admit_immediate(A, "z"), Ok(false));
        assert_eq!(q.admit(A, "z"), Err(Error::Quota));
        assert_eq!(q.accounting(), before);
        assert_eq!(q.next, id);
        assert_eq!(q.take_ready(A, waiter), Ok(Some(Ok(()))));
        assert!(matches!(q.admit(A, "z"), Ok(Admission::Pending(_))));
        let (sink, bytes) = q.take_sink().unwrap();
        assert_eq!(bytes, "y");
        q.finish_sink(sink, true).unwrap();
        let (sink, bytes) = q.take_sink().unwrap();
        assert_eq!(bytes, "z");
        q.finish_sink(sink, true).unwrap();
        assert!(q.drained());
    }

    #[test]
    fn utf8_byte_limit_and_active_sink_charge() {
        let mut q = BufferedStdio::new(2, 65_536, 2, 2).unwrap();
        let exact = "é".repeat(32_768);
        let too_big = "é".repeat(32_769);
        let before = q.accounting();
        assert_eq!(q.try_admit_immediate(A, &too_big), Err(Error::Oversize));
        assert_eq!(q.admit(A, &too_big), Err(Error::Oversize));
        assert_eq!(q.accounting(), before);
        assert_eq!(q.next, 0);
        assert_eq!(q.try_admit_immediate(A, &exact), Ok(true));
        let (sink, bytes) = q.take_sink().unwrap();
        assert_eq!(bytes, exact);
        let before = q.accounting();
        assert_eq!(before.accepted_bytes, 65_536);
        assert_eq!(q.try_admit_immediate(A, "x"), Ok(false));
        assert_eq!(q.accounting(), before);
        assert_eq!(q.next, 1);
        q.finish_sink(sink, true).unwrap();
        assert_eq!(q.try_admit_immediate(A, "x"), Ok(true));
        assert_eq!(q.accounting().accepted_bytes, 1);
    }
}


#[cfg(test)]
mod randomized_accounting_modelcheck {
    use super::*;

    fn next(seed: &mut u64) -> u64 {
        *seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        *seed
    }

    fn check(q: &BufferedStdio, max_records: usize, max_bytes: usize,
             max_waiters: usize, max_pending: usize) {
        let a = q.accounting();
        assert!(a.accepted_records <= max_records, "accepted record budget: {a:?}");
        assert!(a.accepted_bytes <= max_bytes, "accepted byte budget: {a:?}");
        assert!(a.pending_records + a.retained_receipts <= max_waiters,
                "waiter plus receipt budget: {a:?}");
        assert!(a.pending_bytes <= max_pending, "pending byte budget: {a:?}");
        assert_eq!(a.accepted_records, q.records.len() + usize::from(q.active.is_some()));
        assert_eq!(a.pending_records, q.pending.len());
        assert_eq!(a.retained_receipts, q.ready.len());
        assert_eq!(a.pending_bytes, q.pending.iter().map(|p| p.text.len()).sum::<usize>());
        assert_eq!(a.accepted_bytes,
            q.records.iter().map(|r| r.text.len()).sum::<usize>()
                + q.active.map_or(0, |(_, bytes)| bytes));
    }

    #[test]
    fn deterministic_randomized_transition_sequences_preserve_all_accounting() {
        const SEEDS: usize = 128;
        const STEPS: usize = 1024;
        let mut total = 0usize;
        for case in 0..SEEDS {
            let max_records = 1 + case % 4;
            let max_bytes = 8 + (case * 17) % 65;
            let max_waiters = 1 + case % 8;
            let max_pending = 8 + (case * 29) % 129;
            let mut q = BufferedStdio::new(
                max_records, max_bytes, max_waiters, max_pending
            ).unwrap();
            let owners = [
                Owner { execution: 1, generation: 1 },
                Owner { execution: 1, generation: 2 },
                Owner { execution: 2, generation: 1 },
            ];
            let mut tickets: Vec<(Owner, Ticket)> = Vec::new();
            let mut sink: Option<SinkTicket> = None;
            let mut seed = 0x9e37_79b9_7f4a_7c15u64 ^ case as u64;
            for _ in 0..STEPS {
                let choice = next(&mut seed) % 10;
                let owner = owners[(next(&mut seed) as usize) % owners.len()];
                let n = (next(&mut seed) % 20) as usize;
                let text = match n % 4 {
                    0 => "é".repeat(n),
                    1 => "😀".repeat(n),
                    2 => "x".repeat(n),
                    _ => String::new(),
                };
                match choice {
                    0 | 1 => { let _ = q.admit(owner, &text); }
                    2 => { let _ = q.try_admit_immediate(owner, &text); }
                    3 => {
                        if sink.is_none() {
                            if let Some((ticket, _payload)) = q.take_sink() {
                                sink = Some(ticket);
                            }
                        }
                    }
                    4 => {
                        if let Some(ticket) = sink.take() {
                            let _ = q.finish_sink(ticket, true);
                        }
                    }
                    5 => {
                        if let Some(ticket) = sink.take() {
                            let _ = q.finish_sink(ticket, false);
                        }
                    }
                    6 => {
                        if !tickets.is_empty() {
                            let i = (next(&mut seed) as usize) % tickets.len();
                            let (ticket_owner, ticket) = tickets[i];
                            let _ = q.cancel(ticket_owner, ticket);
                        }
                    }
                    7 => {
                        if !tickets.is_empty() {
                            let i = (next(&mut seed) as usize) % tickets.len();
                            let (ticket_owner, ticket) = tickets[i];
                            let _ = q.take_ready(ticket_owner, ticket);
                        }
                    }
                    8 => q.retire(owner),
                    _ => {
                        if next(&mut seed) & 1 == 0 { q.seal(); } else { q.abort(); }
                    }
                }
                // Keep only known tickets created by successful admission; a
                // ready receipt may be consumed, retired, sealed or invalidated.
                if let Ok(Admission::Pending(ticket)) = q.admit(owner, &text) {
                    tickets.push((owner, ticket));
                }
                check(&q, max_records, max_bytes, max_waiters, max_pending);
                total += 1;
            }
        }
        assert_eq!(total, SEEDS * STEPS);
        println!("STDIO_ACCOUNTING_MODELCHECK cases={SEEDS} transitions={total}");
    }
}


#[cfg(test)]
mod descriptor_ticket_isolation_tests {
    use super::*;

    const OWNER: Owner = Owner { execution: 7, generation: 3 };
    const OTHER_GENERATION: Owner = Owner { execution: 7, generation: 4 };

    fn pending(q: &mut BufferedStdio) -> Ticket {
        assert_eq!(q.admit(OWNER, "a"), Ok(Admission::Accepted));
        match q.admit(OWNER, "b").unwrap() {
            Admission::Pending(ticket) => ticket,
            Admission::Accepted => panic!("second record must wait"),
        }
    }

    #[test]
    fn waiter_tickets_are_descriptor_scoped_and_owner_scoped() {
        let mut left = BufferedStdio::new(1, 16, 2, 16).unwrap();
        let mut right = BufferedStdio::new(1, 16, 2, 16).unwrap();
        let left_ticket = pending(&mut left);
        let right_ticket = pending(&mut right);

        // Both descriptors allocate the same local numeric waiter ID and
        // share the same owner value. Descriptor identity must still differ.
        assert_ne!(left_ticket, right_ticket);
        let left_before = left.accounting();
        let right_before = right.accounting();

        assert!(!right.cancel(OWNER, left_ticket));
        assert_eq!(right.take_ready(OWNER, left_ticket), Err(Error::Stale));
        assert_eq!(right.take_ready(OTHER_GENERATION, right_ticket), Err(Error::Stale));
        assert!(!right.cancel(OTHER_GENERATION, right_ticket));
        assert_eq!(left.accounting(), left_before);
        assert_eq!(right.accounting(), right_before);

        assert!(right.cancel(OWNER, right_ticket));
        assert_eq!(right.accounting().pending_records, 0);
        assert_eq!(left.accounting(), left_before);
        assert_eq!(left.take_ready(OWNER, left_ticket), Ok(None));
    }

    #[test]
    fn sink_tickets_are_descriptor_scoped_and_stale_attempts_are_atomic() {
        let mut left = BufferedStdio::new(1, 16, 1, 16).unwrap();
        let mut right = BufferedStdio::new(1, 16, 1, 16).unwrap();
        assert_eq!(left.admit(OWNER, "left"), Ok(Admission::Accepted));
        assert_eq!(right.admit(OWNER, "right"), Ok(Admission::Accepted));
        let (left_ticket, left_payload) = left.take_sink().unwrap();
        let (right_ticket, right_payload) = right.take_sink().unwrap();
        assert_eq!(left_payload, "left");
        assert_eq!(right_payload, "right");

        let left_before = left.accounting();
        let right_before = right.accounting();
        assert_eq!(right.finish_sink(left_ticket, true), Err(Error::Stale));
        assert_eq!(left.finish_sink(right_ticket, true), Err(Error::Stale));
        assert_eq!(left.accounting(), left_before);
        assert_eq!(right.accounting(), right_before);

        assert_eq!(left.finish_sink(left_ticket, true), Ok(()));
        assert_eq!(right.finish_sink(right_ticket, true), Ok(()));
        assert!(left.drained());
        assert!(right.drained());
    }
}
