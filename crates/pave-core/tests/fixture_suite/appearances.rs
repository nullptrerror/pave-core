// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

//! Files about the contrast of the text that form fields and other annotations show.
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
    let fonts = dictionary! { "F1" => d.font };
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
