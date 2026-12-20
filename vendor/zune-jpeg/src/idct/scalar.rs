/*
 * Copyright (c) 2023.
 *
 * This software is free software;
 *
 * You can redistribute it or modify it under terms of the MIT, Apache License or Zlib license
 */

//! Platform independent IDCT algorithm.
//!
//! PAVE: replaced by libjpeg-turbo's `jpeg_idct_islow` (jidctint.c, the default
//! JDCT_ISLOW method Skia decodes with), including its post-IDCT range-limit table,
//! so that samples are bit-identical to libjpeg-turbo's.

const CONST_BITS: i32 = 13;
const PASS1_BITS: i32 = 2;
const FIX_0_298631336: i32 = 2446;
const FIX_0_390180644: i32 = 3196;
const FIX_0_541196100: i32 = 4433;
const FIX_0_765366865: i32 = 6270;
const FIX_0_899976223: i32 = 7373;
const FIX_1_175875602: i32 = 9633;
const FIX_1_501321110: i32 = 12299;
const FIX_1_847759065: i32 = 15137;
const FIX_1_961570560: i32 = 16069;
const FIX_2_053119869: i32 = 16819;
const FIX_2_562915447: i32 = 20995;
const FIX_3_072711026: i32 = 25172;

#[inline(always)]
fn descale(x: i32, n: i32) -> i32 { (x + (1 << (n - 1))) >> n }

/// libjpeg-turbo's `idct_range_limit[x & RANGE_MASK]` (prepare_range_limit_table, 8-bit):
/// x + 128 clamped for -128..=383 and -384..=-129 (by the table's two halves).
#[inline(always)]
fn range_limit(x: i32) -> i16 {
    let idx = x & 1023;
    (if idx < 128 { idx + 128 } else if idx < 512 { 255 } else if idx < 896 { 0 } else { idx - 896 }) as i16
}

#[allow(clippy::too_many_lines)]
pub fn idct_int(in_vector: &mut [i32; 64], out_vector: &mut [i16], stride: usize) {
    let mut ws = [0i32; 64];
    // Pass 1: columns from the input, into the work array.
    for col in 0..8 {
        let c = |row: usize| in_vector[row * 8 + col];
        if (1..8).all(|r| c(r) == 0) {
            let dcval = c(0) << PASS1_BITS;
            for row in 0..8 { ws[row * 8 + col] = dcval; }
            continue;
        }
        // Even part.
        let (z2, z3) = (c(2), c(6));
        let z1 = (z2 + z3).wrapping_mul(FIX_0_541196100);
        let tmp2 = z1.wrapping_add(z3.wrapping_mul(-FIX_1_847759065));
        let tmp3 = z1.wrapping_add(z2.wrapping_mul(FIX_0_765366865));
        let (z2, z3) = (c(0), c(4));
        let tmp0 = (z2 + z3) << CONST_BITS;
        let tmp1 = (z2 - z3) << CONST_BITS;
        let (tmp10, tmp13, tmp11, tmp12) = (tmp0 + tmp3, tmp0 - tmp3, tmp1 + tmp2, tmp1 - tmp2);
        // Odd part.
        let (mut t0, mut t1, mut t2, mut t3) = (c(7), c(5), c(3), c(1));
        let (z1, z2, z3, z4) = (t0 + t3, t1 + t2, t0 + t2, t1 + t3);
        let z5 = (z3 + z4).wrapping_mul(FIX_1_175875602);
        t0 = t0.wrapping_mul(FIX_0_298631336);
        t1 = t1.wrapping_mul(FIX_2_053119869);
        t2 = t2.wrapping_mul(FIX_3_072711026);
        t3 = t3.wrapping_mul(FIX_1_501321110);
        let z1 = z1.wrapping_mul(-FIX_0_899976223);
        let z2 = z2.wrapping_mul(-FIX_2_562915447);
        let z3 = z3.wrapping_mul(-FIX_1_961570560) + z5;
        let z4 = z4.wrapping_mul(-FIX_0_390180644) + z5;
        t0 += z1 + z3;
        t1 += z2 + z4;
        t2 += z2 + z3;
        t3 += z1 + z4;
        let n = CONST_BITS - PASS1_BITS;
        ws[col] = descale(tmp10 + t3, n);
        ws[7 * 8 + col] = descale(tmp10 - t3, n);
        ws[8 + col] = descale(tmp11 + t2, n);
        ws[6 * 8 + col] = descale(tmp11 - t2, n);
        ws[2 * 8 + col] = descale(tmp12 + t1, n);
        ws[5 * 8 + col] = descale(tmp12 - t1, n);
        ws[3 * 8 + col] = descale(tmp13 + t0, n);
        ws[4 * 8 + col] = descale(tmp13 - t0, n);
    }
    // Pass 2: rows from the work array, to the output.
    let mut pos = 0;
    for row in 0..8 {
        let w = |c: usize| ws[row * 8 + c];
        let out = &mut out_vector[pos..pos + 8];
        pos += stride;
        if (1..8).all(|c| w(c) == 0) {
            let v = range_limit(descale(w(0), PASS1_BITS + 3));
            out.iter_mut().for_each(|o| *o = v);
            continue;
        }
        let (z2, z3) = (w(2), w(6));
        let z1 = (z2 + z3).wrapping_mul(FIX_0_541196100);
        let tmp2 = z1.wrapping_add(z3.wrapping_mul(-FIX_1_847759065));
        let tmp3 = z1.wrapping_add(z2.wrapping_mul(FIX_0_765366865));
        let tmp0 = (w(0) + w(4)) << CONST_BITS;
        let tmp1 = (w(0) - w(4)) << CONST_BITS;
        let (tmp10, tmp13, tmp11, tmp12) = (tmp0 + tmp3, tmp0 - tmp3, tmp1 + tmp2, tmp1 - tmp2);
        let (mut t0, mut t1, mut t2, mut t3) = (w(7), w(5), w(3), w(1));
        let (z1, z2, z3, z4) = (t0 + t3, t1 + t2, t0 + t2, t1 + t3);
        let z5 = (z3 + z4).wrapping_mul(FIX_1_175875602);
        t0 = t0.wrapping_mul(FIX_0_298631336);
        t1 = t1.wrapping_mul(FIX_2_053119869);
        t2 = t2.wrapping_mul(FIX_3_072711026);
        t3 = t3.wrapping_mul(FIX_1_501321110);
        let z1 = z1.wrapping_mul(-FIX_0_899976223);
        let z2 = z2.wrapping_mul(-FIX_2_562915447);
        let z3 = z3.wrapping_mul(-FIX_1_961570560) + z5;
        let z4 = z4.wrapping_mul(-FIX_0_390180644) + z5;
        t0 += z1 + z3;
        t1 += z2 + z4;
        t2 += z2 + z3;
        t3 += z1 + z4;
        let n = CONST_BITS + PASS1_BITS + 3;
        out[0] = range_limit(descale(tmp10 + t3, n));
        out[7] = range_limit(descale(tmp10 - t3, n));
        out[1] = range_limit(descale(tmp11 + t2, n));
        out[6] = range_limit(descale(tmp11 - t2, n));
        out[2] = range_limit(descale(tmp12 + t1, n));
        out[5] = range_limit(descale(tmp12 - t1, n));
        out[3] = range_limit(descale(tmp13 + t0, n));
        out[4] = range_limit(descale(tmp13 - t0, n));
    }
}
