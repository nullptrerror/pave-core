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

/// Untagged footnotes tagged as plain `P` elements strictly below matching raised superscript
/// callouts on the same page:
/// - Page 1: smaller-font colon-separated footnote (`1 : Economie Sociale et Solidaire`).
/// - Page 2: lower-half superscript footnote (`1 All references were accessed on 23 April 2026.`).
pub fn untagged() -> Vec<u8> {
    let mut d = Doc::new();
    let h1 = d.elem(None, "H1");
    d.text(h1, 0, 72.0, 740.0, 18.0, "Registry summary");

    let p1 = d.elem(None, "P");
    d.text(p1, 0, 72.0, 680.0, 12.0, "Membership in the ESS sector");
    let sup1 = d.elem(Some(p1), "Span");
    d.text(sup1, 0, 275.0, 685.0, 6.0, "1");

    let body = d.elem(None, "P");
    d.text(
        body,
        0,
        72.0,
        640.0,
        12.0,
        "Regular registry details continue across the main body of the certificate.",
    );

    let fn1 = d.elem(None, "P");
    d.text(
        fn1,
        0,
        72.0,
        320.0,
        9.0,
        "1 : Economie Sociale et Solidaire",
    );

    // Page 2: superscript footnote at the bottom of the page.
    let p2 = d.add_page();
    let h2 = d.elem(None, "H1");
    d.text(h2, p2, 72.0, 740.0, 18.0, "References");
    let sup2 = d.elem(Some(h2), "Span");
    d.text(sup2, p2, 181.0, 748.0, 9.0, "1");

    d.para(
        None,
        p2,
        680.0,
        "Main reference list paragraphs appear in the upper portion of the page.",
    );
    let fn2 = d.elem(None, "P");
    let fn2_sup = d.elem(Some(fn2), "Span");
    d.text(fn2_sup, p2, 72.0, 74.0, 6.5, "1");
    d.text(
        fn2,
        p2,
        80.0,
        70.0,
        10.0,
        "All references were accessed on 23 April 2026.",
    );

    d.finish()
}

/// Sequential footnotes (`1)` and `2)`) tagged as consecutive `TR`/`TD` rows at the bottom of a
/// `Table`, strictly below matching superscript callouts (`1)` and `2)`) in earlier rows.
pub fn untagged_in_table() -> Vec<u8> {
    let mut d = Doc::new();
    let h1 = d.elem(None, "H1");
    d.text(h1, 0, 72.0, 750.0, 16.0, "Salary certificate");

    let table = d.elem(None, "Table");
    // Row 1: host text with superscript `1)`.
    let tr1 = d.elem(Some(table), "TR");
    let td1 = d.elem(Some(tr1), "TD");
    d.text(td1, 0, 72.0, 690.0, 11.0, "Annual salary credits 2019");
    d.text(td1, 0, 246.0, 694.5, 7.0, "1)");

    // Row 2: host text with superscript `2)`.
    let tr2 = d.elem(Some(table), "TR");
    let td2 = d.elem(Some(tr2), "TD");
    d.text(td2, 0, 72.0, 640.0, 10.0, "Gross remuneration");
    d.text(td2, 0, 182.0, 644.0, 6.0, "2)");

    // Footnote rows at the bottom of the table, including a wrapped continuation row.
    let fn_tr1 = d.elem(Some(table), "TR");
    let fn_l1 = d.elem(Some(fn_tr1), "TD");
    d.text(fn_l1, 0, 42.0, 150.0, 7.0, "1)");
    let fn_b1 = d.elem(Some(fn_tr1), "TD");
    d.text(
        fn_b1,
        0,
        56.0,
        150.0,
        7.0,
        "This certificate is not used to submit employer wage extracts directly,",
    );
    let fn_tr1_cont = d.elem(Some(table), "TR");
    let fn_c1 = d.elem(Some(fn_tr1_cont), "TD");
    d.text(
        fn_c1,
        0,
        56.0,
        140.0,
        7.0,
        "because submission must be performed electronically.",
    );

    let fn_tr2 = d.elem(Some(table), "TR");
    let fn_l2 = d.elem(Some(fn_tr2), "TD");
    d.text(fn_l2, 0, 42.0, 128.0, 7.0, "2)");
    let fn_b2 = d.elem(Some(fn_tr2), "TD");
    d.text(
        fn_b2,
        0,
        56.0,
        128.0,
        7.0,
        "Report all cash and in-kind remuneration including sickness benefits.",
    );

    d.finish()
}

/// Valid look-alikes that must not emit `note-tagging/untagged`:
/// 1. Footnote properly tagged inside a `Note` element.
/// 2. Numbered paragraphs (`1.`, `2.`) where only `1` appeared as a superscript above.
/// 3. Scientific unit exponent (`m` + superscript `2`) above a smaller `2. ...` paragraph.
pub fn untagged_controls() -> Vec<u8> {
    let mut d = Doc::new();
    let h1 = d.elem(None, "H1");
    d.text(h1, 0, 72.0, 750.0, 18.0, "Valid footnote look-alikes");

    // 1. Properly tagged Note paired with a superscript 1.
    let p1 = d.elem(None, "P");
    d.text(p1, 0, 72.0, 700.0, 12.0, "Tagged footnote reference");
    let s1 = d.elem(Some(p1), "Span");
    d.text(s1, 0, 254.0, 705.0, 6.0, "1");
    let note = d.elem(None, "Note");
    d.set(note, "ID", text_string("good-note-1"));
    let np = d.elem(Some(note), "P");
    d.text(np, 0, 72.0, 160.0, 9.0, "1 : Properly tagged footnote.");

    // 2. Scientific exponent m^2 above a smaller `2. ...` paragraph.
    let p2 = d.elem(None, "P");
    d.text(p2, 0, 72.0, 650.0, 12.0, "Total floor area is 45 m");
    let s2 = d.elem(Some(p2), "Span");
    d.text(s2, 0, 246.0, 655.0, 6.0, "2");
    let p_exp = d.elem(None, "P");
    d.text(
        p_exp,
        0,
        72.0,
        520.0,
        9.0,
        "2. Secondary room dimensions are recorded separately.",
    );

    // Page 2: numbered list where only item 1 matches a superscript reference above.
    let p2_idx = d.add_page();
    let h2 = d.elem(None, "H1");
    d.text(h2, p2_idx, 72.0, 750.0, 18.0, "Procedure steps");
    let intro = d.elem(None, "P");
    d.text(intro, p2_idx, 72.0, 700.0, 12.0, "See the standard policy");
    let sup = d.elem(Some(intro), "Span");
    d.text(sup, p2_idx, 239.0, 705.0, 6.0, "1");

    let step1 = d.elem(None, "P");
    d.text(
        step1,
        p2_idx,
        72.0,
        620.0,
        9.0,
        "1. First procedure step written in smaller print.",
    );
    let step2 = d.elem(None, "P");
    d.text(
        step2,
        p2_idx,
        72.0,
        604.0,
        9.0,
        "2. Second procedure step with no superscript callout above.",
    );

    d.finish()
}
