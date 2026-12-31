// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

//! Files about the contrast of texts that are not simply filled: outlined ones, clips made of a
//! text, bold ones and artifacts.
use super::builder::{name, Doc};
use super::cases::{basic, icc_space};
use super::icc;
use super::jpeg::{self, Marker};
use lopdf::{dictionary, Dictionary, Object, ObjectId, Stream};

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

/// A function from one grey to another.
fn shades(first: f64, last: f64) -> Dictionary {
    dictionary! {
        "FunctionType" => 2, "N" => 1, "Domain" => vec![0.into(), 1.into()],
        "C0" => vec![first.into()], "C1" => vec![last.into()],
    }
}

/// Lines in `7 Tr`, which only clips. What is painted afterwards shows in the shapes of the text.
pub fn clip_text() -> Vec<u8> {
    let mut d = basic();
    let shades = shades(0.9, 0.8);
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
pub fn named_font(d: &mut Doc, font: &str, weight: i64) -> ObjectId {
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

/// Lines that are painted in pieces, as browsers do when they round the place of each letter.
pub fn lines_in_pieces() -> Vec<u8> {
    let mut d = basic();
    let p = d.elem(None, "P");
    let mcid = d.mcid(p, 0);
    let mut content = format!("/P <</MCID {mcid}>> BDC BT /F1 10 Tf");
    let mut paint = |gray: &str, y: u32, mut x: u32, text: &str| {
        for letter in text.chars() {
            if letter != ' ' {
                content.push_str(&format!(" {gray} g 1 0 0 1 {x} {y} Tm ({letter}) Tj"));
            }
            x += 6;
        }
        x
    };
    // A line in one colour, and the next one, which is only a warning.
    paint("0.7", 150, 72, "Pale line");
    paint("0.4", 135, 72, "Grey line");
    // Two colours, then a word that can be read between two that cannot.
    let x = paint("0.7", 120, 72, "One");
    paint("0.9", 120, x, "two");
    let x = paint("0.7", 105, 72, "Left");
    let x = paint("0", 105, x, "good");
    paint("0.7", 105, x, "right");
    // Two columns.
    paint("0.7", 90, 72, "Column");
    paint("0.7", 90, 200, "Column");
    content.push_str(" ET EMC");
    d.draw(0, &content);
    d.finish()
}

/// A function whose type does not exist.
fn unknown_function() -> Dictionary {
    dictionary! { "FunctionType" => 9, "Domain" => vec![0.into(), 1.into()] }
}

/// A gradient from the left edge of the lines to `end`. It paints nothing if that is there, too.
fn gradient(function: Dictionary, end: i64) -> Dictionary {
    dictionary! {
        "ShadingType" => 2, "ColorSpace" => "DeviceGray", "Function" => function,
        "Coords" => vec![64.into(), 0.into(), end.into(), 0.into()],
        "Extend" => vec![true.into(), true.into()],
    }
}

/// Black text on boxes whose colour cannot be found, and on some where that does not matter.
pub fn lost_backgrounds() -> Vec<u8> {
    let mut d = basic();
    let space = |colorant: &str| {
        let [family, colorant, device] = ["Separation", colorant, "DeviceGray"].map(name);
        Object::Array(vec![family, colorant, device, unknown_function().into()])
    };
    // The first half of its box is the lower left half of this area.
    let area = [64, 0, 364, 792];
    let corner = |x, y| (Some(0), vec![x, y], vec![0]);
    let mut mesh = mesh(
        area,
        4,
        [8, 8],
        &[corner(0, 0), corner(30, 0), corner(0, 30)],
    );
    mesh.dict.set("Function", unknown_function());
    let mesh = d.d.add_object(mesh);
    let shadings = dictionary! {
        "Mesh" => mesh, "Lost" => gradient(unknown_function(), 300),
        "Empty" => gradient(shades(0.1, 0.1), 64),
    };
    let pattern = dictionary! { "PatternType" => 2, "Shading" => mesh };
    let spaces = dictionary! { "Lost" => space("Spot"), "Nothing" => space("None") };
    for (kind, entries) in [
        ("ColorSpace", spaces),
        ("Shading", shadings),
        ("Pattern", dictionary! { "Mesh" => pattern }),
    ] {
        d.resources[0].set(kind, entries);
    }
    let area = "64 Y 300 24 re";
    let stencil = "300 0 0 24 64 Y cm BI /IM true /W 1 /H 1 /F /AHx ID 00> EI";
    let entries = [
        // The colour, the shading or the pattern is unknown.
        format!("/Lost cs 1 scn {area} f"),
        format!("{area} W n /Mesh sh"),
        format!("{area} W n /Lost sh"),
        format!("/Pattern cs /Mesh scn {area} f"),
        format!("/Pattern cs /Missing scn {area} f"),
        format!("/Lost cs 1 scn {stencil}"),
        "/Lost CS 1 SCN 30 w 64 Y m 364 Y l S".to_string(),
        // White paint covers it, or nothing is painted.
        format!("/Lost cs 1 scn {area} f 1 g {area} f"),
        format!("/Nothing cs 1 scn {area} f"),
        format!("{area} W n /Empty sh"),
    ];
    let entries = entries.map(|before| format!("q {before} Q 0 g BT /F1 12 Tf"));
    lines(&mut d, &entries.each_ref().map(|e| (e.as_str(), "")));
    d.finish()
}

/// Light text on a dark stencil, and on one that is painted with a light gradient.
pub fn stencils() -> Vec<u8> {
    let mut d = basic();
    let light = gradient(shades(0.8, 0.8), 300);
    let pattern = dictionary! { "PatternType" => 2, "Shading" => light };
    d.resources[0].set("Pattern", dictionary! { "Light" => pattern });
    let stencil = "300 0 0 24 64 Y cm BI /IM true /W 1 /H 1 /F /AHx ID 00> EI Q 1 g BT /F1 12 Tf";
    let entries = ["0 g", "/Pattern cs /Light scn"].map(|ink| format!("q {ink} {stencil}"));
    lines(&mut d, &entries.each_ref().map(|e| (e.as_str(), "")));
    d.finish()
}

/// White text on white that comes from CMYK and from a profile, in every way that something can be
/// painted. The last box is black behind a soft mask made of white in CMYK.
pub fn white_on_white() -> Vec<u8> {
    let mut d = basic();
    let own = icc_space(&mut d, 1, icc::gray(icc::power(2.2)));
    let shading = |space: Object, white: Vec<Object>| {
        let function = dictionary! {
            "FunctionType" => 2, "N" => 1, "Domain" => vec![0.into(), 1.into()],
            "C0" => white.clone(), "C1" => white,
        };
        let mut shading = gradient(function, 300);
        shading.set("ColorSpace", space);
        shading
    };
    let shadings = dictionary! {
        "Cmyk" => shading(name("DeviceCMYK"), vec![0.into(); 4]),
        "Own" => shading(own.clone(), vec![1.into()]),
    };
    let image = |space: Object, sample: Vec<u8>| {
        let entries = dictionary! {
            "Type" => "XObject", "Subtype" => "Image", "Width" => 1, "Height" => 1,
            "BitsPerComponent" => 8, "ColorSpace" => space,
        };
        Stream::new(entries, sample)
    };
    let images = dictionary! {
        "Cmyk" => d.d.add_object(image(name("DeviceCMYK"), vec![0; 4])),
        "Own" => d.d.add_object(image(own.clone(), vec![255])),
    };
    let spaces = dictionary! { "Own" => own };
    let area = [0, 0, 9, 9].map(Object::from).to_vec();
    let mut cells = Dictionary::new();
    for (key, white) in [("Cmyk", "0 0 0 0 k"), ("Own", "/Own cs 1 scn")] {
        let cell = dictionary! {
            "PatternType" => 1, "PaintType" => 1, "TilingType" => 1, "BBox" => area.clone(),
            "XStep" => 9, "YStep" => 9,
            "Resources" => dictionary! { "ColorSpace" => spaces.clone() },
        };
        let paint = format!("{white} 0 0 9 9 re f");
        cells.set(key, d.d.add_object(Stream::new(cell, paint.into_bytes())));
    }
    let group = dictionary! {
        "Type" => "XObject", "Subtype" => "Form",
        "BBox" => [0, 0, 612, 792].map(Object::from).to_vec(),
        "Group" => dictionary! { "S" => "Transparency", "CS" => "DeviceCMYK" },
    };
    let paint = b"0 0 0 0 k 0 0 612 792 re f".to_vec();
    let group = d.d.add_object(Stream::new(group, paint));
    let mask = dictionary! { "Type" => "Mask", "S" => "Luminosity", "G" => group };
    let state = dictionary! { "Type" => "ExtGState", "SMask" => mask };
    for (kind, entries) in [
        ("ColorSpace", spaces),
        ("Shading", shadings),
        ("XObject", images),
        ("Pattern", cells),
        ("ExtGState", dictionary! { "Mask" => state }),
    ] {
        d.resources[0].set(kind, entries);
    }
    let area = "64 Y 300 24 re";
    let text = "1 g BT /F1 12 Tf";
    let mut entries = vec![
        "0 0 0 0 k BT /F1 12 Tf".to_string(),
        "/Own cs 1 scn BT /F1 12 Tf".to_string(),
        format!("0 0 0 0 k {area} f {text}"),
        format!("/Own cs 1 scn {area} f {text}"),
    ];
    for key in ["Cmyk", "Own"] {
        entries.extend([
            format!("q 300 0 0 24 64 Y cm /{key} Do Q {text}"),
            format!("q {area} W n /{key} sh Q {text}"),
            format!("/Pattern cs /{key} scn {area} f {text}"),
        ]);
    }
    entries.push(format!("q /Mask gs 0 g {area} f Q {text}"));
    let entries: Vec<_> = entries.iter().map(|e| (e.as_str(), "")).collect();
    lines(&mut d, &entries);
    d.finish()
}

/// White text on one light colour in CMYK: as a box, and as JPEG images that store it in all ways.
/// First in DeviceCMYK, and then in a space with a profile.
pub fn cmyk_jpegs() -> Vec<u8> {
    let mut d = basic();
    let own = icc_space(&mut d, 4, icc::cmyk(icc::ink_table_16()));
    let inks = [102, 0, 153, 0];
    let opposite = inks.map(|ink| 255 - ink);
    let (transform, inverted) = (Some(("ColorTransform", 1)), true);
    let files = [
        (jpeg::flat(&inks, Marker::None), None, false),
        (jpeg::flat(&inks, Marker::Adobe(0)), None, false),
        // The marker counts more than the entry.
        (jpeg::flat(&inks, Marker::Adobe(0)), transform, false),
        (jpeg::flat(&opposite, Marker::Adobe(0)), None, inverted),
        (jpeg::flat(&jpeg::ycck(inks), Marker::Adobe(2)), None, false),
        (
            jpeg::flat(&jpeg::ycck(opposite), Marker::Adobe(2)),
            None,
            inverted,
        ),
        (
            jpeg::flat(&jpeg::ycck(inks), Marker::None),
            transform,
            false,
        ),
    ];
    let mut images = Dictionary::new();
    let mut entries = Vec::new();
    let spaces = [("Device", name("DeviceCMYK")), ("Own", own)];
    for (key, space) in &spaces {
        entries.push(format!("/{key} cs 0.4 0 0.6 0 scn 64 Y 300 24 re f"));
        for (index, (data, parameter, is_inverted)) in files.iter().enumerate() {
            let mut image = dictionary! {
                "Type" => "XObject", "Subtype" => "Image", "Width" => 8, "Height" => 8,
                "BitsPerComponent" => 8, "ColorSpace" => space.clone(), "Filter" => "DCTDecode",
            };
            if let Some((entry, value)) = *parameter {
                image.set("DecodeParms", dictionary! { entry => value });
            }
            if *is_inverted {
                image.set(
                    "Decode",
                    [1, 0]
                        .repeat(4)
                        .into_iter()
                        .map(Object::from)
                        .collect::<Vec<_>>(),
                );
            }
            let image = d.d.add_object(Stream::new(image, data.clone()));
            images.set(format!("{key}{index}"), image);
            entries.push(format!("q 300 0 0 24 64 Y cm /{key}{index} Do Q"));
        }
    }
    let spaces = Dictionary::from_iter(spaces);
    d.resources[0].set("ColorSpace", spaces);
    d.resources[0].set("XObject", images);
    let entries: Vec<_> = (entries.iter())
        .map(|before| format!("{before} 1 g BT /F1 12 Tf"))
        .collect();
    let entries: Vec<_> = entries.iter().map(|e| (e.as_str(), "")).collect();
    lines(&mut d, &entries);
    d.finish()
}

/// Black text on dark boxes that are painted through a soft mask, outside of its group. The colour
/// there is `/BC`, by default black, which hides the box.
pub fn mask_backdrops() -> Vec<u8> {
    let mut d = basic();
    let group = dictionary! {
        "Type" => "XObject", "Subtype" => "Form", "BBox" => [0, 0, 9, 9].map(Object::from).to_vec(),
        "Group" => dictionary! { "S" => "Transparency", "CS" => "DeviceCMYK" },
    };
    let group = d.d.add_object(Stream::new(group, Vec::new()));
    let mut states = Dictionary::new();
    let colors = [
        ("Default", None),
        ("Black", Some([0, 0, 0, 1])),
        ("White", Some([0, 0, 0, 0])),
    ];
    for (key, color) in colors {
        let mut mask = dictionary! { "Type" => "Mask", "S" => "Luminosity", "G" => group };
        if let Some(color) = color {
            mask.set("BC", color.map(Object::from).to_vec());
        }
        states.set(key, dictionary! { "Type" => "ExtGState", "SMask" => mask });
    }
    d.resources[0].set("ExtGState", states);
    let entries =
        colors.map(|(key, _)| format!("q /{key} gs 0.2 g 64 Y 300 24 re f Q 0 g BT /F1 12 Tf"));
    lines(&mut d, &entries.each_ref().map(|e| (e.as_str(), "")));
    d.finish()
}

/// A flag, coordinates and colours for a mesh.
type Part = (Option<u64>, Vec<u64>, Vec<u64>);

/// A shading of the type `kind` with a mesh in grey. Its coordinates are fifteenths of `area`, and
/// its colours are fifteenths of the way from 0.1 to 0.9. `bits` are those of a coordinate and of a
/// colour. Each part has a whole number of bytes.
fn mesh(area: [i64; 4], kind: i64, bits: [usize; 2], parts: &[Part]) -> Stream {
    let mut data = Vec::new();
    for (flag, points, colors) in parts {
        let mut digits = flag.map_or(String::new(), |flag| format!("{flag:08b}"));
        for (numbers, bits) in [(points, bits[0]), (colors, bits[1])] {
            for number in numbers {
                let value = ((1 << bits) - 1) / 15 * number;
                digits += &format!("{value:0bits$b}");
            }
        }
        for byte in digits.as_bytes().chunks(8) {
            let bit = |at: usize| byte.get(at).map_or(0, |digit| digit - b'0');
            data.push((0..8).fold(0, |byte, at| byte << 1 | bit(at)));
        }
    }
    let [left, lower, right, upper] = area.map(Object::from);
    let entries = dictionary! {
        "ShadingType" => kind, "ColorSpace" => "DeviceGray", "BitsPerFlag" => 8,
        "BitsPerCoordinate" => bits[0] as i64, "BitsPerComponent" => bits[1] as i64,
        "Decode" => vec![left, right, lower, upper, 0.1.into(), 0.9.into()],
    };
    Stream::new(entries, data)
}

/// Black text on boxes with the same gradient, first as an axial shading and then as meshes of all
/// types, and on the background of a pattern beside its mesh.
pub fn meshes() -> Vec<u8> {
    let mut d = basic();
    let corner = |flag, x, y| (Some(flag), vec![x, y], vec![x]);
    let in_lattice = |x, y| (None, vec![x, y], vec![x]);
    // The control points around a patch, from its lower left corner along the left side.
    let left_patch = [
        0, 0, 0, 5, 0, 10, 0, 15, 3, 15, 6, 15, 9, 15, 9, 10, 9, 5, 9, 0, 6, 0, 3, 0,
    ];
    // It continues at the right side of the other, from the top down.
    let right_patch = [11, 0, 13, 0, 15, 0, 15, 5, 15, 10, 15, 15, 13, 15, 11, 15];
    let lower_patch = [
        0, 0, 0, 3, 0, 6, 0, 9, 5, 9, 10, 9, 15, 9, 15, 6, 15, 3, 15, 0, 10, 0, 5, 0,
        // The inner points.
        5, 3, 5, 6, 10, 6, 10, 3,
    ];
    // It continues at the upper side of the other, from the left to the right.
    let upper_patch = [
        15, 11, 15, 13, 15, 15, 10, 15, 5, 15, 0, 15, 0, 13, 0, 11, 5, 11, 10, 11, 10, 13, 5, 13,
    ];
    let triangle = [corner(0, 0, 0), corner(0, 15, 0), corner(0, 0, 15)];
    let around = [corner(0, 0, 0), corner(0, 15, 0), corner(0, 15, 15)];
    let meshes: [(i64, [usize; 2], Vec<Part>); 6] = [
        (4, [16, 8], [&triangle[..], &[corner(1, 15, 15)]].concat()),
        (
            4,
            [32, 16],
            vec![
                corner(0, 15, 0),
                corner(0, 0, 0),
                corner(0, 0, 15),
                corner(2, 15, 15),
            ],
        ),
        (
            5,
            [12, 4],
            [0, 15]
                .iter()
                .flat_map(|&y| [0, 9, 15].map(|x| in_lattice(x, y)))
                .collect(),
        ),
        (
            6,
            [16, 8],
            vec![
                (Some(0), left_patch.to_vec(), vec![0, 0, 9, 9]),
                (Some(2), right_patch.to_vec(), vec![15, 15]),
            ],
        ),
        (
            7,
            [24, 8],
            vec![
                (Some(0), lower_patch.to_vec(), vec![0, 0, 15, 15]),
                (Some(1), upper_patch.to_vec(), vec![15, 0]),
            ],
        ),
        (4, [8, 8], around.to_vec()),
    ];
    let mut shadings = dictionary! { "Mesh0" => gradient(shades(0.1, 0.9), 364) };
    let mut entries = vec!["64 Y 300 24 re W n /Mesh0 sh".to_string()];
    for (index, (kind, bits, parts)) in meshes.into_iter().enumerate() {
        let line = index as i64 + 1;
        let lower = TOP as i64 - line * LINE as i64;
        let left = if line == 6 { 300 } else { 64 };
        let mut shading = mesh([left, lower, 364, lower + 24], kind, bits, &parts);
        if line == 2 {
            // The numbers are parameters of a function.
            let entries = [0, 1].map(Object::from);
            let ends = shading.dict.get_mut(b"Decode").unwrap().as_array_mut();
            ends.unwrap()[4..].clone_from_slice(&entries);
            shading.dict.set("Function", shades(0.1, 0.9));
        }
        if kind == 5 {
            shading.dict.set("VerticesPerRow", 3);
        }
        shading.dict.set("Background", vec![Object::from(0.2)]);
        let shading = d.d.add_object(shading);
        shadings.set(format!("Mesh{line}"), shading);
        entries.push(if line == 6 {
            let pattern = dictionary! { "PatternType" => 2, "Shading" => shading };
            d.resources[0].set("Pattern", dictionary! { "Around" => pattern });
            "/Pattern cs /Around scn 64 Y 300 24 re f".to_string()
        } else {
            format!("/Mesh{line} sh")
        });
    }
    d.resources[0].set("Shading", shadings);
    let entries: Vec<_> = (entries.iter())
        .map(|before| format!("q {before} Q 0 g BT /F1 12 Tf"))
        .collect();
    let entries: Vec<_> = entries.iter().map(|e| (e.as_str(), "")).collect();
    lines(&mut d, &entries);
    d.finish()
}

/// Low-contrast artifact and body text covered by an opaque rectangle inside an axis-aligned
/// rectangular clip must not be reported, while uncovered low-contrast text under the same clip
/// is still reported.
pub fn covered_under_rect_clip() -> Vec<u8> {
    let mut d = basic();
    let hidden = d.elem(None, "P");
    let hidden_mcid = d.mcid(hidden, 0);
    let visible = d.elem(None, "P");
    let visible_mcid = d.mcid(visible, 0);
    d.draw(
        0,
        &format!(
            "q 0 0 612 792 re W* n \
             /Artifact BMC 0.85 g BT /F1 12 Tf 72 600 Td (Draft) Tj ET EMC \
             /P <</MCID {hidden_mcid}>> BDC 0.85 g BT /F1 12 Tf 72 560 Td (Hidden) Tj ET EMC \
             q 0 0 612 792 re W* n /Artifact BMC 0.1 g 60 550 240 75 re f EMC Q \
             /P <</MCID {visible_mcid}>> BDC 0.85 g BT /F1 12 Tf 72 500 Td (Visible) Tj ET EMC \
             /Artifact BMC 0.85 g BT /F1 12 Tf 72 460 Td (Footer) Tj ET EMC Q"
        ),
    );
    d.finish()
}
