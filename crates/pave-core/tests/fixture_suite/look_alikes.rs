// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

//! Right content that looks like a mistake. Each file comes from a false alarm in a real document,
//! and has a real mistake of the same kind next to it where that is possible.
use super::builder::{name, rect, text_string, Doc};
use super::cases::{basic, drawn_letters};
use lopdf::{dictionary, Object, ObjectId, Stream};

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

/// Draws `ops` in an element.
fn in_element(d: &mut Doc, element: ObjectId, ops: &str) {
    let mcid = d.mcid(element, 0);
    d.draw(0, &format!("/P <</MCID {mcid}>> BDC {ops} EMC"));
}

/// An image that lets `opacity` of 255 of its colour through.
fn see_through_image(d: &mut Doc, opacity: u8) -> String {
    let mask = dictionary! {
        "Type" => "XObject", "Subtype" => "Image", "Width" => 2, "Height" => 2,
        "ColorSpace" => "DeviceGray", "BitsPerComponent" => 8,
    };
    let mask = d.d.add_object(Stream::new(mask, vec![opacity; 4]));
    let name = d.image(0, 2, 2, [200, 40, 40]);
    let images = d.resources[0].get(b"XObject").and_then(Object::as_dict);
    let image = images.and_then(|images| images.get(name.as_bytes())?.as_reference());
    let image = d.d.get_object_mut(image.expect("an image"));
    let image = image.and_then(Object::as_stream_mut).expect("a stream");
    image.dict.set("SMask", mask);
    name
}

/// What nobody can see, and for each kind something that people do see: a blank outside of the
/// page, a note with a blank, a transparent picture, and light texts below an area or in the colour
/// of the page.
pub fn nothing_to_see() -> Vec<u8> {
    let mut d = basic();
    let show = |x: i32, y: i32, text: &str| format!("BT /F1 12 Tf {x} {y} Td ({text}) Tj ET");
    for (x, y, text) in [(-54, 620, " "), (72, 850, "Off the page.")] {
        let p = d.elem(None, "P");
        in_element(&mut d, p, &show(x, y, text));
    }
    for (id, y, text) in [("n1", 600, " "), ("n2", 580, "Oaks are trees.")] {
        let note = d.elem(None, "Note");
        d.set(note, "ID", text_string(id));
        in_element(&mut d, note, &show(72, y, text));
    }
    for (x, opacity) in [(72, 0), (172, 1)] {
        let image = see_through_image(&mut d, opacity);
        let p = d.elem(None, "P");
        in_element(&mut d, p, &format!("q 60 0 0 60 {x} 500 cm /{image} Do Q"));
    }
    // The second area ends in the text.
    for (y, width) in [(460, 300), (430, 30)] {
        let area = format!("0.9 g 70 {} {width} 20 re f 0 g", y - 5);
        let text = format!("0.8 g {} 0 g", show(72, y, "Still a draft"));
        let p = d.elem(None, "P");
        in_element(&mut d, p, &text);
        d.draw(0, &format!("/Artifact BMC {area} EMC"));
        let text = text.replace("Td", "Td 200 0 Td");
        let area = area.replace("70", "270");
        d.draw(0, &format!("/Artifact BMC {text} {area} EMC"));
    }
    for (y, gray) in [(400, "0.995"), (380, "0.9")] {
        let number = format!("{gray} g {} 0 g", show(500, y, "24"));
        d.draw(0, &format!("/Artifact BMC {number} EMC"));
    }
    d.finish()
}

/// Two paragraphs with a symbol that is drawn: in a `Figure`, and in a `Span`.
pub fn symbol_in_a_figure() -> Vec<u8> {
    let mut d = basic();
    for (tag, y) in [("Figure", 560.0), ("Span", 500.0)] {
        let p = d.elem(None, "P");
        let symbol = d.elem(Some(p), tag);
        in_element(&mut d, symbol, &drawn_letters(72.0, y, 30.0, 6));
    }
    d.finish()
}

/// Two pages with a picture as their background. The first shows the title of a slide, which is an
/// artifact, and the second a stamp and a file number at the top.
pub fn slide_on_a_picture() -> Vec<u8> {
    let mut d = Doc::new();
    let next = d.add_page();
    let slide = [
        "Why does the council plant trees",
        "on each street of the town?",
    ];
    let stamp = ["Received on 12 May"];
    for (page, lines) in [(0, &slide[..]), (next, &stamp)] {
        let picture = d.image(page, 2, 2, [240, 240, 230]);
        let picture = format!("q 612 0 0 792 0 0 cm /{picture} Do Q");
        d.draw(page, &format!("/Artifact BMC {picture} EMC"));
        for (line, y) in lines.iter().zip([600.0, 580.0, 560.0, 540.0]) {
            d.artifact_text(page, 72.0, y, line);
        }
    }
    let number = "File number 2020-1234-5678, document 12-3, page 2 of 10";
    d.artifact_text(next, 72.0, 770.0, number);
    d.finish()
}

/// The slides share a background. The same image can be behind an actual scan.
pub fn slide_background() -> Vec<u8> {
    let mut d = Doc::new();
    let image = d.image(0, 2, 2, [230, 240, 245]);
    let shared = d.resources[0].get(b"XObject").unwrap().clone();
    let titles = [
        "Opening hours",
        "Where to find us",
        "Map",
        "Directions",
        "Received",
        "Page six",
        "Application",
        "Report",
    ];
    for (page, title) in titles.into_iter().enumerate() {
        if page > 0 {
            d.add_page();
            d.resources[page].set("XObject", shared.clone());
        }
        let background = |name: &str| {
            format!("/Artifact <</Type /Background>> BDC q 612 0 0 792 0 0 cm /{name} Do Q EMC")
        };
        match page {
            6 => {
                // Painting one image twice on the same page is not reuse on another page.
                let own = d.image(page, 2, 2, [220, 230, 240]);
                d.draw(page, &background(&own));
                d.draw(page, &background(&own));
            }
            7 => d.draw(
                page,
                &format!("/Artifact BMC q 612 0 0 792 0 0 cm /{image} Do Q EMC"),
            ),
            _ => d.draw(page, &background(&image)),
        }
        if page == 1 || page == 2 {
            let scan = d.image(page, 2, 2, [235, 230, 230]);
            let width = if page == 1 { 400 } else { 612 };
            d.draw(
                page,
                &format!("/Artifact BMC q {width} 0 0 792 0 0 cm /{scan} Do Q EMC"),
            );
        }
        if page == 3 {
            let p = d.elem(None, "P");
            d.draw(page, "q BT 3 Tr ET");
            d.text(p, page, 72.0, 400.0, 12.0, "Recognised text");
            d.draw(page, "Q");
        }
        if page == 4 {
            d.artifact_text(page, 72.0, 420.0, title);
            continue;
        }
        let y = if page == 5 { 24 } else { 420 };
        d.draw(page, &format!("/Artifact <</Type /Pagination /Subtype /Footer>> BDC BT /F1 16 Tf 230 {y} Td ({title}) Tj ET EMC"));
    }
    d.finish()
}

/// Entries of a list of figures. The first two lead to their caption, which is tagged as a `P`,
/// although a heading above it has nearly the same words, and one entry has a word more. The last
/// one leads to the caption instead of this heading.
pub fn contents_of_captions() -> Vec<u8> {
    let mut d = basic();
    let next = d.add_page();
    let heading = d.elem(None, "H2");
    d.text(
        heading,
        next,
        72.0,
        700.0,
        14.0,
        "Spending on the trees by region",
    );
    d.para(None, next, 400.0, "Figure 1: Spending on the trees by town");
    let toc = d.elem(None, "TOC");
    for (title, y) in [
        ("Figure 1: Spending on the trees by town 2", 620.0),
        ("Figure 1: Spending on all the trees by town 2", 600.0),
        ("Spending on the trees by region 2", 580.0),
    ] {
        let entry = d.elem(Some(toc), "TOCI");
        let link = d.elem(Some(entry), "Link");
        d.text(link, 0, 72.0, y, 12.0, title);
        let page = d.pages[next];
        let to: Vec<Object> = vec![page.into(), "XYZ".into(), 72.into(), 430.into(), 0.into()];
        let annotation = dictionary! {
            "Subtype" => "Link", "Rect" => rect([72.0, y - 2.0, 400.0, y + 14.0]),
            "Contents" => text_string("Go there"), "Dest" => to,
            "Border" => vec![0.into(), 0.into(), 0.into()],
        };
        d.annot(0, annotation, Some(link));
    }
    d.finish()
}

/// Four slides. Each has a title at the top that only differs in its number, a footer that is
/// tagged, and a chart whose values go up the page.
pub fn slides() -> Vec<u8> {
    let mut d = Doc::new();
    d.role_map.set("Chart", name("Sect"));
    let streets = ["Oak Road", "Mill Lane", "Church Street", "Park Avenue"];
    for (page, street) in streets.into_iter().enumerate() {
        if page > 0 {
            d.add_page();
        }
        let slide = d.elem(None, "Sect");
        let mut show = |parent, y, size, text: &str| {
            let p = d.elem(Some(parent), "P");
            d.text(p, page, 72.0, y, size, text);
        };
        show(slide, 730.0, 24.0, &format!("Tree number {}", page + 1));
        let planted = format!("The people of {street} planted it in the spring.");
        show(slide, 600.0, 12.0, &planted);
        show(slide, 30.0, 12.0, "Town council");
        let chart = d.elem(Some(slide), "Chart");
        for (value, y) in [("1.5 m", 200.0), ("2.5 m", 250.0), ("4 m", 325.0)] {
            let p = d.elem(Some(chart), "P");
            d.text(p, page, 72.0, y, 12.0, value);
        }
    }
    d.finish()
}

/// A long question as the heading of its answer, two parts whose headings are below each other
/// because the first has no text, and a table whose last header cell is tagged as data.
pub fn headings_of_forms() -> Vec<u8> {
    let mut d = basic();
    let question = d.elem(None, "H2");
    for (y, line) in [
        (
            640.0,
            "If the council plants a tree on a street of the town, ",
        ),
        (
            624.0,
            "and the tree needs more water than the rain brings, ",
        ),
        (
            608.0,
            "do the people who live on this street have to water it, ",
        ),
        (
            592.0,
            "or does the council send somebody each week in summer?",
        ),
    ] {
        d.text(question, 0, 72.0, y, 14.0, line);
    }
    d.para(None, 0, 570.0, "The council sends somebody.");
    for (y, text) in [(540.0, "Part G - Reserved"), (524.0, "Part H - Trees")] {
        let heading = d.elem(None, "H2");
        d.text(heading, 0, 72.0, y, 14.0, text);
    }
    let table = d.elem(None, "Table");
    let rows = [["Street", "2019", "2020"], ["Oak Road", "12", "15"]];
    for (row, texts) in rows.into_iter().enumerate() {
        let line = d.elem(Some(table), "TR");
        for (column, text) in texts.into_iter().enumerate() {
            let scope = match (row, column) {
                (0, 0 | 1) => Some("Column"),
                (1, 0) => Some("Row"),
                _ => None,
            };
            let cell = d.elem(Some(line), scope.map_or("TD", |_| "TH"));
            if let Some(scope) = scope {
                let attributes = dictionary! { "O" => "Table", "Scope" => scope };
                d.set(cell, "A", attributes);
            }
            let (x, y) = (72.0 + 100.0 * column as f32, 480.0 - 20.0 * row as f32);
            d.text(cell, 0, x, y, 12.0, text);
        }
    }
    d.finish()
}
