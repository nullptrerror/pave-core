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

/// Six pages whose running header names the page number and shifts slightly in position from page
/// to page, alternating left-hand and right-hand layouts.
pub fn running_headers_shifted() -> Vec<u8> {
    let mut d = basic();
    let shifts = [
        (72.0, 742.0),
        (72.0, 736.0),
        (80.0, 730.0),
        (82.0, 724.0),
        (64.0, 750.0),
        (78.0, 746.0),
    ];
    for (page, (city, (x, y))) in CITIES[..6].iter().zip(shifts).enumerate() {
        if page > 0 {
            d.add_page();
        }
        let header = d.elem(None, "P");
        let num = page + 1;
        let text = if num % 2 == 1 {
            format!("May 2026 Monthly Newsletter Page {num}.")
        } else {
            format!("Page {num}. Monthly Newsletter May 2026")
        };
        d.text(header, page, x, y, 11.0, &text);
        let body = d.elem(None, "P");
        let prose = format!("The branch in {city} published its annual summary for members.");
        d.text(body, page, 72.0, 500.0, 12.0, &prose);
    }
    d.finish()
}

/// A one-page document whose footer tags an explicit pagination label.
pub fn single_page_label() -> Vec<u8> {
    let mut d = basic();
    let body = d.elem(None, "P");
    d.text(
        body,
        0,
        72.0,
        560.0,
        12.0,
        "Please sign and return this notice to the office before the hearing date.",
    );
    let footer = d.elem(None, "P");
    d.text(footer, 0, 500.0, 20.0, 10.0, "Page 1 of 1");
    d.finish()
}

/// A one-page prose document with an isolated tagged bare page number in the outermost bottom
/// margin.
pub fn single_page_bare_number() -> Vec<u8> {
    let mut d = basic();
    for (i, line) in [
        "Local agencies reviewed the regional housing figures across twelve counties this spring.",
        "The working group gathered responses from public libraries, transit offices, and clinics.",
        "Updated records will be published next quarter once all participating offices confirm.",
        "Summary tables and contact details remain available through the municipal clerk office.",
    ]
    .into_iter()
    .enumerate()
    {
        let p = d.elem(None, "P");
        d.text(p, 0, 72.0, 620.0 - 24.0 * i as f32, 12.0, line);
    }
    let number = d.elem(None, "P");
    d.text(number, 0, 540.0, 30.0, 11.0, "1");
    d.finish()
}

/// A one-page prose document with a centered tagged bare page number in the bottom 10% margin
/// sitting directly above a single short centered footer line.
pub fn single_page_number_above_footer() -> Vec<u8> {
    let mut d = basic();
    for (i, line) in [
        "Local agencies reviewed the regional housing figures across twelve counties this spring.",
        "The working group gathered responses from public libraries, transit offices, and clinics.",
        "Updated records will be published next quarter once all participating offices confirm.",
        "Summary tables and contact details remain available through the municipal clerk office.",
    ]
    .into_iter()
    .enumerate()
    {
        let p = d.elem(None, "P");
        d.text(p, 0, 72.0, 620.0 - 24.0 * i as f32, 12.0, line);
    }
    let number = d.elem(None, "P");
    d.text(number, 0, 302.0, 55.0, 12.0, "1");
    let footer = d.elem(None, "P");
    d.text(footer, 0, 228.0, 36.0, 10.0, "Municipal Reporting Office");
    d.finish()
}

/// Valid look-alike controls for bare page numbers above another bottom-margin element:
/// - page 1: centered bare digit above a sentence ending with a period;
/// - page 2: left-aligned bare digit above a left-aligned office label.
pub fn page_number_above_footer_controls() -> Vec<u8> {
    let mut d = basic();
    for page in 0..2 {
        if page > 0 {
            d.add_page();
        }
        for (i, line) in [
            "Regional transport committees met throughout the autumn to plan bridge repairs.",
            "Engineers inspected concrete abutments, drainage channels, and guardrails along each route.",
            "Public comment periods remain open for residents living adjacent to the river corridor.",
            "Schedules may adjust slightly depending on seasonal rainfall and contractor availability.",
        ]
        .into_iter()
        .enumerate()
        {
            let p = d.elem(None, "P");
            d.text(p, page, 72.0, 620.0 - 24.0 * i as f32, 12.0, line);
        }
    }
    let n1 = d.elem(None, "P");
    d.text(n1, 0, 302.0, 55.0, 12.0, "1");
    let sentence = d.elem(None, "P");
    d.text(
        sentence,
        0,
        198.0,
        36.0,
        10.0,
        "See section two for further details.",
    );

    let n2 = d.elem(None, "P");
    d.text(n2, 1, 72.0, 55.0, 12.0, "2");
    let left_footer = d.elem(None, "P");
    d.text(left_footer, 1, 72.0, 36.0, 10.0, "Regional Clerk Office");
    d.finish()
}

/// Valid look-alike controls for running-header and single-page pagination checks:
/// - page 1: mismatched pagination text and bare digit in top margin, footnote number sharing its
///   baseline with note text at the bottom;
/// - page 2: slash fraction in top margin and a bare digit inside a Note at the bottom.
pub fn page_number_controls() -> Vec<u8> {
    let mut d = basic();
    for page in 0..2 {
        if page > 0 {
            d.add_page();
        }
        for (i, line) in [
            "Regional transport committees met throughout the autumn to plan bridge repairs.",
            "Engineers inspected concrete abutments, drainage channels, and guardrails along each route.",
            "Public comment periods remain open for residents living adjacent to the river corridor.",
            "Schedules may adjust slightly depending on seasonal rainfall and contractor availability.",
        ]
        .into_iter()
        .enumerate()
        {
            let p = d.elem(None, "P");
            d.text(p, page, 72.0, 620.0 - 24.0 * i as f32, 12.0, line);
        }
    }
    let wrong_total = d.elem(None, "P");
    d.text(wrong_total, 0, 72.0, 760.0, 10.0, "Page 2 of 5");
    let top_digit = d.elem(None, "P");
    d.text(top_digit, 0, 540.0, 760.0, 10.0, "1");
    let fn_mark = d.elem(None, "P");
    d.text(fn_mark, 0, 72.0, 24.0, 10.0, "1");
    let fn_body = d.elem(None, "P");
    d.text(
        fn_body,
        0,
        96.0,
        24.0,
        10.0,
        "See appendix for survey methodology.",
    );

    let slash = d.elem(None, "P");
    d.text(slash, 1, 72.0, 760.0, 10.0, "2/2");
    let code_p = d.elem(None, "P");
    let code_num = d.elem(Some(code_p), "Code");
    d.text(code_num, 1, 540.0, 24.0, 10.0, "2");
    d.finish()
}

/// Four pages with shifted non-page-number labels in the top margin that must not be treated as
/// running headers when their position moves across pages.
pub fn running_headers_controls() -> Vec<u8> {
    let mut d = basic();
    let shifts = [(72.0, 742.0), (84.0, 728.0), (66.0, 750.0), (78.0, 736.0)];
    for (page, (city, (x, y))) in CITIES[..4].iter().zip(shifts).enumerate() {
        if page > 0 {
            d.add_page();
        }
        let label = d.elem(None, "P");
        d.text(label, page, x, y, 12.0, &format!("Step {}", page + 1));
        let body = d.elem(None, "P");
        let prose = format!("Inspect the facility in {city} before signing the log.");
        d.text(body, page, 72.0, 500.0, 12.0, &prose);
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

/// Left-margin line numbers tagged inside body `P` and `LBody` elements (interrupting wrapped
/// sentences instead of being marked as artifacts).
pub fn line_numbers() -> Vec<u8> {
    let mut d = basic();
    let p = d.elem(None, "P");
    let lines = [
        (
            700.0,
            "1",
            "A general framework describes how organizations",
        ),
        (684.0, "2", "coordinate shared digital trust rules across"),
        (668.0, "3", "independent public programs without relying on"),
        (
            652.0,
            "4",
            "a single central operator or proprietary scheme",
        ),
        (636.0, "5", "for verifying credentials issued by members."),
    ];
    for (y, num, prose) in lines {
        d.text(p, 0, 90.0, y, 12.0, prose);
        d.text(p, 0, 56.0, y, 12.0, num);
    }
    let list = d.elem(None, "L");
    let li = d.elem(Some(list), "LI");
    let body = d.elem(Some(li), "LBody");
    for (y, num, prose) in [
        (604.0, "6", "1. Claim: a statement made about a subject by"),
        (588.0, "7", "an authorized issuer in the trust framework."),
        (572.0, "8", "2. Credential: one or more verified claims."),
    ] {
        d.text(body, 0, 90.0, y, 12.0, prose);
        d.text(body, 0, 56.0, y, 12.0, num);
    }
    d.finish()
}

/// Valid look-alikes for `running-header/line-numbers` that must stay quiet:
/// 1. Margin line numbers properly marked as artifacts (transcript style).
/// 2. Numbered form rows in separate `P` elements.
/// 3. Bare numbered items in one `P` preceding capitalized list entries.
/// 4. Row numbers inside a tagged `Table`.
/// 5. Line numbers inside a tagged `Code` block.
pub fn line_numbers_controls() -> Vec<u8> {
    let mut d = basic();
    // Page 1: artifacted transcript line numbers.
    let p1 = d.elem(None, "P");
    for (i, line) in [
        "The court convened at ten in the morning to",
        "hear oral argument on the pending appeal.",
        "Counsel for the petitioner addressed the",
        "statutory history before turning to the",
        "standard of review applied below.",
        "Questions from the bench followed shortly.",
    ]
    .iter()
    .enumerate()
    {
        let y = 700.0 - 18.0 * i as f32;
        d.draw(
            0,
            &format!("/Artifact BMC BT /F1 12 Tf 56 {y} Td ({}) Tj ET EMC", i + 1),
        );
        d.text(p1, 0, 90.0, y, 12.0, line);
    }

    // Page 2: numbered form lines in separate elements.
    let p2 = d.add_page();
    for (i, label) in [
        "Wages, salaries, and tips",
        "Taxable interest income",
        "Ordinary dividends received",
        "Individual retirement distributions",
        "Total taxable pensions and annuities",
        "Adjusted gross income total",
    ]
    .iter()
    .enumerate()
    {
        let y = 700.0 - 18.0 * i as f32;
        let num_p = d.elem(None, "P");
        d.text(num_p, p2, 56.0, y, 12.0, &(i + 1).to_string());
        let lbl_p = d.elem(None, "P");
        d.text(lbl_p, p2, 90.0, y, 12.0, label);
    }

    // Page 3: bare hanging-indent numbered items in one P preceding capitalized entries.
    let p3 = d.add_page();
    let list_p = d.elem(None, "P");
    for (i, item) in [
        "Apples from the northern orchard",
        "Bananas shipped early this week",
        "Cherries sorted by ripeness",
        "Dates packed in small wooden boxes",
        "Elderberries dried for winter storage",
        "Figs harvested along the valley",
    ]
    .iter()
    .enumerate()
    {
        let y = 700.0 - 18.0 * i as f32;
        d.text(list_p, p3, 56.0, y, 12.0, &(i + 1).to_string());
        d.text(list_p, p3, 90.0, y, 12.0, item);
    }

    // Page 4: row index column inside a tagged Table.
    let p4 = d.add_page();
    let table = d.elem(None, "Table");
    for i in 0..6 {
        let y = 700.0 - 18.0 * i as f32;
        let tr = d.elem(Some(table), "TR");
        let td1 = d.elem(Some(tr), "TD");
        d.text(td1, p4, 56.0, y, 12.0, &(i + 1).to_string());
        let td2 = d.elem(Some(tr), "TD");
        d.text(td2, p4, 90.0, y, 12.0, "Sample table row description text");
    }

    // Page 5: line numbers inside a tagged Code block.
    let p5 = d.add_page();
    let code = d.elem(None, "Code");
    for (i, stmt) in [
        "fn main() {",
        "    let mut total = 0;",
        "    for value in 1..=5 {",
        "        total += value;",
        "    }",
        "    println!(\"{total}\");",
    ]
    .iter()
    .enumerate()
    {
        let y = 700.0 - 18.0 * i as f32;
        d.text(code, p5, 90.0, y, 10.0, stmt);
        d.text(code, p5, 56.0, y, 10.0, &(i + 1).to_string());
    }
    d.finish()
}

/// Valid look-alike controls for slide titles in the top margin:
/// - pages 1-4: multi-slide continuation titles with parenthesized `(k of 4)` counters in an
///   8-page deck;
/// - pages 5-8: 28 pt top-margin display titles above a single 54 pt Roman numeral callout, a
///   20 pt sub-banner, and 16 pt body prose.
pub fn slide_title_continuation_controls() -> Vec<u8> {
    let mut d = basic();
    for (page, city) in CITIES[..4].iter().enumerate() {
        if page > 0 {
            d.add_page();
        }
        let title = d.elem(None, "P");
        d.text(
            title,
            page,
            54.0,
            750.0,
            16.0,
            &format!("What Does the New Policy Mean? ({} of 4)", page + 1),
        );
        let body = d.elem(None, "P");
        d.text(
            body,
            page,
            72.0,
            500.0,
            16.0,
            &format!("Field offices in {city} updated their public schedule this quarter."),
        );
    }
    for (idx, (city, numeral)) in CITIES[4..8]
        .iter()
        .zip(["I.", "II.", "III.", "IV."])
        .enumerate()
    {
        let page = d.add_page();
        let title = d.elem(None, "P");
        d.text(title, page, 54.0, 740.0, 28.0, "INSIGHTS - DETAILS");
        let badge = d.elem(None, "P");
        d.text(badge, page, 54.0, 620.0, 54.0, numeral);
        let banner = d.elem(None, "P");
        d.text(
            banner,
            page,
            130.0,
            630.0,
            20.0,
            &format!("Summary banner for the {city} review"),
        );
        let body = d.elem(None, "P");
        d.text(
            body,
            page,
            72.0,
            480.0,
            16.0,
            &format!(
                "Participants in {city} completed the prototype sessions and shared detailed feedback."
            ),
        );
        let _ = idx;
    }
    d.finish()
}

/// Positive controls ensuring genuine tagged running headers and full-deck `(N of M)` footers on
/// slide pages are still reported.
pub fn slide_running_header() -> Vec<u8> {
    let mut d = basic();
    for (page, city) in CITIES[..4].iter().enumerate() {
        if page > 0 {
            d.add_page();
        }
        let header = d.elem(None, "P");
        d.text(header, page, 54.0, 755.0, 14.0, "Section 3 / Principles");
        let heading = d.elem(None, "P");
        d.text(
            heading,
            page,
            54.0,
            650.0,
            28.0,
            &format!("Overview for {city}"),
        );
        let body = d.elem(None, "P");
        d.text(
            body,
            page,
            72.0,
            500.0,
            16.0,
            &format!("Teams in {city} reviewed the accessibility checklist before release."),
        );
        let footer = d.elem(None, "P");
        d.text(
            footer,
            page,
            72.0,
            24.0,
            11.0,
            &format!("Annual Report ({} of 4)", page + 1),
        );
    }
    d.finish()
}
