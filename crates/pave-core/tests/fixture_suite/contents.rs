// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

//! Tables of contents that are tagged as paragraphs, and lines with a number at their end that are
//! none.
use super::builder::{pdf_str, Doc};
use lopdf::ObjectId;

/// A text and, far to the right of it, a number.
fn with_number(d: &mut Doc, element: ObjectId, page: usize, y: f32, text: &str, number: &str) {
    for (x, text) in [(72.0, text), (500.0, number)] {
        d.text_in(element, page, "F1", x, y, 12.0, &pdf_str(text));
    }
}

/// Three tables of contents without their tags: paragraphs with dots in front of the numbers on two
/// pages, one of which has two lines, and the name of a part between them; paragraphs with a gap;
/// and one element for all lines.
pub fn paragraphs() -> Vec<u8> {
    let mut d = Doc::new();
    d.add_page();
    let title = d.elem(None, "H1");
    d.text(title, 0, 72.0, 740.0, 20.0, "The trees of our town");
    let heading = d.elem(None, "H2");
    d.text(heading, 0, 72.0, 700.0, 16.0, "Contents");
    d.para(None, 0, 670.0, "1. How to plant a tree ........... 2");
    d.para(None, 0, 650.0, "2. Water . . . . . . . . . . . . . 3");
    let long = d.elem(None, "P");
    let lines = [
        "3. What everybody can do for the old",
        "trees in a dry summer ............ 10",
    ];
    for (line, text) in (0..).zip(lines) {
        d.text(long, 0, 72.0, 630.0 - 14.0 * line as f32, 12.0, text);
    }
    d.para(None, 0, 590.0, "Annexes");
    d.para(None, 0, 570.0, "4. All streets with trees ........ 10");
    d.para(None, 0, 40.0, "Town hall, 2 June 2026");
    d.para(None, 1, 740.0, "5. The price of a tree ........... 14");
    d.para(None, 1, 720.0, "6. Whom to ask ................... 15");

    let heading = d.elem(None, "H2");
    d.text(heading, 1, 72.0, 680.0, 16.0, "Pictures");
    let pictures = ["An oak", "A beech", "A can", "A bench", "The park"];
    for (at, picture) in pictures.into_iter().enumerate() {
        let entry = d.elem(None, "P");
        let y = 650.0 - 20.0 * at as f32;
        with_number(&mut d, entry, 1, y, picture, &(2 * at + 3).to_string());
    }

    let heading = d.elem(None, "H2");
    d.text(heading, 1, 72.0, 500.0, 16.0, "Tables");
    let all = d.elem(None, "P");
    let tables = ["Streets", "Prices", "Cans of water", "Benches", "Storms"];
    for (at, table) in tables.into_iter().enumerate() {
        let y = 470.0 - 14.0 * at as f32;
        with_number(&mut d, all, 1, y, table, &(at + 4).to_string());
    }
    d.finish()
}

/// Lines that end with a number, but are no table of contents: names that count, a list of prices,
/// too few lines, numbers in a sentence, a table, the lines of a form, an index, and the footers of
/// all pages; and a table of contents with its tags.
pub fn others() -> Vec<u8> {
    let mut d = Doc::new();
    d.add_page();
    let title = d.elem(None, "H1");
    d.text(title, 0, 72.0, 740.0, 20.0, "The trees of our town");
    for at in 0..6 {
        let y = 710.0 - 20.0 * at as f32;
        d.para(None, 0, y, &format!("Street {}", at + 1));
    }
    let prices = [("Oak", 90), ("Beech", 85), ("Can", 9), ("Bench", 250)];
    for (at, (name, price)) in prices.into_iter().cycle().take(8).enumerate() {
        let line = d.elem(None, "P");
        let y = 580.0 - 20.0 * at as f32;
        with_number(&mut d, line, 0, y, name, &price.to_string());
    }
    d.para(None, 0, 400.0, "This is about the old trees in the park.");
    for (y, text) in [
        (380.0, "Planted by the school ....... 12"),
        (360.0, "Planted by the town ......... 40"),
        (340.0, "Planted by others ........... 61"),
    ] {
        d.para(None, 0, y, text);
    }
    for at in 0..5 {
        let y = 300.0 - 20.0 * at as f32;
        let text = format!(
            "The school planted its trees in the spring of {}",
            2016 + at
        );
        d.para(None, 0, y, &text);
    }
    let table = d.elem(None, "Table");
    for at in 0..6 {
        let row = d.elem(Some(table), "TR");
        let y = 740.0 - 20.0 * at as f32;
        let cells = [
            ("Trees after a storm".to_string(), 72.0),
            ((3 + at).to_string(), 300.0),
        ];
        for (text, x) in cells {
            let cell = d.elem(Some(row), if at == 0 { "TH" } else { "TD" });
            let text_of = d.elem(Some(cell), "P");
            d.text(text_of, 1, x, y, 12.0, &text);
        }
    }
    let toc = d.elem(None, "TOC");
    for at in 0..5 {
        let entry = d.elem(Some(toc), "TOCI");
        let y = 580.0 - 20.0 * at as f32;
        let text = format!("Part {} ........... {}", at + 1, at + 2);
        d.text(entry, 1, 72.0, y, 12.0, &text);
    }
    // The numbers of the lines of a form are in front of its fields.
    for at in 0..6 {
        let y = 440.0 - 20.0 * at as f32;
        d.para(None, 1, y, "Water for the trees ...........");
        let number = d.elem(None, "P");
        d.text(number, 1, 300.0, y, 12.0, &(at + 1).to_string());
    }
    // Some of the numbers of an index follow each other.
    let pages = [2, 5, 7, 8, 11, 12, 3, 9, 1, 14, 6, 2, 10];
    for (at, number) in pages.into_iter().enumerate() {
        let entry = d.elem(None, "P");
        let y = 310.0 - 14.0 * at as f32;
        let word = format!("Word {}", ('A'..).nth(at).unwrap_or('A'));
        with_number(&mut d, entry, 1, y, &word, &number.to_string());
    }
    for page in 0..6 {
        if page > 1 {
            d.add_page();
        }
        let footer = d.elem(None, "P");
        let number = (page + 1).to_string();
        with_number(&mut d, footer, page, 40.0, "Trees", &number);
    }
    // The numbers of the lines of another form are on both sides.
    for at in 0..6 {
        let line = d.elem(None, "P");
        let y = 740.0 - 20.0 * at as f32;
        let number = (at + 1).to_string();
        for (x, text) in [(72.0, number.as_str()), (110.0, "A can"), (500.0, &number)] {
            d.text(line, 3, x, y, 12.0, text);
        }
    }
    d.finish()
}
