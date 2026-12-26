// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

//! Short lines in large or bold letters that are headings without a tag, and some that are none.
use super::builder::{name, pdf_str, Doc};
use super::text_contrast::named_font;
use lopdf::{dictionary, ObjectId};

const TEXT: &str = "Water a young tree twice a week, and an old one after a dry month.";

fn with_bold_font() -> Doc {
    let mut d = Doc::new();
    let font = named_font(&mut d, "PaveBox-Bold", 700);
    d.add_font(0, "B", font);
    d
}

fn bold(d: &mut Doc, element: ObjectId, y: f32, text: &str) {
    d.text_in(element, 0, "B", 72.0, y, 12.0, &pdf_str(text));
}

/// A list whose items are in bold letters.
fn list(d: &mut Doc, y: f32, items: &[&str]) {
    let list = d.elem(None, "L");
    for (at, text) in items.iter().enumerate() {
        let item = d.elem(Some(list), "LI");
        let body = d.elem(Some(item), "LBody");
        bold(d, body, y - 20.0 * at as f32, text);
    }
}

/// A title with a line between it and the text, two headings in bold letters, one as a list with
/// one item, one whose element also has the text of its part, and a large one above a table.
pub fn untagged() -> Vec<u8> {
    let mut d = with_bold_font();
    let title = d.elem(None, "P");
    d.text(title, 0, 72.0, 720.0, 20.0, "The trees of our town");
    d.para(None, 0, 700.0, "From the town hall");
    d.para(None, 0, 670.0, TEXT);
    let heading = d.elem(None, "P");
    bold(&mut d, heading, 640.0, "How to plant a tree");
    d.para(None, 0, 620.0, TEXT);
    list(&mut d, 590.0, &["2. When to water it"]);
    d.para(None, 0, 570.0, TEXT);
    let heading = d.elem(None, "P");
    bold(&mut d, heading, 540.0, "Who can help");
    d.para(Some(heading), 0, 520.0, TEXT);
    let heading = d.elem(None, "P");
    d.text(heading, 0, 72.0, 480.0, 16.0, "Water for each month");
    let table = d.elem(None, "Table");
    for (row, cells) in [["Month", "Cans"], ["May", "2"], ["June", "4"]]
        .iter()
        .enumerate()
    {
        let line = d.elem(Some(table), "TR");
        for (column, text) in cells.iter().enumerate() {
            let cell = d.elem(Some(line), if row == 0 { "TH" } else { "TD" });
            if row == 0 {
                d.set(
                    cell,
                    "A",
                    dictionary! { "O" => name("Table"), "Scope" => name("Column") },
                );
            }
            let (x, y) = (72.0 + 80.0 * column as f32, 460.0 - 16.0 * row as f32);
            d.text(cell, 0, x, y, 12.0, text);
        }
    }
    d.finish()
}

/// A title of type `tag` and a paragraph of the size `next` below it, before headings of 20 points.
pub fn titled(tag: &str, next: f32) -> Vec<u8> {
    let mut d = Doc::new();
    if tag != "P" {
        d.role_map.set(tag, name("P"));
    }
    for (tag, y, size, text) in [
        (tag, 740.0, 30.0, "The trees of our town"),
        ("P", 700.0, next, "And how to help them"),
        ("H1", 640.0, 20.0, "How to plant a tree"),
        ("H1", 580.0, 20.0, "When to water it"),
    ] {
        let line = d.elem(None, tag);
        d.text(line, 0, 72.0, y, size, text);
        d.para(None, 0, y - 20.0, TEXT);
    }
    d.finish()
}

/// Headings in bold letters of the size of the text, of which one is a paragraph. The other bold
/// paragraphs are the label of a field, a name, a date and a line without a text below it.
pub fn bold_like_others() -> Vec<u8> {
    let mut d = with_bold_font();
    let title = d.elem(None, "H1");
    d.text(title, 0, 72.0, 740.0, 20.0, "The trees of our town");
    let mut y = 700.0;
    for (tag, text) in [
        ("H2", "1 How to plant a tree"),
        ("P", "2 When to water it"),
        ("H2", "3 Who can help"),
        ("P", "Your telephone:"),
        ("P", "Ada Miller, PhD"),
        ("P", "October 2020"),
    ] {
        let line = d.elem(None, tag);
        bold(&mut d, line, y, text);
        d.para(None, 0, y - 16.0, TEXT);
        y -= 50.0;
    }
    let last = d.elem(None, "P");
    bold(&mut d, last, y, "The town hall");
    d.finish()
}

/// A heading tag that holds only a blank, and a heading that is a paragraph.
pub fn blank_heading() -> Vec<u8> {
    let mut d = with_bold_font();
    let blank = d.elem(None, "H1");
    d.text(blank, 0, 72.0, 740.0, 20.0, " ");
    let heading = d.elem(None, "P");
    bold(&mut d, heading, 700.0, "How to plant a tree");
    d.para(None, 0, 684.0, TEXT);
    d.finish()
}

/// Tagged headings in large letters, and paragraphs in bold ones that start a part as well: one
/// with a paragraph below it, and one with a number and a line. The others are no headings: a
/// label, a sign with its meaning, a reference, a line of a title page and the terms of a glossary.
pub fn bold_unlike_others() -> Vec<u8> {
    let mut d = with_bold_font();
    let long = "Water a young tree twice a week, and an old one after a dry month. In the";
    let end = "summer, the town asks everybody to help with a can of water.";
    let mut y = 750.0;
    let mut part = |tag: &str, text: &str, below: &[&str]| {
        let line = d.elem(None, tag);
        match tag {
            "P" => bold(&mut d, line, y, text),
            _ => d.text(line, 0, 72.0, y, 20.0, text),
        }
        let paragraph = d.elem(None, "P");
        for text in below {
            y -= 14.0;
            d.text(paragraph, 0, 72.0, y, 12.0, text);
        }
        y -= 24.0;
    };
    part("H1", "The trees of our town", &[long, end]);
    part("P", "How to plant a tree", &[long, end]);
    part("P", "2.1 When to water it", &[TEXT]);
    part("P", "What you need:", &[long, end]);
    part("P", "* = needed", &[long, end]);
    part("P", "See the map of the town", &[long, end]);
    part("P", "The town hall", &[TEXT]);
    part("H1", "The names of the trees", &[long, end]);
    for term in ["Ash", "Beech", "Birch", "Elm", "Lime tree", "Oak"] {
        part("P", term, &[long, end]);
    }
    d.finish()
}

/// Lines in large or bold letters that are no headings, each with a text below it: the text of a
/// figure, a term, a source, a date, two names, a sentence, a number and a list. The line after them
/// has only an address below it, and the last ones are terms of an index.
pub fn other() -> Vec<u8> {
    let mut d = with_bold_font();
    let lines = [
        "Figure 1. The trees by age",
        "must not",
        "[Town Hall 2020]",
        "October 2020",
        "Ada M. Miller",
        "Ada Miller, PhD",
        "Never cut a tree yourself.",
    ];
    let mut y = 740.0;
    for text in lines {
        let line = d.elem(None, "P");
        bold(&mut d, line, y, text);
        d.para(None, 0, y - 16.0, TEXT);
        y -= 50.0;
    }
    let number = d.elem(None, "P");
    d.text(number, 0, 72.0, y, 20.0, "12,345");
    d.para(None, 0, y - 20.0, TEXT);
    list(
        &mut d,
        y - 60.0,
        &["Trees of the park", "Trees of the streets"],
    );
    d.para(None, 0, y - 100.0, TEXT);
    let last = d.elem(None, "P");
    bold(&mut d, last, y - 130.0, "The town hall");
    d.para(None, 0, y - 146.0, "1300 Station Street, House 31, Room 4");
    for (term, entry, y) in [
        (
            "Trees",
            "Trees next to a street or a house  8.34",
            y - 170.0,
        ),
        (
            "Watering cans",
            "See also Water for each month of the year",
            y - 200.0,
        ),
    ] {
        let line = d.elem(None, "P");
        bold(&mut d, line, y, term);
        d.para(None, 0, y - 14.0, entry);
    }
    d.finish()
}
