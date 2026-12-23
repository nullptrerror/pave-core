// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

//! How much page content one scan reads and keeps. A small file can decode to much content, and
//! pages can share a content stream. So there are limits for one page, for the pages that are read
//! at the same time, and for the document.

use crate::content_model::PageContent;
use std::cell::Cell;
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};

/// Estimated bytes for the content of all pages. The largest of about 12,000 documents takes
/// 463 MB. At this limit, a scan in WebAssembly takes up to 2.5 GB of the 4 GB that it can address.
pub const MAX_KEPT_BYTES: u64 = 3 << 29;

/// Estimated bytes for the content of one page. The largest of the pages in about 12,000 files
/// takes 83 MB.
pub const MAX_PAGE_BYTES: u64 = 512 << 20;

/// Estimated bytes for the pages that are read at the same time. One page alone can take more.
pub const MAX_READING_BYTES: u64 = 512 << 20;

/// Why a page past the limit was not read.
pub const DOCUMENT_LIMIT: &str = "document content limit";

/// Estimated bytes for an object that a page draws or a marked-content sequence.
pub const RECORD_BYTES: u64 = 1000;
/// Estimated bytes for a glyph.
pub const GLYPH_BYTES: u64 = 125;
/// Estimated bytes for a string of a text operation: while its page is read, and later.
pub const STRING_BYTES: u64 = 500;
/// Bytes for an object's reference to a clip path that applies to it.
pub const CLIP_USE_BYTES: u64 = 8;
const KEPT_STRING_BYTES: u64 = 75;

/// Memory that the content of `page` takes, roughly, without [`PageShare::extra`]. It only counts
/// what the file draws, so it is the same on every platform.
pub fn cost(page: &PageContent) -> u64 {
    let leaves = page.painted().map(|leaf| {
        leaf.strings.items().len() as u64 * GLYPH_BYTES
            + leaf.strings.len() as u64 * KEPT_STRING_BYTES
            + leaf.clip_shapes.len() as u64 * CLIP_USE_BYTES
    });
    let records = (page.painted_len() + page.marked.len()) as u64;
    let packed = page
        .painted()
        .next()
        .map_or(0, |leaf| leaf.raw.page_bytes());
    records * RECORD_BYTES + leaves.sum::<u64>() + packed as u64
}

/// Work for reading a page, in decoded bytes. An operation takes about as long as 8 of them.
pub fn work(decoded_bytes: usize, operations: usize) -> u64 {
    decoded_bytes as u64 + 8 * operations as u64
}

/// Work for reading all pages of a document whose streams have `stream_bytes`. The busiest of
/// about 12,000 files needs 48 million. Page content seldom decodes to 16 times its size, unless
/// pages share it.
pub fn max_work(stream_bytes: u64) -> u64 {
    (1 << 30) + 16 * stream_bytes
}

/// Keeps the pages from the first on until their content passes the limit. Pages can be added in
/// any order and the same ones are kept.
pub struct PageBudget {
    limit: u64,
    costs: BTreeMap<usize, u64>,
    total: u64,
    dropped: u64,
    end: usize,
}

impl PageBudget {
    pub fn new(limit: u64) -> Self {
        Self {
            limit,
            costs: BTreeMap::new(),
            total: 0,
            dropped: 0,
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

    /// Whether so much was read in vain that pages should now be read from the first on.
    pub fn wastes(&self) -> bool {
        self.dropped > self.limit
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
            self.dropped += last.get();
            self.total = before;
            self.end = *last.key();
            last.remove();
        }
    }
}

/// Room for the pages that are read at the same time.
pub struct Reading {
    limit: u64,
    state: Mutex<ReadingState>,
    changed: Condvar,
    /// The first page that will not be kept, as far as is known.
    end: AtomicUsize,
}

#[derive(Default)]
struct ReadingState {
    bytes: u64,
    pages: usize,
    waiting: usize,
    /// Whether one of the pages may go past the limit. The others wait until it is done.
    exceeded: bool,
}

impl Reading {
    pub fn new(limit: u64) -> Self {
        Self {
            limit,
            state: Mutex::default(),
            changed: Condvar::new(),
            end: AtomicUsize::new(usize::MAX),
        }
    }

    fn state(&self) -> MutexGuard<'_, ReadingState> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The pages from `end` on will not be kept, so nobody has to read them to their end.
    pub fn stop_at(&self, end: usize) {
        self.end.fetch_min(end, Ordering::Relaxed);
    }

    /// For one page, from before it is read until it is added to the pages that are kept.
    pub fn page(&self, page: usize) -> PageShare<'_> {
        self.state().pages += 1;
        PageShare {
            reading: self,
            page,
            bytes: Cell::new(SHARE_STEP),
            work: Cell::new(0),
            extra: Cell::new(0),
            exceeds: Cell::new(false),
        }
    }

    /// Takes more room for a page, once there is enough. If all pages wait for more, one of them
    /// goes past the limit, so that there is no deadlock. `exceeds`: this page does so already.
    /// Returns whether it does now.
    fn grow(&self, bytes: u64, exceeds: bool) -> bool {
        let mut state = self.state();
        state.waiting += 1;
        let mut exceeds_now = exceeds;
        while !exceeds_now && state.bytes + bytes > self.limit {
            if state.waiting == state.pages && !state.exceeded {
                state.exceeded = true;
                exceeds_now = true;
            } else {
                state = self
                    .changed
                    .wait(state)
                    .unwrap_or_else(PoisonError::into_inner);
            }
        }
        state.waiting -= 1;
        state.bytes += bytes;
        exceeds_now
    }

    fn release(&self, bytes: u64) {
        self.state().bytes -= bytes;
        self.changed.notify_all();
    }
}

/// What a page takes without asking, and the steps in which it asks for more.
pub const SHARE_STEP: u64 = 8 << 20;

/// The part of [`Reading`] that belongs to one page.
pub struct PageShare<'r> {
    reading: &'r Reading,
    page: usize,
    bytes: Cell<u64>,
    work: Cell<u64>,
    extra: Cell<u64>,
    exceeds: Cell<bool>,
}

impl PageShare<'_> {
    /// The page takes `bytes` by now. Waits for other pages if there is no room for more.
    /// Returns whether the page is still to be read.
    #[must_use]
    pub fn need(&self, bytes: u64) -> bool {
        let held = self.bytes.get();
        if bytes > held {
            let bytes = bytes.next_multiple_of(SHARE_STEP);
            let exceeds = self.reading.grow(bytes - held, self.exceeds.get());
            self.exceeds.set(exceeds);
            self.bytes.set(bytes);
        }
        self.page < self.reading.end.load(Ordering::Relaxed)
    }

    /// The page takes only `bytes` now.
    pub fn shrink(&self, bytes: u64) {
        let (held, bytes) = (self.bytes.get(), bytes.next_multiple_of(SHARE_STEP));
        if bytes < held {
            let bytes = bytes.max(SHARE_STEP);
            self.reading.release(held - bytes);
            self.bytes.set(bytes);
        }
    }

    pub fn held(&self) -> u64 {
        self.bytes.get()
    }

    /// Work that was done to read the page.
    pub fn work(&self) -> u64 {
        self.work.get()
    }

    pub fn add_work(&self, work: u64) {
        self.work.set(self.work.get() + work);
    }

    /// Estimated bytes to add to the [`cost`] of the page: for its clip paths, and for what was
    /// dropped because it was too much. Without the latter, any number of such pages would be read.
    pub fn extra(&self) -> u64 {
        self.extra.get()
    }

    pub fn add_extra(&self, bytes: u64) {
        self.extra.set(self.extra.get() + bytes);
    }
}

impl Drop for PageShare<'_> {
    fn drop(&mut self) {
        let mut state = self.reading.state();
        state.bytes -= self.bytes.get() - SHARE_STEP;
        state.pages -= 1;
        state.exceeded &= !self.exceeds.get();
        drop(state);
        self.reading.changed.notify_all();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pages_that_grow_wait_for_each_other_without_a_deadlock() {
        use std::sync::atomic::{AtomicU64, Ordering::SeqCst};
        const LIMIT: u64 = 10 * SHARE_STEP;
        let (reading, held, most) = (Reading::new(LIMIT), AtomicU64::new(0), AtomicU64::new(0));
        let largest = 8 * SHARE_STEP;
        std::thread::scope(|scope| {
            for thread in 0..8 {
                let (reading, held, most) = (&reading, &held, &most);
                scope.spawn(move || {
                    for page in 0..200 {
                        let share = reading.page(page);
                        let steps = (thread + page as u64) % 8 + 1;
                        for step in 1..steps {
                            assert!(share.need(step * SHARE_STEP + 1));
                            most.fetch_max(held.fetch_add(SHARE_STEP, SeqCst) + SHARE_STEP, SeqCst);
                            std::thread::yield_now();
                        }
                        held.fetch_sub((steps - 1) * SHARE_STEP, SeqCst);
                        if page % 3 == 0 {
                            share.shrink(1);
                            assert_eq!(share.held(), SHARE_STEP);
                        }
                    }
                });
            }
        });
        // One page at a time can go past the limit.
        let most = most.into_inner();
        assert!(most > LIMIT / 2 && most <= LIMIT + largest, "{most}");
        let state = reading.state();
        let counts = (state.bytes, state.pages, state.waiting, state.exceeded);
        assert_eq!(counts, (0, 0, 0, false));
    }

    #[test]
    fn a_page_that_waited_learns_that_it_is_not_kept() {
        let reading = Reading::new(4 * SHARE_STEP);
        let (first, last) = (reading.page(3), reading.page(4));
        assert!(first.need(3 * SHARE_STEP) && last.need(1));
        reading.stop_at(4);
        reading.stop_at(9);
        assert!(first.need(4 * SHARE_STEP) && !last.need(1));
    }

    #[test]
    fn pages_that_are_dropped_count_as_waste() {
        let mut budget = PageBudget::new(100);
        for page in (0..9).rev() {
            assert_eq!(budget.wastes(), page == 0);
            budget.add(page, 30);
        }
        // Four pages are kept, and five were read in vain.
        assert_eq!((budget.end, budget.dropped), (4, 150));
    }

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
