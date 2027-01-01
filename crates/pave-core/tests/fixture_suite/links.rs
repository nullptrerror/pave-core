// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

//! Files about where links lead and how they look next to the text around them.
use super::builder::{name, pdf_str, rect, text_string, Doc};
use super::cases::basic;
use super::text_contrast::named_font;
use lopdf::{dictionary, Dictionary, Object, ObjectId};

const SIZE: f32 = 12.0;
/// The advance of each character in the font of the fixtures.
const ADVANCE: f32 = 0.6;
const LEFT: f32 = 72.0;
const DARK_BLUE: &str = "0 0 0.5 rg";

/// A line of text with a link in it.
struct Line {
    before: &'static str,
    link: &'static str,
    after: &'static str,
    /// Operators before the text of the link, such as for its colour.
    look: &'static str,
    /// What is painted before and after the text. `@l`, `@r`, `@w` and `@y` stand for the left and
    /// right side of the link, its width and its baseline, in `look` too.
    paint: [&'static str; 2],
    /// More entries of the annotation, which has no border otherwise.
    entries: Dictionary,
    uri: &'static str,
}

fn line(link: &'static str) -> Line {
    Line {
        before: "Please read ",
        link,
        after: " for more.",
        look: DARK_BLUE,
        paint: [""; 2],
        entries: no_border(),
        uri: "https://example.com/",
    }
}

fn no_border() -> Dictionary {
    dictionary! { "Border" => vec![0.into(), 0.into(), 0.into()] }
}

fn numbers(values: &[f32]) -> Vec<Object> {
    values.iter().map(|&v| Object::Real(v as f64)).collect()
}

fn annotate(d: &mut Doc, owner: ObjectId, entries: Dictionary, uri: &str, area: [f32; 4]) {
    let to = dictionary! { "S" => "URI", "URI" => text_string(uri) };
    let mut link = dictionary! { "Subtype" => "Link", "A" => to, "Contents" => text_string("A page"),
    "Rect" => rect(area) };
    link.extend(&entries);
    d.annot(0, link, Some(owner));
}

/// Adds `line` in a new element `tag`, with the baseline at `y`.
fn add(d: &mut Doc, tag: &str, y: f32, line: Line) {
    let step = SIZE * ADVANCE;
    let left = LEFT + step * line.before.len() as f32;
    let right = left + step * line.link.len() as f32;
    let placed = |ops: &str| {
        let numbers = [("@l", left), ("@r", right), ("@w", right - left), ("@y", y)];
        numbers.iter().fold(ops.to_string(), |ops, (key, number)| {
            ops.replace(key, &number.to_string())
        })
    };
    let paint = line.paint.map(placed);
    let look = placed(line.look);
    let artifact = |ops: &str| match ops {
        "" => String::new(),
        ops => format!("/Artifact BMC q {ops} Q EMC\n"),
    };
    let p = d.elem(None, tag);
    let mut ops = artifact(&paint[0]);
    let mut part = |d: &mut Doc, owner, tag: &str, x: f32, look: &str, text: &str| {
        if !text.is_empty() {
            let mcid = d.mcid(owner, 0);
            let text = pdf_str(text);
            ops += &format!(
                "/{tag} <</MCID {mcid}>> BDC q BT /F1 {SIZE} Tf 1 0 0 1 {x} {y} Tm {look} {text} Tj ET Q EMC\n"
            );
        }
    };
    part(d, p, tag, LEFT, "", line.before);
    let link = d.elem(Some(p), "Link");
    part(d, link, "Link", left, &look, line.link);
    part(d, p, tag, right, "", line.after);
    ops += &artifact(&paint[1]);
    d.draw(0, &ops);
    let area = [left, y - 3.0, right, y + 10.0];
    annotate(d, link, line.entries, line.uri, area);
}

fn page_of(lines: Vec<Line>) -> Doc {
    let mut d = basic();
    for (index, line) in lines.into_iter().enumerate() {
        add(&mut d, "P", 620.0 - 24.0 * index as f32, line);
    }
    d
}

/// Local destinations that are missing, and links that have a target or need another check.
pub fn destinations(missing: bool) -> Vec<u8> {
    let mut d = basic();
    let fit = |target: ObjectId| vec![target.into(), name("Fit")];
    let go = |target: Object| dictionary! { "A" => dictionary! { "S" => "GoTo", "D" => target } };
    let links = if missing {
        // The catalog has neither a Dests dictionary nor a destination name tree.
        let absent = d.d.new_object_id();
        vec![
            ("Missing name", dictionary! { "Dest" => name("Intro") }),
            ("Missing string", go(text_string("Summary"))),
            ("Empty target", go(Object::Null)),
            ("Deleted page", go(fit(absent).into())),
            ("Unused entry", dictionary! { "Dest" => Object::Null }),
            ("Unused reference", dictionary! { "Dest" => absent }),
            (
                "Another action",
                dictionary! { "Dest" => name("Intro"), "A" => dictionary! { "S" => "URI", "URI" => text_string("https://example.org/") } },
            ),
            (
                "Print only",
                dictionary! { "F" => 36, "Dest" => name("Intro") },
            ),
            (
                "Hidden link",
                dictionary! { "F" => 2, "Dest" => name("Intro") },
            ),
        ]
    } else {
        let page = d.pages[0];
        let heading = d.kids[&d.document_elem][0].as_reference().unwrap();
        d.catalog_extra
            .set("Dests", dictionary! { "Intro" => fit(page) });
        let summary = d.d.add_object(dictionary! { "D" => fit(page) });
        let tree = dictionary! { "Names" => vec![text_string("Summary"), summary.into()] };
        d.catalog_extra
            .set("Names", dictionary! { "Dests" => tree });
        let remote = dictionary! { "S" => "GoToR", "F" => text_string("other.pdf"), "D" => text_string("Elsewhere") };
        let structure = dictionary! { "S" => "GoTo", "D" => Object::Null, "SD" => fit(heading) };
        let next = dictionary! { "S" => "GoTo", "D" => fit(page) };
        let chain = dictionary! { "S" => "GoTo", "D" => Object::Null, "Next" => next };
        vec![
            ("First page", dictionary! { "Dest" => fit(page) }),
            ("Introduction", dictionary! { "Dest" => name("Intro") }),
            ("Summary", go(text_string("Summary"))),
            ("Another file", dictionary! { "A" => remote }),
            ("Heading", dictionary! { "A" => structure }),
            ("Next action", dictionary! { "A" => chain }),
        ]
    };
    for (i, (label, mut link)) in links.into_iter().enumerate() {
        let y = 620.0 - 24.0 * i as f32;
        let p = d.elem(None, "P");
        let owner = d.elem(Some(p), "Link");
        d.text(owner, 0, LEFT, y, SIZE, label);
        let right = LEFT + SIZE * ADVANCE * label.len() as f32;
        link.set("Subtype", "Link");
        link.set("Contents", text_string(label));
        link.set("Rect", rect([LEFT, y - 3.0, right, y + 10.0]));
        d.annot(0, link, Some(owner));
    }
    if missing {
        // Only the first link is checked against the title of this entry.
        let toc = d.elem(None, "TOC");
        let entry = d.elem(Some(toc), "TOCI");
        for (x, title, dest) in [
            (LEFT, "ADA fixture", Object::Array(fit(d.pages[0]))),
            (200.0, "1", name("Missing")),
        ] {
            let owner = d.elem(Some(entry), "Link");
            d.text(owner, 0, x, 360.0, SIZE, title);
            d.annot(
                0,
                dictionary! {
                    "Subtype" => "Link", "Dest" => dest, "Contents" => text_string(title),
                    "Rect" => rect([x, 357.0, x + SIZE * ADVANCE * title.len() as f32, 370.0]),
                },
                Some(owner),
            );
        }
    }
    d.finish()
}

/// A missing key can only be established if all leaves were read.
pub fn named_destinations(complete: bool) -> Vec<u8> {
    let mut d = basic();
    let page = d.pages[0];
    let heading = d.kids[&d.document_elem][0].clone();
    let empty = dictionary! { "D" => Object::Array(vec![]) };
    let fit = Object::Array(vec![page.into(), name("Fit")]);
    let structured = dictionary! { "D" => Object::Null, "SD" => vec![heading, name("Fit")] };
    let pairs = [
        ("Deleted", Object::Array(vec![Object::Null, name("Fit")])),
        ("Duplicate", fit.clone()),
        ("Empty", empty.clone().into()),
        ("Heading", structured.into()),
        ("Missing", Object::Null),
        ("Page", fit),
        ("Text", text_string(&format!("[{} 0 R /Fit]", page.0))),
    ];
    d.catalog_extra
        .set("Dests", dictionary! { "Duplicate" => empty });
    let mut entries = Vec::new();
    for (i, (label, value)) in pairs.into_iter().enumerate() {
        if !matches!(value, Object::Null) {
            entries.push(text_string(label));
            entries.push(d.d.add_object(value).into());
        }
        let y = 620.0 - 24.0 * i as f32;
        let owner = d.elem(None, "Link");
        d.text(owner, 0, LEFT, y, SIZE, label);
        d.annot(0, dictionary! {
            "Subtype" => "Link", "Contents" => text_string(label),
            "Rect" => rect([LEFT, y - 3.0, LEFT + SIZE * ADVANCE * label.len() as f32, y + 10.0]),
            "A" => dictionary! { "S" => "GoTo", "D" => text_string(label) },
        }, Some(owner));
    }
    let leaf = d.d.add_object(dictionary! { "Names" => entries });
    let mut kids = vec![Object::Reference(leaf)];
    if !complete {
        kids.push(Object::Reference(d.d.new_object_id()));
    }
    let tree = dictionary! { "Kids" => kids };
    d.catalog_extra
        .set("Names", dictionary! { "Dests" => tree });
    d.finish()
}

/// The same two links with part or all of their text clickable.
pub fn areas(complete: bool) -> Vec<u8> {
    let mut d = basic();
    let uri = "https://example.com/";
    let p = d.elem(None, "P");
    let link = d.elem(Some(p), "Link");
    d.text(link, 0, LEFT, 620.0, SIZE, "Holiday schedule");
    // The rectangle covers both words, but QuadPoints can limit it to "Holiday".
    let mut entries = no_border();
    if !complete {
        let quad = [72.0, 630.0, 122.4, 630.0, 72.0, 617.0, 122.4, 617.0];
        entries.set("QuadPoints", numbers(&quad));
    }
    annotate(&mut d, link, entries, uri, [68.0, 614.0, 192.0, 633.0]);

    let p = d.elem(None, "P");
    let link = d.elem(Some(p), "Link");
    d.text(link, 0, LEFT, 580.0, SIZE, "Visitor");
    let span = d.elem(Some(link), "Span");
    d.text(span, 0, LEFT, 564.0, SIZE, "information");
    let first = [72.0, 577.0, 122.4, 590.0];
    annotate(&mut d, link, no_border(), uri, first);
    if complete {
        let second = [72.0, 561.0, 151.2, 574.0];
        annotate(&mut d, link, no_border(), uri, second);
        // Neither clipped text nor a line outside the page needs a clickable area.
        d.draw(0, "q 0 550 200 100 re W n");
        d.text(span, 0, LEFT, 510.0, SIZE, "clipped");
        d.draw(0, "Q");
        d.text(span, 0, LEFT, -35.0, SIZE, "off the page");
    }
    d.finish()
}

/// Links that only their colour tells from the text around them.
pub fn similar() -> Vec<u8> {
    let white = dictionary! { "C" => vec![1.into(), 1.into(), 1.into()] };
    let mut d = page_of(vec![
        line("this guide"),
        Line {
            after: "",
            ..line("the end")
        },
        Line {
            before: "",
            ..line("Our start")
        },
        // Lines under the whole text and around it are no sign of a link.
        Line {
            paint: ["", "0.5 w 72 @y m 400 @y l S 60 540 300 100 re S"],
            ..line("underlined text")
        },
        Line {
            entries: white,
            ..line("a white border")
        },
        Line {
            before: "See section ",
            ..line("3")
        },
    ]);

    // A link that goes on in the next line.
    let p = d.elem(None, "P");
    let first = d.mcid(p, 0);
    let link = d.elem(Some(p), "Link");
    let next = d.mcid(link, 0);
    let last = d.mcid(p, 0);
    d.draw(
        0,
        &format!(
            "BT /F1 12 Tf 14 TL 72 440 Td /P <</MCID {first}>> BDC (There are some) Tj EMC \
             /Link <</MCID {next}>> BDC {DARK_BLUE} ( long) Tj (words) ' EMC \
             /P <</MCID {last}>> BDC 0 g ( in it) Tj EMC ET"
        ),
    );
    let quads = [
        [172.8, 450.0, 208.8, 450.0, 172.8, 437.0, 208.8, 437.0],
        [72.0, 436.0, 108.0, 436.0, 72.0, 423.0, 108.0, 423.0],
    ];
    let mut entries = no_border();
    entries.set("QuadPoints", numbers(&quads.concat()));
    let area = [72.0, 423.0, 208.8, 450.0];
    annotate(&mut d, link, entries, "https://example.com/", area);

    // A line that goes up the page.
    let p = d.elem(None, "P");
    let first = d.mcid(p, 0);
    let link = d.elem(Some(p), "Link");
    let next = d.mcid(link, 0);
    d.draw(
        0,
        &format!(
            "BT /F1 12 Tf 0 1 -1 0 500 300 Tm /P <</MCID {first}>> BDC (Turned ) Tj EMC \
             /Link <</MCID {next}>> BDC {DARK_BLUE} (upwards) Tj EMC ET"
        ),
    );
    let area = [490.0, 350.4, 503.0, 400.8];
    annotate(&mut d, link, no_border(), "https://example.com/", area);
    d.finish()
}

/// Links that something else tells from the text around them.
pub fn with_signs() -> Vec<u8> {
    let underline = dictionary! { "BS" => dictionary! { "S" => "U", "W" => 1 } };
    let mut d = page_of(vec![
        Line {
            look: "0 0.4 0.9 rg",
            ..line("a light blue")
        },
        Line {
            paint: ["", "0 0 0.5 RG 0.5 w @l @y m @r @y l S"],
            ..line("a line")
        },
        Line {
            paint: ["0 0 0.5 rg @l @y @w 0.5 re f", ""],
            ..line("a thin box")
        },
        Line {
            paint: ["1 1 0.8 rg @l @y @w 10 re f", ""],
            ..line("a background")
        },
        Line {
            entries: Dictionary::new(),
            ..line("a border")
        },
        Line {
            entries: underline,
            ..line("a line of the viewer")
        },
        Line {
            look: "0 0 0.5 rg /Other 12 Tf",
            ..line("another font")
        },
        Line {
            look: "0 0 0.5 rg /F1 11 Tf",
            ..line("smaller")
        },
        Line {
            look: "0 0 0.5 rg 1 0 0.2 1 @l @y Tm",
            ..line("slanted")
        },
        Line {
            look: "0 0 0.5 rg 0 0 0.5 RG 2 Tr 0.5 w",
            ..line("drawn bold")
        },
        line("www.example.com"),
        Line {
            uri: "https://example.com/some-long-1/address",
            ..line("long-1/address")
        },
        Line {
            before: "Smith, doi",
            uri: "https://example.com/10.1000/182",
            ..line(":10.")
        },
    ]);
    let font = named_font(&mut d, "PaveBox-SemiBold", 600);
    d.add_font(0, "Other", font);
    d.finish()
}

/// Links that no text is around, or that have its colour.
pub fn elsewhere() -> Vec<u8> {
    let mut d = page_of(vec![
        Line {
            look: "",
            ..line("as black as the rest")
        },
        Line {
            before: "",
            after: "",
            ..line("A link of its own")
        },
        Line {
            before: "1. ",
            after: "",
            ..line("An entry of a list")
        },
        Line {
            before: "Introduction . . . . . . . . . ",
            after: "",
            ..line("12")
        },
        Line {
            before: "",
            after: " ............ 13",
            ..line("The next chapter")
        },
        // An entry of an index.
        Line {
            before: "Reading order, 7, ",
            after: ", 19",
            ..line("12")
        },
        Line {
            before: "Preface, ",
            after: "",
            ..line("xiv")
        },
    ]);
    let toc = d.elem(None, "TOC");
    let entry = d.elem(Some(toc), "TOCI");
    let (chapter, link) = (d.elem(Some(entry), "Lbl"), d.elem(Some(entry), "Link"));
    let (first, next) = (d.mcid(chapter, 0), d.mcid(link, 0));
    d.draw(
        0,
        &format!(
            "BT /F1 12 Tf 72 440 Td /Lbl <</MCID {first}>> BDC (Chapter one ) Tj EMC \
             /Link <</MCID {next}>> BDC {DARK_BLUE} (The start) Tj EMC ET"
        ),
    );
    let area = [158.4, 437.0, 223.2, 450.0];
    annotate(&mut d, link, no_border(), "https://example.com/", area);
    d.finish()
}

/// Adds one list item (`LI` -> `Lbl` + `LBody` -> `Link`) inside `list` at baseline `y`.
#[allow(clippy::too_many_arguments)]
fn add_list_link(
    d: &mut Doc,
    list: ObjectId,
    y: f32,
    label: &str,
    text: &str,
    styled: bool,
    entries: Dictionary,
    uri: Option<&str>,
) {
    let step = SIZE * ADVANCE;
    let link_x = LEFT + step * (label.len() as f32 + 1.0);
    let right = link_x + step * text.len() as f32;
    let li = d.elem(Some(list), "LI");
    let lbl = d.elem(Some(li), "Lbl");
    let body = d.elem(Some(li), "LBody");
    let link = d.elem(Some(body), "Link");
    let lbl_mcid = d.mcid(lbl, 0);
    let link_mcid = d.mcid(link, 0);
    let look = if styled { "0 0 0.7 rg" } else { "" };
    let underline = if styled {
        format!(
            "/Artifact BMC q 0 0 0.7 RG 1 w {link_x} {} m {right} {} l S Q EMC\n",
            y - 2.0,
            y - 2.0
        )
    } else {
        String::new()
    };
    let ops = format!(
        "/Lbl <</MCID {lbl_mcid}>> BDC q BT /F1 {SIZE} Tf 1 0 0 1 {LEFT} {y} Tm {} Tj ET Q EMC\n\
         /Link <</MCID {link_mcid}>> BDC q BT /F1 {SIZE} Tf 1 0 0 1 {link_x} {y} Tm {look} {} Tj ET Q EMC\n\
         {underline}",
        pdf_str(label),
        pdf_str(text),
    );
    d.draw(0, &ops);
    let area = [link_x, y - 3.0, right, y + 10.0];
    match uri {
        Some(uri) => annotate(d, link, entries, uri, area),
        None => {
            let page_ref = d.pages[0];
            let mut annot = dictionary! {
                "Subtype" => "Link",
                "A" => dictionary! { "S" => "GoTo", "D" => vec![page_ref.into(), name("Fit")] },
                "Contents" => text_string("Jump to page start"),
                "Rect" => rect(area),
            };
            annot.extend(&entries);
            d.annot(0, annot, Some(link));
        }
    }
}

fn decimal_list(d: &mut Doc) -> ObjectId {
    let list = d.elem(None, "L");
    d.set(
        list,
        "A",
        dictionary! { "O" => name("List"), "ListNumbering" => name("Decimal") },
    );
    list
}

/// External URI links with no colour, underline, border, or style cue: inside a list with
/// styled sibling URI links, inline beside plain prose, beside a section number, and wrapped
/// across two lines sharing one `Link` structure element (reported once).
pub fn unstyled_in_list() -> Vec<u8> {
    let mut d = basic();
    let list = decimal_list(&mut d);
    let items = [
        ("1.", "Annual summary", true),
        ("2.", "Budget overview", true),
        ("3.", "Audit report", true),
        ("4.", "Quarterly appendix", false),
    ];
    for (i, (lbl, text, styled)) in items.into_iter().enumerate() {
        add_list_link(
            &mut d,
            list,
            620.0 - 24.0 * i as f32,
            lbl,
            text,
            styled,
            no_border(),
            Some("https://example.org/report"),
        );
    }
    let step = SIZE * ADVANCE;
    // Inline unstyled external URI link inside plain prose.
    let p1 = d.elem(None, "P");
    let before = "Read the ";
    let link_text = "policy guidance";
    let after = " carefully.";
    let link_x = LEFT + step * before.len() as f32;
    let link_r = link_x + step * link_text.len() as f32;
    let after_x = link_r;
    let m1 = d.mcid(p1, 0);
    let l1 = d.elem(Some(p1), "Link");
    let m2 = d.mcid(l1, 0);
    let m3 = d.mcid(p1, 0);
    d.draw(
        0,
        &format!(
            "/P <</MCID {m1}>> BDC q BT /F1 {SIZE} Tf 1 0 0 1 {LEFT} 500 Tm {} Tj ET Q EMC\n\
             /Link <</MCID {m2}>> BDC q BT /F1 {SIZE} Tf 1 0 0 1 {link_x} 500 Tm {} Tj ET Q EMC\n\
             /P <</MCID {m3}>> BDC q BT /F1 {SIZE} Tf 1 0 0 1 {after_x} 500 Tm {} Tj ET Q EMC\n",
            pdf_str(before),
            pdf_str(link_text),
            pdf_str(after),
        ),
    );
    annotate(
        &mut d,
        l1,
        no_border(),
        "https://example.org/policy",
        [link_x, 497.0, link_r, 510.0],
    );

    // Unstyled external URI link directly beside a plain section number.
    let p2 = d.elem(None, "P");
    let num = "3.4 ";
    let heading_link = "XML Form Template";
    let h_x = LEFT + step * num.len() as f32;
    let h_r = h_x + step * heading_link.len() as f32;
    let hm1 = d.mcid(p2, 0);
    let hl = d.elem(Some(p2), "Link");
    let hm2 = d.mcid(hl, 0);
    d.draw(
        0,
        &format!(
            "/P <</MCID {hm1}>> BDC q BT /F1 {SIZE} Tf 1 0 0 1 {LEFT} 468 Tm {} Tj ET Q EMC\n\
             /Link <</MCID {hm2}>> BDC q BT /F1 {SIZE} Tf 1 0 0 1 {h_x} 468 Tm {} Tj ET Q EMC\n",
            pdf_str(num),
            pdf_str(heading_link),
        ),
    );
    annotate(
        &mut d,
        hl,
        no_border(),
        "https://example.org/template",
        [h_x, 465.0, h_r, 478.0],
    );

    // Wrapped two-line unstyled external URI link with two annotations on one Link element -> 1 hit.
    let p3 = d.elem(None, "P");
    let w_before = "See the ";
    let w_line1 = "global digital health";
    let w_line2 = "strategy report";
    let w_after = " for details.";
    let w1_x = LEFT + step * w_before.len() as f32;
    let w1_r = w1_x + step * w_line1.len() as f32;
    let w2_r = LEFT + step * w_line2.len() as f32;
    let wm1 = d.mcid(p3, 0);
    let wl = d.elem(Some(p3), "Link");
    let wm2a = d.mcid(wl, 0);
    let wm2b = d.mcid(wl, 0);
    let wm3 = d.mcid(p3, 0);
    d.draw(
        0,
        &format!(
            "/P <</MCID {wm1}>> BDC q BT /F1 {SIZE} Tf 1 0 0 1 {LEFT} 436 Tm {} Tj ET Q EMC\n\
             /Link <</MCID {wm2a}>> BDC q BT /F1 {SIZE} Tf 1 0 0 1 {w1_x} 436 Tm {} Tj ET Q EMC\n\
             /Link <</MCID {wm2b}>> BDC q BT /F1 {SIZE} Tf 1 0 0 1 {LEFT} 420 Tm {} Tj ET Q EMC\n\
             /P <</MCID {wm3}>> BDC q BT /F1 {SIZE} Tf 1 0 0 1 {w2_r} 420 Tm {} Tj ET Q EMC\n",
            pdf_str(w_before),
            pdf_str(w_line1),
            pdf_str(w_line2),
            pdf_str(w_after),
        ),
    );
    annotate(
        &mut d,
        wl,
        no_border(),
        "https://example.org/strategy",
        [w1_x, 433.0, w1_r, 446.0],
    );
    annotate(
        &mut d,
        wl,
        no_border(),
        "https://example.org/strategy",
        [LEFT, 417.0, w2_r, 430.0],
    );
    d.finish()
}

/// Valid look-alikes for `link-color/unstyled`: uniformly plain lists, internal GoTo
/// cross-references beside styled URI links, plain URL text, and bordered links.
pub fn unstyled_in_list_controls() -> Vec<u8> {
    let mut d = basic();
    // Control 1: every URI link in the list is uniformly plain (no styled sibling majority).
    let list1 = decimal_list(&mut d);
    for (i, (lbl, text)) in [
        ("1.", "Overview notes"),
        ("2.", "Reference table"),
        ("3.", "Glossary terms"),
    ]
    .into_iter()
    .enumerate()
    {
        add_list_link(
            &mut d,
            list1,
            620.0 - 20.0 * i as f32,
            lbl,
            text,
            false,
            no_border(),
            Some("https://example.org/plain"),
        );
    }
    // Control 2: styled URI siblings alongside a plain internal GoTo cross-reference.
    let list2 = decimal_list(&mut d);
    add_list_link(
        &mut d,
        list2,
        540.0,
        "1.",
        "External standard",
        true,
        no_border(),
        Some("https://example.org/std1"),
    );
    add_list_link(
        &mut d,
        list2,
        520.0,
        "2.",
        "Related guidance",
        true,
        no_border(),
        Some("https://example.org/std2"),
    );
    add_list_link(
        &mut d,
        list2,
        500.0,
        "3.",
        "See Fig. 6.",
        false,
        no_border(),
        None,
    );
    // Control 3: styled URI siblings alongside a plain literal URL address.
    let list3 = decimal_list(&mut d);
    add_list_link(
        &mut d,
        list3,
        460.0,
        "1.",
        "Primary portal",
        true,
        no_border(),
        Some("https://example.org/a"),
    );
    add_list_link(
        &mut d,
        list3,
        440.0,
        "2.",
        "Archive portal",
        true,
        no_border(),
        Some("https://example.org/b"),
    );
    add_list_link(
        &mut d,
        list3,
        420.0,
        "3.",
        "https://example.org/docs",
        false,
        no_border(),
        Some("https://example.org/docs"),
    );
    // Control 4: styled URI siblings alongside a plain text link carrying a visible /BS underline.
    let list4 = decimal_list(&mut d);
    add_list_link(
        &mut d,
        list4,
        380.0,
        "1.",
        "First manual",
        true,
        no_border(),
        Some("https://example.org/m1"),
    );
    add_list_link(
        &mut d,
        list4,
        360.0,
        "2.",
        "Second manual",
        true,
        no_border(),
        Some("https://example.org/m2"),
    );
    let bordered = dictionary! {
        "Border" => vec![0.into(), 0.into(), 2.into()],
        "BS" => dictionary! { "S" => name("U"), "W" => 2 },
        "C" => numbers(&[0.0, 0.0, 0.7]),
    };
    add_list_link(
        &mut d,
        list4,
        340.0,
        "3.",
        "Third manual",
        false,
        bordered,
        Some("https://example.org/m3"),
    );

    let step = SIZE * ADVANCE;
    // Control 5: bare domain name in inline prose.
    let p5 = d.elem(None, "P");
    let d_before = "Visit ";
    let d_domain = "example.org";
    let d_after = " today.";
    let d_x = LEFT + step * d_before.len() as f32;
    let d_r = d_x + step * d_domain.len() as f32;
    let dm1 = d.mcid(p5, 0);
    let dl = d.elem(Some(p5), "Link");
    let dm2 = d.mcid(dl, 0);
    let dm3 = d.mcid(p5, 0);
    d.draw(
        0,
        &format!(
            "/P <</MCID {dm1}>> BDC q BT /F1 {SIZE} Tf 1 0 0 1 {LEFT} 300 Tm {} Tj ET Q EMC\n\
             /Link <</MCID {dm2}>> BDC q BT /F1 {SIZE} Tf 1 0 0 1 {d_x} 300 Tm {} Tj ET Q EMC\n\
             /P <</MCID {dm3}>> BDC q BT /F1 {SIZE} Tf 1 0 0 1 {d_r} 300 Tm {} Tj ET Q EMC\n",
            pdf_str(d_before),
            pdf_str(d_domain),
            pdf_str(d_after),
        ),
    );
    annotate(
        &mut d,
        dl,
        no_border(),
        "https://example.org",
        [d_x, 297.0, d_r, 310.0],
    );

    // Control 6: wrapped literal URL whose second line is a plain word continuation ("orders.").
    let p6 = d.elem(None, "P");
    let u_before = "See ";
    let u_line1 = "https://example.org/book-";
    let u_line2 = "orders.";
    let u_after = " Next sentence.";
    let u1_x = LEFT + step * u_before.len() as f32;
    let u1_r = u1_x + step * u_line1.len() as f32;
    let u2_r = LEFT + step * u_line2.len() as f32;
    let um1 = d.mcid(p6, 0);
    let ul = d.elem(Some(p6), "Link");
    let um2a = d.mcid(ul, 0);
    let um2b = d.mcid(ul, 0);
    let um3 = d.mcid(p6, 0);
    d.draw(
        0,
        &format!(
            "/P <</MCID {um1}>> BDC q BT /F1 {SIZE} Tf 1 0 0 1 {LEFT} 268 Tm {} Tj ET Q EMC\n\
             /Link <</MCID {um2a}>> BDC q BT /F1 {SIZE} Tf 1 0 0 1 {u1_x} 268 Tm {} Tj ET Q EMC\n\
             /Link <</MCID {um2b}>> BDC q BT /F1 {SIZE} Tf 1 0 0 1 {LEFT} 252 Tm {} Tj ET Q EMC\n\
             /P <</MCID {um3}>> BDC q BT /F1 {SIZE} Tf 1 0 0 1 {u2_r} 252 Tm {} Tj ET Q EMC\n",
            pdf_str(u_before),
            pdf_str(u_line1),
            pdf_str(u_line2),
            pdf_str(u_after),
        ),
    );
    annotate(
        &mut d,
        ul,
        no_border(),
        "https://example.org/book-orders",
        [u1_x, 265.0, u1_r, 278.0],
    );
    annotate(
        &mut d,
        ul,
        no_border(),
        "https://example.org/book-orders",
        [LEFT, 249.0, u2_r, 262.0],
    );

    // Control 7: inline external link with a custom /AP appearance stream drawing a visible box.
    let p7 = d.elem(None, "P");
    let ap_before = "Open ";
    let ap_text = "boxed guide";
    let ap_after = " now.";
    let ap_x = LEFT + step * ap_before.len() as f32;
    let ap_r = ap_x + step * ap_text.len() as f32;
    let apm1 = d.mcid(p7, 0);
    let apl = d.elem(Some(p7), "Link");
    let apm2 = d.mcid(apl, 0);
    let apm3 = d.mcid(p7, 0);
    d.draw(
        0,
        &format!(
            "/P <</MCID {apm1}>> BDC q BT /F1 {SIZE} Tf 1 0 0 1 {LEFT} 220 Tm {} Tj ET Q EMC\n\
             /Link <</MCID {apm2}>> BDC q BT /F1 {SIZE} Tf 1 0 0 1 {ap_x} 220 Tm {} Tj ET Q EMC\n\
             /P <</MCID {apm3}>> BDC q BT /F1 {SIZE} Tf 1 0 0 1 {ap_r} 220 Tm {} Tj ET Q EMC\n",
            pdf_str(ap_before),
            pdf_str(ap_text),
            pdf_str(ap_after),
        ),
    );
    let ap_w = ap_r - ap_x;
    let ap_stream = d.d.add_object(lopdf::Stream::new(
        dictionary! {
            "Type" => "XObject",
            "Subtype" => "Form",
            "BBox" => numbers(&[0.0, 0.0, ap_w, 13.0]),
        },
        format!("0 0.5 0 RG 1 w 0.5 0.5 {} 12 re S", ap_w - 1.0).into_bytes(),
    ));
    let mut ap_entries = no_border();
    ap_entries.set("AP", dictionary! { "N" => ap_stream });
    annotate(
        &mut d,
        apl,
        ap_entries,
        "https://example.org/boxed",
        [ap_x, 217.0, ap_r, 230.0],
    );

    // Control 8: internal GoTo link inline in plain prose.
    let p8 = d.elem(None, "P");
    let g_before = "Refer to ";
    let g_text = "Section Four";
    let g_after = " below.";
    let g_x = LEFT + step * g_before.len() as f32;
    let g_r = g_x + step * g_text.len() as f32;
    let gm1 = d.mcid(p8, 0);
    let gl = d.elem(Some(p8), "Link");
    let gm2 = d.mcid(gl, 0);
    let gm3 = d.mcid(p8, 0);
    d.draw(
        0,
        &format!(
            "/P <</MCID {gm1}>> BDC q BT /F1 {SIZE} Tf 1 0 0 1 {LEFT} 188 Tm {} Tj ET Q EMC\n\
             /Link <</MCID {gm2}>> BDC q BT /F1 {SIZE} Tf 1 0 0 1 {g_x} 188 Tm {} Tj ET Q EMC\n\
             /P <</MCID {gm3}>> BDC q BT /F1 {SIZE} Tf 1 0 0 1 {g_r} 188 Tm {} Tj ET Q EMC\n",
            pdf_str(g_before),
            pdf_str(g_text),
            pdf_str(g_after),
        ),
    );
    let page_ref = d.pages[0];
    let mut goto_annot = dictionary! {
        "Subtype" => "Link",
        "A" => dictionary! { "S" => "GoTo", "D" => vec![page_ref.into(), name("Fit")] },
        "Contents" => text_string("Jump to Section Four"),
        "Rect" => rect([g_x, 185.0, g_r, 198.0]),
    };
    goto_annot.extend(&no_border());
    d.annot(0, goto_annot, Some(gl));
    d.finish()
}
