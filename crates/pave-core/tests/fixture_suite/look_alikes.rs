// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

//! Right content that looks like a mistake. Each file comes from a false alarm in a real document,
//! and has a real mistake of the same kind next to it where that is possible.
use super::builder::{rect, text_string, Doc};
use super::cases::basic;
use lopdf::{dictionary, Object};

/// A page whose box starts at its upper left corner.
pub fn swapped_page_corners() -> Vec<u8> {
    let mut d = basic();
    d.para(None, 0, 630.0, "The page box names two other corners.");
    let page = d.pages[0];
    d.patches.push(Box::new(move |doc| {
        let page = doc.get_dictionary_mut(page).expect("a page");
        let corners: Vec<Object> = vec![0.into(), 792.into(), 612.into(), 0.into()];
        page.set("MediaBox", corners);
    }));
    d.finish()
}

/// The shadows of a word and of the blank after it, which are images, and an image of another height
/// in the same element.
pub fn shadow_of_a_blank() -> Vec<u8> {
    let mut d = basic();
    let shadows = d.elem(None, "Span");
    let mcid = d.mcid(shadows, 0);
    let image = d.image(0, 2, 2, [230, 230, 230]);
    let images = |boxes: &[[i32; 4]]| {
        let boxes = boxes.iter().map(|[x, y, width, height]| {
            format!("q {width} 0 0 {height} {x} {y} cm /{image} Do Q ")
        });
        boxes.collect::<String>()
    };
    let with_blank = images(&[[70, 598, 60, 18], [130, 598, 20, 18]]);
    d.draw(0, &format!("/Span <</MCID {mcid}>> BDC {with_blank} EMC"));
    let p = d.elem(None, "P");
    d.text(p, 0, 72.0, 600.0, 12.0, "Shadow ");
    let other = d.elem(None, "Span");
    let mcid = d.mcid(other, 0);
    let with_picture = images(&[[70, 498, 60, 18], [140, 490, 40, 40]]);
    d.draw(0, &format!("/Span <</MCID {mcid}>> BDC {with_picture} EMC"));
    d.text(p, 0, 72.0, 500.0, 12.0, "Shadow ");
    d.finish()
}

/// A table on two pages, which shows its header again on the second one as an artifact, and once
/// more in another column of the page.
pub fn table_header_again() -> Vec<u8> {
    let mut d = basic();
    let next = d.add_page();
    let table = d.elem(None, "Table");
    let columns = [("Town", 72.0), ("Trees", 200.0)];
    let header = d.elem(Some(table), "TR");
    for (text, x) in columns {
        let cell = d.elem(Some(header), "TH");
        d.set(
            cell,
            "A",
            dictionary! { "O" => "Table", "Scope" => "Column" },
        );
        d.text(cell, 0, x, 600.0, 12.0, text);
    }
    for (page, y) in [(0, 580.0), (next, 580.0)] {
        let row = d.elem(Some(table), "TR");
        for (_, x) in columns {
            let cell = d.elem(Some(row), "TD");
            d.text(cell, page, x, y, 12.0, "Oaks");
        }
    }
    let [town, trees] = columns;
    // The last two are a row that is not tagged, with a word that the first page has too.
    for ((text, x), y) in [
        (town, 600),
        (trees, 600),
        (("Trees", 300.0), 500),
        (("Lakes", 300.0), 450),
        (("Oaks", 72.0), 400),
    ] {
        let shown = format!("BT /F1 12 Tf {x} {y} Td ({text}) Tj ET");
        d.draw(next, &format!("/Artifact BMC {shown} EMC"));
    }
    d.finish()
}

/// Shows `text` in white on a sign of 30 points that is painted before it with `paint`.
fn on_sign(d: &mut Doc, y: i32, paint: &str, text: &str) {
    let p = d.elem(None, "P");
    let mcid = d.mcid(p, 0);
    let sign = format!("{paint} BT /F1 30 Tf 72 {y} Td (O) Tj ET");
    let text = format!("1 g BT /F1 8 Tf 78 {} Td ({text}) Tj ET 0 g", y + 8);
    d.draw(0, &format!("/P <</MCID {mcid}>> BDC {sign} {text} EMC"));
}

/// White digits on signs of a font, a black one and a light one, and a white text over the same one
/// in black.
pub fn digits_on_signs() -> Vec<u8> {
    let mut d = basic();
    on_sign(&mut d, 600, "0 g", "1");
    on_sign(&mut d, 550, "0.9 g", "2");
    let p = d.elem(None, "P");
    let mcid = d.mcid(p, 0);
    let twice = ["0 g", "1 g"].map(|paint| format!("{paint} BT /F1 12 Tf 72 500 Td (3) Tj ET"));
    d.draw(
        0,
        &format!("/P <</MCID {mcid}>> BDC {} 0 g EMC", twice.join(" ")),
    );
    d.finish()
}

/// Web addresses in a text: one with a link that has no tag, the name of a namespace in a piece of
/// code, and two that follow other words without a blank, on the next line and after a gap.
pub fn addresses() -> Vec<u8> {
    let mut d = basic();
    d.para(None, 0, 620.0, "Read https://example.com/a first.");
    let link = dictionary! {
        "Type" => "Annot", "Subtype" => "Link", "Contents" => text_string("First page"),
        "Rect" => rect([100.0, 615.0, 240.0, 632.0]),
        "A" => dictionary! { "S" => "URI", "URI" => text_string("https://example.com/a") },
    };
    d.annot(0, link, None);
    d.para(
        None,
        0,
        600.0,
        "<form xmlns=\"http://www.example.com/ns/\">",
    );
    let p = d.elem(None, "P");
    let mcid = d.mcid(p, 0);
    let strings = [
        (72, 580, "The Town Council"),
        (72, 566, "http://www.example.org/council"),
        (72, 552, "Write to"),
        (125, 552, "\\(trees@old-town.example.org\\)."),
    ];
    let strings = strings.map(|(x, y, text)| format!("BT /F1 12 Tf {x} {y} Td ({text}) Tj ET"));
    d.draw(
        0,
        &format!("/P <</MCID {mcid}>> BDC {} EMC", strings.join(" ")),
    );
    d.finish()
}
