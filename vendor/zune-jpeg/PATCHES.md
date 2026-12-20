# Local patches to `zune-jpeg`

- **Upstream crate:** `zune-jpeg` `0.4.21`
- **Upstream repository:** `https://github.com/etemesi254/zune-image/tree/dev/crates/zune-jpeg`
- **Upstream licence:** `MIT OR Apache-2.0 OR Zlib` (see `LICENSE-MIT`, `LICENSE-APACHE`, `LICENSE-ZLIB`)

## Patches applied

1. **libjpeg-turbo integer slow IDCT (`src/idct/scalar.rs`, `src/idct/islow_avx2.rs`, `src/idct.rs`):**
   - Replaced scalar IDCT with `libjpeg-turbo`'s standard `jpeg_idct_islow` integer algorithm and added an AVX2 8-column/8-row SIMD implementation (`idct::islow_avx2`) selected at runtime when AVX2 is available.
   - Crate-level `#![cfg_attr(not(any(feature = "x86", feature = "neon")), deny(unsafe_code))]` allows targeted SIMD intrinsics inside `vendor/zune-jpeg` while keeping `unsafe` isolated strictly inside `vendor/`.
2. **libjpeg-turbo fancy triangle chroma upsampling and optional nearest-neighbor mode (`src/upsampler/scalar.rs`, `src/lib.rs`):**
   - Implemented standard `libjpeg-turbo` `h2v1`/`h1v2`/`h2v2` fancy triangle upsampling over each component's real downsampled width (`REAL_WIDTH`).
   - Added thread-local `set_replicate_upsampling(bool)` (`REPLICATE`) to select nearest-neighbor (box) chroma upsampling (`do_fancy_upsampling = FALSE`) when requested by callers.
3. **Vectorised YCbCr-to-RGB colour conversion (`src/color_convert/scalar.rs`):**
   - Implemented standard `libjpeg-turbo` YCbCr-to-RGB table arithmetic in branch-free 16-sample `i32` lanes with an SSE2 x86-64 fast path producing bit-identical values.
4. **Truncated baseline scan extent reporting (`src/decoder.rs`, `src/mcu.rs`):**
   - Added `JpegDecoder::entropy_extent()` to report how many baseline MCUs were decoded when a truncated entropy scan ends before all expected MCUs.
