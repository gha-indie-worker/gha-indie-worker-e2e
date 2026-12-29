#[path = "../src/multi_pool_reservation_ledger_v1.rs"]
mod multi_pool_reservation_ledger_v1;
#[path = "../src/multi_pool_scoped_allocation_v1.rs"]
mod multi_pool_scoped_allocation_v1;
use multi_pool_reservation_ledger_v1::Ledger;
use multi_pool_scoped_allocation_v1::ScopedAllocation;
fn main() {
    let l=Ledger::<1,1>::new([8]);
    let escaped;
    {
        let scope=ScopedAllocation::new(&l,[Some(8)]).unwrap();
        escaped=scope.data(0).unwrap();
    }
    println!("{}",escaped[0]); // must fail E0597
}
