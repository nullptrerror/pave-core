// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

//! Short lines in large or bold letters that are headings without a tag, and some that are none.
use super::builder::{name, pdf_str, rect, text_string, Doc};
use super::text_contrast::named_font;
use lopdf::{dictionary, ObjectId, Stream};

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

/// Side-by-side column headings tagged before their column bodies, plus a bold heading with a
/// short parenthetical side badge on the same horizontal line.
pub fn side_columns() -> Vec<u8> {
    let mut d = with_bold_font();
    let h1 = d.elem(None, "H1");
    d.text(h1, 0, 72.0, 750.0, 20.0, "Park handbook");
    let intro = d.elem(None, "P");
    d.text(intro, 0, 72.0, 722.0, 10.0, LONG);
    d.text(intro, 0, 72.0, 708.0, 10.0, END);

    // 1. Two side-by-side column headings tagged before both columns' bodies.
    let col1_h = d.elem(None, "P");
    d.text_in(
        col1_h,
        0,
        "B",
        72.0,
        660.0,
        10.0,
        &pdf_str("Guiding principles"),
    );
    let col2_h = d.elem(None, "P");
    d.text_in(col2_h, 0, "B", 330.0, 660.0, 10.0, &pdf_str("Outputs"));

    let col1_p = d.elem(None, "P");
    d.text(
        col1_p,
        0,
        72.0,
        636.0,
        10.0,
        "The following principles guide planting",
    );
    d.text(
        col1_p,
        0,
        72.0,
        624.0,
        10.0,
        "and care across all neighborhood parks.",
    );
    let col1_list = d.elem(None, "L");
    for (i, item_text) in ["Plan for water access early.", "Engage local volunteers."]
        .iter()
        .enumerate()
    {
        let li = d.elem(Some(col1_list), "LI");
        let body = d.elem(Some(li), "LBody");
        d.text(body, 0, 72.0, 606.0 - 14.0 * i as f32, 10.0, item_text);
    }

    let col2_p = d.elem(None, "P");
    d.text(
        col2_p,
        0,
        330.0,
        636.0,
        10.0,
        "The steps in this chapter result in clear",
    );
    d.text(
        col2_p,
        0,
        330.0,
        624.0,
        10.0,
        "maintenance plans and seasonal checklists.",
    );

    // 2. Bold larger heading with a short parenthetical badge to its right on the same line.
    let badge_h = d.elem(None, "P");
    d.text_in(badge_h, 0, "B", 72.0, 520.0, 13.0, &pdf_str("Guidance"));
    let badge = d.elem(None, "P");
    d.text(badge, 0, 170.0, 521.0, 10.0, "(New guidance)");
    let badge_p = d.elem(None, "P");
    d.text(badge_p, 0, 72.0, 500.0, 10.0, LONG);
    d.text(badge_p, 0, 72.0, 488.0, 10.0, END);
    d.finish()
}

/// Valid look-alikes that must not trigger `heading-text`:
/// - a bold key-value row with plain text to its right above a paragraph;
/// - two-column bold table headers above one-line cells;
/// - a bold line at the bottom of column 1 followed by column 2 and a full-width footer;
/// - a bold line with a plain non-parenthetical side note above a paragraph.
pub fn side_controls() -> Vec<u8> {
    let mut d = with_bold_font();
    let h1 = d.elem(None, "H1");
    d.text(h1, 0, 72.0, 750.0, 20.0, "Park handbook");
    let intro = d.elem(None, "P");
    d.text(intro, 0, 72.0, 722.0, 10.0, LONG);
    d.text(intro, 0, 72.0, 708.0, 10.0, END);

    // 1. Key-value row above a paragraph.
    let key = d.elem(None, "P");
    d.text_in(key, 0, "B", 72.0, 668.0, 10.0, &pdf_str("Author"));
    let val = d.elem(None, "P");
    d.text(val, 0, 180.0, 668.0, 10.0, "Jane Smith, Forestry Office");
    let kv_p = d.elem(None, "P");
    d.text(kv_p, 0, 72.0, 648.0, 10.0, LONG);
    d.text(kv_p, 0, 72.0, 636.0, 10.0, END);

    // 2. Two-column bold headers above single-line entries.
    let th1 = d.elem(None, "P");
    d.text_in(th1, 0, "B", 72.0, 594.0, 10.0, &pdf_str("Topic"));
    let th2 = d.elem(None, "P");
    d.text_in(th2, 0, "B", 330.0, 594.0, 10.0, &pdf_str("Summary"));
    let td1 = d.elem(None, "P");
    d.text(
        td1,
        0,
        72.0,
        578.0,
        10.0,
        "Oak planting guidelines for spring.",
    );
    let td2 = d.elem(None, "P");
    d.text(
        td2,
        0,
        330.0,
        578.0,
        10.0,
        "Water twice a week in dry months.",
    );

    // 3. Bold line at bottom of column 1 followed by column 2 and a full-width footer.
    let c1_end = d.elem(None, "P");
    d.text_in(
        c1_end,
        0,
        "B",
        72.0,
        516.0,
        10.0,
        &pdf_str("Prepared by Forestry Desk"),
    );
    let c2_p = d.elem(None, "P");
    d.text(
        c2_p,
        0,
        330.0,
        530.0,
        10.0,
        "Additional tree counts were recorded",
    );
    d.text(
        c2_p,
        0,
        330.0,
        516.0,
        10.0,
        "during the autumn survey across wards.",
    );
    let footer = d.elem(None, "P");
    d.text(footer, 0, 72.0, 494.0, 10.0, LONG);
    d.text(footer, 0, 72.0, 482.0, 10.0, END);

    // 4. Bold line with plain non-parenthetical side note above a paragraph.
    let note_l = d.elem(None, "P");
    d.text_in(note_l, 0, "B", 72.0, 434.0, 12.0, &pdf_str("Section note"));
    let note_r = d.elem(None, "P");
    d.text(note_r, 0, 190.0, 434.0, 10.0, "See appendix for full chart");
    let note_p = d.elem(None, "P");
    d.text(note_p, 0, 72.0, 414.0, 10.0, LONG);
    d.text(note_p, 0, 72.0, 402.0, 10.0, END);

    // 5. Right-corner small bold badge ("TIP") beside a heading above a right-hand bullet column.
    let tip_h = d.elem(None, "H2");
    d.text_in(
        tip_h,
        0,
        "B",
        72.0,
        356.0,
        12.0,
        &pdf_str("Field interviews"),
    );
    let tip = d.elem(None, "P");
    d.text_in(tip, 0, "B", 500.0, 356.0, 8.5, &pdf_str("TIP"));
    let tip_l = d.elem(None, "P");
    d.text(
        tip_l,
        0,
        72.0,
        336.0,
        10.0,
        "Avoid leading questions during",
    );
    d.text(
        tip_l,
        0,
        72.0,
        324.0,
        10.0,
        "all structured park interviews.",
    );
    let tip_r = d.elem(None, "P");
    d.text(
        tip_r,
        0,
        310.0,
        336.0,
        10.0,
        "Ask open questions about daily",
    );
    d.text(
        tip_r,
        0,
        310.0,
        324.0,
        10.0,
        "water usage across the season.",
    );

    // 6. Plain form labels beside a bold right-column label above instructions.
    let f_left = d.elem(None, "P");
    d.text(f_left, 0, 72.0, 276.0, 10.0, "Your first name");
    let f_right = d.elem(None, "P");
    d.text_in(
        f_right,
        0,
        "B",
        380.0,
        276.0,
        10.0,
        &pdf_str("Account number"),
    );
    let f_next_l = d.elem(None, "P");
    d.text(f_next_l, 0, 72.0, 256.0, 10.0, "Mailing address");
    let f_right_p = d.elem(None, "P");
    d.text(
        f_right_p,
        0,
        380.0,
        256.0,
        10.0,
        "Check here if you want your",
    );
    d.text(
        f_right_p,
        0,
        380.0,
        244.0,
        10.0,
        "statement mailed each spring.",
    );

    // 7. Centered two-column table headers where the second column has a multi-line cell.
    let m_h1 = d.elem(None, "P");
    d.text_in(m_h1, 0, "B", 90.0, 196.0, 10.0, &pdf_str("Metric"));
    let m_h2 = d.elem(None, "P");
    d.text_in(m_h2, 0, "B", 360.0, 196.0, 10.0, &pdf_str("Guidelines"));
    let m_c1 = d.elem(None, "P");
    d.text(m_c1, 0, 72.0, 178.0, 10.0, "Alert rate");
    let m_c2 = d.elem(None, "P");
    d.text(
        m_c2,
        0,
        240.0,
        178.0,
        10.0,
        "Less than or equal to fifteen alerts",
    );
    d.text(
        m_c2,
        0,
        240.0,
        166.0,
        10.0,
        "per hundred miles driven in summer.",
    );

    // 8. Running header line beside a same-size page number above a column paragraph.
    let hdr_l = d.elem(None, "P");
    d.text(hdr_l, 0, 72.0, 126.0, 12.0, "Form 100 (Rev. 2025)");
    let hdr_r = d.elem(None, "P");
    d.text(hdr_r, 0, 480.0, 126.0, 12.0, "Page 2");
    let hdr_p = d.elem(None, "P");
    d.text(
        hdr_p,
        0,
        72.0,
        108.0,
        10.0,
        "Section references are to the local",
    );
    d.text(
        hdr_p,
        0,
        72.0,
        96.0,
        10.0,
        "ordinance unless otherwise stated.",
    );

    // 9. Bold flowchart node beside a "See ..." reference above a footnote.
    let node_l = d.elem(None, "P");
    d.text_in(node_l, 0, "B", 72.0, 62.0, 10.0, &pdf_str("Residual signs"));
    let node_r = d.elem(None, "P");
    d.text_in(node_r, 0, "B", 380.0, 62.0, 10.0, &pdf_str("See page 8"));
    let foot = d.elem(None, "P");
    d.text(foot, 0, 72.0, 44.0, 10.0, LONG);
    d.text(foot, 0, 72.0, 32.0, 10.0, END);
    d.finish()
}

/// An unheaded document whose numbered section headings are multi-item list items wrapping
/// matching nested sub-section lists, including a regular-weight prefix with a tab gap before a
/// bold heading and a child item without a space after its trailing dot.
pub fn list_nested_sections() -> Vec<u8> {
    let mut d = with_bold_font();
    let list = d.elem(None, "L");

    let li1 = d.elem(Some(list), "LI");
    let lb1 = d.elem(Some(li1), "LBody");
    bold(&mut d, lb1, 720.0, "1.0 Purpose");
    let sub1 = d.elem(Some(lb1), "L");
    let sub1_li = d.elem(Some(sub1), "LI");
    let sub1_lb = d.elem(Some(sub1_li), "LBody");
    d.text(
        sub1_lb,
        0,
        96.0,
        700.0,
        12.0,
        "1.1 Describe the laboratory workflow for seasonal samples.",
    );

    let li2 = d.elem(Some(list), "LI");
    let lb2 = d.elem(Some(li2), "LBody");
    bold(&mut d, lb2, 660.0, "2.0 Procedure");
    let sub2 = d.elem(Some(lb2), "L");
    let sub2_li = d.elem(Some(sub2), "LI");
    let sub2_lb = d.elem(Some(sub2_li), "LBody");
    // Regular-weight prefix with a wide tab gap before the bold sub-heading.
    d.text(sub2_lb, 0, 96.0, 640.0, 12.0, "2.1");
    d.text_in(
        sub2_lb,
        0,
        "B",
        136.0,
        640.0,
        12.0,
        &pdf_str("Running the Assay"),
    );
    let sub21 = d.elem(Some(sub2_lb), "L");
    let sub21_li = d.elem(Some(sub21), "LI");
    let sub21_lb = d.elem(Some(sub21_li), "LBody");
    d.text(
        sub21_lb,
        0,
        120.0,
        620.0,
        12.0,
        "2.1.1.Equilibrate all sample tubes to room temperature before loading.",
    );

    let li3 = d.elem(Some(list), "LI");
    let lb3 = d.elem(Some(li3), "LBody");
    bold(&mut d, lb3, 580.0, "3. References");
    let sub3 = d.elem(Some(lb3), "L");
    let sub3_li = d.elem(Some(sub3), "LI");
    let sub3_lb = d.elem(Some(sub3_li), "LBody");
    d.text(
        sub3_lb,
        0,
        96.0,
        560.0,
        12.0,
        "3.1 Standard laboratory biosafety manual, current edition.",
    );

    // Extra body lines so regular 12pt is clearly the usual document style.
    for i in 0..6 {
        d.para(None, 0, 500.0 - 16.0 * i as f32, TEXT);
    }
    d.finish()
}

/// Valid nested lists that must not trigger `heading-text/in-list`: unstyled numbered parent,
/// non-matching child number, colon-terminated lead-in, sentence-ending parent, and bulleted list.
pub fn list_nested_sections_controls() -> Vec<u8> {
    let mut d = with_bold_font();
    let list = d.elem(None, "L");

    // 1. Regular-weight numbered parent wrapping a sub-list.
    let li1 = d.elem(Some(list), "LI");
    let lb1 = d.elem(Some(li1), "LBody");
    d.text(lb1, 0, 72.0, 720.0, 12.0, "1.0 Regular Item");
    let sub1 = d.elem(Some(lb1), "L");
    let sub1_li = d.elem(Some(sub1), "LI");
    let sub1_lb = d.elem(Some(sub1_li), "LBody");
    d.text(sub1_lb, 0, 96.0, 700.0, 12.0, "1.1 Regular sub-item text.");

    // 2. Bold parent whose nested child does not continue its numbering stem.
    let li2 = d.elem(Some(list), "LI");
    let lb2 = d.elem(Some(li2), "LBody");
    bold(&mut d, lb2, 660.0, "2.0 Unrelated Stem");
    let sub2 = d.elem(Some(lb2), "L");
    let sub2_li = d.elem(Some(sub2), "LI");
    let sub2_lb = d.elem(Some(sub2_li), "LBody");
    d.text(sub2_lb, 0, 96.0, 640.0, 12.0, "5.1 Different numbering.");

    // 3. Bold colon lead-in wrapping a matching sub-list.
    let li3 = d.elem(Some(list), "LI");
    let lb3 = d.elem(Some(li3), "LBody");
    bold(&mut d, lb3, 600.0, "3.0 Required items:");
    let sub3 = d.elem(Some(lb3), "L");
    let sub3_li = d.elem(Some(sub3), "LI");
    let sub3_lb = d.elem(Some(sub3_li), "LBody");
    d.text(sub3_lb, 0, 96.0, 580.0, 12.0, "3.1 First required item.");

    // 4. Bold sentence ending in a period wrapping a matching sub-list.
    let li4 = d.elem(Some(list), "LI");
    let lb4 = d.elem(Some(li4), "LBody");
    bold(&mut d, lb4, 540.0, "4.0 Check the gauges.");
    let sub4 = d.elem(Some(lb4), "L");
    let sub4_li = d.elem(Some(sub4), "LI");
    let sub4_lb = d.elem(Some(sub4_li), "LBody");
    d.text(sub4_lb, 0, 96.0, 520.0, 12.0, "4.1 Verify pressure.");

    // 5. Bold bulleted list wrapping a nested bulleted sub-list.
    let li5 = d.elem(Some(list), "LI");
    let lb5 = d.elem(Some(li5), "LBody");
    bold(&mut d, lb5, 480.0, "- Equipment checklist");
    let sub5 = d.elem(Some(lb5), "L");
    let sub5_li = d.elem(Some(sub5), "LI");
    let sub5_lb = d.elem(Some(sub5_li), "LBody");
    d.text(sub5_lb, 0, 96.0, 460.0, 12.0, "- Spare gloves and goggles.");

    for i in 0..8 {
        d.para(None, 0, 410.0 - 16.0 * i as f32, TEXT);
    }
    d.finish()
}

/// Helper to build a tagged table with `rows` rows starting at `top_y`.
fn add_table(d: &mut Doc, page: usize, top_y: f32, rows: usize) {
    let table = d.elem(None, "Table");
    for r in 0..rows {
        let tr = d.elem(Some(table), "TR");
        let y = top_y - 18.0 * r as f32;
        let cell_tag = if r == 0 { "TH" } else { "TD" };
        let c1 = d.elem(Some(tr), cell_tag);
        let p1 = d.elem(Some(c1), "P");
        d.text(
            p1,
            page,
            72.0,
            y,
            10.0,
            if r == 0 { "Region" } else { "North District" },
        );
        let c2 = d.elem(Some(tr), cell_tag);
        let p2 = d.elem(Some(c2), "P");
        d.text(
            p2,
            page,
            260.0,
            y,
            10.0,
            if r == 0 { "Sites" } else { "14 active parks" },
        );
    }
}

/// A headed document where larger untagged section headings sit directly above multi-row tables
/// with no intervening prose paragraph.
pub fn above_table() -> Vec<u8> {
    let mut d = with_bold_font();
    let h1 = d.elem(None, "H1");
    d.text_in(h1, 0, "B", 72.0, 740.0, 20.0, &pdf_str("Annual Summary"));
    let intro = d.elem(None, "P");
    d.text(intro, 0, 72.0, 712.0, 10.0, LONG);
    d.text(intro, 0, 72.0, 698.0, 10.0, END);

    // 1. Larger bold paragraph directly above a 3-row table.
    let h_a = d.elem(None, "P");
    d.text_in(
        h_a,
        0,
        "B",
        72.0,
        640.0,
        15.0,
        &pdf_str("Regional Breakdown"),
    );
    add_table(&mut d, 0, 616.0, 3);

    // 2. Larger regular paragraph directly above a 3-row table.
    let h_b = d.elem(None, "P");
    d.text(h_b, 0, 72.0, 520.0, 15.0, "Quarterly Figures");
    add_table(&mut d, 0, 496.0, 3);
    d.finish()
}

/// Valid look-alikes above tables in a headed document that must not fire `heading-text/in-paragraph`:
/// 1. Side-by-side out-of-table column headers on the same horizontal row.
/// 2. Larger paragraph above a single-row decorative callout table.
/// 3. Explicit numbered table caption above a multi-row table.
/// 4. Same-size bold label above a multi-row table.
/// 5. Repeated larger banner across three pages above multi-row tables.
pub fn above_table_controls() -> Vec<u8> {
    let mut d = with_bold_font();
    let h1 = d.elem(None, "H1");
    d.text_in(h1, 0, "B", 72.0, 740.0, 20.0, &pdf_str("Controls"));
    let intro = d.elem(None, "P");
    d.text(intro, 0, 72.0, 712.0, 10.0, LONG);
    d.text(intro, 0, 72.0, 698.0, 10.0, END);

    // 1. Side-by-side column headers placed outside a multi-row table.
    for (x, label) in [
        (72.0, "Weeks"),
        (180.0, "Milestone Dates"),
        (340.0, "Activity"),
    ] {
        let p = d.elem(None, "P");
        d.text_in(p, 0, "B", x, 646.0, 14.0, &pdf_str(label));
    }
    add_table(&mut d, 0, 622.0, 3);

    // 2. Single-row callout table below a larger paragraph.
    let single = d.elem(None, "P");
    d.text_in(single, 0, "B", 72.0, 530.0, 15.0, &pdf_str("Callout Box"));
    add_table(&mut d, 0, 506.0, 1);

    // 3. Numbered table caption above a multi-row table.
    let cap = d.elem(None, "P");
    d.text_in(
        cap,
        0,
        "B",
        72.0,
        440.0,
        14.0,
        &pdf_str("Table 1: Park Totals"),
    );
    add_table(&mut d, 0, 416.0, 3);

    // 4. Same-size bold label above a multi-row table.
    let bold_only = d.elem(None, "P");
    d.text_in(
        bold_only,
        0,
        "B",
        72.0,
        326.0,
        10.0,
        &pdf_str("Summary of entries"),
    );
    add_table(&mut d, 0, 304.0, 3);

    // 5. Repeated larger banner across three pages above multi-row tables.
    for _ in 0..3 {
        let p = d.add_page();
        let rep = d.elem(None, "P");
        d.text_in(rep, p, "B", 72.0, 720.0, 15.0, &pdf_str("DRAFT SCHEDULE"));
        add_table(&mut d, p, 696.0, 3);
    }
    d.finish()
}

/// A headed document with an interior chapter splash page whose large bold chapter banner sits
/// above bold callout blocks and normal body prose further down the page, with no tagged heading.
pub fn chapter_banner() -> Vec<u8> {
    let mut d = Doc::new();
    let bold_font = named_font(&mut d, "PaveBox-Bold", 700);
    d.add_font(0, "B", bold_font);
    let h1 = d.elem(None, "H1");
    d.text_in(h1, 0, "B", 72.0, 740.0, 20.0, &pdf_str("Operations Manual"));
    let intro = d.elem(None, "P");
    d.text(intro, 0, 72.0, 700.0, 10.0, LONG);
    d.text(intro, 0, 72.0, 686.0, 10.0, END);

    // Page 2: interior chapter splash page with no tagged heading.
    let p2 = d.add_page();
    d.add_font(p2, "B", bold_font);
    let label = d.elem(None, "P");
    d.text(label, p2, 42.0, 730.0, 14.0, "Chapter 3");
    let banner = d.elem(None, "P");
    d.text_in(
        banner,
        p2,
        "B",
        72.0,
        660.0,
        24.0,
        &pdf_str("Planning for scalable operations"),
    );
    // Bold callout steps between banner and normal prose below.
    for (y, step) in [
        (540.0, "Plan each implementation activity"),
        (510.0, "Develop an operational budget"),
        (480.0, "Review milestone checkpoints"),
    ] {
        let s = d.elem(None, "P");
        d.text_in(s, p2, "B", 220.0, y, 11.0, &pdf_str(step));
    }
    let body = d.elem(None, "P");
    d.text(body, p2, 72.0, 260.0, 10.0, LONG);
    d.text(body, p2, 72.0, 246.0, 10.0, END);
    d.finish()
}

/// Valid look-alikes on interior pages that must not trigger `heading-text/in-paragraph` via the
/// chapter banner check:
/// 1. Page 2: page already has a tagged H1 heading.
/// 2. Page 3: large bold callout statistic starting with a currency sign / digit, plus a pull quote.
/// 3. Pages 4-6: repeated large bold banner on three pages.
/// 4. Page 7: large bold banner in the lower half below body prose.
/// 5. Page 8: two side-by-side large bold display cards on the same row.
pub fn chapter_banner_controls() -> Vec<u8> {
    let mut d = Doc::new();
    let bold_font = named_font(&mut d, "PaveBox-Bold", 700);
    d.add_font(0, "B", bold_font);
    let h1 = d.elem(None, "H1");
    d.text_in(h1, 0, "B", 72.0, 740.0, 20.0, &pdf_str("Handbook Controls"));
    let intro = d.elem(None, "P");
    d.text(intro, 0, 72.0, 700.0, 10.0, LONG);
    d.text(intro, 0, 72.0, 686.0, 10.0, END);

    // 1. Page already has a tagged heading.
    let p2 = d.add_page();
    d.add_font(p2, "B", bold_font);
    let h2 = d.elem(None, "H2");
    d.text_in(h2, p2, "B", 72.0, 740.0, 18.0, &pdf_str("Section Overview"));
    let big_sub = d.elem(None, "P");
    d.text_in(
        big_sub,
        p2,
        "B",
        72.0,
        660.0,
        24.0,
        &pdf_str("Highlights for field staff"),
    );
    let b2 = d.elem(None, "P");
    d.text(b2, p2, 72.0, 240.0, 10.0, LONG);
    d.text(b2, p2, 72.0, 226.0, 10.0, END);

    // 2. Large currency statistic and pull quote above distant body prose.
    let p3 = d.add_page();
    d.add_font(p3, "B", bold_font);
    let stat = d.elem(None, "P");
    d.text_in(
        stat,
        p3,
        "B",
        72.0,
        700.0,
        24.0,
        &pdf_str("$4.2 billion invested"),
    );
    let quote = d.elem(None, "P");
    d.text_in(
        quote,
        p3,
        "B",
        72.0,
        620.0,
        24.0,
        &pdf_str("\"Reliable systems save time\""),
    );
    let b3 = d.elem(None, "P");
    d.text(b3, p3, 72.0, 240.0, 10.0, LONG);
    d.text(b3, p3, 72.0, 226.0, 10.0, END);

    // 3. Repeated large bold banner on three pages.
    for _ in 0..3 {
        let px = d.add_page();
        d.add_font(px, "B", bold_font);
        let rep = d.elem(None, "P");
        d.text_in(
            rep,
            px,
            "B",
            72.0,
            680.0,
            24.0,
            &pdf_str("ANNUAL HANDBOOK EDITION"),
        );
        let bx = d.elem(None, "P");
        d.text(bx, px, 72.0, 240.0, 10.0, LONG);
        d.text(bx, px, 72.0, 226.0, 10.0, END);
    }

    // 4. Large bold banner placed below the body prose in the bottom half.
    let p7 = d.add_page();
    d.add_font(p7, "B", bold_font);
    let b7 = d.elem(None, "P");
    d.text(b7, p7, 72.0, 680.0, 10.0, LONG);
    d.text(b7, p7, 72.0, 666.0, 10.0, END);
    let low = d.elem(None, "P");
    d.text_in(
        low,
        p7,
        "B",
        72.0,
        220.0,
        24.0,
        &pdf_str("Bottom Callout Banner"),
    );

    // 5. Two side-by-side equal-size large bold display cards on the same row.
    let p8 = d.add_page();
    d.add_font(p8, "B", bold_font);
    let card_l = d.elem(None, "P");
    d.text_in(
        card_l,
        p8,
        "B",
        60.0,
        680.0,
        24.0,
        &pdf_str("Supply Metrics"),
    );
    let card_r = d.elem(None, "P");
    d.text_in(
        card_r,
        p8,
        "B",
        310.0,
        680.0,
        24.0,
        &pdf_str("Demand Metrics"),
    );
    let b8 = d.elem(None, "P");
    d.text(b8, p8, 72.0, 240.0, 10.0, LONG);
    d.text(b8, p8, 72.0, 226.0, 10.0, END);

    d.finish()
}

/// An unheaded form where a bold section title sits visually directly above its body paragraph
/// but is tagged after that paragraph in the structure tree.
pub fn out_of_order() -> Vec<u8> {
    let mut d = with_bold_font();
    d.para(
        None,
        0,
        620.0,
        "1. I am a party to the referenced matter and submit this motion for review.",
    );
    d.para(
        None,
        0,
        590.0,
        "2. The requested relief is supported by the attached record and filings.",
    );
    let heading = d.elem(None, "P");
    bold(&mut d, heading, 646.0, "MOTION TO DISMISS APPLICATION");
    d.finish()
}

/// Valid look-alikes in an unheaded document that must not trigger out-of-order heading rescue:
/// a bold label ending in a colon, a bold line with no horizontal overlap above body prose,
/// a bold line separated from body prose by another intervening block, and a single-word bold label.
pub fn out_of_order_controls() -> Vec<u8> {
    let mut d = with_bold_font();
    // 1. Body text below a colon-terminated bold label tagged after it.
    d.para(
        None,
        0,
        680.0,
        "Please provide the complete mailing address of every registered party below.",
    );
    let colon_label = d.elem(None, "P");
    bold(&mut d, colon_label, 704.0, "Mailing Address Details:");

    // 2. Body text in the right column with a bold label in the left column (no X overlap).
    let right_body = d.elem(None, "P");
    d.text(
        right_body,
        0,
        320.0,
        600.0,
        12.0,
        "This column contains the complete description of the filing steps.",
    );
    let left_label = d.elem(None, "P");
    d.text_in(
        left_label,
        0,
        "B",
        72.0,
        624.0,
        12.0,
        &pdf_str("Left Margin Label"),
    );

    // 3. Single-word bold label tagged after body text.
    d.para(
        None,
        0,
        520.0,
        "Additional supporting statements may be attached on separate numbered sheets.",
    );
    let one_word = d.elem(None, "P");
    bold(&mut d, one_word, 544.0, "Signature");

    d.finish()
}

/// A form with many small field captions (setting a small usual font size) and a single paragraph
/// combining a centered bold section heading with larger regular-weight multi-line instructions.
pub fn bold_over_labels() -> Vec<u8> {
    let mut d = with_bold_font();
    for i in 0..14 {
        let lbl = d.elem(None, "P");
        d.text(
            lbl,
            0,
            72.0,
            740.0 - 12.0 * i as f32,
            8.0,
            "Street Address, City, State, Zip Code",
        );
    }
    let combined = d.elem(None, "P");
    d.text_in(
        combined,
        0,
        "B",
        162.0,
        420.0,
        11.0,
        &pdf_str("LIST OF ATTORNEYS AND GUARDIANS"),
    );
    d.text(
        combined,
        0,
        104.0,
        402.0,
        11.0,
        "Please list the names of all attorneys and guardians involved in",
    );
    d.text(
        combined,
        0,
        104.0,
        388.0,
        11.0,
        "the pending proceedings listed in the section above.",
    );
    d.finish()
}

/// Valid look-alikes when small labels lower the document's usual size: bold emphasis wrapping
/// mid-sentence inside a paragraph, a short bold colon prompt in its own paragraph, and a
/// properly tagged heading above larger regular-weight prose.
pub fn bold_over_labels_controls() -> Vec<u8> {
    let mut d = with_bold_font();
    for i in 0..14 {
        let lbl = d.elem(None, "P");
        d.text(
            lbl,
            0,
            72.0,
            740.0 - 12.0 * i as f32,
            8.0,
            "Street Address, City, State, Zip Code",
        );
    }
    // 1. Properly tagged heading above 11pt regular prose.
    let h = d.elem(None, "H1");
    d.text_in(h, 0, "B", 162.0, 500.0, 11.0, &pdf_str("ATTORNEY DETAILS"));
    let p1 = d.elem(None, "P");
    d.text(
        p1,
        0,
        104.0,
        482.0,
        11.0,
        "Please list the names of all attorneys and guardians involved in",
    );
    d.text(
        p1,
        0,
        104.0,
        468.0,
        11.0,
        "the pending proceedings listed in the section above.",
    );
    // 2. Bold first line running to the right edge with no room for the next word (wrapped prose).
    let p2 = d.elem(None, "P");
    d.text_in(
        p2,
        0,
        "B",
        104.0,
        420.0,
        11.0,
        &pdf_str("All applicants must submit signed forms before the filing date"),
    );
    d.text(
        p2,
        0,
        104.0,
        406.0,
        11.0,
        "and retain copies for their own personal records.",
    );
    // 3. Regular paragraph with bold text on the second line only.
    let p3 = d.elem(None, "P");
    d.text(
        p3,
        0,
        104.0,
        360.0,
        11.0,
        "Provide current mailing details for every person listed in this",
    );
    d.text_in(
        p3,
        0,
        "B",
        104.0,
        346.0,
        11.0,
        &pdf_str("confidential section of the form."),
    );
    d.finish()
}

/// Draws a thin filled horizontal underline rectangle directly under a line of text.
fn draw_underline(d: &mut Doc, owner: Option<lopdf::ObjectId>, x: f32, y: f32, w: f32) {
    let rect = format!("q 0 g {x:.2} {y:.2} {w:.2} 0.60 re f Q");
    if let Some(el) = owner {
        let id = d.mcid(el, 0);
        d.draw(0, &format!("/P <</MCID {id}>> BDC {rect} EMC"));
    } else {
        d.draw(0, &format!("/Artifact BMC {rect} EMC"));
    }
}

/// Regular-weight same-size standalone underlined subsection headings directly above multi-line
/// body paragraphs (both in a headed document and in a document without headings).
pub fn underlined() -> Vec<u8> {
    let mut d = with_bold_font();
    let h1 = d.elem(None, "H1");
    d.text_in(h1, 0, "B", 72.0, 740.0, 18.0, &pdf_str("Annual Report"));
    let intro = d.elem(None, "P");
    d.text(intro, 0, 72.0, 712.0, 12.0, LONG);
    d.text(intro, 0, 72.0, 696.0, 12.0, END);

    // Underlined subsection heading matching text width tightly (PaveBox advance = 0.6 * size).
    let sub = d.elem(None, "P");
    let sub_text = "Trade Agreements";
    d.text(sub, 0, 72.0, 664.0, 12.0, sub_text);
    draw_underline(&mut d, Some(sub), 72.0, 661.5, sub_text.len() as f32 * 7.2);
    let body = d.elem(None, "P");
    d.text(body, 0, 72.0, 642.0, 12.0, LONG);
    d.text(body, 0, 72.0, 626.0, 12.0, END);
    d.finish()
}

/// Valid look-alikes with underlines that must not trigger `heading-text/in-paragraph`:
/// - an underlined `Link` element above body prose;
/// - an underlined URL above body prose;
/// - a short line above a full-width horizontal divider rule;
/// - an underlined standalone line above a single-line short label;
/// - an underlined line above body prose that itself contains an underline.
pub fn underlined_controls() -> Vec<u8> {
    let mut d = with_bold_font();
    let h1 = d.elem(None, "H1");
    d.text_in(h1, 0, "B", 72.0, 740.0, 18.0, &pdf_str("Annual Report"));
    let intro = d.elem(None, "P");
    d.text(intro, 0, 72.0, 712.0, 12.0, LONG);
    d.text(intro, 0, 72.0, 696.0, 12.0, END);

    // 1. Underlined Link element above a paragraph.
    let link_p = d.elem(None, "P");
    let link = d.elem(Some(link_p), "Link");
    let link_text = "Reference Document";
    d.text(link, 0, 72.0, 664.0, 12.0, link_text);
    draw_underline(&mut d, None, 72.0, 661.5, link_text.len() as f32 * 7.2);
    let b1 = d.elem(None, "P");
    d.text(b1, 0, 72.0, 642.0, 12.0, LONG);
    d.text(b1, 0, 72.0, 626.0, 12.0, END);

    // 2. Underlined URL text above a paragraph.
    let url_p = d.elem(None, "P");
    let url_text = "https://example.org/guide";
    d.text(url_p, 0, 72.0, 594.0, 12.0, url_text);
    draw_underline(&mut d, None, 72.0, 591.5, url_text.len() as f32 * 7.2);
    let b2 = d.elem(None, "P");
    d.text(b2, 0, 72.0, 572.0, 12.0, LONG);
    d.text(b2, 0, 72.0, 556.0, 12.0, END);

    // 3. Short line above a full-width horizontal divider rule (rule far wider than text).
    let rule_p = d.elem(None, "P");
    d.text(rule_p, 0, 72.0, 524.0, 12.0, "Summary");
    draw_underline(&mut d, None, 72.0, 521.5, 450.0);
    let b3 = d.elem(None, "P");
    d.text(b3, 0, 72.0, 502.0, 12.0, LONG);
    d.text(b3, 0, 72.0, 486.0, 12.0, END);

    // 4. Underlined text above a single-line short label.
    let lbl_h = d.elem(None, "P");
    let lbl_text = "Contact Office";
    d.text(lbl_h, 0, 72.0, 454.0, 12.0, lbl_text);
    draw_underline(&mut d, None, 72.0, 451.5, lbl_text.len() as f32 * 7.2);
    let lbl_v = d.elem(None, "P");
    d.text(lbl_v, 0, 72.0, 434.0, 12.0, "Room 204, Main Hall");

    // 5. Underlined line above body prose that itself has an underline.
    let u_h = d.elem(None, "P");
    let notice_text = "Important Notice";
    d.text(u_h, 0, 72.0, 394.0, 12.0, notice_text);
    draw_underline(&mut d, None, 72.0, 391.5, notice_text.len() as f32 * 7.2);
    let b5 = d.elem(None, "P");
    d.text(b5, 0, 72.0, 372.0, 12.0, LONG);
    draw_underline(&mut d, None, 72.0, 369.5, LONG.len() as f32 * 7.2);
    d.text(b5, 0, 72.0, 356.0, 12.0, END);
    d.finish()
}

/// An unheaded form where a two-line bold section heading (with a slightly smaller parenthetical
/// subtitle) sits centered inside a wide gray shaded banner directly above left-aligned inline
/// form text that does not horizontally overlap the centered title text.
pub fn shaded_banner() -> Vec<u8> {
    let mut d = with_bold_font();
    // Establish usual body text size (12pt regular).
    d.para(None, 0, 720.0, LONG);
    d.para(None, 0, 704.0, END);

    // Wide gray shaded banner bar enclosing centered 11pt/10pt bold title + subtitle.
    d.draw(0, "/Artifact BMC q 0.78 g 36 200 540 36 re f Q EMC");
    let banner_h = d.elem(None, "P");
    d.text_in(
        banner_h,
        0,
        "B",
        250.0,
        220.0,
        11.0,
        &pdf_str("ORDER OF THE COURT"),
    );
    d.text_in(
        banner_h,
        0,
        "B",
        260.0,
        206.0,
        10.0,
        &pdf_str("(for court use only)"),
    );

    // Inline form text directly below the banner, starting left of the centered title.
    let row_a = d.elem(None, "P");
    d.text(row_a, 0, 48.0, 176.0, 12.0, "After hearing, the motion is");
    let row_b = d.elem(None, "P");
    d.text(row_b, 0, 270.0, 176.0, 12.0, "allowed");
    let row_c = d.elem(None, "P");
    d.text(row_c, 0, 340.0, 176.0, 12.0, "denied");
    d.finish()
}

/// Valid look-alikes for shaded-banner untagged headings:
/// - a white filled rectangle (not shaded) enclosing centered bold text;
/// - a stroked empty border box (not filled) enclosing centered bold text;
/// - two side-by-side bold headers sharing the same gray shaded bar;
/// - a tall shaded panel rather than a heading bar;
/// - a gray shaded banner with no body text below it.
pub fn shaded_banner_controls() -> Vec<u8> {
    let mut d = with_bold_font();
    d.para(None, 0, 740.0, LONG);
    d.para(None, 0, 724.0, END);

    // 1. White filled rectangle around centered 10pt bold text (below SMALLER * 12pt).
    d.draw(0, "/Artifact BMC q 1 g 36 620 540 24 re f Q EMC");
    let white_h = d.elem(None, "P");
    d.text_in(
        white_h,
        0,
        "B",
        260.0,
        628.0,
        10.0,
        &pdf_str("White Box Label"),
    );
    let p1 = d.elem(None, "P");
    d.text(p1, 0, 48.0, 598.0, 12.0, "After hearing, the motion is");

    // 2. Stroked border rectangle (unfilled).
    d.draw(0, "/Artifact BMC q 0 G 36 530 540 24 re S Q EMC");
    let stroke_h = d.elem(None, "P");
    d.text_in(
        stroke_h,
        0,
        "B",
        260.0,
        538.0,
        10.0,
        &pdf_str("Stroked Box Label"),
    );
    let p2 = d.elem(None, "P");
    d.text(p2, 0, 48.0, 508.0, 12.0, "After hearing, the motion is");

    // 3. Two side-by-side bold labels inside the same gray bar (table header row look-alike).
    d.draw(0, "/Artifact BMC q 0.80 g 36 440 540 24 re f Q EMC");
    let col_l = d.elem(None, "P");
    d.text_in(col_l, 0, "B", 60.0, 448.0, 10.0, &pdf_str("First Column"));
    let col_r = d.elem(None, "P");
    d.text_in(col_r, 0, "B", 340.0, 448.0, 10.0, &pdf_str("Second Column"));
    let p3 = d.elem(None, "P");
    d.text(p3, 0, 48.0, 418.0, 12.0, "After hearing, the motion is");

    // 4. Tall shaded box (> heading banner height).
    d.draw(0, "/Artifact BMC q 0.85 g 36 260 540 100 re f Q EMC");
    let tall_h = d.elem(None, "P");
    d.text_in(
        tall_h,
        0,
        "B",
        260.0,
        304.0,
        10.0,
        &pdf_str("Tall Panel Label"),
    );
    let p4 = d.elem(None, "P");
    d.text(p4, 0, 48.0, 238.0, 12.0, "After hearing, the motion is");

    // 5. Shaded banner at bottom with no text below it.
    d.draw(0, "/Artifact BMC q 0.78 g 36 120 540 24 re f Q EMC");
    let end_h = d.elem(None, "P");
    d.text_in(
        end_h,
        0,
        "B",
        260.0,
        128.0,
        10.0,
        &pdf_str("Footer Banner Bar"),
    );
    d.finish()
}

/// A headed document where a standalone bold period-terminated step heading (`Step 4 (optional).`)
/// sits directly above a multi-line body paragraph starting with its matching sub-step (`Step 4(a).`).
pub fn step_period() -> Vec<u8> {
    let mut d = with_bold_font();
    let h1 = d.elem(None, "H1");
    d.text_in(
        h1,
        0,
        "B",
        72.0,
        740.0,
        16.0,
        &pdf_str("Specific Instructions"),
    );
    let intro = d.elem(None, "P");
    d.text(intro, 0, 72.0, 710.0, 10.0, LONG);
    d.text(intro, 0, 72.0, 696.0, 10.0, END);

    let step4 = d.elem(None, "P");
    d.text_in(
        step4,
        0,
        "B",
        72.0,
        660.0,
        10.0,
        &pdf_str("Step 4 (optional)."),
    );
    let sub = d.elem(None, "P");
    d.text_in(sub, 0, "B", 72.0, 644.0, 10.0, &pdf_str("Step 4(a)."));
    d.text(
        sub,
        0,
        140.0,
        644.0,
        10.0,
        "Enter in this step the total amount of any other income",
    );
    d.text(
        sub,
        0,
        72.0,
        630.0,
        10.0,
        "you expect to receive during the year from outside sources.",
    );
    d.finish()
}

/// An unheaded document where a bold ALL-CAPS numbered section `LI` ending in a period sits at the
/// end of a list immediately before a sibling `L` containing matching numbered sub-sections.
pub fn sibling_sublist() -> Vec<u8> {
    let mut d = with_bold_font();
    let l1 = d.elem(None, "L");
    let li1 = d.elem(Some(l1), "LI");
    let lb1 = d.elem(Some(li1), "LBody");
    d.text(
        lb1,
        0,
        72.0,
        730.0,
        10.0,
        "1. GRANT. The provider grants a limited non-exclusive license",
    );
    d.text(
        lb1,
        0,
        72.0,
        716.0,
        10.0,
        "to install and operate the software under these agreement terms.",
    );

    let li2 = d.elem(Some(l1), "LI");
    let lb2 = d.elem(Some(li2), "LBody");
    d.text_in(
        lb2,
        0,
        "B",
        72.0,
        690.0,
        10.0,
        &pdf_str("2. DEFINITIONS AND TERMS."),
    );

    let blank = d.elem(None, "P");
    d.text(blank, 0, 72.0, 678.0, 10.0, " ");

    let l2 = d.elem(None, "L");
    let sub1 = d.elem(Some(l2), "LI");
    let sub1_b = d.elem(Some(sub1), "LBody");
    d.text(
        sub1_b,
        0,
        90.0,
        662.0,
        10.0,
        "2.1. Application License. An application license permits",
    );
    d.text(
        sub1_b,
        0,
        90.0,
        648.0,
        10.0,
        "installation on a single production server for internal use.",
    );
    let sub2 = d.elem(Some(l2), "LI");
    let sub2_b = d.elem(Some(sub2), "LBody");
    d.text(
        sub2_b,
        0,
        90.0,
        628.0,
        10.0,
        "2.2. Named User License. Each user must be uniquely named.",
    );

    for i in 0..4 {
        d.para(None, 0, 580.0 - 16.0 * i as f32, TEXT);
    }
    d.finish()
}

/// Valid look-alikes for period-terminated step headings and sibling lists that must stay quiet:
/// sentence ending in a period without matching sub-step, mismatched step number, sub-step header,
/// and non-child sibling list.
pub fn step_period_controls() -> Vec<u8> {
    let mut d = with_bold_font();
    let h1 = d.elem(None, "H1");
    d.text_in(h1, 0, "B", 72.0, 740.0, 16.0, &pdf_str("General Guidance"));

    // 1. Bold period-terminated step sentence above regular prose without matching sub-step.
    let p1 = d.elem(None, "P");
    d.text_in(
        p1,
        0,
        "B",
        72.0,
        700.0,
        10.0,
        &pdf_str("Step 2 is required."),
    );
    let b1 = d.elem(None, "P");
    d.text(b1, 0, 72.0, 684.0, 10.0, LONG);
    d.text(b1, 0, 72.0, 670.0, 10.0, END);

    // 2. Bold step heading above mismatched sub-step number (Step 4 -> Step 5(a)).
    let p2 = d.elem(None, "P");
    d.text_in(
        p2,
        0,
        "B",
        72.0,
        636.0,
        10.0,
        &pdf_str("Step 4 (optional)."),
    );
    let b2 = d.elem(None, "P");
    d.text(
        b2,
        0,
        72.0,
        620.0,
        10.0,
        "Step 5(a). Enter the additional amount for the next",
    );
    d.text(
        b2,
        0,
        72.0,
        606.0,
        10.0,
        "reporting period on the attached worksheet line.",
    );

    // 3. Bold sub-step itself (Step 4(a).) above another sub-step (Step 4(b).).
    let p3 = d.elem(None, "P");
    d.text_in(p3, 0, "B", 72.0, 572.0, 10.0, &pdf_str("Step 4(a)."));
    let b3 = d.elem(None, "P");
    d.text(
        b3,
        0,
        72.0,
        556.0,
        10.0,
        "Step 4(b). Enter deductions from the worksheet below",
    );
    d.text(
        b3,
        0,
        72.0,
        542.0,
        10.0,
        "to reduce withholding across the remaining periods.",
    );

    // 4. Multi-item list ending in an ALL-CAPS period item followed by a sibling list with non-child numbers.
    let l1 = d.elem(None, "L");
    let li1 = d.elem(Some(l1), "LI");
    let lb1 = d.elem(Some(li1), "LBody");
    d.text(
        lb1,
        0,
        72.0,
        500.0,
        10.0,
        "1. FIRST ITEM. Standard clause text.",
    );
    let li2 = d.elem(Some(l1), "LI");
    let lb2 = d.elem(Some(li2), "LBody");
    d.text_in(lb2, 0, "B", 72.0, 480.0, 10.0, &pdf_str("2. SECOND ITEM."));
    let l2 = d.elem(None, "L");
    let li3 = d.elem(Some(l2), "LI");
    let lb3 = d.elem(Some(li3), "LBody");
    d.text(
        lb3,
        0,
        72.0,
        460.0,
        10.0,
        "3. THIRD ITEM. Continuation item at same level.",
    );

    d.finish()
}

/// A headed document where standalone regular-weight body-sized section headings are set in a
/// distinct chromatic colour directly above black multi-line body paragraphs.
pub fn colored() -> Vec<u8> {
    let mut d = with_bold_font();
    let h1 = d.elem(None, "H1");
    d.text_in(h1, 0, "B", 72.0, 740.0, 16.0, &pdf_str("Annual Overview"));

    let intro = d.elem(None, "P");
    d.text(intro, 0, 72.0, 710.0, 11.0, LONG);
    d.text(intro, 0, 72.0, 696.0, 11.0, END);

    let sub1 = d.elem(None, "P");
    d.draw(0, "q 0.1 0.35 0.7 rg");
    d.text(sub1, 0, 72.0, 660.0, 11.0, "Regional Data Center Projects");
    d.draw(0, "Q");

    let body1 = d.elem(None, "P");
    d.text(body1, 0, 72.0, 642.0, 11.0, LONG);
    d.text(body1, 0, 72.0, 628.0, 11.0, END);

    let sub2 = d.elem(None, "P");
    d.draw(0, "q 0.1 0.35 0.7 rg");
    d.text(sub2, 0, 72.0, 592.0, 11.0, "4.3.7 Security and privacy");
    d.draw(0, "Q");

    let body2 = d.elem(None, "P");
    d.text(body2, 0, 72.0, 574.0, 11.0, LONG);
    d.text(body2, 0, 72.0, 560.0, 11.0, END);

    d.finish()
}

/// An unheaded document whose entire page sits inside a single unmapped `Article` element holding
/// coloured standalone headings between black multi-line paragraphs.
pub fn colored_in_text() -> Vec<u8> {
    let mut d = Doc::new();
    let art = d.elem(None, "Article");
    d.text(art, 0, 72.0, 730.0, 11.0, LONG);
    d.text(art, 0, 72.0, 716.0, 11.0, END);

    d.draw(0, "q 0.8 0.4 0.2 rg");
    d.text(art, 0, 72.0, 682.0, 12.0, "3 Transitional Period");
    d.draw(0, "Q");

    d.text(art, 0, 72.0, 656.0, 11.0, LONG);
    d.text(art, 0, 72.0, 642.0, 11.0, END);

    d.draw(0, "q 0.8 0.4 0.2 rg");
    d.text(art, 0, 72.0, 608.0, 12.0, "4 Later Developments");
    d.draw(0, "Q");

    d.text(art, 0, 72.0, 582.0, 11.0, LONG);
    d.text(art, 0, 72.0, 568.0, 11.0, END);

    d.finish()
}

/// Valid look-alikes for coloured standalone headings that must stay quiet: achromatic gray text,
/// a coloured Link element, a coloured URL, a coloured callout box whose body shares the same
/// accent colour, a smaller coloured caption, and a colon-terminated label.
pub fn colored_controls() -> Vec<u8> {
    let mut d = with_bold_font();
    let h1 = d.elem(None, "H1");
    d.text_in(h1, 0, "B", 72.0, 750.0, 16.0, &pdf_str("Project Summary"));

    // 1. Achromatic gray text above black prose.
    let gray = d.elem(None, "P");
    d.draw(0, "q 0.45 0.45 0.45 rg");
    d.text(gray, 0, 72.0, 720.0, 11.0, "Muted Metadata Note");
    d.draw(0, "Q");
    let b1 = d.elem(None, "P");
    d.text(b1, 0, 72.0, 704.0, 11.0, LONG);
    d.text(b1, 0, 72.0, 690.0, 11.0, END);

    // 2. Coloured Link element above black prose.
    let p_link = d.elem(None, "P");
    let link = d.elem(Some(p_link), "Link");
    d.draw(0, "q 0.1 0.35 0.7 rg");
    d.text(link, 0, 72.0, 656.0, 11.0, "Read the online guide");
    d.draw(0, "Q");
    let b2 = d.elem(None, "P");
    d.text(b2, 0, 72.0, 640.0, 11.0, LONG);
    d.text(b2, 0, 72.0, 626.0, 11.0, END);

    // 3. Coloured URL text above black prose.
    let url = d.elem(None, "P");
    d.draw(0, "q 0.1 0.35 0.7 rg");
    d.text(url, 0, 72.0, 592.0, 11.0, "https://example.org/guide");
    d.draw(0, "Q");
    let b3 = d.elem(None, "P");
    d.text(b3, 0, 72.0, 576.0, 11.0, LONG);
    d.text(b3, 0, 72.0, 562.0, 11.0, END);

    // 4. Coloured callout where both the lead line and multi-line body share the same accent colour.
    let callout_head = d.elem(None, "P");
    d.draw(0, "q 0.1 0.35 0.7 rg");
    d.text(callout_head, 0, 72.0, 528.0, 11.0, "Highlighted Summary");
    d.draw(0, "Q");
    let callout_body = d.elem(None, "P");
    d.draw(0, "q 0.1 0.35 0.7 rg");
    d.text(callout_body, 0, 72.0, 512.0, 11.0, LONG);
    d.text(callout_body, 0, 72.0, 498.0, 11.0, END);
    d.draw(0, "Q");

    // 5. Smaller coloured table caption above black prose.
    let cap = d.elem(None, "P");
    d.draw(0, "q 0.1 0.35 0.7 rg");
    d.text(
        cap,
        0,
        72.0,
        464.0,
        9.0,
        "Table 1 Regional storage overview",
    );
    d.draw(0, "Q");
    let b5 = d.elem(None, "P");
    d.text(b5, 0, 72.0, 448.0, 11.0, LONG);
    d.text(b5, 0, 72.0, 434.0, 11.0, END);

    // 6. Coloured colon-terminated label above black prose.
    let lbl = d.elem(None, "P");
    d.draw(0, "q 0.1 0.35 0.7 rg");
    d.text(lbl, 0, 72.0, 400.0, 11.0, "Important Note:");
    d.draw(0, "Q");
    let b6 = d.elem(None, "P");
    d.text(b6, 0, 72.0, 384.0, 11.0, LONG);
    d.text(b6, 0, 72.0, 370.0, 11.0, END);

    d.finish()
}

/// An unheaded form with a narrow left-gutter column of bold sequentially numbered section
/// headings (`Section 1`, `Section 2`, `Section 3`) stacked beside multi-line regular body prose.
pub fn side_sections() -> Vec<u8> {
    let mut d = with_bold_font();
    for (num, y) in [(1, 660.0_f32), (2, 500.0), (3, 340.0)] {
        let lbl = d.elem(None, "P");
        d.text_in(lbl, 0, "B", 36.0, y, 11.0, &pdf_str("Section"));
        d.text_in(
            lbl,
            0,
            "B",
            48.0,
            y - 13.0,
            11.0,
            &pdf_str(&num.to_string()),
        );
        let body = d.elem(None, "P");
        d.text(body, 0, 110.0, y, 11.0, LONG);
        d.text(body, 0, 110.0, y - 15.0, 11.0, END);
    }
    d.finish()
}

/// Valid look-alikes for left-gutter side section headings that must stay quiet:
/// - page 1: regular-weight `Section 1..3` labels beside instruction paragraphs;
/// - page 2: tightly stacked bold `Part 1..3` rows with short values (lookup table);
/// - page 3: only two bold `Article 1..2` labels (below the three-item sequence threshold);
/// - page 4: out-of-order bold `Chapter 3`, `Chapter 1`, `Chapter 2`.
pub fn side_sections_controls() -> Vec<u8> {
    let mut d = with_bold_font();
    // Page 1: regular-weight Section 1..3 labels.
    for (num, y) in [(1, 660.0_f32), (2, 500.0), (3, 340.0)] {
        let lbl = d.elem(None, "P");
        d.text(lbl, 0, 36.0, y, 11.0, &format!("Section {num}"));
        let body = d.elem(None, "P");
        d.text(body, 0, 120.0, y, 11.0, LONG);
        d.text(body, 0, 120.0, y - 15.0, 11.0, END);
    }

    // Page 2: tightly stacked bold Part 1..3 rows with short values (no section gap, < 100 chars).
    let p2 = d.add_page();
    for (num, y, val) in [(1, 660.0_f32, "Yes"), (2, 646.0, "No"), (3, 632.0, "N/A")] {
        let lbl = d.elem(None, "P");
        d.text_in(
            lbl,
            p2,
            "B",
            36.0,
            y,
            11.0,
            &pdf_str(&format!("Part {num}")),
        );
        let v = d.elem(None, "P");
        d.text(v, p2, 120.0, y, 11.0, val);
    }

    // Page 3: only two bold Article 1..2 side labels.
    let p3 = d.add_page();
    for (num, y) in [(1, 660.0_f32), (2, 500.0)] {
        let lbl = d.elem(None, "P");
        d.text_in(
            lbl,
            p3,
            "B",
            36.0,
            y,
            11.0,
            &pdf_str(&format!("Article {num}")),
        );
        let body = d.elem(None, "P");
        d.text(body, p3, 120.0, y, 11.0, LONG);
        d.text(body, p3, 120.0, y - 15.0, 11.0, END);
    }

    // Page 4: out-of-order bold Chapter 3, Chapter 1, Chapter 2.
    let p4 = d.add_page();
    for (num, y) in [(3, 660.0_f32), (1, 500.0), (2, 340.0)] {
        let lbl = d.elem(None, "P");
        d.text_in(
            lbl,
            p4,
            "B",
            36.0,
            y,
            11.0,
            &pdf_str(&format!("Chapter {num}")),
        );
        let body = d.elem(None, "P");
        d.text(body, p4, 120.0, y, 11.0, LONG);
        d.text(body, p4, 120.0, y - 15.0, 11.0, END);
    }
    d.finish()
}

/// Valid look-alikes for long FAQ headings with clarifying examples and bold print-form checkbox
/// labels above explanations inside the same paragraph element.
pub fn faq_and_checkbox_controls() -> Vec<u8> {
    let mut d = with_bold_font();
    let h1 = d.elem(None, "H1");
    d.text_in(
        h1,
        0,
        "B",
        72.0,
        748.0,
        16.0,
        &pdf_str("Frequently Asked Questions"),
    );

    let q1 = d.elem(None, "H4");
    d.text_in(
        q1,
        0,
        "B",
        72.0,
        716.0,
        11.0,
        &pdf_str("64. Can a pass-through entity apply an indirect cost rate to subawards?"),
    );
    let a1 = d.elem(None, "P");
    d.text(a1, 0, 72.0, 698.0, 11.0, LONG);

    let q2 = d.elem(None, "H4");
    d.text_in(
        q2,
        0,
        "B",
        72.0,
        668.0,
        11.0,
        &pdf_str(
            "65. Is there a limit on the number of layers of subrecipients for indirect costs?",
        ),
    );
    d.text_in(
        q2,
        0,
        "B",
        72.0,
        654.0,
        11.0,
        &pdf_str("For example, a regional agency may pass grant funds through to a local council,"),
    );
    d.text_in(
        q2,
        0,
        "B",
        72.0,
        640.0,
        11.0,
        &pdf_str("which then uses community providers across several districts as subrecipients."),
    );
    let a2 = d.elem(None, "P");
    d.text(a2, 0, 72.0, 622.0, 11.0, END);

    let q3 = d.elem(None, "H4");
    d.text_in(
        q3,
        0,
        "B",
        72.0,
        594.0,
        11.0,
        &pdf_str("66. Must all entities charge negotiated indirect cost rates on federal awards?"),
    );
    let a3 = d.elem(None, "P");
    d.text(a3, 0, 72.0, 576.0, 11.0, LONG);

    // Drawn stroked square checkbox immediately to the left of a bold option label + explanation.
    d.draw(0, "/Artifact BMC q 0.2 G 1 w 50 518 14 14 re S Q EMC");
    let opt = d.elem(None, "P");
    d.text_in(
        opt,
        0,
        "B",
        72.0,
        520.0,
        11.0,
        &pdf_str("Optional coverage"),
    );
    d.text(opt, 0, 72.0, 504.0, 11.0, LONG);
    d.text(opt, 0, 72.0, 490.0, 11.0, END);

    d.finish()
}

/// Positive controls ensuring long non-FAQ headings containing a question and bold in-text
/// headings without a left checkbox (including ones beside a tiny filled bullet) are still flagged.
pub fn faq_and_checkbox_positive() -> Vec<u8> {
    let mut d = with_bold_font();
    let h1 = d.elem(None, "H1");
    d.text_in(h1, 0, "B", 72.0, 748.0, 16.0, &pdf_str("Program Overview"));

    let s1 = d.elem(None, "H4");
    d.text_in(s1, 0, "B", 72.0, 716.0, 11.0, &pdf_str("General Scope"));
    let p1 = d.elem(None, "P");
    d.text(p1, 0, 72.0, 698.0, 11.0, LONG);

    // Overlong numbered heading without sibling question headings must still warn.
    let bad_h = d.elem(None, "H4");
    d.text_in(
        bad_h,
        0,
        "B",
        72.0,
        668.0,
        11.0,
        &pdf_str(
            "65. Is there a limit on the number of layers of subrecipients for indirect costs?",
        ),
    );
    d.text_in(
        bad_h,
        0,
        "B",
        72.0,
        654.0,
        11.0,
        &pdf_str("For example, a regional agency may pass grant funds through to a local council,"),
    );
    d.text_in(
        bad_h,
        0,
        "B",
        72.0,
        640.0,
        11.0,
        &pdf_str("which then uses community providers across several districts as subrecipients."),
    );
    let p2 = d.elem(None, "P");
    d.text(p2, 0, 72.0, 622.0, 11.0, END);

    let s3 = d.elem(None, "H4");
    d.text_in(s3, 0, "B", 72.0, 594.0, 11.0, &pdf_str("Reporting Rules"));
    let p3 = d.elem(None, "P");
    d.text(p3, 0, 72.0, 576.0, 11.0, LONG);

    // Tiny filled square bullet (4x4 pt, unstroked) must NOT suppress heading-text/in-text.
    d.draw(0, "/Artifact BMC q 0.2 g 62 522 4 4 re f Q EMC");
    let lead = d.elem(None, "P");
    d.text_in(
        lead,
        0,
        "B",
        72.0,
        520.0,
        11.0,
        &pdf_str("Eligibility requirements"),
    );
    d.text(lead, 0, 72.0, 504.0, 11.0, LONG);
    d.text(lead, 0, 72.0, 490.0, 11.0, END);

    d.finish()
}

/// An unheaded document whose body prose uses Light (300) while upright Medium (500) and
/// SemiBold (600) paragraphs serve as section headings, plus a Bold (700) heading directly above
/// SemiBold (600) callout prose.
pub fn font_weight_headings() -> Vec<u8> {
    let mut d = Doc::new();
    let light = named_font(&mut d, "PaveBox-Light", 300);
    let medium = named_font(&mut d, "PaveBox-Medium", 500);
    let semibold = named_font(&mut d, "PaveBox-SemiBold", 600);
    let bold = named_font(&mut d, "PaveBox-Bold", 700);
    d.add_font(0, "LT", light);
    d.add_font(0, "MD", medium);
    d.add_font(0, "SB", semibold);
    d.add_font(0, "BD", bold);

    let h1 = d.elem(None, "P");
    d.text_in(
        h1,
        0,
        "MD",
        72.0,
        740.0,
        10.0,
        &pdf_str("Things You Need to Know"),
    );
    let p1 = d.elem(None, "P");
    d.text_in(
        p1,
        0,
        "LT",
        72.0,
        722.0,
        10.0,
        &pdf_str("Please refer to our Home Loan Fact Sheets for full details regarding our rates."),
    );
    d.text_in(
        p1,
        0,
        "LT",
        72.0,
        708.0,
        10.0,
        &pdf_str("The reference rate for your loan will depend on the repayment type you select."),
    );

    let h2 = d.elem(None, "P");
    d.text_in(
        h2,
        0,
        "SB",
        72.0,
        678.0,
        10.0,
        &pdf_str("Additional Eligibility Rules"),
    );
    let p2 = d.elem(None, "P");
    d.text_in(
        p2,
        0,
        "LT",
        72.0,
        660.0,
        10.0,
        &pdf_str(
            "To be eligible for a package you must hold an initial total home lending balance.",
        ),
    );
    d.text_in(
        p2,
        0,
        "LT",
        72.0,
        646.0,
        10.0,
        &pdf_str("Package rates shown include an annual fee and standard variable rate discounts."),
    );

    // Bold (700) heading directly above SemiBold (600) callout bullets must still be detected.
    let h3 = d.elem(None, "P");
    d.text_in(h3, 0, "BD", 72.0, 616.0, 10.0, &pdf_str("Key Points"));
    let p3 = d.elem(None, "P");
    d.text_in(
        p3,
        0,
        "SB",
        72.0,
        598.0,
        10.0,
        &pdf_str("Reviewers check every eligibility rule carefully before publishing guidance."),
    );
    d.text_in(
        p3,
        0,
        "SB",
        72.0,
        584.0,
        10.0,
        &pdf_str("Additional disclosures apply when comparing fixed and variable loan options."),
    );

    d.finish()
}

/// Valid look-alikes for relative font-weight headings: italic Medium (500) discussion prompts
/// above Light (300) lines, and upright Medium (500) above Regular (400) prose (only +100 step).
pub fn font_weight_controls() -> Vec<u8> {
    let mut d = Doc::new();
    let light = named_font(&mut d, "PaveBox-Light", 300);
    let regular = named_font(&mut d, "PaveBox-Regular", 400);
    let medium = named_font(&mut d, "PaveBox-Medium", 500);
    let medium_italic = named_font(&mut d, "PaveBox-MediumItalic", 500);
    d.add_font(0, "LT", light);
    d.add_font(0, "RG", regular);
    d.add_font(0, "MD", medium);
    d.add_font(0, "MI", medium_italic);

    let title = d.elem(None, "H1");
    d.text_in(title, 0, "RG", 72.0, 748.0, 18.0, &pdf_str("Study Guide"));

    // Italic Medium (500) callout above Regular (400) prose must stay quiet.
    let q1 = d.elem(None, "P");
    d.text_in(
        q1,
        0,
        "MI",
        72.0,
        716.0,
        10.0,
        &pdf_str("Did you have the opportunity to review the notes?"),
    );
    let p1 = d.elem(None, "P");
    d.text_in(
        p1,
        0,
        "RG",
        72.0,
        698.0,
        10.0,
        &pdf_str("Write down what stood out most during the reading and discuss with your group."),
    );
    d.text_in(
        p1,
        0,
        "RG",
        72.0,
        684.0,
        10.0,
        &pdf_str("Keep a brief summary of your key questions for next week's workshop session."),
    );

    // Upright Medium (500) above Regular (400) prose is only a +100 weight step -> stay quiet.
    let sub = d.elem(None, "P");
    d.text_in(
        sub,
        0,
        "MD",
        72.0,
        650.0,
        10.0,
        &pdf_str("Reflection Prompt"),
    );
    let p2 = d.elem(None, "P");
    d.text_in(
        p2,
        0,
        "RG",
        72.0,
        632.0,
        10.0,
        &pdf_str("Consider how the team applied each step during the previous quarterly review."),
    );
    d.text_in(
        p2,
        0,
        "RG",
        72.0,
        618.0,
        10.0,
        &pdf_str(
            "Share two concrete observations that could help refine the checklist next month.",
        ),
    );

    // Extra Light (300) note line to keep Regular (400) dominant while exercising mixed weights.
    let note = d.elem(None, "P");
    d.text_in(
        note,
        0,
        "LT",
        72.0,
        590.0,
        10.0,
        &pdf_str("Optional homework notes."),
    );

    d.finish()
}

/// An unheaded document whose page-1 document title sits in a 1-cell row of a headerless
/// irregular layout table and whose bold section headings sit above multi-line narrative prose in
/// a headerless single-column layout table.
pub fn layout_table_headings() -> Vec<u8> {
    let mut d = with_bold_font();

    // Table 1: headerless irregular layout table with a 16pt bold page-1 document title.
    let t1 = d.elem(None, "Table");
    let tr_title = d.elem(Some(t1), "TR");
    let td_title = d.elem(Some(tr_title), "TD");
    let p_title = d.elem(Some(td_title), "P");
    d.text_in(
        p_title,
        0,
        "B",
        120.0,
        740.0,
        16.0,
        &pdf_str("Annual Payroll Summary Report"),
    );
    for (i, (c1, c2)) in [
        ("Department", "Finance Operations"),
        ("Reporting Period", "January to December 2026"),
        ("Reference Code", "PAY-2026-0042"),
    ]
    .iter()
    .enumerate()
    {
        let y = 708.0 - 16.0 * i as f32;
        let tr = d.elem(Some(t1), "TR");
        let td1 = d.elem(Some(tr), "TD");
        let p1 = d.elem(Some(td1), "P");
        d.text(p1, 0, 72.0, y, 9.0, c1);
        let td2 = d.elem(Some(tr), "TD");
        let p2 = d.elem(Some(td2), "P");
        d.text(p2, 0, 220.0, y, 9.0, c2);
    }

    // Table 2: headerless single-column layout table holding bold section headings above
    // multi-line regular narrative prose.
    let t2 = d.elem(None, "Table");
    for (y, is_head, lines) in [
        (620.0, true, &["Description of findings:"][..]),
        (
            604.0,
            false,
            &[
                "The audit team reviewed payroll ledgers across every regional office during",
                "the fourth quarter and verified all benefit withholding adjustments on file.",
            ][..],
        ),
        (560.0, true, &["Recommended follow-up actions"][..]),
        (
            544.0,
            false,
            &[
                "Supervisors should reconcile quarterly adjustment worksheets before closing",
                "the fiscal calendar and retain signed verification copies for archival review.",
            ][..],
        ),
    ] {
        let tr = d.elem(Some(t2), "TR");
        let td = d.elem(Some(tr), "TD");
        let p = d.elem(Some(td), "P");
        for (li, line) in lines.iter().enumerate() {
            let ly = y - 13.0 * li as f32;
            if is_head {
                d.text_in(p, 0, "B", 72.0, ly, 9.0, &pdf_str(line));
            } else {
                d.text(p, 0, 72.0, ly, 9.0, line);
            }
        }
    }

    d.finish()
}

/// Valid look-alikes for layout-table heading checks in an unheaded document:
/// 1. A real data table with `TH` header cells and a large bold spanning title row.
/// 2. A regular two-column headerless table with bold cells (no 1-cell rows).
/// 3. A single-column headerless layout table where bold prompts sit above short 1-line answers.
pub fn layout_table_headings_controls() -> Vec<u8> {
    let mut d = with_bold_font();

    // 1. Proper data table with TH headers: skipped completely.
    let t1 = d.elem(None, "Table");
    let tr_top = d.elem(Some(t1), "TR");
    let th_top = d.elem(Some(tr_top), "TH");
    d.text_in(
        th_top,
        0,
        "B",
        120.0,
        740.0,
        16.0,
        &pdf_str("Quarterly Metrics Table"),
    );
    for (i, (k, v)) in [
        ("Region", "North"),
        ("Status", "Active"),
        ("Quarter", "Fourth"),
    ]
    .iter()
    .enumerate()
    {
        let y = 710.0 - 16.0 * i as f32;
        let tr = d.elem(Some(t1), "TR");
        let td1 = d.elem(Some(tr), "TD");
        d.text(td1, 0, 72.0, y, 9.0, k);
        let td2 = d.elem(Some(tr), "TD");
        d.text(td2, 0, 220.0, y, 9.0, v);
    }

    // 2. Regular two-column headerless table with bold labels (no single-cell rows).
    let t2 = d.elem(None, "Table");
    for (i, (k, v)) in [
        ("Item Code", "Description"),
        ("A-100", "Standard assembly component"),
        ("A-200", "Heavy duty bracket assembly"),
        ("A-300", "Replacement gasket kit"),
    ]
    .iter()
    .enumerate()
    {
        let y = 630.0 - 16.0 * i as f32;
        let tr = d.elem(Some(t2), "TR");
        let td1 = d.elem(Some(tr), "TD");
        let td2 = d.elem(Some(tr), "TD");
        if i == 0 {
            d.text_in(td1, 0, "B", 72.0, y, 9.0, &pdf_str(k));
            d.text_in(td2, 0, "B", 220.0, y, 9.0, &pdf_str(v));
        } else {
            d.text(td1, 0, 72.0, y, 9.0, k);
            d.text(td2, 0, 220.0, y, 9.0, v);
        }
    }

    // 3. Single-column headerless form table with bold prompts above short N/A answers.
    let t3 = d.elem(None, "Table");
    for (y, is_bold, txt) in [
        (540.0, true, "Summary of additional attachments:"),
        (524.0, false, "N/A"),
        (496.0, true, "Summary of supplementary filings:"),
        (480.0, false, "None"),
    ] {
        let tr = d.elem(Some(t3), "TR");
        let td = d.elem(Some(tr), "TD");
        let p = d.elem(Some(td), "P");
        if is_bold {
            d.text_in(p, 0, "B", 72.0, y, 9.0, &pdf_str(txt));
        } else {
            d.text(p, 0, 72.0, y, 9.0, txt);
        }
    }

    d.finish()
}

/// An unheaded document whose large bold page-1 masthead title sits on the same horizontal band as
/// smaller, horizontally disjoint agency text inside the same container element.
pub fn masthead_title() -> Vec<u8> {
    let mut d = with_bold_font();
    let part = d.elem(None, "Part");
    d.text_in(
        part,
        0,
        "B",
        40.0,
        728.0,
        24.0,
        &pdf_str("2026 Form 1040-V"),
    );
    d.text(part, 0, 380.0, 742.0, 11.0, "Department of the Treasury");
    d.text(part, 0, 380.0, 728.0, 11.0, "Internal Revenue Service");
    d.text(part, 0, 40.0, 668.0, 10.0, LONG);
    d.text(part, 0, 40.0, 654.0, 10.0, END);
    d.text(
        part,
        0,
        40.0,
        640.0,
        10.0,
        "Additional payment voucher details appear in the instructions below.",
    );
    d.finish()
}

/// Valid look-alikes for masthead title splitting inside one container element:
/// 1. A large drop-cap initial right beside smaller body text.
/// 2. A large bold phrase followed closely on the same line by smaller subtitle text (narrow gap).
/// 3. Two same-size horizontally disjoint columns on one row inside a single element.
pub fn masthead_title_controls() -> Vec<u8> {
    let mut d = with_bold_font();
    // 1. Drop cap beside body text in the same paragraph.
    let p1 = d.elem(None, "P");
    d.text_in(p1, 0, "B", 72.0, 712.0, 24.0, &pdf_str("T"));
    d.text(
        p1,
        0,
        92.0,
        724.0,
        10.0,
        "he annual review covers all operations across regional offices.",
    );
    d.text(p1, 0, 92.0, 710.0, 10.0, END);
    // 2. Large bold text with narrow gap (< height) to smaller inline text on the same row.
    let p2 = d.elem(None, "P");
    d.text_in(p2, 0, "B", 72.0, 640.0, 20.0, &pdf_str("Summary"));
    d.text(
        p2,
        0,
        162.0,
        644.0,
        10.0,
        "overview of quarterly results for every active department.",
    );
    // 3. Same-size two-column row inside one element (not a 1.5x display title).
    let p3 = d.elem(None, "P");
    d.text_in(p3, 0, "B", 72.0, 580.0, 11.0, &pdf_str("Column One"));
    d.text(p3, 0, 340.0, 580.0, 11.0, "Column Two");
    // 4. Body prose establishing usual font size.
    let p4 = d.elem(None, "P");
    d.text(p4, 0, 72.0, 520.0, 10.0, LONG);
    d.text(p4, 0, 72.0, 506.0, 10.0, END);
    d.finish()
}

/// An unheaded document with a period-terminated bold display title at the top of page 1 above
/// multi-line regular body prose, and a larger bold question heading directly above a standalone
/// clickable link paragraph.
pub fn period_and_link_headings() -> Vec<u8> {
    let mut d = with_bold_font();
    let p_title = d.elem(None, "P");
    d.text_in(
        p_title,
        0,
        "B",
        80.0,
        720.0,
        18.0,
        &pdf_str("Multiple files are bound together in this package."),
    );
    let body = d.elem(None, "P");
    d.text(body, 0, 80.0, 680.0, 12.0, LONG);
    d.text(body, 0, 80.0, 664.0, 12.0, END);
    d.text(
        body,
        0,
        80.0,
        648.0,
        12.0,
        "Review each enclosed attachment using a compatible viewer.",
    );

    let q = d.elem(None, "P");
    d.text_in(
        q,
        0,
        "B",
        100.0,
        560.0,
        16.0,
        &pdf_str("Need the latest viewer software?"),
    );
    let cta = d.elem(None, "P");
    let link_el = d.elem(Some(cta), "Link");
    d.text_in(
        link_el,
        0,
        "B",
        80.0,
        526.0,
        16.0,
        &pdf_str("Click here to download the latest reader release"),
    );
    let link_annot = lopdf::dictionary! {
        "Subtype" => "Link",
        "Rect" => super::builder::rect([78.0, 522.0, 570.0, 546.0]),
        "A" => lopdf::dictionary! {
            "S" => "URI",
            "URI" => super::builder::text_string("https://example.org/reader"),
        },
        "Contents" => super::builder::text_string("Download the latest reader release"),
    };
    d.annot(0, link_annot, Some(link_el));
    d.finish()
}

/// Valid look-alikes for period-terminated page-1 titles and question-above-link headings:
/// 1. Body-sized bold sentence ending in a period at the top of page 1.
/// 2. Multi-sentence large bold notice ending in a period.
/// 3. Bold question that is itself a clickable link above another link.
/// 4. Bold question above a short clickable button link (< 25 characters).
pub fn period_and_link_headings_controls() -> Vec<u8> {
    let mut d = with_bold_font();
    // 1. Multi-sentence large bold notice (contains ". ") at the top of page 1.
    let notice = d.elem(None, "P");
    d.text_in(
        notice,
        0,
        "B",
        80.0,
        730.0,
        18.0,
        &pdf_str("Review all items. Confirm every entry."),
    );
    let body = d.elem(None, "P");
    d.text(body, 0, 80.0, 692.0, 12.0, LONG);
    d.text(body, 0, 80.0, 676.0, 12.0, END);

    // 2. Body-sized bold sentence ending in a period above regular prose.
    let lead = d.elem(None, "P");
    d.text_in(
        lead,
        0,
        "B",
        80.0,
        620.0,
        12.0,
        &pdf_str("Please review every attachment carefully."),
    );
    let body2 = d.elem(None, "P");
    d.text(body2, 0, 80.0, 598.0, 12.0, LONG);
    d.text(body2, 0, 80.0, 582.0, 12.0, END);

    // 3. Bold question that is itself a link above another link.
    let q_link_p = d.elem(None, "P");
    let q_link = d.elem(Some(q_link_p), "Link");
    d.text_in(
        q_link,
        0,
        "B",
        80.0,
        510.0,
        16.0,
        &pdf_str("Want to read our support FAQ?"),
    );
    let qa = lopdf::dictionary! {
        "Subtype" => "Link",
        "Rect" => super::builder::rect([78.0, 506.0, 360.0, 530.0]),
        "A" => lopdf::dictionary! {
            "S" => "URI",
            "URI" => super::builder::text_string("https://example.org/faq"),
        },
        "Contents" => super::builder::text_string("Read our support FAQ"),
    };
    d.annot(0, qa, Some(q_link));
    let next_p = d.elem(None, "P");
    let next_l = d.elem(Some(next_p), "Link");
    d.text_in(
        next_l,
        0,
        "B",
        80.0,
        482.0,
        16.0,
        &pdf_str("Browse all technical support guides online"),
    );
    let na = lopdf::dictionary! {
        "Subtype" => "Link",
        "Rect" => super::builder::rect([78.0, 478.0, 460.0, 502.0]),
        "A" => lopdf::dictionary! {
            "S" => "URI",
            "URI" => super::builder::text_string("https://example.org/guides"),
        },
        "Contents" => super::builder::text_string("Browse technical support guides"),
    };
    d.annot(0, na, Some(next_l));

    // 4. Bold question above a short link (< 25 chars).
    let q_short = d.elem(None, "P");
    d.text_in(
        q_short,
        0,
        "B",
        80.0,
        410.0,
        16.0,
        &pdf_str("Ready to install the update?"),
    );
    let short_p = d.elem(None, "P");
    let short_l = d.elem(Some(short_p), "Link");
    d.text_in(short_l, 0, "B", 80.0, 382.0, 16.0, &pdf_str("Install now"));
    let sa = lopdf::dictionary! {
        "Subtype" => "Link",
        "Rect" => super::builder::rect([78.0, 378.0, 200.0, 402.0]),
        "A" => lopdf::dictionary! {
            "S" => "URI",
            "URI" => super::builder::text_string("https://example.org/install"),
        },
        "Contents" => super::builder::text_string("Install update"),
    };
    d.annot(0, sa, Some(short_l));
    d.finish()
}

/// An unheaded multi-page document repeating a strictly ascending bold numbered structural section
/// series (`Amendment 1`..`Amendment 3`) above bold subtitle lines and two-row comparison tables.
pub fn section_series() -> Vec<u8> {
    let mut d = Doc::new();
    let bold_font = named_font(&mut d, "PaveBox-Bold", 700);
    for (idx, num) in [1u32, 2, 3].into_iter().enumerate() {
        let page = if idx == 0 { 0 } else { d.add_page() };
        d.add_font(page, "B", bold_font);
        let head = d.elem(None, "P");
        d.text_in(
            head,
            page,
            "B",
            72.0,
            720.0,
            11.0,
            &pdf_str(&format!("Amendment {num}")),
        );
        let sub1 = d.elem(None, "P");
        d.text_in(
            sub1,
            page,
            "B",
            72.0,
            702.0,
            11.0,
            &pdf_str("Draft resolution"),
        );
        let sub2 = d.elem(None, "P");
        d.text_in(
            sub2,
            page,
            "B",
            72.0,
            684.0,
            11.0,
            &pdf_str(&format!("Paragraph {num}")),
        );
        let tbl = d.elem(None, "Table");
        let tr1 = d.elem(Some(tbl), "TR");
        for (x, label) in [(72.0, "Proposal"), (300.0, "Amendment")] {
            let th = d.elem(Some(tr1), "TH");
            d.set(
                th,
                "A",
                lopdf::dictionary! { "O" => "Table", "Scope" => "Column" },
            );
            d.text_in(th, page, "B", x, 656.0, 11.0, &pdf_str(label));
        }
        let tr2 = d.elem(Some(tbl), "TR");
        let td1 = d.elem(Some(tr2), "TD");
        d.text(
            td1,
            page,
            72.0,
            636.0,
            11.0,
            "Original clause wording for review.",
        );
        let td2 = d.elem(Some(tr2), "TD");
        d.text(
            td2,
            page,
            300.0,
            636.0,
            11.0,
            "Revised clause wording for adoption.",
        );
    }
    d.finish()
}

/// Valid look-alikes for multi-page numbered structural section series that must stay quiet:
/// 1. Bold `Table 1`..`Table 3` captions across 3 pages above multi-row tables.
/// 2. Bold `Section 1`..`Section 3` stacked tightly on a single page without content below.
/// 3. Repeated same-number `Chapter 1` banner across 3 pages above multi-row tables.
/// 4. Bold `Article 1`..`Article 3` across 3 pages with a same-row peer label beside each.
pub fn section_series_controls() -> Vec<u8> {
    let mut d = Doc::new();
    let bold_font = named_font(&mut d, "PaveBox-Bold", 700);
    let pages = [0, d.add_page(), d.add_page()];
    // A colon-terminated bold header label establishes `largest = 12pt` with `is_label = true`
    // so `Table 1` is not treated as the page-1 document title; `body` far below establishes
    // the usual 11pt regular font style.
    d.add_font(0, "B", bold_font);
    let top_lbl = d.elem(None, "P");
    d.text_in(top_lbl, 0, "B", 72.0, 770.0, 12.0, &pdf_str("Summary:"));
    for (idx, &page) in pages.iter().enumerate() {
        d.add_font(page, "B", bold_font);
        let num = idx + 1;
        // 1. Caption noun (`Table 1`..`Table 3`) above a multi-row table.
        let cap = d.elem(None, "P");
        d.text_in(
            cap,
            page,
            "B",
            72.0,
            710.0,
            11.0,
            &pdf_str(&format!("Table {num}")),
        );
        let t1 = d.elem(None, "Table");
        let r1 = d.elem(Some(t1), "TR");
        let th1 = d.elem(Some(r1), "TH");
        d.set(
            th1,
            "A",
            lopdf::dictionary! { "O" => "Table", "Scope" => "Column" },
        );
        d.text(th1, page, 72.0, 692.0, 11.0, "Metric");
        let r2 = d.elem(Some(t1), "TR");
        let td1 = d.elem(Some(r2), "TD");
        d.text(td1, page, 72.0, 674.0, 11.0, "100");

        // 3. Repeated same-number `Chapter 1` across 3 pages above a multi-row table.
        let rep = d.elem(None, "P");
        d.text_in(rep, page, "B", 72.0, 620.0, 11.0, &pdf_str("Chapter 1"));
        let t2 = d.elem(None, "Table");
        let r3 = d.elem(Some(t2), "TR");
        let th2 = d.elem(Some(r3), "TH");
        d.set(
            th2,
            "A",
            lopdf::dictionary! { "O" => "Table", "Scope" => "Column" },
        );
        d.text(th2, page, 72.0, 602.0, 11.0, "Code");
        let r4 = d.elem(Some(t2), "TR");
        let td2 = d.elem(Some(r4), "TD");
        d.text(td2, page, 72.0, 584.0, 11.0, "A-1");

        // 4. `Article 1`..`Article 3` with a same-row peer label beside each above a table.
        let art = d.elem(None, "P");
        d.text_in(
            art,
            page,
            "B",
            72.0,
            510.0,
            11.0,
            &pdf_str(&format!("Article {num}")),
        );
        let peer = d.elem(None, "P");
        d.text(peer, page, 240.0, 510.0, 11.0, "Status: Draft");
        let t3 = d.elem(None, "Table");
        let r5 = d.elem(Some(t3), "TR");
        let th3 = d.elem(Some(r5), "TH");
        d.set(
            th3,
            "A",
            lopdf::dictionary! { "O" => "Table", "Scope" => "Column" },
        );
        d.text(th3, page, 72.0, 492.0, 11.0, "Clause");
        let r6 = d.elem(Some(t3), "TR");
        let td3 = d.elem(Some(r6), "TD");
        d.text(td3, page, 72.0, 474.0, 11.0, "Unchanged");
    }

    // 2. Single-page tight `Section 1`..`Section 3` list without content below.
    for (num, y) in [(1, 380.0_f32), (2, 364.0), (3, 348.0)] {
        let sec = d.elem(None, "P");
        d.text_in(
            sec,
            0,
            "B",
            72.0,
            y,
            11.0,
            &pdf_str(&format!("Section {num}")),
        );
    }

    // Regular body prose far below to establish the usual 11pt regular font style.
    let body = d.elem(None, "P");
    d.text(body, 0, 72.0, 220.0, 11.0, LONG);
    d.text(body, 0, 72.0, 204.0, 11.0, END);
    d.finish()
}

/// An unheaded document using single-column Word-style layout tables where:
/// 1. A trailing 1-cell row holds a bold heading with a regular parenthetical qualifier directly
///    above a sibling multi-row form table.
/// 2. A 2-cell row holds a bold section marker (`A.`) and bold section heading directly above an
///    indented 2-cell narrative row (`[blank spacer, multi-line regular prose]`).
pub fn layout_table_labelled() -> Vec<u8> {
    let mut d = with_bold_font();

    // Table 1: intro narrative + 2-col row + spacer + trailing bold+parenthetical heading.
    let t1 = d.elem(None, "Table");
    let r1 = d.elem(Some(t1), "TR");
    let td1 = d.elem(Some(r1), "TD");
    let p1 = d.elem(Some(td1), "P");
    d.text(p1, 0, 48.0, 748.0, 10.0, LONG);
    d.text(p1, 0, 48.0, 734.0, 10.0, END);

    let r2 = d.elem(Some(t1), "TR");
    let td2a = d.elem(Some(r2), "TD");
    d.text_in(td2a, 0, "B", 48.0, 712.0, 10.0, &pdf_str("Case ID:"));
    let td2b = d.elem(Some(r2), "TD");
    d.text(td2b, 0, 140.0, 712.0, 10.0, "2026-0412");

    let r3 = d.elem(Some(t1), "TR");
    let td3 = d.elem(Some(r3), "TD");
    let p3 = d.elem(Some(td3), "P");
    d.text(p3, 0, 48.0, 696.0, 10.0, " ");

    let r4 = d.elem(Some(t1), "TR");
    let td4 = d.elem(Some(r4), "TD");
    let p4 = d.elem(Some(td4), "P");
    d.text_in(
        p4,
        0,
        "B",
        48.0,
        680.0,
        10.0,
        &pdf_str("Applicant Information "),
    );
    d.text(p4, 0, 180.0, 680.0, 10.0, "(at time of filing)");

    // Table 2: immediately following multi-row form table.
    let t2 = d.elem(None, "Table");
    for (i, (k, v)) in [
        ("Region:", "Midwest"),
        ("Status:", "Active"),
        ("Filing:", "Initial"),
    ]
    .iter()
    .enumerate()
    {
        let y = 662.0 - 16.0 * i as f32;
        let tr = d.elem(Some(t2), "TR");
        let c1 = d.elem(Some(tr), "TD");
        d.text(c1, 0, 48.0, y, 10.0, k);
        let c2 = d.elem(Some(tr), "TD");
        d.text(c2, 0, 140.0, y, 10.0, v);
    }

    // Table 3: single-column layout table with a 2-cell bold marker heading above indented prose.
    let t3 = d.elem(None, "Table");
    let s1 = d.elem(Some(t3), "TR");
    let st1 = d.elem(Some(s1), "TD");
    let sp1 = d.elem(Some(st1), "P");
    d.text(sp1, 0, 48.0, 590.0, 10.0, LONG);
    d.text(sp1, 0, 48.0, 576.0, 10.0, END);

    let s2 = d.elem(Some(t3), "TR");
    let st2 = d.elem(Some(s2), "TD");
    let sp2 = d.elem(Some(st2), "P");
    d.text(sp2, 0, 48.0, 560.0, 10.0, " ");

    let s3 = d.elem(Some(t3), "TR");
    let st3a = d.elem(Some(s3), "TD");
    let sp3a = d.elem(Some(st3a), "P");
    d.text_in(sp3a, 0, "B", 48.0, 544.0, 10.0, &pdf_str("A."));
    let st3b = d.elem(Some(s3), "TD");
    let sp3b = d.elem(Some(st3b), "P");
    d.text_in(
        sp3b,
        0,
        "B",
        68.0,
        544.0,
        10.0,
        &pdf_str("Records held at the primary office:"),
    );

    let s4 = d.elem(Some(t3), "TR");
    let st4 = d.elem(Some(s4), "TD");
    let sp4 = d.elem(Some(st4), "P");
    d.text(sp4, 0, 48.0, 528.0, 10.0, " ");

    let s5 = d.elem(Some(t3), "TR");
    let st5a = d.elem(Some(s5), "TD");
    let sp5a = d.elem(Some(st5a), "P");
    d.text(sp5a, 0, 48.0, 512.0, 10.0, " ");
    let st5b = d.elem(Some(s5), "TD");
    let sp5b = d.elem(Some(st5b), "P");
    d.text(sp5b, 0, 68.0, 512.0, 10.0, LONG);
    d.text(sp5b, 0, 68.0, 498.0, 10.0, END);

    d.finish()
}

/// Valid look-alikes for layout-table labelled and trailing-parenthetical headings that must stay
/// quiet:
/// 1. Trailing bold+parenthetical label ending in a colon above a multi-row table.
/// 2. Trailing bold row above a single-row table (not multi-row).
/// 3. Two-cell row whose first bold cell is a word (`Code`), not a section marker, above indented
///    narrative prose.
/// 4. Two-cell bold section-marker row above a short single-line `N/A` answer.
pub fn layout_table_labelled_controls() -> Vec<u8> {
    let mut d = with_bold_font();

    // 1. Trailing bold+parenthetical label ending in a colon above a multi-row table.
    let t1 = d.elem(None, "Table");
    for y in [750.0, 734.0] {
        let tr = d.elem(Some(t1), "TR");
        let td = d.elem(Some(tr), "TD");
        let p = d.elem(Some(td), "P");
        if y > 740.0 {
            d.text(p, 0, 48.0, y, 10.0, LONG);
            d.text(p, 0, 48.0, y - 14.0, 10.0, END);
        } else {
            d.text(p, 0, 48.0, y - 14.0, 10.0, " ");
        }
    }
    let tr_mid = d.elem(Some(t1), "TR");
    let tdm = d.elem(Some(tr_mid), "TD");
    d.text(tdm, 0, 48.0, 704.0, 10.0, " ");
    let tr_end = d.elem(Some(t1), "TR");
    let tde = d.elem(Some(tr_end), "TD");
    let pe = d.elem(Some(tde), "P");
    d.text_in(pe, 0, "B", 48.0, 688.0, 10.0, &pdf_str("Filing Details "));
    d.text(pe, 0, 148.0, 688.0, 10.0, "(optional):");

    let t1_next = d.elem(None, "Table");
    for (i, label) in ["Row one", "Row two"].iter().enumerate() {
        let tr = d.elem(Some(t1_next), "TR");
        let td = d.elem(Some(tr), "TD");
        d.text(td, 0, 48.0, 670.0 - 16.0 * i as f32, 10.0, label);
    }

    // 2. Trailing bold row above a single-row table.
    let t2 = d.elem(None, "Table");
    let r2a = d.elem(Some(t2), "TR");
    let c2a = d.elem(Some(r2a), "TD");
    let p2a = d.elem(Some(c2a), "P");
    d.text(p2a, 0, 48.0, 610.0, 10.0, LONG);
    d.text(p2a, 0, 48.0, 596.0, 10.0, END);
    for y in [580.0, 566.0] {
        let tr = d.elem(Some(t2), "TR");
        let td = d.elem(Some(tr), "TD");
        d.text(td, 0, 48.0, y, 10.0, " ");
    }
    let r2b = d.elem(Some(t2), "TR");
    let c2b = d.elem(Some(r2b), "TD");
    d.text_in(
        c2b,
        0,
        "B",
        48.0,
        550.0,
        10.0,
        &pdf_str("Summary of Attachments"),
    );
    let t2_single = d.elem(None, "Table");
    let sr = d.elem(Some(t2_single), "TR");
    let std = d.elem(Some(sr), "TD");
    d.text(std, 0, 48.0, 534.0, 10.0, "Single row note");

    // 3 & 4. Word prefix (`Code`) above indented prose, and section marker (`A.`) above short `N/A`.
    let t3 = d.elem(None, "Table");
    let r3a = d.elem(Some(t3), "TR");
    let c3a = d.elem(Some(r3a), "TD");
    let p3a = d.elem(Some(c3a), "P");
    d.text(p3a, 0, 48.0, 480.0, 10.0, LONG);
    d.text(p3a, 0, 48.0, 466.0, 10.0, END);

    let r3b = d.elem(Some(t3), "TR");
    let c3b = d.elem(Some(r3b), "TD");
    d.text(c3b, 0, 48.0, 450.0, 10.0, " ");

    let r3c = d.elem(Some(t3), "TR");
    let c3c1 = d.elem(Some(r3c), "TD");
    d.text_in(c3c1, 0, "B", 48.0, 434.0, 10.0, &pdf_str("Code"));
    let c3c2 = d.elem(Some(r3c), "TD");
    d.text_in(
        c3c2,
        0,
        "B",
        96.0,
        434.0,
        10.0,
        &pdf_str("Quarterly summary description"),
    );

    let r3d = d.elem(Some(t3), "TR");
    let c3d1 = d.elem(Some(r3d), "TD");
    d.text(c3d1, 0, 48.0, 418.0, 10.0, " ");
    let c3d2 = d.elem(Some(r3d), "TD");
    let p3d2 = d.elem(Some(c3d2), "P");
    d.text(p3d2, 0, 96.0, 418.0, 10.0, LONG);
    d.text(p3d2, 0, 96.0, 404.0, 10.0, END);

    let r3e = d.elem(Some(t3), "TR");
    let c3e = d.elem(Some(r3e), "TD");
    d.text(c3e, 0, 48.0, 388.0, 10.0, " ");

    let r3f = d.elem(Some(t3), "TR");
    let c3f1 = d.elem(Some(r3f), "TD");
    d.text_in(c3f1, 0, "B", 48.0, 372.0, 10.0, &pdf_str("A."));
    let c3f2 = d.elem(Some(r3f), "TD");
    d.text_in(
        c3f2,
        0,
        "B",
        68.0,
        372.0,
        10.0,
        &pdf_str("Records held at the primary office:"),
    );

    let r3g = d.elem(Some(t3), "TR");
    let c3g1 = d.elem(Some(r3g), "TD");
    d.text(c3g1, 0, 48.0, 356.0, 10.0, " ");
    let c3g2 = d.elem(Some(r3g), "TD");
    d.text(c3g2, 0, 68.0, 356.0, 10.0, "N/A");

    d.finish()
}

/// An unheaded document whose page-1 bold display title sits inside a single `P`/`Span` whose
/// marked-content sequences jump backwards and interlock inside words on one horizontal line
/// (for example small-caps capitals emitted before surrounding letters).
pub fn reordered_line() -> Vec<u8> {
    let mut d = with_bold_font();
    // PaveBox glyph width is 0.6 * size: at 16pt each char is 9.6pt wide.
    // Visual line: "Park " (120..168) + "C" (168..177.6) + "lass" (177.6..216)
    //            + "R" (216..225.6) + "oom " (225.6..264) + "A" (264..273.6) + "pp" (273.6..292.8)
    let p = d.elem(None, "P");
    let span = d.elem(Some(p), "Span");
    d.text_in(span, 0, "B", 264.0, 720.0, 16.0, &pdf_str("A"));
    d.text_in(span, 0, "B", 168.0, 720.0, 16.0, &pdf_str("C"));
    d.text_in(span, 0, "B", 216.0, 720.0, 16.0, &pdf_str("R"));
    d.text_in(span, 0, "B", 120.0, 720.0, 16.0, &pdf_str("Park "));
    d.text_in(span, 0, "B", 177.6, 720.0, 16.0, &pdf_str("lass"));
    d.text_in(span, 0, "B", 225.6, 720.0, 16.0, &pdf_str("oom "));
    d.text_in(span, 0, "B", 273.6, 720.0, 16.0, &pdf_str("pp"));

    let body = d.elem(None, "P");
    d.text(body, 0, 72.0, 680.0, 11.0, LONG);
    d.text(body, 0, 72.0, 664.0, 11.0, END);
    d.finish()
}

/// Valid look-alikes for reordered single-line coalescing that must stay quiet:
/// 1. A four-column bold header row in one `P` tagged right-to-left across wide column gaps
///    (must not coalesce into 1 line because gaps exceed line height).
/// 2. An out-of-order interlocking bold figure caption (`"Figure 2 Overview"`).
/// 3. An out-of-order interlocking period-terminated bold sentence (`"Summary line."`).
pub fn reordered_line_controls() -> Vec<u8> {
    let mut d = with_bold_font();
    // 1. Four-column bold row tagged right-to-left across wide horizontal gaps.
    let row = d.elem(None, "P");
    d.text_in(row, 0, "B", 420.0, 720.0, 12.0, &pdf_str("Total"));
    d.text_in(row, 0, "B", 310.0, 720.0, 12.0, &pdf_str("Status"));
    d.text_in(row, 0, "B", 190.0, 720.0, 12.0, &pdf_str("Region"));
    d.text_in(row, 0, "B", 72.0, 720.0, 12.0, &pdf_str("Item"));

    // 2. Interlocking out-of-order bold caption ("F" 72..79.2, "igure 2 Ove" 79.2..158.4, "rview" 158.4..194.4).
    let cap = d.elem(None, "P");
    d.text_in(cap, 0, "B", 158.4, 680.0, 12.0, &pdf_str("rview"));
    d.text_in(cap, 0, "B", 72.0, 680.0, 12.0, &pdf_str("F"));
    d.text_in(cap, 0, "B", 79.2, 680.0, 12.0, &pdf_str("igure 2 Ove"));

    // 3. Period-terminated interlocking out-of-order bold sentence ("Summary line." = 72..165.6).
    let sent = d.elem(None, "P");
    d.text_in(sent, 0, "B", 158.4, 656.0, 12.0, &pdf_str("."));
    d.text_in(sent, 0, "B", 72.0, 656.0, 12.0, &pdf_str("S"));
    d.text_in(sent, 0, "B", 79.2, 656.0, 12.0, &pdf_str("ummary line"));

    let body = d.elem(None, "P");
    d.text(body, 0, 72.0, 636.0, 11.0, LONG);
    d.text(body, 0, 72.0, 620.0, 11.0, END);
    d.finish()
}

/// A mixed `Part` container whose larger bold section heading sits directly above two consecutive
/// lines of untagged regular body prose (skipped by tagged-only block collection), with only short
/// tagged fragments nearby.
pub fn untagged_body_in_text() -> Vec<u8> {
    let mut d = with_bold_font();
    let part = d.elem(None, "Part");
    // Top-half tagged regular prose establishes usual 10pt non-bold body style and keeps `title()`
    // from matching the lower-half heading.
    d.text(part, 0, 72.0, 720.0, 10.0, LONG);
    d.text(part, 0, 72.0, 706.0, 10.0, END);

    // Lower-half larger bold heading in the same `Part` element, followed by short tagged labels
    // and two full lines of untagged regular 10pt prose directly underneath.
    d.text_in(
        part,
        0,
        "B",
        72.0,
        340.0,
        12.0,
        &pdf_str("How To Complete Section 2"),
    );
    d.text_in(part, 0, "B", 72.0, 324.0, 10.0, &pdf_str("Line 1."));
    d.text(part, 0, 72.0, 300.0, 10.0, "return.");
    d.draw(
        0,
        "BT /F1 10 Tf 120 324 Td (Enter your identification number on this form before filing.) Tj ET",
    );
    d.draw(
        0,
        "BT /F1 10 Tf 72 312 Td (Keep a copy of the signed schedule with your annual records.) Tj ET",
    );
    d.finish()
}

/// Valid look-alikes for untagged-body heading fallback in a mixed `Part` container that must stay
/// quiet:
/// 1. Same-size bold label above two untagged regular prose lines.
/// 2. Larger bold heading above two artifacted prose lines.
/// 3. Larger bold heading above only a single untagged regular prose line.
/// 4. Larger bold heading above two untagged bold lines.
pub fn untagged_body_in_text_controls() -> Vec<u8> {
    let mut d = with_bold_font();
    let part = d.elem(None, "Part");
    d.text(part, 0, 72.0, 720.0, 10.0, LONG);
    d.text(part, 0, 72.0, 706.0, 10.0, END);

    // 1. Same-size (10pt) bold label above two untagged regular lines.
    d.text_in(
        part,
        0,
        "B",
        72.0,
        340.0,
        10.0,
        &pdf_str("Same size bold label"),
    );
    d.draw(
        0,
        "BT /F1 10 Tf 72 326 Td (Enter your identification number on this form before filing.) Tj ET",
    );
    d.draw(
        0,
        "BT /F1 10 Tf 72 314 Td (Keep a copy of the signed schedule with your annual records.) Tj ET",
    );

    // 2. Larger bold heading above two artifacted lines.
    d.text_in(
        part,
        0,
        "B",
        72.0,
        270.0,
        12.0,
        &pdf_str("Above artifacted lines"),
    );
    d.artifact_text(
        0,
        72.0,
        254.0,
        "Enter your identification number on this form before filing.",
    );
    d.artifact_text(
        0,
        72.0,
        242.0,
        "Keep a copy of the signed schedule with your annual records.",
    );

    // 3. Larger bold heading above only one untagged regular line.
    d.text_in(
        part,
        0,
        "B",
        72.0,
        200.0,
        12.0,
        &pdf_str("Above single untagged line"),
    );
    d.draw(
        0,
        "BT /F1 10 Tf 72 184 Td (Enter your identification number on this form before filing.) Tj ET",
    );

    // 4. Larger bold heading above two untagged bold lines.
    d.text_in(
        part,
        0,
        "B",
        72.0,
        140.0,
        12.0,
        &pdf_str("Above bold untagged lines"),
    );
    d.draw(
        0,
        "BT /B 10 Tf 72 124 Td (Enter your identification number on this form before filing.) Tj ET",
    );
    d.draw(
        0,
        "BT /B 10 Tf 72 112 Td (Keep a copy of the signed schedule with your annual records.) Tj ET",
    );
    d.finish()
}

/// Same-line split headings whose left half is a standalone section/part designator (`Part I-A`,
/// `Section 2.`, `1.`) separated by a badge/tab gap from the heading title in a sibling heading
/// element of the same level.
pub fn split_part_prefix() -> Vec<u8> {
    let mut d = with_bold_font();
    let h1 = d.elem(None, "H1");
    d.text_in(h1, 0, "B", 72.0, 740.0, 18.0, &pdf_str("Annual Tax Return"));

    // 1. Div-wrapped H2 "Part I-A" + H2 "Child Tax Credit" separated by an 18pt badge gap.
    let sect1 = d.elem(None, "Sect");
    let d1 = d.elem(Some(sect1), "Div");
    let h_p1 = d.elem(Some(d1), "H2");
    d.text_in(h_p1, 0, "B", 72.0, 690.0, 12.0, &pdf_str("Part I-A"));
    let d2 = d.elem(Some(sect1), "Div");
    let h_t1 = d.elem(Some(d2), "H2");
    d.text_in(
        h_t1,
        0,
        "B",
        148.0,
        690.0,
        12.0,
        &pdf_str("Child Tax Credit and Other Dependents"),
    );
    d.para(
        None,
        0,
        668.0,
        "Complete this section before signing the return for the calendar year.",
    );

    // 2. Period-terminated section designator H2 "Section 2." + H2 "Annual Reporting Requirements".
    let h_p2 = d.elem(None, "H2");
    d.text_in(h_p2, 0, "B", 72.0, 610.0, 12.0, &pdf_str("Section 2."));
    let h_t2 = d.elem(None, "H2");
    d.text_in(
        h_t2,
        0,
        "B",
        162.0,
        610.0,
        12.0,
        &pdf_str("Annual Reporting Requirements"),
    );
    d.para(
        None,
        0,
        588.0,
        "Keep supporting schedules with your records for three years after filing.",
    );

    // 3. Numbered prefix H2 "1." + H2 "Overview" across a tab gap.
    let h_p3 = d.elem(None, "H2");
    d.text_in(h_p3, 0, "B", 72.0, 530.0, 12.0, &pdf_str("1."));
    let h_t3 = d.elem(None, "H2");
    d.text_in(h_t3, 0, "B", 104.0, 530.0, 12.0, &pdf_str("Overview"));
    d.para(
        None,
        0,
        508.0,
        "Review each section carefully and verify all totals before submitting.",
    );
    d.finish()
}

/// Valid look-alikes for same-line section-prefix split headings that must stay quiet:
/// - two sibling part headers side by side (`Part I` beside `Part II`);
/// - two non-prefix headings across a tab gap (`Summary` beside `Details`);
/// - a part prefix separated by a wide column gap (`> 3x` height) from an unrelated heading;
/// - a two-word non-designator heading (`Part Time` beside `Schedule`);
/// - a properly unified single heading (`Part III: Final Certification`).
pub fn split_part_prefix_controls() -> Vec<u8> {
    let mut d = with_bold_font();
    let h1 = d.elem(None, "H1");
    d.text_in(h1, 0, "B", 72.0, 740.0, 18.0, &pdf_str("Annual Tax Return"));

    // 1. Two sibling part designators side by side.
    let h_a1 = d.elem(None, "H2");
    d.text_in(h_a1, 0, "B", 72.0, 690.0, 12.0, &pdf_str("Part I"));
    let h_a2 = d.elem(None, "H2");
    d.text_in(h_a2, 0, "B", 134.0, 690.0, 12.0, &pdf_str("Part II"));

    // 2. Two non-prefix headings separated by a tab gap (> 0.35x height).
    let h_b1 = d.elem(None, "H2");
    d.text_in(h_b1, 0, "B", 72.0, 640.0, 12.0, &pdf_str("Summary"));
    let h_b2 = d.elem(None, "H2");
    d.text_in(h_b2, 0, "B", 142.0, 640.0, 12.0, &pdf_str("Details"));

    // 3. Part designator separated by a wide column gap (> 3x height).
    let h_c1 = d.elem(None, "H2");
    d.text_in(h_c1, 0, "B", 72.0, 590.0, 12.0, &pdf_str("Part I"));
    let h_c2 = d.elem(None, "H2");
    d.text_in(
        h_c2,
        0,
        "B",
        240.0,
        590.0,
        12.0,
        &pdf_str("Unrelated Column"),
    );

    // 4. Non-designator two-word heading starting with "Part" ("Part Time" beside "Schedule").
    let h_d1 = d.elem(None, "H2");
    d.text_in(h_d1, 0, "B", 72.0, 540.0, 12.0, &pdf_str("Part Time"));
    let h_d2 = d.elem(None, "H2");
    d.text_in(h_d2, 0, "B", 154.0, 540.0, 12.0, &pdf_str("Schedule"));

    // 5. Properly unified single heading.
    let h_e = d.elem(None, "H2");
    d.text_in(
        h_e,
        0,
        "B",
        72.0,
        490.0,
        12.0,
        &pdf_str("Part III: Final Certification"),
    );
    d.para(
        None,
        0,
        468.0,
        "Sign and date the return before mailing it to the processing center.",
    );
    d.finish()
}

/// Two-column directory whose rows are merged line-by-line into `P` elements across a wide
/// horizontal gap, trapping four bold section headings (including a wrapped two-line mid-column
/// heading) inside paragraphs beside another column's text.
pub fn column_merged() -> Vec<u8> {
    let mut d = with_bold_font();
    let h1 = d.elem(None, "H1");
    d.text_in(
        h1,
        0,
        "B",
        54.0,
        740.0,
        16.0,
        &pdf_str("Regional Plant Species Directory"),
    );
    let rows: &[(bool, &str, bool, &str)] = &[
        (
            true,
            "EASTERN WOODLAND SPECIES",
            true,
            "WESTERN COASTAL SPECIES",
        ),
        (false, "Red maple", false, "Coast redwood"),
        (false, "White oak", false, "Sitka spruce"),
        (false, "Sugar birch", false, "Douglas fir"),
        (false, "Black walnut", false, "Western hemlock"),
        (false, "Yellow poplar", true, "SUBALPINE CONIFER SPECIES"),
        (false, "American beech", true, "HIGH ELEVATION GROUP"),
        (false, "Sweet birch", false, "Subalpine fir"),
        (false, "River birch", false, "Whitebark pine"),
        (false, "Silver maple", false, "Mountain hemlock"),
        (true, "SHARED WETLAND SPECIES", false, "Lodgepole pine"),
        (false, "Bald cypress", false, "Engelmann spruce"),
        (false, "Black willow", false, "Bristlecone pine"),
        (false, "Swamp tupelo", false, "Limber pine"),
    ];
    for (idx, &(lb, lt, rb, rt)) in rows.iter().enumerate() {
        let p = d.elem(None, "P");
        let y = 700.0 - 14.0 * idx as f32;
        if lb {
            d.text_in(p, 0, "B", 54.0, y, 10.0, &pdf_str(lt));
        } else {
            d.text(p, 0, 54.0, y, 10.0, lt);
        }
        if rb {
            d.text_in(p, 0, "B", 330.0, y, 10.0, &pdf_str(rt));
        } else {
            d.text(p, 0, 330.0, y, 10.0, rt);
        }
    }
    d.finish()
}

/// Valid look-alikes for column-merged heading detection that must stay quiet:
/// 1. Page 1: a two-column row-merged list with bold column headers only on the first row and no
///    independent mid-column section headings.
/// 2. Page 2: a two-column row-merged numeric summary with bold category labels on the left and
///    numeric values on the right.
pub fn column_merged_controls() -> Vec<u8> {
    let mut d = Doc::new();
    let bold_font = named_font(&mut d, "PaveBox-Bold", 700);
    d.add_font(0, "B", bold_font);
    let p1 = d.add_page();
    d.add_font(p1, "B", bold_font);

    let h1 = d.elem(None, "H1");
    d.text_in(
        h1,
        0,
        "B",
        54.0,
        740.0,
        16.0,
        &pdf_str("Two-Column Layout Controls"),
    );

    // Page 1: bold top-row headers only, followed by regular rows with no mid-column headings.
    let page1_rows: &[(bool, &str, bool, &str)] = &[
        (true, "Species Name", true, "Native Region"),
        (false, "Red maple", false, "Eastern valley"),
        (false, "White oak", false, "Central ridge"),
        (false, "Sugar birch", false, "Northern basin"),
        (false, "Black walnut", false, "River terrace"),
        (false, "Yellow poplar", false, "Piedmont slope"),
        (false, "Sweet birch", false, "Upland hollow"),
    ];
    for (idx, &(lb, lt, rb, rt)) in page1_rows.iter().enumerate() {
        let p = d.elem(None, "P");
        let y = 700.0 - 14.0 * idx as f32;
        if lb {
            d.text_in(p, 0, "B", 54.0, y, 10.0, &pdf_str(lt));
        } else {
            d.text(p, 0, 54.0, y, 10.0, lt);
        }
        if rb {
            d.text_in(p, 0, "B", 330.0, y, 10.0, &pdf_str(rt));
        } else {
            d.text(p, 0, 330.0, y, 10.0, rt);
        }
    }

    // Page 2: bold mid-column labels in col 1 beside numeric amounts in col 2.
    let page2_rows: &[(bool, &str, bool, &str)] = &[
        (true, "Spring Totals", true, "Amount"),
        (false, "Maple saplings", false, "142.50"),
        (false, "Oak seedlings", false, "218.75"),
        (false, "Birch cuttings", false, "305.00"),
        (true, "Autumn Totals", false, "412.25"),
        (false, "Pine grafts", false, "189.00"),
        (false, "Cedar stock", false, "264.50"),
        (false, "Spruce liners", false, "319.80"),
    ];
    for (idx, &(lb, lt, rb, rt)) in page2_rows.iter().enumerate() {
        let p = d.elem(None, "P");
        let y = 700.0 - 14.0 * idx as f32;
        if lb {
            d.text_in(p, p1, "B", 54.0, y, 10.0, &pdf_str(lt));
        } else {
            d.text(p, p1, 54.0, y, 10.0, lt);
        }
        if rb {
            d.text_in(p, p1, "B", 330.0, y, 10.0, &pdf_str(rt));
        } else {
            d.text(p, p1, 330.0, y, 10.0, rt);
        }
    }
    d.finish()
}

/// Form field sub-captions vs. real headings beneath `/Widget` boxes:
/// 1. A small (7pt) bold hint centered tightly directly under a `/Widget` field above 10pt body
///    prose must NOT be flagged as `heading-text/in-paragraph`.
/// 2. A body-sized (10pt) bold heading below a `/Widget` field above 10pt body prose MUST still
///    be flagged as `heading-text/in-paragraph`.
pub fn widget_subcaption() -> Vec<u8> {
    let mut d = with_bold_font();
    let h1 = d.elem(None, "H1");
    d.text_in(h1, 0, "B", 72.0, 740.0, 18.0, &pdf_str("Tax Authorization"));

    // 1. Small 7pt bold sub-caption tightly under a Widget text field above 10pt body prose.
    let p_prompt1 = d.elem(None, "P");
    d.text(
        p_prompt1,
        0,
        72.0,
        684.0,
        10.0,
        "Enter your five-digit personal identification number in the box.",
    );
    let form1 = d.elem(None, "Form");
    let ap1 = d.d.add_object(Stream::new(
        dictionary! { "Type" => "XObject", "Subtype" => "Form", "BBox" => rect([0.0, 0.0, 140.0, 18.0]) },
        b"q 0.8 w 0 G 0 0 140 18 re S Q".to_vec(),
    ));
    let w1 = d.annot(
        0,
        dictionary! {
            "Subtype" => "Widget", "FT" => "Tx", "T" => text_string("pin_code"),
            "TU" => text_string("Five-digit personal identification number"), "F" => 4,
            "Rect" => rect([400.0, 680.0, 540.0, 698.0]),
            "AP" => dictionary! { "N" => ap1 },
        },
        Some(form1),
    );
    d.fields.push(w1.into());
    let cap = d.elem(None, "P");
    d.text_in(
        cap,
        0,
        "B",
        420.0,
        671.0,
        7.0,
        &pdf_str("Do not enter all zeros"),
    );
    let body1 = d.elem(None, "P");
    d.text(
        body1,
        0,
        72.0,
        652.0,
        10.0,
        "I certify that the numeric entry above is my signature for this electronic filing.",
    );
    d.text(
        body1,
        0,
        72.0,
        638.0,
        10.0,
        "Keep a copy of this completed authorization with your records for three years.",
    );

    // 2. Body-sized 10pt bold heading below a Widget field (NOT smaller than body prose below).
    let form2 = d.elem(None, "Form");
    let ap2 = d.d.add_object(Stream::new(
        dictionary! { "Type" => "XObject", "Subtype" => "Form", "BBox" => rect([0.0, 0.0, 180.0, 18.0]) },
        b"q 0.8 w 0 G 0 0 180 18 re S Q".to_vec(),
    ));
    let w2 = d.annot(
        0,
        dictionary! {
            "Subtype" => "Widget", "FT" => "Tx", "T" => text_string("applicant_name"),
            "TU" => text_string("Applicant full name"), "F" => 4,
            "Rect" => rect([72.0, 580.0, 252.0, 598.0]),
            "AP" => dictionary! { "N" => ap2 },
        },
        Some(form2),
    );
    d.fields.push(w2.into());
    let real_heading = d.elem(None, "P");
    d.text_in(
        real_heading,
        0,
        "B",
        72.0,
        566.0,
        10.0,
        &pdf_str("Certification Statement"),
    );
    let body2 = d.elem(None, "P");
    d.text(
        body2,
        0,
        72.0,
        548.0,
        10.0,
        "Sign and date this document before mailing it to the regional office for review.",
    );
    d.text(
        body2,
        0,
        72.0,
        534.0,
        10.0,
        "Incomplete forms will be returned without processing to the address listed above.",
    );
    d.finish()
}
