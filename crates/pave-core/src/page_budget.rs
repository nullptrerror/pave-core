// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

//! How much page content one scan keeps. Pages can share a content stream, so a small file can
//! describe more drawn objects than fit into memory.

use crate::content_model::PageContent;
use std::collections::BTreeMap;

/// Estimated bytes for the content of all pages. WebAssembly can address 4 GB.
pub const MAX_KEPT_BYTES: u64 = 2 << 30;

/// Why a page past the limit was not read.
pub const DOCUMENT_LIMIT: &str = "document content limit";

/// Memory that the content of `page` takes, roughly. It only counts what the file draws, so it is
/// the same on every platform.
pub fn cost(page: &PageContent) -> u64 {
    let glyphs: usize = page.leaves.iter().map(|l| l.strings.items().len()).sum();
    let records = page.leaves.len() + page.marked.len();
    records as u64 * 1000 + glyphs as u64 * 125
}

/// Keeps the pages from the first on until their content passes the limit. Pages can be added in
/// any order and the same ones are kept.
pub struct PageBudget {
    limit: u64,
    costs: BTreeMap<usize, u64>,
    total: u64,
    end: usize,
}

impl PageBudget {
    pub fn new(limit: u64) -> Self {
        Self {
            limit,
            costs: BTreeMap::new(),
            total: 0,
            end: usize::MAX,
        }
    }

    /// The first page that is not kept.
    pub fn end(&self) -> usize {
        self.end
    }

    /// Whether `page` is still to be kept.
    pub fn keeps(&self, page: usize) -> bool {
        page < self.end
    }

    /// Adds a page that was read. A page is dropped once the pages before it pass the limit.
    pub fn add(&mut self, page: usize, cost: u64) {
        if !self.keeps(page) {
            return;
        }
        self.costs.insert(page, cost);
        self.total += cost;
        while let Some(last) = self.costs.last_entry() {
            let before = self.total - last.get();
            if before <= self.limit {
                break;
            }
            self.total = before;
            self.end = *last.key();
            last.remove();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_same_pages_are_kept_in_any_order() {
        let costs = [5, 0, 70, 20, 10, 1, 0, 300, 2];
        let kept = |order: &[usize]| {
            let mut budget = PageBudget::new(100);
            for &page in order {
                if budget.keeps(page) {
                    budget.add(page, costs[page]);
                }
            }
            (0..costs.len()).filter(|&p| budget.keeps(p)).count()
        };
        let mut order: Vec<usize> = (0..costs.len()).collect();
        assert_eq!(kept(&order), 5);
        order.reverse();
        assert_eq!(kept(&order), 5);
        let mut seed = 7;
        for _ in 0..200 {
            for i in (1..order.len()).rev() {
                seed = (seed * 1_103_515_245 + 12_345) % (1 << 31);
                order.swap(i, seed / 65_536 % (i + 1));
            }
            assert_eq!(kept(&order), 5, "{order:?}");
        }
    }

    #[test]
    fn little_more_than_the_limit_is_held() {
        let mut budget = PageBudget::new(100);
        for page in (0..1000).rev() {
            if budget.keeps(page) {
                budget.add(page, 30);
            }
            assert!(budget.total <= 130);
        }
        assert_eq!(budget.end, 4);
    }
}
