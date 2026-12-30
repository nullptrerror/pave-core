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

const LONG: &str = "Water a young tree twice a week, and an old one after a dry month. In the";
const END: &str = "summer, the town asks everybody to help with a can of water.";

/// Lines of one element, each with its font, its size and the distance to the line above.
fn lines(d: &mut Doc, element: ObjectId, y: &mut f32, lines: &[(&str, f32, f32, &str)]) {
    for &(font, size, distance, text) in lines {
        *y -= distance;
        d.text_in(element, 0, font, 72.0, *y, size, &pdf_str(text));
    }
}

/// Headings that are in one element with their text: one in a paragraph, and four in a section that
/// has no other tags, of which the first is larger than the second right below it.
pub fn in_text() -> Vec<u8> {
    let mut d = with_bold_font();
    let title = d.elem(None, "H1");
    d.text(title, 0, 72.0, 740.0, 20.0, "The trees of our town");
    let mut y = 720.0;
    let paragraph = d.elem(None, "P");
    let first = [
        ("B", 12.0, 0.0, "How to plant a tree"),
        ("F1", 12.0, 14.0, LONG),
        ("F1", 12.0, 14.0, END),
    ];
    lines(&mut d, paragraph, &mut y, &first);
    let section = d.elem(None, "Sect");
    let others = [
        ("B", 18.0, 40.0, "The park"),
        ("B", 12.0, 20.0, "Its trees"),
        ("F1", 12.0, 14.0, LONG),
        ("F1", 12.0, 14.0, END),
        ("B", 12.0, 14.0, "Its paths"),
        (
            "F1",
            12.0,
            14.0,
            "They are closed in the winter, and after each storm.",
        ),
        ("F1", 12.0, 14.0, "Three benches of wood"),
        ("B", 12.0, 28.0, "4 Its opening hours"),
        (
            "F1",
            12.0,
            14.0,
            "From eight in the morning to eight in the evening",
        ),
    ];
    lines(&mut d, section, &mut y, &others);
    d.finish()
}

/// Bold lines in an element that are no headings: the start of a sentence, its end, a name with its
/// address, a label, the first row of a table without tags, and the first words of an item.
pub fn not_in_text() -> Vec<u8> {
    let mut d = with_bold_font();
    let title = d.elem(None, "H1");
    d.text(title, 0, 72.0, 740.0, 20.0, "The trees of our town");
    let mut y = 720.0;
    let elements: [&[(&str, f32, f32, &str)]; 4] = [
        &[("B", 12.0, 0.0, LONG), ("F1", 12.0, 14.0, END)],
        &[
            ("F1", 12.0, 0.0, LONG),
            ("B", 12.0, 14.0, "month of August"),
            ("F1", 12.0, 28.0, LONG),
            ("F1", 12.0, 14.0, END),
        ],
        &[
            ("B", 12.0, 0.0, "The town hall"),
            ("F1", 12.0, 14.0, "1300 Station Street, House 31"),
            ("F1", 12.0, 14.0, "Room 4, Floor 2, 20460 Treetown"),
        ],
        &[
            ("B", 12.0, 0.0, "What you need:"),
            ("F1", 12.0, 14.0, LONG),
            ("F1", 12.0, 14.0, END),
        ],
    ];
    for element in elements {
        y -= 30.0;
        let paragraph = d.elem(None, "P");
        lines(&mut d, paragraph, &mut y, element);
    }
    let table = d.elem(None, "P");
    for (row, font) in ["B", "F1", "F1"].into_iter().enumerate() {
        y -= if row == 0 { 30.0 } else { 14.0 };
        for (column, text) in ["The name of the tree", "How high it is after a year"]
            .iter()
            .enumerate()
        {
            let x = 72.0 + 240.0 * column as f32;
            d.text_in(table, 0, font, x, y, 12.0, &pdf_str(text));
        }
    }
    let list = d.elem(None, "L");
    let item = d.elem(Some(list), "LI");
    let body = d.elem(Some(item), "LBody");
    let words = [
        ("B", 12.0, 30.0, "Oak"),
        ("F1", 12.0, 14.0, LONG),
        ("F1", 12.0, 14.0, END),
    ];
    lines(&mut d, body, &mut y, &words);
    d.finish()
}

/// A form without headings: its title has only labels below it, and a line in the same element.
pub fn title_above_labels() -> Vec<u8> {
    let mut d = with_bold_font();
    d.para(None, 0, 760.0, "Town hall");
    let title = d.elem(None, "P");
    let mut y = 730.0;
    let name = [
        ("B", 16.0, 0.0, "Request for a tree"),
        ("F1", 12.0, 18.0, "Form 12"),
    ];
    lines(&mut d, title, &mut y, &name);
    for label in ["Your name", "Your street", "Tree"] {
        y -= 60.0;
        d.para(None, 0, y, label);
    }
    d.finish()
}

/// The headers of a table without tags, which are beside each other at the top of a page.
pub fn headers_beside() -> Vec<u8> {
    let mut d = with_bold_font();
    for (row, texts) in [["Each month", "Each year"], ["4 cans", "48 cans"]]
        .iter()
        .enumerate()
    {
        for (column, text) in texts.iter().enumerate() {
            let cell = d.elem(None, "P");
            let (x, y) = (72.0 + 200.0 * column as f32, 740.0 - 60.0 * row as f32);
            let font = if row == 0 { "B" } else { "F1" };
            d.text_in(cell, 0, font, x, y, 12.0, &pdf_str(text));
        }
    }
    d.para(None, 0, 600.0, LONG);
    d.finish()
}

/// Small bold capital letters on three pages: a page header, and on the first page a heading and
/// the name of a box with small text. A bold line above a web address is a heading as well.
pub fn small_capitals() -> Vec<u8> {
    let mut d = with_bold_font();
    for page in 0..3 {
        if page > 0 {
            d.add_page();
            let font = named_font(&mut d, "PaveBox-Bold", 700);
            d.add_font(page, "B", font);
        }
        let header = d.elem(None, "P");
        d.text_in(
            header,
            page,
            "B",
            72.0,
            760.0,
            9.0,
            &pdf_str("TREES OF TREETOWN"),
        );
        let below = 742.0 - 10.0 * page as f32;
        d.para(None, page, below, LONG);
        d.para(None, page, below - 14.0, END);
    }
    for (font, size, y, text) in [
        ("B", 9.0, 640.0, "WHO CAN HELP"),
        ("F1", 12.0, 624.0, TEXT),
        ("B", 9.0, 560.0, "TOWN HALL"),
        ("F1", 9.0, 548.0, "asks everybody to help with water"),
        ("B", 12.0, 500.0, "The list of all trees"),
        (
            "F1",
            12.0,
            484.0,
            "https://example.com/list-of-trees/7trees",
        ),
    ] {
        let line = d.elem(None, "P");
        d.text_in(line, 0, font, 72.0, y, size, &pdf_str(text));
    }
    d.finish()
}

/// A document without tagged headings whose single-item list headings sit directly above a table
/// or carry a trailing empty list item.
pub fn list_headings_unheaded() -> Vec<u8> {
    let mut d = with_bold_font();
    let title = d.elem(None, "P");
    d.text(title, 0, 72.0, 750.0, 18.0, "Procurement guide");
    d.para(None, 0, 726.0, LONG);
    d.para(None, 0, 712.0, END);

    // Bold single-item list heading directly above a table (not the document title).
    list(&mut d, 668.0, &["F. Use of Competition"]);
    let table = d.elem(None, "Table");
    for (row, cells) in [["Item", "Details"], ["1", "Question about competition"]]
        .iter()
        .enumerate()
    {
        let tr = d.elem(Some(table), "TR");
        for (column, text) in cells.iter().enumerate() {
            let cell = d.elem(Some(tr), if row == 0 { "TH" } else { "TD" });
            if row == 0 {
                d.set(
                    cell,
                    "A",
                    dictionary! { "O" => name("Table"), "Scope" => name("Column") },
                );
            }
            let (x, y) = (72.0 + 80.0 * column as f32, 644.0 - 18.0 * row as f32);
            d.text(cell, 0, x, y, 12.0, text);
        }
    }

    // Bold same-size paragraph directly above a table stays quiet (often a table caption).
    let caption = d.elem(None, "P");
    bold(&mut d, caption, 578.0, "Summary of bids");
    let table2 = d.elem(None, "Table");
    for (row, cells) in [["Bid", "Status"], ["A", "Open"]].iter().enumerate() {
        let tr = d.elem(Some(table2), "TR");
        for (column, text) in cells.iter().enumerate() {
            let cell = d.elem(Some(tr), if row == 0 { "TH" } else { "TD" });
            if row == 0 {
                d.set(
                    cell,
                    "A",
                    dictionary! { "O" => name("Table"), "Scope" => name("Column") },
                );
            }
            let (x, y) = (72.0 + 80.0 * column as f32, 554.0 - 18.0 * row as f32);
            d.text(cell, 0, x, y, 12.0, text);
        }
    }

    // Bold single-item list heading with a trailing empty LI followed by body prose.
    let l = d.elem(None, "L");
    let li = d.elem(Some(l), "LI");
    let body = d.elem(Some(li), "LBody");
    bold(
        &mut d,
        body,
        480.0,
        "5.3 Irreversible Commitment of Resources",
    );
    let _empty_li = d.elem(Some(l), "LI");
    let p = d.elem(None, "P");
    d.text(p, 0, 72.0, 460.0, 12.0, LONG);
    d.text(p, 0, 72.0, 446.0, 12.0, END);
    d.finish()
}

/// A document that already has tagged headings, plus single-item bold list headings followed by
/// multi-line paragraphs (one with a trailing empty list item).
pub fn list_headings_in_headed() -> Vec<u8> {
    let mut d = with_bold_font();
    let title = d.elem(None, "H1");
    d.text(title, 0, 72.0, 740.0, 20.0, "City tree program");
    let intro = d.elem(None, "P");
    d.text(intro, 0, 72.0, 710.0, 12.0, LONG);
    d.text(intro, 0, 72.0, 696.0, 12.0, END);

    list(
        &mut d,
        650.0,
        &["4. What activities will these funds support?"],
    );
    let p1 = d.elem(None, "P");
    d.text(p1, 0, 72.0, 630.0, 12.0, LONG);
    d.text(p1, 0, 72.0, 616.0, 12.0, END);

    let l = d.elem(None, "L");
    let li = d.elem(Some(l), "LI");
    let body = d.elem(Some(li), "LBody");
    bold(&mut d, body, 570.0, "I. Overview");
    let _empty_li = d.elem(Some(l), "LI");
    let p2 = d.elem(None, "P");
    d.text(p2, 0, 72.0, 550.0, 12.0, LONG);
    d.text(p2, 0, 72.0, 536.0, 12.0, END);
    d.finish()
}

/// Valid look-alike single-item and multi-item lists that must not trigger `heading-text/in-list`:
/// a bulleted bold item, a large URL item, a label ending in a colon, a sentence ending in a
/// period, a nested single-item list, a two-item bold list, a bold paragraph caption above a
/// table, and a single-item list followed only by a short line.
pub fn list_headings_controls() -> Vec<u8> {
    let mut d = with_bold_font();
    let title = d.elem(None, "H1");
    d.text(title, 0, 72.0, 745.0, 20.0, "Community notes");

    let mut y = 710.0;
    let body_after = |d: &mut Doc, y: f32| {
        let p = d.elem(None, "P");
        d.text(p, 0, 72.0, y - 16.0, 12.0, LONG);
        d.text(p, 0, 72.0, y - 30.0, 12.0, END);
    };

    // 1. Bulleted single-item bold list.
    list(&mut d, y, &["- Keep the park gate closed"]);
    body_after(&mut d, y);
    y -= 62.0;

    // 2. Large URL single-item list (slide-deck look-alike).
    let url_list = d.elem(None, "L");
    let url_li = d.elem(Some(url_list), "LI");
    let url_body = d.elem(Some(url_li), "LBody");
    d.text(url_body, 0, 72.0, y, 16.0, "https://example.com/park-guide");
    body_after(&mut d, y);
    y -= 62.0;

    // 3. Label ending in a colon.
    list(&mut d, y, &["Required tools:"]);
    body_after(&mut d, y);
    y -= 62.0;

    // 4. Sentence ending in a period.
    list(&mut d, y, &["Bring water for the saplings."]);
    body_after(&mut d, y);
    y -= 62.0;

    // 5. Genuine two-item bold list.
    list(&mut d, y, &["1. First tree", "2. Second tree"]);
    body_after(&mut d, y - 20.0);
    y -= 82.0;

    // 6. Nested single-item list inside another list.
    let outer = d.elem(None, "L");
    let outer_li = d.elem(Some(outer), "LI");
    let outer_body = d.elem(Some(outer_li), "LBody");
    d.text(outer_body, 0, 72.0, y, 12.0, "Steps for volunteers");
    let inner = d.elem(Some(outer_body), "L");
    let inner_li = d.elem(Some(inner), "LI");
    let inner_body = d.elem(Some(inner_li), "LBody");
    bold(&mut d, inner_body, y - 16.0, "1. Dig the hole");
    body_after(&mut d, y - 16.0);
    y -= 78.0;

    // 7. Single-item bold list followed only by a short one-line note.
    list(&mut d, y, &["1. Single short note"]);
    d.para(None, 0, y - 16.0, "See office desk.");
    y -= 48.0;

    // 8. Bold paragraph caption directly above a table.
    let caption = d.elem(None, "P");
    bold(&mut d, caption, y, "Monthly totals");
    let table = d.elem(None, "Table");
    for (row, cells) in [["Month", "Trees"], ["May", "12"]].iter().enumerate() {
        let tr = d.elem(Some(table), "TR");
        for (column, text) in cells.iter().enumerate() {
            let cell = d.elem(Some(tr), if row == 0 { "TH" } else { "TD" });
            if row == 0 {
                d.set(
                    cell,
                    "A",
                    dictionary! { "O" => name("Table"), "Scope" => name("Column") },
                );
            }
            let (x, ty) = (72.0 + 80.0 * column as f32, y - 20.0 - 16.0 * row as f32);
            d.text(cell, 0, x, ty, 12.0, text);
        }
    }
    d.finish()
}

/// An unheaded document whose body sits inside a layout table, leaving only a bold title
/// paragraph outside the table.
pub fn table_title() -> Vec<u8> {
    let mut d = with_bold_font();
    let title = d.elem(None, "P");
    d.text_in(
        title,
        0,
        "B",
        85.0,
        740.0,
        14.0,
        &pdf_str("Summary Report for Annual Tree Inspection"),
    );
    let table = d.elem(None, "Table");
    for (row, cells) in [
        ["Section", "Details"],
        [
            "Overview",
            "Water a young tree twice a week, and an old one after a dry month in summer.",
        ],
        [
            "Location",
            "North park meadow next to the river path and community garden entrance.",
        ],
        [
            "Findings",
            "All twelve oak saplings survived the dry spell and show healthy new leaves.",
        ],
    ]
    .iter()
    .enumerate()
    {
        let tr = d.elem(Some(table), "TR");
        for (column, text) in cells.iter().enumerate() {
            let cell = d.elem(Some(tr), if row == 0 { "TH" } else { "TD" });
            if row == 0 {
                d.set(
                    cell,
                    "A",
                    dictionary! { "O" => name("Table"), "Scope" => name("Column") },
                );
            }
            let p = d.elem(Some(cell), "P");
            let x = if column == 0 { 40.0 } else { 140.0 };
            let y = 710.0 - 18.0 * row as f32;
            d.text(p, 0, x, y, 10.0, text);
        }
    }
    d.finish()
}

/// A single-element Part containing a right-aligned bold header above a left-aligned heading, and
/// a full-width paragraph separated by a clear vertical gap from the bold heading below it.
pub fn banner_and_gap_in_part() -> Vec<u8> {
    let mut d = with_bold_font();
    let h1 = d.elem(None, "H1");
    d.text(h1, 0, 72.0, 760.0, 20.0, "Park handbook");
    let part = d.elem(None, "Part");
    d.text_in(
        part,
        0,
        "B",
        380.0,
        740.0,
        13.0,
        &pdf_str("Municipal Parks Office"),
    );
    d.text_in(
        part,
        0,
        "B",
        72.0,
        700.0,
        12.0,
        &pdf_str("How to submit forms"),
    );
    d.text(
        part,
        0,
        72.0,
        682.0,
        10.0,
        "Send your completed form together with a short map of the site before the spring.",
    );
    d.text(
        part,
        0,
        72.0,
        668.0,
        10.0,
        "Keep a copy for your records and write your reference number on the front page.",
    );
    // Clear vertical gap (> 0.8 * height) after a full-width paragraph line before a bold heading.
    d.text_in(
        part,
        0,
        "B",
        72.0,
        640.0,
        10.0,
        &pdf_str("Where to mail your packet"),
    );
    d.text(
        part,
        0,
        72.0,
        626.0,
        10.0,
        "Mail all forms to the central district desk by the first Friday of the month.",
    );
    d.text(
        part,
        0,
        72.0,
        612.0,
        10.0,
        "Office hours run from nine in the morning to five in the afternoon each weekday.",
    );
    d.finish()
}

/// Valid look-alikes for layout-based untagged heading checks: a two-column untagged table with
/// one-line cells and a bold sentence start wrapping naturally inside one element.
pub fn layout_controls() -> Vec<u8> {
    let mut d = with_bold_font();
    let h1 = d.elem(None, "H1");
    d.text(h1, 0, 72.0, 750.0, 20.0, "Park handbook");
    // Give the document normal 10pt body text.
    let intro = d.elem(None, "P");
    d.text(intro, 0, 72.0, 720.0, 10.0, LONG);
    d.text(intro, 0, 72.0, 706.0, 10.0, END);

    // Two-column untagged table with one-line cells (>25 chars) below bold column headers.
    let col1 = d.elem(None, "P");
    d.text_in(col1, 0, "B", 72.0, 660.0, 10.0, &pdf_str("Column One"));
    let col2 = d.elem(None, "P");
    d.text_in(col2, 0, "B", 320.0, 660.0, 10.0, &pdf_str("Column Two"));
    let row1_c1 = d.elem(None, "P");
    d.text(
        row1_c1,
        0,
        72.0,
        642.0,
        10.0,
        "A single line entry in column one.",
    );
    let row1_c2 = d.elem(None, "P");
    d.text(
        row1_c2,
        0,
        320.0,
        642.0,
        10.0,
        "A single line entry in column two.",
    );

    // Bold start of a wrapped sentence inside one paragraph.
    let p = d.elem(None, "P");
    d.text_in(p, 0, "B", 72.0, 580.0, 10.0, &pdf_str(LONG));
    d.text(p, 0, 72.0, 566.0, 10.0, END);
    d.finish()
}

/// Split headings across non-standard patterns:
/// 1. Same-level H1 pieces wrapped in Divs touching horizontally on a banner line ("Form" + "1040").
/// 2. Inline section numbering prefixes ("A.", "1.2") left in a preceding P on the same line as H2.
/// 3. A large heading whose first line sits in a preceding non-heading element in the same font/size.
pub fn split_more() -> Vec<u8> {
    let mut d = with_bold_font();
    // 1. Touching H1 elements wrapped in sibling Divs.
    let banner = d.elem(None, "Sect");
    let d1 = d.elem(Some(banner), "Div");
    let h_form = d.elem(Some(d1), "H1");
    d.text_in(h_form, 0, "B", 72.0, 740.0, 12.0, &pdf_str("Form"));
    let d2 = d.elem(Some(banner), "Div");
    let h_num = d.elem(Some(d2), "H1");
    d.text_in(h_num, 0, "B", 103.0, 736.0, 22.0, &pdf_str("1040"));

    // 2. Inline section numbering prefixes left in preceding P beside H2.
    let p_a = d.elem(None, "P");
    d.text_in(p_a, 0, "B", 72.0, 680.0, 12.0, &pdf_str("A."));
    let h_a = d.elem(None, "H2");
    d.text_in(
        h_a,
        0,
        "B",
        88.0,
        680.0,
        12.0,
        &pdf_str("WATERING SCHEDULE"),
    );
    d.para(None, 0, 662.0, LONG);
    d.para(None, 0, 648.0, END);

    let p_12 = d.elem(None, "P");
    d.text_in(p_12, 0, "B", 72.0, 616.0, 12.0, &pdf_str("1.2"));
    let h_12 = d.elem(None, "H2");
    d.text_in(
        h_12,
        0,
        "B",
        96.0,
        616.0,
        12.0,
        &pdf_str("SOIL PREPARATION"),
    );
    d.para(None, 0, 598.0, LONG);
    d.para(None, 0, 584.0, END);

    // 3. Large heading whose first line sits in a preceding non-heading P in the exact same font/size.
    let first_line = d.elem(None, "P");
    d.text_in(
        first_line,
        0,
        "B",
        72.0,
        520.0,
        20.0,
        &pdf_str("Municipal Parks and Recreation"),
    );
    let second_line = d.elem(None, "H2");
    d.text_in(
        second_line,
        0,
        "B",
        72.0,
        496.0,
        20.0,
        &pdf_str("Annual Maintenance Plan"),
    );
    d.para(None, 0, 470.0, LONG);
    d.para(None, 0, 456.0, END);
    d.finish()
}

/// Valid look-alikes that must not be flagged as `heading-text/split`:
/// - two H2 headings side by side across a column gap;
/// - a plain word ("Note:") in a P beside an H2;
/// - a P prefix in a different font and size beside an H2;
/// - a large P ending in a period above a same-size H2;
/// - a body-sized P without a period above a body-sized H3.
pub fn split_controls() -> Vec<u8> {
    let mut d = with_bold_font();
    let h1 = d.elem(None, "H1");
    d.text_in(h1, 0, "B", 72.0, 740.0, 22.0, &pdf_str("Park handbook"));
    d.para(None, 0, 712.0, LONG);
    d.para(None, 0, 698.0, END);

    // Two H2 headings across a column gap.
    let left_h = d.elem(None, "H2");
    d.text_in(left_h, 0, "B", 72.0, 666.0, 12.0, &pdf_str("Left column"));
    let right_h = d.elem(None, "H2");
    d.text_in(
        right_h,
        0,
        "B",
        320.0,
        666.0,
        12.0,
        &pdf_str("Right column"),
    );

    // Plain word "Note:" in a P beside an H2 (not a section prefix).
    let note_p = d.elem(None, "P");
    d.text_in(note_p, 0, "B", 72.0, 626.0, 12.0, &pdf_str("Note:"));
    let note_h = d.elem(None, "H2");
    d.text_in(
        note_h,
        0,
        "B",
        114.0,
        626.0,
        12.0,
        &pdf_str("Read carefully"),
    );

    // Different font & size prefix before an H2.
    let diff_p = d.elem(None, "P");
    d.text(diff_p, 0, 72.0, 586.0, 10.0, "1.");
    let diff_h = d.elem(None, "H2");
    d.text_in(diff_h, 0, "B", 90.0, 586.0, 14.0, &pdf_str("Introduction"));

    // Large P ending in sentence punctuation above a same-size H2.
    let punct_p = d.elem(None, "P");
    d.text_in(
        punct_p,
        0,
        "B",
        72.0,
        526.0,
        18.0,
        &pdf_str("First sentence ends here."),
    );
    let punct_h = d.elem(None, "H2");
    d.text_in(punct_h, 0, "B", 72.0, 504.0, 18.0, &pdf_str("Next topic"));

    // Body-sized P without a period above a body-sized H3.
    let body_p = d.elem(None, "P");
    d.text(
        body_p,
        0,
        72.0,
        464.0,
        12.0,
        "A normal body line without a period",
    );
    let body_h = d.elem(None, "H3");
    d.text(body_h, 0, 72.0, 450.0, 12.0, "Body sized heading");

    // Adjacent Yes / No column headers separated by cell padding (> 0.35x height).
    let yes_h = d.elem(None, "H3");
    d.text_in(yes_h, 0, "B", 500.0, 380.0, 10.0, &pdf_str("Yes"));
    let no_h = d.elem(None, "H3");
    d.text_in(no_h, 0, "B", 524.0, 380.0, 10.0, &pdf_str("No"));

    // Two complete sentences ending with a period tagged as consecutive H3s.
    let sent1 = d.elem(None, "H3");
    d.text_in(
        sent1,
        0,
        "B",
        72.0,
        350.0,
        10.0,
        &pdf_str("I certify that the statement is accurate."),
    );
    let sent2 = d.elem(None, "H3");
    d.text_in(
        sent2,
        0,
        "B",
        72.0,
        336.0,
        10.0,
        &pdf_str("Check one of the boxes below:"),
    );

    d.para(None, 0, 300.0, LONG);
    d.para(None, 0, 286.0, END);
    d.finish()
}
