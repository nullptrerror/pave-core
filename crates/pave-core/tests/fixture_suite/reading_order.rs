// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

//! Pages whose tags are in the wrong order, and pages that have more than one good order.
use super::builder::{pdf_str, text_string, Doc};
use lopdf::{dictionary, ObjectId};

/// Texts from top to bottom, each with its type.
const STEPS: [(&str, &str); 6] = [
    ("H1", "How to plant a tree"),
    ("P", "You need a spade and water."),
    ("P", "Step 1: Dig a hole"),
    ("P", "Step 2: Put the tree in"),
    ("P", "Step 3: Fill the hole"),
    ("P", "Step 4: Water the tree"),
];

/// Turns a page clockwise for the reader.
fn turn(d: &mut Doc, page: usize) {
    let page = d.pages[page];
    let turn = move |doc: &mut lopdf::Document| {
        doc.get_dictionary_mut(page).unwrap().set("Rotate", 90);
    };
    d.patches.push(Box::new(turn));
}

/// Text of a paragraph that runs up the page: along the lines of the reader if the page is turned.
fn text_up(d: &mut Doc, element: ObjectId, page: usize, x: usize, y: usize, text: &str) {
    let mcid = d.mcid(element, page);
    let text = pdf_str(text);
    let text = format!("/P <</MCID {mcid}>> BDC BT /F1 12 Tf 0 1 -1 0 {x} {y} Tm {text} Tj ET EMC");
    d.draw(page, &text);
}

fn paragraph(d: &mut Doc, parent: ObjectId, page: usize, x: f32, y: f32, text: &str) {
    let element = d.elem(Some(parent), "P");
    d.text(element, page, x, y, 12.0, text);
}

/// The tags lead from the bottom to the top: of paragraphs, of the items of a list, and of
/// paragraphs on a page that is turned.
pub fn upwards() -> Vec<u8> {
    let mut d = Doc::new();
    for (line, (tag, text)) in STEPS.into_iter().enumerate().rev() {
        let element = d.elem(None, tag);
        d.text(element, 0, 72.0, 700.0 - 30.0 * line as f32, 12.0, text);
    }

    let page = d.add_page();
    let list = d.elem(None, "L");
    d.set(
        list,
        "A",
        dictionary! { "O" => "List", "ListNumbering" => "Decimal" },
    );
    for (line, city) in ["Bern", "Cork", "Lyon", "York"]
        .into_iter()
        .enumerate()
        .rev()
    {
        let y = 700.0 - 30.0 * line as f32;
        let item = d.elem(Some(list), "LI");
        let label = d.elem(Some(item), "Lbl");
        d.text(label, page, 72.0, y, 12.0, &format!("{}.", line + 1));
        let body = d.elem(Some(item), "LBody");
        d.text(body, page, 100.0, y, 12.0, city);
    }

    let page = d.add_page();
    turn(&mut d, page);
    for (line, text) in ["First", "Second", "Third"].into_iter().enumerate().rev() {
        let element = d.elem(None, "P");
        text_up(
            &mut d,
            element,
            page,
            72 + 30 * line,
            72,
            &format!("{text} line"),
        );
    }
    d.finish()
}

/// Pages in a good order that also has steps up the page.
pub fn other_orders() -> Vec<u8> {
    let mut d = Doc::new();

    // Two columns below a heading, with a paragraph in both. Then a note and a box in the margin.
    let heading = d.elem(None, "H1");
    d.text(heading, 0, 72.0, 700.0, 18.0, "Trees of the town");
    let column = |d: &mut Doc, element: ObjectId, x: f32, lines: std::ops::Range<usize>| {
        for line in lines {
            d.text(
                element,
                0,
                x,
                660.0 - 16.0 * line as f32,
                10.0,
                "Some words about trees",
            );
        }
    };
    let [first, both, last] = [0; 3].map(|_| d.elem(None, "P"));
    column(&mut d, first, 72.0, 0..10);
    column(&mut d, both, 72.0, 12..20);
    column(&mut d, both, 250.0, 0..5);
    column(&mut d, last, 250.0, 7..20);
    let note = d.elem(None, "Note");
    d.set(note, "ID", text_string("note-1"));
    d.text(note, 0, 72.0, 80.0, 8.0, "The town has 1,200 trees.");
    let margin = d.elem(None, "Sect");
    for (line, text) in ["Did you know?", "Oaks grow old.", "Limes smell."]
        .into_iter()
        .enumerate()
    {
        paragraph(&mut d, margin, 0, 430.0, 660.0 - 30.0 * line as f32, text);
    }

    // The footer comes first. The caption of a table is below it, and its cells are read by column.
    let page = d.add_page();
    d.para(None, page, 40.0, "Department of trees");
    let heading = d.elem(None, "H2");
    d.text(heading, page, 72.0, 700.0, 14.0, "Numbers");
    d.para(None, page, 670.0, "The table shows how many there are.");
    let table = d.elem(None, "Table");
    for (row, cells) in [["Tree", "Number"], ["Oak", "300"], ["Lime", "900"]]
        .into_iter()
        .enumerate()
    {
        let line = d.elem(Some(table), "TR");
        for (column, text) in cells.into_iter().enumerate() {
            let cell = d.elem(Some(line), if row == 0 { "TH" } else { "TD" });
            if row == 0 {
                d.set(
                    cell,
                    "A",
                    dictionary! { "O" => "Table", "Scope" => "Column" },
                );
            }
            let (x, y) = (72.0 + 100.0 * column as f32, 600.0 - 20.0 * row as f32);
            d.text(cell, page, x, y, 12.0, text);
        }
    }
    d.para(None, page, 520.0, "Most of them are limes.");

    // Four boxes, by column
    let page = d.add_page();
    for (x, y, text) in [
        (72.0, 700.0, "North"),
        (72.0, 500.0, "South"),
        (330.0, 700.0, "East"),
        (330.0, 500.0, "West"),
    ] {
        let part = d.elem(None, "Sect");
        let heading = d.elem(Some(part), "H2");
        d.text(heading, page, x, y, 14.0, text);
        for line in 1..4 {
            paragraph(
                &mut d,
                part,
                page,
                x,
                y - 30.0 * line as f32,
                "A street with trees",
            );
        }
    }

    // A page that is turned, and one that is not but should be. The second column is higher up.
    for is_turned in [true, false] {
        let page = d.add_page();
        if is_turned {
            turn(&mut d, page);
        }
        for y in [72, 420] {
            for line in 0..4 {
                let element = d.elem(None, "P");
                text_up(
                    &mut d,
                    element,
                    page,
                    72 + 30 * line,
                    y,
                    "A line of a wide page",
                );
            }
        }
    }
    d.finish()
}
