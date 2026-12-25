// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

//! How much page content one scan reads and keeps. A small file can decode to much content, and
//! pages can share a content stream. So there are limits for one page, for the pages that are read
//! at the same time, and for the document.

use crate::content_model::PageContent;
use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};

/// Estimated bytes for the content of all pages. The largest of about 12,000 documents takes
/// 463 MB. At this limit, a scan in WebAssembly takes up to 2.5 GB of the 4 GB that it can address.
pub const MAX_KEPT_BYTES: u64 = 3 << 29;

/// Estimated bytes for the content of one page. The largest of the pages in about 12,000 files
/// takes 83 MB.
pub const MAX_PAGE_BYTES: u64 = 512 << 20;

/// Estimated bytes for the pages that are read at the same time. One page alone can take more.
pub const MAX_READING_BYTES: u64 = 512 << 20;

/// Estimated bytes that the pages take at the same time for the colours behind their texts, with
/// their images. One page alone can take more.
pub const MAX_PAINTING_BYTES: u64 = 1 << 30;

/// Why a page past the limit was not read.
pub const DOCUMENT_LIMIT: &str = "document content limit";

/// Estimated bytes for an object that a page draws or a marked-content sequence.
pub const RECORD_BYTES: u64 = 1000;
/// Estimated bytes for a glyph.
pub const GLYPH_BYTES: u64 = 125;
/// Estimated bytes for a string of a text operation: while its page is read, and later.
pub const STRING_BYTES: u64 = 500;
/// Bytes for a clip path in a list of those that apply to an object.
pub const CLIP_USE_BYTES: u64 = 12;
const KEPT_STRING_BYTES: u64 = 75;

/// Memory that the content of `page` takes, roughly, without [`PageShare::extra`]. It only counts
/// what the file draws, so it is the same on every platform.
pub fn cost(page: &PageContent) -> u64 {
    let all = || page.painted().chain(&page.other_texts);
    let leaves = all().map(|leaf| {
        leaf.strings.items().len() as u64 * GLYPH_BYTES
            + leaf.strings.len() as u64 * KEPT_STRING_BYTES
    });
    let records = (page.painted_len() + page.other_texts.len() + page.marked.len()) as u64;
    let packed = all().next().map_or(0, |leaf| leaf.raw.page_bytes());
    records * RECORD_BYTES + leaves.sum::<u64>() + packed as u64
}

/// Work for reading a page, in decoded bytes: one takes about 2 ns. An operation takes about as
/// long as 32 of them, and so does an operand that is read on its own. The operands of operations
/// that only have numbers are read together, and count with them.
pub fn work(decoded_bytes: usize, operations: usize, operands: usize) -> u64 {
    decoded_bytes as u64 + 32 * (operations as u64 + operands as u64)
}

/// Work for starting to read a form, also if there is hardly anything in it.
pub const FORM_WORK: u64 = 512;

/// Work for reading all pages of a document whose streams have `stream_bytes`. The busiest of
/// about 12,000 files needs 445 million. Page content seldom takes 64 times as much work as its
/// stream has bytes, unless pages share it.
pub fn max_work(stream_bytes: u64) -> u64 {
    (1 << 30) + 64 * stream_bytes
}

/// Steps for the colours behind the texts of all pages of a document whose streams have
/// `stream_bytes`. One takes about 4 ns. The busiest of about 12,000 files needs 800 million, and
/// none that needs much has more than 210 for each of its bytes.
pub fn max_painting_steps(stream_bytes: u64) -> u64 {
    (2 << 30) + 256 * stream_bytes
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

    /// Adds a page, or what it costs by now if it is still being read. A page is dropped once the
    /// pages before it pass the limit.
    pub fn add(&mut self, page: usize, cost: u64) {
        if !self.keeps(page) {
            return;
        }
        self.total -= self.costs.insert(page, cost).unwrap_or(0);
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
        // No page after them is kept, also if it was not added yet.
        if self.total > self.limit {
            let last = self.costs.last_key_value();
            self.end = last.map_or(self.end, |(&last, _)| self.end.min(last + 1));
        }
    }
}

/// Room for the pages that are read at the same time, and the work for all pages.
pub struct Reading {
    limit: u64,
    state: Mutex<ReadingState>,
    changed: Condvar,
    work: Mutex<PageBudget>,
    /// The first page that will not be kept, as far as is known.
    end: AtomicUsize,
}

#[derive(Default)]
struct ReadingState {
    bytes: u64,
    pages: usize,
    /// Those that wait for more room.
    waiting: BTreeSet<usize>,
    /// Whether one of the pages may go past the limit. The others wait until it is done.
    exceeded: bool,
}

impl Reading {
    pub fn new(limit: u64, work: u64) -> Arc<Self> {
        Arc::new(Self {
            limit,
            state: Mutex::default(),
            changed: Condvar::new(),
            work: Mutex::new(PageBudget::new(work)),
            end: AtomicUsize::new(usize::MAX),
        })
    }

    fn state(&self) -> MutexGuard<'_, ReadingState> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn work(&self) -> MutexGuard<'_, PageBudget> {
        self.work.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The pages from `end` on will not be kept, so nobody has to read them to their end.
    pub fn stop_at(&self, end: usize) {
        if self.end.fetch_min(end, Ordering::Relaxed) > end {
            // Those that wait for room either know of it already, or are woken up.
            drop(self.state());
            self.changed.notify_all();
        }
    }

    /// The first page that will not be kept, as far as is known.
    pub fn end(&self) -> usize {
        self.end.load(Ordering::Relaxed)
    }

    /// Whether pages should now be read from the first on, as there may be no work left for the
    /// last ones. Of about 12,000 files, four need so much.
    pub fn is_busy(&self) -> bool {
        let work = self.work();
        work.total + work.dropped > work.limit / 8
    }

    /// For one page, from before it is read until it is added to the pages that are kept.
    pub fn page(self: &Arc<Self>, page: usize) -> PageShare {
        self.state().pages += 1;
        PageShare {
            reading: Arc::clone(self),
            page,
            bytes: Cell::new(SHARE_STEP),
            besides: Cell::new(0),
            work: Cell::new(0),
            counted_work: Cell::new(0),
            extra: Cell::new(0),
            exceeds: Cell::new(false),
        }
    }

    /// Takes more room for a page, once there is enough. If all pages wait for more, the first of
    /// them goes past the limit, so that there is no deadlock: the others may not be kept.
    /// `exceeds`: this page does so already. Returns whether it does now, or nothing if the page
    /// is not to be read any more.
    fn grow(&self, page: usize, bytes: u64, exceeds: bool) -> Option<bool> {
        let mut state = self.state();
        state.waiting.insert(page);
        let mut exceeds_now = exceeds;
        while page < self.end() && !exceeds_now && state.bytes + bytes > self.limit {
            let all_wait = state.waiting.len() == state.pages && !state.exceeded;
            if all_wait && state.waiting.first() == Some(&page) {
                state.exceeded = true;
                exceeds_now = true;
            } else {
                if all_wait {
                    self.changed.notify_all();
                }
                state = self
                    .changed
                    .wait(state)
                    .unwrap_or_else(PoisonError::into_inner);
            }
        }
        state.waiting.remove(&page);
        if page >= self.end() {
            return None;
        }
        state.bytes += bytes;
        Some(exceeds_now)
    }

    fn release(&self, bytes: u64) {
        self.state().bytes -= bytes;
        self.changed.notify_all();
    }
}

/// What a page takes without asking, and the steps in which it asks for more.
pub const SHARE_STEP: u64 = 8 << 20;
/// Work that a page does before the others get to know of it.
pub const WORK_STEP: u64 = 4 << 20;

/// The part of [`Reading`] that belongs to one page.
pub struct PageShare {
    reading: Arc<Reading>,
    page: usize,
    bytes: Cell<u64>,
    /// What the page takes besides what is being read now.
    besides: Cell<u64>,
    work: Cell<u64>,
    /// The part of it that other pages know of.
    counted_work: Cell<u64>,
    extra: Cell<u64>,
    exceeds: Cell<bool>,
}

impl PageShare {
    /// The page takes `bytes` by now. Waits for other pages if there is no room for more.
    /// Returns whether the page is still to be read.
    #[must_use]
    pub fn need(&self, bytes: u64) -> bool {
        let (held, bytes) = (self.bytes.get(), self.besides.get() + bytes);
        if bytes > held {
            let bytes = bytes.next_multiple_of(SHARE_STEP);
            let grown = self
                .reading
                .grow(self.page, bytes - held, self.exceeds.get());
            let Some(exceeds) = grown else {
                return false;
            };
            self.exceeds.set(exceeds);
            self.bytes.set(bytes);
        }
        self.is_kept()
    }

    /// Whether the page is to be kept, as far as is known.
    pub fn is_kept(&self) -> bool {
        self.page < self.reading.end()
    }

    /// The page takes only `bytes` now.
    pub fn shrink(&self, bytes: u64) {
        let bytes = (self.besides.get() + bytes).next_multiple_of(SHARE_STEP);
        let held = self.bytes.get();
        if bytes < held {
            let bytes = bytes.max(SHARE_STEP);
            self.reading.release(held - bytes);
            self.bytes.set(bytes);
        }
    }

    pub fn held(&self) -> u64 {
        self.bytes.get().saturating_sub(self.besides.get())
    }

    /// Reads something for the page, which takes `bytes` besides. What is read gets this share, and
    /// only knows of its own memory.
    pub fn read_besides<T>(&self, bytes: u64, read: impl FnOnce(&Self) -> T) -> T {
        let before = self.besides.replace(bytes);
        let result = read(self);
        self.besides.set(before);
        result
    }

    /// Work that was done to read the page.
    pub fn work(&self) -> u64 {
        self.work.get()
    }

    pub fn add_work(&self, work: u64) {
        self.work.set(self.work.get() + work);
        if self.work.get() - self.counted_work.get() >= WORK_STEP {
            self.count_work();
        }
    }

    /// Lets the others know of all work so far. The pages for which there is none left stop.
    pub fn count_work(&self) {
        self.counted_work.set(self.work.get());
        let mut work = self.reading.work();
        work.add(self.page, self.work.get());
        self.reading.stop_at(work.end());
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

impl Drop for PageShare {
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
        let (reading, held, most) = (
            Reading::new(LIMIT, u64::MAX),
            AtomicU64::new(0),
            AtomicU64::new(0),
        );
        let largest = 8 * SHARE_STEP;
        std::thread::scope(|scope| {
            for thread in 0..8 {
                let (reading, held, most) = (&reading, &held, &most);
                scope.spawn(move || {
                    for page in 0..200 {
                        let share = reading.page(8 * page + thread);
                        let steps = (thread + page) as u64 % 8 + 1;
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
        let counts = (
            state.bytes,
            state.pages,
            state.waiting.len(),
            state.exceeded,
        );
        assert_eq!(counts, (0, 0, 0, false));
    }

    #[test]
    fn pages_stop_once_those_before_them_took_all_the_work() {
        let reading = Reading::new(u64::MAX, 10 * WORK_STEP);
        let pages = [0, 1, 2, 3].map(|page| reading.page(page));
        let reads = |pages: &[PageShare]| pages.iter().filter(|page| page.need(1)).count();
        // All are still being read. The work of a page counts for the ones after it only.
        pages[2].add_work(11 * WORK_STEP);
        assert_eq!(reads(&pages), 3);
        pages[0].add_work(9 * WORK_STEP);
        assert_eq!(reads(&pages), 3);
        pages[1].add_work(2 * WORK_STEP);
        assert_eq!(reads(&pages), 2);
        pages[1].add_work(WORK_STEP);
        pages[0].add_work(3 * WORK_STEP);
        assert_eq!(reads(&pages), 1);
    }

    #[test]
    fn what_is_read_besides_counts_on_top() {
        let reading = Reading::new(u64::MAX, u64::MAX);
        let page = reading.page(0);
        assert!(page.need(3 * SHARE_STEP));
        page.read_besides(3 * SHARE_STEP, |part| {
            assert!(part.held() == 0 && part.need(2 * SHARE_STEP));
            assert_eq!(part.held(), 2 * SHARE_STEP);
            part.shrink(1);
            assert_eq!(part.held(), SHARE_STEP);
        });
        assert_eq!(page.held(), 4 * SHARE_STEP);
        page.shrink(3 * SHARE_STEP);
        assert_eq!(page.held(), 3 * SHARE_STEP);
    }

    #[test]
    fn a_page_that_waited_learns_that_it_is_not_kept() {
        let reading = Reading::new(4 * SHARE_STEP, u64::MAX);
        let (first, last) = (reading.page(3), reading.page(4));
        assert!(first.need(3 * SHARE_STEP) && last.need(1));
        reading.stop_at(4);
        reading.stop_at(9);
        assert!(first.need(4 * SHARE_STEP) && !last.need(1));
    }

    #[test]
    fn the_first_of_the_pages_that_all_wait_goes_on() {
        let reading = Reading::new(4 * SHARE_STEP, u64::MAX);
        let last = reading.page(5);
        assert!(last.need(2 * SHARE_STEP));
        let is_read = std::thread::scope(|scope| {
            let first = scope.spawn(|| {
                let first = reading.page(3);
                let is_read = first.need(9 * SHARE_STEP);
                reading.stop_at(4);
                is_read
            });
            while reading.state().waiting.is_empty() {
                std::thread::yield_now();
            }
            // It waits too, and leaves when it is not needed any more.
            let is_read = last.need(9 * SHARE_STEP);
            // So that the other one does not wait forever if this fails.
            drop(last);
            [first.join().unwrap(), is_read]
        });
        assert_eq!(is_read, [true, false]);
    }

    #[test]
    fn a_file_that_takes_much_work_is_busy_long_before_the_limit() {
        let reading = Reading::new(u64::MAX, 80 * WORK_STEP);
        let page = reading.page(7);
        page.add_work(10 * WORK_STEP);
        assert!(!reading.is_busy());
        page.add_work(WORK_STEP);
        assert!(reading.is_busy());
        assert_eq!(reading.end(), usize::MAX);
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
