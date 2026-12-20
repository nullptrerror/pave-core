/*
 * Copyright (c) 2023.
 *
 * This software is free software;
 *
 * You can redistribute it or modify it under terms of the MIT, Apache License or Zlib license
 */

use core::convert::TryInto;

// Bt.601 Full Range inverse coefficients computed with 14 bits of precision with MPFR.
// This is important to keep them in i16.
// In most cases LLVM will detect what we're doing i16 widening to i32 math and will use
// appropriate optimizations.
pub(crate) const Y_CF: i16 = 16384;
pub(crate) const CR_CF: i16 = 22970;
pub(crate) const CB_CF: i16 = 29032;
pub(crate) const C_G_CR_COEF_1: i16 = -11700;
pub(crate) const C_G_CB_COEF_2: i16 = -5638;
pub(crate) const YUV_PREC: i16 = 14;
// Rounding const for YUV -> RGB conversion: floating equivalent 0.499(9).
pub(crate) const YUV_RND: i16 = (1 << (YUV_PREC - 1)) - 1;

/// Limit values to 0 and 255
#[inline]
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss, dead_code)]
fn clamp(a: i32) -> u8 {
    a.clamp(0, 255) as u8
}


/// PAVE: libjpeg-turbo's ycc_rgb_convert (jdcolor.c, build_ycc_rgb_table, SCALEBITS 16), 16
/// samples at a time, as R, G and B. The samples are clamped to 0..=255 first, so every
/// product and sum stays far inside i32 (at most 116130 x 128): the tables' i64 arithmetic
/// gives the same values. Lane by lane, without branches.
#[cfg_attr(target_arch = "x86_64", allow(dead_code))]
#[inline(always)]
fn ycc_rgb_16_lanes(y: &[i16; 16], cb: &[i16; 16], cr: &[i16; 16]) -> [[u8; 16]; 3] {
    const SCALEBITS: i32 = 16;
    const ONE_HALF: i32 = 1 << (SCALEBITS - 1);
    const fn fix(x: f64) -> i32 { (x * (1i64 << SCALEBITS) as f64 + 0.5) as i32 }
    let mut out = [[0u8; 16]; 3];
    for i in 0..16 {
        let (y, cb, cr) = (i32::from(y[i]).clamp(0, 255), i32::from(cb[i]).clamp(0, 255) - 128, i32::from(cr[i]).clamp(0, 255) - 128);
        let cr_r = (fix(1.40200) * cr + ONE_HALF) >> SCALEBITS;
        let cb_b = (fix(1.77200) * cb + ONE_HALF) >> SCALEBITS;
        let g = (-fix(0.34414) * cb + ONE_HALF + -fix(0.71414) * cr) >> SCALEBITS;
        out[0][i] = (y + cr_r).clamp(0, 255) as u8;
        out[1][i] = (y + g).clamp(0, 255) as u8;
        out[2][i] = (y + cb_b).clamp(0, 255) as u8;
    }
    out
}

#[cfg(not(target_arch = "x86_64"))]
#[inline(always)]
fn ycc_rgb_16(y: &[i16; 16], cb: &[i16; 16], cr: &[i16; 16]) -> [[u8; 16]; 3] { ycc_rgb_16_lanes(y, cb, cr) }

/// PAVE: `ycc_rgb_16_lanes` in SSE2 (every x86-64 processor has it), eight 16-bit lanes at
/// a time: the same values. A product's rounded high half, (x c + 32768) >> 16 for 16-bit x
/// and c, is the high half of the product plus the carry rounding brings out of the low
/// half. The coefficients past 16 bits are split: 91881 = 65536 + 26345, 116130 = 131072 -
/// 14942, -46802 = -65536 + 18734 (the multiple of 65536 comes out of the shift whole);
/// green's two products are summed in 32 bits (`_mm_madd_epi16`).
#[cfg(target_arch = "x86_64")]
#[allow(unsafe_code)]
#[inline(always)]
fn ycc_rgb_16(y: &[i16; 16], cb: &[i16; 16], cr: &[i16; 16]) -> [[u8; 16]; 3] {
    use core::arch::x86_64::*;
    // SAFETY: SSE2 is part of x86-64; the loads and stores are of 16 bytes within the arrays.
    unsafe {
        let load = |v: &[i16; 16], half: usize| _mm_loadu_si128(v.as_ptr().add(8 * half).cast::<__m128i>());
        let (zero, max, mid) = (_mm_setzero_si128(), _mm_set1_epi16(255), _mm_set1_epi16(128));
        let clamp = |v: __m128i| _mm_min_epi16(_mm_max_epi16(v, zero), max);
        let mul_round = |x: __m128i, c: i16| {
            let c = _mm_set1_epi16(c);
            _mm_add_epi16(_mm_mulhi_epi16(x, c), _mm_srli_epi16::<15>(_mm_mullo_epi16(x, c)))
        };
        // Per 32-bit lane: Cb times -22554 plus Cr times 18734 (Cb in the low half).
        let green = _mm_set1_epi32((18734 << 16) | i32::from((-22554i16) as u16));
        let half = _mm_set1_epi32(32768);
        let mut rgb = [[zero; 2]; 3];
        for h in 0..2 {
            let y = clamp(load(y, h));
            let cb = _mm_sub_epi16(clamp(load(cb, h)), mid);
            let cr = _mm_sub_epi16(clamp(load(cr, h)), mid);
            let cr_r = _mm_add_epi16(cr, mul_round(cr, 26345));
            let cb_b = _mm_add_epi16(_mm_add_epi16(cb, cb), mul_round(cb, -14942));
            let low = _mm_srai_epi32::<16>(_mm_add_epi32(_mm_madd_epi16(_mm_unpacklo_epi16(cb, cr), green), half));
            let high = _mm_srai_epi32::<16>(_mm_add_epi32(_mm_madd_epi16(_mm_unpackhi_epi16(cb, cr), green), half));
            let g = _mm_sub_epi16(_mm_packs_epi32(low, high), cr);
            rgb[0][h] = _mm_add_epi16(y, cr_r);
            rgb[1][h] = _mm_add_epi16(y, g);
            rgb[2][h] = _mm_add_epi16(y, cb_b);
        }
        let mut out = [[0u8; 16]; 3];
        for (out, [low, high]) in out.iter_mut().zip(rgb) { _mm_storeu_si128(out.as_mut_ptr().cast::<__m128i>(), _mm_packus_epi16(low, high)); }
        out
    }
}

/// YCbCr to RGBA color conversion

/// Convert YCbCr to RGB/BGR
///
/// Converts to RGB if const BGRA is false
///
/// Converts to BGR if const BGRA is true
pub fn ycbcr_to_rgba_inner_16_scalar<const BGRA: bool>(
    y: &[i16; 16], cb: &[i16; 16], cr: &[i16; 16], output: &mut [u8], pos: &mut usize
) {
    let (_, output_position) = output.split_at_mut(*pos);

    // Convert into a slice with 64 elements for Rust to see we won't go out of bounds.
    let opt: &mut [u8; 64] = output_position
        .get_mut(0..64)
        .expect("Slice to small cannot write")
        .try_into()
        .unwrap();
    let [r, g, b] = ycc_rgb_16(y, cb, cr);
    for (i, out) in opt.chunks_exact_mut(4).enumerate() {
        if BGRA { out[0] = b[i]; out[1] = g[i]; out[2] = r[i]; } else { out[0] = r[i]; out[1] = g[i]; out[2] = b[i]; }
        out[3] = 255;
    }
    *pos += 64;
}

/// Convert YCbCr to RGB/BGR
///
/// Converts to RGB if const BGRA is false
///
/// Converts to BGR if const BGRA is true
pub fn ycbcr_to_rgb_inner_16_scalar<const BGRA: bool>(
    y: &[i16; 16], cb: &[i16; 16], cr: &[i16; 16], output: &mut [u8], pos: &mut usize
) {
    let (_, output_position) = output.split_at_mut(*pos);

    // Convert into a slice with 48 elements
    let opt: &mut [u8; 48] = output_position
        .get_mut(0..48)
        .expect("Slice to small cannot write")
        .try_into()
        .unwrap();

    let [r, g, b] = ycc_rgb_16(y, cb, cr);
    for (i, out) in opt.chunks_exact_mut(3).enumerate() {
        if BGRA { out[0] = b[i]; out[1] = g[i]; out[2] = r[i]; } else { out[0] = r[i]; out[1] = g[i]; out[2] = b[i]; }
    }

    // Increment pos
    *pos += 48;
}

pub fn ycbcr_to_grayscale(y: &[i16], width: usize, padded_width: usize, output: &mut [u8]) {
    for (y_in, out) in y
        .chunks_exact(padded_width)
        .zip(output.chunks_exact_mut(width))
    {
        for (y, out) in y_in.iter().zip(out.iter_mut()) {
            *out = *y as u8;
        }
    }
}

#[cfg(test)]
mod tests {
    /// libjpeg-turbo's per-sample conversion in its tables' i64 arithmetic.
    fn reference(y: i16, cb: i16, cr: i16) -> [u8; 3] {
        const SCALEBITS: i32 = 16;
        const ONE_HALF: i64 = 1 << (SCALEBITS - 1);
        const fn fix(x: f64) -> i64 { (x * (1i64 << SCALEBITS) as f64 + 0.5) as i64 }
        let (y, cb, cr) = (i32::from(y).clamp(0, 255), i64::from(cb.clamp(0, 255)) - 128, i64::from(cr.clamp(0, 255)) - 128);
        let cr_r = ((fix(1.40200) * cr + ONE_HALF) >> SCALEBITS) as i32;
        let cb_b = ((fix(1.77200) * cb + ONE_HALF) >> SCALEBITS) as i32;
        let g = ((-fix(0.34414) * cb + ONE_HALF + -fix(0.71414) * cr) >> SCALEBITS) as i32;
        [(y + cr_r).clamp(0, 255) as u8, (y + g).clamp(0, 255) as u8, (y + cb_b).clamp(0, 255) as u8]
    }

    #[test]
    fn sixteen_lanes_convert_every_sample_as_libjpeg_turbo() {
        // Every Y, Cb and Cr byte (and samples outside 0..=255, clamped).
        let values: Vec<i16> = (-3..259).collect();
        for &cb in &values {
            for &cr in &values {
                for ys in values.chunks(16) {
                    let mut y = [0i16; 16];
                    y[..ys.len()].copy_from_slice(ys);
                    let [r, g, b] = super::ycc_rgb_16(&y, &[cb; 16], &[cr; 16]);
                    for i in 0..16 { assert_eq!([r[i], g[i], b[i]], reference(y[i], cb, cr), "y {} cb {cb} cr {cr}", y[i]); }
                    let [r, g, b] = super::ycc_rgb_16_lanes(&y, &[cb; 16], &[cr; 16]);
                    for i in 0..16 { assert_eq!([r[i], g[i], b[i]], reference(y[i], cb, cr), "y {} cb {cb} cr {cr}", y[i]); }
                }
            }
        }
    }

    #[test]
    fn lanes_convert_apart() {
        // Every lane its own samples, some outside 0..=255.
        let mut seed = 0x9e37_79b9_7f4a_7c15u64;
        let mut next = || { seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407); ((seed >> 40) % 900) as i16 - 300 };
        for _ in 0..200_000 {
            let (mut y, mut cb, mut cr) = ([0i16; 16], [0i16; 16], [0i16; 16]);
            for i in 0..16 { (y[i], cb[i], cr[i]) = (next(), next(), next()); }
            let [r, g, b] = super::ycc_rgb_16(&y, &cb, &cr);
            for i in 0..16 { assert_eq!([r[i], g[i], b[i]], reference(y[i], cb[i], cr[i])); }
        }
    }
}
