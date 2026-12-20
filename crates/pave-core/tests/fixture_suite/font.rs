// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

//! A tiny TrueType font made from scratch for the fixtures (nothing third-party to license): every
//! printable ASCII character is a filled box, space is empty, all 600 units wide (1000 per em).
//! Box heights vary by character so that text has shape; the font is the same on every run.

pub const ADVANCE: u16 = 600;
pub const ASCENT: i16 = 800;
pub const DESCENT: i16 = -200;
pub const CAP_HEIGHT: i16 = 700;
/// Glyph id of a character: .notdef 0, space 1, '!' 2 ... '~' 95.
pub fn glyph_id(c: u8) -> u16 {
    if (0x20..=0x7e).contains(&c) {
        (c - 0x1f) as u16
    } else {
        0
    }
}
pub const NUM_GLYPHS: u16 = 96;

fn be16(v: &mut Vec<u8>, x: u16) {
    v.extend_from_slice(&x.to_be_bytes());
}
fn be32(v: &mut Vec<u8>, x: u32) {
    v.extend_from_slice(&x.to_be_bytes());
}
fn checksum(data: &[u8]) -> u32 {
    data.chunks(4)
        .map(|c| {
            let mut b = [0u8; 4];
            b[..c.len()].copy_from_slice(c);
            u32::from_be_bytes(b)
        })
        .fold(0u32, u32::wrapping_add)
}

/// The box of a glyph (x0, y0, x1, y1), or None for space and .notdef.
fn glyph_box(gid: u16) -> Option<(i16, i16, i16, i16)> {
    if gid < 2 {
        return None;
    }
    let c = gid as u8 + 0x1f;
    let top = if c.is_ascii_lowercase() {
        500
    } else {
        CAP_HEIGHT
    };
    let bottom = if b"gjpqy".contains(&c) { -180 } else { 0 };
    Some((60, bottom, 540, top))
}

/// The font program (a FontFile2 stream's data).
pub fn truetype() -> Vec<u8> {
    truetype_with(ASCENT, DESCENT, true)
}

/// The font program with hhea's ascender and descender `ascent` and `descent` (OS/2 and the
/// font descriptor keep ASCENT and DESCENT), without its cmap table unless `cmap`.
pub fn truetype_with(ascent: i16, descent: i16, cmap_table: bool) -> Vec<u8> {
    // glyf and loca (long offsets).
    let mut glyf = Vec::new();
    let mut loca = Vec::new();
    for gid in 0..NUM_GLYPHS {
        be32(&mut loca, glyf.len() as u32);
        if let Some((x0, y0, x1, y1)) = glyph_box(gid) {
            be16(&mut glyf, 1); // one contour
            for v in [x0, y0, x1, y1] {
                be16(&mut glyf, v as u16);
            }
            be16(&mut glyf, 3); // last point of the contour
            be16(&mut glyf, 0); // no instructions
            glyf.extend_from_slice(&[0x01; 4]); // four on-curve points, 16-bit deltas
            for dx in [x0, x1 - x0, 0, x0 - x1] {
                be16(&mut glyf, dx as u16);
            }
            for dy in [y0, 0, y1 - y0, 0] {
                be16(&mut glyf, dy as u16);
            }
            while glyf.len() % 4 != 0 {
                glyf.push(0);
            }
        }
    }
    be32(&mut loca, glyf.len() as u32);

    let mut head = Vec::new();
    be32(&mut head, 0x0001_0000);
    be32(&mut head, 0x0001_0000);
    be32(&mut head, 0);
    be32(&mut head, 0x5F0F_3CF5);
    be16(&mut head, 0x000B);
    be16(&mut head, 1000);
    head.extend_from_slice(&[0; 16]); // created, modified
    for v in [0i16, -180, ADVANCE as i16, CAP_HEIGHT] {
        be16(&mut head, v as u16);
    }
    be16(&mut head, 0);
    be16(&mut head, 8);
    be16(&mut head, 2);
    be16(&mut head, 1);
    be16(&mut head, 0);

    let mut hhea = Vec::new();
    be32(&mut hhea, 0x0001_0000);
    for v in [ascent, descent, 0] {
        be16(&mut hhea, v as u16);
    }
    be16(&mut hhea, ADVANCE);
    be16(&mut hhea, 0);
    be16(&mut hhea, 0);
    be16(&mut hhea, ADVANCE);
    be16(&mut hhea, 1);
    be16(&mut hhea, 0);
    be16(&mut hhea, 0);
    hhea.extend_from_slice(&[0; 8]);
    be16(&mut hhea, 0);
    be16(&mut hhea, NUM_GLYPHS);

    let mut hmtx = Vec::new();
    for gid in 0..NUM_GLYPHS {
        be16(&mut hmtx, ADVANCE);
        be16(&mut hmtx, glyph_box(gid).map_or(0, |b| b.0 as u16));
    }

    let mut maxp = Vec::new();
    be32(&mut maxp, 0x0001_0000);
    be16(&mut maxp, NUM_GLYPHS);
    for v in [4u16, 1, 0, 0, 2, 0, 0, 0, 0, 0, 0, 0, 0] {
        be16(&mut maxp, v);
    }

    // cmap: (3,1) format 4, one segment 0x20-0x7E plus the closing one.
    let mut sub = Vec::new();
    be16(&mut sub, 4);
    be16(&mut sub, 0);
    be16(&mut sub, 0);
    be16(&mut sub, 4);
    be16(&mut sub, 4);
    be16(&mut sub, 1);
    be16(&mut sub, 0); // segCountX2, searchRange, entrySelector, rangeShift
    be16(&mut sub, 0x7e);
    be16(&mut sub, 0xffff);
    be16(&mut sub, 0);
    be16(&mut sub, 0x20);
    be16(&mut sub, 0xffff);
    be16(&mut sub, (1i32 - 0x20) as u16);
    be16(&mut sub, 1);
    be16(&mut sub, 0);
    be16(&mut sub, 0);
    let len = sub.len() as u16;
    sub[2..4].copy_from_slice(&len.to_be_bytes());
    let mut cmap = Vec::new();
    be16(&mut cmap, 0);
    be16(&mut cmap, 1);
    be16(&mut cmap, 3);
    be16(&mut cmap, 1);
    be32(&mut cmap, 12);
    cmap.extend_from_slice(&sub);

    // name: family, subfamily, full name, PostScript name (Windows, UTF-16BE).
    let names: [(u16, &str); 4] = [
        (1, "PaveBox"),
        (2, "Regular"),
        (4, "PaveBox"),
        (6, "PaveBox"),
    ];
    let mut strings = Vec::new();
    let mut name = Vec::new();
    be16(&mut name, 0);
    be16(&mut name, names.len() as u16);
    be16(&mut name, 6 + 12 * names.len() as u16);
    for (id, s) in names {
        let utf16: Vec<u8> = s.encode_utf16().flat_map(u16::to_be_bytes).collect();
        for v in [3u16, 1, 0x409, id, utf16.len() as u16, strings.len() as u16] {
            be16(&mut name, v);
        }
        strings.extend_from_slice(&utf16);
    }
    name.extend_from_slice(&strings);

    let mut os2 = Vec::new();
    be16(&mut os2, 1);
    be16(&mut os2, ADVANCE);
    be16(&mut os2, 400);
    be16(&mut os2, 5);
    be16(&mut os2, 0);
    for v in [650u16, 600, 0, 75, 650, 600, 0, 350, 50, 250] {
        be16(&mut os2, v);
    }
    be16(&mut os2, 0); // family class
    os2.extend_from_slice(&[2, 11, 6, 9, 2, 2, 4, 2, 2, 4]); // panose
    be32(&mut os2, 1);
    be32(&mut os2, 0);
    be32(&mut os2, 0);
    be32(&mut os2, 0); // Basic Latin
    os2.extend_from_slice(b"PAVE");
    be16(&mut os2, 0x40);
    be16(&mut os2, 0x20);
    be16(&mut os2, 0x7e);
    for v in [ASCENT, DESCENT, 0] {
        be16(&mut os2, v as u16);
    }
    be16(&mut os2, ASCENT as u16);
    be16(&mut os2, (-DESCENT) as u16);
    be32(&mut os2, 1);
    be32(&mut os2, 0);

    let mut post = Vec::new();
    be32(&mut post, 0x0003_0000);
    be32(&mut post, 0);
    be16(&mut post, (-100i16) as u16);
    be16(&mut post, 50);
    post.extend_from_slice(&[0; 20]);

    let tables: Vec<(&[u8; 4], Vec<u8>)> = [
        (b"OS/2", os2),
        (b"cmap", cmap),
        (b"glyf", glyf),
        (b"head", head),
        (b"hhea", hhea),
        (b"hmtx", hmtx),
        (b"loca", loca),
        (b"maxp", maxp),
        (b"name", name),
        (b"post", post),
    ]
    .into_iter()
    .filter(|(tag, _)| cmap_table || *tag != b"cmap")
    .collect();
    let mut font = Vec::new();
    be32(&mut font, 0x0001_0000);
    be16(&mut font, tables.len() as u16);
    // searchRange, entrySelector, rangeShift (8 to 15 tables)
    be16(&mut font, 128);
    be16(&mut font, 3);
    be16(&mut font, (16 * tables.len() - 128) as u16);
    let mut offset = 12 + 16 * tables.len();
    let mut body = Vec::new();
    let mut head_at = 0;
    for (tag, data) in &tables {
        font.extend_from_slice(*tag);
        be32(&mut font, checksum(data));
        be32(&mut font, offset as u32);
        be32(&mut font, data.len() as u32);
        if *tag == b"head" {
            head_at = offset;
        }
        body.extend_from_slice(data);
        while body.len() % 4 != 0 {
            body.push(0);
        }
        offset = 12 + 16 * tables.len() + body.len();
    }
    font.extend_from_slice(&body);
    let adjust = 0xB1B0_AFBAu32.wrapping_sub(checksum(&font));
    font[head_at + 8..head_at + 12].copy_from_slice(&adjust.to_be_bytes());
    font
}
