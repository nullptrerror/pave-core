pub mod png;

/// PAVE: the size of one row of predictor-encoded samples (ISO 32000-1, 7.4.4.4, Table 8).
///
/// `/Columns`, `/Colors`, and `/BitsPerComponent` come from the file, so every size saturates
/// instead of wrapping. A saturated row is longer than any data. Compare it with the data before
/// allocating from it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RowLayout {
    pub colors: usize,
    pub bits: usize,
    /// Samples in one row: `/Columns` times `/Colors`.
    pub samples: usize,
    /// Bytes in one row, rounded up to a whole byte.
    pub row_bytes: usize,
    /// Bytes in one pixel, rounded up to a whole byte.
    pub pixel_bytes: usize,
}

impl RowLayout {
    pub fn new(columns: i64, colors: i64, bits: i64) -> Self {
        let clamp = |n: i64| n.max(1) as u64;
        let size = |n: u64| usize::try_from(n).unwrap_or(usize::MAX);
        let (columns, colors, bits) = (clamp(columns), clamp(colors), clamp(bits));
        let samples = columns.saturating_mul(colors);
        Self {
            colors: size(colors),
            bits: size(bits),
            samples: size(samples),
            row_bytes: size(samples.saturating_mul(bits).div_ceil(8)),
            pixel_bytes: size(colors.saturating_mul(bits).div_ceil(8)),
        }
    }

    /// Read the layout through `entry`, which looks up an integer parameter by name.
    pub fn from_params(entry: impl Fn(&[u8]) -> Option<i64>) -> Self {
        Self::new(
            entry(b"Columns").unwrap_or(1),
            entry(b"Colors").unwrap_or(1),
            entry(b"BitsPerComponent").unwrap_or(8),
        )
    }
}
