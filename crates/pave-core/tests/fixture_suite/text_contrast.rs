// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

//! Files about the contrast of texts that are not simply filled: outlined ones, clips made of a
//! text, bold ones and artifacts.
use super::builder::{name, Doc};
use super::cases::basic;
use lopdf::{dictionary, ObjectId};

/// The lines of a file are this far apart, and the first one is at this height.
const LINE: usize = 40;
const TOP: usize = 600;

/// Adds a paragraph with one line for each entry: what comes before its text and after it, with
/// `Y` for the height of the line.
fn lines(d: &mut Doc, entries: &[(&str, &str)]) {
    for (index, (before, after)) in entries.iter().enumerate() {
        let y = (TOP - index * LINE).to_string();
        let p = d.elem(None, "P");
        let mcid = d.mcid(p, 0);
        let ops = format!("q {before} 72 Y Td (Text) Tj ET {after} Q").replace('Y', &y);
        d.draw(0, &format!("/P <</MCID {mcid}>> BDC {ops} EMC"));
    }
}

/// Lines in `7 Tr`, which only clips. What is painted afterwards shows in the shapes of the text.
pub fn clip_text() -> Vec<u8> {
    let mut d = basic();
    let shades = dictionary! {
        "FunctionType" => 2, "N" => 1, "Domain" => vec![0.into(), 1.into()],
        "C0" => vec![0.9.into()], "C1" => vec![0.8.into()],
    };
    let gradient = d.d.add_object(dictionary! {
        "ShadingType" => 2, "ColorSpace" => "DeviceGray", "Function" => shades,
        "Coords" => vec![72.into(), 0.into(), 140.into(), 0.into()],
        "Extend" => vec![true.into(), true.into()],
    });
    d.resources[0].set("Shading", dictionary! { "Light" => gradient });
    let text = "BT /F1 24 Tf 7 Tr";
    let entries = [
        (text, "0.6 g 64 Y 300 24 re f"),
        (text, "/Light sh"),
        (text, "0 g 64 Y 300 24 re f"),
        // Nothing shows.
        (text, ""),
    ];
    lines(&mut d, &entries);
    d.finish()
}

/// Lines whose fill and stroke differ. The one that can be read better counts.
pub fn outlined_text() -> Vec<u8> {
    let mut d = basic();
    let states = dictionary! {
        "NoFill" => dictionary! { "Type" => "ExtGState", "ca" => 0 },
        "Nothing" => dictionary! { "Type" => "ExtGState", "ca" => 0, "CA" => 0 },
    };
    d.resources[0].set("ExtGState", states);
    let entries = [
        "/NoFill gs 0 g 0.8 G BT /F1 14 Tf 2 Tr",
        "0.9 g 0 G BT /F1 14 Tf 2 Tr",
        "0.9 g 0.8 G BT /F1 14 Tf 2 Tr",
        "0 g 0.8 G BT /F1 14 Tf 1 Tr",
        "/Nothing gs 0.9 g 0.9 G BT /F1 14 Tf 2 Tr",
    ];
    lines(&mut d, &entries.map(|before| (before, "")));
    d.finish()
}

/// Black text on paper in the area of a dark box that only shows in the letters beside it.
pub fn beside_clip() -> Vec<u8> {
    let mut d = basic();
    for mode in 4..=7 {
        let y = TOP - (mode - 4) * LINE;
        let letters = format!("0 g BT /F1 24 Tf {mode} Tr 300 {y} Td (Text) Tj ET");
        d.draw(
            0,
            &format!("/Artifact BMC q {letters} 64 {y} 400 24 re f Q EMC"),
        );
    }
    lines(&mut d, &[("0 g BT /F1 12 Tf", ""); 4]);
    d.finish()
}

/// Lines at 14 points in a grey that is dark enough only for bold text of this size. A stroke makes
/// the glyphs bold if it is wide enough and has the colour of the fill.
pub fn bold_by_stroke() -> Vec<u8> {
    let mut d = basic();
    let entries = [
        "0.533 g 0.533 G 0.5 w BT /F1 14 Tf 2 Tr",
        "0.533 g 0.533 G 0.5 w BT /F1 14 Tf 6 Tr",
        "0.533 g 0.533 G 0.1 w BT /F1 14 Tf 2 Tr",
        "0.533 g 0.6 G 0.5 w BT /F1 14 Tf 2 Tr",
        // The matrix also makes the line wider, here from 0.2 to 0.8 points.
        "0.533 g 0.533 G 4 0 0 4 -216 -1800 cm 0.2 w BT /F1 3.5 Tf 2 Tr",
    ];
    lines(&mut d, &entries.map(|before| (before, "")));
    d.finish()
}

/// The font of the clean document with another name and weight.
fn named_font(d: &mut Doc, font: &str, weight: i64) -> ObjectId {
    let mut copy = d.d.get_dictionary(d.font).unwrap().clone();
    let descriptor = copy.get(b"FontDescriptor").unwrap();
    let descriptor = descriptor.as_reference().unwrap();
    let mut descriptor = d.d.get_dictionary(descriptor).unwrap().clone();
    descriptor.set("FontName", name(font));
    descriptor.set("FontWeight", weight);
    let descriptor = d.d.add_object(descriptor);
    copy.set("BaseFont", name(font));
    copy.set("FontDescriptor", descriptor);
    d.d.add_object(copy)
}

/// Lines at 14 points in a grey that is dark enough only for bold text of this size, in fonts that
/// are not bold, and then in some that are.
pub fn bold_by_font() -> Vec<u8> {
    let mut d = basic();
    let fonts = [
        ("PaveBox-SemiBold", 600),
        ("PaveBox-SemiCondensed", 400),
        ("PaveBoxDemi", 600),
        ("PaveBox-SB", 600),
        ("PaveBox-Bold", 400),
        ("PaveBoxExtraBold", 400),
        ("PaveBox", 700),
    ];
    let mut entries = Vec::new();
    for (index, (font, weight)) in fonts.into_iter().enumerate() {
        let font = named_font(&mut d, font, weight);
        d.add_font(0, &format!("B{index}"), font);
        entries.push(format!("0.533 g BT /B{index} 14 Tf"));
    }
    lines(
        &mut d,
        &entries.iter().map(|e| (e.as_str(), "")).collect::<Vec<_>>(),
    );
    d.finish()
}

/// Light text in artifacts. Two of them say that they are decoration, and the last can be read.
pub fn artifacts() -> Vec<u8> {
    let mut d = basic();
    let entries = [
        (
            "/Artifact <</Type /Pagination /Subtype /Footer>> BDC",
            "0.85",
        ),
        ("/Artifact BMC", "0.85"),
        (
            "/Artifact <</Type /Pagination /Subtype /Watermark>> BDC",
            "0.85",
        ),
        ("/Artifact <</Type /Background>> BDC", "0.85"),
        ("/Artifact <</Type /Pagination>> BDC", "0.4"),
    ];
    // The strings of an artifact are one place.
    d.draw(0, "/Artifact BMC");
    for (string, gray) in [(1, "0.85"), (2, "0.9"), (3, "0.8")] {
        let x = 72 + 40 * string;
        d.draw(
            0,
            &format!("q {gray} g BT /F1 10 Tf {x} 40 Td (Text) Tj ET Q"),
        );
    }
    d.draw(0, "EMC");
    for (index, (begin, gray)) in entries.into_iter().enumerate() {
        let y = TOP - index * LINE;
        d.draw(
            0,
            &format!(
                "{begin} q {gray} g BT /F1 10 Tf 72 {y} Td (Page) Tj 0.3 g 40 0 Td (1) Tj ET Q EMC"
            ),
        );
    }
    d.finish()
}
