// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

//! Tiny fonts made from scratch for the fixtures (nothing third-party to license), the same on
//! every run. In the TrueType font every printable ASCII character is a filled box, space is empty,
//! and all are 600 units wide (1000 per em); box heights vary by character so that text has shape.
//! The CFF and Type 1 fonts hold a box of a given width for each glyph asked for.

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
    truetype_with(ASCENT, DESCENT, &[(3, 1)])
}

/// The font program with hhea's ascender and descender `ascent` and `descent` (OS/2 and the
/// font descriptor keep ASCENT and DESCENT), and a cmap table with the same map for each of the
/// platforms and encodings `cmaps`, or none.
pub fn truetype_with(ascent: i16, descent: i16, cmaps: &[(u16, u16)]) -> Vec<u8> {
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

    // cmap: format 4, one segment 0x20-0x7E plus the closing one.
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
    be16(&mut cmap, cmaps.len() as u16);
    for &(platform, encoding) in cmaps {
        be16(&mut cmap, platform);
        be16(&mut cmap, encoding);
        be32(&mut cmap, 4 + 8 * cmaps.len() as u32);
    }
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
    .filter(|(tag, _)| !cmaps.is_empty() || *tag != b"cmap")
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

/// A 16-bit number as DICTs and charstrings write it.
fn number(v: &mut Vec<u8>, x: i16) {
    v.push(28);
    v.extend_from_slice(&x.to_be_bytes());
}

fn index(items: &[Vec<u8>]) -> Vec<u8> {
    let mut v = Vec::new();
    be16(&mut v, items.len() as u16);
    if items.is_empty() {
        return v;
    }
    v.push(4);
    let mut offset = 1;
    be32(&mut v, offset);
    for item in items {
        offset += item.len() as u32;
        be32(&mut v, offset);
    }
    v.extend(items.concat());
    v
}

/// The string id of a printable ASCII character's name in a CFF program.
pub fn string_id(c: u8) -> u16 {
    u16::from(c) - 31
}

/// A CFF program (a FontFile3 stream's data) with `.notdef` and one box for each of `glyphs`: its
/// string id, or its CID if `cid_keyed`, and its width.
pub fn cff(glyphs: &[(u16, i16)], cid_keyed: bool) -> Vec<u8> {
    cff_with(glyphs, cid_keyed, None, &[])
}

/// The CFF program with `last` as the charstring of the last glyph, if given, and with global
/// subroutines.
pub fn cff_with(
    glyphs: &[(u16, i16)],
    cid_keyed: bool,
    last: Option<&[u8]>,
    subroutines: &[Vec<u8>],
) -> Vec<u8> {
    let outline = |width: Option<i16>| {
        let mut code = Vec::new();
        for (numbers, operator) in [
            (vec![60, 0], 21u8), // rmoveto
            (vec![480], 6),      // hlineto
            (vec![700], 7),      // vlineto
            (vec![-480], 6),     // hlineto
        ] {
            if let (21, Some(width)) = (operator, width) {
                number(&mut code, width - 500); // the difference from nominalWidthX
            }
            numbers.into_iter().for_each(|n| number(&mut code, n));
            code.push(operator);
        }
        code.push(14); // endchar
        code
    };
    let mut char_strings = vec![outline(None)];
    let mut charset = vec![0];
    for &(id, width) in glyphs {
        char_strings.push(outline(Some(width)));
        be16(&mut charset, id);
    }
    if let (Some(last), Some(code)) = (last, char_strings.last_mut()) {
        *code = last.to_vec();
    }
    let char_strings = index(&char_strings);
    let mut private = Vec::new();
    number(&mut private, ADVANCE as i16);
    private.push(20); // defaultWidthX
    number(&mut private, 500);
    private.push(21); // nominalWidthX

    let offset = |v: &mut Vec<u8>, x: usize| {
        v.push(29);
        be32(v, x as u32);
    };
    let strings: Vec<Vec<u8>> = [&b"Adobe"[..], b"Identity"].map(<[u8]>::to_vec).into();
    let strings = index(if cid_keyed { &strings } else { &[] });
    // The offsets always take five bytes, so the length of the first try is right.
    let write = |start: usize| {
        let private_at = start;
        let charset_at = private_at + private.len();
        let char_strings_at = charset_at + charset.len();
        let select_at = char_strings_at + char_strings.len();
        let mut dict = Vec::new();
        let mut font_dict = Vec::new();
        let private_entry = |v: &mut Vec<u8>| {
            offset(v, private.len());
            offset(v, private_at);
            v.push(18);
        };
        if cid_keyed {
            [391, 392, 0].iter().for_each(|&n| number(&mut dict, n));
            dict.extend([12, 30]); // ROS
            offset(&mut dict, select_at);
            dict.extend([12, 37]); // FDSelect
            offset(&mut dict, select_at + 2 + glyphs.len());
            dict.extend([12, 36]); // FDArray
            private_entry(&mut font_dict);
        } else {
            private_entry(&mut dict);
        }
        offset(&mut dict, charset_at);
        dict.push(15);
        offset(&mut dict, char_strings_at);
        dict.push(17);
        let mut font = vec![1, 0, 4, 4];
        font.extend(index(&[b"PaveBoxC".to_vec()]));
        font.extend(index(&[dict]));
        font.extend(&strings);
        font.extend(index(subroutines));
        let end = font.len();
        for part in [&private, &charset, &char_strings] {
            font.extend(part);
        }
        if cid_keyed {
            font.resize(font.len() + 2 + glyphs.len(), 0); // format 0, the first font for all
            font.extend(index(&[font_dict]));
        }
        (font, end)
    };
    write(write(0).1).0
}

/// Encrypts a part of a Type 1 program; `key` tells the two layers apart.
fn encrypt(plain: &[u8], mut key: u16) -> Vec<u8> {
    let four_first = [0; 4].iter().chain(plain);
    four_first
        .map(|&b| {
            let cipher = b ^ (key >> 8) as u8;
            key = u16::from(cipher)
                .wrapping_add(key)
                .wrapping_mul(52845)
                .wrapping_add(22719);
            cipher
        })
        .collect()
}

/// A Type 1 program (a FontFile stream's data) with `.notdef` and one box for each of `glyphs`:
/// its name and its width. Also the lengths of its clear and encrypted parts.
pub fn type1(glyphs: &[(&str, i16)]) -> (Vec<u8>, [usize; 2]) {
    // Numbers from -107 to 107 take one byte; 255 starts one of 32 bits.
    let number = |v: &mut Vec<u8>, x: i16| {
        v.push(255);
        v.extend_from_slice(&i32::from(x).to_be_bytes());
    };
    let mut private =
        b"dup /Private 3 dict dup begin /BlueValues [] def /password 5839 def\n".to_vec();
    private.extend(format!("2 index /CharStrings {} dict dup begin\n", glyphs.len() + 1).bytes());
    for &(name, width) in std::iter::once(&(".notdef", ADVANCE as i16)).chain(glyphs) {
        let mut code = Vec::new();
        for (numbers, operator) in [
            (vec![60, width], 13u8), // hsbw
            (vec![0], 4),            // vmoveto
            (vec![480], 6),          // hlineto
            (vec![700], 7),          // vlineto
            (vec![-480], 6),         // hlineto
            (vec![], 9),             // closepath
            (vec![], 14),            // endchar
        ] {
            numbers.into_iter().for_each(|n| number(&mut code, n));
            code.push(operator);
        }
        let code = encrypt(&code, 4330);
        private.extend(format!("/{name} {} RD ", code.len()).bytes());
        private.extend(code);
        private.extend(b" ND\n");
    }
    private.extend(b"end end readonly put noaccess put dup /FontName get exch definefont pop mark currentfile closefile\n");
    let mut font = b"%!PS-AdobeFont-1.0: PaveBoxT1\n\
        11 dict begin /FontName /PaveBoxT1 def /FontType 1 def /PaintType 0 def\n\
        /FontMatrix [0.001 0 0 0.001 0 0] readonly def /FontBBox {0 0 600 700} readonly def\n\
        /Encoding StandardEncoding def currentdict end currentfile eexec\n"
        .to_vec();
    let clear = font.len();
    font.extend(encrypt(&private, 55665));
    let encrypted = font.len() - clear;
    (font, [clear, encrypted])
}
