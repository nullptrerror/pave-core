// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

//! Note checks: `note-id` (PDF/UA), `note-label`, `note-reference`, and `note-text` (Quality).

use crate::collector::IssueCollector;
use crate::content_model::{union, LeafKind, PageContent};
use crate::context::ValidationContext;
use crate::models::{quoted, Bounds, Occurrence};
use crate::pdf_utils::{get_array, get_dict, get_dict_entry, string_key, StringKey};
use crate::rules::artifacted::text as leaf_text;
use crate::rules::contrast::effective_font_size_pt;
use crate::rules::destinations::{Destinations, Target};
use crate::rules::lists::trimmed;
use crate::rules::readable::Readable;
use crate::rules::reading_order::turned;
use crate::rules::text::page_by_number;
use crate::structure_model::{ContentRef, Kid, StructureModel};
use std::collections::{BTreeMap, HashSet};

pub fn check_notes(
    ctx: &ValidationContext,
    model: &StructureModel,
    readable: &Readable,
    collector: &mut IssueCollector,
) {
    if !model
        .elements
        .iter()
        .any(|element| element.mapped == "Note")
    {
        return;
    }
    let doc = model.doc;
    let destinations = Destinations::new(doc, ctx.catalog);
    let mut targets: BTreeMap<u32, Vec<Target>> = BTreeMap::new();
    let pages = ctx.pages.values();
    for page in pages.filter_map(|&page| get_dict(doc, doc.get_object(page).ok()?)) {
        for annotation in ctx.page_annotations(page) {
            let link = get_dict(doc, annotation).and_then(|a| destinations.of_link(model, a));
            if let Some(target) = link.flatten() {
                targets.entry(target.page).or_default().push(target);
            }
        }
    }
    let mut notes: BTreeMap<u32, Vec<(Bounds, usize)>> = BTreeMap::new();
    let mut seen_note_ids: HashSet<StringKey> = HashSet::new();
    for index in 0..model.elements.len() {
        if model.elements[index].mapped != "Note" {
            continue;
        }
        // PDF 2.0 has an own type for notes. `/Ref` connects them, so they need no `/ID`.
        let is_new = model.elements[index].pdf2_type().is_some();
        let id = model
            .dict(index)
            .and_then(|d| get_dict_entry(doc, d, b"ID"))
            .and_then(string_key)
            .filter(|&(length, _)| length > 0);
        if let Some(id) = id {
            collector.record_pass(&["pdfua"]);
            if !seen_note_ids.insert(id) {
                let id = model.text_entry(index, b"ID").unwrap_or_default();
                collector.add_element_issue_with(
                    model,
                    index,
                    "note-id-unique/duplicate",
                    "Two or more notes share the same /ID",
                    "failed",
                    &["pdfua"],
                    format!("The /ID is {}", quoted(&id)),
                );
            }
        } else if !is_new {
            collector.add_element_issue(
                model,
                index,
                "note-id/missing",
                "Note has no /ID",
                "failed",
                &["pdfua"],
            );
        }
        // There is no note if it only has a blank.
        if readable.is_blank(index) {
            continue;
        }
        if has_lbl(model, index) {
            collector.record_pass(&["quality"]);
        } else {
            collector.add_element_issue(
                model,
                index,
                "note-label/missing",
                "Note has no label (Lbl)",
                "warning",
                &["quality"],
            );
        }
        let refers = |note: &lopdf::Dictionary| {
            get_dict_entry(doc, note, b"Ref")
                .and_then(|to| get_array(doc, to))
                .is_some_and(|to| !to.is_empty())
        };
        if is_new && model.dict(index).is_some_and(refers) {
            collector.record_pass(&["quality"]);
            continue;
        }
        let Some(page) = model.first_page(index) else {
            continue;
        };
        let Some(bounds) = model.pages(index).bounds_on(page) else {
            continue;
        };
        notes.entry(page).or_default().push((bounds, index));
    }
    for (page, page_notes) in &notes {
        let page_targets = targets.get(page).map(Vec::as_slice).unwrap_or(&[]);
        for &(bounds, index) in page_notes {
            if page_targets.iter().any(|target| target.is_at(bounds)) {
                collector.record_pass(&["quality"]);
            } else {
                collector.add_element_issue(
                    model,
                    index,
                    "note-reference/none",
                    "No link leads to this note",
                    "warning",
                    &["quality"],
                );
            }
        }
    }
}

fn has_lbl(model: &StructureModel, index: usize) -> bool {
    model.elements[index].children.iter().any(|&child| {
        let role = model.elements[child].mapped.as_str();
        crate::rules::document::STANDARD_TYPES.contains(&role)
            && (role == "Lbl" || has_lbl(model, child))
    })
}

/// How the leading note number of a paragraph inside a `Note` is formatted.
#[derive(Clone, Copy, PartialEq, Eq)]
enum MarkerStyle {
    /// Smaller font size or raised baseline relative to the note body (superscript).
    Super,
    /// Same-size number with explicit opening/closing delimiter (`1.`, `1)`, `[1]`, `(1)`).
    Punct(Option<u8>, u8),
}

#[derive(Clone, Copy)]
struct NoteMarker {
    num: u32,
    style: MarkerStyle,
    left: f64,
}

struct TextPiece {
    page: u32,
    bounds: Bounds,
    fs: f64,
    text: String,
}

/// Warns when a single `Note` (or `FENote`) element holds multiple consecutive numbered note
/// paragraphs (ISO 32000-1, Table 338; ISO 32000-2, 14.8.4.7.2). Reports one occurrence per page
/// spanned by the grouped notes so multi-page endnote containers are located on every page.
pub(crate) fn check_combined_notes(
    model: &StructureModel,
    pages: &[PageContent],
    collector: &mut IssueCollector,
) {
    if !model.elements.iter().any(|e| e.mapped == "Note") {
        return;
    }
    for note_idx in 0..model.elements.len() {
        if model.elements[note_idx].mapped != "Note" {
            continue;
        }
        if has_descendant_note(model, note_idx) {
            continue;
        }
        let (lbl_count, p_kids) = direct_note_parts(model, note_idx);
        // A Note with a single explicit Lbl already labels one note; numbered paragraphs inside it
        // are sub-items of that single note.
        if lbl_count == 1 || p_kids.len() < 2 {
            continue;
        }
        check_note_paragraphs(model, pages, note_idx, &p_kids, collector);
    }
}

fn has_descendant_note(model: &StructureModel, index: usize) -> bool {
    let mut stack: Vec<usize> = model.elements[index].children.clone();
    let mut seen = 0usize;
    while let Some(el) = stack.pop() {
        seen += 1;
        if seen > 500 {
            return false;
        }
        if model.elements[el].mapped == "Note" {
            return true;
        }
        stack.extend(model.elements[el].children.iter().copied());
    }
    false
}

/// Collects direct `P` kids and counts direct `Lbl` kids of `note_idx`, unwrapping `Div` and
/// `NonStruct` wrappers up to 4 levels deep in forward structure order.
fn direct_note_parts(model: &StructureModel, note_idx: usize) -> (usize, Vec<usize>) {
    let mut lbl_count = 0usize;
    let mut p_kids = Vec::new();
    let mut stack: Vec<(usize, usize, u8)> = vec![(note_idx, 0, 0)];
    let mut visited = 0usize;
    while let Some((el, next, depth)) = stack.pop() {
        let Some(&kid) = model.elements[el].kids.get(next) else {
            continue;
        };
        stack.push((el, next + 1, depth));
        let Kid::Element(child) = kid else {
            continue;
        };
        visited += 1;
        if visited > 2_000 {
            break;
        }
        match model.elements[child].mapped.as_str() {
            "P" => p_kids.push(child),
            "Lbl" => lbl_count += 1,
            "Div" | "NonStruct" if depth < 4 => stack.push((child, 0, depth + 1)),
            _ => {}
        }
    }
    (lbl_count, p_kids)
}

/// Extracts leading visible text pieces from paragraph `p_idx` in forward structure order,
/// descending through inline wrappers while skipping nested lists, tables, figures, and notes.
fn leading_pieces(model: &StructureModel, p_idx: usize, pages: &[PageContent]) -> Vec<TextPiece> {
    const MAX_ELEMENTS: usize = 200;
    const MAX_PIECES: usize = 24;
    let mut out = Vec::new();
    let mut stack: Vec<(usize, usize)> = vec![(p_idx, 0)];
    let mut visited = 0usize;
    let mut alpha_seen = 0usize;

    while let Some((el, next)) = stack.pop() {
        let element = &model.elements[el];
        let Some(&kid) = element.kids.get(next) else {
            continue;
        };
        stack.push((el, next + 1));
        match kid {
            Kid::Element(child) => {
                visited += 1;
                if visited > MAX_ELEMENTS {
                    break;
                }
                let role = model.elements[child].mapped.as_str();
                if matches!(
                    role,
                    "Span" | "Link" | "Reference" | "Quote" | "Code" | "NonStruct" | "Div"
                ) {
                    stack.push((child, 0));
                }
            }
            Kid::Content(ci) => {
                let Some(ContentRef::Mcid {
                    page: Some(page_num),
                    stream,
                    mcid,
                    ..
                }) = element.content.get(ci)
                else {
                    continue;
                };
                let Some(page) = page_by_number(pages, *page_num) else {
                    continue;
                };
                let stream_key = stream.map(|(n, g)| format!("{n}:{g}"));
                let Some(leaf_ids) = page.sequences.get(&(stream_key, *mcid)) else {
                    continue;
                };
                for &leaf_id in leaf_ids {
                    let leaf = &page.leaves[leaf_id];
                    if leaf.kind != LeafKind::Text || leaf.artifact {
                        continue;
                    }
                    let fs = effective_font_size_pt(leaf);
                    for i in 0..leaf.string_count() {
                        let Some(raw_rect) = leaf.bounds(i).map(Bounds::in_order) else {
                            continue;
                        };
                        let text: String = leaf_text(leaf, i).collect();
                        if trimmed(&text).is_empty() {
                            continue;
                        }
                        alpha_seen += text.chars().filter(|c| c.is_alphabetic()).count();
                        out.push(TextPiece {
                            page: *page_num,
                            bounds: turned(&raw_rect, page.rotation),
                            fs,
                            text,
                        });
                        if out.len() >= MAX_PIECES || (out.len() >= 4 && alpha_seen >= 6) {
                            return out;
                        }
                    }
                }
            }
        }
    }
    out
}

/// Parses a positive note integer (`1..=999`, no leading zero).
fn parse_note_number(digits: &str) -> Option<u32> {
    if digits.is_empty()
        || digits.len() > 3
        || digits.starts_with('0')
        || !digits.bytes().all(|b| b.is_ascii_digit())
    {
        return None;
    }
    digits
        .parse::<u32>()
        .ok()
        .filter(|&n| (1..=999).contains(&n))
}

/// Attempts to parse a leading note number from a non-blank paragraph's leading text pieces.
fn parse_note_marker(pieces: &[TextPiece]) -> Option<NoteMarker> {
    let first = pieces.first()?;
    let first_trim = trimmed(&first.text);
    if first_trim.is_empty() {
        return None;
    }

    // Case 1: Leading superscript or smaller-font note number in its own piece (e.g. Word
    // `Superscript (= Span) "10"` or `6.48 pt` raised above `10 pt` body text).
    let stripped = first_trim
        .trim_start_matches(['(', '['])
        .trim_end_matches(['.', ')', ']']);
    if let Some(num) = parse_note_number(stripped) {
        if let Some(body_idx) =
            pieces.iter().enumerate().skip(1).find_map(|(i, p)| {
                (p.page == first.page && !trimmed(&p.text).is_empty()).then_some(i)
            })
        {
            let body = &pieces[body_idx];
            let body_trim = trimmed(&body.text);
            let same_line = body.bounds.left >= first.bounds.left - 2.0
                && body.bounds.bottom <= first.bounds.top + 0.5 * body.bounds.height()
                && body.bounds.top >= first.bounds.bottom - 0.5 * body.bounds.height();
            let smaller = first.fs > 0.0 && body.fs > 0.0 && first.fs < 0.9 * body.fs;
            let raised = first.bounds.bottom > body.bounds.bottom + 0.15 * body.bounds.height();
            let body_starts_text = !body_trim.starts_with(|c: char| {
                c.is_ascii_digit() || matches!(c, '.' | ',' | '%' | '/' | '-')
            });
            let has_letters = pieces[body_idx..]
                .iter()
                .flat_map(|p| p.text.chars())
                .filter(|c| c.is_alphabetic())
                .nth(1)
                .is_some();
            if same_line && (smaller || raised) && body_starts_text && has_letters {
                return Some(NoteMarker {
                    num,
                    style: MarkerStyle::Super,
                    left: first.bounds.left,
                });
            }
        }
    }

    // Case 2: Same-size explicitly punctuated note number (`1. Text`, `1) Text`, `[1] Text`,
    // `(1) Text`) followed by whitespace or a gap and prose text.
    let mut line = String::new();
    let mut prev_right = first.bounds.right;
    let first_h = first.bounds.height().max(1.0);
    for (idx, p) in pieces.iter().enumerate() {
        if p.page != first.page {
            break;
        }
        if idx > 0 {
            let vertical_dist = (p.bounds.bottom - first.bounds.bottom).abs();
            if vertical_dist > 0.6 * first_h {
                break;
            }
            if p.bounds.left - prev_right > 0.15 * first_h
                && !line.ends_with(char::is_whitespace)
                && !p.text.starts_with(char::is_whitespace)
            {
                line.push(' ');
            }
            prev_right = prev_right.max(p.bounds.right);
        }
        line.push_str(&p.text);
        if line.len() >= 80 {
            break;
        }
    }
    let s = trimmed(&line);
    let (open, rest) = match s.as_bytes().first() {
        Some(&b'(') => (Some(b'('), &s[1..]),
        Some(&b'[') => (Some(b'['), &s[1..]),
        _ => (None, s),
    };
    let digit_len = rest.bytes().take_while(u8::is_ascii_digit).count();
    let num = parse_note_number(&rest[..digit_len])?;
    let after_digits = &rest[digit_len..];
    let close = *after_digits.as_bytes().first()?;
    let valid_delim = matches!(
        (open, close),
        (None, b'.' | b')') | (Some(b'('), b')') | (Some(b'['), b']')
    );
    if !valid_delim {
        return None;
    }
    let after_delim = &after_digits[1..];
    // Require whitespace after delimiter (rejects decimals like `1.2` or `3.5`).
    if !after_delim.starts_with(char::is_whitespace) {
        return None;
    }
    let rest_body = trimmed(after_delim);
    if rest_body.is_empty()
        || rest_body
            .chars()
            .filter(|c| c.is_alphabetic())
            .nth(1)
            .is_none()
    {
        // Check if body letters continue in subsequent pieces of the same paragraph.
        let total_letters = pieces
            .iter()
            .flat_map(|p| p.text.chars())
            .filter(|c| c.is_alphabetic())
            .nth(1)
            .is_some();
        if !total_letters {
            return None;
        }
    }
    Some(NoteMarker {
        num,
        style: MarkerStyle::Punct(open, close),
        left: first.bounds.left,
    })
}

fn check_note_paragraphs(
    model: &StructureModel,
    pages: &[PageContent],
    note_idx: usize,
    p_kids: &[usize],
    collector: &mut IssueCollector,
) {
    struct GroupedNote {
        num: u32,
        start_page: u32,
        bounds: Option<Bounds>,
    }

    let mut non_blank = Vec::new();
    for &p_idx in p_kids {
        let pieces = leading_pieces(model, p_idx, pages);
        if pieces.is_empty() {
            continue;
        }
        let start_page = pieces[0].page;
        let marker = parse_note_marker(&pieces);
        non_blank.push((p_idx, start_page, marker));
    }
    if non_blank.len() < 2 {
        return;
    }

    let Some(first_marker) = non_blank[0].2 else {
        return;
    };
    let mut expected = first_marker.num + 1;
    let expected_style = first_marker.style;
    let ref_left = first_marker.left;

    let mut grouped = vec![GroupedNote {
        num: first_marker.num,
        start_page: non_blank[0].1,
        bounds: model.pages(non_blank[0].0).bounds_on(non_blank[0].1),
    }];

    for &(p_idx, start_page, marker) in &non_blank[1..] {
        match marker {
            Some(m)
                if m.num == expected
                    && m.style == expected_style
                    && (m.left - ref_left).abs() <= 24.0 =>
            {
                grouped.push(GroupedNote {
                    num: m.num,
                    start_page,
                    bounds: model.pages(p_idx).bounds_on(start_page),
                });
                expected += 1;
            }
            Some(m) if m.num < expected => {
                // Numbering restarted (for example a 1., 2. sub-list inside one note).
                return;
            }
            _ => {
                // Continuation paragraph belonging to the current note.
                if let Some(last) = grouped.last_mut() {
                    if let Some(b) = model.pages(p_idx).bounds_on(last.start_page) {
                        last.bounds = union(last.bounds, b);
                    }
                }
            }
        }
    }

    if grouped.len() < 2 {
        return;
    }

    // Group reported notes by the page each note starts on so multi-page containers locate each
    // page's notes with accurate bounding boxes.
    let mut by_page: BTreeMap<u32, (usize, u32, u32, Option<Bounds>)> = BTreeMap::new();
    for note in &grouped {
        let entry = by_page
            .entry(note.start_page)
            .or_insert((0, note.num, note.num, None));
        entry.0 += 1;
        entry.1 = entry.1.min(note.num);
        entry.2 = entry.2.max(note.num);
        if let Some(b) = note.bounds {
            entry.3 = union(entry.3, b);
        }
    }

    let total_notes = grouped.len();
    let total_pages = by_page.len();
    for (page, (count, first, last, bounds)) in by_page {
        let context = if total_pages == 1 {
            format!("Holds {total_notes} notes ({first} to {last})")
        } else if count >= 2 {
            format!(
                "Holds {count} notes on this page ({first} to {last}), {total_notes} in the Note"
            )
        } else {
            format!("Holds note {first} on this page, {total_notes} in the Note")
        };
        let place = Occurrence::at(Some(page), bounds)
            .in_element(note_idx)
            .about(context);
        collector.add_issue(
            "note-text/several",
            "One Note element holds more than one note",
            "warning",
            &["quality"],
            model.named(note_idx, place),
        );
    }
}
