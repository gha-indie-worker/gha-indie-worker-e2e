//! Trusted host multi-pool accounting candidate, not an allocator or guest ABI.
//! Receipt lifetime scopes identity to the live ledger. No implicit Drop refund.
#[cfg(feature = "loom")]
use loom::sync::Mutex;
#[cfg(not(feature = "loom"))]
use std::sync::Mutex;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LedgerError {
    EmptySelection,
    Exhausted,
    InvalidReceipt,
    Poisoned,
}
#[derive(Debug, Clone, Copy)]
struct Entry<const P: usize> {
    charges: [u64; P],
    generation: u64,
    active: bool,
}
#[derive(Debug)]
struct State<const P: usize, const S: usize> {
    used: [u64; P],
    entries: [Entry<P>; S],
}
#[derive(Debug)]
pub struct Ledger<const P: usize, const S: usize> {
    caps: [u64; P],
    state: Mutex<State<P, S>>,
}
#[derive(Debug)]
#[must_use]
pub struct Receipt<'a, const P: usize, const S: usize> {
    ledger: &'a Ledger<P, S>,
    slot: usize,
    generation: u64,
}
impl<const P: usize, const S: usize> Ledger<P, S> {
    pub fn new(caps: [u64; P]) -> Self {
        assert!(P > 0 && S > 0);
        Self {
            caps,
            state: Mutex::new(State {
                used: [0; P],
                entries: [Entry { charges: [0; P], generation: 1, active: false }; S],
            }),
        }
    }
    pub fn used(&self) -> Result<[u64; P], LedgerError> {
        Ok(self.state.lock().map_err(|_| LedgerError::Poisoned)?.used)
    }
    pub fn reserve(&self, request: [Option<u64>; P]) -> Result<Receipt<'_, P, S>, LedgerError> {
        if !request.iter().any(Option::is_some) {
            return Err(LedgerError::EmptySelection);
        }
        let mut state = self.state.lock().map_err(|_| LedgerError::Poisoned)?;
        for (p, amount) in request.iter().enumerate() {
            if amount.unwrap_or(0) > self.caps[p] - state.used[p] {
                return Err(LedgerError::Exhausted);
            }
        }
        let s = state.entries.iter().position(|e| !e.active && e.generation != u64::MAX)
            .ok_or(LedgerError::Exhausted)?;
        let generation = state.entries[s].generation;
        for (p, amount) in request.iter().enumerate() {
            let amount = amount.unwrap_or(0);
            state.entries[s].charges[p] = amount;
            state.used[p] += amount;
        }
        state.entries[s].active = true;
        Ok(Receipt { ledger: self, slot: s, generation })
    }
    /// Trusted caller must establish physical reclaim first. Repeated/foreign
    /// acknowledgements are rejected without altering any pool.
    pub fn acknowledge_reclaim(&self, receipt: &Receipt<'_, P, S>) -> Result<(), LedgerError> {
        if !std::ptr::eq(self, receipt.ledger) {
            return Err(LedgerError::InvalidReceipt);
        }
        let mut state = self.state.lock().map_err(|_| LedgerError::Poisoned)?;
        let e = state.entries[receipt.slot];
        if !e.active || e.generation != receipt.generation {
            return Err(LedgerError::InvalidReceipt);
        }
        for (p, charge) in e.charges.iter().enumerate() {
            state.used[p] -= charge;
        }
        state.entries[receipt.slot] = Entry {
            charges: [0; P], generation: e.generation + 1, active: false,
        };
        Ok(())
    }
}

#[cfg(all(test, not(feature = "loom")))]
mod tests {
    use super::*;
    #[test]
    fn boundary_atomicity_and_receipt_identity() {
        let l = Ledger::<3, 2>::new([u64::MAX, 4, 5]);
        let foreign = Ledger::<3, 2>::new([u64::MAX, 4, 5]);
        assert_eq!(l.reserve([None; 3]).unwrap_err(), LedgerError::EmptySelection);
        let a = l.reserve([Some(u64::MAX), Some(3), None]).unwrap();
        assert_eq!(l.used(), Ok([u64::MAX, 3, 0]));
        assert_eq!(l.reserve([Some(0), Some(2), Some(3)]).unwrap_err(), LedgerError::Exhausted);
        assert_eq!(l.reserve([Some(1), Some(0), Some(0)]).unwrap_err(), LedgerError::Exhausted);
        assert_eq!(l.used(), Ok([u64::MAX, 3, 0]));
        let b = l.reserve([None, Some(1), Some(5)]).unwrap();
        assert_eq!(l.reserve([Some(0); 3]).unwrap_err(), LedgerError::Exhausted);
        assert_eq!(foreign.acknowledge_reclaim(&a), Err(LedgerError::InvalidReceipt));
        assert_eq!(foreign.used(), Ok([0; 3]));
        l.acknowledge_reclaim(&a).unwrap();
        let z = l.reserve([Some(0), None, None]).unwrap();
        assert_eq!(l.acknowledge_reclaim(&a), Err(LedgerError::InvalidReceipt));
        assert_eq!(l.used(), Ok([0, 1, 5]));
        l.acknowledge_reclaim(&z).unwrap();
        l.acknowledge_reclaim(&b).unwrap();
        assert_eq!(l.used(), Ok([0; 3]));
    }
    #[test]
    fn slot_exhaustion_retires_without_wrap() {
        let l = Ledger::<2, 1>::new([u64::MAX, 2]);
        l.state.lock().unwrap().entries[0].generation = u64::MAX - 1;
        let r = l.reserve([Some(u64::MAX), Some(2)]).unwrap();
        l.acknowledge_reclaim(&r).unwrap();
        assert_eq!(l.used(), Ok([0; 2]));
        assert_eq!(l.reserve([Some(1), None]).unwrap_err(), LedgerError::Exhausted);
        assert_eq!(l.acknowledge_reclaim(&r), Err(LedgerError::InvalidReceipt));
    }
    #[test]
    fn overlapping_concurrent_requests() {
        use std::sync::Barrier;
        for _ in 0..128 {
            let l = Ledger::<3, 2>::new([2, 2, 2]);
            let start = Barrier::new(2);
            let held = Barrier::new(2);
            std::thread::scope(|s| {
                let worker = |request, expected| {
                    start.wait();
                    let r = l.reserve(request);
                    held.wait();
                    match r {
                        Ok(r) => {
                            assert_eq!(l.used(), Ok(expected));
                            l.acknowledge_reclaim(&r).unwrap();
                            1
                        }
                        Err(e) => { assert_eq!(e, LedgerError::Exhausted); 0 }
                    }
                };
                let a = s.spawn(move || worker([Some(2), Some(1), None], [2, 1, 0]));
                let b = s.spawn(move || worker([Some(1), None, Some(2)], [1, 0, 2]));
                assert_eq!(a.join().unwrap() + b.join().unwrap(), 1);
            });
            assert_eq!(l.used(), Ok([0; 3]));
        }
    }
    #[test]
    fn concurrent_duplicate_reclaim_exactly_once() {
        let l = Ledger::<2, 1>::new([2, 2]);
        let r = l.reserve([Some(2), Some(2)]).unwrap();
        std::thread::scope(|s| {
            let a = s.spawn(|| l.acknowledge_reclaim(&r));
            let b = s.spawn(|| l.acknowledge_reclaim(&r));
            let outcomes = [a.join().unwrap(), b.join().unwrap()];
            assert_eq!(outcomes.iter().filter(|x| x.is_ok()).count(), 1);
            assert_eq!(outcomes.iter().filter(|x| **x == Err(LedgerError::InvalidReceipt)).count(), 1);
        });
        assert_eq!(l.used(), Ok([0; 2]));
    }
}

#[cfg(all(test, feature = "loom"))]
mod loom_tests {
    use super::*;
    use loom::{sync::Arc, thread};
    #[test]
    fn overlapping_reservations_refine_whole_ledger() {
        loom::model(|| {
            let l = Arc::new(Ledger::<3, 2>::new([2, 2, 2]));
            let a = l.clone();
            let b = l.clone();
            let x = thread::spawn(move || {
                match a.reserve([Some(2), Some(1), None]) {
                    Ok(r) => {
                        assert_eq!(a.used(), Ok([2, 1, 0]));
                        thread::yield_now();
                        a.acknowledge_reclaim(&r).unwrap();
                        assert_eq!(a.acknowledge_reclaim(&r), Err(LedgerError::InvalidReceipt));
                    }
                    Err(e) => assert_eq!(e, LedgerError::Exhausted),
                }
            });
            let y = thread::spawn(move || {
                match b.reserve([Some(1), None, Some(2)]) {
                    Ok(r) => {
                        assert_eq!(b.used(), Ok([1, 0, 2]));
                        thread::yield_now();
                        b.acknowledge_reclaim(&r).unwrap();
                    }
                    Err(e) => assert_eq!(e, LedgerError::Exhausted),
                }
            });
            x.join().unwrap();
            y.join().unwrap();
            assert_eq!(l.used(), Ok([0; 3]));
        });
    }
    #[test]
    fn stale_reclaim_races_reused_slot_without_touching_successor() {
        loom::model(|| {
            let l = Arc::new(Ledger::<2, 1>::new([3, 5]));
            let old = l.reserve([Some(1), Some(2)]).unwrap();
            l.acknowledge_reclaim(&old).unwrap();
            let next_ledger = l.clone();
            let successor = thread::spawn(move || {
                let next = next_ledger.reserve([Some(3), Some(5)]).unwrap();
                assert_eq!(next_ledger.used(), Ok([3, 5]));
                thread::yield_now();
                assert_eq!(next_ledger.used(), Ok([3, 5]));
                next_ledger.acknowledge_reclaim(&next).unwrap();
            });
            assert_eq!(l.acknowledge_reclaim(&old), Err(LedgerError::InvalidReceipt));
            successor.join().unwrap();
            assert_eq!(l.used(), Ok([0, 0]));
            assert_eq!(l.acknowledge_reclaim(&old), Err(LedgerError::InvalidReceipt));
        });
    }
    #[test]
    fn disjoint_pools_and_foreign_receipts() {
        loom::model(|| {
            let l = Arc::new(Ledger::<2, 2>::new([2, 2]));
            let f = Arc::new(Ledger::<2, 2>::new([2, 2]));
            let a = l.clone();
            let b = l.clone();
            let foreign = f.clone();
            let x = thread::spawn(move || {
                let r = a.reserve([Some(2), None]).unwrap();
                assert_eq!(foreign.acknowledge_reclaim(&r), Err(LedgerError::InvalidReceipt));
                assert_eq!(a.used().unwrap()[0], 2);
                a.acknowledge_reclaim(&r).unwrap();
            });
            let y = thread::spawn(move || {
                let r = b.reserve([None, Some(2)]).unwrap();
                assert_eq!(b.used().unwrap()[1], 2);
                b.acknowledge_reclaim(&r).unwrap();
            });
            x.join().unwrap();
            y.join().unwrap();
            assert_eq!(l.used(), Ok([0; 2]));
            assert_eq!(f.used(), Ok([0; 2]));
        });
    }
}
