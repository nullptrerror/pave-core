//! PAVE: limits for the memory and time that it takes to load a document.
//!
//! A file of a few hundred kilobytes can ask for gigabytes: object streams and cross-reference
//! streams expand a thousandfold, a number of two bytes takes 56 bytes in memory, and many
//! cross-reference entries can lead to the same large object. So everything that is read is
//! counted, and a document fails as a whole when a count is far above what its size allows.
//!
//! The counts do not depend on the order in which threads read the objects, and a count that is
//! too high never falls. So the same documents fail with one thread and with many.

use crate::{Error, Result};
use std::cell::{Cell, RefCell};
use std::sync::{Arc, Mutex, PoisonError};
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

/// What a document may use, whatever its size. In about 12,000 files, there were at most 2 million
/// values, and fewer than there are bytes in the file except in small ones. Object streams decoded
/// to at most 16 MB, and what was read exceeded the file size by at most 35 MB.
const BASE_VALUES: u64 = 4_000_000;
const BASE_BYTES: u64 = 128 << 20;

/// Values and bytes that a thread counts on its own before it adds them to the meter.
const BATCH_VALUES: usize = 4_096;
const BATCH_BYTES: usize = 256 << 10;

/// An object stream that decodes to more is decoded while no other of this kind is.
const LARGE_STREAM: usize = 4 << 20;

/// Values in the operands of one operation of a content stream.
pub(crate) const OPERATION_VALUES: usize = 1_000_000;

struct Count {
    used: AtomicU64,
    limit: u64,
}

impl Count {
    fn new(limit: u64) -> Self {
        Self { used: AtomicU64::new(0), limit }
    }

    /// Whether the limit is kept.
    fn add(&self, amount: usize) -> bool {
        let amount = amount as u64;
        self.used.fetch_add(amount, Relaxed) + amount <= self.limit
    }

    fn kept(&self) -> bool {
        self.used.load(Relaxed) <= self.limit
    }
}

/// What loading a document has used so far.
pub(crate) struct Meter {
    /// Items of arrays, entries of dictionaries, objects, and cross-reference entries.
    values: Count,
    /// Bytes that belong to the objects read, each time that one is read.
    read: Count,
    /// Bytes that object streams decode to.
    decoded: Count,
    /// Held while a large object stream is decoded, so that together they stay in the limit.
    large: Mutex<()>,
}

impl Meter {
    pub fn new(file_size: usize) -> Arc<Self> {
        let size = file_size as u64;
        Arc::new(Self {
            values: Count::new(BASE_VALUES + size),
            read: Count::new(BASE_BYTES + 4 * size),
            decoded: Count::new(BASE_BYTES + 32 * size),
            large: Mutex::default(),
        })
    }
}

thread_local! {
    static METER: RefCell<Option<Arc<Meter>>> = const { RefCell::new(None) };
    /// Values and bytes that are not in the meter yet.
    static PENDING_VALUES: Cell<usize> = const { Cell::new(0) };
    static PENDING_BYTES: Cell<usize> = const { Cell::new(0) };
    /// Values in the operands of the operation that is read.
    static OPERATION: Cell<usize> = const { Cell::new(0) };
}

/// While it exists, this thread counts for a meter.
pub(crate) struct Counting(Option<Arc<Meter>>);

pub(crate) fn count_for(meter: Option<Arc<Meter>>) -> Counting {
    flush();
    Counting(METER.replace(meter))
}

impl Drop for Counting {
    fn drop(&mut self) {
        flush();
        METER.replace(self.0.take());
    }
}

/// The meter of this thread, for the threads that it starts.
pub(crate) fn meter() -> Option<Arc<Meter>> {
    METER.with_borrow(Clone::clone)
}

fn with_meter(keeps: impl FnOnce(&Meter) -> bool) -> bool {
    METER.with_borrow(|meter| meter.as_deref().is_none_or(keeps))
}

fn flush() -> bool {
    let (values, bytes) = (PENDING_VALUES.take(), PENDING_BYTES.take());
    with_meter(|meter| meter.values.add(values) & meter.read.add(bytes))
}

#[cold]
fn add_pending() -> bool {
    let kept = flush();
    if !kept {
        // So that each call from now on fails, not only one for each batch.
        PENDING_VALUES.set(BATCH_VALUES);
        PENDING_BYTES.set(BATCH_BYTES);
    }
    kept
}

/// Counts values. `false` if there are too many: no more should be read.
#[inline]
pub(crate) fn values(count: usize) -> bool {
    let pending = PENDING_VALUES.get().saturating_add(count);
    PENDING_VALUES.set(pending);
    pending < BATCH_VALUES || add_pending()
}

/// Counts bytes of the file or of an object stream that were read as an object. `false` if there
/// are too many.
#[inline]
pub(crate) fn read(bytes: usize) -> bool {
    let pending = PENDING_BYTES.get().saturating_add(bytes);
    PENDING_BYTES.set(pending);
    pending < BATCH_BYTES || add_pending()
}

/// Begins to count the values of another operation in a content stream.
#[inline]
pub(crate) fn begin_operation() {
    OPERATION.set(0);
}

/// Counts values in the operands of an operation. `false` if there are too many.
#[inline]
pub(crate) fn operation_values(count: usize) -> bool {
    let values = OPERATION.get().saturating_add(count);
    OPERATION.set(values);
    values <= OPERATION_VALUES
}

/// Decodes an object stream with the limit that is left, and counts its size.
pub(crate) fn decoded(limit: Option<usize>, decode: impl Fn(Option<usize>) -> Result<Vec<u8>>) -> Result<Vec<u8>> {
    let Some(meter) = meter() else { return decode(limit) };
    if limit.is_none_or(|limit| limit > LARGE_STREAM) {
        match decode(Some(LARGE_STREAM)) {
            Err(Error::Decompress(crate::DecompressError::MemoryLimitExceeded { .. })) => {}
            small => {
                meter.decoded.add(small.as_ref().map_or(0, Vec::len));
                return small;
            }
        }
    }
    let _alone = meter.large.lock().unwrap_or_else(PoisonError::into_inner);
    let left = meter.decoded.limit.saturating_sub(meter.decoded.used.load(Relaxed));
    let left = usize::try_from(left).unwrap_or(usize::MAX);
    let limit = limit.map_or(left, |limit| limit.min(left));
    let content = decode(Some(limit));
    match &content {
        Ok(content) => {
            meter.decoded.add(content.len());
        }
        // Also if it is only too large for its own limit. What is left, and so which of the two
        // limits is the lower one, depends on the streams that other threads have read.
        Err(Error::Decompress(crate::DecompressError::MemoryLimitExceeded { .. })) => {
            meter.decoded.add(limit.saturating_add(1));
        }
        Err(_) => {}
    }
    content
}

/// Whether the limits are kept, as far as the threads have added their counts.
pub(crate) fn kept() -> bool {
    with_meter(|meter| meter.values.kept() && meter.read.kept() && meter.decoded.kept())
}

/// An error if a limit is exceeded. For the end, when no other thread counts any more.
pub(crate) fn check() -> Result<()> {
    flush();
    if kept() { Ok(()) } else { Err(Error::LoadLimit) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_of_all_threads_add_up() {
        let meter = Meter::new(0);
        let exceeded = |values_per_thread: usize| {
            let _counting = count_for(Some(meter.clone()));
            std::thread::scope(|scope| {
                for _ in 0..4 {
                    scope.spawn(|| {
                        let _counting = count_for(Some(meter.clone()));
                        (0..values_per_thread).for_each(|_| {
                            values(1);
                        });
                    });
                }
            });
            check().is_err()
        };
        assert!(!exceeded(500_000));
        assert!(!exceeded(500_000));
        assert!(exceeded(1));
        assert!(check().is_ok(), "no meter outside");
    }

    #[test]
    fn a_stream_that_decodes_to_more_than_is_left_exceeds_the_limit() {
        let _counting = count_for(Some(Meter::new(0)));
        let decode = |size: usize| move |limit: Option<usize>| match limit {
            Some(limit) if size > limit => Err(crate::DecompressError::MemoryLimitExceeded { limit }.into()),
            _ => Ok(vec![0; size]),
        };
        assert!(decoded(Some(10), decode(11)).is_err() && check().is_ok(), "only its own limit");
        assert!(decoded(Some(99 << 20), decode(80 << 20)).is_ok() && check().is_ok());
        assert!(decoded(Some(99 << 20), decode(80 << 20)).is_err() && check().is_err());
    }
}
