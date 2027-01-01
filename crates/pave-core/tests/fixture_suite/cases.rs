// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

//! The fixtures: each a function building one PDF from `basic()`, a clean tagged PDF/UA document
//! with a heading and a paragraph, changed in one way. Names say what is wrong; `about` says how.
use super::builder::{name, pdf_str, rect, text_string, with_shorter_length, Doc, Fixture};
use super::{
    appearances, contents, headings, icc, links, look_alikes, media, notes, notices, paragraphs,
    part_2, pictures, places, reading_order, tables, text_contrast, type_names,
};
use lopdf::{dictionary, Object, Stream};

/// A tagged document whose top margin holds a title-sized artifact above body text.
pub fn header_title_case(case: &str) -> Vec<u8> {
    let mut d = Doc::new();
    let header_text = match case {
        "watermark" => "CONFIDENTIAL",
        "with-larger-p-title" => "Repository Public Access",
        _ => "Annual Leadership Competency Model",
    };
    let header_size = if case == "same-size" { 10.0 } else { 18.0 };
    d.draw(
        0,
        &format!(
            "/Artifact <</Type /Pagination /Subtype /Header>> BDC BT /F1 {header_size} Tf 72 720 Td {} Tj ET EMC",
            pdf_str(header_text)
        ),
    );
    if case == "with-h1" {
        let h1 = d.elem(None, "H1");
        d.text(h1, 0, 72.0, 640.0, 10.0, "Overview");
    } else if case == "with-larger-p-title" {
        let title_p = d.elem(None, "P");
        d.text(
            title_p,
            0,
            72.0,
            640.0,
            15.0,
            "Actual Manuscript Title in Body",
        );
    } else if case == "repeated-in-body" {
        let p = d.elem(None, "P");
        d.text(p, 0, 72.0, 640.0, 10.0, header_text);
    }
    let lines = [
        "Organizations coordinate shared accessibility goals across teams.",
        "Programs review procurement standards and agency compliance metrics.",
        "Staff members maintain clear documentation for public systems.",
        "Teams evaluate digital services with assistive technologies.",
        "Coordinators share training guidance across regional offices.",
        "Managers align operational planning with statutory timelines.",
        "Analysts track progress through quarterly milestone reviews.",
        "Designers verify heading structure and reading order carefully.",
        "Engineers test contrast and keyboard access before release.",
        "Auditors document findings clearly for remediation teams.",
    ];
    for (idx, line) in lines.iter().enumerate() {
        let p = d.elem(None, "P");
        d.text(p, 0, 72.0, 600.0 - 16.0 * idx as f32, 10.0, line);
    }
    d.finish()
}

/// A short one-page notice whose only instruction sits under the title.
pub fn sparse_notice(case: &str) -> Vec<u8> {
    let mut d = Doc::new();
    let title = d.elem(None, if case == "notice" { "P" } else { "H1" });
    if case == "replacement" {
        d.set(
            title,
            "ActualText",
            text_string("Library hours. Please return your books through the side door."),
        );
    }
    let long_title = case == "long title";
    if long_title {
        d.text(
            title,
            0,
            124.0,
            720.0,
            17.0,
            "When to visit the city library",
        );
    } else if case == "echo" {
        d.text(
            title,
            0,
            84.0,
            742.0,
            20.0,
            "Spring library open house dates",
        );
    } else {
        d.text(title, 0, 84.0, 742.0, 20.0, "Library hours");
    }
    if case == "empty span" {
        let span = d.elem(None, "Span");
        let id = d.mcid(span, 0);
        d.draw(0, &format!("/Span <</MCID {id} /ActualText (Please return your books through the side door.)>> BDC EMC"));
    }
    if case == "described figure" {
        let figure = d.elem(None, "Figure");
        let bounds = rect([80.0, 700.0, 510.0, 730.0]);
        d.set(
            figure,
            "Alt",
            text_string("Please return your books through the side door."),
        );
        d.set(
            figure,
            "A",
            dictionary! { "O" => "Layout", "BBox" => bounds.clone() },
        );
        d.annot(
            0,
            dictionary! { "Subtype" => "Square", "Rect" => bounds },
            Some(figure),
        );
    }
    let properties = match case {
        "watermark" => "/Type /Pagination /Subtype /Watermark",
        "background" => "/Type /Background",
        "header" => "/Type /Pagination /Subtype /Header",
        _ => "/Type /Layout",
    };
    let capped;
    let words = match case {
        "notice" => "[(The library) 10 ( will reopen next Monday at nine.)] TJ",
        "echo" => "180 Tz (SPRING LIBRARY OPEN HOUSE DATES.) Tj",
        "truncated" => {
            // The full line has no terminal punctuation. Its first 500 bytes do.
            capped = format!("10 Tz [({}word.)( More)] TJ", "word ".repeat(99));
            &capped
        }
        "long title" => "(Visitors can enter from the east side after nine each weekday.) Tj",
        "decoration" => "(Annual exhibition of art and design 2026) Tj",
        "stamp" => "(DRAFT.) Tj",
        _ => "(Please return your books through the side door.) Tj",
    };
    if case == "slide" {
        let image = d.image(0, 1, 1, [222, 240, 242]);
        d.draw(
            0,
            &format!("/Artifact BMC q 612 0 0 700 0 0 cm /{image} Do Q EMC"),
        );
    }
    let x = if case == "offset" { 186 } else { 84 };
    let mode = match case {
        "hidden" => "3 Tr",
        "blend" => {
            let state =
                d.d.add_object(dictionary! { "Type" => "ExtGState", "BM" => "Screen" });
            d.resources[0].set("ExtGState", dictionary! { "Screen" => state });
            "/Screen gs"
        }
        "white" => "1 g",
        "clipped" => "78 709 11 24 re W n",
        _ => "",
    };
    let (x, y, size) = if long_title {
        (124, 697, 10)
    } else {
        (x, 714, 12)
    };
    let line = format!(
        "/Artifact <<{properties}>> BDC q {mode} BT /F1 {size} Tf {x} {y} Td {words} ET Q EMC"
    );
    d.draw(0, &line);
    if case == "prose" {
        d.para(
            None,
            0,
            610.0,
            "We are open from ten to four every weekday.",
        );
    }
    if case == "repeated" {
        for _ in 1..3 {
            let next = d.add_page();
            d.draw(next, &line);
            d.para(
                None,
                next,
                600.0,
                "The opening hours for this branch are changing.",
            );
        }
    }
    d.finish()
}

/// A paragraph and a shape use different tags. The tag order is independent of paint order.
pub fn panel(case: &str) -> Vec<u8> {
    let mut d = basic();
    let p = d.elem(None, "P");
    let f = d.elem(None, "Figure");
    d.set(
        f,
        "A",
        dictionary! { "O" => "Layout", "BBox" => rect([60.0, 472.0, 450.0, 548.0]) },
    );
    if case != "missing description" {
        let alt = if case == "other description" {
            "Summer planting dates"
        } else {
            "A shaded panel"
        };
        d.set(f, "Alt", text_string(alt));
    }
    let shape = match case {
        "photo" => format!(
            "390 0 0 76 60 472 cm /{} Do",
            d.image(0, 2, 2, [200, 220, 240])
        ),
        "outline" => "60 472 390 76 re S".to_owned(),
        "triangle" => "60 472 m 450 472 l 450 548 l h f".to_owned(),
        "clipped" => "60 472 180 76 re W n 60 472 390 76 re f".to_owned(),
        "bars" => "60 472 390 76 re 70 480 64 40 re f*".to_owned(),
        "white" => "1 g 60 472 390 76 re f".to_owned(),
        _ => "60 548 390 -76 re f*".to_owned(),
    };
    let draw = |d: &mut Doc| {
        let id = d.mcid(f, 0);
        d.draw(
            0,
            &format!("/Figure <</MCID {id}>> BDC q 0.82 0.94 0.83 rg {shape} Q EMC"),
        );
    };
    if case != "painted last" {
        draw(&mut d);
    }
    let owner = if case == "labels" { f } else { p };
    let id = d.mcid(owner, 0);
    let x = if case == "partial" { 210 } else { 80 };
    let y = if case == "outside" { 422 } else { 520 };
    let second = match case {
        "single line" => "",
        "short labels" => "0 -16 Td (June) Tj",
        _ => "0 -16 Td (Store the packet in a dry place.) Tj",
    };
    let first = if case == "short labels" {
        "May"
    } else {
        "Plant these seeds after the last spring frost."
    };
    let words = if case == "split strings" {
        "[(Plant these seeds) 10 ( after the last spring frost.)] TJ"
    } else {
        &format!("({first}) Tj")
    };
    let paint = match case {
        "invisible" => "3 Tr",
        "same colour" => "0.82 0.94 0.83 rg",
        "text clipped" => "60 472 20 76 re W n",
        _ => "",
    };
    d.draw(
        0,
        &format!(
            "/P <</MCID {id}>> BDC q {paint} BT /F1 12 Tf {x} {y} Td {words} {second} ET Q EMC"
        ),
    );
    if case == "painted last" {
        draw(&mut d);
    }
    if case == "overlay" {
        d.draw(0, "/Artifact BMC 0.6 g 60 516 390 12 re f EMC");
    }
    if case == "other text" {
        d.para(None, 0, 487.0, "Independent price label");
    }
    d.finish()
}

/// The clean document: a level-1 heading and a paragraph on one page.
pub fn basic() -> Doc {
    let mut d = Doc::new();
    let h1 = d.elem(None, "H1");
    d.text(h1, 0, 72.0, 700.0, 24.0, "ADA fixture");
    d.para(
        None,
        0,
        660.0,
        "This document is a test of one accessibility check.",
    );
    d
}

pub fn deflate(data: &[u8]) -> Vec<u8> {
    use std::io::Write;
    let mut encoder = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
    encoder.write_all(data).expect("memory");
    encoder.finish().expect("memory")
}

/// The attribute object of a list whose ListNumbering is `value`.
fn list_numbering(value: &str) -> lopdf::Dictionary {
    dictionary! { "O" => "List", "ListNumbering" => name(value) }
}

/// A list under `parent` with one item for each label, the first at height `y`.
fn labelled_list(
    d: &mut Doc,
    parent: Option<lopdf::ObjectId>,
    y: f32,
    labels: &[&str],
) -> lopdf::ObjectId {
    let list = d.elem(parent, "L");
    for (i, label) in labels.iter().enumerate() {
        let y = y - 20.0 * i as f32;
        let item = d.elem(Some(list), "LI");
        let lbl = d.elem(Some(item), "Lbl");
        d.text(lbl, 0, 72.0, y, 12.0, label);
        let body = d.elem(Some(item), "LBody");
        d.text(body, 0, 110.0, y, 12.0, "Item");
    }
    list
}

/// A list whose items start with `bullet`, in an `Lbl` element if `tagged`.
fn bulleted_list(d: &mut Doc, y: f32, bullet: char, tagged: bool) -> lopdf::ObjectId {
    let list = d.elem(None, "L");
    for y in [y, y - 20.0] {
        let item = d.elem(Some(list), "LI");
        let first = if tagged { "Lbl" } else { "LBody" };
        let first = d.elem(Some(item), first);
        let mcid = d.mcid(first, 0);
        let code = u32::from(bullet);
        d.draw(0, &format!("/Span <</MCID {mcid} /ActualText <FEFF{code:04X}>>> BDC BT /F1 12 Tf 72 {y} Td (-) Tj ET EMC"));
        let body = if tagged {
            d.elem(Some(item), "LBody")
        } else {
            first
        };
        d.text(body, 0, 110.0, y, 12.0, "Item");
    }
    list
}

/// Adds `levels` objects, each made by `node` from the id of the next one, and returns the first.
fn doubled(
    d: &mut Doc,
    levels: usize,
    node: impl Fn(lopdf::ObjectId) -> lopdf::Dictionary,
) -> lopdf::ObjectId {
    let end = d.d.add_object(lopdf::Dictionary::new());
    (0..levels).fold(end, |next, _| d.d.add_object(node(next)))
}

/// Draws a Form XObject with `data` and the entries `filters` on the first page.
pub fn draw_form(d: &mut Doc, mut filters: lopdf::Dictionary, data: Vec<u8>) {
    filters.set("Type", name("XObject"));
    filters.set("Subtype", name("Form"));
    filters.set("BBox", rect([0.0, 0.0, 612.0, 792.0]));
    let font = d.resources[0].clone();
    filters.set("Resources", font);
    let form = d.d.add_object(lopdf::Stream::new(filters, data));
    d.resources[0].set("XObject", dictionary! { "Fm1" => form });
    d.contents[0].extend_from_slice(b" q /Fm1 Do Q");
}

/// A described Screen annotation that plays a media clip.
fn media_clip(content_type: Option<&str>, alt: Option<&[&str]>) -> Vec<u8> {
    let mut d = basic();
    let mut clip =
        dictionary! { "Type" => "MediaClip", "S" => "MCD", "D" => text_string("film.mp4") };
    if let Some(content_type) = content_type {
        clip.set("CT", text_string(content_type));
    }
    if let Some(alt) = alt {
        clip.set(
            "Alt",
            alt.iter().map(|t| text_string(t)).collect::<Vec<_>>(),
        );
    }
    let clip = d.d.add_object(clip);
    let rendition =
        d.d.add_object(dictionary! { "Type" => "Rendition", "S" => "MR", "C" => clip });
    let p = d.elem(None, "P");
    let a = d.elem(Some(p), "Annot");
    d.annot(0, dictionary! { "Subtype" => "Screen", "Rect" => rect([72.0, 500.0, 172.0, 560.0]), "Contents" => text_string("Film"),
        "A" => dictionary! { "S" => "Rendition", "OP" => 0, "R" => rendition } }, Some(a));
    d.finish()
}

/// A table given as rows of cells, each a tag and its `/Table` attributes. An `ID` entry goes on
/// the cell itself, where the standard puts it.
fn table(rows: &[&[(&str, lopdf::Dictionary)]]) -> Vec<u8> {
    let mut d = basic();
    let table = d.elem(None, "Table");
    for (r, cells) in rows.iter().enumerate() {
        let row = d.elem(Some(table), "TR");
        for (c, (tag, attributes)) in cells.iter().enumerate() {
            let cell = d.elem(Some(row), tag);
            let mut attributes = attributes.clone();
            if let Some(id) = attributes.remove(b"ID") {
                d.set(cell, "ID", id);
            }
            if !attributes.is_empty() {
                attributes.set("O", "Table");
                d.set(cell, "A", attributes);
            }
            let (x, y) = (72.0 + 120.0 * c as f32, 620.0 - 20.0 * r as f32);
            d.text(cell, 0, x, y, 12.0, "Cell");
        }
    }
    d.finish()
}

/// Tables below each other, each as rows of tags of cells.
fn small_tables(tables: &[&[&[&str]]]) -> Vec<u8> {
    let mut d = basic();
    let mut y = 640.0;
    for rows in tables {
        let table = d.elem(None, "Table");
        for cells in *rows {
            let row = d.elem(Some(table), "TR");
            for (x, tag) in [72.0, 192.0, 312.0].into_iter().zip(*cells) {
                let cell = d.elem(Some(row), tag);
                if *tag == "TH" {
                    d.set(cell, "A", dictionary! { "O" => "Table", "Scope" => "Both" });
                }
                d.text(cell, 0, x, y, 12.0, "Cell");
            }
            y -= 20.0;
        }
        y -= 20.0;
    }
    d.finish()
}

/// A paragraph with one glyph that `/ToUnicode` maps to `value`, given as UTF-16BE hex digits.
fn glyph_mapped_to(value: &str, actual_text: Option<&str>) -> Vec<u8> {
    let mut d = basic();
    let font = d.type0_font(Some(name("Identity")));
    d.add_font(0, "C1", font);
    let cmap = format!(
        "/CIDInit /ProcSet findresource begin 12 dict begin begincmap /CMapName /Pave-UCS def /CMapType 2 def\n\
         1 begincodespacerange <0000> <FFFF> endcodespacerange 1 beginbfchar <0003> <{value}> endbfchar endcmap\n\
         CMapName currentdict /CMap defineresource pop end end"
    );
    let stream = lopdf::Stream::new(lopdf::Dictionary::new(), cmap.into_bytes());
    let to_unicode = d.d.add_object(stream);
    let font = d.d.get_dictionary_mut(font).unwrap();
    font.set("ToUnicode", to_unicode);
    let p = d.elem(None, "P");
    if let Some(text) = actual_text {
        d.set(p, "ActualText", text_string(text));
    }
    d.text_in(p, 0, "C1", 72.0, 620.0, 24.0, "<0003>");
    d.finish()
}

/// The box font, whose character map `/ToUnicode` does not always agree with. The first paragraph has
/// characters that look the same or have another case, the second two wrong ones, and the third a
/// wrong one that an `/ActualText` stands for.
fn characters_of_other_glyphs() -> Vec<u8> {
    let right = [
        (b'-', "2011"),
        (b'(', "0029"),
        (b'a', "0041"),
        (b'A', "0391"),
        (b'f', "00660069"),
        (b'B', "0042"),
    ];
    let wrong = [(b'>', "0041"), (b'1', "0018")];
    let replaced = [(b'C', "0044")];
    let all = [&right[..], &wrong, &replaced];
    let mapped: String = all
        .iter()
        .flat_map(|glyphs| glyphs.iter())
        .map(|&(glyph, value)| format!("<{:04X}> <{value}>\n", super::font::glyph_id(glyph)))
        .collect();
    let cmap = format!(
        "/CIDInit /ProcSet findresource begin 12 dict begin begincmap /CMapName /Pave-UCS def /CMapType 2 def\n\
         1 begincodespacerange <0000> <FFFF> endcodespacerange 9 beginbfchar\n{mapped}endbfchar endcmap\n\
         CMapName currentdict /CMap defineresource pop end end"
    );
    let mut d = basic();
    let to_unicode = Stream::new(lopdf::Dictionary::new(), cmap.into_bytes());
    let to_unicode = d.d.add_object(to_unicode);
    let font = d.type0_font(Some(name("Identity")));
    let entries = d.d.get_dictionary_mut(font).unwrap();
    entries.set("ToUnicode", to_unicode);
    d.add_font(0, "C1", font);
    for (index, glyphs) in all.iter().enumerate() {
        let p = d.elem(None, "P");
        if index == 2 {
            d.set(p, "ActualText", text_string("C"));
        }
        let shown: String = glyphs
            .iter()
            .map(|&(glyph, _)| format!("{:04X}", super::font::glyph_id(glyph)))
            .collect();
        let y = 620.0 - 24.0 * index as f32;
        d.text_in(p, 0, "C1", 72.0, y, 12.0, &format!("<{shown}>"));
    }
    d.finish()
}

/// Texts in a font whose glyphs have names that `/ToUnicode` does not always agree with. The first
/// one only has glyphs with the right text. The second has an `/ActualText`. The third is in the
/// document if `is_read` and has nothing that stands for its wrong letters.
fn letters_of_other_glyphs(is_read: bool) -> Vec<u8> {
    let glyphs = [
        ("fi", "0069"),
        ("T_h", "0068"),
        ("theta", "0071"),
        ("f_f_i", "006600660069"),
        ("fl", "FB02"),
        ("alpha", "03B1"),
        ("a", "0061"),
        ("f_i.alt", "0069"),
    ];
    let named = glyphs.map(|(name, _)| (name, 500));
    let (program, [clear, encrypted]) = super::font::type1(&named);
    let lengths =
        dictionary! { "Length1" => clear as i64, "Length2" => encrypted as i64, "Length3" => 0 };
    let mapped = glyphs.iter().zip(65..);
    let mapped: String = mapped
        .map(|((_, text), code)| format!("<{code:02X}> <{text}>\n"))
        .collect();
    let cmap = format!(
        "/CIDInit /ProcSet findresource begin 12 dict begin begincmap /CMapName /Pave-UCS def /CMapType 2 def\n\
         1 begincodespacerange <00> <FF> endcodespacerange 8 beginbfchar\n{mapped}endbfchar endcmap\n\
         CMapName currentdict /CMap defineresource pop end end"
    );
    let mut d = basic();
    let program = d.d.add_object(Stream::new(lengths, program));
    let to_unicode = Stream::new(lopdf::Dictionary::new(), cmap.into_bytes());
    let to_unicode = d.d.add_object(to_unicode);
    let descriptor = d.d.add_object(dictionary! {
        "Type" => "FontDescriptor", "FontName" => "PAVEAA+PaveLetters", "Flags" => 4,
        "FontBBox" => vec![0.into(), 0.into(), 600.into(), 700.into()], "ItalicAngle" => 0,
        "Ascent" => 700, "Descent" => 0, "CapHeight" => 700, "StemV" => 80, "FontFile" => program
    });
    let mut differences = vec![Object::from(65)];
    differences.extend(glyphs.map(|(glyph, _)| name(glyph)));
    let font = d.d.add_object(dictionary! {
        "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "PAVEAA+PaveLetters",
        "FirstChar" => 65, "LastChar" => 72, "Widths" => vec![Object::from(500); 8],
        "Encoding" => dictionary! { "Type" => "Encoding", "Differences" => differences },
        "ToUnicode" => to_unicode, "FontDescriptor" => descriptor
    });
    d.add_font(0, "L1", font);
    let p = d.elem(None, "P");
    d.text_in(p, 0, "L1", 72.0, 620.0, 12.0, "(DEFG)");
    let p = d.elem(None, "P");
    d.set(p, "ActualText", text_string("fiTh\u{3B8}"));
    d.text_in(p, 0, "L1", 72.0, 590.0, 12.0, "(ABC)");
    if is_read {
        let p = d.elem(None, "P");
        d.text_in(p, 0, "L1", 72.0, 560.0, 12.0, "(GABHCG)");
    }
    d.finish()
}

/// Adds texts with characters that stand for no known one: in running text, alone, in front of a
/// text, in a label, in an artifact, and where another text stands for them.
pub fn add_symbols(d: &mut Doc) {
    // The codes from 1 on: a letter, two of private use areas, a bullet, U+FFFD and the space of
    // fonts for symbols.
    let values = ["0041", "E001", "DB80DC01", "F0B7", "FFFD", "F020"];
    let mapped = values.iter().enumerate();
    let mapped: String = mapped
        .map(|(index, value)| format!("<{:04X}> <{value}>\n", index + 1))
        .collect();
    let cmap = format!(
        "/CIDInit /ProcSet findresource begin 12 dict begin begincmap /CMapName /Pave-UCS def /CMapType 2 def\n\
         1 begincodespacerange <0000> <FFFF> endcodespacerange 6 beginbfchar\n{mapped}endbfchar endcmap\n\
         CMapName currentdict /CMap defineresource pop end end"
    );
    let stream = Stream::new(lopdf::Dictionary::new(), cmap.into_bytes());
    let to_unicode = d.d.add_object(stream);
    let font = d.type0_font(Some(name("Identity")));
    let entries = d.d.get_dictionary_mut(font).unwrap();
    entries.set("ToUnicode", to_unicode);
    d.add_font(0, "C1", font);

    let (letter, symbol, far, bullet, lost) = ("0001", "0002", "0003", "0004", "0005");
    let shown = [
        format!("<{letter}{symbol}{letter}>"),
        format!("<{far}>"),
        format!("<{letter}{lost}>"),
        format!("<{bullet}0006{letter}>"),
    ];
    for (index, shown) in shown.iter().enumerate() {
        let p = d.elem(None, "P");
        d.text_in(p, 0, "C1", 72.0, 620.0 - 24.0 * index as f32, 12.0, shown);
    }
    let list = d.elem(None, "L");
    d.set(
        list,
        "A",
        dictionary! { "O" => "List", "ListNumbering" => "Disc" },
    );
    let item = d.elem(Some(list), "LI");
    let (label, body) = (d.elem(Some(item), "Lbl"), d.elem(Some(item), "LBody"));
    d.text_in(label, 0, "C1", 72.0, 500.0, 12.0, &format!("<{symbol}>"));
    d.text(body, 0, 90.0, 500.0, 12.0, "An entry");
    for (tag, key, y) in [("P", "ActualText", 476.0), ("Figure", "Alt", 452.0)] {
        let e = d.elem(None, tag);
        d.set(e, key, text_string("A star"));
        if tag == "Figure" {
            let layout = dictionary! { "O" => "Layout", "Placement" => "Block",
            "BBox" => rect([72.0, 448.0, 90.0, 466.0]) };
            d.set(e, "A", layout);
        }
        d.text_in(e, 0, "C1", 72.0, y, 12.0, &format!("<{symbol}{lost}>"));
    }
    d.draw(
        0,
        &format!("/Artifact BMC BT /C1 12 Tf 72 40 Td <{symbol}{lost}> Tj ET EMC"),
    );
}

fn utf16_be(text: &str) -> Object {
    let mut bytes = vec![0xFE, 0xFF];
    bytes.extend(text.encode_utf16().flat_map(u16::to_be_bytes));
    Object::string_literal(bytes)
}

fn add_pua_list_font(d: &mut Doc) {
    // 1: U+F020 (blank Symbol space — GID 1 has no outline),
    // 2: U+F0B7 (Symbol bullet), 3: U+F0A8 (diamond), 4: U+F06C (Wingdings bullet / lambda),
    // 5: U+F020 (visible outlined glyph mapped to U+F020 — GID 5 has an outline),
    // 6: ' ', 0x22 (GID 34 = 'A' in font::truetype): 'A'
    let entries = [
        (0x0001u16, "F020"),
        (0x0002, "F0B7"),
        (0x0003, "F0A8"),
        (0x0004, "F06C"),
        (0x0005, "F020"),
        (0x0006, "0020"),
        (0x0022, "0041"),
    ];
    let mapped: String = entries
        .iter()
        .map(|(cid, v)| format!("<{cid:04X}> <{v}>\n"))
        .collect();
    let cmap = format!(
        "/CIDInit /ProcSet findresource begin 12 dict begin begincmap /CMapName /Pave-UCS def /CMapType 2 def\n\
         1 begincodespacerange <0000> <FFFF> endcodespacerange 7 beginbfchar\n{mapped}endbfchar endcmap\n\
         CMapName currentdict /CMap defineresource pop end end"
    );
    let to_unicode =
        d.d.add_object(Stream::new(lopdf::Dictionary::new(), cmap.into_bytes()));
    let font = d.type0_font(Some(name("Identity")));
    d.d.get_dictionary_mut(font)
        .unwrap()
        .set("ToUnicode", to_unicode);
    d.add_font(0, "C1", font);
}

/// Adds a Type0 font named `PAVEAA+CambriaMath` (`M1`) and a plain-named Type0 font (`U1`)
/// mapping CIDs `1..=14` to math variables, operators, and UI symbols for formula-tagging tests.
fn add_math_fonts(d: &mut Doc) {
    // 1:'V', 2:'u', 3:'h', 4:'l', 5:'1', 6:'2', 7:'>', 8:'≤', 9:'=', 10:'±', 11:'≥',
    // 12:'☑', 13:'→', 14:'𝑥'(U+1D465), 15:'𝑦'(U+1D466), 16:'𝑧'(U+1D467), 17:'+'
    let values = [
        "0056", "0075", "0068", "006C", "0031", "0032", "003E", "2264", "003D", "00B1", "2265",
        "2611", "2192", "D835DC65", "D835DC66", "D835DC67", "002B",
    ];
    let mapped: String = values
        .iter()
        .enumerate()
        .map(|(i, v)| format!("<{:04X}> <{v}>\n", i + 1))
        .collect();
    let cmap = format!(
        "/CIDInit /ProcSet findresource begin 12 dict begin begincmap /CMapName /Pave-Math def /CMapType 2 def\n\
         1 begincodespacerange <0000> <FFFF> endcodespacerange {} beginbfchar\n{mapped}endbfchar endcmap\n\
         CMapName currentdict /CMap defineresource pop end end",
        values.len()
    );
    let to_unicode =
        d.d.add_object(Stream::new(lopdf::Dictionary::new(), cmap.into_bytes()));
    let make_cid_font = |d: &mut Doc, base: &str| {
        let program = super::font::truetype_with(super::font::ASCENT, super::font::DESCENT, &[]);
        let file = d.d.add_object(Stream::new(
            dictionary! { "Length1" => program.len() as i64 },
            program,
        ));
        let descriptor = d.d.add_object(dictionary! {
            "Type" => "FontDescriptor", "FontName" => name(base), "Flags" => 32,
            "FontBBox" => vec![0.into(), (-180).into(), (super::font::ADVANCE as i64).into(), (super::font::CAP_HEIGHT as i64).into()],
            "ItalicAngle" => 0, "Ascent" => super::font::ASCENT as i64, "Descent" => super::font::DESCENT as i64,
            "CapHeight" => super::font::CAP_HEIGHT as i64, "StemV" => 80, "FontFile2" => file,
        });
        let cid = d.d.add_object(dictionary! {
            "Type" => "Font", "Subtype" => "CIDFontType2", "BaseFont" => name(base),
            "CIDSystemInfo" => dictionary! { "Registry" => text_string("Adobe"), "Ordering" => text_string("Identity"), "Supplement" => 0 },
            "FontDescriptor" => descriptor, "DW" => super::font::ADVANCE as i64,
            "CIDToGIDMap" => name("Identity"),
        });
        d.d.add_object(dictionary! {
            "Type" => "Font", "Subtype" => "Type0", "BaseFont" => name(base),
            "Encoding" => "Identity-H", "DescendantFonts" => vec![cid.into()],
            "ToUnicode" => to_unicode,
        })
    };
    let math_font = make_cid_font(d, "PAVEAA+CambriaMath");
    d.add_font(0, "M1", math_font);
    let unicode_font = make_cid_font(d, "PaveMathUnicode");
    d.add_font(0, "U1", unicode_font);
}

/// Paragraphs containing mathematical formulas tagged as plain `P` instead of `Formula`:
/// 1. Subscripted math-font variables (`V_{uh} > V_{ul}`) inside a plain `P`.
/// 2. Multi-variable Mathematical Alphanumeric equation (`𝑥 + 𝑦 = 𝑧 ≤ 𝑥`) in a regular font `P`.
pub fn math_tagging_plain_text() -> Vec<u8> {
    let mut d = basic();
    add_math_fonts(&mut d);

    // P[1]: CambriaMath subscripted variables with relational operator `>`.
    let p1 = d.elem(None, "P");
    d.text(p1, 0, 72.0, 620.0, 10.0, "Since ");
    d.text_in(p1, 0, "M1", 104.0, 620.0, 10.0, "<0001>"); // V
    d.text_in(p1, 0, "M1", 111.0, 617.5, 6.5, "<00020003>"); // uh (subscript)
    d.text_in(p1, 0, "M1", 123.0, 620.0, 10.0, "<0007>"); // >
    d.text_in(p1, 0, "M1", 132.0, 620.0, 10.0, "<0001>"); // V
    d.text_in(p1, 0, "M1", 139.0, 617.5, 6.5, "<00040005>"); // l1 (subscript)
    d.text(p1, 0, 152.0, 620.0, 10.0, " holds for all steps.");

    // P[2]: Mathematical Alphanumeric equation in a plain-named font (`𝑥 + 𝑦 = 𝑧 ≤ 𝑥`).
    let p2 = d.elem(None, "P");
    d.text(p2, 0, 72.0, 590.0, 10.0, "Bound: ");
    d.text_in(p2, 0, "U1", 112.0, 590.0, 10.0, "<000E>"); // 𝑥
    d.text_in(p2, 0, "U1", 120.0, 590.0, 10.0, "<0011>"); // +
    d.text_in(p2, 0, "U1", 128.0, 590.0, 10.0, "<000F>"); // 𝑦
    d.text_in(p2, 0, "U1", 136.0, 590.0, 10.0, "<0009>"); // =
    d.text_in(p2, 0, "U1", 144.0, 590.0, 10.0, "<0010>"); // 𝑧
    d.text_in(p2, 0, "U1", 152.0, 590.0, 10.0, "<0008>"); // ≤
    d.text_in(p2, 0, "U1", 160.0, 590.0, 10.0, "<000E>"); // 𝑥

    d.finish()
}

/// Valid look-alike controls that must stay quiet for `math-tagging/plain-text`:
/// 1. Proper `Formula` element with `/Alt` holding the same subscripted equation.
/// 2. Paragraph with `/ActualText` overriding the equation.
/// 3. Prose using `CambriaMath` only for a single comparison or tolerance symbol (`≥ 18`, `± 2`).
/// 4. Prose using `CambriaMath` only for checkbox/arrow UI symbols (`☑`, `→`).
/// 5. Regular-font chemical formula (`H2O`) and simple prose inequality (`p < 0.05`).
pub fn math_tagging_plain_text_controls() -> Vec<u8> {
    let mut d = basic();
    add_math_fonts(&mut d);

    // 1. Properly tagged Formula with /Alt.
    let p_f = d.elem(None, "P");
    let formula = d.elem(Some(p_f), "Formula");
    d.set(
        formula,
        "Alt",
        text_string("V sub uh is greater than V sub l1"),
    );
    d.text_in(formula, 0, "M1", 72.0, 620.0, 10.0, "<0001>");
    d.text_in(formula, 0, "M1", 79.0, 617.5, 6.5, "<00020003>");
    d.text_in(formula, 0, "M1", 91.0, 620.0, 10.0, "<0007>");
    d.text_in(formula, 0, "M1", 100.0, 620.0, 10.0, "<0001>");
    d.text_in(formula, 0, "M1", 107.0, 617.5, 6.5, "<00040005>");

    // 2. Paragraph with /ActualText.
    let p_act = d.elem(None, "P");
    d.set(p_act, "ActualText", text_string("x plus y equals z"));
    d.text_in(p_act, 0, "U1", 72.0, 595.0, 10.0, "<000E>");
    d.text_in(p_act, 0, "U1", 80.0, 595.0, 10.0, "<0011>");
    d.text_in(p_act, 0, "U1", 88.0, 595.0, 10.0, "<000F>");
    d.text_in(p_act, 0, "U1", 96.0, 595.0, 10.0, "<0009>");
    d.text_in(p_act, 0, "U1", 104.0, 595.0, 10.0, "<0010>");
    d.text_in(p_act, 0, "U1", 112.0, 595.0, 10.0, "<0008>");
    d.text_in(p_act, 0, "U1", 120.0, 595.0, 10.0, "<000E>");

    // 3. Single CambriaMath fallback symbols in business prose (`age ≥ 18`, `5 ± 2%`).
    let p_sym = d.elem(None, "P");
    d.text(p_sym, 0, 72.0, 570.0, 10.0, "Applicants age ");
    d.text_in(p_sym, 0, "M1", 148.0, 570.0, 10.0, "<000B>"); // ≥
    d.text(p_sym, 0, 158.0, 570.0, 10.0, " 18 within tolerance 5 ");
    d.text_in(p_sym, 0, "M1", 268.0, 570.0, 10.0, "<000A>"); // ±
    d.text(p_sym, 0, 278.0, 570.0, 10.0, " 2 percent.");

    // 4. CambriaMath UI checkbox/arrow symbols.
    let p_ui = d.elem(None, "P");
    d.text_in(p_ui, 0, "M1", 72.0, 545.0, 10.0, "<000C>"); // ☑
    d.text(p_ui, 0, 84.0, 545.0, 10.0, "Approved ");
    d.text_in(p_ui, 0, "M1", 132.0, 545.0, 10.0, "<000D>"); // →
    d.text(p_ui, 0, 144.0, 545.0, 10.0, " Next step.");

    // 5. Regular Helvetica chemical formula & simple prose inequality.
    let p_chem = d.elem(None, "P");
    d.text(p_chem, 0, 72.0, 520.0, 10.0, "Water H");
    d.text(p_chem, 0, 108.0, 517.5, 6.5, "2");
    d.text(p_chem, 0, 114.0, 520.0, 10.0, "O and CO");
    d.text(p_chem, 0, 160.0, 517.5, 6.5, "2");
    d.text(p_chem, 0, 166.0, 520.0, 10.0, " with p < 0.05.");

    d.finish()
}

/// Unlabelled list markers and icons using private-use or U+FFFD `/ActualText`, plus private-use
/// bullet glyphs placed directly inside `LBody` without `Lbl` or mid-sentence.
pub fn text_symbols_list_markers() -> Vec<u8> {
    let mut d = basic();
    add_pua_list_font(&mut d);
    let img = d.image(0, 8, 8, [0, 0, 0]);

    // 1. Image bullet inside LBody with private-use ActualText (no Lbl).
    let l1 = d.elem(None, "L");
    let li1 = d.elem(Some(l1), "LI");
    let body1 = d.elem(Some(li1), "LBody");
    let span1 = d.elem(Some(body1), "Span");
    d.set(span1, "ActualText", utf16_be("\u{f0b7}"));
    let m1 = d.mcid(span1, 0);
    d.draw(
        0,
        &format!("/Span <</MCID {m1}>> BDC q 8 0 0 8 72 620 cm /{img} Do Q EMC"),
    );
    d.text(body1, 0, 88.0, 620.0, 12.0, "First item");

    // 2. Checkbox image inside P with private-use ActualText.
    let p_cb = d.elem(None, "P");
    let span_cb = d.elem(Some(p_cb), "Span");
    d.set(span_cb, "ActualText", utf16_be("\u{e739}"));
    let m_cb = d.mcid(span_cb, 0);
    d.draw(
        0,
        &format!("/Span <</MCID {m_cb}>> BDC q 8 0 0 8 72 596 cm /{img} Do Q EMC"),
    );
    d.text(p_cb, 0, 88.0, 596.0, 12.0, "Confirm option");

    // 3. Marked-content BDC Span with private-use ActualText inside LBody (no Lbl).
    let l2 = d.elem(None, "L");
    let li2 = d.elem(Some(l2), "LI");
    let body2 = d.elem(Some(li2), "LBody");
    let m2 = d.mcid(body2, 0);
    d.draw(
        0,
        &format!("/LBody <</MCID {m2}>> BDC /Span <</ActualText <FEFFF0A7>>> BDC BT /C1 12 Tf 72 572 Td <0002> Tj ET EMC BT /F1 12 Tf 88 572 Td (Second item) Tj ET EMC"),
    );

    // 4. Paragraph Span with U+FFFD in ActualText.
    let p_rep = d.elem(None, "P");
    let span_rep = d.elem(Some(p_rep), "Span");
    d.set(span_rep, "ActualText", utf16_be("\u{fffd}"));
    d.text(span_rep, 0, 72.0, 548.0, 12.0, "x");

    // 5. Painted private-use bullet glyphs directly in LBody with no Lbl.
    let l3 = d.elem(None, "L");
    for (i, code) in ["0002", "0003"].iter().enumerate() {
        let li = d.elem(Some(l3), "LI");
        let body = d.elem(Some(li), "LBody");
        let y = 524.0 - 20.0 * i as f32;
        d.text_in(body, 0, "C1", 72.0, y, 12.0, &format!("<{code}00060001>"));
    }

    // 6. Mid-sentence private-use codepoint (e.g. Symbol lambda U+F06C inside prose).
    let p_mid = d.elem(None, "P");
    d.text_in(p_mid, 0, "C1", 72.0, 480.0, 12.0, "<00220006000400060022>");

    d.finish()
}

/// Valid look-alike list markers and replacement texts that must stay quiet: standard Unicode
/// `/ActualText` bullet in `Lbl`, private-use bullet inside `Lbl`, painted bullet inside `Lbl`,
/// painted bullet in `LBody` replaced by usable `/ActualText`, artifact with private-use
/// `/ActualText`, empty dangling `Span` with private-use `/ActualText`, and Symbol space `U+F020`.
pub fn text_symbols_list_controls() -> Vec<u8> {
    let mut d = basic();
    add_pua_list_font(&mut d);
    let img = d.image(0, 8, 8, [0, 0, 0]);

    // 1. Image bullet inside Lbl with real Unicode bullet U+2022.
    let l1 = d.elem(None, "L");
    d.set(
        l1,
        "A",
        dictionary! { "O" => "List", "ListNumbering" => "Disc" },
    );
    let li1 = d.elem(Some(l1), "LI");
    let lbl1 = d.elem(Some(li1), "Lbl");
    let span1 = d.elem(Some(lbl1), "Span");
    d.set(span1, "ActualText", utf16_be("\u{2022}"));
    let m1 = d.mcid(span1, 0);
    d.draw(
        0,
        &format!("/Span <</MCID {m1}>> BDC q 8 0 0 8 72 620 cm /{img} Do Q EMC"),
    );
    let body1 = d.elem(Some(li1), "LBody");
    d.text(body1, 0, 88.0, 620.0, 12.0, "Standard Unicode image bullet");

    // 2. Image bullet inside Lbl with private-use bullet ActualText (Lbl provides list semantics).
    let li2 = d.elem(Some(l1), "LI");
    let lbl2 = d.elem(Some(li2), "Lbl");
    let span2 = d.elem(Some(lbl2), "Span");
    d.set(span2, "ActualText", utf16_be("\u{f0b7}"));
    let m2 = d.mcid(span2, 0);
    d.draw(
        0,
        &format!("/Span <</MCID {m2}>> BDC q 8 0 0 8 72 596 cm /{img} Do Q EMC"),
    );
    let body2 = d.elem(Some(li2), "LBody");
    d.text(body2, 0, 88.0, 596.0, 12.0, "Bullet inside Lbl");

    // 3. Painted private-use bullet inside Lbl.
    let li3 = d.elem(Some(l1), "LI");
    let lbl3 = d.elem(Some(li3), "Lbl");
    d.text_in(lbl3, 0, "C1", 72.0, 572.0, 12.0, "<0002>");
    let body3 = d.elem(Some(li3), "LBody");
    d.text(body3, 0, 88.0, 572.0, 12.0, "Painted bullet inside Lbl");

    // 4. Painted private-use bullet in LBody overridden by usable standard Unicode ActualText.
    let l2 = d.elem(None, "L");
    let li4 = d.elem(Some(l2), "LI");
    let body4 = d.elem(Some(li4), "LBody");
    let span4 = d.elem(Some(body4), "Span");
    d.set(span4, "ActualText", utf16_be("\u{2022}"));
    d.text_in(span4, 0, "C1", 72.0, 548.0, 12.0, "<0002>");
    d.text(body4, 0, 88.0, 548.0, 12.0, "Replaced by standard bullet");

    // 5. Artifact with private-use BDC ActualText.
    d.draw(
        0,
        &format!("/Artifact BMC /Span <</ActualText <FEFFF0B7>>> BDC q 8 0 0 8 72 524 cm /{img} Do Q EMC EMC"),
    );

    // 6. Empty dangling Span with private-use ActualText, /Pg set, and no painted content.
    let p_empty = d.elem(None, "P");
    let span_empty = d.elem(Some(p_empty), "Span");
    d.set(span_empty, "ActualText", utf16_be("\u{f0b7}"));
    let page0 = d.pages[0];
    d.set(span_empty, "Pg", Object::Reference(page0));

    // 7. Trailing blank Symbol space U+F020 (GID 1 has no outline) in a paragraph.
    let p_space = d.elem(None, "P");
    d.text_in(p_space, 0, "C1", 72.0, 500.0, 12.0, "<00220001>");

    d.finish()
}

/// Outlined TrueType glyph mapped to U+F020 vs empty-outline U+F020 space, Lbl, ActualText, and
/// Artifact controls.
pub fn text_pua_outlined_f020() -> Vec<u8> {
    let mut d = basic();
    add_pua_list_font(&mut d);

    // Positive: visible outlined glyph (GID 5) mapped to U+F020 inside body P.
    let p_pos = d.elem(None, "P");
    d.text_in(p_pos, 0, "C1", 72.0, 620.0, 12.0, "<00220005>");

    // Control 1: blank Symbol space (GID 1 has no outline) mapped to U+F020.
    let p_blank = d.elem(None, "P");
    d.text_in(p_blank, 0, "C1", 72.0, 596.0, 12.0, "<00220001>");

    // Control 2: outlined U+F020 inside Lbl (list marker).
    let l = d.elem(None, "L");
    d.set(
        l,
        "A",
        dictionary! { "O" => "List", "ListNumbering" => "Disc" },
    );
    let li = d.elem(Some(l), "LI");
    let lbl = d.elem(Some(li), "Lbl");
    d.text_in(lbl, 0, "C1", 72.0, 572.0, 12.0, "<0005>");
    let body = d.elem(Some(li), "LBody");
    d.text(body, 0, 90.0, 572.0, 12.0, "Label item");

    // Control 3: outlined U+F020 replaced by /ActualText.
    let p_rep = d.elem(None, "P");
    d.set(p_rep, "ActualText", text_string("A mark"));
    d.text_in(p_rep, 0, "C1", 72.0, 548.0, 12.0, "<00220005>");

    // Control 4: outlined U+F020 inside Artifact.
    d.draw(0, "/Artifact BMC BT /C1 12 Tf 72 524 Td <0005> Tj ET EMC");

    d.finish()
}

pub fn list_labels_in_body_more() -> Vec<u8> {
    let mut d = basic();
    add_pua_list_font(&mut d);
    let img = d.image(0, 8, 8, [0, 0, 0]);

    // 1. Image bullets via Span /ActualText inside LBody + trailing empty item.
    let l1 = d.elem(None, "L");
    for (i, text) in ["Bullet One", "Bullet Two"].iter().enumerate() {
        let li = d.elem(Some(l1), "LI");
        let body = d.elem(Some(li), "LBody");
        let span = d.elem(Some(body), "Span");
        d.set(span, "ActualText", utf16_be("\u{2022}"));
        let m = d.mcid(span, 0);
        let y = 630.0 - 16.0 * i as f32;
        d.draw(
            0,
            &format!("/Span <</MCID {m}>> BDC q 8 0 0 8 72 {y} cm /{img} Do Q EMC"),
        );
        d.text(body, 0, 86.0, y, 12.0, text);
    }
    let empty_li = d.elem(Some(l1), "LI");
    let empty_body = d.elem(Some(empty_li), "LBody");
    let empty_span = d.elem(Some(empty_body), "Span");
    d.set(empty_span, "ActualText", utf16_be("\u{2022}"));
    let space_span = d.elem(Some(empty_body), "Span");
    d.text(space_span, 0, 86.0, 598.0, 12.0, " ");

    // 2. Blank Lbl (ActualText=" ") with numbered items inside LBody.
    let l2 = d.elem(None, "L");
    d.set(l2, "A", list_numbering("Decimal"));
    for (i, text) in ["1. First link", "2. Second link"].iter().enumerate() {
        let li = d.elem(Some(l2), "LI");
        let lbl = d.elem(Some(li), "Lbl");
        let blank = d.elem(Some(lbl), "Span");
        d.set(blank, "ActualText", text_string(" "));
        let y = 580.0 - 16.0 * i as f32;
        d.text(blank, 0, 72.0, y, 12.0, " ");
        let body = d.elem(Some(li), "LBody");
        d.text(body, 0, 86.0, y, 12.0, text);
    }

    // 3. Word second-level hollow-circle 'o ' bullets inside LBody.
    let l3 = d.elem(None, "L");
    for (i, text) in ["o Alpha controller", "o Beta controller"]
        .iter()
        .enumerate()
    {
        let li = d.elem(Some(l3), "LI");
        let body = d.elem(Some(li), "LBody");
        d.text(body, 0, 72.0, 530.0 - 16.0 * i as f32, 12.0, text);
    }

    // 4. Hierarchical sub-numbered labels (8.1, 8.2, 8.3).
    let l4 = d.elem(None, "L");
    for (i, text) in [
        "8.1 First procedure",
        "8.2 Second procedure",
        "8.3 Third procedure",
    ]
    .iter()
    .enumerate()
    {
        let li = d.elem(Some(l4), "LI");
        let body = d.elem(Some(li), "LBody");
        d.text(body, 0, 72.0, 480.0 - 16.0 * i as f32, 12.0, text);
    }

    // 5. Major .0 dotted labels (8.0, 9.0, 10.0).
    let l5 = d.elem(None, "L");
    for (i, text) in ["8.0 Related", "9.0 References", "10.0 Attachments"]
        .iter()
        .enumerate()
    {
        let li = d.elem(Some(l5), "LI");
        let body = d.elem(Some(li), "LBody");
        d.text(body, 0, 72.0, 416.0 - 16.0 * i as f32, 12.0, text);
    }

    // 6. Wingdings diamond bullets (U+F0A8) inside LBody.
    let l6 = d.elem(None, "L");
    for i in 0..2 {
        let li = d.elem(Some(l6), "LI");
        let body = d.elem(Some(li), "LBody");
        d.text_in(
            body,
            0,
            "C1",
            72.0,
            352.0 - 16.0 * i as f32,
            12.0,
            "<000300060001>",
        );
    }
    d.finish()
}

pub fn list_labels_controls() -> Vec<u8> {
    let mut d = basic();
    let img = d.image(0, 8, 8, [0, 0, 0]);

    // 1. Image bullet properly tagged in Lbl with standard Unicode ActualText.
    let l1 = d.elem(None, "L");
    d.set(l1, "A", list_numbering("Disc"));
    for (i, text) in ["Item 1", "Item 2"].iter().enumerate() {
        let li = d.elem(Some(l1), "LI");
        let lbl = d.elem(Some(li), "Lbl");
        let span = d.elem(Some(lbl), "Span");
        d.set(span, "ActualText", utf16_be("\u{2022}"));
        let m = d.mcid(span, 0);
        let y = 630.0 - 16.0 * i as f32;
        d.draw(
            0,
            &format!("/Span <</MCID {m}>> BDC q 8 0 0 8 72 {y} cm /{img} Do Q EMC"),
        );
        let body = d.elem(Some(li), "LBody");
        d.text(body, 0, 88.0, y, 12.0, text);
    }

    // 2. Figure with Alt properly tagged in Lbl (even when body starts with a digit).
    let l2 = d.elem(None, "L");
    d.set(l2, "A", list_numbering("None"));
    for (i, (alt, text)) in [("broccoli", "1. first cup"), ("tomato", "2. second cup")]
        .iter()
        .enumerate()
    {
        let li = d.elem(Some(l2), "LI");
        let lbl = d.elem(Some(li), "Lbl");
        let fig = d.elem(Some(lbl), "Figure");
        d.set(fig, "Alt", text_string(alt));
        let y = 580.0 - 18.0 * i as f32;
        d.set(
            fig,
            "A",
            dictionary! { "O" => "Layout", "Placement" => "Inline", "BBox" => rect([72.0, y, 80.0, y + 8.0]) },
        );
        let m = d.mcid(fig, 0);
        d.draw(
            0,
            &format!("/Figure <</MCID {m}>> BDC q 8 0 0 8 72 {y} cm /{img} Do Q EMC"),
        );
        let body = d.elem(Some(li), "LBody");
        d.text(body, 0, 88.0, y, 12.0, text);
    }

    // 3. Decimal measurements (1.5 mm, 2.5 mm), words starting with 'o', and non-sequential
    //    dotted numbers.
    for (y, items) in [
        (520.0, &["1.5 mm bolt", "2.5 mm bolt"][..]),
        (480.0, &["on Monday", "or Tuesday"]),
        (440.0, &["8.1 First", "9.2 Second"]),
    ] {
        let l = d.elem(None, "L");
        for (i, text) in items.iter().enumerate() {
            let li = d.elem(Some(l), "LI");
            let body = d.elem(Some(li), "LBody");
            d.text(body, 0, 72.0, y - 16.0 * i as f32, 12.0, text);
        }
    }

    // 4. Mixed list: first item starts with a bullet, second is plain text.
    let mixed = d.elem(None, "L");
    let li_a = d.elem(Some(mixed), "LI");
    let body_a = d.elem(Some(li_a), "LBody");
    let mcid = d.mcid(body_a, 0);
    d.draw(
        0,
        &format!("/Span <</MCID {mcid} /ActualText <FEFF2022>>> BDC BT /F1 12 Tf 72 400 Td (-) Tj ET EMC"),
    );
    d.text(body_a, 0, 86.0, 400.0, 12.0, "First");
    let li_b = d.elem(Some(mixed), "LI");
    let body_b = d.elem(Some(li_b), "LBody");
    d.text(body_b, 0, 72.0, 384.0, 12.0, "Second without bullet");
    d.finish()
}

pub fn list_labels_single() -> Vec<u8> {
    let mut d = basic();
    for (i, (style, text)) in [
        ("Decimal", "11. Real"),
        ("UpperRoman", "IV. Summary"),
        ("LowerAlpha", "b) Secondary clause"),
    ]
    .iter()
    .enumerate()
    {
        let y = 630.0 - 24.0 * i as f32;
        let list = d.elem(None, "L");
        d.set(list, "A", list_numbering(style));
        let item = d.elem(Some(list), "LI");
        let body = d.elem(Some(item), "LBody");
        d.text(body, 0, 72.0, y, 12.0, text);
    }
    // Single-item bulleted list with explicit ListNumbering=Disc and ActualText bullet inside LBody.
    let bullet_list = d.elem(None, "L");
    d.set(bullet_list, "A", list_numbering("Disc"));
    let li = d.elem(Some(bullet_list), "LI");
    let body = d.elem(Some(li), "LBody");
    let mcid = d.mcid(body, 0);
    d.draw(
        0,
        &format!("/LBody <</MCID {mcid} /ActualText <FEFF2022002000530069006E0067006C0065>>> BDC BT /F1 12 Tf 72 540 Td (- Single) Tj ET EMC"),
    );
    d.finish()
}

pub fn list_labels_single_controls() -> Vec<u8> {
    let mut d = basic();
    // 1. No ListNumbering attribute -> stays quiet (matches list-labels-ok).
    let l1 = d.elem(None, "L");
    let li1 = d.elem(Some(l1), "LI");
    let b1 = d.elem(Some(li1), "LBody");
    d.text(b1, 0, 72.0, 630.0, 12.0, "1. Alone");

    // 2. Explicit ListNumbering=None -> stays quiet.
    let l2 = d.elem(None, "L");
    d.set(l2, "A", list_numbering("None"));
    let li2 = d.elem(Some(l2), "LI");
    let b2 = d.elem(Some(li2), "LBody");
    d.text(b2, 0, 72.0, 606.0, 12.0, "1. Alone");

    // 3. Explicit ListNumbering=Decimal with proper Lbl -> stays quiet.
    let l3 = labelled_list(&mut d, None, 582.0, &["1."]);
    d.set(l3, "A", list_numbering("Decimal"));

    // 4-8. Explicit ListNumbering where body text is a year, decimal measurement, mismatched style,
    // plain letter 'o', or bare label with no body text -> all stay quiet.
    for (i, (style, text)) in [
        ("Decimal", "2024. Annual figures"),
        ("Decimal", "1.5 meters"),
        ("Decimal", "a) Mismatched style"),
        ("Disc", "o hollow letter"),
        ("Decimal", "1."),
    ]
    .iter()
    .enumerate()
    {
        let y = 550.0 - 24.0 * i as f32;
        let list = d.elem(None, "L");
        d.set(list, "A", list_numbering(style));
        let item = d.elem(Some(list), "LI");
        let body = d.elem(Some(item), "LBody");
        d.text(body, 0, 72.0, y, 12.0, text);
    }
    d.finish()
}

/// A paragraph for each text, with its `/Lang` or without, in an English document.
fn texts_in_scripts(texts: &[(Option<&str>, &str)]) -> Doc {
    let mut d = basic();
    let mut letters: Vec<char> = Vec::new();
    for c in texts.iter().flat_map(|(_, text)| text.chars()) {
        if !letters.contains(&c) {
            letters.push(c);
        }
    }
    let code = |c: char| 1 + letters.iter().position(|&letter| letter == c).unwrap();
    let mut mapped = String::new();
    for &c in &letters {
        mapped += &format!("<{:04X}> <{:04X}>\n", code(c), u32::from(c));
    }
    let count = letters.len();
    let cmap = format!(
        "/CIDInit /ProcSet findresource begin 12 dict begin begincmap /CMapName /Pave-UCS def /CMapType 2 def\n\
         1 begincodespacerange <0000> <FFFF> endcodespacerange {count} beginbfchar\n{mapped}endbfchar endcmap\n\
         CMapName currentdict /CMap defineresource pop end end"
    );
    let stream = Stream::new(lopdf::Dictionary::new(), cmap.into_bytes());
    let to_unicode = d.d.add_object(stream);
    let font = d.type0_font(Some(name("Identity")));
    let entries = d.d.get_dictionary_mut(font).unwrap();
    entries.set("ToUnicode", to_unicode);
    d.add_font(0, "C1", font);
    for (i, (lang, text)) in texts.iter().enumerate() {
        let p = d.elem(None, "P");
        if let Some(lang) = lang {
            d.set(p, "Lang", text_string(lang));
        }
        let codes: String = text.chars().map(|c| format!("{:04X}", code(c))).collect();
        let y = 620.0 - 24.0 * i as f32;
        d.text_in(p, 0, "C1", 72.0, y, 12.0, &format!("<{codes}>"));
    }
    d
}

/// A form in the resources of each page, as `/Fm`, that shows lines of text. Each line is given by
/// its marked-content identifier. If the form is `tagged`, one paragraph holds all of them.
fn form_of_lines(d: &mut Doc, lines: &[(i64, &str)], tagged: bool) {
    let mut content = String::new();
    for (i, (mcid, text)) in lines.iter().enumerate() {
        let y = 40 - 20 * i;
        content += &format!("/P <</MCID {mcid}>> BDC BT /F1 12 Tf 0 {y} Td ({text}) Tj ET EMC\n");
    }
    let mut form = dictionary! { "Type" => "XObject", "Subtype" => "Form",
    "BBox" => rect([0.0, 0.0, 300.0, 60.0]),
    "Resources" => dictionary! { "Font" => dictionary! { "F1" => d.font } } };
    let id = d.d.new_object_id();
    if tagged {
        let p = d.elem(None, "P");
        let (key, page) = (d.next_parent_key(), d.pages[0]);
        form.set("StructParents", key);
        let most = lines.iter().map(|&(mcid, _)| mcid).max().unwrap_or(0);
        let owners = d.d.add_object(vec![Object::from(p); most as usize + 1]);
        d.parents.push((key, owners));
        for mcid in 0..=most {
            d.kids.entry(p).or_default().push(Object::Dictionary(
                dictionary! { "Type" => "MCR", "Pg" => page, "Stm" => id, "MCID" => mcid },
            ));
        }
    }
    let form = lopdf::Stream::new(form, content.into_bytes());
    d.d.objects.insert(id, form.into());
    for resources in &mut d.resources {
        resources.set("XObject", dictionary! { "Fm" => id });
    }
}

/// Values of `/Lang`. Those from the middle on do not say what language a text is in.
pub const LANGUAGE_VALUES: [&str; 20] = [
    "en",
    "EN-gb",
    "fil",
    "haw-US",
    "sr-Latn-RS",
    "de\0",
    "zxx",
    "i-klingon",
    "sgn-US",
    "az-Cyrl",
    "",
    " ",
    "english please",
    "en_US",
    "eng",
    "zzz",
    "und",
    "mul-DE",
    "qaa",
    "x-none",
];

/// Texts of all kinds that need a language, in a document with this `/Lang`.
pub fn texts_with_language(lang: Option<&str>) -> Doc {
    let mut d = basic();
    d.meta.lang = lang.map(str::to_string);
    d.figure(None, 0, 72.0, 450.0, Some("A blue square"));
    let s = d.elem(None, "P");
    let span = d.elem(Some(s), "Span");
    d.set(span, "ActualText", text_string("Actual words"));
    d.text(span, 0, 72.0, 420.0, 12.0, "Actual");
    let e = d.elem(None, "P");
    let abbr = d.elem(Some(e), "Span");
    d.set(abbr, "E", text_string("Americans with Disabilities Act"));
    d.text(abbr, 0, 72.0, 400.0, 12.0, "ADA");
    link(&mut d, 380.0, "Example link", Some("Example link"));
    text_field(&mut d, 340.0, Some("Your name"), true);
    d
}

/// Two paragraphs that each declare their language, in a document that does not.
fn language_on_elements() -> Doc {
    let mut d = Doc::new();
    d.meta.lang = None;
    d.meta.outline = None;
    for (role, y, text) in [
        ("H1", 700.0, "ADA fixture"),
        ("P", 660.0, "Each element names its language."),
    ] {
        let e = d.elem(None, role);
        d.set(e, "Lang", text_string("en-US"));
        d.text(e, 0, 72.0, y, 12.0, text);
    }
    d
}

/// A paragraph that shows `shown` in a font with a program for the letters A, B and C, which are
/// 500, 600 and 700 wide. `change` gets the font (the CIDFont of a composite one) and its
/// descriptor.
fn letters(
    kind: Letters,
    shown: &str,
    change: impl FnOnce(&mut Doc, lopdf::ObjectId, lopdf::ObjectId),
) -> Vec<u8> {
    const WIDTHS: [i16; 3] = [500, 600, 700];
    let mut d = basic();
    let composite = matches!(kind, Letters::CidTrueType | Letters::CidCff);
    let used = d.type0_font(Some(name("Identity")));
    let descendants = d.d.get_dictionary(used).unwrap().get(b"DescendantFonts");
    let mut font = descendants.unwrap().as_array().unwrap()[0]
        .as_reference()
        .unwrap();
    let descriptor = d.d.get_dictionary(font).unwrap().get(b"FontDescriptor");
    let descriptor = descriptor.unwrap().as_reference().unwrap();
    let widths = || WIDTHS.map(Object::from).to_vec();
    if !composite {
        font = used;
        let simple = d.d.get_dictionary_mut(font).unwrap();
        *simple = dictionary! { "Type" => "Font", "Subtype" => "Type1", "FirstChar" => 65, "LastChar" => 67,
        "Widths" => widths(), "Encoding" => "WinAnsiEncoding", "FontDescriptor" => descriptor };
    }
    let program = match kind {
        Letters::CidTrueType => None,
        Letters::Type1 => {
            let glyphs = ["A", "B", "C"].into_iter().zip(WIDTHS).collect::<Vec<_>>();
            let (program, [clear, encrypted]) = super::font::type1(&glyphs);
            let lengths = dictionary! { "Length1" => clear as i64, "Length2" => encrypted as i64, "Length3" => 0 };
            Some(("FontFile", lopdf::Stream::new(lengths, program)))
        }
        Letters::Cff | Letters::CidCff => {
            let ids = b"ABC".map(super::font::string_id);
            let glyphs: Vec<_> = ids.into_iter().zip(WIDTHS).collect();
            let subtype = if composite { "CIDFontType0C" } else { "Type1C" };
            let program = super::font::cff(&glyphs, composite);
            let entries = dictionary! { "Subtype" => subtype };
            Some(("FontFile3", lopdf::Stream::new(entries, program)))
        }
    };
    let program = program.map(|(key, stream)| (key, d.d.add_object(stream)));
    let entries = d.d.get_dictionary_mut(descriptor).unwrap();
    if let Some((key, program)) = program {
        entries.remove(b"FontFile2");
        entries.set(key, program);
    }
    entries.set("FontName", "PAVEAA+PaveLetters");
    // Codes 0 and 300 are not glyphs of the text, but have a meaning.
    let cmap = "/CIDInit /ProcSet findresource begin 12 dict begin begincmap /CMapName /Pave-UCS def /CMapType 2 def\n\
        1 begincodespacerange <0000> <FFFF> endcodespacerange 1 beginbfrange <0001> <005F> <0020> endbfrange\n\
        2 beginbfchar <0000> <0042> <012C> <0042> endbfchar endcmap\n\
        CMapName currentdict /CMap defineresource pop end end";
    let cmap = lopdf::Stream::new(lopdf::Dictionary::new(), cmap.as_bytes().to_vec());
    let cmap = d.d.add_object(cmap);
    let entries = d.d.get_dictionary_mut(used).unwrap();
    entries.set("BaseFont", "PAVEAA+PaveLetters");
    if composite {
        entries.set("ToUnicode", cmap);
    }
    let entries = d.d.get_dictionary_mut(font).unwrap();
    entries.set("BaseFont", "PAVEAA+PaveLetters");
    if let Letters::CidCff = kind {
        entries.set("Subtype", "CIDFontType0");
        entries.remove(b"CIDToGIDMap");
        entries.set("W", vec![Object::from(34), widths().into()]);
    }
    change(&mut d, font, descriptor);
    d.add_font(0, "L1", used);
    let p = d.elem(None, "P");
    d.text_in(p, 0, "L1", 72.0, 620.0, 12.0, shown);
    d.finish()
}

/// What kind of font `letters` uses.
#[derive(Clone, Copy)]
enum Letters {
    Type1,
    Cff,
    CidCff,
    /// The box font, all glyphs 600 wide.
    CidTrueType,
}

/// Adds an entry to a font descriptor that lists the glyphs of a subset.
fn list_glyphs(d: &mut Doc, descriptor: lopdf::ObjectId, cids: &[u16]) {
    let mut set = vec![0u8; 16];
    for cid in cids.iter().map(|&c| usize::from(c)) {
        set[cid / 8] |= 0x80 >> (cid % 8);
    }
    let set = lopdf::Stream::new(lopdf::Dictionary::new(), set);
    let set = d.d.add_object(set);
    let descriptor = d.d.get_dictionary_mut(descriptor).unwrap();
    descriptor.set("CIDSet", set);
}

/// The clean document in the box font with `flags` in its descriptor and a program with `cmaps`.
fn box_font_cmaps(flags: i64, cmaps: &[(u16, u16)]) -> Doc {
    let mut d = basic();
    let (ascent, descent) = (super::font::ASCENT, super::font::DESCENT);
    set_font_program(&mut d, super::font::truetype_with(ascent, descent, cmaps));
    let font = d.d.get_dictionary_mut(d.font).unwrap();
    let symbolic = flags & 4 != 0;
    if symbolic {
        font.remove(b"Encoding");
    }
    let descriptor = font.get(b"FontDescriptor").unwrap().as_reference().unwrap();
    let descriptor = d.d.get_dictionary_mut(descriptor).unwrap();
    descriptor.set("Flags", flags);
    d
}

macro_rules! fixtures {
    ($group:ident; $($name:literal => $about:literal, $build:expr;)*) => {
        fn $group() -> Vec<Fixture> { vec![$(Fixture { name: $name, about: $about, build: { fn build() -> Vec<u8> { ($build)() } build } }),*] }
    };
}

/// `pdf` with `shift(object number)` added to each offset of its cross-reference table.
fn shift_xref_offsets(pdf: &[u8], shift: impl Fn(usize) -> usize) -> Vec<u8> {
    let start = pdf
        .windows(6)
        .rposition(|w| w == b"\nxref\n" || w == b"\nxref\r")
        .map(|p| p + 1)
        .expect("xref table");
    let end = start
        + pdf[start..]
            .windows(7)
            .position(|w| w == b"trailer")
            .expect("trailer");
    let table = std::str::from_utf8(&pdf[start..end]).expect("ASCII table");
    let mut number = 0;
    let mut shifted = String::with_capacity(table.len());
    for line in table.split_inclusive('\n') {
        let fields: Vec<&str> = line.split_whitespace().collect();
        match fields[..] {
            [offset, _, "n"] => {
                let offset: usize = offset.parse().expect("offset");
                shifted.push_str(&format!("{:010}{}", offset + shift(number), &line[10..]));
                number += 1;
            }
            [_, _, "f"] => {
                shifted.push_str(line);
                number += 1;
            }
            [first, _] => {
                number = first.parse().expect("subsection");
                shifted.push_str(line);
            }
            _ => shifted.push_str(line),
        }
    }
    assert_eq!(table.len(), shifted.len());
    [&pdf[..start], shifted.as_bytes(), &pdf[end..]].concat()
}

pub fn all() -> Vec<Fixture> {
    [
        basics(),
        document(),
        structure(),
        tags(),
        tree(),
        annotations(),
        text(),
        fonts(),
        contrast(),
        place(),
        link_color(),
    ]
    .into_iter()
    .flatten()
    .collect()
}

/// One line of 10 pt text in `elem` at `y` (its tag as the text).
fn line(d: &mut Doc, elem: lopdf::ObjectId, y: f32, s: &str) {
    d.text(elem, 0, 72.0, y, 10.0, s);
}

/// Gives `elem` the smallest content its type needs: rows and cells, list items, TOC
/// entries, or a line of text; returns the y of the next line.
fn fill(d: &mut Doc, elem: lopdf::ObjectId, tag: &str, y: f32) -> f32 {
    match tag {
        "Table" => {
            let tr = d.elem(Some(elem), "TR");
            let td = d.elem(Some(tr), "TD");
            line(d, td, y, "Table cell");
        }
        "L" => {
            let li = d.elem(Some(elem), "LI");
            let b = d.elem(Some(li), "LBody");
            line(d, b, y, "List item");
        }
        "TOC" => {
            let i = d.elem(Some(elem), "TOCI");
            line(d, i, y, "TOC entry");
        }
        "TR" => {
            let td = d.elem(Some(elem), "TD");
            line(d, td, y, "Row cell");
        }
        "THead" | "TBody" | "TFoot" => {
            let tr = d.elem(Some(elem), "TR");
            let td = d.elem(Some(tr), "TD");
            line(d, td, y, &format!("{tag} cell"));
        }
        "LI" => {
            let b = d.elem(Some(elem), "LBody");
            line(d, b, y, "Item body");
        }
        "Figure" | "Formula" => {
            d.set(elem, "Alt", text_string(&format!("{tag} text")));
            line(d, elem, y, tag);
        }
        _ => line(d, elem, y, &format!("{tag} text")),
    }
    y - 14.0
}

/// One element of each tag in `tags` under `parent`, each filled (`fill`), from `y` down.
fn each(d: &mut Doc, parent: Option<lopdf::ObjectId>, tags: &[&str], mut y: f32) -> f32 {
    for tag in tags {
        let e = d.elem(parent, tag);
        y = fill(d, e, tag, y);
    }
    y
}

/// A line of text in `elem` whose kid is a bare MCID (no marked-content reference, so no /Pg).
fn bare_line(d: &mut Doc, elem: lopdf::ObjectId, y: f32, s: &str) {
    let tag = d.elems[&elem]
        .get(b"S")
        .and_then(|o| o.as_name())
        .map(|n| String::from_utf8_lossy(n).into_owned())
        .unwrap();
    let n = d.mcids[0].len();
    d.mcids[0].push(elem.into());
    d.kids
        .entry(elem)
        .or_default()
        .push(Object::Integer(n as i64));
    d.draw(
        0,
        &format!(
            "/{tag} <</MCID {n}>> BDC BT /F1 10 Tf 72 {y} Td {} Tj ET EMC",
            pdf_str(s)
        ),
    );
}

/// The parent tree's array for page 0's marked content, as the finished file has it.
fn page_tree_array(doc: &mut lopdf::Document) -> &mut Vec<Object> {
    let catalog = doc.trailer.get(b"Root").unwrap().as_reference().unwrap();
    let root = doc
        .get_dictionary(catalog)
        .unwrap()
        .get(b"StructTreeRoot")
        .unwrap()
        .as_reference()
        .unwrap();
    let tree = doc
        .get_dictionary(root)
        .unwrap()
        .get(b"ParentTree")
        .unwrap()
        .as_reference()
        .unwrap();
    let page = doc
        .get_dictionary(doc.page_iter().next().unwrap())
        .unwrap()
        .get(b"StructParents")
        .unwrap()
        .as_i64()
        .unwrap();
    let nums = doc
        .get_dictionary(tree)
        .unwrap()
        .get(b"Nums")
        .unwrap()
        .as_array()
        .unwrap();
    let at = nums
        .chunks(2)
        .position(|kv| kv[0].as_i64().ok() == Some(page))
        .unwrap();
    let array = nums[at * 2 + 1].as_reference().unwrap();
    doc.get_object_mut(array).unwrap().as_array_mut().unwrap()
}

/// Page 0's dictionary in the finished file.
fn page_dict(doc: &mut lopdf::Document) -> &mut lopdf::Dictionary {
    let page = doc.page_iter().next().unwrap();
    doc.get_dictionary_mut(page).unwrap()
}

/// Replaces the box font's program (its FontFile2 stream).
fn set_font_program(d: &mut Doc, program: Vec<u8>) {
    let descriptor =
        d.d.get_dictionary(d.font)
            .unwrap()
            .get(b"FontDescriptor")
            .unwrap()
            .as_reference()
            .unwrap();
    let file =
        d.d.get_dictionary(descriptor)
            .unwrap()
            .get(b"FontFile2")
            .unwrap()
            .as_reference()
            .unwrap();
    let length = program.len() as i64;
    let stream = d.d.get_object_mut(file).unwrap().as_stream_mut().unwrap();
    stream.set_content(program);
    stream.dict.set("Length1", length);
}

/// Codes of the box font as a Type 0 font (Identity-H): two-byte glyph ids, as a hex string.
fn cid_hex(s: &str) -> String {
    format!(
        "<{}>",
        s.bytes()
            .map(|b| format!("{:04X}", super::font::glyph_id(b)))
            .collect::<String>()
    )
}

/// A Link holding `label` inside a P at `y`, with its annotation (URI action, Contents).
fn link(d: &mut Doc, y: f32, label: &str, contents: Option<&str>) -> lopdf::ObjectId {
    let p = d.elem(None, "P");
    let l = d.elem(Some(p), "Link");
    d.text(l, 0, 72.0, y, 12.0, label);
    let mut a = dictionary! { "Subtype" => "Link", "Rect" => rect([72.0, y - 2.0, 72.0 + 7.2 * label.len() as f32, y + 12.0]),
    "Border" => vec![0.into(), 0.into(), 0.into()], "A" => dictionary! { "S" => "URI", "URI" => text_string("https://example.com/") } };
    if let Some(c) = contents {
        a.set("Contents", text_string(c));
    }
    d.annot(0, a, Some(l));
    l
}

/// A text form field (its widget on page 0 at `y`), in a Form element when `tagged`.
fn text_field(d: &mut Doc, y: f32, tu: Option<&str>, tagged: bool) -> lopdf::ObjectId {
    let form = tagged.then(|| d.elem(None, "Form"));
    text_field_in(d, y, tu, form)
}

/// A link annotation without a description at the height `y`, in element `owner`.
fn link_annotation(d: &mut Doc, owner: lopdf::ObjectId, y: f32) {
    let to = dictionary! { "S" => "URI", "URI" => text_string("https://example.com/") };
    let border: Vec<lopdf::Object> = vec![0.into(), 0.into(), 0.into()];
    let link = dictionary! { "Subtype" => "Link", "Border" => border, "A" => to,
    "Rect" => rect([72.0, y - 2.0, 120.0, y + 12.0]) };
    d.annot(0, link, Some(owner));
}

/// A grey image in element `owner` at [x, y, width, height], with `entries` on its marked content.
fn tagged_image(d: &mut Doc, owner: lopdf::ObjectId, entries: &str, place: [f32; 4]) {
    let [x, y, width, height] = place;
    let (im, mcid) = (d.image(0, 2, 2, [128, 128, 128]), d.mcid(owner, 0));
    d.draw(
        0,
        &format!(
            "/P <</MCID {mcid} {entries}>> BDC q {width} 0 0 {height} {x} {y} cm /{im} Do Q EMC"
        ),
    );
}

/// A short word converted to separate, filled outlines in a paragraph.
pub fn inline_word(
    d: &mut Doc,
    line: f32,
    x: f32,
    y: f32,
    alt: &str,
    reversed: bool,
) -> lopdf::ObjectId {
    let p = d.elem(None, "P");
    if !reversed {
        d.text(p, 0, 72.0, line, 12.0, "Hello");
        // Some writers paint the space before a drawn word separately.
        d.text(p, 0, 108.0, line, 12.0, " ");
    }
    let f = d.elem(Some(p), "Figure");
    d.set(f, "Alt", text_string(alt));
    d.set(
        f,
        "A",
        dictionary! { "O" => "Layout", "BBox" => rect([x, y, x + 48.0, y + 8.0]) },
    );
    let mcid = d.mcid(f, 0);
    let mut shapes = String::new();
    for i in 0..6 {
        let offset = if reversed { 5 - i } else { i };
        shapes += &drawn_letters(x + offset as f32 * 8.0, y, 8.0, 1);
        shapes.push(' ');
    }
    d.draw(0, &format!("/Figure <</MCID {mcid}>> BDC {shapes} EMC"));
    if reversed {
        d.text(p, 0, 160.0, line, 12.0, "Hello");
    }
    f
}

/// Path operators for `count` letters `o` from (`x`, `y`), as programs write text as outlines.
pub(super) fn drawn_letters(x: f32, y: f32, size: f32, count: usize) -> String {
    let mut ops = String::new();
    for i in 0..count {
        let middle = (x + size * (i as f32 + 0.5), y + size / 2.0);
        for radius in [size * 0.45, size * 0.3] {
            let (r, k) = (radius, radius * 0.55);
            let at = |dx: f32, dy: f32| format!("{:.2} {:.2}", middle.0 + dx, middle.1 + dy);
            ops += &format!("{} m ", at(r, 0.0));
            for (dx, dy) in [(1.0, 0.0), (0.0, 1.0), (-1.0, 0.0), (0.0, -1.0)] {
                let (ex, ey) = (-dy, dx);
                ops += &format!(
                    "{} {} {} c ",
                    at(dx * r + ex * k, dy * r + ey * k),
                    at(ex * r + dx * k, ey * r + dy * k),
                    at(ex * r, ey * r)
                );
            }
            ops += "h ";
        }
    }
    ops + "f*"
}

/// An image that covers page 0, in the marked content that `open` starts.
fn page_image(d: &mut Doc, open: &str) {
    let im = d.image(0, 2, 2, [200, 200, 190]);
    d.draw(0, &format!("{open} q 612 0 0 792 0 0 cm /{im} Do Q EMC"));
}

/// A push button with the widget as a kid of the field.
fn push_button(d: &mut Doc, caption: Option<&str>) {
    let form = d.elem(None, "Form");
    let mut widget = dictionary! { "Subtype" => "Widget", "F" => 4,
    "Rect" => rect([72.0, 600.0, 172.0, 624.0]), "DA" => text_string("/F1 12 Tf 0 g") };
    if let Some(caption) = caption {
        widget.set("MK", dictionary! { "CA" => text_string(caption) });
    }
    let widget = d.annot(0, widget, Some(form));
    let field =
        d.d.add_object(dictionary! { "T" => text_string("send"), "FT" => "Btn",
        "Ff" => 65536, "Kids" => vec![widget.into()] });
    d.d.get_dictionary_mut(widget).unwrap().set("Parent", field);
    d.fields.push(field.into());
}

/// A field named address with two text fields below it that are merged with their widgets and
/// inherit their type. `above` and `below` are the descriptions (`/TU`) of the field and of those
/// below it, which have the names `names`.
fn address_fields(above: Option<&str>, below: Option<&str>, names: [Option<&str>; 2]) -> Vec<u8> {
    let mut d = basic();
    let kids = [600.0, 560.0].map(|y| text_field(&mut d, y, below, true));
    d.fields.clear();
    let mut field = dictionary! { "T" => text_string("address"), "FT" => "Tx",
    "Kids" => kids.iter().map(|&kid| kid.into()).collect::<Vec<lopdf::Object>>() };
    if let Some(above) = above {
        field.set("TU", text_string(above));
    }
    let field = d.d.add_object(field);
    d.fields.push(field.into());
    for (kid, name) in kids.into_iter().zip(names) {
        let kid = d.d.get_dictionary_mut(kid).unwrap();
        kid.set("Parent", field);
        kid.remove(b"T");
        // A widget without a name can repeat the type of its field.
        if let Some(name) = name {
            kid.remove(b"FT");
            kid.set("T", text_string(name));
        }
    }
    d.finish()
}

/// Lines of text on white, each in a paragraph and with a colour in a colour space of its own.
fn lines_in_spaces(d: &mut Doc, lines: Vec<(Object, &str)>) {
    let mut spaces = lopdf::Dictionary::new();
    for (i, (space, color)) in lines.into_iter().enumerate() {
        spaces.set(format!("S{i}"), space);
        let p = d.elem(None, "P");
        let mcid = d.mcid(p, 0);
        let y = 620 - 20 * i;
        d.draw(0, &format!("/P <</MCID {mcid}>> BDC q /S{i} cs {color} sc BT /F1 12 Tf 72 {y} Td {} Tj ET Q EMC", pdf_str("Text")));
    }
    d.resources[0].set("ColorSpace", spaces);
}

/// A colour space of the family `family` with a dictionary.
fn cie_space(family: &str, entries: lopdf::Dictionary) -> Object {
    vec![name(family), entries.into()].into()
}

fn numbers(values: &[f64]) -> Object {
    values
        .iter()
        .map(|&v| (v as f32).into())
        .collect::<Vec<Object>>()
        .into()
}

/// A colour space with an embedded ICC profile.
pub fn icc_space(d: &mut Doc, components: i64, profile: Vec<u8>) -> Object {
    let stream = Stream::new(dictionary! { "N" => components }, profile);
    vec![name("ICCBased"), d.d.add_object(stream).into()].into()
}

/// A text form field whose widget's OBJR is in `owner` (none: not in the structure tree).
fn text_field_in(
    d: &mut Doc,
    y: f32,
    tu: Option<&str>,
    form: Option<lopdf::ObjectId>,
) -> lopdf::ObjectId {
    let mut w = dictionary! { "Subtype" => "Widget", "FT" => "Tx", "T" => text_string("name"), "Rect" => rect([72.0, y, 272.0, y + 20.0]),
    "F" => 4, "DA" => text_string("/F1 12 Tf 0 g"), "MK" => dictionary! { "BC" => vec![0.into()] } };
    if let Some(tu) = tu {
        w.set("TU", text_string(tu));
    }
    let ap = d.d.add_object(lopdf::Stream::new(dictionary! { "Type" => "XObject", "Subtype" => "Form", "BBox" => vec![0.into(), 0.into(), 200.into(), 20.into()] },
        b"/Tx BMC 0 G 0.5 0.5 199 19 re S EMC".to_vec()));
    w.set("AP", dictionary! { "N" => ap });
    let id = d.annot(0, w, form);
    d.fields.push(id.into());
    id
}

/// An action of the type `kind` that opens or sends something.
fn action(kind: &str) -> lopdf::Dictionary {
    let mut action = dictionary! { "S" => kind };
    match kind {
        "URI" => action.set("URI", text_string("https://example.com/")),
        "GoToR" => {
            action.set("F", text_string("other.pdf"));
            action.set("D", vec![0.into(), "Fit".into()]);
        }
        "SubmitForm" => action.set("F", text_string("https://example.com/form")),
        "Named" => action.set("N", "LastPage"),
        _ => {}
    }
    action
}

fn script(code: &str) -> lopdf::Dictionary {
    dictionary! { "S" => "JavaScript", "JS" => text_string(code) }
}

/// A text field at the height `y` with an action for each of some events, and its /Ff.
fn field_with_actions(
    d: &mut Doc,
    y: f32,
    events: Vec<(&str, lopdf::Dictionary)>,
    flags: i64,
) -> lopdf::ObjectId {
    let id = text_field(d, y, Some("Your name"), true);
    let mut actions = lopdf::Dictionary::new();
    for (event, action) in events {
        actions.set(event, action);
    }
    let field = d.d.get_dictionary_mut(id).unwrap();
    field.set("T", text_string(&format!("name{y}")));
    field.set("AA", actions);
    field.set("Ff", flags);
    id
}

/// A list box (/FT /Ch) in a Form element, its /Ff `ff` (None: no /Ff): one field
/// dictionary with a widget kid, or (`merged`) one dictionary that is both.
fn choice_field(d: &mut Doc, ff: Option<i64>, merged: bool) {
    let form = d.elem(None, "Form");
    let ap = d.d.add_object(lopdf::Stream::new(dictionary! { "Type" => "XObject", "Subtype" => "Form", "BBox" => vec![0.into(), 0.into(), 200.into(), 40.into()] },
        b"/Tx BMC 0 G 0.5 0.5 199 39 re S EMC".to_vec()));
    let mut field = dictionary! { "FT" => "Ch", "T" => text_string("choice"), "TU" => text_string("Your choice"), "DA" => text_string("/F1 12 Tf 0 g"),
    "Opt" => vec![text_string("One"), text_string("Two")] };
    if let Some(ff) = ff {
        field.set("Ff", ff);
    }
    let mut w = dictionary! { "Subtype" => "Widget", "Rect" => rect([72.0, 580.0, 272.0, 620.0]), "F" => 4, "MK" => dictionary! { "BC" => vec![0.into()] }, "AP" => dictionary! { "N" => ap } };
    if merged {
        for (k, v) in field.iter() {
            w.set(k.clone(), v.clone());
        }
        let id = d.annot(0, w, Some(form));
        d.fields.push(id.into());
    } else {
        let widget = d.annot(0, w, Some(form));
        field.set("Kids", vec![widget.into()]);
        let id = d.d.add_object(field);
        d.d.get_dictionary_mut(widget).unwrap().set("Parent", id);
        d.fields.push(id.into());
    }
}

fixtures! { basics;
    "clean" => "a conforming tagged PDF/UA-1 document: heading, paragraph, embedded font, title, language", || basic().finish();

    // ---- Document-level properties ----
    "doc-no-lang" => "no /Lang in the catalog", || { let mut d = basic(); d.meta.lang = None; d.finish() };
    "doc-lang-empty" => "catalog /Lang that is an empty string, which means the language is unknown (ISO 32000-1, 14.9.2)", || { let mut d = basic(); d.meta.lang = Some(String::new()); d.finish() };
    "doc-lang-on-elements" => "no /Lang in the catalog, but every element and the XMP title declare a language", || {
        let mut d = language_on_elements();
        let x = super::builder::xmp(Some("ADA fixture"), Some(1)).replace("x-default\">ADA fixture</rdf:li>", "x-default\">ADA fixture</rdf:li><rdf:li xml:lang=\"en-US\">ADA fixture</rdf:li>");
        d.meta.xmp_raw = Some(Some(x)); d.finish()
    };
    "doc-lang-on-elements-artifacts" => "no /Lang in the catalog, but on every element; a page number and a running title are artifacts, for which ISO 14289-1, 7.2 asks for a language and WCAG does not", || {
        let mut d = language_on_elements();
        let artifact = |x: f32, text: &str| format!("/Artifact <</Type /Pagination>> BDC BT /F1 12 Tf {x} 40 Td {} Tj ET EMC", pdf_str(text));
        d.draw(0, &artifact(300.0, "1"));
        d.draw(0, &artifact(72.0, "Annual report"));
        d.finish()
    };
    "doc-lang-on-elements-title-default" => "no /Lang in the catalog; every element declares a language, but the XMP title only has x-default", || language_on_elements().finish();
    "doc-no-title" => "no title in the Info dictionary or XMP", || { let mut d = basic(); d.meta.title = None; d.meta.xmp_title = None; d.finish() };
    "doc-title-info-only" => "title in the Info dictionary but not in XMP dc:title", || { let mut d = basic(); d.meta.xmp_title = None; d.finish() };
    "doc-display-doc-title-false" => "ViewerPreferences /DisplayDocTitle false", || { let mut d = basic(); d.meta.display_doc_title = Some(false); d.finish() };
    "doc-display-doc-title-missing" => "no ViewerPreferences", || { let mut d = basic(); d.meta.display_doc_title = None; d.finish() };
    "doc-no-pdfua-id" => "XMP without pdfuaid:part", || { let mut d = basic(); d.meta.pdfua_part = None; d.finish() };
    "doc-pdfua-part-2" => "XMP pdfuaid:part 2", || { let mut d = basic(); d.meta.pdfua_part = Some(2); d.finish() };
    "doc-version-2" => "a file whose header says PDF 2.0 and whose metadata says PDF/UA-1 (ISO 14289-1, 6.1)", || {
        let mut d = basic(); d.d.version = "2.0".to_string(); d.finish()
    };
    "doc-version-2-undeclared" => "a file that says PDF 2.0 in its catalog, after a header that says PDF 1.7, and no part of PDF/UA (ISO 32000-1, 7.5.2)", || {
        let mut d = basic(); d.meta.pdfua_part = None; d.catalog_extra.set("Version", name("2.0")); d.finish()
    };
    "doc-pdfua-part-3" => "XMP pdfuaid:part 3", || { let mut d = basic(); d.meta.pdfua_part = Some(3); d.finish() };
    "doc-not-marked" => "MarkInfo /Marked false", || { let mut d = basic(); d.meta.marked = Some(false); d.finish() };
    "doc-suspects" => "MarkInfo /Suspects true (ISO 14289-1, 7.1)", || {
        let mut d = basic();
        d.patches.push(Box::new(|doc| {
            let root = doc.trailer.get(b"Root").unwrap().as_reference().unwrap();
            doc.get_dictionary_mut(root).unwrap().get_mut(b"MarkInfo").unwrap().as_dict_mut().unwrap().set("Suspects", true);
        }));
        d.finish()
    };
    "doc-suspects-false" => "MarkInfo /Suspects false", || {
        let mut d = basic();
        d.patches.push(Box::new(|doc| {
            let root = doc.trailer.get(b"Root").unwrap().as_reference().unwrap();
            doc.get_dictionary_mut(root).unwrap().get_mut(b"MarkInfo").unwrap().as_dict_mut().unwrap().set("Suspects", false);
        }));
        d.finish()
    };
    "doc-suspects-untagged" => "MarkInfo /Suspects true and no structure tree", || {
        let mut d = basic();
        d.patches.push(Box::new(|doc| {
            let root = doc.trailer.get(b"Root").unwrap().as_reference().unwrap();
            let catalog = doc.get_dictionary_mut(root).unwrap();
            catalog.remove(b"StructTreeRoot");
            catalog.get_mut(b"MarkInfo").unwrap().as_dict_mut().unwrap().set("Suspects", true);
        }));
        d.finish()
    };
    "doc-no-markinfo" => "no MarkInfo dictionary", || { let mut d = basic(); d.meta.marked = None; d.finish() };
    "doc-no-tabs" => "a page with an annotation and no /Tabs", || {
        let mut d = basic(); d.meta.tabs_s = false;
        let p = d.elem(None, "P"); let l = d.elem(Some(p), "Link");
        d.text(l, 0, 72.0, 600.0, 12.0, "Example link");
        d.annot(0, dictionary! { "Subtype" => "Link", "Rect" => rect([72.0, 598.0, 250.0, 614.0]), "Contents" => text_string("Example link"),
            "Border" => vec![0.into(), 0.into(), 0.into()], "A" => dictionary! { "S" => "URI", "URI" => text_string("https://example.com/") } }, Some(l));
        d.finish()
    };
    "doc-no-tabs-two-links" => "a page with two links and no /Tabs", || {
        let mut d = basic(); d.meta.tabs_s = false;
        link(&mut d, 600.0, "First link", Some("First link"));
        link(&mut d, 560.0, "Second link", Some("Second link"));
        d.finish()
    };
    "doc-annotation-unparsable" => "a page whose first annotation has a malformed name (/#cu...) and then a link, no /Tabs", || {
        let mut d = basic(); d.meta.tabs_s = false;
        d.annot(0, dictionary! { "Subtype" => "Stamp", "Rect" => rect([300.0, 500.0, 400.0, 560.0]), "Name" => "Xcustom", "F" => 4 }, None);
        link(&mut d, 600.0, "Example link", Some("Example link"));
        d.byte_patches.push((b"/Xcustom", b"/#custom"));
        d.finish()
    };
    "doc-untagged" => "no structure tree: content not marked", || {
        let mut d = Doc::new(); d.tagged = false; d.meta.marked = None;
        d.draw(0, &format!("BT /F1 24 Tf 72 700 Td {} Tj ET", pdf_str("ADA fixture")));
        d.draw(0, &format!("BT /F1 12 Tf 72 660 Td {} Tj ET", pdf_str("This document has no tags.")));
        d.finish()
    };

    // ---- Content tagged or artifacted ----
    "content-text-not-tagged" => "a line of text outside any marked content", || {
        let mut d = basic(); d.draw(0, &format!("BT /F1 12 Tf 72 620 Td {} Tj ET", pdf_str("Untagged text."))); d.finish()
    };
    "content-path-not-tagged" => "a filled rectangle outside any marked content", || {
        let mut d = basic(); d.draw(0, "0.2 0.4 0.6 rg 72 500 200 50 re f"); d.finish()
    };
    "content-image-not-tagged" => "an image outside any marked content", || {
        let mut d = basic(); let im = d.image(0, 2, 2, [200, 30, 30]); d.draw(0, &format!("q 100 0 0 100 72 400 cm /{im} Do Q")); d.finish()
    };
    "content-artifact-in-tagged" => "a tagged paragraph nested inside an artifact", || {
        let mut d = basic(); let p = d.elem(None, "P"); let mcid = d.mcid(p, 0);
        d.draw(0, &format!("/Artifact BMC /P <</MCID {mcid}>> BDC BT /F1 12 Tf 72 620 Td {} Tj ET EMC EMC", pdf_str("Tagged text in an artifact.")));
        d.finish()
    };
    "content-artifact-header-title" => "a document with no tagged headings whose sole title sits in the top margin as a pagination header artifact", || header_title_case("title");
    "content-artifact-header-title-controls" => "a document whose top-margin masthead artifact sits above a larger tagged paragraph title, which must not trigger artifact-text/header-title", || header_title_case("with-larger-p-title");
    "content-artifact-only-sentence" => "a one-page notice whose only instruction is marked as a layout artifact under the heading", || sparse_notice("instructions");
    "content-artifact-page-design" => "three pages, each with the same artifacts: a line of text upwards in the left margin and a word across the middle", || {
        let mut d = basic();
        for page in 0..3 {
            if page > 0 { d.add_page(); d.para(None, page, 700.0, "The next page."); }
            d.draw(page, "/Artifact BMC BT /F1 8 Tf 0 1 -1 0 30 250 Tm (Free of charge from example.com) Tj ET EMC");
            d.draw(page, "/Artifact BMC BT /F1 60 Tf 200 400 Td (DRAFT) Tj ET EMC");
        }
        d.finish()
    };
    "content-artifact-text-each-page" => "three pages, each with another sentence of body text that is marked as an artifact, in the same place", || {
        let mut d = basic();
        for (page, text) in ["The first sentence.", "Another sentence.", "The last sentence."].into_iter().enumerate() {
            if page > 0 { d.add_page(); d.para(None, page, 700.0, "The next page."); }
            d.artifact_text(page, 72.0, 620.0, text);
        }
        d.finish()
    };
    "content-artifact-text-body" => "body text marked as a pagination artifact", || {
        let mut d = basic(); d.artifact_text(0, 72.0, 620.0, "This sentence is body text but marked as an artifact."); d.finish()
    };
    "content-artifact-logo-glyphs" => "overprinted zero-advance logo font glyphs marked as an artifact stay quiet on page 1 while normal-width artifact body text on page 2 is still flagged", || {
        let mut d = basic();
        let logo_font = d.d.add_object(dictionary! {
            "Type" => "Font",
            "Subtype" => "Type1",
            "BaseFont" => "PaveLogoFont",
            "Encoding" => "WinAnsiEncoding",
            "FirstChar" => 98,
            "LastChar" => 99,
            "Widths" => vec![1.into(), 735.into()],
        });
        d.add_font(0, "L1", logo_font);
        d.draw(
            0,
            "/Artifact <</Type /Pagination>> BDC\nBT /L1 1 Tf 60 0 0 60 80 620 Tm 1 0 0 rg (bb) Tj 0 g 0.002 0 TD (c) Tj ET\nEMC",
        );
        let pg2 = d.add_page();
        let p2 = d.elem(None, "P");
        d.text(p2, pg2, 72.0, 700.0, 12.0, "Tagged heading on page two.");
        d.artifact_text(pg2, 72.0, 560.0, "Hidden body sentence on page two.");
        d.finish()
    };
    "content-inline-flate-nul-ei" => "a FlateDecode inline image whose valid compressed payload contains NUL-EI-NUL bytes before the real EI operator (ISO 32000-1, 8.9.7)", || {
        let mut d = basic();
        let mut enc = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::none());
        std::io::Write::write_all(&mut enc, &[0x00, b'E', b'I', 0x00, 0x89]).unwrap();
        let compressed = enc.finish().unwrap();
        assert!(compressed.windows(4).any(|w| w == [0x00, b'E', b'I', 0x00]));
        let mut ops = Vec::new();
        ops.extend_from_slice(
            b"/Artifact BMC q 10 0 0 10 72 500 cm BI /CS /G /W 5 /H 1 /BPC 8 /F /Fl ID ",
        );
        ops.extend_from_slice(&compressed);
        ops.extend_from_slice(b"\nEI Q EMC");
        d.draw_bytes(0, &ops);
        d.finish()
    };
    "content-unmatched-q-emc" => "stray unmatched Q and EMC operators in a page content stream do not discard painted objects during validation (ISO 32000-1, 8.4.2 and 14.6.1)", || {
        let mut d = basic();
        d.draw(0, "q 72 500 20 20 re f Q 110 500 20 20 re f Q EMC 150 500 20 20 re f");
        d.finish()
    };

    // ---- Figures ----
    "figure-background" => "a rectangle tagged as a Figure behind two lines in a separate P", || panel("background");
    "figure-chart-labels-ok" => "a bar chart with labels in the Figure", || {
        let mut d = basic();
        let f = d.elem(None, "Figure");
        d.set(f, "Alt", text_string("The east garden has two beds and the west garden has four."));
        d.set(f, "A", dictionary! { "O" => "Layout", "BBox" => rect([60.0, 472.0, 450.0, 548.0]) });
        let id = d.mcid(f, 0);
        d.draw(0, &format!("/Figure <</MCID {id}>> BDC q 0.91 g 60 472 390 76 re f 0.25 g 150 515 120 15 re f 150 489 240 15 re f Q BT /F1 12 Tf 80 519 Td (East) Tj 0 -26 Td (West) Tj ET EMC"));
        d.finish()
    };
    "figure-with-alt" => "a Figure with alternate text and a BBox", || { let mut d = basic(); d.figure(None, 0, 72.0, 450.0, Some("A blue square")); d.finish() };
    "figure-no-alt" => "a Figure without alternate text", || { let mut d = basic(); d.figure(None, 0, 72.0, 450.0, None); d.finish() };
    "figure-no-alt-in-private" => "a Figure without alternate text and a paragraph inside a Private element", || {
        let mut d = basic(); let private = d.elem(None, "Private");
        d.figure(Some(private), 0, 72.0, 450.0, None); d.para(Some(private), 0, 420.0, "Private text"); d.finish()
    };
    "figure-empty-alt" =>"a Figure whose /Alt is empty", || { let mut d = basic(); d.figure(None, 0, 72.0, 450.0, Some("")); d.finish() };
    "figure-no-bbox" => "a Figure with alternate text and no BBox attribute", || {
        let mut d = basic(); let f = d.figure(None, 0, 72.0, 450.0, Some("A blue square")); d.elems.get_mut(&f).unwrap().remove(b"A"); d.finish()
    };

    // ---- Headings ----
    "headings-none" => "paragraphs only, no heading", || {
        let mut d = Doc::new(); d.para(None, 0, 700.0, "First paragraph."); d.para(None, 0, 680.0, "Second paragraph."); d.finish()
    };
    "headings-first-h2" => "the first heading is H2", || {
        let mut d = Doc::new(); let h = d.elem(None, "H2"); d.text(h, 0, 72.0, 700.0, 18.0, "Section"); d.para(None, 0, 660.0, "Text."); d.finish()
    };
    "headings-skip-level" => "H1 followed by H3", || {
        let mut d = basic(); let h = d.elem(None, "H3"); d.text(h, 0, 72.0, 620.0, 14.0, "Subsection"); d.para(None, 0, 600.0, "Text."); d.finish()
    };
    "headings-mapped-to-h8" => "H1 followed by an element of type \"Heading 8\" whose RoleMap maps to H8 (skipped heading level)", || {
        let mut d = basic(); d.role_map.set("Heading 8", "H8");
        let h = d.elem(None, "Heading 8"); d.text(h, 0, 72.0, 620.0, 14.0, "Deep heading"); d.para(None, 0, 600.0, "Text."); d.finish()
    };
    "headings-h7-mapped-to-h2" => "H1 followed by an element of type H7 whose RoleMap maps to H2 (no skipped level)", || {
        let mut d = basic(); d.role_map.set("H7", "H2");
        let h = d.elem(None, "H7"); d.text(h, 0, 72.0, 620.0, 14.0, "Second level"); d.para(None, 0, 600.0, "Text."); d.finish()
    };
    "headings-h-and-hn" => "an H element beside numbered headings", || {
        let mut d = basic(); let h = d.elem(None, "H"); d.text(h, 0, 72.0, 620.0, 14.0, "Plain heading"); d.finish()
    };

    // ---- Fonts ----
    "font-not-embedded" => "text in Helvetica, not embedded", || {
        let mut d = basic();
        let f = d.d.add_object(dictionary! { "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica", "Encoding" => "WinAnsiEncoding" });
        d.resources[0].get_mut(b"Font").unwrap().as_dict_mut().unwrap().set("F2", f);
        let p = d.elem(None, "P"); let mcid = d.mcid(p, 0);
        d.draw(0, &format!("/P <</MCID {mcid}>> BDC BT /F2 12 Tf 72 620 Td {} Tj ET EMC", pdf_str("Helvetica text.")));
        d.finish()
    };

    // ---- Links ----
    "link-ok" => "a Link element holding its text and annotation (OBJR), with Contents", || {
        let mut d = basic(); let p = d.elem(None, "P"); let l = d.elem(Some(p), "Link");
        d.text(l, 0, 72.0, 600.0, 12.0, "Example link");
        d.annot(0, dictionary! { "Subtype" => "Link", "Rect" => rect([72.0, 598.0, 250.0, 614.0]), "Contents" => text_string("Example link"),
            "Border" => vec![0.into(), 0.into(), 0.into()], "A" => dictionary! { "S" => "URI", "URI" => text_string("https://example.com/") } }, Some(l));
        d.finish()
    };
    "link-no-contents" => "a tagged link annotation without Contents", || {
        let mut d = basic(); let p = d.elem(None, "P"); let l = d.elem(Some(p), "Link");
        d.text(l, 0, 72.0, 600.0, 12.0, "Example link");
        d.annot(0, dictionary! { "Subtype" => "Link", "Rect" => rect([72.0, 598.0, 250.0, 614.0]),
            "Border" => vec![0.into(), 0.into(), 0.into()], "A" => dictionary! { "S" => "URI", "URI" => text_string("https://example.com/") } }, Some(l));
        d.finish()
    };
    "link-not-tagged" => "a link annotation not in the structure tree", || {
        let mut d = basic(); let p = d.para(None, 0, 600.0, "Example link");
        let _ = p;
        d.annot(0, dictionary! { "Subtype" => "Link", "Rect" => rect([72.0, 598.0, 250.0, 614.0]), "Contents" => text_string("Example link"),
            "Border" => vec![0.into(), 0.into(), 0.into()], "A" => dictionary! { "S" => "URI", "URI" => text_string("https://example.com/") } }, None);
        d.finish()
    };

}

/// After removing pages, a group can still open its children even if its own target is gone.
fn bookmark_destinations() -> Vec<u8> {
    let mut d = basic();
    d.meta.outline = None;
    let outlines = d.d.new_object_id();
    let group = d.d.new_object_id();
    let lost = vec![Object::Null, name("Fit")];
    let page = vec![d.pages[0].into(), name("Fit")];
    let action =
        d.d.add_object(dictionary! { "S" => "GoTo", "D" => lost.clone() });
    let title = d.d.add_object(text_string("Appendix"));
    let items = [
        dictionary! { "Title" => title, "A" => action },
        dictionary! { "Title" => text_string("Contents"), "Dest" => page.clone() },
        dictionary! { "Title" => title, "Dest" => text_string("removed") },
        dictionary! { "Title" => text_string(&"Z".repeat(120)), "Dest" => Object::Array(vec![]) },
        dictionary! { "Title" => text_string("   "), "A" => action },
        dictionary! { "Title" => text_string("Separator") },
        dictionary! { "Title" => text_string("Heading"), "SE" => d.document_elem, "A" => action },
        dictionary! { "Title" => text_string("Other file"), "A" => dictionary! {
            "S" => "GoToR", "F" => text_string("other.pdf"), "D" => text_string("external")
        }},
        dictionary! { "Title" => text_string("Alternative"), "A" => dictionary! {
            "S" => "GoTo", "D" => lost.clone(), "Next" => dictionary! { "S" => "GoTo", "D" => page }
        }},
    ];
    let ids: Vec<_> = items.iter().map(|_| d.d.new_object_id()).collect();
    for (i, mut item) in items.into_iter().enumerate() {
        item.set("Parent", group);
        if i > 0 {
            item.set("Prev", ids[i - 1]);
        }
        if let Some(&next) = ids.get(i + 1) {
            item.set("Next", next);
        }
        d.d.objects.insert(ids[i], item.into());
    }
    let count = ids.len() as i64;
    let parent = dictionary! {
        "Parent" => outlines, "Title" => text_string("Group"), "Dest" => lost,
        "First" => ids[0], "Last" => ids[ids.len() - 1], "Count" => count,
    };
    d.d.objects.insert(group, parent.into());
    let root = dictionary! {
        "Type" => "Outlines", "First" => group, "Last" => group, "Count" => count + 1,
    };
    d.d.objects.insert(outlines, root.into());
    d.catalog_extra.set("Outlines", outlines);
    d.finish()
}

fixtures! { document;
    "doc-title-autogenerated" => "a Word title with the program name before the source file name", || {
        let mut d = basic(); let t = "Microsoft Word - fixture.docx"; d.meta.title = Some(t.into()); d.meta.xmp_title = Some(t.into()); d.finish()
    };
    "doc-title-placeholder" => "the default presentation title in XMP takes precedence over a descriptive Info title", || {
        let mut d = basic(); d.meta.xmp_title = Some("PowerPoint Presentation".into()); d.meta.title = Some("Spring concert".into()); d.finish()
    };
    "doc-no-metadata" => "no XMP metadata stream", || { let mut d = basic(); d.meta.xmp_raw = Some(None); d.finish() };
    "doc-metadata-not-xml" => "the XMP metadata stream is not XML", || { let mut d = basic(); d.meta.xmp_raw = Some(Some("this is not <xml".into())); d.finish() };
    "doc-metadata-flate-invalid" => "XMP metadata stream declaring /FlateDecode while containing uncompressed XML (ISO 32000-1, 7.3.8.2)", || {
        let mut d = basic();
        d.patches.push(Box::new(|doc| {
            let catalog = doc.trailer.get(b"Root").unwrap().as_reference().unwrap();
            let metadata = doc.get_dictionary(catalog).unwrap().get(b"Metadata").unwrap().as_reference().unwrap();
            doc.get_object_mut(metadata).unwrap().as_stream_mut().unwrap().dict.set("Filter", name("FlateDecode"));
        }));
        d.finish()
    };
    "doc-info-date-invalid" => "Info /CreationDate with an invalid month (13) while /ModDate is omitted", || {
        let mut d = basic(); d.info_extra.set("CreationDate", text_string("D:20241332990000")); d.finish()
    };
    "doc-xmp-date-invalid" => "XMP xmp:CreateDate that is not a valid date", || {
        let mut d = basic();
        let x = super::builder::xmp(Some("ADA fixture"), Some(1)).replace("<pdfuaid:part>", "<xmp:CreateDate xmlns:xmp=\"http://ns.adobe.com/xap/1.0/\">yesterday</xmp:CreateDate><pdfuaid:part>");
        d.meta.xmp_raw = Some(Some(x)); d.finish()
    };
    "doc-oc-config-no-name" => "optional content whose default configuration has no /Name", || {
        let mut d = basic(); let ocg = d.d.add_object(dictionary! { "Type" => "OCG", "Name" => text_string("Layer") });
        d.catalog_extra.set("OCProperties", dictionary! { "OCGs" => vec![ocg.into()], "D" => dictionary! { "Order" => vec![ocg.into()] } });
        d.finish()
    };
    "doc-oc-config-as" => "optional content configuration with an /AS entry", || {
        let mut d = basic(); let ocg = d.d.add_object(dictionary! { "Type" => "OCG", "Name" => text_string("Layer") });
        d.catalog_extra.set("OCProperties", dictionary! { "OCGs" => vec![ocg.into()], "D" => dictionary! { "Name" => text_string("Default"), "Order" => vec![ocg.into()],
            "AS" => vec![Object::Dictionary(dictionary! { "Event" => "View", "Category" => vec![name("View")], "OCGs" => vec![ocg.into()] })] } });
        d.finish()
    };
    "doc-embedded-file-names-empty" => "an embedded file whose file specification has an empty /F and /UF", || {
        let mut d = basic(); let ef = d.d.add_object(lopdf::Stream::new(dictionary! { "Type" => "EmbeddedFile" }, b"hello".to_vec()));
        let fs = d.d.add_object(dictionary! { "Type" => "Filespec", "F" => text_string(""), "UF" => text_string(""), "EF" => dictionary! { "F" => ef } });
        d.catalog_extra.set("Names", dictionary! { "EmbeddedFiles" => dictionary! { "Names" => vec![text_string("hello"), fs.into()] } }); d.finish()
    };
    "doc-structure-tree-missing" => "marked as tagged, but the catalog has no structure tree", || {
        let mut d = basic();
        d.patches.push(Box::new(|doc| {
            let root = doc.trailer.get(b"Root").unwrap().as_reference().unwrap();
            doc.get_dictionary_mut(root).unwrap().remove(b"StructTreeRoot");
        }));
        d.finish()
    };
    "doc-pdfua-amd-prefix" => "a PDF/UA amendment property written with another prefix for the PDF/UA namespace", || {
        let mut d = basic();
        let x = super::builder::xmp(Some("ADA fixture"), Some(1)).replace("</pdfuaid:part>", "</pdfuaid:part><ua:amd xmlns:ua=\"http://www.aiim.org/pdfua/ns/id/\">2014</ua:amd>");
        d.meta.xmp_raw = Some(Some(x)); d.finish()
    };
    "annot-media-clip-ok" => "a Screen annotation whose media clip has a content type and alternate text", || media_clip(Some("video/mp4"), Some(&["en-US", "A short film"]));
    "annot-media-clip-bare" => "a Screen annotation whose media clip has neither a content type nor alternate text", || media_clip(None, None);
    "annot-media-clip-type-empty" => "a Screen annotation whose media clip has an empty content type, which 7.18.6.2 does not forbid", || media_clip(Some(""), Some(&["en-US", "A short film"]));
    "annot-media-clip-alt-empty" => "a Screen annotation whose media clip has only empty alternate texts", || media_clip(Some("video/mp4"), Some(&["", ""]));
    "doc-embedded-file-no-uf" => "an embedded file whose file specification has /F but no /UF", || {
        let mut d = basic(); let ef = d.d.add_object(lopdf::Stream::new(dictionary! { "Type" => "EmbeddedFile" }, b"hello".to_vec()));
        let fs = d.d.add_object(dictionary! { "Type" => "Filespec", "F" => text_string("hello.txt"), "EF" => dictionary! { "F" => ef } });
        d.catalog_extra.set("Names", dictionary! { "EmbeddedFiles" => dictionary! { "Names" => vec![text_string("hello.txt"), fs.into()] } });
        d.finish()
    };
    "doc-embedded-file-type-string" => "an embedded file whose file specification's /Type is the string (Filespec)", || {
        let mut d = basic(); let ef = d.d.add_object(lopdf::Stream::new(dictionary! { "Type" => "EmbeddedFile" }, b"hello".to_vec()));
        let fs = d.d.add_object(dictionary! { "Type" => text_string("Filespec"), "F" => text_string("hello.txt"), "UF" => text_string("hello.txt"), "EF" => dictionary! { "F" => ef } });
        d.catalog_extra.set("Names", dictionary! { "EmbeddedFiles" => dictionary! { "Names" => vec![text_string("hello.txt"), fs.into()] } });
        d.finish()
    };
    "doc-type-boolean-in-form-resources" => "a property list whose /Type is boolean true inside a Form XObject's resources (ISO 32000-1, 7.3.7)", || {
        let mut d = basic();
        let properties = d.d.add_object(dictionary! { "Type" => true, "Subtype" => true });
        let form = d.d.add_object(lopdf::Stream::new(dictionary! { "Type" => "XObject", "Subtype" => "Form", "BBox" => vec![0.into(), 0.into(), 100.into(), 100.into()],
            "Resources" => dictionary! { "Properties" => dictionary! { "MC0" => properties } } }, b"0 0 m 10 10 l S".to_vec()));
        let res = &mut d.resources[0];
        if !res.has(b"XObject") { res.set("XObject", lopdf::Dictionary::new()); }
        res.get_mut(b"XObject").unwrap().as_dict_mut().unwrap().set("Fm0", form);
        d.draw(0, "/Artifact BMC /Fm0 Do EMC");
        d.finish()
    };
    "doc-embedded-file-no-uf-in-form" => "an embedded file specification with /F and no /UF referenced via a Form XObject's /AF entry (ISO 14289-1, 7.11)", || {
        let mut d = basic(); let ef = d.d.add_object(lopdf::Stream::new(dictionary! { "Type" => "EmbeddedFile" }, b"hello".to_vec()));
        let fs = d.d.add_object(dictionary! { "Type" => "Filespec", "F" => text_string("hello.txt"), "AFRelationship" => "Data", "EF" => dictionary! { "F" => ef } });
        let form = d.d.add_object(lopdf::Stream::new(dictionary! { "Type" => "XObject", "Subtype" => "Form", "BBox" => vec![0.into(), 0.into(), 100.into(), 100.into()],
            "AF" => vec![fs.into()] }, b"0 0 m 10 10 l S".to_vec()));
        let res = &mut d.resources[0];
        if !res.has(b"XObject") { res.set("XObject", lopdf::Dictionary::new()); }
        res.get_mut(b"XObject").unwrap().as_dict_mut().unwrap().set("Fm0", form);
        d.draw(0, "/Artifact BMC /Fm0 Do EMC");
        d.finish()
    };
    "doc-lang-invalid" => "catalog /Lang that is not a language tag (en_US!)", || { let mut d = basic(); d.meta.lang = Some("en_US!".into()); d.finish() };
    "content-actualtext-paths-no-lang" => "no /Lang anywhere; marked-content sequences with /ActualText on a path alone, text alone, and a path beside text", || {
        let mut d = basic(); d.meta.lang = None;
        let f = d.elem(None, "Figure"); let m0 = d.mcid(f, 0);
        let p = d.elem(None, "P"); let m1 = d.mcid(p, 0);
        let q = d.elem(None, "P"); let m2 = d.mcid(q, 0);
        d.draw(0, &format!("/Figure <</MCID {m0} /ActualText ( )>> BDC 0 0 1 rg 72 600 40 20 re f EMC"));
        d.draw(0, &format!("/P <</MCID {m1} /ActualText (Words)>> BDC BT /F1 12 Tf 72 560 Td (Words) Tj ET EMC"));
        d.draw(0, &format!("/P <</MCID {m2} /ActualText (More)>> BDC 0 0 1 rg 200 520 40 20 re f BT /F1 12 Tf 72 520 Td (More) Tj ET EMC"));
        d.finish()
    };
    "content-actualtext-images-no-lang" => "no /Lang anywhere; marked-content sequences with /ActualText or /Alt: an image alone, a path alone with /Alt, a path beside an image", || {
        let mut d = basic(); d.meta.lang = None;
        let im = d.image(0, 2, 2, [40, 90, 160]);
        let f = d.elem(None, "Figure"); let m0 = d.mcid(f, 0);
        let g = d.elem(None, "Figure"); let m1 = d.mcid(g, 0);
        let h = d.elem(None, "Figure"); let m2 = d.mcid(h, 0);
        d.draw(0, &format!("/Figure <</MCID {m0} /ActualText (Image)>> BDC q 100 0 0 100 72 600 cm /{im} Do Q EMC"));
        d.draw(0, &format!("/Figure <</MCID {m1} /Alt (Path)>> BDC 0 0 1 rg 72 560 40 20 re f EMC"));
        d.draw(0, &format!("/Figure <</MCID {m2} /ActualText (Shape)>> BDC 0 0 1 rg 200 520 40 20 re f q 50 0 0 50 300 500 cm /{im} Do Q EMC"));
        d.finish()
    };
    "content-actualtext-shading-no-lang" => "no /Lang anywhere; marked-content sequences with /ActualText: a clipped shading (sh) alone, and a shading beside text", || {
        let mut d = basic(); d.meta.lang = None;
        let shading = dictionary! { "ShadingType" => 2, "ColorSpace" => "DeviceRGB", "Coords" => vec![72.into(), 0.into(), 172.into(), 0.into()],
            "Function" => dictionary! { "FunctionType" => 2, "Domain" => vec![0.into(), 1.into()], "C0" => vec![0.into(), 0.into(), 1.into()], "C1" => vec![1.into(), 1.into(), 1.into()], "N" => 1 } };
        d.resources[0].set("Shading", dictionary! { "Sh0" => shading });
        let f = d.elem(None, "Figure"); let m0 = d.mcid(f, 0);
        let p = d.elem(None, "P"); let m1 = d.mcid(p, 0);
        d.draw(0, &format!("/Figure <</MCID {m0} /ActualText (Shade)>> BDC q 72 600 100 50 re W n /Sh0 sh Q EMC"));
        d.draw(0, &format!("/P <</MCID {m1} /ActualText (Words)>> BDC q 300 500 100 50 re W n /Sh0 sh Q BT /F1 12 Tf 72 520 Td (Words) Tj ET EMC"));
        d.finish()
    };
    "doc-no-lang-texts" => "no /Lang anywhere, with alternate, actual and expansion texts, a link's Contents, a field's TU", || {
        texts_with_language(None).finish()
    };
    "doc-lang-on-parts" => "no /Lang in the catalog; paragraphs, and Span marked-content sequences in artifacts, each with another /Lang: some name a language, some do not", || {
        let mut d = Doc::new(); d.meta.lang = None; d.meta.outline = None;
        for (i, lang) in LANGUAGE_VALUES.iter().enumerate() {
            let y = 740.0 - 24.0 * i as f32;
            let e = d.elem(None, "P"); d.set(e, "Lang", text_string(lang));
            d.text(e, 0, 72.0, y, 10.0, "Paragraph");
            let lang = super::builder::pdf_str(lang);
            d.draw(0, &format!("/Artifact BMC /Span <</Lang {lang}>> BDC BT /F1 10 Tf 300 {y} Td (Sequence) Tj ET EMC EMC"));
        }
        d.finish()
    };
    "doc-lang-other-script" => "an English document with Russian and Japanese texts: without a language of their own, with one, and too short for a text; mathematical letters", || {
        texts_in_scripts(&[
            (None, "мама читает книгу"),
            (Some("ru"), "мама читает книгу"),
            (Some("ru-Latn"), "мама читает книгу"),
            (Some("ru-Latn"), "mama chitaet knigu"),
            (Some("sr"), "мама читает книгу"),
            (Some("sr"), "mama chitaet knigu"),
            (None, "Антон Чехов, 1860"),
            (Some("ru"), "This line is a whole sentence, and it is in English."),
            (Some("ru"), "https://example.org/a/long/address/with/words"),
            (None, "а б в г д е ж з и к л м н о п р с т"),
            (None, "α + β = γ, 2μ"),
            (None, "吾輩は猫である。名前はまだ無い。"),
            (Some("ja"), "吾輩は猫である。名前はまだ無い。"),
            (None, "東京大学 (Tokyo)"),
        ])
        .finish()
    };
    "doc-lang-other-words" => "an English document with a French text, a German one, and one that is two short paragraphs: without a language of their own, and with one; an English text marked as German; Spanish names and the title of a French song", || {
        texts_in_scripts(&[
            (None, "The water is in the well and not on the street."),
            (None, "L’eau de la ville est dans le puits et sur la place."),
            (None, "Das Wasser ist in dem Brunnen und nicht auf der Straße."),
            (Some("fr"), "L’eau de la ville est dans le puits et sur la place."),
            (Some("de"), "The water is in the well and not on the street."),
            (None, "L'eau est dans le puits."),
            (None, "Le puits est sur la place."),
            (Some("en-GB"), "The song is called Non, je ne regrette rien."),
            (Some("en-GB"), "María de la Cruz, Juan de los Santos, Ana de la Vega"),
            (Some("eu"), "The water is in the well and not on the street."),
        ])
        .finish()
    };
    "doc-lang-actual-text" => "an English document whose /ActualText entries hold Latin prose across two Span elements, French prose on a marked-content Span, and Cyrillic text over ASCII glyphs", || {
        let mut d = basic();
        // 1. Latin prose across two Span elements with /ActualText.
        let p1 = d.elem(None, "P");
        let s1 = d.elem(Some(p1), "Span");
        d.set(s1, "ActualText", text_string("Lorem ipsum dolor sit amet, consectetur adipiscing elit. "));
        d.text(s1, 0, 72.0, 620.0, 12.0, "Line one placeholder.");
        let s2 = d.elem(Some(p1), "Span");
        d.set(s2, "ActualText", text_string("Sed et in non ut sed est ad cum ac vel quis nec per ex."));
        d.text(s2, 0, 72.0, 604.0, 12.0, "Line two placeholder.");
        // 2. French prose via marked-content /ActualText.
        let p2 = d.elem(None, "P");
        let m2 = d.mcid(p2, 0);
        d.draw(
            0,
            &format!("/Span <</MCID {m2} /ActualText (L'eau de la ville est dans le puits et sur la place.)>> BDC BT /F1 12 Tf 72 560 Td (Placeholder line) Tj ET EMC"),
        );
        // 3. Cyrillic text via /ActualText on a Span over ASCII glyphs.
        let p3 = d.elem(None, "P");
        let s3 = d.elem(Some(p3), "Span");
        d.set(s3, "ActualText", text_string("\u{feff}мама читает книгу"));
        d.text(s3, 0, 72.0, 520.0, 12.0, "Placeholder");
        d.finish()
    };
    "doc-lang-actual-text-controls" => "valid look-alikes for /ActualText language checks: French and Russian /ActualText with matching /Lang, English /ActualText replacing Cyrillic glyphs, an inline ligature, and a blank soft hyphen", || {
        let mut d = basic();
        // 1. French /ActualText with matching /Lang "fr".
        let p1 = d.elem(None, "P");
        let s1 = d.elem(Some(p1), "Span");
        d.set(s1, "Lang", text_string("fr"));
        d.set(s1, "ActualText", text_string("L'eau de la ville est dans le puits et sur la place."));
        d.text(s1, 0, 72.0, 620.0, 12.0, "Placeholder line.");
        // 2. Russian Cyrillic /ActualText with matching /Lang "ru".
        let p2 = d.elem(None, "P");
        let s2 = d.elem(Some(p2), "Span");
        d.set(s2, "Lang", text_string("ru"));
        d.set(s2, "ActualText", text_string("\u{feff}мама читает книгу"));
        d.text(s2, 0, 72.0, 590.0, 12.0, "Placeholder");
        // 3. English /ActualText over a placeholder span (raw glyphs must not bleed through).
        let p3 = d.elem(None, "P");
        let s3 = d.elem(Some(p3), "Span");
        d.set(s3, "ActualText", text_string("The water is in the well and not on the street."));
        d.text(s3, 0, 72.0, 560.0, 12.0, "Das Wasser ist in dem Brunnen und nicht auf der Strasse.");
        // 4. Inline ligature /ActualText inside an English sentence plus a soft-hyphen blank.
        let p4 = d.elem(None, "P");
        d.text(p4, 0, 72.0, 530.0, 12.0, "The of");
        let lig = d.elem(Some(p4), "Span");
        d.set(lig, "ActualText", text_string("fi"));
        d.text(lig, 0, 108.0, 530.0, 12.0, "x");
        d.text(p4, 0, 114.0, 530.0, 12.0, "ce is in the town and not on the hill.");
        let hyph = d.elem(Some(p4), "Span");
        d.set(hyph, "ActualText", text_string(" "));
        d.text(hyph, 0, 350.0, 530.0, 12.0, "-");
        d.finish()
    };
    "doc-span-lang-empty" => "a Span with an empty /Lang in an English document", || {
        let mut d = basic(); let p = d.elem(None, "P"); let s = d.elem(Some(p), "Span"); d.set(s, "Lang", text_string(""));
        d.text(s, 0, 72.0, 620.0, 12.0, "Text in no language."); d.finish()
    };
    "doc-moddate-no-prefix" => "Info /ModDate without the D: prefix", || {
        let mut d = basic(); d.info_extra.set("ModDate", text_string("20170104165134-05'00'")); d.finish()
    };
    "doc-dates-wrong" => "an Info /ModDate without the D: prefix and an XMP xmp:ModifyDate without the colon in its time zone", || {
        let mut d = basic(); d.info_extra.set("ModDate", text_string("20250115022357+01'00'"));
        let x = super::builder::xmp(Some("ADA fixture"), Some(1)).replace("<pdfuaid:part>", "<xmp:ModifyDate xmlns:xmp=\"http://ns.adobe.com/xap/1.0/\">2025-01-15T02:23:57+0100</xmp:ModifyDate><pdfuaid:part>");
        d.meta.xmp_raw = Some(Some(x)); d.finish()
    };
    "doc-text-utf8" => "text strings in UTF-8 with its byte order mark (ISO 32000-2, 7.9.2.2): the language of the document, the date of its last change and the alternate text of a figure", || {
        let mut d = basic(); d.meta.lang = Some("\u{feff}en-US".into());
        d.info_extra.set("ModDate", text_string("\u{feff}D:20250115022357+01'00'"));
        d.figure(None, 0, 72.0, 450.0, Some("\u{feff}A blue square – carré bleu")); d.finish()
    };
    "doc-text-utf8-empty" => "a Figure whose /Alt holds the byte order mark of UTF-8 and nothing else", || { let mut d = basic(); d.figure(None, 0, 72.0, 450.0, Some("\u{feff}")); d.finish() };
    "doc-moddate-empty" => "an empty Info /ModDate", || { let mut d = basic(); d.info_extra.set("ModDate", text_string("")); d.finish() };
    "doc-xmp-modifydate-invalid" => "XMP xmp:ModifyDate with a day of 266 and a minute of 31703", || {
        let mut d = basic();
        let x = super::builder::xmp(Some("ADA fixture"), Some(1)).replace("<pdfuaid:part>", "<xmp:ModifyDate xmlns:xmp=\"http://ns.adobe.com/xap/1.0/\">0000-00-266T04:00:31703-36054:46</xmp:ModifyDate><pdfuaid:part>");
        d.meta.xmp_raw = Some(Some(x)); d.finish()
    };
    "doc-title-file-name" => "title is a file name (report.docx) in Info and XMP", || {
        let mut d = basic(); d.meta.title = Some("report.docx".into()); d.meta.xmp_title = Some("report.docx".into()); d.finish()
    };
    "doc-title-path" => "title is a Windows path in Info and XMP", || {
        let mut d = basic(); let t = "C:\\Users\\fixture\\report.docx"; d.meta.title = Some(t.into()); d.meta.xmp_title = Some(t.into()); d.finish()
    };
    "doc-bookmark-destinations" => "a group with three titled bookmarks that point to a missing page, an unknown name or an empty destination", bookmark_destinations;
    "doc-no-outline" => "headings and no outline (bookmarks) in a document of one page, which needs none", || { let mut d = basic(); d.meta.outline = None; d.finish() };
    "doc-no-outline-two-pages" => "headings and no outline (bookmarks) in a document of two pages", || {
        let mut d = basic(); d.meta.outline = None;
        let next = d.add_page(); let heading = d.elem(None, "H2"); d.text(heading, next, 72.0, 690.0, 16.0, "The next page");
        d.finish()
    };
    "doc-lang-private-use" => "catalog /Lang x-fixture (a private use tag)", || { let mut d = basic(); d.meta.lang = Some("x-fixture".into()); d.finish() };
    "doc-lang-iana" => "catalog /Lang i-klingon (an IANA registration)", || { let mut d = basic(); d.meta.lang = Some("i-klingon".into()); d.finish() };
    "doc-lang-primary-unknown" => "catalog /Lang abcde (a primary subtag of five letters)", || { let mut d = basic(); d.meta.lang = Some("abcde".into()); d.finish() };
    "doc-encrypted-no-access" => "encrypted (RC4 128, revision 3, empty user password) allowing printing only, not accessibility", || {
        let mut d = basic(); d.encrypt = Some(lopdf::Permissions::PRINTABLE); d.finish()
    };
    "doc-encrypted-accessible" => "encrypted (RC4 128, revision 3, empty user password) allowing printing and accessibility", || {
        let mut d = basic(); d.encrypt = Some(lopdf::Permissions::PRINTABLE | lopdf::Permissions::COPYABLE_FOR_ACCESSIBILITY); d.finish()
    };
}

fixtures! { structure;
    "struct-no-parent" => "a paragraph element without /P", || {
        let mut d = basic(); let p = d.para(None, 0, 620.0, "Orphan paragraph."); d.elems.get_mut(&p).unwrap().remove(b"P"); d.finish()
    };
    "struct-wrong-parent" => "a paragraph whose /P names the heading instead of the Document element", || {
        let mut d = basic(); let h = d.kids[&d.document_elem][0].as_reference().unwrap();
        let p = d.para(None, 0, 620.0, "Misparented paragraph."); d.set(p, "P", h); d.finish()
    };
    "struct-no-parent-link" => "a Link element without /P around a link annotation", || {
        let mut d = basic(); let l = link(&mut d, 620.0, "Example site", Some("Example site")); d.elems.get_mut(&l).unwrap().remove(b"P"); d.finish()
    };
    "struct-wrong-parent-lang" => "a paragraph in a Div with /Lang, whose /P names a heading without it, in a document without a default language", || {
        let mut d = Doc::new(); d.meta.lang = None;
        let h = d.elem(None, "H1"); d.set(h, "Lang", text_string("en")); d.text(h, 0, 72.0, 700.0, 24.0, "Heading");
        let other = d.elem(None, "P"); d.text(other, 0, 72.0, 660.0, 12.0, "Text without a language.");
        let div = d.elem(None, "Div"); d.set(div, "Lang", text_string("en"));
        let p = d.para(Some(div), 0, 620.0, "Misparented paragraph."); d.set(p, "P", other); d.finish()
    };
    "struct-p-with-alt" => "a paragraph with alternate text", || {
        let mut d = basic(); let p = d.para(None, 0, 620.0, "Paragraph with Alt."); d.set(p, "Alt", text_string("Alternate text")); d.finish()
    };
    "struct-nonstandard-unmapped" => "an element of type Custom without a RoleMap entry", || {
        let mut d = basic(); let c = d.elem(None, "Custom"); d.text(c, 0, 72.0, 620.0, 12.0, "Custom element."); d.finish()
    };
    "struct-nonstandard-mapped" => "an element of type Custom mapped to P", || {
        let mut d = basic(); d.role_map.set("Custom", "P"); let c = d.elem(None, "Custom"); d.text(c, 0, 72.0, 620.0, 12.0, "Custom element."); d.finish()
    };
    "struct-standard-to-itself" => "the RoleMap maps the standard type P to P", || {
        let mut d = basic(); d.role_map.set("P", "P"); d.finish()
    };
    "struct-standard-remapped" => "the RoleMap maps the standard type P to Span", || {
        let mut d = basic(); d.role_map.set("P", "Span"); d.finish()
    };
    "struct-note-mapped" => "a Note without an ID, and a RoleMap that maps the standard type Note to P (ISO 32000-1, 14.7.3)", || {
        let mut d = basic(); d.role_map.set("Note", "P");
        let note = d.elem(None, "Note"); d.text(note, 0, 72.0, 620.0, 12.0, "A paragraph with the name of a note."); d.finish()
    };
    "heading-text-long" => "a level-2 heading that holds a paragraph of 260 characters", || {
        let mut d = basic();
        let heading = d.elem(None, "H2");
        for i in 0..5 { d.text(heading, 0, 72.0, 620.0 - 16.0 * i as f32, 12.0, "This sentence is one line of a whole paragraph text. "); }
        d.finish()
    };
    "heading-text-split" => "a heading of two lines that is tagged as two level-2 headings", || {
        let mut d = basic();
        for (text, y) in [("A heading that goes on ", 620.0), ("in the next line", 604.0)] { let heading = d.elem(None, "H2"); d.text(heading, 0, 72.0, y, 14.0, text); }
        d.para(None, 0, 580.0, "Text of the section."); d.finish()
    };
    "heading-text-ok" => "a level-2 heading of three lines and 150 characters, and headings that follow each other: with a gap, in another size, with a number, at another level, after a paragraph", || {
        let mut d = basic();
        let heading = d.elem(None, "H2");
        for i in 0..3 { d.text(heading, 0, 72.0, 640.0 - 16.0 * i as f32, 14.0, "A line of a heading that needs several lines here "); }
        for (tag, text, y, size) in [("H2", "After a gap", 570.0, 14.0), ("H2", "Smaller", 555.0, 9.0), ("H2", "2 With a number", 540.0, 9.0), ("H3", "Deeper", 527.0, 9.0), ("P", "Text", 515.0, 9.0), ("H3", "After text", 503.0, 9.0)] {
            let e = d.elem(None, tag); d.text(e, 0, 72.0, y, size, text);
        }
        d.finish()
    };
    "heading-text-in-paragraph" => "three titles in the same font and size, of which one is a paragraph and two are level-2 headings, and a title in the size of the level-1 heading that is a paragraph", || {
        let mut d = basic();
        for (tag, text, y, size) in [("H2", "First part", 620.0, 16.0), ("P", "Second part", 580.0, 16.0), ("H2", "Third part", 540.0, 16.0), ("P", "Another title", 480.0, 24.0)] {
            let e = d.elem(None, tag); d.text(e, 0, 72.0, y, size, text); d.para(None, 0, y - 20.0, "This is the text of a part.");
        }
        d.finish()
    };
    "heading-text-link-covered" => "a standalone large paragraph fully covered by a Link annotation stays quiet for heading-text/in-paragraph while partially linked and unlinked large paragraphs of the same heading style are still flagged", || {
        let mut d = basic();
        let h = d.elem(None, "H2");
        d.text(h, 0, 72.0, 660.0, 16.0, "First part");
        d.para(None, 0, 640.0, "This is the text of the first part.");
        let linked = d.elem(None, "P");
        d.text(linked, 0, 72.0, 590.0, 16.0, "Visit our portal");
        d.annot(0, dictionary! {
            "Subtype" => "Link",
            "Rect" => rect([70.0, 586.0, 220.0, 610.0]),
            "Contents" => text_string("Visit our portal"),
            "Border" => vec![0.into(), 0.into(), 0.into()],
            "A" => dictionary! { "S" => "URI", "URI" => text_string("https://example.org/portal") }
        }, None);
        let partial = d.elem(None, "P");
        d.text(partial, 0, 72.0, 540.0, 16.0, "Public Notice and Guidance");
        d.annot(0, dictionary! {
            "Subtype" => "Link",
            "Rect" => rect([72.0, 536.0, 118.0, 560.0]),
            "Contents" => text_string("Public"),
            "Border" => vec![0.into(), 0.into(), 0.into()],
            "A" => dictionary! { "S" => "URI", "URI" => text_string("https://example.org/notice") }
        }, None);
        let plain = d.elem(None, "P");
        d.text(plain, 0, 72.0, 490.0, 16.0, "Regional Water Outlook");
        d.finish()
    };
    "heading-text-not-in-paragraph" => "a paragraph in the size of the only level-3 heading before it, and after two level-2 headings: paragraphs that are larger, partly smaller, a number, and long, and a caption, in the size of the headings", || {
        let mut d = basic();
        let line = |d: &mut Doc, parent, tag: &str, text: &str, y, size| { let e = d.elem(parent, tag); d.text(e, 0, 72.0, y, size, text); e };
        line(&mut d, None, "P", "Before", 640.0, 20.0); line(&mut d, None, "H2", "First part", 616.0, 16.0); line(&mut d, None, "H3", "Deeper", 592.0, 20.0); line(&mut d, None, "H2", "Second part", 568.0, 16.0);
        line(&mut d, None, "P", "Larger text", 544.0, 18.0);
        let mixed = line(&mut d, None, "P", "Large and ", 520.0, 16.0); d.text(mixed, 0, 172.0, 520.0, 12.0, "small");
        line(&mut d, None, "P", "12,345", 496.0, 16.0);
        let long = line(&mut d, None, "P", "This is an opening paragraph in large type ", 472.0, 16.0);
        for i in 1..4 { d.text(long, 0, 72.0, 472.0 - 18.0 * i as f32, 16.0, "that goes on for a couple of lines of text "); }
        let figure = d.elem(None, "Sect"); let caption = d.elem(Some(figure), "Caption"); line(&mut d, Some(caption), "P", "The caption", 390.0, 16.0);
        for i in 0..8 { d.para(None, 0, 370.0 - 14.0 * i as f32, "This is a line of the text that most of this page consists of."); }
        d.finish()
    };
    "heading-text-title-in-paragraph" => "a title in two paragraphs that are larger than all headings after them", || headings::titled("P", 26.0);
    "heading-text-title-ok" => "a title whose type is Book Title and mapped to P, and a paragraph before the headings that is hardly larger than they are", || headings::titled("Book Title", 21.0);
    "heading-text-bold-in-paragraph" => "headings in bold letters of the size of the text, of which one is a paragraph; and bold paragraphs that are no headings: a label, a name, a date and a line without a text", headings::bold_like_others;
    "heading-text-bold-unlike-others" => "two large headings, and two bold paragraphs that start a part as well: one above a paragraph, and one with a number; and bold paragraphs that are no headings: a label, a sign, a reference, a line of a title page and the terms of a glossary", headings::bold_unlike_others;
    "heading-text-blank-heading" => "a heading element with a blank as its text, and a bold paragraph that is a heading", headings::blank_heading;
    "heading-text-untagged" => "no heading, but a title in large letters and headings in bold ones: a paragraph, a list with one item, and an element that also has the text of its part; and a large one above a table", headings::untagged;
    "heading-text-list-unheaded" => "no heading, with a bold single-item list directly above a table and one with a trailing empty list item", headings::list_headings_unheaded;
    "heading-text-list-headed" => "a document with a level-1 heading and two single-item bold list headings above multi-line paragraphs, one with a trailing empty list item", headings::list_headings_in_headed;
    "heading-text-list-controls" => "look-alike lists and table caption that are not list headings: bulleted, URL, colon label, sentence, two-item list, nested list, short follower, and bold paragraph above a table", headings::list_headings_controls;
    "heading-text-list-sections" => "no heading, with bold numbered section headings tagged as multi-item list items wrapping nested sub-section lists, including a regular-weight prefix separated by a tab gap and a child without a space after its dot", headings::list_nested_sections;
    "heading-text-list-sections-controls" => "valid nested lists that are not section headings: unstyled numbered parent, mismatched child stem, colon lead-in, sentence ending in a period, and bulleted list", headings::list_nested_sections_controls;
    "heading-text-table-title" => "an unheaded document whose body sits inside a Table, leaving a larger bold title paragraph outside the table", headings::table_title;
    "heading-text-banner-in-part" => "a single Part with a right-aligned bold header above a left-aligned heading, and a full-width paragraph separated by a vertical gap before a bold heading", headings::banner_and_gap_in_part;
    "heading-text-layout-controls" => "two-column untagged table headers above one-line cells and a bold sentence start wrapping naturally inside one paragraph", headings::layout_controls;
    "heading-text-side-columns" => "side-by-side column headings tagged before both column bodies and a bold heading with a short parenthetical badge on the same line", headings::side_columns;
    "heading-text-side-controls" => "valid look-alikes for side-column and badged headings: key-value row, two-column one-line entries, column-bottom bold line above a full-width footer, and plain side note", headings::side_controls;
    "heading-text-above-table" => "a headed document with larger untagged section headings directly above multi-row tables", headings::above_table;
    "heading-text-above-table-controls" => "valid look-alikes above tables in a headed document: out-of-table column header row, single-row callout table, numbered table caption, same-size bold label, and repeated banner", headings::above_table_controls;
    "heading-text-chapter-banner" => "a headed document with a large bold untagged chapter banner on an interior page separated from normal body prose by bold callouts", headings::chapter_banner;
    "heading-text-chapter-banner-controls" => "valid interior-page display text look-alikes: page with tagged heading, currency statistic and pull quote, repeated three-page banner, bottom-half callout, and side-by-side display cards", headings::chapter_banner_controls;
    "heading-text-out-of-order" => "an unheaded form where a bold section title sits visually above its body paragraph but is tagged after it", headings::out_of_order;
    "heading-text-out-of-order-controls" => "valid look-alikes in an unheaded document: colon-terminated bold label, horizontally disjoint column label, and single-word bold label tagged after prose", headings::out_of_order_controls;
    "heading-text-underlined" => "a standalone regular-weight underlined subsection heading directly above a multi-line body paragraph", headings::underlined;
    "heading-text-underlined-controls" => "valid underlined look-alikes: underlined Link element, underlined URL, full-width horizontal divider rule, underlined label above one short line, and underlined line above underlined prose", headings::underlined_controls;
    "heading-text-shaded-banner" => "an unheaded form where a centered two-line bold section heading sits inside a wide gray shaded banner directly above left-aligned inline form text", headings::shaded_banner;
    "heading-text-shaded-banner-controls" => "valid look-alikes for shaded-banner headings: white box, unfilled stroked box, multi-column gray header bar, tall shaded panel, and bottom banner without text below", headings::shaded_banner_controls;
    "heading-text-step-period" => "a headed document with a bold period-terminated step heading directly above a matching sub-step body paragraph", headings::step_period;
    "heading-text-sibling-sublist" => "an unheaded document with a bold ALL-CAPS numbered section list item ending in a period immediately before a sibling list of matching sub-sections", headings::sibling_sublist;
    "heading-text-step-period-controls" => "valid look-alikes for period-terminated step headings and sibling lists: sentence without sub-step, mismatched step number, sub-step header, and same-level sibling list", headings::step_period_controls;
    "heading-text-colored" => "a headed document with regular-weight body-sized section headings distinguished by chromatic colour directly above black prose", headings::colored;
    "heading-text-colored-in-text" => "an unheaded document whose page sits in a single unmapped Article holding coloured standalone headings between black paragraphs", headings::colored_in_text;
    "heading-text-colored-controls" => "valid look-alikes for coloured headings: gray text, Link element, URL, uniform-colour callout, smaller caption, and colon-terminated label", headings::colored_controls;
    "heading-text-side-sections" => "an unheaded form with a narrow left-gutter column of bold sequentially numbered Section 1 to Section 3 headings beside multi-line body prose", headings::side_sections;
    "heading-text-side-sections-controls" => "valid look-alikes for left-gutter side section labels: regular-weight labels, tight lookup rows, two-item column, and out-of-order chapter numbers", headings::side_sections_controls;
    "heading-text-font-weight" => "an unheaded document with upright Medium (500) and SemiBold (600) headings above Light (300) body prose and a Bold (700) heading above SemiBold callout prose", headings::font_weight_headings;
    "heading-text-font-weight-controls" => "valid look-alikes for relative font-weight headings: italic Medium prompts and upright Medium above Regular prose", headings::font_weight_controls;
    "heading-text-layout-table" => "an unheaded document whose page-1 document title sits in a 1-cell row of an irregular headerless layout table and whose bold section headings sit above multi-line narrative prose in a single-column headerless layout table", headings::layout_table_headings;
    "heading-text-layout-table-controls" => "valid look-alikes for layout-table headings: a data table with TH headers, a regular two-column headerless table, and bold form prompts above short single-line answers", headings::layout_table_headings_controls;
    "heading-text-layout-table-labelled" => "an unheaded document with a trailing bold-plus-parenthetical section heading in a layout table above a sibling form table and a two-cell bold section-marker heading above indented narrative prose", headings::layout_table_labelled;
    "heading-text-layout-table-labelled-controls" => "valid look-alikes for labelled layout-table headings: colon-terminated parenthetical label, single-row sibling table, non-marker word prefix, and section marker above a short N/A answer", headings::layout_table_labelled_controls;
    "heading-text-masthead-title" => "an unheaded document whose large bold page-1 masthead title sits on the same horizontal band as smaller disjoint agency text in one container element", headings::masthead_title;
    "heading-text-masthead-controls" => "valid look-alikes for masthead title splitting: a drop cap beside body text, a large phrase with a narrow gap to inline text, and a same-size two-column row in one element", headings::masthead_title_controls;
    "heading-text-period-link-title" => "an unheaded document with a period-terminated bold display title at the top of page 1 above multi-line regular prose and a larger bold question heading above a standalone clickable link", headings::period_and_link_headings;
    "heading-text-period-link-controls" => "valid look-alikes for period-terminated display titles and question-above-link headings: a multi-sentence notice, a body-sized bold sentence, a linked question, and a question above a short link", headings::period_and_link_headings_controls;
    "heading-text-section-series" => "an unheaded multi-page document repeating a strictly ascending bold numbered structural section series (Amendment 1 to Amendment 3) above subtitle lines and multi-row tables", headings::section_series;
    "heading-text-section-series-controls" => "valid look-alikes for numbered section series: Table 1 to Table 3 captions, single-page tight Section 1 to Section 3 labels, repeated Chapter 1 banners, and Article 1 to Article 3 rows with same-row peer labels", headings::section_series_controls;
    "heading-text-reordered-line" => "an unheaded document whose page-1 bold display title sits in a single paragraph with out-of-order interlocking marked-content sequences on one horizontal line", headings::reordered_line;
    "heading-text-reordered-line-controls" => "valid look-alikes for reordered single-line coalescing: a four-column bold header row tagged right-to-left across wide gaps, an interlocking bold figure caption, and a period-terminated interlocking bold sentence", headings::reordered_line_controls;
    "heading-text-untagged-body" => "a mixed Part container whose larger bold section heading sits directly above two consecutive lines of untagged regular body prose with only short tagged fragments nearby", headings::untagged_body_in_text;
    "heading-text-untagged-body-controls" => "valid look-alikes for untagged-body heading fallback: same-size bold label above untagged prose, larger heading above artifacted prose, larger heading above a single untagged line, and larger heading above bold untagged lines", headings::untagged_body_in_text_controls;
    "heading-text-column-merged" => "two-column directory whose rows are merged line-by-line into paragraphs across a wide horizontal gap, trapping four bold section headings including a wrapped mid-column heading", headings::column_merged;
    "heading-text-column-merged-controls" => "valid look-alikes for column-merged heading detection: bold top-row column headers without mid-column sections and bold category labels beside numeric column values", headings::column_merged_controls;
    "heading-text-split-more" => "split headings across touching Div-wrapped H1 pieces, inline section numbering prefixes left in preceding paragraphs, and a large heading whose first line sits in a preceding paragraph", headings::split_more;
    "heading-text-split-controls" => "valid look-alikes for split-heading checks: two-column headings, a plain word beside a heading, a mismatched-font prefix, a sentence-ending large paragraph above a heading, and body-sized text above a heading", headings::split_controls;
    "heading-text-split-part-prefix" => "same-line split headings whose left heading holds a standalone section/part designator (Part I-A, Section 2., 1.) separated by a badge/tab gap from the title in a sibling same-level heading", headings::split_part_prefix;
    "heading-text-split-part-controls" => "valid look-alikes for same-line section-prefix split headings: sibling Part I and Part II headers, non-prefix column headers, wide-gap column headings, Part Time beside Schedule, and a unified single heading", headings::split_part_prefix_controls;
    "heading-text-widget-subcaption" => "a small bold hint centered tightly beneath an interactive Widget box above larger body prose stays quiet while a body-sized bold heading beneath a Widget still triggers heading-text/in-paragraph", headings::widget_subcaption;
    "heading-text-split-columns" => "a heading directly above a two-column header row stays quiet while a single-column stacked split heading still triggers heading-text/split", || {
        let mut d = basic();
        let h1 = d.elem(None, "H3");
        d.text(h1, 0, 380.0, 640.0, 9.0, "Enter the Name of Qualified Employer");
        let h2 = d.elem(None, "H3");
        let mcid = d.mcid(h2, 0);
        d.draw(
            0,
            &format!("/H3 <</MCID {mcid}>> BDC\nBT /F1 9 Tf 380 628 Td (Taxpayer A) Tj ET\nBT /F1 9 Tf 480 628 Td (Taxpayer B) Tj ET\nEMC"),
        );
        let s1 = d.elem(None, "H3");
        d.text(s1, 0, 72.0, 540.0, 9.0, "Column B");
        let s2 = d.elem(None, "H3");
        d.text(s2, 0, 72.0, 528.0, 9.0, "Social Security No. of Insured");
        d.finish()
    };
    "heading-text-untagged-other" => "no heading, and lines in large or bold letters that are none: the text of a figure, a term, a source, a date, names, a sentence, a number, a list, and a line above an address", headings::other;
    "heading-text-in-text" => "headings that are in one element with their text: one in a paragraph, and four in a section without other tags", headings::in_text;
    "heading-text-bold-over-labels" => "a form with small field labels and a single paragraph combining a centered bold heading with regular-weight multi-line instructions", headings::bold_over_labels;
    "heading-text-bold-over-labels-controls" => "valid look-alikes when small labels lower the usual text size: a tagged heading, wrapped bold first-line prose, and mid-paragraph bold text", headings::bold_over_labels_controls;
    "heading-text-not-in-text" => "bold lines in an element that are no headings: the start of a sentence, its end, a name with its address, a label, the first row of a table without tags, and the first words of an item", headings::not_in_text;
    "heading-text-faq-checkbox-controls" => "a long numbered FAQ heading with a clarifying example among sibling question headings, and a bold print-form checkbox option label above an explanation in the same paragraph", headings::faq_and_checkbox_controls;
    "heading-text-faq-checkbox-positive" => "an overlong numbered heading with a question among non-question siblings and a bold in-text heading beside a tiny filled square bullet", headings::faq_and_checkbox_positive;
    "heading-text-legend-closing" => "a symbol legend H1 (* = required) and a closing body-sized plain-sentence H1 with no content below it both trigger heading-text/paragraph", || {
        let mut d = Doc::new();
        let bold = text_contrast::named_font(&mut d, "PaveBox-Bold", 700);
        d.add_font(0, "B", bold);
        d.para(None, 0, 720.0, "Please complete the following form with accurate contact details.");
        let legend = d.elem(None, "H1");
        d.text_in(legend, 0, "B", 72.0, 690.0, 12.0, "(* = required)");
        d.para(None, 0, 660.0, "Enter your telephone number and mailing address above before submitting.");
        let closing = d.elem(None, "H1");
        d.text(closing, 0, 72.0, 620.0, 12.0, "You will be contacted within a week.");
        let form = d.elem(None, "Form");
        let w = dictionary! {
            "Subtype" => "Widget", "FT" => "Btn", "Ff" => 65536, "T" => text_string("submit"),
            "TU" => text_string("Submit"), "Rect" => rect([72.0, 580.0, 150.0, 600.0]),
            "F" => 4, "DA" => text_string("/F1 12 Tf 0 g")
        };
        let id = d.annot(0, w, Some(form));
        d.fields.push(id.into());
        d.finish()
    };
    "heading-text-legend-closing-controls" => "valid sentence headings that stay quiet: a larger closing title, a body-sized heading with prose below it, and a bold closing sentence heading", || {
        let mut d = Doc::new();
        let bold = text_contrast::named_font(&mut d, "PaveBox-Bold", 700);
        d.add_font(0, "B", bold);
        let h1 = d.elem(None, "H1");
        d.text(h1, 0, 72.0, 720.0, 18.0, "Annual Water Quality Report.");
        let h2 = d.elem(None, "H2");
        d.text(h2, 0, 72.0, 680.0, 12.0, "This section summarizes seasonal runoff totals.");
        d.para(None, 0, 650.0, "Measured flows increased across all three watershed basins during spring.");
        let h3 = d.elem(None, "H2");
        d.text_in(h3, 0, "B", 72.0, 600.0, 12.0, "(Please contact the regional office for copies.)");
        d.finish()
    };
    "heading-text-closing-paragraph" => "a plain regular-weight black sentence tagged as H2 directly under a larger coloured H1 with no body paragraphs triggers heading-text/paragraph", || {
        let mut d = Doc::new();
        let h1 = d.elem(None, "H1");
        d.draw(0, "0.05 0.15 0.45 rg");
        d.text(h1, 0, 72.0, 720.0, 15.0, "Regional Overview");
        d.draw(0, "0 0 0 rg");
        let h2 = d.elem(None, "H2");
        d.text(h2, 0, 72.0, 692.0, 11.0, "This document summarizes the schedule.");
        d.finish()
    };
    "heading-text-closing-controls" => "valid headings that end with a full stop in a document without body paragraphs stay quiet", || {
        let mut d = Doc::new();
        let bold = text_contrast::named_font(&mut d, "PaveBox-Bold", 700);
        d.add_font(0, "B", bold);
        let h1 = d.elem(None, "H1");
        d.text_in(h1, 0, "B", 72.0, 720.0, 16.0, "(Annual Water Report.)");
        let h2a = d.elem(None, "H2");
        d.text(h2a, 0, 72.0, 690.0, 11.0, "Regional summary of watershed storage.");
        let h2b = d.elem(None, "H2");
        d.text(h2b, 0, 72.0, 666.0, 11.0, "Final summary of seasonal totals.");
        d.finish()
    };
    "heading-text-centered-caps" => "centered all-caps section headings in a uniform-weight document without heading tags trigger heading-text/in-paragraph", || {
        let mut d = Doc::new();
        let p0 = d.elem(None, "P");
        d.text(p0, 0, 208.0, 730.0, 9.0, "WATERSHED MONITORING STATION REPORT");
        let p1 = d.elem(None, "P");
        d.text(p1, 0, 54.0, 714.0, 9.0, "Location measurements were recorded on the downstream side of the bridge across every month.");
        d.text(p1, 0, 54.0, 702.0, 9.0, "Additional readings confirm stable seasonal flow rates along the lower river basin.");
        let p2 = d.elem(None, "P");
        d.text(p2, 0, 240.0, 676.0, 9.0, "WATER-DISCHARGE RECORDS");
        let p3 = d.elem(None, "P");
        d.text(p3, 0, 54.0, 660.0, 9.0, "Period of record covers January to December across all gaging stations in the eastern basin.");
        d.text(p3, 0, 54.0, 648.0, 9.0, "Monthly discharge figures are published annually by the regional hydrologic office.");
        d.finish()
    };
    "heading-text-centered-caps-controls" => "all-caps lines that are not centered section headings stay quiet: left-aligned caps, single-word stamp, period-terminated notice, continued banner, and caps above caps", || {
        let mut d = Doc::new();
        let p0 = d.elem(None, "P");
        d.text(p0, 0, 54.0, 730.0, 9.0, "ANNUAL STATION DISCHARGE SUMMARY");
        let p1 = d.elem(None, "P");
        d.text(p1, 0, 54.0, 714.0, 9.0, "Location measurements were recorded on the downstream side of the bridge across every month.");
        d.text(p1, 0, 54.0, 702.0, 9.0, "Additional readings confirm stable seasonal flow rates along the lower river basin.");
        let p2 = d.elem(None, "P");
        d.text(p2, 0, 270.0, 676.0, 9.0, "CONFIDENTIAL");
        let p3 = d.elem(None, "P");
        d.text(p3, 0, 54.0, 660.0, 9.0, "Period of record covers January to December across all gaging stations in the eastern basin.");
        d.text(p3, 0, 54.0, 648.0, 9.0, "Monthly discharge figures are published annually by the regional hydrologic office.");
        let p4 = d.elem(None, "P");
        d.text(p4, 0, 189.0, 622.0, 9.0, "DO NOT DISTRIBUTE WITHOUT WRITTEN CONSENT.");
        let p5 = d.elem(None, "P");
        d.text(p5, 0, 54.0, 606.0, 9.0, "Gage-height readings were verified by the regional survey team during spring flood events.");
        d.text(p5, 0, 54.0, 594.0, 9.0, "Calibration checks were completed prior to every high-water sampling campaign.");
        let p6 = d.elem(None, "P");
        d.text(p6, 0, 221.0, 568.0, 9.0, "WATEREE RIVER BASIN--CONTINUED");
        let p7 = d.elem(None, "P");
        d.text(p7, 0, 54.0, 552.0, 9.0, "Remarks note that daily discharges remain fair except when powerplant releases fluctuate.");
        d.text(p7, 0, 54.0, 540.0, 9.0, "Continuous stage data are logged at fifteen-minute intervals throughout the water year.");
        let p8 = d.elem(None, "P");
        d.text(p8, 0, 240.0, 514.0, 9.0, "SUMMARY TABLE HEADINGS");
        let p9 = d.elem(None, "P");
        d.text(p9, 0, 54.0, 498.0, 9.0, "ANNUAL TOTAL AND MEAN STREAMFLOW VALUES RECORDED FOR WATER YEARS 1930 THROUGH 2004 IN CFS.");
        d.text(p9, 0, 54.0, 486.0, 9.0, "HIGHEST DAILY MEAN AND MINIMUM FLOW TOTALS ARE TABULATED BELOW BY HYDROLOGIC MONTH.");
        d.finish()
    };
    "heading-text-title-above-labels" => "a form without headings: its title has only labels below it, and a line in the same element", headings::title_above_labels;
    "heading-text-headers-beside" => "no heading, and the headers of a table without tags beside each other at the top of the page", headings::headers_beside;
    "heading-text-small-capitals" => "small bold capital letters on three pages: a page header, a heading, and the name of a box with small text; and a bold line above a web address", headings::small_capitals;
    "table-tagging-paragraphs" => "three tables without their tags: one with a paragraph for each row, one with a paragraph for each cell beside a text, and one in a single paragraph", tables::paragraphs;
    "table-tagging-beside" => "two tables without their tags, one with a chart beside it and one with a paragraph", tables::beside;
    "table-tagging-others" => "numbers beside each other that are no table without tags: the lines of a form, two rows, one column of numbers, a matrix, numbers with commas, and a table with its tags", tables::others;
    "table-tagging-in-figure" => "two data tables wrapped inside Figure elements: a ruled text matrix on page 1 and a horizontally-ruled numeric budget table on page 2", tables::in_figure;
    "table-tagging-in-figure-controls" => "valid look-alikes wrapped inside Figure elements: a disconnected three-panel diagram with empty gutters, a bar chart with a small bottom data table, a calendar grid, and a diagram with diagonal arrows", tables::in_figure_controls;
    "table-tagging-form-grid" => "two untagged fillable form-grid tables: two aligned field columns with a left row-label column and repeated sub-labels on page 1, and three aligned field columns under bold headers on page 2", tables::form_grid;
    "table-tagging-form-grid-controls" => "valid form layouts that must stay quiet: a two-column key-value form with distinct labels per row, a three-column form grid tagged as a Table, a checkbox grid, and a two-row field grid", tables::form_grid_controls;
    "toc-tagging-paragraphs" => "three tables of contents without their tags: numbered paragraphs with dots on two pages, paragraphs with a gap before the number, and one paragraph with all lines", contents::paragraphs;
    "toc-tagging-others" => "lines that end with a number but are no table of contents: names that count, prices, three lines with dots, years, a table, the lines of a form, an index, and footers; and a table of contents with its tags", contents::others;
    "heading-start-after-empty" => "a document starting with an empty whitespace H3 immediately followed by a visible H3 title", || {
        let mut d = Doc::new();
        let blank = d.elem(None, "H3");
        d.text(blank, 0, 287.0, 735.0, 12.0, " ");
        let title = d.elem(None, "H3");
        d.text(title, 0, 72.0, 700.0, 16.0, "Regional Water Plan");
        d.para(None, 0, 672.0, "This plan covers seasonal water storage across all districts.");
        d.finish()
    };
    "heading-start-empty-before-h1" => "a document starting with an empty whitespace H2 followed by a visible H1 title", || {
        let mut d = Doc::new();
        let blank = d.elem(None, "H2");
        d.text(blank, 0, 287.0, 735.0, 12.0, " ");
        let title = d.elem(None, "H1");
        d.text(title, 0, 72.0, 700.0, 16.0, "Annual Report");
        d.para(None, 0, 672.0, "Annual water usage summary for the northern basin.");
        d.finish()
    };
    "heading-start-empty-only" => "a document whose sole heading element is an empty whitespace H1 above body prose", || {
        let mut d = Doc::new();
        let blank = d.elem(None, "H1");
        d.text(blank, 0, 90.0, 715.0, 12.0, " ");
        d.para(None, 0, 680.0, "Annual summary of regional water storage across all districts.");
        d.finish()
    };
    "heading-start-empty-controls" => "an empty H1 followed by a visible H2 heading does not trigger heading-start/empty", || {
        let mut d = Doc::new();
        let blank = d.elem(None, "H1");
        d.text(blank, 0, 90.0, 735.0, 12.0, " ");
        let h2 = d.elem(None, "H2");
        d.text(h2, 0, 72.0, 700.0, 16.0, "Water Storage Overview");
        d.para(None, 0, 672.0, "Annual summary of regional water storage across all districts.");
        d.finish()
    };
    "heading-start-figure-heading" => "a sole H1 holding a Figure with alternative text is not empty and stays quiet for heading-start/empty", || {
        let mut d = Doc::new();
        let h1 = d.elem(None, "H1");
        let fig = d.elem(Some(h1), "Figure");
        d.set(fig, "Alt", text_string("Regional Water Plan"));
        d.set(fig, "A", dictionary! { "O" => "Layout", "BBox" => rect([72.0, 700.0, 260.0, 732.0]) });
        let mcid = d.mcid(fig, 0);
        d.draw(0, &format!("/Figure <</MCID {mcid}>> BDC q 0.1 g 72 700 188 32 re f Q EMC"));
        d.para(None, 0, 660.0, "Annual summary of regional water storage across all districts.");
        d.finish()
    };
    "heading-text-title" => "a title in large type and three headings of its parts in smaller type, all of level 1", || {
        let mut d = basic();
        for (text, y) in [("First part", 620.0), ("Second part", 560.0), ("Third part", 500.0)] { let e = d.elem(None, "H1"); d.text(e, 0, 72.0, y, 16.0, text); d.para(None, 0, y - 20.0, "This is the text of a part."); }
        d.finish()
    };
    "heading-text-no-title" => "headings of level 1 in the size of the first one, and one that is smaller", || {
        let mut d = basic();
        for (text, y, size) in [("First part", 620.0, 24.0), ("Second part", 560.0, 24.0), ("Third part", 500.0, 16.0)] { let e = d.elem(None, "H1"); d.text(e, 0, 72.0, y, size, text); d.para(None, 0, y - 20.0, "This is the text of a part."); }
        d.finish()
    };
    "struct-list-ok" => "a list: L, LI with Lbl and LBody", || {
        let mut d = basic(); let l = labelled_list(&mut d, None, 620.0, &["1.", "2."]); d.set(l, "A", list_numbering("Decimal")); d.finish()
    };
    "list-numbering-missing" => "a list with the labels 1. and 2. that has no ListNumbering (ISO 14289-1, 7.6)", || {
        let mut d = basic(); labelled_list(&mut d, None, 620.0, &["1.", "2."]); d.finish()
    };
    "list-numbering-missing-untagged-labels" => "a list without Lbl elements and ListNumbering whose items start with (a), (b), and (c) (ISO 14289-1, 7.6)", || {
        let mut d = basic(); let l = d.elem(None, "L");
        for (text, y) in [("(a) First", 620.0), ("(b) Second", 600.0), ("(c) Third", 580.0)] { let li = d.elem(Some(l), "LI"); let b = d.elem(Some(li), "LBody"); d.text(b, 0, 72.0, y, 12.0, text); }
        d.finish()
    };
    "list-numbering-disc" => "a list with the labels 1. and 2. whose ListNumbering is Disc (ISO 14289-1, 7.6)", || {
        let mut d = basic(); let l = labelled_list(&mut d, None, 620.0, &["1.", "2."]); d.set(l, "A", list_numbering("Disc")); d.finish()
    };
    "list-numbering-other-style" => "a list with the labels i. and ii. whose ListNumbering is Decimal (ISO 32000-1, Table 347)", || {
        let mut d = basic(); let l = labelled_list(&mut d, None, 620.0, &["i.", "ii."]); d.set(l, "A", list_numbering("Decimal")); d.finish()
    };
    "list-numbering-other-bullet" => "two lists with the label \u{2022}: one whose ListNumbering is Decimal, and one whose ListNumbering is Square (ISO 32000-1, Table 347)", || {
        let mut d = basic();
        for (y, style) in [(620.0, "Decimal"), (560.0, "Square")] {
            let list = bulleted_list(&mut d, y, '\u{2022}', true);
            d.set(list, "A", list_numbering(style));
        }
        d.finish()
    };
    "list-numbering-o-bullet" => "two lists with repeated hollow-circle 'o' labels in Lbl: one with ListNumbering=LowerAlpha and one with ListNumbering=Disc (ISO 32000-1, Table 347)", || {
        let mut d = basic();
        for (y, style) in [(620.0, "LowerAlpha"), (560.0, "Disc")] {
            let list = labelled_list(&mut d, None, y, &["o", "o"]);
            d.set(list, "A", list_numbering(style));
        }
        d.finish()
    };
    "list-numbering-o-bullet-controls" => "valid lists with 'o' labels: single item under LowerAlpha, alphabetical o/p sequence, Circle/Unordered/unattributed 'o' bullets, and punctuated 'o.' labels", || {
        let mut d = basic();
        let single = labelled_list(&mut d, None, 660.0, &["o"]);
        d.set(single, "A", list_numbering("LowerAlpha"));
        let alpha = labelled_list(&mut d, None, 620.0, &["o", "p"]);
        d.set(alpha, "A", list_numbering("LowerAlpha"));
        let circle = labelled_list(&mut d, None, 560.0, &["o", "o"]);
        d.set(circle, "A", list_numbering("Circle"));
        let unordered = labelled_list(&mut d, None, 500.0, &["o", "o"]);
        d.set(unordered, "A", list_numbering("Unordered"));
        let _unattributed = labelled_list(&mut d, None, 440.0, &["o", "o"]);
        let punctuated = labelled_list(&mut d, None, 380.0, &["o.", "o."]);
        d.set(punctuated, "A", list_numbering("LowerAlpha"));
        d.finish()
    };
    "list-labels-in-body" => "a list whose items start with 1. and 2. and a list whose items start with a bullet, all in the LBody elements (ISO 32000-1, Table 336)", || {
        let mut d = basic();
        let list = d.elem(None, "L");
        d.set(list, "A", list_numbering("Decimal"));
        for (text, y) in [("1. First", 620.0), ("2. Second", 600.0)] {
            let item = d.elem(Some(list), "LI");
            let body = d.elem(Some(item), "LBody");
            d.text(body, 0, 72.0, y, 12.0, text);
        }
        bulleted_list(&mut d, 560.0, '\u{2022}', false);
        d.finish()
    };
    "list-labels-in-body-more" => "lists whose labels sit in LBody as /ActualText bullet images (with a trailing empty item), after blank Lbl elements, as Word circle bullets, as hierarchical dotted numbers, and as Wingdings diamonds (ISO 32000-1, Table 336)", list_labels_in_body_more;
    "list-labels-controls" => "valid lists with /ActualText image labels in Lbl, Figure Alt labels in Lbl, decimal measurements, words starting with o, non-sequential dotted numbers, and mixed items", list_labels_controls;
    "list-labels-single" => "single-item lists whose explicit ListNumbering style matches an untagged label left inside LBody (ISO 32000-1, Table 336)", list_labels_single;
    "list-labels-single-controls" => "valid single-item list controls: unattributed list, ListNumbering None, tagged Lbl, year, decimal measurement, mismatched style, plain letter o, and bare label", list_labels_single_controls;
    "list-labels-ok" => "lists with bullets and the right ListNumbering or none, and lists without labels: plain text, years, one item", || {
        let mut d = basic();
        for (y, bullet, style) in [(640.0, '\u{2022}', "Disc"), (600.0, '\u{25aa}', "Square"), (560.0, '\u{27a2}', "Disc"), (520.0, '\u{2022}', "Unordered")] {
            let list = bulleted_list(&mut d, y, bullet, true);
            d.set(list, "A", list_numbering(style));
        }
        for (y, items) in [(480.0, &["First", "Second"][..]), (440.0, &["2019 was dry", "2020 was wet"]), (400.0, &["1. Alone"])] {
            let list = d.elem(None, "L");
            for (i, text) in items.iter().enumerate() {
                let item = d.elem(Some(list), "LI");
                let body = d.elem(Some(item), "LBody");
                d.text(body, 0, 72.0, y - 20.0 * i as f32, 12.0, text);
            }
        }
        d.finish()
    };
    "list-numbering-ok" => "lists whose ListNumbering comes from an attribute class or an outer list, and lists that need none: bullets, years, one item", || {
        let mut d = basic(); d.class_map.set("Roman", list_numbering("UpperRoman"));
        let l = labelled_list(&mut d, None, 620.0, &["IV.", "V.", "VI."]); d.set(l, "C", name("Roman"));
        let outer = labelled_list(&mut d, None, 540.0, &["1)"]); d.set(outer, "A", vec![dictionary! { "O" => "Layout", "Placement" => "Block" }.into(), list_numbering("Decimal").into()]);
        labelled_list(&mut d, Some(outer), 520.0, &["2)", "3)"]);
        labelled_list(&mut d, None, 460.0, &["-", "-"]);
        labelled_list(&mut d, None, 400.0, &["2019", "2020"]);
        labelled_list(&mut d, None, 340.0, &["1."]);
        d.finish()
    };
    "list-tagging-numbers" => "three paragraphs that start with 1., 2., and 3. instead of a list (Matterhorn 16-003)", || {
        let mut d = basic(); for (i, y) in [(1, 620.0), (2, 600.0), (3, 580.0)] { d.para(None, 0, y, &format!("{i}. Item")); } d.finish()
    };
    "list-tagging-bullets" => "two paragraphs that start with a bullet instead of a list (Matterhorn 16-003)", || {
        let mut d = basic(); for y in [620.0, 600.0] { let p = d.elem(None, "P"); let n = d.mcid(p, 0);
            d.draw(0, &format!("/P <</MCID {n} /ActualText <FEFF20220020004900740065006D>>> BDC BT /F1 12 Tf 72 {y} Td (- Item) Tj ET EMC")); }
        d.finish()
    };
    "list-tagging-in-paragraph" => "a single P element holding three aligned bulleted items instead of an L list (Matterhorn 16-003)", || {
        let mut d = basic();
        let p = d.elem(None, "P");
        d.text(p, 0, 72.0, 650.0, 12.0, "Use Cases:");
        for (y, item) in [
            (630.0, "First bulleted item inside the paragraph."),
            (610.0, "Second bulleted item inside the paragraph."),
            (590.0, "Third bulleted item inside the paragraph."),
        ] {
            let n = d.mcid(p, 0);
            d.draw(0, &format!("/Span <</MCID {n} /ActualText <FEFF2022>>> BDC BT /F1 12 Tf 90 {y} Td (-) Tj ET EMC"));
            d.text(p, 0, 102.0, y, 12.0, item);
        }
        d.finish()
    };
    "list-tagging-in-paragraph-controls" => "valid paragraphs with inline bullet separators on one line, a single bullet line, a decorative bullet divider, and a bulleted Code block", || {
        let mut d = basic();
        let p1 = d.elem(None, "P");
        d.text(p1, 0, 72.0, 660.0, 12.0, "Home");
        let n1 = d.mcid(p1, 0);
        d.draw(0, &format!("/Span <</MCID {n1} /ActualText <FEFF2022>>> BDC BT /F1 12 Tf 115 660 Td (-) Tj ET EMC"));
        d.text(p1, 0, 125.0, 660.0, 12.0, "About");
        let n2 = d.mcid(p1, 0);
        d.draw(0, &format!("/Span <</MCID {n2} /ActualText <FEFF2022>>> BDC BT /F1 12 Tf 168 660 Td (-) Tj ET EMC"));
        d.text(p1, 0, 178.0, 660.0, 12.0, "Contact");
        let p2 = d.elem(None, "P");
        let n3 = d.mcid(p2, 0);
        d.draw(0, &format!("/Span <</MCID {n3} /ActualText <FEFF2022>>> BDC BT /F1 12 Tf 72 620 Td (-) Tj ET EMC"));
        d.text(p2, 0, 84.0, 620.0, 12.0, "Single bullet note with no sibling items.");
        d.para(None, 0, 600.0, "Ordinary paragraph between the single note and divider.");
        let p3 = d.elem(None, "P");
        for y in [580.0, 560.0] {
            let n = d.mcid(p3, 0);
            d.draw(0, &format!("/Span <</MCID {n} /ActualText <FEFF20220020202200202022>>> BDC BT /F1 12 Tf 72 {y} Td (---) Tj ET EMC"));
        }
        let code = d.elem(None, "Code");
        for (y, item) in [(520.0, "First code line"), (500.0, "Second code line")] {
            let n = d.mcid(code, 0);
            d.draw(0, &format!("/Span <</MCID {n} /ActualText <FEFF2022>>> BDC BT /F1 12 Tf 72 {y} Td (-) Tj ET EMC"));
            d.text(code, 0, 84.0, y, 12.0, item);
        }
        d.finish()
    };
    "list-tagging-nested-list" => "an L element wrapping an inner L with no list items of its own, and an L element whose nested L appears before its first LI", || {
        let mut d = basic();
        let outer1 = d.elem(None, "L");
        d.set(outer1, "A", list_numbering("Decimal"));
        let inner1 = labelled_list(&mut d, Some(outer1), 650.0, &["1.", "2."]);
        d.set(inner1, "A", list_numbering("Decimal"));
        d.para(None, 0, 595.0, "Ordinary paragraph separating the two lists.");
        let outer2 = d.elem(None, "L");
        d.set(outer2, "A", list_numbering("Decimal"));
        let inner2 = labelled_list(&mut d, Some(outer2), 560.0, &["a.", "b."]);
        d.set(inner2, "A", list_numbering("LowerAlpha"));
        let li = d.elem(Some(outer2), "LI");
        let lbl = d.elem(Some(li), "Lbl");
        d.text(lbl, 0, 72.0, 520.0, 12.0, "1.");
        let body = d.elem(Some(li), "LBody");
        d.text(body, 0, 92.0, 520.0, 12.0, "Top-level item after orphan nested list.");
        d.finish()
    };
    "list-tagging-nested-list-controls" => "canonical nested list inside LI/LBody and an ISO/TS 32005 Use Case 1 nested L following an LI item", || {
        let mut d = basic();
        let l1 = d.elem(None, "L");
        d.set(l1, "A", list_numbering("Decimal"));
        let li1 = d.elem(Some(l1), "LI");
        let lbl1 = d.elem(Some(li1), "Lbl");
        d.text(lbl1, 0, 72.0, 660.0, 12.0, "1.");
        let body1 = d.elem(Some(li1), "LBody");
        d.text(body1, 0, 92.0, 660.0, 12.0, "Parent item with canonical sub-list.");
        let sub1 = labelled_list(&mut d, Some(body1), 640.0, &["a.", "b."]);
        d.set(sub1, "A", list_numbering("LowerAlpha"));
        d.para(None, 0, 590.0, "Paragraph separating the two control lists.");
        let l2 = d.elem(None, "L");
        d.set(l2, "A", list_numbering("Decimal"));
        let li2 = d.elem(Some(l2), "LI");
        let lbl2 = d.elem(Some(li2), "Lbl");
        d.text(lbl2, 0, 72.0, 560.0, 12.0, "1.");
        let body2 = d.elem(Some(li2), "LBody");
        d.text(body2, 0, 92.0, 560.0, 12.0, "Vegetables");
        let sub2 = labelled_list(&mut d, Some(l2), 540.0, &["a.", "b."]);
        d.set(sub2, "A", list_numbering("LowerAlpha"));
        let li3 = d.elem(Some(l2), "LI");
        let lbl3 = d.elem(Some(li3), "Lbl");
        d.text(lbl3, 0, 72.0, 500.0, 12.0, "2.");
        let body3 = d.elem(Some(li3), "LBody");
        d.text(body3, 0, 92.0, 500.0, 12.0, "Fruits");
        d.finish()
    };
    "list-tagging-flattened-sublist" => "flat L elements whose indented sub-list items are tagged as direct sibling LI elements instead of nested L elements", || {
        let mut d = basic();
        let l1 = d.elem(None, "L");
        d.set(l1, "A", list_numbering("Decimal"));
        for (x, y, text) in [
            (72.0, 660.0, "1. The Income Tax Act"),
            (104.0, 642.0, "i. Reduce minimum rate from 9 percent to 8 percent;"),
            (104.0, 624.0, "ii. Exempt interest income derived from bonds;"),
            (72.0, 604.0, "2. The Excise Management Act"),
            (104.0, 586.0, "i. Reduce excise duty on locally grown barley;"),
            (104.0, 568.0, "ii. Introduce excise duty on imported fibres;"),
        ] {
            let li = d.elem(Some(l1), "LI");
            let body = d.elem(Some(li), "LBody");
            d.text(body, 0, x, y, 12.0, text);
        }
        d.para(None, 0, 540.0, "Separate section with lettered outer items.");
        let l2 = d.elem(None, "L");
        d.set(l2, "A", list_numbering("LowerAlpha"));
        for (x, y, text) in [
            (72.0, 512.0, "a. Provide security literacy training:"),
            (96.0, 494.0, "1. As part of initial onboarding for new staff;"),
            (96.0, 476.0, "2. When required by system architecture changes;"),
            (72.0, 456.0, "b. Update training materials annually."),
        ] {
            let li = d.elem(Some(l2), "LI");
            let body = d.elem(Some(li), "LBody");
            d.text(body, 0, x, y, 12.0, text);
        }
        d.finish()
    };
    "list-tagging-flattened-sublist-controls" => "valid lists that must not trigger list-tagging/flattened-sublist: single-level shifted labels and single indented continuation note", || {
        let mut d = basic();
        let l1 = d.elem(None, "L");
        d.set(l1, "A", list_numbering("Decimal"));
        for (x, y, text) in [
            (72.0, 660.0, "8. Eighth item in a single-level list."),
            (72.0, 642.0, "9. Ninth item in a single-level list."),
            (66.0, 624.0, "10. Tenth item slightly shifted left for two digits."),
            (66.0, 606.0, "11. Eleventh item slightly shifted left for two digits."),
        ] {
            let li = d.elem(Some(l1), "LI");
            let body = d.elem(Some(li), "LBody");
            d.text(body, 0, x, y, 12.0, text);
        }
        d.para(None, 0, 578.0, "List with a single indented note.");
        let l2 = d.elem(None, "L");
        d.set(l2, "A", list_numbering("Decimal"));
        for (x, y, text) in [
            (72.0, 550.0, "1. Submit the signed application before Friday."),
            (104.0, 532.0, "i. Single indented remark is not a multi-item list."),
            (72.0, 512.0, "2. Keep a copy for your own records."),
            (72.0, 494.0, "3. Wait for confirmation by email."),
        ] {
            let li = d.elem(Some(l2), "LI");
            let body = d.elem(Some(li), "LBody");
            d.text(body, 0, x, y, 12.0, text);
        }
        d.finish()
    };
    "list-tagging-split" => "a list with the labels 1. and 2. and right after it a list with the labels 3. and 4.", || {
        let mut d = basic(); for (y, labels) in [(620.0, ["1.", "2."]), (580.0, ["3.", "4."])] { let l = labelled_list(&mut d, None, y, &labels); d.set(l, "A", list_numbering("Decimal")); } d.finish()
    };
    "list-tagging-table-split" => "a table whose four consecutive row-header cells each wrap a sequentially numbered single-item L list (1. through 4.)", || {
        let mut d = basic();
        let table = d.elem(None, "Table");
        let thead = d.elem(Some(table), "THead");
        let hr = d.elem(Some(thead), "TR");
        let h1 = d.elem(Some(hr), "TH");
        d.set(h1, "A", dictionary! { "O" => "Table", "Scope" => "Column" });
        d.text(h1, 0, 72.0, 680.0, 12.0, "Section");
        let h2 = d.elem(Some(hr), "TH");
        d.set(h2, "A", dictionary! { "O" => "Table", "Scope" => "Column" });
        d.text(h2, 0, 260.0, 680.0, 12.0, "Status");
        let tbody = d.elem(Some(table), "TBody");
        for (i, (y, name, status)) in [
            (650.0, "1. Purpose", "Informative"),
            (625.0, "2. Introduction", "Informative"),
            (600.0, "3. Definitions", "Normative"),
            (575.0, "4. References", "Informative"),
        ]
        .into_iter()
        .enumerate()
        {
            let tr = d.elem(Some(tbody), "TR");
            let th = d.elem(Some(tr), "TH");
            d.set(th, "A", dictionary! { "O" => "Table", "Scope" => "Row" });
            let l = d.elem(Some(th), "L");
            d.set(l, "A", list_numbering("Decimal"));
            let li = d.elem(Some(l), "LI");
            let lbl = d.elem(Some(li), "Lbl");
            d.text(lbl, 0, 72.0, y, 12.0, &format!("{}.", i + 1));
            let body = d.elem(Some(li), "LBody");
            d.text(body, 0, 92.0, y, 12.0, &name[3..]);
            let td = d.elem(Some(tr), "TD");
            d.text(td, 0, 260.0, y, 12.0, status);
        }
        d.finish()
    };
    "list-tagging-table-split-controls" => "valid tables that must not trigger list-tagging/table-split: plain numbered P cells, multi-item lists inside cells, and two rows below threshold", || {
        let mut d = basic();
        // Table 1: plain numbered P cells (no single-item L).
        let t1 = d.elem(None, "Table");
        let hr1 = d.elem(Some(t1), "TR");
        let c1 = d.elem(Some(hr1), "TH");
        d.set(c1, "A", dictionary! { "O" => "Table", "Scope" => "Column" });
        d.text(c1, 0, 72.0, 680.0, 12.0, "Item");
        let c2 = d.elem(Some(hr1), "TH");
        d.set(c2, "A", dictionary! { "O" => "Table", "Scope" => "Column" });
        d.text(c2, 0, 260.0, 680.0, 12.0, "Notes");
        for (y, item, note) in [
            (655.0, "1. Alpha", "First entry"),
            (635.0, "2. Beta", "Second entry"),
            (615.0, "3. Gamma", "Third entry"),
        ] {
            let tr = d.elem(Some(t1), "TR");
            let th = d.elem(Some(tr), "TH");
            d.set(th, "A", dictionary! { "O" => "Table", "Scope" => "Row" });
            let p = d.elem(Some(th), "P");
            d.text(p, 0, 72.0, y, 12.0, item);
            let td = d.elem(Some(tr), "TD");
            d.text(td, 0, 260.0, y, 12.0, note);
        }
        // Table 2: genuine multi-item lists inside cells.
        let t2 = d.elem(None, "Table");
        let hr2 = d.elem(Some(t2), "TR");
        let d1 = d.elem(Some(hr2), "TH");
        d.set(d1, "A", dictionary! { "O" => "Table", "Scope" => "Column" });
        d.text(d1, 0, 72.0, 560.0, 12.0, "Phase");
        let d2 = d.elem(Some(hr2), "TH");
        d.set(d2, "A", dictionary! { "O" => "Table", "Scope" => "Column" });
        d.text(d2, 0, 220.0, 560.0, 12.0, "Tasks");
        for (y, phase) in [(535.0, "Design"), (495.0, "Build"), (455.0, "Verify")] {
            let tr = d.elem(Some(t2), "TR");
            let th = d.elem(Some(tr), "TH");
            d.set(th, "A", dictionary! { "O" => "Table", "Scope" => "Row" });
            d.text(th, 0, 72.0, y, 12.0, phase);
            let td = d.elem(Some(tr), "TD");
            let l = labelled_list(&mut d, Some(td), y, &["1.", "2."]);
            d.set(l, "A", list_numbering("Decimal"));
        }
        d.finish()
    };
    "list-tagging-div-numbered" => "four Div-wrapped sequentially numbered form statements (1. through 4.) interleaved with inline same-row option labels", || {
        let mut d = basic();
        let sect = d.elem(None, "Sect");
        for (x, y, text) in [
            (48.0, 620.0, "1. I am a party to the referenced proceeding."),
            (140.0, 588.0, "applicant"),
            (220.0, 588.0, "guardian"),
            (48.0, 588.0, "2. I am the"),
            (48.0, 556.0, "3. The hearing has not yet occurred."),
            (48.0, 524.0, "4. I request dismissal for the stated reasons."),
        ] {
            let div = d.elem(Some(sect), "Div");
            let p = d.elem(Some(div), "P");
            d.text(p, 0, x, y, 12.0, text);
        }
        d.finish()
    };
    "list-tagging-div-numbered-controls" => "valid Div-wrapped numbered blocks that must not trigger list-tagging/paragraphs: numbered sections separated by body prose and two-item sequences", || {
        let mut d = basic();
        // Control 1: numbered section titles separated by body paragraphs in the vertical gap.
        let s1 = d.elem(None, "Sect");
        for (y, title, body) in [
            (660.0, "1. General background", "This section introduces the overall context."),
            (610.0, "2. Statutory authority", "This section summarizes the governing rules."),
            (560.0, "3. Filing procedure", "This section outlines how forms are submitted."),
        ] {
            let d1 = d.elem(Some(s1), "Div");
            let p1 = d.elem(Some(d1), "P");
            d.text(p1, 0, 72.0, y, 12.0, title);
            let d2 = d.elem(Some(s1), "Div");
            let p2 = d.elem(Some(d2), "P");
            d.text(p2, 0, 72.0, y - 22.0, 11.0, body);
        }
        // Control 2: only two Div-wrapped numbered paragraphs (below 3-item threshold).
        let s2 = d.elem(None, "Sect");
        for (y, text) in [
            (460.0, "1. First short confirmation statement."),
            (435.0, "2. Second short confirmation statement."),
        ] {
            let div = d.elem(Some(s2), "Div");
            let p = d.elem(Some(div), "P");
            d.text(p, 0, 72.0, y, 12.0, text);
        }
        d.finish()
    };
    "list-tagging-detached-numbered" => "detached numbered lists whose aligned markers (1. through 4. and Step 1 through Step 4) sit in separate paragraphs from their paired right-hand item descriptions", || {
        let mut d = basic();
        // Page 1: detached punctuated markers `1.`..`4.` paired with separate right-hand P labels.
        let p_lead = d.elem(None, "P");
        d.text(p_lead, 0, 104.0, 680.0, 11.0, "Please list all attorneys involved below.");
        d.text(p_lead, 0, 104.0, 640.0, 11.0, "1.");
        let p_two = d.elem(None, "P");
        d.text(p_two, 0, 104.0, 580.0, 11.0, "2.");
        let p_three_four = d.elem(None, "P");
        d.text(p_three_four, 0, 104.0, 520.0, 11.0, "3.");
        d.text(p_three_four, 0, 104.0, 460.0, 11.0, "4.");
        for (y, desc) in [
            (634.0, "Attorney for minor children in this matter"),
            (574.0, "Guardian ad litem appointed by the court"),
            (514.0, "Attorney representing the mother"),
            (454.0, "Attorney representing the father"),
        ] {
            let p = d.elem(None, "P");
            d.text(p, 0, 145.0, y, 8.0, desc);
        }

        // Page 2: detached `Step` + bare digit `1`..`4` badges beside four multi-line step descriptions.
        let p2 = d.add_page();
        for (i, (y, desc1, desc2)) in [
            (640.0, "Plan the implementation", "of each intervention"),
            (595.0, "Develop an operational", "plan for each intervention"),
            (550.0, "Develop a budget for", "each intervention"),
            (505.0, "Implement each", "planned intervention"),
        ]
        .iter()
        .enumerate()
        {
            let pd = d.elem(None, "P");
            d.text(pd, p2, 307.0, *y, 11.0, desc1);
            d.text(pd, p2, 307.0, *y - 13.0, 11.0, desc2);
            let pkw = d.elem(None, "P");
            d.text(pkw, p2, 260.0, *y, 10.0, "Step");
            let pnum = d.elem(None, "P");
            d.text(pnum, p2, 292.0, *y, 10.0, &(i + 1).to_string());
        }
        d.finish()
    };
    "list-tagging-detached-controls" => "valid detached-number look-alikes that must not trigger list-tagging/paragraphs: bare digits without step keywords, two-item sequences, and multi-column tables", || {
        let mut d = basic();
        // Control 1: bare digits 1..4 without Step/Phase keyword beside lines (e.g. line numbers).
        for (i, y) in [(1, 660.0), (2, 636.0), (3, 612.0), (4, 588.0)] {
            let pn = d.elem(None, "P");
            d.text(pn, 0, 72.0, y, 10.0, &i.to_string());
            let pt = d.elem(None, "P");
            d.text(pt, 0, 108.0, y, 10.0, "Line of transcript testimony recorded here.");
        }
        // Control 2: only two punctuated detached items (below 3-item threshold).
        for (i, y) in [(1, 520.0), (2, 480.0)] {
            let pn = d.elem(None, "P");
            d.text(pn, 0, 72.0, y, 10.0, &format!("{i}."));
            let pt = d.elem(None, "P");
            d.text(pt, 0, 108.0, y, 10.0, "Two-item confirmation line beside marker.");
        }
        // Control 3: multi-column untagged table with extra column to the right on every row.
        for (i, y) in [(1, 400.0), (2, 370.0), (3, 340.0)] {
            let pn = d.elem(None, "P");
            d.text(pn, 0, 72.0, y, 10.0, &format!("{i}."));
            let pt = d.elem(None, "P");
            d.text(pt, 0, 108.0, y, 10.0, "Quarterly expense item");
            let pv = d.elem(None, "P");
            d.text(pv, 0, 320.0, y, 10.0, "$12,400");
        }
        d.finish()
    };
    "list-tagging-continuation" => "two indented continuations outside the bodies of consecutively numbered list items", || {
        let mut d = basic();
        for (i, y) in [(1, 620.0), (2, 572.0), (3, 524.0)] {
            let l = labelled_list(&mut d, None, y, &[&format!("{i}.")]);
            d.set(l, "A", list_numbering("Decimal"));
            if i < 3 {
                let p = d.elem(None, "P");
                d.text(p, 0, 110.5, y - 18.0, 12.0, "Keep this part with the item.");
            }
        }
        d.finish()
    };
    "list-tagging-bullet-continuation" => "indented note paragraphs splitting same-bullet lists at body indent and nested sublist indent", || {
        let mut d = basic();
        let draw_bullet_li = |d: &mut Doc, parent: lopdf::ObjectId, x_lbl: f32, x_body: f32, y: f32, code: u32, text: &str| -> lopdf::ObjectId {
            let li = d.elem(Some(parent), "LI");
            let lbl = d.elem(Some(li), "Lbl");
            let mcid = d.mcid(lbl, 0);
            d.draw(0, &format!("/Span <</MCID {mcid} /ActualText <FEFF{code:04X}>>> BDC BT /F1 10 Tf {x_lbl} {y} Td (-) Tj ET EMC"));
            let body = d.elem(Some(li), "LBody");
            d.text(body, 0, x_body, y, 10.0, text);
            body
        };
        // Case 1: direct body-indented note between two outer bullet lists.
        let l1 = d.elem(None, "L");
        draw_bullet_li(&mut d, l1, 47.0, 56.0, 680.0, 0x2022, "First prerequisite item.");
        draw_bullet_li(&mut d, l1, 47.0, 56.0, 666.0, 0x2022, "Second prerequisite item.");
        let note1 = d.elem(None, "P");
        d.text(note1, 0, 56.0, 653.0, 10.0, "Note: Keep these records for five years.");
        let l2 = d.elem(None, "L");
        draw_bullet_li(&mut d, l2, 47.0, 56.0, 631.0, 0x2022, "Third prerequisite item.");

        // Case 2: nested bullet sublist followed by a leading-space indented note at sublist indent,
        // then another outer bullet list item at x=47.
        let l3 = d.elem(None, "L");
        let b3 = draw_bullet_li(&mut d, l3, 47.0, 56.0, 560.0, 0x2022, "Outer container item.");
        let nested = d.elem(Some(b3), "L");
        draw_bullet_li(&mut d, nested, 65.0, 74.0, 546.0, 0x2022, "Nested requirement one.");
        draw_bullet_li(&mut d, nested, 65.0, 74.0, 532.0, 0x2022, "Nested requirement two.");
        let note2 = d.elem(None, "P");
        let mcid = d.mcid(note2, 0);
        d.draw(0, &format!("/P <</MCID {mcid}>> BDC BT /F1 10 Tf 36 519 Td (          ) Tj 30 0 Td (Note: Visit the portal for a trial key.) Tj ET EMC"));
        let l4 = d.elem(None, "L");
        draw_bullet_li(&mut d, l4, 47.0, 56.0, 497.0, 0x2022, "Next outer requirement item.");
        d.finish()
    };
    "list-tagging-bullet-continuation-controls" => "valid paragraphs between bullet lists: margin paragraph, indented colon intro, mismatched bullets, and properly nested continuation", || {
        let mut d = basic();
        let draw_bullet_li = |d: &mut Doc, parent: lopdf::ObjectId, x_lbl: f32, x_body: f32, y: f32, code: u32, text: &str| -> lopdf::ObjectId {
            let li = d.elem(Some(parent), "LI");
            let lbl = d.elem(Some(li), "Lbl");
            let mcid = d.mcid(lbl, 0);
            d.draw(0, &format!("/Span <</MCID {mcid} /ActualText <FEFF{code:04X}>>> BDC BT /F1 10 Tf {x_lbl} {y} Td (-) Tj ET EMC"));
            let body = d.elem(Some(li), "LBody");
            d.text(body, 0, x_body, y, 10.0, text);
            body
        };
        // Control 1: normal margin paragraph between two separate same-bullet lists.
        let l1 = d.elem(None, "L");
        draw_bullet_li(&mut d, l1, 47.0, 56.0, 680.0, 0x2022, "First group item.");
        let p_margin = d.elem(None, "P");
        d.text(p_margin, 0, 36.0, 666.0, 10.0, "See below for the separate list of ports.");
        let l2 = d.elem(None, "L");
        draw_bullet_li(&mut d, l2, 47.0, 56.0, 646.0, 0x2022, "Second group item.");

        // Control 2: indented colon-terminated intro heading before another list.
        let p_intro = d.elem(None, "P");
        d.text(p_intro, 0, 56.0, 632.0, 10.0, "Additional requirements:");
        let l3 = d.elem(None, "L");
        draw_bullet_li(&mut d, l3, 47.0, 56.0, 612.0, 0x2022, "Extra requirement.");

        // Control 3: indented paragraph between lists with different bullets.
        let p_diff = d.elem(None, "P");
        d.text(p_diff, 0, 56.0, 598.0, 10.0, "Note between two distinct bullet styles.");
        let l4 = d.elem(None, "L");
        draw_bullet_li(&mut d, l4, 47.0, 56.0, 578.0, 0x25cb, "Hollow circle bullet item.");

        // Control 4: note properly nested inside the preceding LI's LBody.
        let l5 = d.elem(None, "L");
        let b5 = draw_bullet_li(&mut d, l5, 47.0, 56.0, 530.0, 0x2022, "Item with proper note.");
        let inside = d.elem(Some(b5), "P");
        d.text(inside, 0, 56.0, 517.0, 10.0, "Note: Properly contained inside LBody.");
        draw_bullet_li(&mut d, l5, 47.0, 56.0, 495.0, 0x2022, "Following item in the same list.");
        d.finish()
    };
    "list-tagging-interruption-ok" => "a continuation inside its list item and a separate paragraph at the margin between lists", || {
        let mut d = basic();
        let list = d.elem(None, "L");
        d.set(list, "A", list_numbering("Decimal"));
        let item = d.elem(Some(list), "LI");
        let label = d.elem(Some(item), "Lbl");
        d.text(label, 0, 72.0, 620.0, 12.0, "1.");
        let body = d.elem(Some(item), "LBody");
        for (y, text) in [(620.0, "Item"), (602.0, "Keep this part with the item.")] {
            let p = d.elem(Some(body), "P");
            d.text(p, 0, 110.0, y, 12.0, text);
        }
        d.para(None, 0, 580.0, "The next steps apply to everyone.");
        let next = labelled_list(&mut d, None, 550.0, &["2.", "3."]);
        d.set(next, "A", list_numbering("Decimal"));
        d.finish()
    };
    "list-tagging-blanks" => "with empty paragraphs between them: three numbered paragraphs, and three lists that count from 1 to 6", || {
        let mut d = basic(); for (i, y) in [(1, 620.0), (2, 600.0), (3, 580.0)] { d.para(None, 0, y, &format!("{i}. Item")); d.para(None, 0, y - 10.0, " "); }
        d.para(None, 0, 560.0, "A paragraph before the lists.");
        for (y, labels) in [(540.0, ["1.", "2."]), (490.0, ["3.", "4."]), (440.0, ["5.", "6."])] {
            let l = labelled_list(&mut d, None, y, &labels); d.set(l, "A", list_numbering("Decimal")); d.para(None, 0, y - 30.0, " ");
        }
        d.finish()
    };
    "list-tagging-split-bullets" => "two lists with the same bullet, with an empty paragraph between them", || {
        let mut d = basic(); for y in [620.0, 560.0] { bulleted_list(&mut d, y, '\u{2022}', y == 620.0); d.para(None, 0, y - 30.0, " "); } d.finish()
    };
    "list-tagging-other-bullets" => "lists with other bullets than the one before, and one after a paragraph", || {
        let mut d = basic(); for (y, bullet) in [(620.0, '\u{2022}'), (570.0, '\u{25cb}'), (520.0, '\u{2022}')] { bulleted_list(&mut d, y, bullet, true); }
        d.para(None, 0, 480.0, "A paragraph between two lists."); bulleted_list(&mut d, 460.0, '\u{2022}', true); d.finish()
    };
    "list-tagging-ok" => "two numbered paragraphs, paragraphs with a decimal number, and lists that start again at 1 or go on after a paragraph", || {
        let mut d = basic(); for (y, text) in [(640.0, "1. One"), (620.0, "2. Two"), (600.0, "1.5 mm"), (580.0, "2.5 mm"), (560.0, "3.5 mm")] { d.para(None, 0, y, text); }
        for (y, labels) in [(540.0, ["1.", "2."]), (500.0, ["1.", "2."]), (440.0, ["3.", "4."])] {
            if y == 440.0 { d.para(None, 0, 460.0, "A paragraph between two lists."); }
            let l = labelled_list(&mut d, None, y, &labels); d.set(l, "A", list_numbering("Decimal"));
        }
        d.finish()
    };
    "struct-li-two-bodies" => "a list item with two LBody elements", || {
        let mut d = basic(); let l = d.elem(None, "L"); let li = d.elem(Some(l), "LI");
        let a = d.elem(Some(li), "LBody"); d.text(a, 0, 72.0, 620.0, 12.0, "First body"); let b = d.elem(Some(li), "LBody"); d.text(b, 0, 72.0, 600.0, 12.0, "Second body");
        d.finish()
    };
    "struct-li-outside-list" => "an LI directly under the Document element", || {
        let mut d = basic(); let li = d.elem(None, "LI"); let b = d.elem(Some(li), "LBody"); d.text(b, 0, 72.0, 620.0, 12.0, "Loose item"); d.finish()
    };
    "struct-li-other-kids" => "a list item whose label is followed by P, Span, Caption, and L elements instead of an LBody (ISO 32000-1, Table 336)", || {
        let mut d = basic(); let l = d.elem(None, "L"); let li = d.elem(Some(l), "LI");
        let lbl = d.elem(Some(li), "Lbl"); d.text(lbl, 0, 72.0, 620.0, 12.0, "1.");
        for (tag, y) in [("P", 600.0), ("Span", 580.0), ("Caption", 560.0)] { let e = d.elem(Some(li), tag); d.text(e, 0, 90.0, y, 12.0, "Item"); }
        let inner = d.elem(Some(li), "L"); let li = d.elem(Some(inner), "LI"); let b = d.elem(Some(li), "LBody"); d.text(b, 0, 108.0, 540.0, 12.0, "Nested item");
        d.finish()
    };
    "struct-table-one-line" => "tables without header cells: with one cell, one row and one column, and with two rows and columns; with a header cell: one row and one column", || small_tables(&[
        &[&["TD"]],
        &[&["TD", "TD", "TD"]],
        &[&["TD"], &["TD"]],
        &[&["TD", "TD"], &["TD", "TD"]],
        &[&["TH", "TD"]],
        &[&["TH"], &["TD"], &["TD"]],
    ]);
    "struct-table-headers-ids" => "a table whose data cells all name their headers, with an unused corner header cell (ISO 14289-1, 7.5)", || table(&[
        &[("TH", dictionary! { "ID" => text_string("corner") }), ("TH", dictionary! { "ID" => text_string("column") })],
        &[("TH", dictionary! { "ID" => text_string("row") }), ("TD", dictionary! { "Headers" => vec![text_string("column"), text_string("row")] })],
    ]);
    "struct-table-headers-ids-partial" => "a table where one data cell names no headers and the corner header cell has no /Scope", || table(&[
        &[("TH", dictionary! { "ID" => text_string("corner") }), ("TH", dictionary! { "ID" => text_string("column") })],
        &[("TH", dictionary! { "ID" => text_string("row") }), ("TD", dictionary! { "Headers" => vec![text_string("column"), text_string("row")] })],
        &[("TD", dictionary! {}), ("TD", dictionary! { "Headers" => vec![text_string("column")] })],
    ]);
    "struct-table-headers-unknown" => "a table whose data cell names a header that does not exist", || table(&[
        &[("TH", dictionary! { "ID" => text_string("column") })],
        &[("TD", dictionary! { "Headers" => vec![text_string("other")] })],
    ]);
    "struct-table-headers-data-cell" => "a table whose last data cell names a header cell and, as another header, a data cell; a header cell names one that does not exist", || table(&[
        &[("TH", dictionary! { "ID" => text_string("column"), "Scope" => "Column", "Headers" => vec![text_string("other")] }), ("TH", dictionary! { "Scope" => "Column" })],
        &[("TD", dictionary! { "ID" => text_string("first") }), ("TD", dictionary! { "Headers" => vec![text_string("column"), text_string("first")] })],
    ]);
    "struct-table-rowspan-huge" => "a table cell that spans four billion rows", || table(&[
        &[("TH", dictionary! { "Scope" => "Column", "RowSpan" => 4_000_000_000_i64 }), ("TH", dictionary! { "Scope" => "Column" })],
        &[("TD", dictionary! {})],
    ]);
    "struct-table-spans-overflow" => "table cells whose spans are the largest and smallest integers", || table(&[
        &[("TH", dictionary! { "Scope" => "Column", "RowSpan" => i64::MAX, "ColSpan" => i64::MAX }), ("TH", dictionary! { "Scope" => "Column", "ColSpan" => i64::MAX })],
        &[("TD", dictionary! { "RowSpan" => i64::MAX }), ("TD", dictionary! { "RowSpan" => i64::MIN, "ColSpan" => i64::MIN })],
    ]);
    "struct-table-ok" => "a 2 x 2 table with a header row (TH /Scope /Column)", || {
        let mut d = basic(); let t = d.elem(None, "Table");
        for (r, y) in [(0, 620.0), (1, 600.0)] { let tr = d.elem(Some(t), "TR"); for c in 0..2 {
            let cell = d.elem(Some(tr), if r == 0 { "TH" } else { "TD" }); if r == 0 { d.set(cell, "A", dictionary! { "O" => "Table", "Scope" => "Column" }); }
            d.text(cell, 0, 72.0 + 120.0 * c as f32, y, 12.0, if r == 0 { "Head" } else { "Cell" }); } }
        d.finish()
    };
    "struct-table-th-scope-other" => "a 2 x 2 table whose first header cell has a non-standard /Scope value /Diagonal (ISO 32000-1, Table 348)", || {
        let mut d = basic(); let t = d.elem(None, "Table");
        for (r, y) in [(0, 620.0), (1, 600.0)] { let tr = d.elem(Some(t), "TR"); for c in 0..2 {
            let cell = d.elem(Some(tr), if r == 0 { "TH" } else { "TD" }); if r == 0 { d.set(cell, "A", dictionary! { "O" => "Table", "Scope" => if c == 0 { "Diagonal" } else { "Column" } }); }
            d.text(cell, 0, 72.0 + 120.0 * c as f32, y, 12.0, if r == 0 { "Head" } else { "Cell" }); } }
        d.finish()
    };
    "struct-table-title-row" => "a table whose first row is a title in one cell without a ColSpan, above four rows of three cells", || {
        let mut d = basic(); let t = d.elem(None, "Table"); let mut y = 630.0;
        for cells in [1, 3, 3, 3, 3] {
            let tr = d.elem(Some(t), "TR");
            for c in 0..cells { let td = d.elem(Some(tr), "TD"); d.text(td, 0, 72.0 + 120.0 * c as f32, y, 10.0, "Cell"); }
            y -= 14.0;
        }
        d.finish()
    };
    "struct-table-irregular" => "a table whose second row has one cell fewer", || {
        let mut d = basic(); let t = d.elem(None, "Table");
        for (r, y) in [(0, 620.0), (1, 600.0)] { let tr = d.elem(Some(t), "TR"); for c in 0..(2 - r) {
            let cell = d.elem(Some(tr), if r == 0 { "TH" } else { "TD" }); if r == 0 { d.set(cell, "A", dictionary! { "O" => "Table", "Scope" => "Column" }); }
            d.text(cell, 0, 72.0 + 120.0 * c as f32, y, 12.0, "Cell"); } }
        d.finish()
    };
    "struct-table-missing-row-span" => "a table where a cell visually covers two rows above an empty placeholder cell without declaring /RowSpan", || {
        let mut d = basic();
        let t = d.elem(None, "Table");
        let tr0 = d.elem(Some(t), "TR");
        let td00 = d.elem(Some(tr0), "TD");
        let box_mcid = d.mcid(td00, 0);
        d.draw(0, &format!("/Span <</MCID {box_mcid}>> BDC q 0.92 0.92 0.92 rg 66 548 48 112 re f Q EMC"));
        d.text(td00, 0, 82.0, 598.0, 12.0, "1");
        let td01 = d.elem(Some(tr0), "TD");
        d.text(td01, 0, 124.0, 636.0, 12.0, "Question about agile procurement methods.");
        d.text(td01, 0, 124.0, 620.0, 12.0, "How do teams define clear outcomes?");
        let tr1 = d.elem(Some(t), "TR");
        let _td10_empty = d.elem(Some(tr1), "TD");
        let td11 = d.elem(Some(tr1), "TD");
        d.text(td11, 0, 124.0, 578.0, 12.0, "Answer explaining iterative delivery.");
        d.text(td11, 0, 124.0, 562.0, 12.0, "Agencies focus on measurable user value.");
        d.finish()
    };
    "struct-table-missing-row-span-controls" => "valid tables that must not trigger table-shape/missing-row-span: declared /RowSpan 2, unspanned cell above an empty cell, and a full-table background rect", || {
        let mut d = basic();
        // 1. Properly declared /RowSpan 2.
        let t1 = d.elem(None, "Table");
        let tr0 = d.elem(Some(t1), "TR");
        let td00 = d.elem(Some(tr0), "TD");
        d.set(td00, "A", dictionary! { "O" => "Table", "RowSpan" => 2 });
        let id1 = d.mcid(td00, 0);
        d.draw(0, &format!("/Span <</MCID {id1}>> BDC q 0.92 0.92 0.92 rg 66 600 48 100 re f Q EMC"));
        d.text(td00, 0, 82.0, 646.0, 12.0, "1");
        let td01 = d.elem(Some(tr0), "TD");
        d.text(td01, 0, 124.0, 672.0, 12.0, "Question one");
        let tr1 = d.elem(Some(t1), "TR");
        let td11 = d.elem(Some(tr1), "TD");
        d.text(td11, 0, 124.0, 616.0, 12.0, "Answer one");

        // 2. Normal unspanned cell above a legitimately empty cell in row 2.
        let t2 = d.elem(None, "Table");
        let r0 = d.elem(Some(t2), "TR");
        let c00 = d.elem(Some(r0), "TD");
        d.text(c00, 0, 72.0, 520.0, 12.0, "North");
        let c01 = d.elem(Some(r0), "TD");
        d.text(c01, 0, 160.0, 520.0, 12.0, "10 units");
        let r1 = d.elem(Some(t2), "TR");
        let _c10 = d.elem(Some(r1), "TD");
        let c11 = d.elem(Some(r1), "TD");
        d.text(c11, 0, 160.0, 496.0, 12.0, "12 units");

        // 3. Full-table background rect overlapping sibling columns horizontally.
        let t3 = d.elem(None, "Table");
        let w0 = d.elem(Some(t3), "TR");
        let wc00 = d.elem(Some(w0), "TD");
        let wid = d.mcid(wc00, 0);
        d.draw(0, &format!("/Span <</MCID {wid}>> BDC q 0.95 0.95 0.95 rg 66 360 320 80 re f Q EMC"));
        d.text(wc00, 0, 72.0, 412.0, 12.0, "Group");
        let wc01 = d.elem(Some(w0), "TD");
        d.text(wc01, 0, 160.0, 412.0, 12.0, "First item");
        let w1 = d.elem(Some(t3), "TR");
        let _wc10 = d.elem(Some(w1), "TD");
        let wc11 = d.elem(Some(w1), "TD");
        d.text(wc11, 0, 160.0, 376.0, 12.0, "Second item");
        d.finish()
    };
    "struct-table-split-rows" => "a table where wrapped lines of a multi-line description cell are tagged as separate TR rows above empty leading columns", || {
        let mut d = basic();
        let t = d.elem(None, "Table");
        let htr = d.elem(Some(t), "TR");
        for (x, label) in [(72.0, "Project"), (172.0, "Region"), (260.0, "Progress and updates")] {
            let th = d.elem(Some(htr), "TH");
            d.set(th, "A", dictionary! { "O" => "Table", "Scope" => "Column" });
            d.text(th, 0, x, 660.0, 10.0, label);
        }
        let rows: &[(&str, &str, &str, f32)] = &[
            ("North Basin", "North", "Building foundations concluded and civil", 640.0),
            ("", "", "works are ongoing with steel structure", 627.0),
            ("", "", "and equipment being received on site.", 614.0),
            ("South Ridge", "South", "Commissioning of the turbine hall is in", 594.0),
            ("", "", "progress ahead of the winter milestone.", 581.0),
        ];
        for &(c0, c1, c2, y) in rows {
            let tr = d.elem(Some(t), "TR");
            for (x, txt) in [(72.0, c0), (172.0, c1), (260.0, c2)] {
                let td = d.elem(Some(tr), "TD");
                if !txt.is_empty() {
                    d.text(td, 0, x, y, 10.0, txt);
                }
            }
        }
        d.finish()
    };
    "struct-table-split-rows-controls" => "valid tables that must not trigger table-shape/split-rows: indented lowercase budget sub-items with numeric columns, properly wrapped single-cell rows, and separate sentences", || {
        let mut d = basic();
        // 1. Indented lowercase sub-items in column 0 with their own numbers in columns 1-2.
        let t1 = d.elem(None, "Table");
        let h1 = d.elem(Some(t1), "TR");
        for (x, label) in [(72.0, "Transfer Details"), (320.0, "Within"), (400.0, "Out")] {
            let th = d.elem(Some(h1), "TH");
            d.set(th, "A", dictionary! { "O" => "Table", "Scope" => "Column" });
            d.text(th, 0, x, 660.0, 10.0, label);
        }
        for &(x0, c0, c1, c2, y) in &[
            (72.0, "Department of Finance", "0.9", "-56.2", 642.0),
            (96.0, "for outstanding agency payments", "", "-2.2", 629.0),
            (96.0, "for payment of recurring payroll services", "", "-1.8", 616.0),
            (96.0, "to settle regional construction contract", "", "-0.8", 603.0),
        ] {
            let tr = d.elem(Some(t1), "TR");
            let td0 = d.elem(Some(tr), "TD");
            d.text(td0, 0, x0, y, 10.0, c0);
            let td1 = d.elem(Some(tr), "TD");
            if !c1.is_empty() {
                d.text(td1, 0, 320.0, y, 10.0, c1);
            }
            let td2 = d.elem(Some(tr), "TD");
            if !c2.is_empty() {
                d.text(td2, 0, 400.0, y, 10.0, c2);
            }
        }
        // 2. Normal multi-line cell properly kept inside one TD per row.
        let t2 = d.elem(None, "Table");
        let h2 = d.elem(Some(t2), "TR");
        for (x, label) in [(72.0, "Project"), (172.0, "Region"), (260.0, "Progress")] {
            let th = d.elem(Some(h2), "TH");
            d.set(th, "A", dictionary! { "O" => "Table", "Scope" => "Column" });
            d.text(th, 0, x, 560.0, 10.0, label);
        }
        let r2 = d.elem(Some(t2), "TR");
        let a0 = d.elem(Some(r2), "TD");
        d.text(a0, 0, 72.0, 540.0, 10.0, "North Basin");
        let a1 = d.elem(Some(r2), "TD");
        d.text(a1, 0, 172.0, 540.0, 10.0, "North");
        let a2 = d.elem(Some(r2), "TD");
        d.text(a2, 0, 260.0, 540.0, 10.0, "Building foundations concluded and civil");
        d.text(a2, 0, 260.0, 527.0, 10.0, "works are ongoing with steel structure.");
        d.finish()
    };
    "struct-table-headers-outside" => "a table whose header row leaves two TH cells blank while non-table paragraphs immediately above the table align over those columns as column headers", || {
        let mut d = basic();
        // Out-of-table column header band sitting immediately above TR[0].
        for (x, txt) in [
            (215.0, "(2) Account ID"),
            (315.0, "(3) Relation"),
            (415.0, "(4) Eligibility"),
        ] {
            let p = d.elem(None, "P");
            d.text(p, 0, x, 668.0, 9.0, txt);
        }
        let t = d.elem(None, "Table");
        let htr = d.elem(Some(t), "TR");
        for (x, txt) in [
            (72.0, "(1) Full name"),
            (235.0, " "),
            (335.0, " "),
            (415.0, "Credit A"),
            (490.0, "Credit B"),
        ] {
            let th = d.elem(Some(htr), "TH");
            d.set(th, "A", dictionary! { "O" => "Table", "Scope" => "Column" });
            d.text(th, 0, x, 655.0, 9.0, txt);
        }
        for (y, row) in [
            (
                638.0,
                ["Alice Rivera", "100-44-2001-01", "Dependent child", "Yes", "No"],
            ),
            (
                622.0,
                ["David Rivera", "100-44-2002-02", "Dependent child", "No", "Yes"],
            ),
        ] {
            let tr = d.elem(Some(t), "TR");
            for (x, val) in [
                (72.0, row[0]),
                (210.0, row[1]),
                (310.0, row[2]),
                (415.0, row[3]),
                (490.0, row[4]),
            ] {
                let td = d.elem(Some(tr), "TD");
                d.text(td, 0, x, y, 9.0, val);
            }
        }
        d.finish()
    };
    "struct-table-headers-outside-controls" => "valid tables that must not trigger header-cells/outside-table: populated TH row below a single title paragraph, and a table with only one blank corner TH above an empty corner", || {
        let mut d = basic();
        // 1. Single caption-like title paragraph above a properly headed table.
        let title = d.elem(None, "P");
        d.text(title, 0, 72.0, 672.0, 10.0, "Table 1. Dependents summary");
        let t1 = d.elem(None, "Table");
        let h1 = d.elem(Some(t1), "TR");
        for (x, txt) in [
            (72.0, "Name"),
            (210.0, "Account ID"),
            (310.0, "Relation"),
        ] {
            let th = d.elem(Some(h1), "TH");
            d.set(th, "A", dictionary! { "O" => "Table", "Scope" => "Column" });
            d.text(th, 0, x, 656.0, 9.0, txt);
        }
        let r1 = d.elem(Some(t1), "TR");
        for (x, txt) in [(72.0, "Alice"), (210.0, "100-44-2001"), (310.0, "Child")] {
            let td = d.elem(Some(r1), "TD");
            d.text(td, 0, x, 640.0, 9.0, txt);
        }

        // 2. Side-by-side labels above a table whose TH cells are all properly populated.
        for (x, txt) in [(215.0, "Group A"), (315.0, "Group B")] {
            let p = d.elem(None, "P");
            d.text(p, 0, x, 588.0, 9.0, txt);
        }
        let t2 = d.elem(None, "Table");
        let h2 = d.elem(Some(t2), "TR");
        for (x, txt) in [(72.0, "Metric"), (210.0, "Q1"), (310.0, "Q2")] {
            let th = d.elem(Some(h2), "TH");
            d.set(th, "A", dictionary! { "O" => "Table", "Scope" => "Column" });
            d.text(th, 0, x, 574.0, 9.0, txt);
        }
        let r2 = d.elem(Some(t2), "TR");
        for (x, txt) in [(72.0, "Revenue"), (210.0, "120"), (310.0, "140")] {
            let td = d.elem(Some(r2), "TD");
            d.text(td, 0, x, 558.0, 9.0, txt);
        }
        d.finish()
    };
    "struct-table-group-row-td" => "a multi-column table with column TH headers and two full-width bold spanning TD group rows above regular data rows", || {
        let mut d = basic();
        let bold = text_contrast::named_font(&mut d, "PaveBox-Bold", 700);
        d.add_font(0, "B", bold);
        let t = d.elem(None, "Table");
        let h = d.elem(Some(t), "TR");
        for (x, txt) in [(72.0, "Plan"), (200.0, "Rate"), (300.0, "APR"), (400.0, "Fee")] {
            let th = d.elem(Some(h), "TH");
            d.set(th, "A", dictionary! { "O" => "Table", "Scope" => "Column" });
            d.text_in(th, 0, "B", x, 660.0, 10.0, &pdf_str(txt));
        }
        let g1 = d.elem(Some(t), "TR");
        let g1_td = d.elem(Some(g1), "TD");
        d.set(g1_td, "A", dictionary! { "O" => "Table", "ColSpan" => 4 });
        d.text_in(g1_td, 0, "B", 72.0, 640.0, 10.0, &pdf_str("Standard"));
        let r1 = d.elem(Some(t), "TR");
        for (x, txt) in [(72.0, "Variable"), (200.0, "5.37%"), (300.0, "5.51%"), (400.0, "None")] {
            let td = d.elem(Some(r1), "TD");
            d.text(td, 0, x, 622.0, 10.0, txt);
        }
        let g2 = d.elem(Some(t), "TR");
        let g2_td = d.elem(Some(g2), "TD");
        d.set(g2_td, "A", dictionary! { "O" => "Table", "ColSpan" => 4 });
        d.text_in(g2_td, 0, "B", 72.0, 602.0, 10.0, &pdf_str("Package"));
        let r2 = d.elem(Some(t), "TR");
        for (x, txt) in [(72.0, "Fixed"), (200.0, "4.89%"), (300.0, "5.10%"), (400.0, "Low")] {
            let td = d.elem(Some(r2), "TD");
            d.text(td, 0, x, 584.0, 10.0, txt);
        }
        d.finish()
    };
    "struct-table-group-row-td-controls" => "valid tables that must not trigger header-cells/group-row: spanning group rows properly tagged as TH, regular-weight spanning note rows, and a single bold banner with a Total footer row", || {
        let mut d = basic();
        let bold = text_contrast::named_font(&mut d, "PaveBox-Bold", 700);
        d.add_font(0, "B", bold);

        // 1. Spanning group rows properly tagged as TH.
        let t1 = d.elem(None, "Table");
        let h1 = d.elem(Some(t1), "TR");
        for (x, txt) in [(72.0, "Plan"), (200.0, "Rate"), (300.0, "APR")] {
            let th = d.elem(Some(h1), "TH");
            d.set(th, "A", dictionary! { "O" => "Table", "Scope" => "Column" });
            d.text_in(th, 0, "B", x, 700.0, 10.0, &pdf_str(txt));
        }
        for (y_g, y_r, label) in [(682.0, 666.0, "Standard"), (648.0, 632.0, "Package")] {
            let g = d.elem(Some(t1), "TR");
            let th = d.elem(Some(g), "TH");
            d.set(th, "A", dictionary! { "O" => "Table", "ColSpan" => 3, "Scope" => "Row" });
            d.text_in(th, 0, "B", 72.0, y_g, 10.0, &pdf_str(label));
            let r = d.elem(Some(t1), "TR");
            for (x, txt) in [(72.0, "Option A"), (200.0, "4.5%"), (300.0, "4.7%")] {
                let td = d.elem(Some(r), "TD");
                d.text(td, 0, x, y_r, 10.0, txt);
            }
        }

        // 2. Two regular-weight spanning note rows (not bold).
        let t2 = d.elem(None, "Table");
        let h2 = d.elem(Some(t2), "TR");
        for (x, txt) in [(72.0, "Plan"), (200.0, "Rate"), (300.0, "APR")] {
            let th = d.elem(Some(h2), "TH");
            d.set(th, "A", dictionary! { "O" => "Table", "Scope" => "Column" });
            d.text_in(th, 0, "B", x, 580.0, 10.0, &pdf_str(txt));
        }
        for (y_g, y_r, label) in [
            (562.0, 546.0, "Regular note row one"),
            (528.0, 512.0, "Regular note row two"),
        ] {
            let g = d.elem(Some(t2), "TR");
            let td = d.elem(Some(g), "TD");
            d.set(td, "A", dictionary! { "O" => "Table", "ColSpan" => 3 });
            d.text(td, 0, 72.0, y_g, 10.0, label);
            let r = d.elem(Some(t2), "TR");
            for (x, txt) in [(72.0, "Option B"), (200.0, "4.2%"), (300.0, "4.4%")] {
                let td = d.elem(Some(r), "TD");
                d.text(td, 0, x, y_r, 10.0, txt);
            }
        }

        // 3. Only one bold spanning row plus a bold Total footer row at bottom.
        let t3 = d.elem(None, "Table");
        let h3 = d.elem(Some(t3), "TR");
        for (x, txt) in [(72.0, "Plan"), (200.0, "Rate"), (300.0, "APR")] {
            let th = d.elem(Some(h3), "TH");
            d.set(th, "A", dictionary! { "O" => "Table", "Scope" => "Column" });
            d.text_in(th, 0, "B", x, 460.0, 10.0, &pdf_str(txt));
        }
        let g3 = d.elem(Some(t3), "TR");
        let g3_td = d.elem(Some(g3), "TD");
        d.set(g3_td, "A", dictionary! { "O" => "Table", "ColSpan" => 3 });
        d.text_in(g3_td, 0, "B", 72.0, 442.0, 10.0, &pdf_str("Single Section"));
        let r3 = d.elem(Some(t3), "TR");
        for (x, txt) in [(72.0, "Option C"), (200.0, "3.9%"), (300.0, "4.1%")] {
            let td = d.elem(Some(r3), "TD");
            d.text(td, 0, x, 426.0, 10.0, txt);
        }
        let tot = d.elem(Some(t3), "TR");
        let tot_td = d.elem(Some(tot), "TD");
        d.set(tot_td, "A", dictionary! { "O" => "Table", "ColSpan" => 3 });
        d.text_in(tot_td, 0, "B", 72.0, 408.0, 10.0, &pdf_str("Total Summary"));
        d.finish()
    };
    "struct-table-row-header-column" => "a headerless 2-column key-value table whose left column of bold colon-terminated row labels is tagged as TD instead of TH beside regular values and one empty value row", || {
        let mut d = basic();
        let bold = text_contrast::named_font(&mut d, "PaveBox-Bold", 700);
        d.add_font(0, "B", bold);
        let t = d.elem(None, "Table");
        for (i, (label, val)) in [
            ("Organization Name:", Some("Acme Systems")),
            ("Part Number:", Some("AC-9000")),
            ("Hardware Version:", None),
            ("Firmware Version:", Some("2.4.1")),
        ]
        .into_iter()
        .enumerate()
        {
            let y = 660.0 - 18.0 * i as f32;
            let tr = d.elem(Some(t), "TR");
            let td_l = d.elem(Some(tr), "TD");
            d.text_in(td_l, 0, "B", 72.0, y, 10.0, &pdf_str(label));
            let td_r = d.elem(Some(tr), "TD");
            if let Some(v) = val {
                d.text(td_r, 0, 220.0, y, 10.0, v);
            }
        }
        d.finish()
    };
    "struct-table-row-header-column-controls" => "valid tables that must not trigger header-cells/row-column: row headers tagged as TH, non-bold labels, labels without colons, bold values, and a two-row table", || {
        let mut d = basic();
        let bold = text_contrast::named_font(&mut d, "PaveBox-Bold", 700);
        d.add_font(0, "B", bold);

        // 1. Properly tagged TH row headers.
        let t1 = d.elem(None, "Table");
        for (i, (label, val)) in [
            ("Organization Name:", "Acme Systems"),
            ("Part Number:", "AC-9000"),
            ("Firmware Version:", "2.4.1"),
        ]
        .into_iter()
        .enumerate()
        {
            let y = 700.0 - 16.0 * i as f32;
            let tr = d.elem(Some(t1), "TR");
            let th = d.elem(Some(tr), "TH");
            d.set(th, "A", dictionary! { "O" => "Table", "Scope" => "Row" });
            d.text_in(th, 0, "B", 72.0, y, 10.0, &pdf_str(label));
            let td = d.elem(Some(tr), "TD");
            d.text(td, 0, 220.0, y, 10.0, val);
        }

        // 2. Non-bold left column.
        let t2 = d.elem(None, "Table");
        for (i, (label, val)) in [
            ("Organization Name:", "Acme Systems"),
            ("Part Number:", "AC-9000"),
            ("Firmware Version:", "2.4.1"),
        ]
        .into_iter()
        .enumerate()
        {
            let y = 620.0 - 16.0 * i as f32;
            let tr = d.elem(Some(t2), "TR");
            let td_l = d.elem(Some(tr), "TD");
            d.text(td_l, 0, 72.0, y, 10.0, label);
            let td_r = d.elem(Some(tr), "TD");
            d.text(td_r, 0, 220.0, y, 10.0, val);
        }

        // 3. Bold labels without trailing colons.
        let t3 = d.elem(None, "Table");
        for (i, (label, val)) in [
            ("Organization Name", "Acme Systems"),
            ("Part Number", "AC-9000"),
            ("Firmware Version", "2.4.1"),
        ]
        .into_iter()
        .enumerate()
        {
            let y = 540.0 - 16.0 * i as f32;
            let tr = d.elem(Some(t3), "TR");
            let td_l = d.elem(Some(tr), "TD");
            d.text_in(td_l, 0, "B", 72.0, y, 10.0, &pdf_str(label));
            let td_r = d.elem(Some(tr), "TD");
            d.text(td_r, 0, 220.0, y, 10.0, val);
        }

        // 4. Both columns bold.
        let t4 = d.elem(None, "Table");
        for (i, (label, val)) in [
            ("Organization Name:", "Acme Systems"),
            ("Part Number:", "AC-9000"),
            ("Firmware Version:", "2.4.1"),
        ]
        .into_iter()
        .enumerate()
        {
            let y = 460.0 - 16.0 * i as f32;
            let tr = d.elem(Some(t4), "TR");
            let td_l = d.elem(Some(tr), "TD");
            d.text_in(td_l, 0, "B", 72.0, y, 10.0, &pdf_str(label));
            let td_r = d.elem(Some(tr), "TD");
            d.text_in(td_r, 0, "B", 220.0, y, 10.0, &pdf_str(val));
        }

        // 5. Only two rows.
        let t5 = d.elem(None, "Table");
        for (i, (label, val)) in [
            ("Organization Name:", "Acme Systems"),
            ("Part Number:", "AC-9000"),
        ]
        .into_iter()
        .enumerate()
        {
            let y = 380.0 - 16.0 * i as f32;
            let tr = d.elem(Some(t5), "TR");
            let td_l = d.elem(Some(tr), "TD");
            d.text_in(td_l, 0, "B", 72.0, y, 10.0, &pdf_str(label));
            let td_r = d.elem(Some(tr), "TD");
            d.text(td_r, 0, 220.0, y, 10.0, val);
        }
        d.finish()
    };
    "struct-table-th-no-scope" => "a table with header cells in the first row and column, no Scope or Headers", || {
        let mut d = basic(); let t = d.elem(None, "Table");
        for (r, y) in [(0, 620.0), (1, 600.0), (2, 580.0)] { let tr = d.elem(Some(t), "TR"); for c in 0..3 {
            let cell = d.elem(Some(tr), if r == 0 || c == 0 { "TH" } else { "TD" }); d.text(cell, 0, 72.0 + 120.0 * c as f32, y, 12.0, "Cell"); } }
        d.finish()
    };
    "struct-table-th-empty-corner" => "a table without Scope whose header cells are in the first row and column, with an empty data cell in the corner (WCAG technique PDF6)", || {
        let mut d = basic(); let t = d.elem(None, "Table");
        for r in 0..3 { let tr = d.elem(Some(t), "TR"); for c in 0..3 {
            let is_header = (r == 0) != (c == 0);
            let cell = d.elem(Some(tr), if is_header { "TH" } else { "TD" });
            d.text(cell, 0, 72.0 + 120.0 * c as f32, 620.0 - 20.0 * r as f32, 12.0, if r + c == 0 { " " } else { "Cell" }); } }
        d.finish()
    };
    "struct-table-th-nonstruct" => "a table without Scope whose header row and first data cell are each in a NonStruct element (ISO 32000-1, Table 333)", || {
        let mut d = basic(); let t = d.elem(None, "Table");
        for r in 0..3 {
            let above = if r == 0 { d.elem(Some(t), "NonStruct") } else { t };
            let tr = d.elem(Some(above), "TR");
            for c in 0..3 {
                let above = if r == 1 && c == 0 { d.elem(Some(tr), "NonStruct") } else { tr };
                let cell = d.elem(Some(above), if r == 0 { "TH" } else { "TD" });
                d.text(cell, 0, 72.0 + 120.0 * c as f32, 620.0 - 20.0 * r as f32, 12.0, "Cell");
            }
        }
        d.finish()
    };
    "struct-table-th-places" => "a table without Scope and Headers: a header row, a header cell that spans two rows and starts them, a title across the table, and a header cell between data cells", || {
        let (th, td) = (("TH", dictionary! {}), ("TD", dictionary! {}));
        table(&[
            &[th.clone(), th.clone(), th.clone()],
            &[("TH", dictionary! { "RowSpan" => 2 }), td.clone(), td.clone()],
            &[td.clone(), td.clone()],
            &[("TH", dictionary! { "ColSpan" => 3 })],
            &[td.clone(), th, td],
        ])
    };
    "struct-attribute-classes" => "a table and a figure whose attributes come from classes (/C and /ClassMap): the scope and span of a header cell and the bounding box; one data cell overrides the span of its class, and one header cell has an object for each attribute, the last a stream", || {
        let mut d = basic();
        d.class_map.set("column", dictionary! { "O" => "Table", "Scope" => "Column" });
        d.class_map.set("wide", dictionary! { "O" => "Table", "ColSpan" => 2 });
        d.class_map.set("picture", vec![dictionary! { "O" => "Layout", "Placement" => "Block" }.into(), dictionary! { "O" => "Layout", "BBox" => rect([72.0, 400.0, 172.0, 500.0]) }.into()]);
        let scope = d.d.add_object(lopdf::Stream::new(dictionary! { "O" => "Table", "Scope" => "Column", "ColSpan" => Object::Null }, vec![]));
        let t = d.elem(None, "Table");
        for (r, columns) in [(0, 2), (1, 3), (2, 3)] { let tr = d.elem(Some(t), "TR"); for c in 0..columns {
            let cell = d.elem(Some(tr), if r == 0 { "TH" } else { "TD" });
            match (r, c) {
                (0, 0) => d.set(cell, "C", vec![name("column"), name("wide")]),
                (0, 1) => d.set(cell, "A", vec![dictionary! { "O" => "Table", "ColSpan" => 2 }.into(), dictionary! { "O" => "Table", "ColSpan" => 1 }.into(), scope.into()]),
                (2, 0) => { d.set(cell, "C", name("wide")); d.set(cell, "A", dictionary! { "O" => "Table", "ColSpan" => 1 }); }
                _ => {}
            }
            d.text(cell, 0, 72.0 + 120.0 * c as f32, 620.0 - 20.0 * r as f32, 12.0, "Cell"); } }
        let f = d.figure(None, 0, 72.0, 400.0, Some("A blue square")); d.set(f, "A", dictionary! { "O" => "Layout", "Placement" => "Block" }); d.set(f, "C", name("picture"));
        d.finish()
    };
    "struct-table-one-row" => "a table of one row of data cells", || {
        let mut d = basic(); let t = d.elem(None, "Table"); let tr = d.elem(Some(t), "TR");
        for c in 0..2 { let cell = d.elem(Some(tr), "TD"); d.text(cell, 0, 72.0 + 120.0 * c as f32, 620.0, 12.0, "Cell"); }
        d.finish()
    };
    "struct-td-outside-table" => "a TD directly under the Document element", || {
        let mut d = basic(); let td = d.elem(None, "TD"); d.text(td, 0, 72.0, 620.0, 12.0, "Loose cell"); d.finish()
    };
    "struct-toc-ok" => "a TOC entry holding a Link to the heading", || {
        let mut d = basic(); let toc = d.elem(None, "TOC"); let toci = d.elem(Some(toc), "TOCI"); let l = d.elem(Some(toci), "Link");
        d.text(l, 0, 72.0, 620.0, 12.0, "ADA fixture");
        let page = d.pages[0];
        d.annot(0, dictionary! { "Subtype" => "Link", "Rect" => rect([72.0, 618.0, 160.0, 634.0]), "Contents" => text_string("ADA fixture"), "Border" => vec![0.into(), 0.into(), 0.into()],
            "Dest" => vec![page.into(), "XYZ".into(), 72.into(), 724.into(), 0.into()] }, Some(l));
        d.finish()
    };
    "struct-toci-no-link" => "a TOC entry with text and no Link", || {
        let mut d = basic(); let toc = d.elem(None, "TOC"); let toci = d.elem(Some(toc), "TOCI"); d.text(toci, 0, 72.0, 620.0, 12.0, "ADA fixture"); d.finish()
    };
    "struct-toci-two-links" => "a TOC entry with two Links", || {
        let mut d = basic(); let toc = d.elem(None, "TOC"); let toci = d.elem(Some(toc), "TOCI"); let page = d.pages[0];
        for (x, w) in [(72.0, "ADA"), (130.0, "fixture")] { let l = d.elem(Some(toci), "Link"); d.text(l, 0, x, 620.0, 12.0, w);
            d.annot(0, dictionary! { "Subtype" => "Link", "Rect" => rect([x, 618.0, x + 50.0, 634.0]), "Contents" => text_string(w), "Border" => vec![0.into(), 0.into(), 0.into()],
                "Dest" => vec![page.into(), "XYZ".into(), 72.into(), 724.into(), 0.into()] }, Some(l)); }
        d.finish()
    };
    "struct-note-no-id" => "a Note (footnote) without /ID, label or referring link", || {
        let mut d = basic(); let n = d.elem(None, "Note"); d.text(n, 0, 72.0, 100.0, 9.0, "1 A footnote."); d.finish()
    };
    "struct-note-in-p" => "a Note inside a paragraph, with /ID", || {
        let mut d = basic(); let p = d.para(None, 0, 620.0, "Text with a note."); let n = d.elem(Some(p), "Note"); d.set(n, "ID", text_string("note1"));
        d.text(n, 0, 72.0, 100.0, 9.0, "1 A footnote."); d.finish()
    };
    "struct-formula-no-unicode" => "a formula with alternate text, in a font whose characters have no Unicode value (ISO 14289-1, 7.7 and 7.21.7)", || {
        let mut d = basic(); let f = d.type3_font(["g1", "g2", "g3"], false); d.add_font(0, "T3", f);
        let formula = d.elem(None, "Formula"); d.set(formula, "Alt", text_string("a plus b")); d.text_in(formula, 0, "T3", 72.0, 620.0, 12.0, "(ABC)"); d.finish()
    };
    "struct-formula-no-alt" => "a Formula without alternate text", || {
        let mut d = basic(); let p = d.elem(None, "P"); let f = d.elem(Some(p), "Formula"); d.text(f, 0, 72.0, 620.0, 12.0, "E = mc2"); d.finish()
    };
    "math-tagging-plain-text" => "paragraphs containing mathematical formulas typeset in CambriaMath with subscripts or Mathematical Alphanumeric equations tagged as plain P instead of Formula", math_tagging_plain_text;
    "math-tagging-plain-text-controls" => "valid formula and math-symbol controls: tagged Formula with /Alt, paragraph with /ActualText, single CambriaMath comparison/tolerance/UI symbols in prose, and regular-font chemical formula", math_tagging_plain_text_controls;
    "struct-replacement-blank" => "two Figures and a Formula whose only text alternative is a blank /ActualText, the second Figure without /BBox", || {
        let mut d = basic();
        let figure = d.figure(None, 0, 72.0, 450.0, None); d.set(figure, "ActualText", text_string(""));
        let figure = d.figure(None, 0, 200.0, 450.0, None); d.set(figure, "ActualText", text_string(" ")); d.set(figure, "A", dictionary! { "O" => "Layout", "Placement" => "Block" });
        let p = d.elem(None, "P"); let formula = d.elem(Some(p), "Formula"); d.set(formula, "ActualText", text_string("")); d.text(formula, 0, 72.0, 620.0, 12.0, "E = mc2");
        d.finish()
    };
    "struct-replacement-text" => "a Figure and a Formula whose text alternative is an /ActualText", || {
        let mut d = basic();
        let figure = d.figure(None, 0, 72.0, 450.0, None); d.set(figure, "ActualText", text_string("Stop"));
        let p = d.elem(None, "P"); let formula = d.elem(Some(p), "Formula"); d.set(formula, "ActualText", text_string("E = mc2")); d.text(formula, 0, 72.0, 620.0, 12.0, "E = mc2");
        d.finish()
    };
    "struct-link-no-name" => "links without a description whose Link elements hold no text: only the annotation, a drawn square, a Span with a blank /ActualText over the text", || {
        let mut d = basic();
        for (i, y) in [600.0, 560.0, 520.0].into_iter().enumerate() {
            let p = d.para(None, 0, y + 14.0, "Text before the link."); let l = d.elem(Some(p), "Link");
            if i == 1 { let mcid = d.mcid(l, 0); d.draw(0, &format!("/Link <</MCID {mcid}>> BDC 0 0 1 rg 72 {y} 12 12 re f 0 g EMC")); }
            if i == 2 { let s = d.elem(Some(l), "Span"); d.set(s, "ActualText", text_string(" ")); d.text(s, 0, 72.0, y, 12.0, "Link"); }
            link_annotation(&mut d, l, y);
        }
        d.finish()
    };
    "struct-link-named" => "links without a description that have a name: from a text, a Figure with /Alt, the /Alt of the marked content, the /Alt of the paragraph", || {
        let mut d = basic();
        link(&mut d, 640.0, "Example", None);
        let p = d.elem(None, "P"); let l = d.elem(Some(p), "Link"); d.figure(Some(l), 0, 72.0, 500.0, Some("Example")); link_annotation(&mut d, l, 500.0);
        for (y, on_content) in [(460.0, true), (420.0, false)] {
            let p = d.elem(None, "P"); let l = d.elem(Some(p), "Link"); let mcid = d.mcid(l, 0);
            let alt = if on_content { "/Alt (Example)" } else { "" };
            d.draw(0, &format!("/Link <</MCID {mcid} {alt}>> BDC 72 {y} 12 12 re f EMC"));
            if !on_content { d.set(p, "Alt", text_string("Example")); }
            link_annotation(&mut d, l, y);
        }
        d.finish()
    };
    "content-image-in-text" => "images in paragraphs without a Figure: alone, and the image in a link without a description after its text", || {
        let mut d = basic();
        let p = d.elem(None, "P"); tagged_image(&mut d, p, "", [72.0, 420.0, 200.0, 200.0]);
        let l = link(&mut d, 390.0, "Example", None); tagged_image(&mut d, l, "", [140.0, 385.0, 20.0, 20.0]);
        d.finish()
    };
    "content-image-in-text-ok" => "images in paragraphs that need no Figure: with /Alt or /ActualText on the element, above it or on the marked content, a tiny one, the shadow of a text, and one in a link with a description", || {
        let mut d = basic();
        let p = d.elem(None, "P"); d.set(p, "Alt", text_string("A grey square")); tagged_image(&mut d, p, "", [72.0, 560.0, 60.0, 60.0]);
        let p = d.elem(None, "P"); d.set(p, "ActualText", text_string("Grey")); let s = d.elem(Some(p), "Span"); tagged_image(&mut d, s, "", [172.0, 560.0, 60.0, 60.0]);
        let p = d.elem(None, "P"); tagged_image(&mut d, p, "/Alt (A grey square)", [272.0, 560.0, 60.0, 60.0]);
        let p = d.para(None, 0, 540.0, "A dot"); tagged_image(&mut d, p, "", [120.0, 540.0, 3.0, 3.0]);
        let p = d.elem(None, "P"); let im = d.image(0, 2, 2, [230, 230, 230]); let mcid = d.mcid(p, 0);
        d.draw(0, &format!("/P <</MCID {mcid}>> BDC q 90 0 0 18 70 498 cm /{im} Do Q BT /F1 12 Tf 72 500 Td (With shadow) Tj ET EMC"));
        let l = link(&mut d, 460.0, "Example", Some("Example")); tagged_image(&mut d, l, "", [140.0, 455.0, 20.0, 20.0]);
        d.finish()
    };
    "content-image-multipage" => "one Art element spanning two pages with untagged-Figure images on both pages reports one occurrence per page", || {
        let mut d = basic();
        let p2 = d.add_page();
        let art = d.elem(None, "Art");
        // Two images on page 1 inside the same Art element: only the first is reported on page 1.
        let im1 = d.image(0, 4, 4, [80, 120, 160]);
        let im2 = d.image(0, 4, 4, [160, 80, 120]);
        let m1 = d.mcid(art, 0);
        d.draw(0, &format!("/Art <</MCID {m1}>> BDC q 60 0 0 40 72 520 cm /{im1} Do Q q 60 0 0 40 200 520 cm /{im2} Do Q EMC"));
        // Another image on page 2 inside the same Art element: must also be reported on page 2.
        let im3 = d.image(p2, 4, 4, [120, 160, 80]);
        let m2 = d.mcid(art, p2);
        d.draw(p2, &format!("/Art <</MCID {m2}>> BDC q 45 0 0 22 72 700 cm /{im3} Do Q EMC"));
        d.finish()
    };
    "content-image-multipage-ok" => "one Art element spanning two pages whose images are inside described Figures or covered by /Alt stays quiet", || {
        let mut d = basic();
        let p2 = d.add_page();
        let art = d.elem(None, "Art");
        let f1 = d.elem(Some(art), "Figure");
        d.set(f1, "Alt", text_string("Page one logo"));
        d.set(f1, "A", dictionary! { "O" => "Layout", "BBox" => rect([72.0, 520.0, 132.0, 560.0]) });
        let im1 = d.image(0, 4, 4, [80, 120, 160]);
        let m1 = d.mcid(f1, 0);
        d.draw(0, &format!("/Figure <</MCID {m1}>> BDC q 60 0 0 40 72 520 cm /{im1} Do Q EMC"));
        let f2 = d.elem(Some(art), "Figure");
        d.set(f2, "Alt", text_string("Page two logo"));
        d.set(f2, "A", dictionary! { "O" => "Layout", "BBox" => rect([72.0, 700.0, 117.0, 722.0]) });
        let im2 = d.image(p2, 4, 4, [120, 160, 80]);
        let m2 = d.mcid(f2, p2);
        d.draw(p2, &format!("/Figure <</MCID {m2}>> BDC q 45 0 0 22 72 700 cm /{im2} Do Q EMC"));
        d.finish()
    };
    "content-inline-word" => "a word drawn as six separate letters and tagged as a Figure in a sentence", || {
        let mut d = basic();
        inline_word(&mut d, 600.0, 110.0, 600.0, "oooooo", false);
        d.finish()
    };
    "content-inline-word-ok" => "an inline ring icon and outlines with replacement text", || {
        let mut d = basic();
        let p = d.para(None, 0, 630.0, "Press");
        let f = d.elem(Some(p), "Figure");
        d.set(f, "Alt", text_string("Button"));
        d.set(f, "A", dictionary! { "O" => "Layout", "BBox" => rect([110.0, 630.0, 120.0, 640.0]) });
        let mcid = d.mcid(f, 0);
        let ring = drawn_letters(110.0, 630.0, 10.0, 1);
        d.draw(0, &format!("/Figure <</MCID {mcid}>> BDC {ring} EMC"));
        let f = inline_word(&mut d, 600.0, 110.0, 600.0, "oooooo", false);
        d.set(f, "ActualText", text_string("oooooo"));
        d.finish()
    };
    "content-drawn-text" => "a heading and a paragraph whose letters are outlines without a text", || {
        let mut d = Doc::new();
        for (tag, y, size) in [("H1", 700.0, 24.0), ("P", 660.0, 12.0)] {
            let e = d.elem(None, tag); let mcid = d.mcid(e, 0); let letters = drawn_letters(72.0, y, size, 6);
            d.draw(0, &format!("/{tag} <</MCID {mcid}>> BDC {letters} EMC"));
        }
        d.finish()
    };
    "content-drawn-text-ok" => "outlines in paragraphs that are no unreadable text: beside a text, with /ActualText, with /Alt on the marked content, a line, a brace, a frame around the page", || {
        let mut d = basic();
        let p = d.para(None, 0, 620.0, "Text"); let mcid = d.mcid(p, 0); let letters = drawn_letters(120.0, 620.0, 12.0, 6);
        d.draw(0, &format!("/P <</MCID {mcid}>> BDC {letters} EMC"));
        let p = d.elem(None, "P"); d.set(p, "ActualText", text_string("oooooo")); let mcid = d.mcid(p, 0); let letters = drawn_letters(72.0, 590.0, 12.0, 6);
        d.draw(0, &format!("/P <</MCID {mcid}>> BDC {letters} EMC"));
        for (alt, ops) in [("/Alt (oooooo)", drawn_letters(72.0, 560.0, 12.0, 6)), ("", "72 550 200 1 re f".to_string()),
            ("", format!("q 0.1 0 0 1 65 0 cm {} Q", drawn_letters(72.0, 440.0, 50.0, 2))),
            ("", ["20 20 572 2 re", &drawn_letters(552.0, 750.0, 20.0, 2).replace("f*", ""), "h f*"].join(" "))] {
            let p = d.elem(None, "P"); let mcid = d.mcid(p, 0); d.draw(0, &format!("/P <</MCID {mcid} {alt}>> BDC {ops} EMC"));
        }
        d.finish()
    };
    "actual-text-blank" => "words with a blank as their replacement text: in a Span, on the marked content, and in a paragraph whose letters are shown one by one", || {
        let mut d = basic(); let p = d.elem(None, "P"); d.text(p, 0, 72.0, 600.0, 12.0, "Your address: "); let hint = d.elem(Some(p), "Span");
        d.set(hint, "ActualText", text_string(" ")); d.text(hint, 0, 170.0, 600.0, 12.0, "Use the long code."); let p = d.elem(None, "P"); let mcid = d.mcid(p, 0);
        d.draw(0, &format!("/P <</MCID {mcid}>> BDC /Span <</ActualText ( )>> BDC BT /F1 12 Tf 72 560 Td (Only for trees) Tj ET EMC EMC"));
        let p = d.elem(None, "P"); d.set(p, "ActualText", lopdf::Object::string_literal(vec![0xFE, 0xFF, 0, 0xA0, 0, 0x20])); let mcid = d.mcid(p, 0);
        d.draw(0, &format!("/P <</MCID {mcid}>> BDC BT /F1 12 Tf 72 520 Td (O) Tj (a) Tj (k) Tj (s) Tj ET EMC")); d.finish()
    };
    "actual-text-blank-ok" => "blanks that are right: for a hyphen, the dots before a number and a label that the name of its field says, and texts with an empty replacement, another one, or a description", || {
        let mut d = basic(); let mut y = 620.0;
        for (text, key, value) in [("-", "ActualText", " "), (". . . . 7", "ActualText", " "), ("Your name:", "ActualText", " "), ("Empty", "ActualText", ""), ("Fifth", "ActualText", "5th"), ("Tree", "Alt", "A tree")] {
            y -= 30.0; let p = d.elem(None, "P"); let span = d.elem(Some(p), "Span"); d.set(span, key, text_string(value)); d.text(span, 0, 72.0, y, 12.0, text);
        }
        text_field(&mut d, 400.0, Some("Your name (first and last)"), true); d.finish()
    };
    "actual-text-encoding" => "text elements whose PDFDocEncoding /Alt or /ActualText holds Windows-1252 bytes for apostrophe, bullet, and en dash", || {
        let mut d = basic();
        let sym = d.type3_font(["quoteright", "bullet", "endash"], false);
        d.add_font(0, "F2", sym);
        let mut y = 620.0;
        for (ops, key, raw) in [
            ("BT /F1 12 Tf 72 {y} Td (Agency) Tj /F2 12 Tf (A) Tj /F1 12 Tf (s report) Tj ET", "Alt", b"Agency\x92s report".as_slice()),
            ("BT /F2 12 Tf 72 {y} Td (B) Tj /F1 12 Tf ( First item) Tj ET", "ActualText", b"\x95 First item".as_slice()),
            ("BT /F1 12 Tf 72 {y} Td (Years 2025) Tj /F2 12 Tf (C) Tj /F1 12 Tf (2026) Tj ET", "ActualText", b"Years 2025\x962026".as_slice()),
        ] {
            y -= 30.0;
            let p = d.elem(None, "P");
            d.set(p, key, lopdf::Object::string_literal(raw.to_vec()));
            let mcid = d.mcid(p, 0);
            let ops = ops.replace("{y}", &format!("{y}"));
            d.draw(0, &format!("/P <</MCID {mcid}>> BDC {ops} EMC"));
        }
        d.finish()
    };
    "actual-text-encoding-ok" => "valid UTF-16BE and PDFDocEncoding /ActualText strings, legitimate trademark text, and a Figure /Alt with no visible text", || {
        let mut d = basic();
        let sym = d.type3_font(["quoteright", "bullet", "trademark"], false);
        d.add_font(0, "F2", sym);
        let mut y = 620.0;
        let p = d.elem(None, "P");
        d.set(p, "ActualText", text_string("Agency\u{2019}s report"));
        let mcid = d.mcid(p, 0);
        d.draw(0, &format!("/P <</MCID {mcid}>> BDC BT /F1 12 Tf 72 {y} Td (Agency) Tj /F2 12 Tf (A) Tj /F1 12 Tf (s report) Tj ET EMC"));
        for (ops, raw) in [
            ("BT /F1 12 Tf 72 {y} Td (Agency) Tj /F2 12 Tf (A) Tj /F1 12 Tf (s report) Tj ET", b"Agency\x90s report".as_slice()),
            ("BT /F2 12 Tf 72 {y} Td (B) Tj /F1 12 Tf ( First item) Tj ET", b"\x80 First item".as_slice()),
            ("BT /F1 12 Tf 72 {y} Td (Acme) Tj /F2 12 Tf (C) Tj /F1 12 Tf ( report) Tj ET", b"Acme\x92 report".as_slice()),
        ] {
            y -= 30.0;
            let p = d.elem(None, "P");
            d.set(p, "ActualText", lopdf::Object::string_literal(raw.to_vec()));
            let mcid = d.mcid(p, 0);
            let ops = ops.replace("{y}", &format!("{y}"));
            d.draw(0, &format!("/P <</MCID {mcid}>> BDC {ops} EMC"));
        }
        let fig = d.figure(None, 0, 72.0, 440.0, None);
        d.set(fig, "Alt", lopdf::Object::string_literal(b"Agency\x92s chart".to_vec()));
        d.finish()
    };
    "content-drawings-in-text" => "drawings that are tagged as text: a sign in a Span, lines and boxes in three elements, a line in a paragraph on the next page, and a paragraph whose letters are outlines", || {
        let mut d = basic(); let next = d.add_page(); d.para(None, next, 700.0, "The next page.");
        let table = d.elem(None, "Table"); let row = d.elem(Some(table), "TR"); let cell = d.elem(Some(row), "TD"); let p = d.elem(None, "P");
        let (sign, box_, letters) = (d.elem(Some(p), "Span"), d.elem(None, "Span"), d.elem(None, "P")); let line = d.elem(None, "P");
        for (e, page, ops) in [(sign, 0, drawn_letters(72.0, 560.0, 30.0, 1)), (box_, 0, "72 500 200 20 re S".to_string()), (cell, 0, "72 480 200 1 re f 72 460 200 1 re f".to_string()),
            (letters, 0, drawn_letters(72.0, 400.0, 12.0, 6)), (line, next, "72 600 200 1 re f".to_string()), (p, 0, "300 440 m 400 440 l S".to_string())] {
            let mcid = d.mcid(e, page); d.draw(page, &format!("/Span <</MCID {mcid}>> BDC {ops} EMC"));
        }
        d.finish()
    };
    "content-drawings-in-text-ok" => "drawings that are tagged in the right way: the dot of a list, one in a Figure, one with /ActualText, one with /Alt on the marked content, a line under a text, and a line in an artifact", || {
        let mut d = basic(); let list = d.elem(None, "L"); let item = d.elem(Some(list), "LI"); let dot = d.elem(Some(item), "Lbl"); let body = d.elem(Some(item), "LBody");
        d.text(body, 0, 90.0, 600.0, 12.0, "One item."); let figure = d.figure(None, 0, 72.0, 450.0, Some("A blue square"));
        let named = d.elem(None, "Span"); d.set(named, "ActualText", text_string("Two circles")); let marked = d.elem(None, "Span"); let text = d.para(None, 0, 400.0, "Underlined");
        for (e, more, ops) in [(dot, "", drawn_letters(72.0, 600.0, 8.0, 2)), (figure, "", drawn_letters(200.0, 450.0, 30.0, 2)), (named, "", drawn_letters(72.0, 380.0, 30.0, 2)),
            (marked, "/Alt (Two circles)", drawn_letters(72.0, 340.0, 30.0, 2)), (text, "", "72 398 60 1 re f".to_string())] {
            let mcid = d.mcid(e, 0); d.draw(0, &format!("/Span <</MCID {mcid} {more}>> BDC {ops} EMC"));
        }
        d.draw(0, "/Artifact BMC 72 300 200 1 re f EMC"); d.finish()
    };
    "content-scan-no-text" => "a page that shows nothing but an image, which is an artifact", || {
        let mut d = Doc::new(); page_image(&mut d, "/Artifact BMC"); d.finish()
    };
    "content-scan-blank-white" => "a page covered only by a blank all-white image with no visible text or artwork", || {
        let mut d = Doc::new();
        let im = d.image(0, 4, 4, [255, 255, 255]);
        d.draw(0, &format!("/Artifact BMC q 612 0 0 792 0 0 cm /{im} Do Q EMC"));
        d.finish()
    };
    "content-scan-hidden-text" => "two pages that show nothing but an image: one with invisible text on it, one with text under two strips of the image", || {
        let mut d = Doc::new(); page_image(&mut d, "/Artifact BMC");
        let h1 = d.elem(None, "H1"); let mcid = d.mcid(h1, 0);
        d.draw(0, &format!("/H1 <</MCID {mcid}>> BDC BT 3 Tr /F1 24 Tf 72 700 Td (Recognised heading) Tj ET EMC"));
        let page = d.add_page(); d.para(None, page, 700.0, "Recognised text.");
        let im = d.image(page, 2, 2, [200, 200, 190]);
        d.draw(page, &format!("/Artifact BMC q 612 0 0 396 0 0 cm /{im} Do Q q 612 0 0 396 0 396 cm /{im} Do Q EMC")); d.finish()
    };
    "content-scan-figure" => "a page that shows nothing but an image, which is a Figure with the /Alt \"scan\"", || {
        let mut d = Doc::new(); let f = d.elem(None, "Figure"); d.set(f, "Alt", text_string("scan"));
        d.set(f, "A", dictionary! { "O" => "Layout", "Placement" => "Block", "BBox" => rect([0.0, 0.0, 612.0, 792.0]) });
        let mcid = d.mcid(f, 0); page_image(&mut d, &format!("/Figure <</MCID {mcid}>> BDC")); d.finish()
    };
    "content-image-behind-page" => "a text on an image that covers the page, and an image on half of a page with invisible text", || {
        let mut d = Doc::new(); page_image(&mut d, "/Artifact BMC");
        let h1 = d.elem(None, "H1"); d.text(h1, 0, 72.0, 700.0, 24.0, "On an image");
        let page = d.add_page(); let im = d.image(page, 2, 2, [200, 200, 190]); d.draw(page, &format!("/Artifact BMC q 612 0 0 396 0 0 cm /{im} Do Q EMC"));
        let p = d.elem(None, "P"); let mcid = d.mcid(p, page);
        d.draw(page, &format!("/P <</MCID {mcid}>> BDC BT 3 Tr /F1 12 Tf 72 300 Td (Invisible) Tj ET EMC")); d.finish()
    };
    "struct-figure-alt-filename" => "a Figure whose alternate text is a file name", || { let mut d = basic(); d.figure(None, 0, 72.0, 450.0, Some("image001.png")); d.finish() };
    "struct-figure-inline" => "a Figure placed in a paragraph as a block", || { let mut d = basic(); let p = d.para(None, 0, 620.0, "Paragraph."); d.figure(Some(p), 0, 72.0, 450.0, Some("A blue square")); d.finish() };
    "struct-figure-under-document" => "a Figure directly under Document, without /Placement", || {
        let mut d = basic(); let f = d.figure(None, 0, 72.0, 450.0, Some("A blue square"));
        d.set(f, "A", dictionary! { "O" => "Layout", "BBox" => rect([72.0, 450.0, 172.0, 550.0]) }); d.finish()
    };
    "struct-figure-bbox-empty" => "a Figure whose Layout /BBox is an empty array instead of a 4-number rectangle (ISO 32000-1, Table 343)", || {
        let mut d = basic(); let p = d.elem(None, "Div"); let f = d.figure(Some(p), 0, 72.0, 450.0, Some("A blue square"));
        d.set(f, "A", dictionary! { "O" => "Layout", "Placement" => "Block", "BBox" => Vec::<Object>::new() }); d.finish()
    };
    "struct-link-under-document" => "a Link element directly under Document", || {
        let mut d = basic(); let l = d.elem(None, "Link"); d.text(l, 0, 72.0, 620.0, 12.0, "Example link");
        d.annot(0, dictionary! { "Subtype" => "Link", "Rect" => rect([72.0, 618.0, 160.0, 634.0]), "Contents" => text_string("Example link"), "Border" => vec![0.into(), 0.into(), 0.into()],
            "A" => dictionary! { "S" => "URI", "URI" => text_string("https://example.com/") } }, Some(l)); d.finish()
    };
    "struct-span-as-root" => "a Span directly under the StructTreeRoot", || {
        let mut d = basic(); let s = d.root_elem("Span"); d.text(s, 0, 72.0, 620.0, 12.0, "Root span."); d.finish()
    };
    "struct-sect-as-root" => "a Sect directly under the StructTreeRoot", || {
        let mut d = basic(); let s = d.root_elem("Sect"); d.para(Some(s), 0, 620.0, "In a root section."); d.finish()
    };
    "struct-div-in-p" => "a Div inside a paragraph", || {
        let mut d = basic(); let p = d.elem(None, "P"); let div = d.elem(Some(p), "Div"); d.text(div, 0, 72.0, 620.0, 12.0, "Div in P."); d.finish()
    };
    "struct-h2-in-p" => "a heading inside a paragraph", || {
        let mut d = basic(); let p = d.elem(None, "P"); let h = d.elem(Some(p), "H2"); d.text(h, 0, 72.0, 620.0, 14.0, "Heading in P."); d.finish()
    };
    "struct-p-in-table" => "a paragraph directly in a Table", || {
        let mut d = basic(); let t = d.elem(None, "Table"); d.para(Some(t), 0, 620.0, "Paragraph in a table."); d.finish()
    };
    "struct-span-in-l" => "a Span directly in a list", || {
        let mut d = basic(); let l = d.elem(None, "L"); let s = d.elem(Some(l), "Span"); d.text(s, 0, 72.0, 620.0, 12.0, "Span in L."); d.finish()
    };
    "struct-caption-in-p" => "a Caption inside a paragraph", || {
        let mut d = basic(); let p = d.elem(None, "P"); let c = d.elem(Some(p), "Caption"); d.text(c, 0, 72.0, 620.0, 12.0, "Caption in P."); d.finish()
    };
    "struct-two-h-in-sect" => "two H elements in one Sect", || {
        let mut d = Doc::new(); let s = d.elem(None, "Sect");
        let a = d.elem(Some(s), "H"); d.text(a, 0, 72.0, 700.0, 18.0, "First"); let b = d.elem(Some(s), "H"); d.text(b, 0, 72.0, 660.0, 18.0, "Second"); d.finish()
    };
    "struct-document-in-div" => "a Document element nested in a Div", || {
        let mut d = basic(); let div = d.elem(None, "Div"); let inner = d.elem(Some(div), "Document"); d.para(Some(inner), 0, 620.0, "Nested document."); d.finish()
    };
    "struct-blank-start" => "a paragraph that starts with a space on the first page and has its text on the second", || {
        let mut d = basic();
        let p = d.para(None, 0, 620.0, " ");
        d.add_page();
        d.text(p, 1, 72.0, 700.0, 12.0, "The text is on this page.");
        d.finish()
    };
    "struct-blank-cells" => "a table with two empty cells that hold a paragraph with a space, and an empty paragraph below the text of another cell", || {
        let mut d = basic();
        let table = d.elem(None, "Table");
        for (cells, y) in [(["TH", "TH"], 620.0), (["TD", "TD"], 600.0), (["TD", "TD"], 580.0)] {
            let row = d.elem(Some(table), "TR");
            for (tag, x) in cells.into_iter().zip([72.0, 192.0]) {
                let cell = d.elem(Some(row), tag);
                if tag == "TH" { d.set(cell, "A", dictionary! { "O" => "Table", "Scope" => "Column" }); }
                let empty = x > 100.0 && tag == "TD";
                let p = d.elem(Some(cell), "P");
                d.text(p, 0, x, y, 12.0, if empty { " " } else { "Text" });
                if (tag, x, y) == ("TD", 72.0, 580.0) {
                    let p = d.elem(Some(cell), "P");
                    d.text(p, 0, x, y - 12.0, 12.0, " ");
                }
            }
        }
        d.finish()
    };
    "struct-blank-quote" => "a block quotation that holds two paragraphs with a space, and one that holds text and a paragraph without content", || {
        let mut d = basic();
        let quote = d.elem(None, "BlockQuote");
        d.para(Some(quote), 0, 620.0, " ");
        d.para(Some(quote), 0, 600.0, " ");
        let quote = d.elem(None, "BlockQuote");
        d.para(Some(quote), 0, 580.0, "A quotation.");
        d.elem(Some(quote), "P");
        d.finish()
    };
    "struct-empty-p" => "a paragraph whose only text is spaces", || { let mut d = basic(); d.para(None, 0, 620.0, "   "); d.finish() };
    "struct-blank-white-fill" => "a blank spacer paragraph containing only an unstroked white fill rectangle over bare white page paper", || {
        let mut d = basic();
        d.para(None, 0, 650.0, "First body paragraph.");
        let p = d.elem(None, "P");
        let m = d.mcid(p, 0);
        d.draw(0, &format!("/P <</MCID {m}>> BDC q 1 1 1 rg 72 620 450 14 re f Q EMC"));
        d.para(None, 0, 590.0, "Second body paragraph.");
        d.finish()
    };
    "struct-blank-white-fill-controls" => "valid paragraphs with white or colored shapes that must not trigger blank-element/whitespace: white bar on dark background, white canvas behind text, stroked white box, white fill inside a table cell, and tall white canvas", || {
        let mut d = basic();
        // Control 1: white filled rectangle over a dark navy background (visible white bar).
        d.draw(0, "/Artifact BMC q 0.1 0.1 0.3 rg 60 640 480 40 re f Q EMC");
        let p1 = d.elem(None, "P");
        let m1 = d.mcid(p1, 0);
        d.draw(0, &format!("/P <</MCID {m1}>> BDC q 1 1 1 rg 72 652 200 12 re f Q EMC"));
        // Control 2: white background fill followed by overlapping visible text.
        let p2 = d.elem(None, "P");
        let m2 = d.mcid(p2, 0);
        d.draw(0, &format!("/P <</MCID {m2}>> BDC q 1 1 1 rg 72 590 300 20 re f Q EMC"));
        d.para(None, 0, 595.0, "Visible text painted over the white box.");
        // Control 3: stroked white rectangle (visible outline).
        let p3 = d.elem(None, "P");
        let m3 = d.mcid(p3, 0);
        d.draw(0, &format!("/P <</MCID {m3}>> BDC q 0 0 0 RG 1 1 1 rg 72 550 120 14 re B Q EMC"));
        // Control 4: empty white-fill paragraph inside a table cell.
        let table = d.elem(None, "Table");
        let tr1 = d.elem(Some(table), "TR");
        let th = d.elem(Some(tr1), "TH");
        d.set(th, "A", dictionary! { "O" => "Table", "Scope" => "Column" });
        d.text(th, 0, 72.0, 510.0, 12.0, "Notes");
        let tr2 = d.elem(Some(table), "TR");
        let td = d.elem(Some(tr2), "TD");
        let pt = d.elem(Some(td), "P");
        let mt = d.mcid(pt, 0);
        d.draw(0, &format!("/P <</MCID {mt}>> BDC q 1 1 1 rg 72 480 150 14 re f Q EMC"));
        // Control 5: tall white canvas (> 48 pt high).
        let p5 = d.elem(None, "P");
        let m5 = d.mcid(p5, 0);
        d.draw(0, &format!("/P <</MCID {m5}>> BDC q 1 1 1 rg 72 320 300 100 re f Q EMC"));
        d.finish()
    };
}

fixtures! { tags;
    "tags-used-as-root" => "elements of 25 types directly under the StructTreeRoot", || {
        let mut d = basic(); let mut y = 630.0;
        for tag in ["Part", "Art", "BlockQuote", "Div", "H", "H1", "H2", "H3", "H4", "H5", "H6", "Caption", "Lbl", "Figure", "Formula", "Link", "Annot",
            "Reference", "Quote", "Code", "Form", "BibEntry", "Table", "L", "TOC"] { let e = d.root_elem(tag); y = fill(&mut d, e, tag, y); }
        d.finish()
    };
    "tags-block-in-paragraph" => "grouping and block elements of 13 types inside a paragraph", || {
        let mut d = basic(); let p = d.elem(None, "P");
        each(&mut d, Some(p), &["Part", "Art", "BlockQuote", "Sect", "H1", "H3", "H4", "H5", "P", "L", "Table", "TOC", "Index"], 630.0); d.finish()
    };
    "tags-inline-in-grouping" => "inline elements of 9 types directly in the Document element and a Sect, without /Placement", || {
        let mut d = basic(); let y = each(&mut d, None, &["Span", "Annot", "Quote", "Formula", "Reference", "Code", "BibEntry", "Figure"], 630.0);
        let s = d.elem(None, "Sect"); each(&mut d, Some(s), &["Span", "Note"], y); d.finish()
    };
    "tags-block-in-span" => "grouping and block elements of 9 types inside a Span in a paragraph, and a Span placed as a block", || {
        let mut d = basic(); let p = d.elem(None, "P"); let span = d.elem(Some(p), "Span");
        let y = each(&mut d, Some(span), &["Sect", "Div", "Art", "L", "H1", "H4", "Table", "TOC", "P"], 630.0);
        let block = d.elem(Some(p), "Span"); d.set(block, "A", dictionary! { "O" => "Layout", "Placement" => "Block" }); line(&mut d, block, y, "Block span");
        d.finish()
    };
    "tags-part-as-only-root" => "a Part as the only top element, with a Part, a Sect, an Art and a Div in it", || {
        let mut d = basic(); let part = d.document_elem; d.set(part, "S", name("Part"));
        let y = each(&mut d, Some(part), &["Part", "Sect", "Art", "Div"], 630.0);
        let sect = d.elem(None, "Sect"); each(&mut d, Some(sect), &["Part"], y); d.finish()
    };
    "tags-text-in-caption-and-div" => "Span, Quote and Link directly in the caption of a figure and in a Div", || {
        let mut d = basic(); let f = d.figure(None, 0, 72.0, 450.0, Some("A blue square")); let caption = d.elem(Some(f), "Caption");
        let y = each(&mut d, Some(caption), &["Span", "Quote", "Link"], 630.0);
        let div = d.elem(None, "Div"); each(&mut d, Some(div), &["Span", "Quote", "Link"], y); d.finish()
    };
    "tags-blocks-in-note" => "a Note in a section of endnotes that contains blocks of 7 types and a heading", || {
        let mut d = basic(); let s = d.elem(None, "Sect"); let note = d.elem(Some(s), "Note"); d.set(note, "ID", text_string("note1"));
        each(&mut d, Some(note), &["P", "L", "Table", "Sect", "Div", "Part", "Figure", "H2"], 630.0); d.finish()
    };
    "tags-in-list" => "elements of 21 types directly in a list", || {
        let mut d = basic(); let l = d.elem(None, "L");
        each(&mut d, Some(l), &["Figure", "Div", "Sect", "Art", "Table", "H1", "H2", "H3", "H4", "H5", "H6", "Link", "Reference", "Annot", "Quote", "LBody", "Lbl", "TOC", "TOCI", "Part", "P"], 630.0);
        d.finish()
    };
    "tags-in-table" => "a list and a paragraph directly in a table, between its rows", || {
        let mut d = basic(); let t = d.elem(None, "Table"); each(&mut d, Some(t), &["TR", "L", "P", "TR"], 630.0); d.finish()
    };
    "tags-table-parts-outside" => "TR, TH, THead, TBody, TFoot and TOCI directly in the Document element", || {
        let mut d = basic(); let y = each(&mut d, None, &["TR", "THead", "TBody", "TFoot", "TOCI"], 630.0);
        let th = d.elem(None, "TH"); line(&mut d, th, y, "Loose header"); d.finish()
    };
    "tags-tbody-first" => "a table whose rows are in a TBody with no THead before it", || {
        let mut d = basic(); let t = d.elem(None, "Table"); let b = d.elem(Some(t), "TBody");
        for y in [630.0, 616.0] { let tr = d.elem(Some(b), "TR"); for c in 0..2 { let td = d.elem(Some(tr), "TD"); d.text(td, 0, 72.0 + 120.0 * c as f32, y, 10.0, "Cell"); } }
        d.finish()
    };
    "tags-table-in-nonstruct" => "a table with a Caption and a NonStruct that holds its THead and its TBody, and a table with a NonStruct that holds its rows (ISO 32000-1, Table 333)", || {
        let mut d = basic(); let t = d.elem(None, "Table"); let y = each(&mut d, Some(t), &["Caption"], 630.0);
        let n = d.elem(Some(t), "NonStruct"); let y = each(&mut d, Some(n), &["THead", "TBody"], y);
        let t = d.elem(None, "Table"); let n = d.elem(Some(t), "NonStruct"); each(&mut d, Some(n), &["TR", "TR"], y); d.finish()
    };
    "tags-table-direct-text" => "a table with a row and text that is in no row", || {
        let mut d = basic(); let t = d.elem(None, "Table"); let y = each(&mut d, Some(t), &["TR"], 630.0); line(&mut d, t, y, "Loose text"); d.finish()
    };
    "tags-ruby-warichu" => "Ruby elements with RB and RT and with RB, RP, RT and RP, and a Warichu element with WP, WT and WP (ISO 32000-1, Table 338)", || {
        let mut d = basic(); let p = d.elem(None, "P"); let mut y = 630.0;
        for (group, parts) in [("Ruby", &["RB", "RT"][..]), ("Ruby", &["RB", "RP", "RT", "RP"]), ("Warichu", &["WP", "WT", "WP"])] {
            let e = d.elem(Some(p), group); y = each(&mut d, Some(e), parts, y);
        }
        d.finish()
    };
    "tags-ruby-warichu-wrong" => "Ruby elements with RT before RB and with RB, RP and RT, and a Warichu element with only WT", || {
        let mut d = basic(); let p = d.elem(None, "P"); let mut y = 630.0;
        for (group, parts) in [("Ruby", &["RT", "RB"][..]), ("Ruby", &["RB", "RP", "RT"]), ("Warichu", &["WT"])] {
            let e = d.elem(Some(p), group); y = each(&mut d, Some(e), parts, y);
        }
        d.finish()
    };
    "tags-tbody-after-tr" => "a table with a row and then a TBody", || {
        let mut d = basic(); let t = d.elem(None, "Table"); each(&mut d, Some(t), &["TR", "TBody"], 630.0); d.finish()
    };
    "tags-thead-twice" => "a table with two THead elements and a TFoot before its last row", || {
        let mut d = basic(); let t = d.elem(None, "Table"); each(&mut d, Some(t), &["THead", "THead", "TBody", "TFoot", "TBody"], 630.0); d.finish()
    };
    "tags-toci-targets" => "six TOC entries: to the page and to just above the heading, both right, to a title that is a paragraph, above another heading, to a page without the title, and a page number whose link has no target", || {
        let mut d = basic();
        let second = d.add_page();
        let toc = d.elem(None, "TOC");
        for (i, (title, top)) in [
            ("Methods 2", 792.0),
            ("Results . . . . 2", 340.0),
            ("Plain title 2", 792.0),
            ("Results 2", 600.0),
            ("Conclusions 2", 792.0),
        ].into_iter().enumerate() {
            let entry = d.elem(Some(toc), "TOCI");
            let link = d.elem(Some(entry), "Link");
            let y = 620.0 - 20.0 * i as f32;
            d.text(link, 0, 72.0, y, 12.0, title);
            let page = d.pages[second];
            d.annot(0, dictionary! {
                "Subtype" => "Link", "Rect" => rect([72.0, y - 2.0, 200.0, y + 14.0]), "Contents" => text_string("Go to a section"),
                "Border" => vec![0.into(), 0.into(), 0.into()], "Dest" => vec![page.into(), "XYZ".into(), 72.into(), top.into(), 0.into()],
            }, Some(link));
        }
        let entry = d.elem(Some(toc), "TOCI");
        let link = d.elem(Some(entry), "Link");
        d.text(link, 0, 72.0, 520.0, 12.0, "2");
        d.annot(0, dictionary! {
            "Subtype" => "Link", "Rect" => rect([72.0, 518.0, 200.0, 534.0]), "Dest" => text_string("nowhere"),
            "Border" => vec![0.into(), 0.into(), 0.into()],
        }, Some(link));
        d.para(None, second, 700.0, "Plain title");
        for (title, y) in [("Methods", 500.0), ("Results", 300.0)] {
            let heading = d.elem(None, "H2");
            d.text(heading, second, 72.0, y, 14.0, title);
        }
        d.finish()
    };
    "content-shading-untagged" => "gradients painted with sh: untagged on the page and in a form, as an artifact, in a Figure, and with a name that has no shading", || {
        let mut d = basic();
        let shading = dictionary! { "ShadingType" => 2, "ColorSpace" => "DeviceRGB", "Coords" => vec![72.into(), 0.into(), 172.into(), 0.into()],
            "Extend" => vec![true.into(), true.into()],
            "Function" => dictionary! { "FunctionType" => 2, "Domain" => vec![0.into(), 1.into()], "C0" => vec![1.into(), 0.into(), 0.into()], "C1" => vec![0.into(), 0.into(), 1.into()], "N" => 1 } };
        let shading = d.d.add_object(shading);
        let shadings = dictionary! { "Sh0" => shading };
        let form = d.d.add_object(Stream::new(
            dictionary! { "Type" => "XObject", "Subtype" => "Form", "BBox" => rect([0.0, 0.0, 200.0, 200.0]), "Resources" => dictionary! { "Shading" => shadings.clone() } },
            b"q 10 20 100 30 re W n /Sh0 sh Q".to_vec(),
        ));
        d.resources[0].set("Shading", shadings);
        d.resources[0].set("XObject", dictionary! { "Fm" => form });
        d.draw(0, "q 72 560 100 30 re W n /Sh0 sh Q q 1 0 0 1 62 480 cm /Fm Do Q /Artifact BMC q 72 440 100 30 re W n /Sh0 sh Q EMC q 72 380 100 30 re W n /Lost sh Q");
        let figure = d.elem(None, "Figure");
        d.set(figure, "Alt", text_string("From red to blue"));
        d.set(figure, "A", dictionary! { "O" => "Layout", "Placement" => "Block", "BBox" => rect([72.0, 320.0, 172.0, 350.0]) });
        let mcid = d.mcid(figure, 0);
        d.draw(0, &format!("/Figure <</MCID {mcid}>> BDC q 72 320 100 30 re W n /Sh0 sh Q EMC"));
        d.finish()
    };
    "tags-toci-label-first" => "two TOC entries with a label before the Reference that has the link: to the right heading, and to another one", || {
        let mut d = basic();
        let second = d.elem(None, "H2"); d.text(second, 0, 72.0, 300.0, 14.0, "Results");
        let toc = d.elem(None, "TOC");
        for (y, title, top) in [(620.0, "ADA fixture", 724), (600.0, "Results", 724)] {
            let entry = d.elem(Some(toc), "TOCI");
            let label = d.elem(Some(entry), "Lbl"); d.text(label, 0, 72.0, y, 12.0, "1.");
            let reference = d.elem(Some(entry), "Reference"); let link = d.elem(Some(reference), "Link");
            d.text(link, 0, 100.0, y, 12.0, title);
            let page = d.pages[0];
            d.annot(0, dictionary! {
                "Subtype" => "Link", "Rect" => rect([100.0, y - 2.0, 200.0, y + 14.0]), "Contents" => text_string("Go to a section"),
                "Border" => vec![0.into(), 0.into(), 0.into()], "Dest" => vec![page.into(), "XYZ".into(), 72.into(), top.into(), 0.into()],
            }, Some(link));
        }
        d.finish()
    };
    "tags-note-targets" => "notes that links lead to with each kind of destination, one whose link only leads to its page, and one without a link", || {
        let mut d = basic();
        let page = d.pages[0];
        let to = |kind: &str, numbers: &[Object]| -> Vec<Object> {
            [page.into(), name(kind)].into_iter().chain(numbers.iter().cloned()).collect()
        };
        let mut names = lopdf::Dictionary::new();
        for i in 0..11 {
            let y = 560.0 - 40.0 * i as f32;
            let note = d.elem(None, "Note"); d.set(note, "ID", text_string(&format!("note{i}")));
            let label = d.elem(Some(note), "Lbl"); d.text(label, 0, 72.0, y, 9.0, &i.to_string());
            d.text(note, 0, 90.0, y, 9.0, "A footnote.");
            let top = Object::from(y + 8.0);
            let destination: Object = match i {
                0 => to("XYZ", &[72.into(), top, Object::Null]).into(),
                1 => to("XYZ", &[Object::Null, top, Object::Null]).into(),
                2 => to("FitH", &[top]).into(),
                3 => to("FitBH", &[top]).into(),
                4 => to("FitR", &[60.into(), (y - 6.0).into(), 300.into(), (y + 20.0).into()]).into(),
                5 => { names.set("Array", to("XYZ", &[72.into(), top, 0.into()])); name("Array") }
                6 => { names.set("Entry", dictionary! { "D" => to("FitH", &[top]) }); name("Entry") }
                7 => vec![note.into(), "Fit".into()].into(),
                8 => to("Fit", &[]).into(),
                9 => to("XYZ", &[Object::Null, Object::Null, Object::Null]).into(),
                _ => continue,
            };
            let p = d.elem(None, "P"); let link = d.elem(Some(p), "Link");
            d.text(link, 0, 400.0, y, 9.0, &i.to_string());
            d.annot(0, dictionary! {
                "Subtype" => "Link", "Rect" => rect([400.0, y - 2.0, 410.0, y + 10.0]), "Contents" => text_string("Footnote"),
                "Border" => vec![0.into(), 0.into(), 0.into()], "Dest" => destination,
            }, Some(link));
        }
        d.catalog_extra.set("Dests", names);
        d.finish()
    };
    "tags-toci-wrong-destination" => "a TOC entry whose link goes to the right page but 400 pt below the heading", || {
        let mut d = basic(); let toc = d.elem(None, "TOC"); let toci = d.elem(Some(toc), "TOCI"); let l = d.elem(Some(toci), "Link");
        d.text(l, 0, 72.0, 620.0, 12.0, "ADA fixture"); let page = d.pages[0];
        d.annot(0, dictionary! { "Subtype" => "Link", "Rect" => rect([72.0, 618.0, 160.0, 634.0]), "Contents" => text_string("ADA fixture"), "Border" => vec![0.into(), 0.into(), 0.into()],
            "Dest" => vec![page.into(), "XYZ".into(), 72.into(), 324.into(), 0.into()] }, Some(l));
        d.finish()
    };
}

fixtures! { tree;
    "tree-parent-type-wrong" => "elements of 11 types in a Sect whose /Type is /Sect, and a TBody and a row in a Table whose /Type is /Table", || {
        let mut d = basic(); let s = d.elem(None, "Sect"); d.set(s, "Type", name("Sect"));
        let y = each(&mut d, Some(s), &["Part", "Div", "P", "H1", "H3", "Figure", "Span", "Link", "Form", "Table", "L"], 630.0);
        let t = d.elem(None, "Table"); d.set(t, "Type", name("Table")); each(&mut d, Some(t), &["TBody", "TR"], y); d.finish()
    };
    "tree-grandparent-type-wrong" => "a paragraph in a Div in a Sect whose /Type is /Sect", || {
        let mut d = basic(); let s = d.elem(None, "Sect"); d.set(s, "Type", name("Sect")); let div = d.elem(Some(s), "Div");
        d.para(Some(div), 0, 630.0, "Deep paragraph."); d.finish()
    };
    "tree-bare-mcids-mixed" => "bare MCID kids (no /Pg on them or above) in the Document element, a Sect, a Figure, a Span, a list item and a row", || {
        let mut d = basic(); let doc = d.document_elem; bare_line(&mut d, doc, 630.0, "Document text");
        let s = d.elem(None, "Sect"); bare_line(&mut d, s, 616.0, "Sect text");
        let f = d.elem(None, "Figure"); d.set(f, "Alt", text_string("Figure text")); bare_line(&mut d, f, 602.0, "Figure");
        let p = d.elem(None, "P"); let sp = d.elem(Some(p), "Span"); bare_line(&mut d, sp, 588.0, "Span text");
        let l = d.elem(None, "L"); let li = d.elem(Some(l), "LI"); bare_line(&mut d, li, 574.0, "Item text");
        let t = d.elem(None, "Table"); let tr = d.elem(Some(t), "TR"); bare_line(&mut d, tr, 560.0, "Row text");
        d.finish()
    };
    "tree-bare-mcid-document-then-p" => "a bare MCID kid (no /Pg) in the Document element, then a paragraph after it in its kids", || { let mut d = basic(); let doc = d.document_elem; bare_line(&mut d, doc, 630.0, "Document text"); d.para(None, 0, 600.0, "After."); d.finish() };
    "tree-bare-mcid-document-then-sect" => "bare MCID kids (no /Pg) in the Document element and in a following Sect", || { let mut d = basic(); let doc = d.document_elem; bare_line(&mut d, doc, 630.0, "Document text"); let s = d.elem(None, "Sect"); bare_line(&mut d, s, 616.0, "Sect text"); d.finish() };
    "tree-bare-mcid-sect-and-figure" => "bare MCID kids (no /Pg) in a Sect and in a Figure", || { let mut d = basic(); let s = d.elem(None, "Sect"); bare_line(&mut d, s, 616.0, "Sect text"); let f = d.elem(None, "Figure"); d.set(f, "Alt", text_string("F")); bare_line(&mut d, f, 602.0, "Figure"); d.finish() };
    "tree-bare-mcid-li-and-row" => "bare MCID kids (no /Pg) in a list item and in a table row", || { let mut d = basic(); let l = d.elem(None, "L"); let li = d.elem(Some(l), "LI"); bare_line(&mut d, li, 574.0, "Item text"); let t = d.elem(None, "Table"); let tr = d.elem(Some(t), "TR"); bare_line(&mut d, tr, 560.0, "Row text"); d.finish() };
    "tree-bare-mcid-sect-and-row" => "bare MCID kids (no /Pg) in a Sect and in a table row", || { let mut d = basic(); let s = d.elem(None, "Sect"); bare_line(&mut d, s, 616.0, "Sect text"); let t = d.elem(None, "Table"); let tr = d.elem(Some(t), "TR"); bare_line(&mut d, tr, 560.0, "Row text"); d.finish() };
    "tree-bare-mcid-document-then-row" => "bare MCID kids (no /Pg) in the Document element and in a following table row", || { let mut d = basic(); let doc = d.document_elem; bare_line(&mut d, doc, 630.0, "Document text"); let t = d.elem(None, "Table"); let tr = d.elem(Some(t), "TR"); bare_line(&mut d, tr, 560.0, "Row text"); d.finish() };
    "tree-bare-mcid-document" => "a bare MCID kid (no /Pg on it or above) in the Document element", || {
        let mut d = basic(); let doc = d.document_elem; bare_line(&mut d, doc, 630.0, "Document text"); d.finish()
    };
    "tree-bare-mcid-sect" => "a bare MCID kid (no /Pg on it or above) in a Sect", || {
        let mut d = basic(); let s = d.elem(None, "Sect"); bare_line(&mut d, s, 630.0, "Sect text"); d.finish()
    };
    "tree-bare-mcid-figure" => "a bare MCID kid (no /Pg on it or above) in a Figure with alternate text", || {
        let mut d = basic(); let f = d.elem(None, "Figure"); d.set(f, "Alt", text_string("Figure text")); bare_line(&mut d, f, 630.0, "Figure"); d.finish()
    };
    "tree-bare-mcid-span" => "a bare MCID kid (no /Pg on it or above) in a Span in a paragraph", || {
        let mut d = basic(); let p = d.elem(None, "P"); let sp = d.elem(Some(p), "Span"); bare_line(&mut d, sp, 630.0, "Span text"); d.finish()
    };
    "tree-bare-mcid-li" => "a bare MCID kid (no /Pg on it or above) in a list item", || {
        let mut d = basic(); let l = d.elem(None, "L"); let li = d.elem(Some(l), "LI"); bare_line(&mut d, li, 630.0, "Item text"); d.finish()
    };
    "tree-bare-mcid-tr" => "a bare MCID kid (no /Pg on it or above) in a table row", || {
        let mut d = basic(); let t = d.elem(None, "Table"); let tr = d.elem(Some(t), "TR"); bare_line(&mut d, tr, 630.0, "Row text"); d.finish()
    };
    "tree-invalid-kid" => "a paragraph whose /K array contains its text MCR and a non-conforming real number 1.5 (ISO 32000-1, Table 323)", || {
        let mut d = basic(); let p = d.elem(None, "P"); line(&mut d, p, 616.0, "Odd kid");
        d.kids.entry(p).or_default().push(Object::Real(1.5)); d.finish()
    };
    "tree-owner-type-wrong" => "a paragraph whose own /Type is /Para", || {
        let mut d = basic(); let p = d.para(None, 0, 630.0, "Odd paragraph."); d.set(p, "Type", name("Para")); d.finish()
    };
    "tree-page-no-structparents" => "a page with tagged content and no /StructParents", || {
        let mut d = basic(); d.patches.push(Box::new(|doc| { page_dict(doc).remove(b"StructParents"); })); d.finish()
    };
    "tree-entry-not-found" => "a page whose /StructParents key is not in the parent tree", || {
        let mut d = basic(); d.patches.push(Box::new(|doc| { page_dict(doc).set("StructParents", 99); })); d.finish()
    };
    "tree-inconsistent-entry" => "the parent tree gives the paragraph's MCID to the heading", || {
        let mut d = basic(); d.patches.push(Box::new(|doc| { let a = page_tree_array(doc); a[1] = a[0].clone(); })); d.finish()
    };
    "tree-invalid-entry" => "the parent tree's item for the paragraph's MCID is the number 7", || {
        let mut d = basic(); d.patches.push(Box::new(|doc| { page_tree_array(doc)[1] = Object::Integer(7); })); d.finish()
    };
    "tree-short-entry" => "the parent tree's array for the page lacks the paragraph's MCID", || {
        let mut d = basic(); d.patches.push(Box::new(|doc| { page_tree_array(doc).truncate(1); })); d.finish()
    };
    "tree-annot-no-structparent" => "a tagged link annotation without /StructParent", || {
        let mut d = basic(); link(&mut d, 620.0, "Example link", Some("Example link")); let a = d.annots[0][0].as_reference().unwrap();
        d.patches.push(Box::new(move |doc| { doc.get_dictionary_mut(a).unwrap().remove(b"StructParent"); })); d.finish()
    };
    "tree-annot-in-p" => "a Square annotation whose OBJR is in a paragraph, not an Annot element", || {
        let mut d = basic(); let p = d.para(None, 0, 620.0, "Paragraph with a box.");
        d.annot(0, dictionary! { "Subtype" => "Square", "Rect" => rect([72.0, 500.0, 172.0, 560.0]), "C" => vec![1.into(), 0.into(), 0.into()], "Contents" => text_string("A red box") }, Some(p)); d.finish()
    };
    "tree-widget-in-p" => "a text field whose widget's OBJR is in a paragraph, not a Form element", || {
        let mut d = basic(); let p = d.para(None, 0, 630.0, "Your name:"); text_field_in(&mut d, 600.0, Some("Your name"), Some(p)); d.finish()
    };
    "tree-widget-objr-no-pg" => "a text field without /TU whose OBJR in a Form element has no /Pg and whose Form has no /Pg (ISO 32000-1, Table 325)", || {
        let mut d = basic(); let form = d.elem(None, "Form"); text_field_in(&mut d, 600.0, None, Some(form));
        if let Some(Object::Dictionary(objr)) = d.kids.get_mut(&form).and_then(|k| k.last_mut()) { objr.remove(b"Pg"); }
        d.finish()
    };
    "tree-form-children" => "five Form elements without a Role attribute that hold more or less than one form field (ISO 32000-1, Table 340): nothing, only text, a field with its label, two fields, and a link", || {
        let mut d = basic(); d.elem(None, "Form");
        let form = d.elem(None, "Form"); d.text(form, 0, 72.0, 660.0, 12.0, "Jane Doe");
        let form = d.elem(None, "Form"); d.text(form, 0, 72.0, 630.0, 12.0, "Your name:"); text_field_in(&mut d, 600.0, Some("Your name"), Some(form));
        let form = d.elem(None, "Form"); text_field_in(&mut d, 570.0, Some("Your street"), Some(form)); text_field_in(&mut d, 540.0, Some("Your city"), Some(form));
        let form = d.elem(None, "Form"); link_annotation(&mut d, form, 510.0); d.finish()
    };
    "tree-form-role" => "a Form element with one field, and Form elements whose Role attribute says what kind of field their text shows (ISO 32000-1, Tables 340 and 348)", || {
        let mut d = basic(); let form = d.elem(None, "Form"); text_field_in(&mut d, 640.0, Some("Your name"), Some(form));
        let role = |kind: &str| dictionary! { "O" => name("PrintField"), "Role" => name(kind) };
        let form = d.elem(None, "Form"); d.text(form, 0, 72.0, 610.0, 12.0, "Jane Doe"); d.set(form, "A", role("tv"));
        let form = d.elem(None, "Form"); d.text(form, 0, 72.0, 580.0, 12.0, "Your city:"); text_field_in(&mut d, 550.0, Some("Your city"), Some(form)); d.set(form, "A", role("tv"));
        d.finish()
    };
    "tree-heading-objr-missing-page" => "a heading whose Form kid refers to a text field with /Pg naming a non-existent object", || {
        let mut d = basic(); let h = d.elem(None, "H1"); d.text(h, 0, 72.0, 680.0, 18.0, "Heading");
        let form = d.elem(Some(h), "Form"); text_field_in(&mut d, 600.0, Some("Name"), Some(form));
        if let Some(Object::Dictionary(objr)) = d.kids.get_mut(&form).and_then(|k| k.last_mut()) { objr.set("Pg", Object::Reference((9999, 0))); }
        d.finish()
    };
    "tree-text-in-list" => "text directly in a list element and in a Sect", || {
        let mut d = basic(); let l = d.elem(None, "L"); line(&mut d, l, 630.0, "List text"); fill(&mut d, l, "L", 616.0);
        let s = d.elem(None, "Sect"); line(&mut d, s, 602.0, "Section text"); d.finish()
    };
    "tree-list-mcid-missing" => "a list element whose marked-content reference names an MCID the page does not have", || {
        let mut d = basic(); let l = d.elem(None, "L"); fill(&mut d, l, "L", 630.0); let pg = d.pages[0];
        d.kids.get_mut(&l).unwrap().push(Object::Dictionary(dictionary! { "Type" => "MCR", "Pg" => pg, "MCID" => 9 })); d.finish()
    };
}

fixtures! { annotations;
    "annot-square-no-contents" => "a Square annotation in an Annot element, without Contents", || {
        let mut d = basic(); let p = d.elem(None, "P"); let a = d.elem(Some(p), "Annot");
        d.annot(0, dictionary! { "Subtype" => "Square", "Rect" => rect([72.0, 500.0, 172.0, 560.0]), "C" => vec![1.into(), 0.into(), 0.into()] }, Some(a)); d.finish()
    };
    "annot-square-ok" => "a Square annotation in an Annot element, with Contents", || {
        let mut d = basic(); let p = d.elem(None, "P"); let a = d.elem(Some(p), "Annot");
        d.annot(0, dictionary! { "Subtype" => "Square", "Rect" => rect([72.0, 500.0, 172.0, 560.0]), "C" => vec![1.into(), 0.into(), 0.into()], "Contents" => text_string("A red box") }, Some(a)); d.finish()
    };
    "annot-square-not-tagged" => "a Square annotation with Contents, not in the structure tree", || {
        let mut d = basic();
        d.annot(0, dictionary! { "Subtype" => "Square", "Rect" => rect([72.0, 500.0, 172.0, 560.0]), "C" => vec![1.into(), 0.into(), 0.into()], "Contents" => text_string("A red box") }, None); d.finish()
    };
    "annot-link-in-p" => "a link annotation whose OBJR is in a P, not a Link", || {
        let mut d = basic(); let p = d.para(None, 0, 620.0, "Example link");
        d.annot(0, dictionary! { "Subtype" => "Link", "Rect" => rect([72.0, 618.0, 160.0, 634.0]), "Contents" => text_string("Example link"), "Border" => vec![0.into(), 0.into(), 0.into()],
            "A" => dictionary! { "S" => "URI", "URI" => text_string("https://example.com/") } }, Some(p)); d.finish()
    };
    "annot-link-contents-space" => "a link annotation whose Contents is a space", || { let mut d = basic(); link(&mut d, 620.0, "Example link", Some(" ")); d.finish() };
    "annot-url-text-no-link" => "a URL written as text with no link annotation", || { let mut d = basic(); d.para(None, 0, 620.0, "See https://example.com/ for more."); d.finish() };
    "annot-url-text-namespace" => "prose XML namespace URIs stay quiet for url-text/no-link while a real documentation URL in the same document is still flagged", || {
        let mut d = basic();
        d.para(None, 0, 620.0, "Each packet uses the namespace of http://ns.example.org/app/ and namespace URI: http://ns.example.org/v2/.");
        d.para(None, 0, 590.0, "See the namespace guide at https://example.org/docs for details.");
        d.finish()
    };
    "annot-field-ok" => "a text field with TU in a Form element", || { let mut d = basic(); text_field(&mut d, 600.0, Some("Your name"), true); d.finish() };
    "annot-field-no-tu" => "a text field without TU in a Form element", || { let mut d = basic(); text_field(&mut d, 600.0, None, true); d.finish() };
    "annot-field-placeholders" => "three text fields whose TU is a placeholder or a path that a program made, and one whose TU is its name", || {
        let mut d = basic();
        let names = ["undefined", ".", "topmostSubform[0].Page1[0].f1_01[0]", "name"];
        for (index, name) in names.into_iter().enumerate() {
            text_field(&mut d, 600.0 - 40.0 * index as f32, Some(name), true);
        }
        d.finish()
    };
    "annot-field-placeholders-more" => "form fields whose TU is a default control-type name (DropDownList1, LijstKeuzerondje) or a bare number on a text field (1, [2])", || {
        let mut d = basic();
        // 1. Choice field with LiveCycle default DropDownList1
        let f_ch = d.elem(None, "Form");
        let ap = d.d.add_object(lopdf::Stream::new(
            dictionary! { "Type" => "XObject", "Subtype" => "Form", "BBox" => vec![0.into(), 0.into(), 200.into(), 20.into()] },
            b"/Tx BMC 0 G 0.5 0.5 199 19 re S EMC".to_vec(),
        ));
        let w_ch = dictionary! {
            "Subtype" => "Widget", "FT" => "Ch", "T" => text_string("DropDownList1[0]"),
            "TU" => text_string("DropDownList1"), "Rect" => rect([72.0, 600.0, 272.0, 620.0]),
            "F" => 4, "DA" => text_string("/F1 12 Tf 0 g"),
            "Opt" => vec![text_string("One"), text_string("Two")],
            "MK" => dictionary! { "BC" => vec![0.into()] }, "AP" => dictionary! { "N" => ap }
        };
        let id_ch = d.annot(0, w_ch, Some(f_ch));
        d.fields.push(id_ch.into());
        // 2. Radio/button field with Dutch default LijstKeuzerondje
        let f_btn = d.elem(None, "Form");
        let w_btn = dictionary! {
            "Subtype" => "Widget", "FT" => "Btn", "T" => text_string("LijstKeuzerondje[0]"),
            "TU" => text_string("LijstKeuzerondje"), "Rect" => rect([72.0, 560.0, 92.0, 580.0]),
            "F" => 4, "MK" => dictionary! { "BC" => vec![0.into()] }, "AP" => dictionary! { "N" => ap }
        };
        let id_btn = d.annot(0, w_btn, Some(f_btn));
        d.fields.push(id_btn.into());
        // 3 & 4. Text fields with bare numbers "1" and "[2]"
        text_field(&mut d, 520.0, Some("1"), true);
        text_field(&mut d, 480.0, Some("[2]"), true);
        d.finish()
    };
    "annot-field-placeholders-controls" => "valid form fields: a button named 1, a text field named 2024, Room [1], Program Requested, and Signature field", || {
        let mut d = basic();
        let ap = d.d.add_object(lopdf::Stream::new(
            dictionary! { "Type" => "XObject", "Subtype" => "Form", "BBox" => vec![0.into(), 0.into(), 200.into(), 20.into()] },
            b"/Tx BMC 0 G 0.5 0.5 199 19 re S EMC".to_vec(),
        ));
        // Button with numeric TU "1" (e.g. rating or keypad button) stays quiet.
        let f_btn = d.elem(None, "Form");
        let w_btn = dictionary! {
            "Subtype" => "Widget", "FT" => "Btn", "T" => text_string("rating_1"),
            "TU" => text_string("1"), "Rect" => rect([72.0, 600.0, 92.0, 620.0]),
            "F" => 4, "MK" => dictionary! { "BC" => vec![0.into()] }, "AP" => dictionary! { "N" => ap }
        };
        let id_btn = d.annot(0, w_btn, Some(f_btn));
        d.fields.push(id_btn.into());
        // Descriptive choice field
        let f_ch = d.elem(None, "Form");
        let w_ch = dictionary! {
            "Subtype" => "Widget", "FT" => "Ch", "T" => text_string("program"),
            "TU" => text_string("Program Requested"), "Rect" => rect([72.0, 560.0, 272.0, 580.0]),
            "F" => 4, "DA" => text_string("/F1 12 Tf 0 g"),
            "Opt" => vec![text_string("One"), text_string("Two")],
            "MK" => dictionary! { "BC" => vec![0.into()] }, "AP" => dictionary! { "N" => ap }
        };
        let id_ch = d.annot(0, w_ch, Some(f_ch));
        d.fields.push(id_ch.into());
        for (i, tu) in ["2024", "Room [1]", "Signature field"].into_iter().enumerate() {
            text_field(&mut d, 520.0 - 40.0 * i as f32, Some(tu), true);
        }
        d.finish()
    };
    "annot-field-matching-label" => "a choice field whose /TU matches its visible adjacent label stays quiet while a mismatched generic /TU and a bare numeric /TU next to a digit still trigger field-name-quality/placeholder", || {
        let mut d = basic();
        let ap = d.d.add_object(lopdf::Stream::new(
            dictionary! { "Type" => "XObject", "Subtype" => "Form", "BBox" => vec![0.into(), 0.into(), 200.into(), 20.into()] },
            b"/Tx BMC 0 G 0.5 0.5 199 19 re S EMC".to_vec(),
        ));
        // 1. Valid control: visible label "Combo box" directly left of choice field with TU "Combo box".
        let l1 = d.elem(None, "P");
        d.text(l1, 0, 24.0, 704.0, 11.0, "Combo box");
        let f1 = d.elem(None, "Form");
        let w1 = dictionary! {
            "Subtype" => "Widget", "FT" => "Ch", "T" => text_string("choice1"),
            "TU" => text_string("Combo box"), "Rect" => rect([130.0, 698.0, 330.0, 718.0]),
            "F" => 4, "DA" => text_string("/F1 12 Tf 0 g"),
            "Opt" => vec![text_string("Alpha"), text_string("Beta")],
            "MK" => dictionary! { "BC" => vec![0.into()] }, "AP" => dictionary! { "N" => ap }
        };
        let id1 = d.annot(0, w1, Some(f1));
        d.fields.push(id1.into());

        // 2. Positive: visible label "Country" beside choice field whose TU was left as "Combo box".
        let l2 = d.elem(None, "P");
        d.text(l2, 0, 24.0, 664.0, 11.0, "Country");
        let f2 = d.elem(None, "Form");
        let w2 = dictionary! {
            "Subtype" => "Widget", "FT" => "Ch", "T" => text_string("choice2"),
            "TU" => text_string("Combo box"), "Rect" => rect([130.0, 658.0, 330.0, 678.0]),
            "F" => 4, "DA" => text_string("/F1 12 Tf 0 g"),
            "Opt" => vec![text_string("Canada"), text_string("Mexico")],
            "MK" => dictionary! { "BC" => vec![0.into()] }, "AP" => dictionary! { "N" => ap }
        };
        let id2 = d.annot(0, w2, Some(f2));
        d.fields.push(id2.into());

        // 3. Positive: bare numeric TU "1" beside visible row number "1" still triggers placeholder.
        let l3 = d.elem(None, "P");
        d.text(l3, 0, 24.0, 624.0, 11.0, "1");
        let f3 = d.elem(None, "Form");
        let w3 = dictionary! {
            "Subtype" => "Widget", "FT" => "Tx", "T" => text_string("row1"),
            "TU" => text_string("1"), "Rect" => rect([130.0, 618.0, 330.0, 638.0]),
            "F" => 4, "DA" => text_string("/F1 12 Tf 0 g"),
            "MK" => dictionary! { "BC" => vec![0.into()] }, "AP" => dictionary! { "N" => ap }
        };
        let id3 = d.annot(0, w3, Some(f3));
        d.fields.push(id3.into());
        d.finish()
    };
    "annot-field-unlisted" => "two text fields without TU that the page shows, but that no /AcroForm lists; one is below a field named person", || {
        let mut d = basic();
        text_field(&mut d, 600.0, None, true);
        let kid = text_field(&mut d, 560.0, None, true);
        d.fields.clear();
        let person = d.d.add_object(dictionary! { "T" => text_string("person"), "Kids" => vec![kid.into()] });
        d.d.get_dictionary_mut(kid).unwrap().set("Parent", person);
        d.finish()
    };
    "annot-field-on-no-page" => "a text field without TU whose widget is in the /Annots of no page, as in files with an invisible signature", || {
        let mut d = basic();
        let mut field = dictionary! { "Type" => "Annot", "Subtype" => "Widget", "FT" => "Sig", "T" => text_string("Signature1"), "F" => 132, "Rect" => rect([0.0, 0.0, 50.0, 50.0]) };
        field.set("P", d.pages[0]);
        let field = d.d.add_object(field);
        d.fields.push(field.into());
        d.finish()
    };
    "annot-field-unlisted-named" => "a text field with TU that no /AcroForm lists", || {
        let mut d = basic();
        text_field(&mut d, 600.0, Some("Name"), true);
        d.fields.clear();
        d.finish()
    };
    "annot-fields-inherit-type" => "two fields that inherit /FT from a field with TU, but have no TU of their own (ISO 32000-1, Table 220)", || address_fields(Some("Address"), None, [Some("street"), Some("city")]);
    "annot-fields-inherit-type-named" => "two fields with TU that inherit /FT from a field without TU", || address_fields(None, Some("Part of the address"), [Some("street"), Some("city")]);
    "annot-field-two-widgets" => "one field with TU and two widgets that repeat its /FT, but have no /T of their own (ISO 32000-1, 12.7.3)", || address_fields(Some("Address"), None, [None, None]);
    "annot-fields-no-tu" => "two text fields without TU, both kids of a field named person", || {
        let mut d = basic();
        let kids = [("first", 600.0), ("last", 560.0)].map(|(title, y)| {
            let id = text_field(&mut d, y, None, true);
            d.d.get_dictionary_mut(id).unwrap().set("T", text_string(title));
            id
        });
        let parent = d.d.add_object(dictionary! { "T" => text_string("person"), "Kids" => kids.map(Object::from).to_vec() });
        for id in kids { d.d.get_dictionary_mut(id).unwrap().set("Parent", parent); }
        d.fields = vec![parent.into()];
        d.finish()
    };
    "actions-on-focus" => "fields that open a web address, send the form after a script, go to the last page, move the focus and format a value when they get the focus; a hidden and a read-only one that open a web address", || {
        let mut d = basic();
        field_with_actions(&mut d, 620.0, vec![("Fo", action("URI"))], 0);
        let mut harmless = script("app.beep(0);");
        harmless.set("Next", vec![action("SubmitForm").into()]);
        field_with_actions(&mut d, 590.0, vec![("Fo", harmless)], 0);
        field_with_actions(&mut d, 560.0, vec![("Fo", action("Named"))], 0);
        field_with_actions(&mut d, 530.0, vec![("Fo", script("this.getField('other').setFocus();"))], 0);
        field_with_actions(&mut d, 500.0, vec![("Fo", script("// not submitForm()\nevent.target.value = 'submitForm()';"))], 0);
        let hidden = field_with_actions(&mut d, 470.0, vec![("Fo", action("URI"))], 0);
        d.d.get_dictionary_mut(hidden).unwrap().set("F", 2);
        field_with_actions(&mut d, 440.0, vec![("Fo", action("URI"))], 1);
        d.finish()
    };
    "actions-on-input" => "fields that send the form on a keystroke and by a script for a new value, one that formats its value, two widgets of a field with a script, and a check box and a push button that send the form", || {
        let mut d = basic();
        field_with_actions(&mut d, 620.0, vec![("K", action("SubmitForm"))], 0);
        field_with_actions(&mut d, 590.0, vec![("V", script("this.submitForm({ cURL: 'https://example.com/form' });"))], 0);
        field_with_actions(&mut d, 560.0, vec![("K", script("AFNumber_Keystroke(2, 0, 0, 0, '', true);")), ("F", script("AFNumber_Format(2, 0, 0, 0, '', true);"))], 0);
        let widgets = [530.0, 500.0].map(|y| text_field(&mut d, y, None, true));
        for _ in widgets { d.fields.pop(); }
        let field = d.d.add_object(dictionary! { "FT" => "Tx", "T" => text_string("both"), "TU" => text_string("Your town"),
            "Kids" => widgets.map(Object::from).to_vec(), "AA" => dictionary! { "V" => script("this.pageNum = 1;") } });
        d.fields.push(field.into());
        for widget in widgets {
            let widget = d.d.get_dictionary_mut(widget).unwrap();
            widget.set("Parent", field);
            widget.remove(b"T");
        }
        for (y, flags) in [(470.0, 0), (440.0, 1 << 16)] {
            let button = text_field(&mut d, y, Some("Send"), true);
            let button = d.d.get_dictionary_mut(button).unwrap();
            button.set("T", text_string(&format!("button{y}")));
            button.set("FT", "Btn");
            button.set("Ff", flags);
            button.set("A", action("SubmitForm"));
        }
        d.finish()
    };
    "actions-timed" => "a page that is shown for two seconds, and timers in scripts: when the document and a page open, for the whole document, and of a button", || {
        let mut d = basic();
        d.patches.push(Box::new(|doc| {
            let page = doc.get_pages()[&1];
            let page = doc.get_dictionary_mut(page).unwrap();
            page.set("Dur", 2);
            page.set("AA", dictionary! { "O" => script("app.setInterval('tick()', 1000);") });
        }));
        let clock = d.d.add_object(script("app.setInterval('tick()', 1000);"));
        let other = d.d.add_object(script("function tick() { } // app.setTimeOut"));
        d.catalog_extra.set("Names", dictionary! { "JavaScript" => dictionary! { "Names" => vec![text_string("Clock"), clock.into(), text_string("Tick"), other.into()] } });
        d.catalog_extra.set("OpenAction", script("app.setTimeOut('this.closeDoc(true)', 20000);"));
        let button = text_field(&mut d, 600.0, Some("Wait"), true);
        let button = d.d.get_dictionary_mut(button).unwrap();
        button.set("FT", "Btn");
        button.set("Ff", 1 << 16);
        button.set("A", script("app.setTimeOut('tick()', 100);"));
        d.finish()
    };
    "annot-button-caption" => "a push button with a caption (/MK /CA) and no TU, whose field above it has the type", || {
        let mut d = basic(); push_button(&mut d, Some("Submit")); d.finish()
    };
    "annot-button-no-name" => "a push button with neither a caption nor TU", || {
        let mut d = basic(); push_button(&mut d, None); d.finish()
    };
    "annot-field-alt-only" => "a text field without TU whose Form element has an Alt", || {
        let mut d = basic(); let form = d.elem(None, "Form"); d.set(form, "Alt", text_string("Your name"));
        text_field_in(&mut d, 600.0, None, Some(form)); d.finish()
    };
    "annot-field-tu-blank" => "a text field with an empty TU in a Form element", || { let mut d = basic(); text_field(&mut d, 600.0, Some(""), true); d.finish() };
    "annot-field-hidden" => "a hidden text field without TU in a Form element", || {
        let mut d = basic(); let id = text_field(&mut d, 600.0, None, true); d.d.get_dictionary_mut(id).unwrap().set("F", 2); d.finish()
    };
    "annot-square-blank" => "a Square annotation with an empty Contents, in an Annot element with an empty Alt", || {
        let mut d = basic(); let p = d.elem(None, "P"); let a = d.elem(Some(p), "Annot"); d.set(a, "Alt", text_string(""));
        d.annot(0, dictionary! { "Subtype" => "Square", "Rect" => rect([72.0, 500.0, 172.0, 560.0]), "Contents" => text_string("") }, Some(a)); d.finish()
    };
    "annot-link-alt-only" => "a link annotation without Contents whose Link element has an Alt", || {
        let mut d = basic(); let l = link(&mut d, 620.0, "Example link", None); d.set(l, "Alt", text_string("Example link")); d.finish()
    };
    "annot-field-not-tagged" => "a text field with TU, not in the structure tree", || { let mut d = basic(); text_field(&mut d, 600.0, Some("Your name"), false); d.finish() };
    "annot-field-choice" => "a list box (/FT /Ch, /Ff 0) with a widget kid, in a Form element", || { let mut d = basic(); choice_field(&mut d, Some(0), false); d.finish() };
    "annot-trapnet" => "a TrapNet annotation", || {
        let mut d = basic(); d.annot(0, dictionary! { "Subtype" => "TrapNet", "Rect" => rect([0.0, 0.0, 10.0, 10.0]), "F" => 4 }, None); d.finish()
    };
    "annot-printermark-tagged" => "a PrinterMark annotation inside an Annot element", || {
        let mut d = basic(); let p = d.elem(None, "P"); let a = d.elem(Some(p), "Annot");
        d.annot(0, dictionary! { "Subtype" => "PrinterMark", "Rect" => rect([0.0, 0.0, 10.0, 10.0]), "Contents" => text_string("Mark") }, Some(a)); d.finish()
    };
    "annot-printermark-content" => "PrinterMark annotations outside the structure tree: one paints a cross that is an artifact, one a cross that is not, one has both in its two states, and one has no appearance", || {
        let mut d = basic();
        let cross = "0 5 m 10 5 l 5 0 m 5 10 l S";
        let [artifact, content] = [format!("/Artifact BMC {cross} EMC"), cross.to_string()].map(|ops| {
            let form = dictionary! { "Type" => "XObject", "Subtype" => "Form", "BBox" => rect([0.0, 0.0, 10.0, 10.0]) };
            d.d.add_object(Stream::new(form, ops.into_bytes()))
        });
        let looks: [Option<Object>; 4] = [
            Some(artifact.into()),
            Some(content.into()),
            Some(dictionary! { "Cross" => artifact, "Circle" => content }.into()),
            None,
        ];
        for (index, look) in looks.into_iter().enumerate() {
            let left = 100.0 * index as f32;
            let mut mark = dictionary! { "Subtype" => "PrinterMark", "F" => 68, "Rect" => rect([left, 0.0, left + 10.0, 10.0]) };
            if let Some(look) = look {
                mark.set("AP", dictionary! { "N" => look });
                mark.set("AS", "Cross");
            }
            d.annot(0, mark, None);
        }
        d.finish()
    };
    "annot-no-subtype" => "an annotation without /Subtype, which is required (ISO 32000-1, Table 164), and one with a type of its own", || {
        let mut d = basic();
        for (left, subtype) in [(72.0, None), (172.0, Some("Custom"))] {
            let owner = d.elem(None, "Annot");
            let mut annotation = dictionary! { "Rect" => rect([left, 600.0, left + 50.0, 620.0]), "Contents" => text_string("A note") };
            if let Some(subtype) = subtype {
                annotation.set("Subtype", subtype);
            }
            d.annot(0, annotation, Some(owner));
        }
        d.finish()
    };
    "annot-type-custom-no-alt" => "an annotation of a type that ISO 32000-1 does not have, without a description (ISO 14289-1, 7.18.2 and 7.18.1)", || {
        let mut d = basic(); let owner = d.elem(None, "Annot");
        d.annot(0, dictionary! { "Subtype" => "Custom", "Rect" => rect([72.0, 600.0, 92.0, 620.0]) }, Some(owner)); d.finish()
    };
    "annot-file-no-uf" => "a FileAttachment annotation whose file specification has /F but no /UF (ISO 14289-1, 7.18.7 and 7.11)", || {
        let mut d = basic(); let ef = d.d.add_object(lopdf::Stream::new(dictionary! { "Type" => "EmbeddedFile" }, b"hello".to_vec()));
        let fs = d.d.add_object(dictionary! { "Type" => "Filespec", "F" => text_string("hello.txt"), "EF" => dictionary! { "F" => ef } });
        let owner = d.elem(None, "Annot");
        d.annot(0, dictionary! { "Subtype" => "FileAttachment", "Rect" => rect([72.0, 600.0, 92.0, 620.0]), "Contents" => text_string("A greeting"), "FS" => fs }, Some(owner)); d.finish()
    };
    "annot-type-wrong" => "an annotation whose /Type is /Annotation", || {
        let mut d = basic(); let id = link(&mut d, 620.0, "Example link", Some("Example link"));
        let _ = id; let a = d.annots[0][0].as_reference().unwrap(); d.d.get_dictionary_mut(a).unwrap().set("Type", "Annotation"); d.finish()
    };
}

fixtures! { text;
    "text-outside-page" => "a tagged paragraph drawn above the page", || { let mut d = basic(); d.para(None, 0, 850.0, "Off the page."); d.finish() };
    "text-bdc-in-bt" => "marked content that starts inside a text object and ends after it", || {
        let mut d = basic(); let p = d.elem(None, "P"); let mcid = d.mcid(p, 0);
        d.draw(0, &format!("BT /P <</MCID {mcid}>> BDC /F1 12 Tf 72 620 Td {} Tj ET EMC", pdf_str("Straddling."))); d.finish()
    };
    "text-bdc-whole-bt" => "marked content wholly inside a text object (allowed)", || {
        let mut d = basic(); let p = d.elem(None, "P"); let mcid = d.mcid(p, 0);
        d.draw(0, &format!("BT /F1 12 Tf 72 620 Td /P <</MCID {mcid}>> BDC {} Tj EMC ET", pdf_str("Inside."))); d.finish()
    };
    "text-artifact-in-tagged" => "an artifact nested in a tagged paragraph", || {
        let mut d = basic(); let p = d.elem(None, "P"); let mcid = d.mcid(p, 0);
        d.draw(0, &format!("/P <</MCID {mcid}>> BDC BT /F1 12 Tf 72 620 Td {} Tj ET /Artifact BMC 0 0 1 rg 72 600 100 2 re f EMC EMC", pdf_str("Tagged.")));
        d.finish()
    };
    "text-artifact-in-tagged-unparsable" => "an artifact nested in a tagged paragraph on a page whose content stream violates operator state rules (f* without a path)", || {
        let mut d = basic(); let p = d.elem(None, "P"); let mcid = d.mcid(p, 0);
        d.draw(0, &format!("/P <</MCID {mcid}>> BDC BT /F1 12 Tf 72 620 Td {} Tj ET /Artifact BMC 0 0 1 rg 72 600 100 2 re f EMC EMC /Artifact BMC EMC f*", pdf_str("Tagged.")));
        d.finish()
    };
    "text-symbol-differences-widths" => "untagged text in Symbol and ZapfDingbats without /Widths, with /Differences naming glyphs from their built-in encodings", || {
        let mut d = basic();
        let symbol = d.d.add_object(dictionary! { "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Symbol",
            "Encoding" => dictionary! { "Type" => "Encoding", "Differences" => vec![1.into(), name("Sigma"), name("parenleft")] } });
        let dingbats = d.d.add_object(dictionary! { "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "ZapfDingbats",
            "Encoding" => dictionary! { "Type" => "Encoding", "Differences" => vec![1.into(), name("a1")] } });
        d.add_font(0, "S1", symbol); d.add_font(0, "Z1", dingbats);
        d.draw(0, "BT /S1 10 Tf 72 600 Td <01> Tj ET BT /S1 10 Tf 72 560 Td <02> Tj ET BT /Z1 10 Tf 72 520 Td <01> Tj ET");
        d.finish()
    };
    "text-type3-unmappable" => "text in a Type 3 font with made-up glyph names and no ToUnicode", || {
        let mut d = basic(); let f = d.type3_font(["g1", "g2", "g3"], false); d.add_font(0, "T3", f);
        let p = d.elem(None, "P"); d.text_in(p, 0, "T3", 72.0, 620.0, 12.0, "(ABC)"); d.finish()
    };
    "text-type3-mapped" => "text in a Type 3 font with a ToUnicode CMap", || {
        let mut d = basic(); let f = d.type3_font(["g1", "g2", "g3"], true); d.add_font(0, "T3", f);
        let p = d.elem(None, "P"); d.text_in(p, 0, "T3", 72.0, 620.0, 12.0, "(ABC)"); d.finish()
    };
    "text-type0-identity" => "text in a Type 0 font over CIDFontType2 with /CIDToGIDMap /Identity", || {
        let mut d = basic(); let f = d.type0_font(Some(name("Identity"))); d.add_font(0, "C1", f);
        let p = d.elem(None, "P"); d.text_in(p, 0, "C1", 72.0, 620.0, 12.0, &cid_hex("CID text")); d.finish()
    };
    "text-type0-cjk-no-tounicode" => "text in a Type 0 font with /Encoding UniJIS-UCS2-H over Adobe-Japan1 and no ToUnicode", || {
        let mut d = basic(); let f = d.type0_font(Some(name("Identity"))); d.add_font(0, "C1", f);
        let font = d.d.get_dictionary_mut(f).unwrap(); font.remove(b"ToUnicode"); font.set("Encoding", "UniJIS-UCS2-H");
        let cid = d.d.get_dictionary(f).unwrap().get(b"DescendantFonts").unwrap().as_array().unwrap()[0].as_reference().unwrap();
        d.d.get_dictionary_mut(cid).unwrap().set("CIDSystemInfo", dictionary! { "Registry" => text_string("Adobe"), "Ordering" => text_string("Japan1"), "Supplement" => 6 });
        let ucs2 = format!("<{}>", "CJK text".bytes().map(|b| format!("{b:04X}")).collect::<String>());
        let p = d.elem(None, "P"); d.text_in(p, 0, "C1", 72.0, 620.0, 12.0, &ucs2); d.finish()
    };
    "text-type0-cmap-reference" => "text in a Type 0 font whose embedded CMap stream contains an indirect reference (ISO 32000-1, 9.7.5.3)", || {
        let mut d = basic(); let f = d.type0_font(Some(name("Identity"))); d.add_font(0, "C1", f);
        let info = d.d.add_object(dictionary! { "Registry" => text_string("Adobe"), "Ordering" => text_string("Identity"), "Supplement" => 0 });
        let program = format!(concat!("/CIDInit /ProcSet findresource begin 12 dict begin begincmap\n/CIDSystemInfo {} 0 R def\n",
            "/CMapName /Pave-H def /CMapType 1 def\n1 begincodespacerange <0000> <FFFF> endcodespacerange\n",
            "1 begincidrange <0000> <FFFF> 0 endcidrange\nendcmap CMapName currentdict /CMap defineresource pop end end"), info.0);
        let cmap = d.d.add_object(lopdf::Stream::new(dictionary! { "Type" => "CMap", "CMapName" => "Pave-H", "CIDSystemInfo" => info }, program.into_bytes()));
        d.d.get_dictionary_mut(f).unwrap().set("Encoding", cmap);
        let p = d.elem(None, "P"); d.text_in(p, 0, "C1", 72.0, 620.0, 12.0, &cid_hex("CID text")); d.finish()
    };
    "text-tounicode-nul" => "a paragraph whose single glyph maps to U+0000 via /ToUnicode (ISO 14289-1, 7.21.7)", || {
        let mut d = basic(); let f = d.type0_font(Some(name("Identity"))); d.add_font(0, "C1", f);
        let cmap = concat!("/CIDInit /ProcSet findresource begin 12 dict begin begincmap /CMapName /Pave-UCS def /CMapType 2 def\n",
            "1 begincodespacerange <0000> <FFFF> endcodespacerange 1 beginbfchar <0003> <0000> endbfchar endcmap\n",
            "CMapName currentdict /CMap defineresource pop end end");
        let tu = d.d.add_object(lopdf::Stream::new(lopdf::Dictionary::new(), cmap.as_bytes().to_vec()));
        d.d.get_dictionary_mut(f).unwrap().set("ToUnicode", tu);
        let p = d.elem(None, "P"); d.text_in(p, 0, "C1", 72.0, 620.0, 24.0, "<0003>"); d.finish()
    };
    "text-tounicode-byte-order-mark" => "a glyph that /ToUnicode maps to U+FEFF (ISO 14289-1, 7.21.7)", || glyph_mapped_to("FEFF", None);
    "text-tounicode-noncharacter" => "a glyph that /ToUnicode maps to a letter and U+FFFE (ISO 14289-1, 7.21.7)", || glyph_mapped_to("0041FFFE", None);
    "text-tounicode-nul-replaced" => "a glyph that /ToUnicode maps to U+0000, in a paragraph with /ActualText", || glyph_mapped_to("0000", Some("A"));
    "text-symbols" => "texts with characters of private use areas and U+FFFD in running text, in front of a text, in a label and in an artifact, and some that another text stands for", || {
        let mut d = basic(); add_symbols(&mut d); d.finish()
    };
    "text-symbols-list-markers" => "unlabelled list markers and icons with private-use or U+FFFD /ActualText, plus private-use bullet glyphs inside unlabelled LBody elements and mid-sentence", text_symbols_list_markers;
    "text-symbols-list-controls" => "valid look-alike list markers and symbols with standard Unicode /ActualText, Lbl semantics, artifacts, empty spans, and Symbol spaces", text_symbols_list_controls;
    "text-pua-outlined-f020" => "outlined TrueType glyph mapped to U+F020 triggers unicode-mapping/private-use while empty-outline U+F020 space, Lbl, ActualText, and Artifact controls stay quiet", text_pua_outlined_f020;
    "text-tounicode-other-letters" => "a font whose /ToUnicode maps two glyphs for fi to i, T_h to h and theta to q, and others to the right letters", || letters_of_other_glyphs(true);
    "text-tounicode-other-letters-replaced" => "a font whose /ToUnicode maps glyphs to the wrong letters, only shown where an /ActualText stands for them", || letters_of_other_glyphs(false);
    "text-tounicode-other-characters" => "a font whose /ToUnicode maps the glyph of > to A and that of 1 to a control character, others to characters that look the same, and one to a wrong character that only an /ActualText stands for", characters_of_other_glyphs;
    "text-tounicode-name" => "a font whose /ToUnicode entry is a name (/Identity-H) instead of a CMap stream (ISO 32000-1, Table 111)", || {
        let mut d = basic(); let f = d.font; d.d.get_dictionary_mut(f).unwrap().set("ToUnicode", name("Identity-H")); d.finish()
    };
    "text-type0-no-cidtogidmap" => "a CIDFontType2 without /CIDToGIDMap", || {
        let mut d = basic(); let f = d.type0_font(None); d.add_font(0, "C1", f);
        let p = d.elem(None, "P"); d.text_in(p, 0, "C1", 72.0, 620.0, 12.0, &cid_hex("CID text")); d.finish()
    };
    "text-type0-not-embedded" => "a CIDFontType2 without /CIDToGIDMap that is not embedded, so it needs none (ISO 32000-1, Table 117)", || {
        let mut d = basic(); let f = d.type0_font(None); d.add_font(0, "C1", f);
        for object in d.d.objects.values_mut() {
            if let Ok(descriptor) = object.as_dict_mut() {
                if descriptor.get(b"FontName").is_ok_and(|name| name.as_name().is_ok_and(|name| name == b"PaveBoxCID")) { descriptor.remove(b"FontFile2"); }
            }
        }
        let p = d.elem(None, "P"); d.text_in(p, 0, "C1", 72.0, 620.0, 12.0, &cid_hex("CID text")); d.finish()
    };
    "text-type0-bad-cidtogidmap" => "a CIDFontType2 whose /CIDToGIDMap is the name /Custom", || {
        let mut d = basic(); let f = d.type0_font(Some(name("Custom"))); d.add_font(0, "C1", f);
        let p = d.elem(None, "P"); d.text_in(p, 0, "C1", 72.0, 620.0, 12.0, &cid_hex("CID text")); d.finish()
    };
    "text-symbolic-tt-encoding" => "the box font flagged symbolic but with /Encoding WinAnsiEncoding", || {
        let mut d = basic(); let desc = d.d.get_dictionary(d.font).unwrap().get(b"FontDescriptor").unwrap().as_reference().unwrap();
        d.d.get_dictionary_mut(desc).unwrap().set("Flags", 4); d.finish()
    };
    "text-nonsymbolic-tt-no-encoding" => "a non-symbolic TrueType font without an /Encoding entry (ISO 14289-1, 7.21.6)", || {
        let mut d = basic(); d.d.get_dictionary_mut(d.font).unwrap().remove(b"Encoding"); d.finish()
    };
    "text-nonsymbolic-tt-differences" => "the box font with an encoding dictionary of /Differences only, no /BaseEncoding", || {
        let mut d = basic();
        d.d.get_dictionary_mut(d.font).unwrap().set("Encoding", dictionary! { "Type" => "Encoding", "Differences" => vec![65.into(), name("A")] }); d.finish()
    };
    "text-nonsymbolic-tt-standard-encoding" => "a non-symbolic TrueType font with /Encoding /StandardEncoding instead of WinAnsiEncoding or MacRomanEncoding (ISO 14289-1, 7.21.6)", || {
        let mut d = basic(); d.d.get_dictionary_mut(d.font).unwrap().set("Encoding", name("StandardEncoding")); d.finish()
    };
    "text-font-hhea-descender-zero" => "no /Lang; embedded TrueType font whose hhea ascender is 900 and descender is 0 (FontDescriptor 800/-200)", || {
        let mut d = basic(); d.meta.lang = None; set_font_program(&mut d, super::font::truetype_with(900, 0, &[(3, 1)])); d.finish()
    };
    "text-font-hhea-differs" => "no /Lang, the box font's program with hhea ascender 900 and descender -100 (descriptor 800/-200)", || {
        let mut d = basic(); d.meta.lang = None; set_font_program(&mut d, super::font::truetype_with(900, -100, &[(3, 1)])); d.finish()
    };
    "text-font-hhea-no-cmap" => "no /Lang, the box font's program with hhea 900/-100 and no cmap table (descriptor 800/-200)", || {
        let mut d = basic(); d.meta.lang = None; set_font_program(&mut d, super::font::truetype_with(900, -100, &[])); d.finish()
    };
    "text-alt-gibberish" => "a Figure whose alternate text is letters in no language", || { let mut d = basic(); d.figure(None, 0, 72.0, 450.0, Some("xqzv bnmt kplr")); d.finish() };
    "text-alt-placeholders" => "four Figures whose alternate text is a placeholder, and one whose alternate text is a number", || {
        let mut d = basic();
        let texts = ["image", "Figure 2", "Insert alt text here", ".", "3"];
        for (text, y) in texts.into_iter().zip([560.0, 460.0, 360.0, 260.0, 160.0]) {
            d.figure(None, 0, 72.0, y, Some(text));
        }
        d.finish()
    };
    "text-alt-placeholders-more" => "Figures with generic graphic-type placeholders (Chart, Diagram, Thumbnail Image, Cattura10) and spaced image file names", || {
        let mut d = basic();
        let texts = [
            "Chart",
            "Diagram",
            "Thumbnail Image",
            "Cattura10",
            "Screenshot 2026-01-01 at 10.00.00.png",
            "quarterly results (2).jpg",
        ];
        for (text, y) in texts.into_iter().zip([620.0, 530.0, 440.0, 350.0, 260.0, 170.0]) {
            d.figure(None, 0, 72.0, y, Some(text));
        }
        d.finish()
    };
    "text-alt-placeholders-controls" => "valid Figures with descriptive alt text mentioning charts, diagrams, logos, bullets, or file extensions in prose", || {
        let mut d = basic();
        let texts = [
            "Chart of quarterly sales",
            "Diagram showing the three steps",
            "Logo",
            "bullet",
            "Seal",
            "Dialog box prompting the user to save the exported chart image as report.png",
        ];
        for (text, y) in texts.into_iter().zip([620.0, 530.0, 440.0, 350.0, 260.0, 170.0]) {
            d.figure(None, 0, 72.0, y, Some(text));
        }
        d.finish()
    };
    "text-actualtext-gibberish" => "a Span whose ActualText is letters in no language", || {
        let mut d = basic(); let p = d.elem(None, "P"); let s = d.elem(Some(p), "Span"); d.set(s, "ActualText", text_string("xqzv bnmt kplr"));
        d.text(s, 0, 72.0, 620.0, 12.0, "Text"); d.finish()
    };
    "text-color-operands" => "rg with two operands", || {
        let mut d = basic(); let p = d.elem(None, "P"); let mcid = d.mcid(p, 0);
        d.draw(0, &format!("/P <</MCID {mcid}>> BDC 1 0 rg BT /F1 12 Tf 72 620 Td {} Tj ET EMC", pdf_str("Colour."))); d.finish()
    };
    "text-operand-type" => "Tf whose size is a string", || {
        let mut d = basic(); let p = d.elem(None, "P"); let mcid = d.mcid(p, 0);
        d.draw(0, &format!("/P <</MCID {mcid}>> BDC BT /F1 (12) Tf 72 620 Td {} Tj ET EMC", pdf_str("Size."))); d.finish()
    };
    "text-operand-real-for-integer" => "a line join (j) of 1.5", || {
        let mut d = basic(); d.draw(0, "/Artifact BMC 1.5 j 0 0 1 RG 72 600 m 300 600 l S EMC"); d.finish()
    };
    "text-operand-extra" => "q with an operand", || {
        let mut d = basic(); d.draw(0, "/Artifact BMC 1 q 0 0 1 rg 72 600 100 2 re f Q EMC"); d.finish()
    };
    "text-content-reference" => "an indirect reference (1 0 R) appearing as an operand in a page content stream (ISO 32000-1, 7.8.2)", || {
        let mut d = basic(); d.draw(0, "/Artifact BMC 1 0 R 3 w EMC"); d.finish()
    };
    "text-content-syntax-error" => "a content stream with an unterminated string", || {
        let mut d = basic(); d.draw(0, "/Artifact BMC BT /F1 12 Tf 72 600 Td (unterminated Tj ET EMC"); d.finish()
    };
    "xobject-tagged-form" => "a form with tagged content that is painted once", || {
        let mut d = basic(); form_of_lines(&mut d, &[(0, "First line"), (1, "Second line")], true);
        d.draw(0, "q 1 0 0 1 72 500 cm /Fm Do Q"); d.finish()
    };
    "xobject-untagged-form-reused" => "a form that is painted twice as an artifact and still has marked-content identifiers, but no /StructParents", || {
        let mut d = basic(); form_of_lines(&mut d, &[(0, "First line"), (1, "Second line")], false);
        for y in [500, 400] { d.draw(0, &format!("/Artifact BMC q 1 0 0 1 72 {y} cm /Fm Do Q EMC")); }
        d.finish()
    };
    "xobject-tagged-form-reused" => "a form with tagged content that is painted twice on the first page and once on the second (ISO 14289-1, 7.20)", || {
        let mut d = basic(); let second = d.add_page();
        d.para(None, second, 700.0, "Text of the second page.");
        form_of_lines(&mut d, &[(0, "First line"), (1, "Second line")], true);
        for (page, y) in [(0, 500), (0, 400), (second, 500)] { d.draw(page, &format!("q 1 0 0 1 72 {y} cm /Fm Do Q")); }
        d.finish()
    };
    "text-mcid-repeated" => "two paragraphs of a page with the same marked-content identifier, and a form with two lines that also share one (ISO 32000-1, 14.7.4.2)", || {
        let mut d = basic(); let p = d.elem(None, "P"); let mcid = d.mcid(p, 0);
        for (y, text) in [(600, "One paragraph"), (580, "Another paragraph")] {
            d.draw(0, &format!("/P <</MCID {mcid}>> BDC BT /F1 12 Tf 72 {y} Td ({text}) Tj ET EMC"));
        }
        form_of_lines(&mut d, &[(0, "First line"), (0, "Second line")], true);
        d.draw(0, "q 1 0 0 1 72 500 cm /Fm Do Q"); d.finish()
    };
    "text-mcid-missing" => "a structure element referring to an MCID the page does not have", || {
        let mut d = basic(); let p = d.elem(None, "P"); let pg = d.pages[0];
        d.kids.entry(p).or_default().push(Object::Dictionary(dictionary! { "Type" => "MCR", "Pg" => pg, "MCID" => 9 })); d.finish()
    };
    "text-mcid-no-page" => "a structure element whose kid is a bare MCID with no /Pg anywhere", || {
        let mut d = basic(); let p = d.elem(None, "P"); let n = d.mcids[0].len(); d.mcids[0].push(p.into());
        d.kids.entry(p).or_default().push(Object::Integer(n as i64));
        d.draw(0, &format!("/P <</MCID {n}>> BDC BT /F1 12 Tf 72 620 Td {} Tj ET EMC", pdf_str("No page."))); d.finish()
    };
    "text-pg-not-in-document" => "a structure element whose /Pg is a page that is not in the page tree", || {
        let mut d = basic(); let stray = d.d.add_object(dictionary! { "Type" => "Page", "MediaBox" => vec![0.into(), 0.into(), 612.into(), 792.into()] });
        let p = d.elem(None, "P"); d.set(p, "Pg", stray); d.kids.entry(p).or_default().push(Object::Integer(0)); d.finish()
    };
    "text-kid-string" => "a structure element whose /K holds a string", || {
        let mut d = basic(); let p = d.elem(None, "P"); d.kids.entry(p).or_default().push(text_string("not a kid")); d.finish()
    };
    "text-image-bad-flate" => "an image stream marked /FlateDecode whose data is not compressed", || {
        let mut d = basic(); let f = d.figure(None, 0, 72.0, 450.0, Some("A blue square")); let _ = f;
        let im = d.resources[0].get(b"XObject").unwrap().as_dict().unwrap().get(b"Im0").unwrap().as_reference().unwrap();
        if let Object::Stream(s) = d.d.get_object_mut(im).unwrap() { s.dict.set("Filter", "FlateDecode"); }
        d.finish()
    };
    "text-font-type-wrong" => "the font dictionary's /Type is /Fnt", || {
        let mut d = basic(); let f = d.font; d.d.get_dictionary_mut(f).unwrap().set("Type", "Fnt"); d.finish()
    };
}

fixtures! { fonts;
    "font-type1" => "text in a subset of a Type 1 font whose /Widths and /CharSet agree with its program", || {
        letters(Letters::Type1, "(ABC)", |d, _, desc| d.d.get_dictionary_mut(desc).unwrap().set("CharSet", text_string("/A/B/C")))
    };
    "font-cff" => "text in a subset of a CFF font whose /Widths and /CharSet agree with its program", || {
        letters(Letters::Cff, "(ABC)", |d, _, desc| d.d.get_dictionary_mut(desc).unwrap().set("CharSet", text_string("/A/B/C")))
    };
    "font-cid-cff" => "text in a subset of a CID-keyed CFF font whose /W and /CIDSet agree with its program", || {
        letters(Letters::CidCff, &cid_hex("ABC"), |d, _, desc| list_glyphs(d, desc, &[0, 34, 35, 36]))
    };
    "font-notdef" => "text with character code 0, the .notdef glyph, in a Type 0 font (ISO 14289-1, 7.21.8)", || {
        letters(Letters::CidTrueType, "<002200000023>", |_, _, _| ())
    };
    "font-notdef-invisible" => "text with character code 0, the .notdef glyph, in rendering mode 3 (ISO 14289-1, 7.21.8)", || {
        letters(Letters::CidTrueType, "3 Tr <002200000023>", |_, _, _| ())
    };
    "font-notdef-by-name" => "a letter of a Type 1 font that /Differences names .notdef (ISO 14289-1, 7.21.8)", || {
        letters(Letters::Type1, "(ABC)", |d, font, _| {
            let encoding = dictionary! { "Type" => "Encoding", "Differences" => vec![66.into(), name(".notdef")] };
            d.d.get_dictionary_mut(font).unwrap().set("Encoding", encoding);
        })
    };
    "font-glyph-missing" => "text with a CID above the last glyph of the TrueType program (ISO 14289-1, 7.21.4.1)", || {
        letters(Letters::CidTrueType, "<0022012C0023>", |_, _, _| ())
    };
    "font-glyph-missing-in-cmap" => "a letter that the (3,1) cmap of a non-symbolic TrueType font does not have (ISO 14289-1, 7.21.6)", || {
        let mut d = basic(); let p = d.elem(None, "P"); d.text_in(p, 0, "F1", 72.0, 620.0, 12.0, "(A\\351B)"); d.finish()
    };
    "font-glyph-missing-by-name" => "the letter D in a Type 1 font whose program has A, B and C (ISO 14289-1, 7.21.4.1)", || {
        letters(Letters::Type1, "(ABCD)", |_, _, _| ())
    };
    "font-glyph-missing-by-cid" => "text with a CID that the CFF program does not have (ISO 14289-1, 7.21.4.1)", || {
        letters(Letters::CidCff, &cid_hex("ABCD"), |_, _, _| ())
    };
    "font-glyph-missing-invisible" => "a CID above the last glyph and a wrong width, both only in rendering mode 3", || {
        letters(Letters::CidTrueType, "3 Tr <0022012C0023>", |d, font, _| {
            d.d.get_dictionary_mut(font).unwrap().set("DW", 1000);
        })
    };
    "font-widths-differ" => "a Type 1 font whose /Widths gives 550 for a letter that is 500 wide (ISO 14289-1, 7.21.5)", || {
        letters(Letters::Type1, "(ABC)", |d, font, _| {
            d.d.get_dictionary_mut(font).unwrap().set("Widths", vec![550.into(), 600.into(), 700.into()]);
        })
    };
    "font-widths-rounded" => "a Type 1 font whose /Widths differ from the program by up to one thousandth", || {
        letters(Letters::Type1, "(ABC)", |d, font, _| {
            d.d.get_dictionary_mut(font).unwrap().set("Widths", vec![499.into(), Object::Real(600.4), 701.into()]);
        })
    };
    "font-widths-default" => "a CID-keyed CFF font without /W, so that every glyph is 600 wide (ISO 14289-1, 7.21.5)", || {
        letters(Letters::CidCff, &cid_hex("ABC"), |d, font, _| { d.d.get_dictionary_mut(font).unwrap().remove(b"W"); })
    };
    "font-charset-incomplete" => "a Type 1 subset whose /CharSet leaves out a letter (ISO 14289-1, 7.21.4.2)", || {
        letters(Letters::Type1, "(ABC)", |d, _, desc| d.d.get_dictionary_mut(desc).unwrap().set("CharSet", text_string("/A/C")))
    };
    "font-charset-extra" => "a CFF subset whose /CharSet lists a letter that the program does not have (ISO 14289-1, 7.21.4.2)", || {
        letters(Letters::Cff, "(ABC)", |d, _, desc| d.d.get_dictionary_mut(desc).unwrap().set("CharSet", text_string("/A/B/C/D")))
    };
    "font-cidset-incomplete" => "a CID-keyed CFF subset whose /CIDSet leaves out a glyph (ISO 14289-1, 7.21.4.2)", || {
        letters(Letters::CidCff, &cid_hex("ABC"), |d, _, desc| list_glyphs(d, desc, &[34, 36]))
    };
    "font-cidset-incomplete-truetype" => "a TrueType subset whose /CIDSet lists only the glyphs of the text (ISO 14289-1, 7.21.4.2)", || {
        letters(Letters::CidTrueType, &cid_hex("ABC"), |d, _, desc| list_glyphs(d, desc, &[34, 35, 36]))
    };
    "font-cidset-extra" => "a CID-keyed CFF subset whose /CIDSet lists a CID that the program does not have", || {
        letters(Letters::CidCff, &cid_hex("ABC"), |d, _, desc| list_glyphs(d, desc, &[34, 35, 36, 37]))
    };
    "font-glyph-lists-full-font" => "a wrong /CharSet in a font that is not a subset, where it does not matter", || {
        letters(Letters::Type1, "(ABC)", |d, font, desc| {
            d.d.get_dictionary_mut(font).unwrap().set("BaseFont", "PaveLetters");
            let desc = d.d.get_dictionary_mut(desc).unwrap(); desc.set("FontName", "PaveLetters"); desc.set("CharSet", text_string("/A"));
        })
    };
    "font-program-other-format" => "a font whose program is a bare CFF, although its /Subtype says OpenType (ISO 32000-1, Table 126)", || letters(Letters::Cff, "(ABC)", |d, _, descriptor| {
        let program = d.d.get_dictionary(descriptor).unwrap().get(b"FontFile3").unwrap().as_reference().unwrap();
        d.d.get_object_mut(program).unwrap().as_stream_mut().unwrap().dict.set("Subtype", "OpenType");
    });
    "font-program-damaged" => "a Type 1 font whose program is cut off after its clear part", || {
        letters(Letters::Type1, "(ABC)", |d, _, desc| {
            let file = d.d.get_dictionary(desc).unwrap().get(b"FontFile").unwrap().as_reference().unwrap();
            let file = d.d.get_object_mut(file).unwrap().as_stream_mut().unwrap();
            let clear = file.dict.get(b"Length1").unwrap().as_i64().unwrap() as usize;
            let clear = file.content[..clear].to_vec();
            file.set_content(clear);
        })
    };
    "font-cmap-symbol" => "the box font as a symbolic font with the character maps (1,0) and (3,0)", || box_font_cmaps(4, &[(1, 0), (3, 0)]).finish();
    "font-cmap-symbolic-none" => "the box font as a symbolic font without a character map (ISO 14289-1, 7.21.6)", || box_font_cmaps(4, &[]).finish();
    "font-cmap-symbolic-several" => "the box font as a symbolic font with the character maps (1,0) and (3,1) (ISO 14289-1, 7.21.6)", || box_font_cmaps(4, &[(1, 0), (3, 1)]).finish();
    "font-cmap-only-symbol" => "the box font as a non-symbolic font whose only character map is (3,0) (ISO 14289-1, 7.21.6)", || box_font_cmaps(32, &[(3, 0)]).finish();
    "font-cmap-differences-no-unicode" => "a non-symbolic font with /Differences whose only character map is (1,0) (ISO 14289-1, 7.21.6)", || {
        let mut d = box_font_cmaps(32, &[(1, 0)]);
        let encoding = dictionary! { "Type" => "Encoding", "BaseEncoding" => "WinAnsiEncoding", "Differences" => vec![65.into(), name("A")] };
        d.d.get_dictionary_mut(d.font).unwrap().set("Encoding", encoding); d.finish()
    };
}

fixtures! { contrast;
    "contrast-aa-fail-white" => "normal 12 pt light-gray text (#999999, ~2.85:1) on a white page fails WCAG 1.4.3 AA", || {
        let mut d = basic();
        let p = d.elem(None, "P");
        let mcid = d.mcid(p, 0);
        d.draw(0, &format!("/P <</MCID {mcid}>> BDC q 0.6 0.6 0.6 rg BT /F1 12 Tf 72 600 Td {} Tj ET Q EMC", pdf_str("Low contrast gray")));
        d.finish()
    };
    "contrast-aaa-warning" => "normal 12 pt medium-gray text (#666666, ~5.74:1) on a white page passes WCAG 1.4.3 AA and warns on WCAG 1.4.6 AAA", || {
        let mut d = basic();
        let p = d.elem(None, "P");
        let mcid = d.mcid(p, 0);
        d.draw(0, &format!("/P <</MCID {mcid}>> BDC q 0.4 0.4 0.4 rg BT /F1 12 Tf 72 600 Td {} Tj ET Q EMC", pdf_str("Passes AA warns AAA")));
        d.finish()
    };
    "contrast-large-18pt-pass" => "large 18 pt gray text (#888888, ~3.54:1) on white passes WCAG 1.4.3 AA (3:1 threshold) and warns on WCAG 1.4.6 AAA", || {
        let mut d = basic();
        let p = d.elem(None, "P");
        let mcid = d.mcid(p, 0);
        d.draw(0, &format!("/P <</MCID {mcid}>> BDC q 0.533 0.533 0.533 rg BT /F1 18 Tf 72 600 Td {} Tj ET Q EMC", pdf_str("Large 18pt heading")));
        d.finish()
    };
    "contrast-large-14pt-bold" => "large 14 pt bold text (FontWeight 700, #888888, ~3.54:1) on white passes WCAG 1.4.3 AA (3:1 threshold)", || {
        let mut d = basic();
        let desc = d.d.get_dictionary(d.font).unwrap().get(b"FontDescriptor").unwrap().as_reference().unwrap();
        d.d.get_dictionary_mut(desc).unwrap().set("FontWeight", 700);
        let p = d.elem(None, "P");
        let mcid = d.mcid(p, 0);
        d.draw(0, &format!("/P <</MCID {mcid}>> BDC q 0.533 0.533 0.533 rg BT /F1 14 Tf 72 600 Td {} Tj ET Q EMC", pdf_str("Bold 14pt heading")));
        d.finish()
    };
    "contrast-white-on-dark-fill" => "white 12 pt text over a dark navy filled rectangle (~17.5:1) passes WCAG 1.4.3 AA and 1.4.6 AAA", || {
        let mut d = basic();
        d.draw(0, "/Artifact BMC q 0.05 0.1 0.25 rg 64 585 260 36 re f Q EMC");
        let p = d.elem(None, "P");
        let mcid = d.mcid(p, 0);
        d.draw(0, &format!("/P <</MCID {mcid}>> BDC q 1 1 1 rg BT /F1 12 Tf 72 598 Td {} Tj ET Q EMC", pdf_str("White on dark navy")));
        d.finish()
    };
    "contrast-low-on-fill" => "dark gray 12 pt text over a dark gray filled rectangle (~1.25:1) fails WCAG 1.4.3 AA", || {
        let mut d = basic();
        d.draw(0, "/Artifact BMC q 0.1 0.1 0.1 rg 64 585 260 36 re f Q EMC");
        let p = d.elem(None, "P");
        let mcid = d.mcid(p, 0);
        d.draw(0, &format!("/P <</MCID {mcid}>> BDC q 0.2 0.2 0.2 rg BT /F1 12 Tf 72 598 Td {} Tj ET Q EMC", pdf_str("Dark on dark card")));
        d.finish()
    };
    "contrast-alpha-text" => "black 12 pt text with 0.25 fill opacity (rendered light gray ~1.84:1 on white) fails WCAG 1.4.3 AA", || {
        let mut d = basic();
        let gs = d.d.add_object(dictionary! { "Type" => "ExtGState", "ca" => 0.25 });
        d.resources[0].set("ExtGState", dictionary! { "GS1" => gs });
        let p = d.elem(None, "P");
        let mcid = d.mcid(p, 0);
        d.draw(0, &format!("/P <</MCID {mcid}>> BDC q /GS1 gs 0 0 0 rg BT /F1 12 Tf 72 600 Td {} Tj ET Q EMC", pdf_str("Translucent text")));
        d.finish()
    };
    "contrast-image-backdrop" => "white text over a dark image passes while white text over a light image fails WCAG 1.4.3 AA", || {
        let mut d = basic();
        let dark = d.image(0, 2, 2, [15, 25, 45]);
        let light = d.image(0, 2, 2, [235, 235, 235]);
        d.draw(0, &format!("/Artifact BMC q 240 0 0 36 64 585 cm /{dark} Do Q EMC"));
        d.draw(0, &format!("/Artifact BMC q 240 0 0 36 64 535 cm /{light} Do Q EMC"));
        let p1 = d.elem(None, "P");
        let m1 = d.mcid(p1, 0);
        d.draw(0, &format!("/P <</MCID {m1}>> BDC q 1 1 1 rg BT /F1 12 Tf 72 598 Td {} Tj ET Q EMC", pdf_str("Readable over dark")));
        let p2 = d.elem(None, "P");
        let m2 = d.mcid(p2, 0);
        d.draw(0, &format!("/P <</MCID {m2}>> BDC q 1 1 1 rg BT /F1 12 Tf 72 548 Td {} Tj ET Q EMC", pdf_str("Invisible over light")));
        d.finish()
    };
    "contrast-image-lost" => "text over an image that cannot be decoded gives text-contrast/not-checked, and none where an opaque box covers that image", || {
        let mut d = basic();
        let image = d.image(0, 2, 2, [15, 25, 45]);
        d.patches.push(Box::new(|doc| {
            let is_image = |o: &&mut Object| o.as_stream().is_ok_and(|s| s.dict.has(b"Width"));
            let image = doc.objects.values_mut().find(is_image).unwrap().as_stream_mut().unwrap();
            image.dict.set("Filter", "DCTDecode");
            image.set_content(b"no image".to_vec());
        }));
        d.draw(0, &format!("/Artifact BMC q 240 0 0 86 64 535 cm /{image} Do Q q 1 g 64 535 240 36 re f Q EMC"));
        d.para(None, 0, 598.0, "Over the image");
        d.para(None, 0, 548.0, "Over the box");
        d.finish()
    };
    "contrast-color-lost" => "text in a separation colour whose tint transform cannot be read gives text-contrast/not-checked, and none in the colour /None, which paints nothing", || {
        let mut d = basic();
        let space = |colorant: &str| vec![name("Separation"), name(colorant), name("DeviceRGB"), Object::Null];
        d.resources[0].set("ColorSpace", dictionary! { "Lost" => space("Spot"), "Nothing" => space("None") });
        for (y, space) in [(598, "Lost"), (548, "Nothing")] {
            let p = d.elem(None, "P");
            let mcid = d.mcid(p, 0);
            d.draw(0, &format!("/P <</MCID {mcid}>> BDC q /{space} cs 1 scn BT /F1 12 Tf 72 {y} Td {} Tj ET Q EMC", pdf_str(space)));
        }
        d.finish()
    };
    "contrast-color-space-array" => "light text in a colour space that is an array with only the name DeviceRGB (ISO 32000-1, 8.6.3) fails WCAG 1.4.3 AA", || {
        let mut d = basic();
        d.resources[0].set("ColorSpace", dictionary! { "CS0" => vec![name("DeviceRGB")] });
        let p = d.elem(None, "P");
        let mcid = d.mcid(p, 0);
        d.draw(0, &format!("/P <</MCID {mcid}>> BDC q /CS0 cs 0.8 0.8 0.8 scn BT /F1 12 Tf 72 598 Td {} Tj ET Q EMC", pdf_str("Light")));
        d.finish()
    };
    "contrast-calgray" => "text with the CalGray value 0.45 and /Gamma left out, 1, 1.8 and 2.2 (ISO 32000-1, 8.6.5.2) has the contrast ratios 2.10:1, 2.10:1, 3.65:1 and 4.73:1", || {
        let mut d = basic();
        let space = |gamma: Option<f32>| {
            let mut entries = dictionary! { "WhitePoint" => numbers(&[0.9505, 1., 1.089]) };
            if let Some(gamma) = gamma { entries.set("Gamma", gamma); }
            cie_space("CalGray", entries)
        };
        let lines = [None, Some(1.), Some(1.8), Some(2.2)].map(|gamma| (space(gamma), "0.45"));
        lines_in_spaces(&mut d, lines.into());
        d.finish()
    };
    "contrast-lab-white-point" => "text in Lab with the white points D50 and D65 (ISO 32000-1, 8.6.5.4); white text and a strong blue", || {
        let mut d = basic();
        let space = |white: &[f64]| cie_space("Lab", dictionary! { "WhitePoint" => numbers(white), "Range" => numbers(&[-128., 127., -128., 127.]) });
        let (d50, d65) = (space(&[0.9642, 1., 0.8249]), space(&[0.95047, 1., 1.08883]));
        let blue = "55.5 85 -95";
        lines_in_spaces(&mut d, vec![(d50.clone(), "100 0 0"), (d65.clone(), "100 0 0"), (d50, blue), (d65, blue)]);
        d.finish()
    };
    "contrast-indexed-lab" => "text in Indexed colours over Lab: the bytes of the palette stand for the /Range of a and b, by default -100 to 100 (ISO 32000-1, 8.6.6.3)", || {
        let mut d = basic();
        let space = |range: Option<&[f64]>| {
            let mut entries = dictionary! { "WhitePoint" => numbers(&[0.9642, 1., 0.8249]) };
            if let Some(range) = range { entries.set("Range", numbers(range)); }
            let palette = Object::string_literal(vec![255, 127, 127, 140, 224, 208]);
            Object::from(vec![name("Indexed"), cie_space("Lab", entries), 1.into(), palette])
        };
        lines_in_spaces(&mut d, vec![(space(None), "1"), (space(Some(&[-128., 127., -128., 127.])), "1"), (space(Some(&[0., 20., -20., 0.])), "1")]);
        d.finish()
    };
    "contrast-icc-gray" => "text with the value 0.45 in embedded ICC profiles for grey with the gamma 1, 1.8 and that of sRGB (ISO 32000-1, 8.6.5.5) has the contrast ratios 2.10:1, 3.65:1 and 4.76:1", || {
        let mut d = basic();
        let srgb = icc::formula(3, &[2.4, 1. / 1.055, 0.055 / 1.055, 1. / 12.92, 0.04045]);
        let lines = [icc::power(1.), icc::power(1.8), srgb].map(|curve| (icc_space(&mut d, 1, icc::gray(curve)), "0.45"));
        lines_in_spaces(&mut d, lines.into());
        d.finish()
    };
    "contrast-icc-rgb" => "text in an embedded ICC profile for RGB with a wide gamut (ISO 32000-1, 8.6.5.5): a red that would pass as sRGB, and white", || {
        let mut d = basic();
        let space = icc_space(&mut d, 3, icc::rgb(icc::power(2.2), icc::WIDE_GAMUT));
        lines_in_spaces(&mut d, vec![(space.clone(), "0.85 0.2 0.1"), (space, "1 1 1")]);
        d.finish()
    };
    "contrast-icc-cmyk" => "text in full cyan with the tables of three embedded ICC profiles for CMYK (lut8Type, lut16Type, lutAToBType)", || {
        let mut d = basic();
        let lines = [icc::ink_table_8(), icc::ink_table_16(), icc::ink_table_curves()].map(|table| (icc_space(&mut d, 4, icc::cmyk(table)), "1 0 0 0"));
        lines_in_spaces(&mut d, lines.into());
        d.finish()
    };
    "contrast-icc-damaged" => "text in embedded ICC profiles that cannot be used: cut off, and for another number of components. The space in /Alternate or the device space stands for them (ISO 32000-1, Table 66)", || {
        let mut d = basic();
        let mut cut = icc::gray(icc::power(1.));
        cut.truncate(140);
        let cut = icc_space(&mut d, 1, cut);
        let other = icc_space(&mut d, 3, icc::gray(icc::power(1.)));
        let linear = cie_space("CalGray", dictionary! { "WhitePoint" => numbers(&[0.9505, 1., 1.089]) });
        let alternate = Stream::new(dictionary! { "N" => 1, "Alternate" => linear }, Vec::new());
        let alternate = vec![name("ICCBased"), d.d.add_object(alternate).into()].into();
        lines_in_spaces(&mut d, vec![(cut, "0.6"), (other, "0.6 0.6 0.6"), (alternate, "0.45")]);
        d.finish()
    };
    "contrast-icc-image" => "white text on an image whose samples are 0.45 in an ICC profile for grey with the gamma 1", || {
        let mut d = basic();
        let space = icc_space(&mut d, 1, icc::gray(icc::power(1.)));
        let image = d.image(0, 1, 1, [0; 3]);
        let id = d.resources[0].get(b"XObject").unwrap().as_dict().unwrap().get(image.as_bytes()).unwrap().as_reference().unwrap();
        let stream = d.d.get_object_mut(id).unwrap().as_stream_mut().unwrap();
        stream.dict.set("ColorSpace", space);
        stream.set_content(vec![115]);
        d.draw(0, &format!("/Artifact BMC q 200 0 0 40 60 585 cm /{image} Do Q EMC"));
        let p = d.elem(None, "P");
        let mcid = d.mcid(p, 0);
        d.draw(0, &format!("/P <</MCID {mcid}>> BDC q 1 1 1 rg BT /F1 12 Tf 72 598 Td {} Tj ET Q EMC", pdf_str("Text")));
        d.finish()
    };
    "contrast-axial-gradient" => "black 12 pt text over a white-to-black axial shading fails WCAG 1.4.3 AA where the gradient turns dark", || {
        let mut d = basic();
        let func = dictionary! {
            "FunctionType" => 2,
            "Domain" => vec![0.into(), 1.into()],
            "C0" => vec![1.0.into(), 1.0.into(), 1.0.into()],
            "C1" => vec![0.0.into(), 0.0.into(), 0.0.into()],
            "N" => 1.0,
        };
        let sh = d.d.add_object(dictionary! {
            "ShadingType" => 2,
            "ColorSpace" => "DeviceRGB",
            "Coords" => vec![64.into(), 598.into(), 264.into(), 598.into()],
            "Function" => func,
            "Extend" => vec![true.into(), true.into()],
        });
        d.resources[0].set("Shading", dictionary! { "Sh1" => sh });
        d.draw(0, "/Artifact BMC q 64 585 200 36 re W n /Sh1 sh Q EMC");
        let p = d.elem(None, "P");
        let mcid = d.mcid(p, 0);
        d.draw(0, &format!("/P <</MCID {mcid}>> BDC q 0 0 0 rg BT /F1 12 Tf 72 598 Td {} Tj ET Q EMC", pdf_str("Across dark gradient")));
        d.finish()
    };
    "contrast-invisible-tr3-exempt" => "invisible 3 Tr and 0 ca light-gray text is skipped by contrast checking", || {
        let mut d = basic();
        let gs0 = d.d.add_object(dictionary! { "Type" => "ExtGState", "ca" => 0.0 });
        d.resources[0].set("ExtGState", dictionary! { "GS0" => gs0 });
        let p1 = d.elem(None, "P");
        let m1 = d.mcid(p1, 0);
        d.draw(0, &format!("/P <</MCID {m1}>> BDC q 0.9 0.9 0.9 rg BT /F1 12 Tf 3 Tr 72 600 Td {} Tj ET Q EMC", pdf_str("Hidden OCR Tr3")));
        let p2 = d.elem(None, "P");
        let m2 = d.mcid(p2, 0);
        d.draw(0, &format!("/P <</MCID {m2}>> BDC q /GS0 gs 0.9 0.9 0.9 rg BT /F1 12 Tf 72 575 Td {} Tj ET Q EMC", pdf_str("Hidden OCR ca0")));
        d.finish()
    };
    "contrast-text-clip" => "text in render mode 7, which only clips, takes the colour of what is painted through it (ISO 32000-1, 9.3.6): a grey box (2.85:1), a light gradient, a black box and nothing", text_contrast::clip_text;
    "contrast-text-outlined" => "text with a fill and a stroke (ISO 32000-1, Table 106): a transparent fill with a light stroke fails WCAG 1.4.3 AA at 1.61:1, a light fill with a black stroke passes", text_contrast::outlined_text;
    "contrast-text-clip-beside" => "black text on white paper, in the area of a black box that only shows through letters beside the text", text_contrast::beside_clip;
    "contrast-bold-stroke" => "14 pt text at 3.55:1 that is bold because of a stroke in the colour of its fill passes WCAG 1.4.3 AA; with a hairline or a stroke in another colour it is not bold", text_contrast::bold_by_stroke;
    "contrast-bold-font" => "14 pt text at 3.55:1 in fonts with the weight 600 or a condensed width fails WCAG 1.4.3 AA; in bold fonts it passes", text_contrast::bold_by_font;
    "contrast-artifact" => "a light footer and another light artifact are pointed out, a watermark and a background are not", text_contrast::artifacts;
    "contrast-covered-under-rect-clip" => "light artifact and paragraph text covered by a later opaque rectangle inside an axis-aligned rectangular clip are ignored, while uncovered light text under the same clip is still reported", text_contrast::covered_under_rect_clip;
    "contrast-lines" => "light text that is painted letter by letter: a line in one colour is one place, and so is each part of a line in another colour, on the other side of a word that can be read, or in another column", text_contrast::lines_in_pieces;
    "contrast-background-lost" => "black text on boxes whose colour, shading or pattern cannot be read gives text-contrast/not-checked; it does not where white paint covers the box or nothing is painted", text_contrast::lost_backgrounds;
    "contrast-stencil" => "white text on image masks (ISO 32000-1, 8.9.6.2): on a black one it passes, on one that is painted with a light gradient it fails WCAG 1.4.3 AA at 1.61:1", text_contrast::stencils;
    "contrast-mesh" => "black text on the same gradient as an axial shading and as meshes of the types 4 to 7 (ISO 32000-1, 8.7.4.5), which gives 1.31:1 for all of them, and on the background of a shading pattern beside its mesh, 1.66:1", text_contrast::meshes;
    "contrast-white-on-white" => "white text on white from DeviceCMYK and from an ICC profile, as the colour of the text, a box, an image, a shading or a pattern, fails WCAG 1.4.3 AA at 1:1; it passes on black that a soft mask in CMYK shows", text_contrast::white_on_white;
    "contrast-cmyk-jpeg" => "white text on a light colour in DeviceCMYK and in a CMYK profile fails WCAG 1.4.3 AA with the same ratio on a box and on JPEG images, whether their samples are CMYK or YCCK and whether /Decode turns them around (ISO 32000-1, 7.4.8 and 8.9.5.2)", text_contrast::cmyk_jpegs;
    "contrast-mask-backdrop" => "black text on dark boxes behind soft masks with a CMYK group (ISO 32000-1, Table 144): the backdrop colour is black by default and hides the box, a white one shows it", text_contrast::mask_backdrops;
    "contrast-appearance" => "the text that form fields and a FreeText annotation show (ISO 32000-1, 12.5.5) is part of the page: light text fails WCAG 1.4.3 AA at 1.41:1, also in a turned form, and black text on the dark box of an earlier annotation too", appearances::readable_or_not;
    "contrast-appearance-not-shown" => "light text in appearances that are hidden, of another state, without a size or on a layer that is off, and the mark of a check box, are not measured", appearances::not_shown;
    "contrast-appearance-damaged" => "a form field whose appearance cannot be decoded gives text-contrast/not-checked", appearances::damaged;
    "font-in-appearance" => "a text field, the mark of a check box that is off, and a stamp have text in Helvetica, ZapfDingbats and Courier, which are not embedded (ISO 14289-1, 7.21.4.1)", appearances::other_fonts;
    "font-dingbats" => "check marks in ZapfDingbats: without /ToUnicode, on the page and in a field, in the code of the font and with a name in /Differences; and with /ToUnicode, with an /ActualText, and a space (ISO 14289-1, 7.21.7)", appearances::dingbats;
    "font-in-appearance-not-shown" => "fonts that are not embedded in the appearances of a hidden field and of a hidden check box, which are not used for rendering", appearances::other_fonts_not_shown;
    "field-outline-faint" => "form fields that can only be recognised by a light border, a light background or a light line (WCAG 2.2, 1.4.11)", appearances::faint_fields;
    "field-outline-other" => "form fields with a dark border, line or background, with a box, a dark area or a line from the page, with a text, that cannot be changed, a button, a check box that is on, and a field without a look", appearances::recognisable_fields;
    "field-outline-lost" => "of three form fields, one on an image that cannot be decoded has no look of its own, one has a light border, and one has a background in a colour that cannot be read, which gives field-outline/not-checked (WCAG 2.2, 1.4.11)", appearances::lost_fields;
    "meta-pdfua-wrong-prefix" => "XMP metadata declaring pdfua:part with wrong XML prefix pdfuaia instead of pdfuaid (ISO 14289-1, Clause 5)", || {
        let mut d = basic();
        let x = super::builder::xmp(Some("ADA fixture"), Some(1))
            .replace("xmlns:pdfuaid=", "xmlns:pdfuaia=")
            .replace("<pdfuaid:part>", "<pdfuaia:part>")
            .replace("</pdfuaid:part>", "</pdfuaia:part>");
        d.meta.xmp_raw = Some(Some(x));
        d.finish()
    };
    "struct-circular-rolemap" => "RoleMap containing a circular mapping CustomA -> CustomB -> CustomA (ISO 14289-1, 7.1)", || {
        let mut d = basic();
        d.role_map.set("CustomA", name("CustomB"));
        d.role_map.set("CustomB", name("CustomA"));
        d.finish()
    };
    "struct-note-duplicate-id" => "two Note structure elements sharing the same /ID entry (ISO 14289-1, 7.9)", || {
        let mut d = basic();
        let n1 = d.elem(None, "Note");
        d.set(n1, "ID", text_string("dup-note"));
        d.text(n1, 0, 72.0, 140.0, 10.0, "1 First note.");
        let n2 = d.elem(None, "Note");
        d.set(n2, "ID", text_string("dup-note"));
        d.text(n2, 0, 72.0, 120.0, 10.0, "2 Second note.");
        d.finish()
    };
    "doc-oc-configs-missing-name" => "OCProperties with non-default /Configs where /D omits /Name (ISO 14289-1, 7.10)", || {
        let mut d = basic();
        let ocg = d.d.add_object(dictionary! { "Type" => "OCG", "Name" => text_string("Layer") });
        let alt = dictionary! { "Name" => text_string("Print"), "Order" => vec![ocg.into()] };
        d.catalog_extra.set("OCProperties", dictionary! {
            "OCGs" => vec![ocg.into()],
            "D" => dictionary! { "Order" => vec![ocg.into()] },
            "Configs" => vec![Object::Dictionary(alt)],
        });
        d.finish()
    };
    "xobject-reference-ref" => "Form XObject carrying a /Ref external document reference dictionary (ISO 14289-1, 7.20)", || {
        let mut d = basic();
        let form = d.d.add_object(lopdf::Stream::new(dictionary! {
            "Type" => "XObject",
            "Subtype" => "Form",
            "BBox" => rect([0.0, 0.0, 100.0, 100.0]),
            "Ref" => dictionary! { "F" => text_string("external.pdf"), "Page" => 0 },
        }, Vec::new()));
        d.resources[0].set("XObject", dictionary! { "FmRef" => form });
        d.draw(0, "/Artifact BMC /FmRef Do EMC");
        d.finish()
    };
    "text-bdc-expansion-no-lang" => "Span marked-content sequence with /E expansion text and no document or inherited /Lang (ISO 14289-1, 7.2)", || {
        let mut d = basic();
        d.meta.lang = None;
        let p = d.elem(None, "P");
        let mcid = d.mcid(p, 0);
        d.draw(0, &format!("/P <</MCID {mcid}>> BDC /Span <</E (World Wide Web)>> BDC BT /F1 12 Tf 72 600 Td (WWW) Tj ET EMC EMC"));
        d.finish()
    };
    "text-type0-cmap-mismatch" => "Type 0 font with embedded CMap stream whose /WMode and /CIDSystemInfo conflict with its descendant CIDFont (ISO 14289-1, 7.21.3)", || {
        let mut d = basic();
        let f = d.type0_font(Some(name("Identity")));
        d.add_font(0, "C1", f);
        let cmap_csi = dictionary! {
            "Registry" => text_string("CustomReg"),
            "Ordering" => text_string("CustomOrd"),
            "Supplement" => 2,
        };
        let program = concat!(
            "/CIDInit /ProcSet findresource begin 12 dict begin begincmap\n",
            "/CIDSystemInfo << /Registry (CustomReg) /Ordering (CustomOrd) /Supplement 2 >> def\n",
            "/CMapName /Custom-H def /CMapType 1 def /WMode 0 def\n",
            "1 begincodespacerange <0000> <FFFF> endcodespacerange\n",
            "1 begincidrange <0000> <FFFF> 0 endcidrange\n",
            "endcmap CMapName currentdict /CMap defineresource pop end end"
        );
        let cmap = d.d.add_object(lopdf::Stream::new(dictionary! {
            "Type" => "CMap",
            "CMapName" => "Custom-H",
            "CIDSystemInfo" => cmap_csi,
            "WMode" => 1,
        }, program.as_bytes().to_vec()));
        d.d.get_dictionary_mut(f).unwrap().set("Encoding", cmap);
        let p = d.elem(None, "P");
        d.text_in(p, 0, "C1", 72.0, 620.0, 12.0, &cid_hex("CID"));
        d.finish()
    };
    "doc-dynamic-xfa-needs-rendering" => "Catalog with /AcroForm /XFA and /NeedsRendering true indicating a dynamic XFA form (ISO 14289-1, 7.15)", || {
        let mut d = basic();
        let xfa = d.d.add_object(lopdf::Stream::new(
            dictionary! {},
            b"<xdp:xdp xmlns:xdp=\"http://ns.adobe.com/xdp/\"/>".to_vec(),
        ));
        let acro = d.d.add_object(dictionary! {
            "Fields" => Vec::<Object>::new(),
            "XFA" => Object::Reference(xfa),
        });
        d.catalog_extra.set("AcroForm", Object::Reference(acro));
        d.catalog_extra.set("NeedsRendering", true);
        d.finish()
    };
    "font-nonsymbolic-tt-non-agl" => "non-symbolic TrueType font whose /Encoding /Differences contains non-AGL glyph names /.notdef and /g5167 (ISO 14289-1, 7.21.6)", || {
        let mut d = basic();
        d.d.get_dictionary_mut(d.font).unwrap().set(
            "Encoding",
            dictionary! {
                "Type" => "Encoding",
                "BaseEncoding" => "WinAnsiEncoding",
                "Differences" => vec![128.into(), name(".notdef"), name("g5167")],
            },
        );
        d.finish()
    };
    "annot-missing-rect-preserves-page-text" => "page with untagged text and an Ink annotation lacking /Rect must still walk and validate page text (ISO 32000-1, 12.5.2)", || {
        let mut d = basic();
        d.meta.lang = None;
        d.draw(0, "BT /F1 12 Tf 72 600 Td (Untagged beside broken annot) Tj ET");
        let annot = d.d.add_object(dictionary! {
            "Type" => "Annot",
            "Subtype" => "Ink",
        });
        d.annots[0].push(annot.into());
        d.finish()
    };
    "font-type0-unembedded-non-table118-cmap" => "Type 0 font using an unembedded non-Table-118 CMap name /CustomNonStandardCMap (ISO 14289-1, 7.21.3.3)", || {
        let mut d = basic();
        let f = d.type0_font(Some(name("Identity")));
        d.add_font(0, "C1", f);
        d.d.get_dictionary_mut(f).unwrap().set("Encoding", name("CustomNonStandardCMap"));
        let p = d.elem(None, "P");
        d.text_in(p, 0, "C1", 72.0, 620.0, 12.0, &cid_hex("CID"));
        d.finish()
    };
    "struct-standard-remapped-to-unmapped" => "RoleMap remapping standard type /Document to unmapped non-standard target /Book (ISO 14289-1, 7.1)", || {
        let mut d = basic();
        d.role_map.set("Document", name("Book"));
        d.finish()
    };
    "font-direct-inline-not-embedded" => "unembedded Type 1 font stored directly inline in page /Resources /Font dictionary (ISO 32000-1, Table 33 & 9.6; ISO 14289-1, 7.21.4.1)", || {
        let mut d = basic();
        let inline_font = Object::Dictionary(dictionary! {
            "Type" => "Font",
            "Subtype" => "Type1",
            "BaseFont" => "Helvetica",
        });
        d.resources[0]
            .get_mut(b"Font")
            .unwrap()
            .as_dict_mut()
            .unwrap()
            .set("F2", inline_font);
        let p = d.elem(None, "P");
        d.text_in(p, 0, "F2", 72.0, 620.0, 12.0, "(Inline font)");
        d.finish()
    };
    "inline-image-nul-padding-before-ei" => "uncompressed 1x1 1-bit inline image mask followed by ISO 32000-1 Table 1 NUL white-space padding before EI (ISO 32000-1, 7.2.2 & 8.9.7)", || {
        let mut d = basic();
        let p = d.elem(None, "P");
        d.text_in(p, 0, "F1", 72.0, 620.0, 12.0, "(Text beside padded inline image)");
        d.contents[0].extend_from_slice(
            b"\n/Artifact BMC q 180 0 0 1 10 580 cm BI /IM true /W 1 /H 1 /BPC 1 ID \x00\x00\x00\x00\nEI Q EMC",
        );
        d.finish()
    };
    "font-type0-usecmap-custom-stream" => "Type 0 font with embedded CMap whose /UseCMap references another custom CMap stream instead of an ISO 32000-1 Table 118 predefined CMap (ISO 14289-1, 7.21.3.3)", || {
        let mut d = basic();
        let f = d.type0_font(Some(name("Identity")));
        d.add_font(0, "C1", f);
        let csi = dictionary! {
            "Registry" => text_string("Adobe"),
            "Ordering" => text_string("Identity"),
            "Supplement" => 0,
        };
        let program = concat!(
            "/CIDInit /ProcSet findresource begin 12 dict begin begincmap\n",
            "/CIDSystemInfo << /Registry (Adobe) /Ordering (Identity) /Supplement 0 >> def\n",
            "/CMapName /CustomBase-H def /CMapType 1 def /WMode 0 def\n",
            "1 begincodespacerange <0000> <FFFF> endcodespacerange\n",
            "1 begincidrange <0000> <FFFF> 0 endcidrange\n",
            "endcmap CMapName currentdict /CMap defineresource pop end end"
        );
        let base_cmap = d.d.add_object(lopdf::Stream::new(dictionary! {
            "Type" => "CMap",
            "CMapName" => "CustomBase-H",
            "CIDSystemInfo" => csi.clone(),
            "WMode" => 0,
        }, program.as_bytes().to_vec()));
        let derived_cmap = d.d.add_object(lopdf::Stream::new(dictionary! {
            "Type" => "CMap",
            "CMapName" => "CustomDerived-H",
            "CIDSystemInfo" => csi,
            "UseCMap" => base_cmap,
            "WMode" => 0,
        }, program.as_bytes().to_vec()));
        d.d.get_dictionary_mut(f).unwrap().set("Encoding", derived_cmap);
        let p = d.elem(None, "P");
        d.text_in(p, 0, "C1", 72.0, 620.0, 12.0, &cid_hex("CID"));
        d.finish()
    };
    "font-type0-usecmap-predefined-valid" => "Type 0 font with embedded CMap whose /UseCMap references ISO 32000-1 Table 118 predefined CMap /H (ISO 14289-1, 7.21.3.3)", || {
        let mut d = basic();
        let f = d.type0_font(Some(name("Identity")));
        d.add_font(0, "C1", f);
        let csi = dictionary! {
            "Registry" => text_string("Adobe"),
            "Ordering" => text_string("Identity"),
            "Supplement" => 0,
        };
        let program = concat!(
            "/CIDInit /ProcSet findresource begin 12 dict begin begincmap\n",
            "/CIDSystemInfo << /Registry (Adobe) /Ordering (Identity) /Supplement 0 >> def\n",
            "/CMapName /CustomPredefinedRef-H def /CMapType 1 def /WMode 0 def\n",
            "1 begincodespacerange <0000> <FFFF> endcodespacerange\n",
            "1 begincidrange <0000> <FFFF> 0 endcidrange\n",
            "endcmap CMapName currentdict /CMap defineresource pop end end"
        );
        let cmap = d.d.add_object(lopdf::Stream::new(dictionary! {
            "Type" => "CMap",
            "CMapName" => "CustomPredefinedRef-H",
            "CIDSystemInfo" => csi,
            "UseCMap" => name("H"),
            "WMode" => 0,
        }, program.as_bytes().to_vec()));
        d.d.get_dictionary_mut(f).unwrap().set("Encoding", cmap);
        let p = d.elem(None, "P");
        d.text_in(p, 0, "C1", 72.0, 620.0, 12.0, &cid_hex("CID"));
        d.finish()
    };
    "struct-rolemap-chain-unmapped" => "RoleMap chain /CustomOuter -> /CustomInner -> /NotStandard with used elements verifies doc-level finding only on dangling entry and element-level on both (ISO 14289-1, 7.1)", || {
        let mut d = basic();
        d.role_map.set("CustomOuter", name("CustomInner"));
        d.role_map.set("CustomInner", name("NotStandard"));
        let outer = d.elem(None, "CustomOuter");
        d.text_in(outer, 0, "F1", 72.0, 620.0, 12.0, "(Outer)");
        let inner = d.elem(None, "CustomInner");
        d.text_in(inner, 0, "F1", 72.0, 600.0, 12.0, "(Inner)");
        d.finish()
    };
    "meta-pdfuaid-dual-prefix-wrong" => "XMP declares both pdfuaid and pdfuadd for the PDF/UA namespace URI but writes pdfuadd:part instead of pdfuaid:part (ISO 14289-1, Clause 5)", || {
        let mut d = basic();
        d.meta.xmp_raw = Some(Some(concat!(
            "<?xpacket begin=\"\u{FEFF}\" id=\"W5M0MpCehiHzreSzNTczkc9d\"?>",
            "<x:xmpmeta xmlns:x=\"adobe:ns:meta/\">",
            "<rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\">",
            "<rdf:Description rdf:about=\"\"",
            " xmlns:dc=\"http://purl.org/dc/elements/1.1/\"",
            " xmlns:pdfuaid=\"http://www.aiim.org/pdfua/ns/id/\"",
            " xmlns:pdfuadd=\"http://www.aiim.org/pdfua/ns/id/\"",
            " pdfuadd:part=\"1\">",
            "<dc:title><rdf:Alt><rdf:li xml:lang=\"x-default\">Dual Prefix XMP</rdf:li></rdf:Alt></dc:title>",
            "</rdf:Description></rdf:RDF></x:xmpmeta><?xpacket end=\"w\"?>",
        ).to_string()));
        d.finish()
    };
    "text-pdf20-standard14-firstchar-widths" => "PDF 2.0 Standard-14 Type 1 font (/Helvetica) with explicit /FirstChar 33, /Widths, and /FontDescriptor /MissingWidth 278 must honor FirstChar and MissingWidth (ISO 32000-1, Table 111)", || {
        let mut d = basic();
        let widths: Vec<Object> = (33..=126)
            .map(|c| {
                let w = match c {
                    b'A' => 667,
                    b'B' => 667,
                    _ => 500,
                };
                Object::Integer(w)
            })
            .collect();
        let desc = d.d.add_object(dictionary! {
            "Type" => "FontDescriptor",
            "FontName" => "Helvetica",
            "Flags" => 32,
            "FontBBox" => rect([-166.0, -225.0, 1000.0, 931.0]),
            "ItalicAngle" => 0,
            "Ascent" => 718,
            "Descent" => -207,
            "CapHeight" => 718,
            "StemV" => 88,
            "MissingWidth" => 278,
        });
        let font = d.d.add_object(dictionary! {
            "Type" => "Font",
            "Subtype" => "Type1",
            "BaseFont" => "Helvetica",
            "FirstChar" => 33,
            "LastChar" => 126,
            "Widths" => widths,
            "FontDescriptor" => desc,
        });
        d.add_font(0, "F2", font);
        let p = d.elem(None, "P");
        d.text_in(p, 0, "F2", 100.0, 600.0, 20.0, "(A B)");
        d.finish()
    };
    "text-type0-truncated-trailing-byte" => "Type 0 Identity-H font with /ToUnicode stream painting a 1-byte string shorter than its 2-byte codespace range produces no unmapped character false positive (ISO 32000-1, 9.7.6.2)", || {
        let mut d = basic();
        let f = d.type0_font(Some(name("Identity")));
        d.add_font(0, "C1", f);
        let p = d.elem(None, "P");
        d.text_in(p, 0, "C1", 72.0, 620.0, 12.0, &cid_hex("OK"));
        d.text_in(p, 0, "C1", 72.0, 600.0, 12.0, "(#)");
        d.finish()
    };
    "doc-outlines-cycle" => "Catalog /Outlines containing a cyclic /Next loop between two outline items reports file-syntax/unreadable (ISO 32000-1, 12.3.3)", || {
        let mut d = basic();
        d.meta.outline = None;
        let outlines = d.d.new_object_id();
        let item_a = d.d.new_object_id();
        let item_b = d.d.new_object_id();
        d.d.objects.insert(outlines, Object::Dictionary(dictionary! {
            "Type" => "Outlines",
            "First" => item_a,
            "Last" => item_b,
            "Count" => 2,
        }));
        d.d.objects.insert(item_a, Object::Dictionary(dictionary! {
            "Title" => text_string("First"),
            "Parent" => outlines,
            "Next" => item_b,
        }));
        d.d.objects.insert(item_b, Object::Dictionary(dictionary! {
            "Title" => text_string("Second"),
            "Parent" => outlines,
            "Prev" => item_a,
            "Next" => item_a,
        }));
        d.catalog_extra.set("Outlines", outlines);
        d.finish()
    };
    "meta-lang-unknown-primary-2letter" => "Catalog /Lang set to an unassigned two-letter subtag (JP) reports unknown primary language subtag (ISO 14289-1, 7.2 / BCP 47)", || {
        let mut d = basic();
        d.meta.lang = Some("JP".into());
        d.finish()
    };
    "struct-rolemap-invalid-utf8" => "RoleMap mapping a custom structure type to a PDF Name containing invalid UTF-8 bytes reports unmapped structure type on both RoleMap and element (ISO 32000-1, 7.3.5 / ISO 14289-1, 7.1)", || {
        let mut d = basic();
        d.role_map.set("PDFDocument", Object::Name(b"Document\xc2".to_vec()));
        let custom = d.elem(None, "PDFDocument");
        d.text_in(custom, 0, "F1", 72.0, 620.0, 12.0, "(Hello)");
        d.finish()
    };
    "doc-struct-tree-root-null" => "Catalog /StructTreeRoot set to null is treated as omitted rather than aborting page content walking (ISO 32000-1, 7.3.9)", || {
        let mut d = Doc::new();
        d.tagged = false;
        d.meta.marked = Some(false);
        d.catalog_extra.set("StructTreeRoot", Object::Null);
        d.contents[0].extend_from_slice(
            b"q 0 0 0 rg 72 600 100 20 re f Q\nBT /F1 12 Tf 72 650 Td (Untagged) Tj ET\n",
        );
        d.finish()
    };
    "parse-stream-space-before-endstream" => "Page content stream with a horizontal space between payload bytes and endstream is recovered leniently without dropping page content (ISO 32000-1, 7.3.8.1)", || {
        let stream_data = b"q 0 0 0 rg 72 600 100 20 re f Q";
        let header = "%PDF-1.7\n";
        let o1 = "1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj\n";
        let o2 = "2 0 obj\n<< /Type /Pages /Kids [3 0 R] /Count 1 >>\nendobj\n";
        let o3 = "3 0 obj\n<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Contents 4 0 R >>\nendobj\n";
        let o4 = format!(
            "4 0 obj\n<< /Length {} >>\nstream\n{} endstream\nendobj\n",
            stream_data.len(),
            std::str::from_utf8(stream_data).unwrap()
        );
        let p1 = header.len();
        let p2 = p1 + o1.len();
        let p3 = p2 + o2.len();
        let p4 = p3 + o3.len();
        let body = format!("{header}{o1}{o2}{o3}{o4}");
        let xref = body.len();
        format!(
            "{body}xref\n0 5\n0000000000 65535 f \n{p1:010} 00000 n \n{p2:010} 00000 n \n{p3:010} 00000 n \n{p4:010} 00000 n \ntrailer\n<< /Size 5 /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n"
        )
        .into_bytes()
    };
    "parse-xref-misnumbered-header" => "Cross-reference entry whose indirect object header mis-declares the catalog object number does not overwrite the catalog (ISO 32000-1, 7.5.4)", || {
        let stream_data = b"q 0 0 0 rg 72 600 100 20 re f Q";
        let header = "%PDF-1.7\n";
        let o1 = "1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj\n";
        let o2 = "2 0 obj\n<< /Type /Pages /Kids [3 0 R] /Count 1 >>\nendobj\n";
        let o3 = "3 0 obj\n<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Contents 4 0 R >>\nendobj\n";
        let o4 = format!(
            "4 0 obj\n<< /Length {} >>\nstream\n{}\nendstream\nendobj\n",
            stream_data.len(),
            std::str::from_utf8(stream_data).unwrap()
        );
        // Xref entry 5 mistakenly carries header "1 0 obj"; must not overwrite catalog 1 0 obj.
        let o5 = "1 0 obj\n42\nendobj\n";
        let p1 = header.len();
        let p2 = p1 + o1.len();
        let p3 = p2 + o2.len();
        let p4 = p3 + o3.len();
        let p5 = p4 + o4.len();
        let body = format!("{header}{o1}{o2}{o3}{o4}{o5}");
        let xref = body.len();
        format!(
            "{body}xref\n0 6\n0000000000 65535 f \n{p1:010} 00000 n \n{p2:010} 00000 n \n{p3:010} 00000 n \n{p4:010} 00000 n \n{p5:010} 00000 n \ntrailer\n<< /Size 6 /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n"
        )
        .into_bytes()
    };
    "parse-empty-indirect-object" => "Empty indirect object (n g obj endobj) is parsed leniently as null rather than dropped (ISO 32000-1, 7.3.10)", || {
        let stream_data = b"q 0 0 0 rg 72 600 100 20 re f Q";
        let header = "%PDF-1.7\n";
        let o1 = "1 0 obj\n<< /Type /Catalog /Pages 2 0 R /Extra 5 0 R >>\nendobj\n";
        let o2 = "2 0 obj\n<< /Type /Pages /Kids [3 0 R] /Count 1 >>\nendobj\n";
        let o3 = "3 0 obj\n<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Contents 4 0 R >>\nendobj\n";
        let o4 = format!(
            "4 0 obj\n<< /Length {} >>\nstream\n{}\nendstream\nendobj\n",
            stream_data.len(),
            std::str::from_utf8(stream_data).unwrap()
        );
        let o5 = "5 0 obj\nendobj\n";
        let p1 = header.len();
        let p2 = p1 + o1.len();
        let p3 = p2 + o2.len();
        let p4 = p3 + o3.len();
        let p5 = p4 + o4.len();
        let body = format!("{header}{o1}{o2}{o3}{o4}{o5}");
        let xref = body.len();
        format!(
            "{body}xref\n0 6\n0000000000 65535 f \n{p1:010} 00000 n \n{p2:010} 00000 n \n{p3:010} 00000 n \n{p4:010} 00000 n \n{p5:010} 00000 n \ntrailer\n<< /Size 6 /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n"
        )
        .into_bytes()
    };
    "parse-xref-stray-misnumbered-header" => "Cross-reference entry whose header carries an out-of-xref object number resolves under its xref entry number (ISO 32000-1, 7.5.4)", || {
        let stream_data = b"q 0 0 0 rg 72 600 100 20 re f Q";
        let header = "%PDF-1.7\n";
        let o1 = "1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj\n";
        let o2 = "2 0 obj\n<< /Type /Pages /Kids [3 0 R] /Count 1 >>\nendobj\n";
        let o3 = "3 0 obj\n<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Contents 4 0 R >>\nendobj\n";
        let o4 = format!(
            "9 0 obj\n<< /Length {} >>\nstream\n{}\nendstream\nendobj\n",
            stream_data.len(),
            std::str::from_utf8(stream_data).unwrap()
        );
        let p1 = header.len();
        let p2 = p1 + o1.len();
        let p3 = p2 + o2.len();
        let p4 = p3 + o3.len();
        let body = format!("{header}{o1}{o2}{o3}{o4}");
        let xref = body.len();
        format!(
            "{body}xref\n0 5\n0000000000 65535 f \n{p1:010} 00000 n \n{p2:010} 00000 n \n{p3:010} 00000 n \n{p4:010} 00000 n \ntrailer\n<< /Size 5 /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n"
        )
        .into_bytes()
    };
    "parse-xref-shifted-by-one" => "Shifted cross-reference table numbered from 1 preserves every object's declared header ID without losing pages (ISO 32000-1, 7.5.4)", || {
        let stream_data = b"q 0 0 0 rg 72 600 100 20 re f Q";
        let header = "%PDF-1.7\n";
        let o1 = "1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj\n";
        let o2 = "2 0 obj\n<< /Type /Pages /Kids [3 0 R] /Count 1 >>\nendobj\n";
        let o3 = "3 0 obj\n<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Contents 4 0 R >>\nendobj\n";
        let o4 = format!(
            "4 0 obj\n<< /Length {} >>\nstream\n{}\nendstream\nendobj\n",
            stream_data.len(),
            std::str::from_utf8(stream_data).unwrap()
        );
        let p1 = header.len();
        let p2 = p1 + o1.len();
        let p3 = p2 + o2.len();
        let p4 = p3 + o3.len();
        let body = format!("{header}{o1}{o2}{o3}{o4}");
        let xref = body.len();
        format!(
            "{body}xref\n1 5\n0000000000 65535 f \n{p1:010} 00000 n \n{p2:010} 00000 n \n{p3:010} 00000 n \n{p4:010} 00000 n \ntrailer\n<< /Size 6 /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n"
        )
        .into_bytes()
    };
    "parse-page-contents-non-stream" => "Page /Contents array containing a non-stream dictionary alongside streams and a missing reference reports InvalidContentStream (ISO 32000-1, Table 30)", || {
        let stream_data = b"q 0 0 0 rg 72 600 100 20 re f Q";
        let header = "%PDF-1.7\n";
        let o1 = "1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj\n";
        let o2 = "2 0 obj\n<< /Type /Pages /Kids [3 0 R] /Count 1 >>\nendobj\n";
        let o3 = "3 0 obj\n<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Contents [4 0 R 99 0 R null 5 0 R] >>\nendobj\n";
        let o4 = format!(
            "4 0 obj\n<< /Length {} >>\nstream\n{}\nendstream\nendobj\n",
            stream_data.len(),
            std::str::from_utf8(stream_data).unwrap()
        );
        let o5 = "5 0 obj\n<< /Type /Annot >>\nendobj\n";
        let p1 = header.len();
        let p2 = p1 + o1.len();
        let p3 = p2 + o2.len();
        let p4 = p3 + o3.len();
        let p5 = p4 + o4.len();
        let body = format!("{header}{o1}{o2}{o3}{o4}{o5}");
        let xref = body.len();
        format!(
            "{body}xref\n0 6\n0000000000 65535 f \n{p1:010} 00000 n \n{p2:010} 00000 n \n{p3:010} 00000 n \n{p4:010} 00000 n \n{p5:010} 00000 n \ntrailer\n<< /Size 6 /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n"
        )
        .into_bytes()
    };
    "parse-stream-indirect-filter" => "FlateDecode page content stream referencing /Filter via an indirect array resolves cleanly and decodes page content (ISO 32000-1, 7.3.10 and Table 5)", || {
        use flate2::write::ZlibEncoder;
        use flate2::Compression;
        use std::io::Write;
        let plain = b"q 0 0 0 rg 72 600 100 20 re f Q";
        let mut enc = ZlibEncoder::new(Vec::new(), Compression::default());
        enc.write_all(plain).unwrap();
        let compressed = enc.finish().unwrap();
        let mut buf: Vec<u8> = Vec::new();
        buf.extend_from_slice(b"%PDF-1.7\n");
        let p1 = buf.len();
        buf.extend_from_slice(b"1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj\n");
        let p2 = buf.len();
        buf.extend_from_slice(b"2 0 obj\n<< /Type /Pages /Kids [3 0 R] /Count 1 >>\nendobj\n");
        let p3 = buf.len();
        buf.extend_from_slice(b"3 0 obj\n<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Contents 4 0 R >>\nendobj\n");
        let p4 = buf.len();
        buf.extend_from_slice(
            format!(
                "4 0 obj\n<< /Filter 5 0 R /Length {} >>\nstream\n",
                compressed.len()
            )
            .as_bytes(),
        );
        buf.extend_from_slice(&compressed);
        buf.extend_from_slice(b"\nendstream\nendobj\n");
        let p5 = buf.len();
        buf.extend_from_slice(b"5 0 obj\n[/FlateDecode]\nendobj\n");
        let xref = buf.len();
        buf.extend_from_slice(
            format!(
                "xref\n0 6\n0000000000 65535 f \n{p1:010} 00000 n \n{p2:010} 00000 n \n{p3:010} 00000 n \n{p4:010} 00000 n \n{p5:010} 00000 n \ntrailer\n<< /Size 6 /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n"
            )
            .as_bytes(),
        );
        buf
    };
    "text-extgstate-font" => "ExtGState /Font [font_ref size] overrides active font and font size when applied by gs (ISO 32000-1, Table 58)", || {
        let mut d = Doc::new();
        d.tagged = false;
        d.meta.marked = Some(false);
        let f1 = d.font;
        let gs = d.d.add_object(dictionary! {
            "Type" => "ExtGState",
            "Font" => vec![Object::Reference(f1), Object::Integer(2000)],
        });
        d.resources[0].set("ExtGState", dictionary! { "GS0" => gs });
        d.contents[0].extend_from_slice(
            b"0.01 0 0 0.01 72 600 cm\nBT /F1 12 Tf /GS0 gs (Hello) Tj ET\n",
        );
        d.finish()
    };
    "struct-missing-parent-tree" => "Tagged document whose StructTreeRoot omits /ParentTree while structure elements contain MCIDs reports parent-tree/absent (ISO 32000-1, Table 322)", || {
        let mut d = basic();
        let root_id = d.root;
        d.patches.push(Box::new(move |doc| {
            if let Ok(root) = doc.get_object_mut(root_id).and_then(Object::as_dict_mut) {
                root.remove(b"ParentTree");
            }
        }));
        d.finish()
    };
    "content-tj-invalid-element" => "TJ array containing a non-string/non-number element reports InvalidContentStream while continuing to walk valid text runs (ISO 32000-1, Table 109)", || {
        let mut d = Doc::new();
        d.tagged = false;
        d.meta.marked = Some(false);
        d.contents[0].extend_from_slice(
            b"BT /F1 12 Tf 72 650 Td [/BadName (Hello)] TJ ET\n",
        );
        d.finish()
    };
    "xobject-shared-resources-dag" => "Multiple Form XObjects sharing a single /Resources dictionary with their page terminate in linear time without exponential traversal blowup (ISO 32000-1, 8.10)", || {
        let mut d = Doc::new();
        d.tagged = false;
        d.meta.marked = Some(false);
        let shared_res = d.d.new_object_id();
        let mut xobjects = lopdf::Dictionary::new();
        for i in 0..12 {
            let form_id = d.d.add_object(lopdf::Stream::new(
                dictionary! {
                    "Type" => "XObject",
                    "Subtype" => "Form",
                    "BBox" => vec![0.into(), 0.into(), 20.into(), 20.into()],
                    "Resources" => Object::Reference(shared_res),
                },
                b"0 0 0 rg 0 0 10 10 re f".to_vec(),
            ));
            xobjects.set(format!("Fm{i}"), Object::Reference(form_id));
        }
        d.d.objects.insert(
            shared_res,
            Object::Dictionary(dictionary! {
                "Font" => dictionary! { "F1" => Object::Reference(d.font) },
                "XObject" => xobjects,
            }),
        );
        let page_id = d.pages[0];
        d.contents[0].extend_from_slice(b"q /Fm0 Do Q\nBT /F1 12 Tf 72 650 Td (Hello) Tj ET\n");
        d.patches.push(Box::new(move |doc| {
            if let Ok(page) = doc.get_object_mut(page_id).and_then(Object::as_dict_mut) {
                page.set("Resources", Object::Reference(shared_res));
            }
        }));
        d.finish()
    };
    "parse-encrypt-indirect-o" => "Empty-password encrypted PDF whose /Encrypt /O entry is an indirect string reference decrypts and scans cleanly (ISO 32000-1, 7.3.10 and 7.6.1)", || {
        let mut d = Doc::new();
        d.tagged = false;
        d.meta.marked = Some(false);
        d.contents[0].extend_from_slice(b"q 0 0 0 rg 72 600 100 20 re f Q\n");
        let bytes = d.finish();
        let mut doc = lopdf::Document::load_mem(&bytes).unwrap();
        doc.trailer.set(
            b"ID",
            Object::Array(vec![
                Object::string_literal(b"0123456789abcdef".to_vec()),
                Object::string_literal(b"0123456789abcdef".to_vec()),
            ]),
        );
        let state = lopdf::EncryptionState::try_from(lopdf::EncryptionVersion::V1 {
            document: &doc,
            owner_password: "owner",
            user_password: "",
            permissions: lopdf::Permissions::all(),
        })
        .unwrap();
        doc.encrypt(&state).unwrap();
        let enc_id = doc.trailer.get(b"Encrypt").unwrap().as_reference().unwrap();
        let owner_obj = doc
            .get_object_mut(enc_id)
            .unwrap()
            .as_dict_mut()
            .unwrap()
            .remove(b"O")
            .unwrap();
        let owner_id = doc.add_object(owner_obj);
        doc.get_object_mut(enc_id)
            .unwrap()
            .as_dict_mut()
            .unwrap()
            .set(b"O", Object::Reference(owner_id));
        let mut out = Vec::new();
        doc.save_to(&mut out).unwrap();
        out
    };
    "parse-objstm-comments" => "PDF 1.5 object stream with comments between the offset table and /First and before embedded objects parses all compressed objects (ISO 32000-1, 7.2.3 and 7.5.7)", || {
        let obj2 = "<< /Type /Catalog /Pages 3 0 R >>\n";
        let obj3 = "%% comment before Pages\n<< /Type /Pages /Kids [4 0 R] /Count 1 >>\n";
        let obj4 = "%% comment before Page\n<< /Type /Page /Parent 3 0 R /MediaBox [0 0 612 792] /Contents 5 0 R >>\n";
        let off2 = 0usize;
        let off3 = obj2.len();
        let off4 = off3 + obj3.len();
        let header_tbl = format!("2 {off2}\n3 {off3}\n4 {off4}\n%% trailing header comment\n");
        let first = header_tbl.len();
        let objstm_data = format!("{header_tbl}{obj2}{obj3}{obj4}");
        let page_content = "q 0 0 0 rg 72 600 100 20 re f Q";

        let mut buf: Vec<u8> = Vec::new();
        buf.extend_from_slice(b"%PDF-1.5\n");
        let p1 = buf.len();
        buf.extend_from_slice(
            format!(
                "1 0 obj\n<< /Type /ObjStm /N 3 /First {first} /Length {} >>\nstream\n{objstm_data}endstream\nendobj\n",
                objstm_data.len()
            )
            .as_bytes(),
        );
        let p5 = buf.len();
        buf.extend_from_slice(
            format!(
                "5 0 obj\n<< /Length {} >>\nstream\n{page_content}\nendstream\nendobj\n",
                page_content.len()
            )
            .as_bytes(),
        );
        let p6 = buf.len();
        // Cross-reference stream with /W [1 2 1] for objects 0..7.
        let mut xref_data: Vec<u8> = Vec::new();
        let mut push_entry = |t: u8, f2: u16, f3: u8| {
            xref_data.push(t);
            xref_data.extend_from_slice(&f2.to_be_bytes());
            xref_data.push(f3);
        };
        push_entry(0, 0, 255); // obj 0: free
        push_entry(1, p1 as u16, 0); // obj 1: ObjStm
        push_entry(2, 1, 0); // obj 2: Catalog in ObjStm 1
        push_entry(2, 1, 1); // obj 3: Pages in ObjStm 1
        push_entry(2, 1, 2); // obj 4: Page in ObjStm 1
        push_entry(1, p5 as u16, 0); // obj 5: page content
        push_entry(1, p6 as u16, 0); // obj 6: XRef stream
        buf.extend_from_slice(
            format!(
                "6 0 obj\n<< /Type /XRef /Size 7 /W [1 2 1] /Root 2 0 R /Length {} >>\nstream\n",
                xref_data.len()
            )
            .as_bytes(),
        );
        buf.extend_from_slice(&xref_data);
        buf.extend_from_slice(format!("\nendstream\nendobj\nstartxref\n{p6}\n%%EOF\n").as_bytes());
        buf
    };
    "struct-non-utf8-rolemap-name" => "Non-UTF-8 structure type name /Box#c2 mapped to /Figure in /RoleMap resolves cleanly to Figure instead of reporting unmapped (ISO 32000-1, 7.3.5)", || {
        let mut d = Doc::new();
        let non_utf8 = b"Box\xc2".to_vec();
        d.role_map.set(non_utf8.clone(), Object::Name(b"Figure".to_vec()));
        let doc_el = d.document_elem;
        let fig = d.d.add_object(dictionary! {
            "Type" => "StructElem",
            "S" => Object::Name(non_utf8),
            "P" => Object::Reference(doc_el),
            "Pg" => Object::Reference(d.pages[0]),
            "K" => Object::Integer(0),
        });
        d.kids.entry(doc_el).or_default().push(Object::Reference(fig));
        d.mcids[0].push(Object::Reference(fig));
        d.contents[0].extend_from_slice(b"/Figure << /MCID 0 >> BDC 0 0 0 rg 50 700 50 50 re f EMC\n");
        d.finish()
    };
    "struct-orphan-page-pg" => "Structure element with MCID kid referencing an orphaned /Page dictionary via /Pg does not emit file-syntax/structure-page-missing (ISO 32000-1, 14.7.4.2)", || {
        let mut d = basic();
        let doc_el = d.document_elem;
        let orphan_page = d.d.add_object(dictionary! {
            "Type" => "Page",
            "Parent" => Object::Reference(d.pages_id),
            "MediaBox" => vec![0.into(), 0.into(), 612.into(), 792.into()],
        });
        let orphan_p = d.d.add_object(dictionary! {
            "Type" => "StructElem",
            "S" => "P",
            "P" => Object::Reference(doc_el),
            "Pg" => Object::Reference(orphan_page),
            "K" => Object::Integer(0),
        });
        d.kids.entry(doc_el).or_default().push(Object::Reference(orphan_p));
        d.finish()
    };
    "color-ps-function-deep-nesting" => "Separation colour space using a deeply nested Type 4 PostScript calculator function rejects excessive brace nesting cleanly without overflowing the stack (ISO 32000-1, 7.10.5)", || {
        let mut d = basic();
        let mut ps = Vec::with_capacity(6000);
        ps.resize(3000, b'{');
        ps.resize(6000, b'}');
        let func_id = d.d.add_object(lopdf::Stream::new(
            dictionary! {
                "FunctionType" => 4,
                "Domain" => vec![0.into(), 1.into()],
                "Range" => vec![0.into(), 1.into(), 0.into(), 1.into(), 0.into(), 1.into()],
            },
            ps,
        ));
        let cs_id = d.d.add_object(Object::Array(vec![
            Object::Name(b"Separation".to_vec()),
            Object::Name(b"Spot".to_vec()),
            Object::Name(b"DeviceRGB".to_vec()),
            Object::Reference(func_id),
        ]));
        d.resources[0].set("ColorSpace", dictionary! { "CS0" => Object::Reference(cs_id) });
        d.contents[0].extend_from_slice(b"/Artifact BMC /CS0 cs 0.5 scn 50 600 40 40 re f EMC\n");
        d.finish()
    };
    "content-decompression-bomb" => "Page /Contents stream with an 8-layer RunLengthDecode amplification chain is rejected cleanly under the bounded decompression limit without hanging or exhausting memory (ISO 32000-1, 7.4.5)", || {
        let header = "%PDF-1.7\n";
        let o1 = "1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj\n";
        let o2 = "2 0 obj\n<< /Type /Pages /Kids [3 0 R] /Count 1 >>\nendobj\n";
        let o3 = "3 0 obj\n<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Contents 4 0 R >>\nendobj\n";
        let o4 = "4 0 obj\n<< /Length 5 /Filter [/ASCIIHexDecode /RunLengthDecode /RunLengthDecode /RunLengthDecode /RunLengthDecode /RunLengthDecode /RunLengthDecode /RunLengthDecode /RunLengthDecode] >>\nstream\n8181>\nendstream\nendobj\n";
        let p1 = header.len();
        let p2 = p1 + o1.len();
        let p3 = p2 + o2.len();
        let p4 = p3 + o3.len();
        let body = format!("{header}{o1}{o2}{o3}{o4}");
        let xref = body.len();
        format!(
            "{body}xref\n0 5\n0000000000 65535 f \n{p1:010} 00000 n \n{p2:010} 00000 n \n{p3:010} 00000 n \n{p4:010} 00000 n \ntrailer\n<< /Size 5 /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n"
        )
        .into_bytes()
    };
    "content-many-filters" => "a page whose content has 17 filters: each one reads all of the data, so no more than 16 are run (ISO 32000-1, 7.4)", || {
        let mut d = basic();
        d.patches.push(Box::new(|doc| {
            let contents = page_dict(doc).get(b"Contents").unwrap().as_reference().unwrap();
            let stream = doc.get_object_mut(contents).unwrap().as_stream_mut().unwrap();
            let hex: String = stream.content.iter().map(|b| format!("{b:02X}")).collect();
            let mut filters = vec![name("Crypt"); 16];
            filters.push(name("ASCIIHexDecode"));
            stream.dict.set("Filter", filters);
            stream.set_content(hex.into_bytes());
        }));
        d.finish()
    };
    "xref-startxref-space" => "PDF trailer separating startxref and its byte offset with a horizontal space instead of a newline loads cleanly in lenient mode (ISO 32000-1, 7.5.5)", || {
        let mut bytes = basic().finish();
        let needle = b"startxref\n";
        if let Some(pos) = bytes.windows(needle.len()).rposition(|w| w == needle) {
            bytes[pos + 9] = b' ';
        }
        bytes
    };
    "annot-inverted-rect" => "Untagged Highlight annotation whose /Rect specifies upper-right before lower-left corners is normalized against page /CropBox and checked for tagging and alternative text (ISO 32000-1, 7.9.5)", || {
        let mut d = basic();
        let annot = d.d.add_object(dictionary! {
            "Type" => "Annot",
            "Subtype" => "Highlight",
            "Rect" => vec![150.into(), 250.into(), 50.into(), 200.into()],
            "F" => 4,
            "P" => Object::Reference(d.pages[0]),
        });
        d.annots[0].push(annot.into());
        d.finish()
    };
    "font-zero-ascent-descent" => "Type 1 font with /Widths and a zero-height FontDescriptor (/Ascent 0 /Descent 0 /FontBBox [0 0 0 0]) preserves horizontal text bounds along the baseline (ISO 32000-1, Table 122 and 9.4.4)", || {
        let mut d = basic();
        let fd = d.d.add_object(dictionary! {
            "Type" => "FontDescriptor",
            "FontName" => "ZeroHeightBox",
            "Flags" => 32,
            "FontBBox" => vec![0.into(), 0.into(), 0.into(), 0.into()],
            "Ascent" => 0,
            "Descent" => 0,
            "CapHeight" => 0,
            "ItalicAngle" => 0,
            "StemV" => 0,
        });
        let f = d.d.add_object(dictionary! {
            "Type" => "Font",
            "Subtype" => "Type1",
            "BaseFont" => "ZeroHeightBox",
            "Encoding" => "WinAnsiEncoding",
            "FirstChar" => 65,
            "LastChar" => 67,
            "Widths" => vec![500.into(), 500.into(), 500.into()],
            "FontDescriptor" => Object::Reference(fd),
        });
        d.resources[0].set(
            "Font",
            dictionary! {
                "F1" => Object::Reference(d.font),
                "F2" => Object::Reference(f),
            },
        );
        d.contents[0].extend_from_slice(b"BT /F2 12 Tf 72 700 Td (ABC) Tj ET\n");
        d.finish()
    };
    "cmap-rectangular-codespace" => "Type 0 font with rectangular multi-byte codespace ranges (<00><7F>, <8140><9FFC>) rejects out-of-range trailing bytes (<8220>) per ISO 32000-1 9.7.6.2 instead of matching flat integer bounds", || {
        let mut d = basic();
        let fd = d.d.add_object(dictionary! {
            "Type" => "FontDescriptor",
            "FontName" => "RectCMapTest",
            "Flags" => 4,
            "FontBBox" => vec![0.into(), (-200).into(), 1000.into(), 800.into()],
            "Ascent" => 800,
            "Descent" => -200,
            "CapHeight" => 700,
            "ItalicAngle" => 0,
            "StemV" => 80,
        });
        let cid_sys = dictionary! {
            "Registry" => Object::string_literal("Adobe"),
            "Ordering" => Object::string_literal("Identity"),
            "Supplement" => 0,
        };
        let cid_font = d.d.add_object(dictionary! {
            "Type" => "Font",
            "Subtype" => "CIDFontType2",
            "BaseFont" => "RectCMapTest",
            "CIDSystemInfo" => cid_sys.clone(),
            "FontDescriptor" => Object::Reference(fd),
            "DW" => 500,
            "W" => vec![
                1.into(),
                vec![1000.into()].into(),
                2.into(),
                vec![1000.into()].into(),
            ],
            "CIDToGIDMap" => "Identity",
        });
        let cmap_stream = d.d.add_object(lopdf::Stream::new(
            dictionary! {
                "Type" => "CMap",
                "CMapName" => "RectCMap",
                "WMode" => 0,
                "CIDSystemInfo" => cid_sys,
            },
            b"/CIDInit /ProcSet findresource begin\n12 dict begin\nbegincmap\n2 begincodespacerange\n<00> <7F>\n<8140> <9FFC>\nendcodespacerange\n2 begincidchar\n<41> 1\n<8220> 2\nendcidchar\nendcmap\nend\nend\n".to_vec(),
        ));
        let to_unicode = d.d.add_object(lopdf::Stream::new(
            dictionary! {},
            b"/CIDInit /ProcSet findresource begin\n12 dict begin\nbegincmap\n2 begincodespacerange\n<00> <7F>\n<8140> <9FFC>\nendcodespacerange\n2 beginbfchar\n<41> <0041>\n<8220> <0058>\nendbfchar\nendcmap\nend\nend\n".to_vec(),
        ));
        let type0 = d.d.add_object(dictionary! {
            "Type" => "Font",
            "Subtype" => "Type0",
            "BaseFont" => "RectCMapTest",
            "Encoding" => Object::Reference(cmap_stream),
            "DescendantFonts" => vec![Object::Reference(cid_font)],
            "ToUnicode" => Object::Reference(to_unicode),
        });
        d.resources[0].set(
            "Font",
            dictionary! {
                "F1" => Object::Reference(d.font),
                "F2" => Object::Reference(type0),
            },
        );
        // <41> (valid 1-byte, width 1000 -> 10 pt), <8220> (invalid byte 1 0x20 < 0x40 -> partial
        // match 2 bytes as .notdef CID 0 width DW 500 -> 5 pt + unmapped Unicode), <41> (10 pt).
        d.contents[0].extend_from_slice(b"BT /F2 10 Tf 72 650 Td <41822041> Tj ET\n");
        d.finish()
    };
    "cmap-usecmap-identity-v" => "Type 0 font with embedded CMap inheriting /Identity-V via usecmap and overriding a child cidchar uses child CID widths and inherited 2-byte codespace (ISO 32000-1, 9.7.5.3)", || {
        let mut d = basic();
        let fd = d.d.add_object(dictionary! {
            "Type" => "FontDescriptor",
            "FontName" => "UseCMapVert",
            "Flags" => 4,
            "FontBBox" => vec![0.into(), (-200).into(), 1000.into(), 800.into()],
            "Ascent" => 800,
            "Descent" => -200,
            "CapHeight" => 700,
            "ItalicAngle" => 0,
            "StemV" => 80,
        });
        let cid_sys = dictionary! {
            "Registry" => Object::string_literal("Adobe"),
            "Ordering" => Object::string_literal("Identity"),
            "Supplement" => 0,
        };
        let cid_font = d.d.add_object(dictionary! {
            "Type" => "Font",
            "Subtype" => "CIDFontType2",
            "BaseFont" => "UseCMapVert",
            "CIDSystemInfo" => cid_sys.clone(),
            "FontDescriptor" => Object::Reference(fd),
            "DW" => 1000,
            "W" => vec![5.into(), vec![400.into()].into()],
            "CIDToGIDMap" => "Identity",
        });
        let cmap_stream = d.d.add_object(lopdf::Stream::new(
            dictionary! {
                "Type" => "CMap",
                "CMapName" => "CustomVert",
                "WMode" => 0,
                "UseCMap" => "Identity-V",
                "CIDSystemInfo" => cid_sys,
            },
            b"/CIDInit /ProcSet findresource begin\n12 dict begin\nbegincmap\n/Identity-V usecmap\n1 begincidchar\n<0001> 5\nendcidchar\nendcmap\nend\nend\n".to_vec(),
        ));
        let to_unicode = d.d.add_object(lopdf::Stream::new(
            dictionary! {},
            b"/CIDInit /ProcSet findresource begin\n12 dict begin\nbegincmap\n1 begincodespacerange\n<0000> <FFFF>\nendcodespacerange\n2 beginbfchar\n<0001> <0041>\n<0002> <0042>\nendbfchar\nendcmap\nend\nend\n".to_vec(),
        ));
        let type0 = d.d.add_object(dictionary! {
            "Type" => "Font",
            "Subtype" => "Type0",
            "BaseFont" => "UseCMapVert",
            "Encoding" => Object::Reference(cmap_stream),
            "DescendantFonts" => vec![Object::Reference(cid_font)],
            "ToUnicode" => Object::Reference(to_unicode),
        });
        d.resources[0].set(
            "Font",
            dictionary! {
                "F1" => Object::Reference(d.font),
                "F2" => Object::Reference(type0),
            },
        );
        // <0001> overrides to CID 5 (width 400 -> 4 pt); <0002> inherits identity CID 2 (DW 1000 -> 10 pt).
        d.contents[0].extend_from_slice(b"BT /F2 10 Tf 72 650 Td <00010002> Tj ET\n");
        d.finish()
    };
    "contrast-direct-shading-resource" => "white 12 pt text over a direct inline Form /Resources /Shading dark axial gradient passes WCAG 1.4.3 AA, while white text over a direct inline page /Resources /Shading light gradient fails (ISO 32000-1, 7.8.3 Table 33 & 8.7.4.3)", || {
        let mut d = basic();
        let dark_fn = dictionary! {
            "FunctionType" => 2,
            "Domain" => vec![0.into(), 1.into()],
            "C0" => vec![0.05.into(), 0.05.into(), 0.40.into()],
            "C1" => vec![0.10.into(), 0.10.into(), 0.50.into()],
            "N" => 1.0,
        };
        let dark_sh = dictionary! {
            "ShadingType" => 2,
            "ColorSpace" => "DeviceRGB",
            "Coords" => vec![0.into(), 0.into(), 0.into(), 100.into()],
            "Function" => dark_fn,
            "Extend" => vec![true.into(), true.into()],
        };
        let form_res = d.d.add_object(dictionary! {
            "Shading" => dictionary! { "ShDark" => dark_sh },
        });
        let form = d.d.add_object(lopdf::Stream::new(
            dictionary! {
                "Type" => "XObject",
                "Subtype" => "Form",
                "FormType" => 1,
                "BBox" => vec![64.into(), 640.into(), 300.into(), 680.into()],
                "Resources" => Object::Reference(form_res),
            },
            b"/ShDark sh\n".to_vec(),
        ));
        let light_fn = dictionary! {
            "FunctionType" => 2,
            "Domain" => vec![0.into(), 1.into()],
            "C0" => vec![0.85.into(), 0.85.into(), 0.85.into()],
            "C1" => vec![0.92.into(), 0.92.into(), 0.92.into()],
            "N" => 1.0,
        };
        let light_sh = dictionary! {
            "ShadingType" => 2,
            "ColorSpace" => "DeviceRGB",
            "Coords" => vec![64.into(), 580.into(), 300.into(), 580.into()],
            "Function" => light_fn,
            "Extend" => vec![true.into(), true.into()],
        };
        d.resources[0].set("XObject", dictionary! { "Fm1" => Object::Reference(form) });
        d.resources[0].set("Shading", dictionary! { "ShLight" => light_sh });
        d.draw(0, "/Artifact BMC q /Fm1 Do Q EMC");
        let p1 = d.elem(None, "P");
        let m1 = d.mcid(p1, 0);
        d.draw(0, &format!("/P <</MCID {m1}>> BDC q 1 1 1 rg BT /F1 12 Tf 72 655 Td {} Tj ET Q EMC", pdf_str("Readable on dark inline shading")));
        d.draw(0, "/Artifact BMC q 64 565 236 36 re W n /ShLight sh Q EMC");
        let p2 = d.elem(None, "P");
        let m2 = d.mcid(p2, 0);
        d.draw(0, &format!("/P <</MCID {m2}>> BDC q 1 1 1 rg BT /F1 12 Tf 72 578 Td {} Tj ET Q EMC", pdf_str("Faint on light inline shading")));
        d.finish()
    };
    "contrast-direct-shading-pattern" => "white 12 pt text over a rectangle filled with a direct inline Type 2 shading /Pattern dictionary passes WCAG 1.4.3 AA (ISO 32000-1, 8.7.4.2 Table 76)", || {
        let mut d = basic();
        let dark_fn = dictionary! {
            "FunctionType" => 2,
            "Domain" => vec![0.into(), 1.into()],
            "C0" => vec![0.04.into(), 0.08.into(), 0.30.into()],
            "C1" => vec![0.08.into(), 0.14.into(), 0.42.into()],
            "N" => 1.0,
        };
        let dark_sh = dictionary! {
            "ShadingType" => 2,
            "ColorSpace" => "DeviceRGB",
            "Coords" => vec![64.into(), 585.into(), 364.into(), 585.into()],
            "Function" => dark_fn,
            "Extend" => vec![true.into(), true.into()],
        };
        let direct_pat = dictionary! {
            "Type" => "Pattern",
            "PatternType" => 2,
            "Shading" => dark_sh,
        };
        d.resources[0].set("Pattern", dictionary! { "PatDark" => direct_pat });
        d.draw(0, "/Artifact BMC q /Pattern cs /PatDark scn 64 585 300 36 re f Q EMC");
        let p = d.elem(None, "P");
        let m = d.mcid(p, 0);
        d.draw(0, &format!("/P <</MCID {m}>> BDC q 1 1 1 rg BT /F1 12 Tf 72 598 Td {} Tj ET Q EMC", pdf_str("Readable on inline shading pattern")));
        d.finish()
    };
    "contrast-calrgb-gamma" => "CalRGB text with /Gamma [1 1 1] and D65 sRGB /Matrix converts 0.5 linear gray to ~0.735 sRGB (1.91:1 on white) and fails WCAG 1.4.3 AA, while high-gamma CalRGB [0.5 0.5 0.5] (/Gamma [4 4 4]) renders near-black (~15:1) and passes (ISO 32000-1, 8.6.5.3)", || {
        let mut d = basic();
        let srgb_matrix: Vec<Object> = vec![
            0.4124.into(), 0.2126.into(), 0.0193.into(),
            0.3576.into(), 0.7152.into(), 0.1192.into(),
            0.1805.into(), 0.0722.into(), 0.9505.into(),
        ];
        let d65: Vec<Object> = vec![0.9505.into(), 1.0.into(), 1.0890.into()];
        let cs_linear = Object::Array(vec![
            Object::Name(b"CalRGB".to_vec()),
            Object::Dictionary(dictionary! {
                "WhitePoint" => d65.clone(),
                "Gamma" => vec![1.0.into(), 1.0.into(), 1.0.into()],
                "Matrix" => srgb_matrix.clone(),
            }),
        ]);
        let cs_dark = Object::Array(vec![
            Object::Name(b"CalRGB".to_vec()),
            Object::Dictionary(dictionary! {
                "WhitePoint" => d65,
                "Gamma" => vec![4.0.into(), 4.0.into(), 4.0.into()],
                "Matrix" => srgb_matrix,
            }),
        ]);
        d.resources[0].set("ColorSpace", dictionary! {
            "CSLin" => cs_linear,
            "CSDark" => cs_dark,
        });
        let p1 = d.elem(None, "P");
        let m1 = d.mcid(p1, 0);
        d.draw(0, &format!("/P <</MCID {m1}>> BDC q /CSLin cs 0.5 0.5 0.5 sc BT /F1 12 Tf 72 620 Td {} Tj ET Q EMC", pdf_str("CalRGB linear mid-gray fails AA")));
        let p2 = d.elem(None, "P");
        let m2 = d.mcid(p2, 0);
        d.draw(0, &format!("/P <</MCID {m2}>> BDC q /CSDark cs 0.5 0.5 0.5 sc BT /F1 12 Tf 72 595 Td {} Tj ET Q EMC", pdf_str("CalRGB gamma-4 dark passes AA")));
        d.finish()
    };
    "parse-objstm-length-cycle" => "PDF 1.5 object stream whose /Length indirectly references a compressed object inside itself terminates cleanly without stack overflow (ISO 32000-1, 7.5.7)", || {
        let mut buf: Vec<u8> = Vec::new();
        buf.extend_from_slice(b"%PDF-1.5\n");
        let p1 = buf.len();
        buf.extend_from_slice(b"1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj\n");
        let p2 = buf.len();
        buf.extend_from_slice(b"2 0 obj\n<< /Type /Pages /Kids [3 0 R] /Count 1 >>\nendobj\n");
        let p3 = buf.len();
        buf.extend_from_slice(
            b"3 0 obj\n<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Contents 4 0 R >>\nendobj\n",
        );
        let page_content = "q 0 0 0 rg 72 600 100 20 re f Q";
        let p4 = buf.len();
        buf.extend_from_slice(
            format!(
                "4 0 obj\n<< /Length {} >>\nstream\n{page_content}\nendstream\nendobj\n",
                page_content.len()
            )
            .as_bytes(),
        );
        let p6 = buf.len();
        buf.extend_from_slice(
            b"6 0 obj\n<< /Type /ObjStm /N 1 /First 4 /Length 5 0 R >>\nstream\n5 0 24\nendstream\nendobj\n",
        );
        let p7 = buf.len();
        let mut xref_data: Vec<u8> = Vec::new();
        let mut push_entry = |t: u8, f2: u16, f3: u8| {
            xref_data.push(t);
            xref_data.extend_from_slice(&f2.to_be_bytes());
            xref_data.push(f3);
        };
        push_entry(0, 0, 255); // 0: free
        push_entry(1, p1 as u16, 0); // 1: Catalog
        push_entry(1, p2 as u16, 0); // 2: Pages
        push_entry(1, p3 as u16, 0); // 3: Page
        push_entry(1, p4 as u16, 0); // 4: page content
        push_entry(2, 6, 0); // 5: compressed inside ObjStm 6
        push_entry(1, p6 as u16, 0); // 6: ObjStm whose /Length is 5 0 R
        push_entry(1, p7 as u16, 0); // 7: XRef stream
        buf.extend_from_slice(
            format!(
                "7 0 obj\n<< /Type /XRef /Size 8 /W [1 2 1] /Root 1 0 R /Length {} >>\nstream\n",
                xref_data.len()
            )
            .as_bytes(),
        );
        buf.extend_from_slice(&xref_data);
        buf.extend_from_slice(format!("\nendstream\nendobj\nstartxref\n{p7}\n%%EOF\n").as_bytes());
        buf
    };
    "parse-objstm-nonstandard-type" => "PDF 1.5 compressed-object container referenced by Type 2 xref entries with /N and /First recovers compressed objects leniently despite a non-standard /Type entry (ISO 32000-1, 7.5.7 and 7.5.8.2)", || {
        let obj2 = "<< /Type /Catalog /Pages 3 0 R >>\n";
        let obj3 = "<< /Type /Pages /Kids [4 0 R] /Count 1 >>\n";
        let obj4 = "<< /Type /Page /Parent 3 0 R /MediaBox [0 0 612 792] /Contents 5 0 R >>\n";
        let off2 = 0usize;
        let off3 = obj2.len();
        let off4 = off3 + obj3.len();
        let header_tbl = format!("2 {off2} 3 {off3} 4 {off4} ");
        let first = header_tbl.len();
        let objstm_data = format!("{header_tbl}{obj2}{obj3}{obj4}");
        let page_content = "q 0 0 0 rg 72 600 100 20 re f Q";

        let mut buf: Vec<u8> = Vec::new();
        buf.extend_from_slice(b"%PDF-1.5\n");
        let p1 = buf.len();
        buf.extend_from_slice(
            format!(
                "1 0 obj\n<< /Type /CustomContainer /N 3 /First {first} /Length {} >>\nstream\n{objstm_data}endstream\nendobj\n",
                objstm_data.len()
            )
            .as_bytes(),
        );
        let p5 = buf.len();
        buf.extend_from_slice(
            format!(
                "5 0 obj\n<< /Length {} >>\nstream\n{page_content}\nendstream\nendobj\n",
                page_content.len()
            )
            .as_bytes(),
        );
        let p6 = buf.len();
        let mut xref_data: Vec<u8> = Vec::new();
        let mut push_entry = |t: u8, f2: u16, f3: u8| {
            xref_data.push(t);
            xref_data.extend_from_slice(&f2.to_be_bytes());
            xref_data.push(f3);
        };
        push_entry(0, 0, 255); // 0: free
        push_entry(1, p1 as u16, 0); // 1: container stream
        push_entry(2, 1, 0); // 2: Catalog in 1
        push_entry(2, 1, 1); // 3: Pages in 1
        push_entry(2, 1, 2); // 4: Page in 1
        push_entry(1, p5 as u16, 0); // 5: page content
        push_entry(1, p6 as u16, 0); // 6: XRef stream
        buf.extend_from_slice(
            format!(
                "6 0 obj\n<< /Type /XRef /Size 7 /W [1 2 1] /Root 2 0 R /Length {} >>\nstream\n",
                xref_data.len()
            )
            .as_bytes(),
        );
        buf.extend_from_slice(&xref_data);
        buf.extend_from_slice(format!("\nendstream\nendobj\nstartxref\n{p6}\n%%EOF\n").as_bytes());
        buf
    };
    "contrast-xobject-oc-hidden" => "Form XObjects hidden by /OC (indirect OCMD referencing an /OFF OCG, or direct OCMD with /VE [/Not ...]) are excluded from the visible contrast backdrop behind black text on white paper (ISO 32000-1, 8.11.2.2 and 8.11.3.3)", || {
        let mut d = basic();
        let ocg_on = d.d.add_object(dictionary! {
            "Type" => "OCG",
            "Name" => Object::string_literal("Visible Layer"),
        });
        let ocg_off = d.d.add_object(dictionary! {
            "Type" => "OCG",
            "Name" => Object::string_literal("Hidden Layer"),
        });
        let ocmd_off = d.d.add_object(dictionary! {
            "Type" => "OCMD",
            "OCGs" => Object::Reference(ocg_off),
        });
        let ocmd_ve_off = dictionary! {
            "Type" => "OCMD",
            "VE" => vec![Object::Name(b"Not".to_vec()), Object::Reference(ocg_on)],
        };
        let form_hidden_1 = d.d.add_object(lopdf::Stream::new(
            dictionary! {
                "Type" => "XObject",
                "Subtype" => "Form",
                "FormType" => 1,
                "BBox" => vec![64.into(), 630.into(), 320.into(), 680.into()],
                "OC" => Object::Reference(ocmd_off),
            },
            b"q 0 0 0 rg 64 630 256 50 re f Q\n".to_vec(),
        ));
        let form_hidden_2 = d.d.add_object(lopdf::Stream::new(
            dictionary! {
                "Type" => "XObject",
                "Subtype" => "Form",
                "FormType" => 1,
                "BBox" => vec![64.into(), 570.into(), 320.into(), 620.into()],
                "OC" => Object::Dictionary(ocmd_ve_off),
            },
            b"q 0 0 0 rg 64 570 256 50 re f Q\n".to_vec(),
        ));
        d.resources[0].set(
            "XObject",
            dictionary! {
                "FmOff" => Object::Reference(form_hidden_1),
                "FmVeOff" => Object::Reference(form_hidden_2),
            },
        );
        d.patches.push(Box::new(move |doc| {
            let root = doc.trailer.get(b"Root").unwrap().as_reference().unwrap();
            doc.get_dictionary_mut(root).unwrap().set(
                "OCProperties",
                dictionary! {
                    "OCGs" => vec![Object::Reference(ocg_on), Object::Reference(ocg_off)],
                    "D" => dictionary! {
                        "Name" => text_string("Default"),
                        "ON" => vec![Object::Reference(ocg_on)],
                        "OFF" => vec![Object::Reference(ocg_off)],
                    },
                },
            );
        }));
        d.draw(0, "/Artifact BMC q /FmOff Do /FmVeOff Do Q EMC");
        let p1 = d.elem(None, "P");
        let m1 = d.mcid(p1, 0);
        d.draw(
            0,
            &format!(
                "/P <</MCID {m1}>> BDC q 0 0 0 rg BT /F1 12 Tf 72 650 Td {} Tj ET Q EMC",
                pdf_str("Black text above hidden OCMD Form")
            ),
        );
        let p2 = d.elem(None, "P");
        let m2 = d.mcid(p2, 0);
        d.draw(
            0,
            &format!(
                "/P <</MCID {m2}>> BDC q 0 0 0 rg BT /F1 12 Tf 72 590 Td {} Tj ET Q EMC",
                pdf_str("Black text above hidden VE Form")
            ),
        );
        d.finish()
    };
    "contrast-smask-text" => "Luminosity /SMask Form XObjects containing painted text modulate masked text opacity: white mask text preserves 21:1 contrast while 0.2 gray mask text fails AA contrast (ISO 32000-1, 11.6.5.2)", || {
        let mut d = basic();
        let font_res = dictionary! { "Font" => dictionary! { "F1" => Object::Reference(d.font) } };
        let smask_white = d.d.add_object(lopdf::Stream::new(
            dictionary! {
                "Type" => "XObject",
                "Subtype" => "Form",
                "FormType" => 1,
                "BBox" => vec![0.into(), 0.into(), 612.into(), 792.into()],
                "Group" => dictionary! { "S" => "Transparency", "CS" => "DeviceGray" },
                "Resources" => font_res.clone(),
            },
            format!(
                "BT /F1 12 Tf 72 650 Td 1 1 1 rg {} Tj ET\n",
                pdf_str("Opaque Mask Text")
            )
            .into_bytes(),
        ));
        let smask_dim = d.d.add_object(lopdf::Stream::new(
            dictionary! {
                "Type" => "XObject",
                "Subtype" => "Form",
                "FormType" => 1,
                "BBox" => vec![0.into(), 0.into(), 612.into(), 792.into()],
                "Group" => dictionary! { "S" => "Transparency", "CS" => "DeviceGray" },
                "Resources" => font_res,
            },
            format!(
                "BT /F1 12 Tf 72 600 Td 0.2 0.2 0.2 rg {} Tj ET\n",
                pdf_str("Dim Mask Text")
            )
            .into_bytes(),
        ));
        let gs_white = d.d.add_object(dictionary! {
            "Type" => "ExtGState",
            "SMask" => dictionary! {
                "Type" => "Mask",
                "S" => "Luminosity",
                "G" => Object::Reference(smask_white),
            },
        });
        let gs_dim = d.d.add_object(dictionary! {
            "Type" => "ExtGState",
            "SMask" => dictionary! {
                "Type" => "Mask",
                "S" => "Luminosity",
                "G" => Object::Reference(smask_dim),
            },
        });
        d.resources[0].set(
            "ExtGState",
            dictionary! {
                "GsWhite" => Object::Reference(gs_white),
                "GsDim" => Object::Reference(gs_dim),
            },
        );
        let p1 = d.elem(None, "P");
        let m1 = d.mcid(p1, 0);
        d.draw(
            0,
            &format!(
                "/P <</MCID {m1}>> BDC q /GsWhite gs 0 0 0 rg BT /F1 12 Tf 72 650 Td {} Tj ET Q EMC",
                pdf_str("Opaque Mask Text")
            ),
        );
        let p2 = d.elem(None, "P");
        let m2 = d.mcid(p2, 0);
        d.draw(
            0,
            &format!(
                "/P <</MCID {m2}>> BDC q /GsDim gs 0 0 0 rg BT /F1 12 Tf 72 600 Td {} Tj ET Q EMC",
                pdf_str("Dim Mask Text")
            ),
        );
        d.finish()
    };
    "contrast-tiling-pattern-text" => "Colored PatternType 1 tiling patterns whose cell paints text contribute to both backdrop fills and pattern-filled text contrast evaluation (ISO 32000-1, 8.7.3)", || {
        let mut d = basic();
        let font_res = dictionary! { "Font" => dictionary! { "F1" => Object::Reference(d.font) } };
        let pat_blue = d.d.add_object(lopdf::Stream::new(
            dictionary! {
                "Type" => "Pattern",
                "PatternType" => 1,
                "PaintType" => 1,
                "TilingType" => 1,
                "BBox" => vec![0.into(), (-4).into(), 100.into(), 16.into()],
                "XStep" => 100,
                "YStep" => 14,
                "Resources" => font_res.clone(),
            },
            b"BT /F1 18 Tf 0 0 Td 0 0 1 rg (MMMMMMMMMM) Tj ET\n".to_vec(),
        ));
        let pat_yellow = d.d.add_object(lopdf::Stream::new(
            dictionary! {
                "Type" => "Pattern",
                "PatternType" => 1,
                "PaintType" => 1,
                "TilingType" => 1,
                "BBox" => vec![0.into(), (-4).into(), 100.into(), 16.into()],
                "XStep" => 100,
                "YStep" => 14,
                "Resources" => font_res,
            },
            b"BT /F1 18 Tf 0 0 Td 1 1 0 rg (MMMMMMMMMM) Tj ET\n".to_vec(),
        ));
        d.resources[0].set(
            "Pattern",
            dictionary! {
                "PBlue" => Object::Reference(pat_blue),
                "PYellow" => Object::Reference(pat_yellow),
            },
        );
        d.draw(0, "/Artifact BMC q /Pattern cs /PBlue scn 64 630 260 40 re f Q EMC");
        let p1 = d.elem(None, "P");
        let m1 = d.mcid(p1, 0);
        d.draw(
            0,
            &format!(
                "/P <</MCID {m1}>> BDC q 1 1 1 rg BT /F1 12 Tf 72 645 Td {} Tj ET Q EMC",
                pdf_str("White on blue tiled text")
            ),
        );
        let p2 = d.elem(None, "P");
        let m2 = d.mcid(p2, 0);
        d.draw(
            0,
            &format!(
                "/P <</MCID {m2}>> BDC q /Pattern cs /PBlue scn BT /F1 18 Tf 72 580 Td {} Tj ET Q EMC",
                pdf_str("Blue pattern text")
            ),
        );
        let p3 = d.elem(None, "P");
        let m3 = d.mcid(p3, 0);
        d.draw(
            0,
            &format!(
                "/P <</MCID {m3}>> BDC q /Pattern cs /PYellow scn BT /F1 12 Tf 72 530 Td {} Tj ET Q EMC",
                pdf_str("Yellow pattern text")
            ),
        );
        d.finish()
    };
    "contrast-tiling-pattern-alpha" => "Semi-transparent colored PatternType 1 tiling pattern filling text preserves pattern alpha during foreground compositing and fails AA contrast (ISO 32000-1, 8.7.3 and 11.3.4)", || {
        let mut d = basic();
        let gs_alpha = d.d.add_object(dictionary! {
            "Type" => "ExtGState",
            "ca" => 0.15,
        });
        let pat_fade = d.d.add_object(lopdf::Stream::new(
            dictionary! {
                "Type" => "Pattern",
                "PatternType" => 1,
                "PaintType" => 1,
                "TilingType" => 1,
                "BBox" => vec![0.into(), 0.into(), 20.into(), 20.into()],
                "XStep" => 20,
                "YStep" => 20,
                "Resources" => dictionary! {
                    "ExtGState" => dictionary! { "GsA" => Object::Reference(gs_alpha) },
                },
            },
            b"q /GsA gs 0 0 0 rg 0 0 20 20 re f Q\n".to_vec(),
        ));
        d.resources[0].set(
            "Pattern",
            dictionary! { "PFade" => Object::Reference(pat_fade) },
        );
        let p1 = d.elem(None, "P");
        let m1 = d.mcid(p1, 0);
        d.draw(
            0,
            &format!(
                "/P <</MCID {m1}>> BDC q /Pattern cs /PFade scn BT /F1 12 Tf 72 650 Td {} Tj ET Q EMC",
                pdf_str("Translucent pattern text")
            ),
        );
        d.finish()
    };
    "font-type0-predefined-cmap-csi" => "Type 0 fonts using predefined Table 118 CJK CMap names validate CIDSystemInfo Registry, Ordering, and Supplement compatibility against the descendant CIDFont (ISO 14289-1, 7.21.3.1)", || {
        let mut d = basic();
        let make_font = |d: &mut Doc, enc: &str, reg: &str, ord: &str, sup: i64| {
            let f = d.type0_font(Some(name("Identity")));
            let desc_id = d.d.get_dictionary(f).unwrap().get(b"DescendantFonts").unwrap().as_array().unwrap()[0].as_reference().unwrap();
            d.d.get_dictionary_mut(f).unwrap().set("Encoding", name(enc));
            d.d.get_dictionary_mut(desc_id).unwrap().set(
                "CIDSystemInfo",
                dictionary! {
                    "Registry" => text_string(reg),
                    "Ordering" => text_string(ord),
                    "Supplement" => sup,
                },
            );
            f
        };
        let f_bad_sup = make_font(&mut d, "UniJIS-UCS2-H", "Adobe", "Japan1", 2);
        let f_bad_ord = make_font(&mut d, "GBK-EUC-H", "Adobe", "Japan1", 6);
        let f_ok = make_font(&mut d, "UniJIS-UCS2-H", "Adobe", "Japan1", 4);
        d.add_font(0, "C1", f_bad_sup);
        d.add_font(0, "C2", f_bad_ord);
        d.add_font(0, "C3", f_ok);
        let p1 = d.elem(None, "P");
        d.text_in(p1, 0, "C1", 72.0, 650.0, 12.0, "<0041>");
        let p2 = d.elem(None, "P");
        d.text_in(p2, 0, "C2", 72.0, 620.0, 12.0, "<41>");
        let p3 = d.elem(None, "P");
        d.text_in(p3, 0, "C3", 72.0, 590.0, 12.0, "<0041>");
        d.finish()
    };
    "contrast-tiling-pattern-smask-shading" => "Non-recursive PatternType 2 shading patterns inside a depth-2 Luminosity /SMask within a PatternType 1 tiling pattern evaluate accurately for WCAG contrast (ISO 32000-1, 8.7.4 and 11.6.5.2)", || {
        let mut d = basic();
        let gray_fn = d.d.add_object(dictionary! {
            "FunctionType" => 2,
            "Domain" => vec![0.into(), 1.into()],
            "C0" => vec![0.25.into()],
            "C1" => vec![0.25.into()],
            "N" => 1,
        });
        let mask_shading = d.d.add_object(dictionary! {
            "ShadingType" => 2,
            "ColorSpace" => "DeviceGray",
            "Coords" => vec![0.into(), 0.into(), 20.into(), 0.into()],
            "Extend" => vec![true.into(), true.into()],
            "Function" => Object::Reference(gray_fn),
        });
        let mask_pat = d.d.add_object(dictionary! {
            "Type" => "Pattern",
            "PatternType" => 2,
            "Shading" => Object::Reference(mask_shading),
        });
        let smask_form = d.d.add_object(lopdf::Stream::new(
            dictionary! {
                "Type" => "XObject",
                "Subtype" => "Form",
                "BBox" => vec![0.into(), 0.into(), 20.into(), 20.into()],
                "Group" => dictionary! {
                    "S" => "Transparency",
                    "CS" => "DeviceGray",
                },
                "Resources" => dictionary! {
                    "Pattern" => dictionary! { "PM" => Object::Reference(mask_pat) },
                },
            },
            b"/Pattern cs /PM scn 0 0 20 20 re f\n".to_vec(),
        ));
        let gs_smask = d.d.add_object(dictionary! {
            "Type" => "ExtGState",
            "SMask" => dictionary! {
                "S" => "Luminosity",
                "G" => Object::Reference(smask_form),
            },
        });
        let inner_form = d.d.add_object(lopdf::Stream::new(
            dictionary! {
                "Type" => "XObject",
                "Subtype" => "Form",
                "BBox" => vec![0.into(), 0.into(), 20.into(), 20.into()],
                "Group" => dictionary! {
                    "S" => "Transparency",
                    "I" => true,
                },
            },
            b"0 0 0 rg 0 0 20 20 re f\n".to_vec(),
        ));
        let tiling_pat = d.d.add_object(lopdf::Stream::new(
            dictionary! {
                "Type" => "Pattern",
                "PatternType" => 1,
                "PaintType" => 1,
                "TilingType" => 1,
                "BBox" => vec![0.into(), 0.into(), 20.into(), 20.into()],
                "XStep" => 20,
                "YStep" => 20,
                "Resources" => dictionary! {
                    "ExtGState" => dictionary! { "GsM" => Object::Reference(gs_smask) },
                    "XObject" => dictionary! { "Fm1" => Object::Reference(inner_form) },
                },
            },
            b"q /GsM gs /Fm1 Do Q\n".to_vec(),
        ));
        d.resources[0].set(
            "Pattern",
            dictionary! { "PTile" => Object::Reference(tiling_pat) },
        );
        let p1 = d.elem(None, "P");
        let m1 = d.mcid(p1, 0);
        d.draw(
            0,
            &format!(
                "/P <</MCID {m1}>> BDC q /Pattern cs /PTile scn BT /F1 12 Tf 72 650 Td {} Tj ET Q EMC",
                pdf_str("Shaded mask pattern text")
            ),
        );
        d.finish()
    };
    "doubled-parent-tree" => "a parent tree with 40 levels of nodes that list the next one twice, so that a trillion paths lead to the end", || {
        let mut d = basic(); let root = d.root;
        let next = doubled(&mut d, 40, |next| dictionary! { "Limits" => vec![0.into(), 9.into()], "Kids" => vec![next.into(), next.into()] });
        d.patches.push(Box::new(move |doc| {
            let tree = doc.get_dictionary(root).and_then(|r| r.get(b"ParentTree")).cloned().expect("parent tree");
            let tree = doc.add_object(dictionary! { "Kids" => vec![next.into(), next.into(), tree] });
            doc.get_dictionary_mut(root).expect("root").set("ParentTree", tree);
        }));
        d.finish()
    };
    "doubled-detached-elements" => "a blank paragraph whose /P names an element outside the tree, above 40 levels of elements that list the next one twice", || {
        let mut d = basic(); let blank = d.para(None, 0, 620.0, " ");
        d.kids.remove(&blank);
        let next = doubled(&mut d, 40, |next| dictionary! { "Type" => "StructElem", "S" => "Div", "K" => vec![next.into(), next.into()] });
        d.set(blank, "P", next); d.finish()
    };
    "doubled-type3-fonts" => "a Type 3 font whose resources name the font itself ten times", || {
        let mut d = basic(); let font = d.d.new_object_id();
        let mut fonts = lopdf::Dictionary::new(); for i in 0..10 { fonts.set(format!("F{i}"), font); }
        d.d.objects.insert(font, dictionary! { "Type" => "Font", "Subtype" => "Type3", "FontBBox" => rect([0.0, 0.0, 1.0, 1.0]), "FontMatrix" => vec![0.1.into(), 0.into(), 0.into(), 0.1.into(), 0.into(), 0.into()],
            "CharProcs" => lopdf::Dictionary::new(), "Encoding" => dictionary! { "Differences" => vec![65.into(), name("A")] }, "FirstChar" => 65, "LastChar" => 65, "Widths" => vec![6.into()], "Resources" => dictionary! { "Font" => fonts } }.into());
        d.add_font(0, "T3", font); let p = d.elem(None, "P"); let n = d.mcid(p, 0);
        d.draw(0, &format!("/P <</MCID {n} /ActualText (A)>> BDC BT /T3 12 Tf 72 620 Td (A) Tj ET EMC")); d.finish()
    };
    "parent-tree-orphan-pg" => "Structure elements referencing an orphaned /Page object with /Parent and /StructParents validate ParentTree consistency and missing MCID entries (ISO 32000-1, 14.7.4.4)", || {
        let mut d = basic();
        let doc_el = d.document_elem;
        let orphan_page = d.d.add_object(dictionary! {
            "Type" => "Page",
            "Parent" => Object::Reference(d.pages_id),
            "MediaBox" => vec![0.into(), 0.into(), 612.into(), 792.into()],
            "StructParents" => 99,
        });
        let orphan_p1 = d.d.add_object(dictionary! {
            "Type" => "StructElem",
            "S" => "P",
            "P" => Object::Reference(doc_el),
            "Pg" => Object::Reference(orphan_page),
            "K" => Object::Integer(0),
        });
        let orphan_p2 = d.d.add_object(dictionary! {
            "Type" => "StructElem",
            "S" => "P",
            "P" => Object::Reference(doc_el),
            "Pg" => Object::Reference(orphan_page),
            "K" => Object::Integer(1),
        });
        d.kids.entry(doc_el).or_default().push(Object::Reference(orphan_p1));
        d.kids.entry(doc_el).or_default().push(Object::Reference(orphan_p2));
        // Point StructParents 99 -> [doc_el] (wrong owner for MCID 0; missing MCID 1).
        let orphan_arr = d.d.add_object(Object::Array(vec![Object::Reference(doc_el)]));
        d.parents.push((99, orphan_arr));
        d.finish()
    };
    "split-contents-literal-string" => "Page /Contents array splitting a literal string across streams concatenates without injecting spurious LF bytes inside string payloads (ISO 32000-1, 7.7.3.3)", || {
        let mut d = basic();
        let p1 = d.elem(None, "P");
        let m1 = d.mcid(p1, 0);
        let mut bytes = d.finish();
        let mut doc = lopdf::Document::load_mem(&bytes).expect("load split-contents fixture");
        let page_obj = doc.get_pages()[&1];
        let existing = doc
            .get_dictionary(page_obj)
            .unwrap()
            .get(b"Contents")
            .unwrap()
            .clone();
        let s1 = doc.add_object(lopdf::Stream::new(
            dictionary! {},
            format!("/P <</MCID {m1}>> BDC BT /F1 12 Tf 72 650 Td (Split ").into_bytes(),
        ));
        let s2 = doc.add_object(lopdf::Stream::new(
            dictionary! {},
            b"Paragraph) Tj ET EMC\n".to_vec(),
        ));
        doc.get_object_mut(page_obj)
            .unwrap()
            .as_dict_mut()
            .unwrap()
            .set(
                "Contents",
                Object::Array(vec![existing, Object::Reference(s1), Object::Reference(s2)]),
            );
        bytes.clear();
        doc.save_to(&mut bytes).expect("save split-contents fixture");
        bytes
    };
    "pages-tree-cycle" => "Cyclic /Pages node referencing itself in /Kids terminates without duplicating pages (ISO 32000-1, 7.7.3.2)", || {
        let mut bytes = basic().finish();
        let mut doc = lopdf::Document::load_mem(&bytes).expect("load pages-tree-cycle fixture");
        let pages_id = doc
            .catalog()
            .unwrap()
            .get(b"Pages")
            .unwrap()
            .as_reference()
            .unwrap();
        let kids = doc
            .get_object_mut(pages_id)
            .unwrap()
            .as_dict_mut()
            .unwrap()
            .get_mut(b"Kids")
            .unwrap()
            .as_array_mut()
            .unwrap();
        kids.push(Object::Reference(pages_id));
        bytes.clear();
        doc.save_to(&mut bytes).expect("save pages-tree-cycle fixture");
        bytes
    };
    "doc-needs-rendering-without-xfa" => "Catalog with /NeedsRendering true and /AcroForm without /XFA does not contain a dynamic XFA form (ISO 14289-1, 7.15)", || {
        let mut d = basic();
        let acro = d.d.add_object(dictionary! {
            "Fields" => Vec::<Object>::new(),
        });
        d.catalog_extra.set("AcroForm", Object::Reference(acro));
        d.catalog_extra.set("NeedsRendering", true);
        d.finish()
    };
    "doc-dynamic-xfa-config-required" => "Catalog with /AcroForm /XFA config packet setting dynamicRender to required without /NeedsRendering fails ISO 14289-1, 7.15", || {
        let mut d = basic();
        let cfg = d.d.add_object(lopdf::Stream::new(
            dictionary! {},
            b"<config xmlns=\"http://www.xfa.org/schema/xci/3.0/\"><acrobat><acrobat7><dynamicRender>required</dynamicRender></acrobat7></acrobat></config>".to_vec(),
        ));
        let acro = d.d.add_object(dictionary! {
            "Fields" => Vec::<Object>::new(),
            "XFA" => vec![
                Object::string_literal("config"),
                Object::Reference(cfg),
            ],
        });
        d.catalog_extra.set("AcroForm", Object::Reference(acro));
        d.finish()
    };
    "doc-static-xfa-ok" => "Catalog with /AcroForm /XFA config packet setting dynamicRender to forbidden and no /NeedsRendering true passes ISO 14289-1, 7.15", || {
        let mut d = basic();
        let cfg = d.d.add_object(lopdf::Stream::new(
            dictionary! {},
            b"<config xmlns=\"http://www.xfa.org/schema/xci/3.0/\"><acrobat><acrobat7><dynamicRender>forbidden</dynamicRender></acrobat7></acrobat></config>".to_vec(),
        ));
        let acro = d.d.add_object(dictionary! {
            "Fields" => Vec::<Object>::new(),
            "XFA" => vec![
                Object::string_literal("config"),
                Object::Reference(cfg),
            ],
        });
        d.catalog_extra.set("AcroForm", Object::Reference(acro));
        d.finish()
    };
    "xref-stream-two-byte-records" => "Incremental PDF 1.5 cross-reference stream using /W [0 2 0] (default entry type 1 and generation 0) loads cleanly (ISO 32000-1, 7.5.8.2)", || {
        let mut base = basic().finish();
        // Locate the existing classic startxref offset and highest object id.
        let doc = lopdf::Document::load_mem(&base).expect("load base fixture");
        let root_ref = doc.trailer.get(b"Root").unwrap().as_reference().unwrap();
        let prev_size = doc.max_id + 1;
        let startxref_marker = b"startxref\n";
        let marker_pos = base
            .windows(startxref_marker.len())
            .rposition(|w| w == startxref_marker)
            .expect("base startxref");
        let after = &base[marker_pos + startxref_marker.len()..];
        let eol = after
            .iter()
            .position(|&b| b == b'\n' || b == b'\r')
            .expect("startxref eol");
        let prev_xref: usize = std::str::from_utf8(&after[..eol])
            .unwrap()
            .trim()
            .parse()
            .unwrap();

        // Append an incremental update containing an XRef stream whose /W is [0 2 0]
        // (2-byte records: omitted type defaults to 1, omitted generation defaults to 0).
        if !base.ends_with(b"\n") {
            base.push(b'\n');
        }
        let dummy_id = prev_size;
        let dummy_off = base.len();
        base.extend_from_slice(format!("{dummy_id} 0 obj\n<< >>\nendobj\n").as_bytes());
        let xref_id = prev_size + 1;
        let xref_off = base.len();
        let mut body = Vec::with_capacity(4);
        body.extend_from_slice(&(dummy_off as u16).to_be_bytes());
        body.extend_from_slice(&(xref_off as u16).to_be_bytes());
        base.extend_from_slice(
            format!(
                "{xref_id} 0 obj\n<< /Type /XRef /Size {} /Index [{dummy_id} 2] /W [0 2 0] /Length {} /Root {} {} R /Prev {prev_xref} >>\nstream\n",
                prev_size + 2,
                body.len(),
                root_ref.0,
                root_ref.1,
            )
            .as_bytes(),
        );
        base.extend_from_slice(&body);
        base.extend_from_slice(format!("\nendstream\nendobj\nstartxref\n{xref_off}\n%%EOF\n").as_bytes());
        base
    };
    "doc-oc-configs-missing-default" => "OCProperties with a /Configs array, but without the required /D (ISO 32000-1, Table 100)", || {
        let mut d = basic();
        let ocg = d.d.add_object(dictionary! { "Type" => "OCG", "Name" => text_string("Layer") });
        let alt = dictionary! { "Name" => text_string("Print"), "Order" => vec![ocg.into()] };
        d.catalog_extra.set("OCProperties", dictionary! {
            "OCGs" => vec![ocg.into()],
            "Configs" => vec![Object::Dictionary(alt)],
        });
        d.finish()
    };
    "path-consecutive-moveto-override" => "Form XObject path with consecutive m operators overrides the first m with no vestige in reported bounds (ISO 32000-1, 8.5.2.1 Table 59)", || {
        let mut d = basic();
        let form = d.d.add_object(lopdf::Stream::new(
            dictionary! {
                "Type" => "XObject",
                "Subtype" => "Form",
                "BBox" => vec![0.into(), 0.into(), 300.into(), 300.into()],
            },
            b"0 0 1 rg 200 200 m 10 10 m 30 10 l 30 30 l 10 30 l h f".to_vec(),
        ));
        d.resources[0].set("XObject", dictionary! { "Fm1" => Object::Reference(form) });
        d.contents[0].extend_from_slice(b" q /Fm1 Do Q");
        d.finish()
    };
    "page-missing-mediabox-cropbox-fallback" => "Page omitting /MediaBox while providing /CropBox still walks content and reports accessibility defects (ISO 32000-1, Table 30)", || {
        let mut d = basic();
        d.contents[0].extend_from_slice(b" q BT /F1 12 Tf 72 600 Td 0.85 0.85 0.85 rg (Untagged low contrast) Tj ET Q");
        let page_id = d.pages[0];
        d.patches.push(Box::new(move |doc| {
            if let Ok(p) = doc.get_dictionary_mut(page_id) {
                let mb = p.remove(b"MediaBox").unwrap_or_else(|| {
                    Object::Array(vec![0.into(), 0.into(), 595.into(), 842.into()])
                });
                p.set("CropBox", mb);
            }
        }));
        d.finish()
    };
    "content-inline-dct-eoi-ei" => "Untagged DCTDecode inline image whose JPEG EOI marker (0xFF 0xD9) is followed immediately by EI without intervening white space parses cleanly and reports ImageNotTagged (ISO 32000-1, 7.4.8 & 8.9.7)", || {
        let mut d = basic();
        // Minimal valid 1x1 8-bit grayscale baseline JPEG (ITU-T T.81): SOI, DQT, SOF0,
        // DC+AC DHT, SOS, 1-byte entropy block (DC=0, AC=EOB), EOI (0xFF 0xD9).
        let mut jpeg = Vec::new();
        jpeg.extend_from_slice(&[0xFF, 0xD8]); // SOI
        jpeg.extend_from_slice(&[0xFF, 0xDB, 0x00, 0x43, 0x00]); // DQT table 0
        jpeg.extend_from_slice(&[1u8; 64]);
        jpeg.extend_from_slice(&[
            0xFF, 0xC0, 0x00, 0x0B, 0x08, 0x00, 0x01, 0x00, 0x01, 0x01, 0x01, 0x11, 0x00,
        ]); // SOF0 1x1 gray
        jpeg.extend_from_slice(&[
            0xFF, 0xC4, 0x00, 0x14, 0x00, 0x01, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
        ]); // DHT DC 0
        jpeg.extend_from_slice(&[
            0xFF, 0xC4, 0x00, 0x14, 0x10, 0x01, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
        ]); // DHT AC 0
        jpeg.extend_from_slice(&[
            0xFF, 0xDA, 0x00, 0x08, 0x01, 0x01, 0x00, 0x00, 0x3F, 0x00,
        ]); // SOS
        jpeg.push(0x3F); // DC=0 (bit 0), AC=EOB (bit 0), pad 1s
        jpeg.extend_from_slice(&[0xFF, 0xD9]); // EOI

        let mut ops = Vec::new();
        ops.extend_from_slice(
            b"q 24 0 0 24 72 500 cm BI /W 1 /H 1 /BPC 8 /CS /G /F /DCTDecode ID ",
        );
        ops.extend_from_slice(&jpeg);
        ops.extend_from_slice(b"EI\nQ");
        d.draw_bytes(0, &ops);
        d.finish()
    };
    "parse-xref-shifted-object-offsets" => "PDF with valid startxref and xref syntax whose object entry byte offsets are shifted recovers catalog via lenient indirect-object reconstruction (ISO 32000-1, 7.5.4)", || {
        let mut d = basic();
        d.patches.push(Box::new(|doc| {
            doc.reference_table.cross_reference_type = lopdf::xref::XrefType::CrossReferenceTable;
        }));
        let base = d.finish();
        shift_xref_offsets(&base, |_| 20)
    };
    "parse-xref-wrong-offsets" => "Cross-reference table whose offset is right for the catalog and two bytes too high for every other object; the objects are found by their headers, so the untagged text on the page is reported (ISO 32000-1, 7.5.4)", || {
        let mut d = basic();
        d.contents[0].extend_from_slice(b" BT /F1 12 Tf 72 600 Td (Untagged) Tj ET");
        d.patches.push(Box::new(|doc| {
            doc.reference_table.cross_reference_type = lopdf::xref::XrefType::CrossReferenceTable;
        }));
        let pdf = d.finish();
        let root = lopdf::Document::load_mem(&pdf)
            .and_then(|doc| doc.trailer.get(b"Root")?.as_reference())
            .expect("root");
        shift_xref_offsets(&pdf, |number| if number == root.0 as usize { 0 } else { 2 })
    };
    "page-invalid-mediabox-array" => "Page with malformed 3-number /MediaBox array reports file-syntax/content-stream instead of silently passing (ISO 32000-1, 7.9.5 & Table 30)", || {
        let mut d = basic();
        let page_id = d.pages[0];
        d.patches.push(Box::new(move |doc| {
            if let Ok(p) = doc.get_dictionary_mut(page_id) {
                p.set("MediaBox", vec![0.into(), 0.into(), 595.into()]);
            }
        }));
        d.finish()
    };
    "page-content-cyclic-form" => "Page whose two Form XObjects draw each other cannot be checked, which page-content/not-checked reports instead of passing the page (ISO 32000-1, 8.10)", || {
        let mut d = basic();
        let forms = [d.d.new_object_id(), d.d.new_object_id()];
        for (id, other) in [(forms[0], forms[1]), (forms[1], forms[0])] {
            let xobjects = dictionary! { "Fm1" => Object::Reference(other) };
            let form = lopdf::Stream::new(
                dictionary! {
                    "Type" => "XObject",
                    "Subtype" => "Form",
                    "BBox" => vec![0.into(), 0.into(), 300.into(), 300.into()],
                    "Resources" => dictionary! { "XObject" => xobjects },
                },
                b"/Fm1 Do".to_vec(),
            );
            d.d.objects.insert(id, form.into());
        }
        d.resources[0].set("XObject", dictionary! { "Fm1" => Object::Reference(forms[0]) });
        d.contents[0].extend_from_slice(b" /Artifact BMC q /Fm1 Do Q EMC");
        d.finish()
    };
    "damaged-page-object" => "Page dictionary with brackets and an unknown word in place of a value: the page is checked as far as it can be read, and file-syntax/damaged-object names the object (ISO 32000-1, 7.3)", || {
        let mut d = basic();
        d.patches.push(Box::new(|doc| {
            let page = doc.get_pages()[&1];
            doc.get_dictionary_mut(page).unwrap().set("Extra", "Unique1");
        }));
        d.byte_patches.push((b"/Unique1", b" )) ##  "));
        d.draw(0, "BT /F1 12 Tf 72 560 Td (Untagged) Tj ET");
        d.finish()
    };
    "stream-length-wrong" => "Page content whose /Length is too small: the content is checked, and file-syntax/stream-length names the object (ISO 32000-1, 7.3.8.2)", || {
        let mut d = basic();
        d.draw(0, "BT /F1 12 Tf 72 560 Td (Untagged) Tj ET % last");
        with_shorter_length(d.finish(), "% last", 2)
    };
    "damaged-stream-end" => "Page content whose endstream keyword is misspelled: the content is checked, and file-syntax/damaged-object names the object (ISO 32000-1, 7.3.8.1)", || {
        let mut d = basic();
        d.draw(0, "BT /F1 12 Tf 72 560 Td (Untagged) Tj ET % last");
        d.byte_patches.push((b"% last\n\nendstream", b"% last\n\nendstraem"));
        d.finish()
    };
    "content-after-syntax-error" => "Page content with a bracket that closes nothing and a number with two signs: the text after them is checked, and file-syntax/content-stream names the first error (ISO 32000-1, 7.8.2)", || {
        let mut d = basic();
        d.draw(0, "q ] Q --1 w BT /F1 12 Tf 72 560 Td (Untagged) Tj ET");
        d.finish()
    };
    "content-operator-in-array" => "Text state operators between the strings of a TJ array: all its strings are checked, and file-syntax/content-stream reports the error (ISO 32000-1, 9.4.3)", || {
        let mut d = basic();
        d.draw(0, "BT /F1 12 Tf 72 560 Td [(Un) 0 Tc -20 (tagged) 0 Tc] TJ ET");
        d.finish()
    };
    "content-inline-image-size" => "Inline image with more data than its size needs: the image and the text after it are checked (ISO 32000-1, 8.9.7)", || {
        let mut d = basic();
        d.draw(0, "q 20 0 0 20 72 600 cm BI /W 1 /H 1 /BPC 8 /CS /G ID xxxx EI Q BT /F1 12 Tf 72 560 Td (Untagged) Tj ET");
        d.finish()
    };
    "content-unreadable" => "Page content that is a text and no content stream: the page counts as not checked (ISO 32000-1, 7.8.2)", || {
        let mut d = basic();
        d.contents[0] = b"This is a text. It is no content stream, so nothing on the page can be read!".to_vec();
        d.finish()
    };
    "content-comment-between-operands" => "Comments and form feeds between operands are white space, so the page has no defect (ISO 32000-1, 7.2.2)", || {
        let mut d = basic();
        d.draw(0, "/Artifact BMC 0.2 % red\n0.2 0.2 rg\x0c72 500 % corner\n100 2 re f EMC % end");
        d.finish()
    };
    "page-tree-missing-page" => "Second entry of the page tree leads to an object that does not exist, so a page is missing from the check (ISO 32000-1, 7.7.3.2)", || {
        let mut d = basic();
        d.patches.push(Box::new(|doc| {
            let pages = page_tree(doc);
            let kids = pages.get_mut(b"Kids").unwrap().as_array_mut().unwrap();
            kids.push(Object::Reference((9_999, 0)));
        }));
        d.finish()
    };
    "page-tree-no-pages" => "Page tree without entries: no content can be checked, so the document must not pass (ISO 32000-1, 7.7.3.2)", || {
        let mut d = basic();
        d.patches.push(Box::new(|doc| page_tree(doc).set("Kids", Vec::<Object>::new())));
        d.finish()
    };
    "page-tree-untyped-nodes" => "Page and page tree node without /Type are checked like others, as viewers show them (ISO 32000-1, Tables 29 and 30)", || {
        let mut d = basic();
        d.patches.push(Box::new(|doc| {
            let page = doc.get_pages()[&1];
            doc.get_dictionary_mut(page).unwrap().remove(b"Type");
            page_tree(doc).remove(b"Type");
        }));
        d.draw(0, "BT /F1 12 Tf 72 560 Td (Untagged) Tj ET");
        d.finish()
    };
    "page-content-cut-data" => "Form XObject whose compressed data ends early: what comes before the end is checked, and page-content/not-checked says that the rest is missing (ISO 32000-1, 7.4.4)", || {
        let mut d = basic();
        let text = |y: usize| format!("BT /F1 12 Tf 72 {y} Td (Untagged line {y}) Tj ET\n");
        let lines: String = (100..600).step_by(10).map(text).collect();
        let mut data = deflate(lines.as_bytes());
        data.truncate(data.len() / 2);
        draw_form(&mut d, dictionary! { "Filter" => "FlateDecode" }, data);
        d.finish()
    };
    "page-content-flushed-data" => "Form XObject whose compressed data ends with a flush marker instead of a final block: nothing is missing, so its untagged text is found like any other (RFC 1951, 3.2.4)", || {
        let mut d = basic();
        let mut encoder = flate2::Compress::new(flate2::Compression::default(), true);
        let mut data = Vec::with_capacity(256);
        let text = b"BT /F1 12 Tf 72 500 Td (Untagged text) Tj ET";
        (encoder.compress_vec(text, &mut data, flate2::FlushCompress::Sync)).expect("memory");
        draw_form(&mut d, dictionary! { "Filter" => "FlateDecode" }, data);
        d.finish()
    };
    "tagged-drawing-unread-sibling" => "Page where one marked-content sequence invokes a non-stream XObject dictionary while a sibling element paints a tagged background rectangle, plus a control page where the non-stream XObject is outside marked content", || {
        let mut d = basic();
        let broken = d.d.add_object(dictionary! {
            "Type" => "XObject",
            "Subtype" => "Form",
            "BBox" => rect([0.0, 0.0, 100.0, 100.0]),
        });
        d.resources[0].set("XObject", dictionary! { "Broken" => broken });

        // Page 1: sibling Span holds a valid filled rectangle (should be flagged as
        // tagged-drawing/no-figure); sibling Figure and sibling P invoke /Broken inside their
        // own MCIDs (they stay marked unread, so the P is not flagged as blank or drawing).
        let bg = d.elem(None, "Span");
        let bg_mcid = d.mcid(bg, 0);
        d.draw(
            0,
            &format!("/Span <</MCID {bg_mcid}>> BDC 0.9 0.9 0.9 rg 72 400 200 100 re f EMC"),
        );
        let fig = d.elem(None, "Figure");
        d.set(fig, "Alt", text_string("Diagram"));
        d.set(
            fig,
            "A",
            dictionary! { "O" => "Layout", "BBox" => rect([72.0, 260.0, 172.0, 360.0]) },
        );
        let fig_mcid = d.mcid(fig, 0);
        d.draw(
            0,
            &format!("/Figure <</MCID {fig_mcid}>> BDC /Broken Do EMC"),
        );
        let unread_p = d.elem(None, "P");
        let unread_mcid = d.mcid(unread_p, 0);
        d.draw(
            0,
            &format!("/P <</MCID {unread_mcid}>> BDC 0.8 0.8 0.8 rg 72 200 60 20 re f /Broken Do EMC"),
        );

        // Page 2 (control): /Broken Do sits outside any MCID, so unread scope stays page-wide
        // and the sibling drawing Span is conservatively suppressed.
        let p2 = d.add_page();
        d.resources[p2].set("XObject", dictionary! { "Broken" => broken });
        let bg2 = d.elem(None, "Span");
        let bg2_mcid = d.mcid(bg2, p2);
        d.draw(
            p2,
            &format!("/Span <</MCID {bg2_mcid}>> BDC 0.9 0.9 0.9 rg 72 400 200 100 re f EMC /Broken Do"),
        );
        d.finish()
    };
    "stream-filter-params-array" => "Untagged text in a Form XObject whose filters have short names and their parameters in an array is found like any other (ISO 32000-1, Table 5)", || {
        let mut d = basic();
        // Rows of 16 bytes, each the difference from the row above (PNG predictor Up).
        let mut content = b"BT /F1 12 Tf 72 500 Td (Untagged text) Tj ET".to_vec();
        content.resize(content.len().next_multiple_of(16), b' ');
        let mut above = [0u8; 16];
        let mut rows = Vec::new();
        for row in content.chunks(16) {
            rows.push(2);
            rows.extend(row.iter().zip(above).map(|(byte, above)| byte.wrapping_sub(above)));
            above.copy_from_slice(row);
        }
        let hex: String = deflate(&rows).iter().map(|b| format!("{b:02X}")).collect();
        let up = dictionary! { "Predictor" => 12, "Columns" => 16 };
        let filters = dictionary! {
            "Filter" => vec![name("AHx"), name("Fl")],
            "DecodeParms" => vec![Object::Null, up.into()],
        };
        draw_form(&mut d, filters, (hex + ">").into_bytes());
        d.finish()
    };
    "namespace-types" => "PDF 2.0 types, a formula in MathML, and types of an own namespace that is mapped to PDF 2.0, in a file that is no PDF/UA-1 (ISO 32000-2, 14.7.4 and 14.8.6)", || {
        let (mut d, pdf2) = part_2::basic_2();
        let own = d.namespace("https://example.com/ns", &[("section", "H2", pdf2), ("emphasis", "Em", pdf2), ("note", "FENote", pdf2)]);
        let mut typed = |parent, tag: &str, space| {
            let e = d.elem(parent, tag);
            d.set(e, "NS", space);
            e
        };
        let title = typed(None, "Title", pdf2);
        let section = typed(None, "section", own);
        let aside = typed(None, "Aside", pdf2);
        let beside = typed(Some(aside), "P", pdf2);
        let strong = typed(Some(beside), "Strong", pdf2);
        let emphasis = typed(Some(beside), "emphasis", own);
        let note = typed(None, "note", own);
        let label = typed(Some(note), "Lbl", pdf2);
        let body = typed(Some(note), "P", pdf2);
        let mark = typed(Some(beside), "Lbl", pdf2);
        let connected = typed(Some(beside), "FENote", pdf2);
        let its_label = typed(Some(connected), "Lbl", pdf2);
        let texts = [
            (title, 620.0, "Title of the document"),
            (section, 600.0, "Section"),
            (strong, 580.0, "Strong text."),
            (emphasis, 565.0, "Text with stress."),
            (label, 120.0, "1"),
            (body, 105.0, "A note."),
            (mark, 550.0, "2"),
            (its_label, 90.0, "2"),
        ];
        for (e, y, text) in texts {
            d.text(e, 0, 72.0, y, 12.0, text);
        }
        d.set(connected, "Ref", vec![Object::Reference(mark)]);
        math_formula(&mut d);
        d.finish()
    };
    "namespace-types-unmapped" => "TOC, which is no type of the PDF 2.0 namespace, a type of an own namespace whose mapping ends in a type of it without a mapping, and a type of a namespace without mappings that /RoleMap maps (ISO 32000-2, 14.8.6)", || {
        let (mut d, pdf2) = part_2::basic_2();
        d.role_map.set("caption", "Caption");
        let html = d.namespace("http://www.w3.org/1999/xhtml", &[]);
        let own = d.namespace("https://example.com/ns", &[("text", "p", html)]);
        for (tag, space, y) in [("TOC", pdf2, 620.0), ("text", own, 600.0), ("caption", html, 580.0)] {
            let e = d.elem(None, tag);
            d.set(e, "NS", space);
            if tag != "TOC" {
                d.text(e, 0, 72.0, y, 12.0, "Some text.");
            }
        }
        d.finish()
    };
    "ua2-ok" => "a PDF/UA-2 file with a table of contents that names its heading, a footnote, a table without /Scope, a formula in MathML, a list, a labelled form field, a comment with rich text, an attached file, and a bookmark and a link that lead to a structure element (ISO 14289-2)", part_2::conforming;
    "ua2-no-edition" => "PDF/UA-2 metadata without pdfuaid:rev (ISO 14289-2, 5)", || part_2::without_edition("");
    "ua2-edition-unknown" => "PDF/UA-2 metadata with pdfuaid:rev 2023 (ISO 14289-2, 5)", || part_2::without_edition("<pdfuaid:rev>2023</pdfuaid:rev>");
    "ua2-pdf-1-7" => "a PDF 1.7 file that says it is PDF/UA-2 and whose Document element is of no namespace (ISO 14289-2, 6.1 and 8.2.5.2)", part_2::old_version;
    "ua2-two-top-elements" => "a PDF/UA-2 file with a paragraph next to the Document element (ISO 14289-2, 8.2.5.2)", part_2::two_top_elements;
    "ua2-types" => "a PDF/UA-2 file with a heading H, a Note, an FENote of an unknown type, a table of contents entry without /Ref, MathML outside a formula, and a type that is mapped to its own namespace", part_2::types;
    "ua2-title" => "a PDF/UA-2 file with a Title that holds two paragraphs, which PDF 2.0 allows", part_2::title;
    "ua2-table-and-list" => "a PDF/UA-2 file with a table with a row of two cells instead of three, and a list with labels but no ListNumbering (ISO 14289-2, 8.2.5.25 and 8.2.5.26)", part_2::table_and_list;
    "ua2-only-part-1" => "a PDF/UA-2 file with a skipped heading level, a comment outside the structure tree and /Tabs /W, which only PDF/UA-1 forbids", part_2::only_part_1;
    "ua2-destinations" => "a PDF/UA-2 file whose opening action, bookmark and link lead to a place on a page, a Link element with two targets, and one with one target on two lines (ISO 14289-2, 8.2.5.20 and 8.8)", part_2::destinations;
    "ua2-annotations" => "a PDF/UA-2 file with a hidden Highlight, a Popup and a Sound in Annot elements, a description that differs from /Alt, rich text that differs from the plain text, and no /Tabs (ISO 14289-2, 8.9)", part_2::annotations;
    "ua2-annotation-texts" => "a PDF/UA-2 file with a Stamp whose icon has a name, a Stamp without a name, and a Highlight, all without /Contents (ISO 14289-2, 8.9.2.4)", part_2::annotation_texts;
    "ua2-supplements" => "a PDF/UA-2 file with CID fonts for an older and a newer supplement of the character collection than their CMap (ISO 14289-2, 8.4.5.3.1)", part_2::supplements;
    "ua2-files" => "a PDF/UA-2 file with an XFA form, and an embedded and attached file without /Desc and /AFRelationship (ISO 14289-2, 8.9.2.4.10, 8.10.1 and 8.14.1)", part_2::files;
    "ua2-fields" => "a PDF/UA-2 file with a form field without a label, one with a label and actions but no description, one without a size, and two in one Form element (ISO 14289-2, 8.9.2.4.13 and 8.10)", part_2::fields;
    "ua2-private-use" => "a PDF/UA-2 file with characters of a private use area in a bookmark, the /Alt of a figure and the /Contents of an annotation (ISO 14289-2, 8.4.3)", part_2::private_use;
    "ua2-symbols" => "the texts of text-symbols in a PDF/UA-2 file, which needs a text for each character of a private use area (ISO 14289-2, 8.4.3)", || {
        let (mut d, _) = part_2::basic_2(); add_symbols(&mut d); d.finish()
    };
    "namespace-in-pdfua-1" => "a formula in MathML in a PDF/UA-1 file: PDF 1.7 knows no namespaces, so the elements need a mapping in /RoleMap and the formula needs a text (ISO 14289-1, 7.1 and 7.7)", || {
        let mut d = basic();
        math_formula(&mut d);
        d.finish()
    };
}

/// The formula `x = 1` in MathML elements.
pub fn math_formula(d: &mut Doc) {
    let mathml = d.namespace("http://www.w3.org/1998/Math/MathML", &[]);
    let formula = d.elem(None, "Formula");
    let math = d.elem(Some(formula), "math");
    d.set(math, "NS", mathml);
    for (tag, x, text) in [("mi", 72.0, "x"), ("mo", 84.0, "="), ("mn", 96.0, "1")] {
        let e = d.elem(Some(math), tag);
        d.set(e, "NS", mathml);
        d.text(e, 0, x, 540.0, 12.0, text);
    }
}

fn page_tree(doc: &mut lopdf::Document) -> &mut lopdf::Dictionary {
    let root = doc.catalog().unwrap().get(b"Pages").unwrap();
    let root = root.as_reference().unwrap();
    doc.get_dictionary_mut(root).unwrap()
}

fixtures! { link_color;
    "link-destination-missing" => "missing names, a null GoTo destination, a deleted page and a broken second link in a contents entry, alongside unused, external, print-only and hidden links", || links::destinations(true);
    "link-destination-named" => "a deleted page, an empty array, an absent name and a string instead of an array alongside a duplicate name, a structure destination and a page", || links::named_destinations(true);
    "link-destination-incomplete" => "the same named links with an unreadable branch in the name tree", || links::named_destinations(false);
    "link-destination-other" => "links to a page, a named destination and a string in the name tree, plus remote, structure and chained links", || links::destinations(false);
    "link-area-partial" => "a link whose QuadPoints miss the last word and a wrapped link whose annotation misses the second line", || links::areas(false);
    "link-area-complete" => "a padded link and a wrapped link with an annotation for each visible line, plus clipped and off-page text", || links::areas(true);
    "link-color-similar" => "links in a text that only a dark blue tells from the black text around them: beside lines that are under and around the whole text, on two lines, and in a line that goes up the page", links::similar;
    "link-color-signs" => "links in a text that have another sign than a similar colour: a colour with more contrast, a line, a background, a border, another font, size or slant, and web addresses", links::with_signs;
    "link-color-elsewhere" => "links that have the colour of the text around them or no text around them: on a line of their own, in a list, in tables of contents, and in an index", links::elsewhere;
    "link-color-unstyled" => "external URI links with no visual cue distinguishing them from adjacent plain text: in a styled list, inline in prose, beside a section number, and wrapped across two lines", links::unstyled_in_list;
    "link-color-unstyled-controls" => "valid look-alikes for unstyled links: uniformly plain lists, internal GoTo cross-references, literal and wrapped URLs, bare domains, visible annotation borders, and custom /AP appearances", links::unstyled_in_list_controls;
}

fixtures! { place;
    "notice-pagination" => "a repeated running header in two pieces and an advancing page number, both marked as pagination artifacts without a subtype", || notices::pagination(false);
    "notice-pagination-named" => "the same running lines with the Header and Footer artifact subtypes", || notices::pagination(true);
    "notice-running-headers" => "eleven pages with a tagged running header and page number, and with titles, header cells of a table, links and a note that pages repeat for other reasons", notices::running_headers;
    "notice-running-headers-shifted" => "six pages whose alternating top-margin running header names the page number and shifts slightly in position across pages", notices::running_headers_shifted;
    "notice-page-number-single" => "a one-page document whose bottom margin tags an explicit Page 1 of 1 footer label", notices::single_page_label;
    "notice-page-number-bare" => "a one-page prose document with an isolated tagged bare page number in the outermost bottom margin", notices::single_page_bare_number;
    "notice-page-number-above-footer" => "a one-page prose document with a centered tagged bare page number directly above a short centered footer line", notices::single_page_number_above_footer;
    "notice-page-number-above-footer-controls" => "two-page valid look-alikes for bare bottom page numbers above another line: a centered digit above a sentence and a left-aligned digit above a left-aligned footer", notices::page_number_above_footer_controls;
    "notice-page-number-controls" => "two-page valid look-alikes for single-page pagination: mismatched totals, top bare digits, slash dates, same-baseline footnote numbers, and a digit inside a Code element", notices::page_number_controls;
    "notice-line-numbers" => "a page whose left-margin line numbers are tagged inside body paragraphs and list items instead of marked as artifacts", notices::line_numbers;
    "notice-line-numbers-controls" => "five pages of valid look-alikes for margin line numbers: artifacted transcript numbers, separate numbered form lines, hanging-indent capitalized items, table row indices, and Code line numbers", notices::line_numbers_controls;
    "notice-running-headers-controls" => "four pages with shifted non-page-number labels in the top margin that must not be flagged as running headers", notices::running_headers_controls;
    "notice-slide-title-continuation-controls" => "eight slides whose top-margin titles carry parenthesized sub-series counters or sit at 28 pt above a single 54 pt Roman numeral callout and smaller body prose", notices::slide_title_continuation_controls;
    "notice-slide-running-header" => "four slides with a smaller repeated top-margin section running header and a bottom footer whose parenthesized total matches the page count", notices::slide_running_header;
    "notice-two-page-running-header" => "a two-page document repeating an outermost top-margin running header alongside consecutive page numbers 152 and 153", || {
        let mut d = basic();
        for (page, num, body) in [
            (0, 152, "Daily discharge measurements recorded at the upstream gauging station."),
            (1, 153, "Monthly summary totals compiled for the water year across all stations."),
        ] {
            if page > 0 {
                d.add_page();
            }
            let header = d.elem(None, "P");
            d.text(header, page, 72.0, 752.0, 10.0, "SANTEE RIVER BASIN");
            d.draw(page, &format!("/Artifact BMC BT /F1 10 Tf 500 752 Td ({num}) Tj ET EMC"));
            d.para(None, page, 560.0, body);
        }
        d.finish()
    };
    "notice-two-page-running-header-controls" => "two-page margin look-alikes that must stay quiet: non-exclusive repeated numbers in a footer, year numbers beside a large title, and a Figure logo", || {
        let mut d = basic();
        for (page, year, num, body) in [
            (0, 2025, 1, "First page summary of account terms and schedule of fees."),
            (1, 2026, 2, "Second page summary of account terms and schedule of fees."),
        ] {
            if page > 0 {
                d.add_page();
            }
            let title = d.elem(None, "P");
            d.text(title, page, 72.0, 752.0, 18.0, "Quarterly Overview");
            d.draw(page, &format!("/Artifact BMC BT /F1 10 Tf 500 752 Td ({year}) Tj ET EMC"));
            let logo = d.elem(None, "Figure");
            d.set(logo, "Alt", text_string("Agency emblem"));
            d.set(logo, "A", dictionary! { "O" => "Layout", "BBox" => rect([72.0, 724.0, 140.0, 738.0]) });
            d.text(logo, page, 72.0, 726.0, 10.0, "ACME CORP");
            d.draw(page, &format!("/Artifact BMC BT /F1 10 Tf 500 726 Td ({num}) Tj ET EMC"));
            d.para(None, page, 560.0, body);
            let footer = d.elem(None, "P");
            d.text(footer, page, 72.0, 30.0, 10.0, "ABN 48 123 123 124");
        }
        d.finish()
    };
    "notice-first-lines" => "pages that begin with the same first line, which is no running header: below another title on each page, and below a running header that is an artifact", notices::same_first_lines;
    "notice-form-copies" => "four copies of a form, whose first line is no running header", notices::copies_of_a_form;
    "notice-scope-contradictory" => "a table with two header rows, of which the second has /Scope /Row, and a row whose header cell has /Scope /Column; a form in a table with an empty data cell", notices::contradictory_scopes;
    "notice-server-map" => "links with /IsMap true, with /IsMap false and without it", notices::server_maps;
    "media-films-and-sounds" => "films and sounds that wait for the reader: Screen annotations with clips, one of which names no type, a Movie, a Sound, and RichMedia; the same clip twice; a model in three dimensions", media::films_and_sounds;
    "media-starts-by-itself" => "films and sounds that start when the document or a page opens or an annotation can be seen, and one that stops then", media::starting;
    "type-names-hidden" => "custom types that a role map turns into paragraphs: four headings, of which one has a German name and leads there by another type, and two captions", type_names::hidden;
    "type-names-right" => "custom types with the names of headings and captions that are mapped right, stand for something else, have no text or a sentence, or are inside a Caption or a line", type_names::right;
    "threads-other-order" => "two threads of articles, of which one goes back to a column that the tags have before", media::threads_in_another_order;
    "threads-in-order" => "three threads of articles that leave columns out, but follow the tags", media::threads_in_order;
    "reading-order-sidebar" => "margin text read between later paragraphs on pages 1 and 2, and six plausible orders or layouts including a break for a figure", reading_order::sidebars;
    "reading-order-sidebar-box" => "a floating right-hand Sect callout box anchored mid-sequence between uniformly spaced single-line legend paragraphs", reading_order::sidebar_box;
    "reading-order-sidebar-box-controls" => "valid look-alikes for floating side boxes: box read after the legend, note aligned with line two, and box at a large section break", reading_order::sidebar_box_controls;
    "reading-order-upwards" => "three pages whose tags lead from the bottom to the top: a heading with paragraphs, a list, and lines on a page with /Rotate 90", reading_order::upwards;
    "reading-order-upwards-prose" => "a Part container holding five aligned multi-word prose lines tagged from bottom to top", || {
        let mut d = basic();
        let part = d.elem(None, "Part");
        for (y, text) in [
            (600.0, "shall remain with the designers in accordance with policy."),
            (616.0, "Figured dimensions and levels should be verified on site."),
            (632.0, "Any error or omission shall be reported before work begins."),
            (648.0, "Do not scale directly from this drawing to measure spans."),
            (664.0, "Copyright for all designs and drawings belongs to the firm."),
        ] {
            d.text(part, 0, 72.0, y, 10.0, text);
        }
        d.finish()
    };
    "reading-order-upwards-prose-controls" => "valid container layouts that must stay quiet: normal top-to-bottom Part prose, three short upward lines, upward short CAD room labels, and two-column top reset", || {
        let mut d = basic();
        // 1. Normal top-to-bottom prose in Part
        let p1 = d.elem(None, "Part");
        for (y, text) in [
            (720.0, "First line of normal top-to-bottom notes inside a Part."),
            (704.0, "Second line of normal top-to-bottom notes inside a Part."),
            (688.0, "Third line of normal top-to-bottom notes inside a Part."),
            (672.0, "Fourth line of normal top-to-bottom notes inside a Part."),
        ] {
            d.text(p1, 0, 72.0, y, 10.0, text);
        }
        // 2. Only 3 upward prose lines (below threshold of 4)
        let p2 = d.elem(None, "Part");
        for (y, text) in [
            (580.0, "Third note line placed below the others in this box."),
            (596.0, "Second note line placed above the third in this box."),
            (612.0, "First note line placed above the second in this box."),
        ] {
            d.text(p2, 0, 72.0, y, 10.0, text);
        }
        // 3. Upward short 2-word labels (e.g. room or diagram callouts)
        let p3 = d.elem(None, "Part");
        for (y, text) in [
            (460.0, "Room 101"),
            (476.0, "Room 102"),
            (492.0, "Room 103"),
            (508.0, "Room 104"),
            (524.0, "Room 105"),
        ] {
            d.text(p3, 0, 72.0, y, 10.0, text);
        }
        // 4. Two columns stepping up once from column 1 bottom to column 2 top
        let p4 = d.elem(None, "Part");
        d.text(p4, 0, 72.0, 380.0, 10.0, "First column top line with multiple words here.");
        d.text(p4, 0, 72.0, 364.0, 10.0, "First column bottom line with multiple words here.");
        d.text(p4, 0, 320.0, 380.0, 10.0, "Second column top line with multiple words here.");
        d.text(p4, 0, 320.0, 364.0, 10.0, "Second column bottom line with multiple words here.");
        d.finish()
    };
    "reading-order-upwards-diagram-controls" => "a vector diagram page whose tagged text blocks are all short underscore technical identifiers stays quiet for reading-order/upwards", || {
        let mut d = Doc::new();
        d.draw(0, "/Artifact BMC 0.2 0.5 0.8 rg 60 500 200 180 re f EMC");
        for (y, label) in [
            (520.0, "shape_in"),
            (560.0, "do_out"),
            (600.0, "na_1_in"),
            (640.0, "st_out"),
            (680.0, "st_1_out"),
            (720.0, "ellipse_in"),
        ] {
            let p = d.elem(None, "P");
            d.text(p, 0, 100.0, y, 10.0, label);
        }
        d.finish()
    };
    "reading-order-upwards-image-paras" => "five stacked Div-wrapped paragraphs containing single-line rasterized text images tagged from bottom to top", || {
        let mut d = basic();
        let sect = d.elem(None, "Sect");
        for y in [400.0_f32, 424.0, 448.0, 472.0, 496.0] {
            let box_el = d.elem(Some(sect), "Div");
            let p = d.elem(Some(box_el), "P");
            let mcid = d.mcid(p, 0);
            d.draw(
                0,
                &format!("/P <</MCID {mcid}>> BDC q 90 0 0 14 72 {y} cm BI /W 1 /H 1 /BPC 8 /CS /G ID \x00 EI Q EMC"),
            );
        }
        d.finish()
    };
    "reading-order-upwards-image-paras-controls" => "valid image-paragraph layouts that must stay quiet: top-to-bottom stack, upward Figure stack, and tall multi-line image paragraphs", || {
        let mut d = basic();
        // Page 1: top-to-bottom stack of single-line image paragraphs.
        let s1 = d.elem(None, "Sect");
        for y in [660.0_f32, 636.0, 612.0, 588.0, 564.0] {
            let box_el = d.elem(Some(s1), "Div");
            let p = d.elem(Some(box_el), "P");
            let mcid = d.mcid(p, 0);
            d.draw(
                0,
                &format!("/P <</MCID {mcid}>> BDC q 90 0 0 14 72 {y} cm BI /W 1 /H 1 /BPC 8 /CS /G ID \x00 EI Q EMC"),
            );
        }
        // Page 2: upward stack of Figure elements (not P).
        let pg2 = d.add_page();
        let s2 = d.elem(None, "Sect");
        for (i, y) in [400.0_f32, 424.0, 448.0, 472.0, 496.0].into_iter().enumerate() {
            let fig = d.elem(Some(s2), "Figure");
            d.set(fig, "Alt", text_string(&format!("Icon {}", i + 1)));
            d.set(fig, "A", dictionary! { "O" => "Layout", "BBox" => rect([72.0, y, 162.0, y + 14.0]) });
            let mcid = d.mcid(fig, pg2);
            d.draw(
                pg2,
                &format!("/Figure <</MCID {mcid}>> BDC q 90 0 0 14 72 {y} cm BI /W 1 /H 1 /BPC 8 /CS /G ID \x00 EI Q EMC"),
            );
        }
        // Page 3: upward stack of tall images (40 pt > 28 pt single-line threshold).
        let pg3 = d.add_page();
        let s3 = d.elem(None, "Sect");
        for y in [300.0_f32, 350.0, 400.0, 450.0, 500.0] {
            let p = d.elem(Some(s3), "P");
            let mcid = d.mcid(p, pg3);
            d.draw(
                pg3,
                &format!("/P <</MCID {mcid}>> BDC q 90 0 0 40 72 {y} cm BI /W 1 /H 1 /BPC 8 /CS /G ID \x00 EI Q EMC"),
            );
        }
        d.finish()
    };
    "reading-order-other" => "pages with columns, a box in the margin, a footer that comes first, a table, four boxes, and lines that run up the page, all in a good order", reading_order::other_orders;
    "reading-order-form-fields" => "four pages of forms whose fields are tagged out of order: fields before left labels, fields before above labels, a column of fields from bottom to top, and the same on a page with /Rotate 90", reading_order::form_fields;
    "reading-order-form-controls" => "four pages of forms in a good order: left labels, checkboxes with labels on the right, a push button, two columns, above labels with notes below, a table of fields, and decorative underlines", reading_order::form_controls;
    "reading-order-table-cells" => "two pages of tables whose rows tag cells out of left-to-right order: a last header tagged first, a last cell tagged after the first, a cell with a nested Span and border drawing, and a rotated table on a page with /Rotate 90", reading_order::table_cells;
    "reading-order-table-controls" => "valid look-alike tables: a standard LTR table with trailing spaces and an empty cell, a pure monotonic right-to-left table, a two-column table, a wrapped two-line TR, and a nested table", reading_order::table_controls;
    "reading-order-list-items" => "three pages of lists whose items jump upwards in the same column: an item read after a sibling's lower nested sub-list, swapped middle items, and swapped items on a page with /Rotate 90", reading_order::list_items;
    "reading-order-list-controls" => "valid look-alike lists: ordered nested list, two-column list, horizontal inline list, full-width opener with column siblings, and multi-page list", reading_order::list_controls;
    "reading-order-row-blocks" => "two pages with side-by-side non-table blocks tagged out of left-to-right order: four fee cards, a three-part banner, and three step blocks on a /Rotate 90 page", reading_order::row_blocks;
    "reading-order-row-blocks-controls" => "valid look-alike horizontal block layouts: LTR row, pure monotonic RTL row, two-column wrapped rows, right infobox beside NonStruct runs in one P, and tall sidebar between stacked column paragraphs", reading_order::row_blocks_controls;
    "reading-order-paired-columns" => "two pages where stacked right-hand descriptions are tagged before their matching left-hand row labels: split Step 1-4 badges and numbered 1-3 checklist labels", reading_order::paired_columns;
    "reading-order-paired-columns-controls" => "valid look-alike paired column layouts: interleaved step labels, standard two-column LTR reading order, wide-gutter multi-line margin notes, and a two-row pair", reading_order::paired_columns_controls;
    "reading-order-line-interrupted" => "two pages where a stacked narrow margin sidebar interrupts a single horizontal line between its left and right halves", reading_order::line_interrupted;
    "reading-order-line-interrupted-controls" => "valid look-alike layouts: sidebar tagged cleanly before a line, two-column flow ending at the same baseline, and scattered diagram boxes jumping upwards between same-y edge labels", reading_order::line_interrupted_controls;
    "reading-order-figure-section" => "a substantial Figure visually sitting between two tagged headings in the same column yet tagged after the later heading and its section body", reading_order::figure_section;
    "reading-order-figure-section-controls" => "valid figure placements: figure tagged in visual order between headings, top-of-page float above the first heading, and horizontally disjoint side-column figure", reading_order::figure_section_controls;
    "reading-order-labels-before-values" => "a compact Part container where six stacked uppercase field labels are all read before their larger values", reading_order::labels_before_values;
    "reading-order-labels-before-values-controls" => "valid field-block controls: interleaved label-value pairs, a single-row horizontal header strip, and uniform-size labels and values", reading_order::labels_before_values_controls;
    "reading-order-across" => "two columns that are tagged across: each row of the page as a paragraph, and all rows as one paragraph", reading_order::across_columns;
    "reading-order-across-three" => "three side-by-side contact columns tagged line by line across paragraphs instead of column by column", || {
        let mut d = basic();
        for (y, cols) in [
            (660.0, ["Alice Rivera", "Brian Patel", "Clara Gomez"]),
            (644.0, ["Program Lead", "Program Lead", "Program Lead"]),
            (628.0, ["555-0101 (office)", "555-0102 (office)", "555-0103 (office)"]),
            (612.0, ["alice@example.org", "brian@example.org", "clara@example.org"]),
        ] {
            let p = d.elem(None, "P");
            d.text(p, 0, 60.0, y, 12.0, cols[0]);
            d.text(p, 0, 230.0, y, 12.0, cols[1]);
            d.text(p, 0, 400.0, y, 12.0, cols[2]);
        }
        d.finish()
    };
    "reading-order-across-three-controls" => "valid three-part rows that must stay quiet: numeric table rows, yes/no question rows with fill-in blanks, and two-row signatures", || {
        let mut d = basic();
        for (y, cols) in [
            (660.0, ["Apples", "10", "20"]),
            (644.0, ["Oranges", "15", "25"]),
            (628.0, ["Pears", "12", "18"]),
        ] {
            let p = d.elem(None, "P");
            d.text(p, 0, 60.0, y, 12.0, cols[0]);
            d.text(p, 0, 230.0, y, 12.0, cols[1]);
            d.text(p, 0, 360.0, y, 12.0, cols[2]);
        }
        for (y, cols) in [
            (580.0, ["Did you complete the morning review?", "yes", "notes: _____"]),
            (564.0, ["Did you complete the evening review?", "no", "notes: _____"]),
            (548.0, ["Did you sign the log before leaving?", "yes", "notes: _____"]),
        ] {
            let p = d.elem(None, "P");
            d.text(p, 0, 60.0, y, 12.0, cols[0]);
            d.text(p, 0, 320.0, y, 12.0, cols[1]);
            d.text(p, 0, 400.0, y, 12.0, cols[2]);
        }
        for (y, cols) in [
            (500.0, ["Alice Rivera", "Brian Patel", "Clara Gomez"]),
            (484.0, ["Program Lead", "Program Lead", "Program Lead"]),
        ] {
            let p = d.elem(None, "P");
            d.text(p, 0, 60.0, y, 12.0, cols[0]);
            d.text(p, 0, 230.0, y, 12.0, cols[1]);
            d.text(p, 0, 400.0, y, 12.0, cols[2]);
        }
        d.finish()
    };
    "reading-order-across-other" => "rows with a gap that are read across for a good reason: names with their values, chapters with their pages, two lines for signatures, gaps that are not below each other, and rows far from each other; two columns in a good order", reading_order::beside_each_other;
    "reading-order-in-paragraph" => "paragraphs whose parts are in the wrong order: a line after the one below it, also on a page with /Rotate 90, and words of a line that come from its end to its start, also in a line that is slanted", paragraphs::wrong_order;
    "reading-order-in-paragraph-other" => "paragraphs in a good order: with a large initial letter, a raised number, a second column, single characters that go up the page, and Hebrew letters from the right to the left", paragraphs::right_order;
    "paragraph-text-split" => "sentences that go on in the next paragraph: on the next page, below a picture, on each line with single and with double spacing, and in the next column", paragraphs::split;
    "paragraph-text-split-comma" => "a short comma-terminated clause split across two centered paragraphs before its lowercase completing sentence", || {
        let mut d = basic();
        let p1 = d.elem(None, "P");
        d.text(p1, 0, 165.0, 620.0, 14.0, "If you already have the Reader app,");
        let p2 = d.elem(None, "P");
        d.text(p2, 0, 151.0, 600.0, 14.0, "click a file in this archive to view it.");
        d.finish()
    };
    "paragraph-text-split-comma-controls" => "valid short comma-terminated paragraphs that must stay quiet: salutation, uppercase continuation, short non-sentence fragment, and short line with room to fit", || {
        let mut d = basic();
        // 1. Short salutation (< 4 words)
        let a1 = d.elem(None, "P");
        d.text(a1, 0, 72.0, 700.0, 12.0, "Dear applicant,");
        let a2 = d.elem(None, "P");
        d.text(a2, 0, 72.0, 684.0, 12.0, "please return the signed form by Monday.");
        // 2. Comma followed by uppercase start
        let b1 = d.elem(None, "P");
        d.text(b1, 0, 165.0, 640.0, 14.0, "If you already have Reader 8,");
        let b2 = d.elem(None, "P");
        d.text(b2, 0, 151.0, 620.0, 14.0, "Click a file in this archive to view it.");
        // 3. Comma followed by a short non-sentence fragment
        let c1 = d.elem(None, "P");
        d.text(c1, 0, 165.0, 580.0, 14.0, "If you already have Reader 8,");
        let c2 = d.elem(None, "P");
        d.text(c2, 0, 151.0, 560.0, 14.0, "see page two");
        // 4. Short comma line with ample horizontal room for the next word
        let d1 = d.elem(None, "P");
        d.text(d1, 0, 72.0, 520.0, 12.0, "Before opening the file,");
        let d2 = d.elem(None, "P");
        d.text(d2, 0, 72.0, 504.0, 12.0, "check that all four attachments are included in the folder today.");
        d.finish()
    };
    "paragraph-text-other" => "paragraphs that do not go on: sentences that end, labels, short lines, a word between boxes, web addresses, an index, columns, and texts far below, in another size and in another part", paragraphs::whole;
    "paragraph-text-several" => "elements with two paragraphs that are further from each other than their lines, also with a single line above or below", paragraphs::several;
    "paragraph-text-bare-item" => "a paragraph ending a sentence before a wide gap and bare first item 1. triggers paragraph-text/several while uniform spacing, bare digits without punctuation, and unfinished clauses stay quiet", || {
        let mut d = basic();
        // Positive: sentence ending followed by wide gap (26 pt vs 14 pt leading) and bare "1.".
        let p1 = d.elem(None, "P");
        d.text(p1, 0, 72.0, 700.0, 11.0, "Please list all representatives involved in the pending");
        d.text(p1, 0, 72.0, 686.0, 11.0, "proceedings described in section 7.");
        d.text(p1, 0, 72.0, 660.0, 11.0, "1.");
        // Control 1: uniform spacing (14 pt throughout) before "1.".
        let p2 = d.elem(None, "P");
        d.text(p2, 0, 72.0, 600.0, 11.0, "Please review the instructions on the left.");
        d.text(p2, 0, 72.0, 586.0, 11.0, "Complete every required box below.");
        d.text(p2, 0, 72.0, 572.0, 11.0, "1.");
        // Control 2: wide gap before bare unpunctuated digit "1" (not "1.").
        let p3 = d.elem(None, "P");
        d.text(p3, 0, 72.0, 520.0, 11.0, "Summary totals are compiled each quarter.");
        d.text(p3, 0, 72.0, 506.0, 11.0, "See the appendix for historical figures.");
        d.text(p3, 0, 72.0, 480.0, 11.0, "1");
        // Control 3: wide gap after unfinished clause (comma, no sentence ending) before "1.".
        let p4 = d.elem(None, "P");
        d.text(p4, 0, 72.0, 430.0, 11.0, "List the following records carefully,");
        d.text(p4, 0, 72.0, 416.0, 11.0, "including the first docket entry,");
        d.text(p4, 0, 72.0, 390.0, 11.0, "1.");
        d.finish()
    };
    "paragraph-text-hanging-indent" => "hanging-indent entries merged into one P trigger paragraph-text/several while normal first-line indents, centered lines, and separate P elements stay quiet", || {
        let mut d = basic();
        // Positive: hanging-indent entries merged in one P without extra vertical spacing.
        let p1 = d.elem(None, "P");
        d.text(p1, 0, 108.0, 700.0, 11.0, "Journal of Regional Studies, 14(2), 45-62.");
        d.text(p1, 0, 72.0, 684.0, 11.0, "Miller, R. T. and Chen, L. (2021). Community transit access");
        d.text(p1, 0, 108.0, 668.0, 11.0, "and commuter outcomes across mid-sized cities.");
        // Control 1: standard first-line indented paragraph (line 3 stays flush left).
        let p2 = d.elem(None, "P");
        d.text(p2, 0, 108.0, 610.0, 11.0, "This opening sentence uses a first-line indent.");
        d.text(p2, 0, 72.0, 594.0, 11.0, "The second sentence begins at the left margin and wraps");
        d.text(p2, 0, 72.0, 578.0, 11.0, "back to the same left margin on the third line.");
        // Control 2: centered lines where a wide middle line wraps a short centered sentence.
        let p3 = d.elem(None, "P");
        d.text(p3, 0, 180.0, 520.0, 11.0, "Annual Autumn Lecture Series.");
        d.text(p3, 0, 110.0, 504.0, 11.0, "Presented by the Civic Design Council at the Main Hall");
        d.text(p3, 0, 180.0, 488.0, 11.0, "starting promptly at seven.");
        // Control 3: properly separated hanging-indent P elements.
        let p4 = d.elem(None, "P");
        d.text(p4, 0, 72.0, 430.0, 11.0, "Adams, K. (2020). Urban water storage in arid");
        d.text(p4, 0, 108.0, 414.0, 11.0, "municipal basins across the southwest.");
        let p5 = d.elem(None, "P");
        d.text(p5, 0, 72.0, 398.0, 11.0, "Baker, M. (2022). Stormwater recharge networks");
        d.text(p5, 0, 108.0, 382.0, 11.0, "in coastal residential districts.");
        d.finish()
    };
    "paragraph-text-several-in-parts" => "texts of several paragraphs in other elements than P: in a Sect, in a type that is not standard and goes on on the next page, in an LBody with a raised number, and in a Div with Japanese text", paragraphs::several_in_parts;
    "paragraph-text-one" => "elements with one paragraph: a sentence that goes on or has no end before a larger distance, lines with the same or nearly the same distance, only three lines, and a note in smaller type", paragraphs::one;
    "paragraph-text-in-table" => "table data cells with a sentence split across P elements and cells holding two paragraphs in a single P or directly in a TD", paragraphs::in_table;
    "paragraph-text-in-table-controls" => "valid look-alike table cells: multi-line TH, adjacent rows whose cells must not pair, non-sentence citation lists, and separate complete P elements", paragraphs::in_table_controls;
    "paragraph-text-question-list" => "single paragraphs holding four or more stacked standalone questions, with and without a trailing response column", paragraphs::question_list;
    "paragraph-text-question-list-controls" => "valid look-alikes for stacked questions: three stacked questions, wrapped multi-line prose with questions, and separate paragraphs per question", paragraphs::question_list_controls;
    "paragraph-text-checkbox-break" => "a single P element combining a field hint sentence with an outdented bold checkbox option label beside a Btn checkbox widget", || {
        let mut d = Doc::new();
        let bold = text_contrast::named_font(&mut d, "PaveBox-Bold", 700);
        d.add_font(0, "B", bold);
        let h1 = d.elem(None, "H1");
        d.text_in(h1, 0, "B", 72.0, 740.0, 14.0, &pdf_str("Contact Form"));
        let p = d.elem(None, "P");
        d.text_in(p, 0, "F1", 185.0, 500.0, 11.0, &pdf_str("Use 10+4 ZIP code format."));
        d.text_in(p, 0, "B", 144.0, 480.0, 11.0, &pdf_str("Screen reader user"));
        let form = d.elem(None, "Form");
        let cb = dictionary! {
            "Subtype" => "Widget",
            "FT" => "Btn",
            "T" => text_string("sr_user"),
            "TU" => text_string("Screen reader user"),
            "Rect" => rect([124.0, 478.0, 138.0, 492.0]),
            "F" => 4,
        };
        let id = d.annot(0, cb, Some(form));
        d.fields.push(id.into());
        d.finish()
    };
    "paragraph-text-checkbox-controls" => "valid checkbox-label paragraphs that must stay quiet: wrapped two-line checkbox label, colon-ended lead-in before checkbox, separate P elements, and sentence above push button", || {
        let mut d = Doc::new();
        let bold = text_contrast::named_font(&mut d, "PaveBox-Bold", 700);
        d.add_font(0, "B", bold);
        let h1 = d.elem(None, "H1");
        d.text_in(h1, 0, "B", 72.0, 740.0, 14.0, &pdf_str("Control Cases"));
        // 1. Wrapped two-line checkbox label (checkbox beside line 1, not line 2).
        let p1 = d.elem(None, "P");
        d.text_in(p1, 0, "F1", 100.0, 660.0, 11.0, &pdf_str("Receive email updates about new notices."));
        d.text_in(p1, 0, "F1", 100.0, 644.0, 11.0, &pdf_str("Optional frequency preference"));
        let f1 = d.elem(None, "Form");
        let cb1 = dictionary! {
            "Subtype" => "Widget", "FT" => "Btn",
            "T" => text_string("opt1"), "TU" => text_string("Receive email updates"),
            "Rect" => rect([80.0, 658.0, 94.0, 672.0]), "F" => 4,
        };
        let id1 = d.annot(0, cb1, Some(f1));
        d.fields.push(id1.into());
        // 2. Colon-ended lead-in before checkbox option.
        let p2 = d.elem(None, "P");
        d.text_in(p2, 0, "F1", 100.0, 590.0, 11.0, &pdf_str("Choose the notification format:"));
        d.text_in(p2, 0, "B", 100.0, 570.0, 11.0, &pdf_str("Plain text"));
        let f2 = d.elem(None, "Form");
        let cb2 = dictionary! {
            "Subtype" => "Widget", "FT" => "Btn",
            "T" => text_string("opt2"), "TU" => text_string("Plain text"),
            "Rect" => rect([80.0, 568.0, 94.0, 582.0]), "F" => 4,
        };
        let id2 = d.annot(0, cb2, Some(f2));
        d.fields.push(id2.into());
        // 3. Separate P elements for hint and checkbox label.
        let p3a = d.elem(None, "P");
        d.text_in(p3a, 0, "F1", 185.0, 510.0, 11.0, &pdf_str("Use 10+4 ZIP code format."));
        let p3b = d.elem(None, "P");
        d.text_in(p3b, 0, "B", 144.0, 490.0, 11.0, &pdf_str("Screen reader user"));
        let f3 = d.elem(None, "Form");
        let cb3 = dictionary! {
            "Subtype" => "Widget", "FT" => "Btn",
            "T" => text_string("opt3"), "TU" => text_string("Screen reader user"),
            "Rect" => rect([124.0, 488.0, 138.0, 502.0]), "F" => 4,
        };
        let id3 = d.annot(0, cb3, Some(f3));
        d.fields.push(id3.into());
        // 4. Push button (Ff bit 17 = 65536), not a checkbox.
        let p4 = d.elem(None, "P");
        d.text_in(p4, 0, "F1", 185.0, 430.0, 11.0, &pdf_str("Review entries before sending."));
        d.text_in(p4, 0, "B", 144.0, 410.0, 11.0, &pdf_str("Submit form"));
        let f4 = d.elem(None, "Form");
        let btn = dictionary! {
            "Subtype" => "Widget", "FT" => "Btn", "Ff" => 65536,
            "T" => text_string("submit_btn"), "TU" => text_string("Submit form"),
            "Rect" => rect([124.0, 408.0, 138.0, 422.0]), "F" => 4,
        };
        let id4 = d.annot(0, btn, Some(f4));
        d.fields.push(id4.into());
        d.finish()
    };
    "note-text-several" => "single Note elements holding multiple consecutive footnotes: superscript notes with a trailing blank paragraph, a multi-page Endnote spanning two pages, and plain-size punctuated notes", notes::several;
    "note-text-controls" => "valid single-note look-alikes: single note, multi-paragraph note, separated Notes, Note with explicit Lbl and sub-list, numbered sub-lists inside a note, unnumbered intro, years, and numeric prose", notes::controls;
    "note-tagging-untagged" => "untagged footnotes tagged as plain paragraphs below matching superscript callouts: a smaller-font colon-separated note and a lower-half superscript note", notes::untagged;
    "note-tagging-table" => "sequential footnotes tagged as consecutive table rows with a wrapped continuation row below matching superscript callouts", notes::untagged_in_table;
    "note-tagging-controls" => "valid look-alikes for untagged footnotes: properly tagged Note, scientific unit exponent m^2, and numbered steps where neighbouring items lack superscript callouts", notes::untagged_controls;
    "decorative-text" => "decorative lines of repeated underscores and dashes, an inline underscore fill-in blank, and both inline and standalone dot leaders tagged as text", || {
        let mut d = basic();
        d.para(None, 0, 680.0, "____________________");
        d.para(None, 0, 650.0, "--------------------");
        d.para(None, 0, 620.0, "Signature: ________________");
        d.para(None, 0, 590.0, "1. Overview . . . . . . . . . . 4");
        d.para(None, 0, 560.0, "..............");
        d.finish()
    };
    "decorative-text-controls" => "valid look-alikes for decorative text: repeated punctuation in Code and Artifact, an element with ActualText replacement, short rules, equals banners, normal ellipses, and multi-line ellipses", || {
        let mut d = basic();
        let code = d.elem(None, "Code");
        d.text(code, 0, 72.0, 680.0, 12.0, "________________");
        d.text(code, 0, 72.0, 662.0, 12.0, "................");
        d.artifact_text(0, 72.0, 640.0, "________________");
        d.artifact_text(0, 72.0, 622.0, ". . . . . . . . . .");
        let replaced = d.para(None, 0, 600.0, "____________________");
        d.set(replaced, "ActualText", text_string("Signature line"));
        d.para(None, 0, 576.0, "Short rule ----- and _____ ok.");
        d.para(None, 0, 552.0, "================");
        d.para(None, 0, 528.0, "Wait... value is 3.14159265.");
        let multi = d.elem(None, "P");
        d.text(multi, 0, 72.0, 504.0, 12.0, "Line one...");
        d.text(multi, 0, 72.0, 488.0, 12.0, "....line two.");
        d.finish()
    };
    "spaced-text-letters" => "words broken into separated single letters: an upright vertical margin banner and a horizontally spaced uppercase heading", || {
        let mut d = basic();
        let vertical = d.elem(None, "P");
        for (i, ch) in "CONFIDENTIAL".chars().enumerate() {
            let y = 700.0 - (i as f32) * 14.0;
            d.text(vertical, 0, 30.0, y, 10.0, &ch.to_string());
        }
        d.para(None, 0, 620.0, "C R O S S   R E F E R E N C E");
        d.finish()
    };
    "spaced-text-letters-controls" => "valid look-alikes for spaced letters: 90-degree rotated single-glyph runs touching along the baseline, alphabetical and weekday bars, short initials, Code, and ActualText replacement", || {
        let mut d = basic();
        // 90-degree clockwise rotated text painted one glyph per Tj touching along -Y.
        let rotated = d.elem(None, "P");
        let mcid = d.mcid(rotated, 0);
        let mut ops = format!("/P <</MCID {mcid}>> BDC BT /F1 12 Tf ");
        let mut y = 680.0;
        for ch in "Option".chars() {
            ops.push_str(&format!("0 -1 1 0 360 {y:.2} Tm {} Tj ", pdf_str(&ch.to_string())));
            y -= 6.0;
        }
        ops.push_str("ET EMC");
        d.draw(0, &ops);
        d.para(None, 0, 640.0, "A B C D E F G H");
        d.para(None, 0, 616.0, "S M T W T F S");
        d.para(None, 0, 592.0, "U S A");
        let code = d.elem(None, "Code");
        d.text(code, 0, 72.0, 568.0, 12.0, "C O N F I D E N T I A L");
        let replaced = d.para(None, 0, 544.0, "C O N F I D E N T I A L");
        d.set(replaced, "ActualText", text_string("CONFIDENTIAL"));
        d.finish()
    };
    "struck-text-unmarked" => "tagged prose visually struck out without replacement text: a stroked artifact strike, a filled-rectangle strike, and a final-line strike after the last text leaf", || {
        let mut d = basic();
        // 1. Mid-page stroked strikethrough over the leading words of a tagged paragraph.
        d.para(None, 0, 620.0, "Old policy wording stays visible.");
        d.draw(0, "/Artifact BMC q 0.8 w 0 G 72 623.6 m 201.6 623.6 l S Q EMC");
        // 2. Filled thin rectangle strikethrough inside a tagged paragraph.
        let p2 = d.elem(None, "P");
        d.text(p2, 0, 72.0, 590.0, 12.0, "Retired fee schedule");
        let mcid2 = d.mcid(p2, 0);
        d.draw(0, &format!("/P <</MCID {mcid2}>> BDC q 0 g 72 593.2 144 0.8 re f Q EMC"));
        // 3. Last-line strikethrough painted after the last text leaf on the page.
        d.para(None, 0, 560.0, "Deprecated notice");
        d.draw(0, "/Artifact BMC q 0.8 w 0 G 72 563.6 m 194.4 563.6 l S Q EMC");
        d.finish()
    };
    "struck-text-controls" => "valid look-alikes for struck-out text: underline, overline, element and span ActualText replacements, Code and Artifact exclusions, wide divider overhang, hatched lines, short two-letter strike, and background rule drawn before text", || {
        let mut d = basic();
        // 1. Underline (below vertical middle).
        d.para(None, 0, 620.0, "Underlined addition");
        d.draw(0, "/Artifact BMC q 0.8 w 0 G 72 618.8 m 208.8 618.8 l S Q EMC");
        // 2. Overline (above vertical middle).
        d.para(None, 0, 596.0, "Overlined title");
        d.draw(0, "/Artifact BMC q 0.8 w 0 G 72 604.8 m 180 604.8 l S Q EMC");
        // 3. Element-level /ActualText replacement.
        let replaced = d.para(None, 0, 572.0, "Former wording");
        d.set(replaced, "ActualText", text_string("Deleted: Former wording"));
        d.draw(0, "/Artifact BMC q 0.8 w 0 G 72 575.6 m 172.8 575.6 l S Q EMC");
        // 4. Marked-content /ActualText replacement on Span.
        let span_p = d.elem(None, "P");
        let span = d.elem(Some(span_p), "Span");
        let span_mcid = d.mcid(span, 0);
        d.draw(
            0,
            &format!("/Span <</MCID {span_mcid} /ActualText (Deleted wording)>> BDC BT /F1 12 Tf 72 548 Td (Removed text) Tj ET EMC"),
        );
        d.draw(0, "/Artifact BMC q 0.8 w 0 G 72 551.6 m 158.4 551.6 l S Q EMC");
        // 5. Excluded roles: Code and Artifact.
        let code = d.elem(None, "Code");
        d.text(code, 0, 72.0, 524.0, 12.0, "old_value = 0");
        d.draw(0, "/Artifact BMC q 0.8 w 0 G 72 527.6 m 165.6 527.6 l S Q EMC");
        d.draw(
            0,
            "/Artifact <</Type /Pagination /Subtype /Watermark>> BDC BT /F1 12 Tf 72 500 Td (Draft stamp) Tj ET EMC",
        );
        d.draw(0, "/Artifact BMC q 0.8 w 0 G 72 503.6 m 151.2 503.6 l S Q EMC");
        // 6. Full-width horizontal divider rule overhanging far past short text.
        d.para(None, 0, 476.0, "Short");
        d.draw(0, "/Artifact BMC q 0.8 w 0 G 72 479.6 m 480 479.6 l S Q EMC");
        // 7. Hatched pattern (three distinct horizontal lines crossing the text).
        d.para(None, 0, 452.0, "Hatched sample");
        d.draw(0, "/Artifact BMC q 0.5 w 0 G 72 454.2 m 172.8 454.2 l S Q EMC");
        d.draw(0, "/Artifact BMC q 0.5 w 0 G 72 455.6 m 172.8 455.6 l S Q EMC");
        d.draw(0, "/Artifact BMC q 0.5 w 0 G 72 457.0 m 172.8 457.0 l S Q EMC");
        // 8. Fewer than three alphabetic characters struck.
        d.para(None, 0, 428.0, "No");
        d.draw(0, "/Artifact BMC q 0.8 w 0 G 72 431.6 m 86.4 431.6 l S Q EMC");
        // 9. Background line drawn before the text leaf.
        d.draw(0, "/Artifact BMC q 0.8 w 0 G 72 407.6 m 180 407.6 l S Q EMC");
        d.para(None, 0, 404.0, "Background line");
        d.finish()
    };
    "drawn-checkbox-no-alternative" => "inline check boxes drawn as shapes inside tagged text elements without form fields or text alternatives: diagonal X strokes, checkmark polyline, hollow cutout fill with inset mark, and vertically aligned sibling paragraphs", || {
        let mut d = basic();
        // 1. Same paragraph: stroked squares with diagonal X strokes inside one box.
        let p1 = d.elem(None, "P");
        d.text(p1, 0, 72.0, 624.0, 12.0, "Gender:");
        let m1 = d.mcid(p1, 0);
        d.draw(0, &format!("/P <</MCID {m1}>> BDC q 0.8 w 0 G 140 624 10 10 re S Q EMC"));
        d.text(p1, 0, 155.0, 624.0, 12.0, "Female");
        let m2 = d.mcid(p1, 0);
        d.draw(
            0,
            &format!("/P <</MCID {m2}>> BDC q 0.8 w 0 G 215 624 10 10 re S 215 624 m 225 634 l S 215 634 m 225 624 l S Q EMC"),
        );
        d.text(p1, 0, 230.0, 624.0, 12.0, "Male");

        // 2. Same paragraph: stroked squares with a 3-point checkmark stroke.
        let p2 = d.elem(None, "P");
        let m3 = d.mcid(p2, 0);
        d.draw(
            0,
            &format!("/P <</MCID {m3}>> BDC q 0.8 w 0 G 72 588 10 10 re S 74 593 m 76.5 590 l 81 596.5 l S Q EMC"),
        );
        d.text(p2, 0, 88.0, 588.0, 12.0, "Yes");
        let m4 = d.mcid(p2, 0);
        d.draw(0, &format!("/P <</MCID {m4}>> BDC q 0.8 w 0 G 126 588 10 10 re S Q EMC"));
        d.text(p2, 0, 142.0, 588.0, 12.0, "No   Notify applicant?");

        // 3. Same paragraph: hollow even-odd cutout squares with an inset filled check mark.
        let p3 = d.elem(None, "P");
        let m5 = d.mcid(p3, 0);
        d.draw(
            0,
            &format!("/P <</MCID {m5}>> BDC q 0 g 72 552 10 10 re 73 553 8 8 re f* 74.5 554.5 5 5 re f Q EMC"),
        );
        d.text(p3, 0, 88.0, 552.0, 12.0, "Approved");
        let m6 = d.mcid(p3, 0);
        d.draw(
            0,
            &format!("/P <</MCID {m6}>> BDC q 0 g 168 552 10 10 re 169 553 8 8 re f* Q EMC"),
        );
        d.text(p3, 0, 184.0, 552.0, 12.0, "Denied");

        // 4. Vertically aligned sibling paragraphs with 4-segment stroked check boxes.
        let p4 = d.elem(None, "P");
        let m7 = d.mcid(p4, 0);
        d.draw(
            0,
            &format!("/P <</MCID {m7}>> BDC q 0.8 w 0 G 72 504 m 82 504 l S 72 514 m 82 514 l S 72 504 m 72 514 l S 82 504 m 82 514 l S 72 504 m 82 514 l S 72 514 m 82 504 l S Q EMC"),
        );
        d.text(p4, 0, 88.0, 504.0, 12.0, "Full-time");
        let p5 = d.elem(None, "P");
        let m8 = d.mcid(p5, 0);
        d.draw(
            0,
            &format!("/P <</MCID {m8}>> BDC q 0.8 w 0 G 72 482 m 82 482 l S 72 492 m 82 492 l S 72 482 m 72 492 l S 82 482 m 82 492 l S Q EMC"),
        );
        d.text(p5, 0, 88.0, 482.0, 12.0, "Part-time");
        d.finish()
    };
    "drawn-checkbox-controls" => "valid look-alikes for drawn check boxes: Figure with Alt, Span with ActualText, interactive Btn widget annotations, unchecked decorative square bullets, and boxed letters", || {
        let mut d = basic();
        // 1. Drawn check boxes properly tagged as Figures with /Alt and /BBox.
        let p1 = d.elem(None, "P");
        d.text(p1, 0, 72.0, 624.0, 12.0, "Status:");
        let fig1 = d.elem(Some(p1), "Figure");
        d.set(fig1, "Alt", text_string("Checked"));
        d.set(
            fig1,
            "A",
            dictionary! { "O" => "Layout", "Placement" => "Inline", "BBox" => rect([130.0, 624.0, 140.0, 634.0]) },
        );
        let fm1 = d.mcid(fig1, 0);
        d.draw(
            0,
            &format!("/Figure <</MCID {fm1}>> BDC q 0.8 w 0 G 130 624 10 10 re S 130 624 m 140 634 l S 130 634 m 140 624 l S Q EMC"),
        );
        d.text(p1, 0, 146.0, 624.0, 12.0, "Active");
        let fig2 = d.elem(Some(p1), "Figure");
        d.set(fig2, "Alt", text_string("Unchecked"));
        d.set(
            fig2,
            "A",
            dictionary! { "O" => "Layout", "Placement" => "Inline", "BBox" => rect([204.0, 624.0, 214.0, 634.0]) },
        );
        let fm2 = d.mcid(fig2, 0);
        d.draw(0, &format!("/Figure <</MCID {fm2}>> BDC q 0.8 w 0 G 204 624 10 10 re S Q EMC"));
        d.text(p1, 0, 220.0, 624.0, 12.0, "Inactive");

        // 2. Drawn check boxes inside Span elements carrying /ActualText.
        let p2 = d.elem(None, "P");
        let sp1 = d.elem(Some(p2), "Span");
        d.set(sp1, "ActualText", text_string("Checked: "));
        let sm1 = d.mcid(sp1, 0);
        d.draw(
            0,
            &format!("/Span <</MCID {sm1}>> BDC q 0.8 w 0 G 72 588 10 10 re S 72 588 m 82 598 l S 72 598 m 82 588 l S Q EMC"),
        );
        d.text(p2, 0, 88.0, 588.0, 12.0, "Yes");
        let sp2 = d.elem(Some(p2), "Span");
        d.set(sp2, "ActualText", text_string("Unchecked: "));
        let sm2 = d.mcid(sp2, 0);
        d.draw(0, &format!("/Span <</MCID {sm2}>> BDC q 0.8 w 0 G 126 588 10 10 re S Q EMC"));
        d.text(p2, 0, 142.0, 588.0, 12.0, "No");

        // 3. Stroked boxes backed by interactive /Btn Widget form fields.
        let p3 = d.elem(None, "P");
        let wm1 = d.mcid(p3, 0);
        d.draw(
            0,
            &format!("/P <</MCID {wm1}>> BDC q 0.8 w 0 G 72 552 10 10 re S 72 552 m 82 562 l S 72 562 m 82 552 l S Q EMC"),
        );
        let form1 = d.elem(Some(p3), "Form");
        let ap1 = d.d.add_object(Stream::new(
            dictionary! { "Type" => "XObject", "Subtype" => "Form", "BBox" => rect([0.0, 0.0, 10.0, 10.0]) },
            b"q 0.8 w 0 G 0 0 10 10 re S 0 0 m 10 10 l S 0 10 m 10 0 l S Q".to_vec(),
        ));
        let w1 = d.annot(
            0,
            dictionary! {
                "Subtype" => "Widget", "FT" => "Btn", "T" => text_string("opt_a"),
                "TU" => text_string("Option A"), "F" => 4,
                "Rect" => rect([72.0, 552.0, 82.0, 562.0]),
                "AP" => dictionary! { "N" => dictionary! { "Yes" => ap1 } },
                "AS" => "Yes", "V" => "Yes",
            },
            Some(form1),
        );
        d.fields.push(w1.into());
        d.text(p3, 0, 88.0, 552.0, 12.0, "Option A");
        let wm2 = d.mcid(p3, 0);
        d.draw(0, &format!("/P <</MCID {wm2}>> BDC q 0.8 w 0 G 168 552 10 10 re S Q EMC"));
        let form2 = d.elem(Some(p3), "Form");
        let ap2 = d.d.add_object(Stream::new(
            dictionary! { "Type" => "XObject", "Subtype" => "Form", "BBox" => rect([0.0, 0.0, 10.0, 10.0]) },
            b"q 0.8 w 0 G 0 0 10 10 re S Q".to_vec(),
        ));
        let w2 = d.annot(
            0,
            dictionary! {
                "Subtype" => "Widget", "FT" => "Btn", "T" => text_string("opt_b"),
                "TU" => text_string("Option B"), "F" => 4,
                "Rect" => rect([168.0, 552.0, 178.0, 562.0]),
                "AP" => dictionary! { "N" => dictionary! { "Off" => ap2 } },
                "AS" => "Off", "V" => "Off",
            },
            Some(form2),
        );
        d.fields.push(w2.into());
        d.text(p3, 0, 184.0, 552.0, 12.0, "Option B");

        // 4. All-unchecked hollow squares (decorative square markers without state contrast).
        let p4 = d.elem(None, "P");
        let um1 = d.mcid(p4, 0);
        d.draw(0, &format!("/P <</MCID {um1}>> BDC q 0.8 w 0 G 72 516 10 10 re S Q EMC"));
        d.text(p4, 0, 88.0, 516.0, 12.0, "Item one");
        let um2 = d.mcid(p4, 0);
        d.draw(0, &format!("/P <</MCID {um2}>> BDC q 0.8 w 0 G 168 516 10 10 re S Q EMC"));
        d.text(p4, 0, 184.0, 516.0, 12.0, "Item two");

        // 5. Boxed text letters/numerals (real text inside squares, not silent drawings).
        let p5 = d.elem(None, "P");
        let bm1 = d.mcid(p5, 0);
        d.draw(0, &format!("/P <</MCID {bm1}>> BDC q 0.8 w 0 G 72 480 12 12 re S 72 480 m 84 492 l S Q EMC"));
        d.text(p5, 0, 74.5, 482.0, 9.0, "X");
        d.text(p5, 0, 90.0, 480.0, 12.0, "Code A");
        let bm2 = d.mcid(p5, 0);
        d.draw(0, &format!("/P <</MCID {bm2}>> BDC q 0.8 w 0 G 168 480 12 12 re S Q EMC"));
        d.text(p5, 0, 171.0, 482.0, 9.0, "1");
        d.text(p5, 0, 186.0, 480.0, 12.0, "Code B");
        d.finish()
    };
    "drawn-icon-stacked-glyphs" => "three composite icons built from overlapping symbol glyphs tagged as separate text elements instead of a Figure (warning triangle with exclamation mark and CAUTION label, hollow circle with interior letter, and solid circle with contrasting mark inside a table cell)", || {
        let mut d = basic();
        let sym_font = d.type0_font(Some(name("Identity")));
        d.add_font(0, "S1", sym_font);
        let cmap = concat!(
            "/CIDInit /ProcSet findresource begin 12 dict begin begincmap /CMapName /Pave-Icon def /CMapType 2 def\n",
            "1 begincodespacerange <0000> <FFFF> endcodespacerange\n",
            "3 beginbfchar <0003> <25B2> <0004> <25CB> <0005> <25CF> endbfchar\n",
            "endcmap CMapName currentdict /CMap defineresource pop end end"
        );
        let tu = d
            .d
            .add_object(Stream::new(dictionary! {}, cmap.as_bytes().to_vec()));
        d.d.get_dictionary_mut(sym_font).unwrap().set("ToUnicode", tu);

        // 1. Solid black triangle ▲ + contrasting white ! in separate P tags + CAUTION label below.
        let p_tri = d.elem(None, "P");
        let m_tri = d.mcid(p_tri, 0);
        d.draw(
            0,
            &format!("/P <</MCID {m_tri}>> BDC q 0 g BT /S1 24 Tf 72 590 Td <0003> Tj ET Q EMC"),
        );
        let p_bang = d.elem(None, "P");
        let m_bang = d.mcid(p_bang, 0);
        d.draw(
            0,
            &format!("/P <</MCID {m_bang}>> BDC q 1 g BT /F1 10 Tf 76 595 Td (!) Tj ET Q EMC"),
        );
        let p_cap = d.elem(None, "P");
        let m_cap = d.mcid(p_cap, 0);
        d.draw(
            0,
            &format!("/P <</MCID {m_cap}>> BDC q 0 g BT /F1 4.5 Tf 70 579 Td (CAUTION) Tj ET Q EMC"),
        );
        let p_body = d.elem(None, "P");
        d.text(
            p_body,
            0,
            110.0,
            594.0,
            11.0,
            "Verify every field before submitting.",
        );

        // 2. Stroked hollow circle ○ + black "i" painted inside it in a separate P (no caption).
        let p_ring = d.elem(None, "P");
        let m_ring = d.mcid(p_ring, 0);
        d.draw(
            0,
            &format!("/P <</MCID {m_ring}>> BDC q 0 G 0.5 w BT /S1 24 Tf 1 Tr 72 530 Td <0004> Tj ET Q EMC"),
        );
        let p_info = d.elem(None, "P");
        let m_info = d.mcid(p_info, 0);
        d.draw(
            0,
            &format!("/P <</MCID {m_info}>> BDC q 0 g BT /F1 10 Tf 76 535 Td (i) Tj ET Q EMC"),
        );

        // 3. Solid black circle ● + contrasting white "?" inside a tagged table cell.
        let tbl = d.elem(None, "Table");
        let tr0 = d.elem(Some(tbl), "TR");
        let th0 = d.elem(Some(tr0), "TH");
        d.set(th0, "A", dictionary! { "O" => "Table", "Scope" => "Column" });
        d.text(th0, 0, 72.0, 480.0, 11.0, "Icon");
        let th1 = d.elem(Some(tr0), "TH");
        d.set(th1, "A", dictionary! { "O" => "Table", "Scope" => "Column" });
        d.text(th1, 0, 140.0, 480.0, 11.0, "Meaning");
        let tr1 = d.elem(Some(tbl), "TR");
        let td0 = d.elem(Some(tr1), "TD");
        let p_dot = d.elem(Some(td0), "P");
        let m_dot = d.mcid(p_dot, 0);
        d.draw(
            0,
            &format!("/P <</MCID {m_dot}>> BDC q 0 g BT /S1 24 Tf 72 440 Td <0005> Tj ET Q EMC"),
        );
        let p_q = d.elem(Some(td0), "P");
        let m_q = d.mcid(p_q, 0);
        d.draw(
            0,
            &format!("/P <</MCID {m_q}>> BDC q 1 g BT /F1 10 Tf 76 445 Td (?) Tj ET Q EMC"),
        );
        let td1 = d.elem(Some(tr1), "TD");
        d.text(td1, 0, 140.0, 446.0, 11.0, "Help information");
        d.finish()
    };
    "drawn-icon-controls" => "valid look-alikes for stacked glyph icons: wrapped in a Figure with Alt, given ActualText, backdrop marked as Artifact, symbol placed beside text without overlapping, and ordinary letter backdrop", || {
        let mut d = basic();
        let sym_font = d.type0_font(Some(name("Identity")));
        d.add_font(0, "S1", sym_font);
        let cmap = concat!(
            "/CIDInit /ProcSet findresource begin 12 dict begin begincmap /CMapName /Pave-IconCtrl def /CMapType 2 def\n",
            "1 begincodespacerange <0000> <FFFF> endcodespacerange\n",
            "2 beginbfchar <0003> <25B2> <0005> <25CF> endbfchar\n",
            "endcmap CMapName currentdict /CMap defineresource pop end end"
        );
        let tu = d
            .d
            .add_object(Stream::new(dictionary! {}, cmap.as_bytes().to_vec()));
        d.d.get_dictionary_mut(sym_font).unwrap().set("ToUnicode", tu);

        // 1. Stacked glyphs properly wrapped inside a Figure with /Alt and /BBox.
        let fig = d.elem(None, "Figure");
        d.set(fig, "Alt", text_string("Caution"));
        d.set(
            fig,
            "A",
            dictionary! { "O" => "Layout", "BBox" => rect([72.0, 584.0, 96.0, 616.0]) },
        );
        let fm = d.mcid(fig, 0);
        d.draw(
            0,
            &format!("/Figure <</MCID {fm}>> BDC q 0 g BT /S1 24 Tf 72 590 Td <0003> Tj ET 1 g BT /F1 10 Tf 76 595 Td (!) Tj ET Q EMC"),
        );

        // 2. Stacked glyphs inside a Div carrying /ActualText.
        let div = d.elem(None, "Div");
        d.set(div, "ActualText", text_string("Caution"));
        let p_a = d.elem(Some(div), "P");
        let m_a = d.mcid(p_a, 0);
        d.draw(
            0,
            &format!("/P <</MCID {m_a}>> BDC q 0 g BT /S1 24 Tf 140 590 Td <0003> Tj ET Q EMC"),
        );
        let p_b = d.elem(Some(div), "P");
        let m_b = d.mcid(p_b, 0);
        d.draw(
            0,
            &format!("/P <</MCID {m_b}>> BDC q 1 g BT /F1 10 Tf 144 595 Td (!) Tj ET Q EMC"),
        );

        // 3. Backdrop symbol marked as Artifact with only the label tagged.
        d.draw(
            0,
            "/Artifact BMC q 0 g BT /S1 24 Tf 210 590 Td <0003> Tj ET Q EMC",
        );
        let p_c = d.elem(None, "P");
        let m_c = d.mcid(p_c, 0);
        d.draw(
            0,
            &format!("/P <</MCID {m_c}>> BDC q 1 g BT /F1 10 Tf 214 595 Td (!) Tj ET Q EMC"),
        );

        // 4. Large symbol placed beside (not overlapping) a short numeral in a separate P.
        let p_side_s = d.elem(None, "P");
        let m_side_s = d.mcid(p_side_s, 0);
        d.draw(
            0,
            &format!("/P <</MCID {m_side_s}>> BDC q 0 g BT /S1 24 Tf 72 520 Td <0005> Tj ET Q EMC"),
        );
        let p_side_t = d.elem(None, "P");
        let m_side_t = d.mcid(p_side_t, 0);
        d.draw(
            0,
            &format!("/P <</MCID {m_side_t}>> BDC q 0 g BT /F1 11 Tf 108 526 Td (1) Tj ET Q EMC"),
        );

        // 5. Ordinary letter backdrop (not a geometric/dingbat icon symbol).
        let p_letter_s = d.elem(None, "P");
        let m_letter_s = d.mcid(p_letter_s, 0);
        d.draw(
            0,
            &format!("/P <</MCID {m_letter_s}>> BDC q 0 g BT /F1 24 Tf 210 520 Td (M) Tj ET Q EMC"),
        );
        let p_letter_t = d.elem(None, "P");
        let m_letter_t = d.mcid(p_letter_t, 0);
        d.draw(
            0,
            &format!("/P <</MCID {m_letter_t}>> BDC q 1 g BT /F1 10 Tf 214 525 Td (!) Tj ET Q EMC"),
        );
        d.finish()
    };
    "contrast-picture-formats" => "texts on pictures as JPEG 2000 (lossless and lossy), CCITT fax (group 4, and group 3 with lines in one and in two dimensions) and JBIG2 (arithmetic and MMR coding)", pictures::texts_on_pictures;
    "place-table-two-pages" => "a table without header cells whose rows are at the bottom of a page and at the top of the next", places::table_on_two_pages;
    "place-line-art" => "50 boxes on a page that are neither tagged nor artifacts, one of them a line, and 1,100 on the next page", || places::untagged_boxes(50, 1_100);
    "place-figure-lines" => "a figure without alternative text and /BBox that consists of two lines", places::figure_of_lines;
    "place-links" => "two links to different addresses that are not tagged, one on top of the other", places::links_in_one_place;
    "place-turned-form" => "a text, a box and an image that are not tagged, in a form that is turned by 45 degrees", places::turned_form;
    "right-page-corners" => "a page whose /MediaBox names its upper left and lower right corners (ISO 32000-1, 7.9.5); its text is on the page", look_alikes::swapped_page_corners;
    "right-shadow-of-blank" => "images that are the shadows of a word and of the blank after it, and beside another shadow a picture without an alternative text", look_alikes::shadow_of_a_blank;
    "right-table-header-again" => "a table on two pages that shows its header again on the second one as an artifact, also in another column, and then a row that is not tagged, with a word that the first page has too", look_alikes::table_header_again;
    "right-digits-on-signs" => "white digits on signs of a font: what a black one shows below the digit is not known, a light one gives too little contrast anyway, and so does white on the same digit in black", look_alikes::digits_on_signs;
    "right-addresses" => "web addresses in a text: one with a link that has no tag, a namespace in a piece of code, and two that follow other words without a blank, on the next line and after a gap", look_alikes::addresses;
    "right-nothing-to-see" => "what nobody can see, and for each kind something that people do see: a tagged blank outside of the page, a Note with only a blank, a fully transparent picture, light texts below an area, and a number in the color of the page", look_alikes::nothing_to_see;
    "right-symbol-in-figure" => "two paragraphs with a symbol that is drawn, one in a Figure and one in a Span", look_alikes::symbol_in_a_figure;
    "right-slide-on-picture" => "two pages with a picture as their background: one shows the title of a slide, which is an artifact, and one only a stamp and a file number", look_alikes::slide_on_a_picture;
    "right-slide-background" => "two short slide titles marked as pagination over a shared background, then pages with a separate scan, hidden text, a stamp, a footer in the margin, an image used on one page and an untyped artifact", look_alikes::slide_background;
    "right-contents-of-captions" => "a list of figures: two entries lead to their caption, which is a P below a heading with nearly the same words, and one of them has a word more; the last one leads to the caption instead of the heading", look_alikes::contents_of_captions;
    "right-slides" => "four slides: each with a large title that only differs in its number, a chart whose values go up the page, and a footer that is tagged", look_alikes::slides;
    "right-headings-of-forms" => "a long question as the heading of its answer, the headings of two parts below each other, and a table whose last header cell is tagged as data", look_alikes::headings_of_forms;
}
