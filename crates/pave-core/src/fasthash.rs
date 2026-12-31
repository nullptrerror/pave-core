// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

//! A fast hasher for maps keyed by numbers (pixels, leaf addresses) or short strings, where
//! std's SipHash dominates lookups made for every pixel: FxHash's step per word, finished
//! by MurmurHash3's fmix64 so that the low bits (the table's index) depend on every bit.
use std::hash::{BuildHasherDefault, Hasher};

#[derive(Default, Clone, Copy)]
pub struct FastHasher(u64);

impl FastHasher {
    #[inline]
    fn add(&mut self, word: u64) {
        self.0 = (self.0.rotate_left(5) ^ word).wrapping_mul(0x517c_c1b7_2722_0a95);
    }
}

impl Hasher for FastHasher {
    fn write(&mut self, bytes: &[u8]) {
        let (words, rest) = bytes.as_chunks::<8>();
        for &w in words {
            self.add(u64::from_le_bytes(w));
        }
        if !rest.is_empty() {
            let mut last = [0u8; 8];
            last[..rest.len()].copy_from_slice(rest);
            self.add(u64::from_le_bytes(last) ^ ((rest.len() as u64) << 56));
        }
    }
    #[inline]
    fn write_u8(&mut self, n: u8) {
        self.add(n as u64);
    }
    #[inline]
    fn write_u16(&mut self, n: u16) {
        self.add(n as u64);
    }
    #[inline]
    fn write_u32(&mut self, n: u32) {
        self.add(n as u64);
    }
    #[inline]
    fn write_u64(&mut self, n: u64) {
        self.add(n);
    }
    #[inline]
    fn write_usize(&mut self, n: usize) {
        self.add(n as u64);
    }
    #[inline]
    fn write_i32(&mut self, n: i32) {
        self.add(n as u32 as u64);
    }
    #[inline]
    fn write_i64(&mut self, n: i64) {
        self.add(n as u64);
    }
    #[inline]
    fn finish(&self) -> u64 {
        let mut h = self.0;
        h ^= h >> 33;
        h = h.wrapping_mul(0xff51_afd7_ed55_8ccd);
        h ^= h >> 33;
        h = h.wrapping_mul(0xc4ce_b9fe_1a85_ec53);
        h ^ (h >> 33)
    }
}

pub type FastMap<K, V> = std::collections::HashMap<K, V, BuildHasherDefault<FastHasher>>;
pub type FastSet<K> = std::collections::HashSet<K, BuildHasherDefault<FastHasher>>;

/// Compact in-place Shell sort (Ciura gap sequence) for small-to-medium internal slices where
/// avoiding Rust stdlib's large `driftsort`/`ipnsort` monomorphizations reduces WebAssembly code
/// size while keeping near-linear runtime and pure insertion-sort speed on tiny slices (`<= 16`).
pub(crate) fn shell_sort_by<T, F>(slice: &mut [T], mut cmp: F)
where
    F: FnMut(&T, &T) -> std::cmp::Ordering,
{
    let n = slice.len();
    if n < 2 {
        return;
    }
    for &gap in &[701, 301, 132, 57, 23, 10, 4, 1] {
        if gap >= n {
            continue;
        }
        for i in gap..n {
            let mut j = i;
            while j >= gap && cmp(&slice[j - gap], &slice[j]).is_gt() {
                slice.swap(j - gap, j);
                j -= gap;
            }
        }
    }
}

/// Sorts index values `0..weights.len()` in descending order of `weights[idx]`, breaking ties by
/// ascending index. Shared across page-scheduling loops so only one sort monomorphization exists.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn sort_indices_by_weight_desc(order: &mut [usize], weights: &[usize]) {
    shell_sort_by(order, |&a, &b| {
        weights[b].cmp(&weights[a]).then_with(|| a.cmp(&b))
    });
}
