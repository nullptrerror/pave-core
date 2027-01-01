// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

//! Pages whose tags are in the wrong order, and pages that have more than one good order.
use super::builder::{pdf_str, rect, text_string, Doc};
use lopdf::{dictionary, Object, ObjectId, Stream};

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

/// A short box in the margin aligns with the first paragraph. Only the first two
/// pages put it between two later paragraphs in the tag order.
pub fn sidebars() -> Vec<u8> {
    let mut d = Doc::new();
    let heading = d.elem(None, "H1");
    d.text(heading, 0, 140.0, 740.0, 18.0, "Visiting the garden");
    for (i, (order, left, y, wide)) in [
        ("ABSC", true, 680.0, false),
        ("ABCSD", false, 680.0, false),
        ("SABC", true, 680.0, false),
        ("ASBC", false, 680.0, false),
        ("ABCS", true, 680.0, false),
        ("ABSC", false, 600.0, false),
        ("ABSC", false, 680.0, true),
        ("ABSFC", false, 680.0, false),
    ]
    .into_iter()
    .enumerate()
    {
        let page = if i == 0 { 0 } else { d.add_page() };
        let section = d.elem(None, "Sect");
        for part in order.bytes() {
            if part == b'F' {
                let figure = d.elem(Some(section), "Figure");
                d.set(
                    figure,
                    "Alt",
                    text_string("The rectangular greenhouse plot"),
                );
                d.set(
                    figure,
                    "A",
                    dictionary! {
                        "O" => "Layout", "Placement" => "Block",
                        "BBox" => rect([140.0, 360.0, 366.0, 565.0]),
                    },
                );
                let mcid = d.mcid(figure, page);
                d.draw(
                    page,
                    &format!("/Figure <</MCID {mcid}>> BDC q 0.4 g 140 360 226 205 re f Q EMC"),
                );
                continue;
            }
            let side = part == b'S';
            let parent = if side {
                d.elem(Some(section), "Div")
            } else {
                section
            };
            let p = d.elem(Some(parent), "P");
            let x = if !side {
                140.0
            } else if left {
                40.0
            } else {
                390.0
            };
            let top = if side {
                y
            } else if order.contains('F') && part == b'C' {
                320.0
            } else {
                680.0 - 56.0 * f32::from(part - b'A')
            };
            let lines = match part {
                b'S' if !wide => ["Garden gates", "close before", "sunset."],
                b'A' => [
                    "Visit the garden in the afternoon.",
                    "A path leads through the trees and",
                    "ends at the pond near the gate.",
                ],
                b'B' => [
                    "The greenhouse stays warm all year.",
                    "In winter, the glass panels keep",
                    "the cold wind out.",
                ],
                _ => [
                    "The cafe serves vegetable soup.",
                    "Hot drinks are available from noon",
                    "until the end of the day.",
                ],
            };
            for (n, line) in lines.into_iter().enumerate() {
                d.text(p, page, x, top - n as f32 * 14.0, 10.0, line);
            }
        }
    }
    d.finish()
}

/// A floating right-hand Sect callout box anchored mid-sequence between uniformly spaced
/// single-line legend paragraphs while extending below the remaining legend line.
pub fn sidebar_box() -> Vec<u8> {
    let mut d = Doc::new();
    let p1 = d.elem(None, "P");
    d.text(
        p1,
        0,
        36.0,
        170.0,
        10.0,
        "W  whitespace required between tokens",
    );
    let p2 = d.elem(None, "P");
    d.text(p2, 0, 36.0, 148.0, 10.0, "n/a  not allowed combination");
    let sect = d.elem(None, "Sect");
    let box_p = d.elem(Some(sect), "P");
    for (n, line) in [
        "This notice applies to the",
        "entire matrix shown above and",
        "summarizes funding sponsorship",
        "approved for public release.",
    ]
    .into_iter()
    .enumerate()
    {
        d.text(box_p, 0, 380.0, 136.0 - n as f32 * 13.0, 10.0, line);
    }
    let p3 = d.elem(None, "P");
    d.text(p3, 0, 36.0, 126.0, 10.0, "bold  reserved keyword in syntax");
    d.finish()
}

/// Valid look-alikes for floating side boxes near single-line paragraphs:
/// - page 1: side box read cleanly after all three legend lines;
/// - page 2: side note starting beside line 2 without extending below line 3;
/// - page 3: side box placed at a large section break between lines 2 and 3.
pub fn sidebar_box_controls() -> Vec<u8> {
    let mut d = Doc::new();
    // Page 1: side box after the legend.
    for (y, txt) in [
        (170.0, "W  whitespace required between tokens"),
        (148.0, "n/a  not allowed combination"),
        (126.0, "bold  reserved keyword in syntax"),
    ] {
        let p = d.elem(None, "P");
        d.text(p, 0, 36.0, y, 10.0, txt);
    }
    let s1 = d.elem(None, "Sect");
    let b1 = d.elem(Some(s1), "P");
    for (n, line) in [
        "This notice applies to the",
        "entire matrix shown above and",
        "summarizes funding sponsorship",
        "approved for public release.",
    ]
    .into_iter()
    .enumerate()
    {
        d.text(b1, 0, 380.0, 136.0 - n as f32 * 13.0, 10.0, line);
    }

    // Page 2: side note aligned with line 2, ending above line 3's bottom.
    let pg2 = d.add_page();
    let p2a = d.elem(None, "P");
    d.text(
        p2a,
        pg2,
        36.0,
        170.0,
        10.0,
        "W  whitespace required between tokens",
    );
    let p2b = d.elem(None, "P");
    d.text(p2b, pg2, 36.0, 148.0, 10.0, "n/a  not allowed combination");
    let s2 = d.elem(None, "Sect");
    let b2 = d.elem(Some(s2), "P");
    for (n, line) in ["Note for line two", "stays beside it."]
        .into_iter()
        .enumerate()
    {
        d.text(b2, pg2, 380.0, 152.0 - n as f32 * 12.0, 10.0, line);
    }
    let p2c = d.elem(None, "P");
    d.text(
        p2c,
        pg2,
        36.0,
        126.0,
        10.0,
        "bold  reserved keyword in syntax",
    );

    // Page 3: large vertical break between line 2 and line 3 (separate section).
    let pg3 = d.add_page();
    let p3a = d.elem(None, "P");
    d.text(
        p3a,
        pg3,
        36.0,
        220.0,
        10.0,
        "W  whitespace required between tokens",
    );
    let p3b = d.elem(None, "P");
    d.text(p3b, pg3, 36.0, 198.0, 10.0, "n/a  not allowed combination");
    let s3 = d.elem(None, "Sect");
    let b3 = d.elem(Some(s3), "P");
    for (n, line) in [
        "This notice applies to the",
        "entire matrix shown above and",
        "summarizes funding sponsorship",
        "approved for public release.",
    ]
    .into_iter()
    .enumerate()
    {
        d.text(b3, pg3, 380.0, 180.0 - n as f32 * 13.0, 10.0, line);
    }
    let p3c = d.elem(None, "P");
    d.text(
        p3c,
        pg3,
        36.0,
        120.0,
        10.0,
        "bold  reserved keyword in syntax",
    );
    d.finish()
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

/// Two columns of text, as rows of the page. The right one starts in the middle of a paragraph.
const ROWS: [[&str; 2]; 6] = [
    [
        "The oldest tree of the town",
        "its leaves in the autumn, and",
    ],
    [
        "stands next to the bridge. It",
        "some of them reach the river.",
    ],
    ["was planted by a teacher and", ""],
    [
        "her class more than a hundred",
        "The town looks after its trees.",
    ],
    [
        "years ago. A lime tree loses",
        "Each spring, two people climb",
    ],
    ["", "up and cut the dead branches."],
];

fn row(d: &mut Doc, element: ObjectId, page: usize, y: f32, texts: [&str; 2], right: f32) {
    for (x, text) in [(72.0, texts[0]), (right, texts[1])] {
        if !text.is_empty() {
            d.text(element, page, x, y, 11.0, text);
        }
    }
}

/// Two columns that are tagged across: each row of the page as a paragraph, and all rows as one.
pub fn across_columns() -> Vec<u8> {
    let mut d = Doc::new();
    d.para(None, 0, 700.0, "Trees of the town");
    for (line, texts) in ROWS.into_iter().enumerate() {
        let element = d.elem(None, "P");
        row(&mut d, element, 0, 660.0 - 14.0 * line as f32, texts, 320.0);
    }
    let page = d.add_page();
    let element = d.elem(None, "P");
    for (line, texts) in ROWS.into_iter().enumerate() {
        row(
            &mut d,
            element,
            page,
            660.0 - 14.0 * line as f32,
            texts,
            320.0,
        );
    }
    d.finish()
}

/// Rows with a gap that are read across for a good reason, and columns that are read one by one.
pub fn beside_each_other() -> Vec<u8> {
    let mut d = Doc::new();
    let rows = |d: &mut Doc, page: usize, top: f32, rows: &[[&str; 2]], right: &[f32]| {
        for (line, texts) in rows.iter().enumerate() {
            let element = d.elem(None, "P");
            let right = right[line % right.len()];
            row(d, element, page, top - 14.0 * line as f32, *texts, right);
        }
    };
    // Names with their values, chapters with their pages, and two lines for signatures
    let values = [
        ["Name", "Maria Lopez of the parks office"],
        ["Street", "Seven Bridges Road in the old town"],
        ["Best time", "Every morning before the school starts"],
        ["Subject", "The lime tree next to the bridge"],
    ];
    rows(&mut d, 0, 700.0, &values, &[200.0]);
    let chapters = [
        ["How to plant a tree", "4"],
        ["How to water a tree", "9"],
        ["How to cut a tree", "15"],
        ["What grows under a tree", "21"],
    ];
    rows(&mut d, 0, 600.0, &chapters, &[480.0]);
    let signatures = [
        [
            "Place and date of the order",
            "Name of the person who orders",
        ],
        ["Bern, the first of May", "Maria Lopez of the parks"],
    ];
    rows(&mut d, 0, 500.0, &signatures, &[320.0]);

    // A short label and room to write an answer belong with the question on the left.
    let answers = [
        ["Did you visit a park?", "Yes No Which?____________"],
        ["Did you take a bus?", "Yes No Which route?________"],
        ["Did you stop for lunch?", "Yes No Where?____________"],
    ];
    rows(&mut d, 0, 400.0, &answers, &[320.0]);

    // Gaps that are not below each other, and rows that are far from each other
    let page = d.add_page();
    rows(&mut d, page, 700.0, &ROWS[..5], &[270.0, 310.0, 350.0]);
    for (line, texts) in ROWS.into_iter().enumerate() {
        let element = d.elem(None, "P");
        row(
            &mut d,
            element,
            page,
            500.0 - 60.0 * line as f32,
            texts,
            320.0,
        );
    }

    // The same columns in a good order
    let page = d.add_page();
    for column in 0..2 {
        let element = d.elem(None, "P");
        for (line, texts) in ROWS.into_iter().enumerate() {
            let texts = if column == 0 {
                [texts[0], ""]
            } else {
                ["", texts[1]]
            };
            row(
                &mut d,
                element,
                page,
                660.0 - 14.0 * line as f32,
                texts,
                320.0,
            );
        }
    }
    d.finish()
}

/// Adds a visible, bordered widget wrapped in a `Form` element under `parent`.
#[allow(clippy::too_many_arguments)]
fn widget_field(
    d: &mut Doc,
    parent: Option<ObjectId>,
    page: usize,
    ft: &str,
    ff: Option<i64>,
    name: &str,
    tu: &str,
    box_rect: [f32; 4],
    caption: Option<&str>,
) -> ObjectId {
    let form = d.elem(parent, "Form");
    let w = (box_rect[2] - box_rect[0]).max(1.0);
    let h = (box_rect[3] - box_rect[1]).max(1.0);
    let ap_ops = format!("/Tx BMC 0 G 0.5 0.5 {} {} re S EMC", w - 1.0, h - 1.0);
    let ap = d.d.add_object(Stream::new(
        dictionary! {
            "Type" => "XObject",
            "Subtype" => "Form",
            "BBox" => vec![0.into(), 0.into(), Object::Real(w as f64), Object::Real(h as f64)],
        },
        ap_ops.into_bytes(),
    ));
    let mut mk = dictionary! { "BC" => vec![0.into()] };
    if let Some(ca) = caption {
        mk.set("CA", text_string(ca));
    }
    let mut dict = dictionary! {
        "Subtype" => "Widget",
        "FT" => ft,
        "T" => text_string(name),
        "TU" => text_string(tu),
        "Rect" => rect(box_rect),
        "F" => 4,
        "DA" => text_string("/F1 12 Tf 0 g"),
        "MK" => mk,
        "AP" => dictionary! { "N" => ap },
    };
    if let Some(flags) = ff {
        dict.set("Ff", flags);
    }
    let id = d.annot(page, dict, Some(form));
    d.fields.push(id.into());
    form
}

/// Form fields tagged before their labels (left and above) and columns of fields tagged from
/// bottom to top (including on a rotated page).
pub fn form_fields() -> Vec<u8> {
    let mut d = Doc::new();

    // Page 1: three text fields tagged before their left-hand labels.
    let h1 = d.elem(None, "H1");
    d.text(h1, 0, 72.0, 730.0, 18.0, "Registration form");
    for (name, tu, y) in [
        ("first_name", "First name", 660.0),
        ("last_name", "Last name", 630.0),
        ("email", "Email address", 600.0),
    ] {
        let p = d.elem(None, "P");
        widget_field(
            &mut d,
            Some(p),
            0,
            "Tx",
            None,
            name,
            tu,
            [180.0, y, 340.0, y + 18.0],
            None,
        );
    }
    let labels = d.elem(None, "P");
    // Split the required asterisk from the first label text to test same-line merging.
    d.text(labels, 0, 72.0, 664.0, 12.0, "*");
    d.text(labels, 0, 79.2, 664.0, 12.0, "First name:");
    d.text(labels, 0, 72.0, 634.0, 12.0, "*Last name:");
    d.text(labels, 0, 72.0, 604.0, 12.0, "*Email address:");

    // Page 2: three text fields tagged before their above-box labels.
    let page = d.add_page();
    let h2 = d.elem(None, "H2");
    d.text(h2, page, 72.0, 730.0, 14.0, "Contact details");
    for (name, tu, y) in [
        ("street", "Street", 660.0),
        ("city", "City", 610.0),
        ("postal", "Postal code", 560.0),
    ] {
        let p = d.elem(None, "P");
        widget_field(
            &mut d,
            Some(p),
            page,
            "Tx",
            None,
            name,
            tu,
            [72.0, y, 272.0, y + 18.0],
            None,
        );
    }
    for (label, y) in [
        ("STREET ADDRESS", 682.0),
        ("CITY", 632.0),
        ("POSTAL CODE", 582.0),
    ] {
        d.para(None, page, y, label);
    }

    // Page 3: four fields in a single column tagged from bottom to top.
    let page = d.add_page();
    let h2 = d.elem(None, "H2");
    d.text(h2, page, 72.0, 730.0, 14.0, "Class rooms");
    for (name, tu, y) in [
        ("room4", "Room 4", 560.0),
        ("room3", "Room 3", 590.0),
        ("room2", "Room 2", 620.0),
        ("room1", "Room 1", 650.0),
    ] {
        let p = d.elem(None, "P");
        widget_field(
            &mut d,
            Some(p),
            page,
            "Tx",
            None,
            name,
            tu,
            [180.0, y, 300.0, y + 18.0],
            None,
        );
    }

    // Page 4: three fields in a column tagged bottom-to-top on a /Rotate 90 page.
    let page = d.add_page();
    turn(&mut d, page);
    let h2 = d.elem(None, "H2");
    text_up(&mut d, h2, page, 72, 100, "Schedule");
    for (name, tu, x) in [
        ("slot3", "Slot 3", 200.0),
        ("slot2", "Slot 2", 170.0),
        ("slot1", "Slot 1", 140.0),
    ] {
        let p = d.elem(None, "P");
        widget_field(
            &mut d,
            Some(p),
            page,
            "Tx",
            None,
            name,
            tu,
            [x, 100.0, x + 18.0, 220.0],
            None,
        );
    }

    d.finish()
}

/// Valid look-alike forms that must not trigger form reading-order warnings.
pub fn form_controls() -> Vec<u8> {
    let mut d = Doc::new();

    // Page 1: left-labelled text fields in order, checkboxes before right-hand labels, and a push
    // button followed by a note.
    let h1 = d.elem(None, "H1");
    d.text(h1, 0, 72.0, 730.0, 18.0, "Membership form");
    for (label, name, tu, y) in [
        ("First name:", "ctrl_first", "First name", 660.0),
        ("Last name:", "ctrl_last", "Last name", 630.0),
        ("Email:", "ctrl_email", "Email address", 600.0),
    ] {
        let p = d.elem(None, "P");
        d.text(p, 0, 72.0, y + 4.0, 12.0, label);
        widget_field(
            &mut d,
            Some(p),
            0,
            "Tx",
            None,
            name,
            tu,
            [180.0, y, 340.0, y + 18.0],
            None,
        );
    }
    for (label, name, tu, y) in [
        ("Newsletter", "cb_news", "Receive newsletter", 550.0),
        ("Events", "cb_events", "Receive event notices", 525.0),
        ("Updates", "cb_updates", "Receive updates", 500.0),
    ] {
        let p = d.elem(None, "P");
        widget_field(
            &mut d,
            Some(p),
            0,
            "Btn",
            None,
            name,
            tu,
            [72.0, y, 86.0, y + 14.0],
            None,
        );
        d.text(p, 0, 96.0, y + 2.0, 12.0, label);
    }
    let btn_p = d.elem(None, "P");
    widget_field(
        &mut d,
        Some(btn_p),
        0,
        "Btn",
        Some(1 << 16),
        "submit_btn",
        "Submit form",
        [180.0, 440.0, 260.0, 462.0],
        Some("Submit"),
    );
    d.para(None, 0, 445.0, "Send form:");

    // Page 2: two columns of above-labelled fields (jumping from col 1 bottom to col 2 top) plus
    // an instruction paragraph directly below the fields.
    let page = d.add_page();
    let h2 = d.elem(None, "H2");
    d.text(h2, page, 72.0, 730.0, 14.0, "Address columns");
    for (col_x, prefix) in [(72.0, "home"), (320.0, "work")] {
        for (i, (label, y)) in [("STREET", 660.0), ("CITY", 610.0), ("POSTAL", 560.0)]
            .into_iter()
            .enumerate()
        {
            let p = d.elem(None, "P");
            d.text(p, page, col_x, y + 22.0, 10.0, label);
            widget_field(
                &mut d,
                Some(p),
                page,
                "Tx",
                None,
                &format!("{prefix}_{i}"),
                &format!("{prefix} {label}"),
                [col_x, y, col_x + 168.0, y + 18.0],
                None,
            );
        }
    }
    d.para(None, page, 536.0, "Sign and return within ten days.");

    // Page 3: a Table of form fields (like a tax-form dependents table) followed by prose.
    let page = d.add_page();
    let h2 = d.elem(None, "H2");
    d.text(h2, page, 72.0, 730.0, 14.0, "Household members");
    let table = d.elem(None, "Table");
    let header_row = d.elem(Some(table), "TR");
    for (col_x, title) in [(72.0, "Name"), (272.0, "Age")] {
        let th = d.elem(Some(header_row), "TH");
        d.set(th, "A", dictionary! { "O" => "Table", "Scope" => "Column" });
        d.text(th, page, col_x, 690.0, 12.0, title);
    }
    for row_idx in 0..3 {
        let tr = d.elem(Some(table), "TR");
        let y = 660.0 - 28.0 * row_idx as f32;
        for (col_x, w, kind) in [(72.0, 180.0, "name"), (272.0, 80.0, "age")] {
            let td = d.elem(Some(tr), "TD");
            widget_field(
                &mut d,
                Some(td),
                page,
                "Tx",
                None,
                &format!("member_{row_idx}_{kind}"),
                &format!("Member {} {kind}", row_idx + 1),
                [col_x, y, col_x + w, y + 18.0],
                None,
            );
        }
    }
    d.para(None, page, 560.0, "Attach another sheet if needed.");

    // Page 4: fields followed only by decorative underscores (non-alphanumeric) and a single
    // checkbox-before-left-label pair with zero intervening widgets.
    let page = d.add_page();
    let h2 = d.elem(None, "H2");
    d.text(h2, page, 72.0, 730.0, 14.0, "Signatures");
    for (i, y) in [660.0, 620.0, 580.0].into_iter().enumerate() {
        let p = d.elem(None, "P");
        widget_field(
            &mut d,
            Some(p),
            page,
            "Tx",
            None,
            &format!("sig_{i}"),
            &format!("Signature {}", i + 1),
            [180.0, y, 360.0, y + 18.0],
            None,
        );
    }
    let rules = d.elem(None, "P");
    for y in [662.0, 622.0, 582.0] {
        d.text(rules, page, 72.0, y, 12.0, "________");
    }
    let pair = d.elem(None, "P");
    widget_field(
        &mut d,
        Some(pair),
        page,
        "Btn",
        None,
        "agree_cb",
        "I agree",
        [180.0, 520.0, 194.0, 534.0],
        None,
    );
    d.text(pair, page, 120.0, 522.0, 12.0, "Agree:");

    d.finish()
}

/// Table rows whose cells jump backwards from right to left in tag order, including on a rotated
/// page.
pub fn table_cells() -> Vec<u8> {
    let mut d = Doc::new();

    // Page 1: a 4-column table with three out-of-order rows and one valid row.
    let h1 = d.elem(None, "H1");
    d.text(h1, 0, 72.0, 730.0, 18.0, "Quarterly shipments");
    let table = d.elem(None, "Table");

    // Row 1 (header): last column tagged first (col 4 -> col 1 -> col 2 -> col 3).
    let header_row = d.elem(Some(table), "TR");
    for (x, label) in [
        (420.0, "Notes"),
        (72.0, "Item"),
        (200.0, "Units"),
        (310.0, "Value"),
    ] {
        let th = d.elem(Some(header_row), "TH");
        d.set(th, "A", dictionary! { "O" => "Table", "Scope" => "Column" });
        d.text(th, 0, x, 680.0, 12.0, label);
    }

    // Row 2 (valid LTR row): must not be flagged.
    let ok_row = d.elem(Some(table), "TR");
    for (x, value) in [
        (72.0, "Apples"),
        (200.0, "120"),
        (310.0, "$240"),
        (420.0, "Fresh"),
    ] {
        let td = d.elem(Some(ok_row), "TD");
        d.text(td, 0, x, 655.0, 12.0, value);
    }

    // Row 3: last cell tagged right after the first cell (col 1 -> col 4 -> col 2 -> col 3).
    let swapped_row = d.elem(Some(table), "TR");
    for (x, value) in [
        (72.0, "Pears"),
        (420.0, "Cold store"),
        (200.0, "85"),
        (310.0, "$190"),
    ] {
        let td = d.elem(Some(swapped_row), "TD");
        let p = d.elem(Some(td), "P");
        d.text(p, 0, x, 630.0, 12.0, value);
    }

    // Row 4: nested Span + cell border drawing with swapped trailing cell.
    let styled_row = d.elem(Some(table), "TR");
    let c1 = d.elem(Some(styled_row), "TD");
    d.text(c1, 0, 72.0, 605.0, 12.0, "Plums");
    let c4 = d.elem(Some(styled_row), "TD");
    let c4_p = d.elem(Some(c4), "P");
    let c4_span = d.elem(Some(c4_p), "Span");
    d.text(c4_span, 0, 420.0, 605.0, 12.0, "Local");
    let border_mcid = d.mcid(c4_span, 0);
    d.draw(
        0,
        &format!("/Span <</MCID {border_mcid}>> BDC q 0 G 418 602 80 16 re S Q EMC"),
    );
    let c2 = d.elem(Some(styled_row), "TD");
    d.text(c2, 0, 200.0, 605.0, 12.0, "60");
    let c3 = d.elem(Some(styled_row), "TD");
    d.text(c3, 0, 310.0, 605.0, 12.0, "$150");

    // Page 2 (/Rotate 90): 3-column rotated table where data row jumps backwards visually.
    let page = d.add_page();
    turn(&mut d, page);
    let h2 = d.elem(None, "H2");
    text_up(&mut d, h2, page, 72, 72, "Rotated table");
    let rtable = d.elem(None, "Table");
    let rhead = d.elem(Some(rtable), "TR");
    for (y, title) in [(72, "Region"), (220, "Count"), (360, "Status")] {
        let th = d.elem(Some(rhead), "TH");
        d.set(th, "A", dictionary! { "O" => "Table", "Scope" => "Column" });
        text_up(&mut d, th, page, 120, y, title);
    }
    let rdata = d.elem(Some(rtable), "TR");
    for (y, value) in [(72, "North"), (360, "Open"), (220, "42")] {
        let td = d.elem(Some(rdata), "TD");
        text_up(&mut d, td, page, 150, y, value);
    }

    d.finish()
}

/// Valid look-alike tables that must not trigger table-cell reading-order warnings.
pub fn table_controls() -> Vec<u8> {
    let mut d = Doc::new();

    let h1 = d.elem(None, "H1");
    d.text(h1, 0, 72.0, 740.0, 18.0, "Control tables");

    // 1. Standard LTR table with THead/TBody, trailing spaces, border drawings, and an empty cell.
    let t1 = d.elem(None, "Table");
    let thead = d.elem(Some(t1), "THead");
    let hr = d.elem(Some(thead), "TR");
    for (x, title) in [
        (72.0, "Date"),
        (180.0, "City"),
        (300.0, "Count"),
        (410.0, "Note"),
    ] {
        let th = d.elem(Some(hr), "TH");
        d.set(th, "A", dictionary! { "O" => "Table", "Scope" => "Column" });
        d.text(th, 0, x, 700.0, 12.0, title);
    }
    let tbody = d.elem(Some(t1), "TBody");
    let dr1 = d.elem(Some(tbody), "TR");
    for (x, value) in [
        (72.0, "08/20/2015      "),
        (180.0, "Berkeley"),
        (300.0, "39"),
        (410.0, "Active"),
    ] {
        let td = d.elem(Some(dr1), "TD");
        d.text(td, 0, x, 678.0, 12.0, value);
    }
    let dr2 = d.elem(Some(tbody), "TR");
    let empty_row_vals = [
        (72.0, Some("08/21/2015")),
        (180.0, None),
        (300.0, Some("56")),
        (410.0, Some("Pending")),
    ];
    for (x, value) in empty_row_vals {
        let td = d.elem(Some(dr2), "TD");
        if let Some(v) = value {
            d.text(td, 0, x, 656.0, 12.0, v);
        }
    }

    // 2. Pure right-to-left monotonic table (all cells run right-to-left; zero rightward steps).
    let t2 = d.elem(None, "Table");
    let rtl_h = d.elem(Some(t2), "TR");
    for (x, title) in [
        (410.0, "Col 1"),
        (300.0, "Col 2"),
        (180.0, "Col 3"),
        (72.0, "Col 4"),
    ] {
        let th = d.elem(Some(rtl_h), "TH");
        d.set(th, "A", dictionary! { "O" => "Table", "Scope" => "Column" });
        d.text(th, 0, x, 600.0, 12.0, title);
    }
    let rtl_r = d.elem(Some(t2), "TR");
    for (x, value) in [(410.0, "10"), (300.0, "20"), (180.0, "30"), (72.0, "40")] {
        let td = d.elem(Some(rtl_r), "TD");
        d.text(td, 0, x, 578.0, 12.0, value);
    }

    // 3. Two-column table ordered right-to-left (fewer than 3 cells).
    let t3 = d.elem(None, "Table");
    let two_h = d.elem(Some(t3), "TR");
    for (x, title) in [(300.0, "Right"), (72.0, "Left")] {
        let th = d.elem(Some(two_h), "TH");
        d.set(th, "A", dictionary! { "O" => "Table", "Scope" => "Column" });
        d.text(th, 0, x, 520.0, 12.0, title);
    }
    let two_r = d.elem(Some(t3), "TR");
    for (x, value) in [(300.0, "B"), (72.0, "A")] {
        let td = d.elem(Some(two_r), "TD");
        d.text(td, 0, x, 498.0, 12.0, value);
    }

    // 4. A TR whose cells wrap cleanly onto two separate vertical lines (zero vertical overlap).
    let t4 = d.elem(None, "Table");
    let wrap_h = d.elem(Some(t4), "TR");
    for (x, y, title) in [
        (72.0, 440.0, "First"),
        (240.0, 440.0, "Second"),
        (72.0, 416.0, "Third"),
        (240.0, 416.0, "Fourth"),
    ] {
        let th = d.elem(Some(wrap_h), "TH");
        d.set(th, "A", dictionary! { "O" => "Table", "Scope" => "Column" });
        d.text(th, 0, x, y, 12.0, title);
    }
    let wrap_r = d.elem(Some(t4), "TR");
    for (x, y, value) in [
        (72.0, 386.0, "One"),
        (240.0, 386.0, "Two"),
        (72.0, 362.0, "Three"),
        (240.0, 362.0, "Four"),
    ] {
        let td = d.elem(Some(wrap_r), "TD");
        d.text(td, 0, x, y, 12.0, value);
    }

    // 5. Outer table with a nested table inside the middle cell (both tables in valid LTR order).
    let outer = d.elem(None, "Table");
    let outer_h = d.elem(Some(outer), "TR");
    for (x, title) in [(72.0, "Group"), (200.0, "Details"), (420.0, "Total")] {
        let th = d.elem(Some(outer_h), "TH");
        d.set(th, "A", dictionary! { "O" => "Table", "Scope" => "Column" });
        d.text(th, 0, x, 300.0, 12.0, title);
    }
    let outer_r = d.elem(Some(outer), "TR");
    let od1 = d.elem(Some(outer_r), "TD");
    d.text(od1, 0, 72.0, 270.0, 12.0, "Fruit");
    let od2 = d.elem(Some(outer_r), "TD");
    let inner = d.elem(Some(od2), "Table");
    let inner_h = d.elem(Some(inner), "TR");
    for (x, title) in [(200.0, "Kind"), (280.0, "Qty"), (340.0, "Cost")] {
        let th = d.elem(Some(inner_h), "TH");
        d.set(th, "A", dictionary! { "O" => "Table", "Scope" => "Column" });
        d.text(th, 0, x, 270.0, 10.0, title);
    }
    let inner_r = d.elem(Some(inner), "TR");
    for (x, value) in [(200.0, "Pear"), (280.0, "4"), (340.0, "$8")] {
        let td = d.elem(Some(inner_r), "TD");
        d.text(td, 0, x, 252.0, 10.0, value);
    }
    let od3 = d.elem(Some(outer_r), "TD");
    d.text(od3, 0, 420.0, 270.0, 12.0, "$8");

    d.finish()
}

/// Three pages of lists whose items are tagged out of top-to-bottom order in the same column:
/// 1. An item (`a)`) placed after a sibling whose nested list sits visually below `a)`.
/// 2. Two swapped items (`3.` before `2.`) inside a four-item list.
/// 3. The same swapped-item pattern on a page with `/Rotate 90`.
pub fn list_items() -> Vec<u8> {
    let mut d = Doc::new();
    let h1 = d.elem(None, "H1");
    d.text(h1, 0, 72.0, 750.0, 18.0, "Tax summary");

    // Page 1: LI[1] holds "1." plus nested i..iii below y=680; LI[2] jumps back up to "a)" at y=680.
    let l1 = d.elem(None, "L");
    d.set(
        l1,
        "A",
        dictionary! { "O" => "List", "ListNumbering" => "Decimal" },
    );
    let li1 = d.elem(Some(l1), "LI");
    let lb1 = d.elem(Some(li1), "LBody");
    d.text(lb1, 0, 72.0, 700.0, 12.0, "1. Value Added Tax Act");
    let sub = d.elem(Some(lb1), "L");
    d.set(
        sub,
        "A",
        dictionary! { "O" => "List", "ListNumbering" => "LowerRoman" },
    );
    for (i, sub_text) in [
        "i. Imported raw minerals",
        "ii. Livestock farming insurance",
        "iii. Pipeline project goods",
    ]
    .into_iter()
    .enumerate()
    {
        let sli = d.elem(Some(sub), "LI");
        let slb = d.elem(Some(sli), "LBody");
        d.text(slb, 0, 96.0, 660.0 - 20.0 * i as f32, 12.0, sub_text);
    }
    let li2 = d.elem(Some(l1), "LI");
    let lb2 = d.elem(Some(li2), "LBody");
    d.text(lb2, 0, 72.0, 680.0, 12.0, "a) Exempt taxes on:");
    let li3 = d.elem(Some(l1), "LI");
    let lb3 = d.elem(Some(li3), "LBody");
    d.text(lb3, 0, 72.0, 595.0, 12.0, "b) Amend refund rules.");
    let li4 = d.elem(Some(l1), "LI");
    let lb4 = d.elem(Some(li4), "LBody");
    d.text(lb4, 0, 72.0, 570.0, 12.0, "2. Income Tax Act");

    // Page 2: Swapped middle items (3. tagged before 2.) in a four-item list.
    let p2 = d.add_page();
    let l2 = d.elem(None, "L");
    d.set(
        l2,
        "A",
        dictionary! { "O" => "List", "ListNumbering" => "Decimal" },
    );
    for (y, label, body) in [
        (700.0, "1.", "Prepare the soil"),
        (660.0, "3.", "Backfill around roots"),
        (680.0, "2.", "Place the sapling upright"),
        (640.0, "4.", "Water the base thoroughly"),
    ] {
        let li = d.elem(Some(l2), "LI");
        let lbl = d.elem(Some(li), "Lbl");
        d.text(lbl, p2, 72.0, y, 12.0, label);
        let lbody = d.elem(Some(li), "LBody");
        d.text(lbody, p2, 96.0, y, 12.0, body);
    }

    // Page 3: Rotated 90 degrees clockwise (visual top-to-bottom runs along increasing x).
    let p3 = d.add_page();
    turn(&mut d, p3);
    let l3 = d.elem(None, "L");
    d.set(
        l3,
        "A",
        dictionary! { "O" => "List", "ListNumbering" => "Decimal" },
    );
    for (x, text) in [
        (72, "1. First rotated item"),
        (132, "3. Third rotated item"),
        (102, "2. Second rotated item"),
        (162, "4. Fourth rotated item"),
    ] {
        let li = d.elem(Some(l3), "LI");
        let lbody = d.elem(Some(li), "LBody");
        text_up(&mut d, lbody, p3, x, 72, text);
    }

    d.finish()
}

/// Valid look-alike lists that must emit zero `reading-order` findings:
/// 1. Properly ordered nested list.
/// 2. Two-column list flowing from bottom of column 1 to top of column 2.
/// 3. Horizontal inline navigation list on a single row.
/// 4. List item with a full-width first line and left-column sub-items followed by a right-column
///    sibling item.
/// 5. Multi-page list continuing cleanly at the top of page 2.
pub fn list_controls() -> Vec<u8> {
    let mut d = Doc::new();
    let h1 = d.elem(None, "H1");
    d.text(h1, 0, 72.0, 760.0, 18.0, "Park guide");

    // 1. Properly ordered nested list.
    let l1 = d.elem(None, "L");
    d.set(
        l1,
        "A",
        dictionary! { "O" => "List", "ListNumbering" => "Decimal" },
    );
    let li1 = d.elem(Some(l1), "LI");
    let lbl1 = d.elem(Some(li1), "Lbl");
    d.text(lbl1, 0, 72.0, 725.0, 11.0, "1.");
    let lb1 = d.elem(Some(li1), "LBody");
    d.text(lb1, 0, 90.0, 725.0, 11.0, "Planting rules");
    let sub = d.elem(Some(lb1), "L");
    d.set(
        sub,
        "A",
        dictionary! { "O" => "List", "ListNumbering" => "LowerAlpha" },
    );
    for (i, (lbl_t, body_t)) in [("a)", "Choose full sun"), ("b)", "Dig wide holes")]
        .into_iter()
        .enumerate()
    {
        let sli = d.elem(Some(sub), "LI");
        let slbl = d.elem(Some(sli), "Lbl");
        d.text(slbl, 0, 108.0, 707.0 - 16.0 * i as f32, 11.0, lbl_t);
        let slb = d.elem(Some(sli), "LBody");
        d.text(slb, 0, 128.0, 707.0 - 16.0 * i as f32, 11.0, body_t);
    }
    for (i, (lbl_t, body_t)) in [("2.", "Watering rules"), ("3.", "Pruning rules")]
        .into_iter()
        .enumerate()
    {
        let li = d.elem(Some(l1), "LI");
        let lbl = d.elem(Some(li), "Lbl");
        d.text(lbl, 0, 72.0, 671.0 - 18.0 * i as f32, 11.0, lbl_t);
        let lb = d.elem(Some(li), "LBody");
        d.text(lb, 0, 90.0, 671.0 - 18.0 * i as f32, 11.0, body_t);
    }

    // 2. Two-column list wrapping from column 1 to column 2.
    let l2 = d.elem(None, "L");
    d.set(
        l2,
        "A",
        dictionary! { "O" => "List", "ListNumbering" => "Decimal" },
    );
    for (i, (x, y, lbl_t, body_t)) in [
        (72.0, 610.0, "1.", "Oak"),
        (72.0, 592.0, "2.", "Maple"),
        (72.0, 574.0, "3.", "Birch"),
        (320.0, 610.0, "4.", "Cedar"),
        (320.0, 592.0, "5.", "Pine"),
        (320.0, 574.0, "6.", "Spruce"),
    ]
    .into_iter()
    .enumerate()
    {
        let _ = i;
        let li = d.elem(Some(l2), "LI");
        let lbl = d.elem(Some(li), "Lbl");
        d.text(lbl, 0, x, y, 11.0, lbl_t);
        let lb = d.elem(Some(li), "LBody");
        d.text(lb, 0, x + 18.0, y, 11.0, body_t);
    }

    // 3. Horizontal inline navigation list.
    let l3 = d.elem(None, "L");
    for (x, text) in [
        (72.0, "Home"),
        (160.0, "Guides"),
        (250.0, "Trees"),
        (340.0, "Contact"),
    ] {
        let li = d.elem(Some(l3), "LI");
        let lb = d.elem(Some(li), "LBody");
        d.text(lb, 0, x, 530.0, 11.0, text);
    }

    // 4. Full-width opener with left-column sub-items followed by a right-column sibling item.
    let l4 = d.elem(None, "L");
    let c1_li = d.elem(Some(l4), "LI");
    let c1_lb = d.elem(Some(c1_li), "LBody");
    d.text(
        c1_lb,
        0,
        72.0,
        480.0,
        11.0,
        "Overview of planting zones across the northern and southern districts",
    );
    let c1_sub = d.elem(Some(c1_lb), "L");
    for (i, t) in ["Northern district", "Central district"]
        .into_iter()
        .enumerate()
    {
        let sli = d.elem(Some(c1_sub), "LI");
        let slb = d.elem(Some(sli), "LBody");
        d.text(slb, 0, 72.0, 460.0 - 16.0 * i as f32, 11.0, t);
    }
    let c2_li = d.elem(Some(l4), "LI");
    let c2_lb = d.elem(Some(c2_li), "LBody");
    d.text(c2_lb, 0, 320.0, 460.0, 11.0, "Southern district notes");
    let c3_li = d.elem(Some(l4), "LI");
    let c3_lb = d.elem(Some(c3_li), "LBody");
    d.text(c3_lb, 0, 320.0, 444.0, 11.0, "Eastern district notes");

    // 5. Multi-page list continuing at the top of page 2, plus a single LI wrapping from the
    //    bottom of column 1 to the top of column 2 across two MCIDs on page 2.
    let p2 = d.add_page();
    let l5 = d.elem(None, "L");
    d.set(
        l5,
        "A",
        dictionary! { "O" => "List", "ListNumbering" => "Decimal" },
    );
    for (page, y, lbl_t, body_t) in [
        (0, 120.0, "1.", "End of page one"),
        (0, 102.0, "2.", "Bottom of page one"),
        (p2, 140.0, "3.", "Bottom of column one"),
        (p2, 122.0, "4.", "Next item in column one"),
    ] {
        let li = d.elem(Some(l5), "LI");
        let lbl = d.elem(Some(li), "Lbl");
        d.text(lbl, page, 72.0, y, 11.0, lbl_t);
        let lb = d.elem(Some(li), "LBody");
        d.text(lb, page, 90.0, y, 11.0, body_t);
    }
    let wrap_li = d.elem(Some(l5), "LI");
    let wrap_lbl = d.elem(Some(wrap_li), "Lbl");
    d.text(wrap_lbl, p2, 72.0, 104.0, 11.0, "5.");
    let wrap_lb = d.elem(Some(wrap_li), "LBody");
    let wrap_p = d.elem(Some(wrap_lb), "P");
    d.text(wrap_p, p2, 90.0, 104.0, 11.0, "Starts at bottom of col 1");
    d.text(wrap_p, p2, 320.0, 720.0, 11.0, "continues at top of col 2");

    d.finish()
}

/// Side-by-side non-table blocks tagged out of visual left-to-right order:
/// 1. Page 1: four horizontal fee cards tagged 1 -> 4 -> 2 -> 3, and a three-part banner tagged
///    left -> right -> middle.
/// 2. Page 2 (`/Rotate 90`): three horizontal step blocks tagged 3 -> 1 -> 2 in visual space.
pub fn row_blocks() -> Vec<u8> {
    let mut d = Doc::new();
    let h1 = d.elem(None, "H1");
    d.text(h1, 0, 72.0, 750.0, 18.0, "Fee summary");

    // Four side-by-side cards tagged 1 -> 4 -> 2 -> 3.
    for (x, title, value) in [
        (50.0, "Monthly fee", "$5.99"),
        (430.0, "Cash reload", "$3.99"),
        (170.0, "Per purchase", "$0"),
        (300.0, "ATM fee", "$1.99"),
    ] {
        let sect = d.elem(None, "Sect");
        let p = d.elem(Some(sect), "P");
        d.text(p, 0, x, 690.0, 11.0, title);
        d.text(p, 0, x, 675.0, 11.0, value);
    }

    // Three-part form banner tagged left -> right -> center.
    for (x, label) in [
        (50.0, "Form 1040"),
        (480.0, "2026"),
        (210.0, "Individual Income Tax Return"),
    ] {
        let div = d.elem(None, "Div");
        let p = d.elem(Some(div), "P");
        d.text(p, 0, x, 610.0, 12.0, label);
    }

    // Page 2 (/Rotate 90): three visual left-to-right steps tagged 3 -> 1 -> 2.
    let p2 = d.add_page();
    turn(&mut d, p2);
    let h2 = d.elem(None, "H2");
    text_up(&mut d, h2, p2, 80, 100, "Workflow steps");
    for (y, label) in [(420, "3. Deploy"), (100, "1. Plan"), (260, "2. Build")] {
        let p = d.elem(None, "P");
        text_up(&mut d, p, p2, 160, y, label);
    }

    d.finish()
}

/// Valid look-alike layouts that must not trigger `reading-order/row-blocks`:
/// 1. Three side-by-side blocks in clean left-to-right order.
/// 2. Three side-by-side blocks in pure right-to-left monotonic order (zero rightward steps).
/// 3. Two-column rows wrapping downward.
/// 4. Right-hand infobox heading followed by a paragraph whose words live in adjacent `NonStruct`
///    children (same semantic `P` block).
/// 5. Left-column paragraph, tall right-hand sidebar overlapping both, then left-column paragraph 2
///    directly below paragraph 1.
pub fn row_blocks_controls() -> Vec<u8> {
    let mut d = Doc::new();
    let h1 = d.elem(None, "H1");
    d.text(h1, 0, 72.0, 750.0, 18.0, "Valid row layouts");

    // 1. Clean LTR row of three cards.
    for (x, label) in [
        (50.0, "First card"),
        (220.0, "Second card"),
        (390.0, "Third card"),
    ] {
        let p = d.elem(None, "P");
        d.text(p, 0, x, 700.0, 11.0, label);
    }

    // 2. Pure right-to-left monotonic order (no rightward step).
    for (x, label) in [
        (390.0, "Right item"),
        (220.0, "Middle item"),
        (50.0, "Left item"),
    ] {
        let p = d.elem(None, "P");
        d.text(p, 0, x, 660.0, 11.0, label);
    }

    // 3. Two-column rows wrapping to the next row.
    for (y, left, right) in [
        (610.0, "Row 1 left", "Row 1 right"),
        (580.0, "Row 2 left", "Row 2 right"),
    ] {
        let pl = d.elem(None, "P");
        d.text(pl, 0, 50.0, y, 11.0, left);
        let pr = d.elem(None, "P");
        d.text(pr, 0, 300.0, y, 11.0, right);
    }

    // 4. Right-hand infobox H2 followed by one P split into adjacent NonStruct word runs.
    let info = d.elem(None, "H2");
    d.text(info, 0, 380.0, 520.0, 12.0, "Profile box");
    let bio = d.elem(None, "P");
    let ns1 = d.elem(Some(bio), "NonStruct");
    d.text(ns1, 0, 50.0, 520.0, 11.0, "First part");
    let ns2 = d.elem(Some(bio), "NonStruct");
    d.text(ns2, 0, 160.0, 520.0, 11.0, "second part of same paragraph.");

    // 5. Left-column para 1 -> tall right sidebar -> left-column para 2 directly below para 1.
    let col1_a = d.elem(None, "P");
    d.text(col1_a, 0, 50.0, 450.0, 11.0, "Main column paragraph one.");
    let side = d.elem(None, "P");
    d.text(side, 0, 380.0, 450.0, 11.0, "Tall sidebar top line");
    d.text(side, 0, 380.0, 420.0, 11.0, "Tall sidebar bottom line");
    let col1_b = d.elem(None, "P");
    d.text(col1_b, 0, 50.0, 420.0, 11.0, "Main column paragraph two.");

    d.finish()
}

/// Two pages where stacked right-hand descriptions are tagged before their matching left-hand
/// labels:
/// 1. Page 1: four multi-line step descriptions tagged before split `"Step"` + `"1"`..`"4"` labels.
/// 2. Page 2: three single-line task descriptions tagged before numbered labels `"1."`..`"3."`.
pub fn paired_columns() -> Vec<u8> {
    let mut d = Doc::new();
    let h1 = d.elem(None, "H1");
    d.text(h1, 0, 72.0, 750.0, 18.0, "Implementation Roadmap");

    // Page 1: four descriptions tagged first, then split "Step" + "N" labels to their left.
    for (y1, line1, y2, line2) in [
        (680.0, "Plan the delivery of ", 666.0, "each workstream"),
        (
            638.0,
            "Develop an operational ",
            624.0,
            "plan for every unit",
        ),
        (596.0, "Estimate the annual ", 582.0, "budget and staffing"),
        (554.0, "Launch and monitor ", 540.0, "the full rollout"),
    ] {
        let p = d.elem(None, "P");
        d.text(p, 0, 260.0, y1, 11.0, line1);
        d.text(p, 0, 260.0, y2, 11.0, line2);
    }
    for (y, num) in [(680.0, "1"), (638.0, "2"), (596.0, "3"), (554.0, "4")] {
        let s = d.elem(None, "P");
        d.text(s, 0, 200.0, y, 11.0, "Step");
        let n = d.elem(None, "P");
        d.text(n, 0, 232.0, y, 11.0, num);
    }

    // Page 2: three single-line descriptions tagged before "1.".."3." labels.
    let p2 = d.add_page();
    let h2 = d.elem(None, "H2");
    d.text(h2, p2, 72.0, 750.0, 15.0, "Review Checklist");
    for (y, desc) in [
        (690.0, "Verify input sources and version numbers"),
        (666.0, "Confirm compliance with published standards"),
        (642.0, "Archive signed approval records"),
    ] {
        let p = d.elem(None, "P");
        d.text(p, p2, 150.0, y, 11.0, desc);
    }
    for (y, num) in [(690.0, "1."), (666.0, "2."), (642.0, "3.")] {
        let p = d.elem(None, "P");
        d.text(p, p2, 120.0, y, 11.0, num);
    }

    d.finish()
}

/// Valid look-alike layouts that must not trigger `reading-order/paired-columns`:
/// 1. Page 1: properly interleaved `Step N` followed immediately by its description.
/// 2. Page 2: standard two-column LTR layout (left column tagged before right column).
/// 3. Page 3: wide-gutter multi-line margin notes tagged after a main prose column, plus a
///    two-row pair below the three-row threshold.
pub fn paired_columns_controls() -> Vec<u8> {
    let mut d = Doc::new();
    let h1 = d.elem(None, "H1");
    d.text(h1, 0, 72.0, 750.0, 18.0, "Valid Paired Layouts");

    // 1. Interleaved label then description.
    for (y, num, desc) in [
        (690.0, "Step 1", "Identify key objectives and owners"),
        (664.0, "Step 2", "Define measurable quarterly targets"),
        (638.0, "Step 3", "Review progress with stakeholders"),
    ] {
        let l = d.elem(None, "P");
        d.text(l, 0, 120.0, y, 11.0, num);
        let r = d.elem(None, "P");
        d.text(r, 0, 175.0, y, 11.0, desc);
    }

    // 2. Standard two-column layout: left column read before right column.
    let p2 = d.add_page();
    let h2 = d.elem(None, "H2");
    d.text(h2, p2, 72.0, 750.0, 15.0, "Two Columns");
    for (y, text) in [
        (690.0, "Left column paragraph one with details."),
        (664.0, "Left column paragraph two with details."),
        (638.0, "Left column paragraph three with details."),
    ] {
        let p = d.elem(None, "P");
        d.text(p, p2, 72.0, y, 11.0, text);
    }
    for (y, text) in [
        (690.0, "Right column paragraph one with details."),
        (664.0, "Right column paragraph two with details."),
        (638.0, "Right column paragraph three with details."),
    ] {
        let p = d.elem(None, "P");
        d.text(p, p2, 320.0, y, 11.0, text);
    }

    // 3. Wide-gutter left margin notes tagged after main body prose, and a two-row pair.
    let p3 = d.add_page();
    let h3 = d.elem(None, "H2");
    d.text(h3, p3, 72.0, 750.0, 15.0, "Margin Notes and Two Rows");
    for (y1, y2, body) in [
        (
            690.0,
            676.0,
            "Main prose paragraph one covering policy scope",
        ),
        (
            640.0,
            626.0,
            "Main prose paragraph two covering field guidance",
        ),
        (
            590.0,
            576.0,
            "Main prose paragraph three covering audit timing",
        ),
    ] {
        let p = d.elem(None, "P");
        d.text(p, p3, 240.0, y1, 11.0, body);
        d.text(
            p,
            p3,
            240.0,
            y2,
            11.0,
            "and continuing onto a second full line.",
        );
    }
    for (y1, y2, note) in [
        (690.0, 676.0, "Margin note"),
        (640.0, 626.0, "Second note"),
        (590.0, 576.0, "Third note"),
    ] {
        let p = d.elem(None, "P");
        d.text(p, p3, 40.0, y1, 10.0, note);
        d.text(p, p3, 40.0, y2, 10.0, "with two lines");
    }

    for (y, desc) in [
        (500.0, "Two-row item one description"),
        (476.0, "Two-row item two description"),
    ] {
        let p = d.elem(None, "P");
        d.text(p, p3, 180.0, y, 11.0, desc);
    }
    for (y, lbl) in [(500.0, "A."), (476.0, "B.")] {
        let p = d.elem(None, "P");
        d.text(p, p3, 150.0, y, 11.0, lbl);
    }

    d.finish()
}

/// Two pages where a stacked narrow sidebar box interrupts a single horizontal line in tag order:
/// 1. Page 1: left-margin instruction box read between a form line's description and line number.
/// 2. Page 2: right-margin note box read between a line label and its amount on the same line.
pub fn line_interrupted() -> Vec<u8> {
    let mut d = Doc::new();
    let h1 = d.elem(None, "H1");
    d.text(h1, 0, 72.0, 750.0, 18.0, "Annual Deduction Worksheet");

    // Page 1: left-margin box interrupts line 9 ("Standard deduction..." -> sidebar -> "9").
    let line_left = d.elem(None, "P");
    d.text(
        line_left,
        0,
        155.0,
        500.0,
        10.0,
        "Standard deduction or itemized deductions",
    );

    for (y, text) in [
        (560.0, "Deduction guide:"),
        (544.0, "Single: $12,000"),
        (528.0, "Joint: $24,000"),
        (512.0, "Head: $18,000"),
        (496.0, "See notes."),
    ] {
        let p = d.elem(None, "P");
        d.text(p, 0, 32.0, y, 8.0, text);
    }

    let line_right = d.elem(None, "P");
    d.text(line_right, 0, 405.0, 500.0, 10.0, "Line 9");

    // Page 2: right-margin box interrupts a line ("Total credits..." -> right sidebar -> "Line 18").
    let p2 = d.add_page();
    let h2 = d.elem(None, "H2");
    d.text(h2, p2, 72.0, 750.0, 15.0, "Credits Summary");

    let left2 = d.elem(None, "P");
    d.text(
        left2,
        p2,
        72.0,
        520.0,
        10.0,
        "Earned income credit subtotal",
    );

    for (y, text) in [
        (565.0, "Credit notes:"),
        (549.0, "Attach Schedule E."),
        (533.0, "Check eligibility."),
        (517.0, "Keep worksheet."),
    ] {
        let p = d.elem(None, "P");
        d.text(p, p2, 460.0, y, 8.0, text);
    }

    let right2 = d.elem(None, "P");
    d.text(right2, p2, 260.0, 520.0, 10.0, "Line 18");

    d.finish()
}

/// Valid look-alike layouts that must not trigger `reading-order/line-interrupted`:
/// 1. Page 1: left-margin sidebar placed cleanly BEFORE the entire line (not splitting it).
/// 2. Page 2: two-column text where column 1 ends at the same y-coordinate as column 2's bottom
///    line (intervening column 2 paragraphs sit directly above column 2's bottom line, not outside).
/// 3. Page 3: diagram-like scattered nodes jumping upwards between two short labels on the same y.
pub fn line_interrupted_controls() -> Vec<u8> {
    let mut d = Doc::new();
    let h1 = d.elem(None, "H1");
    d.text(h1, 0, 72.0, 750.0, 18.0, "Clean Sidebar Ordering");

    // 1. Sidebar read cleanly before the line.
    for (y, text) in [
        (560.0, "Deduction guide:"),
        (544.0, "Single: $12,000"),
        (528.0, "Joint: $24,000"),
    ] {
        let p = d.elem(None, "P");
        d.text(p, 0, 32.0, y, 8.0, text);
    }
    let l1 = d.elem(None, "P");
    d.text(
        l1,
        0,
        120.0,
        528.0,
        10.0,
        "Standard deduction or itemized deductions",
    );
    let r1 = d.elem(None, "P");
    d.text(r1, 0, 355.0, 528.0, 10.0, "Line 9");

    // 2. Normal two-column flow ending at the same baseline.
    let p2 = d.add_page();
    let h2 = d.elem(None, "H2");
    d.text(h2, p2, 72.0, 750.0, 15.0, "Two Columns");
    for (y, text) in [
        (680.0, "Column one line one."),
        (660.0, "Column one line two."),
        (640.0, "Column one bottom line."),
    ] {
        let p = d.elem(None, "P");
        d.text(p, p2, 72.0, y, 10.0, text);
    }
    for (y, text) in [
        (680.0, "Column two line one."),
        (660.0, "Column two line two."),
        (640.0, "Column two bottom line."),
    ] {
        let p = d.elem(None, "P");
        d.text(p, p2, 230.0, y, 10.0, text);
    }

    // 3. Diagram-style scattered labels with wide gaps between two short same-y edge labels.
    let p3 = d.add_page();
    let h3 = d.elem(None, "H2");
    d.text(h3, p3, 72.0, 750.0, 15.0, "Diagram Edges");
    let e1 = d.elem(None, "P");
    d.text(e1, p3, 120.0, 420.0, 9.0, "edge A");
    for (x, y, lbl) in [
        (300.0, 540.0, "Node top box"),
        (300.0, 440.0, "Node middle box"),
        (300.0, 340.0, "Node lower box"),
    ] {
        let p = d.elem(None, "P");
        d.text(p, p3, x, y, 9.0, lbl);
    }
    let e2 = d.elem(None, "P");
    d.text(e2, p3, 175.0, 420.0, 9.0, "edge B");

    d.finish()
}

/// A substantial `Figure` visually sitting between two headings in the same column, yet tagged
/// at the end of the page after the later heading and its body paragraph.
pub fn figure_section() -> Vec<u8> {
    let mut d = Doc::new();
    let h1 = d.elem(None, "H1");
    d.text(h1, 0, 72.0, 680.0, 16.0, "Open Network Ports");
    let note = d.elem(None, "P");
    d.text(
        note,
        0,
        72.0,
        450.0,
        11.0,
        "Port assignments may be customized per deployment.",
    );
    let h2 = d.elem(None, "H2");
    d.text(h2, 0, 72.0, 400.0, 14.0, "Configuring Repository");
    let body = d.elem(None, "P");
    d.text(
        body,
        0,
        72.0,
        372.0,
        11.0,
        "The target repository contains the application and test sources.",
    );
    // Tagged after H2 + its body, but visually sits at y=480..640 between H1 and H2.
    let fig = d.elem(None, "Figure");
    d.set(fig, "Alt", pdf_str("Network ports diagram"));
    d.set(
        fig,
        "A",
        dictionary! { "O" => "Layout", "BBox" => vec![72.into(), 480.into(), 520.into(), 640.into()] },
    );
    let m = d.mcid(fig, 0);
    d.draw(
        0,
        &format!("/Figure <</MCID {m}>> BDC q 0.2 0.2 0.2 RG 1 w 72 480 448 160 re S Q EMC"),
    );
    d.finish()
}

/// Valid figure placements that must not trigger `reading-order/figure-section`:
/// 1. Figure tagged cleanly between the two headings where it appears.
/// 2. Top-of-page float visually above the first heading, tagged after its paragraph.
/// 3. Side-column figure horizontally disjoint from the left-column headings.
pub fn figure_section_controls() -> Vec<u8> {
    let mut d = Doc::new();

    // 1. Figure tagged in visual order between H1 and H2.
    let h1 = d.elem(None, "H1");
    d.text(h1, 0, 72.0, 680.0, 16.0, "Network Overview");
    let fig1 = d.elem(None, "Figure");
    d.set(fig1, "Alt", pdf_str("In-order network diagram"));
    d.set(
        fig1,
        "A",
        dictionary! { "O" => "Layout", "BBox" => vec![72.into(), 500.into(), 500.into(), 640.into()] },
    );
    let m1 = d.mcid(fig1, 0);
    d.draw(
        0,
        &format!("/Figure <</MCID {m1}>> BDC q 0.2 0.2 0.2 RG 1 w 72 500 428 140 re S Q EMC"),
    );
    let h2 = d.elem(None, "H2");
    d.text(h2, 0, 72.0, 440.0, 14.0, "Next Section");
    let p1 = d.elem(None, "P");
    d.text(p1, 0, 72.0, 412.0, 11.0, "Body text of the next section.");

    // 2. Top-of-page float visually above the first heading on page 2.
    let pg2 = d.add_page();
    let h2a = d.elem(None, "H2");
    d.text(h2a, pg2, 72.0, 500.0, 14.0, "Floating Figure Section");
    let p2 = d.elem(None, "P");
    d.text(
        p2,
        pg2,
        72.0,
        472.0,
        11.0,
        "As shown in the top-of-page figure, the layout floats above.",
    );
    let fig2 = d.elem(None, "Figure");
    d.set(fig2, "Alt", pdf_str("Top float diagram"));
    d.set(
        fig2,
        "A",
        dictionary! { "O" => "Layout", "BBox" => vec![72.into(), 560.into(), 500.into(), 700.into()] },
    );
    let m2 = d.mcid(fig2, pg2);
    d.draw(
        pg2,
        &format!("/Figure <</MCID {m2}>> BDC q 0.2 0.2 0.2 RG 1 w 72 560 428 140 re S Q EMC"),
    );

    // 3. Side-column figure horizontally disjoint from left-column headings on page 3.
    let pg3 = d.add_page();
    let h3a = d.elem(None, "H2");
    d.text(h3a, pg3, 72.0, 680.0, 14.0, "Left Column One");
    let h3b = d.elem(None, "H2");
    d.text(h3b, pg3, 72.0, 420.0, 14.0, "Left Column Two");
    let p3 = d.elem(None, "P");
    d.text(p3, pg3, 72.0, 392.0, 11.0, "Body text in the left column.");
    let fig3 = d.elem(None, "Figure");
    d.set(fig3, "Alt", pdf_str("Right sidebar diagram"));
    d.set(
        fig3,
        "A",
        dictionary! { "O" => "Layout", "BBox" => vec![360.into(), 480.into(), 540.into(), 620.into()] },
    );
    let m3 = d.mcid(fig3, pg3);
    d.draw(
        pg3,
        &format!("/Figure <</MCID {m3}>> BDC q 0.2 0.2 0.2 RG 1 w 360 480 180 140 re S Q EMC"),
    );

    d.finish()
}

/// A compact title-block `Part` container where six small uppercase field labels stacked across
/// six distinct rows are all tagged before any of their larger values directly below them.
pub fn labels_before_values() -> Vec<u8> {
    let mut d = Doc::new();
    let h1 = d.elem(None, "H1");
    d.text(h1, 0, 72.0, 720.0, 18.0, "Architectural Drawing Sheet");
    let block = d.elem(None, "Part");
    let rows = [
        (540.0, "CLIENT", "North Plaza Trust"),
        (500.0, "PROJECT", "Riverfront Annex"),
        (460.0, "DETAIL", "Ground Floor Plan"),
        (420.0, "SCALE", "1:200 at A1"),
        (380.0, "DATE", "Jan 2026"),
        (340.0, "JOB NO.", "PRJ-4102"),
    ];
    for &(y, label, _) in &rows {
        d.text(block, 0, 72.0, y, 6.0, label);
    }
    for &(y, _, value) in &rows {
        d.text(block, 0, 72.0, y - 16.0, 11.0, value);
    }
    d.finish()
}

/// Valid look-alike field blocks that must not trigger `reading-order/labels-before-values`:
/// 1. Properly interleaved label-then-value pairs inside a `Part`.
/// 2. A single-row horizontal header strip (`< 4` distinct vertical rows).
/// 3. Equal-sized labels and values (`v.fs < 1.2 * l.fs`) and lowercase notes before body text.
pub fn labels_before_values_controls() -> Vec<u8> {
    let mut d = Doc::new();
    let h1 = d.elem(None, "H1");
    d.text(h1, 0, 72.0, 720.0, 18.0, "Drawing Metadata Controls");

    // 1. Interleaved label + value pairs in reading order.
    let interleaved = d.elem(None, "Part");
    let rows = [
        (540.0, "CLIENT", "North Plaza Trust"),
        (500.0, "PROJECT", "Riverfront Annex"),
        (460.0, "DETAIL", "Ground Floor Plan"),
        (420.0, "SCALE", "1:200 at A1"),
        (380.0, "DATE", "Jan 2026"),
        (340.0, "JOB NO.", "PRJ-4102"),
    ];
    for &(y, label, value) in &rows {
        d.text(interleaved, 0, 72.0, y, 6.0, label);
        d.text(interleaved, 0, 72.0, y - 16.0, 11.0, value);
    }

    // 2. Single horizontal row of 6 labels above 6 values (< 4 distinct rows) on page 2.
    let pg2 = d.add_page();
    let h2 = d.elem(None, "H2");
    d.text(h2, pg2, 72.0, 720.0, 16.0, "Single Row Strip");
    let strip = d.elem(None, "Part");
    let cols = [
        (72.0, "CODE", "A1"),
        (118.0, "ZONE", "North"),
        (166.0, "FLOOR", "02"),
        (212.0, "UNIT", "14B"),
        (256.0, "REV", "R3"),
        (298.0, "STATUS", "Open"),
    ];
    for &(x, label, _) in &cols {
        d.text(strip, pg2, x, 650.0, 6.0, label);
    }
    for &(x, _, value) in &cols {
        d.text(strip, pg2, x, 634.0, 11.0, value);
    }

    // 3. Same font size for labels and values (no 1.2x step) on page 3.
    let pg3 = d.add_page();
    let h3 = d.elem(None, "H2");
    d.text(h3, pg3, 72.0, 720.0, 16.0, "Uniform Size Block");
    let same_size = d.elem(None, "Part");
    for &(y, label, _) in &rows {
        d.text(same_size, pg3, 72.0, y, 8.0, label);
    }
    for &(y, _, value) in &rows {
        d.text(same_size, pg3, 72.0, y - 14.0, 8.5, value);
    }

    d.finish()
}
