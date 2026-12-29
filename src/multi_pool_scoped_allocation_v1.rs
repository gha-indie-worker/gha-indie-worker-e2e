//! Scoped native host backing for the fixed multi-pool ledger.
//! Not guest allocation lowering. Counts requested payload bytes, not allocator
//! overhead/RSS. Safe slices borrow the scope; the ledger outlives its receipt.
use crate::multi_pool_reservation_ledger_v1::{Ledger, LedgerError, Receipt};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AllocationError {
    Ledger(LedgerError),
    SizeNotRepresentable,
    BackingUnavailable,
}

#[must_use]
pub struct ScopedAllocation<'a, const P: usize, const S: usize> {
    ledger: &'a Ledger<P, S>,
    receipt: Receipt<'a, P, S>,
    backing: [Vec<u8>; P],
}

impl<'a, const P: usize, const S: usize> ScopedAllocation<'a, P, S> {
    /// Reserve the entire vector before any allocation. If any backing fails,
    /// already allocated buffers are dropped before acknowledging the receipt.
    pub fn new(ledger: &'a Ledger<P, S>, request: [Option<u64>; P]) -> Result<Self, AllocationError> {
        Self::new_with(ledger, request, |size| {
            let mut bytes = Vec::new();
            bytes.try_reserve_exact(size).map_err(|_| AllocationError::BackingUnavailable)?;
            bytes.resize(size, 0);
            Ok(bytes)
        })
    }

    // Private injection point; only the standard allocator is exposed publicly.
    fn new_with(
        ledger: &'a Ledger<P, S>,
        request: [Option<u64>; P],
        mut allocate: impl FnMut(usize) -> Result<Vec<u8>, AllocationError>,
    ) -> Result<Self, AllocationError> {
        let mut sizes = [0usize; P];
        for (i, amount) in request.iter().enumerate() {
            let size = usize::try_from(amount.unwrap_or(0))
                .map_err(|_| AllocationError::SizeNotRepresentable)?;
            if size > isize::MAX as usize { return Err(AllocationError::SizeNotRepresentable); }
            sizes[i] = size;
        }
        let receipt = ledger.reserve(request).map_err(AllocationError::Ledger)?;
        let mut scope = Self { ledger, receipt, backing: std::array::from_fn(|_| Vec::new()) };
        for (i, size) in sizes.into_iter().enumerate() {
            if size != 0 {
                let bytes = allocate(size)?;
                if bytes.len() != size { return Err(AllocationError::BackingUnavailable); }
                scope.backing[i] = bytes;
            }
        }
        Ok(scope)
    }

    pub fn data(&self, pool: usize) -> Option<&[u8]> {
        self.backing.get(pool).filter(|b| !b.is_empty()).map(Vec::as_slice)
    }

    pub fn data_mut(&mut self, pool: usize) -> Option<&mut [u8]> {
        self.backing.get_mut(pool).filter(|b| !b.is_empty()).map(Vec::as_mut_slice)
    }
}

impl<const P: usize, const S: usize> Drop for ScopedAllocation<'_, P, S> {
    fn drop(&mut self) {
        // Taking an empty Vec is allocation-free. Complete each deallocation
        // before relinquishing the vector charge, even during unwinding.
        for buffer in &mut self.backing { drop(std::mem::take(buffer)); }
        if self.ledger.acknowledge_reclaim(&self.receipt).is_err() {
            // A failed accounting settlement is not a recoverable clean exit.
            std::process::abort();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exhaustive_partial_failures_and_peer_preservation() {
        let mut cases = 0; let mut accepted = 0; let mut failed = 0;
        let mut allocations = 0;
        for mask in 1..8 {
            for a in 1..=3 { for b in 1..=3 { for c in 1..=3 {
                for fail in 0..=3 {
                    let l = Ledger::<3, 2>::new([4; 3]);
                    let peer = l.reserve([Some(1); 3]).unwrap();
                    let sizes = [a,b,c];
                    let req = std::array::from_fn(|i| (mask & (1 << i) != 0).then_some(sizes[i]));
                    let charge = req.map(|x| x.unwrap_or(0));
                    let expected = charge.map(|x| x+1);
                    let selected = req.iter().filter(|x| x.is_some()).count();
                    let mut attempts = 0;
                    let result = ScopedAllocation::new_with(&l, req, |n| {
                        assert_eq!(l.used(), Ok(expected));
                        attempts += 1;
                        if attempts == fail { return Err(AllocationError::BackingUnavailable); }
                        allocations += 1;
                        Ok(vec![0; n])
                    });
                    let ok = fail == 0 || fail > selected;
                    assert_eq!(result.is_ok(), ok);
                    assert_eq!(attempts, if ok { selected } else { fail });
                    if ok {
                        let mut scope = result.unwrap();
                        for (p,n) in charge.into_iter().enumerate() {
                            assert_eq!(scope.data(p).map(<[u8]>::len), (n != 0).then_some(n as usize));
                            if let Some(bytes) = scope.data_mut(p) {
                                assert!(bytes.iter().all(|x| *x == 0));
                                bytes[0] = 42;
                                let last = bytes.len()-1;
                                bytes[last] = 17;
                            }
                        }
                        assert!(scope.data(3).is_none());
                        accepted += 1;
                    } else {
                        assert_eq!(result.err(), Some(AllocationError::BackingUnavailable));
                        failed += 1;
                    }
                    assert_eq!(l.used(), Ok([1; 3]));
                    l.acknowledge_reclaim(&peer).unwrap();
                    assert_eq!(l.used(), Ok([0; 3]));
                    cases += 1;
                }
            }}}
        }
        assert_eq!((cases,accepted,failed,allocations),(756,432,324,810));
        println!("RUST_SCOPED_ALLOC_PASS cases={cases} success={accepted} rollback={failed} allocations={allocations}");
    }
    #[test]
    fn denials_and_zero_charge_never_allocate() {
        let l=Ledger::<2,1>::new([4,4]);
        let no=|_| -> Result<Vec<u8>,AllocationError> { panic!("unexpected allocation") };
        assert_eq!(ScopedAllocation::new_with(&l,[None,None],no).err(),Some(AllocationError::Ledger(LedgerError::EmptySelection)));
        assert_eq!(ScopedAllocation::new_with(&l,[Some(5),None],no).err(),Some(AllocationError::Ledger(LedgerError::Exhausted)));
        assert_eq!(ScopedAllocation::new_with(&l,[Some(u64::MAX),None],no).err(),Some(AllocationError::SizeNotRepresentable));
        let zero=ScopedAllocation::new_with(&l,[Some(0),None],no).unwrap();
        assert!(zero.data(0).is_none());
        assert_eq!(ScopedAllocation::new_with(&l,[Some(0),Some(0)],no).err(),Some(AllocationError::Ledger(LedgerError::Exhausted)));
        drop(zero);
        assert_eq!(l.used(),Ok([0,0]));
    }
    #[test]
    fn actual_backing_and_unwind() {
        let l=Ledger::<2,1>::new([16,16]);
        let caught=std::panic::catch_unwind(||{
            let mut s=ScopedAllocation::new(&l,[Some(16),Some(8)]).unwrap();
            assert_eq!(l.used(),Ok([16,8]));
            assert_eq!(s.data(0),Some(&[0u8;16][..]));
            s.data_mut(1).unwrap()[7]=9;
            assert_eq!(s.data(1).unwrap()[7],9);
            panic!("body failure");
        });
        assert!(caught.is_err());
        assert_eq!(l.used(),Ok([0,0]));
    }
    #[test]
    fn allocator_panic_and_wrong_size() {
        let l=Ledger::<2,1>::new([4,4]);
        let caught=std::panic::catch_unwind(||{
            let mut count=0;
            let _=ScopedAllocation::new_with(&l,[Some(4),Some(4)],|n|{
                count += 1;
                if count == 2 { panic!("injected allocator panic"); }
                Ok(vec![0;n])
            });
        });
        assert!(caught.is_err());
        assert_eq!(l.used(),Ok([0,0]));
        assert_eq!(ScopedAllocation::new_with(&l,[Some(4),Some(4)],|_|Ok(vec![0;1])).err(),Some(AllocationError::BackingUnavailable));
        assert_eq!(l.used(),Ok([0,0]));
    }
}
