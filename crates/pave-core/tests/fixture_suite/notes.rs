// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

//! Notes grouped into a single `Note` element, and valid single-note look-alikes.

use super::builder::{text_string, Doc};
use lopdf::ObjectId;

fn add_sup_note(d: &mut Doc, parent: ObjectId, page: usize, x: f32, y: f32, num: &str, body: &str) {
    let p = d.elem(Some(parent), "P");
    let sup = d.elem(Some(p), "Span");
    d.text(sup, page, x, y + 3.5, 6.5, num);
    let body_x = x + 6.0 * (num.len() as f32) + 2.0;
    d.text(p, page, body_x, y, 10.0, body);
}

fn add_plain_note(d: &mut Doc, parent: ObjectId, page: usize, x: f32, y: f32, text: &str) {
    let p = d.elem(Some(parent), "P");
    d.text(p, page, x, y, 10.0, text);
}

/// Four pages with combined `Note` elements:
/// - Page 1: Word-style `Endnote (= Note)` holding three superscript-numbered footnotes and a
///   trailing blank paragraph.
/// - Pages 2–3: A single multi-page `Endnote (= Note)` holding notes 1–2 on page 2 and 3–4 (with
///   a continuation paragraph) on page 3.
/// - Page 4: A single `Note` holding two plain-size punctuated footnotes (`1.` and `2.`).
pub fn several() -> Vec<u8> {
    let mut d = Doc::new();
    d.role_map.set("Endnote", "Note");

    // Page 1: Single-page combined Note with superscript numbers + trailing blank P.
    let h1 = d.elem(None, "H1");
    d.text(h1, 0, 72.0, 740.0, 18.0, "Field report");
    d.para(None, 0, 700.0, "Main findings from the annual survey.");
    let note1 = d.elem(None, "Endnote");
    d.set(note1, "ID", text_string("note-1"));
    add_sup_note(
        &mut d,
        note1,
        0,
        72.0,
        160.0,
        "1",
        "First footnote explains the methodology.",
    );
    add_sup_note(
        &mut d,
        note1,
        0,
        72.0,
        142.0,
        "2",
        "Second footnote cites the census table.",
    );
    add_sup_note(
        &mut d,
        note1,
        0,
        72.0,
        124.0,
        "3",
        "Third footnote clarifies the date range.",
    );
    let blank = d.elem(Some(note1), "P");
    d.text(blank, 0, 72.0, 108.0, 10.0, " ");

    // Pages 2–3: Multi-page combined Note (2 notes on page 2, 2 notes + continuation on page 3).
    let p2 = d.add_page();
    let p3 = d.add_page();
    d.para(None, p2, 740.0, "Endnotes begin below.");
    let note2 = d.elem(None, "Endnote");
    d.set(note2, "ID", text_string("note-2"));
    add_sup_note(
        &mut d,
        note2,
        p2,
        72.0,
        160.0,
        "1",
        "Opening endnote on page two.",
    );
    add_sup_note(
        &mut d,
        note2,
        p2,
        72.0,
        142.0,
        "2",
        "Second endnote on page two.",
    );
    add_sup_note(
        &mut d,
        note2,
        p3,
        72.0,
        720.0,
        "3",
        "Third endnote continuing on page three.",
    );
    add_sup_note(
        &mut d,
        note2,
        p3,
        72.0,
        702.0,
        "4",
        "Fourth endnote on page three.",
    );
    add_plain_note(
        &mut d,
        note2,
        p3,
        72.0,
        686.0,
        "Additional explanation belonging to endnote four.",
    );

    // Page 4: Plain-size punctuated combined Note (`1.`, `2.`).
    let p4 = d.add_page();
    d.para(None, p4, 740.0, "Summary notes for appendix.");
    let note3 = d.elem(None, "Note");
    d.set(note3, "ID", text_string("note-3"));
    add_plain_note(
        &mut d,
        note3,
        p4,
        72.0,
        160.0,
        "1. First punctuated footnote in plain size.",
    );
    add_plain_note(
        &mut d,
        note3,
        p4,
        72.0,
        142.0,
        "2. Second punctuated footnote in plain size.",
    );

    d.finish()
}

/// Valid single-note look-alikes that must not emit `note-text/several`:
/// 1. Single superscript footnote.
/// 2. Single multi-paragraph footnote (one numbered P + unnumbered continuation P).
/// 3. Properly separated sibling `Note` elements.
/// 4. Single `Note` with explicit `Lbl` whose body contains a `1.`, `2.` sub-list.
/// 5. Single footnote `4` containing a `1.`, `2.` sub-list.
/// 6. Single footnote `1` containing a `1.`, `2.` sub-list (repeated `1` + style mismatch).
/// 7. Single `Note` starting with an unnumbered intro paragraph followed by `1.`, `2.`.
/// 8. Single `Note` with paragraphs beginning with four-digit years (`2023`, `2024`).
/// 9. Single `Note` with plain unpunctuated prose numbers (`2 million`, `3 million`).
pub fn controls() -> Vec<u8> {
    let mut d = Doc::new();
    let h1 = d.elem(None, "H1");
    d.text(h1, 0, 72.0, 740.0, 18.0, "Valid notes");

    // 1. Single superscript footnote.
    let n1 = d.elem(None, "Note");
    d.set(n1, "ID", text_string("ctrl-1"));
    add_sup_note(&mut d, n1, 0, 72.0, 690.0, "1", "Only one footnote here.");

    // 2. Single multi-paragraph footnote.
    let n2 = d.elem(None, "Note");
    d.set(n2, "ID", text_string("ctrl-2"));
    add_sup_note(&mut d, n2, 0, 72.0, 650.0, "2", "First paragraph of note.");
    add_plain_note(
        &mut d,
        n2,
        0,
        72.0,
        634.0,
        "Second paragraph continuing the same footnote.",
    );

    // 3. Separate sibling Note elements.
    let n3 = d.elem(None, "Note");
    d.set(n3, "ID", text_string("ctrl-3"));
    add_sup_note(&mut d, n3, 0, 72.0, 595.0, "3", "Third footnote alone.");
    let n4 = d.elem(None, "Note");
    d.set(n4, "ID", text_string("ctrl-4"));
    add_sup_note(&mut d, n4, 0, 72.0, 575.0, "4", "Fourth footnote alone.");

    // 4. Single Note with explicit Lbl + numbered list in body.
    let n5 = d.elem(None, "Note");
    d.set(n5, "ID", text_string("ctrl-5"));
    let lbl = d.elem(Some(n5), "Lbl");
    d.text(lbl, 0, 72.0, 535.0, 10.0, "5");
    add_plain_note(&mut d, n5, 0, 88.0, 535.0, "1. First step inside note.");
    add_plain_note(&mut d, n5, 0, 88.0, 519.0, "2. Second step inside note.");

    // Page 2: remaining controls.
    let p2 = d.add_page();

    // 5. Single footnote 4 containing a 1., 2. sub-list.
    let n6 = d.elem(None, "Note");
    d.set(n6, "ID", text_string("ctrl-6"));
    add_sup_note(&mut d, n6, p2, 72.0, 700.0, "4", "See the steps below:");
    add_plain_note(&mut d, n6, p2, 88.0, 684.0, "1. First step.");
    add_plain_note(&mut d, n6, p2, 88.0, 668.0, "2. Second step.");

    // 6. Single footnote 1 containing a 1., 2. sub-list.
    let n7 = d.elem(None, "Note");
    d.set(n7, "ID", text_string("ctrl-7"));
    add_sup_note(&mut d, n7, p2, 72.0, 620.0, "1", "The two conditions are:");
    add_plain_note(&mut d, n7, p2, 88.0, 604.0, "1. First condition.");
    add_plain_note(&mut d, n7, p2, 88.0, 588.0, "2. Second condition.");

    // 7. Unnumbered intro followed by 1., 2.
    let n8 = d.elem(None, "Note");
    d.set(n8, "ID", text_string("ctrl-8"));
    add_plain_note(&mut d, n8, p2, 72.0, 540.0, "Explanation of items:");
    add_plain_note(&mut d, n8, p2, 88.0, 524.0, "1. First item.");
    add_plain_note(&mut d, n8, p2, 88.0, 508.0, "2. Second item.");

    // 8. Paragraphs starting with years (2023, 2024).
    let n9 = d.elem(None, "Note");
    d.set(n9, "ID", text_string("ctrl-9"));
    add_plain_note(
        &mut d,
        n9,
        p2,
        72.0,
        460.0,
        "2023 figures come from the annual report.",
    );
    add_plain_note(
        &mut d,
        n9,
        p2,
        72.0,
        444.0,
        "2024 figures are preliminary estimates.",
    );

    // 9. Plain unpunctuated prose numbers (2 million, 3 million).
    let n10 = d.elem(None, "Note");
    d.set(n10, "ID", text_string("ctrl-10"));
    add_plain_note(
        &mut d,
        n10,
        p2,
        72.0,
        396.0,
        "2 million households participated.",
    );
    add_plain_note(
        &mut d,
        n10,
        p2,
        72.0,
        380.0,
        "3 million households were surveyed.",
    );

    d.finish()
}
