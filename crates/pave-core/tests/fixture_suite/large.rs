// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

//! A document with enough pages, shapes, texts and elements to reach what only happens with larger
//! files: work shared between threads, and lists that are cut. It is made when it is needed,
//! because it has several megabytes.
use super::builder::{rect, Doc};
use lopdf::{dictionary, Object, ObjectId, Stream};
use std::fmt::Write;

/// Shapes on the second page. Pages with 65,536 or more are read by several threads.
pub const SHAPES: usize = 70_000;
/// Untagged texts on the third page. A list of places is written by several threads from 2,048 on.
pub const UNTAGGED: usize = 5_000;
/// Figures without content on the fourth page, more than the 10,000 places that a finding lists.
pub const FIGURES: usize = 17_000;
/// Pages with a bit of everything
const MIXED: usize = 56;

pub fn document() -> Vec<u8> {
    let mut d = Doc::new();
    let heading = d.elem(None, "H1");
    d.text(heading, 0, 72.0, 700.0, 24.0, "Large document");
    d.para(None, 0, 660.0, "Some text on the first page");

    let shapes = d.add_page();
    d.para(None, shapes, 740.0, "A page with many shapes");
    let mut drawing = String::from("/Artifact BMC\n");
    for n in 0..SHAPES {
        let (column, row) = (n % 280, n / 280);
        let gray = (n % 10) as f64 / 10.0;
        let (x, y) = (26 + 2 * column, 60 + 2 * row);
        writeln!(drawing, "{gray} g {x} {y} 1.5 1.5 re f").unwrap();
    }
    d.draw(shapes, &(drawing + "0 g EMC"));
    d.para(None, shapes, 300.0, "A text on the shapes");

    let untagged = d.add_page();
    d.para(None, untagged, 740.0, "A page with many untagged texts");
    let mut texts = String::new();
    for n in 0..UNTAGGED {
        let (column, row) = (n % 50, n / 50);
        let (x, y) = (40 + 10 * column, 30 + 7 * row);
        writeln!(texts, "BT /F1 6 Tf {x} {y} Td (a) Tj ET").unwrap();
    }
    d.draw(untagged, &texts);

    let empty = d.add_page();
    d.para(
        None,
        empty,
        740.0,
        "A page with many figures without content",
    );
    let section = d.elem(None, "Sect");
    for _ in 0..FIGURES {
        let figure = d.elem(Some(section), "Figure");
        let page = d.pages[empty];
        d.set(figure, "Pg", page);
    }

    let form = field_look(&mut d);
    for number in 0..MIXED {
        mixed_page(&mut d, number, form);
    }
    d.finish()
}

/// The appearance of the form fields.
pub(super) fn field_look(d: &mut Doc) -> ObjectId {
    let form = dictionary! {
        "Type" => "XObject", "Subtype" => "Form", "BBox" => rect([0.0, 0.0, 200.0, 20.0]),
    };
    let border = b"0.8 G 1 w 0.5 0.5 199 19 re S".to_vec();
    d.d.add_object(Stream::new(form, border))
}

/// Adds a page with a heading, texts in several colours, a picture, a link, a table and a form
/// field that looks like `form`.
pub(super) fn mixed_page(d: &mut Doc, number: usize, form: ObjectId) -> usize {
    let page = d.add_page();
    let heading = d.elem(None, "H2");
    d.text(heading, page, 72.0, 740.0, 16.0, &format!("Part {number}"));
    for line in 0..10 {
        let gray = ((number + line) % 10) as f64 / 10.0;
        d.draw(page, &format!("{gray} g"));
        let y = 700.0 - 20.0 * line as f32;
        d.para(None, page, y, &format!("Line {line} of part {number}"));
    }
    d.draw(page, "0 g");
    let alt = (!number.is_multiple_of(3)).then(|| format!("Picture {number}"));
    d.figure(None, page, 72.0, 380.0, alt.as_deref());

    let paragraph = d.para(None, page, 350.0, "A link in a line:");
    let link = d.elem(Some(paragraph), "Link");
    d.draw(page, "0.1 0.2 0.5 rg");
    d.text(link, page, 210.0, 350.0, 12.0, "the target");
    d.draw(page, "0 g");
    let mut target = dictionary! {
        "Subtype" => "Link", "Rect" => rect([210.0, 347.0, 282.0, 362.0]), "F" => 4,
        "Border" => vec![0.into(), 0.into(), 0.into()],
        "A" => dictionary! { "S" => "URI", "URI" => Object::string_literal("https://example.com/") },
    };
    if number.is_multiple_of(2) {
        target.set("Contents", Object::string_literal("The target"));
    }
    d.annot(page, target, Some(link));

    let table = d.elem(None, "Table");
    for row in 0..5 {
        let line = d.elem(Some(table), "TR");
        for column in 0..4 {
            let kind = if row == 0 { "TH" } else { "TD" };
            let cell = d.elem(Some(line), kind);
            let (x, y) = (72 + 100 * column, 320 - 20 * row);
            let text = format!("{row} {column}");
            d.text(cell, page, x as f32, y as f32, 10.0, &text);
        }
    }

    let owner = d.elem(None, "Form");
    let field = dictionary! {
        "Subtype" => "Widget", "FT" => "Tx", "T" => Object::string_literal(format!("Field {number}")),
        "TU" => Object::string_literal(format!("Answer {number}")), "F" => 4,
        "Rect" => rect([72.0, 180.0, 272.0, 200.0]), "AP" => dictionary! { "N" => form },
    };
    let field = d.annot(page, field, Some(owner));
    d.fields.push(field.into());
    page
}
