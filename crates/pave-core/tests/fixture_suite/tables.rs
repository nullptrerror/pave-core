// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

//! Tables that are tagged as paragraphs, and numbers beside each other that are no table.
use super::builder::{pdf_str, Doc};
use lopdf::ObjectId;

/// Texts beside each other, each at its place from the left.
fn row(d: &mut Doc, element: ObjectId, page: usize, y: f32, cells: &[(f32, &str)]) {
    for &(x, text) in cells {
        d.text_in(element, page, "F1", x, y, 12.0, &pdf_str(text));
    }
}

const TREES: [[&str; 4]; 5] = [
    ["Street", "2024", "2025", "2026"],
    ["Oak Road", "12", "14", "13"],
    ["Mill Lane", "1,204", "1,310", "1,399"],
    ["Church Street", "7", "0", "9"],
    ["All", "+4.5 %", "-3 %", "+8 %"],
];

/// Three tables without their tags: each row is a paragraph, each cell is a paragraph, and all of it
/// is one paragraph. The text beside the second one is no part of it, and the name of some rows in
/// the first one does not end it.
pub fn paragraphs() -> Vec<u8> {
    let mut d = Doc::new();
    let title = d.elem(None, "H1");
    d.text(title, 0, 72.0, 740.0, 20.0, "The trees of our town");
    let columns = [72.0, 220.0, 300.0, 380.0];
    let mut y = 700.0;
    for texts in TREES {
        let line = d.elem(None, "P");
        let cells = [0, 1, 2, 3].map(|at| (columns[at], texts[at]));
        row(&mut d, line, 0, y, &cells);
        y -= 20.0;
        if texts[0] == "Mill Lane" {
            d.para(None, 0, y, "    In the old town");
            y -= 20.0;
        }
    }
    y -= 60.0;
    let text = d.elem(None, "P");
    for (at, line) in [
        "This is about",
        "all of the trees",
        "that we have in",
        "our old town",
        "and its park.",
    ]
    .into_iter()
    .enumerate()
    {
        row(&mut d, text, 0, y - 20.0 * at as f32, &[(72.0, line)]);
    }
    for texts in TREES {
        for (at, text) in texts.into_iter().enumerate() {
            let cell = d.elem(None, "P");
            row(&mut d, cell, 0, y, &[(150.0 + columns[at], text)]);
        }
        y -= 20.0;
    }
    y -= 60.0;
    let all = d.elem(None, "P");
    for texts in TREES {
        let cells = [0, 1, 2, 3].map(|at| (columns[at], texts[at]));
        row(&mut d, all, 0, y, &cells);
        y -= 14.0;
    }
    d.finish()
}

/// Numbers beside each other that are no table without tags: the lines of a form with their numbers
/// on both sides, two rows, one column of numbers, a matrix, numbers with commas, and a table with
/// its tags.
pub fn others() -> Vec<u8> {
    let mut d = Doc::new();
    let title = d.elem(None, "H1");
    d.text(title, 0, 72.0, 740.0, 20.0, "The trees of our town");
    let mut y = 700.0;
    for number in ["9", "10", "11", "12", "13", "15"] {
        let line = d.elem(None, "P");
        // There is another one for one of the lines.
        let other = if number == "11" { "11a" } else { number };
        let cells = [(72.0, number), (110.0, "Water for a tree"), (400.0, other)];
        row(&mut d, line, 0, y, &cells);
        y -= 20.0;
    }
    y -= 60.0;
    for texts in &TREES[1..3] {
        let line = d.elem(None, "P");
        let cells = [(72.0, texts[0]), (220.0, texts[1]), (300.0, texts[2])];
        row(&mut d, line, 0, y, &cells);
        y -= 20.0;
    }
    y -= 60.0;
    for (street, number, who) in [
        ("Oak Road", "31", "The school"),
        ("Mill Lane", "4", "The town"),
        ("Church Street", "17", "Nobody"),
        ("Park Avenue", "8", "The school"),
    ] {
        let line = d.elem(None, "P");
        row(
            &mut d,
            line,
            0,
            y,
            &[(72.0, street), (220.0, number), (300.0, who)],
        );
        y -= 20.0;
    }
    y -= 50.0;
    let matrix = d.elem(None, "P");
    d.text(matrix, 0, 200.0, y - 14.0, 12.0, "[");
    let constants = d.elem(None, "P");
    for texts in [["0", "7", "2"], ["4", "1", "9"], ["3", "3", "0"]] {
        let cells = [0, 1, 2].map(|at| (212.0 + 30.0 * at as f32, texts[at]));
        row(&mut d, matrix, 0, y, &cells);
        let texts = texts.map(|text| format!("{text},"));
        let cells = [0, 1, 2].map(|at| (360.0 + 30.0 * at as f32, texts[at].as_str()));
        row(&mut d, constants, 0, y, &cells);
        y -= 14.0;
    }
    y -= 40.0;
    let table = d.elem(None, "Table");
    for (at, texts) in TREES.into_iter().enumerate() {
        let line = d.elem(Some(table), "TR");
        for (column, text) in texts.into_iter().enumerate() {
            let tag = if at == 0 || column == 0 { "TH" } else { "TD" };
            let cell = d.elem(Some(line), tag);
            row(&mut d, cell, 0, y, &[(72.0 + 90.0 * column as f32, text)]);
        }
        y -= 20.0;
    }
    d.finish()
}

/// Two tables without their tags that have something else beside them: a chart, whose numbers are
/// below the start of a line, and a paragraph, whose lines all have the same width.
pub fn beside() -> Vec<u8> {
    let mut d = Doc::new();
    let title = d.elem(None, "H1");
    d.text(title, 0, 72.0, 740.0, 20.0, "The trees of our town");
    let text = d.elem(None, "P");
    let table = d.elem(None, "P");
    let columns = [260.0, 360.0, 430.0, 500.0];
    let mut y = 700.0;
    let beside = ["This is about the trees", "30", "20", "10"];
    let names = ["Low Street", "High Street", "Oak Road", "Mill Lane", "All"];
    let mut others = TREES.to_vec();
    others.extend(names.map(|name| [name, "3", "14", "15"]));
    for (at, texts) in others.into_iter().enumerate() {
        if let Some(&other) = beside.get(at) {
            row(&mut d, text, 0, y, &[(72.0, other)]);
        }
        let cells = [0, 1, 2, 3].map(|at| (columns[at], texts[at]));
        row(&mut d, table, 0, y, &cells);
        y -= 20.0;
    }
    y -= 60.0;
    let text = d.elem(None, "P");
    let table = d.elem(None, "P");
    for (line, year, trees, streets) in [
        ("neighbourhoods without streets", "2005", "310", "9"),
        ("streets without neighbourhoods", "2010", "342", "12"),
        ("without neighbourhoods streets", "2015", "340", "17"),
        ("neighbourhoods streets without", "2020", "377", "17"),
    ] {
        row(&mut d, text, 0, y, &[(72.0, line)]);
        let cells = [(300.0, year), (400.0, trees), (450.0, streets)];
        row(&mut d, table, 0, y, &cells);
        y -= 20.0;
    }
    d.finish()
}
