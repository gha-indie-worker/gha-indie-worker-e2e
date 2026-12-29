//! Signed-boundary adapter for the independent scan oracle.
//! Exercise the actual compiler-host implementation, not a copied algorithm.
#[path = "../../src/cleanup_capture_map.rs"]
mod actual;
pub fn prefix(count: i32) -> Option<u64> {
    actual::prefix(usize::try_from(count).ok()?)
}
pub fn valid(capacity: i32, mask: u64) -> bool {
    usize::try_from(capacity).is_ok_and(|cap| actual::valid(cap, mask))
}
pub fn next_init(capacity: i32, mask: u64) -> Option<u32> {
    actual::next_init(usize::try_from(capacity).ok()?, mask)
        .and_then(|n| u32::try_from(n).ok())
}
pub fn next_drop(capacity: i32, mask: u64) -> Option<u32> {
    actual::next_drop(usize::try_from(capacity).ok()?, mask)
        .and_then(|n| u32::try_from(n).ok())
}
pub fn complete(capacity: i32, mask: u64) -> bool {
    usize::try_from(capacity).is_ok_and(|cap| actual::complete(cap, mask))
}
