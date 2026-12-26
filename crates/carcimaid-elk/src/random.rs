//! SPDX-License-Identifier: MIT
//!
//! `java.util.Random` as GWT compiles it, plus GWT's merge sort. ELK's tie
//! breaking depends on both, down to the order comparators are called in.

/// Java's 48-bit linear congruential generator.
#[derive(Debug, Clone)]
pub struct JavaRandom {
    seed: u64,
}

const MULT: u64 = 0x5_DEEC_E66D;
const MASK: u64 = (1 << 48) - 1;

impl JavaRandom {
    pub fn new(seed: i64) -> Self {
        let mut r = JavaRandom { seed: 0 };
        r.set_seed(seed);
        r
    }

    pub fn set_seed(&mut self, seed: i64) {
        self.seed = (seed as u64 ^ MULT) & MASK;
    }

    fn next(&mut self, bits: u32) -> i32 {
        self.seed = self.seed.wrapping_mul(MULT).wrapping_add(0xB) & MASK;
        (self.seed >> (48 - bits)) as i32
    }

    pub fn next_bool(&mut self) -> bool {
        self.next(1) != 0
    }

    pub fn next_double(&mut self) -> f64 {
        let hi = (self.next(26) as u32 as u64) << 27;
        let lo = self.next(27) as u32 as u64;
        (hi + lo) as f64 / (1u64 << 53) as f64
    }

    /// Java's `nextFloat`, which GWT represents as a double.
    pub fn next_float(&mut self) -> f64 {
        f64::from(self.next(24)) / f64::from(1 << 24)
    }

    pub fn next_long(&mut self) -> i64 {
        let hi = i64::from(self.next(32));
        let lo = i64::from(self.next(32));
        (hi << 32).wrapping_add(lo)
    }

    /// A value in `0..n`; `n` must be positive.
    pub fn next_int(&mut self, n: usize) -> usize {
        let bits = self.next(31) as u64;
        let n = n.max(1) as u64;
        if n.is_power_of_two() {
            ((n * bits) >> 31) as usize
        } else {
            (bits % n) as usize
        }
    }
}

/// GWT's `Collections.sort`: insertion sort below seven elements, merge sort
/// above. `cmp` returns whether its first argument sorts after its second.
/// Some of ELK's comparators are not transitive, so the algorithm matters.
pub fn java_sort<T: Copy>(v: &mut [T], cmp: &mut impl FnMut(T, T) -> std::cmp::Ordering) {
    let len = v.len();
    if len < 7 {
        for i in 1..len {
            let mut j = i;
            while j > 0 && cmp(v[j - 1], v[j]).is_gt() {
                v.swap(j - 1, j);
                j -= 1;
            }
        }
        return;
    }
    let mid = len / 2;
    java_sort(&mut v[..mid], cmp);
    java_sort(&mut v[mid..], cmp);
    if cmp(v[mid - 1], v[mid]).is_le() {
        return;
    }
    let src = v.to_vec();
    let (mut lo, mut hi) = (0, mid);
    for slot in v.iter_mut() {
        if hi >= len || (lo < mid && cmp(src[lo], src[hi]).is_le()) {
            *slot = src[lo];
            lo += 1;
        } else {
            *slot = src[hi];
            hi += 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_java_random() {
        let mut r = JavaRandom::new(1);
        assert_eq!(r.next_long(), -4964420948893066024);
        let mut r = JavaRandom::new(42);
        assert_eq!(r.next_int(10), 0);
        assert_eq!(r.next_int(10), 3);
    }

    #[test]
    fn sorts_stably() {
        let mut v: Vec<(i32, i32)> = (0..20).map(|i| (i % 4, i)).collect();
        java_sort(&mut v, &mut |a, b| a.0.cmp(&b.0));
        let mut want = v.clone();
        want.sort();
        assert_eq!(v, want);
    }
}
