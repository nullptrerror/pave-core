/*
 * Copyright (c) 2023.
 *
 * This software is free software;
 *
 * You can redistribute it or modify it under terms of the MIT, Apache License or Zlib license
 */

//! PAVE: libjpeg-turbo's fancy upsampling (jdsample.c: h2v1_fancy_upsample,
//! h1v2_fancy_upsample, h2v2_fancy_upsample), bit for bit, over the component's real
//! downsampled width (`REAL_WIDTH`; rows are padded to whole MCUs). Components only one
//! or two samples wide are replicated, as libjpeg-turbo does.

use core::cell::Cell;

std::thread_local! {
    /// The downsampled width of the component being upsampled (0: the row's length).
    pub static REAL_WIDTH: Cell<usize> = const { Cell::new(0) };
    /// PAVE: use nearest-neighbor (box) sample replication instead of fancy triangle upsampling.
    pub static REPLICATE: Cell<bool> = const { Cell::new(false) };
}

fn replicate() -> bool { REPLICATE.with(Cell::get) }

fn real_width(len: usize) -> usize {
    let w = REAL_WIDTH.with(Cell::get);
    if w == 0 || w > len { len } else { w }
}

/// h2v1_fancy_upsample of one row of `n` (at least 2) samples, writing 2 * n: each output
/// sample 3/4 of the nearer input sample and 1/4 of the farther, the biases 1 and 2
/// alternating; the first and last samples as they are.
fn h2v1_row(input: &[i16], out: &mut [i16]) {
    let n = input.len();
    let out = &mut out[..2 * n];
    out[0] = input[0];
    out[2 * n - 1] = input[n - 1];
    for (pair, w) in out[1..2 * n - 1].chunks_exact_mut(2).zip(input.windows(2)) {
        let (a, b) = (i32::from(w[0]), i32::from(w[1]));
        pair[0] = ((a * 3 + b + 2) >> 2) as i16;
        pair[1] = ((b * 3 + a + 1) >> 2) as i16;
    }
}

/// h2v2_fancy_upsample of one output row from `n` (at least 2) samples and the nearer
/// row's (`other`), writing 2 * n: the column sums 3 * input + other, then horizontally
/// as `h2v1_row` with the biases 8 and 7.
fn h2v2_row(input: &[i16], other: &[i16], out: &mut [i16]) {
    let n = input.len();
    let out = &mut out[..2 * n];
    let sum = |c: usize| i32::from(input[c]) * 3 + i32::from(other[c]);
    out[0] = ((sum(0) * 4 + 8) >> 4) as i16;
    out[2 * n - 1] = ((sum(n - 1) * 4 + 7) >> 4) as i16;
    for ((pair, w), v) in out[1..2 * n - 1].chunks_exact_mut(2).zip(input.windows(2)).zip(other[..n].windows(2)) {
        let a = i32::from(w[0]) * 3 + i32::from(v[0]);
        let b = i32::from(w[1]) * 3 + i32::from(v[1]);
        pair[0] = ((a * 3 + b + 7) >> 4) as i16;
        pair[1] = ((b * 3 + a + 8) >> 4) as i16;
    }
}

fn pad(out: &mut [i16], written: usize) {
    if written == 0 { return; }
    let last = out[written - 1];
    out[written..].iter_mut().for_each(|o| *o = last);
}

pub fn upsample_horizontal(
    input: &[i16], _ref: &[i16], _in_near: &[i16], _scratch: &mut [i16], output: &mut [i16]
) {
    let n = real_width(input.len());
    if n <= 2 || replicate() {
        for c in 0..n { output[2 * c] = input[c]; output[2 * c + 1] = input[c]; }
    } else {
        h2v1_row(&input[..n], output);
    }
    pad(output, 2 * n);
}

/// h1v2: the row above (`in_near`) and below (`in_far`) weigh 1/4 in the upper and
/// lower output rows, with biases 1 and 2.
pub fn upsample_vertical(
    input: &[i16], in_near: &[i16], in_far: &[i16], _scratch_space: &mut [i16], output: &mut [i16]
) {
    let len = input.len();
    let (top, bottom) = output.split_at_mut(len);
    if replicate() {
        top.copy_from_slice(input);
        bottom.copy_from_slice(input);
        return;
    }
    for c in 0..len {
        let cur = i32::from(input[c]) * 3;
        top[c] = ((cur + i32::from(in_near[c]) + 1) >> 2) as i16;
        bottom[c] = ((cur + i32::from(in_far[c]) + 2) >> 2) as i16;
    }
}

pub fn upsample_hv(
    input: &[i16], in_near: &[i16], in_far: &[i16], _scratch_space: &mut [i16], output: &mut [i16]
) {
    let len = input.len();
    let n = real_width(len);
    let (top, bottom) = output.split_at_mut(2 * len);
    for (row, other) in [(top, in_near), (bottom, in_far)] {
        if n <= 2 || replicate() {
            // h2v2_upsample: plain replication (no vertical filtering either).
            for c in 0..n { row[2 * c] = input[c]; row[2 * c + 1] = input[c]; }
        } else {
            h2v2_row(&input[..n], &other[..n], row);
        }
        pad(row, 2 * n);
    }
}

pub fn upsample_generic(
    input: &[i16], _in_near: &[i16], _in_far: &[i16], _scratch_space: &mut [i16],
    output: &mut [i16]
) {
    // use nearest sample
    let difference = output.len() / input.len();
    if difference > 0 {
        // nearest neighbour
        for (input, chunk_output) in input.iter().zip(output.chunks_exact_mut(difference)) {
            chunk_output.iter_mut().for_each(|x| *x = *input);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The rows as they were written before (from per-column sums, a vector each).
    fn reference(sums: &[i32], vertical: bool, out: &mut [i16]) {
        let n = sums.len();
        if vertical {
            let mut last = sums[0];
            let mut this = sums[0];
            for c in 0..n {
                let next = if c + 1 < n { sums[c + 1] } else { this };
                if c == 0 {
                    out[0] = ((this * 4 + 8) >> 4) as i16;
                } else {
                    out[2 * c] = ((this * 3 + last + 8) >> 4) as i16;
                }
                out[2 * c + 1] = if c + 1 == n { ((this * 4 + 7) >> 4) as i16 } else { ((this * 3 + next + 7) >> 4) as i16 };
                last = this;
                this = next;
            }
        } else {
            for c in 0..n {
                let v = sums[c];
                out[2 * c] = if c == 0 { v as i16 } else { ((v * 3 + sums[c - 1] + 1) >> 2) as i16 };
                out[2 * c + 1] = if c + 1 == n { v as i16 } else { ((v * 3 + sums[c + 1] + 2) >> 2) as i16 };
            }
        }
    }

    /// Rows of every width from 2, of samples anywhere in i16 (the IDCT's are 0..=255),
    /// upsample as they did.
    #[test]
    fn rows_upsample_as_they_did() {
        let mut seed = 0x2545F4914F6CDD1Du64;
        let mut next = move || { seed ^= seed << 13; seed ^= seed >> 7; seed ^= seed << 17; seed };
        for case in 0..20_000 {
            let n = 2 + (next() % 70) as usize;
            let range = if case % 2 == 0 { 256 } else { 65536 };
            let mut sample = || ((next() % range) as i64 - if range == 256 { 0 } else { 32768 }) as i16;
            let input: Vec<i16> = (0..n).map(|_| sample()).collect();
            let other: Vec<i16> = (0..n).map(|_| sample()).collect();
            let (mut a, mut b) = (vec![0i16; 2 * n], vec![0i16; 2 * n]);
            reference(&input.iter().map(|&v| i32::from(v)).collect::<Vec<_>>(), false, &mut a);
            h2v1_row(&input, &mut b);
            assert_eq!(a, b, "h2v1 {input:?}");
            let sums: Vec<i32> = (0..n).map(|c| i32::from(input[c]) * 3 + i32::from(other[c])).collect();
            reference(&sums, true, &mut a);
            h2v2_row(&input, &other, &mut b);
            assert_eq!(a, b, "h2v2 {input:?} {other:?}");
        }
    }
}
