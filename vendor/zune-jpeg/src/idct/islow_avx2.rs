//! PAVE: libjpeg-turbo's `jpeg_idct_islow` (see `scalar::idct_int`) with AVX2, eight columns
//! (pass 1) or eight rows (pass 2) at a time in 32-bit lanes. Every lane does the scalar
//! code's arithmetic, the same wrapping 32-bit operations in the same order, and takes the
//! same shortcut for a column or row whose AC terms are zero (by blending), so the samples
//! are the scalar code's to the bit.
use std::arch::x86_64::*;

const CONST_BITS: i32 = 13;
const PASS1_BITS: i32 = 2;

/// Whether the processor has AVX2 (then `idct_int_avx2` may be called).
pub fn available() -> bool { is_x86_feature_detected!("avx2") }

/// `scalar::idct_int`, for a processor with AVX2 (`available`).
pub fn idct_int_avx2(in_vector: &mut [i32; 64], out_vector: &mut [i16], stride: usize) {
    assert!(out_vector.len() >= 7 * stride + 8);
    // SAFETY: the caller chose this function because `available()` said AVX2 is there, and
    // the output holds eight rows of eight samples `stride` apart (checked above).
    unsafe { idct(in_vector, out_vector, stride) }
}

#[target_feature(enable = "avx2")]
unsafe fn idct(in_vector: &[i32; 64], out_vector: &mut [i16], stride: usize) {
    let row = |r: usize| _mm256_loadu_si256(in_vector.as_ptr().add(r * 8).cast());
    let c = [row(0), row(1), row(2), row(3), row(4), row(5), row(6), row(7)];
    let zero = _mm256_setzero_si256();
    let ac = _mm256_or_si256(_mm256_or_si256(_mm256_or_si256(c[1], c[2]), _mm256_or_si256(c[3], c[4])), _mm256_or_si256(_mm256_or_si256(c[5], c[6]), c[7]));
    // A block without AC terms: both passes take their shortcut everywhere, and every
    // sample is range_limit(descale(DC << PASS1_BITS, PASS1_BITS + 3)).
    if _mm256_testz_si256(_mm256_or_si256(ac, _mm256_blend_epi32::<1>(c[0], zero)), _mm256_set1_epi32(-1)) == 1 {
        let dc = in_vector[0].wrapping_shl(PASS1_BITS as u32);
        let dcval = _mm256_srai_epi32::<{ PASS1_BITS + 3 }>(_mm256_add_epi32(_mm256_set1_epi32(dc), _mm256_set1_epi32(1 << (PASS1_BITS + 3 - 1))));
        let v = _mm256_castsi256_si128(_mm256_permute4x64_epi64::<0b11_01_10_00>(_mm256_packs_epi32(range_limit(dcval), zero)));
        for r in 0..8 { _mm_storeu_si128(out_vector[r * stride..r * stride + 8].as_mut_ptr().cast(), v); }
        return;
    }
    // Pass 1: columns (a lane each), into the work rows.
    let mut ws = pass(&c, CONST_BITS - PASS1_BITS);
    let dc_only = _mm256_cmpeq_epi32(ac, zero);
    let dcval = _mm256_slli_epi32::<PASS1_BITS>(c[0]);
    for w in ws.iter_mut() { *w = _mm256_blendv_epi8(*w, dcval, dc_only); }
    // Pass 2: rows (a lane each), from the work array's columns.
    transpose(&mut ws);
    let mut out = pass(&ws, CONST_BITS + PASS1_BITS + 3);
    let ac = _mm256_or_si256(_mm256_or_si256(_mm256_or_si256(ws[1], ws[2]), _mm256_or_si256(ws[3], ws[4])), _mm256_or_si256(_mm256_or_si256(ws[5], ws[6]), ws[7]));
    let dc_only = _mm256_cmpeq_epi32(ac, zero);
    let dcval = _mm256_srai_epi32::<{ PASS1_BITS + 3 }>(_mm256_add_epi32(ws[0], _mm256_set1_epi32(1 << (PASS1_BITS + 3 - 1))));
    for o in out.iter_mut() { *o = range_limit(_mm256_blendv_epi8(*o, dcval, dc_only)); }
    // Lanes are rows: back to rows of samples.
    transpose(&mut out);
    for r in (0..8).step_by(2) {
        let packed = _mm256_permute4x64_epi64::<0b11_01_10_00>(_mm256_packs_epi32(out[r], out[r + 1]));
        _mm_storeu_si128(out_vector[r * stride..r * stride + 8].as_mut_ptr().cast(), _mm256_castsi256_si128(packed));
        _mm_storeu_si128(out_vector[(r + 1) * stride..(r + 1) * stride + 8].as_mut_ptr().cast(), _mm256_extracti128_si256::<1>(packed));
    }
}

/// One pass of the IDCT over eight lanes: `v[k]` holds input `k` of each lane; gives
/// output `k` of each lane, descaled by `n` bits (the scalar code's even and odd parts).
#[target_feature(enable = "avx2")]
unsafe fn pass(v: &[__m256i; 8], n: i32) -> [__m256i; 8] {
    let k = |x: i32| _mm256_set1_epi32(x);
    let (add, sub, mul) = (|a, b| _mm256_add_epi32(a, b), |a, b| _mm256_sub_epi32(a, b), |a, b| _mm256_mullo_epi32(a, b));
    // Even part.
    let (z2, z3) = (v[2], v[6]);
    let z1 = mul(add(z2, z3), k(4433));
    let tmp2 = add(z1, mul(z3, k(-15137)));
    let tmp3 = add(z1, mul(z2, k(6270)));
    let (z2, z3) = (v[0], v[4]);
    let tmp0 = _mm256_slli_epi32::<CONST_BITS>(add(z2, z3));
    let tmp1 = _mm256_slli_epi32::<CONST_BITS>(sub(z2, z3));
    let (tmp10, tmp13, tmp11, tmp12) = (add(tmp0, tmp3), sub(tmp0, tmp3), add(tmp1, tmp2), sub(tmp1, tmp2));
    // Odd part.
    let (t0, t1, t2, t3) = (v[7], v[5], v[3], v[1]);
    let (z1, z2, z3, z4) = (add(t0, t3), add(t1, t2), add(t0, t2), add(t1, t3));
    let z5 = mul(add(z3, z4), k(9633));
    let (t0, t1, t2, t3) = (mul(t0, k(2446)), mul(t1, k(16819)), mul(t2, k(25172)), mul(t3, k(12299)));
    let z1 = mul(z1, k(-7373));
    let z2 = mul(z2, k(-20995));
    let z3 = add(mul(z3, k(-16069)), z5);
    let z4 = add(mul(z4, k(-3196)), z5);
    let t0 = add(t0, add(z1, z3));
    let t1 = add(t1, add(z2, z4));
    let t2 = add(t2, add(z2, z3));
    let t3 = add(t3, add(z1, z4));
    let round = k(1 << (n - 1));
    let shift = _mm_cvtsi32_si128(n);
    let descale = |x: __m256i| _mm256_sra_epi32(add(x, round), shift);
    [
        descale(add(tmp10, t3)),
        descale(add(tmp11, t2)),
        descale(add(tmp12, t1)),
        descale(add(tmp13, t0)),
        descale(sub(tmp13, t0)),
        descale(sub(tmp12, t1)),
        descale(sub(tmp11, t2)),
        descale(sub(tmp10, t3)),
    ]
}

/// `scalar::range_limit` of each lane.
#[target_feature(enable = "avx2")]
unsafe fn range_limit(x: __m256i) -> __m256i {
    let idx = _mm256_and_si256(x, _mm256_set1_epi32(1023));
    let below = |n: i32| _mm256_cmpgt_epi32(_mm256_set1_epi32(n), idx);
    let mut r = _mm256_sub_epi32(idx, _mm256_set1_epi32(896));
    r = _mm256_blendv_epi8(r, _mm256_setzero_si256(), below(896));
    r = _mm256_blendv_epi8(r, _mm256_set1_epi32(255), below(512));
    _mm256_blendv_epi8(r, _mm256_add_epi32(idx, _mm256_set1_epi32(128)), below(128))
}

/// Transposes eight vectors of eight 32-bit lanes (as a matrix, a vector a row).
#[target_feature(enable = "avx2")]
unsafe fn transpose(m: &mut [__m256i; 8]) {
    let t0 = _mm256_unpacklo_epi32(m[0], m[1]);
    let t1 = _mm256_unpackhi_epi32(m[0], m[1]);
    let t2 = _mm256_unpacklo_epi32(m[2], m[3]);
    let t3 = _mm256_unpackhi_epi32(m[2], m[3]);
    let t4 = _mm256_unpacklo_epi32(m[4], m[5]);
    let t5 = _mm256_unpackhi_epi32(m[4], m[5]);
    let t6 = _mm256_unpacklo_epi32(m[6], m[7]);
    let t7 = _mm256_unpackhi_epi32(m[6], m[7]);
    let u0 = _mm256_unpacklo_epi64(t0, t2);
    let u1 = _mm256_unpackhi_epi64(t0, t2);
    let u2 = _mm256_unpacklo_epi64(t1, t3);
    let u3 = _mm256_unpackhi_epi64(t1, t3);
    let u4 = _mm256_unpacklo_epi64(t4, t6);
    let u5 = _mm256_unpackhi_epi64(t4, t6);
    let u6 = _mm256_unpacklo_epi64(t5, t7);
    let u7 = _mm256_unpackhi_epi64(t5, t7);
    m[0] = _mm256_permute2x128_si256::<0x20>(u0, u4);
    m[1] = _mm256_permute2x128_si256::<0x20>(u1, u5);
    m[2] = _mm256_permute2x128_si256::<0x20>(u2, u6);
    m[3] = _mm256_permute2x128_si256::<0x20>(u3, u7);
    m[4] = _mm256_permute2x128_si256::<0x31>(u0, u4);
    m[5] = _mm256_permute2x128_si256::<0x31>(u1, u5);
    m[6] = _mm256_permute2x128_si256::<0x31>(u2, u6);
    m[7] = _mm256_permute2x128_si256::<0x31>(u3, u7);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::idct::scalar::idct_int;

    /// Blocks of every kind (DC only, sparse, dense, columns or rows without AC terms, and
    /// values large enough to wrap) give the scalar code's samples, at any stride.
    #[test]
    fn avx2_islow_matches_the_scalar_code() {
        if !available() { return; }
        let mut seed = 0x9E3779B97F4A7C15u64;
        let mut next = move || { seed ^= seed << 13; seed ^= seed >> 7; seed ^= seed << 17; seed };
        for case in 0..400_000 {
            let mut block = [0i32; 64];
            let kind = case % 8;
            let range: i64 = match kind { 0 | 1 => 2048, 2 | 3 => 2048 * 255, 4 => 1 << 20, 5 => 1 << 31, _ => 64 };
            // (Values that wrap, as they do in a release build, only there: the scalar code's
            // additions check for overflow in a debug build.)
            if cfg!(debug_assertions) && range > 2048 { continue; }
            for (i, v) in block.iter_mut().enumerate() {
                let keep = match kind {
                    0 | 2 => i == 0 || next() % 8 == 0,
                    1 | 3 | 4 | 5 => true,
                    6 => i % 8 == 0 || next() % 5 == 0,
                    _ => i < 8 || next() % 6 == 0,
                };
                if keep { *v = ((next() as i64).rem_euclid(2 * range) - range) as i32; }
            }
            if case % 13 == 0 { block[1..].iter_mut().for_each(|v| *v = 0); }
            let stride = 8 + (case % 3) * 8;
            let (mut a, mut b) = (block, block);
            let (mut sa, mut sb) = (vec![-1i16; 8 * stride], vec![-1i16; 8 * stride]);
            idct_int(&mut a, &mut sa, stride);
            idct_int_avx2(&mut b, &mut sb, stride);
            assert_eq!(sa, sb, "case {case}: {block:?}");
        }
    }
}
