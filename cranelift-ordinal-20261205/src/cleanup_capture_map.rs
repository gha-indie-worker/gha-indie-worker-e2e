//! Checked scalar cleanup capture ordinals, independent of physical frame slots.
//! Host arithmetic only; does not authorize dispatch or resource destruction.
#![forbid(unsafe_code)]
pub const fn prefix(count: usize) -> Option<u64> {
    match count {
        0..=63 => Some((1u64 << count) - 1),
        64 => Some(u64::MAX),
        _ => None,
    }
}

pub const fn valid(capacity: usize, mask: u64) -> bool {
    match prefix(capacity) {
        Some(limit) => mask & !limit == 0 && mask & mask.wrapping_add(1) == 0,
        None => false,
    }
}

pub const fn next_init(capacity: usize, mask: u64) -> Option<usize> {
    if !valid(capacity, mask) { return None; }
    let count = mask.count_ones() as usize;
    if count < capacity { Some(count) } else { None }
}

pub const fn next_drop(capacity: usize, mask: u64) -> Option<usize> {
    if !valid(capacity, mask) { return None; }
    (mask.count_ones() as usize).checked_sub(1)
}

pub const fn complete(capacity: usize, mask: u64) -> bool {
    valid(capacity, mask) && next_init(capacity, mask).is_none()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn compare(cap: usize, mask: u64) {
        let mut n = 0;
        let mut hole = false;
        let mut ok = cap <= 64;
        for bit in 0..64 {
            if mask & (1u64 << bit) != 0 {
                if hole || bit >= cap { ok = false; }
                n += 1;
            } else {
                hole = true;
            }
        }
        assert_eq!(valid(cap, mask), ok);
        assert_eq!(next_init(cap, mask), if ok && n < cap { Some(n) } else { None });
        assert_eq!(next_drop(cap, mask), if ok && n > 0 { Some(n - 1) } else { None });
        assert_eq!(complete(cap, mask), ok && n == cap);
    }

    #[test]
    fn exhaustive_parity() {
        let mut cases = 0;
        for cap in 0..=16 {
            for mask in 0..=u16::MAX as u64 {
                compare(cap, mask);
                cases += 1;
            }
        }
        for cap in 0..=64 {
            let mut mask = 0;
            for k in 0..=cap {
                assert_eq!(prefix(k), Some(mask));
                compare(cap, mask);
                cases += 1;
                for bit in 0..64 {
                    compare(cap, mask ^ (1u64 << bit));
                    cases += 1;
                }
                if k < cap { mask |= 1u64 << k; }
            }
        }
        for cap in [65, usize::MAX] {
            assert_eq!(prefix(cap), None);
            compare(cap, 0);
            compare(cap, 1);
            compare(cap, u64::MAX);
            cases += 3;
        }
        assert_eq!(cases, 1_253_543);
        println!("CRANELIFT_CAPTURE_MAP_PARITY cases={cases}");
    }

    #[test]
    fn full_width_and_reverse_drop_do_not_wrap() {
        assert_eq!(prefix(64), Some(u64::MAX));
        assert_eq!(next_init(64, u64::MAX), None);
        assert_eq!(next_drop(64, u64::MAX), Some(63));
        assert_eq!(next_drop(0, 0), None);
        assert_eq!(next_init(64, 0), Some(0));
        assert_eq!(next_init(64, 0b101), None);
        assert_eq!(next_drop(64, 0b101), None);
    }
}
