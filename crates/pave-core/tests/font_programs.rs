// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

//! The readers of font programs, on fonts made from scratch.

mod fixture_suite;

use fixture_suite::font;
use pave_core::font_program::{cff::Cff, truetype::TrueType, type1::Type1, FontProgram};

fn be16(values: &[u16]) -> Vec<u8> {
    values.iter().flat_map(|v| v.to_be_bytes()).collect()
}

/// A TrueType program with these tables and just enough of the required ones: 5 glyphs, 2048 units
/// per em, and widths of their own for the first two.
fn truetype(extra: &[(&[u8; 4], Vec<u8>)]) -> Vec<u8> {
    let mut head = vec![0; 54];
    head[18..20].copy_from_slice(&2048u16.to_be_bytes());
    let mut hhea = vec![0; 36];
    hhea[35] = 2;
    let mut tables = vec![
        (b"head", head),
        (b"hhea", hhea),
        (b"hmtx", be16(&[1024, 0, 512, 0])),
        (b"loca", be16(&[0, 10, 10, 30, 30, 30])),
        (b"maxp", be16(&[1, 0, 5])),
    ];
    tables.extend(extra.iter().cloned());
    let mut program = vec![0, 1, 0, 0, 0, tables.len() as u8, 0, 0, 0, 0, 0, 0];
    let mut at = 12 + 16 * tables.len() as u32;
    for (tag, data) in &tables {
        program.extend(*tag);
        for value in [0, at, data.len() as u32] {
            program.extend(value.to_be_bytes());
        }
        at += data.len() as u32;
    }
    tables.iter().for_each(|(_, data)| program.extend(data));
    program
}

/// The glyphs for `codes` in a `cmap` subtable.
fn mapped(subtable: Vec<u8>, codes: &[u32]) -> Vec<Option<u32>> {
    let mut cmap = be16(&[0, 1, 3, 1, 0, 12]);
    cmap.extend(subtable);
    let program = truetype(&[(b"cmap", cmap)]);
    let font = TrueType::parse(&program).expect("font");
    let cmap = font.cmap(3, 1).expect("subtable");
    codes.iter().map(|&code| cmap.glyph(code)).collect()
}

#[test]
fn truetype_widths_and_outlines() {
    let program = truetype(&[]);
    let font = TrueType::parse(&program).expect("font");
    assert_eq!(font.glyph_count(), 5);
    let widths: Vec<_> = (0..5).map(|g| font.width(g)).collect();
    assert_eq!(
        widths,
        [500., 250., 250., 250., 250.].map(Some),
        "the last width is for all glyphs after it"
    );
    let outlines: Vec<_> = (0..6).map(|g| font.has_outline(g)).collect();
    assert_eq!(outlines, [true, false, true, false, false, false]);
}

#[test]
fn truetype_character_maps() {
    let mut bytes = be16(&[0, 262, 0]);
    bytes.extend((0..=255).map(|code| if code == 65 { 3 } else { 0 }));
    assert_eq!(mapped(bytes, &[65, 66, 300]), [Some(3), Some(0), Some(0)]);

    // Two segments, one with a delta and one with a list of glyphs, and the closing one.
    let segments = be16(&[
        4, 0, 0, 6, 0, 0, 0, // segCountX2 = 6
        66, 98, 0xFFFF, 0, // last codes
        65, 97, 0xFFFF, // first codes
        0xFFC1, 1, 1, // deltas: 65 becomes 2
        0, 4, 0, // the list starts 4 bytes after this offset
        3, 0,
    ]);
    assert_eq!(
        mapped(segments, &[64, 65, 66, 97, 98, 99, 0x1_0041]),
        [0, 2, 3, 4, 0, 0, 0].map(Some)
    );

    let trimmed = be16(&[6, 0, 0, 65, 2, 1, 4]);
    assert_eq!(mapped(trimmed, &[64, 65, 66, 67]), [0, 1, 4, 0].map(Some));

    let groups = be16(&[12, 0, 0, 28, 0, 0, 0, 1, 1, 0xF600, 1, 0xF602, 0, 2]);
    assert_eq!(
        mapped(groups, &[0x1_F5FF, 0x1_F600, 0x1_F602, 0x1_F603]),
        [0, 2, 4, 0].map(Some)
    );

    let unread = be16(&[2, 0, 0]);
    assert_eq!(mapped(unread, &[65]), [None], "not read, so not known");
}

#[test]
fn truetype_glyph_names() {
    let mut post = vec![0, 2, 0, 0];
    post.resize(32, 0);
    // Glyph 1 is 'A' of the standard Macintosh order, 2 and 3 have names of their own.
    post.extend(be16(&[4, 0, 36, 258, 259]));
    post.extend(b"\x03one\x03two");
    let program = truetype(&[(b"post", post)]);
    let names = TrueType::parse(&program).expect("font").glyph_names();
    for (name, glyph) in [(".notdef", 0), ("A", 1), ("one", 2), ("two", 3)] {
        assert_eq!(names.get(name.as_bytes()), Some(&glyph), "{name}");
    }
    assert_eq!(names.len(), 4);
}

#[test]
fn cff_names_codes_and_widths() {
    let program = font::cff(
        &[(font::string_id(b'B'), 700), (font::string_id(b'A'), 250)],
        false,
    );
    let font = Cff::parse(&program).expect("font");
    assert!(!font.is_cid_keyed());
    let names = font.glyph_names().expect("names");
    assert_eq!((names[&b"B"[..]], names[&b"A"[..]]), (1, 2));
    // The standard encoding, as the program has none of its own.
    let codes = b"ABC".map(|code| font.encoded(code));
    assert_eq!(codes, [2, 1, 0].map(Some));
    let widths: Vec<_> = (0..4).map(|g| font.width(g)).collect();
    assert_eq!(widths, [Some(600.), Some(700.), Some(250.), None]);
}

#[test]
fn cff_cids() {
    let program = font::cff(&[(34, 700), (900, 250)], true);
    let font = Cff::parse(&program).expect("font");
    assert!(font.is_cid_keyed());
    assert_eq!(font.cids(), Some(vec![0, 34, 900]));
    assert_eq!(font.glyph_names(), None);
    assert_eq!(font.width(2), Some(250.));
}

/// A CFF program in which the last glyph has the charstring `code` and the only global subroutine
/// is `subroutine`.
fn width_of(code: &[u8], subroutine: &[u8]) -> Option<f64> {
    let program = font::cff_with(&[(34, 700)], false, Some(code), &[subroutine.to_vec()]);
    Cff::parse(&program).expect("font").width(1)
}

/// The width is the number too many before the first operator that takes a known count.
#[test]
fn cff_widths_come_before_the_first_operator() {
    // One byte for a number n is n + 139; the nominal width is 500 and the default one 600.
    let n = |value: i32| (value + 139) as u8;
    let none: &[u8] = &[];
    for (code, width) in [
        (vec![14], 600.),                                   // endchar
        (vec![n(20), 14], 520.),                            // width, endchar
        (vec![n(1), n(2), n(65), n(66), 14], 600.),         // an accented letter
        (vec![n(20), n(1), n(2), n(65), n(66), 14], 520.),  // the same with a width
        (vec![n(7), 22, 14], 600.),                         // hmoveto
        (vec![n(20), n(7), 4, 14], 520.),                   // vmoveto
        (vec![n(7), n(8), 21, 14], 600.),                   // rmoveto
        (vec![n(20), n(7), n(8), 21, 14], 520.),            // rmoveto
        (vec![n(1), n(2), n(3), n(4), 18, 14], 600.),       // hstemhm
        (vec![n(20), n(1), n(2), n(3), n(4), 1, 14], 520.), // hstem
        (vec![255, 0, 20, 0x80, 0, 14], 520.5),             // a number with a fraction
    ] {
        assert_eq!(width_of(&code, none), Some(width), "{code:?}");
    }
    // The bias of a short list of subroutines is 107.
    let call = [n(20), n(-107), 29, 14];
    assert_eq!(width_of(&call, &[11]), Some(520.), "return");
    assert_eq!(width_of(&call, &[]), Some(520.), "without a return");
    assert_eq!(
        width_of(&call, &[n(1), 22, 14]),
        Some(520.),
        "in the subroutine"
    );
    assert_eq!(width_of(&call, &[n(-107), 29]), None, "it calls itself");
    assert_eq!(width_of(&[n(5), 29, 14], &[11]), None, "no such subroutine");
}

#[test]
fn type1_names_codes_and_widths() {
    let (program, [clear, _]) = font::type1(&[("B", 700), ("A", 250)]);
    let check = |program: &[u8], what: &str| {
        let font = Type1::parse(program).expect(what);
        let names = font.glyph_names();
        let glyph = |name: &str| names[name.as_bytes()];
        assert_eq!(names.len(), 3, "{what}");
        assert_eq!(font.width(glyph("B")), Some(700.), "{what}");
        assert_eq!(font.width(glyph("A")), Some(250.), "{what}");
        assert_eq!(font.encoded(b'A'), Some(glyph("A")), "{what}");
        assert_eq!(font.encoded(b'C'), Some(0), "{what}");
    };
    check(&program, "binary");

    let (text, encrypted) = program.split_at(clear);
    let digits = encrypted.iter().map(|b| format!("{b:02X}"));
    let hex = [text, digits.collect::<String>().as_bytes()].concat();
    check(&hex, "hexadecimal");

    let segment = |kind: u8, data: &[u8]| {
        let length = (data.len() as u32).to_le_bytes();
        [&[0x80, kind], &length[..], data].concat()
    };
    let segments = [segment(1, text), segment(2, encrypted), vec![0x80, 3]].concat();
    check(&segments, "segments");
}

#[test]
fn type1_encoding_of_its_own() {
    let (program, [clear, _]) = font::type1(&[("B", 700), ("A", 250)]);
    let text = std::str::from_utf8(&program[..clear]).expect("ASCII");
    let own = "/Encoding 256 array 0 1 255 {1 index exch /.notdef put} for\n\
               dup 1 /A put dup 300 /B put dup 2 /C put readonly def";
    let text = text.replace("/Encoding StandardEncoding def", own);
    let program = [text.as_bytes(), &program[clear..]].concat();
    let font = Type1::parse(&program).expect("font");
    let a = font.glyph_names()[&b"A"[..]];
    let codes = [1, 2, b'A', 300u16 as u8].map(|code| font.encoded(code));
    assert_eq!(codes, [a, 0, 0, 0].map(Some));
}

/// Calls everything that reads the program on demand.
fn read_all(data: &[u8]) {
    let Some(program) = FontProgram::parse(data) else {
        return;
    };
    let glyphs = (0..100).chain([65_535, 65_536, u32::MAX]);
    glyphs.for_each(|glyph| {
        program.width(glyph);
    });
    match &program {
        FontProgram::TrueType(font) => {
            for glyph in [0, 1, 95, 65_535, u32::MAX] {
                font.has_outline(glyph);
            }
            for cmap in &font.cmaps {
                for code in [0, 32, 126, 0xF041, 0xFFFF, 0x1_0000, u32::MAX] {
                    cmap.glyph(code);
                }
            }
            font.glyph_names();
        }
        FontProgram::Cff(font) => {
            font.cids();
            font.glyph_names();
            font.encoded(255);
        }
        FontProgram::Type1(font) => {
            font.encoded(255);
        }
    }
}

/// Debug builds also check for overflow.
#[test]
fn damaged_programs_never_cause_a_panic_or_a_hang() {
    let letters = [(34, 700), (35, 250), (36, 600)];
    let programs = [
        font::truetype(),
        font::cff(&letters, false),
        font::cff(&letters, true),
        font::type1(&[("A", 700), ("B", 250)]).0,
    ];
    let began = std::time::Instant::now();
    for program in &programs {
        assert!(FontProgram::parse(program).is_some());
        for end in 0..program.len() {
            read_all(&program[..end]);
        }
        let mut damaged = program.clone();
        for at in 0..program.len() {
            for value in [0, 1, 0x7F, 0x80, 0xFF] {
                damaged[at] = value;
                read_all(&damaged);
            }
            // A number of two or four bytes at its largest.
            for length in [2, 4] {
                let end = (at + length).min(program.len());
                damaged[at..end].fill(0xFF);
                read_all(&damaged);
            }
            let end = (at + 4).min(program.len());
            damaged[at..end].copy_from_slice(&program[at..end]);
        }
    }
    assert!(began.elapsed().as_secs() < 60, "{:?}", began.elapsed());
}
