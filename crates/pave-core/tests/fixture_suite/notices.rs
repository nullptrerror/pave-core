// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

//! Files with what may be wrong, but which only a person can judge.
use super::builder::{rect, text_string, Doc};
use super::cases::basic;
use lopdf::{dictionary, Dictionary, ObjectId};

/// The left end of a text that ends at `right`.
fn before(right: f32, text: &str) -> f32 {
    right - 7.2 * text.len() as f32
}

fn attributes(d: &mut Doc, cell: ObjectId, mut entries: Dictionary) {
    if !entries.is_empty() {
        entries.set("O", "Table");
        d.set(cell, "A", entries);
    }
}

const CITIES: [&str; 11] = [
    "Bern", "Bonn", "Cork", "Genoa", "Graz", "Lille", "Lyon", "Oslo", "Porto", "Turin", "York",
];

/// The same running lines with and without the artifact subtype.
pub fn pagination(with_subtype: bool) -> Vec<u8> {
    let mut d = basic();
    for (page, city) in CITIES.iter().take(3).enumerate() {
        if page > 0 {
            d.add_page();
        }
        d.para(None, page, 500.0, &format!("New shops opened in {city}."));
        let header = if with_subtype { "/Subtype /Header" } else { "" };
        let footer = if with_subtype { "/Subtype /Footer" } else { "" };
        d.draw(page, &format!(
            "/Artifact <</Type /Pagination {header}>> BDC BT /F1 10 Tf 72 760 Td (Town) Tj 30 0 Td (news) Tj ET EMC
             /Artifact <</Type /Pagination {footer}>> BDC BT /F1 10 Tf 532 30 Td ({}) Tj ET EMC",
            page + 1
        ));
    }
    d.finish()
}

/// Eleven pages with a tagged running header and page number, and other texts that are in the
/// same place on many pages.
pub fn running_headers() -> Vec<u8> {
    let mut d = basic();
    let table = d.elem(None, "Table");
    for (page, city) in CITIES.into_iter().enumerate() {
        if page > 0 {
            d.add_page();
        }
        let header = d.elem(None, "P");
        d.text(header, page, 72.0, 760.0, 12.0, "Quarterly report");
        let number = d.elem(None, "P");
        let text = format!("Page {} of 13", page + 3);
        d.text(number, page, before(540.0, &text), 30.0, 12.0, &text);
        let report = d.elem(None, "P");
        let text = format!("The shop in {city} sold more than last year");
        d.text(report, page, 72.0, 500.0, 12.0, &text);
        if page == 0 {
            continue;
        }
        // The title of a slide.
        let title = d.elem(None, "H2");
        d.text(title, page, 72.0, 735.0, 12.0, "Results");
        let row = d.elem(Some(table), "TR");
        for (column, text) in ["Item", "Price"].into_iter().enumerate() {
            let cell = d.elem(Some(row), "TH");
            attributes(&mut d, cell, dictionary! { "Scope" => "Column" });
            d.text(cell, page, 72.0 + 120.0 * column as f32, 710.0, 12.0, text);
        }
        let row = d.elem(Some(table), "TR");
        for (column, text) in ["Paper", "4.50"].into_iter().enumerate() {
            let cell = d.elem(Some(row), "TD");
            d.text(cell, page, 72.0 + 120.0 * column as f32, 690.0, 12.0, text);
        }
        // In the body of the page.
        let note = d.elem(None, "P");
        d.text(note, page, 72.0, 400.0, 12.0, "All prices are net");
        // Another text on each page.
        let source = d.elem(None, "P");
        let text = format!("Source: office in {city}");
        d.text(source, page, 72.0, 90.0, 12.0, &text);
        let link = d.elem(None, "Link");
        d.text(link, page, 72.0, 60.0, 12.0, "Contents");
        let to = dictionary! { "S" => "URI", "URI" => text_string("https://example.com/") };
        let entries = dictionary! { "Subtype" => "Link", "Contents" => text_string("Contents"),
        "Rect" => rect([72.0, 58.0, 130.0, 72.0]), "A" => to };
        d.annot(page, entries, Some(link));
    }
    d.finish()
}

/// Four pages that begin with a title and the same first line, and four with a running header that
/// is an artifact above the same first line.
pub fn same_first_lines() -> Vec<u8> {
    let mut d = basic();
    for city in &CITIES[..4] {
        let page = d.add_page();
        let [title, first, text] = ["H2", "P", "P"].map(|tag| d.elem(None, tag));
        d.text(title, page, 72.0, 740.0, 12.0, city);
        d.text(
            first,
            page,
            72.0,
            720.0,
            12.0,
            "This section is for members only.",
        );
        let line = format!("The shop in {city} sold more than last year");
        d.text(text, page, 72.0, 500.0, 12.0, &line);
    }
    for city in &CITIES[4..8] {
        let page = d.add_page();
        d.draw(
            page,
            "/Artifact BMC BT /F1 12 Tf 72 740 Td (Quarterly report) Tj ET EMC",
        );
        let [first, text] = ["P", "P"].map(|tag| d.elem(None, tag));
        d.text(first, page, 72.0, 720.0, 12.0, "References");
        let line = format!("The shop in {city} sold more than last year");
        d.text(text, page, 72.0, 500.0, 12.0, &line);
    }
    d.finish()
}

/// Four copies of a form, which only differ in their last line.
pub fn copies_of_a_form() -> Vec<u8> {
    let mut d = Doc::new();
    for n in 0..4 {
        let page = if n == 0 { 0 } else { d.add_page() };
        let lines = [
            (750.0, "Order form"),
            (600.0, "Name of the person who orders"),
            (500.0, "Address for the delivery"),
            (
                400.0,
                ["For the shop", "For the bank", "For you", "To keep"][n],
            ),
        ];
        for (y, text) in lines {
            let line = d.elem(None, "P");
            d.text(line, page, 72.0, y, 12.0, text);
        }
    }
    d.finish()
}

/// Two tables. In the first one, three header cells have a `/Scope` in the direction in which
/// there are no data cells.
pub fn contradictory_scopes() -> Vec<u8> {
    let mut d = basic();
    type Cell = (&'static str, Option<&'static str>, i64, &'static str);
    let column = |text| -> Cell { ("TH", Some("Column"), 1, text) };
    let row = |text| -> Cell { ("TH", Some("Row"), 1, text) };
    let data = |text| -> Cell { ("TD", None, 1, text) };
    let first: [&[Cell]; 5] = [
        &[column("Team"), ("TH", Some("Column"), 2, "Hours")],
        &[column("Name"), row("May"), row("June")],
        &[row("North"), data("12"), data("14")],
        &[column("South"), data("11"), data("13")],
        &[("TH", Some("Both"), 1, "West"), data("9"), data("8")],
    ];
    // A form, with a row that is still empty.
    let second: [&[Cell]; 3] = [
        &[column("Name"), column("Answer")],
        &[row("City"), data("")],
        &[row("Country"), data("Peru")],
    ];
    for (rows, top) in [(&first[..], 600.0), (&second[..], 400.0)] {
        let table = d.elem(None, "Table");
        for (r, cells) in rows.iter().enumerate() {
            let row = d.elem(Some(table), "TR");
            for (c, &(tag, scope, span, text)) in cells.iter().enumerate() {
                let cell = d.elem(Some(row), tag);
                let mut entries = Dictionary::new();
                if let Some(scope) = scope {
                    entries.set("Scope", scope);
                }
                if span > 1 {
                    entries.set("ColSpan", span);
                }
                attributes(&mut d, cell, entries);
                if !text.is_empty() {
                    let (x, y) = (72.0 + 120.0 * c as f32, top - 20.0 * r as f32);
                    d.text(cell, 0, x, y, 12.0, text);
                }
            }
        }
    }
    d.finish()
}

/// Links whose `/IsMap` is true, is false and is not there.
pub fn server_maps() -> Vec<u8> {
    let mut d = basic();
    for (n, is_map) in [Some(true), Some(false), None].into_iter().enumerate() {
        let y = 600.0 - 30.0 * n as f32;
        let link = d.elem(None, "Link");
        d.text(link, 0, 72.0, y, 12.0, "City map");
        let mut to = dictionary! { "S" => "URI", "URI" => text_string("https://example.com/map") };
        if let Some(is_map) = is_map {
            to.set("IsMap", is_map);
        }
        let entries = dictionary! { "Subtype" => "Link", "Contents" => text_string("City map"),
        "Rect" => rect([72.0, y - 2.0, 130.0, y + 12.0]), "A" => to };
        d.annot(0, entries, Some(link));
    }
    d.finish()
}
