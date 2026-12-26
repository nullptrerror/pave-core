// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

//! Files about the text that form fields and other annotations show: its contrast, and its fonts.
use super::builder::{name, rect, text_string, Doc};
use super::cases::basic;
use lopdf::{dictionary, Dictionary, Object, ObjectId, Stream};

/// The lines of a file are this far apart, and the first one is at this height.
const LINE: usize = 30;
const TOP: usize = 610;

const LIGHT: &str = "BT 0.85 g /F1 12 Tf 4 5 Td (Jane Doe) Tj ET";
const BLACK: &str = "BT 0 g /F1 12 Tf 4 5 Td (Jane Doe) Tj ET";
const WHITE: &str = "BT 1 g /F1 12 Tf 4 5 Td (Jane Doe) Tj ET";

/// A form of 200 by 20 points for an appearance.
fn form(d: &mut Doc, content: &str) -> ObjectId {
    form_in(d, d.font, content)
}

/// The same with another font as `F1`.
fn form_in(d: &mut Doc, font: ObjectId, content: &str) -> ObjectId {
    let fonts = dictionary! { "F1" => font };
    let entries = dictionary! {
        "Type" => "XObject", "Subtype" => "Form", "BBox" => rect([0., 0., 200., 20.]),
        "Resources" => dictionary! { "Font" => fonts },
    };
    d.d.add_object(Stream::new(entries, content.into()))
}

/// The entries of an annotation with 200 by 20 points on line `line`.
fn on_line(line: usize, kind: &str, appearance: impl Into<Object>) -> Dictionary {
    let y = (TOP - line * LINE) as f32;
    dictionary! {
        "Subtype" => name(kind), "F" => 4, "Rect" => rect([72., y, 272., y + 20.]),
        "AP" => dictionary! { "N" => appearance.into() },
    }
}

/// Adds a tagged field. `changes` are made to the entries of its widget.
fn field(d: &mut Doc, line: usize, appearance: impl Into<Object>, changes: Dictionary) {
    let mut widget = on_line(line, "Widget", appearance);
    let title = text_string(&format!("field{line}"));
    let more = dictionary! {
        "FT" => "Tx", "T" => title, "TU" => text_string("Your name"),
        "DA" => text_string("/F1 12 Tf 0 g"),
    };
    for (key, value) in more.into_iter().chain(changes) {
        widget.set(key, value);
    }
    let owner = d.elem(None, "Form");
    let widget = d.annot(0, widget, Some(owner));
    d.fields.push(widget.into());
}

/// Two fields and free text that are too light, and texts that can be read.
pub fn readable_or_not() -> Vec<u8> {
    let mut d = basic();
    // No text of the page is near this box.
    let y = TOP - 3 * LINE;
    d.draw(0, &format!("/Artifact BMC q 0 g 64 {y} 300 20 re f Q EMC"));

    let light = form(&mut d, LIGHT);
    field(&mut d, 0, light, Dictionary::new());
    let black = form(&mut d, BLACK);
    field(&mut d, 1, black, Dictionary::new());
    let on_box = form(&mut d, &format!("0 0 0.5 rg 0 0 200 20 re f {WHITE}"));
    field(&mut d, 2, on_box, Dictionary::new());
    let white = form(&mut d, WHITE);
    field(&mut d, 3, white, Dictionary::new());

    // The form is upright and as large as its place only with its matrix.
    let turned = form(
        &mut d,
        "BT 0.85 g /F1 6 Tf 0 1 -1 0 8 2 Tm (Jane Doe) Tj ET",
    );
    let entries = &mut d
        .d
        .get_object_mut(turned)
        .unwrap()
        .as_stream_mut()
        .unwrap()
        .dict;
    entries.set("BBox", rect([0., 0., 10., 100.]));
    entries.set("Matrix", matrix([0., -1., 1., 0., 30., 7.]));
    field(&mut d, 4, turned, Dictionary::new());

    let mut free = on_line(5, "FreeText", light);
    free.set("Contents", text_string("Jane Doe"));
    let owner = d.elem(None, "Annot");
    d.annot(0, free, Some(owner));

    // An annotation can be behind the text of a later one.
    let dark = form(&mut d, "0.2 g 0 0 200 20 re f");
    let mut square = on_line(6, "Square", dark);
    square.set("Contents", text_string("A dark box"));
    let owner = d.elem(None, "Annot");
    d.annot(0, square, Some(owner));
    field(&mut d, 6, black, Dictionary::new());
    d.finish()
}

fn matrix(values: [f32; 6]) -> Object {
    values.map(Object::from).to_vec().into()
}

/// Light text in appearances that no one sees, or that is not that of a field.
pub fn not_shown() -> Vec<u8> {
    let mut d = basic();
    let light = form(&mut d, LIGHT);
    field(&mut d, 0, light, dictionary! { "F" => 2 });
    field(&mut d, 1, light, dictionary! { "F" => 36 });
    let states = dictionary! { "On" => light };
    field(&mut d, 2, states.clone(), dictionary! { "AS" => "Off" });
    field(&mut d, 3, states.clone(), Dictionary::new());
    let flat = form(&mut d, LIGHT);
    let entries = &mut d
        .d
        .get_object_mut(flat)
        .unwrap()
        .as_stream_mut()
        .unwrap()
        .dict;
    entries.set("BBox", rect([0., 0., 200., 0.]));
    field(&mut d, 4, flat, Dictionary::new());
    // The mark of a check box is a symbol.
    let check = dictionary! { "FT" => "Btn", "AS" => "On", "V" => "On" };
    field(&mut d, 5, states, check);
    // Not a layer that is off.
    let layer =
        d.d.add_object(dictionary! { "Type" => "OCG", "Name" => text_string("Draft") });
    let all: Vec<Object> = vec![layer.into()];
    let default = dictionary! { "Name" => text_string("Layers"), "OFF" => all.clone() };
    let layers = dictionary! { "OCGs" => all, "D" => default };
    d.catalog_extra.set("OCProperties", layers);
    field(&mut d, 6, light, dictionary! { "OC" => layer });
    d.finish()
}

/// One of the fonts that every viewer has, so that many programs do not embed them.
fn standard_font(d: &mut Doc, base: &str) -> ObjectId {
    let mut font = dictionary! { "Type" => "Font", "Subtype" => "Type1", "BaseFont" => name(base) };
    if base != "ZapfDingbats" {
        font.set("Encoding", "WinAnsiEncoding");
    }
    d.d.add_object(font)
}

/// A text field, a check box, and a stamp, each with a font of its own that is not embedded. The
/// check box is off, and its mark is there for when it is on. The stamp comes last, so that no field
/// needs what is behind it.
pub fn other_fonts() -> Vec<u8> {
    let mut d = basic();
    let helvetica = standard_font(&mut d, "Helvetica");
    let text = form_in(&mut d, helvetica, BLACK);
    field(&mut d, 0, text, Dictionary::new());
    let dingbats = standard_font(&mut d, "ZapfDingbats");
    let mark = form_in(&mut d, dingbats, "BT 0 g /F1 12 Tf 4 5 Td (4) Tj ET");
    let off = form(&mut d, "");
    let states = dictionary! { "On" => mark, "Off" => off };
    field(&mut d, 1, states, check_box("Off"));
    let courier = standard_font(&mut d, "Courier");
    let approved = form_in(&mut d, courier, BLACK);
    let mut stamp = on_line(2, "Stamp", approved);
    stamp.set("Contents", text_string("Approved by Jane Doe"));
    let owner = d.elem(None, "Annot");
    d.annot(0, stamp, Some(owner));
    d.finish()
}

/// Check marks of ZapfDingbats, first without a Unicode value that PDF/UA accepts: on the page, by a
/// name in `/Differences`, and in a field. The others have a value or a text, or are spaces.
pub fn dingbats() -> Vec<u8> {
    let mut d = basic();
    let plain = standard_font(&mut d, "ZapfDingbats");
    let named = standard_font(&mut d, "ZapfDingbats");
    let names = vec![65.into(), name("a20")];
    let entries = d.d.get_dictionary_mut(named).unwrap();
    entries.set("Encoding", dictionary! { "Differences" => names });
    let mapped = standard_font(&mut d, "ZapfDingbats");
    let cmap = "/CIDInit /ProcSet findresource begin 12 dict begin begincmap /CMapName /Pave-Marks def \
        /CMapType 2 def 1 begincodespacerange <00> <FF> endcodespacerange \
        1 beginbfchar <34> <2714> endbfchar endcmap CMapName currentdict /CMap defineresource pop end end";
    let cmap = Stream::new(Dictionary::new(), cmap.into());
    let cmap = d.d.add_object(cmap);
    let entries = d.d.get_dictionary_mut(mapped).unwrap();
    entries.set("ToUnicode", cmap);

    let fonts = [("Z1", plain), ("Z2", named), ("Z3", mapped)];
    for (resource, font) in fonts {
        d.add_font(0, resource, font);
    }
    let marks = [("Z1", "(4)"), ("Z2", "(A)"), ("Z3", "(4)"), ("Z1", "( )")];
    for (line, (font, mark)) in marks.into_iter().enumerate() {
        let p = d.elem(None, "P");
        d.text_in(p, 0, font, 72.0, (TOP - line * LINE) as f32, 12.0, mark);
    }
    let p = d.elem(None, "P");
    d.set(p, "ActualText", text_string("Done"));
    d.text_in(p, 0, "Z1", 72.0, (TOP - 4 * LINE) as f32, 12.0, "(4)");

    let mark = form_in(&mut d, plain, "BT 0 g /F1 12 Tf 4 5 Td (4) Tj ET");
    field(&mut d, 5, dictionary! { "On" => mark }, check_box("On"));
    d.finish()
}

/// The same fonts in fields that no one sees.
pub fn other_fonts_not_shown() -> Vec<u8> {
    let mut d = basic();
    let helvetica = standard_font(&mut d, "Helvetica");
    let text = form_in(&mut d, helvetica, BLACK);
    field(&mut d, 0, text, dictionary! { "F" => 2 });
    let dingbats = standard_font(&mut d, "ZapfDingbats");
    let mark = form_in(&mut d, dingbats, "BT 0 g /F1 12 Tf 4 5 Td (4) Tj ET");
    let mut hidden = check_box("Off");
    hidden.set("F", 2);
    field(&mut d, 1, dictionary! { "On" => mark }, hidden);
    d.finish()
}

/// A field whose appearance is not the compressed data that it says it is.
pub fn damaged() -> Vec<u8> {
    let mut d = basic();
    let form = form(&mut d, LIGHT);
    let entries = &mut d
        .d
        .get_object_mut(form)
        .unwrap()
        .as_stream_mut()
        .unwrap()
        .dict;
    entries.set("Filter", "FlateDecode");
    field(&mut d, 0, form, Dictionary::new());
    d.finish()
}

/// A border of one point in a grey, in a form of 200 by 20 points.
fn border(gray: f32) -> String {
    format!("{gray} G 1 w 0.5 0.5 199 19 re S")
}

fn check_box(state: &str) -> Dictionary {
    dictionary! { "FT" => "Btn", "AS" => name(state) }
}

/// Fields that readers can only recognise by something light: a border, a background, the box of a
/// check box, the border of a list, and a line below the field.
pub fn faint_fields() -> Vec<u8> {
    let mut d = basic();
    let example = form(&mut d, &border(0.93));
    field(&mut d, 0, example, Dictionary::new());
    let filled = form(&mut d, "0.9 g 0 0 200 20 re f");
    field(&mut d, 1, filled, Dictionary::new());
    let off = form(&mut d, &border(0.7));
    field(&mut d, 2, dictionary! { "Off" => off }, check_box("Off"));
    field(&mut d, 3, example, dictionary! { "FT" => "Ch" });
    let line = form(&mut d, "0.6 G 1 w 0 0.5 m 200 0.5 l S");
    field(&mut d, 4, line, Dictionary::new());
    d.finish()
}

/// A field without a look on an image that cannot be decoded, one with a light border, and one with
/// a background in a colour that cannot be read.
pub fn lost_fields() -> Vec<u8> {
    let mut d = basic();
    let image = dictionary! {
        "Type" => "XObject", "Subtype" => "Image", "Width" => 2, "Height" => 2,
        "ColorSpace" => "DeviceRGB", "BitsPerComponent" => 8, "Filter" => "DCTDecode",
    };
    let image = d.d.add_object(Stream::new(image, b"no image".to_vec()));
    d.resources[0].set("XObject", dictionary! { "Lost" => image });
    let draw = format!(
        "/Artifact BMC q 220 0 0 28 62 {} cm /Lost Do Q EMC",
        TOP - 4
    );
    d.draw(0, &draw);
    let empty = form(&mut d, "");
    field(&mut d, 0, empty, Dictionary::new());
    let faint = form(&mut d, &border(0.93));
    field(&mut d, 2, faint, Dictionary::new());

    let filled = form(&mut d, "/Lost cs 1 scn 0 0 200 20 re f");
    let entries = d.d.get_object_mut(filled).unwrap().as_stream_mut().unwrap();
    let space = vec![
        name("Separation"),
        name("Spot"),
        name("DeviceRGB"),
        Object::Null,
    ];
    let resources = dictionary! { "ColorSpace" => dictionary! { "Lost" => space } };
    entries.dict.set("Resources", resources);
    field(&mut d, 4, filled, Dictionary::new());
    d.finish()
}

/// Fields that can be recognised, or whose look does not count.
pub fn recognisable_fields() -> Vec<u8> {
    let mut d = basic();
    let y_of = |line: usize| TOP - line * LINE;
    let faint = form(&mut d, &border(0.93));

    let black = form(&mut d, &border(0.0));
    field(&mut d, 0, black, Dictionary::new());
    let line = form(&mut d, "0 G 1 w 0 0.5 m 200 0.5 l S");
    field(&mut d, 1, line, Dictionary::new());
    let blue = form(&mut d, "0.2 0.3 0.7 rg 0 0 200 20 re f");
    field(&mut d, 2, blue, Dictionary::new());

    // The page draws a box around a field, a dark area behind one, and a line of `_` for one.
    let [boxed, dark, underscores] = [3, 4, 5].map(y_of);
    d.draw(
        0,
        &format!(
            "/Artifact BMC 0 G 1 w 68 {} 208 28 re S 0.2 g 60 {} 224 28 re f EMC",
            boxed - 4,
            dark - 4
        ),
    );
    field(&mut d, 3, faint, Dictionary::new());
    let white = form(&mut d, "1 g 0 0 200 20 re f");
    field(&mut d, 4, white, Dictionary::new());
    let text = d.elem(None, "P");
    let bar = "_".repeat(27);
    d.text(text, 0, 72.0, underscores as f32, 12.0, &bar);
    field(&mut d, 5, faint, Dictionary::new());

    // It shows a text, cannot be changed, is a button, is on, or has no look of its own.
    let filled_in = form(&mut d, &format!("{} {BLACK}", border(0.93)));
    field(&mut d, 6, filled_in, Dictionary::new());
    field(&mut d, 7, faint, dictionary! { "Ff" => 1 });
    field(&mut d, 8, faint, dictionary! { "F" => 4 + 64 });
    let button = dictionary! { "FT" => "Btn", "Ff" => 1 << 16 };
    field(&mut d, 9, faint, button);
    let states = dictionary! { "Off" => faint, "On" => faint };
    field(&mut d, 10, states, check_box("On"));
    let empty = form(&mut d, "");
    field(&mut d, 11, empty, Dictionary::new());

    // A circle that is smaller than the place of its radio button
    let half = |sign: i32| {
        let (left, right, x) = (100 - sign * 5, 100 + sign * 5, 7 * sign);
        format!(
            "{left} 10 m {left} {} {right} {} {right} 10 c S",
            10 + x,
            10 + x
        )
    };
    let circle = form(&mut d, &format!("0 G 1 w {} {}", half(1), half(-1)));
    let place = rect([300.0, 400.0, 500.0, 420.0]);
    let mut radio = dictionary! { "FT" => "Btn", "Ff" => 1 << 15, "AS" => "Off" };
    radio.set("Rect", place);
    field(&mut d, 12, dictionary! { "Off" => circle }, radio);

    // A white box with a dot in its middle
    let dot = form(&mut d, "1 g 0 0 200 20 re f 0 g 96 6 8 8 re f");
    field(&mut d, 13, dictionary! { "Off" => dot }, check_box("Off"));

    // The page draws a line below a field as a very thin area.
    let below = y_of(14) - 2;
    let line = format!("/Artifact BMC 0 g 72 {below} 200 0.1 re f EMC");
    d.draw(0, &line);
    field(&mut d, 14, faint, Dictionary::new());
    d.finish()
}
