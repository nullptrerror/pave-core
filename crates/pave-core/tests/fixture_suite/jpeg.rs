// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

//! JPEG files of one colour (ITU-T T.81), written by hand.

/// How the colour is stored.
#[derive(Clone, Copy)]
pub enum Marker {
    None,
    /// The marker APP14 of Adobe with this transform: 0 for none, 2 for YCCK.
    Adobe(u8),
}

/// CMYK as YCCK, as Adobe does it: cyan, magenta and yellow are taken for the opposite of RGB.
pub fn ycck([c, m, y, k]: [u8; 4]) -> [u8; 4] {
    let [r, g, b] = [c, m, y].map(|ink| 255. - f64::from(ink));
    let luminance = 0.299 * r + 0.587 * g + 0.114 * b;
    let [cb, cr] = [(b - luminance) / 1.772, (r - luminance) / 1.402];
    let [luminance, cb, cr] = [luminance, 128. + cb, 128. + cr].map(|v| v.round() as u8);
    [luminance, cb, cr, k]
}

/// An image of 8 by 8 pixels that all have these samples.
pub fn flat(samples: &[u8], marker: Marker) -> Vec<u8> {
    let mut file = vec![0xff, 0xd8];
    let mut segment = |code: u8, body: &[u8]| {
        file.extend([0xff, code]);
        file.extend((body.len() as u16 + 2).to_be_bytes());
        file.extend(body);
    };
    if let Marker::Adobe(transform) = marker {
        segment(
            0xee,
            &[b"Adobe\0\x64\0\0\0\0" as &[u8], &[transform]].concat(),
        );
    }
    let count = samples.len() as u8;
    segment(0xdb, &[&[0u8][..], &[1; 64]].concat());
    let mut frame = vec![8, 0, 8, 0, 8, count];
    frame.extend((1..=count).flat_map(|component| [component, 0x11, 0]));
    segment(0xc0, &frame);
    // Differences between blocks: 12 codes with 4 bits, one for each number of bits.
    let mut codes = vec![0x00, 0, 0, 0, 12, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
    codes.extend(0..12);
    segment(0xc4, &codes);
    // The rest of a block: only the end, with 1 bit.
    segment(0xc4, &[&[0x10u8, 1][..], &[0; 15], &[0]].concat());
    let mut scan = vec![count];
    scan.extend((1..=count).flat_map(|component| [component, 0]));
    scan.extend([0, 63, 0]);
    segment(0xda, &scan);

    let mut bits = String::new();
    for &sample in samples {
        let level = 8 * (i32::from(sample) - 128);
        let size = (32 - level.unsigned_abs().leading_zeros()) as usize;
        let value = if level < 0 {
            level + (1 << size) - 1
        } else {
            level
        };
        bits += &format!("{size:04b}");
        if size > 0 {
            bits += &format!("{value:0size$b}");
        }
        bits.push('0');
    }
    while !bits.len().is_multiple_of(8) {
        bits.push('1');
    }
    for byte in bits.as_bytes().chunks(8) {
        let byte = u8::from_str_radix(std::str::from_utf8(byte).unwrap(), 2).unwrap();
        file.push(byte);
        if byte == 0xff {
            file.push(0);
        }
    }
    file.extend([0xff, 0xd9]);
    file
}
