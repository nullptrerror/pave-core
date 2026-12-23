// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

//! The documents of `scripts/benchmark.mjs`. They are made when they are needed, because they have
//! many megabytes.
use super::builder::{rect, Doc};
use super::large;
use lopdf::{dictionary, Object, ObjectId, Stream};
use std::fmt::Write;

type Build = fn() -> Vec<u8>;

/// The documents by their names. Files with `inline` or `plain` in the name are for comparison with
/// the one before them.
pub const DOCUMENTS: [(&str, Build); 10] = [
    ("ordinary-12-pages", || pages(12, 0)),
    ("large-lists", large::document),
    ("pages-756", || pages(756, 90)),
    ("pages-5364", || simple_pages(5_364)),
    ("form-empty", || drawn_form(2_000, "0 0 m 9 9 l n\n", true)),
    ("form-empty-none", || drawn_form(2_000, "", true)),
    ("form-paths", || drawn_form(400, PATH, true)),
    ("form-paths-inline", || drawn_form(400, PATH, false)),
    ("content-33-mib", || long_content(33, true)),
    ("content-33-mib-plain", || long_content(33, false)),
];

/// A path with a few points, so that the pages stay below the limits of a scan
const PATH: &str = "80 80 m 90 85 l 99 95 l 95 120 l 90 130 90 140 85 150 c 80 145 75 140 70 130 c 65 120 l 70 100 l h f\n";
/// The size of a form that many pages draw
const FORM: usize = 100 << 10;

/// Pages with a bit of everything, and `lines` more lines of small text on each.
fn pages(count: usize, lines: usize) -> Vec<u8> {
    let mut d = Doc::new();
    d.para(None, 0, 740.0, "The first page");
    let form = large::field_look(&mut d);
    for number in 0..count - 1 {
        let page = large::mixed_page(&mut d, number, form);
        for line in 0..lines {
            let paragraph = d.elem(None, "P");
            let text =
                format!("Line {line} of page {number}, which goes on for a while and ends here.");
            let y = 170.0 - 1.5 * line as f32;
            d.text(paragraph, page, 300.0, y, 4.0, &text);
        }
    }
    d.finish()
}

/// Pages with a heading and twenty lines of text each.
fn simple_pages(count: usize) -> Vec<u8> {
    let mut d = Doc::new();
    for page in 0..count {
        if page > 0 {
            d.add_page();
        }
        let heading = d.elem(None, if page == 0 { "H1" } else { "H2" });
        d.text(heading, page, 72.0, 740.0, 16.0, &format!("Page {page}"));
        for line in 0..20 {
            let y = 700.0 - 20.0 * line as f32;
            d.para(
                None,
                page,
                y,
                &format!("Line {line} of page {page}, with some more words"),
            );
        }
    }
    d.finish()
}

/// Pages that all paint the same artifact: as one form, or with the operators in each page.
fn drawn_form(count: usize, operators: &str, as_form: bool) -> Vec<u8> {
    let mut d = Doc::new();
    let content = operators.repeat(FORM.checked_div(operators.len()).unwrap_or(0));
    let form = as_form.then(|| {
        let mut stream = Stream::new(
            dictionary! { "Type" => "XObject", "Subtype" => "Form", "BBox" => rect([0.0, 0.0, 612.0, 792.0]) },
            content.clone().into_bytes(),
        );
        stream.compress().expect("compressed");
        d.d.add_object(stream)
    });
    for page in 0..count {
        if page > 0 {
            d.add_page();
        }
        d.para(None, page, 740.0, &format!("Page {page}"));
        match form {
            Some(form) => {
                d.resources[page].set("XObject", dictionary! { "Letterhead" => form });
                d.draw(page, "/Artifact BMC /Letterhead Do EMC");
            }
            None => d.draw(page, &format!("/Artifact BMC\n{content}EMC")),
        }
    }
    compressed(d)
}

/// A page with a drawing of `size` MiB.
fn long_content(size: usize, is_compressed: bool) -> Vec<u8> {
    let mut d = Doc::new();
    d.para(None, 0, 740.0, "A page with a large drawing");
    let mut drawing = String::from("/Artifact BMC\n");
    let mut n = 0_usize;
    while drawing.len() < size << 20 {
        // Long paths with many points, as in maps
        let (x, y) = (72 + n * 7 % 400, 72 + n * 13 % 600);
        write!(drawing, "{x} {y} m").unwrap();
        for point in 0..200 {
            let (dx, dy) = (point * 3 % 50, point * 7 % 40);
            write!(drawing, " {}.25 {}.75 l", x + dx, y + dy).unwrap();
        }
        drawing.push_str(" S\n");
        n += 1;
    }
    d.draw(0, &(drawing + "EMC"));
    if is_compressed {
        compressed(d)
    } else {
        d.finish()
    }
}

/// Writes a document with compressed page contents.
fn compressed(mut d: Doc) -> Vec<u8> {
    let pages: Vec<ObjectId> = d.pages.clone();
    d.patches.push(Box::new(move |doc| {
        let contents: Vec<ObjectId> = pages
            .iter()
            .filter_map(|page| {
                doc.get_dictionary(*page)
                    .ok()?
                    .get(b"Contents")
                    .ok()?
                    .as_reference()
                    .ok()
            })
            .collect();
        for id in contents {
            if let Ok(Object::Stream(stream)) = doc.get_object_mut(id) {
                stream.compress().expect("compressed");
            }
        }
    }));
    d.finish()
}
