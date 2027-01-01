// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

//! Values by character code or CID, as CMaps and the widths of composite fonts give them: for
//! single codes and for ranges. A few bytes can name every code, so large ranges stay ranges.

use crate::fasthash::FastMap;
use std::collections::BinaryHeap;

/// Codes for which a value is stored, besides four for each entry.
const STORED_CODES: u64 = 64;

/// What a range of codes stands for.
pub(crate) trait RangeValue {
    type At: Clone;
    /// The value `offset` codes after the first.
    fn at(&self, offset: u32) -> Self::At;
}

impl RangeValue for f64 {
    type At = f64;
    fn at(&self, _: u32) -> f64 {
        *self
    }
}

impl RangeValue for [f64; 3] {
    type At = [f64; 3];
    fn at(&self, _: u32) -> [f64; 3] {
        *self
    }
}

/// Maximum code stored in a flat O(1) lookup table instead of a hash map.
const DENSE_MAX_CODE: u32 = 511;

#[derive(Clone)]
pub(crate) enum ByCode<V: RangeValue> {
    /// Low-code fonts (most simple and subset composite fonts): direct array index by code.
    Dense(Box<[Option<V::At>]>),
    /// Sparse or higher-code fonts: hash map by code.
    Stored(FastMap<u32, V::At>),
    /// With large ranges: first code and value of each.
    Ranges(CodeRanges, Vec<(u32, V)>),
}

impl<V: RangeValue> Default for ByCode<V> {
    fn default() -> Self {
        Self::Dense(Box::new([]))
    }
}

impl<V: RangeValue> ByCode<V> {
    /// `entries` are first code, last code and value. A later one replaces those before it.
    pub fn new(entries: Vec<(u32, u32, V)>) -> Self {
        let codes = |e: &(u32, u32, V)| {
            if e.0 <= e.1 {
                u64::from(e.1 - e.0) + 1
            } else {
                0
            }
        };
        if entries.iter().map(codes).sum::<u64>() <= STORED_CODES + 4 * entries.len() as u64 {
            let max_code = entries.iter().filter(|e| e.0 <= e.1).map(|e| e.1).max();
            let Some(max_code) = max_code else {
                return Self::Dense(Box::new([]));
            };
            if max_code <= DENSE_MAX_CODE {
                let mut table = vec![None; max_code as usize + 1];
                for (first, last, value) in &entries {
                    if first <= last {
                        for code in *first..=*last {
                            table[code as usize] = Some(value.at(code - first));
                        }
                    }
                }
                return Self::Dense(table.into_boxed_slice());
            }
            let mut values = FastMap::default();
            for (first, last, value) in &entries {
                if first <= last {
                    values.extend((*first..=*last).map(|code| (code, value.at(code - first))));
                }
            }
            return Self::Stored(values);
        }
        let ranges = entries.iter().map(|e| (e.0.into(), e.1.into()));
        let ranges = CodeRanges::new(&ranges.collect::<Vec<_>>());
        Self::Ranges(ranges, entries.into_iter().map(|e| (e.0, e.2)).collect())
    }

    #[inline]
    pub fn get(&self, code: u32) -> Option<V::At> {
        match self {
            Self::Dense(table) => table.get(code as usize).cloned().flatten(),
            Self::Stored(values) => values.get(&code).cloned(),
            Self::Ranges(ranges, values) => {
                let (first, value) = &values[ranges.find(code.into())?];
                Some(value.at(code - first))
            }
        }
    }
}

/// Finds the last of many ranges, which can overlap, that holds a code.
#[derive(Clone, Default)]
pub(crate) struct CodeRanges {
    /// First code, last code and number of the range, sorted; no code is in two of them.
    parts: Vec<(u64, u64, u32)>,
}

impl CodeRanges {
    /// `ranges` are first and last code.
    pub fn new(ranges: &[(u64, u64)]) -> Self {
        let mut order: Vec<u32> = (0..ranges.len() as u32)
            .filter(|&i| ranges[i as usize].0 <= ranges[i as usize].1)
            .collect();
        order.sort_by_key(|&i| ranges[i as usize].0);
        let mut order = order.into_iter().peekable();
        let mut parts: Vec<(u64, u64, u32)> = Vec::new();
        // Ranges that start at or before `at`, the last one of the list first.
        let mut open = BinaryHeap::new();
        let mut at = 0;
        loop {
            while let Some(i) = order.next_if(|&i| ranges[i as usize].0 <= at) {
                open.push(i);
            }
            let next = order.peek().map(|&i| ranges[i as usize].0);
            let Some(&range) = open.peek() else {
                let Some(next) = next else {
                    return Self { parts };
                };
                at = next;
                continue;
            };
            let last = ranges[range as usize].1;
            if last < at {
                open.pop();
                continue;
            }
            let end = next.map_or(last, |next| last.min(next - 1));
            match parts.last_mut() {
                Some(part) if part.2 == range && part.1 + 1 == at => part.1 = end,
                _ => parts.push((at, end, range)),
            }
            at = end + 1;
        }
    }

    pub fn find(&self, code: u64) -> Option<usize> {
        let after = self.parts.partition_point(|part| part.1 < code);
        let part = self.parts.get(after)?;
        (part.0 <= code).then_some(part.2 as usize)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_last_range_with_a_code_applies() {
        // Every arrangement of a few ranges, against the plain definition.
        let mut seed = 7u64;
        let mut random = |below: u64| {
            seed = seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            (seed >> 33) % below
        };
        for _ in 0..2000 {
            let ranges: Vec<(u64, u64)> =
                (0..random(8)).map(|_| (random(20), random(20))).collect();
            let found = CodeRanges::new(&ranges);
            for code in 0..22 {
                let expected = ranges.iter().rposition(|r| (r.0..=r.1).contains(&code));
                assert_eq!(found.find(code), expected, "{code} in {ranges:?}");
            }
            let sorted = found.parts.windows(2).all(|p| p[0].1 < p[1].0);
            assert!(
                sorted && found.parts.len() <= 2 * ranges.len(),
                "{ranges:?}"
            );
        }
    }

    #[test]
    fn large_ranges_stay_ranges() {
        let all = (0, u32::MAX, 500.);
        let widths = ByCode::new(vec![all, (7, 9, 600.), (8, 8, 700.), (12, 11, 1.)]);
        assert!(matches!(widths, ByCode::Ranges(..)));
        let expected = [
            (0, 500.),
            (7, 600.),
            (8, 700.),
            (9, 600.),
            (11, 500.),
            (u32::MAX, 500.),
        ];
        for (code, width) in expected {
            assert_eq!(widths.get(code), Some(width), "{code}");
        }
        let widths = ByCode::new(vec![(7, 9, 600.), (8, 8, 700.), (12, 11, 1.)]);
        assert!(matches!(widths, ByCode::Dense(_)));
        assert_eq!(
            [7, 8, 11].map(|c| widths.get(c)),
            [Some(600.), Some(700.), None]
        );
        let high = ByCode::new(vec![(1000, 1002, 600.), (1001, 1001, 700.)]);
        assert!(matches!(high, ByCode::Stored(_)));
        assert_eq!(
            [1000, 1001, 1003].map(|c| high.get(c)),
            [Some(600.), Some(700.), None]
        );
    }
}
