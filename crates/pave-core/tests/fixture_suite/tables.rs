// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

//! Tables that are tagged as paragraphs, and numbers beside each other that are no table.
use super::builder::{pdf_str, rect, text_string, Doc};
use super::text_contrast::named_font;
use lopdf::{dictionary, ObjectId};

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

/// Two data tables wrapped inside `Figure` elements instead of tagged as `Table`: a ruled 4x4 text
/// matrix on page 1, and a horizontally-ruled numeric budget table on page 2.
pub fn in_figure() -> Vec<u8> {
    let mut d = Doc::new();
    let h1 = d.elem(None, "H1");
    d.text(h1, 0, 72.0, 740.0, 18.0, "Network Ports");

    let fig1 = d.elem(None, "Figure");
    let mcid1 = d.mcid(fig1, 0);
    let mut ops = format!("/Figure <</MCID {mcid1}>> BDC q 0.7 w 0 0 0 RG ");
    let xs = [50.0_f32, 170.0, 290.0, 410.0, 530.0];
    let ys = [680.0_f32, 650.0, 620.0, 590.0, 560.0];
    for &y in &ys {
        ops.push_str(&format!("50 {y} m 530 {y} l S "));
    }
    for &x in &xs {
        ops.push_str(&format!("{x} 560 m {x} 680 l S "));
    }
    let grid = [
        ["Service", "Source", "Target", "Protocol"],
        ["Registry", "Engine", "Server", "HTTPS"],
        ["Audit Logs", "Collector", "Archive", "HTTPS"],
        ["Admin Portal", "Browser", "Gateway", "LDAPS"],
    ];
    for (r, cells) in grid.iter().enumerate() {
        let y = ys[r] - 19.0;
        for (c, cell) in cells.iter().enumerate() {
            let x = xs[c] + 8.0;
            ops.push_str(&format!("BT /F1 10 Tf {x} {y} Td {} Tj ET ", pdf_str(cell)));
        }
    }
    ops.push_str("Q EMC");
    d.draw(0, &ops);

    let p2 = d.add_page();
    let h2 = d.elem(None, "H1");
    d.text(h2, p2, 72.0, 740.0, 18.0, "Street Tree Budget");

    let fig2 = d.elem(None, "Figure");
    let mcid2 = d.mcid(fig2, p2);
    let mut ops2 = format!("/Figure <</MCID {mcid2}>> BDC q 0.7 w 0 0 0 RG ");
    for y in [688.0_f32, 662.0, 574.0] {
        ops2.push_str(&format!("66 {y} m 460 {y} l S "));
    }
    let cols = [72.0_f32, 220.0, 300.0, 380.0];
    for (r, texts) in TREES.iter().enumerate() {
        let y = 670.0 - 22.0 * r as f32;
        for (c, text) in texts.iter().enumerate() {
            let x = cols[c];
            ops2.push_str(&format!("BT /F1 10 Tf {x} {y} Td {} Tj ET ", pdf_str(text)));
        }
    }
    ops2.push_str("Q EMC");
    d.draw(p2, &ops2);

    d.finish()
}

/// Valid look-alikes wrapped inside `Figure` elements that must not trigger `table-tagging`:
/// a disconnected three-panel mapping diagram with empty gutters, a bar chart with a small
/// embedded data table at the bottom, a calendar grid, and a diagram with diagonal arrows.
pub fn in_figure_controls() -> Vec<u8> {
    let mut d = Doc::new();

    // Page 1: disconnected 3-panel diagram with empty white gutters between panels.
    let h1 = d.elem(None, "H1");
    d.text(h1, 0, 72.0, 740.0, 18.0, "Architecture Mapping");
    let fig1 = d.elem(None, "Figure");
    let mcid1 = d.mcid(fig1, 0);
    let mut ops1 = format!("/Figure <</MCID {mcid1}>> BDC q 0.7 w 0 0 0 RG ");
    let panels = [(50.0_f32, 180.0_f32), (220.0, 350.0), (390.0, 520.0)];
    let ys = [680.0_f32, 650.0, 620.0, 590.0, 560.0];
    for &(l, r) in &panels {
        ops1.push_str(&format!("{l} 560 m {l} 680 l S {r} 560 m {r} 680 l S "));
    }
    for &y in &ys {
        ops1.push_str(&format!("50 {y} m 520 {y} l S "));
    }
    let labels = [
        ["Input Layer", "Processing", "Output"],
        ["Assurance", "Assurance", "Verified"],
        ["Credentials", "Credentials", "Login"],
        ["Enrolment", "Enrolment", "Registry"],
    ];
    for (r, row_labels) in labels.iter().enumerate() {
        let y = ys[r] - 19.0;
        for (c, label) in row_labels.iter().enumerate() {
            let x = panels[c].0 + 10.0;
            ops1.push_str(&format!(
                "BT /F1 10 Tf {x} {y} Td {} Tj ET ",
                pdf_str(label)
            ));
        }
    }
    ops1.push_str("Q EMC");
    d.draw(0, &ops1);

    // Page 2: tall bar chart occupying upper 70% of Figure with a small data table at the bottom.
    let p2 = d.add_page();
    let h2 = d.elem(None, "H1");
    d.text(h2, p2, 72.0, 740.0, 18.0, "Sector Growth Chart");
    let fig2 = d.elem(None, "Figure");
    let mcid2 = d.mcid(fig2, p2);
    let mut ops2 = format!("/Figure <</MCID {mcid2}>> BDC q 0.7 w 0 0 0 RG ");
    // Chart axes and tall vertical bars (y = 480..700).
    ops2.push_str("120 480 m 120 700 l S 120 480 m 460 480 l S ");
    for (i, bh) in [180.0_f32, 120.0, 160.0].iter().enumerate() {
        let bx = 180.0 + 90.0 * i as f32;
        ops2.push_str(&format!("{bx} 480 28 {bh} re S "));
    }
    // Small embedded table below chart (y = 400..472).
    for y in [472.0_f32, 454.0, 436.0, 418.0, 400.0] {
        ops2.push_str(&format!("120 {y} m 460 {y} l S "));
    }
    for x in [120.0_f32, 220.0, 300.0, 380.0, 460.0] {
        ops2.push_str(&format!("{x} 400 m {x} 472 l S "));
    }
    let chart_rows = [
        ["Sector", "2024", "2025", "2026"],
        ["Grain", "7.6", "3.6", "4.2"],
        ["Dairy", "2.5", "2.2", "2.3"],
        ["Timber", "1.0", "0.8", "0.9"],
    ];
    let cxs = [126.0_f32, 232.0, 312.0, 392.0];
    for (r, crow) in chart_rows.iter().enumerate() {
        let y = 459.0 - 18.0 * r as f32;
        for (c, val) in crow.iter().enumerate() {
            ops2.push_str(&format!(
                "BT /F1 9 Tf {} {y} Td {} Tj ET ",
                cxs[c],
                pdf_str(val)
            ));
        }
    }
    ops2.push_str("Q EMC");
    d.draw(p2, &ops2);

    // Page 3: calendar grid (day abbreviations + 1..28 counting numbers).
    let p3 = d.add_page();
    let h3 = d.elem(None, "H1");
    d.text(h3, p3, 72.0, 740.0, 18.0, "Monthly Schedule");
    let fig3 = d.elem(None, "Figure");
    let mcid3 = d.mcid(fig3, p3);
    let mut ops3 = format!("/Figure <</MCID {mcid3}>> BDC q 0.7 w 0 0 0 RG ");
    let cal_xs = [60.0_f32, 120.0, 180.0, 240.0, 300.0, 360.0, 420.0, 480.0];
    let cal_ys = [680.0_f32, 650.0, 620.0, 590.0, 560.0, 530.0];
    for &y in &cal_ys {
        ops3.push_str(&format!("60 {y} m 480 {y} l S "));
    }
    for &x in &cal_xs {
        ops3.push_str(&format!("{x} 530 m {x} 680 l S "));
    }
    for (c, day) in ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"]
        .iter()
        .enumerate()
    {
        ops3.push_str(&format!(
            "BT /F1 10 Tf {} 661 Td {} Tj ET ",
            cal_xs[c] + 12.0,
            pdf_str(day)
        ));
    }
    for r in 0..4 {
        let y = cal_ys[r + 1] - 19.0;
        for (c, &x) in cal_xs.iter().enumerate().take(7) {
            let num = (r * 7 + c + 1).to_string();
            ops3.push_str(&format!(
                "BT /F1 10 Tf {} {y} Td {} Tj ET ",
                x + 18.0,
                pdf_str(&num)
            ));
        }
    }
    ops3.push_str("Q EMC");
    d.draw(p3, &ops3);

    // Page 4: grid-like diagram with diagonal connecting lines.
    let p4 = d.add_page();
    let h4 = d.elem(None, "H1");
    d.text(h4, p4, 72.0, 740.0, 18.0, "Flow Diagram");
    let fig4 = d.elem(None, "Figure");
    let mcid4 = d.mcid(fig4, p4);
    let mut ops4 = format!("/Figure <</MCID {mcid4}>> BDC q 0.7 w 0 0 0 RG ");
    let dxs = [50.0_f32, 170.0, 290.0, 410.0, 530.0];
    let dys = [680.0_f32, 650.0, 620.0, 590.0, 560.0];
    for &y in &dys {
        ops4.push_str(&format!("50 {y} m 530 {y} l S "));
    }
    for &x in &dxs {
        ops4.push_str(&format!("{x} 560 m {x} 680 l S "));
    }
    ops4.push_str("170 650 m 290 590 l S 290 620 m 410 560 l S ");
    for (r, cells) in [
        ["Step One", "Route A", "Check", "Done"],
        ["Step Two", "Route B", "Verify", "Pass"],
        ["Step Three", "Route C", "Store", "Ready"],
        ["Step Four", "Route D", "Audit", "Closed"],
    ]
    .iter()
    .enumerate()
    {
        let y = dys[r] - 19.0;
        for (c, cell) in cells.iter().enumerate() {
            ops4.push_str(&format!(
                "BT /F1 10 Tf {} {y} Td {} Tj ET ",
                dxs[c] + 8.0,
                pdf_str(cell)
            ));
        }
    }
    ops4.push_str("Q EMC");
    d.draw(p4, &ops4);

    d.finish()
}

/// Adds a tagged text or button widget on `page` at `bounds`.
fn form_widget(
    d: &mut Doc,
    page: usize,
    parent: Option<ObjectId>,
    ft: &str,
    name: &str,
    bounds: [f32; 4],
) {
    let form = d.elem(parent, "Form");
    let widget = dictionary! {
        "Subtype" => "Widget",
        "FT" => ft,
        "T" => text_string(name),
        "TU" => text_string(name),
        "Rect" => rect(bounds),
        "F" => 4,
    };
    let id = d.annot(page, widget, Some(form));
    d.fields.push(id.into());
}

/// Two untagged fillable form-grid tables that must trigger `table-tagging/paragraphs`:
/// page 1 pairs a left column of row labels with two aligned columns of text fields and repeated
/// sub-labels under bold column headers; page 2 has three aligned columns of text fields under
/// bold column headers.
pub fn form_grid() -> Vec<u8> {
    let mut d = Doc::new();
    let bold = named_font(&mut d, "PaveBox-Bold", 700);
    d.add_font(0, "B", bold);

    // Page 1: left row-label column + 2 aligned columns of stacked address fields.
    let h1 = d.elem(None, "H1");
    d.text_in(
        h1,
        0,
        "B",
        72.0,
        740.0,
        14.0,
        &pdf_str("Dependent Addresses"),
    );
    let hdr = d.elem(None, "P");
    for (x, label) in [
        (72.0_f32, "Child(ren)"),
        (170.0, "Address(es)"),
        (360.0, "Prior Address"),
    ] {
        d.text_in(hdr, 0, "B", x, 660.0, 11.0, &pdf_str(label));
    }
    for (i, label) in ["Child A.", "Child B.", "Child C."].iter().enumerate() {
        let y_top = 620.0 - 60.0 * i as f32;
        let y_bot = y_top - 28.0;
        let row_lbl = d.elem(None, "P");
        d.text_in(row_lbl, 0, "B", 72.0, y_top + 4.0, 11.0, &pdf_str(label));
        for (c, x0) in [155.0_f32, 355.0].iter().enumerate() {
            form_widget(
                &mut d,
                0,
                None,
                "Tx",
                &format!("c{i}_{c}_street"),
                [*x0, y_top, *x0 + 180.0, y_top + 18.0],
            );
            let sub1 = d.elem(None, "P");
            d.text_in(
                sub1,
                0,
                "F1",
                *x0 + 40.0,
                y_top - 10.0,
                8.0,
                &pdf_str("Street Address"),
            );
            form_widget(
                &mut d,
                0,
                None,
                "Tx",
                &format!("c{i}_{c}_city"),
                [*x0, y_bot, *x0 + 180.0, y_bot + 18.0],
            );
            let sub2 = d.elem(None, "P");
            d.text_in(
                sub2,
                0,
                "F1",
                *x0 + 30.0,
                y_bot - 10.0,
                8.0,
                &pdf_str("City, State, Zip Code"),
            );
        }
    }

    // Page 2: 3 aligned columns of text fields directly under 3 bold column headers.
    let p2 = d.add_page();
    d.add_font(p2, "B", bold);
    let h2 = d.elem(None, "H1");
    d.text_in(
        h2,
        p2,
        "B",
        72.0,
        740.0,
        14.0,
        &pdf_str("Household Members"),
    );
    let hdr2 = d.elem(None, "P");
    for (x, label) in [
        (72.0_f32, "Full Name"),
        (232.0, "Relationship"),
        (392.0, "Birth Date"),
    ] {
        d.text_in(hdr2, p2, "B", x, 660.0, 11.0, &pdf_str(label));
    }
    for r in 0..3 {
        let y = 625.0 - 30.0 * r as f32;
        for (c, x0) in [72.0_f32, 232.0, 392.0].iter().enumerate() {
            form_widget(
                &mut d,
                p2,
                None,
                "Tx",
                &format!("member_{r}_{c}"),
                [*x0, y, *x0 + 140.0, y + 18.0],
            );
        }
    }

    d.finish()
}

/// Valid form layouts that must not trigger `table-tagging/paragraphs`:
/// page 1 is a two-column key-value form with distinct labels per row; page 2 is a three-column
/// form grid properly tagged as a `Table`; page 3 has a three-column checkbox grid and a two-row
/// field grid.
pub fn form_grid_controls() -> Vec<u8> {
    let mut d = Doc::new();
    let bold = named_font(&mut d, "PaveBox-Bold", 700);
    d.add_font(0, "B", bold);

    // Page 1: two-column key-value form (distinct per-row field labels inside the columns).
    let h1 = d.elem(None, "H1");
    d.text_in(h1, 0, "B", 72.0, 740.0, 14.0, &pdf_str("Applicant Details"));
    let hdr = d.elem(None, "P");
    for (x, label) in [
        (72.0_f32, "Section"),
        (170.0, "Primary Info"),
        (360.0, "Secondary Info"),
    ] {
        d.text_in(hdr, 0, "B", x, 660.0, 11.0, &pdf_str(label));
    }
    let kv_rows = [
        ("Identity", "First Name", "Last Name"),
        ("Location", "Street", "Apartment"),
        ("Contact", "Telephone", "Email Address"),
    ];
    for (i, (sec, left_lbl, right_lbl)) in kv_rows.iter().enumerate() {
        let y = 620.0 - 45.0 * i as f32;
        let rl = d.elem(None, "P");
        d.text_in(rl, 0, "B", 72.0, y + 4.0, 11.0, &pdf_str(sec));
        for (c, (x0, lbl)) in [(155.0_f32, *left_lbl), (355.0, *right_lbl)]
            .iter()
            .enumerate()
        {
            form_widget(
                &mut d,
                0,
                None,
                "Tx",
                &format!("kv_{i}_{c}"),
                [*x0, y, *x0 + 180.0, y + 18.0],
            );
            let p = d.elem(None, "P");
            d.text_in(p, 0, "F1", *x0 + 10.0, y - 10.0, 8.0, &pdf_str(lbl));
        }
    }

    // Page 2: 3-column form grid properly tagged as a Table.
    let p2 = d.add_page();
    d.add_font(p2, "B", bold);
    let h2 = d.elem(None, "H1");
    d.text_in(h2, p2, "B", 72.0, 740.0, 14.0, &pdf_str("Tagged Grid"));
    let table = d.elem(None, "Table");
    let tr0 = d.elem(Some(table), "TR");
    for (x, label) in [
        (72.0_f32, "Full Name"),
        (232.0, "Relationship"),
        (392.0, "Birth Date"),
    ] {
        let th = d.elem(Some(tr0), "TH");
        d.set(th, "A", dictionary! { "O" => "Table", "Scope" => "Column" });
        d.text_in(th, p2, "B", x, 660.0, 11.0, &pdf_str(label));
    }
    for r in 0..3 {
        let y = 625.0 - 30.0 * r as f32;
        let tr = d.elem(Some(table), "TR");
        for (c, x0) in [72.0_f32, 232.0, 392.0].iter().enumerate() {
            let td = d.elem(Some(tr), "TD");
            form_widget(
                &mut d,
                p2,
                Some(td),
                "Tx",
                &format!("tagged_{r}_{c}"),
                [*x0, y, *x0 + 140.0, y + 18.0],
            );
        }
    }

    // Page 3: 3-column checkbox grid (Btn) and 2-row text grid (< 3 rows).
    let p3 = d.add_page();
    d.add_font(p3, "B", bold);
    let h3 = d.elem(None, "H1");
    d.text_in(h3, p3, "B", 72.0, 740.0, 14.0, &pdf_str("Short Controls"));
    let hdr3 = d.elem(None, "P");
    for (x, label) in [
        (72.0_f32, "Option A"),
        (232.0, "Option B"),
        (392.0, "Option C"),
    ] {
        d.text_in(hdr3, p3, "B", x, 660.0, 11.0, &pdf_str(label));
    }
    for r in 0..3 {
        let y = 625.0 - 30.0 * r as f32;
        for (c, x0) in [72.0_f32, 232.0, 392.0].iter().enumerate() {
            form_widget(
                &mut d,
                p3,
                None,
                "Btn",
                &format!("chk_{r}_{c}"),
                [*x0, y, *x0 + 14.0, y + 14.0],
            );
        }
    }
    let hdr4 = d.elem(None, "P");
    for (x, label) in [(72.0_f32, "First"), (232.0, "Second"), (392.0, "Third")] {
        d.text_in(hdr4, p3, "B", x, 460.0, 11.0, &pdf_str(label));
    }
    for r in 0..2 {
        let y = 425.0 - 30.0 * r as f32;
        for (c, x0) in [72.0_f32, 232.0, 392.0].iter().enumerate() {
            form_widget(
                &mut d,
                p3,
                None,
                "Tx",
                &format!("short_{r}_{c}"),
                [*x0, y, *x0 + 140.0, y + 18.0],
            );
        }
    }

    d.finish()
}
